//! Each player's country flag on their back, an extra of this viewer and
//! the Rust server (`sv_player_flags`, told by `rs_flags`): never on a
//! server that does not tell it. The country is the scoreboard's
//! (`sv_ip2country`), the pictures its flags; `viewer_player_flags 0`
//! hides them.
//!
//! The player models need no anchor of their own: they all have the bone
//! [`BONE`], and [`Back::find`] measures the back's surface behind it at
//! rest. The flag is then a patch fixed to that bone, so it follows every
//! pose. Models without it (no skeleton, or the legs of a split model)
//! have no flag.
//!
//! All the flags are in one picture ([`Atlas`]), so that the players' are
//! one draw call.

use glam::{Affine3A, Vec3};
use rayon::prelude::*;
use rexuiz_assets::bsp::Vertex;
use rexuiz_assets::image::Image;
use rexuiz_assets::map::AnimatedModel;
use std::collections::HashMap;

/// Flags drawn at once; more are not.
pub const CAPACITY: usize = 128;
/// The atlas' material name.
pub const TEXTURE: &str = "rexuiz-rs/player_flags";
/// The bone that carries the flag: the chest's, in every Rexuiz player
/// model.
const BONE: &str = "bip01 spine2";
/// The flag's half width and half height, and how high its middle is over
/// the bone, in units.
const HALF: (f32, f32) = (8.1, 5.4);
const RAISED: f32 = 4.0;
/// How opaque the flag is, of 255: the back shows through.
const ALPHA: u8 = 128;
/// Units between the flag and the farthest point of the back.
const CLEAR: f32 = 0.5;
/// The back is no farther than this from the bone: a tail or a pack
/// beyond it is not the back.
const DEEPEST: f32 = 14.0;
/// The code of the bots' own flag, drawn here ([`robot`]).
pub const BOT: &str = "bot";
/// A flag's texels in the atlas, and the flags on a row.
const CELL: (u32, u32) = (64, 48);
const ROW: u32 = 16;

/// The flag pictures of the scoreboard in one image, by country code.
pub struct Atlas {
    pub image: Image,
    /// Each flag's place: left, top, width, height, as texture coordinates.
    cells: HashMap<String, [f32; 4]>,
}

impl Atlas {
    /// The flags `picture` has, by code: two letters or digits
    /// ([`crate::nethud::country_code`]). `None` without any (the package
    /// comes with a server).
    pub fn new(picture: impl Fn(&str) -> Option<Image> + Sync) -> Option<Self> {
        let signs: Vec<char> = ('a'..='z').chain('0'..='9').collect();
        let codes: Vec<String> = signs.iter().flat_map(|a| signs.iter().map(move |b| format!("{a}{b}"))).collect();
        let mut found: Vec<(String, Image)> = codes.into_par_iter().filter_map(|c| picture(&c).filter(|i| i.compressed.is_none() && i.width > 0 && i.height > 0).map(|i| (c, i))).collect();
        if found.is_empty() {
            return None;
        }
        found.push((BOT.into(), robot()));
        let (w, h) = (CELL.0 * ROW, CELL.1 * (found.len() as u32).div_ceil(ROW));
        let mut rgba = vec![255u8; (w * h * 4) as usize];
        let mut cells = HashMap::new();
        for (n, (code, image)) in found.into_iter().enumerate() {
            let (left, top) = (n as u32 % ROW * CELL.0, n as u32 / ROW * CELL.1);
            for y in 0..CELL.1 {
                for x in 0..CELL.0 {
                    let from = ((y * image.height / CELL.1 * image.width + x * image.width / CELL.0) * 4) as usize;
                    let to = (((top + y) * w + left + x) * 4) as usize;
                    rgba[to..to + 3].copy_from_slice(&image.rgba[from..from + 3]);
                }
            }
            // Two texels in, so that a neighbour does not show at the edge.
            let inset = 2.0;
            let at = [(left as f32 + inset) / w as f32, (top as f32 + inset) / h as f32, (CELL.0 as f32 - 2.0 * inset) / w as f32, (CELL.1 as f32 - 2.0 * inset) / h as f32];
            cells.insert(code, at);
        }
        Some(Self { image: Image { width: w, height: h, rgba: std::sync::Arc::new(rgba), compressed: None }, cells })
    }

    /// The flags' quads, [`CAPACITY`] of them, the unused ones collapsed;
    /// a country without a picture has none.
    pub fn vertices(&self, flags: &[Flag]) -> Vec<Vertex> {
        let mut out = Vec::with_capacity(CAPACITY * 4);
        for (flag, [u, v, w, h]) in flags.iter().filter_map(|f| Some((f, *self.cells.get(&f.country)?))).take(CAPACITY) {
            out.extend(flag.corners.map(|c| Vertex { texcoord: [u + c.texcoord[0] * w, v + c.texcoord[1] * h], color: [c.color[0], c.color[1], c.color[2], ALPHA], ..c }));
        }
        out.resize(CAPACITY * 4, Vertex::default());
        out
    }
}

/// The bots' flag: a robot's white head on blue.
fn robot() -> Image {
    const ROWS: [&str; 12] = [
        "..................",
        "........##........",
        "........##........",
        "....##########....",
        "....##########....",
        "..####..##..####..",
        "..####..##..####..",
        "..##############..",
        "....##########....",
        "....##.#..#.##....",
        "....##########....",
        "..................",
    ];
    let rgba = ROWS.iter().flat_map(|r| r.bytes()).flat_map(|b| if b == b'#' { [255, 255, 255, 255] } else { [30, 70, 160, 255] }).collect();
    Image { width: 18, height: 12, rgba: std::sync::Arc::new(rgba), compressed: None }
}

/// A player's flag in the world, lit: its corners, each with its place on
/// the flag from 0 to 1, clockwise from the top left as read from behind.
#[derive(Debug, Clone)]
pub struct Flag {
    pub country: String,
    pub corners: [Vertex; 4],
}

/// Where a model's flag goes: the bone, and the flag's corners from it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Back {
    pub bone: usize,
    corners: [Vec3; 4],
    normal: Vec3,
}

impl Back {
    /// The back of `model` in its first pose, facing +X as models do.
    pub fn find(model: &AnimatedModel) -> Option<Self> {
        let bone = model.skeleton.bone(BONE)?;
        let bones = model.blended_bones(&[]);
        let rest = crate::netview::bone_matrix(bones.get(bone)?);
        let points: Vec<Vec3> = model.skeleton.skin(&bones).into_iter().map(Vec3::from).collect();
        Self::behind(&points, rest).map(|(corners, normal)| Self { bone, corners, normal })
    }

    /// The flag's corners and normal from the bone at `rest`, over the
    /// back of `points`: its upper and lower halves are measured apart, as
    /// a bent back leans.
    fn behind(points: &[Vec3], rest: Affine3A) -> Option<([Vec3; 4], Vec3)> {
        let at = Vec3::from(rest.translation) + Vec3::Z * RAISED;
        let depth = |low: f32, high: f32| {
            points
                .iter()
                .filter(|p| (p.y - at.y).abs() <= HALF.0 && (low..=high).contains(&(p.z - at.z)) && (0.0..=DEEPEST).contains(&(at.x - p.x)))
                .map(|p| p.x)
                .reduce(f32::min)
        };
        let (top, bottom) = (depth(0.0, HALF.1), depth(-HALF.1, 0.0));
        let (top, bottom) = (top.or(bottom)? - CLEAR, bottom.or(top)? - CLEAR);
        let inverse = rest.inverse();
        // Read from behind, the player's left is the reader's left.
        let corner = |x: f32, side: f32, up: f32| inverse.transform_point3(Vec3::new(x, at.y + side * HALF.0, at.z + up * HALF.1));
        let normal = Vec3::new(-2.0 * HALF.1, 0.0, top - bottom).normalize();
        Some(([corner(top, 1.0, 1.0), corner(top, -1.0, 1.0), corner(bottom, -1.0, -1.0), corner(bottom, 1.0, -1.0)], inverse.transform_vector3(normal)))
    }

    /// The flag of `country` with the bone at `bone` in the model, each
    /// corner put in the world and lit by `place`.
    pub fn flag(&self, country: String, bone: Affine3A, place: impl Fn(&Vertex) -> Vertex) -> Flag {
        let normal = bone.transform_vector3(self.normal).normalize_or_zero();
        let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let corners = std::array::from_fn(|k| {
            place(&Vertex { position: bone.transform_point3(self.corners[k]).into(), texcoord: uv[k], lightmap_coord: [0.0; 2], normal: normal.into(), color: [255; 4] })
        });
        Flag { country, corners }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(v: u8) -> Image {
        Image { width: 6, height: 4, rgba: std::sync::Arc::new([v, v, v, 255].repeat(24)), compressed: None }
    }

    #[test]
    fn a_flag_lies_on_the_back_and_follows_the_bone() {
        // A back leaning forward: 6 units behind the bone below, 4 above.
        let rest = Affine3A::from_translation(Vec3::new(1.0, 0.0, 20.0));
        let points = [Vec3::new(-5.0, 1.0, 22.0), Vec3::new(-3.0, -1.0, 26.0), Vec3::new(-40.0, 0.0, 22.0), Vec3::new(-9.0, 16.0, 22.0), Vec3::new(9.0, 0.0, 22.0)];
        let (corners, normal) = Back::behind(&points, rest).unwrap();
        let back = Back { bone: 0, corners, normal };
        let flag = back.flag("fr".into(), rest, |v| *v);
        let at = |k: usize| Vec3::from(flag.corners[k].position);
        // Top edge on the upper point, bottom on the lower; the arm, the
        // tail and the chest do not count. The flag's left is the player's.
        assert!((at(0) - Vec3::new(-3.5, HALF.0, 20.0 + RAISED + HALF.1)).length() < 1e-3, "{:?}", at(0));
        assert!((at(2) - Vec3::new(-5.5, -HALF.0, 20.0 + RAISED - HALF.1)).length() < 1e-3, "{:?}", at(2));
        assert!(flag.corners[0].normal[0] < -0.9 && flag.corners[0].normal[2] > 0.0);
        // Turned right round, it is on the other side.
        let turned = back.flag("fr".into(), Affine3A::from_rotation_z(std::f32::consts::PI) * rest, |v| *v);
        assert!((Vec3::from(turned.corners[0].position) - Vec3::new(3.5, -HALF.0, 20.0 + RAISED + HALF.1)).length() < 1e-3);
        assert!(Back::behind(&points[2..], rest).is_none());
    }

    #[test]
    fn every_flag_has_its_place_in_one_picture() {
        let atlas = Atlas::new(|c| match c {
            "br" => Some(plain(10)),
            "fr" => Some(plain(200)),
            _ => None,
        })
        .unwrap();
        assert_eq!((atlas.image.width, atlas.image.height), (CELL.0 * ROW, CELL.1));
        let flag = |c: &str| Flag { country: c.into(), corners: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].map(|texcoord| Vertex { texcoord, color: [255; 4], ..Default::default() }) };
        let v = atlas.vertices(&[flag("fr"), flag("zz"), flag("br"), flag(BOT)]);
        assert_eq!((v.len(), v.iter().filter(|v| v.color[3] > 0).count()), (CAPACITY * 4, 12));
        assert!(v[..12].iter().all(|v| v.color == [255, 255, 255, ALPHA]));
        let shade = |v: &Vertex| atlas.image.rgba[(((v.texcoord[1] * atlas.image.height as f32) as u32 * atlas.image.width + (v.texcoord[0] * atlas.image.width as f32) as u32) * 4) as usize];
        assert!(v[..4].iter().all(|v| shade(v) == 200) && v[4..8].iter().all(|v| shade(v) == 10));
        assert!(Atlas::new(|_| None).is_none());
    }
}
