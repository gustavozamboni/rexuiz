//! Rexuiz's waypoint sprites (`client/marker.qc`): the markers the
//! server sends as `NET_CSQC_WAYPOINT` entities (flags and their
//! carriers, bases, keys, control points, "help me" and "danger" pings,
//! race checkpoints...), drawn over the view as pictures that keep to the
//! screen's edge, pointing, when their place is out of view.
//!
//! [`Markers::absorb`] keeps them from their updates (`marker_read`);
//! [`draw`] lists their pictures in console coordinates
//! (`marker_draw`), with the game's cvars in [`Settings`]. Not ported:
//! the smoothing of a moving marker between its updates
//! (`interpolate_do`; it stands where it was last sent) and the radar
//! icons and pings (`radar_icon`, the team radar is not drawn).

use crate::hud::{FILL, Pic, Region};
use glam::{Vec2, Vec3};
use std::collections::HashMap;

/// `MARKER_SIZE` and `MARKER_HOTSPOT`: a sprite's size and the point
/// that sits on its place (the bottom middle, where its arrow points),
/// before scaling.
const SIZE: Vec2 = Vec2::new(288.0, 36.0);
const HOTSPOT: Vec2 = Vec2::new(144.0, 36.0);
/// `MARKER_HEALTHBAR_*`: the health bar under a sprite.
const BAR_WIDTH: f32 = 144.0;
const BAR_HEIGHT: f32 = 9.0;
const BAR_MARGIN: f32 = 6.0;
const BAR_BORDER: f32 = 2.0;
const BAR_BORDER_ALPHA: f32 = 1.0;
const BAR_HEALTH_ALPHA: f32 = 0.5;
/// `TEAM_COLOR_SPECTATOR`: [`View::team`] for a spectator.
pub const SPECTATOR: i32 = 1337;

/// One marker, as `marker_read` keeps it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Marker {
    pub origin: Vec3,
    /// The team the second picture is for (0: none).
    pub team: i32,
    /// `netname`, `netname2`, `netname3`: the pictures (or texts, when a
    /// text colour is set) for the enemies, the team and the spectators.
    pub names: [String; 3],
    /// Fading out over `lifetime` seconds until `fadetime` (0: never).
    pub lifetime: f32,
    pub fadetime: f32,
    /// Units beyond which it fades out (0: the map's size).
    pub max_distance: f32,
    /// 1: a fixed waypoint (`cl_hidewaypoints` hides it), 2: radar only.
    pub hide_flags: i32,
    /// The team radar's icon (`gfx/teamradar_icon_N`, 0 none).
    pub radar_icon: i32,
    pub radar_color: Vec3,
    /// `text_color1` to `3`: all black for pictures.
    pub text_colors: [Vec3; 3],
    /// 0 to 1, or -1 for no health bar.
    pub health: f32,
    /// A building bar: start and end server times and the health it
    /// started from.
    pub build: Option<(f32, f32, f32)>,
    /// When the client first had it (its frames' clock).
    pub spawn_time: f32,
}

impl Marker {
    /// Its fading at server time `time` over its `lifetime`, to the power
    /// `exponent` (`g_waypointsprite_timealphaexponent`): 1 when it lasts.
    pub fn time_alpha(&self, time: f32, exponent: f32) -> f32 {
        if self.lifetime != 0.0 { ((self.fadetime - time) / self.lifetime).clamp(0.0, 1.0).powf(exponent) } else { 1.0 }
    }
}

/// The markers by entity number.
#[derive(Debug, Clone, Default)]
pub struct Markers(pub HashMap<u32, Marker>);

impl Markers {
    /// `marker_read` for entity `number` (`new` when the client did not
    /// have it) at server time `time`.
    pub fn absorb(&mut self, number: u32, new: bool, e: &crate::csqc::Entity, time: f32) {
        use crate::csqc::Value;
        let m = self.0.entry(number).or_default();
        if new {
            *m = Marker { spawn_time: time, health: -1.0, ..Marker::default() };
        }
        let int = |name: &str| match e.get(name) {
            Some(Value::Int(n)) => Some(*n),
            _ => None,
        };
        let float = |name: &str| match e.get(name) {
            Some(Value::Float(f)) => Some(*f),
            Some(Value::Int(n)) => Some(*n as f32),
            _ => None,
        };
        let flags = int("sendflags").unwrap_or(0);
        if flags & 0x80 != 0 {
            let t = int("health").unwrap_or(0);
            if t < 192 {
                m.health = t as f32 / 191.0;
                m.build = None;
            } else {
                let t = (t - 192) * 256 + int("build_time_low").unwrap_or(0);
                let start = if m.build.is_some() { m.health.clamp(0.0, 1.0) } else { 0.0 };
                m.build = Some((time, time + t as f32 / 32.0, start));
            }
        } else {
            m.health = -1.0;
            m.build = None;
        }
        if let Some(Value::Vector(o)) = e.get("origin") {
            m.origin = Vec3::from(*o);
        }
        if let Some(t) = int("team") {
            m.team = t;
        }
        for (i, name) in ["netname", "netname2", "netname3"].iter().enumerate() {
            if let Some(Value::Text(t)) = e.get(name) {
                m.names[i] = t.clone();
            }
        }
        if flags & 16 != 0 {
            m.lifetime = float("lifetime").unwrap_or(0.0);
            m.fadetime = float("fadetime").unwrap_or(0.0);
            m.max_distance = float("maxdistance").unwrap_or(0.0);
            m.hide_flags = int("hideflags").unwrap_or(0);
        }
        if flags & 32 != 0 {
            // `net_read_color`: a byte per component, `x / 255`.
            m.radar_icon = int("radar_icon").unwrap_or(0) & 0x7f;
            let color = |name: &str| Vec3::from_array(std::array::from_fn(|i| int(&format!("{name}[{i}]")).unwrap_or(0) as f32 / 255.0));
            m.radar_color = color("radar_color");
            m.text_colors = [color("text_color1"), color("text_color2"), color("text_color3")];
        }
    }

    pub fn remove(&mut self, number: u32) {
        self.0.remove(&number);
    }
}

/// The game's cvars the markers follow (`marker_init`, `marker_draw`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// `cl_hidewaypoints`: 1 hides the fixed ones, 2 all.
    pub hide: f32,
    /// `g_waypointsprite_scale` (0 counts as 1).
    pub scale: f32,
    /// `sbar_alpha_fg` times `g_waypointsprite_alpha`.
    pub alpha: f32,
    pub norm_distance: f32,
    pub min_alpha: f32,
    pub distance_alpha_exponent: f32,
    pub time_alpha_exponent: f32,
    pub edge_fade_alpha: f32,
    pub edge_fade_scale: f32,
    pub edge_fade_distance: f32,
    pub crosshair_fade_alpha: f32,
    pub crosshair_fade_scale: f32,
    pub crosshair_fade_distance: f32,
    pub distance_fade_alpha: f32,
    pub distance_fade_scale: f32,
    pub distance_fade_multiplier: f32,
}

impl Settings {
    /// From cvar `cvar`'s number, with `fallback` for cvars the game
    /// leaves unset.
    pub fn from_cvars(cvar: &dyn Fn(&str, f32) -> f32) -> Self {
        // `CVAR_OR(name, 1)`: 0 means 1.
        let or_one = |name: &str| Some(cvar(name, 1.0)).filter(|v| *v != 0.0).unwrap_or(1.0);
        Self {
            hide: cvar("cl_hidewaypoints", 0.0),
            scale: or_one("g_waypointsprite_scale"),
            alpha: cvar("sbar_alpha_fg", 1.0) * cvar("g_waypointsprite_alpha", 1.0),
            norm_distance: cvar("g_waypointsprite_normdistance", 512.0),
            min_alpha: cvar("g_waypointsprite_minalpha", 0.4),
            distance_alpha_exponent: cvar("g_waypointsprite_distancealphaexponent", 2.0),
            time_alpha_exponent: cvar("g_waypointsprite_timealphaexponent", 1.0),
            edge_fade_alpha: or_one("g_waypointsprite_edgefadealpha"),
            edge_fade_scale: or_one("g_waypointsprite_edgefadescale"),
            edge_fade_distance: cvar("g_waypointsprite_edgefadedistance", 50.0),
            crosshair_fade_alpha: or_one("g_waypointsprite_crosshairfadealpha"),
            crosshair_fade_scale: or_one("g_waypointsprite_crosshairfadescale"),
            crosshair_fade_distance: cvar("g_waypointsprite_crosshairfadedistance", 150.0),
            distance_fade_alpha: or_one("g_waypointsprite_distancefadealpha"),
            distance_fade_scale: or_one("g_waypointsprite_distancefadescale"),
            distance_fade_multiplier: or_one("g_waypointsprite_distancefadedistancemultiplier"),
        }
    }
}

/// What the markers are drawn for.
pub struct View<'a> {
    /// A point's console coordinates and depth (negative behind the eye):
    /// `view_project_3d_to_2d`.
    pub project: &'a dyn Fn(Vec3) -> Vec3,
    pub eye: Vec3,
    pub width: f32,
    pub height: f32,
    /// Console units per screen pixel (`vidscale`): sprites keep their
    /// size in pixels.
    pub vidscale: f32,
    /// The map's diagonal (`vlen(world_max - world_min)`; 1000 unknown).
    pub map_size: f32,
    /// Server time, seconds.
    pub time: f32,
    /// `team_my`: the team viewed ([`SPECTATOR`] for a spectator, 0
    /// without teams), and `team_teams`, the number of teams.
    pub team: i32,
    pub teams: i32,
    /// The animated sprites' frame counts (`/spriteframes/NAME`): 0 for a
    /// single picture.
    pub frames: &'a dyn Fn(&str) -> u32,
}

/// `marker_draw` for every marker: their pictures, texts and health bars.
pub fn draw(markers: &Markers, s: &Settings, v: &View) -> Vec<Pic> {
    let mut pics = Vec::new();
    // Older entities first, as the engine walks them.
    let mut list: Vec<(&u32, &Marker)> = markers.0.iter().collect();
    list.sort_by_key(|(n, _)| **n);
    for (_, m) in list {
        draw_one(m, s, v, &mut pics);
    }
    pics
}

/// The picture or text a marker shows the team `v.team`, its colour, and
/// whether it is a text.
fn choice<'a>(m: &'a Marker, v: &View) -> (&'a str, Vec3, bool) {
    let text = m.text_colors[0] != Vec3::ZERO;
    let pick = |i: usize| (m.names[i].as_str(), m.text_colors[i]);
    let (name, color) = if m.team == 0 {
        pick(0)
    } else if v.team == SPECTATOR {
        pick(2)
    } else if m.team == v.team || v.teams == 1 {
        if text && !m.names[2].is_empty() { pick(2) } else { pick(1) }
    } else if text && !m.names[2].is_empty() {
        pick(2)
    } else {
        pick(0)
    };
    (name, color, text)
}

fn draw_one(m: &Marker, s: &Settings, v: &View, pics: &mut Vec<Pic>) {
    let mut alpha = m.time_alpha(v.time, s.time_alpha_exponent);
    if m.hide_flags & 2 != 0 || s.hide >= 2.0 || (m.hide_flags & 1 != 0 && s.hide != 0.0) {
        return;
    }
    let dist = (m.origin - v.eye).length();
    let fade_distance = if v.map_size > 0.0 { v.map_size } else { 1000.0 };
    alpha *= s.alpha;
    if m.max_distance > s.norm_distance {
        alpha *= ((m.max_distance - dist) / (m.max_distance - s.norm_distance)).clamp(0.0, 1.0).powf(s.distance_alpha_exponent);
    } else if m.max_distance > 0.0 {
        alpha *= ((fade_distance - dist) / (fade_distance - s.norm_distance)).clamp(0.0, 1.0).powf(s.distance_alpha_exponent) * (1.0 - s.min_alpha) + s.min_alpha;
    }
    if alpha <= 0.0 {
        return;
    }
    let (mut o, rot) = place((v.project)(m.origin), v.width, v.height);
    let (name, color, text) = choice(m, v);
    if name.is_empty() {
        return;
    }
    let distance_fade = fade_distance * s.distance_fade_multiplier;
    let edge = o.y.min(o.x).min(v.width - o.x).min(v.height - o.y);
    let crosshair = (o - Vec2::new(v.width, v.height) / 2.0).length();
    let mut t = s.scale * v.vidscale;
    let near = (dist / distance_fade).clamp(0.0, 1.0);
    alpha *= 1.0 - (1.0 - s.distance_fade_alpha) * near;
    t *= 1.0 - (1.0 - s.distance_fade_scale) * near;
    if edge < s.edge_fade_distance {
        let k = 1.0 - (edge / s.edge_fade_distance).clamp(0.0, 1.0);
        alpha *= 1.0 - (1.0 - s.edge_fade_alpha) * k;
        t *= 1.0 - (1.0 - s.edge_fade_scale) * k;
    }
    if crosshair < s.crosshair_fade_distance {
        let k = 1.0 - (crosshair / s.crosshair_fade_distance).clamp(0.0, 1.0);
        alpha *= 1.0 - (1.0 - s.crosshair_fade_alpha) * k;
        t *= 1.0 - (1.0 - s.crosshair_fade_scale) * k;
    }
    let mut text_top = 0.0;
    if text {
        // A name in the big font, kept 10 units in from the edges, and
        // over it the team's line when it says something else.
        let size = 30.0 * t;
        let w = crate::infobar::text_width(name, size);
        let at = Vec2::new((o.x - w / 2.0).clamp(10.0, v.width - w - 10.0), (o.y - 20.0).clamp(10.0, v.height - size - 10.0));
        text_top = at.y;
        crate::infobar::glyphs(pics, at, name, size, color, alpha);
        let top = if m.team == 0 { "" } else if m.team == v.team { &m.names[1] } else { &m.names[0] };
        if !top.is_empty() && top != name {
            let size = size + 2.0 * (v.time * 3.0).sin();
            let w = crate::infobar::text_width(top, size);
            let y = (at.y - size * 1.5).clamp(10.0 + size * 1.5, v.height - size * 3.0 - 10.0);
            let x = (o.x - w * 0.5).clamp(10.0, v.width - w - 10.0);
            let c = if m.team == v.team { m.text_colors[1] } else { m.text_colors[0] };
            crate::infobar::glyphs(pics, Vec2::new(x, y), top, size, c, alpha);
        }
    } else {
        let frames = (v.frames)(name);
        let picture = if frames == 0 {
            format!("models/sprites/{name}")
        } else {
            let frame = ((v.time - m.spawn_time).max(0.0) * 2.0).floor() as u32 % frames;
            format!("models/sprites/{name}_frame{frame}")
        };
        pics.push(turned(&picture, o, SIZE * t, HOTSPOT * t, rot, Vec3::ONE, alpha));
    }
    let health = match m.build {
        Some((start, end, from)) if v.time < end + 0.25 => {
            if v.time < start {
                from
            } else if v.time < end {
                (v.time - start) / (end - start) * (1.0 - from) + from
            } else {
                1.0
            }
        }
        Some(_) => -1.0,
        None => m.health,
    };
    if health >= 0.0 {
        let align = if m.build.is_some() { 0.5 } else { 0.0 };
        let mut rot = rot;
        if text {
            let (w, h) = (BAR_WIDTH * t, BAR_HEIGHT * t);
            rot = 0;
            o = Vec2::new(o.x.clamp(10.0 + w * 0.5, v.width - w * 0.5 - 10.0), (text_top + h * 5.0).clamp(10.0 + h * 0.5, v.height - h * 0.5));
        }
        health_bar(pics, o, rot, health, t, align, m.radar_color, alpha);
    }
}

/// Where a marker shows: its projection `p` (console coordinates, depth
/// in z), or, out of view, the point of the screen's edge towards it,
/// with the quarter turns that point its arrow there (0 bottom, 1 left,
/// 2 top, 3 right).
fn place(p: Vec3, width: f32, height: f32) -> (Vec2, u8) {
    if p.z >= 0.0 && p.x >= 0.0 && p.y >= 0.0 && p.x <= width && p.y <= height {
        return (p.truncate(), 0);
    }
    let centre = Vec2::new(width, height) / 2.0;
    let mut d = p.truncate() - centre;
    let (f1, f2) = (d.x / width, d.y / height);
    let rot;
    if f1.abs() > f2.abs() {
        if p.z * f1 > 0.0 {
            d *= 0.5 / f1;
            rot = 3;
        } else {
            d *= -0.5 / f1;
            rot = 1;
        }
    } else if p.z * f2 > 0.0 {
        d *= 0.5 / f2;
        rot = 0;
    } else {
        d *= -0.5 / f2;
        rot = 2;
    }
    (d + centre, rot)
}

/// Turn `v` by `quarters` quarter turns, clockwise on the screen (y
/// down), as `draw_picture_rotate` turns.
fn turn(v: Vec2, quarters: u8) -> Vec2 {
    match quarters % 4 {
        0 => v,
        1 => Vec2::new(-v.y, v.x),
        2 => -v,
        _ => Vec2::new(v.y, -v.x),
    }
}

/// `draw_picture_rotate` by quarter turns: `name` of `size`, its
/// `hotspot` at `at`, turned `quarters` times.
fn turned(name: &str, at: Vec2, size: Vec2, hotspot: Vec2, quarters: u8, color: Vec3, alpha: f32) -> Pic {
    let a = turn(-hotspot, quarters);
    let b = turn(size - hotspot, quarters);
    let (lo, hi) = (a.min(b), a.max(b));
    Pic { name: name.into(), pos: at + lo, size: hi - lo, color, alpha, additive: false, region: Region::Turned(quarters % 4) }
}

/// `marker_healthbar_draw`: the frame and the health filled from the
/// left (`align` 0) or the middle (0.5, a building), under the sprite
/// of scale `t` at `at`, turned as it is.
#[allow(clippy::too_many_arguments)]
fn health_bar(pics: &mut Vec<Pic>, at: Vec2, quarters: u8, health: f32, t: f32, align: f32, color: Vec3, alpha: f32) {
    let (size, hotspot) = (SIZE * t, HOTSPOT * t);
    let (width, height, margin, border) = (BAR_WIDTH * t, BAR_HEIGHT * t, BAR_MARGIN * t, BAR_BORDER * t);
    let outer = width + 2.0 * border;
    // In the sprite's own frame: x right, y down, from its hotspot; the
    // bar sits over the sprite's top.
    let o = -hotspot - Vec2::Y * (margin + border + height) + Vec2::X * (size.x - outer) * 0.5;
    let rect = |pos: Vec2, extent: Vec2, a: f32| {
        let (p, q) = (turn(pos, quarters), turn(pos + extent, quarters));
        Pic { name: FILL.into(), pos: at + p.min(q), size: (p - q).abs(), color, alpha: a, additive: false, region: Region::Whole }
    };
    let a = alpha * BAR_BORDER_ALPHA;
    pics.push(rect(o - Vec2::Y * border, Vec2::new(outer, border), a));
    pics.push(rect(o + Vec2::Y * height, Vec2::new(outer, border), a));
    pics.push(rect(o, Vec2::new(border, height), a));
    pics.push(rect(o + Vec2::X * (outer - border), Vec2::new(border, height), a));
    let fill = o + Vec2::X * (border + align * (1.0 - health) * width);
    pics.push(rect(fill, Vec2::new(width * health, height), alpha * BAR_HEALTH_ALPHA));
}

/// The frame counts of the animated sprites from the pictures `names`
/// (`models/sprites/NAME_frameN`, without extension): N + 1 at most, by
/// NAME (`marker_init`).
pub fn frame_counts<'a>(names: impl IntoIterator<Item = &'a str>) -> HashMap<String, u32> {
    let mut out: HashMap<String, u32> = HashMap::new();
    for n in names {
        let Some(rest) = n.strip_prefix("models/sprites/") else { continue };
        let Some((name, frame)) = rest.rsplit_once("_frame") else { continue };
        let Ok(frame) = frame.parse::<u32>() else { continue };
        let e = out.entry(name.to_string()).or_default();
        *e = (*e).max(frame + 1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::csqc::{Entity, Value};

    fn entity(fields: &[(&str, Value)]) -> Entity {
        Entity { kind: 9, fields: fields.iter().map(|(n, v)| (n.to_string(), v.clone())).collect() }
    }

    #[test]
    fn updates_keep_what_they_do_not_send() {
        let mut m = Markers::default();
        let color = |name: &str, c: [i32; 3]| (0..3).map(move |i| (format!("{name}[{i}]"), Value::Int(c[i]))).collect::<Vec<_>>();
        let mut fields = vec![("sendflags".to_string(), Value::Int(64 | 1 | 2 | 4 | 32)), ("origin".into(), Value::Vector([1.0, 2.0, 3.0])), ("team".into(), Value::Int(5)), ("netname".into(), Value::Text("flagcarrier".into())), ("netname2".into(), Value::Text("helpme".into()))];
        fields.extend(color("radar_color", [255, 0, 0]));
        for n in ["text_color1", "text_color2", "text_color3"] {
            fields.extend(color(n, [0, 0, 0]));
        }
        m.absorb(7, true, &Entity { kind: 9, fields }, 10.0);
        m.absorb(7, false, &entity(&[("sendflags", Value::Int(0x80 | 64)), ("health", Value::Int(191)), ("origin", Value::Vector([4.0, 5.0, 6.0]))]), 11.0);
        let k = &m.0[&7];
        assert_eq!((k.origin, k.team, k.names[0].as_str(), k.health), (Vec3::new(4.0, 5.0, 6.0), 5, "flagcarrier", 1.0));
        assert_eq!(k.radar_color, Vec3::X);
        assert_eq!(k.spawn_time, 10.0);
        m.remove(7);
        assert!(m.0.is_empty());
    }

    #[test]
    fn a_marker_out_of_view_keeps_to_the_edge_pointing_at_it() {
        // In view: where it projects, upright.
        assert_eq!(place(Vec3::new(400.0, 300.0, 1.0), 800.0, 600.0), (Vec2::new(400.0, 300.0), 0));
        // Off the right: on the right edge, pointing right.
        let (o, r) = place(Vec3::new(1600.0, 300.0, 1.0), 800.0, 600.0);
        assert_eq!((o, r), (Vec2::new(800.0, 300.0), 3));
        // Behind, projected to the right: the left edge.
        let (o, r) = place(Vec3::new(1600.0, 300.0, -1.0), 800.0, 600.0);
        assert_eq!((o, r), (Vec2::new(0.0, 300.0), 1));
        // Above: the top edge.
        assert_eq!(place(Vec3::new(400.0, -600.0, 1.0), 800.0, 600.0).1, 2);
    }

    #[test]
    fn turned_pictures_keep_their_hotspot_on_the_place() {
        let p = turned("x", Vec2::new(100.0, 100.0), SIZE, HOTSPOT, 0, Vec3::ONE, 1.0);
        assert_eq!((p.pos, p.size), (Vec2::new(-44.0, 64.0), SIZE));
        // A quarter turn (left edge): the arrow points left, the box
        // lies right of the place, 36 wide and 288 high.
        let p = turned("x", Vec2::new(0.0, 300.0), SIZE, HOTSPOT, 1, Vec3::ONE, 1.0);
        assert_eq!((p.pos, p.size), (Vec2::new(0.0, 156.0), Vec2::new(36.0, 288.0)));
    }

    #[test]
    fn the_team_sees_its_own_picture() {
        let m = Marker { team: 5, names: ["enemy".into(), "mine".into(), "spec".into()], ..Marker::default() };
        let project = |p: Vec3| p;
        let frames = |_: &str| 0;
        let v = |team| View { project: &project, eye: Vec3::ZERO, width: 800.0, height: 600.0, vidscale: 1.0, map_size: 1000.0, time: 0.0, team, teams: 2, frames: &frames };
        assert_eq!(choice(&m, &v(5)).0, "mine");
        assert_eq!(choice(&m, &v(14)).0, "enemy");
        assert_eq!(choice(&m, &v(SPECTATOR)).0, "spec");
        assert_eq!(frame_counts(["models/sprites/item-speed_frame1", "models/sprites/item-speed_frame0", "models/sprites/x"])["item-speed"], 2);
    }

    #[test]
    fn markers_draw_with_their_health() {
        let mut list = Markers::default();
        list.0.insert(1, Marker { origin: Vec3::new(400.0, 300.0, 1.0), names: ["redbase".into(), String::new(), String::new()], health: 0.5, ..Marker::default() });
        let project = |p: Vec3| p;
        let frames = |_: &str| 0;
        let v = View { project: &project, eye: Vec3::new(400.0, 300.0, 0.0), width: 800.0, height: 600.0, vidscale: 1.0, map_size: 1000.0, time: 0.0, team: 0, teams: 1, frames: &frames };
        let s = Settings::from_cvars(&|_, f| f);
        let pics = draw(&list, &s, &v);
        assert_eq!(pics[0].name, "models/sprites/redbase");
        // The frame's four sides and the health.
        assert_eq!(pics.len(), 6);
        assert!((pics[5].size.x - BAR_WIDTH * 0.5).abs() < 0.5);
        // `cl_hidewaypoints 2`: none.
        let hidden = Settings { hide: 2.0, ..s };
        assert!(draw(&list, &hidden, &v).is_empty());
    }
}
