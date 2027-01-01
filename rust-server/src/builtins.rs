//! The engine's built-in functions, by number (`vm_sv_builtins` in
//! `svvm_cmds.c`, most of them from `prvm_cmds.c`).
//!
//! Each follows DarkPlacesRM's: its arguments, its result and its
//! warnings. What reaches the clients (prints, sounds, effects, network
//! messages) is not sent yet: those built-ins take their arguments and
//! do nothing until the server talks to clients. A number the program
//! declares but the server does not know stops the program with an
//! error, as an outdated engine does.

use anyhow::{Result, bail};
use rexuiz_assets::math::{self, Vec3, atof};
use rexuiz_assets::protocol::svc;
use rexuiz_assets::text;

use crate::net::PROTOCOL;
use crate::progs::Type;
use crate::server::{Engine, OpenFile};
use crate::vm::{Builtins, Vm};
use crate::world::kind;

/// `VM_STRINGTEMP_LENGTH`: the longest text a built-in builds.
const STRING_TEMP_LENGTH: usize = 16384;

/// `FL_ONGROUND`.
const FL_ONGROUND: i32 = 512;

/// `VM_VarString`: arguments `first`.. joined, as `strcat` and its kin
/// read them.
fn var_string(vm: &Vm, first: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for i in first..vm.argc {
        out.extend_from_slice(vm.parm_string(i));
    }
    out.truncate(STRING_TEMP_LENGTH - 1);
    out
}

fn lossy(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// `ftos`: whole numbers without decimals, others with six.
pub fn ftos(v: f32) -> String {
    if (v as i32) as f32 == v { format!("{v:.0}") } else { format!("{v:.6}") }
}

/// `vtos`: `'%5.1f %5.1f %5.1f'`.
pub fn vtos(v: Vec3) -> String {
    format!("'{:5.1} {:5.1} {:5.1}'", v[0], v[1], v[2])
}

/// `Math_atov`: up to three numbers, the rest 0, with or without the
/// quotes `vtos` adds.
fn atov(s: &[u8]) -> Vec3 {
    let text = lossy(s);
    let mut v = [0.0; 3];
    for (i, w) in text.split(|c: char| c.is_whitespace() || c == '\'').filter(|w| !w.is_empty()).take(3).enumerate() {
        v[i] = atof(w);
    }
    v
}

/// The local time's seconds ahead of UTC at `unix`, and its zone's name
/// (`localtime`). Elsewhere than on Unix, UTC's.
fn local_zone(unix: i64) -> (i64, String) {
    #[cfg(unix)]
    {
        // SAFETY: `localtime_r` fills the `tm` it is given, for which all
        // zeros are valid, or returns null; `tm_zone` is then a C string
        // that lives as long as the program's time zone, copied at once.
        unsafe {
            let mut tm: libc::tm = std::mem::zeroed();
            let time = unix as libc::time_t;
            if !libc::localtime_r(&time, &mut tm).is_null() && !tm.tm_zone.is_null() {
                let name = std::ffi::CStr::from_ptr(tm.tm_zone).to_string_lossy().into_owned();
                return (i64::from(tm.tm_gmtoff), name);
            }
        }
    }
    let _ = unix;
    (0, "GMT".into())
}

/// `strftime`'s fields of a time in seconds since 1970, in the zone
/// `ahead` seconds ahead of UTC named `zone`.
fn strftime(format: &[u8], unix: i64, (ahead, zone): (i64, &str)) -> Vec<u8> {
    let utc = unix;
    let unix = unix + ahead;
    let days = unix.div_euclid(86400);
    let secs = unix.rem_euclid(86400);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let before = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334][(month - 1) as usize];
    let yday = before + day - 1 + i64::from(leap && month > 2);
    let weekday = (days + 4).rem_euclid(7);
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    let mut out = Vec::new();
    let mut it = format.iter();
    while let Some(&c) = it.next() {
        if c != b'%' {
            out.push(c);
            continue;
        }
        let field = match it.next() {
            Some(b'Y') => year.to_string(),
            Some(b'y') => format!("{:02}", year % 100),
            Some(b'm') => format!("{month:02}"),
            Some(b'd') => format!("{day:02}"),
            Some(b'e') => format!("{day:2}"),
            Some(b'H') => format!("{h:02}"),
            Some(b'I') => format!("{:02}", (h + 11) % 12 + 1),
            Some(b'p') => (if h < 12 { "AM" } else { "PM" }).into(),
            Some(b'M') => format!("{m:02}"),
            Some(b'S') => format!("{s:02}"),
            Some(b'j') => format!("{:03}", yday + 1),
            Some(b'a') => DAYS[weekday as usize][..3].into(),
            Some(b'A') => DAYS[weekday as usize].into(),
            Some(b'b') => MONTHS[(month - 1) as usize][..3].into(),
            Some(b'B') => MONTHS[(month - 1) as usize].into(),
            Some(b'F') => format!("{year}-{month:02}-{day:02}"),
            Some(b'T') => format!("{h:02}:{m:02}:{s:02}"),
            Some(b's') => utc.to_string(),
            Some(b'w') => weekday.to_string(),
            Some(b'Z') => zone.into(),
            Some(b'%') => "%".into(),
            Some(&other) => format!("%{}", other as char),
            None => "%".into(),
        };
        out.extend(field.bytes());
    }
    out
}

/// `PRVM_UglyValueString`: a field's value as text, as entity files and
/// `getentityfieldstring` write it.
fn ugly_value(vm: &Vm, kind: Type, entity: u32, ofs: u32) -> Vec<u8> {
    match kind {
        Type::String => {
            let mut out = Vec::new();
            for &c in vm.string(vm.field_int(entity, ofs)) {
                match c {
                    b'\n' => out.extend(b"\\n"),
                    b'\r' => out.extend(b"\\r"),
                    b'\\' => out.extend(b"\\\\"),
                    b'"' => out.extend(b"\\\""),
                    c => out.push(c),
                }
            }
            out
        }
        Type::Entity => vm.field_int(entity, ofs).to_string().into_bytes(),
        Type::Function => {
            let f = vm.field_int(entity, ofs) as usize;
            vm.progs.functions.get(f).map_or_else(Vec::new, |f| vm.progs.string(f.name).to_vec())
        }
        Type::Field => {
            let target = vm.field_int(entity, ofs) as u32;
            let name = vm.progs.fields.iter().find(|d| d.ofs == target).map_or(&b""[..], |d| vm.progs.string(d.name));
            [b".", name].concat()
        }
        Type::Void => b"void".to_vec(),
        Type::Float => text::format_g(f64::from(vm.field_float(entity, ofs)), 9).into_bytes(),
        Type::Vector => vm.field_vector(entity, ofs).map(|c| text::format_g(f64::from(c), 9)).join(" ").into_bytes(),
        Type::Pointer | Type::Other(_) => format!("bad type {}", type_number(kind)).into_bytes(),
    }
}

fn type_number(kind: Type) -> u16 {
    match kind {
        Type::Void => 0,
        Type::String => 1,
        Type::Float => 2,
        Type::Vector => 3,
        Type::Entity => 4,
        Type::Field => 5,
        Type::Function => 6,
        Type::Pointer => 7,
        Type::Other(n) => n,
    }
}

impl Engine {
    /// Argument `n` as an entity number (`PRVM_G_EDICT`); one past the
    /// entities is an error, as in DarkPlacesRM.
    pub(crate) fn edict(&self, vm: &Vm, n: usize) -> Result<u32> {
        let e = vm.parm(n);
        if e < 0 || e as u32 >= vm.max_edicts {
            bail!("{}: bad entity number {e}", vm.function_name());
        }
        Ok(e as u32)
    }

    /// The `self` entity.
    fn self_edict(&self, vm: &Vm) -> u32 {
        vm.int(self.globals.self_ as usize).max(0) as u32
    }

    /// Whether entity `e` may be changed: not the world nor a free one
    /// (else a warning naming `what`).
    fn modifiable(&self, vm: &mut Vm, e: u32, what: &str) -> bool {
        if e == 0 {
            vm.warn(format!("{what}: can not modify world entity"));
            false
        } else if self.is_free(e) {
            vm.warn(format!("{what}: can not modify free entity"));
            false
        } else {
            true
        }
    }

    /// `VM_SetTraceGlobals`.
    fn set_trace_globals(&self, vm: &mut Vm, t: &crate::world::TraceResult) {
        let g = self.globals;
        let tr = &t.trace;
        let flag = |b: bool| if b { 1.0 } else { 0.0 };
        vm.set_float(g.trace_allsolid as usize, flag(tr.all_solid));
        vm.set_float(g.trace_startsolid as usize, flag(tr.start_solid));
        vm.set_float(g.trace_fraction as usize, tr.fraction);
        vm.set_float(g.trace_inwater as usize, 0.0);
        vm.set_float(g.trace_inopen as usize, 0.0);
        vm.set_vector(g.trace_endpos as usize, tr.end);
        vm.set_vector(g.trace_plane_normal as usize, tr.normal);
        vm.set_float(g.trace_plane_dist as usize, math::dot(tr.normal, tr.end));
        vm.set_int(g.trace_ent as usize, t.ent.unwrap_or(0) as i32);
        vm.set_float(g.trace_dpstartcontents as usize, t.start_contents as f32);
        vm.set_float(g.trace_dphitcontents as usize, tr.contents as f32);
        vm.set_float(g.trace_dphitq3surfaceflags as usize, tr.surface_flags as f32);
        vm.set_int(g.trace_dphittexturename as usize, 0);
    }

    /// `find`, `findfloat`, `findflags`: the next entity after argument 0
    /// whose field (argument 1) matches.
    fn find_next(&self, vm: &Vm, matches: impl Fn(&Vm, u32) -> bool) -> Result<i32> {
        let start = self.edict(vm, 0)?;
        Ok((start + 1..self.num_edicts).find(|&e| !self.is_free(e) && matches(vm, e)).map_or(0, |e| e as i32))
    }

    /// `findchain*`: every matching entity, linked through the chain
    /// field (argument `chain_arg`, else `.chain`) from the last to the
    /// first; returns the first.
    fn find_chain(&self, vm: &mut Vm, chain_arg: usize, matches: impl Fn(&Vm, u32) -> bool) -> Result<i32> {
        let chain_field = if vm.argc > chain_arg { vm.parm(chain_arg) as u32 } else { self.fields.chain };
        if chain_field == u32::MAX {
            bail!("findchain: the program has no chain field");
        }
        let mut chain = 0;
        for e in 1..self.num_edicts {
            if self.is_free(e) || !matches(vm, e) {
                continue;
            }
            vm.set_field_int(e, chain_field, chain);
            chain = e as i32;
        }
        Ok(chain)
    }

    fn buffer(&mut self, vm: &Vm, n: usize) -> Option<&mut crate::server::StringBuffer> {
        let i = vm.parm_float(n) as i32;
        usize::try_from(i).ok().and_then(|i| self.buffers.get_mut(i)).and_then(Option::as_mut)
    }

    /// `BufStr_Shrink`: no empty slots at the end.
    fn shrink(buffer: &mut crate::server::StringBuffer) {
        while buffer.last().is_some_and(Option::is_none) {
            buffer.pop();
        }
    }

    /// `VM_SV_spawnclient`: the first free player slot as a bot
    /// (`SV_ConnectClient` without a connection); the world when all are
    /// taken. The program calls `ClientConnect` itself, so the slot is
    /// marked as if it had run: `ClientDisconnect` then runs when the bot
    /// leaves, and Rexuiz removes its body, akimbo ghosts and weapons.
    /// Without it, they stayed in the map as frozen players.
    fn spawn_client(&mut self, vm: &mut Vm) -> Result<i32> {
        let Some(slot) = self.clients.iter().position(|c| !c.active) else { return Ok(0) };
        self.connect_client(vm, slot, None)?;
        self.clients[slot].client_connect_called = true;
        Ok(slot as i32 + 1)
    }

    /// The slot of entity `e` if it is an active client's.
    fn client_slot(&self, e: i32) -> Option<usize> {
        usize::try_from(e - 1).ok().filter(|&s| self.clients.get(s).is_some_and(|c| c.active))
    }

    /// `VM_SV_droptofloor`: move `self` down up to 256 units onto what is
    /// below; 1 when it landed.
    fn drop_to_floor(&mut self, vm: &mut Vm) -> f32 {
        let e = self.self_edict(vm);
        if !self.modifiable(vm, e, "droptofloor") {
            return 0.0;
        }
        let f = self.fields;
        let origin = vm.field_vector(e, f.origin);
        let (mins, maxs) = (vm.field_vector(e, f.mins), vm.field_vector(e, f.maxs));
        let end = [origin[0], origin[1], origin[2] - 256.0];
        let mask = self.hit_mask(vm, e);
        let mut t = self.trace(vm, origin, mins, maxs, end, kind::NORMAL, e, mask);
        let land = |engine: &mut Self, vm: &mut Vm, at: Vec3, ground: i32| {
            vm.set_field_vector(e, f.origin, at);
            engine.link(vm, e);
            vm.set_field_float(e, f.flags, ((vm.field_float(e, f.flags) as i32) | FL_ONGROUND) as f32);
            vm.set_field_int(e, f.groundentity, ground);
            1.0
        };
        if t.trace.start_solid && self.console.cvars.number("sv_gameplayfix_droptofloorstartsolid") != 0.0 {
            // From the bottom centre of the box, as a line.
            let offset = [0.5 * (mins[0] + maxs[0]), 0.5 * (mins[1] + maxs[1]), mins[2]];
            let from = math::add(origin, offset);
            t = self.trace(vm, from, [0.0; 3], [0.0; 3], end, kind::NORMAL, e, mask);
            let at = math::sub(t.trace.end, offset);
            if t.trace.start_solid {
                self.print(format!("droptofloor at {} {} {} - COULD NOT FIX BADLY PLACED ENTITY", origin[0], origin[1], origin[2]));
                return land(self, vm, origin, 0);
            } else if t.trace.fraction < 1.0 {
                return land(self, vm, at, t.ent.unwrap_or(0) as i32);
            }
            0.0
        } else if !t.trace.all_solid && t.trace.fraction < 1.0 {
            land(self, vm, t.trace.end, t.ent.unwrap_or(0) as i32)
        } else {
            0.0
        }
    }

    /// `VM_fopen`: a handle, -1 when the file cannot be opened, -2 when
    /// all handles are taken, -3 for a bad mode. Reading looks in
    /// `data/` first, then the name as is (mode 3, `FILE_READ_NODATA`:
    /// only the name); appending (1) and writing (2) open `data/NAME` in
    /// the user game folder ([`Engine::real_file`]).
    pub(crate) fn fopen(&mut self, name: &[u8], mode: i32) -> i32 {
        let Some(handle) = self.open_files.iter().position(Option::is_none) else { return -2 };
        let name = lossy(name);
        let data_name = format!("data/{name}");
        let file = match mode {
            0 | 3 => {
                let found = if mode == 0 && self.files.exists(&data_name) { Some(data_name) } else { self.files.exists(&name).then_some(name) };
                found.map(|name| OpenFile::Read { name, data: None, at: 0 })
            }
            1 | 2 => self.real_file(&data_name, mode == 1).map(|f| OpenFile::Write(std::io::BufWriter::new(f))),
            _ => return -3,
        };
        match file {
            Some(f) => {
                self.open_files[handle] = Some(f);
                handle as i32
            }
            None => -1,
        }
    }

    fn open_file(&mut self, vm: &mut Vm, what: &str) -> Option<&mut OpenFile> {
        let n = vm.parm_float(0) as i32;
        let f = usize::try_from(n).ok().and_then(|n| self.open_files.get_mut(n)).and_then(Option::as_mut);
        if f.is_none() {
            vm.warn(format!("{what}: invalid file handle {n}"));
        }
        f
    }

    /// `FS_OpenRealFile`: `name` in the user game folder (the last
    /// mounted), its folders made, to append to or written afresh.
    /// `None` for a name that could leave the folder (`FS_CheckNastyPath`)
    /// or a file that cannot be opened.
    pub fn real_file(&self, name: &str, append: bool) -> Option<std::fs::File> {
        if rexuiz_assets::vfs::nasty_path(name) {
            return None;
        }
        let path = self.files.game_dirs().last()?.join(name);
        std::fs::create_dir_all(path.parent()?).ok()?;
        std::fs::OpenOptions::new().create(true).write(true).append(append).truncate(!append).open(path).ok()
    }

    /// The text of argument `n` as a cvar name, which may not be empty
    /// (`VM_CheckEmptyString`).
    fn cvar_name(vm: &Vm, first: usize) -> Result<String> {
        let name = lossy(&var_string(vm, first));
        if name.is_empty() {
            bail!("{}: bad string", vm.function_name());
        }
        Ok(name)
    }
}

impl Builtins for Engine {
    fn call(&mut self, vm: &mut Vm, number: u32) -> Result<()> {
        // In four parts, each saying whether it knows the number: one
        // match over them all makes a very large function.
        if self.builtins_quake(vm, number)? || self.builtins_strings(vm, number)? || self.builtins_extensions(vm, number)? || self.builtins_later(vm, number)? || self.builtins_rust(vm, number)? {
            Ok(())
        } else {
            bail!("No such builtin #{number}; most likely cause: outdated engine build")
        }
    }
}

/// The game's own functions the Rust server answers itself, as built-ins
/// numbered from [`RUST_BUILTINS`], far past the engine's.
const REPLACED: [(&str, u32); 1] = [("player_model_path_check", RUST_BUILTINS)];

/// The first number of the Rust server's own built-ins.
pub const RUST_BUILTINS: u32 = 1 << 16;

/// Make the program call the Rust server for the functions of
/// [`REPLACED`] (when it has them), after each load of `progs.dat`.
/// Returns the Rust rules left to the QuakeC code, as console lines.
pub fn replace_functions(vm: &mut Vm) -> Vec<String> {
    for (name, number) in REPLACED {
        vm.replace_with_builtin(name, number);
    }
    // And the game's rules done in Rust ([`crate::rules`]).
    let left = vm.install_rules(crate::rules::RULES).into_iter().map(|(function, why)| format!("Rust rule {function} left to QuakeC: {why}\n")).collect();
    // Then the generated ones, for the functions left (those of another
    // program's code are left out quietly: they are many).
    vm.add_rules(crate::rules::generated::GENERATED);
    left
}

impl Engine {
    /// The game's functions answered here ([`REPLACED`]).
    fn builtins_rust(&mut self, vm: &mut Vm, number: u32) -> Result<bool> {
        match number {
            // `float player_model_path_check(string modelpath)`
            // (`menu-server/player.qc`): the game's rules, with glTF models
            // also accepted while `sv_rust_gltf_playermodels` is 1.
            RUST_BUILTINS => {
                let path = String::from_utf8_lossy(vm.parm_string(0)).into_owned();
                let gltf = self.console.cvars.number("sv_rust_gltf_playermodels") != 0.0;
                vm.set_return_float(if rexuiz_assets::playermodel::path_allowed_with(&path, gltf) { 1.0 } else { 0.0 });
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The built-ins of the original Quake ones and the first extensions (1 to 109).
    #[allow(unused_variables)]
    fn builtins_quake(&mut self, vm: &mut Vm, number: u32) -> Result<bool> {
        let f = self.fields;
        let g = self.globals;
        match number {
            // makevectors
            1 => {
                let [fw, r, u] = math::angle_vectors(vm.parm_vector(0));
                vm.set_vector(g.v_forward as usize, fw);
                vm.set_vector(g.v_right as usize, r);
                vm.set_vector(g.v_up as usize, u);
            }
            // setorigin
            2 => {
                let e = self.edict(vm, 0)?;
                if self.modifiable(vm, e, "setorigin") {
                    vm.set_field_vector(e, f.origin, vm.parm_vector(1));
                    // A push in progress learns that it was teleported.
                    let edict = &mut self.edicts[e as usize];
                    if edict.mark == crate::server::MARK_WAIT_FOR_SETORIGIN {
                        edict.mark = crate::server::MARK_SETORIGIN_CAUGHT;
                    }
                    self.link(vm, e);
                }
            }
            // setmodel
            3 => {
                let e = self.edict(vm, 0)?;
                if self.modifiable(vm, e, "setmodel") {
                    let name = vm.parm_string(1).to_vec();
                    self.set_model(vm, e, &name)?;
                }
            }
            // setsize
            4 => {
                let e = self.edict(vm, 0)?;
                if self.modifiable(vm, e, "setsize") {
                    self.set_size(vm, e, vm.parm_vector(1), vm.parm_vector(2))?;
                }
            }
            // random
            7 => {
                let r = self.random();
                vm.set_return_float(r);
            }
            // sound(entity, channel, sample, volume, attenuation[, speed
            // percent[, flags]]): channels 8 to 15 without flags are the
            // reliable 0 to 7 (QuakeWorld's habit)
            8 => {
                let e = self.edict(vm, 0)?;
                let mut channel = vm.parm_float(1) as i32;
                let sample = lossy(vm.parm_string(2));
                let volume = (vm.parm_float(3) * 255.0) as i32;
                let attenuation = if vm.argc < 5 { 1.0 } else { vm.parm_float(4) };
                let speed = if vm.argc < 6 { 0.0 } else { vm.parm_float(5) * 0.01 };
                let reliable = if vm.argc < 7 {
                    let r = (8..=15).contains(&channel);
                    if r {
                        channel -= 8;
                    }
                    r
                } else {
                    vm.parm_float(6) as i32 & 1 != 0
                };
                if !(0..=255).contains(&volume) {
                    vm.warn("SV_StartSound: volume must be in range 0-1".into());
                } else if !(0.0..=4.0).contains(&attenuation) {
                    vm.warn("SV_StartSound: attenuation must be in range 0-4".into());
                } else if !(-128..=127).contains(&channel) {
                    vm.warn("SV_StartSound: channel must be in range 0-127".into());
                } else {
                    self.start_sound(vm, e, channel, &sample, volume, attenuation, reliable, speed)?;
                }
            }
            // normalize
            9 => vm.set_return_vector(math::normalize(vm.parm_vector(0))),
            // error
            10 => {
                let text = lossy(&var_string(vm, 0));
                bail!("Program error in function {}: {text}", vm.function_name());
            }
            // objerror: the entity is freed and the program goes on
            11 => {
                let text = lossy(&var_string(vm, 0));
                self.print(format!("OBJECT ERROR in {}: {text}", vm.function_name()));
                let e = self.self_edict(vm);
                self.free(vm, e);
            }
            // vlen
            12 => {
                let v = vm.parm_vector(0).map(f64::from);
                vm.set_return_float((v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt() as f32);
            }
            // vectoyaw
            13 => vm.set_return_float(math::vector_yaw(vm.parm_vector(0))),
            // spawn
            14 => {
                let e = self.alloc(vm)?;
                vm.set_return(e as i32);
            }
            // remove
            15 => {
                let e = self.edict(vm, 0)?;
                if e > self.max_clients && !self.is_free(e) {
                    self.free(vm, e);
                }
            }
            // traceline
            16 => {
                let (start, end) = (vm.parm_vector(0), vm.parm_vector(1));
                if start.iter().chain(&end).any(|c| c.is_nan()) {
                    bail!("NAN errors detected in traceline");
                }
                let pass = self.edict(vm, 3)?;
                let mask = self.hit_mask(vm, pass);
                let t = self.trace(vm, start, [0.0; 3], [0.0; 3], end, vm.parm_float(2) as i32, pass, mask);
                self.set_trace_globals(vm, &t);
            }
            // checkclient: the player picked this tenth of a second, if
            // alive and its PVS takes in self's eye; else the world.
            17 => {
                let f = self.fields;
                if self.time - self.last_check_time >= 0.1 {
                    self.last_check = self.new_check_client(vm, self.last_check);
                    self.last_check_time = self.time;
                }
                let check = self.last_check;
                if self.is_free(check) || vm.field_float(check, f.health) <= 0.0 {
                    vm.set_return(0);
                } else {
                    let me = vm.int(self.globals.self_ as usize).max(0) as u32;
                    let (o, ofs) = (vm.field_vector(me, f.origin), vm.field_vector(me, f.view_ofs));
                    let view = std::array::from_fn(|i| o[i] + ofs[i]);
                    let hidden = self.world.as_ref().is_some_and(|w| !self.check_pvs.is_empty() && w.bsp.box_touching_pvs(&self.check_pvs, view, view) == 0);
                    vm.set_return(if hidden { 0 } else { check as i32 });
                }
            }
            // find
            18 => {
                let (field, wanted) = (vm.parm(1) as u32, vm.parm_string(2).to_vec());
                let e = self.find_next(vm, |vm, e| vm.string(vm.field_int(e, field)) == wanted.as_slice())?;
                vm.set_return(e);
            }
            // precache_sound: the index, or the name for an old program
            19 => {
                let name = lossy(vm.parm_string(0));
                let i = self.sound_index(&name, false)?;
                vm.set_return_float(i as f32);
            }
            // precache_model: returns its argument
            20 => {
                let name = lossy(vm.parm_string(0));
                self.model_index(&name, false)?;
                vm.set_return(vm.parm(0));
            }
            // stuffcmd: console text for a client to run
            21 => {
                let e = vm.parm(0);
                let text = var_string(vm, 1);
                match self.client_slot(e) {
                    Some(slot) => self.client_commands(slot, &text),
                    None => vm.warn("Can't stuffcmd to a non-client".into()),
                }
            }
            // findradius
            22 => {
                let (org, radius) = (vm.parm_vector(0), vm.parm_float(1));
                let r2 = radius * radius;
                let to_box = self.console.cvars.number("sv_gameplayfix_findradiusdistancetobox") != 0.0;
                let zombies = self.console.cvars.number("sv_gameplayfix_blowupfallenzombies") != 0.0;
                let (lo, hi) = (math::sub(org, [radius + 1.0; 3]), math::add(org, [radius + 1.0; 3]));
                // In ascending order.
                let near: Vec<u32> = self.linked_in(lo, hi).collect();
                let fields = f;
                let chain = self.find_chain(vm, 2, |vm, e| {
                    if near.binary_search(&e).is_err() || (vm.field_float(e, fields.solid) == 0.0 && !zombies) {
                        return false;
                    }
                    let (mins, maxs) = (vm.field_vector(e, fields.mins), vm.field_vector(e, fields.maxs));
                    let mut d = math::sub(org, vm.field_vector(e, fields.origin));
                    for i in 0..3 {
                        d[i] = if to_box { d[i] - d[i].clamp(mins[i], maxs[i].max(mins[i])) } else { d[i] - 0.5 * mins[i] - 0.5 * maxs[i] };
                    }
                    math::dot(d, d) < r2
                })?;
                vm.set_return(chain);
            }
            // bprint: to every client (and the log)
            23 => {
                let text = var_string(vm, 0);
                self.broadcast_print(&text);
            }
            // sprint: to one client; to the log for the world
            24 => {
                let e = vm.parm(0);
                let text = var_string(vm, 1);
                if e == 0 {
                    self.print(lossy(&text));
                } else {
                    match self.client_slot(e) {
                        Some(slot) => self.client_print(slot, &text),
                        None => vm.warn("tried to centerprint to a non-client".into()),
                    }
                }
            }
            // ftos, vtos
            26 => vm.set_return_string(ftos(vm.parm_float(0)).as_bytes()),
            27 => vm.set_return_string(vtos(vm.parm_vector(0)).as_bytes()),
            // eprint
            31 => {
                let e = vm.parm(0);
                self.print(format!("entity {e}"));
            }
            // droptofloor
            34 => {
                let r = self.drop_to_floor(vm);
                vm.set_return_float(r);
            }
            // lightstyle
            35 => {
                let style = vm.parm_float(0) as i32;
                if !(0..256).contains(&style) {
                    bail!("PF_lightstyle: style: {style} >= 256");
                }
                let value = vm.parm_string(1).to_vec();
                self.light_styles[style as usize] = value.clone();
                // Clients already in get the change.
                if !self.loading && self.world.is_some() {
                    for slot in 0..self.clients.len() {
                        if self.clients[slot].active
                            && let Some(m) = self.message(slot)
                        {
                            crate::net::put(m, |w| {
                                w.byte(svc::LIGHTSTYLE);
                                w.byte(style);
                                w.bytes(&value);
                                w.byte(0);
                            });
                        }
                    }
                }
            }
            // rint, floor, ceil, fabs
            36 => vm.set_return_float(math::rint(vm.parm_float(0))),
            37 => vm.set_return_float(vm.parm_float(0).floor()),
            38 => vm.set_return_float(vm.parm_float(0).ceil()),
            43 => vm.set_return_float(vm.parm_float(0).abs()),
            // pointcontents: Quake's CONTENTS_*
            41 => {
                let q1 = crate::physics::native_contents(self.point_contents(vm, vm.parm_vector(0)));
                vm.set_return_float(q1 as f32);
            }
            // aim: straight ahead (sv_aim is 1, no autoaim)
            44 => vm.set_return_vector(vm.vector(g.v_forward as usize)),
            // cvar
            45 => {
                let name = Self::cvar_name(vm, 0)?;
                vm.set_return_float(self.console.cvars.number(&name));
            }
            // localcmd
            46 => {
                let text = lossy(&var_string(vm, 0));
                self.console.add_text(&text);
            }
            // nextent
            47 => {
                let start = self.edict(vm, 0)?;
                let e = (start + 1..self.num_edicts).find(|&e| !self.is_free(e)).unwrap_or(0);
                vm.set_return(e as i32);
            }
            // vectoangles
            51 => {
                let up = (vm.argc >= 2).then(|| vm.parm_vector(1));
                vm.set_return_vector(math::vectors_angles(vm.parm_vector(0), up));
            }
            // WriteByte, WriteChar, WriteShort, WriteLong, WriteCoord,
            // WriteAngle, WriteString, WriteEntity
            52..=59 => {
                let dest = self.write_dest(vm, vm.parm_float(0));
                let (v, e) = (vm.parm_float(1), vm.parm(1));
                let text = if number == 58 { vm.parm_string(1).to_vec() } else { Vec::new() };
                if let Some(buffer) = self.dest_buffer(dest) {
                    crate::net::put(buffer, |w| match number {
                        52 | 53 => w.byte(v as i32),
                        54 => w.short(v as i32),
                        55 => w.long(v as i32),
                        56 => w.coord(v, PROTOCOL),
                        57 => w.angle(v, PROTOCOL),
                        58 => {
                            w.bytes(&text);
                            w.byte(0);
                        }
                        _ => w.short(e),
                    });
                }
            }
            // sin, cos, sqrt
            60 => vm.set_return_float(vm.parm_float(0).sin()),
            61 => vm.set_return_float(vm.parm_float(0).cos()),
            62 => vm.set_return_float(vm.parm_float(0).sqrt()),
            // tracetoss: where an entity thrown now lands
            64 => {
                let e = self.edict(vm, 0)?;
                if e == 0 {
                    vm.warn("tracetoss: can not use world entity".into());
                } else {
                    let t = self.trace_toss(vm, e);
                    self.set_trace_globals(vm, &t);
                }
            }
            // etos
            65 => vm.set_return_string(format!("entity {}", vm.parm(0)).as_bytes()),
            // movetogoal: monsters' walking, not used by Rexuiz
            67 => {}
            // precache_file
            68 => vm.set_return(vm.parm(0)),
            // makestatic: sent to clients at sign-on, then freed
            69 => {
                let e = if vm.argc >= 1 { self.edict(vm, 0)? } else { self.self_edict(vm) };
                if self.modifiable(vm, e, "makestatic") {
                    self.free(vm, e);
                }
            }
            // cvar_set
            72 => {
                let name = lossy(vm.parm_string(0));
                if name.is_empty() {
                    bail!("cvar_set: bad string");
                }
                let value = lossy(vm.parm_string(1));
                match self.console.cvars.get(&name) {
                    None => self.print(format!("Cvar_Set: variable {name} not found")),
                    Some(c) if c.read_only => {}
                    Some(_) => self.console.cvars.set(&name, &value),
                }
            }
            // centerprint: a message in the middle of a client's screen
            73 => {
                let e = vm.parm(0);
                match self.client_slot(e) {
                    Some(slot) => {
                        let text = var_string(vm, 1);
                        if let Some(m) = self.message(slot) {
                            crate::net::put(m, |w| {
                                w.byte(svc::CENTERPRINT);
                                w.bytes(&text);
                                w.byte(0);
                            });
                        }
                    }
                    None => vm.warn("tried to centerprint to a non-client".into()),
                }
            }
            // ambientsound: a looping sound, in the sign-on
            74 => {
                let (at, sample) = (vm.parm_vector(0), lossy(vm.parm_string(1)));
                let (volume, attenuation) = (vm.parm_float(2), vm.parm_float(3));
                let sound = self.sound_index(&sample, true)?;
                if sound != 0 {
                    crate::net::put(&mut self.signon, |w| {
                        w.byte(if sound >= 256 { svc::SPAWNSTATICSOUND2 } else { svc::SPAWNSTATICSOUND });
                        w.vector(at, PROTOCOL);
                        if sound >= 256 {
                            w.short(sound as i32);
                        } else {
                            w.byte(sound as i32);
                        }
                        w.byte((volume * 255.0) as i32);
                        w.byte((attenuation * 64.0) as i32);
                    });
                }
            }
            // stof, stov
            81 => vm.set_return_float(atof(&lossy(&var_string(vm, 0)))),
            117 => vm.set_return_vector(atov(&var_string(vm, 0))),
            // tracebox
            90 => {
                let (start, mins, maxs, end) = (vm.parm_vector(0), vm.parm_vector(1), vm.parm_vector(2), vm.parm_vector(3));
                if start.iter().chain(&end).any(|c| c.is_nan()) {
                    bail!("NAN errors detected in tracebox");
                }
                let pass = self.edict(vm, 5)?;
                let mask = self.hit_mask(vm, pass);
                let t = self.trace(vm, start, mins, maxs, end, vm.parm_float(4) as i32, pass, mask);
                self.set_trace_globals(vm, &t);
            }
            // randomvec: a point in the unit sphere
            91 => loop {
                let v = [0, 1, 2].map(|_| self.random() * 2.0 - 1.0);
                if math::dot(v, v) <= 1.0 {
                    vm.set_return_vector(v);
                    break;
                }
            },
            // registercvar: 1 when made
            93 => {
                let (name, value) = (lossy(vm.parm_string(0)), lossy(vm.parm_string(1)));
                let made = self.console.cvars.register(&name, &value);
                vm.set_return_float(if made { 1.0 } else { 0.0 });
            }
            // min, max: over all arguments
            // min, max: as the engine's C macros, ties to the second of two.
            94 | 95 => {
                let values: Vec<f32> = (0..vm.argc.clamp(2, 8)).map(|i| vm.parm_float(i)).collect();
                vm.set_return_float(if number == 94 { rexuiz_game::quakec::min(&values) } else { rexuiz_game::quakec::max(&values) });
            }
            // bound, pow
            96 => vm.set_return_float(rexuiz_game::quakec::bound(vm.parm_float(0), vm.parm_float(1), vm.parm_float(2))),
            97 => vm.set_return_float(vm.parm_float(0).powf(vm.parm_float(1))),
            // findfloat (findentity)
            98 => {
                let (field, wanted) = (vm.parm(1) as u32, vm.parm_float(2));
                let e = self.find_next(vm, |vm, e| vm.field_float(e, field) == wanted)?;
                vm.set_return(e);
            }
            // checkextension
            99 => {
                let name = vm.parm_string(0);
                let known = crate::extensions::EXTENSIONS.iter().any(|x| x.as_bytes().eq_ignore_ascii_case(name));
                vm.set_return_float(if known { 1.0 } else { 0.0 });
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The built-ins of files, strings and entities (110 to 399).
    #[allow(unused_variables)]
    fn builtins_strings(&mut self, vm: &mut Vm, number: u32) -> Result<bool> {
        let f = self.fields;
        let g = self.globals;
        match number {
            // fopen, fclose, fgets, fputs
            110 => {
                let r = self.fopen(vm.parm_string(0), vm.parm_float(1) as i32);
                vm.set_return_float(r as f32);
            }
            111 => {
                let n = vm.parm_float(0) as i32;
                match usize::try_from(n).ok().and_then(|n| self.open_files.get_mut(n)).and_then(Option::take) {
                    Some(OpenFile::Write(mut file)) => {
                        if let Err(e) = std::io::Write::flush(&mut file) {
                            vm.warn(format!("fclose: {e}"));
                        }
                    }
                    Some(OpenFile::Read { .. }) => {}
                    None => vm.warn(format!("fclose: invalid file handle {n}")),
                }
            }
            112 => {
                vm.set_return(0);
                // Found as `open_file` does, beside the file system that
                // reads it the first time.
                let h = vm.parm_float(0) as i32;
                let Self { files, open_files, .. } = self;
                let open = usize::try_from(h).ok().and_then(|h| open_files.get_mut(h)).and_then(Option::as_mut);
                if open.is_none() {
                    vm.warn(format!("fgets: invalid file handle {h}"));
                }
                if let Some(OpenFile::Read { name, data, at }) = open {
                    let data = data.get_or_insert_with(|| files.read(name).unwrap_or_default());
                    let rest = &data[*at..];
                    let end = rest.iter().position(|&c| c == b'\r' || c == b'\n');
                    let line = rest[..end.unwrap_or(rest.len())].to_vec();
                    let mut next = *at + line.len();
                    if let Some(e) = end {
                        next += 1;
                        if rest[e] == b'\r' && rest.get(e + 1) == Some(&b'\n') {
                            next += 1;
                        }
                    }
                    let got = end.is_some() || !line.is_empty();
                    *at = next;
                    if got {
                        let mut line = line;
                        line.truncate(STRING_TEMP_LENGTH - 1);
                        vm.set_return_string(&line);
                    }
                }
            }
            113 => {
                let text = var_string(vm, 1);
                if let Some(OpenFile::Write(file)) = self.open_file(vm, "fputs") {
                    // A write error shows at `fclose`, as the engine's
                    // buffered file.
                    let _ = std::io::Write::write_all(file, &text);
                }
            }
            // strlen: bytes (utf8_enable is 0)
            114 => vm.set_return_float(vm.parm_string(0).len() as f32),
            // strcat
            115 => {
                let s = var_string(vm, 0);
                vm.set_return_string(&s);
            }
            // substring: a negative start counts from the end, a negative
            // length up to the end less (-length - 1)
            116 => {
                let s = vm.parm_string(0);
                let (mut start, mut length) = (vm.parm_float(1) as i32, vm.parm_float(2) as i32);
                let len = s.len() as i32;
                if start < 0 {
                    start = (start + len).clamp(0, len);
                }
                if start > len {
                    vm.set_return_string(b"");
                } else {
                    if length < 0 {
                        length += len - start + 1;
                    }
                    let end = start.saturating_add(length.max(0)).min(len) as usize;
                    let part = s[start as usize..end].to_vec();
                    vm.set_return_string(&part);
                }
            }
            // strzone, strunzone
            118 => {
                let s = var_string(vm, 0);
                let v = vm.alloc_string(&s);
                vm.set_return(v);
            }
            119 => vm.free_string(vm.parm(0)),
            // bitshift
            218 => {
                let n1 = (vm.parm_float(0) as i32).unsigned_abs() as i32;
                let n2 = vm.parm_float(1) as i32;
                let r = if n1 == 0 {
                    0
                } else if n2 < 0 {
                    n1.checked_shr(n2.unsigned_abs()).unwrap_or(0)
                } else {
                    n1.checked_shl(n2 as u32).unwrap_or(0)
                };
                vm.set_return_float(r as f32);
            }
            // strstrofs
            221 => {
                let (s, m) = (vm.parm_string(0), vm.parm_string(1));
                let first = if vm.argc > 2 { vm.parm_float(2) as i32 } else { 0 };
                let r = if first != 0 && (first < 0 || first as usize > s.len()) {
                    -1
                } else {
                    let hay = &s[first as usize..];
                    (if m.is_empty() { Some(0) } else { hay.windows(m.len()).position(|w| w == m) }).map_or(-1, |i| i as i32 + first)
                };
                vm.set_return_float(r as f32);
            }
            // str2chr
            222 => {
                let s = vm.parm_string(0);
                let i = vm.parm_float(1) as i32;
                let c = usize::try_from(i).ok().and_then(|i| s.get(i)).copied().unwrap_or(0);
                vm.set_return_float(f32::from(c));
            }
            // chr2str: one byte each (utf8_enable is 0)
            223 => {
                let s: Vec<u8> = (0..vm.argc.min(8)).map(|i| vm.parm_float(i) as i32 as u8).take_while(|&c| c != 0).collect();
                vm.set_return_string(&s);
            }
            // strconv(case, redalpha, rednum, text...)
            224 => {
                let (case, alpha, num) = (vm.parm_float(0) as i32, vm.parm_float(1) as i32, vm.parm_float(2) as i32);
                let mut s = var_string(vm, 3);
                convert_text(&mut s, case, alpha, num);
                vm.set_return_string(&s);
            }
            // strpad(width, text...)
            225 => {
                let s = pad_text(var_string(vm, 1), vm.parm_float(0) as i32);
                vm.set_return_string(&s);
            }
            // infoadd, infoget
            226 => {
                let (info, key) = (vm.parm_string(0).to_vec(), vm.parm_string(1).to_vec());
                let value = var_string(vm, 2);
                let out = text::info_set(&info, &key, &value).unwrap_or(info);
                vm.set_return_string(&out);
            }
            227 => {
                let v = text::info_value(vm.parm_string(0), vm.parm_string(1)).unwrap_or(b"").to_vec();
                vm.set_return_string(&v);
            }
            // strncmp, strcasecmp, strncasecmp
            228..=230 => {
                let (a, b) = (vm.parm_string(0), vm.parm_string(1));
                // (A negative length is a huge one.)
                let n = if vm.argc > 2 && vm.parm_float(2) >= 0.0 { vm.parm_float(2) as usize } else { usize::MAX };
                let fold = |s: &[u8]| -> Vec<u8> { if number == 228 { s.to_vec() } else { s.to_ascii_lowercase() } };
                let (a, b) = (fold(&a[..a.len().min(n)]), fold(&b[..b.len().min(n)]));
                vm.set_return_float(match a.cmp(&b) {
                    std::cmp::Ordering::Less => -1.0,
                    std::cmp::Ordering::Equal => 0.0,
                    std::cmp::Ordering::Greater => 1.0,
                });
            }
            // addstat(number, type, field): stats 32 to 255, a string
            // taking 4; the same number again replaces it.
            232 => {
                let (number, kind, field) = (vm.parm_float(0) as i32, vm.parm_float(1) as i32 & 255, vm.parm(2) as u32);
                let max = crate::net::MAX_CL_STATS as i32;
                if number < 32 {
                    vm.warn("PF_SV_AddStat: index may not be less than 32\n".into());
                } else if number >= max {
                    vm.warn("PF_SV_AddStat: index >= MAX_CL_STATS\n".into());
                } else if number > max - 4 && kind == 1 {
                    vm.warn("PF_SV_AddStat: index > (MAX_CL_STATS-4) with string\n".into());
                } else {
                    self.stats.retain(|&(n, _, _)| n != number);
                    self.stats.push((number, kind, field));
                    // Applied in number order, as the engine's table is.
                    self.stats.sort_by_key(|&(n, _, _)| n);
                }
            }
            // checkpvs(viewpos, viewee): 1 if the viewee's box is in the
            // PVS from viewpos, else 0; 2 outside the map, 3 without a
            // map, 4 for a free entity. A map without visibility data
            // sees all.
            240 => {
                let (view, e) = (vm.parm_vector(0), vm.parm(1).max(0) as u32);
                let f = self.fields;
                let result = if self.is_free(e) {
                    vm.warn("checkpvs: can not check free entity\n".into());
                    4
                } else if let Some(w) = self.world.as_ref() {
                    if w.bsp.visibility.bits.is_empty() {
                        1
                    } else {
                        match w.bsp.pvs_at(view) {
                            None => 2,
                            Some(pvs) => w.bsp.box_touching_pvs(pvs, vm.field_vector(e, f.absmin), vm.field_vector(e, f.absmax)),
                        }
                    }
                } else {
                    3
                };
                vm.set_return_float(result as f32);
            }
            // particleeffectnum (`SV_ParticleEffectIndex`): the name's
            // number in the table every client builds the same way
            // ([`rexuiz_assets::effects::effect_names`]): the standard
            // effects, then `effectinfo.txt`'s, then the map's
            // `<map>_effectinfo.txt`'s. Read once per map, at the first
            // call; -1 for a name in none, whose particles are not sent.
            335 => {
                if self.particle_effects.is_empty() {
                    let read = |name: &str| self.files.read(name).map(|d| String::from_utf8_lossy(&d).into_owned()).unwrap_or_default();
                    let map = format!("{}_effectinfo.txt", self.console.cvars.string("sv_worldnamenoextension"));
                    self.particle_effects = rexuiz_assets::effects::effect_names(&[&read("effectinfo.txt"), &read(&map)]);
                }
                let name = lossy(vm.parm_string(0));
                let i = self.particle_effects.iter().skip(1).position(|n| *n == name).map_or(-1.0, |i| (i + 1) as f32);
                vm.set_return_float(i);
            }
            // trailparticles(entity, effect, start, end)
            336 => {
                if vm.parm_float(0) as i32 >= 0 {
                    let (e, effect, start, end) = (vm.parm(0), vm.parm_float(1) as i32, vm.parm_vector(2), vm.parm_vector(3));
                    crate::net::put(&mut self.datagram, |w| {
                        w.byte(svc::TRAILPARTICLES);
                        w.short(e);
                        w.short(effect);
                        w.vector(start, PROTOCOL);
                        w.vector(end, PROTOCOL);
                    });
                    self.flush_broadcast();
                }
            }
            // pointparticles(effect, origin, velocity, count)
            337 => {
                let effect = vm.parm_float(0) as i32;
                if effect >= 0 {
                    let (at, velocity) = (vm.parm_vector(1), vm.parm_vector(2));
                    let count = (vm.parm_float(3) as i32).clamp(0, 65535);
                    crate::net::put(&mut self.datagram, |w| {
                        if count == 1 && velocity == [0.0; 3] {
                            w.byte(svc::POINTPARTICLES1);
                            w.short(effect);
                            w.vector(at, PROTOCOL);
                        } else {
                            w.byte(svc::POINTPARTICLES);
                            w.short(effect);
                            w.vector(at, PROTOCOL);
                            w.vector(velocity, PROTOCOL);
                            w.short(count);
                        }
                    });
                    self.flush_broadcast();
                }
            }
            // print
            339 => {
                let text = lossy(&var_string(vm, 0));
                self.print(text);
            }
            // wasfreed
            353 => {
                let e = self.edict(vm, 0)?;
                vm.set_return_float(if self.is_free(e) { 1.0 } else { 0.0 });
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The built-ins of DarkPlaces extensions (400 to 452).
    #[allow(unused_variables)]
    fn builtins_extensions(&mut self, vm: &mut Vm, number: u32) -> Result<bool> {
        let f = self.fields;
        let g = self.globals;
        match number {
            // copyentity
            400 => {
                let (from, to) = (self.edict(vm, 0)?, self.edict(vm, 1)?);
                if from == 0 || self.is_free(from) {
                    vm.warn("copyentity: can not read world or free entity".into());
                } else if self.modifiable(vm, to, "copyentity") {
                    let n = vm.entity_fields as usize;
                    let (a, b) = (from as usize * n, to as usize * n);
                    vm.fields.copy_within(a..a + n, b);
                    self.link(vm, to);
                }
            }
            // setcolor
            401 => {
                let e = self.edict(vm, 0)?;
                let c = vm.parm_float(1) as i32;
                if e < 1 || e > self.max_clients || !self.clients[e as usize - 1].active {
                    self.print("tried to setcolor a non-client");
                } else {
                    vm.set_field_float(e, f.clientcolors, c as f32);
                    vm.set_field_float(e, f.team, ((c & 15) + 1) as f32);
                    self.set_client_colors(e as usize - 1, c);
                }
            }
            // findchain(field, text), findchainfloat(field, value)
            402 => {
                let (field, wanted) = (vm.parm(0) as u32, vm.parm_string(1).to_vec());
                let e = self.find_chain(vm, 2, |vm, e| vm.string(vm.field_int(e, field)) == wanted.as_slice())?;
                vm.set_return(e);
            }
            403 => {
                let (field, wanted) = (vm.parm(0) as u32, vm.parm_float(1));
                let e = self.find_chain(vm, 2, |vm, e| vm.field_float(e, field) == wanted)?;
                vm.set_return(e);
            }
            // te_spark, te_smallflash, te_customflash, te_explosion,
            // te_tarexplosion, te_lightning1, te_lightning2: temporary
            // effects for every client
            411 | 416 | 417 | 421 | 422 | 428 | 429 => {
                let (a, b, c, d) = (vm.parm_vector(0), vm.parm_vector(1), vm.parm_vector(2), vm.parm_vector(3));
                let (e, n1, n2) = (vm.parm(0), vm.parm_float(1), vm.parm_float(2));
                let skip = (number == 411 && n2 < 1.0) || (number == 417 && (n1 < 8.0 || n2 < 1.0 / 256.0));
                if !skip {
                    crate::net::put(&mut self.datagram, |w| {
                        w.byte(svc::TEMP_ENTITY);
                        match number {
                            411 => {
                                w.byte(51);
                                w.vector(a, PROTOCOL);
                                for x in b {
                                    w.byte((x as i32).clamp(-128, 127));
                                }
                                w.byte((n2 as i32).clamp(0, 255));
                            }
                            416 | 421 | 422 => {
                                w.byte(match number {
                                    416 => 72,
                                    421 => 3,
                                    _ => 4,
                                });
                                w.vector(a, PROTOCOL);
                            }
                            417 => {
                                w.byte(73);
                                w.vector(a, PROTOCOL);
                                w.byte((n1 / 8.0 - 1.0).clamp(0.0, 255.0) as i32);
                                w.byte((n2 * 256.0 - 1.0).clamp(0.0, 255.0) as i32);
                                for x in d {
                                    w.byte((x * 255.0).clamp(0.0, 255.0) as i32);
                                }
                            }
                            _ => {
                                w.byte(if number == 428 { 5 } else { 6 });
                                w.short(e);
                                w.vector(b, PROTOCOL);
                                w.vector(c, PROTOCOL);
                            }
                        }
                    });
                    self.flush_broadcast();
                }
            }
            // vectorvectors: v_forward, v_right, v_up from a direction
            // (`VectorVectors`, consistent with makevectors(vectoangles))
            432 => {
                let fw = math::normalize(vm.parm_vector(0));
                let (right, up) = if fw[0] == 0.0 && fw[1] == 0.0 {
                    ([0.0, -1.0, 0.0], if fw[2] > 0.0 { [-1.0, 0.0, 0.0] } else { [1.0, 0.0, 0.0] })
                } else {
                    (math::normalize([fw[1], -fw[0], 0.0]), math::normalize([-fw[2] * fw[0], -fw[2] * fw[1], fw[0] * fw[0] + fw[1] * fw[1]]))
                };
                vm.set_vector(g.v_forward as usize, fw);
                vm.set_vector(g.v_right as usize, right);
                vm.set_vector(g.v_up as usize, up);
            }
            // getsurfacenumpoints(e, s), getsurfacepoint(e, s, n),
            // getsurfacetexture(e, s), getsurfacenumtriangles(e, s),
            // getsurfacetriangle(e, s, n): [`crate::surfaces`]
            434 | 435 | 437 | 628 | 629 => self.surface_builtin(vm, number)?,
            // clientcommand: a client's command run as if it typed it
            440 => {
                match self.client_slot(vm.parm(0)) {
                    Some(slot) => {
                        let text = lossy(vm.parm_string(1));
                        self.client_command(vm, slot, &text)?;
                    }
                    None => self.print("PF_clientcommand: entity is not a client\n".to_string()),
                }
            }
            // tokenize, tokenize_console, tokenizebyseparator
            441 | 514 => {
                let text = vm.parm_string(0);
                self.tokens = if number == 441 { tokenize_vm(text) } else { tokenize_console(text) };
                vm.set_return_float(self.tokens.len() as f32);
            }
            479 => {
                let text = vm.parm_string(0).to_vec();
                let separators: Vec<Vec<u8>> = (1..vm.argc.min(8)).map(|i| vm.parm_string(i).to_vec()).filter(|s| !s.is_empty()).collect();
                self.tokens = tokenize_separators(&text, &separators);
                vm.set_return_float(self.tokens.len() as f32);
            }
            // argv, argv_start_index, argv_end_index: negative from the end
            442 | 515 | 516 => {
                let mut i = vm.parm_float(0) as i32;
                if i < 0 {
                    i += self.tokens.len() as i32;
                }
                let token = usize::try_from(i).ok().and_then(|i| self.tokens.get(i)).cloned();
                match (number, token) {
                    (442, Some((t, _, _))) => vm.set_return_string(&t),
                    (442, None) => vm.set_return(0),
                    (515, Some((_, s, _))) => vm.set_return_float(s as f32),
                    (516, Some((_, _, e))) => vm.set_return_float(e as f32),
                    _ => vm.set_return_float(-1.0),
                }
            }
            // setattachment(entity, parent, tag) (`VM_SV_setattachment`):
            // attaches `entity` to the tag or bone named `tag` (case
            // ignored) of the parent's current model. Tag 0, the parent's
            // origin, when the name is empty, the parent is the world, or
            // its model has no such tag. Rexuiz reads that 0 as "no hand
            // found" and hides the weapon held in third person.
            443 => {
                let e = self.edict(vm, 0)?;
                if self.modifiable(vm, e, "setattachment") {
                    let parent = self.edict(vm, 1)?;
                    let name = lossy(vm.parm_string(2));
                    let tag = if parent != 0 && !name.is_empty() { self.tag_index(vm, parent, &name) } else { 0 };
                    vm.set_field_int(e, f.tag_entity, parent as i32);
                    vm.set_field_float(e, f.tag_index, tag as f32);
                }
            }
            // search_begin, search_end, search_getsize, search_getfilename
            444 => {
                let pattern = lossy(vm.parm_string(0));
                if pattern.is_empty() {
                    bail!("search_begin: bad string");
                }
                let r = match self.searches.iter().position(Option::is_none) {
                    None => -2,
                    Some(h) => match self.files.search(&pattern, vm.parm_float(1) != 0.0) {
                        Some(found) if !found.is_empty() => {
                            self.searches[h] = Some(found);
                            h as i32
                        }
                        _ => -1,
                    },
                };
                vm.set_return_float(r as f32);
            }
            445..=447 => {
                let h = vm.parm_float(0) as i32;
                let search = usize::try_from(h).ok().filter(|&h| h < self.searches.len());
                match (number, search) {
                    (445, Some(h)) => self.searches[h] = None,
                    (446, Some(h)) => {
                        let n = self.searches[h].as_ref().map_or(0, Vec::len);
                        vm.set_return_float(n as f32);
                    }
                    (447, Some(h)) => {
                        let i = vm.parm_float(1) as i32;
                        let name = self.searches[h].as_ref().and_then(|s| usize::try_from(i).ok().and_then(|i| s.get(i))).cloned();
                        match name {
                            Some(n) => vm.set_return_string(n.as_bytes()),
                            None => vm.set_return(0),
                        }
                    }
                    _ => vm.warn(format!("search: invalid handle {h}")),
                }
            }
            // cvar_string
            448 => {
                let name = Self::cvar_name(vm, 0)?;
                let v = self.console.cvars.string(&name).to_string();
                vm.set_return_string(v.as_bytes());
            }
            // findflags, findchainflags
            449 => {
                let (field, wanted) = (vm.parm(1) as u32, vm.parm_float(2) as i32);
                let e = self.find_next(vm, |vm, e| vm.field_float(e, field) as i32 & wanted != 0)?;
                vm.set_return(e);
            }
            450 => {
                let (field, wanted) = (vm.parm(0) as u32, vm.parm_float(1) as i32);
                let e = self.find_chain(vm, 2, |vm, e| vm.field_float(e, field) as i32 & wanted != 0)?;
                vm.set_return(e);
            }
            // gettagindex: the tag's number from 1, 0 when missing
            451 => {
                let e = vm.parm(0).max(0) as u32;
                if e == 0 {
                    vm.warn(format!("VM_SV_gettagindex(entity #{e}): can't affect world entity"));
                } else if self.is_free(e) {
                    vm.warn(format!("VM_SV_gettagindex(entity #{e}): can't affect free entity"));
                } else {
                    let name = lossy(vm.parm_string(1));
                    let index = if self.has_model(vm, e) { self.tag_index(vm, e, &name) } else { 0 };
                    vm.set_return_float(index as f32);
                    return Ok(true);
                }
                vm.set_return_float(0.0);
            }
            // gettaginfo: the tag's place in the world (`v_forward`,
            // `v_right`, `v_up` its axes) and the `gettaginfo_*` globals
            452 => {
                let e = vm.parm(0).max(0) as u32;
                let tag = vm.parm_float(1) as i32;
                let (m, code) = self.tag_matrix(vm, e, tag);
                let [forward, left, up, origin] = rexuiz_assets::tags::vectors(&m);
                vm.set_vector(g.v_forward as usize, forward);
                vm.set_vector(g.v_right as usize, left.map(|x| -x));
                vm.set_vector(g.v_up as usize, up);
                vm.set_return_vector(origin);
                let (parent, name, local) = if self.is_free(e) { (0, None, rexuiz_assets::tags::IDENTITY) } else { self.tag_info(vm, e, tag) };
                let [forward, left, up, origin] = rexuiz_assets::tags::vectors(&local);
                vm.set_float(g.gettaginfo_parent as usize, parent as f32);
                let name = name.map_or(0, |n| vm.temp_string(n.as_bytes()));
                vm.set_int(g.gettaginfo_name as usize, name);
                vm.set_vector(g.gettaginfo_forward as usize, forward);
                vm.set_vector(g.gettaginfo_right as usize, left.map(|x| -x));
                vm.set_vector(g.gettaginfo_up as usize, up);
                vm.set_vector(g.gettaginfo_offset as usize, origin);
                match code {
                    crate::tags::code::WORLD => vm.warn("gettagindex: can't affect world entity".into()),
                    crate::tags::code::FREE => vm.warn("gettagindex: can't affect free entity".into()),
                    _ => {}
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// The built-ins of later extensions (453 and up).
    #[allow(unused_variables)]
    fn builtins_later(&mut self, vm: &mut Vm, number: u32) -> Result<bool> {
        let f = self.fields;
        let g = self.globals;
        match number {
            // dropclient
            453 => {
                let e = self.edict(vm, 0)?;
                match self.client_slot(e as i32) {
                    Some(slot) => {
                        let saved = vm.int(g.self_ as usize);
                        self.drop_client(vm, slot, false)?;
                        vm.set_int(g.self_ as usize, saved);
                    }
                    None => vm.warn("dropclient: not a client".into()),
                }
            }
            // spawnclient
            454 => {
                let e = self.spawn_client(vm)?;
                vm.set_return(e);
            }
            // clienttype: 0 free slot, 1 person, 2 bot, 3 not a player
            455 => {
                let e = vm.parm(0);
                let t = match usize::try_from(e - 1).ok().and_then(|i| self.clients.get(i)) {
                    None => 3.0,
                    Some(c) if !c.active => 0.0,
                    Some(c) if c.bot => 2.0,
                    Some(_) => 1.0,
                };
                vm.set_return_float(t);
            }
            // edict_num, num_for_edict
            459 => vm.set_return(vm.parm_float(0) as i32),
            512 => vm.set_return_float(vm.parm(0) as f32),
            // buf_create: only "string" buffers
            460 => {
                if vm.argc >= 1 && vm.parm_string(0) != b"string" {
                    vm.set_return_float(-1.0);
                } else {
                    let i = match self.buffers.iter().position(Option::is_none) {
                        Some(i) => i,
                        None => {
                            self.buffers.push(None);
                            self.buffers.len() - 1
                        }
                    };
                    self.buffers[i] = Some(Vec::new());
                    vm.set_return_float(i as f32);
                }
            }
            461 => {
                let i = vm.parm_float(0) as i32;
                if let Some(b) = usize::try_from(i).ok().and_then(|i| self.buffers.get_mut(i)) {
                    *b = None;
                }
            }
            462 => {
                let n = self.buffer(vm, 0).map_or(-1.0, |b| b.len() as f32);
                vm.set_return_float(n);
            }
            463 => {
                let (from, to) = (vm.parm_float(0) as i32, vm.parm_float(1) as i32);
                let copy = self.buffer(vm, 0).cloned();
                if from != to
                    && let Some(copy) = copy
                    && let Some(dst) = self.buffer(vm, 1)
                {
                    *dst = copy;
                }
            }
            // buf_sort(buffer, compared length, backward)
            464 => {
                let n = vm.parm_float(1) as i32;
                let n = if n <= 0 { usize::MAX } else { n as usize };
                let down = vm.parm_float(2) != 0.0;
                if let Some(b) = self.buffer(vm, 0) {
                    sort_texts(b, n, down);
                    Self::shrink(b);
                }
            }
            465 => {
                let sep = vm.parm_string(1).to_vec();
                let joined = self.buffer(vm, 0).filter(|b| !b.is_empty()).map(|b| {
                    let mut out = Vec::new();
                    for (i, s) in b.iter().enumerate() {
                        if let Some(s) = s {
                            if out.len() + if i > 0 { sep.len() } else { 0 } + s.len() >= STRING_TEMP_LENGTH - 1 {
                                break;
                            }
                            out.extend_from_slice(&sep);
                            out.extend_from_slice(s);
                        }
                    }
                    out
                });
                match joined {
                    Some(s) => vm.set_return_string(&s),
                    None => vm.set_return(0),
                }
            }
            466 => {
                let i = vm.parm_float(1) as i32;
                let s = self.buffer(vm, 0).and_then(|b| usize::try_from(i).ok().and_then(|i| b.get(i)).cloned().flatten());
                match s {
                    Some(s) => vm.set_return_string(&s),
                    None => vm.set_return(0),
                }
            }
            467 => {
                let i = vm.parm_float(1) as i32;
                let s = vm.parm_string(2).to_vec();
                if (0..1_000_000).contains(&i)
                    && let Some(b) = self.buffer(vm, 0)
                {
                    let i = i as usize;
                    if b.len() <= i {
                        b.resize(i + 1, None);
                    }
                    b[i] = Some(s);
                    Self::shrink(b);
                }
            }
            // bufstr_add(buffer, text, at the end): the index, -1 when not
            468 => {
                let null = vm.parm(1) == 0;
                let s = vm.parm_string(1).to_vec();
                let at_end = vm.parm_float(2) != 0.0;
                let r = match self.buffer(vm, 0) {
                    Some(b) if !null => {
                        let i = if at_end { b.len() } else { b.iter().position(Option::is_none).unwrap_or(b.len()) };
                        if i == b.len() {
                            b.push(None);
                        }
                        b[i] = Some(s);
                        i as f32
                    }
                    _ => -1.0,
                };
                vm.set_return_float(r);
            }
            469 => {
                let i = vm.parm_float(1) as i32;
                if let Some(b) = self.buffer(vm, 0)
                    && let Ok(i) = usize::try_from(i)
                {
                    if let Some(s) = b.get_mut(i) {
                        *s = None;
                    }
                    Self::shrink(b);
                }
            }
            // asin, acos, atan, atan2, tan
            471 => vm.set_return_float(vm.parm_float(0).asin()),
            472 => vm.set_return_float(vm.parm_float(0).acos()),
            473 => vm.set_return_float(vm.parm_float(0).atan()),
            474 => vm.set_return_float(vm.parm_float(0).atan2(vm.parm_float(1))),
            475 => vm.set_return_float(vm.parm_float(0).tan()),
            // strlennocol, strdecolorize
            476 => vm.set_return_float(text::decolorize(vm.parm_string(0), false).len() as f32),
            477 => {
                let s = text::decolorize(vm.parm_string(0), true);
                vm.set_return_string(&s);
            }
            // strftime(local, format...): else UTC
            478 => {
                let format = var_string(vm, 1);
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
                let (ahead, zone) = if vm.parm_float(0) != 0.0 { local_zone(now) } else { (0, "GMT".into()) };
                vm.set_return_string(&strftime(&format, now, (ahead, &zone)));
            }
            // strtolower, strtoupper
            480 => {
                let s = var_string(vm, 0).to_ascii_lowercase();
                vm.set_return_string(&s);
            }
            481 => {
                let s = var_string(vm, 0).to_ascii_uppercase();
                vm.set_return_string(&s);
            }
            // cvar_defstring
            482 => {
                let name = Self::cvar_name(vm, 0)?;
                let d = self.console.cvars.get(&name).map_or_else(String::new, |c| c.default.clone());
                vm.set_return_string(d.as_bytes());
            }
            // strreplace, strireplace
            484 | 485 => {
                let (search, replace, subject) = (vm.parm_string(0).to_vec(), vm.parm_string(1).to_vec(), vm.parm_string(2).to_vec());
                let out = str_replace(&search, &replace, &subject, number == 485);
                vm.set_return_string(&out);
            }
            // crc16(case insensitive, text...)
            494 => {
                let s = var_string(vm, 1);
                vm.set_return_float(f32::from(text::crc16(&s, vm.parm_float(0) != 0.0)));
            }
            // cvar_type
            495 => {
                let name = Self::cvar_name(vm, 0)?;
                vm.set_return_float(self.console.cvars.type_flags(&name) as f32);
            }
            // numentityfields, entityfieldname, entityfieldtype,
            // getentityfieldstring, putentityfieldstring
            496 => vm.set_return_float(vm.progs.fields.len() as f32),
            497..=500 => {
                let i = vm.parm_float(0) as i32;
                let Some(def) = usize::try_from(i).ok().and_then(|i| vm.progs.fields.get(i)).cloned() else {
                    vm.warn(format!("entityfield: field index {i} out of bounds"));
                    match number {
                        498 => vm.set_return_float(-1.0),
                        500 => vm.set_return_float(0.0),
                        _ => vm.set_return_string(b""),
                    }
                    return Ok(true);
                };
                match number {
                    497 => vm.set_return(def.name),
                    498 => vm.set_return_float(f32::from(type_number(def.kind))),
                    _ => {
                        let e = self.edict(vm, 1)?;
                        if self.is_free(e) {
                            vm.warn(format!("entityfield: entity {e} is free"));
                            if number == 500 { vm.set_return_float(0.0) } else { vm.set_return_string(b"") }
                        } else if number == 499 {
                            let size = if def.kind == Type::Vector { 3 } else { 1 };
                            let empty = (0..size).all(|j| vm.field_int(e, def.ofs + j) == 0);
                            let s = if empty { Vec::new() } else { ugly_value(vm, def.kind, e, def.ofs) };
                            vm.set_return_string(&s);
                        } else {
                            let value = lossy(vm.parm_string(2));
                            let ok = crate::server::parse_epair(vm, e, &def, &value, false);
                            vm.set_return_float(if ok { 1.0 } else { 0.0 });
                        }
                    }
                }
            }
            // WritePicture(dest, name, max size): the picture's name, then
            // its JPEG's size (a short) and bytes (`Image_Compress`, at most
            // the size asked, 65535 at most), or a size of 0 when the
            // picture is missing or never fits
            501 => {
                let dest = self.write_dest(vm, vm.parm_float(0));
                let name = vm.parm_string(1).to_vec();
                let max_size = (vm.parm_float(2).max(0.0) as usize).min(65535);
                let extra_quality = self.console.cvars.number("sv_writepicture_quality") as i32;
                let jpeg = rexuiz_assets::image::load(&self.files, &lossy(&name))
                    .and_then(|image| rexuiz_assets::image::compress(&image, max_size, extra_quality))
                    .unwrap_or_default();
                if let Some(buffer) = self.dest_buffer(dest) {
                    crate::net::put(buffer, |w| {
                        w.bytes(&name);
                        w.byte(0);
                        w.short(jpeg.len() as i32);
                        w.bytes(&jpeg);
                    });
                }
            }
            // whichpack
            503 => match self.files.which_pack(&lossy(vm.parm_string(0))) {
                Some(p) => vm.set_return_string(p.as_bytes()),
                None => vm.set_return(0),
            },
            // uri_escape, uri_unescape
            510 => {
                let s = text::uri_escape(&var_string(vm, 0));
                vm.set_return_string(&s);
            }
            511 => {
                let s = text::uri_unescape(&var_string(vm, 0));
                vm.set_return_string(&s);
            }
            // uri_get(url, id[, content_type, delim, buffer, key]), on a
            // thread ([`crate::web`]); 1 when started. With a content type
            // and a separator, a POST (`uri_post`) of the separator, or of
            // buffer's strings joined by it. A key to sign with
            // (d0_blind_id) is left: the engine sends unsigned when it
            // cannot sign.
            513 => {
                let kind = if vm.argc >= 3 { lossy(vm.parm_string(2)) } else { String::new() };
                let post = (vm.argc >= 4 && !kind.is_empty()).then(|| {
                    let separator = vm.parm_string(3).to_vec();
                    let buffer = if vm.argc >= 5 { vm.parm_float(4) as i32 } else { -1 };
                    let body = match usize::try_from(buffer).ok().map(|b| self.buffers.get(b).and_then(Option::as_ref)) {
                        None => Some(separator),
                        Some(Some(strings)) => Some(strings.iter().map(|s| s.clone().unwrap_or_default()).collect::<Vec<_>>().join(&separator[..])),
                        Some(None) => None,
                    };
                    body.map(|b| (kind, b))
                });
                let started = match post {
                    Some(None) => {
                        vm.warn(format!("uri_get: invalid buffer {}", vm.parm_float(4)));
                        false
                    }
                    Some(Some(post)) => self.web.uri_get(&lossy(vm.parm_string(0)), vm.parm_float(1), self.program, Some(post)),
                    None => self.web.uri_get(&lossy(vm.parm_string(0)), vm.parm_float(1), self.program, None),
                };
                vm.set_return_float(if started { 1.0 } else { 0.0 });
            }
            // buf_cvarlist(buffer, pattern, antipattern)
            517 => {
                let pattern = vm.parm_string(1).to_vec();
                let anti = if vm.argc >= 3 { vm.parm_string(2).to_vec() } else { Vec::new() };
                let mut names: Vec<Vec<u8>> = self
                    .console
                    .cvars
                    .names("")
                    .into_iter()
                    .map(|n| n.as_bytes().to_vec())
                    .filter(|n| cvar_name_like(n, &pattern) && (anti.is_empty() || !cvar_name_like(n, &anti)))
                    .collect();
                names.sort();
                if let Some(b) = self.buffer(vm, 0) {
                    *b = names.into_iter().map(Some).collect();
                }
            }
            // cvar_description
            518 => {
                let name = Self::cvar_name(vm, 0)?;
                let d = self.console.cvars.get(&name).and_then(|c| c.description.clone()).unwrap_or_else(|| "custom cvar".into());
                vm.set_return_string(d.as_bytes());
            }
            // gettime: seconds since the server started
            519 => vm.set_return_float(self.started.elapsed().as_secs_f32()),
            // callfunction(..., name): the last argument names it
            605 => {
                let name = lossy(vm.parm_string(vm.argc.saturating_sub(1)));
                if name.is_empty() {
                    bail!("callfunction: bad string");
                }
                let Some(func) = vm.progs.function(&name) else { bail!("VM_callfunciton: function {name} not found !") };
                let first = vm.progs.functions[func].first_statement;
                if first < 0 {
                    self.call(vm, (-first) as u32)?;
                } else if func > 0 {
                    vm.argc -= 1;
                    vm.execute(func, self)?;
                    vm.argc += 1;
                }
            }
            // isfunction
            607 => {
                let name = lossy(vm.parm_string(0));
                if name.is_empty() {
                    bail!("isfunction: bad string");
                }
                vm.set_return_float(if vm.progs.function(&name).is_some() { 1.0 } else { 0.0 });
            }
            // getextresponse: the oldest `extResponse` packet received,
            // `"ADDRESS" TEXT`, or the null string.
            624 => match self.extresponses.pop_front() {
                Some(text) => vm.set_return_string(text.as_bytes()),
                None => vm.set_return(0),
            },
            // net_sendpacket(ADDRESS, DATA): DATA as a connectionless
            // packet from the server's socket; 1 when sent, 0 for a bad
            // address (warned).
            801 => {
                let (address, data) = (lossy(vm.parm_string(0)), vm.parm_string(1).to_vec());
                let port = self.console.cvars.number("port") as u16;
                match crate::net::packet_address(&address, port) {
                    Some(to) => {
                        self.outbox.push((to, [&b"\xff\xff\xff\xff"[..], &data].concat()));
                        vm.set_return_float(1.0);
                    }
                    None => {
                        self.print(format!("VM_net_sendpacket: bad address: {address}\n"));
                        vm.set_return_float(0.0);
                    }
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

/// `VM_strreplace`: every `search` in `subject` by `replace`;
/// `insensitive` for `strireplace`. An empty `search` puts `replace`
/// before each byte.
fn str_replace(search: &[u8], replace: &[u8], subject: &[u8], insensitive: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let eq = |a: &[u8], b: &[u8]| if insensitive { a.eq_ignore_ascii_case(b) } else { a == b };
    let mut i = 0;
    while i + search.len() <= subject.len() {
        if eq(&subject[i..i + search.len()], search) {
            out.extend_from_slice(replace);
            if search.is_empty() {
                // (After the last character too.)
                out.extend(subject.get(i));
                i += 1;
            } else {
                i += search.len();
            }
        } else {
            out.push(subject[i]);
            i += 1;
        }
    }
    out.extend_from_slice(&subject[i.min(subject.len())..]);
    out.truncate(STRING_TEMP_LENGTH - 1);
    out
}

/// A word of a text a program split: its characters, and where it starts
/// and ends in the text.
pub type Token = (Vec<u8>, usize, usize);

/// The words the engine keeps of a text, and the bytes it reads of it
/// (`MAX_INPUTLINE / 2`, `MAX_INPUTLINE - 1`).
const MAX_TOKENS: usize = 8192;
const MAX_TOKENIZED: usize = 16383;

/// `ISWHITESPACE`: not every control character is one.
fn white(c: u8) -> bool {
    matches!(c, 0 | b' ' | b'\t' | b'\r' | b'\n')
}

/// The words `next` finds in `text`: it gives the one at a place, or past
/// the comments there, and where it ends. A word after a comment starts
/// where the comment does, as in the engine.
fn words_of(text: &[u8], next: fn(&[u8], usize) -> Option<(Vec<u8>, usize)>) -> Vec<Token> {
    let text = &text[..text.len().min(MAX_TOKENIZED)];
    let mut out = Vec::new();
    let mut at = 0;
    while out.len() < MAX_TOKENS {
        at += text[at..].iter().take_while(|&&c| white(c)).count();
        let Some((word, end)) = next(text, at) else { break };
        out.push((word, at, end));
        at = end;
    }
    out
}

/// `at`, past spaces, `//` comments and, with `blocks`, `/* */` ones;
/// `None` at the end of `b`.
fn past_comments(b: &[u8], mut at: usize, blocks: bool) -> Option<usize> {
    loop {
        at += b[at..].iter().take_while(|&&c| white(c)).count();
        let rest = &b[at..];
        if rest.starts_with(b"//") {
            at += rest.iter().take_while(|c| !matches!(c, b'\n' | b'\r')).count();
        } else if blocks && rest.starts_with(b"/*") {
            at += rest[1..].windows(2).position(|w| w == b"*/").map_or(rest.len(), |i| i + 3);
        } else {
            return (!rest.is_empty()).then_some(at);
        }
    }
}

/// `tokenize` (`COM_ParseToken_VM_Tokenize`): words, texts between `"` or
/// `'` (where `\n`, `\t` and `\` before another character are escapes),
/// and the characters `{}()[]:,;` alone. Comments are skipped.
pub fn tokenize_vm(text: &[u8]) -> Vec<Token> {
    const ALONE: &[u8] = b"{}()[]:,;";
    words_of(text, |b, at| {
        let mut at = past_comments(b, at, true)?;
        let first = b[at];
        if ALONE.contains(&first) {
            return Some((vec![first], at + 1));
        }
        if !matches!(first, b'"' | b'\'') {
            let end = at + b[at..].iter().take_while(|&&c| !white(c) && !ALONE.contains(&c)).count();
            return Some((b[at..end].to_vec(), end));
        }
        let mut word = Vec::new();
        at += 1;
        while at < b.len() && b[at] != first {
            if b[at] == b'\\' && at + 1 < b.len() {
                at += 1;
                word.push(match b[at] {
                    b'n' => b'\n',
                    b't' => b'\t',
                    c => c,
                });
            } else {
                word.push(b[at]);
            }
            at += 1;
        }
        Some((word, (at + 1).min(b.len())))
    })
}

/// `tokenize_console` (`COM_ParseToken_Console`): words and texts between
/// `"` (`\"` and `\\` escaped), as the console splits them. Comments are
/// skipped.
pub fn tokenize_console(text: &[u8]) -> Vec<Token> {
    words_of(text, |b, at| {
        let mut at = past_comments(b, at, false)?;
        if b[at] != b'"' {
            let end = at + b[at..].iter().take_while(|&&c| !white(c)).count();
            return Some((b[at..end].to_vec(), end));
        }
        let mut word = Vec::new();
        at += 1;
        while at < b.len() && b[at] != b'"' {
            if b[at] == b'\\' && matches!(b.get(at + 1), Some(b'"' | b'\\')) {
                at += 1;
            }
            word.push(b[at]);
            at += 1;
        }
        Some((word, (at + 1).min(b.len())))
    })
}

/// `tokenizebyseparator`: the pieces of `text` between any of the
/// `separators`, empty ones kept but the one after a last separator.
pub fn tokenize_separators(text: &[u8], separators: &[Vec<u8>]) -> Vec<Token> {
    let text = &text[..text.len().min(MAX_TOKENIZED)];
    let mut out = Vec::new();
    let mut at = 0;
    while out.len() < MAX_TOKENS {
        let found = (at..text.len()).find_map(|i| separators.iter().find(|s| text[i..].starts_with(s)).map(|s| (i, i + s.len())));
        let (end, next) = found.unwrap_or((text.len(), text.len()));
        out.push((text[at..end].to_vec(), at, end));
        at = next;
        if at >= text.len() {
            break;
        }
    }
    out
}

/// `strpad`: `s` filled with spaces to `pad` characters, after it, or
/// before it when `pad` is negative (`"%*s"` with `-pad`).
fn pad_text(mut s: Vec<u8>, pad: i32) -> Vec<u8> {
    // (No longer than a temporary text.)
    let fill = vec![b' '; (pad.unsigned_abs() as usize).min(STRING_TEMP_LENGTH - 1).saturating_sub(s.len())];
    if pad < 0 {
        return [fill, s].concat();
    }
    s.extend(fill);
    s
}

/// `strconv`: `s` with its letters' case (1 lower, 2 upper), and its
/// letters' and digits' colour changed (1 white, 2 red, 5 and 6 one in
/// two; digits also 3 and 4, the special ones), 0 as they are.
fn convert_text(s: &mut [u8], case: i32, alpha: i32, number: i32) {
    for (i, c) in s.iter_mut().enumerate() {
        let (red, low) = (*c & 128, *c & 127);
        // The special digits are 30 before the others.
        let digit = |zero: u8| low.checked_sub(zero).filter(|d| *d < 10);
        if let Some(d) = digit(b'0').or_else(|| digit(b'0' - 30)) {
            *c = match number {
                1 => b'0' + d,
                2 => b'0' + 128 + d,
                3 => b'0' - 30 + d,
                4 => b'0' + 128 - 30 + d,
                _ => *c,
            };
        } else if low.is_ascii_alphabetic() {
            let red = match alpha {
                1 => 0,
                2 => 128,
                5 | 6 => 128 * u8::from((i as i32 & 1) == alpha - 5),
                _ => red,
            };
            *c = red
                | match case {
                    1 => low.to_ascii_lowercase(),
                    2 => low.to_ascii_uppercase(),
                    _ => low,
                };
        } else if low >= 16 {
            *c = match alpha {
                1 => low,
                2 => low | 128,
                _ => *c,
            };
        }
    }
}

/// `buf_sort`: a buffer's texts by their first `length` bytes, the empty
/// ones and the holes last both ways (`BufStr_SortStringsUP`, `DOWN`).
fn sort_texts(texts: &mut [Option<Vec<u8>>], length: usize, down: bool) {
    texts.sort_by(|x, y| {
        let key = |s: &Option<Vec<u8>>| s.as_ref().map_or(Vec::new(), |s| s[..s.len().min(length)].to_vec());
        let (a, b) = (key(x), key(y));
        // (Holes after the empty texts, for `shrink` to drop.)
        a.is_empty().cmp(&b.is_empty()).then(if down { b.cmp(&a) } else { a.cmp(&b) }).then(x.is_none().cmp(&y.is_none()))
    });
}

/// Whether `buf_cvarlist`'s `pattern` takes the cvar `name`: with a `*` or
/// a `?`, the whole name matches it; without, the name begins with it, so
/// that an empty one takes every cvar. Letter case counts.
fn cvar_name_like(name: &[u8], pattern: &[u8]) -> bool {
    if pattern.iter().any(|c| matches!(c, b'*' | b'?')) { text::match_pattern(name, pattern, false) } else { name.starts_with(pattern) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_print_as_the_engine_prints_them() {
        // 1e10 does not fit the engine's 32-bit integer test, so it keeps
        // its decimals there too.
        assert_eq!((ftos(3.0).as_str(), ftos(-0.5).as_str(), ftos(1e10).as_str()), ("3", "-0.500000", "10000000000.000000"));
        assert_eq!(vtos([1.0, -2.25, 300.0]), "'  1.0  -2.2 300.0'");
        assert_eq!(atov(b"'1 2 3'"), [1.0, 2.0, 3.0]);
        assert_eq!(atov(b"5"), [5.0, 0.0, 0.0]);
    }

    #[test]
    fn empty_texts_sort_last() {
        let texts = |t: &[&str]| t.iter().map(|t| if *t == "-" { None } else { Some(t.as_bytes().to_vec()) }).collect::<Vec<_>>();
        let mut t = texts(&["b", "-", "", "a", "ab"]);
        sort_texts(&mut t, usize::MAX, false);
        assert_eq!(t, texts(&["a", "ab", "b", "", "-"]));
        sort_texts(&mut t, usize::MAX, true);
        assert_eq!(t, texts(&["b", "ab", "a", "", "-"]));
    }

    #[test]
    fn cvars_are_listed_by_their_first_letters_or_a_pattern() {
        assert!(cvar_name_like(b"g_ctf", b"") && cvar_name_like(b"g_ctf", b"g_"));
        assert!(!cvar_name_like(b"g_ctf", b"_") && !cvar_name_like(b"g_ctf", b"ctf") && !cvar_name_like(b"g_ctf", b"G_"));
        assert!(cvar_name_like(b"g_ctf", b"*ctf") && !cvar_name_like(b"g_ctf_x", b"*ctf") && cvar_name_like(b"g_ctf", b"g_ct?"));
    }

    #[test]
    fn tokens_keep_their_places() {
        fn words(t: &[Token]) -> Vec<&str> {
            t.iter().map(|w| std::str::from_utf8(&w.0).unwrap()).collect()
        }
        let t = tokenize_vm(b"say \"hi there\" {x}");
        assert_eq!(words(&t), ["say", "hi there", "{", "x", "}"]);
        assert_eq!((t[1].1, t[1].2), (4, 14));
        assert_eq!(words(&tokenize_vm(b"a,b;[c] 'd\\n\\'e' /* f\n */ g // h\ni")), ["a", ",", "b", ";", "[", "c", "]", "d\n'e", "g", "i"]);
        assert_eq!(words(&tokenize_vm(b"a /* b")), ["a"]);
        let t = tokenize_console(b"a // b\n\"c \\\"d\" e,f // g");
        assert_eq!(words(&t), ["a", "c \"d", "e,f"]);
        // (After a comment, from where it starts.)
        assert_eq!((t[1].1, t[1].2), (2, 14));
        // Old coloured letters are one byte each, whatever follows them.
        assert_eq!(tokenize_console(b"\xe1\xe2 x"), [(b"\xe1\xe2".to_vec(), 0, 2), (b"x".to_vec(), 3, 4)]);
        assert_eq!(words(&tokenize_separators(b"a:b::c", &[b":".to_vec()])), ["a", "b", "", "c"]);
        assert_eq!(words(&tokenize_separators(b"a:b:", &[b":".to_vec()])), ["a", "b"]);
        assert_eq!(words(&tokenize_separators(b"", &[b":".to_vec()])), [""]);
    }

    #[test]
    fn texts_are_padded_and_coloured() {
        assert_eq!((pad_text(b"ab".to_vec(), 4), pad_text(b"ab".to_vec(), -4), pad_text(b"ab".to_vec(), 1)), (b"ab  ".to_vec(), b"  ab".to_vec(), b"ab".to_vec()));
        let convert = |s: &[u8], case, alpha, number| {
            let mut s = s.to_vec();
            convert_text(&mut s, case, alpha, number);
            s
        };
        assert_eq!(convert(b"aB1!", 2, 2, 1), b"\xc1\xc21\xa1");
        assert_eq!(convert(b"\xe1\xc21", 1, 1, 3), b"ab\x13");
        assert_eq!(convert(b"abcd", 0, 5, 0), b"\xe1b\xe3d");
    }

    #[test]
    fn replace_and_dates() {
        assert_eq!(str_replace(b"ab", b"X", b"abcAB", false), b"XcAB");
        assert_eq!(str_replace(b"ab", b"X", b"abcAB", true), b"XcX");
        assert_eq!(str_replace(b"", b"X", b"ab", false), b"XaXbX");
        assert_eq!(str_replace(b"", b"X", b"", false), b"X");
        assert_eq!(strftime(b"%Y-%m-%d %H:%M:%S %j %a", 951_782_400, (0, "GMT")), b"2000-02-29 00:00:00 060 Tue");
        assert_eq!(strftime(b"%a %b %e %H:%M:%S %Z %Y %w %s", 951_782_400, (-3600, "AZOT")), b"Mon Feb 28 23:00:00 AZOT 2000 1 951782400");
    }
}
