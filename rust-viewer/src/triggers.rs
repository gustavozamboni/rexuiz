//! Teleporters, jump pads, ladders and hurt triggers, ported from Rexuiz's
//! QuakeC (`server/teleport.qc`, `server/trigger_push.qc`,
//! `client-server/trigger_push.qc`, `func_ladder_touch` in
//! `server/func.qc` and `trigger_hurt_touch` in `server/trigger.qc`) with
//! the default cvars of `1vs1/cfg`. `func_water`, the swimmable ladder, is
//! not handled: no map of the game uses it. Teams, effects, telefrags and
//! `trigger_push_velocity` are not handled. Teleporters and jump pads
//! give their sounds, at most one each per 0.2 s (`pushltime`).

use glam::Vec3;
use rexuiz_assets::collision::Collision;
use rexuiz_assets::entities::Entity;
use rexuiz_assets::Map;

use crate::player::{Player, STAND_MINS};

/// `g_teleport_time`: seconds without control after a teleport.
pub const TELEPORT_TIME: f32 = 0.1;
/// `g_trigger_push_speed_factor`, applied to pads without a target.
const PUSH_SPEED_FACTOR: f32 = 10.0;

enum Kind {
    /// Destinations, chosen at random when there are several.
    Teleport { destinations: Vec<Destination>, horizontal_speed: bool, max_speed: Option<f32> },
    /// Aims at a target point, with the apex `height` units above the
    /// higher end of the jump.
    PushTo { target: Vec3, height: f32 },
    /// A fixed velocity.
    Push(Vec3),
    /// `func_ladder`.
    Ladder,
    /// `trigger_hurt`: damage per hit (`dmg`, 1000 when unset).
    Hurt(f32),
}

#[derive(Clone, Copy)]
struct Destination {
    origin: Vec3,
    /// Pitch and yaw in degrees, Quake order (pitch down positive).
    pitch: f32,
    yaw: f32,
    /// A `speed` key on the destination caps the kept speed.
    max_speed: Option<f32>,
}

struct Trigger {
    kind: Kind,
    brushes: Collision,
    mins: Vec3,
    maxs: Vec3,
    /// The sound of a teleporter (`misc/teleport.wav`) or jump pad (its
    /// `noise`, by default `misc/jumppad.wav`), and its channel.
    sound: Option<(String, i32)>,
    /// No new sound before then (`pushltime`).
    quiet_until: f32,
}

/// Everything the touched triggers did this step.
#[derive(Default)]
pub struct Touch {
    /// What a teleporter or jump pad did, if one was touched.
    pub event: Option<Event>,
    /// Touching a ladder.
    pub ladder: bool,
    /// Damage of the touched hurt triggers, to pass to
    /// [`crate::health::Health::hurt_trigger`].
    pub hurt: Option<f32>,
    /// A sound to play from the player, and its channel.
    pub sound: Option<(String, i32)>,
}

/// What a touched teleporter or jump pad did, for the caller to update
/// the view.
pub enum Event {
    /// New view angles in radians, our convention (pitch up positive).
    Teleported { yaw: f32, pitch: f32 },
    Pushed,
}

pub struct Triggers {
    triggers: Vec<Trigger>,
    /// Seed of the small random generator for teleport destinations.
    seed: u32,
    /// Seconds since the map started, for the sounds' pauses.
    time: f32,
}

/// `makevectors(angles)` forward vector; Quake pitch is positive down.
fn forward(pitch_deg: f32, yaw_deg: f32) -> Vec3 {
    rexuiz_assets::math::angle_vectors([pitch_deg, yaw_deg, 0.0])[0].into()
}

/// Pitch and yaw of an entity from `angles` ("pitch yaw roll") or `angle`.
fn angles(e: &Entity) -> (f32, f32) {
    match e.vec3("angles") {
        Some([pitch, yaw, _]) => (pitch, yaw),
        None => (0.0, e.float("angle").unwrap_or(0.0)),
    }
}

/// `trigger_push_calculate_velocity`: the launch velocity of a jump from
/// `from` to `to` whose apex is about `height` units above the higher end
/// (at least gravity * 0.05 units above the start). Kept exactly as in
/// Rexuiz, which subtracts the whole rise, apex included, from the aim
/// direction: the jump falls a little short of an ideal ballistic one.
pub fn push_velocity(from: Vec3, to: Vec3, height: f32, gravity: f32) -> Vec3 {
    let height = height.max(from.z - to.z + gravity * 0.05);
    let zdist = to.z - from.z + height;
    let sdist = (to - from - Vec3::Z * zdist.abs()).length();
    let sdir = (to - from - Vec3::Z * zdist).normalize_or_zero();
    let t1 = (zdist / (0.5 * gravity)).sqrt();
    let t2 = (height / (0.5 * gravity)).sqrt();
    let vz = if to.z > from.z { t1 * gravity } else { t2 * gravity };
    sdir * (sdist / (t1 + t2)) + Vec3::Z * vz
}

impl Triggers {
    pub fn new(map: &Map) -> Self {
        let named = |name: &str| -> Vec<&Entity> {
            map.entities.iter().filter(|e| e.get("targetname") == Some(name)).collect()
        };
        let mut triggers = Vec::new();
        for e in &map.entities {
            let Some(index) = e.get("model").and_then(|m| m.strip_prefix('*')).and_then(|m| m.parse::<usize>().ok())
            else {
                continue;
            };
            let Some(model) = map.bsp.models.get(index) else { continue };
            let target = e.get("target").unwrap_or("");
            let kind = match e.classname() {
                "trigger_teleport" => {
                    let destinations: Vec<Destination> = named(target)
                        .into_iter()
                        .filter_map(|d| {
                            let (pitch, yaw) = angles(d);
                            Some(Destination {
                                // Feet 1 unit above the destination, which
                                // marks where a 24 unit tall box bottom is.
                                origin: Vec3::from(d.vec3("origin")?) + Vec3::Z * (1.0 - STAND_MINS.z - 24.0),
                                pitch,
                                yaw,
                                max_speed: d.float("speed"),
                            })
                        })
                        .collect();
                    if destinations.is_empty() {
                        continue;
                    }
                    let spawnflags = e.float("spawnflags").unwrap_or(0.0) as i32;
                    Kind::Teleport { destinations, horizontal_speed: spawnflags & 2 != 0, max_speed: e.float("speed") }
                }
                "trigger_push" => match named(target).into_iter().find_map(|t| t.vec3("origin")) {
                    Some(origin) if !target.is_empty() => {
                        Kind::PushTo { target: Vec3::from(origin), height: e.float("height").unwrap_or(0.0) }
                    }
                    _ => match e.float("speed").filter(|&s| s != 0.0) {
                        Some(speed) => {
                            let (pitch, yaw) = angles(e);
                            Kind::Push(forward(pitch, yaw) * speed * PUSH_SPEED_FACTOR)
                        }
                        None => continue,
                    },
                },
                "func_ladder" => Kind::Ladder,
                "trigger_hurt" => Kind::Hurt(e.float("dmg").filter(|&d| d != 0.0).unwrap_or(1000.0)),
                _ => continue,
            };
            let sound = match kind {
                // `sound(player, CHAN_TRIGGER, ...)` in `teleport_player`.
                Kind::Teleport { .. } => Some(("misc/teleport.wav".to_string(), crate::audio::CHAN_TRIGGER)),
                // `trigger_push`'s `noise`, `CHAN_AUTO`; the default with
                // `g_trigger_push_speed_nodecrease 0`.
                Kind::PushTo { .. } | Kind::Push(_) => {
                    Some((e.get("noise").filter(|n| !n.is_empty()).unwrap_or("misc/jumppad.wav").to_string(), crate::audio::CHAN_AUTO))
                }
                Kind::Ladder | Kind::Hurt(_) => None,
            };
            triggers.push(Trigger {
                kind,
                brushes: Collision::model(&map.bsp, index),
                mins: Vec3::from(model.mins),
                maxs: Vec3::from(model.maxs),
                sound,
                quiet_until: f32::NEG_INFINITY,
            });
        }
        Self { triggers, seed: 0x9e37_79b9, time: 0.0 }
    }

    /// Advance the clock by `dt` seconds, before [`Triggers::touch`].
    pub fn advance(&mut self, dt: f32) {
        self.time += dt;
    }

    pub fn len(&self) -> usize {
        self.triggers.len()
    }

    /// Apply the triggers the player's box overlaps, as their `touch`
    /// functions would after a move: every ladder and hurt trigger, then
    /// the first teleporter or jump pad.
    pub fn touch(&mut self, player: &mut Player, gravity: f32) -> Touch {
        let (lo, hi) = (player.origin + STAND_MINS, player.origin + player.maxs());
        let touched = |t: &&Trigger| {
            hi.cmpge(t.mins).all()
                && lo.cmple(t.maxs).all()
                && t.brushes.touches(player.origin.into(), STAND_MINS.into(), player.maxs().into())
        };
        let mut result = Touch::default();
        for t in self.triggers.iter().filter(touched) {
            match t.kind {
                Kind::Ladder => result.ladder = true,
                // Several overlapping hurt triggers: one hit per interval
                // in QuakeC, so the strongest one counts.
                Kind::Hurt(dmg) => result.hurt = Some(result.hurt.map_or(dmg, |d: f32| d.max(dmg))),
                _ => {}
            }
        }
        let moving = |t: &&Trigger| !matches!(t.kind, Kind::Ladder | Kind::Hurt(_));
        let Some(index) = self.triggers.iter().position(|t| moving(&t) && touched(&t)) else { return result };
        result.event = self.apply(index, player, gravity);
        if result.event.is_some() {
            result.sound = self.sound(index);
        }
        result
    }

    /// The sound of trigger `index` having acted, unless it sounded less
    /// than 0.2 s ago ("prevent snorring sound when a player hits the
    /// jumppad more than once").
    fn sound(&mut self, index: usize) -> Option<(String, i32)> {
        let t = &mut self.triggers[index];
        if t.quiet_until >= self.time {
            return None;
        }
        t.quiet_until = self.time + 0.2;
        t.sound.clone()
    }

    fn apply(&mut self, index: usize, player: &mut Player, gravity: f32) -> Option<Event> {
        let trigger = &self.triggers[index];
        match &trigger.kind {
            Kind::Teleport { destinations, horizontal_speed, max_speed } => {
                self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let d = destinations[(self.seed >> 8) as usize % destinations.len()];
                // g_teleport_keep_velocity -1: keep all the speed.
                let mut speed = player.velocity.length();
                if let Some(cap) = d.max_speed.or(*max_speed) {
                    speed = speed.min(cap.max(0.0));
                }
                if *horizontal_speed {
                    speed = speed.min(player.velocity.truncate().length());
                }
                player.teleport(d.origin, forward(d.pitch, d.yaw) * speed, TELEPORT_TIME);
                Some(Event::Teleported { yaw: d.yaw.to_radians(), pitch: -d.pitch.to_radians() })
            }
            Kind::PushTo { target, height } => {
                player.velocity = push_velocity(player.origin, *target, *height, gravity);
                player.on_ground = false;
                Some(Event::Pushed)
            }
            Kind::Push(velocity) => {
                player.velocity = *velocity;
                player.on_ground = false;
                Some(Event::Pushed)
            }
            Kind::Ladder | Kind::Hurt(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jump_pad_sounds_at_most_every_fifth_of_a_second() {
        let mut t = Triggers {
            triggers: vec![Trigger {
                kind: Kind::Push(Vec3::Z * 500.0),
                brushes: Collision::default(),
                mins: Vec3::splat(-100.0),
                maxs: Vec3::splat(100.0),
                sound: Some(("misc/jumppad.wav".into(), crate::audio::CHAN_AUTO)),
                quiet_until: f32::NEG_INFINITY,
            }],
            seed: 0,
            time: 0.0,
        };
        let mut sounds = 0;
        for _ in 0..50 {
            t.advance(0.01);
            // The pad acting every step (its brushes are empty here).
            assert!(t.apply(0, &mut Player::new(Vec3::ZERO), 800.0).is_some());
            sounds += t.sound(0).map_or(0, |(name, _)| (name == "misc/jumppad.wav") as usize);
        }
        // 0.5 s: at 0.01, 0.22 and 0.43 s.
        assert_eq!(sounds, 3);
    }

    #[test]
    fn push_velocity_matches_the_quakec_formula() {
        // Worked by hand from `trigger_push_calculate_velocity`: zdist =
        // 300 + 64 = 364, sdist = |(600, 200, -64)| = 635.68, t1 = 0.95394,
        // t2 = 0.4, vs = 469.51, vz = t1 * 800 - 0.10068 * vs. Rexuiz's
        // version keeps -64 in the "horizontal" direction, so it aims a bit
        // lower than Xonotic's.
        let v = push_velocity(Vec3::ZERO, Vec3::new(600.0, 200.0, 300.0), 64.0, 800.0);
        assert!(v.distance(Vec3::new(443.15, 147.72, 715.88)) < 0.1, "{v:?}");
        // A lower target without a height: the apex is raised to 100 + 40
        // units above the target, zdist = 40, and t2 sets the climb.
        let down = push_velocity(Vec3::ZERO, Vec3::new(300.0, 0.0, -100.0), 0.0, 800.0);
        assert!(down.distance(Vec3::new(330.48, 0.0, 319.08)) < 0.1, "{down:?}");
    }
}

/// Real-map check, run with `cargo test -p rexuiz-viewer -- --ignored`:
/// needs the installed game data.
#[cfg(test)]
mod real_map {
    use super::*;
    use crate::player::{Env, Input, Params};
    use rexuiz_assets::bsp::CONTENTS_SOLID;
    use rexuiz_assets::collision::{CONTENTS_LIQUID, CONTENTS_PLAYERCLIP};
    use rexuiz_assets::{ShaderLibrary, Vfs};

    fn load(name: &str) -> Map {
        let mut vfs = Vfs::new();
        for dir in rexuiz_assets::default_game_dirs() {
            vfs.mount_game_dir(&dir).unwrap();
        }
        Map::load(&vfs, &ShaderLibrary::load(&vfs), name).unwrap()
    }

    /// Drop a player in the middle of every trigger and let it act.
    fn every_trigger_acts(name: &str) {
        let map = load(name);
        let mut triggers = Triggers::new(&map);
        let trace = |s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3| {
            map.collision.trace(s.into(), e.into(), mins.into(), maxs.into(), CONTENTS_SOLID | CONTENTS_PLAYERCLIP)
        };
        let contents = |p: Vec3| map.collision.point_contents(p.into());
        let env = Env { trace: &trace, contents: &contents };
        let p = Params::default();
        let lowest = map.bsp.models[0].mins[2];
        let boxes: Vec<(Vec3, Vec3, bool)> = triggers
            .triggers
            .iter()
            .filter(|t| !matches!(t.kind, Kind::Ladder | Kind::Hurt(_)))
            .map(|t| (t.mins, t.maxs, matches!(t.kind, Kind::Teleport { .. })))
            .collect();
        assert!(!boxes.is_empty(), "{name} has no triggers");
        for (mins, maxs, teleport) in boxes {
            let center = (mins + maxs) * 0.5;
            let mut player = Player::new(Vec3::new(center.x, center.y, mins.z - STAND_MINS.z + 1.0));
            if !player.fits(&trace) {
                player.origin = center;
            }
            let mut acted = None;
            let mut peak = player.origin.z;
            for _ in 0..500 {
                player.frame(&Input::default(), 0.008, &p, &env);
                peak = peak.max(player.origin.z);
                if acted.is_none() {
                    let before = player.origin;
                    if let Some(event) = triggers.touch(&mut player, p.gravity).event {
                        acted = Some((before, matches!(event, Event::Teleported { .. })));
                    }
                }
                assert!(player.origin.z > lowest, "{name}: fell out from {center:?}");
            }
            let (from, teleported) = acted.unwrap_or_else(|| panic!("{name}: trigger at {center:?} never acted"));
            assert_eq!(teleported, teleport);
            println!(
                "{name}: {} at {:.0?} -> rose {:.0}, now at {:.0?}{}",
                if teleport { "teleport" } else { "jump pad" },
                from,
                peak - from.z,
                player.origin,
                if player.on_ground { " on ground" } else { "" }
            );
        }
    }

    #[test]
    #[ignore = "needs a map named by TRIGGER_MAP"]
    fn any_maps_triggers_work() {
        // `TRIGGER_MAP`: a map to try, such as a new one.
        every_trigger_acts(&std::env::var("TRIGGER_MAP").unwrap());
    }

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn accident_teleporters_and_silvercity_jump_pads_work() {
        every_trigger_acts("accident");
        every_trigger_acts("silvercity");
    }

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn slimepit_has_liquid_a_player_can_swim_in() {
        let map = load("slimepit");
        // Find a point in a liquid brush by sampling the map's bounds.
        let (lo, hi) = (Vec3::from(map.bsp.models[0].mins), Vec3::from(map.bsp.models[0].maxs));
        let mut found = None;
        'search: for i in 0..64 {
            for j in 0..64 {
                for k in 0..64 {
                    let f = Vec3::new(i as f32, j as f32, k as f32) / 63.0;
                    let point = lo + (hi - lo) * f;
                    // Deep enough for the whole box, from feet to eyes.
                    let wet = |dz: f32| map.collision.point_contents((point + Vec3::Z * dz).into()) & CONTENTS_LIQUID != 0;
                    if wet(-23.0) && wet(0.0) && wet(36.0) {
                        found = Some(point);
                        break 'search;
                    }
                }
            }
        }
        let point = found.expect("no liquid found");
        let trace = |s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3| {
            map.collision.trace(s.into(), e.into(), mins.into(), maxs.into(), CONTENTS_SOLID | CONTENTS_PLAYERCLIP)
        };
        let contents = |p: Vec3| map.collision.point_contents(p.into());
        let env = Env { trace: &trace, contents: &contents };
        let mut player = Player::new(point);
        for _ in 0..125 {
            player.frame(&Input::default(), 0.008, &Params::default(), &env);
        }
        println!("liquid at {point:.0?}: level {}, velocity {:.1?}", player.water_level, player.velocity);
        assert!(player.water_level >= crate::player::WATER_SWIMMING);
        // Sinking stays slow instead of reaching falling speeds.
        assert!(player.velocity.z > -100.0);
    }

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn ladders_lift_and_hurt_triggers_kill() {
        use crate::health::{self, Health};
        // Ladders: from the foot of each `func_ladder`, looking up and
        // walking forward climbs.
        for name in ["desertfactory", "nr_piece-o-cake", "ons-reborn", "turret_test"] {
            let map = load(name);
            let mut triggers = Triggers::new(&map);
            let trace = |s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3| {
                map.collision.trace(s.into(), e.into(), mins.into(), maxs.into(), CONTENTS_SOLID | CONTENTS_PLAYERCLIP)
            };
            let contents = |p: Vec3| map.collision.point_contents(p.into());
            let env = Env { trace: &trace, contents: &contents };
            let p = Params::default();
            let ladders: Vec<(Vec3, Vec3)> =
                triggers.triggers.iter().filter(|t| matches!(t.kind, Kind::Ladder)).map(|t| (t.mins, t.maxs)).collect();
            assert!(!ladders.is_empty(), "{name} has no ladder");
            let mut climbed = 0;
            for (mins, maxs) in &ladders {
                // Ladder brushes are thin and against a wall: try spots
                // around the middle for one where a player fits and
                // touches the ladder, from its foot.
                let center = (*mins + *maxs) * 0.5;
                let foot = mins.z - STAND_MINS.z + 1.0;
                let spots = [Vec3::ZERO, Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y];
                let heights = [0.0, 16.0, 32.0, 64.0];
                let found = heights.iter().flat_map(|&h| (0..=10).map(move |i| (h, i as f32 * 4.0))).find_map(|(h, d)| {
                    spots.iter().find_map(|&dir| {
                        let at = Vec3::new(center.x, center.y, foot + h) + dir * d;
                        let mut player = Player::new(at);
                        (player.fits(&trace) && triggers.touch(&mut player, p.gravity).ladder).then_some(player)
                    })
                });
                let Some(mut player) = found else { continue };
                // Face the ladder and jump onto it: on the ground the
                // player walks, as in QuakeC.
                let to_ladder = (center - player.origin).truncate();
                let yaw = to_ladder.y.atan2(to_ladder.x);
                let start = player.origin.z;
                let mut ladder = 0.0f32;
                for step in 0..250 {
                    let input = Input {
                        forward: 400.0,
                        yaw,
                        pitch: 80f32.to_radians(),
                        jump: step == 0,
                        ladder: ladder > 0.0,
                        ..Default::default()
                    };
                    player.frame(&input, 0.008, &p, &env);
                    ladder -= 0.008;
                    if triggers.touch(&mut player, p.gravity).ladder {
                        ladder = 0.1;
                    }
                }
                println!("{name}: ladder at {center:.0?} climbed {:.0} units", player.origin.z - start);
                if player.origin.z > start + 64.0 {
                    climbed += 1;
                }
            }
            assert!(climbed > 0, "{name}: no ladder could be climbed");
        }
        // Hurt triggers: standing in one kills with the default 1000.
        for name in ["aneurysm", "bluesky", "ruiner", "tutorial"] {
            let map = load(name);
            let mut triggers = Triggers::new(&map);
            let hp = health::Params::default();
            let hurts: Vec<(Vec3, f32)> = triggers
                .triggers
                .iter()
                .filter_map(|t| match t.kind {
                    Kind::Hurt(dmg) => Some(((t.mins + t.maxs) * 0.5, dmg)),
                    _ => None,
                })
                .collect();
            assert!(!hurts.is_empty(), "{name} has no hurt trigger");
            let mut hit = 0;
            for (center, dmg) in hurts {
                let mut player = Player::new(center);
                let mut health = Health::spawn(&hp);
                if let Some(d) = triggers.touch(&mut player, 800.0).hurt {
                    health.hurt_trigger(d, &hp);
                    hit += 1;
                    assert_eq!(health.is_dead(), dmg >= 150.0, "{name}: {dmg} damage at {center:.0?}");
                }
            }
            println!("{name}: {hit} hurt triggers hit");
            assert!(hit > 0, "{name}: no hurt trigger touched");
        }
    }
}
