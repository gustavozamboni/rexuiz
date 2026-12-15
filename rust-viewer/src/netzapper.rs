//! The zapper's beams and shields a server sends as client QuakeC
//! entities (`NET_CSQC_ZAPPER` and `NET_CSQC_ZAPPER_SHIELD`), kept and
//! drawn as Rexuiz's client does (`client/zapper.qc`).
//!
//! `zapper_read` keeps, by send flag: 1, the shooter's entity (or with 16
//! a team) and the flight sound; 2, where the beam leaves (the entity's
//! `enemy`); 4, where it ends (the entity's origin); 8, akimbo; 32, the
//! weapon's shot origin, relative to the view. Both ends slide over a
//! server tick (`interpolate_note`, `interpolate_do`); flag 64 notes twice,
//! which does not slide (a teleport).
//!
//! `zapper_draw` draws the beam from the shooter's view in first person
//! (8 units wide; from the shot origin, as long as the beam), else between
//! the two ends (12 wide); `zapper_draw_shield` a 30 units long stub in
//! front of the view, or between the ends, 12 wide at half the colour.
//!
//! Not ported: the team colours in team games (every beam takes the
//! default team, blue, as in a game without teams; a team the server
//! sends with flag 16 is kept), warp zones, the dynamic light (commented
//! out in the client too).

use crate::csqc::{Entity, Value};
use glam::Vec3;
use std::collections::BTreeMap;

/// `NET_CSQC_ZAPPER_SHIELD` and `NET_CSQC_ZAPPER`.
pub const SHIELD_KIND: i32 = 28;
pub const BEAM_KIND: i32 = 29;
/// `VM_STAT_MOVEVARS_TICRATE`, `_TIMESCALE`.
const STAT_TICRATE: usize = 240;
const STAT_TIMESCALE: usize = 241;

/// One end of a beam, sliding between its last two places.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Sliding {
    /// `iorigin1`, `iorigin2`, `itime1`, `itime2`.
    from: Vec3,
    to: Vec3,
    t1: f64,
    t2: f64,
}

impl Sliding {
    /// `interpolate_note` at `time`, the tick read at `prev`: a jump of
    /// more than 1000 units, or a note 0.2 s or more after the last, does
    /// not slide.
    fn note(&mut self, origin: Vec3, prev: f64, time: f64) {
        let dt = time - self.t2;
        self.from = self.to;
        self.to = origin;
        if (self.to - self.from).length() > 1000.0 || dt >= 0.2 {
            self.t1 = time;
            self.t2 = time;
        } else {
            self.t1 = prev;
            self.t2 = time;
        }
    }

    /// `interpolate_do` at `time`.
    fn at(&self, time: f64) -> Vec3 {
        if self.t1 == self.t2 {
            return self.to;
        }
        let f = ((time - self.t1) / (self.t2 - self.t1)).clamp(0.0, 1.0) as f32;
        self.from.lerp(self.to, f)
    }
}

/// One beam or shield.
#[derive(Debug, Clone, PartialEq)]
pub struct Zapper {
    pub shield: bool,
    /// The shooter's entity (slot + 1), 0 when the server gave a team.
    pub sv_entnum: u32,
    /// `self.team`: a `COLOR_TEAM*` number, 0 without teams.
    pub team: i32,
    start: Sliding,
    end: Sliding,
    pub akimbo: bool,
    /// The weapon's shot origin: forward, right, up of the view.
    pub shot_origin: Vec3,
    /// The flight sound was started.
    pub sounding: bool,
}

/// The beams by client QuakeC entity number, and those removed whose
/// sound must stop.
#[derive(Debug, Default)]
pub struct Zappers {
    pub list: BTreeMap<u32, Zapper>,
    pub removed: Vec<u32>,
}

fn vector(e: &Entity, name: &str) -> Option<Vec3> {
    match e.get(name)? {
        Value::Vector(v) => Some(Vec3::from(*v)),
        _ => None,
    }
}

fn int(e: &Entity, name: &str) -> Option<i32> {
    match e.get(name)? {
        Value::Int(n) => Some(*n),
        Value::Float(f) => Some(*f as i32),
        _ => None,
    }
}

impl Zappers {
    /// `zapper_read` for `number`'s update `e`, read at `now` (seconds of
    /// the client clock); `stats` give the server tick, as entities are
    /// read at the next tick's time. Other entity types are ignored.
    pub fn absorb(&mut self, number: u32, new: bool, e: &Entity, now: f64, stats: &[i32]) {
        if e.kind != SHIELD_KIND && e.kind != BEAM_KIND {
            return;
        }
        let stat = |n: usize| stats.get(n).map_or(0.0, |&v| f32::from_bits(v as u32));
        let time = now + f64::from(stat(STAT_TICRATE) * stat(STAT_TIMESCALE));
        let sf = int(e, "sendflags").unwrap_or(0);
        if new {
            self.list.remove(&number);
        }
        let z = self.list.entry(number).or_insert_with(|| Zapper {
            shield: e.kind == SHIELD_KIND,
            sv_entnum: 0,
            team: 0,
            start: Sliding::default(),
            end: Sliding::default(),
            akimbo: false,
            shot_origin: Vec3::ZERO,
            sounding: false,
        });
        if sf & 1 != 0 {
            z.shield = e.kind == SHIELD_KIND;
            if sf & 16 != 0 {
                z.sv_entnum = 0;
                z.team = int(e, "team").unwrap_or(0);
            } else {
                z.sv_entnum = int(e, "sv_entnum").unwrap_or(0) as u32;
                z.team = 0;
            }
            // A new beam restarts its sound.
            z.sounding = false;
        }
        let notes = if sf & 64 != 0 { 2 } else { 1 };
        if let Some(o) = vector(e, "enemy.origin").filter(|_| sf & 2 != 0) {
            for _ in 0..notes {
                z.start.note(o, now, time);
            }
        }
        if let Some(o) = vector(e, "origin").filter(|_| sf & 4 != 0) {
            for _ in 0..notes {
                z.end.note(o, now, time);
            }
        }
        z.akimbo = sf & 8 != 0;
        if let Some(o) = vector(e, "zapper_shotorg").filter(|_| sf & 32 != 0) {
            z.shot_origin = o;
        }
    }

    /// `CSQC_Ent_Remove`: forget `number`, and stop its sound.
    pub fn remove(&mut self, number: u32) {
        if self.list.remove(&number).is_some() {
            self.removed.push(number);
        }
    }
}

/// The view a beam is drawn for.
#[derive(Debug, Clone, Copy)]
pub struct View {
    pub origin: Vec3,
    pub forward: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    /// The entity seen from (`view_spectatee_status`, else your own).
    pub entity: u32,
    /// `chase_active`.
    pub third_person: bool,
}

/// What `zapper_draw` or `zapper_draw_shield` draws at `time`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drawn {
    /// The beam's pieces: the first-person stub from the eyes' plane to
    /// the barrel, if any, then the beam.
    pub stub: Option<(Vec3, Vec3)>,
    pub start: Vec3,
    pub end: Vec3,
    /// Units wide.
    pub width: f32,
    /// `zapper_beam_rgb`, halved for a shield.
    pub rgb: Vec3,
    /// The impact particles' direction (`RM_ZAPPER` at the end): along the
    /// beam for a beam, none for a shield.
    pub impact_velocity: Vec3,
    /// The muzzle flash's (`RM_ZAPPER_MUZZLEFLASH` at the start).
    pub muzzle_velocity: Vec3,
}

/// `zapper_beam_rgb`: by team, the default (and team 2) blue-white.
pub fn beam_rgb(team: i32) -> Vec3 {
    match team {
        5 => Vec3::new(5.0, 1.0, 0.5),
        13 => Vec3::new(4.0, 2.5, 0.5),
        10 => Vec3::new(5.0, 0.7, 3.0),
        _ => Vec3::new(0.5, 1.0, 5.0),
    }
}

/// `team_index_def(team, 2)`: the effect suffix of a team, `_TEAM1`..4.
pub fn team_index(team: i32) -> i32 {
    match team {
        5 => 1,
        14 => 2,
        13 => 3,
        10 => 4,
        _ => 2,
    }
}

impl Zapper {
    /// The beam seen from `view` at `time`.
    pub fn drawn(&self, view: &View, time: f64) -> Drawn {
        let own = self.sv_entnum == view.entity && view.entity != 0 && !view.third_person;
        let o = self.shot_origin;
        let rgb = beam_rgb(self.team);
        let at_view = |x: f32| view.origin + view.forward * x + view.right * o.y + view.up * o.z;
        if self.shield {
            let (start, end) = if own {
                let start = at_view(o.x - 1.0);
                (start, start + view.forward * 30.0)
            } else {
                (self.start.at(time), self.end.at(time))
            };
            return Drawn { stub: None, start, end, width: 12.0, rgb: rgb * 0.5, impact_velocity: Vec3::ZERO, muzzle_velocity: end - start };
        }
        if own {
            let start = at_view(o.x);
            let length = (start - self.end.at(time)).length();
            let end = if self.akimbo { start + view.forward * length } else { view.origin + view.forward * length };
            let v = (end - start).normalize_or_zero();
            return Drawn { stub: Some((start - view.forward * o.x, start)), start, end, width: 8.0, rgb, impact_velocity: v, muzzle_velocity: Vec3::ZERO };
        }
        let (start, end) = (self.start.at(time), self.end.at(time));
        let v = (end - start).normalize_or_zero();
        Drawn { stub: None, start, end, width: 12.0, rgb, impact_velocity: v, muzzle_velocity: Vec3::ZERO }
    }
}

/// `zapper_lightning_arc_draw`'s texture: by team, green without one.
pub fn arc_texture(team: i32) -> &'static str {
    match team {
        5 => "particles/hook_red",
        14 => "particles/hook_blue",
        13 => "particles/hook_yellow",
        10 => "particles/hook_pink",
        _ => "particles/hook_green",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::csqc::Value;

    fn update(kind: i32, fields: &[(&'static str, Value)]) -> Entity {
        Entity { kind, fields: fields.iter().map(|(n, v)| (n.to_string(), v.clone())).collect() }
    }

    fn view(entity: u32) -> View {
        View { origin: Vec3::new(0.0, 0.0, 50.0), forward: Vec3::X, right: Vec3::NEG_Y, up: Vec3::Z, entity, third_person: false }
    }

    #[test]
    fn beams_run_between_their_ends_or_from_your_gun() {
        let mut z = Zappers::default();
        let e = update(
            BEAM_KIND,
            &[
                ("sendflags", Value::Int(1 | 2 | 4 | 32)),
                ("sv_entnum", Value::Int(3)),
                ("enemy.origin", Value::Vector([0.0, 0.0, 40.0])),
                ("origin", Value::Vector([300.0, 0.0, 40.0])),
                ("zapper_shotorg", Value::Vector([20.0, 5.0, -4.0])),
            ],
        );
        z.absorb(600, true, &e, 1.0, &[]);
        let beam = &z.list[&600];
        assert!(!beam.shield);
        // Someone else's: between the ends, 12 wide, blue-white.
        let d = beam.drawn(&view(1), 1.0);
        assert_eq!((d.start, d.end, d.width, d.rgb, d.stub), (Vec3::new(0.0, 0.0, 40.0), Vec3::new(300.0, 0.0, 40.0), 12.0, Vec3::new(0.5, 1.0, 5.0), None));
        // Yours: from the gun, as long as the beam, along the view.
        let d = beam.drawn(&view(3), 1.0);
        assert_eq!(d.start, Vec3::new(20.0, -5.0, 46.0));
        assert_eq!(d.width, 8.0);
        assert_eq!(d.stub, Some((Vec3::new(0.0, -5.0, 46.0), d.start)));
        assert!((d.end - Vec3::new((d.start - Vec3::new(300.0, 0.0, 40.0)).length(), 0.0, 50.0)).length() < 1e-3);
        // Removed: gone, its sound to stop.
        z.remove(600);
        assert_eq!((z.list.len(), z.removed.clone()), (0, vec![600]));
    }

    #[test]
    fn ends_slide_over_a_tick_but_not_through_a_teleport() {
        let mut s = Sliding::default();
        s.note(Vec3::ZERO, 0.0, 0.05);
        s.note(Vec3::new(10.0, 0.0, 0.0), 0.1, 0.15);
        assert_eq!(s.at(0.125), Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(s.at(1.0), Vec3::new(10.0, 0.0, 0.0));
        s.note(Vec3::new(2000.0, 0.0, 0.0), 0.2, 0.25);
        assert_eq!(s.at(0.2), Vec3::new(2000.0, 0.0, 0.0));
    }

    #[test]
    fn shields_are_half_as_bright_and_teams_keep_their_colour() {
        let mut z = Zappers::default();
        let e = update(SHIELD_KIND, &[("sendflags", Value::Int(1 | 16 | 2 | 4)), ("team", Value::Int(5)), ("enemy.origin", Value::Vector([0.0; 3])), ("origin", Value::Vector([30.0, 0.0, 0.0]))]);
        z.absorb(7, true, &e, 0.0, &[]);
        let d = z.list[&7].drawn(&view(1), 0.0);
        assert_eq!((d.rgb, d.width), (Vec3::new(2.5, 0.5, 0.25), 12.0));
        assert_eq!((team_index(5), team_index(0), arc_texture(0)), (1, 2, "particles/hook_green"));
    }
}
