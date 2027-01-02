//! What a player carries, marked on them: a red heart for more health than
//! players spawn with (megahealth) and a green shield for armour, in the
//! middle of the body. A Rust server tells them (`rs_mega`, `rs_armor`,
//! `sv_armor_glow`) and which [`Style`] it wants (`rs_marks`,
//! `sv_armor_glow_style`); `viewer_player_marks` is the player's own choice
//! among what the server sends.
//!
//! An icon turns to the eye and shows through the body it marks, never
//! through walls: it is drawn only when nothing of the map stands between
//! the icon and the body's middle ([`open_to`]). It is moved [`PULL`] units
//! towards the eye at the size it would have there, and the depth test does
//! the rest. The two icons are drawn here, in one
//! texture ([`icons`]), so that they show whatever the game's packages.

use glam::Vec3;
use rexuiz_assets::bsp::Vertex;
use rexuiz_assets::image::Image;

/// Icons drawn at once; more are not.
pub const CAPACITY: usize = 128;
/// The icons' texture, and its material's name.
pub const TEXTURE: &str = "rexuiz-rs/player_marks";
/// Texels on a side of one icon; the texture has the heart then the shield.
const SIDE: u32 = 64;
/// Units from a player's origin (24 above the feet) up to the marks: under
/// the flag on the back ([`crate::flags`]), about 29 up.
const ABOVE: f32 = 16.0;
/// Units an icon comes towards the eye: out of the body, whose half width
/// is 16 (23 across the corners), and of most of what it holds.
const PULL: f32 = 30.0;
/// An icon's side in units, when near; far away it grows to cover at least
/// [`SMALLEST`] of its distance, up to [`LARGEST`] units.
const SIZE: f32 = 9.0;
const SMALLEST: f32 = 0.016;
const LARGEST: f32 = 24.0;

/// How armour and megahealth show on players.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    /// Nothing at all, the powerups' auras neither. Also any server that
    /// does not send `rs_marks`: players look as its game draws them.
    #[default]
    Off,
    /// The icons; the powerups keep their auras.
    Icons,
    /// The outlines around the body ([`crate::netview::auras`]).
    Glow,
}

impl Style {
    /// `rs_marks`' and `viewer_player_marks`' numbers: 0 off, 1 icons, 2
    /// glow; others are no style.
    pub fn from_number(n: i32) -> Option<Self> {
        [Self::Off, Self::Icons, Self::Glow].into_iter().nth(usize::try_from(n).ok()?)
    }

    /// The player's choice (`viewer_player_marks`), else (-1) the server's.
    /// What the server does not tell cannot show, whatever the choice; a
    /// server that wants none shown (0) is followed too.
    pub fn chosen(own: i32, server: Self) -> Self {
        if server == Self::Off { Self::Off } else { Self::from_number(own).unwrap_or(server) }
    }
}

/// A player to mark: where they stand, their armour points (0 none), and
/// whether they have megahealth.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mark {
    pub origin: Vec3,
    pub armor: f32,
    pub mega: bool,
}

impl Mark {
    /// The chest, where the icons are.
    pub fn center(&self) -> Vec3 {
        self.origin + Vec3::Z * ABOVE
    }
}

/// How far along the way from an eye to a body's middle its icon is.
fn nearness(distance: f32) -> f32 {
    1.0 - PULL.min(distance * 0.5) / distance.max(1e-3)
}

/// Whether nothing stands between the icon and the body it was pulled out
/// of, by `open(from, to)`: else a player right behind a wall would show
/// on its near side.
pub fn open_to(mark: &Mark, eye: Vec3, open: impl Fn(Vec3, Vec3) -> bool) -> bool {
    let center = mark.center();
    open(eye + (center - eye) * nearness(center.distance(eye)), center)
}

/// The shield's alpha for `armor` points: fainter under 100.
fn armor_alpha(armor: f32) -> f32 {
    0.45 + 0.55 * (armor / 100.0).clamp(0.0, 1.0)
}

/// The icons of `marks` as quads facing an eye at `eye` whose view goes
/// `right` and `up`: [`CAPACITY`] of them, the unused ones collapsed. The
/// renderer multiplies colours by `overbright`, undone here as for
/// particles.
pub fn vertices(marks: &[Mark], eye: Vec3, right: Vec3, up: Vec3, overbright: f32) -> Vec<Vertex> {
    let byte = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let mut out = Vec::with_capacity(CAPACITY * 4);
    for mark in marks {
        let center = mark.center();
        let distance = center.distance(eye);
        // As seen from the eye: at the same place and of the same size.
        let near = nearness(distance);
        let size = SIZE.max(distance * SMALLEST).min(LARGEST) * near;
        let middle = eye + (center - eye) * near;
        let heart = mark.mega.then_some((0.0, 1.0));
        let shield = (mark.armor > 0.0).then(|| (0.5, armor_alpha(mark.armor)));
        // Side by side when there are two.
        let apart = if heart.is_some() && shield.is_some() { 0.55 } else { 0.0 };
        for (icon, side) in [(heart, -apart), (shield, apart)] {
            let Some((u, alpha)) = icon else { continue };
            if out.len() >= CAPACITY * 4 {
                break;
            }
            let white = byte(1.0 / overbright.max(1e-3));
            let color = [white, white, white, byte(alpha)];
            for (s, t) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                let position = middle + right * (side + s - 0.5) * size + up * (0.5 - t) * size;
                out.push(Vertex { position: position.into(), texcoord: [u + s * 0.5, t], lightmap_coord: [0.5, 0.5], normal: [0.0, 0.0, 1.0], color });
            }
        }
    }
    out.resize(CAPACITY * 4, Vertex::default());
    out
}

/// Whether the point `x`, `y` (-1 to 1, y up) is in the heart.
fn in_heart(x: f32, y: f32) -> bool {
    let (x, y) = (x * 1.2, y * 1.2 + 0.12);
    let r = x * x + y * y - 1.0;
    r * r * r - x * x * y * y * y < 0.0
}

/// Whether the point `x`, `y` is in the shield: straight sides, a top that
/// rises to its middle, and a point below.
fn in_shield(x: f32, y: f32) -> bool {
    let half = if y > 0.0 { 0.78 } else { 0.78 * (1.0 - (y / 0.95).powi(2)).max(0.0).sqrt() };
    let top = 0.92 - 0.35 * x.abs();
    x.abs() <= half && y <= top
}

/// The icons' texture: a red heart on the left, a green shield on the right,
/// darker downwards, in a white rim with a black edge: they stand out on any
/// body, a bright green one too.
pub fn icons() -> Image {
    const FINE: u32 = 4;
    let mut rgba = Vec::with_capacity((SIDE * 2 * SIDE * 4) as usize);
    for row in 0..SIDE {
        for column in 0..SIDE * 2 {
            let inside: fn(f32, f32) -> bool = if column < SIDE { in_heart } else { in_shield };
            let base = if column < SIDE { Vec3::new(0.95, 0.06, 0.1) } else { Vec3::new(0.05, 0.62, 0.15) };
            let (mut covered, mut lit) = (0.0, Vec3::ZERO);
            for k in 0..FINE * FINE {
                let at = |n: u32, sub: u32| ((n % SIDE) as f32 + (sub as f32 + 0.5) / FINE as f32) / SIDE as f32 * 2.0 - 1.0;
                // A margin, so that the edge texels stay clear.
                let (x, y) = (at(column, k % FINE) * 1.06, -at(row, k / FINE) * 1.06);
                if inside(x, y) {
                    covered += 1.0;
                    if inside(x * 1.5, y * 1.5) {
                        lit += base * (0.85 + 0.25 * y);
                    } else if inside(x * 1.14, y * 1.14) {
                        lit += Vec3::ONE;
                    }
                }
            }
            let c = if covered > 0.0 { lit / covered * 255.0 } else { Vec3::ZERO };
            rgba.extend([c.x as u8, c.y as u8, c.z as u8, (covered / (FINE * FINE) as f32 * 255.0) as u8]);
        }
    }
    Image { width: SIDE * 2, height: SIDE, rgba: std::sync::Arc::new(rgba), compressed: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_sees_no_more_than_the_server_shows() {
        assert_eq!(Style::chosen(-1, Style::Icons), Style::Icons);
        assert_eq!(Style::chosen(-1, Style::Glow), Style::Glow);
        assert_eq!(Style::chosen(2, Style::Icons), Style::Glow);
        assert_eq!(Style::chosen(0, Style::Glow), Style::Off);
        assert_eq!(Style::chosen(1, Style::Off), Style::Off);
        // A server that told nothing: none of it.
        assert_eq!(Style::chosen(2, Style::default()), Style::Off);
        assert_eq!(Style::chosen(7, Style::Glow), Style::Glow);
    }

    #[test]
    fn icons_face_the_eye_in_front_of_the_body_side_by_side() {
        let drawn = |marks: &[Mark], eye: Vec3| -> Vec<Vertex> { vertices(marks, eye, Vec3::Y, Vec3::Z, 1.0).into_iter().filter(|v| v.color[3] > 0).collect() };
        let mark = Mark { origin: Vec3::ZERO, armor: 0.0, mega: true };
        let eye = Vec3::new(-200.0, 0.0, ABOVE);
        let v = drawn(&[mark], eye);
        // The heart alone, in the middle, out of the body.
        assert_eq!(v.len(), 4);
        assert!(v.iter().all(|v| (v.position[0] + PULL).abs() < 1e-3 && v.texcoord[0] <= 0.5 && v.color == [255; 4]));
        assert!((v.iter().map(|v| v.position[1]).sum::<f32>()).abs() < 1e-3);
        // Both: the heart on the left, the shield on the right.
        let v = drawn(&[Mark { armor: 100.0, ..mark }], eye);
        assert_eq!(v.len(), 8);
        assert!(v[..4].iter().all(|v| v.position[1] <= 1e-3) && v[4..].iter().all(|v| v.position[1] >= -1e-3 && v.texcoord[0] >= 0.5));
        // Little armour is fainter; nothing to mark draws nothing.
        let little = drawn(&[Mark { armor: 5.0, mega: false, ..mark }], eye);
        assert!(little[0].color[3] < 140);
        assert!(drawn(&[Mark { armor: 0.0, mega: false, ..mark }], eye).is_empty());
        // Right against the eye, and with too many players.
        assert!(drawn(&[mark], mark.center()).iter().all(|v| v.position.iter().all(|x| x.is_finite())));
        assert_eq!(vertices(&[Mark { armor: 50.0, ..mark }; CAPACITY], eye, Vec3::Y, Vec3::Z, 1.0).len(), CAPACITY * 4);
    }

    #[test]
    fn a_wall_just_in_front_of_a_player_hides_the_icon() {
        let mark = Mark { origin: Vec3::ZERO, armor: 50.0, mega: false };
        let eye = Vec3::new(-200.0, 0.0, ABOVE);
        let wall = |x: f32| move |a: Vec3, b: Vec3| (a.x < x) == (b.x < x);
        assert!(!open_to(&mark, eye, wall(-20.0)));
        // Farther off, the depth test does it.
        assert!(open_to(&mark, eye, wall(-100.0)) && open_to(&mark, eye, wall(20.0)));
    }

    #[test]
    fn the_icons_are_drawn_apart_in_an_outline() {
        let image = icons();
        assert_eq!((image.width, image.height, image.rgba.len()), (SIDE * 2, SIDE, (SIDE * 2 * SIDE * 4) as usize));
        let texel = |x: u32, y: u32| &image.rgba[((y * SIDE * 2 + x) * 4) as usize..][..4];
        for (middle, strong, weak) in [(SIDE / 2, 0, 1), (SIDE + SIDE / 2, 1, 0)] {
            let t = texel(middle, SIDE / 2);
            assert!(t[strong] > 120 && t[weak] < 40 && t[3] == 255);
            // A white rim on the way out.
            assert!((0..SIDE).any(|y| texel(middle, y) == [255; 4]));
            // Clear all around.
            assert!((0..SIDE).all(|y| texel(middle - SIDE / 2, y)[3] == 0 && texel(middle + SIDE / 2 - 1, y)[3] == 0));
        }
    }
}
