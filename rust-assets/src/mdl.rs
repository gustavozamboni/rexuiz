//! Quake 1 alias models (`IDPO`, version 6), ported from DarkPlacesRM's
//! `Mod_IDP0_Load` (`model_alias.c`). Rexuiz still draws a few projectiles
//! with them, such as the electro beam (`models/elaser.mdl`) and the hagar
//! missile; other `.mdl` files of the game are in fact MD3 files.
//!
//! Only the first pose and the first skin are read, which is what a still
//! projectile shows. Texture coordinates are `s / width`, `t / height`,
//! with half the width added on the back side of a seam vertex. Normals
//! come from the `lightnormalindex` of each vertex, an index into
//! DarkPlacesRM's 162 `m_bytenormals`.
//!
//! Skins are 8-bit palette images. The palette is `gfx/palette.lmp`, or the
//! built-in Quake palette when the game has none (Rexuiz has none). As
//! Rexuiz ships no `gfx/colormap.lmp`, DarkPlacesRM finds no fullbright
//! colours (`fullbright_start` 256), so the whole skin is lit like any
//! other texture and index 255 stays opaque.

use anyhow::{ensure, Context, Result};

/// File identifier and version.
const IDENT: &[u8; 4] = b"IDPO";
const VERSION: i32 = 6;
/// Size of the header (`mdl_t`).
const HEADER: usize = 84;

/// One vertex of the first pose.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MdlVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub texcoord: [f32; 2],
}

/// The first skin, as palette indices, rows from top to bottom.
#[derive(Debug, Clone, PartialEq)]
pub struct MdlSkin {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// A Quake 1 model's first pose and first skin.
#[derive(Debug, Clone, PartialEq)]
pub struct Mdl {
    /// The vertices in the first pose.
    pub vertices: Vec<MdlVertex>,
    pub triangles: Vec<[u32; 3]>,
    /// `None` for a model without skins.
    pub skin: Option<MdlSkin>,
    /// Every pose's vertex positions and normals, in the order of
    /// `vertices` (`Mod_MDL_LoadFrames`).
    pub poses: Vec<Vec<([f32; 3], [f32; 3])>>,
    /// One scene per frame: a single pose, or a group's poses played at
    /// one over its first interval (an interval under 0.01 s is 0.1 s).
    /// All loop.
    pub scenes: Vec<crate::skeletal::Scene>,
}

/// Whether `data` starts like a Quake 1 model.
pub fn is_mdl(data: &[u8]) -> bool {
    data.starts_with(IDENT)
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn bytes(&mut self, n: usize) -> Result<&[u8]> {
        let end = self.at.checked_add(n).filter(|&e| e <= self.data.len()).context("MDL file truncated")?;
        let b = &self.data[self.at..end];
        self.at = end;
        Ok(b)
    }

    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.bytes(4)?.try_into()?))
    }

    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(self.bytes(4)?.try_into()?))
    }

    /// A count from the file, bounded as `BOUNDI(…, 0, 65536)` does
    /// (out of range is an error here rather than clamped).
    fn count(&mut self) -> Result<usize> {
        let n = self.i32()?;
        ensure!((0..=65536).contains(&n), "MDL count {n} out of range");
        Ok(n as usize)
    }
}

impl Mdl {
    pub fn parse(data: &[u8]) -> Result<Self> {
        ensure!(is_mdl(data) && data.len() >= HEADER, "not an MDL file");
        let mut r = Reader { data, at: 4 };
        let version = r.i32()?;
        ensure!(version == VERSION, "wrong MDL version {version} (should be {VERSION})");
        let scale = [r.f32()?, r.f32()?, r.f32()?];
        let translate = [r.f32()?, r.f32()?, r.f32()?];
        // Bounding radius and eye position.
        r.bytes(16)?;
        let skin_count = r.count()?;
        let (width, height) = (r.count()?, r.count()?);
        let vertex_count = r.count()?;
        let triangle_count = r.count()?;
        let frame_count = r.count()?;
        // Sync type, flags and size.
        r.bytes(12)?;

        // Skins: single, or a group whose first image is kept.
        let mut skin = None;
        for _ in 0..skin_count {
            let images = if r.i32()? == 0 {
                1
            } else {
                let n = r.count()?;
                r.bytes(4 * n)?;
                n
            };
            for _ in 0..images {
                let pixels = r.bytes(width * height)?;
                if skin.is_none() {
                    skin = Some(MdlSkin { width: width as u32, height: height as u32, pixels: pixels.to_vec() });
                }
            }
        }

        // Texture coordinates; the second half serves the back side of
        // seam vertices.
        let (scale_s, scale_t) = (1.0 / width.max(1) as f32, 1.0 / height.max(1) as f32);
        let mut on_seam = Vec::with_capacity(vertex_count);
        let mut st = vec![[0.0f32; 2]; vertex_count * 2];
        for i in 0..vertex_count {
            on_seam.push(r.i32()? != 0);
            st[i] = [r.i32()? as f32 * scale_s, r.i32()? as f32 * scale_t];
            st[i + vertex_count] = [st[i][0] + 0.5, st[i][1]];
        }

        // Triangles: a back-facing triangle uses the back side of its seam
        // vertices.
        let mut elements = Vec::with_capacity(triangle_count);
        for _ in 0..triangle_count {
            let front = r.i32()? != 0;
            let mut t = [0usize; 3];
            for v in &mut t {
                let i = r.i32()?;
                ensure!(i >= 0 && (i as usize) < vertex_count, "MDL triangle vertex {i} out of range");
                *v = i as usize;
                if !front && on_seam[*v] {
                    *v += vertex_count;
                }
            }
            elements.push(t);
        }

        // Keep the used vertices, in DarkPlacesRM's order.
        let mut remap = vec![u32::MAX; vertex_count * 2];
        for &i in elements.iter().flatten() {
            remap[i] = 0;
        }
        let mut kept = Vec::new();
        for (i, slot) in remap.iter_mut().enumerate() {
            if *slot == 0 {
                *slot = kept.len() as u32;
                kept.push(i);
            }
        }
        let triangles = elements.iter().map(|t| t.map(|i| remap[i])).collect();

        // The frames: single poses, or groups of poses.
        ensure!(frame_count > 0, "MDL model without frames");
        let mut poses = Vec::new();
        let mut scenes = Vec::with_capacity(frame_count);
        for _ in 0..frame_count {
            let (count, interval) = if r.i32()? == 0 {
                (1, 0.1)
            } else {
                let n = r.count()?;
                ensure!(n > 0, "empty MDL frame group");
                // Bounding box, then the intervals.
                r.bytes(8)?;
                let first = r.f32()?;
                r.bytes(4 * (n - 1))?;
                (n, if first < 0.01 { 0.1 } else { first })
            };
            scenes.push(crate::skeletal::Scene { first: poses.len(), count, fps: 1.0 / interval, looped: true });
            for _ in 0..count {
                // Bounding box and name.
                r.bytes(24)?;
                let pose = r.bytes(4 * vertex_count)?;
                poses.push(
                    kept.iter()
                        .map(|&i| {
                            let v = &pose[(i % vertex_count) * 4..][..4];
                            let normal = *BYTE_NORMALS.get(v[3] as usize).unwrap_or(&[0.0, 0.0, 1.0]);
                            (std::array::from_fn(|k| translate[k] + f32::from(v[k]) * scale[k]), normal)
                        })
                        .collect::<Vec<_>>(),
                );
            }
        }
        let vertices = kept
            .iter()
            .zip(&poses[0])
            .map(|(&i, &(position, normal))| MdlVertex { position, normal, texcoord: st[i] })
            .collect();
        Ok(Self { vertices, triangles, skin, poses, scenes })
    }
}

/// The game's palette: `gfx/palette.lmp` (768 bytes of RGB), else the
/// built-in Quake palette.
pub fn palette(lmp: Option<&[u8]>) -> [[u8; 3]; 256] {
    let source = lmp.filter(|d| d.len() >= 768).unwrap_or(&QUAKE_PALETTE);
    std::array::from_fn(|i| [source[i * 3], source[i * 3 + 1], source[i * 3 + 2]])
}

impl MdlSkin {
    /// RGBA pixels through `palette` (`palette_bgra_complete`): every
    /// index opaque, none fullbright.
    pub fn to_rgba(&self, palette: &[[u8; 3]; 256]) -> Vec<u8> {
        self.pixels.iter().flat_map(|&p| {
            let [r, g, b] = palette[p as usize];
            [r, g, b, 255]
        }).collect()
    }
}

/// `m_bytenormals` (DarkPlacesRM `mathlib.c`): the 162 vertex normals an
/// MDL vertex's `lightnormalindex` points into.
#[rustfmt::skip]
const BYTE_NORMALS: [[f32; 3]; 162] = [
    [-0.525731, 0.000000, 0.850651], [-0.442863, 0.238856, 0.864188],
    [-0.295242, 0.000000, 0.955423], [-0.309017, 0.500000, 0.809017],
    [-0.162460, 0.262866, 0.951056], [0.000000, 0.000000, 1.000000],
    [0.000000, 0.850651, 0.525731], [-0.147621, 0.716567, 0.681718],
    [0.147621, 0.716567, 0.681718], [0.000000, 0.525731, 0.850651],
    [0.309017, 0.500000, 0.809017], [0.525731, 0.000000, 0.850651],
    [0.295242, 0.000000, 0.955423], [0.442863, 0.238856, 0.864188],
    [0.162460, 0.262866, 0.951056], [-0.681718, 0.147621, 0.716567],
    [-0.809017, 0.309017, 0.500000], [-0.587785, 0.425325, 0.688191],
    [-0.850651, 0.525731, 0.000000], [-0.864188, 0.442863, 0.238856],
    [-0.716567, 0.681718, 0.147621], [-0.688191, 0.587785, 0.425325],
    [-0.500000, 0.809017, 0.309017], [-0.238856, 0.864188, 0.442863],
    [-0.425325, 0.688191, 0.587785], [-0.716567, 0.681718, -0.147621],
    [-0.500000, 0.809017, -0.309017], [-0.525731, 0.850651, 0.000000],
    [0.000000, 0.850651, -0.525731], [-0.238856, 0.864188, -0.442863],
    [0.000000, 0.955423, -0.295242], [-0.262866, 0.951056, -0.162460],
    [0.000000, 1.000000, 0.000000], [0.000000, 0.955423, 0.295242],
    [-0.262866, 0.951056, 0.162460], [0.238856, 0.864188, 0.442863],
    [0.262866, 0.951056, 0.162460], [0.500000, 0.809017, 0.309017],
    [0.238856, 0.864188, -0.442863], [0.262866, 0.951056, -0.162460],
    [0.500000, 0.809017, -0.309017], [0.850651, 0.525731, 0.000000],
    [0.716567, 0.681718, 0.147621], [0.716567, 0.681718, -0.147621],
    [0.525731, 0.850651, 0.000000], [0.425325, 0.688191, 0.587785],
    [0.864188, 0.442863, 0.238856], [0.688191, 0.587785, 0.425325],
    [0.809017, 0.309017, 0.500000], [0.681718, 0.147621, 0.716567],
    [0.587785, 0.425325, 0.688191], [0.955423, 0.295242, 0.000000],
    [1.000000, 0.000000, 0.000000], [0.951056, 0.162460, 0.262866],
    [0.850651, -0.525731, 0.000000], [0.955423, -0.295242, 0.000000],
    [0.864188, -0.442863, 0.238856], [0.951056, -0.162460, 0.262866],
    [0.809017, -0.309017, 0.500000], [0.681718, -0.147621, 0.716567],
    [0.850651, 0.000000, 0.525731], [0.864188, 0.442863, -0.238856],
    [0.809017, 0.309017, -0.500000], [0.951056, 0.162460, -0.262866],
    [0.525731, 0.000000, -0.850651], [0.681718, 0.147621, -0.716567],
    [0.681718, -0.147621, -0.716567], [0.850651, 0.000000, -0.525731],
    [0.809017, -0.309017, -0.500000], [0.864188, -0.442863, -0.238856],
    [0.951056, -0.162460, -0.262866], [0.147621, 0.716567, -0.681718],
    [0.309017, 0.500000, -0.809017], [0.425325, 0.688191, -0.587785],
    [0.442863, 0.238856, -0.864188], [0.587785, 0.425325, -0.688191],
    [0.688191, 0.587785, -0.425325], [-0.147621, 0.716567, -0.681718],
    [-0.309017, 0.500000, -0.809017], [0.000000, 0.525731, -0.850651],
    [-0.525731, 0.000000, -0.850651], [-0.442863, 0.238856, -0.864188],
    [-0.295242, 0.000000, -0.955423], [-0.162460, 0.262866, -0.951056],
    [0.000000, 0.000000, -1.000000], [0.295242, 0.000000, -0.955423],
    [0.162460, 0.262866, -0.951056], [-0.442863, -0.238856, -0.864188],
    [-0.309017, -0.500000, -0.809017], [-0.162460, -0.262866, -0.951056],
    [0.000000, -0.850651, -0.525731], [-0.147621, -0.716567, -0.681718],
    [0.147621, -0.716567, -0.681718], [0.000000, -0.525731, -0.850651],
    [0.309017, -0.500000, -0.809017], [0.442863, -0.238856, -0.864188],
    [0.162460, -0.262866, -0.951056], [0.238856, -0.864188, -0.442863],
    [0.500000, -0.809017, -0.309017], [0.425325, -0.688191, -0.587785],
    [0.716567, -0.681718, -0.147621], [0.688191, -0.587785, -0.425325],
    [0.587785, -0.425325, -0.688191], [0.000000, -0.955423, -0.295242],
    [0.000000, -1.000000, 0.000000], [0.262866, -0.951056, -0.162460],
    [0.000000, -0.850651, 0.525731], [0.000000, -0.955423, 0.295242],
    [0.238856, -0.864188, 0.442863], [0.262866, -0.951056, 0.162460],
    [0.500000, -0.809017, 0.309017], [0.716567, -0.681718, 0.147621],
    [0.525731, -0.850651, 0.000000], [-0.238856, -0.864188, -0.442863],
    [-0.500000, -0.809017, -0.309017], [-0.262866, -0.951056, -0.162460],
    [-0.850651, -0.525731, 0.000000], [-0.716567, -0.681718, -0.147621],
    [-0.716567, -0.681718, 0.147621], [-0.525731, -0.850651, 0.000000],
    [-0.500000, -0.809017, 0.309017], [-0.238856, -0.864188, 0.442863],
    [-0.262866, -0.951056, 0.162460], [-0.864188, -0.442863, 0.238856],
    [-0.809017, -0.309017, 0.500000], [-0.688191, -0.587785, 0.425325],
    [-0.681718, -0.147621, 0.716567], [-0.442863, -0.238856, 0.864188],
    [-0.587785, -0.425325, 0.688191], [-0.309017, -0.500000, 0.809017],
    [-0.147621, -0.716567, 0.681718], [-0.425325, -0.688191, 0.587785],
    [-0.162460, -0.262866, 0.951056], [0.442863, -0.238856, 0.864188],
    [0.162460, -0.262866, 0.951056], [0.309017, -0.500000, 0.809017],
    [0.147621, -0.716567, 0.681718], [0.000000, -0.525731, 0.850651],
    [0.425325, -0.688191, 0.587785], [0.587785, -0.425325, 0.688191],
    [0.688191, -0.587785, 0.425325], [-0.955423, 0.295242, 0.000000],
    [-0.951056, 0.162460, 0.262866], [-1.000000, 0.000000, 0.000000],
    [-0.850651, 0.000000, 0.525731], [-0.955423, -0.295242, 0.000000],
    [-0.951056, -0.162460, 0.262866], [-0.864188, 0.442863, -0.238856],
    [-0.951056, 0.162460, -0.262866], [-0.809017, 0.309017, -0.500000],
    [-0.864188, -0.442863, -0.238856], [-0.951056, -0.162460, -0.262866],
    [-0.809017, -0.309017, -0.500000], [-0.681718, 0.147621, -0.716567],
    [-0.681718, -0.147621, -0.716567], [-0.850651, 0.000000, -0.525731],
    [-0.688191, 0.587785, -0.425325], [-0.587785, 0.425325, -0.688191],
    [-0.425325, 0.688191, -0.587785], [-0.425325, -0.688191, -0.587785],
    [-0.587785, -0.425325, -0.688191], [-0.688191, -0.587785, -0.425325],
];

/// `host_quakepal` (DarkPlacesRM `palette.c`), the Quake palette used when
/// the game has no `gfx/palette.lmp`, as Rexuiz does not.
#[rustfmt::skip]
const QUAKE_PALETTE: [u8; 768] = [
    0, 0, 0, 15, 15, 15, 31, 31, 31, 47, 47, 47, 63, 63, 63, 75, 75, 75, 91, 91, 91, 107, 107, 107,
    123, 123, 123, 139, 139, 139, 155, 155, 155, 171, 171, 171, 187, 187, 187, 203, 203, 203, 219, 219, 219, 235, 235, 235,
    15, 11, 7, 23, 15, 11, 31, 23, 11, 39, 27, 15, 47, 35, 19, 55, 43, 23, 63, 47, 23, 75, 55, 27,
    83, 59, 27, 91, 67, 31, 99, 75, 31, 107, 83, 31, 115, 87, 31, 123, 95, 35, 131, 103, 35, 143, 111, 35,
    11, 11, 15, 19, 19, 27, 27, 27, 39, 39, 39, 51, 47, 47, 63, 55, 55, 75, 63, 63, 87, 71, 71, 103,
    79, 79, 115, 91, 91, 127, 99, 99, 139, 107, 107, 151, 115, 115, 163, 123, 123, 175, 131, 131, 187, 139, 139, 203,
    0, 0, 0, 7, 7, 0, 11, 11, 0, 19, 19, 0, 27, 27, 0, 35, 35, 0, 43, 43, 7, 47, 47, 7,
    55, 55, 7, 63, 63, 7, 71, 71, 7, 75, 75, 11, 83, 83, 11, 91, 91, 11, 99, 99, 11, 107, 107, 15,
    7, 0, 0, 15, 0, 0, 23, 0, 0, 31, 0, 0, 39, 0, 0, 47, 0, 0, 55, 0, 0, 63, 0, 0,
    71, 0, 0, 79, 0, 0, 87, 0, 0, 95, 0, 0, 103, 0, 0, 111, 0, 0, 119, 0, 0, 127, 0, 0,
    19, 19, 0, 27, 27, 0, 35, 35, 0, 47, 43, 0, 55, 47, 0, 67, 55, 0, 75, 59, 7, 87, 67, 7,
    95, 71, 7, 107, 75, 11, 119, 83, 15, 131, 87, 19, 139, 91, 19, 151, 95, 27, 163, 99, 31, 175, 103, 35,
    35, 19, 7, 47, 23, 11, 59, 31, 15, 75, 35, 19, 87, 43, 23, 99, 47, 31, 115, 55, 35, 127, 59, 43,
    143, 67, 51, 159, 79, 51, 175, 99, 47, 191, 119, 47, 207, 143, 43, 223, 171, 39, 239, 203, 31, 255, 243, 27,
    11, 7, 0, 27, 19, 0, 43, 35, 15, 55, 43, 19, 71, 51, 27, 83, 55, 35, 99, 63, 43, 111, 71, 51,
    127, 83, 63, 139, 95, 71, 155, 107, 83, 167, 123, 95, 183, 135, 107, 195, 147, 123, 211, 163, 139, 227, 179, 151,
    171, 139, 163, 159, 127, 151, 147, 115, 135, 139, 103, 123, 127, 91, 111, 119, 83, 99, 107, 75, 87, 95, 63, 75,
    87, 55, 67, 75, 47, 55, 67, 39, 47, 55, 31, 35, 43, 23, 27, 35, 19, 19, 23, 11, 11, 15, 7, 7,
    187, 115, 159, 175, 107, 143, 163, 95, 131, 151, 87, 119, 139, 79, 107, 127, 75, 95, 115, 67, 83, 107, 59, 75,
    95, 51, 63, 83, 43, 55, 71, 35, 43, 59, 31, 35, 47, 23, 27, 35, 19, 19, 23, 11, 11, 15, 7, 7,
    219, 195, 187, 203, 179, 167, 191, 163, 155, 175, 151, 139, 163, 135, 123, 151, 123, 111, 135, 111, 95, 123, 99, 83,
    107, 87, 71, 95, 75, 59, 83, 63, 51, 67, 51, 39, 55, 43, 31, 39, 31, 23, 27, 19, 15, 15, 11, 7,
    111, 131, 123, 103, 123, 111, 95, 115, 103, 87, 107, 95, 79, 99, 87, 71, 91, 79, 63, 83, 71, 55, 75, 63,
    47, 67, 55, 43, 59, 47, 35, 51, 39, 31, 43, 31, 23, 35, 23, 15, 27, 19, 11, 19, 11, 7, 11, 7,
    255, 243, 27, 239, 223, 23, 219, 203, 19, 203, 183, 15, 187, 167, 15, 171, 151, 11, 155, 131, 7, 139, 115, 7,
    123, 99, 7, 107, 83, 0, 91, 71, 0, 75, 55, 0, 59, 43, 0, 43, 31, 0, 27, 15, 0, 11, 7, 0,
    0, 0, 255, 11, 11, 239, 19, 19, 223, 27, 27, 207, 35, 35, 191, 43, 43, 175, 47, 47, 159, 47, 47, 143,
    47, 47, 127, 47, 47, 111, 47, 47, 95, 43, 43, 79, 35, 35, 63, 27, 27, 47, 19, 19, 31, 11, 11, 15,
    43, 0, 0, 59, 0, 0, 75, 7, 0, 95, 7, 0, 111, 15, 0, 127, 23, 7, 147, 31, 7, 163, 39, 11,
    183, 51, 15, 195, 75, 27, 207, 99, 43, 219, 127, 59, 227, 151, 79, 231, 171, 95, 239, 191, 119, 247, 211, 139,
    167, 123, 59, 183, 155, 55, 199, 195, 55, 231, 227, 87, 127, 191, 255, 171, 231, 255, 215, 255, 255, 103, 0, 0,
    139, 0, 0, 179, 0, 0, 215, 0, 0, 255, 0, 0, 255, 243, 147, 255, 247, 199, 255, 255, 255, 159, 91, 83,
];

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-triangle model with a 2x2 skin, built byte by byte. Vertex 1
    /// is on a seam and the triangle faces back.
    fn tiny() -> Vec<u8> {
        let mut d = Vec::new();
        let i = |d: &mut Vec<u8>, v: i32| d.extend_from_slice(&v.to_le_bytes());
        let f = |d: &mut Vec<u8>, v: f32| d.extend_from_slice(&v.to_le_bytes());
        d.extend_from_slice(IDENT);
        i(&mut d, VERSION);
        for v in [2.0, 2.0, 2.0, -10.0, 0.0, 5.0] {
            f(&mut d, v);
        }
        d.extend_from_slice(&[0; 16]);
        // 1 skin of 2x2, 3 vertices, 1 triangle, 1 frame.
        for v in [1, 2, 2, 3, 1, 1] {
            i(&mut d, v);
        }
        d.extend_from_slice(&[0; 12]);
        // Single skin: palette indices 0, 15, 251, 255.
        i(&mut d, 0);
        d.extend_from_slice(&[0, 15, 251, 255]);
        // Texture coordinates (on seam, s, t).
        for v in [0, 0, 0, 1, 1, 0, 0, 0, 1] {
            i(&mut d, v);
        }
        // A back-facing triangle.
        for v in [0, 0, 1, 2] {
            i(&mut d, v);
        }
        // Single frame: bounding box, name, then (x, y, z, normal) bytes.
        i(&mut d, 0);
        d.extend_from_slice(&[0; 24]);
        d.extend_from_slice(&[0, 0, 0, 5, 10, 0, 0, 5, 0, 10, 0, 0]);
        d
    }

    /// [`tiny`] with 2 frames, the second a group of 2 poses at 0.25 s.
    fn animated() -> Vec<u8> {
        let mut d = tiny();
        // The frame count, after the 12 header numbers.
        d[68..72].copy_from_slice(&2i32.to_le_bytes());
        d.extend_from_slice(&1i32.to_le_bytes());
        d.extend_from_slice(&2i32.to_le_bytes());
        d.extend_from_slice(&[0; 8]);
        for interval in [0.25f32, 0.5] {
            d.extend_from_slice(&interval.to_le_bytes());
        }
        for x in [1, 2] {
            d.extend_from_slice(&[0; 24]);
            d.extend_from_slice(&[x, 0, 0, 5, 10, 0, 0, 5, 0, 10, 0, 0]);
        }
        d
    }

    #[test]
    fn frames_and_groups_become_poses_and_scenes() {
        let m = Mdl::parse(&animated()).unwrap();
        assert_eq!(m.poses.len(), 3);
        assert_eq!(m.poses[2][0].0, [-6.0, 0.0, 5.0]);
        assert_eq!(m.vertices[0].position, [-10.0, 0.0, 5.0]);
        let scenes: Vec<(usize, usize, f32)> = m.scenes.iter().map(|s| (s.first, s.count, s.fps)).collect();
        assert_eq!(scenes, [(0, 1, 10.0), (1, 2, 4.0)]);
        let data = animated();
        assert!(Mdl::parse(&data[..data.len() - 1]).is_err());
    }

    #[test]
    fn a_tiny_model_reads_like_darkplaces() {
        let m = Mdl::parse(&tiny()).unwrap();
        // Vertex 1 is on a seam and the triangle faces back: its back side
        // replaces it, with half the skin width added to s.
        assert_eq!(m.triangles, vec![[0, 2, 1]]);
        assert_eq!(m.vertices.len(), 3);
        assert_eq!(m.vertices[0].position, [-10.0, 0.0, 5.0]);
        assert_eq!(m.vertices[1].position, [-10.0, 20.0, 5.0]);
        assert_eq!(m.vertices[2].position, [10.0, 0.0, 5.0]);
        assert_eq!(m.vertices[2].texcoord, [0.5 + 0.5, 0.0]);
        assert_eq!(m.vertices[1].texcoord, [0.0, 0.5]);
        // `m_bytenormals[5]` points up.
        assert_eq!(m.vertices[0].normal, [0.0, 0.0, 1.0]);
        let skin = m.skin.unwrap();
        assert_eq!((skin.width, skin.height), (2, 2));
        let rgba = skin.to_rgba(&palette(None));
        assert_eq!(&rgba[..8], &[0, 0, 0, 255, 235, 235, 235, 255]);
        // Index 255 stays opaque, and 251 is not fullbright.
        assert_eq!(&rgba[8..], &[255, 0, 0, 255, 159, 91, 83, 255]);
    }

    #[test]
    fn truncated_or_foreign_files_are_refused() {
        let data = tiny();
        assert!(Mdl::parse(&data[..data.len() - 1]).is_err());
        assert!(Mdl::parse(b"IDP3\0\0\0\0").is_err());
        let mut wrong = data.clone();
        wrong[4] = 7;
        assert!(Mdl::parse(&wrong).is_err());
    }
}
