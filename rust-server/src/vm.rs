//! The QuakeC virtual machine (`PRVM_ExecuteProgram` in `prvm_exec.c`
//! and `prvm_execprogram.h`), with DarkPlacesRM's rules:
//!
//! - **Values:** every slot is 32 bits ([`u32`]); floats are read with
//!   [`f32::from_bits`]. An entity is its number, a field its offset in
//!   an entity, a function its index, a string an offset ([`Vm::string`]).
//! - **Truth:** a value is true when its bits other than the sign are
//!   not all zero (`FLOAT_IS_TRUE_FOR_INT`), so `-0.0` is false.
//! - **Calls:** a call saves the callee's locals on a stack and copies
//!   the arguments from `OFS_PARM0` (3 slots each) into them; the return
//!   value goes to `OFS_RETURN`, always 3 slots.
//! - **Pointers:** `ADDRESS` gives `entity * entity_fields + field`;
//!   `STOREP_*` writes there. Writing into the world (entity 0) is
//!   allowed with a warning, as DarkPlacesRM allows it.
//! - **Division by zero** gives 0.
//! - **Runaway loops:** 10,000,000 jumps in one run are an error
//!   (`prvm_runawaycheck 1`).
//! - **Errors** (`Host_Error`) stop the run and come back as an
//!   [`anyhow::Error`] with the QuakeC call stack in its message. The VM
//!   then is back at depth 0 and can run again.

use anyhow::{Result, bail};

use crate::progs::{self, OFS_PARM0, OFS_RETURN, Progs, Type, op};

/// `PRVM_MAX_STACK_DEPTH`: calls deep.
pub const MAX_STACK_DEPTH: usize = 1024;
/// `PRVM_LOCALSTACK_SIZE`: slots of saved locals.
pub const LOCALSTACK_SIZE: usize = 16384;
/// Jumps in one run before it is stopped as a runaway loop.
pub const RUNAWAY_JUMPS: u32 = 10_000_000;
/// `PRVM_KNOWNSTRINGBASE`: the first value of an engine string
/// ([`Vm::alloc_string`]).
pub const KNOWN_STRING_BASE: i32 = 0x4000_0000;
/// Room for temporary strings: their values follow the constant strings
/// and stay below [`KNOWN_STRING_BASE`]. The engine's buffer grows as
/// needed up to 1 GiB (`PRVM_SetTempString`): one run can make a lot of
/// them, such as worldspawn listing every map's info for a campaign. The
/// memory is only taken as strings are made.
pub const TEMP_STRINGS_SIZE: usize = 1 << 30;

/// The engine's built-in functions, called by number (`#N` in the
/// QuakeC). They read their arguments with [`Vm::parm`] and its kin and
/// set [`Vm::set_return`]; [`Vm::argc`] says how many were passed.
pub trait Builtins {
    /// Run built-in `number`; an error stops the QuakeC run.
    fn call(&mut self, vm: &mut Vm, number: u32) -> Result<()>;
}

/// How a QuakeC function with a Rust [`Rule`] runs (`sv_rust_rules`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleMode {
    /// The QuakeC code alone, as without the rule.
    QuakeC,
    /// The Rust rule in place of the QuakeC code; the QuakeC code still
    /// runs when the rule gives no result.
    Rust,
    /// Both: the QuakeC result is used, and a Rust result that differs
    /// from it is counted and its first ones logged ([`Vm::warnings`]).
    Compare,
}

/// Marks a function of [`Rule::calls`] called through a function global:
/// the rest is the global's slot.
const CALL_THROUGH_GLOBAL: u32 = 1 << 31;

/// Most parameters a [`Rule`] takes.
pub const MAX_RULE_PARMS: usize = 16;

/// A Rust rule standing in for a QuakeC function: it reads the arguments
/// as the function would, and the entity fields, globals and functions it
/// names. Installed with [`Vm::install_rules`].
pub struct Rule {
    /// The QuakeC function it replaces.
    pub function: &'static str,
    /// The cvar that gives this rule back to QuakeC when 0.
    pub cvar: &'static str,
    /// The [`progs::Progs::fingerprint`] of the QuakeC code it was ported
    /// from: a program whose function's code differs (a newer game
    /// release) keeps its QuakeC code, and the server says so when it
    /// loads it. Changed when the rule is ported again.
    pub code: u64,
    /// The size of each parameter in slots: 1, or 3 for a vector. A
    /// program whose function differs keeps its QuakeC code. Past the 8th
    /// (`MAX_PARMS`), the caller passes them in the globals `EXTPARM#0`,
    /// `EXTPARM#1`… and the function copies them into its own slots
    /// (FTEQCC's convention).
    pub parms: &'static [u8],
    /// Slots of the result compared: 1, or 3 for a vector.
    pub returns: usize,
    /// The entity fields and globals it uses, and the QuakeC functions it
    /// calls, by name: a program without one of them keeps its QuakeC. A
    /// function the program also has as a function global (`var`, the
    /// plugins' hooks the modes set) is called through that global's
    /// value at the time of the call.
    pub fields: &'static [&'static str],
    pub globals: &'static [&'static str],
    pub calls: &'static [&'static str],
    /// The string constants it passes, which the program must have: the
    /// QuakeC passes its own constants, and a temporary string in their
    /// place would change the numbers of the temporary strings after.
    pub strings: &'static [&'static str],
    pub run: RuleRun,
}

/// What a [`Rule`] does, from the arguments (3 slots each).
pub enum RuleRun {
    /// Gives a result and changes nothing, reading through a [`RuleCtx`]:
    /// compared call by call in [`RuleMode::Compare`]. `None` when it
    /// cannot give one, and the QuakeC code runs instead.
    Reads(fn(&RuleCtx, &[[u32; 3]]) -> Option<[u32; 3]>),
    /// Changes the game's state and calls other functions, through a
    /// [`RuleEnv`]. Its QuakeC runs in [`RuleMode::Compare`]: such rules
    /// are checked by playing games in lockstep (`server.rs` tests).
    /// `Ok(None)`, given before changing anything, lets the QuakeC run,
    /// with its arguments put back (the rule's own calls may have
    /// passed theirs in the same globals).
    Acts(fn(&mut RuleEnv, &[[u32; 3]]) -> Result<Option<[u32; 3]>>),
}

/// What a [`RuleRun::Acts`] rule works through: the program's state and
/// functions, its fields, globals and functions by their place in
/// [`Rule::fields`], [`Rule::globals`] and [`Rule::calls`].
pub struct RuleEnv<'a> {
    pub vm: &'a mut Vm,
    builtins: &'a mut dyn Builtins,
    offsets: std::rc::Rc<[u32]>,
    fields: usize,
    globals: usize,
    calls: usize,
    /// Fields read since the rule started ([`RuleEnv::turn`]).
    reads: std::cell::Cell<u32>,
}

impl RuleEnv<'_> {
    /// Count a field read: a rule following a chain of entities that
    /// closes on itself stops with the QuakeC's error, as its loop would,
    /// where the server would hang.
    fn turn(&self) -> Result<()> {
        self.reads.set(self.reads.get() + 1);
        if self.reads.get() >= RUNAWAY_JUMPS {
            bail!("runaway loop counter hit limit of {RUNAWAY_JUMPS} field reads");
        }
        Ok(())
    }

    /// The slot of field `k` of `entity`; an error past the entities, as
    /// the QuakeC's.
    fn field_slot(&self, entity: u32, k: usize) -> Result<usize> {
        self.turn()?;
        let ofs = self.offsets[k];
        if entity >= self.vm.max_edicts {
            bail!("read of an out of bounds edict number ({entity})");
        }
        Ok((entity * self.vm.entity_fields + ofs) as usize)
    }

    pub fn field(&self, entity: u32, k: usize) -> Result<u32> {
        Ok(self.vm.fields[self.field_slot(entity, k)?])
    }
    pub fn field_float(&self, entity: u32, k: usize) -> Result<f32> {
        self.field(entity, k).map(f32::from_bits)
    }
    pub fn field_vector(&self, entity: u32, k: usize) -> Result<[u32; 3]> {
        let at = self.field_slot(entity, k)?;
        Ok([self.vm.fields[at], self.vm.fields[at + 1], self.vm.fields[at + 2]])
    }
    pub fn field_vec(&self, entity: u32, k: usize) -> Result<[f32; 3]> {
        self.field_vector(entity, k).map(|v| v.map(f32::from_bits))
    }
    /// Whether string field `k` of `entity` reads `text` (QuakeC's `==`
    /// on strings).
    pub fn field_is(&self, entity: u32, k: usize, text: &[u8]) -> Result<bool> {
        let v = self.field(entity, k)? as i32;
        Ok(self.vm.string(v) == text)
    }
    /// QuakeC's truth of field `k` of `entity`.
    pub fn field_true(&self, entity: u32, k: usize) -> Result<bool> {
        self.field(entity, k).map(Vm::truth)
    }
    /// The field's offset: its value as a field reference (`.float f`).
    pub fn field_ofs(&self, k: usize) -> u32 {
        self.offsets[k]
    }
    /// [`RuleEnv::field_by_ofs`], with the QuakeC's error for a reference
    /// past an entity's fields.
    pub fn field_at(&self, entity: u32, ofs: u32) -> Result<u32> {
        self.field_by_ofs(entity, ofs)?.ok_or_else(|| anyhow::anyhow!("read of an invalid field ({ofs}) in an edict"))
    }

    /// The field at offset `ofs` of `entity`, a field reference passed as
    /// an argument (`.float f`): `None` past an entity's fields, where
    /// the QuakeC stops with its error.
    pub fn field_by_ofs(&self, entity: u32, ofs: u32) -> Result<Option<u32>> {
        self.turn()?;
        if entity >= self.vm.max_edicts {
            bail!("read of an out of bounds edict number ({entity})");
        }
        Ok((ofs < self.vm.entity_fields).then(|| self.vm.fields[(entity * self.vm.entity_fields + ofs) as usize]))
    }
    /// Set the field at offset `ofs` of `entity`, one below
    /// `entity_fields` ([`RuleEnv::field_by_ofs`]).
    pub fn set_field_by_ofs(&mut self, entity: u32, ofs: u32, v: u32) -> Result<()> {
        if entity >= self.vm.max_edicts || ofs >= self.vm.entity_fields {
            bail!("write to an out of bounds edict ({entity}) or field ({ofs})");
        }
        self.vm.fields[(entity * self.vm.entity_fields + ofs) as usize] = v;
        Ok(())
    }
    pub fn set_field(&mut self, entity: u32, k: usize, v: u32) -> Result<()> {
        if entity >= self.vm.max_edicts {
            bail!("write to an out of bounds edict ({entity})");
        }
        let at = self.field_slot(entity, k)?;
        self.vm.fields[at] = v;
        Ok(())
    }
    pub fn set_field_float(&mut self, entity: u32, k: usize, v: f32) -> Result<()> {
        self.set_field(entity, k, v.to_bits())
    }
    pub fn set_field_vec(&mut self, entity: u32, k: usize, v: [f32; 3]) -> Result<()> {
        if entity >= self.vm.max_edicts {
            bail!("write to an out of bounds edict ({entity})");
        }
        let at = self.field_slot(entity, k)?;
        for (i, c) in v.into_iter().enumerate() {
            self.vm.fields[at + i] = c.to_bits();
        }
        Ok(())
    }


    /// `LOAD_*` as the VM runs it: `width` slots (1, or 3 for a vector)
    /// of field `fld` (an offset) of `entity`, the same errors for an
    /// entity or a field out of bounds. For generated rules
    /// ([`crate::qc2rs`]).
    pub fn qc_load(&self, entity: u32, fld: u32, width: u32) -> Result<[u32; 3]> {
        if entity >= self.vm.max_edicts {
            bail!("read of an out of bounds edict number ({entity})");
        }
        if fld + width > self.vm.entity_fields {
            bail!("read of an invalid field ({fld}) in an edict");
        }
        let at = (entity * self.vm.entity_fields + fld) as usize;
        let mut v = [0; 3];
        v[..width as usize].copy_from_slice(&self.vm.fields[at..at + width as usize]);
        Ok(v)
    }

    /// `ADDRESS` as the VM runs it: the pointer to field `fld` of
    /// `entity` (`entity * entity_fields + fld`), the same errors.
    pub fn qc_address(&self, entity: u32, fld: u32) -> Result<u32> {
        if entity >= self.vm.max_edicts {
            bail!("address of an out of bounds edict number ({entity})");
        }
        if fld >= self.vm.entity_fields {
            bail!("address of an invalid field ({fld}) in an edict");
        }
        Ok(entity * self.vm.entity_fields + fld)
    }

    /// `STOREP_*` as the VM runs it: `v` (1 or 3 slots) written at
    /// pointer `ptr` ([`RuleEnv::qc_address`]), an error past the
    /// entities, a warning for the world's fields (but while allowed).
    pub fn qc_storep(&mut self, ptr: u32, v: &[u32]) -> Result<()> {
        let ptr = ptr as usize;
        if ptr + v.len() > self.vm.fields.len() {
            bail!("write to an out of bounds edict ({ptr})");
        }
        if ptr < self.vm.entity_fields as usize && !self.vm.allow_world_writes {
            let name = self.vm.progs.fields.iter().find(|d| d.ofs as usize == ptr).map(|d| String::from_utf8_lossy(self.vm.progs.string(d.name)).into_owned());
            self.vm.warn(format!("assignment to world.{} (field {ptr})", name.unwrap_or_default()));
        }
        self.vm.fields[ptr..ptr + v.len()].copy_from_slice(v);
        Ok(())
    }

    /// Global `k`'s slot.
    fn global_slot(&self, k: usize) -> usize {
        self.offsets[self.fields + k] as usize
    }
    /// Global `k`'s offset among the globals (`globals[ofs]`), for the
    /// globals that follow it (an array's elements).
    pub fn global_ofs(&self, k: usize) -> usize {
        self.global_slot(k)
    }
    pub fn global(&self, k: usize) -> u32 {
        self.vm.globals[self.global_slot(k)]
    }
    pub fn global_float(&self, k: usize) -> f32 {
        f32::from_bits(self.global(k))
    }
    pub fn global_true(&self, k: usize) -> bool {
        Vm::truth(self.global(k))
    }
    pub fn global_vec(&self, k: usize) -> [f32; 3] {
        let at = self.global_slot(k);
        [0, 1, 2].map(|i| f32::from_bits(self.vm.globals[at + i]))
    }
    pub fn set_global(&mut self, k: usize, v: u32) {
        let at = self.global_slot(k);
        self.globals_mut()[at] = v;
    }
    pub fn set_global_float(&mut self, k: usize, v: f32) {
        let at = self.global_slot(k);
        self.globals_mut()[at] = v.to_bits();
    }
    /// Element `i` of global array `k` (`float g[N]`, in the slots after
    /// the first), its bits.
    pub fn global_at(&self, k: usize, i: usize) -> u32 {
        self.vm.globals.get(self.global_slot(k) + i).copied().unwrap_or(0)
    }
    /// Set the vector global `k`, its 3 slots.
    pub fn set_global_vec(&mut self, k: usize, v: [f32; 3]) {
        let at = self.global_slot(k);
        self.globals_mut()[at..at + 3].copy_from_slice(&v.map(f32::to_bits));
    }
    fn globals_mut(&mut self) -> &mut Vec<u32> {
        &mut self.vm.globals
    }

    /// Call function `k` of [`Rule::calls`] with `args` (3 slots each,
    /// the first 8 at most): its Rust rule if it has one in use, else its
    /// QuakeC. Its result.
    pub fn call(&mut self, k: usize, args: &[[u32; 3]]) -> Result<[u32; 3]> {
        let function = self.function(k);
        self.call_function(function as usize, args)
    }

    /// String constant `k` of [`Rule::strings`], as a string value.
    pub fn string(&self, k: usize) -> [u32; 3] {
        [self.offsets[self.fields + self.globals + self.calls + k], 0, 0]
    }

    /// Function `k` of [`Rule::calls`] as a value (its number), to store
    /// in a field: a function global's value at this time.
    pub fn function(&self, k: usize) -> u32 {
        let at = self.offsets[self.fields + self.globals + k];
        if at & CALL_THROUGH_GLOBAL != 0 { self.vm.globals[(at & !CALL_THROUGH_GLOBAL) as usize] } else { at }
    }

    /// Call the program's function number `function` (a function value,
    /// as a field holds), as [`RuleEnv::call`].
    pub fn call_function(&mut self, function: usize, args: &[[u32; 3]]) -> Result<[u32; 3]> {
        self.vm.call(function, args, self.builtins)
    }
}

/// What a [`Rule`] reads the program's state through: its fields and
/// globals by their place in [`Rule::fields`] and [`Rule::globals`].
pub struct RuleCtx<'a> {
    vm: &'a Vm,
    /// The fields' offsets, then the globals' slots.
    offsets: &'a [u32],
    fields: usize,
    /// Fields read since the rule started ([`RuleCtx::readable`]).
    reads: std::cell::Cell<u32>,
}

impl RuleCtx<'_> {
    /// Whether a field of `entity` can be read: not past the entities, and
    /// not after [`RUNAWAY_JUMPS`] reads, when the rule follows a chain of
    /// entities that closes on itself. The QuakeC then runs, and stops
    /// with its own error.
    fn readable(&self, entity: u32) -> bool {
        self.reads.set(self.reads.get() + 1);
        entity < self.vm.max_edicts && self.reads.get() < RUNAWAY_JUMPS
    }

    /// Field `k` of entity `entity` as a float; `None` past the entities,
    /// where the QuakeC code stops with its error.
    pub fn field_float(&self, entity: u32, k: usize) -> Option<f32> {
        self.readable(entity).then(|| self.vm.field_float(entity, self.offsets[k]))
    }

    /// Field `k` of entity `entity`, its bits (an entity's number, a
    /// string's offset…); `None` past the entities, as
    /// [`RuleCtx::field_float`].
    pub fn field(&self, entity: u32, k: usize) -> Option<u32> {
        self.readable(entity).then(|| self.vm.field_int(entity, self.offsets[k]) as u32)
    }

    /// QuakeC's truth of field `k` of `entity` ([`Vm::truth`]).
    pub fn field_true(&self, entity: u32, k: usize) -> Option<bool> {
        self.field(entity, k).map(Vm::truth)
    }

    /// Global `k`, its bits.
    pub fn global(&self, k: usize) -> u32 {
        self.vm.globals[self.offsets[self.fields + k] as usize]
    }

    /// Global `k` as a float.
    pub fn global_float(&self, k: usize) -> f32 {
        f32::from_bits(self.vm.globals[self.offsets[self.fields + k] as usize])
    }

    /// Element `i` of global array `k`, its bits, as
    /// [`RuleCtx::global_float_at`].
    pub fn global_at(&self, k: usize, i: usize) -> u32 {
        let at = self.offsets[self.fields + k] as usize + i;
        self.vm.globals.get(at).copied().unwrap_or(0)
    }

    /// Element `i` of field array `k` (`.float f[N]`, whose fields follow
    /// the first) of `entity`, as [`RuleCtx::field_float`].
    pub fn field_float_at(&self, entity: u32, k: usize, i: usize) -> Option<f32> {
        self.readable(entity).then(|| self.vm.field_float(entity, self.offsets[k] + i as u32))
    }

    /// Element `i` of global array `k` (`float g[N]`, in the slots after
    /// the first), as a float.
    pub fn global_float_at(&self, k: usize, i: usize) -> f32 {
        let at = self.offsets[self.fields + k] as usize + i;
        self.vm.globals.get(at).map_or(0.0, |&v| f32::from_bits(v))
    }

    /// QuakeC's truth of global `k` ([`Vm::truth`]: `-0.0` is false).
    pub fn global_true(&self, k: usize) -> bool {
        Vm::truth(self.vm.globals[self.offsets[self.fields + k] as usize])
    }
}

/// A rule installed in the program, with its counts since.
pub struct RuleState {
    pub rule: &'static Rule,
    /// Its fields' offsets, its globals' slots, then its functions'
    /// numbers ([`RuleCtx`], [`RuleEnv`]).
    offsets: std::rc::Rc<[u32]>,
    /// For each field, the global holding its reference (`.float f`), or
    /// `u32::MAX`: the QuakeC reads its fields through these, and a
    /// `var .float` one may point elsewhere at run time (such as
    /// `clientversion`, which `client_version_basics_end` points at a
    /// score field), so the offsets follow them ([`Vm::rule_offsets`]).
    field_globals: std::rc::Rc<[u32]>,
    /// The function's index in the program.
    pub function: usize,
    pub mode: RuleMode,
    /// Calls while not in [`RuleMode::QuakeC`]; of those, results Rust gave,
    /// differences found in comparison, and calls Rust gave no result for.
    pub calls: u64,
    pub rust: u64,
    pub mismatches: u64,
    pub invalid: u64,
}

/// Differences logged per rule and program load; the rest are only
/// counted.
const RULE_MISMATCHES_LOGGED: u64 = 5;

/// A call in progress: the calling statement and function.
#[derive(Debug, Clone, Copy)]
struct Frame {
    statement: usize,
    function: usize,
}

/// Time spent in the program (`prvm_timeprofiling`, `prvm_profile`), on
/// while [`Vm::profile`] is set.
#[derive(Debug, Clone, Default)]
pub struct Profile {
    /// Per function: calls, its own time (its statements alone) and its
    /// time with what it called, in seconds. A recursive function counts
    /// its inner calls into its total again.
    pub functions: Vec<(u64, f64, f64)>,
    /// Per built-in number: calls and time, in seconds.
    pub builtins: std::collections::HashMap<u32, (u64, f64)>,
    /// For each function running: when it started, and the time of what
    /// it called.
    running: Vec<(std::time::Instant, f64)>,
}

impl Profile {
    /// A call of `function` that `began`, `inner` seconds of it in what
    /// it called, done now: counted, and its time added to its caller's
    /// inner time. `count` is the program's number of functions.
    fn record(&mut self, function: usize, began: std::time::Instant, inner: f64, count: usize) {
        let total = began.elapsed().as_secs_f64();
        if self.functions.len() <= function {
            self.functions.resize(count.max(function + 1), (0, 0.0, 0.0));
        }
        let e = &mut self.functions[function];
        *e = (e.0 + 1, e.1 + (total - inner).max(0.0), e.2 + total);
        if let Some(caller) = self.running.last_mut() {
            caller.1 += total;
        }
    }
}

/// A [`Profile::report`]: functions as `(name, calls, own ms, total
/// ms)`, built-ins as `(number, calls, ms)`.
pub type Report = (Vec<(String, u64, f64, f64)>, Vec<(u32, u64, f64)>);

impl Profile {
    /// The `count` functions that took longest by their own time, as
    /// `(name, calls, own ms, total ms)`, and the built-ins as
    /// `(number, calls, ms)`, longest first.
    pub fn report(&self, progs: &Progs, count: usize) -> Report {
        let mut f: Vec<(String, u64, f64, f64)> = self
            .functions
            .iter()
            .enumerate()
            .filter(|(_, p)| p.0 > 0)
            .map(|(i, p)| (String::from_utf8_lossy(progs.string(progs.functions[i].name)).into_owned(), p.0, p.1 * 1000.0, p.2 * 1000.0))
            .collect();
        f.sort_by(|a, b| b.2.total_cmp(&a.2));
        f.truncate(count);
        let mut b: Vec<(u32, u64, f64)> = self.builtins.iter().map(|(&n, &(c, t))| (n, c, t * 1000.0)).collect();
        b.sort_by(|x, y| y.2.total_cmp(&x.2));
        b.truncate(count);
        (f, b)
    }
}

/// A program's state: its globals, its entities' fields and its strings.
pub struct Vm {
    pub progs: Progs,
    /// The global slots, with 2 more for `RETURN` reading a vector at the
    /// last ones, and the engine's own globals after.
    pub globals: Vec<u32>,
    /// All entities' fields, `entity_fields` slots each.
    pub fields: Vec<u32>,
    /// Slots per entity: the program's fields, then the engine's own.
    pub entity_fields: u32,
    /// How many entities the fields have room for.
    pub max_edicts: u32,
    /// Arguments of the built-in being called.
    pub argc: usize,
    temp: Vec<u8>,
    /// How many Rust rules that act are running. One counts as an open
    /// run: a QuakeC function it calls with no QuakeC below it keeps
    /// its temporary strings (its `strcat` result, say) until the
    /// outermost run ends, as when the QuakeC called it.
    acting: u32,
    known: Vec<Option<Vec<u8>>>,
    free_known: Vec<usize>,
    stack: Vec<Frame>,
    locals: Vec<u32>,
    function: usize,
    statement: usize,
    /// Offsets `OP_STATE` uses: globals `self` and `time`, fields
    /// `nextthink`, `frame` and `think`.
    state: Option<[u32; 5]>,
    /// The last warnings (world writes, bad strings), newest last, at
    /// most 64.
    pub warnings: Vec<String>,
    /// Writes to the world entity are expected (`allowworldwrites`, while
    /// a map loads): no warning.
    pub allow_world_writes: bool,
    /// Time profiling, when set ([`Profile`]).
    pub profile: Option<Box<Profile>>,
    /// The Rust rules installed ([`Vm::install_rules`]).
    pub rules: Vec<RuleState>,
    /// By function index: 0, or 1 + the index of its rule in `rules`.
    rule_of: Vec<u16>,
    /// The slots of the globals `EXTPARM#0`, `EXTPARM#1`…: the arguments
    /// past the 8th. Found once: a lookup by name goes through all the
    /// program's globals.
    ext_parms: Vec<usize>,
    /// Differences found in [`RuleMode::Compare`], for the console, oldest
    /// first; the server prints and empties it.
    pub rule_log: Vec<String>,
    /// Tests: whether each statement ran, when as long as the program.
    #[cfg(test)]
    pub covered: Vec<bool>,
    /// Tests: how many more calls of functions, rules and built-ins may
    /// start before they fail, for loops that would take minutes.
    #[cfg(test)]
    pub budget: u64,
}

/// What [`Vm::restore`] puts back.
#[cfg(test)]
pub struct VmState {
    globals: Vec<u32>,
    fields: Vec<u32>,
    known: Vec<Option<Vec<u8>>>,
    free_known: Vec<usize>,
}

#[cfg(test)]
impl Vm {
    /// One call of [`Vm::budget`], or the error once none is left.
    fn spend(&mut self) -> Result<()> {
        self.budget = self.budget.checked_sub(1).ok_or_else(|| anyhow::anyhow!("runaway loop: the test's budget is spent"))?;
        Ok(())
    }

    /// The program's state between two calls, with the fields of the
    /// first `entities` entities.
    pub fn save(&self, entities: u32) -> VmState {
        let fields = self.fields[..(entities * self.entity_fields) as usize].to_vec();
        VmState { globals: self.globals.clone(), fields, known: self.known.clone(), free_known: self.free_known.clone() }
    }

    /// Back to `state`, whatever ran since, a panic included; of the
    /// `entities` in use by now, those past the saved ones are zeroed.
    pub fn restore(&mut self, state: &VmState, entities: u32) {
        self.globals.clone_from(&state.globals);
        let used = (entities * self.entity_fields) as usize;
        self.fields[..state.fields.len()].copy_from_slice(&state.fields);
        if used > state.fields.len() {
            self.fields[state.fields.len()..used].fill(0);
        }
        self.known.clone_from(&state.known);
        self.free_known.clone_from(&state.free_known);
        self.temp.clear();
        self.stack.clear();
        self.locals.clear();
        (self.acting, self.function, self.statement) = (0, 0, 0);
    }
}

impl Vm {
    /// Ready `progs` with room for `max_edicts` entities. `engine_fields`
    /// and `engine_globals` are the ones the engine needs; those the
    /// program lacks are added after its own (`PRVM_Prog_Load`'s required
    /// fields and globals).
    pub fn new(progs: Progs, engine_fields: &[(&str, Type)], engine_globals: &[(&str, Type)], max_edicts: u32) -> Self {
        let mut progs = progs;
        let mut globals = progs.initial_globals.clone();
        globals.extend([0, 0]);
        let mut entity_fields = progs.entity_fields;
        let add_name = |progs: &mut Progs, name: &str| {
            let at = progs.strings.len() as i32;
            progs.strings.extend_from_slice(name.as_bytes());
            progs.strings.push(0);
            at
        };
        for &(name, kind) in engine_fields {
            if progs.field(name).is_none() {
                let name = add_name(&mut progs, name);
                progs.fields.push(progs::Def { kind, saved: false, ofs: entity_fields, name });
                entity_fields += kind.size();
            }
        }
        for &(name, kind) in engine_globals {
            if progs.global(name).is_none() {
                let name = add_name(&mut progs, name);
                let ofs = globals.len() as u32;
                progs.globals.push(progs::Def { kind, saved: false, ofs, name });
                globals.extend(std::iter::repeat_n(0, kind.size() as usize));
            }
        }
        let offset = |d: Option<&progs::Def>| d.map(|d| d.ofs);
        let ext_parms = (0..).map_while(|k| progs.global(&format!("EXTPARM#{k}")).map(|d| d.ofs as usize)).collect();
        let state = (|| Some([offset(progs.global("self"))?, offset(progs.global("time"))?, offset(progs.field("nextthink"))?, offset(progs.field("frame"))?, offset(progs.field("think"))?]))();
        Self {
            fields: vec![0; (entity_fields * max_edicts) as usize],
            progs,
            globals,
            entity_fields,
            max_edicts,
            argc: 0,
            temp: Vec::new(),
            acting: 0,
            known: Vec::new(),
            free_known: Vec::new(),
            stack: Vec::new(),
            locals: Vec::new(),
            function: 0,
            statement: 0,
            state,
            warnings: Vec::new(),
            allow_world_writes: false,
            profile: None,
            rules: Vec::new(),
            rule_of: Vec::new(),
            ext_parms,
            rule_log: Vec::new(),
            #[cfg(test)]
            covered: Vec::new(),
            #[cfg(test)]
            budget: u64::MAX,
        }
    }

    /// Put `rules` in place of their QuakeC functions, in [`RuleMode::Rust`].
    /// Returns those left out, with the reason: the program lacks the
    /// function or declares other parameters.
    pub fn install_rules(&mut self, rules: &'static [Rule]) -> Vec<(&'static str, &'static str)> {
        self.rules.clear();
        self.rule_of = vec![0; self.progs.functions.len()];
        self.add_rules(rules)
    }

    /// Put `rules` in place of their QuakeC functions as
    /// [`Vm::install_rules`] does, past those installed already: a
    /// function that has a rule keeps it (the hand-written rules first,
    /// then the generated ones, [`crate::qc2rs`]).
    pub fn add_rules(&mut self, rules: &'static [Rule]) -> Vec<(&'static str, &'static str)> {
        if self.rule_of.len() != self.progs.functions.len() {
            self.rule_of = vec![0; self.progs.functions.len()];
        }
        // The fields' references (`.name`, as the compiler names them),
        // found at once rather than through the whole list each.
        let references: std::collections::HashMap<&[u8], u32> = self
            .progs
            .globals
            .iter()
            .filter(|d| d.kind == Type::Field)
            .filter_map(|d| self.progs.string(d.name).strip_prefix(b".").map(|n| (n, d.ofs)))
            .collect();
        // The first of each name or text, as `Progs` finds them one at a
        // time from the start: thousands of rules ask for them here.
        fn first<'a, T>(names: impl Iterator<Item = (&'a [u8], T)>) -> std::collections::HashMap<&'a [u8], T> {
            let mut map = std::collections::HashMap::new();
            for (name, value) in names {
                map.entry(name).or_insert(value);
            }
            map
        }
        let progs = &self.progs;
        let functions = first(progs.functions.iter().enumerate().map(|(i, f)| (progs.string(f.name), i)));
        let named_globals = first(progs.globals.iter().map(|d| (progs.string(d.name), d)));
        let named_fields = first(progs.fields.iter().map(|d| (progs.string(d.name), d.ofs)));
        let mut at = 0;
        let texts = first(progs.strings.split(|&b| b == 0).map(|text| {
            let start = at;
            at += text.len() + 1;
            (text, start as u32)
        }));
        let mut left = Vec::new();
        let before = self.rules.len();
        for rule in rules {
            let Some(&function) = functions.get(rule.function.as_bytes()) else {
                left.push((rule.function, "not in the program"));
                continue;
            };
            // (1 for the first rule: only those installed before the call.)
            if (1..=before).contains(&usize::from(self.rule_of[function])) {
                left.push((rule.function, "another rule has it"));
                continue;
            }
            let f = &self.progs.functions[function];
            let declared = rule.parms.len().min(progs::MAX_PARMS);
            let same = f.first_statement >= 0
                && rule.parms.len() <= MAX_RULE_PARMS
                && rule.parms.len() <= progs::MAX_PARMS + self.ext_parms.len()
                && f.num_parms as usize == declared
                && rule.parms[..declared].iter().zip(&f.parm_size).all(|(a, b)| a == b)
                && rule.parms.iter().map(|&n| u32::from(n)).sum::<u32>() <= f.locals;
            if !same {
                left.push((rule.function, "other parameters"));
                continue;
            }
            if self.progs.fingerprint(function) != Some(rule.code) {
                left.push((rule.function, "its QuakeC code is not the one ported"));
                continue;
            }
            let fields = rule.fields.iter().map(|n| named_fields.get(n.as_bytes()).copied());
            let globals = rule.globals.iter().map(|n| named_globals.get(n.as_bytes()).map(|d| d.ofs));
            let calls = rule.calls.iter().map(|n| match named_globals.get(n.as_bytes()) {
                Some(d) if d.kind == Type::Function => Some(d.ofs | CALL_THROUGH_GLOBAL),
                _ => functions.get(n.as_bytes()).map(|&f| f as u32),
            });
            let strings = rule.strings.iter().map(|text| {
                let known = texts.get(text.as_bytes()).copied().filter(|_| !text.is_empty());
                known.or_else(|| self.progs.string_constant_value(text.as_bytes()))
            });
            let Some(offsets) = fields.chain(globals).chain(calls).chain(strings).collect::<Option<std::rc::Rc<[u32]>>>() else {
                left.push((rule.function, "a field, global, function or string it uses is missing"));
                continue;
            };
            let field_globals = rule
                .fields
                .iter()
                .map(|n| references.get(n.as_bytes()).copied().unwrap_or(u32::MAX))
                .collect();
            self.rules.push(RuleState { rule, offsets, field_globals, function, mode: RuleMode::Rust, calls: 0, rust: 0, mismatches: 0, invalid: 0 });
            self.rule_of[function] = self.rules.len() as u16;
        }
        left
    }

    /// The arguments of a call about to start, as its rule reads them:
    /// the first 8 from `OFS_PARM0`, the next from `EXTPARM#0`….
    fn rule_args(&self, rule: &Rule) -> [[u32; 3]; MAX_RULE_PARMS] {
        let mut args = [[0u32; 3]; MAX_RULE_PARMS];
        for (k, &size) in rule.parms.iter().enumerate() {
            let at = if k < progs::MAX_PARMS { OFS_PARM0 + k * 3 } else { self.ext_parms[k - progs::MAX_PARMS] };
            args[k][..size as usize].copy_from_slice(&self.globals[at..at + size as usize]);
        }
        args
    }

    /// The offsets of installed rule `i`, its fields' read again from
    /// their reference globals: the same shared slice while none moved
    /// (the usual case, one comparison per field), else a new one.
    fn rule_offsets(&self, i: usize) -> std::rc::Rc<[u32]> {
        let state = &self.rules[i];
        let moved = |(k, &g): (usize, &u32)| g != u32::MAX && self.globals.get(g as usize).is_some_and(|&v| v != state.offsets[k]);
        if !state.field_globals.iter().enumerate().any(moved) {
            return state.offsets.clone();
        }
        let mut offsets = state.offsets.to_vec();
        for (k, &g) in state.field_globals.iter().enumerate() {
            if let Some(&v) = (g != u32::MAX).then(|| self.globals.get(g as usize)).flatten() {
                offsets[k] = v;
            }
        }
        offsets.into()
    }

    /// The result of installed rule `i` (in [`Vm::rules`]) for a call
    /// about to start, the arguments in place: what the rule would give,
    /// without running anything (tests, diagnostics).
    /// `None` for a rule that acts ([`RuleRun::Acts`]).
    pub fn rule_result(&self, i: usize) -> Option<[u32; 3]> {
        let state = &self.rules[i];
        let RuleRun::Reads(run) = state.rule.run else { return None };
        let args = self.rule_args(state.rule);
        let offsets = self.rule_offsets(i);
        let ctx = RuleCtx { vm: self, offsets: &offsets, fields: state.rule.fields.len(), reads: Default::default() };
        run(&ctx, &args[..state.rule.parms.len()])
    }

    /// Run the rule of `function`, if it has one and is not in
    /// [`RuleMode::QuakeC`]: `true` when the call is done, its result in
    /// `OFS_RETURN`; `false` when the QuakeC code is to run.
    fn run_rule(&mut self, function: usize, builtins: &mut dyn Builtins) -> Result<bool> {
        let slot = self.rule_of.get(function).copied().unwrap_or(0);
        if slot == 0 || self.profile.is_none() {
            return self.run_rule_unprofiled(function, builtins);
        }
        // Timed under the function's name, as its QuakeC code would be,
        // rather than in its caller's own time.
        if let Some(p) = self.profile.as_mut() {
            p.running.push((std::time::Instant::now(), 0.0));
        }
        let done = self.run_rule_unprofiled(function, builtins);
        let in_rust = self.rules[slot as usize - 1].mode == RuleMode::Rust && matches!(done, Ok(true));
        if let Some(p) = self.profile.as_mut()
            && let Some((began, inner)) = p.running.pop()
        {
            if in_rust {
                p.record(function, began, inner, self.progs.functions.len());
            } else if let Some(caller) = p.running.last_mut() {
                // The QuakeC code ran and timed itself; the rest is the
                // caller's.
                caller.1 += inner;
            }
        }
        done
    }

    /// [`Vm::run_rule`] without its timing.
    fn run_rule_unprofiled(&mut self, function: usize, builtins: &mut dyn Builtins) -> Result<bool> {
        let slot = self.rule_of.get(function).copied().unwrap_or(0);
        if slot == 0 {
            return Ok(false);
        }
        let i = slot as usize - 1;
        let (rule, mode) = (self.rules[i].rule, self.rules[i].mode);
        if mode == RuleMode::QuakeC {
            return Ok(false);
        }
        let offsets = self.rule_offsets(i);
        if !std::rc::Rc::ptr_eq(&offsets, &self.rules[i].offsets) {
            self.rules[i].offsets = offsets;
        }
        let args = self.rule_args(rule);
        let run = match rule.run {
            RuleRun::Reads(run) => run,
            RuleRun::Acts(_) if mode != RuleMode::Rust => return Ok(false),
            RuleRun::Acts(act) => {
                // Rules calling one another without end stop where the
                // QuakeC would, not by exhausting the process's stack.
                #[cfg(test)]
                self.spend()?;
                if self.stack.len() + self.acting as usize >= MAX_STACK_DEPTH {
                    bail!("stack overflow");
                }
                self.rules[i].calls += 1;
                let offsets = self.rules[i].offsets.clone();
                // `execute` drops the temporary strings made during an
                // outermost rule at its end.
                self.acting += 1;
                let mut env = RuleEnv { vm: self, builtins, offsets, fields: rule.fields.len(), globals: rule.globals.len(), calls: rule.calls.len(), reads: std::cell::Cell::new(0) };
                let result = act(&mut env, &args[..rule.parms.len()]);
                self.acting -= 1;
                let Some(result) = result? else {
                    self.rules[i].invalid += 1;
                    // The QuakeC runs instead: its arguments back in
                    // place, since the rule's own calls may have passed
                    // theirs in the same globals (the function copies
                    // its parameters only once it starts).
                    for (k, &size) in rule.parms.iter().enumerate() {
                        let at = if k < progs::MAX_PARMS { OFS_PARM0 + k * 3 } else { self.ext_parms[k - progs::MAX_PARMS] };
                        self.globals[at..at + size as usize].copy_from_slice(&args[k][..size as usize]);
                    }
                    return Ok(false);
                };
                self.rules[i].rust += 1;
                self.globals[OFS_RETURN..OFS_RETURN + 3].copy_from_slice(&result);
                return Ok(true);
            }
        };
        self.rules[i].calls += 1;
        let ctx = RuleCtx { vm: self, offsets: &self.rules[i].offsets, fields: rule.fields.len(), reads: Default::default() };
        let rust = run(&ctx, &args[..rule.parms.len()]);
        if rust.is_none() {
            self.rules[i].invalid += 1;
        }
        match (mode, rust) {
            (RuleMode::Rust, Some(result)) => {
                self.rules[i].rust += 1;
                self.globals[OFS_RETURN..OFS_RETURN + 3].copy_from_slice(&result);
                Ok(true)
            }
            (RuleMode::Rust, None) => Ok(false),
            _ => {
                // The QuakeC code, to its end, then the comparison.
                let (saved, depth) = (self.statement, self.stack.len());
                self.run(function, depth, builtins)?;
                self.statement = saved;
                let quakec: [u32; 3] = self.globals[OFS_RETURN..OFS_RETURN + 3].try_into().expect("3 slots");
                if let Some(result) = rust
                    && result[..rule.returns] != quakec[..rule.returns]
                {
                    self.rules[i].mismatches += 1;
                    if self.rules[i].mismatches <= RULE_MISMATCHES_LOGGED {
                        let floats = |v: &[u32]| v.iter().map(|&x| f32::from_bits(x).to_string()).collect::<Vec<_>>().join(" ");
                        let args: Vec<String> = args[..rule.parms.len()].iter().zip(rule.parms).map(|(a, &n)| floats(&a[..n as usize])).collect();
                        self.rule_log.push(format!(
                            "Rust rule {} differs: QuakeC {}, Rust {}, for ({})",
                            rule.function,
                            floats(&quakec[..rule.returns]),
                            floats(&result[..rule.returns]),
                            args.join(", ")
                        ));
                    }
                }
                Ok(true)
            }
        }
    }

    /// Call the program's function number `function` with `args` (3 slots
    /// each) as a QuakeC call would: its Rust rule if it has one in use,
    /// else its QuakeC. Arguments past the 8th go in the `EXTPARM#n`
    /// globals, as FTEQCC passes them (an error if the program has too
    /// few). Its result.
    pub fn call(&mut self, function: usize, args: &[[u32; 3]], builtins: &mut dyn Builtins) -> Result<[u32; 3]> {
        if function == 0 || function >= self.progs.functions.len() {
            bail!("NULL function");
        }
        for (k, a) in args.iter().enumerate() {
            let at = if k < progs::MAX_PARMS {
                OFS_PARM0 + k * 3
            } else {
                *self.ext_parms.get(k - progs::MAX_PARMS).ok_or_else(|| anyhow::anyhow!("no EXTPARM#{} for argument {}", k - progs::MAX_PARMS, k + 1))?
            };
            self.globals[at..at + 3].copy_from_slice(a);
        }
        self.argc = args.len();
        // An outermost call drops the temporary strings made during it,
        // its rule's as `execute` does for its QuakeC.
        let outermost = (self.stack.is_empty() && self.acting == 0).then_some(self.temp.len());
        let result = match self.run_rule(function, builtins) {
            Ok(false) => self.execute_with(function, false, builtins),
            done => done.map(drop),
        };
        if let Some(len) = outermost {
            self.temp.truncate(len);
        }
        result?;
        Ok(self.globals[OFS_RETURN..OFS_RETURN + 3].try_into().expect("3 slots"))
    }

    /// Make the program's function `name` call built-in `number` instead
    /// of its own code: how the Rust server answers some of the game's
    /// functions itself. `false` when the program has no such function.
    pub fn replace_with_builtin(&mut self, name: &str, number: u32) -> bool {
        let Some(i) = self.progs.function(name) else { return false };
        self.progs.functions[i].first_statement = -(number as i32);
        true
    }

    /// Note a warning (`VM_Warning`): the last 64 are kept.
    pub fn warn(&mut self, text: String) {
        if self.warnings.len() == 64 {
            self.warnings.remove(0);
        }
        self.warnings.push(text);
    }

    /// The name of the function running, for messages.
    pub fn function_name(&self) -> String {
        self.progs.functions.get(self.function).map_or_else(String::new, |f| String::from_utf8_lossy(self.progs.string(f.name)).into_owned())
    }

    // ---- globals and fields ------------------------------------------

    pub fn int(&self, slot: usize) -> i32 {
        self.globals.get(slot).map_or(0, |&v| v as i32)
    }
    pub fn float(&self, slot: usize) -> f32 {
        f32::from_bits(self.globals.get(slot).copied().unwrap_or(0))
    }
    pub fn vector(&self, slot: usize) -> [f32; 3] {
        [self.float(slot), self.float(slot + 1), self.float(slot + 2)]
    }
    pub fn set_int(&mut self, slot: usize, v: i32) {
        if let Some(g) = self.globals.get_mut(slot) {
            *g = v as u32;
        }
    }
    pub fn set_float(&mut self, slot: usize, v: f32) {
        self.set_int(slot, v.to_bits() as i32);
    }
    pub fn set_vector(&mut self, slot: usize, v: [f32; 3]) {
        for (i, c) in v.into_iter().enumerate() {
            self.set_float(slot + i, c);
        }
    }

    /// Argument `n` (0 to 7) of a built-in, as an integer.
    pub fn parm(&self, n: usize) -> i32 {
        self.int(OFS_PARM0 + n * 3)
    }
    pub fn parm_float(&self, n: usize) -> f32 {
        self.float(OFS_PARM0 + n * 3)
    }
    pub fn parm_vector(&self, n: usize) -> [f32; 3] {
        self.vector(OFS_PARM0 + n * 3)
    }
    /// Argument `n` as a string's bytes.
    pub fn parm_string(&self, n: usize) -> &[u8] {
        self.string(self.parm(n))
    }
    pub fn set_return(&mut self, v: i32) {
        self.set_int(OFS_RETURN, v);
    }
    pub fn set_return_float(&mut self, v: f32) {
        self.set_float(OFS_RETURN, v);
    }
    pub fn set_return_vector(&mut self, v: [f32; 3]) {
        self.set_vector(OFS_RETURN, v);
    }
    /// Return a new temporary string.
    pub fn set_return_string(&mut self, s: &[u8]) {
        let v = self.temp_string(s);
        self.set_return(v);
    }

    /// The slot of field `ofs` of entity `entity`, if both are in range.
    fn field_slot(&self, entity: u32, ofs: u32) -> Option<usize> {
        (entity < self.max_edicts && ofs < self.entity_fields).then(|| (entity * self.entity_fields + ofs) as usize)
    }
    pub fn field_int(&self, entity: u32, ofs: u32) -> i32 {
        self.field_slot(entity, ofs).map_or(0, |s| self.fields[s] as i32)
    }
    pub fn field_float(&self, entity: u32, ofs: u32) -> f32 {
        f32::from_bits(self.field_int(entity, ofs) as u32)
    }
    pub fn field_vector(&self, entity: u32, ofs: u32) -> [f32; 3] {
        [0, 1, 2].map(|i| self.field_float(entity, ofs + i))
    }
    pub fn set_field_int(&mut self, entity: u32, ofs: u32, v: i32) {
        if let Some(s) = self.field_slot(entity, ofs) {
            self.fields[s] = v as u32;
        }
    }
    pub fn set_field_float(&mut self, entity: u32, ofs: u32, v: f32) {
        self.set_field_int(entity, ofs, v.to_bits() as i32);
    }
    pub fn set_field_vector(&mut self, entity: u32, ofs: u32, v: [f32; 3]) {
        for (i, c) in v.into_iter().enumerate() {
            self.set_field_float(entity, ofs + i as u32, c);
        }
    }
    /// Clear an entity's fields (`PRVM_ED_ClearEdict`).
    pub fn clear_entity(&mut self, entity: u32) {
        if let Some(s) = self.field_slot(entity, 0) {
            self.fields[s..s + self.entity_fields as usize].fill(0);
        }
    }

    // ---- strings ------------------------------------------------------

    /// The bytes of string value `v` (`PRVM_GetString`): a constant, a
    /// temporary or an engine string. A bad value reads as empty.
    pub fn string(&self, v: i32) -> &[u8] {
        let constants = self.progs.strings.len();
        let Ok(n) = usize::try_from(v) else { return b"" };
        if n < constants {
            return self.progs.string(v);
        }
        if v & KNOWN_STRING_BASE != 0 {
            let i = (v - KNOWN_STRING_BASE) as usize;
            return self.known.get(i).and_then(|s| s.as_deref()).unwrap_or(b"");
        }
        let Some(rest) = self.temp.get(n - constants..) else { return b"" };
        &rest[..rest.iter().position(|&b| b == 0).unwrap_or(rest.len())]
    }

    /// Tests: [`Vm::call`] keeping the temporary strings it makes until
    /// the next outermost call, so that a returned one can be read.
    #[cfg(test)]
    pub fn call_keeping_temps(&mut self, function: usize, args: &[[u32; 3]], builtins: &mut dyn Builtins) -> Result<[u32; 3]> {
        self.acting += 1;
        let result = self.call(function, args, builtins);
        self.acting -= 1;
        result
    }

    /// A temporary string (`PRVM_SetTempString`): valid until the
    /// outermost run that made it returns to the engine.
    pub fn temp_string(&mut self, s: &[u8]) -> i32 {
        // An empty string is the last one's ending zero, as the engine
        // does: no room taken.
        if s.is_empty() && !self.temp.is_empty() {
            return (self.progs.strings.len() + self.temp.len() - 1) as i32;
        }
        let room = TEMP_STRINGS_SIZE.min(KNOWN_STRING_BASE as usize - self.progs.strings.len());
        if self.temp.len() + s.len() + 1 > room {
            // DarkPlacesRM errors here; a long run keeps going with an
            // empty string instead, with a warning.
            self.warn("temporary strings full".into());
            return 0;
        }
        let at = self.progs.strings.len() + self.temp.len();
        self.temp.extend_from_slice(s);
        self.temp.push(0);
        at as i32
    }

    /// How many bytes of temporary strings exist, to drop the ones made
    /// after with [`Vm::truncate_temp_strings`] (the engine saves and
    /// restores `tempstringsbuf.cursize` around a call it makes from
    /// outside a run).
    pub fn temp_strings_len(&self) -> usize {
        self.temp.len()
    }

    /// Drop the temporary strings made since `len` bytes existed.
    pub fn truncate_temp_strings(&mut self, len: usize) {
        self.temp.truncate(len);
    }

    /// An engine string that stays until [`Vm::free_string`]
    /// (`PRVM_AllocString`, used by `strzone`).
    pub fn alloc_string(&mut self, s: &[u8]) -> i32 {
        let i = match self.free_known.pop() {
            Some(i) => {
                self.known[i] = Some(s.to_vec());
                i
            }
            None => {
                self.known.push(Some(s.to_vec()));
                self.known.len() - 1
            }
        };
        KNOWN_STRING_BASE + i as i32
    }

    /// Free an engine string (`PRVM_FreeString`). Only engine strings can
    /// be freed; another value is a warning.
    pub fn free_string(&mut self, v: i32) {
        let i = (v & !KNOWN_STRING_BASE) as usize;
        if v & KNOWN_STRING_BASE == 0 || !self.known.get(i).is_some_and(Option::is_some) {
            self.warn(format!("free of a string that is not allocated ({v})"));
            return;
        }
        self.known[i] = None;
        self.free_known.push(i);
    }

    // ---- running ------------------------------------------------------

    /// The QuakeC call stack, innermost first, for an error.
    pub fn stack_trace(&self) -> String {
        let name = |f: usize| self.progs.functions.get(f).map_or("?".into(), |f| String::from_utf8_lossy(self.progs.string(f.name)).into_owned());
        let mut lines = vec![format!("{} (statement {})", name(self.function), self.statement)];
        lines.extend(self.stack.iter().rev().map(|f| format!("{} (statement {})", name(f.function), f.statement)));
        lines.join(" <- ")
    }

    fn enter(&mut self, function: usize) -> Result<usize> {
        #[cfg(test)]
        self.spend()?;
        if self.stack.len() >= MAX_STACK_DEPTH {
            bail!("stack overflow");
        }
        let f = &self.progs.functions[function];
        let (start, count) = (f.parm_start as usize, f.locals as usize);
        if self.locals.len() + count > LOCALSTACK_SIZE {
            bail!("locals stack overflow");
        }
        self.stack.push(Frame { statement: self.statement, function: self.function });
        self.locals.extend_from_slice(&self.globals[start..start + count]);
        let mut o = start;
        for i in 0..f.num_parms as usize {
            for j in 0..f.parm_size[i] as usize {
                self.globals[o] = self.globals[OFS_PARM0 + i * 3 + j];
                o += 1;
            }
        }
        self.function = function;
        if let Some(p) = self.profile.as_mut() {
            p.running.push((std::time::Instant::now(), 0.0));
        }
        Ok(f.first_statement as usize)
    }

    /// A built-in call, timed when profiling.
    fn call_builtin(&mut self, n: u32, builtins: &mut dyn Builtins) -> Result<()> {
        #[cfg(test)]
        self.spend()?;
        if self.profile.is_none() {
            return builtins.call(self, n);
        }
        let start = std::time::Instant::now();
        let result = builtins.call(self, n);
        let time = start.elapsed().as_secs_f64();
        if let Some(p) = self.profile.as_mut() {
            let e = p.builtins.entry(n).or_default();
            *e = (e.0 + 1, e.1 + time);
            if let Some(caller) = p.running.last_mut() {
                caller.1 += time;
            }
        }
        result
    }

    /// Back to the caller: its locals restored, its statement returned.
    fn leave(&mut self) -> Result<usize> {
        let f = &self.progs.functions[self.function];
        let (start, count) = (f.parm_start as usize, f.locals as usize);
        if let Some(p) = self.profile.as_mut()
            && let Some((began, inner)) = p.running.pop()
        {
            p.record(self.function, began, inner, self.progs.functions.len());
        }
        let Some(at) = self.locals.len().checked_sub(count) else { bail!("locals stack underflow") };
        self.globals[start..start + count].copy_from_slice(&self.locals[at..]);
        self.locals.truncate(at);
        let Some(frame) = self.stack.pop() else { bail!("stack underflow") };
        self.function = frame.function;
        Ok(frame.statement)
    }

    /// Run function `function` to its end (`PRVM_ExecuteProgram`): a
    /// built-in directly. The arguments are in the `OFS_PARM` slots, the
    /// result in `OFS_RETURN`. Temporary strings made during the run are
    /// dropped at the end of the outermost one.
    pub fn execute(&mut self, function: usize, builtins: &mut dyn Builtins) -> Result<()> {
        self.execute_with(function, true, builtins)
    }

    /// [`Vm::execute`], its Rust rule tried first if `rule` (not when the
    /// rule has just been tried and left the call to the QuakeC).
    fn execute_with(&mut self, function: usize, rule: bool, builtins: &mut dyn Builtins) -> Result<()> {
        let Some(f) = self.progs.functions.get(function) else { bail!("function {function} is not in the program") };
        if function == 0 {
            bail!("call of the null function");
        }
        if f.first_statement < 0 {
            return self.call_builtin((-f.first_statement) as u32, builtins);
        }
        let (depth, temp, saved) = (self.stack.len(), self.temp.len(), (self.function, self.statement));
        // An entry point the engine calls (`PlayerPostThink`…) has its
        // Rust rule too.
        let result = match if rule { self.run_rule(function, builtins) } else { Ok(false) } {
            Ok(true) => Ok(()),
            Ok(false) => self.run(function, depth, builtins),
            Err(e) => Err(e),
        };
        if let Err(e) = result {
            let trace = self.stack_trace();
            // Back to where this run started, as `PRVM_Crash` resets.
            while self.stack.len() > depth {
                if self.leave().is_err() {
                    self.stack.truncate(depth);
                    break;
                }
            }
            (self.function, self.statement) = saved;
            if depth == 0 && self.acting == 0 {
                self.temp.truncate(temp);
            }
            return Err(e.context(format!("QuakeC error in {trace}")));
        }
        (self.function, self.statement) = saved;
        if depth == 0 && self.acting == 0 {
            self.temp.truncate(temp);
        }
        Ok(())
    }

    pub fn truth(v: u32) -> bool {
        v & 0x7fff_ffff != 0
    }

    fn run(&mut self, function: usize, exit_depth: usize, builtins: &mut dyn Builtins) -> Result<()> {
        let mut pc = self.enter(function)?;
        let mut jumps = 0u32;
        let b = |v: bool| if v { 1.0f32.to_bits() } else { 0 };
        loop {
            self.statement = pc;
            #[cfg(test)]
            if let Some(ran) = self.covered.get_mut(pc) {
                *ran = true;
            }
            let st = self.progs.statements[pc];
            let (a, bb, c) = (st.a as usize, st.b as usize, st.c as usize);
            let g = &mut self.globals;
            let f = |g: &Vec<u32>, i: usize| f32::from_bits(g[i]);
            let v = |g: &Vec<u32>, i: usize| [f(g, i), f(g, i + 1), f(g, i + 2)];
            macro_rules! set_f {
                ($x:expr) => {{
                    let x: f32 = $x;
                    g[c] = x.to_bits();
                }};
            }
            match st.op {
                op::ADD_F => set_f!(f(g, a) + f(g, bb)),
                op::SUB_F => set_f!(f(g, a) - f(g, bb)),
                op::MUL_F => set_f!(f(g, a) * f(g, bb)),
                op::DIV_F => {
                    let d = f(g, bb);
                    set_f!(if d != 0.0 { f(g, a) / d } else { 0.0 })
                }
                op::ADD_V | op::SUB_V => {
                    let (x, y) = (v(g, a), v(g, bb));
                    for i in 0..3 {
                        g[c + i] = if st.op == op::ADD_V { x[i] + y[i] } else { x[i] - y[i] }.to_bits();
                    }
                }
                op::MUL_V => {
                    let (x, y) = (v(g, a), v(g, bb));
                    set_f!(x[0] * y[0] + x[1] * y[1] + x[2] * y[2])
                }
                op::MUL_FV | op::MUL_VF => {
                    let (s, x) = if st.op == op::MUL_FV { (f(g, a), v(g, bb)) } else { (f(g, bb), v(g, a)) };
                    for i in 0..3 {
                        g[c + i] = (s * x[i]).to_bits();
                    }
                }
                op::BITAND => set_f!(((f(g, a) as i32) & (f(g, bb) as i32)) as f32),
                op::BITOR => set_f!(((f(g, a) as i32) | (f(g, bb) as i32)) as f32),
                op::GE => g[c] = b(f(g, a) >= f(g, bb)),
                op::LE => g[c] = b(f(g, a) <= f(g, bb)),
                op::GT => g[c] = b(f(g, a) > f(g, bb)),
                op::LT => g[c] = b(f(g, a) < f(g, bb)),
                op::AND => g[c] = b(Self::truth(g[a]) && Self::truth(g[bb])),
                op::OR => g[c] = b(Self::truth(g[a]) || Self::truth(g[bb])),
                op::NOT_F => g[c] = b(!Self::truth(g[a])),
                op::NOT_V => g[c] = b(f(g, a) == 0.0 && f(g, a + 1) == 0.0 && f(g, a + 2) == 0.0),
                op::NOT_FNC | op::NOT_ENT => g[c] = b(g[a] == 0),
                op::EQ_F => g[c] = b(f(g, a) == f(g, bb)),
                op::NE_F => g[c] = b(f(g, a) != f(g, bb)),
                op::EQ_V => g[c] = b(v(g, a) == v(g, bb)),
                op::NE_V => g[c] = b(v(g, a) != v(g, bb)),
                op::EQ_E | op::EQ_FNC => g[c] = b(g[a] == g[bb]),
                op::NE_E | op::NE_FNC => g[c] = b(g[a] != g[bb]),
                op::NOT_S | op::EQ_S | op::NE_S => {
                    let (x, y) = (g[a] as i32, g[bb] as i32);
                    let r = match st.op {
                        op::NOT_S => x == 0 || self.string(x).is_empty(),
                        op::EQ_S => self.string(x) == self.string(y),
                        _ => self.string(x) != self.string(y),
                    };
                    self.globals[c] = b(r);
                }
                op::STORE_F | op::STORE_ENT | op::STORE_FLD | op::STORE_S | op::STORE_FNC => g[bb] = g[a],
                op::STORE_V => {
                    for i in 0..3 {
                        g[bb + i] = g[a + i];
                    }
                }
                op::STOREP_F | op::STOREP_ENT | op::STOREP_FLD | op::STOREP_S | op::STOREP_FNC | op::STOREP_V => {
                    let width = if st.op == op::STOREP_V { 3 } else { 1 };
                    let ptr = g[bb] as usize;
                    if ptr + width > self.fields.len() {
                        bail!("write to an out of bounds edict ({ptr})");
                    }
                    if ptr < self.entity_fields as usize && !self.allow_world_writes {
                        let name = self.progs.fields.iter().find(|d| d.ofs as usize == ptr).map(|d| String::from_utf8_lossy(self.progs.string(d.name)).into_owned());
                        self.warn(format!("assignment to world.{} (field {ptr})", name.unwrap_or_default()));
                    }
                    for i in 0..width {
                        self.fields[ptr + i] = self.globals[a + i];
                    }
                }
                op::ADDRESS => {
                    let (e, fld) = (g[a], g[bb]);
                    if e >= self.max_edicts {
                        bail!("address of an out of bounds edict number ({e})");
                    }
                    if fld >= self.entity_fields {
                        bail!("address of an invalid field ({fld}) in an edict");
                    }
                    g[c] = e * self.entity_fields + fld;
                }
                op::LOAD_F | op::LOAD_FLD | op::LOAD_ENT | op::LOAD_S | op::LOAD_FNC | op::LOAD_V => {
                    let (e, fld) = (g[a], g[bb]);
                    let width = if st.op == op::LOAD_V { 3 } else { 1 };
                    if e >= self.max_edicts {
                        bail!("read of an out of bounds edict number ({e})");
                    }
                    if fld + width > self.entity_fields {
                        bail!("read of an invalid field ({fld}) in an edict");
                    }
                    let at = (e * self.entity_fields + fld) as usize;
                    for i in 0..width as usize {
                        self.globals[c + i] = self.fields[at + i];
                    }
                }
                op::IF | op::IFNOT | op::GOTO => {
                    let taken = match st.op {
                        op::IF => Self::truth(g[a]),
                        op::IFNOT => !Self::truth(g[a]),
                        _ => true,
                    };
                    if taken {
                        jumps += 1;
                        if jumps == RUNAWAY_JUMPS {
                            bail!("runaway loop counter hit limit of {RUNAWAY_JUMPS} jumps");
                        }
                        pc = st.jump as usize;
                        continue;
                    }
                }
                op::CALL0..=op::CALL8 => {
                    self.argc = usize::from(st.op - op::CALL0);
                    let callee = g[a] as usize;
                    if callee == 0 {
                        bail!("NULL function");
                    }
                    let Some(target) = self.progs.functions.get(callee) else { bail!("CALL outside the program") };
                    if target.first_statement < 0 {
                        let n = (-target.first_statement) as u32;
                        self.call_builtin(n, builtins).map_err(|e| e.context(format!("in built-in #{n}")))?;
                    } else if self.run_rule(callee, builtins)? {
                        // Done by its Rust rule ([`Vm::run_rule`]).
                    } else {
                        pc = self.enter(callee)?;
                        continue;
                    }
                }
                op::DONE | op::RETURN => {
                    for i in 0..3 {
                        g[OFS_RETURN + i] = g.get(a + i).copied().unwrap_or(0);
                    }
                    pc = self.leave()?;
                    if self.stack.len() <= exit_depth {
                        return Ok(());
                    }
                }
                op::STATE => {
                    let Some([self_g, time_g, nextthink, frame, think]) = self.state else { bail!("OP_STATE without self, time, nextthink, frame and think") };
                    let (frame_v, think_v) = (g[a], g[bb]);
                    let (ent, time) = (g[self_g as usize], f(g, time_g as usize));
                    self.set_field_float(ent, nextthink, time + 0.1);
                    self.set_field_int(ent, frame, frame_v as i32);
                    self.set_field_int(ent, think, think_v as i32);
                }
                other => bail!("opcode {other} is not run"),
            }
            pc += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progs::{Def, Function, Statement};

    /// A hand-made program: `statements` and `functions` (index 0 is the
    /// null function), `globals` initial values from slot 0, fields
    /// `nextthink`, `frame` and `think` at 0, 1, 2 and `origin` at 3.
    fn program(statements: Vec<Statement>, functions: Vec<Function>, globals: Vec<u32>, strings: &[u8]) -> Progs {
        let mut s = b"\0nextthink\0frame\0think\0origin\0self\0time\0".to_vec();
        let base = s.len() as i32;
        s.extend_from_slice(strings);
        let def = |kind, ofs, name| Def { kind, saved: false, ofs, name };
        Progs {
            crc: 0,
            statements,
            globals: vec![def(Type::Entity, 28, 30), def(Type::Float, 29, 35)],
            fields: vec![def(Type::Float, 0, 1), def(Type::Float, 1, 11), def(Type::Function, 2, 17), def(Type::Vector, 3, 23)],
            functions,
            strings: {
                let _ = base;
                s
            },
            initial_globals: {
                let mut g = globals;
                g.resize(64, 0);
                g
            },
            entity_fields: 6,
        }
    }

    fn st(op: u16, a: u16, b: u16, c: u16) -> Statement {
        Statement { op, a, b, c, jump: 0 }
    }
    fn jump(op: u16, a: u16, to: u32) -> Statement {
        Statement { op, a, b: 0, c: 0, jump: to }
    }
    fn func(first: i32, parm_start: u32, locals: u32, parms: &[u8]) -> Function {
        let mut parm_size = [0; 8];
        parm_size[..parms.len()].copy_from_slice(parms);
        Function { first_statement: first, parm_start, locals, name: 0, file: 0, num_parms: parms.len() as u32, parm_size }
    }
    fn fl(x: f32) -> u32 {
        x.to_bits()
    }

    /// Built-ins for the tests: #1 returns its first argument plus the
    /// argument count; #2 returns the temporary string "hi"; #3 records
    /// its string argument.
    #[derive(Default)]
    struct Test {
        seen: Vec<Vec<u8>>,
    }
    impl Builtins for Test {
        fn call(&mut self, vm: &mut Vm, number: u32) -> Result<()> {
            match number {
                1 => vm.set_return_float(vm.parm_float(0) + vm.argc as f32),
                2 => vm.set_return_string(b"hi"),
                3 => self.seen.push(vm.parm_string(0).to_vec()),
                n => bail!("no built-in #{n}"),
            }
            Ok(())
        }
    }

    /// The test rule: ten times the first argument plus the 9th, none
    /// past 100.
    fn rule_test(_: &RuleCtx, a: &[[u32; 3]]) -> Option<[u32; 3]> {
        let (x, ninth) = (f32::from_bits(a[0][0]), f32::from_bits(a[8][0]));
        (x <= 100.0).then(|| [(x * 10.0 + ninth).to_bits(), 0, 0])
    }
    /// A function's fingerprint stays when another build moves its
    /// locals, constants and strings, and changes with a constant's value
    /// or a string's text.
    #[test]
    fn fingerprints_follow_the_code_not_the_slots() {
        // `local1 = local0 * constant; parm0 = string`.
        let make = |locals: u32, constant: u16, string: u16, before: &[u8], value: f32, text: &[u8]| {
            let mut g = vec![0; 64];
            g[constant as usize] = fl(value);
            g[string as usize] = (b"\0nextthink\0frame\0think\0origin\0self\0time\0".len() + before.len()) as u32;
            let strings = [before, text, b"\0"].concat();
            let code = vec![st(0, 0, 0, 0), st(1, locals as u16, constant, locals as u16 + 1), st(33, string, 4, 0), st(0, 0, 0, 0)];
            program(code, vec![func(0, 0, 0, &[]), func(1, locals, 2, &[1])], g, &strings).fingerprint(1).unwrap()
        };
        let first = make(40, 50, 51, b"", 2.0, b"hi");
        assert_eq!(first, make(44, 60, 62, b"other\0", 2.0, b"hi"));
        assert_ne!(first, make(40, 50, 51, b"", 3.0, b"hi"));
        assert_ne!(first, make(40, 50, 51, b"", 2.0, b"ho"));
    }

    /// The fingerprint of the test program's `rule_test`.
    const RULE_TEST_CODE: u64 = 0x45eb_25d4_f297_985a;
    static RULES: &[Rule] = &[
        Rule { function: "rule_test", cvar: "", code: RULE_TEST_CODE, parms: &[1; 9], returns: 1, fields: &[], globals: &[], calls: &[], strings: &[], run: RuleRun::Reads(rule_test) },
        Rule { function: "missing", cvar: "", code: 0, parms: &[1], returns: 1, fields: &[], globals: &[], calls: &[], strings: &[], run: RuleRun::Reads(rule_test) },
        Rule { function: "rule_test", cvar: "", code: RULE_TEST_CODE, parms: &[3], returns: 1, fields: &[], globals: &[], calls: &[], strings: &[], run: RuleRun::Reads(rule_test) },
        Rule { function: "rule_test", cvar: "", code: RULE_TEST_CODE ^ 1, parms: &[1; 9], returns: 1, fields: &[], globals: &[], calls: &[], strings: &[], run: RuleRun::Reads(rule_test) },
        Rule { function: "rule_test", cvar: "", code: RULE_TEST_CODE, parms: &[1; 9], returns: 1, fields: &["no_such_field"], globals: &[], calls: &[], strings: &[], run: RuleRun::Reads(rule_test) },
    ];

    #[test]
    fn rules_stand_in_for_quakec_functions_by_mode() {
        // caller (1): rule_test(x, 0 ... 0, 2), x in slot 30, the 9th
        // argument in `EXTPARM#0` (slot 36). rule_test (2) copies it into
        // its slot 48, then returns p0 + p8: QuakeC gives x + 2, Rust
        // 10x + 2.
        let code = vec![
            st(op::DONE, 0, 0, 0),
            st(op::STORE_F, 30, OFS_PARM0 as u16, 0), // 1
            st(op::STORE_F, 31, 36, 0),               // 2: 9th argument
            st(op::CALL0 + 8, 32, 0, 0),              // 3
            st(op::STORE_F, OFS_RETURN as u16, 60, 0), // 4
            st(op::RETURN, 60, 0, 0),                 // 5
            st(op::STORE_F, 36, 48, 0),               // 6: rule_test
            st(op::ADD_F, 40, 48, 50),                // 7
            st(op::RETURN, 50, 0, 0),                 // 8
        ];
        let name = b"\0nextthink\0frame\0think\0origin\0self\0time\0".len() as i32;
        let mut g = vec![0; 33];
        g[30] = fl(5.0);
        g[31] = fl(2.0);
        g[32] = 2;
        let mut callee = func(6, 40, 11, &[1; 8]);
        callee.name = name;
        let mut progs = program(code, vec![func(0, 0, 0, &[]), func(1, 0, 0, &[]), callee], g, b"rule_test\0EXTPARM#0\0");
        progs.globals.push(Def { kind: Type::Vector, saved: false, ofs: 36, name: name + 10 });
        let mut vm = Vm::new(progs, &[], &[], 4);
        assert_eq!(vm.progs.fingerprint(2).map(|h| format!("{h:#x}")), Some(format!("{RULE_TEST_CODE:#x}")));
        assert_eq!(
            vm.install_rules(RULES),
            [
                ("missing", "not in the program"),
                ("rule_test", "other parameters"),
                ("rule_test", "its QuakeC code is not the one ported"),
                ("rule_test", "a field, global, function or string it uses is missing")
            ]
        );
        let run = |vm: &mut Vm, mode| {
            vm.rules[0].mode = mode;
            vm.execute(1, &mut Test::default()).unwrap();
            vm.float(OFS_RETURN)
        };
        assert_eq!(run(&mut vm, RuleMode::Rust), 52.0);
        assert_eq!(run(&mut vm, RuleMode::Compare), 7.0);
        assert_eq!(run(&mut vm, RuleMode::QuakeC), 7.0);
        let r = &vm.rules[0];
        assert_eq!((r.calls, r.rust, r.mismatches, r.invalid), (2, 1, 1, 0));
        assert_eq!(vm.rule_log, ["Rust rule rule_test differs: QuakeC 7, Rust 52, for (5, 0, 0, 0, 0, 0, 0, 0, 2)"]);
        // No Rust result: the QuakeC code runs.
        vm.set_float(30, 500.0);
        assert_eq!(run(&mut vm, RuleMode::Rust), 502.0);
        assert_eq!(vm.rules[0].invalid, 1);
    }

    #[test]
    fn recursion_keeps_each_calls_locals() {
        // fact(n) at function 1, its parameter in slot 40, a temporary
        // in 41: if (n <= 1) return 1; return n * fact(n - 1).
        let code = vec![
            st(op::DONE, 0, 0, 0),
            st(op::LE, 40, 30, 41),       // 1: t = n <= 1
            jump(op::IFNOT, 41, 4),       // 2
            st(op::RETURN, 30, 0, 0),     // 3: return 1
            st(op::SUB_F, 40, 30, 4),     // 4: parm0 = n - 1
            st(op::CALL0 + 1, 31, 0, 0),      // 5: fact(parm0)
            st(op::MUL_F, 40, 1, 42),     // 6: n * return
            st(op::RETURN, 42, 0, 0),     // 7
        ];
        let mut g = vec![0; 32];
        g[30] = fl(1.0);
        g[31] = 1; // the function fact
        let progs = program(code, vec![func(0, 0, 0, &[]), func(1, 40, 3, &[1])], g, b"");
        let mut vm = Vm::new(progs, &[], &[], 4);
        vm.set_float(OFS_PARM0, 6.0);
        vm.execute(1, &mut Test::default()).unwrap();
        assert_eq!(vm.float(OFS_RETURN), 720.0);
    }

    #[test]
    fn builtins_get_their_arguments_and_strings() {
        let code = vec![
            st(op::DONE, 0, 0, 0),
            st(op::STORE_F, 30, OFS_PARM0 as u16, 0), // 1: parm0 = 5
            st(op::CALL0 + 2, 31, 0, 0),                  // 2: #1(5, x): 5 + 2
            st(op::STORE_F, 1, 40, 0),                // 3
            st(op::CALL0, 32, 0, 0),                  // 4: #2: "hi"
            st(op::EQ_S, 1, 33, 50),                  // 5: == "hi" (constant)
            st(op::STORE_S, 1, OFS_PARM0 as u16, 0),  // 6
            st(op::CALL0 + 1, 34, 0, 0),                  // 7: #3("hi")
            st(op::NOT_S, 35, 0, 51),                 // 8: !"" is true
            st(op::RETURN, 40, 0, 0),                 // 9
        ];
        let strings_at = b"\0nextthink\0frame\0think\0origin\0self\0time\0".len() as u32; // after the test program's own names
        let mut g = vec![0; 36];
        g[30] = fl(5.0);
        g[31] = 2;
        g[32] = 3;
        g[33] = strings_at;
        g[34] = 4;
        g[35] = strings_at + 3; // ""
        let functions = vec![func(0, 0, 0, &[]), func(1, 40, 3, &[]), func(-1, 0, 0, &[]), func(-2, 0, 0, &[]), func(-3, 0, 0, &[])];
        let progs = program(code, functions, g, b"hi\0\0");
        assert_eq!(progs.string(strings_at as i32), b"hi");
        let mut vm = Vm::new(progs, &[], &[], 4);
        let mut b = Test::default();
        vm.execute(1, &mut b).unwrap();
        assert_eq!(vm.float(OFS_RETURN), 7.0);
        assert_eq!((vm.float(50), vm.float(51)), (1.0, 1.0));
        assert_eq!(b.seen, [b"hi".to_vec()]);
        // The temporary string ended with the run.
        assert!(vm.temp.is_empty());
    }

    /// The fingerprint of the test program's `echo`.
    const ECHO_CODE: u64 = 0x8324_ceab_44bc_a88f;
    static ECHO: &[Rule] = &[Rule {
        function: "echo",
        cvar: "",
        code: ECHO_CODE,
        parms: &[1],
        returns: 1,
        fields: &[],
        globals: &[],
        calls: &["adder"],
        strings: &[],
        run: RuleRun::Acts(giving_up),
    }];

    /// `echo`'s rule: calls `adder(7)`, then leaves the call to the
    /// QuakeC.
    fn giving_up(env: &mut RuleEnv, _: &[[u32; 3]]) -> Result<Option<[u32; 3]>> {
        env.call(0, &[[fl(7.0), 0, 0]])?;
        Ok(None)
    }

    /// A rule that calls a function with an argument, then leaves its
    /// call to the QuakeC, has its own arguments put back: the QuakeC
    /// reads its own, not the last one the rule passed.
    #[test]
    fn rules_giving_up_leave_the_quakec_its_arguments() {
        // echo (1) returns its parameter; adder (2) is built-in #1.
        let code = vec![st(op::DONE, 0, 0, 0), st(op::RETURN, 40, 0, 0)];
        let name = b"\0nextthink\0frame\0think\0origin\0self\0time\0".len() as i32;
        let (mut echo, mut adder) = (func(1, 40, 1, &[1]), func(-1, 0, 0, &[1]));
        (echo.name, adder.name) = (name, name + 5);
        let progs = program(code, vec![func(0, 0, 0, &[]), echo, adder], vec![0; 48], b"echo\0adder\0");
        let mut vm = Vm::new(progs, &[], &[], 4);
        assert_eq!(vm.progs.fingerprint(1).map(|h| format!("{h:#x}")), Some(format!("{ECHO_CODE:#x}")));
        assert!(vm.install_rules(ECHO).is_empty());
        assert_eq!(vm.call(1, &[[fl(3.0), 0, 0]], &mut Test::default()).unwrap()[0], fl(3.0));
        assert_eq!((vm.rules[0].calls, vm.rules[0].invalid), (1, 1));
    }

    /// The fingerprint of the test program's `acting`.
    const ACTING_CODE: u64 = 0x9e78_edd7_30ae_4354;
    static ACTING: &[Rule] = &[Rule {
        function: "acting",
        cvar: "",
        code: ACTING_CODE,
        parms: &[],
        returns: 1,
        fields: &[],
        globals: &[],
        calls: &["giver"],
        strings: &[],
        run: RuleRun::Acts(acting),
    }];

    /// `acting`'s rule: `giver()` twice, 1 if both still read `"hi"`.
    fn acting(env: &mut RuleEnv, _: &[[u32; 3]]) -> Result<Option<[u32; 3]>> {
        let first = env.call(0, &[])?[0];
        let second = env.call(0, &[])?[0];
        let kept = first != second && env.vm.string(first as i32) == b"hi" && env.vm.string(second as i32) == b"hi";
        Ok(Some([fl(if kept { 1.0 } else { 0.0 }), 0, 0]))
    }

    /// A rule's calls to QuakeC with none below keep their temporary
    /// strings (a function's `strcat` result) until the outermost call
    /// ends, which drops them, as when the QuakeC runs it all.
    #[test]
    fn rules_keep_their_calls_temporary_strings_to_their_end() {
        // acting (1) does nothing in QuakeC; giver (2) returns #2: "hi".
        let code = vec![
            st(op::DONE, 0, 0, 0),
            st(op::DONE, 0, 0, 0),       // 1: acting
            st(op::CALL0, 31, 0, 0),     // 2: giver
            st(op::RETURN, 1, 0, 0),     // 3
        ];
        let name = b"\0nextthink\0frame\0think\0origin\0self\0time\0".len() as i32;
        let mut g = vec![0; 32];
        g[31] = 3;
        let (mut acting, mut giver) = (func(1, 40, 0, &[]), func(2, 44, 0, &[]));
        (acting.name, giver.name) = (name, name + 7);
        let progs = program(code, vec![func(0, 0, 0, &[]), acting, giver, func(-2, 0, 0, &[])], g, b"acting\0giver\0");
        let mut vm = Vm::new(progs, &[], &[], 4);
        assert_eq!(vm.progs.fingerprint(1).map(|h| format!("{h:#x}")), Some(format!("{ACTING_CODE:#x}")));
        assert!(vm.install_rules(ACTING).is_empty());
        assert_eq!(vm.call(1, &[], &mut Test::default()).unwrap()[0], fl(1.0));
        assert_eq!(vm.rules[0].rust, 1);
        assert_eq!(vm.temp_strings_len(), 0);
    }

    /// A rule following a chain that closes on itself (entity 1's
    /// `nextthink` is 1) stops with an error.
    #[test]
    fn rules_following_a_closed_chain_stop() {
        static CLOSED: &[Rule] = &[Rule {
            function: "acting",
            cvar: "",
            code: ACTING_CODE,
            parms: &[],
            returns: 0,
            fields: &["nextthink"],
            globals: &[],
            calls: &[],
            strings: &[],
            run: RuleRun::Acts(|env, _| {
                let mut e = 1;
                while e != 0 {
                    e = env.field(e, 0)?;
                }
                Ok(Some([0; 3]))
            }),
        }];
        let name = b"\0nextthink\0frame\0think\0origin\0self\0time\0".len() as i32;
        let mut acting = func(1, 40, 0, &[]);
        acting.name = name;
        let mut vm = Vm::new(program(vec![st(op::DONE, 0, 0, 0); 2], vec![func(0, 0, 0, &[]), acting], vec![0; 32], b"acting\0"), &[], &[], 4);
        assert!(vm.install_rules(CLOSED).is_empty());
        let nextthink = vm.progs.field("nextthink").unwrap().ofs;
        let at = (vm.entity_fields + nextthink) as usize;
        vm.fields[at] = 1;
        let error = vm.call(1, &[], &mut Test::default()).unwrap_err();
        assert!(error.root_cause().to_string().contains("runaway loop"), "{error:#}");
        vm.fields[at] = 0;
        assert!(vm.call(1, &[], &mut Test::default()).is_ok());
    }

    /// A rule that only reads, following such a chain, gives no result:
    /// the QuakeC runs instead.
    #[test]
    fn reading_rules_following_a_closed_chain_stop() {
        static CLOSED: &[Rule] = &[Rule {
            function: "acting",
            cvar: "",
            code: ACTING_CODE,
            parms: &[],
            returns: 0,
            fields: &["nextthink"],
            globals: &[],
            calls: &[],
            strings: &[],
            run: RuleRun::Reads(|ctx, _| {
                let mut e = 1;
                while e != 0 {
                    e = ctx.field(e, 0)?;
                }
                Some([0; 3])
            }),
        }];
        let name = b"\0nextthink\0frame\0think\0origin\0self\0time\0".len() as i32;
        let mut acting = func(1, 40, 0, &[]);
        acting.name = name;
        let mut vm = Vm::new(program(vec![st(op::DONE, 0, 0, 0); 2], vec![func(0, 0, 0, &[]), acting], vec![0; 32], b"acting\0"), &[], &[], 4);
        assert!(vm.install_rules(CLOSED).is_empty());
        let nextthink = vm.progs.field("nextthink").unwrap().ofs;
        let at = (vm.entity_fields + nextthink) as usize;
        vm.fields[at] = 1;
        vm.call(1, &[], &mut Test::default()).unwrap();
        assert_eq!((vm.rules[0].rust, vm.rules[0].invalid), (0, 1));
        vm.fields[at] = 0;
        vm.call(1, &[], &mut Test::default()).unwrap();
        assert_eq!((vm.rules[0].rust, vm.rules[0].invalid), (1, 1));
    }

    /// A rule calling itself without end stops with the QuakeC's error,
    /// on a stack of the size servers run with, and the VM goes on.
    #[test]
    fn rules_without_end_stop_at_the_stack_limit() {
        let endless = || {
            static ENDLESS: &[Rule] =
                &[Rule { function: "acting", cvar: "", code: ACTING_CODE, parms: &[], returns: 1, fields: &[], globals: &[], calls: &["acting"], strings: &[], run: RuleRun::Acts(|env, _| env.call(0, &[]).map(Some)) }];
            let code = vec![st(op::DONE, 0, 0, 0), st(op::DONE, 0, 0, 0)];
            let name = b"\0nextthink\0frame\0think\0origin\0self\0time\0".len() as i32;
            let mut acting = func(1, 40, 0, &[]);
            acting.name = name;
            let mut vm = Vm::new(program(code, vec![func(0, 0, 0, &[]), acting], vec![0; 32], b"acting\0"), &[], &[], 4);
            assert!(vm.install_rules(ENDLESS).is_empty());
            for _ in 0..2 {
                assert_eq!(vm.call(1, &[], &mut Test::default()).unwrap_err().root_cause().to_string(), "stack overflow");
                assert_eq!(vm.acting, 0);
            }
        };
        std::thread::Builder::new().stack_size(crate::host::STACK_SIZE).spawn(endless).unwrap().join().unwrap();
    }

    /// Temporary strings: past the old 1 MiB in one run, as the engine's
    /// growing buffer; an empty one is the last one's ending zero.
    #[test]
    fn temporary_strings_grow_and_empty_ones_take_no_room() {
        let progs = program(vec![st(op::DONE, 0, 0, 0)], vec![func(0, 0, 0, &[])], vec![0; 30], b"");
        let mut vm = Vm::new(progs, &[], &[], 1);
        let chunk = vec![b'x'; 4096];
        let mut last = 0;
        for _ in 0..512 {
            last = vm.temp_string(&chunk);
        }
        assert!(vm.temp_strings_len() > 2 << 20 && vm.warnings.is_empty());
        assert_eq!(vm.string(last), &chunk[..]);
        let len = vm.temp_strings_len();
        let empty = vm.temp_string(b"");
        assert_eq!((vm.string(empty), vm.temp_strings_len()), (&b""[..], len));
        vm.truncate_temp_strings(0);
        let first = vm.temp_string(b"");
        assert_eq!(vm.string(first), b"");
    }

    #[test]
    fn fields_are_read_and_written_through_addresses() {
        let code = vec![
            st(op::DONE, 0, 0, 0),
            st(op::ADDRESS, 30, 31, 40),  // 1: &ent1.origin
            st(op::STOREP_V, 32, 40, 0),  // 2: = (1 2 3)
            st(op::LOAD_V, 30, 31, 43),   // 3
            st(op::ADDRESS, 35, 36, 46),  // 4: &world.frame
            st(op::STOREP_F, 37, 46, 0),  // 5: a warning, as DarkPlacesRM
            st(op::RETURN, 43, 0, 0),     // 6
        ];
        let mut g = vec![0; 38];
        g[30] = 1;
        g[31] = 3;
        g[32..35].copy_from_slice(&[fl(1.0), fl(2.0), fl(3.0)]);
        g[35] = 0;
        g[36] = 1;
        g[37] = fl(9.0);
        let progs = program(code, vec![func(0, 0, 0, &[]), func(1, 40, 6, &[])], g, b"");
        let mut vm = Vm::new(progs, &[("health", Type::Float)], &[("frametime", Type::Float)], 4);
        assert_eq!((vm.entity_fields, vm.progs.field("health").map(|d| d.ofs)), (7, Some(6)));
        assert!(vm.progs.global("frametime").is_some());
        vm.execute(1, &mut Test::default()).unwrap();
        assert_eq!(vm.vector(OFS_RETURN), [1.0, 2.0, 3.0]);
        assert_eq!(vm.field_vector(1, 3), [1.0, 2.0, 3.0]);
        assert_eq!(vm.field_float(0, 1), 9.0);
        assert_eq!(vm.warnings, ["assignment to world.frame (field 1)"]);
    }

    #[test]
    fn errors_unwind_and_the_vm_runs_again() {
        // 1: an endless loop; 2: a read of entity 99; 3: a null call;
        // 4: division by zero is 0 and -0 is false.
        let code = vec![
            st(op::DONE, 0, 0, 0),
            jump(op::GOTO, 0, 1),
            st(op::LOAD_F, 30, 31, 40),
            st(op::CALL0, 31, 0, 0),
            st(op::DIV_F, 32, 31, 40),
            jump(op::IF, 33, 7),
            st(op::RETURN, 40, 0, 0),
            st(op::RETURN, 32, 0, 0),
        ];
        let mut g = vec![0; 34];
        g[30] = 99;
        g[32] = fl(3.0);
        g[33] = fl(-0.0);
        let f = |first| func(first, 40, 2, &[]);
        let progs = program(code, vec![func(0, 0, 0, &[]), f(1), f(2), f(3), f(4)], g, b"");
        let mut vm = Vm::new(progs, &[], &[], 4);
        let mut b = Test::default();
        let e = vm.execute(1, &mut b).unwrap_err();
        assert!(format!("{e:#}").contains("runaway loop"), "{e:#}");
        assert!(format!("{:#}", vm.execute(2, &mut b).unwrap_err()).contains("out of bounds edict"));
        assert!(format!("{:#}", vm.execute(3, &mut b).unwrap_err()).contains("NULL function"));
        assert!(vm.stack.is_empty() && vm.locals.is_empty());
        vm.execute(4, &mut b).unwrap();
        assert_eq!(vm.float(OFS_RETURN), 0.0);
    }

    #[test]
    fn op_state_sets_the_think() {
        let code = vec![st(op::DONE, 0, 0, 0), st(op::STATE, 30, 31, 0), st(op::RETURN, 0, 0, 0)];
        let mut g = vec![0; 32];
        g[28] = 2; // self
        g[29] = fl(10.0); // time
        g[30] = fl(4.0);
        g[31] = 1;
        let progs = program(code, vec![func(0, 0, 0, &[]), func(1, 40, 0, &[])], g, b"");
        let mut vm = Vm::new(progs, &[], &[], 4);
        vm.execute(1, &mut Test::default()).unwrap();
        assert_eq!((vm.field_float(2, 0), vm.field_float(2, 1), vm.field_int(2, 2)), (10.1, 4.0, 1));
    }

    #[test]
    fn engine_strings_live_until_freed() {
        let progs = program(vec![st(op::DONE, 0, 0, 0)], vec![func(0, 0, 0, &[])], vec![], b"");
        let mut vm = Vm::new(progs, &[], &[], 1);
        let a = vm.alloc_string(b"zone");
        assert_eq!((a & KNOWN_STRING_BASE != 0, vm.string(a)), (true, &b"zone"[..]));
        vm.free_string(a);
        assert_eq!(vm.string(a), b"");
        assert_eq!(vm.alloc_string(b"again"), a);
        vm.free_string(5);
        assert_eq!(vm.warnings.len(), 1);
    }

    /// A string constant kept as the tail of a longer one (gmqcc's
    /// `"\n"` at the end of `"…!\n"`) is found where a global points.
    #[test]
    fn string_constants_found_as_tails() {
        // The fixed names take 40 bytes: "bye!\n" starts there.
        let mut globals = vec![0; 64];
        globals[50] = 44;
        let p = program(vec![], vec![], globals, b"bye!\n\0");
        assert_eq!(p.constant_string(b"\n"), None);
        assert_eq!(p.string_constant_value(b"\n"), Some(44));
        assert_eq!(p.string_constant_value(b"bye!\n"), Some(40));
        assert_eq!(p.string_constant_value(b"zz"), None);
    }

}

/// Rexuiz's own `progs.dat`, from the game data in `~/Rexuiz/data`.
#[cfg(test)]
mod real {
    use super::*;

    /// Built-ins that refuse every call: a run that needs one stops.
    struct None_;
    impl Builtins for None_ {
        fn call(&mut self, _: &mut Vm, number: u32) -> Result<()> {
            bail!("built-in #{number} is not there yet")
        }
    }

    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn rexuiz_progs_load_and_run() {
        let home = std::env::var("HOME").unwrap();
        let mut vfs = rexuiz_assets::vfs::Vfs::new();
        vfs.mount_game_dir(std::path::Path::new(&format!("{home}/Rexuiz/data"))).unwrap();
        let data = vfs.read("progs.dat").expect("progs.dat");
        let progs = Progs::parse(&data).unwrap();
        assert_eq!(progs.crc, 5927);
        // The functions the engine calls (`PRVM_ED_FindFunction` in
        // `SV_VM_Setup`).
        for name in ["main", "StartFrame", "PlayerPreThink", "PlayerPostThink", "ClientKill", "ClientConnect", "PutClientInServer", "ClientDisconnect", "SetNewParms", "SetChangeParms", "spawnfunc_worldspawn"] {
            assert!(progs.function(name).is_some(), "{name}");
        }
        let builtins = progs.functions.iter().filter(|f| f.first_statement < 0).count();
        println!("{} statements, {} functions ({builtins} built-ins), {} fields", progs.statements.len(), progs.functions.len(), progs.entity_fields);

        // Every function that calls nothing, with zero arguments: the
        // VM must run each to its end or stop on a QuakeC error.
        let calls_nothing: Vec<usize> = (1..progs.functions.len())
            .filter(|&i| {
                let f = &progs.functions[i];
                f.first_statement > 0 && {
                    let mut s = f.first_statement as usize;
                    let mut ok = true;
                    while s < progs.statements.len() {
                        let op = progs.statements[s].op;
                        if (op::CALL0..=op::CALL8).contains(&op) {
                            ok = false;
                            break;
                        }
                        if op == op::DONE || (s > f.first_statement as usize && progs.functions.iter().any(|g| g.first_statement == s as i32)) {
                            break;
                        }
                        s += 1;
                    }
                    ok
                }
            })
            .collect();
        let mut vm = Vm::new(progs, &[], &[], 64);
        let start = std::time::Instant::now();
        let (mut ran, mut stopped) = (0, Vec::new());
        for &f in &calls_nothing {
            match vm.execute(f, &mut None_) {
                Ok(()) => ran += 1,
                Err(e) => stopped.push(format!("{e:#}")),
            }
        }
        println!("{} call-free functions: {ran} ran, {} stopped, in {:?}", calls_nothing.len(), stopped.len(), start.elapsed());
        for s in stopped.iter().take(5) {
            println!("  {s}");
        }
        assert!(ran > 100);
        assert!(vm.stack.is_empty() && vm.locals.is_empty());
    }
}
