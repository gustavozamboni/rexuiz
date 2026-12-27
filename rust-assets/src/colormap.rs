//! Player colours: the shirt and pants layers DarkPlacesRM adds over a
//! model's texture (`CL_SetEntityColormapColors`, `palette.c`).
//!
//! A colormap number holds the shirt colour in its high nibble and the
//! pants colour in its low nibble, each an index into 16 colours. Rexuiz's
//! default `_cl_color` is 102 (6 and 6); a team player gets `17 * (team -
//! 1)`, the team colour in both nibbles.

use crate::image::{self, Image};
use crate::vfs::Vfs;

/// The 16 shirt and pants colours.
#[derive(Debug, Clone, PartialEq)]
pub struct Colormap {
    pub shirt: [[u8; 3]; 16],
    pub pants: [[u8; 3]; 16],
}

/// `_cl_color` default in `1vs1/cfg/engine.in`.
pub const DEFAULT_COLORMAP: u8 = 102;

/// Team numbers from `1vs1/qcsrc/client-server/color.qh`.
pub const TEAM_RED: u8 = 5;
pub const TEAM_BLUE: u8 = 14;
pub const TEAM_YELLOW: u8 = 13;
pub const TEAM_PINK: u8 = 10;

/// Colormap of a player in `team` (one of the `TEAM_*` numbers).
pub fn team_colormap(team: u8) -> u8 {
    17 * (team.clamp(1, 16) - 1)
}

impl Colormap {
    /// `r_colormap_palette` (default `gfx/colormap_palette.lmp`): 16 shirt
    /// colours, 16 scoreboard shirt colours, then the same for pants; with
    /// only the first two blocks, pants take the shirt colours. Without
    /// that file, the colours come from `gfx/palette.lmp` as in Quake.
    pub fn load(vfs: &Vfs) -> Option<Self> {
        if let Some(data) = vfs.read("gfx/colormap_palette.lmp").filter(|d| d.len() >= 96) {
            return Some(Self::from_lmp(&data));
        }
        let palette = vfs.read("gfx/palette.lmp").filter(|d| d.len() >= 768)?;
        let shirt = std::array::from_fn(|i| {
            let index = (i << 4) | if (8..=13).contains(&i) { 0x04 } else { 0x0C };
            [palette[index * 3], palette[index * 3 + 1], palette[index * 3 + 2]]
        });
        Some(Self { shirt, pants: shirt })
    }

    /// Parse a colormap palette file of at least 96 bytes.
    pub fn from_lmp(data: &[u8]) -> Self {
        let block = |at: usize| std::array::from_fn(|i| [data[at + i * 3], data[at + i * 3 + 1], data[at + i * 3 + 2]]);
        let shirt = block(0);
        let pants = if data.len() >= 192 { block(96) } else { shirt };
        Self { shirt, pants }
    }

    /// Shirt and pants colours for a colormap number, from 0 to 1.
    pub fn colors(&self, colormap: u8) -> ([f32; 3], [f32; 3]) {
        let scale = |c: [u8; 3]| c.map(|v| f32::from(v) / 255.0);
        (scale(self.shirt[usize::from(colormap >> 4)]), scale(self.pants[usize::from(colormap & 15)]))
    }
}

/// The shirt and pants masks of a skin image: `<image>_shirt` and
/// `<image>_pants`, each optional.
pub fn load_masks(vfs: &Vfs, image_name: &str) -> (Option<Image>, Option<Image>) {
    let base = image_name.rsplit_once('.').filter(|(_, ext)| !ext.contains('/')).map_or(image_name, |(b, _)| b);
    (image::load(vfs, &format!("{base}_shirt")), image::load(vfs, &format!("{base}_pants")))
}

/// `base` with each mask's colour added, as DarkPlacesRM's additive
/// layers (`GL_SRC_ALPHA, GL_ONE`) would draw it before lighting. The
/// engine adds the layers after lighting and clamps once at the end;
/// baking clamps each texel to 255 first, which only differs on texels
/// that would be brighter than white. A mask of another size is sampled
/// at the nearest texel.
pub fn apply(base: &Image, shirt: Option<&Image>, pants: Option<&Image>, shirt_color: [f32; 3], pants_color: [f32; 3]) -> Image {
    let mut out = base.clone();
    let (w, h) = (base.width as usize, base.height as usize);
    for (mask, color) in [(shirt, shirt_color), (pants, pants_color)] {
        let Some(mask) = mask else { continue };
        let (mw, mh) = (mask.width as usize, mask.height as usize);
        if mw == 0 || mh == 0 {
            continue;
        }
        for y in 0..h {
            let my = y * mh / h;
            for x in 0..w {
                let mx = x * mw / w;
                let m = &mask.rgba[(my * mw + mx) * 4..][..4];
                let alpha = f32::from(m[3]) / 255.0;
                let texel = &mut std::sync::Arc::make_mut(&mut out.rgba)[(y * w + x) * 4..][..3];
                for k in 0..3 {
                    let added = f32::from(m[k]) * color[k] * alpha;
                    texel[k] = (f32::from(texel[k]) + added).round().min(255.0) as u8;
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colormap_numbers_follow_the_engine() {
        let mut data = vec![0u8; 192];
        data[4 * 3] = 200; // shirt colour 4 is red
        data[96 + 13 * 3 + 2] = 220; // pants colour 13 is blue
        let map = Colormap::from_lmp(&data);
        assert_eq!(team_colormap(TEAM_RED), 0x44);
        assert_eq!(team_colormap(TEAM_BLUE), 0xDD);
        let (shirt, _) = map.colors(team_colormap(TEAM_RED));
        assert!((shirt[0] - 200.0 / 255.0).abs() < 1e-6);
        let (_, pants) = map.colors(team_colormap(TEAM_BLUE));
        assert!((pants[2] - 220.0 / 255.0).abs() < 1e-6);
        // Only shirt blocks: pants reuse them.
        assert_eq!(Colormap::from_lmp(&data[..96]).pants, Colormap::from_lmp(&data[..96]).shirt);
    }

    #[test]
    fn masks_add_their_colour_and_clamp() {
        let base = Image { width: 2, height: 1, rgba: std::sync::Arc::new(vec![100, 100, 100, 255, 250, 0, 0, 255]), compressed: None };
        // A 1x1 white mask covers both texels.
        let mask = Image { width: 1, height: 1, rgba: std::sync::Arc::new(vec![255, 255, 255, 255]), compressed: None };
        let out = apply(&base, Some(&mask), None, [0.5, 0.0, 0.0], [0.0; 3]);
        assert_eq!(&out.rgba[..4], &[228, 100, 100, 255]);
        assert_eq!(&out.rgba[4..], &[255, 0, 0, 255]);
    }
}
