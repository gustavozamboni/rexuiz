//! Firing the laser and the shotgun, ported from Rexuiz's QuakeC with the
//! default cvars of `1vs1/cfg/balance.in` and `weapon.in`:
//!
//! - `weapon_prepareattack` and `weapon_switch` (`server/weapon.qc`): a
//!   weapon fires once its refire time is over and its animation ended;
//!   switching takes `g_balance_weaponswitchdelay` (0.15 s) to lower the
//!   old weapon and as much to raise the new one; out of ammunition, the
//!   player switches to the laser;
//! - `weapon_laser` (`server/weapon/laser.qc`, `server/laser.qc`): a
//!   projectile at 9000 units/s (`g_projectiles_newton_style 2` adds the
//!   player's speed along the shot) that explodes on contact:
//!   35 damage at the centre, 10 at the edge of a 70 unit radius, force
//!   400; right click switches back to the previous weapon
//!   (`g_balance_laser_secondary 0`);
//! - `weapon_shotgun` (`server/weapon/shotgun.qc`, `server/bullet.qc`):
//!   6 pellets of 10 damage and force 60 at 12000 units/s with gravity,
//!   spread 0.07, refire 0.5 s; right click fires a burst of 3 shots
//!   0.2 s apart with spread 0.1, refire 1.35 s;
//! - `damage_radius` and `damage` (`server/damage.qc`): splash damage
//!   falls off with the distance to the nearest point of each box,
//!   `g_throughfloor_damage 1` and `g_throughfloor_force 1` (walls do not
//!   shield), self damage is multiplied by `g_balance_selfdamagepercent`
//!   (0.6), and force pushes players by twice its value
//!   (`damageforcescale 2`), which makes laser jumps.
//!
//! - `weapon_setup_shotdir` (`server/weapon.qc`): shots leave 14 units in
//!   front of the eyes (`g_shootforward`), moved right and down by the
//!   `shot` tag of the weapon model, and fly towards the crosshair point.
//!
//! Not ported: the other weapons (they can be carried and selected but
//! do not fire), `g_shootfromeye` and `g_shootfromcenter` (modes only),
//! recoil, pellets going through thin walls (`bullet_leave_solid`) and
//! through players without armour, headshots, the strength powerup, and
//! all sounds and effects.

use glam::Vec3;

/// The cvars, with their `1vs1/cfg` defaults.
#[derive(Debug, Clone, Copy)]
pub struct Params {
    pub switch_delay: f32,
    pub shoot_forward: f32,
    pub self_damage: f32,
    /// `damageforcescale` of players.
    pub force_scale: f32,
    pub laser: Splash,
    pub laser_refire: f32,
    pub laser_animtime: f32,
    pub laser_speed: f32,
    pub laser_lifetime: f32,
    pub shotgun_primary: Pellets,
    pub shotgun_secondary: Pellets,
    /// The `shot` tag of `models/weapons/h_laser.dpm` and `h_shotgun.dpm`
    /// in model units (X forward, Y left, Z up). Zero means no tag: the
    /// shot leaves from the eyes along the view, as in `weapon_setup_shotdir`
    /// when the tag's X is not positive.
    pub laser_shot_tag: Vec3,
    pub shotgun_shot_tag: Vec3,
}

/// An explosion: damage at the centre and at the edge of `radius`.
#[derive(Debug, Clone, Copy)]
pub struct Splash {
    pub damage: f32,
    pub edge_damage: f32,
    pub radius: f32,
    pub force: f32,
}

/// One shotgun shot.
#[derive(Debug, Clone, Copy)]
pub struct Pellets {
    pub count: u32,
    pub damage: f32,
    pub force: f32,
    pub spread: f32,
    pub speed: f32,
    pub refire: f32,
    pub animtime: f32,
    pub ammo: f32,
    /// `_gravityfactor`: pellets fall with the world's gravity.
    pub gravity_factor: f32,
}

impl Default for Params {
    fn default() -> Self {
        let pellets = Pellets {
            count: 6,
            damage: 10.0,
            force: 60.0,
            spread: 0.07,
            speed: 12000.0,
            refire: 0.5,
            animtime: 0.2,
            ammo: 1.0,
            gravity_factor: 1.0,
        };
        Self {
            switch_delay: 0.15,
            shoot_forward: 14.0,
            self_damage: 0.6,
            force_scale: 2.0,
            laser: Splash { damage: 35.0, edge_damage: 10.0, radius: 70.0, force: 400.0 },
            laser_refire: 0.7,
            laser_animtime: 0.3,
            laser_speed: 9000.0,
            laser_lifetime: 30.0,
            shotgun_primary: pellets,
            shotgun_secondary: Pellets { spread: 0.1, refire: 1.35, ..pellets },
            laser_shot_tag: Vec3::ZERO,
            shotgun_shot_tag: Vec3::ZERO,
        }
    }
}

/// `WORLD_MAX_SHOT_DISTANCE`: how far the crosshair point is looked for.
const MAX_SHOT_DISTANCE: f32 = 32768.0;

/// Seconds a shotgun pellet lives (`bullet(…, 5, …)`).
const PELLET_LIFETIME: f32 = 5.0;
/// Segments of a pellet's flight (`warpzone_trace_toss_through_zone`
/// with 200 steps).
const PELLET_SEGMENTS: usize = 200;
/// Burst shots after the first one of the shotgun's secondary fire.
const BURST_EXTRA: u8 = 2;

/// Something that can be hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// You.
    Player,
    /// A player standing at a spawn point, by index.
    Figure(usize),
}

/// A box that can be hit, in world coordinates.
#[derive(Debug, Clone, Copy)]
pub struct Body {
    pub target: Target,
    pub mins: Vec3,
    pub maxs: Vec3,
    /// Where splash force is aimed from: the eyes for the shooter, the
    /// box centre for others.
    pub center: Vec3,
}

/// Damage and push for a target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    pub target: Target,
    pub damage: f32,
    /// Force before `damageforcescale`.
    pub force: Vec3,
}

/// Line of sight through the world only (brushes and movers):
/// `(start, end) -> (fraction, end)`.
pub type WorldTrace<'a> = dyn Fn(Vec3, Vec3) -> (f32, Vec3) + 'a;

/// What hit a wall or player, for the impact effect (`EFFECT_IMPACT_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImpactKind {
    Laser,
    Pellet,
}

/// Where a shot ended: the point, the direction back from what it hit,
/// opposite the flight (the game takes the wall's normal when it finds
/// one), and the kind of shot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Impact {
    pub at: Vec3,
    pub backoff: Vec3,
    pub kind: ImpactKind,
}

/// Where the shooter is and looks.
#[derive(Debug, Clone, Copy)]
pub struct Aim {
    pub eye: Vec3,
    pub forward: Vec3,
    pub velocity: Vec3,
}

/// Weapons this module can fire.
fn fires(name: &str) -> bool {
    matches!(name, "laser" | "shotgun")
}

/// Weapon slot keys (`i` in `WEAPON_REGISTER`): `1` laser, `2` shotgun,
/// `3` uzi and rifle, and so on.
pub fn slot(name: &str) -> u8 {
    match name {
        "laser" | "tuba" | "pryaxe" | "chainsaw" => 1,
        "shotgun" => 2,
        "uzi" | "campingrifle" => 3,
        "grenadelauncher" => 4,
        "electro" | "zapper" => 5,
        "crylink" | "hlac" => 6,
        "nex" | "minstanex" => 7,
        "hagar" | "supershotgun" | "flak" => 8,
        "rocketlauncher" | "fireball" => 9,
        _ => 0,
    }
}

struct Projectile {
    /// Where it was fired from, for drawing its trace.
    start: Vec3,
    origin: Vec3,
    velocity: Vec3,
    die_at: f32,
    splash: Splash,
}

/// The shooter's weapon state and the projectiles in flight.
pub struct Arsenal {
    /// The weapon in hand.
    pub current: String,
    /// The weapon being switched to and when it is in hand.
    switching: Option<(String, f32)>,
    /// The weapon before the last switch (`cnt`).
    previous: String,
    /// `WEAPON_ATTACK_FINISHED`.
    attack_finished: f32,
    /// End of the current firing animation (`weapon_thinkf`).
    ready_at: f32,
    /// Shots left in a shotgun burst and when the next one fires.
    burst: Option<(u8, f32)>,
    /// `g_balance_weaponswitchdelay`.
    switch_delay: f32,
    time: f32,
    last_think: f32,
    projectiles: Vec<Projectile>,
    seed: u32,
    /// Explosions not yet taken by [`Arsenal::take_impacts`].
    impacts: Vec<Impact>,
}

/// The ammunition a weapon fires, if any: `(shells per shot)`.
fn shells_per_shot(name: &str) -> f32 {
    if name == "shotgun" { 1.0 } else { 0.0 }
}

impl Arsenal {
    pub fn new(weapon: &str, p: &Params) -> Self {
        Self {
            switch_delay: p.switch_delay,
            current: weapon.to_string(),
            switching: None,
            previous: "laser".into(),
            attack_finished: 0.0,
            ready_at: 0.0,
            burst: None,
            time: 0.0,
            last_think: 0.0,
            projectiles: Vec::new(),
            impacts: Vec::new(),
            seed: 0x6d2b_79f5,
        }
    }

    /// Where laser shots exploded and pellets hit walls since the last
    /// call, for the impact effects.
    pub fn take_impacts(&mut self) -> Vec<Impact> {
        std::mem::take(&mut self.impacts)
    }

    /// Projectiles in flight, for drawing: origin, velocity and where it was
    /// fired from, in units and units per second.
    pub fn projectiles(&self) -> impl Iterator<Item = (Vec3, Vec3, Vec3)> + '_ {
        self.projectiles.iter().map(|p| (p.origin, p.velocity, p.start))
    }

    /// Start switching to `name` (`weapon_switch`), unless already there.
    pub fn switch_to(&mut self, name: &str) {
        let target = self.switching.as_ref().map_or(&self.current, |(n, _)| n);
        if target == name {
            return;
        }
        self.burst = None;
        let at = self.time.max(self.ready_at) + 2.0 * self.switch_delay;
        self.switching = Some((name.to_string(), at));
    }

    /// The next or previous carried weapon by slot order, for the mouse
    /// wheel (`weapnext`, `weapprev`).
    pub fn cycle(&mut self, carried: &[String], step: i32) {
        let mut order: Vec<&String> = carried.iter().collect();
        order.sort_by_key(|n| (slot(n), (*n).clone()));
        let target = self.switching.as_ref().map_or(self.current.clone(), |(n, _)| n.clone());
        let Some(i) = order.iter().position(|n| **n == target) else { return };
        let next = (i as i32 + step).rem_euclid(order.len() as i32) as usize;
        let name = order[next].clone();
        self.switch_to(&name);
    }

    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed >> 8) as f32 / (1u32 << 24) as f32
    }

    /// `randomvec()`: a random point in the unit ball.
    fn random_vec(&mut self) -> Vec3 {
        loop {
            let v = Vec3::new(self.random(), self.random(), self.random()) * 2.0 - Vec3::ONE;
            if v.length_squared() <= 1.0 {
                return v;
            }
        }
    }

    /// `weapon_prepareattack`: whether `refire` lets the weapon fire now,
    /// and if so, book the next shot.
    fn prepare_attack(&mut self, refire: f32) -> bool {
        if self.switching.is_some() || self.time < self.ready_at || self.attack_finished > self.time {
            return false;
        }
        // Not firing continuously: count from now.
        if self.attack_finished <= self.last_think {
            self.attack_finished = self.time;
        }
        self.attack_finished += refire;
        true
    }

    /// Advance by `dt` with the fire buttons held: switch, fire, move the
    /// projectiles. Returns the damage done this step.
    #[allow(clippy::too_many_arguments)]
    pub fn think(
        &mut self,
        dt: f32,
        primary: bool,
        secondary: bool,
        aim: Option<Aim>,
        shells: &mut f32,
        p: &Params,
        gravity: f32,
        world: &WorldTrace,
        bodies: &[Body],
    ) -> Vec<Hit> {
        self.last_think = self.time;
        self.time += dt;
        let mut hits = Vec::new();
        if let Some((name, at)) = self.switching.clone() {
            if self.time >= at {
                self.previous = std::mem::replace(&mut self.current, name);
                self.switching = None;
            }
        }
        if let Some(aim) = aim {
            self.fire(primary, secondary, aim, shells, p, gravity, world, bodies, &mut hits);
        } else {
            self.burst = None;
        }
        self.move_projectiles(dt, world, bodies, &mut hits);
        hits
    }

    #[allow(clippy::too_many_arguments)]
    fn fire(
        &mut self,
        primary: bool,
        secondary: bool,
        aim: Aim,
        shells: &mut f32,
        p: &Params,
        gravity: f32,
        world: &WorldTrace,
        bodies: &[Body],
        hits: &mut Vec<Hit>,
    ) {
        // A burst goes on by itself (`weapon_shotgun_fire2_02`, `_03`).
        if let Some((left, at)) = self.burst {
            if self.time >= at {
                self.burst = (left > 1).then_some((left - 1, at + p.shotgun_secondary.animtime));
                self.ready_at = self.time + p.shotgun_secondary.animtime;
                if *shells >= p.shotgun_secondary.ammo {
                    *shells -= p.shotgun_secondary.ammo;
                    self.shotgun(aim, &p.shotgun_secondary, p, gravity, world, bodies, hits);
                }
            }
            return;
        }
        if !fires(&self.current) {
            return;
        }
        // Out of shells: `weapon_prepareattack` switches to the best
        // weapon left, the laser.
        if (primary || secondary) && *shells < shells_per_shot(&self.current) {
            if self.prepare_check_only() {
                self.switch_to("laser");
            }
            return;
        }
        match self.current.as_str() {
            "laser" => {
                if primary && self.prepare_attack(p.laser_refire) {
                    self.ready_at = self.time + p.laser_animtime;
                    let (origin, dir) = shot_setup(aim, p.laser_shot_tag, p, world);
                    let velocity = newton_velocity(aim.velocity, dir * p.laser_speed);
                    self.projectiles.push(Projectile {
                        start: origin,
                        origin,
                        velocity,
                        die_at: self.time + p.laser_lifetime,
                        splash: p.laser,
                    });
                } else if secondary && self.switching.is_none() && self.time >= self.ready_at {
                    let previous = self.previous.clone();
                    self.switch_to(&previous);
                }
            }
            "shotgun" => {
                if primary && self.prepare_attack(p.shotgun_primary.refire) {
                    self.ready_at = self.time + p.shotgun_primary.animtime;
                    *shells -= p.shotgun_primary.ammo;
                    self.shotgun(aim, &p.shotgun_primary, p, gravity, world, bodies, hits);
                } else if secondary && self.prepare_attack(p.shotgun_secondary.refire) {
                    self.ready_at = self.time + p.shotgun_secondary.animtime;
                    *shells -= p.shotgun_secondary.ammo;
                    self.shotgun(aim, &p.shotgun_secondary, p, gravity, world, bodies, hits);
                    self.burst = Some((BURST_EXTRA, self.time + p.shotgun_secondary.animtime));
                }
            }
            _ => {}
        }
    }

    /// Whether the weapon is idle and could act this frame.
    fn prepare_check_only(&self) -> bool {
        self.switching.is_none() && self.time >= self.ready_at && self.attack_finished <= self.time
    }


    /// `bullet` for each pellet: a tossed trace in 200 segments over its
    /// lifetime, stopping at the first wall or other player.
    #[allow(clippy::too_many_arguments)]
    fn shotgun(&mut self, aim: Aim, s: &Pellets, p: &Params, gravity: f32, world: &WorldTrace, bodies: &[Body], hits: &mut Vec<Hit>) {
        let (start, forward) = shot_setup(aim, p.shotgun_shot_tag, p, world);
        let others: Vec<Body> = bodies.iter().copied().filter(|b| b.target != Target::Player).collect();
        for _ in 0..s.count {
            let dir = forward + self.random_vec() * s.spread;
            let launch = newton_velocity(aim.velocity, dir * s.speed);
            let (mut origin, mut velocity) = (start, launch);
            let step = PELLET_LIFETIME / PELLET_SEGMENTS as f32;
            for _ in 0..PELLET_SEGMENTS {
                let next_velocity = velocity - Vec3::Z * gravity * s.gravity_factor * step;
                let end = origin + (velocity + next_velocity) * 0.5 * step;
                let (fraction, wall) = world(origin, end);
                if let Some((_, body)) = first_body(origin, wall, &others) {
                    // `bullet_hit`: damage scaled by the share of the
                    // launch speed left, squared.
                    let f = (next_velocity.length() / launch.length()).clamp(0.0, 1.0).powi(2);
                    hits.push(Hit { target: body.target, damage: s.damage * f, force: velocity.normalize_or_zero() * s.force * f });
                    break;
                }
                if fraction < 1.0 {
                    // `bullet` sends `EFFECT_IMPACT_PELLET` where it
                    // stops in a wall.
                    let backoff = -velocity.normalize_or_zero();
                    self.impacts.push(Impact { at: wall, backoff, kind: ImpactKind::Pellet });
                    break;
                }
                origin = end;
                velocity = next_velocity;
            }
        }
    }

    /// Fly the projectiles: explode on the first wall or other player.
    fn move_projectiles(&mut self, dt: f32, world: &WorldTrace, bodies: &[Body], hits: &mut Vec<Hit>) {
        let time = self.time;
        let mut i = 0;
        while i < self.projectiles.len() {
            let pr = &mut self.projectiles[i];
            if time >= pr.die_at {
                self.projectiles.swap_remove(i);
                continue;
            }
            let end = pr.origin + pr.velocity * dt;
            let (fraction, wall) = world(pr.origin, end);
            // The shooter is the projectile's owner: never touched.
            let others: Vec<Body> = bodies.iter().copied().filter(|b| b.target != Target::Player).collect();
            let direct = first_body(pr.origin, wall, &others);
            if direct.is_some() || fraction < 1.0 {
                let at = direct.map_or(wall, |(t, _)| pr.origin + (wall - pr.origin) * t);
                let splash = pr.splash;
                let backoff = -pr.velocity.normalize_or_zero();
                self.projectiles.swap_remove(i);
                self.impacts.push(Impact { at, backoff, kind: ImpactKind::Laser });
                hits.extend(radius_damage(at, &splash, bodies, direct.map(|(_, b)| b.target)));
                continue;
            }
            pr.origin = end;
            i += 1;
        }
    }
}

/// `weapon_setup_shotdir` with `g_shootfromeye 0` and `g_shootfromcenter
/// 0`: the shot leaves `g_shootforward` units in front of the eyes, moved
/// right and up by the weapon's `shot` tag (its forward part is not used),
/// or just before a wall closer than that, and flies towards the point the
/// crosshair is on. Without a tag it leaves from the eyes along the view.
/// Returns the origin and the unit direction.
fn shot_setup(aim: Aim, tag: Vec3, p: &Params, world: &WorldTrace) -> (Vec3, Vec3) {
    // `makevectors` of the view angles, without roll.
    let right = aim.forward.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::NEG_Y);
    let up = right.cross(aim.forward);
    let tag = if tag.x > 0.0 { tag } else { Vec3::ZERO };
    // The tag's Y points left, `v_right` right.
    let wanted = aim.eye + aim.forward * p.shoot_forward + right * -tag.y + up * tag.z;
    let (fraction, end) = world(aim.eye, wanted);
    let origin = if fraction < 1.0 { end + (aim.eye - end).normalize_or_zero() } else { wanted };
    if tag == Vec3::ZERO {
        return (origin, aim.forward);
    }
    let (_, point) = world(aim.eye, aim.eye + aim.forward * MAX_SHOT_DISTANCE);
    (origin, (point - origin).try_normalize().unwrap_or(aim.forward))
}

/// `weapon_calculate_projectile_velocity` with `g_projectiles_newton_style
/// 2`: the projectile keeps its direction, and its speed gains the
/// shooter's speed along it, between 1 and 5 times its own.
pub fn newton_velocity(shooter: Vec3, projectile: Vec3) -> Vec3 {
    let dir = projectile.normalize_or_zero();
    let speed = projectile.length();
    let pcos = shooter.dot(dir);
    let pspeed = shooter.length();
    let out = pcos + (speed * speed - pspeed * pspeed + pcos * pcos).max(0.0).sqrt();
    dir * out.clamp(speed, speed * 5.0)
}

/// The first body the segment `from..to` enters, with its fraction.
fn first_body(from: Vec3, to: Vec3, bodies: &[Body]) -> Option<(f32, Body)> {
    bodies
        .iter()
        .filter_map(|b| segment_box(from, to, b.mins, b.maxs).map(|t| (t, *b)))
        .min_by(|a, b| a.0.total_cmp(&b.0))
}

/// Fraction where a segment enters a box (0 if it starts inside).
pub fn segment_box(from: Vec3, to: Vec3, mins: Vec3, maxs: Vec3) -> Option<f32> {
    let d = to - from;
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for k in 0..3 {
        if d[k].abs() < 1e-9 {
            if from[k] < mins[k] || from[k] > maxs[k] {
                return None;
            }
        } else {
            let (a, b) = ((mins[k] - from[k]) / d[k], (maxs[k] - from[k]) / d[k]);
            t0 = t0.max(a.min(b));
            t1 = t1.min(a.max(b));
            if t0 > t1 {
                return None;
            }
        }
    }
    Some(t0)
}

/// `damage_radius` with the through-floor factors at 1: every body whose
/// nearest point is within the radius takes damage falling off from the
/// centre value to the edge value, pushed away from the blast; the body
/// touched directly takes the full damage.
pub fn radius_damage(blast: Vec3, s: &Splash, bodies: &[Body], direct: Option<Target>) -> Vec<Hit> {
    let mut hits = Vec::new();
    for b in bodies {
        if Some(b.target) == direct {
            let center = (b.mins + b.maxs) * 0.5;
            hits.push(Hit { target: b.target, damage: s.damage, force: (center - blast).normalize_or_zero() * s.force });
            continue;
        }
        let nearest = blast.clamp(b.mins, b.maxs);
        // Round up a little to ensure full damage on contact.
        let power = (1.0 - ((nearest - blast).length() - 2.0) / s.radius).min(1.0);
        if power <= 0.0 {
            continue;
        }
        let damage = s.damage * power + s.edge_damage * (1.0 - power);
        let scale = if s.damage != 0.0 { damage / s.damage } else { 1.0 };
        let force = (b.center - blast).normalize_or_zero() * scale * s.force;
        hits.push(Hit { target: b.target, damage, force });
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(start: Vec3, end: Vec3) -> (f32, Vec3) {
        let _ = start;
        (1.0, end)
    }

    fn body(target: Target, origin: Vec3) -> Body {
        Body {
            target,
            mins: origin + Vec3::new(-16.0, -16.0, -24.0),
            maxs: origin + Vec3::new(16.0, 16.0, 45.0),
            center: origin + Vec3::new(0.0, 0.0, 10.5),
        }
    }

    fn aim_x() -> Aim {
        Aim { eye: Vec3::new(0.0, 0.0, 35.0), forward: Vec3::X, velocity: Vec3::ZERO }
    }

    fn run(a: &mut Arsenal, seconds: f32, primary: bool, secondary: bool, shells: &mut f32, bodies: &[Body]) -> Vec<Hit> {
        let p = Params::default();
        let mut hits = Vec::new();
        let dt = 1.0 / 125.0;
        for _ in 0..(seconds / dt).round() as usize {
            hits.extend(a.think(dt, primary, secondary, Some(aim_x()), shells, &p, 800.0, &open, bodies));
        }
        hits
    }

    #[test]
    fn the_shotgun_fires_six_pellets_every_half_second() {
        let target = body(Target::Figure(0), Vec3::new(500.0, 0.0, 24.0));
        let mut a = Arsenal::new("shotgun", &Params::default());
        let mut shells = 40.0;
        let hits = run(&mut a, 1.0, true, false, &mut shells, &[target]);
        // Shots at 0, 0.5 (and not yet 1.0): 2 shells, up to 12 pellets.
        assert_eq!(shells, 38.0);
        assert!(hits.len() >= 10 && hits.len() <= 12, "{}", hits.len());
        assert!(hits.iter().all(|h| (h.damage - 10.0).abs() < 0.1 && h.force.x > 59.0));
    }

    #[test]
    fn the_secondary_burst_fires_three_shots() {
        let mut a = Arsenal::new("shotgun", &Params::default());
        let mut shells = 40.0;
        run(&mut a, 1.0, false, true, &mut shells, &[]);
        assert_eq!(shells, 37.0);
        // Refire 1.35 s: nothing more before then.
        run(&mut a, 0.3, false, true, &mut shells, &[]);
        assert_eq!(shells, 37.0);
        run(&mut a, 0.1, false, true, &mut shells, &[]);
        assert_eq!(shells, 36.0);
    }

    #[test]
    fn without_shells_the_shotgun_switches_to_the_laser() {
        let mut a = Arsenal::new("shotgun", &Params::default());
        let mut shells = 0.0;
        run(&mut a, 0.5, true, false, &mut shells, &[]);
        assert_eq!(a.current, "laser");
    }

    #[test]
    fn a_laser_shot_at_the_feet_hurts_and_lifts_its_shooter() {
        let p = Params::default();
        let me = body(Target::Player, Vec3::new(0.0, 0.0, 24.0));
        let me = Body { center: Vec3::new(0.0, 0.0, 24.0 + 35.0), ..me };
        // Exploding on the floor right below.
        let hits = radius_damage(Vec3::ZERO, &p.laser, &[me], None);
        assert_eq!(hits.len(), 1);
        let h = hits[0];
        assert!((h.damage - 35.0).abs() < 1e-3, "{h:?}");
        assert!(h.force.z > 399.0, "{h:?}");
        // Out of range: nothing.
        assert!(radius_damage(Vec3::new(0.0, 0.0, -100.0), &p.laser, &[me], None).is_empty());
    }

    #[test]
    fn a_laser_projectile_flies_and_explodes_on_a_player() {
        let target = body(Target::Figure(3), Vec3::new(2000.0, 0.0, 24.0));
        let mut a = Arsenal::new("laser", &Params::default());
        let mut shells = 0.0;
        let hits = run(&mut a, 0.4, true, false, &mut shells, &[target]);
        // 2000 units at 9000 units/s: hit within the first quarter second.
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].target, Target::Figure(3));
        assert_eq!(hits[0].damage, 35.0);
        assert_eq!(a.projectiles().count(), 0);
        let impacts = a.take_impacts();
        assert_eq!(impacts.len(), 1);
        assert!((impacts[0].backoff - -Vec3::X).length() < 1e-5);
        assert_eq!(impacts[0].kind, ImpactKind::Laser);
        assert!(a.take_impacts().is_empty());
    }

    #[test]
    fn with_a_shot_tag_the_laser_leaves_from_the_gun_towards_the_crosshair() {
        // A wall 1000 units ahead along +X.
        let wall = |start: Vec3, end: Vec3| {
            if end.x <= 1000.0 {
                (1.0, end)
            } else {
                let f = (1000.0 - start.x) / (end.x - start.x);
                (f, start + (end - start) * f)
            }
        };
        let p = Params { laser_shot_tag: Vec3::new(34.6, -8.3, -12.7), ..Params::default() };
        let mut a = Arsenal::new("laser", &p);
        let mut shells = 0.0;
        a.think(0.008, true, false, Some(aim_x()), &mut shells, &p, 800.0, &wall, &[]);
        let (origin, velocity, start) = a.projectiles().next().unwrap();
        // Fired 14 forward, 8.3 right (-Y looking along +X) and 12.7 down.
        assert!((start - Vec3::new(14.0, -8.3, 35.0 - 12.7)).length() < 1e-3, "{start:?}");
        // Aimed at the crosshair point on the wall, (1000, 0, 35).
        let at_wall = start + velocity * ((1000.0 - start.x) / velocity.x);
        assert!((at_wall - Vec3::new(1000.0, 0.0, 35.0)).length() < 0.01, "{at_wall:?}");
        assert!(origin.x > start.x);
    }

    #[test]
    fn switching_takes_two_switch_delays() {
        let mut a = Arsenal::new("shotgun", &Params::default());
        let mut shells = 40.0;
        a.switch_to("laser");
        run(&mut a, 0.29, false, false, &mut shells, &[]);
        assert_eq!(a.current, "shotgun");
        run(&mut a, 0.02, false, false, &mut shells, &[]);
        assert_eq!(a.current, "laser");
        // Right click on the laser goes back. Release it once the switch has
        // started: held on, it would fire the shotgun's secondary burst,
        // which delays the next switch.
        run(&mut a, 0.008, false, true, &mut shells, &[]);
        run(&mut a, 0.4, false, false, &mut shells, &[]);
        assert_eq!(a.current, "shotgun");
        assert_eq!(shells, 40.0);
        let carried = vec!["laser".to_string(), "shotgun".to_string(), "nex".to_string()];
        a.cycle(&carried, 1);
        run(&mut a, 0.4, false, false, &mut shells, &[]);
        assert_eq!(a.current, "nex");
    }

    #[test]
    fn newton_style_two_adds_the_shooters_speed_along_the_shot() {
        let v = newton_velocity(Vec3::new(400.0, 0.0, 0.0), Vec3::new(9000.0, 0.0, 0.0));
        assert!((v.x - 9400.0).abs() < 1e-2, "{v:?}");
        // Running backwards never slows it below its own speed.
        let v = newton_velocity(Vec3::new(-400.0, 0.0, 0.0), Vec3::new(9000.0, 0.0, 0.0));
        assert!((v.x - 9000.0).abs() < 1e-2, "{v:?}");
    }
}
