//! Rexuiz's team radar (`client/radar.qc`): the map's overview picture
//! (`gfx/MAP_radar`, else `gfx/MAP_mini`) in a corner, turned with the
//! view, with arrows for you and the players the server tells you about
//! (`NET_CSQC_ENTCS`: your team mates), the waypoint sprites' icons and
//! pings, and the links between Onslaught's control points. The `radar`
//! command (`m`) shows it big in the middle of the screen.
//!
//! [`Radar`] keeps what the server sends; [`draw`] lists the pictures in
//! console coordinates. Not ported: `v_flipped`, the LMS spheres and the
//! map locations' pings (the `location` dialog); a link fades from one
//! end's colour to the other's in the game and is half each here.

use crate::hud::{FILL, Pic, Region};
use glam::{Vec2, Vec3};
use std::collections::HashMap;

/// A player's place, from `player_info_read`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Player {
    /// The player's slot (`sv_entnum`), once sent.
    pub slot: Option<usize>,
    pub origin: Vec3,
    /// Degrees.
    pub yaw: f32,
    /// The server stopped sending the place (`cnt`): not drawn.
    pub hidden: bool,
    /// The entity of the player's body (`shownames_entnum`), 0 unknown, and
    /// the top of its box over its origin (`maxs_z`).
    pub body: u32,
    pub top: f32,
    /// Health and armour as sent ([`crate::names`]), 0 when you may not
    /// know them.
    pub health: i32,
    pub armor: i32,
}

/// An Onslaught link (`radar_link_read`): from `start` to `end`, in the
/// colours of the shirt and pants numbers of `colors`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Link {
    pub start: Vec3,
    pub end: Vec3,
    pub colors: u8,
}

/// What the radar draws besides the waypoint sprites, by entity number.
#[derive(Debug, Clone, Default)]
pub struct Radar {
    pub players: HashMap<u32, Player>,
    pub links: HashMap<u32, Link>,
    /// Pings (`radar_ping`): where and when, server seconds; each grows
    /// and fades for a second.
    pub pings: Vec<(Vec3, f32)>,
}

impl Radar {
    /// `player_info_read` for entity `number`.
    pub fn absorb_player(&mut self, number: u32, new: bool, e: &crate::csqc::Entity) {
        let p = self.players.entry(number).or_default();
        if new {
            *p = Player::default();
        }
        let int = |name: &str| match e.get(name) {
            Some(crate::csqc::Value::Int(n)) => Some(*n),
            _ => None,
        };
        let f = int("sendflags").unwrap_or(0);
        if let Some(n) = int("sv_entnum") {
            p.slot = usize::try_from(n - 1).ok();
        }
        if let Some(n) = int("shownames_entnum") {
            p.body = u32::try_from(n).unwrap_or(0);
        }
        if let Some(top) = int("maxs_z") {
            p.top = top as f32;
        }
        if f & 128 == 0 {
            p.health = 0;
        } else if let (Some(health), Some(armor)) = (int("health"), int("armorvalue")) {
            (p.health, p.armor) = (health, armor);
        }
        if f & 64 != 0 {
            if let (Some(x), Some(y)) = (int("origin_x"), int("origin_y")) {
                (p.origin.x, p.origin.y) = (x as f32, y as f32);
            }
            if let (Some(z), Some(yaw)) = (int("origin_z"), int("angles_y")) {
                (p.origin.z, p.yaw) = (z as f32, yaw as f32);
            }
            p.hidden = false;
        } else {
            p.hidden = true;
        }
    }

    /// `radar_link_read` for entity `number`.
    pub fn absorb_link(&mut self, number: u32, new: bool, e: &crate::csqc::Entity) {
        let l = self.links.entry(number).or_default();
        if new {
            *l = Link::default();
        }
        if let Some(crate::csqc::Value::Vector(v)) = e.get("origin") {
            l.start = Vec3::from(*v);
        }
        if let Some(crate::csqc::Value::Vector(v)) = e.get("velocity") {
            l.end = Vec3::from(*v);
        }
        if let Some(crate::csqc::Value::Int(n)) = e.get("team") {
            l.colors = *n as u8;
        }
    }

    /// A ping at `origin` at server time `time`; the finished ones go.
    pub fn ping(&mut self, origin: Vec3, time: f32) {
        self.pings.retain(|(_, t)| time - t <= 1.0);
        self.pings.push((origin, time));
    }

    pub fn remove(&mut self, number: u32) {
        self.players.remove(&number);
        self.links.remove(&number);
    }
}

/// The radar's cvars (`radar_loadcvars`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// `cl_teamradar_scale`: the units across the radar (4096).
    pub scale: f32,
    /// The black under it and the map picture's brightness, times
    /// `sbar_alpha_fg`; 0 takes 0.4 and 0.8, below 0 hides.
    pub background_alpha: f32,
    pub foreground_alpha: f32,
    /// `cl_teamradar_rotation`: 0 your view up, 1 west, 2 south, 3 east,
    /// 4 north.
    pub rotation: i32,
    /// `cl_teamradar_size`, console units (128 128).
    pub size: Vec2,
    /// `cl_teamradar_position`: 0 to 1 across and down ("1 0", top
    /// right); its third number keeps it clear of the HUD's corners
    /// (0 all, 1 half, 2 none).
    pub position: Vec2,
    pub hud_hack: f32,
    /// `cl_teamradar_zoommode`: 0 zoomed in unless `+zoom`, 1 the
    /// reverse, 2 always in, 3 always out (the whole map).
    pub zoom_mode: i32,
    /// `sbar_alpha_fg`.
    pub alpha: f32,
}

impl Settings {
    /// The small radar's, from the game's cvars: `number` reads one,
    /// `vector` a "x y z" one.
    pub fn small(number: &dyn Fn(&str, f32) -> f32, vector: &dyn Fn(&str) -> Vec3) -> Self {
        let fg = number("sbar_alpha_fg", 1.0);
        let or = |v: f32, d: f32| if v == 0.0 { d } else { v };
        let size = vector("cl_teamradar_size");
        let size_x = or(size.x, 128.0);
        let position = vector("cl_teamradar_position");
        Self {
            scale: or(number("cl_teamradar_scale", 4096.0), 4096.0),
            background_alpha: or(number("cl_teamradar_background_alpha", 0.0) * fg, 0.4 * fg),
            foreground_alpha: or(number("cl_teamradar_foreground_alpha", 0.8) * fg, 0.8 * fg),
            rotation: number("cl_teamradar_rotation", 0.0) as i32,
            size: Vec2::new(size_x, or(size.y, size_x)),
            position: position.truncate(),
            hud_hack: position.z,
            zoom_mode: number("cl_teamradar_zoommode", 0.0) as i32,
            alpha: fg,
        }
    }

    /// The big radar's (`radar_loadcvars(TRUE)`): 256 units, whole map,
    /// north up unless `cl_teamradar_rotation` says otherwise.
    pub fn big(number: &dyn Fn(&str, f32) -> f32) -> Self {
        let rotation = number("cl_teamradar_rotation", 0.0) as i32;
        Self {
            scale: 42.0,
            background_alpha: 1.0,
            foreground_alpha: 1.0,
            rotation: if rotation == 0 { 4 } else { rotation },
            size: Vec2::splat(256.0),
            position: Vec2::splat(0.5),
            hud_hack: 0.0,
            zoom_mode: 3,
            alpha: number("sbar_alpha_fg", 1.0),
        }
    }
}

/// What the radar is drawn for.
pub struct View<'a> {
    pub width: f32,
    pub height: f32,
    /// The world model's box.
    pub world_min: Vec3,
    pub world_max: Vec3,
    pub eye: Vec3,
    /// The view's yaw, degrees.
    pub yaw: f32,
    /// `view_zoom_fraction_current`: 0 unzoomed to 1 zoomed in.
    pub zoom_fraction: f32,
    /// The overview picture, if the map has one.
    pub minimap: Option<&'a str>,
    /// Server seconds.
    pub time: f32,
    /// `team_rgb(player_color(slot))` for a player slot: your team's
    /// colour frames the big radar and colours the players' arrows.
    pub team_rgb: &'a dyn Fn(Option<usize>) -> Vec3,
    /// Your slot.
    pub slot: Option<usize>,
    /// `colormap_palette_color` for a shirt or pants number.
    pub palette: &'a dyn Fn(u8) -> Vec3,
}

/// `team_rgb`: a team's colour (white for none).
pub fn team_rgb(team: i32) -> Vec3 {
    match team {
        5 => Vec3::X,
        14 => Vec3::Z,
        13 => Vec3::new(1.0, 1.0, 0.0),
        10 => Vec3::new(1.0, 0.0, 1.0),
        _ => Vec3::ONE,
    }
}

/// `math_rotate`: `v` turned by `a` radians (clockwise on the map).
fn rotate(v: Vec2, a: f32) -> Vec2 {
    let (s, c) = a.sin_cos();
    Vec2::new(v.x * c + v.y * s, -v.x * s + v.y * c)
}

/// The map's square around its box and how places map onto the radar.
struct Frame {
    pic_min: Vec2,
    pic_max: Vec2,
    origin_tc: Vec2,
    origin_2d: Vec2,
    angle: f32,
    size_scale: f32,
}

impl Frame {
    fn texcoord(&self, p: Vec3) -> Vec2 {
        (p.truncate() - self.pic_min) / (self.pic_max - self.pic_min)
    }

    /// `radar_texcoord_to_2dcoord`.
    fn to_2d(&self, tc: Vec2) -> Vec2 {
        let v = rotate(tc - self.origin_tc, self.angle);
        Vec2::new(v.x, -v.y) * self.size_scale + self.origin_2d
    }

    fn place(&self, p: Vec3) -> Vec2 {
        self.to_2d(self.texcoord(p))
    }
}

/// `radar_view`: the radar's pictures, with `markers` for their icons.
/// `big` is the `radar` command's big one.
pub fn draw(radar: &Radar, markers: &crate::markers::Markers, s: &Settings, v: &View, big: bool) -> Vec<Pic> {
    let mut pics = Vec::new();
    if !big && v.minimap.is_none() {
        return pics;
    }
    // `radar_init`: the map's box squared, centred and grown by 1/64.
    let (wmin, wmax) = (v.world_min.truncate(), v.world_max.truncate());
    let (mut pic_min, mut pic_max) = (wmin, wmax);
    let extend = pic_max - pic_min;
    if extend.y > extend.x {
        pic_min.x -= (extend.y - extend.x) * 0.5;
        pic_max.x += (extend.y - extend.x) * 0.5;
    } else {
        pic_min.y -= (extend.x - extend.y) * 0.5;
        pic_max.y += (extend.x - extend.y) * 0.5;
    }
    let extend = (pic_max - pic_min) / 64.0;
    pic_min -= extend;
    pic_max += extend;
    if (pic_max - pic_min).min_element() <= 0.0 {
        return pics;
    }
    let f = match s.zoom_mode {
        1 => 1.0 - v.zoom_fraction,
        2 => 0.0,
        3 => 1.0,
        _ => v.zoom_fraction,
    };
    let angle = if s.rotation == 0 { v.yaw - 90.0 } else { 90.0 * s.rotation as f32 }.to_radians();
    let scale2d = (pic_max - pic_min).max_element();
    let mut origin_2d = Vec2::new(0.5 * s.size.x + s.position.x * (v.width - s.size.x), 0.5 * s.size.y + s.position.y * (v.height - s.size.y));
    let mut clip_min_extra = Vec2::ZERO;
    // Clear of the HUD's top right counters and bottom bar.
    if s.position == Vec2::new(1.0, 0.0) {
        if s.hud_hack < 2.0 {
            origin_2d.y += 25.0;
        }
        if s.hud_hack < 1.0 {
            clip_min_extra.y -= 25.0;
        }
    } else if (s.position == Vec2::new(0.0, 1.0) || s.position == Vec2::new(1.0, 1.0)) && s.hud_hack < 2.0 {
        origin_2d.y -= 50.0;
    }
    // Units to console units so the whole map fits, in any turn when it
    // turns with the view.
    let big_size = if s.rotation == 0 {
        s.size.min_element() * scale2d / (1.05 * (wmax - wmin).length())
    } else {
        let corners = [wmin, wmax, Vec2::new(wmin.x, wmax.y), Vec2::new(wmax.x, wmin.y)].map(|c| rotate(c, angle));
        let lo = corners.iter().fold(Vec2::INFINITY, |a, c| a.min(*c));
        let hi = corners.iter().fold(Vec2::NEG_INFINITY, |a, c| a.max(*c));
        let span = hi - lo;
        (s.size.x * scale2d / (1.05 * span.x)).min(s.size.y * scale2d / (1.05 * span.y))
    };
    let normal_size = (s.size.max_element() * scale2d / s.scale).max(big_size);
    let size_scale = f * big_size + (1.0 - f) * normal_size;
    let mut frame = Frame { pic_min, pic_max, origin_tc: Vec2::ZERO, origin_2d, angle, size_scale };
    let centre = (v.world_min + v.world_max) * 0.5;
    frame.origin_tc = frame.texcoord(centre * f + v.eye * (1.0 - f));
    let half = s.size * 0.5;
    let clip = (origin_2d - half + clip_min_extra, origin_2d + half);
    // The black square and the map picture.
    if s.background_alpha > 0.0 {
        pics.push(Pic { name: FILL.into(), pos: clip.0, size: clip.1 - clip.0, color: Vec3::ZERO, alpha: s.background_alpha, additive: false, region: Region::Whole });
    }
    if let (true, Some(name)) = (s.foreground_alpha > 0.0, v.minimap) {
        let corner = |p: Vec2| {
            let tc = frame.texcoord(p.extend(0.0));
            (frame.to_2d(tc), Vec2::new(tc.x, 1.0 - tc.y))
        };
        let quad = [corner(wmin), corner(Vec2::new(wmin.x, wmax.y)), corner(wmax), corner(Vec2::new(wmax.x, wmin.y))];
        polygon(&mut pics, name, &quad, Vec3::splat(s.foreground_alpha), 1.0, false, clip);
    }
    let own = (v.team_rgb)(v.slot);
    let clip = if big {
        // The frame round the big one, then only its square.
        let origin = origin_2d - s.size * 0.558_593_75;
        let size = s.size * 1.117_187_5;
        pics.push(Pic { name: "gfx/ons-frame".into(), pos: origin, size, color: Vec3::ONE, alpha: s.alpha, additive: false, region: Region::Whole });
        pics.push(Pic { name: "gfx/ons-frame-team".into(), pos: origin, size, color: own, alpha: s.alpha, additive: false, region: Region::Whole });
        (origin_2d - half, origin_2d + half)
    } else {
        clip
    };
    // The players, icons, pings and links, by entity number as the
    // engine finds them.
    let mut players: Vec<(&u32, &Player)> = radar.players.iter().collect();
    players.sort_by_key(|(n, _)| **n);
    for (_, p) in players.iter().filter(|(_, p)| !p.hidden) {
        arrow(&mut pics, &frame, p.origin, p.yaw, (v.team_rgb)(p.slot), s.alpha, clip);
    }
    let mut icons: Vec<(&u32, &crate::markers::Marker)> = markers.0.iter().filter(|(_, m)| m.radar_icon != 0).collect();
    icons.sort_by_key(|(n, _)| **n);
    for (_, m) in icons {
        let at = frame.place(m.origin);
        let alpha = m.time_alpha(v.time, 1.0) * s.alpha;
        let name = format!("gfx/teamradar_icon_{}", m.radar_icon);
        rect(&mut pics, &name, at - Vec2::splat(4.0), Vec2::splat(8.0), m.radar_color, alpha, false, clip);
    }
    for (origin, start) in &radar.pings {
        let dt = v.time - start;
        if !(0.0..=1.0).contains(&dt) {
            continue;
        }
        let size = Vec2::splat(2.0 * size_scale * dt);
        rect(&mut pics, "gfx/teamradar_ping", frame.place(*origin) - size * 0.5, size, Vec3::ONE, (1.0 - dt) * s.alpha, true, clip);
    }
    for l in radar.links.values() {
        let (a, b) = (frame.place(l.start), frame.place(l.end));
        let d = (a - b).normalize_or_zero();
        let n = Vec2::new(-d.y, d.x);
        let mid = (a + b) * 0.5;
        let half_link = |from: Vec2, to: Vec2, c: Vec3, pics: &mut Vec<Pic>| {
            let q = [(from - n, Vec2::ZERO), (from + n, Vec2::ZERO), (to + n, Vec2::ZERO), (to - n, Vec2::ZERO)];
            polygon(pics, FILL, &q, c, s.alpha, false, clip);
        };
        half_link(a, mid, (v.palette)(l.colors & 15), &mut pics);
        half_link(mid, b, (v.palette)(l.colors >> 4), &mut pics);
    }
    arrow(&mut pics, &frame, v.eye, v.yaw, Vec3::ONE, s.alpha, clip);
    pics
}

/// `radar_player_draw`: an arrowhead at `origin` pointing along `yaw`
/// (degrees), in `rgb` inside an outline in black or white.
fn arrow(pics: &mut Vec<Pic>, frame: &Frame, origin: Vec3, yaw: f32, rgb: Vec3, alpha: f32, clip: (Vec2, Vec2)) {
    let at = frame.place(origin);
    let a = yaw.to_radians() - frame.angle;
    let forward = Vec2::new(a.cos(), -a.sin());
    let right = Vec2::new(-forward.y, forward.x);
    let outline = if rgb == Vec3::ONE { Vec3::ZERO } else { Vec3::ONE };
    let shape = |tip: f32, back: f32, wing: f32, notch: f32| [at + forward * tip, at + right * wing - forward * back, at - forward * notch, at - right * wing - forward * back].map(|p| (p, Vec2::ZERO));
    polygon(pics, FILL, &shape(3.0, 2.5, 4.0, 2.0), outline, alpha, false, clip);
    polygon(pics, FILL, &shape(2.0, 2.0, 3.0, 1.0), rgb, alpha, false, clip);
}

/// A picture `name` over the box at `pos` of `size`, inside `clip`.
#[allow(clippy::too_many_arguments)]
fn rect(pics: &mut Vec<Pic>, name: &str, pos: Vec2, size: Vec2, color: Vec3, alpha: f32, additive: bool, clip: (Vec2, Vec2)) {
    let q = [(pos, Vec2::ZERO), (pos + Vec2::new(size.x, 0.0), Vec2::X), (pos + size, Vec2::ONE), (pos + Vec2::new(0.0, size.y), Vec2::Y)];
    polygon(pics, name, &q, color, alpha, additive, clip);
}

/// `R_BeginPolygon`'s fan of `points` (place, texture coordinates), cut
/// to the box `clip` (`drawsetcliparea`): triangles as [`Region::Quad`]s.
fn polygon(pics: &mut Vec<Pic>, name: &str, points: &[(Vec2, Vec2)], color: Vec3, alpha: f32, additive: bool, clip: (Vec2, Vec2)) {
    for i in 1..points.len().saturating_sub(1) {
        let cut = clip_polygon(vec![points[0], points[i], points[i + 1]], clip);
        for j in 1..cut.len().saturating_sub(1) {
            let t = [cut[0], cut[j], cut[j + 1], cut[j + 1]];
            let lo = t.iter().fold(Vec2::INFINITY, |a, p| a.min(p.0));
            let hi = t.iter().fold(Vec2::NEG_INFINITY, |a, p| a.max(p.0));
            pics.push(Pic {
                name: name.into(),
                pos: lo,
                size: hi - lo,
                color,
                alpha,
                additive,
                region: Region::Quad { corners: t.map(|p| p.0), uv: t.map(|p| p.1) },
            });
        }
    }
}

/// Sutherland and Hodgman's cut of a convex polygon to a box,
/// interpolating the texture coordinates.
fn clip_polygon(mut points: Vec<(Vec2, Vec2)>, (lo, hi): (Vec2, Vec2)) -> Vec<(Vec2, Vec2)> {
    // Each edge: inside when `side(p) >= 0`.
    let edges: [&dyn Fn(Vec2) -> f32; 4] = [&|p| p.x - lo.x, &|p| hi.x - p.x, &|p| p.y - lo.y, &|p| hi.y - p.y];
    for side in edges {
        if points.is_empty() {
            break;
        }
        let mut out = Vec::with_capacity(points.len() + 2);
        for i in 0..points.len() {
            let (a, b) = (points[i], points[(i + 1) % points.len()]);
            let (da, db) = (side(a.0), side(b.0));
            if da >= 0.0 {
                out.push(a);
            }
            if (da >= 0.0) != (db >= 0.0) {
                let t = da / (da - db);
                out.push((a.0.lerp(b.0, t), a.1.lerp(b.1, t)));
            }
        }
        points = out;
    }
    points
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::csqc::{Entity, Value};

    fn view<'a>(team_rgb: &'a dyn Fn(Option<usize>) -> Vec3, palette: &'a dyn Fn(u8) -> Vec3) -> View<'a> {
        View {
            width: 800.0,
            height: 600.0,
            world_min: Vec3::new(-1000.0, -500.0, 0.0),
            world_max: Vec3::new(1000.0, 500.0, 100.0),
            eye: Vec3::ZERO,
            yaw: 90.0,
            zoom_fraction: 0.0,
            minimap: Some("gfx/x_radar"),
            time: 0.0,
            team_rgb,
            slot: Some(0),
            palette,
        }
    }

    #[test]
    fn players_keep_their_place_until_hidden() {
        let mut r = Radar::default();
        let e = |f: &[(&str, Value)]| Entity { kind: 1, fields: f.iter().map(|(n, v)| (n.to_string(), v.clone())).collect() };
        r.absorb_player(3, true, &e(&[("sendflags", Value::Int(1 | 2 | 4 | 64)), ("sv_entnum", Value::Int(2)), ("origin_x", Value::Int(10)), ("origin_y", Value::Int(20)), ("origin_z", Value::Int(30)), ("angles_y", Value::Int(90))]));
        assert_eq!(r.players[&3], Player { slot: Some(1), origin: Vec3::new(10.0, 20.0, 30.0), yaw: 90.0, ..Default::default() });
        r.absorb_player(3, false, &e(&[("sendflags", Value::Int(0))]));
        assert!(r.players[&3].hidden);
        r.ping(Vec3::ZERO, 1.0);
        r.ping(Vec3::ZERO, 3.0);
        assert_eq!(r.pings.len(), 1);
        r.remove(3);
        assert!(r.players.is_empty());
    }

    #[test]
    fn clipping_keeps_what_is_inside() {
        let square = vec![(Vec2::ZERO, Vec2::ZERO), (Vec2::new(10.0, 0.0), Vec2::X), (Vec2::new(10.0, 10.0), Vec2::ONE), (Vec2::new(0.0, 10.0), Vec2::Y)];
        let cut = clip_polygon(square, (Vec2::new(5.0, -1.0), Vec2::new(20.0, 20.0)));
        assert_eq!(cut.len(), 4);
        assert!(cut.iter().all(|(p, uv)| p.x >= 5.0 && (uv.x - p.x / 10.0).abs() < 1e-6));
        assert!(clip_polygon(vec![(Vec2::ZERO, Vec2::ZERO); 3], (Vec2::ONE, Vec2::splat(2.0))).is_empty());
    }

    #[test]
    fn the_radar_sits_top_right_with_you_in_its_middle() {
        let white = |_: Option<usize>| Vec3::ONE;
        let palette = |_: u8| Vec3::ONE;
        let s = Settings::small(&|_, d| d, &|n| if n == "cl_teamradar_position" { Vec3::new(1.0, 0.0, 0.0) } else { Vec3::new(128.0, 128.0, 0.0) });
        assert_eq!((s.background_alpha, s.foreground_alpha), (0.4, 0.8));
        let pics = draw(&Radar::default(), &crate::markers::Markers::default(), &s, &view(&white, &palette), false);
        // The black square: 128 wide at the right edge, 25 down with its
        // top clipped 25 higher.
        assert_eq!((pics[0].pos, pics[0].size), (Vec2::new(672.0, 0.0), Vec2::new(128.0, 153.0)));
        assert!(pics.iter().any(|p| p.name == "gfx/x_radar"));
        // Your arrow in the middle of the square, pointing up (rotation 0).
        let you: Vec<&Pic> = pics.iter().filter(|p| p.name == FILL && p.color == Vec3::ONE).collect();
        let Region::Quad { corners, .. } = you[0].region else { panic!() };
        assert!((corners[0] - Vec2::new(736.0, 87.0)).length() < 1e-3, "{corners:?}");
        // No overview picture: no small radar.
        let none = View { minimap: None, ..view(&white, &palette) };
        assert!(draw(&Radar::default(), &crate::markers::Markers::default(), &s, &none, false).is_empty());
        let big = draw(&Radar::default(), &crate::markers::Markers::default(), &Settings::big(&|_, d| d), &none, true);
        assert!(big.iter().any(|p| p.name == "gfx/ons-frame"));
    }
}
