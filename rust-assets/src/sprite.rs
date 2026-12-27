//! Sprite models (`IDSP`), as DarkPlacesRM's `Mod_IDSP_Load` reads them:
//! version 1 (Quake, palette indices, 255 transparent), 2 (Half-Life,
//! with its own palette and render mode) and 32 (DarkPlaces, RGBA).
//!
//! A sprite has scenes, each one frame or a timed group of frames; a
//! frame is an image placed by its origin: its top left corner is
//! `origin` units right and up of the entity's origin, and it reaches
//! `width` right and `height` down.

use crate::image::Image;

/// `SPR_*` orientations.
pub const VP_PARALLEL_UPRIGHT: i32 = 0;
pub const FACING_UPRIGHT: i32 = 1;
pub const VP_PARALLEL: i32 = 2;
pub const ORIENTED: i32 = 3;
pub const VP_PARALLEL_ORIENTED: i32 = 4;

/// One frame: its image and where its top left corner is.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub origin: [i32; 2],
    pub image: Image,
}

/// A scene: its frames and the seconds each shows (0.1 for a single one).
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub frames: Vec<Frame>,
    pub interval: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Sprite {
    /// The orientation, one of the `SPR_*` values above (or a label type).
    pub orientation: i32,
    /// Drawn additively (Half-Life's `SPRHL_ADDITIVE`), else alpha blended.
    pub additive: bool,
    pub scenes: Vec<Scene>,
}

struct Cursor<'a> {
    data: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    fn bytes(&mut self, n: usize) -> Option<&[u8]> {
        let b = self.data.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(b)
    }
    fn int(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.bytes(4)?.try_into().ok()?))
    }
    fn float(&mut self) -> Option<f32> {
        Some(f32::from_le_bytes(self.bytes(4)?.try_into().ok()?))
    }
}

/// Parse a sprite file; `palette` is the game's (`gfx/palette.lmp`) for
/// version 1. `None` when the data is not a sprite or is cut short.
pub fn parse(data: &[u8], palette: &[[u8; 3]; 256]) -> Option<Sprite> {
    let mut c = Cursor { data, at: 0 };
    if c.bytes(4)? != b"IDSP" {
        return None;
    }
    let version = c.int()?;
    let orientation = c.int()?;
    // Half-Life's header has the render mode here.
    let rendermode = if version == 2 { c.int()? } else { 0 };
    let _radius = c.float()?;
    let _width = c.int()?;
    let _height = c.int()?;
    let frame_count = c.int()?;
    let _beam_length = c.float()?;
    let _sync = c.int()?;
    // RGBA for each palette index.
    let colors: Option<[[u8; 4]; 256]> = match version {
        1 => Some(std::array::from_fn(|i| if i == 255 { [0; 4] } else { [palette[i][0], palette[i][1], palette[i][2], 255] })),
        2 => {
            let count = c.bytes(2)?;
            if u16::from_le_bytes([count[0], count[1]]) != 256 {
                return None;
            }
            let p = c.bytes(768)?;
            let rgb = |i: usize| [p[i * 3], p[i * 3 + 1], p[i * 3 + 2]];
            Some(std::array::from_fn(|i| match rendermode {
                // `SPRHL_INDEXALPHA`: the last colour, the index as alpha.
                2 => {
                    let [r, g, b] = rgb(255);
                    [r, g, b, i as u8]
                }
                // `SPRHL_ALPHATEST`: 255 transparent.
                3 if i == 255 => [0; 4],
                0..=3 => {
                    let [r, g, b] = rgb(i);
                    [r, g, b, 255]
                }
                _ => [0; 4],
            }))
        }
        32 => None,
        _ => return None,
    };
    if version == 2 && !(0..=3).contains(&rendermode) {
        return None;
    }
    let frame = |c: &mut Cursor| -> Option<Frame> {
        let x = c.int()?;
        let y = c.int()?;
        let (w, h) = (u32::try_from(c.int()?).ok()?, u32::try_from(c.int()?).ok()?);
        let pixels = (w as usize).checked_mul(h as usize)?;
        let rgba = match &colors {
            Some(colors) => c.bytes(pixels)?.iter().flat_map(|&i| colors[i as usize]).collect(),
            None => c.bytes(pixels.checked_mul(4)?)?.to_vec(),
        };
        Some(Frame { origin: [x, y], image: Image { width: w, height: h, rgba: std::sync::Arc::new(rgba), compressed: None } })
    };
    let mut scenes = Vec::new();
    for _ in 0..frame_count.max(0) {
        if c.int()? == 0 {
            // `SPR_SINGLE`.
            scenes.push(Scene { frames: vec![frame(&mut c)?], interval: 0.1 });
        } else {
            let n = c.int()?.max(0) as usize;
            let intervals: Vec<f32> = (0..n).map(|_| c.float()).collect::<Option<_>>()?;
            let interval = *intervals.first()?;
            if interval < 0.01 {
                return None;
            }
            let frames = (0..n).map(|_| frame(&mut c)).collect::<Option<_>>()?;
            scenes.push(Scene { frames, interval });
        }
    }
    if scenes.is_empty() {
        return None;
    }
    Some(Sprite { orientation, additive: version == 2 && rendermode == 1, scenes })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(version: i32, rendermode: Option<i32>, frames: i32) -> Vec<u8> {
        let mut d = b"IDSP".to_vec();
        d.extend(version.to_le_bytes());
        d.extend(VP_PARALLEL.to_le_bytes());
        if let Some(m) = rendermode {
            d.extend(m.to_le_bytes());
        }
        for v in [8.0f32.to_bits() as i32, 2, 1, frames, 0, 0] {
            d.extend(v.to_le_bytes());
        }
        d
    }

    fn frame(d: &mut Vec<u8>, origin: [i32; 2], w: i32, h: i32, pixels: &[u8]) {
        for v in [0, origin[0], origin[1], w, h] {
            d.extend(v.to_le_bytes());
        }
        d.extend(pixels);
    }

    #[test]
    fn the_three_versions_read() {
        let mut palette = [[0u8; 3]; 256];
        palette[7] = [1, 2, 3];
        // Quake: indices, 255 transparent.
        let mut d = header(1, None, 1);
        frame(&mut d, [-1, 1], 2, 1, &[7, 255]);
        let s = parse(&d, &palette).unwrap();
        assert_eq!((s.orientation, s.additive, s.scenes[0].frames[0].origin), (VP_PARALLEL, false, [-1, 1]));
        assert_eq!(s.scenes[0].frames[0].image.rgba[..], [1, 2, 3, 255, 0, 0, 0, 0]);
        // DarkPlaces: RGBA.
        let mut d = header(32, None, 1);
        frame(&mut d, [0, 0], 2, 1, &[9, 9, 9, 128, 1, 1, 1, 255]);
        assert_eq!(parse(&d, &palette).unwrap().scenes[0].frames[0].image.rgba[3], 128);
        // Half-Life, additive, with its own palette.
        let mut d = header(2, Some(1), 1);
        d.extend(256u16.to_le_bytes());
        let mut own = vec![0u8; 768];
        own[3..6].copy_from_slice(&[4, 5, 6]);
        d.extend(own);
        frame(&mut d, [0, 0], 1, 1, &[1]);
        let s = parse(&d, &palette).unwrap();
        assert_eq!((s.additive, s.scenes[0].frames[0].image.rgba.to_vec()), (true, vec![4, 5, 6, 255]));
        // Cut short, or not a sprite.
        assert!(parse(&d[..d.len() - 1], &palette).is_none());
        assert!(parse(b"IDPO", &palette).is_none());
    }
}

#[cfg(test)]
mod game_data {
    /// The game's sprites parse (skipped without the data).
    #[test]
    #[ignore = "needs ~/Rexuiz/data"]
    fn the_games_sprites_parse() {
        let home = std::env::var("HOME").unwrap();
        let mut vfs = crate::vfs::Vfs::new();
        vfs.mount_game_dir(&std::path::PathBuf::from(home).join("Rexuiz/data")).unwrap();
        let palette = crate::mdl::palette(vfs.read("gfx/palette.lmp").as_deref());
        for name in ["models/misc/chatbubble.spr", "models/sprites/1.spr32", "models/sprites/10.spr32"] {
            let s = super::parse(&vfs.read(name).unwrap(), &palette).unwrap();
            let f = &s.scenes[0].frames[0];
            println!("{name}: orientation {} {}x{} at {:?}", s.orientation, f.image.width, f.image.height, f.origin);
        }
    }
}
