//! The server: the QuakeC program and the engine state its built-ins
//! work on (`sv_main.c`, `prvm_edict.c`).
//!
//! [`Server`] holds the [`Vm`] and an [`Engine`]; the engine answers the
//! program's built-in calls ([`crate::builtins`]). A map starts as
//! `SV_SpawnServer` starts it ([`Server::spawn`]): the world model and its
//! submodels are precached, the world entity is set up, and each entity of
//! the map is read and given to its spawn function.

use std::collections::HashMap;

use anyhow::{Context, Result, bail};
use rexuiz_assets::bsp::Bsp;
use rexuiz_assets::collision::Collision;
use rexuiz_assets::vfs::Vfs;

use crate::console::{Console, Cvars};
use rexuiz_assets::math::{self, Vec3};
use crate::offsets::{self, Fields, Globals};
use crate::progs::Progs;
use crate::vm::Vm;

/// `MAX_EDICTS`.
pub const MAX_EDICTS: u32 = 32768;
/// `MAX_MODELS` and `MAX_SOUNDS`.
pub const MAX_MODELS: usize = 8192;
pub const MAX_SOUNDS: usize = 4096;
/// The entity count the fields start with, and how they grow
/// (`PRVM_MEM_IncreaseEdicts`).
const EDICTS_START: u32 = 512;
const EDICTS_STEP: u32 = 256;

/// `SOLID_*`.
pub mod solid {
    pub const NOT: f32 = 0.0;
    pub const TRIGGER: f32 = 1.0;
    pub const BBOX: f32 = 2.0;
    pub const SLIDEBOX: f32 = 3.0;
    pub const BSP: f32 = 4.0;
    pub const CORPSE: f32 = 5.0;
}

/// `MOVETYPE_*`.
pub mod movetype {
    pub const NONE: f32 = 0.0;
    pub const WALK: f32 = 3.0;
    pub const STEP: f32 = 4.0;
    pub const FLY: f32 = 5.0;
    pub const TOSS: f32 = 6.0;
    pub const PUSH: f32 = 7.0;
    pub const NOCLIP: f32 = 8.0;
    pub const FLYMISSILE: f32 = 9.0;
    pub const BOUNCE: f32 = 10.0;
    pub const BOUNCEMISSILE: f32 = 11.0;
    pub const FOLLOW: f32 = 12.0;
    pub const FAKEPUSH: f32 = 13.0;
    pub const FLY_WORLDONLY: f32 = 33.0;
    /// `MOVETYPE_USER_FIRST` to `_LAST`: the program moves them itself.
    pub const USER_FIRST: f32 = 128.0;
    pub const USER_LAST: f32 = 191.0;
    pub const PHYSICS: f32 = 32.0;
}

/// `FL_ITEM`.
pub const FL_ITEM: i32 = 256;
/// `SPAWNFLAG_NOT_*`, read when `sv_use_default_spawnflags` is on.
pub const SPAWNFLAG_NOT_EASY: i32 = 256;
pub const SPAWNFLAG_NOT_MEDIUM: i32 = 512;
pub const SPAWNFLAG_NOT_HARD: i32 = 1024;
pub const SPAWNFLAG_NOT_DEATHMATCH: i32 = 2048;

/// What the engine knows of a precached model.
#[derive(Debug, Clone)]
pub struct Model {
    pub name: String,
    /// A brush model: the world (0) or a submodel (`*N`).
    pub brush: Option<usize>,
    /// Bounds without rotation, with a yaw, and with any rotation
    /// (`normalmins`, `yawmins`, `rotatedmins`).
    pub normal: (Vec3, Vec3),
    pub yaw: (Vec3, Vec3),
    pub rotated: (Vec3, Vec3),
    /// A Quake, MD3 or skeletal model (`mod_alias`): its pitch is turned
    /// the other way ([`Engine::pitch_sign`]).
    pub alias: bool,
    /// Its tags or bones, for `gettagindex` and `gettaginfo`.
    pub tags: Option<std::sync::Arc<rexuiz_assets::tags::TagModel>>,
}

impl Model {
    fn with_bounds(name: &str, brush: Option<usize>, mins: Vec3, maxs: Vec3) -> Self {
        // `Mod_Alias_CalculateBoundingBox`: the yaw bounds use the radius
        // in the plane, the rotated ones the radius in space.
        let corners = [mins, maxs];
        let (mut r2, mut r3) = (0f32, 0f32);
        for x in corners {
            for y in corners {
                for z in corners {
                    let p = [x[0], y[1], z[2]];
                    r2 = r2.max((p[0] * p[0] + p[1] * p[1]).sqrt());
                    r3 = r3.max(math::length(p));
                }
            }
        }
        Self { name: name.into(), brush, normal: (mins, maxs), yaw: ([-r2, -r2, mins[2]], [r2, r2, maxs[2]]), rotated: ([-r3; 3], [r3; 3]), alias: false, tags: None }
    }
}

/// An entity's engine-side state (`edict_engineprivate_t`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Edict {
    pub free: bool,
    /// When it was freed, in server seconds.
    pub free_time: f64,
    /// Linked into the world (`World_LinkEdict`): traces see it.
    pub linked: bool,
    /// Its absolute box when linked.
    pub absmin: Vec3,
    pub absmax: Vec3,
    /// Has had a frame: a new entity neither thinks nor moves in the
    /// frame it was made (`priv.server->move`,
    /// `sv_gameplayfix_delayprojectiles`).
    pub moved: bool,
    /// [`MARK_WAIT_FOR_SETORIGIN`] while a push runs touch functions,
    /// [`MARK_SETORIGIN_CAUGHT`] once one moved it, else 0.
    pub mark: i8,
    /// Came to rest on a brush entity (`suspendedinairflag`): it falls
    /// when that one is removed.
    pub suspended_in_air: bool,
    /// Where `MOVETYPE_STEP`'s water was last checked, and whether to
    /// check again anyway (`waterposition_origin`, `_forceupdate`).
    pub water_position: Vec3,
    pub water_force_update: bool,
    /// Where a pusher found it, to put it back when blocked
    /// (`moved_from`, `moved_fromangles`).
    pub moved_from: Vec3,
    pub moved_from_angles: Vec3,
}

/// An entity's absolute box in [`Engine::links`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Link {
    pub min: Vec3,
    pub max: Vec3,
}

impl Link {
    /// Not linked: a box no test meets.
    pub const NONE: Link = Link { min: [f32::INFINITY; 3], max: [f32::NEG_INFINITY; 3] };
}

/// `PRVM_EDICT_MARK_WAIT_FOR_SETORIGIN` and `_SETORIGIN_CAUGHT`.
pub const MARK_WAIT_FOR_SETORIGIN: i8 = -1;
pub const MARK_SETORIGIN_CAUGHT: i8 = -2;

/// Commands of a game's configs that only a client has (key bindings,
/// sound and video): a server skips them quietly.
const CLIENT_COMMANDS: &[&str] = &["bind", "unbind", "unbindall", "in_bind", "in_unbind", "bindlist", "cd", "play", "play2", "playvol", "vid_restart", "r_restart", "snd_restart", "menu_restart", "cl_cmd", "togglemenu", "toggleconsole"];

/// A player's slot (`client_t`): a person with a connection or a bot.
#[derive(Debug, Clone, Default)]
pub struct Client {
    pub active: bool,
    /// A bot (`spawnclient`): no connection.
    pub bot: bool,
    /// A person's connection (`netconnection`); `None` for a bot.
    pub connection: Option<Box<crate::net::Connection>>,
    /// The name, and the last one announced (`name`, `old_name`).
    pub name: String,
    pub old_name: String,
    /// Shirt and pants (`colors`), and the last ones announced.
    pub colors: i32,
    pub old_colors: i32,
    /// The score, and the last one announced; -666 while joining.
    pub frags: i32,
    pub old_frags: i32,
    /// `playermodel` and `playerskin`, as the client asked.
    pub player_model: String,
    pub player_skin: String,
    /// The sign-on steps done (`prespawned`, `spawned`, `begun`): a bot
    /// has them all at once.
    pub prespawned: bool,
    pub spawned: bool,
    pub begun: bool,
    /// When a client that has begun on a `rust_client_only` map must have
    /// said it is a Rust client (`realtime`, seconds); 0 when not waiting.
    pub rust_check_at: f64,
    /// When such a client, told where to get the Rust client, is dropped
    /// (`realtime`, seconds); 0 when not.
    pub rust_drop_at: f64,
    /// `sendsignon`: 1 while the server info is on its way, 2 until
    /// `prespawn` (no reliable data goes then), 0 after.
    pub send_signon: u8,
    /// `ClientConnect` ran: `ClientDisconnect` runs when it leaves.
    pub client_connect_called: bool,
    /// `parm1` to `parm16` kept for the client between maps.
    pub spawn_parms: [f32; crate::net::NUM_SPAWN_PARMS],
    /// The last move received (`cmd`).
    pub cmd: crate::net::UserCmd,
    /// The last predicted move run, and the highest move sequence seen.
    pub move_sequence: u32,
    pub movement_highest_seen: u32,
    /// Moves received per sequence over the last 256, -1 for a lost
    /// one (`movement_count`).
    pub movement_count: Vec<i8>,
    /// Moves run as they come until then, in seconds of frames
    /// (`clmovement_inputtimeout`); and prediction refused until that
    /// real time (`clmovement_disabletimeout`).
    pub clmovement_inputtimeout: f64,
    pub clmovement_disable_timeout: f64,
    /// The round trip, seconds.
    pub ping: f64,
    /// The latest entity frame the client acknowledged.
    pub latest_frame: i32,
    /// The stats sent with the last frame (`stats`), `MAX_CL_STATS`.
    pub stats: Vec<i32>,
    /// `rate` and `rate_burstsize`, bytes.
    pub rate: i32,
    pub rate_burstsize: i32,
    /// When the client connected and may next change its name, and when
    /// the next keep-alive goes during the sign-on, in real seconds.
    pub connect_time: f64,
    pub name_time: f64,
    pub keepalive_time: f64,
    /// The weapon model shown, and its precache index (`STAT_WEAPON`).
    pub weapon_model: String,
    pub weapon_model_index: i32,
    /// The entity the client sees from (`clientcamera`).
    pub camera: i32,
    /// Unreliable data waiting, and where each piece of it ends
    /// (`unreliablemsg`, `unreliablemsg_splitpoint`).
    pub unreliable: Vec<u8>,
    pub split_points: Vec<usize>,
    /// Its reliable message grew too big: it is dropped.
    pub overflowed: bool,
    /// The view angles a `fixangle` asked to set, to send to the client.
    pub fixangle: Option<rexuiz_assets::math::Vec3>,
    /// What the client said it is (`clientversion`), such as
    /// `rexuiz-rs-b818` for the Rust viewer; empty until then.
    pub version: String,
    /// The players' armour last sent to this Rust viewer (`rs_armor`,
    /// [`crate::net::armor_glow_line`]), and when, in real seconds.
    pub armor_glow: String,
    pub armor_glow_time: f64,
    /// Its system, when a Rust viewer tells it in its `clientversion`
    /// ([`rexuiz_assets::os::Os::from_client_version`]).
    pub os: Option<rexuiz_assets::os::Os>,
    /// Its build number, when a Rust viewer has one
    /// ([`rexuiz_assets::os::build_from_client_version`]).
    pub build: Option<u32>,
    /// The players' systems last sent to this Rust viewer (`rs_os`,
    /// [`crate::net::os_line`]), and when, in real seconds.
    pub os_sent: String,
    pub os_time: f64,
    /// A file being sent over the game connection (`download_file`).
    pub download: Option<crate::net::Download>,
    /// What it was sent of the entities and stats.
    pub frames: crate::entframes::ClientFrames,
}

/// A string buffer's strings (`prvm_stringbuffer_t`), `None` for a hole.
pub type StringBuffer = Vec<Option<Vec<u8>>>;

/// A file a program opened (`fopen`).
#[derive(Debug)]
pub enum OpenFile {
    /// Read from its start, `at` bytes in. `data` is read on the first
    /// `fgets` (`None` until then): `file_exists` opens and closes files,
    /// models among them, without reading them, as the engine's files
    /// unpack as they are read.
    Read { name: String, data: Option<Vec<u8>>, at: usize },
    /// Written, on disk: `data/NAME` in the user game folder (the last
    /// mounted), as `FS_OpenRealFile`. Buffered; written out at `fclose`,
    /// or when the handle is dropped (a new map's program).
    Write(std::io::BufWriter<std::fs::File>),
}

/// The loaded map.
pub struct World {
    pub name: String,
    pub bsp: Bsp,
    /// The world model's brushes and curved surfaces.
    pub collision: Collision,
    /// Each submodel's brushes (`*1`...), index 0 unused.
    pub submodels: Vec<Collision>,
    /// The map's worldspawn sets `"rust_client_only" "1"`: it uses what
    /// only the Rust client draws, and other clients are sent away with
    /// a message (see `Engine::check_rust_clients`).
    pub rust_client_only: bool,
}

/// The engine state the built-ins use.
pub struct Engine {
    pub console: Console,
    pub files: Vfs,
    /// Server time in seconds (`sv.time`).
    pub time: f64,
    /// The length of the frame being run (`sv.frametime`), seconds.
    pub frame_time: f64,
    /// When the map started, for entity reuse (`prog->starttime`).
    pub start_time: f64,
    pub max_clients: u32,
    pub edicts: Vec<Edict>,
    /// Each entity's linked box, [`Link::NONE`] when unlinked: what
    /// [`Engine::linked_in`] scans, 24 bytes an entity where an [`Edict`]
    /// takes 96. Kept by [`Engine::link`] and [`Engine::unlink`]; the
    /// edict's `free` and `linked` stay the authority, so a box left over
    /// costs only a check.
    pub links: Vec<Link>,
    /// Entities in use or freed, world included (`num_edicts`).
    pub num_edicts: u32,
    pub fields: Fields,
    pub globals: Globals,
    /// A saved game was loaded and waits for its players
    /// (`sv.loadgame`); the game is paused until they are back.
    pub loadgame: bool,
    /// The last surface the program asked about ([`crate::surfaces`]).
    pub surface_cache: Option<crate::surfaces::Surface>,
    /// Web requests and downloads running ([`crate::web`]).
    pub web: crate::web::Web,
    /// How many times the program was loaded afresh: a `uri_get` answer
    /// goes only to the program load that asked.
    pub program: u64,
    /// `sv.model_precache` and `sv.sound_precache`: index 0 is "".
    pub models: Vec<Model>,
    pub sounds: Vec<String>,
    pub world: Option<World>,
    /// Loading a map: precaches may be added without a warning
    /// (`ss_loading`).
    pub loading: bool,
    /// Reuse freed entities at once (while a map loads,
    /// `prvm_reuseedicts_always_allow`).
    pub reuse_always: bool,
    /// What was printed, oldest first.
    pub prints: Vec<String>,
    pub(crate) rng: u64,
    /// `tokenize`'s words and where each starts and ends in its text.
    pub(crate) tokens: Vec<(String, usize, usize)>,
    pub(crate) model_cache: HashMap<String, Option<Model>>,
    /// Engine strings that stay for the whole run (`PRVM_SetEngineString`),
    /// one per text.
    engine_strings: HashMap<Vec<u8>, i32>,
    /// The player slots, `max_clients` of them; entity `n` is slot `n - 1`.
    pub clients: Vec<Client>,
    /// String buffers (`buf_create`), `None` once deleted.
    pub buffers: Vec<Option<StringBuffer>>,
    /// Files the program opened, by handle (`PRVM_MAX_OPENFILES` 256).
    pub open_files: Vec<Option<OpenFile>>,
    /// File searches, by handle (`PRVM_MAX_OPENSEARCHES` 128).
    pub searches: Vec<Option<Vec<String>>>,
    /// `lightstyle`s, by style.
    pub light_styles: Vec<Vec<u8>>,
    /// Particle effect names by number (`sv.particleeffectname`), read at
    /// the first `particleeffectnum` of a map; empty until then.
    pub particle_effects: Vec<String>,
    /// `addstat`: stat number, type and field.
    pub stats: Vec<(i32, i32, u32)>,
    /// When the server started, for `gettime`.
    pub started: std::time::Instant,
    /// Touches running inside touches (`recursive_call`).
    pub(crate) touch_depth: u32,
    /// The host's clock, seconds (`realtime`): timeouts and rates.
    pub realtime: f64,
    /// The game is paused (`sv.paused`).
    pub paused: bool,
    /// The message buffers ([`crate::net`]): `sv.datagram`,
    /// `sv.reliable_datagram`, `sv.signon`, and the entity update a
    /// `SendEntity` function writes.
    pub datagram: Vec<u8>,
    /// Every broadcast that [`Engine::flush_broadcast`] gave the
    /// clients, kept for the tests: their clients, with no connection,
    /// get none.
    #[cfg(test)]
    pub broadcasts: Vec<u8>,
    pub reliable_datagram: Vec<u8>,
    pub signon: Vec<u8>,
    pub entity_message: Vec<u8>,
    /// The entities prepared for the clients this frame.
    pub sending: crate::entframes::Sending,
    /// The client game offered to clients, if found.
    pub csqc: Option<crate::net::CsqcProgs>,
    /// Packets to send, and where.
    pub outbox: Vec<(std::net::SocketAddr, Vec<u8>)>,
    /// The `extResponse` packets received (`sv_net_extresponse`), oldest
    /// first, each `"ADDRESS" TEXT`, at most [`crate::net::EXTRESPONSE_MAX`]:
    /// the program reads them with `getextresponse` (Rexuiz's country
    /// lookup, `ip2c.qc`).
    pub extresponses: std::collections::VecDeque<String>,
    /// `serverflags` kept between maps (`svs.serverflags`), 0 after `map`.
    pub server_flags: f32,
    /// `checkclient`'s player, when it was picked, and the clusters its
    /// eye sees (`sv.lastcheck`, `sv.lastchecktime`, `checkpvs`; empty
    /// without visibility data).
    pub last_check: u32,
    pub last_check_time: f64,
    pub check_pvs: Vec<u8>,
}

impl Engine {
    pub fn print(&mut self, text: impl Into<String>) {
        let text = text.into();
        if self.prints.len() >= 4096 {
            self.prints.drain(..1024);
        }
        self.prints.push(text);
    }

    /// The text of a game file (`exec`, `fopen` for reading).
    pub fn read_text(&self, name: &str) -> Option<String> {
        self.files.read(name).map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    /// A string that stays (a model's or map's name), made once per text.
    pub fn engine_string(&mut self, vm: &mut Vm, text: &[u8]) -> i32 {
        if let Some(&s) = self.engine_strings.get(text) {
            return s;
        }
        let s = vm.alloc_string(text);
        self.engine_strings.insert(text.to_vec(), s);
        s
    }

    /// `saveconfig [FILE]` (`Host_SaveConfig_to`): the saved cvars
    /// ([`crate::console::Cvars::write_variables`]) to `FILE`,
    /// `config.cfg` by default, in the user's game directory (the last
    /// mounted). Nothing before a map ran (the engine skips its first
    /// frames, so a startup crash keeps the old file); key bindings are a
    /// client's and are not written. Rexuiz's server code runs it after a
    /// save, for the slot's description (`_slot_descriptionN`).
    pub fn save_config(&mut self, file: &str) {
        if self.world.is_none() {
            return;
        }
        if file != "config.cfg" {
            self.print(format!("Saving to {file}\n"));
        }
        let path = match self.files.game_dirs().last() {
            Some(dir) if !rexuiz_assets::vfs::nasty_path(file) => dir.join(file),
            _ => {
                self.print(format!("Couldn't write {file}.\n"));
                return;
            }
        };
        if std::fs::write(&path, self.console.cvars.write_variables()).is_err() {
            self.print(format!("Couldn't write {file}.\n"));
        }
    }

    /// Whether entity `n` is free.
    pub fn is_free(&self, n: u32) -> bool {
        self.edicts.get(n as usize).is_none_or(|e| e.free)
    }

    /// `PRVM_ED_CanAlloc`.
    fn can_alloc(&self, e: &Edict, never_in_same_frame: bool, startup: f64) -> bool {
        if !e.free {
            return false;
        }
        if self.reuse_always {
            return true;
        }
        if self.time <= e.free_time + 0.1 && never_in_same_frame {
            return false;
        }
        e.free_time < self.start_time + startup || self.time > e.free_time + 1.0
    }

    /// Whether entity `n` may be given out again (`PRVM_ED_CanAlloc`
    /// with the `prvm_reuseedicts_*` cvars).
    pub fn reusable(&self, n: u32) -> bool {
        let never = self.console.cvars.number("prvm_reuseedicts_neverinsameframe") != 0.0;
        let startup = f64::from(self.console.cvars.number("prvm_reuseedicts_startuptime"));
        self.edicts.get(n as usize).is_some_and(|e| self.can_alloc(e, never, startup))
    }

    /// `PRVM_ED_Alloc`: a free entity past the players', else a new one.
    pub fn alloc(&mut self, vm: &mut Vm) -> Result<u32> {
        let never = self.console.cvars.number("prvm_reuseedicts_neverinsameframe") != 0.0;
        let startup = f64::from(self.console.cvars.number("prvm_reuseedicts_startuptime"));
        let first = self.max_clients + 1;
        for n in first..self.num_edicts {
            if self.can_alloc(&self.edicts[n as usize], never, startup) {
                self.clear(vm, n);
                return Ok(n);
            }
        }
        let n = self.num_edicts.max(first);
        if n >= MAX_EDICTS {
            bail!("PRVM_ED_Alloc: no free edicts");
        }
        self.num_edicts = n + 1;
        self.grow(vm, n + 1);
        self.clear(vm, n);
        Ok(n)
    }

    /// Room for `count` entities (`PRVM_MEM_IncreaseEdicts`).
    pub fn grow(&mut self, vm: &mut Vm, count: u32) {
        if count > vm.max_edicts {
            let max = count.div_ceil(EDICTS_STEP) * EDICTS_STEP;
            vm.fields.resize((max * vm.entity_fields) as usize, 0);
            vm.max_edicts = max;
        }
        if self.edicts.len() < count as usize {
            self.edicts.resize(count as usize, Edict { free: true, ..Edict::default() });
        }
        if self.links.len() < count as usize {
            self.links.resize(count as usize, Link::NONE);
        }
    }

    /// `PRVM_ED_ClearEdict`: zeroed, in use, with a player's own values
    /// for the players' entities (`SVVM_init_edict`).
    pub fn clear(&mut self, vm: &mut Vm, n: u32) {
        vm.clear_entity(n);
        self.edicts[n as usize] = Edict::default();
        self.links[n as usize] = Link::NONE;
        if (1..=self.max_clients).contains(&n) {
            let f = self.fields;
            let c = &self.clients[n as usize - 1];
            let (colors, name, model, skin) = (c.colors, c.name.clone(), c.player_model.clone(), c.player_skin.clone());
            // `netaddress`: the address without its port, as
            // `LHNETADDRESS_ToString(..., false)` writes it (Rexuiz's
            // country lookup sends it as it is).
            let address = c.connection.as_ref().map_or_else(|| "null/botclient".to_string(), |c| c.address.ip().to_string());
            vm.set_field_float(n, f.colormap, n as f32);
            vm.set_field_float(n, f.team, ((colors & 15) + 1) as f32);
            // The client's own values, so they are not taken for changes.
            for (field, text) in [(f.netname, name), (f.playermodel, model), (f.playerskin, skin), (f.netaddress, address)] {
                let s = self.engine_string(vm, text.as_bytes());
                vm.set_field_int(n, field, s);
            }
            vm.set_field_float(n, f.clientcolors, colors as f32);
        }
    }

    /// `PRVM_ED_Free` with `SVVM_free_edict`. The world and the players'
    /// entities are never freed.
    pub fn free(&mut self, vm: &mut Vm, n: u32) {
        if n <= self.max_clients || self.is_free(n) {
            return;
        }
        let f = self.fields;
        self.unlink(n);
        for ofs in [f.model, f.takedamage, f.modelindex, f.colormap, f.skin, f.frame, f.solid] {
            vm.set_field_int(n, ofs, 0);
        }
        vm.set_field_vector(n, f.origin, [0.0; 3]);
        vm.set_field_vector(n, f.angles, [0.0; 3]);
        vm.set_field_float(n, f.nextthink, -1.0);
        let e = &mut self.edicts[n as usize];
        e.free = true;
        e.free_time = self.time;
        // A CSQC entity that comes back is sent whole.
        if let Some(v) = self.sending.csqc_version.get_mut(n as usize) {
            *v = 0;
        }
        for c in &mut self.clients {
            c.frames.entity_freed(n);
        }
    }

    pub fn unlink(&mut self, n: u32) {
        if let Some(e) = self.edicts.get_mut(n as usize) {
            e.linked = false;
        }
        if let Some(l) = self.links.get_mut(n as usize) {
            *l = Link::NONE;
        }
    }

    /// The entities linked (and in use) whose box meets `lo..hi`, by
    /// number, world left out: `World_EntitiesInBox` without its grid.
    /// A box with a NaN bound meets every box, as the traces' test
    /// always found (`SV_EntitiesInBox` and `findradius` left it out).
    pub fn linked_in(&self, lo: Vec3, hi: Vec3) -> impl Iterator<Item = u32> + '_ {
        let count = (self.num_edicts as usize).min(self.links.len());
        self.links[..count].iter().enumerate().skip(1).filter_map(move |(n, l)| {
            let apart = (l.max[0] < lo[0]) | (l.min[0] > hi[0]) | (l.max[1] < lo[1]) | (l.min[1] > hi[1]) | (l.max[2] < lo[2]) | (l.min[2] > hi[2]);
            let e = &self.edicts[n];
            (!apart && !e.free && e.linked).then_some(n as u32)
        })
    }

    /// `SV_LinkEdict`: the absolute box (`absmin`, `absmax`), widened by
    /// 15 sideways for items and by 1 for the rest, then linked so traces
    /// see it.
    pub fn link(&mut self, vm: &mut Vm, n: u32) {
        if n == 0 || self.is_free(n) {
            return;
        }
        let f = self.fields;
        let origin = vm.field_vector(n, f.origin);
        let model = self.models.get(vm.field_float(n, f.modelindex).max(0.0) as usize).cloned();
        let (mut mins, mut maxs) = (vm.field_vector(n, f.mins), vm.field_vector(n, f.maxs));
        if vm.field_float(n, f.solid) == solid::BSP
            && let Some(m) = model.filter(|m| m.brush.is_some())
        {
            let angles = vm.field_vector(n, f.angles);
            let avel = vm.field_vector(n, f.avelocity);
            let scale = match vm.field_float(n, f.scale) {
                0.0 => 1.0,
                s => s,
            };
            let (a, b) = if angles[0] != 0.0 || angles[2] != 0.0 || avel[0] != 0.0 || avel[2] != 0.0 {
                m.rotated
            } else if angles[1] != 0.0 || avel[1] != 0.0 {
                m.yaw
            } else {
                m.normal
            };
            (mins, maxs) = (math::scale(a, scale), math::scale(b, scale));
        }
        let pad = if (vm.field_float(n, f.flags) as i32) & FL_ITEM != 0 { [15.0, 15.0, 1.0] } else { [1.0; 3] };
        let absmin = math::sub(math::add(origin, mins), pad);
        let absmax = math::add(math::add(origin, maxs), pad);
        vm.set_field_vector(n, f.absmin, absmin);
        vm.set_field_vector(n, f.absmax, absmax);
        let e = &mut self.edicts[n as usize];
        e.absmin = absmin;
        e.absmax = absmax;
        e.linked = true;
        self.links[n as usize] = Link { min: absmin, max: absmax };
    }

    /// A model's bounds, loaded once (`Mod_ForName`); `None` when the
    /// file is missing or not a model.
    fn load_model(&mut self, name: &str) -> Option<Model> {
        if let Some(m) = self.model_cache.get(name) {
            return m.clone();
        }
        let model = self.read_model(name);
        self.model_cache.insert(name.into(), model.clone());
        model
    }

    fn read_model(&self, name: &str) -> Option<Model> {
        if let Some(i) = name.strip_prefix('*').and_then(|i| i.parse::<usize>().ok()) {
            let m = self.world.as_ref()?.bsp.models.get(i)?;
            return Some(Model::with_bounds(name, Some(i), m.mins, m.maxs));
        }
        let data = self.files.read(name)?;
        let bounds = |points: &mut dyn Iterator<Item = [f32; 3]>| {
            let mut b: Option<(Vec3, Vec3)> = None;
            for p in points {
                let (lo, hi) = b.get_or_insert((p, p));
                for i in 0..3 {
                    lo[i] = lo[i].min(p[i]);
                    hi[i] = hi[i].max(p[i]);
                }
            }
            b.unwrap_or(([0.0; 3], [0.0; 3]))
        };
        let lower = name.to_ascii_lowercase();
        let (mins, maxs) = if lower.ends_with(".bsp") {
            let bsp = Bsp::parse(&data).ok()?;
            let m = bsp.models.first()?;
            (m.mins, m.maxs)
        } else if rexuiz_assets::mdl::is_mdl(&data) {
            let m = rexuiz_assets::mdl::Mdl::parse(&data).ok()?;
            bounds(&mut m.poses.iter().flatten().map(|(p, _)| *p))
        } else if rexuiz_assets::iqm::is_iqm(&data) {
            let m = rexuiz_assets::iqm::parse(&data).ok()?;
            bounds(&mut m.surfaces.iter().flat_map(|s| s.positions.iter().flatten().copied()))
        } else if data.starts_with(b"IDP3") || rexuiz_assets::obj::is_obj_name(&lower) {
            let m = if data.starts_with(b"IDP3") { rexuiz_assets::md3::Md3::parse(&data).ok()? } else { rexuiz_assets::obj::parse(&data, name).ok()? };
            bounds(&mut m.surfaces.iter().flat_map(|s| s.positions.iter().flatten().copied()))
        } else if data.starts_with(b"DARKPLACESMODEL") || data.starts_with(b"ZYMOTICMODEL") {
            let m = rexuiz_assets::skeletal::SkeletalModel::parse(&data).ok()?;
            bounds(&mut (0..m.pose_count).flat_map(|p| m.pose_vertices(p, p, 0.0)))
        } else if rexuiz_assets::gltf::is_gltf(&data) {
            // Beyond the engine: every pose of a glTF, its other files read.
            let m = rexuiz_assets::gltf::parse(&data, name, &|n| self.files.read(n), false).ok()?.skeleton;
            bounds(&mut (0..m.pose_count).flat_map(|p| m.pose_vertices(p, p, 0.0)))
        } else if lower.ends_with(".spr") || lower.ends_with(".spr32") {
            // `Mod_Sprite_SharedSetup`: a sphere around the largest frame.
            let s = rexuiz_assets::sprite::parse(&data, &[[0; 3]; 256])?;
            let r = s
                .scenes
                .iter()
                .flat_map(|sc| &sc.frames)
                .map(|f| {
                    let (x, y) = (f.origin[0] as f32, f.origin[1] as f32);
                    let (w, h) = (f.image.width as f32, f.image.height as f32);
                    [x * x + y * y, (x + w).powi(2) + y * y, x * x + (y - h).powi(2), (x + w).powi(2) + (y - h).powi(2)].into_iter().fold(0.0f32, f32::max).sqrt()
                })
                .fold(0.0f32, f32::max);
            ([-r; 3], [r; 3])
        } else {
            return None;
        };
        let alias = !lower.ends_with(".bsp") && !lower.ends_with(".spr") && !lower.ends_with(".spr32");
        let framegroups = self.files.read(&format!("{name}.framegroups")).map(|b| String::from_utf8_lossy(&b).into_owned());
        let tags = rexuiz_assets::tags::TagModel::parse_files(&data, framegroups.as_deref(), name, &|n| self.files.read(n)).map(std::sync::Arc::new);
        Some(Model { alias, tags, ..Model::with_bounds(name, None, mins, maxs) })
    }

    /// Loads again the precached models whose file was missing: a DLC
    /// pack mounted since may hold them. Rexuiz precaches the player
    /// models while their pack (`zzz-rexdlc_player-*.pk3`) still
    /// downloads; without this, they stay empty, without bones, so
    /// `gettagindex(body, "bip01 r hand")` finds nothing and the game
    /// hides the weapons in players' hands. (DarkPlaces' `Mod_ForName`
    /// tries a model not loaded again from the disk, the effect sought
    /// here.) A placeholder is a non-brush model with zero bounds and no
    /// tags; reading one again that really is empty changes nothing.
    pub fn reload_missing_models(&mut self) {
        let zero = ([0.0; 3], [0.0; 3]);
        for i in 0..self.models.len() {
            let m = &self.models[i];
            if m.name.is_empty() || m.brush.is_some() || m.tags.is_some() || m.normal != zero {
                continue;
            }
            let name = m.name.clone();
            if let Some(model) = self.load_model(&name) {
                self.models[i] = Model { name, ..model };
            }
        }
    }

    /// A saved game's model precaches (`sv.model_precache`), `(index,
    /// name)`, in place of the map's: a model already loaded is kept,
    /// another is loaded.
    pub fn set_model_precaches(&mut self, list: &[(usize, String)]) {
        let len = list.iter().map(|(i, _)| i + 1).max().unwrap_or(1).max(1);
        let mut models: Vec<Model> = vec![Model::with_bounds("", None, [0.0; 3], [0.0; 3]); len];
        for (i, name) in list {
            let model = match self.models.iter().find(|m| &m.name == name) {
                Some(m) => m.clone(),
                None => self.load_model(name).map(|m| Model { name: name.clone(), ..m }).unwrap_or_else(|| Model::with_bounds(name, None, [0.0; 3], [0.0; 3])),
            };
            models[*i] = model;
        }
        self.models = models;
    }

    /// `SV_ModelIndex`: the precache index of `name`, added if new; 0 for
    /// "". `warn` (mode 1, `setmodel`) prints that it was not precached
    /// when the map already runs.
    pub fn model_index(&mut self, name: &str, warn: bool) -> Result<usize> {
        if name.is_empty() {
            return Ok(0);
        }
        if let Some(i) = self.models.iter().position(|m| m.name == name) {
            return Ok(i);
        }
        if self.models.len() >= MAX_MODELS {
            bail!("SV_ModelIndex({name}): too many models");
        }
        if warn && !self.loading {
            self.print(format!("SV_ModelIndex(\"{name}\"): not precached (fix your code), precaching anyway"));
        }
        let model = self.load_model(name).unwrap_or_else(|| Model::with_bounds(name, None, [0.0; 3], [0.0; 3]));
        let model = Model { name: name.into(), ..model };
        self.models.push(model);
        let i = self.models.len() - 1;
        // Clients already in learn of it.
        if !self.loading {
            crate::net::put(&mut self.reliable_datagram, |w| {
                w.byte(rexuiz_assets::protocol::svc::PRECACHE);
                w.short(i as i32);
                w.string(name);
            });
        }
        Ok(i)
    }

    /// `SV_SoundIndex`, as [`Engine::model_index`].
    pub fn sound_index(&mut self, name: &str, warn: bool) -> Result<usize> {
        if name.is_empty() {
            return Ok(0);
        }
        if let Some(i) = self.sounds.iter().position(|s| s == name) {
            return Ok(i);
        }
        if self.sounds.len() >= MAX_SOUNDS {
            bail!("SV_SoundIndex({name}): too many sounds");
        }
        if warn && !self.loading {
            self.print(format!("SV_SoundIndex(\"{name}\"): not precached (fix your code), precaching anyway"));
        }
        self.sounds.push(name.into());
        let i = self.sounds.len() - 1;
        // Clients already in learn of it; 32768 marks a sound.
        if !self.loading {
            crate::net::put(&mut self.reliable_datagram, |w| {
                w.byte(rexuiz_assets::protocol::svc::PRECACHE);
                w.short(i as i32 + 32768);
                w.string(name);
            });
        }
        Ok(i)
    }

    /// Set an entity's model as `setmodel` does: its name, index and
    /// size (`sv_gameplayfix_setmodelrealbox`: the model's own bounds).
    pub fn set_model(&mut self, vm: &mut Vm, n: u32, name: &[u8]) -> Result<()> {
        let name = String::from_utf8_lossy(name).into_owned();
        let i = self.model_index(&name, true)?;
        let f = self.fields;
        let s = self.engine_string(vm, name.as_bytes());
        vm.set_field_int(n, f.model, s);
        vm.set_field_float(n, f.modelindex, i as f32);
        let (mins, maxs) = if i == 0 { ([0.0; 3], [0.0; 3]) } else { self.models[i].normal };
        self.set_size(vm, n, mins, maxs)
    }

    /// `SetMinMaxSize`, then a link.
    pub fn set_size(&mut self, vm: &mut Vm, n: u32, mins: Vec3, maxs: Vec3) -> Result<()> {
        if (0..3).any(|i| mins[i] > maxs[i]) {
            bail!("SetMinMaxSize: backwards mins/maxs");
        }
        let f = self.fields;
        vm.set_field_vector(n, f.mins, mins);
        vm.set_field_vector(n, f.maxs, maxs);
        vm.set_field_vector(n, f.size, math::sub(maxs, mins));
        self.link(vm, n);
        Ok(())
    }

    /// `VM_SV_newcheckclient`: the next player after `check` that is in
    /// use, alive and not `FL_NOTARGET` (`check` itself if none), with the
    /// clusters its eye sees kept in [`Engine::check_pvs`].
    pub fn new_check_client(&mut self, vm: &Vm, check: u32) -> u32 {
        const FL_NOTARGET: i32 = 128;
        let f = self.fields;
        let max = self.max_clients;
        let check = check.clamp(1, max);
        let mut i = if check == max { 1 } else { check + 1 };
        loop {
            if i == max + 1 {
                i = 1;
            }
            let ignored = self.is_free(i) || vm.field_float(i, f.health) <= 0.0 || vm.field_float(i, f.flags) as i32 & FL_NOTARGET != 0;
            if i == check || !ignored {
                break;
            }
            i += 1;
        }
        let (o, ofs) = (vm.field_vector(i, f.origin), vm.field_vector(i, f.view_ofs));
        let eye = std::array::from_fn(|k| o[k] + ofs[k]);
        let mut pvs = std::mem::take(&mut self.check_pvs);
        if !self.world.as_ref().is_some_and(|w| w.bsp.fat_pvs(eye, 0.0, &mut pvs, false)) {
            pvs.clear();
        }
        self.check_pvs = pvs;
        i
    }

    /// A pseudo-random number in [0, 1) (`lhrandom`).
    pub fn random(&mut self) -> f32 {
        // xorshift64*: the engine's `rand()` sequence is not reproduced.
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        let x = self.rng.wrapping_mul(0x2545_f491_4f6c_dd1d);
        (x >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// A running server.
pub struct Server {
    pub vm: Vm,
    pub engine: Engine,
    /// The connection handshakes in progress.
    pub handshakes: crate::net::Handshakes,
    /// The program has not run a map yet: the next map needs no reload.
    pub fresh_vm: bool,
    /// `SV_Shutdown` ran for the current map.
    pub shut_down: bool,
}

/// A console command that changes the map.
#[derive(Debug, Clone, PartialEq)]
pub enum MapCommand {
    /// `map NAME`: a new game; everyone is dropped.
    Map(String),
    /// `changelevel NAME`: the next map, with everyone.
    ChangeLevel(String),
    /// `restart`: the same map again.
    Restart,
    /// `save NAME` and `load NAME`: a saved game ([`crate::savegame`]).
    Save(String),
    Load(String),
}

impl Server {
    /// Load `progs.dat` from `files`, read the game's configs
    /// (`quake.rc` and what it runs) and run them, ready for a map.
    pub fn new(files: Vfs, max_clients: u32) -> Result<Self> {
        let data = files.read("progs.dat").context("no progs.dat in the game data")?;
        let progs = Progs::parse(&data).context("cannot read progs.dat")?;
        let mut vm = Vm::new(progs, offsets::ENGINE_FIELDS, offsets::ENGINE_GLOBALS, EDICTS_START);
        let left = crate::builtins::replace_functions(&mut vm);
        let fields = Fields::find(&vm.progs);
        let globals = Globals::find(&vm.progs);
        let mut cvars = Cvars::engine();
        cvars.set("maxplayers", &max_clients.to_string());
        // `Host_Maxplayers_f`: more than one player is a deathmatch.
        cvars.set("deathmatch", if max_clients > 1 { "1" } else { "0" });
        let mut engine = Engine {
            console: Console::new(cvars),
            files,
            time: 0.0,
            frame_time: 0.0,
            start_time: 0.0,
            max_clients: max_clients.max(1),
            edicts: Vec::new(),
            links: Vec::new(),
            num_edicts: 0,
            fields,
            globals,
            models: Vec::new(),
            sounds: Vec::new(),
            world: None,
            loading: false,
            reuse_always: false,
            prints: Vec::new(),
            rng: 0x9e37_79b9_7f4a_7c15,
            tokens: Vec::new(),
            model_cache: HashMap::new(),
            engine_strings: HashMap::new(),
            clients: vec![Client::default(); max_clients.max(1) as usize],
            buffers: Vec::new(),
            open_files: (0..256).map(|_| None).collect(),
            searches: vec![None; 128],
            light_styles: vec![Vec::new(); 256],
            particle_effects: Vec::new(),
            stats: Vec::new(),
            started: std::time::Instant::now(),
            touch_depth: 0,
            realtime: 0.0,
            paused: false,
            datagram: Vec::new(),
            #[cfg(test)]
            broadcasts: Vec::new(),
            reliable_datagram: Vec::new(),
            signon: Vec::new(),
            entity_message: Vec::new(),
            sending: Default::default(),
            csqc: None,
            outbox: Vec::new(),
            extresponses: Default::default(),
            server_flags: 0.0,
            loadgame: false,
            web: Default::default(),
            program: 0,
            surface_cache: None,
            last_check: 0,
            last_check_time: 0.0,
            check_pvs: Vec::new(),
        };
        for line in left {
            engine.print(line);
        }
        engine.console.add_text("exec quake.rc");
        let mut server = Self { vm, engine, handshakes: Default::default(), fresh_vm: true, shut_down: false };
        server.run_console();
        Ok(server)
    }

    /// Run the console buffer; commands it does not know are printed as
    /// unknown for now. `curl --pak` mounts the pack it asks for from a
    /// `dlcache` ([`curl_cached_pack`]), or downloads it into the user
    /// game folder's when it is given as an `http(s)` address
    /// ([`Engine::web_frame`] mounts it once there).
    /// `sv_cmd` gives its words to the program's `GameCommand`, in order:
    /// the buffer pauses for it and goes on after.
    pub fn run_console(&mut self) {
        loop {
            let Self { engine, .. } = self;
            let files = &engine.files;
            let read = |name: &str| files.read(name).map(|b| String::from_utf8_lossy(&b).into_owned());
            let mut unknown = Vec::new();
            let mut packs = Vec::new();
            let mut game_command = None;
            let mut map_command = None;
            let mut configs = Vec::new();
            let mut profiles = Vec::new();
            let mut edict_gets = Vec::new();
            let mut list_rules = false;
            engine.console.execute(&read, &mut |console, words| {
                let stopped = game_command.is_some() || map_command.is_some();
                let map_word = words.get(1).cloned();
                let command = match (words[0].as_str(), map_word) {
                    ("map", Some(m)) if words.len() == 2 => Some(MapCommand::Map(m)),
                    ("changelevel", Some(m)) if words.len() == 2 => Some(MapCommand::ChangeLevel(m)),
                    ("restart", None) => Some(MapCommand::Restart),
                    ("save", Some(m)) if words.len() == 2 => Some(MapCommand::Save(m)),
                    ("load", Some(m)) if words.len() == 2 => Some(MapCommand::Load(m)),
                    ("save", _) => {
                        console.print("save <savename> : save a game".into());
                        return;
                    }
                    ("load", _) => {
                        console.print("load <savename> : load a game".into());
                        return;
                    }
                    ("map", _) => {
                        console.print("map <levelname> : start a new game (kicks off all players)".into());
                        return;
                    }
                    ("changelevel", _) => {
                        console.print("changelevel <levelname> : continue game on a new level".into());
                        return;
                    }
                    ("restart", _) => {
                        console.print("restart : restart current level".into());
                        return;
                    }
                    _ => None,
                };
                if let Some(c) = command {
                    if !stopped {
                        map_command = Some(c);
                        // The rest of the buffer runs on the new map.
                        console.insert_text("wait");
                    }
                    return;
                }
                if words[0] == "rust_rules" {
                    list_rules = true;
                } else if words[0] == "prvm_profile" {
                    profiles.push(words.get(1).and_then(|n| n.parse::<usize>().ok()).unwrap_or(30));
                } else if words[0] == "prvm_edictget" {
                    if words.len() == 4 && words[1] == "server" {
                        edict_gets.push((words[2].clone(), words[3].clone()));
                    } else {
                        console.print("prvm_edictget <program name> <edict number> <field>".into());
                    }
                } else if words[0] == "saveconfig" {
                    configs.push(words.get(1).cloned().unwrap_or_else(|| "config.cfg".into()));
                } else if words[0] == "curl" {
                    let url = words.iter().skip(1).rfind(|w| !w.starts_with("--")).cloned();
                    packs.extend(curl_cached_pack(words).map(|name| (name, url)));
                } else if words[0] == "sv_cmd" && game_command.is_none() {
                    // `Cmd_Args`, quoting the words with spaces.
                    let args: Vec<String> = words[1..].iter().map(|w| if w.contains(char::is_whitespace) || w.is_empty() { format!("\"{w}\"") } else { w.clone() }).collect();
                    game_command = Some(args.join(" "));
                    // Stop the buffer here; it goes on once the program ran.
                    console.insert_text("wait");
                } else if !CLIENT_COMMANDS.contains(&words[0].as_str()) {
                    unknown.push(words.join(" "));
                }
            });
            for file in configs {
                engine.save_config(&file);
            }
            // `prvm_edictget server N FIELD`: the field's value, printed
            // as DarkPlaces does (for live debugging).
            for (number, field) in edict_gets {
                let text = match (number.parse::<u32>(), self.vm.progs.field(&field).map(|d| (d.kind, d.ofs))) {
                    (Ok(n), Some((kind, ofs))) if !engine.is_free(n) || n == 0 => {
                        use crate::progs::Type;
                        let vm = &self.vm;
                        match kind {
                            Type::Vector => {
                                let v = vm.field_vector(n, ofs);
                                format!("{} {} {}", v[0], v[1], v[2])
                            }
                            Type::String => String::from_utf8_lossy(vm.string(vm.field_int(n, ofs))).into_owned(),
                            Type::Entity | Type::Function | Type::Field | Type::Pointer => vm.field_int(n, ofs).to_string(),
                            _ => vm.field_float(n, ofs).to_string(),
                        }
                    }
                    (Ok(_), Some(_)) => "free entity".into(),
                    _ => format!("couldn't find field {field} or entity {number}"),
                };
                engine.print(format!("{text}\n"));
            }
            // `rust_rules`: the game's rules done in Rust, with their counts.
            if list_rules {
                engine.print(crate::rules::listing(&self.vm));
            }
            for count in profiles {
                // `prvm_profile [N]`: the first turns the program's time
                // profile on; the next print its `N` (30) costliest
                // functions by their own time, and built-ins.
                let Some(p) = self.vm.profile.as_ref() else {
                    self.vm.profile = Some(Default::default());
                    engine.print("Profiling started: run prvm_profile again for the times.\n".to_string());
                    continue;
                };
                let (functions, builtins) = p.report(&self.vm.progs, count);
                let mut text = String::from("  calls      own ms    total ms  function\n");
                for (name, calls, own, total) in functions {
                    text.push_str(&format!("{calls:7} {own:11.1} {total:11.1}  {name}\n"));
                }
                for (n, calls, ms) in builtins {
                    text.push_str(&format!("{calls:7} {ms:11.1} {:>11}  built-in #{n}\n", ""));
                }
                engine.print(text);
            }
            if !packs.is_empty() {
                let dirs = engine.files.game_dirs();
                for (pack, url) in packs {
                    if engine.files.mount_cached_pk3(&dirs, &pack).is_some() {
                        continue;
                    }
                    // Not there yet: from the web, into the user game
                    // folder's `dlcache`, as the engine's `Curl_Begin`.
                    if let (Some(url), Some(dir)) = (url, dirs.last())
                        && engine.web.pak(&url, &pack, &dir.join("dlcache"))
                    {
                        engine.print(format!("Downloading {url} -> dlcache/{pack}\n"));
                    }
                }
                engine.model_cache.clear();
                engine.reload_missing_models();
            }
            // The console's own messages: cvar values (`NAME` alone),
            // `echo`, `alias`, failed `exec`s and usages.
            for line in std::mem::take(&mut engine.console.output) {
                engine.print(line);
            }
            for u in unknown {
                engine.print(format!("Unknown command \"{u}\""));
            }
            if let Some(c) = map_command {
                if let Err(e) = self.map_command(&c) {
                    self.engine.print(format!("{e:#}\n"));
                }
                continue;
            }
            let Some(args) = game_command else { break };
            if let Err(e) = self.game_command(&args) {
                self.engine.print(format!("sv_cmd: {e:#}\n"));
            }
        }
    }

    /// `Host_Map_f`, `Host_Changelevel_f` and `Host_Restart_f`. A map
    /// that is not there is refused before anything changes; `map` drops
    /// everyone first (`Host_ShutdownServer`), `changelevel` keeps them
    /// and saves their spawn parameters (`SV_SaveSpawnparms`).
    pub fn map_command(&mut self, command: &MapCommand) -> Result<()> {
        let active = self.engine.world.is_some();
        // A save or load that fails says why and changes nothing else.
        let report = |server: &mut Self, result: Result<()>| {
            if let Err(e) = result {
                server.engine.print(format!("{e:#}\n"));
            }
            Ok(())
        };
        match command {
            MapCommand::Save(name) => {
                let result = self.save_game(name);
                return report(self, result);
            }
            MapCommand::Load(name) => {
                let result = self.load_game(name);
                return report(self, result);
            }
            _ => {}
        }
        let name = match command {
            MapCommand::Restart if !active => {
                self.engine.print("Only the server may restart\n".to_string());
                return Ok(());
            }
            MapCommand::Restart => self.engine.world.as_ref().map(|w| w.name.clone()).unwrap_or_default(),
            MapCommand::Map(m) | MapCommand::ChangeLevel(m) => m.clone(),
            MapCommand::Save(_) | MapCommand::Load(_) => unreachable!("handled above"),
        };
        if !matches!(command, MapCommand::Restart) && !self.engine.files.exists(&format!("maps/{name}.bsp")) {
            self.engine.print(format!("map: no map file named maps/{name}.bsp\n"));
            return Ok(());
        }
        match command {
            MapCommand::ChangeLevel(_) if active => {
                self.engine.print("changelevel called\n".to_string());
                self.save_spawn_parms()?;
            }
            MapCommand::Map(_) | MapCommand::ChangeLevel(_) => {
                if active {
                    self.shutdown()?;
                    for slot in 0..self.engine.clients.len() {
                        if self.engine.clients[slot].active {
                            self.engine.drop_client(&mut self.vm, slot, false)?;
                        }
                    }
                    self.engine.world = None;
                }
                self.engine.server_flags = 0.0;
            }
            MapCommand::Restart | MapCommand::Save(_) | MapCommand::Load(_) => {}
        }
        self.engine.loadgame = false;
        self.spawn(&name)?;
        Ok(())
    }

    /// `SV_SaveSpawnparms`: `serverflags`, and each client's
    /// `SetChangeParms`, kept for the next map.
    fn save_spawn_parms(&mut self) -> Result<()> {
        let g = self.engine.globals;
        if g.serverflags != u32::MAX {
            self.engine.server_flags = self.vm.float(g.serverflags as usize);
        }
        let function = self.vm.progs.function("SetChangeParms").context("QC function SetChangeParms is missing")?;
        for slot in 0..self.engine.clients.len() {
            if !self.engine.clients[slot].active {
                continue;
            }
            self.vm.set_int(g.self_ as usize, slot as i32 + 1);
            self.call(function, None)?;
            if g.parm1 != u32::MAX {
                for i in 0..crate::net::NUM_SPAWN_PARMS {
                    self.engine.clients[slot].spawn_parms[i] = self.vm.float(g.parm1 as usize + i);
                }
            }
        }
        Ok(())
    }

    /// The program's `SV_Shutdown`, once, before its map ends.
    fn shutdown(&mut self) -> Result<()> {
        if let Some(f) = self.vm.progs.function("SV_Shutdown")
            && !self.shut_down
            && self.engine.world.is_some()
        {
            // `PRVM_serverfunction(SV_Shutdown) = 0`: not called again.
            self.shut_down = true;
            self.call(f, None)?;
        }
        Ok(())
    }

    /// `SV_VM_Setup` on a later map: `progs.dat` loaded afresh (globals,
    /// strings and fields back to their start) and the program's engine
    /// state let go: strings, buffers, files, searches, `addstat`s.
    fn reload_program(&mut self) -> Result<()> {
        let data = self.engine.files.read("progs.dat").context("no progs.dat in the game data")?;
        let progs = Progs::parse(&data).context("cannot read progs.dat")?;
        self.vm = Vm::new(progs, offsets::ENGINE_FIELDS, offsets::ENGINE_GLOBALS, EDICTS_START);
        for line in crate::builtins::replace_functions(&mut self.vm) {
            self.engine.print(line);
        }
        let e = &mut self.engine;
        e.program += 1;
        e.engine_strings.clear();
        e.buffers.clear();
        e.open_files = (0..256).map(|_| None).collect();
        e.searches = vec![None; 128];
        e.tokens.clear();
        e.stats.clear();
        e.touch_depth = 0;
        Ok(())
    }

    /// `Curl_Run`'s ends: mount the packs downloaded (`FS_AddPack`), and
    /// give each `uri_get` answer to `URI_Get_Callback(id, status,
    /// data)` when the program that asked is still the one loaded and has
    /// it. Run each frame, before the console.
    pub fn web_frame(&mut self) -> Result<()> {
        for done in self.engine.web.finished() {
            match done {
                crate::web::Done::Pak { name, result: Ok(_) } => {
                    let dirs = self.engine.files.game_dirs();
                    if self.engine.files.mount_cached_pk3(&dirs, &name).is_some() {
                        self.engine.model_cache.clear();
                        self.engine.reload_missing_models();
                        self.engine.print(format!("dlcache/{name} downloaded successfully\n"));
                    }
                }
                crate::web::Done::Pak { name, result: Err(e) } => {
                    self.engine.print(format!("dlcache/{name} download failed: {e}\n"));
                }
                crate::web::Done::Uri { id, status, data, program } => {
                    let Some(f) = self.vm.progs.function("URI_Get_Callback").filter(|_| program == self.engine.program) else { continue };
                    let mark = self.vm.temp_strings_len();
                    let data = self.vm.temp_string(&data);
                    self.vm.set_float(crate::progs::OFS_PARM0, id);
                    self.vm.set_float(crate::progs::OFS_PARM0 + 3, status as f32);
                    self.vm.set_int(crate::progs::OFS_PARM0 + 6, data);
                    self.vm.set_float(self.engine.globals.time as usize, self.engine.time as f32);
                    let result = self.vm.execute(f, &mut self.engine);
                    self.vm.truncate_temp_strings(mark);
                    result?;
                }
            }
        }
        Ok(())
    }

    /// `SV_GameCommand_f`: `GameCommand(args)`, if the program has it.
    pub fn game_command(&mut self, args: &str) -> Result<()> {
        let Some(f) = self.vm.progs.function("GameCommand") else {
            self.engine.print("No game command function in the program\n".to_string());
            return Ok(());
        };
        let mark = self.vm.temp_strings_len();
        let s = self.vm.temp_string(args.as_bytes());
        self.vm.set_int(crate::progs::OFS_PARM0, s);
        self.vm.set_float(self.engine.globals.time as usize, self.engine.time as f32);
        let result = self.vm.execute(f, &mut self.engine);
        self.vm.truncate_temp_strings(mark);
        result
    }

    /// Run function `name` with `self` set to entity `self_` (if any).
    pub fn call(&mut self, function: usize, self_: Option<u32>) -> Result<()> {
        let g = self.engine.globals;
        self.vm.set_float(g.time as usize, self.engine.time as f32);
        if let Some(e) = self_ {
            self.vm.set_int(g.self_ as usize, e as i32);
        }
        self.vm.execute(function, &mut self.engine)
    }

    /// `SV_SpawnServer`: load map `name` (`maps/NAME.bsp`), set the world
    /// entity up and spawn the map's entities. Returns how many were
    /// spawned and how many were dropped.
    pub fn spawn(&mut self, name: &str) -> Result<(usize, usize)> {
        let path = format!("maps/{name}.bsp");
        if !self.engine.files.exists(&path) {
            bail!("SpawnServer: no map file named {path}");
        }
        self.shutdown()?;
        if !self.fresh_vm {
            self.reload_program()?;
        }
        self.fresh_vm = false;
        self.shut_down = false;
        let data = self.engine.files.read(&path).with_context(|| format!("no {path}"))?;
        let bsp = Bsp::parse(&data).with_context(|| format!("cannot read {path}"))?;
        let world_geometry = rexuiz_assets::bsp::World::build(&bsp);
        let collision = Collision::new(&bsp, &world_geometry);
        let submodels = (0..bsp.models.len()).map(|i| if i == 0 { Collision::default() } else { Collision::model(&bsp, i) }).collect();
        let entities = bsp.entities.clone();
        let world_bounds = bsp.models.first().map_or(([0.0; 3], [0.0; 3]), |m| (m.mins, m.maxs));
        let e = &mut self.engine;
        let rust_client_only = rexuiz_assets::entities::parse(&entities)
            .first()
            .and_then(|w| w.get("rust_client_only"))
            .is_some_and(|v| v.trim().parse::<f32>().is_ok_and(|v| v != 0.0));
        e.world = Some(World { name: name.into(), bsp, collision, submodels, rust_client_only });
        // `*N` names a submodel of the world loaded now, as the engine's
        // `Mod_ForName`: the previous map's bounds must not stay cached
        // under the same names, or every brush entity (trigger, door,
        // platform) of the new map gets the old map's box.
        e.model_cache.retain(|name, _| !name.starts_with('*'));
        e.time = 1.0;
        e.start_time = 1.0;
        e.loading = true;
        e.console.cvars.set("sv_worldname", &path);
        e.console.cvars.set("sv_worldnamenoextension", &format!("maps/{name}"));
        e.console.cvars.set("sv_worldbasename", name);
        e.console.cvars.set("sv_mapformat_is_quake3", "1");
        // The precaches: "", the world, then each submodel.
        e.models = vec![Model::with_bounds("", None, [0.0; 3], [0.0; 3]), Model::with_bounds(&path, Some(0), world_bounds.0, world_bounds.1)];
        let submodel_count = e.world.as_ref().map_or(0, |w| w.bsp.models.len());
        for i in 1..submodel_count {
            e.model_index(&format!("*{i}"), false)?;
        }
        e.sounds = vec![String::new()];
        // What `memset(&sv)` forgets.
        e.light_styles = vec![Vec::new(); 256];
        e.particle_effects = Vec::new();
        e.sending = Default::default();
        e.paused = false;
        (e.last_check, e.last_check_time) = (0, 0.0);
        e.datagram.clear();
        e.reliable_datagram.clear();
        e.signon.clear();
        // `SV_Prepare_CSQC`: the client game offered with this map.
        let csqc_name = e.console.cvars.string("csqc_progname").to_string();
        e.csqc = e.files.read(&csqc_name).filter(|d| !d.is_empty()).map(|data| crate::net::CsqcProgs { crc: rexuiz_assets::text::crc16(&data, false), name: csqc_name, data });

        // The world entity and the players' entities.
        e.edicts.clear();
        e.links.clear();
        e.num_edicts = e.max_clients + 1;
        let vm = &mut self.vm;
        vm.fields.fill(0);
        e.grow(vm, e.num_edicts);
        for n in 0..e.num_edicts {
            e.edicts[n as usize] = Edict::default();
        }
        let f = e.fields;
        let world_name = e.engine_string(vm, path.as_bytes());
        vm.set_field_int(0, f.model, world_name);
        vm.set_field_float(0, f.modelindex, 1.0);
        vm.set_field_float(0, f.solid, solid::BSP);
        vm.set_field_float(0, f.movetype, movetype::PUSH);
        vm.set_field_vector(0, f.mins, world_bounds.0);
        vm.set_field_vector(0, f.maxs, world_bounds.1);
        vm.set_field_vector(0, f.absmin, world_bounds.0);
        vm.set_field_vector(0, f.absmax, world_bounds.1);
        let g = e.globals;
        let cvars = &e.console.cvars;
        if cvars.number("coop") != 0.0 {
            vm.set_float(g.coop as usize, cvars.number("coop"));
        } else {
            vm.set_float(g.deathmatch as usize, cvars.number("deathmatch"));
        }
        let map_name = e.engine_string(vm, name.as_bytes());
        vm.set_int(g.mapname as usize, map_name);
        if g.serverflags != u32::MAX {
            vm.set_float(g.serverflags as usize, e.server_flags);
        }
        for n in 1..=e.max_clients {
            e.clients[n as usize - 1].begun = false;
            e.clear(vm, n);
        }

        // The rules' modes (`sv_rust_rules`, each rule's cvar) before the
        // map's entities spawn: the program was just loaded, its rules
        // all in Rust until the first frame applies them, so `worldspawn`
        // and the spawn functions would ignore them.
        crate::rules::set_modes(&mut self.vm, &self.engine.console.cvars);
        self.vm.allow_world_writes = true;
        let counts = self.load_entities(&entities);
        self.vm.allow_world_writes = false;
        let counts = counts?;
        let e = &mut self.engine;
        let vm = &mut self.vm;
        vm.set_field_vector(0, f.angles, [0.0; 3]);
        e.time = 1.0001;
        // The map settles for a few 0.1 s frames before anyone joins.
        let settle = e.console.cvars.number("sv_init_frame_count").max(0.0) as u32;
        for _ in 0..settle {
            self.physics(0.1)?;
        }
        let e = &mut self.engine;
        e.loading = false;
        // The people still connected start their sign-on again; bots are
        // back in the game at once.
        for slot in 0..e.clients.len() {
            self.engine.clients[slot].client_connect_called = false;
            if !self.engine.clients[slot].active {
                continue;
            }
            if self.engine.clients[slot].connection.is_some() {
                self.engine.send_serverinfo(&mut self.vm, slot);
                continue;
            }
            let g = self.engine.globals;
            if g.parm1 != u32::MAX {
                for (i, v) in self.engine.clients[slot].spawn_parms.into_iter().enumerate() {
                    self.vm.set_float(g.parm1 as usize + i, v);
                }
            }
            self.engine.clients[slot].client_connect_called = true;
            for name in ["ClientConnect", "PutClientInServer"] {
                let function = self.vm.progs.function(name).with_context(|| format!("QC function {name} is missing"))?;
                self.vm.set_int(g.self_ as usize, slot as i32 + 1);
                self.call(function, None)?;
            }
            self.engine.clients[slot].begun = true;
        }
        // The map's title (not its file name).
        let message = self.vm.field_int(0, f.message);
        let message = String::from_utf8_lossy(self.vm.string(message)).into_owned();
        self.engine.console.cvars.set("sv_worldmessage", &message);
        Ok(counts)
    }

    /// `PRVM_ED_LoadFromFile`: each `{ }` block of `text` becomes an
    /// entity (the first is the world), dropped by the default spawn
    /// flags or given to `spawnfunc_CLASSNAME`.
    fn load_entities(&mut self, text: &str) -> Result<(usize, usize)> {
        let blocks = rexuiz_assets::entities::parse_pairs(text);
        let pre = self.vm.progs.function("SV_OnEntityPreSpawnFunction");
        let post = self.vm.progs.function("SV_OnEntityPostSpawnFunction");
        let no_func = self.vm.progs.function("SV_OnEntityNoSpawnFunction");
        let (mut spawned, mut dropped) = (0, 0);
        self.engine.reuse_always = true;
        for (i, pairs) in blocks.iter().enumerate() {
            let n = if i == 0 { 0 } else { self.engine.alloc(&mut self.vm)? };
            if n != 0 {
                self.vm.clear_entity(n);
            }
            self.parse_edict(n, pairs);
            let f = self.engine.fields;
            if !self.load_edict(n) {
                self.engine.free(&mut self.vm, n);
                dropped += 1;
                continue;
            }
            if let Some(func) = pre {
                self.call(func, Some(n))?;
            }
            if self.engine.is_free(n) && n != 0 {
                dropped += 1;
                continue;
            }
            let class = self.vm.field_int(n, f.classname);
            if class == 0 {
                self.engine.print("No classname for an entity".to_string());
                continue;
            }
            let class = String::from_utf8_lossy(self.vm.string(class)).into_owned();
            let require_prefix = self.engine.globals.require_spawnfunc_prefix;
            let func = self.vm.progs.function(&format!("spawnfunc_{class}")).or_else(|| (self.vm.float(require_prefix as usize) == 0.0).then(|| self.vm.progs.function(&class)).flatten());
            match func {
                Some(func) => self.call(func, Some(n)).with_context(|| format!("spawning a {class}"))?,
                None => match no_func {
                    Some(func) => self.call(func, Some(n))?,
                    None => {
                        self.engine.free(&mut self.vm, n);
                        continue;
                    }
                },
            }
            if !self.engine.is_free(n)
                && let Some(func) = post
            {
                self.call(func, Some(n))?;
            }
            spawned += 1;
        }
        self.engine.reuse_always = false;
        Ok((spawned, dropped))
    }

    /// `SVVM_load_edict`: drop what the default spawn flags exclude.
    fn load_edict(&self, n: u32) -> bool {
        let cvars = &self.engine.console.cvars;
        if cvars.number("sv_use_default_spawnflags") == 0.0 {
            return true;
        }
        let flags = self.vm.field_float(n, self.engine.fields.spawnflags) as i32;
        if cvars.number("deathmatch") != 0.0 {
            return flags & SPAWNFLAG_NOT_DEATHMATCH == 0;
        }
        let skill = cvars.number("skill");
        !((skill <= 0.0 && flags & SPAWNFLAG_NOT_EASY != 0) || (skill == 1.0 && flags & SPAWNFLAG_NOT_MEDIUM != 0) || (skill >= 2.0 && flags & SPAWNFLAG_NOT_HARD != 0))
    }

    /// `PRVM_ED_ParseEdict`: set the fields of entity `n` from its keys.
    fn parse_edict(&mut self, n: u32, pairs: &[(String, String)]) {
        for (key, value) in pairs {
            let mut key = key.trim_end_matches(' ').to_string();
            let mut value = value.clone();
            // QuakeEd writes one angle as "angle".
            if key == "angle" {
                key = "angles".into();
                value = format!("0 {value} 0");
            }
            if key == "light" {
                key = "light_lev".into();
            }
            if key.is_empty() || key.starts_with('_') {
                continue;
            }
            let Some(def) = self.vm.progs.field(&key).cloned() else { continue };
            parse_epair(&mut self.vm, n, &def, &value, key != "wad");
            if def.kind == crate::progs::Type::Float
                && let Some(s) = self.vm.progs.field(&format!("{key}_str")).cloned()
                && s.kind == crate::progs::Type::String
            {
                parse_epair(&mut self.vm, n, &s, &value, true);
            }
        }
    }
}

/// The pack `curl --pak URL` (or `--pak NAME`) loads from the
/// `dlcache` (`Curl_Begin`): the URL's last path part, before any `?`.
/// `None` for other `curl` uses (`--info`, `--cancel`, plain downloads).
pub fn curl_cached_pack(words: &[String]) -> Option<String> {
    let mut pak = false;
    let mut url = None;
    for w in &words[1..] {
        match w.as_str() {
            "--pak" => pak = true,
            "--cancel" | "--info" | "--finish_autodownload" | "--clear_autodownload" => return None,
            w if w.starts_with("--") => {}
            w => url = Some(w),
        }
    }
    let url = url.filter(|_| pak)?;
    let name = url.rsplit('/').next().unwrap_or(url);
    let name = name.split('?').next().unwrap_or(name);
    (!name.is_empty()).then(|| name.to_string())
}

/// `PRVM_ED_ParseEpair`: set field `def` of entity `n` from its text
/// (`escapes`: `\n`, `\r` and `\c` in strings). False for a field name
/// without its leading dot, or a function or field the program does not
/// have.
pub fn parse_epair(vm: &mut Vm, n: u32, def: &crate::progs::Def, value: &str, escapes: bool) -> bool {
    match epair_slots(vm, def.kind, value, escapes) {
        Some(slots) => {
            for (i, v) in slots.into_iter().enumerate() {
                vm.set_field_int(n, def.ofs + i as u32, v);
            }
            true
        }
        None => false,
    }
}

/// [`parse_epair`] for a global (`ent` NULL).
pub fn parse_global_epair(vm: &mut Vm, def: &crate::progs::Def, value: &str, escapes: bool) -> bool {
    match epair_slots(vm, def.kind, value, escapes) {
        Some(slots) => {
            for (i, v) in slots.into_iter().enumerate() {
                vm.set_int(def.ofs as usize + i, v);
            }
            true
        }
        None => false,
    }
}

/// The slots a value of type `kind` written as `value` takes; `None`
/// when it names nothing the program has.
fn epair_slots(vm: &mut Vm, kind: crate::progs::Type, value: &str, escapes: bool) -> Option<Vec<i32>> {
    use crate::progs::Type;
    let bits = |f: f32| f.to_bits() as i32;
    Some(match kind {
        Type::String => {
            let text = if escapes { new_string(value) } else { value.as_bytes().to_vec() };
            vec![vm.alloc_string(&text)]
        }
        Type::Float => vec![bits(math::atof(value))],
        Type::Vector => {
            // `sscanf`-like: up to three numbers, the rest 0.
            let mut v = [0; 3];
            for (i, w) in value.split_whitespace().take(3).enumerate() {
                v[i] = bits(math::atof(w));
            }
            v.to_vec()
        }
        Type::Entity => vec![value.trim().parse().unwrap_or(0)],
        Type::Field => vec![vm.progs.field(value.strip_prefix('.')?)?.ofs as i32],
        Type::Function => vec![vm.progs.function(value)? as i32],
        _ => vec![0],
    })
}

/// `PRVM_ED_NewString`: `\n` becomes a line break, `\\` a backslash.
fn new_string(text: &str) -> Vec<u8> {
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() {
            match b[i + 1] {
                b'n' => out.push(b'\n'),
                b'r' => out.push(b'\r'),
                c => out.push(c),
            }
            i += 2;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod real {
    use super::*;

    /// The game data of a Rexuiz install, as the viewer mounts it.
    /// Rexuiz's game data; `REXUIZ_TEST_PROGS`, a folder, goes over it,
    /// so a `progs.dat` built from changed QuakeC can be measured.
    fn game_files() -> Vfs {
        let mut vfs = Vfs::new();
        for dir in rexuiz_assets::default_game_dirs() {
            vfs.mount_game_dir(&dir).unwrap();
        }
        if let Some(dir) = std::env::var_os("REXUIZ_TEST_PROGS") {
            vfs.mount_game_dir(std::path::Path::new(&dir)).unwrap();
        }
        vfs
    }

    /// The [`Progs::fingerprint`]s of the functions named in
    /// `REXUIZ_FINGERPRINTS` (separated by commas), for the `code` of a
    /// rule being ported: run with `--nocapture`.
    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn print_fingerprints() {
        let mut server = Server::new(game_files(), 1).unwrap();
        let names = std::env::var("REXUIZ_FINGERPRINTS").unwrap_or_default();
        // Why a rule of those is left to QuakeC, if it is.
        for (function, why) in server.vm.install_rules(crate::rules::RULES) {
            if names.split(',').any(|n| n == function) {
                eprintln!("{function}: left to QuakeC: {why}");
                let rule = crate::rules::RULES.iter().find(|r| r.function == function).unwrap();
                let progs = &server.vm.progs;
                let missing = (rule.fields.iter().filter(|n| progs.field(n).is_none()).map(|n| format!("field {n}")))
                    .chain(rule.globals.iter().filter(|n| progs.global(n).is_none()).map(|n| format!("global {n}")))
                    .chain(rule.calls.iter().filter(|n| progs.global(n).is_none() && progs.function(n).is_none()).map(|n| format!("function {n}")))
                    .chain(rule.strings.iter().filter(|t| progs.string_constant_value(t.as_bytes()).is_none()).map(|t| format!("string {t:?}")));
                for m in missing {
                    eprintln!("  missing {m}");
                }
            }
        }
        for name in names.split(',').filter(|n| !n.is_empty()) {
            match server.vm.progs.function(name) {
                Some(f) => {
                    let parms = &server.vm.progs.functions[f].parm_size[..server.vm.progs.functions[f].num_parms as usize];
                    eprintln!("{name}: code {:#x}, parms {parms:?}", server.vm.progs.fingerprint(f).unwrap_or(0));
                }
                None => eprintln!("{name}: not in the program"),
            }
        }
    }

    /// The game's `player_model_path_check` answered by the Rust server:
    /// glTF player models pass with `sv_rust_gltf_playermodels` 1 only,
    /// the game's other rules still apply.
    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn gltf_player_models_pass_the_games_check() {
        let mut server = Server::new(game_files(), 4).unwrap();
        let f = server.vm.progs.function("player_model_path_check").expect("the game checks player models");
        let check = |server: &mut Server, path: &str| {
            let s = server.vm.temp_string(path.as_bytes());
            server.vm.set_int(crate::progs::OFS_PARM0, s);
            server.call(f, None).unwrap();
            server.vm.float(crate::progs::OFS_RETURN) != 0.0
        };
        for (path, expected) in [("models/player/carni.zym", true), ("models/player/ual.glb", true), ("models/player/ual.gltf", true), ("models/player/UAL.glb", false), ("models/player/ual_lod1.glb", false), ("models/player/carni_head.zym", false)] {
            assert_eq!(check(&mut server, path), expected, "{path}");
        }
        server.engine.console.cvars.set("sv_rust_gltf_playermodels", "0");
        assert!(!check(&mut server, "models/player/ual.glb"));
        assert!(check(&mut server, "models/player/carni.zym"));
    }

    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn a_real_map_spawns() {
        let mut server = Server::new(game_files(), 8).unwrap();
        let started = std::time::Instant::now();
        let result = server.spawn("accident");
        for line in server.engine.prints.iter().filter(|l| !l.starts_with("Unknown command")) {
            eprintln!("print: {line}");
        }
        for w in &server.vm.warnings {
            eprintln!("warning: {w}");
        }
        let (spawned, dropped) = result.unwrap();
        eprintln!("{spawned} spawned, {dropped} dropped, {} entities, {} models, {} sounds, in {:?}", server.engine.num_edicts, server.engine.models.len(), server.engine.sounds.len(), started.elapsed());
        assert!(spawned > 50);
    }

    /// Four bots play `accident` for 20 s: they join, spawn and move,
    /// on the ground or in the air, never into the void.
    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn levels_change_with_their_players() {
        let mut server = Server::new(game_files(), 8).unwrap();
        server.engine.console.add_text("bot_join_empty 1; bot_number 2");
        server.run_console();
        server.spawn("accident").unwrap();
        for _ in 0..120 {
            server.frame(1.0 / 60.0).unwrap();
        }
        let bots = |s: &Server| s.engine.clients.iter().filter(|c| c.active && c.bot && c.begun).count();
        assert_eq!(bots(&server), 2);
        // `changelevel`, as Rexuiz's map rotation queues it: the bots come
        // along, on a fresh program, after the two settling frames.
        server.engine.console.add_text("changelevel aggressor");
        server.engine.prints.clear();
        server.frame(1.0 / 60.0).unwrap();
        assert_eq!(server.engine.world.as_ref().unwrap().name, "aggressor");
        assert!(server.engine.prints.iter().any(|p| p.contains("changelevel called")));
        assert!(server.engine.time > 1.2, "{}", server.engine.time);
        for _ in 0..120 {
            server.frame(1.0 / 60.0).unwrap();
        }
        assert_eq!(bots(&server), 2);
        let f = server.engine.fields;
        // Each trigger has its box from the new map's submodel, not from
        // the previous map's submodel of the same `*N` name: on
        // `aggressor`, then after two more changes, as the map rotation
        // runs them.
        let triggers_fit_the_map = |server: &Server| {
            let index = server.vm.progs.field("modelindex").unwrap().ofs;
            let world = server.engine.world.as_ref().unwrap();
            let mut triggers = 0;
            for n in 1..server.engine.num_edicts {
                let class = server.vm.string(server.vm.field_int(n, f.classname)).to_vec();
                let name = server.engine.models.get(server.vm.field_float(n, index) as usize).map_or(String::new(), |m| m.name.clone());
                if let (true, Some(i)) = (class.starts_with(b"trigger_"), name.strip_prefix('*').and_then(|i| i.parse::<usize>().ok())) {
                    let sub = &world.bsp.models[i];
                    assert_eq!((server.vm.field_vector(n, f.mins), server.vm.field_vector(n, f.maxs)), (sub.mins, sub.maxs), "{} {} {name}", world.name, String::from_utf8_lossy(&class));
                    triggers += 1;
                }
            }
            assert!(triggers > 0, "{}", world.name);
        };
        triggers_fit_the_map(&server);
        for map in ["downer", "runningman"] {
            server.engine.console.add_text(&format!("changelevel {map}"));
            for _ in 0..120 {
                server.frame(1.0 / 60.0).unwrap();
            }
            assert_eq!(server.engine.world.as_ref().unwrap().name, map);
            triggers_fit_the_map(&server);
        }
        for n in 1..=2 {
            let name = String::from_utf8_lossy(server.vm.string(server.vm.field_int(n, f.netname))).into_owned();
            assert!(name.contains("[BOT]"), "{name}");
        }
        // A missing map changes nothing; `map` starts over without anyone.
        server.engine.console.add_text("changelevel nowhere");
        server.frame(1.0 / 60.0).unwrap();
        assert_eq!(server.engine.world.as_ref().unwrap().name, "runningman");
        server.engine.console.add_text("map accident");
        server.frame(1.0 / 60.0).unwrap();
        assert_eq!(server.engine.world.as_ref().unwrap().name, "accident");
        for w in server.vm.warnings.iter().take(10) {
            eprintln!("warning: {w}");
        }
    }

    /// A game with two bots is saved, loaded and saved again: the second
    /// save matches the first, the time and entities are back, and the
    /// game waits paused for its players.
    /// `fopen` for writing: `data/NAME` in the user game folder, on
    /// disk, appended to or written afresh, and read back; names that
    /// could leave the folder are refused.
    #[test]
    #[ignore = "needs the Rexuiz data"]
    fn programs_write_files_to_disk() {
        let dir = std::env::temp_dir().join(format!("rexuiz-files-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut files = game_files();
        files.mount_game_dir(&dir).unwrap();
        let mut server = Server::new(files, 4).unwrap();
        let e = &mut server.engine;
        let write = |e: &mut Engine, mode: i32, text: &[u8]| {
            let h = e.fopen(b"test/notes.txt", mode);
            assert!(h >= 0, "fopen gave {h}");
            match e.open_files[h as usize].as_mut() {
                Some(OpenFile::Write(f)) => std::io::Write::write_all(f, text).unwrap(),
                other => panic!("{other:?}"),
            }
            e.open_files[h as usize] = None;
        };
        write(e, 2, b"one\n");
        write(e, 1, b"two\n");
        assert_eq!(std::fs::read(dir.join("data/test/notes.txt")).unwrap(), b"one\ntwo\n");
        let h = e.fopen(b"test/notes.txt", 0);
        assert!(matches!(&e.open_files[h as usize], Some(OpenFile::Read { name, data: None, .. }) if name == "data/test/notes.txt"));
        assert_eq!(e.files.read("data/test/notes.txt").as_deref(), Some(&b"one\ntwo\n"[..]));
        e.open_files[h as usize] = None;
        write(e, 2, b"three\n");
        assert_eq!(std::fs::read(dir.join("data/test/notes.txt")).unwrap(), b"three\n");
        assert_eq!((e.fopen(b"../escape.txt", 2), e.fopen(b"/abs.txt", 1)), (-1, -1));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Warp zones read their brush's surfaces: their texture, triangles
    /// and points. Each warp zone of `q1dm4_rex_v2` (map pack DLC) has a
    /// `textures/common/warpzone` surface, and its triangles make one
    /// plane, as `warpzone_init_update_transform` sums them.
    #[test]
    #[ignore = "needs the Rexuiz data and its map pack DLC"]
    fn warp_zones_read_their_surfaces() {
        let mut server = Server::new(game_files(), 4).unwrap();
        server.engine.console.add_text("curl --pak zzz-rexdlc_map_pack.pk3");
        server.run_console();
        server.spawn("q1dm4_rex_v2").unwrap();
        for _ in 0..30 {
            server.frame(1.0 / 60.0).unwrap();
        }
        let f = server.engine.fields;
        let zones: Vec<u32> = (1..server.engine.num_edicts)
            .filter(|&n| !server.engine.is_free(n) && server.vm.string(server.vm.field_int(n, f.classname)) == b"trigger_warpzone")
            .collect();
        assert!(!zones.is_empty());
        for n in zones {
            let (mut sum, mut area, mut warp) = ([0.0f32; 3], 0.0f32, false);
            let mut s = 0;
            while let Some(surface) = server.engine.surface(&server.vm, n, s as f32) {
                s += 1;
                warp |= surface.texture == "textures/common/warpzone";
                for t in surface.triangles.chunks(3) {
                    let [a, b, c] = [0, 1, 2].map(|k| surface.points[t[k] as usize]);
                    let (p, q) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
                    let cross = [q[1] * p[2] - q[2] * p[1], q[2] * p[0] - q[0] * p[2], q[0] * p[1] - q[1] * p[0]];
                    area += cross.iter().map(|x| x * x).sum::<f32>().sqrt();
                    (0..3).for_each(|k| sum[k] += cross[k]);
                }
            }
            assert!(warp && s > 0, "entity {n}: {s} surfaces");
            let flat = sum.iter().map(|x| x * x).sum::<f32>().sqrt() / area;
            assert!(area > 0.0 && flat > 0.99, "entity {n}: {flat}");
        }
    }

    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn games_save_and_load() {
        let dir = std::env::temp_dir().join(format!("rexuiz-save-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut files = game_files();
        // The saves go to the last game directory: a temporary one.
        files.mount_game_dir(&dir).unwrap();
        let mut server = Server::new(files, 4).unwrap();
        server.engine.console.add_text("bot_join_empty 1; bot_number 2");
        server.run_console();
        server.spawn("accident").unwrap();
        for _ in 0..300 {
            server.frame(1.0 / 60.0).unwrap();
        }
        server.engine.console.add_text("save test");
        server.frame(1.0 / 60.0).unwrap();
        // What Rexuiz's server code runs after a save: the slot's
        // description, then `saveconfig`.
        server.engine.console.add_text("seta _slot_description3 \"accident - now\"; saveconfig");
        server.frame(1.0 / 60.0).unwrap();
        let config = std::fs::read_to_string(dir.join("config.cfg")).expect("the config was written");
        assert!(config.contains("seta \"_slot_description3\" \"accident - now\"\n"));
        let written = std::fs::read_to_string(dir.join("test.sav")).expect("the save was written");
        assert!(written.starts_with("5\n") && written.contains("\naccident\n") && written.trim_end().ends_with("*/"));
        // The save ran before a frame's physics: the state now.
        let first = crate::savegame::write(&server);
        std::fs::write(dir.join("test.sav"), &first).unwrap();
        let (time, count) = (server.engine.time, server.engine.num_edicts);
        let f = server.engine.fields;
        // An entity whose saved fields are all zero comes back free, as in
        // the engine: those with a class are compared.
        let origins: Vec<_> = (0..count).filter(|&n| !server.engine.is_free(n) && server.vm.field_int(n, f.classname) != 0).map(|n| (n, server.vm.field_vector(n, f.origin))).collect();
        server.engine.prints.clear();
        server.engine.console.add_text("load test");
        server.frame(1.0 / 60.0).unwrap();
        for p in server.engine.prints.iter().filter(|p| !p.starts_with("Unknown command")).take(10) {
            eprint!("{p}");
        }
        assert!(server.engine.loadgame && server.engine.paused);
        // The time is saved with 6 decimals (`%f`).
        assert!((server.engine.time - time).abs() < 1e-6 && server.engine.num_edicts == count, "{} {}", server.engine.time, server.engine.num_edicts);
        for (n, o) in origins {
            assert!(!server.engine.is_free(n), "{n} is back");
            assert_eq!(server.vm.field_vector(n, f.origin), o, "entity {n}");
        }
        let again = crate::savegame::write(&server);
        std::fs::remove_dir_all(&dir).unwrap();
        // Loading links every entity it reads (`SV_LinkEdict`), which
        // gives boxes to those never linked before: their boxes aside.
        let lines = |t: &str| t.lines().filter(|l| !l.starts_with("\"absmin\"") && !l.starts_with("\"absmax\"")).map(str::to_string).collect::<Vec<_>>();
        let (a, b) = (lines(&first), lines(&again));
        let differ: Vec<_> = a.iter().zip(&b).filter(|(x, y)| x != y).take(5).collect();
        assert!(differ.is_empty() && a.len() == b.len(), "{} and {} lines; {differ:?}", a.len(), b.len());
    }

    /// With `sv_playerphysicsqc 0` the engine moves the players itself
    /// (`SV_ClientThink`'s walk). A bot's own `movement` does not reach
    /// it, as in the engine, so the test gives the player a move command,
    /// as a client would: forward at 400 for a second, then nothing.
    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn the_engine_moves_players() {
        let mut server = Server::new(game_files(), 8).unwrap();
        server.engine.console.add_text("bot_join_empty 1; bot_number 1; sv_playerphysicsqc 0");
        server.run_console();
        server.spawn("accident").unwrap();
        let f = server.engine.fields;
        let speed = |s: &Server| {
            let v = s.vm.field_vector(1, f.velocity);
            v[0].hypot(v[1])
        };
        for _ in 0..300 {
            server.frame(1.0 / 60.0).unwrap();
        }
        // Rexuiz walks its players itself (a `MOVETYPE_USER_FIRST`
        // movetype its `SV_PlayerPhysics` handles): the engine's walk here.
        server.vm.set_field_float(1, f.movetype, movetype::WALK);
        let start = server.vm.field_vector(1, f.origin);
        let mut top = 0.0f32;
        for i in 0..120 {
            let cmd = &mut server.engine.clients[0].cmd;
            cmd.receive_time = server.engine.time.max(0.001);
            cmd.view_angles = [0.0, 90.0, 0.0];
            cmd.movement = if i < 60 { [400.0, 0.0, 0.0] } else { [0.0; 3] };
            server.frame(1.0 / 60.0).unwrap();
            if i < 60 {
                top = top.max(speed(&server));
            }
        }
        let end = server.vm.field_vector(1, f.origin);
        let travelled = math::length(math::sub(end, start));
        eprintln!("from {start:?} to {end:?}: {travelled:.0} units, top speed {top:.0}, last {:.0}", speed(&server));
        assert!(end[2] > -2000.0, "fell out of the map");
        // `sv_maxspeed` is the cap; friction stops the player after.
        let max_speed = server.engine.console.cvars.number("sv_maxspeed");
        assert!(top > 100.0 && top <= max_speed + 1.0, "{top} of {max_speed}");
        assert!(travelled > 50.0 && speed(&server) < 1.0);
    }

    /// A player in a teleporter (`trigger_teleport`, an exact trigger:
    /// `trigger_exact_hit` traces against it made `SOLID_BSP`) is
    /// sent away.
    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn teleporters_send_players() {
        let mut server = Server::new(game_files(), 8).unwrap();
        server.engine.console.add_text("bot_join_empty 1; bot_number 1");
        server.run_console();
        server.spawn("darkzone").unwrap();
        for _ in 0..120 {
            server.frame(1.0 / 60.0).unwrap();
        }
        let f = server.engine.fields;
        let pad = (1..server.engine.num_edicts).find(|&n| server.vm.string(server.vm.field_int(n, f.classname)) == b"trigger_teleport").unwrap();
        let (lo, hi) = (server.vm.field_vector(pad, f.absmin), server.vm.field_vector(pad, f.absmax));
        eprintln!("teleporter {pad}: {lo:?} to {hi:?}, modelindex {}, solid {}", server.vm.field_float(pad, f.modelindex), server.vm.field_float(pad, f.solid));
        let at = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
        let mut moved = 0.0f32;
        for _ in 0..30 {
            server.vm.set_field_vector(1, f.origin, at);
            server.vm.set_field_vector(1, f.velocity, [0.0; 3]);
            server.frame(1.0 / 60.0).unwrap();
            moved = moved.max(math::length(math::sub(server.vm.field_vector(1, f.origin), at)));
            if moved > 200.0 {
                break;
            }
        }
        eprintln!("moved {moved:.0} units");
        assert!(moved > 200.0, "the teleporter did not send the player");
    }

    /// The global slots compared between games ([`game_state`]): those
    /// not some function's own nor temporaries (unnamed) nor arguments,
    /// which a function done in Rust leaves as they were; each with its
    /// name.
    /// The doors, buttons and platforms at play (`func_door_*`,
    /// `func_button_*`, `func_plat_*`), which bots seldom set going
    /// (ruiner's doors are trapdoors opened from a button): on `ruiner`
    /// and `reslimed`, each door used by player 1, toggled, touched with
    /// a message, shot open and blocked; each button pressed, touched,
    /// shot and reset; each platform stepped on, used, crushing and
    /// reset; with frames between for them to move, wait and come back,
    /// the two games compared after each step. Prints how often each
    /// rule ran in Rust;
    /// `REXUIZ_TEST_ONLY=name` keeps the maps of that name.
    /// The compiler's array accessors (`##GET`, `##SET`, `##GETFP`,
    /// `##SETF`, `rules/arrays.rs`), most of which the games never call
    /// (bans, campaigns, votes): each called on both games with indices
    /// around every array's ends (fractions, past the end, negative,
    /// `NaN`), its result and both games' named globals (the arrays'
    /// elements among them) and fields compared after each call. A setter writes the first element's value (a
    /// float's or vector's plus one, so a wrong element shows; an
    /// entity's, string's or function's as it is).
    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn rust_array_accessors_match() {
        let (mut quakec, mut rust) = lockstep_pair("rm 1");
        let globals = compared_globals(&quakec.vm);
        // Every whole index of every array and past it, fractions, the
        // extremes, -0 and NaN.
        let mut indices: Vec<f32> = (-1..=129).map(|k| k as f32).collect();
        indices.extend([-1e9, -0.0, 0.5, 1.5, 2.99, 38.5, 1e9, f32::INFINITY, f32::NAN]);
        let accessors: Vec<&str> = rust.vm.rules.iter().map(|r| r.rule.function).filter(|f| f.contains("##")).collect();
        assert!(accessors.len() >= 230, "{} accessors", accessors.len());
        for name in &accessors {
            let (base, kind) = name.split_once("##").unwrap();
            for &index in &indices {
                let i = [index.to_bits(), 0, 0];
                // The value a setter writes: element 0's (via its getter's
                // twin read straight from the first element), a float's
                // plus one.
                let value = |server: &Server| -> [u32; 3] {
                    use crate::progs::Type;
                    let (def, raw) = if kind == "SET" {
                        let def = server.vm.progs.global(base).unwrap();
                        let at = def.ofs as usize;
                        (def, [server.vm.globals[at], server.vm.globals[at + 1], server.vm.globals[at + 2]])
                    } else {
                        let def = server.vm.progs.field(base).unwrap();
                        (def, [0, 1, 2].map(|k| server.vm.field_int(1, def.ofs + k) as u32))
                    };
                    match def.kind {
                        Type::Float => [(f32::from_bits(raw[0]) + 1.0).to_bits(), 0, 0],
                        Type::Vector => raw.map(|c| (f32::from_bits(c) + 1.0).to_bits()),
                        _ => [raw[0], 0, 0],
                    }
                };
                let args: Vec<[u32; 3]> = match kind {
                    "GET" | "GETFP" => vec![i],
                    "SET" => vec![i, value(&quakec)],
                    _ => vec![[1, 0, 0], i, value(&quakec)],
                };
                let mut results = vec![];
                for server in [&mut quakec, &mut rust] {
                    let f = server.vm.progs.function(name).unwrap();
                    server.vm.globals[1..4].fill(0);
                    server.vm.call(f, &args, &mut server.engine).unwrap_or_else(|e| panic!("{name}({index}): {e:#}"));
                    results.push([server.vm.globals[1], server.vm.globals[2], server.vm.globals[3]]);
                }
                // The result's slot: QuakeC's `RETURN` also copies the two
                // globals after the element, which no caller reads (nor
                // do the comparisons of the other rules).
                assert_eq!(results[0][0], results[1][0], "{name}({index}): result");
                assert_same_games(&quakec, &rust, &globals, &format!("{name}({index})"));
            }
        }
        let ran: u64 = rust.vm.rules.iter().filter(|r| r.rule.function.contains("##")).map(|r| r.rust).sum();
        eprintln!("{} accessors, {ran} calls in Rust", accessors.len());
        assert!(rust.vm.rules.iter().filter(|r| r.rule.function.contains("##")).all(|r| r.rust > 0), "an accessor never ran in Rust");
    }

    /// The random helpers (`server/random.qc`) in QuakeC and in Rust:
    /// numbers, spreads and points drawn many times (the same draws in
    /// the same order: the same results), the clients' seed, a shuffled
    /// queue of every size up to 12 walked through and around, ended and
    /// its entries gone the next frame.
    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn rust_random_helpers_match() {
        let (mut quakec, mut rust) = lockstep_pair("rm 1");
        let globals = compared_globals(&quakec.vm);
        let f = |x: f32| [x.to_bits(), 0, 0];
        let v = |x: [f32; 3]| x.map(f32::to_bits);
        let mut n = 0;
        let mut call = |quakec: &mut Server, rust: &mut Server, function: &str, args: &[[u32; 3]], me: u32, frames: u32| -> [u32; 3] {
            let mut out = [[0u32; 3]; 2];
            for (i, server) in [&mut *quakec, &mut *rust].into_iter().enumerate() {
                let at = server.vm.progs.global("self").unwrap().ofs as usize;
                server.vm.globals[at] = me;
                let func = server.vm.progs.function(function).unwrap_or_else(|| panic!("no function {function}"));
                out[i] = server.vm.call(func, args, &mut server.engine).unwrap_or_else(|e| panic!("{function}: {e:#}"));
            }
            let what = format!("call {n}, {function}");
            n += 1;
            // A vector's 3 slots, else the first (`RETURN` copies 3, the
            // others unread).
            let slots = if matches!(function, "random_spread_vector" | "random_pos") { 3 } else { 1 };
            assert_eq!(out[0][..slots], out[1][..slots], "{what}: result");
            assert_same_games(quakec, rust, &globals, &what);
            for frame in 0..frames {
                quakec.frame(1.0 / 60.0).unwrap();
                rust.frame(1.0 / 60.0).unwrap();
                assert_same_games(quakec, rust, &globals, &format!("{what}, frame {frame}"));
            }
            out[0]
        };
        let (q, r) = (&mut quakec, &mut rust);
        for k in 0..200 {
            call(q, r, "random_2", &[], 0, 0);
            let side = (k % 7) as f32 * 10.0 - 20.0;
            call(q, r, "random_spread_vector", &[f(side), f(300.0), f(if k % 2 == 0 { 300.0 } else { -50.0 }), f(10.0)], 0, 0);
            call(q, r, "random_pos", &[v([-50.0, -50.0, -20.0]), v([50.0, side, 50.0])], 0, 0);
        }
        let seed_ofs = q.vm.progs.global("randomseed").unwrap().ofs as usize;
        let seed = q.vm.globals[seed_ofs];
        for _ in 0..20 {
            call(q, r, "RandomSeed_Think", &[], seed, 1);
        }
        for size in 0..=12u32 {
            call(q, r, "random_queue_start", &[], 0, 0);
            for k in 0..size {
                let text = [q.vm.alloc_string(format!("e{k}").as_bytes()) as u32, 0, 0];
                let text_r = [r.vm.alloc_string(format!("e{k}").as_bytes()) as u32, 0, 0];
                assert_eq!(text, text_r, "string numbers");
                call(q, r, "random_queue_push", &[[k + 1, 0, 0], f(k as f32 * 1.5), text], 0, 0);
            }
            for _ in 0..size * 2 + 2 {
                call(q, r, "random_queue_next_circle", &[], 0, 0);
                call(q, r, "random_queue_ent", &[], 0, 0);
                call(q, r, "random_queue_float", &[], 0, 0);
            }
            for _ in 0..size + 2 {
                call(q, r, "random_queue_next", &[], 0, 0);
            }
            call(q, r, "random_queue_end", &[], 0, 2);
        }
        let unused: Vec<_> = rust.vm.rules.iter().filter(|r| r.rule.cvar == "sv_rust_random" && r.rust == 0 && r.rule.function != "random_seed_spawn").map(|r| r.rule.function).collect();
        eprintln!("{n} calls");
        assert!(unused.is_empty(), "never ran in Rust: {unused:?}");
    }

    /// Small helpers (`rules/helpers.rs`) in QuakeC and in Rust: the chat
    /// escapes on players with various states and targets, the items'
    /// spawn functions by name, the weapons' ammo, cross products,
    /// nearest points of boxes and files that exist or not. The same
    /// results (strings by content) and games after each call.
    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn rust_small_helpers_match() {
        let (mut quakec, mut rust) = lockstep_pair("rm 1");
        for _ in 0..600 {
            quakec.frame(1.0 / 60.0).unwrap();
            rust.frame(1.0 / 60.0).unwrap();
        }
        let globals = compared_globals(&quakec.vm);
        #[derive(Clone, Copy)]
        enum A {
            F(f32),
            E(u32),
            V([f32; 3]),
            S(&'static str),
        }
        use A::*;
        let mut n = 0;
        let mut call = |quakec: &mut Server, rust: &mut Server, function: &str, args: &[A], set: &[(u32, &str, A)], slots: usize, text: bool| {
            let mut out = [[0u32; 3]; 2];
            let mut texts = [Vec::new(), Vec::new()];
            for (i, server) in [&mut *quakec, &mut *rust].into_iter().enumerate() {
                let value = |server: &mut Server, a: A| -> [u32; 3] {
                    match a {
                        F(x) => [x.to_bits(), 0, 0],
                        E(e) => [e, 0, 0],
                        V(v) => v.map(f32::to_bits),
                        S(t) => [server.vm.alloc_string(t.as_bytes()) as u32, 0, 0],
                    }
                };
                for &(e, field, v) in set {
                    let v = value(server, v);
                    let def = server.vm.progs.field(field).unwrap_or_else(|| panic!("no field {field}"));
                    let (ofs, width) = (def.ofs, if def.kind == crate::progs::Type::Vector { 3 } else { 1 });
                    for k in 0..width {
                        server.vm.set_field_int(e, ofs + k, v[k as usize] as i32);
                    }
                }
                let args: Vec<_> = args.iter().map(|&a| value(server, a)).collect();
                let func = server.vm.progs.function(function).unwrap_or_else(|| panic!("no function {function}"));
                out[i] = if text { server.vm.call_keeping_temps(func, &args, &mut server.engine) } else { server.vm.call(func, &args, &mut server.engine) }.unwrap_or_else(|e| panic!("{function}: {e:#}"));
                if text {
                    texts[i] = server.vm.string(out[i][0] as i32).to_vec();
                }
            }
            let what = format!("call {n}, {function}");
            n += 1;
            if !text && std::env::var_os("REXUIZ_SHOW").is_some_and(|f| function.contains(f.to_str().unwrap_or("-"))) {
                eprintln!("{function}: {:?}", out[0].map(f32::from_bits));
            }
            if text && std::env::var_os("REXUIZ_SHOW").is_some() {
                eprintln!("{function}: {:?} / {:?} ({:?})", String::from_utf8_lossy(&texts[0]), String::from_utf8_lossy(&texts[1]), out);
            }
            if text {
                assert_eq!(String::from_utf8_lossy(&texts[0]), String::from_utf8_lossy(&texts[1]), "{what}: text");
            } else {
                assert_eq!(out[0][..slots], out[1][..slots], "{what}: result");
            }
            assert_same_games(quakec, rust, &globals, &what);
            assert_same_cvars(quakec, rust, &what);
        };
        let (q, r) = (&mut quakec, &mut rust);
        let classname = q.vm.progs.field("classname").unwrap().ofs;
        let players: Vec<u32> = (1..=8).filter(|&e| q.vm.string(q.vm.field_int(e, classname)) == b"player").collect();
        assert!(players.len() >= 2, "players: {players:?}");
        let messages = [
            "plain", "%", "%%", "\\", "\\\\", "a\\nb", "%a/%h", "%l %y %d", "speed %s", "%w with %W", "%x and %p", "%z %q %", "%a%h%a%h%a%h%a%h%a",
            "\\n%n\\%", "%%a", "50%", "end\\",
        ];
        for (k, &pl) in players.iter().enumerate() {
            let other = players[(k + 1) % players.len()];
            for (j, msg) in messages.iter().enumerate() {
                let target = match j % 3 { 0 => 0, 1 => other, _ => 1 + players.len() as u32 * 2 };
                let items = [0.0, 256.0, 512.0, 1024.0, 2048.0, 3840.0][j % 6];
                let set = [
                    (pl, "cursor_trace_ent", E(target)),
                    (pl, "items", F(items)),
                    (pl, "health", F(37.6 + j as f32)),
                    (pl, "armorvalue", F(j as f32 * 7.3)),
                    (pl, "weapon", F([0.0, 3.0, 0.0][j % 3])),
                    (pl, "switchweapon", F([0.0, 0.0, 5.0][j % 3])),
                    (pl, "cursor_trace_endpos", V([j as f32 * 40.0, -100.0, 20.0])),
                    (pl, "death_origin", V([-300.0, j as f32 * 25.0, 0.0])),
                ];
                call(q, r, "chat_formatmessage", &[E(pl), S(msg)], &set, 1, true);
            }
        }
        // A target named by an empty string, not a null one: `%x` gives
        // it (`!replacement` only tests for null).
        let (pl, other) = (players[0], players[1]);
        call(q, r, "chat_formatmessage", &[E(pl), S("[%x] [%p]")], &[(pl, "cursor_trace_ent", E(other)), (other, "netname", S(""))], 1, true);
        for name in ["health_small", "health_medium", "health_large", "health_mega", "armor_small", "armor_medium", "armor_big", "armor_large", "bullets", "nails", "cells", "rockets", "shells", "strength", "invincible", "invisibility", "speed", "akimbo", "unknown", ""] {
            call(q, r, "item_spawnfunc_for", &[S(name)], &[], 1, false);
        }
        for w in 0..=24 {
            call(q, r, "weapon_ammo_item_code", &[F(w as f32)], &[], 1, false);
        }
        for k in 0..40 {
            let x = k as f32 * 0.37 - 5.0;
            call(q, r, "math_cross", &[V([x, -x * 2.0, 1.5]), V([0.0, x, -3.0])], &[], 3, false);
            call(q, r, "entity_nearest_point_on_box", &[E(players[k % players.len()]), V([x * 100.0, -x * 50.0, x * 20.0])], &[], 3, false);
        }
        for path in ["maps/rm.bsp", "default.cfg", "no/such/file.txt", "sound/misc/hit.wav"] {
            call(q, r, "file_exists", &[S(path)], &[], 1, false);
        }
        for it in [0.0, 1.0, 256.0, 512.0, 1024.0, 2048.0, 4096.0, 8192.0, 32768.0, 768.0] {
            call(q, r, "item_counter_field_name", &[F(it)], &[], 1, false);
            call(q, r, "item_counter_field", &[F(it)], &[], 1, false);
        }
        for e in 0..40 {
            call(q, r, "item_generic_pickupevalfunc", &[E(players[0]), E(e)], &[], 1, false);
        }
        call(q, r, "warpzone_refsys_transform_velocity_stub", &[E(1), E(2), V([1.0, -2.0, 3.5])], &[], 3, false);
        call(q, r, "warpzone_refsys_transform_origin_stub", &[E(1), E(2), V([-7.0, 0.25, 9.0])], &[], 3, false);
        call(q, r, "warpzone_refsys_copy_stub", &[E(1), E(2)], &[], 0, false);
        // Akimbo weapons for each player (allowed or not, akimbo on for
        // some weapons and extra weapons), then thrown by each in turn as
        // `self`.
        for server in [&mut *q, &mut *r] {
            for (name, value) in [("g_akimbo_weapons", 0b1010_1110_1010 as f32), ("g_akimbo_weapons_extra", 0b0110 as f32)] {
                let at = server.vm.progs.global(name).unwrap().ofs as usize;
                server.vm.globals[at] = value.to_bits();
            }
        }
        for (k, &pl) in players.iter().enumerate() {
            for w in 1..=12 {
                call(q, r, "akimbo_weapon_give", &[E(pl), F(w as f32), S("gun")], &[], 1, false);
            }
            let set_self = |server: &mut Server| {
                let at = server.vm.progs.global("self").unwrap().ofs as usize;
                server.vm.globals[at] = pl;
            };
            for w in 1..=12 {
                set_self(q);
                set_self(r);
                call(q, r, "akimbo_weapon_throw", &[F(((w + k) % 13) as f32)], &[], 1, false);
            }
        }
        // Players freed from solids: in place, sunk into the floor, then
        // put far away (walls, below the map).
        for (k, &pl) in players.iter().enumerate() {
            call(q, r, "entity_move_out_of_solid_with_type", &[E(pl), F(0.0)], &[], 1, false);
            // Sunk into the floor below its spawn spot: only up frees it.
            let origin = q.vm.progs.field("origin").unwrap().ofs;
            let spawn = q.vm.field_vector(pl, origin);
            let set = [(pl, "origin", V([spawn[0], spawn[1], spawn[2] - 20.0]))];
            call(q, r, "entity_move_out_of_solid_with_type", &[E(pl), F(0.0)], &set, 1, false);
            let at = [(k as f32 - 3.0) * 900.0, (k as f32) * -700.0, -40.0 + k as f32 * 300.0];
            call(q, r, "entity_move_out_of_solid_with_type", &[E(pl), F(k as f32 % 3.0)], &[(pl, "origin", V(at))], 1, false);
        }
        // The nearest spawn spots (by class name) seen from points around
        // the map, flat or squashed vertically.
        let classname_field = q.vm.progs.field("classname").unwrap().ofs;
        for k in 0..30 {
            let point = [(k % 6) as f32 * 300.0 - 900.0, (k / 6) as f32 * 300.0 - 600.0, 64.0 + (k % 4) as f32 * 40.0];
            for class in ["info_player_deathmatch", "info_player_start", "item_health_mega", "light", "none"] {
                let axis = if k % 2 == 0 { [1.0, 1.0, 1.0] } else { [1.0, 1.0, 0.25] };
                call(q, r, "target_location_find_nearest", &[V(point), E(classname_field), S(class), V(axis)], &[], 1, false);
            }
        }
        // The palette's colours, the cycling one at various times.
        let time_at = q.vm.progs.global("time").unwrap().ofs as usize;
        for k in 0..40 {
            let t = k as f32 * 13.37 + 0.5;
            for server in [&mut *q, &mut *r] {
                server.vm.globals[time_at] = t.to_bits();
            }
            call(q, r, "colormap_palette_color", &[F((k % 18) as f32 - 1.0), F((k % 2) as f32)], &[], 3, false);
            call(q, r, "colormap_palette_color", &[F(15.0), F(((k + 1) % 2) as f32)], &[], 3, false);
        }
        // The world's bounds, from its box, then narrowed by traces.
        for mode in [1.0, 0.0, 1.0] {
            call(q, r, "world_get_min_max", &[F(mode)], &[], 0, false);
        }
        // Spawn points set up again (`spawn_relocate`): in place, sunk
        // into the floor (moved out, or put back and aborted), deep below
        // the map, each way of handling them in solids and dropping them.
        let spots: Vec<u32> = (1..q.engine.num_edicts).filter(|&e| q.vm.string(q.vm.field_int(e, classname)) == b"info_player_deathmatch").take(6).collect();
        assert!(!spots.is_empty(), "no spawn points");
        let origin_field = q.vm.progs.field("origin").unwrap().ofs;
        for (k, settings) in ["set g_spawnpoints_auto_move_out_of_solid 1; set g_spawnpoints_autodrop 0", "set g_spawnpoints_auto_move_out_of_solid 1; set g_spawnpoints_autodrop 1", "set g_spawnpoints_auto_move_out_of_solid 0; set g_spawnpoints_autodrop 0"].iter().enumerate() {
            for server in [&mut *q, &mut *r] {
                server.engine.console.add_text(settings);
                server.run_console();
            }
            for (j, &spot) in spots.iter().enumerate() {
                if q.vm.string(q.vm.field_int(spot, classname)) != b"info_player_deathmatch" {
                    continue;
                }
                let at = q.vm.field_vector(spot, origin_field);
                let to = match (j + k) % 3 {
                    0 => at,
                    1 => [at[0], at[1], at[2] - 30.0],
                    _ => [at[0], at[1], at[2] - 5000.0],
                };
                for server in [&mut *q, &mut *r] {
                    let at = server.vm.progs.global("self").unwrap().ofs as usize;
                    server.vm.globals[at] = spot;
                }
                call(q, r, "spawn_relocate", &[], &[(spot, "origin", V(to))], 0, false);
            }
        }
        // Everything standing on the world (and following it) let go.
        call(q, r, "entity_drop_entities", &[E(0)], &[], 0, false);
        for &pl in &players {
            call(q, r, "entity_drop_entities", &[E(pl)], &[(players[0], "groundentity", E(pl)), (players[0], "flags", F(512.0 + 8.0))], 0, false);
        }
        // The weapons' death messages: suicides and kills of each kind
        // (secondary, splash, bounce bits), read back as text.
        let deathtype_at = q.vm.progs.global("weapon_deathtype").unwrap().ofs as usize;
        let string_at = q.vm.progs.global("weapon_deathtypestring").unwrap().ofs as usize;
        for weapon in ["laser", "shotgun", "uzi", "grenadelauncher", "electro", "crylink", "nex", "hagar", "rocketlauncher", "hlac", "campingrifle", "fireball", "hook", "tuba", "porto"] {
            for bits in 0..8u32 {
                for req in [5.0, 6.0] {
                    let deathtype = (bits << 8) as f32 + 3.0;
                    for server in [&mut *q, &mut *r] {
                        server.vm.globals[deathtype_at] = deathtype.to_bits();
                    }
                    call(q, r, &format!("weapon_{weapon}"), &[F(req)], &[], 1, false);
                    let (a, b) = (q.vm.string(q.vm.globals[string_at] as i32).to_vec(), r.vm.string(r.vm.globals[string_at] as i32).to_vec());
                    assert_eq!(String::from_utf8_lossy(&a), String::from_utf8_lossy(&b), "weapon_{weapon}({req}), death type {deathtype}");
                }
            }
        }
        // Entities sent to the clients' CSQC: every entity as a projectile
        // and as a model, for several flags; then cases set up on the
        // first player (teleported, client animated, bouncing, on the
        // ground, team, turned, sized, coloured, music script). The bytes
        // written are compared.
        let sent = |q: &mut Server, r: &mut Server, call: &mut dyn FnMut(&mut Server, &mut Server)| {
            call(q, r);
            let bytes = [&mut *q, &mut *r].map(|server| std::mem::take(&mut server.engine.entity_message));
            assert_eq!(bytes[0], bytes[1], "the bytes sent");
        };
        let edicts = q.engine.num_edicts as u32;
        for e in 1..edicts {
            if q.engine.is_free(e) {
                continue;
            }
            for server in [&mut *q, &mut *r] {
                let at = server.vm.progs.global("self").unwrap().ofs as usize;
                server.vm.globals[at] = e;
            }
            for sf in [23.0, 255.0, 2.0] {
                sent(q, r, &mut |q, r| call(q, r, "projectile_send", &[E(1), F(sf)], &[], 1, false));
            }
            for sf in [15.0, 1.0, 8.0] {
                sent(q, r, &mut |q, r| call(q, r, "model_client_send", &[E(1), F(sf)], &[], 1, false));
            }
            for function in ["effect_model_send", "teleport_prediction_send", "trigger_push_prediction_send", "warpzone_send"] {
                sent(q, r, &mut |q, r| call(q, r, function, &[E(1), F(1.0)], &[], 1, false));
            }
            for sf in [3.0, 1.0, 2.0] {
                sent(q, r, &mut |q, r| call(q, r, "game_status_send", &[E(1), F(sf)], &[], 1, false));
            }
            sent(q, r, &mut |q, r| call(q, r, "score_info_send", &[E(1), F(1.0)], &[], 1, false));
        }
        let pl = players[0];
        for server in [&mut *q, &mut *r] {
            let at = server.vm.progs.global("self").unwrap().ofs as usize;
            server.vm.globals[at] = pl;
        }
        let now = f32::from_bits(q.vm.globals[q.vm.progs.global("time").unwrap().ofs as usize]);
        let cases: Vec<Vec<(u32, &str, A)>> = vec![
            vec![(pl, "teleport_time", F(now)), (pl, "csqcprojectile_clientanimate", F(0.0)), (pl, "csqcprojectile_sendangles", F(1.0)), (pl, "team", F(5.0))],
            vec![(pl, "teleport_time", F(now - 1.0)), (pl, "team", F(-1.0))],
            vec![(pl, "csqcprojectile_clientanimate", F(1.0)), (pl, "movetype", F(10.0)), (pl, "flags", F(512.0 + 8.0))],
            vec![(pl, "csqcprojectile_clientanimate", F(1.0)), (pl, "movetype", F(11.0)), (pl, "csqcprojectile_type", F(7.0))],
            vec![(pl, "csqcprojectile_clientanimate", F(1.0)), (pl, "movetype", F(6.0)), (pl, "csqcprojectile_sendangles", F(0.0))],
            vec![(pl, "csqcprojectile_clientanimate", F(0.0)), (pl, "csqcprojectile_sendangles", F(0.0)), (pl, "teleport_time", F(now))],
            vec![(pl, "angles", V([0.0; 3])), (pl, "solid", F(0.0)), (pl, "colormap", F(0.0)), (pl, "bgmscript", S(""))],
            vec![(pl, "angles", V([1.0, 0.0, -3.0])), (pl, "solid", F(2.0)), (pl, "mins", V([0.0; 3])), (pl, "maxs", V([0.0, 0.0, 4.0])), (pl, "colormap", F(1030.0))],
            vec![(pl, "mins", V([-1.0, 0.0, 0.0])), (pl, "maxs", V([0.0; 3])), (pl, "bgmscript", S("music")), (pl, "bgmscriptattack", F(0.33)), (pl, "bgmscriptdecay", F(1.0)), (pl, "bgmscriptsustain", F(0.5)), (pl, "bgmscriptrelease", F(2.0)), (pl, "movedir", V([3.0, 2.0, 1.0])), (pl, "lip", F(0.77))],
        ];
        let other = players[1];
        let more: Vec<Vec<(u32, &str, A)>> = vec![
            vec![(pl, "enemy", E(other)), (pl, "classname", S("trigger_push_velocity")), (pl, "spawnflags", F(2.0)), (pl, "count", F(3.0)), (pl, "speed", F(700.0)), (pl, "speed_str", S("700")), (pl, "height", F(90.0)), (pl, "velocity", V([0.0, 0.0, 5.0])), (pl, "avelocity", V([1.0, 2.0, 3.0])), (pl, "dmg", F(0.3)), (pl, "fade_time", F(1.27)), (pl, "alpha", F(0.6)), (other, "mins", V([-16.3, -16.1, -24.7])), (other, "maxs", V([16.1, 16.7, 45.3]))],
            vec![(pl, "enemy", E(other)), (pl, "classname", S("trigger_push")), (pl, "spawnflags", F(1.0)), (pl, "speed_str", S("")), (pl, "velocity", V([0.0; 3])), (pl, "avelocity", V([0.0; 3])), (pl, "angles", V([0.0; 3]))],
            vec![(pl, "enemy", E(other)), (pl, "spawnflags", F(0.0)), (pl, "speed_str", S("300")), (pl, "speed", F(300.0))],
        ];
        let more_status: Vec<Vec<(u32, &str, A)>> = vec![
            vec![(pl, "message", S("Round 2")), (pl, "target", S("red")), (pl, "target2", S("")), (pl, "target3", S("blue")), (pl, "alpha", F(0.75)), (pl, "scale", F(40.0)), (pl, "warpzone_origin", V([1.0, 2.0, 3.0])), (pl, "warpzone_targetangles", V([0.0, 90.0, 0.0]))],
            vec![(pl, "alpha", F(0.0)), (pl, "scale", F(0.01))],
        ];
        for set in more.iter().chain(&more_status) {
            for function in ["effect_model_send", "teleport_prediction_send", "trigger_push_prediction_send", "warpzone_send"] {
                sent(q, r, &mut |q, r| call(q, r, function, &[E(1), F(1.0)], set, 1, false));
            }
            for sf in [3.0, 1.0, 2.0] {
                sent(q, r, &mut |q, r| call(q, r, "game_status_send", &[E(1), F(sf)], set, 1, false));
            }
        }
        for set in &cases {
            for sf in [23.0, 255.0, 1.0] {
                sent(q, r, &mut |q, r| call(q, r, "projectile_send", &[E(1), F(sf)], set, 1, false));
            }
            for sf in [15.0, 9.0, 6.0] {
                sent(q, r, &mut |q, r| call(q, r, "model_client_send", &[E(1), F(sf)], set, 1, false));
            }
        }
        // The server's settings for a new client: all parts, some alone,
        // for a local client, with RocketMinsta running, a profile and a
        // message of the day (`\n` read as new lines).
        call(q, r, "vm_cvar_set", &[S("g_profile"), S("testing")], &[], 1, false);
        call(q, r, "vm_cvar_set", &[S("sv_motd"), S("Hello\\nthere")], &[], 1, false);
        for (rm, local) in [(0.0f32, false), (1.0, true)] {
            // The second time with RocketMinsta and every switch on.
            for server in [&mut *q, &mut *r] {
                for name in ["rm_active", "g_buttons_hookuse_swap", "client_button_atck2_busy", "g_recoil_extra", "sv_notification_type"] {
                    let at = server.vm.progs.global(name).unwrap().ofs as usize;
                    server.vm.globals[at] = rm.to_bits();
                }
            }
            let set: Vec<(u32, &str, A)> = if local { vec![(pl, "netaddress", S("local"))] } else { vec![] };
            for sf in [1023.0, 2.0, 640.0, 36.0] {
                sent(q, r, &mut |q, r| call(q, r, "client_init_send", &[E(pl), F(sf)], &set, 1, false));
            }
        }
        for server in [&mut *q, &mut *r] {
            for name in ["rm_active", "g_buttons_hookuse_swap", "client_button_atck2_busy", "g_recoil_extra", "sv_notification_type"] {
                let at = server.vm.progs.global(name).unwrap().ofs as usize;
                server.vm.globals[at] = 0;
            }
        }
        // Each player's animations set up again from its model's files.
        for &pl in &players {
            for server in [&mut *q, &mut *r] {
                let at = server.vm.progs.global("self").unwrap().ofs as usize;
                server.vm.globals[at] = pl;
            }
            call(q, r, "player_body_animation_setup", &[], &[], 1, false);
        }
        // A model with `.animinfo` (the template, unused by the players).
        for &pl in &players {
            for server in [&mut *q, &mut *r] {
                let at = server.vm.progs.global("self").unwrap().ofs as usize;
                server.vm.globals[at] = pl;
            }
            call(q, r, "player_body_animation_load", &[E(pl), S("models/player/template.md3")], &[], 1, false);
            call(q, r, "player_body_animation_load", &[E(pl), S("models/player/missing.md3")], &[], 1, false);
        }
        // The settings clients send (`sentcvar name value`), including
        // made client ids: an invalid one is made from the time, so each
        // waits for a new second, for both servers to read the same.
        let lines: &[&'static str] = &[
            "sentcvar cl_autoswitch 1", "sentcvar cl_autoswitch 0", "sentcvar cl_autoswitch abc",
            "sentcvar cl_playerdetailreduction 3", "sentcvar cl_gunalpha 0.5",
            "sentcvar cl_weaponpriority \"9 8 7 6 5 4 3 2 1\"", "sentcvar cl_weaponpriority 3", "sentcvar cl_weaponpriority2 \"4 5\"", "sentcvar cl_weaponpriority9 7",
            "sentcvar cl_autotaunt 1", "sentcvar cl_autotaunt 0",
            "sentcvar cl_voice_directional 1", "sentcvar cl_voice 0", "sentcvar cl_voice_directional 1", "sentcvar cl_voice 1", "sentcvar cl_voice_directional 0.5",
            "sentcvar cl_voice_directional_taunt_attenuation 2",
            "sentcvar cl_gunalign 13", "sentcvar cl_gunalign_force_center 1", "sentcvar cl_gunalign 2", "sentcvar cl_gunalign_force_center 0", "sentcvar cl_gunalign -3",
            "sentcvar cl_simpleitems 1", "sentcvar cl_simpleitems 0",
            "sentcvar cl_netfps 20", "sentcvar cl_netfps 200", "sentcvar cl_netfps 60", "sentcvar cl_netfps 124",
            "sentcvar cl_showweaponspawns 1", "sentcvar cl_showweaponspawns 0",
            "sentcvar _cl_rate 1000", "sentcvar _cl_rate 100000",
            "sentcvar cl_damage_screen_effects 1", "sentcvar cl_damage_screen_effects 0",
            "sentcvar cl_nopogostick 1", "sentcvar cl_nopogostick 0",
            "sentcvar voipvolume 1", "sentcvar voipvolume 0",
            "sentcvar rm_showspec 1", "sentcvar rm_showspec 0", "sentcvar rm_anonspec 1", "sentcvar rm_anonspec 0",
            "sentcvar unknown 1", "sentcvar cl_weapon 1",
            "sentcvar _cl_id 0123456789ABCDEF", "sentcvar _cl_id 0123456789abcdef", "sentcvar _cl_id \"\"", "sentcvar _cl_id FEDCBA9876543210",
        ];
        // The first player is given a connection (and so taken for a
        // person: voice chat, commands sent back, compared each time).
        for (k, &pl) in players.iter().enumerate() {
            let slot = pl as usize - 1;
            if k == 0 {
                for server in [&mut *q, &mut *r] {
                    server.engine.clients[slot].connection = Some(Box::new(crate::net::Connection::new("127.0.0.1:1".parse().unwrap(), 0.0, 15.0)));
                    server.engine.clients[slot].bot = false;
                }
            }
            for &line in lines {
                for server in [&mut *q, &mut *r] {
                    let at = server.vm.progs.global("self").unwrap().ofs as usize;
                    server.vm.globals[at] = pl;
                }
                let mut set: Vec<(u32, &str, A)> = Vec::new();
                if line.starts_with("sentcvar _cl_id") {
                    set.push((pl, "clid", S("")));
                    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
                    std::thread::sleep(std::time::Duration::from_nanos(1_000_000_000 - u64::from(now.subsec_nanos())));
                }
                call(q, r, "tokenize_console", &[S(line)], &[], 1, false);
                call(q, r, "client_cvars_parse", &[], &set, 1, false);
                if k == 0 {
                    let sent = [&mut *q, &mut *r].map(|server| std::mem::take(&mut server.engine.clients[slot].connection.as_mut().unwrap().channel.reliable));
                    assert_eq!(String::from_utf8_lossy(&sent[0]), String::from_utf8_lossy(&sent[1]), "sent to the client after {line}");
                }
            }
            if k == 0 {
                for server in [&mut *q, &mut *r] {
                    server.engine.clients[slot].connection = None;
                    server.engine.clients[slot].bot = true;
                }
            }
        }
        // The commands a client sends, as the first player given a
        // connection (and so taken for a person; what is sent back
        // compared each time), then as the second, a bot.
        let commands: &[&'static str] = &[
            "autoswitch 1", "autoswitch 0", "sentcvar cl_autoswitch 1", "sentcvar cl_gunalpha", "selectteam red", "ready", "ready",
            "maplist", "lsmaps", "lsmaps2", "records", "voice taunt", "voice taunt hello there", "say hello world", "say_team hi team",
            "say", "tell 2 hi", "tell #99 hi", "tell", "teamstatus", "cvar_changes", "menu_select x 2", "mylocation",
            "recordlistchunk 0 0", "recordlistchunk 33 0", "recordlistchunk 1", "name NNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNNN", "name Bob", "name ^1A_very_long_name_that_goes_past_the_forty_eight_limit_of_it",
            "color 4", "foo bar", "", "spectate", "join", "selectteam auto", "kill",
        ];
        for (k, &pl) in players.iter().take(2).enumerate() {
            let slot = pl as usize - 1;
            if k == 0 {
                for server in [&mut *q, &mut *r] {
                    server.engine.clients[slot].connection = Some(Box::new(crate::net::Connection::new("127.0.0.1:1".parse().unwrap(), 0.0, 15.0)));
                    server.engine.clients[slot].bot = false;
                }
            }
            for &command in commands {
                for server in [&mut *q, &mut *r] {
                    let at = server.vm.progs.global("self").unwrap().ofs as usize;
                    server.vm.globals[at] = pl;
                }
                // Not flooding (nine in a frame), tested last.
                call(q, r, "SV_ParseClientCommand", &[S(command)], &[(pl, "cmd_floodtime", F(-1.0))], 1, false);
                if k == 0 {
                    let sent = [&mut *q, &mut *r].map(|server| std::mem::take(&mut server.engine.clients[slot].connection.as_mut().unwrap().channel.reliable));
                    assert_eq!(String::from_utf8_lossy(&sent[0]), String::from_utf8_lossy(&sent[1]), "sent to the client after {command}");
                }
            }
            for _ in 0..10 {
                call(q, r, "SV_ParseClientCommand", &[S("mylocation")], &[], 1, false);
            }
            if k == 0 {
                for server in [&mut *q, &mut *r] {
                    server.engine.clients[slot].connection = None;
                    server.engine.clients[slot].bot = true;
                }
            }
        }
        // Votes, straight through `vote_cmd`: the first player given a
        // connection (what it is told compared), the second a bot, the
        // world the server's console; called, voted on, stopped, a
        // master voted, logged in and doing; refused while a timeout,
        // a vote, abusers, waits, spectators, the campaign or an
        // unconnected client, with each switch on and off.
        let (p0, p1) = (players[0], players[1]);
        let flags_at = q.vm.progs.field("flags").unwrap().ofs;
        let flags = [q.vm.field_int(p1, flags_at), r.vm.field_int(p1, flags_at)];
        for server in [&mut *q, &mut *r] {
            server.engine.clients[p0 as usize - 1].connection = Some(Box::new(crate::net::Connection::new("127.0.0.1:1".parse().unwrap(), 0.0, 15.0)));
            server.engine.clients[p0 as usize - 1].bot = false;
        }
        for name in ["sv_vote_commands", "sv_vote_override_mostrecent", "sv_vote_call", "sv_vote_master", "sv_vote_master_password", "sv_vote_change", "sv_vote_singlecount", "sv_vote_nospectators", "sv_vote_wait", "sv_vote_timeout"] {
            call(q, r, "registercvar", &[S(name), S("")], &[], 1, false);
        }
        let set_global = |q: &mut Server, r: &mut Server, name: &str, v: f32| {
            for server in [q, r] {
                let at = server.vm.progs.global(name).unwrap().ofs as usize;
                server.vm.globals[at] = v.to_bits();
            }
        };
        let steps: &[(u32, &str, &[(&str, &str)])] = &[
            (p0, "help", &[("sv_vote_commands", "testvote kick kickban gotomap chmap"), ("sv_vote_call", "1"), ("sv_vote_master", "1"), ("sv_vote_master_password", ""), ("sv_vote_change", "0"), ("sv_vote_singlecount", "0"), ("sv_vote_nospectators", "0"), ("sv_vote_wait", "120"), ("sv_vote_timeout", "30")]),
            (p0, "say vote", &[]), (p0, "vote", &[]), (p0, "vote help", &[]), (p0, "vote status", &[]), (p0, "vote stop", &[]),
            (p0, "vote yes", &[]), (p0, "vote no", &[]), (p0, "vote abstain", &[]), (p0, "vote frobnicate", &[]), (p0, "vote login x", &[]),
            (p0, "vote call", &[]), (p0, "vote call testvote 9;quit", &[]), (p0, "vote call nonsense 3", &[]),
            (p0, "vote call testvote 20", &[]), (p0, "vote status", &[]), (p1, "vote call testvote 25", &[]),
            (p0, "vote yes", &[]), (p1, "vote no", &[]), (p1, "vote no", &[]), (p1, "vote yes", &[("sv_vote_change", "1")]),
            (p1, "vote dontcare", &[("sv_vote_singlecount", "1")]), (0, "vote yes", &[]), (p1, "vote stop", &[]),
            (p0, "vote stop", &[("sv_vote_change", "0"), ("sv_vote_singlecount", "0")]),
            (p0, "vote call testvote 30", &[]), (p1, "vote call testvote 30", &[("sv_vote_call", "0")]), (0, "vote call testvote 30", &[]),
            (0, "vote status", &[]), (0, "vote stop", &[("sv_vote_call", "1")]),
            (p1, "vote master", &[]), (p1, "vote master", &[]), (p0, "vote yes", &[]), (0, "vote stop", &[]),
            (p1, "vote master", &[("sv_vote_master", "0")]), (p1, "vote do testvote 25", &[]),
            (p1, "vote login secret", &[("sv_vote_master_password", "secret")]), (p1, "vote login wrong", &[]), (p1, "vote login secret", &[]),
            (p1, "vote do", &[]), (p1, "vote do testvote 9;quit", &[]), (p1, "vote do nonsense", &[]), (p1, "vote do testvote 15", &[]), (p1, "vote do kick #99 x", &[]),
            (p1, "vote stop", &[]), (p0, "vote stop", &[]), (0, "vote do testvote 20", &[]), (0, "vote login secret", &[]),
            (p0, "vote call testvote 15", &[("sv_vote_nospectators", "1"), ("sv_vote_wait", "0")]), (p0, "vote stop", &[("sv_vote_nospectators", "0")]),
            // A bot calls, the only person decides (each vote counted, or
            // not with `sv_vote_singlecount`).
            (p1, "vote call testvote 26", &[]), (p0, "vote no", &[]), (p0, "vote status", &[]),
            (p1, "vote call testvote 27", &[]), (p0, "vote abstain", &[]), (p0, "vote yes", &[("sv_vote_change", "1")]), (0, "vote stop", &[]),
            (p1, "vote call testvote 28", &[("sv_vote_singlecount", "1")]), (p0, "vote yes", &[]), (0, "vote status", &[]), (0, "vote stop", &[("sv_vote_singlecount", "0"), ("sv_vote_change", "0")]),
            (p1, "vote call testvote 29", &[("sv_vote_singlecount", "1")]), (p0, "vote abstain", &[]), (0, "vote stop", &[("sv_vote_singlecount", "0")]),
            // Maps (the one played, other ones, none; recent ones refused
            // unless overridden) and kicks.
            (p1, "vote call gotomap ruiner", &[]), (0, "vote stop", &[]), (p1, "vote call chmap aggressor", &[]), (0, "vote stop", &[]), (p1, "vote call gotomap aggressor", &[]), (0, "vote stop", &[]),
            (p1, "vote call gotomap nosuchmap", &[]), (p1, "vote call gotomap", &[]), (p1, "vote call chmap", &[]),
            (p1, "vote call gotomap ruiner", &[("sv_vote_override_mostrecent", "1")]), (0, "vote stop", &[("sv_vote_override_mostrecent", "0")]),
            (p1, "vote call kick #1", &[]), (0, "vote stop", &[]), (p1, "vote call kick", &[]), (p1, "vote call kickban #99", &[]),
            (p1, "vote call kick #2 cheating", &[]), (0, "vote stop", &[]),
            (p1, "vote call kick #1 ~sneaky", &[]), (0, "vote stop", &[]), (p1, "vote call kick #1 bad\"quote", &[]), (0, "vote stop", &[]),
            (0, "vote call kickban #2 because", &[]), (0, "vote stop", &[]), (p0, "vote help", &[("sv_vote_master_password", "x"), ("sv_vote_call", "0")]),
            (p0, "vote help", &[("sv_vote_master_password", ""), ("sv_vote_call", "1"), ("sv_vote_master", "0")]),
        ];
        for (k, &(e, command, cvars)) in steps.iter().enumerate() {
            for &(name, value) in cvars {
                call(q, r, "vm_cvar_set", &[S(name), S(value)], &[], 1, false);
            }
            // The bot's calls at once, whatever it last called.
            let wait: &[(u32, &str, A)] = if e == p1 && command.starts_with("vote call") { &[(p1, "vote_next", F(0.0))] } else { &[] };
            call(q, r, "vote_cmd", &[S(command), E(e)], wait, 1, false);
            if k == 20 {
                // The same with a timeout on, in the campaign, as an
                // abuser and as a client not connected.
                set_global(q, r, "timeout_status", 1.0);
                call(q, r, "vote_cmd", &[S("vote call testvote 10"), E(p1)], &[], 1, false);
                set_global(q, r, "timeout_status", 0.0);
                set_global(q, r, "g_campaign", 1.0);
                call(q, r, "vote_cmd", &[S("vote status"), E(p1)], &[], 1, false);
                set_global(q, r, "g_campaign", 0.0);
                call(q, r, "vote_cmd", &[S("vote stop"), E(p1)], &[(p1, "abuser", F(1.0))], 1, false);
                call(q, r, "vote_cmd", &[S("vote call testvote 10"), E(p1)], &[], 1, false);
                call(q, r, "vote_cmd", &[S("vote status"), E(p1)], &[(p1, "abuser", F(0.0)), (p1, "flags", F(0.0))], 1, false);
                for (server, v) in [&mut *q, &mut *r].into_iter().zip(flags) {
                    server.vm.set_field_int(p1, flags_at, v);
                }
            }
            let sent = [&mut *q, &mut *r].map(|server| std::mem::take(&mut server.engine.clients[p0 as usize - 1].connection.as_mut().unwrap().channel.reliable));
            if std::env::var_os("REXUIZ_SHOW_VOTES").is_some() {
                eprintln!("{k} {e} {command}: {:?}", String::from_utf8_lossy(&sent[0]));
            }
            assert_eq!(String::from_utf8_lossy(&sent[0]), String::from_utf8_lossy(&sent[1]), "sent to the client after {command}");
        }
        for server in [&mut *q, &mut *r] {
            server.engine.clients[p0 as usize - 1].connection = None;
            server.engine.clients[p0 as usize - 1].bot = true;
        }
        // The votes' helpers on their own: names (the console's from
        // `sv_adminnick` or `hostname`), nasty commands, the words
        // parsed, the lists, a vote accepted, rejected and timed out
        // (as a master and not, sounds set and not), the note's text
        // for each vote, the clients connecting and leaving.
        // The first player a person, so that votes stay open.
        for server in [&mut *q, &mut *r] {
            server.engine.clients[p0 as usize - 1].bot = false;
        }
        call(q, r, "vote_init", &[], &[], 1, false);
        // The results told, with fractions (`vote_count` passes whole
        // numbers only).
        for (abstain, silent, least, end) in [(1.5, 2.5, 3.2, "yes"), (0.4, 0.6, 0.0, "no"), (1.5, 2.5, -1.0, "timeout"), (-0.5, -1.5, -0.5, "")] {
            call(q, r, "vote_spam", &[F(abstain), F(silent), F(least), S(end)], &[], 1, false);
        }
        call(q, r, "registercvar", &[S("sv_adminnick"), S("")], &[], 1, false);
        call(q, r, "registercvar", &[S("sv_vote_delay"), S("")], &[], 1, false);
        for nick in ["", "Admin"] {
            call(q, r, "vm_cvar_set", &[S("sv_adminnick"), S(nick)], &[], 1, false);
            for e in [0, p0, p1] {
                call(q, r, "vote_netname", &[E(e)], &[], 1, true);
            }
        }
        for text in ["testvote 20", "a;b", "a\nb", "a\rb", "g_$x", "", ";"] {
            call(q, r, "vote_check_nasty", &[S(text)], &[], 1, false);
        }
        for (text, argc) in [("vote call testvote 20", 4.0), ("vote call", 2.0), ("vote do  g_x   \"two words\"  ", 4.0), ("vote call x", 2.9), ("vote call x", 3.0)] {
            call(q, r, "tokenize_console", &[S(text)], &[], 1, false);
            call(q, r, "vote_parse", &[S(text), F(argc)], &[], 1, true);
        }
        for (cmd, list) in [("kick", "restart kick testvote"), ("kic", "kick"), ("gotomap", "chmap"), ("chmap", "gotomap x"), ("gotomap", "x"), ("", "a  b"), ("a b", "x a b y")] {
            call(q, r, "vote_command_in_list", &[S(cmd), S(list)], &[], 1, false);
        }
        call(q, r, "registercvar", &[S("sv_vote_commands"), S("")], &[], 1, false);
        call(q, r, "registercvar", &[S("sv_vote_master_commands"), S("")], &[], 1, false);
        call(q, r, "registercvar", &[S("sv_vote_only_commands"), S("")], &[], 1, false);
        call(q, r, "vm_cvar_set", &[S("sv_vote_master_commands"), S("kick")], &[], 1, false);
        call(q, r, "vm_cvar_set", &[S("sv_vote_only_commands"), S("endmatch")], &[], 1, false);
        for cmd in ["testvote", "kick", "endmatch", "quit"] {
            for tag in ["vcall", "vdo"] {
                call(q, r, "vote_allowed", &[S(cmd), S(tag)], &[], 1, false);
            }
        }
        for (k, end) in ["vote_accept", "vote_reject", "vote_timeout", "vote_accept"].into_iter().enumerate() {
            for sounds in [false, true] {
                call(q, r, "vm_cvar_set", &[S("sv_vote_call"), S("1")], &[], 1, false);
                call(q, r, "vm_cvar_set", &[S("sv_vote_wait"), S("0")], &[], 1, false);
                call(q, r, "vote_cmd", &[S(if k == 3 { "vote master" } else { "vote call testvote 21" }), E(p1)], &[(p1, "vote_next", F(0.0))], 1, false);
                for server in [&mut *q, &mut *r] {
                    for (name, text) in [("sv_announcer_extra_vote_passed", "misc/talk.wav"), ("sv_announcer_extra_vote_failed", "misc/talk.wav")] {
                        let at = server.vm.progs.global(name).unwrap().ofs as usize;
                        server.vm.globals[at] = if sounds { server.vm.alloc_string(text.as_bytes()) as u32 } else { 0 };
                    }
                }
                // The note's text for each vote, the vote under way.
                // (A note of its own: notes may be off.)
                call(q, r, "spawn", &[], &[], 1, false);
                let note = q.vm.globals[1];
                for vote in [1.0, -1.0, -2.0, 0.0] {
                    for server in [&mut *q, &mut *r] {
                        let at = server.vm.progs.global("self").unwrap().ofs as usize;
                        server.vm.globals[at] = note;
                        let at = server.vm.progs.global("other").unwrap().ofs as usize;
                        server.vm.globals[at] = p1;
                    }
                    call(q, r, "vote_note_message", &[], &[(p1, "vote_vote", F(vote))], 1, false);
                }
                call(q, r, "remove", &[E(note)], &[], 1, false);
                call(q, r, end, &[], &[], 1, false);
                for server in [&mut *q, &mut *r] {
                    let at = server.vm.progs.global("self").unwrap().ofs as usize;
                    server.vm.globals[at] = p1;
                }
                call(q, r, "vote_client_connect", &[], &[], 1, false);
                call(q, r, "vm_cvar_set", &[S("sv_vote_delay"), S("7")], &[], 1, false);
                call(q, r, "vote_client_connect", &[], &[], 1, false);
                call(q, r, "vote_cmd", &[S("vote call testvote 22"), E(p1)], &[(p1, "vote_next", F(0.0))], 1, false);
                for me in [p0, p1] {
                    for server in [&mut *q, &mut *r] {
                        let at = server.vm.progs.global("self").unwrap().ofs as usize;
                        server.vm.globals[at] = me;
                    }
                    call(q, r, "vote_client_disconnect", &[], &[], 1, false);
                }
                call(q, r, "vote_reset", &[], &[], 1, false);
                let at = q.vm.progs.global("vote_was_rejected").unwrap().ofs as usize;
                for server in [&mut *q, &mut *r] {
                    server.vm.globals[at] = 0;
                }
            }
        }
        // Votes counted with the players taken for people (a vote
        // called from the console each time): passed, failed, pending,
        // over (non-voters abstaining or not, the simple majority or
        // not), master votes alone, spectators left out or not, one
        // vote per address.
        for &pl in &players {
            for server in [&mut *q, &mut *r] {
                server.engine.clients[pl as usize - 1].bot = false;
            }
        }
        call(q, r, "registercvar", &[S("sv_vote_players_auto_abstain"), S("")], &[], 1, false);
        call(q, r, "registercvar", &[S("sv_vote_majority_factor"), S("")], &[], 1, false);
        call(q, r, "registercvar", &[S("sv_vote_simple_majority_factor"), S("")], &[], 1, false);
        call(q, r, "registercvar", &[S("sv_vote_limit_from_single_address"), S("")], &[], 1, false);
        call(q, r, "vm_cvar_set", &[S("sv_vote_singlecount"), S("1")], &[], 1, false);
        for (name, value) in [("sv_vote_master", "1"), ("sv_vote_call", "1"), ("sv_vote_wait", "0")] {
            call(q, r, "vm_cvar_set", &[S(name), S(value)], &[], 1, false);
        }
        call(q, r, "vm_cvar_set", &[S("sv_vote_majority_factor"), S("0.5")], &[], 1, false);
        type Case = (&'static [f32], bool, &'static [(&'static str, &'static str)]);
        let cases: &[Case] = &[
            (&[1.0, 1.0], false, &[]),
            (&[-1.0, 0.0], false, &[]),
            (&[1.0, 0.0], false, &[]),
            (&[1.0, 0.0], true, &[("sv_vote_simple_majority_factor", "0")]),
            (&[1.0, 0.0], true, &[("sv_vote_simple_majority_factor", "0.5")]),
            (&[1.0, -1.0], true, &[]),
            (&[-2.0, -2.0], true, &[]),
            (&[0.0, 0.0], true, &[("sv_vote_players_auto_abstain", "1")]),
            (&[0.0, 0.0], true, &[("sv_vote_players_auto_abstain", "0")]),
            (&[0.0, 0.0], true, &[("sv_vote_simple_majority_factor", "0")]),
            (&[1.0, 0.0, 0.0, -1.0], false, &[("sv_vote_majority_factor", "0.3"), ("sv_vote_simple_majority_factor", "0.6")]),
            (&[1.0, 1.0, -1.0], true, &[("sv_vote_majority_factor", "1.5"), ("sv_vote_players_auto_abstain", "0.5")]),
            (&[1.0, -2.0, 1.0], false, &[("sv_vote_limit_from_single_address", "1")]),
            (&[1.0, -2.0, 1.0], false, &[("sv_vote_limit_from_single_address", "0"), ("sv_vote_nospectators", "1")]),
            (&[0.0, -1.0], true, &[]),
        ];
        let finished_at = q.vm.progs.global("vote_finished").unwrap().ofs as usize;
        let called_at = q.vm.progs.global("vote_called").unwrap().ofs as usize;
        let time_at = q.vm.progs.global("time").unwrap().ofs as usize;
        for (k, &(votes, over, cvars)) in cases.iter().enumerate() {
            for &(name, value) in cvars {
                call(q, r, "vm_cvar_set", &[S(name), S(value)], &[], 1, false);
            }
            call(q, r, "vote_cmd", &[S(if k % 3 == 2 { "vote master" } else { "vote call testvote 30" }), E(if k % 3 == 2 { p1 } else { 0 })], &[(p1, "vote_next", F(0.0))], 1, false);
            if q.vm.globals[called_at] == 0 {
                continue;
            }
            // The last case, a spectator in no team.
            let mut set: Vec<(u32, &str, A)> = players.iter().enumerate().map(|(i, &pl)| (pl, "vote_vote", F(votes.get(i).copied().unwrap_or(0.0)))).collect();
            if k + 1 == cases.len() {
                set.extend([(p1, "classname", S("spectator")), (p1, "team", F(-1.0))]);
            }
            for server in [&mut *q, &mut *r] {
                let time = f32::from_bits(server.vm.globals[time_at]);
                server.vm.globals[finished_at] = (if over { time - 1.0 } else { time + 10.0 }).to_bits();
            }
            call(q, r, "vote_count", &[], &set, 1, false);
            if k + 1 == cases.len() {
                call(q, r, "vote_count", &[], &[(p1, "classname", S("player")), (p1, "team", F(0.0))], 1, false);
            }
            if q.vm.globals[called_at] != 0 {
                call(q, r, "vote_stop", &[E(0)], &[], 1, false);
            }
            // A master vote with one person only.
            if k == 0 {
                for server in [&mut *q, &mut *r] {
                    for &pl in &players[1..] {
                        server.engine.clients[pl as usize - 1].bot = true;
                    }
                }
                call(q, r, "vote_cmd", &[S("vote master"), E(p0)], &[], 1, false);
                for server in [&mut *q, &mut *r] {
                    for &pl in &players[1..] {
                        server.engine.clients[pl as usize - 1].bot = false;
                    }
                }
            }
        }
        call(q, r, "vm_cvar_set", &[S("sv_vote_nospectators"), S("0")], &[], 1, false);
        call(q, r, "vm_cvar_set", &[S("sv_vote_singlecount"), S("0")], &[], 1, false);
        for &pl in &players {
            for server in [&mut *q, &mut *r] {
                server.engine.clients[pl as usize - 1].bot = true;
            }
        }
        // The maps' information: forbidden and required flags with each
        // switch, recent maps, the files found and the filtered list
        // (compared, swapped there and back), maps read, checked and
        // named, cleared; the cache made again, everything freed and
        // the files searched again.
        for name in ["g_maplist_allow_hidden", "g_maplist_allow_frustrating", "_g_maplist_mostrecent"] {
            call(q, r, "registercvar", &[S(name), S("")], &[], 1, false);
        }
        for (hidden, frustrating) in [("0", "0"), ("1", "0"), ("0", "1"), ("1", "2")] {
            call(q, r, "vm_cvar_set", &[S("g_maplist_allow_hidden"), S(hidden)], &[], 1, false);
            call(q, r, "vm_cvar_set", &[S("g_maplist_allow_frustrating"), S(frustrating)], &[], 1, false);
            call(q, r, "map_info_forbidden_flags", &[], &[], 1, false);
            call(q, r, "map_info_required_flags", &[], &[], 1, false);
        }
        call(q, r, "vm_cvar_set", &[S("_g_maplist_mostrecent"), S("aggressor ruiner")], &[], 1, false);
        for map in ["aggressor", "ruin", "ruiner", ""] {
            call(q, r, "map_is_recent", &[S(map)], &[], 1, false);
        }
        call(q, r, "map_info_enumerate", &[], &[], 1, false);
        for i in 0..3 {
            call(q, r, "map_info_glob_item", &[F(i as f32)], &[], 1, true);
            call(q, r, "map_info_filter_list_lookup", &[F(i as f32)], &[], 1, false);
            call(q, r, "map_info_bsp_name_by_id", &[F(i as f32)], &[], 1, true);
            call(q, r, "map_info_get_by_id", &[F(i as f32)], &[], 1, false);
        }
        for (i, j) in [(0.0, 1.0), (1.0, 0.0), (2.0, 2.0)] {
            call(q, r, "map_info_filter_list_cmp", &[F(i), F(j), F(0.0)], &[], 1, false);
            call(q, r, "map_info_filter_list_swap", &[F(i), F(j), F(0.0)], &[], 1, false);
            call(q, r, "map_info_bsp_name_by_id", &[F(i)], &[], 1, true);
            call(q, r, "map_info_filter_list_swap", &[F(i), F(j), F(0.0)], &[], 1, false);
        }
        for map in ["aggressor", "AGGRESSOR", "aggres", "nosuchmap", ""] {
            call(q, r, "map_info_check_map", &[S(map)], &[], 1, false);
            call(q, r, "map_info_get_game_types", &[S(map)], &[], 1, false);
            call(q, r, "map_info_fix_name", &[S(map)], &[], 1, true);
        }
        for t in (-1..25).map(|t| t as f32).chain([2.5]) {
            call(q, r, "map_info_type_from_game_type", &[F(t)], &[], 1, false);
        }
        // Names: exact, any case, prefixes of one map or more, none,
        // past the last.
        let mut names: Vec<String> = Vec::new();
        for i in 0..3 {
            call(q, r, "map_info_bsp_name_by_id", &[F(i as f32)], &[], 1, false);
            let at = q.vm.globals[1] as i32;
            names.push(String::from_utf8_lossy(q.vm.string(at)).into_owned());
        }
        let mut tried: Vec<&'static str> = vec!["aggressor", "AGGRESSOR", "aggres", "a", "zzzz", "", "nosuchmap", "ruiner", "pushchess", "~"];
        for name in &names {
            tried.push(Box::leak(name.clone().into_boxed_str()));
            tried.push(Box::leak(name[..name.len().min(3)].to_string().into_boxed_str()));
        }
        // Just before the last map (its last letter one lower, then
        // `~`), the last two maps and their first letters.
        let count = f32::from_bits(q.vm.globals[q.vm.progs.global("map_info_count").unwrap().ofs as usize]);
        for i in [count - 1.0, count - 2.0] {
            call(q, r, "map_info_bsp_name_by_id", &[F(i)], &[], 1, false);
            let at = q.vm.globals[1] as i32;
            let name = String::from_utf8_lossy(q.vm.string(at)).into_owned();
            if let Some(last) = name.bytes().last().filter(|b| b.is_ascii_alphanumeric()) {
                let before = format!("{}{}~", &name[..name.len() - 1], (last - 1) as char);
                tried.push(Box::leak(before.into_boxed_str()));
            }
            tried.push(Box::leak(name[..name.len().min(2)].to_string().into_boxed_str()));
            tried.push(Box::leak(name.into_boxed_str()));
        }
        let mask_at = q.vm.progs.global("map_info_filter_mask").unwrap().ofs as usize;
        let mask = q.vm.globals[mask_at];
        for &name in &tried {
            call(q, r, "map_info_find_name", &[S(name)], &[], 1, false);
            for m in [mask, 0, 32f32.to_bits()] {
                for server in [&mut *q, &mut *r] {
                    server.vm.globals[mask_at] = m;
                }
                call(q, r, "map_info_check_map_keep_temps", &[S(name)], &[], 1, false);
            }
            for server in [&mut *q, &mut *r] {
                server.vm.globals[mask_at] = mask;
            }
        }
        call(q, r, "map_info_map_reset", &[], &[], 1, false);
        // The cache: maps kept, read back (known, unknown), kept again
        // at the same place; none with the cache off.
        for map in ["aggressor", "nosuchmap", "aggressor"] {
            call(q, r, "map_info_cache_retrieve", &[S(map)], &[], 1, false);
            call(q, r, "map_info_get_by_name", &[S(map), F(0.0), F(0.0)], &[], 1, false);
            call(q, r, "map_info_cache_store", &[], &[], 1, false);
            call(q, r, "map_info_cache_retrieve", &[S(map)], &[], 1, false);
        }
        call(q, r, "map_info_cache_destroy", &[], &[], 1, false);
        call(q, r, "map_info_cache_store", &[], &[], 1, false);
        call(q, r, "map_info_cache_retrieve", &[S("aggressor")], &[], 1, false);
        call(q, r, "map_info_cache_create", &[], &[], 1, false);
        // The list filtered several ways, then as the game had it.
        for (kind, required, forbidden, abort) in [(16.0, 0.0, 2.0, 0.0), (16.0, 4.0, 0.0, 0.0), (32.0 + 64.0, 0.0, 3.0, 1.0), (0.0, 0.0, 0.0, 0.0), (16.0, 0.0, 0.0, 0.0)] {
            call(q, r, "map_info_filter_game_type", &[F(kind), F(required), F(forbidden), F(abort)], &[], 1, false);
            call(q, r, "map_info_find_name", &[S("aggressor")], &[], 1, false);
        }
        let game = [("game_type_current", 0)].map(|(f, _)| {
            call(q, r, f, &[], &[], 1, false);
            f32::from_bits(q.vm.globals[1])
        })[0];
        call(q, r, "map_info_type_from_game_type", &[F(game)], &[], 1, false);
        let kind = f32::from_bits(q.vm.globals[1]);
        call(q, r, "map_info_required_flags", &[], &[], 1, false);
        let required = f32::from_bits(q.vm.globals[1]);
        call(q, r, "map_info_forbidden_flags", &[], &[], 1, false);
        let forbidden = f32::from_bits(q.vm.globals[1]);
        call(q, r, "map_info_filter_game_type", &[F(kind), F(required), F(forbidden), F(0.0)], &[], 1, false);
        call(q, r, "map_info_get_by_id", &[F(0.0)], &[], 1, false);
        call(q, r, "map_info_clear_temps", &[], &[], 1, false);
        call(q, r, "map_info_cache_destroy", &[], &[], 1, false);
        call(q, r, "map_info_cache_destroy", &[], &[], 1, false);
        call(q, r, "map_info_cache_create", &[], &[], 1, false);
        call(q, r, "map_info_filter_free", &[], &[], 1, false);
        call(q, r, "map_info_shutdown", &[], &[], 1, false);
        call(q, r, "map_info_shutdown", &[], &[], 1, false);
        call(q, r, "map_info_enumerate", &[], &[], 1, false);
        // A map's information read: names refused or unknown, then a
        // `.mapinfo` with every kind of line (comments, flags, types
        // with their switches, wrong and right sizes, the settings only
        // read while the map's settings load), for no game type and
        // for the types it supports, the switches off then on.
        for (map, allow) in [("", 0.0), ("a/b", 0.0), ("nosuchmap", 1.0), ("aggressor", 0.0)] {
            call(q, r, "map_info_get_by_name", &[S(map), F(allow), F(0.0)], &[], 1, false);
        }
        let mapinfo = "// a comment\n# another\n_and another\n\ntitle A test map\ndescription Made for the tests\nauthor Someone\nhas nothing\nhas weapons\nhidden\nforbidden\nfrustrating\ntype dm 30 20\ngametype ctf 300\ntype rc 20\nsize -1 -2 -3 4 5 6\nsize 1 2 3\nsize 1 2 3 4 5 6 7\nsize 9 2 3 4 5 6\nsize 1 2 3 4 5 2\nsettemp_for_type all g_balance_test_a 1\nsettemp_for_type dm g_balance_test_b 2\nsettemp_for_type tdm g_balance_test_c 3\nsettemp_for_type all sv_maxairspeed 310\nsettemp_for_type dm #include maps/test.cfg\nclientsettemp_for_type all cl_test_a 1\nclientsettemp_for_type dm cl_test_b x;y\nclientsettemp_for_type dm cl_test_c 2\nclientsettemp_for_type tdm cl_test_d 3\nrequire_dlc somedlc\nfog 0.1 1 1 1\ncdtrack 5\nunknown line\n";
        // Settings read from a file that includes itself.
        let settings = "// settings\n# more\n_and more\n\nsv_maxairspeed 300\ng_balance_health_start 120\n#include maps/test.cfg\n";
        for server in [&mut *q, &mut *r] {
            server.engine.files.overlay("data/maps/test.cfg", settings.as_bytes().to_vec());
            server.engine.files.overlay("data/maps/aggressor.mapinfo", mapinfo.as_bytes().to_vec());
        }
        let global = |server: &Server, name: &str| server.vm.progs.global(name).unwrap().ofs as usize;
        let processing = global(q, "map_info_load_map_settings_processing");
        let kinds = ["MAP_INFO_TYPE_DEATHMATCH", "MAP_INFO_TYPE_CTF", "MAP_INFO_TYPE_RACE"].map(|name| f32::from_bits(q.vm.globals[global(q, name)]));
        call(q, r, "map_info_cache_destroy", &[], &[], 1, false);
        for name in ["g_tdm_use_dm_maps", "g_cts_use_race_maps", "g_tdm_use_ctf_maps", "g_dm_use_tdm_maps", "g_kh_use_tdm_maps"] {
            call(q, r, "registercvar", &[S(name), S("0")], &[], 1, false);
        }
        for switches in ["0", "1"] {
            for name in ["g_tdm_use_dm_maps", "g_cts_use_race_maps", "g_tdm_use_ctf_maps", "g_dm_use_tdm_maps", "g_kh_use_tdm_maps"] {
                call(q, r, "vm_cvar_set", &[S(name), S(switches)], &[], 1, false);
            }
            for settings in [0.0f32, 1.0] {
                for server in [&mut *q, &mut *r] {
                    server.vm.globals[processing] = settings.to_bits();
                }
                for kind in [0.0].into_iter().chain(kinds) {
                    // Its temporary strings kept (the title, fog, … it
                    // sets are words of a line) to be compared: the
                    // result compared apart, a number.
                    call(q, r, "map_info_get_by_name", &[S("aggressor"), F(0.0), F(kind)], &[], 1, true);
                    assert_eq!(q.vm.globals[1], r.vm.globals[1], "map_info_get_by_name {kind}: result");
                }
            }
        }
        for server in [&mut *q, &mut *r] {
            server.vm.globals[processing] = 0;
        }
        call(q, r, "cvar_settemp_restore", &[], &[], 1, false);
        call(q, r, "map_info_cache_create", &[], &[], 1, false);
        // Access lists: the first entry that matches decides; a `*`
        // entry compares the previous entry's text (Rexuiz's QuakeC).
        for acl in ["", "g_a", "-g_a", "+g_a", "* -g_a", "-* g_a", "+*", "g_b g_a", "g_* g_a", "-g_a* g_a", "-g_b +g_a", "g_a* *"] {
            for name in ["g_a", "g_b", "sv_x", ""] {
                call(q, r, "map_info_matchacl", &[S(acl), S(name)], &[], 1, false);
            }
        }
        for text in ["", " ", "\"\"", "abc", " \"abc\" ", "\"a b\"", "a", " a ", "\"", "a\"", "  \"x", "x\" \" "] {
            call(q, r, "map_info_unquote", &[S(text)], &[], 1, true);
        }
        // Settings: allowed, refused (unsafe, `g_mapinfo_`, denied),
        // forced, and read from a file that includes itself until the
        // depth runs out, or from no file.
        for force in ["0", "1"] {
            call(q, r, "vm_cvar_set", &[S("g_mapinfo_settemp_force"), S(force)], &[], 1, false);
            for acl in ["+*", "-g_* *", "sv_maxairspeed"] {
                for (line, depth) in [("#include maps/test.cfg", 0.0), ("sv_maxairspeed 320", 1.0), ("g_balance_health_start 110", 1.0), ("g_profile_x 1", 1.0), ("g_mapinfo_settemp_acl x", 1.0), ("sv_x;y 1", 1.0), ("sv_maxairspeed 1;quit", 1.0), ("#include maps/test.cfg", 3.0), ("#include maps/nosuch.cfg", 1.0)] {
                    call(q, r, "map_info_parse_set_temp", &[S("aggressor"), S(acl), S(line), F(depth)], &[], 1, false);
                }
                call(q, r, "cvar_settemp_restore", &[], &[], 1, false);
            }
        }
        call(q, r, "vm_cvar_set", &[S("g_mapinfo_settemp_force"), S("0")], &[], 1, false);
        // The end of match map vote, with two people (connections, what
        // they are told compared): started; suggestions refused each way,
        // accepted, replaced past ten; the maps offered (abstaining, the
        // details); its commands outside and in the intermission; what
        // it sends (each flag, pictures); votes by impulse, counted
        // again, the top two kept, decided (a majority, the time out, a
        // single map). The map change it queues is compared, not run.
        {
            let (p0, p1) = (players[0], players[1]);
            for server in [&mut *q, &mut *r] {
                for p in [p0, p1] {
                    server.engine.clients[p as usize - 1].connection = Some(Box::new(crate::net::Connection::new("127.0.0.1:1".parse().unwrap(), 0.0, 15.0)));
                    server.engine.clients[p as usize - 1].bot = false;
                }
            }
            let set_global = |q: &mut Server, r: &mut Server, name: &str, v: u32| {
                for server in [q, r] {
                    let at = server.vm.progs.global(name).unwrap().ofs as usize;
                    server.vm.globals[at] = v;
                }
            };
            let told = |q: &mut Server, r: &mut Server, what: &str| {
                for p in [p0, p1] {
                    let bytes = [&mut *q, &mut *r].map(|server| server.engine.clients[p as usize - 1].connection.as_mut().map(|c| std::mem::take(&mut c.channel.reliable)).unwrap_or_default());
                    assert_eq!(bytes[0], bytes[1], "{what}: told to {p}");
                }
                let queued = [&mut *q, &mut *r].map(|server| server.engine.console.take_text());
                assert_eq!(queued[0], queued[1], "{what}: commands queued");
            };
            // The names of the maps listed for the vote (leaked: the calls
            // borrow them for the whole test).
            // Maps as a game lists them: no flag required (the map info
            // test above leaves frustrating ones required).
            for name in ["g_maplist_allow_hidden", "g_maplist_allow_frustrating"] {
                call(q, r, "vm_cvar_set", &[S(name), S("0")], &[], 1, false);
            }
            for name in ["map_vote_run", "map_vote_initialized"] {
                set_global(q, r, name, 0);
            }
            call(q, r, "map_vote_start", &[], &[], 1, false);
            let count = f32::from_bits(q.vm.globals[q.vm.progs.global("map_info_count").unwrap().ofs as usize]) as usize;
            assert!(count >= 8, "{count} maps listed");
            let names: Vec<&'static str> = (0..count.min(14))
                .map(|i| {
                    call(q, r, "map_info_bsp_name_by_id", &[F(i as f32)], &[], 1, true);
                    &*Box::leak(String::from_utf8_lossy(q.vm.string(q.vm.globals[1] as i32)).into_owned().into_boxed_str())
                })
                .collect();
            for (name, value) in [("g_maplist_votable", "6"), ("g_maplist_votable_suggestions", "3"), ("g_maplist_votable_abstain", "1"), ("g_maplist_votable_nodetail", "0"), ("g_maplist_votable_keeptwotime", "10"), ("g_maplist_votable_timeout", "30"), ("g_maplist_votable_override_mostrecent", "0"), ("_g_maplist_mostrecent", "ruiner")] {
                call(q, r, "vm_cvar_set", &[S(name), S(value)], &[], 1, false);
            }
            let list: &'static str = Box::leak(names[..8].join(" ").into_boxed_str());
            call(q, r, "vm_cvar_set", &[S("g_maplist"), S(list)], &[], 1, false);
            let time = f32::from_bits(q.vm.globals[q.vm.progs.global("time").unwrap().ofs as usize]);
            for round in 0..6 {
                for name in ["map_vote_run", "map_vote_initialized", "map_vote_suggestion_ptr", "map_already_changed", "map_vote_nextthink", "map_intermission_running"] {
                    set_global(q, r, name, 0);
                }
                set_global(q, r, "self", p0);
                call(q, r, "map_vote_client_command", &[S("mv_getpic")], &[], 1, false);
                call(q, r, "map_vote_start", &[], &[], 1, false);
                call(q, r, "map_vote_start", &[], &[], 1, false);
                // Suggestions: none, unknown, recent, duplicates, then
                // more than ten (random replacements).
                call(q, r, "vm_cvar_set", &[S("g_maplist_votable_suggestions"), S("0")], &[], 1, false);
                call(q, r, "map_vote_suggest", &[S("aggressor")], &[], 1, true);
                call(q, r, "vm_cvar_set", &[S("g_maplist_votable_suggestions"), S("3")], &[], 1, false);
                for m in ["", "nosuchmap", "ruiner", "aggressor", "aggressor"] {
                    call(q, r, "map_vote_suggest", &[S(m)], &[], 1, true);
                }
                call(q, r, "vm_cvar_set", &[S("g_maplist_votable_override_mostrecent"), S("1")], &[], 1, false);
                call(q, r, "map_vote_suggest", &[S("ruiner")], &[], 1, true);
                call(q, r, "vm_cvar_set", &[S("g_maplist_votable_override_mostrecent"), S("0")], &[], 1, false);
                if round == 1 {
                    for &m in &names {
                        call(q, r, "map_vote_suggest", &[S(m)], &[], 1, true);
                    }
                }
                // Round 2 without abstaining nor details, round 3 with a
                // single map and no suggestion, round 4 with abstaining and
                // more maps than offered, round 5 with two maps.
                let (abstain, detail, votable) = match round {
                    2 => ("0", "1", "12"),
                    3 => ("1", "0", "1"),
                    4 => ("1", "0", "12"),
                    5 => ("0", "0", "2"),
                    _ => ("1", "0", "6"),
                };
                for (name, value) in [("g_maplist_votable_abstain", abstain), ("g_maplist_votable_nodetail", detail), ("g_maplist_votable", votable)] {
                    call(q, r, "vm_cvar_set", &[S(name), S(value)], &[], 1, false);
                }
                if round >= 3 {
                    set_global(q, r, "map_vote_suggestion_ptr", 0);
                }
                set_global(q, r, "map_intermission_running", 1.0f32.to_bits());
                set_global(q, r, "time", (time + 1.0).to_bits());
                call(q, r, "map_vote_think", &[], &[], 1, false);
                call(q, r, "map_vote_suggest", &[S("aggressor")], &[], 1, true);
                told(q, r, "started");
                // What it sends, each flag, to each person.
                let ent_at = q.vm.progs.global("map_vote_ent").unwrap().ofs as usize;
                if q.vm.globals[ent_at] != 0 {
                    for to in [p0, p1] {
                        for sf in [1.0, 2.0, 3.0, 4.0, 7.0] {
                            sent(q, r, &mut |q, r| call(q, r, "map_vote_send", &[E(to), F(sf)], &[], 1, false));
                        }
                    }
                }
                // Its commands: pictures (one out of the list), suggestions.
                for (line, command) in [("mv_getpic 0", "mv_getpic"), ("mv_getpic 2", "mv_getpic"), ("suggestmap ruiner", "suggestmap"), ("other 1", "other")] {
                    call(q, r, "tokenize_console", &[S(line)], &[], 1, false);
                    call(q, r, "map_vote_client_command", &[S(command)], &[], 1, false);
                }
                told(q, r, "commands");
                // Votes: p0 by impulse (out of range, then a map), p1 for
                // another; the ticks every half second until it ends.
                // p1 abstains in round 4 ("don't care", the last map).
                let count = f32::from_bits(q.vm.globals[q.vm.progs.global("map_vote_count").unwrap().ofs as usize]);
                for (p, impulse) in [(p0, 0.0), (p0, 20.0), (p1, 3.0), (p0, 2.0), (p1, match round { 2 => 2.0, 4 => count, _ => 3.0 })] {
                    set_global(q, r, "self", p);
                    call(q, r, "map_vote_impulse", &[], &[(p, "impulse", F(impulse))], 1, false);
                }
                for tick in 1..80 {
                    let at = q.vm.progs.global("map_already_changed").unwrap().ofs as usize;
                    if q.vm.globals[at] != 0 {
                        break;
                    }
                    set_global(q, r, "time", (time + 1.0 + tick as f32 * 0.5).to_bits());
                    if tick == 3 {
                        set_global(q, r, "self", p0);
                        call(q, r, "map_vote_impulse", &[], &[(p0, "impulse", F(1.0))], 1, false);
                    }
                    call(q, r, "map_vote_think", &[], &[], 1, false);
                    call(q, r, "map_vote_mask", &[], &[], 1, false);
                }
                told(q, r, "decided");
            }
            for name in ["map_vote_run", "map_vote_initialized", "map_already_changed", "map_intermission_running"] {
                set_global(q, r, name, 0);
            }
            set_global(q, r, "time", time.to_bits());
            // The map list (`map.qc`): recent maps, sizes, the list made
            // (excluded maps, filtered), each way to pick the next map
            // (in order, at random, shuffled), a list longer than a cvar
            // holds saved and read back, the next map forced (`nextmap`,
            // quitting when empty or for another server), `map_goto`,
            // the map change (queued, compared, not run), the
            // intermission's screenshot and think.
            for (name, value) in [("g_maplist_mostrecent_count", "0"), ("g_maplist_shuffle", "0"), ("g_maplist_selectrandom", "0"), ("g_maplist_exclude", ""), ("quit_when_empty", "0"), ("quit_and_redirect", ""), ("nextmap", "")] {
                call(q, r, "registercvar", &[S(name), S("")], &[], 1, false);
                call(q, r, "vm_cvar_set", &[S(name), S(value)], &[], 1, false);
            }
            for count in ["0", "3"] {
                call(q, r, "vm_cvar_set", &[S("g_maplist_mostrecent_count"), S(count)], &[], 1, false);
                for &m in &names[..5] {
                    call(q, r, "map_mark_as_recent", &[S(m)], &[], 1, false);
                }
            }
            for server in [&mut *q, &mut *r] {
                server.engine.files.overlay(&format!("data/maps/{}.sizes", names[1]), b"2\n3\n".to_vec());
            }
            for players in [1.0f32, 2.0, 3.0, 4.0] {
                set_global(q, r, "player_count", players.to_bits());
                for &m in &names[..3] {
                    call(q, r, "map_has_right_size", &[S(m)], &[], 1, false);
                }
            }
            set_global(q, r, "player_count", 4.0f32.to_bits());
            let excluded: &'static str = names[2];
            for (exclude, shuffle, random) in [("", "0", "0"), (excluded, "0", "1"), ("", "1", "0"), ("", "2", "1")] {
                for (name, value) in [("g_maplist_exclude", exclude), ("g_maplist_shuffle", shuffle), ("g_maplist_selectrandom", random)] {
                    call(q, r, "vm_cvar_set", &[S(name), S(value)], &[], 1, false);
                }
                set_global(q, r, "map_list_init_done", 0);
                call(q, r, "map_list_init", &[], &[], 1, false);
                call(q, r, "map_list_get_position", &[], &[], 1, false);
                for i in 0..10 {
                    for pass in [1.0, 2.0] {
                        call(q, r, "map_check", &[F(i as f32), F(pass)], &[], 1, false);
                    }
                }
                for _ in 0..3 {
                    call(q, r, "map_list_method_iterate", &[], &[], 1, false);
                    call(q, r, "map_list_method_random", &[], &[], 1, false);
                    call(q, r, "map_list_method_shuffle", &[F(2.0)], &[], 1, false);
                    call(q, r, "map_list_next_get", &[], &[], 1, true);
                }
                call(q, r, "map_list_shuffle", &[], &[], 1, false);
                call(q, r, "map_list_filter", &[], &[], 1, false);
                call(q, r, "map_list_reset", &[], &[], 1, false);
                call(q, r, "map_list_on_restore", &[], &[], 1, false);
                call(q, r, "map_list_next_get", &[], &[], 1, true);
            }
            // A list longer than one cvar holds: saved in parts, read back.
            let long: &'static str = Box::leak((0..400).map(|i| format!("longmapname{i:04}_abcdefghijklmnopqrstuvwxyz0123")).collect::<Vec<_>>().join(" ").into_boxed_str());
            call(q, r, "vm_cvar_set", &[S("_g_maplist"), S(long)], &[], 1, false);
            call(q, r, "map_list_load", &[], &[], 1, false);
            call(q, r, "map_list_save", &[], &[], 1, false);
            call(q, r, "map_list_load", &[], &[], 1, false);
            call(q, r, "map_list_get_position", &[], &[], 1, false);
            set_global(q, r, "map_list_init_done", 0);
            call(q, r, "vm_cvar_set", &[S("_g_maplist_source"), S("changed")], &[], 1, false);
            call(q, r, "map_list_init", &[], &[], 1, false);
            // Only the game type the list was filtered for changed.
            set_global(q, r, "map_list_init_done", 0);
            call(q, r, "vm_cvar_set", &[S("_g_maplist_gametype"), S("12345")], &[], 1, false);
            call(q, r, "map_list_init", &[], &[], 1, false);
            // The next map forced, or not; the map changed through them.
            let other_map: &'static str = names[3];
            let cases: &[(&str, &str, f32, f32)] = &[("nextmap", "", 0.0, 0.0), ("nextmap", "nosuchmap", 0.0, 0.0), ("nextmap", other_map, 0.0, 0.0), ("nextmap", other_map, 1.0, 0.0), ("quit_when_empty", "1", 0.0, 4.0), ("quit_when_empty", "1", 0.0, 3.0), ("quit_and_redirect", "elsewhere:26000", 0.0, 0.0)];
            for &(name, value, rm, bots) in cases {
                call(q, r, "vm_cvar_set", &[S(name), S(value)], &[], 1, false);
                set_global(q, r, "rm_active", rm.to_bits());
                set_global(q, r, "bot_count", bots.to_bits());
                set_global(q, r, "map_already_changed", 0);
                call(q, r, "map_do_next_override", &[], &[], 1, false);
                told(q, r, name);
                call(q, r, "vm_cvar_set", &[S(name), S("")], &[], 1, false);
            }
            set_global(q, r, "bot_count", 0);
            for (m, initialized, changed) in [("nosuchmap", 0.0f32, 0.0f32), (other_map, 0.0, 0.0), (other_map, 1.0, 0.0), (other_map, 0.0, 1.0)] {
                set_global(q, r, "map_vote_initialized", initialized.to_bits());
                set_global(q, r, "map_already_changed", changed.to_bits());
                call(q, r, "map_goto", &[S(m)], &[], 1, true);
                told(q, r, "map_goto");
                call(q, r, "vm_cvar_set", &[S("nextmap"), S("")], &[], 1, false);
            }
            for changed in [1.0f32, 0.0] {
                set_global(q, r, "map_already_changed", changed.to_bits());
                call(q, r, "map_goto_next", &[], &[], 1, false);
                told(q, r, "map_goto_next");
            }
            call(q, r, "map_goto_set_index", &[F(1.0)], &[], 1, false);
            call(q, r, "map_change", &[], &[], 1, false);
            told(q, r, "map_change");
            call(q, r, "map_intermission_screenshot", &[], &[], 1, false);
            told(q, r, "screenshot");
            call(q, r, "spawn", &[], &[], 1, false);
            let e = q.vm.globals[1];
            for running in [0.0f32, 1.0] {
                set_global(q, r, "self", e);
                set_global(q, r, "map_vote_run", running.to_bits());
                call(q, r, "map_intermission_think", &[], &[], 1, false);
            }
            call(q, r, "remove", &[E(e)], &[], 1, false);
            for name in ["map_vote_initialized", "rm_active"] {
                set_global(q, r, name, 0);
            }
            for server in [&mut *q, &mut *r] {
                for p in [p0, p1] {
                    server.engine.clients[p as usize - 1].connection = None;
                    server.engine.clients[p as usize - 1].bot = true;
                }
            }
        }
        // A client's saved state at connection: parms given, never
        // saved (`parm1` the sentinel), muted, overridden by cvars (for
        // the first client only).
        for name in ["_override_parm2", "_override_parm4", "_override_parm16"] {
            call(q, r, "registercvar", &[S(name), S("")], &[], 1, false);
        }
        for (k, &pl) in players.iter().enumerate() {
            for (j, (parm1, parm2, parm3, overrides)) in [(500.0, 0.0, 2.0, false), (-(86400.0 * 366.0), 1.0, 0.0, false), (3.0, 0.0, 1.0, true)].into_iter().enumerate() {
                for server in [&mut *q, &mut *r] {
                    let at = server.vm.progs.global("self").unwrap().ofs as usize;
                    server.vm.globals[at] = if overrides { 1 } else { pl };
                    let at = server.vm.progs.global("parm1").unwrap().ofs as usize;
                    for (i, v) in [parm1, parm2, parm3, 7.0].into_iter().enumerate() {
                        server.vm.globals[at + i] = (v as f32).to_bits();
                    }
                }
                if overrides {
                    call(q, r, "vm_cvar_set", &[S("_override_parm2"), S("1")], &[], 1, false);
                    call(q, r, "vm_cvar_set", &[S("_override_parm4"), S("-4.5")], &[], 1, false);
                    call(q, r, "vm_cvar_set", &[S("_override_parm16"), S("16")], &[], 1, false);
                }
                call(q, r, "client_parms_decode", &[], &[], 1, false);
                let _ = (k, j);
            }
        }
        call(q, r, "vm_cvar_set", &[S("_override_parm2"), S("")], &[], 1, false);
        call(q, r, "vm_cvar_set", &[S("_override_parm4"), S("")], &[], 1, false);
        call(q, r, "vm_cvar_set", &[S("_override_parm16"), S("")], &[], 1, false);
        // Their other requests, as each player: set up, reloaded, reset
        // for a new life, cleared.
        for weapon in ["laser", "shotgun", "uzi", "grenadelauncher", "electro", "crylink", "nex", "hagar", "rocketlauncher", "hlac", "campingrifle", "fireball", "hook", "tuba", "porto"] {
            for &pl in &players {
                for req in [1.0, 7.0, 8.0, 9.0, 1.0] {
                    for server in [&mut *q, &mut *r] {
                        let at = server.vm.progs.global("self").unwrap().ofs as usize;
                        server.vm.globals[at] = pl;
                    }
                    call(q, r, &format!("weapon_{weapon}"), &[F(req)], &[], 1, false);
                }
            }
        }
        // Items as each client sees them (`item_customize`,
        // `item_glow_customize`): simple or full models, old or new
        // clients; then their models back. The precaches of an item's
        // model, default model and sound (`item_precache`), the empty
        // names skipped. The powerups' inits (`powerup_init`, each
        // powerup's), run twice: the second does nothing.
        let flags = q.vm.progs.field("flags").unwrap().ofs;
        let modelindex = q.vm.progs.field("modelindex").unwrap().ofs;
        let scorekeeper = q.vm.progs.field("scorekeeper").unwrap().ofs;
        let model = q.vm.progs.field("model").unwrap().ofs;
        // `clientversion` is a `var .float`: the client version's score
        // field once `client_version_basics_end` ran, written there.
        let version_ofs = q.vm.globals[q.vm.progs.global(".clientversion").unwrap().ofs as usize];
        let version_field: &'static str = Box::leak(String::from_utf8_lossy(q.vm.progs.string(q.vm.progs.fields.iter().find(|d| d.ofs == version_ofs).unwrap().name)).into_owned().into_boxed_str());
        let shown: Vec<u32> = (1..q.engine.num_edicts).filter(|&e| !q.engine.is_free(e) && q.vm.field_float(e, flags) as i32 & 256 != 0 && q.vm.field_float(e, modelindex) > 0.0).take(2).collect();
        assert_eq!(shown.len(), 2, "two items shown");
        let indexes = [q.vm.field_float(shown[0], modelindex), q.vm.field_float(shown[1], modelindex)];
        for (k, &item) in shown.iter().enumerate() {
            for &pl in &players {
                let keeper = q.vm.field_int(pl, scorekeeper) as u32;
                for (simple, version, lod1) in [(0.0, 3.0, indexes[1 - k]), (8.0, 3.0, indexes[1 - k]), (8.0, 1.0, indexes[k]), (9.0, 1.0, indexes[1 - k])] {
                    for server in [&mut *q, &mut *r] {
                        for (name, v) in [("self", item), ("other", pl)] {
                            let at = server.vm.progs.global(name).unwrap().ofs as usize;
                            server.vm.globals[at] = v;
                        }
                    }
                    let set = [
                        (pl, "client_flags", F(simple)),
                        (keeper, "clientversion", F(version)),
                        (keeper, version_field, F(version)),
                        (item, "modelindex_lod0", F(indexes[k])),
                        (item, "modelindex_lod1", F(lod1)),
                        (item, "colormod", V([0.5, 1.0, 2.0])),
                    ];
                    call(q, r, "item_customize", &[], &set, 1, false);
                    call(q, r, "item_glow_customize", &[], &set, 1, false);
                }
                call(q, r, "item_customize", &[], &[(pl, "client_flags", F(0.0)), (item, "modelindex_lod1", F(indexes[k]))], 1, false);
            }
        }
        let item_model: &'static str = Box::leak(String::from_utf8_lossy(q.vm.string(q.vm.field_int(shown[0], model))).into_owned().into_boxed_str());
        for args in [[S(item_model), S(item_model), S("weapons/hook_fire.wav")], [S(""), S(item_model), S("")], [S(item_model), S(""), S("weapons/hook_impact.wav")], [S(""), S(""), S("")]] {
            call(q, r, "item_precache", &args, &[], 1, false);
        }
        for init in ["powerup_init", "powerup_invincible_init", "powerup_strength_init", "powerup_akimbo_init", "powerup_speed_init", "powerup_invisibility_init"] {
            for _ in 0..2 {
                for server in [&mut *q, &mut *r] {
                    let at = server.vm.progs.global("self").unwrap().ofs as usize;
                    server.vm.globals[at] = players[0];
                }
                call(q, r, init, &[], &[], 1, false);
            }
        }
        // The hook set up, not forced (only its ability), forced, then
        // its ability for a player and for the whole game.
        call(q, r, "hook_init", &[F(0.0)], &[], 1, false);
        call(q, r, "hook_init", &[F(1.0)], &[], 1, false);
        call(q, r, "hook_ability_init", &[E(players[0]), S(""), F(1.0)], &[], 1, false);
        call(q, r, "hook_ability_init", &[E(0), S(""), F(1.0)], &[], 1, false);
        // The buffs' names, colours, lists (`client-server/rm/buffs.qc`)
        // and descriptions (`server/rm/buffs.qc`):
        // each buff, none, several, every one, past the last, a negative
        // and a fraction; names, old names and others; lists.
        for buff in [0.0, 1.0, 2.0, 32.0, 1024.0, 16384.0, 3.0, 2049.0, 6144.0, 32767.0, 32768.0, 65537.0, -1.0, 2.5, 0.5] {
            call(q, r, "rm_buffs_TypeToName", &[F(buff)], &[], 1, true);
            call(q, r, "rm_buffs_TypeToFullName", &[F(buff)], &[], 1, false);
            call(q, r, "rm_buffs_TypeToColor", &[F(buff)], &[], 3, false);
            call(q, r, "rm_buffs_TypeToIndex", &[F(buff)], &[], 1, false);
            call(q, r, "rm_buffs_TypeToList", &[F(buff)], &[], 1, true);
            call(q, r, "Buffs_Description", &[F(buff)], &[], 1, true);
            for (sep, factor) in [(", ", 0.0), (" ", 1.0), ("/", 0.5), ("", 2.0)] {
                call(q, r, "rm_buffs_TypeToExpandedName", &[F(buff), S(sep), F(factor)], &[], 1, true);
            }
        }
        // Random bits (`server/rm.qc`): none, one, several, all fifteen,
        // past them, a fraction; up to k of them, with and without the
        // error return.
        for bits in [0.0, 1.0, 16.0, 3.0, 2049.0, 75.0, 32767.0, 65536.0 + 3.0, 2.5] {
            for _ in 0..3 {
                call(q, r, "rm_randombit", &[F(bits)], &[], 1, false);
            }
            for (k, error) in [(0.0, 0.0), (1.0, 0.0), (2.0, 1.0), (3.0, 1.0), (20.0, 0.0), (20.0, 1.0), (-1.0, 1.0)] {
                call(q, r, "rm_randombits", &[F(bits), F(k), F(error)], &[], 1, false);
            }
        }
        for name in ["arc", "stealth", "meodp", "bash", "focus", "", "Arc", "unknown", "all", "arc "] {
            call(q, r, "rm_buffs_NameToType", &[S(name)], &[], 1, false);
            call(q, r, "rm_buffs_NameToFullName", &[S(name)], &[], 1, true);
        }
        for list in ["arc supply", "all", "bash focus nothing", "", "  medic   wrath ", "medic all", "stealth stealth"] {
            call(q, r, "rm_buffs_ParseList", &[S(list)], &[], 1, false);
        }
        // Last, clients leaving (as the engine calls it, without freeing
        // them after): the last player, with a rage-quit message set, and
        // an entity that never connected (a warning only).
        for server in [&mut *q, &mut *r] {
            server.engine.console.add_text("set g_ragequit_message \"was here\"");
            server.run_console();
        }
        for who in [*players.last().unwrap(), spots[0]] {
            for server in [&mut *q, &mut *r] {
                let at = server.vm.progs.global("self").unwrap().ofs as usize;
                server.vm.globals[at] = who;
            }
            call(q, r, "ClientDisconnect", &[], &[], 0, false);
        }
        let tested = [
            "chat_formatmessage", "item_spawnfunc_for", "weapon_ammo_item_code", "math_cross", "entity_nearest_point_on_box", "file_exists", "item_counter_field_name", "item_counter_field",
            "item_generic_pickupevalfunc", "warpzone_refsys_transform_velocity_stub", "warpzone_refsys_transform_origin_stub", "warpzone_refsys_copy_stub", "akimbo_weapon_give", "akimbo_weapon_throw",
            "entity_move_out_of_solid_with_type", "entity_move_out_of_solid_to", "entity_drop_entities", "target_location_find_nearest",
            "colormap_palette_color", "world_get_min_max", "spawn_relocate", "ClientDisconnect",
        ];
        let unused: Vec<_> = rust.vm.rules.iter().filter(|r| tested.contains(&r.rule.function) && r.rust == 0).map(|r| r.rule.function).collect();
        eprintln!("{n} calls");
        assert!(unused.is_empty(), "never ran in Rust: {unused:?}");
    }

    /// The waypoint sprites (`marker_*`) in QuakeC and in Rust: spawned
    /// for and around players, their texts, health bars, build times,
    /// moves, teams, radar icons, pings, fades, visibility to players and
    /// observers, deployed, personal, attached and carrier markers,
    /// disowned and removed; the same results and games after each call
    /// and over the frames after.
    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn rust_markers_match() {
        let (mut quakec, mut rust) = lockstep_pair("rm 1");
        let globals = compared_globals(&quakec.vm);
        /// An argument: a float, an entity, a vector, a new string, a
        /// field (its offset), the last marker made.
        #[derive(Clone, Copy)]
        enum A {
            F(f32),
            E(u32),
            V([f32; 3]),
            S(&'static str),
            Field(&'static str),
            Last,
        }
        use A::*;
        let mut last = [0u32; 2];
        let mut n = 0;
        let mut call = |quakec: &mut Server, rust: &mut Server, me: A, other: u32, function: &str, args: &[A], set: &[(A, &str, A)], frames: u32| {
            let mut out = [0u32; 2];
            for (i, server) in [&mut *quakec, &mut *rust].into_iter().enumerate() {
                let value = |server: &mut Server, a: A| -> [u32; 3] {
                    match a {
                        F(x) => [x.to_bits(), 0, 0],
                        E(e) => [e, 0, 0],
                        V(v) => v.map(f32::to_bits),
                        S(t) => [server.vm.alloc_string(t.as_bytes()) as u32, 0, 0],
                        Field(name) => [server.vm.progs.field(name).unwrap_or_else(|| panic!("no field {name}")).ofs, 0, 0],
                        Last => [last[i], 0, 0],
                    }
                };
                for &(e, field, v) in set {
                    let e = value(server, e)[0];
                    let v = value(server, v);
                    let ofs = server.vm.progs.field(field).unwrap_or_else(|| panic!("no field {field}")).ofs;
                    for k in 0..if matches!(v, _ if field == "color" || field == "origin") { 3 } else { 1 } {
                        server.vm.set_field_int(e, ofs + k, v[k as usize] as i32);
                    }
                }
                let args: Vec<[u32; 3]> = args.iter().map(|&a| value(server, a)).collect();
                let me = value(server, me)[0];
                for (name, v) in [("self", me), ("other", other)] {
                    let at = server.vm.progs.global(name).unwrap().ofs as usize;
                    server.vm.globals[at] = v;
                }
                let f = server.vm.progs.function(function).unwrap_or_else(|| panic!("no function {function}"));
                server.vm.call(f, &args, &mut server.engine).unwrap_or_else(|e| panic!("{function}: {e:#}"));
                out[i] = server.vm.globals[1];
            }
            let what = format!("step {n}, {function}");
            n += 1;
            if function.starts_with("marker_Spawn") || function.starts_with("marker_Deploy") || function.starts_with("marker_Attach") {
                last = out;
            }
            assert_eq!(out[0], out[1], "{what}: result");
            assert_same_games(quakec, rust, &globals, &what);
            for frame in 0..frames {
                quakec.frame(1.0 / 60.0).unwrap();
                rust.frame(1.0 / 60.0).unwrap();
                assert_same_games(quakec, rust, &globals, &format!("{what}, frame {frame}"));
            }
        };
        let q = &mut quakec;
        let r = &mut rust;
        call(q, r, E(0), 0, "marker_Init", &[], &[], 0);
        call(q, r, E(1), 0, "marker_Spawn", &[S("spr"), F(5.0), F(100.0), E(1), V([0.0, 0.0, 30.0]), E(0), F(0.0), E(1), Field("waypointsprite_attached"), F(1.0)], &[], 2);
        for (a, b, c) in [("a", "b", "c"), ("a", "b", "c"), ("x", "b", ""), ("", "", "")] {
            call(q, r, E(0), 0, "marker_UpdateSprites", &[Last, S(a), S(b), S(c)], &[], 0);
        }
        for (function, v) in [("marker_UpdateHealth", 50.0), ("marker_UpdateMaxHealth", 100.0), ("marker_UpdateHealth", 50.0), ("marker_UpdateHealth", 50.0), ("marker_UpdateHealth", 150.0), ("marker_UpdateHealth", -5.0), ("marker_UpdateBuildFinished", 7.0), ("marker_UpdateBuildFinished", 7.0), ("marker_UpdateHealth", 20.0), ("marker_UpdateMaxHealth", 100.0)] {
            call(q, r, E(0), 0, function, &[Last, F(v)], &[], 0);
        }
        call(q, r, E(0), 0, "marker_UpdateOrigin", &[Last, V([1.0, 2.0, 3.0])], &[], 0);
        call(q, r, E(0), 0, "marker_UpdateOrigin", &[Last, V([1.0, 2.0, 3.0])], &[], 0);
        call(q, r, E(0), 0, "marker_UpdateRule", &[Last, F(5.0)], &[], 0);
        call(q, r, E(0), 0, "marker_UpdateTeamRadar", &[Last, F(300.0), V([1.0, 0.0, 0.5])], &[], 0);
        call(q, r, E(0), 0, "marker_Ping", &[Last], &[], 0);
        call(q, r, E(0), 0, "marker_FadeOutIn", &[Last, F(10.0)], &[], 0);
        call(q, r, E(0), 0, "marker_FadeOutIn", &[Last, F(1.0)], &[], 0);
        // Seen by: its target only; team markers by side, text and colour;
        // an observer without a team.
        for (enemy, team, texts, color, who, their_team, class, other) in [
            (0u32, 0.0f32, ("a", "b", "c"), [0.0f32; 3], 1u32, 0.0f32, "player", 0u32),
            (2, 0.0, ("a", "b", "c"), [0.0; 3], 1, 0.0, "player", 1),
            (2, 0.0, ("a", "b", "c"), [0.0; 3], 1, 0.0, "player", 2),
            (0, 5.0, ("", "b", "c"), [0.0; 3], 1, 14.0, "player", 0),
            (0, 5.0, ("", "b", "c"), [1.0, 0.0, 0.0], 1, 14.0, "player", 0),
            (0, 5.0, ("a", "", ""), [1.0, 0.0, 0.0], 1, 5.0, "player", 0),
            (0, 5.0, ("a", "", "c"), [1.0, 0.0, 0.0], 1, 5.0, "player", 0),
            (0, 5.0, ("a", "b", ""), [0.0; 3], 1, 0.0, "observer", 0),
            (0, 5.0, ("a", "b", "c"), [0.0; 3], 1, -1.0, "observer", 0),
            (0, 5.0, ("a", "b", "c"), [0.0; 3], 1, 5.0, "observer", 0),
        ] {
            let set = [(Last, "enemy", E(enemy)), (Last, "team", F(team)), (Last, "target", S(texts.0)), (Last, "target2", S(texts.1)), (Last, "target3", S(texts.2)), (Last, "color", V(color)), (E(who), "team", F(their_team)), (E(who), "classname", S(class))];
            call(q, r, Last, other, "marker_visible_for_player", &[E(who)], &set, 0);
        }
        call(q, r, E(1), 0, "marker_Spawn", &[S("follow"), F(0.0), F(0.0), E(1), V([0.0, 0.0, 30.0]), E(0), F(5.0), E(2), Field("waypointsprite_deployed_fixed"), F(0.0)], &[(E(1), "classname", S("player"))], 0);
        call(q, r, Last, 0, "marker_Think", &[], &[], 30);
        call(q, r, Last, 0, "marker_Reset", &[], &[], 0);
        call(q, r, E(0), 0, "marker_Disown", &[Last, F(0.5)], &[], 60);
        call(q, r, E(0), 0, "marker_Kill", &[E(0)], &[], 0);
        call(q, r, E(0), 0, "marker_Disown", &[E(0), F(1.0)], &[], 0);
        // A player's own markers, in a team game and not.
        for teams in [0.0f32, 2.0] {
            let set = [(E(0), "team", F(0.0))];
            let at = |server: &mut Server| {
                let at = server.vm.progs.global("team_teams").unwrap().ofs as usize;
                server.vm.globals[at] = teams.to_bits();
            };
            at(q);
            at(r);
            call(q, r, E(1), 0, "marker_DeployFixed", &[S("fixed"), F(1.0), V([10.0, 10.0, 10.0])], &set, 0);
            call(q, r, E(1), 0, "marker_DeployFixed", &[S("fixed2"), F(0.0), V([10.0, 0.0, 10.0])], &[], 0);
            call(q, r, E(1), 0, "marker_DeployPersonal", &[S("personal"), V([0.0, 5.0, 0.0])], &[], 0);
            call(q, r, E(1), 0, "marker_Attach", &[S("attached"), F(0.0)], &[], 0);
            call(q, r, E(1), 0, "marker_Attach", &[S("attached2"), F(1.0)], &[], 5);
            call(q, r, E(1), 0, "marker_AttachCarrier", &[S("carrier"), E(2)], &[], 0);
            call(q, r, E(2), 0, "marker_Attach", &[S("on a carrier"), F(0.0)], &[], 0);
            call(q, r, E(1), 0, "marker_DetachCarrier", &[E(2)], &[], 0);
            call(q, r, E(1), 0, "marker_PlayerDead", &[], &[], 0);
            call(q, r, E(1), 0, "marker_ClearPersonal", &[], &[], 0);
            call(q, r, E(1), 0, "marker_ClearOwned", &[], &[], 0);
            call(q, r, E(1), 0, "marker_DeployFixed", &[S("fixed3"), F(0.0), V([1.0, 1.0, 1.0])], &[], 0);
            call(q, r, E(1), 0, "marker_DeployPersonal", &[S("personal2"), V([0.0, 0.0, 0.0])], &[], 0);
            call(q, r, E(1), 0, "marker_Attach", &[S("attached3"), F(0.0)], &[], 0);
            call(q, r, E(2), 0, "marker_AttachCarrier", &[S("carrier2"), E(1)], &[], 0);
            call(q, r, E(1), 0, "marker_PlayerGone", &[], &[], 0);
            call(q, r, E(1), 0, "marker_SpawnFixed", &[S("spawned fixed"), V([5.0, 5.0, 5.0]), E(1), Field("waypointsprite_deployed_fixed")], &[], 0);
            call(q, r, E(1), 0, "marker_SpawnFixed", &[S("spawned fixed again"), V([5.0, 5.0, 6.0]), E(1), Field("waypointsprite_deployed_fixed")], &[], 0);
            call(q, r, E(1), 0, "marker_ClearOwned", &[], &[], 180);
        }
        let unused: Vec<_> = rust.vm.rules.iter().filter(|r| r.rule.function.starts_with("marker_") && r.rule.function != "marker_SendEntity" && r.rust == 0).map(|r| r.rule.function).collect();
        let ran: u64 = rust.vm.rules.iter().filter(|r| r.rule.function.starts_with("marker_")).map(|r| r.rust).sum();
        eprintln!("{ran} marker calls in Rust");
        assert!(unused.is_empty(), "never ran in Rust: {unused:?}");
    }

    /// The players' allowed models and skins
    /// (`player_body_model_list_allowed`, `player_body_model_allowed`,
    /// `player_body_allowed_skin`, `player_body_model_check`) in QuakeC
    /// and in Rust: for allowed lists with and without folders, skins,
    /// extensions, `nexus`, blanks; in a team game or not, for each team
    /// with its own list; for model names of every such kind, the same
    /// text returned and the same games after.
    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn rust_player_models_match() {
        let (mut quakec, mut rust) = lockstep_pair("rm 1");
        let globals = compared_globals(&quakec.vm);
        let lists = [
            "",
            "carni.zym",
            "models/player/carni.zym crash.zym:1 grunt.zym:2",
            "rexus.dpm marine.zym",
            "models/player/nexus.zym:3 lurk.iqm",
            "  ",
            "a:b c",
            "crash.zym:1 crash.zym:2 models/player/crash.zym:0",
        ];
        let models = [
            "",
            "carni.zym",
            "models/player/carni.zym",
            "models/player/crash.zym",
            "crash.zym",
            "models/player/crash.md3",
            "nexus.zym",
            "models/player/nexus.dpm",
            "lurk.zym",
            "x",
            "../evil.zym",
            "models/player/grunt.zym",
            "models/player/rexus.dpm",
            "a",
        ];
        let set_string = |server: &mut Server, name: &str, text: &str| {
            let at = server.vm.progs.global(name).unwrap_or_else(|| panic!("no global {name}")).ofs as usize;
            server.vm.globals[at] = server.vm.alloc_string(text.as_bytes()) as u32;
        };
        let mut calls = 0;
        for (n, list) in lists.iter().enumerate() {
            for (teams, team) in [(0.0, 0.0), (2.0, 5.0), (2.0, 14.0), (2.0, 13.0), (2.0, 10.0), (2.0, 0.0)] {
                for server in [&mut quakec, &mut rust] {
                    set_string(server, "g_player_allowed_models", list);
                    // Red's list the next one, blue's empty (the general
                    // list then), yellow's and pink's the last ones.
                    set_string(server, "g_player_allowed_models_red", lists[(n + 1) % lists.len()]);
                    set_string(server, "g_player_allowed_models_blue", "");
                    set_string(server, "g_player_allowed_models_yellow", lists[lists.len() - 1]);
                    set_string(server, "g_player_allowed_models_pink", lists[lists.len() - 2]);
                    let at = server.vm.progs.global("team_teams").unwrap().ofs as usize;
                    server.vm.globals[at] = f32::to_bits(teams);
                    let ofs = server.vm.progs.field("team").unwrap().ofs;
                    server.vm.set_field_float(1, ofs, team);
                    let at = server.vm.progs.global("self").unwrap().ofs as usize;
                    server.vm.globals[at] = 1;
                }
                let what = format!("allowed {list:?}, teams {teams}, team {team}");
                let call = |quakec: &mut Server, rust: &mut Server, function: &str, args: &dyn Fn(&mut Server) -> Vec<[u32; 3]>, case: &str| {
                    let mut out = vec![];
                    for server in [&mut *quakec, &mut *rust] {
                        let args = args(server);
                        let f = server.vm.progs.function(function).unwrap();
                        server.vm.call(f, &args, &mut server.engine).unwrap_or_else(|e| panic!("{what}, {function}({case}): {e:#}"));
                        out.push(server.vm.globals[1]);
                    }
                    let kind = if function == "player_body_allowed_skin" { "skin" } else { "text" };
                    if kind == "skin" {
                        assert_eq!(out[0], out[1], "{what}, {function}({case})");
                    } else {
                        assert_eq!(quakec.vm.string(out[0] as i32), rust.vm.string(out[1] as i32), "{what}, {function}({case})");
                    }
                    assert_same_games(quakec, rust, &globals, &format!("{what}, {function}({case})"));
                };
                call(&mut quakec, &mut rust, "player_body_model_list_allowed", &|_| vec![], "");
                for model in models {
                    let text = |server: &mut Server| [server.vm.alloc_string(model.as_bytes()) as u32, 0, 0];
                    call(&mut quakec, &mut rust, "player_body_model_allowed", &|s| vec![text(s)], model);
                    call(&mut quakec, &mut rust, "player_body_model_check", &|s| vec![text(s)], model);
                    for skin in [0.0f32, 1.0, 2.0, 3.0] {
                        call(&mut quakec, &mut rust, "player_body_allowed_skin", &|s| vec![text(s), [skin.to_bits(), 0, 0]], &format!("{model}, {skin}"));
                    }
                    calls += 7;
                }
            }
        }
        // Players 1 and 2 asking for models and skins (their body set up
        // again, species and colours with it), in a team game and not,
        // with lists and without.
        // Two players with a body (the clients' slots, `player` class),
        // once the bots have joined.
        let players = |server: &Server| -> Vec<u32> {
            let vm = &server.vm;
            (1..server.engine.num_edicts)
                .filter(|&e| !server.engine.is_free(e) && vm.string(vm.field_int(e, vm.progs.field("classname").unwrap().ofs)) == b"player" && vm.field_int(e, vm.progs.field("body").unwrap().ofs) != 0)
                .take(2)
                .collect()
        };
        for _ in 0..1200 {
            if players(&quakec).len() == 2 {
                break;
            }
            quakec.frame(1.0 / 60.0).unwrap();
            rust.frame(1.0 / 60.0).unwrap();
        }
        assert_same_games(&quakec, &rust, &globals, "bots in");
        let with_body = players(&quakec);
        assert_eq!(with_body.len(), 2, "two players with a body");
        for (teams, list) in [(0.0, ""), (2.0, ""), (2.0, lists[2]), (0.0, lists[4])] {
            for (model, skin) in [("carni.zym", "1"), ("models/player/crash.zym", ""), ("nexus.zym", "4"), ("", "2"), ("grunt.zym", "0"), ("carni.zym", "1"), ("models/player/lurk.zym", "7"), ("x", "")] {
                for &player in &with_body {
                    for server in [&mut quakec, &mut rust] {
                        set_string(server, "g_player_allowed_models", list);
                        let at = server.vm.progs.global("team_teams").unwrap().ofs as usize;
                        server.vm.globals[at] = f32::to_bits(teams);
                        let at = server.vm.progs.global("self").unwrap().ofs as usize;
                        server.vm.globals[at] = player;
                        for (field, text) in [("playermodel", model), ("playerskin", skin)] {
                            let ofs = server.vm.progs.field(field).unwrap().ofs;
                            let v = server.vm.alloc_string(text.as_bytes());
                            server.vm.set_field_int(player, ofs, v);
                        }
                        let f = server.vm.progs.function("player_body_model_setup").unwrap();
                        server.vm.call(f, &[], &mut server.engine).unwrap_or_else(|e| panic!("model {model}, skin {skin}: {e:#}"));
                    }
                    assert_same_games(&quakec, &rust, &globals, &format!("teams {teams}, allowed {list:?}, player {player}: model {model:?}, skin {skin:?}"));
                    calls += 1;
                }
            }
        }
        for name in ["player_body_model_list_allowed", "player_body_model_allowed", "player_body_allowed_skin", "player_body_model_check", "player_body_model_setup", "player_body_setup_lod", "player_species_setup"] {
            let r = rust.vm.rules.iter().find(|r| r.rule.function == name);
            let n = r.map_or(0, |r| r.rust);
            eprintln!("{name}: {n} calls in Rust of {}, {} given up, {:?}", r.map_or(0, |r| r.calls), r.map_or(0, |r| r.invalid), r.map(|r| r.mode));
            assert!(n > 0, "{name} never ran in Rust");
        }
        eprintln!("{calls} cases");
    }

    /// Warp zones (`sv_rust_warpzones`) on `q1dm4_rex_v2` (map pack DLC,
    /// from the download cache): for each zone, its plane distances,
    /// transforms (and back), camera, an accumulator, its brush touched
    /// by a box, found from its middle, lines traced through it (with a
    /// trail), then player 1 put in it and touching it (through).
    #[test]
    #[ignore = "needs Rexuiz's data and the map pack DLC in the download cache"]
    fn rust_warpzones_keep_games_identical() {
        let map = "q1dm4_rex_v2";
        let (mut quakec, mut rust) = lockstep_pair(&format!("map {map}; rm 1"));
        let globals = compared_globals(&quakec.vm);
        let field = |vm: &Vm, name: &str| vm.progs.field(name).unwrap_or_else(|| panic!("no field {name}")).ofs;
        let global = |vm: &Vm, name: &str| vm.progs.global(name).unwrap_or_else(|| panic!("no global {name}")).ofs as usize;
        let zones: Vec<u32> = (1..quakec.engine.num_edicts)
            .filter(|&e| !quakec.engine.is_free(e) && quakec.vm.string(quakec.vm.field_int(e, field(&quakec.vm, "classname"))) == b"trigger_warpzone")
            .collect();
        assert!(!zones.is_empty(), "{map}: no warp zone");
        // Both games: fields set, then `function` called with `self` and
        // `other` as given and `args`; its results and the games compared;
        // then `frames` frames, compared.
        // `REXUIZ_TEST_TRACE` set: each step printed (to see which ran).
        let trace = std::env::var_os("REXUIZ_TEST_TRACE").is_some();
        let step = |quakec: &mut Server, rust: &mut Server, what: &str, set: &[(u32, &str, &[f32])], function: &str, (me, other): (u32, u32), args: &[[u32; 3]], frames: u32| {
            if trace {
                eprintln!("step {what}: {function}");
            }
            let mut returned = [[0u32; 3]; 2];
            for (side, server) in [&mut *quakec, &mut *rust].into_iter().enumerate() {
                for &(e, name, v) in set {
                    let ofs = field(&server.vm, name);
                    for (k, &x) in v.iter().enumerate() {
                        server.vm.set_field_float(e, ofs + k as u32, x);
                    }
                }
                let (g_self, g_other) = (global(&server.vm, "self"), global(&server.vm, "other"));
                let saved = (server.vm.globals[g_self], server.vm.globals[g_other]);
                server.vm.globals[g_self] = me;
                server.vm.globals[g_other] = other;
                let f = server.vm.progs.function(function).unwrap_or_else(|| panic!("no function {function}"));
                let value = server.vm.call(f, args, &mut server.engine).unwrap_or_else(|e| panic!("{map}, {what}: {e:#}"));
                // A vector's three words; the first only of anything else,
                // whose other two the QuakeC fills with its constants'
                // neighbours.
                let vector = server.vm.rules.iter().any(|r| r.rule.function == function && r.rule.returns == 3);
                returned[side] = if vector { value } else { [value[0], 0, 0] };
                (server.vm.globals[g_self], server.vm.globals[g_other]) = saved;
            }
            assert_eq!(returned[0], returned[1], "{map}, {what}: QuakeC returned {:?}, Rust {:?}", returned[0].map(f32::from_bits), returned[1].map(f32::from_bits));
            assert_same_games(quakec, rust, &globals, &format!("{map}, {what}"));
            for frame in 0..frames {
                quakec.frame(1.0 / 60.0).unwrap();
                rust.frame(1.0 / 60.0).unwrap();
                assert_same_games(quakec, rust, &globals, &format!("{map}, {what}, frame {frame}"));
            }
        };
        let f = |x: f32| [x.to_bits(), 0, 0];
        let e = |x: u32| [x, 0, 0];
        let v = |x: [f32; 3]| x.map(f32::to_bits);
        let vec_of = |server: &Server, n: u32, name: &str| server.vm.field_vector(n, field(&server.vm, name));
        for &wz in &zones {
            let (origin, forward) = (vec_of(&quakec, wz, "warpzone_origin"), vec_of(&quakec, wz, "warpzone_forward"));
            let (absmin, absmax) = (vec_of(&quakec, wz, "absmin"), vec_of(&quakec, wz, "absmax"));
            let middle = [0, 1, 2].map(|k| (absmin[k] + absmax[k]) * 0.5);
            let at = |d: f32| [0, 1, 2].map(|k| origin[k] + forward[k] * d);
            let pl = vec_of(&quakec, 1, "origin");
            let odd = [3.5, -2.25, 1.0];
            step(&mut quakec, &mut rust, "plane distance", &[], "warpzone_plane_dist", (0, 0), &[e(wz), v(pl)], 0);
            step(&mut quakec, &mut rust, "target plane distance", &[], "warpzone_target_plane_dist", (0, 0), &[e(wz), v(pl)], 0);
            for function in [
                "warpzone_transform_origin_real",
                "warpzone_transform_velocity_real",
                "warpzone_transform_angles",
                "warpzone_transform_vangles",
                "warpzone_untransform_origin_real",
                "warpzone_untransform_velocity",
                "warpzone_untransform_angles",
                "warpzone_untransform_vangles",
            ] {
                step(&mut quakec, &mut rust, function, &[], function, (0, 0), &[e(wz), v(odd)], 0);
                step(&mut quakec, &mut rust, function, &[], function, (0, 0), &[e(wz), v([80.0, 200.0, 30.0])], 0);
                step(&mut quakec, &mut rust, function, &[], function, (0, 0), &[e(wz), v([120.0, -45.0, 10.0])], 0);
            }
            step(&mut quakec, &mut rust, "camera", &[], "warpzone_camera_transform", (wz, 0), &[v(pl), v(odd)], 0);
            step(&mut quakec, &mut rust, "accumulator cleared", &[], "warpzone_accumulator_clear", (0, 0), &[e(1)], 0);
            step(&mut quakec, &mut rust, "accumulator, a zone", &[], "warpzone_accumulator_add", (0, 0), &[e(1), e(wz)], 0);
            step(&mut quakec, &mut rust, "accumulator, a zone again", &[], "warpzone_accumulator_add", (0, 0), &[e(1), e(wz)], 0);
            step(&mut quakec, &mut rust, "accumulator, a transform", &[], "warpzone_accumulator_add_transform", (0, 0), &[e(1), v([10.0, 20.0, 0.0]), v(odd)], 0);
            step(&mut quakec, &mut rust, "brush touched", &[], "warpzone_box_touches_brush", (0, 0), &[v(absmin), v(absmax), e(wz), e(0)], 0);
            step(&mut quakec, &mut rust, "brush missed", &[], "warpzone_box_touches_brush", (0, 0), &[v(at(200.0)), v(at(201.0)), e(wz), e(0)], 0);
            step(&mut quakec, &mut rust, "found", &[], "warpzone_find", (0, 0), &[v(middle), v(middle)], 0);
            step(&mut quakec, &mut rust, "found from a box", &[], "warpzone_find", (0, 0), &[v([middle[0] - 8.0, middle[1] - 8.0, middle[2] - 8.0]), v([middle[0] + 8.0, middle[1] + 8.0, middle[2] + 8.0])], 0);
            step(&mut quakec, &mut rust, "line through", &[], "warpzone_trace_line_real", (0, 0), &[v(at(64.0)), v(at(-64.0)), f(1.0), e(0)], 0);
            step(&mut quakec, &mut rust, "box through", &[], "warpzone_trace_box_real", (0, 0), &[v(at(64.0)), v([-16.0, -16.0, -24.0]), v([16.0, 16.0, 45.0]), v(at(-64.0)), f(1.0), e(1)], 0);
            step(&mut quakec, &mut rust, "line through, this zone only", &[], "warpzone_trace_box_trough_zone_real", (0, 0), &[v(at(64.0)), v([0.0; 3]), v([0.0; 3]), v(at(-64.0)), f(1.0), e(0), e(wz), e(0)], 0);
            let other = zones.iter().copied().find(|&z| z != wz).unwrap_or(0);
            step(&mut quakec, &mut rust, "line from inside, another zone only", &[], "warpzone_trace_box_trough_zone_real", (0, 0), &[v(middle), v([0.0; 3]), v([0.0; 3]), v(at(-64.0)), f(1.0), e(0), e(other), e(0)], 0);
            step(&mut quakec, &mut rust, "line away", &[], "warpzone_trace_line_real", (0, 0), &[v(at(64.0)), v(at(128.0)), f(1.0), e(0)], 0);
            step(&mut quakec, &mut rust, "trail through", &[], "warpzone_trail_particles", (0, 0), &[e(1), f(1.0), v(at(64.0)), v(at(64.0)), v(at(-64.0))], 0);
            step(&mut quakec, &mut rust, "trail particles", &[], "warpzone_trail_particles_trace_callback", (0, 0), &[v(at(64.0)), v(at(0.0)), v(at(-64.0))], 0);
            step(&mut quakec, &mut rust, "plane distance in front", &[], "warpzone_plane_dist", (0, 0), &[e(wz), v(at(64.0))], 0);
            // Player 1 put just in front of the zone, walking
            // (`VM_MOVETYPE_WALK`: it may be out of the game), running
            // into it, then touching it.
            step(&mut quakec, &mut rust, "a player in front", &[(1, "origin", &at(20.0)), (1, "velocity", &[-forward[0] * 300.0, -forward[1] * 300.0, -forward[2] * 300.0]), (1, "movetype", &[3.0]), (1, "solid", &[3.0]), (1, "color", &[0.5, 0.25, 1.0])], "setorigin", (0, 0), &[e(1), v(at(20.0))], 0);
            step(&mut quakec, &mut rust, "touched by the player", &[], "warpzone_touch", (wz, 1), &[], 0);
            // Its shadow (`wz_shadow`) thinking, hit (the damage passed
            // to the player), seen by player 2.
            let shadow = quakec.vm.field_int(1, field(&quakec.vm, "wz_shadow")) as u32;
            if shadow != 0 {
                // The player kept in the zone (else the shadow is removed),
                // its solidity changed for the shadow to copy.
                // The body model (the player's own, without one) copied.
                let body = quakec.vm.field_int(1, field(&quakec.vm, "body")) as u32;
                let seen_body = if body != 0 { body } else { 1 };
                step(&mut quakec, &mut rust, "shadow thinks", &[(1, "origin", &middle), (1, "solid", &[2.0]), (seen_body, "color", &[0.75, 0.5, 0.25])], "warpzone_shadow_think", (shadow, 0), &[], 0);
                if trace {
                    eprintln!(
                        "shadow {shadow} after its think: free {}, body {body}, color {:?}, solid {}, owner {}",
                        quakec.engine.is_free(shadow),
                        vec_of(&quakec, shadow, "color"),
                        quakec.vm.field_float(shadow, field(&quakec.vm, "solid")),
                        quakec.vm.field_int(shadow, field(&quakec.vm, "owner"))
                    );
                }
                // Without the player's own customizing (which hides it).
                step(&mut quakec, &mut rust, "shadow seen", &[(1, "solid", &[3.0]), (seen_body, "effects", &[16.0]), (seen_body, "alpha", &[0.5]), (seen_body, "customizeentityforclient", &[0.0])], "warpzone_shadow_customizeentity", (shadow, 2), &[], 0);
                step(&mut quakec, &mut rust, "shadow seen by its owner", &[], "warpzone_shadow_customizeentity", (shadow, 1), &[], 0);
                step(&mut quakec, &mut rust, "shadow hit", &[(shadow, "velocity", &[5.0, 5.0, 5.0])], "warpzone_shadow_event_damage", (shadow, 0), &[e(2), e(2), f(5.0), f(1.0), v(at(-30.0)), v([0.0, 0.0, 100.0])], 0);
            }
            step(&mut quakec, &mut rust, "frames with a shadow", &[], "warpzone_plane_dist", (0, 0), &[e(wz), v(pl)], 30);
            // Player 1 past the plane: through, then at once again
            // (nothing: `warpzone_teleport_finishtime`).
            step(&mut quakec, &mut rust, "a player past the plane", &[(1, "velocity", &[-forward[0] * 300.0, -forward[1] * 300.0, -forward[2] * 300.0]), (1, "movetype", &[3.0]), (1, "flags", &[513.0])], "setorigin", (0, 0), &[e(1), v(at(-4.0))], 0);
            step(&mut quakec, &mut rust, "touched past the plane", &[], "warpzone_touch", (wz, 1), &[], 0);
            step(&mut quakec, &mut rust, "touched past the plane again", &[], "warpzone_touch", (wz, 1), &[], 30);
            // Player 1 as a projectile in the zone, from a frame before.
            step(&mut quakec, &mut rust, "a projectile in the zone", &[(1, "warpzone_oldorigin", &at(64.0)), (1, "warpzone_oldvelocity", &[-forward[0] * 3840.0, -forward[1] * 3840.0, -forward[2] * 3840.0])], "setorigin", (0, 0), &[e(1), v(middle)], 0);
            step(&mut quakec, &mut rust, "projectile through", &[], "warpzone_projectile_impact_check", (1, 0), &[], 0);
            step(&mut quakec, &mut rust, "projectile out of zones", &[], "warpzone_projectile_impact_check", (1, 0), &[], 0);
            step(&mut quakec, &mut rust, "projectile stored", &[], "warpzone_projectile_store", (0, 0), &[e(1)], 0);
            step(&mut quakec, &mut rust, "origin offset", &[], "warpzone_entity_origin_offset", (0, 0), &[e(1)], 0);
            step(&mut quakec, &mut rust, "origin offset of a zone", &[], "warpzone_entity_origin_offset", (0, 0), &[e(wz)], 0);
            let view_ofs = vec_of(&quakec, 1, "view_ofs");
            step(&mut quakec, &mut rust, "origin offset, the eyes above the box", &[(1, "view_ofs", &[0.0, 0.0, 100.0])], "warpzone_entity_origin_offset", (0, 0), &[e(1)], 0);
            step(&mut quakec, &mut rust, "origin offset, the eyes below the box", &[(1, "view_ofs", &[0.0, 0.0, -100.0])], "warpzone_entity_origin_offset", (0, 0), &[e(1)], 0);
            // A small projectile (player 1 shrunk) crossing the plane in
            // its last frame; teleports from in front of the plane (into
            // the other zone: nudged out of it), walking then flying
            // through walls (`VM_MOVETYPE_NOCLIP`); through an exit
            // facing up a little.
            let (mins, maxs) = (vec_of(&quakec, 1, "mins"), vec_of(&quakec, 1, "maxs"));
            let toward = |speed: f32| [-forward[0] * speed, -forward[1] * speed, -forward[2] * speed];
            step(&mut quakec, &mut rust, "a small projectile", &[(1, "view_ofs", &view_ofs)], "setsize", (0, 0), &[e(1), v([-2.0; 3]), v([2.0; 3])], 0);
            step(&mut quakec, &mut rust, "a small projectile crossing", &[(1, "warpzone_oldorigin", &at(4.0)), (1, "warpzone_oldvelocity", &toward(600.0)), (1, "velocity", &toward(600.0))], "setorigin", (0, 0), &[e(1), v(at(-2.0))], 0);
            step(&mut quakec, &mut rust, "a small projectile through", &[], "warpzone_projectile_impact_check", (1, 0), &[], 0);
            step(&mut quakec, &mut rust, "a projectile, full size again", &[], "setsize", (0, 0), &[e(1), v(mins), v(maxs)], 0);
            step(&mut quakec, &mut rust, "teleported from in front", &[(1, "movetype", &[3.0])], "warpzone_teleport", (0, 0), &[e(wz), e(1)], 0);
            step(&mut quakec, &mut rust, "teleported from in front, back", &[], "setorigin", (0, 0), &[e(1), v(at(4.0))], 0);
            step(&mut quakec, &mut rust, "teleported from in front, flying", &[(1, "movetype", &[8.0])], "warpzone_teleport", (0, 0), &[e(wz), e(1)], 0);
            let target = quakec.vm.field_int(wz, field(&quakec.vm, "enemy")) as u32;
            let exit = vec_of(&quakec, target, "warpzone_forward");
            step(&mut quakec, &mut rust, "an exit facing up, back", &[(1, "movetype", &[3.0]), (target, "warpzone_forward", &[exit[0], exit[1], 0.5])], "setorigin", (0, 0), &[e(1), v(at(-4.0))], 0);
            step(&mut quakec, &mut rust, "through an exit facing up", &[(1, "velocity", &toward(10.0))], "warpzone_teleport", (0, 0), &[e(wz), e(1)], 0);
            step(&mut quakec, &mut rust, "the exit as it was", &[(target, "warpzone_forward", &exit)], "warpzone_plane_dist", (0, 0), &[e(wz), v(pl)], 0);
            // A box traced from inside the floor (`trace_startsolid`).
            let below = [at(20.0)[0], at(20.0)[1], at(20.0)[2] - 300.0];
            step(&mut quakec, &mut rust, "box from inside the floor", &[], "warpzone_trace_box_real", (0, 0), &[v(below), v([-8.0; 3]), v([8.0; 3]), v(at(-64.0)), f(1.0), e(0)], 0);
            step(&mut quakec, &mut rust, "trace globals saved", &[], "warpzone_save_trace_globals", (0, 0), &[], 0);
            step(&mut quakec, &mut rust, "a trace between", &[], "warpzone_trace_line_real", (0, 0), &[v(at(64.0)), v(at(-64.0)), f(1.0), e(0)], 0);
            step(&mut quakec, &mut rust, "trace globals restored", &[], "warpzone_restore_trace_globals", (0, 0), &[], 30);
            let trail = quakec.vm.progs.function("warpzone_trail_particles_trace_callback").unwrap() as u32;
            // Found around the zone (through it, in sight or not), the
            // nearest image of a point, a line's pieces seen from
            // elsewhere, the chain added to again, out of solid near the
            // floor (around its target's direction, then the fixed ones).
            step(&mut quakec, &mut rust, "radius", &[], "warpzone_find_radius_real", (0, 0), &[v(at(32.0)), f(300.0), f(0.0)], 0);
            step(&mut quakec, &mut rust, "radius in sight", &[], "warpzone_find_radius_real", (0, 0), &[v(at(32.0)), f(300.0), f(1.0)], 0);
            step(&mut quakec, &mut rust, "radius without zones", &[], "warpzone_find_radius_stub", (0, 0), &[v(at(32.0)), f(300.0), f(0.0)], 0);
            step(&mut quakec, &mut rust, "nearest origin", &[], "warpzone_find_nearest_origin_real", (0, 0), &[v(at(32.0)), v(at(-200.0)), f(0.0)], 0);
            step(&mut quakec, &mut rust, "nearest origin in sight", &[], "warpzone_find_nearest_origin_real", (0, 0), &[v(at(32.0)), v(at(-200.0)), f(1.0)], 0);
            step(&mut quakec, &mut rust, "nearest origin, straight in sight", &[], "warpzone_find_nearest_origin_real", (0, 0), &[v(at(32.0)), v(at(100.0)), f(2.0)], 0);
            step(&mut quakec, &mut rust, "nearest origin without zones", &[], "warpzone_find_nearest_origin_stub", (0, 0), &[v(at(32.0)), v(at(100.0)), f(2.0)], 0);
            step(&mut quakec, &mut rust, "nearest origin without zones, blocked", &[], "warpzone_find_nearest_origin_stub", (0, 0), &[v(at(32.0)), v(at(-2000.0)), f(2.0)], 0);
            step(&mut quakec, &mut rust, "plane and line", &[], "warpzone_plane_and_line_cross", (0, 0), &[v(origin), v(forward), v(at(64.0)), v([3.0, -2.0, 0.5])], 0);
            step(&mut quakec, &mut rust, "plane and line, along an axis", &[], "warpzone_plane_and_line_cross", (0, 0), &[v(origin), v(forward), v(at(64.0)), v([0.0, -2.0, 0.0])], 0);
            step(&mut quakec, &mut rust, "effect line", &[], "warpzone_draw_effect_triangle_real", (0, 0), &[v(at(64.0)), v(at(80.0)), v(at(-64.0)), e(trail)], 0);
            step(&mut quakec, &mut rust, "effect line without zones", &[], "warpzone_draw_effect_triangle_stub", (0, 0), &[v(at(64.0)), v(at(80.0)), v(at(-64.0)), e(trail)], 0);
            step(&mut quakec, &mut rust, "line without zones", &[], "warpzone_trace_line_trough_zone_stub", (0, 0), &[v(at(64.0)), v(at(-64.0)), f(1.0), e(0), e(0), e(trail)], 0);
            step(&mut quakec, &mut rust, "box without zones", &[], "warpzone_trace_box_trough_zone_stub", (0, 0), &[v(at(64.0)), v([-8.0; 3]), v([8.0; 3]), v(at(-64.0)), f(1.0), e(0), e(0), e(trail)], 0);
            step(&mut quakec, &mut rust, "line through zones", &[], "warpzone_trace_line_trough_zone_real", (0, 0), &[v(at(64.0)), v(at(-64.0)), f(1.0), e(0), e(0), e(0)], 0);
            step(&mut quakec, &mut rust, "velocity without zones", &[], "warpzone_transform_velocity_stub", (0, 0), &[e(wz), v(odd)], 0);
            step(&mut quakec, &mut rust, "chain added again", &[], "warpzone_chain_add", (0, 0), &[e(wz)], 0);
            let low = [at(20.0)[0], at(20.0)[1], at(20.0)[2] - 40.0];
            step(&mut quakec, &mut rust, "out of solid, fits", &[], "warpzone_move_out_of_solid", (0, 0), &[e(wz), e(1), v(at(20.0)), v([0.0, 0.0, 20.0])], 0);
            step(&mut quakec, &mut rust, "out of solid, near the floor", &[], "warpzone_move_out_of_solid", (0, 0), &[e(wz), e(1), v(low), v([0.0, 0.0, 30.0])], 0);
            step(&mut quakec, &mut rust, "out of solid, near the floor, no target", &[], "warpzone_move_out_of_solid", (0, 0), &[e(0), e(1), v(low), v([0.0, 0.0, 30.0])], 0);
            step(&mut quakec, &mut rust, "out of solid, its point in solid", &[], "warpzone_move_out_of_solid", (0, 0), &[e(wz), e(1), v(low), v([0.0, 0.0, -100.0])], 0);
            // Sent; a fall traced into the zone (through any, this one
            // only, another one only, with a callback), and without zones;
            // the shadows' damage modifiers; the reference systems made,
            // used, copied and collected; projectile touches; the zone's
            // targets, plane and set-up again; its DLC.
            step(&mut quakec, &mut rust, "sent", &[], "warpzone_send", (wz, 0), &[e(1), f(16777215.0)], 0);
            let fall: &[(u32, &str, &[f32])] = &[(1, "origin", &at(40.0)), (1, "velocity", &[-forward[0] * 600.0, -forward[1] * 600.0, 200.0]), (1, "gravity", &[1.0])];
            let other_zone = zones.iter().copied().find(|&z| z != wz).unwrap_or(0);
            step(&mut quakec, &mut rust, "fall", fall, "warpzone_trace_toss_real", (1, 0), &[e(1), e(1), f(0.05), f(100.0)], 0);
            step(&mut quakec, &mut rust, "fall, this zone", fall, "warpzone_trace_toss_trough_zone_real", (1, 0), &[e(1), e(1), f(0.05), f(100.0), e(wz), e(trail)], 0);
            step(&mut quakec, &mut rust, "fall, another zone", fall, "warpzone_trace_toss_trough_zone_real", (1, 0), &[e(1), e(1), f(0.05), f(100.0), e(other_zone), e(0)], 0);
            step(&mut quakec, &mut rust, "fall from inside", &[(1, "origin", &at(-2.0))], "warpzone_trace_toss_trough_zone_real", (1, 0), &[e(1), e(1), f(0.05), f(100.0), e(other_zone), e(0)], 0);
            step(&mut quakec, &mut rust, "fall without zones", fall, "warpzone_trace_toss_stub", (1, 0), &[e(1), e(1), f(0.05), f(100.0)], 0);
            step(&mut quakec, &mut rust, "fall without zones, a callback", fall, "warpzone_trace_toss_trough_zone_stub", (1, 0), &[e(1), e(1), f(0.05), f(100.0), e(0), e(trail)], 0);
            let classname = field(&quakec.vm, "classname");
            let shadow = (1..quakec.engine.num_edicts).find(|&n| !quakec.engine.is_free(n) && quakec.vm.string(quakec.vm.field_int(n, classname)) == b"wzshadow");
            step(&mut quakec, &mut rust, "damage mods", &[], "warpzone_damage_mods_set", (0, 0), &[e(1), e(1), f(1.0)], 0);
            if let Some(shadow) = shadow {
                step(&mut quakec, &mut rust, "damage mods, a shadow", &[], "warpzone_damage_mods_set", (0, 0), &[e(shadow), e(1), f(1.0)], 0);
            }
            step(&mut quakec, &mut rust, "refsys", &[], "warpzone_refsys_add", (0, 0), &[e(1), e(wz)], 0);
            step(&mut quakec, &mut rust, "refsys again", &[], "warpzone_refsys_add", (0, 0), &[e(1), e(0)], 0);
            for function in ["warpzone_refsys_transform_origin_real", "warpzone_refsys_transform_velocity_real", "warpzone_refsys_transform_angles_real", "warpzone_refsys_transform_origin_stub", "warpzone_refsys_transform_velocity_stub", "warpzone_refsys_transform_angles_stub"] {
                step(&mut quakec, &mut rust, function, &[], function, (0, 0), &[e(1), e(0), v(odd)], 0);
                step(&mut quakec, &mut rust, function, &[], function, (0, 0), &[e(0), e(1), v(odd)], 0);
            }
            step(&mut quakec, &mut rust, "refsys spawned the same", &[], "warpzone_refsys_spawn_same_refsys_real", (0, 0), &[e(1)], 0);
            step(&mut quakec, &mut rust, "refsys spawned, none", &[], "warpzone_refsys_spawn_same_refsys_real", (0, 0), &[e(0)], 0);
            step(&mut quakec, &mut rust, "refsys spawned without zones", &[], "warpzone_refsys_spawn_same_refsys_stub", (0, 0), &[e(1)], 0);
            step(&mut quakec, &mut rust, "refsys copied, nothing", &[], "warpzone_refsys_copy_stub", (0, 0), &[e(2), e(1)], 0);
            let refsys = quakec.vm.field_int(1, field(&quakec.vm, "WarpZone_refsys")) as u32;
            step(&mut quakec, &mut rust, "refsys kept", &[], "warpzone_refsys_gc", (refsys, 0), &[], 0);
            step(&mut quakec, &mut rust, "refsys copied", &[], "warpzone_refsys_copy_real", (0, 0), &[e(2), e(1)], 0);
            step(&mut quakec, &mut rust, "refsys collected", &[], "warpzone_refsys_gc", (refsys, 0), &[], 0);
            step(&mut quakec, &mut rust, "refsys copied, none", &[], "warpzone_refsys_copy_real", (0, 0), &[e(2), e(0)], 0);
            step(&mut quakec, &mut rust, "projectile touching a zone", &[], "warpzone_projectile_touch_handle", (1, wz), &[], 0);
            step(&mut quakec, &mut rust, "projectile touching the world", &[(1, "origin", &at(40.0))], "warpzone_projectile_touch_handle", (1, 0), &[], 0);
            let now = quakec.vm.globals[global(&quakec.vm, "time")];
            step(&mut quakec, &mut rust, "projectile touching, teleported now", &[(1, "warpzone_teleport_time", &[f32::from_bits(now)])], "warpzone_projectile_touch_handle", (1, 0), &[], 0);
            step(&mut quakec, &mut rust, "targets", &[], "warpzone_init_find_target", (wz, 0), &[], 0);
            step(&mut quakec, &mut rust, "plane", &[], "warpzone_init_update_transform", (wz, 0), &[], 0);
            step(&mut quakec, &mut rust, "set up", &[], "warpzone_init_finalize_transform", (wz, 0), &[], 0);
            step(&mut quakec, &mut rust, "DLC", &[], "warpzone_dlc_load", (wz, 0), &[], 0);
        }
        // The angle transforms under them, on their own: ordinary
        // angles, the edges of their ranges (pitch and roll at ±90, yaw
        // at ±180), whole turns and negative zeros.
        let angles: [[f32; 3]; 9] = [
            [10.0, 20.0, 30.0],
            [-90.0, 45.0, -90.0],
            [90.0, -180.0, 90.0],
            [120.0, 200.0, -100.0],
            [-120.0, -10.0, -5.0],
            [-75.0, 370.0, 720.0],
            [80.0, 0.0, -60.0],
            [-0.0, -0.0, -0.0],
            [540.0, -540.0, 180.0],
        ];
        for (i, &t) in angles.iter().enumerate() {
            let u = angles[(i + 3) % angles.len()];
            for (function, args) in [
                ("anglestransform_apply", vec![v(t), v(u)]),
                ("anglestransform_multiply", vec![v(t), v(u)]),
                ("anglestransform_invert", vec![v(t)]),
                ("anglestransform_turn_direction_fr", vec![v(t)]),
                ("anglestransform_right_divide", vec![v(t), v(u)]),
                ("anglestransform_normalize", vec![v(t), f(0.0)]),
                ("anglestransform_normalize", vec![v(t), f(1.0)]),
                ("anglestransform_cancel_roll", vec![v(t)]),
                ("anglestransform_apply_to_angles", vec![v(t), v(u)]),
                ("anglestransform_apply_to_vangles", vec![v(t), v(u)]),
                ("anglestransform_multiply_get_post_shift", vec![v(t), v(u), v(u), v(t)]),
                ("anglestransform_pre_post_shift_get_post_shift", vec![v(u), v(t), v([1.0, -2.0, 3.0])]),
            ] {
                step(&mut quakec, &mut rust, function, &[], function, (0, 0), &args, 0);
            }
        }
        // No zone (`warpzone_init`), then zones again with both in the
        // chain (`warpzone_enable`, `warpzone_chain_add`).
        step(&mut quakec, &mut rust, "init", &[], "warpzone_init", (0, 0), &[], 0);
        step(&mut quakec, &mut rust, "line without zones at all", &[], "warpzone_trace_line_real", (0, 0), &[v([0.0; 3]), v([10.0; 3]), f(1.0), e(0)], 0);
        step(&mut quakec, &mut rust, "enabled", &[], "warpzone_enable", (0, 0), &[], 0);
        for &wz in &zones {
            step(&mut quakec, &mut rust, "chain added", &[], "warpzone_chain_add", (0, 0), &[e(wz)], 0);
        }
        step(&mut quakec, &mut rust, "shut down", &[], "warpzone_shutdown", (0, 0), &[], 60);
        for (name, function) in [("Rust", "warpzone_find"), ("Rust", "warpzone_trace_box_trough_zone_real"), ("Rust", "warpzone_teleport"), ("Rust", "warpzone_shadow_think"), ("Rust", "warpzone_move_out_of_solid"), ("Rust", "warpzone_find_radius_recurse")] {
            let r = rust.vm.rules.iter().find(|r| r.rule.function == function);
            let n = r.map_or(0, |r| r.rust);
            assert!(n > 0, "{function} never ran in {name}");
        }
        eprintln!("{map}: {} warp zones", zones.len());
    }

    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn rust_doors_keep_games_identical() {
        let only = std::env::var("REXUIZ_TEST_ONLY").ok();
        for map in ["ruiner", "reslimed", "accident", "dum2m1_beta"] {
            if only.as_deref().is_some_and(|o| !o.split(',').any(|w| map.contains(w))) {
                continue;
            }
            let (mut quakec, mut rust) = lockstep_pair(&format!("map {map}; rm 1"));
            let globals = compared_globals(&quakec.vm);
            let field = |vm: &Vm, name: &str| vm.progs.field(name).unwrap_or_else(|| panic!("no field {name}")).ofs;
            let global = |vm: &Vm, name: &str| vm.progs.global(name).unwrap_or_else(|| panic!("no global {name}")).ofs as usize;
            let doors: Vec<u32> = (1..quakec.engine.num_edicts)
                .filter(|&e| !quakec.engine.is_free(e) && matches!(quakec.vm.string(quakec.vm.field_int(e, field(&quakec.vm, "classname"))), b"door" | b"door_rotating"))
                .collect();
            assert!(!doors.is_empty(), "{map}: no door");
            // Both games: fields set, then `function` called with `self`,
            // `other` and `activator` as given and `args`; then `frames`
            // frames; compared.
            let step = |quakec: &mut Server, rust: &mut Server, what: &str, set: &[(u32, &str, f32)], function: &str, (me, other, activator): (u32, u32, u32), args: &[[u32; 3]], frames: u32| {
                for server in [&mut *quakec, &mut *rust] {
                    for &(e, name, v) in set {
                        let ofs = field(&server.vm, name);
                        server.vm.set_field_float(e, ofs, v);
                    }
                    let (g_self, g_other, g_activator) = (global(&server.vm, "self"), global(&server.vm, "other"), global(&server.vm, "activator"));
                    let saved = (server.vm.globals[g_self], server.vm.globals[g_other]);
                    server.vm.globals[g_self] = me;
                    server.vm.globals[g_other] = other;
                    server.vm.globals[g_activator] = activator;
                    let f = server.vm.progs.function(function).unwrap_or_else(|| panic!("no function {function}"));
                    server.vm.call(f, args, &mut server.engine).unwrap_or_else(|e| panic!("{map}, {what}: {e:#}"));
                    (server.vm.globals[g_self], server.vm.globals[g_other]) = saved;
                }
                assert_same_games(quakec, rust, &globals, &format!("{map}, {what}"));
                for frame in 0..frames {
                    quakec.frame(1.0 / 60.0).unwrap();
                    rust.frame(1.0 / 60.0).unwrap();
                    assert_same_games(quakec, rust, &globals, &format!("{map}, {what}, frame {frame}"));
                }
            };
            let f = |x: f32| [x.to_bits(), 0, 0];
            let e = |x: u32| [x, 0, 0];
            // Secret doors (class `door` too, but used as secret doors):
            // reset; used (back, aside, its wait, aside back, forward);
            // used while moving (nothing); touched by player 1 with a
            // message, again at once, by the world; blocked twice; shot
            // open with `SECRET_OPEN_ONCE | SECRET_1ST_LEFT`; reset; used
            // first down (`SECRET_1ST_DOWN`) with its width measured
            // again; done when shootable.
            let secret_use = quakec.vm.progs.function("func_door_secret_use").expect("func_door_secret_use");
            let uses = |server: &Server, door: u32| server.vm.field_int(door, field(&server.vm, "use")) as usize == secret_use;
            let secrets: Vec<u32> = doors.iter().copied().filter(|&d| uses(&quakec, d)).collect();
            for &door in &secrets {
                step(&mut quakec, &mut rust, "secret, reset", &[], "func_secret_reset", (door, 0, 0), &[], 1);
                step(&mut quakec, &mut rust, "secret, used", &[(door, "wait", 1.0)], "func_door_secret_use", (door, 0, 1), &[], 30);
                step(&mut quakec, &mut rust, "secret, used moving", &[], "func_door_secret_use", (door, 0, 1), &[], 900);
                for server in [&mut quakec, &mut rust] {
                    let ofs = field(&server.vm, "message");
                    let text = server.vm.progs.string_constant_value(b"door").expect("a string");
                    server.vm.set_field_int(door, ofs, text as i32);
                }
                step(&mut quakec, &mut rust, "secret, touched", &[(door, "attack_finished_single", 0.0)], "func_secret_touch", (door, 1, 0), &[], 1);
                step(&mut quakec, &mut rust, "secret, touched again", &[], "func_secret_touch", (door, 1, 0), &[], 1);
                step(&mut quakec, &mut rust, "secret, touched by the world", &[(door, "attack_finished_single", 0.0)], "func_secret_touch", (door, 0, 0), &[], 1);
                step(&mut quakec, &mut rust, "secret, blocked", &[(door, "attack_finished_single", 0.0)], "func_secret_blocked", (door, 2, 0), &[], 1);
                step(&mut quakec, &mut rust, "secret, blocked again", &[], "func_secret_blocked", (door, 2, 0), &[], 1);
                step(&mut quakec, &mut rust, "secret, shot, open once, left", &[(door, "spawnflags", 19.0), (door, "t_width", 0.0), (door, "t_length", 0.0)], "func_door_secret_event_damage", (door, 0, 0), &[e(1), e(1), f(10.0), f(1.0), [0; 3], [0; 3]], 900);
                step(&mut quakec, &mut rust, "secret, reset open", &[], "func_secret_reset", (door, 0, 0), &[], 1);
                step(&mut quakec, &mut rust, "secret, used, first down", &[(door, "spawnflags", 4.0), (door, "t_width", 0.0)], "func_door_secret_use", (door, 0, 1), &[], 900);
                step(&mut quakec, &mut rust, "secret, done, shootable", &[(door, "spawnflags", 16.0), (door, "health", 1.0), (door, "takedamage", 0.0)], "func_door_secret_done", (door, 0, 0), &[], 1);
                step(&mut quakec, &mut rust, "secret, reset at last", &[(door, "spawnflags", 0.0)], "func_secret_reset", (door, 0, 0), &[], 1);
            }
            let doors: Vec<u32> = doors.into_iter().filter(|d| !secrets.contains(d)).collect();
            eprintln!("{map}: {} secret doors", secrets.len());
            for &door in &doors {
                // A rotating door: reset (closed), then its start-open swap
                // and back.
                if quakec.vm.string(quakec.vm.field_int(door, field(&quakec.vm, "classname"))) == b"door_rotating" {
                    step(&mut quakec, &mut rust, "rotating, reset", &[], "func_door_rotating_reset", (door, 0, 0), &[], 1);
                    step(&mut quakec, &mut rust, "rotating, start open", &[], "func_door_rotating_init_startopen", (door, 0, 0), &[], 1);
                    step(&mut quakec, &mut rust, "rotating, start open again", &[], "func_door_rotating_init_startopen", (door, 0, 0), &[], 1);
                    step(&mut quakec, &mut rust, "rotating, opened the other way", &[(door, "lip", 666.0)], "func_door_rotating_hit_bottom", (door, 0, 0), &[], 1);
                    step(&mut quakec, &mut rust, "rotating, reset again", &[], "func_door_rotating_reset", (door, 0, 0), &[], 1);
                }
                // Used: the chain goes up, waits (`wait`, 3 s here), comes
                // down.
                step(&mut quakec, &mut rust, "used", &[(door, "wait", 3.0)], "func_door_use", (door, 0, 1), &[], 420);
                // Used twice going up (nothing more), then at the top (its
                // wait again).
                step(&mut quakec, &mut rust, "used going up", &[], "func_door_use", (door, 0, 1), &[], 10);
                step(&mut quakec, &mut rust, "used again going up", &[], "func_door_use", (door, 0, 1), &[], 120);
                step(&mut quakec, &mut rust, "used at the top", &[], "func_door_use", (door, 0, 1), &[], 420);
                // Toggled: up and staying, then down.
                step(&mut quakec, &mut rust, "toggled up", &[(door, "spawnflags", 32.0)], "func_door_use", (door, 0, 1), &[], 180);
                step(&mut quakec, &mut rust, "toggled down", &[], "func_door_use", (door, 0, 1), &[], 180);
                step(&mut quakec, &mut rust, "toggle off", &[(door, "spawnflags", 0.0)], "func_door_hit_bottom", (door, 0, 0), &[], 1);
                // Touched by a player, with a message, at the bottom; again
                // at once (not shown twice in 2 s); by a non-creature.
                let owner = quakec.vm.field_int(door, field(&quakec.vm, "owner")) as u32;
                for server in [&mut quakec, &mut rust] {
                    let ofs = field(&server.vm, "message");
                    let text = server.vm.progs.string_constant_value(b"door").expect("a string");
                    server.vm.set_field_int(owner, ofs, text as i32);
                }
                step(&mut quakec, &mut rust, "touched", &[(owner, "dmg", 0.0), (owner, "attack_finished_single", 0.0)], "func_door_touch", (door, 1, 0), &[], 1);
                step(&mut quakec, &mut rust, "touched again", &[], "func_door_touch", (door, 1, 0), &[], 1);
                step(&mut quakec, &mut rust, "touched by the world", &[], "func_door_touch", (door, 0, 0), &[], 1);
                // Its touch field touched (the door stands in for it: the
                // field only reads its `owner`): by player 1, by the world,
                // by player 1 when only players may and it is one.
                step(&mut quakec, &mut rust, "trigger field touched", &[], "func_door_trigger_touch", (door, 1, 0), &[], 420);
                step(&mut quakec, &mut rust, "trigger field touched by the world", &[], "func_door_trigger_touch", (door, 0, 0), &[], 1);
                step(&mut quakec, &mut rust, "trigger field touched, players only", &[(owner, "spawnflags", 128.0)], "func_door_trigger_touch", (door, 1, 0), &[], 420);
                step(&mut quakec, &mut rust, "trigger field, flags back", &[(owner, "spawnflags", 0.0)], "func_door_hit_bottom", (door, 0, 0), &[], 1);
                // Shot: health lost, then open at 0 (its health back).
                step(&mut quakec, &mut rust, "shot", &[(door, "health", 30.0), (door, "max_health", 30.0), (owner, "max_health", 30.0)], "func_door_damage", (door, 0, 0), &[e(1), e(1), f(10.0), f(1.0), [0; 3], [0; 3]], 1);
                step(&mut quakec, &mut rust, "shot open", &[], "func_door_damage", (door, 0, 0), &[e(1), e(1), f(25.0), f(1.0), [0; 3], [0; 3]], 420);
                // Blocked by player 2: going up, it goes back down; one that
                // hurts hurts instead (and a dead player more).
                step(&mut quakec, &mut rust, "blocked, going up", &[(door, "max_health", 0.0), (owner, "max_health", 0.0)], "func_door_use", (door, 0, 1), &[], 5);
                step(&mut quakec, &mut rust, "blocked", &[], "func_door_blocked", (door, 2, 0), &[], 30);
                step(&mut quakec, &mut rust, "blocked, hurting", &[(door, "dmg", 5.0), (2, "takedamage", 1.0)], "func_door_blocked", (door, 2, 0), &[], 1);
                step(&mut quakec, &mut rust, "blocked, a corpse", &[(2, "deadflag", 1.0)], "func_door_blocked", (door, 2, 0), &[], 1);
                step(&mut quakec, &mut rust, "blocked, back", &[(door, "dmg", 0.0), (2, "deadflag", 0.0), (2, "health", 150.0)], "func_door_go_down", (door, 0, 0), &[], 420);
            }
            // Buttons: pressed (in, its wait, out), pressed by touch, shot,
            // reset.
            let class_of = |server: &Server, name: &[u8]| -> Vec<u32> {
                let cls = field(&server.vm, "classname");
                (1..server.engine.num_edicts).filter(|&e| !server.engine.is_free(e) && server.vm.string(server.vm.field_int(e, cls)) == name).collect()
            };
            for button in class_of(&quakec, b"func_button") {
                step(&mut quakec, &mut rust, "button used", &[(button, "wait", 1.0)], "func_button_use", (button, 0, 1), &[], 240);
                step(&mut quakec, &mut rust, "button used, in", &[], "func_button_use", (button, 0, 1), &[], 20);
                step(&mut quakec, &mut rust, "button used, at the end", &[], "func_button_use", (button, 0, 1), &[], 240);
                step(&mut quakec, &mut rust, "button touched", &[(1, "velocity_x", 0.0)], "func_button_touch", (button, 1, 0), &[], 240);
                step(&mut quakec, &mut rust, "button touched by the world", &[], "func_button_touch", (button, 0, 0), &[], 1);
                step(&mut quakec, &mut rust, "button shot", &[(button, "health", 10.0), (button, "max_health", 10.0)], "func_button_damage", (button, 0, 0), &[e(1), e(1), f(4.0), f(1.0), [0; 3], [0; 3]], 1);
                step(&mut quakec, &mut rust, "button shot in", &[], "func_button_damage", (button, 0, 0), &[e(1), e(1), f(20.0), f(1.0), [0; 3], [0; 3]], 240);
                step(&mut quakec, &mut rust, "button reset", &[(button, "max_health", 0.0), (button, "health", 0.0)], "func_button_reset", (button, 0, 0), &[], 1);
            }
            // Platforms: stepped on (up, 3 s, down), stepped on at the top,
            // used, crushing player 2, reset.
            for plat in class_of(&quakec, b"plat") {
                let trigger = quakec.vm.field_int(plat, field(&quakec.vm, "enemy")) as u32;
                if trigger != 0 {
                    step(&mut quakec, &mut rust, "plat stepped on", &[(trigger, "wait", 0.0), (1, "health", 150.0)], "func_plat_center_touch", (trigger, 1, 0), &[], 120);
                    step(&mut quakec, &mut rust, "plat stepped on, up", &[], "func_plat_center_touch", (trigger, 1, 0), &[], 400);
                    step(&mut quakec, &mut rust, "plat stepped on by the dead", &[(1, "health", -5.0)], "func_plat_center_touch", (trigger, 1, 0), &[], 1);
                    step(&mut quakec, &mut rust, "plat stepped on, reversible", &[(1, "health", 150.0), (trigger, "wait", -1.0)], "func_plat_center_touch", (trigger, 1, 0), &[], 1);
                }
                step(&mut quakec, &mut rust, "plat reset", &[(trigger, "wait", 0.0)], "func_plat_reset", (plat, 0, 0), &[], 1);
                step(&mut quakec, &mut rust, "plat up", &[], "func_plat_go_up", (plat, 0, 0), &[], 30);
                step(&mut quakec, &mut rust, "plat crushing, going up", &[(2, "takedamage", 1.0), (plat, "dmg", 2.0)], "func_plat_crush", (plat, 2, 0), &[], 30);
                step(&mut quakec, &mut rust, "plat crushing, going down", &[(2, "deadflag", 1.0)], "func_plat_crush", (plat, 2, 0), &[], 1);
                step(&mut quakec, &mut rust, "plat crushing, killing", &[(2, "deadflag", 0.0), (2, "health", 150.0), (plat, "spawnflags", 4.0)], "func_plat_crush", (plat, 2, 0), &[], 1);
                step(&mut quakec, &mut rust, "plat crushing, still", &[(plat, "spawnflags", 0.0), (plat, "dmg", 0.0), (plat, "state", 1.0)], "func_plat_crush", (plat, 2, 0), &[], 1);
                step(&mut quakec, &mut rust, "plat used", &[(plat, "state", 4.0)], "func_plat_use", (plat, 0, 0), &[], 400);
                step(&mut quakec, &mut rust, "plat used, not up", &[], "func_plat_use", (plat, 0, 0), &[], 1);
                step(&mut quakec, &mut rust, "plat triggered, reversible", &[(plat, "state", 1.0), (plat, "spawnflags", 16.0)], "func_plat_trigger_use", (plat, 0, 0), &[], 400);
                step(&mut quakec, &mut rust, "plat triggered, at rest", &[(plat, "spawnflags", 0.0)], "func_plat_trigger_use", (plat, 0, 0), &[], 1);
                step(&mut quakec, &mut rust, "plat reset again", &[(2, "health", 150.0), (2, "deadflag", 0.0)], "func_plat_reset", (plat, 0, 0), &[], 60);
            }
            // Hurt triggers: player 1 put in each one's middle and hurt
            // (5 here), at once again (too soon), by the world, as a
            // projectile, then not hurtable.
            for hurt in class_of(&quakec, b"trigger_hurt") {
                let (lo, hi) = (quakec.vm.field_vector(hurt, field(&quakec.vm, "absmin")), quakec.vm.field_vector(hurt, field(&quakec.vm, "absmax")));
                let mid: [f32; 3] = std::array::from_fn(|i| (lo[i] + hi[i]) * 0.5);
                let inside = [(1, "origin_x", mid[0]), (1, "origin_y", mid[1]), (1, "origin_z", mid[2]), (1, "health", 150.0), (1, "triggerhurttime", 0.0), (hurt, "dmg", 5.0)];
                step(&mut quakec, &mut rust, "hurt", &inside, "trigger_hurt_touch", (hurt, 1, 0), &[], 1);
                step(&mut quakec, &mut rust, "hurt again too soon", &[], "trigger_hurt_touch", (hurt, 1, 0), &[], 1);
                step(&mut quakec, &mut rust, "hurt, a projectile", &[(1, "triggerhurttime", 0.0), (1, "flags", 32768.0)], "trigger_hurt_touch", (hurt, 1, 0), &[], 1);
                step(&mut quakec, &mut rust, "hurt, not hurtable", &[(1, "flags", 0.0), (1, "takedamage", 0.0)], "trigger_hurt_touch", (hurt, 1, 0), &[], 1);
                step(&mut quakec, &mut rust, "hurt, out of it", &[(1, "takedamage", 2.0), (1, "origin_z", hi[2] + 500.0)], "trigger_hurt_touch", (hurt, 1, 0), &[], 30);
            }
            // The velocity pads' throw, with each mix of spawn flags (the
            // player's own direction or the throw's, set or added), its
            // result compared.
            for flags in 0..16 {
                let args = [[100.0f32, -50.0, 30.0].map(f32::to_bits), [0.0f32, 0.0, 0.0].map(f32::to_bits), [300.0f32, 20.0, 100.0].map(f32::to_bits), f(50.0), f(700.0), f(flags as f32), f(400.0)];
                let mut results = vec![];
                for server in [&mut quakec, &mut rust] {
                    let g_other = global(&server.vm, "other");
                    server.vm.globals[g_other] = 1;
                    let func = server.vm.progs.function("trigger_push_velocity_calculate_velocity").unwrap();
                    server.vm.call(func, &args, &mut server.engine).unwrap();
                    results.push([1, 2, 3].map(|k| server.vm.globals[k]));
                }
                assert_eq!(results[0], results[1], "{map}, velocity pad, flags {flags}");
                assert_same_games(&quakec, &rust, &globals, &format!("{map}, velocity pad, flags {flags}"));
            }
            for r in &rust.vm.rules {
                if ["func_button", "func_plat", "trigger_hurt", "trigger_push"].iter().any(|p| r.rule.function.starts_with(p)) {
                    eprintln!("{map}: {}: {} calls, {} in Rust", r.rule.function, r.calls, r.rust);
                }
            }
            for r in &rust.vm.rules {
                if r.rule.function.starts_with("func_door") {
                    eprintln!("{map}: {}: {} calls, {} in Rust", r.rule.function, r.calls, r.rust);
                }
            }
        }
    }

    fn compared_globals(vm: &Vm) -> Vec<(usize, String)> {
        let mut local = vec![false; vm.globals.len()];
        for f in vm.progs.functions.iter().filter(|f| f.first_statement >= 0) {
            for k in f.parm_start..f.parm_start + f.locals {
                if let Some(l) = local.get_mut(k as usize) {
                    *l = true;
                }
            }
        }
        let mut slots = Vec::new();
        for d in &vm.progs.globals {
            let name = String::from_utf8_lossy(vm.progs.string(d.name)).into_owned();
            let size = if d.kind == crate::progs::Type::Vector { 3 } else { 1 };
            for k in 0..size {
                let at = d.ofs as usize + k;
                // Arguments past the 8th (`EXTPARM#`) are passed, as the
                // first 8 in their slots (below 28): not the game's state.
                if at >= 28 && at < vm.globals.len() && !name.is_empty() && !name.starts_with("IMMEDIATE") && !name.starts_with("EXTPARM#") && !local[at] {
                    slots.push((at, format!("{name}[{k}]")));
                }
            }
        }
        slots
    }

    /// The program's state a frame ends with: the compared globals, then
    /// every field of the entities in use. A string reads as a hash of its
    /// text, 0 when empty: the game compares strings by their text, and
    /// their handles say nothing of it (a string made with `strzone`
    /// takes the next handle whatever it holds), while FTEQCC's `""`
    /// constants sit at other offsets than the table's first, which a
    /// rule passes ([`Rule::strings`]).
    ///
    /// [`Rule::strings`]: crate::vm::Rule::strings
    fn game_state(server: &Server, globals: &[(usize, String)]) -> Vec<u32> {
        use crate::progs::Type;
        let vm = &server.vm;
        let is_string_global: std::collections::HashSet<usize> = vm.progs.globals.iter().filter(|d| d.kind == Type::String).map(|d| d.ofs as usize).collect();
        let mut string_field = vec![false; vm.entity_fields as usize];
        for d in vm.progs.fields.iter().filter(|d| d.kind == Type::String) {
            if let Some(f) = string_field.get_mut(d.ofs as usize) {
                *f = true;
            }
        }
        // FNV-1a.
        let text = |v: u32| vm.string(v as i32).iter().fold(0x811c_9dc5u32, |h, &b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193)) * u32::from(!vm.string(v as i32).is_empty());
        let mut state: Vec<u32> = globals.iter().map(|(at, _)| if is_string_global.contains(at) { text(vm.globals[*at]) } else { vm.globals[*at] }).collect();
        let fields = &vm.fields[..(server.engine.num_edicts * vm.entity_fields) as usize];
        state.extend(fields.iter().enumerate().map(|(k, &v)| if string_field[k % vm.entity_fields as usize] { text(v) } else { v }));
        state
    }

    /// The name of slot `k` of a [`game_state`].
    fn state_slot_name(vm: &Vm, globals: &[(usize, String)], k: usize) -> String {
        if let Some((_, name)) = globals.get(k) {
            return name.clone();
        }
        let k = (k - globals.len()) as u32;
        let (entity, ofs) = (k / vm.entity_fields, k % vm.entity_fields);
        let field = vm.progs.fields.iter().filter(|d| d.ofs <= ofs).max_by_key(|d| d.ofs).map(|d| (String::from_utf8_lossy(vm.progs.string(d.name)).into_owned(), ofs - d.ofs));
        match field {
            Some((name, 0)) => format!("entity {entity}.{name}"),
            Some((name, k)) => format!("entity {entity}.{name}[{k}]"),
            None => format!("entity {entity} slot {ofs}"),
        }
    }

    /// Two servers at the same game, one with every rule in QuakeC
    /// (`sv_rust_rules 0`), the other with the Rust rules: `aggressor`
    /// with 4 bots and `settings`.
    /// Settings that begin with `map NAME;` play on that map, the others
    /// on `aggressor`.
    fn lockstep_pair(settings: &str) -> (Server, Server) {
        let (map, settings) = match settings.strip_prefix("map ").and_then(|rest| rest.split_once(';')) {
            Some((map, rest)) => (map.trim(), rest.trim()),
            None => ("aggressor", settings),
        };
        let start = |rules: &str| {
            // A map only a server's download brought (`dlcache`), mounted
            // as the server would.
            let mut files = game_files();
            files.mount_cached_map(&rexuiz_assets::default_game_dirs(), map);
            let mut server = Server::new(files, 8).unwrap();
            server.engine.console.add_text(&format!("bot_join_empty 1; bot_number 4; {settings}; sv_rust_rules {rules}"));
            server.run_console();
            server.spawn(map).unwrap();
            server
        };
        (start("0"), start("1"))
    }

    /// Panics, naming the first slots that differ, unless both servers'
    /// games are the same ([`game_state`]).
    /// Every cvar alike on both servers but the Rust rules' switches
    /// (`sv_rust_*`), which differ on purpose: settings a map or a rule
    /// sets (`cvar_settemp`, `cvar_set`) leave nothing in the program.
    fn assert_same_cvars(quakec: &Server, rust: &Server, what: &str) {
        let (x, y) = (&quakec.engine.console.cvars, &rust.engine.console.cvars);
        let (mut a, mut b) = (x.names(""), y.names(""));
        a.retain(|n| !n.starts_with("sv_rust_"));
        b.retain(|n| !n.starts_with("sv_rust_"));
        assert_eq!(a, b, "{what}: the cvars differ");
        for name in a {
            assert_eq!(x.string(name), y.string(name), "{what}: cvar {name}");
        }
    }

    fn assert_same_games(quakec: &Server, rust: &Server, globals: &[(usize, String)], what: &str) {
        // The messages too: effects, sounds and casings leave nothing in
        // the fields. (The test clients have no connection: a client's
        // own message goes to the reliable datagram, a broadcast only to
        // `broadcasts`. A send function's update, written to `MSG_ENTITY`,
        // stays in `entity_message` until the next entity frame.)
        for (name, x, y) in [("datagram", &quakec.engine.datagram, &rust.engine.datagram), ("broadcast", &quakec.engine.broadcasts, &rust.engine.broadcasts), ("reliable datagram", &quakec.engine.reliable_datagram, &rust.engine.reliable_datagram), ("entity message", &quakec.engine.entity_message, &rust.engine.entity_message)] {
            if x != y {
                let at = x.iter().zip(y.iter()).position(|(p, q)| p != q).unwrap_or(x.len().min(y.len()));
                panic!("{what}: the {name}s differ from byte {at} (lengths {} / {}): {:?} / {:?}", x.len(), y.len(), &x[at..x.len().min(at + 24)], &y[at..y.len().min(at + 24)]);
            }
        }
        let (a, b) = (game_state(quakec, globals), game_state(rust, globals));
        assert_eq!(a.len(), b.len(), "{what}: entities in use differ");
        if a != b {
            let differ: Vec<String> = (0..a.len())
                .filter(|&k| a[k] != b[k])
                .take(12)
                .map(|k| format!("{}: {:#x} / {:#x} ({} / {})", state_slot_name(&quakec.vm, globals, k), a[k], b[k], f32::from_bits(a[k]), f32::from_bits(b[k])))
                .collect();
            panic!("{what}, QuakeC / Rust:\n{}", differ.join("\n"));
        }
    }

    /// The Rust rules change nothing in a game: two servers play the same
    /// games ([`lockstep_pair`]) and every frame ends with the same fields
    /// and globals ([`game_state`]), bit for bit. The rules that change
    /// the game's state are checked this way. The games: 30 s in
    /// RocketMinsta mode with buffs (`rm 1`, `g_buffs 1`), 60 s of team
    /// deathmatch with friendly fire mirrored back, 15 s of minstagib
    /// (whose plugin hooks change health and armour), and 15 s where
    /// health rots below 0, so that players die of it.
    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn rust_rules_keep_games_identical() {
        // Each game: its settings, frames, and whether players must die
        // in it.
        let games = [
            ("rm 1; g_buffs 1", 1800, false),
            // Friendly fire, and part of it mirrored back.
            ("_gametype tdm; g_friendlyfire 0.5; g_friendlyfire_force 0.5; g_mirrordamage 0.5; g_mirrorforce 0.5; g_teamdamage_threshold 10; set g_player_allowed_models_red \"models/player/carni.zym models/player/crash.zym:1\"; set g_player_allowed_models_blue grunt.zym", 3600, false),
            // Minstagib sets the plugins' hooks (health and armour mods).
            ("g_minstagib 1", 900, false),
            // Weapons switched at once, the laser's plugin taking the
            // frame on secondary fire, spawn shields ended by firing,
            // akimbo ghosts.
            ("g_balance_weaponswitchdelay 0; g_laser 1; g_spawnshieldtime 3; g_profile akimbo", 1800, false),
            // Pickups: weapons that stay, for their ammunition (2) or
            // not (1), at most 2 weapons, powerups added up, weapons'
            // ammunition limited.
            ("g_weapon_stay 2; g_pickup_weapons_max 2", 1800, false),
            ("g_weapon_stay 1; g_powerup_addition 1; g_pickup_weapon_ammo_limit 1", 1800, false),
            // Bleach has strength (its frame, its damage, its shot
            // sound, its countdown), back after 3 s, lasting 10 s,
            // dropped at death.
            ("map bleach; g_powerup_strength 1; g_pickup_respawntime_powerup 3; g_balance_powerup_strength_time 10; g_powerup_strength_droppable 1", 3600, false),
            // Bots of low skill (firing at far targets by chance) in a
            // side view; then from the top.
            ("skill 0; g_sideview 1", 900, false),
            ("g_topview \"90 0 0\"", 900, false),
            ("g_balance_health_rotstable -20; g_balance_health_regenstable -20; g_balance_health_rot 1; g_balance_pause_health_rot_spawn 0", 900, true),
            // Air control and Warsow's bunny hopping (Warsow's values;
            // `physics_cvar` prefers the `g_` cvars to the `sv_` ones).
            ("g_aircontrol 100; g_warsowbunny_turnaccel 9; g_warsowbunny_airforwardaccel 1.00001; g_warsowbunny_topspeed 925; g_warsowbunny_accel 0.1593; g_warsowbunny_backtosideratio 0.8", 900, false),
            // The move's options: climbing walls, overbounce, the speed
            // rounded, steps onto slopes, skimming (Defrag's, with
            // climbing).
            ("g_climb 1; g_overbounce 1; g_velocity_rounding 1; g_steponslope 1; g_skimming_time 0.25", 1800, false),
            // Jumps: off walls and double, the jump button let go first;
            // CPMA's double jump never lowering the speed up; a jump at
            // one speed only.
            ("g_walljump 1; g_doublejump 1; g_pogostick 0", 1800, false),
            ("g_cpmdoublejump 1; g_jumpvelocity_nodecrease 1", 900, false),
            ("g_nofriction_cpm_hacks 1; g_score_damage 1", 900, false),
            ("g_jumpvelocity_nodecrease 1; g_jumpvelocity_noincrease 1; set g_dm_timelimit 0.2; set g_timelimit 0.2", 900, false),
            // A team match's end: the first frag reaches the score limit
            // (a tie at a time limit would go to overtime), then the
            // intermission.
            ("_gametype tdm; set g_tdm_scorelimit 1; set g_scorelimit 1", 3600, false),
            // A player's frame: steps of 8 ms, walking along slopes, the
            // view lowered under ceilings, CPMA's frictionless landing
            // after skimming, water friction by depth, dodging.
            ("g_physics_fixed 1; g_walk_align_to_ground 1; g_adjust_view_offset 1; g_nofriction_cpm_hacks 1; g_skimming_time 0.25; g_waterfriction_use_waterlevel 1; g_dodging 1", 900, false),
            // CPMA's air moves: stopping, strafing at a lower top speed
            // and a higher acceleration, QuakeWorld's acceleration in
            // part, side friction.
            ("g_airstopaccelerate 2.5; g_maxairstrafespeed 100; g_airstrafeaccelerate 70; g_airaccel_qw 0.95; g_airaccel_sideways_friction 0.3", 900, false),
            // The stats report on, bots counted: each bot added at
            // connection, each frag looked up by player id.
            ("sv_stat 1; sv_stat_bots 1", 900, true),
            // Map entities changed before they spawn
            // (`SV_OnEntityPreSpawnFunction`): the small armor replaced by
            // a medium one, the cells by rockets (the server's list), the
            // rockets' count tripled.
            // Maps with doors, platforms, trains and buttons (aggressor
            // and bleach have no moving brush): `ruiner` (4 doors) and
            // `reslimed` (2 doors and 16 other movers).
            ("map ruiner; rm 1", 1800, true),
            ("map reslimed; rm 1", 1800, true),
            // Trains (`func_train_*`), from the download cache.
            ("map scorpion_nex; rm 1", 1800, true),
            // Warp zones (`trigger_warpzone`), from the map pack DLC.
            ("map q1dm4_rex_v2; rm 1", 1800, true),
            ("set g_spawnreplace_item_armor_small item_armor_medium; set sv_spawnreplace_item_cells item_rockets; set g_spawncountmultiply_item_rockets 3; set g_weaponreplace_hagar nex; set g_weaponreplace_crylink 0; set g_weaponreplace_nex \"hagar crylink\"; set g_player_forcemodel models/player/carni.zym; set g_player_forceskin 1; set g_player_forcemodel_blue models/player/crash.zym; set g_player_forcecolor_red 4", 900, false),
            // Ability classes, one drawn at each spawn: the physics
            // abilities given (`physics_ability_init`), the climbing hooked
            // in from the map's settings (`set`: no config has these).
            ("set g_ability_class0_name runner; set g_ability_class0_value \"physics=dodging,walljump,doublejump health=150\"; set g_ability_class1_name climber; set g_ability_class1_value \"physics=climb armor=50\"", 1800, true),
        ];
        let mut calls: std::collections::HashMap<&str, u64> = std::collections::HashMap::new();
        // `REXUIZ_TEST_ONLY=a,b`: only the games whose settings hold `a`
        // or `b` (`akimbo`), printing how often the rules named run in
        // Rust; the check that every rule ran is then left out.
        let only = std::env::var("REXUIZ_TEST_ONLY").ok();
        for (settings, frames, deaths) in games {
            if let Some(only) = &only
                && !only.split(',').any(|w| settings.contains(w))
            {
                continue;
            }
            let (mut quakec, mut rust) = lockstep_pair(settings);
            let globals = compared_globals(&quakec.vm);
            let deadflag = quakec.vm.progs.field("deadflag").unwrap().ofs;
            let mut died = false;
            for frame in 0..frames {
                quakec.frame(1.0 / 60.0).unwrap();
                rust.frame(1.0 / 60.0).unwrap();
                assert_same_games(&quakec, &rust, &globals, &format!("{settings}, frame {frame}"));
                died |= (1..=4).any(|e| quakec.vm.field_float(e, deadflag) != 0.0);
            }
            assert!(died || !deaths, "{settings}: nobody died");
            eprintln!("{settings}: {frames} frames identical");
            for r in &rust.vm.rules {
                *calls.entry(r.rule.function).or_default() += r.calls;
                if let Some(only) = &only
                    && only.split(',').any(|w| r.rule.function.contains(w))
                {
                    eprintln!("  {}: {} calls, {} in Rust", r.rule.function, r.calls, r.rust);
                }
            }
        }
        if only.is_some() {
            return;
        }
        // On the program built from the 1vs1 submodule
        // (`build-progs.sh`, given by `REXUIZ_TEST_PROGS`), the code the
        // rules were ported from: every rule installed. Another program
        // (an older release) may leave some to QuakeC.
        for rule in crate::rules::RULES {
            if !calls.contains_key(rule.function) {
                assert!(std::env::var_os("REXUIZ_TEST_PROGS").is_none(), "{} was left to QuakeC", rule.function);
                eprintln!("  {}: left to QuakeC by this program", rule.function);
            }
        }
        let mut never = Vec::new();
        for (function, n) in &calls {
            eprintln!("  {function}: {n} calls in Rust");
            // `player_calc_rot_regen` runs inside the Rust `player_regen`
            // here; its other caller, the jetpack, is not used.
            // `aggressor` has no water nor ladder: the rare cases call
            // `physics_check_water_jump` and `physics_check_ladder_surface`.
            // Bullets leave no wall in these games, nor are they
            // projectiles (`g_antilag_bullets 1` traces them at once), nor
            // do the bots use the machine gun: the rare cases shoot
            // through floors, walls and bodies, fire bullet projectiles
            // and the machine gun. The bots here never pick the crylink
            // up nor fire most secondaries (electro balls and combos,
            // bouncing grenades and hagar rockets), nor detonate, steer
            // or shoot down rockets and grenades, nor have their
            // projectiles sent again later or with another kind, and the
            // nex has no damage falloff by default, nor does a weapon move
            // its projectiles ahead (`projectile_premove`, a zero
            // `g_balance_*_premove`), and no one asks for a weapon by its
            // key (`weapon_switch`, a person's impulse; bots switch with
            // `weapon_switch_force`): the rare cases fire, touch, shoot,
            // steer, detonate, move and switch each of them. No client
            // receives the entities here, so nothing asks how a viewer
            // sees them (the `*_customize` functions): the rare cases
            // call those for each kind of viewer.
            let unused = [
                // Doors (rotating ones on `accident`, secret ones on
                // `dum2m1_beta`), buttons, platforms,
                // hurt triggers and velocity pads set going by
                // `rust_doors_keep_games_identical`.
                // Helpers the games do not reach (clients leaving, the
                // settings and entities only people send or receive,
                // nearest locations, the palette), called by
                // `rust_small_helpers_match`.
                "ClientDisconnect",
                "client_cvars_parse",
                "projectile_send",
                "model_client_send",
                "effect_model_send",
                "teleport_prediction_send",
                "trigger_push_prediction_send",
                "game_status_send",
                "warpzone_send",
                "score_info_send",
                "client_init_send",
                "SV_ParseClientCommand",
                "vote_cmd",
                "vote_accept",
                "vote_allowed",
                "vote_check_nasty",
                "vote_client_connect",
                "vote_client_disconnect",
                "vote_command_in_list",
                "vote_count",
                "vote_netname",
                "vote_note_message",
                "vote_parse",
                "vote_reject",
                "vote_stop",
                "vote_timeout",
                "vote_spam",
                "vote_check_dup_ip",
                "vote_validate_map",
                "vote_remap",
                "vote_kick_victim_get",
                "vote_help",
                "map_info_filter_free",
                "map_info_fix_name",
                "map_info_get_game_types",
                "map_info_shutdown",
                "map_info_find_name",
                "map_info_unquote",
                "colormap_palette_color",
                "target_location_find_nearest",
                // Markers and random helpers the games do not reach,
                // called by `rust_markers_match` and
                // `rust_random_helpers_match`.
                "marker_Attach",
                "marker_AttachCarrier",
                "marker_ClearOwned",
                "marker_ClearPersonal",
                "marker_DeployFixed",
                "marker_DeployPersonal",
                "marker_FadeOutIn",
                "marker_PlayerGone",
                "marker_Reset",
                "marker_SpawnFixed",
                "marker_UpdateHealth",
                "marker_UpdateMaxHealth",
                "marker_UpdateRule",
                "marker_UpdateSprites",
                "marker_visible_for_player",
                "marker_PlayerDead",
                "marker_Disown",
                "marker_DetachCarrier",
                "marker_UpdateBuildFinished",
                "marker_UpdateTeamRadar",
                "marker_Ping",
                "marker_Kill",
                "random_queue_end",
                "random_queue_start",
                "random_queue_push",
                "random_queue_next",
                "random_queue_next_circle",
                "random_queue_ent",
                "random_queue_float",
                "random_pos",
                "random_spread_vector",
                "func_door_secret_use",
                "func_door_secret_move1",
                "func_door_secret_move2",
                "func_door_secret_move3",
                "func_door_secret_move4",
                "func_door_secret_move5",
                "func_door_secret_move6",
                "func_door_secret_done",
                "func_secret_blocked",
                "func_secret_touch",
                "func_secret_reset",
                "func_door_secret_event_damage",
                "spawnfunc_func_door_secret",
                "func_door_rotating_go_down",
                "func_door_rotating_go_up",
                "func_door_rotating_hit_bottom",
                "func_door_rotating_hit_top",
                "func_door_rotating_init_startopen",
                "func_door_rotating_reset",
                "spawnfunc_func_door_rotating",
                "trigger_hurt_touch",
                "trigger_push_velocity_calculate_velocity",
                "func_button_damage",
                "func_button_done",
                "func_button_fire",
                "func_button_return",
                "func_button_touch",
                "func_button_use",
                "func_button_wait",
                "func_door_blocked",
                "func_door_damage",
                "func_door_fire",
                "func_door_go_down",
                "func_door_go_up",
                "func_door_hit_bottom",
                "func_door_hit_top",
                "func_door_touch",
                "func_door_trigger_touch",
                "func_door_use",
                "func_plat_crush",
                "func_plat_trigger_use",
                "func_plat_use",
                "player_info_customize",
                "player_body_base_customize",
                "player_body_torso_customize",
                "weapon_model_customize",
                // `aggressor` has no powerups and bleach has only strength
                // and speed; no match is reset: the rare cases call the
                // others.
                "item_reset",
                // Not in the games (no one turns spectator, no sound sent
                // to a point or a player there): the rare cases cover them.
                "player_to_spec",
                "sound_at",
                "sound_play2",
                "sound_play2team",
                "sound_to",
                "sound_to_at",
                // Only with a real spectator, which the games lack.
                "player_info_spec_update",
                "player_real_customize",
                // Only called by `player_calc_rot_regen`, in Rust.
                "player_calc_regen",
                "player_calc_rot",
                // Only Jailbreak picks a camera for its clients.
                "spectator_camera_adjust",
                "spectator_camera_unadjust",
                "powerup_akimbo_player_effects",
                "powerup_invincible_damage_mods_set",
                "powerup_invincible_player_effects",
                "powerup_invisibility_player_alpha_mod",
                "powerup_invisibility_player_effects",
                "player_body_customize",
                "player_info_spec_customize",
                "weapon_model_exterior_customize",
                // Bots have no latency and the person has no ping: no one
                // is taken back. Only the buffs put entities on the
                // antilag chain.
                "antilag_takeback",
                "antilag_restore",
                "antilag_add",
                "antilag_remove",
                "antilag_lerp",
                "player_calc_rot_regen",
                "physics_check_water_jump",
                "physics_check_ladder_surface",
                "bullet_leave_solid_think",
                "bullet_touch",
                "weapon_uzi_attack",
                "bullet_exponential_falloff",
                "projectile_premove",
                "weapon_switch",
                "projectile_think2use",
                "projectile_update_think",
                "projectile_update_with_type",
                "weapon_crylink_attack",
                "weapon_crylink_attack2",
                "weapon_crylink_projectile_link_explode",
                "weapon_crylink_projectile_link_remove",
                "weapon_crylink_touch",
                "weapon_crylink_velocity_change",
                "weapon_electro_attack2",
                "weapon_electro_combo_prepare",
                "weapon_electro_damage",
                "weapon_electro_explode_combo",
                "weapon_electro_touch",
                "weapon_grenadelauncher_attack2",
                "weapon_grenadelauncher_damage",
                "weapon_grenadelauncher_touch2",
                "weapon_hagar_touch2",
                "weapon_rocketlauncher_damage",
                "weapon_rocketlauncher_remote_explode",
                "weapon_rocketlauncher_rocket_steerto",
                // No grappling hook in these games (`g_grappling_hook` 0, no
                // hook weapon, no hook ability): the hook's rules wait.
                "hook_client_connect_real",
                "hook_damage",
                "hook_damage_mods_set",
                "hook_entity_pre_spawn",
                "hook_fire",
                "hook_follow",
                "hook_get",
                "hook_lost_follow",
                "hook_physics_post",
                "hook_physics_pre",
                "hook_physics_send",
                "hook_player_clear",
                "hook_player_think",
                "hook_pull_aiment",
                "hook_remove",
                "hook_send",
                "hook_stop",
                "hook_think",
                "hook_touch",
                "physics_hook",
                // Neither the camping rifle, the fireball, the HLAC nor melee
                // in these games' arsenals.
                "weapon_campingrifle_attack",
                "weapon_campingrifle_attack2",
                "weapon_campingrifle_checkreloadandready",
                "weapon_campingrifle_fire",
                "weapon_campingrifle_reload",
                "weapon_campingrifle_reloadandready",
                "weapon_fireball_attack1",
                "weapon_fireball_attack2",
                "weapon_fireball_attack2_frame0",
                "weapon_fireball_attack2_frame1",
                "weapon_fireball_attack2_frame2",
                "weapon_fireball_attack2_frame3",
                "weapon_fireball_attack2_frame4",
                "weapon_fireball_attack_effect",
                "weapon_fireball_damage",
                "weapon_fireball_explode",
                "weapon_fireball_laser_play",
                "weapon_fireball_mine_think",
                "weapon_fireball_mine_touch",
                "weapon_fireball_think",
                "weapon_fireball_touchexplode",
                "weapon_hlac_attack",
                "weapon_hlac_attack2",
                "weapon_hlac_attack2f",
                "weapon_hlack_fire1_02",
                "weapon_melee_attack",
                "weapon_melee_attack_check",
                "weapon_melee_attack_think",
                "weapon_melee_ready",
                // No clip in these games (`g_balance_*_reload_ammo` 0): no
                // reload.
                "weapon_grenadelauncher_reload",
                "weapon_grenadelauncher_reloadandready",
                "weapon_hlac_reload",
                "weapon_hlac_reloadandready",
                "weapon_nex_reload",
                "weapon_nex_reloadandready",
                "weapon_shotgun_reload",
                "weapon_uzi_reload",
                "weapon_uzi_reloadandready",
                // No fire weapon in these games: nothing burns.
                "fire_add_damage",
                "fire_apply_damage",
                "fire_burner_think",
                // Bots never type an impulse, spectate, call a timeout,
                // leave, rename or need their damage inflictor repaired.
                "player_impulse",
                "spectator_impulse",
                "spectator_spectate_next",
                "spectator_think",
                "spectator_to_player",
                "timeout_evaluate_timeout",
                "player_leave",
                "player_name",
                "player_dmg_inflictor_fix",
                // No client receives entities here (see above), and the
                // scores are neither cleared, sorted for a scoreboard nor
                // detached in a running match.
                "player_info_send",
                "score_send_entity",
                "score_team_send",
                "score_clear",
                "score_clear_all",
                "score_compare_players_team",
                "score_detach",
                "score_field_compare",
                "score_sort",
                // Nor do they change team, ask to join, ready up, mute by
                // name, observe, call a timeout or need an item dropped;
                // no client receives the nagger nor spectates.
                "client_join_allowed",
                "client_killindicator_think",
                "client_mute_ifneeded",
                "client_team_change_kill",
                "item_drop_required",
                "player_info_spec_message",
                "ready_count",
                "ready_nagger_send",
                "spectator_observer_spawn",
                "spectator_observer_think",
                "team_fast_switch_allowed",
                "team_next",
                "timeout_handler_think",
                "timeout_text",
                "client_team_change",
                "client_kill_now",
                "client_kill_now_team_change",
                "spectator_player_stop",
                "player_info_detach",
                // Magazines are off by default (no
                // `g_balance_*_magazinecapacity`): nothing reloads.
                "weapon_clip_checkmaxbullets",
                "weapon_clip_reload",
                "weapon_clip_reloadandready",
                "weapon_shotgun_reloadandready",
                // No match reaches its time limit tied, nor its last minute.
                "world_overtime",
                "world_check_1min_remaining",
                // No one is taken back (see `antilag_takeback`).
                "antilag_takebackorigin",
                // Only for a player stuck in a wall (`physics_unstuck`
                // finds none stuck in these games).
                "physics_unstuck_to",
                // The test maps have no `trigger_multiple`.
                "trigger_multiple_touch",
                // No extended response reaches the server in these games.
                "extresponse_parse",
                // Only `trace_hits_box` calls it, which Rust runs whole.
                "trace_hits_box_1d",
                // No client receives the third-person view entity.
                "thirdview_send",
                // The test maps fire no delayed targets, and nothing they
                // hold fires its targets once a frame.
                "trigger_delay_think",
                "trigger_use_targets_prevent_reuse",
                // `g_footsteps` is off by default: the hook is not chained.
                "footsteps_world_frame_start",
                // Only for a spectator watching someone.
                "spectator_update",
                // Bots join in the team they are given and never change
                // it, nor are teams shuffled, restricted or announced by
                // a note (the rare cases move players between teams).
                "SV_ChangeTeam",
                "team_change",
                "team_color",
                "team_color_name",
                "team_colored_name",
                "team_colormod",
                "team_name",
                "team_note_customize",
                "team_note_message",
                "team_note_reset",
                "team_note_think",
                "team_shuffle_player_out",
                "team_spawn_players",
                "team_teams_set_allowed",
                // Bots never connect as clients: no cvars asked nor freed,
                // no client id, IP, chat, flood check, print to a client
                // or notification (the rare cases run these).
                "chat_print",
                "client_check_spectator_block",
                "client_cvars_free",
                "client_cvars_request_send",
                "client_id_is_valid",
                "cmd_floodcheck",
                "cmd_print_to",
                "net_ip_clean",
                "net_write_color",
                "net_write_int24",
                "net_write_vector",
                "notification",
                "print_to",
                // Not run by any test yet: the physics entity sent to a
                // real client (`physics_send`, `physics_sync`, its connect
                // and disconnect hooks: no real client in a test).
                "physics_client_connect_real",
                "physics_client_disconnect_real",
                "physics_send",
                "physics_sync",
                // `aggressor` and `bleach` have no moving brush, no
                // spawn point that is used, no `nodrop` nor sky surface
                // underfoot (the rare cases run these) and none of these
                // items (Q3 maps' armor and health spawning as their
                // `g_pickup_*` say; the `rm` powerups).
                "func_calc_move",
                "func_calc_move_done",
                "spawnpoint_use",
                "physics_in_nodrop",
                "physics_step_on_sky",
                "spawnfunc_item_akimbo",
                "spawnfunc_item_armor_big",
                "spawnfunc_item_health_large",
                "spawnfunc_item_invincible",
                "spawnfunc_item_invisibility",
                // The stats report's scores are written at the map's end
                // only (the rare cases).
                "stat_player_score",
                // No mode forces spectating, no melee third-person view,
                // no warmup and no match won here (the rare cases).
                "spectator_player_start",
                "thirdview_set",
                "warmup_player_equip_handle",
                "warmup_server_frame",
                "world_winners_add",
                // No match here ends with the map vote (no real client to
                // vote, suggest or see it): the small helpers run these.
                "map_vote_client_command",
                "map_vote_finished",
                "map_vote_impulse",
                "map_vote_mask",
                "map_vote_send",
                "map_vote_send_picture",
                "map_vote_suggest",
                "map_vote_touch_mask",
                "map_vote_touch_votes",
                // No buffs on this map's game (`g_buffs` off): the rare
                // cases and the small helpers run them.
                "Buffs_BuffPickup_GetShortestCooldown",
                "Buffs_BuffPickup_GiveTo",
                "Buffs_BuffPickup_PickupAllowed",
                "Buffs_BuffPickup_Reset",
                "Buffs_BuffPickup_ResetWaypoint",
                "Buffs_BuffPickup_SetReactivateCooldown",
                "Buffs_BuffPickup_SpawnWaypoint",
                "Buffs_BuffPickup_TeamSwap",
                "Buffs_BuffPickup_Think",
                "Buffs_BuffPickup_Touch",
                "Buffs_BuffPickup_Waypoint_VisibleForPlayer",
                "Buffs_Description",
                "Buffs_Model_Overhead_Customize",
                "Buffs_Model_Send",
                "Buffs_Model_Update",
                "Buffs_RemoveTeamWaypoint",
                "Buffs_SetTeamWaypoint",
                "Buffs_TeamWaypoint_VisibleForPlayer",
                "rm_buffs_NameToFullName",
                "rm_buffs_NameToType",
                "rm_buffs_ParseList",
                "rm_buffs_TypeToColor",
                "rm_buffs_TypeToExpandedName",
                "rm_buffs_TypeToFullName",
                "rm_buffs_TypeToIndex",
                "rm_buffs_TypeToList",
                "rm_buffs_give",
                "rm_buffs_notify",
                "rm_buffs_pickup_remove",
                "rm_buffs_set_cooldown",
                "rm_buffs_set_initial_cooldown",
                "target_buffs_use",
                // Nor nadgets, Endurance or flag captures: the buffs' hooks
                // for them (the rare cases run them).
                "rm_buffs_capturing",
                "rm_buffs_endurance_dot_apply",
                "rm_buffs_endurance_dot_get",
                "rm_buffs_endurance_dot_get_filter",
                "rm_buffs_endurance_dot_think",
                "rm_buffs_nadget_bonus_multiplier",
                "rm_buffs_nadget_cooldown",
                "rm_buffs_nadget_power",
                "rm_buffs_nadget_regen",
                "rm_buffs_nadget_regen_damage_pause",
                // No real client gets a big print or a flash here (the
                // players are bots: the rare cases run them).
                "rm_bigprint",
                "rm_bigprint_all_player_spec",
                "rm_bigprint_spec",
                "rm_hud_flash",
                "rm_hud_flash_default",
                "rm_hud_flash_default_spec",
                "rm_hud_flash_spec",
                "rm_hud_flash_teamcolor",
                "rm_hud_flash_teamcolor_default",
                "rm_hud_flash_teamcolor_default_spec",
                "rm_hud_flash_teamcolor_spec",
                // No heal and no Medic, no random bits picked (the rare
                // cases and the small helpers run them).
                "rm_effect_heal",
                "rm_effect_heal_emitter",
                "rm_effect_heal_emitter_customize",
                "rm_effect_heal_emitter_send",
                "rm_effect_heal_emitter_think",
                "rm_randombit",
                "rm_randombits",
                // Nothing goes near a warp zone in `q1dm4_rex_v2` (its
                // traces and projectiles cross them):
                // `rust_warpzones_keep_games_identical` runs these, and
                // the angle transforms beneath them.
                "anglestransform_apply_to_angles",
                "anglestransform_apply_to_vangles",
                "anglestransform_cancel_roll",
                "anglestransform_multiply_get_post_shift",
                "anglestransform_normalize",
                "warpzone_accumulator_add",
                "warpzone_accumulator_add_transform",
                "warpzone_box_touches_brush",
                "warpzone_box_touches_brush_recurse",
                "warpzone_camera_transform",
                "warpzone_draw_effect_triangle_real",
                "warpzone_entity_origin_offset",
                "warpzone_find_nearest_origin_real",
                "warpzone_find_nearest_origin_stub",
                "warpzone_move_out_of_solid",
                "warpzone_plane_and_line_cross",
                "warpzone_plane_dist",
                "warpzone_position_init_find_target",
                "warpzone_position_spawn",
                "warpzone_projectile_store",
                "warpzone_refsys_add",
                "warpzone_refsys_copy_real",
                "warpzone_refsys_gc",
                "warpzone_refsys_spawn_same_refsys_real",
                "warpzone_refsys_spawn_same_refsys_stub",
                "warpzone_refsys_transform_angles_real",
                "warpzone_refsys_transform_angles_stub",
                "warpzone_refsys_transform_origin_real",
                "warpzone_refsys_transform_velocity_real",
                "warpzone_shadow_customizeentity",
                "warpzone_shadow_event_damage",
                "warpzone_shadow_think",
                "warpzone_shutdown",
                "warpzone_shutdown_hook",
                "warpzone_target_plane_dist",
                "warpzone_teleport",
                "warpzone_teleported_customize",
                "warpzone_teleported_send",
                "warpzone_touch",
                "warpzone_trace_add_transform",
                "warpzone_trace_box_trough_zone_stub",
                "warpzone_trace_line_trough_zone_real",
                "warpzone_trace_line_trough_zone_stub",
                "warpzone_trace_toss_real",
                "warpzone_trace_toss_stub",
                "warpzone_trace_triangle",
                "warpzone_trace_triangle_callback",
                "warpzone_trail_particles",
                "warpzone_trail_particles_trace_callback",
                "warpzone_transform_angles",
                "warpzone_transform_vangles",
                "warpzone_transform_velocity_real",
                "warpzone_untransform_angles",
                "warpzone_untransform_vangles",
                "warpzone_untransform_velocity",
                "warzpone_teleport_player",
                // The maps here have none of these brushes and effects
                // (the rare cases make them on new entities).
                "fucn_pointparticles_use",
                "func_door_reset",
                "func_doors_touching",
                "func_fourier_controller_think",
                "func_generic_plat_blocked",
                "func_ladder_touch",
                "func_magicwall_customize",
                "func_magicwall_reset",
                "func_magicwall_start_transition",
                "func_magicwall_think",
                "func_magicwall_think_transition",
                "func_magicwall_think_transition_schedule_back",
                "func_magicwall_think_transition_start",
                "func_magicwall_touch",
                "func_magicwall_use",
                "func_magicwall_use_toggle",
                "func_moveentity_think",
                "func_moveentity_use",
                "func_nowalljump_touch",
                "func_pointparticles_reset",
                "func_pointparticles_send",
                "func_rainsnow_send",
                "func_spawn_field",
                "func_timer_reset",
                "func_timer_think",
                "func_timer_use",
                "func_vectormamamam_controller_think",
                "func_vectormamamam_findtarget",
                "func_vectormamamam_origin",
                "spawnfunc_func_fourier",
                "spawnfunc_func_ladder",
                "spawnfunc_func_magicwall",
                "spawnfunc_func_moveentity",
                "spawnfunc_func_nowalljump",
                "spawnfunc_func_snow",
                "spawnfunc_func_sparks",
                "spawnfunc_func_stardust",
                "spawnfunc_func_vectormamamam",
                "spawnfunc_func_water",
                // No DLC is needed nor loaded, nothing sent, no
                // settings file read: the rare cases run these.
                "dlc_by_file",
                "dlc_find_working_repo",
                "dlc_find_working_repo_callback",
                "dlc_findspace",
                "dlc_finish",
                "dlc_load_queue_submit",
                "dlc_reload",
                "dlc_requested",
                "dlc_SendEntity",
                "dlc_settemp",
                "dlc_trimcommentary",
                "dlc_trimquotes",
                "dlc_trimspaces",
                "dlc_url",
                "dlc_wait_reload_think",
                // No porto shot, so no portal (the rare cases make them).
                "portal_camera_transform",
                "portal_check_wire_frame_box",
                "portal_connect",
                "portal_customize",
                "portal_damage",
                "portal_disconnect",
                "portal_find_save_origin",
                "portal_init",
                "portal_make_broken_portal",
                "portal_make_in_portal",
                "portal_make_out_portal",
                "portal_make_waiting_portal",
                "portal_player_edge_distance",
                "portal_remove",
                "portal_remove_later",
                "portal_remove_later_think",
                "portal_send",
                "portal_set_in_portal",
                "portal_set_out_portal",
                "portal_spawn",
                "portal_spawn_in_portal_at_trace",
                "portal_spawn_out_portal_at_trace",
                "portal_teleport_player",
                "portal_think",
                "portal_touch",
                "portal_will_hit_plane",
                // No hook here (only its ability set up), no gravity bomb,
                // no porto and no tuba: the rare cases run them.
                "hook_ability_init",
                "hook_init_common",
                "physics_hook_enable",
                "weapon_hook_attack2",
                "weapon_hook_explode2",
                "weapon_hook_explode_think",
                "weapon_hook_touch2",
                "weapon_porto_attack",
                "weapon_porto_send",
                "weapon_porto_success",
                "weapon_porto_think",
                "weapon_porto_touch",
                "weapoon_porto_fail",
                "weapon_tuba_attack",
                "weapon_tuba_note",
                // No item glows or customizes for a client here (the
                // small helpers run them).
                "item_customize",
                "item_glow_customize",
                // The akimbo and invisibility powerups are not on this map.
                "powerup_akimbo_init",
                "powerup_invisibility_init",
                // The map list and change run at the match's end, after
                // this test (the small helpers run them).
                "map_change",
                "map_goto",
                "map_goto_next",
                "map_intermission_screenshot",
                "map_list_allowed_maps",
                "map_list_filter",
                "map_list_method_iterate",
                "map_list_method_random",
                "map_list_on_restore",
                "map_list_reset",
                "map_list_shuffle",
                // Miscellaneous entities: none of these on these maps.
                "misc_attach_sameorigin",
                "misc_follow_init",
                "misc_follow_sameorigin",
                "misc_laser_aim",
                "misc_laser_init",
                "misc_laser_reset",
                "misc_laser_send",
                "misc_laser_think",
                "misc_laser_use",
                "misc_lightning_findtarget",
                "misc_lightning_spark",
                "misc_lightning_use",
                "misc_spikeshooter_spike_touch",
                "misc_spikeshooter_use",
                "spawnfunc_misc_barrel_explosive",
                "spawnfunc_misc_clientmodel",
                "spawnfunc_misc_follow",
                "spawnfunc_misc_gamemodel",
                "spawnfunc_misc_laser",
                "spawnfunc_misc_lightning",
                "spawnfunc_misc_models",
                "spawnfunc_misc_spikeshooter",
                "spawnfunc_misc_teleporter",
                "spawnfunc_misc_tree",
                // Map logic triggers: none on these maps.
                "aggregate_and",
                "aggregate_or",
                "compute_state",
                "spawnfunc_trigger_counter",
                "spawnfunc_trigger_cycle",
                "spawnfunc_trigger_delay",
                "spawnfunc_trigger_disablerelay",
                "spawnfunc_trigger_door_check",
                "spawnfunc_trigger_flipflop",
                "spawnfunc_trigger_gamestart",
                "spawnfunc_trigger_gravity",
                "spawnfunc_trigger_heal",
                "spawnfunc_trigger_killcredit",
                "spawnfunc_trigger_monoflop",
                "spawnfunc_trigger_multivibrator",
                "spawnfunc_trigger_once",
                "spawnfunc_trigger_relay_chance",
                "spawnfunc_trigger_relay_foreachplayer",
                "spawnfunc_trigger_relay_if",
                "spawnfunc_trigger_relay_ifstate",
                "spawnfunc_trigger_relay_random",
                "spawnfunc_trigger_relay_teamcheck",
                "spawnfunc_trigger_roundstate",
                "spawnfunc_trigger_state",
                "spawnfunc_trigger_state_activatoralive",
                "spawnfunc_trigger_state_and",
                "spawnfunc_trigger_state_or",
                "spawnfunc_trigger_swamp",
                "statechain_pop",
                "statechain_push",
                "statefunc_aggregate_targets",
                "statefunc_and",
                "statefunc_invertible",
                "statefunc_or",
                "statefunc_self",
                "trigger_counter_reset",
                "trigger_counter_use",
                "trigger_cycle_find_next_target",
                "trigger_cycle_reset",
                "trigger_cycle_use",
                "trigger_disablerelay_use",
                "trigger_dont_use_targets",
                "trigger_door_check_use",
                "trigger_flipflop_use",
                "trigger_for_each_target",
                "trigger_for_each_target_recurse",
                "trigger_gamestart_use",
                "trigger_gravity_check_think",
                "trigger_gravity_remove",
                "trigger_gravity_touch",
                "trigger_gravity_use",
                "trigger_heal_touch",
                "trigger_killcredit_reset",
                "trigger_killcredit_touch",
                "trigger_killcredit_use",
                "trigger_link_targets",
                "trigger_link_targets_add",
                "trigger_monoflop_fixed_use",
                "trigger_monoflop_reset",
                "trigger_monoflop_think",
                "trigger_monoflop_use",
                "trigger_multiple_eventdamage",
                "trigger_multiple_reset",
                "trigger_multiple_use",
                "trigger_multivibrator_reset",
                "trigger_multivibrator_send",
                "trigger_multivibrator_toggle",
                "trigger_relay_chance_use",
                "trigger_relay_foreachplayer_use",
                "trigger_relay_if_use",
                "trigger_relay_ifstate_init",
                "trigger_relay_ifstate_use",
                "trigger_relay_random_use",
                "trigger_relay_random_use_target",
                "trigger_relay_teamcheck_reset",
                "trigger_relay_teamcheck_use",
                "trigger_roundstate_warmup",
                "trigger_roundstate_warmup_init",
                "trigger_state_activatoralive_check",
                "trigger_state_init",
                "trigger_state_use",
                "trigger_swamp_physics_max_speed_mod",
                "trigger_swamp_touch",
                // Impulse triggers and target pushers: none on these maps.
                "spawnfunc_target_push",
                "spawnfunc_trigger_impulse",
                "target_push_use",
                "trigger_impulse_affected",
                "trigger_impulse_finalize",
                "trigger_impulse_find_target",
                "trigger_impulse_prediction_send",
                "trigger_impulse_touch1",
                "trigger_impulse_touch2",
                "trigger_impulse_touch3",
            ];
            // The array accessors: `rust_array_accessors_match` calls each.
            if *n == 0 && !unused.contains(function) && !function.contains("##") {
                never.push(*function);
            }
        }
        never.sort();
        assert!(never.is_empty(), "never called: {never:?}");
    }

    /// The `damage`, `player_damage` and `damage_radius` cases bots do
    /// not bring about, set up and called in both games of a
    /// [`lockstep_pair`], which must stay the same: a player killing
    /// himself (`kill`), and moving to another team, a player hurting an
    /// independent one, a hit uncloaking a stealthy player, a cloaked one
    /// protected, a plasma lock, the Powershield of an Adept, the buffs'
    /// effects on damage, a Medic's heal, a Reaper's kill, a corpse shot
    /// until it gibs, damage shown
    /// at its inflictor (and a wrong inflictor), a fall credited to the
    /// last pusher, a team change put off until death; blasts reaching far
    /// (a player's own, from eyes above his box), without impact effect
    /// and with a direct hit, and one within another. The view kicks
    /// (`g_player_damage_punchangle`) all along.
    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn rust_damage_keeps_games_identical_in_rare_cases() {
        // No time, frag nor lead limit: the cases take a second of game
        // time each (but those "at once") and kill players again and
        // again; past a limit the match would end under them.
        let (mut quakec, mut rust) = lockstep_pair("rm 1; g_buffs 1; g_player_damage_punchangle 0.2; g_laser 1; timelimit 0; fraglimit 0; leadlimit 0");
        let globals = compared_globals(&quakec.vm);
        let (damage, radius) = (quakec.vm.progs.function("damage").unwrap(), quakec.vm.progs.function("damage_radius").unwrap());
        let weapon_frame = quakec.vm.progs.function("weapon_frame").unwrap();
        let (give, touch) = (quakec.vm.progs.function("item_give_to").unwrap(), quakec.vm.progs.function("item_touch").unwrap());
        let aim = quakec.vm.progs.function("bot_aim_dir").unwrap();
        let bot_aim = quakec.vm.progs.function("bot_aim").unwrap();
        let alpha = quakec.vm.progs.function("player_alpha").unwrap();
        let should_attack = quakec.vm.progs.function("bot_aim_shouldattack").unwrap();
        let offsets: std::collections::HashMap<Vec<u8>, u32> = quakec.vm.progs.fields.iter().map(|d| (quakec.vm.progs.string(d.name).to_vec(), d.ofs)).collect();
        let field = |name: &str| offsets[name.as_bytes()];
        let global = |name: &str| quakec.vm.progs.global(name).unwrap().ofs as usize;
        let death = |name: &str| quakec.vm.float(global(name));
        let (kill, teamchange, fall) = (death("DEATH_KILL"), death("DEATH_TEAMCHANGE"), death("DEATH_FALL"));
        let (time, running, self_, other) = (global("time"), global("damage_radius_running"), global("self"), global("other"));
        let inflictor_name = quakec.vm.progs.constant_string(b"dmg_inflictor").unwrap();
        let frames = |quakec: &mut Server, rust: &mut Server, n: usize, what: &str| {
            for frame in 0..n {
                // On an error, the clients too: a QuakeC error in a
                // player's think usually comes from an earlier case.
                let clients = |server: &Server| {
                    (1..=4u32)
                        .map(|n| {
                            let classname = String::from_utf8_lossy(server.vm.string(server.vm.field_int(n, field("classname")))).into_owned();
                            format!("{n}: {classname}, health {}, deadflag {}, event_damage {}", server.vm.field_float(n, field("health")), server.vm.field_float(n, field("deadflag")), server.vm.field_int(n, field("event_damage")))
                        })
                        .collect::<Vec<_>>()
                        .join("; ")
                };
                quakec.frame(1.0 / 60.0).unwrap_or_else(|e| panic!("{what}, frame {frame}, QuakeC: {e:?}\n{}", clients(quakec)));
                rust.frame(1.0 / 60.0).unwrap_or_else(|e| panic!("{what}, frame {frame}, Rust: {e:?}"));
                assert_same_games(quakec, rust, &globals, &format!("{what}, frame {frame}"));
            }
        };
        frames(&mut quakec, &mut rust, 180, "before");
        // Once the bots joined, player 4 counts as a person with no
        // connection (`clienttype` 1): what only people get
        // (announcements, taunts) is then done in both games; its
        // messages go nowhere. Never idle: `sv_maxidle` and
        // `sv_maxidle_forcespec` off, or it is made a spectator.
        for server in [&mut quakec, &mut rust] {
            server.engine.clients[3].bot = false;
            for name in ["sv_maxidle", "sv_maxidle_forcespec"] {
                let at = server.vm.progs.global(name).unwrap().ofs as usize;
                server.vm.globals[at] = 0;
            }
        }
        /// A case's entity through its `.body` (`BODY | 2`, player 2's
        /// body), then `.weaponentity` (`BODY | WEAPON | 2`, that body's
        /// weapon; `WEAPON | 2`, the player's own), read when the case
        /// sets it.
        /// Entity 2 as an argument's bits.
        const E2: f32 = f32::from_bits(2);
        const E3: f32 = f32::from_bits(3);
        const E4: f32 = f32::from_bits(4);
        const BODY: u32 = 1 << 31;
        const WEAPON: u32 = 1 << 30;
        /// Through `.akimbo_ghost` first (`GHOST | 2`, player 2's first
        /// akimbo ghost; `GHOST | WEAPON | 2`, its weapon).
        const GHOST: u32 = 1 << 29;
        /// Through `.exteriorweaponentity` (`EXTERIOR | 2`, player 2's
        /// gun as the others see it).
        const EXTERIOR: u32 = 1 << 28;
        /// The newest projectile (with a `projectiledeathtype`) that the
        /// entity owns (`ROCKET | 4`, player 4's rocket or grenade; not
        /// `.lastrocket`, which a respawn clears; or with no owner left,
        /// whose `realowner` it is).
        const ROCKET: u32 = 1 << 27;
        /// Through `.entcs` (`ENTCS | 2`, player 2's info entity for the
        /// clients).
        const ENTCS: u32 = 1 << 26;
        /// The newest chat bubble the entity owns (`BUBBLE | 2`).
        const BUBBLE: u32 = 1 << 25;
        /// Through `.body` a second time, after `BODY` (`BODY | BODY2 |
        /// 2`, the body's body: the base model the others see).
        const BODY2: u32 = 1 << 24;
        /// The map's teleporter (`trigger_teleport`) of this rank
        /// (`PORTER | 1`, the first), a real brush for the triggers'
        /// `trigger_exact_hit`; moved onto (`Call::MoveTo`), its box's
        /// middle.
        const PORTER: u32 = 1 << 23;
        /// The entity the last `spawn` case made (`NEWEST`), for the
        /// next cases, "at once" (the frames between may make others), to
        /// set up as a map's entity; `NEWEST | 1`, the entity it owns (a
        /// mover's controller).
        const NEWEST: u32 = 1 << 11;
        /// Through `.hook` (`HOOK | 2`, player 2's grappling hook), and
        /// a second time (`HOOK | HOOK2 | 2`, the hook's sender).
        const HOOK: u32 = 1 << 22;
        const HOOK2: u32 = 1 << 21;
        /// Through `.porto_current_in` (`PORTO_IN | 2`, player 2's
        /// porto in-shot), `.porto_current_out` (its out-shot).
        const PORTO_IN: u32 = 1 << 20;
        const PORTO_OUT: u32 = 1 << 19;
        /// Through `.buff_model` (`BUFF_MODEL | 2`, the model over player
        /// 2's head), `.buff_teamwp` (its team waypoint).
        const BUFF_MODEL: u32 = 1 << 18;
        const BUFF_WP: u32 = 1 << 17;
        /// The n-th buff pickup (`BUFF_PICKUP | 1`, an `item_buff`, in
        /// entity order).
        const BUFF_PICKUP: u32 = 1 << 16;
        /// A buff pickup's waypoint (`buff_waypoint`), after `BUFF_PICKUP`.
        const BUFF_PICKUP_WP: u32 = 1 << 15;
        /// A Medic's heal emitter on this patient (`heal_emitter`).
        const HEAL_EMITTER: u32 = 1 << 14;
        /// A player's in-portal (`portal_in`), out-portal (`portal_out`).
        const PORTAL_IN: u32 = 1 << 13;
        const PORTAL_OUT: u32 = 1 << 12;
        /// A field's value: a float, from the time on (`At`), or raw bits
        /// (an entity, a string).
        enum V {
            F(f32),
            At(f32),
            Raw(u32),
            /// The program's string constant of this text.
            Str(&'static str),
            /// The same field's value on this other entity (named as a
            /// case's own, `BODY | 2`).
            Copy(u32),
            /// An entity, named as a case's own (`BODY | WEAPON | 3`).
            Ent(u32),
            /// Another global's value, for a global (a plugin chain's
            /// next function).
            Global(&'static str),
            /// The program's function of this name.
            Fn(&'static str),
            /// The same float field on this other entity, plus this.
            Plus(u32, f32),
            /// The program's field of this name, as a field variable's
            /// value (`.float f`), for a global.
            Field(&'static str),
        }
        /// The call: `damage(targ, inflictor, attacker, damage, deathtype,
        /// targ's origin, a force)`, or `damage_radius(inflictor, attacker,
        /// coredamage, edgedamage, rad, ignore, forceintensity, impacttype,
        /// deathtype, directhitentity)`.
        enum Call {
            Damage([u32; 3], f32, f32),
            Radius([u32; 2], [f32; 3], u32, [f32; 3], u32),
            /// `weapon_frame()` with `self` the entity.
            WeaponFrame(u32),
            /// `item_give_to(item, player)`.
            Give(u32, u32),
            /// `item_touch()`, `self` the item and `other` the player.
            Touch(u32, u32),
            /// `bot_aim_dir(v, maxfiredeviation)` with `self` the bot.
            AimDir(u32, [f32; 3], f32),
            /// `bot_aim(shotspeed, shotspeedupward, maxshottime,
            /// applygravity)` with `self` the bot.
            Aim(u32, [f32; 4]),
            /// `player_alpha(plr, viewer)`.
            Alpha(u32, u32),
            /// `bot_aim_shouldattack(e)` with `self` the bot.
            ShouldAttack(u32, u32),
            /// The program's function of this name, without arguments,
            /// with `self` this entity.
            OnSelf(&'static str, u32),
            /// A touch function, `self` the first entity, `other` the
            /// second (both named as a case's own).
            TouchBy(&'static str, u32, u32),
            /// A rail (`bullet_railgun`) from the first entity's eye to
            /// the second's origin, then the other arguments.
            RailAt(u32, u32, &'static [[f32; 3]]),
            /// A function given the entity (as `self` too) first, then the
            /// other arguments.
            EntArgs(&'static str, u32, &'static [[f32; 3]]),
            /// The first entity moved (`setorigin`) to the second's
            /// origin plus an offset.
            MoveTo(u32, u32, [f32; 3]),
            /// The program's function of this name with `self` this
            /// entity, each argument a vector (a float its first slot).
            Args(&'static str, u32, &'static [[f32; 3]]),
            /// As `Args`, then the program's string constant of this text
            /// as the last argument.
            StrArgs(&'static str, u32, &'static [[f32; 3]], &'static str),
            /// A function called with a constant string put at the
            /// given place among the other arguments.
            StrAt(&'static str, u32, &'static [[f32; 3]], usize, &'static str),
            /// As `StrAt`, with several strings, each put at its place in
            /// turn.
            StrsAt(&'static str, u32, &'static [[f32; 3]], &'static [(usize, &'static str)]),
            /// A function called by `self` with only constant strings.
            Strs(&'static str, u32, &'static [&'static str]),
            /// As `StrAt`, a field of this name (its offset) put at the
            /// given place.
            FieldAt(&'static str, u32, &'static [[f32; 3]], usize, &'static str),
            /// As `Args`, the program's function of the second name its
            /// first argument (a callback).
            FnArgs(&'static str, u32, &'static str, &'static [[f32; 3]]),
            /// As `FieldAt`, the program's function of this name put at
            /// the given place (a callback).
            FnAt(&'static str, u32, &'static [[f32; 3]], usize, &'static str),
            /// As `Args`, the origin of the last entity put at the given
            /// place.
            OriginAt(&'static str, u32, &'static [[f32; 3]], usize, u32),
            /// A shot: the function called with `self` the second entity,
            /// its eye (origin and `view_ofs`) twice (the start, the
            /// visual start), the direction to the third entity's origin,
            /// then the arguments.
            Shoot(&'static str, u32, u32, &'static [[f32; 3]]),
            /// [`Call::Shoot`] at the third entity's eye (its head) instead
            /// of its origin, from 40 units before it on the line from the
            /// shooter's eye (so that no wall is in between).
            ShootHead(&'static str, u32, u32, &'static [[f32; 3]]),
            /// `weapon_thinkf(fr, t, func)` with `self` this entity,
            /// `func` the program's function of this name.
            Thinkf(u32, f32, f32, &'static str),
        }
        // Items: the first that heals (`max_health`), the first weapon,
        // and others for those taken away by a case.
        let items: Vec<u32> = (1..quakec.engine.num_edicts)
            .filter(|&e| quakec.vm.field_float(e, field("flags")) as i32 & 256 != 0 && !quakec.engine.is_free(e))
            .collect();
        let healing: Vec<u32> = items.iter().copied().filter(|&e| quakec.vm.field_float(e, field("max_health")) > 0.0).collect();
        let weapon = *items.iter().find(|&&e| quakec.vm.field_float(e, field("flags")) as i32 & 8192 != 0).expect("a weapon on the map");
        let (heal, heal2, heal3, heal4) = (healing[0], healing[1], healing[2], healing[3]);
        let weapon_bits = quakec.vm.field_float(weapon, field("weapons"));
        // Its number: its bit is `1 << (number - 1)`.
        let weapon_number = (weapon_bits as u32).trailing_zeros() as f32 + 1.0;
        let constant = |text: &[u8]| quakec.vm.progs.constant_string(text).unwrap();
        let (dropped, target) = (constant(b"droppedweapon"), constant(b"dmg_inflictor"));
        // Player 2's own owner and physics profile, put back after the
        // cases that change them.
        let owner2 = quakec.vm.field_int(2, field("owner")) as u32;
        let physic2 = quakec.vm.field_int(2, field("player_physic")) as u32;
        let abilities = ["g_dodging", "g_walljump", "g_doublejump", "g_climb"].map(|name| quakec.vm.float(quakec.vm.progs.global(name).unwrap().ofs as usize));
        // Each case: what it sets up (entity, field, value), then the call.
        let cases: Vec<(&str, Vec<(u32, &str, V)>, Call)> = vec![
            // No match end whatever the time: the game type's set-up
            // (`game_type_value`) sets these limits again once the map
            // runs, and the cases take the game past 20 minutes; at the
            // end, everyone would be an observer.
            ("no time limit, at once", vec![], Call::Strs("vm_cvar_set", 0, &["timelimit", "0"])),
            ("no frag limit, at once", vec![], Call::Strs("vm_cvar_set", 0, &["fraglimit", "0"])),
            ("no lead limit, at once", vec![], Call::Strs("vm_cvar_set", 0, &["leadlimit", "0"])),
            ("inflictor shown", vec![(1, "dmg_inflictor", V::Raw(5)), (5, "classname", V::Raw(inflictor_name))], Call::Damage([1, 3, 3], 10.0, 1.0)),
            ("wrong inflictor", vec![(2, "dmg_inflictor", V::Raw(6))], Call::Damage([2, 3, 3], 10.0, 1.0)),
            ("plasma lock", vec![(3, "hg_plasmalock", V::At(5.0))], Call::Damage([3, 1, 1], 20.0, 1.0)),
            ("cloaked", vec![(2, "hg_stealth", V::F(1.0)), (2, "hg_stealthalpha", V::F(0.1)), (2, "hg_stealth_protectionexpiretime", V::At(5.0))], Call::Damage([2, 4, 4], 20.0, 1.0)),
            ("adept", vec![(4, "effective_buffs", V::F(512.0)), (4, "hg_shield", V::F(1.0))], Call::Damage([1, 4, 4], 10.0, 105.0 + 256.0)),
            // Ignite, Arc, Vampire and Reaper on the attacker, Endurance
            // and Conduit on the target; then a Reaper's kill.
            ("buffs", vec![(1, "effective_buffs", V::F(4193.0)), (4, "effective_buffs", V::F(10240.0))], Call::Damage([4, 1, 1], 30.0, 3.0)),
            // A Medic heals a team mate's hit (here himself), hurts foes
            // less; a corpse shot until it gibs.
            ("medic", vec![(2, "effective_buffs", V::F(16.0 + 1.0)), (2, "health", V::F(50.0))], Call::Damage([2, 2, 2], 30.0, 3.0)),
            ("medic on a foe", vec![(2, "effective_buffs", V::F(16.0))], Call::Damage([3, 2, 2], 30.0, 3.0)),
            ("reaped", vec![(1, "effective_buffs", V::F(4096.0)), (4, "buffs", V::F(17.0)), (4, "health", V::F(5.0))], Call::Damage([4, 1, 1], 50.0, 3.0)),
            ("pushed into a fall", vec![(3, "pusher", V::Raw(4)), (3, "pushltime", V::At(5.0)), (3, "health", V::F(5.0))], Call::Damage([3, 0, 0], 50.0, fall)),
            ("own far blast", vec![(1, "view_ofs_z", V::F(60.0))], Call::Radius([5, 1], [80.0, 20.0, 3000.0], 0, [300.0, 0.0, 3.0], 0)),
            ("blast without effect", vec![], Call::Radius([2, 3], [60.0, 10.0, 3000.0], 0, [-200.0, 0.0, 3.0 + 2048.0], 4)),
            ("blast within a blast", vec![(0, "damage_radius_running", V::F(1.0))], Call::Radius([2, 3], [60.0, 10.0, 3000.0], 0, [200.0, 0.0, 3.0], 0)),
            ("kill", vec![(0, "damage_radius_running", V::F(0.0))], Call::Damage([1, 1, 1], 0.0, kill)),
            ("corpse", vec![], Call::Damage([1, 2, 2], 40.0, 3.0)),
            ("corpse gibbed", vec![], Call::Damage([1, 2, 2], 300.0, 3.0)),
            ("team change", vec![], Call::Damage([2, 0, 0], 0.0, teamchange)),
            ("independent", vec![(3, "clipgroup", V::F(1337.0))], Call::Damage([3, 4, 4], 20.0, 1.0)),
            ("hurting the independent", vec![(4, "clipgroup", V::F(0.0))], Call::Damage([4, 3, 3], 20.0, 1.0)),
            ("stealth", vec![(2, "hg_stealth", V::F(1.0)), (2, "hg_stealthalpha", V::F(1.0))], Call::Damage([2, 4, 4], 20.0, 1.0)),
            ("team change at death", vec![(4, "killindicator", V::Raw(1)), (1, "team", V::F(5.0)), (4, "health", V::F(5.0))], Call::Damage([4, 2, 2], 50.0, 1.0)),
            // The laser's plugin (`g_laser 1`) taking the weapon's frame
            // on secondary fire (`BUTTON_ATCK2`, `button3`); weapons lost,
            // the best left taken.
            ("laser on secondary fire", vec![(1, "button3", V::F(1.0))], Call::WeaponFrame(1)),
            ("weapons lost", vec![(2, "weapons", V::F(1.0)), (2, "weapons_extra", V::F(0.0))], Call::WeaponFrame(2)),
            ("weapons lost too", vec![(3, "weapons", V::F(1.0)), (3, "weapons_extra", V::F(0.0))], Call::WeaponFrame(3)),
            ("weapons lost again", vec![(4, "weapons", V::F(1.0)), (4, "weapons_extra", V::F(0.0))], Call::WeaponFrame(4)),
            // The map's weapon held, its ammunition low, out, then out but
            // unlimited (`ITEM_LOW_AMMO`, `ITEM_NO_AMMO`).
            (
                "ammunition low",
                vec![(2, "weapons", V::F(weapon_bits)), (2, "weapon", V::F(weapon_number)), (2, "switchweapon", V::F(weapon_number)), (2, "items", V::F(0.0)), (2, "ammo_shells", V::F(1.0)), (2, "ammo_nails", V::F(1.0)), (2, "ammo_rockets", V::F(1.0)), (2, "ammo_cells", V::F(1.0))],
                Call::WeaponFrame(2),
            ),
            ("ammunition out", vec![(2, "weapon", V::F(weapon_number)), (2, "switchweapon", V::F(weapon_number)), (2, "ammo_shells", V::F(0.0)), (2, "ammo_nails", V::F(0.0)), (2, "ammo_rockets", V::F(0.0)), (2, "ammo_cells", V::F(0.0))], Call::WeaponFrame(2)),
            ("ammunition unlimited", vec![(2, "weapon", V::F(weapon_number)), (2, "switchweapon", V::F(weapon_number)), (2, "items", V::F(1.0))], Call::WeaponFrame(2)),
            // Pickups (`item_give_to`, `item_touch`); a name that is no
            // field sets that global. Powerups started, then added up.
            ("powerup", vec![(heal, "strength_finished", V::F(30.0)), (heal, "spawnshieldtime", V::F(1.0))], Call::Give(heal, 2)),
            ("powerup added", vec![(0, "g_powerup_addition", V::F(1.0))], Call::Give(heal, 2)),
            ("fuel", vec![(0, "g_powerup_addition", V::F(0.0)), (0, "g_use_ammunition", V::F(1.0)), (heal, "ammo_fuel", V::F(50.0)), (2, "ammo_fuel", V::F(0.0))], Call::Give(heal, 2)),
            ("infinite ammunition", vec![(0, "g_pickup_ammo_negative_is_infinite", V::F(1.0)), (heal, "ammo_shells", V::F(-5.0)), (2, "ammo_shells", V::F(0.0))], Call::Give(heal, 2)),
            ("a key, shared", vec![(0, "g_pickup_ammo_negative_is_infinite", V::F(0.0)), (0, "sv_gameplayfix_keys_vanish", V::F(1.0)), (heal, "items", V::F(65536.0))], Call::Give(heal, 3)),
            ("a key held", vec![], Call::Give(heal, 3)),
            ("targets", vec![(heal, "items", V::F(0.0)), (heal, "target", V::Raw(target)), (1, "health", V::F(10.0))], Call::Give(heal, 1)),
            // A better weapon picked up with autoswitch.
            ("switch", vec![(heal, "target", V::Raw(0)), (4, "client_flags", V::F(16.0)), (4, "weapons", V::F(1.0)), (4, "switchweapon", V::F(1.0)), (4, "weapon", V::F(1.0))], Call::Give(weapon, 4)),
            // Weapon stay: a held weapon's ammunition (2), as akimbo (1).
            ("stay for ammunition", vec![(0, "g_weapon_stay", V::F(2.0)), (3, "weapons", V::F(weapon_bits)), (3, "ammo_shells", V::F(0.0)), (3, "ammo_nails", V::F(0.0)), (3, "ammo_rockets", V::F(0.0)), (3, "ammo_cells", V::F(0.0)), (weapon, "ammo_rockets", V::F(15.0)), (weapon, "ammo_cells", V::F(15.0))], Call::Give(weapon, 3)),
            ("stay as akimbo", vec![(0, "g_weapon_stay", V::F(1.0)), (0, "g_akimbo_weapons", V::F(weapon_bits)), (0, "akimbo_supported_weapons", V::F(weapon_bits))], Call::Give(weapon, 3)),
            ("weapons full, as akimbo", vec![(0, "g_weapon_stay", V::F(0.0)), (0, "g_pickup_weapons_max", V::F(1.0)), (2, "weapons", V::F(weapon_bits))], Call::Give(weapon, 2)),
            // Touches: a respawn among the item's team, a dropped item,
            // a weapon that stays, then items in a no-drop brush (with a
            // target name: kept).
            // Player 1, which the bots may have killed by now, is
            // brought back to life first: its damage handler too.
            ("touched, its team", vec![(0, "g_pickup_weapons_max", V::F(0.0)), (0, "trace_fraction", V::F(1.0)), (heal2, "team", V::F(77.0)), (heal3, "team", V::F(77.0)), (1, "deadflag", V::F(0.0)), (1, "event_damage", V::Fn("player_damage")), (1, "health", V::F(10.0)), (heal2, "solid", V::F(1.0)), (heal2, "spawnshieldtime", V::F(1.0)), (heal2, "owner", V::Raw(0))], Call::Touch(heal2, 1)),
            ("touched, dropped", vec![(heal3, "classname", V::Raw(dropped)), (heal3, "solid", V::F(1.0)), (heal3, "owner", V::Raw(0)), (1, "health", V::F(10.0))], Call::Touch(heal3, 1)),
            // An item's life (`item_show`, `item_respawn`, the schedules,
            // `item_reset`): shown, hidden, waiting as a ghost or not, a
            // powerup's glow, bright items; back; due again with or
            // without a countdown, never, at once; reset by team and
            // state, still or not.
            ("item shown", vec![(heal2, "effects", V::F(2592.0 + 1.0)), (heal2, "strength_finished", V::F(0.0)), (heal2, "invincible_finished", V::F(0.0))], Call::EntArgs("item_show", heal2, &[[1.0, 0.0, 0.0]])),
            ("item hidden", vec![], Call::EntArgs("item_show", heal2, &[[-1.0, 0.0, 0.0]])),
            ("item waiting", vec![(0, "g_ghost_items", V::F(0.0))], Call::EntArgs("item_show", heal2, &[[0.0, 0.0, 0.0]])),
            ("item waiting as a ghost", vec![(0, "g_ghost_items", V::F(0.25))], Call::EntArgs("item_show", heal2, &[[0.0, 0.0, 0.0]])),
            ("item shown, strength", vec![(heal2, "strength_finished", V::F(30.0))], Call::EntArgs("item_show", heal2, &[[1.0, 0.0, 0.0]])),
            ("item shown, a shield", vec![(heal2, "strength_finished", V::F(0.0)), (heal2, "invincible_finished", V::F(30.0))], Call::EntArgs("item_show", heal2, &[[0.5, 0.0, 0.0]])),
            ("item shown bright", vec![(heal2, "invincible_finished", V::F(0.0)), (0, "g_fullbrightitems", V::F(1.0)), (0, "g_ghost_items", V::F(0.0))], Call::EntArgs("item_show", heal2, &[[1.0, 0.0, 0.0]])),
            ("item back", vec![(0, "g_fullbrightitems", V::F(0.0)), (heal2, "items", V::F(0.0))], Call::OnSelf("item_respawn", heal2)),
            ("item back, strength", vec![(heal2, "items", V::F(4194304.0))], Call::OnSelf("item_respawn", heal2)),
            ("item back, a shield", vec![(heal2, "items", V::F(16384.0))], Call::OnSelf("item_respawn", heal2)),
            ("item due", vec![(heal2, "items", V::F(0.0)), (heal2, "respawntime", V::F(15.0)), (heal2, "respawntimejitter", V::F(2.0)), (heal2, "flags", V::F(0.0))], Call::EntArgs("item_schedule_respawn", heal2, &[])),
            ("item due, a powerup", vec![(heal2, "flags", V::F(16384.0)), (heal2, "count", V::F(5.0))], Call::EntArgs("item_schedule_respawn", heal2, &[])),
            ("item due, a powerup soon", vec![(heal2, "respawntime", V::F(4.0)), (heal2, "respawntimejitter", V::F(0.0))], Call::EntArgs("item_schedule_respawn", heal2, &[])),
            ("item due in 10", vec![], Call::EntArgs("item_schedule_respawn_in", heal2, &[[10.0, 0.0, 0.0]])),
            ("item due in 9", vec![], Call::EntArgs("item_schedule_respawn_in", heal2, &[[9.0, 0.0, 0.0]])),
            ("item never back", vec![(heal2, "respawntime", V::F(-1.0))], Call::EntArgs("item_schedule_respawn", heal2, &[])),
            ("item back at once", vec![(heal2, "respawntime", V::F(0.0))], Call::EntArgs("item_schedule_respawn", heal2, &[])),
            ("item first due", vec![(heal2, "respawntime", V::F(20.0)), (heal2, "respawntimejitter", V::F(1.0)), (0, "map_starttime", V::At(5.0))], Call::EntArgs("item_schedule_initial_respawn", heal2, &[])),
            ("item first due, started", vec![(0, "map_starttime", V::At(-5.0))], Call::EntArgs("item_schedule_initial_respawn", heal2, &[])),
            ("item reset", vec![(heal2, "flags", V::F(0.0)), (heal2, "team", V::F(0.0)), (heal2, "state", V::F(0.0)), (heal2, "nextthink", V::At(3.0))], Call::OnSelf("item_reset", heal2)),
            ("item reset, taken", vec![(heal2, "state", V::F(1.0))], Call::OnSelf("item_reset", heal2)),
            ("item reset, a team's", vec![(heal2, "team", V::F(5.0)), (heal2, "state", V::F(0.0))], Call::OnSelf("item_reset", heal2)),
            ("item reset, a team's taken", vec![(heal2, "state", V::F(1.0))], Call::OnSelf("item_reset", heal2)),
            ("item reset, moving", vec![(heal2, "team", V::F(0.0)), (heal2, "state", V::F(0.0)), (heal2, "movetype", V::F(6.0)), (heal2, "spawnorigin_x", V::Plus(heal2, 3.0))], Call::OnSelf("item_reset", heal2)),
            ("item reset, a powerup", vec![(heal2, "flags", V::F(16384.0)), (0, "entity_per_player_entities", V::F(0.0))], Call::OnSelf("item_reset", heal2)),
            ("item reset, a powerup each", vec![(0, "entity_per_player_entities", V::F(1.0))], Call::OnSelf("item_reset", heal2)),
            ("item reset, done", vec![(0, "entity_per_player_entities", V::F(0.0)), (heal2, "flags", V::F(0.0)), (heal2, "movetype", V::F(0.0))], Call::OnSelf("item_reset", heal2)),
            ("touched, the weapon stays", vec![(0, "trace_fraction", V::F(1.0)), (0, "g_weapon_stay", V::F(1.0)), (1, "weapons", V::F(1.0)), (1, "health", V::F(10.0)), (weapon, "solid", V::F(1.0)), (weapon, "owner", V::Raw(0)), (weapon, "spawnshieldtime", V::F(1.0))], Call::Touch(weapon, 1)),
            ("no drop, kept", vec![(0, "trace_fraction", V::F(0.5)), (0, "trace_dpstartcontents", V::F(128.0)), (heal4, "targetname", V::Raw(target))], Call::Touch(heal4, 1)),
            ("no drop", vec![(0, "trace_fraction", V::F(0.5)), (0, "trace_dpstartcontents", V::F(128.0)), (heal4, "targetname", V::Raw(0))], Call::Touch(heal4, 1)),
            // A bot of no skill aiming at a far target: firing by chance.
            ("aim far", vec![(0, "bot_skill10", V::F(0.0)), (0, "bot_aggresskill", V::F(0.0)), (0, "trace_endpos_x", V::F(100000.0))], Call::AimDir(2, [1.0, 0.5, -0.2], 180.0)),
            ("aim far again", vec![(0, "bot_skill10", V::F(0.0)), (0, "bot_aggresskill", V::F(0.0)), (0, "trace_endpos_x", V::F(-100000.0))], Call::AimDir(3, [-1.0, 0.0, 0.3], 180.0)),
            // A shot of no speed (instant), and one that cannot get there.
            ("aim instantly", vec![], Call::Aim(2, [0.0, 0.0, 0.0, 0.0])),
            ("aim out of reach", vec![], Call::Aim(3, [1.0, 0.0, 0.001, 0.0])),
            // The wall ahead (the world) made something the bot must not
            // shoot through: damageable, but dead.
            ("aim blocked ahead", vec![(0, "takedamage", V::F(2.0)), (0, "deadflag", V::F(1.0))], Call::Aim(2, [2000.0, 0.0, 1.0, 0.0])),
            ("aim with the world back", vec![(0, "takedamage", V::F(0.0)), (0, "deadflag", V::F(0.0))], Call::Aim(4, [1000.0, 200.0, 2.0, 1.0])),
            // How visible a player is: an observer to itself and others, a
            // spectator, the dead, through the eyes of the one followed, a
            // teammate near, invisible near and far.
            ("alpha of an observer to itself", vec![(2, "classname", V::Str("observer"))], Call::Alpha(2, 2)),
            ("alpha of an observer", vec![], Call::Alpha(2, 3)),
            ("alpha of a spectator", vec![(2, "classname", V::Str("spectator"))], Call::Alpha(2, 3)),
            ("alpha of the dead", vec![(2, "classname", V::Copy(5)), (3, "deadflag", V::F(1.0))], Call::Alpha(3, 2)),
            // Seen through 5's eyes, a teammate near 3.
            (
                "alpha to one following",
                vec![(3, "deadflag", V::F(0.0)), (2, "clientcamera", V::Raw(4)), (2, "enemy", V::Raw(5)), (3, "clipgroup", V::F(7.0)), (5, "clipgroup", V::F(7.0)), (3, "origin_x", V::F(0.0)), (3, "origin_y", V::F(0.0)), (3, "origin_z", V::F(0.0)), (5, "origin_x", V::F(100.0)), (5, "origin_y", V::F(0.0)), (5, "origin_z", V::F(0.0))],
                Call::Alpha(3, 2),
            ),
            (
                "alpha of a teammate near",
                vec![(5, "clipgroup", V::F(0.0)), (2, "clientcamera", V::Raw(2)), (2, "clipgroup", V::F(5.0)), (3, "clipgroup", V::F(5.0)), (3, "origin_x", V::F(0.0)), (3, "origin_y", V::F(0.0)), (3, "origin_z", V::F(0.0)), (2, "origin_x", V::F(120.0)), (2, "origin_y", V::F(-40.0)), (2, "origin_z", V::F(0.0))],
                Call::Alpha(3, 2),
            ),
            ("alpha invisible near", vec![(3, "invisibility_finished", V::At(10.0)), (0, "g_powerup_invisibility_full_distance", V::F(500.0))], Call::Alpha(3, 2)),
            ("alpha invisible far", vec![(0, "g_powerup_invisibility_full_distance", V::F(50.0))], Call::Alpha(3, 2)),
            ("alpha invisible to itself", vec![(2, "clipgroup", V::F(0.0)), (3, "clipgroup", V::F(0.0))], Call::Alpha(3, 3)),
            ("alpha as before", vec![(3, "invisibility_finished", V::F(0.0)), (0, "g_powerup_invisibility_full_distance", V::F(0.0))], Call::Alpha(4, 2)),
            // A teammate 40 units away, faded to (40 + 10) / 330: too
            // faint to attack.
            (
                "attack a faint one",
                vec![(2, "clipgroup", V::F(5.0)), (3, "clipgroup", V::F(5.0)), (3, "origin_x", V::F(0.0)), (3, "origin_y", V::F(0.0)), (3, "origin_z", V::F(0.0)), (2, "origin_x", V::F(40.0)), (2, "origin_y", V::F(0.0)), (2, "origin_z", V::F(0.0))],
                Call::ShouldAttack(2, 3),
            ),
            ("attack one seen", vec![(2, "clipgroup", V::F(0.0)), (3, "clipgroup", V::F(0.0))], Call::ShouldAttack(2, 3)),
            // A bot and its enemy in water: their vertical speeds count.
            (
                "aim in water",
                vec![(2, "nextaim", V::F(0.0)), (2, "enemy", V::Raw(3)), (2, "waterlevel", V::F(2.0)), (3, "waterlevel", V::F(3.0)), (2, "velocity_z", V::F(-120.0)), (3, "velocity_z", V::F(75.0))],
                Call::OnSelf("havocbot_aim", 2),
            ),
            // The end of a client's frame: a blank name and a one-letter
            // one, then impulses
            // for a player, for the map vote and for an observer (last:
            // the bot stays one).
            ("blank name", vec![(2, "netname", V::Str(" "))], Call::OnSelf("PlayerPostThink", 2)),
            ("one-letter name", vec![(2, "netname", V::Str("1"))], Call::OnSelf("PlayerPostThink", 2)),
            ("player impulse", vec![(2, "classname", V::Copy(3)), (2, "impulse", V::F(10.0))], Call::OnSelf("PlayerPostThink", 2)),
            ("vote impulse", vec![(2, "map_finished", V::F(1.0)), (2, "impulse", V::F(1.0))], Call::OnSelf("PlayerPostThink", 2)),
            (
                "observer impulse",
                vec![(2, "map_finished", V::F(0.0)), (2, "classname", V::Str("observer")), (2, "impulse", V::F(1.0))],
                Call::OnSelf("PlayerPostThink", 2),
            ),
            // The ground under a player (`physics_update_status`), most
            // cases standing on another (1/32 above it, where DarkPlaces'
            // traces leave a standing box): a fast landing starts
            // skimming; the time without friction running out or not; the
            // CPMA double jump's timer in the air and on the ground; stuck
            // 10 units in the floor another player stands on (only the
            // map counts there); standing on one; skimming off
            // a ground it moves away from, or a double jump allowed there.
            // (Aggressor has no liquid: the water depths are not tried.)
            ("landing fast", vec![(2, "origin_x", V::Plus(1, 0.0)), (2, "origin_y", V::Plus(1, 0.0)), (2, "origin_z", V::Plus(1, 69.03125)), (0, "physics_flags", V::F(0.0)), (0, "physics_velocity_z", V::F(-400.0)), (0, "g_skimming_time", V::F(0.25))], Call::OnSelf("physics_update_status", 2)),
            ("no friction running out", vec![(0, "physics_have_doubjejump", V::F(0.0)), (0, "physics_nofriction", V::F(0.01))], Call::OnSelf("physics_update_status", 2)),
            ("no friction left", vec![(0, "physics_nofriction", V::F(1.0))], Call::OnSelf("physics_update_status", 2)),
            (
                "CPMA timer in the air",
                vec![(0, "g_cpmdoublejump", V::F(1.0)), (0, "physics_cpmdoublejump_time", V::F(0.5)), (0, "physics_flags", V::F(0.0))],
                Call::OnSelf("physics_update_status", 2),
            ),
            ("CPMA timer on the ground", vec![(0, "physics_cpmdoublejump_time", V::F(0.5)), (0, "physics_flags", V::F(512.0))], Call::OnSelf("physics_update_status", 2)),
            ("stuck in the floor", vec![(0, "g_cpmdoublejump", V::F(0.0)), (2, "origin_x", V::Plus(1, 0.0)), (2, "origin_y", V::Plus(1, 0.0)), (2, "origin_z", V::Plus(1, -10.0))], Call::OnSelf("physics_update_status", 2)),
            (
                "standing on a player",
                vec![(2, "origin_x", V::Plus(1, 0.0)), (2, "origin_y", V::Plus(1, 0.0)), (2, "origin_z", V::Plus(1, 69.03125)), (0, "physics_velocity_z", V::F(-100.0))],
                Call::OnSelf("physics_update_status", 2),
            ),
            (
                "skimming off a slope",
                vec![(2, "origin_x", V::Plus(1, 0.0)), (2, "origin_y", V::Plus(1, 0.0)), (2, "origin_z", V::Plus(1, 69.03125)), (0, "g_skimming_time", V::F(0.0)), (0, "physics_skimming", V::F(0.1)), (0, "physics_velocity_z", V::F(300.0))],
                Call::OnSelf("physics_update_status", 2),
            ),
            (
                "double jump off the ground",
                vec![(2, "origin_x", V::Plus(1, 0.0)), (2, "origin_y", V::Plus(1, 0.0)), (2, "origin_z", V::Plus(1, 69.03125)), (0, "physics_skimming", V::F(0.0)), (0, "physics_velocity_z", V::F(300.0)), (0, "physics_have_doubjejump", V::F(1.0)), (0, "g_doublejump_nopogostick", V::F(0.0))],
                Call::OnSelf("physics_update_status", 2),
            ),
            ("no double jump", vec![(0, "physics_have_doubjejump", V::F(0.0))], Call::OnSelf("physics_update_status", 2)),
            // The accelerations of a move (`physics_accelerate`,
            // `physics_air_accelerate`, `physics_aircontrol`), from a
            // speed set in `physics_velocity`: on the ground, QuakeWorld's
            // way and halfway uncapped; in the air with a negative side
            // friction (kept above the old speed, or not), a positive
            // one, and Quake 2's air acceleration; slowing down.
            ("ground acceleration", vec![(0, "physics_velocity_x", V::F(100.0)), (0, "physics_velocity_y", V::F(-50.0)), (0, "physics_velocity_z", V::F(3.0))], Call::Args("physics_accelerate", 2, &[[0.6, 0.8, 0.0], [320.0; 3], [320.0; 3], [15.0; 3], [1.0; 3], [0.0; 3]])),
            ("half uncapped acceleration", vec![], Call::Args("physics_accelerate", 2, &[[0.6, 0.8, 0.0], [320.0; 3], [100.0; 3], [2.0; 3], [0.5; 3], [0.0; 3]])),
            ("side friction kept above", vec![(0, "physics_velocity_x", V::F(100.0)), (0, "physics_velocity_y", V::F(400.0)), (0, "physics_velocity_z", V::F(0.0))], Call::Args("physics_accelerate", 2, &[[1.0, 0.0, 0.0], [30.0; 3], [30.0; 3], [1.0; 3], [0.95; 3], [-0.5; 3]])),
            ("side friction below", vec![(0, "physics_velocity_x", V::F(0.0)), (0, "physics_velocity_y", V::F(10.0)), (0, "physics_velocity_z", V::F(0.0))], Call::Args("physics_accelerate", 2, &[[1.0, 0.0, 0.0], [300.0; 3], [300.0; 3], [10.0; 3], [1.0; 3], [-0.5; 3]])),
            ("side friction", vec![(0, "sv_gameplayfix_q2airaccelerate", V::F(1.0))], Call::Args("physics_accelerate", 2, &[[0.0, 1.0, 0.0], [30.0; 3], [99.0; 3], [1.0; 3], [0.95; 3], [0.02; 3]])),
            ("slowing down", vec![(0, "sv_gameplayfix_q2airaccelerate", V::F(0.0))], Call::Args("physics_accelerate", 2, &[[0.6, 0.8, 0.0], [0.0; 3], [0.0; 3], [15.0; 3], [1.0; 3], [0.0; 3]])),
            ("straight up", vec![(0, "physics_velocity_x", V::F(0.0)), (0, "physics_velocity_y", V::F(0.0))], Call::Args("physics_accelerate", 2, &[[0.0, 0.0, 1.0], [200.0; 3], [200.0; 3], [15.0; 3], [1.0; 3], [0.0; 3]])),
            // Warsow's bunny hopping: no wish, faster than now, keeping
            // up, and turning back (a ratio below 1).
            (
                "bunny without a wish",
                vec![(0, "physics_velocity_x", V::F(500.0)), (0, "physics_velocity_y", V::F(20.0)), (0, "sv_warsowbunny_turnaccel", V::F(9.0)), (0, "sv_warsowbunny_airforwardaccel", V::F(1.00001)), (0, "sv_warsowbunny_topspeed", V::F(925.0)), (0, "sv_warsowbunny_accel", V::F(0.1593)), (0, "sv_warsowbunny_backtosideratio", V::F(0.8))],
                Call::Args("physics_air_accelerate", 2, &[[1.0, 0.0, 0.0], [0.0; 3]]),
            ),
            ("bunny faster", vec![], Call::Args("physics_air_accelerate", 2, &[[0.8, 0.6, 0.0], [900.0; 3]])),
            ("bunny keeping up", vec![], Call::Args("physics_air_accelerate", 2, &[[0.8, 0.6, 0.0], [320.0; 3]])),
            ("bunny turning back", vec![], Call::Args("physics_air_accelerate", 2, &[[-0.6, 0.8, 0.0], [320.0; 3]])),
            ("bunny turning back whole", vec![(0, "sv_warsowbunny_backtosideratio", V::F(1.0))], Call::Args("physics_air_accelerate", 2, &[[-0.6, 0.8, 0.0], [320.0; 3]])),
            // Air control: only straight forward or backward, turning
            // only towards a direction ahead.
            ("air control sideways", vec![(0, "sv_aircontrol", V::F(100.0)), (0, "physics_movement_x", V::F(320.0)), (0, "physics_movement_y", V::F(320.0))], Call::Args("physics_aircontrol", 2, &[[0.6, 0.8, 0.0], [320.0; 3]])),
            ("air control standing", vec![(0, "physics_movement_x", V::F(0.0)), (0, "physics_movement_y", V::F(0.0))], Call::Args("physics_aircontrol", 2, &[[0.6, 0.8, 0.0], [320.0; 3]])),
            ("air control ahead", vec![(0, "physics_movement_x", V::F(320.0)), (0, "physics_velocity_z", V::F(-80.0))], Call::Args("physics_aircontrol", 2, &[[0.6, 0.8, 0.0], [320.0; 3]])),
            ("air control behind", vec![], Call::Args("physics_aircontrol", 2, &[[-1.0, 0.0, 0.0], [320.0; 3]])),
            ("air control off", vec![(0, "sv_aircontrol", V::F(0.0)), (0, "sv_warsowbunny_turnaccel", V::F(0.0))], Call::Args("physics_aircontrol", 2, &[[0.0, 1.0, 0.0], [320.0; 3]])),
            // Out of the water (`physics_check_water_jump`), wherever a
            // bot faces; still on a ladder (`physics_check_ladder_surface`,
            // `aggressor` has none: the normal cleared), dead or alive.
            ("water jump", vec![], Call::OnSelf("physics_check_water_jump", 2)),
            ("water jump facing up", vec![(2, "angles_x", V::F(-80.0))], Call::OnSelf("physics_check_water_jump", 3)),
            // Facing a wall of `aggressor` (north-west of -407.5 10.2):
            // 57 up, the waist against it and the eyes clear of it (found
            // by scanning), or at 0 both against it.
            (
                "water jump at a ledge",
                vec![(3, "origin_x", V::F(-407.5)), (3, "origin_y", V::F(10.2)), (3, "origin_z", V::F(57.0)), (3, "mins_z", V::F(-24.0)), (3, "maxs_z", V::F(45.0)), (3, "angles_x", V::F(0.0)), (3, "angles_y", V::F(135.0)), (0, "physics_flags", V::F(4096.0))],
                Call::OnSelf("physics_check_water_jump", 3),
            ),
            ("water jump at a wall", vec![(3, "origin_x", V::F(-407.5)), (3, "origin_y", V::F(10.2)), (3, "origin_z", V::F(0.0)), (3, "angles_y", V::F(135.0))], Call::OnSelf("physics_check_water_jump", 3)),
            // Jumps (`physics_player_jump`) bots do not make: CPMA's quick
            // double jump on a ground left or met, a slick ground that
            // forbids jumping, the button not let go without pogo-stick.
            (
                "CPMA double jump leaving",
                vec![(0, "physics_waterlevel", V::F(0.0)), (0, "physics_cantjump", V::F(0.0)), (0, "physics_movetype", V::F(3.0)), (0, "g_walljump", V::F(0.0)), (0, "g_doublejump", V::F(0.0)), (0, "physics_flags", V::F(4608.0)), (0, "g_cpmdoublejump", V::F(1.0)), (0, "physics_cpmdoublejump_time", V::F(0.2)), (0, "physics_groundvelocity_dotproduct", V::F(1.0)), (0, "physics_velocity_z", V::F(50.0))],
                Call::OnSelf("physics_player_jump", 2),
            ),
            (
                "CPMA double jump meeting",
                vec![(0, "physics_waterlevel", V::F(0.0)), (0, "physics_movetype", V::F(3.0)), (0, "physics_flags", V::F(4608.0)), (0, "g_cpmdoublejump", V::F(1.0)), (0, "physics_cpmdoublejump_time", V::F(0.2)), (0, "physics_groundvelocity_dotproduct", V::F(-1.0)), (0, "physics_velocity_z", V::F(-20.0))],
                Call::OnSelf("physics_player_jump", 2),
            ),
            (
                "no jump on slick",
                vec![(0, "g_cpmdoublejump", V::F(0.0)), (0, "physics_waterlevel", V::F(0.0)), (0, "physics_movetype", V::F(3.0)), (0, "physics_flags", V::F(524288.0 + 4096.0)), (0, "g_slicksurfaces_allowjump", V::F(0.0))],
                Call::OnSelf("physics_player_jump", 2),
            ),
            ("no jump held", vec![(0, "physics_waterlevel", V::F(0.0)), (0, "physics_movetype", V::F(3.0)), (0, "physics_flags", V::F(512.0)), (0, "sv_pogostick", V::F(0.0))], Call::OnSelf("physics_player_jump", 2)),
            ("ladder surface", vec![(0, "physics_deadflag", V::F(0.0)), (0, "physics_ladder_normal_x", V::F(1.0))], Call::OnSelf("physics_check_ladder_surface", 2)),
            ("ladder surface dead", vec![(0, "physics_deadflag", V::F(1.0)), (0, "physics_ladder_normal_y", V::F(-1.0))], Call::OnSelf("physics_check_ladder_surface", 2)),
            // Pushes (`push_touch`, player 2 walking into player 3):
            // sideways, hurting, landing on top, the wrong way, a
            // factor of 0 on what can't be hurt, two triggers.
            (
                "push sideways",
                vec![(0, "g_push_damage", V::F(0.0)), (2, "pushfactor", V::F(1.0)), (3, "pushfactor", V::F(1.5)), (2, "velocity_x", V::F(400.0)), (2, "velocity_y", V::F(30.0)), (3, "velocity_x", V::F(50.0)), (0, "trace_plane_normal_x", V::F(-1.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(0.0))],
                Call::TouchBy("push_touch", 2, 3),
            ),
            (
                "push hurting",
                vec![(0, "g_push_damage", V::F(10.0)), (0, "g_push_damage_speed", V::F(100.0)), (3, "spawnshieldtime", V::F(0.0)), (3, "health", V::F(150.0)), (2, "pushfactor", V::F(1.0)), (3, "pushfactor", V::F(0.8)), (2, "velocity_x", V::F(500.0)), (2, "velocity_y", V::F(-20.0)), (3, "velocity_x", V::F(0.0)), (0, "trace_plane_normal_x", V::F(-0.8)), (0, "trace_plane_normal_y", V::F(0.6)), (0, "trace_plane_normal_z", V::F(0.0))],
                Call::TouchBy("push_touch", 2, 3),
            ),
            (
                "push trampling",
                vec![(0, "g_push_trampledamage", V::F(5.0)), (0, "g_push_trampledamage_speed", V::F(200.0)), (3, "spawnshieldtime", V::F(0.0)), (3, "health", V::F(150.0)), (2, "pushfactor", V::F(1.0)), (3, "pushfactor", V::F(1.0)), (2, "velocity_x", V::F(100.0)), (2, "velocity_y", V::F(0.0)), (2, "velocity_z", V::F(-700.0)), (3, "velocity_z", V::F(0.0)), (0, "trace_plane_normal_x", V::F(0.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(1.0))],
                Call::TouchBy("push_touch", 2, 3),
            ),
            (
                "push trampling softly",
                vec![(0, "g_push_trampledamage", V::F(5.0)), (0, "g_push_trampledamage_speed", V::F(2000.0)), (2, "pushfactor", V::F(1.0)), (3, "pushfactor", V::F(1.0)), (2, "velocity_x", V::F(100.0)), (2, "velocity_z", V::F(-300.0)), (0, "trace_plane_normal_x", V::F(0.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(1.0))],
                Call::TouchBy("push_touch", 2, 3),
            ),
            (
                "push the wrong way",
                vec![(0, "g_push_damage", V::F(0.0)), (2, "pushfactor", V::F(1.0)), (3, "pushfactor", V::F(1.0)), (2, "velocity_x", V::F(400.0)), (0, "trace_plane_normal_x", V::F(1.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(0.0))],
                Call::TouchBy("push_touch", 2, 3),
            ),
            (
                "push outrun",
                vec![(0, "g_push_damage", V::F(0.0)), (2, "pushfactor", V::F(0.5)), (3, "pushfactor", V::F(0.5)), (2, "velocity_x", V::F(100.0)), (3, "velocity_x", V::F(900.0)), (0, "trace_plane_normal_x", V::F(-1.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(0.0))],
                Call::TouchBy("push_touch", 2, 3),
            ),
            (
                "push without factor",
                vec![(0, "g_push_damage", V::F(0.0)), (2, "pushfactor", V::F(0.0)), (3, "pushfactor", V::F(1.0)), (3, "takedamage", V::F(0.0)), (2, "velocity_x", V::F(400.0)), (0, "trace_plane_normal_x", V::F(-1.0))],
                Call::TouchBy("push_touch", 2, 3),
            ),
            (
                "push without factor, hurt",
                vec![(0, "g_push_damage", V::F(10.0)), (0, "g_push_damage_speed", V::F(100.0)), (2, "pushfactor", V::F(1.0)), (3, "pushfactor", V::F(0.0)), (3, "takedamage", V::F(2.0)), (3, "spawnshieldtime", V::F(0.0)), (3, "health", V::F(150.0)), (2, "velocity_x", V::F(400.0)), (0, "trace_plane_normal_x", V::F(-1.0))],
                Call::TouchBy("push_touch", 2, 3),
            ),
            (
                "push between triggers, at once",
                vec![(0, "g_push_damage", V::F(0.0)), (2, "pushfactor", V::F(1.0)), (3, "pushfactor", V::F(1.0)), (2, "solid", V::F(1.0)), (3, "solid", V::F(1.0)), (2, "velocity_x", V::F(400.0)), (0, "trace_plane_normal_x", V::F(-1.0))],
                Call::TouchBy("push_touch", 2, 3),
            ),
            (
                "push with a factor above 1",
                vec![(0, "g_push_damage", V::F(0.0)), (2, "solid", V::F(3.0)), (3, "solid", V::F(3.0)), (2, "pushfactor", V::F(0.25)), (3, "pushfactor", V::F(1.0)), (2, "velocity_x", V::F(400.0)), (2, "velocity_y", V::F(0.0)), (3, "velocity_x", V::F(0.0)), (0, "trace_plane_normal_x", V::F(-1.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(0.0))],
                Call::TouchBy("push_touch", 2, 3),
            ),
            (
                "push from a trigger, at once",
                vec![(0, "g_push_damage", V::F(0.0)), (2, "pushfactor", V::F(1.0)), (3, "pushfactor", V::F(1.0)), (2, "solid", V::F(1.0)), (3, "solid", V::F(3.0)), (2, "velocity_x", V::F(400.0)), (0, "trace_plane_normal_x", V::F(-1.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(0.0))],
                Call::TouchBy("push_touch", 2, 3),
            ),
            (
                "push of what can't be hurt, at once",
                vec![(0, "g_push_damage", V::F(10.0)), (0, "g_push_damage_speed", V::F(100.0)), (2, "solid", V::F(3.0)), (3, "solid", V::F(3.0)), (2, "pushfactor", V::F(1.0)), (3, "pushfactor", V::F(1.0)), (3, "takedamage", V::F(0.0)), (2, "velocity_x", V::F(500.0)), (2, "velocity_y", V::F(0.0)), (3, "velocity_x", V::F(0.0)), (0, "trace_plane_normal_x", V::F(-1.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(0.0))],
                Call::TouchBy("push_touch", 2, 3),
            ),
            ("push, player 3 hurt again", vec![(0, "g_push_damage", V::F(0.0)), (3, "takedamage", V::F(2.0)), (2, "velocity_x", V::F(100.0)), (0, "trace_plane_normal_x", V::F(-1.0))], Call::TouchBy("push_touch", 2, 3)),
            ("push of nothing", vec![(2, "solid", V::F(3.0)), (3, "solid", V::F(3.0)), (2, "velocity_x", V::F(400.0))], Call::TouchBy("push_touch", 2, 0)),
            (
                "push by an owned pusher, at once",
                vec![(0, "g_push_damage", V::F(10.0)), (0, "g_push_damage_speed", V::F(100.0)), (3, "spawnshieldtime", V::F(0.0)), (3, "health", V::F(150.0)), (2, "owner", V::Ent(4)), (2, "pushfactor", V::F(1.0)), (3, "pushfactor", V::F(1.0)), (2, "velocity_x", V::F(600.0)), (0, "trace_plane_normal_x", V::F(-1.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(0.0))],
                Call::TouchBy("push_touch", 2, 3),
            ),
            ("push owner back", vec![(2, "owner", V::Raw(owner2))], Call::Args("math_boxes_overlap", 2, &[[0.0; 3], [1.0; 3], [2.0; 3], [3.0; 3]])),
            // What a move hits (`physics_impact`): nothing, player 3
            // (both touches), skimming, an item, a touch that changes the
            // speed (a pusher hurting).
            ("impact on nothing", vec![(0, "trace_ent", V::Raw(0)), (0, "physics_velocity_x", V::F(300.0))], Call::OnSelf("physics_impact", 2)),
            (
                "impact on player 3",
                vec![(0, "g_push_damage", V::F(0.0)), (0, "trace_ent", V::Ent(3)), (0, "trace_fraction", V::F(0.25)), (0, "physics_skimming", V::F(0.0)), (0, "physics_velocity_x", V::F(350.0)), (0, "physics_velocity_y", V::F(10.0)), (0, "physics_velocity_z", V::F(0.0)), (0, "trace_plane_normal_x", V::F(-1.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(0.0)), (0, "trace_dphitcontents", V::F(1.0)), (0, "trace_dpstartcontents", V::F(1.0)), (0, "trace_dphitq3surfaceflags", V::F(16.0))],
                Call::OnSelf("physics_impact", 2),
            ),
            (
                "impact skimming",
                vec![(0, "g_push_damage", V::F(0.0)), (0, "trace_ent", V::Ent(3)), (0, "physics_skimming", V::F(0.5)), (0, "physics_velocity_x", V::F(200.0)), (0, "trace_plane_normal_x", V::F(-0.6)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(0.8))],
                Call::OnSelf("physics_impact", 2),
            ),
            (
                "impact hurting",
                vec![(0, "g_push_damage", V::F(10.0)), (0, "g_push_damage_speed", V::F(100.0)), (3, "spawnshieldtime", V::F(0.0)), (3, "health", V::F(150.0)), (0, "trace_ent", V::Ent(3)), (0, "physics_skimming", V::F(0.0)), (0, "physics_velocity_x", V::F(-500.0)), (0, "physics_velocity_y", V::F(0.0)), (0, "physics_velocity_z", V::F(0.0)), (0, "trace_plane_normal_x", V::F(1.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(0.0))],
                Call::OnSelf("physics_impact", 2),
            ),
            ("impact on an item", vec![(0, "trace_ent", V::Raw(heal2)), (0, "physics_velocity_x", V::F(100.0)), (2, "health", V::F(50.0))], Call::OnSelf("physics_impact", 2)),
            ("impact without touch, at once", vec![(2, "touch", V::Raw(0)), (0, "trace_ent", V::Ent(4)), (0, "physics_velocity_x", V::F(100.0))], Call::OnSelf("physics_impact", 2)),
            ("impact touch back", vec![(2, "touch", V::Copy(3))], Call::Args("math_boxes_overlap", 2, &[[0.0; 3], [1.0; 3], [1.0; 3], [3.0; 3]])),
            // A rocket hit: its touch explodes it, whose traces change
            // the trace's globals, put back after.
            ("physics_impact, a rocket fired, at once", vec![(4, "ammo_rockets", V::F(100.0)), (4, "items", V::F(0.0))], Call::OnSelf("weapon_rocketlauncher_attack", 4)),
            (
                "physics_impact, on the rocket",
                vec![(0, "trace_ent", V::Ent(ROCKET | 4)), (0, "trace_fraction", V::F(0.3)), (0, "physics_skimming", V::F(0.0)), (0, "physics_velocity_x", V::F(300.0)), (0, "physics_velocity_y", V::F(0.0)), (0, "physics_velocity_z", V::F(0.0)), (0, "trace_plane_normal_x", V::F(-1.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(0.0)), (2, "spawnshieldtime", V::F(0.0))],
                Call::OnSelf("physics_impact", 2),
            ),
            // Boxes (`math_boxes_overlap`): apart, touching, inside,
            // apart on z only, a NaN corner.
            ("boxes apart", vec![], Call::Args("math_boxes_overlap", 2, &[[0.0; 3], [1.0; 3], [2.0; 3], [3.0; 3]])),
            ("boxes touching", vec![], Call::Args("math_boxes_overlap", 2, &[[0.0; 3], [1.0; 3], [1.0; 3], [3.0; 3]])),
            ("boxes touching the other way", vec![], Call::Args("math_boxes_overlap", 2, &[[2.0; 3], [3.0; 3], [0.0; 3], [2.0; 3]])),
            ("boxes inside", vec![], Call::Args("math_boxes_overlap", 2, &[[-5.0; 3], [5.0; 3], [-1.0; 3], [1.0; 3]])),
            ("boxes apart on z", vec![], Call::Args("math_boxes_overlap", 2, &[[0.0; 3], [4.0, 4.0, 1.0], [1.0, 1.0, 2.0], [3.0; 3]])),
            ("boxes apart on y", vec![], Call::Args("math_boxes_overlap", 2, &[[0.0, 5.0, 0.0], [4.0, 6.0, 4.0], [1.0; 3], [3.0; 3]])),
            ("boxes with a NaN", vec![], Call::Args("math_boxes_overlap", 2, &[[0.0; 3], [f32::NAN, 4.0, 4.0], [1.0; 3], [3.0; 3]])),
            // In the air (`physics_is_flying`): on the ground, slick,
            // in water, flying.
            ("is flying on the ground", vec![(3, "flags", V::F(520.0)), (3, "waterlevel", V::F(0.0))], Call::Args("physics_is_flying", 2, &[[E3, 0.0, 0.0]])),
            ("is flying on slick", vec![(3, "flags", V::F(524296.0)), (3, "waterlevel", V::F(0.0))], Call::Args("physics_is_flying", 2, &[[E3, 0.0, 0.0]])),
            ("is flying in water", vec![(3, "flags", V::F(8.0)), (3, "waterlevel", V::F(2.0))], Call::Args("physics_is_flying", 2, &[[E3, 0.0, 0.0]])),
            ("is flying", vec![(3, "flags", V::F(8.0)), (3, "waterlevel", V::F(0.0))], Call::Args("physics_is_flying", 2, &[[E3, 0.0, 0.0]])),
            // A physics profile's abilities (`physics_abilities_start`
            // and `_end`): player 2's profile an item with abilities for
            // a while (its moves then use them), then its own again.
            (
                "abilities start, at once",
                vec![(2, "player_physic", V::Raw(heal3)), (heal3, "abilities", V::F(7.0)), (0, "g_dodging", V::F(0.0)), (0, "g_walljump", V::F(0.0)), (0, "g_doublejump", V::F(0.0)), (0, "g_climb", V::F(1.0)), (0, "physics_abilities_saved", V::F(0.0))],
                Call::OnSelf("physics_abilities_start", 2),
            ),
            ("abilities end", vec![], Call::OnSelf("physics_abilities_end", 2)),
            ("abilities end again", vec![(0, "g_climb", V::F(0.0))], Call::OnSelf("physics_abilities_end", 2)),
            ("abilities none", vec![(heal3, "abilities", V::F(0.0)), (0, "g_dodging", V::F(1.0))], Call::OnSelf("physics_abilities_start", 2)),
            ("abilities of a dodger", vec![(heal3, "abilities", V::F(2.0))], Call::OnSelf("physics_abilities_start", 2)),
            (
                "abilities profile back",
                vec![(2, "player_physic", V::Raw(physic2)), (0, "physics_abilities_saved", V::F(0.0)), (0, "g_dodging", V::F(abilities[0])), (0, "g_walljump", V::F(abilities[1])), (0, "g_doublejump", V::F(abilities[2])), (0, "g_climb", V::F(abilities[3]))],
                Call::OnSelf("physics_abilities_end", 2),
            ),
            // A player's info entity (`player_info_think`): unchanged,
            // each part changed in turn, the health within the rounding.
            ("player info unchanged", vec![], Call::OnSelf("player_info_think", ENTCS | 2)),
            (
                "player info all changed",
                vec![(ENTCS | 2, "SendFlags", V::F(0.0)), (ENTCS | 2, "enemy", V::Raw(0)), (ENTCS | 2, "origin_x", V::F(12345.0)), (ENTCS | 2, "angles_y", V::F(77.0)), (ENTCS | 2, "view_ofs_z", V::F(-3.0)), (ENTCS | 2, "health", V::F(3.5))],
                Call::OnSelf("player_info_think", ENTCS | 2),
            ),
            ("player info y", vec![(ENTCS | 2, "SendFlags", V::F(0.0)), (ENTCS | 2, "origin_y", V::F(-999.0))], Call::OnSelf("player_info_think", ENTCS | 2)),
            ("player info z", vec![(ENTCS | 2, "SendFlags", V::F(0.0)), (ENTCS | 2, "origin_z", V::F(999.0))], Call::OnSelf("player_info_think", ENTCS | 2)),
            ("player info yaw", vec![(ENTCS | 2, "SendFlags", V::F(32.0)), (ENTCS | 2, "angles_y", V::Plus(2, 1.0))], Call::OnSelf("player_info_think", ENTCS | 2)),
            ("player info top", vec![(ENTCS | 2, "SendFlags", V::F(0.0)), (ENTCS | 2, "view_ofs_z", V::F(1.0))], Call::OnSelf("player_info_think", ENTCS | 2)),
            ("player info armour", vec![(ENTCS | 2, "SendFlags", V::F(0.0)), (2, "armorvalue", V::F(25.0)), (ENTCS | 2, "armorvalue", V::F(26.0))], Call::OnSelf("player_info_think", ENTCS | 2)),
            // The info follows the body the others see, which takes the
            // player's health and armour in `player_post_think`.
            ("player info, body synced, at once", vec![(2, "health", V::F(80.0)), (2, "armorvalue", V::F(25.0))], Call::OnSelf("player_post_think", 2)),
            ("player info armour rounded", vec![(ENTCS | 2, "SendFlags", V::F(0.0)), (ENTCS | 2, "health", V::F(80.0)), (ENTCS | 2, "armorvalue", V::F(25.75))], Call::OnSelf("player_info_think", ENTCS | 2)),
            ("player info, body synced again, at once", vec![(2, "health", V::F(80.0)), (2, "armorvalue", V::F(25.0))], Call::OnSelf("player_post_think", 2)),
            ("player info health rounded", vec![(ENTCS | 2, "SendFlags", V::F(0.0)), (ENTCS | 2, "health", V::F(80.5)), (ENTCS | 2, "armorvalue", V::F(25.0))], Call::OnSelf("player_info_think", ENTCS | 2)),
            // The chat bubble (`chat_bubble_think`): typing, shown or
            // hidden already, stopped; removed once its player changed
            // bodies or left.
            // A bubble of its own first: an earlier case may have
            // replaced the body the last one followed.
            ("chat bubble made", vec![], Call::OnSelf("chat_bubble_spawn", 2)),
            ("chat bubble typing", vec![(2, "buttonchat", V::F(1.0)), (BUBBLE | 2, "effects", V::F(16.0 + 4194304.0))], Call::OnSelf("chat_bubble_think", BUBBLE | 2)),
            ("chat bubble shown", vec![(2, "buttonchat", V::F(1.0)), (BUBBLE | 2, "effects", V::F(4194304.0)), (2, "maxs_z", V::F(40.0))], Call::OnSelf("chat_bubble_think", BUBBLE | 2)),
            ("chat bubble of an observer typing, at once", vec![(2, "classname", V::Str("observer")), (2, "buttonchat", V::F(1.0)), (BUBBLE | 2, "effects", V::F(4194304.0))], Call::OnSelf("chat_bubble_think", BUBBLE | 2)),
            ("chat bubble of a player again", vec![(2, "classname", V::Str("player")), (2, "buttonchat", V::F(1.0)), (BUBBLE | 2, "effects", V::F(4194304.0))], Call::OnSelf("chat_bubble_think", BUBBLE | 2)),
            ("chat bubble stopped", vec![(2, "buttonchat", V::F(0.0)), (BUBBLE | 2, "effects", V::F(4194304.0))], Call::OnSelf("chat_bubble_think", BUBBLE | 2)),
            ("chat bubble hidden", vec![(2, "buttonchat", V::F(0.0)), (BUBBLE | 2, "effects", V::F(16.0))], Call::OnSelf("chat_bubble_think", BUBBLE | 2)),
            ("chat bubble of another body, at once", vec![(BUBBLE | 3, "tag_entity", V::Raw(0))], Call::OnSelf("chat_bubble_think", BUBBLE | 3)),
            ("chat bubble of a player gone", vec![(BUBBLE | 2, "playerid", V::F(-1.0))], Call::OnSelf("chat_bubble_think", BUBBLE | 2)),
            // Burning (`fire_is_burning`, `fire_apply_effect`).
            ("fire burning", vec![(3, "fire_endtime", V::At(5.0)), (3, "effects", V::F(0.0))], Call::Args("fire_apply_effect", 2, &[[E3, 0.0, 0.0]])),
            ("fire burnt out", vec![(3, "fire_endtime", V::At(-1.0)), (3, "effects", V::F(1024.0 + 8.0))], Call::Args("fire_apply_effect", 2, &[[E3, 0.0, 0.0]])),
            ("fire ends now", vec![(3, "fire_endtime", V::At(0.0)), (3, "effects", V::F(1024.0))], Call::Args("fire_is_burning", 2, &[[E3, 0.0, 0.0]])),
            ("fire is burning", vec![(3, "fire_endtime", V::At(0.5))], Call::Args("fire_is_burning", 2, &[[E3, 0.0, 0.0]])),
            // Player 2, an observer since "alpha of an observer" with no
            // weapon entity (a case gave it back only its classname),
            // put back in the game for the weapons' cases below.
            ("player 2 back, for the weapons", vec![(2, "classname", V::Str("player"))], Call::OnSelf("PutClientInServer", 2)),
            // The melee buttons (`weapon_melee_player_think`).
            (
                "melee by the hook button",
                vec![(0, "g_balance_melee", V::F(1.0)), (0, "g_balance_melee_button_reload", V::F(0.0)), (0, "g_balance_melee_allow_crouched", V::F(1.0)), (0, "g_balance_melee_button_hook", V::F(1.0)), (0, "g_balance_melee_button_use", V::F(0.0)), (2, "button6", V::F(1.0)), (2, "buttonuse", V::F(0.0))],
                Call::OnSelf("weapon_melee_player_think", 2),
            ),
            (
                "melee by the use button",
                vec![(0, "g_balance_melee_button_hook", V::F(0.0)), (0, "g_balance_melee_button_use", V::F(1.0)), (2, "button6", V::F(0.0)), (2, "buttonuse", V::F(1.0))],
                Call::OnSelf("weapon_melee_player_think", 2),
            ),
            (
                "melee by a button not set",
                vec![(0, "g_balance_melee_button_hook", V::F(0.0)), (0, "g_balance_melee_button_use", V::F(1.0)), (2, "button6", V::F(1.0)), (2, "buttonuse", V::F(0.0))],
                Call::OnSelf("weapon_melee_player_think", 2),
            ),
            (
                "melee without buttons",
                vec![(0, "g_balance_melee_button_hook", V::F(1.0)), (0, "g_balance_melee_button_use", V::F(1.0)), (2, "button6", V::F(0.0)), (2, "buttonuse", V::F(0.0))],
                Call::OnSelf("weapon_melee_player_think", 2),
            ),
            // The chain's next first (here clearing the winners).
            (
                "melee, the next first",
                vec![(0, "weapon_melee_player_think_next", V::Fn("world_winners_clear")), (3, "winning", V::F(1.0)), (2, "button6", V::F(0.0)), (2, "buttonuse", V::F(0.0))],
                Call::OnSelf("weapon_melee_player_think", 2),
            ),
            ("melee, not by reload", vec![(0, "g_balance_melee_button_hook", V::F(1.0)), (2, "button6", V::F(1.0)), (0, "g_balance_melee_button_reload", V::F(0.0))], Call::OnSelf("weapon_melee_player_think", 2)),
            ("melee, its next back", vec![(0, "weapon_melee_player_think_next", V::Fn("stdproc_nothing")), (0, "g_balance_melee", V::F(0.0)), (2, "button6", V::F(0.0))], Call::OnSelf("weapon_melee_player_think", 2)),
            // A melee strike or kick (`weapon_melee_attack_check`,
            // `weapon_melee_attack`), its ticks, ready again.
            ("melee check, a strike", vec![(0, "g_balance_melee", V::F(1.0)), (0, "g_balance_melee_damage", V::F(30.0)), (0, "g_balance_melee_onehit", V::F(0.0)), (0, "g_balance_melee_distance", V::F(4000.0)), (2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (2, "weapon_think", V::Fn("weapon_ready")), (WEAPON | 2, "state", V::F(4.0))], Call::OnSelf("weapon_melee_attack_check", 2)),
            ("melee check, switching", vec![(2, "switchweapon", V::F(3.0))], Call::OnSelf("weapon_melee_attack_check", 2)),
            ("melee check, no weapon", vec![(2, "weapon", V::F(0.0)), (2, "switchweapon", V::F(0.0))], Call::OnSelf("weapon_melee_attack_check", 2)),
            ("melee check, a kick", vec![(0, "g_balance_melee", V::F(2.0)), (0, "g_balance_melee_kick_damage", V::F(20.0)), (0, "g_balance_melee_kick_force_up", V::F(100.0)), (0, "g_balance_melee_kick_onehit", V::F(1.0))], Call::OnSelf("weapon_melee_attack_check", 2)),
            ("melee check, busy", vec![(0, "g_balance_melee", V::F(1.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (2, "weapon_think", V::Fn("weapon_melee_ready"))], Call::OnSelf("weapon_melee_attack_check", 2)),
            ("melee, one hit", vec![(0, "g_balance_melee_onehit", V::F(1.0))], Call::Args("weapon_melee_attack", 2, &[[1.0; 3], [0.0; 3], [0.0; 3]])),
            ("melee, extra damage", vec![(0, "g_balance_melee_onehit", V::F(0.0))], Call::Args("weapon_melee_attack", 2, &[[1.0; 3], [40.0; 3], [0.0; 3]])),
            ("melee, a kick, extra damage", vec![(0, "g_balance_melee", V::F(2.0))], Call::Args("weapon_melee_attack", 2, &[[2.0; 3], [15.0; 3], [0.0; 3]])),
            ("melee, a kick", vec![], Call::Args("weapon_melee_attack", 2, &[[2.0; 3], [0.0; 3], [0.0; 3]])),
            ("melee, ready", vec![(0, "g_balance_melee", V::F(0.0))], Call::OnSelf("weapon_melee_ready", 2)),
            // The grappling hook (`server/hook.qc`), off the plugin
            // chains in these games: its chains' next functions do
            // nothing. Player 2 throws it with the hook button
            // (`g_grappling_hook`), holds it, and it flies, sends,
            // touches, latches on to player 4, hurts it, is let go.
            (
                "hook, thrown off-hand",
                vec![
                    (0, "hook_player_think_next", V::Fn("stdproc_nothing")),
                    (0, "hook_player_clear_next", V::Fn("stdproc_nothing")),
                    (0, "hook_damage_mods_set_next", V::Fn("stdproc_nothing")),
                    (0, "hook_client_connect_real_next", V::Fn("stdproc_nothing")),
                    (0, "hook_entity_pre_spawn_next", V::Fn("stdproc_nothing")),
                    (0, "g_grappling_hook", V::F(1.0)),
                    (0, "g_balance_grapplehook_speed_fly", V::F(1800.0)),
                    (0, "g_balance_grapplehook_health", V::F(50.0)),
                    (0, "g_balance_grapplehook_gravity", V::F(0.0)),
                    (2, "health", V::F(150.0)),
                    (2, "deadflag", V::F(0.0)),
                    (2, "weapon", V::F(2.0)),
                    (2, "switchweapon", V::F(2.0)),
                    (2, "button6", V::F(1.0)),
                    (2, "button5", V::F(0.0)),
                    (2, "hook_state", V::F(0.0)),
                    (2, "hook_switchweapon", V::F(0.0)),
                ],
                Call::OnSelf("hook_player_think", 2),
            ),
            ("hook, held, crouching", vec![(2, "button5", V::F(1.0))], Call::OnSelf("hook_player_think", 2)),
            ("hook think, teleported", vec![(2, "button5", V::F(0.0)), (2, "teleport_time", V::At(0.0))], Call::OnSelf("hook_think", HOOK | HOOK2 | 2)),
            ("hook sent to its owner", vec![], Call::Args("hook_send", HOOK | HOOK2 | 2, &[[E2, 0.0, 0.0], [31.0, 0.0, 0.0]])),
            ("hook sent to another, the hook weapon", vec![(2, "weapon", V::F(12.0))], Call::Args("hook_send", HOOK | HOOK2 | 2, &[[E4, 0.0, 0.0], [255.0, 0.0, 0.0]])),
            ("hook sent, nothing", vec![(2, "weapon", V::F(2.0))], Call::Args("hook_send", HOOK | HOOK2 | 2, &[[E4, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("hook physics sent", vec![(0, "g_grappling_hook_tarzan", V::F(1.0)), (0, "g_balance_grapplehook_stretch", V::F(400.0))], Call::Args("hook_physics_send", 2, &[[E2, 0.0, 0.0], [1.0, 0.0, 0.0]])),
            ("hook touches its owner", vec![], Call::TouchBy("hook_touch", HOOK | 2, 2)),
            (
                "hook touches a team mate, friendly",
                vec![(0, "team_teams", V::F(2.0)), (0, "g_balance_grapplehook_team_friendly", V::F(1.0)), (2, "team", V::F(5.0)), (4, "team", V::F(5.0)), (4, "deadflag", V::F(0.0)), (4, "health", V::F(150.0))],
                Call::TouchBy("hook_touch", HOOK | 2, 4),
            ),
            ("hook thrown again", vec![(0, "team_teams", V::F(0.0)), (2, "team", V::F(0.0)), (4, "team", V::F(0.0)), (2, "button6", V::F(0.0))], Call::OnSelf("hook_player_think", 2)),
            ("hook thrown again, pressed", vec![(2, "button6", V::F(1.0)), (2, "hook_state", V::F(0.0))], Call::OnSelf("hook_player_think", 2)),
            (
                "hook touches player 4, latched",
                vec![(0, "sv_announcer_extra_hooked", V::Str("announcer/male/airshot.wav")), (0, "g_balance_grapplehook_damage_interval", V::F(0.1)), (0, "g_balance_grapplehook_damage", V::F(2.0)), (4, "takedamage", V::F(2.0))],
                Call::TouchBy("hook_touch", HOOK | 2, 4),
            ),
            ("hook think, hurting what it holds", vec![(HOOK | 2, "hook_attack_time", V::At(-0.25))], Call::OnSelf("hook_think", HOOK | HOOK2 | 2)),
            (
                "hook pulls, rubber, pulling what it holds",
                vec![
                    (0, "g_grappling_hook_tarzan", V::F(2.0)),
                    (0, "g_balance_grapplehook_speed_pull", V::F(1000.0)),
                    (0, "g_balance_grapplehook_length_min", V::F(50.0)),
                    (0, "g_balance_grapplehook_force_rubber", V::F(2000.0)),
                    (0, "g_balance_grapplehook_force_rubber_overstretch", V::F(1000.0)),
                    (0, "g_balance_grapplehook_airfriction", V::F(0.1)),
                    (0, "g_balance_grapplehook_dontpull", V::F(0.0)),
                    (0, "g_balance_grapplehook_onground_pullfactor", V::F(0.5)),
                    (0, "physics_button_crouch", V::F(0.0)),
                    (0, "physics_velocity_x", V::F(-300.0)),
                    (0, "physics_velocity_y", V::F(120.0)),
                    (0, "physics_velocity_z", V::F(40.0)),
                    (2, "pushfactor", V::F(1.0)),
                    (4, "pushfactor", V::F(1.5)),
                    (4, "flags", V::F(512.0)),
                    (HOOK | 2, "hook_length", V::F(-1.0)),
                ],
                Call::Args("physics_hook", 2, &[[1.0, 0.0, 0.0]]),
            ),
            ("hook pulls, crouching, kept", vec![(0, "physics_button_crouch", V::F(1.0)), (0, "g_balance_grapplehook_dontpull", V::F(1.0)), (4, "flags", V::F(0.0))], Call::Args("physics_hook", 2, &[[1.0, 0.0, 0.0]])),
            ("hook pulls, rubber only", vec![(0, "g_grappling_hook_tarzan", V::F(1.0)), (0, "physics_button_crouch", V::F(0.0))], Call::Args("physics_hook", 2, &[[1.0, 0.0, 0.0]])),
            ("hook pulls, straight", vec![(0, "g_grappling_hook_tarzan", V::F(0.0)), (0, "g_balance_grapplehook_speed_pull", V::F(1500.0))], Call::Args("physics_hook", 2, &[[1.0, 0.0, 0.0]])),
            ("hook pulls, straight, slowly", vec![(0, "g_balance_grapplehook_speed_pull", V::F(20.0))], Call::Args("physics_hook", 2, &[[1.0, 0.0, 0.0]])),
            ("hook, a fall while hanging", vec![], Call::Args("hook_damage_mods_set", 2, &[[E2, 0.0, 0.0], [0.0; 3], [10000.0, 0.0, 0.0]])),
            ("hook shot by its owner", vec![(0, "g_balance_selfdamagepercent", V::F(0.5))], Call::Args("hook_damage", HOOK | 2, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [20.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0; 3], [0.0; 3]])),
            ("hook, hurt by what it holds", vec![], Call::Args("hook_damage_mods_set", 2, &[[E2, 0.0, 0.0], [E4, 0.0, 0.0], [1.0, 0.0, 0.0]])),
            ("hook thrown a third time", vec![(2, "button6", V::F(0.0))], Call::OnSelf("hook_player_think", 2)),
            ("hook thrown a third time, pressed", vec![(2, "button6", V::F(1.0)), (2, "hook_state", V::F(0.0))], Call::OnSelf("hook_player_think", 2)),
            (
                "hook shot down by another",
                vec![(0, "g_balance_grapplehook_break_damage", V::F(7.0))],
                Call::Args("hook_damage", HOOK | 2, &[[E4, 0.0, 0.0], [E4, 0.0, 0.0], [80.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0; 3], [0.0; 3]]),
            ),
            ("hook thrown, falling", vec![(0, "g_balance_grapplehook_gravity", V::F(1.0)), (2, "button6", V::F(0.0))], Call::OnSelf("hook_player_think", 2)),
            ("hook thrown, falling, pressed", vec![(2, "button6", V::F(1.0)), (2, "hook_state", V::F(0.0))], Call::OnSelf("hook_player_think", 2)),
            ("hook touches the world", vec![(HOOK | 2, "velocity", V::F(600.0))], Call::TouchBy("hook_touch", HOOK | 2, 0)),
            ("hook lost what it held", vec![(HOOK | 2, "aiment", V::Ent(4)), (HOOK | 2, "aiment_deadflag", V::F(3.0))], Call::OnSelf("hook_think", HOOK | HOOK2 | 2)),
            ("hook, cleared", vec![(2, "button6", V::F(1.0)), (2, "hook_state", V::F(1.0))], Call::OnSelf("hook_player_think", 2)),
            ("hook, a player cleared", vec![], Call::Args("hook_player_clear", 2, &[[1.0, 0.0, 0.0]])),
            ("hook, let go", vec![(2, "button6", V::F(0.0))], Call::OnSelf("hook_player_think", 2)),
            ("hook, the hook weapon", vec![(0, "g_grappling_hook", V::F(0.0)), (2, "abilities", V::F(0.0)), (2, "button6", V::F(1.0)), (2, "hook_switchweapon", V::F(0.0))], Call::OnSelf("hook_player_think", 2)),
            ("hook fired with the hook weapon", vec![(2, "weapon", V::F(12.0))], Call::OnSelf("hook_fire", 2)),
            ("hook, not its player's", vec![(HOOK | 2, "owner", V::Ent(4))], Call::OnSelf("hook_think", HOOK | HOOK2 | 2)),
            ("hook, the aliases", vec![(2, "hook", V::Raw(0))], Call::OnSelf("hook_client_connect_real", 2)),
            ("hook, a spawn", vec![(0, "g_grappling_hook", V::F(1.0))], Call::OnSelf("hook_entity_pre_spawn", 2)),
            ("hook, back", vec![(0, "g_grappling_hook", V::F(0.0)), (2, "button6", V::F(0.0)), (2, "hook_state", V::F(0.0))], Call::OnSelf("hook_player_think", 2)),
            // The hook weapon (`weapon_hook`, `server/weapon/hook.qc`):
            // thrown with the attack button, latched, burning its fuel,
            // let out and pulled; its gravity bomb thrown, going off.
            (
                "hook weapon, thrown",
                vec![
                    (0, "g_balance_hook_primary_fuel", V::F(2.0)),
                    (0, "g_balance_hook_primary_refire", V::F(0.3)),
                    (0, "g_balance_hook_primary_animtime", V::F(0.2)),
                    (2, "weapon", V::F(12.0)),
                    (2, "switchweapon", V::F(12.0)),
                    (2, "hook", V::Raw(0)),
                    (2, "hook_refire", V::F(0.0)),
                    (2, "items", V::F(0.0)),
                    (2, "ammo_cells", V::F(50.0)),
                    (2, "button0", V::F(1.0)),
                    (2, "button3", V::F(0.0)),
                    (2, "button5", V::F(0.0)),
                    (2, "weapon_think", V::Fn("weapon_ready")),
                    (WEAPON | 2, "state", V::F(4.0)),
                ],
                Call::Args("weapon_hook", 2, &[[2.0, 0.0, 0.0]]),
            ),
            ("hook weapon, its hook out", vec![], Call::OnSelf("hook_player_think", 2)),
            ("hook weapon, its hook latched", vec![], Call::TouchBy("hook_touch", HOOK | 2, 4)),
            (
                "hook weapon, hooked too long, burning fuel",
                vec![
                    (0, "g_balance_hook_primary_hooked_time_max", V::F(1.0)),
                    (0, "g_balance_hook_primary_hooked_fuel", V::F(10.0)),
                    (2, "hook_time_hooked", V::At(-5.0)),
                    (2, "hook_time_fueldecrease", V::At(-2.0)),
                    (2, "ammo_cells", V::F(50.0)),
                ],
                Call::Args("weapon_hook", 2, &[[2.0, 0.0, 0.0]]),
            ),
            ("hook weapon, crouching, held", vec![(2, "button5", V::F(1.0)), (2, "hook_time_hooked", V::At(0.0))], Call::Args("weapon_hook", 2, &[[2.0, 0.0, 0.0]])),
            ("hook weapon, crouching, let go", vec![(2, "button0", V::F(0.0)), (2, "button6", V::F(0.0))], Call::Args("weapon_hook", 2, &[[2.0, 0.0, 0.0]])),
            ("hook weapon, held again", vec![(2, "button5", V::F(0.0)), (2, "button0", V::F(1.0))], Call::Args("weapon_hook", 2, &[[2.0, 0.0, 0.0]])),
            ("hook weapon, out of fuel", vec![(2, "ammo_cells", V::F(5.0)), (2, "hook_time_fueldecrease", V::At(-2.0)), (0, "g_balance_hook_primary_hooked_time_max", V::F(0.0))], Call::Args("weapon_hook", 2, &[[2.0, 0.0, 0.0]])),
            ("hook weapon, unlimited fuel", vec![(2, "items", V::F(1.0)), (2, "hook_time_fueldecrease", V::At(-2.0)), (2, "weapon", V::F(12.0))], Call::Args("weapon_hook", 2, &[[2.0, 0.0, 0.0]])),
            ("hook weapon, let go", vec![(2, "button0", V::F(0.0)), (2, "items", V::F(0.0))], Call::OnSelf("hook_player_think", 2)),
            (
                "hook weapon, gravity bomb",
                vec![
                    (0, "g_balance_hook_secondary", V::F(1.0)),
                    (0, "g_balance_hook_secondary_ammo", V::F(10.0)),
                    (0, "g_balance_hook_secondary_refire", V::F(0.5)),
                    (0, "g_balance_hook_secondary_damage", V::F(50.0)),
                    (0, "g_balance_hook_secondary_edgedamage", V::F(10.0)),
                    (0, "g_balance_hook_secondary_radius", V::F(500.0)),
                    (0, "g_balance_hook_secondary_force", V::F(-300.0)),
                    (0, "g_balance_hook_secondary_lifetime", V::F(5.0)),
                    (0, "g_balance_hook_secondary_speed", V::F(100.0)),
                    (0, "g_balance_hook_secondary_duration", V::F(1.5)),
                    (0, "g_balance_hook_secondary_power", V::F(2.0)),
                    (2, "weapon", V::F(12.0)),
                    (2, "switchweapon", V::F(12.0)),
                    (2, "button3", V::F(1.0)),
                    (2, "ammo_cells", V::F(50.0)),
                    (2, "weapon_think", V::Fn("weapon_ready")),
                    (WEAPON | 2, "state", V::F(4.0)),
                ],
                Call::Args("weapon_hook", 2, &[[2.0, 0.0, 0.0]]),
            ),
            ("gravity bomb, unlimited", vec![(2, "items", V::F(1.0)), (2, "button3", V::F(0.0))], Call::OnSelf("weapon_hook_attack2", 2)),
            ("gravity bomb touches the world", vec![(2, "items", V::F(0.0))], Call::TouchBy("weapon_hook_touch2", ROCKET | 2, 0)),
            ("gravity bomb blast", vec![(ROCKET | 2, "teleport_time", V::At(-0.5)), (ROCKET | 2, "cnt", V::F(0.9))], Call::OnSelf("weapon_hook_explode_think", ROCKET | 2)),
            ("gravity bomb, the last blast", vec![(ROCKET | 2, "teleport_time", V::At(-5.0))], Call::OnSelf("weapon_hook_explode_think", ROCKET | 2)),
            // (The last blast removed the bomb: another one.)
            ("gravity bomb, another", vec![(2, "items", V::F(1.0))], Call::OnSelf("weapon_hook_attack2", 2)),
            ("gravity bomb goes off", vec![(2, "items", V::F(0.0))], Call::OnSelf("weapon_hook_explode2", ROCKET | 2)),
            // The tuba (`server/weapon/tuba.qc`): its notes by the keys
            // held, crouching, jumping, the second attack, the tuba's
            // key by team or colour; played by both buttons.
            ("tuba note, none held", vec![(2, "movement_x", V::F(0.0)), (2, "movement_y", V::F(0.0)), (2, "button2", V::F(0.0)), (2, "button5", V::F(0.0)), (0, "team_teams", V::F(0.0)), (2, "clientcolors", V::F(0.0))], Call::Args("weapon_tuba_note", 2, &[[E2, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("tuba note, forward left", vec![(2, "movement_x", V::F(200.0)), (2, "movement_y", V::F(-200.0))], Call::Args("weapon_tuba_note", 2, &[[E2, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("tuba note, forward right, jumping", vec![(2, "movement_y", V::F(200.0)), (2, "button2", V::F(1.0))], Call::Args("weapon_tuba_note", 2, &[[E2, 0.0, 0.0], [256.0, 0.0, 0.0]])),
            ("tuba note, back, crouching, odd colours", vec![(2, "movement_x", V::F(-200.0)), (2, "movement_y", V::F(0.0)), (2, "button2", V::F(0.0)), (2, "button5", V::F(1.0)), (2, "clientcolors", V::F(17.0))], Call::Args("weapon_tuba_note", 2, &[[E2, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("tuba note, back left, second team", vec![(2, "movement_y", V::F(-50.0)), (2, "button5", V::F(0.0)), (0, "team_teams", V::F(2.0)), (2, "team", V::F(14.0))], Call::Args("weapon_tuba_note", 2, &[[E2, 0.0, 0.0], [256.0, 0.0, 0.0]])),
            ("tuba note, back right, fourth team", vec![(2, "movement_y", V::F(50.0)), (2, "team", V::F(10.0))], Call::Args("weapon_tuba_note", 2, &[[E2, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("tuba note, right, first team", vec![(2, "movement_x", V::F(0.0)), (2, "team", V::F(5.0))], Call::Args("weapon_tuba_note", 2, &[[E2, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("tuba note, left", vec![(2, "movement_y", V::F(-1.0)), (0, "team_teams", V::F(0.0)), (2, "team", V::F(0.0))], Call::Args("weapon_tuba_note", 2, &[[E2, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            (
                "tuba played",
                vec![
                    (0, "g_balance_tuba_refire", V::F(0.05)),
                    (0, "g_balance_tuba_animtime", V::F(0.05)),
                    (0, "g_balance_tuba_damage", V::F(5.0)),
                    (0, "g_balance_tuba_edgedamage", V::F(0.0)),
                    (0, "g_balance_tuba_radius", V::F(1100.0)),
                    (0, "g_balance_tuba_force", V::F(40.0)),
                    (0, "g_balance_tuba_volume", V::F(2.0)),
                    (0, "g_balance_tuba_attenuation", V::F(0.5)),
                    (2, "movement_y", V::F(0.0)),
                    (2, "weapon", V::F(14.0)),
                    (2, "switchweapon", V::F(14.0)),
                    (2, "button0", V::F(1.0)),
                    (2, "button3", V::F(0.0)),
                    (2, "tuba_notecount", V::F(0.0)),
                    (2, "weapon_think", V::Fn("weapon_ready")),
                    (WEAPON | 2, "state", V::F(4.0)),
                ],
                Call::Args("weapon_tuba", 2, &[[2.0, 0.0, 0.0]]),
            ),
            ("tuba played, the second attack", vec![(2, "button0", V::F(0.0)), (2, "button3", V::F(1.0)), (2, "weapon_think", V::Fn("weapon_ready")), (WEAPON | 2, "state", V::F(4.0))], Call::Args("weapon_tuba", 2, &[[2.0, 0.0, 0.0]])),
            ("tuba played, quietly", vec![(0, "g_balance_tuba_volume", V::F(0.5))], Call::Args("weapon_tuba_attack", 2, &[[256.0, 0.0, 0.0]])),
            ("tuba, back", vec![(2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (2, "button3", V::F(0.0))], Call::Args("weapon_tuba", 2, &[[2.0, 0.0, 0.0]])),
            ("hook weapon, back", vec![(2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (2, "button3", V::F(0.0)), (2, "hook_state", V::F(0.0))], Call::Args("weapon_hook", 2, &[[2.0, 0.0, 0.0]])),
            // The port-o-launch (`server/weapon/porto.qc`): player 2's
            // in- and out-shots, fired, timing out, touching the world
            // (a portal made, or not), a slick wall, no impact, a
            // creature, something not solid; another player's; the old
            // porto's shot coming back as the other colour; its requests.
            (
                "porto, an in-shot",
                vec![
                    (2, "health", V::F(150.0)),
                    (2, "deadflag", V::F(0.0)),
                    (0, "g_balance_porto_primary_speed", V::F(1000.0)),
                    (0, "g_balance_porto_primary_lifetime", V::F(5.0)),
                    (0, "g_balance_porto_old", V::F(0.0)),
                    (0, "g_balance_powerup_strength_force", V::F(2.0)),
                    (2, "items", V::F(0.0)),
                ],
                Call::Args("weapon_porto_attack", 2, &[[0.0, 0.0, 0.0]]),
            ),
            ("porto, an out-shot, strength", vec![(2, "items", V::F(4194304.0))], Call::Args("weapon_porto_attack", 2, &[[1.0, 0.0, 0.0]])),
            ("porto, out of time", vec![(2, "items", V::F(0.0)), (0, "trace_plane_normal_z", V::F(1.0))], Call::OnSelf("weapon_porto_think", PORTO_OUT | 2)),
            ("porto, an out-shot again", vec![], Call::Args("weapon_porto_attack", 2, &[[1.0, 0.0, 0.0]])),
            ("porto, out of time, another player's", vec![(PORTO_OUT | 2, "playerid", V::F(99.0))], Call::OnSelf("weapon_porto_think", PORTO_OUT | 2)),
            ("porto, an out-shot, a third", vec![], Call::Args("weapon_porto_attack", 2, &[[1.0, 0.0, 0.0]])),
            (
                "porto touches a slick wall",
                vec![(0, "trace_dphitq3surfaceflags", V::F(2.0)), (0, "trace_dphitcontents", V::F(1.0)), (0, "trace_plane_normal_x", V::F(0.0)), (0, "trace_plane_normal_y", V::F(0.6)), (0, "trace_plane_normal_z", V::F(0.8))],
                Call::TouchBy("weapon_porto_touch", PORTO_IN | 2, 0),
            ),
            ("porto touches a player clip", vec![(0, "trace_dphitq3surfaceflags", V::F(0.0)), (0, "trace_dphitcontents", V::F(256.0))], Call::TouchBy("weapon_porto_touch", PORTO_IN | 2, 0)),
            ("porto touches no impact", vec![(0, "trace_dphitq3surfaceflags", V::F(16.0)), (0, "trace_dphitcontents", V::F(1.0))], Call::TouchBy("weapon_porto_touch", PORTO_OUT | 2, 0)),
            ("porto, an in-shot again", vec![(0, "trace_dphitq3surfaceflags", V::F(0.0))], Call::Args("weapon_porto_attack", 2, &[[0.0, 0.0, 0.0]])),
            ("porto touches a creature", vec![(4, "iscreature", V::F(1.0))], Call::TouchBy("weapon_porto_touch", PORTO_IN | 2, 4)),
            // (The creature case may have made a portal with the shot,
            // depending on where player 4 stands: a new one.)
            ("porto, an in-shot after the creature", vec![], Call::Args("weapon_porto_attack", 2, &[[0.0, 0.0, 0.0]])),
            ("porto touches something not solid", vec![(0, "trace_dphitcontents", V::F(0.0))], Call::TouchBy("weapon_porto_touch", PORTO_IN | 2, WEAPON | 4)),
            ("porto touches a portal", vec![(WEAPON | 4, "classname", V::Str("portal"))], Call::TouchBy("weapon_porto_touch", PORTO_IN | 2, WEAPON | 4)),
            ("porto touches the world, in", vec![(WEAPON | 4, "classname", V::Copy(WEAPON | 3)), (0, "trace_dphitcontents", V::F(1.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(1.0))], Call::TouchBy("weapon_porto_touch", PORTO_IN | 2, 0)),
            ("porto, an out-shot, a fourth", vec![], Call::Args("weapon_porto_attack", 2, &[[1.0, 0.0, 0.0]])),
            ("porto touches the world, out", vec![], Call::TouchBy("weapon_porto_touch", PORTO_OUT | 2, 0)),
            // The portals (`server/portal.qc`), made in two open spots
            // facing +x (where `portal_check_wire_frame_box` fits): seen
            // by their player, another, one in its own world; their
            // camera; damage (the porto's, from one in its own world, a
            // little, then enough); the geometry helpers.
            ("portal in, made on a wall", vec![(0, "trace_endpos_x", V::F(80.0)), (0, "trace_endpos_y", V::F(80.0)), (0, "trace_endpos_z", V::F(450.0)), (0, "trace_plane_normal_x", V::F(1.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(0.0))], Call::Args("portal_spawn_in_portal_at_trace", 2, &[[E2, 0.0, 0.0], [0.0, 0.0, 1.0]])),
            ("portal seen by its player", vec![], Call::TouchBy("portal_customize", PORTAL_IN | 2, 2)),
            ("portal out, made on another", vec![(0, "trace_endpos_x", V::F(-320.0)), (0, "trace_endpos_y", V::F(-420.0)), (0, "trace_endpos_z", V::F(20.0)), (0, "trace_plane_normal_x", V::F(1.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(0.0))], Call::Args("portal_spawn_out_portal_at_trace", 2, &[[E2, 0.0, 0.0], [0.0, 0.0, 1.0]])),
            ("portal seen by another", vec![], Call::TouchBy("portal_customize", PORTAL_OUT | 2, 3)),
            ("portal unseen from another world", vec![(3, "clipgroup", V::F(1337.0))], Call::TouchBy("portal_customize", PORTAL_OUT | 2, 3)),
            ("portal seen by a spectator of its player", vec![(3, "clipgroup", V::F(0.0)), (4, "clientcamera", V::Ent(2))], Call::TouchBy("portal_customize", PORTAL_IN | 2, 4)),
            ("portal in, sent", vec![], Call::Args("portal_send", PORTAL_IN | 2, &[[E4, 0.0, 0.0], [1.0, 0.0, 0.0]])),
            ("portal out, sent", vec![], Call::Args("portal_send", PORTAL_OUT | 2, &[[E4, 0.0, 0.0], [1.0, 0.0, 0.0]])),
            ("portal camera", vec![(4, "clientcamera", V::Ent(4))], Call::Args("portal_camera_transform", PORTAL_IN | 2, &[[0.0; 3], [0.0; 3]])),
            ("portal damaged by the porto", vec![(PORTAL_OUT | 2, "health", V::F(50.0))], Call::Args("portal_damage", PORTAL_OUT | 2, &[[E3, 0.0, 0.0], [E3, 0.0, 0.0], [20.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0; 3], [0.0; 3]])),
            ("portal damaged from another world", vec![(3, "clipgroup", V::F(1337.0))], Call::Args("portal_damage", PORTAL_OUT | 2, &[[E3, 0.0, 0.0], [E3, 0.0, 0.0], [20.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0; 3], [0.0; 3]])),
            ("portal damaged a little", vec![(3, "clipgroup", V::F(0.0))], Call::Args("portal_damage", PORTAL_OUT | 2, &[[E3, 0.0, 0.0], [E3, 0.0, 0.0], [20.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0; 3], [0.0; 3]])),
            ("portal edge distance", vec![], Call::Args("portal_player_edge_distance", 2, &[[E2, 0.0, 0.0], [1.0, -0.5, 0.25]])),
            ("portal edge distance, straight", vec![], Call::Args("portal_player_edge_distance", 2, &[[E2, 0.0, 0.0], [1.0, 0.0, 0.0]])),
            ("portal edge distance, backwards", vec![], Call::Args("portal_player_edge_distance", 2, &[[E2, 0.0, 0.0], [-1.0, 0.5, -0.25]])),
            ("portal plane hit", vec![], Call::Args("portal_will_hit_plane", 2, &[[10.0, 0.0, 0.0], [-16.0, -16.0, -24.0], [16.0, 16.0, 45.0], [0.0; 3], [0.0; 3], [1.0, 0.0, 0.0], [48.0, 0.0, 0.0]])),
            ("portal plane behind", vec![], Call::Args("portal_will_hit_plane", 2, &[[-40.0, 0.0, 0.0], [-16.0, -16.0, -24.0], [16.0, 16.0, 45.0], [0.0; 3], [0.0; 3], [1.0, 0.0, 0.0], [48.0, 0.0, 0.0]])),
            ("portal plane barely behind", vec![], Call::Args("portal_will_hit_plane", 2, &[[15.5, 0.0, 0.0], [-16.0, -16.0, -24.0], [16.0, 16.0, 45.0], [0.0; 3], [0.0; 3], [1.0, 0.0, 0.0], [48.0, 0.0, 0.0]])),
            ("portal plane just behind", vec![], Call::Args("portal_will_hit_plane", 2, &[[-17.0, 0.0, 0.0], [-16.0, -16.0, -24.0], [16.0, 16.0, 45.0], [0.0; 3], [0.0; 3], [1.0, 0.0, 0.0], [48.0, 0.0, 0.0]])),
            ("portal in, nowhere to fit", vec![(0, "trace_endpos_x", V::F(80.0)), (0, "trace_endpos_y", V::F(80.0)), (0, "trace_endpos_z", V::F(410.0)), (0, "trace_plane_normal_x", V::F(0.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(1.0))], Call::Args("portal_spawn_in_portal_at_trace", 2, &[[E2, 0.0, 0.0], [1.0, 0.0, 0.0]])),
            // Touched: by its player too soon, by a stranger far off, then
            // running in (through), from another world, of the same
            // `portal_id`; both ways (`g_portal_bidirectional`): moving
            // out, running in (through, pushed out); a direct teleport;
            // its player once active.
            ("portal touched by its player too soon", vec![(PORTAL_IN | 2, "portal_activatetime", V::At(0.05))], Call::TouchBy("portal_touch", PORTAL_IN | 2, 2)),
            ("portal touched by a stranger far off", vec![(3, "clipgroup", V::F(0.0))], Call::TouchBy("portal_touch", PORTAL_IN | 2, 3)),
            ("portal, a stranger before it", vec![], Call::MoveTo(3, PORTAL_IN | 2, [30.0, 0.0, 0.0])),
            ("portal touched by a stranger running in", vec![(3, "velocity_x", V::F(-400.0)), (3, "velocity_y", V::F(0.0)), (3, "velocity_z", V::F(0.0))], Call::TouchBy("portal_touch", PORTAL_IN | 2, 3)),
            ("portal, the stranger before it again", vec![], Call::MoveTo(3, PORTAL_IN | 2, [30.0, 0.0, 0.0])),
            ("portal touched by a stranger from another world", vec![(3, "clipgroup", V::F(1337.0)), (3, "velocity_x", V::F(-400.0))], Call::TouchBy("portal_touch", PORTAL_IN | 2, 3)),
            ("portal touched by a stranger of its id", vec![(3, "clipgroup", V::F(0.0)), (3, "portal_id", V::F(5.0)), (PORTAL_IN | 2, "portal_id", V::F(5.0))], Call::TouchBy("portal_touch", PORTAL_IN | 2, 3)),
            ("portal both ways, moving out", vec![(0, "g_portal_bidirectional", V::F(1.0)), (3, "portal_id", V::F(0.0)), (3, "velocity_x", V::F(400.0))], Call::TouchBy("portal_touch", PORTAL_IN | 2, 3)),
            ("portal both ways, running in", vec![(3, "velocity_x", V::F(-400.0))], Call::TouchBy("portal_touch", PORTAL_IN | 2, 3)),
            ("portal, the stranger before it, both ways", vec![], Call::MoveTo(3, PORTAL_IN | 2, [30.0, 0.0, 0.0])),
            ("portal both ways, walking in", vec![(3, "velocity_x", V::F(-100.0)), (3, "velocity_y", V::F(0.0)), (3, "velocity_z", V::F(0.0))], Call::TouchBy("portal_touch", PORTAL_IN | 2, 3)),
            ("portal, the stranger before it a third time", vec![(0, "g_portal_bidirectional", V::F(0.0))], Call::MoveTo(3, PORTAL_IN | 2, [30.0, 0.0, 0.0])),
            ("portal teleports directly", vec![(PORTAL_IN | 2, "portal_wants_to_vanish", V::F(1.0))], Call::EntArgs("portal_teleport_player", PORTAL_IN | 2, &[[E3, 0.0, 0.0]])),
            ("portal, its player before it", vec![(PORTAL_IN | 2, "portal_activatetime", V::F(0.0))], Call::MoveTo(2, PORTAL_IN | 2, [30.0, 0.0, 0.0])),
            ("portal touched by its player running in", vec![(2, "velocity_x", V::F(-400.0)), (2, "velocity_y", V::F(0.0)), (2, "velocity_z", V::F(0.0))], Call::TouchBy("portal_touch", PORTAL_IN | 2, 2)),
            ("portal destroyed", vec![], Call::Args("portal_damage", PORTAL_OUT | 2, &[[E3, 0.0, 0.0], [E3, 0.0, 0.0], [100.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0; 3], [0.0; 3]])),
            ("portal left alone teleports nothing", vec![], Call::EntArgs("portal_teleport_player", PORTAL_IN | 2, &[[E3, 0.0, 0.0]])),
            // Made again: their time up; made again, the in-portal
            // replaced, the out-portal removed at its next think.
            ("portal in, again", vec![(0, "trace_endpos_x", V::F(80.0)), (0, "trace_endpos_y", V::F(80.0)), (0, "trace_endpos_z", V::F(450.0)), (0, "trace_plane_normal_x", V::F(1.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(0.0))], Call::Args("portal_spawn_in_portal_at_trace", 2, &[[E2, 0.0, 0.0], [0.0, 0.0, 1.0]])),
            ("portal out, again", vec![(0, "trace_endpos_x", V::F(-320.0)), (0, "trace_endpos_y", V::F(-420.0)), (0, "trace_endpos_z", V::F(20.0)), (0, "trace_plane_normal_x", V::F(1.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(0.0))], Call::Args("portal_spawn_out_portal_at_trace", 2, &[[E2, 0.0, 0.0], [0.0, 0.0, 1.0]])),
            ("portal, its time up", vec![], Call::OnSelf("portal_think", PORTAL_IN | 2)),
            ("portal in, a third time", vec![(0, "trace_endpos_x", V::F(80.0)), (0, "trace_endpos_y", V::F(80.0)), (0, "trace_endpos_z", V::F(450.0)), (0, "trace_plane_normal_x", V::F(1.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(0.0))], Call::Args("portal_spawn_in_portal_at_trace", 2, &[[E2, 0.0, 0.0], [0.0, 0.0, 1.0]])),
            ("portal out, a third time", vec![(PORTAL_IN | 2, "portal_wants_to_vanish", V::F(1.0)), (0, "trace_endpos_x", V::F(-320.0)), (0, "trace_endpos_y", V::F(-420.0)), (0, "trace_endpos_z", V::F(20.0)), (0, "trace_plane_normal_x", V::F(1.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(0.0))], Call::Args("portal_spawn_out_portal_at_trace", 2, &[[E2, 0.0, 0.0], [0.0, 0.0, 1.0]])),
            ("portal in, replaced", vec![(0, "trace_endpos_x", V::F(80.0)), (0, "trace_endpos_y", V::F(80.0)), (0, "trace_endpos_z", V::F(500.0)), (0, "trace_plane_normal_x", V::F(1.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(0.0))], Call::Args("portal_spawn_in_portal_at_trace", 2, &[[E2, 0.0, 0.0], [0.0, 0.0, 1.0]])),
            ("portal out, removed later", vec![], Call::EntArgs("portal_remove_later", PORTAL_OUT | 2, &[[1.0, 0.0, 0.0]])),
            ("portal out, removed now", vec![], Call::OnSelf("portal_remove_later_think", PORTAL_OUT | 2)),
            ("portal in, a fourth time", vec![(0, "trace_endpos_x", V::F(80.0)), (0, "trace_endpos_y", V::F(80.0)), (0, "trace_endpos_z", V::F(450.0)), (0, "trace_plane_normal_x", V::F(1.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(0.0))], Call::Args("portal_spawn_in_portal_at_trace", 2, &[[E2, 0.0, 0.0], [0.0, 0.0, 1.0]])),
            ("portal out, a fourth time", vec![(0, "trace_endpos_x", V::F(-320.0)), (0, "trace_endpos_y", V::F(-420.0)), (0, "trace_endpos_z", V::F(20.0)), (0, "trace_plane_normal_x", V::F(1.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(0.0))], Call::Args("portal_spawn_out_portal_at_trace", 2, &[[E2, 0.0, 0.0], [0.0, 0.0, 1.0]])),
            ("portal touched by its other", vec![], Call::TouchBy("portal_touch", PORTAL_IN | 2, PORTAL_OUT | 2)),
            ("portal in, a fifth time", vec![(0, "trace_endpos_x", V::F(80.0)), (0, "trace_endpos_y", V::F(80.0)), (0, "trace_endpos_z", V::F(450.0)), (0, "trace_plane_normal_x", V::F(1.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(0.0))], Call::Args("portal_spawn_in_portal_at_trace", 2, &[[E2, 0.0, 0.0], [0.0, 0.0, 1.0]])),
            ("portal out, nowhere to fit", vec![(0, "trace_endpos_x", V::F(80.0)), (0, "trace_endpos_y", V::F(80.0)), (0, "trace_endpos_z", V::F(410.0)), (0, "trace_plane_normal_x", V::F(0.0)), (0, "trace_plane_normal_y", V::F(0.0)), (0, "trace_plane_normal_z", V::F(1.0))], Call::Args("portal_spawn_out_portal_at_trace", 2, &[[E2, 0.0, 0.0], [1.0, 0.0, 0.0]])),
            // Set up again (`portal_init`): plain, with cameras
            // (`g_portal_type`), both ways (`g_portal_bidirectional`), plain.
            ("portal init", vec![], Call::OnSelf("portal_init", 2)),
            ("portal init, cameras on", vec![], Call::Strs("vm_cvar_set", 2, &["g_portal_type", "1"])),
            ("portal init with cameras", vec![], Call::OnSelf("portal_init", 2)),
            ("portal init, both ways on", vec![], Call::Strs("vm_cvar_set", 2, &["g_portal_bidirectional", "1"])),
            ("portal init both ways", vec![], Call::OnSelf("portal_init", 2)),
            ("portal init, both off", vec![], Call::Strs("vm_cvar_set", 2, &["g_portal_type", "0"])),
            ("portal init, both ways off", vec![], Call::Strs("vm_cvar_set", 2, &["g_portal_bidirectional", "0"])),
            ("portal init plain again", vec![], Call::OnSelf("portal_init", 2)),
            // The DLC code's string helpers and commands (no download: no
            // unknown DLC is required).
            ("dlc, quotes 0", vec![], Call::Strs("dlc_trimquotes", 2, &["\"quoted\""])),
            ("dlc, quotes 1", vec![], Call::Strs("dlc_trimquotes", 2, &["\"open"])),
            ("dlc, quotes 2", vec![], Call::Strs("dlc_trimquotes", 2, &[""])),
            ("dlc, quotes 3", vec![], Call::Strs("dlc_trimquotes", 2, &["\""])),
            ("dlc, quotes 4", vec![], Call::Strs("dlc_trimquotes", 2, &["a\"b\""])),
            ("dlc, quotes 5", vec![], Call::Strs("dlc_trimquotes", 2, &["\"\""])),
            ("dlc, comment 0", vec![], Call::Strs("dlc_trimcommentary", 2, &["value // comment"])),
            ("dlc, comment 1", vec![], Call::Strs("dlc_trimcommentary", 2, &["\"a//b\" // c"])),
            ("dlc, comment 2", vec![], Call::Strs("dlc_trimcommentary", 2, &["x # y"])),
            ("dlc, comment 3", vec![], Call::Strs("dlc_trimcommentary", 2, &["// at start"])),
            ("dlc, comment 4", vec![], Call::Strs("dlc_trimcommentary", 2, &["a#b//c"])),
            ("dlc, comment 5", vec![], Call::Strs("dlc_trimcommentary", 2, &["\"q # in\" quoted"])),
            ("dlc, comment 6", vec![], Call::Strs("dlc_trimcommentary", 2, &["no comment"])),
            ("dlc, comment 7", vec![], Call::Strs("dlc_trimcommentary", 2, &["a//b#c"])),
            ("dlc, comment 8", vec![], Call::Strs("dlc_trimcommentary", 2, &["\"x\"#y"])),
            ("dlc, comment 9", vec![], Call::Strs("dlc_trimcommentary", 2, &["#"])),
            ("dlc, comment 10", vec![], Call::Strs("dlc_trimcommentary", 2, &["v \"q\"// c \"d\""])),
            ("dlc, spaces 0", vec![], Call::Strs("dlc_trimspaces", 2, &["  a b \t"])),
            ("dlc, spaces 1", vec![], Call::Strs("dlc_trimspaces", 2, &["\t\t"])),
            ("dlc, spaces 2", vec![], Call::Strs("dlc_trimspaces", 2, &[""])),
            ("dlc, spaces 3", vec![], Call::Strs("dlc_trimspaces", 2, &["x"])),
            ("dlc, spaces 4", vec![], Call::Strs("dlc_trimspaces", 2, &[" \tx\t "])),
            ("dlc, space found 0", vec![], Call::Strs("dlc_findspace", 2, &["a b"])),
            ("dlc, space found 1", vec![], Call::Strs("dlc_findspace", 2, &["a\tb"])),
            ("dlc, space found 2", vec![], Call::Strs("dlc_findspace", 2, &["ab"])),
            ("dlc, space found 3", vec![], Call::Strs("dlc_findspace", 2, &[" a"])),
            ("dlc, space found 4", vec![], Call::Strs("dlc_findspace", 2, &["a \tb"])),
            ("dlc, space found 5", vec![], Call::Strs("dlc_findspace", 2, &["a\t b"])),
            ("dlc, space found 6", vec![], Call::Strs("dlc_findspace", 2, &["\ta"])),
            ("dlc, space found 7", vec![], Call::Strs("dlc_findspace", 2, &[""])),
            ("dlc, pk3 name", vec![], Call::Strs("dlc_pk3_name", 2, &["x"])),
            ("dlc, server package name", vec![], Call::Strs("dlc_serverpackage_name", 2, &["x"])),
            ("dlc, url", vec![], Call::Strs("dlc_url", 2, &["x"])),
            ("dlc, ready", vec![], Call::Strs("dlc_ready", 2, &["x"])),
            ("dlc, requested", vec![], Call::Strs("dlc_requested", 2, &["x"])),
            ("dlc, requested, nothing", vec![], Call::Strs("dlc_requested", 2, &[""])),
            ("dlc, by file, the map", vec![], Call::Strs("dlc_by_file", 2, &["maps/q1dm4_rex_v2.bsp"])),
            ("dlc, by file, none", vec![], Call::Strs("dlc_by_file", 2, &["no/such/file.txt"])),
            ("dlc, settemp", vec![], Call::Strs("dlc_settemp", 2, &["sv_rust_dlc_trial", "5"])),
            ("dlc, settemp again", vec![], Call::Strs("dlc_settemp", 2, &["sv_rust_dlc_trial", "7"])),
            ("dlc, settemps put back", vec![], Call::Strs("dlc_unload_settemps", 2, &[])),
            ("dlc, exec cfg, none", vec![], Call::Strs("dlc_exec_cfg", 2, &["nosuchdlc"])),
            ("dlc, settings, none", vec![], Call::Strs("dlc_load_settemps_from", 2, &["no_such_settings.cfg"])),
            ("dlc, extensions", vec![], Call::Strs("dlc_load_exts", 2, &[])),
            ("dlc, extra packs", vec![], Call::Strs("dlc_extra_pk3_list_build", 2, &[])),
            ("dlc, by file, added", vec![], Call::Strs("dlc_add_dlc_or_pk3_by_file", 2, &["maps/q1dm4_rex_v2.bsp"])),
            ("dlc, by file, nothing", vec![], Call::Strs("dlc_add_dlc_or_pk3_by_file", 2, &["no/such/file.txt"])),
            ("dlc, all ready", vec![], Call::Strs("dlc_ready_all", 2, &[])),
            ("dlc, command dlc_pause", vec![], Call::Strs("dlc_cmd_game_handle", 2, &["dlc_pause"])),
            ("dlc, command dlc_unpause", vec![], Call::Strs("dlc_cmd_game_handle", 2, &["dlc_unpause"])),
            ("dlc, command dlc_require", vec![], Call::Strs("dlc_cmd_game_handle", 2, &["dlc_require"])),
            ("dlc, command require_dlc", vec![], Call::Strs("dlc_cmd_game_handle", 2, &["require_dlc"])),
            ("dlc, command dlc_reset", vec![], Call::Strs("dlc_cmd_game_handle", 2, &["dlc_reset"])),
            ("dlc, command dlc_reload", vec![], Call::Strs("dlc_cmd_game_handle", 2, &["dlc_reload"])),
            ("dlc, command something_else", vec![], Call::Strs("dlc_cmd_game_handle", 2, &["something_else"])),
            ("dlc, finished", vec![], Call::Strs("dlc_finish", 2, &[])),
            ("dlc, sent", vec![], Call::Args("dlc_SendEntity", 2, &[[E2, 0.0, 0.0], [15.0; 3]])),
            ("porto, an in-shot, a third", vec![], Call::Args("weapon_porto_attack", 2, &[[0.0, 0.0, 0.0]])),
            ("porto touches, another player's", vec![(PORTO_IN | 2, "playerid", V::F(99.0))], Call::TouchBy("weapon_porto_touch", PORTO_IN | 2, 0)),
            ("porto old, an in-shot", vec![(0, "g_balance_porto_old", V::F(1.0))], Call::Args("weapon_porto_attack", 2, &[[0.0, 0.0, 0.0]])),
            ("porto old, success comes back", vec![], Call::OnSelf("weapon_porto_success", PORTO_IN | 2)),
            ("porto old, success again", vec![], Call::OnSelf("weapon_porto_success", PORTO_OUT | 2)),
            ("porto old, an out-shot", vec![], Call::Args("weapon_porto_attack", 2, &[[1.0, 0.0, 0.0]])),
            ("porto old, an in-shot again", vec![], Call::Args("weapon_porto_attack", 2, &[[0.0, 0.0, 0.0]])),
            ("porto old, an out-shot fails, an in-portal alone (the in-shot as one)", vec![(2, "portal_in", V::Ent(PORTO_IN | 2)), (2, "portal_out", V::Raw(0))], Call::OnSelf("weapoon_porto_fail", PORTO_OUT | 2)),
            ("porto, the shots removed", vec![(2, "portal_in", V::Raw(0))], Call::Args("weapon_porto_remove", 2, &[[E2, 0.0, 0.0]])),
            ("porto sent", vec![], Call::Args("weapon_porto_send", 2, &[[E2, 0.0, 0.0], [1.0, 0.0, 0.0]])),
            ("porto, set up, old", vec![(2, "porto_indicator", V::Raw(0))], Call::Args("weapon_porto", 2, &[[1.0, 0.0, 0.0]])),
            (
                "porto, fired",
                vec![(0, "g_balance_porto_old", V::F(0.0)), (0, "g_balance_porto_primary_refire", V::F(0.5)), (0, "g_balance_porto_primary_animtime", V::F(0.3)), (2, "button0", V::F(1.0)), (2, "button3", V::F(0.0)), (2, "weapon_think", V::Fn("weapon_ready")), (WEAPON | 2, "state", V::F(4.0))],
                Call::Args("weapon_porto", 2, &[[2.0, 0.0, 0.0]]),
            ),
            ("porto, fired again, its shot out", vec![(WEAPON | 2, "state", V::F(4.0))], Call::Args("weapon_porto", 2, &[[2.0, 0.0, 0.0]])),
            ("porto, the second attack", vec![(2, "button0", V::F(0.0)), (2, "button3", V::F(1.0)), (WEAPON | 2, "state", V::F(4.0)), (2, "weapon", V::F(10.0)), (2, "switchweapon", V::F(10.0)), (2, "attack_finished_for[9]", V::At(-1.0)), (2, "porto_current_out", V::Raw(0))], Call::Args("weapon_porto", 2, &[[2.0, 0.0, 0.0]])),
            ("porto, the second attack, old", vec![(0, "g_balance_porto_old", V::F(1.0))], Call::Args("weapon_porto", 2, &[[2.0, 0.0, 0.0]])),
            ("porto, an in-shot, a fourth", vec![(0, "g_balance_porto_old", V::F(0.0)), (2, "button3", V::F(0.0))], Call::Args("weapon_porto_attack", 2, &[[0.0, 0.0, 0.0]])),
            ("porto, reset", vec![(2, "porto_current_out", V::Ent(2))], Call::Args("weapon_porto", 2, &[[8.0, 0.0, 0.0]])),
            ("porto, an in-shot, a fifth", vec![], Call::Args("weapon_porto_attack", 2, &[[0.0, 0.0, 0.0]])),
            ("porto, cleared at death", vec![(0, "g_balance_porto_remove_on_death", V::F(1.0)), (2, "health", V::F(0.0)), (2, "porto_indicator", V::Raw(0))], Call::Args("weapon_porto", 2, &[[9.0, 0.0, 0.0]])),
            ("porto, back", vec![(0, "g_balance_porto_remove_on_death", V::F(0.0)), (2, "health", V::F(150.0)), (2, "weapon_think", V::Fn("weapon_ready")), (WEAPON | 2, "state", V::F(4.0))], Call::Args("weapon_porto", 2, &[[8.0, 0.0, 0.0]])),
            // The HUD's messages (`server/rm/damage.qc`, `bigprint.qc`,
            // `hud_flash.qc`) to player 4 (the real client, without a
            // connection: its messages go to the reliable datagram), to
            // player 4 watching player 2, and to player 2 (a bot: none).
            ("hud, damage seen at player 4's feet", vec![], Call::OriginAt("rm_damage_indicator", 2, &[[E4, 0.0, 0.0], [12.5, 0.0, 0.0], [3.25, 0.0, 0.0], [1.0, 0.0, 0.0]], 1, 4)),
            ("hud, damage seen, small and big", vec![], Call::OriginAt("rm_damage_indicator", 2, &[[E4, 0.0, 0.0], [0.04, 0.0, 0.0], [99.96, 0.0, 0.0], [3.0, 0.0, 0.0]], 1, 4)),
            ("hud, damage out of sight", vec![], Call::OriginAt("rm_damage_indicator", 2, &[[E4, 0.0, 0.0], [5.0, 0.0, 0.0], [0.0; 3], [1.0, 0.0, 0.0]], 1, 2)),
            ("hud, damage out of the PVS", vec![], Call::Args("rm_damage_indicator", 2, &[[E4, 0.0, 0.0], [-30000.0, -30000.0, -30000.0], [5.0, 0.0, 0.0], [0.0; 3], [1.0, 0.0, 0.0]])),
            ("hud, damage seen by a bot", vec![], Call::OriginAt("rm_damage_indicator", 2, &[[E2, 0.0, 0.0], [5.0, 0.0, 0.0], [0.0; 3], [1.0, 0.0, 0.0]], 1, 2)),
            ("hud, damage received", vec![], Call::Args("rm_damage_received_indicator", 2, &[[E4, 0.0, 0.0], [7.34, 0.0, 0.0], [0.05, 0.0, 0.0]])),
            ("hud, damage received by a bot", vec![], Call::Args("rm_damage_received_indicator", 2, &[[E2, 0.0, 0.0], [7.0, 0.0, 0.0], [1.0, 0.0, 0.0]])),
            ("hud, a big print", vec![], Call::StrsAt("rm_bigprint", 2, &[[E4, 0.0, 0.0], [4.5, 0.0, 0.0]], &[(1, "You got the "), (2, "^7 Buff!")])),
            ("hud, a big print to a bot", vec![], Call::StrsAt("rm_bigprint", 2, &[[E2, 0.0, 0.0], [4.0, 0.0, 0.0]], &[(1, "You got the "), (2, "^7 Buff!")])),
            ("hud, a big print to a player", vec![], Call::StrsAt("rm_bigprint_spec", 2, &[[E4, 0.0, 0.0], [3.0, 0.0, 0.0]], &[(1, "You got the "), (2, "^7 Buff!")])),
            ("hud, a big print to a player and its spectators", vec![(4, "enemy", V::Ent(2)), (4, "clientcamera", V::Ent(2))], Call::StrsAt("rm_bigprint_spec", 2, &[[E2, 0.0, 0.0], [3.0, 0.0, 0.0]], &[(1, "You got the "), (2, "^7 Buff!")])),
            ("hud, a big print to another player", vec![], Call::StrsAt("rm_bigprint_spec", 2, &[[E3, 0.0, 0.0], [3.0, 0.0, 0.0]], &[(1, "You got the "), (2, "^7 Buff!")])),
            ("hud, a big print to all", vec![], Call::StrsAt("rm_bigprint_all", 2, &[[2.0, 0.0, 0.0]], &[(0, "You got the "), (1, "^7 Buff!")])),
            ("hud, a big print to players and spectators", vec![], Call::StrsAt("rm_bigprint_all_player_spec", 2, &[[2.0, 0.0, 0.0]], &[(0, "You got the "), (1, "^7 Buff!")])),
            ("hud, a big print to players and spectators, a spectator", vec![(4, "classname", V::Str("spectator"))], Call::StrsAt("rm_bigprint_all_player_spec", 2, &[[2.0, 0.0, 0.0]], &[(0, "You got the "), (1, "^7 Buff!")])),
            ("hud, a big print to players and spectators, an observer", vec![(4, "classname", V::Str("observer"))], Call::StrsAt("rm_bigprint_all_player_spec", 2, &[[2.0, 0.0, 0.0]], &[(0, "You got the "), (1, "^7 Buff!")])),
            ("hud, a flash", vec![(4, "classname", V::Str("player"))], Call::Args("rm_hud_flash", 2, &[[E4, 0.0, 0.0], [1.0, 0.5, 0.25], [1.5, 0.0, 0.0], [0.5, 0.0, 0.0], [0.4, 0.0, 0.0]])),
            ("hud, a flash to a bot", vec![], Call::Args("rm_hud_flash", 2, &[[E2, 0.0, 0.0], [1.0, 0.5, 0.25], [1.5, 0.0, 0.0], [0.5, 0.0, 0.0], [0.4, 0.0, 0.0]])),
            ("hud, a team colour flash", vec![], Call::Args("rm_hud_flash_teamcolor", 2, &[[E4, 0.0, 0.0], [2.0, 0.0, 0.0], [0.3, 0.0, 0.0], [0.7, 0.0, 0.0]])),
            ("hud, a team colour flash to a bot", vec![], Call::Args("rm_hud_flash_teamcolor", 2, &[[E2, 0.0, 0.0], [2.0, 0.0, 0.0], [0.3, 0.0, 0.0], [0.7, 0.0, 0.0]])),
            ("hud, a flash to a player and its spectators", vec![(4, "clientcamera", V::Ent(2))], Call::Args("rm_hud_flash_spec", 2, &[[E2, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.2, 0.0, 0.0], [0.6, 0.0, 0.0]])),
            ("hud, a flash to another player and its spectators", vec![], Call::Args("rm_hud_flash_spec", 2, &[[E3, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.2, 0.0, 0.0], [0.6, 0.0, 0.0]])),
            ("hud, a team colour flash to a player and its spectators", vec![(4, "clientcamera", V::Ent(2))], Call::Args("rm_hud_flash_teamcolor_spec", 2, &[[E2, 0.0, 0.0], [1.0, 0.0, 0.0], [0.2, 0.0, 0.0], [0.6, 0.0, 0.0]])),
            ("hud, a default flash", vec![], Call::Args("rm_hud_flash_default", 2, &[[E4, 0.0, 0.0], [0.0, 0.0, 1.0]])),
            ("hud, a default flash to a player and its spectators", vec![(4, "clientcamera", V::Ent(2))], Call::Args("rm_hud_flash_default_spec", 2, &[[E2, 0.0, 0.0], [1.0, 1.0, 0.0]])),
            ("hud, a default team colour flash", vec![], Call::Args("rm_hud_flash_teamcolor_default", 2, &[[E4, 0.0, 0.0]])),
            ("hud, a default team colour flash to a player and its spectators", vec![(4, "clientcamera", V::Ent(2))], Call::Args("rm_hud_flash_teamcolor_default_spec", 2, &[[E2, 0.0, 0.0]])),
            ("hud, player 4 back", vec![(4, "enemy", V::Raw(0)), (4, "clientcamera", V::Ent(4))], Call::Args("rm_hud_flash_teamcolor_default", 2, &[[E2, 0.0, 0.0]])),
            // The heal effects (`server/rm.qc`): particles on player 2
            // seen by player 4, then on stealthy player 2 by an enemy;
            // a Medic's emitter on player 4, its turn, who sees it, its
            // message, its patient moved, then gone with Medic.
            ("heal particles", vec![], Call::Args("rm_effect_heal", 2, &[[E2, 0.0, 0.0]])),
            ("heal particles on a stealthy enemy", vec![(0, "team_teams", V::F(2.0)), (2, "team", V::F(5.0)), (4, "team", V::F(14.0)), (2, "hg_stealth", V::F(1.0))], Call::Args("rm_effect_heal", 2, &[[E2, 0.0, 0.0]])),
            ("heal particles on a seen enemy", vec![(2, "hg_stealth", V::F(0.0))], Call::Args("rm_effect_heal", 2, &[[E2, 0.0, 0.0]])),
            ("heal particles on a stealthy team mate", vec![(4, "team", V::F(5.0)), (2, "hg_stealth", V::F(1.0))], Call::Args("rm_effect_heal", 2, &[[E2, 0.0, 0.0]])),
            ("heal particles, to its spectator", vec![(2, "hg_stealth", V::F(0.0)), (4, "enemy", V::Ent(2))], Call::Args("rm_effect_heal", 2, &[[E2, 0.0, 0.0]])),
            ("heal particles, its own", vec![], Call::Args("rm_effect_heal", 2, &[[E4, 0.0, 0.0]])),
            ("heal emitter, not a Medic", vec![(2, "effective_buffs", V::F(0.0)), (2, "buffs", V::F(0.0))], Call::Args("rm_effect_heal_emitter", 2, &[[E4, 0.0, 0.0], [E2, 0.0, 0.0]])),
            ("heal emitter, a Medic's at once", vec![(2, "effective_buffs", V::F(16.0)), (2, "buffs", V::F(16.0))], Call::Args("rm_effect_heal_emitter", 2, &[[E4, 0.0, 0.0], [E2, 0.0, 0.0]])),
            ("heal emitter seen by its Medic at once", vec![], Call::TouchBy("rm_effect_heal_emitter_customize", HEAL_EMITTER | 4, 2)),
            ("heal emitter seen by a team mate at once", vec![], Call::TouchBy("rm_effect_heal_emitter_customize", HEAL_EMITTER | 4, 4)),
            ("heal emitter unseen by an enemy at once", vec![(3, "team", V::F(14.0))], Call::TouchBy("rm_effect_heal_emitter_customize", HEAL_EMITTER | 4, 3)),
            ("heal emitter unseen without teams at once", vec![(0, "team_teams", V::F(0.0))], Call::TouchBy("rm_effect_heal_emitter_customize", HEAL_EMITTER | 4, 4)),
            ("heal emitter sent at once", vec![], Call::Args("rm_effect_heal_emitter_send", HEAL_EMITTER | 4, &[[E2, 0.0, 0.0], [1.0, 0.0, 0.0]])),
            ("heal emitter follows at once", vec![(4, "origin_x", V::Plus(4, 16.0)), (HEAL_EMITTER | 4, "SendFlags", V::F(0.0))], Call::OnSelf("rm_effect_heal_emitter_think", HEAL_EMITTER | 4)),
            ("heal emitter stays at once", vec![(HEAL_EMITTER | 4, "SendFlags", V::F(0.0))], Call::OnSelf("rm_effect_heal_emitter_think", HEAL_EMITTER | 4)),
            ("heal emitter gone with Medic", vec![(2, "effective_buffs", V::F(0.0)), (2, "buffs", V::F(0.0)), (4, "team", V::F(0.0)), (2, "team", V::F(0.0)), (3, "team", V::F(0.0))], Call::OnSelf("rm_effect_heal_emitter_think", HEAL_EMITTER | 4)),
            ("heal emitter, a Medic's again at once", vec![(2, "effective_buffs", V::F(16.0)), (2, "buffs", V::F(16.0))], Call::Args("rm_effect_heal_emitter", 2, &[[E4, 0.0, 0.0], [E2, 0.0, 0.0]])),
            ("heal emitter, its patient has another", vec![(HEAL_EMITTER | 4, "enemy", V::Ent(3))], Call::OnSelf("rm_effect_heal_emitter_think", HEAL_EMITTER | 4)),
            ("heal, player 2 back", vec![(2, "effective_buffs", V::F(0.0)), (2, "buffs", V::F(0.0)), (4, "enemy", V::Raw(0))], Call::Args("rm_effect_heal", 2, &[[E4, 0.0, 0.0]])),
            // The buffs on a player each frame (`rm_buffs_player_think`):
            // player 2 given Supply (its clip cut, the weapons reset with
            // unlimited ammunition, ammunition granted), Guard, Vampire,
            // Stealth, Medic (its team waypoint), each in turn; losing
            // them; a linker's; none with `nobuffs`; the model over its
            // head sent; buffs given, cleared.
            (
                "buffs, Supply gained",
                vec![
                    (0, "g_buffs_enabled", V::F(32767.0)),
                    (0, "g_buffs_baseline", V::F(0.0)),
                    (0, "g_buffs_supply_clip_limit_multiplier", V::F(1.5)),
                    (0, "g_use_ammunition", V::F(1.0)),
                    (0, "g_buffs_supply_grant_ammo", V::F(7.0)),
                    (2, "buffs", V::F(2.0)),
                    (2, "oldbuffs", V::F(0.0)),
                    (2, "ammoclipmax", V::F(5.0)),
                    (2, "ammoclip", V::F(3.0)),
                    (2, "items", V::F(1.0)),
                    (2, "nobuffs", V::F(0.0)),
                ],
                Call::OnSelf("rm_buffs_player_think", 2),
            ),
            ("buffs, Supply kept, its model moved", vec![(2, "items", V::F(0.0)), (2, "origin_z", V::Plus(2, 8.0))], Call::OnSelf("rm_buffs_player_think", 2)),
            ("buffs, Guard gained", vec![(2, "buffs", V::F(4.0)), (0, "g_buffs_guard_pickup_health", V::F(200.0)), (0, "g_buffs_guard_pickup_armor", V::F(100.0)), (2, "armorvalue", V::F(150.0))], Call::OnSelf("rm_buffs_player_think", 2)),
            ("buffs, Vampire gained", vec![(2, "buffs", V::F(64.0)), (2, "buff_vamp_ticks", V::F(3.0)), (2, "buff_vamp_healthpool", V::F(20.0))], Call::OnSelf("rm_buffs_player_think", 2)),
            ("buffs, Vampire lost, Adept and Stealth gained", vec![(2, "buffs", V::F(16384.0 + 512.0)), (2, "buff_vamp_ticks", V::F(3.0)), (2, "hg_stealth_saved", V::F(1.0))], Call::OnSelf("rm_buffs_player_think", 2)),
            ("buffs, Adept lost, Conduit and Endurance gained", vec![(2, "buffs", V::F(2048.0 + 8192.0)), (2, "buff_conduit_hpool", V::F(5.0)), (2, "buff_conduit_apool", V::F(6.0)), (2, "buff_endur_dmgpool", V::F(-3.0))], Call::OnSelf("rm_buffs_player_think", 2)),
            ("buffs, Conduit and Endurance lost, Medic gained", vec![(2, "buffs", V::F(16.0)), (2, "buff_conduit_hpool", V::F(5.0)), (2, "buff_conduit_apool", V::F(6.0)), (2, "buff_endur_dmgpool", V::F(9.0))], Call::OnSelf("rm_buffs_player_think", 2)),
            ("buffs, Medic kept, its waypoint", vec![], Call::OnSelf("rm_buffs_player_think", 2)),
            ("buffs, Medic's waypoint shown", vec![], Call::Args("Buffs_TeamWaypoint_VisibleForPlayer", BUFF_WP | 2, &[[E4, 0.0, 0.0]])),
            ("buffs, Medic's waypoint hidden from the Medic", vec![], Call::Args("Buffs_TeamWaypoint_VisibleForPlayer", BUFF_WP | 2, &[[E2, 0.0, 0.0]])),
            ("buffs, the model sent to its owner", vec![], Call::Args("Buffs_Model_Send", BUFF_MODEL | 2, &[[E2, 0.0, 0.0], [31.0, 0.0, 0.0]])),
            ("buffs, the model sent to another", vec![], Call::Args("Buffs_Model_Send", BUFF_MODEL | 2, &[[E4, 0.0, 0.0], [31.0, 0.0, 0.0]])),
            ("buffs, the model sent as a pickup's", vec![(BUFF_MODEL | 2, "flags", V::F(256.0))], Call::Args("Buffs_Model_Send", BUFF_MODEL | 2, &[[E4, 0.0, 0.0], [23.0, 0.0, 0.0]])),
            ("buffs, the model over the head, seen", vec![(BUFF_MODEL | 2, "flags", V::F(0.0)), (4, "iscreature", V::F(1.0))], Call::TouchBy("Buffs_Model_Overhead_Customize", BUFF_MODEL | 2, 4)),
            ("buffs, the model over the head, stealthy", vec![(2, "hg_stealth", V::F(1.0))], Call::TouchBy("Buffs_Model_Overhead_Customize", BUFF_MODEL | 2, 4)),
            ("buffs, the model over the head, by a thing", vec![(2, "hg_stealth", V::F(0.0))], Call::TouchBy("Buffs_Model_Overhead_Customize", BUFF_MODEL | 2, WEAPON | 4)),
            ("buffs, the model updated, its state and team", vec![(BUFF_MODEL | 2, "buff_active", V::F(1.0)), (BUFF_MODEL | 2, "team", V::F(5.0)), (BUFF_MODEL | 2, "SendFlags", V::F(0.0))], Call::OnSelf("rm_buffs_player_think", 2)),
            ("buffs, Medic not enabled, its waypoint gone", vec![(0, "g_buffs_enabled", V::F(32767.0 - 16.0))], Call::OnSelf("rm_buffs_player_think", 2)),
            ("buffs, Medic lost, a linker's", vec![(2, "buffs", V::F(0.0)), (2, "hg_linker", V::Ent(4)), (4, "buffs", V::F(256.0))], Call::OnSelf("rm_buffs_player_think", 2)),
            ("buffs, none with nobuffs", vec![(2, "hg_linker", V::Raw(0)), (4, "buffs", V::F(0.0)), (2, "nobuffs", V::F(1.0)), (0, "g_buffs_baseline", V::F(8.0))], Call::OnSelf("rm_buffs_player_think", 2)),
            ("buffs, the baseline's, not enabled", vec![(2, "nobuffs", V::F(0.0)), (0, "g_buffs_enabled", V::F(0.0)), (0, "g_buffs_baseline", V::F(16.0)), (2, "buffs", V::F(16.0 + 4.0))], Call::OnSelf("rm_buffs_player_think", 2)),
            ("buffs, none, the model gone", vec![(2, "nobuffs", V::F(0.0)), (0, "g_buffs_baseline", V::F(0.0)), (0, "g_buffs_enabled", V::F(32767.0)), (2, "buffs", V::F(0.0))], Call::OnSelf("rm_buffs_player_think", 2)),
            ("buffs given", vec![(2, "buffs", V::F(1.0))], Call::Args("rm_buffs_give", 2, &[[E2, 0.0, 0.0], [3.0, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("buffs given, had them", vec![], Call::Args("rm_buffs_give", 2, &[[E2, 0.0, 0.0], [3.0, 0.0, 0.0], [5.0, 0.0, 0.0]])),
            ("buffs, Medic again for a waypoint", vec![(2, "buffs", V::F(16.0))], Call::OnSelf("rm_buffs_player_think", 2)),
            ("buffs, Vampire heals", vec![(2, "buff_vamp_ticks", V::F(3.0)), (2, "buff_vamp_healthpool", V::F(30.0)), (2, "buff_vamp_nexttick", V::F(0.0)), (2, "health", V::F(100.0)), (0, "g_buffs_vampire_limit", V::F(200.0)), (0, "g_buffs_vampire_pauserot", V::F(2.0))], Call::OnSelf("Buffs_ApplyVampire", 2)),
            ("buffs, Vampire waits", vec![(2, "buff_vamp_nexttick", V::At(5.0))], Call::OnSelf("Buffs_ApplyVampire", 2)),
            ("buffs, Vampire out of ticks", vec![(2, "buff_vamp_nexttick", V::F(0.0)), (2, "buff_vamp_ticks", V::F(0.0))], Call::OnSelf("Buffs_ApplyVampire", 2)),
            (
                "buffs, Conduit hurts foes",
                vec![(2, "effective_buffs", V::F(2048.0)), (2, "buff_conduit_next", V::F(0.0)), (2, "buff_conduit_hpool", V::F(10.0)), (2, "buff_conduit_apool", V::F(5.0)), (2, "buff_conduit_dpool", V::F(20.0)), (0, "g_buffs_conduit_range", V::F(100000.0)), (0, "team_teams", V::F(0.0)), (3, "health", V::F(150.0)), (4, "health", V::F(150.0))],
                Call::OnSelf("Buffs_ApplyConduit", 2),
            ),
            (
                "buffs, Conduit heals its team mate",
                vec![(2, "buff_conduit_next", V::F(0.0)), (2, "buff_conduit_hpool", V::F(10.0)), (2, "buff_conduit_apool", V::F(5.0)), (2, "buff_conduit_dpool", V::F(0.0)), (0, "team_teams", V::F(2.0)), (2, "team", V::F(5.0)), (3, "team", V::F(5.0)), (4, "team", V::F(14.0)), (3, "health", V::F(50.0))],
                Call::OnSelf("Buffs_ApplyConduit", 2),
            ),
            ("buffs, Conduit out of range", vec![(2, "buff_conduit_next", V::F(0.0)), (2, "buff_conduit_dpool", V::F(20.0)), (0, "g_buffs_conduit_range", V::F(1.0))], Call::OnSelf("Buffs_ApplyConduit", 2)),
            ("buffs, Conduit waits", vec![(2, "buff_conduit_next", V::At(5.0)), (2, "buff_conduit_dpool", V::F(20.0))], Call::OnSelf("Buffs_ApplyConduit", 2)),
            ("buffs, Conduit lost, its pools emptied", vec![(2, "buff_conduit_next", V::F(0.0)), (2, "effective_buffs", V::F(0.0)), (0, "team_teams", V::F(0.0)), (2, "team", V::F(0.0)), (3, "team", V::F(0.0)), (4, "team", V::F(0.0))], Call::OnSelf("Buffs_ApplyConduit", 2)),
            ("buffs cleared", vec![], Call::Args("rm_buffs_player_clear", 2, &[[1.0, 0.0, 0.0]])),
            // A buff pickup (`Buffs_BuffPickup_*`): who may take it, its
            // turn counting down, becoming active, touched (locked on,
            // taken), taken back when its owner loses the buffs, its
            // cooldowns, waypoint, reset and team swap.
            ("buff pickup made at random", vec![(0, "g_buffs_team_only", V::F(0.0))], Call::OnSelf("Buffs_Random_Spawn", 0)),
            ("buff pickup allowed, none held", vec![(BUFF_PICKUP | 1, "buffs", V::F(16.0)), (2, "buffs", V::F(0.0)), (0, "g_buffs_replace", V::F(0.0)), (0, "g_buffs_stack", V::F(0.0))], Call::EntArgs("Buffs_BuffPickup_PickupAllowed", BUFF_PICKUP | 1, &[[E2, 0.0, 0.0]])),
            ("buff pickup allowed, others held", vec![(2, "buffs", V::F(2.0))], Call::EntArgs("Buffs_BuffPickup_PickupAllowed", BUFF_PICKUP | 1, &[[E2, 0.0, 0.0]])),
            ("buff pickup allowed, stacking", vec![(0, "g_buffs_stack", V::F(1.0))], Call::EntArgs("Buffs_BuffPickup_PickupAllowed", BUFF_PICKUP | 1, &[[E2, 0.0, 0.0]])),
            ("buff pickup allowed, already held", vec![(2, "buffs", V::F(18.0))], Call::EntArgs("Buffs_BuffPickup_PickupAllowed", BUFF_PICKUP | 1, &[[E2, 0.0, 0.0]])),
            ("buff pickup allowed, replacing with the use button", vec![(2, "buffs", V::F(2.0)), (0, "g_buffs_stack", V::F(0.0)), (0, "g_buffs_replace", V::F(2.0)), (2, "buttonuse", V::F(1.0))], Call::EntArgs("Buffs_BuffPickup_PickupAllowed", BUFF_PICKUP | 1, &[[E2, 0.0, 0.0]])),
            ("buff pickup allowed, replacing without it", vec![(2, "buttonuse", V::F(0.0))], Call::EntArgs("Buffs_BuffPickup_PickupAllowed", BUFF_PICKUP | 1, &[[E2, 0.0, 0.0]])),
            ("buff pickup, shortest cooldown", vec![(0, "g_buffs_activate_delay", V::F(3.0)), (0, "g_buffs_activate_delay_dual", V::F(4.0)), (0, "g_buffs_reactivate_delay", V::F(2.5)), (0, "g_buffs_reactivate_delay_dual", V::F(5.0))], Call::OnSelf("Buffs_BuffPickup_GetShortestCooldown", 2)),
            ("buff pickup, first cooldown", vec![(0, "g_buffs_replace", V::F(0.0)), (2, "buffs", V::F(0.0))], Call::EntArgs("rm_buffs_set_initial_cooldown", BUFF_PICKUP | 1, &[])),
            ("buff pickup, first cooldown, two buffs", vec![(BUFF_PICKUP | 1, "buffs", V::F(18.0))], Call::EntArgs("rm_buffs_set_initial_cooldown", BUFF_PICKUP | 1, &[])),
            ("buff pickup counts down", vec![(BUFF_PICKUP | 1, "buff_activetime", V::F(0.01)), (BUFF_PICKUP | 1, "buff_active", V::F(0.0)), (BUFF_PICKUP | 1, "buff_activetime_updated", V::F(1.0))], Call::OnSelf("Buffs_BuffPickup_Think", BUFF_PICKUP | 1)),
            ("buff pickup's waypoint shown", vec![], Call::Args("Buffs_BuffPickup_Waypoint_VisibleForPlayer", BUFF_PICKUP_WP | BUFF_PICKUP | 1, &[[E2, 0.0, 0.0]])),
            ("buff pickup's waypoint shown, counting down", vec![(BUFF_PICKUP | 1, "buff_active", V::F(0.0)), (BUFF_PICKUP | 1, "buff_activetime", V::F(3.0))], Call::Args("Buffs_BuffPickup_Waypoint_VisibleForPlayer", BUFF_PICKUP_WP | BUFF_PICKUP | 1, &[[E2, 0.0, 0.0]])),
            ("buff pickup's waypoint hidden, idle", vec![(BUFF_PICKUP | 1, "buff_activetime", V::F(0.0))], Call::Args("Buffs_BuffPickup_Waypoint_VisibleForPlayer", BUFF_PICKUP_WP | BUFF_PICKUP | 1, &[[E2, 0.0, 0.0]])),
            ("buff pickup's waypoint hidden, held", vec![(BUFF_PICKUP | 1, "buff_active", V::F(1.0)), (2, "buffs", V::F(16.0))], Call::Args("Buffs_BuffPickup_Waypoint_VisibleForPlayer", BUFF_PICKUP_WP | BUFF_PICKUP | 1, &[[E2, 0.0, 0.0]])),
            ("buff pickup touched by player 4, locked on", vec![(BUFF_PICKUP | 1, "buff_active", V::F(0.0)), (BUFF_PICKUP | 1, "buff_activetime", V::F(3.0)), (0, "g_buffs_lockon", V::F(1.0)), (BUFF_PICKUP | 1, "buff_lockon", V::Raw(0)), (BUFF_PICKUP | 1, "team", V::F(0.0)), (4, "deadflag", V::F(0.0)), (4, "health", V::F(150.0))], Call::TouchBy("Buffs_BuffPickup_Touch", BUFF_PICKUP | 1, 4)),
            ("buff pickup touched by player 2, locked on another", vec![(BUFF_PICKUP | 1, "buff_active", V::F(1.0))], Call::TouchBy("Buffs_BuffPickup_Touch", BUFF_PICKUP | 1, 2)),
            ("buff pickup taken by player 2", vec![(BUFF_PICKUP | 1, "buff_lockon", V::Raw(0)), (BUFF_PICKUP | 1, "owner", V::Raw(0)), (2, "buffs", V::F(0.0))], Call::TouchBy("Buffs_BuffPickup_Touch", BUFF_PICKUP | 1, 2)),
            ("buff pickup taken, its turn", vec![], Call::OnSelf("Buffs_BuffPickup_Think", BUFF_PICKUP | 1)),
            ("buff pickup taken back, buffs lost", vec![(2, "buffs", V::F(0.0)), (BUFF_PICKUP | 1, "buff_active", V::F(0.0)), (BUFF_PICKUP | 1, "buff_activetime", V::F(0.0))], Call::OnSelf("Buffs_BuffPickup_Think", BUFF_PICKUP | 1)),
            ("buff pickup taken again, replacing", vec![(BUFF_PICKUP | 1, "owner", V::Raw(0)), (BUFF_PICKUP | 1, "buff_active", V::F(1.0)), (BUFF_PICKUP | 1, "buff_activetime", V::F(0.0)), (0, "g_buffs_replace", V::F(1.0)), (2, "buffs", V::F(1.0))], Call::Args("Buffs_BuffPickup_GiveTo", BUFF_PICKUP | 1, &[[E2, 0.0, 0.0]])),
            ("buff pickup taken back, its owner dead, a cooldown override", vec![(BUFF_PICKUP | 1, "buff_active", V::F(0.0)), (BUFF_PICKUP | 1, "buff_activetime", V::F(0.0)), (2, "buff_cdoverride", V::F(4.0)), (2, "deadflag", V::F(1.0))], Call::OnSelf("Buffs_BuffPickup_Think", BUFF_PICKUP | 1)),
            ("buff pickup, its buffs changed", vec![(2, "deadflag", V::F(0.0)), (BUFF_PICKUP | 1, "buffs", V::F(64.0)), (BUFF_PICKUP | 1, "SendFlags", V::F(0.0))], Call::OnSelf("Buffs_BuffPickup_Think", BUFF_PICKUP | 1)),
            ("buff pickup, a negative cooldown", vec![], Call::EntArgs("rm_buffs_set_cooldown", BUFF_PICKUP | 1, &[[-2.0, 0.0, 0.0]])),
            ("buff pickup, reactivated", vec![], Call::EntArgs("Buffs_BuffPickup_SetReactivateCooldown", BUFF_PICKUP | 1, &[])),
            ("buff pickup, its waypoint again", vec![], Call::OnSelf("Buffs_BuffPickup_ResetWaypoint", BUFF_PICKUP | 1)),
            ("buff pickup, team swapped", vec![(0, "team_teams", V::F(2.0)), (BUFF_PICKUP | 1, "team", V::F(5.0))], Call::OnSelf("Buffs_BuffPickup_TeamSwap", BUFF_PICKUP | 1)),
            ("buff pickup, not of its team", vec![(2, "team", V::F(5.0))], Call::TouchBy("Buffs_BuffPickup_Touch", BUFF_PICKUP | 1, 2)),
            ("buff pickup reset", vec![(0, "team_teams", V::F(0.0)), (BUFF_PICKUP | 1, "team", V::F(0.0)), (2, "team", V::F(0.0)), (BUFF_PICKUP | 1, "buffs", V::F(16.0))], Call::OnSelf("Buffs_BuffPickup_Reset", BUFF_PICKUP | 1)),
            // Buffs given (`rm_buffs_notify`, `target_buffs_use`, the
            // pickup standing in for a `target_buffs`): announced with a
            // team, then replacing, adding, all but, at random, to a dead
            // player.
            ("buffs announced, of a team", vec![], Call::Args("rm_buffs_notify", 2, &[[E2, 0.0, 0.0], [18.0, 0.0, 0.0], [5.0, 0.0, 0.0]])),
            ("target buffs, in place", vec![(0, "activator", V::Ent(2)), (2, "deadflag", V::F(0.0)), (2, "buffs", V::F(1.0)), (BUFF_PICKUP | 1, "buffs", V::F(16.0)), (BUFF_PICKUP | 1, "cnt", V::F(0.0)), (BUFF_PICKUP | 1, "spawnflags", V::F(0.0))], Call::OnSelf("target_buffs_use", BUFF_PICKUP | 1)),
            ("target buffs, added", vec![(BUFF_PICKUP | 1, "buffs", V::F(64.0)), (BUFF_PICKUP | 1, "spawnflags", V::F(1.0))], Call::OnSelf("target_buffs_use", BUFF_PICKUP | 1)),
            ("target buffs, all but", vec![(BUFF_PICKUP | 1, "buffs", V::F(80.0)), (BUFF_PICKUP | 1, "spawnflags", V::F(2.0))], Call::OnSelf("target_buffs_use", BUFF_PICKUP | 1)),
            ("target buffs, all but, added", vec![(2, "buffs", V::F(0.0)), (BUFF_PICKUP | 1, "spawnflags", V::F(3.0))], Call::OnSelf("target_buffs_use", BUFF_PICKUP | 1)),
            ("target buffs, two at random", vec![(2, "buffs", V::F(0.0)), (BUFF_PICKUP | 1, "buffs", V::F(75.0)), (BUFF_PICKUP | 1, "cnt", V::F(2.0)), (BUFF_PICKUP | 1, "spawnflags", V::F(0.0))], Call::OnSelf("target_buffs_use", BUFF_PICKUP | 1)),
            ("target buffs, to a dead player", vec![(2, "deadflag", V::F(1.0)), (BUFF_PICKUP | 1, "cnt", V::F(0.0))], Call::OnSelf("target_buffs_use", BUFF_PICKUP | 1)),
            ("target buffs, player 2 back", vec![(2, "deadflag", V::F(0.0)), (2, "buffs", V::F(0.0))], Call::OnSelf("rm_buffs_player_think", 2)),
            ("buff pickup removed", vec![], Call::OnSelf("rm_buffs_pickup_remove", BUFF_PICKUP | 1)),
            // The buffs' modifiers (`server/rm/buffs.qc`), player 2 with
            // each buff in effect; Endurance's damage over time on player 3,
            // thinking in the frames between; Guard's rot and
            // regeneration, down to a death by rot.
            ("buffs mods, Stealth's alpha", vec![(2, "effective_buffs", V::F(16384.0)), (2, "buffs", V::F(16384.0)), (2, "buff_stealth_time", V::At(-0.5)), (0, "g_buffs_stealth_alpha", V::F(0.2)), (0, "g_buffs_stealth_regaintime", V::F(2.0))], Call::Args("rm_buffs_player_alpha_mod", 2, &[[E2, 0.0, 0.0], [E4, 0.0, 0.0], [0.9, 0.0, 0.0]])),
            ("buffs mods, Stealth's alpha, regained", vec![(2, "buff_stealth_time", V::At(-5.0))], Call::Args("rm_buffs_player_alpha_mod", 2, &[[E2, 0.0, 0.0], [E4, 0.0, 0.0], [0.9, 0.0, 0.0]])),
            ("buffs mods, Stealth shown by firing", vec![], Call::Args("rm_buffs_WeaponPrepareAttack", 2, &[[0.0, 0.0, 0.0], [0.5, 0.0, 0.0]])),
            ("buffs mods, Stealth shown by capturing", vec![(2, "buff_stealth_time", V::F(0.0))], Call::Args("rm_buffs_capturing", 2, &[[E2, 0.0, 0.0]])),
            ("buffs mods, Haste fires faster", vec![(2, "effective_buffs", V::F(8.0)), (2, "buffs", V::F(8.0)), (0, "g_buffs_haste_refire_rate", V::F(0.7)), (0, "g_buffs_haste_move_rate", V::F(1.3))], Call::OnSelf("rm_buffs_weapon_rate_factor", 2)),
            ("buffs mods, Haste runs faster", vec![], Call::OnSelf("rm_buffs_physics_max_speed_mod", 2)),
            ("buffs mods, Supply's pickups", vec![(2, "effective_buffs", V::F(2.0)), (2, "buffs", V::F(2.0)), (0, "g_buffs_supply_pickup_multiplier", V::F(1.5))], Call::Args("rm_buffs_item_give_factor", 2, &[[E2, 0.0, 0.0], [10.0, 0.0, 0.0]])),
            ("buffs mods, Supply's clips", vec![(2, "effective_buffs", V::F(2.0)), (2, "buffs", V::F(2.0))], Call::Args("rm_buffs_weapon_clip_capacity_mod", 2, &[[7.0, 0.0, 0.0]])),
            ("buffs mods, Supply's nadget regeneration", vec![(0, "g_buffs_supply_hg_regenscale", V::F(1.25)), (0, "g_buffs_wrath_hgregen", V::F(2.0))], Call::Args("rm_buffs_nadget_regen", 2, &[[E2, 0.0, 0.0]])),
            ("buffs mods, Wrath and Supply's nadget regeneration", vec![(2, "effective_buffs", V::F(258.0)), (2, "buffs", V::F(258.0))], Call::Args("rm_buffs_nadget_regen", 2, &[[E2, 0.0, 0.0]])),
            ("buffs mods, Wrath's nadget power", vec![(0, "g_buffs_wrath_hgpower", V::F(1.5))], Call::Args("rm_buffs_nadget_power", 2, &[[E2, 0.0, 0.0]])),
            ("buffs mods, Wrath's nadget cooldown", vec![(0, "g_buffs_wrath_hgcooldown", V::F(0.5))], Call::Args("rm_buffs_nadget_cooldown", 2, &[[E2, 0.0, 0.0]])),
            ("buffs mods, Wrath's nadget pause", vec![(0, "g_buffs_wrath_hgregen_damagepause", V::F(0.25))], Call::Args("rm_buffs_nadget_regen_damage_pause", 2, &[[E2, 0.0, 0.0]])),
            ("buffs mods, Wrath's nadget bonus", vec![(0, "g_buffs_wrath_hgbonusmultiplier", V::F(3.0))], Call::Args("rm_buffs_nadget_bonus_multiplier", 2, &[[E2, 0.0, 0.0]])),
            ("buffs mods, no Wrath's nadget bonus", vec![], Call::Args("rm_buffs_nadget_bonus_multiplier", 2, &[[E4, 0.0, 0.0]])),
            // (A long regeneration time: without a nadget type, the
            // QuakeC's own `nadget_AdvanceRegen` would recurse forever.)
            ("buffs mods, Wrath's regeneration from damage", vec![(2, "effective_buffs", V::F(256.0)), (2, "buffs", V::F(256.0)), (0, "g_buffs_wrath_hgregen_fromdamage", V::F(0.02)), (2, "hg_regentime1", V::F(1000.0)), (2, "hg_regentime2", V::F(1000.0))], Call::Args("rm_buffs_wrath_damage", 2, &[[E4, 0.0, 0.0], [E2, 0.0, 0.0], [30.0, 0.0, 0.0], [1.0, 0.0, 0.0]])),
            ("buffs mods, Wrath's regeneration from damage, a secondary nadget", vec![(2, "hg_type2", V::F(1.0))], Call::Args("rm_buffs_wrath_damage", 2, &[[E4, 0.0, 0.0], [E2, 0.0, 0.0], [30.0, 0.0, 0.0], [1.0, 0.0, 0.0]])),
            ("buffs mods, no Wrath's regeneration from damage", vec![(2, "hg_type2", V::F(0.0))], Call::Args("rm_buffs_wrath_damage", 2, &[[E2, 0.0, 0.0], [E4, 0.0, 0.0], [30.0, 0.0, 0.0], [1.0, 0.0, 0.0]])),
            ("buffs mods, the Shiki point at spawn", vec![], Call::Args("rm_buffs_player_spawn", 2, &[[E2, 0.0, 0.0]])),
            ("buffs mods, Endurance's damage over time", vec![(2, "effective_buffs", V::F(0.0)), (2, "buffs", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "buff_endur_dmgpool", V::F(0.0))], Call::Args("rm_buffs_endurance_dot_apply", 2, &[[E3, 0.0, 0.0], [E2, 0.0, 0.0], [3.0, 0.0, 0.0], [30.0, 0.0, 0.0]])),
            ("buffs mods, Endurance's damage over time, more", vec![], Call::Args("rm_buffs_endurance_dot_apply", 2, &[[E3, 0.0, 0.0], [E2, 0.0, 0.0], [2.0, 0.0, 0.0], [12.0, 0.0, 0.0]])),
            ("buffs mods, Endurance's damage over time, another's", vec![(4, "health", V::F(150.0)), (3, "buff_endur_dmgpool", V::F(0.5))], Call::Args("rm_buffs_endurance_dot_apply", 2, &[[E3, 0.0, 0.0], [E4, 0.0, 0.0], [1.0, 0.0, 0.0], [5.0, 0.0, 0.0]])),
            ("buffs mods, Endurance's damage over time, on player 4 too at once", vec![], Call::Args("rm_buffs_endurance_dot_apply", 2, &[[E4, 0.0, 0.0], [E2, 0.0, 0.0], [1.0, 0.0, 0.0], [5.0, 0.0, 0.0]])),
            ("buffs mods, Endurance's damage over time, paid", vec![(3, "buff_endur_dmgpool", V::F(0.0))], Call::Args("rm_buffs_endurance_dot_get", 2, &[[E3, 0.0, 0.0], [E2, 0.0, 0.0]])),
            (
                "buffs mods, Guard's rot and regeneration",
                vec![(2, "effective_buffs", V::F(4.0)), (2, "buffs", V::F(4.0)), (2, "health", V::F(300.0)), (2, "armorvalue", V::F(20.0)), (2, "pauseregen_finished", V::F(0.0)), (2, "pauserothealth_finished", V::F(0.0)), (2, "pauserotarmor_finished", V::F(0.0)), (0, "g_buffs_guard_health", V::F(150.0)), (0, "g_buffs_guard_armor", V::F(170.0)), (0, "g_buffs_guard_armor_regen", V::F(0.1))],
                Call::OnSelf("rm_buffs_player_health_armor_mods_set", 2),
            ),
            ("buffs mods, Guard's armour rots to its own", vec![(2, "armorvalue", V::F(250.0)), (2, "pauserotarmor_finished", V::F(0.0)), (0, "g_balance_armor_rotstable", V::F(50.0)), (0, "g_balance_armor_rot", V::F(0.1)), (0, "g_balance_armor_rotlinear", V::F(1.0))], Call::OnSelf("rm_buffs_player_health_armor_mods_set", 2)),
            ("buffs mods, Guard's rot paused", vec![(2, "pauserothealth_finished", V::At(5.0)), (2, "pauseregen_finished", V::At(5.0))], Call::OnSelf("rm_buffs_player_health_armor_mods_set", 2)),
            ("buffs mods, no Guard", vec![(2, "effective_buffs", V::F(0.0)), (2, "buffs", V::F(0.0))], Call::OnSelf("rm_buffs_player_health_armor_mods_set", 2)),
            ("buffs mods, Guard's rot to death", vec![(2, "effective_buffs", V::F(4.0)), (2, "buffs", V::F(4.0)), (2, "health", V::F(0.25)), (0, "g_buffs_guard_health", V::F(-50.0)), (0, "g_balance_health_rotlinear", V::F(100.0))], Call::OnSelf("rm_buffs_player_health_armor_mods_set", 2)),
            ("buffs mods, player 2 back", vec![(2, "effective_buffs", V::F(0.0)), (2, "buffs", V::F(0.0)), (0, "g_buffs_guard_health", V::F(150.0)), (2, "classname", V::Str("player"))], Call::OnSelf("PutClientInServer", 2)),
            // No winners (`world_winners_clear`).
            ("winners cleared", vec![(2, "winning", V::F(1.0)), (3, "winning", V::F(1.0)), (4, "winning", V::F(2.0))], Call::OnSelf("world_winners_clear", 2)),
            // Slots without a client stay as they are; the last slot
            // counts.
            ("winners, empty slots", vec![(6, "winning", V::F(1.0)), (8, "winning", V::F(1.0)), (8, "flags", V::F(8.0))], Call::OnSelf("world_winners_clear", 2)),
            ("winners, empty slots back", vec![(6, "winning", V::F(0.0)), (8, "winning", V::F(0.0)), (8, "flags", V::F(0.0))], Call::OnSelf("world_winners_clear", 2)),
            // A player's frame end (`player_post_think`): its body
            // following, the keys held each way, none, and nothing in
            // the intermission.
            (
                "post think forward, right, jump, attack",
                vec![(2, "movement_x", V::F(300.0)), (2, "movement_y", V::F(200.0)), (2, "button2", V::F(1.0)), (2, "button5", V::F(0.0)), (2, "button0", V::F(1.0)), (2, "button3", V::F(0.0)), (2, "effects", V::F(8.0)), (2, "armorvalue", V::F(33.0))],
                Call::OnSelf("player_post_think", 2),
            ),
            (
                "post think back, left, crouch, second attack",
                vec![(2, "movement_x", V::F(-300.0)), (2, "movement_y", V::F(-200.0)), (2, "button2", V::F(0.0)), (2, "button5", V::F(1.0)), (2, "button0", V::F(0.0)), (2, "button3", V::F(1.0))],
                Call::OnSelf("player_post_think", 2),
            ),
            ("post think no keys", vec![(2, "movement_x", V::F(0.0)), (2, "movement_y", V::F(0.0)), (2, "button2", V::F(0.0)), (2, "button5", V::F(0.0)), (2, "button0", V::F(0.0)), (2, "button3", V::F(0.0)), (2, "pressedkeys", V::F(255.0))], Call::OnSelf("player_post_think", 2)),
            ("post think in the intermission, at once", vec![(0, "map_intermission_running", V::F(1.0)), (2, "movement_x", V::F(300.0)), (2, "pressedkeys", V::F(0.0))], Call::OnSelf("player_post_think", 2)),
            ("post think after the intermission", vec![(0, "map_intermission_running", V::F(0.0))], Call::OnSelf("player_post_think", 2)),
            // A frame's end (`EndFrame`): player 4 (a person) hit, hit
            // by typing, then spectating player 2 who is hit.
            ("frame end, a hit", vec![(0, "msg_entity", V::Raw(0)), (4, "hitsound", V::F(1.0)), (4, "typehitsound", V::F(0.0)), (2, "hitsound", V::F(1.0))], Call::OnSelf("EndFrame", 2)),
            ("frame end, a typing hit", vec![(4, "hitsound", V::F(1.0)), (4, "typehitsound", V::F(1.0))], Call::OnSelf("EndFrame", 2)),
            ("frame end, spectating a hit, at once", vec![(4, "clientcamera", V::Ent(2)), (2, "hitsound", V::F(1.0)), (2, "typehitsound", V::F(0.0))], Call::OnSelf("EndFrame", 3)),
            ("frame end, spectating a typing hit, at once", vec![(4, "clientcamera", V::Ent(2)), (2, "typehitsound", V::F(1.0))], Call::OnSelf("EndFrame", 3)),
            ("frame end, spectating no hit", vec![(4, "clientcamera", V::Ent(2)), (2, "hitsound", V::F(0.0)), (4, "hitsound", V::F(1.0))], Call::OnSelf("EndFrame", 3)),
            ("frame end, own camera again", vec![(4, "clientcamera", V::Ent(4))], Call::OnSelf("EndFrame", 3)),
            // A frame's start (`StartFrame`) again, and with player 2's
            // think due (a think given: a due `nextthink` without one
            // stops DarkPlaces, "QC function self.think is missing").
            ("frame start again", vec![], Call::OnSelf("StartFrame", 3)),
            ("frame start with a think due", vec![(2, "think", V::Fn("stdproc_nothing")), (2, "nextthink", V::At(-0.01))], Call::OnSelf("StartFrame", 3)),
            // Entities the QuakeC moves (`VM_MOVETYPE_QCWALK`) think at
            // the frame's start: due now, later, without a think.
            ("frame start, a walker due now", vec![(ENTCS | 3, "movetype", V::F(128.0)), (ENTCS | 3, "think", V::Fn("stdproc_nothing")), (ENTCS | 3, "nextthink", V::At(0.0))], Call::OnSelf("StartFrame", 3)),
            ("frame start, a walker due", vec![(ENTCS | 3, "nextthink", V::At(-0.5))], Call::OnSelf("StartFrame", 3)),
            ("frame start, a walker later", vec![(ENTCS | 3, "nextthink", V::At(1.0))], Call::OnSelf("StartFrame", 3)),
            ("frame start, a walker without think", vec![(ENTCS | 3, "think", V::Raw(0)), (ENTCS | 3, "nextthink", V::At(-0.5))], Call::OnSelf("StartFrame", 3)),
            ("frame start, walking over", vec![(ENTCS | 3, "movetype", V::Copy(ENTCS | 4)), (ENTCS | 3, "think", V::Fn("player_info_think")), (ENTCS | 3, "nextthink", V::At(0.0))], Call::OnSelf("StartFrame", 3)),
            // The creatures' frame (`world_creature_frame`): water,
            // a gasp and a splash, drowning, lava, slime, plain water,
            // out of it, falls alive and dead, noclip.
            (
                "creatures, into water",
                vec![(3, "waterlevel", V::F(1.0)), (3, "watertype", V::F(-3.0)), (3, "flags", V::F(520.0)), (3, "air_finished", V::At(5.0)), (3, "nextstep", V::At(-1.0)), (3, "velocity_x", V::F(300.0)), (3, "velocity_y", V::F(0.0))],
                Call::OnSelf("world_creature_frame", 2),
            ),
            (
                "creatures, drowning",
                vec![(3, "waterlevel", V::F(3.0)), (3, "watertype", V::F(-3.0)), (3, "flags", V::F(536.0)), (3, "air_finished", V::At(-1.0)), (3, "deadflag", V::F(0.0)), (3, "pain_finished", V::At(-1.0)), (3, "health", V::F(150.0)), (3, "spawnshieldtime", V::F(0.0))],
                Call::OnSelf("world_creature_frame", 2),
            ),
            (
                "creatures, drowning shielded",
                vec![(3, "waterlevel", V::F(3.0)), (3, "watertype", V::F(-3.0)), (3, "flags", V::F(536.0)), (3, "air_finished", V::At(-1.0)), (3, "deadflag", V::F(0.0)), (3, "pain_finished", V::At(-1.0)), (3, "health", V::F(150.0)), (3, "spawnshieldtime", V::At(5.0))],
                Call::OnSelf("world_creature_frame", 2),
            ),
            (
                "creatures, under water with air",
                vec![(3, "waterlevel", V::F(3.0)), (3, "watertype", V::F(-3.0)), (3, "flags", V::F(536.0)), (3, "air_finished", V::At(5.0)), (3, "dmgtime", V::At(-1.0))],
                Call::OnSelf("world_creature_frame", 2),
            ),
            (
                "creatures, in lava",
                vec![(0, "g_lava_damage_factor", V::F(10.0)), (0, "g_lava_fire_factor", V::F(5.0)), (0, "g_lava_fire_time", V::F(2.0)), (3, "waterlevel", V::F(2.0)), (3, "watertype", V::F(-5.0)), (3, "flags", V::F(536.0)), (3, "dmgtime", V::At(-1.0)), (3, "watersound_finished", V::At(-1.0)), (3, "health", V::F(150.0)), (3, "spawnshieldtime", V::F(0.0))],
                Call::OnSelf("world_creature_frame", 2),
            ),
            (
                "creatures, in lava, sound done",
                vec![(3, "waterlevel", V::F(1.0)), (3, "watertype", V::F(-5.0)), (3, "flags", V::F(536.0)), (3, "dmgtime", V::At(-1.0)), (3, "watersound_finished", V::At(1.0)), (3, "health", V::F(150.0))],
                Call::OnSelf("world_creature_frame", 2),
            ),
            (
                "creatures, in slime",
                vec![(3, "waterlevel", V::F(2.0)), (3, "watertype", V::F(-4.0)), (3, "flags", V::F(536.0)), (3, "dmgtime", V::At(-1.0)), (3, "watersound_finished", V::At(-1.0)), (3, "health", V::F(150.0)), (3, "spawnshieldtime", V::F(0.0))],
                Call::OnSelf("world_creature_frame", 2),
            ),
            ("creatures, out of water", vec![(3, "waterlevel", V::F(0.0)), (3, "flags", V::F(536.0)), (3, "dmgtime", V::At(3.0))], Call::OnSelf("world_creature_frame", 2)),
            (
                "creatures, a fall",
                vec![(0, "g_balance_falldamage_minspeed", V::F(300.0)), (0, "g_balance_falldamage_factor", V::F(0.1)), (0, "g_balance_falldamage_maxdamage", V::F(40.0)), (3, "oldvelocity_z", V::F(-1000.0)), (3, "velocity_z", V::F(0.0)), (3, "health", V::F(150.0)), (3, "spawnshieldtime", V::F(0.0))],
                Call::OnSelf("world_creature_frame", 2),
            ),
            (
                "creatures, a long fall",
                vec![(0, "g_balance_falldamage_minspeed", V::F(300.0)), (0, "g_balance_falldamage_factor", V::F(0.1)), (0, "g_balance_falldamage_maxdamage", V::F(20.0)), (3, "oldvelocity_z", V::F(-2000.0)), (3, "velocity_z", V::F(0.0)), (3, "health", V::F(150.0))],
                Call::OnSelf("world_creature_frame", 2),
            ),
            ("creatures, a fall without damage", vec![(0, "g_balance_falldamage_minspeed", V::F(300.0)), (0, "g_balance_falldamage_factor", V::F(0.0)), (3, "oldvelocity_z", V::F(-1000.0)), (3, "velocity_z", V::F(0.0)), (3, "health", V::F(150.0)), (3, "spawnshieldtime", V::F(0.0)), (3, "pain_finished", V::At(-1.0))], Call::OnSelf("world_creature_frame", 2)),
            ("creatures, a small fall", vec![(0, "g_balance_falldamage_minspeed", V::F(300.0)), (3, "oldvelocity_z", V::F(-200.0)), (3, "velocity_z", V::F(0.0))], Call::OnSelf("world_creature_frame", 2)),
            (
                "creatures, a dead fall, at once",
                vec![(0, "g_balance_falldamage_deadminspeed", V::F(100.0)), (0, "g_balance_falldamage_factor", V::F(0.1)), (3, "deadflag", V::F(1.0)), (3, "oldvelocity_z", V::F(-1000.0)), (3, "velocity_z", V::F(0.0)), (3, "health", V::F(150.0))],
                Call::OnSelf("world_creature_frame", 2),
            ),
            (
                "creatures, drowning dead, at once",
                vec![(3, "deadflag", V::F(1.0)), (3, "waterlevel", V::F(3.0)), (3, "watertype", V::F(-3.0)), (3, "flags", V::F(536.0)), (3, "air_finished", V::At(-1.0)), (3, "pain_finished", V::At(-1.0)), (3, "health", V::F(150.0)), (3, "oldvelocity_z", V::F(0.0)), (3, "velocity_z", V::F(0.0))],
                Call::OnSelf("world_creature_frame", 2),
            ),
            ("creatures, alive again", vec![(3, "deadflag", V::F(0.0))], Call::OnSelf("world_creature_frame", 2)),
            ("creatures, noclip, at once", vec![(3, "movetype", V::F(8.0)), (3, "waterlevel", V::F(1.0)), (3, "flags", V::F(520.0)), (3, "oldvelocity_z", V::F(-1000.0))], Call::OnSelf("world_creature_frame", 2)),
            ("creatures, noclip over", vec![(3, "movetype", V::Copy(4))], Call::OnSelf("world_creature_frame", 2)),
            // What each viewer sees (the `*_customize` functions, `self`
            // the entity, `other` the viewer): the info entity of an
            // enemy, a teammate, itself, a spectator's, a dead player's,
            // without enemy names; the body, torso and gun the same ways.
            // A body and a gun of its own first for player 2: earlier
            // cases ("alpha of a spectator") remove the ones it had.
            ("body made again", vec![], Call::Args("player_body_spawn", 2, &[[0.0, 0.0, 0.0]])),
            ("gun made again", vec![], Call::OnSelf("weapon_model_spawn", 2)),
            ("customize info, an enemy", vec![(0, "g_showenemynames", V::F(1.0)), (0, "team_teams", V::F(0.0)), (ENTCS | 2, "effects", V::F(512.0))], Call::TouchBy("player_info_customize", ENTCS | 2, 3)),
            ("customize info, an enemy shown as its body", vec![(0, "g_showenemynames", V::F(1.0)), (ENTCS | 2, "enemy", V::Ent(BODY | BODY2 | 3))], Call::TouchBy("player_info_customize", ENTCS | 2, 3)),
            ("customize info, no enemy names", vec![(0, "g_showenemynames", V::F(0.0))], Call::TouchBy("player_info_customize", ENTCS | 2, 3)),
            ("customize info, a teammate, at once", vec![(0, "team_teams", V::F(2.0)), (2, "team", V::F(5.0)), (3, "team", V::F(5.0)), (ENTCS | 2, "effects", V::F(0.0))], Call::TouchBy("player_info_customize", ENTCS | 2, 3)),
            ("customize info, another team, at once", vec![(0, "team_teams", V::F(2.0)), (0, "g_showenemynames", V::F(1.0)), (2, "team", V::F(5.0)), (3, "team", V::F(14.0))], Call::TouchBy("player_info_customize", ENTCS | 2, 3)),
            ("customize info, teams off", vec![(ENTCS | 2, "enemy", V::Raw(0)), (0, "team_teams", V::F(0.0)), (2, "team", V::Copy(4)), (3, "team", V::Copy(4))], Call::TouchBy("player_info_customize", ENTCS | 2, 3)),
            ("customize info, itself", vec![], Call::TouchBy("player_info_customize", ENTCS | 2, 2)),
            ("customize info, a spectator, at once", vec![(4, "clientcamera", V::Ent(2))], Call::TouchBy("player_info_customize", ENTCS | 2, 4)),
            ("customize info, dead, at once", vec![(4, "clientcamera", V::Ent(4)), (2, "deadflag", V::F(1.0))], Call::TouchBy("player_info_customize", ENTCS | 2, 3)),
            ("customize info, respawning, at once", vec![(2, "deadflag", V::F(4.0))], Call::TouchBy("player_info_customize", ENTCS | 2, 3)),
            ("customize info, alive again", vec![(2, "deadflag", V::F(0.0))], Call::TouchBy("player_info_customize", ENTCS | 2, 3)),
            ("customize body, an enemy", vec![(BODY | BODY2 | 2, "exteriormodeltoclient", V::Ent(3)), (BODY | BODY2 | 2, "effects", V::F(8192.0))], Call::TouchBy("player_body_base_customize", BODY | BODY2 | 2, 3)),
            ("customize body, itself", vec![], Call::TouchBy("player_body_base_customize", BODY | BODY2 | 2, 2)),
            ("customize body, a spectator, at once", vec![(4, "clientcamera", V::Ent(2))], Call::TouchBy("player_body_base_customize", BODY | BODY2 | 2, 4)),
            ("customize body, no spectator", vec![(4, "clientcamera", V::Ent(4))], Call::TouchBy("player_body_base_customize", BODY | BODY2 | 2, 4)),
            ("customize torso, an enemy", vec![(BODY | BODY2 | 2, "effects", V::F(8192.0))], Call::TouchBy("player_body_torso_customize", BODY | BODY2 | 2, 3)),
            ("customize torso, itself", vec![], Call::TouchBy("player_body_torso_customize", BODY | BODY2 | 2, 2)),
            ("customize gun, its player", vec![(WEAPON | 2, "viewmodelforclient", V::Raw(0))], Call::TouchBy("weapon_model_customize", WEAPON | 2, 2)),
            ("customize gun, another", vec![], Call::TouchBy("weapon_model_customize", WEAPON | 2, 3)),
            ("customize gun, a spectator, at once", vec![(4, "clientcamera", V::Ent(2))], Call::TouchBy("weapon_model_customize", WEAPON | 2, 4)),
            ("customize gun, its player spectating, at once", vec![(4, "clientcamera", V::Ent(4)), (2, "clientcamera", V::Ent(3))], Call::TouchBy("weapon_model_customize", WEAPON | 2, 3)),
            ("customize gun, its player back", vec![(2, "clientcamera", V::Ent(2))], Call::TouchBy("weapon_model_customize", WEAPON | 2, 2)),
            ("customize model, itself", vec![(BODY | 2, "tag_entity", V::Ent(BODY | BODY2 | 2)), (3, "cvar_cl_playerdetailreduction", V::F(0.0))], Call::TouchBy("player_body_customize", BODY | 2, 2)),
            ("customize model, an enemy", vec![(BODY | 2, "modelindex_lod0", V::F(3.0)), (BODY | 2, "modelindex_lod1", V::F(4.0)), (BODY | 2, "modelindex_lod2", V::F(5.0))], Call::TouchBy("player_body_customize", BODY | 2, 3)),
            ("customize model, not attached", vec![(BODY | 2, "tag_entity", V::Raw(0)), (BODY | 2, "effects", V::F(8192.0))], Call::TouchBy("player_body_customize", BODY | 2, 3)),
            ("customize model, its guns", vec![(BODY | 2, "weaponentity", V::Ent(WEAPON | 2)), (BODY | 2, "exteriorweaponentity", V::Ent(EXTERIOR | 2)), (BODY | 2, "alpha", V::F(0.5))], Call::TouchBy("player_body_customize", BODY | 2, 3)),
            ("customize model, a gun", vec![(BODY | 2, "exteriorweaponentity", V::Raw(0)), (WEAPON | 2, "alpha", V::F(0.25))], Call::TouchBy("player_body_customize", BODY | 2, 3)),
            ("customize model, lowest detail", vec![(3, "cvar_cl_playerdetailreduction", V::F(-2.0))], Call::TouchBy("player_body_customize", BODY | 2, 3)),
            ("customize model, below lowest", vec![(3, "cvar_cl_playerdetailreduction", V::F(-3.0))], Call::TouchBy("player_body_customize", BODY | 2, 3)),
            ("customize model, middle detail", vec![(3, "cvar_cl_playerdetailreduction", V::F(-1.0))], Call::TouchBy("player_body_customize", BODY | 2, 3)),
            ("customize model, between", vec![(3, "cvar_cl_playerdetailreduction", V::F(-1.5))], Call::TouchBy("player_body_customize", BODY | 2, 3)),
            ("customize model, high detail", vec![(3, "cvar_cl_playerdetailreduction", V::F(-0.5))], Call::TouchBy("player_body_customize", BODY | 2, 3)),
            ("customize model, far", vec![(3, "cvar_cl_playerdetailreduction", V::F(1.0)), (0, "sv_loddistance1", V::F(1.0)), (0, "sv_loddistance2", V::F(100000.0))], Call::TouchBy("player_body_customize", BODY | 2, 3)),
            ("customize model, farthest", vec![(0, "sv_loddistance2", V::F(2.0))], Call::TouchBy("player_body_customize", BODY | 2, 3)),
            ("customize model, near", vec![(0, "sv_loddistance1", V::F(100000.0)), (0, "sv_loddistance2", V::F(200000.0))], Call::TouchBy("player_body_customize", BODY | 2, 3)),
            ("customize model, at 100", vec![(3, "cvar_cl_playerdetailreduction", V::F(0.001)), (0, "sv_loddistance1", V::F(0.0)), (0, "sv_loddistance2", V::F(1000.0))], Call::TouchBy("player_body_customize", BODY | 2, 3)),
            ("customize model, no reduction, distances below 0", vec![(3, "cvar_cl_playerdetailreduction", V::F(0.0)), (0, "sv_loddistance1", V::F(-1.0)), (0, "sv_loddistance2", V::F(-1.0))], Call::TouchBy("player_body_customize", BODY | 2, 3)),
            // A viewer (player 3's info entity) right on player 2: the
            // distance 0, so `far` is 100 × the reduction exactly.
            ("customize model, close, middle", vec![(ENTCS | 3, "cvar_cl_playerdetailreduction", V::F(1.0)), (ENTCS | 3, "origin_x", V::Copy(2)), (ENTCS | 3, "origin_y", V::Copy(2)), (ENTCS | 3, "origin_z", V::Copy(2)), (0, "sv_loddistance1", V::F(99.5)), (0, "sv_loddistance2", V::F(1000.0))], Call::TouchBy("player_body_customize", BODY | 2, ENTCS | 3)),
            ("customize model, close, far", vec![(0, "sv_loddistance1", V::F(0.0)), (0, "sv_loddistance2", V::F(99.5))], Call::TouchBy("player_body_customize", BODY | 2, ENTCS | 3)),
            ("customize model, close, near", vec![(0, "sv_loddistance1", V::F(100.5)), (0, "sv_loddistance2", V::F(1000.0))], Call::TouchBy("player_body_customize", BODY | 2, ENTCS | 3)),
            ("customize model, distance back", vec![(3, "cvar_cl_playerdetailreduction", V::F(0.0)), (0, "sv_loddistance1", V::F(1000.0)), (0, "sv_loddistance2", V::F(2000.0))], Call::TouchBy("player_body_customize", BODY | 2, 3)),
            ("customize spectators, a spectator", vec![(4, "client_flags", V::F(128.0)), (4, "clientcamera", V::Ent(2))], Call::TouchBy("player_info_spec_customize", ENTCS | 2, 4)),
            ("customize spectators, not asked", vec![(4, "client_flags", V::F(1.0))], Call::TouchBy("player_info_spec_customize", ENTCS | 2, 4)),
            ("customize spectators, another", vec![(4, "client_flags", V::F(129.0)), (4, "clientcamera", V::Ent(3))], Call::TouchBy("player_info_spec_customize", ENTCS | 2, 4)),
            ("customize spectators, not playing, at once", vec![(4, "clientcamera", V::Ent(2)), (2, "classname", V::Str("observer"))], Call::TouchBy("player_info_spec_customize", ENTCS | 2, 4)),
            ("customize spectators, back", vec![(2, "classname", V::Str("player")), (4, "client_flags", V::F(0.0)), (4, "clientcamera", V::Ent(4))], Call::TouchBy("player_info_spec_customize", ENTCS | 2, 4)),
            // Players barely seen (the alpha chain giving `min` of its
            // arguments, a tiny alpha) and unseen (`stdproc_false`): the
            // chain kept in invisibility's unused next, then put back.
            (
                "customize info, barely seen",
                vec![(0, "powerup_invisibility_player_alpha_mod_next", V::Global("plugin_chain_player_alpha_mod")), (0, "plugin_chain_player_alpha_mod", V::Fn("min")), (0, "g_showenemynames", V::F(1.0)), (0, "team_teams", V::F(0.0)), (ENTCS | 2, "enemy", V::Ent(BODY | BODY2 | 2))],
                Call::TouchBy("player_info_customize", ENTCS | 2, 3),
            ),
            ("customize info, barely seen, another body", vec![(ENTCS | 2, "enemy", V::Raw(0))], Call::TouchBy("player_info_customize", ENTCS | 2, 3)),
            ("customize body, unseen", vec![(0, "plugin_chain_player_alpha_mod", V::Fn("stdproc_false"))], Call::TouchBy("player_body_base_customize", BODY | BODY2 | 2, 3)),
            ("customize torso, unseen", vec![], Call::TouchBy("player_body_torso_customize", BODY | BODY2 | 2, 3)),
            ("customize model, unseen", vec![], Call::TouchBy("player_body_customize", BODY | 2, 3)),
            ("customize exterior gun, unseen", vec![], Call::TouchBy("weapon_model_exterior_customize", EXTERIOR | 2, 3)),
            ("customize, seen again", vec![(0, "plugin_chain_player_alpha_mod", V::Global("powerup_invisibility_player_alpha_mod_next"))], Call::TouchBy("player_body_base_customize", BODY | BODY2 | 2, 3)),
            ("customize exterior gun, an enemy", vec![(EXTERIOR | 2, "alpha", V::F(0.0))], Call::TouchBy("weapon_model_exterior_customize", EXTERIOR | 2, 3)),
            ("customize exterior gun, itself", vec![], Call::TouchBy("weapon_model_exterior_customize", EXTERIOR | 2, 2)),
            // Lag compensation: a person's shot (player 4, a `ping` in
            // milliseconds, at most 0.4 s) takes the others back, then
            // puts them back; a bot's (no latency) and the world's take
            // no one back.
            ("antilag, a person shoots", vec![(4, "ping", V::F(100.0)), (4, "dphitcontentsmask", V::F(3.0))], Call::EntArgs("antilag_begin", 4, &[])),
            ("antilag, the shot over", vec![], Call::OnSelf("antilag_end", 4)),
            ("antilag, a slow person shoots", vec![(4, "ping", V::F(900.0))], Call::EntArgs("antilag_begin", 4, &[])),
            ("antilag, the slow shot over", vec![], Call::OnSelf("antilag_end", 4)),
            ("antilag, a following person shoots", vec![(4, "ping", V::F(50.0)), (4, "movetype", V::F(12.0)), (4, "antilag_saved_origin_x", V::F(12345.0))], Call::EntArgs("antilag_begin", 4, &[])),
            ("antilag, the following shot over", vec![], Call::OnSelf("antilag_end", 4)),
            ("antilag, not following", vec![(4, "movetype", V::Copy(3))], Call::EntArgs("antilag_begin", 4, &[])),
            ("antilag, over again", vec![(3, "movetype", V::F(12.0))], Call::OnSelf("antilag_end", 4)),
            // A client's view angles sent to the person watching it, or
            // to itself; cameras picked for clients and dropped (by
            // Jailbreak's picker: a player of the other team looks
            // through player 2) and a picker dropped that is not the
            // current one; a hit stopping friction, of the moving player
            // or another, already stopped or not, the stop bounded; the
            // damage score, out of teams, to a teammate or not, to
            // itself, by the Port-O-Launch, by an attacker without score.
            ("view angles, watched", vec![(4, "clientcamera", V::Raw(3)), (0, "msg_entity", V::Raw(0))], Call::Args("client_view_angles_set", 3, &[[E3, 0.0, 0.0], [10.0, 90.0, -5.0]])),
            ("view angles, its own", vec![(4, "clientcamera", V::Raw(4))], Call::Args("client_view_angles_set", 4, &[[E4, 0.0, 0.0], [-30.0, 180.0, 0.0]])),
            ("view angles, of a bot unwatched", vec![], Call::Args("client_view_angles_set", 2, &[[E2, 0.0, 0.0], [0.0, 45.0, 0.0]])),
            ("cameras picked", vec![(0, "jb_camera_view", V::Raw(2)), (2, "team", V::F(5.0)), (3, "team", V::F(14.0)), (4, "classname", V::Str("spectator")), (4, "clientcamera", V::Raw(3)), (4, "enemy", V::Raw(3)), (6, "clientcamera", V::Raw(2))], Call::FnArgs("spectator_camera_adjust", 4, "jb_camera_view_adjust", &[])),
            ("cameras dropped, another picker", vec![], Call::FnArgs("spectator_camera_unadjust", 4, "world_winners_clear", &[[E3, 0.0, 0.0]])),
            ("cameras dropped", vec![], Call::FnArgs("spectator_camera_unadjust", 4, "jb_camera_view_adjust", &[[E2, 0.0, 0.0]])),
            ("cameras back", vec![(4, "classname", V::Str("player")), (2, "team", V::Copy(4)), (3, "team", V::Copy(4)), (3, "clientcamera", V::Raw(3)), (4, "clientcamera", V::Raw(4)), (2, "clientcamera", V::Raw(2)), (6, "clientcamera", V::Raw(0)), (0, "jb_camera_view", V::Raw(0))], Call::FnArgs("spectator_camera_unadjust", 4, "jb_camera_view_adjust", &[[E2, 0.0, 0.0]])),
            ("friction stopped, another", vec![(0, "physics_player_damage_handle_next", V::Fn("stdproc_false")), (0, "physics_current_player", V::Raw(2)), (3, "physics_nofriction_time", V::F(0.0))], Call::Args("physics_player_damage_handle", 3, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [50.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("friction stopped, already", vec![(3, "physics_nofriction_time", V::F(0.3))], Call::Args("physics_player_damage_handle", 3, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [50.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("friction stopped, little", vec![(3, "physics_nofriction_time", V::F(0.0))], Call::Args("physics_player_damage_handle", 3, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("friction stopped, the moving one", vec![(0, "physics_current_player", V::Raw(3)), (0, "physics_nofriction", V::F(0.0))], Call::Args("physics_player_damage_handle", 3, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [500.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("friction stopped, the moving one already", vec![(0, "physics_nofriction", V::F(0.1))], Call::Args("physics_player_damage_handle", 3, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [70.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("friction stopped, its next", vec![(0, "physics_nofriction", V::F(0.0)), (0, "physics_current_player", V::Raw(0)), (0, "physics_player_damage_handle_next", V::Fn("max"))], Call::Args("physics_player_damage_handle", 3, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [70.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("damage score", vec![(0, "damage_score_player_damage_handle_next", V::Fn("stdproc_false")), (0, "team_teams", V::F(0.0)), (0, "DAMAGE_SCORE", V::F(1.0))], Call::Args("damage_score_player_damage_handle", 3, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [25.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("damage score, a teammate", vec![(0, "team_teams", V::F(2.0)), (2, "team", V::F(5.0)), (3, "team", V::F(5.0))], Call::Args("damage_score_player_damage_handle", 3, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [25.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("damage score, another team", vec![(3, "team", V::F(14.0))], Call::Args("damage_score_player_damage_handle", 3, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [30.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("damage score, itself", vec![(0, "team_teams", V::F(0.0)), (2, "team", V::Copy(4)), (3, "team", V::Copy(4))], Call::Args("damage_score_player_damage_handle", 3, &[[E3, 0.0, 0.0], [E3, 0.0, 0.0], [30.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("damage score, by the Port-O-Launch", vec![], Call::Args("damage_score_player_damage_handle", 3, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [30.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("damage score, no scorekeeper", vec![], Call::Args("damage_score_player_damage_handle", 3, &[[0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [30.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("damage score, its next", vec![(0, "damage_score_player_damage_handle_next", V::Fn("max"))], Call::Args("damage_score_player_damage_handle", 3, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [30.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("antilag, an observer is not taken back", vec![(3, "classname", V::Str("observer")), (3, "antilag_saved_origin_z", V::F(999.0)), (4, "ping", V::F(100.0))], Call::EntArgs("antilag_begin", 4, &[])),
            ("antilag, the observer's shot over", vec![], Call::OnSelf("antilag_end", 4)),
            ("antilag, a player again", vec![(3, "classname", V::Str("player"))], Call::OnSelf("antilag_end", 4)),
            ("antilag, a bot shoots", vec![(3, "movetype", V::Copy(2)), (2, "dphitcontentsmask", V::F(1.0))], Call::EntArgs("antilag_begin", 2, &[])),
            ("antilag, the bot's shot over", vec![], Call::OnSelf("antilag_end", 2)),
            ("antilag, the world shoots", vec![], Call::Args("antilag_begin", 2, &[[0.0, 0.0, 0.0]])),
            ("antilag, the world's shot over", vec![(0, "antilag_lag", V::F(0.25))], Call::OnSelf("antilag_end", 2)),
            ("antilag, an entity on the chain", vec![(0, "antilag_lag", V::F(0.0)), (ENTCS | 2, "origin_y", V::F(-555.0))], Call::EntArgs("antilag_add", ENTCS | 2, &[])),
            ("antilag, a second on the chain", vec![], Call::EntArgs("antilag_add", ENTCS | 3, &[])),
            ("antilag, the chain shot", vec![(4, "ping", V::F(200.0)), (4, "movetype", V::Copy(2)), (ENTCS | 2, "antilag_saved_origin_x", V::F(12345.0)), (ENTCS | 3, "antilag_saved_origin_y", V::F(-12345.0))], Call::EntArgs("antilag_begin", 4, &[])),
            ("antilag, the chain shot over", vec![(0, "antilag_lag", V::F(0.2)), (ENTCS | 2, "origin_x", V::F(777.0))], Call::OnSelf("antilag_end", 4)),
            ("antilag, one off the chain's end", vec![], Call::EntArgs("antilag_remove", ENTCS | 2, &[])),
            ("antilag, one not on the chain", vec![], Call::EntArgs("antilag_remove", ENTCS | 4, &[])),
            ("antilag, the chain's first off", vec![(ENTCS | 2, "antilag_chain", V::Raw(0))], Call::EntArgs("antilag_remove", ENTCS | 3, &[])),
            ("antilag, off an empty chain", vec![], Call::EntArgs("antilag_remove", ENTCS | 3, &[])),
            ("antilag, three on the chain, at once", vec![], Call::EntArgs("antilag_add", ENTCS | 2, &[])),
            ("antilag, three on the chain, again, at once", vec![], Call::EntArgs("antilag_add", ENTCS | 3, &[])),
            ("antilag, three on the chain", vec![], Call::EntArgs("antilag_add", ENTCS | 4, &[])),
            ("antilag, the last off", vec![], Call::EntArgs("antilag_remove", ENTCS | 2, &[])),
            ("antilag, the middle off", vec![], Call::EntArgs("antilag_remove", ENTCS | 3, &[])),
            ("antilag, the chain emptied, at once", vec![], Call::EntArgs("antilag_remove", ENTCS | 4, &[])),
            ("antilag, the chain emptied", vec![], Call::EntArgs("antilag_remove", ENTCS | 2, &[])),
            ("antilag, one taken back", vec![], Call::EntArgs("antilag_takeback", 3, &[[1.0, 0.0, 0.0]])),
            ("antilag, one put back", vec![], Call::EntArgs("antilag_restore", 3, &[])),
            ("antilag, a point between", vec![], Call::Args("antilag_lerp", 2, &[[1.0, 0.0, 0.0], [1.0, 2.0, 3.0], [2.0, 0.0, 0.0], [10.0, 20.0, -30.0], [1.25, 0.0, 0.0]])),
            ("antilag, a point beyond", vec![], Call::Args("antilag_lerp", 2, &[[1.0, 0.0, 0.0], [1.0, 2.0, 3.0], [2.0, 0.0, 0.0], [10.0, 20.0, -30.0], [3.5, 0.0, 0.0]])),
            // Powerups: each one's frame (`powerup_*_player_effects`, the
            // chain's next a function doing nothing), held, worn off (a
            // person told), given, fading, faded, a person's countdown;
            // the damage and force factors, the speed factors, the
            // invisible alpha, the drops at death.
            ("powerup invincible, held", vec![(0, "powerup_invincible_player_effects_next", V::Fn("stdproc_nothing")), (2, "items", V::F(16384.0)), (2, "invincible_finished", V::At(10.0)), (2, "effects", V::F(0.0))], Call::OnSelf("powerup_invincible_player_effects", 2)),
            ("powerup invincible, worn off", vec![(2, "invincible_finished", V::At(-0.5))], Call::OnSelf("powerup_invincible_player_effects", 2)),
            ("powerup invincible, fading", vec![], Call::OnSelf("powerup_invincible_player_effects", 2)),
            ("powerup invincible, faded", vec![(2, "invincible_finished", V::At(-2.0))], Call::OnSelf("powerup_invincible_player_effects", 2)),
            ("powerup invincible, given", vec![(2, "items", V::F(1.0)), (2, "invincible_finished", V::At(5.0))], Call::OnSelf("powerup_invincible_player_effects", 2)),
            ("powerup invincible, none", vec![(2, "items", V::F(0.0)), (2, "invincible_finished", V::F(0.0))], Call::OnSelf("powerup_invincible_player_effects", 2)),
            ("powerup invincible, a person's countdown", vec![(4, "items", V::F(16384.0 + 1.0)), (4, "invincible_finished", V::At(3.005)), (4, "effects", V::F(0.0))], Call::OnSelf("powerup_invincible_player_effects", 4)),
            ("powerup invincible, a person's countdown at 5", vec![(4, "invincible_finished", V::At(5.005))], Call::OnSelf("powerup_invincible_player_effects", 4)),
            ("powerup invincible, a person's early countdown", vec![(4, "invincible_finished", V::At(7.005))], Call::OnSelf("powerup_invincible_player_effects", 4)),
            ("powerup invincible, a person's within a second", vec![(4, "invincible_finished", V::At(3.5))], Call::OnSelf("powerup_invincible_player_effects", 4)),
            ("powerup invincible, a person's worn off", vec![(4, "invincible_finished", V::At(-0.5))], Call::OnSelf("powerup_invincible_player_effects", 4)),
            ("powerup invincible, a person's given", vec![(4, "items", V::F(1.0)), (4, "invincible_finished", V::At(5.0))], Call::OnSelf("powerup_invincible_player_effects", 4)),
            ("powerup invincible, a person's over", vec![(4, "items", V::F(0.0)), (4, "invincible_finished", V::F(0.0))], Call::OnSelf("powerup_invincible_player_effects", 4)),
            ("powerup strength, held", vec![(0, "powerup_strength_player_effects_next", V::Fn("stdproc_nothing")), (2, "items", V::F(4194304.0)), (2, "strength_finished", V::At(10.0)), (2, "effects", V::F(0.0))], Call::OnSelf("powerup_strength_player_effects", 2)),
            ("powerup strength, worn off", vec![(2, "strength_finished", V::At(-0.5))], Call::OnSelf("powerup_strength_player_effects", 2)),
            ("powerup strength, fading", vec![], Call::OnSelf("powerup_strength_player_effects", 2)),
            ("powerup strength, faded", vec![(2, "strength_finished", V::At(-2.0))], Call::OnSelf("powerup_strength_player_effects", 2)),
            ("powerup strength, given", vec![(2, "items", V::F(1.0)), (2, "strength_finished", V::At(5.0))], Call::OnSelf("powerup_strength_player_effects", 2)),
            ("powerup strength, none", vec![(2, "items", V::F(0.0)), (2, "strength_finished", V::F(0.0))], Call::OnSelf("powerup_strength_player_effects", 2)),
            ("powerup strength, a person's countdown", vec![(4, "items", V::F(4194304.0 + 1.0)), (4, "strength_finished", V::At(3.005)), (4, "effects", V::F(0.0))], Call::OnSelf("powerup_strength_player_effects", 4)),
            ("powerup strength, a person's early countdown", vec![(4, "strength_finished", V::At(7.005))], Call::OnSelf("powerup_strength_player_effects", 4)),
            ("powerup strength, a person's within a second", vec![(4, "strength_finished", V::At(3.5))], Call::OnSelf("powerup_strength_player_effects", 4)),
            ("powerup strength, worn off, a fraction", vec![(2, "items", V::F(4194304.5)), (2, "strength_finished", V::At(-0.5))], Call::OnSelf("powerup_strength_player_effects", 2)),
            ("powerup strength, given at once", vec![(2, "items", V::F(0.0)), (2, "strength_finished", V::At(0.5))], Call::OnSelf("powerup_strength_player_effects", 2)),
            ("powerup strength, a person's worn off", vec![(4, "strength_finished", V::At(-0.5))], Call::OnSelf("powerup_strength_player_effects", 4)),
            ("powerup strength, a person's given", vec![(4, "items", V::F(1.0)), (4, "strength_finished", V::At(5.0))], Call::OnSelf("powerup_strength_player_effects", 4)),
            ("powerup strength, a person's over", vec![(4, "items", V::F(0.0)), (4, "strength_finished", V::F(0.0))], Call::OnSelf("powerup_strength_player_effects", 4)),
            ("powerup akimbo, held", vec![(0, "powerup_akimbo_player_effects_next", V::Fn("stdproc_nothing")), (2, "items", V::F(64.0)), (2, "akimbo_finished", V::At(10.0)), (2, "effects", V::F(0.0))], Call::OnSelf("powerup_akimbo_player_effects", 2)),
            ("powerup akimbo, worn off", vec![(2, "akimbo_finished", V::At(-0.5))], Call::OnSelf("powerup_akimbo_player_effects", 2)),
            ("powerup akimbo, fading", vec![], Call::OnSelf("powerup_akimbo_player_effects", 2)),
            ("powerup akimbo, faded", vec![(2, "akimbo_finished", V::At(-2.0))], Call::OnSelf("powerup_akimbo_player_effects", 2)),
            ("powerup akimbo, given", vec![(2, "items", V::F(1.0)), (2, "akimbo_finished", V::At(5.0))], Call::OnSelf("powerup_akimbo_player_effects", 2)),
            ("powerup akimbo, none", vec![(2, "items", V::F(0.0)), (2, "akimbo_finished", V::F(0.0))], Call::OnSelf("powerup_akimbo_player_effects", 2)),
            ("powerup akimbo, a person's countdown", vec![(4, "items", V::F(64.0 + 1.0)), (4, "akimbo_finished", V::At(3.005)), (4, "effects", V::F(0.0))], Call::OnSelf("powerup_akimbo_player_effects", 4)),
            ("powerup akimbo, a person's early countdown", vec![(4, "akimbo_finished", V::At(7.005))], Call::OnSelf("powerup_akimbo_player_effects", 4)),
            ("powerup akimbo, a person's within a second", vec![(4, "akimbo_finished", V::At(3.5))], Call::OnSelf("powerup_akimbo_player_effects", 4)),
            ("powerup akimbo, a person's worn off", vec![(4, "akimbo_finished", V::At(-0.5))], Call::OnSelf("powerup_akimbo_player_effects", 4)),
            ("powerup akimbo, a person's given", vec![(4, "items", V::F(1.0)), (4, "akimbo_finished", V::At(5.0))], Call::OnSelf("powerup_akimbo_player_effects", 4)),
            ("powerup akimbo, a person's over", vec![(4, "items", V::F(0.0)), (4, "akimbo_finished", V::F(0.0))], Call::OnSelf("powerup_akimbo_player_effects", 4)),
            ("powerup speed, held", vec![(0, "powerup_speed_player_effects_next", V::Fn("stdproc_nothing")), (2, "items", V::F(1048576.0)), (2, "speed_finished", V::At(10.0)), (2, "effects", V::F(0.0))], Call::OnSelf("powerup_speed_player_effects", 2)),
            ("powerup speed, worn off", vec![(2, "speed_finished", V::At(-0.5))], Call::OnSelf("powerup_speed_player_effects", 2)),
            ("powerup speed, fading", vec![], Call::OnSelf("powerup_speed_player_effects", 2)),
            ("powerup speed, faded", vec![(2, "speed_finished", V::At(-2.0))], Call::OnSelf("powerup_speed_player_effects", 2)),
            ("powerup speed, given", vec![(2, "items", V::F(1.0)), (2, "speed_finished", V::At(5.0))], Call::OnSelf("powerup_speed_player_effects", 2)),
            ("powerup speed, none", vec![(2, "items", V::F(0.0)), (2, "speed_finished", V::F(0.0))], Call::OnSelf("powerup_speed_player_effects", 2)),
            ("powerup speed, a person's countdown", vec![(4, "items", V::F(1048576.0 + 1.0)), (4, "speed_finished", V::At(3.005)), (4, "effects", V::F(0.0))], Call::OnSelf("powerup_speed_player_effects", 4)),
            ("powerup speed, a person's early countdown", vec![(4, "speed_finished", V::At(7.005))], Call::OnSelf("powerup_speed_player_effects", 4)),
            ("powerup speed, a person's within a second", vec![(4, "speed_finished", V::At(3.5))], Call::OnSelf("powerup_speed_player_effects", 4)),
            ("powerup speed, a person's worn off", vec![(4, "speed_finished", V::At(-0.5))], Call::OnSelf("powerup_speed_player_effects", 4)),
            ("powerup speed, a person's given", vec![(4, "items", V::F(1.0)), (4, "speed_finished", V::At(5.0))], Call::OnSelf("powerup_speed_player_effects", 4)),
            ("powerup speed, a person's over", vec![(4, "items", V::F(0.0)), (4, "speed_finished", V::F(0.0))], Call::OnSelf("powerup_speed_player_effects", 4)),
            ("powerup invisibility, held", vec![(0, "powerup_invisibility_player_effects_next", V::Fn("stdproc_nothing")), (2, "items", V::F(524288.0)), (2, "invisibility_finished", V::At(10.0)), (2, "effects", V::F(0.0))], Call::OnSelf("powerup_invisibility_player_effects", 2)),
            ("powerup invisibility, worn off, a fraction", vec![(2, "items", V::F(524288.5)), (2, "invisibility_finished", V::At(-0.5))], Call::OnSelf("powerup_invisibility_player_effects", 2)),
            ("powerup invisibility, worn off", vec![(2, "invisibility_finished", V::At(-0.5))], Call::OnSelf("powerup_invisibility_player_effects", 2)),
            ("powerup invisibility, fading", vec![], Call::OnSelf("powerup_invisibility_player_effects", 2)),
            ("powerup invisibility, faded", vec![(2, "invisibility_finished", V::At(-2.0))], Call::OnSelf("powerup_invisibility_player_effects", 2)),
            ("powerup invisibility, given", vec![(2, "items", V::F(1.0)), (2, "invisibility_finished", V::At(5.0))], Call::OnSelf("powerup_invisibility_player_effects", 2)),
            ("powerup invisibility, none", vec![(2, "items", V::F(0.0)), (2, "invisibility_finished", V::F(0.0))], Call::OnSelf("powerup_invisibility_player_effects", 2)),
            ("powerup invisibility, a person's countdown", vec![(4, "items", V::F(524288.0 + 1.0)), (4, "invisibility_finished", V::At(3.005)), (4, "effects", V::F(0.0))], Call::OnSelf("powerup_invisibility_player_effects", 4)),
            ("powerup invisibility, a person's early countdown", vec![(4, "invisibility_finished", V::At(7.005))], Call::OnSelf("powerup_invisibility_player_effects", 4)),
            ("powerup invisibility, a person's within a second", vec![(4, "invisibility_finished", V::At(3.5))], Call::OnSelf("powerup_invisibility_player_effects", 4)),
            ("powerup invisibility, a person's worn off", vec![(4, "invisibility_finished", V::At(-0.5))], Call::OnSelf("powerup_invisibility_player_effects", 4)),
            ("powerup invisibility, a person's given", vec![(4, "items", V::F(1.0)), (4, "invisibility_finished", V::At(5.0))], Call::OnSelf("powerup_invisibility_player_effects", 4)),
            ("powerup invisibility, a person's over", vec![(4, "items", V::F(0.0)), (4, "invisibility_finished", V::F(0.0))], Call::OnSelf("powerup_invisibility_player_effects", 4)),
            ("powerup shield, damage", vec![(0, "powerup_invincible_damage_mods_set_next", V::Fn("stdproc_nothing")), (0, "plugin_chain_damage_mod", V::F(1.0)), (0, "g_balance_powerup_invincible_takedamage", V::F(0.33)), (0, "g_balance_powerup_invincible_takehurtdamage", V::F(0.25)), (2, "items", V::F(16384.0))], Call::Args("powerup_invincible_damage_mods_set", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [10001.0, 0.0, 0.0]])),
            ("powerup shield, a hurt trigger", vec![(0, "plugin_chain_damage_mod", V::F(1.0))], Call::Args("powerup_invincible_damage_mods_set", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [10003.0, 0.0, 0.0]])),
            ("powerup shield, slime", vec![(0, "plugin_chain_damage_mod", V::F(1.0))], Call::Args("powerup_invincible_damage_mods_set", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [10005.0, 0.0, 0.0]])),
            ("powerup shield, lava", vec![(0, "plugin_chain_damage_mod", V::F(1.0))], Call::Args("powerup_invincible_damage_mods_set", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [10004.0, 0.0, 0.0]])),
            ("powerup shield, none", vec![(0, "plugin_chain_damage_mod", V::F(0.5)), (2, "items", V::F(1.0))], Call::Args("powerup_invincible_damage_mods_set", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [10004.0, 0.0, 0.0]])),
            ("powerup strength, damage", vec![(0, "powerup_strength_damage_mods_set_next", V::Fn("stdproc_nothing")), (0, "plugin_chain_damage_mod", V::F(1.0)), (0, "plugin_chain_damage_mod_force", V::F(1.0)), (0, "g_balance_powerup_strength_damage", V::F(3.0)), (0, "g_balance_powerup_strength_force", V::F(2.0)), (0, "g_balance_powerup_strength_selfdamage", V::F(1.5)), (0, "g_balance_powerup_strength_selfforce", V::F(1.25)), (3, "items", V::F(4194304.0))], Call::Args("powerup_strength_damage_mods_set", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [10001.0, 0.0, 0.0]])),
            ("powerup strength, on itself", vec![(0, "plugin_chain_damage_mod", V::F(1.0)), (0, "plugin_chain_damage_mod_force", V::F(1.0))], Call::Args("powerup_strength_damage_mods_set", 2, &[[E3, 0.0, 0.0], [E3, 0.0, 0.0], [10001.0, 0.0, 0.0]])),
            ("powerup strength, none", vec![(0, "plugin_chain_damage_mod", V::F(0.5)), (0, "plugin_chain_damage_mod_force", V::F(0.75)), (3, "items", V::F(1.0))], Call::Args("powerup_strength_damage_mods_set", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [10001.0, 0.0, 0.0]])),
            ("powerup strength, a shot", vec![(0, "powerup_strength_weapon_setup_shotdir_hanlde_next", V::Fn("stdproc_true")), (2, "items", V::F(4194304.0))], Call::StrArgs("powerup_strength_weapon_setup_shotdir_hanlde", 2, &[[E2, 0.0, 0.0], [1.0, 2.0, 3.0]], "weapons/rocket_fire.wav")),
            ("powerup strength, a silent shot", vec![], Call::StrArgs("powerup_strength_weapon_setup_shotdir_hanlde", 2, &[[E2, 0.0, 0.0], [1.0, 2.0, 3.0]], "")),
            ("powerup strength, a shot without", vec![(0, "powerup_strength_weapon_setup_shotdir_hanlde_next", V::Fn("stdproc_false")), (2, "items", V::F(0.0))], Call::StrArgs("powerup_strength_weapon_setup_shotdir_hanlde", 2, &[[E2, 0.0, 0.0], [1.0, 2.0, 3.0]], "weapons/rocket_fire.wav")),
            ("powerup speed, rate", vec![(0, "powerup_speed_weapon_rate_factor_next", V::Fn("stdproc_true")), (2, "speed_finished", V::At(3.0))], Call::OnSelf("powerup_speed_weapon_rate_factor", 2)),
            ("powerup speed, top speed", vec![(0, "powerup_speed_physics_max_speed_mod_next", V::Fn("stdproc_true"))], Call::OnSelf("powerup_speed_max_speed_mod", 2)),
            ("powerup speed, rate over", vec![(2, "speed_finished", V::At(-1.0))], Call::OnSelf("powerup_speed_weapon_rate_factor", 2)),
            ("powerup speed, top speed over", vec![], Call::OnSelf("powerup_speed_max_speed_mod", 2)),
            ("powerup invisibility, seen", vec![(0, "powerup_invisibility_player_alpha_mod_next", V::Fn("max")), (0, "g_powerup_invisibility_full_distance", V::F(0.0)), (2, "invisibility_finished", V::At(3.0))], Call::Args("powerup_invisibility_player_alpha_mod", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [0.8, 0.0, 0.0]])),
            ("powerup invisibility, far", vec![(0, "g_powerup_invisibility_full_distance", V::F(1.0))], Call::Args("powerup_invisibility_player_alpha_mod", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [0.8, 0.0, 0.0]])),
            ("powerup invisibility, near", vec![(0, "g_powerup_invisibility_full_distance", V::F(1.0e9))], Call::Args("powerup_invisibility_player_alpha_mod", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [0.8, 0.0, 0.0]])),
            ("powerup invisibility, over", vec![(2, "invisibility_finished", V::At(-1.0))], Call::Args("powerup_invisibility_player_alpha_mod", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [0.8, 0.0, 0.0]])),
            (
                "powerup drops at death",
                vec![(0, "powerup_player_clear_next", V::Fn("stdproc_nothing")), (0, "g_powerup_strength_droppable", V::F(1.0)), (0, "g_powerup_shield_droppable", V::F(1.0)), (0, "g_powerup_invisibility_droppable", V::F(1.0)), (0, "g_powerup_speed_droppable", V::F(1.0)), (0, "g_powerup_akimbo_droppable", V::F(1.0)), (3, "strength_finished", V::At(10.0)), (3, "invincible_finished", V::At(-1.0)), (3, "invisibility_finished", V::At(4.0)), (3, "speed_finished", V::At(2.0)), (3, "akimbo_finished", V::At(6.0))],
                Call::Args("powerup_player_clear", 3, &[[1.0, 0.0, 0.0]]),
            ),
            ("powerup drops, not droppable", vec![(0, "g_powerup_strength_droppable", V::F(0.0)), (0, "g_powerup_speed_droppable", V::F(0.0)), (3, "strength_finished", V::At(10.0)), (3, "speed_finished", V::At(2.0)), (3, "akimbo_finished", V::At(6.0))], Call::Args("powerup_player_clear", 3, &[[1.0, 0.0, 0.0]])),
            ("powerup clear, alive", vec![(3, "strength_finished", V::At(10.0)), (3, "invisibility_finished", V::At(4.0))], Call::Args("powerup_player_clear", 3, &[[0.0, 0.0, 0.0]])),
            // A player's sizes and eyes (`physics_set_sizes`,
            // `physics_set_view_offsets`), new or the same, `self`
            // crouched or not, with or without its physics entity; its
            // move forgotten; teleports marked, for the moving player
            // or another, with friction hacks or not, without a time.
            ("sizes, new", vec![(2, "crouch", V::F(0.0))], Call::Args("physics_set_sizes", 3, &[[E3, 0.0, 0.0], [-16.0, -16.0, -24.0], [16.0, 16.0, 45.0], [-16.0, -16.0, -24.0], [16.0, 16.0, 25.0]])),
            ("sizes, the same", vec![(3, "crouch", V::F(1.0))], Call::Args("physics_set_sizes", 3, &[[E3, 0.0, 0.0], [-16.0, -16.0, -24.0], [16.0, 16.0, 45.0], [-16.0, -16.0, -24.0], [16.0, 16.0, 25.0]])),
            ("sizes, crouched maxs", vec![], Call::Args("physics_set_sizes", 3, &[[E3, 0.0, 0.0], [-16.0, -16.0, -24.0], [16.0, 16.0, 45.0], [-16.0, -16.0, -24.0], [16.0, 16.0, 20.0]])),
            ("sizes, crouched mins", vec![], Call::Args("physics_set_sizes", 3, &[[E3, 0.0, 0.0], [-16.0, -16.0, -24.0], [16.0, 16.0, 45.0], [-15.0, -16.0, -24.0], [16.0, 16.0, 20.0]])),
            ("sizes, standing maxs", vec![], Call::Args("physics_set_sizes", 3, &[[E3, 0.0, 0.0], [-16.0, -16.0, -24.0], [16.0, 16.0, 44.0], [-15.0, -16.0, -24.0], [16.0, 16.0, 20.0]])),
            ("sizes, of another, self crouched", vec![(2, "crouch", V::F(1.0)), (3, "crouch", V::F(0.0))], Call::Args("physics_set_sizes", 2, &[[E3, 0.0, 0.0], [-16.0, -16.0, -24.0], [16.0, 16.0, 45.0], [-16.0, -16.0, -24.0], [16.0, 16.0, 25.0]])),
            ("sizes, no physics entity", vec![(3, "player_physic", V::Raw(0))], Call::Args("physics_set_sizes", 3, &[[E3, 0.0, 0.0], [-16.0, -16.0, -24.0], [16.0, 16.0, 46.0], [-16.0, -16.0, -24.0], [16.0, 16.0, 25.0]])),
            ("eyes, new", vec![(2, "crouch", V::F(0.0))], Call::Args("physics_set_view_offsets", 3, &[[E3, 0.0, 0.0], [0.0, 0.0, 35.0], [0.0, 0.0, 15.0]])),
            ("eyes, the same", vec![], Call::Args("physics_set_view_offsets", 3, &[[E3, 0.0, 0.0], [0.0, 0.0, 35.0], [0.0, 0.0, 15.0]])),
            ("eyes, crouched", vec![(2, "crouch", V::F(1.0))], Call::Args("physics_set_view_offsets", 2, &[[E3, 0.0, 0.0], [0.0, 0.0, 35.0], [0.0, 0.0, 14.0]])),
            ("eyes, standing", vec![(2, "crouch", V::F(0.0))], Call::Args("physics_set_view_offsets", 2, &[[E3, 0.0, 0.0], [0.0, 0.0, 36.0], [0.0, 0.0, 14.0]])),
            ("sizes, a person's", vec![(4, "crouch", V::F(0.0))], Call::Args("physics_set_sizes", 4, &[[E4, 0.0, 0.0], [-16.0, -16.0, -24.0], [16.0, 16.0, 47.0], [-16.0, -16.0, -24.0], [16.0, 16.0, 25.0]])),
            ("eyes, a person's", vec![], Call::Args("physics_set_view_offsets", 4, &[[E4, 0.0, 0.0], [0.0, 0.0, 37.0], [0.0, 0.0, 15.0]])),
            ("teleport marked, a person", vec![(0, "physics_current_player", V::Raw(0))], Call::Args("physics_mark_as_teleported", 4, &[[E4, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("move forgotten", vec![(3, "waterlevel", V::F(2.0)), (3, "teleport_time", V::F(5.0)), (3, "physics_nofriction_time", V::F(1.0)), (3, "cpmdoublejump", V::F(1.0)), (3, "last_dodging_time", V::F(3.0))], Call::Args("physics_clear", 2, &[[E3, 0.0, 0.0]])),
            ("teleport marked, another", vec![(0, "physics_current_player", V::Raw(2)), (0, "g_nofriction_cpm_hacks", V::F(0.0))], Call::Args("physics_mark_as_teleported", 2, &[[E3, 0.0, 0.0], [0.5, 0.0, 0.0]])),
            ("teleport marked, another, friction hacks", vec![(0, "g_nofriction_cpm_hacks", V::F(1.0))], Call::Args("physics_mark_as_teleported", 2, &[[E3, 0.0, 0.0], [0.25, 0.0, 0.0]])),
            ("teleport marked, the moving one", vec![(0, "physics_current_player", V::Raw(3)), (0, "g_nofriction_cpm_hacks", V::F(0.0))], Call::Args("physics_mark_as_teleported", 2, &[[E3, 0.0, 0.0], [0.5, 0.0, 0.0]])),
            ("teleport marked, the moving one, friction hacks", vec![(0, "g_nofriction_cpm_hacks", V::F(1.0))], Call::Args("physics_mark_as_teleported", 2, &[[E3, 0.0, 0.0], [0.75, 0.0, 0.0]])),
            ("teleport marked, no time", vec![(0, "physics_current_player", V::Raw(0)), (3, "teleport_time", V::F(0.0))], Call::Args("physics_mark_as_teleported", 2, &[[E3, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("teleport marked, no physics entity", vec![(3, "player_physic", V::Raw(0)), (0, "g_nofriction_cpm_hacks", V::F(0.0))], Call::Args("physics_mark_as_teleported", 2, &[[E3, 0.0, 0.0], [0.5, 0.0, 0.0]])),
            // Small helpers: firing allowed or not (dead, before the
            // start, the map restarting); regeneration and rot above,
            // near and below their stable value; what only a player and
            // its spectators see; the spectator info sent again; a
            // team's number and colour code, and none.
            ("can fire, dead", vec![(3, "deadflag", V::F(1.0))], Call::Args("player_can_fire", 3, &[[E3, 0.0, 0.0], [2.0, 0.0, 0.0]])),
            ("can fire, before the start", vec![(3, "deadflag", V::F(0.0)), (0, "map_starttime", V::At(5.0)), (0, "map_restart_active", V::F(0.0))], Call::Args("player_can_fire", 3, &[[E3, 0.0, 0.0], [2.0, 0.0, 0.0]])),
            ("can fire, the map restarting", vec![(0, "map_restart_active", V::F(1.0))], Call::Args("player_can_fire", 3, &[[E3, 0.0, 0.0], [2.0, 0.0, 0.0]])),
            ("can fire, started", vec![(0, "map_starttime", V::F(0.0)), (0, "map_restart_active", V::F(0.0))], Call::Args("player_can_fire", 3, &[[E3, 0.0, 0.0], [3.0, 0.0, 0.0]])),
            ("regen, above", vec![], Call::Args("player_calc_regen", 2, &[[120.0, 0.0, 0.0], [100.0, 0.0, 0.0], [0.1, 0.0, 0.0], [0.05, 0.0, 0.0]])),
            ("regen, close", vec![], Call::Args("player_calc_regen", 2, &[[99.8, 0.0, 0.0], [100.0, 0.0, 0.0], [0.1, 0.0, 0.0], [0.05, 0.0, 0.0]])),
            ("regen, below", vec![], Call::Args("player_calc_regen", 2, &[[37.3, 0.0, 0.0], [100.0, 0.0, 0.0], [0.1, 0.0, 0.0], [0.05, 0.0, 0.0]])),
            ("regen, past it", vec![], Call::Args("player_calc_regen", 2, &[[37.3, 0.0, 0.0], [100.0, 0.0, 0.0], [30.0, 0.0, 0.0], [0.5, 0.0, 0.0]])),
            // Edges: just above the stable value, and between a half
            // and a quarter from it.
            ("regen, just above", vec![], Call::Args("player_calc_regen", 2, &[[100.5, 0.0, 0.0], [100.0, 0.0, 0.0], [0.1, 0.0, 0.0], [0.05, 0.0, 0.0]])),
            ("regen, a third off", vec![], Call::Args("player_calc_regen", 2, &[[99.6, 0.0, 0.0], [100.0, 0.0, 0.0], [0.1, 0.0, 0.0], [0.05, 0.0, 0.0]])),
            ("rot, just below", vec![], Call::Args("player_calc_rot", 2, &[[99.5, 0.0, 0.0], [100.0, 0.0, 0.0], [0.1, 0.0, 0.0], [0.05, 0.0, 0.0]])),
            ("rot, a third off", vec![], Call::Args("player_calc_rot", 2, &[[100.4, 0.0, 0.0], [100.0, 0.0, 0.0], [0.1, 0.0, 0.0], [0.05, 0.0, 0.0]])),
            ("rot, below", vec![], Call::Args("player_calc_rot", 2, &[[80.0, 0.0, 0.0], [100.0, 0.0, 0.0], [0.1, 0.0, 0.0], [0.05, 0.0, 0.0]])),
            ("rot, close", vec![], Call::Args("player_calc_rot", 2, &[[100.2, 0.0, 0.0], [100.0, 0.0, 0.0], [0.1, 0.0, 0.0], [0.05, 0.0, 0.0]])),
            ("rot, above", vec![], Call::Args("player_calc_rot", 2, &[[173.9, 0.0, 0.0], [100.0, 0.0, 0.0], [0.1, 0.0, 0.0], [0.05, 0.0, 0.0]])),
            ("rot, past it", vec![], Call::Args("player_calc_rot", 2, &[[173.9, 0.0, 0.0], [100.0, 0.0, 0.0], [30.0, 0.0, 0.0], [0.5, 0.0, 0.0]])),
            ("real customize, itself", vec![], Call::TouchBy("player_real_customize", 2, 2)),
            ("real customize, a watcher", vec![(4, "clientcamera", V::Raw(2))], Call::TouchBy("player_real_customize", 2, 4)),
            ("real customize, another", vec![(4, "clientcamera", V::Raw(4))], Call::TouchBy("player_real_customize", 2, 4)),
            ("spec info sent", vec![(ENTCS | 2, "weaponentity", V::Ent(ENTCS | 3)), (ENTCS | 3, "SendFlags", V::F(6.0))], Call::Args("player_info_spec_update", 2, &[[E2, 0.0, 0.0]])),
            ("spec info none", vec![(ENTCS | 2, "weaponentity", V::Raw(0))], Call::Args("player_info_spec_update", 2, &[[E2, 0.0, 0.0]])),
            ("team index, red", vec![], Call::Args("team_index", 2, &[[5.0, 0.0, 0.0]])),
            ("team index, blue", vec![], Call::Args("team_index", 2, &[[14.0, 0.0, 0.0]])),
            ("team index, yellow", vec![], Call::Args("team_index", 2, &[[13.0, 0.0, 0.0]])),
            ("team index, pink", vec![], Call::Args("team_index", 2, &[[10.0, 0.0, 0.0]])),
            ("team index, none", vec![], Call::Args("team_index", 2, &[[-1.0, 0.0, 0.0]])),
            ("team colour, red", vec![], Call::Args("team_color_code", 2, &[[5.0, 0.0, 0.0]])),
            ("team colour, blue", vec![], Call::Args("team_color_code", 2, &[[14.0, 0.0, 0.0]])),
            ("team colour, yellow", vec![], Call::Args("team_color_code", 2, &[[13.0, 0.0, 0.0]])),
            ("team colour, pink", vec![], Call::Args("team_color_code", 2, &[[10.0, 0.0, 0.0]])),
            ("team colour, none", vec![], Call::Args("team_color_code", 2, &[[0.0, 0.0, 0.0]])),
            // A player put at a spot (crouching, the spot's roll
            // dropped); its move set up with and without player clips,
            // independent, in teams passing through each other or not;
            // its colours in and out of teams; its team changed told,
            // untold, the same, to none; obituaries told or not.
            ("put to a spot", vec![(3, "crouch", V::F(1.0)), (ENTCS | 3, "angles_x", V::F(10.0)), (ENTCS | 3, "angles_y", V::F(200.0)), (ENTCS | 3, "angles_z", V::F(30.0))], Call::Args("client_put_to_spot", 3, &[[E3, 0.0, 0.0]])),
            ("move set up", vec![(0, "g_playerclip_collisions", V::F(0.0)), (0, "player_independent", V::F(0.0)), (0, "team_teams", V::F(0.0)), (3, "clipgroup", V::F(7.0))], Call::Args("player_physics_setup", 3, &[[E3, 0.0, 0.0]])),
            ("move set up, player clips", vec![(0, "g_playerclip_collisions", V::F(1.0))], Call::Args("player_physics_setup", 3, &[[E3, 0.0, 0.0]])),
            ("move set up, independent", vec![(0, "g_playerclip_collisions", V::F(0.0)), (0, "player_independent", V::F(1.0))], Call::Args("player_physics_setup", 3, &[[E3, 0.0, 0.0]])),
            ("move set up, teams passing", vec![(0, "player_independent", V::F(0.0)), (0, "team_teams", V::F(2.0)), (0, "g_sideview", V::F(0.0)), (0, "g_player_team_collisions", V::F(0.0)), (3, "team", V::F(14.0))], Call::Args("player_physics_setup", 3, &[[E3, 0.0, 0.0]])),
            ("move set up, teams colliding", vec![(0, "g_player_team_collisions", V::F(1.0))], Call::Args("player_physics_setup", 3, &[[E3, 0.0, 0.0]])),
            ("move set up, side view", vec![(0, "g_sideview", V::F(1.0))], Call::Args("player_physics_setup", 3, &[[E3, 0.0, 0.0]])),
            ("colours in teams", vec![(0, "team_teams", V::F(2.0))], Call::Args("player_set_colors", 3, &[[E3, 0.0, 0.0], [58.0, 0.0, 0.0]])),
            ("colours alone", vec![(0, "team_teams", V::F(0.0))], Call::Args("player_set_colors", 3, &[[E3, 0.0, 0.0], [58.0, 0.0, 0.0]])),
            ("colours, one team", vec![(0, "team_teams", V::F(1.0))], Call::Args("player_set_colors", 3, &[[E3, 0.0, 0.0], [58.0, 0.0, 0.0]])),
            ("team set, told", vec![(0, "team_teams", V::F(2.0))], Call::Args("player_set_team", 3, &[[E3, 0.0, 0.0], [2.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("team set, untold", vec![], Call::Args("player_set_team", 3, &[[E3, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [1.0, 0.0, 0.0]])),
            ("team set, the same", vec![], Call::Args("player_set_team", 3, &[[E3, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("team set, none", vec![], Call::Args("player_set_team", 3, &[[E3, 0.0, 0.0], [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("obituary told", vec![(0, "g_player_obituary", V::F(1.0)), (0, "sv_notification_type", V::F(0.0))], Call::StrArgs("player_obituary_print_all", 3, &[], "{1}^7 has changed from {2} to {3}")),
            ("obituary untold", vec![(0, "g_player_obituary", V::F(0.0))], Call::StrArgs("player_obituary_print_all", 3, &[], "{1}^7 has changed from {2} to {3}")),
            ("obituary as notifications", vec![(0, "g_player_obituary", V::F(1.0)), (0, "sv_notification_type", V::F(1.0))], Call::StrArgs("player_obituary_print_all", 3, &[], "{1}^7 has changed from {2} to {3}")),
            ("obituary in the middle", vec![(0, "sv_notification_type", V::F(0.0))], Call::StrArgs("player_obituary_print_center", 3, &[[E4, 0.0, 0.0]], "{1}^7 has changed from {2} to {3}")),
            ("obituary in the middle, as notifications", vec![(0, "sv_notification_type", V::F(1.0))], Call::StrArgs("player_obituary_print_center", 3, &[[E4, 0.0, 0.0]], "{1}^7 has changed from {2} to {3}")),
            // Player 4 made an observer: not in campaigns, not twice,
            // warned with spectator_block, teams audited; then back.
            ("player name", vec![], Call::Args("player_name", 2, &[[E2, 0.0, 0.0]])),
            ("player name, in teams", vec![(0, "team_teams", V::F(2.0)), (2, "team", V::F(5.0))], Call::Args("player_name", 2, &[[E2, 0.0, 0.0]])),
            ("player name, at the intermission", vec![(0, "map_intermission_running", V::F(1.0))], Call::Args("player_name", 2, &[[E2, 0.0, 0.0]])),
            ("player name, back", vec![(0, "map_intermission_running", V::F(0.0)), (0, "team_teams", V::F(0.0)), (2, "team", V::Copy(4))], Call::Args("player_name", 2, &[[E2, 0.0, 0.0]])),
            ("to spec, campaign", vec![(0, "g_campaign", V::F(1.0))], Call::Args("player_to_spec", 3, &[[E4, 0.0, 0.0]])),
            ("to spec, warned", vec![(0, "g_campaign", V::F(0.0)), (0, "spectator_block", V::F(1.0)), (0, "g_maxplayers_spectator_blocktime", V::F(15.0)), (0, "team_teams", V::F(2.0))], Call::Args("player_to_spec", 3, &[[E4, 0.0, 0.0]])),
            ("to spec, already", vec![(0, "spectator_block", V::F(0.0)), (0, "team_teams", V::F(0.0))], Call::Args("player_to_spec", 3, &[[E4, 0.0, 0.0]])),
            ("to spec, back", vec![(4, "classname", V::Str("player"))], Call::OnSelf("PutClientInServer", 4)),
            ("to spec, quiet", vec![], Call::Args("player_to_spec", 3, &[[E4, 0.0, 0.0]])),
            ("to spec, back again", vec![(4, "classname", V::Str("player"))], Call::OnSelf("PutClientInServer", 4)),
            ("to spec, a spectator of team 0", vec![(4, "classname", V::Str("spectator")), (4, "team", V::F(0.0))], Call::Args("player_to_spec", 3, &[[E4, 0.0, 0.0]])),
            // Player 4, already sent to spectate above.
            ("observer spawned, frags kept", vec![(4, "team", V::F(1.0)), (4, "killcount", V::F(0.0))], Call::Args("spectator_observer_spawn", 4, &[[0.0; 3]])),
            ("observer spawned, frags reset", vec![(4, "killcount", V::F(0.0))], Call::Args("spectator_observer_spawn", 4, &[[1.0, 0.0, 0.0]])),
            ("observer spawned, already one", vec![], Call::Args("spectator_observer_spawn", 4, &[[1.0, 0.0, 0.0]])),
            ("weapon model spawned", vec![], Call::OnSelf("weapon_model_spawn", 4)),
            // Player 4 still an observer: watching stopped, checked and
            // its camera set.
            ("spectator stops watching", vec![(4, "clientcamera", V::Ent(2)), (4, "enemy", V::Ent(2))], Call::OnSelf("spectator_player_stop", 4)),
            ("spectator stops, already", vec![], Call::OnSelf("spectator_player_stop", 4)),
            ("spectator watching, none", vec![], Call::OnSelf("spectator_update", 4)),
            ("spectator watching, a player", vec![(4, "enemy", V::Ent(2))], Call::OnSelf("spectator_update", 4)),
            ("spectator watching, itself", vec![(4, "enemy", V::Ent(4))], Call::OnSelf("spectator_update", 4)),
            ("spectator watching, a gun", vec![(4, "enemy", V::Ent(WEAPON | 2))], Call::OnSelf("spectator_update", 4)),
            ("spectator camera set", vec![(4, "enemy", V::Raw(0))], Call::OnSelf("spectator_camera_setup", 4)),
            ("to spec, back from team 0", vec![(4, "classname", V::Str("player"))], Call::OnSelf("PutClientInServer", 4)),
            // Killed or moved now: to the spectators, the best team, a
            // team, killed; each time put back.
            ("kill now, to spec", vec![], Call::Args("client_kill_now", 4, &[[E4, 0.0, 0.0], [-2.0, 0.0, 0.0]])),
            ("kill now, back", vec![(4, "classname", V::Str("player"))], Call::OnSelf("PutClientInServer", 4)),
            ("kill now, the best team", vec![], Call::Args("client_kill_now_team_change", 4, &[[E4, 0.0, 0.0], [-1.0, 0.0, 0.0]])),
            ("kill now, a team", vec![(0, "team_teams", V::F(2.0))], Call::Args("client_kill_now_team_change", 4, &[[E4, 0.0, 0.0], [5.0, 0.0, 0.0]])),
            ("kill now, killed", vec![(0, "team_teams", V::F(0.0)), (4, "team", V::F(0.0))], Call::Args("client_kill_now", 4, &[[E4, 0.0, 0.0], [0.0, 0.0, 0.0]])),
            ("kill now, back again", vec![(4, "classname", V::Str("player"))], Call::OnSelf("PutClientInServer", 4)),
            ("info detached", vec![], Call::OnSelf("player_info_detach", 4)),
            ("info detached, none", vec![], Call::OnSelf("player_info_detach", 4)),
            ("info attached back", vec![], Call::OnSelf("player_info_attach", 4)),
            // Sounds: a full one and a quieter, nearer one at a point, on
            // an entity, to all at a point, to one player, a team and
            // all, a touch's twice in a frame, stopped, and samples
            // picked at random.
            ("sound to at, full", vec![], Call::StrAt("sound_to_at", 2, &[[0.0; 3], [E2, 0.0, 0.0], [1.0, 2.0, 3.0], [3.0; 3], [1.0; 3], [1.0; 3]], 4, "misc/null.wav")),
            ("sound to at, quieter", vec![], Call::StrAt("sound_to_at", 2, &[[2.0; 3], [E3, 0.0, 0.0], [-1.5, 2.25, 300.0], [1.0; 3], [0.5; 3], [0.3; 3]], 4, "misc/null.wav")),
            ("sound to an entity", vec![], Call::StrAt("sound_to", 2, &[[0.0; 3], [E2, 0.0, 0.0], [2.0; 3], [0.7; 3], [0.0; 3]], 3, "misc/null.wav")),
            ("sound at a point", vec![], Call::StrAt("sound_at", 2, &[[E2, 0.0, 0.0], [5.0, 6.0, 7.0], [1.0; 3], [1.0; 3], [1.0; 3]], 3, "misc/null.wav")),
            ("sound to one", vec![], Call::StrArgs("sound_play2", 2, &[[E2, 0.0, 0.0]], "misc/null.wav")),
            ("sound to a team", vec![(2, "team", V::F(5.0)), (3, "team", V::F(5.0))], Call::StrArgs("sound_play2team", 2, &[[5.0; 3]], "misc/null.wav")),
            ("sound to all", vec![], Call::StrArgs("sound_play2all", 2, &[], "misc/null.wav")),
            ("sound spam, just now", vec![(2, "announcetime", V::At(0.0))], Call::StrAt("sound_spam", 2, &[[E2, 0.0, 0.0], [4.0; 3], [1.0; 3], [1.0; 3]], 2, "misc/null.wav")),
            ("sound spam, too soon", vec![(2, "announcetime", V::F(1e9))], Call::StrAt("sound_spam", 2, &[[E2, 0.0, 0.0], [4.0; 3], [1.0; 3], [1.0; 3]], 2, "misc/null.wav")),
            ("sound spam, once", vec![(2, "announcetime", V::F(0.0))], Call::StrAt("sound_spam", 2, &[[E2, 0.0, 0.0], [4.0; 3], [1.0; 3], [1.0; 3]], 2, "misc/null.wav")),
            ("sound spam, twice", vec![], Call::StrAt("sound_spam", 2, &[[E2, 0.0, 0.0], [4.0; 3], [1.0; 3], [1.0; 3]], 2, "misc/null.wav")),
            ("sound stopped", vec![], Call::Args("sound_stop", 2, &[[E2, 0.0, 0.0], [3.0; 3]])),
            ("player sound", vec![], Call::StrAt("player_sound", 2, &[[E2, 0.0, 0.0], [4.0; 3], [1.0; 3], [1.0; 3]], 2, "misc/null.wav")),
            ("player sound, a spectator's", vec![(3, "clientcamera", V::Ent(2))], Call::StrAt("player_sound", 2, &[[E2, 0.0, 0.0], [4.0; 3], [0.5; 3], [0.5; 3]], 2, "misc/null.wav")),
            ("player sound stopped", vec![(3, "clientcamera", V::Ent(3))], Call::Args("player_sound_stop", 2, &[[E2, 0.0, 0.0], [4.0; 3]])),
            ("player sample field, drown", vec![], Call::StrArgs("player_sound_sample_field", 2, &[], "drown")),
            ("player sample field, pain100", vec![], Call::StrArgs("player_sound_sample_field", 2, &[], "pain100")),
            ("player sample field, a voice", vec![], Call::StrArgs("player_sound_sample_field", 2, &[], "attack")),
            ("player voice field, teamshoot", vec![], Call::StrArgs("player_voice_message_sample_field", 2, &[], "teamshoot")),
            ("player voice field, attack", vec![], Call::StrArgs("player_voice_message_sample_field", 2, &[], "attack")),
            ("player voice field, a sound", vec![], Call::StrArgs("player_voice_message_sample_field", 2, &[], "death")),
            ("player samples copied", vec![], Call::Args("player_sound_copy", 2, &[[E3, 0.0, 0.0], [E2, 0.0, 0.0]])),
            ("player samples cleared", vec![], Call::OnSelf("player_sound_clear", 3)),
            ("player samples loaded again", vec![], Call::OnSelf("player_sound_update", 3)),
            ("voice, unknown", vec![], Call::Strs("player_sound_voice_message", 2, &["death", ""])),
            ("voice, attack", vec![(0, "g_voice_flood_spv_team", V::F(4.0)), (2, "floodcontrol_voiceteam", V::F(0.0)), (2, "cvar_cl_voice_directional", V::F(1.0))], Call::Strs("player_sound_voice_message", 2, &["attack", "taunt"])),
            ("voice, flooded", vec![], Call::Strs("player_sound_voice_message", 2, &["attack", "taunt"])),
            ("voice, paused", vec![(0, "timeout_status", V::F(2.0))], Call::Strs("player_sound_voice_message", 2, &["meet", ""])),
            ("voice, needs help", vec![(0, "timeout_status", V::F(0.0)), (2, "floodcontrol_voiceteam", V::F(0.0)), (2, "cvar_cl_voice_directional", V::F(0.0))], Call::Strs("player_sound_voice_message", 2, &["needhelp", ""])),
            ("voice, to the team", vec![(0, "team_teams", V::F(2.0)), (2, "floodcontrol_voiceteam", V::F(0.0)), (2, "cvar_cl_voice_directional", V::F(1.0))], Call::Strs("player_sound_voice_message", 2, &["seenflag", ""])),
            ("voice, taunt", vec![(0, "team_teams", V::F(0.0)), (0, "sv_taunt", V::F(1.0)), (0, "g_voice_flood_spv", V::F(2.0)), (2, "floodcontrol_voice", V::F(0.0)), (2, "cvar_cl_voice_directional_taunt_attenuation", V::F(9.0))], Call::Strs("player_sound_voice_message", 2, &["taunt", ""])),
            ("voice, taunt undirected", vec![(2, "floodcontrol_voice", V::F(0.0)), (2, "cvar_cl_voice_directional", V::F(0.0))], Call::Strs("player_sound_voice_message", 2, &["taunt", "taunt"])),
            ("voice, taunt unheard", vec![(0, "sv_taunt", V::F(0.0)), (2, "floodcontrol_voice", V::F(0.0))], Call::Strs("player_sound_voice_message", 2, &["taunt", ""])),
            ("voice, team shoot", vec![(2, "pusher", V::Ent(3)), (3, "team", V::Copy(2)), (2, "floodcontrol_voiceteam", V::F(0.0)), (2, "cvar_cl_voice_directional", V::F(1.0))], Call::Strs("player_sound_voice_message", 2, &["teamshoot", ""])),
            ("voice, a spectator's", vec![(2, "cvar_cl_voice_directional_taunt_attenuation", V::F(0.5)), (2, "pusher", V::Ent(0))], Call::Strs("player_sound_voice_message", 4, &["attack", ""])),
            ("sound random, none", vec![], Call::StrAt("sound_random", 2, &[[3.0; 3]], 0, "")),
            ("sound random, one", vec![], Call::StrAt("sound_random", 2, &[[0.0; 3]], 0, "misc/hitground")),
            ("sound random, of three", vec![], Call::StrAt("sound_random", 2, &[[3.0; 3]], 0, "misc/hitground")),
            // Scores: added to a wrong field, once the map is over, by
            // nothing, set; teams wrong and unknown; a suicide, a team
            // kill, a kill, independent players; a keeper lost and found.
            ("score add, a wrong field", vec![], Call::Args("score_player_add", 3, &[[E3, 0.0, 0.0], [25.0; 3], [1.0; 3]])),
            ("score add, the map over", vec![(0, "map_finished", V::F(1.0))], Call::Args("score_player_add", 3, &[[E3, 0.0, 0.0], [1.0; 3], [1.0; 3]])),
            ("score add", vec![(0, "map_finished", V::F(0.0))], Call::Args("score_player_add", 3, &[[E3, 0.0, 0.0], [1.0; 3], [2.0; 3]])),
            ("score add, the last field", vec![], Call::Args("score_player_add", 3, &[[E3, 0.0, 0.0], [20.0; 3], [1.0; 3]])),
            ("score add, nothing", vec![], Call::Args("score_player_add", 3, &[[E3, 0.0, 0.0], [2.0; 3], [0.0; 3]])),
            ("score set", vec![], Call::Args("score_player_set", 3, &[[E3, 0.0, 0.0], [3.0; 3], [7.0; 3]])),
            ("score set, a wrong field", vec![], Call::Args("score_player_set", 3, &[[E3, 0.0, 0.0], [-1.0; 3], [7.0; 3]])),
            ("score touched", vec![(3, "team", V::F(5.0))], Call::Args("score_touch", 3, &[[E3, 0.0, 0.0]])),
            ("score team, invalid", vec![], Call::Args("score_team_add_to", 3, &[[0.0; 3], [1.0; 3], [1.0; 3]])),
            ("score team, unknown", vec![], Call::Args("score_team_add_to", 3, &[[5.0; 3], [1.0; 3], [1.0; 3]])),
            ("score team, a player's", vec![], Call::Args("score_team_add", 3, &[[E3, 0.0, 0.0], [1.0; 3], [1.0; 3]])),
            ("score team, the map over", vec![(0, "map_finished", V::F(1.0))], Call::Args("score_team_add", 3, &[[E3, 0.0, 0.0], [1.0; 3], [5.0; 3]])),
            ("score team, the map back", vec![(0, "map_finished", V::F(0.0))], Call::Args("score_team_add", 3, &[[E3, 0.0, 0.0], [1.0; 3], [1.0; 3]])),
            ("score both", vec![], Call::Args("score_player_team_add", 3, &[[E3, 0.0, 0.0], [1.0; 3], [1.0; 3], [3.0; 3]])),
            ("score both, another field", vec![], Call::Args("score_player_team_add", 3, &[[E3, 0.0, 0.0], [1.0; 3], [2.0; 3], [3.0; 3]])),
            // A team keeper for team 5 (player 3's; its body stands in
            // for one): the map over adds nothing, and a team game
            // returns the team's new score.
            ("score team, a keeper, the map over", vec![(0, "score_teem_keepers[4]", V::Ent(BODY | 3)), (0, "map_finished", V::F(1.0))], Call::Args("score_team_add_to", 3, &[[5.0; 3], [1.0; 3], [5.0; 3]])),
            ("score team, a keeper", vec![(0, "map_finished", V::F(0.0))], Call::Args("score_team_add_to", 3, &[[5.0; 3], [1.0; 3], [5.0; 3]])),
            ("score both, in teams", vec![(0, "score_team_entities_count", V::F(1.0))], Call::Args("score_player_team_add", 3, &[[E3, 0.0, 0.0], [1.0; 3], [1.0; 3], [3.0; 3]])),
            ("score team, the keeper gone", vec![(0, "score_teem_keepers[4]", V::Raw(0)), (0, "score_team_entities_count", V::F(0.0))], Call::Args("score_team_add_to", 3, &[[5.0; 3], [1.0; 3], [1.0; 3]])),
            ("score frag, a suicide", vec![], Call::Args("score_give_frag", 3, &[[E3, 0.0, 0.0], [E3, 0.0, 0.0], [-1.0; 3]])),
            ("score frag, a team kill", vec![], Call::Args("score_give_frag", 3, &[[E3, 0.0, 0.0], [E2, 0.0, 0.0], [-1.0; 3]])),
            ("score frag, a kill", vec![], Call::Args("score_give_frag", 3, &[[E3, 0.0, 0.0], [E2, 0.0, 0.0], [1.0; 3]])),
            ("score frag, independent", vec![(0, "player_independent", V::F(1.0))], Call::Args("score_give_frag", 3, &[[E3, 0.0, 0.0], [E2, 0.0, 0.0], [1.0; 3]])),
            ("score frag, the map over", vec![(0, "player_independent", V::F(0.0)), (0, "map_finished", V::F(1.0))], Call::Args("score_give_frag", 3, &[[E3, 0.0, 0.0], [E2, 0.0, 0.0], [1.0; 3]])),
            ("score keeper lost", vec![(0, "map_finished", V::F(0.0)), (3, "scorekeeper", V::F(0.0))], Call::Args("score_keeper_get", 3, &[[E3, 0.0, 0.0]])),
            ("score keeper kept", vec![], Call::Args("score_keeper_get", 3, &[[E3, 0.0, 0.0]])),
            ("score team back", vec![(3, "team", V::Copy(4))], Call::Args("score_touch", 3, &[[E3, 0.0, 0.0]])),
            ("score cleared", vec![], Call::Args("score_clear", 3, &[[E3, 0.0, 0.0]])),
            ("score cleared, in teams", vec![(0, "score_team_entities_count", V::F(1.0))], Call::Args("score_clear", 3, &[[E2, 0.0, 0.0]])),
            ("score all cleared", vec![(0, "score_team_entities_count", V::F(0.0))], Call::OnSelf("score_clear_all", 2)),
            ("score detached", vec![], Call::Args("score_detach", 3, &[[E4, 0.0, 0.0]])),
            ("score detached, twice", vec![], Call::Args("score_detach", 3, &[[E4, 0.0, 0.0]])),
            ("score attached", vec![], Call::Args("score_attach", 3, &[[E4, 0.0, 0.0]])),
            ("score attached, twice", vec![], Call::Args("score_attach", 3, &[[E4, 0.0, 0.0]])),
            ("score fields, a column that does not sort", vec![(2, "score_dummyfield", V::F(3.0)), (3, "score_dummyfield", V::F(5.0))], Call::FieldAt("score_field_compare", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [0.0; 3], [0.5, 1.0, 7.0]], 2, "score_dummyfield")),
            ("score fields, higher is better", vec![], Call::FieldAt("score_field_compare", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [4.0; 3], [0.5, 1.0, 7.0]], 2, "score_dummyfield")),
            ("score fields, a lower priority", vec![], Call::FieldAt("score_field_compare", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [5.0; 3], [0.5, 20.0, 7.0]], 2, "score_dummyfield")),
            ("score fields, lower is better", vec![], Call::FieldAt("score_field_compare", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [5.0; 3], [0.5, 0.0, 7.0]], 2, "score_dummyfield")),
            ("score fields, a first zero", vec![(2, "score_dummyfield", V::F(0.0))], Call::FieldAt("score_field_compare", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [68.0; 3], [0.5, 0.0, 7.0]], 2, "score_dummyfield")),
            ("score fields, a second zero", vec![(2, "score_dummyfield", V::F(2.0)), (3, "score_dummyfield", V::F(0.0))], Call::FieldAt("score_field_compare", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [68.0; 3], [0.5, 0.0, 7.0]], 2, "score_dummyfield")),
            ("score fields, a tie", vec![(3, "score_dummyfield", V::F(2.0))], Call::FieldAt("score_field_compare", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [8.0; 3], [0.5, 0.0, 7.0]], 2, "score_dummyfield")),
            ("score sorted", vec![], Call::FieldAt("score_sort", 2, &[], 0, "score_dummyfield")),
            ("score players compared", vec![], Call::Args("score_compare_players_team", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0]])),
            ("score players compared by team", vec![(0, "score_team_entities_count", V::F(1.0)), (2, "team", V::F(5.0)), (3, "team", V::F(14.0))], Call::Args("score_compare_players_team", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0]])),
            ("score players compared, one team", vec![(3, "team", V::F(5.0))], Call::Args("score_compare_players_team", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0]])),
            ("score team value, none", vec![(0, "score_team_entities_count", V::F(0.0)), (2, "team", V::Copy(4)), (3, "team", V::Copy(4))], Call::Args("score_team_comparable_value", 2, &[[1.0; 3]])),
            ("score team value, the map over", vec![(0, "map_finished", V::F(1.0))], Call::Args("score_team_comparable_value", 2, &[[0.0; 3]])),
            ("score team value, the map back", vec![(0, "map_finished", V::F(0.0))], Call::Args("score_team_comparable_value", 2, &[[2.0; 3]])),
            ("score won, nobody", vec![], Call::Args("score_winning_condition", 2, &[[0.0; 3], [0.0; 3]])),
            ("score won, the limit", vec![(0, "score_winning_condition_helper_topscore", V::F(10.0)), (0, "score_winning_condition_helper_secondscore", V::F(3.0)), (0, "score_winning_condition_helper_winner", V::Ent(3))], Call::Args("score_winning_condition", 2, &[[10.0; 3], [0.0; 3]])),
            ("score won, not yet", vec![], Call::Args("score_winning_condition", 2, &[[11.0; 3], [0.0; 3]])),
            ("score won, the lead", vec![], Call::Args("score_winning_condition", 2, &[[0.0; 3], [7.0; 3]])),
            ("score won, too small a lead", vec![], Call::Args("score_winning_condition", 2, &[[0.0; 3], [8.0; 3]])),
            ("score won, a tie", vec![(0, "score_winning_condition_helper_equality", V::F(1.0))], Call::Args("score_winning_condition", 2, &[[10.0; 3], [0.0; 3]])),
            ("score won, lower is better", vec![(0, "score_winning_condition_helper_equality", V::F(0.0)), (0, "score_winning_condition_helper_lowerisbetter", V::F(1.0)), (0, "score_winning_condition_helper_topscore", V::F(4.0)), (0, "score_winning_condition_helper_secondscore", V::F(9.0))], Call::Args("score_winning_condition", 2, &[[5.0; 3], [0.0; 3]])),
            ("score won, zero is worst", vec![(0, "score_winning_condition_helper_lowerisbetter", V::F(0.0)), (0, "score_winning_condition_helper_zeroisworst", V::F(1.0)), (0, "score_winning_condition_helper_topscore", V::F(9.0)), (0, "score_winning_condition_helper_secondscore", V::F(1.0))], Call::Args("score_winning_condition", 2, &[[0.0; 3], [2.0; 3]])),
            ("score won, a team", vec![(0, "score_winning_condition_helper_zeroisworst", V::F(0.0)), (0, "team_teams", V::F(2.0)), (0, "score_winning_condition_helper_winnerteam", V::F(5.0)), (2, "team", V::F(5.0))], Call::Args("score_winning_condition", 2, &[[50.0; 3], [0.0; 3]])),
            ("score won, back", vec![(0, "team_teams", V::F(0.0)), (2, "team", V::Copy(4)), (0, "score_winning_condition_helper_winnerteam", V::F(-1.0)), (0, "score_winning_condition_helper_winner", V::Ent(0)), (0, "score_winning_condition_helper_topscore", V::F(0.0)), (0, "score_winning_condition_helper_secondscore", V::F(0.0))], Call::Args("score_winning_condition", 2, &[[0.0; 3], [0.0; 3]])),
            ("score leader found", vec![], Call::OnSelf("score_winning_condition_helper", 2)),
            ("score leader found, in teams", vec![(0, "score_team_entities_count", V::F(1.0))], Call::OnSelf("score_winning_condition_helper", 2)),
            ("score leader found, back", vec![(0, "score_team_entities_count", V::F(0.0))], Call::OnSelf("score_winning_condition_helper", 2)),
            ("set up back", vec![(0, "g_playerclip_collisions", V::F(1.0)), (0, "sv_notification_type", V::F(0.0)), (0, "team_teams", V::F(0.0)), (0, "g_sideview", V::F(0.0)), (3, "team", V::Copy(4))], Call::Args("player_physics_setup", 3, &[[E3, 0.0, 0.0]])),
            // Effects broadcast as temporary entities: a casing above
            // `g_casings` (none) or thrown with its angles from the gun's
            // spawn point; gibs with a species' bits, a tiny and a huge
            // amount (bounded), places rounded down in quarters, and the
            // splash from a player's eye.
            ("casing, none above the limit", vec![(0, "g_casings", V::F(1.0))], Call::Args("casing_spawn", 2, &[[10.0, 20.0, 30.0], [0.0, 0.0, 0.0], [10.0, 45.0, 359.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [E2, 0.0, 0.0]])),
            ("casing", vec![(0, "g_casings", V::F(2.0)), (WEAPON | 2, "spawnorigin_x", V::F(10.5)), (WEAPON | 2, "spawnorigin_y", V::F(-3.25)), (WEAPON | 2, "spawnorigin_z", V::F(2.0)), (0, "v_forward_x", V::F(0.6)), (0, "v_forward_y", V::F(0.8)), (0, "v_right_x", V::F(0.8)), (0, "v_right_y", V::F(-0.6)), (0, "v_up_z", V::F(1.0))], Call::Args("casing_spawn", 2, &[[-150.0, 75.5, 200.0], [1.0, 0.0, 0.0], [12.5, 270.0, -90.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [E2, 0.0, 0.0]])),
            ("casing, shell type", vec![], Call::Args("casing_spawn", 2, &[[0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [359.9, 0.4, 181.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [E2, 0.0, 0.0]])),
            ("gibs at a place", vec![(2, "species", V::F(1.0))], Call::Args("violence_gib_splash_at", 2, &[[-13.0, 7.9, 1234.6], [100.0, -50.0, 300.0], [3.0, 0.0, 0.0], [0.5, 0.0, 0.0], [E2, 0.0, 0.0], [E3, 0.0, 0.0]])),
            ("gibs at a place, a few", vec![(2, "species", V::F(0.0))], Call::Args("violence_gib_splash_at", 2, &[[0.25, -0.25, -4.1], [0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.01, 0.0, 0.0], [E2, 0.0, 0.0], [E3, 0.0, 0.0]])),
            ("gibs at a place, a lot", vec![(2, "species", V::F(1.0))], Call::Args("violence_gib_splash_at", 2, &[[4000.0, -4000.0, 33.3], [0.0, 0.0, -900.0], [4.0, 0.0, 0.0], [100.0, 0.0, 0.0], [E2, 0.0, 0.0], [E3, 0.0, 0.0]])),
            ("gibs", vec![(3, "velocity_x", V::F(320.0)), (3, "velocity_z", V::F(-45.0)), (2, "species", V::F(0.0))], Call::Args("violence_gib_splash", 2, &[[E3, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [E2, 0.0, 0.0]])),
            // What a player leaves behind (`player_clear`): at death,
            // when cleared, when it leaves (its body goes). Kept away from
            // the list's end: cases appended there made the release build
            // of this test take over 25 minutes instead of 2 (an
            // optimizer quirk).
            ("left behind at death", vec![(3, "attack_finished_for", V::At(1.0))], Call::Args("player_clear", 3, &[[1.0, 0.0, 0.0]])),
            ("left behind", vec![(3, "attack_finished_for[5]", V::At(2.0)), (3, "attack_finished_for[38]", V::At(3.0))], Call::Args("player_clear", 3, &[[0.0, 0.0, 0.0]])),
            ("left behind, leaving", vec![(3, "classname", V::Str("disconnecting"))], Call::Args("player_clear", 3, &[[0.0, 0.0, 0.0]])),
            ("left behind, back", vec![(3, "classname", V::Str("player"))], Call::Args("player_clear", 3, &[[1.0, 0.0, 0.0]])),
            // Player 3's body and gun again, which leaving took away.
            ("body made again, 3", vec![], Call::Args("player_body_spawn", 3, &[[0.0, 0.0, 0.0]])),
            ("gun made again, 3", vec![], Call::OnSelf("weapon_model_spawn", 3)),
            ("antilag, no time between", vec![], Call::Args("antilag_lerp", 2, &[[2.0, 0.0, 0.0], [1.0, 2.0, 3.0], [2.0, 0.0, 0.0], [10.0, 20.0, -30.0], [3.0, 0.0, 0.0]])),
            // Around a move: an observer's top speed
            // (`physics_max_speed_mod`, sent to its client when it
            // changes); the triggers met over a long way
            // (`physics_triggers`, halved again and again), and too deep
            // a halving (left to the QuakeC, which prints it).
            ("observer speed", vec![(2, "classname", V::Str("observer")), (2, "spectatorspeed", V::F(1.5))], Call::OnSelf("physics_max_speed_mod", 2)),
            ("player speed back", vec![(2, "classname", V::Str("player"))], Call::OnSelf("physics_max_speed_mod", 2)),
            ("triggers on a long way", vec![], Call::Args("physics_triggers", 2, &[[-407.5, 10.2, 0.0], [-300.0, -85.0, 0.0], [40.0; 3], [0.0; 3]])),
            ("triggers too deep", vec![], Call::Args("physics_triggers", 2, &[[-407.5, 10.2, 0.0], [-300.0, -85.0, 0.0], [40.0; 3], [11.0; 3]])),
            // Landing out of the water, then jumping again with no fall
            // damage (`physics_check_ground_hook`); a weapon's kick of
            // the view position fading (`physics_frame_begin_hook`).
            ("out of the water", vec![(2, "wasFlying", V::F(1.0)), (0, "physics_is_player", V::F(1.0)), (0, "physics_waterlevel", V::F(2.0))], Call::OnSelf("physics_check_ground_hook", 2)),
            (
                "no fall damage",
                vec![(0, "physics_waterlevel", V::F(0.0)), (0, "physics_cantjump", V::F(0.0)), (0, "physics_button_jump", V::F(1.0)), (0, "sv_pogostick", V::F(1.0)), (0, "g_jump_nofalldamage", V::F(1.0)), (2, "oldvelocity_z", V::F(-500.0))],
                Call::OnSelf("physics_check_ground_hook", 2),
            ),
            ("kick fading", vec![(2, "punchvector_x", V::F(3.0)), (2, "punchvector_y", V::F(-0.2))], Call::OnSelf("physics_frame_begin_hook", 2)),
            ("kick gone", vec![(2, "punchvector_x", V::F(0.1)), (2, "punchvector_y", V::F(0.0))], Call::OnSelf("physics_frame_begin_hook", 2)),
            // The end of a move (`physics_move`): falling fast to about
            // 0.12 above another player's head (in 1/4000 s), an
            // overbounce off it (with its sound), or none when jumping.
            (
                "overbounce",
                vec![(2, "origin_x", V::Plus(1, 0.0)), (2, "origin_y", V::Plus(1, 0.0)), (2, "origin_z", V::Plus(1, 69.25)), (0, "g_overbounce", V::F(1.0)), (0, "physics_flags", V::F(0.0)), (0, "physics_button_jump", V::F(0.0)), (0, "physics_skimming", V::F(0.0)), (0, "physics_velocity_x", V::F(100.0)), (0, "physics_velocity_y", V::F(-30.0)), (0, "physics_velocity_z", V::F(-400.0)), (0, "frametime", V::F(0.00025))],
                Call::OnSelf("physics_move", 2),
            ),
            (
                "no overbounce when jumping",
                vec![(2, "origin_x", V::Plus(1, 0.0)), (2, "origin_y", V::Plus(1, 0.0)), (2, "origin_z", V::Plus(1, 69.25)), (0, "physics_flags", V::F(0.0)), (0, "physics_button_jump", V::F(1.0)), (0, "physics_velocity_z", V::F(-400.0)), (0, "frametime", V::F(0.00025))],
                Call::OnSelf("physics_move", 2),
            ),
            // A player's frame (`physics_player_frame`) in the ways bots
            // never move, the status left out (`physics_is_player` 0):
            // noclipping (straight through), flying (no gravity),
            // swimming frozen (floating up), still (drifting down) or
            // jumping (rising), a water jump running out, sliding to a
            // stop on a slick slope (CPMA's frictionless landing),
            // crouched; CPMA's air stop and strafe, Warsow's turn.
            (
                "noclip",
                vec![(0, "physics_is_player", V::F(0.0)), (0, "physics_deadflag", V::F(0.0)), (0, "physics_movetype", V::F(128.0)), (0, "physics_flags", V::F(2.0)), (0, "physics_teleport_time", V::F(0.0)), (0, "physics_crouch", V::F(0.0)), (0, "physics_button_jump", V::F(0.0)), (0, "physics_ladder", V::F(0.0)), (0, "physics_ladder_normal_x", V::F(0.0)), (0, "physics_ladder_normal_y", V::F(0.0)), (0, "physics_ladder_normal_z", V::F(0.0)), (0, "physics_velocity_x", V::F(100.0)), (0, "physics_velocity_y", V::F(50.0)), (0, "physics_velocity_z", V::F(20.0)), (0, "physics_movement_x", V::F(320.0)), (0, "physics_movement_y", V::F(0.0)), (0, "physics_movement_z", V::F(100.0)), (0, "physics_v_angle_x", V::F(10.0)), (0, "physics_v_angle_y", V::F(45.0))],
                Call::OnSelf("physics_player_frame", 2),
            ),
            ("flying", vec![(0, "physics_is_player", V::F(0.0)), (0, "physics_flags", V::F(1.0)), (0, "physics_velocity_z", V::F(-50.0))], Call::OnSelf("physics_player_frame", 2)),
            (
                "swimming frozen",
                vec![(0, "physics_is_player", V::F(0.0)), (0, "physics_flags", V::F(0.0)), (0, "physics_waterlevel", V::F(3.0)), (0, "physics_deadflag", V::F(5.0)), (0, "g_waterfriction_use_waterlevel", V::F(1.0)), (0, "physics_velocity_z", V::F(-50.0))],
                Call::OnSelf("physics_player_frame", 2),
            ),
            (
                "swimming still",
                vec![(0, "physics_is_player", V::F(0.0)), (0, "physics_flags", V::F(0.0)), (0, "physics_waterlevel", V::F(2.0)), (0, "physics_deadflag", V::F(0.0)), (0, "g_waterfriction_use_waterlevel", V::F(0.0)), (0, "physics_movement_x", V::F(0.0)), (0, "physics_movement_y", V::F(0.0)), (0, "physics_movement_z", V::F(0.0)), (0, "physics_button_jump", V::F(0.0))],
                Call::OnSelf("physics_player_frame", 2),
            ),
            ("swimming up", vec![(0, "physics_is_player", V::F(0.0)), (0, "physics_flags", V::F(0.0)), (0, "physics_waterlevel", V::F(2.0)), (0, "physics_button_jump", V::F(1.0)), (0, "physics_movement_x", V::F(200.0))], Call::OnSelf("physics_player_frame", 2)),
            ("water jump running out", vec![(0, "physics_is_player", V::F(0.0)), (0, "physics_flags", V::F(2048.0)), (0, "physics_teleport_time", V::F(-0.5)), (0, "physics_waterlevel", V::F(2.0)), (2, "movedir_x", V::F(-30.0))], Call::OnSelf("physics_player_frame", 2)),
            ("water jump pushing", vec![(0, "physics_is_player", V::F(0.0)), (0, "physics_flags", V::F(2048.0)), (0, "physics_teleport_time", V::F(1.0)), (0, "physics_waterlevel", V::F(1.0)), (0, "physics_velocity_z", V::F(200.0)), (2, "movedir_y", V::F(25.0))], Call::OnSelf("physics_player_frame", 2)),
            (
                "sliding to a stop",
                vec![(0, "physics_is_player", V::F(0.0)), (0, "physics_flags", V::F(512.0 + 524288.0)), (0, "physics_teleport_time", V::F(0.0)), (0, "physics_waterlevel", V::F(0.0)), (0, "physics_groundvelocity_dotproduct", V::F(0.0)), (0, "g_walk_align_to_ground", V::F(1.0)), (0, "physics_ground_normal_x", V::F(0.0)), (0, "physics_ground_normal_y", V::F(0.6)), (0, "physics_ground_normal_z", V::F(0.8)), (0, "physics_velocity_x", V::F(50.0)), (0, "physics_velocity_y", V::F(0.0)), (0, "physics_velocity_z", V::F(0.0)), (0, "physics_movement_x", V::F(0.0)), (0, "physics_button_jump", V::F(0.0))],
                Call::OnSelf("physics_player_frame", 2),
            ),
            (
                "stopping",
                vec![(0, "physics_is_player", V::F(0.0)), (0, "physics_flags", V::F(512.0)), (0, "physics_groundvelocity_dotproduct", V::F(-1.0)), (0, "g_walk_align_to_ground", V::F(0.0)), (0, "physics_velocity_x", V::F(5.0)), (0, "physics_velocity_y", V::F(-3.0)), (0, "frametime", V::F(0.1)), (0, "g_nofriction_cpm_hacks", V::F(1.0)), (0, "physics_nofriction", V::F(0.5)), (0, "physics_skimming", V::F(0.0))],
                Call::OnSelf("physics_player_frame", 2),
            ),
            (
                "landing without friction",
                vec![(0, "physics_is_player", V::F(0.0)), (0, "physics_flags", V::F(512.0)), (0, "physics_groundvelocity_dotproduct", V::F(0.0)), (0, "physics_velocity_x", V::F(400.0)), (0, "physics_velocity_y", V::F(30.0)), (0, "physics_nofriction", V::F(0.5)), (0, "physics_skimming", V::F(0.2)), (0, "physics_movement_x", V::F(320.0)), (0, "physics_crouch", V::F(1.0))],
                Call::OnSelf("physics_player_frame", 2),
            ),
            (
                "air stop and strafe",
                vec![(0, "physics_is_player", V::F(0.0)), (0, "physics_flags", V::F(0.0)), (0, "physics_crouch", V::F(0.0)), (0, "g_nofriction_cpm_hacks", V::F(0.0)), (0, "physics_v_angle_y", V::F(0.0)), (0, "physics_velocity_x", V::F(0.0)), (0, "physics_velocity_y", V::F(200.0)), (0, "physics_movement_x", V::F(0.0)), (0, "physics_movement_y", V::F(320.0)), (0, "sv_airstopaccelerate", V::F(2.5)), (0, "sv_maxairstrafespeed", V::F(30.0)), (0, "sv_airstrafeaccelerate", V::F(1000.0))],
                Call::OnSelf("physics_player_frame", 2),
            ),
            // Strafing slower than the air speed: the strafe speed alone
            // makes the move full Quake 1 (`sv_airaccel_qw` 1).
            (
                "air strafe slower than the air speed",
                vec![(0, "physics_is_player", V::F(0.0)), (0, "physics_flags", V::F(0.0)), (0, "physics_crouch", V::F(0.0)), (0, "physics_v_angle_y", V::F(0.0)), (0, "physics_velocity_x", V::F(0.0)), (0, "physics_velocity_y", V::F(200.0)), (0, "physics_movement_x", V::F(0.0)), (0, "physics_movement_y", V::F(320.0)), (0, "sv_airstopaccelerate", V::F(0.0)), (0, "sv_maxairstrafespeed", V::F(30.0)), (0, "sv_airstrafeaccelerate", V::F(0.0)), (0, "sv_airaccel_qw", V::F(0.5))],
                Call::OnSelf("physics_player_frame", 2),
            ),
            // A frozen player at a ledge, through the player's own steps.
            // `aggressor` has no water, so the status update sets the
            // water level to 0 and the water jump check stays out.
            (
                "frozen at a ledge",
                vec![(3, "origin_x", V::F(-407.5)), (3, "origin_y", V::F(10.2)), (3, "origin_z", V::F(57.0)), (3, "mins_z", V::F(-24.0)), (3, "maxs_z", V::F(45.0)), (3, "angles_x", V::F(0.0)), (3, "angles_y", V::F(135.0)), (3, "deadflag", V::F(5.0)), (3, "waterlevel", V::F(2.0)), (0, "physics_is_player", V::F(1.0)), (0, "physics_flags", V::F(0.0)), (0, "physics_waterlevel", V::F(2.0)), (0, "physics_deadflag", V::F(5.0)), (0, "physics_v_angle_x", V::F(0.0)), (0, "physics_v_angle_y", V::F(135.0))],
                Call::OnSelf("physics_player_frame", 3),
            ),
            ("following", vec![(0, "physics_is_player", V::F(0.0)), (0, "physics_movetype", V::F(12.0)), (0, "physics_velocity_x", V::F(100.0))], Call::OnSelf("physics_player_frame", 2)),
            // A ceiling 16 units over the origin: the view lowered under it.
            (
                "view under a ceiling",
                vec![(2, "origin_x", V::F(-448.0)), (2, "origin_y", V::F(196.0)), (2, "origin_z", V::F(-135.96875)), (0, "physics_is_player", V::F(1.0)), (0, "g_adjust_view_offset", V::F(1.0))],
                Call::OnSelf("physics_player_frame", 2),
            ),
            (
                "air turn",
                vec![(0, "physics_is_player", V::F(0.0)), (0, "physics_flags", V::F(0.0)), (0, "physics_velocity_x", V::F(300.0)), (0, "physics_velocity_y", V::F(0.0)), (0, "physics_movement_x", V::F(320.0)), (0, "physics_movement_y", V::F(0.0)), (0, "sv_airstopaccelerate", V::F(0.0)), (0, "sv_maxairstrafespeed", V::F(0.0)), (0, "sv_airstrafeaccelerate", V::F(0.0)), (0, "sv_warsowbunny_turnaccel", V::F(9.0)), (0, "sv_aircontrol", V::F(100.0)), (0, "physics_teleport_time", V::F(0.0))],
                Call::OnSelf("physics_player_frame", 2),
            ),
            // A water volume made of ladders: the water level set by
            // where its top is, from the eyes down to under the feet
            // (the bot 100 up, its eyes at 100 + `view_ofs_z`, its middle
            // at 110.5, its feet at 76), the move slowed to its speed.
            (
                "water ladder over the eyes",
                vec![(0, "physics_is_player", V::F(0.0)), (0, "physics_flags", V::F(0.0)), (0, "physics_waterlevel", V::F(0.0)), (0, "sv_warsowbunny_turnaccel", V::F(0.0)), (0, "sv_aircontrol", V::F(0.0)), (2, "origin_z", V::F(100.0)), (2, "mins_z", V::F(-24.0)), (2, "maxs_z", V::F(45.0)), (2, "view_ofs_z", V::F(35.0)), (0, "physics_ladder", V::F(1.0)), (0, "physics_ladder_iswater", V::F(1.0)), (0, "physics_ladder_speed", V::F(100.0)), (0, "physics_ladder_watertype", V::F(-3.0)), (0, "physics_ladder_top", V::F(140.0)), (0, "physics_movement_x", V::F(320.0)), (0, "physics_movement_z", V::F(200.0)), (0, "physics_button_jump", V::F(1.0))],
                Call::OnSelf("physics_player_frame", 2),
            ),
            ("water ladder to the middle", vec![(0, "physics_is_player", V::F(0.0)), (0, "physics_flags", V::F(0.0)), (0, "physics_waterlevel", V::F(0.0)), (2, "origin_z", V::F(100.0)), (0, "physics_ladder", V::F(1.0)), (0, "physics_ladder_iswater", V::F(1.0)), (0, "physics_ladder_top", V::F(120.0)), (0, "physics_button_jump", V::F(0.0))], Call::OnSelf("physics_player_frame", 2)),
            ("water ladder to the feet", vec![(0, "physics_is_player", V::F(0.0)), (0, "physics_flags", V::F(0.0)), (0, "physics_waterlevel", V::F(0.0)), (2, "origin_z", V::F(100.0)), (0, "physics_ladder", V::F(1.0)), (0, "physics_ladder_iswater", V::F(1.0)), (0, "physics_ladder_top", V::F(80.0))], Call::OnSelf("physics_player_frame", 2)),
            ("water ladder dry", vec![(0, "physics_is_player", V::F(0.0)), (0, "physics_flags", V::F(0.0)), (0, "physics_waterlevel", V::F(0.0)), (2, "origin_z", V::F(100.0)), (0, "physics_ladder", V::F(1.0)), (0, "physics_ladder_iswater", V::F(1.0)), (0, "physics_ladder_top", V::F(50.0))], Call::OnSelf("physics_player_frame", 2)),
            // Not moving (`VM_MOVETYPE_NONE`); the plugins' hooks taking
            // the frame (`physics_plug`) or the move
            // (`physics_player_plug`), a car's physics standing in;
            // dead; crouching and standing up again.
            ("not moving", vec![(0, "physics_is_player", V::F(0.0)), (0, "physics_ladder", V::F(0.0)), (0, "physics_movetype", V::F(0.0))], Call::OnSelf("physics_player_frame", 2)),
            ("a plugin's frame", vec![(0, "physics_is_player", V::F(1.0)), (0, "physics_movetype", V::F(128.0)), (0, "physics_plug", V::Fn("physics_car"))], Call::OnSelf("physics_player_frame", 2)),
            ("a plugin's move", vec![(0, "physics_is_player", V::F(1.0)), (0, "physics_plug", V::F(0.0)), (0, "physics_deadflag", V::F(0.0)), (0, "physics_player_plug", V::Fn("physics_car"))], Call::OnSelf("physics_player_frame", 2)),
            ("dead", vec![(0, "physics_is_player", V::F(1.0)), (0, "physics_player_plug", V::F(0.0)), (0, "physics_deadflag", V::F(1.0))], Call::OnSelf("physics_player_frame", 2)),
            ("crouching", vec![(0, "physics_is_player", V::F(1.0)), (0, "physics_deadflag", V::F(0.0)), (0, "physics_button_crouch", V::F(1.0)), (0, "physics_crouch", V::F(0.0)), (0, "sv_disable_crouch", V::F(0.0))], Call::OnSelf("physics_player_frame", 2)),
            ("standing up", vec![(0, "physics_is_player", V::F(1.0)), (0, "physics_deadflag", V::F(0.0)), (0, "physics_button_crouch", V::F(0.0)), (0, "physics_crouch", V::F(1.0)), (0, "g_adjust_view_offset", V::F(1.0))], Call::OnSelf("physics_player_frame", 2)),
            // In steps of 8 ms (`physics_player`), 2 of them and 4 ms left.
            ("fixed steps", vec![(0, "g_physics_fixed", V::F(1.0)), (0, "frametime", V::F(0.02)), (0, "physics_frametime_accumulator", V::F(0.0))], Call::OnSelf("physics_player", 2)),
            ("fixed steps off", vec![(0, "g_physics_fixed", V::F(0.0)), (0, "g_adjust_view_offset", V::F(0.0))], Call::OnSelf("physics_player", 2)),
            // The engine's call for a player's move (`SV_PlayerPhysics`):
            // the cheats, the match state, the views turning a bot's keys,
            // the no-pogostick flag, a water ladder and an observer.
            ("noclip cheat", vec![(2, "movetype", V::F(8.0))], Call::OnSelf("SV_PlayerPhysics", 2)),
            ("fly cheat", vec![(2, "movetype", V::F(5.0))], Call::OnSelf("SV_PlayerPhysics", 2)),
            ("following", vec![(2, "movetype", V::F(12.0))], Call::OnSelf("SV_PlayerPhysics", 2)),
            ("before the match", vec![(2, "movetype", V::F(128.0)), (0, "map_starttime", V::F(1e9)), (0, "map_restart_active", V::F(0.0))], Call::OnSelf("SV_PlayerPhysics", 2)),
            ("restarting", vec![(0, "map_starttime", V::F(1e9)), (0, "map_restart_active", V::F(1.0))], Call::OnSelf("SV_PlayerPhysics", 2)),
            ("after the match", vec![(0, "map_starttime", V::F(0.0)), (0, "map_restart_active", V::F(0.0)), (0, "map_finished", V::F(1.0))], Call::OnSelf("SV_PlayerPhysics", 2)),
            ("side view, teleport timer out", vec![(0, "map_finished", V::F(0.0)), (0, "g_sideview", V::F(1.0)), (2, "teleport_time", V::At(-0.5))], Call::OnSelf("SV_PlayerPhysics", 2)),
            (
                "top view",
                vec![(0, "g_sideview", V::F(0.0)), (0, "g_topview", V::F(1.0)), (0, "g_topview_angles_y", V::F(30.0)), (0, "physics_v_angle_x", V::F(10.0)), (0, "physics_v_angle_y", V::F(40.0))],
                Call::OnSelf("SV_PlayerPhysics", 2),
            ),
            ("no pogostick", vec![(0, "g_topview", V::F(0.0)), (2, "client_flags", V::F(64.0)), (0, "sv_pogostick", V::F(1.0))], Call::OnSelf("SV_PlayerPhysics", 2)),
            (
                "water ladder",
                vec![(2, "client_flags", V::F(0.0)), (2, "ladder_time", V::At(1.0)), (2, "ladder_entity", V::Raw(3)), (3, "classname", V::Str("func_water")), (3, "speed", V::F(150.0)), (3, "watertype", V::F(-3.0)), (2, "gravity", V::F(0.5))],
                Call::OnSelf("SV_PlayerPhysics", 2),
            ),
            ("noclip cheat while flying", vec![(2, "classname", V::Str("player")), (2, "ladder_time", V::F(0.0)), (2, "flags", V::F(1.0)), (2, "movetype", V::F(8.0))], Call::OnSelf("SV_PlayerPhysics", 2)),
            ("side view going up", vec![(2, "movetype", V::F(128.0)), (0, "g_sideview", V::F(1.0)), (2, "bot_nextthink", V::At(10.0)), (2, "movement_x", V::F(0.0)), (2, "movement_z", V::F(200.0))], Call::OnSelf("SV_PlayerPhysics", 2)),
            ("side view going down", vec![(2, "movement_x", V::F(0.0)), (2, "movement_z", V::F(-200.0))], Call::OnSelf("SV_PlayerPhysics", 2)),
            ("top view going up", vec![(0, "g_sideview", V::F(0.0)), (0, "g_topview", V::F(1.0)), (2, "movement_z", V::F(200.0))], Call::OnSelf("SV_PlayerPhysics", 2)),
            (
                "jumping held without the pogostick",
                vec![(0, "g_topview", V::F(0.0)), (2, "movement_z", V::F(0.0)), (2, "flags", V::F(512.0)), (2, "button2", V::F(1.0)), (2, "client_flags", V::F(64.0)), (0, "sv_pogostick", V::F(1.0))],
                Call::OnSelf("SV_PlayerPhysics", 2),
            ),
            ("a ladder left", vec![(2, "client_flags", V::F(0.0)), (2, "button2", V::F(0.0)), (2, "bot_nextthink", V::F(0.0)), (2, "ladder_normal_x", V::F(1.0))], Call::OnSelf("SV_PlayerPhysics", 2)),
            // Climbing the ledge of the water jump cases (`g_climb`).
            (
                "climbing a ledge",
                vec![
                    (3, "classname", V::Str("player")),
                    (3, "origin_x", V::F(-407.5)),
                    (3, "origin_y", V::F(10.2)),
                    (3, "origin_z", V::F(57.0)),
                    (3, "angles_x", V::F(0.0)),
                    (3, "angles_y", V::F(135.0)),
                    (3, "flags", V::F(0.0)),
                    (3, "crouch", V::F(0.0)),
                    (3, "velocity_x", V::F(-200.0)),
                    (3, "velocity_y", V::F(200.0)),
                    (3, "velocity_z", V::F(0.0)),
                    (3, "bot_nextthink", V::At(10.0)),
                    (3, "movement_x", V::F(0.0)),
                    (3, "movement_y", V::F(0.0)),
                    (3, "movement_z", V::F(0.0)),
                    (0, "g_climb", V::F(1.0)),
                ],
                Call::OnSelf("SV_PlayerPhysics", 3),
            ),
            // An empty client slot: not a bot, no thinking.
            ("an empty slot", vec![(0, "g_climb", V::F(0.0)), (3, "bot_nextthink", V::F(0.0))], Call::OnSelf("SV_PlayerPhysics", 6)),
            // A player's frame before its move (`player_think`): paused,
            // the respawn steps by the buttons, the team damage, a team
            // kill's voice and the automatic taunts.
            ("paused", vec![(3, "classname", V::Str("player")), (0, "timeout_status", V::F(2.0)), (2, "lastV_angle_y", V::F(45.0)), (2, "lastV_angle_x", V::F(-10.0))], Call::OnSelf("player_think", 2)),
            ("dying, respawn forced", vec![(0, "timeout_status", V::F(0.0)), (2, "deadflag", V::F(1.0)), (0, "g_forced_respawn", V::F(1.0))], Call::OnSelf("player_think", 2)),
            ("dying", vec![(2, "deadflag", V::F(1.0)), (0, "g_forced_respawn", V::F(0.0)), (2, "button0", V::F(0.0)), (2, "button2", V::F(0.0)), (2, "button3", V::F(0.0)), (2, "button6", V::F(0.0)), (2, "buttonuse", V::F(0.0))], Call::OnSelf("player_think", 2)),
            ("dying, attacking", vec![(2, "deadflag", V::F(1.0)), (2, "button0", V::F(1.0))], Call::OnSelf("player_think", 2)),
            ("dead", vec![(2, "deadflag", V::F(2.0)), (2, "button0", V::F(0.0))], Call::OnSelf("player_think", 2)),
            ("dead, jumping", vec![(2, "deadflag", V::F(2.0)), (2, "button2", V::F(1.0))], Call::OnSelf("player_think", 2)),
            ("respawnable, second attack", vec![(2, "deadflag", V::F(3.0)), (2, "button2", V::F(0.0)), (2, "button3", V::F(1.0))], Call::OnSelf("player_think", 2)),
            ("respawnable, hooking", vec![(2, "deadflag", V::F(3.0)), (2, "button3", V::F(0.0)), (2, "button6", V::F(1.0))], Call::OnSelf("player_think", 2)),
            ("respawnable, using", vec![(2, "deadflag", V::F(3.0)), (2, "button6", V::F(0.0)), (2, "buttonuse", V::F(1.0))], Call::OnSelf("player_think", 2)),
            ("respawnable", vec![(2, "deadflag", V::F(3.0)), (2, "buttonuse", V::F(0.0))], Call::OnSelf("player_think", 2)),
            // The hook and use buttons swapped (`client_pre_think` for
            // `g_buttons_hookuse_swap`): `BUTTON_HOOK` reads `buttonuse`.
            (
                "respawnable, the hook and use buttons swapped",
                vec![(2, "deadflag", V::F(3.0)), (2, "button6", V::F(0.0)), (2, "buttonuse", V::F(1.0)), (0, "BUTTON_HOOK", V::Field("buttonuse")), (0, "BUTTON_USE", V::Field("button6"))],
                Call::OnSelf("player_think", 2),
            ),
            ("respawnable, swapped back", vec![(2, "deadflag", V::F(3.0)), (2, "buttonuse", V::F(0.0)), (0, "BUTTON_HOOK", V::Field("button6")), (0, "BUTTON_USE", V::Field("buttonuse"))], Call::OnSelf("player_think", 2)),
            ("respawning, waiting", vec![(2, "deadflag", V::F(4.0)), (2, "death_time", V::At(5.0))], Call::OnSelf("player_think", 2)),
            ("respawning", vec![(2, "deadflag", V::F(4.0)), (2, "death_time", V::At(-1.0))], Call::OnSelf("player_think", 2)),
            ("respawning after the end", vec![(2, "deadflag", V::F(4.0)), (2, "death_time", V::At(-1.0)), (0, "map_finished", V::F(1.0))], Call::OnSelf("player_think", 2)),
            ("dead, counting down", vec![(2, "deadflag", V::F(2.0)), (2, "death_time", V::At(2.2)), (2, "respawn_countdown", V::F(10.0)), (0, "map_finished", V::F(0.0))], Call::OnSelf("player_think", 2)),
            ("team damage running down", vec![(2, "deadflag", V::F(0.0)), (2, "dmg_team", V::F(50.0)), (0, "g_teamdamage_resetspeed", V::F(20.0))], Call::OnSelf("player_think", 2)),
            (
                "a team kill's voice",
                vec![(2, "teamkill_soundtime", V::At(-0.1)), (2, "teamkill_soundsource", V::Raw(3)), (2, "team", V::F(5.0)), (3, "team", V::F(5.0)), (3, "pusher", V::Raw(1))],
                Call::OnSelf("player_think", 2),
            ),
            (
                "a team kill's voice, another team",
                vec![(2, "teamkill_soundtime", V::At(-0.1)), (2, "teamkill_soundsource", V::Raw(3)), (2, "team", V::F(5.0)), (3, "team", V::F(14.0)), (3, "pusher", V::Raw(1))],
                Call::OnSelf("player_think", 2),
            ),
            (
                "a team kill's voice, then a taunt",
                vec![
                    (2, "teamkill_soundtime", V::At(-0.1)),
                    (2, "teamkill_soundsource", V::Raw(3)),
                    (2, "team", V::F(5.0)),
                    (3, "team", V::F(5.0)),
                    (3, "pusher", V::Raw(1)),
                    (2, "taunt_soundtime", V::At(-0.1)),
                    (3, "taunt_soundtime", V::At(-0.2)),
                    (0, "sv_taunt", V::F(1.0)),
                    (0, "sv_autotaunt", V::F(1.0)),
                ],
                Call::OnSelf("player_think", 2),
            ),
            ("a team kill's voice, later", vec![(2, "teamkill_soundtime", V::At(1.0)), (2, "teamkill_soundsource", V::Raw(3))], Call::OnSelf("player_think", 2)),
            ("taunting", vec![(2, "taunt_soundtime", V::At(-0.1)), (0, "sv_taunt", V::F(1.0)), (0, "sv_autotaunt", V::F(1.0))], Call::OnSelf("player_think", 2)),
            (
                "taunting, a person hearing it",
                vec![(2, "taunt_soundtime", V::At(-0.1)), (0, "sv_taunt", V::F(1.0)), (0, "sv_autotaunt", V::F(1.0)), (4, "client_flags", V::F(32.0)), (4, "cvar_cl_voice_directional", V::F(1.0))],
                Call::OnSelf("player_think", 2),
            ),
            (
                "taunting, a person hearing it far",
                vec![(2, "taunt_soundtime", V::At(-0.1)), (4, "client_flags", V::F(32.0)), (4, "cvar_cl_voice_directional", V::F(0.0))],
                Call::OnSelf("player_think", 2),
            ),
            ("taunting off", vec![(2, "taunt_soundtime", V::At(-0.1)), (0, "sv_autotaunt", V::F(0.0))], Call::OnSelf("player_think", 2)),
            ("taunting later", vec![(2, "taunt_soundtime", V::At(1.0)), (0, "sv_autotaunt", V::F(1.0))], Call::OnSelf("player_think", 2)),
            ("no time passing", vec![(0, "frametime", V::F(0.0)), (2, "deadflag", V::F(0.0))], Call::OnSelf("player_think", 2)),
            ("no time passing, dead", vec![(0, "frametime", V::F(0.0)), (2, "deadflag", V::F(2.0))], Call::OnSelf("player_think", 2)),
            ("observer", vec![(2, "classname", V::Str("observer"))], Call::OnSelf("SV_PlayerPhysics", 2)),
            // The engine's call before a client's move (`PlayerPreThink`):
            // the hook and use buttons, the HUD's start time, the time
            // played, `spectatee_status` and whose think runs; the
            // spectator block last, as it may drop the client.
            ("buttons swapped for everyone", vec![(2, "classname", V::Str("player")), (0, "client_ability_hookuseswap", V::F(1.0)), (0, "g_buttons_hookuse_swap", V::F(1.0))], Call::OnSelf("PlayerPreThink", 2)),
            ("buttons swapped by ability", vec![(0, "g_buttons_hookuse_swap", V::F(0.0)), (2, "abilities", V::F(16777215.0))], Call::OnSelf("PlayerPreThink", 2)),
            ("buttons not swapped", vec![(2, "abilities", V::F(0.0))], Call::OnSelf("PlayerPreThink", 2)),
            ("warmup with an end", vec![(0, "client_ability_hookuseswap", V::F(0.0)), (0, "warmup_active", V::F(1.0)), (0, "warmup_end", V::F(30.0))], Call::OnSelf("PlayerPreThink", 2)),
            ("warmup without an end", vec![(0, "warmup_end", V::F(0.0))], Call::OnSelf("PlayerPreThink", 2)),
            ("zooming", vec![(0, "warmup_active", V::F(0.0)), (0, "score_leadlimit", V::F(7.0)), (2, "button4", V::F(1.0)), (2, "spectatee_status", V::F(1027.0)), (2, "play_time", V::F(3.0))], Call::OnSelf("PlayerPreThink", 2)),
            ("a dead player's time", vec![(2, "button4", V::F(0.0)), (2, "deadflag", V::F(2.0))], Call::OnSelf("PlayerPreThink", 2)),
            ("before the start", vec![(2, "deadflag", V::F(0.0)), (0, "map_starttime", V::F(1e9))], Call::OnSelf("PlayerPreThink", 2)),
            ("after the end", vec![(0, "map_starttime", V::F(0.0)), (0, "map_finished", V::F(1.0))], Call::OnSelf("PlayerPreThink", 2)),
            ("no time passing", vec![(0, "map_finished", V::F(0.0)), (0, "frametime", V::F(0.0)), (0, "warmup_active", V::F(1.0))], Call::OnSelf("PlayerPreThink", 2)),
            ("intermission", vec![(0, "warmup_active", V::F(0.0)), (0, "map_intermission_running", V::F(1.0))], Call::OnSelf("PlayerPreThink", 2)),
            ("an observer in a team", vec![(0, "map_intermission_running", V::F(0.0)), (3, "classname", V::Str("observer")), (3, "team", V::F(5.0)), (3, "spectatee_status", V::F(300.0))], Call::OnSelf("PlayerPreThink", 3)),
            ("a spectator", vec![(3, "classname", V::Str("spectator")), (3, "team", V::F(-1.0))], Call::OnSelf("PlayerPreThink", 3)),
            // An animation set and run on (`anim_set`, `anim_update`), on
            // player 2 itself.
            ("animation, a new one", vec![(2, "animstate_startframe", V::F(0.0)), (2, "animstate_numframes", V::F(1.0)), (2, "animstate_framerate", V::F(2.0)), (2, "frame", V::F(9.0))], Call::Args("anim_set", 2, &[[E2, 0.0, 0.0], [5.0, 4.0, 20.0], [1.0; 3], [0.0; 3], [0.0; 3]])),
            ("animation, the same one", vec![(2, "animstate_startframe", V::F(5.0)), (2, "animstate_numframes", V::F(4.0)), (2, "animstate_framerate", V::F(20.0)), (2, "frame", V::F(7.0))], Call::Args("anim_set", 2, &[[E2, 0.0, 0.0], [5.0, 4.0, 20.0], [0.0; 3], [1.0; 3], [0.0; 3]])),
            ("animation, the same one restarted", vec![(2, "animstate_startframe", V::F(5.0)), (2, "animstate_numframes", V::F(4.0)), (2, "animstate_framerate", V::F(20.0)), (2, "effects", V::F(0.0))], Call::Args("anim_set", 2, &[[E2, 0.0, 0.0], [5.0, 4.0, 20.0], [0.0; 3], [1.0; 3], [1.0; 3]])),
            ("animation, one frame restarted", vec![(2, "animstate_startframe", V::F(6.0)), (2, "animstate_numframes", V::F(1.0)), (2, "animstate_framerate", V::F(20.0)), (2, "effects", V::F(8.0))], Call::Args("anim_set", 2, &[[E2, 0.0, 0.0], [6.0, 1.0, 20.0], [1.0; 3], [0.0; 3], [1.0; 3]])),
            ("animation, one frame restarted again", vec![(2, "animstate_startframe", V::F(6.0)), (2, "animstate_numframes", V::F(1.0)), (2, "animstate_framerate", V::F(20.0)), (2, "effects", V::F(1048584.0))], Call::Args("anim_set", 2, &[[E2, 0.0, 0.0], [6.0, 1.0, 20.0], [1.0; 3], [0.0; 3], [1.0; 3]])),
            ("animation, one frame, a negative restart", vec![(2, "animstate_startframe", V::F(6.0)), (2, "animstate_numframes", V::F(1.0)), (2, "animstate_framerate", V::F(20.0)), (2, "effects", V::F(8.0))], Call::Args("anim_set", 2, &[[E2, 0.0, 0.0], [6.0, 1.0, 20.0], [1.0; 3], [0.0; 3], [-1.0; 3]])),
            ("animation, no frame rate", vec![(2, "animstate_startframe", V::F(1.0)), (2, "animstate_numframes", V::F(1.0)), (2, "animstate_framerate", V::F(1.0))], Call::Args("anim_set", 2, &[[E2, 0.0, 0.0], [0.0, 3.0, 0.0], [0.0; 3], [0.0; 3], [0.0; 3]])),
            ("animation run, running", vec![(2, "animstate_startframe", V::F(2.0)), (2, "animstate_numframes", V::F(20.0)), (2, "animstate_framerate", V::F(10.0)), (2, "animstate_starttime", V::At(-0.5)), (2, "animstate_endtime", V::At(1.0)), (2, "animstate_override", V::F(1.0))], Call::Args("anim_update", 2, &[[E2, 0.0, 0.0]])),
            ("animation run, looping again", vec![(2, "animstate_endtime", V::At(-0.1)), (2, "animstate_looping", V::F(1.0)), (2, "animstate_override", V::F(1.0))], Call::Args("anim_update", 2, &[[E2, 0.0, 0.0]])),
            ("animation run, over", vec![(2, "animstate_endtime", V::At(-0.1)), (2, "animstate_looping", V::F(0.0)), (2, "animstate_override", V::F(1.0))], Call::Args("anim_update", 2, &[[E2, 0.0, 0.0]])),
            ("animation run, past its last frame", vec![(2, "animstate_startframe", V::F(2.0)), (2, "animstate_numframes", V::F(3.0)), (2, "animstate_framerate", V::F(10.0)), (2, "animstate_starttime", V::At(-10.0)), (2, "animstate_endtime", V::At(5.0))], Call::Args("anim_update", 2, &[[E2, 0.0, 0.0]])),
            ("animation run, not started", vec![(2, "animstate_starttime", V::At(2.0)), (2, "animstate_endtime", V::At(5.0))], Call::Args("anim_update", 2, &[[E2, 0.0, 0.0]])),
            ("animation run, no frame rate", vec![(2, "animstate_startframe", V::F(2.0)), (2, "animstate_numframes", V::F(3.0)), (2, "animstate_framerate", V::F(0.0)), (2, "animstate_endtime", V::At(-0.1)), (2, "animstate_looping", V::F(1.0))], Call::Args("anim_update", 2, &[[E2, 0.0, 0.0]])),
            // A body's animation each frame (`player_body_animation`).
            ("body animation, jumping", vec![(2, "flags", V::F(0.0)), (2, "crouch", V::F(0.0))], Call::OnSelf("player_body_animation", 2)),
            ("body animation, jumping crouched", vec![(2, "flags", V::F(0.0)), (2, "crouch", V::F(1.0))], Call::OnSelf("player_body_animation", 2)),
            ("body animation, crouching still", vec![(2, "flags", V::F(512.0)), (2, "movement_x", V::F(0.0)), (2, "movement_y", V::F(0.0))], Call::OnSelf("player_body_animation", 2)),
            ("body animation, crouching on", vec![(2, "movement_x", V::F(4.0)), (2, "movement_y", V::F(3.0))], Call::OnSelf("player_body_animation", 2)),
            ("body animation, standing", vec![(2, "crouch", V::F(0.0)), (2, "movement_x", V::F(4.0)), (2, "movement_y", V::F(2.0))], Call::OnSelf("player_body_animation", 2)),
            ("body animation, running", vec![(2, "movement_x", V::F(320.0)), (2, "movement_y", V::F(0.0))], Call::OnSelf("player_body_animation", 2)),
            ("body animation, running back", vec![(2, "movement_x", V::F(-320.0))], Call::OnSelf("player_body_animation", 2)),
            ("body animation, strafing right", vec![(2, "movement_x", V::F(0.0)), (2, "movement_y", V::F(320.0))], Call::OnSelf("player_body_animation", 2)),
            ("body animation, strafing left", vec![(2, "movement_y", V::F(-320.0))], Call::OnSelf("player_body_animation", 2)),
            ("body animation, forward left", vec![(2, "movement_x", V::F(320.0))], Call::OnSelf("player_body_animation", 2)),
            ("body animation, forward right", vec![(2, "movement_y", V::F(320.0))], Call::OnSelf("player_body_animation", 2)),
            ("body animation, back right", vec![(2, "movement_x", V::F(-320.0))], Call::OnSelf("player_body_animation", 2)),
            ("body animation, back left", vec![(2, "movement_y", V::F(-320.0))], Call::OnSelf("player_body_animation", 2)),
            ("body animation, moving up only", vec![(2, "movement_x", V::F(-0.0)), (2, "movement_y", V::F(-0.0)), (2, "movement_z", V::F(400.0))], Call::OnSelf("player_body_animation", 2)),
            ("body animation, a body dead", vec![(2, "deadflag", V::F(2.0)), (2, "movement_x", V::F(320.0))], Call::OnSelf("player_body_animation", 2)),
            // Ammunition checks (`weapon_ammo_check_secondary`).
            ("ammo for the laser", vec![(2, "health", V::F(150.0)), (2, "ammo_shells", V::F(1.0)), (2, "ammo_nails", V::F(0.0)), (2, "ammo_rockets", V::F(3.0)), (2, "ammo_cells", V::F(2.0))], Call::Args("weapon_ammo_check_secondary", 2, &[[1.0; 3], [0.0; 3]])),
            ("ammo for the laser, secondary", vec![], Call::Args("weapon_ammo_check_secondary", 2, &[[1.0; 3], [1.0; 3]])),
            ("ammo for the shotgun", vec![], Call::Args("weapon_ammo_check_secondary", 2, &[[2.0; 3], [0.0; 3]])),
            ("ammo for the shotgun, secondary", vec![], Call::Args("weapon_ammo_check_secondary", 2, &[[2.0; 3], [1.0; 3]])),
            ("ammo for the machine gun", vec![], Call::Args("weapon_ammo_check_secondary", 2, &[[3.0; 3], [0.0; 3]])),
            ("ammo for the machine gun, secondary", vec![], Call::Args("weapon_ammo_check_secondary", 2, &[[3.0; 3], [1.0; 3]])),
            ("ammo for the grenades", vec![], Call::Args("weapon_ammo_check_secondary", 2, &[[4.0; 3], [0.0; 3]])),
            ("ammo for the grenades, secondary", vec![], Call::Args("weapon_ammo_check_secondary", 2, &[[4.0; 3], [1.0; 3]])),
            ("ammo for the electro", vec![], Call::Args("weapon_ammo_check_secondary", 2, &[[5.0; 3], [0.0; 3]])),
            ("ammo for the electro, secondary", vec![], Call::Args("weapon_ammo_check_secondary", 2, &[[5.0; 3], [1.0; 3]])),
            ("ammo for the rifle", vec![], Call::Args("weapon_ammo_check_secondary", 2, &[[9.0; 3], [0.0; 3]])),
            ("ammo for the rifle, secondary", vec![], Call::Args("weapon_ammo_check_secondary", 2, &[[9.0; 3], [1.0; 3]])),
            ("ammo for the an extra weapon", vec![], Call::Args("weapon_ammo_check_secondary", 2, &[[25.0; 3], [0.0; 3]])),
            ("ammo for the an extra weapon, secondary", vec![], Call::Args("weapon_ammo_check_secondary", 2, &[[25.0; 3], [1.0; 3]])),
            ("ammo for the none", vec![], Call::Args("weapon_ammo_check_secondary", 2, &[[0.0; 3], [0.0; 3]])),
            ("ammo for the none, secondary", vec![], Call::Args("weapon_ammo_check_secondary", 2, &[[0.0; 3], [1.0; 3]])),
            ("ammo for the past the last", vec![], Call::Args("weapon_ammo_check_secondary", 2, &[[45.0; 3], [0.0; 3]])),
            ("ammo for the past the last, secondary", vec![], Call::Args("weapon_ammo_check_secondary", 2, &[[45.0; 3], [1.0; 3]])),
            ("ammo for the shotgun, none left", vec![(2, "ammo_shells", V::F(0.0)), (2, "ammo_nails", V::F(0.0)), (2, "ammo_rockets", V::F(0.0)), (2, "ammo_cells", V::F(0.0))], Call::Args("weapon_ammo_check_secondary", 2, &[[2.0; 3], [1.0; 3]])),
            ("ammo for the machine gun, none left", vec![(2, "ammo_shells", V::F(0.0)), (2, "ammo_nails", V::F(0.0)), (2, "ammo_rockets", V::F(0.0)), (2, "ammo_cells", V::F(0.0))], Call::Args("weapon_ammo_check_secondary", 2, &[[3.0; 3], [1.0; 3]])),
            ("ammo for the grenades, none left", vec![(2, "ammo_shells", V::F(0.0)), (2, "ammo_nails", V::F(0.0)), (2, "ammo_rockets", V::F(0.0)), (2, "ammo_cells", V::F(0.0))], Call::Args("weapon_ammo_check_secondary", 2, &[[4.0; 3], [1.0; 3]])),
            ("ammo for the electro, none left", vec![(2, "ammo_shells", V::F(0.0)), (2, "ammo_nails", V::F(0.0)), (2, "ammo_rockets", V::F(0.0)), (2, "ammo_cells", V::F(0.0))], Call::Args("weapon_ammo_check_secondary", 2, &[[5.0; 3], [1.0; 3]])),
            ("ammo for the shotgun, plenty", vec![(2, "ammo_shells", V::F(100.0)), (2, "ammo_nails", V::F(100.0)), (2, "ammo_rockets", V::F(100.0)), (2, "ammo_cells", V::F(100.0))], Call::Args("weapon_ammo_check_secondary", 2, &[[2.0; 3], [1.0; 3]])),
            ("ammo for the machine gun, plenty", vec![(2, "ammo_shells", V::F(100.0)), (2, "ammo_nails", V::F(100.0)), (2, "ammo_rockets", V::F(100.0)), (2, "ammo_cells", V::F(100.0))], Call::Args("weapon_ammo_check_secondary", 2, &[[3.0; 3], [1.0; 3]])),
            ("ammo for the grenades, plenty", vec![(2, "ammo_shells", V::F(100.0)), (2, "ammo_nails", V::F(100.0)), (2, "ammo_rockets", V::F(100.0)), (2, "ammo_cells", V::F(100.0))], Call::Args("weapon_ammo_check_secondary", 2, &[[4.0; 3], [1.0; 3]])),
            ("ammo for the electro, plenty", vec![(2, "ammo_shells", V::F(100.0)), (2, "ammo_nails", V::F(100.0)), (2, "ammo_rockets", V::F(100.0)), (2, "ammo_cells", V::F(100.0))], Call::Args("weapon_ammo_check_secondary", 2, &[[5.0; 3], [1.0; 3]])),
            ("impulse, none", vec![(2, "impulse", V::F(0.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, a group", vec![(2, "impulse", V::F(3.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, the next", vec![(2, "impulse", V::F(10.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, the last", vec![(2, "impulse", V::F(11.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, the previous", vec![(2, "impulse", V::F(12.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, the best", vec![(2, "impulse", V::F(13.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, the group cycle", vec![(2, "impulse", V::F(14.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, the next by group", vec![(2, "impulse", V::F(15.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, the previous by group", vec![(2, "impulse", V::F(16.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, the next of ammo", vec![(2, "impulse", V::F(18.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, the previous of ammo", vec![(2, "impulse", V::F(19.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, a reload", vec![(2, "impulse", V::F(20.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, a fraction", vec![(2, "impulse", V::F(10.5))], Call::OnSelf("player_impulse", 2)),
            ("impulse, a priority cycle", vec![(2, "impulse", V::F(205.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, the best by priority", vec![(2, "impulse", V::F(210.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, a weapon by number", vec![(2, "impulse", V::F(235.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, a marker", vec![(2, "impulse", V::F(35.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, paused", vec![(2, "impulse", V::F(12.0)), (0, "timeout_status", V::F(2.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, dead", vec![(2, "impulse", V::F(12.0)), (0, "timeout_status", V::F(0.0)), (2, "deadflag", V::F(1.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, dead, a priority", vec![(2, "impulse", V::F(205.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, dead, a number", vec![(2, "impulse", V::F(235.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, dead, a group", vec![(2, "impulse", V::F(4.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, alive again", vec![(2, "impulse", V::F(4.0)), (2, "deadflag", V::F(0.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, the map over", vec![(2, "impulse", V::F(10.0)), (0, "map_finished", V::F(1.0))], Call::OnSelf("player_impulse", 2)),
            ("impulse, the map back", vec![(0, "map_finished", V::F(0.0)), (2, "impulse", V::F(0.0))], Call::OnSelf("player_impulse", 2)),
            ("fire on a dead player", vec![(3, "deadflag", V::F(1.0))], Call::Args("fire_add_damage", 2, &[[E3, 0.0, 0.0], [E2, 0.0, 0.0], [30.0; 3], [3.0; 3], [10017.0; 3]])),
            ("fire set", vec![(3, "deadflag", V::F(0.0)), (3, "health", V::F(1000.0))], Call::Args("fire_add_damage", 2, &[[E3, 0.0, 0.0], [E2, 0.0, 0.0], [30.0; 3], [3.0; 3], [10017.0; 3]])),
            ("fire grown", vec![], Call::Args("fire_add_damage", 2, &[[E3, 0.0, 0.0], [E2, 0.0, 0.0], [90.0; 3], [2.0; 3], [10017.0; 3]])),
            ("fire grown longer", vec![], Call::Args("fire_add_damage", 2, &[[E3, 0.0, 0.0], [E2, 0.0, 0.0], [10.0; 3], [20.0; 3], [10017.0; 3]])),
            ("fire not grown", vec![], Call::Args("fire_add_damage", 2, &[[E3, 0.0, 0.0], [E2, 0.0, 0.0], [0.0; 3], [0.05; 3], [10017.0; 3]])),
            ("fire by another", vec![], Call::Args("fire_add_damage", 2, &[[E3, 0.0, 0.0], [E4, 0.0, 0.0], [400.0; 3], [2.0; 3], [10017.0; 3]])),
            ("fire applied", vec![], Call::Args("fire_apply_damage", 2, &[[E3, 0.0, 0.0]])),
            ("fire applied again", vec![], Call::Args("fire_apply_damage", 2, &[[E3, 0.0, 0.0]])),
            ("fire applied, independent", vec![(3, "clipgroup", V::F(1337.0))], Call::Args("fire_apply_damage", 2, &[[E3, 0.0, 0.0]])),
            ("fire moved", vec![(3, "clipgroup", V::F(0.0)), (4, "health", V::F(1000.0))], Call::Args("fire_move", 2, &[[E3, 0.0, 0.0], [E4, 0.0, 0.0]])),
            ("fire moved, none left", vec![], Call::Args("fire_move", 2, &[[E3, 0.0, 0.0], [E4, 0.0, 0.0]])),
            ("fire put out by water", vec![(4, "waterlevel", V::F(2.0)), (4, "watertype", V::F(-3.0))], Call::Args("fire_apply_damage", 2, &[[E4, 0.0, 0.0]])),
            ("fire not burning", vec![(4, "waterlevel", V::F(0.0)), (4, "watertype", V::F(-1.0))], Call::Args("fire_apply_damage", 2, &[[E4, 0.0, 0.0]])),
            ("inflictor set up, none wanted", vec![(0, "g_player_damage_screen_effects", V::F(0.0)), (2, "client_flags", V::F(0.0))], Call::OnSelf("player_dmg_inflictor_setup", 2)),
            ("inflictor set up, wanted", vec![(2, "client_flags", V::F(4.0))], Call::OnSelf("player_dmg_inflictor_setup", 2)),
            ("inflictor set up, wanted again", vec![], Call::OnSelf("player_dmg_inflictor_setup", 2)),
            ("inflictor set up, another's", vec![(2, "dmg_inflictor", V::Ent(3))], Call::OnSelf("player_dmg_inflictor_setup", 2)),
            ("inflictor set up, dropped", vec![(2, "client_flags", V::F(0.0))], Call::OnSelf("player_dmg_inflictor_setup", 2)),
            ("inflictor set up, a wrong one dropped", vec![(2, "dmg_inflictor", V::Ent(3))], Call::OnSelf("player_dmg_inflictor_setup", 2)),
            ("inflictor fixed", vec![(2, "dmg_inflictor", V::Ent(3))], Call::OnSelf("player_dmg_inflictor_fix", 2)),
            ("inflictor fixed again", vec![], Call::OnSelf("player_dmg_inflictor_fix", 2)),
            ("corpse animated", vec![(3, "frame", V::F(1.0)), (3, "dead_frame", V::F(2.0)), (3, "animstate_endtime", V::At(5.0))], Call::OnSelf("player_corpse_think", 3)),
            ("corpse still", vec![(3, "animstate_endtime", V::At(-1.0))], Call::OnSelf("player_corpse_think", 3)),
            ("corpse waiting", vec![(3, "frame", V::F(2.0)), (3, "fade_time", V::At(5.0))], Call::OnSelf("player_corpse_think", 3)),
            ("spectator impulse, faster", vec![(2, "impulse", V::F(10.0)), (2, "spectatorspeed", V::F(4.8))], Call::OnSelf("spectator_impulse", 2)),
            ("spectator impulse, reset", vec![(2, "impulse", V::F(11.0))], Call::OnSelf("spectator_impulse", 2)),
            ("spectator impulse, slower", vec![(2, "impulse", V::F(19.0))], Call::OnSelf("spectator_impulse", 2)),
            ("spectator impulse, a number", vec![(2, "impulse", V::F(7.5))], Call::OnSelf("spectator_impulse", 2)),
            ("spectator impulse, none", vec![(2, "impulse", V::F(13.0))], Call::OnSelf("spectator_impulse", 2)),
            ("spectator impulse, past 19", vec![(2, "impulse", V::F(30.0)), (2, "spectatorspeed", V::F(1.0))], Call::OnSelf("spectator_impulse", 2)),
            ("teams counted", vec![(0, "team1", V::F(0.0)), (0, "team2", V::F(0.0)), (0, "team3", V::F(-1.0)), (0, "team4", V::F(-1.0)), (0, "team1_bots", V::F(0.0)), (0, "team2_bots", V::F(0.0))], Call::Args("team_teams_count", 2, &[[0.0; 3]])),
            ("teams counted, one ignored", vec![], Call::Args("team_teams_count", 2, &[[E2, 0.0, 0.0]])),
            ("teams counted, by rank", vec![(0, "g_balance_teams_use_rank", V::F(1.0)), (0, "rank_available", V::F(1.0)), (0, "g_balance_teams_use_rank_compress", V::F(0.5))], Call::Args("team_teams_count", 2, &[[0.0; 3]])),
            ("teams counted, back", vec![(0, "g_balance_teams_use_rank", V::F(0.0)), (0, "rank_available", V::F(0.0))], Call::Args("team_teams_count", 2, &[[0.0; 3]])),
            ("timeout, in warmup", vec![(0, "warmup_active", V::F(1.0)), (0, "g_warmup_allow_timeout", V::F(0.0))], Call::OnSelf("timeout_evaluate_timeout", 2)),
            // `map_starttime` is left alone: a start ahead of the time
            // restarts the match.
            ("timeout, no calls left", vec![(0, "warmup_active", V::F(0.0)), (2, "allowedTimeouts", V::F(0.0))], Call::OnSelf("timeout_evaluate_timeout", 2)),
            ("timeout, called", vec![(2, "allowedTimeouts", V::F(2.0))], Call::OnSelf("timeout_evaluate_timeout", 2)),
            ("timeout, about to start", vec![], Call::OnSelf("timeout_evaluate_timeout", 2)),
            ("timeout, called again", vec![(0, "timeout_status", V::F(2.0))], Call::OnSelf("timeout_evaluate_timeout", 2)),
            // The timeout entity removes itself at its next frame.
            ("timeout, back", vec![(0, "timeout_status", V::F(0.0)), (0, "timeout_remaining_time", V::F(0.0)), (2, "impulse", V::F(0.0))], Call::OnSelf("spectator_impulse", 2)),
            ("kill, counted down", vec![(0, "g_balance_kill_delay", V::F(2.5)), (3, "deadflag", V::F(0.0)), (3, "health", V::F(100.0)), (3, "lip", V::F(4.0))], Call::Args("client_team_change_kill", 3, &[[0.0; 3]])),
            ("kill, to a team", vec![], Call::Args("client_team_change_kill", 3, &[[5.0; 3]])),
            ("kill, to any team", vec![], Call::Args("client_team_change_kill", 3, &[[-1.0; 3]])),
            ("kill, a suicide again", vec![], Call::Args("client_team_change_kill", 3, &[[0.0; 3]])),
            ("kill, at once", vec![(0, "g_balance_kill_delay", V::F(0.0)), (4, "deadflag", V::F(0.0))], Call::Args("client_team_change_kill", 4, &[[0.0; 3]])),
            ("weapon thrown, none held", vec![(2, "weapon", V::F(0.0))], Call::Args("weapon_throw", 2, &[[0.0, 0.0, 100.0], [1.0; 3]])),
            ("weapon thrown, kept by weapon stay", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(7.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (0, "g_weapon_stay", V::F(1.0))], Call::Args("weapon_throw", 2, &[[0.0, 0.0, 100.0], [1.0; 3]])),
            ("weapon thrown", vec![(0, "g_weapon_stay", V::F(0.0)), (2, "ammo_shells", V::F(30.0))], Call::Args("weapon_throw", 2, &[[0.0, 50.0, 100.0], [1.0; 3]])),
            ("weapon thrown, without its ammunition", vec![(2, "weapon", V::F(3.0)), (2, "switchweapon", V::F(3.0))], Call::Args("weapon_throw", 2, &[[50.0, 0.0, 100.0], [0.0; 3]])),
            ("weapon thrown, one not held", vec![(2, "weapons", V::F(0.0)), (2, "weapon", V::F(2.0))], Call::Args("weapon_throw", 2, &[[0.0, 0.0, 100.0], [1.0; 3]])),
            ("weapon thrown, no drops", vec![(2, "weapons", V::F(7.0)), (0, "g_pickup_nodrop", V::F(1.0))], Call::Args("weapon_throw", 2, &[[0.0, 0.0, 100.0], [1.0; 3]])),
            ("weapon drop required, no limit", vec![(0, "g_pickup_nodrop", V::F(0.0)), (0, "g_pickup_weapons_max", V::F(0.0))], Call::Args("item_drop_required", 2, &[[E2, 0.0, 0.0]])),
            ("weapon drop required, under the limit", vec![(0, "g_pickup_weapons_max", V::F(5.0))], Call::Args("item_drop_required", 2, &[[E2, 0.0, 0.0]])),
            ("weapon drop required, at the limit", vec![(0, "g_pickup_weapons_max", V::F(1.0))], Call::Args("item_drop_required", 2, &[[E2, 0.0, 0.0]])),
            ("weapon drop required, back", vec![(0, "g_pickup_weapons_max", V::F(0.0))], Call::Args("item_drop_required", 2, &[[E2, 0.0, 0.0]])),
            ("spectators listed, to the player", vec![(3, "clientcamera", V::Ent(2)), (0, "other", V::Ent(2))], Call::OnSelf("player_info_spec_message", ENTCS | 2)),
            ("spectators listed, to a spectator", vec![(0, "other", V::Ent(3))], Call::OnSelf("player_info_spec_message", ENTCS | 2)),
            ("spectators listed, anonymous", vec![(3, "client_flags", V::F(256.0))], Call::OnSelf("player_info_spec_message", ENTCS | 2)),
            ("spectators listed, none", vec![(3, "client_flags", V::F(0.0)), (3, "clientcamera", V::Ent(3))], Call::OnSelf("player_info_spec_message", ENTCS | 2)),
            ("join allowed, no limit", vec![(0, "g_maxplayers", V::F(0.0))], Call::OnSelf("client_join_allowed", 2)),
            ("join allowed, under the limit", vec![(0, "g_maxplayers", V::F(8.0))], Call::OnSelf("client_join_allowed", 2)),
            ("join allowed, full", vec![(0, "g_maxplayers", V::F(1.0))], Call::OnSelf("client_join_allowed", 2)),
            ("join allowed, a saboteur", vec![(0, "g_maxplayers", V::F(0.0)), (0, "team_teams", V::F(2.0)), (2, "saboteur", V::F(2.0))], Call::OnSelf("client_join_allowed", 2)),
            ("join allowed, the map over", vec![(0, "team_teams", V::F(0.0)), (2, "saboteur", V::F(0.0)), (0, "map_finished", V::F(1.0))], Call::OnSelf("client_join_allowed", 2)),
            ("teams allowed, none", vec![(0, "map_finished", V::F(0.0))], Call::Args("team_teams_allowed", 2, &[[E2, 0.0, 0.0]])),
            ("teams allowed, two", vec![(0, "at1", V::F(1.0)), (0, "at2", V::F(1.0)), (0, "team_teams", V::F(2.0))], Call::Args("team_teams_allowed", 2, &[[E2, 0.0, 0.0]])),
            ("teams allowed, a stacker", vec![(2, "stacker", V::F(1.0)), (3, "stacker", V::F(1.0)), (3, "team", V::F(5.0))], Call::Args("team_teams_allowed", 2, &[[E2, 0.0, 0.0]])),
            ("teams allowed, bots against humans", vec![(0, "bot_vs_human", V::F(1.0))], Call::Args("team_teams_allowed", 2, &[[E2, 0.0, 0.0]])),
            ("teams allowed, humans against bots", vec![(0, "bot_vs_human", V::F(-1.0))], Call::Args("team_teams_allowed", 4, &[[E4, 0.0, 0.0]])),
            ("teams allowed, back", vec![(0, "bot_vs_human", V::F(0.0)), (0, "at1", V::F(0.0)), (0, "at2", V::F(0.0)), (0, "team_teams", V::F(0.0)), (2, "stacker", V::F(0.0)), (3, "stacker", V::F(0.0)), (3, "team", V::Copy(4))], Call::Args("team_teams_allowed", 2, &[[0.0; 3]])),
            ("team switch, no note", vec![(0, "team_note", V::F(0.0))], Call::Args("team_fast_switch_allowed", 2, &[[E2, 0.0, 0.0], [5.0; 3]])),
            ("timeout text, none", vec![(0, "timeout_status", V::F(0.0))], Call::Args("timeout_text", 2, &[[1.0; 3]])),
            ("timeout text, beginning", vec![(0, "timeout_status", V::F(1.0)), (0, "timeout_remaining_leadtime", V::F(3.0))], Call::Args("timeout_text", 2, &[[1.0; 3]])),
            ("timeout text, beginning now", vec![], Call::Args("timeout_text", 2, &[[0.0; 3]])),
            ("timeout text, ending", vec![(0, "timeout_status", V::F(2.0)), (0, "timeout_remaining_time", V::F(0.0))], Call::Args("timeout_text", 2, &[[2.0; 3]])),
            ("timeout text, ended", vec![], Call::Args("timeout_text", 2, &[[0.0; 3]])),
            ("timeout text, back", vec![(0, "timeout_status", V::F(0.0))], Call::Args("timeout_text", 2, &[[0.0; 3]])),
            ("observer frame, joining", vec![(2, "button2", V::F(1.0)), (2, "team", V::F(-1.0))], Call::OnSelf("spectator_observer_think", 2)),
            ("watching frame, itself", vec![(2, "button0", V::F(0.0)), (2, "clientcamera", V::Ent(2))], Call::OnSelf("spectator_player_think", 2)),
            ("watching frame, stopped", vec![(2, "clientcamera", V::Ent(3)), (2, "button2", V::F(1.0))], Call::OnSelf("spectator_player_think", 2)),
            ("watching frame, back", vec![(2, "button2", V::F(0.0)), (2, "clientcamera", V::Ent(2)), (2, "flags", V::Copy(3)), (2, "team", V::Copy(4))], Call::OnSelf("spectator_player_think", 2)),
            ("next team, red", vec![(0, "at1", V::F(1.0)), (0, "at2", V::F(1.0))], Call::Args("team_next", 2, &[[5.0; 3]])),
            ("next team, blue", vec![], Call::Args("team_next", 2, &[[14.0; 3]])),
            ("next team, yellow", vec![], Call::Args("team_next", 2, &[[13.0; 3]])),
            ("next team, none", vec![], Call::Args("team_next", 2, &[[0.0; 3]])),
            ("next team, alone", vec![(0, "at2", V::F(0.0))], Call::Args("team_next", 2, &[[5.0; 3]])),
            ("next team, back", vec![(0, "at1", V::F(0.0))], Call::Args("team_next", 2, &[[14.0; 3]])),
            ("ready counted, none", vec![], Call::OnSelf("ready_count", 2)),
            ("chat forbidden, no words", vec![(0, "g_chat_forbidden_words", V::Str(""))], Call::StrArgs("chat_message_forbidden", 2, &[[E2, 0.0, 0.0]], "^1Suicide in {1} seconds")),
            ("chat forbidden, a word", vec![(0, "g_chat_forbidden_words", V::Str("team"))], Call::StrArgs("chat_message_forbidden", 2, &[[E2, 0.0, 0.0]], "Changing team in {1} seconds")),
            ("chat forbidden, none said", vec![(0, "g_chat_forbidden_words", V::Str("player"))], Call::StrArgs("chat_message_forbidden", 2, &[[E2, 0.0, 0.0]], "Changing team in {1} seconds")),
            ("chat forbidden, back", vec![(0, "g_chat_forbidden_words", V::Str(""))], Call::StrArgs("chat_message_forbidden", 2, &[[E2, 0.0, 0.0]], "")),
            ("client muted, no patterns", vec![], Call::StrArgs("client_mute_ifneeded", 2, &[], "player")),
            ("obituary, a team change", vec![(3, "killcount", V::F(4.0))], Call::Args("player_obituary", 2, &[[E3, 0.0, 0.0], [E3, 0.0, 0.0], [E3, 0.0, 0.0], [10009.0, 0.0, 0.0]])),
            ("obituary, moved to another team", vec![], Call::Args("player_obituary", 2, &[[E3, 0.0, 0.0], [E3, 0.0, 0.0], [E3, 0.0, 0.0], [10010.0, 0.0, 0.0]])),
            ("obituary, grew old", vec![], Call::Args("player_obituary", 2, &[[E3, 0.0, 0.0], [E3, 0.0, 0.0], [E3, 0.0, 0.0], [10013.0, 0.0, 0.0]])),
            ("obituary, mirror damage", vec![], Call::Args("player_obituary", 2, &[[E3, 0.0, 0.0], [E3, 0.0, 0.0], [E3, 0.0, 0.0], [10014.0, 0.0, 0.0]])),
            ("obituary, burnt self", vec![], Call::Args("player_obituary", 2, &[[E3, 0.0, 0.0], [E3, 0.0, 0.0], [E3, 0.0, 0.0], [10017.0, 0.0, 0.0]])),
            ("obituary, own rocket", vec![(3, "killcount", V::F(3.0))], Call::Args("player_obituary", 2, &[[E3, 0.0, 0.0], [E3, 0.0, 0.0], [E3, 0.0, 0.0], [9.0, 0.0, 0.0]])),
            ("obituary, killed self", vec![], Call::Args("player_obituary", 2, &[[E3, 0.0, 0.0], [E3, 0.0, 0.0], [E3, 0.0, 0.0], [10006.0, 0.0, 0.0]])),
            ("obituary, first blood", vec![(0, "player_obituary_firstblood", V::F(0.0)), (0, "sv_announcer_extra_firstblood", V::Str("announcer/male/05kills.wav"))], Call::Args("player_obituary", 2, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [E3, 0.0, 0.0], [2.0, 0.0, 0.0]])),
            ("obituary, a spree ended", vec![(3, "killcount", V::F(5.0)), (2, "killcount", V::F(2.0)), (0, "sv_announcer_extra_doublekill", V::Str("announcer/male/impressive.wav")), (2, "lastfrag", V::At(-0.5)), (0, "sv_announcer_extra_doublekill_interval", V::F(2.0))], Call::Args("player_obituary", 2, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [E3, 0.0, 0.0], [10002.0, 0.0, 0.0]])),
            ("obituary, spawn shielded", vec![(0, "g_spawnfrags", V::F(1.0)), (3, "spawnshieldtime", V::At(5.0))], Call::Args("player_obituary", 2, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [E3, 0.0, 0.0], [10004.0, 0.0, 0.0]])),
            ("obituary, pushed", vec![(0, "g_spawnfrags", V::F(0.0)), (0, "sv_announcer_extra_pushfrag", V::Str("announcer/male/airshot.wav"))], Call::Args("player_obituary", 2, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [E3, 0.0, 0.0], [10000.0, 0.0, 0.0]])),
            ("obituary, pushed into a trigger", vec![(4, "message2", V::Str("got hit in the head by #"))], Call::Args("player_obituary", 2, &[[E2, 0.0, 0.0], [E4, 0.0, 0.0], [E3, 0.0, 0.0], [10003.0, 0.0, 0.0]])),
            ("obituary, trigger without #", vec![(4, "message2", V::Str("was butchered by"))], Call::Args("player_obituary", 2, &[[E2, 0.0, 0.0], [E4, 0.0, 0.0], [E3, 0.0, 0.0], [10003.0, 0.0, 0.0]])),
            ("obituary, slimed and burnt", vec![(0, "sv_announcer_extra_pushfrag", V::Str(""))], Call::Args("player_obituary", 2, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [E3, 0.0, 0.0], [10005.0, 0.0, 0.0]])),
            ("obituary, burnt by", vec![], Call::Args("player_obituary", 2, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [E3, 0.0, 0.0], [10017.0, 0.0, 0.0]])),
            ("obituary, plain frag", vec![], Call::Args("player_obituary", 2, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [E3, 0.0, 0.0], [10011.0, 0.0, 0.0]])),
            ("obituary, a team kill", vec![(0, "team_teams", V::F(2.0)), (2, "team", V::F(5.0)), (3, "team", V::F(5.0)), (2, "killcount", V::F(3.0)), (3, "killcount", V::F(3.0))], Call::Args("player_obituary", 2, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [E3, 0.0, 0.0], [2.0, 0.0, 0.0]])),
            ("obituary, by the world", vec![(0, "team_teams", V::F(0.0)), (3, "killcount", V::F(3.0))], Call::Args("player_obituary", 2, &[[0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [E3, 0.0, 0.0], [10004.0, 0.0, 0.0]])),
            ("obituary, a trigger's message", vec![(4, "message", V::Str("was squished"))], Call::Args("player_obituary", 2, &[[0.0, 0.0, 0.0], [E4, 0.0, 0.0], [E3, 0.0, 0.0], [10003.0, 0.0, 0.0]])),
            ("obituary, world fall and drown", vec![], Call::Args("player_obituary", 2, &[[0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [E3, 0.0, 0.0], [10000.0, 0.0, 0.0]])),
            ("obituary, world died", vec![(0, "g_player_obituary", V::F(1.0)), (0, "sv_notification_type", V::F(1.0))], Call::Args("player_obituary", 2, &[[0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [E3, 0.0, 0.0], [10099.0, 0.0, 0.0]])),
            ("obituary, notified", vec![(0, "sv_notification_type", V::F(0.0))], Call::Args("player_obituary", 2, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [E3, 0.0, 0.0], [2.0, 0.0, 0.0]])),
            ("shotgun secondary", vec![(2, "ammo_shells", V::F(10.0)), (0, "g_balance_shotgun_secondary_bullets", V::F(3.0))], Call::OnSelf("weapon_shotgun_attack2", 2)),
            ("shotgun secondary, no shells", vec![(2, "ammo_shells", V::F(0.0))], Call::OnSelf("weapon_shotgun_attack2", 2)),
            ("shotgun secondary, an empty magazine", vec![(2, "ammo_shells", V::F(10.0)), (0, "g_balance_shotgun_magazinecapacity", V::F(2.0)), (2, "sg_ammoclip", V::F(0.0))], Call::OnSelf("weapon_shotgun_attack2", 2)),
            ("shotgun secondary, from the magazine", vec![(2, "sg_ammoclip", V::F(2.0))], Call::OnSelf("weapon_shotgun_attack2", 2)),
            ("shotgun secondary, unlimited", vec![(0, "g_balance_shotgun_magazinecapacity", V::F(0.0)), (2, "ammo_shells", V::F(0.0)), (2, "items", V::F(1.0))], Call::OnSelf("weapon_shotgun_attack2", 2)),
            // `weapon_clip_reload` through the shotgun's reload.
            ("magazine reloaded", vec![(0, "g_balance_shotgun_magazinecapacity", V::F(4.0)), (2, "ammoclipmax", V::F(4.0)), (2, "sg_ammoclip", V::F(1.0)), (2, "ammo_shells", V::F(10.0)), (2, "items", V::F(0.0))], Call::OnSelf("weapon_shotgun_reload", 2)),
            ("magazine already reloading", vec![(2, "sg_ammoclip", V::F(1.0))], Call::OnSelf("weapon_shotgun_reload", 2)),
            ("magazine full", vec![(2, "sg_ammoclip", V::F(4.0))], Call::OnSelf("weapon_shotgun_reload", 2)),
            ("magazine, no shells", vec![(2, "sg_ammoclip", V::F(0.0)), (2, "ammo_shells", V::F(0.0)), (0, "g_weapon_switch_to_empty", V::F(0.0))], Call::OnSelf("weapon_shotgun_reload", 2)),
            ("magazine, no shells kept", vec![(2, "sg_ammoclip", V::F(0.0)), (0, "g_weapon_switch_to_empty", V::F(1.0))], Call::OnSelf("weapon_shotgun_reload", 2)),
            ("magazine, unlimited", vec![(0, "g_weapon_switch_to_empty", V::F(0.0)), (2, "items", V::F(1.0)), (2, "sg_ammoclip", V::F(0.0))], Call::OnSelf("weapon_shotgun_reload", 2)),
            // The reload's end: the whole magazine, then a shell at a
            // time, stopped by a held button or a full magazine.
            ("magazine ready, whole", vec![(2, "sg_ammoclip", V::F(0.0)), (0, "g_balance_shotgun_reloadtime_shell", V::F(0.0))], Call::OnSelf("weapon_shotgun_reloadandready", 2)),
            ("magazine ready, a shell", vec![(0, "g_balance_shotgun_reloadtime_shell", V::F(0.25)), (2, "sg_ammoclip", V::F(1.0)), (2, "button0", V::F(0.0)), (2, "button3", V::F(0.0))], Call::OnSelf("weapon_shotgun_reloadandready", 2)),
            ("magazine ready, a shell, held", vec![(2, "button0", V::F(1.0))], Call::OnSelf("weapon_shotgun_reloadandready", 2)),
            ("magazine ready, a shell, full", vec![(2, "button0", V::F(0.0)), (2, "sg_ammoclip", V::F(3.0))], Call::OnSelf("weapon_shotgun_reloadandready", 2)),
            ("magazine ready, a shell, an empty one", vec![(2, "sg_ammoclip", V::F(-1.0))], Call::OnSelf("weapon_shotgun_reloadandready", 2)),
            ("magazine ready, back", vec![(0, "g_balance_shotgun_reloadtime_shell", V::F(0.0))], Call::OnSelf("weapon_shotgun_reloadandready", 2)),
            ("magazine back", vec![(0, "g_balance_shotgun_magazinecapacity", V::F(0.0)), (2, "items", V::F(0.0)), (2, "ammo_shells", V::F(20.0))], Call::OnSelf("weapon_shotgun_reload", 2)),
            ("uzi sustained, held", vec![(2, "weapon", V::F(3.0)), (2, "switchweapon", V::F(3.0)), (2, "button0", V::F(1.0)), (2, "ammo_nails", V::F(50.0)), (2, "items", V::F(0.0)), (2, "bulletcounter", V::F(1.0))], Call::OnSelf("weapon_uzi_fire1_02", 2)),
            ("uzi sustained, released", vec![(2, "button0", V::F(0.0))], Call::OnSelf("weapon_uzi_fire1_02", 2)),
            ("uzi sustained, out of nails", vec![(2, "button0", V::F(1.0)), (2, "ammo_nails", V::F(0.0))], Call::OnSelf("weapon_uzi_fire1_02", 2)),
            ("uzi sustained, unlimited", vec![(2, "weapon", V::F(3.0)), (2, "switchweapon", V::F(3.0)), (2, "items", V::F(1.0))], Call::OnSelf("weapon_uzi_fire1_02", 2)),
            ("uzi sustained, empty magazine", vec![(0, "g_balance_uzi_magazinecapacity", V::F(30.0)), (2, "uzi_ammoclip", V::F(0.0))], Call::OnSelf("weapon_uzi_fire1_02", 2)),
            ("uzi sustained, switching", vec![(0, "g_balance_uzi_magazinecapacity", V::F(0.0)), (2, "switchweapon", V::F(2.0)), (2, "items", V::F(0.0)), (2, "button0", V::F(0.0))], Call::OnSelf("weapon_uzi_fire1_02", 2)),
            ("uzi sustained, back", vec![(2, "switchweapon", V::F(3.0))], Call::OnSelf("weapon_uzi_fire1_02", 2)),
            ("nex whoosh, through the map", vec![], Call::Args("weapon_nex_whoosh", 2, &[[-4000.0, -4000.0, -4000.0], [4000.0, 4000.0, 4000.0]])),
            ("nex whoosh, a short beam", vec![], Call::Args("weapon_nex_whoosh", 3, &[[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]])),
            ("nex whoosh, no length", vec![], Call::Args("weapon_nex_whoosh", 2, &[[10.0, 20.0, 30.0], [10.0, 20.0, 30.0]])),
            ("team change, the same", vec![(0, "team_teams", V::F(2.0)), (3, "team", V::F(5.0))], Call::Args("client_team_change", 3, &[[5.0, 0.0, 0.0]])),
            ("team change, the smallest kept", vec![(0, "team1", V::F(1.0)), (0, "team2", V::F(1.0))], Call::Args("client_team_change", 3, &[[-1.0, 0.0, 0.0]])),
            ("team change, none yet", vec![(3, "team", V::F(-1.0)), (0, "team1", V::F(0.0)), (0, "team2", V::F(0.0))], Call::Args("client_team_change", 3, &[[-1.0, 0.0, 0.0]])),
            ("team change, joining", vec![(3, "team", V::F(0.0))], Call::Args("client_team_change", 3, &[[14.0, 0.0, 0.0]])),
            ("team change, back", vec![(0, "team_teams", V::F(0.0)), (3, "team", V::F(0.0))], Call::Args("client_team_change", 3, &[[0.0, 0.0, 0.0]])),
            ("animations copied", vec![(3, "akimbo_animation_shift", V::F(2.0))], Call::Args("player_body_animation_copy", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0]])),
            // The match restarts in these, then is left started again.
            ("rules, the countdown", vec![(0, "warmup_active", V::F(0.0)), (0, "map_starttime", V::At(3.02))], Call::OnSelf("world_check_rules", 2)),
            ("rules, the countdown in RM", vec![(0, "rm_active", V::F(1.0)), (0, "map_starttime", V::At(2.01))], Call::OnSelf("world_check_rules", 2)),
            ("rules, begin", vec![(0, "rm_active", V::F(0.0)), (0, "map_starttime", V::At(0.0))], Call::OnSelf("world_check_rules", 2)),
            ("rules, begin in RM", vec![(0, "rm_active", V::F(1.0)), (0, "map_starttime", V::At(0.0))], Call::OnSelf("world_check_rules", 2)),
            ("rules, a campaign", vec![(0, "rm_active", V::F(0.0)), (0, "g_campaign", V::F(1.0)), (0, "map_starttime", V::At(-100.0))], Call::OnSelf("world_check_rules", 2)),
            ("rules, warmup", vec![(0, "g_campaign", V::F(0.0)), (0, "warmup_active", V::F(1.0)), (0, "map_starttime", V::At(30.0))], Call::OnSelf("world_check_rules", 2)),
            ("rules, back", vec![(0, "warmup_active", V::F(0.0)), (0, "map_starttime", V::At(-100.0))], Call::OnSelf("world_check_rules", 2)),
            ("rules, 5 minutes far", vec![], Call::Args("world_check_5min_remaining", 2, &[[1.0e9, 0.0, 0.0]])),
            ("rules, 5 minutes left", vec![], Call::Args("world_check_5min_remaining", 2, &[[0.0, 0.0, 0.0]])),
            ("rules, 1 minute far", vec![], Call::Args("world_check_1min_remaining", 2, &[[1.0e9, 0.0, 0.0]])),
            ("rules, 1 minute left", vec![], Call::Args("world_check_1min_remaining", 2, &[[0.0, 0.0, 0.0]])),
            // A trigger touched (player 3's body standing in for one, so
            // nothing fires: its brush is not touched): by a player, one
            // of its team or another, a body, facing its direction or
            // away, the player-only and no-creature-only flags.
            // The effect and special brushes of `server/func.qc`, each on
            // a new entity (`NEWEST`), the first teleporter's brush model
            // (`*1`) where one is needed (the teleporter's own `model` is
            // cleared by `trigger_init`); all at once.
            ("func, stardust: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, stardust, at once", vec![], Call::OnSelf("spawnfunc_func_stardust", NEWEST)),
            ("func, particles: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, particles, at once", vec![(NEWEST, "mdl", V::Str("TE_SPARK")), (NEWEST, "atten", V::F(-1.0)), (NEWEST, "bgmscriptsustain", V::F(-2.0)), (NEWEST, "mins_x", V::F(-8.0)), (NEWEST, "maxs_z", V::F(16.0))], Call::OnSelf("spawnfunc_func_pointparticles", NEWEST)),
            ("func, particles sent 0, at once", vec![], Call::Args("func_pointparticles_send", NEWEST, &[[E2, 0.0, 0.0], [15.0; 3]])),
            ("func, particles sent 1, at once", vec![(NEWEST, "bgmscriptsustain", V::F(0.5)), (NEWEST, "state", V::F(0.0)), (NEWEST, "velocity_x", V::F(30.0)), (NEWEST, "waterlevel", V::F(0.5)), (NEWEST, "bgmscript", V::Str("player")), (NEWEST, "bgmscriptattack", V::F(0.3))], Call::Args("func_pointparticles_send", NEWEST, &[[E2, 0.0, 0.0], [31.0; 3]])),
            ("func, particles sent 2, at once", vec![(NEWEST, "model", V::Str("null")), (NEWEST, "count", V::F(1.0)), (NEWEST, "waterlevel", V::F(0.0)), (NEWEST, "velocity_x", V::F(0.0)), (NEWEST, "spawnflags", V::F(2.0))], Call::Args("func_pointparticles_send", NEWEST, &[[E2, 0.0, 0.0], [7.0; 3]])),
            ("func, particles sent 3, at once", vec![(NEWEST, "count", V::F(2.0)), (NEWEST, "mins_x", V::F(0.0)), (NEWEST, "maxs_z", V::F(0.0)), (NEWEST, "movedir_y", V::F(-1.0))], Call::Args("func_pointparticles_send", NEWEST, &[[E2, 0.0, 0.0], [1.0; 3]])),
            ("func, particles used, at once", vec![], Call::OnSelf("fucn_pointparticles_use", NEWEST)),
            ("func, particles used again, at once", vec![], Call::OnSelf("fucn_pointparticles_use", NEWEST)),
            ("func, particles reset, at once", vec![(NEWEST, "spawnflags", V::F(1.0))], Call::OnSelf("func_pointparticles_reset", NEWEST)),
            ("func, particles reset off, at once", vec![(NEWEST, "spawnflags", V::F(2.0))], Call::OnSelf("func_pointparticles_reset", NEWEST)),
            ("func, targeted particles: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, targeted particles, at once", vec![(NEWEST, "targetname", V::Str("player")), (NEWEST, "spawnflags", V::F(1.0)), (NEWEST, "cnt", V::F(3.0)), (NEWEST, "volume", V::F(0.5)), (NEWEST, "count", V::F(2.0)), (NEWEST, "impulse", V::F(4.0)), (NEWEST, "atten", V::F(2.0)), (NEWEST, "bgmscriptsustain", V::F(0.5))], Call::OnSelf("spawnfunc_func_pointparticles", NEWEST)),
            ("func, targeted particles off: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, targeted particles off, at once", vec![(NEWEST, "targetname", V::Str("player")), (NEWEST, "cnt", V::F(3.0))], Call::OnSelf("spawnfunc_func_pointparticles", NEWEST)),
            ("func, not targeted particles: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, not targeted particles, at once", vec![(NEWEST, "targetname", V::Str("player")), (NEWEST, "nottargeted", V::F(1.0)), (NEWEST, "cnt", V::F(3.0))], Call::OnSelf("spawnfunc_func_pointparticles", NEWEST)),
            ("func, sparks: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, sparks, at once", vec![(NEWEST, "wait", V::F(0.01))], Call::OnSelf("spawnfunc_func_sparks", NEWEST)),
            ("func, sparks set: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, sparks set, at once", vec![(NEWEST, "wait", V::F(0.5)), (NEWEST, "cnt", V::F(7.0))], Call::OnSelf("spawnfunc_func_sparks", NEWEST)),
            ("func, rain: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, rain, at once", vec![(NEWEST, "model", V::Str("*1"))], Call::OnSelf("spawnfunc_func_rain", NEWEST)),
            ("func, rain sent, at once", vec![], Call::Args("func_rainsnow_send", NEWEST, &[[E2, 0.0, 0.0], [1.0; 3]])),
            ("func, rain blown: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, rain blown, at once", vec![(NEWEST, "model", V::Str("*1")), (NEWEST, "velocity_x", V::F(40.0)), (NEWEST, "velocity_z", V::F(-500.0)), (NEWEST, "cnt", V::F(3.0)), (NEWEST, "count", V::F(1e9))], Call::OnSelf("spawnfunc_func_rain", NEWEST)),
            ("func, rain blown sent, at once", vec![], Call::Args("func_rainsnow_send", NEWEST, &[[E2, 0.0, 0.0], [1.0; 3]])),
            // On the first teleporter's brush (120 by 40), counts that
            // come out at 0.7 and at 65535.004: raised to 1 and lowered
            // to 65535.
            ("func, thin rain: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, thin rain, at once", vec![(NEWEST, "model", V::Str("*1")), (NEWEST, "count", V::F(15292.0))], Call::OnSelf("spawnfunc_func_rain", NEWEST)),
            ("func, dense rain: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, dense rain, at once", vec![(NEWEST, "model", V::Str("*1")), (NEWEST, "count", V::F(1431634048.0))], Call::OnSelf("spawnfunc_func_rain", NEWEST)),
            ("func, snow: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, snow, at once", vec![(NEWEST, "model", V::Str("*1")), (NEWEST, "count", V::F(1e-3))], Call::OnSelf("spawnfunc_func_snow", NEWEST)),
            ("func, snow sent, at once", vec![], Call::Args("func_rainsnow_send", NEWEST, &[[E2, 0.0, 0.0], [1.0; 3]])),
            ("func, snow blown: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, snow blown, at once", vec![(NEWEST, "model", V::Str("*1")), (NEWEST, "velocity_y", V::F(-20.0))], Call::OnSelf("spawnfunc_func_snow", NEWEST)),
            ("func, snow blown sent, at once", vec![], Call::Args("func_rainsnow_send", NEWEST, &[[E2, 0.0, 0.0], [1.0; 3]])),
            ("func, ladder, player 2 back, at once", vec![(2, "classname", V::Str("player"))], Call::OnSelf("PutClientInServer", 2)),
            ("func, ladder: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, ladder, at once", vec![(NEWEST, "model", V::Str("*1"))], Call::OnSelf("spawnfunc_func_ladder", NEWEST)),
            ("func, ladder, touched away, at once", vec![], Call::TouchBy("func_ladder_touch", NEWEST, 2)),
            ("func, ladder, a player in, at once", vec![], Call::MoveTo(2, PORTER | 1, [0.0; 3])),
            ("func, ladder, touched, at once", vec![], Call::TouchBy("func_ladder_touch", NEWEST, 2)),
            ("func, ladder, touched by no creature, at once", vec![], Call::TouchBy("func_ladder_touch", NEWEST, NEWEST)),
            ("func, water: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, water, at once", vec![(NEWEST, "model", V::Str("*1"))], Call::OnSelf("spawnfunc_func_water", NEWEST)),
            ("func, water, touched away, at once", vec![], Call::TouchBy("func_ladder_touch", NEWEST, 2)),
            ("func, water, a player in, at once", vec![], Call::MoveTo(2, PORTER | 1, [0.0; 3])),
            ("func, water, touched, at once", vec![], Call::TouchBy("func_ladder_touch", NEWEST, 2)),
            ("func, water, touched by no creature, at once", vec![], Call::TouchBy("func_ladder_touch", NEWEST, NEWEST)),
            ("func, no wall jump: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, no wall jump, at once", vec![(NEWEST, "model", V::Str("*1"))], Call::OnSelf("spawnfunc_func_nowalljump", NEWEST)),
            ("func, no wall jump, touched away, at once", vec![], Call::TouchBy("func_nowalljump_touch", NEWEST, 2)),
            ("func, no wall jump, a player in, at once", vec![], Call::MoveTo(2, PORTER | 1, [0.0; 3])),
            ("func, no wall jump, touched, at once", vec![], Call::TouchBy("func_nowalljump_touch", NEWEST, 2)),
            ("func, no wall jump, touched by no creature, at once", vec![], Call::TouchBy("func_nowalljump_touch", NEWEST, NEWEST)),
            ("func, magic wall: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, magic wall, at once", vec![(NEWEST, "model", V::Str("*1"))], Call::OnSelf("spawnfunc_func_magicwall", NEWEST)),
            ("func, magic wall, seen, at once", vec![], Call::OnSelf("func_magicwall_customize", NEWEST)),
            ("func, magic wall, thinks, at once", vec![(0, "frametime", V::F(0.25))], Call::OnSelf("func_magicwall_think", NEWEST)),
            ("func, magic wall, used, at once", vec![], Call::OnSelf("func_magicwall_use", NEWEST)),
            ("func, magic wall, fading 0, at once", vec![(0, "frametime", V::F(0.25))], Call::OnSelf("func_magicwall_think_transition", NEWEST)),
            ("func, magic wall, fading 1, at once", vec![(0, "frametime", V::F(0.25))], Call::OnSelf("func_magicwall_think_transition", NEWEST)),
            ("func, magic wall, fading 2, at once", vec![(0, "frametime", V::F(0.25))], Call::OnSelf("func_magicwall_think_transition", NEWEST)),
            ("func, magic wall, fading 3, at once", vec![(0, "frametime", V::F(0.25))], Call::OnSelf("func_magicwall_think_transition", NEWEST)),
            ("func, magic wall, seen faded, at once", vec![], Call::OnSelf("func_magicwall_customize", NEWEST)),
            ("func, magic wall, used while changed, at once", vec![], Call::OnSelf("func_magicwall_use", NEWEST)),
            ("func, magic wall, used while fading, at once", vec![(NEWEST, "think", V::Fn("func_magicwall_think_transition"))], Call::OnSelf("func_magicwall_use", NEWEST)),
            ("func, magic wall, back later, at once", vec![], Call::OnSelf("func_magicwall_think_transition_schedule_back", NEWEST)),
            ("func, magic wall, going back, at once", vec![], Call::OnSelf("func_magicwall_think_transition_start", NEWEST)),
            ("func, magic wall, toggled, at once", vec![], Call::OnSelf("func_magicwall_use_toggle", NEWEST)),
            ("func, magic wall, toggled back, at once", vec![], Call::OnSelf("func_magicwall_use_toggle", NEWEST)),
            // Its message shows its use to the player touching it.
            ("func, magic wall, touched, at once", vec![(NEWEST, "message", V::Str("wall"))], Call::TouchBy("func_magicwall_touch", NEWEST, 2)),
            ("func, magic wall, touched by a dead player, at once", vec![(2, "deadflag", V::F(2.0))], Call::TouchBy("func_magicwall_touch", NEWEST, 2)),
            ("func, magic wall, touched by no player, at once", vec![(2, "deadflag", V::F(0.0))], Call::TouchBy("func_magicwall_touch", NEWEST, NEWEST)),
            ("func, magic wall, reset, at once", vec![], Call::OnSelf("func_magicwall_reset", NEWEST)),
            ("func, magic wall, fading done, at once", vec![(NEWEST, "alpha", V::F(0.0)), (NEWEST, "think1", V::Fn("func_magicwall_think_transition_schedule_back"))], Call::OnSelf("func_magicwall_think_transition", NEWEST)),
            ("func, magic wall removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("func, magic wall hidden: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, magic wall hidden, at once", vec![(NEWEST, "model", V::Str("*1")), (NEWEST, "spawnflags", V::F(4.0)), (NEWEST, "delay", V::F(2.0)), (NEWEST, "alpha_solid", V::F(-1.0)), (NEWEST, "alpha_nonsolid", V::F(-1.0)), (NEWEST, "speed", V::F(0.5))], Call::OnSelf("spawnfunc_func_magicwall", NEWEST)),
            ("func, magic wall hidden, seen, at once", vec![], Call::OnSelf("func_magicwall_customize", NEWEST)),
            ("func, magic wall hidden, thinks, at once", vec![(0, "frametime", V::F(0.25))], Call::OnSelf("func_magicwall_think", NEWEST)),
            ("func, magic wall hidden, used, at once", vec![], Call::OnSelf("func_magicwall_use", NEWEST)),
            ("func, magic wall hidden, fading 0, at once", vec![(0, "frametime", V::F(0.25))], Call::OnSelf("func_magicwall_think_transition", NEWEST)),
            ("func, magic wall hidden, fading 1, at once", vec![(0, "frametime", V::F(0.25))], Call::OnSelf("func_magicwall_think_transition", NEWEST)),
            ("func, magic wall hidden, fading 2, at once", vec![(0, "frametime", V::F(0.25))], Call::OnSelf("func_magicwall_think_transition", NEWEST)),
            ("func, magic wall hidden, fading 3, at once", vec![(0, "frametime", V::F(0.25))], Call::OnSelf("func_magicwall_think_transition", NEWEST)),
            ("func, magic wall hidden, seen faded, at once", vec![], Call::OnSelf("func_magicwall_customize", NEWEST)),
            ("func, magic wall hidden, used while changed, at once", vec![], Call::OnSelf("func_magicwall_use", NEWEST)),
            ("func, magic wall hidden, used while fading, at once", vec![(NEWEST, "think", V::Fn("func_magicwall_think_transition"))], Call::OnSelf("func_magicwall_use", NEWEST)),
            ("func, magic wall hidden, back later, at once", vec![], Call::OnSelf("func_magicwall_think_transition_schedule_back", NEWEST)),
            ("func, magic wall hidden, going back, at once", vec![], Call::OnSelf("func_magicwall_think_transition_start", NEWEST)),
            ("func, magic wall hidden, toggled, at once", vec![], Call::OnSelf("func_magicwall_use_toggle", NEWEST)),
            ("func, magic wall hidden, toggled back, at once", vec![], Call::OnSelf("func_magicwall_use_toggle", NEWEST)),
            ("func, magic wall hidden, touched, at once", vec![], Call::TouchBy("func_magicwall_touch", NEWEST, 2)),
            ("func, magic wall hidden, touched by no player, at once", vec![], Call::TouchBy("func_magicwall_touch", NEWEST, NEWEST)),
            ("func, magic wall hidden, reset, at once", vec![], Call::OnSelf("func_magicwall_reset", NEWEST)),
            ("func, magic wall hidden, fading done, at once", vec![(NEWEST, "alpha", V::F(0.0)), (NEWEST, "think1", V::Fn("func_magicwall_think_transition_schedule_back"))], Call::OnSelf("func_magicwall_think_transition", NEWEST)),
            ("func, magic wall hidden removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("func, magic wall toggled: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, magic wall toggled, at once", vec![(NEWEST, "model", V::Str("*1")), (NEWEST, "spawnflags", V::F(8.0)), (NEWEST, "target", V::Str("player")), (NEWEST, "delay", V::F(2.0)), (NEWEST, "alpha_solid", V::F(0.7)), (NEWEST, "alpha_nonsolid", V::F(0.2))], Call::OnSelf("spawnfunc_func_magicwall", NEWEST)),
            ("func, magic wall toggled, seen, at once", vec![], Call::OnSelf("func_magicwall_customize", NEWEST)),
            ("func, magic wall toggled, thinks, at once", vec![(0, "frametime", V::F(0.25))], Call::OnSelf("func_magicwall_think", NEWEST)),
            ("func, magic wall toggled, used, at once", vec![], Call::OnSelf("func_magicwall_use", NEWEST)),
            ("func, magic wall toggled, fading 0, at once", vec![(0, "frametime", V::F(0.25))], Call::OnSelf("func_magicwall_think_transition", NEWEST)),
            ("func, magic wall toggled, fading 1, at once", vec![(0, "frametime", V::F(0.25))], Call::OnSelf("func_magicwall_think_transition", NEWEST)),
            ("func, magic wall toggled, fading 2, at once", vec![(0, "frametime", V::F(0.25))], Call::OnSelf("func_magicwall_think_transition", NEWEST)),
            ("func, magic wall toggled, fading 3, at once", vec![(0, "frametime", V::F(0.25))], Call::OnSelf("func_magicwall_think_transition", NEWEST)),
            ("func, magic wall toggled, seen faded, at once", vec![], Call::OnSelf("func_magicwall_customize", NEWEST)),
            ("func, magic wall toggled, used while changed, at once", vec![], Call::OnSelf("func_magicwall_use", NEWEST)),
            ("func, magic wall toggled, used while fading, at once", vec![(NEWEST, "think", V::Fn("func_magicwall_think_transition"))], Call::OnSelf("func_magicwall_use", NEWEST)),
            ("func, magic wall toggled, back later, at once", vec![], Call::OnSelf("func_magicwall_think_transition_schedule_back", NEWEST)),
            ("func, magic wall toggled, going back, at once", vec![], Call::OnSelf("func_magicwall_think_transition_start", NEWEST)),
            ("func, magic wall toggled, toggled, at once", vec![], Call::OnSelf("func_magicwall_use_toggle", NEWEST)),
            ("func, magic wall toggled, toggled back, at once", vec![], Call::OnSelf("func_magicwall_use_toggle", NEWEST)),
            ("func, magic wall toggled, touched, at once", vec![], Call::TouchBy("func_magicwall_touch", NEWEST, 2)),
            ("func, magic wall toggled, touched by no player, at once", vec![], Call::TouchBy("func_magicwall_touch", NEWEST, NEWEST)),
            ("func, magic wall toggled, reset, at once", vec![], Call::OnSelf("func_magicwall_reset", NEWEST)),
            ("func, magic wall toggled, fading done, at once", vec![(NEWEST, "alpha", V::F(0.0)), (NEWEST, "think1", V::Fn("func_magicwall_think_transition_schedule_back"))], Call::OnSelf("func_magicwall_think_transition", NEWEST)),
            ("func, magic wall toggled removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("func, magic wall at once: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, magic wall at once, at once", vec![(NEWEST, "model", V::Str("*1")), (NEWEST, "speed", V::F(-1.0)), (NEWEST, "wait", V::F(-1.0))], Call::OnSelf("spawnfunc_func_magicwall", NEWEST)),
            ("func, magic wall at once, seen, at once", vec![], Call::OnSelf("func_magicwall_customize", NEWEST)),
            ("func, magic wall at once, thinks, at once", vec![(0, "frametime", V::F(0.25))], Call::OnSelf("func_magicwall_think", NEWEST)),
            ("func, magic wall at once, used, at once", vec![], Call::OnSelf("func_magicwall_use", NEWEST)),
            ("func, magic wall at once, fading 0, at once", vec![(0, "frametime", V::F(0.25))], Call::OnSelf("func_magicwall_think_transition", NEWEST)),
            ("func, magic wall at once, fading 1, at once", vec![(0, "frametime", V::F(0.25))], Call::OnSelf("func_magicwall_think_transition", NEWEST)),
            ("func, magic wall at once, fading 2, at once", vec![(0, "frametime", V::F(0.25))], Call::OnSelf("func_magicwall_think_transition", NEWEST)),
            ("func, magic wall at once, fading 3, at once", vec![(0, "frametime", V::F(0.25))], Call::OnSelf("func_magicwall_think_transition", NEWEST)),
            ("func, magic wall at once, seen faded, at once", vec![], Call::OnSelf("func_magicwall_customize", NEWEST)),
            ("func, magic wall at once, used while changed, at once", vec![], Call::OnSelf("func_magicwall_use", NEWEST)),
            ("func, magic wall at once, used while fading, at once", vec![(NEWEST, "think", V::Fn("func_magicwall_think_transition"))], Call::OnSelf("func_magicwall_use", NEWEST)),
            ("func, magic wall at once, back later, at once", vec![], Call::OnSelf("func_magicwall_think_transition_schedule_back", NEWEST)),
            ("func, magic wall at once, going back, at once", vec![], Call::OnSelf("func_magicwall_think_transition_start", NEWEST)),
            ("func, magic wall at once, toggled, at once", vec![], Call::OnSelf("func_magicwall_use_toggle", NEWEST)),
            ("func, magic wall at once, toggled back, at once", vec![], Call::OnSelf("func_magicwall_use_toggle", NEWEST)),
            ("func, magic wall at once, touched, at once", vec![], Call::TouchBy("func_magicwall_touch", NEWEST, 2)),
            ("func, magic wall at once, touched by no player, at once", vec![], Call::TouchBy("func_magicwall_touch", NEWEST, NEWEST)),
            ("func, magic wall at once, reset, at once", vec![], Call::OnSelf("func_magicwall_reset", NEWEST)),
            ("func, magic wall at once, fading done, at once", vec![(NEWEST, "alpha", V::F(0.0)), (NEWEST, "think1", V::Fn("func_magicwall_think_transition_schedule_back"))], Call::OnSelf("func_magicwall_think_transition", NEWEST)),
            ("func, magic wall at once removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("func, squisher: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, squishing, at once", vec![(NEWEST, "dmg", V::F(5.0)), (NEWEST, "dmgtime", V::F(0.5)), (2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0))], Call::TouchBy("func_generic_plat_blocked", NEWEST, 2)),
            ("func, squishing again soon, at once", vec![], Call::TouchBy("func_generic_plat_blocked", NEWEST, 2)),
            ("func, squishing what takes no damage, at once", vec![], Call::TouchBy("func_generic_plat_blocked", NEWEST, NEWEST)),
            ("func, squishing a dead player, at once", vec![(3, "deadflag", V::F(2.0))], Call::TouchBy("func_generic_plat_blocked", NEWEST, 3)),
            // The doors' helpers.
            // A part named `door` on player 2 (unnamed).
            ("func, doors touching, a named part: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, doors touching, a named part, at once", vec![(NEWEST, "targetname", V::Str("door"))], Call::MoveTo(NEWEST, 2, [0.0; 3])),
            ("func, doors touching, one named, together, at once", vec![(2, "targetname", V::Str(""))], Call::EntArgs("func_doors_touching", NEWEST, &[[E2, 0.0, 0.0]])),
            ("func, doors touching, a named part removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("func, door: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, door trigger field, at once", vec![(NEWEST, "existsonlyfor", V::Ent(2))], Call::Args("func_spawn_field", NEWEST, &[[-10.0, -20.0, -30.0], [10.0, 20.0, 30.0]])),
            ("func, doors touching, the same, at once", vec![], Call::Args("func_doors_touching", 0, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0]])),
            ("func, doors touching, apart, at once", vec![], Call::Args("func_doors_touching", 0, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0]])),
            ("func, doors touching, other names, at once", vec![(2, "targetname", V::Str("player")), (3, "targetname", V::Str("door"))], Call::Args("func_doors_touching", 0, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0]])),
            ("func, doors touching, one named, at once", vec![(2, "targetname", V::Str(""))], Call::Args("func_doors_touching", 0, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0]])),
            ("func, doors touching, for other players, at once", vec![(2, "existsonlyfor", V::Ent(3)), (3, "targetname", V::Str(""))], Call::Args("func_doors_touching", 0, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0]])),
            ("func, doors, back for all, at once", vec![(2, "existsonlyfor", V::Ent(0))], Call::OnSelf("func_door_init", 0)),
            ("func, door start open, at once", vec![(NEWEST, "pos1_x", V::F(10.0)), (NEWEST, "pos2_y", V::F(-40.0)), (NEWEST, "pos2_z", V::F(64.0))], Call::OnSelf("func_door_init_startopen", NEWEST)),
            ("func, door reset, at once", vec![(NEWEST, "velocity_x", V::F(30.0)), (NEWEST, "state", V::F(2.0))], Call::OnSelf("func_door_reset", NEWEST)),
            ("func, door walked through 0, at once", vec![(0, "trace_ent", V::Ent(NEWEST)), (NEWEST, "classname", V::Str("door")), (NEWEST, "spawnflags", V::F(0.0)), (NEWEST, "items", V::F(0.0)), (NEWEST, "targetname", V::Str(""))], Call::Args("func_door_trace_walk_skip_entity", 0, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0]])),
            ("func, door walked through 1, at once", vec![(0, "trace_ent", V::Ent(NEWEST)), (NEWEST, "classname", V::Str("door_rotating")), (NEWEST, "spawnflags", V::F(32.0))], Call::Args("func_door_trace_walk_skip_entity", 0, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0]])),
            ("func, door walked through 2, at once", vec![(0, "trace_ent", V::Ent(NEWEST)), (NEWEST, "spawnflags", V::F(65568.0))], Call::Args("func_door_trace_walk_skip_entity", 0, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0]])),
            ("func, door walked through 3, at once", vec![(0, "trace_ent", V::Ent(NEWEST)), (NEWEST, "items", V::F(4.0)), (2, "items", V::F(0.0))], Call::Args("func_door_trace_walk_skip_entity", 0, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0]])),
            ("func, door walked through 4, at once", vec![(0, "trace_ent", V::Ent(NEWEST)), (2, "items", V::F(6.0))], Call::Args("func_door_trace_walk_skip_entity", 0, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0]])),
            ("func, door walked through 5, at once", vec![(0, "trace_ent", V::Ent(NEWEST)), (NEWEST, "targetname", V::Str("player"))], Call::Args("func_door_trace_walk_skip_entity", 0, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0]])),
            ("func, door walked through 6, at once", vec![(0, "trace_ent", V::Ent(NEWEST)), (NEWEST, "nottargeted", V::F(1.0))], Call::Args("func_door_trace_walk_skip_entity", 0, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0]])),
            ("func, door walked through 7, at once", vec![(0, "trace_ent", V::Ent(NEWEST)), (NEWEST, "classname", V::Str("player"))], Call::Args("func_door_trace_walk_skip_entity", 0, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0]])),
            // The fourier and vectormamamam movers, entity movers and
            // timers. The moving brushes and magic walls (with their
            // controllers) are removed once done, before the later cases.
            ("func, fourier: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, fourier, at once", vec![(NEWEST, "model", V::Str("*1")), (NEWEST, "dmg", V::F(5.0)), (NEWEST, "phase", V::F(0.25))], Call::OnSelf("spawnfunc_func_fourier", NEWEST)),
            ("func, fourier moves 0, at once", vec![], Call::OnSelf("func_fourier_controller_think", NEWEST | 1)),
            ("func, fourier moves 1, at once", vec![], Call::OnSelf("func_fourier_controller_think", NEWEST | 1)),
            ("func, fourier moves 2, at once", vec![], Call::OnSelf("func_fourier_controller_think", NEWEST | 1)),
            ("func, fourier removed, at once", vec![], Call::EntArgs("remove", NEWEST | 1, &[])),
            ("func, fourier removed too, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("func, fourier set: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, fourier set, at once", vec![(NEWEST, "model", V::Str("*1")), (NEWEST, "speed", V::F(3.0)), (NEWEST, "height", V::F(-12.0)), (NEWEST, "dmg", V::F(5.0)), (NEWEST, "dmgtime", V::F(1.0)), (NEWEST, "netname", V::Str("1 0 0 0 1"))], Call::OnSelf("spawnfunc_func_fourier", NEWEST)),
            ("func, fourier set moves, at once", vec![], Call::OnSelf("func_fourier_controller_think", NEWEST | 1)),
            ("func, fourier set removed, at once", vec![], Call::EntArgs("remove", NEWEST | 1, &[])),
            ("func, fourier set removed too, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("func, fourier without a brush: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, fourier without a brush, at once", vec![], Call::OnSelf("spawnfunc_func_fourier", NEWEST)),
            ("func, vectormamamam: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, vectormamamam, at once", vec![(NEWEST, "model", V::Str("*1")), (NEWEST, "target", V::Str("player")), (NEWEST, "target3", V::Str("door")), (NEWEST, "targetnormal_x", V::F(3.0)), (NEWEST, "targetnormal_y", V::F(4.0)), (NEWEST, "target3factor", V::F(-0.5))], Call::OnSelf("spawnfunc_func_vectormamamam", NEWEST)),
            ("func, vectormamamam origin 0, at once", vec![(NEWEST, "wp00", V::Ent(2)), (NEWEST, "wp01", V::Ent(3)), (NEWEST, "target2normal_z", V::F(1.0)), (2, "velocity_x", V::F(100.0))], Call::EntArgs("func_vectormamamam_origin", NEWEST, &[[0.5; 3]])),
            ("func, vectormamamam origin 1, at once", vec![(NEWEST, "spawnflags", V::F(15.0)), (NEWEST, "wp02", V::Ent(4)), (NEWEST, "wp03", V::Ent(2)), (NEWEST, "target4normal_y", V::F(-1.0))], Call::EntArgs("func_vectormamamam_origin", NEWEST, &[[0.1; 3]])),
            ("func, vectormamamam origin 2, at once", vec![(NEWEST, "spawnflags", V::F(6.0)), (NEWEST, "wp00", V::Ent(0))], Call::EntArgs("func_vectormamamam_origin", NEWEST, &[[0.0; 3]])),
            ("func, vectormamamam targets, at once", vec![(NEWEST, "origin_x", V::F(8.0)), (NEWEST, "origin_z", V::F(-3.0)), (NEWEST, "wp00", V::Ent(0)), (NEWEST, "wp01", V::Ent(0)), (NEWEST, "wp02", V::Ent(0)), (NEWEST, "wp03", V::Ent(0))], Call::OnSelf("func_vectormamamam_findtarget", NEWEST)),
            ("func, vectormamamam moves 0, at once", vec![], Call::OnSelf("func_vectormamamam_controller_think", NEWEST | 1)),
            ("func, vectormamamam moves 1, at once", vec![], Call::OnSelf("func_vectormamamam_controller_think", NEWEST | 1)),
            ("func, vectormamamam removed, at once", vec![], Call::EntArgs("remove", NEWEST | 1, &[])),
            ("func, vectormamamam removed too, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("func, vectormamamam without targets: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, vectormamamam without targets, at once", vec![(NEWEST, "model", V::Str("*1")), (NEWEST, "dmg", V::F(2.0))], Call::OnSelf("spawnfunc_func_vectormamamam", NEWEST)),
            ("func, vectormamamam without targets found, at once", vec![], Call::OnSelf("func_vectormamamam_findtarget", NEWEST)),
            ("func, entity mover: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, entity mover, at once", vec![(NEWEST, "target", V::Str("door")), (NEWEST, "speed", V::F(200.0)), (NEWEST, "origin", V::Copy(PORTER | 1))], Call::OnSelf("spawnfunc_func_moveentity", NEWEST)),
            ("func, entity mover used, at once", vec![(0, "frametime", V::F(0.1))], Call::OnSelf("func_moveentity_use", NEWEST)),
            ("func, entity mover moves 0, at once", vec![(NEWEST, "speed", V::F(1e5))], Call::OnSelf("func_moveentity_think", NEWEST)),
            ("func, entity mover moves 1, at once", vec![(NEWEST, "speed", V::F(1e5))], Call::OnSelf("func_moveentity_think", NEWEST)),
            ("func, entity mover moves 2, at once", vec![(NEWEST, "speed", V::F(1e5))], Call::OnSelf("func_moveentity_think", NEWEST)),
            ("func, entity mover used, nothing found, at once", vec![(NEWEST, "target", V::Str("TE_SPARK"))], Call::OnSelf("func_moveentity_use", NEWEST)),
            ("func, timer: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, timer, at once", vec![(NEWEST, "spawnflags", V::F(1.0)), (NEWEST, "targetname", V::Str("player")), (NEWEST, "wait", V::F(2.0))], Call::OnSelf("spawnfunc_func_timer", NEWEST)),
            ("func, timer used, at once", vec![(0, "entity_per_player_force", V::F(0.0)), (0, "activator", V::Ent(2))], Call::OnSelf("func_timer_use", NEWEST)),
            ("func, timer used again, at once", vec![], Call::OnSelf("func_timer_use", NEWEST)),
            ("func, timer ticks, at once", vec![], Call::OnSelf("func_timer_think", NEWEST)),
            ("func, timer reset on, at once", vec![], Call::OnSelf("func_timer_reset", NEWEST)),
            ("func, timer reset off, at once", vec![(NEWEST, "spawnflags", V::F(0.0))], Call::OnSelf("func_timer_reset", NEWEST)),
            ("func, timer off: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("func, timer off", vec![], Call::OnSelf("spawnfunc_func_timer", NEWEST)),
            // Player 3 (perhaps killed by the fireballs left before) back,
            // its body the trigger.
            ("trigger, player 3 back", vec![(3, "classname", V::Str("player"))], Call::OnSelf("PutClientInServer", 3)),
            ("trigger touched", vec![(BODY | 3, "spawnflags", V::F(0.0)), (BODY | 3, "team", V::F(0.0))], Call::TouchBy("trigger_multiple_touch", BODY | 3, 2)),
            ("trigger touched, its team", vec![(BODY | 3, "team", V::Copy(2))], Call::TouchBy("trigger_multiple_touch", BODY | 3, 2)),
            ("trigger touched, another team", vec![(BODY | 3, "team", V::F(13.0))], Call::TouchBy("trigger_multiple_touch", BODY | 3, 2)),
            ("trigger touched, by a body", vec![(BODY | 3, "team", V::F(0.0))], Call::TouchBy("trigger_multiple_touch", BODY | 3, BODY | 2)),
            ("trigger touched, players only", vec![(BODY | 3, "spawnflags", V::F(4.0))], Call::TouchBy("trigger_multiple_touch", BODY | 3, 2)),
            ("trigger touched, players only, a body", vec![], Call::TouchBy("trigger_multiple_touch", BODY | 3, BODY | 2)),
            ("trigger touched, anyone", vec![(BODY | 3, "spawnflags", V::F(2.0))], Call::TouchBy("trigger_multiple_touch", BODY | 3, BODY | 2)),
            ("trigger touched, anyone, players only", vec![(BODY | 3, "spawnflags", V::F(6.0))], Call::TouchBy("trigger_multiple_touch", BODY | 3, BODY | 2)),
            ("trigger touched, facing", vec![(BODY | 3, "spawnflags", V::F(0.0)), (BODY | 3, "movedir_x", V::F(1.0)), (2, "angles_y", V::F(10.0))], Call::TouchBy("trigger_multiple_touch", BODY | 3, 2)),
            ("trigger touched, facing away", vec![(2, "angles_y", V::F(180.0))], Call::TouchBy("trigger_multiple_touch", BODY | 3, 2)),
            ("trigger touched, back", vec![(BODY | 3, "movedir_x", V::F(0.0)), (2, "angles_y", V::F(0.0)), (BODY | 3, "team", V::Copy(3))], Call::TouchBy("trigger_multiple_touch", BODY | 3, 2)),
            // A cvar read through the overrides: a `g_` one, with RM,
            // and another left alone; an empty string kept and freed.
            ("cvar through the overrides", vec![], Call::StrArgs("cvar_ext", 2, &[], "g_player_maxsxy")),
            ("cvar through the overrides, RM", vec![(0, "rm_active", V::F(1.0))], Call::StrArgs("cvar_ext", 2, &[], "g_player_maxsxy")),
            ("cvar text through the overrides", vec![], Call::StrArgs("cvar_string_ext", 2, &[], "g_player_maxsxy")),
            ("cvar text through the overrides, RM", vec![(0, "rm_active", V::F(1.0))], Call::StrArgs("cvar_string_ext", 2, &[], "g_player_maxsxy")),
            ("cvar text through the overrides, not g_", vec![(0, "rm_active", V::F(0.0))], Call::StrArgs("cvar_string_ext", 2, &[], "sv_vote_wait")),
            ("cvar through the overrides, not g_", vec![(0, "rm_active", V::F(0.0))], Call::StrArgs("cvar_ext", 2, &[], "sv_vote_wait")),
            ("string kept, empty", vec![], Call::StrArgs("str_zone_ifneeded", 2, &[], "")),
            ("string freed, empty", vec![], Call::StrArgs("str_unzone_ifneeded", 2, &[], "")),
            ("log length", vec![], Call::Args("net_invert_log_length", 2, &[[100.0, 0.0, 0.0]])),
            ("log length, tiny", vec![], Call::Args("net_invert_log_length", 2, &[[0.0, 0.0, 0.0]])),
            ("log length, huge", vec![], Call::Args("net_invert_log_length", 2, &[[1.0e9, 0.0, 0.0]])),
            ("log length, between", vec![], Call::Args("net_invert_log_length", 2, &[[1.0, 0.0, 0.0]])),
            ("vector packed", vec![], Call::Args("net_compress_vec", 2, &[[100.0, -50.0, 25.0]])),
            ("game type name", vec![], Call::Args("game_type_name", 2, &[[2.0, 0.0, 0.0]])),
            ("game type name, the last", vec![], Call::Args("game_type_name", 2, &[[23.0, 0.0, 0.0]])),
            ("game type name, conquest", vec![], Call::Args("game_type_name", 2, &[[7.0, 0.0, 0.0]])),
            ("game type name, unknown", vec![], Call::Args("game_type_name", 2, &[[24.0, 0.0, 0.0]])),
            ("game type name, a fraction", vec![], Call::Args("game_type_name", 2, &[[2.5, 0.0, 0.0]])),
            ("slowmo updated", vec![], Call::OnSelf("slowmo_update", 2)),
            ("slowmo, DLC paused", vec![(0, "dlc_pause", V::F(1.0))], Call::Args("dlc_slowmo_update_mod", 2, &[[1.0, 0.0, 0.0]])),
            ("slowmo, DLC back", vec![(0, "dlc_pause", V::F(0.0))], Call::Args("dlc_slowmo_update_mod", 2, &[[0.5, 0.0, 0.0]])),
            ("initializations, none", vec![], Call::OnSelf("entity_initialize_run", 2)),
            ("initializations, again", vec![(0, "initialize_entities_done", V::F(0.0))], Call::OnSelf("entity_initialize_run", 2)),
            ("extended responses, none", vec![], Call::OnSelf("extresponse_update", 2)),
            ("extended response, no handler", vec![], Call::StrArgs("extresponse_parse", 2, &[], "player")),
            ("extended response handler, none", vec![], Call::StrArgs("extresponse_find_handler", 2, &[], "player")),
            ("extended response handler, ip2c's", vec![], Call::StrArgs("extresponse_find_handler", 2, &[], "ip2cr")),
            // A redirection under way, waiting for its next second (the
            // rest would quit the server).
            ("redirection, none", vec![], Call::OnSelf("world_redirection_think", 2)),
            ("redirection, waiting", vec![(0, "redirection_target", V::Str("self")), (0, "redirection_timeout", V::At(100.0)), (0, "redirection_nextthink", V::At(100.0))], Call::OnSelf("world_redirection_think", 2)),
            ("redirection, back", vec![(0, "redirection_target", V::Str("")), (0, "redirection_timeout", V::F(0.0)), (0, "redirection_nextthink", V::F(0.0))], Call::OnSelf("world_redirection_think", 2)),
            ("impact sent", vec![], Call::Args("effect_impact", 2, &[[10.0, 20.0, 30.0], [50.0; 3], [20.0; 3], [100.0; 3], [0.0, 300.0, -40.0], [2.0, 0.0, 0.0], [E3, 0.0, 0.0]])),
            ("impact sent, in teams", vec![(0, "team_teams", V::F(2.0))], Call::Args("effect_impact", 2, &[[10.0, 20.0, 30.0], [50.0; 3], [20.0; 3], [100.0; 3], [0.0, 300.0, -40.0], [2.0, 0.0, 0.0], [E3, 0.0, 0.0]])),
            ("impact, none", vec![(0, "team_teams", V::F(0.0))], Call::Args("effect_impact", 2, &[[10.0, 20.0, 30.0], [50.0; 3], [20.0; 3], [100.0; 3], [0.0, 300.0, -40.0], [0.0; 3], [E3, 0.0, 0.0]])),
            // Curved trails: a new one, a segment of the same, another
            // start, a toss straight up, closed.
            ("trail, a new one", vec![], Call::Args("effect_curveparticles", 2, &[[5.0, 0.0, 0.0], [1.0, 2.0, 3.0], [100.0, 50.0, 0.0], [12.5, 0.0, 0.0], [900.0, 0.0, 0.0]])),
            ("trail, the same", vec![], Call::Args("effect_curveparticles", 2, &[[5.0, 0.0, 0.0], [1.0, 2.0, 3.0], [200.0, 0.0, -10.0], [-3.0, 0.0, 0.0], [1.0e7, 0.0, 0.0]])),
            ("trail, another start", vec![], Call::Args("effect_curveparticles", 2, &[[5.0, 0.0, 0.0], [1.0, 2.0, 4.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [-5.0, 0.0, 0.0]])),
            ("trail from a toss", vec![], Call::Args("effect_curveparticles_from_tracetoss", 2, &[[6.0, 0.0, 0.0], [0.0, 0.0, 0.0], [300.0, 400.0, -20.0], [600.0, 800.0, 200.0]])),
            ("trail from a toss, straight up", vec![], Call::Args("effect_curveparticles_from_tracetoss", 2, &[[6.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 100.0], [0.0, 0.0, 500.0]])),
            ("trail closed", vec![], Call::OnSelf("effect_curveparticles_end", 2)),
            ("trail closed, none", vec![], Call::OnSelf("effect_curveparticles_end", 2)),
            ("toss traced", vec![], Call::Args("trace_toss", 2, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [0.05, 0.0, 0.0], [10.0, 0.0, 0.0]])),
            ("toss traced, another frame", vec![(2, "velocity_z", V::F(300.0)), (2, "gravity", V::F(0.5))], Call::Args("trace_toss", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [0.016, 0.0, 0.0], [10.0, 0.0, 0.0]])),
            ("bullet trail piece, short", vec![(0, "bullet_trace_callback_ent", V::Ent(2)), (0, "bullet_trace_callback_eff", V::F(3.0))], Call::Args("bullet_trace_callback", 2, &[[0.0; 3], [10.0, 0.0, 0.0], [20.0, 0.0, 0.0]])),
            ("bullet trail piece", vec![(2, "wframe", V::F(0.0))], Call::Args("bullet_trace_callback", 2, &[[0.0; 3], [100.0, 20.0, 0.0], [200.0, 0.0, 0.0]])),
            ("bullet trail piece, through a zone", vec![(2, "wframe", V::F(1.0)), (2, "oldorigin_x", V::F(-30.0))], Call::Args("bullet_trace_callback", 2, &[[0.0; 3], [100.0, 20.0, 0.0], [200.0, 0.0, 0.0]])),
            ("bullet trail closed", vec![(2, "gravity", V::F(0.0)), (0, "bullet_trace_callback_ent", V::Raw(0))], Call::OnSelf("effect_curveparticles_end", 2)),
            ("teleported, the past wiped", vec![], Call::Args("antilag_teleported", 2, &[[E2, 0.0, 0.0]])),
            // Damage shown: added up for one attacker, another, and self
            // harm.
            ("damage shown", vec![(0, "damage_indicator_damage_force_done_next", V::Fn("plugin_chain_damage_force_done"))], Call::Args("damage_indicator_damage_force_done", 2, &[[E3, 0.0, 0.0], [E2, 0.0, 0.0], [25.0, 0.0, 0.0], [0.0; 3]])),
            ("damage shown, again", vec![], Call::Args("damage_indicator_damage_force_done", 2, &[[E3, 0.0, 0.0], [E2, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0; 3]])),
            ("damage shown, another attacker", vec![], Call::Args("damage_indicator_damage_force_done", 2, &[[E3, 0.0, 0.0], [E4, 0.0, 0.0], [7.0, 0.0, 0.0], [0.0; 3]])),
            ("damage shown, self harm", vec![], Call::Args("damage_indicator_damage_force_done", 2, &[[E3, 0.0, 0.0], [E3, 0.0, 0.0], [7.0, 0.0, 0.0], [0.0; 3]])),
            // Teams out of spawns: no teams, no spawn used yet, two teams
            // alive, one left (the others lose 1000), none left (a draw);
            // the default winning condition and frag countdown, and the
            // default spawn pick.
            // A spot's score with no one around: the world's size; with
            // a list of one, its distance; of another team, refused.
            ("spawn score, no one around", vec![(3, "restriction", V::F(0.0))], Call::Args("spawn_score", 2, &[[E3, 0.0, 0.0], [0.0; 3], [0.0; 3]])),
            ("spawn score, one around", vec![(4, "chain", V::Raw(0))], Call::Args("spawn_score", 2, &[[E3, 0.0, 0.0], [E4, 0.0, 0.0], [0.0; 3]])),
            ("spawn score, another team", vec![(3, "team", V::F(5.0))], Call::Args("spawn_score", 2, &[[E3, 0.0, 0.0], [E4, 0.0, 0.0], [14.0; 3]])),
            // A weighted draw of two spots, one weighing three times
            // more (`cnt`); drawn a few times.
            ("spawn drawn", vec![(3, "frags", V::F(50.0)), (3, "cnt", V::F(1.0)), (3, "chain", V::Ent(4)), (4, "frags", V::F(50.0)), (4, "cnt", V::F(3.0)), (4, "chain", V::Raw(0))], Call::Args("spawn_weighted_point", 2, &[[E3, 0.0, 0.0], [0.0; 3], [1000.0; 3], [1.0; 3]])),
            ("spawn drawn, again", vec![], Call::Args("spawn_weighted_point", 2, &[[E3, 0.0, 0.0], [0.0; 3], [1000.0; 3], [1.0; 3]])),
            ("spawn drawn, a third time", vec![], Call::Args("spawn_weighted_point", 2, &[[E3, 0.0, 0.0], [0.0; 3], [1000.0; 3], [1.0; 3]])),
            ("spawn drawn, a fourth time", vec![], Call::Args("spawn_weighted_point", 2, &[[E3, 0.0, 0.0], [0.0; 3], [1000.0; 3], [1.0; 3]])),
            ("spawn spot, by default", vec![], Call::OnSelf("plugin_player_spawn_spot", 2)),
            // Box tests: a segment through, beside, still inside and
            // still outside; a hurt trigger in the way; the warp zones'
            // stand-ins; a tag looked up; an entity linked.
            ("box hit", vec![], Call::Args("trace_hits_box", 2, &[[0.0; 3], [100.0, 0.0, 0.0], [40.0, -5.0, -5.0], [60.0, 5.0, 5.0]])),
            ("box missed", vec![], Call::Args("trace_hits_box", 2, &[[0.0; 3], [100.0, 0.0, 0.0], [40.0, 10.0, -5.0], [60.0, 20.0, 5.0]])),
            ("box, a still point inside", vec![], Call::Args("trace_hits_box", 2, &[[50.0, 0.0, 0.0], [50.0, 0.0, 0.0], [40.0, -5.0, -5.0], [60.0, 5.0, 5.0]])),
            ("box, a still point outside", vec![], Call::Args("trace_hits_box", 2, &[[0.0; 3], [0.0; 3], [40.0, -5.0, -5.0], [60.0, 5.0, 5.0]])),
            ("box, one axis backwards", vec![], Call::Args("trace_hits_box_1d", 2, &[[-100.0, 0.0, 0.0], [-60.0, 0.0, 0.0], [-40.0, 0.0, 0.0]])),
            ("hurt trigger in the way", vec![], Call::Args("trigger_tracebox_hits_hurt", 2, &[[0.0; 3], [-16.0, -16.0, -24.0], [16.0, 16.0, 45.0], [0.0, 0.0, -10000.0]])),
            ("warp zone, a point kept", vec![], Call::Args("warpzone_transform_origin_stub", 2, &[[E2, 0.0, 0.0], [1.0, 2.0, 3.0]])),
            ("warp zone, a point kept back", vec![], Call::Args("warpzone_untransform_origin_stub", 2, &[[E2, 0.0, 0.0], [-1.0, 2.5, 3.0]])),
            ("warp zone, nearest point", vec![], Call::Args("warpzone_nearest_point_on_box", 2, &[[-10.0, -10.0, -10.0], [10.0, 10.0, 10.0], [20.0, 0.0, -30.0]])),
            ("warp zone, found around", vec![], Call::Args("warpzone_find_radius_stub", 2, &[[0.0, 0.0, 0.0], [5000.0, 0.0, 0.0], [0.0; 3]])),
            ("warp zone, a toss traced", vec![(2, "velocity", V::F(0.0)), (2, "velocity_x", V::F(300.0)), (2, "velocity_z", V::F(200.0))], Call::Args("warpzone_trace_toss_trough_zone_stub", 2, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [0.05, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0; 3], [0.0; 3]])),
            ("warp zone, a toss traced, with a trail", vec![(0, "bullet_trace_callback_ent", V::Ent(2)), (0, "bullet_trace_callback_eff", V::F(3.0))], Call::Args("warpzone_trace_toss_trough_zone_stub", 2, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [0.05, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0; 3], [0.0; 3]])),
            ("tag looked up", vec![], Call::StrArgs("weapon_gettagindex", 2, &[[E2, 0.0, 0.0]], "shot")),
            ("weapon slot unused", vec![], Call::Args("weapon_dummy_func", 2, &[[3.0; 3]])),
            // Score labels, first words, sizes, flashes, attachments,
            // votes and a teleport.
            ("log label, lower is better", vec![], Call::StrAt("score_log_label", 2, &[[1.0; 3]], 0, "shot")),
            ("log label, primary", vec![], Call::StrAt("score_log_label", 2, &[[2.0; 3]], 0, "shot")),
            ("first word, one", vec![], Call::Strs("str_car", 2, &["shot"])),
            ("first word, of a sentence", vec![], Call::Strs("str_car", 2, &["Hey! Someone ran out of spawns!\n"])),
            ("projectile sized", vec![], Call::Args("projectile_set_size", 2, &[[E3, 0.0, 0.0], [5.0, 0.0, 0.0]])),
            ("projectile sized, another", vec![], Call::Args("projectile_set_size", 2, &[[E3, 0.0, 0.0], [12.0, 0.0, 0.0]])),
            ("projectile sized back", vec![], Call::Args("setsize", 2, &[[E3, 0.0, 0.0], [-16.0, -16.0, -24.0], [16.0, 16.0, 45.0]])),
            ("flash, uzi", vec![], Call::Args("weapon_flash", 2, &[[1.0; 3]])),
            ("flash, shotgun", vec![], Call::Args("weapon_flash", 2, &[[2.0; 3]])),
            ("flash, rocket", vec![], Call::Args("weapon_flash", 2, &[[3.0; 3]])),
            ("flash, unknown", vec![], Call::Args("weapon_flash_spawn", 2, &[[9.0; 3]])),
            ("attachment, a weapon", vec![], Call::StrAt("weapon_setattachment", 2, &[[E3, 0.0, 0.0], [E2, 0.0, 0.0]], 2, "shot")),
            ("attachment, undone", vec![], Call::StrAt("setattachment", 2, &[[E3, 0.0, 0.0], [0.0; 3]], 2, "")),
            ("attachment, dlc reset", vec![], Call::OnSelf("weapon_model_dlc_reset", 2)),
            ("vote, none called", vec![(0, "vote_finished", V::F(0.0))], Call::OnSelf("vote_think", 2)),
            ("map vote, not run", vec![(0, "map_vote_run", V::F(0.0)), (0, "rm_game_type_vote_run", V::F(0.0))], Call::OnSelf("map_vote_think", 2)),
            ("rest of words", vec![], Call::Strs("str_cdr", 2, &["Hey! Someone ran out of spawns!\n"])),
            ("rest of words, none", vec![], Call::Strs("str_cdr", 2, &["shot"])),
            ("teleport bit", vec![(2, "teleport_bit_time", V::At(-1.0))], Call::Args("teleport_bit_set", 2, &[[E2, 0.0, 0.0]])),
            ("teleport bit, this frame", vec![], Call::Args("teleport_bit_set", 2, &[[E2, 0.0, 0.0]])),
            ("teleport bit, back", vec![(2, "teleport_bit_time", V::At(-1.0))], Call::Args("teleport_bit_set", 2, &[[E2, 0.0, 0.0]])),
            ("draw started", vec![], Call::OnSelf("random_selection_init", 2)),
            ("draw, a first", vec![], Call::Args("random_selection_add", 2, &[[E3, 0.0, 0.0], [1.0; 3], [0.0; 3], [2.0; 3], [0.0; 3]])),
            ("draw, the same priority", vec![], Call::Args("random_selection_add", 2, &[[E4, 0.0, 0.0], [2.0; 3], [0.0; 3], [5.0; 3], [0.0; 3]])),
            ("draw, a lower priority", vec![], Call::Args("random_selection_add", 2, &[[E2, 0.0, 0.0], [3.0; 3], [0.0; 3], [5.0; 3], [-1.0; 3]])),
            ("draw, a higher priority", vec![], Call::Args("random_selection_add", 2, &[[E2, 0.0, 0.0], [4.0; 3], [0.0; 3], [1.0; 3], [3.0; 3]])),
            ("portals cleared, none", vec![], Call::Args("portal_clear_all", 2, &[[E2, 0.0, 0.0]])),
            ("portals cleared later, none", vec![], Call::Args("portal_clear_all_later", 2, &[[E2, 0.0, 0.0]])),
            ("ghost cleared, none", vec![], Call::Args("akimbo_clear", 2, &[[E2, 0.0, 0.0]])),
            ("magazine reset", vec![], Call::FieldAt("weapon_clip_reset", 2, &[[30.0; 3]], 1, "campingrifle_ammoclip")),
            ("magazine reset, none", vec![], Call::FieldAt("weapon_clip_reset", 2, &[[0.0; 3]], 1, "campingrifle_ammoclip")),
            ("jumped, crouched, a grunt", vec![(0, "physics_crouch", V::F(1.0)), (0, "g_jump_grunt", V::F(1.0))], Call::OnSelf("physics_on_jump_hook", 2)),
            ("jumped", vec![(0, "physics_crouch", V::F(0.0)), (0, "g_jump_grunt", V::F(0.0))], Call::OnSelf("physics_on_jump_hook", 2)),
            ("jump velocity", vec![], Call::OnSelf("physics_jump_velocity_mod", 2)),
            ("frag kept, no database", vec![(0, "stat_db", V::F(-1.0))], Call::Args("stat_frag_add", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [1.0; 3]])),
            // Aggressor's teleporters: player 2 stepping into the first
            // (moved onto its brush's middle) and taken, at speed, kept
            // horizontal, limited (crouching too) or stopped; refused
            // dead, as a body, by team; the destination drawn among the
            // targets; pushed by the teleporter's owner; predicted.
            ("teleporter, stepped in, at once", vec![], Call::MoveTo(2, PORTER | 1, [0.0; 3])),
            ("teleporter, taken", vec![(2, "velocity_x", V::F(300.0)), (2, "velocity_z", V::F(200.0))], Call::TouchBy("teleport_touch", PORTER | 1, 2)),
            ("teleporter, stepped in again, at once", vec![], Call::MoveTo(2, PORTER | 1, [0.0; 3])),
            ("teleporter, horizontal speed kept", vec![(PORTER | 1, "spawnflags", V::F(2.0)), (2, "velocity_x", V::F(300.0)), (2, "velocity_z", V::F(500.0))], Call::TouchBy("teleport_touch", PORTER | 1, 2)),
            ("teleporter, a third time, at once", vec![], Call::MoveTo(2, PORTER | 1, [0.0; 3])),
            ("teleporter, speed limited", vec![(PORTER | 1, "spawnflags", V::F(0.0)), (0, "g_teleport_keep_velocity", V::F(100.0)), (2, "velocity_y", V::F(400.0))], Call::TouchBy("teleport_touch", PORTER | 1, 2)),
            ("teleporter, a fourth time, at once", vec![], Call::MoveTo(2, PORTER | 1, [0.0; 3])),
            ("teleporter, crouching, stopped", vec![(2, "crouch", V::F(1.0)), (0, "g_teleport_keep_velocity_crouch", V::F(0.0)), (2, "velocity_y", V::F(400.0))], Call::TouchBy("teleport_touch", PORTER | 1, 2)),
            ("teleporter, a fifth time, at once", vec![(2, "crouch", V::F(0.0)), (0, "g_teleport_keep_velocity", V::F(-1.0))], Call::MoveTo(2, PORTER | 1, [0.0; 3])),
            ("teleporter, its speed, at once", vec![(PORTER | 1, "speed", V::F(1.0)), (2, "velocity_y", V::F(400.0))], Call::TouchBy("teleport_touch", PORTER | 1, 2)),
            ("teleporter, a sixth time, at once", vec![(PORTER | 1, "speed", V::F(0.0))], Call::MoveTo(2, PORTER | 1, [0.0; 3])),
            ("teleporter, nearly dead, at once", vec![(2, "health", V::F(0.5))], Call::TouchBy("teleport_touch", PORTER | 1, 2)),
            ("teleporter, a body, at once", vec![(2, "health", V::F(100.0))], Call::TouchBy("teleport_touch", PORTER | 1, BODY | 3)),
            ("teleporter, its team only, at once", vec![(PORTER | 1, "team", V::F(13.0))], Call::TouchBy("teleport_touch", PORTER | 1, 2)),
            ("teleporter, the others only, at once", vec![(PORTER | 1, "spawnflags", V::F(4.0))], Call::TouchBy("teleport_touch", PORTER | 1, 2)),
            ("teleporter, owned and predicted", vec![(PORTER | 1, "spawnflags", V::F(0.0)), (PORTER | 1, "team", V::F(0.0)), (PORTER | 1, "owner", V::Ent(3)), (0, "g_teleport_prediction", V::F(1.0)), (PORTER | 1, "pushltime", V::F(0.0))], Call::TouchBy("teleport_touch", PORTER | 1, 2)),
            ("teleporter, a seventh time, at once", vec![(PORTER | 1, "owner", V::Raw(0)), (0, "g_teleport_prediction", V::F(0.0))], Call::MoveTo(2, PORTER | 2, [0.0; 3])),
            ("teleporter, a target drawn", vec![(PORTER | 2, "enemy", V::Raw(0))], Call::TouchBy("teleport_touch", PORTER | 2, 2)),
            ("teleporter, an eighth time, at once", vec![], Call::MoveTo(2, PORTER | 2, [0.0; 3])),
            ("teleporter, no destination, at once", vec![(PORTER | 2, "target", V::Str("player"))], Call::TouchBy("teleport_touch", PORTER | 2, 2)),
            // The third teleporter's brush standing in for a jump pad:
            // straight up, again at once (no sound) adding to the speed,
            // aimed at the fourth (from the pad's middle too), refused
            // by team, dead or as a body, then used once.
            ("pad, stepped on, at once", vec![(PORTER | 3, "enemy", V::Raw(0)), (PORTER | 3, "movedir_z", V::F(800.0)), (PORTER | 3, "noise", V::Str("misc/teleport.wav"))], Call::MoveTo(2, PORTER | 3, [0.0; 3])),
            ("pad, thrown, at once", vec![], Call::TouchBy("trigger_push_touch", PORTER | 3, 2)),
            ("pad, thrown again, faster", vec![(0, "g_trigger_push_speed_nodecrease", V::F(1.0))], Call::TouchBy("trigger_push_touch", PORTER | 3, 2)),
            ("pad, stepped on again, at once", vec![(0, "g_trigger_push_speed_nodecrease", V::F(0.0))], Call::MoveTo(2, PORTER | 3, [0.0; 3])),
            ("pad, aimed, at once", vec![(PORTER | 3, "enemy", V::Ent(PORTER | 4)), (PORTER | 3, "height", V::F(100.0))], Call::TouchBy("trigger_push_touch", PORTER | 3, 2)),
            ("pad, aimed from its middle", vec![(0, "g_trigger_push_use_trigger_origin", V::F(1.0))], Call::TouchBy("trigger_push_touch", PORTER | 3, 2)),
            ("pad, stepped on a third time, at once", vec![(0, "g_trigger_push_use_trigger_origin", V::F(0.0)), (PORTER | 3, "enemy", V::Raw(0))], Call::MoveTo(2, PORTER | 3, [0.0; 3])),
            ("pad, its team refused, at once", vec![(PORTER | 3, "team", V::Copy(2))], Call::TouchBy("trigger_push_touch", PORTER | 3, 2)),
            ("pad, another team, at once", vec![(PORTER | 3, "team", V::F(13.0))], Call::TouchBy("trigger_push_touch", PORTER | 3, 2)),
            ("pad, stepped on a fourth time, at once", vec![(PORTER | 3, "team", V::F(0.0))], Call::MoveTo(2, PORTER | 3, [0.0; 3])),
            ("pad, dead, at once", vec![(2, "deadflag", V::F(1.0))], Call::TouchBy("trigger_push_touch", PORTER | 3, 2)),
            ("pad, a body, at once", vec![(2, "deadflag", V::F(0.0))], Call::TouchBy("trigger_push_touch", PORTER | 3, BODY | 3)),
            ("pad, no direction, at once", vec![(PORTER | 3, "movedir_z", V::F(0.0))], Call::TouchBy("trigger_push_touch", PORTER | 3, 2)),
            ("pad, used once", vec![(PORTER | 3, "movedir_z", V::F(800.0)), (PORTER | 3, "spawnflags", V::F(1.0))], Call::TouchBy("trigger_push_touch", PORTER | 3, 2)),
            // Telefrags: player 3 standing where player 2 lands, then
            // player 4 by a dying player 2 (the telefragger gibbed),
            // then a dying telefragger in a box grown over the map.
            ("telefrag, stood together, at once", vec![], Call::MoveTo(3, 2, [0.0; 3])),
            ("telefrag", vec![], Call::Args("teleport_death", 2, &[[E2, 0.0, 0.0], [E4, 0.0, 0.0], [E2, 0.0, 0.0], [0.0; 3], [0.0; 3], [10000.0, 0.0, 0.0]])),
            ("telefrag, stood together again, at once", vec![], Call::MoveTo(4, 2, [0.0; 3])),
            ("telefrag, a dying player", vec![(2, "health", V::F(0.5))], Call::Args("teleport_death", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [E4, 0.0, 0.0], [0.0; 3], [0.0; 3], [50.0, 0.0, 0.0]])),
            ("telefrag, a dying telefragger, over the map", vec![(2, "health", V::F(0.5))], Call::Args("teleport_death", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [E2, 0.0, 0.0], [-20000.0; 3], [20000.0; 3], [30.0, 0.0, 0.0]])),
            ("telefrag, healed", vec![(2, "health", V::F(100.0))], Call::Args("teleport_death", 2, &[[E2, 0.0, 0.0], [E3, 0.0, 0.0], [E2, 0.0, 0.0], [0.0; 3], [0.0; 3], [30.0, 0.0, 0.0]])),
            // Targets used: the first teleporter's third target named
            // as the second (made usable, `teleport_use` taking the
            // activator's team), its message centred to player 2; once
            // a frame; seen by one client; delayed (per-player); too
            // deep; and the second teleporter killed last.
            ("targets used", vec![(0, "activator", V::Ent(2)), (0, "team_teams", V::F(1.0)), (PORTER | 2, "targetname", V::Str("player")), (PORTER | 2, "use", V::Fn("teleport_use")), (PORTER | 1, "target3", V::Str("player")), (PORTER | 1, "message", V::Str("player")), (PORTER | 1, "noise", V::Raw(0))], Call::OnSelf("trigger_use_targets", PORTER | 1)),
            ("targets used with a noise", vec![(0, "activator", V::Ent(3)), (PORTER | 1, "noise", V::Str("misc/teleport.wav"))], Call::OnSelf("trigger_use_targets", PORTER | 1)),
            ("targets used once a frame, at once", vec![(0, "activator", V::Ent(2))], Call::OnSelf("trigger_use_targets_prevent_reuse", PORTER | 1)),
            ("targets used once a frame, again", vec![(0, "activator", V::Ent(3))], Call::OnSelf("trigger_use_targets_prevent_reuse", PORTER | 1)),
            ("targets seen by another", vec![(0, "activator", V::Ent(2)), (PORTER | 2, "existsonlyfor", V::Ent(3))], Call::OnSelf("trigger_use_targets", PORTER | 1)),
            ("targets seen by the activator", vec![(0, "activator", V::Ent(2)), (PORTER | 2, "existsonlyfor", V::Ent(2))], Call::OnSelf("trigger_use_targets", PORTER | 1)),
            ("targets seen by the activator, not by the user", vec![(0, "activator", V::Ent(2)), (PORTER | 1, "existsonlyfor", V::Ent(3))], Call::OnSelf("trigger_use_targets", PORTER | 1)),
            ("targets delayed", vec![(0, "activator", V::Ent(2)), (PORTER | 2, "existsonlyfor", V::Raw(0)), (PORTER | 1, "delay", V::F(0.5)), (0, "entity_per_player_entities", V::F(1.0))], Call::OnSelf("trigger_use_targets", PORTER | 1)),
            ("targets delayed by a body", vec![(0, "activator", V::Ent(BODY | 3))], Call::OnSelf("trigger_use_targets", PORTER | 1)),
            ("targets delayed, for all", vec![(0, "activator", V::Ent(2)), (0, "entity_per_player_entities", V::F(0.0)), (PORTER | 1, "existsonlyfor", V::Raw(0))], Call::OnSelf("trigger_use_targets", PORTER | 1)),
            ("targets too deep", vec![(PORTER | 1, "delay", V::F(0.0)), (0, "trigger_use_targets_depth", V::F(33.0))], Call::OnSelf("trigger_use_targets", PORTER | 1)),
            ("targets killed", vec![(0, "trigger_use_targets_depth", V::F(0.0)), (0, "team_teams", V::F(0.0)), (PORTER | 1, "killtarget", V::Str("player"))], Call::OnSelf("trigger_use_targets", PORTER | 1)),
            // The status line: set, the same again (only the time), a
            // new text, timed out, then on an RM server (printed big,
            // split at its newline, unless the same shows long enough).
            ("status set", vec![(0, "rm_active", V::F(0.0))], Call::StrsAt("game_status_set", 2, &[[3.0; 3]], &[(0, "^2New round started\n"), (2, ""), (3, ""), (4, "")])),
            ("status set again", vec![], Call::StrsAt("game_status_set", 2, &[[3.0; 3]], &[(0, "^2New round started\n"), (2, ""), (3, ""), (4, "")])),
            ("status changed", vec![], Call::StrsAt("game_status_set", 2, &[[1.0; 3]], &[(0, "^2Awaiting players...\n"), (2, ""), (3, ""), (4, "")])),
            // Half a second: it times out in the frames after.
            ("status, short, timed out", vec![], Call::StrsAt("game_status_set", 2, &[[-0.5; 3]], &[(0, "player"), (2, ""), (3, ""), (4, "")])),
            ("status printed", vec![(0, "rm_active", V::F(1.0))], Call::StrsAt("game_status_set", 2, &[[3.0; 3]], &[(0, "^2New round started\n"), (2, ""), (3, ""), (4, "")])),
            ("status printed again, at once", vec![], Call::StrsAt("game_status_set", 2, &[[1.0; 3]], &[(0, "^2New round started\n"), (2, ""), (3, ""), (4, "")])),
            ("status printed longer", vec![], Call::StrsAt("game_status_set", 2, &[[30.0; 3]], &[(0, "^2New round started\n"), (2, ""), (3, ""), (4, "")])),
            ("status printed, one line", vec![], Call::StrsAt("game_status_set", 2, &[[3.0; 3]], &[(0, "player"), (2, ""), (3, ""), (4, "")])),
            // A mover (the first teleporter's brush, which does not move
            // by itself): sent up and turned, done at once (no speed),
            // turned on the spot, already there, then arrived (its
            // `think1` a no-op), turned back.
            ("mover sent", vec![(PORTER | 1, "ltime", V::At(0.0))], Call::FnAt("func_calc_move", PORTER | 1, &[[0.0, 0.0, 64.0], [0.0, 90.0, 0.0], [100.0; 3]], 3, "stdproc_nothing")),
            ("mover arrived", vec![], Call::OnSelf("func_calc_move_done", PORTER | 1)),
            ("mover sent, no speed", vec![], Call::FnAt("func_calc_move", PORTER | 1, &[[0.0, 0.0, 32.0], [0.0; 3], [0.0; 3]], 3, "stdproc_nothing")),
            ("mover turned on the spot", vec![(PORTER | 1, "ltime", V::At(0.0))], Call::FnAt("func_calc_move", PORTER | 1, &[[0.0, 0.0, 32.0], [0.0, 45.0, 0.0], [90.0; 3]], 3, "stdproc_nothing")),
            ("mover turned, arrived", vec![], Call::OnSelf("func_calc_move_done", PORTER | 1)),
            ("mover already there", vec![], Call::FnAt("func_calc_move", PORTER | 1, &[[0.0, 0.0, 32.0], [0.0, 45.0, 0.0], [90.0; 3]], 3, "stdproc_nothing")),
            ("mover back, slow", vec![], Call::FnAt("func_calc_move", PORTER | 1, &[[0.0, 0.0, 0.0], [0.0; 3], [0.001; 3]], 3, "stdproc_nothing")),
            ("mover back, arrived", vec![], Call::OnSelf("func_calc_move_done", PORTER | 1)),
            // Client helpers: the third-person view, commands and cvar
            // requests sent (RM too), client ids, cvar texts freed, the
            // body's model forgotten (after a DLC too), the spectators'
            // note, spectating on, kicked spectators (a player, not
            // yet), a spawn point used, the settings entity, a respawn.
            ("third view set", vec![], Call::Args("thirdview_set", 2, &[[E2, 0.0, 0.0], [2.0; 3], [50.0; 3], [20.0; 3]])),
            ("client stuff sent", vec![], Call::Args("client_send_stuff", 2, &[[E2, 0.0, 0.0]])),
            ("client cvars requested", vec![(0, "rm_active", V::F(0.0))], Call::Args("client_cvars_request_send", 2, &[[E2, 0.0, 0.0]])),
            ("client cvars requested, RM", vec![(0, "rm_active", V::F(1.0))], Call::Args("client_cvars_request_send", 2, &[[E2, 0.0, 0.0]])),
            ("client id valid", vec![], Call::StrArgs("client_id_is_valid", 2, &[], "0123456789ABCDEF")),
            ("client id too short", vec![], Call::StrArgs("client_id_is_valid", 2, &[], "player")),
            ("client id not hexadecimal", vec![], Call::StrArgs("client_id_is_valid", 2, &[], "aaaaaaaazzzzzzzz")),
            ("client cvars freed", vec![], Call::OnSelf("client_cvars_free", 2)),
            ("body model forgotten", vec![], Call::Args("player_body_reset", 2, &[[E2, 0.0, 0.0]])),
            ("body model forgotten, no body", vec![], Call::Args("player_body_reset", 2, &[[0.0; 3]])),
            ("body after a DLC", vec![], Call::OnSelf("player_body_dlc_reset", BODY | 2)),
            ("spectator note kept", vec![], Call::OnSelf("spectator_init", 2)),
            ("spectator note made", vec![(0, "spectator_note", V::Raw(0))], Call::OnSelf("spectator_init", 2)),
            ("spectating, another", vec![(2, "clientcamera", V::Ent(3))], Call::OnSelf("spectator_player_start", 2)),
            ("spectating, itself", vec![(2, "clientcamera", V::Ent(2))], Call::OnSelf("spectator_player_start", 2)),
            ("spectator block, a player", vec![], Call::OnSelf("client_check_spectator_block", 2)),
            ("spectator block, not yet, at once", vec![(2, "classname", V::Str("observer")), (2, "spectatortime", V::At(0.0)), (0, "g_maxplayers_spectator_blocktime", V::F(1000.0))], Call::OnSelf("client_check_spectator_block", 2)),
            ("spectator block, a spectator, not yet", vec![(2, "classname", V::Str("spectator"))], Call::OnSelf("client_check_spectator_block", 2)),
            ("spectator block, back", vec![(2, "classname", V::Str("player"))], Call::OnSelf("client_check_spectator_block", 2)),
            // At once, and the teams and spawns back right after: in teams
            // with team spawns used, `world_check_rules` would end the
            // match once players die (its intermission then loading the
            // next map).
            ("spawn point used, at once", vec![(0, "team_teams", V::F(1.0)), (0, "spawn_have_team_spawns", V::F(1.0)), (0, "activator", V::Ent(2))], Call::OnSelf("spawnpoint_use", PORTER | 1)),
            ("spawn point used, no team spawns", vec![(0, "spawn_have_team_spawns", V::F(0.0)), (0, "activator", V::Ent(3))], Call::OnSelf("spawnpoint_use", PORTER | 1)),
            ("spawn point used, no teams", vec![(0, "team_teams", V::F(0.0)), (0, "spawn_has_been_used", V::F(0.0)), (0, "activator", V::Ent(2))], Call::OnSelf("spawnpoint_use", PORTER | 1)),
            ("settings entity", vec![(0, "team_teams", V::F(0.0))], Call::OnSelf("client_init_spawn", 2)),
            ("spawn spot chosen", vec![], Call::OnSelf("player_spawn_spot", 2)),
            ("respawned", vec![], Call::OnSelf("player_respawn", 2)),
            // Messages: a HUD message with no, two and three arguments
            // (its type cut to 4 bits), the announcer (a bot: only the
            // watchers looked for), a kill-feed line (a client, the
            // world), chat from the server, a command's answer (to a
            // client, to the console), the flood check (more than 8,
            // during a timeout's countdown, a new frame), the net
            // writers, the address cleared and a chat bubble.
            ("printed to", vec![], Call::StrsAt("print_to", 2, &[[E2, 0.0, 0.0], [18.0; 3]], &[(2, "player"), (3, ""), (4, ""), (5, "")])),
            ("printed to, two arguments", vec![], Call::StrsAt("print_to", 2, &[[E2, 0.0, 0.0], [2.0; 3]], &[(2, "player"), (3, "player"), (4, "player"), (5, "")])),
            ("printed to, three arguments", vec![], Call::StrsAt("print_to", 2, &[[E2, 0.0, 0.0], [5.0; 3]], &[(2, "player"), (3, ""), (4, ""), (5, "player")])),
            ("announced", vec![(0, "g_announcer_print", V::F(1.0)), (2, "announcetime", V::F(0.0))], Call::StrsAt("announce", 2, &[[E2, 0.0, 0.0]], &[(1, "misc/talk.wav"), (2, "player")])),
            ("announced, forced", vec![(0, "rm_active", V::F(1.0))], Call::StrsAt("announce_force", 2, &[[E2, 0.0, 0.0]], &[(1, "misc/talk.wav"), (2, "player")])),
            ("announced, too soon", vec![(0, "rm_active", V::F(0.0)), (2, "announcetime", V::At(10.0))], Call::StrsAt("announce", 2, &[[E2, 0.0, 0.0]], &[(1, "misc/talk.wav"), (2, "player")])),
            ("kill feed", vec![], Call::Args("notification", 2, &[[E2, 0.0, 0.0], [67.0; 3], [7.0; 3], [E3, 0.0, 0.0]])),
            ("kill feed, the world", vec![], Call::Args("notification", 2, &[[0.0; 3], [3.0; 3], [7.0; 3], [E3, 0.0, 0.0]])),
            ("chat printed", vec![], Call::StrArgs("chat_print", 2, &[], "player")),
            ("command answered", vec![], Call::StrArgs("cmd_print_to", 2, &[[E2, 0.0, 0.0]], "player")),
            ("command answered, console", vec![], Call::StrArgs("cmd_print_to", 2, &[[0.0; 3]], "player")),
            ("flood, at once", vec![(0, "timeout_status", V::F(0.0)), (2, "cmd_floodtime", V::At(0.0)), (2, "cmd_floodcount", V::F(8.0))], Call::OnSelf("cmd_floodcheck", 2)),
            ("flood, in a countdown, at once", vec![(0, "timeout_status", V::F(2.0))], Call::OnSelf("cmd_floodcheck", 2)),
            ("flood, a new frame", vec![(0, "timeout_status", V::F(0.0)), (2, "cmd_floodtime", V::At(-1.0))], Call::OnSelf("cmd_floodcheck", 2)),
            ("written, a 24-bit number", vec![], Call::Args("net_write_int24", 2, &[[0.0; 3], [70000.0; 3]])),
            ("written, a negative 24-bit number", vec![], Call::Args("net_write_int24", 2, &[[0.0; 3], [-300.0; 3]])),
            ("written, a colour", vec![], Call::Args("net_write_color", 2, &[[0.0; 3], [0.5, 2.0, -1.0]])),
            ("written, a vector", vec![], Call::Args("net_write_vector", 2, &[[0.0; 3], [1.5, -2.0, 3000.0]])),
            ("address cleared", vec![], Call::OnSelf("net_ip_clean", 2)),
            ("chat bubble spawned", vec![], Call::OnSelf("chat_bubble_spawn", 2)),
            // Match flow: the scores registered again as at the start
            // (RM: the play time too) and set up, the winners marked
            // (set, added), a team's waiting client spawned, the team
            // note by team, a game type's setting, the warmup's end not
            // reached and a player equipped for it (all guns).
            ("scores registered again", vec![(0, "rm_active", V::F(1.0))], Call::Args("score_basics", 2, &[[8.0; 3], [8.0; 3], [1.0; 3]])),
            ("scores set up", vec![], Call::OnSelf("score_basics_end", 2)),
            ("winners set", vec![(2, "frags", V::F(3.0)), (3, "frags", V::F(1.0))], Call::FieldAt("world_winners_set", 2, &[[3.0; 3]], 0, "frags")),
            ("winners added", vec![], Call::FieldAt("world_winners_add", 2, &[[1.0; 3]], 0, "frags")),
            ("team spawned", vec![(3, "classname", V::Str("observer")), (3, "team", V::F(5.0))], Call::Args("team_spawn_players", 2, &[[5.0; 3]])),
            ("team note, red", vec![(PORTER | 1, "cnt", V::F(5.0)), (2, "team", V::F(5.0))], Call::TouchBy("team_note_customize", PORTER | 1, 2)),
            ("team note, blue", vec![(2, "team", V::F(14.0))], Call::TouchBy("team_note_customize", PORTER | 1, 2)),
            ("team note, none", vec![(2, "team", V::F(0.0))], Call::TouchBy("team_note_customize", PORTER | 1, 2)),
            ("game type setting", vec![], Call::Strs("game_type_value", 2, &["timelimit"])),
            ("game type setting, unknown", vec![], Call::Strs("game_type_value", 2, &["player"])),
            // Its next hook is set only when warmup is on (`g_warmup`).
            // No match limit either (a case before may set `timelimit`,
            // and the game's time may be past it by then).
            ("warmup, no match limit", vec![], Call::Strs("vm_cvar_set", 0, &["timelimit", "0"])),
            ("warmup going on", vec![(0, "warmup_server_frame_next", V::Fn("stdproc_nothing")), (0, "warmup_active", V::F(1.0)), (0, "g_warmup_limit", V::F(1.0e9))], Call::OnSelf("warmup_server_frame", 2)),
            ("warmup, no limit", vec![(0, "g_warmup_limit", V::F(0.0))], Call::OnSelf("warmup_server_frame", 2)),
            ("warmup equipped", vec![(0, "warmup_player_equip_handle_next", V::Fn("stdproc_false")), (0, "g_warmup_allguns", V::F(1.0))], Call::OnSelf("warmup_player_equip_handle", 2)),
            ("warmup over, not equipped", vec![(0, "warmup_active", V::F(0.0)), (0, "g_warmup_allguns", V::F(0.0))], Call::OnSelf("warmup_player_equip_handle", 2)),
            // Team choice: no team game; then (at once, a team game)
            // its own team, forced to the best, the smallest drawn
            // (bots counting less), and back to no teams.
            ("team joined, no teams", vec![(0, "team_teams", V::F(0.0))], Call::Args("team_join_best", 2, &[[E2, 0.0, 0.0], [0.0; 3]])),
            ("team joined, its own, at once", vec![(0, "team_teams", V::F(2.0)), (2, "team", V::F(5.0))], Call::Args("team_join_best", 2, &[[E2, 0.0, 0.0], [0.0; 3]])),
            ("team joined, forced, at once", vec![], Call::Args("team_join_best", 2, &[[E2, 0.0, 0.0], [1.0; 3]])),
            ("team smallest, at once", vec![(0, "bot_would_leave", V::F(1.0))], Call::Args("team_find_smallest", 2, &[[E2, 0.0, 0.0]])),
            ("team smallest, a bot's, at once", vec![(0, "bot_would_leave", V::F(0.0)), (2, "team", V::F(14.0))], Call::Args("team_find_smallest", 2, &[[E3, 0.0, 0.0]])),
            ("team joined, back to none", vec![(0, "team_teams", V::F(0.0))], Call::Args("team_join_best", 2, &[[E2, 0.0, 0.0], [0.0; 3]])),
            // Team names and colours, by team and for none; the
            // unbalanced-teams note's text (with and without an
            // autobalance due), its wait and its end; a client's colour
            // change (kept in team games); the allowed teams.
            ("team name", vec![], Call::Args("team_name", 2, &[[5.0; 3]])),
            ("team name, coloured", vec![], Call::Args("team_colored_name", 2, &[[13.0; 3]])),
            ("team name, none", vec![], Call::Args("team_colored_name", 2, &[[0.0; 3]])),
            ("team name by number", vec![], Call::Args("team_name_by_no", 2, &[[3.0; 3]])),
            ("team name by number, none", vec![], Call::Args("team_name_by_no", 2, &[[7.0; 3]])),
            ("team colour", vec![], Call::Args("team_color", 2, &[[14.0; 3]])),
            ("team colour, none", vec![], Call::Args("team_color", 2, &[[1.0; 3]])),
            ("team colour tint", vec![], Call::Args("team_colormod", 2, &[[10.0; 3]])),
            ("team colour tint, none", vec![], Call::Args("team_colormod", 2, &[[2.0; 3]])),
            ("team from index", vec![], Call::Args("team_from_index", 2, &[[2.0; 3]])),
            ("team from index, none", vec![], Call::Args("team_from_index", 2, &[[4.0; 3]])),
            ("team note text", vec![(PORTER | 2, "dmg", V::At(4.2))], Call::OnSelf("team_note_message", PORTER | 2)),
            ("team note text, no autobalance, at once", vec![(PORTER | 2, "dmg", V::F(0.0))], Call::OnSelf("team_note_message", PORTER | 2)),
            ("team note waiting, at once", vec![(PORTER | 2, "message", V::F(0.0)), (PORTER | 1, "dmg", V::At(5.0))], Call::OnSelf("team_note_think", PORTER | 1)),
            ("team note reset", vec![(PORTER | 1, "nextthink", V::F(0.0)), (PORTER | 1, "SendFlags", V::F(0.0))], Call::OnSelf("team_note_reset", 2)),
            ("team note due", vec![(PORTER | 1, "dmg", V::F(0.0))], Call::OnSelf("team_note_think", PORTER | 1)),
            ("team note removed, none", vec![], Call::OnSelf("team_note_remove", 2)),
            ("colour changed", vec![], Call::Args("SV_ChangeTeam", 2, &[[17.0; 3]])),
            ("colour kept, teams, at once", vec![(0, "team_teams", V::F(2.0))], Call::Args("SV_ChangeTeam", 2, &[[34.0; 3]])),
            ("teams counted, at once", vec![], Call::Args("team_teams_set_count", 2, &[[3.0; 3]])),
            ("teams allowed, at once", vec![(0, "at4", V::F(0.0))], Call::Args("team_teams_set_allowed", 2, &[[10.0; 3]])),
            ("teams counted, none", vec![], Call::Args("team_teams_set_count", 2, &[[0.0; 3]])),
            // Team balance: two teams, three players red: the note
            // shown (and customised for each client in the frames
            // after), then with an autobalance due, then forced (a
            // player moved); one team only; the intermission, ranked
            // balance and bots against humans skip it; the note removed.
            ("balance, note", vec![(0, "team_teams", V::F(2.0)), (0, "at1", V::F(1.0)), (0, "at2", V::F(1.0)), (0, "at3", V::F(0.0)), (0, "at4", V::F(0.0)), (0, "g_balance_teams_force", V::F(0.0)), (0, "bot_vs_human", V::F(0.0)), (2, "team", V::F(5.0)), (3, "team", V::F(5.0)), (4, "team", V::F(5.0))], Call::Args("team_balance_audit", 2, &[[0.0; 3]])),
            ("balance, autobalance due, at once", vec![(0, "g_balance_teams_force", V::F(10.0))], Call::Args("team_balance_audit", 2, &[[0.0; 3]])),
            ("balance forced", vec![], Call::Args("team_balance_audit", 2, &[[1.0; 3]])),
            ("balance, one team, at once", vec![(0, "g_balance_teams_force", V::F(0.0)), (0, "at2", V::F(0.0))], Call::Args("team_balance_audit", 2, &[[0.0; 3]])),
            ("balance, intermission, at once", vec![(0, "at2", V::F(1.0)), (0, "map_intermission_running", V::F(1.0))], Call::Args("team_balance_audit", 2, &[[1.0; 3]])),
            ("balance, ranked, at once", vec![(0, "map_intermission_running", V::F(0.0)), (0, "g_balance_teams_use_rank", V::F(1.0)), (0, "rank_available", V::F(1.0))], Call::Args("team_balance_audit", 2, &[[1.0; 3]])),
            ("balance, bots against humans, at once", vec![(0, "g_balance_teams_use_rank", V::F(0.0)), (0, "bot_vs_human", V::F(1.0))], Call::Args("team_balance_audit", 2, &[[1.0; 3]])),
            ("team note removed", vec![(0, "bot_vs_human", V::F(0.0))], Call::OnSelf("team_note_remove", 2)),
            ("teams counted, none again", vec![], Call::Args("team_teams_set_count", 2, &[[0.0; 3]])),
            // Team changes in two teams: to a team not allowed; refused
            // in a campaign and when banned; refused to a larger team;
            // forced past the balance (the player killed); a spectator
            // brought in; to the same team; balanced afterwards.
            ("team change, not allowed, at once", vec![(0, "team_teams", V::F(2.0)), (0, "at1", V::F(1.0)), (0, "at2", V::F(1.0)), (0, "at3", V::F(0.0)), (0, "at4", V::F(0.0)), (0, "g_balance_teams_force", V::F(0.0)), (2, "team", V::F(5.0)), (3, "team", V::F(5.0)), (4, "team", V::F(14.0))], Call::Args("team_change", 2, &[[E2, 0.0, 0.0], [13.0; 3], [0.0; 3]])),
            ("team change, campaign, at once", vec![(0, "g_campaign", V::F(1.0))], Call::Args("team_change", 2, &[[E2, 0.0, 0.0], [14.0; 3], [0.0; 3]])),
            ("team change, banned, at once", vec![(0, "g_campaign", V::F(0.0)), (0, "g_changeteam_banned", V::F(1.0)), (2, "wasplayer", V::F(1.0))], Call::Args("team_change", 2, &[[E2, 0.0, 0.0], [14.0; 3], [0.0; 3]])),
            ("team change, larger team, at once", vec![(0, "g_changeteam_banned", V::F(0.0)), (0, "g_balance_teams_prevent_imbalance", V::F(1.0))], Call::Args("team_change", 2, &[[E4, 0.0, 0.0], [5.0; 3], [0.0; 3]])),
            ("team change, ranked, larger team, at once", vec![(0, "g_balance_teams_use_rank", V::F(1.0)), (0, "rank_available", V::F(1.0))], Call::Args("team_change", 2, &[[E4, 0.0, 0.0], [5.0; 3], [0.0; 3]])),
            ("team change, balanced", vec![(0, "g_balance_teams_use_rank", V::F(0.0))], Call::Args("team_change", 2, &[[E3, 0.0, 0.0], [14.0; 3], [0.0; 3]])),
            ("team change, past the balance", vec![(2, "deadflag", V::F(0.0)), (2, "health", V::F(100.0))], Call::Args("team_change", 2, &[[E2, 0.0, 0.0], [14.0; 3], [1.0; 3]])),
            ("team change, same team, at once", vec![], Call::Args("team_change", 2, &[[E2, 0.0, 0.0], [14.0; 3], [0.0; 3]])),
            ("team change, a spectator", vec![(0, "g_balance_teams_prevent_imbalance", V::F(0.0)), (4, "classname", V::Str("observer")), (4, "team", V::F(0.0))], Call::Args("team_change", 2, &[[E4, 0.0, 0.0], [5.0; 3], [0.0; 3]])),
            ("teams counted, none after changes", vec![], Call::Args("team_teams_set_count", 2, &[[0.0; 3]])),
            // A player moved out of red: the worst scoring, the best,
            // one at random; no smallest team, no one to move, a team
            // number out of range.
            ("shuffle, worst", vec![(0, "team1", V::F(3.0)), (0, "team2", V::F(0.0)), (0, "team3", V::F(-1.0)), (0, "team4", V::F(-1.0)), (0, "g_balance_teams_movetype", V::F(0.0)), (2, "team", V::F(5.0)), (3, "team", V::F(5.0)), (2, "deadflag", V::F(0.0)), (2, "health", V::F(100.0)), (3, "deadflag", V::F(0.0)), (3, "health", V::F(100.0))], Call::Args("team_shuffle_player_out", 2, &[[1.0; 3]])),
            ("shuffle, best", vec![(0, "team1", V::F(3.0)), (0, "team2", V::F(0.0)), (0, "g_balance_teams_movetype", V::F(2.0)), (2, "team", V::F(5.0)), (3, "team", V::F(5.0))], Call::Args("team_shuffle_player_out", 2, &[[1.0; 3]])),
            ("shuffle, random", vec![(0, "team1", V::F(3.0)), (0, "team2", V::F(0.0)), (0, "g_balance_teams_movetype", V::F(1.0)), (2, "team", V::F(5.0)), (3, "team", V::F(5.0))], Call::Args("team_shuffle_player_out", 2, &[[1.0; 3]])),
            ("shuffle, no smallest, at once", vec![(0, "team1", V::F(-1.0)), (0, "team2", V::F(-1.0)), (0, "g_balance_teams_movetype", V::F(0.0))], Call::Args("team_shuffle_player_out", 2, &[[1.0; 3]])),
            ("shuffle, no one, at once", vec![(0, "team1", V::F(3.0)), (0, "team2", V::F(0.0))], Call::Args("team_shuffle_player_out", 2, &[[3.0; 3]])),
            ("shuffle, team out of range, at once", vec![], Call::Args("team_shuffle_player_out", 2, &[[7.0; 3]])),
            ("shuffle, blue gains", vec![(0, "team1", V::F(0.0)), (0, "team2", V::F(3.0)), (4, "team", V::F(14.0))], Call::Args("team_shuffle_player_out", 2, &[[2.0; 3]])),
            ("vector packed, none", vec![], Call::Args("net_compress_vec", 2, &[[0.0, 0.0, 0.0]])),
            ("vector packed, straight down", vec![], Call::Args("net_compress_vec", 2, &[[0.0, 0.0, -300.0]])),
            ("vector packed, straight up", vec![], Call::Args("net_compress_vec", 2, &[[0.0, 0.0, 7.5]])),
            ("vector packed, backward", vec![], Call::Args("net_compress_vec", 2, &[[-1000.0, -0.5, -999.0]])),
            // Dodging: off, a first tap, released, a second tap (a
            // dodge), too soon, sideways with the sound, a diagonal, in
            // water, frozen (allowed or not), dead, off the ground.
            ("dodging, off", vec![(0, "g_dodging", V::F(0.0))], Call::OnSelf("physics_dodging", 2)),
            ("dodging, a first tap", vec![(0, "g_dodging", V::F(1.0)), (0, "physics_deadflag", V::F(0.0)), (2, "last_dodging_time", V::F(0.0)), (0, "physics_flags", V::F(512.0)), (0, "physics_movement", V::F(100.0)), (2, "lastkeys", V::F(0.0)), (2, "last_FORWARD_KEY_time", V::F(0.0))], Call::OnSelf("physics_dodging", 2)),
            ("dodging, released", vec![(0, "physics_movement", V::F(0.0))], Call::OnSelf("physics_dodging", 2)),
            ("dodging, a second tap", vec![(0, "physics_movement", V::F(100.0)), (2, "last_FORWARD_KEY_time", V::F(0.1))], Call::OnSelf("physics_dodging", 2)),
            ("dodging, too soon", vec![], Call::OnSelf("physics_dodging", 2)),
            ("dodging, sideways", vec![(2, "last_dodging_time", V::F(0.0)), (0, "physics_flags", V::F(512.0)), (0, "physics_movement", V::F(0.0)), (0, "physics_movement_y", V::F(-50.0)), (2, "lastkeys", V::F(0.0)), (2, "last_LEFT_KEY_time", V::F(0.1)), (0, "g_dodging_sound", V::F(1.0))], Call::OnSelf("physics_dodging", 2)),
            ("dodging, a diagonal", vec![(2, "last_dodging_time", V::F(0.0)), (0, "physics_flags", V::F(512.0)), (0, "physics_movement", V::F(-30.0)), (2, "lastkeys", V::F(0.0)), (2, "last_BACKWARD_KEY_time", V::F(0.1)), (2, "last_LEFT_KEY_time", V::F(0.1)), (0, "g_dodging_sound", V::F(0.0))], Call::OnSelf("physics_dodging", 2)),
            ("dodging, right then", vec![(2, "last_dodging_time", V::F(0.0)), (0, "physics_movement", V::F(0.0)), (0, "physics_movement_y", V::F(70.0)), (2, "last_RIGHT_KEY_time", V::F(0.1))], Call::OnSelf("physics_dodging", 2)),
            ("dodging, in water", vec![(2, "last_dodging_time", V::F(0.0)), (2, "lastkeys", V::F(0.0)), (0, "physics_waterlevel", V::F(2.0))], Call::OnSelf("physics_dodging", 2)),
            ("dodging, frozen", vec![(0, "physics_waterlevel", V::F(0.0)), (0, "physics_deadflag", V::F(5.0)), (0, "g_dodging", V::F(0.0)), (0, "g_dodging_frozen", V::F(1.0)), (2, "last_dodging_time", V::F(0.0)), (0, "physics_flags", V::F(512.0))], Call::OnSelf("physics_dodging", 2)),
            ("dodging, frozen, not allowed", vec![(0, "g_dodging_frozen", V::F(0.0)), (2, "last_dodging_time", V::F(0.0))], Call::OnSelf("physics_dodging", 2)),
            ("dodging, dead", vec![(0, "g_dodging", V::F(1.0)), (0, "physics_deadflag", V::F(1.0))], Call::OnSelf("physics_dodging", 2)),
            ("dodging, off the ground", vec![(0, "physics_deadflag", V::F(0.0)), (0, "physics_flags", V::F(0.0))], Call::OnSelf("physics_dodging", 2)),
            ("dodging, back", vec![(0, "g_dodging", V::F(0.0)), (0, "physics_movement", V::F(0.0)), (0, "physics_movement_y", V::F(0.0)), (2, "last_dodging_time", V::F(0.0)), (2, "lastkeys", V::F(0.0))], Call::OnSelf("physics_dodging", 2)),
            // Unstuck: not stuck, moved back from above, and from far
            // under the map.
            ("unstuck, not stuck", vec![], Call::OnSelf("physics_unstuck", 2)),
            ("unstuck to, above", vec![], Call::Args("physics_unstuck_to", 2, &[[0.0, 0.0, 10.0]])),
            ("unstuck to, far under", vec![], Call::Args("physics_unstuck_to", 2, &[[0.0, 0.0, -100000.0]])),
            // Footsteps (off by default, so called here, chained to the
            // frame's hooks): player 2 running on the ground, wading
            // (no sound), then stepping, then too soon.
            ("footsteps, wading", vec![(0, "footsteps_world_frame_start_next", V::Global("plugin_chain_world_frame_start")), (2, "velocity_x", V::F(400.0)), (2, "lastground", V::At(0.0)), (2, "nextstep", V::F(0.0)), (2, "waterlevel", V::F(1.0))], Call::OnSelf("footsteps_world_frame_start", 2)),
            ("footsteps, a step", vec![(2, "flags", V::F(520.0)), (2, "deadflag", V::F(0.0)), (2, "velocity_x", V::F(400.0)), (2, "lastground", V::At(0.0)), (2, "nextstep", V::F(0.0)), (2, "waterlevel", V::F(0.0))], Call::OnSelf("footsteps_world_frame_start", 2)),
            ("footsteps, too soon", vec![(2, "velocity_x", V::F(400.0)), (2, "lastground", V::At(0.0)), (2, "nextstep", V::At(1.0))], Call::OnSelf("footsteps_world_frame_start", 2)),
            ("footsteps, the map over", vec![(0, "map_finished", V::F(1.0)), (2, "nextstep", V::F(0.0))], Call::OnSelf("footsteps_world_frame_start", 2)),
            ("footsteps, back", vec![(0, "map_finished", V::F(0.0)), (2, "velocity_x", V::F(0.0))], Call::OnSelf("footsteps_world_frame_start", 2)),
            // The stats report: turned on (`stat_init`, its database),
            // player 2 added under an id, its index and score looked up,
            // an unknown id and index; then off again.
            ("stats on, at once", vec![], Call::Strs("vm_cvar_set", 2, &["sv_stat", "1"])),
            ("stats started, at once", vec![], Call::OnSelf("stat_init", 2)),
            ("stats, player 2 added, at once", vec![(2, "clid", V::Str("BOTCLIENTID"))], Call::Args("stat_player_add", 2, &[[E2, 0.0, 0.0]])),
            ("stats, index by id", vec![], Call::Strs("stat_player_index_by_id", 2, &["BOTCLIENTID"])),
            ("stats, index by unknown id", vec![], Call::Strs("stat_player_index_by_id", 2, &["sv_stat"])),
            ("stats, score", vec![], Call::Args("stat_player_score", 2, &[[0.0; 3]])),
            ("stats, unknown score", vec![], Call::Args("stat_player_score", 2, &[[7.0; 3]])),
            ("stats off, at once", vec![(0, "stat_db", V::F(-1.0))], Call::Strs("vm_cvar_set", 2, &["sv_stat", "0"])),
            // Physics abilities on a player's physics entity (only real
            // clients have one: the first teleporter stands in for it
            // here, not a player, whose `abilities` the ability classes
            // use), given,
            // the same again (no new send), taken away; then none.
            ("abilities given, at once", vec![(2, "player_physic", V::Ent(PORTER | 1)), (PORTER | 1, "abilities", V::F(0.0)), (PORTER | 1, "SendFlags", V::F(0.0))], Call::StrAt("physics_ability_init", 2, &[[E2, 0.0, 0.0], [1.0; 3]], 1, " dodging ")),
            ("abilities given again, at once", vec![(PORTER | 1, "SendFlags", V::F(0.0))], Call::StrAt("physics_ability_init", 2, &[[E2, 0.0, 0.0], [1.0; 3]], 1, " dodging ")),
            ("abilities taken, at once", vec![], Call::StrAt("physics_ability_init", 2, &[[E2, 0.0, 0.0], [0.0; 3]], 1, " dodging ")),
            ("abilities, no physics entity", vec![(2, "player_physic", V::Ent(0)), (PORTER | 1, "abilities", V::F(0.0)), (PORTER | 1, "SendFlags", V::F(0.0))], Call::StrAt("physics_ability_init", 2, &[[E2, 0.0, 0.0], [1.0; 3]], 1, " dodging ")),
            // Hurt in a `nodrop` brush (only corpses) and on the sky:
            // off, on, and a living player in `nodrop`. The corpse keeps
            // its health high: gibbed, it would leave the cases after an
            // observer; and dead between frames, it would lose its weapon
            // (the first two cases "at once", the third alive again).
            // The damage hook's next is `max` since the friction cases
            // (set again here, for a run of these cases alone).
            ("nodrop, off, at once", vec![(0, "physics_player_damage_handle_next", V::Fn("max")), (0, "g_nodropdamage", V::F(0.0)), (2, "deadflag", V::F(1.0))], Call::OnSelf("physics_in_nodrop", 2)),
            ("nodrop, a corpse, at once", vec![(0, "g_nodropdamage", V::F(25.0)), (2, "health", V::F(150.0))], Call::OnSelf("physics_in_nodrop", 2)),
            ("nodrop, alive", vec![(2, "deadflag", V::F(0.0)), (2, "health", V::F(150.0))], Call::OnSelf("physics_in_nodrop", 2)),
            ("sky, off", vec![(0, "g_nodropdamage", V::F(0.0)), (0, "g_steponskydamage", V::F(0.0))], Call::OnSelf("physics_step_on_sky", 2)),
            ("sky, on", vec![(0, "g_steponskydamage", V::F(30.0)), (2, "health", V::F(150.0))], Call::OnSelf("physics_step_on_sky", 2)),
            ("sky, back off", vec![(0, "g_steponskydamage", V::F(0.0)), (2, "health", V::F(150.0))], Call::OnSelf("physics_step_on_sky", 2)),
            ("ammo, the weapon frame low", vec![(0, "g_weapon_ammo_shells_low", V::F(2.0)), (2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(3.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (WEAPON | 2, "state", V::F(4.0)), (2, "ammo_shells", V::F(2.0)), (2, "ammo_nails", V::F(2.0)), (2, "ammo_rockets", V::F(2.0)), (2, "ammo_cells", V::F(2.0)), (2, "button0", V::F(1.0))], Call::WeaponFrame(2)),
            ("ammo, the weapon frame empty", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(257.0)), (2, "weapon", V::F(9.0)), (2, "switchweapon", V::F(9.0)), (WEAPON | 2, "state", V::F(4.0)), (2, "ammo_shells", V::F(0.0)), (2, "ammo_nails", V::F(0.0)), (2, "ammo_rockets", V::F(0.0)), (2, "ammo_cells", V::F(0.0)), (2, "button0", V::F(1.0))], Call::WeaponFrame(2)),
            ("ammo, the weapon frame full", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(3.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (WEAPON | 2, "state", V::F(4.0)), (2, "ammo_shells", V::F(50.0)), (2, "ammo_nails", V::F(50.0)), (2, "ammo_rockets", V::F(50.0)), (2, "ammo_cells", V::F(50.0)), (2, "button0", V::F(0.0))], Call::WeaponFrame(2)),
            // A shot's start and direction (`weapon_setup_shotdir`).
            ("shot direction, plain", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0))], Call::Args("weapon_setup_shotdir", 2, &[[E2, 0.0, 0.0], [1.0, 0.0, 0.0], [2.0; 3], [0.0; 3], [0.0; 3]])),
            ("shot direction, counted", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "lastshot_time", V::At(-1.0))], Call::Args("weapon_setup_shotdir", 2, &[[E2, 0.0, 0.0], [0.6, 0.8, 0.0], [3.0; 3], [0.0; 3], [1.0; 3]])),
            ("shot direction, offset gun", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (WEAPON | 2, "movedir_x", V::F(5.0)), (WEAPON | 2, "movedir_y", V::F(3.0)), (WEAPON | 2, "movedir_z", V::F(-2.0)), (WEAPON | 2, "shotorg_visual_y", V::F(4.0)), (WEAPON | 2, "shotorg_visual_z", V::F(-1.5))], Call::Args("weapon_setup_shotdir", 2, &[[E2, 0.0, 0.0], [0.0, 0.6, 0.8], [1.0; 3], [0.0; 3], [0.0; 3]])),
            ("shot direction, gun behind", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (WEAPON | 2, "movedir_x", V::F(-1.0))], Call::Args("weapon_setup_shotdir", 2, &[[E2, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0; 3], [0.0; 3], [0.0; 3]])),
            ("shot direction, in a wall", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (WEAPON | 2, "movedir_x", V::F(5000.0)), (WEAPON | 2, "movedir_y", V::F(3000.0)), (WEAPON | 2, "movedir_z", V::F(-500.0))], Call::Args("weapon_setup_shotdir", 2, &[[E2, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0; 3], [0.0; 3], [0.0; 3]])),
            ("shot direction, no recoil", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (0, "g_norecoil", V::F(1.0))], Call::Args("weapon_setup_shotdir", 2, &[[E2, 0.0, 0.0], [1.0, 0.0, 0.0], [4.0; 3], [0.0; 3], [0.0; 3]])),
            ("shot direction, kicked again", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (0, "g_norecoil", V::F(0.0)), (2, "punchangle_x", V::F(-1.0))], Call::Args("weapon_setup_shotdir", 2, &[[E2, 0.0, 0.0], [1.0, 0.0, 0.0], [4.0; 3], [0.0; 3], [0.0; 3]])),
            ("shot direction, extra recoil", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (0, "g_recoil_extra", V::F(1.5)), (0, "g_recoil_extra_spread", V::F(0.02)), (2, "punchangle_x", V::F(-3.0)), (2, "flags", V::F(512.0)), (2, "crouch", V::F(0.0))], Call::Args("weapon_setup_shotdir", 2, &[[E2, 0.0, 0.0], [0.6, 0.8, 0.0], [4.0; 3], [0.0; 3], [0.0; 3]])),
            ("shot direction, extra recoil, crouching", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (0, "g_recoil_extra_spread_crouch_factor", V::F(0.5)), (0, "g_recoil_extra_crouch_factor", V::F(0.25)), (2, "punchangle_x", V::F(-3.0)), (2, "flags", V::F(512.0)), (2, "crouch", V::F(1.0))], Call::Args("weapon_setup_shotdir", 2, &[[E2, 0.0, 0.0], [0.6, 0.8, 0.0], [4.0; 3], [0.0; 3], [0.0; 3]])),
            ("shot direction, extra recoil, flying", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (0, "g_recoil_extra_spread_fly_factor", V::F(2.0)), (0, "g_recoil_extra_fly_factor", V::F(3.0)), (2, "punchangle_x", V::F(-3.0)), (2, "flags", V::F(0.0)), (2, "crouch", V::F(0.0))], Call::Args("weapon_setup_shotdir", 2, &[[E2, 0.0, 0.0], [0.6, 0.8, 0.0], [4.0; 3], [0.0; 3], [0.0; 3]])),
            ("shot direction, extra recoil, offset gun", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (WEAPON | 2, "movedir_x", V::F(5.0)), (2, "punchangle_x", V::F(-20.0))], Call::Args("weapon_setup_shotdir", 2, &[[E2, 0.0, 0.0], [0.0, 0.0, 1.0], [4.0; 3], [0.0; 3], [0.0; 3]])),
            ("shot direction, extra recoil, top view", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (0, "g_topview", V::F(90.0)), (2, "punchangle_x", V::F(-1.0))], Call::Args("weapon_setup_shotdir", 2, &[[E2, 0.0, 0.0], [1.0, 0.0, 0.0], [4.0; 3], [0.0; 3], [0.0; 3]])),
            ("shot direction, extra recoil, side view", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (0, "g_topview", V::F(0.0)), (0, "g_sideview", V::F(1.0)), (2, "punchangle_x", V::F(-1.0))], Call::Args("weapon_setup_shotdir", 2, &[[E2, 0.0, 0.0], [1.0, 0.0, 0.0], [4.0; 3], [0.0; 3], [0.0; 3]])),
            ("shot direction, extra recoil off", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (0, "g_sideview", V::F(0.0)), (0, "g_recoil_extra", V::F(0.0)), (WEAPON | 2, "movedir_x", V::F(0.0))], Call::Args("weapon_setup_shotdir", 2, &[[E2, 0.0, 0.0], [1.0, 0.0, 0.0], [4.0; 3], [0.0; 3], [0.0; 3]])),
            ("shot direction, without the akimbo hook", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (0, "g_recoil_extra", V::F(0.0)), (0, "plugin_chain_weapon_setup_shotdir_hanlde", V::Global("akimbo_weapon_setup_shotdir_hanlde_next")), (WEAPON | 2, "movedir_x", V::F(0.0))], Call::Args("weapon_setup_shotdir", 2, &[[E2, 0.0, 0.0], [0.6, 0.8, 0.0], [1.0; 3], [0.0; 3], [0.0; 3]])),
            ("shot direction, without the akimbo hook, offset gun", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (0, "g_recoil_extra", V::F(0.0)), (WEAPON | 2, "movedir_x", V::F(5.0)), (WEAPON | 2, "movedir_y", V::F(3.0)), (WEAPON | 2, "movedir_z", V::F(-2.0)), (2, "dphitcontentsmask", V::F(1.0))], Call::Args("weapon_setup_shotdir", 2, &[[E2, 0.0, 0.0], [0.0, 0.6, 0.8], [1.0; 3], [0.0; 3], [0.0; 3]])),
            ("shot direction, without the akimbo hook, aimed at a wall", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (0, "g_recoil_extra", V::F(0.0)), (WEAPON | 2, "movedir_x", V::F(5.0)), (2, "dphitcontentsmask", V::F(0.0))], Call::Args("weapon_setup_shotdir", 2, &[[E2, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0; 3], [0.0; 3], [0.0; 3]])),
            ("shot direction, the akimbo hook back", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (0, "g_recoil_extra", V::F(0.0)), (0, "plugin_chain_weapon_setup_shotdir_hanlde", V::Fn("akimbo_weapon_setup_shotdir_hanlde")), (WEAPON | 2, "movedir_x", V::F(0.0))], Call::Args("weapon_setup_shotdir", 2, &[[E2, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0; 3], [0.0; 3], [0.0; 3]])),
            // Every weapon's projectiles (`projectile_setup`).
            ("projectile setup, rocketlauncher attack", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "ammo_nails", V::F(200.0)), (2, "ammo_rockets", V::F(50.0)), (2, "ammo_cells", V::F(100.0))], Call::OnSelf("weapon_rocketlauncher_attack", 2)),
            ("projectile setup, grenadelauncher attack", vec![], Call::OnSelf("weapon_grenadelauncher_attack", 2)),
            ("projectile setup, grenadelauncher attack2", vec![], Call::OnSelf("weapon_grenadelauncher_attack2", 2)),
            ("projectile setup, electro attack", vec![], Call::OnSelf("weapon_electro_attack", 2)),
            ("projectile setup, electro attack2", vec![], Call::OnSelf("weapon_electro_attack2", 2)),
            ("projectile setup, crylink attack", vec![], Call::OnSelf("weapon_crylink_attack", 2)),
            ("projectile setup, crylink attack2", vec![], Call::OnSelf("weapon_crylink_attack2", 2)),
            ("projectile setup, hagar attack", vec![], Call::OnSelf("weapon_hagar_attack", 2)),
            ("projectile setup, hagar attack2", vec![], Call::OnSelf("weapon_hagar_attack2", 2)),
            ("projectile setup, hlac attack", vec![], Call::OnSelf("weapon_hlac_attack", 2)),
            ("projectile setup, hlac attack2", vec![], Call::OnSelf("weapon_hlac_attack2", 2)),
            ("projectile setup, fireball attack1", vec![], Call::OnSelf("weapon_fireball_attack1", 2)),
            ("projectile setup, flak attack", vec![], Call::OnSelf("weapon_flak_attack", 2)),
            ("projectile setup, supershotgun attack2", vec![], Call::OnSelf("weapon_supershotgun_attack2", 2)),
            ("projectile setup, pryaxe attack2", vec![], Call::OnSelf("weapon_pryaxe_attack2", 2)),
            ("projectile setup, hook attack2", vec![], Call::OnSelf("weapon_hook_attack2", 2)),
            ("projectile setup, shotgun attack", vec![], Call::OnSelf("weapon_shotgun_attack", 2)),
            ("projectile setup, campingrifle attack", vec![], Call::OnSelf("weapon_campingrifle_attack", 2)),
            ("projectile setup, the hook without gravity", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "ammo_rockets", V::F(50.0)), (2, "ammo_cells", V::F(100.0)), (0, "g_balance_hook_secondary_gravity", V::F(0.0))], Call::OnSelf("weapon_hook_attack2", 2)),
            ("projectile setup, a rocket from a solid owner", vec![(2, "solid", V::F(4.0))], Call::OnSelf("weapon_rocketlauncher_attack", 2)),
            ("projectile setup, solid again", vec![(2, "solid", V::F(3.0))], Call::OnSelf("weapon_rocketlauncher_attack", 2)),
            ("projectile setup, a rocket against a wall", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "ammo_nails", V::F(200.0)), (2, "ammo_rockets", V::F(50.0)), (2, "ammo_cells", V::F(100.0)), (2, "view_ofs_z", V::F(500.0))], Call::OnSelf("weapon_rocketlauncher_attack", 2)),
            ("projectile setup, a grenade against a wall", vec![], Call::OnSelf("weapon_grenadelauncher_attack", 2)),
            ("projectile setup, a ghost's grenade", vec![(2, "view_ofs_z", V::F(35.0)), (0, "akimbo_supported_weapons", V::F(8388607.0)), (2, "akimbo_finished", V::At(20.0))], Call::OnSelf("akimbo_weapon_frame", 2)),
            ("projectile setup, from a ghost", vec![], Call::OnSelf("weapon_grenadelauncher_attack2", GHOST | 2)),
            ("projectile setup, ghost over", vec![(2, "akimbo_finished", V::F(0.0))], Call::OnSelf("akimbo_weapon_frame", 2)),
            // The shotgun (`weapon_shotgun_attack`).
            ("shotgun, a shot", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "items", V::F(0.0)), (0, "g_balance_shotgun_magazinecapacity", V::F(0.0))], Call::OnSelf("weapon_shotgun_attack", 2)),
            ("shotgun, a magazine", vec![(0, "g_balance_shotgun_magazinecapacity", V::F(2.0)), (2, "sg_ammoclip", V::F(2.0))], Call::OnSelf("weapon_shotgun_attack", 2)),
            ("shotgun, a magazine, last shell", vec![(2, "sg_ammoclip", V::F(1.0))], Call::OnSelf("weapon_shotgun_attack", 2)),
            ("shotgun, a magazine, empty", vec![(2, "sg_ammoclip", V::F(0.0))], Call::OnSelf("weapon_shotgun_attack", 2)),
            ("shotgun, a magazine, half a shell", vec![(2, "sg_ammoclip", V::F(0.5))], Call::OnSelf("weapon_shotgun_attack", 2)),
            ("shotgun, unlimited", vec![(0, "g_balance_shotgun_magazinecapacity", V::F(0.0)), (2, "items", V::F(1.0))], Call::OnSelf("weapon_shotgun_attack", 2)),
            ("shotgun, more pellets", vec![(2, "items", V::F(0.0)), (0, "g_balance_shotgun_primary_bullets", V::F(3.5))], Call::OnSelf("weapon_shotgun_attack", 2)),
            ("shotgun, no pellets", vec![(0, "g_balance_shotgun_primary_bullets", V::F(0.0))], Call::OnSelf("weapon_shotgun_attack", 2)),
            ("shotgun, costlier shells", vec![(0, "g_balance_shotgun_primary_bullets", V::F(6.0)), (0, "g_balance_shotgun_primary_ammo", V::F(2.0))], Call::OnSelf("weapon_shotgun_attack", 2)),
            ("shotgun, back to normal", vec![(0, "g_balance_shotgun_primary_ammo", V::F(1.0))], Call::OnSelf("weapon_shotgun_attack", 2)),
            // The machine gun (`weapon_uzi_attack`, `bullet_begin`).
            ("machine gun, first", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "ammo_nails", V::F(150.0)), (2, "items", V::F(0.0)), (2, "weapon", V::F(3.0)), (2, "switchweapon", V::F(3.0)), (2, "bulletcounter", V::F(1.0)), (0, "g_balance_uzi_magazinecapacity", V::F(0.0))], Call::Args("weapon_uzi_attack", 2, &[[3.0; 3]])),
            ("machine gun, sustained", vec![(2, "bulletcounter", V::F(4.0))], Call::Args("weapon_uzi_attack", 2, &[[3.0; 3]])),
            ("machine gun, first, unlimited", vec![(2, "bulletcounter", V::F(1.0)), (2, "items", V::F(1.0))], Call::Args("weapon_uzi_attack", 2, &[[3.0; 3]])),
            ("machine gun, sustained, unlimited", vec![(2, "bulletcounter", V::F(2.0))], Call::Args("weapon_uzi_attack", 2, &[[3.0; 3]])),
            ("machine gun, a magazine", vec![(2, "items", V::F(0.0)), (0, "g_balance_uzi_magazinecapacity", V::F(30.0)), (2, "uzi_ammoclip", V::F(10.0))], Call::Args("weapon_uzi_attack", 2, &[[3.0; 3]])),
            ("machine gun, rate factor", vec![(0, "g_balance_uzi_magazinecapacity", V::F(0.0)), (0, "g_weaponratefactor", V::F(2.0))], Call::Args("weapon_uzi_attack", 2, &[[3.0; 3]])),
            ("machine gun, antilag bullets", vec![(0, "g_weaponratefactor", V::F(1.0)), (0, "g_antilag_bullets", V::F(5000.0)), (2, "bulletcounter", V::F(1.0))], Call::Args("weapon_uzi_attack", 2, &[[3.0; 3]])),
            ("machine gun, antilag bullets, too slow", vec![(0, "g_antilag_bullets", V::F(1e9))], Call::Args("weapon_uzi_attack", 2, &[[3.0; 3]])),
            ("machine gun, antilag bullets, sustained", vec![(0, "g_antilag_bullets", V::F(5000.0)), (2, "bulletcounter", V::F(3.0))], Call::Args("weapon_uzi_attack", 2, &[[3.0; 3]])),
            ("machine gun, no antilag bullets", vec![(0, "g_antilag_bullets", V::F(0.0))], Call::Args("weapon_uzi_attack", 2, &[[3.0; 3]])),
            ("machine gun, costlier, first", vec![(0, "g_antilag_bullets", V::F(1.0)), (0, "g_balance_uzi_first_ammo", V::F(2.0)), (0, "g_balance_uzi_sustained_ammo", V::F(3.0)), (0, "g_balance_uzi_recoil", V::F(3.0)), (2, "bulletcounter", V::F(1.0))], Call::Args("weapon_uzi_attack", 2, &[[3.0; 3]])),
            ("machine gun, costlier, sustained", vec![(2, "bulletcounter", V::F(2.0))], Call::Args("weapon_uzi_attack", 2, &[[3.0; 3]])),
            ("machine gun, antilag bullets back", vec![(0, "g_balance_uzi_first_ammo", V::F(1.0)), (0, "g_balance_uzi_sustained_ammo", V::F(1.0)), (0, "g_balance_uzi_recoil", V::F(0.0))], Call::Args("weapon_uzi_attack", 2, &[[3.0; 3]])),
            // The laser (`weapon_laser_attack`, `laser_projectile`).
            ("laser, primary", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0))], Call::Args("weapon_laser_attack", 2, &[[0.0; 3]])),
            ("laser, secondary", vec![], Call::Args("weapon_laser_attack", 2, &[[1.0; 3]])),
            ("laser, secondary, aimed up", vec![(0, "g_balance_laser_secondary_shotangle", V::F(30.0))], Call::Args("weapon_laser_attack", 2, &[[1.0; 3]])),
            ("laser, primary, aimed down", vec![(0, "g_balance_laser_secondary_shotangle", V::F(0.0)), (0, "g_balance_laser_primary_shotangle", V::F(-45.0))], Call::Args("weapon_laser_attack", 2, &[[2.0; 3]])),
            ("laser, primary again", vec![(0, "g_balance_laser_primary_shotangle", V::F(0.0))], Call::Args("weapon_laser_attack", 2, &[[0.0; 3]])),
            ("laser, an exploding bolt", vec![], Call::Args("laser_projectile", 2, &[[0.0, 0.0, 1.0], [900.0; 3], [20.0; 3], [5.0; 3], [70.0; 3], [100.0; 3], [1.0; 3], [0.0; 3], [2.0; 3]])),
            ("laser, a bolt, not secondary", vec![], Call::Args("laser_projectile", 2, &[[1.0, 0.0, 0.0], [1200.0; 3], [25.0; 3], [12.0; 3], [60.0; 3], [200.0; 3], [0.0; 3], [0.0; 3], [5.0; 3]])),
            // The rocket launcher (`weapon_rocketlauncher_attack`).
            ("rocket launcher, a rocket", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "ammo_rockets", V::F(50.0)), (2, "items", V::F(0.0)), (0, "g_balance_rocketlauncher_guiderate", V::F(0.0))], Call::OnSelf("weapon_rocketlauncher_attack", 2)),
            ("rocket launcher, unlimited", vec![(2, "items", V::F(1.0))], Call::OnSelf("weapon_rocketlauncher_attack", 2)),
            ("rocket launcher, guided", vec![(2, "items", V::F(0.0)), (0, "g_balance_rocketlauncher_guiderate", V::F(90.0))], Call::OnSelf("weapon_rocketlauncher_attack", 2)),
            ("rocket launcher, accelerating", vec![(0, "g_balance_rocketlauncher_guiderate", V::F(0.0)), (0, "g_balance_rocketlauncher_speedaccel", V::F(500.0))], Call::OnSelf("weapon_rocketlauncher_attack", 2)),
            ("rocket launcher, no detonation delay", vec![(0, "g_balance_rocketlauncher_speedaccel", V::F(0.0)), (0, "g_balance_rocketlauncher_guiderate", V::F(90.0)), (0, "g_balance_rocketlauncher_detonatedelay", V::F(-1.0))], Call::OnSelf("weapon_rocketlauncher_attack", 2)),
            ("rocket launcher, detonatable at once", vec![(0, "g_balance_rocketlauncher_detonatedelay", V::F(0.0))], Call::OnSelf("weapon_rocketlauncher_attack", 2)),
            ("rocket launcher, premoved", vec![(0, "g_balance_rocketlauncher_detonatedelay", V::F(0.2)), (0, "g_balance_rocketlauncher_premove", V::F(0.1))], Call::OnSelf("weapon_rocketlauncher_attack", 2)),
            ("rocket launcher, faster weapons", vec![(0, "g_balance_rocketlauncher_premove", V::F(0.0)), (0, "g_weaponspeedfactor", V::F(1.5))], Call::OnSelf("weapon_rocketlauncher_attack", 2)),
            ("rocket launcher, by a ghost", vec![(0, "g_weaponspeedfactor", V::F(1.0)), (0, "akimbo_supported_weapons", V::F(8388607.0)), (2, "akimbo_finished", V::At(20.0))], Call::OnSelf("akimbo_weapon_frame", 2)),
            ("rocket launcher, from a ghost", vec![], Call::OnSelf("weapon_rocketlauncher_attack", GHOST | 2)),
            ("rocket launcher, ghost over", vec![(2, "akimbo_finished", V::F(0.0))], Call::OnSelf("akimbo_weapon_frame", 2)),
            // A rocket's every frame (`weapon_rocketlauncher_think`).
            // Player 4, killed by the rockets before, put back in the game.
            ("rocket launcher think, player 4 back, at once", vec![], Call::OnSelf("PutClientInServer", 4)),
            ("rocket launcher think, fired, at once", vec![(WEAPON | 4, "movedir_x", V::F(10.0)), (WEAPON | 4, "movedir_y", V::F(5.0)), (WEAPON | 4, "movedir_z", V::F(-3.0)), (4, "ammo_rockets", V::F(50.0)), (4, "weapon", V::F(9.0)), (4, "rl_release", V::F(0.0)), (0, "g_balance_rocketlauncher_speedstart", V::F(1.0)), (0, "g_balance_rocketlauncher_speed", V::F(2.0)), (0, "g_balance_rocketlauncher_health", V::F(1000000.0)), (0, "g_balance_rocketlauncher_damageforcescale", V::F(0.0))], Call::OnSelf("weapon_rocketlauncher_attack", 4)),
            ("rocket launcher think, accelerating, pitched, faster weapons, at once", vec![(0, "frametime", V::F(0.05)), (4, "punchangle_x", V::F(5.0)), (0, "g_balance_rocketlauncher_speed", V::F(100.0)), (0, "g_balance_rocketlauncher_speedaccel", V::F(800.0)), (0, "g_weaponspeedfactor", V::F(2.0)), (ROCKET | 4, "angles_x", V::F(20.0))], Call::OnSelf("weapon_rocketlauncher_think", ROCKET | 4)),
            ("rocket launcher think, guided, at once", vec![(0, "g_balance_rocketlauncher_speed", V::F(2.0)), (0, "g_weaponspeedfactor", V::F(1.0)), (ROCKET | 4, "pushltime", V::At(-1.0))], Call::OnSelf("weapon_rocketlauncher_think", ROCKET | 4)),
            ("rocket launcher think, guided again, at once", vec![(0, "g_balance_rocketlauncher_guideratedelay", V::F(0.5)), (ROCKET | 4, "pushltime", V::At(-0.25))], Call::OnSelf("weapon_rocketlauncher_think", ROCKET | 4)),
            ("rocket launcher think, guided by a dead owner, at once", vec![(4, "deadflag", V::F(1.0))], Call::OnSelf("weapon_rocketlauncher_think", ROCKET | 4)),
            // Player 4 alive again (with its damage): it may have died
            // in an earlier case, and alive without `event_damage` its
            // health rot would call nothing.
            ("rocket launcher think, released, at once", vec![(4, "deadflag", V::F(0.0)), (4, "health", V::F(150.0)), (4, "event_damage", V::Fn("player_damage")), (4, "rl_release", V::F(1.0))], Call::OnSelf("weapon_rocketlauncher_think", ROCKET | 4)),
            ("rocket launcher think, another weapon, at once", vec![(4, "rl_release", V::F(0.0)), (4, "weapon", V::F(3.0))], Call::OnSelf("weapon_rocketlauncher_think", ROCKET | 4)),
            ("rocket launcher think, not the last rocket, at once", vec![(4, "weapon", V::F(9.0)), (4, "lastrocket", V::Raw(0))], Call::OnSelf("weapon_rocketlauncher_think", ROCKET | 4)),
            ("rocket launcher think, detonated later, at once", vec![(4, "lastrocket", V::Ent(ROCKET | 4)), (ROCKET | 4, "rl_detonate_later", V::F(1.0)), (ROCKET | 4, "spawnshieldtime", V::At(-0.25))], Call::OnSelf("weapon_rocketlauncher_think", ROCKET | 4)),
            ("rocket launcher think, fired again, at once", vec![(0, "g_balance_rocketlauncher_speedaccel", V::F(0.0)), (0, "g_balance_rocketlauncher_speedstart", V::F(3.0)), (0, "g_balance_rocketlauncher_guideratedelay", V::F(0.0))], Call::OnSelf("weapon_rocketlauncher_attack", 4)),
            ("rocket launcher think, no guide rate, at once", vec![(0, "g_balance_rocketlauncher_guiderate", V::F(0.0)), (ROCKET | 4, "pushltime", V::At(-1.0))], Call::OnSelf("weapon_rocketlauncher_think", ROCKET | 4)),
            ("rocket launcher think, guide goal, at once", vec![(0, "g_balance_rocketlauncher_guiderate", V::F(90.0)), (0, "g_balance_rocketlauncher_guidegoal", V::F(-300.0))], Call::OnSelf("weapon_rocketlauncher_think", ROCKET | 4)),
            ("rocket launcher think, detonated, too soon, at once", vec![(ROCKET | 4, "spawnshieldtime", V::At(1.0))], Call::OnSelf("weapon_rocketlauncher_remote_explode", ROCKET | 4)),
            ("rocket launcher think, detonated, a dead owner, at once", vec![(ROCKET | 4, "spawnshieldtime", V::At(-1.0)), (4, "deadflag", V::F(1.0))], Call::OnSelf("weapon_rocketlauncher_remote_explode", ROCKET | 4)),
            ("rocket launcher think, detonated, not the last rocket, at once", vec![(4, "deadflag", V::F(0.0)), (4, "health", V::F(150.0)), (4, "event_damage", V::Fn("player_damage")), (4, "lastrocket", V::Raw(0))], Call::OnSelf("weapon_rocketlauncher_remote_explode", ROCKET | 4)),
            ("rocket launcher think, detonated, too near, at once", vec![(4, "lastrocket", V::Ent(ROCKET | 4)), (ROCKET | 4, "spawnshieldtime", V::F(-1.0))], Call::OnSelf("weapon_rocketlauncher_remote_explode", ROCKET | 4)),
            ("rocket launcher think, shot at, at 0 health, at once", vec![(ROCKET | 4, "health", V::F(0.0))], Call::Args("weapon_rocketlauncher_damage", ROCKET | 4, &[[E3; 3], [E2; 3], [30.0; 3], [8.0; 3], [0.0; 3], [0.0; 3]])),
            ("rocket launcher think, shot at, at once", vec![(ROCKET | 4, "health", V::F(1000000.0))], Call::Args("weapon_rocketlauncher_damage", ROCKET | 4, &[[E2; 3], [E2; 3], [10.0; 3], [8.0; 3], [0.0; 3], [0.0; 3]])),
            ("rocket launcher think, shot at, again, at once", vec![(ROCKET | 4, "health", V::F(20.0))], Call::Args("weapon_rocketlauncher_damage", ROCKET | 4, &[[E3; 3], [E2; 3], [30.0; 3], [8.0; 3], [0.0; 3], [0.0; 3]])),
            ("rocket launcher think, steered, near enough, at once", vec![], Call::Args("weapon_rocketlauncher_rocket_steerto", 4, &[[1.0, 0.0, 0.0], [0.8, 0.6, 0.0], [40.0; 3]])),
            ("rocket launcher think, steered, a little, at once", vec![], Call::Args("weapon_rocketlauncher_rocket_steerto", 4, &[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [10.0; 3]])),
            ("rocket launcher think, steered, by steps, at once", vec![], Call::Args("weapon_rocketlauncher_rocket_steerto", 4, &[[1.0, 0.0, 0.0], [-0.6, 0.0, 0.8], [120.0; 3]])),
            ("rocket launcher think, steered, all the way, at once", vec![], Call::Args("weapon_rocketlauncher_rocket_steerto", 4, &[[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [180.0; 3]])),
            ("rocket launcher think, steered, no turn, at once", vec![], Call::Args("weapon_rocketlauncher_rocket_steerto", 4, &[[0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [0.0; 3]])),
            ("rocket launcher think, fired to detonate, at once", vec![], Call::OnSelf("weapon_rocketlauncher_attack", 4)),
            ("rocket launcher think, detonated, just in time, at once", vec![(ROCKET | 4, "health", V::F(20.0)), (ROCKET | 4, "spawnshieldtime", V::At(-0.25))], Call::OnSelf("weapon_rocketlauncher_remote_explode", ROCKET | 4)),
            ("rocket launcher think, fired for its life, at once", vec![], Call::OnSelf("weapon_rocketlauncher_attack", 4)),
            ("rocket launcher think, life over", vec![(0, "g_balance_rocketlauncher_guidegoal", V::F(512.0)), (0, "g_balance_rocketlauncher_guideratedelay", V::F(0.01)), (0, "g_balance_rocketlauncher_speed", V::F(850.0)), (0, "g_balance_rocketlauncher_speedstart", V::F(850.0)), (0, "g_balance_rocketlauncher_health", V::F(40.0)), (0, "g_balance_rocketlauncher_damageforcescale", V::F(4.0)), (4, "health", V::F(150.0)), (ROCKET | 4, "cnt", V::At(-0.5)), (0, "other", V::Ent(2))], Call::OnSelf("weapon_rocketlauncher_think", ROCKET | 4)),
            // The mortar (`weapon_grenadelauncher_attack`, `_attack2`,
            // `projectile_think2use`), by player 4, alone at its place.
            ("grenade launcher, player 4 back, at once", vec![], Call::OnSelf("PutClientInServer", 4)),
            ("grenade launcher, a grenade, at once", vec![(WEAPON | 4, "movedir_x", V::F(10.0)), (WEAPON | 4, "movedir_y", V::F(5.0)), (WEAPON | 4, "movedir_z", V::F(-3.0)), (4, "ammo_rockets", V::F(50.0)), (4, "items", V::F(0.0))], Call::OnSelf("weapon_grenadelauncher_attack", 4)),
            ("grenade launcher, without the akimbo hook, true aim, at once", vec![(0, "plugin_chain_weapon_setup_shotdir_hanlde", V::Global("akimbo_weapon_setup_shotdir_hanlde_next"))], Call::OnSelf("weapon_grenadelauncher_attack", 4)),
            ("grenade launcher, secondary, true aim, at once", vec![], Call::OnSelf("weapon_grenadelauncher_attack2", 4)),
            ("grenade launcher, with the akimbo hook back, true aim, at once", vec![(0, "plugin_chain_weapon_setup_shotdir_hanlde", V::Fn("akimbo_weapon_setup_shotdir_hanlde"))], Call::OnSelf("weapon_grenadelauncher_attack", 4)),
            ("grenade launcher, its fuse, other player 2, at once", vec![(0, "other", V::Ent(2))], Call::OnSelf("projectile_think2use", ROCKET | 4)),
            ("grenade launcher, unlimited, at once", vec![(4, "items", V::F(1.0))], Call::OnSelf("weapon_grenadelauncher_attack", 4)),
            ("grenade launcher, a magazine, at once", vec![(4, "items", V::F(0.0)), (0, "g_balance_grenadelauncher_magazinecapacity", V::F(4.0)), (4, "gl_ammoclip", V::F(3.0))], Call::OnSelf("weapon_grenadelauncher_attack", 4)),
            ("grenade launcher, raised, at once", vec![(0, "g_balance_grenadelauncher_magazinecapacity", V::F(0.0)), (0, "g_balance_grenadelauncher_primary_up", V::F(0.3))], Call::OnSelf("weapon_grenadelauncher_attack", 4)),
            ("grenade launcher, bouncing, at once", vec![(0, "g_balance_grenadelauncher_primary_bounce", V::F(1.0)), (0, "g_balance_grenadelauncher_primary_premove", V::F(0.05))], Call::OnSelf("weapon_grenadelauncher_attack", 4)),
            ("grenade launcher, bouncing fuse, at once", vec![], Call::OnSelf("projectile_think2use", ROCKET | 4)),
            ("grenade launcher, secondary, at once", vec![(0, "g_balance_grenadelauncher_primary_up", V::F(0.0)), (0, "g_balance_grenadelauncher_primary_bounce", V::F(0.0)), (0, "g_balance_grenadelauncher_primary_premove", V::F(0.0))], Call::OnSelf("weapon_grenadelauncher_attack2", 4)),
            ("grenade launcher, secondary, unlimited, magazine, at once", vec![(4, "items", V::F(1.0)), (0, "g_balance_grenadelauncher_magazinecapacity", V::F(4.0)), (4, "gl_ammoclip", V::F(3.0))], Call::OnSelf("weapon_grenadelauncher_attack2", 4)),
            ("grenade launcher, to touch, at once", vec![(4, "items", V::F(0.0)), (0, "g_balance_grenadelauncher_magazinecapacity", V::F(0.0))], Call::OnSelf("weapon_grenadelauncher_attack", 4)),
            ("grenade launcher, touching its owner, at once", vec![], Call::TouchBy("weapon_grenadelauncher_touch1", ROCKET | 4, 4)),
            ("grenade launcher, touching player 2, at once", vec![(2, "flags", V::F(8.0)), (2, "waterlevel", V::F(0.0)), (2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0))], Call::TouchBy("weapon_grenadelauncher_touch1", ROCKET | 4, 2)),
            ("grenade launcher, bouncing to touch, at once", vec![(2, "flags", V::Copy(1))], Call::OnSelf("weapon_grenadelauncher_attack2", 4)),
            ("grenade launcher, bouncing on the world, at once", vec![], Call::TouchBy("weapon_grenadelauncher_touch2", ROCKET | 4, 0)),
            ("grenade launcher, bouncing again, at once", vec![(0, "g_balance_grenadelauncher_secondary_bounce_lifetime", V::F(0.5))], Call::TouchBy("weapon_grenadelauncher_touch2", ROCKET | 4, 0)),
            ("grenade launcher, bouncing on its owner, at once", vec![], Call::TouchBy("weapon_grenadelauncher_touch2", ROCKET | 4, 4)),
            ("grenade launcher, bouncing on something hurt, at once", vec![(0, "g_balance_grenadelauncher_secondary_bounce_lifetime", V::F(0.0)), (1, "takedamage", V::F(1.0))], Call::TouchBy("weapon_grenadelauncher_touch2", ROCKET | 4, 1)),
            ("grenade launcher, bouncing to trigger it, at once", vec![(0, "g_balance_grenadelauncher_secondary_trigger_type", V::F(1.0))], Call::TouchBy("weapon_grenadelauncher_touch2", ROCKET | 4, 1)),
            ("grenade launcher, bouncing on player 2, at once", vec![(0, "g_balance_grenadelauncher_secondary_trigger_type", V::F(0.0)), (1, "takedamage", V::F(2.0))], Call::TouchBy("weapon_grenadelauncher_touch2", ROCKET | 4, 2)),
            ("grenade launcher, to shoot, at once", vec![], Call::OnSelf("weapon_grenadelauncher_attack2", 4)),
            ("grenade launcher, shot at, at once", vec![], Call::Args("weapon_grenadelauncher_damage", ROCKET | 4, &[[E3; 3], [E2; 3], [4.0; 3], [8.0; 3], [0.0; 3], [0.0; 3]])),
            ("grenade launcher, shot down, at once", vec![], Call::Args("weapon_grenadelauncher_damage", ROCKET | 4, &[[E3; 3], [E2; 3], [40.0; 3], [8.0; 3], [0.0; 3], [0.0; 3]])),
            ("grenade launcher, shot again, at once", vec![], Call::Args("weapon_grenadelauncher_damage", ROCKET | 4, &[[E3; 3], [E2; 3], [4.0; 3], [8.0; 3], [0.0; 3], [0.0; 3]])),
            ("grenade launcher, a laser bolt, at once", vec![], Call::Args("weapon_laser_attack", 4, &[[0.0; 3]])),
            ("grenade launcher, the bolt on its owner, at once", vec![], Call::TouchBy("projectile_touch_explode", ROCKET | 4, 4)),
            ("grenade launcher, the bolt on player 2, at once", vec![], Call::TouchBy("projectile_touch_explode", ROCKET | 4, 2)),
            ("grenade launcher, a rocket, at once", vec![(4, "ammo_rockets", V::F(50.0))], Call::OnSelf("weapon_rocketlauncher_attack", 4)),
            ("grenade launcher, the rocket on its owner, at once", vec![], Call::TouchBy("weapon_rocketlauncher_touch", ROCKET | 4, 4)),
            ("grenade launcher, the rocket on player 2, at once", vec![(2, "flags", V::F(8.0)), (2, "waterlevel", V::F(0.0))], Call::TouchBy("weapon_rocketlauncher_touch", ROCKET | 4, 2)),
            ("grenade launcher, a team's laser bolt, at once", vec![(4, "team", V::F(5.0)), (4, "clipgroup", V::F(3.0))], Call::Args("weapon_laser_attack", 4, &[[1.0; 3]])),
            ("grenade launcher, the bolt on its clip group, at once", vec![(2, "clipgroup", V::F(3.0))], Call::TouchBy("projectile_touch_explode", ROCKET | 4, 2)),
            ("grenade launcher, the bolt on another clip group, at once", vec![(2, "clipgroup", V::F(0.0))], Call::TouchBy("projectile_touch_explode", ROCKET | 4, 2)),
            ("grenade launcher, a team's rocket, at once", vec![], Call::OnSelf("weapon_rocketlauncher_attack", 4)),
            ("grenade launcher, a team's grenade, at once", vec![], Call::OnSelf("weapon_grenadelauncher_attack2", 4)),
            ("grenade launcher, a primary to fuse, at once", vec![(2, "flags", V::Copy(1)), (4, "team", V::F(0.0)), (4, "clipgroup", V::F(0.0))], Call::OnSelf("weapon_grenadelauncher_attack", 4)),
            ("grenade launcher, secondary fuse", vec![(4, "items", V::F(0.0)), (0, "g_balance_grenadelauncher_magazinecapacity", V::F(0.0))], Call::OnSelf("projectile_think2use", ROCKET | 4)),
            // The electro (`weapon_electro_attack`, `_attack2`), by player 4.
            ("electro, player 4 back, at once", vec![(4, "classname", V::Str("player"))], Call::OnSelf("PutClientInServer", 4)),
            ("electro, a bolt, at once", vec![(WEAPON | 4, "movedir_x", V::F(10.0)), (WEAPON | 4, "movedir_y", V::F(5.0)), (WEAPON | 4, "movedir_z", V::F(-3.0)), (4, "ammo_cells", V::F(50.0)), (4, "items", V::F(0.0))], Call::OnSelf("weapon_electro_attack", 4)),
            ("electro, without the akimbo hook, true aim, at once", vec![(0, "plugin_chain_weapon_setup_shotdir_hanlde", V::Global("akimbo_weapon_setup_shotdir_hanlde_next"))], Call::OnSelf("weapon_electro_attack", 4)),
            ("electro, a ball, true aim, at once", vec![], Call::OnSelf("weapon_electro_attack2", 4)),
            ("electro, with the akimbo hook back, true aim, at once", vec![(0, "plugin_chain_weapon_setup_shotdir_hanlde", V::Fn("akimbo_weapon_setup_shotdir_hanlde"))], Call::OnSelf("weapon_electro_attack", 4)),
            ("electro, a ball, at once", vec![], Call::OnSelf("weapon_electro_attack2", 4)),
            ("electro, unlimited, at once", vec![(4, "items", V::F(1.0))], Call::OnSelf("weapon_electro_attack", 4)),
            ("electro, a ball, unlimited, at once", vec![], Call::OnSelf("weapon_electro_attack2", 4)),
            ("electro, a wide ball, at once", vec![(4, "items", V::F(0.0)), (0, "g_balance_electro_secondary_spread", V::F(0.5))], Call::OnSelf("weapon_electro_attack2", 4)),
            ("electro, a ball to bounce, at once", vec![], Call::OnSelf("weapon_electro_attack2", 4)),
            ("electro, the ball on the world, at once", vec![], Call::TouchBy("weapon_electro_touch", ROCKET | 4, 0)),
            ("electro, the ball on its owner, at once", vec![], Call::TouchBy("weapon_electro_touch", ROCKET | 4, 4)),
            ("electro, the ball on player 2, at once", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0))], Call::TouchBy("weapon_electro_touch", ROCKET | 4, 2)),
            ("electro, a ball for a combo, at once", vec![], Call::OnSelf("weapon_electro_attack2", 4)),
            ("electro, a bolt into it, at once", vec![], Call::OnSelf("weapon_electro_attack", 4)),
            ("electro, the bolt on player 2, at once", vec![(2, "flags", V::F(8.0)), (2, "waterlevel", V::F(0.0))], Call::TouchBy("weapon_electro_touch_explode", ROCKET | 4, 2)),
            ("electro, a ball to shoot, at once", vec![(2, "flags", V::Copy(1))], Call::OnSelf("weapon_electro_attack2", 4)),
            ("electro, the ball shot at, at once", vec![], Call::Args("weapon_electro_damage", ROCKET | 4, &[[E2; 3], [E2; 3], [4.0; 3], [8.0; 3], [0.0; 3], [0.0; 3]])),
            ("electro, the ball shot down, at once", vec![], Call::Args("weapon_electro_damage", ROCKET | 4, &[[E2; 3], [E2; 3], [400.0; 3], [8.0; 3], [0.0; 3], [0.0; 3]])),
            ("electro, a ball for a bolt, at once", vec![], Call::OnSelf("weapon_electro_attack2", 4)),
            ("electro, the ball shot down by a bolt, at once", vec![(3, "classname", V::Str("plasma_prim"))], Call::Args("weapon_electro_damage", ROCKET | 4, &[[E3; 3], [E2; 3], [400.0; 3], [8.0; 3], [0.0; 3], [0.0; 3]])),
            ("electro, its combo, at once", vec![(3, "classname", V::Str("player"))], Call::OnSelf("weapon_electro_explode_combo", ROCKET | 4)),
            ("electro, a ball for a combo's, at once", vec![], Call::OnSelf("weapon_electro_attack2", 4)),
            ("electro, the ball shot down by a combo, at once", vec![(3, "classname", V::Str("plasma_chain"))], Call::Args("weapon_electro_damage", ROCKET | 4, &[[E3; 3], [E2; 3], [400.0; 3], [8.0; 3], [0.0; 3], [0.0; 3]])),
            ("electro, a ball, again, at once", vec![(3, "classname", V::Str("player"))], Call::OnSelf("weapon_electro_attack2", 4)),
            ("electro, a ball blown up, at once", vec![], Call::OnSelf("weapon_electro_explode", ROCKET | 4)),
            ("electro, a ball beside player 4, at once", vec![(0, "g_balance_electro_combo_speed", V::F(1000.0)), (0, "g_balance_electro_combo_comboradius", V::F(300.0)), (0, "g_balance_electro_primary_comboradius", V::F(300.0))], Call::OnSelf("weapon_electro_attack2", 4)),
            ("electro, it moves there, at once", vec![], Call::MoveTo(ROCKET | 4, 4, [40.0, 0.0, 0.0])),
            ("electro, a ball the other side, at once", vec![], Call::OnSelf("weapon_electro_attack2", 4)),
            ("electro, it moves there too, at once", vec![], Call::MoveTo(ROCKET | 4, 4, [-40.0, 0.0, 0.0])),
            ("electro, its combo, player 4 between, at once", vec![], Call::OnSelf("weapon_electro_explode_combo", ROCKET | 4)),
            ("electro, a ball above player 4, at once", vec![], Call::OnSelf("weapon_electro_attack2", 4)),
            ("electro, it moves above, at once", vec![], Call::MoveTo(ROCKET | 4, 4, [40.0, 0.0, 90.0])),
            ("electro, a ball the other side above, at once", vec![], Call::OnSelf("weapon_electro_attack2", 4)),
            ("electro, it moves above too, at once", vec![], Call::MoveTo(ROCKET | 4, 4, [-40.0, 0.0, 90.0])),
            ("electro, its combo, in sight, at once", vec![], Call::OnSelf("weapon_electro_explode_combo", ROCKET | 4)),
            ("electro, a ball above again, at once", vec![], Call::OnSelf("weapon_electro_attack2", 4)),
            ("electro, it moves above again, at once", vec![], Call::MoveTo(ROCKET | 4, 4, [40.0, 0.0, 90.0])),
            ("electro, a ball to blow up beside it, at once", vec![], Call::OnSelf("weapon_electro_attack2", 4)),
            ("electro, it moves beside it, at once", vec![], Call::MoveTo(ROCKET | 4, 4, [-40.0, 0.0, 90.0])),
            ("electro, it blows up, no combo, at once", vec![], Call::OnSelf("weapon_electro_explode", ROCKET | 4)),
            ("electro, a ball out of sight, at once", vec![], Call::OnSelf("weapon_electro_attack2", 4)),
            ("electro, it moves under the floor, at once", vec![], Call::MoveTo(ROCKET | 4, 4, [0.0, 0.0, -200.0])),
            ("electro, a ball to blow up above it, at once", vec![], Call::OnSelf("weapon_electro_attack2", 4)),
            ("electro, it moves above it, at once", vec![], Call::MoveTo(ROCKET | 4, 4, [0.0, 0.0, 60.0])),
            ("electro, its combo, the other out of sight, at once", vec![], Call::OnSelf("weapon_electro_explode_combo", ROCKET | 4)),
            ("electro, a bolt again", vec![(0, "g_balance_electro_secondary_spread", V::F(0.05)), (0, "g_balance_electro_combo_speed", V::F(2000.0)), (0, "g_balance_electro_combo_comboradius", V::F(0.0)), (0, "g_balance_electro_primary_comboradius", V::F(0.0))], Call::OnSelf("weapon_electro_attack", 4)),
            // The hagar (`weapon_hagar_attack`, `_attack2`, `_touch2`,
            // `_touch_stick`, `_sticked_think`), by player 4.
            ("hagar, player 4 back, at once", vec![], Call::OnSelf("PutClientInServer", 4)),
            ("hagar, a rocket, at once", vec![(WEAPON | 4, "movedir_x", V::F(10.0)), (WEAPON | 4, "movedir_y", V::F(5.0)), (WEAPON | 4, "movedir_z", V::F(-3.0)), (4, "ammo_rockets", V::F(50.0)), (4, "items", V::F(0.0))], Call::OnSelf("weapon_hagar_attack", 4)),
            ("hagar, without the akimbo hook, true aim, at once", vec![(0, "plugin_chain_weapon_setup_shotdir_hanlde", V::Global("akimbo_weapon_setup_shotdir_hanlde_next"))], Call::OnSelf("weapon_hagar_attack", 4)),
            ("hagar, secondary, true aim, at once", vec![], Call::OnSelf("weapon_hagar_attack2", 4)),
            ("hagar, with the akimbo hook back, true aim, at once", vec![(0, "plugin_chain_weapon_setup_shotdir_hanlde", V::Fn("akimbo_weapon_setup_shotdir_hanlde"))], Call::OnSelf("weapon_hagar_attack", 4)),
            ("hagar, unlimited, spread, premoved, at once", vec![(4, "items", V::F(1.0)), (0, "g_balance_hagar_primary_spread", V::F(0.1)), (0, "g_balance_hagar_primary_premove", V::F(0.05))], Call::OnSelf("weapon_hagar_attack", 4)),
            ("hagar, a sticky one, at once", vec![(4, "items", V::F(0.0)), (0, "g_balance_hagar_primary_spread", V::F(0.0)), (0, "g_balance_hagar_primary_premove", V::F(0.0))], Call::OnSelf("weapon_hagar_attack2", 4)),
            ("hagar, it sticks to the world, at once", vec![], Call::TouchBy("weapon_hagar_touch_stick", ROCKET | 4, 0)),
            ("hagar, stuck, at once", vec![], Call::OnSelf("weapon_hagar_sticked_think", ROCKET | 4)),
            ("hagar, stuck, player 2 near, at once", vec![(0, "g_balance_hagar_secondary_radius", V::F(100000.0))], Call::OnSelf("weapon_hagar_sticked_think", ROCKET | 4)),
            ("hagar, a sticky one again, at once", vec![(0, "g_balance_hagar_secondary_radius", V::F(120.0))], Call::OnSelf("weapon_hagar_attack2", 4)),
            ("hagar, it hits player 2, at once", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0))], Call::TouchBy("weapon_hagar_touch_stick", ROCKET | 4, 2)),
            ("hagar, a sticky one, a long life, at once", vec![(0, "g_balance_hagar_secondary_lifetime_rand", V::F(2.0))], Call::OnSelf("weapon_hagar_attack2", 4)),
            ("hagar, stuck, its life over, at once", vec![(ROCKET | 4, "cnt", V::At(-1.0))], Call::OnSelf("weapon_hagar_sticked_think", ROCKET | 4)),
            ("hagar, a bouncing one, at once", vec![(0, "g_balance_hagar_secondary_lifetime_rand", V::F(0.0)), (0, "g_balance_hagar_secondary_mode", V::F(0.0))], Call::OnSelf("weapon_hagar_attack2", 4)),
            ("hagar, it bounces, at once", vec![], Call::TouchBy("weapon_hagar_touch2", ROCKET | 4, 0)),
            ("hagar, it bounces again, at once", vec![], Call::TouchBy("weapon_hagar_touch2", ROCKET | 4, 0)),
            ("hagar, a bouncing one, bounced, at once", vec![], Call::OnSelf("weapon_hagar_attack2", 4)),
            ("hagar, it hits the world again, at once", vec![(ROCKET | 4, "cnt", V::F(1.0))], Call::TouchBy("weapon_hagar_touch2", ROCKET | 4, 0)),
            ("hagar, a bouncing one on player 2, at once", vec![], Call::OnSelf("weapon_hagar_attack2", 4)),
            ("hagar, it hits player 2, bouncing, at once", vec![], Call::TouchBy("weapon_hagar_touch2", ROCKET | 4, 2)),
            ("hagar, a sticky one beside player 2, at once", vec![], Call::OnSelf("weapon_hagar_attack2", 4)),
            ("hagar, it sticks there, at once", vec![], Call::TouchBy("weapon_hagar_touch_stick", ROCKET | 4, 0)),
            ("hagar, it moves beside, at once", vec![], Call::MoveTo(ROCKET | 4, 4, [90.0, 0.0, 0.0])),
            ("hagar, stuck beside player 4, at once", vec![], Call::OnSelf("weapon_hagar_sticked_think", ROCKET | 4)),
            ("hagar, it moves nearer, at once", vec![], Call::MoveTo(ROCKET | 4, 4, [30.0, 0.0, 0.0])),
            ("hagar, stuck by a player marked a projectile, at once", vec![(4, "flags", V::F(33288.0))], Call::OnSelf("weapon_hagar_sticked_think", ROCKET | 4)),
            ("hagar, stuck by a corpse, at once", vec![(4, "flags", V::F(520.0)), (4, "solid", V::F(5.0))], Call::OnSelf("weapon_hagar_sticked_think", ROCKET | 4)),
            ("hagar, it moves away, at once", vec![(4, "solid", V::F(3.0))], Call::MoveTo(ROCKET | 4, 4, [0.0, 0.0, 400.0])),
            ("hagar, stuck alone, hurt itself, no projectile flag, at once", vec![(ROCKET | 4, "takedamage", V::F(1.0)), (ROCKET | 4, "flags", V::F(0.0))], Call::OnSelf("weapon_hagar_sticked_think", ROCKET | 4)),
            ("hagar, stuck, thinking later, at once", vec![(ROCKET | 4, "nextthink", V::At(3.0)), (ROCKET | 4, "solid", V::F(2.0))], Call::OnSelf("weapon_hagar_sticked_think", ROCKET | 4)),
            ("hagar, back to sticky", vec![(0, "g_balance_hagar_secondary_mode", V::F(1.0))], Call::OnSelf("weapon_hagar_attack2", 4)),
            // What every projectile shares (`projectile_update*`,
            // `projectile_no_impact_check`, `weapon_*_projectile_velocity`).
            ("projectile helpers, player 4 back, at once", vec![], Call::OnSelf("PutClientInServer", 4)),
            ("projectile helpers, a rocket, moving, at once", vec![(4, "ammo_rockets", V::F(50.0)), (4, "weapon", V::F(9.0)), (4, "velocity_x", V::F(300.0)), (4, "velocity_y", V::F(-200.0)), (4, "velocity_z", V::F(50.0))], Call::OnSelf("weapon_rocketlauncher_attack", 4)),
            ("projectile helpers, newton, at once", vec![(0, "g_projectiles_newton_style", V::F(1.0))], Call::OnSelf("weapon_rocketlauncher_attack", 4)),
            ("projectile helpers, newton relative, at once", vec![(0, "g_projectiles_newton_style", V::F(2.0)), (0, "g_projectiles_newton_style_2_minfactor", V::F(0.7)), (0, "g_projectiles_newton_style_2_maxfactor", V::F(5.0))], Call::OnSelf("weapon_rocketlauncher_attack", 4)),
            ("projectile helpers, newton relative, bounded, at once", vec![(0, "g_projectiles_newton_style_2_maxfactor", V::F(1.1))], Call::OnSelf("weapon_rocketlauncher_attack", 4)),
            ("projectile helpers, newton along, at once", vec![(0, "g_projectiles_newton_style", V::F(3.0)), (0, "g_projectiles_newton_style_2_maxfactor", V::F(5.0))], Call::OnSelf("weapon_rocketlauncher_attack", 4)),
            ("projectile helpers, newton along, bounded, at once", vec![(0, "g_projectiles_newton_style_2_minfactor", V::F(1.05))], Call::OnSelf("weapon_rocketlauncher_attack", 4)),
            ("projectile helpers, an unknown style, faster, at once", vec![(0, "g_projectiles_newton_style", V::F(7.0)), (0, "g_weaponspeedfactor", V::F(1.5))], Call::OnSelf("weapon_rocketlauncher_attack", 4)),
            ("projectile helpers, tossed with no gravity, at once", vec![(0, "g_projectiles_newton_style", V::F(0.0)), (0, "g_weaponspeedfactor", V::F(1.0)), (ROCKET | 4, "gravity", V::F(0.0)), (ROCKET | 4, "movetype", V::F(6.0))], Call::EntArgs("weapon_setup_projectile_velocity", ROCKET | 4, &[])),
            ("projectile helpers, bouncing with no gravity, at once", vec![(ROCKET | 4, "gravity", V::F(0.0)), (ROCKET | 4, "movetype", V::F(10.0))], Call::EntArgs("weapon_setup_projectile_velocity", ROCKET | 4, &[])),
            ("projectile helpers, flying with no gravity, at once", vec![(ROCKET | 4, "gravity", V::F(0.0)), (ROCKET | 4, "movetype", V::F(5.0))], Call::EntArgs("weapon_setup_projectile_velocity", ROCKET | 4, &[])),
            ("projectile helpers, a grenade, at once", vec![], Call::OnSelf("weapon_grenadelauncher_attack2", 4)),
            ("projectile helpers, sent again, at once", vec![(ROCKET | 4, "SendFlags", V::F(0.0))], Call::EntArgs("projectile_update", ROCKET | 4, &[])),
            ("projectile helpers, sent again with angles, at once", vec![(ROCKET | 4, "SendFlags", V::F(0.0))], Call::EntArgs("projectile_update_angles", ROCKET | 4, &[])),
            ("projectile helpers, sent again as a rocket, at once", vec![(ROCKET | 4, "SendFlags", V::F(0.0))], Call::EntArgs("projectile_update_with_type", ROCKET | 4, &[[5.0; 3]])),
            ("projectile helpers, sent next frame, at once", vec![(ROCKET | 4, "SendFlags", V::F(0.0))], Call::EntArgs("projectile_update_next_frame", ROCKET | 4, &[])),
            ("projectile helpers, sent next frame again, at once", vec![(ROCKET | 4, "SendFlags", V::F(0.0))], Call::EntArgs("projectile_update_next_frame", ROCKET | 4, &[])),
            ("projectile helpers, sent, its think later, at once", vec![(ROCKET | 4, "SendFlags", V::F(0.0)), (ROCKET | 4, "csqcprojectile_oldnextthink", V::At(2.0))], Call::OnSelf("projectile_update_think", ROCKET | 4)),
            ("projectile helpers, sent next frame, a third time, at once", vec![(ROCKET | 4, "SendFlags", V::F(0.0))], Call::EntArgs("projectile_update_next_frame", ROCKET | 4, &[])),
            ("projectile helpers, sent next frame, a fourth time, at once", vec![(ROCKET | 4, "SendFlags", V::F(0.0))], Call::EntArgs("projectile_update_next_frame", ROCKET | 4, &[])),
            ("projectile helpers, sent, no think time, at once", vec![(ROCKET | 4, "SendFlags", V::F(0.0)), (ROCKET | 4, "csqcprojectile_oldnextthink", V::F(0.0))], Call::OnSelf("projectile_update_think", ROCKET | 4)),
            ("projectile helpers, sent next frame, a fifth time, at once", vec![(ROCKET | 4, "SendFlags", V::F(0.0))], Call::EntArgs("projectile_update_next_frame", ROCKET | 4, &[])),
            ("projectile helpers, sent, its think due, at once", vec![(ROCKET | 4, "SendFlags", V::F(0.0)), (ROCKET | 4, "csqcprojectile_oldnextthink", V::At(-0.5))], Call::OnSelf("projectile_update_think", ROCKET | 4)),
            ("projectile helpers, not sent, at once", vec![(ROCKET | 4, "SendFlags", V::F(0.0)), (ROCKET | 4, "SendEntity", V::F(0.0))], Call::EntArgs("projectile_update", ROCKET | 4, &[])),
            ("projectile helpers, a sky, at once", vec![(0, "trace_dphitq3surfaceflags", V::F(16.0))], Call::TouchBy("weapon_grenadelauncher_touch2", ROCKET | 4, 0)),
            ("projectile helpers, a wall, at once", vec![(0, "trace_dphitq3surfaceflags", V::F(0.0))], Call::TouchBy("weapon_grenadelauncher_touch2", ROCKET | 4, 0)),
            ("projectile helpers, a wall, fast, at once", vec![(ROCKET | 4, "velocity_x", V::F(3000.0)), (0, "trace_dphitq3surfaceflags", V::F(0.0))], Call::TouchBy("weapon_grenadelauncher_touch2", ROCKET | 4, 0)),
            ("projectile helpers, a wall, not sized, at once", vec![(ROCKET | 4, "size_x", V::F(0.0)), (ROCKET | 4, "size_y", V::F(0.0)), (ROCKET | 4, "size_z", V::F(0.0)), (0, "trace_dphitq3surfaceflags", V::F(0.0))], Call::TouchBy("weapon_grenadelauncher_touch2", ROCKET | 4, 0)),
            ("weapon helpers, player 4 back, at once", vec![(0, "map_starttime", V::F(0.0))], Call::OnSelf("PutClientInServer", 4)),
            ("weapon helpers, a shake, at once", vec![(0, "g_norecoil", V::F(0.0)), (0, "g_recoil_extra", V::F(0.0)), (4, "punchangle_x", V::F(1.0))], Call::Args("weapon_shake", 4, &[[3.0; 3]])),
            ("weapon helpers, a shake, extra recoil, at once", vec![(0, "g_recoil_extra", V::F(1.0))], Call::Args("weapon_shake", 4, &[[3.0; 3]])),
            ("weapon helpers, a shake, no recoil, at once", vec![(0, "g_recoil_extra", V::F(0.0)), (0, "g_norecoil", V::F(1.0))], Call::Args("weapon_shake", 4, &[[3.0; 3]])),
            ("weapon helpers, the rate, at once", vec![(0, "g_norecoil", V::F(0.0))], Call::OnSelf("weapon_rate_factor", 4)),
            ("weapon helpers, the rate, faster, at once", vec![(0, "g_weaponratefactor", V::F(2.0))], Call::OnSelf("weapon_rate_factor", 4)),
            ("weapon helpers, the rate, a factor of 0, at once", vec![(0, "g_weaponratefactor", V::F(0.0))], Call::OnSelf("weapon_rate_factor", 4)),
            ("weapon helpers, the rate, player 2's, at once", vec![(0, "g_weaponratefactor", V::F(0.5))], Call::EntArgs("weapon_rate_factor_for", 2, &[])),
            ("weapon helpers, player 4 back again, at once", vec![], Call::OnSelf("PutClientInServer", 4)),
            ("weapon helpers, a ghost, player 4 not hurt", vec![(4, "takedamage", V::F(0.0)), (0, "akimbo_supported_weapons", V::F(8388607.0)), (4, "akimbo_finished", V::At(20.0))], Call::OnSelf("akimbo_weapon_frame", 4)),
            ("weapon helpers, the rate, by the ghost, at once", vec![(0, "g_akimbo_weaponratefactor", V::F(0.5)), (0, "g_akimbo_weaponratefactor_for", V::F(8388607.0))], Call::OnSelf("weapon_rate_factor", GHOST | 4)),
            ("weapon helpers, the rate, player 4's, asked by player 2, at once", vec![], Call::Args("weapon_rate_factor_for", 2, &[[E4; 3]])),
            ("weapon helpers, the ghost over", vec![(4, "akimbo_finished", V::F(0.0)), (4, "takedamage", V::F(2.0))], Call::OnSelf("akimbo_weapon_frame", 4)),
            ("weapon helpers, switching, at once", vec![(0, "g_weaponratefactor", V::F(1.0)), (4, "switchweapon", V::F(2.0)), (4, "cnt", V::F(0.0))], Call::EntArgs("weapon_switch_force", 4, &[[3.0; 3]])),
            ("weapon helpers, switching to the same, at once", vec![(4, "cnt", V::F(7.0))], Call::EntArgs("weapon_switch_force", 4, &[[3.0; 3]])),
            ("weapon helpers, switching to none, at once", vec![], Call::EntArgs("weapon_switch_force", 4, &[[0.0; 3]])),
            ("weapon helpers, switching from none, at once", vec![], Call::EntArgs("weapon_switch_force", 4, &[[5.0; 3]])),
            ("weapon helpers, ready, at once", vec![], Call::OnSelf("weapon_ready", 4)),
            ("weapon helpers, a rocket, at once", vec![(4, "ammo_rockets", V::F(50.0)), (4, "items", V::F(0.0))], Call::OnSelf("weapon_rocketlauncher_attack", 4)),
            ("weapon helpers, a rocket made ready, at once", vec![], Call::OnSelf("weapon_ready", ROCKET | 4)),
            ("weapon helpers, a rocket premoved, at once", vec![], Call::EntArgs("projectile_premove", ROCKET | 4, &[[0.1; 3]])),
            ("weapon helpers, a rocket premoved into a wall, at once", vec![], Call::EntArgs("projectile_premove", ROCKET | 4, &[[5.0; 3]])),
            ("weapon helpers, a rocket tossed, premoved, at once", vec![(ROCKET | 4, "movetype", V::F(6.0)), (ROCKET | 4, "gravity", V::F(0.0))], Call::EntArgs("projectile_premove", ROCKET | 4, &[[0.1; 3]])),
            ("weapon helpers, a rocket bouncing, premoved, at once", vec![(ROCKET | 4, "movetype", V::F(10.0)), (ROCKET | 4, "gravity", V::F(0.5))], Call::EntArgs("projectile_premove", ROCKET | 4, &[[0.1; 3]])),
            ("weapon helpers, projectiles checked, at once", vec![(ROCKET | 4, "movetype", V::F(9.0)), (ROCKET | 4, "SendFlags", V::F(0.0)), (ROCKET | 4, "csqcprojectile_oldorigin_x", V::F(0.0))], Call::Args("projectile_check", 4, &[])),
            ("weapon helpers, projectiles checked, not moved, at once", vec![(ROCKET | 4, "SendFlags", V::F(0.0))], Call::Args("projectile_check", 4, &[])),
            ("weapon helpers, projectiles checked, animated, at once", vec![(ROCKET | 4, "csqcprojectile_clientanimate", V::F(1.0)), (ROCKET | 4, "csqcprojectile_oldorigin_x", V::F(0.0))], Call::Args("projectile_check", 4, &[])),
            ("weapon helpers, projectiles checked, animated, on the ground, at once", vec![(ROCKET | 4, "flags", V::F(33280.0)), (ROCKET | 4, "csqcprojectile_oldorigin_x", V::F(0.0))], Call::Args("projectile_check", 4, &[])),
            ("weapon helpers, projectiles checked, stuck to player 2, at once", vec![(ROCKET | 4, "flags", V::F(32768.0)), (ROCKET | 4, "movetype", V::F(12.0)), (ROCKET | 4, "aiment", V::Ent(2)), (ROCKET | 4, "angles_y", V::F(33.0)), (ROCKET | 4, "csqcprojectile_oldorigin_x", V::F(0.0))], Call::Args("projectile_check", 4, &[])),
            ("weapon helpers, projectiles checked, stuck, not turned, at once", vec![(ROCKET | 4, "SendFlags", V::F(0.0))], Call::Args("projectile_check", 4, &[])),
            ("weapon helpers, projectiles checked, stuck to nothing, at once", vec![(ROCKET | 4, "SendFlags", V::F(0.0)), (ROCKET | 4, "aiment", V::Raw(0)), (ROCKET | 4, "csqcprojectile_oldorigin_z", V::F(-50.0))], Call::Args("projectile_check", 4, &[])),
            ("weapon helpers, a rocket stuck to player 2, at once", vec![(ROCKET | 4, "movetype", V::F(9.0)), (ROCKET | 4, "flags", V::F(33280.0)), (ROCKET | 4, "SendFlags", V::F(0.0)), (2, "angles_x", V::F(15.0)), (2, "angles_y", V::F(-40.0))], Call::EntArgs("projectile_stick", ROCKET | 4, &[[E2; 3], [10.0, 20.0, 30.0]])),
            ("weapon helpers, a stuck rocket stuck again, at once", vec![], Call::EntArgs("projectile_stick", ROCKET | 4, &[[0.0; 3], [1.0, 2.0, 3.0]])),
            ("weapon helpers, a rocket stuck to the world, at once", vec![(ROCKET | 4, "movetype", V::F(9.0)), (ROCKET | 4, "SendFlags", V::F(0.0))], Call::EntArgs("projectile_stick", ROCKET | 4, &[[0.0; 3], [5.0, 6.0, 7.0]])),
            ("weapon helpers, a rocket stuck in place stuck again, at once", vec![], Call::EntArgs("projectile_stick", ROCKET | 4, &[[E2; 3], [1.0, 2.0, 3.0]])),
            ("weapon helpers, a rocket teleported, at once", vec![(ROCKET | 4, "movetype", V::F(9.0)), (ROCKET | 4, "SendFlags", V::F(0.0)), (ROCKET | 4, "velocity_x", V::F(300.0)), (ROCKET | 4, "velocity_z", V::F(-40.0))], Call::EntArgs("projectile_update_after_teleport", ROCKET | 4, &[])),
            ("weapon helpers, a player teleported, at once", vec![], Call::EntArgs("projectile_update_after_teleport", 4, &[])),
            ("weapon helpers, to the same weapon, at once", vec![(4, "weapons", V::F(1023.0)), (4, "switchweapon", V::F(1.0)), (4, "cnt", V::F(0.0))], Call::Args("weapon_switch", 4, &[[1.0; 3]])),
            ("weapon helpers, to the shotgun, at once", vec![], Call::Args("weapon_switch", 4, &[[2.0; 3]])),
            ("weapon helpers, to the hagar, at once", vec![], Call::Args("weapon_switch", 4, &[[8.0; 3]])),
            ("weapon helpers, to the hagar, empty, at once", vec![(0, "g_weapon_switch_to_empty", V::F(1.0))], Call::Args("weapon_switch", 4, &[[8.0; 3]])),
            ("weapon helpers, to the rocket launcher, empty, at once", vec![(4, "ammo_rockets", V::F(0.0))], Call::Args("weapon_switch", 4, &[[9.0; 3]])),
            ("weapon helpers, to the rocket launcher, at once", vec![(0, "g_weapon_switch_to_empty", V::F(0.0)), (4, "switchweapon", V::F(1.0))], Call::Args("weapon_switch", 4, &[[9.0; 3]])),
            ("weapon helpers, the shotgun set up, at once", vec![(4, "items", V::F(8191.0)), (4, "ammoclip", V::F(5.0)), (4, "ammoclipmax", V::F(9.0))], Call::Args("weapon_setup", 4, &[[2.0; 3]])),
            ("weapon helpers, the rocket launcher set up, at once", vec![], Call::Args("weapon_setup", 4, &[[9.0; 3]])),
            ("weapon helpers, no weapon at all, cleared, at once", vec![(4, "weapon", V::F(-1.0)), (4, "switchweapon", V::F(0.0))], Call::OnSelf("weapon_clear", 4)),
            ("weapon helpers, cleared, switching, at once", vec![(4, "weapon", V::F(3.0)), (4, "switchweapon", V::F(3.0))], Call::OnSelf("weapon_clear", 4)),
            ("weapon helpers, cleared, switching to none, at once", vec![(4, "weapon", V::F(3.0)), (4, "switchweapon", V::F(0.0)), (WEAPON | 4, "effects", V::F(8.0))], Call::OnSelf("weapon_clear", 4)),
            ("weapon helpers, a rocket cleared, at once", vec![], Call::OnSelf("weapon_clear", ROCKET | 4)),
            ("weapon helpers, given nothing, at once", vec![(0, "other", V::Ent(4))], Call::EntArgs("weapon_give", 2, &[[0.0; 3], [0.0; 3]])),
            ("weapon helpers, the hagar given, at once", vec![(2, "weapons", V::F(1.0)), (2, "weapons_extra", V::F(0.0))], Call::EntArgs("weapon_give", 2, &[[8.0; 3], [0.0; 3]])),
            ("weapon helpers, a nex given by a rocket, at once", vec![(0, "other", V::Ent(ROCKET | 4))], Call::EntArgs("weapon_give", 2, &[[7.0; 3], [0.0; 3]])),
            ("weapon helpers, the shotgun carried, at once", vec![(4, "weapons", V::F(1023.0)), (4, "items", V::F(0.0)), (4, "hasweapon_complain_spam", V::F(0.0))], Call::EntArgs("weapon_carried", 4, &[[2.0; 3], [0.0; 3], [0.0; 3]])),
            ("weapon helpers, the shotgun carried with shells, at once", vec![(4, "ammo_shells", V::F(50.0))], Call::EntArgs("weapon_carried", 4, &[[2.0; 3], [1.0; 3], [0.0; 3]])),
            ("weapon helpers, the shotgun carried without shells, at once", vec![(4, "ammo_shells", V::F(0.0))], Call::EntArgs("weapon_carried", 4, &[[2.0; 3], [1.0; 3], [1.0; 3]])),
            ("weapon helpers, the shotgun carried without shells, asked again, at once", vec![], Call::EntArgs("weapon_carried", 4, &[[2.0; 3], [1.0; 3], [1.0; 3]])),
            ("weapon helpers, player 4's shotgun asked by player 2, at once", vec![(4, "ammo_shells", V::F(50.0)), (2, "ammo_shells", V::F(0.0)), (2, "items", V::F(0.0))], Call::Args("weapon_carried", 2, &[[E4; 3], [2.0; 3], [1.0; 3], [0.0; 3]])),
            ("weapon helpers, the shotgun carried, unlimited, at once", vec![(4, "items", V::F(1.0)), (4, "hasweapon_complain_spam", V::F(0.0))], Call::EntArgs("weapon_carried", 4, &[[2.0; 3], [1.0; 3], [1.0; 3]])),
            ("weapon helpers, the rocket launcher not carried, at once", vec![(4, "items", V::F(0.0)), (4, "weapons", V::F(1.0)), (0, "weapon_spawned_list", V::F(1023.0)), (4, "hasweapon_complain_spam", V::F(0.0))], Call::EntArgs("weapon_carried", 4, &[[9.0; 3], [0.0; 3], [1.0; 3]])),
            ("weapon helpers, the rocket launcher not carried, spawns shown, at once", vec![(0, "g_showweaponspawns", V::F(1.0)), (4, "client_flags", V::F(2.0)), (4, "hasweapon_complain_spam", V::F(0.0))], Call::EntArgs("weapon_carried", 4, &[[9.0; 3], [0.0; 3], [1.0; 3]])),
            ("weapon helpers, the rocket launcher not in the map, at once", vec![(0, "g_showweaponspawns", V::F(0.0)), (4, "client_flags", V::F(0.0)), (0, "weapon_spawned_list", V::F(0.0)), (0, "weapon_spawned_extra_list", V::F(0.0)), (4, "hasweapon_complain_spam", V::F(0.0))], Call::EntArgs("weapon_carried", 4, &[[9.0; 3], [0.0; 3], [1.0; 3]])),
            ("weapon helpers, no weapon carried, at once", vec![(4, "hasweapon_complain_spam", V::F(0.0))], Call::EntArgs("weapon_carried", 4, &[[0.0; 3], [0.0; 3], [1.0; 3]])),
            ("weapon helpers, a late weapon carried, at once", vec![(4, "weapons_extra", V::F(16777215.0))], Call::EntArgs("weapon_carried", 4, &[[30.0; 3], [0.0; 3], [0.0; 3]])),
            ("weapon helpers, a late weapon not carried, at once", vec![(4, "weapons_extra", V::F(0.0)), (4, "hasweapon_complain_spam", V::F(0.0))], Call::EntArgs("weapon_carried", 4, &[[30.0; 3], [0.0; 3], [1.0; 3]])),
            ("weapon helpers, the laser thrown, at once", vec![], Call::Args("weapon_throwable", 4, &[[1.0; 3]])),
            ("weapon helpers, the laser thrown, no ammo needed, at once", vec![(0, "g_weapon_throw_noammo", V::F(1.0))], Call::Args("weapon_throwable", 4, &[[1.0; 3]])),
            ("weapon helpers, the shotgun thrown, at once", vec![(0, "g_weapon_throw_noammo", V::F(0.0))], Call::Args("weapon_throwable", 4, &[[2.0; 3]])),
            ("weapon helpers, a start shotgun thrown, at once", vec![(0, "player_start_weapons", V::F(3.0))], Call::Args("weapon_throwable", 4, &[[2.0; 3]])),
            ("weapon helpers, a start shotgun thrown, unlimited, at once", vec![(0, "player_start_items", V::F(1.0))], Call::Args("weapon_throwable", 4, &[[2.0; 3]])),
            ("weapon helpers, a start shotgun thrown, unlimited superweapons, at once", vec![(0, "player_start_items", V::F(2.0))], Call::Args("weapon_throwable", 4, &[[2.0; 3]])),
            ("weapon helpers, no weapon thrown, at once", vec![], Call::Args("weapon_throwable", 4, &[[0.0; 3]])),
            ("weapon helpers, a late weapon thrown, at once", vec![(0, "player_start_weapons_extra", V::F(16777215.0))], Call::Args("weapon_throwable", 4, &[[30.0; 3]])),
            ("weapon helpers, a late weapon thrown, not at the start, at once", vec![(0, "player_start_weapons_extra", V::F(0.0)), (4, "weapons", V::F(1023.0)), (4, "weapons_extra", V::F(0.0))], Call::Args("weapon_throwable", 4, &[[30.0; 3]])),
            ("weapon helpers, a shot origin, at once", vec![(0, "g_shootfromeye", V::F(0.0)), (0, "g_shootfromcenter", V::F(0.0)), (4, "cvar_cl_gunalign", V::F(1.0))], Call::Args("weapon_shotorg_adjust", WEAPON | 4, &[[26.0, 9.0, -16.0], [0.0; 3], [0.0; 3], [0.0; 3]])),
            ("weapon helpers, a shot origin, left, at once", vec![(4, "cvar_cl_gunalign", V::F(2.0))], Call::Args("weapon_shotorg_adjust", WEAPON | 4, &[[26.0, 9.0, -16.0], [0.0; 3], [0.0; 3], [0.0; 3]])),
            ("weapon helpers, a shot origin seen, at once", vec![(4, "cvar_cl_gunalign", V::F(1.0))], Call::Args("weapon_shotorg_adjust", WEAPON | 4, &[[26.0, 9.0, -16.0], [0.0; 3], [1.0; 3], [0.0; 3]])),
            ("weapon helpers, a shot origin seen, left, at once", vec![(4, "cvar_cl_gunalign", V::F(2.0))], Call::Args("weapon_shotorg_adjust", WEAPON | 4, &[[26.0, 9.0, -16.0], [0.0; 3], [1.0; 3], [0.0; 3]])),
            ("weapon helpers, a shot origin seen, centred, at once", vec![(4, "cvar_cl_gunalign", V::F(11.0))], Call::Args("weapon_shotorg_adjust", WEAPON | 4, &[[26.0, 9.0, -16.0], [1.0; 3], [1.0; 3], [0.0; 3]])),
            ("weapon helpers, a shot origin seen, centred not allowed, at once", vec![(4, "cvar_cl_gunalign", V::F(3.0))], Call::Args("weapon_shotorg_adjust", WEAPON | 4, &[[26.0, 9.0, -16.0], [0.0; 3], [1.0; 3], [0.0; 3]])),
            ("weapon helpers, a shot origin seen, left or centred, at once", vec![(4, "cvar_cl_gunalign", V::F(12.0))], Call::Args("weapon_shotorg_adjust", WEAPON | 4, &[[26.0, 9.0, -16.0], [0.0; 3], [1.0; 3], [0.0; 3]])),
            ("weapon helpers, a shot origin seen, left not centred, at once", vec![(4, "cvar_cl_gunalign", V::F(4.0))], Call::Args("weapon_shotorg_adjust", WEAPON | 4, &[[26.0, 9.0, -16.0], [0.0; 3], [1.0; 3], [0.0; 3]])),
            ("weapon helpers, a shot origin seen, no side, at once", vec![(4, "cvar_cl_gunalign", V::F(8.0))], Call::Args("weapon_shotorg_adjust", WEAPON | 4, &[[26.0, 9.0, -16.0], [0.0; 3], [1.0; 3], [0.0; 3]])),
            ("weapon helpers, a shot origin seen, other side, at once", vec![(4, "cvar_cl_gunalign", V::F(15.0))], Call::Args("weapon_shotorg_adjust", WEAPON | 4, &[[26.0, 9.0, -16.0], [0.0; 3], [1.0; 3], [0.0; 3]])),
            ("weapon helpers, a shot origin from the eye, at once", vec![(0, "g_shootfromeye", V::F(1.0))], Call::Args("weapon_shotorg_adjust", WEAPON | 4, &[[26.0, 9.0, -16.0], [0.0; 3], [0.0; 3], [0.0; 3]])),
            ("weapon helpers, a shot origin from the eye, seen, at once", vec![], Call::Args("weapon_shotorg_adjust", WEAPON | 4, &[[26.0, 9.0, -16.0], [0.0; 3], [1.0; 3], [0.0; 3]])),
            ("weapon helpers, a shot origin from the centre, at once", vec![(0, "g_shootfromeye", V::F(0.0)), (0, "g_shootfromcenter", V::F(1.0))], Call::Args("weapon_shotorg_adjust", WEAPON | 4, &[[26.0, 9.0, -16.0], [0.0; 3], [0.0; 3], [0.0; 3]])),
            ("weapon helpers, a shot origin from the centre, seen, at once", vec![], Call::Args("weapon_shotorg_adjust", WEAPON | 4, &[[26.0, 9.0, -16.0], [0.0; 3], [1.0; 3], [0.0; 3]])),
            ("weapon helpers, a ghost's shot origin, at once", vec![], Call::Args("weapon_shotorg_adjust", WEAPON | 4, &[[26.0, 9.0, -16.0], [0.0; 3], [0.0; 3], [1.0; 3]])),
            ("weapon helpers, a mirrored ghost's shot origin, at once", vec![], Call::Args("weapon_shotorg_adjust", WEAPON | 4, &[[26.0, 9.0, -16.0], [0.0; 3], [0.0; 3], [2.0; 3]])),
            ("weapon helpers, a centred ghost's shot origin, at once", vec![], Call::Args("weapon_shotorg_adjust", WEAPON | 4, &[[26.0, 9.0, -16.0], [0.0; 3], [0.0; 3], [3.0; 3]])),
            ("weapon helpers, a centred ghost's shot origin, from the eye, at once", vec![(0, "g_shootfromeye", V::F(1.0))], Call::Args("weapon_shotorg_adjust", WEAPON | 4, &[[26.0, 9.0, -16.0], [0.0; 3], [0.0; 3], [3.0; 3]])),
            ("weapon helpers, a mirrored ghost's shot origin in the middle, at once", vec![], Call::Args("weapon_shotorg_adjust", WEAPON | 4, &[[26.0, 0.0, -16.0], [0.0; 3], [0.0; 3], [2.0; 3]])),
            ("weapon helpers, a shot origin from the client in the middle, left, at once", vec![(4, "cvar_cl_gunalign", V::F(2.0))], Call::Args("weapon_shotorg_adjustfromclient", WEAPON | 4, &[[26.0, 0.0, -16.0], [1.0; 3], [0.0; 3]])),
            ("weapon helpers, a shot origin from the client in the middle, left not centred, at once", vec![(4, "cvar_cl_gunalign", V::F(4.0))], Call::Args("weapon_shotorg_adjustfromclient", WEAPON | 4, &[[26.0, 0.0, -16.0], [1.0; 3], [0.0; 3]])),
            ("weapon helpers, a mirrored ghost's shot origin seen, at once", vec![], Call::Args("weapon_shotorg_adjust", WEAPON | 4, &[[26.0, 9.0, -16.0], [0.0; 3], [1.0; 3], [2.0; 3]])),
            ("weapon helpers, a ghost's shot origin, other, at once", vec![(0, "g_shootfromeye", V::F(0.0)), (0, "g_shootfromcenter", V::F(0.0))], Call::Args("weapon_shotorg_adjust", WEAPON | 4, &[[26.0, 9.0, -16.0], [0.0; 3], [0.0; 3], [7.0; 3]])),
            ("weapon helpers, a shot origin from the client, right, at once", vec![(4, "cvar_cl_gunalign", V::F(1.0))], Call::Args("weapon_shotorg_adjustfromclient", WEAPON | 4, &[[26.0, 0.0, -16.0], [1.0; 3], [1.0; 3]])),
            ("weapon helpers, a shot origin from the client, left, at once", vec![(4, "cvar_cl_gunalign", V::F(2.0))], Call::Args("weapon_shotorg_adjustfromclient", WEAPON | 4, &[[26.0, 0.0, -16.0], [1.0; 3], [1.0; 3]])),
            ("weapon helpers, a shot origin from the client, centred, at once", vec![(4, "cvar_cl_gunalign", V::F(3.0))], Call::Args("weapon_shotorg_adjustfromclient", WEAPON | 4, &[[26.0, 0.0, -16.0], [1.0; 3], [1.0; 3]])),
            ("weapon helpers, a shot origin from the client, right not centred, at once", vec![(4, "cvar_cl_gunalign", V::F(3.0))], Call::Args("weapon_shotorg_adjustfromclient", WEAPON | 4, &[[26.0, 0.0, -16.0], [1.0; 3], [0.0; 3]])),
            ("weapon helpers, a shot origin from the client, left or centred, at once", vec![(4, "cvar_cl_gunalign", V::F(4.0))], Call::Args("weapon_shotorg_adjustfromclient", WEAPON | 4, &[[26.0, 0.0, -16.0], [1.0; 3], [1.0; 3]])),
            ("weapon helpers, a shot origin from the client, left not centred, at once", vec![(4, "cvar_cl_gunalign", V::F(4.0))], Call::Args("weapon_shotorg_adjustfromclient", WEAPON | 4, &[[26.0, 0.0, -16.0], [1.0; 3], [0.0; 3]])),
            ("weapon helpers, a shot origin from the client, left with the centre bit, at once", vec![(4, "cvar_cl_gunalign", V::F(10.0))], Call::Args("weapon_shotorg_adjustfromclient", WEAPON | 4, &[[26.0, 9.0, -16.0], [1.0; 3], [1.0; 3]])),
            ("weapon helpers, a shot origin from the client, none, at once", vec![(4, "cvar_cl_gunalign", V::F(0.0))], Call::Args("weapon_shotorg_adjustfromclient", WEAPON | 4, &[[26.0, 0.0, -16.0], [1.0; 3], [1.0; 3]])),
            ("weapon helpers, a shot origin from the client, none not centred, at once", vec![(4, "cvar_cl_gunalign", V::F(0.0))], Call::Args("weapon_shotorg_adjustfromclient", WEAPON | 4, &[[26.0, 0.0, -16.0], [1.0; 3], [0.0; 3]])),
            ("weapon helpers, a muzzle flash, at once", vec![(0, "sv_qcweaponanimation", V::F(0.0)), (WEAPON | 4, "oldorigin_x", V::F(0.0))], Call::Args("weapon_flash", 4, &[[1.0; 3]])),
            ("weapon helpers, a muzzle flash ahead, at once", vec![(WEAPON | 4, "oldorigin_x", V::F(5.0))], Call::Args("weapon_flash", 4, &[[1.0; 3]])),
            ("weapon helpers, a muzzle flash, animated by QuakeC, at once", vec![(0, "sv_qcweaponanimation", V::F(1.0)), (0, "weapon_shotorg_x", V::F(10.0)), (0, "weapon_shotdir_y", V::F(1.0))], Call::Args("weapon_flash", 4, &[[1.0; 3]])),
            ("weapon helpers, no QuakeC animation, at once", vec![(0, "sv_qcweaponanimation", V::F(0.0)), (WEAPON | 4, "oldorigin_x", V::F(0.0)), (4, "cvar_cl_gunalign", V::F(1.0))], Call::OnSelf("weapon_ready", 4)),
            ("weapon helpers, the next weapon, at once", vec![(4, "weapons", V::F(1023.0)), (4, "items", V::F(0.0)), (4, "ammo_shells", V::F(50.0)), (4, "ammo_nails", V::F(100.0)), (4, "ammo_rockets", V::F(50.0)), (4, "ammo_cells", V::F(100.0)), (0, "g_weapon_switch_to_empty", V::F(0.0)), (0, "weapon_spawned_list", V::F(1023.0)), (4, "switchweapon", V::F(2.0))], Call::Args("weapon_next", 4, &[[0.0; 3]])),
            ("weapon helpers, the previous weapon, at once", vec![(4, "switchweapon", V::F(2.0))], Call::Args("weapon_previous", 4, &[[0.0; 3]])),
            ("weapon helpers, the next weapon by impulse, at once", vec![(4, "switchweapon", V::F(5.0))], Call::Args("weapon_next", 4, &[[1.0; 3]])),
            ("weapon helpers, the previous weapon by impulse, at once", vec![(4, "switchweapon", V::F(5.0))], Call::Args("weapon_previous", 4, &[[1.0; 3]])),
            ("weapon helpers, the next weapon from the first, at once", vec![(4, "switchweapon", V::F(1.0))], Call::Args("weapon_next", 4, &[[0.0; 3]])),
            ("weapon helpers, the previous weapon from the first, at once", vec![(4, "switchweapon", V::F(1.0))], Call::Args("weapon_previous", 4, &[[0.0; 3]])),
            ("weapon helpers, the next weapon from none, at once", vec![(4, "switchweapon", V::F(0.0))], Call::Args("weapon_next", 4, &[[0.0; 3]])),
            ("weapon helpers, the next weapon, no rockets, at once", vec![(4, "ammo_rockets", V::F(0.0)), (4, "switchweapon", V::F(8.0))], Call::Args("weapon_next", 4, &[[0.0; 3]])),
            ("weapon helpers, the next weapon, no rockets, empty allowed, at once", vec![(0, "g_weapon_switch_to_empty", V::F(1.0)), (4, "switchweapon", V::F(8.0))], Call::Args("weapon_next", 4, &[[0.0; 3]])),
            ("weapon helpers, the next weapon, few weapons, at once", vec![(0, "g_weapon_switch_to_empty", V::F(0.0)), (4, "weapons", V::F(3.0)), (0, "weapon_spawned_list", V::F(0.0)), (4, "switchweapon", V::F(2.0))], Call::Args("weapon_next", 4, &[[0.0; 3]])),
            ("weapon helpers, the previous weapon, few weapons, at once", vec![(4, "switchweapon", V::F(1.0))], Call::Args("weapon_previous", 4, &[[0.0; 3]])),
            ("weapon helpers, a weapon by impulse, at once", vec![(4, "weapons", V::F(1023.0)), (4, "items", V::F(0.0)), (4, "ammo_shells", V::F(50.0)), (4, "ammo_nails", V::F(100.0)), (4, "ammo_rockets", V::F(50.0)), (4, "ammo_cells", V::F(100.0)), (0, "g_weapon_switch_to_empty", V::F(0.0)), (0, "weapon_spawned_list", V::F(1023.0)), (4, "switchweapon", V::F(2.0)), (4, "weaponcomplainindex", V::F(0.0))], Call::Args("weapon_next_on_impulse", 4, &[[9.0; 3]])),
            ("weapon helpers, a weapon by impulse without ammunition, at once", vec![(4, "ammo_rockets", V::F(0.0)), (4, "hasweapon_complain_spam", V::F(0.0))], Call::Args("weapon_next_on_impulse", 4, &[[9.0; 3]])),
            ("weapon helpers, a weapon by impulse without ammunition, again, at once", vec![(4, "hasweapon_complain_spam", V::F(0.0))], Call::Args("weapon_next_on_impulse", 4, &[[9.0; 3]])),
            ("weapon helpers, a shared impulse without ammunition, at once", vec![(4, "ammo_cells", V::F(0.0)), (4, "ammo_nails", V::F(0.0)), (4, "hasweapon_complain_spam", V::F(0.0))], Call::Args("weapon_next_on_impulse", 4, &[[3.0; 3]])),
            ("weapon helpers, a shared impulse without ammunition, again, at once", vec![(4, "hasweapon_complain_spam", V::F(0.0))], Call::Args("weapon_next_on_impulse", 4, &[[3.0; 3]])),
            ("weapon helpers, a weapon by impulse not held, at once", vec![(4, "weapons", V::F(1.0)), (0, "weapon_spawned_list", V::F(0.0)), (4, "hasweapon_complain_spam", V::F(0.0))], Call::Args("weapon_next_on_impulse", 4, &[[9.0; 3]])),
            ("weapon helpers, a weapon by impulse in the map, not held, at once", vec![(0, "weapon_spawned_list", V::F(1023.0)), (4, "hasweapon_complain_spam", V::F(0.0))], Call::Args("weapon_next_on_impulse", 4, &[[9.0; 3]])),
            ("weapon helpers, a weapon by impulse 0, at once", vec![(4, "weapons", V::F(1023.0)), (4, "hasweapon_complain_spam", V::F(0.0)), (4, "switchweapon", V::F(2.0))], Call::Args("weapon_next_on_impulse", 4, &[[0.0; 3]])),
            ("weapon helpers, the best weapon, at once", vec![(4, "weapons", V::F(1023.0)), (4, "items", V::F(0.0)), (4, "ammo_shells", V::F(50.0)), (4, "ammo_nails", V::F(100.0)), (4, "ammo_rockets", V::F(50.0)), (4, "ammo_cells", V::F(100.0)), (0, "g_weapon_switch_to_empty", V::F(0.0)), (0, "weapon_spawned_list", V::F(1023.0))], Call::EntArgs("weapon_best", 4, &[])),
            ("weapon helpers, the best weapon, without ammunition, at once", vec![(4, "ammo_shells", V::F(0.0)), (4, "ammo_nails", V::F(0.0)), (4, "ammo_rockets", V::F(0.0)), (4, "ammo_cells", V::F(0.0))], Call::EntArgs("weapon_best", 4, &[])),
            ("weapon helpers, weapons back, at once", vec![(4, "weapons", V::F(1023.0)), (4, "items", V::F(0.0)), (4, "ammo_shells", V::F(50.0)), (4, "ammo_nails", V::F(100.0)), (4, "ammo_rockets", V::F(50.0)), (4, "ammo_cells", V::F(100.0)), (0, "g_weapon_switch_to_empty", V::F(0.0)), (0, "weapon_spawned_list", V::F(1023.0)), (4, "switchweapon", V::F(2.0))], Call::OnSelf("weapon_ready", 4)),
            ("weapon helpers, a late weapon given, at once", vec![(0, "other", V::Ent(4))], Call::EntArgs("weapon_give", 2, &[[30.0; 3], [0.0; 3]])),
            ("weapon helpers, a weapon given to an observer, at once", vec![(4, "classname", V::Str("observer"))], Call::EntArgs("weapon_give", 2, &[[6.0; 3], [0.0; 3]])),
            ("weapon helpers, a player again, at once", vec![(4, "classname", V::Str("player"))], Call::OnSelf("weapon_ready", 4)),
            ("weapon helpers, back to the laser, at once", vec![(0, "other", V::Raw(0)), (4, "weapon", V::F(1.0)), (4, "switchweapon", V::F(1.0))], Call::Args("weapon_setup", 4, &[[1.0; 3]])),
            ("weapon helpers, the rocket gone", vec![(ROCKET | 4, "csqcprojectile_clientanimate", V::F(0.0))], Call::OnSelf("weapon_rocketlauncher_explode", ROCKET | 4)),
            ("projectile helpers, player 4 still", vec![(4, "velocity_x", V::F(0.0)), (4, "velocity_y", V::F(0.0)), (4, "velocity_z", V::F(0.0))], Call::OnSelf("PutClientInServer", 4)),
            // The weapon accuracy (`weapon_score_fires`, `weapon_score_hits`).
            ("weapon score, player 4 back, at once", vec![], Call::OnSelf("PutClientInServer", 4)),
            ("weapon score, rockets fired", vec![], Call::Args("weapon_score_fires", 4, &[[E4; 3], [9.0; 3], [1.0; 3]])),
            ("weapon score, rockets fired again", vec![], Call::Args("weapon_score_fires", 4, &[[E4; 3], [9.0; 3], [3.0; 3]])),
            ("weapon score, a rocket hit", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0))], Call::Args("weapon_score_hits", 4, &[[E4; 3], [E2; 3], [9.0; 3], [1.0; 3], [80.0; 3]])),
            ("weapon score, a secondary hit", vec![], Call::Args("weapon_score_hits", 4, &[[E4; 3], [E2; 3], [265.0; 3], [1.0; 3], [20.0; 3]])),
            ("weapon score, a nex hit, more damage", vec![], Call::Args("weapon_score_hits", 4, &[[E4; 3], [E2; 3], [7.0; 3], [1.0; 3], [300.0; 3]])),
            ("weapon score, nex fired", vec![], Call::Args("weapon_score_fires", 4, &[[E4; 3], [7.0; 3], [1.0; 3]])),
            ("weapon score, a nex hit with no shot", vec![], Call::Args("weapon_score_hits", 4, &[[E4; 3], [E2; 3], [7.0; 3], [2.0; 3], [10.0; 3]])),
            ("weapon score, a special death", vec![], Call::Args("weapon_score_hits", 4, &[[E4; 3], [E2; 3], [10005.0; 3], [1.0; 3], [80.0; 3]])),
            ("weapon score, an invalid weapon", vec![], Call::Args("weapon_score_hits", 4, &[[E4; 3], [E2; 3], [45.0; 3], [1.0; 3], [80.0; 3]])),
            ("weapon score, a shot of no weapon", vec![], Call::Args("weapon_score_fires", 4, &[[E4; 3], [0.0; 3], [1.0; 3]])),
            ("weapon score, a hit on itself", vec![], Call::Args("weapon_score_hits", 4, &[[E4; 3], [E4; 3], [9.0; 3], [1.0; 3], [80.0; 3]])),
            ("weapon score, a hit on a dead player", vec![(2, "deadflag", V::F(1.0))], Call::Args("weapon_score_hits", 4, &[[E4; 3], [E2; 3], [9.0; 3], [1.0; 3], [80.0; 3]])),
            ("weapon score, a hit on no creature", vec![(2, "deadflag", V::F(0.0)), (2, "iscreature", V::F(0.0))], Call::Args("weapon_score_hits", 4, &[[E4; 3], [E2; 3], [9.0; 3], [1.0; 3], [80.0; 3]])),
            ("weapon score, a hit on a team mate", vec![(2, "iscreature", V::F(1.0)), (0, "team_teams", V::F(2.0)), (2, "team", V::F(5.0)), (4, "team", V::F(5.0))], Call::Args("weapon_score_hits", 4, &[[E4; 3], [E2; 3], [9.0; 3], [1.0; 3], [80.0; 3]])),
            ("weapon score, a hit on another team", vec![(4, "team", V::F(14.0))], Call::Args("weapon_score_hits", 4, &[[E4; 3], [E2; 3], [9.0; 3], [1.0; 3], [80.0; 3]])),
            ("weapon score, a hit in warmup", vec![(0, "team_teams", V::F(0.0)), (2, "team", V::F(0.0)), (4, "team", V::F(0.0)), (0, "warmup_active", V::F(1.0))], Call::Args("weapon_score_hits", 4, &[[E4; 3], [E2; 3], [9.0; 3], [1.0; 3], [80.0; 3]])),
            ("weapon score, a shot in warmup", vec![], Call::Args("weapon_score_fires", 4, &[[E4; 3], [9.0; 3], [1.0; 3]])),
            ("weapon score, a hit before the match", vec![(0, "warmup_active", V::F(0.0)), (0, "map_starttime", V::At(5.0))], Call::Args("weapon_score_hits", 4, &[[E4; 3], [E2; 3], [9.0; 3], [1.0; 3], [80.0; 3]])),
            ("weapon score, a shot before the match", vec![], Call::Args("weapon_score_fires", 4, &[[E4; 3], [9.0; 3], [1.0; 3]])),
            ("weapon score, no best weapon score", vec![(0, "map_starttime", V::F(0.0)), (0, "g_score_bestweapon", V::F(0.0))], Call::Args("weapon_score_hits", 4, &[[E4; 3], [E2; 3], [9.0; 3], [1.0; 3], [80.0; 3]])),
            ("weapon score, no best weapon score, a shot", vec![], Call::Args("weapon_score_fires", 4, &[[E4; 3], [9.0; 3], [1.0; 3]])),
            ("weapon score, best weapon score back", vec![(0, "g_score_bestweapon", V::F(1.0))], Call::Args("weapon_score_fires", 4, &[[E4; 3], [9.0; 3], [1.0; 3]])),
            // Each weapon's think (`weapon_laser` ... `weapon_rocketlauncher`,
            // request 2), by player 4 with every weapon.
            ("weapon think, player 4 back", vec![(0, "map_starttime", V::F(0.0)), (4, "ammo_cells", V::F(100.0)), (4, "ammo_rockets", V::F(100.0)), (4, "ammo_shells", V::F(100.0)), (4, "ammo_nails", V::F(100.0)), (4, "items", V::F(0.0))], Call::OnSelf("PutClientInServer", 4)),
            ("weapon think, player 4 armed, at once", vec![(4, "ammo_cells", V::F(100.0)), (4, "ammo_rockets", V::F(100.0)), (4, "ammo_shells", V::F(100.0)), (4, "ammo_nails", V::F(100.0)), (4, "items", V::F(0.0))], Call::OnSelf("weapon_ready", 4)),
            ("weapon think, laser, at once", vec![(4, "weapon", V::F(1.0)), (4, "switchweapon", V::F(1.0)), (4, "button0", V::F(1.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_laser", 4, &[[2.0; 3]])),
            ("weapon think, laser, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_laser", 4, &[[2.0; 3]])),
            ("weapon think, laser, secondary, at once", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(1.0)), (0, "g_balance_laser_secondary", V::F(1.0)), (0, "g_balance_laser_secondary_speed", V::F(5000.0)), (0, "g_balance_laser_secondary_shotangle", V::F(10.0))], Call::Args("weapon_laser", 4, &[[2.0; 3]])),
            ("weapon think, laser, secondary, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_laser", 4, &[[2.0; 3]])),
            ("weapon think, laser, secondary off, at once", vec![(0, "g_balance_laser_secondary", V::F(0.0)), (4, "cnt", V::F(2.0)), (4, "button3", V::F(1.0)), (4, "button0", V::F(0.0))], Call::Args("weapon_laser", 4, &[[2.0; 3]])),
            ("weapon think, laser, secondary off, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_laser", 4, &[[2.0; 3]])),
            ("weapon think, another request, at once", vec![(4, "weapon", V::F(1.0)), (4, "switchweapon", V::F(1.0)), (4, "button0", V::F(0.0)), (4, "button3", V::F(0.0)), (0, "g_balance_laser_secondary", V::F(1.0))], Call::Args("weapon_laser", 4, &[[5.0; 3]])),
            ("weapon think, another request, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_laser", 4, &[[5.0; 3]])),
            ("weapon think, shotgun, at once", vec![(4, "weapon", V::F(2.0)), (4, "switchweapon", V::F(2.0)), (4, "button0", V::F(1.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_shotgun", 4, &[[2.0; 3]])),
            ("weapon think, shotgun, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_shotgun", 4, &[[2.0; 3]])),
            ("weapon think, shotgun, secondary, at once", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(1.0))], Call::Args("weapon_shotgun", 4, &[[2.0; 3]])),
            ("weapon think, shotgun, secondary, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_shotgun", 4, &[[2.0; 3]])),
            ("weapon think, shotgun, a magazine, at once", vec![(4, "button0", V::F(1.0)), (4, "button3", V::F(0.0)), (0, "g_balance_shotgun_magazinecapacity", V::F(4.0)), (4, "sg_ammoclip", V::F(3.0))], Call::Args("weapon_shotgun", 4, &[[2.0; 3]])),
            ("weapon think, shotgun, a magazine, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_shotgun", 4, &[[2.0; 3]])),
            ("weapon think, shotgun, an empty magazine, at once", vec![(4, "sg_ammoclip", V::F(0.0)), (4, "button0", V::F(1.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_shotgun", 4, &[[2.0; 3]])),
            ("weapon think, shotgun, an empty magazine, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_shotgun", 4, &[[2.0; 3]])),
            ("weapon think, shotgun, a magazine to reload, at once", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0)), (4, "sg_ammoclip", V::F(-1.0))], Call::Args("weapon_shotgun", 4, &[[2.0; 3]])),
            ("weapon think, shotgun, a magazine to reload, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_shotgun", 4, &[[2.0; 3]])),
            ("weapon think, shotgun, an empty magazine, no button, at once", vec![(4, "sg_ammoclip", V::F(0.0)), (4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_shotgun", 4, &[[2.0; 3]])),
            ("weapon think, shotgun, an empty magazine, no button, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_shotgun", 4, &[[2.0; 3]])),
            ("weapon think, shotgun, buttons swapped, at once", vec![(0, "g_balance_shotgun_magazinecapacity", V::F(0.0)), (4, "button0", V::F(0.0)), (4, "button3", V::F(1.0)), (0, "sg_buttonatck1", V::Field("button3")), (0, "sg_buttonatck2", V::Field("button0"))], Call::Args("weapon_shotgun", 4, &[[2.0; 3]])),
            ("weapon think, shotgun, buttons swapped, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_shotgun", 4, &[[2.0; 3]])),
            ("weapon think, uzi, at once", vec![(4, "bulletcounter", V::F(5.0)), (4, "ammo_nails", V::F(100.0)), (0, "uzi_buttonatck1", V::Field("button0")), (0, "uzi_buttonatck2", V::Field("button3")), (0, "sg_buttonatck1", V::Field("button0")), (0, "sg_buttonatck2", V::Field("button3")), (4, "weapon", V::F(3.0)), (4, "switchweapon", V::F(3.0)), (4, "button0", V::F(1.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_uzi", 4, &[[2.0; 3]])),
            ("weapon think, uzi, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_uzi", 4, &[[2.0; 3]])),
            ("weapon think, uzi, first shots, at once", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(1.0))], Call::Args("weapon_uzi", 4, &[[2.0; 3]])),
            ("weapon think, uzi, first shots, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_uzi", 4, &[[2.0; 3]])),
            ("weapon think, uzi, a magazine, at once", vec![(4, "button0", V::F(1.0)), (4, "button3", V::F(0.0)), (0, "g_balance_uzi_magazinecapacity", V::F(30.0)), (4, "uzi_ammoclip", V::F(0.0))], Call::Args("weapon_uzi", 4, &[[2.0; 3]])),
            ("weapon think, uzi, a magazine, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_uzi", 4, &[[2.0; 3]])),
            ("weapon think, uzi, a magazine, rounds left, at once", vec![(4, "uzi_ammoclip", V::F(10.0)), (4, "button0", V::F(1.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_uzi", 4, &[[2.0; 3]])),
            ("weapon think, uzi, a magazine, rounds left, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_uzi", 4, &[[2.0; 3]])),
            ("weapon think, grenade launcher, at once", vec![(0, "g_balance_uzi_magazinecapacity", V::F(0.0)), (4, "weapon", V::F(4.0)), (4, "switchweapon", V::F(4.0)), (4, "button0", V::F(1.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_grenadelauncher", 4, &[[2.0; 3]])),
            ("weapon think, grenade launcher, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_grenadelauncher", 4, &[[2.0; 3]])),
            ("weapon think, grenade launcher, secondary, at once", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(1.0))], Call::Args("weapon_grenadelauncher", 4, &[[2.0; 3]])),
            ("weapon think, grenade launcher, secondary, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_grenadelauncher", 4, &[[2.0; 3]])),
            ("weapon think, grenade launcher, a magazine, at once", vec![(0, "g_balance_grenadelauncher_magazinecapacity", V::F(4.0)), (4, "gl_ammoclip", V::F(-1.0)), (4, "button0", V::F(0.0)), (4, "button3", V::F(1.0))], Call::Args("weapon_grenadelauncher", 4, &[[2.0; 3]])),
            ("weapon think, grenade launcher, a magazine, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_grenadelauncher", 4, &[[2.0; 3]])),
            ("weapon think, electro, at once", vec![(0, "g_balance_grenadelauncher_magazinecapacity", V::F(0.0)), (4, "weapon", V::F(5.0)), (4, "switchweapon", V::F(5.0)), (4, "button0", V::F(1.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_electro", 4, &[[2.0; 3]])),
            ("weapon think, electro, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_electro", 4, &[[2.0; 3]])),
            ("weapon think, electro, balls, at once", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(1.0))], Call::Args("weapon_electro", 4, &[[2.0; 3]])),
            ("weapon think, electro, balls, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_electro", 4, &[[2.0; 3]])),
            ("weapon think, electro, balls too soon, at once", vec![(4, "electro_secondarytime", V::At(5.0)), (4, "button0", V::F(0.0)), (4, "button3", V::F(1.0))], Call::Args("weapon_electro", 4, &[[2.0; 3]])),
            ("weapon think, electro, balls too soon, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_electro", 4, &[[2.0; 3]])),
            ("weapon think, crylink, at once", vec![(4, "electro_secondarytime", V::F(0.0)), (4, "weapon", V::F(6.0)), (4, "switchweapon", V::F(6.0)), (4, "button0", V::F(1.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_crylink", 4, &[[2.0; 3]])),
            ("weapon think, crylink, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_crylink", 4, &[[2.0; 3]])),
            ("weapon think, crylink, secondary, at once", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(1.0))], Call::Args("weapon_crylink", 4, &[[2.0; 3]])),
            ("weapon think, crylink, secondary, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_crylink", 4, &[[2.0; 3]])),
            ("weapon think, nex, at once", vec![(4, "weapon", V::F(7.0)), (4, "switchweapon", V::F(7.0)), (4, "button0", V::F(1.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_nex", 4, &[[2.0; 3]])),
            ("weapon think, nex, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_nex", 4, &[[2.0; 3]])),
            ("weapon think, nex, a magazine, at once", vec![(0, "g_balance_nex_magazinecapacity", V::F(3.0)), (4, "nex_ammoclip", V::F(0.0)), (4, "button0", V::F(1.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_nex", 4, &[[2.0; 3]])),
            ("weapon think, nex, a magazine, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_nex", 4, &[[2.0; 3]])),
            ("weapon think, nex, a magazine, rounds left, at once", vec![(4, "nex_ammoclip", V::F(2.0)), (4, "button0", V::F(1.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_nex", 4, &[[2.0; 3]])),
            ("weapon think, nex, a magazine, rounds left, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_nex", 4, &[[2.0; 3]])),
            ("weapon think, hagar, at once", vec![(0, "g_balance_nex_magazinecapacity", V::F(0.0)), (4, "weapon", V::F(8.0)), (4, "switchweapon", V::F(8.0)), (4, "button0", V::F(1.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_hagar", 4, &[[2.0; 3]])),
            ("weapon think, hagar, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_hagar", 4, &[[2.0; 3]])),
            ("weapon think, hagar, secondary, at once", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(1.0))], Call::Args("weapon_hagar", 4, &[[2.0; 3]])),
            ("weapon think, hagar, secondary, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_hagar", 4, &[[2.0; 3]])),
            ("weapon think, hagar, a burst, at once", vec![(0, "g_balance_hagar_secondary_burst", V::F(3.0)), (4, "button0", V::F(0.0)), (4, "button3", V::F(1.0))], Call::Args("weapon_hagar", 4, &[[2.0; 3]])),
            ("weapon think, hagar, a burst, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_hagar", 4, &[[2.0; 3]])),
            ("weapon think, rocket launcher, at once", vec![(0, "rl_buttonatck1", V::Field("button0")), (0, "rl_buttonatck2", V::Field("button3")), (4, "ammo_rockets", V::F(100.0)), (4, "items", V::F(0.0)), (0, "g_balance_hagar_secondary_burst", V::F(0.0)), (4, "weapon", V::F(9.0)), (4, "switchweapon", V::F(9.0)), (4, "button0", V::F(1.0)), (4, "button3", V::F(0.0)), (4, "rl_release", V::F(1.0))], Call::Args("weapon_rocketlauncher", 4, &[[2.0; 3]])),
            ("weapon think, rocket launcher, held", vec![], Call::Args("weapon_rocketlauncher", 4, &[[2.0; 3]])),
            ("weapon think, rocket launcher, held, guide stop", vec![(0, "g_balance_rocketlauncher_guidestop", V::F(1.0))], Call::Args("weapon_rocketlauncher", 4, &[[2.0; 3]])),
            ("weapon think, rocket launcher, a fresh rocket, at once", vec![], Call::OnSelf("weapon_rocketlauncher_attack", 4)),
            ("weapon think, rocket launcher, player 2's rocket, at once", vec![(2, "ammo_rockets", V::F(100.0))], Call::OnSelf("weapon_rocketlauncher_attack", 2)),
            ("weapon think, rocket launcher, detonated, at once", vec![(0, "g_balance_rocketlauncher_guidestop", V::F(0.0)), (4, "button0", V::F(0.0)), (4, "button3", V::F(1.0))], Call::Args("weapon_rocketlauncher", 4, &[[2.0; 3]])),
            ("weapon think, rocket launcher, detonated again, at once", vec![], Call::Args("weapon_rocketlauncher", 4, &[[2.0; 3]])),
            ("weapon think, rocket launcher, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_rocketlauncher", 4, &[[2.0; 3]])),
            // The HLAC (`server/weapon/hlac.qc`): its burst, its volley,
            // its magazine.
            ("weapon think, hlac, at once", vec![(0, "hlac_buttonatck1", V::Field("button0")), (0, "hlac_buttonatck2", V::Field("button3")), (4, "weapon", V::F(13.0)), (4, "switchweapon", V::F(13.0)), (4, "weapons", V::F(8191.0)), (4, "ammo_cells", V::F(100.0)), (4, "bulletcounter", V::F(7.0)), (4, "button0", V::F(1.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_hlac", 4, &[[2.0; 3]])),
            ("weapon think, hlac, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_hlac", 4, &[[2.0; 3]])),
            ("weapon think, hlac, volley, at once", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(1.0))], Call::Args("weapon_hlac", 4, &[[2.0; 3]])),
            ("weapon think, hlac, volley, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_hlac", 4, &[[2.0; 3]])),
            ("weapon think, hlac, no volley, at once", vec![(0, "g_balance_hlac_secondary", V::F(0.0)), (4, "button0", V::F(0.0)), (4, "button3", V::F(1.0))], Call::Args("weapon_hlac", 4, &[[2.0; 3]])),
            ("weapon think, hlac, no volley, let go", vec![(0, "g_balance_hlac_secondary", V::F(1.0)), (4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_hlac", 4, &[[2.0; 3]])),
            ("weapon think, hlac, a magazine to reload, at once", vec![(0, "g_balance_hlac_magazinecapacity", V::F(10.0)), (4, "hlac_ammoclip", V::F(-1.0)), (4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_hlac", 4, &[[2.0; 3]])),
            ("weapon think, hlac, a magazine to reload, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_hlac", 4, &[[2.0; 3]])),
            ("weapon think, hlac, a short volley, at once", vec![(0, "g_balance_hlac_secondary_shots", V::F(5.0)), (4, "hlac_ammoclip", V::F(3.0)), (4, "button0", V::F(0.0)), (4, "button3", V::F(1.0))], Call::Args("weapon_hlac", 4, &[[2.0; 3]])),
            ("weapon think, hlac, a short volley, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_hlac", 4, &[[2.0; 3]])),
            ("weapon think, hlac, a burst from the magazine, at once", vec![(4, "hlac_ammoclip", V::F(4.0)), (4, "button0", V::F(1.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_hlac", 4, &[[2.0; 3]])),
            ("weapon think, hlac, a burst from the magazine, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_hlac", 4, &[[2.0; 3]])),
            // Player 4 back: it died in an earlier case, and the cases
            // that only set its `deadflag` back leave it a corpse.
            ("hlac burst, player 4 back, at once", vec![(4, "classname", V::Str("player"))], Call::OnSelf("PutClientInServer", 4)),
            ("hlac burst, held", vec![(0, "hlac_buttonatck1", V::Field("button0")), (0, "hlac_buttonatck2", V::Field("button3")), (0, "g_balance_hlac_magazinecapacity", V::F(0.0)), (2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapon", V::F(13.0)), (2, "switchweapon", V::F(13.0)), (2, "button0", V::F(1.0)), (2, "ammo_cells", V::F(50.0)), (2, "items", V::F(0.0)), (2, "bulletcounter", V::F(2.0))], Call::OnSelf("weapon_hlack_fire1_02", 2)),
            ("hlac burst, wide", vec![(2, "bulletcounter", V::F(40.0))], Call::OnSelf("weapon_hlack_fire1_02", 2)),
            ("hlac burst, crouched", vec![(2, "crouch", V::F(1.0)), (2, "flags", V::F(512.0 + 8.0)), (0, "g_balance_hlac_primary_premove", V::F(0.0))], Call::OnSelf("weapon_hlack_fire1_02", 2)),
            ("hlac burst, crouched in the air", vec![(2, "flags", V::F(8.0)), (0, "g_balance_hlac_primary_premove", V::F(0.05))], Call::OnSelf("weapon_hlack_fire1_02", 2)),
            ("hlac burst, released", vec![(2, "crouch", V::F(0.0)), (2, "button0", V::F(0.0))], Call::OnSelf("weapon_hlack_fire1_02", 2)),
            ("hlac burst, out of cells", vec![(2, "button0", V::F(1.0)), (2, "ammo_cells", V::F(0.5))], Call::OnSelf("weapon_hlack_fire1_02", 2)),
            ("hlac burst, unlimited", vec![(2, "weapon", V::F(13.0)), (2, "switchweapon", V::F(13.0)), (2, "items", V::F(1.0))], Call::OnSelf("weapon_hlack_fire1_02", 2)),
            ("hlac burst, a magazine", vec![(0, "g_balance_hlac_magazinecapacity", V::F(10.0)), (2, "hlac_ammoclip", V::F(2.0))], Call::OnSelf("weapon_hlack_fire1_02", 2)),
            ("hlac burst, an empty magazine", vec![(2, "hlac_ammoclip", V::F(0.0))], Call::OnSelf("weapon_hlack_fire1_02", 2)),
            ("hlac burst, switching", vec![(0, "g_balance_hlac_magazinecapacity", V::F(0.0)), (2, "switchweapon", V::F(2.0)), (2, "items", V::F(0.0))], Call::OnSelf("weapon_hlack_fire1_02", 2)),
            ("hlac volley, unlimited", vec![(2, "switchweapon", V::F(13.0)), (2, "items", V::F(1.0)), (0, "g_balance_hlac_secondary_shots", V::F(3.0))], Call::OnSelf("weapon_hlac_attack2", 2)),
            ("hlac volley, a magazine", vec![(2, "items", V::F(0.0)), (0, "g_balance_hlac_magazinecapacity", V::F(10.0)), (2, "hlac_ammoclip", V::F(2.0))], Call::OnSelf("weapon_hlac_attack2", 2)),
            ("hlac volley, crouched", vec![(0, "g_balance_hlac_magazinecapacity", V::F(0.0)), (2, "crouch", V::F(1.0)), (2, "flags", V::F(512.0 + 8.0))], Call::OnSelf("weapon_hlac_attack2", 2)),
            ("hlac volley, none", vec![(2, "crouch", V::F(0.0)), (0, "g_balance_hlac_secondary_shots", V::F(0.0))], Call::OnSelf("weapon_hlac_attack2", 2)),
            // The camping rifle (`server/weapon/campingrifle.qc`): its
            // magazine, its burst allowance, its two shots, zoomed in.
            ("weapon think, camping rifle, at once", vec![(0, "cr_buttonatck1", V::Field("button0")), (0, "cr_buttonatck2", V::Field("button3")), (0, "g_balance_hlac_magazinecapacity", V::F(0.0)), (0, "g_balance_campingrifle_magazinecapacity", V::F(8.0)), (4, "weapon", V::F(15.0)), (4, "switchweapon", V::F(15.0)), (4, "ammo_nails", V::F(100.0)), (4, "campingrifle_ammoclip", V::F(8.0)), (4, "campingrifle_accumulator", V::F(0.0)), (4, "button0", V::F(1.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_campingrifle", 4, &[[2.0; 3]])),
            ("weapon think, camping rifle, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_campingrifle", 4, &[[2.0; 3]])),
            ("weapon think, camping rifle, automatic, at once", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(1.0))], Call::Args("weapon_campingrifle", 4, &[[2.0; 3]])),
            ("weapon think, camping rifle, automatic, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_campingrifle", 4, &[[2.0; 3]])),
            ("weapon think, camping rifle, both, burst spent, at once", vec![(4, "campingrifle_accumulator", V::At(5.0)), (4, "button0", V::F(1.0)), (4, "button3", V::F(1.0))], Call::Args("weapon_campingrifle", 4, &[[2.0; 3]])),
            ("weapon think, camping rifle, both, burst spent, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_campingrifle", 4, &[[2.0; 3]])),
            ("weapon think, camping rifle, both, at once", vec![(4, "campingrifle_accumulator", V::At(-30.0)), (0, "g_balance_campingrifle_primary_burstcost", V::F(0.1)), (0, "g_balance_campingrifle_secondary_burstcost", V::F(0.1)), (4, "button0", V::F(1.0)), (4, "button3", V::F(1.0))], Call::Args("weapon_campingrifle", 4, &[[2.0; 3]])),
            ("weapon think, camping rifle, both, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_campingrifle", 4, &[[2.0; 3]])),
            ("weapon think, camping rifle, empty, at once", vec![(4, "campingrifle_ammoclip", V::F(0.0)), (4, "button0", V::F(1.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_campingrifle", 4, &[[2.0; 3]])),
            ("weapon think, camping rifle, empty, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_campingrifle", 4, &[[2.0; 3]])),
            ("weapon think, camping rifle, interrupted, at once", vec![(4, "campingrifle_ammoclip", V::F(-1.0))], Call::Args("weapon_campingrifle", 4, &[[2.0; 3]])),
            ("weapon think, camping rifle, interrupted, let go", vec![], Call::Args("weapon_campingrifle", 4, &[[2.0; 3]])),
            ("weapon think, camping rifle, no magazine, at once", vec![(0, "g_balance_campingrifle_magazinecapacity", V::F(0.0)), (4, "campingrifle_ammoclip", V::F(3.0)), (4, "button0", V::F(1.0))], Call::Args("weapon_campingrifle", 4, &[[2.0; 3]])),
            ("weapon think, camping rifle, no magazine, let go", vec![(4, "button0", V::F(0.0))], Call::Args("weapon_campingrifle", 4, &[[2.0; 3]])),
            ("camping rifle, a shot", vec![(0, "g_balance_campingrifle_magazinecapacity", V::F(8.0)), (2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapon", V::F(15.0)), (2, "items", V::F(0.0)), (2, "ammo_nails", V::F(40.0)), (2, "campingrifle_ammoclip", V::F(5.0)), (2, "button4", V::F(0.0))], Call::OnSelf("weapon_campingrifle_attack", 2)),
            ("camping rifle, automatic", vec![], Call::OnSelf("weapon_campingrifle_attack2", 2)),
            ("camping rifle, zoomed", vec![(2, "button4", V::F(1.0)), (2, "view_ofs_z", V::F(35.0))], Call::OnSelf("weapon_campingrifle_attack", 2)),
            ("camping rifle, zoomed, automatic", vec![], Call::OnSelf("weapon_campingrifle_attack2", 2)),
            ("camping rifle, unlimited, last round", vec![(2, "button4", V::F(0.0)), (2, "items", V::F(1.0)), (2, "campingrifle_ammoclip", V::F(1.0))], Call::OnSelf("weapon_campingrifle_attack", 2)),
            ("camping rifle, no damage", vec![(2, "items", V::F(0.0)), (0, "g_balance_campingrifle_primary_damage", V::F(0.0))], Call::OnSelf("weapon_campingrifle_attack", 2)),
            ("camping rifle, a few nails", vec![(0, "g_balance_campingrifle_primary_damage", V::F(60.0)), (2, "ammo_nails", V::F(3.0)), (2, "campingrifle_ammoclip", V::F(5.0))], Call::OnSelf("weapon_campingrifle_attack", 2)),
            ("camping rifle, ready after a shot", vec![(2, "ammo_nails", V::F(40.0)), (2, "campingrifle_ammoclip", V::F(3.0))], Call::OnSelf("weapon_campingrifle_checkreloadandready", 2)),
            ("camping rifle, reloading after a shot", vec![(2, "campingrifle_ammoclip", V::F(0.0))], Call::OnSelf("weapon_campingrifle_checkreloadandready", 2)),
            // The fireball (`server/weapon/fireball.qc`): its mines from
            // four barrels, their lasers and touch; the fireball's charge,
            // lasers, blast, shot down.
            ("weapon think, fireball, at once", vec![(0, "fireball_buttonatck1", V::Field("button0")), (0, "fireball_buttonatck2", V::Field("button3")), (0, "g_balance_campingrifle_magazinecapacity", V::F(0.0)), (4, "weapon", V::F(16.0)), (4, "switchweapon", V::F(16.0)), (4, "ammo_rockets", V::F(100.0)), (4, "fireball_secondarytime", V::F(0.0)), (4, "button0", V::F(1.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_fireball", 4, &[[2.0; 3]])),
            ("weapon think, fireball, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_fireball", 4, &[[2.0; 3]])),
            ("weapon think, fireball, charged, at once", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(1.0))], Call::Args("weapon_fireball", 4, &[[2.0; 3]])),
            ("weapon think, fireball, charged, let go", vec![(4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_fireball", 4, &[[2.0; 3]])),
            ("weapon think, fireball, too soon, at once", vec![(4, "fireball_secondarytime", V::At(5.0)), (4, "button0", V::F(0.0)), (4, "button3", V::F(1.0))], Call::Args("weapon_fireball", 4, &[[2.0; 3]])),
            ("weapon think, fireball, too soon, let go", vec![(4, "fireball_secondarytime", V::F(0.0)), (4, "button0", V::F(0.0)), (4, "button3", V::F(0.0))], Call::Args("weapon_fireball", 4, &[[2.0; 3]])),
            ("fireball, player 4 back, at once", vec![(4, "classname", V::Str("player"))], Call::OnSelf("PutClientInServer", 4)),
            ("fireball barrels, 0", vec![(4, "health", V::F(150.0)), (4, "deadflag", V::F(0.0)), (4, "items", V::F(0.0)), (4, "ammo_rockets", V::F(50.0)), (4, "bulletcounter", V::F(0.0))], Call::OnSelf("weapon_fireball_attack1", 4)),
            ("fireball barrels, 1", vec![], Call::OnSelf("weapon_fireball_attack1", 4)),
            ("fireball barrels, 2", vec![], Call::OnSelf("weapon_fireball_attack1", 4)),
            ("fireball barrels, 3", vec![], Call::OnSelf("weapon_fireball_attack1", 4)),
            ("fireball barrels, 5, unlimited, at once", vec![(4, "bulletcounter", V::F(5.0)), (4, "items", V::F(1.0))], Call::OnSelf("weapon_fireball_attack1", 4)),
            ("fire mine, near its owner", vec![(4, "items", V::F(0.0)), (ROCKET | 4, "pushltime", V::At(5.0)), (ROCKET | 4, "cnt", V::F(2.0)), (0, "g_balance_fireball_primary_laserradius", V::F(2000.0))], Call::OnSelf("weapon_fireball_mine_think", ROCKET | 4)),
            ("fire mine, away from its owner, at once", vec![(ROCKET | 4, "cnt", V::F(1.0)), (0, "g_balance_fireball_primary_laserradius", V::F(0.5))], Call::OnSelf("weapon_fireball_mine_think", ROCKET | 4)),
            ("fire mine, away from its owner again, at once", vec![], Call::OnSelf("weapon_fireball_mine_think", ROCKET | 4)),
            ("fire mine, hot", vec![(0, "g_balance_fireball_primary_laserradius", V::F(3000.0)), (0, "g_balance_fireball_primary_laserdamage", V::F(20.0)), (0, "g_balance_fireball_primary_laseredgedamage", V::F(5.0)), (0, "g_balance_fireball_primary_laserburntime", V::F(2.0))], Call::OnSelf("weapon_fireball_mine_think", ROCKET | 4)),
            ("fire mine, bouncing", vec![], Call::TouchBy("weapon_fireball_mine_touch", ROCKET | 4, 0)),
            ("fire mine, on a player", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "event_damage", V::Fn("player_damage")), (4, "event_damage", V::Fn("player_damage"))], Call::TouchBy("weapon_fireball_mine_touch", ROCKET | 4, 2)),
            ("fire mine, in water, at once", vec![(ROCKET | 4, "pushltime", V::At(5.0)), (ROCKET | 4, "waterlevel", V::F(1.0))], Call::OnSelf("weapon_fireball_mine_think", ROCKET | 4)),
            ("fire mine, burnt out", vec![(ROCKET | 4, "pushltime", V::At(-1.0))], Call::OnSelf("weapon_fireball_mine_think", ROCKET | 4)),
            // A mine of its own (the one before burnt out).
            ("fire mine, player 4 back, at once", vec![(4, "classname", V::Str("player"))], Call::OnSelf("PutClientInServer", 4)),
            ("fire mine, for the lasers, at once", vec![(4, "health", V::F(150.0)), (4, "deadflag", V::F(0.0)), (4, "items", V::F(0.0)), (4, "ammo_rockets", V::F(50.0))], Call::OnSelf("weapon_fireball_attack1", 4)),
            ("fire mine, lasers", vec![], Call::Args("weapon_fireball_laser_play", ROCKET | 4, &[[0.1; 3], [4000.0; 3], [30.0; 3], [10.0; 3], [1.5; 3]])),
            ("fireball, its charge", vec![(4, "items", V::F(0.0)), (4, "ammo_rockets", V::F(50.0))], Call::OnSelf("weapon_fireball_attack2_frame0", 4)),
            ("fireball, its charge, 1", vec![], Call::OnSelf("weapon_fireball_attack2_frame1", 4)),
            ("fireball, its charge, 2", vec![], Call::OnSelf("weapon_fireball_attack2_frame2", 4)),
            ("fireball, its charge, 3", vec![], Call::OnSelf("weapon_fireball_attack2_frame3", 4)),
            ("fireball, its charge, unlimited", vec![(4, "items", V::F(1.0))], Call::OnSelf("weapon_fireball_attack2_frame0", 4)),
            ("fireball, shot, at once", vec![(4, "items", V::F(0.0))], Call::OnSelf("weapon_fireball_attack2_frame4", 4)),
            ("fireball, its lasers, at once", vec![(ROCKET | 4, "pushltime", V::At(5.0)), (0, "g_balance_fireball_secondary_laserradius", V::F(3000.0)), (0, "g_balance_fireball_secondary_laserdamage", V::F(20.0)), (0, "g_balance_fireball_secondary_laseredgedamage", V::F(5.0)), (0, "g_balance_fireball_secondary_laserburntime", V::F(2.0))], Call::OnSelf("weapon_fireball_think", ROCKET | 4)),
            ("fireball, hurt, at once", vec![(ROCKET | 4, "health", V::F(30.0))], Call::Args("weapon_fireball_damage", ROCKET | 4, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [10.0; 3], [3.0; 3], [0.0; 3], [0.0; 3]])),
            ("fireball, shot down, at once", vec![], Call::Args("weapon_fireball_damage", ROCKET | 4, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [25.0; 3], [3.0; 3], [0.0; 3], [0.0; 3]])),
            // A fireball already shot down (its health 0) takes no more.
            ("fireball, shot again, at once", vec![(4, "items", V::F(0.0))], Call::OnSelf("weapon_fireball_attack2_frame4", 4)),
            ("fireball, shot down again, at once", vec![(ROCKET | 4, "health", V::F(0.0))], Call::Args("weapon_fireball_damage", ROCKET | 4, &[[E2, 0.0, 0.0], [E2, 0.0, 0.0], [25.0; 3], [3.0; 3], [0.0; 3], [0.0; 3]])),
            ("fireball, the second one gone", vec![], Call::EntArgs("remove", ROCKET | 4, &[])),
            ("fireball, another, at once", vec![], Call::OnSelf("weapon_fireball_attack2", 4)),
            ("fireball, its blast", vec![(ROCKET | 4, "cnt", V::F(0.0)), (0, "g_balance_fireball_secondary_bfgradius", V::F(5000.0)), (0, "g_balance_fireball_secondary_bfgdamage", V::F(50.0)), (0, "g_balance_fireball_secondary_bfgforce", V::F(300.0))], Call::OnSelf("weapon_fireball_explode", ROCKET | 4)),
            ("fireball, a third, at once", vec![], Call::OnSelf("weapon_fireball_attack2", 4)),
            ("fireball, burnt out", vec![(ROCKET | 4, "pushltime", V::At(-1.0))], Call::OnSelf("weapon_fireball_think", ROCKET | 4)),
            ("fireball, a fourth, at once", vec![], Call::OnSelf("weapon_fireball_attack2", 4)),
            ("fireball, touching", vec![], Call::TouchBy("weapon_fireball_touchexplode", ROCKET | 4, 2)),
            // The magazines reloaded (`weapon_X_reload`) and full again
            // (`weapon_X_reloadandready`).
            ("reload, uzi", vec![(0, "g_balance_hlac_secondary_shots", V::F(5.0)), (0, "g_balance_uzi_magazinecapacity", V::F(30.0)), (2, "weapon", V::F(3.0)), (2, "switchweapon", V::F(3.0)), (2, "uzi_ammoclip", V::F(4.0)), (2, "ammo_nails", V::F(100.0))], Call::OnSelf("weapon_uzi_reload", 2)),
            ("reload, uzi, ready", vec![], Call::OnSelf("weapon_uzi_reloadandready", 2)),
            ("reload, nex", vec![(0, "g_balance_uzi_magazinecapacity", V::F(0.0)), (0, "g_balance_nex_magazinecapacity", V::F(5.0)), (2, "weapon", V::F(7.0)), (2, "switchweapon", V::F(7.0)), (2, "nex_ammoclip", V::F(1.0)), (2, "ammo_cells", V::F(12.0))], Call::OnSelf("weapon_nex_reload", 2)),
            ("reload, nex, ready", vec![], Call::OnSelf("weapon_nex_reloadandready", 2)),
            ("reload, grenade launcher", vec![(0, "g_balance_nex_magazinecapacity", V::F(0.0)), (0, "g_balance_grenadelauncher_magazinecapacity", V::F(6.0)), (2, "weapon", V::F(4.0)), (2, "switchweapon", V::F(4.0)), (2, "gl_ammoclip", V::F(0.0)), (2, "ammo_rockets", V::F(3.0))], Call::OnSelf("weapon_grenadelauncher_reload", 2)),
            ("reload, grenade launcher, ready", vec![], Call::OnSelf("weapon_grenadelauncher_reloadandready", 2)),
            ("reload, hlac", vec![(0, "g_balance_grenadelauncher_magazinecapacity", V::F(0.0)), (0, "g_balance_hlac_magazinecapacity", V::F(20.0)), (2, "weapon", V::F(13.0)), (2, "switchweapon", V::F(13.0)), (2, "hlac_ammoclip", V::F(5.0)), (2, "ammo_cells", V::F(40.0))], Call::OnSelf("weapon_hlac_reload", 2)),
            ("reload, hlac, ready", vec![], Call::OnSelf("weapon_hlac_reloadandready", 2)),
            ("reload, camping rifle", vec![(0, "g_balance_hlac_magazinecapacity", V::F(0.0)), (0, "g_balance_campingrifle_magazinecapacity", V::F(8.0)), (2, "weapon", V::F(15.0)), (2, "switchweapon", V::F(15.0)), (2, "campingrifle_ammoclip", V::F(2.0)), (2, "ammo_nails", V::F(50.0))], Call::OnSelf("weapon_campingrifle_reload", 2)),
            ("reload, camping rifle, ready", vec![], Call::OnSelf("weapon_campingrifle_reloadandready", 2)),
            ("reload, shotgun", vec![(0, "g_balance_campingrifle_magazinecapacity", V::F(0.0)), (0, "g_balance_shotgun_magazinecapacity", V::F(4.0)), (0, "g_balance_shotgun_reloadtime_shell", V::F(0.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (2, "sg_ammoclip", V::F(1.0)), (2, "ammo_shells", V::F(30.0))], Call::OnSelf("weapon_shotgun_reload", 2)),
            ("reload, shotgun, a shell at a time", vec![(0, "g_balance_shotgun_reloadtime_shell", V::F(0.25)), (2, "sg_ammoclip", V::F(1.0))], Call::OnSelf("weapon_shotgun_reload", 2)),
            ("reload, back", vec![(0, "g_balance_shotgun_magazinecapacity", V::F(0.0)), (0, "g_balance_shotgun_reloadtime_shell", V::F(0.0))], Call::OnSelf("weapon_shotgun_reload", 2)),
            // The crylink (`weapon_crylink_*`).
            ("crylink, player 4 back, at once", vec![], Call::OnSelf("PutClientInServer", 4)),
            ("crylink, a star, at once", vec![(WEAPON | 4, "movedir_x", V::F(10.0)), (WEAPON | 4, "movedir_y", V::F(5.0)), (WEAPON | 4, "movedir_z", V::F(-3.0)), (4, "ammo_cells", V::F(50.0)), (4, "items", V::F(0.0))], Call::OnSelf("weapon_crylink_attack", 4)),
            ("crylink, a bolt bouncing on the world, at once", vec![], Call::TouchBy("weapon_crylink_touch", ROCKET | 4, 0)),
            ("crylink, the bounced bolt on the world, at once", vec![], Call::TouchBy("weapon_crylink_touch", ROCKET | 4, 0)),
            ("crylink, a bolt with no bounce left, at once", vec![(ROCKET | 4, "cnt", V::F(0.0))], Call::TouchBy("weapon_crylink_touch", ROCKET | 4, 0)),
            ("crylink, a line, at once", vec![], Call::OnSelf("weapon_crylink_attack2", 4)),
            ("crylink, a line's bolt turned, at once", vec![(ROCKET | 4, "velocity_x", V::F(17.0)), (ROCKET | 4, "SendFlags", V::F(0.0))], Call::OnSelf("weapon_crylink_velocity_change", ROCKET | 4)),
            ("crylink, a line's bolt on player 2, at once", vec![(2, "flags", V::F(8.0)), (2, "waterlevel", V::F(0.0)), (2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0))], Call::TouchBy("weapon_crylink_touch", ROCKET | 4, 2)),
            ("crylink, a linked line, at once", vec![(2, "flags", V::Copy(1)), (0, "g_balance_crylink_secondary_link_explode", V::F(1.0))], Call::OnSelf("weapon_crylink_attack2", 4)),
            ("crylink, a linked line's bolt on player 2, at once", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0))], Call::TouchBy("weapon_crylink_touch", ROCKET | 4, 2)),
            ("crylink, a linked star, slow, at once", vec![(0, "g_balance_crylink_primary_link_explode", V::F(1.0)), (0, "g_balance_crylink_primary_speed", V::F(20.0)), (0, "g_balance_crylink_primary_spread_time", V::F(0.2))], Call::OnSelf("weapon_crylink_attack", 4)),
            ("crylink, a linked star's bolt on player 3, at once", vec![(3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (0, "trace_fraction", V::F(0.5))], Call::TouchBy("weapon_crylink_touch", ROCKET | 4, 3)),
            ("crylink, a star bouncing on player 1, at once", vec![(0, "g_balance_crylink_primary_link_explode", V::F(0.0)), (1, "takedamage", V::F(0.0))], Call::OnSelf("weapon_crylink_attack", 4)),
            ("crylink, its bolt on player 1, at once", vec![], Call::TouchBy("weapon_crylink_touch", ROCKET | 4, 1)),
            ("crylink, a bounced bolt not turned, at once", vec![(1, "takedamage", V::F(2.0)), (ROCKET | 4, "velocity_x", V::F(17.0)), (ROCKET | 4, "SendFlags", V::F(0.0)), (ROCKET | 4, "projectiledeathtype", V::F(1030.0))], Call::OnSelf("weapon_crylink_velocity_change", ROCKET | 4)),
            ("crylink, unlimited, flying, sideways, at once", vec![(4, "items", V::F(1.0)), (0, "g_balance_crylink_secondary_bouncedamagefactor", V::F(0.0)), (0, "g_sideview", V::F(1.0)), (0, "g_balance_crylink_secondary_spread_time", V::F(0.0))], Call::OnSelf("weapon_crylink_attack2", 4)),
            ("crylink, a star of 1, flying", vec![(4, "items", V::F(0.0)), (0, "g_balance_crylink_secondary_bouncedamagefactor", V::F(0.5)), (0, "g_sideview", V::F(0.0)), (0, "g_balance_crylink_secondary_spread_time", V::F(0.3)), (0, "g_balance_crylink_primary_shots", V::F(1.0)), (0, "g_balance_crylink_primary_bouncedamagefactor", V::F(0.0))], Call::OnSelf("weapon_crylink_attack", 4)),
            ("crylink, a star back", vec![(0, "g_balance_crylink_primary_shots", V::F(5.0)), (0, "g_balance_crylink_primary_bouncedamagefactor", V::F(0.5)), (0, "g_balance_crylink_primary_speed", V::F(7000.0)), (0, "g_balance_crylink_primary_spread_time", V::F(0.0)), (0, "g_balance_crylink_secondary_link_explode", V::F(0.0))], Call::OnSelf("weapon_crylink_attack", 4)),
            // The rail and the nex (`bullet_railgun`, `weapon_nex_attack`).
            ("the nex, player 4 back, at once", vec![(0, "map_starttime", V::F(0.0))], Call::OnSelf("PutClientInServer", 4)),
            // Players 1 and 3 back too, alive with their damage handler:
            // one the cases before killed, its fields alone set alive
            // again, would rot with none (`player_regen`). (Player 2
            // keeps its akimbo ghost for the cases below.)
            ("the nex, player 1 back, at once", vec![], Call::OnSelf("PutClientInServer", 1)),
            ("the nex, player 3 back, at once", vec![], Call::OnSelf("PutClientInServer", 3)),
            ("the nex, a shot, at once", vec![(WEAPON | 4, "movedir_x", V::F(10.0)), (WEAPON | 4, "movedir_y", V::F(5.0)), (WEAPON | 4, "movedir_z", V::F(-3.0)), (4, "ammo_cells", V::F(50.0)), (4, "items", V::F(0.0))], Call::OnSelf("weapon_nex_attack", 4)),
            ("the nex, unlimited, a magazine, at once", vec![(4, "items", V::F(1.0)), (0, "g_balance_nex_magazinecapacity", V::F(5.0)), (4, "nex_ammoclip", V::F(5.0))], Call::OnSelf("weapon_nex_attack", 4)),
            ("the nex, two hits in a row, at once", vec![(4, "items", V::F(0.0)), (0, "g_balance_nex_magazinecapacity", V::F(0.0)), (4, "nex_lasthit", V::F(1.0)), (0, "sv_announcer_extra_twohits", V::Str("announcer/male/impressive.wav"))], Call::OnSelf("weapon_nex_attack", 4)),
            ("the nex, a rail at player 2, at once", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0))], Call::RailAt(4, 2, &[[100.0; 3], [200.0; 3], [0.0; 3], [0.0; 3], [0.0; 3], [0.0; 3], [7.0; 3]])),
            ("the nex, a rail at player 1, falling off, at once", vec![(1, "health", V::F(150.0)), (1, "deadflag", V::F(0.0))], Call::RailAt(4, 1, &[[100.0; 3], [200.0; 3], [0.0; 3], [2000.0; 3], [500.0; 3], [-300.0; 3], [7.0; 3]])),
            ("the nex, a rail at player 3, falling off from the far end, at once", vec![(3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0))], Call::RailAt(4, 3, &[[100.0; 3], [200.0; 3], [100.0; 3], [800.0; 3], [-400.0; 3], [600.0; 3], [7.0; 3]])),
            ("the nex, player 2 moves ahead, at once", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0))], Call::MoveTo(2, 4, [150.0, 30.0, 0.0])),
            ("the nex, a rail at player 2 ahead, at once", vec![(0, "g_projectile_use_clipgroup", V::F(1.0)), (4, "clipgroup", V::F(3.0))], Call::RailAt(4, 2, &[[100.0; 3], [200.0; 3], [0.0; 3], [0.0; 3], [0.0; 3], [0.0; 3], [7.0; 3]])),
            ("the nex, a rail at player 2 ahead, falling off, at once", vec![(2, "health", V::F(150.0))], Call::RailAt(4, 2, &[[100.0; 3], [200.0; 3], [0.0; 3], [2000.0; 3], [500.0; 3], [-300.0; 3], [7.0; 3]])),
            ("the nex, a rail at player 2 ahead, falling off from the far end, at once", vec![(2, "health", V::F(150.0))], Call::RailAt(4, 2, &[[100.0; 3], [200.0; 3], [100.0; 3], [800.0; 3], [-400.0; 3], [600.0; 3], [7.0; 3]])),
            ("the nex, player 2 straight ahead, at once", vec![(4, "v_angle_x", V::F(0.0)), (4, "v_angle_y", V::F(0.0)), (4, "v_angle_z", V::F(0.0)), (4, "angles_y", V::F(0.0)), (2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0))], Call::MoveTo(2, 4, [150.0, 0.0, 0.0])),
            ("the nex, a shot at player 2, at once", vec![(2, "health", V::F(300.0)), (0, "g_balance_nex_damage_headshot", V::F(0.5)), (4, "flags", V::F(520.0)), (2, "flags", V::F(4616.0)), (0, "g_balance_nex_force", V::F(0.0)), (2, "spawnshieldtime", V::F(0.0)), (4, "ping", V::F(0.0)), (0, "v_forward_x", V::F(1.0)), (0, "v_forward_y", V::F(0.0)), (0, "v_forward_z", V::F(0.0)), (0, "v_right_x", V::F(0.0)), (0, "v_right_y", V::F(-1.0)), (0, "v_right_z", V::F(0.0)), (0, "v_up_x", V::F(0.0)), (0, "v_up_y", V::F(0.0)), (0, "v_up_z", V::F(1.0)), (4, "ammo_cells", V::F(50.0)), (4, "items", V::F(0.0)), (4, "nex_lasthit", V::F(0.0))], Call::OnSelf("weapon_nex_attack", 4)),
            ("the nex, player 2 hurt after the headshot, at once", vec![(2, "health", V::F(150.0))], Call::Damage([2, 4, 4], 10.0, 3.0)),
            ("the nex, player 2 higher, at once", vec![(2, "health", V::F(150.0))], Call::MoveTo(2, 4, [150.0, 0.0, 25.0])),
            ("the nex, a shot at player 2 again, at once", vec![(4, "flags", V::F(520.0)), (2, "flags", V::F(4616.0)), (0, "v_forward_x", V::F(1.0)), (0, "v_forward_y", V::F(0.0)), (0, "v_forward_z", V::F(0.0)), (0, "v_right_x", V::F(0.0)), (0, "v_right_y", V::F(-1.0)), (0, "v_right_z", V::F(0.0)), (0, "v_up_x", V::F(0.0)), (0, "v_up_y", V::F(0.0)), (0, "v_up_z", V::F(1.0)), (2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (0, "sv_announcer_extra_twohits", V::Str("announcer/male/impressive.wav"))], Call::OnSelf("weapon_nex_attack", 4)),
            ("the nex, a shot at player 2, no announcer, at once", vec![(4, "flags", V::F(520.0)), (2, "flags", V::F(4616.0)), (0, "v_forward_x", V::F(1.0)), (0, "v_forward_y", V::F(0.0)), (0, "v_forward_z", V::F(0.0)), (0, "v_right_x", V::F(0.0)), (0, "v_right_y", V::F(-1.0)), (0, "v_right_z", V::F(0.0)), (0, "v_up_x", V::F(0.0)), (0, "v_up_y", V::F(0.0)), (0, "v_up_z", V::F(1.0)), (2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (4, "nex_lasthit", V::F(1.0)), (0, "sv_announcer_extra_twohits", V::Str(""))], Call::OnSelf("weapon_nex_attack", 4)),
            ("the nex, a shot at player 2, flying, at once", vec![(2, "flags", V::F(4104.0)), (4, "nex_lasthit", V::F(1.0)), (0, "sv_announcer_extra_twohits", V::Str("announcer/male/impressive.wav")), (0, "v_forward_x", V::F(1.0)), (0, "v_forward_y", V::F(0.0)), (0, "v_forward_z", V::F(0.0)), (0, "v_right_x", V::F(0.0)), (0, "v_right_y", V::F(-1.0)), (0, "v_right_z", V::F(0.0)), (0, "v_up_x", V::F(0.0)), (0, "v_up_y", V::F(0.0)), (0, "v_up_z", V::F(1.0)), (2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (4, "flags", V::F(8.0)), (4, "waterlevel", V::F(0.0))], Call::OnSelf("weapon_nex_attack", 4)),
            ("the nex, player 2 lower, at once", vec![(4, "flags", V::Copy(1)), (2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0))], Call::MoveTo(2, 4, [150.0, 0.0, 8.0])),
            ("the nex, a shot at player 2, lower, at once", vec![(0, "v_forward_x", V::F(1.0)), (0, "v_forward_y", V::F(0.0)), (0, "v_forward_z", V::F(0.0)), (0, "v_right_x", V::F(0.0)), (0, "v_right_y", V::F(-1.0)), (0, "v_right_z", V::F(0.0)), (0, "v_up_x", V::F(0.0)), (0, "v_up_y", V::F(0.0)), (0, "v_up_z", V::F(1.0)), ], Call::OnSelf("weapon_nex_attack", 4)),
            ("the nex, a shot into the wall, at once", vec![(0, "g_balance_nex_force", V::F(600.0)), (0, "v_forward_x", V::F(-1.0)), (0, "v_forward_y", V::F(0.0)), (0, "v_forward_z", V::F(0.0)), (0, "v_right_x", V::F(0.0)), (0, "v_right_y", V::F(1.0)), (0, "v_right_z", V::F(0.0)), (0, "v_up_x", V::F(0.0)), (0, "v_up_y", V::F(0.0)), (0, "v_up_z", V::F(1.0)), (4, "v_angle_y", V::F(180.0))], Call::OnSelf("weapon_nex_attack", 4)),
            ("the nex, a rocket to shoot at, at once", vec![(4, "ammo_rockets", V::F(50.0))], Call::OnSelf("weapon_rocketlauncher_attack", 4)),
            ("the nex, it moves ahead, at once", vec![], Call::MoveTo(ROCKET | 4, 4, [100.0, -40.0, 0.0])),
            ("the nex, a rail at a rocket not hurt, at once", vec![(ROCKET | 4, "takedamage", V::F(0.0))], Call::RailAt(4, ROCKET | 4, &[[100.0; 3], [200.0; 3], [0.0; 3], [0.0; 3], [0.0; 3], [0.0; 3], [7.0; 3]])),
            ("the nex, a rail at a rocket, at once", vec![(ROCKET | 4, "takedamage", V::F(1.0)), (ROCKET | 4, "health", V::F(1000000.0))], Call::RailAt(4, ROCKET | 4, &[[100.0; 3], [200.0; 3], [0.0; 3], [0.0; 3], [0.0; 3], [0.0; 3], [7.0; 3]])),
            ("the nex, a rail that blows up a rocket, at once", vec![(ROCKET | 4, "health", V::F(1.0))], Call::RailAt(4, ROCKET | 4, &[[100.0; 3], [200.0; 3], [0.0; 3], [0.0; 3], [0.0; 3], [0.0; 3], [7.0; 3]])),
            ("the nex, a rail, no clip group, per player, at once", vec![(0, "g_projectile_use_clipgroup", V::F(0.0)), (0, "entity_per_player_entities", V::F(1.0)), (4, "clipgroup", V::F(2.0))], Call::RailAt(4, 2, &[[100.0; 3], [200.0; 3], [0.0; 3], [0.0; 3], [0.0; 3], [0.0; 3], [7.0; 3]])),
            ("the nex, a rail by a ghost, at once", vec![(0, "g_projectile_use_clipgroup", V::F(1.0)), (0, "entity_per_player_entities", V::F(0.0)), (4, "clipgroup", V::F(0.0)), (0, "akimbo_supported_weapons", V::F(8388607.0)), (2, "akimbo_finished", V::At(20.0))], Call::OnSelf("akimbo_weapon_frame", 2)),
            ("the nex, a ghost's rail", vec![(4, "health", V::F(150.0)), (2, "health", V::F(1000.0))], Call::RailAt(GHOST | 2, 4, &[[100.0; 3], [200.0; 3], [0.0; 3], [0.0; 3], [0.0; 3], [0.0; 3], [7.0; 3]])),
            ("the nex, a ghost's nex", vec![(0, "sv_announcer_extra_twohits", V::Str(""))], Call::OnSelf("weapon_nex_attack", GHOST | 2)),
            ("the nex, ghost over", vec![(2, "akimbo_finished", V::F(0.0))], Call::OnSelf("akimbo_weapon_frame", 2)),
            ("the nex, a rail that kills player 2, at once", vec![(2, "health", V::F(1.0)), (2, "armorvalue", V::F(0.0)), (2, "deadflag", V::F(0.0)), (2, "spawnshieldtime", V::F(0.0))], Call::RailAt(4, 2, &[[100.0; 3], [200.0; 3], [0.0; 3], [0.0; 3], [0.0; 3], [0.0; 3], [7.0; 3]])),
            ("the nex, player 2 back, at once", vec![], Call::OnSelf("PutClientInServer", 2)),
            // Every bullet (`bullet`).
            // Players 2 and 3 back: the cases before may leave them
            // gibbed, their deadflag alone cleared, with no damage
            // handler for their health's rot.
            ("bullet, player 2 back, at once", vec![(2, "classname", V::Str("player"))], Call::OnSelf("PutClientInServer", 2)),
            ("bullet, player 3 back, at once", vec![(3, "classname", V::Str("player"))], Call::OnSelf("PutClientInServer", 3)),
            ("bullet, a projectile", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "bullet_hit_scan", V::F(0.0)), (0, "g_antilag_bullets_time", V::F(0.0))], Call::Shoot("bullet", 2, 3, &[[0.02; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, a falling projectile", vec![], Call::Shoot("bullet", 2, 3, &[[0.02; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [1.0; 3], [110.0; 3]])),
            ("bullet, a projectile, antilag time", vec![(0, "g_antilag_bullets_time", V::F(0.05))], Call::Shoot("bullet", 2, 3, &[[0.02; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, hit scan", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "bullet_hit_scan", V::F(1.0)), (0, "g_antilag_bullets_time", V::F(0.0)), (0, "bullet_trace_callback_eff", V::F(-1.0))], Call::Shoot("bullet", 2, 3, &[[0.02; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, hit scan, no spread", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0))], Call::Shoot("bullet", 2, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, hit scan, at the shooter", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0))], Call::Shoot("bullet", 2, 2, &[[0.02; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, hit scan, falling", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0))], Call::Shoot("bullet", 2, 3, &[[0.02; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [1.0; 3], [110.0; 3]])),
            ("bullet, hit scan, falling with effects", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "bullet_trace_callback_eff", V::F(0.0))], Call::Shoot("bullet", 2, 3, &[[0.02; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.5; 3], [110.0; 3]])),
            ("bullet, hit scan, effects", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0))], Call::Shoot("bullet", 2, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, hit scan, armour", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (3, "armorvalue", V::F(50.0))], Call::Shoot("bullet", 2, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, hit scan, hard bullet", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0))], Call::Shoot("bullet", 2, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [40.0; 3], [2.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [1.0; 3]])),
            ("bullet, hit scan, soft bullet", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0))], Call::Shoot("bullet", 2, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [10000.0; 3]])),
            ("bullet, hit scan, short life", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0))], Call::Shoot("bullet", 2, 3, &[[0.0; 3], [18000.0; 3], [0.001; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, hit scan, clip group", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "g_projectile_use_clipgroup", V::F(1.0)), (2, "clipgroup", V::F(5.0)), (3, "clipgroup", V::F(5.0))], Call::Shoot("bullet", 2, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, hit scan, other clip group", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (3, "clipgroup", V::F(6.0))], Call::Shoot("bullet", 2, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, hit scan, per player entities", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "g_projectile_use_clipgroup", V::F(0.0)), (2, "clipgroup", V::F(0.0)), (3, "clipgroup", V::F(0.0)), (0, "entity_per_player_entities", V::F(1.0))], Call::Shoot("bullet", 2, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, hit scan, per player entities, a ghost", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "akimbo_supported_weapons", V::F(8388607.0)), (2, "akimbo_finished", V::At(20.0))], Call::OnSelf("akimbo_weapon_frame", 2)),
            ("bullet, hit scan, from a ghost", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0))], Call::Shoot("bullet", GHOST | 2, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, hit scan, falling from a ghost", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0))], Call::Shoot("bullet", GHOST | 2, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [1.0; 3], [110.0; 3]])),
            ("bullet, hit scan, ghost over", vec![(0, "entity_per_player_entities", V::F(0.0)), (2, "akimbo_finished", V::F(0.0))], Call::OnSelf("akimbo_weapon_frame", 2)),
            ("bullet, hit scan, antilag", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "g_antilag_bullets_time", V::F(0.05))], Call::Shoot("bullet", 2, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, hit scan, antilag, falling", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0))], Call::Shoot("bullet", 2, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [1.0; 3], [110.0; 3]])),
            ("bullet, hit scan, antilag, effects", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "bullet_trace_callback_eff", V::F(0.0))], Call::Shoot("bullet", 2, 3, &[[0.02; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, hit scan, through the floor", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "g_antilag_bullets_time", V::F(0.0)), (0, "g_ballistics_mindistance", V::F(2.0))], Call::Shoot("bullet", 2, 2, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [1000000.0; 3]])),
            ("bullet, hit scan, through the floor, slow", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0))], Call::Shoot("bullet", 2, 2, &[[0.0; 3], [3000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [1000000.0; 3]])),
            ("bullet, hit scan, into the floor", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0))], Call::Shoot("bullet", 2, 2, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [1000.0; 3]])),
            ("bullet, hit scan, through the floor, too short", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "g_ballistics_mindistance", V::F(1e9))], Call::Shoot("bullet", 2, 2, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [1000000.0; 3]])),
            ("bullet, hit scan, through a body", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "g_ballistics_mindistance", V::F(2.0))], Call::Shoot("bullet", 2, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [1000000.0; 3]])),
            ("bullet, hit scan, falling through the floor", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0))], Call::Shoot("bullet", 2, 2, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [1.0; 3], [1000000.0; 3]])),
            ("bullet, through the floor", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "bullet_hit_scan", V::F(0.0))], Call::Shoot("bullet", 2, 2, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [1000000.0; 3]])),
            ("bullet, through the floor, again", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0))], Call::Shoot("bullet", 2, 2, &[[0.0; 3], [6000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [1000000.0; 3]])),
            ("bullet, through a body", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0))], Call::Shoot("bullet", 2, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [1000000.0; 3]])),
            ("bullet, into the floor", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0))], Call::Shoot("bullet", 2, 2, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [1000.0; 3]])),
            ("bullet, hit scan, through every wall", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "bullet_hit_scan", V::F(1.0)), (0, "g_antilag_bullets_time", V::F(0.0))], Call::Shoot("bullet", 2, 3, &[[0.0; 3], [100000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [10000000.0; 3]])),
            ("bullet, hit scan, through every wall, sideways", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0))], Call::Shoot("bullet", 2, 3, &[[1.0; 3], [100000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [10000000.0; 3]])),
            ("bullet, hit scan, through every wall, 1", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0))], Call::Shoot("bullet", 2, 3, &[[0.5; 3], [100000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [10000000.0; 3]])),
            ("bullet, hit scan, through every wall, 2", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0))], Call::Shoot("bullet", 2, 3, &[[0.7; 3], [100000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [10000000.0; 3]])),
            ("bullet, hit scan, through the floor, antilag", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "g_antilag_bullets_time", V::F(0.05))], Call::Shoot("bullet", 2, 2, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [10000000.0; 3]])),
            ("bullet, hit scan, through every wall, antilag", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0))], Call::Shoot("bullet", 2, 3, &[[0.0; 3], [100000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [10000000.0; 3]])),
            ("bullet, hit scan, through every wall, antilag, 1", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0))], Call::Shoot("bullet", 2, 3, &[[0.5; 3], [100000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [10000000.0; 3]])),
            ("bullet, hit scan, a headshot", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "bullet_hit_scan", V::F(1.0)), (0, "g_antilag_bullets_time", V::F(0.0))], Call::ShootHead("bullet", 2, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [2.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, hit scan, a headshot, no bonus", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "bullet_hit_scan", V::F(1.0)), (0, "g_antilag_bullets_time", V::F(0.0))], Call::ShootHead("bullet", 2, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, hit scan, a headshot, through", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "bullet_hit_scan", V::F(1.0)), (0, "g_antilag_bullets_time", V::F(0.0))], Call::ShootHead("bullet", 2, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [1.5; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [1000000.0; 3]])),
            ("bullet, hit scan, a body taking no damage", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "bullet_hit_scan", V::F(1.0)), (0, "g_antilag_bullets_time", V::F(0.0)), (3, "takedamage", V::F(0.0))], Call::Shoot("bullet", 2, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, hit scan, a body taking no damage, through", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "bullet_hit_scan", V::F(1.0)), (0, "g_antilag_bullets_time", V::F(0.0))], Call::Shoot("bullet", 2, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [1000000.0; 3]])),
            ("bullet, hit scan, a body taking damage again", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "bullet_hit_scan", V::F(1.0)), (0, "g_antilag_bullets_time", V::F(0.0)), (3, "takedamage", V::F(2.0))], Call::Shoot("bullet", 2, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, a headshot", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "bullet_hit_scan", V::F(1.0)), (0, "g_antilag_bullets_time", V::F(0.0)), (0, "bullet_hit_scan", V::F(0.0))], Call::ShootHead("bullet", 2, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [2.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, hit scan, a person's headshot", vec![(4, "health", V::F(150.0)), (4, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (3, "takedamage", V::F(2.0)), (0, "bullet_hit_scan", V::F(1.0)), (0, "g_antilag_bullets_time", V::F(0.0))], Call::ShootHead("bullet", 4, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [2.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, hit scan, a person's headshot, a kill", vec![(4, "health", V::F(150.0)), (4, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (3, "takedamage", V::F(2.0)), (0, "bullet_hit_scan", V::F(1.0)), (0, "g_antilag_bullets_time", V::F(0.0)), (3, "health", V::F(5.0))], Call::ShootHead("bullet", 4, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [2.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, hit scan, a person's shot at a body taking no damage", vec![(4, "health", V::F(150.0)), (4, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (3, "takedamage", V::F(2.0)), (0, "bullet_hit_scan", V::F(1.0)), (0, "g_antilag_bullets_time", V::F(0.0)), (3, "takedamage", V::F(0.0))], Call::ShootHead("bullet", 4, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, hit scan, a person's shot at a body taking damage", vec![(4, "health", V::F(150.0)), (4, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (3, "takedamage", V::F(2.0)), (0, "bullet_hit_scan", V::F(1.0)), (0, "g_antilag_bullets_time", V::F(0.0))], Call::ShootHead("bullet", 4, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, hit scan again", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "bullet_hit_scan", V::F(1.0))], Call::Shoot("bullet", 2, 2, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [0.5; 3], [3.0; 3], [3.0; 3], [0.0; 3], [1000000.0; 3]])),
            ("bullet, hit scan, from a weapon entity, per player entities", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0)), (3, "armorvalue", V::F(0.0)), (0, "g_projectile_use_clipgroup", V::F(0.0)), (2, "clipgroup", V::F(0.0)), (3, "clipgroup", V::F(0.0)), (0, "entity_per_player_entities", V::F(1.0))], Call::Shoot("bullet", WEAPON | 2, 3, &[[0.0; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            ("bullet, back to projectiles", vec![(0, "bullet_hit_scan", V::F(0.0)), (0, "g_antilag_bullets_time", V::F(0.0)), (0, "bullet_trace_callback_eff", V::F(-1.0))], Call::Shoot("bullet", 2, 3, &[[0.02; 3], [18000.0; 3], [5.0; 3], [15.0; 3], [0.0; 3], [30.0; 3], [3.0; 3], [3.0; 3], [0.0; 3], [110.0; 3]])),
            // The gun as the others see it (`weapon_model_exterior_think`).
            ("weapon model exterior, a frame", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapon", V::F(2.0)), (WEAPON | 2, "wframe", V::F(0.0)), (WEAPON | 2, "frame", V::F(0.0)), (EXTERIOR | 2, "angles_y", V::F(33.0)), (EXTERIOR | 2, "oldorigin_x", V::F(-5.0))], Call::OnSelf("weapon_model_exterior_think", EXTERIOR | 2)),
            ("weapon model exterior, effects", vec![(2, "effects", V::F(4195296.0)), (BODY | 2, "effects", V::F(4195296.0)), (2, "colormap", V::F(1040.0))], Call::OnSelf("weapon_model_exterior_think", EXTERIOR | 2)),
            ("weapon model exterior, a new weapon", vec![(EXTERIOR | 2, "cnt", V::F(99.0)), (EXTERIOR | 2, "model", V::Str("x"))], Call::OnSelf("weapon_model_exterior_think", EXTERIOR | 2)),
            ("weapon model exterior, a new body model", vec![(EXTERIOR | 2, "dmg", V::F(-7.0))], Call::OnSelf("weapon_model_exterior_think", EXTERIOR | 2)),
            ("weapon model exterior, a new death state", vec![(EXTERIOR | 2, "deadflag", V::F(3.0))], Call::OnSelf("weapon_model_exterior_think", EXTERIOR | 2)),
            ("weapon model exterior, really dead", vec![(2, "deadflag", V::F(1.0))], Call::OnSelf("weapon_model_exterior_think", EXTERIOR | 2)),
            ("weapon model exterior, dead, respawning", vec![(2, "deadflag", V::F(4.0))], Call::OnSelf("weapon_model_exterior_think", EXTERIOR | 2)),
            ("weapon model exterior, dead, past respawning", vec![(2, "deadflag", V::F(5.0))], Call::OnSelf("weapon_model_exterior_think", EXTERIOR | 2)),
            ("weapon model exterior, melee frame, same anims", vec![(2, "deadflag", V::F(0.0)), (WEAPON | 2, "wframe", V::F(4.0)), (2, "anim_melee_x", V::F(3.0)), (2, "anim_shoot_x", V::F(3.0)), (2, "anim_melee_y", V::F(1.0)), (2, "anim_shoot_y", V::F(1.0)), (2, "anim_melee_z", V::F(2.0)), (2, "anim_shoot_z", V::F(2.0)), (0, "sv_qcanimation_melee_exterior_x", V::F(-30.0)), (0, "sv_qcanimation_melee_exterior_y", V::F(17.0)), (0, "sv_qcanimation_melee_exterior_z", V::F(9.0)), (2, "weapon_morph0time", V::At(-0.1)), (2, "weapon_morph1time", V::At(0.3)), (2, "weapon_morph2time", V::At(0.6))], Call::OnSelf("weapon_model_exterior_think", EXTERIOR | 2)),
            ("weapon model exterior, melee frame, back swing", vec![(2, "deadflag", V::F(0.0)), (2, "weapon", V::F(2.0)), (WEAPON | 2, "wframe", V::F(4.0)), (2, "weapon_morph0time", V::At(-0.5)), (2, "weapon_morph1time", V::At(-0.2)), (2, "weapon_morph2time", V::At(0.3))], Call::OnSelf("weapon_model_exterior_think", EXTERIOR | 2)),
            ("weapon model exterior, melee frame, past the end", vec![(2, "deadflag", V::F(0.0)), (2, "weapon", V::F(2.0)), (WEAPON | 2, "wframe", V::F(4.0)), (2, "weapon_morph1time", V::At(-0.4)), (2, "weapon_morph2time", V::At(-0.1))], Call::OnSelf("weapon_model_exterior_think", EXTERIOR | 2)),
            ("weapon model exterior, melee frame, before the start", vec![(2, "deadflag", V::F(0.0)), (2, "weapon", V::F(2.0)), (WEAPON | 2, "wframe", V::F(4.0)), (2, "weapon_morph0time", V::At(0.2)), (2, "weapon_morph1time", V::At(0.5))], Call::OnSelf("weapon_model_exterior_think", EXTERIOR | 2)),
            ("weapon model exterior, melee frame, other anims", vec![(2, "deadflag", V::F(0.0)), (2, "weapon", V::F(2.0)), (WEAPON | 2, "wframe", V::F(4.0)), (2, "anim_melee_z", V::F(5.0)), (EXTERIOR | 2, "angles_x", V::F(11.0))], Call::OnSelf("weapon_model_exterior_think", EXTERIOR | 2)),
            ("weapon model exterior, melee weapon, fire2", vec![(2, "anim_melee_z", V::F(2.0)), (WEAPON | 2, "wframe", V::F(0.0)), (2, "weapon", V::F(19.0)), (WEAPON | 2, "frame", V::F(1.0)), (2, "weapon_morph0time", V::At(-0.1)), (2, "weapon_morph1time", V::At(0.3))], Call::OnSelf("weapon_model_exterior_think", EXTERIOR | 2)),
            ("weapon model exterior, melee weapon, other frame", vec![(WEAPON | 2, "frame", V::F(2.0))], Call::OnSelf("weapon_model_exterior_think", EXTERIOR | 2)),
            ("weapon model exterior, fire2, other weapon", vec![(WEAPON | 2, "frame", V::F(1.0)), (2, "weapon", V::F(2.0))], Call::OnSelf("weapon_model_exterior_think", EXTERIOR | 2)),
            ("weapon model exterior, no longer its gun", vec![(EXTERIOR | 2, "owner", V::Ent(3))], Call::OnSelf("weapon_model_exterior_think", EXTERIOR | 2)),
            // The first-person gun (`weapon_model_think`).
            ("weapon model, a frame", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (WEAPON | 2, "deadflag", V::F(0.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, intermission", vec![(WEAPON | 2, "frame", V::F(7.0)), (0, "map_intermission_running", V::F(1.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, a new weapon", vec![(WEAPON | 2, "weapon_morph1time", V::F(5.0)), (0, "g_shootfromcenter", V::F(1.0)), (0, "map_intermission_running", V::F(0.0)), (WEAPON | 2, "cnt", V::F(99.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, a new weapon, debug tags", vec![(0, "g_shootfromcenter", V::F(0.0)), (0, "sv_debug_weapon_tags", V::F(1.0)), (WEAPON | 2, "cnt", V::F(99.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, owner died and back", vec![(0, "sv_debug_weapon_tags", V::F(0.0)), (WEAPON | 2, "deadflag", V::F(3.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, gun alpha", vec![(2, "cvar_cl_gunalpha", V::F(0.5))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, raised", vec![(0, "g_weaponratefactor", V::F(2.0)), (2, "cvar_cl_gunalpha", V::F(0.0)), (0, "g_balance_weaponswitchdelay", V::F(0.3)), (WEAPON | 2, "state", V::F(1.0)), (2, "weapon_nextthink", V::At(0.1))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, lowered", vec![(WEAPON | 2, "state", V::F(2.0)), (2, "weapon_nextthink", V::At(0.2))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, cleared", vec![(0, "g_weaponratefactor", V::F(1.0)), (WEAPON | 2, "state", V::F(0.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, raised, melee", vec![(WEAPON | 2, "state", V::F(1.0)), (WEAPON | 2, "wframe", V::F(4.0)), (2, "weapon_nextthink", V::At(0.1))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, morph 1", vec![(WEAPON | 2, "state", V::F(4.0)), (2, "weapon_morph0time", V::At(-0.2)), (2, "weapon_morph1time", V::At(0.3)), (2, "weapon_morph1angles_x", V::F(7.0)), (2, "weapon_morph1origin_y", V::F(-3.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, morph 2", vec![(2, "weapon_morph1time", V::At(-0.1)), (2, "weapon_morph2time", V::At(0.4)), (2, "weapon_morph2angles_y", V::F(9.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, morph 3", vec![(2, "weapon_morph2time", V::At(-0.1)), (2, "weapon_morph3time", V::At(0.4)), (2, "weapon_morph3origin_z", V::F(2.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, morph 4", vec![(2, "weapon_morph3time", V::At(-0.1)), (2, "weapon_morph4time", V::At(0.4)), (2, "weapon_morph4angles_z", V::F(-4.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, idle morphs", vec![(2, "weapon_morph0angles_x", V::F(3.0)), (2, "weapon_morph4time", V::At(-0.1))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, idle morphs again", vec![(2, "weapon_morph1time", V::At(-1.0)), (2, "weapon_morph2time", V::At(-1.0)), (2, "weapon_morph3time", V::At(-1.0)), (2, "weapon_morph4time", V::At(-1.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, idle morphs, once more", vec![(2, "weapon_morph1time", V::At(-1.0)), (2, "weapon_morph2time", V::At(-1.0)), (2, "weapon_morph3time", V::At(-1.0)), (2, "weapon_morph4time", V::At(-1.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, idle morphs, draw 2", vec![(2, "weapon_morph1time", V::At(-1.0)), (2, "weapon_morph2time", V::At(-1.0)), (2, "weapon_morph3time", V::At(-1.0)), (2, "weapon_morph4time", V::At(-1.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, idle morphs, draw 3", vec![(2, "weapon_morph1time", V::At(-1.0)), (2, "weapon_morph2time", V::At(-1.0)), (2, "weapon_morph3time", V::At(-1.0)), (2, "weapon_morph4time", V::At(-1.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, idle morphs, draw 4", vec![(2, "weapon_morph1time", V::At(-1.0)), (2, "weapon_morph2time", V::At(-1.0)), (2, "weapon_morph3time", V::At(-1.0)), (2, "weapon_morph4time", V::At(-1.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, idle morphs, draw 5", vec![(2, "weapon_morph1time", V::At(-1.0)), (2, "weapon_morph2time", V::At(-1.0)), (2, "weapon_morph3time", V::At(-1.0)), (2, "weapon_morph4time", V::At(-1.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, idle morphs, draw 6", vec![(2, "weapon_morph1time", V::At(-1.0)), (2, "weapon_morph2time", V::At(-1.0)), (2, "weapon_morph3time", V::At(-1.0)), (2, "weapon_morph4time", V::At(-1.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, idle morphs, draw 7", vec![(2, "weapon_morph1time", V::At(-1.0)), (2, "weapon_morph2time", V::At(-1.0)), (2, "weapon_morph3time", V::At(-1.0)), (2, "weapon_morph4time", V::At(-1.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, idle morphs, draw 8", vec![(2, "weapon_morph1time", V::At(-1.0)), (2, "weapon_morph2time", V::At(-1.0)), (2, "weapon_morph3time", V::At(-1.0)), (2, "weapon_morph4time", V::At(-1.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, idle morphs, draw 9", vec![(2, "weapon_morph1time", V::At(-1.0)), (2, "weapon_morph2time", V::At(-1.0)), (2, "weapon_morph3time", V::At(-1.0)), (2, "weapon_morph4time", V::At(-1.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, idle morphs, draw 10", vec![(2, "weapon_morph1time", V::At(-1.0)), (2, "weapon_morph2time", V::At(-1.0)), (2, "weapon_morph3time", V::At(-1.0)), (2, "weapon_morph4time", V::At(-1.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, idle morphs, draw 11", vec![(2, "weapon_morph1time", V::At(-1.0)), (2, "weapon_morph2time", V::At(-1.0)), (2, "weapon_morph3time", V::At(-1.0)), (2, "weapon_morph4time", V::At(-1.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, qc animation, a new weapon", vec![(WEAPON | 2, "state", V::F(4.0)), (WEAPON | 2, "wframe", V::F(2.0)), (0, "sv_qcweaponanimation", V::F(1.0)), (WEAPON | 2, "cnt", V::F(99.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, qc animation, idle", vec![(2, "weapon_morph1time", V::At(-1.0)), (2, "weapon_morph2time", V::At(-1.0)), (2, "weapon_morph3time", V::At(-1.0)), (2, "weapon_morph4time", V::At(-1.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, qc animation, lowered", vec![(WEAPON | 2, "state", V::F(2.0)), (2, "weapon_nextthink", V::At(0.2))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, no weapon name", vec![(0, "sv_qcweaponanimation", V::F(0.0)), (0, "g_balance_weaponswitchdelay", V::F(0.0)), (WEAPON | 2, "state", V::F(4.0)), (WEAPON | 2, "cnt", V::F(99.0)), (2, "weaponname", V::Str(""))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            ("weapon model, its weapon name back", vec![(2, "weaponname", V::Str("laser")), (2, "weapon", V::F(1.0)), (2, "switchweapon", V::F(1.0)), (WEAPON | 2, "cnt", V::F(99.0))], Call::OnSelf("weapon_model_think", WEAPON | 2)),
            // Before an attack (`weapon_prepareattack`).
            ("prepare attack, ready", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(3.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (WEAPON | 2, "state", V::F(4.0)), (0, "timeout_status", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "items", V::F(0.0)), (0, "g_weaponratefactor", V::F(1.0)), (2, "attack_finished_for[1]", V::At(-1.0))], Call::Args("weapon_prepareattack", 2, &[[0.0; 3], [1.0; 3]])),
            ("prepare attack, too early", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(3.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (WEAPON | 2, "state", V::F(4.0)), (0, "timeout_status", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "items", V::F(0.0)), (0, "g_weaponratefactor", V::F(1.0)), (2, "attack_finished_for[1]", V::At(0.5))], Call::Args("weapon_prepareattack", 2, &[[0.0; 3], [1.0; 3]])),
            ("prepare attack, secondary, too early", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(3.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (WEAPON | 2, "state", V::F(4.0)), (0, "timeout_status", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "items", V::F(0.0)), (0, "g_weaponratefactor", V::F(1.0)), (2, "attack_finished_for[1]", V::At(0.5))], Call::Args("weapon_prepareattack", 2, &[[1.0; 3], [0.5; 3]])),
            ("prepare attack, not timed", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(3.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (WEAPON | 2, "state", V::F(4.0)), (0, "timeout_status", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "items", V::F(0.0)), (0, "g_weaponratefactor", V::F(1.0)), (2, "attack_finished_for[1]", V::At(0.5))], Call::Args("weapon_prepareattack", 2, &[[0.0; 3], [-1.0; 3]])),
            ("prepare attack, weapon busy", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(3.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (WEAPON | 2, "state", V::F(4.0)), (0, "timeout_status", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "items", V::F(0.0)), (0, "g_weaponratefactor", V::F(1.0)), (2, "attack_finished_for[1]", V::At(-1.0)), (WEAPON | 2, "state", V::F(3.0))], Call::Args("weapon_prepareattack", 2, &[[0.0; 3], [0.5; 3]])),
            ("prepare attack, weapon busy, not timed", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(3.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (WEAPON | 2, "state", V::F(4.0)), (0, "timeout_status", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "items", V::F(0.0)), (0, "g_weaponratefactor", V::F(1.0)), (WEAPON | 2, "state", V::F(3.0))], Call::Args("weapon_prepareattack", 2, &[[0.0; 3], [-1.0; 3]])),
            ("prepare attack, switching", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(3.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (WEAPON | 2, "state", V::F(4.0)), (0, "timeout_status", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "items", V::F(0.0)), (0, "g_weaponratefactor", V::F(1.0)), (2, "switchweapon", V::F(1.0))], Call::Args("weapon_prepareattack", 2, &[[0.0; 3], [-1.0; 3]])),
            ("prepare attack, paused", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(3.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (WEAPON | 2, "state", V::F(4.0)), (0, "timeout_status", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "items", V::F(0.0)), (0, "g_weaponratefactor", V::F(1.0)), (0, "timeout_status", V::F(2.0))], Call::Args("weapon_prepareattack", 2, &[[0.0; 3], [-1.0; 3]])),
            ("prepare attack, dead", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(3.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (WEAPON | 2, "state", V::F(4.0)), (0, "timeout_status", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "items", V::F(0.0)), (0, "g_weaponratefactor", V::F(1.0)), (2, "deadflag", V::F(1.0))], Call::Args("weapon_prepareattack", 2, &[[0.0; 3], [-1.0; 3]])),
            ("prepare attack, out of shells", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(3.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (WEAPON | 2, "state", V::F(4.0)), (0, "timeout_status", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "items", V::F(0.0)), (0, "g_weaponratefactor", V::F(1.0)), (2, "ammo_shells", V::F(0.0))], Call::Args("weapon_prepareattack", 2, &[[0.0; 3], [-1.0; 3]])),
            ("prepare attack, secondary, out of shells", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(3.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (WEAPON | 2, "state", V::F(4.0)), (0, "timeout_status", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "items", V::F(0.0)), (0, "g_weaponratefactor", V::F(1.0)), (2, "ammo_shells", V::F(0.0))], Call::Args("weapon_prepareattack", 2, &[[1.0; 3], [-1.0; 3]])),
            ("prepare attack, unlimited", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(3.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (WEAPON | 2, "state", V::F(4.0)), (0, "timeout_status", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "items", V::F(0.0)), (0, "g_weaponratefactor", V::F(1.0)), (2, "ammo_shells", V::F(0.0)), (2, "items", V::F(1.0))], Call::Args("weapon_prepareattack", 2, &[[0.0; 3], [-1.0; 3]])),
            ("prepare attack, rockets, secondary, none left", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(3.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (WEAPON | 2, "state", V::F(4.0)), (0, "timeout_status", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "items", V::F(0.0)), (0, "g_weaponratefactor", V::F(1.0)), (2, "weapons", V::F(257.0)), (2, "weapon", V::F(9.0)), (2, "switchweapon", V::F(9.0)), (2, "ammo_rockets", V::F(0.0))], Call::Args("weapon_prepareattack", 2, &[[1.0; 3], [-1.0; 3]])),
            ("prepare attack, out, only the shotgun", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(3.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (WEAPON | 2, "state", V::F(4.0)), (0, "timeout_status", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "items", V::F(0.0)), (0, "g_weaponratefactor", V::F(1.0)), (2, "weapons", V::F(2.0)), (2, "ammo_shells", V::F(0.0))], Call::Args("weapon_prepareattack", 2, &[[0.0; 3], [-1.0; 3]])),
            ("prepare attack, out, only the shotgun and rockets", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(3.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (WEAPON | 2, "state", V::F(4.0)), (0, "timeout_status", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "items", V::F(0.0)), (0, "g_weaponratefactor", V::F(1.0)), (2, "weapons", V::F(258.0)), (2, "ammo_rockets", V::F(10.0)), (2, "ammo_shells", V::F(0.0))], Call::Args("weapon_prepareattack", 2, &[[0.0; 3], [-1.0; 3]])),
            ("prepare attack, late, timer reset", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(3.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (WEAPON | 2, "state", V::F(4.0)), (0, "timeout_status", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "items", V::F(0.0)), (0, "g_weaponratefactor", V::F(1.0)), (2, "attack_finished_for[1]", V::At(-1.0)), (2, "ltime", V::At(5.0))], Call::Args("weapon_prepareattack", 2, &[[0.0; 3], [0.4; 3]])),
            ("prepare attack, rate factor", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(3.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (WEAPON | 2, "state", V::F(4.0)), (0, "timeout_status", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "items", V::F(0.0)), (0, "g_weaponratefactor", V::F(1.0)), (2, "attack_finished_for[1]", V::At(-1.0)), (2, "ltime", V::At(-5.0)), (0, "g_weaponratefactor", V::F(2.0))], Call::Args("weapon_prepareattack", 2, &[[0.0; 3], [0.4; 3]])),
            ("prepare attack, akimbo ghost out", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(3.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (WEAPON | 2, "state", V::F(4.0)), (0, "timeout_status", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "items", V::F(0.0)), (0, "g_weaponratefactor", V::F(1.0)), (0, "akimbo_supported_weapons", V::F(8388607.0)), (2, "akimbo_finished", V::At(20.0))], Call::OnSelf("akimbo_weapon_frame", 2)),
            ("prepare attack, akimbo, out of shells", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(3.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (WEAPON | 2, "state", V::F(4.0)), (0, "timeout_status", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "items", V::F(0.0)), (0, "g_weaponratefactor", V::F(1.0)), (2, "ammo_shells", V::F(0.0))], Call::Args("weapon_prepareattack", 2, &[[0.0; 3], [-1.0; 3]])),
            ("prepare attack, akimbo over", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "weapons", V::F(3.0)), (2, "weapon", V::F(2.0)), (2, "switchweapon", V::F(2.0)), (WEAPON | 2, "state", V::F(4.0)), (0, "timeout_status", V::F(0.0)), (2, "ammo_shells", V::F(50.0)), (2, "items", V::F(0.0)), (0, "g_weaponratefactor", V::F(1.0)), (2, "akimbo_finished", V::F(0.0))], Call::OnSelf("akimbo_weapon_frame", 2)),
            // A weapon's next step (`weapon_thinkf`).
            ("next step, fire", vec![(2, "health", V::F(150.0))], Call::Thinkf(2, 0.0, 0.3, "weapon_ready")),
            ("next step, secondary fire", vec![], Call::Thinkf(2, 1.0, 0.3, "weapon_ready")),
            ("next step, idle", vec![], Call::Thinkf(2, 2.0, 0.5, "weapon_ready")),
            ("next step, reload", vec![], Call::Thinkf(2, 3.0, 0.7, "weapon_ready")),
            ("next step, unchanged frame", vec![(WEAPON | 2, "wframe", V::F(1.0))], Call::Thinkf(2, -1.0, 0.4, "weapon_ready")),
            ("next step, melee", vec![], Call::Thinkf(2, 4.0, 0.6, "weapon_ready")),
            ("next step, melee 2", vec![], Call::Thinkf(2, 5.0, 0.6, "weapon_ready")),
            ("next step, no time", vec![], Call::Thinkf(2, 0.0, 0.0, "weapon_ready")),
            ("next step, late", vec![(2, "weapon_nextthink", V::At(-1.0)), (2, "weapon_think", V::Fn("weapon_reload"))], Call::Thinkf(2, 0.0, 0.2, "weapon_reload")),
            ("next step, early", vec![(2, "weapon_nextthink", V::At(1.0)), (2, "weapon_think", V::Fn("weapon_reload"))], Call::Thinkf(2, 1.0, 0.2, "weapon_reload")),
            ("next step, on time", vec![(2, "weapon_nextthink", V::At(0.0)), (2, "weapon_think", V::Fn("weapon_reload"))], Call::Thinkf(2, 0.0, 0.2, "weapon_reload")),
            ("next step, raised then overridden", vec![(2, "weapon_think", V::Fn("weapon_ready")), (WEAPON | 2, "state", V::F(1.0))], Call::Thinkf(2, 0.0, 0.2, "weapon_reload")),
            ("next step, crouching", vec![(2, "crouch", V::F(1.0))], Call::Thinkf(2, 0.0, 0.3, "weapon_ready")),
            ("next step, crouching, holding it", vec![(2, "crouch", V::F(1.0)), (BODY | 2, "weaponentity", V::Ent(WEAPON | 2))], Call::Thinkf(2, 0.0, 0.3, "weapon_ready")),
            ("next step, melee crouching, holding it", vec![(2, "crouch", V::F(1.0)), (BODY | 2, "weaponentity", V::Ent(WEAPON | 2))], Call::Thinkf(2, 4.0, 0.3, "weapon_ready")),
            ("next step, melee 2 standing", vec![(2, "crouch", V::F(0.0)), (BODY | 2, "weaponentity", V::Ent(0))], Call::Thinkf(2, 5.0, 0.3, "weapon_ready")),
            ("next step, rate factor", vec![(0, "g_weaponratefactor", V::F(2.0))], Call::Thinkf(2, 1.0, 0.3, "weapon_ready")),
            ("next step, its own weapon", vec![(WEAPON | 2, "weaponentity", V::Ent(BODY | 2))], Call::Thinkf(2, 0.0, 0.3, "weapon_ready")),
            ("next step, qc animation", vec![(0, "g_weaponratefactor", V::F(1.0)), (WEAPON | 2, "weaponentity", V::Ent(0)), (0, "sv_qcweaponanimation", V::F(1.0)), (0, "weapon_offset_y", V::F(-7.0)), (0, "weapon_adjust_z", V::F(3.0)), (WEAPON | 2, "view_ofs_x", V::F(2.0))], Call::Thinkf(2, 0.0, 0.3, "weapon_ready")),
            ("next step, qc animation, secondary", vec![], Call::Thinkf(2, 1.0, 0.3, "weapon_ready")),
            ("next step, qc animation, idle", vec![], Call::Thinkf(2, 2.0, 0.3, "weapon_ready")),
            ("next step, qc animation, reload", vec![], Call::Thinkf(2, 3.0, 0.3, "weapon_ready")),
            ("next step, qc animation, melee", vec![(0, "sv_qcanimation_melee_morph1angles_y", V::F(20.0)), (0, "sv_qcanimation_melee_morph2origin_z", V::F(4.0))], Call::Thinkf(2, 4.0, 0.3, "weapon_ready")),
            ("next step, qc animation, melee 2", vec![(0, "sv_qcanimation_melee2_morph1angles_x", V::F(-15.0)), (0, "sv_qcanimation_melee2_morph1origin_x", V::F(6.0)), (0, "sv_qcanimation_melee2_morph2angles_z", V::F(9.0)), (0, "sv_qcanimation_melee2_morph2origin_y", V::F(-2.0))], Call::Thinkf(2, 5.0, 0.3, "weapon_ready")),
            ("next step, melee without", vec![(0, "sv_qcweaponanimation", V::F(0.0)), (WEAPON | 2, "view_ofs_y", V::F(1.5))], Call::Thinkf(2, 4.0, 0.3, "weapon_ready")),
            ("next step, unknown frame", vec![], Call::Thinkf(2, 7.0, 0.3, "weapon_ready")),
            ("next step, its own second fire", vec![(WEAPON | 2, "anim_fire2_x", V::F(3.0)), (WEAPON | 2, "anim_fire2_z", V::F(9.0))], Call::Thinkf(2, 1.0, 0.3, "weapon_ready")),
            // The chainsaw's second fire, a melee attack (its hook,
            // `weapon_chainsaw_weapon_animation_is_melee`).
            ("next step, a chainsaw", vec![(2, "weapon", V::F(19.0))], Call::Thinkf(2, 1.0, 0.3, "weapon_ready")),
            ("next step, a laser again", vec![(2, "weapon", V::F(1.0))], Call::Thinkf(2, 2.0, 0.3, "weapon_ready")),
            // A player's akimbo ghosts (`akimbo_weapon_frame`).
            ("akimbo, a powerup", vec![(2, "health", V::F(150.0)), (0, "akimbo_supported_weapons", V::F(8388607.0)), (2, "akimbo_finished", V::At(20.0))], Call::OnSelf("akimbo_weapon_frame", 2)),
            ("akimbo, a ghost behind", vec![(GHOST | 2, "switchweapon", V::F(0.0)), (GHOST | 2, "weapons", V::F(0.0))], Call::OnSelf("akimbo_weapon_frame", 2)),
            ("akimbo, a ghost holding another", vec![(GHOST | 2, "weapon", V::Plus(2, 1.0))], Call::OnSelf("akimbo_weapon_frame", 2)),
            ("akimbo, three", vec![(GHOST | 2, "weapons", V::Copy(2))], Call::OnSelf("akimbo_weapon_frame", 2)),
            ("akimbo, three, the ghost's own weapons", vec![(GHOST | 2, "weapons", V::Copy(2)), (2, "weapons", V::Plus(2, 0.0))], Call::OnSelf("akimbo_weapon_frame", 2)),
            ("akimbo, over", vec![(2, "health", V::F(150.0)), (2, "akimbo_finished", V::F(0.0)), (GHOST | 2, "weapons", V::F(0.0)), (GHOST | 2, "switchweapon", V::Plus(2, 1.0))], Call::OnSelf("akimbo_weapon_frame", 2)),
            // A dead player's countdown (`player_respawn_countdown`).
            ("countdown, alive", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "respawn_countdown", V::F(10.0)), (2, "death_time", V::At(2.7))], Call::OnSelf("player_respawn_countdown", 2)),
            ("countdown, counting", vec![(2, "deadflag", V::F(2.0)), (2, "death_time", V::At(2.2)), (2, "respawn_countdown", V::F(10.0))], Call::OnSelf("player_respawn_countdown", 2)),
            ("countdown, announced", vec![(2, "deadflag", V::F(2.0)), (2, "death_time", V::At(2.7)), (2, "respawn_countdown", V::F(10.0))], Call::OnSelf("player_respawn_countdown", 2)),
            ("countdown, on the second", vec![(2, "deadflag", V::F(2.0)), (2, "death_time", V::At(3.0)), (2, "respawn_countdown", V::F(3.0))], Call::OnSelf("player_respawn_countdown", 2)),
            ("countdown, already counted", vec![(2, "deadflag", V::F(2.0)), (2, "death_time", V::At(2.7)), (2, "respawn_countdown", V::F(2.0))], Call::OnSelf("player_respawn_countdown", 2)),
            ("countdown, the last second", vec![(2, "deadflag", V::F(2.0)), (2, "death_time", V::At(-0.3)), (2, "respawn_countdown", V::F(10.0))], Call::OnSelf("player_respawn_countdown", 2)),
            // Player 4 is a person: it hears the count, then respawns.
            ("countdown, a person's", vec![(4, "deadflag", V::F(2.0)), (4, "death_time", V::At(2.7)), (4, "respawn_countdown", V::F(10.0)), (4, "announcetime", V::F(0.0))], Call::OnSelf("player_respawn_countdown", 4)),
            ("countdown, a person's later", vec![(4, "deadflag", V::F(2.0)), (4, "death_time", V::At(2.2)), (4, "respawn_countdown", V::F(10.0)), (4, "announcetime", V::F(0.0))], Call::OnSelf("player_respawn_countdown", 4)),
            ("countdown, a person respawning", vec![(4, "deadflag", V::F(4.0)), (4, "death_time", V::At(-1.0))], Call::OnSelf("player_think", 4)),
            ("countdown, time up", vec![(2, "deadflag", V::F(2.0)), (2, "death_time", V::At(-1.0)), (2, "respawn_countdown", V::F(10.0))], Call::OnSelf("player_respawn_countdown", 2)),
            // A player's effects on its body (`player_effects`).
            ("effects, teleported", vec![(2, "health", V::F(150.0)), (2, "effects", V::F(2097152.0 + 8.0)), (0, "g_fullbrightplayers", V::F(0.0)), (0, "g_spawnfrags", V::F(0.0))], Call::OnSelf("player_effects", 2)),
            ("effects, full bright", vec![(2, "effects", V::F(8.0)), (0, "g_fullbrightplayers", V::F(1.0))], Call::OnSelf("player_effects", 2)),
            ("effects, shielded", vec![(0, "g_fullbrightplayers", V::F(0.0)), (2, "spawnshieldtime", V::At(2.0)), (0, "map_starttime", V::F(0.0))], Call::OnSelf("player_effects", 2)),
            ("effects, shielded, frags at spawn", vec![(2, "spawnshieldtime", V::At(2.0)), (0, "g_spawnfrags", V::F(1.0)), (0, "map_starttime", V::F(0.0))], Call::OnSelf("player_effects", 2)),
            ("effects, shielded before the start", vec![(2, "spawnshieldtime", V::At(2.0)), (0, "g_spawnfrags", V::F(0.0)), (0, "map_starttime", V::F(1.0e9))], Call::OnSelf("player_effects", 2)),
            ("effects, shield over", vec![(2, "spawnshieldtime", V::At(-1.0)), (0, "map_starttime", V::F(0.0))], Call::OnSelf("player_effects", 2)),
            ("effects, a restarting body", vec![(BODY | 2, "effects", V::F(1048576.0 + 16.0)), (2, "effects", V::F(2097152.0))], Call::OnSelf("player_effects", 2)),
            ("effects, leaning down", vec![(2, "v_angle_x", V::F(45.0)), (0, "g_player_body_pitch_maxangle", V::F(30.0))], Call::OnSelf("player_effects", 2)),
            ("effects, leaning far up", vec![(2, "v_angle_x", V::F(-89.0)), (0, "g_player_body_pitch_maxangle", V::F(80.0))], Call::OnSelf("player_effects", 2)),
            ("effects, leaning, rounded", vec![(2, "v_angle_x", V::F(13.0)), (0, "g_player_body_pitch_maxangle", V::F(75.0))], Call::OnSelf("player_effects", 2)),
            ("effects, no lean", vec![(2, "v_angle_x", V::F(30.0)), (0, "g_player_body_pitch_maxangle", V::F(0.0))], Call::OnSelf("player_effects", 2)),
            ("effects, a flame put out", vec![(2, "effects", V::F(1024.0))], Call::OnSelf("player_effects", 2)),
            ("effects, strength", vec![
                // The strength's hook, which a map without the item does not
                // install, alone in the chain: earlier cases may have
                // installed it already, and chaining it to the chain then
                // would loop.
                (0, "powerup_strength_player_effects_next", V::Fn("stdproc_nothing")),
                (0, "plugin_chain_player_effects", V::Fn("powerup_strength_player_effects")),
                (2, "items", V::Plus(2, 4194304.0)), (2, "strength_finished", V::At(5.0))], Call::OnSelf("player_effects", 2)),
            ("effects, a rocket trail", vec![(2, "modelflags", V::F(1.0))], Call::OnSelf("player_effects", 2)),
            ("effects, a torso", vec![(2, "health", V::F(150.0)), (BODY | 2, "weaponentity", V::Ent(WEAPON | 3)), (BODY | 2, "exteriorweaponentity", V::Ent(WEAPON | 4)), (WEAPON | 3, "effects", V::F(1048576.0)), (WEAPON | 4, "effects", V::F(4.0)), (2, "v_angle_x", V::F(-20.0)), (0, "g_player_body_pitch_maxangle", V::F(45.0)), (0, "g_fullbrightplayers", V::F(1.0))], Call::OnSelf("player_effects", 2)),
            ("effects, a torso alone", vec![(BODY | 2, "exteriorweaponentity", V::Raw(0)), (2, "v_angle_x", V::F(60.0))], Call::OnSelf("player_effects", 2)),
            ("effects, no torso again", vec![(BODY | 2, "weaponentity", V::Raw(0)), (0, "g_fullbrightplayers", V::F(0.0)), (2, "modelflags", V::F(0.0))], Call::OnSelf("player_effects", 2)),
            // A player's model, skin and colours (`player_body_model_setup`).
            ("body setup, red forced", vec![(0, "team_teams", V::F(2.0)), (2, "team", V::F(5.0)), (0, "g_player_forcecolor_red", V::F(3.0))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, red's own", vec![(0, "team_teams", V::F(2.0)), (2, "team", V::F(5.0)), (0, "g_player_forcecolor_red", V::F(-1.0))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, blue forced", vec![(0, "team_teams", V::F(2.0)), (2, "team", V::F(14.0)), (0, "g_player_forcecolor_blue", V::F(68.0))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, yellow forced", vec![(0, "team_teams", V::F(4.0)), (2, "team", V::F(13.0)), (0, "g_player_forcecolor_yellow", V::F(102.0))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, pink forced", vec![(0, "team_teams", V::F(4.0)), (2, "team", V::F(10.0)), (0, "g_player_forcecolor_pink", V::F(119.0))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, no team forced", vec![(0, "team_teams", V::F(2.0)), (2, "team", V::F(7.0)), (0, "g_player_forcecolor", V::F(-1.0))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, one team", vec![(0, "team_teams", V::F(1.0)), (2, "team", V::F(5.0)), (0, "g_player_forcecolor_red", V::F(136.0))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, the saved model", vec![(2, "health", V::F(150.0)), (2, "playermodel", V::Str("")), (BODY | 2, "playermodel", V::Str("")), (2, "playermodel_save", V::Str("models/player/grunt.dpm"))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, the body's model again", vec![(2, "playermodel", V::Copy(BODY | 2))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, another skin", vec![(2, "skinindex", V::F(0.0)), (2, "playerskin", V::Str("2"))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, Nexus's bright skin in teams", vec![(0, "team_teams", V::F(2.0)), (2, "playermodel", V::Str("")), (BODY | 2, "playermodel", V::Str("models/player/nexus.zym")), (2, "skinindex", V::F(3.0))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, Nexus's bright skin outside teams", vec![(0, "team_teams", V::F(0.0)), (BODY | 2, "playermodel", V::Str("models/player/nexus.zym")), (2, "skinindex", V::F(5.0))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, Nexus's other skin", vec![(0, "team_teams", V::F(2.0)), (BODY | 2, "playermodel", V::Str("models/player/nexus.zym")), (2, "skinindex", V::F(2.0))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, back to Rexus", vec![(2, "playermodel", V::Str("models/player/rexus.dpm"))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, a team colour", vec![(2, "health", V::F(150.0)), (0, "team_teams", V::F(2.0)), (2, "team", V::F(14.0)), (BODY | 2, "usecolormod", V::F(1.0)), (2, "colormap", V::F(1034.0)), (0, "g_player_brightness", V::F(0.0))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, a brighter team colour", vec![(2, "team", V::F(5.0)), (BODY | 2, "usecolormod", V::F(1.0)), (2, "colormap", V::F(1035.0)), (0, "g_player_brightness", V::F(1.5))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, no team's colour", vec![(2, "team", V::F(7.0)), (BODY | 2, "usecolormod", V::F(1.0)), (2, "colormap", V::F(1036.0)), (0, "g_player_brightness", V::F(2.0))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, a torso", vec![(2, "health", V::F(150.0)), (BODY | 2, "weaponentity", V::Ent(WEAPON | 3)), (BODY | 2, "exteriorweaponentity", V::Ent(WEAPON | 4)), (2, "skinindex", V::F(0.0)), (2, "playerskin", V::Str("1")), (BODY | 2, "skin", V::F(5.0)), (WEAPON | 3, "skin", V::F(7.0)), (WEAPON | 4, "skin", V::F(7.0)), (2, "colormap", V::F(1037.0)), (2, "team", V::F(14.0)), (0, "g_player_brightness", V::F(1.0))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, a torso, colour only", vec![(2, "colormap", V::F(1038.0)), (2, "team", V::F(5.0))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, no torso again", vec![(BODY | 2, "weaponentity", V::Raw(0)), (BODY | 2, "exteriorweaponentity", V::Raw(0)), (BODY | 2, "usecolormod", V::F(0.0))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, forced outside teams", vec![(0, "team_teams", V::F(0.0)), (0, "g_player_forcecolor", V::F(17.0))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, nothing forced", vec![(0, "team_teams", V::F(0.0)), (0, "g_player_forcecolor", V::F(-2.0))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, a new model", vec![(2, "playermodel", V::Str("models/player/grunt.dpm"))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, a wrong model", vec![(2, "playermodel", V::Str("1"))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, a new skin", vec![(2, "playerskin", V::Str("1"))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, Nexus in teams", vec![(0, "team_teams", V::F(2.0)), (2, "team", V::F(5.0)), (2, "playermodel", V::Str("models/player/nexus.zym")), (2, "skinindex", V::F(4.0))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, Nexus outside teams", vec![(0, "team_teams", V::F(0.0)), (2, "playermodel", V::Str("models/player/nexus.zym")), (2, "skinindex", V::F(4.0))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, a new colour map in teams", vec![(0, "team_teams", V::F(2.0)), (2, "team", V::F(14.0)), (2, "colormap", V::F(1030.0)), (0, "g_player_brightness", V::F(0.0))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, a brighter colour map in teams", vec![(0, "team_teams", V::F(2.0)), (2, "team", V::F(5.0)), (2, "colormap", V::F(1031.0)), (0, "g_player_brightness", V::F(1.5))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, a new colour map", vec![(0, "team_teams", V::F(0.0)), (2, "colormap", V::F(1032.0)), (0, "g_player_brightness", V::F(2.0))], Call::OnSelf("player_body_model_setup", 2)),
            ("body setup, a white colour map", vec![(0, "team_teams", V::F(0.0)), (2, "colormap", V::F(1033.0)), (0, "g_player_brightness", V::F(1.0))], Call::OnSelf("player_body_model_setup", 2)),
            ("body animation, hardly moving", vec![(2, "deadflag", V::F(0.0)), (2, "health", V::F(150.0)), (2, "flags", V::F(512.0)), (2, "crouch", V::F(0.0)), (2, "movement_x", V::F(4.0)), (2, "movement_y", V::F(2.5))], Call::OnSelf("player_body_animation", 2)),
            ("body animation, its weapon idling", vec![(2, "movement_x", V::F(0.0)), (2, "movement_y", V::F(0.0)), (WEAPON | 2, "animstate_override", V::F(0.0)), (WEAPON | 2, "anim_idle_x", V::F(3.0)), (WEAPON | 2, "anim_idle_y", V::F(2.0)), (WEAPON | 2, "anim_idle_z", V::F(7.0)), (WEAPON | 2, "animstate_startframe", V::F(0.0))], Call::OnSelf("player_body_animation", 2)),
            ("body animation, its weapon held", vec![(WEAPON | 2, "animstate_override", V::F(1.0)), (WEAPON | 2, "anim_idle_x", V::F(5.0))], Call::OnSelf("player_body_animation", 2)),
            ("body animation, a body's weapon", vec![(WEAPON | 2, "animstate_override", V::F(0.0)), (BODY | 2, "weaponentity", V::Ent(WEAPON | 3)), (BODY | WEAPON | 2, "animstate_override", V::F(0.0)), (BODY | WEAPON | 2, "animstate_startframe", V::F(0.0)), (BODY | WEAPON | 2, "animstate_endtime", V::F(0.0)), (2, "anim_stand_x", V::F(4.0)), (2, "anim_stand_y", V::F(3.0)), (2, "anim_stand_z", V::F(9.0))], Call::OnSelf("player_body_animation", 2)),
            ("body animation, a body's weapon held", vec![(2, "health", V::F(150.0)), (BODY | WEAPON | 2, "animstate_override", V::F(1.0)), (BODY | WEAPON | 2, "animstate_endtime", V::F(0.0))], Call::OnSelf("player_body_animation", 2)),
            ("body animation, a body held", vec![(BODY | WEAPON | 2, "animstate_override", V::F(0.0)), (BODY | 2, "weaponentity", V::Raw(0)), (BODY | 2, "animstate_override", V::F(1.0)), (2, "movement_x", V::F(320.0))], Call::OnSelf("player_body_animation", 2)),
            ("body animation, moving on", vec![(2, "movement_x", V::F(-0.0)), (2, "movement_y", V::F(25.0))], Call::OnSelf("player_body_animation", 2)),
            ("body animation, gibbed", vec![(BODY | 2, "animstate_override", V::F(0.0)), (BODY | 2, "frame", V::F(5.0)), (BODY | 2, "dead_frame", V::F(5.0)), (BODY | 2, "animstate_endtime", V::F(0.0))], Call::OnSelf("player_body_animation", 2)),
            ("spectators blocked, no time passing", vec![(0, "spectator_block", V::F(1.0)), (0, "frametime", V::F(0.0))], Call::OnSelf("PlayerPreThink", 3)),
            ("spectators blocked", vec![(0, "spectator_block", V::F(1.0))], Call::OnSelf("PlayerPreThink", 3)),
            // The ports' blocks, after the other cases but those ending
            // the match: players 2, 3 and 4 put back (the cases before
            // may leave them dead or gibbed).
            ("misc, players back: 2, at once", vec![(2, "classname", V::Str("player"))], Call::OnSelf("PutClientInServer", 2)),
            ("misc, players back: 3, at once", vec![(3, "classname", V::Str("player"))], Call::OnSelf("PutClientInServer", 3)),
            ("misc, players back: 4, at once", vec![(4, "classname", V::Str("player"))], Call::OnSelf("PutClientInServer", 4)),
            // The miscellaneous entities (`server/misc.qc`), on new
            // entities (`NEWEST`), in the open space of the first
            // teleporter's brush (x 100..220, y 700..740, z 170..295).
            // Lasers, spike shooters, lightning, trees and barrels are
            // removed after their cases, so that the frames between the
            // later cases do not see them.
            ("misc, model: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, model, at once", vec![(NEWEST, "model", V::Str("*1"))], Call::OnSelf("spawnfunc_misc_gamemodel", NEWEST)),
            ("misc, client model: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, client model, at once", vec![(NEWEST, "model", V::Str("*1"))], Call::OnSelf("spawnfunc_misc_clientmodel", NEWEST)),
            ("misc, models: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, models, at once", vec![(NEWEST, "model", V::Str("*1"))], Call::OnSelf("spawnfunc_misc_models", NEWEST)),
            // Following and attaching: `misc_a` followed by `misc_b` (a
            // brush model's name), then `misc_e` (none).
            ("misc, followed: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, followed, at once", vec![(NEWEST, "targetname", V::Str("misc_a")), (NEWEST, "scale", V::F(2.0)), (NEWEST, "angles_y", V::F(30.0)), (NEWEST, "angles_x", V::F(-10.0))], Call::EntArgs("setorigin", NEWEST, &[[150.0, 720.0, 200.0]])),
            ("misc, follower: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, follower, at once", vec![(NEWEST, "targetname", V::Str("misc_b")), (NEWEST, "angles_y", V::F(45.0)), (NEWEST, "angles_x", V::F(20.0)), (NEWEST, "model", V::Str("*1"))], Call::EntArgs("setorigin", NEWEST, &[[160.0, 710.0, 210.0]])),
            ("misc, follow: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, follow, at once", vec![(NEWEST, "killtarget", V::Str("misc_a")), (NEWEST, "target", V::Str("misc_b"))], Call::OnSelf("misc_follow_init", NEWEST)),
            ("misc, follow as it is: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, follow as it is, at once", vec![(NEWEST, "killtarget", V::Str("misc_a")), (NEWEST, "target", V::Str("misc_b")), (NEWEST, "spawnflags", V::F(2.0))], Call::OnSelf("misc_follow_init", NEWEST)),
            ("misc, attach: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, attach, at once", vec![(NEWEST, "killtarget", V::Str("misc_a")), (NEWEST, "target", V::Str("misc_b")), (NEWEST, "spawnflags", V::F(1.0)), (NEWEST, "message", V::Str(""))], Call::OnSelf("misc_follow_init", NEWEST)),
            ("misc, attach as it is: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, attach as it is, at once", vec![(NEWEST, "killtarget", V::Str("misc_a")), (NEWEST, "target", V::Str("misc_b")), (NEWEST, "spawnflags", V::F(3.0)), (NEWEST, "message", V::Str(""))], Call::OnSelf("misc_follow_init", NEWEST)),
            ("misc, other follower: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, other follower, at once", vec![(NEWEST, "targetname", V::Str("misc_e")), (NEWEST, "angles_y", V::F(-60.0)), (NEWEST, "angles_x", V::F(15.0))], Call::EntArgs("setorigin", NEWEST, &[[170.0, 730.0, 190.0]])),
            ("misc, attach no brush: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, attach no brush, at once", vec![(NEWEST, "killtarget", V::Str("misc_a")), (NEWEST, "target", V::Str("misc_e")), (NEWEST, "spawnflags", V::F(1.0)), (NEWEST, "message", V::Str(""))], Call::OnSelf("misc_follow_init", NEWEST)),
            ("misc, follow nothing: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, follow nothing, at once", vec![(NEWEST, "killtarget", V::Str("misc_none")), (NEWEST, "target", V::Str("misc_b"))], Call::OnSelf("misc_follow_init", NEWEST)),
            ("misc, follow no target: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, follow no target, at once", vec![(NEWEST, "killtarget", V::Str("misc_a")), (NEWEST, "target", V::Str("misc_none"))], Call::OnSelf("misc_follow_init", NEWEST)),
            ("misc, follow later: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, follow later, at once", vec![(NEWEST, "killtarget", V::Str("misc_a")), (NEWEST, "target", V::Str("misc_e")), (NEWEST, "spawnflags", V::F(2.0))], Call::OnSelf("spawnfunc_misc_follow", NEWEST)),
            // The spike shooter: its spikes (owned by no one) touch
            // player 2, then the world.
            ("misc, spike shooter: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, spike shooter, at once", vec![(NEWEST, "angles_y", V::F(90.0)), (NEWEST, "angles_x", V::F(10.0)), (NEWEST, "origin_x", V::F(160.0)), (NEWEST, "origin_y", V::F(710.0)), (NEWEST, "origin_z", V::F(230.0))], Call::OnSelf("spawnfunc_misc_spikeshooter", NEWEST)),
            ("misc, spike shooter used, at once", vec![], Call::OnSelf("misc_spikeshooter_use", NEWEST)),
            ("misc, spike on a player, at once", vec![], Call::TouchBy("misc_spikeshooter_spike_touch", ROCKET, 2)),
            ("misc, spike shooter used again, at once", vec![], Call::OnSelf("misc_spikeshooter_use", NEWEST)),
            ("misc, spike on what takes no damage, at once", vec![], Call::TouchBy("misc_spikeshooter_spike_touch", ROCKET, NEWEST)),
            ("misc, spike shooter used a third time, at once", vec![], Call::OnSelf("misc_spikeshooter_use", NEWEST)),
            ("misc, spike on the world, at once", vec![(ROCKET, "dmg", V::F(3.0))], Call::TouchBy("misc_spikeshooter_spike_touch", ROCKET, 0)),
            ("misc, spike shooter removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            // Lightning from its entity to `misc_c`.
            ("misc, lightning end: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, lightning end, at once", vec![(NEWEST, "targetname", V::Str("misc_c"))], Call::EntArgs("setorigin", NEWEST, &[[150.0, 720.0, 250.0]])),
            ("misc, lightning: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, lightning, at once", vec![(NEWEST, "target", V::Str("misc_c")), (NEWEST, "origin_x", V::F(190.0)), (NEWEST, "origin_y", V::F(725.0)), (NEWEST, "origin_z", V::F(240.0))], Call::OnSelf("spawnfunc_misc_lightning", NEWEST)),
            ("misc, lightning finds its end, at once", vec![], Call::OnSelf("misc_lightning_findtarget", NEWEST)),
            ("misc, lightning used, at once", vec![], Call::OnSelf("misc_lightning_use", NEWEST)),
            ("misc, lightning used while sparking, at once", vec![], Call::OnSelf("misc_lightning_use", NEWEST)),
            ("misc, lightning sparks, at once", vec![], Call::OnSelf("misc_lightning_spark", NEWEST)),
            ("misc, lightning done, at once", vec![(NEWEST, "attack_finished_single", V::F(0.0))], Call::OnSelf("misc_lightning_spark", NEWEST)),
            ("misc, lightning removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            // The Quake 2 teleporter.
            ("misc, teleporter: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, teleporter, at once", vec![(NEWEST, "target", V::Str("misc_c")), (NEWEST, "origin_x", V::F(160.0)), (NEWEST, "origin_y", V::F(720.0)), (NEWEST, "origin_z", V::F(230.0))], Call::OnSelf("spawnfunc_misc_teleporter", NEWEST)),
            ("misc, teleporter removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            // Lasers: to `misc_d`, through player 2, hurting; sent with
            // every bit; switched and reset.
            ("misc, laser end: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, laser end, at once", vec![(NEWEST, "targetname", V::Str("misc_d"))], Call::EntArgs("setorigin", NEWEST, &[[160.0, 720.0, 180.0]])),
            ("misc, laser: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, laser, at once", vec![(NEWEST, "target", V::Str("misc_d")), (NEWEST, "dmg", V::F(500.0)), (NEWEST, "origin_x", V::F(160.0)), (NEWEST, "origin_y", V::F(720.0)), (NEWEST, "origin_z", V::F(290.0)), (NEWEST, "angles_y", V::F(10.0))], Call::OnSelf("spawnfunc_misc_laser", NEWEST)),
            ("misc, laser finds its end, at once", vec![], Call::OnSelf("misc_laser_init", NEWEST)),
            ("misc, laser, a player in, at once", vec![(2, "health", V::F(1000.0))], Call::MoveTo(2, NEWEST, [0.0, 0.0, -60.0])),
            ("misc, laser thinks, at once", vec![(0, "frametime", V::F(0.05))], Call::OnSelf("misc_laser_think", NEWEST)),
            ("misc, laser aims again, at once", vec![], Call::OnSelf("misc_laser_aim", NEWEST)),
            ("misc, laser moved, at once", vec![(NEWEST, "origin_x", V::F(161.0)), (NEWEST, "SendFlags", V::F(0.0))], Call::OnSelf("misc_laser_aim", NEWEST)),
            ("misc, laser sent, at once", vec![], Call::Args("misc_laser_send", NEWEST, &[[E2, 0.0, 0.0], [255.0; 3]])),
            ("misc, laser sent, fixed end, at once", vec![(NEWEST, "spawnflags", V::F(2.0)), (NEWEST, "alpha", V::F(0.5)), (NEWEST, "scale", V::F(20.0)), (NEWEST, "colormod_y", V::F(0.25)), (NEWEST, "cnt", V::F(6.0)), (NEWEST, "state", V::F(1.0))], Call::Args("misc_laser_send", NEWEST, &[[E2, 0.0, 0.0], [47.0; 3]])),
            ("misc, laser sent, model scaled, at once", vec![(NEWEST, "alpha", V::F(0.0)), (NEWEST, "scale", V::F(1.0)), (NEWEST, "modelscale", V::F(0.5))], Call::Args("misc_laser_send", NEWEST, &[[E2, 0.0, 0.0], [8.0; 3]])),
            ("misc, laser aims at a fixed end, at once", vec![(NEWEST, "mangle_x", V::F(1.0))], Call::OnSelf("misc_laser_aim", NEWEST)),
            ("misc, laser used, at once", vec![(NEWEST, "SendFlags", V::F(0.0))], Call::OnSelf("misc_laser_use", NEWEST)),
            ("misc, laser thinks off, at once", vec![], Call::OnSelf("misc_laser_think", NEWEST)),
            ("misc, laser used again, at once", vec![], Call::OnSelf("misc_laser_use", NEWEST)),
            ("misc, laser reset on, at once", vec![(NEWEST, "spawnflags", V::F(1.0))], Call::OnSelf("misc_laser_reset", NEWEST)),
            ("misc, laser reset off, at once", vec![(NEWEST, "spawnflags", V::F(0.0))], Call::OnSelf("misc_laser_reset", NEWEST)),
            ("misc, laser removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            // A detector: its end (`misc_f`) targets `misc_g`; player 2
            // enters the beam, stays, leaves.
            ("misc, detector end: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, detector end, at once", vec![(NEWEST, "targetname", V::Str("misc_f")), (NEWEST, "target", V::Str("misc_g"))], Call::EntArgs("setorigin", NEWEST, &[[160.0, 720.0, 180.0]])),
            ("misc, detector: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, detector, at once", vec![(NEWEST, "target", V::Str("misc_f")), (NEWEST, "origin_x", V::F(160.0)), (NEWEST, "origin_y", V::F(720.0)), (NEWEST, "origin_z", V::F(290.0))], Call::OnSelf("spawnfunc_misc_laser", NEWEST)),
            ("misc, detector finds its end, at once", vec![], Call::OnSelf("misc_laser_init", NEWEST)),
            ("misc, detector, a player in, at once", vec![], Call::MoveTo(2, NEWEST, [0.0, 0.0, -60.0])),
            ("misc, detector thinks, at once", vec![], Call::OnSelf("misc_laser_think", NEWEST)),
            ("misc, detector thinks again, at once", vec![], Call::OnSelf("misc_laser_think", NEWEST)),
            ("misc, detector, the player away, at once", vec![], Call::MoveTo(2, NEWEST, [0.0, 400.0, -60.0])),
            ("misc, detector thinks, empty, at once", vec![], Call::OnSelf("misc_laser_think", NEWEST)),
            ("misc, detector thinks, still empty, at once", vec![], Call::OnSelf("misc_laser_think", NEWEST)),
            ("misc, detector removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            // Lasers without an end: along their angles, killing at once
            // (`dmg` -1, no effect); an unknown effect when hurting; the
            // effects' default; targeted (switched), not targeted.
            ("misc, deadly laser: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, deadly laser, at once", vec![(NEWEST, "dmg", V::F(-1.0)), (NEWEST, "mdl", V::Str("none")), (NEWEST, "angles_y", V::F(90.0)), (NEWEST, "angles_x", V::F(5.0)), (NEWEST, "origin_x", V::F(160.0)), (NEWEST, "origin_y", V::F(705.0)), (NEWEST, "origin_z", V::F(230.0))], Call::OnSelf("spawnfunc_misc_laser", NEWEST)),
            ("misc, deadly laser, a player in, at once", vec![(2, "health", V::F(5000.0))], Call::MoveTo(2, NEWEST, [0.0, 30.0, 0.0])),
            ("misc, deadly laser thinks, at once", vec![], Call::OnSelf("misc_laser_think", NEWEST)),
            ("misc, deadly laser removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("misc, unknown laser: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, unknown laser, at once", vec![(NEWEST, "dmg", V::F(3.0)), (NEWEST, "mdl", V::Str("no_such_effect"))], Call::OnSelf("spawnfunc_misc_laser", NEWEST)),
            ("misc, unknown laser removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("misc, unknown harmless laser: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, unknown harmless laser, at once", vec![(NEWEST, "mdl", V::Str("no_such_effect"))], Call::OnSelf("spawnfunc_misc_laser", NEWEST)),
            ("misc, unknown harmless laser removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("misc, harmless laser: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, harmless laser, at once", vec![(NEWEST, "mdl", V::Str("TE_SPARK")), (NEWEST, "cnt", V::F(-5.0))], Call::OnSelf("spawnfunc_misc_laser", NEWEST)),
            ("misc, harmless laser removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("misc, hurting laser: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, hurting laser, at once", vec![(NEWEST, "dmg", V::F(2.0)), (NEWEST, "alpha", V::F(0.5)), (NEWEST, "message", V::Str("fried")), (NEWEST, "scale", V::F(3.0)), (NEWEST, "modelscale", V::F(2.0))], Call::OnSelf("spawnfunc_misc_laser", NEWEST)),
            ("misc, hurting laser removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("misc, set laser: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, set laser, at once", vec![(NEWEST, "cnt", V::F(4.0)), (NEWEST, "colormod_z", V::F(1.0)), (NEWEST, "message2", V::Str("was shoved by"))], Call::OnSelf("spawnfunc_misc_laser", NEWEST)),
            ("misc, set laser removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("misc, targeted laser: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, targeted laser, at once", vec![(NEWEST, "targetname", V::Str("misc_h")), (NEWEST, "spawnflags", V::F(1.0))], Call::OnSelf("spawnfunc_misc_laser", NEWEST)),
            ("misc, targeted laser removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("misc, targeted laser off: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, targeted laser off, at once", vec![(NEWEST, "targetname", V::Str("misc_h"))], Call::OnSelf("spawnfunc_misc_laser", NEWEST)),
            ("misc, targeted laser off removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("misc, not targeted laser: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, not targeted laser, at once", vec![(NEWEST, "targetname", V::Str("misc_h")), (NEWEST, "nottargeted", V::F(1.0))], Call::OnSelf("spawnfunc_misc_laser", NEWEST)),
            ("misc, not targeted laser removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            // A tree and an explosive barrel.
            ("misc, tree: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, tree, at once", vec![(NEWEST, "origin_x", V::F(160.0)), (NEWEST, "origin_y", V::F(720.0)), (NEWEST, "origin_z", V::F(230.0))], Call::OnSelf("spawnfunc_misc_tree", NEWEST)),
            ("misc, tree removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("misc, barrel: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("misc, barrel, at once", vec![(NEWEST, "origin_x", V::F(160.0)), (NEWEST, "origin_y", V::F(720.0)), (NEWEST, "origin_z", V::F(230.0))], Call::OnSelf("spawnfunc_misc_barrel_explosive", NEWEST)),
            ("misc, barrel removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            // Spawns run out (`world_check_rules_run_out_spawns`): with
            // Impulse triggers on new entities with the first
            // teleporter's brush, player 2 (a bot), player 4 (a person,
            // moved by them only in its own physics) and a body in it.
            // Their multipliers other than 1 (put back after).
            ("impulse, g_triggerimpulse_directional_multiplier 1.5, at once", vec![], Call::Strs("vm_cvar_set", 0, &["g_triggerimpulse_directional_multiplier", "1.5"])),
            ("impulse, g_triggerimpulse_radial_multiplier 0.75, at once", vec![], Call::Strs("vm_cvar_set", 0, &["g_triggerimpulse_radial_multiplier", "0.75"])),
            ("impulse, g_triggerimpulse_accel_power 2, at once", vec![], Call::Strs("vm_cvar_set", 0, &["g_triggerimpulse_accel_power", "2"])),
            ("impulse, g_triggerimpulse_accel_multiplier 1.25, at once", vec![], Call::Strs("vm_cvar_set", 0, &["g_triggerimpulse_accel_multiplier", "1.25"])),
            ("impulse, toward a target: a new entity, at once", vec![(3, "targetname", V::Str("impulse_target"))], Call::OnSelf("spawn", 0)),
            ("impulse, toward a target", vec![(NEWEST, "model", V::Str("*1")), (NEWEST, "target", V::Str("impulse_target"))], Call::OnSelf("spawnfunc_trigger_impulse", NEWEST)),
            ("impulse, toward a target, players in, at once", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (4, "health", V::F(150.0)), (4, "deadflag", V::F(0.0))], Call::MoveTo(2, PORTER | 1, [0.0; 3])),
            ("impulse, toward a target, player 4 in, at once", vec![], Call::MoveTo(4, PORTER | 1, [0.0, 0.0, 8.0])),
            ("impulse, toward a target, touched, at once", vec![(0, "frametime", V::F(0.05)), (0, "physics_current_player", V::Ent(0)), (2, "velocity", V::F(100.0)), (2, "flags", V::F(512.0 + 8.0))], Call::TouchBy("trigger_impulse_touch1", NEWEST, 2)),
            ("impulse, toward a target, touched by a person, at once", vec![(0, "frametime", V::F(0.05)), (0, "physics_frametime", V::F(0.03)), (0, "physics_current_player", V::Ent(4)), (4, "velocity", V::F(100.0))], Call::TouchBy("trigger_impulse_touch1", NEWEST, 4)),
            ("impulse, toward a target, a body in, at once", vec![], Call::MoveTo(BODY | 2, PORTER | 1, [0.0, 0.0, -8.0])),
            ("impulse, toward a target, touched by a body, at once", vec![(0, "frametime", V::F(0.05)), (0, "physics_current_player", V::Ent(0)), (BODY | 2, "movetype", V::F(6.0)), (BODY | 2, "velocity", V::F(50.0))], Call::TouchBy("trigger_impulse_touch1", NEWEST, BODY | 2)),
            ("impulse, toward a target, touched by a still body, at once", vec![(0, "frametime", V::F(0.05)), (0, "physics_current_player", V::Ent(0)), (BODY | 2, "movetype", V::F(0.0))], Call::TouchBy("trigger_impulse_touch1", NEWEST, BODY | 2)),
            ("impulse, toward a target, touched by a projectile, at once", vec![(0, "frametime", V::F(0.05)), (0, "physics_current_player", V::Ent(0)), (BODY | 2, "flags", V::F(32768.0))], Call::TouchBy("trigger_impulse_touch1", NEWEST, BODY | 2)),
            ("impulse, toward a target, touched by a dead projectile, at once", vec![(0, "frametime", V::F(0.05)), (0, "physics_current_player", V::Ent(0)), (BODY | 2, "deadflag", V::F(1.0))], Call::TouchBy("trigger_impulse_touch1", NEWEST, BODY | 2)),
            ("impulse, toward a target, player 3 in, at once", vec![(3, "health", V::F(150.0)), (3, "deadflag", V::F(0.0))], Call::MoveTo(3, PORTER | 1, [0.0, 0.0, -4.0])),
            ("impulse, toward a target, touched by player 3 as a projectile, at once", vec![(0, "frametime", V::F(0.05)), (0, "physics_current_player", V::Ent(0)), (3, "iscreature", V::F(0.0)), (3, "flags", V::F(32768.0))], Call::TouchBy("trigger_impulse_touch1", NEWEST, 3)),
            ("impulse, toward a target, touched by player 3 as a dead projectile, at once", vec![(0, "frametime", V::F(0.05)), (3, "deadflag", V::F(1.0))], Call::TouchBy("trigger_impulse_touch1", NEWEST, 3)),
            ("impulse, toward a target, player 3 back, at once", vec![(3, "iscreature", V::F(1.0)), (3, "flags", V::Copy(2)), (3, "deadflag", V::F(0.0))], Call::MoveTo(3, 3, [0.0, 0.0, 0.0])),
            ("impulse, toward a target, touched by a person outside its physics, at once", vec![(0, "frametime", V::F(0.05)), (0, "physics_current_player", V::Ent(0))], Call::TouchBy("trigger_impulse_touch1", NEWEST, 4)),
            ("impulse, toward a target, touched by a dead player, at once", vec![(0, "frametime", V::F(0.05)), (0, "physics_current_player", V::Ent(0)), (BODY | 2, "flags", V::F(0.0)), (BODY | 2, "deadflag", V::F(0.0)), (2, "deadflag", V::F(1.0))], Call::TouchBy("trigger_impulse_touch1", NEWEST, 2)),
            ("impulse, toward a target, sent, at once", vec![(2, "deadflag", V::F(0.0))], Call::Args("trigger_impulse_prediction_send", NEWEST, &[[E2, 0.0, 0.0], [0.0; 3]])),
            ("impulse, toward a target, not sent, at once", vec![], Call::Strs("vm_cvar_set", 0, &["g_trigger_impulse_prediction", "0"])),
            ("impulse, toward a target, linked again, at once", vec![], Call::OnSelf("trigger_impulse_finalize", NEWEST)),
            ("impulse, toward a target, sent again, at once", vec![], Call::Strs("vm_cvar_set", 0, &["g_trigger_impulse_prediction", "1"])),
            ("impulse, toward a target, linked, at once", vec![], Call::OnSelf("trigger_impulse_finalize", NEWEST)),
            ("impulse, toward a target, found again, at once", vec![(NEWEST, "enemy", V::Ent(0))], Call::OnSelf("trigger_impulse_find_target", NEWEST)),
            ("impulse, toward a target, not found", vec![(NEWEST, "target", V::Str("impulse_none")), (3, "targetname", V::Str(""))], Call::OnSelf("trigger_impulse_find_target", NEWEST)),
            ("impulse, a speed change: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("impulse, a speed change", vec![(NEWEST, "model", V::Str("*1"))], Call::OnSelf("spawnfunc_trigger_impulse", NEWEST)),
            ("impulse, a speed change, player 2 in, at once", vec![], Call::MoveTo(2, PORTER | 1, [0.0; 3])),
            ("impulse, a speed change, player 4 in, at once", vec![], Call::MoveTo(4, PORTER | 1, [0.0, 0.0, 8.0])),
            ("impulse, a speed change, touched, at once", vec![(0, "frametime", V::F(0.05)), (0, "physics_current_player", V::Ent(0)), (2, "velocity", V::F(100.0))], Call::TouchBy("trigger_impulse_touch2", NEWEST, 2)),
            ("impulse, a speed change, touched by a person, at once", vec![(0, "frametime", V::F(0.05)), (0, "physics_frametime", V::F(0.03)), (0, "physics_current_player", V::Ent(4)), ], Call::TouchBy("trigger_impulse_touch2", NEWEST, 4)),
            ("impulse, a speed change, sent, at once", vec![], Call::Args("trigger_impulse_prediction_send", NEWEST, &[[E2, 0.0, 0.0], [0.0; 3]])),
            ("impulse, a faster speed, at once", vec![(NEWEST, "strength", V::F(2.0))], Call::OnSelf("spawnfunc_trigger_impulse", NEWEST)),
            ("impulse, a faster speed, touched, at once", vec![(0, "frametime", V::F(0.05)), (0, "physics_current_player", V::Ent(0)), ], Call::TouchBy("trigger_impulse_touch2", NEWEST, 2)),
            ("impulse, a speed change removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("impulse, a sphere: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("impulse, a sphere", vec![(NEWEST, "model", V::Str("*1")), (NEWEST, "radius", V::F(300.0))], Call::OnSelf("spawnfunc_trigger_impulse", NEWEST)),
            // Without a model (so no exact touch, which traces the
            // toucher's box against the brush), its centre at 0, far
            // from the players in the first teleporter.
            ("impulse, a sphere, centred, at once", vec![(NEWEST, "modelindex", V::F(0.0))], Call::MoveTo(NEWEST, 0, [0.0; 3])),
            ("impulse, a sphere, player 2 in, at once", vec![], Call::MoveTo(2, PORTER | 1, [0.0; 3])),
            ("impulse, a sphere, player 4 in, at once", vec![], Call::MoveTo(4, PORTER | 1, [0.0, 0.0, 8.0])),
            ("impulse, a sphere, touched, at once", vec![(0, "frametime", V::F(0.05)), (0, "physics_current_player", V::Ent(0)), (2, "velocity", V::F(100.0))], Call::TouchBy("trigger_impulse_touch3", NEWEST, 2)),
            ("impulse, a sphere, stronger inside, touched, at once", vec![(NEWEST, "radius", V::F(20000.0)), (0, "frametime", V::F(0.05)), (0, "physics_current_player", V::Ent(0)), (NEWEST, "falloff", V::F(1.0))], Call::TouchBy("trigger_impulse_touch3", NEWEST, 2)),
            ("impulse, a sphere, stronger outside, touched, at once", vec![(NEWEST, "strength", V::F(2000.0)), (NEWEST, "radius", V::F(2000.0)), (2, "velocity_x", V::F(0.0)), (2, "velocity_y", V::F(0.0)), (2, "velocity_z", V::F(0.0)), (0, "frametime", V::F(0.05)), (0, "physics_current_player", V::Ent(0)), (NEWEST, "falloff", V::F(2.0))], Call::TouchBy("trigger_impulse_touch3", NEWEST, 2)),
            ("impulse, a small sphere, touched, at once", vec![(0, "frametime", V::F(0.05)), (0, "physics_current_player", V::Ent(0)), (NEWEST, "radius", V::F(5.0)), (NEWEST, "falloff", V::F(1.0))], Call::TouchBy("trigger_impulse_touch3", NEWEST, 2)),
            ("impulse, a sphere, touched by a person, at once", vec![(0, "frametime", V::F(0.05)), (0, "physics_frametime", V::F(0.03)), (0, "physics_current_player", V::Ent(4)), ], Call::TouchBy("trigger_impulse_touch3", NEWEST, 4)),
            ("impulse, a sphere, sent, at once", vec![], Call::Args("trigger_impulse_prediction_send", NEWEST, &[[E2, 0.0, 0.0], [0.0; 3]])),
            ("impulse, a sphere of its own strength, at once", vec![(NEWEST, "strength", V::F(-500.0)), (NEWEST, "radius", V::F(200.0))], Call::OnSelf("spawnfunc_trigger_impulse", NEWEST)),
            ("impulse, a sphere of its own strength, touched, at once", vec![(NEWEST, "modelindex", V::F(0.0)), (0, "frametime", V::F(0.05)), (0, "physics_current_player", V::Ent(0)), ], Call::TouchBy("trigger_impulse_touch3", NEWEST, 2)),
            ("impulse, a sphere removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("impulse, a pusher: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("impulse, a pusher, at once", vec![(NEWEST, "noise", V::Str("misc/talk.wav")), (NEWEST, "angles_y", V::F(90.0)), (NEWEST, "movedir", V::F(0.5))], Call::OnSelf("spawnfunc_target_push", NEWEST)),
            ("impulse, a pusher used, at once", vec![(0, "activator", V::Ent(2)), (0, "other", V::Ent(3)), (2, "velocity", V::F(0.0))], Call::OnSelf("target_push_use", NEWEST)),
            ("impulse, a pusher of its speed, at once", vec![(NEWEST, "speed", V::F(500.0)), (NEWEST, "angles_y", V::F(45.0)), (NEWEST, "angles_x", V::F(-30.0))], Call::OnSelf("spawnfunc_target_push", NEWEST)),
            ("impulse, a pusher of its speed used, at once", vec![(0, "activator", V::Ent(2)), (2, "velocity", V::F(0.0))], Call::OnSelf("target_push_use", NEWEST)),
            ("impulse, a pusher removed", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("impulse, g_triggerimpulse_directional_multiplier back, at once", vec![], Call::Strs("vm_cvar_set", 0, &["g_triggerimpulse_directional_multiplier", "1"])),
            ("impulse, g_triggerimpulse_radial_multiplier back, at once", vec![], Call::Strs("vm_cvar_set", 0, &["g_triggerimpulse_radial_multiplier", "1"])),
            ("impulse, g_triggerimpulse_accel_power back, at once", vec![], Call::Strs("vm_cvar_set", 0, &["g_triggerimpulse_accel_power", "1"])),
            ("impulse, g_triggerimpulse_accel_multiplier back, at once", vec![], Call::Strs("vm_cvar_set", 0, &["g_triggerimpulse_accel_multiplier", "1"])),
            // Player 3 (perhaps killed by the impulse cases) back: the
            // named relays below are its body and player 2's.
            ("logic, player 3 back, at once", vec![(3, "classname", V::Str("player"))], Call::OnSelf("PutClientInServer", 3)),
            // The logic triggers, each on a new entity (`NEWEST`), with
            // the first teleporter's brush when they need one, removed
            // after their cases. Their targets used leave a `DelayedUse`
            // entity (a delay of 5 s): their messages go to no client
            // here.
            ("logic, a shot trigger: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("logic, a shot trigger, at once", vec![(NEWEST, "classname", V::Str("trigger_multiple")), (NEWEST, "model", V::Str("*1")), (NEWEST, "health", V::F(20.0)), (NEWEST, "message", V::Str("shot")), (NEWEST, "delay", V::F(5.0)), (NEWEST, "sounds", V::F(2.0)), (NEWEST, "wait", V::F(0.5))], Call::OnSelf("spawnfunc_trigger_multiple", NEWEST)),
            ("logic, a shot trigger hit, at once", vec![], Call::Args("trigger_multiple_eventdamage", NEWEST, &[[E3, 0.0, 0.0], [E2, 0.0, 0.0], [5.0; 3], [0.0; 3], [0.0; 3], [0.0; 3]])),
            ("logic, a shot trigger shot down, at once", vec![], Call::Args("trigger_multiple_eventdamage", NEWEST, &[[E3, 0.0, 0.0], [E2, 0.0, 0.0], [30.0; 3], [0.0; 3], [0.0; 3], [0.0; 3]])),
            ("logic, a shot trigger shot while out, at once", vec![], Call::Args("trigger_multiple_eventdamage", NEWEST, &[[E4, 0.0, 0.0], [E4, 0.0, 0.0], [30.0; 3], [0.0; 3], [0.0; 3], [0.0; 3]])),
            ("logic, a shot trigger fired while waiting, at once", vec![], Call::OnSelf("trigger_multiple_fire", NEWEST)),
            ("logic, a shot trigger waits", vec![(NEWEST, "solid", V::F(0.0))], Call::OnSelf("trigger_multiple_wait", NEWEST)),
            ("logic, a shot trigger used", vec![(0, "activator", V::Ent(4)), (0, "other", V::Ent(3))], Call::OnSelf("trigger_multiple_use", NEWEST)),
            ("logic, a shot trigger used, no sound, at once", vec![(NEWEST, "noise", V::Str("")), (NEWEST, "nextthink", V::F(0.0)), (0, "activator", V::Ent(2)), (0, "other", V::Ent(0))], Call::OnSelf("trigger_multiple_use", NEWEST)),
            ("logic, a shot trigger reset, at once", vec![(NEWEST, "health", V::F(3.0)), (NEWEST, "team_saved", V::F(5.0))], Call::OnSelf("trigger_multiple_reset", NEWEST)),
            ("logic, a shot trigger reset, not touched, at once", vec![(NEWEST, "spawnflags", V::F(1.0)), (NEWEST, "touch", V::Fn("stdproc_nothing")), (NEWEST, "max_health", V::F(0.0)), (NEWEST, "health", V::F(7.0))], Call::OnSelf("trigger_multiple_reset", NEWEST)),
            ("logic, a once trigger fired, at once", vec![(NEWEST, "classname", V::Str("trigger_once")), (NEWEST, "wait", V::F(-1.0)), (NEWEST, "nextthink", V::F(0.0)), (NEWEST, "enemy", V::Ent(2)), (NEWEST, "goalentity", V::Ent(3)), (0, "other", V::Ent(4))], Call::OnSelf("trigger_multiple_fire", NEWEST)),
            ("logic, a multiple trigger fired, no wait, at once", vec![(NEWEST, "classname", V::Str("trigger_multiple")), (NEWEST, "wait", V::F(0.0)), (NEWEST, "touch", V::Fn("trigger_multiple_touch")), (NEWEST, "use", V::Fn("trigger_multiple_use"))], Call::OnSelf("trigger_multiple_fire", NEWEST)),
            ("logic, a shot trigger removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("logic, a once trigger: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("logic, a once trigger, at once", vec![(NEWEST, "classname", V::Str("trigger_once")), (NEWEST, "model", V::Str("*1")), (NEWEST, "message", V::Str("once")), (NEWEST, "delay", V::F(5.0))], Call::OnSelf("spawnfunc_trigger_once", NEWEST)),
            ("logic, a once trigger, a player in, at once", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0))], Call::MoveTo(2, PORTER | 1, [0.0; 3])),
            ("logic, a once trigger touched, at once", vec![(NEWEST, "spawnflags", V::F(0.0)), (NEWEST, "team", V::F(0.0))], Call::TouchBy("trigger_multiple_touch", NEWEST, 2)),
            ("logic, a once trigger removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("logic, a relay: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("logic, a relay, at once", vec![(NEWEST, "message", V::Str("relayed")), (NEWEST, "delay", V::F(5.0))], Call::OnSelf("spawnfunc_trigger_relay", NEWEST)),
            ("logic, a relay used, at once", vec![(0, "activator", V::Ent(2))], Call::OnSelf("trigger_use_targets", NEWEST)),
            ("logic, a relay removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("logic, a delay: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("logic, a delay, at once", vec![(NEWEST, "wait", V::F(0.3)), (NEWEST, "message", V::Str("delayed"))], Call::OnSelf("spawnfunc_trigger_delay", NEWEST)),
            ("logic, a delay used", vec![(0, "activator", V::Ent(2))], Call::OnSelf("trigger_use_targets", NEWEST)),
            ("logic, a delay by default, at once", vec![(NEWEST, "wait", V::F(0.0))], Call::OnSelf("spawnfunc_trigger_delay", NEWEST)),
            ("logic, a delay removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("logic, a counter: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("logic, a counter, at once", vec![(NEWEST, "count", V::F(5.0)), (NEWEST, "message", V::Str("counted")), (NEWEST, "delay", V::F(5.0))], Call::OnSelf("spawnfunc_trigger_counter", NEWEST)),
            ("logic, a counter used, at once", vec![(0, "activator", V::Ent(2))], Call::OnSelf("trigger_counter_use", NEWEST)),
            ("logic, a counter used again, at once", vec![], Call::OnSelf("trigger_counter_use", NEWEST)),
            ("logic, a counter used, silent, at once", vec![(NEWEST, "spawnflags", V::F(1.0))], Call::OnSelf("trigger_counter_use", NEWEST)),
            ("logic, a counter used by a body, at once", vec![(NEWEST, "spawnflags", V::F(0.0)), (0, "activator", V::Ent(BODY | 2))], Call::OnSelf("trigger_counter_use", NEWEST)),
            ("logic, a counter used the last time, at once", vec![(0, "activator", V::Ent(2))], Call::OnSelf("trigger_counter_use", NEWEST)),
            ("logic, a counter used past its end, at once", vec![], Call::OnSelf("trigger_counter_use", NEWEST)),
            ("logic, a counter reset, at once", vec![], Call::OnSelf("trigger_counter_reset", NEWEST)),
            ("logic, a counter used, silent, the last time, at once", vec![(NEWEST, "count", V::F(1.0)), (NEWEST, "spawnflags", V::F(1.0)), (NEWEST, "nextthink", V::F(0.0))], Call::OnSelf("trigger_counter_use", NEWEST)),
            ("logic, a counter by default, at once", vec![(NEWEST, "count", V::F(0.0))], Call::OnSelf("spawnfunc_trigger_counter", NEWEST)),
            ("logic, a counter removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("logic, a heal: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("logic, a heal, at once", vec![(NEWEST, "model", V::Str("*1"))], Call::OnSelf("spawnfunc_trigger_heal", NEWEST)),
            ("logic, a heal, a player in, at once", vec![(2, "health", V::F(50.0)), (2, "deadflag", V::F(0.0)), (2, "triggerhealtime", V::F(0.0))], Call::MoveTo(2, PORTER | 1, [0.0; 3])),
            ("logic, a heal touched, at once", vec![(2, "pauserothealth_finished", V::F(0.0))], Call::TouchBy("trigger_heal_touch", NEWEST, 2)),
            ("logic, a heal touched again, at once", vec![], Call::TouchBy("trigger_heal_touch", NEWEST, 2)),
            ("logic, a heal touched, nearly full, at once", vec![(2, "triggerhealtime", V::F(0.0)), (2, "health", V::F(195.0))], Call::TouchBy("trigger_heal_touch", NEWEST, 2)),
            ("logic, a heal touched, full, at once", vec![(2, "triggerhealtime", V::F(0.0)), (2, "health", V::F(250.0))], Call::TouchBy("trigger_heal_touch", NEWEST, 2)),
            ("logic, a heal touched, no damage taken, at once", vec![(2, "triggerhealtime", V::F(0.0)), (2, "health", V::F(50.0)), (2, "takedamage", V::F(0.0))], Call::TouchBy("trigger_heal_touch", NEWEST, 2)),
            ("logic, a heal touched by a body, at once", vec![(2, "takedamage", V::F(2.0))], Call::TouchBy("trigger_heal_touch", NEWEST, BODY | 2)),
            ("logic, a heal touched from outside, at once", vec![(2, "triggerhealtime", V::F(0.0)), (NEWEST, "origin_z", V::F(2000.0))], Call::TouchBy("trigger_heal_touch", NEWEST, 2)),
            ("logic, a heal of its own", vec![(NEWEST, "origin_z", V::F(0.0)), (NEWEST, "health", V::F(25.0)), (NEWEST, "max_health", V::F(120.0))], Call::OnSelf("spawnfunc_trigger_heal", NEWEST)),
            ("logic, a heal of its own touched, at once", vec![(2, "triggerhealtime", V::F(0.0)), (2, "health", V::F(110.0)), (2, "pauserothealth_finished", V::At(5.0))], Call::TouchBy("trigger_heal_touch", NEWEST, 2)),
            ("logic, a heal removed, at once", vec![(2, "health", V::F(150.0))], Call::EntArgs("remove", NEWEST, &[])),
            ("logic, a flip-flop: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("logic, a flip-flop, on, at once", vec![(NEWEST, "spawnflags", V::F(1.0)), (NEWEST, "message", V::Str("flip")), (NEWEST, "delay", V::F(5.0))], Call::OnSelf("spawnfunc_trigger_flipflop", NEWEST)),
            ("logic, a flip-flop used, at once", vec![(0, "activator", V::Ent(2))], Call::OnSelf("trigger_flipflop_use", NEWEST)),
            ("logic, a flip-flop used again, at once", vec![], Call::OnSelf("trigger_flipflop_use", NEWEST)),
            ("logic, a flip-flop used a third time, at once", vec![(NEWEST, "state", V::F(-2.0))], Call::OnSelf("trigger_flipflop_use", NEWEST)),
            ("logic, a flip-flop, off, at once", vec![(NEWEST, "spawnflags", V::F(2.0)), (NEWEST, "state", V::F(0.0))], Call::OnSelf("spawnfunc_trigger_flipflop", NEWEST)),
            ("logic, a flip-flop removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("logic, a mono-flop: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("logic, a mono-flop, at once", vec![(NEWEST, "message", V::Str("mono")), (NEWEST, "delay", V::F(5.0))], Call::OnSelf("spawnfunc_trigger_monoflop", NEWEST)),
            ("logic, a mono-flop used, at once", vec![(NEWEST, "wait", V::F(0.5)), (0, "activator", V::Ent(2))], Call::OnSelf("trigger_monoflop_use", NEWEST)),
            ("logic, a mono-flop used again", vec![(0, "activator", V::Ent(3))], Call::OnSelf("trigger_monoflop_use", NEWEST)),
            ("logic, a mono-flop used, then reset, at once", vec![(0, "activator", V::Ent(2))], Call::OnSelf("trigger_monoflop_use", NEWEST)),
            ("logic, a mono-flop reset, at once", vec![], Call::OnSelf("trigger_monoflop_reset", NEWEST)),
            ("logic, a fixed mono-flop, at once", vec![(NEWEST, "spawnflags", V::F(1.0)), (NEWEST, "wait", V::F(0.0))], Call::OnSelf("spawnfunc_trigger_monoflop", NEWEST)),
            ("logic, a fixed mono-flop used, at once", vec![(0, "activator", V::Ent(3))], Call::OnSelf("trigger_monoflop_fixed_use", NEWEST)),
            ("logic, a fixed mono-flop used again, at once", vec![(0, "activator", V::Ent(2))], Call::OnSelf("trigger_monoflop_fixed_use", NEWEST)),
            ("logic, a fixed mono-flop goes off, at once", vec![], Call::OnSelf("trigger_monoflop_think", NEWEST)),
            ("logic, a mono-flop removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("logic, a multivibrator: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("logic, a multivibrator, at once", vec![(NEWEST, "wait", V::F(0.25)), (NEWEST, "phase", V::F(0.1)), (NEWEST, "message", V::Str("vibrating")), (NEWEST, "delay", V::F(5.0))], Call::OnSelf("spawnfunc_trigger_multivibrator", NEWEST)),
            ("logic, a multivibrator runs", vec![(0, "activator", V::Ent(2))], Call::OnSelf("trigger_multivibrator_send", NEWEST)),
            ("logic, a multivibrator toggled off, at once", vec![(NEWEST, "state", V::F(1.0))], Call::OnSelf("trigger_multivibrator_toggle", NEWEST)),
            ("logic, a multivibrator toggled off again, at once", vec![(NEWEST, "nextthink", V::At(1.0)), (NEWEST, "state", V::F(0.0))], Call::OnSelf("trigger_multivibrator_toggle", NEWEST)),
            ("logic, a multivibrator toggled on", vec![(NEWEST, "respawntime", V::F(0.4))], Call::OnSelf("trigger_multivibrator_toggle", NEWEST)),
            ("logic, a multivibrator reset, at once", vec![(NEWEST, "spawnflags", V::F(0.0))], Call::OnSelf("trigger_multivibrator_reset", NEWEST)),
            ("logic, a multivibrator reset, on, at once", vec![(NEWEST, "spawnflags", V::F(1.0))], Call::OnSelf("trigger_multivibrator_reset", NEWEST)),
            ("logic, a targeted multivibrator, at once", vec![(NEWEST, "targetname", V::Str("vibrator")), (NEWEST, "wait", V::F(0.0)), (NEWEST, "respawntime", V::F(0.0)), (NEWEST, "spawnflags", V::F(0.0))], Call::OnSelf("spawnfunc_trigger_multivibrator", NEWEST)),
            ("logic, a targeted multivibrator, started, at once", vec![(NEWEST, "spawnflags", V::F(1.0))], Call::OnSelf("spawnfunc_trigger_multivibrator", NEWEST)),
            ("logic, a multivibrator not targeted, at once", vec![(NEWEST, "nottargeted", V::F(1.0)), (NEWEST, "spawnflags", V::F(0.0))], Call::OnSelf("spawnfunc_trigger_multivibrator", NEWEST)),
            ("logic, a multivibrator removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("logic, a game start: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("logic, a game start after a wait, at once", vec![(NEWEST, "wait", V::F(0.2)), (NEWEST, "message", V::Str("started")), (NEWEST, "delay", V::F(5.0))], Call::OnSelf("spawnfunc_trigger_gamestart", NEWEST)),
            ("logic, a game start used, at once", vec![], Call::OnSelf("trigger_gamestart_use", NEWEST)),
            ("logic, a game start at once: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("logic, a game start at once", vec![(NEWEST, "message", V::Str("started")), (NEWEST, "delay", V::F(5.0))], Call::OnSelf("spawnfunc_trigger_gamestart", NEWEST)),
            ("logic, a team check: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("logic, a team check, at once", vec![(NEWEST, "team", V::F(5.0)), (NEWEST, "message", V::Str("checked")), (NEWEST, "delay", V::F(5.0))], Call::OnSelf("spawnfunc_trigger_relay_teamcheck", NEWEST)),
            ("logic, a team check, its team, at once", vec![(BODY | 2, "team", V::F(5.0)), (0, "activator", V::Ent(BODY | 2))], Call::OnSelf("trigger_relay_teamcheck_use", NEWEST)),
            ("logic, a team check, its team, others only, at once", vec![(NEWEST, "spawnflags", V::F(2.0))], Call::OnSelf("trigger_relay_teamcheck_use", NEWEST)),
            ("logic, a team check, another team, others only, at once", vec![(BODY | 2, "team", V::F(6.0))], Call::OnSelf("trigger_relay_teamcheck_use", NEWEST)),
            ("logic, a team check, another team, at once", vec![(NEWEST, "spawnflags", V::F(0.0))], Call::OnSelf("trigger_relay_teamcheck_use", NEWEST)),
            ("logic, a team check, no team, at once", vec![(BODY | 2, "team", V::F(0.0))], Call::OnSelf("trigger_relay_teamcheck_use", NEWEST)),
            ("logic, a team check, no team, allowed, at once", vec![(NEWEST, "spawnflags", V::F(1.0))], Call::OnSelf("trigger_relay_teamcheck_use", NEWEST)),
            ("logic, a team check reset, at once", vec![(NEWEST, "team", V::F(9.0))], Call::OnSelf("trigger_relay_teamcheck_reset", NEWEST)),
            ("logic, a team check removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            // Two bodies made relays, named for the disabling relay, the
            // random relay and a cycle.
            ("logic, relays named, at once", vec![(BODY | 3, "targetname", V::Str("logic_one")), (BODY | 3, "chaintarget", V::Str("logic_two")), (BODY | 3, "use", V::Fn("trigger_use_targets")), (BODY | 2, "targetname", V::Str("logic_two")), (BODY | 2, "chaintarget", V::Str("logic_one")), (BODY | 2, "use", V::Fn("trigger_use_targets"))], Call::OnSelf("spawn", 0)),
            ("logic, a disabling relay, at once", vec![(NEWEST, "target", V::Str("logic_one"))], Call::OnSelf("spawnfunc_trigger_disablerelay", NEWEST)),
            ("logic, a disabling relay used, at once", vec![], Call::OnSelf("trigger_disablerelay_use", NEWEST)),
            ("logic, a disabling relay used again, at once", vec![], Call::OnSelf("trigger_disablerelay_use", NEWEST)),
            ("logic, a disabling relay for nothing, at once", vec![(NEWEST, "target", V::Str("logic_none"))], Call::OnSelf("trigger_disablerelay_use", NEWEST)),
            ("logic, a disabling relay for a body, at once", vec![(NEWEST, "target", V::Str("logic_two")), (BODY | 2, "use", V::Fn("stdproc_nothing"))], Call::OnSelf("trigger_disablerelay_use", NEWEST)),
            ("logic, a disabling relay removed, at once", vec![(BODY | 2, "use", V::Fn("trigger_use_targets"))], Call::EntArgs("remove", NEWEST, &[])),
            ("logic, a cycle: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("logic, a cycle, at once", vec![(NEWEST, "target", V::Str("logic_one")), (NEWEST, "message", V::Str("cycled")), (NEWEST, "delay", V::F(5.0))], Call::OnSelf("spawnfunc_trigger_cycle", NEWEST)),
            ("logic, a cycle used, at once", vec![(0, "activator", V::Ent(2))], Call::OnSelf("trigger_cycle_use", NEWEST)),
            ("logic, a cycle used again", vec![], Call::OnSelf("trigger_cycle_use", NEWEST)),
            ("logic, a cycle's next, at once", vec![], Call::Strs("trigger_cycle_find_next_target", 0, &["logic_two"])),
            ("logic, a cycle reset, at once", vec![], Call::OnSelf("trigger_cycle_reset", NEWEST)),
            ("logic, a random relay, at once", vec![], Call::OnSelf("spawnfunc_trigger_relay_random", NEWEST)),
            ("logic, a random relay used, at once", vec![(0, "activator", V::Ent(3))], Call::OnSelf("trigger_relay_random_use", NEWEST)),
            ("logic, a random relay used again", vec![(NEWEST, "target2", V::Str("logic_two"))], Call::OnSelf("trigger_relay_random_use", NEWEST)),
            ("logic, a random relay for nothing, at once", vec![(NEWEST, "target", V::Str("logic_none")), (NEWEST, "target2", V::Str(""))], Call::OnSelf("trigger_relay_random_use", NEWEST)),
            ("logic, a random relay removed, at once", vec![(BODY | 3, "targetname", V::Str("")), (BODY | 3, "use", V::Raw(0)), (BODY | 2, "targetname", V::Str("")), (BODY | 2, "use", V::Raw(0))], Call::EntArgs("remove", NEWEST, &[])),
            ("logic, an always: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("logic, an always, at once", vec![(NEWEST, "message", V::Str("always")), (NEWEST, "delay", V::F(5.0))], Call::OnSelf("spawnfunc_trigger_always", NEWEST)),
            ("logic, an always started", vec![(0, "activator", V::Ent(2))], Call::OnSelf("trigger_always_init", NEWEST)),
            ("logic, an always removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("logic, a kill credit: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("logic, a kill credit, at once", vec![(NEWEST, "model", V::Str("*1"))], Call::OnSelf("spawnfunc_trigger_killcredit", NEWEST)),
            ("logic, a kill credit used, at once", vec![(0, "activator", V::Ent(3))], Call::OnSelf("trigger_killcredit_use", NEWEST)),
            ("logic, a kill credit touched, at once", vec![(2, "pusher", V::Ent(0))], Call::TouchBy("trigger_killcredit_touch", NEWEST, 2)),
            ("logic, a kill credit touched by a body, at once", vec![], Call::TouchBy("trigger_killcredit_touch", NEWEST, BODY | 2)),
            ("logic, a kill credit runs out", vec![(NEWEST, "wait", V::F(0.5))], Call::OnSelf("trigger_killcredit_use", NEWEST)),
            ("logic, a kill credit of its own wait, at once", vec![(NEWEST, "wait", V::F(1.5))], Call::OnSelf("spawnfunc_trigger_killcredit", NEWEST)),
            ("logic, a kill credit removed, at once", vec![(2, "pusher", V::Ent(0))], Call::EntArgs("remove", NEWEST, &[])),
            ("logic, a chance relay: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("logic, a chance relay, at once", vec![(NEWEST, "message", V::Str("lucky")), (NEWEST, "delay", V::F(5.0))], Call::OnSelf("spawnfunc_trigger_relay_chance", NEWEST)),
            ("logic, a chance relay used, at once", vec![(0, "activator", V::Ent(2))], Call::OnSelf("trigger_relay_chance_use", NEWEST)),
            ("logic, a chance relay used again, at once", vec![], Call::OnSelf("trigger_relay_chance_use", NEWEST)),
            ("logic, a chance relay used a third time, at once", vec![], Call::OnSelf("trigger_relay_chance_use", NEWEST)),
            ("logic, a sure relay, at once", vec![(NEWEST, "cnt", V::F(1.0))], Call::OnSelf("spawnfunc_trigger_relay_chance", NEWEST)),
            ("logic, a sure relay used, at once", vec![], Call::OnSelf("trigger_relay_chance_use", NEWEST)),
            ("logic, a chance relay removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("logic, a relay for each player: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("logic, a relay for each player, at once", vec![(NEWEST, "message", V::Str("each")), (NEWEST, "delay", V::F(5.0))], Call::OnSelf("spawnfunc_trigger_relay_foreachplayer", NEWEST)),
            ("logic, a relay for each player used, at once", vec![(0, "activator", V::Ent(3))], Call::OnSelf("trigger_relay_foreachplayer_use", NEWEST)),
            ("logic, a relay for each player, one an observer, at once", vec![(4, "classname", V::Str("observer"))], Call::OnSelf("trigger_relay_foreachplayer_use", NEWEST)),
            ("logic, a relay for each player removed, at once", vec![(4, "classname", V::Str("player"))], Call::EntArgs("remove", NEWEST, &[])),
            ("logic, a round state at the start: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("logic, a round state at the start, at once", vec![(NEWEST, "message", V::Str("round")), (NEWEST, "delay", V::F(5.0))], Call::OnSelf("spawnfunc_trigger_roundstate", NEWEST)),
            ("logic, a round state at warmups: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("logic, a round state at warmups, at once", vec![(NEWEST, "cnt", V::F(4.0)), (NEWEST, "message", V::Str("warmup")), (NEWEST, "delay", V::F(5.0))], Call::OnSelf("spawnfunc_trigger_roundstate", NEWEST)),
            ("logic, a round state's warmup, at once", vec![], Call::OnSelf("trigger_roundstate_warmup", NEWEST)),
            ("logic, a round state's warmup begins, at once", vec![(0, "activator", V::Ent(2))], Call::OnSelf("trigger_roundstate_warmup_init", NEWEST)),
            ("logic, a round state removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            // A gravity zone: player 2 in it, with first another zone's
            // check of a higher priority (`cnt`) on it.
            ("logic, a gravity check: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("logic, a gravity zone: a new entity, at once", vec![(NEWEST, "owner", V::Ent(2)), (NEWEST, "enemy", V::Ent(BODY | 2)), (NEWEST, "gravity", V::F(0.8)), (BODY | 2, "cnt", V::F(5.0)), (2, "trigger_gravity_check", V::Ent(NEWEST))], Call::OnSelf("spawn", 0)),
            ("logic, a gravity zone, at once", vec![(NEWEST, "model", V::Str("*1")), (NEWEST, "gravity", V::F(0.5)), (NEWEST, "noise", V::Str("misc/talk.wav"))], Call::OnSelf("spawnfunc_trigger_gravity", NEWEST)),
            ("logic, a gravity zone, a player in, at once", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "gravity", V::F(0.0))], Call::MoveTo(2, PORTER | 1, [0.0; 3])),
            ("logic, a gravity zone touched, a stronger one's check, at once", vec![], Call::TouchBy("trigger_gravity_touch", NEWEST, 2)),
            ("logic, a gravity zone touched, stronger, at once", vec![(NEWEST, "cnt", V::F(9.0))], Call::TouchBy("trigger_gravity_touch", NEWEST, 2)),
            ("logic, a gravity zone touched again, at once", vec![], Call::TouchBy("trigger_gravity_touch", NEWEST, 2)),
            ("logic, a gravity zone of its own, touched, at once", vec![(NEWEST, "spawnflags", V::F(1.0))], Call::TouchBy("trigger_gravity_touch", NEWEST, 2)),
            ("logic, a gravity zone of its own, touched again, at once", vec![], Call::TouchBy("trigger_gravity_touch", NEWEST, 2)),
            ("logic, a gravity zone of its own, silent, at once", vec![(NEWEST, "noise", V::Str("")), (NEWEST, "gravity", V::F(2.0))], Call::TouchBy("trigger_gravity_touch", NEWEST, 2)),
            ("logic, a gravity zone off, touched, at once", vec![(NEWEST, "state", V::F(0.0))], Call::TouchBy("trigger_gravity_touch", NEWEST, 2)),
            ("logic, a gravity zone not quite on, touched, at once", vec![(NEWEST, "state", V::F(2.0))], Call::TouchBy("trigger_gravity_touch", NEWEST, 2)),
            ("logic, a gravity zone used, at once", vec![], Call::OnSelf("trigger_gravity_use", NEWEST)),
            ("logic, a gravity zone used again, at once", vec![], Call::OnSelf("trigger_gravity_use", NEWEST)),
            ("logic, a gravity zone touched from outside, at once", vec![(NEWEST, "state", V::F(1.0)), (NEWEST, "spawnflags", V::F(0.0)), (NEWEST, "gravity", V::F(0.25))], Call::MoveTo(NEWEST, PORTER | 1, [0.0, 0.0, 3000.0])),
            ("logic, a gravity zone touched far, at once", vec![], Call::TouchBy("trigger_gravity_touch", NEWEST, 2)),
            ("logic, a targeted gravity zone, at once", vec![(NEWEST, "targetname", V::Str("logic_gravity")), (NEWEST, "spawnflags", V::F(2.0))], Call::OnSelf("spawnfunc_trigger_gravity", NEWEST)),
            ("logic, a targeted gravity zone, on, at once", vec![(NEWEST, "spawnflags", V::F(0.0))], Call::OnSelf("spawnfunc_trigger_gravity", NEWEST)),
            ("logic, a gravity zone not targeted, at once", vec![(NEWEST, "nottargeted", V::F(1.0)), (NEWEST, "spawnflags", V::F(2.0)), (NEWEST, "use", V::Raw(0))], Call::OnSelf("spawnfunc_trigger_gravity", NEWEST)),
            ("logic, a gravity zone removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            ("logic, a gravity zone left", vec![], Call::MoveTo(2, PORTER | 1, [0.0; 3])),
            ("logic, a swamp: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("logic, a swamp, at once", vec![(NEWEST, "model", V::Str("*1"))], Call::OnSelf("spawnfunc_trigger_swamp", NEWEST)),
            ("logic, a swamp, a player in, at once", vec![(2, "health", V::F(150.0)), (2, "deadflag", V::F(0.0)), (2, "swamp_interval", V::F(0.0))], Call::MoveTo(2, PORTER | 1, [0.0; 3])),
            ("logic, a swamp touched, at once", vec![], Call::TouchBy("trigger_swamp_touch", NEWEST, 2)),
            ("logic, a swamp touched again, at once", vec![], Call::TouchBy("trigger_swamp_touch", NEWEST, 2)),
            ("logic, a swamp slows, at once", vec![], Call::OnSelf("trigger_swamp_physics_max_speed_mod", 2)),
            ("logic, a swamp touched by a dead player, at once", vec![(2, "deadflag", V::F(1.0)), (2, "swamp_interval", V::F(0.0)), (2, "swampslug", V::Ent(0))], Call::TouchBy("trigger_swamp_touch", NEWEST, 2)),
            ("logic, a swamp touched by a body, at once", vec![(2, "deadflag", V::F(0.0))], Call::TouchBy("trigger_swamp_touch", NEWEST, BODY | 2)),
            ("logic, a swamp of its own, at once", vec![(NEWEST, "dmg", V::F(12.0)), (NEWEST, "swamp_interval", V::F(0.25)), (NEWEST, "swamp_slowdown", V::F(0.75))], Call::OnSelf("spawnfunc_trigger_swamp", NEWEST)),
            ("logic, a swamp of its own touched", vec![(2, "swampslug", V::Ent(0))], Call::TouchBy("trigger_swamp_touch", NEWEST, 2)),
            ("logic, a swamp of its own slows, at once", vec![], Call::OnSelf("trigger_swamp_physics_max_speed_mod", 2)),
            ("logic, a swamp moved away, at once", vec![], Call::MoveTo(NEWEST, PORTER | 1, [0.0, 0.0, 3000.0])),
            ("logic, a swamp left, at once", vec![], Call::OnSelf("trigger_swamp_physics_max_speed_mod", 2)),
            ("logic, a swamp touched far, at once", vec![], Call::TouchBy("trigger_swamp_touch", NEWEST, 2)),
            ("logic, a swamp of bad values, at once", vec![(NEWEST, "dmg", V::F(-1.0)), (NEWEST, "swamp_interval", V::F(-1.0)), (NEWEST, "swamp_slowdown", V::F(0.0))], Call::OnSelf("spawnfunc_trigger_swamp", NEWEST)),
            ("logic, a swamp removed, at once", vec![(2, "health", V::F(150.0))], Call::EntArgs("remove", NEWEST, &[])),
            ("logic, no swamp, at once", vec![], Call::OnSelf("trigger_swamp_physics_max_speed_mod", 2)),
            // Two bodies made doors, one open (`state` 0) and one closed.
            ("logic, a door check: a new entity, at once", vec![(BODY | 3, "targetname", V::Str("logic_door")), (BODY | 3, "state", V::F(0.0)), (BODY | 2, "targetname", V::Str("logic_door")), (BODY | 2, "state", V::F(1.0))], Call::OnSelf("spawn", 0)),
            ("logic, a door check, at once", vec![(NEWEST, "target", V::Str("logic_door")), (NEWEST, "message", V::Str("doors")), (NEWEST, "delay", V::F(5.0))], Call::OnSelf("spawnfunc_trigger_door_check", NEWEST)),
            ("logic, a door check, all open, at once", vec![(0, "activator", V::Ent(2))], Call::OnSelf("trigger_door_check_use", NEWEST)),
            ("logic, a door check, one open, at once", vec![(NEWEST, "spawnflags", V::F(2.0))], Call::OnSelf("trigger_door_check_use", NEWEST)),
            ("logic, a door check, all closed, at once", vec![(NEWEST, "spawnflags", V::F(1.0))], Call::OnSelf("trigger_door_check_use", NEWEST)),
            ("logic, a door check, one closed, at once", vec![(NEWEST, "spawnflags", V::F(3.0))], Call::OnSelf("trigger_door_check_use", NEWEST)),
            ("logic, a door check, all open now, at once", vec![(NEWEST, "spawnflags", V::F(0.0)), (BODY | 2, "state", V::F(0.0))], Call::OnSelf("trigger_door_check_use", NEWEST)),
            ("logic, a door check, one closed now, at once", vec![(NEWEST, "spawnflags", V::F(3.0))], Call::OnSelf("trigger_door_check_use", NEWEST)),
            ("logic, a door check for no door, at once", vec![(NEWEST, "spawnflags", V::F(0.0)), (NEWEST, "target", V::Str("logic_none"))], Call::OnSelf("trigger_door_check_use", NEWEST)),
            ("logic, a door check for no door, one open, at once", vec![(NEWEST, "spawnflags", V::F(2.0))], Call::OnSelf("trigger_door_check_use", NEWEST)),
            ("logic, a door check removed, at once", vec![(BODY | 3, "targetname", V::Str("")), (BODY | 2, "targetname", V::Str(""))], Call::EntArgs("remove", NEWEST, &[])),
            ("logic, a cvar relay: a new entity, at once", vec![], Call::OnSelf("spawn", 0)),
            ("logic, a cvar relay, at once", vec![(NEWEST, "netname", V::Str("timelimit")), (NEWEST, "message", V::Str("fraglimit")), (NEWEST, "delay", V::F(5.0))], Call::OnSelf("spawnfunc_trigger_relay_if", NEWEST)),
            ("logic, a cvar relay, the same, at once", vec![(0, "activator", V::Ent(2))], Call::OnSelf("trigger_relay_if_use", NEWEST)),
            ("logic, a cvar relay, the same, inverted, at once", vec![(NEWEST, "spawnflags", V::F(1.0))], Call::OnSelf("trigger_relay_if_use", NEWEST)),
            ("logic, a cvar relay, different, inverted, at once", vec![(NEWEST, "message", V::Str("sv_vote_wait")), (NEWEST, "delay", V::F(5.0))], Call::OnSelf("trigger_relay_if_use", NEWEST)),
            ("logic, a cvar relay, different, at once", vec![(NEWEST, "spawnflags", V::F(0.0))], Call::OnSelf("trigger_relay_if_use", NEWEST)),
            ("logic, a cvar relay removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            // States: two bodies made switches, one on and one off, the
            // targets of a new state entity made "and", "or" and the
            // others in turn.
            ("logic, states named: a new entity, at once", vec![(BODY | 2, "statefunc", V::Fn("statefunc_self")), (BODY | 2, "state", V::F(1.0)), (BODY | 2, "targetname", V::Str("logic_state")), (BODY | 3, "statefunc", V::Fn("statefunc_self")), (BODY | 3, "state", V::F(0.0)), (BODY | 3, "targetname", V::Str("logic_state"))], Call::OnSelf("spawn", 0)),
            ("logic, an and state, at once", vec![(NEWEST, "target", V::Str("logic_state")), (NEWEST, "targetname", V::Str("logic_and"))], Call::OnSelf("spawnfunc_trigger_state_and", NEWEST)),
            ("logic, an and state, one off, at once", vec![], Call::EntArgs("compute_state", NEWEST, &[])),
            ("logic, an and state, both on, at once", vec![(BODY | 3, "state", V::F(1.0))], Call::EntArgs("compute_state", NEWEST, &[])),
            ("logic, an and state, inverted, at once", vec![(NEWEST, "spawnflags", V::F(1.0))], Call::EntArgs("compute_state", NEWEST, &[])),
            ("logic, an or state, at once", vec![(NEWEST, "spawnflags", V::F(0.0))], Call::OnSelf("spawnfunc_trigger_state_or", NEWEST)),
            ("logic, an or state, both on, at once", vec![], Call::EntArgs("compute_state", NEWEST, &[])),
            ("logic, an or state, one on, at once", vec![(BODY | 2, "state", V::F(0.0))], Call::EntArgs("compute_state", NEWEST, &[])),
            ("logic, an or state, both off, at once", vec![(BODY | 3, "state", V::F(0.0))], Call::EntArgs("compute_state", NEWEST, &[])),
            ("logic, an or state, one without a state, at once", vec![(BODY | 3, "state", V::F(1.0)), (BODY | 3, "statefunc", V::Raw(0))], Call::EntArgs("compute_state", NEWEST, &[])),
            ("logic, an and state, one without a state, at once", vec![(BODY | 2, "state", V::F(1.0))], Call::OnSelf("spawnfunc_trigger_state_and", NEWEST)),
            ("logic, an and state, one without a state, computed, at once", vec![], Call::EntArgs("compute_state", NEWEST, &[])),
            ("logic, an or state of no target, at once", vec![(NEWEST, "target", V::Str("logic_none"))], Call::OnSelf("spawnfunc_trigger_state_or", NEWEST)),
            ("logic, an or state of no target, computed, at once", vec![], Call::EntArgs("compute_state", NEWEST, &[])),
            ("logic, an alive state, at once", vec![(NEWEST, "target", V::Str("logic_state"))], Call::OnSelf("spawnfunc_trigger_state_activatoralive", NEWEST)),
            ("logic, an alive state, alive, at once", vec![(0, "activator", V::Ent(2))], Call::EntArgs("compute_state", NEWEST, &[])),
            ("logic, an alive state, dead, at once", vec![(0, "activator", V::Ent(BODY | 2)), (BODY | 2, "deadflag", V::F(2.0))], Call::EntArgs("compute_state", NEWEST, &[])),
            ("logic, a switch, at once", vec![(NEWEST, "spawnflags", V::F(1.0)), (NEWEST, "message", V::Str("switched")), (NEWEST, "delay", V::F(5.0)), (0, "activator", V::Ent(2))], Call::OnSelf("spawnfunc_trigger_state", NEWEST)),
            ("logic, a switch used, at once", vec![], Call::OnSelf("trigger_state_use", NEWEST)),
            ("logic, a switch used, on, at once", vec![(NEWEST, "spawnflags", V::F(2.0))], Call::OnSelf("trigger_state_use", NEWEST)),
            ("logic, a switch used, off, at once", vec![], Call::OnSelf("trigger_state_use", NEWEST)),
            ("logic, a switch used, off, told, at once", vec![(NEWEST, "spawnflags", V::F(4.0))], Call::OnSelf("trigger_state_use", NEWEST)),
            ("logic, a switch used, on, not told, at once", vec![(NEWEST, "state", V::F(0.0))], Call::OnSelf("trigger_state_use", NEWEST)),
            ("logic, a switch's state, at once", vec![], Call::EntArgs("compute_state", NEWEST, &[])),
            ("logic, a switch's state, inverted, at once", vec![(NEWEST, "spawnflags", V::F(1.0))], Call::EntArgs("compute_state", NEWEST, &[])),
            ("logic, a switch off at first, at once", vec![(NEWEST, "spawnflags", V::F(6.0))], Call::OnSelf("spawnfunc_trigger_state", NEWEST)),
            ("logic, a state relay: a new entity, at once", vec![(BODY | 2, "deadflag", V::F(0.0))], Call::OnSelf("spawn", 0)),
            ("logic, a state relay", vec![(NEWEST, "killtarget", V::Str("logic_and")), (NEWEST, "message", V::Str("if state")), (NEWEST, "delay", V::F(5.0))], Call::OnSelf("spawnfunc_trigger_relay_ifstate", NEWEST)),
            ("logic, a state relay used, at once", vec![(0, "activator", V::Ent(2))], Call::OnSelf("trigger_relay_ifstate_use", NEWEST)),
            ("logic, a state relay used, inverted, at once", vec![(NEWEST, "spawnflags", V::F(1.0))], Call::OnSelf("trigger_relay_ifstate_use", NEWEST)),
            ("logic, a state relay of a negative state, at once", vec![(NEWEST, "spawnflags", V::F(0.0)), (NEWEST, "enemy", V::Ent(BODY | 2)), (BODY | 2, "state", V::F(-1.0))], Call::OnSelf("trigger_relay_ifstate_use", NEWEST)),
            ("logic, a state relay of a negative state, inverted, at once", vec![(NEWEST, "spawnflags", V::F(1.0))], Call::OnSelf("trigger_relay_ifstate_use", NEWEST)),
            ("logic, a state relay found again, at once", vec![(NEWEST, "killtarget", V::Str("logic_state")), (NEWEST, "enemy", V::Ent(0))], Call::OnSelf("trigger_relay_ifstate_init", NEWEST)),
            ("logic, a state relay found, kept, at once", vec![(NEWEST, "killtarget", V::Str("logic_none"))], Call::OnSelf("trigger_relay_ifstate_init", NEWEST)),
            ("logic, a state relay removed, at once", vec![], Call::EntArgs("remove", NEWEST, &[])),
            // A walk of player 2's targets, the bodies, and theirs (the
            // "and" state), linking them through `enemy`.
            ("logic, the targets walked, at once", vec![(2, "target", V::Str("logic_state")), (BODY | 3, "target", V::Str("logic_and")), (0, "trigger_linktargets_ent", V::Ent(0)), (0, "trigger_linktargets_first", V::Ent(0)), (0, ".linktargets_fld", V::Field("enemy"))], Call::FnAt("trigger_for_each_target", 0, &[[E2, 0.0, 0.0], [0.0; 3], [0.0; 3], [0.0; 3], [0.0; 3], [0.0; 3]], 1, "trigger_link_targets_add")),
            ("logic, the targets walked, recursive, at once", vec![(0, "trigger_linktargets_ent", V::Ent(0)), (0, "trigger_linktargets_first", V::Ent(0)), (0, ".linktargets_fld", V::Field("aiment"))], Call::FnAt("trigger_for_each_target", 0, &[[E2, 0.0, 0.0], [1.0; 3], [0.0; 3], [0.0; 3], [0.0; 3], [0.0; 3]], 1, "trigger_link_targets_add")),
            ("logic, the targets walked, the first stops, at once", vec![(BODY | 3, "statefunc", V::Fn("statefunc_self"))], Call::FnAt("trigger_for_each_target", 0, &[[E2, 0.0, 0.0], [1.0; 3], [0.0; 3], [0.0; 3], [0.0; 3], [0.0; 3]], 1, "compute_state")),
            ("logic, states removed, at once", vec![(2, "target", V::Str("")), (BODY | 3, "target", V::Str("")), (BODY | 3, "targetname", V::Str("")), (BODY | 2, "targetname", V::Str("")), (BODY | 2, "state", V::F(0.0)), (BODY | 2, "statefunc", V::Raw(0)), (BODY | 3, "statefunc", V::Raw(0)), (BODY | 2, "enemy", V::Ent(0)), (BODY | 3, "enemy", V::Ent(0)), (BODY | 2, "aiment", V::Ent(0)), (BODY | 3, "aiment", V::Ent(0))], Call::OnSelf("trigger_dont_use_targets", 0)),
            // two teams and spawns used, `world_check_rules` itself ends
            // the match once players die, so these come last too.
            ("out of spawns, no teams", vec![(0, "team_teams", V::F(0.0))], Call::OnSelf("world_check_rules_run_out_spawns", 2)),
            ("out of spawns, none used", vec![(0, "team_teams", V::F(2.0)), (0, "spawn_have_team_spawns", V::F(1.0)), (0, "spawn_has_been_used", V::F(0.0))], Call::OnSelf("world_check_rules_run_out_spawns", 2)),
            ("out of spawns, two teams", vec![(0, "spawn_has_been_used", V::F(1.0)), (2, "team", V::F(5.0)), (3, "team", V::F(14.0)), (4, "team", V::F(5.0)), (2, "deadflag", V::F(0.0)), (3, "deadflag", V::F(0.0)), (4, "deadflag", V::F(0.0)), (2, "health", V::F(100.0)), (3, "health", V::F(100.0)), (4, "health", V::F(100.0))], Call::OnSelf("world_check_rules_run_out_spawns", 2)),
            // One team left out of spawns sets `timelimit` -1, ending the
            // match at the next frame (the setup of the cases above
            // again).
            (
                "out of spawns, one team",
                vec![
                    (0, "spectator_block", V::F(0.0)),
                    (0, "team_teams", V::F(2.0)),
                    (0, "spawn_have_team_spawns", V::F(1.0)),
                    (0, "spawn_has_been_used", V::F(1.0)),
                    (2, "team", V::F(5.0)),
                    (3, "team", V::F(14.0)),
                    (4, "team", V::F(5.0)),
                    (2, "health", V::F(100.0)),
                    (3, "health", V::F(100.0)),
                    (4, "health", V::F(100.0)),
                    (2, "deadflag", V::F(0.0)),
                    (4, "deadflag", V::F(0.0)),
                    (3, "deadflag", V::F(1.0)),
                    (0, "team1", V::F(0.0)),
                    (0, "team2", V::F(0.0)),
                    (0, "team3", V::F(-1.0)),
                    (0, "team4", V::F(-1.0)),
                ],
                Call::OnSelf("world_check_rules_run_out_spawns", 2),
            ),
            // The match over (`map_finish`, the players frozen): no one
            // left to spawn, whether it is won. Its intermission then
            // loads the next map: these come last (the time going back
            // fails the next case).
            ("out of spawns, no one", vec![(2, "deadflag", V::F(1.0)), (4, "deadflag", V::F(1.0))], Call::OnSelf("world_check_rules_run_out_spawns", 2)),
            ("winning, out of spawns", vec![], Call::Args("plugin_winning_condition", 2, &[[10.0, 0.0, 0.0], [0.0; 3]])),
            ("winning, by score", vec![(0, "team_teams", V::F(0.0)), (0, "world_check_rules_equality", V::F(0.0)), (2, "deadflag", V::F(0.0)), (3, "deadflag", V::F(0.0)), (4, "deadflag", V::F(0.0)), (0, "spawn_has_been_used", V::F(0.0)), (0, "spawn_have_team_spawns", V::F(0.0))], Call::Args("plugin_winning_condition", 2, &[[10.0, 0.0, 0.0], [0.0; 3]])),
            ("frags left, 3", vec![], Call::Args("plugin_score_winning_condition_countdown", 2, &[[3.0; 3]])),
            ("frags left, 1", vec![], Call::Args("plugin_score_winning_condition_countdown", 2, &[[1.0; 3]])),
            ("frags left, 4", vec![], Call::Args("plugin_score_winning_condition_countdown", 2, &[[4.0; 3]])),
        ];
        let float = |x: f32| [x.to_bits(), 0, 0];
        // `REXUIZ_TEST_ONLY=a,b`: only the cases whose name holds `a` or
        // `b`, or that call a function whose name holds one, to check one rule in
        // seconds (sabotage passes); both games still get the same calls.
        let only = std::env::var("REXUIZ_TEST_ONLY").ok();
        let wanted = |what: &str, call: &Call| {
            let Some(only) = &only else { return true };
            let function = match call {
                Call::OnSelf(name, _) | Call::Args(name, ..) | Call::StrArgs(name, ..) | Call::StrAt(name, ..) | Call::StrsAt(name, ..) | Call::Strs(name, ..) | Call::FieldAt(name, ..) | Call::OriginAt(name, ..) | Call::FnArgs(name, ..) | Call::FnAt(name, ..) | Call::TouchBy(name, ..) | Call::EntArgs(name, ..) => Some(*name),
                Call::RailAt(..) => Some("bullet_railgun"),
                Call::MoveTo(..) => Some("setorigin"),
                Call::Thinkf(..) => Some("weapon_thinkf"),
                _ => None,
            };
            only.split(',').any(|w| what.contains(w) || function.is_some_and(|f| f.contains(w)))
        };
        // `REXUIZ_TEST_FROM=name`: the cases from the one named on (with
        // `REXUIZ_TEST_ONLY`, those of them it picks), to go on from a
        // failure in seconds.
        let mut from = std::env::var("REXUIZ_TEST_FROM").ok();
        // The game's time when the last case ended: a later case finding
        // it earlier means the match ended and the next map loaded.
        let mut last_time = 0.0f32;
        let time_global = quakec.vm.progs.global("time").expect("time").ofs as usize;
        // The entity the last `spawn` case made (`NEWEST`): the same on
        // both sides, checked. Not the highest one in use: `spawn` may
        // reuse a slot freed long enough ago.
        let mut newest = 0u32;
        for (what, set, call) in cases {
            let now = f32::from_bits(quakec.vm.globals[time_global]);
            assert!(now >= last_time, "{what}: the map changed before it (the time went from {last_time} to {now}): a case ended the match");
            last_time = now;
            if from.as_deref().is_some_and(|f| f != what) {
                continue;
            }
            from = None;
            if !wanted(what, &call) {
                continue;
            }
            // Another program than the submodule's (an older release) may
            // lack what a case sets: the case is skipped there; on the
            // submodule's program a missing name is the case's error.
            let missing = set.iter().find(|(_, name, _)| *name != "damage_radius_running" && !offsets.contains_key(name.as_bytes()) && quakec.vm.progs.global(name).is_none());
            if let (Some((_, name, _)), None) = (missing, std::env::var_os("REXUIZ_TEST_PROGS")) {
                eprintln!("  {what}: skipped, this program has no {name}");
                continue;
            }
            // What each side's call returned, compared as the games are.
            let mut returned = [[0u32; 3]; 2];
            let mut texts: [Vec<u8>; 2] = [Vec::new(), Vec::new()];
            // A vector's three words, of the functions that return one;
            // the first word only of the others, whose other two words
            // the QuakeC fills with its constants' neighbours.
            let vector = matches!(call, Call::Args("weapon_shotorg_adjust" | "weapon_shotorg_adjustfromclient", ..) | Call::EntArgs("func_vectormamamam_origin", ..));
            for (side, server) in [&mut quakec, &mut rust].into_iter().enumerate() {
                let now = server.vm.float(time);
                let resolve = |server: &Server, e: u32| {
                    let mut entity = e & !(BODY | WEAPON | GHOST | EXTERIOR | ROCKET | ENTCS | BUBBLE | BODY2 | PORTER | HOOK | HOOK2 | PORTO_IN | PORTO_OUT | BUFF_MODEL | BUFF_WP | BUFF_PICKUP | BUFF_PICKUP_WP | HEAL_EMITTER | PORTAL_IN | PORTAL_OUT | NEWEST);
                    if e & NEWEST != 0 {
                        assert!(newest != 0 && !server.engine.is_free(newest), "{what}: no new entity ({newest}, free {})", server.engine.is_free(newest));
                        // `NEWEST | 1`: the entity it owns (a mover's
                        // controller).
                        entity = if entity == 1 {
                            (1..server.engine.num_edicts)
                                .rev()
                                .find(|&n| !server.engine.is_free(n) && server.vm.field_int(n, field("owner")) as u32 == newest)
                                .unwrap_or_else(|| panic!("{what}: nothing owned by {newest}"))
                        } else {
                            newest
                        };
                    }
                    if e & ROCKET != 0 {
                        let rocket = (1..2048u32)
                            .rev()
                            .find(|&n| {
                                // Its owner, or its real owner once it has
                                // none (a fire mine gone "hot").
                                let owner = server.vm.field_int(n, field("owner")) as u32;
                                let theirs = owner == entity || (owner == 0 && server.vm.field_int(n, field("realowner")) as u32 == entity);
                                !server.engine.is_free(n) && theirs && server.vm.field_float(n, field("projectiledeathtype")) != 0.0
                            });
                        entity = rocket.unwrap_or_else(|| panic!("{what}: no projectile of {entity}"));
                    }
                    if e & BUFF_PICKUP != 0 {
                        let pickups = (1..server.engine.num_edicts).filter(|&n| !server.engine.is_free(n) && server.vm.string(server.vm.field_int(n, field("classname"))) == b"item_buff");
                        entity = pickups.clone().nth(entity as usize - 1).unwrap_or_else(|| panic!("{what}: {} buff pickups, not {entity}", pickups.count()));
                    }
                    if e & PORTER != 0 {
                        let porters = (1..server.engine.num_edicts).filter(|&n| !server.engine.is_free(n) && server.vm.string(server.vm.field_int(n, field("classname"))) == b"trigger_teleport");
                        entity = porters.clone().nth(entity as usize - 1).unwrap_or_else(|| panic!("{what}: {} teleporters, not {entity}", porters.count()));
                    }
                    if e & BUBBLE != 0 {
                        let think = server.vm.progs.function("chat_bubble_think").unwrap() as i32;
                        let bubble = (1..2048u32)
                            .rev()
                            .find(|&n| !server.engine.is_free(n) && server.vm.field_int(n, field("owner")) as u32 == entity && server.vm.field_int(n, field("think")) == think);
                        entity = bubble.unwrap_or_else(|| panic!("{what}: no chat bubble of {entity}"));
                    }
                    for (bit, through) in [(GHOST, "akimbo_ghost"), (BODY, "body"), (BODY2, "body"), (WEAPON, "weaponentity"), (EXTERIOR, "exteriorweaponentity"), (ENTCS, "entcs"), (HOOK, "hook"), (HOOK2, "hook"), (PORTO_IN, "porto_current_in"), (PORTO_OUT, "porto_current_out"), (BUFF_MODEL, "buff_model"), (BUFF_WP, "buff_teamwp"), (BUFF_PICKUP_WP, "buff_waypoint"), (HEAL_EMITTER, "heal_emitter"), (PORTAL_IN, "portal_in"), (PORTAL_OUT, "portal_out")] {
                        if e & bit != 0 {
                            entity = server.vm.field_int(entity, field(through)) as u32;
                            assert!(
                                entity != 0,
                                "{what}: no {through} on {}: {:?}, health {}, deadflag {}, map_finished {}, spawn points {}",
                                e & !(BODY | WEAPON | GHOST | EXTERIOR | ROCKET | ENTCS | BUBBLE | BODY2 | PORTER | HOOK | HOOK2 | PORTO_IN | PORTO_OUT | BUFF_MODEL | BUFF_WP | BUFF_PICKUP | BUFF_PICKUP_WP | HEAL_EMITTER | PORTAL_IN | PORTAL_OUT),
                                String::from_utf8_lossy(server.vm.string(server.vm.field_int(e & !(BODY | WEAPON | GHOST | EXTERIOR | ROCKET | ENTCS | BUBBLE | BODY2 | PORTER | HOOK | HOOK2 | PORTO_IN | PORTO_OUT | BUFF_MODEL | BUFF_WP | BUFF_PICKUP | BUFF_PICKUP_WP | HEAL_EMITTER | PORTAL_IN | PORTAL_OUT), field("classname")))),
                                server.vm.field_float(e & !(BODY | WEAPON | GHOST | EXTERIOR | ROCKET | ENTCS | BUBBLE | BODY2 | PORTER | HOOK | HOOK2 | PORTO_IN | PORTO_OUT | BUFF_MODEL | BUFF_WP | BUFF_PICKUP | BUFF_PICKUP_WP | HEAL_EMITTER | PORTAL_IN | PORTAL_OUT), field("health")),
                                server.vm.field_float(e & !(BODY | WEAPON | GHOST | EXTERIOR | ROCKET | ENTCS | BUBBLE | BODY2 | PORTER | HOOK | HOOK2 | PORTO_IN | PORTO_OUT | BUFF_MODEL | BUFF_WP | BUFF_PICKUP | BUFF_PICKUP_WP | HEAL_EMITTER | PORTAL_IN | PORTAL_OUT), field("deadflag")),
                                server.vm.progs.global("map_finished").map_or(-1.0, |g| f32::from_bits(server.vm.globals[g.ofs as usize])),
                                (1..2048u32).filter(|&n| !server.engine.is_free(n) && server.vm.string(server.vm.field_int(n, field("classname"))).starts_with(b"info_player")).count(),
                            );
                        }
                    }
                    entity
                };
                for (e, name, v) in &set {
                    let e = &resolve(server, *e);
                    if *name == "damage_radius_running" {
                        let V::F(x) = v else { unreachable!() };
                        server.vm.set_float(running, *x);
                        continue;
                    }
                    if !offsets.contains_key(name.as_bytes()) {
                        let at = server.vm.progs.global(name).unwrap_or_else(|| panic!("no field or global {name}")).ofs as usize;
                        match *v {
                            V::F(x) => server.vm.set_float(at, x),
                            V::At(x) => server.vm.set_float(at, now + x),
                            V::Fn(f) => server.vm.globals[at] = server.vm.progs.function(f).unwrap_or_else(|| panic!("no function {f}")) as u32,
                            V::Field(f) => server.vm.globals[at] = server.vm.progs.field(f).unwrap_or_else(|| panic!("no field {f}")).ofs,
                            V::Global(g) => server.vm.globals[at] = server.vm.globals[server.vm.progs.global(g).unwrap_or_else(|| panic!("no global {g}")).ofs as usize],
                            V::Ent(x) => server.vm.globals[at] = resolve(server, x),
                            V::Raw(x) => server.vm.globals[at] = x,
                            V::Str(t) => {
                                // As for fields: a string the compiler kept
                                // as the end of a longer one is found there.
                                let strings = &server.vm.progs.strings;
                                let suffix = strings.windows(t.len() + 1).position(|w| &w[..t.len()] == t.as_bytes() && w[t.len()] == 0).map(|at| at as u32);
                                // Another text is allocated (a map's text).
                                server.vm.globals[at] = match server.vm.progs.constant_string(t.as_bytes()).or(suffix) {
                                    Some(text) => text,
                                    None => server.vm.alloc_string(t.as_bytes()) as u32,
                                }
                            }
                            _ => unreachable!(),
                        }
                        continue;
                    }
                    let ofs = field(name);
                    match *v {
                        V::F(x) => server.vm.set_field_float(*e, ofs, x),
                        V::At(x) => server.vm.set_field_float(*e, ofs, now + x),
                        V::Raw(x) => server.vm.set_field_int(*e, ofs, x as i32),
                        V::Fn(name) => {
                            let f = server.vm.progs.function(name).unwrap_or_else(|| panic!("no function {name}"));
                            server.vm.set_field_int(*e, ofs, f as i32)
                        }
                        V::Plus(from, x) => {
                            let x = server.vm.field_float(from, ofs) + x;
                            server.vm.set_field_float(*e, ofs, x)
                        }
                        V::Copy(from) => {
                            let x = server.vm.field_int(resolve(server, from), ofs);
                            server.vm.set_field_int(*e, ofs, x)
                        }
                        V::Ent(other) => {
                            let other = resolve(server, other);
                            server.vm.set_field_int(*e, ofs, other as i32)
                        }
                        V::Field(_) | V::Global(_) => panic!("{what}: a field variable or a global's value is set on a global, not on {name}"),
                        V::Str(t) => {
                            // A string the compiler kept as the end of a
                            // longer one is found there.
                            let suffix = |strings: &[u8]| {
                                let at = strings.windows(t.len() + 1).position(|w| &w[..t.len()] == t.as_bytes() && w[t.len()] == 0)?;
                                Some(at as u32)
                            };
                            // Another text is allocated (a map's text).
                            let text = match server.vm.progs.constant_string(t.as_bytes()).or_else(|| suffix(&server.vm.progs.strings)) {
                                Some(text) => text,
                                None => server.vm.alloc_string(t.as_bytes()) as u32,
                            };
                            server.vm.set_field_int(*e, ofs, text as i32)
                        }
                    }
                }
                let (function, args) = match call {
                    Call::Damage([targ, inflictor, attacker], amount, deathtype) => {
                        let hitloc = server.vm.field_vector(targ, field("origin")).map(f32::to_bits);
                        let force = [30.0f32, -40.0, 10.0].map(f32::to_bits);
                        (damage, vec![[targ, 0, 0], [inflictor, 0, 0], [attacker, 0, 0], float(amount), float(deathtype), hitloc, force])
                    }
                    Call::Radius([inflictor, attacker], [core, edge, rad], ignore, [force, impact, deathtype], direct) => (
                        radius,
                        vec![[inflictor, 0, 0], [attacker, 0, 0], float(core), float(edge), float(rad), [ignore, 0, 0], float(force), float(impact), float(deathtype), [direct, 0, 0]],
                    ),
                    Call::WeaponFrame(_) => (weapon_frame, vec![]),
                    Call::Give(item, player) => (give, vec![[item, 0, 0], [player, 0, 0]]),
                    Call::Touch(..) => (touch, vec![]),
                    Call::AimDir(_, v, deviation) => (aim, vec![v.map(f32::to_bits), float(deviation)]),
                    Call::Aim(_, parms) => (bot_aim, parms.iter().map(|&x| float(x)).collect()),
                    Call::Alpha(plr, viewer) => (alpha, vec![[plr, 0, 0], [viewer, 0, 0]]),
                    Call::ShouldAttack(_, e) => (should_attack, vec![[e, 0, 0]]),
                    Call::OnSelf(name, _) | Call::TouchBy(name, ..) => (server.vm.progs.function(name).unwrap_or_else(|| panic!("no function {name}")), vec![]),
                    Call::Args(name, _, args) => (server.vm.progs.function(name).unwrap_or_else(|| panic!("no function {name}")), args.iter().map(|v| v.map(f32::to_bits)).collect()),
                    Call::FnArgs(name, _, callback, args) => {
                        let callback = server.vm.progs.function(callback).unwrap_or_else(|| panic!("no function {callback}")) as u32;
                        let args: Vec<[u32; 3]> = std::iter::once([callback, 0, 0]).chain(args.iter().map(|v| v.map(f32::to_bits))).collect();
                        (server.vm.progs.function(name).unwrap_or_else(|| panic!("no function {name}")), args)
                    }
                    Call::StrAt(name, _, args, at, text) => {
                        let mut args: Vec<[u32; 3]> = args.iter().map(|v| v.map(f32::to_bits)).collect();
                        let text = server.vm.progs.string_constant_value(text.as_bytes()).unwrap_or_else(|| panic!("no string {text:?}"));
                        args.insert(at, [text, 0, 0]);
                        (server.vm.progs.function(name).unwrap_or_else(|| panic!("no function {name}")), args)
                    }
                    Call::StrsAt(name, _, args, texts) => {
                        let mut args: Vec<[u32; 3]> = args.iter().map(|v| v.map(f32::to_bits)).collect();
                        for (at, text) in texts.iter() {
                            let text = server.vm.progs.string_constant_value(text.as_bytes()).unwrap_or_else(|| panic!("no string {text:?}"));
                            args.insert(*at, [text, 0, 0]);
                        }
                        (server.vm.progs.function(name).unwrap_or_else(|| panic!("no function {name}")), args)
                    }
                    Call::FnAt(name, _, args, at, callback) => {
                        let mut args: Vec<[u32; 3]> = args.iter().map(|v| v.map(f32::to_bits)).collect();
                        let callback = server.vm.progs.function(callback).unwrap_or_else(|| panic!("no function {callback}")) as u32;
                        args.insert(at, [callback, 0, 0]);
                        (server.vm.progs.function(name).unwrap_or_else(|| panic!("no function {name}")), args)
                    }
                    Call::OriginAt(name, _, args, at, of) => {
                        let mut args: Vec<[u32; 3]> = args.iter().map(|v| v.map(f32::to_bits)).collect();
                        args.insert(at, server.vm.field_vector(resolve(server, of), field("origin")).map(f32::to_bits));
                        (server.vm.progs.function(name).unwrap_or_else(|| panic!("no function {name}")), args)
                    }
                    Call::FieldAt(name, _, args, at, wanted) => {
                        let mut args: Vec<[u32; 3]> = args.iter().map(|v| v.map(f32::to_bits)).collect();
                        args.insert(at, [field(wanted), 0, 0]);
                        (server.vm.progs.function(name).unwrap_or_else(|| panic!("no function {name}")), args)
                    }
                    Call::Strs(name, _, texts) => {
                        // A constant of the program, else the text allocated (in
                        // both games alike).
                        let args: Vec<[u32; 3]> = texts
                            .iter()
                            .map(|text| [server.vm.progs.string_constant_value(text.as_bytes()).unwrap_or_else(|| server.vm.alloc_string(text.as_bytes()) as u32), 0, 0])
                            .collect();
                        (server.vm.progs.function(name).unwrap_or_else(|| panic!("no function {name}")), args)
                    }
                    Call::StrArgs(name, _, args, text) => {
                        let mut args: Vec<[u32; 3]> = args.iter().map(|v| v.map(f32::to_bits)).collect();
                        let text = server.vm.progs.string_constant_value(text.as_bytes()).unwrap_or_else(|| panic!("no string {text:?}"));
                        args.push([text, 0, 0]);
                        (server.vm.progs.function(name).unwrap_or_else(|| panic!("no function {name}")), args)
                    }
                    Call::Shoot(name, e, target, rest) | Call::ShootHead(name, e, target, rest) => {
                        let head = matches!(call, Call::ShootHead(..));
                        let (e, target) = (resolve(server, e), resolve(server, target));
                        let eye = |v: [f32; 3], o: [f32; 3]| [v[0] + o[0], v[1] + o[1], v[2] + o[2]];
                        let start = eye(server.vm.field_vector(e, field("origin")), server.vm.field_vector(e, field("view_ofs")));
                        let mut to = server.vm.field_vector(target, field("origin"));
                        if head {
                            to = eye(to, server.vm.field_vector(target, field("view_ofs")));
                        }
                        let d = [to[0] - start[0], to[1] - start[1], to[2] - start[2]];
                        let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1.0);
                        let start = if head { [0, 1, 2].map(|k| to[k] - d[k] / n * 40.0) } else { start };
                        let mut args = vec![start.map(f32::to_bits), start.map(f32::to_bits), d.map(|x| (x / n).to_bits())];
                        args.extend(rest.iter().map(|v| v.map(f32::to_bits)));
                        (server.vm.progs.function(name).unwrap_or_else(|| panic!("no function {name}")), args)
                    }
                    Call::MoveTo(e, target, offset) => {
                        let o = if target & PORTER != 0 {
                            let target = resolve(server, target);
                            let (lo, hi) = (server.vm.field_vector(target, field("absmin")), server.vm.field_vector(target, field("absmax")));
                            [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0]
                        } else {
                            server.vm.field_vector(resolve(server, target), field("origin"))
                        };
                        let e = resolve(server, e);
                        let to = [o[0] + offset[0], o[1] + offset[1], o[2] + offset[2]];
                        (server.vm.progs.function("setorigin").unwrap(), vec![[e, 0, 0], to.map(f32::to_bits)])
                    }
                    Call::EntArgs(name, e, rest) => {
                        let e = resolve(server, e);
                        let mut args = vec![[e, 0, 0]];
                        args.extend(rest.iter().map(|v| v.map(f32::to_bits)));
                        (server.vm.progs.function(name).unwrap_or_else(|| panic!("no function {name}")), args)
                    }
                    Call::RailAt(e, target, rest) => {
                        let (e, target) = (resolve(server, e), resolve(server, target));
                        let (o, v) = (server.vm.field_vector(e, field("origin")), server.vm.field_vector(e, field("view_ofs")));
                        let mut args = vec![[o[0] + v[0], o[1] + v[1], o[2] + v[2]].map(f32::to_bits), server.vm.field_vector(target, field("origin")).map(f32::to_bits)];
                        args.extend(rest.iter().map(|v| v.map(f32::to_bits)));
                        (server.vm.progs.function("bullet_railgun").unwrap(), args)
                    }
                    Call::Thinkf(_, fr, t, func) => {
                        let func = server.vm.progs.function(func).unwrap_or_else(|| panic!("no function {func}"));
                        (server.vm.progs.function("weapon_thinkf").unwrap(), vec![[fr.to_bits(), 0, 0], [t.to_bits(), 0, 0], [func as u32, 0, 0]])
                    }
                };
                let (previous, previous_other) = (server.vm.globals[self_], server.vm.globals[other]);
                match call {
                    Call::WeaponFrame(e) | Call::AimDir(e, ..) | Call::Aim(e, _) | Call::ShouldAttack(e, _) | Call::OnSelf(_, e) | Call::Args(_, e, _) | Call::StrArgs(_, e, ..) | Call::StrAt(_, e, ..) | Call::StrsAt(_, e, ..) | Call::Strs(_, e, ..) | Call::FieldAt(_, e, ..) | Call::OriginAt(_, e, ..) | Call::FnArgs(_, e, ..) | Call::FnAt(_, e, ..) | Call::Shoot(_, e, ..) | Call::ShootHead(_, e, ..) | Call::Thinkf(e, ..) | Call::RailAt(e, ..) | Call::EntArgs(_, e, ..) | Call::MoveTo(e, ..) => server.vm.globals[self_] = resolve(server, e),
                    Call::Touch(item, player) => {
                        server.vm.globals[self_] = item;
                        server.vm.globals[other] = player;
                    }
                    Call::TouchBy(_, e, by) => {
                        server.vm.globals[self_] = resolve(server, e);
                        server.vm.globals[other] = resolve(server, by);
                    }
                    _ => {}
                }
                let value = server.vm.call(function, &args, &mut server.engine).unwrap_or_else(|e| panic!("{what}: {e:#}"));
                returned[side] = if vector { value } else { [value[0], 0, 0] };
                // A string function's text: the same temporary string may
                // hold another text.
                if matches!(call, Call::Strs(..)) {
                    texts[side] = server.vm.string(value[0] as i32).to_vec();
                }
                server.vm.globals[self_] = previous;
                server.vm.globals[other] = previous_other;
            }
            assert_eq!(returned[0], returned[1], "{what}: QuakeC returned {:?}, Rust {:?}", returned[0].map(f32::from_bits), returned[1].map(f32::from_bits));
            if matches!(call, Call::OnSelf("spawn", _)) {
                newest = returned[0][0];
            }
            assert_eq!(texts[0], texts[1], "{what}: QuakeC returned the text {:?}, Rust {:?}", String::from_utf8_lossy(&texts[0]), String::from_utf8_lossy(&texts[1]));
            assert_same_games(&quakec, &rust, &globals, what);
            // A case "at once" leaves the next one the same moment (a rocket
            // that the frames between would let explode); so do the hook's,
            // which follow one hook that the bots, in the frames between,
            // would let go, the porto's, whose shots would fly off, and the
            // gravity bomb's, which would go off, and the portals', which
            // would expire.
            if !what.ends_with("at once") && !what.starts_with("hook") && !what.starts_with("porto") && !what.starts_with("portal") && !what.starts_with("gravity bomb") {
                frames(&mut quakec, &mut rust, 60, what);
            }
        }
        for function in ["damage", "player_damage", "damage_radius", "weapon_frame", "item_give_to", "item_touch"] {
            if only.is_some() {
                break;
            }
            // Left to QuakeC only by another program than the submodule's
            // (see `rust_rules_keep_games_identical`).
            let Some(rule) = rust.vm.rules.iter().find(|r| r.rule.function == function) else {
                assert!(std::env::var_os("REXUIZ_TEST_PROGS").is_none(), "{function} was left to QuakeC");
                continue;
            };
            assert!(rule.rust >= 3, "{function} ran {} times in Rust", rule.rust);
        }
        // The rules these cases never ran in Rust: those the lockstep
        // games do not run either are checked by neither test.
        if only.is_none() {
            let mut never: Vec<&str> = rust.vm.rules.iter().filter(|r| r.rust == 0).map(|r| r.rule.function).collect();
            never.sort_unstable();
            eprintln!("rare cases, rules never run in Rust: {never:?}");
        }
    }

    /// The cost of a busy game: 16 bots on `aggressor`, frame times and
    /// the program's profile ([`crate::vm::Profile`]) printed (`cargo
    /// test --release -- --ignored --nocapture busy_games_frame_time`).
    /// Nearly every frame must fit in its 1/60 s; the bots' route
    /// planning (Rexuiz's `navigation_routerating`) can take most of one.
    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn busy_games_frame_time() {
        let mut server = Server::new(game_files(), 16).unwrap();
        server.engine.console.add_text("bot_join_empty 1; bot_number 16");
        server.run_console();
        server.spawn("aggressor").unwrap();
        for _ in 0..300 {
            server.frame(1.0 / 60.0).unwrap();
        }
        server.vm.profile = Some(Default::default());
        let mut times: Vec<f64> = (0..1200)
            .map(|_| {
                let t = std::time::Instant::now();
                server.frame(1.0 / 60.0).unwrap();
                t.elapsed().as_secs_f64() * 1000.0
            })
            .collect();
        times.sort_by(f64::total_cmp);
        let mean = times.iter().sum::<f64>() / times.len() as f64;
        let bots = (1..=16).filter(|&n| server.engine.clients.get(n - 1).is_some_and(|c| c.active)).count();
        eprintln!("{bots} bots: frame mean {mean:.3} ms, median {:.3}, 99% {:.3}, max {:.3}", times[600], times[1188], times[1199]);
        let (functions, builtins) = server.vm.profile.as_ref().unwrap().report(&server.vm.progs, 15);
        for (name, calls, own, total) in functions {
            eprintln!("  {name}: {calls} calls, {own:.1} ms own, {total:.1} ms in all");
        }
        for (n, calls, ms) in builtins {
            eprintln!("  #{n}: {calls} calls, {ms:.1} ms");
        }
        assert!(times[1188] < 1000.0 / 60.0, "frames take longer than a tick");
    }

    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn bots_play_a_real_map() {
        let mut server = Server::new(game_files(), 8).unwrap();
        server.engine.console.add_text("bot_join_empty 1; bot_number 4");
        server.run_console();
        server.spawn("accident").unwrap();
        server.engine.prints.clear();
        let mut starts = Vec::new();
        let mut result = Ok(());
        let started = std::time::Instant::now();
        for i in 0..1200 {
            result = server.frame(1.0 / 60.0);
            if result.is_err() {
                break;
            }
            if i == 300 {
                starts = (1..=8).map(|n| server.vm.field_vector(n, server.engine.fields.origin)).collect();
            }
        }
        let elapsed = started.elapsed();
        for line in server.engine.prints.iter().filter(|l| !l.starts_with("Unknown command")).take(40) {
            eprint!("print: {line}");
            if !line.ends_with('\n') {
                eprintln!();
            }
        }
        for w in server.vm.warnings.iter().take(20) {
            eprintln!("warning: {w}");
        }
        result.unwrap();
        let e = &server.engine;
        let f = e.fields;
        let mut moved = 0;
        for n in 1..=8u32 {
            if !e.clients[n as usize - 1].active {
                continue;
            }
            let o = server.vm.field_vector(n, f.origin);
            let name = String::from_utf8_lossy(server.vm.string(server.vm.field_int(n, f.netname))).into_owned();
            let class = String::from_utf8_lossy(server.vm.string(server.vm.field_int(n, f.classname))).into_owned();
            let travelled = math::length(math::sub(o, starts[n as usize - 1]));
            eprintln!("{n} {name} {class} at {o:?} health {} flags {} travelled {travelled:.0}", server.vm.field_float(n, f.health), server.vm.field_float(n, f.flags));
            assert!(o[2] > -2000.0, "fell out of the map");
            if travelled > 100.0 {
                moved += 1;
            }
        }
        // The weapons players hold in third person hang from their
        // models' hand bones: `setattachment` finds the tag, and the player
        // model, precached before its DLC pack was mounted, was loaded
        // again. Rexuiz hides one left at tag 0.
        let held: Vec<f32> = (1..2048u32)
            .filter(|&n| !e.is_free(n) && server.vm.string(server.vm.field_int(n, f.classname)) == b"exteriorweaponentity")
            .map(|n| server.vm.field_float(n, f.tag_index))
            .collect();
        eprintln!("held weapons' tags: {held:?}");
        assert!(held.len() >= 4 && held.iter().all(|&t| t > 0.0), "weapons not in the players' hands");
        eprintln!("1200 frames in {elapsed:?}");
        assert_eq!(e.clients.iter().filter(|c| c.active).count(), 4);
        assert!(moved >= 2, "the bots stood still");
    }

    /// A bot that leaves takes its bodies with it: `spawnclient` marks
    /// `ClientConnect` as run, so `ClientDisconnect` runs and Rexuiz
    /// removes them. They stayed before, frozen in the map.
    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn a_bot_that_leaves_takes_its_body() {
        let mut server = Server::new(game_files(), 8).unwrap();
        server.engine.console.add_text("g_profile akimbo; bot_join_empty 1; bot_number 2");
        server.run_console();
        server.spawn("darkzone").unwrap();
        for _ in 0..1200 {
            server.frame(1.0 / 60.0).unwrap();
        }
        let bodies = |server: &Server| -> Vec<u32> {
            let f = server.engine.fields;
            (1..4096u32)
                .filter(|&n| !server.engine.is_free(n))
                .filter(|&n| String::from_utf8_lossy(server.vm.string(server.vm.field_int(n, f.model))).contains("player/"))
                .filter(|&n| server.vm.field_int(n, f.owner) == 1)
                .collect()
        };
        assert!(!bodies(&server).is_empty(), "the bot in slot 0 has no body");
        server.engine.drop_client(&mut server.vm, 0, false).unwrap();
        // Checked at once: a new bot takes the slot at the next frame.
        assert_eq!(bodies(&server), Vec::<u32>::new(), "bodies left behind");
    }

    /// Effects go by the numbers every client gives them: the server's
    /// table is the one `effect_names` builds from the same files, so a
    /// shotgun's muzzle flash is not drawn as another weapon's effect.
    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn effect_numbers_match_the_clients() {
        let mut server = Server::new(game_files(), 8).unwrap();
        server.engine.console.add_text("bot_join_empty 1; bot_number 2");
        server.run_console();
        server.spawn("darkzone").unwrap();
        for _ in 0..1200 {
            server.frame(1.0 / 60.0).unwrap();
        }
        let read = |name: &str| server.engine.files.read(name).map(|d| String::from_utf8_lossy(&d).into_owned()).unwrap_or_default();
        let clients = rexuiz_assets::effects::effect_names(&[&read("effectinfo.txt"), &read("maps/darkzone_effectinfo.txt")]);
        assert_eq!(server.engine.particle_effects, clients);
        for name in ["shotgun_muzzleflash", "tr_bullet", "electro_impact"] {
            assert!(clients.iter().any(|n| n == name), "{name} missing");
        }
    }

    /// Ten seconds of a real map's frames of 1/60 s; counts the entities
    /// in use after. `REXUIZ_SERVER_DUMP=1` lists the moving ones, to
    /// compare with `prvm_edicts server` on `rexuiz-dedicated`.
    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn a_real_map_runs() {
        let mut server = Server::new(game_files(), 8).unwrap();
        server.spawn("accident").unwrap();
        server.engine.prints.clear();
        server.vm.warnings.clear();
        let started = std::time::Instant::now();
        let mut result = Ok(());
        let mut late = std::time::Duration::ZERO;
        for i in 0..600 {
            let t = std::time::Instant::now();
            result = server.frame(1.0 / 60.0);
            if i >= 300 {
                late += t.elapsed();
            }
            if result.is_err() {
                break;
            }
        }
        let elapsed = started.elapsed();
        eprintln!("the last 300 frames: {:?} each", late / 300);
        for line in server.engine.prints.iter().filter(|l| !l.starts_with("Unknown command")).take(60) {
            eprintln!("print: {line}");
        }
        for w in server.vm.warnings.iter().take(20) {
            eprintln!("warning: {w}");
        }
        result.unwrap();
        let e = &server.engine;
        let active = (0..e.num_edicts).filter(|&n| !e.is_free(n)).count();
        eprintln!("time {:.2}, {} entities, {active} in use, 600 frames in {elapsed:?}", e.time, e.num_edicts);
        let f = e.fields;
        for n in 1..e.num_edicts {
            let mt = server.vm.field_float(n, f.movetype);
            if !e.is_free(n) && mt != 0.0 && std::env::var_os("REXUIZ_SERVER_DUMP").is_some() {
                let class = String::from_utf8_lossy(server.vm.string(server.vm.field_int(n, f.classname))).into_owned();
                eprintln!("edict {n} {class} movetype {mt} origin {:?} flags {}", server.vm.field_vector(n, f.origin), server.vm.field_float(n, f.flags));
            }
        }
        assert!(e.time > 10.9);
    }
}
