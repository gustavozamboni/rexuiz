//! The name over each player you point at (`client/player_label.qc`), and,
//! an addition of this viewer, off by default, their country's flag
//! before it.
//!
//! `cl_shownames` (1): 0 never, 1 whoever you point at, but in team games
//! only those whose place the server tells (your team), 2 also enemies in
//! team games; `cl_shownames_cos` (0.99): how near to the middle of the
//! view. The server sends these players (`player_info_read`, kept by
//! [`crate::radar`]), with their health when you may know it. A player the
//! server does not place is shown only if no wall hides their head.
//!
//! The flag is the scoreboard's, on any server that tells the countries
//! (`sv_ip2country`); `viewer_name_flags 1` shows it.

use crate::hud::{Pic, Region};
use crate::radar::Player;
use crate::scoreboard::Font;
use glam::{Vec2, Vec3};

/// `PLAYER_LABEL_ALPHA`, `_FONTSIZE`, `_HEIGHT`, `_MINDISTANCE`,
/// `_MAXDISTANCE` and the height over the head.
const ALPHA: f32 = 0.9;
const FONT_SIZE: f32 = 10.0;
const HEIGHT: f32 = 15.0;
const NEAR: f32 = 1000.0;
const FAR: f32 = 2500.0;
const OVER: f32 = 16.0;
/// The flag, in console units (3 by 2 as the pictures), and the room
/// between it and the name.
const FLAG: Vec2 = Vec2::new(12.0, 8.0);
const GAP: f32 = 4.0;

pub struct View<'a> {
    /// A point on the screen in console units, its depth in `z`
    /// (negative behind you).
    pub project: &'a dyn Fn(Vec3) -> Vec3,
    /// Whether nothing of the map is between two points.
    pub open: &'a dyn Fn(Vec3, Vec3) -> bool,
    pub eye: Vec3,
    pub forward: Vec3,
    /// The console's size.
    pub size: Vec2,
    pub teams: bool,
    /// `cl_shownames`, `cl_shownames_cos` and `sbar_alpha_fg`.
    pub mode: f32,
    pub cos: f32,
    pub alpha: f32,
}

/// A label to draw: the player's slot, where (the bottom middle, console
/// units) and how opaque.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Label {
    pub slot: usize,
    pub at: Vec2,
    pub alpha: f32,
}

/// `player_label_draw_pre` and the placing of `player_label_draw` for a
/// player whose body is drawn at `body`, if it is.
pub fn label(p: &Player, body: Option<Vec3>, v: &View) -> Option<Label> {
    let slot = p.slot?;
    let origin = match body {
        Some(o) => o,
        None if p.hidden => return None,
        None => p.origin,
    };
    if v.mode < 1.0 || (v.mode < 2.0 && v.teams && p.hidden) {
        return None;
    }
    let to = origin - v.eye;
    if v.forward.dot(to.normalize_or_zero()) < v.cos {
        return None;
    }
    let top = origin + Vec3::Z * p.top;
    if p.hidden && !(v.open)(top, v.eye) {
        return None;
    }
    let distance = to.length();
    if distance >= FAR {
        return None;
    }
    let at = (v.project)(top + Vec3::Z * OVER);
    if at.z < 0.0 || at.x < 0.0 || at.y < 0.0 || at.x > v.size.x || at.y > v.size.y {
        return None;
    }
    let alpha = ALPHA * v.alpha * (FAR - NEAR - (distance - NEAR).max(0.0)) / (FAR - NEAR);
    Some(Label { slot, at: at.truncate(), alpha })
}

/// `NET_UNBOUND_FROM_BYTE`: health and armour over 250 come as steps.
fn amount(byte: i32) -> String {
    match byte {
        ..=250 => byte.to_string(),
        251 => "250+".into(),
        252 => "500+".into(),
        253 => "1K+".into(),
        254 => "2K+".into(),
        _ => "5K+".into(),
    }
}

/// `team_color_code` of a `team`.
fn team_code(team: i32) -> &'static str {
    match team {
        5 => "^1",
        14 => "^4",
        13 => "^3",
        10 => "^6",
        _ => "^7",
    }
}

/// The text over a player: `name`, in the colour of `team` in a team game
/// (`None` without teams, its own colours then), and the health and armour
/// the server tells.
pub fn text(p: &Player, name: &str, team: Option<i32>) -> String {
    let mut s = match team {
        Some(team) => format!("{}{}", team_code(team), crate::shell::strip_colours(name)),
        None => name.to_string(),
    };
    if p.health != 0 {
        let armor = if p.armor != 0 { format!("^7/^2{}", amount(p.armor)) } else { String::new() };
        s.push_str(&format!(" ^7(^1{}{armor}^7)", amount(p.health)));
    }
    s
}

/// Draw `text` at `label`, after the picture `flag` if there is one, the
/// two centred together over the head.
pub fn draw(pics: &mut Vec<Pic>, label: &Label, text: &str, flag: Option<&str>, font: &Font) {
    let width = font.width(text, true) * FONT_SIZE;
    let lead = if flag.is_some() { FLAG.x + GAP } else { 0.0 };
    let left = label.at.x - (width + lead) / 2.0;
    let middle = label.at.y - HEIGHT / 2.0;
    if let Some(name) = flag {
        let pos = Vec2::new(left, middle - FLAG.y / 2.0);
        pics.push(Pic { name: name.into(), pos, size: FLAG, color: Vec3::ONE, alpha: label.alpha, additive: false, region: Region::Whole });
    }
    font.draw(pics, Vec2::new(left + lead, middle - FONT_SIZE / 2.0), text, FONT_SIZE, label.alpha);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player() -> Player {
        Player { slot: Some(2), origin: Vec3::new(500.0, 0.0, 0.0), top: 45.0, ..Default::default() }
    }

    fn with(mode: f32, teams: bool, open: bool, look: impl Fn(&View)) {
        let project = |p: Vec3| Vec3::new(400.0 - p.y, 300.0 - p.z, p.x);
        let clear = |_: Vec3, _: Vec3| open;
        look(&View { project: &project, open: &clear, eye: Vec3::ZERO, forward: Vec3::X, size: Vec2::new(800.0, 600.0), teams, mode, cos: 0.99, alpha: 1.0 });
    }

    #[test]
    fn names_show_for_those_you_point_at() {
        let p = player();
        with(1.0, false, true, |v| {
            // Over the head: 45 and 16 units up.
            assert_eq!(label(&p, None, v), Some(Label { slot: 2, at: Vec2::new(400.0, 239.0), alpha: 0.9 }));
            // Aside, too far, and half faded between the distances.
            assert_eq!(label(&p, Some(Vec3::new(500.0, 200.0, 0.0)), v), None);
            assert_eq!(label(&p, Some(Vec3::new(2500.0, 0.0, 0.0)), v), None);
            assert!((label(&p, Some(Vec3::new(1750.0, 0.0, 0.0)), v).unwrap().alpha - 0.45).abs() < 1e-4);
            // No longer placed by the server: only with a body.
            let hidden = Player { hidden: true, ..p };
            assert_eq!(label(&hidden, None, v), None);
            assert!(label(&hidden, Some(p.origin), v).is_some());
        });
        let enemy = Player { hidden: true, ..p };
        with(0.0, false, true, |v| assert_eq!(label(&p, None, v), None));
        with(1.0, false, false, |v| assert_eq!(label(&enemy, Some(p.origin), v), None));
        // In team games an enemy only with 2; a mate through walls.
        with(1.0, true, true, |v| assert_eq!(label(&enemy, Some(p.origin), v), None));
        with(2.0, true, true, |v| assert!(label(&enemy, Some(p.origin), v).is_some()));
        with(1.0, true, false, |v| assert!(label(&p, Some(p.origin), v).is_some()));
    }

    #[test]
    fn the_text_has_the_team_and_the_health_you_may_know() {
        let p = Player { health: 120, armor: 252, ..player() };
        assert_eq!(text(&player(), "^2Bob", None), "^2Bob");
        assert_eq!(text(&p, "^2Bob", Some(14)), "^4Bob ^7(^1120^7/^2500+^7)");
        assert_eq!(text(&Player { armor: 0, ..p }, "Bob", Some(5)), "^1Bob ^7(^1120^7)");
    }

    #[test]
    fn the_flag_comes_before_the_name_both_centred() {
        let at = Label { slot: 0, at: Vec2::new(400.0, 200.0), alpha: 0.5 };
        let font = Font::default();
        let mut pics = Vec::new();
        draw(&mut pics, &at, "^1Bob", Some("gfx/flagicons/fr"), &font);
        assert_eq!((pics.len(), pics[0].name.as_str(), pics[0].alpha), (4, "gfx/flagicons/fr", 0.5));
        let (left, right) = (pics[0].pos.x, pics[3].pos.x + pics[3].size.x);
        assert!((left + right - 800.0).abs() < 1e-3 && pics[1].pos.x == left + FLAG.x + GAP);
        // Without one, the name alone is centred.
        pics.clear();
        draw(&mut pics, &at, "Bob", None, &font);
        assert!(pics.len() == 3 && (pics[0].pos.x + pics[2].pos.x + pics[2].size.x - 800.0).abs() < 1e-3);
    }
}
