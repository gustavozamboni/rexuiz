//! The Port-O-Launch's balls and portals (`weapon/porto.qc`, `portal.qc`).
//!
//! The primary throws a red ball and the secondary a blue one
//! (`g_balance_porto_old 0`), one of each colour at a time. Where a ball
//! meets a wall it opens a portal facing out of the wall: red is the way
//! in, blue the way out. Once both are open they connect, and touching the
//! red one moves you out of the blue one, turned as if the two walls were
//! back to back: what goes into the red one comes out of the blue one.
//!
//! A ball bounces off slick surfaces and player clips, vanishes on the sky
//! (`Q3SURFACEFLAG_NOIMPACT`) and after 30 s. A portal needs a free
//! 96-unit cube in front of the wall, out of liquids, and room for a
//! player near it (`portal_find_save_origin`); a blue ball that cannot
//! open one closes both portals. Connected portals vanish after 15 s
//! unused, removed ones fade out for half a second, and death closes them
//! (`g_balance_porto_remove_on_death 1`).
//!
//! The angle arithmetic is the game's (`anglestransform.qc` over the
//! engine's `AngleVectors` and `AnglesFromVectors`), quirks included: the
//! way-out portal's angles are used without the pitch sign flip the
//! way-in portal gets, exactly as `portal_teleport_player` does.
//!
//! Blasts (`damage_radius`) wear down a waiting portal or the way out
//! (`g_balance_portal_health 200`, back to full at each teleport); one
//! below 0 goes at once with the one connected to it (`portal_damage`,
//! `portal_remove(…, 1)`).
//!
//! Not ported: projectiles and other players going through,
//! `g_portal_bidirectional`, and the
//! "Amazing" announcement for a telefrag right after opening a portal.

use glam::Vec3;
use rexuiz_assets::bsp::CONTENTS_SOLID;
use rexuiz_assets::collision::{CONTENTS_LIQUID, CONTENTS_PLAYERCLIP, SURF_NOIMPACT, SURF_SLICK, Trace};

use crate::weapons::{Body, Splash, Target, radius_damage, segment_box};

/// A box trace through brushes and movers or through the world only:
/// `(start, end, mins, maxs, contents mask)`.
pub type BoxTrace<'a> = dyn Fn(Vec3, Vec3, Vec3, Vec3, i32) -> Trace + 'a;

/// What the balls stop on (`dphitcontentsmask` of a porto ball, without
/// `DPCONTENTS_BODY`: players are tested apart).
const BALL_MASK: i32 = CONTENTS_SOLID | CONTENTS_PLAYERCLIP;
/// What a player's traces stop on (`SV_GenericHitSuperContentsMask` of a
/// player with `MOVE_NOMONSTERS`).
const PLAYER_MASK: i32 = CONTENTS_SOLID | CONTENTS_PLAYERCLIP;

/// `PL_MIN` and `PL_MAX`, a standing player's box.
const PL_MIN: Vec3 = Vec3::new(-16.0, -16.0, -24.0);
const PL_MAX: Vec3 = Vec3::new(16.0, 16.0, 45.0);
/// `SAFERNUDGE`: the room looked for near a portal, around a player.
const SAFER_NUDGE: Vec3 = Vec3::splat(8.0);
/// `SAFENUDGE`: the margin of the teleported player's traces.
const SAFE_NUDGE: Vec3 = Vec3::ONE;
/// Half the size of a portal's box (`setsize(portal, '-48 -48 -48',
/// '48 48 48')`), also the most a player lands off its centre.
const PORTAL_HALF: f32 = 48.0;
/// The engine grows every non-item box by 1 unit for touches
/// (`SV_LinkEdict`).
const TOUCH_MARGIN: f32 = 1.0;
/// How long a removed portal fades (`entity_fade_setup(portal, time,
/// 0.5)`), in seconds.
const FADE_TIME: f32 = 0.5;
/// Distance a ball bouncing off a player is put back from the box, as the
/// collision code keeps traces 1/32 unit off surfaces.
const BODY_GAP: f32 = 0.03125;
/// Damage of a telefrag (`teleport(..., 10000)`).
pub const TELEFRAG_DAMAGE: f32 = 10000.0;

/// The settings, from `weapons.in`.
#[derive(Debug, Clone, Copy)]
pub struct Params {
    /// `g_balance_porto_primary_lifetime`: seconds a ball flies.
    pub ball_lifetime: f32,
    /// `g_balance_portal_lifetime`: seconds connected portals last
    /// unused; each teleport starts it again.
    pub portal_lifetime: f32,
    /// `g_balance_portal_health`: what a portal takes before it goes;
    /// both get it back at each teleport.
    pub portal_health: f32,
}

impl Default for Params {
    fn default() -> Self {
        Self { ball_lifetime: 30.0, portal_lifetime: 15.0, portal_health: 200.0 }
    }
}

/// A ball in flight.
#[derive(Debug, Clone, Copy)]
pub struct Ball {
    pub origin: Vec3,
    pub velocity: Vec3,
    /// `right_vector`: the right of its flight, mirrored with it; the
    /// portal's up.
    right: Vec3,
    /// Blue (`porto_current_out`), else red.
    pub out: bool,
    die_at: f32,
}

/// How a portal looks: the skin of `models/portal.md3` and its effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// Open, not yet connected: skin 2, `EF_ADDITIVE`.
    Waiting,
    /// The way in: skin 0, `EF_RED`.
    In,
    /// The way out: skin 1, `EF_STARDUST | EF_BLUE`.
    Out,
    /// Disconnected or removed: skin 2, no effects.
    Broken,
}

impl Look {
    /// The model's skin number.
    pub fn skin(self) -> usize {
        match self {
            Look::In => 0,
            Look::Out => 1,
            Look::Waiting | Look::Broken => 2,
        }
    }
}

/// An open portal.
#[derive(Debug, Clone, Copy)]
pub struct Portal {
    pub origin: Vec3,
    /// As the game stores them: `vectoangles` of the wall's normal with
    /// the ball's right as up, pitch up positive.
    pub angles: Vec3,
    pub look: Look,
    /// `portal_safe_origin`: a free player position near it.
    safe_origin: Vec3,
    /// `portal_transform` of the way in: the turn from it to the way out.
    transform: Vec3,
    /// `portal_activatetime`: you do not go through before then, and
    /// standing in it pushes it back.
    activate_time: f32,
    /// `pushltime`: one teleport effect every 0.2 s at most.
    effect_time: f32,
    /// The way in's `nextthink`: both vanish then.
    expire_at: Option<f32>,
    /// `health`: below 0 it is killed.
    health: f32,
}

/// A teleport through the portals, for the caller to apply.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Teleport {
    pub origin: Vec3,
    pub velocity: Vec3,
    /// New view angles in degrees, `v_angle`'s (pitch down positive) from
    /// -180 to 180, roll 0.
    pub view: Vec3,
    /// Where the `teleport` effects go, if not shown in the last 0.2 s:
    /// where you were and 32 units ahead of where you look out.
    pub effects: Option<(Vec3, Vec3)>,
    /// `teleport_death`: living players overlapping this box are
    /// telefragged.
    pub telefrag: (Vec3, Vec3),
}

/// Your balls and portals.
#[derive(Debug, Default)]
pub struct Portals {
    balls: Vec<Ball>,
    way_in: Option<Portal>,
    way_out: Option<Portal>,
    /// Removed portals fading out, and until when.
    fading: Vec<(Portal, f32)>,
    /// `g_balance_portal_health`, for the portals to come.
    health: f32,
    /// Effects not yet taken: name, where, velocity and count.
    effects: Vec<(&'static str, Vec3, Vec3, f32)>,
    time: f32,
    /// Centre prints not yet taken.
    messages: Vec<&'static str>,
    /// Sounds not yet taken: name and where. The game plays them on the
    /// ball's or the portal's `CHAN_PROJECTILE`, at `VOL_BASE` and
    /// `ATTN_NORM`; neither moves once it sounds (a ball that sounds stops
    /// or is gone), so a sound at a point is the same.
    sounds: Vec<(&'static str, Vec3)>,
    /// Ball moves not yet taken, for their `TR_WIZSPIKE` trails: from, to
    /// and velocity.
    trails: Vec<(Vec3, Vec3, Vec3)>,
}

impl Portals {
    /// `porto_current_in` and `porto_current_out`: whether a red and a
    /// blue ball fly.
    pub fn flying(&self) -> (bool, bool) {
        (self.balls.iter().any(|b| !b.out), self.balls.iter().any(|b| b.out))
    }

    /// The effects since the last call: name, where, velocity, count.
    pub fn take_effects(&mut self) -> Vec<(&'static str, Vec3, Vec3, f32)> {
        std::mem::take(&mut self.effects)
    }

    /// `portal_damage` from a blast of `splash` at `at`, its damage times
    /// `scale` (your strength): the waiting portals and the way out
    /// (`DAMAGE_YES`; the way in has `DAMAGE_NO`) are 96-unit cubes that
    /// `damage_radius` reaches through anything. One below 0 health is
    /// killed (`portal_remove(self, 1)`), with the one connected to it.
    pub fn blast(&mut self, at: Vec3, splash: &Splash, scale: f32) {
        let half = Vec3::splat(PORTAL_HALF);
        let mut killed = false;
        for portal in [&mut self.way_in, &mut self.way_out].into_iter().flatten() {
            if !matches!(portal.look, Look::Waiting | Look::Out) {
                continue;
            }
            let body = Body {
                target: Target::Player,
                mins: portal.origin - half,
                maxs: portal.origin + half,
                center: portal.origin,
                corpse: false,
                armored: false,
                burning: false,
            };
            for hit in radius_damage(at, splash, &[body], None) {
                portal.health -= hit.damage * scale;
            }
            killed |= portal.health < 0.0;
        }
        if !killed {
            return;
        }
        let connected = self.way_in.is_some_and(|p| p.look == Look::In);
        for slot in [true, false] {
            let portal = if slot { &mut self.way_in } else { &mut self.way_out };
            let dead = portal.is_some_and(|p| p.health < 0.0);
            if (dead || connected)
                && let Some(p) = portal.take()
            {
                self.explode(p);
            }
        }
    }

    /// The end of a killed portal: `porto/explode.wav` and 4
    /// `rocket_explode` 16 units out of it, thrown out at 1024 units/s; it
    /// goes at once.
    fn explode(&mut self, portal: Portal) {
        let (f, _, _) = angle_vectors(Vec3::new(-portal.angles.x, portal.angles.y, portal.angles.z));
        self.sounds.push(("porto/explode.wav", portal.origin));
        self.effects.push(("rocket_explode", portal.origin + f * 16.0, f * 1024.0, 4.0));
    }

    /// `weapon_porto_attack`: a ball leaving `origin` at `velocity`.
    pub fn throw(&mut self, origin: Vec3, velocity: Vec3, out: bool, p: &Params) {
        self.health = p.portal_health;
        // `makevectors(vectoangles(velocity))`: the right does not depend
        // on the pitch.
        let yaw = velocity.y.atan2(velocity.x);
        let yaw = if velocity.x == 0.0 && velocity.y == 0.0 { 0.0 } else { yaw };
        let right = Vec3::new(yaw.sin(), -yaw.cos(), 0.0);
        self.balls.push(Ball { origin, velocity, right, out, die_at: self.time + p.ball_lifetime });
    }

    /// Balls in flight, for drawing.
    pub fn balls(&self) -> &[Ball] {
        &self.balls
    }

    /// Portals to draw, those fading included.
    pub fn portals(&self) -> impl Iterator<Item = &Portal> {
        self.way_in.iter().chain(&self.way_out).chain(self.fading.iter().map(|(p, _)| p))
    }

    /// Ball moves since the last call: from, to and velocity.
    pub fn take_trails(&mut self) -> Vec<(Vec3, Vec3, Vec3)> {
        std::mem::take(&mut self.trails)
    }

    /// The centre prints since the last call ("In-portal created").
    pub fn take_messages(&mut self) -> Vec<&'static str> {
        std::mem::take(&mut self.messages)
    }

    /// The sounds since the last call, see [`Portals::sounds`].
    pub fn take_sounds(&mut self) -> Vec<(&'static str, Vec3)> {
        std::mem::take(&mut self.sounds)
    }

    /// `WEAPON_REQUEST_CLEAR` on death: the balls fail and the portals go
    /// (`portal_clear_all`, `weapon_porto_remove`).
    pub fn clear(&mut self) {
        self.balls.clear();
        if let Some(p) = self.way_in.take() {
            self.remove(p);
        }
        if let Some(p) = self.way_out.take() {
            self.remove(p);
        }
    }

    /// Advance by `dt`: move the balls and open portals where they land,
    /// let unused portals expire and removed ones fade.
    pub fn update(&mut self, dt: f32, p: &Params, trace: &BoxTrace, world_only: &BoxTrace, contents: &dyn Fn(Vec3) -> i32, bodies: &[Body]) {
        self.time += dt;
        let time = self.time;
        self.fading.retain(|(_, until)| time < *until);
        // `portal_think` of the way in: both go.
        if let Some(e) = self.way_in.and_then(|p| p.expire_at)
            && time >= e
        {
            self.clear_portals();
        }
        let balls = std::mem::take(&mut self.balls);
        for mut ball in balls {
            if time >= ball.die_at {
                // `weapon_porto_think`: it fails.
                continue;
            }
            let from = ball.origin;
            let flies = self.move_ball(&mut ball, dt, p, trace, world_only, contents, bodies);
            self.trails.push((from, ball.origin, ball.velocity));
            if flies {
                self.balls.push(ball);
            }
        }
    }

    /// `portal_clear_all_portals_only`.
    fn clear_portals(&mut self) {
        if let Some(p) = self.way_in.take() {
            self.remove(p);
        }
        if let Some(p) = self.way_out.take() {
            self.remove(p);
        }
    }

    /// `portal_remove(portal, 0)`: it breaks and fades out, with
    /// `porto/expire.wav`.
    fn remove(&mut self, mut portal: Portal) {
        self.sounds.push(("porto/expire.wav", portal.origin));
        portal.look = Look::Broken;
        portal.expire_at = None;
        self.fading.push((portal, self.time + FADE_TIME));
    }

    /// One step of `MOVETYPE_BOUNCEMISSILE` (one push, as
    /// `SV_Physics_Toss`) and `weapon_porto_touch`. Returns whether the
    /// ball still flies.
    #[allow(clippy::too_many_arguments)]
    fn move_ball(
        &mut self,
        ball: &mut Ball,
        dt: f32,
        p: &Params,
        trace: &BoxTrace,
        world_only: &BoxTrace,
        contents: &dyn Fn(Vec3) -> i32,
        bodies: &[Body],
    ) -> bool {
        let end = ball.origin + ball.velocity * dt;
        let wall = trace(ball.origin, end, Vec3::ZERO, Vec3::ZERO, BALL_MASK);
        let wall_end = Vec3::from(wall.end);
        // Living players other than you (`DPCONTENTS_BODY`; corpses are
        // `SOLID_CORPSE`, not in its mask).
        let body = bodies
            .iter()
            .filter(|b| b.target != Target::Player && !b.corpse)
            .filter_map(|b| segment_box(ball.origin, wall_end, b.mins, b.maxs).map(|t| (t, b)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let (at, normal, surface) = match body {
            Some((t, b)) => {
                let at = ball.origin + (wall_end - ball.origin) * t;
                // A player standing on usable ground: the portal opens on
                // that ground, under them. Otherwise the ball bounces off.
                let foot = Vec3::new((b.mins.x + b.maxs.x) * 0.5, (b.mins.y + b.maxs.y) * 0.5, b.mins.z);
                let ground = world_only(foot + Vec3::Z, foot - Vec3::Z, Vec3::ZERO, Vec3::ZERO, BALL_MASK);
                let usable = ground.fraction < 1.0
                    && ground.surface_flags & (SURF_SLICK | SURF_NOIMPACT) == 0
                    && ground.contents & CONTENTS_PLAYERCLIP == 0;
                if !usable {
                    // Kept off the box as traces keep off walls.
                    let n = box_normal(at, b.mins, b.maxs);
                    ball.origin = at + n * BODY_GAP;
                    ball.velocity = reflect(ball.velocity, n);
                    return true;
                }
                (at, box_normal(at, b.mins, b.maxs), Some((Vec3::from(ground.end), Vec3::from(ground.normal))))
            }
            None if wall.fraction < 1.0 => (wall_end, Vec3::from(wall.normal), None),
            None => {
                ball.origin = end;
                return true;
            }
        };
        ball.origin = at;
        let (spot, wall_normal) = match surface {
            Some(s) => s,
            None => {
                if wall.surface_flags & SURF_SLICK != 0 || wall.contents & CONTENTS_PLAYERCLIP != 0 {
                    // `sound_spam`: once a frame at most, as here.
                    self.sounds.push(("porto/bounce.wav", at));
                    // Just reflect.
                    ball.right = reflect(ball.right, normal);
                    ball.velocity = reflect(ball.velocity, normal);
                    return true;
                }
                if wall.surface_flags & SURF_NOIMPACT != 0 {
                    self.sounds.push(("porto/unsupported.wav", at));
                    return false;
                }
                (at, normal)
            }
        };
        let angles = vectoangles2(wall_normal, Some(ball.right));
        let portal = self.spawn(spot, angles, trace, world_only, contents);
        self.sounds.push((if portal.is_some() { "porto/create.wav" } else { "porto/unsupported.wav" }, at));
        match (portal, ball.out) {
            (Some(portal), false) => {
                self.set_in(portal, p);
                self.messages.push("In-portal created");
            }
            (Some(portal), true) => {
                self.set_out(portal, p);
                self.messages.push("Out-portal created");
            }
            // `portal_spawn_out_portal_at_trace`: both go.
            (None, true) => self.clear_portals(),
            (None, false) => {}
        }
        false
    }

    /// `portal_spawn`: a waiting portal at `org`, if there is room.
    fn spawn(&self, org: Vec3, angles: Vec3, trace: &BoxTrace, world_only: &BoxTrace, contents: &dyn Fn(Vec3) -> i32) -> Option<Portal> {
        let (f, r, u) = angle_vectors(Vec3::new(-angles.x, angles.y, angles.z));
        let corner = org - r * 48.0 - u * 48.0 + f * 16.0;
        if !wire_frame_box_free(corner, r * 96.0, u * 96.0, f * 96.0, trace, contents) {
            return None;
        }
        // `portal_find_save_origin`, through the world only.
        let (mins, maxs) = (PL_MIN - SAFER_NUDGE, PL_MAX + SAFER_NUDGE);
        let safe_origin = move_out_of_solid(org + f * 16.0, mins, maxs, world_only)?;
        Some(Portal {
            origin: org,
            angles,
            look: Look::Waiting,
            safe_origin,
            transform: Vec3::ZERO,
            activate_time: self.time + 0.1,
            effect_time: f32::NEG_INFINITY,
            expire_at: None,
            health: self.health,
        })
    }

    /// `portal_set_in_portal`.
    fn set_in(&mut self, portal: Portal, p: &Params) {
        if let Some(old) = self.way_in.take() {
            // `portal_disconnect`, then the old one goes.
            if let Some(out) = &mut self.way_out {
                out.look = Look::Broken;
            }
            self.remove(old);
        }
        self.way_in = Some(portal);
        self.connect(p);
    }

    /// `portal_set_out_portal`.
    fn set_out(&mut self, portal: Portal, p: &Params) {
        if let Some(old) = self.way_out.take() {
            if let Some(way_in) = &mut self.way_in {
                way_in.look = Look::Broken;
                way_in.expire_at = None;
            }
            self.remove(old);
        }
        self.way_out = Some(portal);
        self.connect(p);
    }

    /// `portal_connect`, when both are open.
    fn connect(&mut self, p: &Params) {
        let (Some(way_in), Some(way_out)) = (&mut self.way_in, &mut self.way_out) else { return };
        let a = way_out.angles + Vec3::new(0.0, 180.0, 0.0);
        let own = Vec3::new(-way_in.angles.x, way_in.angles.y, way_in.angles.z);
        way_in.transform = transform_multiply(a, transform_invert(own));
        way_in.look = Look::In;
        way_out.look = Look::Out;
        way_in.expire_at = Some(self.time + p.portal_lifetime);
    }

    /// `portal_touch` of the way in by you, standing at `origin` with the
    /// box `mins..maxs`, moving at `velocity` and looking along `view`
    /// (`v_angle`, degrees, pitch down positive).
    #[allow(clippy::too_many_arguments)]
    pub fn touch(&mut self, origin: Vec3, mins: Vec3, maxs: Vec3, velocity: Vec3, view: Vec3, p: &Params, trace: &BoxTrace) -> Option<Teleport> {
        let time = self.time;
        let (Some(way_in), Some(way_out)) = (&mut self.way_in, &mut self.way_out) else { return None };
        if way_in.look != Look::In {
            return None;
        }
        let reach = Vec3::splat(PORTAL_HALF + TOUCH_MARGIN);
        let (lo, hi) = (origin + mins - TOUCH_MARGIN, origin + maxs + TOUCH_MARGIN);
        if lo.cmpgt(way_in.origin + reach).any() || hi.cmplt(way_in.origin - reach).any() {
            return None;
        }
        // Standing in your own new portal: not until you have left it for
        // 0.1 s.
        if time < way_in.activate_time {
            way_in.activate_time = time + 0.1;
            return None;
        }
        // `portal_will_hit_plane`: not from behind.
        let (n, _, _) = angle_vectors(Vec3::new(-way_in.angles.x, way_in.angles.y, way_in.angles.z));
        let mut dist = (origin - way_in.origin).dot(n);
        for i in 0..3 {
            dist += (mins[i] * n[i]).min(maxs[i] * n[i]);
        }
        if dist < -1.0 {
            return None;
        }
        let (to, new_velocity, new_view) = teleport_player(way_in, way_out, origin, mins, maxs, velocity, view, trace)?;
        // `teleport`: the effects at most every 0.2 s.
        let effects = (way_in.effect_time < time).then(|| {
            way_in.effect_time = time + 0.2;
            let (f, _, _) = angle_vectors(new_view);
            (origin, to + f * 32.0)
        });
        // `teleport_death`: your box where you land and the way out's.
        let out_reach = Vec3::splat(PORTAL_HALF + TOUCH_MARGIN);
        let telefrag = (
            (to + mins - TOUCH_MARGIN).min(way_out.origin - out_reach),
            (to + maxs + TOUCH_MARGIN).max(way_out.origin + out_reach),
        );
        // Used: it lasts again, and both are whole again.
        way_in.expire_at = Some(time + p.portal_lifetime);
        (way_in.health, way_out.health) = (p.portal_health, p.portal_health);
        Some(Teleport { origin: to, velocity: new_velocity, view: new_view, effects, telefrag })
    }
}

/// `portal_teleport_player`: where you come out, your velocity and view
/// angles, or `None` when no free place is found.
#[allow(clippy::too_many_arguments)]
fn teleport_player(
    way_in: &Portal,
    way_out: &Portal,
    origin: Vec3,
    mins: Vec3,
    maxs: Vec3,
    velocity: Vec3,
    view: Vec3,
    trace: &BoxTrace,
) -> Option<(Vec3, Vec3, Vec3)> {
    let transform = way_in.transform;
    let mut to = way_out.origin + transform_apply(transform, origin - way_in.origin);
    let new_velocity = transform_apply(transform, velocity);
    // The way out's angles as stored, without flipping the pitch.
    let (f, r, u) = angle_vectors(way_out.angles);
    // On the plane, then out of it by the box's reach.
    let plane_shift = (way_out.origin - to).dot(f) + edge_distance(mins, maxs, f) + 1.0;
    to += f * plane_shift;
    let s = (to - way_out.origin).dot(r).clamp(-PORTAL_HALF, PORTAL_HALF);
    let t = (to - way_out.origin).dot(u).clamp(-PORTAL_HALF, PORTAL_HALF);
    to = way_out.origin + f * (to - way_out.origin).dot(f) + r * s + u * t;
    // From the safe place, across then out to the spot.
    let safe = way_out.safe_origin;
    let step = to + f * (safe - to).dot(f);
    let (bmins, bmaxs) = (mins - SAFE_NUDGE, maxs + SAFE_NUDGE);
    let first = trace(safe, step, bmins, bmaxs, PLAYER_MASK);
    if first.start_solid {
        return None;
    }
    let safe = Vec3::from(first.end);
    let second = trace(safe, to, bmins, bmaxs, PLAYER_MASK);
    if second.start_solid {
        return None;
    }
    let mut new_view = transform_multiply(transform, view);
    new_view.z = 0.0;
    // From 0..360 to -180..180, for the camera's pitch.
    let wrap = |a: f32| {
        let a = a.rem_euclid(360.0);
        if a > 180.0 { a - 360.0 } else { a }
    };
    new_view.x = wrap(new_view.x);
    new_view.y = wrap(new_view.y);
    Some((Vec3::from(second.end), new_velocity, new_view))
}

/// `portal_player_edge_distance`: how far the box reaches along `v`.
fn edge_distance(mins: Vec3, maxs: Vec3, v: Vec3) -> f32 {
    let best = Vec3::new(
        if v.x < 0.0 { mins.x } else { maxs.x },
        if v.y < 0.0 { mins.y } else { maxs.y },
        if v.z < 0.0 { mins.z } else { maxs.z },
    );
    best.dot(v)
}

/// `portal_check_wire_frame_box`: the corner `v0` and the box's three
/// edges from it are out of walls and liquids, and its 12 edges cross no
/// wall.
fn wire_frame_box_free(v0: Vec3, dx: Vec3, dy: Vec3, dz: Vec3, trace: &BoxTrace, contents: &dyn Fn(Vec3) -> i32) -> bool {
    let line = |a: Vec3, b: Vec3| trace(a, b, Vec3::ZERO, Vec3::ZERO, PLAYER_MASK);
    if line(v0, v0).start_solid {
        return false;
    }
    if [v0, v0 + dx, v0 + dy, v0 + dx + dy].iter().any(|&p| contents(p) & CONTENTS_LIQUID != 0) {
        return false;
    }
    let edges = [
        (v0, v0 + dx),
        (v0, v0 + dy),
        (v0, v0 + dz),
        (v0 + dx, v0 + dx + dy),
        (v0 + dx, v0 + dx + dz),
        (v0 + dy, v0 + dy + dx),
        (v0 + dy, v0 + dy + dz),
        (v0 + dz, v0 + dz + dx),
        (v0 + dz, v0 + dz + dy),
        (v0 + dx + dy, v0 + dx + dy + dz),
        (v0 + dx + dz, v0 + dx + dy + dz),
        (v0 + dy + dz, v0 + dx + dy + dz),
    ];
    edges.iter().all(|&(a, b)| line(a, b).fraction >= 1.0)
}

/// `entity_move_out_of_solid_with_type`: `origin` if the box fits there,
/// else moved back from a box size away along the first of ten directions
/// that starts free.
fn move_out_of_solid(origin: Vec3, mins: Vec3, maxs: Vec3, world_only: &BoxTrace) -> Option<Vec3> {
    if !world_only(origin, origin, mins, maxs, CONTENTS_SOLID).start_solid {
        return Some(origin);
    }
    const DIRECTIONS: [[f32; 3]; 10] = [
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [-1.0, 0.0, 0.0],
        [0.0, -1.0, 0.0],
        [1.0, 1.0, 0.0],
        [1.0, -1.0, 0.0],
        [-1.0, 1.0, 0.0],
        [-1.0, -1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, -1.0],
    ];
    let size = maxs - mins;
    DIRECTIONS.iter().find_map(|&d| {
        let t = world_only(origin + Vec3::from(d) * size, origin, mins, maxs, CONTENTS_SOLID);
        (!t.start_solid).then(|| Vec3::from(t.end))
    })
}

/// `ClipVelocity` with an overbounce of 2: mirrored off the plane.
fn reflect(v: Vec3, normal: Vec3) -> Vec3 {
    v - normal * (2.0 * v.dot(normal))
}

/// The normal of the face of `mins..maxs` nearest `at`, a point on it.
fn box_normal(at: Vec3, mins: Vec3, maxs: Vec3) -> Vec3 {
    let faces = [
        ((at.x - mins.x).abs(), Vec3::NEG_X),
        ((at.x - maxs.x).abs(), Vec3::X),
        ((at.y - mins.y).abs(), Vec3::NEG_Y),
        ((at.y - maxs.y).abs(), Vec3::Y),
        ((at.z - mins.z).abs(), Vec3::NEG_Z),
        ((at.z - maxs.z).abs(), Vec3::Z),
    ];
    faces.iter().min_by(|a, b| a.0.total_cmp(&b.0)).map_or(Vec3::Z, |f| f.1)
}

/// `AngleVectors` (`makevectors`): forward, right and up of `angles` in
/// degrees (pitch down positive, yaw, roll).
pub fn angle_vectors(angles: Vec3) -> (Vec3, Vec3, Vec3) {
    let (sy, cy) = angles.y.to_radians().sin_cos();
    let (sp, cp) = angles.x.to_radians().sin_cos();
    let (sr, cr) = angles.z.to_radians().sin_cos();
    let forward = Vec3::new(cp * cy, cp * sy, -sp);
    let right = Vec3::new(-(sr * sp * cy + cr * -sy), -(sr * sp * sy + cr * cy), -(sr * cp));
    let up = Vec3::new(cr * sp * cy + -sr * -sy, cr * sp * sy + -sr * cy, cr * cp);
    (forward, right, up)
}

/// `vectoangles2` (`AnglesFromVectors` with the pitch flipped): the
/// angles of `forward`, rolled so that `up` is up, in degrees from 0 to
/// 360 with the pitch up positive.
pub fn vectoangles2(forward: Vec3, up: Option<Vec3>) -> Vec3 {
    use std::f32::consts::FRAC_PI_2;
    let (mut pitch, yaw, roll);
    if forward.x == 0.0 && forward.y == 0.0 {
        if forward.z > 0.0 {
            pitch = -FRAC_PI_2;
            yaw = up.map_or(0.0, |u| (-u.y).atan2(-u.x));
        } else {
            pitch = FRAC_PI_2;
            yaw = up.map_or(0.0, |u| u.y.atan2(u.x));
        }
        roll = 0.0;
    } else {
        yaw = forward.y.atan2(forward.x);
        pitch = -forward.z.atan2(forward.x.hypot(forward.y));
        roll = up.map_or(0.0, |u| {
            let (sp, cp) = pitch.sin_cos();
            let (sy, cy) = yaw.sin_cos();
            let left = Vec3::new(-sy, cy, 0.0);
            let tup = Vec3::new(sp * cy, sp * sy, cp);
            -u.dot(left).atan2(u.dot(tup))
        });
    }
    pitch = -pitch;
    let positive = |a: f32| {
        let d = a.to_degrees();
        if d < 0.0 { d + 360.0 } else { d }
    };
    Vec3::new(positive(pitch), positive(yaw), positive(roll))
}

/// `anglestransform_apply`: `v` turned by the angles `transform`.
fn transform_apply(transform: Vec3, v: Vec3) -> Vec3 {
    let (f, r, u) = angle_vectors(transform);
    f * v.x - r * v.y + u * v.z
}

/// `anglestransform_multiply`: the turn `t2` then `t1`.
fn transform_multiply(t1: Vec3, t2: Vec3) -> Vec3 {
    let (f, _, u) = angle_vectors(t2);
    let mut a = vectoangles2(transform_apply(t1, f), Some(transform_apply(t1, u)));
    a.x = -a.x;
    a
}

/// `anglestransform_invert`: the opposite turn.
fn transform_invert(transform: Vec3) -> Vec3 {
    let (f, r, u) = angle_vectors(transform);
    let forward = Vec3::new(f.x, -r.x, u.x);
    let up = Vec3::new(f.z, -r.z, u.z);
    let mut a = vectoangles2(forward, Some(up));
    a.x = -a.x;
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use rexuiz_assets::collision::Collision;

    fn close(a: Vec3, b: Vec3, eps: f32) -> bool {
        (a - b).abs().max_element() <= eps
    }

    /// A closed room from -512 to 512 on each axis, with walls 64 thick,
    /// as a world of boxes.
    fn room() -> Collision {
        let mut c = Collision::default();
        let (lo, hi, t) = (-512.0, 512.0, 64.0);
        c.add_box([lo - t, lo - t, lo - t], [lo, hi + t, hi + t], CONTENTS_SOLID);
        c.add_box([hi, lo - t, lo - t], [hi + t, hi + t, hi + t], CONTENTS_SOLID);
        c.add_box([lo, lo - t, lo - t], [hi, lo, hi + t], CONTENTS_SOLID);
        c.add_box([lo, hi, lo - t], [hi, hi + t, hi + t], CONTENTS_SOLID);
        c.add_box([lo, lo, lo - t], [hi, hi, lo], CONTENTS_SOLID);
        c.add_box([lo, lo, hi], [hi, hi, hi + t], CONTENTS_SOLID);
        c
    }

    fn tracer(c: &Collision) -> impl Fn(Vec3, Vec3, Vec3, Vec3, i32) -> Trace + '_ {
        |s, e, mins, maxs, mask| c.trace(s.into(), e.into(), mins.into(), maxs.into(), mask)
    }

    /// Fly the balls for `seconds` in steps of 1/100 s.
    fn run(portals: &mut Portals, c: &Collision, seconds: f32, bodies: &[Body]) {
        let p = Params::default();
        let t = tracer(c);
        for _ in 0..(seconds * 100.0).round() as u32 {
            portals.update(0.01, &p, &t, &t, &|_| 0, bodies);
        }
    }

    #[test]
    fn angle_functions_match_the_engine() {
        let (f, r, u) = angle_vectors(Vec3::new(0.0, 90.0, 0.0));
        assert!(close(f, Vec3::Y, 1e-6) && close(r, Vec3::X, 1e-6) && close(u, Vec3::Z, 1e-6), "{f} {r} {u}");
        // Looking up 30°: pitch -30 for makevectors, +30 from vectoangles.
        let (f, _, _) = angle_vectors(Vec3::new(-30.0, 0.0, 0.0));
        let a = vectoangles2(f, None);
        assert!(close(a, Vec3::new(30.0, 0.0, 0.0), 1e-3), "{a}");
        // A roll is found back from the up vector.
        let angles = Vec3::new(-20.0, 40.0, 30.0);
        let (f, _, u) = angle_vectors(angles);
        let mut back = vectoangles2(f, Some(u));
        back.x = -back.x;
        let (f2, r2, u2) = angle_vectors(back);
        let (f1, r1, u1) = angle_vectors(angles);
        assert!(close(f1, f2, 1e-4) && close(r1, r2, 1e-4) && close(u1, u2, 1e-4));
        // A turn and its inverse cancel out.
        let v = Vec3::new(3.0, -7.0, 11.0);
        let back = transform_apply(transform_invert(angles), transform_apply(angles, v));
        assert!(close(back, v, 1e-3), "{back}");
    }

    #[test]
    fn a_red_and_a_blue_ball_open_connected_portals() {
        let c = room();
        let p = Params::default();
        let mut portals = Portals::default();
        // Red at the -X wall, blue at the +Y wall.
        portals.throw(Vec3::ZERO, Vec3::new(-2000.0, 0.0, 0.0), false, &p);
        portals.throw(Vec3::ZERO, Vec3::new(0.0, 2000.0, 0.0), true, &p);
        assert_eq!(portals.flying(), (true, true));
        run(&mut portals, &c, 0.5, &[]);
        assert_eq!(portals.flying(), (false, false));
        assert_eq!(portals.take_messages(), ["In-portal created", "Out-portal created"]);
        let names = |portals: &mut Portals| portals.take_sounds().into_iter().map(|(n, _)| n).collect::<Vec<_>>();
        assert_eq!(names(&mut portals), ["porto/create.wav", "porto/create.wav"]);
        let way_in = portals.way_in.unwrap();
        let way_out = portals.way_out.unwrap();
        assert_eq!((way_in.look, way_out.look), (Look::In, Look::Out));
        assert!(close(way_in.origin, Vec3::new(-512.0, 0.0, 0.0), 0.1), "{}", way_in.origin);
        assert!(close(way_out.origin, Vec3::new(0.0, 512.0, 0.0), 0.1), "{}", way_out.origin);
        // They face out of their walls.
        let (n, _, _) = angle_vectors(Vec3::new(-way_in.angles.x, way_in.angles.y, way_in.angles.z));
        assert!(close(n, Vec3::X, 1e-4), "{n}");
    }

    #[test]
    fn blasts_wear_the_way_out_down_and_kill_both_below_zero() {
        let c = room();
        let p = Params::default();
        let mut portals = Portals::default();
        portals.throw(Vec3::ZERO, Vec3::new(-2000.0, 0.0, 0.0), false, &p);
        portals.throw(Vec3::ZERO, Vec3::new(0.0, 2000.0, 0.0), true, &p);
        run(&mut portals, &c, 0.5, &[]);
        portals.take_sounds();
        let rocket = Splash { damage: 120.0, edge_damage: 60.0, radius: 120.0, force: 400.0 };
        // The way in takes nothing.
        for _ in 0..3 {
            portals.blast(Vec3::new(-500.0, 0.0, 0.0), &rocket, 1.0);
        }
        assert!(portals.way_in.is_some_and(|w| w.health == 200.0));
        // On the way out: 120 a blast; 240 kills both.
        let at = Vec3::new(0.0, 500.0, 0.0);
        portals.blast(at, &rocket, 1.0);
        assert!(portals.way_out.is_some_and(|w| w.health == 80.0));
        portals.blast(at, &rocket, 1.0);
        assert!(portals.way_in.is_none() && portals.way_out.is_none());
        assert_eq!(portals.portals().count(), 0, "gone at once");
        let sounds: Vec<&str> = portals.take_sounds().into_iter().map(|(n, _)| n).collect();
        assert_eq!(sounds, ["porto/explode.wav", "porto/explode.wav"]);
        let effects = portals.take_effects();
        assert_eq!(effects.len(), 2);
        assert!(effects.iter().all(|e| e.0 == "rocket_explode" && e.3 == 4.0 && e.2.length() > 1023.0));
    }

    #[test]
    fn a_waiting_portal_alone_can_be_killed() {
        let c = room();
        let p = Params::default();
        let mut portals = Portals::default();
        portals.throw(Vec3::ZERO, Vec3::new(-2000.0, 0.0, 0.0), false, &p);
        run(&mut portals, &c, 0.5, &[]);
        // 100 times 3 with the strength.
        let blast = Splash { damage: 100.0, edge_damage: 0.0, radius: 100.0, force: 0.0 };
        portals.blast(Vec3::new(-500.0, 0.0, 0.0), &blast, 3.0);
        assert!(portals.way_in.is_none());
    }

    #[test]
    fn walking_into_the_red_portal_comes_out_of_the_blue_one() {
        let c = room();
        let p = Params::default();
        let t = tracer(&c);
        let mut portals = Portals::default();
        portals.throw(Vec3::ZERO, Vec3::new(-2000.0, 0.0, 0.0), false, &p);
        portals.throw(Vec3::ZERO, Vec3::new(0.0, 2000.0, 0.0), true, &p);
        run(&mut portals, &c, 0.5, &[]);
        // Running at the red portal along -X, looking that way.
        let origin = Vec3::new(-512.0 + 16.0 + 40.0, 0.0, 0.0);
        let velocity = Vec3::new(-300.0, 0.0, 0.0);
        let view = Vec3::new(0.0, 180.0, 0.0);
        let jump = portals.touch(origin, PL_MIN, PL_MAX, velocity, view, &p, &t).expect("teleported");
        // Out of the blue one, along its normal (-Y), facing it.
        assert!(close(jump.velocity, Vec3::new(0.0, -300.0, 0.0), 0.05), "{}", jump.velocity);
        let (f, _, _) = angle_vectors(jump.view);
        assert!(close(f, Vec3::NEG_Y, 1e-3), "{f}");
        assert!(jump.origin.y < 512.0 - 16.0 && jump.origin.y > 512.0 - 80.0, "{}", jump.origin);
        assert!(jump.origin.x.abs() <= 48.0, "{}", jump.origin);
        // The box fits there.
        assert!(!c.trace(jump.origin.into(), jump.origin.into(), PL_MIN.into(), PL_MAX.into(), PLAYER_MASK).start_solid);
        assert!(jump.effects.is_some());
        // The telefrag box covers the way out.
        assert!(jump.telefrag.0.y <= 512.0 - 48.0 && jump.telefrag.1.y >= 512.0 + 48.0);
    }

    #[test]
    fn a_new_portal_waits_until_left_and_unused_portals_expire() {
        let c = room();
        let p = Params::default();
        let t = tracer(&c);
        let mut portals = Portals::default();
        portals.throw(Vec3::ZERO, Vec3::new(-2000.0, 0.0, 0.0), false, &p);
        portals.throw(Vec3::ZERO, Vec3::new(0.0, 2000.0, 0.0), true, &p);
        // The red portal opens at about 0.25 s; touch it right away.
        run(&mut portals, &c, 0.26, &[]);
        let at = Vec3::new(-512.0 + 16.0 + 40.0, 0.0, 0.0);
        let touch = |portals: &mut Portals| portals.touch(at, PL_MIN, PL_MAX, Vec3::ZERO, Vec3::ZERO, &p, &t);
        // Kept touching: never activates.
        for _ in 0..30 {
            assert!(touch(&mut portals).is_none());
            run(&mut portals, &c, 0.01, &[]);
        }
        // Left for more than 0.1 s: it works.
        run(&mut portals, &c, 0.15, &[]);
        assert!(touch(&mut portals).is_some());
        // 15 s unused after that: both fade out, each where it was.
        run(&mut portals, &c, 14.9, &[]);
        assert!(portals.way_in.is_some());
        let places = (portals.way_in.unwrap().origin, portals.way_out.unwrap().origin);
        portals.take_sounds();
        run(&mut portals, &c, 0.2, &[]);
        assert!(portals.way_in.is_none() && portals.way_out.is_none());
        assert_eq!(portals.take_sounds(), [("porto/expire.wav", places.0), ("porto/expire.wav", places.1)]);
        assert_eq!(portals.portals().filter(|p| p.look == Look::Broken).count(), 2);
        run(&mut portals, &c, 0.5, &[]);
        assert_eq!(portals.portals().count(), 0);
    }

    #[test]
    fn balls_bounce_off_slick_walls_and_vanish_on_the_sky() {
        let c = room();
        let p = Params::default();
        // The -X wall is slick, the +X wall is sky.
        let t = |s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3, mask: i32| {
            let mut r = c.trace(s.into(), e.into(), mins.into(), maxs.into(), mask);
            if r.fraction < 1.0 && r.normal == [1.0, 0.0, 0.0] {
                r.surface_flags = SURF_SLICK;
            } else if r.fraction < 1.0 && r.normal == [-1.0, 0.0, 0.0] {
                r.surface_flags = SURF_NOIMPACT;
            }
            r
        };
        let mut portals = Portals::default();
        portals.throw(Vec3::ZERO, Vec3::new(-2000.0, 0.0, 0.0), false, &p);
        for _ in 0..30 {
            portals.update(0.01, &p, &t, &t, &|_| 0, &[]);
        }
        // Bounced back along +X.
        assert!(portals.balls()[0].velocity.x > 0.0);
        assert_eq!(portals.take_sounds().iter().map(|s| s.0).collect::<Vec<_>>(), ["porto/bounce.wav"]);
        for _ in 0..60 {
            portals.update(0.01, &p, &t, &t, &|_| 0, &[]);
        }
        assert!(portals.balls().is_empty() && portals.way_in.is_none());
        assert_eq!(portals.take_sounds().iter().map(|s| s.0).collect::<Vec<_>>(), ["porto/unsupported.wav"]);
    }

    #[test]
    fn a_blue_ball_that_cannot_open_a_portal_closes_both() {
        let c = room();
        let p = Params::default();
        let t = tracer(&c);
        let mut portals = Portals::default();
        portals.throw(Vec3::ZERO, Vec3::new(-2000.0, 0.0, 0.0), false, &p);
        run(&mut portals, &c, 0.5, &[]);
        assert!(portals.way_in.is_some());
        // Into a corner: no free cube in front of it.
        portals.throw(Vec3::ZERO, Vec3::new(2000.0, 2000.0, 2000.0), true, &p);
        for _ in 0..100 {
            portals.update(0.01, &p, &t, &t, &|_| 0, &[]);
        }
        assert!(portals.way_in.is_none() && portals.way_out.is_none());
        assert_eq!(portals.take_messages(), ["In-portal created"]);
    }

    #[test]
    fn a_ball_on_a_standing_player_opens_the_portal_under_them() {
        let c = room();
        let p = Params::default();
        let mut portals = Portals::default();
        let feet = Vec3::new(-200.0, 0.0, -512.0);
        let standing = Body {
            target: Target::Figure(0),
            mins: feet + Vec3::new(-16.0, -16.0, 0.0),
            maxs: feet + Vec3::new(16.0, 16.0, 69.0),
            center: feet + Vec3::new(0.0, 0.0, 34.5),
            corpse: false,
            armored: false,
            burning: false,
        };
        portals.throw(Vec3::new(0.0, 0.0, -480.0), Vec3::new(-2000.0, 0.0, 0.0), false, &p);
        run(&mut portals, &c, 0.2, &[standing]);
        let way_in = portals.way_in.expect("a portal");
        assert!(close(way_in.origin, feet, 0.1), "{}", way_in.origin);
        // On the floor, facing up.
        let (n, _, _) = angle_vectors(Vec3::new(-way_in.angles.x, way_in.angles.y, way_in.angles.z));
        assert!(close(n, Vec3::Z, 1e-4), "{n}");
        // The same player in the air: the ball bounces back.
        let mut flying = standing;
        flying.mins.z += 100.0;
        flying.maxs.z += 100.0;
        let mut portals = Portals::default();
        portals.throw(Vec3::new(0.0, 0.0, -380.0), Vec3::new(-2000.0, 0.0, 0.0), false, &p);
        run(&mut portals, &c, 0.15, &[flying]);
        assert!(portals.way_in.is_none());
        assert!(portals.balls()[0].velocity.x > 0.0);
    }

    #[test]
    #[ignore = "needs the game data in ~/Rexuiz/data"]
    fn portals_open_on_the_floors_of_a_real_map_and_the_sky_takes_none() {
        use rexuiz_assets::{Map, ShaderLibrary, Vfs};
        let mut vfs = Vfs::new();
        for dir in rexuiz_assets::default_game_dirs() {
            vfs.mount_game_dir(&dir).unwrap();
        }
        // `accident` by default, `PORTO_MAP=...` for another.
        let map_name = std::env::var("PORTO_MAP").unwrap_or_else(|_| "accident".into());
        if vfs.read(&format!("maps/{map_name}.bsp")).is_none() {
            vfs.mount_cached_map(&rexuiz_assets::default_game_dirs(), &map_name);
        }
        let map = Map::load(&vfs, &ShaderLibrary::load(&vfs), &map_name).unwrap();
        let movers = crate::movers::Movers::new(&map);
        let c = &map.collision;
        let all = |s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3, mask: i32| movers.trace_mask(c, s, e, mins, maxs, mask);
        let world = |s: Vec3, e: Vec3, mins: Vec3, maxs: Vec3, mask: i32| c.trace(s.into(), e.into(), mins.into(), maxs.into(), mask);
        let contents = |p: Vec3| c.point_contents(p.into());
        let spawns: Vec<Vec3> = map
            .entities
            .iter()
            .filter(|e| e.classname().starts_with("info_player_"))
            .filter_map(|e| e.vec3("origin"))
            .map(Vec3::from)
            .collect();
        assert!(spawns.len() >= 2);
        // The sky stops balls (`NOIMPACT`), seen from some spawn point.
        let sky = spawns.iter().any(|&s| {
            let t = all(s, s + Vec3::Z * 65536.0, Vec3::ZERO, Vec3::ZERO, BALL_MASK);
            t.fraction < 1.0 && t.surface_flags & SURF_NOIMPACT != 0
        });
        println!("{map_name}: sky above a spawn point: {sky}");
        // A red ball down at one spawn, a blue one at another. Some spawn
        // points are too cramped for the room `portal_find_save_origin`
        // wants (rodez_rex's all are), as in the game: only some pairs
        // need to connect.
        let p = Params::default();
        let mut opened = 0;
        for pair in spawns.windows(2) {
            let mut portals = Portals::default();
            portals.throw(pair[0], Vec3::new(0.0, 0.0, -2000.0), false, &p);
            portals.throw(pair[1], Vec3::new(0.0, 0.0, -2000.0), true, &p);
            for _ in 0..100 {
                portals.update(0.01, &p, &all, &world, &contents, &[]);
            }
            if portals.way_in.is_some_and(|w| w.look == Look::In) && portals.way_out.is_some_and(|w| w.look == Look::Out) {
                opened += 1;
            }
        }
        println!("{map_name}: {opened} of {} spawn pairs opened connected portals", spawns.len() - 1);
        assert!(opened > 0);
    }
}
