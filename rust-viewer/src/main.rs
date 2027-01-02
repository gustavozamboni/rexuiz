//! Rexuiz map viewer.
//!
//! Usage: `rexuiz-viewer [MAP] [--data DIR]... [--no-vsync] [--no-culling]
//! [--camera X Y Z YAW PITCH] [--benchmark] [--picmip N] [--picmip-world N]
//! [--no-lightmaps] [--no-sky] [--low] [--anisotropy N] [--no-players]
//! [--player-model PATH] [--player-weapon NAME] [--laser-trace UNITS]
//! [--dlc DIR] [--rm]`
//!
//! MAP is a name such as `accident` (default: the first map found). Each
//! `--data` mounts a game directory; without one, the install's `data` and
//! `~/.rexuiz/data` are used. A map found only in a `dlcache` subdirectory
//! (packs downloaded from servers) has its own pack mounted. `--dlc DIR`
//! mounts, from DIR (such as the repository's `rexdlc`), the DLC
//! directories of the weapons the map places, as the game requires them
//! (`weapon_dlcs`). `--rm` places the weapons of the game's RM mode
//! (`rm 1`, off by default): the flak where a map puts the super shotgun
//! and the pry axe where it puts the chainsaw. `--no-vsync` (or
//! `vid_vsync 0` in the viewer's settings) renders as fast as possible to
//! measure the frame rate. `--no-culling` starts with visibility culling
//! off, to compare. `--camera` starts at a fixed place instead of the first
//! spawn point (Quake units, angles in degrees), for repeatable views.
//! `--benchmark` measures like DarkPlacesRM's `timerefresh` command: 128
//! frames at the camera position, yaw turning from 0 to 360 degrees with a
//! level pitch. It prints three rounds, then exits.
//!
//! Quality options mirror DarkPlacesRM's cvars: `--picmip N` (`gl_picmip`)
//! and `--picmip-world N` (`gl_picmip_world`) halve textures N times,
//! `--no-lightmaps` (`mod_q3bsp_nolightmaps 1`) lights the map with vertex
//! colors, `--no-sky` (`r_sky 0`) skips the sky box. `--low` sets all of
//! them like a low-detail game config: picmip 4, world picmip 16.
//! `--anisotropy N` (`gl_texture_anisotropy`) sets texture filtering
//! quality from 1, the engine default, to 16.
//!
//! Controls use key positions, so they work on QWERTY and AZERTY alike:
//! click to capture the mouse, Esc to release it. Movement uses the keys in
//! the WASD positions (ZQSD on AZERTY). The viewer starts walking from a
//! spawn point with the game's physics (see `player.rs`): Space jumps, C
//! (or Ctrl) crouches; in water, the view aims the swim and Space swims up.
//! Teleporters and jump pads work as in the game. F switches to flying through walls and back; while
//! flying, Space and C go up and down and Shift goes faster. With
//! `--camera` or `--benchmark` it starts flying. T shows your own player
//! from behind (third person) with the game's body animations.
//!
//! Players stand at every spawn point and play their idle animation (not
//! with `--benchmark`, to compare with an empty game). `--player-model
//! PATH` picks the model, default `models/player/marine.zym`
//! (`_cl_playermodel`); `--no-players` leaves them out. O cycles the overbright
//! factor, L shows the lighting alone, V turns visibility culling off and on.

// A release on Windows opens no console window beside the game's
// (its prints are lost there; development builds keep the console).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod debris;
mod editor;
use rexuiz_assets::dlc;
mod decals;
mod announcer;
mod audio;
mod audio_out;
mod beams;
mod bloom;
mod motionblur;
mod infobar;
mod demo;
mod netgraph;
mod campaign;
mod server;
mod blend;
mod chat;
mod gamedata;
mod gyro;
mod haptics;
mod joycon;
mod update;
mod upscale;
mod zoom;
mod cvars;
mod touch;
mod client;
mod config;
mod csqc;
use rexuiz_assets::entframe;
mod lerp;
mod graphics_help;
mod mapvote;
mod mirror;
mod flags;
mod markers;
mod radar;
mod saves;
mod i18n;
mod music;
mod names;
mod fire;
mod health;
mod hud;
mod movers;
use rexuiz_assets::netchan;
mod nethud;
mod netimpact;
mod netproj;
mod netview;
mod netzapper;
mod overlay;
mod painter;
mod particles;
mod pickups;
mod player;
mod player_sounds;
mod predict;
mod portals;
mod render;
mod scoreboard;
mod serverlist;
mod shell;
mod shots;
mod speakers;
mod triggers;
mod viewmodel;
mod osicons;
mod profile;
mod compositor;
mod gputimes;
mod weapons;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result};
use glam::{Mat4, Vec3};
use std::collections::HashMap;

/// `EF_RESTARTANIM_BIT`: toggled by the server to play an entity's
/// animation again from its start (DarkPlaces' `protocol.h`).
const EF_RESTARTANIM_BIT: u32 = 1 << 20;
/// `EF_FLAME`: the entity burns (the `EF_FLAME` effect, every frame).
const EF_FLAME: u32 = 1024;

use rexuiz_assets::bsp::CONTENTS_SOLID;
use rexuiz_assets::collision::{CONTENTS_BODY, CONTENTS_LAVA, CONTENTS_LIQUID, CONTENTS_PLAYERCLIP, CONTENTS_SLIME, CONTENTS_WATER, SURF_NOIMPACT};
use rexuiz_assets::colormap::{team_colormap, Colormap, DEFAULT_COLORMAP, TEAM_BLUE, TEAM_PINK, TEAM_RED, TEAM_YELLOW};
use rexuiz_assets::{attach, load_animated_model, load_model, AnimatedModel, Map, ModelPart, ShaderLibrary, Vfs};
use winit::event::{DeviceEvent, ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window};

use health::Health;
use player::Player;
use render::{Instance, PlacedModel, Quality, Renderer, Settings};

/// Eye height above a spawn point, in Quake units.
const EYE_HEIGHT: f32 = 40.0;
/// `DEFAULT_VIEWHEIGHT`: the eye height over a server entity's origin
/// when `svc_clientdata` does not send `SU_VIEWHEIGHT`.
const DEFAULT_VIEWHEIGHT: i32 = 22;
/// The server's entities in the mixer: this plus their number.
const NET_SOUNDS: u32 = audio::NET;
/// `--play`: seconds to wait for the join's last sign-on stage. A
/// server that has just loaded a map may spend many seconds on it (the
/// bots' waypoints of a new map) before it answers.
const JOIN_TIMEOUT: f64 = 60.0;
/// Flying speed, in units per second.
const SPEED: f32 = 320.0;
/// Longest physics step, in seconds. Longer frames are split so a slow
/// frame cannot throw the player through a thin wall.
const MAX_STEP: f32 = 1.0 / 125.0;
/// Key speeds from DarkPlacesRM's `cl_forwardspeed`, `cl_backspeed` and
/// `cl_sidespeed` defaults.
/// `g_balance_grapplehook_onground_pullfactor`: a hooked player on the
/// ground is pulled this much harder.
const HOOK_ONGROUND_PULLFACTOR: f32 = 4.0;
const FORWARD_SPEED: f32 = 400.0;
const BACK_SPEED: f32 = 400.0;
const SIDE_SPEED: f32 = 350.0;

#[derive(Clone, Copy)]
struct Camera {
    position: Vec3,
    /// Radians: yaw around Z (0 looks along +X), pitch up positive.
    yaw: f32,
    pitch: f32,
    /// The vertical field of view, radians (`fov`, [`config::Config::fov_y`]).
    fov_y: f32,
}

impl Camera {
    fn forward(&self) -> Vec3 {
        Vec3::new(self.yaw.cos() * self.pitch.cos(), self.yaw.sin() * self.pitch.cos(), self.pitch.sin())
    }

    fn view_proj(&self, aspect: f32) -> Mat4 {
        perspective(self.fov_y, aspect, 4.0, 65536.0) * look_to(self.position, self.forward(), Vec3::Z)
    }

    /// The same view without translation, for the sky box.
    fn sky_view_proj(&self, aspect: f32) -> Mat4 {
        perspective(self.fov_y, aspect, 1.0, 1000.0) * look_to(Vec3::ZERO, self.forward(), Vec3::Z)
    }
}

/// Where a `func_camera` looks from ([`func_camera_view`]).
struct CameraPoint {
    eye: Vec3,
    forward: Vec3,
    up: Vec3,
    /// The brush model (`*N`) of the entity a `misc_follow` makes the
    /// camera's target follow: the camera moves with it, by its origin.
    leader: Option<String>,
}

/// The view of the map's first `func_camera`: its target's origin,
/// looking along its `angles` (plus `mangle`), as `func_camera_transform`
/// (`makevectors`: pitch positive down, then roll). `None` without a
/// camera or its target. DarkPlacesRM's clients get the target's place
/// once (`func_camera_send`); ours also moves it with the brush entity a
/// `misc_follow` ties it to ([`CameraPoint::leader`]), whose map origin
/// is 0, as `misc_follow_init` finds it before the entity moves.
fn func_camera_view(entities: &[rexuiz_assets::entities::Entity]) -> Option<CameraPoint> {
    let vector = |e: &rexuiz_assets::entities::Entity, key: &str| -> Option<Vec3> {
        let v: Vec<f32> = e.get(key)?.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        Some(Vec3::new(*v.first()?, *v.get(1)?, *v.get(2)?))
    };
    let camera = entities.iter().find(|e| e.classname() == "func_camera" && e.get("target").is_some())?;
    let name = camera.get("target")?;
    let target = entities.iter().find(|e| e.get("targetname") == Some(name))?;
    let eye = vector(target, "origin")?;
    let mut angles = vector(target, "angles").or_else(|| target.get("angle").and_then(|a| a.parse().ok()).map(|yaw| Vec3::new(0.0, yaw, 0.0))).unwrap_or(Vec3::ZERO);
    angles += vector(target, "mangle").unwrap_or(Vec3::ZERO) + vector(camera, "mangle").unwrap_or(Vec3::ZERO);
    let (forward, up) = angle_vectors(angles);
    let leader = entities
        .iter()
        .find(|e| e.classname() == "misc_follow" && e.get("target") == Some(name))
        .and_then(|f| f.get("killtarget"))
        .and_then(|k| entities.iter().find(|e| e.get("targetname") == Some(k)))
        .and_then(|e| e.get("model"))
        .filter(|m| m.starts_with('*'))
        .map(str::to_owned);
    Some(CameraPoint { eye, forward, up, leader })
}

/// Quake's `AngleVectors` (pitch, yaw, roll in degrees): forward and up.
fn angle_vectors(angles: Vec3) -> (Vec3, Vec3) {
    let (sp, cp) = angles.x.to_radians().sin_cos();
    let (sy, cy) = angles.y.to_radians().sin_cos();
    let (sr, cr) = angles.z.to_radians().sin_cos();
    let forward = Vec3::new(cp * cy, cp * sy, -sp);
    let up = Vec3::new(cr * sp * cy + sr * sy, cr * sp * sy - sr * cy, cr * cp);
    (forward, up)
}

/// Right-handed view matrix looking along `dir`. Quake is Z up.
fn look_to(eye: Vec3, dir: Vec3, up: Vec3) -> Mat4 {
    let f = dir.normalize();
    let s = f.cross(up).normalize();
    let u = s.cross(f);
    Mat4::from_cols(
        glam::Vec4::new(s.x, u.x, -f.x, 0.0),
        glam::Vec4::new(s.y, u.y, -f.y, 0.0),
        glam::Vec4::new(s.z, u.z, -f.z, 0.0),
        glam::Vec4::new(-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0),
    )
}

/// Right-handed perspective projection with wgpu's 0..1 depth range.
/// `fov_y` is the vertical field of view in radians.
fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fov_y / 2.0).tan();
    Mat4::from_cols(
        glam::Vec4::new(f / aspect, 0.0, 0.0, 0.0),
        glam::Vec4::new(0.0, f, 0.0, 0.0),
        glam::Vec4::new(0.0, 0.0, far / (near - far), -1.0),
        glam::Vec4::new(0.0, 0.0, near * far / (near - far), 0.0),
    )
}

/// The six clipping planes of a view-projection matrix with wgpu's 0..1
/// depth range, as (normal, distance): a point is inside when
/// `normal.dot(p) + distance >= 0` for every plane.
fn frustum_planes(m: Mat4) -> [glam::Vec4; 6] {
    let (r0, r1, r2, r3) = (m.row(0), m.row(1), m.row(2), m.row(3));
    [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r2, r3 - r2]
}

/// Whether a box may be in view: false only when it is entirely behind
/// one plane, tested with the box corner farthest along the plane normal.
fn box_in_frustum(planes: &[glam::Vec4; 6], mins: Vec3, maxs: Vec3) -> bool {
    planes.iter().all(|p| {
        let corner = Vec3::new(
            if p.x >= 0.0 { maxs.x } else { mins.x },
            if p.y >= 0.0 { maxs.y } else { mins.y },
            if p.z >= 0.0 { maxs.z } else { mins.z },
        );
        p.truncate().dot(corner) + p.w >= 0.0
    })
}

fn ivec(v: [i32; 3]) -> Vec3 {
    Vec3::new(v[0] as f32, v[1] as f32, v[2] as f32)
}

/// Where a model copy is, for culling: its visibility cluster and bounds.
#[derive(Clone, Copy)]
struct InstanceBounds {
    cluster: i32,
    mins: Vec3,
    maxs: Vec3,
}

#[derive(Default)]
struct Keys {
    forward: bool,
    back: bool,
    left: bool,
    right: bool,
    up: bool,
    down: bool,
    fast: bool,
}

/// `_cl_playermodel` default in `1vs1/cfg/engine.in`.
const PLAYER_MODEL: &str = "models/player/marine.zym";
/// The weapon players hold: they spawn with the laser and the shotgun
/// (`g_start_weapon_*` in `1vs1/cfg`) and hold the shotgun.
const PLAYER_WEAPON: &str = "shotgun";
/// Shortest gap between two poses of an animated copy that stays in
/// place, in seconds. One that moved or turned is posed every frame: its
/// place is in its vertices, and a skipped frame left it a frame behind
/// (a figure shaking as it jumped, every other frame at 60 fps).
const POSE_INTERVAL: f32 = 1.0 / 60.0;

/// Body animations by framegroup number, from `player_body_animation_setup`
/// in `1vs1/qcsrc/server/player/body.qc`.
mod anim {
    pub const DIE1: usize = 0;
    pub const DIE2: usize = 1;
    pub const DUCKWALK: usize = 4;
    pub const DUCKJUMP: usize = 5;
    pub const DUCKIDLE: usize = 6;
    pub const IDLE: usize = 7;
    pub const JUMP: usize = 8;
    pub const PAIN1: usize = 9;
    pub const PAIN2: usize = 10;
    pub const RUN: usize = 13;
    pub const RUN_BACKWARDS: usize = 14;
    pub const STRAFE_LEFT: usize = 15;
    pub const STRAFE_RIGHT: usize = 16;
    pub const FORWARD_RIGHT: usize = 19;
    pub const FORWARD_LEFT: usize = 20;
    pub const BACK_RIGHT: usize = 21;
    pub const BACK_LEFT: usize = 22;
}

/// The animation `player_body_animation_update` picks: `forward` and
/// `side` are the movement keys (+1 forward or right, -1 back or left).
fn body_animation(on_ground: bool, crouched: bool, forward: f32, side: f32) -> usize {
    let moving = forward != 0.0 || side != 0.0;
    match () {
        _ if !on_ground => if crouched { anim::DUCKJUMP } else { anim::JUMP },
        _ if crouched => if moving { anim::DUCKWALK } else { anim::DUCKIDLE },
        _ if !moving => anim::IDLE,
        _ => match (forward.partial_cmp(&0.0), side.partial_cmp(&0.0)) {
            (Some(std::cmp::Ordering::Greater), Some(std::cmp::Ordering::Equal)) => anim::RUN,
            (Some(std::cmp::Ordering::Less), Some(std::cmp::Ordering::Equal)) => anim::RUN_BACKWARDS,
            (Some(std::cmp::Ordering::Equal), Some(std::cmp::Ordering::Greater)) => anim::STRAFE_RIGHT,
            (Some(std::cmp::Ordering::Equal), Some(std::cmp::Ordering::Less)) => anim::STRAFE_LEFT,
            (Some(std::cmp::Ordering::Greater), Some(std::cmp::Ordering::Greater)) => anim::FORWARD_RIGHT,
            (Some(std::cmp::Ordering::Greater), Some(std::cmp::Ordering::Less)) => anim::FORWARD_LEFT,
            (Some(std::cmp::Ordering::Less), Some(std::cmp::Ordering::Greater)) => anim::BACK_RIGHT,
            (Some(std::cmp::Ordering::Less), Some(std::cmp::Ordering::Less)) => anim::BACK_LEFT,
            _ => anim::RUN,
        },
    }
}

/// One animated player model on screen.
/// `sound_play2` of an announcer line, if one is said: to you alone,
/// heard everywhere, from `at` (the listener).
fn say(sounds: &mut audio::Sounds, at: Vec3, line: Option<&'static str>) {
    if let Some(line) = line {
        sounds.play(audio::WORLD, audio::CHAN_AUTO, line, at, audio::VOL_BASE, audio::ATTN_NONE);
    }
}

/// One weapon model your own figure can hold: name, parts, instance.
type OwnWeapon = (&'static str, Vec<ModelPart>, usize);

/// The weapon copies to hide: your figure's pool copy and the copies of
/// the weapons not in its hand (`held`, an instance).
fn unheld(own_weapons: &[OwnWeapon], pool: Option<usize>, held: Option<usize>) -> impl Iterator<Item = usize> + '_ {
    own_weapons.iter().map(|w| w.2).chain(pool).filter(move |i| Some(*i) != held)
}

struct Figure {
    /// Index in the renderer's instance order.
    instance: usize,
    /// The weapon in its hand from [`App::own_weapons`], if not the
    /// shared one (your own figure only).
    held: Option<usize>,
    /// The weapon in its hand, in the same order.
    weapon_instance: Option<usize>,
    origin: Vec3,
    /// Degrees.
    yaw: f32,
    scene: usize,
    /// Animation clock when `scene` started, in seconds.
    started: f32,
    /// Clock of the last pose sent, if any, and where it stood then
    /// (origin and yaw, baked into the vertices).
    posed: Option<(f32, Vec3, f32)>,
    /// Its solid box in `map.collision`, if it has one.
    solid: Option<usize>,
    /// Clock until which a pain animation plays (`pain_finished`).
    pain_until: f32,
    /// Its box must follow its life: a corpse's or a standing player's.
    box_changed: bool,
    /// Its movement, with the player physics and no input: shots push it
    /// (`damageforcescale`), then it falls and slides to a stop.
    body: Player,
    /// Where it stands at the start and comes back after dying.
    home: Vec3,
    /// Not drawn nor hit: a corpse slot not in use, or gibbed.
    hidden: bool,
    /// For a standing player, the figure that plays its corpse after it
    /// respawns (`player_body_detach`); `None` for corpses and yourself.
    corpse: Option<usize>,
    /// A detached corpse: falls with `MOVETYPE_TOSS`, never respawns.
    is_corpse: bool,
}

impl Figure {
    /// `player_damage`'s death: die1 or die2 at random, and the corpse's
    /// box drops to 5 units.
    fn start_dying(&mut self, clock: f32, coin: bool) {
        self.scene = if coin { anim::DIE1 } else { anim::DIE2 };
        self.started = clock;
        self.posed = None;
        self.box_changed = true;
    }

    /// Instances to hide while [`Figure::hidden`].
    fn instances(&self) -> impl Iterator<Item = usize> {
        std::iter::once(self.instance).chain(self.weapon_instance)
    }
}

/// The top of a dead player's box (`player_damage` sets its `maxs_z` to 5).
const CORPSE_MAXS: Vec3 = Vec3::new(player::STAND_MAXS.x, player::STAND_MAXS.y, 5.0);

/// Where unused solid boxes go, out of every map.
const BOX_AWAY: [f32; 3] = [1e6; 3];

/// Progress of a `--benchmark` run.
struct Benchmark {
    frame: u32,
    round_start: Instant,
    rounds_left: u32,
}

/// Frames per round, as in `CL_TimeRefresh_f`.
const BENCHMARK_FRAMES: u32 = 128;

struct App {
    map: Map,
    /// The player model, if it loaded, and the weapon it holds.
    player_model: Option<AnimatedModel>,
    player_weapon: Option<(Vec<ModelPart>, usize)>,
    /// A copy of each weapon your own figure can hold, shown in its hand
    /// in third person: (weapon, parts, instance).
    own_weapons: Vec<OwnWeapon>,
    /// The copy your figure holds in the shared pool, hidden while one of
    /// [`App::own_weapons`] is in hand.
    own_pool_weapon: Option<usize>,
    figures: Vec<Figure>,
    /// Your own figure in `figures`, shown in third person.
    own_figure: Option<usize>,
    /// The map's `func_camera` view, found at the first frame: eye,
    /// forward and up ([`func_camera_view`]).
    camera_point: std::cell::OnceCell<Option<CameraPoint>>,
    /// The surfaces that reflect, when reflections are drawn.
    mirrors: mirror::Mirrors,
    /// The view on its way to what changed in the map: from, to (place,
    /// yaw, pitch), and how far along (0 to 1).
    camera_flight: Option<((Vec3, f32, f32), (Vec3, f32, f32), f32)>,
    /// Realtime mode's map editor, on a map opened from its `.map`.
    editor: Option<editor::Editor>,
    third_person: bool,
    quality: Quality,
    /// Bounds of every model copy, in the renderer's instance order.
    instance_bounds: Vec<InstanceBounds>,
    benchmark: Option<Benchmark>,
    models: Vec<PlacedModel>,
    /// Copies of the laser shot and rocket models, for those that loaded.
    shots: Vec<(weapons::ImpactKind, shots::Shots)>,
    /// Your Port-O-Launch balls and portals, and their settings.
    portals: portals::Portals,
    portal_params: portals::Params,
    /// Copies of `models/portal.md3` for each skin: the skin, its vertices
    /// and the first copy's number.
    portal_copies: Vec<(usize, Vec<Vec<rexuiz_assets::bsp::Vertex>>, usize)>,
    /// Gibs and casings, and copies of each of their models: the model,
    /// its vertices and the first copy's number.
    debris: debris::Debris,
    debris_copies: Vec<(debris::Model, Vec<Vec<rexuiz_assets::bsp::Vertex>>, usize)>,
    /// Your body has come apart (`gibbed` seen), until you respawn.
    own_gibbed: bool,
    /// Impact particles and the model copies that draw them (additive,
    /// then alpha blended), if the particle font loaded.
    particles: Option<(particles::Particles, [usize; 3])>,
    /// A copy for each beam texture and blend, by [`BEAM_TEXTURES`].
    beam_copies: Vec<(&'static str, beams::Blend, usize)>,
    /// The flags on the players' backs ([`flags`]) and their copy.
    back_flags: Option<(flags::Atlas, usize)>,
    /// Each weapon's first-person models and their copies: the hand's
    /// and the gun's.
    view_weapons: Vec<(viewmodel::WeaponModel, usize, Option<usize>)>,
    /// More copies of [`App::view_weapons`], in its order, on a server:
    /// [`EXTRA_HANDS`] each, for akimbo's second weapon (left) and the
    /// third the strength powerup adds (`g_powerup_strength_akimbo`,
    /// centred).
    left_weapons: Vec<Vec<(usize, Option<usize>)>>,
    /// The particle quads sent last frame, per blend ([`place_particles`]).
    particles_sent: [usize; 3],
    /// When the server's model copies last grew ([`App::grow_net_models`]),
    /// on the clock of `started`.
    grown_at: f32,
    /// On a server, the aura copy of each first-person weapon copy (hand
    /// or gun, [`App::view_weapons`] and [`App::left_weapons`]), by the
    /// weapon copy's instance: your own aura around the weapon in hand.
    view_auras: HashMap<usize, usize>,
    /// The parts of the first-person weapons' copies with colour masks
    /// (`_shirt`, `_pants`). They wear the colours of the player in view,
    /// as the game's view models do (`colormap` of `viewmodelforclient`).
    view_masks: Vec<ViewMask>,
    /// The players' colours (`gfx/colormap_palette.lmp`), for them.
    view_palette: Option<rexuiz_assets::colormap::Colormap>,
    /// The colours the weapons should wear (shirt × 16 + pants).
    view_colors: u8,
    /// One copy of each flash model in each of its frames: the kind, the
    /// frame, the copy and its parts.
    flash_copies: Vec<(weapons::FlashModel, usize, usize, Vec<ModelPart>)>,
    /// The last flash at the barrel: its kind, the clock of its shot and
    /// its turn about the barrel, degrees.
    muzzle_flash: Option<(weapons::FlashModel, f32, f32)>,
    gun_bob: viewmodel::GunBob,
    /// `REXUIZ_FRAME_PROFILE`: the frame's parts timed ([`profile`]).
    profile: profile::Profile,
    /// On a server, each view weapon entity's animation: its frame (the
    /// scene, `anim_set`), its `EF_RESTARTANIM_BIT` and the clock when
    /// either last changed, which starts the scene again.
    view_anims: HashMap<u32, (u32, bool, f32)>,
    /// Varies the rope's texture offset every frame (`random()`).
    beam_seed: u32,
    /// The zapper's lightning on screen: from, to and its fading alpha
    /// (`zapper_lightning_arc_draw`).
    arcs: Vec<(Vec3, Vec3, f32, &'static str)>,
    /// Scorch marks and the model copy that draws them.
    decals: Option<(decals::Decals, usize)>,
    /// Light flashes of explosions and impacts.
    flashes: Vec<particles::Flash>,
    culling: bool,
    /// Whether the last uploaded face set was culled; skips re-uploading
    /// everything each frame while culling is off.
    culled_last_frame: Option<bool>,
    renderer: Option<Renderer>,
    window: Option<Arc<Window>>,
    camera: Camera,
    /// The walking player, or `None` while flying.
    player: Option<Player>,
    physics: player::Params,
    health: Health,
    health_params: health::Params,
    arsenal: weapons::Arsenal,
    weapon_params: weapons::Params,
    /// Primary and secondary fire held.
    fire: (bool, bool),
    /// `+zoom` held, the view's zoom ([`zoom`]), and whether the Nex's
    /// secondary zooms it now (the server is then told `+button4`, the
    /// zoom button, as `CSQC_UpdateView` does).
    zoom_held: bool,
    zoom: zoom::Zoom,
    nex_zooming: bool,
    /// Bound commands for the shell's console ([`App::take_console_requests`]).
    console_requests: Vec<String>,
    /// State of [`coin`].
    rng: u32,
    /// Health of each standing player, in `figures` order.
    figure_health: Vec<Health>,
    /// What burns on you and on each standing player (`fire.qc`).
    player_fire: fire::Fire,
    figure_fire: Vec<fire::Fire>,
    items: pickups::Items,
    inventory: pickups::Inventory,
    /// Seconds left of the last ladder touch (`ladder_time - time`).
    ladder_time: f32,
    triggers: triggers::Triggers,
    movers: movers::Movers,
    /// Last transform sent to the renderer for each mover.
    mover_placed: Vec<Option<(Vec3, glam::Mat3)>>,
    keys: Keys,
    settings: Settings,
    /// The saved settings ([`config`]): the binds, the view and the mouse.
    config: config::Config,
    /// The chat and notify lines ([`chat`]).
    chat: chat::Chat,
    /// The map's textures not found and the first error, if any: shown in
    /// the game menu for as long as the map lasts.
    texture_report: Option<String>,
    /// The centred messages ([`chat::Center`]).
    center: chat::Center,
    /// The low ammunition tag to show under the crosshair, and until
    /// when each centred warning shows (`sbar_ammo_low_draw_last1`, 2).
    ammo_warning: Option<hud::AmmoWarning>,
    ammo_warned_until: HashMap<hud::AmmoWarning, f32>,
    /// `messagemode` (false) or `messagemode2` (true) asked for the chat
    /// line, until the menus open it.
    chat_request: Option<bool>,
    /// N in the map editor: open or close its panel (the shell's).
    editor_panel_request: bool,
    captured: bool,
    last_frame: Instant,
    /// Start of the animation clock.
    started: Instant,
    fps_window: (Instant, u32),
    /// The sound output and the sounds loaded.
    sounds: audio::Sounds,
    /// The HUD's pictures, decoded, until the renderer takes them.
    hud_pictures: Vec<(String, rexuiz_assets::image::Image)>,
    /// The pictures looked for once the game had started (the flags),
    /// found or not: each is read at most once.
    late_pictures: std::collections::HashSet<String>,
    /// The touch controls' layout (`dptouchscreen.cfg`), empty when they
    /// are off ([`config::Config::touch_enabled`]).
    touch_areas: Vec<touch::Area>,
    /// The touch controls' fingers and held areas.
    touch: touch::Touch,
    /// The last frame of the touch controls: its moves (forward, side,
    /// units a second) and icons.
    touch_moves: glam::Vec2,
    touch_pics: Vec<hud::Pic>,
    /// The view's tint: damage, liquids, powerups (`gl_polyblend`).
    blend: blend::ViewBlend,
    /// Offline, the armour and health of the last frame: what they lost
    /// since is a hit, felt as a server's `svc_damage` reports it online.
    felt: (f32, f32),
    /// The motion and damage blur's state, and when it last ran.
    motion_blur: (motionblur::MotionBlur, Instant),
    /// `showfps`'s counter.
    fps: infobar::FpsCounter,
    /// The accelerometer: the last speed seen (`cl_showacceleration_z`
    /// chooses 3D or horizontal), when, and the acceleration it gave
    /// (units/s²), kept until the speed changes again as the game's is
    /// for a physics frame, or 0.1 s at most.
    acceleration: (f32, f32, f32),
    /// When the weapon bar was last shown (`sbar_weapons_time`), on the
    /// clock of `started`.
    weapon_list_at: f32,
    /// The map's `target_speaker`s.
    speakers: Vec<speakers::Speaker>,
    /// `weaponcomplainindex`: which of a slot's weapons a key complains
    /// about next.
    complain_index: u32,
    /// The announcer's state for you.
    announcer: announcer::Announcer,
    /// Everyone's frags: you first, then the standing figures in order.
    scores: scoreboard::Scores,
    scoreboard: scoreboard::Scoreboard,
    score_font: scoreboard::Font,
    /// The waypoint sprites' frame counts by name
    /// ([`markers::frame_counts`]).
    sprite_frames: std::collections::HashMap<String, u32>,
    /// The `radar` command's big team radar is up ([`radar`]).
    pub radar_shown: bool,
    /// The server's radio ([`music::Radio`]).
    radio: music::Radio,
    /// The map's overview picture for the radar, if it has one.
    minimap: Option<String>,
    /// Tab held (`+showscores`).
    show_scores: bool,
    /// Your death was counted (`score_give_frag` once per death).
    death_scored: bool,
    map_short_name: String,
    map_description: String,
    /// The player model's voice, its movement sounds and their settings.
    voices: player_sounds::Voices,
    move_sounds: player_sounds::MoveSounds,
    move_sound_settings: player_sounds::Settings,
    /// The game joined with `--play`: the connection and the copies of
    /// the server's models.
    net: Option<NetPlay>,
}

/// What the map editor shows over the game ([`App::editor_view`]): edges
/// on the screen from -1 to 1, y up.
pub struct EditorView {
    /// The selection's, those of a brush's aimed side marked.
    pub edges: Vec<([f32; 2], [f32; 2], bool)>,
    /// What the selection is.
    pub selected: Option<String>,
    /// What the crosshair is on, when not the selection: what a click
    /// selects.
    pub hover_edges: Vec<([f32; 2], [f32; 2], bool)>,
    pub hover: Option<String>,
    /// Changes not saved into the `.map` yet.
    pub dirty: bool,
    /// The keys of the selection's entity, but its class.
    pub keys: Vec<(String, String)>,
}

/// The map's file changed on disk, for the map editor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EditorFile {
    /// What it wrote or read: nothing to do.
    Ours,
    /// Changed elsewhere while it has unsaved changes: kept as it is.
    Conflict,
    /// Changed elsewhere: load it.
    Other,
}

/// The command line's choices for every game of the run.
#[derive(Clone)]
struct Options {
    /// `--screenshots`: when to take some, in seconds of play, first last.
    screenshots: Vec<f32>,
    /// `--fullscreen`: open the window borderless on the whole screen.
    fullscreen: bool,
    /// The saved settings ([`config`]), which the menus change.
    config: config::Config,
    /// Particle effects (impacts, trails, muzzle flashes); `--no-particles`
    /// leaves them out. On by default.
    particles: bool,
    /// Scorch marks on the walls; `--no-decals` leaves them out. On by
    /// default.
    decals: bool,
    /// The game data folders, in mounting order.
    dirs: Vec<PathBuf>,
    /// `--dlc`: the folder of the weapons' DLCs for a local map.
    dlc_dir: Option<PathBuf>,
    rm: bool,
    move_sound_settings: player_sounds::Settings,
    physics: player::Params,
    vsync: bool,
    culling: bool,
    camera_start: Option<[f32; 5]>,
    benchmark: bool,
    quality: Quality,
    show_players: bool,
    laser_trace: f32,
    player_model_path: String,
    weapon_name: String,
    /// The multisample counts the GPU offers ([`render::Gpu::multisample`]),
    /// known once the window opens.
    multisample: Vec<u32>,
    /// The GPU and graphics API in use (`render::Gpu::adapter_name`),
    /// for the Graphics menu.
    adapter: String,
}

/// What the window opens on.
enum Start {
    /// The main menu.
    Menu,
    /// A local map (`MAP`).
    Map(String),
    /// A server (`--play`).
    Join(std::net::SocketAddr),
    /// A game hosted on this computer on a map (`--host`), as the
    /// Create tab starts it.
    Host(String),
    /// A demo, by its name.
    Demo(String),
    /// A demo file played in the window (`--playdemo`, or `--timedemo`
    /// when the flag is true) without `--no-window`.
    DemoFile(PathBuf, bool),
}

/// A game on a server: the view follows your entity there and the
/// server's entities are drawn in place of the map's own.
struct NetPlay {
    connection: client::Connection,
    /// The server's particle effects by number ([`particles::effect_names`]).
    effect_names: Vec<String>,
    /// The session's [`client::Session::levels`] the game was built at:
    /// another means the server changed map.
    level: u32,
    models: netview::NetModels,
    /// Buttons held other than the movement keys and the mouse's fire
    /// buttons: hook, use, zoom ([`client::buttons`]).
    held: u32,
    /// The weapon bits and the weapon switched to when last seen, and
    /// the clock then (`sbar_weapons_time`, for the weapon bar's fade).
    weapons_seen: (i32, i32, i32, f32),
    /// When `pings` was last sent (`sbar_lastpingstime`), on the client's
    /// clock.
    pinged: f32,
    /// For the frame profile: the last input finished and where it put
    /// the eyes, to see how far the server's answer moves them.
    foreseen: Option<(u32, u32, Vec3)>,
}

/// The buttons of an input packet: `+attack`, `+attack2`, `+jump`,
/// `+crouch` and the other `held` bits (`+zoom`, `+hook`, `+use`).
fn net_buttons(keys: &Keys, fire: (bool, bool), held: u32) -> u32 {
    let bit = |on: bool, b: u32| if on { b } else { 0 };
    held | bit(fire.0, client::buttons::ATTACK)
        | bit(fire.1, client::buttons::ATTACK2)
        | bit(keys.up, client::buttons::JUMP)
        | bit(keys.down, client::buttons::CROUCH)
}

/// How far your aura stands out of the weapon in hand, in units: thin,
/// as the weapon is a few units from the eye.
const VIEW_AURA_INFLATE: f32 = 0.6;

/// Where a copy stands as built: its cluster and bounds (a spinning one
/// as wide as it turns), until it is placed.
fn instance_bounds_of(map: &Map, instance: &Instance) -> InstanceBounds {
    let origin = Vec3::from(instance.origin);
    let points = instance.parts.iter().flatten().map(|v| Vec3::from(v.position));
    let (mut mins, mut maxs) = points.fold((origin, origin), |(lo, hi), p| (lo.min(p), hi.max(p)));
    if instance.spins {
        let radius = (mins - origin).truncate().abs().max((maxs - origin).truncate().abs()).length();
        mins = Vec3::new(origin.x - radius, origin.y - radius, mins.z);
        maxs = Vec3::new(origin.x + radius, origin.y + radius, maxs.z);
    }
    InstanceBounds { cluster: map.bsp.cluster_at(instance.origin), mins, maxs }
}

/// The least time between two growths of the server's model copies
/// ([`App::grow_net_models`]), seconds: each builds the renderer again.
const GROW_INTERVAL: f32 = 5.0;

/// Hide every first-person weapon copy but the posed ones, which take
/// their vertices.
fn show_view_weapon(
    copies: &[(viewmodel::WeaponModel, usize, Option<usize>)],
    left: &[Vec<(usize, Option<usize>)>],
    flashes: &[(weapons::FlashModel, usize, usize, Vec<ModelPart>)],
    auras: &HashMap<usize, usize>,
    posed: &[(usize, Vec<Vec<rexuiz_assets::bsp::Vertex>>)],
    renderer: &mut Renderer,
    visible: &mut [bool],
) {
    for aura in auras.values() {
        visible[*aura] = false;
    }
    for (hand, gun) in copies.iter().map(|(_, h, g)| (h, g)).chain(left.iter().flatten().map(|(h, g)| (h, g))) {
        for i in std::iter::once(*hand).chain(*gun) {
            visible[i] = false;
        }
    }
    for flash in flashes {
        visible[flash.2] = false;
    }
    for (instance, parts) in posed {
        renderer.update_instance(*instance, parts);
        visible[*instance] = true;
    }
}

/// The third-person camera (`chase_active`): 120 units behind `eye`
/// along `forward` and 10 up, stopped by walls like a small box (`trace`
/// from `eye`), for local and server games alike.
fn chase_camera(eye: Vec3, forward: Vec3, trace: &dyn Fn(Vec3, Vec3, Vec3, Vec3) -> rexuiz_assets::collision::Trace) -> Vec3 {
    let back = eye - forward * 120.0 + Vec3::Z * 10.0;
    let small = Vec3::splat(4.0);
    Vec3::from(trace(eye, back, -small, small).end)
}

/// A part of a first-person weapon copy with colour masks.
struct ViewMask {
    /// The renderer's model and its part.
    model: usize,
    part: usize,
    /// The copy's instance, as [`App::pose_view_weapon`] names it.
    instance: usize,
    /// The part's own image and its masks.
    image: rexuiz_assets::image::Image,
    shirt: Option<rexuiz_assets::image::Image>,
    /// The light it gives off.
    glow: Option<rexuiz_assets::image::Image>,
    pants: Option<rexuiz_assets::image::Image>,
    /// The colours it wears (shirt × 16 + pants), `None` for its own.
    worn: Option<u8>,
}

/// Paint the first-person weapons in view (`shown`, from
/// [`App::pose_view_weapon`]) in `colors`, those not wearing them yet.
/// Only the copies shown: painting all of them (21 weapons, three copies
/// each on a server) is over a second's work at each colour change. A copy
/// shown later is painted then, in the background ([`painter`]).
fn recolor_view_weapons(
    masks: &mut [ViewMask],
    palette: Option<&rexuiz_assets::colormap::Colormap>,
    colors: u8,
    shown: &[(usize, Vec<Vec<rexuiz_assets::bsp::Vertex>>)],
    renderer: &mut Renderer,
) {
    let Some(palette) = palette else { return };
    let (shirt, pants) = palette.colors(colors);
    for m in masks.iter_mut().filter(|m| m.worn != Some(colors) && shown.iter().any(|(i, _)| *i == m.instance)) {
        let paint = painter::Paint { base: m.image.clone(), shirt: m.shirt.clone(), pants: m.pants.clone(), colors: Some((shirt, pants)), glow: m.glow.clone() };
        renderer.paint_part(m.model, m.part, &paint);
        m.worn = Some(colors);
    }
}

/// The weapons in view besides the first, at most: akimbo's second and
/// the strength powerup's third (`akimbo_active` 2 and 3).
const EXTRA_HANDS: usize = 2;

/// The `description` line of the map's `.mapinfo`, if any.
fn map_description(vfs: &Vfs, map_name: &str) -> String {
    let stem = map_name.trim_end_matches(".bsp");
    let path = if stem.starts_with("maps/") { format!("{stem}.mapinfo") } else { format!("maps/{stem}.mapinfo") };
    let Some(data) = vfs.read(&path) else { return String::new() };
    String::from_utf8_lossy(&data)
        .lines()
        .find_map(|l| l.strip_prefix("description ").map(|d| d.trim().to_string()))
        .unwrap_or_default()
}

/// The weapons whose first-person models are loaded, when they exist.
const VIEW_WEAPONS: [&str; 21] = [
    "laser", "shotgun", "uzi", "grenadelauncher", "electro", "crylink", "nex", "hagar", "rocketlauncher", "porto", "minstanex", "hook", "hlac", "tuba",
    "campingrifle", "fireball", "supershotgun", "zapper", "chainsaw", "flak", "pryaxe",
];

impl App {
    /// The weapon in hand in first person, alive (`r_drawviewmodel 1`),
    /// posed at the eye with the gun bob: its copies and their vertices.
    /// On a server, the weapon is the server's (`STAT_SWITCHWEAPON`, of
    /// the player viewed), in its idle pose, shown while playing alive or
    /// following a live player; not while observing.
    /// Where the camera is, as `--camera` takes it: x, y, z, then yaw and
    /// pitch in degrees.
    fn camera_view(&self) -> [f32; 5] {
        let p = self.camera.position;
        [p.x, p.y, p.z, self.camera.yaw.to_degrees(), self.camera.pitch.to_degrees()]
    }

    fn pose_view_weapon(&mut self, clock: f32) -> Vec<(usize, Vec<Vec<rexuiz_assets::bsp::Vertex>>)> {
        let mut view = self.arsenal.view();
        // On a server, the weapons in hand: its view models
        // (`viewmodelforclient`, `RENDER_VIEWMODEL`) not attached to
        // another, each where the server puts it in view space (forward,
        // left, up) and turned by its angles: `weapon_model_think` lowers
        // it while switching (pitch `-90 f f`) and swings the melee weapon
        // (`weapon_morph*`). A second one is the left hand of a pair of
        // the same weapon (`akimbo_weapon_frame`: its `view_ofs` mirrored).
        let mut hands: Vec<(Vec3, [f32; 3], Option<(weapons::ViewScene, f32)>)> = Vec::new();
        // Your own aura around it, on a server.
        let mut look = None;
        let (on_ground, speed) = match (&self.player, &self.net) {
            (_, Some(net)) => {
                let s = &net.connection.joined.session;
                let mut origins: Vec<(u32, Vec3, [f32; 3])> = s
                    .state
                    .entities
                    .iter()
                    .filter(|(_, e)| e.active && e.model != 0 && e.tag_entity == 0 && e.flags & netview::RENDER_VIEWMODEL != 0)
                    .map(|(n, e)| (*n, Vec3::from(e.origin), e.angles))
                    .collect();
                // Each one's scene: `anim_set` puts it in `frame` (fire 1,
                // fire 2, idle, reload: the scenes' order) and toggles
                // `EF_RESTARTANIM_BIT` to play the same one again; either
                // change starts it, as DarkPlaces' client does.
                let mut scenes = HashMap::new();
                for (n, _, _) in &origins {
                    let e = &s.state.entities[n];
                    let restart = e.effects & EF_RESTARTANIM_BIT != 0;
                    let anim = self.view_anims.entry(*n).or_insert((e.frame, restart, clock));
                    if anim.0 != e.frame || anim.1 != restart {
                        *anim = (e.frame, restart, clock);
                    }
                    let scene = match e.frame {
                        0 => weapons::ViewScene::Fire1,
                        1 => weapons::ViewScene::Fire2,
                        3 => weapons::ViewScene::Reload,
                        _ => weapons::ViewScene::Idle,
                    };
                    scenes.insert(*n, (scene, clock - anim.2));
                }
                self.view_anims.retain(|n, _| scenes.contains_key(n));
                // Right (negative left) first, then the centre and the
                // left: akimbo's pair, and the strength's third.
                origins.sort_by(|a, b| a.1.y.total_cmp(&b.1.y).then(a.0.cmp(&b.0)));
                // The colours of the player in view, as the weapon's
                // entity has them (`CL_UpdateNetworkEntity`): its own
                // with `RENDER_COLORMAPPED`, else its player slot's.
                if let Some(e) = origins.first().and_then(|(n, _, _)| s.state.entities.get(n)) {
                    let colors = if e.flags & netview::RENDER_COLORMAPPED != 0 {
                        Some((e.colormap & 255) as u8)
                    } else {
                        usize::try_from(e.colormap).ok().filter(|&c| c > 0).and_then(|c| s.scores.get(c - 1)).map(|p| p.colors)
                    };
                    if let Some(c) = colors {
                        self.view_colors = c;
                    }
                }
                hands = origins.iter().take(1 + EXTRA_HANDS).map(|(n, o, a)| (*o, *a, scenes.get(n).copied())).collect();
                let n = nethud::status(&s.stats.0, &s.weapon_list, s.state.clock.time as f32);
                let shown = matches!(nethud::view_mode(&s.stats.0, s.own_entity), nethud::ViewMode::Playing | nethud::ViewMode::Following(_));
                // In a vehicle the view is its chase camera: no gun.
                if !shown || n.health <= 0.0 || n.current.is_empty() || self.third_person || s.physics.vehicle.is_some() {
                    return Vec::new();
                }
                view.weapon = n.current;
                // Your aura, as others see it ([`netview::auras`]): from the
                // weapon's effects (`weapon_model_think` copies the
                // body's `EF_RED` and `EF_BLUE`).
                let effects = origins.first().and_then(|(n, _, _)| s.state.entities.get(n)).map_or(0, |e| e.effects);
                look = if powerup_glow(&self.config, s) { netview::auras(effects).first().copied() } else { None };
                let speed = s.client_data.map_or(0.0, |d| Vec3::from(d.velocity).truncate().length());
                (true, speed)
            }
            (Some(player), None) => {
                // Single player: your own colours.
                self.view_colors = (self.config.color & 255) as u8;
                if self.third_person || self.health.is_dead() {
                    return Vec::new();
                }
                (player.on_ground, player.velocity.truncate().length())
            }
            (None, None) => return Vec::new(),
        };
        let Some(index) = self.view_weapons.iter().position(|(m, _, _)| m.name == view.weapon) else { return Vec::new() };
        let (model, hand, gun) = &self.view_weapons[index];
        let forward = self.camera.forward();
        let [_, left, up] = viewmodel::view_axes(forward);
        let eye = self.camera.position;
        let bob = self.gun_bob.offset(clock, on_ground, speed, -left, up);
        let axes = viewmodel::model_axes(forward, view.lowered);
        // Each hand in its own scene on a server (akimbo's fire in turn).
        let pose = |scene: Option<(weapons::ViewScene, f32)>| match scene {
            Some((scene, seconds)) => model.pose(&weapons::WeaponView { scene, seconds, ..view.clone() }),
            None => model.pose(&view),
        };
        let (hand_parts, gun_parts) = pose(hands.first().and_then(|h| h.2));
        // The server's view models: each hand at its offset, turned by
        // its angles (which carry the lowering, so the local one is not
        // added).
        let at = |o: Vec3| eye + bob + forward * o.x + left * o.y + up * o.z;
        let turned = |angles: [f32; 3]| {
            let view_axes = viewmodel::view_axes(forward);
            netview::axes(angles).map(|a| view_axes[0] * a[0] + view_axes[1] * a[1] + view_axes[2] * a[2])
        };
        let (right_at, right_axes) = hands.first().map_or((eye + bob, axes), |&(o, a, _)| (at(o), turned(a)));
        let mut posed = vec![(*hand, viewmodel::place(&self.map, &hand_parts, right_at, right_axes, eye))];
        if let Some(gun) = gun {
            posed.push((*gun, viewmodel::place(&self.map, &gun_parts, right_at, right_axes, eye)));
        }
        let extra = self.left_weapons.get(index).map_or(&[][..], Vec::as_slice);
        for (&(o, a, scene), (extra_hand, extra_gun)) in hands.iter().skip(1).zip(extra) {
            let (hand_parts, gun_parts) = pose(scene);
            posed.push((*extra_hand, viewmodel::place(&self.map, &hand_parts, at(o), turned(a), eye)));
            if let Some(g) = extra_gun {
                posed.push((*g, viewmodel::place(&self.map, &gun_parts, at(o), turned(a), eye)));
            }
        }
        // Your aura around each piece, thin this close to the eye.
        if let Some(look) = look {
            let auras: Vec<_> = posed
                .iter()
                .filter_map(|(copy, parts)| {
                    let aura = *self.view_auras.get(copy)?;
                    let (lo, hi) = parts.iter().flatten().fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(lo, hi), v| {
                        (lo.min(Vec3::from(v.position)), hi.max(Vec3::from(v.position)))
                    });
                    Some((aura, netview::aura(parts, look, (lo + hi) / 2.0, VIEW_AURA_INFLATE)))
                })
                .collect();
            posed.extend(auras);
        }
        // `weapon_attach_to_shotorg`: the flash on the `shot` bone, 5 units
        // out along it and turned about it, full bright.
        if let Some((kind, shot_at, roll)) = self.muzzle_flash
            && let Some((frame, alpha)) = kind.at(clock - shot_at)
            && let Some((_, _, copy, parts)) = self.flash_copies.iter().find(|c| c.0 == kind && c.1 == frame)
            && let Some(bone) = model.hand.skeleton.bone("shot").or_else(|| model.hand.skeleton.bone("tag_shot"))
        {
            let (_, bones) = model.hand.pose_with_bones(view.scene as usize, view.seconds);
            let b = bones[bone];
            let turn = glam::Mat3::from_cols(Vec3::new(b[0], b[4], b[8]), Vec3::new(b[1], b[5], b[9]), Vec3::new(b[2], b[6], b[10]));
            let m = turn * glam::Mat3::from_rotation_x(roll.to_radians());
            let t = Vec3::new(b[3], b[7], b[11]) + turn * Vec3::new(5.0, 0.0, 0.0);
            let rows = [m.row(0), m.row(1), m.row(2)];
            let at: [f32; 12] = std::array::from_fn(|i| if i % 4 == 3 { t[i / 4] } else { rows[i / 4][i % 4] });
            let mut placed = viewmodel::place(&self.map, &rexuiz_assets::attach(parts, &at), eye + bob, axes, eye);
            let c = (alpha.clamp(0.0, 1.0) * 255.0) as u8;
            for v in placed.iter_mut().flatten() {
                v.color = [c, c, c, 255];
            }
            posed.push((*copy, placed));
        }
        posed
    }

    /// The HUD at `time` on the clock of `started`, when playing.
    /// The view's tint over the whole screen, under the HUD
    /// (`V_CalcViewBlend`, see [`blend`]); `None` when clear.
    fn view_tint(&self, console_width: f32) -> Option<hud::Pic> {
        let contents = self.map.collision.point_contents(self.camera.position.into());
        let liquid = if contents & CONTENTS_LAVA != 0 {
            blend::Liquid::Lava
        } else if contents & CONTENTS_SLIME != 0 {
            blend::Liquid::Slime
        } else if contents & CONTENTS_WATER != 0 {
            blend::Liquid::Water
        } else {
            blend::Liquid::None
        };
        let items = self.net.as_ref().map_or(0, |n| n.connection.joined.session.stats.0[nethud::ITEMS]);
        let (color, alpha) = self.blend.color(liquid, items, self.config.game_number("gl_polyblend", 1.0));
        (alpha > 0.0).then(|| hud::Pic {
            name: hud::FILL.into(),
            pos: glam::Vec2::ZERO,
            size: glam::Vec2::new(console_width, hud::CONSOLE_HEIGHT),
            color,
            alpha,
            additive: false,
            region: hud::Region::Whole,
        })
    }

    fn hud(&mut self, time: f32, console_width: f32) -> Vec<hud::Pic> {
        if self.net.is_some() {
            return self.net_hud(console_width);
        }
        if self.player.is_none() {
            return Vec::new();
        }
        // `sbar_scoreboard_draw` under the HUD, while Tab is held or dead
        // (`cl_deathscoreboard 1`). The crosshair stays with the scores
        // (`view_crosshair` goes only for observers and hidden scores),
        // not when dead.
        let mut pics = Vec::new();
        let scores_shown = self.show_scores || self.health.is_dead();
        let (backgrounds, hidden) = self.hud_backgrounds();
        let score_background = self.score_background();
        if scores_shown {
            let pictures = &self.hud_pictures;
            let size = |n: &str| pictures.iter().find(|(p, _)| p == n).map(|(_, i)| glam::Vec2::new(i.width as f32, i.height as f32));
            let view = scoreboard::View {
                font: &self.score_font,
                picture_size: &size,
                map: &self.map_short_name,
                description: &self.map_description,
                width: console_width,
                time,
                background: score_background.0,
                background_team: score_background.1,
            };
            pics = self.scoreboard.draw(&self.scores, &view);
        }
        let crosshair = crosshair(&self.config, &self.hud_pictures, &self.arsenal.current);
        let inv = &self.inventory;
        let current = self.arsenal.wanted();
        let clip = match self.arsenal.current.as_str() {
            "campingrifle" => Some(self.arsenal.rifle_magazine().0),
            "flak" => Some(self.arsenal.flak_magazine().0),
            _ => None,
        };
        let status = hud::Status {
            health: self.health.health,
            armor: self.health.armor,
            ammo: [pickups::Ammo::Shells, pickups::Ammo::Nails, pickups::Ammo::Rockets, pickups::Ammo::Cells].map(|a| inv.ammo(a)),
            ammo_type: pickups::weapon_ammo(current).map(|a| a as usize),
            clip,
            weapons: &inv.weapons,
            current,
            since_weapon_list: time - self.weapon_list_at,
            powerups: &inv.powerups,
            fuel: inv.jetpack.then(|| inv.ammo(pickups::Ammo::Fuel)),
            timer: hud::Timer::elapsed(time),
            crosshair: crosshair.filter(|_| !self.health.is_dead()),
            backgrounds,
            hidden,            ammo_low: None,
            ammo_warning: None,
        };
        pics.extend(hud::draw(&status, console_width));
        pics
    }

    /// The HUD on a server, from its stats ([`nethud`]), on the client's
    /// clock, under the scoreboard while Tab is held or dead
    /// (`cl_deathscoreboard 1`); only the scoreboard while dead or
    /// observing (health 0), as `sbar_draw`. Not yet: the timer while
    /// dead and the HUD's other panels.
    /// `sbar_draw` for a server: the scoreboard while Tab is held (or
    /// dead, `cl_deathscoreboard 1`), only it on the map vote screen
    /// (time over with a limit), only the timer while dead or observing,
    /// else the status bar. Nothing but the scoreboard until the server
    /// says whom you view (`STAT_SPECSTATUS` 0: `sbar_hidescores`).
    fn net_hud(&mut self, console_width: f32) -> Vec<hud::Pic> {
        // The waypoint sprites first, under the HUD (`draw2d` before
        // `sbar_draw`).
        let mut marker_pics = self.marker_pics(console_width);
        self.name_pics(console_width, &mut marker_pics);
        let radar_pics = self.radar_pics(console_width);
        let (backgrounds, hidden) = self.hud_backgrounds();
        let score_background = self.score_background();
        let Some(net) = &mut self.net else { return Vec::new() };
        let s = &net.connection.joined.session;
        let time = s.state.clock.time as f32;
        let n = nethud::status(&s.stats.0, &s.weapon_list, time);
        let spec = s.stats.0[nethud::SPECSTATUS];
        let hide_scores = spec == 0;
        // `view_observer_status`: viewing yourself as an observer.
        let observer = !hide_scores && (spec & 255) as u32 == s.own_entity && spec & 512 != 0;
        let dead = n.health <= 0.0;
        // `sbar_ammo_low_draw`: the player's mode, else the server's.
        let levels = s.ammo_levels;
        let warning = levels.and_then(|_| hud::AmmoWarning::from_items(n.items)).filter(|_| !dead && !observer && !hide_scores);
        let mode = match self.config.game_number("sbar_ammo_warning", 0.0) as i32 {
            0 => levels.map_or(0, |(_, m)| m),
            m => m,
        };
        self.ammo_warning = warning.filter(|_| mode == 1);
        if let (Some(w), 2) = (warning, mode) {
            let now = self.started.elapsed().as_secs_f32();
            // Shown again as it is about to fade, as long as it holds.
            if now + 0.05 >= self.ammo_warned_until.get(&w).copied().unwrap_or(0.0) {
                let other = if w == hud::AmmoWarning::Low { hud::AmmoWarning::Out } else { hud::AmmoWarning::Low };
                self.center.replace(w.text(false), other.text(false), now);
                self.ammo_warned_until.insert(w, now + chat::CENTER_TIME);
            }
        }
        let voting = n.time_left < 0.0 && n.time_limit != 0.0;
        let scores_shown = if !voting && (dead || observer) { self.show_scores || (dead && !hide_scores) } else { self.show_scores };
        let mut pics = marker_pics;
        if scores_shown {
            // `sbar_scoreboard_draw` asks for the pings every 10 s.
            if time > net.pinged + 10.0 {
                net.connection.joined.session.command("pings");
                net.pinged = time;
            }
            let s = &net.connection.joined.session;
            let mut scores = nethud::scoreboard(&s.score_labels, &s.flag_subpath, &s.player_scores, &s.scores, (s.view_entity as usize).wrapping_sub(1));
            nethud::with_rust(&mut scores, &s.player_os, &s.player_build);
            // The flags shown, read when first needed: the flag package
            // (`flagicons_v2`, ~400 pictures) comes with the server.
            if let Some(folder) = &scores.flags {
                let wanted = std::iter::once(String::new())
                    .chain(scores.players.iter().map(|p| p.country.clone()).filter(|c| !c.is_empty()))
                    .map(|c| scoreboard::flag_picture(folder, &c, time));
                load_late(wanted, &mut self.hud_pictures, &mut self.late_pictures, self.sounds.files(), self.renderer.as_mut());
            }
            let pictures = &self.hud_pictures;
            let size = |name: &str| pictures.iter().find(|(p, _)| p == name).map(|(_, i)| glam::Vec2::new(i.width as f32, i.height as f32));
            let view = scoreboard::View {
                font: &self.score_font,
                picture_size: &size,
                map: &self.map_short_name,
                description: &self.map_description,
                width: console_width,
                time,
                background: score_background.0,
                background_team: score_background.1,
            };
            pics = self.scoreboard.draw(&scores, &view);
        }
        // The radar: the big one always, the small one with the
        // crosshair (`view_crosshair`).
        if self.radar_shown || !(scores_shown || voting || hide_scores || observer) {
            pics.extend(radar_pics);
        }
        if voting || (!scores_shown && hide_scores) {
            return pics;
        }
        let s = &net.connection.joined.session;
        if dead || observer {
            // The timer alone (the score and game panels are not ported).
            let status = hud::Status { health: 0.0, timer: n.timer, backgrounds, hidden, ..Default::default() };
            pics.extend(hud::draw(&status, console_width));
            return pics;
        }
        // The weapon bar shows for a while after the weapons change.
        let seen = (s.stats.0[nethud::WEAPONS], s.stats.0[nethud::WEAPONS_EXTRA], s.stats.0[nethud::SWITCHWEAPON]);
        if (seen.0, seen.1, seen.2) != (net.weapons_seen.0, net.weapons_seen.1, net.weapons_seen.2) {
            net.weapons_seen = (seen.0, seen.1, seen.2, time);
        }
        let crosshair = crosshair(&self.config, &self.hud_pictures, &n.current);
        let status = hud::Status {
            health: n.health,
            armor: n.armor,
            ammo: n.ammo,
            ammo_type: pickups::weapon_ammo(&n.current).map(|a| a as usize),
            clip: n.clip,
            weapons: &n.weapons,
            current: &n.current,
            since_weapon_list: time - net.weapons_seen.3,
            powerups: &n.powerups,
            fuel: n.fuel,
            timer: n.timer,
            // Kept with the scoreboard, as Rexuiz does (`view_crosshair`
            // goes for observers and hidden scores, which end above).
            crosshair,
            backgrounds,
            hidden,
            ammo_low: s.ammo_levels.map(|(l, _)| l),
            ammo_warning: warning,
        };
        pics.extend(hud::draw(&status, console_width));
        pics
    }

    /// The low or no ammunition tag under the crosshair (warning mode 1)
    /// and how far its pulse is, 0 to 1.
    fn ammo_warning_view(&self) -> Option<(&'static str, [u8; 3], f32)> {
        let w = self.ammo_warning?;
        let pulse = (self.started.elapsed().as_secs_f32() * std::f32::consts::TAU * 1.5).sin() * 0.5 + 0.5;
        Some((w.text(true), w.color(), pulse))
    }

    /// The waypoint sprites ([`markers`]) seen from the camera, with the
    /// game's cvars.
    fn marker_pics(&self, console_width: f32) -> Vec<hud::Pic> {
        let Some(net) = &self.net else { return Vec::new() };
        let s = &net.connection.joined.session;
        if s.markers.0.is_empty() {
            return Vec::new();
        }
        let view_proj = self.camera.view_proj(console_width / hud::CONSOLE_HEIGHT);
        let project = |p: Vec3| {
            let c = view_proj * p.extend(1.0);
            let (x, y) = if c.w != 0.0 { (c.x / c.w, c.y / c.w) } else { (0.0, 0.0) };
            Vec3::new((x + 1.0) * 0.5 * console_width, (1.0 - y) * 0.5 * hud::CONSOLE_HEIGHT, c.w)
        };
        let (team, teams) = view_team(s);
        let world = self.map.bsp.models.first();
        let map_size = world.map_or(1000.0, |m| (Vec3::from(m.maxs) - Vec3::from(m.mins)).length());
        let pixels = self.renderer.as_ref().map_or(600, Renderer::pixel_height) as f32;
        let frames = |name: &str| self.sprite_frames.get(name).copied().unwrap_or(0);
        let view = markers::View {
            project: &project,
            eye: self.camera.position,
            width: console_width,
            height: hud::CONSOLE_HEIGHT,
            vidscale: hud::CONSOLE_HEIGHT / pixels,
            map_size,
            time: s.state.clock.time as f32,
            team,
            teams,
            frames: &frames,
        };
        let settings = markers::Settings::from_cvars(&|name, fallback| self.config.game_number(name, fallback));
        markers::draw(&s.markers, &settings, &view)
    }

    /// The names over the players pointed at ([`names`]), with their flags.
    fn name_pics(&mut self, console_width: f32, pics: &mut Vec<hud::Pic>) {
        let Some(net) = &self.net else { return };
        let s = &net.connection.joined.session;
        let number = |name: &str, fallback: f32| self.config.game_number(name, fallback);
        let mode = number("cl_shownames", 1.0);
        if mode < 1.0 || s.radar.players.is_empty() {
            return;
        }
        let view_proj = self.camera.view_proj(console_width / hud::CONSOLE_HEIGHT);
        let project = |p: Vec3| {
            let c = view_proj * p.extend(1.0);
            let (x, y) = if c.w != 0.0 { (c.x / c.w, c.y / c.w) } else { (0.0, 0.0) };
            Vec3::new((x + 1.0) * 0.5 * console_width, (1.0 - y) * 0.5 * hud::CONSOLE_HEIGHT, c.w)
        };
        let collision = &self.map.collision;
        let open = |a: Vec3, b: Vec3| self.movers.trace_mask(collision, a, b, Vec3::ZERO, Vec3::ZERO, CONTENTS_SOLID).fraction >= 1.0;
        let teams = s.teams.is_some_and(|t| t.0 > 1);
        let view = names::View {
            project: &project,
            open: &open,
            eye: self.camera.position,
            forward: self.camera.forward(),
            size: glam::Vec2::new(console_width, hud::CONSOLE_HEIGHT),
            teams,
            mode,
            cos: number("cl_shownames_cos", 0.99),
            alpha: number("sbar_alpha_fg", 1.0),
        };
        let flags = number("viewer_name_flags", 0.0) != 0.0 && s.score_labels.iter().any(|l| l == "country");
        let folder = scoreboard::flag_folder(&s.flag_subpath);
        let time = s.state.clock.time as f32;
        let mut shown = Vec::new();
        for p in s.radar.players.values() {
            let body = net.models.matrices.get(&p.body).map(|m| Vec3::from(m.translation));
            let Some(label) = names::label(p, body, &view) else { continue };
            let Some(info) = s.scores.get(label.slot) else { continue };
            let row = s.player_scores.values().find(|r| r.slot == Some(label.slot));
            let team = teams.then(|| row.map_or(0, |r| r.get(&s.score_labels, "team")));
            let country = row.map(|r| nethud::country_code(r.get(&s.score_labels, "country"))).filter(|c| flags && !c.is_empty());
            shown.push((label, names::text(p, &info.name, team), country.map(|c| scoreboard::flag_picture(&folder, &c, time))));
        }
        shown.sort_by_key(|(label, _, _)| label.slot);
        load_late(shown.iter().filter_map(|(_, _, flag)| flag.clone()), &mut self.hud_pictures, &mut self.late_pictures, self.sounds.files(), self.renderer.as_mut());
        for (label, text, flag) in &shown {
            let flag = flag.as_deref().filter(|f| self.hud_pictures.iter().any(|(p, _)| p == f));
            names::draw(pics, label, text, flag, &self.score_font);
        }
    }

    /// The status bar's backgrounds and whether `viewsize` hides it, for
    /// your team in a team game.
    fn hud_backgrounds(&self) -> (hud::Backgrounds, bool) {
        let number = |name: &str, fallback: f32| self.config.game_number(name, fallback);
        let team = self.net.as_ref().map(|n| view_team(&n.connection.joined.session)).filter(|(_, teams)| *teams > 1);
        (hud::Backgrounds::from_cvars(&number, team.map(|(t, _)| radar::team_rgb(t))), number("viewsize", 100.0) >= 120.0)
    }

    /// The scoreboard table's colours: `sbar_color_bg_*` and
    /// `sbar_color_bg_team`.
    fn score_background(&self) -> (Vec3, f32) {
        let number = |name: &str, fallback: f32| self.config.game_number(name, fallback);
        (hud::Backgrounds::from_cvars(&number, None).color, number("sbar_color_bg_team", 0.5))
    }

    /// The team radar ([`radar`]): the big one while the `radar` command
    /// has it up, else the small one with `cl_teamradar` 1 in team games
    /// or 2 always.
    fn radar_pics(&self, console_width: f32) -> Vec<hud::Pic> {
        let Some(net) = &self.net else { return Vec::new() };
        let s = &net.connection.joined.session;
        let teams = s.teams.map_or(0, |t| t.0);
        let number = |name: &str, fallback: f32| self.config.game_number(name, fallback);
        let mode = number("cl_teamradar", 1.0);
        if !self.radar_shown && (mode == 0.0 || (mode != 2.0 && teams == 0)) {
            return Vec::new();
        }
        let vector = |name: &str| {
            let text = self.config.game_cvar(name).unwrap_or_default();
            let mut v = text.split_whitespace().map(|w| w.parse::<f32>().unwrap_or(0.0));
            Vec3::new(v.next().unwrap_or(0.0), v.next().unwrap_or(0.0), v.next().unwrap_or(0.0))
        };
        let settings = if self.radar_shown { radar::Settings::big(&number) } else { radar::Settings::small(&number, &vector) };
        // `team_rgb(player_color(slot))`.
        let has_team = s.score_labels.iter().any(|l| l == "team");
        let team_rgb = |slot: Option<usize>| {
            let team = slot.and_then(|slot| s.player_scores.values().find(|r| r.slot == Some(slot))).map(|r| r.get(&s.score_labels, "team"));
            match team {
                Some(t) if teams > 1 && has_team && t > 0 => radar::team_rgb(t),
                _ => Vec3::ONE,
            }
        };
        let palette = |c: u8| scoreboard::palette_color(c, false, s.state.clock.time as f32);
        let (world_min, world_max) = self.map.bsp.models.first().map_or((Vec3::ZERO, Vec3::ZERO), |m| (Vec3::from(m.mins), Vec3::from(m.maxs)));
        // `view_zoom_fraction_current`.
        let inverse = 1.0 / zoom::factor(self.config.zoom_factor);
        let zoom_fraction = if self.zoom.current >= 1.0 { 0.0 } else if self.zoom.current <= inverse { 1.0 } else { (self.zoom.current - 1.0) / (inverse - 1.0) };
        let view = radar::View {
            width: console_width,
            height: hud::CONSOLE_HEIGHT,
            world_min,
            world_max,
            eye: self.camera.position,
            yaw: self.camera.yaw.to_degrees(),
            zoom_fraction,
            minimap: self.minimap.as_deref(),
            time: s.state.clock.time as f32,
            team_rgb: &team_rgb,
            slot: (s.view_entity as usize).checked_sub(1),
            palette: &palette,
        };
        radar::draw(&s.radar, &s.markers, &settings, &view, self.radar_shown)
    }

    /// Your velocity, or the player's you follow: the server's (the
    /// game's `physics_velocity_frame_end` is the predicted one) or the
    /// local map's.
    fn view_velocity(&self) -> Option<Vec3> {
        match (&self.net, &self.player) {
            (Some(net), _) => net.connection.joined.session.client_data.map(|d| Vec3::from(d.velocity)),
            (None, Some(p)) => Some(p.velocity),
            _ => None,
        }
    }

    /// The Interface tab's indicators over the HUD (`infobar`): the
    /// speedometer, accelerometer and pressed keys while the scoreboard
    /// is hidden, as `view_draw2d`, then DarkPlaces' fps, time and date
    /// lines, always.
    fn indicators(&mut self, console_width: f32) -> Vec<hud::Pic> {
        let now = self.started.elapsed().as_secs_f32();
        self.fps.frame(f64::from(now));
        let c = &self.config;
        let mut pics = Vec::new();
        // Whom you view: spectating someone (`view_spectatee_status`), or
        // an observer, who sees no accelerometer.
        let (following, observing, keys) = match &self.net {
            Some(net) => {
                let s = &net.connection.joined.session;
                let mode = nethud::view_mode(&s.stats.0, s.own_entity);
                (matches!(mode, nethud::ViewMode::Following(_)), mode == nethud::ViewMode::Observing, nethud::float(&s.stats.0, infobar::PRESSED_KEYS) as i32)
            }
            None => (false, false, 0),
        };
        if !self.show_scores {
            let shown_keys = c.game_number("cl_showpressedkeys", 1.0);
            if self.net.is_some() && ((shown_keys >= 1.0 && following) || shown_keys >= 2.0) {
                let pos = c.game_cvar("cl_showpressedkeys_position").unwrap_or_default();
                let mut xy = pos.split_whitespace().map(|v| v.parse::<f32>().unwrap_or(0.0));
                let pos = glam::Vec2::new(xy.next().unwrap_or(0.5), xy.next().unwrap_or(0.8));
                pics.extend(infobar::pressed_keys(keys, pos, console_width));
            }
            if let Some(v) = self.view_velocity() {
                let z = |name| c.game_number(name, 0.0) != 0.0;
                if c.game_number("cl_showspeed", 0.0) != 0.0 {
                    let speed = if z("cl_showspeed_z") { v.length() } else { v.truncate().length() };
                    let text = infobar::speed_text(speed, c.game_number("cl_showspeed_unit", 0.0) as i32);
                    pics.extend(infobar::speedometer(&text, c.game_number("cl_showspeed_size", 30.0), c.game_number("cl_showspeed_position", 0.7), console_width));
                }
                let speed = if z("cl_showacceleration_z") { v.length() } else { v.truncate().length() };
                if speed != self.acceleration.0 {
                    let dt = now - self.acceleration.1;
                    self.acceleration = (speed, now, if dt > 0.0 { (speed - self.acceleration.0) / dt } else { 0.0 });
                } else if now - self.acceleration.1 > 0.1 {
                    // A server sends its speeds 10 to 20 times a second:
                    // unchanged for longer, it is steady.
                    self.acceleration.2 = 0.0;
                }
                if c.game_number("cl_showacceleration", 0.0) != 0.0 && !following && !observing {
                    pics.extend(infobar::accelerometer(
                        self.acceleration.2,
                        c.game_number("cl_showacceleration_scale", 5.0),
                        c.game_number("cl_showacceleration_size", 40.0),
                        c.game_number("cl_showacceleration_alpha", 0.5),
                        c.game_number("cl_showacceleration_position", 0.6),
                        console_width,
                        (c.game_number("cl_showacceleration_color_custom", 0.0) != 0.0).then(|| {
                            let rgb = c.game_cvar("cl_showacceleration_color").unwrap_or_default();
                            let mut v = rgb.split_whitespace().map(|n| n.parse::<f32>().unwrap_or(0.0));
                            Vec3::new(v.next().unwrap_or(1.0), v.next().unwrap_or(0.0), v.next().unwrap_or(0.0))
                        }),
                    ));
                }
            }
        }
        // `shownetgraph` on a server.
        if let Some(net) = &self.net
            && c.game_number("shownetgraph", 0.0) != 0.0
        {
            let con = &net.connection;
            pics.extend(netgraph::draw(&con.incoming, &con.outgoing, con.elapsed(), c.rate() as f32, console_width));
        }
        let mut lines = Vec::new();
        let fps = c.game_number("showfps", 0.0) as i32;
        if fps != 0 {
            lines.push(self.fps.text(fps));
        }
        for (cvar, format, default) in [("showtime", "showtime_format", "%H:%M:%S"), ("showdate", "showdate_format", "%Y-%m-%d")] {
            if c.game_number(cvar, 0.0) != 0.0 {
                lines.push((infobar::local_time(&c.game_cvar(format).unwrap_or_else(|| default.to_string())), false));
            }
        }
        pics.extend(infobar::info_lines(&lines, console_width));
        pics
    }

    fn set_capture(&mut self, capture: bool) {
        let Some(window) = &self.window else { return };
        if capture {
            let grabbed = window
                .set_cursor_grab(CursorGrabMode::Locked)
                .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined));
            // Android has no cursor to hold: the game takes the input
            // anyway (keyboard, gyroscope).
            if grabbed.is_err() && !cfg!(target_os = "android") {
                return;
            }
        } else {
            let _ = window.set_cursor_grab(CursorGrabMode::None);
        }
        window.set_cursor_visible(!capture);
        self.captured = capture;
    }

    fn key(&mut self, event: &KeyEvent) {
        let pressed = event.state == ElementState::Pressed;
        let PhysicalKey::Code(code) = event.physical_key else { return };
        if pressed && self.edit_key(code) {
            return;
        }
        if code == KeyCode::Escape {
            if pressed {
                self.set_capture(false);
                self.fire = (false, false);
            }
            return;
        }
        if let Some(name) = config::key_name(code) {
            self.bound(&name, pressed, event.repeat);
        }
    }

    /// The key or button `name` (DarkPlaces' name) went down or up: run
    /// what it is bound to.
    /// For the game menu: the GPU and its backend, then the map's
    /// textures not found with the first error, or that all were found.
    /// A `cd` command typed or run by a menu (the radio's Off).
    pub fn music(&mut self, cd: music::Cd) {
        self.sounds.music(cd);
    }

    /// The server's game menu items: title and commands.
    pub fn game_menu(&self) -> Vec<(String, String)> {
        self.net.as_ref().map(|n| n.connection.joined.session.game_menu.clone()).unwrap_or_default()
    }

    pub fn texture_report(&self) -> String {
        let gpu = self.renderer.as_ref().map_or("no GPU yet", |r| r.adapter_name());
        let textures = self.texture_report.clone().unwrap_or_else(|| {
            let error = rexuiz_assets::image::first_error().map_or(String::new(), |e| format!(" (first error: {e})"));
            format!("every texture of the map was found{error}")
        });
        format!("{gpu}\n{textures}")
    }

    /// Tell the server cvar `name` changed to `value` (`sentcvar`, the
    /// answer to its `sendcvar`), and answer it so from now on.
    pub fn send_cvar(&mut self, name: &str, value: &str) {
        if let Some(net) = &mut self.net {
            let s = &mut net.connection.joined.session;
            s.cvars.insert(name.to_string(), value.to_string());
            s.command(&format!("sentcvar {name} \"{}\"", value.replace('"', "'")));
        }
    }

    /// The GPU the game draws with, once it has one.
    pub fn gpu(&self) -> Option<&render::Gpu> {
        self.renderer.as_ref().map(render::Renderer::gpu)
    }

    /// The bound commands the game does not run itself, oldest first.
    pub fn take_console_requests(&mut self) -> Vec<String> {
        std::mem::take(&mut self.console_requests)
    }

    /// Leave a command to the shell's console, as a bound key does.
    pub fn request(&mut self, command: &str) {
        self.console_requests.push(command.to_string());
    }

    /// The time since the game's start, in seconds.
    pub fn seconds_played(&self) -> f32 {
        self.started.elapsed().as_secs_f32()
    }

    /// The map vote shown, with the server's time now; none while Tab
    /// shows the scores (`map_vote_draw` gives way to them).
    pub fn map_vote(&self) -> Option<(&mapvote::MapVote, f64)> {
        let s = &self.net.as_ref()?.connection.joined.session;
        let (_, vote) = s.map_vote.as_ref().filter(|_| !self.show_scores)?;
        Some((vote, s.state.clock.time))
    }

    /// Ask the server for the picture of the vote's `slot`, once
    /// (`cmd mv_getpic SLOT`): it comes in a picture message.
    pub fn ask_map_vote_picture(&mut self, slot: usize) {
        let Some(net) = &mut self.net else { return };
        let s = &mut net.connection.joined.session;
        if let Some((_, vote)) = &mut s.map_vote
            && !vote.asked.contains(&slot)
        {
            vote.asked.push(slot);
            s.command(&format!("mv_getpic {slot}"));
        }
    }

    /// Vote for the vote's `slot` (`impulse SLOT + 1`).
    pub fn vote_map(&mut self, slot: usize) {
        self.command(&mapvote::MapVote::vote_command(slot), true, false);
    }


    /// The server's teams (`main_init_read`): how many, and a bit per
    /// team the player may join (red 1, blue 2, yellow 4, pink 8).
    pub fn teams(&self) -> Option<(i32, i32)> {
        self.net.as_ref()?.connection.joined.session.teams
    }

    /// A Joy-Con button or stick direction ([`joycon`]), by its key name.
    pub fn joycon_key(&mut self, name: &str, pressed: bool) {
        self.bound(name, pressed, false);
    }

    fn bound(&mut self, name: &str, pressed: bool, repeat: bool) {
        if let Some(command) = self.config.binds.get(name).cloned() {
            self.command(&command, pressed, repeat);
        }
    }

    /// A bound command (`config::BINDABLE`, `config::VIEWER_BINDABLE`):
    /// a `+` command holds while its key is down; the others run when it
    /// goes down, not again while it repeats.
    fn command(&mut self, command: &str, pressed: bool, repeat: bool) {
        let hold = |net: &mut NetPlay, bit: u32| {
            if pressed {
                net.held |= bit;
            } else {
                net.held &= !bit;
            }
        };
        match command {
            "+forward" => self.keys.forward = pressed,
            "+back" => self.keys.back = pressed,
            "+moveleft" => self.keys.left = pressed,
            "+moveright" => self.keys.right = pressed,
            "+jump" => self.keys.up = pressed,
            "+crouch" => self.keys.down = pressed,
            "+speed" => self.keys.fast = pressed,
            // The map editor picks with the crosshair (or puts down
            // what it carries).
            "+attack" if self.editing() => {
                if pressed {
                    let (eye, dir) = (self.camera.position, self.camera.forward());
                    if let Some(e) = &mut self.editor {
                        let carried = e.grab.is_some();
                        if carried {
                            e.grab = None;
                            if let Err(err) = e.write_selection() {
                                eprintln!("map editor: cannot write {}: {err}", e.path.display());
                            }
                        } else {
                            e.pick(eye, dir);
                            match e.outline() {
                                Some((_, what)) => println!("map editor: selected {what}"),
                                None => println!("map editor: nothing selected"),
                            }
                        }
                    }
                }
            }
            "+attack" => self.fire.0 = pressed,
            "+attack2" => self.fire.1 = pressed,
            "+showscores" => self.show_scores = pressed,
            "radar" if pressed && !repeat => self.radar_shown = !self.radar_shown,
            "+zoom" | "+hook" | "+use" => {
                if command == "+zoom" {
                    self.zoom_held = pressed;
                }
                if let Some(net) = &mut self.net {
                    let bit = match command {
                        "+zoom" => client::buttons::ZOOM,
                        "+hook" => client::buttons::HOOK,
                        _ => client::buttons::USE,
                    };
                    hold(net, bit);
                }
            }
            _ if !pressed || repeat => {}
            "reload" => match &mut self.net {
                Some(net) => net.connection.impulse = 20,
                None => self.arsenal.request_reload(),
            },
            "weapnext" | "weapprev" => match &mut self.net {
                Some(net) => net.connection.impulse = if command == "weapnext" { client::impulses::NEXT } else { client::impulses::PREVIOUS },
                None if !self.health.is_dead() => {
                    self.arsenal.cycle(&self.inventory.weapons, if command == "weapnext" { 1 } else { -1 });
                    self.weapon_list_at = self.started.elapsed().as_secs_f32();
                }
                None => {}
            },
            "weaplast" => {
                if let Some(net) = &mut self.net {
                    net.connection.impulse = client::impulses::LAST;
                }
            }
            // `dropweapon` is `impulse 17`.
            "dropweapon" => {
                if let Some(net) = &mut self.net {
                    net.connection.impulse = 17;
                }
            }
            "messagemode" | "messagemode2" => {
                self.release_input();
                self.chat_request = Some(command == "messagemode2");
            }
            "noclip" => {
                if self.net.is_none() {
                    self.toggle_walk();
                }
            }
            "chase_active toggle" => {
                self.third_person = !self.third_person;
                println!("{} person view", if self.third_person { "third" } else { "first" });
            }
            "r_overbright cycle" => {
                self.settings.overbright = match self.settings.overbright {
                    x if x < 1.5 => 2.0,
                    x if x < 3.0 => 4.0,
                    _ => 1.0,
                };
                println!("overbright x{}", self.settings.overbright);
            }
            "r_lightingonly toggle" => self.settings.lighting_only = !self.settings.lighting_only,
            "r_culling toggle" => {
                self.culling = !self.culling;
                println!("visibility culling {}", if self.culling { "on" } else { "off" });
            }
            _ => {
                if let Some(n) = command.strip_prefix("impulse ").and_then(|n| n.trim().parse::<u8>().ok()) {
                    match &mut self.net {
                        Some(net) => net.connection.impulse = n,
                        // Weapon slots: 1 to 9, and `impulse 14` slot 0.
                        None if (1..=9).contains(&n) || n == 14 => self.select_slot(if n == 14 { 0 } else { n }),
                        None => {}
                    }
                } else {
                    // The rest (the function keys' aliases, `quit`,
                    // `screenshot`, a server command...) is the shell's
                    // console's.
                    self.console_requests.push(command.to_string());
                }
            }
        }
    }

    /// Single player: the weapon of slot `wanted` (0 to 9), as the digit
    /// keys do (`weapon_switch`).
    fn select_slot(&mut self, wanted: u8) {
        // `weapon_switch` shows the weapon list, switching or not.
        self.weapon_list_at = self.started.elapsed().as_secs_f32();
        let current = self.arsenal.wanted().to_string();
        // `weapon_spawned_list`: the weapons placed on the map.
        let spawned: Vec<String> = self
            .items
            .items
            .iter()
            .filter_map(|i| match &i.gift {
                pickups::Gift::Weapon(name) => Some(name.clone()),
                _ => None,
            })
            .collect();
        let (carried, ammo) = (&self.inventory.weapons, &self.inventory.ammo);
        if weapons::slot_key_complains(wanted, carried, &spawned, &current, ammo, &self.weapon_params, &mut self.complain_index) {
            // `sound_play2`: to you alone, everywhere.
            self.sounds.play(audio::WORLD, audio::CHAN_AUTO, "weapons/unavailable.wav", self.camera.position, audio::VOL_BASE, audio::ATTN_NONE);
        }
        if let Some(name) = weapons::weapon_on_impulse(wanted, carried, &current, ammo, &self.weapon_params) {
            self.arsenal.switch_to(&name);
        }
    }

    fn toggle_walk(&mut self) {
        if self.player.take().is_some() {
            println!("flying");
            return;
        }
        let player = Player::new(self.camera.position - (Player::new(Vec3::ZERO).eye()));
        let (collision, movers) = (&self.map.collision, &self.movers);
        let trace = |s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3| movers.trace(collision, s, e, mins, maxs);
        if player.fits(&trace) {
            println!("walking");
            self.player = Some(player);
        } else {
            println!("cannot walk here: inside a wall");
        }
    }

    /// Regeneration of the standing players, and their respawn
    /// `g_respawn_delay` after a death, back to their idle animation.
    fn update_figures(&mut self, dt: f32) {
        let clock = self.started.elapsed().as_secs_f32();
        for i in 0..self.figures.len() {
            if Some(i) == self.own_figure {
                continue;
            }
            let f = &mut self.figures[i];
            let h = &mut self.figure_health[i];
            if f.hidden {
                // A gibbed player still comes back; a corpse slot waits.
                if f.is_corpse || !h.respawn_due(&self.health_params) {
                    continue;
                }
            }
            // Move with the player physics (a corpse: `MOVETYPE_TOSS`), its
            // own box lifted out of the world meanwhile so that it does not
            // block itself. A body resting on the ground is left as it is
            // (gravity keeps a small downward speed there, as in the
            // engine).
            let still = if f.is_corpse {
                f.body.on_ground && f.body.velocity.z < 1.0 / 32.0
            } else {
                f.body.on_ground && f.body.velocity.truncate() == glam::Vec2::ZERO
            };
            if !still && !f.hidden {
                if let Some(solid) = f.solid {
                    self.map.collision.set_box(solid, BOX_AWAY, [1e6 + 1.0; 3]);
                }
                let collision = &self.map.collision;
                let movers = &self.movers;
                let trace = |s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3| movers.trace(collision, s, e, mins, maxs);
                let contents = |p: Vec3| collision.point_contents(p.into());
                let env = player::Env { trace: &trace, contents: &contents };
                let input = player::Input { yaw: f.yaw.to_radians(), ..Default::default() };
                let steps = (dt / MAX_STEP).ceil().max(1.0);
                for _ in 0..steps as u32 {
                    if f.is_corpse {
                        f.body.toss(dt / steps, self.physics.gravity, player::STAND_MINS, CORPSE_MAXS, &env);
                    } else {
                        f.body.frame(&input, dt / steps, &self.physics, &env);
                    }
                }
                if f.body.origin != f.origin {
                    f.origin = f.body.origin;
                    f.posed = None;
                    let bounds = figure_bounds(&self.map, f.origin);
                    for i in f.instances() {
                        if let Some(b) = self.instance_bounds.get_mut(i) {
                            *b = bounds;
                        }
                    }
                }
                f.box_changed = true;
            }
            let was_dead = h.is_dead();
            h.frame(dt, &f.body, &self.health_params);
            if h.is_dead() && !was_dead {
                // Killed by a fall, lava or slime: yours if you hurt them
                // shortly before (`pushltime`), else their suicide.
                println!("player at spawn point {i} died ({:?})", h.death.map(|d| d.1));
                if h.pushed_to_death {
                    if i + 1 < self.scores.players.len() {
                        self.scores.frag(0, i + 1);
                    }
                    let line = self.announcer.frag(clock);
                    say(&mut self.sounds, self.camera.position, line);
                } else if i + 1 < self.scores.players.len() {
                    self.scores.suicide(i + 1);
                }
                f.start_dying(clock, coin(&mut self.rng));
            }
            // Gibbed by a shot or a fall (`player_body_remove`), after
            // `violence_gib_splash(self, 1, 1, attacker)` from its eyes.
            let mut vanish = h.gibbed && !f.hidden;
            if vanish {
                self.debris.splash(debris::Splash::Body, f.origin + Vec3::Z * player::STAND_VIEW_HEIGHT, f.body.velocity, 1.0);
            }
            if f.is_corpse && h.fade_due(&self.health_params) {
                // `player_corpse_think`: dissolves.
                vanish = true;
                if let Some((particles, _)) = &mut self.particles {
                    let centre = f.origin + (player::STAND_MINS + CORPSE_MAXS) * 0.5;
                    particles.effect("morphed_damage_dissolve", centre, Vec3::ZERO, false);
                }
            }
            if vanish {
                f.hidden = true;
                f.box_changed = false;
                if let Some(solid) = f.solid {
                    self.map.collision.set_box(solid, BOX_AWAY, [1e6 + 1.0; 3]);
                }
                continue;
            }
            // `player_damage` lowers a corpse's box top to 5 units; a
            // respawn restores the standing box.
            if let (true, Some(solid)) = (std::mem::take(&mut f.box_changed), f.solid) {
                let (mins, maxs) = figure_box(f.origin, h.is_dead());
                self.map.collision.set_box(solid, mins.into(), maxs.into());
            }
            if !f.is_corpse && h.respawn_due(&self.health_params) {
                // `player_respawn`: the body stays behind as a corpse,
                // unless it was gibbed, and the player comes back where it
                // started, at rest.
                if let Some(c) = f.corpse.filter(|_| !h.gibbed) {
                    let (body, origin, yaw, scene, started) = (f.body, f.origin, f.yaw, f.scene, f.started);
                    let health = h.clone();
                    let corpse = &mut self.figures[c];
                    corpse.body = body;
                    corpse.origin = origin;
                    corpse.yaw = yaw;
                    corpse.scene = scene;
                    corpse.started = started;
                    corpse.posed = None;
                    corpse.hidden = false;
                    corpse.box_changed = true;
                    let bounds = figure_bounds(&self.map, origin);
                    for i in corpse.instances() {
                        if let Some(b) = self.instance_bounds.get_mut(i) {
                            *b = bounds;
                        }
                    }
                    self.figure_health[c] = health;
                }
                let f = &mut self.figures[i];
                f.body = Player::new(f.home);
                f.origin = f.home;
                self.figure_health[i] = Health::spawn(&self.health_params);
                // `fire_endtime = -1` at spawn.
                self.figure_fire[i].put_out();
                f.scene = anim::IDLE;
                f.started = clock;
                f.posed = None;
                f.box_changed = true;
                f.hidden = false;
                let bounds = figure_bounds(&self.map, f.origin);
                for i in f.instances() {
                    if let Some(b) = self.instance_bounds.get_mut(i) {
                        *b = bounds;
                    }
                }
            } else if !h.is_dead() && matches!(f.scene, anim::PAIN1 | anim::PAIN2) && clock > f.pain_until {
                f.scene = anim::IDLE;
                f.started = clock;
                f.posed = None;
            }
        }
    }

    /// The light flashes, then the lights of the projectiles' trails
    /// (`TR_ROCKET`'s light, set again each frame).
    fn dynamic_lights(&self) -> Vec<render::DynamicLight> {
        // `r_shadow_realtime_dlight 0`: none (`CL_AllocLightFlash`).
        if self.config.game_number("r_shadow_realtime_dlight", 1.0) == 0.0 {
            return Vec::new();
        }
        let mut lights: Vec<particles::Light> = self.flashes.iter().map(particles::Flash::current).collect();
        if let Some((particles, _)) = &self.particles {
            let underwater = |p: Vec3| self.map.collision.point_contents(p.into()) & (CONTENTS_WATER | CONTENTS_SLIME) != 0;
            for f in self.arsenal.projectiles() {
                if let Some(trail) = f.kind.trail() {
                    lights.extend(particles.glows(trail, f.origin, underwater(f.origin)));
                }
            }
            for b in self.portals.balls() {
                lights.extend(particles.glows("TR_WIZSPIKE", b.origin, underwater(b.origin)));
            }
            // A server's projectiles.
            if let Some(net) = &self.net {
                let s = &net.connection.joined.session;
                for f in s.projectiles.flying(s.state.clock.time) {
                    if let Some(trail) = f.kind.trail() {
                        lights.extend(particles.glows(trail, f.origin, underwater(f.origin)));
                    }
                }
            }
            for p in self.portals.portals().filter(|p| p.look == portals::Look::Out) {
                lights.extend(particles.glows("EF_STARDUST", p.origin, underwater(p.origin)));
            }
            // `EF_FLAME`'s light on whoever burns.
            if let Some(player) = &self.player {
                for at in burning_origins(player, self.health.is_dead(), self.player_fire, &self.figures, &self.figure_fire) {
                    lights.extend(particles.glows("EF_FLAME", at, underwater(at)));
                }
            }
        }
        // `EF_RED` on the way in, `EF_BLUE` on the way out.
        for p in self.portals.portals() {
            let color = match p.look {
                portals::Look::In => Vec3::new(1.5, 0.15, 0.15),
                portals::Look::Out => Vec3::new(0.15, 0.15, 1.5),
                _ => continue,
            };
            lights.push(particles::Light { origin: p.origin, radius: 200.0, color });
        }
        lights.into_iter().map(|l| render::DynamicLight { origin: l.origin, radius: l.radius, color: l.color }).collect()
    }

    /// The beams to draw this frame, by texture and blend: the grappling
    /// hook's rope (`hook_draw`: 8 units wide, its texture repeating every
    /// 32 units from a random offset, green without teams).
    fn beams(&mut self) -> Vec<(&'static str, beams::Blend, beams::Beam)> {
        let mut out = Vec::new();
        let Some(player) = &self.player else { return out };
        let aim = weapons::Aim {
            eye: player.eye(),
            forward: self.camera.forward(),
            velocity: player.velocity,
            crouching: false,
            crouch_key: false,
        };
        if let Some((from, to)) = self.arsenal.rope(aim) {
            let shift = random(&mut self.beam_seed);
            let rope = beams::Beam { from, to, thickness: 8.0, aspect: 0.25, shift, rgb: Vec3::ONE, alpha: 1.0 };
            out.push((HOOK_ROPE_TEXTURE, beams::Blend::Alpha, rope));
        }
        // `zapper_draw`: 8 units wide in first person (12 otherwise), the
        // texture moving along it at 5 repeats a second, blue-white without
        // teams; in first person a stub from the eyes' plane to the barrel
        // first.
        if let Some(hit) = self.arsenal.zapper_end() {
            let first_person = !self.third_person;
            let tag = self.weapon_params.zapper_shot_tag;
            let (start, end) = zapper_beam_ends(aim.eye, aim.forward, tag, hit, first_person);
            let width = if first_person { 8.0 } else { 12.0 };
            let mut shift = -self.started.elapsed().as_secs_f32() * 5.0;
            let rgb = Vec3::new(0.5, 1.0, 5.0);
            let stub = first_person.then(|| (start - aim.forward * tag.x, start));
            for (from, to) in stub.into_iter().chain([(start, end)]) {
                out.push((ZAPPER_TEXTURE, beams::Blend::Add, beams::Beam { from, to, thickness: width, aspect: 0.03, shift, rgb, alpha: 1.0 }));
                shift += 0.03 * (from - to).length() / width;
            }
        }
        // `rm_flak_charge_indicator_draw`: while the flak charges, two
        // additive yellow guide lines 5 units wide from the gun's shot tag,
        // turned from the view by the spread either side, to the first
        // wall; the texture moves along by one repeat a second.
        if let Some(charge) = self.arsenal.flak_indicator() {
            let angle = weapons::flak_indicator_angle(&self.weapon_params.flak, charge).to_radians();
            let tag = self.weapon_params.flak_shot_tag;
            let tag = if tag.x > 0.0 { tag } else { Vec3::ZERO };
            // The tag's Y points left.
            let [_, left, up] = viewmodel::view_axes(aim.forward);
            let from = aim.eye + aim.forward * tag.x + left * tag.y + up * tag.z;
            let shift = self.started.elapsed().as_secs_f32().fract();
            for yaw in [angle, -angle] {
                let (sin, cos) = yaw.sin_cos();
                let f = aim.forward;
                let dir = Vec3::new(f.x * cos - f.y * sin, f.x * sin + f.y * cos, f.z);
                let t = self.movers.trace_mask(&self.map.collision, from, from + dir * 10000.0, Vec3::ZERO, Vec3::ZERO, CONTENTS_SOLID);
                let line = beams::Beam { from, to: Vec3::from(t.end), thickness: 5.0, aspect: 0.05, shift, rgb: Vec3::new(1.0, 1.0, 0.35), alpha: 1.0 };
                out.push((FLAK_GUIDE_TEXTURE, beams::Blend::Add, line));
            }
        }
        self.arc_beams(&mut out);
        out
    }

    /// The lightning (`zapper_lightning_arc_draw`): 5 lines 25 units wide,
    /// narrowing as it fades, in its team's hook texture.
    fn arc_beams(&mut self, out: &mut Vec<(&'static str, beams::Blend, beams::Beam)>) {
        for &(from, to, alpha, texture) in &self.arcs {
            for _ in 0..5 {
                let shift = random(&mut self.beam_seed);
                let line = beams::Beam { from, to, thickness: 25.0 * alpha, aspect: 0.02, shift, rgb: Vec3::ONE, alpha };
                out.push((texture, beams::Blend::Add, line));
            }
        }
    }

    /// The view the server's zapper beams are drawn from.
    fn zapper_view(&self, view_entity: u32) -> netzapper::View {
        let forward = self.camera.forward();
        let right = forward.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::NEG_Y);
        let up = right.cross(forward).normalize_or(Vec3::Z);
        netzapper::View { origin: self.camera.position, forward, right, up, entity: view_entity, third_person: self.third_person }
    }

    /// The server's zapper beams and shields (`zapper_draw`,
    /// `zapper_draw_shield`), their texture moving along at 5 repeats a
    /// second, then the lightning.
    fn net_beams(&mut self) -> Vec<(&'static str, beams::Blend, beams::Beam)> {
        let mut out = Vec::new();
        if let Some(net) = &self.net {
            let s = &net.connection.joined.session;
            let view = self.zapper_view(s.view_entity);
            let time = s.state.clock.time;
            let elapsed = self.started.elapsed().as_secs_f32();
            for z in s.zappers.list.values() {
                let d = z.drawn(&view, time);
                let mut shift = -elapsed * 5.0;
                for (from, to) in d.stub.into_iter().chain([(d.start, d.end)]) {
                    out.push((ZAPPER_TEXTURE, beams::Blend::Add, beams::Beam { from, to, thickness: d.width, aspect: 0.03, shift, rgb: d.rgb, alpha: 1.0 }));
                    shift += 0.03 * (from - to).length() / d.width;
                }
            }
        }
        self.arc_beams(&mut out);
        out
    }

    /// Move the gibs and casings through the world and its movers, and
    /// play what they ask for: sounds at their place, effects.
    fn update_debris(&mut self, dt: f32) {
        let (collision, movers) = (&self.map.collision, &self.movers);
        let trace = |s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3| movers.trace_mask(collision, s, e, mins, maxs, CONTENTS_SOLID);
        self.debris.update(dt, self.physics.gravity, &trace);
        for s in self.debris.take_sounds() {
            self.sounds.play(audio::WORLD, audio::CHAN_AUTO, &s.name, s.at, audio::VOL_BASE, audio::ATTN_NORM);
        }
        for e in self.debris.take_effects() {
            if let Some((particles, _)) = &mut self.particles {
                let underwater = collision.point_contents(e.at.into()) & (CONTENTS_WATER | CONTENTS_SLIME) != 0;
                particles.effect_count(e.name, e.at, e.velocity, underwater, e.count);
            }
        }
    }

    /// You were hit (`svc_damage` online, a loss offline): the red flash
    /// (`V_ParseDamage`) and the phone's vibration ([`haptics`]).
    /// A function of the parts it changes, so the network loop can call it
    /// while it holds the connection.
    fn took_damage(blend: &mut blend::ViewBlend, vibrate: bool, armor: i32, blood: i32) {
        blend.damage(armor, blood);
        haptics::hit((armor + blood) as f32, vibrate);
    }

    /// A frame of `dt` seconds of a game on a server: move the client
    /// clock on, read what came, send the input, put the view at your
    /// entity's eyes (`V_CalcRefdef`, without bobbing) and the brush models
    /// where the server has them, both smoothed between frames.
    fn update_net(&mut self, dt: f32) {
        let Some(net) = &mut self.net else { return };
        // A demo's clock runs at its speed, or stands paused.
        let scale = net.connection.playback.as_ref().map_or(1.0, demo::Playback::time_scale);
        net.connection.joined.session.state.clock.advance(f64::from(dt) * scale);
        if let Err(e) = net.connection.poll() {
            eprintln!("connection: {e}");
        }
        let s = &mut net.connection.joined.session;
        // The server's view angles: pitch down positive, ours up. A demo
        // turns the view itself, between its last two messages' angles
        // (`cl.mviewangles`) as the clock goes from one to the other.
        if let Some(p) = &net.connection.playback {
            let clock = &s.state.clock;
            let span = clock.mtime[0] - clock.mtime[1];
            let frac = if span > 0.0 { ((clock.time - clock.mtime[1]) / span) as f32 } else { 1.0 };
            let a = p.view_angles(frac);
            s.set_angles = None;
            self.camera.pitch = (-a[0]).to_radians();
            self.camera.yaw = a[1].to_radians();
        } else if let Some(a) = s.set_angles.take() {
            self.camera.pitch = (-a[0]).to_radians();
            self.camera.yaw = a[1].to_radians();
        }
        net.connection.angles = [-self.camera.pitch.to_degrees(), self.camera.yaw.to_degrees(), 0.0];
        let k = &self.keys;
        net.connection.keys = client::MoveKeys { forward: k.forward, back: k.back, left: k.left, right: k.right, touch: self.touch_moves.into(), ..client::MoveKeys::default() };
        let zoom = if self.nex_zooming { client::buttons::ZOOM } else { 0 };
        net.connection.buttons = net_buttons(k, self.fire, net.held | zoom);
        // Doors, walls and other brush models (`*N`), on the server's clock
        // alone: there while an entity it sends shows them, as
        // `CL_UpdateNetworkCollisionEntities` has it, one not drawn
        // blocking too.
        let names = s.info.as_ref().map(|i| i.models.as_slice()).unwrap_or_default();
        let brush = |model: u32| names.get((model as usize).checked_sub(1)?).and_then(|m| netview::brush_model(m));
        let entities = s.state.entities.iter().filter(|(_, e)| e.active).filter_map(|(number, e)| {
            let n = brush(e.model)?;
            let (origin, angles) = s.state.placed(*number)?;
            Some((n, origin.into(), angles.into(), netview::drawn(e), true))
        });
        let statics = s.statics.iter().filter_map(|b| Some((brush(b.model)?, b.origin.into(), b.angles.into(), true, false)));
        let client = s.client_models.values().filter_map(|m| Some((brush(m.model)?, m.origin.into(), m.angles.into(), true, m.solid)));
        self.movers.follow(entities.chain(statics).chain(client));
        // Your eyes: predicted from the inputs the server has not run yet
        // (`physics_view_origin`), else the viewed entity's smoothed
        // origin plus the view height. Only your own entity is predicted
        // (`CL_UpdateNetworkEntity`): following a player, the view is
        // theirs.
        let collision = &self.map.collision;
        let movers = &self.movers;
        let trace = |a: Vec3, b: Vec3, mins: Vec3, maxs: Vec3| movers.trace(collision, a, b, mins, maxs);
        let contents = |p: Vec3| collision.point_contents(p.into());
        let env = player::Env { trace: &trace, contents: &contents };
        let own_view = s.own_entity == 0 || s.view_entity == s.own_entity;
        let now = s.state.clock.time;
        let predict = |to: u32| own_view.then(|| s.physics.predict(s.server_move_sequence, to, |q| s.move_command(q).copied(), &env, now)).flatten();
        let predicted = predict(s.client_sequence());
        if self.profile.enabled() {
            if let Some((server, sequence, eye)) = net.foreseen
                && server != s.server_move_sequence
                && sequence >= s.server_move_sequence
                && let Some((again, _)) = predict(sequence)
            {
                let off = (again - eye).length();
                self.profile.count("view corrections over 1 unit", usize::from(off > 1.0));
                self.profile.count("view correction (1/100 unit)", (off * 100.0) as usize);
            }
            let done = s.client_sequence().saturating_sub(1);
            net.foreseen = predict(done).map(|(eye, _)| (s.server_move_sequence, done, eye));
        }
        if let Some((eye, on_ground)) = predicted {
            let speed = self.config.game_number("cl_stairsmoothspeed", 200.0);
            self.camera.position = s.physics.smooth_stairs(eye, on_ground, speed, dt);
        } else if let Some((origin, _)) = s.state.placed(s.view_entity) {
            let height = s.client_data.and_then(|d| d.view_height).unwrap_or(DEFAULT_VIEWHEIGHT);
            self.camera.position = Vec3::from(origin) + Vec3::Z * height as f32;
        }
        // Third person (`chase_active`, H): behind the eyes, as in a
        // local game; the body shows ([`netview::View::chase`]).
        if self.third_person {
            self.camera.position = chase_camera(self.camera.position, self.camera.forward(), &trace);
        }
        // The projectiles fly, as `projectile_draw` moves them, through
        // the world and its movers (`MOVE_WORLDONLY`), and leave trails.
        let point_trace = |a: Vec3, b: Vec3| {
            let t = movers.trace_mask(collision, a, b, Vec3::ZERO, Vec3::ZERO, CONTENTS_SOLID);
            (t.fraction, Vec3::from(t.end), Vec3::from(t.normal), t.start_solid)
        };
        let s = &mut net.connection.joined.session;
        let time = s.state.clock.time;
        let trails = s.projectiles.update(time, &s.stats.0, &point_trace);
        if let Some((particles, _)) = &mut self.particles {
            let underwater = |p: Vec3| collision.point_contents(p.into()) & (CONTENTS_WATER | CONTENTS_SLIME) != 0;
            for (effect, from, to, velocity) in trails {
                particles.trail(effect, from, to, velocity, underwater(to));
            }
            // `EF_FLAME` on any entity that carries it (a map's burning
            // props), as `CL_UpdateNetworkEntity`: the frame's duration,
            // at most 0.1 s, as the count.
            let flaming: Vec<u32> = s.state.entities.iter().filter(|(_, e)| e.active && e.effects & EF_FLAME != 0).map(|(n, _)| *n).collect();
            for n in flaming {
                if let Some((origin, _)) = s.state.placed(n) {
                    let at = Vec3::from(origin);
                    particles.effect_count("EF_FLAME", at, Vec3::ZERO, underwater(at), dt.min(0.1));
                }
            }
            let particle_trace = |a: Vec3, b: Vec3| {
                let t = movers.trace_mask(collision, a, b, Vec3::ZERO, Vec3::ZERO, CONTENTS_SOLID);
                (t.fraction, Vec3::from(t.end), Vec3::from(t.normal), t.start_solid)
            };
            let in_liquid = |p: Vec3| collision.point_contents(p.into()) & CONTENTS_LIQUID != 0;
            let stains = particles.update(dt, &particle_trace, &in_liquid);
            if let Some((decals, _)) = &mut self.decals {
                stains.into_iter().for_each(|s| decals.put(s));
            }
        }
        self.blend.fade(dt);
        self.net_sounds(dt);
    }

    /// The server's sounds (`CL_ParseStartSoundPacket`, `svc_stopsound`,
    /// `CL_ParseStaticSound`): an entity's sounds follow it, your own
    /// play unspatialised (as the view entity's), and all are heard from
    /// the view, halved out of its PVS. Not yet: the playback speed.
    fn net_sounds(&mut self, dt: f32) {
        let Some(net) = &mut self.net else { return };
        let s = &mut net.connection.joined.session;
        let events = std::mem::take(&mut s.events);
        let names = s.info.as_ref().map(|i| i.sounds.as_slice()).unwrap_or_default();
        let name = |index: u32| index.checked_sub(1).and_then(|i| names.get(i as usize));
        let view = s.view_entity;
        let entity = |n: u32| if n == view { audio::VIEW_ENTITY } else { NET_SOUNDS + n };
        for event in events {
            match event {
                client::Message::Sound(snd) => {
                    if let Some(n) = name(snd.sound) {
                        // Your own landing or splash, as offline.
                        if snd.entity == s.own_entity && s.own_entity != 0 {
                            haptics::sound(n, self.config.vibrate);
                        }
                        let at = s.state.placed(snd.entity).map_or(Vec3::from(snd.origin), |(o, _)| Vec3::from(o));
                        let at = if snd.entity == 0 { Vec3::from(snd.origin) } else { at };
                        let e = if snd.entity == 0 { audio::WORLD } else { entity(snd.entity) };
                        self.sounds.play(e, snd.channel, n, at, snd.volume as f32 / 255.0, snd.attenuation);
                    }
                }
                client::Message::StopSound(v) => self.sounds.stop(entity(v >> 3), (v & 7) as i32),
                client::Message::Damage(armor, blood, _) => Self::took_damage(&mut self.blend, self.config.vibrate, armor, blood),
                // `CL_ParsePointParticles`: the effect `count` times, its
                // decals and flashes; `CL_ParseTrailParticles`: a trail.
                client::Message::PointParticles(effect, origin, velocity, count) => {
                    let (Some(name), Some((particles, _))) = (net.effect_names.get(effect as usize), &mut self.particles) else { continue };
                    let at = Vec3::from(origin);
                    let underwater = self.map.collision.point_contents(origin) & (CONTENTS_WATER | CONTENTS_SLIME) != 0;
                    let spawned = particles.effect_count(name, at, Vec3::from(velocity), underwater, count as f32);
                    if let Some((decals, _)) = &mut self.decals {
                        let collision = &self.map.collision;
                        let surface = |s: Vec3, e: Vec3| {
                            let t = self.movers.trace_mask(collision, s, e, Vec3::ZERO, Vec3::ZERO, CONTENTS_SOLID);
                            (t.fraction, Vec3::from(t.end), Vec3::from(t.normal))
                        };
                        for mark in spawned.decals {
                            decals.add(mark, &surface);
                        }
                    }
                    self.flashes.extend(spawned.flashes);
                }
                // `print_read`: PRINT_CENTER (0) centred, PRINT_INFO (1) a
                // notify line, PRINT_CHAT (2) and PRINT_CHAT_SILENT (3)
                // chat lines, with and without the sound.
                client::Message::CsqcTemp(csqc::TempEvent::Print(kind, text, args)) => {
                    let now = self.started.elapsed().as_secs_f32();
                    let config = &self.config;
                    let text = chat::prepare(&text, &args, |command| chat::command_key(command, &config.keys_for(command), config.game_number("sbar_showbinds", 1.0) as i32));
                    let line = match kind {
                        0 => {
                            self.center.show(&text, now);
                            None
                        }
                        2 => Some(format!("\u{1}{text}\n")),
                        3 => Some(format!("\u{3}{text}\n")),
                        _ => Some(format!("{text}\n")),
                    };
                    for sound in line.map(|l| self.chat.print(&l, now)).unwrap_or_default() {
                        // `con_chatsound` (1): the beep.
                        if self.config.game_number("con_chatsound", 1.0) != 0.0 {
                            self.sounds.play(audio::WORLD, audio::CHAN_AUTO, sound.path(), self.camera.position, audio::VOL_BASE, audio::ATTN_NONE);
                        }
                    }
                }
                // `effect_hit_read`: you hurt someone this frame
                // (`world_frame_end`), heard alone, `cl_hitsound`.
                // `radio_read`: the server's radio, if `_radio` lets it.
                client::Message::CsqcTemp(csqc::TempEvent::Radio { url, play }) => {
                    let mut enabled = self.config.game_number("_radio", 1.0) != 0.0;
                    if self.radio.event(&url, play, &mut enabled) {
                        self.sounds.raise_muted_music();
                    }
                    if enabled {
                        self.config.set_game("_radio", "1".into());
                    }
                }
                client::Message::CsqcTemp(csqc::TempEvent::Hit) => {
                    if self.config.hit_sound {
                        self.sounds.play(audio::WORLD, audio::CHAN_AUTO, "misc/hit.wav", self.camera.position, audio::VOL_BASE, audio::ATTN_NONE);
                    }
                }
                // `svc_centerprint`.
                client::Message::CenterPrint(text) => self.center.show(&text, self.started.elapsed().as_secs_f32()),
                // `effect_impact_read`: the effect off the wall (its normal
                // within 16 units along the force, else against the force),
                // and the sound 2 units off it.
                client::Message::CsqcTemp(csqc::TempEvent::Impact { kind, silent, origin, force, team }) => {
                    let Some(look) = netimpact::look(kind, team) else { continue };
                    let org = Vec3::from(origin);
                    let dir = netimpact::decompress_direction(force).normalize_or_zero();
                    let collision = &self.map.collision;
                    let t = self.movers.trace_mask(collision, org - dir * 16.0, org + dir * 16.0, Vec3::ZERO, Vec3::ZERO, CONTENTS_SOLID);
                    let backoff = if t.fraction < 1.0 && look.wall_normal { Vec3::from(t.normal) } else { -dir };
                    if !silent && let Some((sound, attenuation)) = netimpact::sound(kind, random(&mut self.rng)) {
                        self.sounds.play(audio::WORLD, audio::CHAN_AUTO, sound, org + backoff * 2.0, audio::VOL_BASE, attenuation);
                    }
                    let Some((particles, _)) = &mut self.particles else { continue };
                    let at = org + backoff * look.offset;
                    let velocity = if look.moving { backoff * 1000.0 } else { Vec3::ZERO };
                    let underwater = collision.point_contents(at.into()) & (CONTENTS_WATER | CONTENTS_SLIME) != 0;
                    let spawned = particles.effect_count(&look.effect, at, velocity, underwater, look.count);
                    if let Some((decals, _)) = &mut self.decals {
                        let surface = |s: Vec3, e: Vec3| {
                            let t = self.movers.trace_mask(collision, s, e, Vec3::ZERO, Vec3::ZERO, CONTENTS_SOLID);
                            (t.fraction, Vec3::from(t.end), Vec3::from(t.normal))
                        };
                        for mark in spawned.decals {
                            decals.add(mark, &surface);
                        }
                    }
                    self.flashes.extend(spawned.flashes);
                }
                // `zapper_lightning_read`: the secondary's lightning, a
                // shard explosion where it strikes, a flash where it leaves.
                client::Message::CsqcTemp(csqc::TempEvent::ZapperLightning(team, from, to)) => {
                    let (from, to) = (Vec3::from(from), Vec3::from(to));
                    if let Some((particles, _)) = &mut self.particles {
                        let index = netzapper::team_index(team);
                        let under = |p: Vec3| self.map.collision.point_contents(p.into()) & (CONTENTS_WATER | CONTENTS_SLIME) != 0;
                        particles.effect_count(&format!("RM_HG_PLASMA_SHARD_EXPLODE_TEAM{index}"), to, Vec3::ZERO, under(to), 1.0);
                        particles.trail(&format!("RM_LIGHTNING_TEAM{index}"), from, to, Vec3::ZERO, under(to));
                        particles.effect_count("electro_muzzleflash", from, (to - from).normalize_or_zero() * 1000.0, under(from), 1.0);
                    }
                    self.arcs.push((from, to, 1.0, netzapper::arc_texture(team)));
                }
                // `particles_nex_beam_read`: the muzzle flash, then the
                // beam from the gun to the hit (`nex_beam`; the old v2.3
                // beam only with `cl_particles_oldnexbeam`, off by
                // default).
                client::Message::CsqcTemp(csqc::TempEvent::NexBeam(from, to)) => {
                    let (from, to) = (Vec3::from(from), Vec3::from(to));
                    if let Some((particles, _)) = &mut self.particles {
                        let under = |p: Vec3| self.map.collision.point_contents(p.into()) & (CONTENTS_WATER | CONTENTS_SLIME) != 0;
                        particles.effect_count("nex_muzzleflash", from, (to - from).normalize_or_zero() * 1000.0, under(from), 1.0);
                        particles.trail("nex_beam", from, to, Vec3::ZERO, under(to));
                    }
                }
                // `particles_zcurve_read`: a bullet's trail, each segment
                // curved and drawn from the same start, as the game does.
                client::Message::CsqcTemp(csqc::TempEvent::ZCurve { effect, start, segments }) => {
                    let (Some(name), Some((particles, _))) = (net.effect_names.get(effect as usize), &mut self.particles) else { continue };
                    for (end, end_dz, speed) in segments {
                        for (from, to, velocity) in particles::zcurve(Vec3::from(start), Vec3::from(end), end_dz, speed, 5) {
                            let underwater = self.map.collision.point_contents(to.into()) & (CONTENTS_WATER | CONTENTS_SLIME) != 0;
                            particles.trail(name, from, to, velocity, underwater);
                        }
                    }
                }
                client::Message::TrailParticles(_, effect, start, end) => {
                    let (Some(name), Some((particles, _))) = (net.effect_names.get(effect as usize), &mut self.particles) else { continue };
                    let underwater = self.map.collision.point_contents(end) & (CONTENTS_WATER | CONTENTS_SLIME) != 0;
                    particles.trail(name, Vec3::from(start), Vec3::from(end), Vec3::ZERO, underwater);
                }
                client::Message::StaticSound(origin, sound, volume, attenuation) => {
                    if let Some(n) = name(sound) {
                        // The byte the server sent, then `distfade` from it
                        // as `S_StaticSound` takes it.
                        self.sounds.play_static_exact(n, origin.into(), volume as f32 / 255.0, attenuation as f32 / 64.0);
                    }
                }
                _ => {}
            }
        }
        // The projectiles' flight sounds (`projectile_loopsound`), on
        // their `CHAN_PROJECTILE`, until they go (`misc/null.wav`).
        for number in std::mem::take(&mut s.projectiles.removed) {
            self.sounds.stop(audio::PROJECTILES + number, netproj::CHANNEL);
        }
        for (number, p) in s.projectiles.list.iter_mut().filter(|(_, p)| !p.sounding && !p.silent) {
            p.sounding = true;
            if let Some(sound) = netproj::look(p.cnt).and_then(|l| l.sound) {
                self.sounds.play(audio::PROJECTILES + number, netproj::CHANNEL, sound, p.origin, audio::VOL_BASE, audio::ATTN_NORM);
            }
        }
        // The music the server asks for (the map's track, the
        // intermission's, the radio).
        for cd in std::mem::take(&mut s.music) {
            self.sounds.music(cd);
        }
        let server_time = s.state.clock.time;
        let sounds = &self.sounds;
        if let Some(cd) = self.radio.poll(&|f| sounds.has_music(f), server_time) {
            self.sounds.music(cd);
        }
        for pak in std::mem::take(&mut self.radio.ready) {
            self.sounds.mount_pk3(&pak);
        }
        // The server's text: chat lines with their sound, to you alone.
        let now = self.started.elapsed().as_secs_f32();
        for text in std::mem::take(&mut s.prints) {
            let beep = self.config.game_number("con_chatsound", 1.0) != 0.0;
            for sound in self.chat.print(&text, now) {
                if beep {
                    self.sounds.play(audio::WORLD, audio::CHAN_AUTO, sound.path(), self.camera.position, audio::VOL_BASE, audio::ATTN_NONE);
                }
            }
        }
        // The zapper's beam and shield loops (`zapper_read`), on
        // `CHAN_PROJECTILE`, until they go.
        for number in std::mem::take(&mut s.zappers.removed) {
            self.sounds.stop(audio::PROJECTILES + number, netproj::CHANNEL);
        }
        for (number, z) in s.zappers.list.iter_mut().filter(|(_, z)| !z.sounding) {
            z.sounding = true;
            let sound = if z.shield { "weapons/zapper_shield_loop.wav" } else { "weapons/zapper_fly.wav" };
            let origin = z.drawn(&netzapper::View { origin: Vec3::ZERO, forward: Vec3::X, right: Vec3::NEG_Y, up: Vec3::Z, entity: 0, third_person: true }, s.state.clock.time).end;
            self.sounds.play(audio::PROJECTILES + number, netproj::CHANNEL, sound, origin, audio::VOL_BASE, audio::ATTN_NORM);
        }
        // `zapper_draw`'s particles where the beam ends and leaves,
        // `frametime * 300` a frame.
        if let Some((particles, _)) = &mut self.particles {
            let forward = self.camera.forward();
            let right = forward.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::NEG_Y);
            let up = right.cross(forward).normalize_or(Vec3::Z);
            let view = netzapper::View { origin: self.camera.position, forward, right, up, entity: s.view_entity, third_person: self.third_person };
            let under = |p: Vec3| self.map.collision.point_contents(p.into()) & (CONTENTS_WATER | CONTENTS_SLIME) != 0;
            for z in s.zappers.list.values() {
                let d = z.drawn(&view, s.state.clock.time);
                let index = netzapper::team_index(z.team);
                // A beam's sparks come out of the wall, a shield's at its tip.
                let end = d.end - d.impact_velocity;
                particles.effect_count(&format!("RM_ZAPPER_TEAM{index}"), end, d.impact_velocity, under(end), dt * 300.0);
                particles.effect_count(&format!("RM_ZAPPER_MUZZLEFLASH_TEAM{index}"), d.start, d.muzzle_velocity, under(d.start), dt * 300.0);
            }
        }
        // The sounds follow their entities.
        let origins: std::collections::HashMap<u32, Vec3> = s
            .state
            .entities
            .iter()
            .filter(|(n, e)| e.active && **n != view)
            .filter_map(|(n, _)| Some((NET_SOUNDS + n, Vec3::from(s.state.placed(*n)?.0))))
            .chain(s.projectiles.list.iter().map(|(n, p)| (audio::PROJECTILES + n, p.origin)))
            .collect();
        self.sounds.move_entities(&origins);
        let forward = self.camera.forward();
        let right = forward.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::NEG_Y);
        let listener = audio::Listener { origin: self.camera.position, forward, right };
        let bsp = &self.map.bsp;
        let here = bsp.cluster_at(listener.origin.into());
        let audible = |p: Vec3| {
            let there = bsp.cluster_at(p.into());
            here < 0 || there < 0 || bsp.visibility.bits.is_empty() || bsp.visibility.can_see(here, there)
        };
        self.sounds.update(listener, &audible);
    }

    /// Whether the map editor is at work: a `.map` opened, flying.
    fn editing(&self) -> bool {
        self.editor.is_some() && self.player.is_none() && self.net.is_none()
    }

    /// The map editor's keys (`editor`), before the binds: whether `code`
    /// was one. Every change is written into the `.map` at once.
    fn edit_key(&mut self, code: KeyCode) -> bool {
        if !self.editing() {
            return false;
        }
        let (eye, dir) = (self.camera.position, self.camera.forward());
        // Along the view, flattened to the nearest axis.
        let ahead = if dir.x.abs() > dir.y.abs() { Vec3::X * dir.x.signum() } else { Vec3::Y * dir.y.signum() };
        let left = Vec3::Z.cross(ahead);
        match code {
            KeyCode::KeyV => {
                let follow = !editor::FOLLOW.fetch_xor(true, std::sync::atomic::Ordering::Relaxed);
                println!("map editor: {} the file's changes", if follow { "following" } else { "not following" });
                return true;
            }
            KeyCode::KeyN => {
                self.editor_panel_request = true;
                return true;
            }
            KeyCode::KeyB => {
                self.editor_add_box();
                return true;
            }
            KeyCode::NumpadAdd | KeyCode::NumpadSubtract => {
                self.editor_resize(if code == KeyCode::NumpadAdd { 1.0 } else { -1.0 });
                return true;
            }
            _ => {}
        }
        let Some(e) = &mut self.editor else { return false };
        let result = match code {
            KeyCode::KeyG => {
                if e.toggle_grab(eye) {
                    e.write_selection()
                } else {
                    Ok(())
                }
            }
            // An entity turns 15 degrees, a brush a quarter turn.
            KeyCode::KeyR | KeyCode::KeyT => {
                let left = code == KeyCode::KeyR;
                if e.brush().is_some() {
                    e.turn_brush(if left { 1 } else { -1 }).map(|_| ())
                } else if e.turn(if left { editor::TURN } else { -editor::TURN }) {
                    e.write_selection()
                } else {
                    Ok(())
                }
            }
            KeyCode::PageUp | KeyCode::PageDown | KeyCode::ArrowUp | KeyCode::ArrowDown | KeyCode::ArrowLeft | KeyCode::ArrowRight => {
                let delta = match code {
                    KeyCode::PageUp => Vec3::Z,
                    KeyCode::PageDown => -Vec3::Z,
                    KeyCode::ArrowUp => ahead,
                    KeyCode::ArrowDown => -ahead,
                    KeyCode::ArrowLeft => left,
                    _ => -left,
                } * editor::GRID;
                if e.nudge(delta) { e.write_selection() } else { Ok(()) }
            }
            // Enter selects as a click does.
            KeyCode::Enter | KeyCode::NumpadEnter => {
                self.command("+attack", true, false);
                self.command("+attack", false, false);
                return true;
            }
            KeyCode::Insert => e.duplicate(),
            KeyCode::Delete => e.delete(),
            KeyCode::Backspace => e.undo(),
            _ => return false,
        };
        if let Err(err) = result {
            eprintln!("map editor: cannot write {}: {err}", e.path.display());
        }
        true
    }

    /// What the map editor shows over the game ([`EditorView`]): the
    /// selection and what the crosshair is on, as edges on the screen
    /// (cut where they pass behind the eye).
    pub fn editor_view(&self) -> Option<EditorView> {
        if !self.editing() {
            return None;
        }
        let e = self.editor.as_ref()?;
        let aspect = self.renderer.as_ref().map_or(16.0 / 9.0, |r| r.aspect());
        let view_proj = self.camera.view_proj(aspect);
        const NEAR_W: f32 = 1.0;
        let project = |edges: Vec<(Vec3, Vec3, bool)>| -> Vec<([f32; 2], [f32; 2], bool)> {
            edges
                .into_iter()
                .filter_map(|(a, b, side)| {
                    let (mut ca, mut cb) = (view_proj * a.extend(1.0), view_proj * b.extend(1.0));
                    if ca.w < NEAR_W && cb.w < NEAR_W {
                        return None;
                    }
                    // The part in front of the eye.
                    if ca.w < NEAR_W {
                        ca = ca + (cb - ca) * ((NEAR_W - ca.w) / (cb.w - ca.w));
                    } else if cb.w < NEAR_W {
                        cb = cb + (ca - cb) * ((NEAR_W - cb.w) / (ca.w - cb.w));
                    }
                    Some(([ca.x / ca.w, ca.y / ca.w], [cb.x / cb.w, cb.y / cb.w], side))
                })
                .collect()
        };
        let (edges, selected) = e.outline().map_or((Vec::new(), None), |(edges, text)| {
            let grabbed = if e.grab.is_some() { " ✋" } else { "" };
            (project(edges), Some(format!("{text}{grabbed}")))
        });
        // Not while carrying: the aim is then where it goes.
        let aimed = e.aim(self.camera.position, self.camera.forward()).filter(|a| e.grab.is_none() && Some(*a) != e.selected);
        // Its class, and a brush's texture there: the card says the rest
        // once selected.
        let short = |a: editor::Selected, text: String| {
            let class = text.split("  ").next().unwrap_or_default().to_string();
            match a {
                editor::Selected::Brush { .. } => format!("{class} · {}", text.rsplit("  ").next().unwrap_or_default()),
                editor::Selected::Point(_) => class,
            }
        };
        let (hover_edges, hover) = aimed.and_then(|a| Some((a, e.outline_of(a)?))).map_or((Vec::new(), None), |(a, (edges, text))| (project(edges), Some(short(a, text))));
        let keys = e.keys().into_iter().filter(|(k, _)| !k.eq_ignore_ascii_case("classname")).collect();
        Some(EditorView { edges, selected, hover_edges, hover, dirty: e.dirty, keys })
    }

    /// Where the crosshair meets the world: the point and the surface's
    /// normal; `None` past 8192 units.
    fn aimed_surface(&self) -> Option<(Vec3, Vec3)> {
        let (eye, dir) = (self.camera.position, self.camera.forward());
        let t = self.movers.trace_mask(&self.map.collision, eye, eye + dir * 8192.0, Vec3::ZERO, Vec3::ZERO, CONTENTS_SOLID);
        (t.fraction < 1.0).then(|| (Vec3::from(t.end), Vec3::from(t.normal)))
    }

    /// Add a box brush where the crosshair meets the world (256 units
    /// ahead, standing there, when it meets nothing near), and select it.
    pub fn editor_add_box(&mut self) {
        let (eye, dir) = (self.camera.position, self.camera.forward());
        let (hit, normal) = self.aimed_surface().unwrap_or((eye + dir * 256.0, Vec3::Z));
        if let Some(e) = &mut self.editor
            && let Err(err) = e.add_box(hit, normal)
        {
            eprintln!("map editor: cannot write {}: {err}", e.path.display());
        }
    }

    /// Push the selected brush's aimed side out (`steps` > 0) or in, by
    /// grid steps; whether there was one to push.
    fn editor_resize(&mut self, steps: f32) -> bool {
        if !self.editing() {
            return false;
        }
        let Some(e) = &mut self.editor else { return false };
        if e.brush().is_none() {
            return false;
        }
        match e.resize(steps * editor::GRID) {
            Ok(true) => {}
            Ok(false) => println!("map editor: the brush would vanish"),
            Err(err) => eprintln!("map editor: cannot write {}: {err}", e.path.display()),
        }
        true
    }

    /// The textures the map editor offers: name, picture.
    pub fn editor_textures(&self) -> &[(String, String)] {
        self.editor.as_ref().map_or(&[], |e| &e.textures)
    }

    /// A texture's picture from the game's files (the map's folder too).
    pub fn editor_picture(&self, image: &str) -> Option<rexuiz_assets::image::Image> {
        rexuiz_assets::image::load(self.sounds.files(), image)
    }

    /// The map editor's selected brush's aimed side's texture.
    pub fn editor_side_texture(&self) -> Option<String> {
        let (b, side, _) = self.editor.as_ref()?.brush()?;
        Some(b.sides.get(side?)?.texture.clone())
    }

    /// Give the selected brush's aimed side (or all its sides) `texture`.
    pub fn editor_set_texture(&mut self, texture: &str, whole: bool) {
        if let Some(e) = &mut self.editor
            && let Err(err) = e.set_texture(texture, whole)
        {
            eprintln!("map editor: cannot write {}: {err}", e.path.display());
        }
    }

    /// The map editor's text when it changed since the last call: build
    /// the map again from it.
    pub fn take_editor_change(&mut self) -> Option<String> {
        let e = self.editor.as_mut()?;
        std::mem::take(&mut e.changed).then(|| e.text.clone())
    }

    /// The map editor, given to the game built again from its text.
    pub fn take_editor(&mut self) -> Option<editor::Editor> {
        self.editor.take()
    }

    /// Take `editor` (with its undo, selection and unsaved changes) in
    /// place of the one opened with the map; its texture list stays.
    pub fn put_editor(&mut self, mut editor: editor::Editor) {
        if let Some(e) = &self.editor {
            editor.textures.clone_from(&e.textures);
        }
        editor.changed = false;
        self.editor = Some(editor);
    }

    /// Save the map editor's text into its `.map`; the file's path.
    pub fn editor_save(&mut self) -> Option<std::path::PathBuf> {
        let e = self.editor.as_mut()?;
        match e.write() {
            Ok(()) => {
                println!("map editor: saved {}", e.path.display());
                Some(e.path.clone())
            }
            Err(err) => {
                eprintln!("map editor: cannot write {}: {err}", e.path.display());
                None
            }
        }
    }

    /// What the map editor makes of its file read again after a change
    /// on disk ([`EditorFile`]).
    pub fn editor_file(&self, text: &str) -> EditorFile {
        match &self.editor {
            None => EditorFile::Other,
            Some(e) if e.is_saved_text(text) => EditorFile::Ours,
            Some(e) if e.dirty => EditorFile::Conflict,
            Some(_) => EditorFile::Other,
        }
    }

    /// N pressed in the map editor, once.
    pub fn take_editor_panel_request(&mut self) -> bool {
        std::mem::take(&mut self.editor_panel_request)
    }

    /// For the editor's panel: the selection (its number in the file),
    /// its class and keys; `None` when the editor is not at work.
    pub fn editor_keys(&self) -> Option<(Option<editor::Selected>, Vec<(String, String)>)> {
        if !self.editing() {
            return None;
        }
        let e = self.editor.as_ref()?;
        Some((e.selected, e.keys()))
    }

    /// Give the selection these keys ([`editor::Editor::set_keys`]).
    pub fn editor_apply_keys(&mut self, keys: &[(String, String)]) {
        if let Some(e) = &mut self.editor
            && let Err(err) = e.set_keys(keys)
        {
            eprintln!("map editor: cannot write {}: {err}", e.path.display());
        }
    }

    /// Add an entity of `class` where the crosshair meets the world (256
    /// units ahead when it meets nothing near), and select it.
    pub fn editor_add(&mut self, class: &str) {
        let (eye, dir) = (self.camera.position, self.camera.forward());
        let origin = self.aimed_surface().map_or_else(|| editor::snap(eye + dir * 256.0), |(hit, normal)| editor::place(class, hit, normal));
        if let Some(e) = &mut self.editor {
            match e.add(class, origin) {
                Ok(()) => println!("map editor: {class} added at {origin}"),
                Err(err) => eprintln!("map editor: cannot write {}: {err}", e.path.display()),
            }
        }
    }

    pub fn set_editor_selected(&mut self, selected: Option<editor::Selected>) {
        if let Some(e) = &mut self.editor {
            e.select(selected);
        }
    }

    /// Fly the view to see the box `lo`..`hi` ([`editor::view_of`]), in
    /// [`editor::FOLLOW_TIME`] seconds; not while walking.
    pub fn fly_to(&mut self, lo: Vec3, hi: Vec3) {
        if self.player.is_some() {
            return;
        }
        let c = &self.camera;
        let to = editor::view_of(lo, hi, c.position);
        self.camera_flight = Some(((c.position, c.yaw, c.pitch), to, 0.0));
    }

    /// `edges` on the screen (from -1 to 1, y up), cut where they pass
    /// behind the eye.
    pub fn project_edges(&self, edges: &[(Vec3, Vec3)]) -> Vec<([f32; 2], [f32; 2])> {
        let aspect = self.renderer.as_ref().map_or(16.0 / 9.0, |r| r.aspect());
        let view_proj = self.camera.view_proj(aspect);
        const NEAR_W: f32 = 1.0;
        edges
            .iter()
            .filter_map(|(a, b)| {
                let (mut ca, mut cb) = (view_proj * a.extend(1.0), view_proj * b.extend(1.0));
                if ca.w < NEAR_W && cb.w < NEAR_W {
                    return None;
                }
                if ca.w < NEAR_W {
                    ca = ca + (cb - ca) * ((NEAR_W - ca.w) / (cb.w - ca.w));
                } else if cb.w < NEAR_W {
                    cb = cb + (ca - cb) * ((NEAR_W - cb.w) / (ca.w - cb.w));
                }
                Some(([ca.x / ca.w, ca.y / ca.w], [cb.x / cb.w, cb.y / cb.w]))
            })
            .collect()
    }

    fn update(&mut self, dt: f32) {
        // On the way to what changed: eased, the shorter way round.
        if let Some(((p0, y0, t0), (p1, y1, t1), k)) = self.camera_flight.as_mut() {
            *k = (*k + dt / editor::FOLLOW_TIME).min(1.0);
            let e = *k * *k * (3.0 - 2.0 * *k);
            let turn = (*y1 - *y0 + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
            self.camera.position = p0.lerp(*p1, e);
            self.camera.yaw = *y0 + turn * e;
            self.camera.pitch = *t0 + (*t1 - *t0) * e;
            if *k >= 1.0 || self.player.is_some() {
                self.camera_flight = None;
            }
        }
        // A grabbed entity follows the view.
        if self.editing() {
            let (eye, dir) = (self.camera.position, self.camera.forward());
            if let Some(e) = &mut self.editor {
                e.follow(eye, dir);
            }
        }
        // The zoom (`view_fov_calculate`): `+zoom`, or the Nex's secondary.
        let (weapon, attack2_allowed) = match &self.net {
            Some(net) => {
                let s = &net.connection.joined.session;
                // Before the server's init message the QuakeC's flag is
                // still 0: no secondary zoom.
                (nethud::status(&s.stats.0, &s.weapon_list, s.state.clock.time as f32).current, s.init_flags.is_some_and(|f| f & 16 == 0))
            }
            None => (self.arsenal.wanted().to_string(), true),
        };
        let c = &self.config;
        self.nex_zooming = zoom::wanted(false, &weapon, self.fire.1, attack2_allowed, c.nex_zoom_disabled);
        let zooming = self.zoom_held || self.nex_zooming;
        self.zoom.step(zooming, dt, zoom::factor(c.zoom_factor), zoom::speed(c.zoom_speed));
        self.camera.fov_y = self.zoom.fov_y(c.fov);
        // The aim slows with the zoom (`setsensitivityscale`, the mouse's
        // in the game; the phone's and the Joy-Cons' here too).
        let aim = self.zoom.sensitivity_scale(c.zoom_sensitivity);
        // The phone's turn (Android), while the game has the input; taken
        // either way, so the view does not jump when it gets it back.
        gyro::set_enabled(self.config.gyro);
        let turn = gyro::take();
        if self.captured && self.config.gyro {
            let sign = if self.config.gyro_invert { -1.0 } else { 1.0 };
            self.camera.yaw += turn.yaw * self.config.gyro_sensitivity * aim;
            self.camera.pitch = (self.camera.pitch + sign * turn.pitch * self.config.gyro_sensitivity * aim).clamp(-1.55, 1.55);
        }
        // The touch controls (`VID_TouchscreenInMove`): their buttons'
        // commands, their walk, their turn (degrees, Quake's pitch down).
        if self.captured && !self.touch_areas.is_empty() {
            let console = glam::Vec2::new(hud::CONSOLE_HEIGHT * self.renderer.as_ref().map_or(4.0 / 3.0, Renderer::aspect), hud::CONSOLE_HEIGHT);
            let frame = self.touch.frame(&self.touch_areas, &self.config.touch_settings(), console);
            self.camera.yaw += frame.turn.y.to_radians() * aim;
            self.camera.pitch = (self.camera.pitch - frame.turn.x.to_radians() * aim).clamp(-1.55, 1.55);
            for (command, pressed) in &frame.commands {
                self.command(command, *pressed, false);
            }
            if frame.menu {
                self.console_requests.push("togglemenu".into());
            }
            self.touch_moves = frame.moves;
            self.touch_pics = frame.pics;
        } else {
            self.touch_moves = glam::Vec2::ZERO;
            self.touch_pics.clear();
        }
        // The Joy-Cons' turn, the same way.
        let (yaw, pitch) = joycon::take_turn(self.config.joycon_axis);
        if self.captured {
            let sign = if self.config.joycon_invert { -1.0 } else { 1.0 };
            self.camera.yaw += yaw * self.config.joycon_sensitivity * aim;
            self.camera.pitch = (self.camera.pitch + sign * pitch * self.config.joycon_sensitivity * aim).clamp(-1.55, 1.55);
        }
        // `zapper_lightning_arc_draw`: alpha down by 3 a second.
        self.arcs.retain_mut(|a| {
            a.2 -= dt * 3.0;
            a.2 >= 0.0
        });
        // On a server, the server runs the game; the impacts' light
        // flashes still fade here, or they would stay lit for ever.
        if self.net.is_some() {
            self.flashes.retain_mut(|f| f.update(dt));
            // Marks on walls stay `cl_decals_time` then fade, online too.
            if let Some((decals, _)) = &mut self.decals {
                decals.update(dt);
            }
            self.update_net(dt);
            return;
        }
        // Offline, what armour and health were lost since the last frame
        // is a hit, as online.
        let now = (self.health.armor.max(0.0), self.health.health.max(0.0));
        let (armor, blood) = (self.felt.0 - now.0, self.felt.1 - now.1);
        self.felt = now;
        if armor.max(0.0) + blood.max(0.0) >= 1.0 {
            Self::took_damage(&mut self.blend, self.config.vibrate, armor.max(0.0).round() as i32, blood.max(0.0).round() as i32);
        }
        // The standing players regenerate, die and come back.
        self.update_figures(dt);
        self.update_debris(dt);
        let k = &self.keys;
        let axis = |pos: bool, neg: bool| f32::from(u8::from(pos)) - f32::from(u8::from(neg));
        let steps = (dt / MAX_STEP).ceil().max(1.0);
        if self.player.is_none() {
            for _ in 0..steps as u32 {
                self.movers.update(dt / steps, None, &self.map.collision);
                self.items.update(dt / steps, None, &mut self.inventory, &mut self.health, &self.health_params);
            }
        }
        // `g_forced_respawn`: back at your spawn point, the one left free.
        if self.player.is_some() && self.health.respawn_due(&self.health_params) {
            let (origin, angle) = self.map.spawn_point().unwrap_or(([0.0; 3], 0.0));
            self.player = Some(Player::new(Vec3::from(origin) + Vec3::Z));
            self.camera.yaw = angle.to_radians();
            self.camera.pitch = 0.0;
            self.health = Health::spawn(&self.health_params);
            self.player_fire.put_out();
            self.inventory = pickups::Inventory::start();
            self.arsenal = weapons::Arsenal::new(PLAYER_WEAPON, &self.weapon_params);
            self.portals.clear();
            self.ladder_time = 0.0;
            println!("respawned");
        }
        if let Some(player) = &mut self.player {
            let collision = &self.map.collision;
            let contents = |p: Vec3| collision.point_contents(p.into());
            let dead = self.health.is_dead();
            for _ in 0..steps as u32 {
                let movers = &self.movers;
                let trace = |s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3| movers.trace(collision, s, e, mins, maxs);
                let env = player::Env { trace: &trace, contents: &contents };
                // A dead player only falls.
                let input = if dead {
                    player::Input { yaw: self.camera.yaw, ..Default::default() }
                } else {
                    player::Input {
                        forward: if k.forward { FORWARD_SPEED } else { 0.0 } - if k.back { BACK_SPEED } else { 0.0 } + self.touch_moves.x,
                        side: SIDE_SPEED * axis(k.right, k.left) + self.touch_moves.y,
                        yaw: self.camera.yaw,
                        pitch: self.camera.pitch,
                        jump: k.up,
                        crouch: k.down,
                        ladder: self.ladder_time > 0.0,
                        hook: self.arsenal.hook_anchor(),
                    }
                };
                let step = dt / steps;
                player.frame(&input, step, &self.physics, &env);
                // Landing, jumping and running sound from you, the view
                // entity, on `CHAN_PLAYER`.
                let floor = trace(player.origin, player.origin - Vec3::Z, player::STAND_MINS, player.maxs());
                let frame = player_sounds::Frame {
                    dt: step,
                    on_ground: player.on_ground,
                    in_water: player.water_level > 0,
                    speed: player.velocity.length(),
                    jumped: player.jumped,
                    voiced: player.jump_voice,
                    ladder: self.ladder_time > 0.0,
                    dead,
                    floor_flags: if floor.fraction < 1.0 { floor.surface_flags } else { 0 },
                    max_speed: self.physics.max_speed,
                };
                let rng = &mut self.rng;
                for sound in self.move_sounds.frame(&frame, &self.move_sound_settings, &mut || random(rng)) {
                    if let Some(file) = sound.file(&self.voices, random(&mut self.rng)) {
                        haptics::sound(&file, self.config.vibrate);
                        self.sounds.play(audio::VIEW_ENTITY, audio::CHAN_PLAYER, &file, player.eye(), audio::VOL_BASE, audio::ATTN_NORM);
                    }
                }
                // The wall and double jumps' `smoke_ring`.
                for (at, dir, count) in player.smoke.into_iter().flatten() {
                    if let Some((particles, _)) = &mut self.particles {
                        let underwater = collision.point_contents(at.into()) & (CONTENTS_WATER | CONTENTS_SLIME) != 0;
                        particles.effect_count("smoke_ring", at, dir, underwater, count);
                    }
                }
                // `hook_pull_aiment`: the rope takes from a hooked player
                // half the speed it gave (twice that on the ground).
                if let Some(weapons::Target::Figure(i)) = self.arsenal.hooked_body()
                    && let Some(f) = self.figures.get_mut(i)
                {
                    let factor = if f.body.on_ground { 0.5 * HOOK_ONGROUND_PULLFACTOR } else { 0.5 };
                    f.body.velocity -= player.rope_pull * factor;
                    if player.rope_pull.z < 0.0 {
                        f.body.on_ground = false;
                    }
                }
                self.health.hooked = self.arsenal.hook_anchor().is_some();
                self.ladder_time -= step;
                let crushed = self.movers.update(step, Some(player), collision);
                self.health.damage(crushed, health::Cause::Crushed, &self.health_params);
                self.triggers.advance(step);
                let touch = self.triggers.touch(player, self.physics.gravity);
                if let Some((name, channel)) = &touch.sound {
                    self.sounds.play(audio::VIEW_ENTITY, *channel, name, player.eye(), audio::VOL_BASE, audio::ATTN_NORM);
                }
                if touch.ladder {
                    // `ladder_time = time + 0.1`.
                    self.ladder_time = 0.1;
                }
                if let Some(dmg) = touch.hurt {
                    self.health.hurt_trigger(dmg, &self.health_params);
                }
                if let Some(triggers::Event::Teleported { yaw, pitch }) = touch.event {
                    self.camera.yaw = yaw;
                    self.camera.pitch = pitch;
                }
                // Through your portals; `g_balance_porto_remove_on_death
                // 1` closes them once dead.
                let movers = &self.movers;
                let box_trace = |s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3, mask: i32| movers.trace_mask(collision, s, e, mins, maxs, mask);
                let world_trace = |s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3, mask: i32| collision.trace(s.into(), e.into(), mins.into(), maxs.into(), mask);
                let mut telefrags = Vec::new();
                if dead {
                    self.portals.clear();
                } else {
                    let view = Vec3::new(-self.camera.pitch.to_degrees(), self.camera.yaw.to_degrees(), 0.0);
                    let pp = &self.portal_params;
                    if let Some(jump) = self.portals.touch(player.origin, player::STAND_MINS, player.maxs(), player.velocity, view, pp, &box_trace) {
                        player.teleport(jump.origin, jump.velocity, triggers::TELEPORT_TIME);
                        self.camera.yaw = jump.view.y.to_radians();
                        self.camera.pitch = (-jump.view.x).to_radians();
                        if let (Some((from, to)), Some((particles, _))) = (jump.effects, &mut self.particles) {
                            for at in [from, to] {
                                let underwater = collision.point_contents(at.into()) & (CONTENTS_WATER | CONTENTS_SLIME) != 0;
                                particles.effect("teleport", at, Vec3::ZERO, underwater);
                            }
                        }
                        // `teleport_death`: the living players there.
                        let (lo, hi) = jump.telefrag;
                        for (i, f) in self.figures.iter().enumerate() {
                            if Some(i) == self.own_figure || f.hidden || self.figure_health[i].is_dead() {
                                continue;
                            }
                            let (mins, maxs) = figure_box(f.origin, false);
                            if (mins - Vec3::ONE).cmple(hi).all() && (maxs + Vec3::ONE).cmpge(lo).all() {
                                telefrags.push(weapons::Hit { target: weapons::Target::Figure(i), damage: portals::TELEFRAG_DAMAGE, force: Vec3::ZERO, at: f.origin, weapon: None });
                                println!("player at spawn point {i} telefragged");
                            }
                        }
                    }
                }
                self.health.frame(step, player, &self.health_params);
                for _ in 0..self.inventory.tick(step) {
                    self.sounds.play(audio::VIEW_ENTITY, audio::CHAN_AUTO, pickups::POWEROFF_SOUND, player.eye(), audio::VOL_BASE, audio::ATTN_NORM);
                }
                for taken in self.items.update(step, Some(player), &mut self.inventory, &mut self.health, &self.health_params) {
                    println!("picked up {}", taken.classname);
                    // A weapon shows the weapon list (`weapon_give_to`).
                    if taken.classname.starts_with("weapon_") {
                        self.weapon_list_at = self.started.elapsed().as_secs_f32();
                    }
                    self.sounds.play(audio::VIEW_ENTITY, audio::CHAN_AUTO, taken.sound, player.eye(), audio::VOL_BASE, audio::ATTN_NORM);
                }
                // Shots: through brushes and movers, at the standing
                // players still alive and at yourself (for splash).
                let movers = &self.movers;
                let world = |s: Vec3, e: Vec3| {
                    let t = movers.trace_mask(collision, s, e, Vec3::ZERO, Vec3::ZERO, CONTENTS_SOLID);
                    (t.fraction, Vec3::from(t.end), Vec3::from(t.normal))
                };
                let mut bodies: Vec<weapons::Body> = self
                    .figures
                    .iter()
                    .enumerate()
                    .filter(|(i, f)| Some(*i) != self.own_figure && !f.hidden)
                    .map(|(i, f)| {
                        // Corpses can be shot too (`player_corpse_damage`).
                        let (mins, maxs) = figure_box(f.origin, self.figure_health[i].is_dead());
                        weapons::Body {
                            target: weapons::Target::Figure(i),
                            mins,
                            maxs,
                            center: (mins + maxs) * 0.5,
                            corpse: self.figure_health[i].is_dead(),
                            armored: self.figure_health[i].armor > 0.0,
                            burning: self.figure_fire[i].burning(),
                        }
                    })
                    .collect();
                if !dead {
                    bodies.push(weapons::Body {
                        target: weapons::Target::Player,
                        mins: player.origin + player::STAND_MINS,
                        maxs: player.origin + player.maxs(),
                        center: player.eye(),
                        corpse: false,
                        armored: self.health.armor > 0.0,
                        burning: self.player_fire.burning(),
                    });
                }
                let aim = (!dead).then(|| weapons::Aim {
                    eye: player.eye(),
                    forward: self.camera.forward(),
                    velocity: player.velocity,
                    crouching: player.crouched && player.on_ground,
                    crouch_key: k.down,
                });
                let liquid = |p: Vec3| collision.point_contents(p.into()) & CONTENTS_LIQUID != 0;
                let sky = |s: Vec3, e: Vec3| {
                    movers.trace_mask(collision, s, e, Vec3::ZERO, Vec3::ZERO, CONTENTS_SOLID).surface_flags & SURF_NOIMPACT != 0
                };
                self.arsenal.porto_flying = self.portals.flying();
                self.arsenal.strength = self.inventory.powerups.iter().any(|&(name, left)| name == "strength" && left > 0.0);
                let mut hits = self.arsenal.think(
                    step,
                    self.fire.0,
                    self.fire.1,
                    aim,
                    &mut self.inventory.ammo,
                    &self.weapon_params,
                    self.physics.gravity,
                    &world,
                    &bodies,
                    &liquid,
                    &sky,
                );
                hits.extend(telefrags);
                // `weapon_score_fires`, before the hits they make.
                for (weapon, shots) in self.arsenal.take_fired() {
                    self.scores.players[0].accuracy.fires(weapon, shots);
                }
                // The zapper's lightning fades from the screen in 1/3 s.
                self.arcs.extend(self.arsenal.take_lightning().into_iter().map(|(from, to)| (from, to, 1.0, HOOK_ROPE_TEXTURE)));
                // `zapper_draw`'s particles where the beam ends and leaves,
                // a count per second.
                if let (Some(hit), Some((particles, _))) = (self.arsenal.zapper_end(), &mut self.particles) {
                    let (start, end) = zapper_beam_ends(player.eye(), self.camera.forward(), self.weapon_params.zapper_shot_tag, hit, !self.third_person);
                    let v = (end - start).normalize_or_zero();
                    let under = |p: Vec3| collision.point_contents(p.into()) & (CONTENTS_WATER | CONTENTS_SLIME) != 0;
                    particles.effect_count("RM_ZAPPER_TEAM2", end - v, v, under(end - v), step * 300.0);
                    particles.effect_count("RM_ZAPPER_MUZZLEFLASH_TEAM2", start, Vec3::ZERO, under(start), step * 300.0);
                }
                for shot in self.arsenal.take_porto_shots() {
                    self.portals.throw(shot.origin, shot.velocity, shot.out, &self.portal_params);
                }
                let contents = |p: Vec3| collision.point_contents(p.into());
                self.portals.update(step, &self.portal_params, &box_trace, &world_trace, &contents, &bodies);
                for message in self.portals.take_messages() {
                    println!("{message}");
                }
                for (name, at) in self.portals.take_sounds() {
                    self.sounds.play(audio::WORLD, audio::CHAN_AUTO, name, at, audio::VOL_BASE, audio::ATTN_NORM);
                }
                // Fire set by the fireball, on the living only
                // (`fire_add_damage` refuses dead players).
                for burn in self.arsenal.take_burns() {
                    match burn.target {
                        weapons::Target::Player if !dead => {
                            self.player_fire.add(burn.damage, burn.seconds);
                        }
                        weapons::Target::Figure(i) if !self.figure_health[i].is_dead() => {
                            self.figure_fire[i].add(burn.damage, burn.seconds);
                        }
                        _ => {}
                    }
                }
                hits.extend(burn(step, player, &mut self.player_fire, &self.figures, &mut self.figure_fire, &bodies));
                // Every hit and fire here is yours (`attacker`): with the
                // strength, `powerup_strength_damage_mods_set`.
                if self.arsenal.strength {
                    weapons::strengthen(&mut hits, &self.weapon_params);
                }
                // Impact effects back off from the wall's normal; marks
                // only go on the static world.
                let surface = |s: Vec3, e: Vec3| {
                    let t = movers.trace_mask(collision, s, e, Vec3::ZERO, Vec3::ZERO, CONTENTS_SOLID);
                    (t.fraction, Vec3::from(t.end), Vec3::from(t.normal))
                };
                let static_surface = |s: Vec3, e: Vec3| {
                    let t = collision.trace(s.into(), e.into(), [0.0; 3], [0.0; 3], CONTENTS_SOLID);
                    (t.fraction, Vec3::from(t.end), Vec3::from(t.normal))
                };
                // Effects under water or slime use their `underwater` blocks.
                let underwater = |p: Vec3| collision.point_contents(p.into()) & (CONTENTS_WATER | CONTENTS_SLIME) != 0;
                for e in self.arsenal.take_effects() {
                    if let Some((particles, _)) = &mut self.particles {
                        particles.effect_count(e.name, e.at, e.velocity, underwater(e.at), e.count);
                    }
                }
                for c in self.arsenal.take_casings() {
                    self.debris.casing(&c);
                }
                for kind in self.arsenal.take_flash_models() {
                    let roll = random(&mut self.rng) * 360.0;
                    self.muzzle_flash = Some((kind, self.started.elapsed().as_secs_f32(), roll));
                }
                // `damage_radius` reaches the portals too, with your
                // strength.
                let scale = if self.arsenal.strength { self.weapon_params.strength_damage } else { 1.0 };
                for (at, splash) in self.arsenal.take_blasts() {
                    self.portals.blast(at, &splash, scale);
                }
                for (name, at, velocity, count) in self.portals.take_effects() {
                    if let Some((particles, _)) = &mut self.particles {
                        particles.effect_count(name, at, velocity, underwater(at), count);
                    }
                }
                for (name, at) in self.portals.take_sounds() {
                    self.sounds.play(audio::WORLD, audio::CHAN_AUTO, name, at, audio::VOL_BASE, audio::ATTN_NORM);
                }
                // Your weapon's sounds come from you, the view entity: full
                // volume, not spatialised.
                // Pain and death (`player_sound` on `CHAN_PAIN`).
                for voice in self.health.take_voices() {
                    if let Some(file) = self.voices.pick(voice.key(), random(&mut self.rng)) {
                        self.sounds.play(audio::VIEW_ENTITY, audio::CHAN_PAIN, &file, player.eye(), audio::VOL_BASE, audio::ATTN_NORM);
                    }
                }
                for s in self.arsenal.take_sounds() {
                    match (s.projectile, s.at) {
                        (Some(id), at) => self.sounds.play(audio::PROJECTILES + id, s.channel, s.name, at.unwrap_or(player.eye()), s.volume, s.attenuation),
                        (None, None) => self.sounds.play(audio::VIEW_ENTITY, s.channel, s.name, player.eye(), s.volume, s.attenuation),
                        (None, Some(at)) => self.sounds.play(audio::WORLD, audio::CHAN_AUTO, s.name, at, s.volume, s.attenuation),
                    }
                }
                let origins: std::collections::HashMap<u32, Vec3> =
                    self.arsenal.projectile_origins().map(|(id, at)| (audio::PROJECTILES + id, at)).collect();
                self.sounds.move_entities(&origins);
                // `EF_FLAME` on whoever burns: its count is per second.
                if let Some((particles, _)) = &mut self.particles {
                    for at in burning_origins(player, dead, self.player_fire, &self.figures, &self.figure_fire) {
                        particles.effect_count("EF_FLAME", at, Vec3::ZERO, underwater(at), step.min(0.1));
                    }
                }
                for impact in self.arsenal.take_impacts() {
                    let backoff = if impact.kind.uses_wall_normal() {
                        decals::backoff(impact.at, impact.backoff, &surface)
                    } else {
                        impact.backoff
                    };
                    let (effect, offset, moving) = impact.kind.effect();
                    let origin = impact.at + backoff * offset;
                    let velocity = if moving { backoff * 1000.0 } else { Vec3::ZERO };
                    // `vm_pointsound(sorg, ...)`, 2 units off the wall.
                    if let Some((name, attenuation)) = impact.kind.sound(random(&mut self.rng)) {
                        self.sounds.play(audio::WORLD, audio::CHAN_AUTO, name, impact.at + backoff * 2.0, audio::VOL_BASE, attenuation);
                    }
                    if let Some((particles, _)) = &mut self.particles {
                        let spawned = particles.effect_count(effect, origin, velocity, underwater(origin), impact.kind.count());
                        if let Some((decals, _)) = &mut self.decals {
                            for mark in spawned.decals {
                                decals.add(mark, &static_surface);
                            }
                        }
                        self.flashes.extend(spawned.flashes);
                    }
                }
                if let Some((particles, _)) = &mut self.particles {
                    // Rockets draw `TR_ROCKET` behind them, grenades
                    // `TR_KNIGHTSPIKE`.
                    for t in self.arsenal.take_trails() {
                        particles.trail(t.effect, t.from, t.to, t.velocity, underwater(t.to));
                    }
                    for (from, to, velocity) in self.portals.take_trails() {
                        particles.trail("TR_WIZSPIKE", from, to, velocity, underwater(to));
                    }
                    // `EF_STARDUST` of the way out, a count per second.
                    for portal in self.portals.portals().filter(|p| p.look == portals::Look::Out) {
                        particles.effect_count("EF_STARDUST", portal.origin, Vec3::ZERO, underwater(portal.origin), step.min(0.1));
                    }
                    // Bouncing particles stop at brushes and movers, not
                    // at players (`MOVE_NOMONSTERS`).
                    let particle_trace = |s: Vec3, e: Vec3| {
                        let t = movers.trace_mask(collision, s, e, Vec3::ZERO, Vec3::ZERO, CONTENTS_SOLID);
                        (t.fraction, Vec3::from(t.end), Vec3::from(t.normal), t.start_solid)
                    };
                    let in_liquid = |p: Vec3| collision.point_contents(p.into()) & CONTENTS_LIQUID != 0;
                    let stains = particles.update(step, &particle_trace, &in_liquid);
                    if let Some((decals, _)) = &mut self.decals {
                        stains.into_iter().for_each(|s| decals.put(s));
                    }
                } else {
                    self.arsenal.take_trails();
                    self.portals.take_trails();
                }
                if let Some((decals, _)) = &mut self.decals {
                    decals.update(step);
                }
                self.flashes.retain_mut(|f| f.update(step));
                let clock = self.started.elapsed().as_secs_f32();
                // Airshots, head shots and the like, judged before the hits
                // push anyone.
                for shot in self.arsenal.take_praises() {
                    let weapons::Target::Figure(i) = shot.target else { continue };
                    let f = &self.figures[i];
                    let flying = !f.body.on_ground && f.body.water_level == 0;
                    if (flying || !shot.needs_flying) && !f.is_corpse && !(shot.needs_alive && self.figure_health[i].is_dead()) {
                        let line = self.announcer.announce(clock, shot.sound);
                        say(&mut self.sounds, self.camera.position, line);
                    }
                }
                for hit in hits {
                    match hit.target {
                        // `hook_damage`; a broken grapple hurts you as your
                        // own shot (`damage(self.owner, …)`, so your self
                        // damage share applies once more).
                        weapons::Target::Grapple => {
                            if let Some(damage) = self.arsenal.damage_grapple(hit.damage, &self.weapon_params) {
                                let mut back = [weapons::Hit { target: weapons::Target::Player, damage, force: Vec3::ZERO, at: player.origin, weapon: None }];
                                if self.arsenal.strength {
                                    weapons::strengthen(&mut back, &self.weapon_params);
                                }
                                let damage = back[0].damage * self.weapon_params.self_damage;
                                let alive = !self.health.is_dead();
                                let (save, take) = self.health.damage(damage, health::Cause::OwnShot, &self.health_params);
                                if alive && let Some(sound) = self.debris.wound(player.origin, Vec3::ZERO, damage, debris::Wound::Alive { save, take }) {
                                    self.sounds.play(audio::VIEW_ENTITY, weapons::CHAN_PROJECTILE, sound, player.eye(), audio::VOL_BASE, audio::ATTN_NORM);
                                }
                            }
                        }
                        weapons::Target::Player => {
                            let wp = &self.weapon_params;
                            // Laser jumps are quieter; the weapon in hand
                            // stands for the one that fired.
                            let cause = if self.arsenal.current == "laser" { health::Cause::OwnLaser } else { health::Cause::OwnShot };
                            let alive = !self.health.is_dead();
                            let damage = hit.damage * wp.self_damage;
                            let (save, take) = self.health.damage(damage, cause, &self.health_params);
                            // Your own blood, and the impact on you.
                            if alive && let Some(sound) = self.debris.wound(hit.at, hit.force, damage, debris::Wound::Alive { save, take }) {
                                self.sounds.play(audio::VIEW_ENTITY, weapons::CHAN_PROJECTILE, sound, player.eye(), audio::VOL_BASE, audio::ATTN_NORM);
                            }
                            player.velocity += hit.force * wp.force_scale;
                            if hit.force.z > 0.0 {
                                player.on_ground = false;
                            }
                        }
                        weapons::Target::Figure(i) => {
                            let h = &mut self.figure_health[i];
                            let was_dead = h.is_dead();
                            // `weapon_score_hits`: a living player hit by
                            // one of your weapons.
                            if let Some(weapon) = hit.weapon
                                && !was_dead
                                && i + 1 < self.scores.players.len()
                            {
                                self.scores.players[0].accuracy.hits(weapon, hit.damage);
                            }
                            let wound = if was_dead {
                                // A gibbed corpse vanishes at the next
                                // figure update.
                                if h.corpse_damage(hit.damage, &self.health_params) {
                                    println!("corpse at spawn point {i} gibbed");
                                }
                                debris::Wound::Corpse
                            } else {
                                // You hurt them: you are their pusher.
                                h.pushed(&self.health_params);
                                let (save, take) = h.damage(hit.damage, health::Cause::Shot, &self.health_params);
                                debris::Wound::Alive { save, take }
                            };
                            if let Some(sound) = self.debris.wound(hit.at, hit.force, hit.damage, wound) {
                                self.sounds.play(audio::FIGURES + i as u32, weapons::CHAN_PROJECTILE, sound, hit.at, audio::VOL_BASE, audio::ATTN_NORM);
                            }
                            let coin = coin(&mut self.rng);
                            let f = &mut self.figures[i];
                            // Pushed like you (`damageforcescale 2`,
                            // copied to corpses).
                            f.body.velocity += hit.force * self.weapon_params.force_scale;
                            if hit.force.z > 0.0 {
                                f.body.on_ground = false;
                            }
                            if h.is_dead() && !was_dead {
                                println!("player at spawn point {i} killed");
                                if i + 1 < self.scores.players.len() {
                                    self.scores.frag(0, i + 1);
                                }
                                let line = self.announcer.frag(clock);
                                say(&mut self.sounds, self.camera.position, line);
                                f.start_dying(clock, coin);
                            } else if !h.is_dead() && clock > f.pain_until {
                                // pain1 or pain2 for half a second, not
                                // restarted before it ends.
                                f.pain_until = clock + 0.5;
                                f.scene = if coin { anim::PAIN1 } else { anim::PAIN2 };
                                f.started = clock;
                                f.posed = None;
                            }
                        }
                    }
                }
            }
            // Your body comes apart from your eyes.
            if self.health.gibbed && !self.own_gibbed {
                self.debris.splash(debris::Splash::Body, player.eye(), player.velocity, 1.0);
            }
            self.own_gibbed = self.health.gibbed;
            // A dead player's view drops to the floor.
            self.camera.position = if self.health.is_dead() { player.origin } else { player.eye() };
            if self.third_person {
                let trace = |a: Vec3, b: Vec3, mins: Vec3, maxs: Vec3| self.movers.trace(collision, a, b, mins, maxs);
                self.camera.position = chase_camera(player.eye(), self.camera.forward(), &trace);
            }
            // Sounds are heard from the view (`S_Update` with
            // `r_refdef.view.matrix`), halved out of its PVS.
            let forward = self.camera.forward();
            let right = forward.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::NEG_Y);
            let listener = audio::Listener { origin: self.camera.position, forward, right };
            let bsp = &self.map.bsp;
            let here = bsp.cluster_at(listener.origin.into());
            let audible = |p: Vec3| {
                let there = bsp.cluster_at(p.into());
                here < 0 || there < 0 || bsp.visibility.bits.is_empty() || bsp.visibility.can_see(here, there)
            };
            // The movers' starts and stops; their sounds follow them
            // (`cl_gameplayfix_soundsmovewithentities 1`).
            for s in self.movers.take_sounds() {
                let at = self.movers.movers[s.mover].sound_origin();
                self.sounds.play(audio::MOVERS + s.mover as u32, audio::CHAN_TRIGGER, &s.name, at, audio::VOL_BASE, audio::ATTN_NORM);
            }
            // `target_speaker_use`: the speakers a button or a trigger
            // named.
            for name in self.movers.take_used() {
                for (i, sp) in self.speakers.iter().enumerate().filter(|(_, sp)| sp.targetname.as_deref() == Some(name.as_str())) {
                    if let Some((volume, attenuation)) = speakers::dynamic_sound(sp.volume, sp.attenuation) {
                        self.sounds.play(audio::SPEAKERS + i as u32, audio::CHAN_TRIGGER, &sp.noise, sp.origin, volume, attenuation);
                    }
                }
            }
            let origins: std::collections::HashMap<u32, Vec3> =
                self.movers.movers.iter().enumerate().map(|(i, m)| (audio::MOVERS + i as u32, m.sound_origin())).collect();
            self.sounds.move_entities(&origins);
            // The items' respawns and countdowns, each from its item.
            for s in self.items.take_sounds() {
                self.sounds.play(audio::ITEMS + s.item as u32, audio::CHAN_TRIGGER, s.name, s.at, audio::VOL_BASE, audio::ATTN_NORM);
            }
            self.sounds.update(listener, &audible);
            // The body animation follows the keys and the ground.
            if let Some(f) = self.own_figure.and_then(|i| self.figures.get_mut(i)) {
                let scene = if self.health.is_dead() {
                    anim::DIE1
                } else {
                    body_animation(player.on_ground, player.crouched, axis(k.forward, k.back), axis(k.right, k.left))
                };
                f.origin = player.origin;
                f.yaw = self.camera.yaw.to_degrees();
                // The weapon in your hand, once it is up.
                if let Some(h) = self.own_weapons.iter().position(|w| w.0 == self.arsenal.current) {
                    if f.held != Some(h) {
                        f.held = Some(h);
                        f.weapon_instance = Some(self.own_weapons[h].2);
                        f.posed = None;
                    }
                }
                if scene != f.scene {
                    f.scene = scene;
                    f.started = self.started.elapsed().as_secs_f32();
                }
            }
            return;
        }
        let forward = self.camera.forward();
        let right = forward.cross(Vec3::Z).normalize_or_zero();
        let direction = forward * axis(k.forward, k.back) + right * axis(k.right, k.left) + Vec3::Z * axis(k.up, k.down);
        let speed = if k.fast { SPEED * 3.0 } else { SPEED };
        self.camera.position += direction.normalize_or_zero() * speed * dt;
    }
}

/// The game's side of the window's events, called by [`shell::Shell`].
impl App {
    /// Wait for the next frame to draw on ([`render::Gpu::prepare`]),
    /// before the input it will show is read.
    pub fn prepare_frame(&mut self) {
        if let Some(renderer) = &mut self.renderer {
            renderer.gpu_mut().prepare();
        }
    }

    /// Make the drawing surface again (Android, back from the
    /// background).
    fn recreate_surface(&mut self) -> anyhow::Result<()> {
        match &mut self.renderer {
            Some(renderer) => renderer.gpu_mut().recreate_surface(),
            None => Ok(()),
        }
    }

    /// On a server, when a model ran short of copies (more of its
    /// entities in view than copies, or than looks for their colours):
    /// add copies ([`netview::NetModels::grow`]) and build the renderer
    /// again for them, at most every [`GROW_INTERVAL`] seconds, as that
    /// takes a moment. Each model stops at its limit.
    fn grow_net_models(&mut self) {
        let clock = self.started.elapsed().as_secs_f32();
        let Some(net) = &mut self.net else { return };
        if !net.models.short_of_copies() || clock < self.grown_at + GROW_INTERVAL {
            return;
        }
        self.grown_at = clock;
        let before = self.models.len();
        let mut sources = Vec::new();
        let added = net.models.grow(&mut self.models, &mut sources);
        if added == 0 {
            return;
        }
        for model in &self.models[before..] {
            for instance in &model.instances {
                self.instance_bounds.push(instance_bounds_of(&self.map, instance));
            }
        }
        let start = Instant::now();
        // Beside what is drawn already; the renderer is built again only
        // when the GPU has no room for that.
        if let Some(renderer) = &mut self.renderer
            && renderer.add_copies(&self.models[before..], &sources)
        {
            println!("{added} more model copies, in {} ms", start.elapsed().as_millis());
            return;
        }
        if let Some(renderer) = self.renderer.take()
            && let Err((gpu, e)) = self.attach(renderer.into_gpu())
        {
            eprintln!("{e:#}");
            let _ = self.attach(*gpu);
        }
        println!("{added} more model copies, in {} ms", start.elapsed().as_millis());
    }

    /// Draw with `quality` from now: the renderer is built again on the
    /// same GPU (textures, lightmaps, sky). If that fails, it is built
    /// with the quality before, and the error returned.
    fn set_quality(&mut self, quality: Quality) -> anyhow::Result<()> {
        if quality == self.quality {
            return Ok(());
        }
        let Some(renderer) = self.renderer.take() else {
            self.quality = quality;
            return Ok(());
        };
        let before = std::mem::replace(&mut self.quality, quality);
        match self.attach(renderer.into_gpu()) {
            Ok(()) => Ok(()),
            Err((gpu, e)) => {
                self.quality = before;
                self.attach(*gpu).map_err(|(_, again)| again)?;
                Err(e)
            }
        }
    }

    /// Start drawing on `gpu`: build the renderer of the map and its
    /// models. On an error the GPU comes back with it.
    fn attach(&mut self, gpu: render::Gpu) -> Result<(), (Box<render::Gpu>, anyhow::Error)> {
        let window = gpu.window.clone();
        window.set_title(&format!("Rexuiz viewer - {}", self.map.name));
        let mover_models: Vec<usize> = self.movers.movers.iter().map(|m| m.model).collect();
        let mut times = LoadTimes::new();
        match Renderer::new(gpu, &self.map, &self.models, self.quality, &mover_models) {
            Ok(mut renderer) => {
                times.part("textures and buffers");
                println!("GPU: {}, {} draw calls per frame", renderer.adapter_name(), renderer.draw_count());
                let view_copies: Vec<usize> = self
                    .view_weapons
                    .iter()
                    .flat_map(|(_, hand, gun)| std::iter::once(*hand).chain(*gun))
                    .chain(self.left_weapons.iter().flatten().flat_map(|(hand, gun)| std::iter::once(*hand).chain(*gun)))
                    .chain(self.flash_copies.iter().map(|c| c.2))
                    .chain(self.view_auras.values().copied())
                    .collect();
                renderer.mark_view_model(&view_copies);
                renderer.load_pictures(&self.hud_pictures);
                times.part("pictures");
                times.print("renderer built");
                if let Some(net) = &mut self.net {
                    net.models.renderer_rebuilt();
                }
                // The weapons start in their own images too.
                for m in &mut self.view_masks {
                    m.worn = None;
                }
                self.renderer = Some(renderer);
            }
            Err((gpu, e)) => return Err((gpu, e.context("cannot start the renderer"))),
        }
        self.window = Some(window);
        self.last_frame = Instant::now();
        // A phone has no mouse to click into the game with: the game takes
        // the keyboard and the gyroscope at once.
        if cfg!(target_os = "android") {
            self.set_capture(true);
        }
        if let Some(bench) = &mut self.benchmark {
            bench.round_start = Instant::now();
        }
        Ok(())
    }

    /// Stop drawing: release the mouse and give the GPU back.
    fn detach(&mut self) -> Option<render::Gpu> {
        self.set_capture(false);
        self.window = None;
        self.renderer.take().map(Renderer::into_gpu)
    }

    /// Leave the game: tell the server, if any.
    fn leave(&mut self) {
        if let Some(net) = &mut self.net {
            net.connection.disconnect();
        }
    }

    /// The demo being played, if any, and the client clock (seconds of
    /// server time).
    fn playback(&mut self) -> Option<(&mut demo::Playback, f64)> {
        let c = &mut self.net.as_mut()?.connection;
        let time = c.joined.session.state.clock.time;
        Some((c.playback.as_mut()?, time))
    }

    /// The name of the demo played at its speed (not a timedemo), if any.
    fn demo_name(&self) -> Option<&str> {
        let p = self.net.as_ref()?.connection.playback.as_ref()?;
        p.timedemo.is_none().then_some(p.name.as_str())
    }

    /// Whether the game holds the mouse.
    fn captured(&self) -> bool {
        self.captured
    }

    /// Whether a demo is played as fast as it draws (`timedemo`).
    fn timedemo(&self) -> bool {
        self.net.as_ref().and_then(|n| n.connection.playback.as_ref()).is_some_and(|p| p.timedemo.is_some())
    }

    /// Why the game ended, to tell the player: a demo's end (with the
    /// timedemo's report), else `None` (the server closed it).
    fn end_note(&self) -> Option<String> {
        let c = &self.net.as_ref()?.connection;
        let p = c.playback.as_ref()?;
        Some(match &c.end_note {
            Some(report) => format!("{}: {report}", p.name),
            None => format!("the demo {} ended", p.name),
        })
    }

    /// `stop`: end the demo being recorded; its file, or `None` if none
    /// was.
    fn stop_recording(&mut self) -> Option<std::io::Result<PathBuf>> {
        Some(self.net.as_mut()?.connection.recorder.take()?.finish())
    }

    /// Whether the server ended the connection.
    fn disconnected(&self) -> bool {
        self.net.as_ref().is_some_and(|n| n.connection.closed)
    }

    /// Whether the server went to another level (`reconnect`, then a new
    /// `svc_serverinfo`): the game must be built again on its map.
    fn level_changed(&self) -> bool {
        self.net.as_ref().is_some_and(|n| n.connection.joined.session.signon < client::SIGNONS || n.connection.joined.session.levels != n.level)
    }

    /// The connection to the server, taken out of the game (which then
    /// ends) to carry it to the next level's game.
    fn take_connection(&mut self) -> Option<client::Connection> {
        self.net.take().map(|n| n.connection)
    }

    /// What the view shows on a server, for the shell to say
    /// ([`nethud::mode_note`]): `None` while playing, or locally.
    fn mode_note(&self) -> Option<String> {
        let s = &self.net.as_ref()?.connection.joined.session;
        let mode = nethud::view_mode(&s.stats.0, s.own_entity);
        let name = match mode {
            nethud::ViewMode::Following(n) => s.scores.get((n as usize).wrapping_sub(1)).map_or("", |p| p.name.as_str()),
            _ => "",
        };
        nethud::mode_note(mode, name)
    }

    /// Drop held keys and buttons (the menu opened over the game).
    /// The chat line asked for by `messagemode` (false) or `messagemode2`
    /// (true), once.
    fn take_chat_request(&mut self) -> Option<bool> {
        self.chat_request.take()
    }

    /// Send `text` typed in the chat line: `say`, or `say_team` for the
    /// team (`Cmd_ForwardStringToServer`). In single player it only
    /// shows.
    fn say(&mut self, team: bool, text: &str) {
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        if text.trim().is_empty() {
            return;
        }
        let now = self.started.elapsed().as_secs_f32();
        match &mut self.net {
            Some(net) => net.connection.joined.session.command(&format!("{} {text}", if team { "say_team" } else { "say" })),
            None => {
                let name = self.config.name.clone();
                self.chat.print(&format!("\u{1}{name}^7: {text}\n"), now);
            }
        }
    }

    /// The server's lines since the last call, for the console.
    fn take_console_lines(&mut self) -> Vec<String> {
        self.chat.take_log()
    }

    /// Whether the game is on a server, which takes the console commands
    /// the viewer does not run.
    fn on_server(&self) -> bool {
        self.net.is_some()
    }

    /// Send console command `text` to the server as it is
    /// (`Cmd_ForwardToServer`); nothing in single player.
    fn forward(&mut self, text: &str) {
        if let Some(net) = &mut self.net {
            net.connection.joined.session.command(text);
        }
    }

    /// The centred message lines to show now and their opacity.
    fn center_view(&self) -> (Vec<String>, f32) {
        let (lines, alpha) = self.center.shown(self.started.elapsed().as_secs_f32());
        (lines.to_vec(), alpha)
    }

    /// The chat lines and notify lines to show now, with their colour
    /// codes.
    fn chat_view(&self) -> (Vec<String>, Vec<String>) {
        let now = self.started.elapsed().as_secs_f32();
        let text = |lines: Vec<&chat::Line>| lines.into_iter().map(|l| l.text.clone()).collect();
        // The player's `con_chat`, `con_chattime`, `con_notify` and
        // `con_notifytime`, no line at 0.
        let c = &self.config;
        let limit = |lines: &str, time: &str, default: (usize, f32)| (c.game_number(lines, default.0 as f32).max(0.0) as usize, c.game_number(time, default.1));
        let chat = limit("con_chat", "con_chattime", (chat::CHAT_LINES, chat::CHAT_TIME));
        let notify = limit("con_notify", "con_notifytime", (chat::NOTIFY_LINES, chat::NOTIFY_TIME));
        (text(self.chat.chat_lines(now, chat)), text(self.chat.notify_lines(now, notify)))
    }

    /// New settings from the menus: the binds, the view and the mouse.
    fn set_config(&mut self, c: &config::Config) {
        self.config = c.clone();
        self.camera.fov_y = c.fov_y();
        self.settings.color = c.color_control();
        self.settings.ambient = c.game_number("r_ambient", 0.0);
        self.settings.viewscale = c.game_number("r_viewscale", 1.0);
        self.settings.fxaa = c.game_number("r_fxaa", 0.0) != 0.0;
        self.settings.bloom = c.game_number("r_bloom", 0.0) != 0.0;
        self.apply_effect_limits();
    }

    /// The Video tab's effect settings, from the game cvars (their
    /// defaults from `default.cfg`): particle quality, scorch marks'
    /// time and number, gibs and casings.
    fn apply_effect_limits(&mut self) {
        let c = &self.config;
        if let Some((particles, _)) = &mut self.particles {
            particles.quality = c.game_number("cl_particles_quality", 1.0).clamp(0.0, 1.0);
        }
        if let Some((decals, _)) = &mut self.decals {
            decals.stay = c.game_number("cl_decals_time", 20.0).max(0.0);
            decals.max = c.game_number("cl_decals_max", 4096.0).max(0.0) as usize;
        }
        let p = &mut self.debris.params;
        p.nogibs = c.game_number("cl_nogibs", 0.0).clamp(0.0, 1.0);
        p.gib_max = c.game_number("cl_gibs_maxcount", 100.0).max(0.0) as usize;
        p.casings = c.game_number("cl_casings", 1.0) != 0.0;
        p.casing_max = c.game_number("cl_casings_maxcount", 30.0).max(0.0) as usize;
    }

    fn release_input(&mut self) {
        self.set_capture(false);
        self.keys = Keys::default();
        self.fire = (false, false);
        self.touch.release(&self.touch_areas);
        self.touch_moves = glam::Vec2::ZERO;
        if let Some(net) = &mut self.net {
            net.held = 0;
        }
    }

    /// One window event; `overlay` draws the menus over a new frame.
    fn window_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent, overlay: render::Overlay) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(r) = &mut self.renderer {
                    r.resize(size.width, size.height);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => self.key(&event),
            // A touch takes the input back after Escape (a phone: no mouse).
            WindowEvent::Touch(touch) if touch.phase == winit::event::TouchPhase::Started && !self.captured => self.set_capture(true),
            // Then the touch controls have the fingers, in fractions of
            // the window.
            WindowEvent::Touch(t) => {
                let size = self.window.as_ref().map(|w| w.inner_size()).unwrap_or_default();
                if size.width > 0 && size.height > 0 {
                    let pos = glam::Vec2::new(t.location.x as f32 / size.width as f32, t.location.y as f32 / size.height as f32);
                    match t.phase {
                        winit::event::TouchPhase::Started => self.touch.down(t.id, pos),
                        winit::event::TouchPhase::Moved => self.touch.moved(t.id, pos),
                        _ => self.touch.up(t.id),
                    }
                }
            }
            // The first click captures the mouse; then the buttons run
            // their binds.
            WindowEvent::MouseInput { state, button, .. } => {
                let pressed = state == ElementState::Pressed;
                // The map editor picks with the first click too.
                if !self.captured && self.editing() && button == MouseButton::Left {
                    if pressed {
                        self.set_capture(true);
                    }
                    self.command("+attack", pressed, false);
                } else if !self.captured {
                    if pressed && button == MouseButton::Left {
                        self.set_capture(true);
                    }
                } else if let Some(name) = config::mouse_name(button) {
                    self.bound(&name, pressed, false);
                }
            }
            // A wheel turn is a press and a release of `MWHEELUP` or
            // `MWHEELDOWN`.
            WindowEvent::MouseWheel { delta, .. } if self.captured => {
                let y = match delta {
                    winit::event::MouseScrollDelta::LineDelta(_, y) => y,
                    winit::event::MouseScrollDelta::PixelDelta(p) => p.y as f32,
                };
                // The map editor's wheel pushes a brush's side.
                if y != 0.0 && self.editor_resize(y.signum()) {
                    return;
                }
                if let Some(name) = config::wheel_name(y) {
                    self.bound(name, true, false);
                    self.bound(name, false, false);
                }
            }
            WindowEvent::Focused(false) => {
                self.set_capture(false);
                self.keys = Keys::default();
                self.fire = (false, false);
                if let Some(net) = &mut self.net {
                    net.held = 0;
                }
            }
            WindowEvent::RedrawRequested => {
                self.grow_net_models();
                self.profile.begin();
                let now = Instant::now();
                let dt = (now - self.last_frame).as_secs_f32().min(0.1);
                self.last_frame = now;
                if let Some(bench) = &mut self.benchmark {
                    if bench.frame == BENCHMARK_FRAMES {
                        let seconds = (now - bench.round_start).as_secs_f64();
                        println!("{seconds:.6} seconds ({:.6} fps)", f64::from(BENCHMARK_FRAMES) / seconds);
                        bench.rounds_left -= 1;
                        if bench.rounds_left == 0 {
                            event_loop.exit();
                            return;
                        }
                        bench.frame = 0;
                        bench.round_start = now;
                    }
                    self.camera.yaw = bench.frame as f32 / BENCHMARK_FRAMES as f32 * std::f32::consts::TAU;
                    self.camera.pitch = 0.0;
                    bench.frame += 1;
                } else {
                    self.update(dt);
                }
                self.profile.part("update");
                let lights = self.dynamic_lights();
                let beam_list = if self.net.is_some() { self.net_beams() } else { self.beams() };
                let console_width = hud::CONSOLE_HEIGHT * self.renderer.as_ref().map_or(4.0 / 3.0, Renderer::aspect);
                // Your death, whatever killed you, is a suicide: nobody else
                // shoots.
                if self.health.is_dead() && !self.death_scored && self.player.is_some() {
                    self.scores.suicide(0);
                    let score = self.scores.players[0].score.score;
                    let line = self.announcer.died(self.started.elapsed().as_secs_f32(), true, score);
                    say(&mut self.sounds, self.camera.position, line);
                }
                self.death_scored = self.health.is_dead();
                let mut pics = self.view_tint(console_width).into_iter().collect::<Vec<_>>();
                // `r_motionblur` and `r_damageblur`: how much of the last
                // frame shows through.
                let now = Instant::now();
                let dt = now.duration_since(self.motion_blur.1).as_secs_f32();
                self.motion_blur.1 = now;
                let blur = motionblur::Params { motion: self.config.game_number("r_motionblur", 0.0), damage: self.config.game_number("r_damageblur", 0.0) };
                let angles = Vec3::new(-self.camera.pitch.to_degrees(), self.camera.yaw.to_degrees(), 0.0);
                self.settings.blur = self.motion_blur.0.alpha(&blur, dt, self.camera.position, angles, self.blend.damage_percent());
                pics.extend(self.hud(self.started.elapsed().as_secs_f32(), console_width));
                pics.extend(self.indicators(console_width));
                // The touch controls over the HUD (`VID_TouchscreenDraw`).
                pics.extend(self.touch_pics.iter().cloned());
                let view_weapon = self.pose_view_weapon(self.started.elapsed().as_secs_f32());
                self.profile.part("hud");
                if let Some(renderer) = &mut self.renderer {
                    for (i, mover) in self.movers.movers.iter().enumerate() {
                        let placed = Some(mover.transform());
                        if self.mover_placed[i] != placed {
                            renderer.move_model(i, placed.unwrap().0, placed.unwrap().1);
                            self.mover_placed[i] = placed;
                        }
                    }
                    let clock = self.started.elapsed().as_secs_f32();
                    // The server's entities on their model copies.
                    // A server's projectiles, drawn with the shot pools.
                    let net_flying = self.net.as_ref().map_or_else(Vec::new, |net| {
                        let s = &net.connection.joined.session;
                        s.projectiles.flying(s.state.clock.time)
                    });
                    let aspect = renderer.aspect();
                    // `V_CalcRefdef`: the recoil's `punchangle` is added to
                    // the drawn view's angles only (Quake pitch is positive
                    // downwards, ours upwards): the server's on a server
                    // (`svc_clientdata`), the local weapons' otherwise.
                    let punch = match &self.net {
                        Some(net) => net.connection.joined.session.client_data.map_or([0.0; 3], |d| d.punch_angle),
                        None => [self.arsenal.punch(), 0.0, 0.0],
                    };
                    let drawn = Camera {
                        pitch: (self.camera.pitch - punch[0].to_radians()).clamp(-1.55, 1.55),
                        yaw: self.camera.yaw + punch[1].to_radians(),
                        ..self.camera
                    };
                    let view_proj = drawn.view_proj(aspect);
                    // `dp_camera` surfaces: their camera's view, square and
                    // 90° wide (`frustum_x` and `frustum_y` 1), as
                    // DarkPlacesRM's `R_Water_ProcessPlanes`.
                    let point = self.camera_point.get_or_init(|| func_camera_view(&self.map.entities));
                    // What the camera may see, to skip posing and placing the
                    // server's models out of sight (`R_View_UpdateEntityVisible`
                    // culls before `R_AnimCache` too): the origin's cluster in
                    // the camera's visible set and a cube of `radius` around
                    // the origin in the frustum. Off without culling and on maps
                    // with `dp_camera` screens, which show other places.
                    let planes = frustum_planes(view_proj);
                    let bsp = &self.map.bsp;
                    let camera_cluster = bsp.cluster_at(self.camera.position.into());
                    let mirror = (self.mirrors.len() > 0).then(|| bsp.visible_faces(camera_cluster, |leaf| box_in_frustum(&planes, ivec(leaf.mins), ivec(leaf.maxs)))).and_then(|seen| self.mirrors.choose(drawn.position, &seen));
                    let pre_cull = self.culling && point.is_none() && mirror.is_none();
                    let in_sight = |center: Vec3, radius: f32| {
                        !pre_cull
                            || !radius.is_finite()
                            || ((camera_cluster < 0 || bsp.visibility.bits.is_empty() || {
                                let cluster = bsp.cluster_at(center.into());
                                cluster < 0 || bsp.visibility.can_see(camera_cluster, cluster)
                            }) && box_in_frustum(&planes, center - Vec3::splat(radius), center + Vec3::splat(radius)))
                    };
                    // A light that reaches nothing in view costs each pixel
                    // of the screen a test.
                    let lights: Vec<_> = lights.iter().filter(|l| !pre_cull || box_in_frustum(&planes, l.origin - Vec3::splat(l.radius), l.origin + Vec3::splat(l.radius))).copied().collect();
                    renderer.wear_painted();
                    let net_placed = match &mut self.net {
                        Some(net) => {
                            let s = &net.connection.joined.session;
                            let mut view = netview::View::new(s.view_entity, self.camera.position, self.camera.pitch, self.camera.yaw);
                            view.chase = self.third_person;
                            let countries = back_countries(&self.config, s);
                            let sender = renderer.vertex_sender();
                            let (placed, retextures) = net.models.place(&s.state, &s.scores, &view, &self.map, &netview::Extras { glow: powerup_glow(&self.config, s), countries: &countries }, &in_sight, |i, parts| sender.send(i, parts));
                            for &(name, time) in &net.models.times {
                                self.profile.add(name, time);
                            }
                            // Copies that changed skins or colours.
                            let t = Instant::now();
                            for (model, part, image) in &retextures {
                                renderer.paint_part(*model, *part, image);
                            }
                            self.profile.add("entities: retexture", t.elapsed());
                            self.profile.count("retextures", retextures.len());
                            placed
                        }
                        None => Vec::new(),
                    };
                    self.profile.part("entities");
                    for (i, placed) in &net_placed {
                        if let (Some((origin, mins, maxs)), Some(b)) = (placed, self.instance_bounds.get_mut(*i)) {
                            *b = InstanceBounds { cluster: self.map.bsp.cluster_at((*origin).into()), mins: *mins, maxs: *maxs };
                        }
                    }
                    let own_shown = self.third_person && self.player.is_some();
                    if let Some(own) = self.own_figure.and_then(|i| self.figures.get(i)) {
                        let bounds = figure_bounds(&self.map, own.origin);
                        for i in std::iter::once(own.instance).chain(own.weapon_instance) {
                            self.instance_bounds[i] = bounds;
                        }
                    }
                    // A camera that follows a brush entity rides with it:
                    // that entity's origin from the server, as the models
                    // that follow it (`misc_follow`).
                    let ride = point.as_ref().and_then(|p| p.leader.as_deref()).and_then(|leader| {
                        let s = &self.net.as_ref()?.connection.joined.session;
                        let names = s.info.as_ref().map(|i| i.models.as_slice()).unwrap_or_default();
                        let (&n, _) = s.state.entities.iter().find(|(_, e)| e.active && names.get((e.model as usize).wrapping_sub(1)).is_some_and(|m| m == leader))?;
                        s.state.placed(n).map(|(origin, _)| Vec3::from(origin))
                    });
                    let camera_view = point.as_ref().map(|p| (p.eye + ride.unwrap_or(Vec3::ZERO), p.forward, p.up)).map(|(eye, forward, up)| {
                        let wide = std::f32::consts::FRAC_PI_2;
                        render::SecondView {
                            view_proj: perspective(wide, 1.0, 4.0, 65536.0) * look_to(eye, forward, up),
                            sky_view_proj: perspective(wide, 1.0, 1.0, 1000.0) * look_to(Vec3::ZERO, forward, up),
                            eye,
                            mirror: None,
                        }
                    });
                    let camera_view = camera_view.or_else(|| Some(mirror::view(view_proj, drawn.sky_view_proj(aspect), drawn.position, mirror?)));
                    // Cluster visibility and the view frustum change with every
                    // camera move, so the visible set is rebuilt each frame.
                    if let Some((particles, _)) = &mut self.particles {
                        particles.seen_from = (self.camera.position, self.config.game_number("r_drawparticles_drawdistance", 2000.0));
                    }
                    if self.culling {
                        let cluster = self.map.bsp.cluster_at(self.camera.position.into());
                        let planes = frustum_planes(view_proj);
                        let bsp = &self.map.bsp;
                        let mut faces = bsp.visible_faces(cluster, |leaf| box_in_frustum(&planes, ivec(leaf.mins), ivec(leaf.maxs)));
                        self.profile.part("scene: faces");
                        let seen = |cluster: i32, planes: &[glam::Vec4; 6], b: &InstanceBounds| {
                            (cluster < 0 || bsp.visibility.bits.is_empty() || b.cluster < 0 || bsp.visibility.can_see(cluster, b.cluster))
                                && box_in_frustum(planes, b.mins, b.maxs)
                        };
                        let mut instances: Vec<bool> = self.instance_bounds.iter().map(|b| seen(cluster, &planes, b)).collect();
                        // What the `func_camera` sees too, for its screens
                        // (drawn in both views, the depth test sorting it).
                        if let Some(render::SecondView { view_proj: camera_proj, eye, mirror, .. }) = camera_view {
                            // A mirror's eye is behind the surface, out of
                            // the map: all that is in front of it counts.
                            let cluster = if mirror.is_some() { -1 } else { bsp.cluster_at(eye.into()) };
                            let planes = frustum_planes(camera_proj);
                            let more = bsp.visible_faces(cluster, |leaf| box_in_frustum(&planes, ivec(leaf.mins), ivec(leaf.maxs)));
                            for (face, more) in faces.iter_mut().zip(more) {
                                *face |= more;
                            }
                            for (shown, b) in instances.iter_mut().zip(&self.instance_bounds) {
                                *shown = *shown || seen(cluster, &planes, b);
                            }
                        }
                        if self.net.is_some() {
                            let mut hidden = vec![true; bsp.models.len()];
                            hidden[0] = false;
                            self.movers.movers.iter().filter(|m| m.shown).for_each(|m| hidden[m.model] = false);
                            self.map.hide_models((0..hidden.len()).filter(|&n| hidden[n]), &mut faces);
                        } else {
                            self.map.hide_models(self.map.absent.iter().copied(), &mut faces);
                        }
                        if let Some(own) = self.own_figure.and_then(|i| self.figures.get(i)) {
                            for i in std::iter::once(own.instance).chain(own.weapon_instance) {
                                instances[i] &= own_shown;
                            }
                        }
                        let held = self.own_figure.and_then(|i| self.figures.get(i)).and_then(|f| f.weapon_instance);
                        for i in self.items.hidden().chain(self.figures.iter().filter(|f| f.hidden).flat_map(Figure::instances)).chain(unheld(&self.own_weapons, self.own_pool_weapon, held)) {
                            instances[i] = false;
                        }
                        for (i, _) in net_placed.iter().filter(|(_, p)| p.is_none()) {
                            instances[*i] = false;
                        }
                        place_shots(&self.shots, &self.arsenal, &self.portals, &net_flying, shots::View::looking(self.camera.forward()), renderer, &mut instances);
                        self.profile.part("scene: shots");
                        place_portals(&self.portal_copies, &self.portals, renderer, &mut instances);
                        self.profile.part("scene: portals");
                        place_debris(&self.debris_copies, &self.debris, &self.map, renderer, &mut instances);
                        self.profile.part("scene: debris");
                        place_particles(self.particles.as_ref(), &mut self.particles_sent, shots::View::looking(self.camera.forward()), self.settings.overbright, renderer, &mut instances);
                        self.profile.part("scene: particles");
                        place_beams(&self.beam_copies, &beam_list, self.camera.position, self.settings.overbright, renderer, &mut instances);
                        place_back_flags(self.back_flags.as_ref(), self.net.as_ref(), renderer, &mut instances);
                        self.profile.part("scene: beams");
                        place_decals(self.decals.as_mut(), renderer, &mut instances);
                        self.profile.part("scene: decals");
                        recolor_view_weapons(&mut self.view_masks, self.view_palette.as_ref(), self.view_colors, &view_weapon, renderer);
                        self.profile.part("scene: recolor");
                        show_view_weapon(&self.view_weapons, &self.left_weapons, &self.flash_copies, &self.view_auras, &view_weapon, renderer, &mut instances);
                        self.profile.part("scene: view weapon");
                        renderer.set_visible(Some(&faces), Some(&instances));
                        self.profile.part("scene: visible");
                        animate(&mut self.figures, &self.map, self.player_model.as_ref(), self.player_weapon.as_ref(), &self.own_weapons, renderer, clock, &instances);
                        self.profile.part("scene: animate");
                    } else {
                        // Without culling everything is drawn but your own
                        // figure in first person.
                        let mut instances = vec![true; self.instance_bounds.len()];
                        if let Some(own) = self.own_figure.and_then(|i| self.figures.get(i)) {
                            for i in std::iter::once(own.instance).chain(own.weapon_instance) {
                                instances[i] = own_shown;
                            }
                        }
                        let held = self.own_figure.and_then(|i| self.figures.get(i)).and_then(|f| f.weapon_instance);
                        for i in self.items.hidden().chain(self.figures.iter().filter(|f| f.hidden).flat_map(Figure::instances)).chain(unheld(&self.own_weapons, self.own_pool_weapon, held)) {
                            instances[i] = false;
                        }
                        for (i, _) in net_placed.iter().filter(|(_, p)| p.is_none()) {
                            instances[*i] = false;
                        }
                        place_shots(&self.shots, &self.arsenal, &self.portals, &net_flying, shots::View::looking(self.camera.forward()), renderer, &mut instances);
                        place_portals(&self.portal_copies, &self.portals, renderer, &mut instances);
                        place_debris(&self.debris_copies, &self.debris, &self.map, renderer, &mut instances);
                        place_particles(self.particles.as_ref(), &mut self.particles_sent, shots::View::looking(self.camera.forward()), self.settings.overbright, renderer, &mut instances);
                        place_beams(&self.beam_copies, &beam_list, self.camera.position, self.settings.overbright, renderer, &mut instances);
                        place_back_flags(self.back_flags.as_ref(), self.net.as_ref(), renderer, &mut instances);
                        place_decals(self.decals.as_mut(), renderer, &mut instances);
                        recolor_view_weapons(&mut self.view_masks, self.view_palette.as_ref(), self.view_colors, &view_weapon, renderer);
                        show_view_weapon(&self.view_weapons, &self.left_weapons, &self.flash_copies, &self.view_auras, &view_weapon, renderer, &mut instances);
                        renderer.set_visible(None, Some(&instances));
                        animate(&mut self.figures, &self.map, self.player_model.as_ref(), self.player_weapon.as_ref(), &self.own_weapons, renderer, clock, &instances);
                    }
                    self.culled_last_frame = Some(self.culling);
                    self.profile.part("scene");
                    let time = self.started.elapsed().as_secs_f32();
                    self.settings.eye = drawn.position;
                    renderer.set_camera_view(camera_view);
                    renderer.render(view_proj, drawn.sky_view_proj(aspect), time, &self.settings, &lights, &pics, console_width, overlay);
                    self.profile.part("draw");
                    self.profile.add("of which GPU wait", renderer.acquire_wait);
                    for &(name, time) in &renderer.draw_parts {
                        self.profile.add(name, time);
                    }
                    self.profile.count("particles", self.particles.as_ref().map_or(0, |(p, _)| p.len()));
                    // Not every frame is timed on the GPU: its parts are
                    // averages over these.
                    if renderer.draw_parts.iter().any(|p| p.0.starts_with("GPU")) {
                        self.profile.timed();
                    }
                    self.profile.count("lights", lights.len());
                    self.profile.count("draw calls", renderer.draw_calls());
                    self.profile.count("triangles", renderer.visible_triangles);
                }
                self.profile.end();
                let (start, frames) = &mut self.fps_window;
                *frames += 1;
                let elapsed = now - *start;
                if elapsed.as_secs_f32() >= 1.0 {
                    let fps = *frames as f32 / elapsed.as_secs_f32();
                    let (triangles, draws) = self.renderer.as_ref().map_or((0, 0), |r| (r.visible_triangles, r.draw_calls()));
                    let (h, hp) = (&self.health, &self.health_params);
                    let speed = self.player.map_or(" - flying (F to walk)".to_string(), |p| match h.death {
                        Some((_, cause)) => {
                            format!(" - dead ({cause:?}), respawn in {:.0} s", h.respawn_in(hp).unwrap_or(0.0).ceil())
                        }
                        None => {
                            let inv = &self.inventory;
                            let ammo = pickups::Ammo::ALL
                                .iter()
                                .filter(|&&a| inv.ammo(a) > 0.0)
                                .map(|&a| format!("{a:?} {:.0}", inv.ammo(a)).to_lowercase())
                                .collect::<Vec<_>>()
                                .join(", ");
                            let powerups: String =
                                inv.powerups.iter().map(|(n, left)| format!(", {n} {:.0} s", left.ceil())).collect();
                            // The rifle's and the flak's magazines, as the
                            // HUD's `ammoclip`.
                            let name = self.arsenal.current.as_str();
                            let magazine = match name {
                                "campingrifle" => Some((self.arsenal.rifle_magazine(), self.weapon_params.rifle.capacity)),
                                "flak" => Some((self.arsenal.flak_magazine(), self.weapon_params.flak.magazine.capacity)),
                                _ => None,
                            };
                            let weapon = match magazine {
                                Some(((_, true), _)) => format!("{name} reloading"),
                                Some(((clip, false), capacity)) => format!("{name} {:.0}/{capacity:.0}", clip.max(0.0)),
                                None => name.to_string(),
                            };
                            format!(
                                " - health {:.0}, armor {:.0}, {}, {ammo}, {} weapons{powerups} - speed {:.0}",
                                h.health,
                                h.armor,
                                weapon,
                                inv.weapons.len(),
                                p.velocity.truncate().length()
                            )
                        }
                    });
                    if let Some(window) = &self.window {
                        window.set_title(&format!(
                            "Rexuiz viewer - {} - {fps:.0} FPS - {triangles} triangles - {draws} draws{speed}",
                            self.map.name
                        ));
                    }
                    self.fps_window = (now, 0);
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (dx, dy) } = event {
            if self.captured {
                let (yaw, pitch) = self.config.mouse_turn(dx, dy);
                let aim = self.zoom.sensitivity_scale(self.config.zoom_sensitivity);
                self.camera.yaw += yaw * aim;
                self.camera.pitch = (self.camera.pitch + pitch * aim).clamp(-1.55, 1.55);
            }
        }
    }

}

/// `fire_apply_damage` for a step: water and slime put fires out,
/// burning players pass fire to the living players they overlap, and each
/// fire does its damage, returned as hits without force.
fn burn(
    dt: f32,
    player: &Player,
    player_fire: &mut fire::Fire,
    figures: &[Figure],
    figure_fire: &mut [fire::Fire],
    bodies: &[weapons::Body],
) -> Vec<weapons::Hit> {
    let doused = |p: &Player| p.water_level != player::WATER_NONE && p.water_type & CONTENTS_LAVA == 0;
    if doused(player) {
        player_fire.put_out();
    }
    for (f, fire) in figures.iter().zip(figure_fire.iter_mut()) {
        if doused(&f.body) {
            fire.put_out();
        }
    }
    // `g_balance_firetransfer_*`, to living players only.
    for from in bodies {
        let source = match from.target {
            weapons::Target::Player => *player_fire,
            weapons::Target::Figure(i) => figure_fire[i],
            weapons::Target::Grapple => continue,
        };
        if !source.burning() {
            continue;
        }
        let (damage, seconds) = source.transfer();
        for to in bodies.iter().filter(|b| b.target != from.target && !b.corpse) {
            if from.mins.cmple(to.maxs).all() && to.mins.cmple(from.maxs).all() {
                match to.target {
                    weapons::Target::Player => player_fire.add(damage, seconds),
                    weapons::Target::Figure(i) => figure_fire[i].add(damage, seconds),
                    weapons::Target::Grapple => 0.0,
                };
            }
        }
    }
    let mut hits = Vec::new();
    let fires = std::iter::once((weapons::Target::Player, player_fire))
        .chain(figure_fire.iter_mut().enumerate().map(|(i, f)| (weapons::Target::Figure(i), f)));
    for (target, fire) in fires {
        let damage = fire.tick(dt);
        if damage > 0.0 {
            // `fire_damage`: from the burning one's origin.
            let at = bodies.iter().find(|b| b.target == target).map_or(Vec3::ZERO, |b| b.mins - player::STAND_MINS);
            hits.push(weapons::Hit { target, damage, force: Vec3::ZERO, at, weapon: None });
        }
    }
    hits
}

/// Where `EF_FLAME` shows: the origin of each burning player, you
/// included while alive.
fn burning_origins(player: &Player, dead: bool, fire: fire::Fire, figures: &[Figure], figure_fire: &[fire::Fire]) -> Vec<Vec3> {
    let mut at: Vec<Vec3> = figures.iter().zip(figure_fire).filter(|(f, fire)| !f.hidden && fire.burning()).map(|(f, _)| f.origin).collect();
    if !dead && fire.burning() {
        at.push(player.origin);
    }
    at
}

#[cfg_attr(target_os = "android", allow(dead_code))]
fn main() -> Result<()> {
    update::clean_up();
    run(std::env::args().skip(1).collect(), || Ok(EventLoop::new()?))
}

/// Android's entry point (`android-activity`, a `NativeActivity`): the
/// app's external files directory (`/sdcard/Android/data/PACKAGE/files`,
/// reachable over USB) stands for the home directory, so the game data
/// goes in its `Rexuiz/data` and the settings and downloads in its
/// `.rexuiz/data`, as on a computer. Then the menus, with no arguments.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    use winit::platform::android::EventLoopBuilderExtAndroid;
    let _ = ANDROID_APP.set(app.clone());
    if let Some(home) = app.external_data_path().or_else(|| app.internal_data_path()) {
        let _ = std::fs::create_dir_all(home.join("Rexuiz/data"));
        let _ = std::fs::create_dir_all(home.join(".rexuiz/data"));
        // Single-threaded here: nothing else reads the environment yet.
        unsafe { std::env::set_var("HOME", &home) };
    }
    // winit 0.30 does not pass the activity's destruction on (it only
    // logs a warning, through `tracing` and its `log` feature), and android-activity holds Android's main thread
    // in `onDestroy` until `android_main` returns: the app would hang, then
    // be reported as not responding (on Back, or when Android takes the
    // activity back). The warning ends the process instead, the settings
    // being saved as they change.
    let _ = log::set_logger(&DestroyWatch).map(|()| log::set_max_level(log::LevelFilter::Warn));
    // The gyroscope's thread, for aiming ([`gyro`]); none on a phone
    // without one.
    if !gyro::start() {
        eprintln!("no gyroscope: aim with a mouse");
    }
    // The Joy-Cons' Java class ([`joycon`]); it connects when the menus
    // ask.
    joycon::android::init(app.vm_as_ptr(), app.activity_as_ptr());
    let result = run(Vec::new(), move || Ok(EventLoop::builder().with_android_app(app).build()?));
    if let Err(e) = result {
        eprintln!("rexuiz-viewer: {e:#}");
    }
    // The process ends with the event loop (Quit, an error): Android would
    // otherwise keep it, and the next launch would call `android_main`
    // again in it, where winit cannot make a second event loop; the app
    // would not open until Android killed the process. The task goes
    // first, or its card would stay in the recent apps.
    finish_task();
    std::process::exit(0);
}

/// `Activity.finishAndRemoveTask()` (raw JNI): the app's card leaves the
/// recent apps as the process ends. Errors are cleared and ignored: the
/// process ends anyway.
#[cfg(target_os = "android")]
fn finish_task() {
    use jni_sys::*;
    let Some(app) = ANDROID_APP.get() else { return };
    let vm = app.vm_as_ptr() as *mut JavaVM;
    let activity = app.activity_as_ptr() as jobject;
    // SAFETY: the VM and the activity are android-activity's, live for the
    // process; this thread is attached first, and each call's exception
    // is cleared.
    unsafe {
        let mut env: *mut std::ffi::c_void = std::ptr::null_mut();
        if ((**vm).v1_2.AttachCurrentThread)(vm, &mut env, std::ptr::null_mut()) != JNI_OK || env.is_null() {
            return;
        }
        let env = env as *mut JNIEnv;
        let class = ((**env).v1_1.GetObjectClass)(env, activity);
        let method = ((**env).v1_1.GetMethodID)(env, class, c"finishAndRemoveTask".as_ptr(), c"()V".as_ptr());
        if !method.is_null() {
            ((**env).v1_1.CallVoidMethodA)(env, activity, method, std::ptr::null());
        }
        ((**env).v1_1.ExceptionClear)(env);
    }
}

/// `team_my` and `team_teams` on a server: the team of the player viewed
/// (`player_color`: [`markers::SPECTATOR`] for a spectator, 0 without
/// teams) and the number of teams.
fn view_team(s: &client::Session) -> (i32, i32) {
    let teams = s.teams.map_or(0, |t| t.0);
    let slot = (s.view_entity as usize).wrapping_sub(1);
    let team = match s.player_scores.values().find(|r| r.slot == Some(slot)) {
        None => markers::SPECTATOR,
        Some(r) if s.score_labels.iter().any(|l| l == "team") && r.get(&s.score_labels, "team") < 0 => markers::SPECTATOR,
        Some(_) if teams <= 1 => 0,
        Some(r) => r.get(&s.score_labels, "team"),
    };
    (team, teams)
}

/// The crosshair for `weapon` in hand ([`hud::crosshair_style`], the
/// cvars from `config`), its picture's size (among `pictures`) scaled;
/// `None` for `crosshair 0` or a missing picture.
fn crosshair(config: &config::Config, pictures: &[(String, rexuiz_assets::image::Image)], weapon: &str) -> Option<hud::Crosshair> {
    let (name, color, alpha, scale) = hud::crosshair_style(&|n| config.game_cvar(n), weapon)?;
    let (_, image) = pictures.iter().find(|(n, _)| *n == name)?;
    Some(hud::Crosshair { size: glam::Vec2::new(image.width as f32, image.height as f32) * scale, name, color, alpha })
}

/// The activity, for what winit does not pass on ([`visible_height`]).
#[cfg(target_os = "android")]
static ANDROID_APP: std::sync::OnceLock<winit::platform::android::activity::AndroidApp> = std::sync::OnceLock::new();

/// How much of the window's height shows, in pixels from its top, when
/// something covers its bottom: the on-screen keyboard (Android's content
/// rectangle; winit only logs its changes). `None` when all of it shows,
/// and always off Android.
pub fn visible_height(window_height: u32) -> Option<u32> {
    #[cfg(target_os = "android")]
    {
        let rect = ANDROID_APP.get()?.content_rect();
        let bottom = u32::try_from(rect.bottom).ok()?;
        (bottom > 0 && bottom < window_height).then_some(bottom)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = window_height;
        None
    }
}

/// The log hook that ends the process when winit reports the activity's
/// destruction (see `android_main`); errors and winit's warnings go to
/// stderr, which android-activity forwards to logcat.
#[cfg(target_os = "android")]
struct DestroyWatch;

#[cfg(target_os = "android")]
impl log::Log for DestroyWatch {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Warn
    }

    fn log(&self, record: &log::Record) {
        let text = record.args().to_string();
        if record.target().starts_with("winit") && text.contains("onDestroy") {
            eprintln!("activity destroyed: exiting");
            std::process::exit(0);
        }
        // Errors, and winit's warnings (wgpu's on downlevel devices are
        // only noise).
        if record.level() <= log::Level::Error || record.target().starts_with("winit") {
            eprintln!("{}: {text}", record.target());
        }
    }

    fn flush(&self) {}
}

/// The viewer with the command line `arguments` (without the program's
/// name); `event_loop` makes the window's event loop when the window is
/// needed.
fn run(arguments: Vec<String>, event_loop: impl FnOnce() -> Result<EventLoop<()>>) -> Result<()> {
    // The saved settings first; the command line's options win.
    let saved = config::Config::load();
    let mut map_name = None;
    let mut dirs = Vec::new();
    let mut dlc_dir: Option<PathBuf> = None;
    let mut rm = false;
    let mut move_sound_settings = player_sounds::Settings::default();
    // `g_doublejump`, `g_walljump` and `g_dodging`, off as in the game.
    let mut physics = player::Params::default();
    let mut vsync = true;
    let mut culling = true;
    let mut camera_start: Option<[f32; 5]> = None;
    let mut benchmark = false;
    let mut quality = saved.quality;
    let mut show_players = true;
    let mut laser_trace = shots::TRACE;
    let mut player_model_path = PLAYER_MODEL.to_string();
    let mut weapon_name = PLAYER_WEAPON.to_string();
    let mut list_servers = false;
    let mut no_window = false;
    let mut compress_textures = false;
    let mut compress_etc2 = false;
    let mut fullscreen = saved.fullscreen;
    let mut screenshots: Vec<f32> = Vec::new();
    let mut particles = saved.particles;
    let mut decals = saved.decals;
    let mut play: Option<std::net::SocketAddr> = None;
    let mut demo_file: Option<(PathBuf, bool)> = None;
    let mut host_map: Option<String> = None;
    let mut demo_resume = demo::Resume::default();
    let mut demo_skip: Option<f64> = None;
    let mut campaign_level: Option<campaign::Start> = None;
    // `--load SLOT`: host a saved game; `--save SLOT`: save the hosted
    // game there after the check's ten seconds.
    let mut load_slot: Option<u32> = None;
    let mut save_slot: Option<u32> = None;
    // `--server-command TEXT`: run on the hosted server's console then.
    let mut server_command: Option<String> = None;
    let mut list_servers_masters = true;
    let mut extra_servers = Vec::new();
    let mut args = arguments.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--serverlist" => list_servers = true,
            "--query" => {
                let a = args.next().context("--query needs HOST:PORT")?;
                extra_servers.push(std::net::ToSocketAddrs::to_socket_addrs(&a)?.next().context("--query: no address")?);
            }
            "--no-masters" => list_servers_masters = false,
            // Build the game (the map, or `--play`'s server) and stop,
            // without a window: a check of the loading.
            "--no-window" => no_window = true,
            "--compress-textures" => compress_textures = true,
            "--etc2" => compress_etc2 = true,
            // Start in borderless fullscreen (F11 or Alt+Enter toggles).
            "--fullscreen" => fullscreen = true,
            // Take a screenshot after that many seconds of play, several
            // with commas: no key to press, nor a window on top.
            "--screenshots" => {
                let times = args.next().context("--screenshots needs seconds")?;
                screenshots = times.split(',').map(str::parse).collect::<Result<_, _>>().context("--screenshots needs seconds")?;
                screenshots.sort_by(|a, b| b.total_cmp(a));
            }
            "--no-particles" => particles = false,
            "--no-decals" => decals = false,
            // A demo without a window (`--no-window`): played to its end,
            // then what it showed (`--timedemo`: as fast as it reads).
            // With a window, it plays there as the console's command does.
            "--playdemo" | "--timedemo" => {
                let path = args.next().with_context(|| format!("{arg} needs a demo file"))?;
                demo_file = Some((PathBuf::from(path), arg == "--timedemo"));
            }
            // That demo's speed (`slowmo`), and a jump of SECONDS ahead
            // as it starts (`rewind`).
            "--slowmo" => demo_resume.speed = args.next().and_then(|v| v.parse().ok()).filter(|v: &f32| *v >= 0.0).context("--slowmo needs a speed")?,
            "--rewind" => demo_skip = Some(args.next().and_then(|v| v.parse().ok()).filter(|v: &f64| *v >= 0.0).context("--rewind needs seconds ahead")?),
            // Host the map with the Create tab's settings and join it
            // (with `--no-window`, as `--play`).
            "--server-command" => server_command = Some(args.next().context("--server-command needs a command")?),
            "--load" => load_slot = Some(args.next().and_then(|v| v.parse().ok()).context("--load needs a slot, 1 to 14")?),
            "--save" => save_slot = Some(args.next().and_then(|v| v.parse().ok()).context("--save needs a slot, 1 to 10")?),
            "--host" => host_map = Some(args.next().context("--host needs a map")?),
            // Play level LEVEL (from 1) of campaign NAME (`rexuiz`,
            // `rexclassic`...) with `menu_campaign_skill`, as `--host`.
            "--campaign" => {
                let a = args.next().context("--campaign needs NAME:LEVEL")?;
                let (name, level) = a.split_once(':').context("--campaign needs NAME:LEVEL")?;
                let c = campaign::CAMPAIGNS.iter().find(|c| c.name == name).with_context(|| format!("no campaign {name}"))?;
                let level: usize = level.parse().ok().filter(|l| (1..=c.levels.len()).contains(l)).with_context(|| format!("{name} has levels 1 to {}", c.levels.len()))?;
                campaign_level = Some(campaign::Start { campaign: c, level: level - 1, difficulty: 1, reached: 0 });
            }
            "--play" => {
                let a = args.next().context("--play needs HOST:PORT")?;
                play = Some(std::net::ToSocketAddrs::to_socket_addrs(&a)?.next().context("--play: no address")?);
            }
            "--connect" => {
                let a = args.next().context("--connect needs HOST:PORT")?;
                let server = std::net::ToSocketAddrs::to_socket_addrs(&a)?.next().context("--connect: no address")?;
                // Join, go through the sign-on, then hold the forward key
                // for the rest of the 8 seconds and report how far your
                // entity went.
                // Console commands after the address, sent once at 2.5 s
                // (with them, fire is not pressed).
                let commands: Vec<String> = args.by_ref().collect();
                let mut sent = false;
                let mut c = client::Connection::open(server, client::PlayerInfo::default())?;
                let mut walk_start = None;
                // Sprite entities seen: model, frame and attachment.
                let mut sprites: std::collections::BTreeSet<String> = Default::default();
                // MD3 and MDL models seen, with the frames they showed.
                let mut vertex_frames: std::collections::BTreeMap<String, std::collections::BTreeSet<u32>> = Default::default();
                // Player bodies' frames: entity to (frame, when it began,
                // changes, frames seen, shortest gap between changes).
                let mut frames: std::collections::BTreeMap<u32, (u32, f64, usize, std::collections::BTreeSet<u32>, f64)> = Default::default();
                // What each player model entity looked like when seen.
                let mut players: std::collections::BTreeMap<u32, String> = Default::default();
                // Projectile types seen, with how many trails they left.
                let mut projectiles: std::collections::BTreeMap<u8, (usize, usize)> = Default::default();
                let open = |_: Vec3, b: Vec3| (1.0, b, Vec3::ZERO, false);
                while !c.closed && c.elapsed() < 8.0 {
                    c.poll()?;
                    let s = &mut c.joined.session;
                    let trails = s.projectiles.update(s.state.clock.time, &s.stats.0, &open);
                    for p in s.projectiles.list.values() {
                        projectiles.entry(p.cnt).or_default().0 += 1;
                    }
                    for (effect, ..) in trails {
                        if let Some(p) = s.projectiles.list.values().find(|p| netproj::look(p.cnt).and_then(|l| l.trail) == Some(effect)) {
                            projectiles.entry(p.cnt).or_default().1 += 1;
                        }
                    }
                    let s = &c.joined.session;
                    let model_names = s.info.as_ref().map(|i| i.models.as_slice()).unwrap_or_default();
                    for e in s.state.entities.values().filter(|e| e.active) {
                        if let Some(name) = model_names.get((e.model as usize).wrapping_sub(1)).filter(|m| m.ends_with(".md3") || m.ends_with(".mdl")) {
                            vertex_frames.entry(name.clone()).or_default().insert(e.frame);
                        }
                        if let Some(name) = model_names.get((e.model as usize).wrapping_sub(1)).filter(|m| m.contains(".spr")) {
                            sprites.insert(format!("{name} frame {} on {} effects {:#x}", e.frame, e.tag_entity, e.effects));
                        }
                    }
                    for (n, e) in s.state.entities.iter().filter(|(_, e)| e.active) {
                        let Some(name) = model_names.get((e.model as usize).wrapping_sub(1)).filter(|m| m.contains("player/")) else { continue };
                        let now = s.state.clock.time;
                        let f = frames.entry(*n).or_insert((e.frame, now, 0, Default::default(), f64::INFINITY));
                        f.3.insert(e.frame);
                        if f.0 != e.frame {
                            f.4 = f.4.min(now - f.1);
                            (f.0, f.1, f.2) = (e.frame, now, f.2 + 1);
                        }
                        let slot = usize::try_from(e.colormap).ok().and_then(|c| s.scores.get(c.wrapping_sub(1)));
                        players.insert(
                            *n,
                            format!(
                                "{name} skin {}, colormap {} (flags {}): {}",
                                e.skin,
                                e.colormap,
                                e.flags,
                                slot.map_or("no slot".to_string(), |p| format!("{} in colours {:#04x}", p.name, p.colors))
                            ),
                        );
                    }
                    if s.signon == client::SIGNONS
                        && walk_start.is_none()
                        && let Some(e) = s.state.entities.get(&s.view_entity)
                    {
                        walk_start = Some(e.origin);
                        c.keys.forward = true;
                    }
                    // Fire a moment: an observer then spectates a player,
                    // whose stats and scoreboard row become yours to see.
                    let since = c.elapsed();
                    c.buttons = if commands.is_empty() && walk_start.is_some() && (2.0..2.3).contains(&since) { client::buttons::ATTACK } else { 0 };
                    if !sent && walk_start.is_some() && since >= 2.5 {
                        for command in &commands {
                            c.joined.session.command(command);
                        }
                        sent = true;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    c.joined.session.state.clock.advance(0.005);
                }
                let s = &c.joined.session;
                if let (Some(from), Some(e)) = (walk_start, s.state.entities.get(&s.view_entity)) {
                    let d = Vec3::from(e.origin) - Vec3::from(from);
                    println!("entity {} walked forward from {from:?} to {:?}: {:.0} units", s.view_entity, e.origin, d.truncate().length());
                }
                let joined = c.joined;
                println!("handshake: {:?}", joined.handshake);
                let s = &joined.session;
                if let Some(info) = &s.info {
                    println!("server: {:?} protocol, {} slots, \"{}\", map {}", info.protocol, info.max_clients, info.level_name, info.models.first().map_or("?", |m| m.as_str()));
                    println!("{} models, {} sounds", info.models.len(), info.sounds.len());
                }
                println!("sign-on stage {} of {}, {} messages, server time {:.2}", s.signon, client::SIGNONS, joined.messages, s.server_time);
                println!("not read yet: {:?}", joined.unported);
                println!("cl_id from the server: {:?}", s.cvar("_cl_id"));
                println!("commands not run: {}", s.ignored.len());
                println!("client QuakeC entity updates: {:?}", s.csqc_updates);
                let active = s.state.entities.values().filter(|e| e.active).count();
                let models = s.state.entities.values().filter(|e| e.active && e.model != 0).count();
                println!("engine entities: {active} active, {models} with a model; server ran input {} of {}", s.server_move_sequence, s.client_sequence());
                let ph = &s.physics;
                println!(
                    "physics from the server: settings {}, eye heights {:?}, start {:?}",
                    ph.params.map_or("not yet".to_string(), |p| format!("max speed {}, gravity {}, jump {}", p.max_speed, p.gravity, p.jump_velocity)),
                    ph.view_heights,
                    ph.start.map(|st| (st.origin, st.velocity, st.on_ground)),
                );
                // Prediction with nothing to collide with: right for an
                // observer, who goes through walls.
                let open = |_: Vec3, e: Vec3, _: Vec3, _: Vec3| rexuiz_assets::collision::Trace {
                    fraction: 1.0,
                    end: e.into(),
                    normal: [0.0; 3],
                    start_solid: false,
                    all_solid: false,
                    surface_flags: 0,
                    contents: 0,
                };
                let empty = |_: Vec3| 0;
                let env = player::Env { trace: &open, contents: &empty };
                if let (Some((eye, _)), Some(start), Some((stand, _))) =
                    (s.physics.predict(s.server_move_sequence, s.client_sequence(), |q| s.move_command(q).copied(), &env, s.state.clock.time), ph.start, ph.view_heights)
                {
                    let server_eye = start.origin + Vec3::Z * stand;
                    println!("predicted eye {eye:?}, {:.1} units ahead of the server's (flags {})", (eye - server_eye).length(), start.flags);
                }
                let hud = nethud::status(&s.stats.0, &s.weapon_list, s.state.clock.time as f32);
                println!("server weapons: {:?}", s.weapon_list.iter().map(|(i, n)| format!("{i} {n}")).collect::<Vec<_>>());
                println!("power-up glow {}, flags on {:?}", s.glow, s.flag_bearers);
                let mut brushes: Vec<usize> = s
                    .state
                    .entities
                    .values()
                    .filter(|e| e.active)
                    .map(|e| e.model)
                    .chain(s.statics.iter().map(|b| b.model))
                    .chain(s.client_models.values().map(|m| m.model))
                    .filter_map(|m| netview::brush_model(s.info.as_ref()?.models.get((m as usize).checked_sub(1)?)?))
                    .collect();
                brushes.sort_unstable();
                println!("brush models sent: {brushes:?}, {} by the client QuakeC", s.client_models.len());
                for p in &s.paks {
                    println!("package asked: {} for {:?} at {}", p.name, p.files, p.url);
                }
                println!("HUD: {hud:?}");
                let model_names = s.info.as_ref().map(|i| i.models.as_slice()).unwrap_or_default();
                let mut static_models: Vec<&str> = s.statics.iter().filter_map(|b| model_names.get((b.model as usize).wrapping_sub(1)).map(String::as_str)).collect();
                static_models.sort_unstable();
                static_models.dedup();
                let mut tagged: Vec<String> = s
                    .state
                    .entities
                    .iter()
                    .filter(|(_, e)| e.active && e.tag_entity != 0)
                    .map(|(n, e)| {
                        let name = |m: u32| model_names.get((m as usize).wrapping_sub(1)).map_or("-", String::as_str);
                        let parent = s.state.entities.get(&e.tag_entity).map_or("?", |p| name(p.model));
                        let world = netview::NetModels::none().world_origin(*n, &s.state);
                        let parent_at = s.state.entities.get(&e.tag_entity).map(|p| p.origin);
                        format!("{n} {} on {} {parent} (at {parent_at:?}) tag {}: world {world:?}", name(e.model), e.tag_entity, e.tag_index)
                    })
                    .collect();
                tagged.sort();
                println!("attached entities: {}", tagged.len());
                for t in tagged.iter().take(12) {
                    println!("  {t}");
                }
                // What is drawn around your own entity: in first person,
                // only what is meant for others should be hidden.
                let none = netview::NetModels::none();
                let own_at = none.world_origin(s.view_entity, &s.state);
                let mut near: Vec<String> = s
                    .state
                    .entities
                    .iter()
                    .filter(|(_, e)| e.active && e.model != 0)
                    .filter_map(|(n, e)| {
                        let at = none.world_origin(*n, &s.state)?;
                        let distance = (at - own_at?).length();
                        (distance < 96.0).then(|| {
                            let name = model_names.get((e.model as usize).wrapping_sub(1)).map_or("-", String::as_str);
                            let drawn = none.drawn_in_world(*n, &s.state, s.view_entity);
                            format!("{n} {name} {distance:.0} units, tag {} flags {} effects {:#x} alpha {} drawn {drawn:?}", e.tag_entity, e.flags, e.effects, e.alpha)
                        })
                    })
                    .collect();
                near.sort();
                println!("around the view entity {} at {own_at:?}:", s.view_entity);
                for t in &near {
                    println!("  {t}");
                }
                println!("sprite entities seen: {sprites:?}");
                for (name, seen) in vertex_frames.iter().filter(|(_, f)| f.len() > 1 || f.first() != Some(&0)) {
                    println!("animated {name}: frames {seen:?}");
                }
                for (n, (_, _, changes, seen, gap)) in &frames {
                    println!("body {n}: {changes} frame changes, frames {seen:?}, shortest gap {gap:.3} s");
                }
                println!("static entities: {} ({})", s.statics.len(), static_models.join(", "));
                let sprites: Vec<&String> = model_names.iter().filter(|m| m.to_ascii_lowercase().contains(".spr")).collect();
                println!("sprite models: {sprites:?}");
                println!("score labels: {:?}", s.score_labels.iter().filter(|l| !l.is_empty()).collect::<Vec<_>>());
                let mut board = nethud::scoreboard(&s.score_labels, &s.flag_subpath, &s.player_scores, &s.scores, (s.view_entity as usize).wrapping_sub(1));
                nethud::with_rust(&mut board, &s.player_os, &s.player_build);
                for (i, p) in board.players.iter().enumerate() {
                    println!(
                        "scoreboard #{}{}: {} bot {} cv {:?} rust {:?} cn {:?} os {:?} kills {} deaths {} suicides {} score {} ping {:?} pl {}{}",
                        board.numbers[i],
                        if i == board.own { " (you)" } else { "" },
                        p.name,
                        p.bot,
                        p.version,
                        p.rust,
                        p.country,
                        p.os.map(rexuiz_assets::os::Os::name),
                        p.score.kills,
                        p.score.deaths,
                        p.score.suicides,
                        p.score.score,
                        p.ping,
                        p.packet_loss,
                        if p.spectator { " (spectator)" } else { "" }
                    );
                }
                let spec = s.stats.0[nethud::SPECSTATUS];
                let n = nethud::status(&s.stats.0, &s.weapon_list, s.state.clock.time as f32);
                println!(
                    "spectatee status {spec:#x} (own entity {}, view entity {}), timer {:?}, {:.0} s left of {} min",
                    s.own_entity, s.view_entity, n.timer, n.time_left, n.time_limit
                );
                for (cnt, (frames, trails)) in &projectiles {
                    let look = netproj::look(*cnt);
                    println!(
                        "projectile type {cnt}: {:?}, trail {:?}, seen in {frames} entity-frames, {trails} trail segments",
                        look.as_ref().and_then(|l| l.model),
                        look.as_ref().and_then(|l| l.trail)
                    );
                }
                for (n, look) in &players {
                    println!("entity {n}: {look}");
                }
                let names = s.info.as_ref().map(|i| i.sounds.as_slice()).unwrap_or_default();
                let mut heard: Vec<String> = s
                    .events
                    .iter()
                    .filter_map(|e| match e {
                        client::Message::Sound(snd) => names.get(snd.sound as usize - 1).map(|n| format!("{n} (entity {})", snd.entity)),
                        client::Message::StaticSound(_, n, ..) => names.get(*n as usize - 1).map(|n| format!("{n} (static)")),
                        _ => None,
                    })
                    .collect();
                heard.dedup();
                println!("sounds: {}", heard.join(", "));
                let c = s.state.clock;
                println!("client clock {:.3} s, last server times {:.3} and {:.3}, {} entities smoothed", c.time, c.mtime[1], c.mtime[0], s.state.lerps.len());
                for text in s.console.iter().filter(|t| !t.starts_with("sendcvar") && !t.starts_with("curl")) {
                    print!("> {text}");
                    if !text.ends_with('\n') {
                        println!();
                    }
                }
                return Ok(());
            }
            "--data" => dirs.push(PathBuf::from(args.next().context("--data needs a directory")?)),
            "--dlc" => dlc_dir = Some(PathBuf::from(args.next().context("--dlc needs a directory")?)),
            "--rm" => rm = true,
            "--jump-grunt" => move_sound_settings.jump_grunt = true,
            "--footsteps" => move_sound_settings.footsteps = true,
            "--doublejump" => physics.doublejump = true,
            "--walljump" => physics.walljump = true,
            "--dodging" => physics.dodging = true,
            "--no-vsync" => vsync = false,
            "--no-culling" => culling = false,
            "--benchmark" => benchmark = true,
            "--no-players" => show_players = false,
            "--laser-trace" => {
                laser_trace = args.next().and_then(|a| a.parse::<f32>().ok()).filter(|t| *t >= 0.0).context("--laser-trace needs a length in units")?
            }
            "--player-weapon" => weapon_name = args.next().context("--player-weapon needs a name")?,
            "--player-model" => player_model_path = args.next().context("--player-model needs a path")?,
            "--picmip" => quality.picmip = args.next().and_then(|a| a.parse().ok()).context("--picmip needs a number")?,
            "--picmip-world" => {
                quality.picmip_world = args.next().and_then(|a| a.parse().ok()).context("--picmip-world needs a number")?
            }
            "--no-lightmaps" => quality.lightmaps = false,
            "--no-sky" => quality.sky = false,
            "--low" => quality = Quality { picmip: 4, picmip_world: 16, lightmaps: false, sky: false, ..quality },
            "--anisotropy" => {
                let level: u16 = args.next().and_then(|a| a.parse().ok()).context("--anisotropy needs a number")?;
                quality.anisotropy = level.clamp(1, 16);
            }
            "--camera" => {
                let mut values = [0.0f32; 5];
                for v in &mut values {
                    *v = args.next().and_then(|a| a.parse().ok()).context("--camera needs X Y Z YAW PITCH")?;
                }
                camera_start = Some(values);
            }
            "-h" | "--help" => {
                println!("usage: rexuiz-viewer [MAP] [--data DIR]... [--no-vsync] [--no-culling] [--camera X Y Z YAW PITCH] [--benchmark] [--picmip N] [--picmip-world N] [--no-lightmaps] [--no-sky] [--low] [--anisotropy N] [--no-players] [--player-model PATH] [--player-weapon NAME] [--laser-trace UNITS] [--jump-grunt] [--footsteps] [--doublejump] [--walljump] [--dodging] [--dlc DIR] [--rm]\n       rexuiz-viewer --compress-textures [--etc2] [--data DIR]...\n       rexuiz-viewer --serverlist [--no-masters] [--query HOST:PORT]...");
                return Ok(());
            }
            _ => map_name = Some(arg),
        }
    }
    if list_servers {
        // `net_slist`: ask the masters and the extra servers, print the
        // answers, lowest ping first.
        let masters: &[&str] = if list_servers_masters { &serverlist::MASTERS } else { &[] };
        let list = serverlist::browse(masters, &extra_servers, 8.0, &serverlist::Params::default())?;
        for e in list.answered() {
            println!("{}", serverlist::describe(e));
        }
        let answered = list.answered().len();
        println!("{answered} servers answered, {} did not", list.entries.len() - answered);
        return Ok(());
    }
    if dirs.is_empty() {
        dirs = rexuiz_assets::default_game_dirs();
    }
    anyhow::ensure!(!dirs.is_empty(), "no game data found; pass --data <dir>");
    // A map's source opened from anywhere (realtime mode): its folder is
    // mounted, the game folder above it when it is a `maps` folder, and
    // the map is read from there ([`rexuiz_assets::map::Map::source_name`]).
    if let Some(path) = map_name.as_deref().map(PathBuf::from).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("map")) && p.is_file()) {
        let path = path.canonicalize().unwrap_or(path);
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let folder = path.parent().map(PathBuf::from).unwrap_or_default();
        let folder = match folder.file_name() {
            Some(n) if n.eq_ignore_ascii_case("maps") => folder.parent().map(PathBuf::from).unwrap_or(folder),
            _ => folder,
        };
        dirs.push(folder);
        map_name = Some(format!("{stem}.map"));
    }
    if compress_textures {
        let target = if compress_etc2 { rexuiz_assets::compressed::Target::Etc2 } else { rexuiz_assets::compressed::Target::Bc };
        return compress_all_textures(&dirs, &saved, target);
    }

    // `vid_vsync` (the viewer's file or console, read at start): 0 draws
    // without waiting for the screen, as `--no-vsync`. Default 1 (DarkPlaces'
    // is 0): waiting spares the GPU and the battery.
    let vsync = vsync && saved.game_number("vid_vsync", 1.0) != 0.0;
    let options = Options {
        screenshots,
        fullscreen,
        config: saved,
        particles,
        decals,
        dirs,
        dlc_dir,
        rm,
        move_sound_settings,
        physics,
        vsync,
        culling,
        camera_start,
        benchmark,
        quality,
        show_players,
        laser_trace,
        player_model_path,
        weapon_name,
        multisample: Vec::new(),
        adapter: String::new(),
    };
    if no_window {
        // The game's cvar defaults before a join answers the server's
        // questions with them (the shell loads them as it starts).
        if let Ok(vfs) = open_vfs(&options.dirs) {
            cvars::load(&vfs);
        }
        if let Some((path, timedemo)) = &demo_file {
            let name = path.display().to_string();
            let (c, vfs) = play_demo(path, &name, *timedemo, demo_resume, &options.dirs, &options.config.client_dlcs(), options.config.player_info(), &mut |s| println!("{s}"))?;
            let mut game = build_game(&options, vfs, None, Some(c), None)?;
            println!("built the game on {}: {} models", game.map.name, game.models.len());
            if let (Some(skip), Some((p, time))) = (demo_skip, game.playback()) {
                p.seek_to = Some(time + skip);
            }
            let started = Instant::now();
            let mut last = started;
            let mut seen = std::collections::BTreeSet::new();
            // The frame profile without a window: the models placed as for
            // drawing, seen from the player.
            let mut steps = profile::Profile::from_env();
            while !game.disconnected() && started.elapsed().as_secs() < 600 {
                if game.level_changed() {
                    let c = game.take_connection().context("a demo game")?;
                    let (c, vfs) = settle(c, &options.dirs, &options.config.client_dlcs(), &mut |s| println!("{s}"))?;
                    game = build_game(&options, vfs, None, Some(c), None)?;
                    println!("the demo changes level: {}", game.map.name);
                }
                let now = Instant::now();
                if let Some(net) = &mut game.net {
                    let scale = net.connection.playback.as_ref().map_or(1.0, demo::Playback::time_scale);
                    net.connection.joined.session.state.clock.advance(now.duration_since(last).as_secs_f64() * scale);
                    net.connection.poll()?;
                    let s = &net.connection.joined.session;
                    seen.extend(s.state.entities.iter().filter(|(_, e)| e.active).map(|(n, _)| *n));
                    if steps.enabled() {
                        steps.begin();
                        let eye = s.state.entities.get(&s.view_entity).map_or([0.0; 3], |e| e.origin);
                        let bsp = &game.map.bsp;
                        let from = bsp.cluster_at(eye);
                        let in_sight = |center: Vec3, _: f32| {
                            let cluster = bsp.cluster_at(center.into());
                            from < 0 || cluster < 0 || bsp.visibility.bits.is_empty() || bsp.visibility.can_see(from, cluster)
                        };
                        let view = netview::View::new(s.view_entity, eye.into(), 0.0, 0.0);
                        let countries = HashMap::new();
                        net.models.place(&s.state, &s.scores, &view, &game.map, &netview::Extras { glow: s.glow, countries: &countries }, &in_sight, |_, parts| {
                            std::hint::black_box(parts);
                        });
                        steps.part("entities");
                        for &(name, time) in &net.models.times {
                            steps.add(name, time);
                        }
                        steps.end();
                    }
                }
                last = now;
                if !*timedemo {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
            }
            let s = game.net.as_ref().map(|n| &n.connection.joined.session);
            println!(
                "{}; {:.1} s of server time in {:.1} s, {} entities seen",
                game.end_note().unwrap_or_else(|| "the demo stopped".into()),
                s.map_or(0.0, |s| s.state.clock.time),
                started.elapsed().as_secs_f64(),
                seen.len()
            );
            return Ok(());
        }
        // The hosted server lives until the check ends.
        let mut _hosted = None;
        if host_map.is_some() || campaign_level.is_some() || load_slot.is_some() {
            let folders = shell::server_folders(&options).context("no game data to host with")?;
            let name = shell::strip_colours(&options.config.name);
            let (map, hosted) = match (load_slot, campaign_level.take()) {
                (Some(slot), _) => {
                    let data = folders.data();
                    let config = std::fs::read_to_string(data.join("config.cfg")).unwrap_or_default();
                    let saved = saves::list(&data, &config).into_iter().find(|s| s.number == slot).context("that slot holds no game")?;
                    println!("loading slot {slot}: {}", saved.description);
                    (saved.map.clone(), server::host_load(&options.config, &folders, slot, &saved.map, &name)?)
                }
                (None, level) => match level {
                Some(mut level) => {
                    level.difficulty = options.config.game_number("menu_campaign_skill", 1.0) as i32;
                    let progress = std::fs::read_to_string(folders.data().join(campaign::PROGRESS_FILE)).map(|t| campaign::read_progress(&t)).unwrap_or_default();
                    level.reached = campaign::reached(level.campaign, &progress);
                    (level.level().map.to_string(), server::host_campaign(&options.config, &folders, level, &name)?)
                }
                None => {
                    let map = host_map.clone().unwrap_or_default();
                    let hosted = server::host(&options.config, &folders, &map, &name)?;
                    (map, hosted)
                }
                },
            };
            println!("started {} (pid {}) on {map}, {}", hosted.program, hosted.id(), hosted.address);
            server::wait_ready(&hosted.log, std::time::Duration::from_secs(90))?;
            play = Some(hosted.address);
            _hosted = Some(hosted);
        }
        let (vfs, connection) = match play {
            Some(server) => {
                let joined = join(server, &options.dirs, &options.config.client_dlcs(), options.config.player_info(), &mut |s| println!("{s}"));
                // A server of ours that failed the join: what it said.
                if let (Err(_), Some(h)) = (&joined, _hosted.as_ref()) {
                    let h: &server::Hosted = h;
                    eprintln!("the server said:\n{}", h.log.lock().map(|l| l.tail(30)).unwrap_or_default());
                }
                let (c, vfs) = joined?;
                (vfs, Some(c))
            }
            None => (open_local(&options.dirs, &options.config.client_dlcs())?, None),
        };
        let mut game = build_game(&options, vfs, map_name, connection, None)?;
        println!("built the game on {}: {} models", game.map.name, game.models.len());
        // The server's items: full bright (`EF_FULLBRIGHT`), else lit
        // where they stand.
        if let Some(net) = &mut game.net {
            let until = Instant::now() + std::time::Duration::from_secs(10);
            let mut kinds = std::collections::BTreeMap::<String, usize>::new();
            let mut effects = std::collections::BTreeMap::<String, usize>::new();
            // Zapper beams and shields seen at once, at most; one of them.
            let mut zappers = (0, None);
            while Instant::now() < until {
                net.connection.poll()?;
                let z = &net.connection.joined.session.zappers.list;
                if z.len() > zappers.0 {
                    zappers = (z.len(), z.values().next().cloned());
                }
                for event in std::mem::take(&mut net.connection.joined.session.events) {
                    let kind = format!("{event:?}");
                    *kinds.entry(kind.split(['(', ' ']).next().unwrap_or_default().to_string()).or_default() += 1;
                    if let client::Message::PointParticles(n, ..) | client::Message::TrailParticles(_, n, ..) = event {
                        let name = net.effect_names.get(n as usize).map_or(format!("#{n} (unknown)"), Clone::clone);
                        *effects.entry(name).or_default() += 1;
                    }
                    // The server's prints, as they would show.
                    if let client::Message::CsqcTemp(csqc::TempEvent::Print(kind, text, args)) = &event {
                        let how = ["centred", "info", "chat", "silent chat"].get(*kind as usize).copied().unwrap_or("print");
                        println!("{how}: {:?}", chat::prepare(text, args, |_| None));
                    }
                    if let client::Message::CsqcTemp(t) = &event {
                        let variant = format!("{t:?}");
                        *kinds.entry(format!("CsqcTemp {}", variant.split(['(', ' ', '{']).next().unwrap_or_default())).or_default() += 1;
                    }
                }
                // The music asked for, as the game would play it.
                for cd in std::mem::take(&mut net.connection.joined.session.music) {
                    game.sounds.music(cd);
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            println!("events: {kinds:?}");
            println!("particle events: {effects:?}");
            {
                let s = &net.connection.joined.session;
                let at = s.state.entities.get(&s.view_entity).map(|e| e.origin);
                println!("player at {at:.0?}, health {}", s.stats.0[0]);
            }
            if let (Some(_), Some(hosted)) = (load_slot, _hosted.as_ref()) {
                let h: &server::Hosted = hosted;
                let said: Vec<String> = h.log.lock().map(|l| l.lines.iter().filter(|l| l.contains("oad") || l.contains("RestoreGame")).cloned().collect()).unwrap_or_default();
                println!("the server on loading: {said:?}");
            }
            if let (Some(command), Some(hosted)) = (&server_command, _hosted.as_mut()) {
                let h: &mut server::Hosted = hosted;
                h.command(command);
                // Two seconds of the server's answer, its music played.
                let until = Instant::now() + std::time::Duration::from_secs(2);
                while Instant::now() < until {
                    net.connection.poll()?;
                    for cd in std::mem::take(&mut net.connection.joined.session.music) {
                        game.sounds.music(cd);
                    }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                println!("ran on the server: {command}");
            }
            if let (Some(slot), Some(hosted)) = (save_slot, _hosted.as_mut()) {
                let h: &mut server::Hosted = hosted;
                h.save(slot, &saves::description(&game.map_short_name));
                std::thread::sleep(std::time::Duration::from_secs(2));
                let file = server::Folders::data(&shell::server_folders(&options).context("no server")?).join(saves::file_name(slot));
                println!("saved slot {slot}: {}", if file.exists() { "written" } else { "missing" });
                println!("server said:\n{}", h.log.lock().map(|l| l.tail(8)).unwrap_or_default());
            }
            // The map vote, when the match ended (`--server-command
            // endmatch`): its choices; a picture asked of the server, and
            // a vote for the first map, a second each. The vote comes
            // `sv_mapchange_delay` (5 s) after the match's end.
            if server_command.as_deref().is_some_and(|c| c.contains("endmatch")) {
                let until = Instant::now() + std::time::Duration::from_secs(15);
                while Instant::now() < until && net.connection.joined.session.map_vote.is_none() {
                    net.connection.poll()?;
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
            }
            if let Some((_, vote)) = net.connection.joined.session.map_vote.clone() {
                let now = net.connection.joined.session.state.clock.time;
                let choices: Vec<String> = vote.choices().iter().map(|c| format!("{}. {} ({:?})", c.slot + 1, c.name, c.picture)).collect();
                println!("map vote ({}), {} s left: {choices:?}", vote.game_type, vote.seconds_left(now));
                // A second for the picture, then the vote: the only human
                // voting ends it (`map_vote_tick`), and its entity goes.
                let wait = |game: &mut App, seconds: u64| -> Result<()> {
                    let until = Instant::now() + std::time::Duration::from_secs(seconds);
                    while Instant::now() < until {
                        game.net.as_mut().context("no connection")?.connection.poll()?;
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    Ok(())
                };
                game.ask_map_vote_picture(0);
                wait(&mut game, 1)?;
                let picture = game.map_vote().and_then(|(v, _)| v.jpegs.get(&0)).map(|j| rexuiz_assets::image::decode(j, "jpg").map_or("not a JPEG".to_string(), |i| format!("{}x{}", i.width, i.height)));
                println!("map vote: picture of slot 1 from the server: {picture:?}");
                game.vote_map(0);
                wait(&mut game, 2)?;
                match game.map_vote() {
                    Some((vote, _)) => println!("map vote after voting: still open, own vote {}, votes {:?}", vote.own + 1, vote.votes),
                    None => println!("map vote after voting: over"),
                }
            }
            let net = game.net.as_mut().context("no connection")?;
            println!("server game menu: {:?}", net.connection.joined.session.game_menu);
            let s = &net.connection.joined.session;
            let board = nethud::scoreboard(&s.score_labels, &s.flag_subpath, &s.player_scores, &s.scores, (s.view_entity as usize).wrapping_sub(1));
            let rows: Vec<String> = board.players.iter().map(|p| format!("{} cv {:?} cn {:?}", p.name, p.version, p.country)).collect();
            println!("scoreboard: flags {:?}, cv column {}: {rows:?}", board.flags, !board.hide_version);
            if let Some(h) = _hosted.as_ref() {
                let said: Vec<String> = h.log.lock().map(|l| l.lines.iter().filter(|l| l.contains("Game client for")).cloned().collect()).unwrap_or_default();
                println!("server log: {said:?}");
            }
            // Projectiles older than 3 s: a shot stuck where it hit.
            let s = &net.connection.joined.session;
            let now = s.state.clock.time;
            let old: Vec<String> = s.projectiles.list.iter().filter(|(_, p)| now - p.spawn_time > 3.0).map(|(n, p)| format!("#{n} cnt {} at {:.0?}, {:.1} s", p.cnt, p.origin, now - p.spawn_time)).collect();
            println!("projectiles: {} in flight, older than 3 s: {old:?}", s.projectiles.list.len());
            // The waypoint sprites, and what the HUD draws of them.
            let mut marks: Vec<String> = s.markers.0.values().map(|m| format!("{}/{}/{} team {} at {:.0?}", m.names[0], m.names[1], m.names[2], m.team, m.origin.to_array())).collect();
            marks.sort();
            println!("waypoint sprites: {marks:?}");
            if let (n, Some(z)) = &zappers {
                let view = netzapper::View { origin: Vec3::ZERO, forward: Vec3::X, right: Vec3::NEG_Y, up: Vec3::Z, entity: 0, third_person: true };
                let d = z.drawn(&view, net.connection.joined.session.state.clock.time);
                println!("zapper beams at once: {n}; one from {:.0?} to {:.0?}, {} units wide", d.start, d.end, d.width);
            }
            let s = &net.connection.joined.session;
            let names = s.info.as_ref().map(|i| i.models.as_slice()).unwrap_or_default();
            let items: Vec<_> = s
                .state
                .entities
                .values()
                .filter(|e| e.active && names.get((e.model as usize).wrapping_sub(1)).is_some_and(|m| m.starts_with("models/items/")))
                .collect();
            let bright = items.iter().filter(|e| e.effects & 512 != 0).count();
            let ghosts: Vec<String> = items.iter().filter(|e| e.alpha < 255).map(|e| format!("{} alpha {}", names[e.model as usize - 1], e.alpha)).collect();
            println!("server items: {}, {bright} full bright, translucent: {ghosts:?}", items.len());
        }
        let console_width = hud::CONSOLE_HEIGHT * 16.0 / 9.0;
        let drawn: Vec<String> = game.marker_pics(console_width).iter().filter(|p| p.name.starts_with("models/sprites/")).map(|p| format!("{} {:?} at {:.0?}", p.name, p.region, p.pos.to_array())).collect();
        let backs: Vec<String> = game.net_hud(console_width).iter().filter(|p| p.name == "gfx/hud/sb_ammobg").map(|p| format!("{:.0?} {:.2?} alpha {}", p.pos.to_array(), p.color.to_array(), p.alpha)).collect();
        if let Some(net) = &game.net {
            let s = &net.connection.joined.session;
            println!("status bar backgrounds: {backs:?}; team {:?}, specstatus {}, health {}", view_team(s), s.stats.0[nethud::SPECSTATUS], s.stats.0[0]);
        }
        let radar = game.radar_pics(console_width);
        let names: std::collections::BTreeMap<&str, usize> = radar.iter().fold(Default::default(), |mut m, p| {
            *m.entry(p.name.as_str()).or_default() += 1;
            m
        });
        let players = game.net.as_ref().map_or(0, |n| n.connection.joined.session.radar.players.len());
        println!("team radar: overview {:?}, {players} players sent, pictures {names:?}, box {:?}", game.minimap, radar.first().map(|p| (p.pos.to_array(), p.size.to_array())));
        println!("sprites drawn: {drawn:?}, camera at {:.0?} yaw {:.0} pitch {:.0}", game.camera.position.to_array(), game.camera.yaw.to_degrees(), game.camera.pitch.to_degrees());
        // On a server, stay 20 s more and follow its map changes, as the
        // shell does.
        let until = Instant::now() + std::time::Duration::from_secs(20);
        while game.net.is_some() && Instant::now() < until && !game.disconnected() {
            if game.level_changed() {
                let c = game.take_connection().context("a server game")?;
                println!("{} changes level", c.server);
                let (c, vfs) = settle(c, &options.dirs, &options.config.client_dlcs(), &mut |s| println!("{s}"))?;
                game = build_game(&options, vfs, None, Some(c), None)?;
                println!("built the game on {}: {} models", game.map.name, game.models.len());
            } else if let Some(net) = &mut game.net {
                net.connection.poll()?;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        game.leave();
        return Ok(());
    }
    let start = match (play, map_name) {
        _ if demo_file.is_some() => {
            let (path, timedemo) = demo_file.unwrap_or_default();
            Start::DemoFile(path, timedemo)
        }
        (Some(server), _) => Start::Join(server),
        (None, _) if host_map.is_some() => Start::Host(host_map.unwrap_or_default()),
        (None, Some(map)) => Start::Map(map),
        (None, None) => Start::Menu,
    };
    let mut shell = shell::Shell::new(options, start);
    event_loop()?.run_app(&mut shell)?;
    Ok(())
}

/// Join `server` (`--play` or the server browser): the sign-on, then
/// the server's DLC packages. A package already mounted (its
/// `rexdlc_<name>.serverpackage` found) is kept; one downloaded before
/// to a `dlcache` is mounted, as `curl --pak` loads it; the others are
/// downloaded ([`dlc`]) to the user directory's `dlcache` while the
/// connection keeps polling. Returns the connection and the game data
/// with the packages mounted. `status` hears what is being done.
fn join(server: std::net::SocketAddr, dirs: &[PathBuf], dlcs: &[&str], player: client::PlayerInfo, status: &mut dyn FnMut(String)) -> Result<(client::Connection, Vfs)> {
    let c = client::Connection::open(server, player)?;
    status(format!("joining {server}"));
    settle(c, dirs, dlcs, status)
}

/// Play demo file `path`, named `name` (`playdemo`; `timedemo` as fast
/// as it draws): its sign-on read, then its DLC packages mounted, as a
/// [`join`].
fn play_demo(path: &std::path::Path, name: &str, timedemo: bool, resume: demo::Resume, dirs: &[PathBuf], dlcs: &[&str], player: client::PlayerInfo, status: &mut dyn FnMut(String)) -> Result<(client::Connection, Vfs)> {
    let mut demo = demo::Playback::open(path, name, timedemo)?;
    demo.seek_to = resume.seek_to;
    demo.speed = resume.speed;
    demo.paused = resume.paused;
    let c = client::Connection::play_demo(demo, player)?;
    status(format!("playing demo {name}"));
    settle(c, dirs, dlcs, status)
}

/// Wait on `c` for the end of a sign-on (the join's, or a new level's
/// after a map change), [`JOIN_TIMEOUT`] seconds at most from now, then
/// mount the level's DLC packages as [`join`] says.
fn settle(mut c: client::Connection, dirs: &[PathBuf], dlcs: &[&str], status: &mut dyn FnMut(String)) -> Result<(client::Connection, Vfs)> {
    let server = c.label();
    let mut vfs = open_vfs(dirs)?;
    let deadline = c.elapsed() + JOIN_TIMEOUT;
    while !c.closed && c.joined.session.signon < client::SIGNONS && c.elapsed() < deadline {
        c.poll()?;
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let s = &c.joined.session;
    anyhow::ensure!(
        s.signon == client::SIGNONS,
        "{server}: the join did not finish (handshake {:?}, sign-on stage {} of {})",
        c.joined.handshake,
        s.signon,
        client::SIGNONS
    );
    // The server's DLC packages: what it names after the sign-on
    // (`dlc_read`), up to 3 seconds more. A package already mounted
    // (its `rexdlc_<name>.serverpackage` found) is kept; one
    // downloaded before to a `dlcache` is mounted, as `curl --pak`
    // loads it; the others are downloaded ([`dlc`]) to the user
    // directory's `dlcache` while the connection keeps polling.
    let waited = c.elapsed();
    while !c.closed && c.joined.session.dlc.is_none() && c.elapsed() < waited + 3.0 {
        c.poll()?;
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // The player's own DLC first (`dlcs`: the weapon models the menu
    // loads at start, [`config::Config::client_dlcs`]), then Rexuiz's base
    // DLC (which the game's menu always loads, so servers do not name
    // them: [`dlc::BASE`]; only the player models are downloaded when
    // missing), then the server's.
    let mut missing = Vec::new();
    let own = dlcs.iter().map(|d| d.to_string());
    let base = dlc::BASE.iter().map(|d| d.to_string());
    for name in own.chain(base).chain(c.joined.session.dlc.clone().unwrap_or_default()) {
        if !dlc::valid_name(&name) || vfs.exists(&dlc::marker(&name)) {
            continue;
        }
        match vfs.mount_cached_pk3(dirs, &dlc::pk3_name(&name)) {
            Some(path) => println!("DLC {name}: {}", path.display()),
            None if dlc::BASE.contains(&name.as_str()) && !dlc::BASE_NEEDED.contains(&name.as_str()) => {}
            None => missing.push(name),
        }
    }
    // The map's packages (`curl --pak`): one whose files are all there
    // is skipped (`--for`); one in a `dlcache` is mounted; the others are
    // downloaded there over http(s), or over the game connection for
    // `udp:/` ([`udp_download`]).
    let mut paks: Vec<client::PakRequest> = Vec::new();
    let mut udp = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for request in c.joined.session.paks.clone() {
        // A package asked for twice (a map's and a server package) once.
        if !seen.insert(request.name.clone()) {
            continue;
        }
        if !request.files.is_empty() && request.files.iter().all(|f| vfs.exists(f)) {
            continue;
        }
        if !dlc::valid_pak_name(&request.name) {
            eprintln!("map package {:?}: not a package name", request.name);
            continue;
        }
        match vfs.mount_cached_pk3(dirs, &request.name) {
            Some(path) => println!("map package {}: {}", request.name, path.display()),
            None if request.url.starts_with("udp:") => udp.push(request.name),
            None => paks.push(request),
        }
    }
    if let Some(cache) = dlc::cache_dir() {
        for name in udp {
            match udp_download(&mut c, &name, &cache, status).and_then(|path| vfs.mount_pk3(&path).map(|()| path)) {
                Ok(path) => println!("map package {name}: downloaded from the server to {}", path.display()),
                Err(e) => eprintln!("map package {name}: {e:#}"),
            }
        }
    }
    if let (false, Some(cache)) = (paks.is_empty(), dlc::cache_dir()) {
        status(format!("downloading {}", paks.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ")));
        // `cl_curl_maxdownloads` at a time, sharing `cl_curl_maxspeed`
        // or a server's slower `--maxspeed`.
        let limits = c.downloads;
        let throttle = dlc::Throttle::new(limits.bytes_per_second(paks.iter().map(|p| p.max_speed)));
        let fetch = std::thread::spawn(move || {
            dlc::parallel(paks, limits.parallel, |p| {
                let got = dlc::fetch_pak(&p.url, &p.name, &p.files, &cache, &throttle);
                (p.name, got)
            })
        });
        while !fetch.is_finished() {
            if !c.closed {
                c.poll()?;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        for (name, got) in fetch.join().map_err(|_| anyhow::anyhow!("the download thread panicked"))? {
            match got.and_then(|path| vfs.mount_pk3(&path).map(|()| path)) {
                Ok(path) => println!("map package {name}: downloaded to {}", path.display()),
                Err(e) => eprintln!("map package {name}: {e:#}"),
            }
        }
    }
    if let (false, Some(cache)) = (missing.is_empty(), dlc::cache_dir()) {
        let repos = c.joined.session.dlc_repos.clone();
        status(format!("downloading {} to {}", missing.join(", "), cache.display()));
        let limits = c.downloads;
        let throttle = dlc::Throttle::new(limits.bytes_per_second([]));
        let fetch = std::thread::spawn(move || {
            let repo = dlc::find_repo(&repos);
            dlc::parallel(missing, limits.parallel, |name| {
                let got = match &repo {
                    Some(repo) => dlc::fetch(repo, &name, &cache, &throttle),
                    None => Err(anyhow::anyhow!("no repository answered")),
                };
                (name, got)
            })
        });
        while !fetch.is_finished() {
            if !c.closed {
                c.poll()?;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        for (name, got) in fetch.join().map_err(|_| anyhow::anyhow!("the download thread panicked"))? {
            match got.and_then(|path| vfs.mount_pk3(&path).map(|()| path)) {
                Ok(path) => println!("DLC {name}: downloaded to {}", path.display()),
                Err(e) => eprintln!("DLC {name}: {e:#}"),
            }
        }
    }
    Ok((c, vfs))
}

/// Download pack `name` over the game connection `c` (`download`, as the
/// engine does for `udp:/`) into the `cache` folder, telling `status`
/// how far it got. The server sends the blocks, acknowledged in the
/// input packets, then the size and CRC, checked here. Returns the file
/// written. Errors: the server refused or stopped, a corrupt file, no
/// block for 15 s, the connection closed, or the file not written.
fn udp_download(c: &mut client::Connection, name: &str, cache: &std::path::Path, status: &mut dyn FnMut(String)) -> Result<PathBuf> {
    let s = &mut c.joined.session;
    s.download_end = None;
    s.command(&format!("download {name}"));
    status(format!("downloading {name} from the server"));
    let (mut progress, mut said) = ((c.elapsed(), 0usize), 0);
    let data = loop {
        anyhow::ensure!(!c.closed, "the connection closed");
        c.poll()?;
        let s = &mut c.joined.session;
        if let Some(end) = s.download_end.take() {
            match end {
                client::DownloadEnd::Done(got, data) if got == name => break data,
                client::DownloadEnd::Done(got, _) => anyhow::bail!("the server sent {got} instead"),
                client::DownloadEnd::Failed(what, why) => anyhow::bail!("{}: {why}", if what.is_empty() { name } else { &what }),
            }
        }
        let (got, size) = s.download.as_ref().map_or((0, 0), |d| (d.received, d.data.len()));
        if got != progress.1 {
            progress = (c.elapsed(), got);
            let percent = got * 100 / size.max(1);
            if percent >= said + 10 {
                said = percent;
                status(format!("downloading {name} from the server: {percent} %"));
            }
        } else if c.elapsed() > progress.0 + 15.0 {
            c.joined.session.command("stopdownload");
            anyhow::bail!("no data for 15 s");
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    };
    std::fs::create_dir_all(cache)?;
    let path = cache.join(name);
    let part = cache.join(format!("{name}.part"));
    std::fs::write(&part, &data).with_context(|| format!("writing {}", part.display()))?;
    std::fs::rename(&part, &path).with_context(|| format!("writing {}", path.display()))?;
    Ok(path)
}

/// Whether one of `dirs` holds a package (`.pk3`): the base game data,
/// without which a server's map has little to draw with.
pub fn has_game_data(dirs: &[PathBuf]) -> bool {
    dirs.iter().any(|d| std::fs::read_dir(d).is_ok_and(|mut e| e.any(|e| e.is_ok_and(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("pk3"))))))
}

/// [`open_vfs`] for a local map, with the player's own DLC (`dlcs`,
/// [`config::Config::client_dlcs`]) found in a `dlcache` mounted over it;
/// one not there yet is left out (a server's join downloads it).
pub fn open_local(dirs: &[PathBuf], dlcs: &[&str]) -> Result<Vfs> {
    let mut vfs = open_vfs(dirs)?;
    for name in dlcs {
        if !vfs.exists(&dlc::marker(name))
            && let Some(path) = vfs.mount_cached_pk3(dirs, &dlc::pk3_name(name))
        {
            println!("DLC {name}: {}", path.display());
        }
    }
    Ok(vfs)
}

/// The game data of `dirs`, mounted in order.
fn open_vfs(dirs: &[PathBuf]) -> Result<Vfs> {
    let mut vfs = Vfs::new();
    for dir in dirs {
        vfs.mount_game_dir(dir)?;
    }
    Ok(vfs)
}

/// Build the game on `map_name` (`None`: the first map of the data):
/// the map, its models and pools, the players or the server's entities
/// when `connection` is given (its map is then the server's). `vfs` is
/// the game data, with a server's DLC packages mounted.
/// Its sounds play on `mixer` (none: silently).
fn build_game(o: &Options, vfs: Vfs, map_name: Option<String>, connection: Option<client::Connection>, mixer: Option<audio::SharedMixer>) -> Result<App> {
    build_game_with(o, vfs, map_name, connection, mixer, audio::SoundCache::default())
}

/// `REXUIZ_FRAME_PROFILE`: how long each step of a map's loading takes,
/// printed on one line at the end.
struct LoadTimes {
    last: Instant,
    line: Option<String>,
}

impl LoadTimes {
    fn new() -> Self {
        Self { last: Instant::now(), line: std::env::var_os("REXUIZ_FRAME_PROFILE").map(|_| String::new()) }
    }

    /// The step that ends here.
    fn part(&mut self, name: &str) {
        if let Some(line) = &mut self.line {
            line.push_str(&format!(" {name} {},", self.last.elapsed().as_millis()));
        }
        self.last = Instant::now();
    }

    fn print(self, what: &str) {
        if let Some(line) = self.line {
            println!("{what} (ms):{}", line.trim_end_matches(','));
        }
    }
}

/// [`build_game`] with the sounds of `sounds` already loaded: a game
/// built again in place (the map editor's change).
fn build_game_with(o: &Options, mut vfs: Vfs, map_name: Option<String>, connection: Option<client::Connection>, mixer: Option<audio::SharedMixer>, sounds: audio::SoundCache) -> Result<App> {
    let Options {
        fullscreen: _,
        screenshots: _,
        config,
        particles: with_particles,
        decals: with_decals,
        dirs,
        dlc_dir,
        rm,
        move_sound_settings,
        physics,
        vsync: _,
        culling,
        camera_start,
        benchmark,
        quality,
        mut show_players,
        laser_trace,
        player_model_path,
        weapon_name,
        multisample: _,
        adapter: _,
    } = o.clone();
    let mut map_name = map_name;
    let mut times = LoadTimes::new();
    // `r_texture_dds_load`: `dds/<name>.dds` before the other files.
    rexuiz_assets::image::set_dds_load(config.game_number("r_texture_dds_load", 0.0) != 0.0);
    // `gl_texturecompression` 1 (fast) or 2 (high quality): plain
    // textures compressed to BC1/BC3, or ETC2 on a GPU without BC, cached
    // in `~/.rexuiz/viewer-cache/textures`.
    let effort = match config.game_number("gl_texturecompression", 0.0) as i32 {
        1 => Some(rexuiz_assets::compressed::Effort::Fast),
        n if n >= 2 => Some(rexuiz_assets::compressed::Effort::High),
        _ => None,
    };
    let target = render::compression_target(&config.game_cvar("viewer_texture_compression_format").unwrap_or_default());
    let cache = rexuiz_assets::home_dir().map(|h| h.join(".rexuiz/viewer-cache/textures"));
    rexuiz_assets::image::set_compression(effort.zip(target).zip(cache).map(|((e, t), c)| (e, t, c)));
    let on_server = connection.is_some();
    if let Some(c) = &connection {
        let s = &c.joined.session;
        let world = s.info.as_ref().and_then(|i| i.models.first()).context("the server sent no map")?;
        map_name = Some(world.trim_start_matches("maps/").trim_end_matches(".bsp").to_string());
        show_players = false;
    }
    // A map downloaded from a server lives only in the download cache: mount
    // its pack before the shader scripts are read, since it may carry some.
    if let Some(name) = &map_name {
        if let Some(pack) = vfs.mount_cached_map(&dirs, name) {
            println!("{name}: mounted {} from the download cache", pack.display());
        }
    }
    let map_name = match map_name {
        Some(name) => name,
        None => vfs.list("maps/", ".bsp").into_iter().next().context("no map found in the game data")?,
    };
    // The DLCs of the weapons on the map, before anything is read from
    // them.
    if let Some(dlc_dir) = &dlc_dir {
        for name in map_dlcs(&vfs, &map_name, rm) {
            let dir = dlc_dir.join(name);
            if dir.is_dir() {
                vfs.mount_game_dir(&dir)?;
                println!("{map_name}: mounted the {name} DLC");
            } else {
                eprintln!("{map_name}: the {name} DLC is not in {}", dlc_dir.display());
            }
        }
    }
    times.part("packages");
    // The game's cvar defaults, from the configs of the data now mounted.
    println!("{} game cvars", cvars::load(&vfs));
    times.part("cvars");
    let mut shaders = ShaderLibrary::load(&vfs);
    shaders.detail = quality.detailed();
    shaders.reflections = quality.water;
    times.part("shaders");
    let start = Instant::now();
    let mut map = Map::load(&vfs, &shaders, &map_name)?;
    // A `.map` opened (realtime mode): its editor, on the file itself.
    let editor = map_name
        .ends_with(".map")
        .then(|| Map::source_name(&vfs, &map_name).and_then(|n| vfs.source_path(&n)))
        .flatten()
        .and_then(|path| editor::Editor::open(path).inspect_err(|e| eprintln!("map editor: {e}")).ok())
        .map(|mut e| {
            e.textures = editor::texture_list(&vfs, &shaders);
            e
        });
    // `rm 1`: the flak and the pry axe in place of the super shotgun and
    // the chainsaw, before anything reads the item classes.
    for entity in &mut map.entities {
        if let Some(class) = rexuiz_assets::items::registered_class(entity.classname(), rm) {
            entity.fields.insert("classname".into(), class.into());
        }
    }
    println!(
        "{}: {} triangles, {} materials, {} lightmaps, loaded in {} ms",
        map.name,
        map.world.indices.len() / 3,
        map.materials.len(),
        map.lightmaps.len(),
        start.elapsed().as_millis()
    );
    // The textures drawn as the magenta checkerboard: reported in the
    // log, and on screen (a phone has no log to read) with the first
    // file that failed to read or decode.
    let missing: Vec<&str> = map.materials.iter().filter(|m| m.image.is_none() && m.frames.is_empty() && !m.hidden()).map(|m| m.name.as_str()).collect();
    let texture_report = (!missing.is_empty()).then(|| {
        let shown: Vec<&str> = missing.iter().take(3).copied().collect();
        let error = rexuiz_assets::image::first_error().map_or(String::new(), |e| format!(" (first error: {e})"));
        // The packages mounted outside the download cache, with their
        // files indexed and entries: a package that opens but lists
        // nothing shows here.
        let archives: Vec<String> = vfs
            .archives()
            .into_iter()
            .filter(|(path, _, _)| !path.components().any(|c| c.as_os_str() == "dlcache"))
            .map(|(path, files, entries)| format!("{} {files}/{entries}", path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned())))
            .collect();
        // The data folders searched, with the packages each holds now.
        let folders: Vec<String> = o
            .dirs
            .iter()
            .map(|d| {
                let pk3s = std::fs::read_dir(d).map_or(0, |e| e.filter_map(Result::ok).filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("pk3"))).count());
                format!("{} ({pk3s} packages)", d.display())
            })
            .collect();
        format!(
            "{} of {} textures not found: {}{}{error}\nfolders: {}; HOME {}\npackages: {}",
            missing.len(),
            map.materials.len(),
            shown.join(", "),
            if missing.len() > shown.len() { ", ..." } else { "" },
            if folders.is_empty() { "none".to_string() } else { folders.join(", ") },
            rexuiz_assets::home_dir().unwrap_or_default().display(),
            archives.join(", ")
        )
    });
    if let Some(report) = &texture_report {
        eprintln!("{report}");
    }

    times.part("map");
    // Load each model once, then place a lit copy for every entity.
    let mut by_path: HashMap<String, usize> = HashMap::new();
    let mut models: Vec<PlacedModel> = Vec::new();
    // (entity, origin, model, copy of that model) for the pickups.
    let mut placed_entities: Vec<(usize, [f32; 3], usize, usize)> = Vec::new();
    for entity in map.entity_models() {
        if connection.is_some() {
            break;
        }
        let path = entity.path;
        let index = match by_path.get(&path) {
            Some(&i) => i,
            None => match load_model(&vfs, &shaders, &path) {
                Ok(parts) => {
                    models.push(PlacedModel { parts, instances: Vec::new() });
                    by_path.insert(path.clone(), models.len() - 1);
                    models.len() - 1
                }
                Err(e) => {
                    eprintln!("{e:#}");
                    by_path.insert(path.clone(), usize::MAX);
                    continue;
                }
            },
        };
        if let Some(model) = models.get_mut(index) {
            let yaw = if entity.spins { 0.0 } else { entity.yaw };
            let parts = map.place_model(&model.parts, entity.origin, yaw);
            placed_entities.push((entity.entity, entity.origin, index, model.instances.len()));
            model.instances.push(Instance { origin: entity.origin, spins: entity.spins, parts });
        }
    }
    // The renderer numbers copies model by model.
    let first_copy: Vec<usize> = models
        .iter()
        .scan(0, |n, m| {
            let first = *n;
            *n += m.instances.len();
            Some(first)
        })
        .collect();
    let placed: Vec<(usize, [f32; 3], usize)> =
        placed_entities.iter().map(|&(e, o, m, k)| (e, o, first_copy[m] + k)).collect();
    times.part("entities");
    let items = pickups::Items::new(&map, &placed);
    // Players: one copy at each spawn point, standing on the floor, and
    // one for yourself, shown in third person.
    let mut figures = Vec::new();
    let mut own_figure = None;
    // `_cl_name Player` and `_cl_color 102`, then the figures, named
    // after the bots of `bots.txt`.
    let mut score_players =
        vec![scoreboard::Player::local("Player".into(), DEFAULT_COLORMAP, false)];
    let bot_names = vfs.read("bots.txt").map(|d| scoreboard::bot_names(&String::from_utf8_lossy(&d))).unwrap_or_default();
    // `--player-model`, else the Player settings' model, if it is there.
    let player_model_path = if player_model_path == PLAYER_MODEL {
        config.player_model().filter(|m| vfs.exists(m)).unwrap_or(player_model_path)
    } else {
        player_model_path
    };
    let player_model = if show_players && !benchmark {
        match load_animated_model(&vfs, &shaders, &player_model_path) {
            Ok(m) => Some(m),
            Err(e) => {
                eprintln!("{e:#}");
                None
            }
        }
    } else {
        None
    };
    let mut player_weapon = None;
    let mut own_weapons: Vec<OwnWeapon> = Vec::new();
    let mut own_pool_weapon = None;
    let weapon_parts = player_model.as_ref().and_then(|model| {
        // `weapon_model_attach_to_player`: the hand bone of a skeletal
        // player, `tag_weapon` otherwise; `o_` model if any, else `v_`.
        model.skeleton.bone("bip01 r hand").or_else(|| model.skeleton.bone("tag_weapon"))?;
        held_weapon_model(&vfs, &shaders, &weapon_name)
    });
    if let Some(model) = &player_model {
        let (base, bones) = model.pose_with_bones(anim::IDLE, 0.0);
        let hand = model.skeleton.bone("bip01 r hand").or_else(|| model.skeleton.bone("tag_weapon"));
        let colors = Colormap::load(&vfs);
        let spawns: Vec<([f32; 3], f32, u8)> = map
            .entities
            .iter()
            .filter(|e| e.classname().starts_with("info_player_"))
            .filter_map(|e| {
                // Team spawn points wear their team's colours.
                let colormap = match e.classname() {
                    "info_player_team1" => team_colormap(TEAM_RED),
                    "info_player_team2" => team_colormap(TEAM_BLUE),
                    "info_player_team3" => team_colormap(TEAM_YELLOW),
                    "info_player_team4" => team_colormap(TEAM_PINK),
                    _ => DEFAULT_COLORMAP,
                };
                Some((e.vec3("origin")?, e.float("angle").unwrap_or(0.0), colormap))
            })
            .collect();
        let stand = |origin: [f32; 3]| {
            // Fall onto the floor like a player spawning 1 unit up.
            let start = Vec3::from(origin) + Vec3::Z;
            let t = map.collision.trace(
                start.into(),
                (start - Vec3::Z * 4096.0).into(),
                player::STAND_MINS.into(),
                player::STAND_MAXS.into(),
                CONTENTS_SOLID | CONTENTS_PLAYERCLIP,
            );
            if t.start_solid { start } else { Vec3::from(t.end) }
        };
        // You start at the first spawn point on foot: leave it free.
        let own_spawn = map.spawn_point().filter(|_| camera_start.is_none()).map(|s| s.0);
        let places: Vec<(Vec3, f32, u8)> = spawns
            .iter()
            .filter(|s| Some(s.0) != own_spawn)
            .map(|&(o, yaw, c)| (stand(o), yaw, c))
            .chain(std::iter::once((Vec3::ZERO, 0.0, DEFAULT_COLORMAP)))
            .collect();
        // Then one corpse slot per standing player, in its colours.
        let own = places.len() - 1;
        for (n, place) in places[..own].iter().enumerate() {
            let name = bot_names.get(n).cloned().unwrap_or_else(|| format!("Bot{}", n + 1));
            score_players.push(scoreboard::Player::local(name, place.2, true));
        }
        let places: Vec<(Vec3, f32, u8)> = places.iter().chain(&places[..own]).copied().collect();
        for n in 0..places.len() {
            let (origin, yaw, _) = places[n];
            let is_corpse = n > own;
            figures.push(Figure {
                instance: 0,
                weapon_instance: None,
                held: None,
                origin,
                yaw,
                scene: anim::IDLE,
                // Spread the idle animations so they do not move together.
                started: -(n as f32) * 0.37,
                posed: None,
                solid: None,
                pain_until: 0.0,
                box_changed: false,
                body: Player::new(origin),
                home: origin,
                hidden: is_corpse,
                corpse: (n < own).then_some(own + 1 + n),
                is_corpse,
            });
        }
        // One copy of the model per colour, as the colours are baked
        // into its textures.
        let mut numbers: Vec<u8> = places.iter().map(|p| p.2).collect();
        numbers.sort_unstable();
        numbers.dedup();
        for number in numbers {
            let materials = match &colors {
                Some(colors) => model.colored_materials(colors, number),
                None => model.parts.iter().map(|p| p.material.clone()).collect(),
            };
            let parts = materials
                .into_iter()
                .zip(&model.parts)
                .zip(&base)
                .map(|((material, p), vertices)| ModelPart { material, vertices: vertices.clone(), indices: p.indices.clone() })
                .collect();
            let mut placed = PlacedModel { parts, instances: Vec::new() };
            let first = models.iter().map(|m| m.instances.len()).sum::<usize>();
            for (n, &(origin, yaw, _)) in places.iter().enumerate().filter(|(_, p)| p.2 == number) {
                figures[n].instance = first + placed.instances.len();
                placed.instances.push(Instance {
                    origin: origin.into(),
                    spins: false,
                    parts: map.place_vertices(base.iter().map(Vec::as_slice), origin.into(), yaw),
                });
            }
            models.push(placed);
        }
        if let (Some(parts), Some(hand)) = (weapon_parts, hand) {
            let held = attach(&parts, &bones[hand]);
            player_weapon = Some((parts.clone(), hand));
            let mut placed = PlacedModel { parts, instances: Vec::new() };
            let first = models.iter().map(|m| m.instances.len()).sum::<usize>();
            for (n, f) in figures.iter_mut().enumerate() {
                f.weapon_instance = Some(first + n);
                placed.instances.push(Instance {
                    origin: f.origin.into(),
                    spins: false,
                    parts: map.place_vertices(held.iter().map(Vec::as_slice), f.origin.into(), f.yaw),
                });
            }
            models.push(placed);
            // Yours holds the weapon in your hand: one copy of each.
            own_pool_weapon = figures[own].weapon_instance;
            let f = &figures[own];
            for name in weapons::PRIORITY {
                let Some(parts) = held_weapon_model(&vfs, &shaders, name) else { continue };
                let first = models.iter().map(|m| m.instances.len()).sum::<usize>();
                let parts_placed = map.place_vertices(attach(&parts, &bones[hand]).iter().map(Vec::as_slice), f.origin.into(), f.yaw);
                own_weapons.push((name, parts.clone(), first));
                models.push(PlacedModel { parts, instances: vec![Instance { origin: f.origin.into(), spins: false, parts: parts_placed }] });
            }
        }
        own_figure = Some(own);
        // The standing players are solid, with the player box of
        // `PL_MIN`/`PL_MAX`, like players in the game; corpse slots are
        // solid once in use.
        for (_, f) in figures.iter_mut().enumerate().filter(|(n, _)| *n != own) {
            let (mins, maxs) = if f.is_corpse {
                (Vec3::from(BOX_AWAY), Vec3::from(BOX_AWAY) + Vec3::ONE)
            } else {
                (f.origin + player::STAND_MINS, f.origin + player::STAND_MAXS)
            };
            f.solid = Some(map.collision.add_box(mins.into(), maxs.into(), CONTENTS_BODY));
        }
    }
    times.part("players");
    // A pool for each kind of projectile, last so that the copies above keep their
    // numbers; hidden until shots fly.
    let mut shots = Vec::new();
    for (kind, model, trace, scale) in
        [
            (weapons::ImpactKind::Laser, shots::MODEL, laser_trace, 1.0),
            (weapons::ImpactKind::Rocket, shots::ROCKET_MODEL, 0.0, 2.0),
            (weapons::ImpactKind::Grenade, shots::GRENADE_MODEL, 0.0, 1.0),
            (weapons::ImpactKind::Plasma, shots::ELECTRO_BEAM_MODEL, 0.0, 1.0),
            (weapons::ImpactKind::PlasmaBall, shots::ELECTRO_BALL_MODEL, 0.0, 1.0),
            (weapons::ImpactKind::Crylink, shots::CRYLINK_MODEL, 0.0, 1.0),
            (weapons::ImpactKind::CrylinkBig, shots::CRYLINK_MODEL, 0.0, 1.0),
            (weapons::ImpactKind::Hagar, shots::HAGAR_MODEL, 0.0, 0.4),
            (weapons::ImpactKind::HagarMine, shots::HAGAR_MODEL, 0.0, 1.0),
            (weapons::ImpactKind::Hlac, shots::HLAC_MODEL, 0.0, 1.0),
            (weapons::ImpactKind::BigPellet, shots::BIG_PELLET_MODEL, 0.0, 3.0),
            (weapons::ImpactKind::Hook, shots::HOOK_MODEL, 0.0, 1.0),
            (weapons::ImpactKind::HookBomb, shots::GRENADE_MODEL, 0.0, 1.0),
            (weapons::ImpactKind::FlakBomb, shots::GRENADE_MODEL, 0.0, 1.0),
            (weapons::ImpactKind::PryAxe, shots::PRYAXE_MODEL, 0.0, 1.0),
            (weapons::ImpactKind::PortoRed, shots::GRENADE_MODEL, 0.0, 4.0),
            (weapons::ImpactKind::PortoBlue, shots::GRENADE_MODEL, 0.0, 4.0),
        ]
    {
        match load_model(&vfs, &shaders, model) {
            Ok(parts) => {
                let base: Vec<Vec<rexuiz_assets::bsp::Vertex>> = parts.iter().map(|p| p.vertices.clone()).collect();
                let autosprite = parts.iter().map(|p| p.material.info.as_ref().is_some_and(|i| i.autosprite)).collect();
                let first = models.iter().map(|m| m.instances.len()).sum::<usize>();
                let instances = (0..shots::POOL).map(|_| Instance { origin: [0.0; 3], spins: false, parts: base.clone() }).collect();
                models.push(PlacedModel { parts, instances });
                shots.push((kind, shots::Shots { base, autosprite, first, trace, scale, color: shot_tint(kind) }));
            }
            Err(e) => eprintln!("{model} will not be drawn: {e:#}"),
        }
    }
    // Copies of the portal for each of its skins: 0 the way in, 1 the way
    // out, 2 waiting or broken.
    let mut portal_copies = Vec::new();
    for skin in 0..3 {
        match rexuiz_assets::map::load_model_skin(&vfs, &shaders, PORTAL_MODEL, skin) {
            Ok(parts) => {
                let base: Vec<Vec<rexuiz_assets::bsp::Vertex>> = parts.iter().map(|p| p.vertices.clone()).collect();
                let first = models.iter().map(|m| m.instances.len()).sum::<usize>();
                let instances = (0..PORTAL_POOL).map(|_| Instance { origin: [0.0; 3], spins: false, parts: base.clone() }).collect();
                models.push(PlacedModel { parts, instances });
                portal_copies.push((skin, base, first));
            }
            Err(e) => {
                eprintln!("{PORTAL_MODEL} will not be drawn: {e:#}");
                break;
            }
        }
    }
    // Copies of each gib and casing model; a body's gibs use skin 0
    // (`gib.skin = specnum`, human).
    let mut debris_copies = Vec::new();
    for model in debris::Model::ALL {
        let path = model.path();
        let loaded = if path.ends_with(".md3") { rexuiz_assets::map::load_model_skin(&vfs, &shaders, path, 0) } else { load_model(&vfs, &shaders, path) };
        match loaded {
            Ok(parts) => {
                let base: Vec<Vec<rexuiz_assets::bsp::Vertex>> = parts.iter().map(|p| p.vertices.clone()).collect();
                let first = models.iter().map(|m| m.instances.len()).sum::<usize>();
                let instances = (0..model.pool()).map(|_| Instance { origin: [0.0; 3], spins: false, parts: base.clone() }).collect();
                models.push(PlacedModel { parts, instances });
                debris_copies.push((model, base, first));
            }
            Err(e) => eprintln!("{path} will not be drawn: {e:#}"),
        }
    }
    times.part("pools");
    // One copy holding every impact particle, drawn with the particle font.
    let particles = match rexuiz_assets::image::load(&vfs, particles::FONT) {
        Some(mut image) => {
            particles::premultiply(std::sync::Arc::<Vec<u8>>::make_mut(&mut image.rgba));
            let layout = vfs.read(&format!("{}.txt", particles::FONT)).map(|d| String::from_utf8_lossy(&d).into_owned());
            let first = models.iter().map(|m| m.instances.len()).sum::<usize>();
            for blend in [rexuiz_assets::shader::Blend::Additive, rexuiz_assets::shader::Blend::Alpha, rexuiz_assets::shader::Blend::InverseModulate] {
                // `gl_picmip` leaves the particle font alone.
                let info = rexuiz_assets::shader::ShaderInfo { name: particles::FONT.into(), blend, two_sided: true, no_picmip: true, ..Default::default() };
                let material =
                    rexuiz_assets::Material { name: particles::FONT.into(), info: Some(info), image: Some(image.clone()), frames: Vec::new(), detail: Default::default(), glows: Vec::new() };
                let vertices = vec![rexuiz_assets::bsp::Vertex::default(); particles::CAPACITY * 4];
                models.push(PlacedModel {
                    parts: vec![ModelPart { material, vertices: vertices.clone(), indices: particles::quad_indices() }],
                    instances: vec![Instance { origin: [0.0; 3], spins: false, parts: vec![vertices] }],
                });
            }
            let tiles = particles::font_tiles(layout.as_deref());
            let info = match vfs.read(particles::EFFECT_INFO) {
                Some(text) => particles::EffectInfo::parse(&String::from_utf8_lossy(&text)),
                None => {
                    eprintln!("{} not found: no particle effects", particles::EFFECT_INFO);
                    particles::EffectInfo::default()
                }
            };
            Some((particles::Particles::new(info, tiles), [first, first + 1, first + 2], image, tiles))
        }
        None => {
            eprintln!("impact effects will not be drawn: {} not found", particles::FONT);
            None
        }
    };
    // One copy holding every scorch mark, with the same font.
    let decals = particles.as_ref().map(|(_, _, image, tiles)| {
        let info = rexuiz_assets::shader::ShaderInfo {
            name: particles::FONT.into(),
            blend: rexuiz_assets::shader::Blend::InverseModulate,
            two_sided: true,
            no_picmip: true,
            ..Default::default()
        };
        let material = rexuiz_assets::Material { name: particles::FONT.into(), info: Some(info), image: Some(image.clone()), frames: Vec::new(), detail: Default::default(), glows: Vec::new() };
        let vertices = vec![rexuiz_assets::bsp::Vertex::default(); decals::CAPACITY * 4];
        let instance = models.iter().map(|m| m.instances.len()).sum::<usize>();
        let indices = particles::quad_indices_for(decals::CAPACITY);
        models.push(PlacedModel {
            parts: vec![ModelPart { material, vertices: vertices.clone(), indices }],
            instances: vec![Instance { origin: [0.0; 3], spins: false, parts: vec![vertices] }],
        });
        (decals::Decals::new(*tiles), instance)
    });
    // Switched off in the menus or the command line: their copies stay,
    // never filled.
    let decals = decals.filter(|_| with_decals);
    let particles = particles.map(|(p, instances, _, _)| (p, instances)).filter(|_| with_particles);
    // One copy for each beam texture, rewritten every frame.
    let mut beam_copies = Vec::new();
    for (texture, blend) in BEAM_TEXTURES {
        let Some(mut image) = rexuiz_assets::image::load(&vfs, texture) else {
            eprintln!("{texture} not found: its beams will not be drawn");
            continue;
        };
        let blend_mode = match blend {
            beams::Blend::Add => {
                particles::premultiply(std::sync::Arc::<Vec<u8>>::make_mut(&mut image.rgba));
                rexuiz_assets::shader::Blend::Additive
            }
            beams::Blend::Alpha => rexuiz_assets::shader::Blend::Alpha,
        };
        let info = rexuiz_assets::shader::ShaderInfo { name: texture.into(), blend: blend_mode, two_sided: true, ..Default::default() };
        let material = rexuiz_assets::Material { name: texture.into(), info: Some(info), image: Some(image), frames: Vec::new(), detail: Default::default(), glows: Vec::new() };
        let vertices = vec![rexuiz_assets::bsp::Vertex::default(); beams::CAPACITY * 4];
        let instance = models.iter().map(|m| m.instances.len()).sum::<usize>();
        models.push(PlacedModel {
            parts: vec![ModelPart { material, vertices: vertices.clone(), indices: particles::quad_indices_for(beams::CAPACITY) }],
            instances: vec![Instance { origin: [0.0; 3], spins: false, parts: vec![vertices] }],
        });
        beam_copies.push((texture, blend, instance));
    }
    // The players' flags, in one copy. Lit as the models are.
    let back_flags = on_server.then(|| flags::Atlas::new(|code| rexuiz_assets::image::load(&vfs, &scoreboard::flag_picture(&scoreboard::flag_folder(""), code, 0.0)))).flatten().map(|atlas| {
        let info = rexuiz_assets::shader::ShaderInfo { name: flags::TEXTURE.into(), blend: rexuiz_assets::shader::Blend::Alpha, two_sided: true, no_picmip: true, ..Default::default() };
        let material = rexuiz_assets::Material { name: flags::TEXTURE.into(), info: Some(info), image: Some(atlas.image.clone()), frames: Vec::new(), detail: Default::default(), glows: Vec::new() };
        let vertices = vec![rexuiz_assets::bsp::Vertex::default(); flags::CAPACITY * 4];
        let instance = models.iter().map(|m| m.instances.len()).sum::<usize>();
        models.push(PlacedModel {
            parts: vec![ModelPart { material, vertices: vertices.clone(), indices: particles::quad_indices_for(flags::CAPACITY) }],
            instances: vec![Instance { origin: [0.0; 3], spins: false, parts: vec![vertices] }],
        });
        (atlas, instance)
    });
    times.part("particles");
    // The first-person weapons, one copy each, posed every frame.
    let mut view_weapons = Vec::new();
    let mut view_masks = Vec::new();
    let mut left_weapons = Vec::new();
    // On a server, the server's weapon in hand ([`App::pose_view_weapon`]).
    if (show_players || on_server) && !benchmark {
        for name in VIEW_WEAPONS {
            let Some(model) = viewmodel::WeaponModel::load(&vfs, &shaders, name) else { continue };
            let still = weapons::WeaponView { weapon: name.to_string(), scene: weapons::ViewScene::Idle, seconds: 0.0, lowered: 0.0 };
            let (hand, gun) = model.pose(&still);
            let copy = |models: &mut Vec<PlacedModel>, parts: Vec<ModelPart>, vertices: Vec<Vec<rexuiz_assets::bsp::Vertex>>| {
                let instance = models.iter().map(|m| m.instances.len()).sum::<usize>();
                models.push(PlacedModel { parts, instances: vec![Instance { origin: [0.0; 3], spins: false, parts: vertices }] });
                instance
            };
            let hand_parts =
                model.hand.parts.iter().zip(&hand).map(|(p, v)| ModelPart { material: p.material.clone(), vertices: v.clone(), indices: p.indices.clone() }).collect();
            // Each part's image, glow and colour masks, where it has a mask.
            type Picture = Option<rexuiz_assets::image::Image>;
            type Masked = Vec<(usize, rexuiz_assets::image::Image, Picture, Picture, Picture)>;
            let masked = |parts: Vec<(Picture, Picture, Picture, Picture)>| -> Masked {
                parts.into_iter().enumerate().filter_map(|(i, (image, glow, shirt, pants))| (shirt.is_some() || pants.is_some()).then_some((i, image?, glow, shirt, pants))).collect()
            };
            let hand_masked = masked(model.hand.parts.iter().map(|p| (p.material.image.clone(), p.material.glows.first().cloned().flatten(), p.shirt.clone(), p.pants.clone())).collect());
            let gun_masked = masked(
                model
                    .gun
                    .as_ref()
                    .map(|(parts, _)| {
                        parts
                            .iter()
                            .map(|p| {
                                let (shirt, pants) = rexuiz_assets::colormap::load_masks(&vfs, &p.material.name);
                                (p.material.image.clone(), p.material.glows.first().cloned().flatten(), shirt, pants)
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            );
            // The renderer's model of the copy just made.
            let mut note = |models: &Vec<PlacedModel>, masked: &Masked| {
                let instance = models.iter().map(|m| m.instances.len()).sum::<usize>() - 1;
                for (part, image, glow, shirt, pants) in masked {
                    view_masks.push(ViewMask {
                        model: models.len() - 1,
                        part: *part,
                        instance,
                        image: image.clone(),
                        shirt: shirt.clone(),
                        glow: glow.clone(),
                        pants: pants.clone(),
                        worn: None,
                    });
                }
            };
            if on_server {
                let mut extra = Vec::new();
                for _ in 0..EXTRA_HANDS {
                    let hand_parts: Vec<ModelPart> = model.hand.parts.iter().zip(&hand).map(|(p, v)| ModelPart { material: p.material.clone(), vertices: v.clone(), indices: p.indices.clone() }).collect();
                    let extra_hand = copy(&mut models, hand_parts, hand.clone());
                    note(&models, &hand_masked);
                    let extra_gun = model.gun.as_ref().map(|(parts, _)| copy(&mut models, parts.clone(), gun.clone()));
                    if extra_gun.is_some() {
                        note(&models, &gun_masked);
                    }
                    extra.push((extra_hand, extra_gun));
                }
                left_weapons.push(extra);
            }
            let hand_copy = copy(&mut models, hand_parts, hand);
            note(&models, &hand_masked);
            let gun_copy = model.gun.as_ref().map(|(parts, _)| copy(&mut models, parts.clone(), gun));
            if gun_copy.is_some() {
                note(&models, &gun_masked);
            }
            view_weapons.push((model, hand_copy, gun_copy));
        }
    }
    // On a server, an aura copy of each weapon copy (your own aura
    // around the weapon in hand, [`App::pose_view_weapon`]).
    let mut view_auras = HashMap::new();
    if on_server {
        let weapon_copies: Vec<usize> = view_weapons
            .iter()
            .flat_map(|(_, hand, gun)| std::iter::once(*hand).chain(*gun))
            .chain(left_weapons.iter().flatten().flat_map(|(hand, gun): &(usize, Option<usize>)| std::iter::once(*hand).chain(*gun)))
            .collect();
        for copy in weapon_copies {
            let mut start = 0;
            let Some(m) = models.iter().position(|m| {
                let here = copy < start + m.instances.len();
                if !here {
                    start += m.instances.len();
                }
                here
            }) else {
                continue;
            };
            let parts = models[m].parts.iter().cloned().map(netview::glow_part).collect();
            let vertices = models[m].instances[copy - start].parts.clone();
            let aura = models.iter().map(|m| m.instances.len()).sum::<usize>();
            models.push(PlacedModel { parts, instances: vec![Instance { origin: [0.0; 3], spins: false, parts: vertices }] });
            view_auras.insert(copy, aura);
        }
    }
    // The flash models, in every frame shown (`EF_ADDITIVE`: added to
    // what is behind, scaled by their alpha).
    let mut flash_copies = Vec::new();
    if !view_weapons.is_empty() {
        for kind in weapons::FlashModel::ALL {
            let frames: &[usize] = if kind == weapons::FlashModel::Uzi { &[2, 4, 6, 8, 10] } else { &[0] };
            for &frame in frames {
                match rexuiz_assets::map::load_model_frame(&vfs, &shaders, kind.path(), 0, frame) {
                    Ok(mut parts) => {
                        for part in &mut parts {
                            let material = &mut part.material;
                            let mut info = material.info.clone().unwrap_or_else(|| rexuiz_assets::shader::ShaderInfo { name: material.name.clone(), ..Default::default() });
                            info.blend = rexuiz_assets::shader::Blend::Additive;
                            info.two_sided = true;
                            material.info = Some(info);
                            if let Some(image) = &mut material.image {
                                particles::premultiply(std::sync::Arc::<Vec<u8>>::make_mut(&mut image.rgba));
                            }
                        }
                        let vertices: Vec<Vec<rexuiz_assets::bsp::Vertex>> = parts.iter().map(|p| p.vertices.clone()).collect();
                        let instance = models.iter().map(|m| m.instances.len()).sum::<usize>();
                        models.push(PlacedModel { parts: parts.clone(), instances: vec![Instance { origin: [0.0; 3], spins: false, parts: vertices }] });
                        flash_copies.push((kind, frame, instance, parts));
                    }
                    Err(e) => eprintln!("{} will not be drawn: {e:#}", kind.path()),
                }
            }
        }
    }
    times.part("weapons");
    // Bounds of each copy, in the order the renderer numbers them. A
    // spinning copy covers every angle around its origin.
    // `effectinfo.txt` then the map's own, numbered as the server does.
    let effect_names = {
        let read = |name: &str| vfs.read(name).map(|d| String::from_utf8_lossy(&d).into_owned()).unwrap_or_default();
        let map_effects = format!("maps/{}_effectinfo.txt", map_name.rsplit('/').next().unwrap_or(&map_name).trim_end_matches(".bsp"));
        particles::effect_names(&[&read(particles::EFFECT_INFO), &read(&map_effects)])
    };
    let net = connection.map(|connection| {
        let s = &connection.joined.session;
        let names = s.info.as_ref().map(|i| i.models.as_slice()).unwrap_or_default();
        let models = netview::NetModels::load(&vfs, &shaders, names, &s.state.entities, &mut models);
        println!("{}: {} of the server's {} models loaded", map_name, models.loaded(), names.len());
        let looks = models.with_looks();
        if !looks.is_empty() {
            println!("with skins or colours: {}", looks.join(", "));
        }
        let level = connection.joined.session.levels;
        NetPlay { connection, level, effect_names: effect_names.clone(), models, held: 0, weapons_seen: (0, 0, 0, f32::NEG_INFINITY), pinged: f32::NEG_INFINITY, foreseen: None }
    });
    times.part("network");
    let instance_bounds: Vec<InstanceBounds> = models.iter().flat_map(|m| &m.instances).map(|i| instance_bounds_of(&map, i)).collect();
    println!(
        "{} entity models ({} distinct), sky box: {}",
        models.iter().map(|m| m.instances.len()).sum::<usize>(),
        models.len(),
        if map.sky_box.is_some() { "yes" } else { "no" }
    );

    let fixed_camera = camera_start.is_some() || benchmark;
    let (camera, player) = match camera_start {
        Some([x, y, z, yaw, pitch]) => {
            (Camera { position: Vec3::new(x, y, z), yaw: yaw.to_radians(), pitch: pitch.to_radians(), fov_y: config.fov_y() }, None)
        }
        None => {
            let (origin, angle) = map.spawn_point().unwrap_or(([0.0; 3], 0.0));
            // The player starts 1 unit above the spawn point and falls; a
            // box in a wall is pushed out on the first frame.
            let player = (!fixed_camera).then(|| Player::new(Vec3::from(origin) + Vec3::Z));
            let camera = Camera { position: Vec3::from(origin) + Vec3::Z * EYE_HEIGHT, yaw: angle.to_radians(), pitch: 0.0, fov_y: config.fov_y() };
            (camera, player)
        }
    };
    let triggers = triggers::Triggers::new(&map);
    let movers = if on_server {
        map.leave_to_server();
        movers::Movers::on_server(&map)
    } else {
        movers::Movers::new(&map)
    };
    println!(
        "collision: {} hulls, {} teleporters and jump pads, {} moving brush entities, {} items to pick up",
        map.collision.hull_count(),
        triggers.len(),
        movers.movers.len(),
        items.len()
    );
    println!("{} players at spawn points", figures.len().saturating_sub(1));
    let figure_count = figures.len();
    let weapon_params = weapons::Params {
        laser_shot_tag: shot_tag(&vfs, "laser"),
        shotgun_shot_tag: shot_tag(&vfs, "shotgun"),
        rocket_shot_tag: shot_tag(&vfs, "rocketlauncher"),
        grenade_shot_tag: shot_tag(&vfs, "grenadelauncher"),
        uzi_shot_tag: shot_tag(&vfs, "uzi"),
        electro_shot_tag: shot_tag(&vfs, "electro"),
        crylink_shot_tag: shot_tag(&vfs, "crylink"),
        nex_shot_tag: shot_tag(&vfs, "nex"),
        hagar_shot_tag: shot_tag(&vfs, "hagar"),
        hlac_shot_tag: shot_tag(&vfs, "hlac"),
        fireball_shot_tag: shot_tag(&vfs, "fireball"),
        supershotgun_shot_tag: shot_tag(&vfs, "supershotgun"),
        chainsaw_shot_tag: shot_tag(&vfs, "chainsaw"),
        hook_shot_tag: shot_tag(&vfs, "hook"),
        zapper_shot_tag: shot_tag(&vfs, "zapper"),
        flak_shot_tag: shot_tag(&vfs, "flak"),
        pryaxe_shot_tag: shot_tag(&vfs, "pryaxe"),
        porto_shot_tag: shot_tag(&vfs, "porto"),
        rifle_shot_tag: shot_tag(&vfs, "campingrifle"),
        shell_tags: weapons::ShellTags {
            shotgun: shell_tag(&vfs, "shotgun"),
            supershotgun: shell_tag(&vfs, "supershotgun"),
            flak: shell_tag(&vfs, "flak"),
            uzi: shell_tag(&vfs, "uzi"),
            rifle: shell_tag(&vfs, "campingrifle"),
        },
        ..weapons::Params::default()
    };
    let mirrors = if quality.water { mirror::Mirrors::find(&map) } else { Default::default() };
    if quality.water {
        println!("reflections: {} planes", mirrors.len());
    }
    let speakers = speakers::speakers(&map);
    // The touch controls' layout, the player's edits over the game's.
    let touch_areas = if config.touch_enabled() {
        let text = |name: &str| vfs.read(name).map(|b| String::from_utf8_lossy(&b).into_owned());
        touch::layout(&text("dptouchscreen.cfg").unwrap_or_default(), text("dptouchscreen_custom.cfg").as_deref())
    } else {
        Vec::new()
    };
    // The waypoint sprites' pictures, for a game on a server.
    // The radar's: the map's overview (`gfx/MAP_radar`, else
    // `gfx/MAP_mini`), the icons, pings and the big one's frame.
    let short_name = map_name.rsplit('/').next().unwrap_or(&map_name).trim_end_matches(".bsp").to_string();
    let minimaps = [format!("gfx/{short_name}_radar"), format!("gfx/{short_name}_mini")];
    let sprite_pictures: Vec<String> = if net.is_some() {
        let radar = ["gfx/teamradar_ping", "gfx/ons-frame", "gfx/ons-frame-team"].map(String::from).into_iter().chain((1..10).map(|i| format!("gfx/teamradar_icon_{i}")));
        vfs.list("models/sprites/", ".tga")
            .iter()
            .map(|n| n.trim_end_matches(".tga").trim_end_matches(".TGA").to_string())
            .chain(radar)
            .chain(minimaps.iter().cloned())
            .collect()
    } else {
        Vec::new()
    };
    times.part("rest");
    let mut app = App {
        map,
        player_model,
        player_weapon,
        own_weapons,
        own_pool_weapon,
        figures,
        own_figure,
        editor,
        camera_flight: None,
        camera_point: Default::default(),
        mirrors,
        third_person: false,
        quality,
        instance_bounds,
        shots,
        portals: portals::Portals::default(),
        portal_params: portals::Params::default(),
        portal_copies,
        debris: debris::Debris::new(debris::Params::default()),
        debris_copies,
        own_gibbed: false,
        particles,
        beam_copies,
        back_flags,
        view_weapons,
        flash_copies,
        muzzle_flash: None,
        gun_bob: viewmodel::GunBob::default(),
        profile: profile::Profile::from_env(),
        view_anims: HashMap::new(),
        left_weapons,
        grown_at: f32::NEG_INFINITY,
        particles_sent: [0; 3],
        view_auras,
        view_palette: rexuiz_assets::colormap::Colormap::load(&vfs),
        view_masks,
        view_colors: 0,
        beam_seed: 0x2545_f491,
        arcs: Vec::new(),
        decals,
        flashes: Vec::new(),
        benchmark: benchmark.then(|| Benchmark { frame: 0, round_start: Instant::now(), rounds_left: 3 }),
        models,
        culling,
        culled_last_frame: None,
        renderer: None,
        window: None,
        camera,
        player,
        physics,
        health: Health::spawn(&health::Params::default()),
        arsenal: weapons::Arsenal::new(PLAYER_WEAPON, &weapon_params),
        weapon_params,
        fire: (false, false),
        zoom_held: false,
        zoom: zoom::Zoom::default(),
        nex_zooming: false,
        console_requests: Vec::new(),
        rng: 0x1234_5679,
        figure_health: vec![Health::spawn(&health::Params::default()); figure_count],
        player_fire: fire::Fire::default(),
        figure_fire: vec![fire::Fire::default(); figure_count],
        items,
        inventory: pickups::Inventory::start(),
        health_params: health::Params::default(),
        ladder_time: 0.0,
        triggers,
        mover_placed: vec![None; movers.movers.len()],
        movers,
        keys: Keys::default(),
        settings: Settings { overbright: 2.0, lighting_only: false, color: config.color_control(), ambient: config.game_number("r_ambient", 0.0), fxaa: config.game_number("r_fxaa", 0.0) != 0.0, bloom: config.game_number("r_bloom", 0.0) != 0.0, blur: None, viewscale: config.game_number("r_viewscale", 1.0), eye: Vec3::ZERO },
        config: config.clone(),
        chat: chat::Chat::default(),
        texture_report: texture_report.clone(),
        center: chat::Center::default(),
        ammo_warning: None,
        ammo_warned_until: HashMap::new(),
        chat_request: None,
        editor_panel_request: false,
        captured: false,
        last_frame: Instant::now(),
        started: Instant::now(),
        fps_window: (Instant::now(), 0),
        voices: player_sounds::Voices::load(&vfs, &player_model_path, 0),
        move_sounds: player_sounds::MoveSounds::default(),
        move_sound_settings,
        net,
        // A file first, else the engine's own picture (`Draw_CachePic`).
        hud_pictures: hud::pictures()
            .into_iter()
            .chain(sprite_pictures.iter().cloned())
            .chain(scoreboard::pictures())
            .chain(infobar::pictures())
            .chain(touch::Touch::pictures(&touch_areas))
            .filter_map(|n| Some((n.clone(), rexuiz_assets::image::load(&vfs, &n).or_else(|| hud::embedded(&n))?)))
            .collect(),
        late_pictures: std::collections::HashSet::new(),
        touch_areas,
        touch: touch::Touch::default(),
        touch_moves: glam::Vec2::ZERO,
        touch_pics: Vec::new(),
        blend: blend::ViewBlend::default(),
        felt: (0.0, 0.0),
        motion_blur: (motionblur::MotionBlur::default(), Instant::now()),
        fps: infobar::FpsCounter::default(),
        acceleration: (0.0, 0.0, 0.0),
        weapon_list_at: 0.0,
        speakers,
        complain_index: 0,
        announcer: announcer::Announcer::default(),
        scores: scoreboard::Scores { players: score_players, ..scoreboard::Scores::default() },
        scoreboard: scoreboard::Scoreboard::default(),
        sprite_frames: markers::frame_counts(sprite_pictures.iter().map(String::as_str)),
        radar_shown: false,
        radio: music::Radio::default(),
        minimap: None,
        score_font: vfs
            .read(&format!("{}.width", scoreboard::FONT))
            .map(|d| scoreboard::Font::parse(&String::from_utf8_lossy(&d)))
            .unwrap_or_default(),
        show_scores: false,
        death_scored: false,
        map_short_name: map_name.rsplit('/').next().unwrap_or(&map_name).trim_end_matches(".bsp").to_string(),
        map_description: map_description(&vfs, &map_name),
        sounds: audio::Sounds::open_with(vfs, sounds, mixer, &[weapons::SOUNDS, pickups::SOUNDS, announcer::SOUNDS, debris::SOUNDS].concat(), weapons::DLC_SOUNDS),
    };
    app.minimap = minimaps.into_iter().find(|n| app.hud_pictures.iter().any(|(p, _)| p == n));
    // The movers' sounds that play from the start.
    // The speakers nobody targets loop from the start (`ambientsound`);
    // on a server, the server sends them.
    // A chat line (30 seconds, the notify area's 3 would pass while a
    // server's data loads); the game menu keeps it.
    app.apply_effect_limits();
    // The players' entities, for the per-channel volumes.
    if let Some(n) = &app.net {
        let max = n.connection.joined.session.info.as_ref().map_or(0, |i| i.max_clients.max(0) as u32);
        app.sounds.set_max_clients(max);
    }
    if let Some(report) = texture_report {
        app.chat.print(&format!("\u{3}^1{report}\n"), 0.0);
    }
    for sp in app.speakers.iter().filter(|sp| sp.targetname.is_none() && app.net.is_none()) {
        app.sounds.play_static(&sp.noise, sp.origin, sp.volume, sp.attenuation);
    }
    for ambient in app.movers.ambients().into_iter().filter(|_| app.net.is_none()) {
        match ambient {
            movers::Ambient::Static { name, at } => app.sounds.play_static(&name, at, audio::VOL_BASE, audio::ATTN_IDLE),
            movers::Ambient::Mover { mover, name } => {
                let at = app.movers.movers[mover].sound_origin();
                app.sounds.play(audio::MOVERS + mover as u32, audio::CHAN_TRIGGER, &name, at, audio::VOL_BASE, audio::ATTN_IDLE);
            }
        }
    }
    times.part("sounds");
    times.print("game built");
    Ok(app)
}


/// The `shot` tag of `models/weapons/h_<model name>.dpm` in its first pose
/// (`weapon_gettagindex` also tries `tag_shot`), or zero when the model or
/// tag is missing, which fires from the eyes.
fn shot_tag(vfs: &Vfs, weapon: &str) -> Vec3 {
    weapon_tag(vfs, weapon, "shot")
}

/// The `shell` tag of the same model, where casings leave from, or zero.
fn shell_tag(vfs: &Vfs, weapon: &str) -> Vec3 {
    weapon_tag(vfs, weapon, "shell")
}

/// The tag `name` (or `tag_<name>`) of a weapon's `h_` model in its
/// first pose, or zero.
fn weapon_tag(vfs: &Vfs, weapon: &str, name: &str) -> Vec3 {
    let model_name = rexuiz_assets::items::weapon_model_name(weapon).unwrap_or(weapon);
    let path = format!("models/weapons/h_{model_name}.dpm");
    let Some(tags) = vfs.read(&path).and_then(|d| rexuiz_assets::tags::TagModel::parse(&d, None)) else {
        return Vec3::ZERO;
    };
    let index = match tags.index(name) {
        0 => tags.index(&format!("tag_{name}")),
        i => i,
    };
    let Some(m) = index.checked_sub(1).and_then(|i| tags.matrix(i, &[(0, 1.0)])) else { return Vec3::ZERO };
    Vec3::from(rexuiz_assets::tags::vectors(&m)[3])
}

/// The DLCs the weapons placed on `map` need, each once, in the order met.
fn map_dlcs(vfs: &Vfs, map: &str, rm: bool) -> Vec<&'static str> {
    let path = format!("maps/{}.bsp", map.trim_start_matches("maps/").trim_end_matches(".bsp"));
    let Some(bsp) = vfs.read(&path).and_then(|data| rexuiz_assets::bsp::Bsp::parse(&data).ok()) else { return Vec::new() };
    let mut dlcs = Vec::new();
    for entity in rexuiz_assets::entities::parse(&bsp.entities) {
        let class = entity.classname();
        let class = rexuiz_assets::items::registered_class(class, rm).unwrap_or(class);
        let Some(weapon) = class.strip_prefix("weapon_") else { continue };
        for &dlc in rexuiz_assets::items::weapon_dlcs(weapon) {
            if !dlcs.contains(&dlc) {
                dlcs.push(dlc);
            }
        }
    }
    dlcs
}

/// Culling bounds of a player model at `origin`, any pose or angle.
fn figure_bounds(map: &Map, origin: Vec3) -> InstanceBounds {
    InstanceBounds {
        cluster: map.bsp.cluster_at(origin.into()),
        mins: origin + Vec3::new(-64.0, -64.0, -32.0),
        maxs: origin + Vec3::new(64.0, 64.0, 64.0),
    }
}

/// The solid box of a standing player at `origin`, or of its corpse.
fn figure_box(origin: Vec3, dead: bool) -> (Vec3, Vec3) {
    let maxs = if dead { CORPSE_MAXS } else { player::STAND_MAXS };
    (origin + player::STAND_MINS, origin + maxs)
}

/// A fair coin for the game's `random() < 0.5` choices.
fn coin(seed: &mut u32) -> bool {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed & 0x8000 != 0
}

/// Upload the marks when they changed; shown while there are some.
fn place_decals(decals: Option<&mut (decals::Decals, usize)>, renderer: &mut Renderer, visible: &mut [bool]) {
    let Some((decals, instance)) = decals else { return };
    if let Some(vertices) = decals.take_vertices() {
        renderer.update_instance(*instance, &[vertices]);
    }
    if let Some(v) = visible.get_mut(*instance) {
        *v = decals.len() > 0;
    }
}

/// The textures beams are drawn with, and how they blend.
/// The portal model of `g_portal_type 0`. The default type 1 uses
/// `models/portalwithcamera.md3` from the `portalwithcamera` DLC, whose
/// face shows the view out of the other portal (`dp_camera`), which the
/// viewer cannot render; the classic portal is drawn instead.
const PORTAL_MODEL: &str = "models/portal.md3";
/// Copies of each portal skin: two portals and those fading out.
const PORTAL_POOL: usize = 4;

const BEAM_TEXTURES: [(&str, beams::Blend); 8] = [
    (HOOK_ROPE_TEXTURE, beams::Blend::Alpha),
    (HOOK_ROPE_TEXTURE, beams::Blend::Add),
    (ZAPPER_TEXTURE, beams::Blend::Add),
    (FLAK_GUIDE_TEXTURE, beams::Blend::Add),
    // The lightning's team colours (`zapper_lightning_arc_draw`).
    ("particles/hook_red", beams::Blend::Add),
    ("particles/hook_blue", beams::Blend::Add),
    ("particles/hook_yellow", beams::Blend::Add),
    ("particles/hook_pink", beams::Blend::Add),
];
/// The flak's charge indicator lines, from the `flak` DLC.
const FLAK_GUIDE_TEXTURE: &str = "particles/guideline";
/// The zapper's beam, from the `rm_effects_v2` and `zapper_v2` DLCs.
const ZAPPER_TEXTURE: &str = "particles/zapper";
/// The rope of a player without a team (`hook_draw`).
const HOOK_ROPE_TEXTURE: &str = "particles/hook_green";

/// A number from 0 to 1 for the client's `random()`.
fn random(seed: &mut u32) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    (*seed >> 8) as f32 / (1u32 << 24) as f32
}

/// Rewrite each beam texture's quads, shown only while it has some.
fn place_beams(
    copies: &[(&'static str, beams::Blend, usize)],
    list: &[(&'static str, beams::Blend, beams::Beam)],
    eye: Vec3,
    overbright: f32,
    renderer: &mut Renderer,
    visible: &mut [bool],
) {
    for &(texture, blend, instance) in copies {
        let these: Vec<beams::Beam> = list.iter().filter(|(t, b, _)| *t == texture && *b == blend).map(|(_, _, beam)| *beam).collect();
        if !these.is_empty() {
            renderer.update_instance(instance, &[beams::vertices(&these, eye, blend, overbright)]);
        }
        if let Some(v) = visible.get_mut(instance) {
            *v = !these.is_empty();
        }
    }
}

/// Load the HUD pictures `wanted` that are not yet, each looked for once.
fn load_late(
    wanted: impl Iterator<Item = String>,
    pictures: &mut Vec<(String, rexuiz_assets::image::Image)>,
    asked: &mut std::collections::HashSet<String>,
    files: &Vfs,
    mut renderer: Option<&mut Renderer>,
) {
    for name in wanted {
        if pictures.iter().any(|(p, _)| *p == name) || !asked.insert(name.clone()) {
            continue;
        }
        if let Some(image) = rexuiz_assets::image::load(files, &name) {
            let picture = (name, image);
            if let Some(r) = &mut renderer {
                r.load_pictures(std::slice::from_ref(&picture));
            }
            pictures.push(picture);
        }
    }
}

/// Whether the powerups glow: as the server wants, unless
/// `viewer_powerup_glow` is 0.
fn powerup_glow(config: &config::Config, session: &client::Session) -> bool {
    session.glow && config.game_number("viewer_powerup_glow", 1.0) != 0.0
}

/// The flags to draw on the players' backs, by the entity that has the back:
/// the scoreboard's countries, [`flags::BOT`] for a bot without one. Only
/// what the server asks for (`rs_flags`), unless `viewer_player_flags` is 0.
fn back_countries(config: &config::Config, s: &client::Session) -> HashMap<u32, String> {
    if s.flag_bearers.is_empty() || config.game_number("viewer_player_flags", 1.0) == 0.0 {
        return HashMap::new();
    }
    let flag = |player: u32| {
        let row = s.player_scores.values().find(|r| r.slot.is_some_and(|slot| slot as u32 + 1 == player))?;
        let country = nethud::country_code(row.get(&s.score_labels, "country"));
        let bot = row.get(&s.score_labels, "cv") == nethud::CLIENT_VERSION_BOT;
        if country.is_empty() { bot.then(|| flags::BOT.to_string()) } else { Some(country) }
    };
    s.flag_bearers.iter().filter_map(|(entity, player)| Some((*entity, flag(*player)?))).collect()
}

/// Rewrite the flags on the players' backs, shown only while there are some.
fn place_back_flags(back_flags: Option<&(flags::Atlas, usize)>, net: Option<&NetPlay>, renderer: &mut Renderer, visible: &mut [bool]) {
    let (Some((atlas, copy)), Some(net)) = (back_flags, net) else { return };
    let flags = &net.models.flags;
    if !flags.is_empty() {
        renderer.update_instance(*copy, &[atlas.vertices(flags)]);
    }
    if let Some(v) = visible.get_mut(*copy) {
        *v = !flags.is_empty();
    }
}

/// Rewrite the particle quads, shown only while some are alive.
fn place_particles(
    particles: Option<&(particles::Particles, [usize; 3])>,
    sent: &mut [usize; 3],
    view: shots::View,
    overbright: f32,
    renderer: &mut Renderer,
    visible: &mut [bool],
) {
    let Some((particles, instances)) = particles else { return };
    for (k, (blend, &instance)) in [particles::Blend::Add, particles::Blend::Alpha, particles::Blend::InvMod].into_iter().zip(instances).enumerate() {
        let alive = particles.any(blend);
        // The quads in use, and those used last time to collapse.
        if alive {
            renderer.update_instance(instance, &[particles.vertices(blend, view, overbright, sent[k])]);
            sent[k] = particles.live(blend);
        }
        if let Some(v) = visible.get_mut(instance) {
            *v = alive;
        }
    }
}

/// Show one pooled copy per laser shot in flight, turned along its
/// velocity, and hide the rest. Shots past the pool are not drawn.
fn place_shots(
    shots: &[(weapons::ImpactKind, shots::Shots)],
    arsenal: &weapons::Arsenal,
    portals: &portals::Portals,
    net: &[weapons::Flying],
    view: shots::View,
    renderer: &mut Renderer,
    visible: &mut [bool],
) {
    // The Port-O-Launch's balls face their flight.
    let balls: Vec<weapons::Flying> = portals
        .balls()
        .iter()
        .map(|b| weapons::Flying {
            kind: if b.out { weapons::ImpactKind::PortoBlue } else { weapons::ImpactKind::PortoRed },
            origin: b.origin,
            velocity: b.velocity,
            heading: b.velocity,
            spin: 0.0,
            start: b.origin,
        })
        .collect();
    for (kind, shots) in shots {
        let mut flying = arsenal.projectiles().chain(balls.iter().copied()).chain(net.iter().copied()).filter(|f| f.kind == *kind);
        for i in shots.first..shots.first + shots::POOL {
            let shown = match flying.next() {
                Some(f) => {
                    renderer.update_instance(i, &shots.place(f.origin, f.heading, f.spin, f.start, view));
                    true
                }
                None => false,
            };
            if let Some(v) = visible.get_mut(i) {
                *v = shown;
            }
        }
    }
}

/// Show one pooled copy per gib or casing of each model, turned by its
/// angles as the engine turns a model (`angles_x` inverted), lit by the
/// light grid where it is and faded over its last second; pieces past
/// the pool are not drawn.
fn place_debris(
    copies: &[(debris::Model, Vec<Vec<rexuiz_assets::bsp::Vertex>>, usize)],
    debris: &debris::Debris,
    map: &Map,
    renderer: &mut Renderer,
    visible: &mut [bool],
) {
    for (model, base, first) in copies {
        let mut these = debris.pieces().filter(|(p, _)| p.model == *model);
        for i in *first..first + model.pool() {
            let shown = match these.next() {
                Some((p, alpha)) => {
                    let (f, r, u) = portals::angle_vectors(Vec3::new(-p.angles.x, p.angles.y, p.angles.z));
                    let axes = [f.into(), (-r).into(), u.into()];
                    let mut parts = map.place_vertices_axes(base.iter().map(Vec::as_slice), p.origin.into(), axes, p.origin.into());
                    let a = (alpha * 255.0) as u8;
                    for v in parts.iter_mut().flatten() {
                        v.color[3] = a;
                    }
                    renderer.update_instance(i, &parts);
                    true
                }
                None => false,
            };
            if let Some(v) = visible.get_mut(i) {
                *v = shown;
            }
        }
    }
}

/// Where `zapper_draw` draws the beam: from the barrel, the shot tag's
/// place before the eyes; in first person along the view for as long as
/// the beam reaches `hit` (the client's `vlen(start - self.origin)`), in
/// third person to `hit` itself. The game starts a third-person beam at
/// the outside model's barrel, which the viewer approximates with the
/// same point.
fn zapper_beam_ends(eye: Vec3, forward: Vec3, tag: Vec3, hit: Vec3, first_person: bool) -> (Vec3, Vec3) {
    let right = forward.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::Y);
    let up = right.cross(forward).normalize_or(Vec3::Z);
    // The tag's Y points left.
    let start = eye + forward * tag.x - right * tag.y + up * tag.z;
    let end = if first_person { eye + forward * (start - hit).length() } else { hit };
    (start, end)
}

/// The vertex colour of a shot: `colormod '2 1 1'` and `'1 1 2'` for the
/// Port-O-Launch's balls, halved as a vertex colour cannot go over 1;
/// white for the others.
fn shot_tint(kind: weapons::ImpactKind) -> [u8; 4] {
    match kind {
        weapons::ImpactKind::PortoRed => [255, 128, 128, 255],
        weapons::ImpactKind::PortoBlue => [128, 128, 255, 255],
        _ => [255; 4],
    }
}

/// Place the portals on their skin's copies, turned as the engine turns
/// a model (`CL_GetEntityMatrix`: the pitch of a model's angles is
/// flipped), so that the model's forward axis leaves the wall.
fn place_portals(
    copies: &[(usize, Vec<Vec<rexuiz_assets::bsp::Vertex>>, usize)],
    portals: &portals::Portals,
    renderer: &mut Renderer,
    visible: &mut [bool],
) {
    for (skin, base, first) in copies {
        let mut these = portals.portals().filter(|p| p.look.skin() == *skin);
        for i in *first..first + PORTAL_POOL {
            let shown = match these.next() {
                Some(p) => {
                    let (f, r, u) = portals::angle_vectors(Vec3::new(-p.angles.x, p.angles.y, p.angles.z));
                    let turn = glam::Mat3::from_cols(f, -r, u);
                    let parts: Vec<Vec<rexuiz_assets::bsp::Vertex>> = base
                        .iter()
                        .map(|part| {
                            part.iter()
                                .map(|v| rexuiz_assets::bsp::Vertex {
                                    position: (p.origin + turn * Vec3::from(v.position)).into(),
                                    normal: (turn * Vec3::from(v.normal)).into(),
                                    color: [255; 4],
                                    ..*v
                                })
                                .collect()
                        })
                        .collect();
                    renderer.update_instance(i, &parts);
                    true
                }
                None => false,
            };
            if let Some(v) = visible.get_mut(i) {
                *v = shown;
            }
        }
    }
}

/// `--compress-textures`: fill the texture cache that
/// `gl_texturecompression` reads with every map and model texture of the
/// game data (`textures/` and `models/`, TGA, PNG and JPG, not the
/// `_alpha`, `_norm`, `_gloss`, `_bump` and `_reflect` companions), so no
/// map pays for it when it loads, to `target`'s formats (`--etc2` for
/// phones' ETC2, else BC). The effort is the setting's (high quality at 2,
/// else fast); one thread per processor.
fn compress_all_textures(dirs: &[PathBuf], config: &config::Config, target: rexuiz_assets::compressed::Target) -> Result<()> {
    let effort = if config.game_number("gl_texturecompression", 0.0) >= 2.0 {
        rexuiz_assets::compressed::Effort::High
    } else {
        rexuiz_assets::compressed::Effort::Fast
    };
    let cache = rexuiz_assets::home_dir().context("no home folder for the cache")?.join(".rexuiz/viewer-cache/textures");
    let vfs = open_vfs(dirs)?;
    let mut names = std::collections::BTreeSet::new();
    for top in ["textures", "models"] {
        for depth in 1..=4 {
            let pattern = format!("{top}/{}*.*", "*/".repeat(depth - 1));
            for name in vfs.search(&pattern, true).unwrap_or_default() {
                let lower = name.to_ascii_lowercase();
                let Some((base, ext)) = lower.rsplit_once('.') else { continue };
                let companion = ["_alpha", "_norm", "_gloss", "_bump", "_reflect"].iter().any(|s| base.ends_with(s));
                if ["tga", "png", "jpg"].contains(&ext) && !companion {
                    names.insert(name[..base.len()].to_string());
                }
            }
        }
    }
    let names: Vec<String> = names.into_iter().collect();
    println!("compressing {} textures ({effort:?}, {target:?}) into {}", names.len(), cache.display());
    rexuiz_assets::image::set_compression(Some((effort, target, cache)));
    let started = std::time::Instant::now();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let next = std::sync::atomic::AtomicUsize::new(0);
    // (textures compressed, RGBA bytes, block bytes)
    let totals = std::sync::Mutex::new((0usize, 0usize, 0usize));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                loop {
                    let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(name) = names.get(n) else { break };
                    let Some(image) = rexuiz_assets::image::load(&vfs, name) else { continue };
                    if let (Some(blocks), Ok(mut t)) = (image.blocks(), totals.lock()) {
                        t.0 += 1;
                        // The RGBA8 mipmaps take a third more than level 0.
                        t.1 += image.rgba.len() * 4 / 3;
                        t.2 += blocks.levels.iter().map(Vec::len).sum::<usize>();
                    }
                }
            });
        }
    });
    let (count, rgba, blocks) = *totals.lock().map_err(|_| anyhow::anyhow!("a thread failed"))?;
    println!(
        "{count} of {} textures compressed in {:.1} s: {:.0} MiB of video memory instead of {:.0} MiB (the others have sides that are not multiples of 4)",
        names.len(),
        started.elapsed().as_secs_f32(),
        blocks as f64 / 1048576.0,
        rgba as f64 / 1048576.0
    );
    Ok(())
}

/// The model a player holds for `weapon`: `models/weapons/o_<weapon>.md3`
/// if there is one, else the first-person `v_` model
/// (`weapon_model_exterior_dlc_reset`); `None` when neither loads.
fn held_weapon_model(vfs: &Vfs, shaders: &ShaderLibrary, weapon: &str) -> Option<Vec<ModelPart>> {
    let outside = format!("models/weapons/o_{weapon}.md3");
    let path = if vfs.read(&outside).is_some() { outside } else { format!("models/weapons/v_{weapon}.md3") };
    vfs.read(&path)?;
    load_model(vfs, shaders, &path).map_err(|e| eprintln!("{e:#}")).ok()
}

/// Pose the visible figures that moved or turned, or whose last pose is
/// older than [`POSE_INTERVAL`], lit by the light grid where they stand,
/// and move the weapon in each hand along.
fn animate(
    figures: &mut [Figure],
    map: &Map,
    model: Option<&AnimatedModel>,
    weapon: Option<&(Vec<ModelPart>, usize)>,
    own_weapons: &[OwnWeapon],
    renderer: &mut Renderer,
    clock: f32,
    visible: &[bool],
) {
    let Some(model) = model else { return };
    let shown = |i: usize| visible.get(i).copied().unwrap_or(false);
    for f in figures.iter_mut() {
        let weapon_shown = f.weapon_instance.is_some_and(shown);
        let still = |(t, origin, yaw): (f32, Vec3, f32)| clock - t < POSE_INTERVAL && origin == f.origin && yaw == f.yaw;
        if !(shown(f.instance) || weapon_shown) || f.posed.is_some_and(still) {
            continue;
        }
        let (posed, bones) = model.pose_with_bones(f.scene, clock - f.started);
        let placed = map.place_vertices(posed.iter().map(Vec::as_slice), f.origin.into(), f.yaw);
        renderer.update_instance(f.instance, &placed);
        if let (Some((parts, hand)), Some(instance)) = (weapon, f.weapon_instance) {
            let parts = f.held.and_then(|h| own_weapons.get(h)).map_or(parts, |w| &w.1);
            let held = attach(parts, &bones[*hand]);
            let placed = map.place_vertices(held.iter().map(Vec::as_slice), f.origin.into(), f.yaw);
            renderer.update_instance(instance, &placed);
        }
        f.posed = Some((clock, f.origin, f.yaw));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_func_camera_looks_from_its_target_and_rides_with_what_it_follows() {
        let entities = rexuiz_assets::entities::parse(
            r#"{ "classname" "worldspawn" }
            { "classname" "func_train" "targetname" "ship" "model" "*3" }
            { "classname" "func_camera" "target" "cam" "model" "*4" }
            { "classname" "target_position" "targetname" "cam" "origin" "10 20 30" "angles" "90 0 0" }
            { "classname" "misc_follow" "killtarget" "ship" "target" "cam" }"#,
        );
        let point = func_camera_view(&entities).expect("a camera");
        assert_eq!(point.eye, Vec3::new(10.0, 20.0, 30.0));
        // Pitch 90: straight down, as `makevectors`.
        assert!((point.forward - Vec3::NEG_Z).length() < 1e-5, "{}", point.forward);
        assert_eq!(point.leader.as_deref(), Some("*3"));
        // Without a target, no view.
        assert!(func_camera_view(&rexuiz_assets::entities::parse(r#"{ "classname" "func_camera" }"#)).is_none());
    }

    use super::*;

    #[test]
    fn game_data_needs_a_package() {
        let dir = std::env::temp_dir().join(format!("rexuiz-data-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Missing folders and folders without a package hold no data.
        assert!(!has_game_data(&[dir.join("missing")]));
        std::fs::write(dir.join("notes.txt"), b"").unwrap();
        assert!(!has_game_data(&[dir.clone()]));
        std::fs::write(dir.join("rexuiz-base-maps.PK3"), b"").unwrap();
        assert!(has_game_data(&[dir.join("missing"), dir.clone()]));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn every_firing_weapon_has_a_shot_tag() {
        let mut vfs = Vfs::new();
        for dir in rexuiz_assets::default_game_dirs() {
            vfs.mount_game_dir(&dir).unwrap();
        }
        for weapon in ["laser", "shotgun", "uzi", "campingrifle", "grenadelauncher", "electro", "crylink", "hlac", "nex", "hagar", "rocketlauncher", "fireball", "hook", "porto"] {
            let tag = shot_tag(&vfs, weapon);
            // Forward of the eyes, as `weapon_setup_shotdir` needs.
            assert!(tag.x > 0.0, "{weapon}: {tag}");
        }
        // DLC weapons, whose files are in `rexdlc`.
        for weapon in ["supershotgun", "chainsaw", "zapper", "flak", "pryaxe"] {
            let mut dlc = Vfs::new();
            for name in rexuiz_assets::items::weapon_dlcs(weapon) {
                dlc.mount_game_dir(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../rexdlc").join(name)).unwrap();
            }
            let tag = shot_tag(&dlc, weapon);
            assert!(tag.x > 0.0, "{weapon}: {tag}");
            if weapon == "flak" {
                assert!(rexuiz_assets::image::load(&dlc, FLAK_GUIDE_TEXTURE).is_some());
            }
            if matches!(weapon, "supershotgun" | "flak") {
                assert!(shell_tag(&dlc, weapon) != Vec3::ZERO, "{weapon}");
            }
            if weapon == "zapper" {
                // Its beam's texture, and the effects of `rm_effects_v2`'s
                // `effectinfo.txt`, which replaces the game's.
                assert!(rexuiz_assets::image::load(&dlc, ZAPPER_TEXTURE).is_some());
                let text = String::from_utf8_lossy(&dlc.read(particles::EFFECT_INFO).unwrap()).into_owned();
                let info = particles::EffectInfo::parse(&text);
                for name in ["RM_ZAPPER_TEAM2", "RM_ZAPPER_MUZZLEFLASH_TEAM2", "RM_HG_PLASMA_SHARD_EXPLODE_TEAM2", "RM_LIGHTNING_TEAM2", "electro_muzzleflash"] {
                    assert!(info.has(name), "{name}");
                }
            }
        }
        // The nails box, for the uzi: an MD3 named `.mdl`.
        let shaders = rexuiz_assets::ShaderLibrary::load(&vfs);
        let path = rexuiz_assets::items::model_for("item_bullets").unwrap();
        let parts = rexuiz_assets::map::load_model(&vfs, &shaders, &path).unwrap();
        assert!(!parts.is_empty());
        // The gibs and casings, and the guns' `shell` tags.
        for model in debris::Model::ALL {
            assert!(!rexuiz_assets::map::load_model(&vfs, &shaders, model.path()).unwrap().is_empty(), "{}", model.path());
        }
        // The flash models, the uzi's in its frames 2 to 10.
        for (kind, frame) in [(weapons::FlashModel::Shotgun, 0), (weapons::FlashModel::Uzi, 10), (weapons::FlashModel::Rocket, 0)] {
            let parts = rexuiz_assets::map::load_model_frame(&vfs, &shaders, kind.path(), 0, frame).unwrap();
            assert!(!parts.is_empty(), "{kind:?}");
        }
        for name in debris::SOUNDS.iter().chain(&["porto/explode.wav"]) {
            assert!(rexuiz_assets::sound::load(&vfs, name).is_some(), "{name}");
        }
        for weapon in ["shotgun", "uzi", "campingrifle"] {
            let shell = shell_tag(&vfs, weapon);
            assert!(shell != Vec3::ZERO, "{weapon}");
        }
        // The grapple and its rope.
        assert!(!rexuiz_assets::map::load_model(&vfs, &shaders, shots::HOOK_MODEL).unwrap().is_empty());
        assert!(rexuiz_assets::image::load(&vfs, HOOK_ROPE_TEXTURE).is_some());
        // The portal, its skin files giving each skin its own textures:
        // red, blue and inactive.
        let names: Vec<Vec<String>> = (0..3)
            .map(|skin| {
                let parts = rexuiz_assets::map::load_model_skin(&vfs, &shaders, PORTAL_MODEL, skin).unwrap();
                parts.iter().map(|p| p.material.name.clone()).collect()
            })
            .collect();
        assert!(names[0].iter().any(|n| n.contains("portals_red")), "{names:?}");
        assert!(names[1].iter().any(|n| n.contains("portals_blue")), "{names:?}");
        assert!(names[2].iter().any(|n| n.contains("portals_inactive")), "{names:?}");
        // So is the super shotgun's pellet, with two surfaces.
        let parts = rexuiz_assets::map::load_model(&vfs, &shaders, shots::BIG_PELLET_MODEL).unwrap();
        assert_eq!(parts.len(), 2);
        // Quake 1 models: the electro beam and the hagar missile, with the
        // skin inside the file.
        for path in ["models/elaser.mdl", "models/hagarmissile.mdl"] {
            let parts = rexuiz_assets::map::load_model(&vfs, &shaders, path).unwrap();
            assert_eq!(parts.len(), 1, "{path}");
            let part = &parts[0];
            assert!(part.indices.len() >= 3 && part.indices.iter().all(|&i| (i as usize) < part.vertices.len()), "{path}");
            let image = part.material.image.as_ref().expect(path);
            assert_eq!(image.rgba.len(), (image.width * image.height * 4) as usize, "{path}");
            println!("{path}: {} vertices, {} triangles, skin {}x{}", part.vertices.len(), part.indices.len() / 3, image.width, image.height);
        }
    }

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn the_dlcs_of_the_weapons_on_a_map_are_found() {
        let mut vfs = Vfs::new();
        for dir in rexuiz_assets::default_game_dirs() {
            vfs.mount_game_dir(&dir).unwrap();
        }
        let dirs = rexuiz_assets::default_game_dirs();
        vfs.mount_cached_map(&dirs, "rodez_rex");
        assert_eq!(map_dlcs(&vfs, "rodez_rex", false), ["supershotgun"]);
        assert_eq!(map_dlcs(&vfs, "rodez_rex", true), ["flak"]);
        assert!(map_dlcs(&vfs, "accident", false).is_empty());
    }

    #[test]
    fn a_corpse_box_is_5_units_high() {
        let origin = Vec3::new(100.0, 0.0, 24.0);
        assert_eq!(figure_box(origin, false), (Vec3::new(84.0, -16.0, 0.0), Vec3::new(116.0, 16.0, 69.0)));
        assert_eq!(figure_box(origin, true), (Vec3::new(84.0, -16.0, 0.0), Vec3::new(116.0, 16.0, 29.0)));
    }

    #[test]
    fn the_coin_is_fair_enough() {
        let mut seed = 0x1234_5679;
        let heads = (0..1000).filter(|_| coin(&mut seed)).count();
        assert!((400..600).contains(&heads), "{heads}");
    }

    #[test]
    fn body_animation_follows_body_qc() {
        assert_eq!(body_animation(true, false, 0.0, 0.0), anim::IDLE);
        assert_eq!(body_animation(true, false, 1.0, 0.0), anim::RUN);
        assert_eq!(body_animation(true, false, -1.0, 0.0), anim::RUN_BACKWARDS);
        assert_eq!(body_animation(true, false, 0.0, 1.0), anim::STRAFE_RIGHT);
        assert_eq!(body_animation(true, false, 1.0, -1.0), anim::FORWARD_LEFT);
        assert_eq!(body_animation(true, false, -1.0, -1.0), anim::BACK_LEFT);
        assert_eq!(body_animation(true, true, 1.0, 0.0), anim::DUCKWALK);
        assert_eq!(body_animation(true, true, 0.0, 0.0), anim::DUCKIDLE);
        // In the air, jumping wins over movement.
        assert_eq!(body_animation(false, false, 1.0, 0.0), anim::JUMP);
        assert_eq!(body_animation(false, true, 0.0, 0.0), anim::DUCKJUMP);
    }
}
