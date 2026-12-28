//! `progs.dat`: compiled QuakeC, version 6 (`dprograms_t` in `pr_comp.h`,
//! read by `PRVM_Prog_Load` in `prvm_edict.c`).
//!
//! The file is a header of 15 little-endian 32-bit numbers, then tables
//! at the offsets it gives: statements (8 bytes each), global and field
//! definitions (8 bytes each), functions (36 bytes each), the strings,
//! and the globals' initial values (4 bytes each).
//!
//! Every value is 32 bits: a float, or an integer for strings (offsets),
//! entities (numbers), fields (offsets in an entity) and functions
//! (indices). A vector takes three consecutive slots.

use anyhow::{Context, Result, bail, ensure};

/// `PROG_VERSION`: the only version read.
pub const VERSION: i32 = 6;

/// The global slots the engine and the calls use (`OFS_*` in `pr_comp.h`):
/// the return value, then 8 parameters, each 3 slots wide.
pub const OFS_RETURN: usize = 1;
pub const OFS_PARM0: usize = 4;
/// `MAX_PARMS`.
pub const MAX_PARMS: usize = 8;

/// A statement: an opcode and three operands (`dstatement16_t`). The
/// operands are global slots, except for jumps, whose relative offsets
/// [`Progs::parse`] turns into absolute statement numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Statement {
    pub op: u16,
    pub a: u16,
    pub b: u16,
    pub c: u16,
    /// `IF`, `IFNOT` and `GOTO`: the statement to go to.
    pub jump: u32,
}

/// A function (`dfunction_t`). A negative first statement is a built-in
/// function of the engine, its number negated.
#[derive(Debug, Clone)]
pub struct Function {
    pub first_statement: i32,
    /// The first global slot of its parameters and locals.
    pub parm_start: u32,
    /// How many slots its parameters and locals take.
    pub locals: u32,
    pub name: i32,
    pub file: i32,
    pub num_parms: u32,
    /// The slots of each parameter: 1, or 3 for a vector.
    pub parm_size: [u8; MAX_PARMS],
}

/// The types of definitions (`etype_t`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    Void,
    String,
    Float,
    Vector,
    Entity,
    Field,
    Function,
    Pointer,
    /// Another number, kept as it is.
    Other(u16),
}

impl Type {
    fn from(n: u16) -> Self {
        match n {
            0 => Self::Void,
            1 => Self::String,
            2 => Self::Float,
            3 => Self::Vector,
            4 => Self::Entity,
            5 => Self::Field,
            6 => Self::Function,
            7 => Self::Pointer,
            n => Self::Other(n),
        }
    }

    /// Slots a value of this type takes.
    pub fn size(self) -> u32 {
        if self == Self::Vector { 3 } else { 1 }
    }
}

/// `DEF_SAVEGLOBAL`: the type's flag for globals kept in saved games.
pub const DEF_SAVEGLOBAL: u16 = 1 << 15;

/// A named global or field (`ddef_t`): its slot (or offset in an
/// entity), its type, and whether a saved game keeps it.
#[derive(Debug, Clone)]
pub struct Def {
    pub kind: Type,
    pub saved: bool,
    pub ofs: u32,
    pub name: i32,
}

/// A loaded `progs.dat`.
#[derive(Debug, Clone)]
pub struct Progs {
    /// `crc`: the checksum of the definitions it was compiled with
    /// (5927 for Rexuiz's server code).
    pub crc: i32,
    pub statements: Vec<Statement>,
    pub globals: Vec<Def>,
    pub fields: Vec<Def>,
    pub functions: Vec<Function>,
    /// The constant strings, each ending with a zero byte.
    pub strings: Vec<u8>,
    /// The globals' initial values.
    pub initial_globals: Vec<u32>,
    /// Slots of one entity's fields.
    pub entity_fields: u32,
}

fn int(data: &[u8], at: usize) -> Result<i32> {
    let bytes = data.get(at..at + 4).context("progs.dat is cut short")?;
    Ok(i32::from_le_bytes(bytes.try_into()?))
}

fn short(data: &[u8], at: usize) -> Result<u16> {
    let bytes = data.get(at..at + 2).context("progs.dat is cut short")?;
    Ok(u16::from_le_bytes(bytes.try_into()?))
}

/// A table's offset and count from the header, checked against the file.
fn table(data: &[u8], header: usize, size: usize) -> Result<(usize, usize)> {
    let (ofs, count) = (int(data, header)?, int(data, header + 4)?);
    ensure!(ofs >= 0 && count >= 0, "progs.dat has a negative table offset or count");
    let (ofs, count) = (ofs as usize, count as usize);
    ensure!(ofs.checked_add(count.checked_mul(size).context("table too big")?).is_some_and(|end| end <= data.len()), "a progs.dat table goes past the end of the file");
    Ok((ofs, count))
}

fn defs(data: &[u8], (ofs, count): (usize, usize)) -> Result<Vec<Def>> {
    (0..count)
        .map(|i| {
            let at = ofs + i * 8;
            let kind = short(data, at)?;
            Ok(Def { kind: Type::from(kind & !DEF_SAVEGLOBAL), saved: kind & DEF_SAVEGLOBAL != 0, ofs: u32::from(short(data, at + 2)?), name: int(data, at + 4)? })
        })
        .collect()
}

/// The opcodes of version 6 (`OP_*` in `pr_comp.h`), as numbered there.
pub mod op {
    pub const DONE: u16 = 0;
    pub const MUL_F: u16 = 1;
    pub const MUL_V: u16 = 2;
    pub const MUL_FV: u16 = 3;
    pub const MUL_VF: u16 = 4;
    pub const DIV_F: u16 = 5;
    pub const ADD_F: u16 = 6;
    pub const ADD_V: u16 = 7;
    pub const SUB_F: u16 = 8;
    pub const SUB_V: u16 = 9;
    pub const EQ_F: u16 = 10;
    pub const EQ_V: u16 = 11;
    pub const EQ_S: u16 = 12;
    pub const EQ_E: u16 = 13;
    pub const EQ_FNC: u16 = 14;
    pub const NE_F: u16 = 15;
    pub const NE_V: u16 = 16;
    pub const NE_S: u16 = 17;
    pub const NE_E: u16 = 18;
    pub const NE_FNC: u16 = 19;
    pub const LE: u16 = 20;
    pub const GE: u16 = 21;
    pub const LT: u16 = 22;
    pub const GT: u16 = 23;
    pub const LOAD_F: u16 = 24;
    pub const LOAD_V: u16 = 25;
    pub const LOAD_S: u16 = 26;
    pub const LOAD_ENT: u16 = 27;
    pub const LOAD_FLD: u16 = 28;
    pub const LOAD_FNC: u16 = 29;
    pub const ADDRESS: u16 = 30;
    pub const STORE_F: u16 = 31;
    pub const STORE_V: u16 = 32;
    pub const STORE_S: u16 = 33;
    pub const STORE_ENT: u16 = 34;
    pub const STORE_FLD: u16 = 35;
    pub const STORE_FNC: u16 = 36;
    pub const STOREP_F: u16 = 37;
    pub const STOREP_V: u16 = 38;
    pub const STOREP_S: u16 = 39;
    pub const STOREP_ENT: u16 = 40;
    pub const STOREP_FLD: u16 = 41;
    pub const STOREP_FNC: u16 = 42;
    pub const RETURN: u16 = 43;
    pub const NOT_F: u16 = 44;
    pub const NOT_V: u16 = 45;
    pub const NOT_S: u16 = 46;
    pub const NOT_ENT: u16 = 47;
    pub const NOT_FNC: u16 = 48;
    pub const IF: u16 = 49;
    pub const IFNOT: u16 = 50;
    pub const CALL0: u16 = 51;
    pub const CALL8: u16 = 59;
    pub const STATE: u16 = 60;
    pub const GOTO: u16 = 61;
    pub const AND: u16 = 62;
    pub const OR: u16 = 63;
    pub const BITAND: u16 = 64;
    pub const BITOR: u16 = 65;
}

impl Progs {
    /// Read `data`, checking what `PRVM_Prog_Load` checks: the version,
    /// the tables' bounds, the operands' global slots and the jumps'
    /// targets. Opcodes past [`op::BITOR`] (the FTE and DP extensions)
    /// are refused: Rexuiz's code uses none.
    pub fn parse(data: &[u8]) -> Result<Self> {
        let version = int(data, 0)?;
        ensure!(version == VERSION, "progs.dat version {version}, not {VERSION}");
        let crc = int(data, 4)?;
        let (st_ofs, st_count) = table(data, 8, 8)?;
        let globals = defs(data, table(data, 16, 8)?)?;
        let fields = defs(data, table(data, 24, 8)?)?;
        let (fn_ofs, fn_count) = table(data, 32, 36)?;
        let (str_ofs, str_count) = table(data, 40, 1)?;
        let (gl_ofs, gl_count) = table(data, 48, 4)?;
        let entity_fields = int(data, 56)?;
        ensure!(entity_fields >= 0, "negative entity field count");

        let initial_globals = (0..gl_count).map(|i| int(data, gl_ofs + i * 4).map(|v| v as u32)).collect::<Result<Vec<_>>>()?;
        let mut strings = data[str_ofs..str_ofs + str_count].to_vec();
        if strings.last() != Some(&0) {
            strings.push(0);
        }

        let functions = (0..fn_count)
            .map(|i| {
                let at = fn_ofs + i * 36;
                let mut parm_size = [0; MAX_PARMS];
                parm_size.copy_from_slice(&data[at + 28..at + 36]);
                let f = Function {
                    first_statement: int(data, at)?,
                    parm_start: int(data, at + 4)? as u32,
                    locals: int(data, at + 8)? as u32,
                    // `profile` at 12 is not kept.
                    name: int(data, at + 16)?,
                    file: int(data, at + 20)?,
                    num_parms: int(data, at + 24)? as u32,
                    parm_size,
                };
                ensure!(f.first_statement < st_count as i32, "function {i} starts past the statements");
                ensure!(f.num_parms as usize <= MAX_PARMS, "function {i} has {} parameters", f.num_parms);
                ensure!(f.parm_start as usize + f.locals as usize <= gl_count, "function {i}'s locals go past the globals");
                Ok(f)
            })
            .collect::<Result<Vec<_>>>()?;

        let mut statements = Vec::with_capacity(st_count);
        for i in 0..st_count {
            let at = st_ofs + i * 8;
            let (op, a, b, c) = (short(data, at)?, short(data, at + 2)?, short(data, at + 4)?, short(data, at + 6)?);
            let target = |offset: u16| -> Result<u32> {
                let t = i as i64 + i64::from(offset as i16);
                ensure!((0..st_count as i64).contains(&t), "statement {i} jumps out of the program");
                Ok(t as u32)
            };
            let in_globals = |slot: u16, width: usize| usize::from(slot) + width <= gl_count + 2;
            let jump = match op {
                op::IF | op::IFNOT => {
                    ensure!(in_globals(a, 1), "statement {i} reads past the globals");
                    target(b)?
                }
                op::GOTO => target(a)?,
                0..=op::BITOR => {
                    // The slots are checked at run time against the
                    // globals (a vector may take three); the operands
                    // must at least be globals.
                    ensure!([a, b, c].iter().all(|&s| in_globals(s, 1)), "statement {i} has an operand past the globals");
                    0
                }
                _ => bail!("statement {i} has opcode {op}, which this server does not run"),
            };
            statements.push(Statement { op, a, b, c, jump });
        }

        Ok(Self { crc, statements, globals, fields, functions, strings, initial_globals, entity_fields: entity_fields as u32 })
    }

    /// The offset of a string constant reading `text`, if the program has
    /// one (the first).
    pub fn constant_string(&self, text: &[u8]) -> Option<u32> {
        let mut at = 0;
        for piece in self.strings.split(|&b| b == 0) {
            if piece == text {
                return Some(at as u32);
            }
            at += piece.len() + 1;
        }
        None
    }

    /// The constant string at `ofs`, up to its zero byte; empty when out
    /// of the table. Bytes, not UTF-8: Quake's characters past 127 are
    /// its font's own (`gfx/conchars`).
    pub fn string(&self, ofs: i32) -> &[u8] {
        let Some(rest) = usize::try_from(ofs).ok().and_then(|o| self.strings.get(o..)) else { return b"" };
        let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
        &rest[..end]
    }

    /// The function named `name`.
    pub fn function(&self, name: &str) -> Option<usize> {
        self.functions.iter().position(|f| self.string(f.name) == name.as_bytes())
    }

    /// The global named `name`.
    pub fn global(&self, name: &str) -> Option<&Def> {
        self.globals.iter().find(|d| self.string(d.name) == name.as_bytes())
    }

    /// The field named `name`.
    pub fn field(&self, name: &str) -> Option<&Def> {
        self.fields.iter().find(|d| self.string(d.name) == name.as_bytes())
    }
}
