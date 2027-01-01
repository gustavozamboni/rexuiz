//! `qc2rs`: Rust rules generated from the program's QuakeC bytecode.
//!
//! [`generate`] turns one QuakeC function of a `progs.dat` into the
//! source of a [`crate::vm::Rule`] that runs the same statements in Rust,
//! bit for bit: its fields, globals, functions and strings named as the
//! rule's keys ([`crate::progs::Progs::fingerprint`] reads them the same
//! way, so the rule runs only on the code it was made from), its
//! parameters and locals in a local array, the statements in blocks of a
//! state machine (`pc`), each opcode as the VM runs it (`vm.rs`), the
//! jumps counted against [`crate::vm::RUNAWAY_JUMPS`].
//!
//! The generator refuses (an `Err` saying why) what it cannot prove it
//! keeps: a temporary global (the compiler's, shared by all functions)
//! read where a call may have changed it or before this function wrote
//! it, a local read before it is written, a parameter slot read other
//! than by a call, `OP_STATE`, and unknown opcodes.
//!
//! Names kept: a named global whose initial value is 0 is a variable,
//! read and written by name; one with another value, or an unnamed one,
//! is a constant by its value, as the fingerprint reads it (a string by
//! its text, a field and a function by their names), unless some
//! statement of the program writes it (a variable with an initial value).

use crate::progs::{OFS_PARM0, OFS_RETURN, Progs, Type, op};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;

/// The slots an opcode writes among the globals, from its `c` (or `b`
/// for the stores): `(operand, width)`.
fn written(opcode: u16) -> Option<(usize, u32)> {
    match opcode {
        op::MUL_FV | op::MUL_VF | op::ADD_V | op::SUB_V | op::LOAD_V => Some((2, 3)),
        op::STORE_V => Some((1, 3)),
        op::MUL_F | op::MUL_V | op::DIV_F | op::ADD_F | op::SUB_F => Some((2, 1)),
        op::EQ_F..=op::GT | op::LOAD_F | op::LOAD_S..=op::ADDRESS => Some((2, 1)),
        op::NOT_F..=op::NOT_FNC | op::AND..=op::BITOR => Some((2, 1)),
        op::STORE_F | op::STORE_S..=op::STORE_FNC => Some((1, 1)),
        _ => None,
    }
}

/// The slots an opcode reads: `(operand, width)` for each.
fn reads(opcode: u16) -> Vec<(usize, u32)> {
    match opcode {
        op::MUL_V | op::ADD_V | op::SUB_V | op::EQ_V | op::NE_V => vec![(0, 3), (1, 3)],
        op::MUL_FV => vec![(0, 1), (1, 3)],
        op::MUL_VF => vec![(0, 3), (1, 1)],
        op::NOT_V => vec![(0, 3)],
        op::STORE_V => vec![(0, 3)],
        op::STOREP_V => vec![(0, 3), (1, 1)],
        op::STORE_F | op::STORE_S..=op::STORE_FNC => vec![(0, 1)],
        op::STOREP_F | op::STOREP_S..=op::STOREP_FNC => vec![(0, 1), (1, 1)],
        op::NOT_F | op::NOT_S..=op::NOT_FNC | op::IF | op::IFNOT => vec![(0, 1)],
        op::CALL0..=op::CALL8 => vec![(0, 1)],
        op::GOTO | op::DONE | op::RETURN => vec![],
        _ => vec![(0, 1), (1, 1)],
    }
}

/// Where a slot of the function's code lives.
#[derive(Clone, Debug, PartialEq)]
enum Slot {
    /// `l[i]`: a parameter or local.
    Local(u32),
    /// `t[i]`: a temporary of the compiler's.
    Temp(u32),
    /// `r[i]`: the last call's result.
    Ret(u32),
    /// `p[k][i]`: a call's argument.
    Parm(u32, u32),
    /// A global variable, by name: its key and slot in it.
    Global(usize, u32),
    /// A constant: Rust code for its bits.
    Const(String),
}

/// The keys a rule names, in order.
#[derive(Default)]
struct Keys {
    fields: Vec<String>,
    globals: Vec<String>,
    calls: Vec<String>,
    strings: Vec<Vec<u8>>,
}

fn key<T: PartialEq + Clone>(list: &mut Vec<T>, x: &T) -> usize {
    list.iter().position(|y| y == x).unwrap_or_else(|| {
        list.push(x.clone());
        list.len() - 1
    })
}

/// A Rust string literal of `bytes`, UTF-8 (others are refused before):
/// by characters, those past ASCII escaped by their code.
fn rust_str(bytes: &[u8]) -> String {
    let mut s = String::from("\"");
    for c in String::from_utf8_lossy(bytes).chars() {
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\n' => s.push_str("\\n"),
            '\r' => s.push_str("\\r"),
            '\t' => s.push_str("\\t"),
            ' '..='~' => s.push(c),
            _ => {
                let _ = write!(s, "\\u{{{:x}}}", u32::from(c));
            }
        }
    }
    s.push('"');
    s
}

/// The program-wide facts [`generate`] needs: the first name of each
/// named global and the globals some statement writes.
pub struct Program<'a> {
    pub progs: &'a Progs,
    names: HashMap<u32, (String, Type)>,
    stored: HashSet<u32>,
    /// The functions a caller reads a vector from: by number.
    vectors: HashSet<usize>,
}

impl<'a> Program<'a> {
    pub fn new(progs: &'a Progs) -> Self {
        // Each function's parameters and locals: their names are not
        // globals' (a name many functions reuse).
        let locals: Vec<(u32, u32)> = progs.functions.iter().filter(|f| f.first_statement > 0).map(|f| (f.parm_start, f.parm_start + f.locals)).collect();
        let mut names = HashMap::new();
        for d in &progs.globals {
            if locals.iter().any(|&(a, b)| d.ofs >= a && d.ofs < b) {
                continue;
            }
            let name = progs.string(d.name);
            if !name.is_empty() {
                names.entry(d.ofs).or_insert((String::from_utf8_lossy(name).into_owned(), d.kind));
            }
        }
        let mut stored = HashSet::new();
        for st in &progs.statements {
            if let Some((operand, width)) = written(st.op) {
                let at = [st.a, st.b, st.c][operand] as u32;
                stored.extend(at..at + width);
            }
        }
        let vectors = vector_functions(progs, &stored);
        Program { progs, names, stored, vectors }
    }

    /// The named global whose slots hold `o`: `(its first slot, o's place
    /// in it)`, 0 for a global of its own name, 1 or 2 inside a vector.
    fn owner(&self, o: u32) -> Option<(u32, u32)> {
        if self.names.contains_key(&o) {
            return Some((o, 0));
        }
        (1..3).filter_map(|i| o.checked_sub(i)).find(|b| matches!(self.names.get(b), Some((_, Type::Vector)))).map(|b| (b, o - b))
    }

    /// `Ok` when `install_rules` finds global `name` at slot `o` (the
    /// first def of that name).
    fn resolves(&self, name: &str, o: u32) -> Result<(), String> {
        match self.progs.global(name) {
            Some(d) if d.ofs == o => Ok(()),
            _ => Err(format!("global {name} is not the first of its name")),
        }
    }

    /// `Ok` when `install_rules` resolves call `name` to function number
    /// `value`: through the first global of that name when it is a
    /// function's (its value at the time of the call), else by the
    /// function's name.
    fn calls(&self, name: &str, value: u32) -> Result<(), String> {
        match self.progs.global(name) {
            Some(d) if d.kind == Type::Function => {
                let now = self.progs.initial_globals.get(d.ofs as usize).copied().unwrap_or(0);
                if now == value && !self.stored.contains(&d.ofs) {
                    Ok(())
                } else {
                    Err(format!("function {name} called through a variable of its name"))
                }
            }
            _ if self.progs.function(name) == Some(value as usize) => Ok(()),
            _ => Err(format!("function {name} not found by its name")),
        }
    }

    /// Whether named global `o` is a variable: 0 at first (as the
    /// fingerprint reads it), or written by some statement.
    fn variable(&self, o: u32) -> bool {
        self.progs.initial_globals.get(o as usize).copied().unwrap_or(0) == 0 || (0..3).any(|i| self.stored.contains(&(o + i)))
    }

}

/// A function made into a rule: its constant's name and source.
#[derive(Debug)]
pub struct Generated {
    pub constant: String,
    pub source: String,
}

/// The constant's name for function `name`: upper case, anything but
/// letters and digits as `_`.
pub fn constant_name(name: &str) -> String {
    let mut s: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' }).collect();
    if s.starts_with(|c: char| c.is_ascii_digit()) {
        s.insert(0, '_');
    }
    s
}

/// One function being made into a rule.
struct Gen<'a, 'p> {
    program: &'a Program<'p>,
    keys: Keys,
    locals_at: u32,
    locals: u32,
    temp_base: u32,
}

impl Gen<'_, '_> {
    fn is_local(&self, o: u32) -> bool {
        o >= self.locals_at && o < self.locals_at + self.locals
    }

    /// Whether `o` is a temporary: unnamed, not in a named vector, some
    /// statement writing it.
    fn is_temp(&self, o: u32) -> bool {
        !self.is_local(o) && o >= OFS_PARM0 as u32 + 24 && self.program.owner(o).is_none() && self.program.stored.contains(&o)
    }

    /// What slot `o` of operand `slot` of a statement of `opcode` is.
    fn classify(&mut self, opcode: u16, slot: usize, o: u32) -> Result<Slot, String> {
        let program = self.program;
        let progs = program.progs;
        if self.is_local(o) {
            return Ok(Slot::Local(o - self.locals_at));
        }
        if (OFS_RETURN as u32..OFS_RETURN as u32 + 3).contains(&o) {
            return Ok(Slot::Ret(o - OFS_RETURN as u32));
        }
        if (OFS_PARM0 as u32..OFS_PARM0 as u32 + 24).contains(&o) {
            let k = o - OFS_PARM0 as u32;
            return Ok(Slot::Parm(k / 3, k % 3));
        }
        if self.is_temp(o) {
            return Ok(Slot::Temp(o - self.temp_base));
        }
        let value = progs.initial_globals.get(o as usize).copied().unwrap_or(0);
        // A slot of a named vector with no name of its own: that vector's.
        if let Some((base, i)) = program.owner(o).filter(|&(_, i)| i > 0) {
            let (n, _) = &program.names[&base];
            if program.variable(base) {
                program.resolves(n, base)?;
                return Ok(Slot::Global(key(&mut self.keys.globals, n), i));
            }
            return Ok(Slot::Const(format!("{value:#x}")));
        }
        let named = program.names.get(&o);
        if let Some((n, _)) = named {
            if program.variable(o) {
                program.resolves(n, o)?;
                return Ok(Slot::Global(key(&mut self.keys.globals, n), 0));
            }
        }
        if o == 0 {
            return Ok(Slot::Const("env.vm.globals[0]".into()));
        }
        // A constant, read as the fingerprint reads it.
        let kind = match named {
            Some((_, Type::String)) => Kind::String,
            Some((_, Type::Field)) => Kind::Field,
            Some((_, Type::Function)) => Kind::Function,
            Some(_) => Kind::Number,
            None => operand_kind(opcode, slot),
        };
        Ok(Slot::Const(match kind {
            Kind::String | Kind::Other if value != 0 && (kind == Kind::String || (value as usize) < progs.strings.len()) => {
                // `Rule::strings` are `&str`: bytes that are not UTF-8
                // (the Quake font's own characters) would not be found
                // back.
                if std::str::from_utf8(progs.string(value as i32)).is_err() {
                    return Err("a string constant that is not UTF-8".into());
                }
                format!("env.string({})[0]", key(&mut self.keys.strings, &progs.string(value as i32).to_vec()))
            }
            Kind::Field => {
                let field = progs.fields.iter().find(|d| d.ofs == value).ok_or_else(|| format!("no field at {value}"))?;
                format!("env.field_ofs({})", key(&mut self.keys.fields, &String::from_utf8_lossy(progs.string(field.name)).into_owned()))
            }
            Kind::Function if value != 0 => {
                let g = progs.functions.get(value as usize).ok_or("a function out of the table")?;
                let n = String::from_utf8_lossy(progs.string(g.name)).into_owned();
                program.calls(&n, value)?;
                format!("env.function({})", key(&mut self.keys.calls, &n))
            }
            _ => format!("{value:#x}"),
        }))
    }
}

fn rd(s: &Slot) -> String {
    match s {
        Slot::Local(i) => format!("l[{i}]"),
        Slot::Temp(i) => format!("tmp[{i}]"),
        Slot::Ret(i) => format!("r[{i}]"),
        Slot::Parm(k, i) => format!("p[{k}][{i}]"),
        Slot::Global(k, i) => format!("env.vm.globals[env.global_ofs({k}) + {i}]"),
        Slot::Const(c) => c.clone(),
    }
}

fn wr(s: &Slot, v: &str) -> Result<String, String> {
    Ok(match s {
        Slot::Local(i) => format!("l[{i}] = {v};"),
        Slot::Temp(i) => format!("tmp[{i}] = {v};"),
        Slot::Ret(i) => format!("r[{i}] = {v};"),
        Slot::Parm(k, i) => format!("p[{k}][{i}] = {v};"),
        Slot::Global(k, i) => format!("{{ let v = {v}; let at = env.global_ofs({k}) + {i}; env.vm.globals[at] = v; }}"),
        Slot::Const(_) => return Err("a store to a constant".into()),
    })
}

/// The rule of QuakeC function `function`, switched by `cvar`; `Err`
/// with the reason when it cannot be made faithfully.
pub fn generate(program: &Program, function: usize, cvar: &str) -> Result<Generated, String> {
    let progs = program.progs;
    let f = progs.functions.get(function).ok_or("no such function")?;
    let name = String::from_utf8_lossy(progs.string(f.name)).into_owned();
    let first = usize::try_from(f.first_statement).ok().filter(|&s| s > 0).ok_or("a built-in")?;
    if f.num_parms as usize > crate::progs::MAX_PARMS {
        return Err("more than 8 parameters".into());
    }
    let end = progs.functions.iter().filter_map(|g| usize::try_from(g.first_statement).ok()).filter(|&s| s > first).min().unwrap_or(progs.statements.len());
    let code = progs.fingerprint(function).ok_or("no fingerprint")?;
    let statements = &progs.statements[first..end];
    let mut g = Gen { program, keys: Keys::default(), locals_at: f.parm_start, locals: f.locals, temp_base: 0 };
    let temps: BTreeSet<u32> = statements
        .iter()
        .flat_map(|st| [st.a as u32, st.b as u32, st.c as u32].into_iter().flat_map(|o| o..o + 3))
        .filter(|&o| g.is_temp(o))
        .collect();
    g.temp_base = temps.first().copied().unwrap_or(0);
    let temp_len = temps.last().map_or(0, |&l| l - g.temp_base + 1);

    // Blocks: from the first statement, each jump's target and the
    // statement after a jump or a return.
    let mut starts = BTreeSet::from([0usize]);
    for (k, st) in statements.iter().enumerate() {
        match st.op {
            op::IF | op::IFNOT | op::GOTO => {
                let to = (st.jump as usize).checked_sub(first).filter(|&t| t < statements.len()).ok_or("a jump out of the function")?;
                starts.insert(to);
                starts.insert(k + 1);
            }
            op::RETURN | op::DONE => {
                starts.insert(k + 1);
            }
            op::STATE => return Err("OP_STATE".into()),
            o if o > op::BITOR => return Err(format!("opcode {o}")),
            _ => {}
        }
    }
    starts.retain(|&s| s < statements.len());
    let starts: Vec<usize> = starts.into_iter().collect();
    let defined = check_definedness(&g, f, first, statements, &starts)?;

    // The statements as Rust.
    let mut blocks = String::new();
    let mut returns = 0u8;
    for (bi, &b) in starts.iter().enumerate() {
        let last = starts.get(bi + 1).copied().unwrap_or(statements.len());
        let _ = writeln!(blocks, "                {b} => {{");
        let mut ended = false;
        for k in b..last {
            let st = statements[k];
            let ops = [st.a as u32, st.b as u32, st.c as u32];
            // Operand `n`'s slot `i`.
            macro_rules! slot {
                ($n:expr, $i:expr) => {
                    g.classify(st.op, $n, ops[$n] + $i)?
                };
            }
            macro_rules! a {
                ($i:expr) => {
                    rd(&slot!(0, $i))
                };
            }
            macro_rules! b {
                ($i:expr) => {
                    rd(&slot!(1, $i))
                };
            }
            macro_rules! c {
                ($i:expr, $v:expr) => {
                    wr(&slot!(2, $i), &$v)?
                };
            }
            let line = match st.op {
                op::MUL_F => c!(0, format!("u(f({}) * f({}))", a!(0), b!(0))),
                op::DIV_F => c!(0, format!("u(div(f({}), f({})))", a!(0), b!(0))),
                op::ADD_F => c!(0, format!("u(f({}) + f({}))", a!(0), b!(0))),
                op::SUB_F => c!(0, format!("u(f({}) - f({}))", a!(0), b!(0))),
                op::MUL_V => c!(0, format!("u(f({}) * f({}) + f({}) * f({}) + f({}) * f({}))", a!(0), b!(0), a!(1), b!(1), a!(2), b!(2))),
                op::ADD_V | op::SUB_V => {
                    let sign = if st.op == op::ADD_V { "+" } else { "-" };
                    let (x, y) = ([a!(0), a!(1), a!(2)], [b!(0), b!(1), b!(2)]);
                    let mut line = format!("{{ let v = [{}]; ", (0..3).map(|i| format!("u(f({}) {sign} f({}))", x[i], y[i])).collect::<Vec<_>>().join(", "));
                    for i in 0..3 {
                        line += &c!(i, format!("v[{i}]"));
                    }
                    line + " }"
                }
                op::MUL_FV | op::MUL_VF => {
                    let (s, x) = if st.op == op::MUL_FV { (a!(0), [b!(0), b!(1), b!(2)]) } else { (b!(0), [a!(0), a!(1), a!(2)]) };
                    let mut line = format!("{{ let s = f({s}); let v = [{}]; ", (0..3).map(|i| format!("u(s * f({}))", x[i])).collect::<Vec<_>>().join(", "));
                    for i in 0..3 {
                        line += &c!(i, format!("v[{i}]"));
                    }
                    line + " }"
                }
                op::BITAND => c!(0, format!("u(((f({}) as i32) & (f({}) as i32)) as f32)", a!(0), b!(0))),
                op::BITOR => c!(0, format!("u(((f({}) as i32) | (f({}) as i32)) as f32)", a!(0), b!(0))),
                op::GE => c!(0, format!("b(f({}) >= f({}))", a!(0), b!(0))),
                op::LE => c!(0, format!("b(f({}) <= f({}))", a!(0), b!(0))),
                op::GT => c!(0, format!("b(f({}) > f({}))", a!(0), b!(0))),
                op::LT => c!(0, format!("b(f({}) < f({}))", a!(0), b!(0))),
                op::AND => c!(0, format!("b(t({}) && t({}))", a!(0), b!(0))),
                op::OR => c!(0, format!("b(t({}) || t({}))", a!(0), b!(0))),
                op::NOT_F => c!(0, format!("b(!t({}))", a!(0))),
                op::NOT_V => c!(0, format!("b(f({}) == 0.0 && f({}) == 0.0 && f({}) == 0.0)", a!(0), a!(1), a!(2))),
                op::NOT_FNC | op::NOT_ENT => c!(0, format!("b({} == 0)", a!(0))),
                op::NOT_S => c!(0, format!("{{ let x = {}; b(x == 0 || env.vm.string(x as i32).is_empty()) }}", a!(0))),
                op::EQ_F => c!(0, format!("b(f({}) == f({}))", a!(0), b!(0))),
                op::NE_F => c!(0, format!("b(f({}) != f({}))", a!(0), b!(0))),
                op::EQ_V | op::NE_V => {
                    let cmp = if st.op == op::EQ_V { "==" } else { "!=" };
                    c!(0, format!("b([f({}), f({}), f({})] {cmp} [f({}), f({}), f({})])", a!(0), a!(1), a!(2), b!(0), b!(1), b!(2)))
                }
                op::EQ_E | op::EQ_FNC => c!(0, format!("b({} == {})", a!(0), b!(0))),
                op::NE_E | op::NE_FNC => c!(0, format!("b({} != {})", a!(0), b!(0))),
                op::EQ_S | op::NE_S => {
                    let cmp = if st.op == op::EQ_S { "==" } else { "!=" };
                    c!(0, format!("{{ let (x, y) = ({}, {}); b(env.vm.string(x as i32) {cmp} env.vm.string(y as i32)) }}", a!(0), b!(0)))
                }
                op::STORE_F | op::STORE_S..=op::STORE_FNC => wr(&slot!(1, 0), &a!(0))?,
                op::STORE_V => {
                    let mut line = format!("{{ let v = [{}, {}, {}]; ", a!(0), a!(1), a!(2));
                    for i in 0..3 {
                        line += &wr(&slot!(1, i), &format!("v[{i}]"))?;
                    }
                    line + " }"
                }
                op::STOREP_F | op::STOREP_S..=op::STOREP_FNC => format!("{{ let (v, ptr) = ({}, {}); env.qc_storep(ptr, &[v])?; }}", a!(0), b!(0)),
                op::STOREP_V => format!("{{ let (v, ptr) = ([{}, {}, {}], {}); env.qc_storep(ptr, &v)?; }}", a!(0), a!(1), a!(2), b!(0)),
                op::ADDRESS => c!(0, format!("env.qc_address({}, {})?", a!(0), b!(0))),
                op::LOAD_V => {
                    let mut line = format!("{{ let v = env.qc_load({}, {}, 3)?; ", a!(0), b!(0));
                    for i in 0..3 {
                        line += &c!(i, format!("v[{i}]"));
                    }
                    line + " }"
                }
                op::LOAD_F | op::LOAD_S..=op::LOAD_FNC => c!(0, format!("env.qc_load({}, {}, 1)?[0]", a!(0), b!(0))),
                op::IF | op::IFNOT => {
                    ended = true;
                    let cond = if st.op == op::IF { format!("t({})", a!(0)) } else { format!("!t({})", a!(0)) };
                    format!("if {cond} {{ jumped(&mut jumps)?; pc = {}; }} else {{ pc = {}; }} continue;", st.jump as usize - first, k + 1)
                }
                op::GOTO => {
                    ended = true;
                    format!("jumped(&mut jumps)?; pc = {}; continue;", st.jump as usize - first)
                }
                op::CALL0..=op::CALL8 => {
                    let n = (st.op - op::CALL0) as usize;
                    let args = (0..n).map(|k| format!("p[{k}]")).collect::<Vec<_>>().join(", ");
                    let callee = ops[0];
                    let value = progs.initial_globals.get(callee as usize).copied().unwrap_or(0);
                    match (program.names.get(&callee), g.is_local(callee) || g.is_temp(callee)) {
                        // A function by its name.
                        (Some((_, Type::Function)), false) if value != 0 && !program.stored.contains(&callee) => {
                            let target = progs.functions.get(value as usize).ok_or("a call out of the table")?;
                            let n = String::from_utf8_lossy(progs.string(target.name)).into_owned();
                            program.calls(&n, value)?;
                            let k = key(&mut g.keys.calls, &n);
                            format!("r = env.call({k}, &[{args}])?;")
                        }
                        // A function variable, called through its global.
                        (Some((n, Type::Function)), false) => {
                            program.resolves(n, callee)?;
                            format!("r = env.call({}, &[{args}])?;", key(&mut g.keys.calls, n))
                        }
                        _ => format!("r = env.call_function({} as usize, &[{args}])?;", a!(0)),
                    }
                }
                op::RETURN | op::DONE => {
                    ended = true;
                    let at = ops[0];
                    if at == 0 {
                        "return Ok(Some([env.vm.globals[0]; 3]));".into()
                    } else {
                        // The VM copies 3 slots whatever the type: so does
                        // this where their values are known. A component
                        // not known is an error in a vector; after a lone
                        // value it is the compiler's neighbour, never read.
                        let vector = program.vectors.contains(&function) || progs.globals.iter().any(|d| d.ofs == at && d.kind == Type::Vector);
                        returns = returns.max(if vector { 3 } else { 1 });
                        let written = |o: u32| defined.get(&k).is_some_and(|set| set.contains(&o));
                        let tracked = |g: &Gen, o: u32| g.is_local(o) || g.is_temp(o) || (OFS_RETURN as u32..OFS_RETURN as u32 + 3).contains(&o);
                        if tracked(&g, at) && !written(at) && defined.contains_key(&k) {
                            return Err("a result returned before it is written".into());
                        }
                        let mut rest = Vec::new();
                        for n in 1..3 {
                            let o = at + n;
                            rest.push(if tracked(&g, at) {
                                match tracked(&g, o) && written(o) {
                                    true => a!(n),
                                    false if vector && defined.contains_key(&k) => return Err("a vector returned before it is written".into()),
                                    false => "0".into(),
                                }
                            } else if vector {
                                a!(n)
                            } else {
                                "0".into()
                            });
                        }
                        format!("return Ok(Some([{}, {}, {}]));", a!(0), rest[0], rest[1])
                    }
                }
                other => return Err(format!("opcode {other}")),
            };
            let _ = writeln!(blocks, "                    {line}");
            if ended {
                break;
            }
        }
        if !ended {
            let _ = writeln!(blocks, "                    pc = {last};");
        }
        let _ = writeln!(blocks, "                }}");
    }

    // The rule.
    let keys = g.keys;
    let constant = constant_name(&name);
    let parms: Vec<String> = f.parm_size[..f.num_parms as usize].iter().map(|s| s.to_string()).collect();
    let mut init = String::new();
    let mut o = 0u32;
    for (k, &size) in f.parm_size[..f.num_parms as usize].iter().enumerate() {
        for i in 0..size as u32 {
            let _ = writeln!(init, "        l[{}] = a[{k}][{i}];", o + i);
        }
        o += size as u32;
    }
    let list = |v: &[String]| v.iter().map(|s| format!("{s:?}")).collect::<Vec<_>>().join(", ");
    let strings = keys.strings.iter().map(|s| rust_str(s)).collect::<Vec<_>>().join(", ");
    let mut source = String::new();
    let _ = writeln!(source, "/// `{name}`, generated from its QuakeC by `qc2rs`.");
    let _ = writeln!(source, "pub(super) const {constant}: Rule = Rule {{");
    let _ = writeln!(source, "    function: {name:?},");
    let _ = writeln!(source, "    cvar: {cvar:?},");
    let _ = writeln!(source, "    code: {code:#x},");
    let _ = writeln!(source, "    parms: &[{}],", parms.join(", "));
    let _ = writeln!(source, "    returns: {returns},");
    let _ = writeln!(source, "    fields: &[{}],", list(&keys.fields));
    let _ = writeln!(source, "    globals: &[{}],", list(&keys.globals));
    let _ = writeln!(source, "    calls: &[{}],", list(&keys.calls));
    let _ = writeln!(source, "    strings: &[{strings}],");
    let _ = writeln!(source, "    run: RuleRun::Acts(|env, a| {{");
    let _ = writeln!(source, "        let mut l = [0u32; {}];", f.locals + 2);
    let _ = writeln!(source, "        let mut tmp = [0u32; {}];", temp_len + 2);
    let _ = writeln!(source, "        let mut p = [[0u32; 3]; 8];");
    let _ = writeln!(source, "        let mut r = [0u32; 3];");
    let _ = writeln!(source, "        let (mut pc, mut jumps) = (0usize, 0u32);");
    let _ = writeln!(source, "        let _ = (&a, &mut l, &mut tmp, &mut p, &mut r, &mut jumps);");
    source += &init;
    let _ = writeln!(source, "        loop {{");
    let _ = writeln!(source, "            match pc {{");
    source += &blocks;
    let _ = writeln!(source, "                _ => unreachable!(),");
    let _ = writeln!(source, "            }}");
    let _ = writeln!(source, "        }}");
    let _ = writeln!(source, "    }}),");
    let _ = writeln!(source, "}};");
    Ok(Generated { constant, source })
}

/// The locals and temporaries written on every path to each statement
/// (the parameters at the start; the temporaries forgotten at each call,
/// which may change them; the call result's slots once a call ran):
/// `Err` for a read of one not written, or of a parameter slot other
/// than by a call. Else those written by each `RETURN` that can be
/// reached, by its place among `statements`.
fn check_definedness(g: &Gen, f: &crate::progs::Function, first: usize, statements: &[crate::progs::Statement], starts: &[usize]) -> Result<HashMap<usize, HashSet<u32>>, String> {
    let mut returned = HashMap::new();
    let ret = OFS_RETURN as u32..OFS_RETURN as u32 + 3;
    let mut at_start: HashSet<u32> = HashSet::new();
    let mut o = f.parm_start;
    for &size in &f.parm_size[..f.num_parms as usize] {
        at_start.extend(o..o + size as u32);
        o += size as u32;
    }
    let mut seen_in: HashMap<usize, HashSet<u32>> = HashMap::from([(0, at_start)]);
    let mut work = vec![0usize];
    while let Some(b) = work.pop() {
        let mut set = seen_in[&b].clone();
        let last = starts.iter().find(|&&s| s > b).copied().unwrap_or(statements.len());
        let mut next = Vec::new();
        for (k, st) in statements.iter().enumerate().take(last).skip(b) {
            let ops = [st.a as u32, st.b as u32, st.c as u32];
            let call = matches!(st.op, op::CALL0..=op::CALL8);
            for (operand, width) in reads(st.op) {
                for o in ops[operand]..ops[operand] + width {
                    if (g.is_local(o) || g.is_temp(o) || ret.contains(&o)) && !set.contains(&o) {
                        return Err(format!("{} read before it is written (statement {})", if g.is_local(o) { "a local" } else if ret.contains(&o) { "a call result" } else { "a temporary" }, first + k));
                    }
                    if (OFS_PARM0 as u32..OFS_PARM0 as u32 + 24).contains(&o) && !call {
                        return Err(format!("a parameter slot read (statement {})", first + k));
                    }
                }
            }
            if call {
                set.retain(|&o| !g.is_temp(o));
                set.extend(ret.clone());
            }
            if let Some((operand, width)) = written(st.op) {
                set.extend(ops[operand]..ops[operand] + width);
            }
            match st.op {
                op::IF | op::IFNOT => {
                    next.push(st.jump as usize - first);
                    next.push(k + 1);
                }
                op::GOTO => next.push(st.jump as usize - first),
                // A block seen again (fewer slots) replaces its set: the
                // last is what every path wrote.
                op::RETURN | op::DONE => {
                    returned.insert(k, set.clone());
                }
                _ if k + 1 == last => next.push(k + 1),
                _ => {}
            }
            if matches!(st.op, op::IF | op::IFNOT | op::GOTO | op::RETURN | op::DONE) {
                break;
            }
        }
        for n in next {
            if n >= statements.len() {
                return Err("falls off the end".into());
            }
            let merged: HashSet<u32> = match seen_in.get(&n) {
                Some(old) => old.intersection(&set).copied().collect(),
                None => set.clone(),
            };
            if seen_in.get(&n) != Some(&merged) {
                seen_in.insert(n, merged);
                work.push(n);
            }
        }
    }
    Ok(returned)
}

/// The functions whose result some caller reads as a vector: its y or z
/// read after the call and before the next one, or returned by a
/// function that is one of these.
fn vector_functions(progs: &Progs, stored: &HashSet<u32>) -> HashSet<usize> {
    let mut vectors = HashSet::new();
    // Each call whose result is returned at once: (caller, called).
    let mut passed = Vec::new();
    let firsts: std::collections::BTreeMap<usize, usize> =
        progs.functions.iter().enumerate().filter_map(|(i, f)| usize::try_from(f.first_statement).ok().filter(|&s| s > 0).map(|s| (s, i))).collect();
    for (k, st) in progs.statements.iter().enumerate() {
        let at = st.a as u32;
        if !matches!(st.op, op::CALL0..=op::CALL8) || stored.contains(&at) {
            continue;
        }
        let Some(called) = progs.initial_globals.get(at as usize).map(|&f| f as usize).filter(|&f| f != 0 && f < progs.functions.len()) else { continue };
        for st in &progs.statements[k + 1..] {
            let ops = [st.a as u32, st.b as u32, st.c as u32];
            let yz = OFS_RETURN as u32 + 1..OFS_RETURN as u32 + 3;
            if reads(st.op).into_iter().any(|(operand, width)| (ops[operand]..ops[operand] + width).any(|o| yz.contains(&o))) {
                vectors.insert(called);
            }
            if st.op == op::RETURN && ops[0] == OFS_RETURN as u32 {
                let caller = firsts.range(..=k).next_back().map(|(_, &i)| i);
                passed.extend(caller.map(|c| (c, called)));
            }
            if matches!(st.op, op::CALL0..=op::CALL8 | op::RETURN | op::DONE) {
                break;
            }
        }
    }
    while let Some(&(_, called)) = passed.iter().find(|(caller, called)| vectors.contains(caller) && !vectors.contains(called)) {
        vectors.insert(called);
    }
    vectors
}

/// The helpers generated rules use, once per file.
pub const HELPERS: &str = r#"use crate::vm::{RUNAWAY_JUMPS, Rule, RuleRun, Vm};

/// A slot's bits as a float.
#[inline]
fn f(x: u32) -> f32 {
    f32::from_bits(x)
}
/// A float's bits.
#[inline]
fn u(x: f32) -> u32 {
    x.to_bits()
}
/// QuakeC's true (1) or false (0).
#[inline]
fn b(x: bool) -> u32 {
    if x { 0x3f80_0000 } else { 0 }
}
/// QuakeC's truth of a slot (`IF`: any bit but the sign's).
#[inline]
fn t(x: u32) -> bool {
    Vm::truth(x)
}
/// `DIV_F`: 0 for a division by 0.
#[inline]
fn div(x: f32, y: f32) -> f32 {
    if y != 0.0 { x / y } else { 0.0 }
}
/// A jump taken, counted as the VM counts them.
#[inline]
fn jumped(jumps: &mut u32) -> anyhow::Result<()> {
    *jumps += 1;
    if *jumps == RUNAWAY_JUMPS {
        anyhow::bail!("runaway loop counter hit limit of {RUNAWAY_JUMPS} jumps");
    }
    Ok(())
}
"#;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    String,
    Field,
    Function,
    Number,
    Other,
}

/// As `progs.rs`'s `operand_kind`: what operand `slot` of `opcode` holds.
fn operand_kind(opcode: u16, slot: usize) -> Kind {
    match (opcode, slot) {
        (12 | 17, 0 | 1) | (33 | 39 | 46, 0) => Kind::String,
        (24..=30, 1) | (35 | 41, 0) => Kind::Field,
        (14 | 19, 0 | 1) | (36 | 42 | 48 | 51..=59, 0) | (60, 1) => Kind::Function,
        _ => Kind::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progs::{Def, Function, Statement};

    fn st(op: u16, a: u16, b: u16, c: u16) -> Statement {
        Statement { op, a, b, c, jump: 0 }
    }

    /// A program of `statements` (after a `DONE` at 0): function 1 `f`
    /// from statement 1, its 2 float parameters and `locals` slots at
    /// 40; function 2 `g` (a built-in); global 30 `counter` (0), 31 the
    /// function `g`; the rest unnamed.
    fn program(statements: Vec<Statement>, locals: u32) -> Progs {
        let strings = b"\0f\0g\0counter\0".to_vec();
        let mut code = vec![st(op::DONE, 0, 0, 0)];
        code.extend(statements);
        let mut parm_size = [0; 8];
        parm_size[..2].copy_from_slice(&[1, 1]);
        let function = |first, name, parms: u32| Function { first_statement: first, parm_start: 40, locals, name, file: 0, num_parms: parms, parm_size };
        let def = |kind, ofs, name| Def { kind, saved: false, ofs, name };
        let mut initial_globals = vec![0; 64];
        initial_globals[31] = 2;
        Progs {
            crc: 0,
            statements: code,
            globals: vec![def(Type::Float, 30, 5), def(Type::Function, 31, 3)],
            fields: vec![],
            functions: vec![function(0, 0, 0), function(1, 1, 2), function(-1, 3, 0)],
            strings,
            initial_globals,
            entity_fields: 1,
        }
    }

    #[test]
    fn makes_a_function_that_adds() {
        // counter = a + b; return counter - 1 (a temporary).
        let progs = program(vec![st(op::ADD_F, 40, 41, 30), st(op::SUB_F, 30, 50, 60), st(op::RETURN, 60, 0, 0)], 2);
        let made = generate(&Program::new(&progs), 1, "sv_rust_test").unwrap();
        assert_eq!(made.constant, "F");
        let s = &made.source;
        assert!(s.contains("parms: &[1, 1],") && s.contains("returns: 1,") && s.contains("globals: &[\"counter\"],"), "{s}");
        assert!(s.contains("l[0] = a[0][0];") && s.contains("u(f(l[0]) + f(l[1]))") && s.contains("return Ok(Some([tmp[0], 0, 0]));"), "{s}");
    }

    #[test]
    fn refuses_what_it_cannot_keep() {
        let refused = |statements, locals| generate(&Program::new(&program(statements, locals)), 1, "sv_rust_test").unwrap_err();
        // A local (42) read before it is written.
        assert!(refused(vec![st(op::ADD_F, 40, 42, 30), st(op::DONE, 0, 0, 0)], 3).contains("a local read before"));
        // A temporary (60) written before a call and read after it.
        let across = vec![st(op::ADD_F, 40, 41, 60), st(op::CALL0, 31, 0, 0), st(op::STORE_F, 60, 30, 0), st(op::DONE, 0, 0, 0)];
        assert!(refused(across, 2).contains("a temporary read before"));
        // A parameter slot read other than by a call.
        assert!(refused(vec![st(op::STORE_F, 4, 30, 0), st(op::DONE, 0, 0, 0)], 2).contains("parameter slot"));
        assert_eq!(refused(vec![st(op::STATE, 40, 41, 0), st(op::DONE, 0, 0, 0)], 2), "OP_STATE");
    }

    /// Characters past ASCII stay the same text: a no-break space is one
    /// character, not its two bytes.
    #[test]
    fn writes_strings_by_characters() {
        assert_eq!(rust_str("a\u{a0}\u{e0a0}\"\n".as_bytes()), r#""a\u{a0}\u{e0a0}\"\n""#);
    }

    /// A vector made a component at a time in a local without a name is
    /// returned whole, as the VM does; a lone value with zeros.
    #[test]
    fn returns_every_slot_written() {
        let made = |statements, locals| generate(&Program::new(&program(statements, locals)), 1, "sv_rust_test").unwrap().source;
        let whole = made(vec![st(op::STORE_F, 40, 42, 0), st(op::STORE_F, 41, 43, 0), st(op::STORE_F, 40, 44, 0), st(op::RETURN, 42, 0, 0)], 5);
        assert!(whole.contains("return Ok(Some([l[2], l[3], l[4]]));"), "{whole}");
        let lone = made(vec![st(op::STORE_F, 40, 42, 0), st(op::RETURN, 42, 0, 0)], 5);
        assert!(lone.contains("return Ok(Some([l[2], 0, 0]));"), "{lone}");
    }
}
