//! Rexuiz map viewer.
//!
//! Usage: `rexuiz-viewer [MAP] [--data DIR]... [--no-vsync] [--no-culling]
//! [--camera X Y Z YAW PITCH] [--benchmark] [--picmip N] [--picmip-world N]
//! [--no-lightmaps] [--no-sky] [--low] [--anisotropy N]`
//!
//! MAP is a name such as `accident` (default: the first map found). Each
//! `--data` mounts a game directory; without one, the install's `data` and
//! `~/.rexuiz/data` are used. `--no-vsync` renders as fast as possible to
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
//! `--camera` or `--benchmark` it starts flying. O cycles the overbright
//! factor, L shows the lighting alone, V turns visibility culling off and on.

mod movers;
mod player;
mod render;
mod triggers;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use anyhow::{Context, Result};
use glam::{Mat4, Vec3};
use std::collections::HashMap;

use rexuiz_assets::bsp::CONTENTS_SOLID;
use rexuiz_assets::collision::CONTENTS_PLAYERCLIP;
use rexuiz_assets::{load_model, Map, ShaderLibrary, Vfs};
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};

use player::Player;
use render::{Instance, PlacedModel, Quality, Renderer, Settings};

/// Eye height above a spawn point, in Quake units.
const EYE_HEIGHT: f32 = 40.0;
/// Flying speed, in units per second.
const SPEED: f32 = 320.0;
/// Longest physics step, in seconds. Longer frames are split so a slow
/// frame cannot throw the player through a thin wall.
const MAX_STEP: f32 = 1.0 / 125.0;
/// Key speeds from DarkPlacesRM's `cl_forwardspeed`, `cl_backspeed` and
/// `cl_sidespeed` defaults.
const FORWARD_SPEED: f32 = 400.0;
const BACK_SPEED: f32 = 400.0;
const SIDE_SPEED: f32 = 350.0;
const MOUSE_SENSITIVITY: f32 = 0.0025;

struct Camera {
    position: Vec3,
    /// Radians: yaw around Z (0 looks along +X), pitch up positive.
    yaw: f32,
    pitch: f32,
}

impl Camera {
    fn forward(&self) -> Vec3 {
        Vec3::new(self.yaw.cos() * self.pitch.cos(), self.yaw.sin() * self.pitch.cos(), self.pitch.sin())
    }

    fn view_proj(&self, aspect: f32) -> Mat4 {
        perspective(75f32.to_radians(), aspect, 4.0, 65536.0) * look_to(self.position, self.forward(), Vec3::Z)
    }

    /// The same view without translation, for the sky box.
    fn sky_view_proj(&self, aspect: f32) -> Mat4 {
        perspective(75f32.to_radians(), aspect, 1.0, 1000.0) * look_to(Vec3::ZERO, self.forward(), Vec3::Z)
    }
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
    quality: Quality,
    /// Bounds of every model copy, in the renderer's instance order.
    instance_bounds: Vec<InstanceBounds>,
    benchmark: Option<Benchmark>,
    models: Vec<PlacedModel>,
    culling: bool,
    /// Whether the last uploaded face set was culled; skips re-uploading
    /// everything each frame while culling is off.
    culled_last_frame: Option<bool>,
    vsync: bool,
    renderer: Option<Renderer>,
    window: Option<Arc<Window>>,
    camera: Camera,
    /// The walking player, or `None` while flying.
    player: Option<Player>,
    physics: player::Params,
    triggers: triggers::Triggers,
    movers: movers::Movers,
    /// Last transform sent to the renderer for each mover.
    mover_placed: Vec<Option<(Vec3, glam::Mat3)>>,
    keys: Keys,
    settings: Settings,
    captured: bool,
    last_frame: Instant,
    /// Start of the animation clock.
    started: Instant,
    fps_window: (Instant, u32),
}

impl App {
    fn set_capture(&mut self, capture: bool) {
        let Some(window) = &self.window else { return };
        if capture {
            let grabbed = window
                .set_cursor_grab(CursorGrabMode::Locked)
                .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined));
            if grabbed.is_err() {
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
        match code {
            KeyCode::KeyW | KeyCode::ArrowUp => self.keys.forward = pressed,
            KeyCode::KeyS | KeyCode::ArrowDown => self.keys.back = pressed,
            KeyCode::KeyA | KeyCode::ArrowLeft => self.keys.left = pressed,
            KeyCode::KeyD | KeyCode::ArrowRight => self.keys.right = pressed,
            KeyCode::Space => self.keys.up = pressed,
            KeyCode::KeyC | KeyCode::ControlLeft => self.keys.down = pressed,
            KeyCode::ShiftLeft | KeyCode::ShiftRight => self.keys.fast = pressed,
            KeyCode::Escape if pressed => self.set_capture(false),
            KeyCode::KeyO if pressed && !event.repeat => {
                self.settings.overbright = match self.settings.overbright {
                    x if x < 1.5 => 2.0,
                    x if x < 3.0 => 4.0,
                    _ => 1.0,
                };
                println!("overbright x{}", self.settings.overbright);
            }
            KeyCode::KeyL if pressed && !event.repeat => self.settings.lighting_only = !self.settings.lighting_only,
            KeyCode::KeyF if pressed && !event.repeat => self.toggle_walk(),
            KeyCode::KeyV if pressed && !event.repeat => {
                self.culling = !self.culling;
                println!("visibility culling {}", if self.culling { "on" } else { "off" });
            }
            _ => {}
        }
    }

    fn toggle_walk(&mut self) {
        if self.player.take().is_some() {
            println!("flying");
            return;
        }
        let player = Player::new(self.camera.position - (Player::new(Vec3::ZERO).eye()));
        let collision = &self.map.collision;
        let trace = |s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3| {
            collision.trace(s.into(), e.into(), mins.into(), maxs.into(), CONTENTS_SOLID | CONTENTS_PLAYERCLIP)
        };
        if player.fits(&trace) {
            println!("walking");
            self.player = Some(player);
        } else {
            println!("cannot walk here: inside a wall");
        }
    }

    fn update(&mut self, dt: f32) {
        let k = &self.keys;
        let axis = |pos: bool, neg: bool| f32::from(u8::from(pos)) - f32::from(u8::from(neg));
        let steps = (dt / MAX_STEP).ceil().max(1.0);
        if self.player.is_none() {
            for _ in 0..steps as u32 {
                self.movers.update(dt / steps, None, &self.map.collision);
            }
        }
        if let Some(player) = &mut self.player {
            let collision = &self.map.collision;
            let contents = |p: Vec3| collision.point_contents(p.into());
            for _ in 0..steps as u32 {
                let movers = &self.movers;
                let trace = |s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3| movers.trace(collision, s, e, mins, maxs);
                let env = player::Env { trace: &trace, contents: &contents };
                let input = player::Input {
                    forward: if k.forward { FORWARD_SPEED } else { 0.0 } - if k.back { BACK_SPEED } else { 0.0 },
                    side: SIDE_SPEED * axis(k.right, k.left),
                    yaw: self.camera.yaw,
                    pitch: self.camera.pitch,
                    jump: k.up,
                    crouch: k.down,
                };
                player.frame(&input, dt / steps, &self.physics, &env);
                self.movers.update(dt / steps, Some(player), collision);
                if let Some(triggers::Event::Teleported { yaw, pitch }) = self.triggers.touch(player, self.physics.gravity) {
                    self.camera.yaw = yaw;
                    self.camera.pitch = pitch;
                }
            }
            self.camera.position = player.eye();
            return;
        }
        let forward = self.camera.forward();
        let right = forward.cross(Vec3::Z).normalize_or_zero();
        let direction = forward * axis(k.forward, k.back) + right * axis(k.right, k.left) + Vec3::Z * axis(k.up, k.down);
        let speed = if k.fast { SPEED * 3.0 } else { SPEED };
        self.camera.position += direction.normalize_or_zero() * speed * dt;
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attributes = Window::default_attributes().with_title(format!("Rexuiz viewer - {}", self.map.name));
        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(e) => {
                eprintln!("cannot create a window: {e}");
                event_loop.exit();
                return;
            }
        };
        let mover_models: Vec<usize> = self.movers.movers.iter().map(|m| m.model).collect();
        match Renderer::new(window.clone(), &self.map, &self.models, self.vsync, self.quality, &mover_models) {
            Ok(renderer) => {
                println!("GPU: {}, {} draw calls per frame", renderer.adapter_name, renderer.draw_count());
                self.renderer = Some(renderer);
            }
            Err(e) => {
                eprintln!("cannot start the renderer: {e:#}");
                event_loop.exit();
                return;
            }
        }
        self.window = Some(window);
        self.last_frame = Instant::now();
        if let Some(bench) = &mut self.benchmark {
            bench.round_start = Instant::now();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                if let Some(r) = &mut self.renderer {
                    r.resize(size.width, size.height);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => self.key(&event),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                self.set_capture(true)
            }
            WindowEvent::Focused(false) => {
                self.set_capture(false);
                self.keys = Keys::default();
            }
            WindowEvent::RedrawRequested => {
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
                if let Some(renderer) = &mut self.renderer {
                    for (i, mover) in self.movers.movers.iter().enumerate() {
                        let placed = Some(mover.transform());
                        if self.mover_placed[i] != placed {
                            renderer.move_model(i, placed.unwrap().0, placed.unwrap().1);
                            self.mover_placed[i] = placed;
                        }
                    }
                    let aspect = renderer.aspect();
                    let view_proj = self.camera.view_proj(aspect);
                    // Cluster visibility and the view frustum change with every
                    // camera move, so the visible set is rebuilt each frame.
                    if self.culling {
                        let cluster = self.map.bsp.cluster_at(self.camera.position.into());
                        let planes = frustum_planes(view_proj);
                        let bsp = &self.map.bsp;
                        let faces = bsp.visible_faces(cluster, |leaf| box_in_frustum(&planes, ivec(leaf.mins), ivec(leaf.maxs)));
                        let any_cluster = cluster < 0 || bsp.visibility.bits.is_empty();
                        let instances: Vec<bool> = self
                            .instance_bounds
                            .iter()
                            .map(|b| {
                                (any_cluster || b.cluster < 0 || bsp.visibility.can_see(cluster, b.cluster))
                                    && box_in_frustum(&planes, b.mins, b.maxs)
                            })
                            .collect();
                        renderer.set_visible(Some(&faces), Some(&instances));
                    } else if self.culled_last_frame != Some(false) {
                        renderer.set_visible(None, None);
                    }
                    self.culled_last_frame = Some(self.culling);
                    let time = self.started.elapsed().as_secs_f32();
                    renderer.render(view_proj, self.camera.sky_view_proj(aspect), time, &self.settings);
                }
                let (start, frames) = &mut self.fps_window;
                *frames += 1;
                let elapsed = now - *start;
                if elapsed.as_secs_f32() >= 1.0 {
                    let fps = *frames as f32 / elapsed.as_secs_f32();
                    let (triangles, draws) = self.renderer.as_ref().map_or((0, 0), |r| (r.visible_triangles, r.draw_calls()));
                    let speed = self.player.map_or(" - flying (F to walk)".to_string(), |p| {
                        format!(" - walking, speed {:.0}", p.velocity.truncate().length())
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

    fn device_event(&mut self, _: &ActiveEventLoop, _: winit::event::DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta: (dx, dy) } = event {
            if self.captured {
                self.camera.yaw -= dx as f32 * MOUSE_SENSITIVITY;
                self.camera.pitch = (self.camera.pitch - dy as f32 * MOUSE_SENSITIVITY).clamp(-1.55, 1.55);
            }
        }
    }

    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}

fn main() -> Result<()> {
    let mut map_name = None;
    let mut dirs = Vec::new();
    let mut vsync = true;
    let mut culling = true;
    let mut camera_start: Option<[f32; 5]> = None;
    let mut benchmark = false;
    let mut quality = Quality::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data" => dirs.push(PathBuf::from(args.next().context("--data needs a directory")?)),
            "--no-vsync" => vsync = false,
            "--no-culling" => culling = false,
            "--benchmark" => benchmark = true,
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
                println!("usage: rexuiz-viewer [MAP] [--data DIR]... [--no-vsync] [--no-culling] [--camera X Y Z YAW PITCH] [--benchmark] [--picmip N] [--picmip-world N] [--no-lightmaps] [--no-sky] [--low] [--anisotropy N]");
                return Ok(());
            }
            _ => map_name = Some(arg),
        }
    }
    if dirs.is_empty() {
        dirs = rexuiz_assets::default_game_dirs();
    }
    anyhow::ensure!(!dirs.is_empty(), "no game data found; pass --data <dir>");

    let mut vfs = Vfs::new();
    for dir in &dirs {
        vfs.mount_game_dir(dir)?;
    }
    let shaders = ShaderLibrary::load(&vfs);
    let map_name = match map_name {
        Some(name) => name,
        None => vfs.list("maps/", ".bsp").into_iter().next().context("no map found in the game data")?,
    };
    let start = Instant::now();
    let map = Map::load(&vfs, &shaders, &map_name)?;
    println!(
        "{}: {} triangles, {} materials, {} lightmaps, loaded in {} ms",
        map.name,
        map.world.indices.len() / 3,
        map.materials.len(),
        map.lightmaps.len(),
        start.elapsed().as_millis()
    );

    // Load each model once, then place a lit copy for every entity.
    let mut by_path: HashMap<String, usize> = HashMap::new();
    let mut models: Vec<PlacedModel> = Vec::new();
    for entity in map.entity_models() {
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
            model.instances.push(Instance { origin: entity.origin, spins: entity.spins, parts });
        }
    }
    // Bounds of each copy, in the order the renderer numbers them. A
    // spinning copy covers every angle around its origin.
    let instance_bounds: Vec<InstanceBounds> = models
        .iter()
        .flat_map(|m| &m.instances)
        .map(|instance| {
            let origin = Vec3::from(instance.origin);
            let points = instance.parts.iter().flatten().map(|v| Vec3::from(v.position));
            let (mut mins, mut maxs) = points.fold((origin, origin), |(lo, hi), p| (lo.min(p), hi.max(p)));
            if instance.spins {
                let radius = (mins - origin).truncate().abs().max((maxs - origin).truncate().abs()).length();
                mins = Vec3::new(origin.x - radius, origin.y - radius, mins.z);
                maxs = Vec3::new(origin.x + radius, origin.y + radius, maxs.z);
            }
            InstanceBounds { cluster: map.bsp.cluster_at(instance.origin), mins, maxs }
        })
        .collect();
    println!(
        "{} entity models ({} distinct), sky box: {}",
        models.iter().map(|m| m.instances.len()).sum::<usize>(),
        models.len(),
        if map.sky_box.is_some() { "yes" } else { "no" }
    );

    let fixed_camera = camera_start.is_some() || benchmark;
    let (camera, player) = match camera_start {
        Some([x, y, z, yaw, pitch]) => {
            (Camera { position: Vec3::new(x, y, z), yaw: yaw.to_radians(), pitch: pitch.to_radians() }, None)
        }
        None => {
            let (origin, angle) = map.spawn_point().unwrap_or(([0.0; 3], 0.0));
            // The player starts 1 unit above the spawn point and falls; a
            // box in a wall is pushed out on the first frame.
            let player = (!fixed_camera).then(|| Player::new(Vec3::from(origin) + Vec3::Z));
            let camera = Camera { position: Vec3::from(origin) + Vec3::Z * EYE_HEIGHT, yaw: angle.to_radians(), pitch: 0.0 };
            (camera, player)
        }
    };
    let triggers = triggers::Triggers::new(&map);
    let movers = movers::Movers::new(&map);
    println!(
        "collision: {} hulls, {} teleporters and jump pads, {} moving brush entities",
        map.collision.hull_count(),
        triggers.len(),
        movers.movers.len()
    );
    let mut app = App {
        map,
        quality,
        instance_bounds,
        benchmark: benchmark.then(|| Benchmark { frame: 0, round_start: Instant::now(), rounds_left: 3 }),
        models,
        culling,
        culled_last_frame: None,
        vsync,
        renderer: None,
        window: None,
        camera,
        player,
        physics: player::Params::default(),
        triggers,
        mover_placed: vec![None; movers.movers.len()],
        movers,
        keys: Keys::default(),
        settings: Settings { overbright: 2.0, lighting_only: false },
        captured: false,
        last_frame: Instant::now(),
        started: Instant::now(),
        fps_window: (Instant::now(), 0),
    };
    EventLoop::new()?.run_app(&mut app)?;
    Ok(())
}
