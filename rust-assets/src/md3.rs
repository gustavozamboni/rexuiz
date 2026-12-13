//! Quake 3 MD3 models (IDP3 version 15).
//!
//! Positions are stored as 16-bit integers in 1/64 Quake units and normals
//! as latitude and longitude bytes. Each surface has its own vertices for
//! every frame; triangles and texture coordinates are shared by all frames.

use anyhow::{ensure, Result};

const MAGIC: &[u8; 4] = b"IDP3";
const VERSION: i32 = 15;
/// Scale of the stored integer positions.
const POSITION_SCALE: f32 = 1.0 / 64.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Surface {
    pub name: String,
    /// First shader name, often an image path such as `models/x/skin.tga`.
    pub shader: String,
    pub triangles: Vec<[u32; 3]>,
    pub texcoords: Vec<[f32; 2]>,
    /// `positions[frame][vertex]` in Quake units.
    pub positions: Vec<Vec<[f32; 3]>>,
    pub normals: Vec<Vec<[f32; 3]>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Md3 {
    pub frame_count: usize,
    pub surfaces: Vec<Surface>,
}

fn i32_at(b: &[u8], o: usize) -> Result<i32> {
    let bytes = b.get(o..o + 4).ok_or_else(|| anyhow::anyhow!("read past the end at {o}"))?;
    Ok(i32::from_le_bytes(bytes.try_into()?))
}

fn count(b: &[u8], o: usize, what: &str) -> Result<usize> {
    let v = i32_at(b, o)?;
    ensure!((0..=1 << 20).contains(&v), "invalid {what} count {v}");
    Ok(v as usize)
}

fn slice<'a>(b: &'a [u8], offset: usize, length: usize) -> Result<&'a [u8]> {
    b.get(offset..offset.checked_add(length).unwrap_or(usize::MAX))
        .ok_or_else(|| anyhow::anyhow!("block at {offset}+{length} is outside the file"))
}

fn c_string(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

/// Decode a packed normal: latitude and longitude, each in 1/256 of a full
/// turn. In MD3 vertices and in the BSP light grid, the first byte is the
/// longitude and the second the latitude, as Quake 3 reads them.
pub(crate) fn decode_normal(lat: u8, lng: u8) -> [f32; 3] {
    let lat = f32::from(lat) * std::f32::consts::TAU / 256.0;
    let lng = f32::from(lng) * std::f32::consts::TAU / 256.0;
    [lat.cos() * lng.sin(), lat.sin() * lng.sin(), lng.cos()]
}

impl Md3 {
    pub fn parse(data: &[u8]) -> Result<Self> {
        ensure!(data.len() >= 108 && &data[..4] == MAGIC, "not an MD3 file");
        let version = i32_at(data, 4)?;
        ensure!(version == VERSION, "unsupported MD3 version {version}");
        let frame_count = count(data, 76, "frame")?;
        let surface_count = count(data, 84, "surface")?;
        let mut offset = i32_at(data, 100)? as usize;

        let mut surfaces = Vec::with_capacity(surface_count);
        for _ in 0..surface_count {
            let s = data.get(offset..).ok_or_else(|| anyhow::anyhow!("surface outside the file"))?;
            ensure!(s.len() >= 108 && &s[..4] == MAGIC, "bad surface header");
            let name = c_string(&s[4..68]);
            let frames = count(s, 72, "surface frame")?;
            let shaders = count(s, 76, "shader")?;
            let verts = count(s, 80, "vertex")?;
            let tris = count(s, 84, "triangle")?;
            let (ofs_tris, ofs_shaders, ofs_st, ofs_xyz, ofs_end) =
                (i32_at(s, 88)?, i32_at(s, 92)?, i32_at(s, 96)?, i32_at(s, 100)?, i32_at(s, 104)?);
            ensure!(
                [ofs_tris, ofs_shaders, ofs_st, ofs_xyz].iter().all(|&o| o >= 0) && ofs_end > 0,
                "negative surface offset"
            );

            let shader = if shaders > 0 { c_string(slice(s, ofs_shaders as usize, 64)?) } else { String::new() };
            let triangles = slice(s, ofs_tris as usize, tris * 12)?
                .chunks_exact(12)
                .map(|t| {
                    let idx: [u32; 3] = std::array::from_fn(|k| i32::from_le_bytes(t[k * 4..k * 4 + 4].try_into().unwrap()) as u32);
                    ensure!(idx.iter().all(|&i| (i as usize) < verts), "triangle index out of range");
                    Ok(idx)
                })
                .collect::<Result<Vec<_>>>()?;
            let texcoords = slice(s, ofs_st as usize, verts * 8)?
                .chunks_exact(8)
                .map(|c| [f32::from_le_bytes(c[..4].try_into().unwrap()), f32::from_le_bytes(c[4..].try_into().unwrap())])
                .collect();
            let xyz = slice(s, ofs_xyz as usize, frames * verts * 8)?;
            let mut positions = Vec::with_capacity(frames);
            let mut normals = Vec::with_capacity(frames);
            for frame in xyz.chunks_exact(verts * 8).take(frames) {
                positions.push(
                    frame
                        .chunks_exact(8)
                        .map(|v| std::array::from_fn(|k| f32::from(i16::from_le_bytes([v[k * 2], v[k * 2 + 1]])) * POSITION_SCALE))
                        .collect(),
                );
                normals.push(frame.chunks_exact(8).map(|v| decode_normal(v[7], v[6])).collect());
            }
            if verts == 0 {
                positions = vec![Vec::new(); frames];
                normals = vec![Vec::new(); frames];
            }
            surfaces.push(Surface { name, shader, triangles, texcoords, positions, normals });
            offset = offset.checked_add(ofs_end as usize).ok_or_else(|| anyhow::anyhow!("surface offset overflow"))?;
        }
        Ok(Self { frame_count, surfaces })
    }
}

/// Parse a `.skin` file: `surface,image` lines. Lines starting with `tag_`
/// name attachment points and are ignored.
pub fn parse_skin(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let (surface, image) = line.trim().split_once(',')?;
            let (surface, image) = (surface.trim(), image.trim());
            (!surface.is_empty() && !image.is_empty() && !surface.starts_with("tag_"))
                .then(|| (surface.to_ascii_lowercase(), image.to_string()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn le(v: i32) -> [u8; 4] {
        v.to_le_bytes()
    }

    /// One surface, one frame, one triangle.
    fn model() -> Vec<u8> {
        let mut surface = Vec::new();
        surface.extend(MAGIC);
        let mut name = b"body".to_vec();
        name.resize(64, 0);
        surface.extend(&name);
        let header = 108;
        let ofs_shaders = header;
        let ofs_tris = ofs_shaders + 68;
        let ofs_st = ofs_tris + 12;
        let ofs_xyz = ofs_st + 3 * 8;
        let ofs_end = ofs_xyz + 3 * 8;
        for v in [0, 1, 1, 3, 1, ofs_tris, ofs_shaders, ofs_st, ofs_xyz, ofs_end] {
            surface.extend(le(v));
        }
        let mut shader = b"models/test/skin.tga".to_vec();
        shader.resize(64, 0);
        surface.extend(&shader);
        surface.extend(le(0));
        for i in [0, 1, 2] {
            surface.extend(le(i));
        }
        for st in [[0.0f32, 0.0], [1.0, 0.0], [0.0, 1.0]] {
            surface.extend(st[0].to_le_bytes());
            surface.extend(st[1].to_le_bytes());
        }
        for xyz in [[0i16, 0, 0], [64, 0, 0], [0, 128, -64]] {
            for c in xyz {
                surface.extend(c.to_le_bytes());
            }
            surface.extend([0u8, 0]); // Normal along +Z.
        }

        let mut out = Vec::new();
        out.extend(MAGIC);
        out.extend(le(VERSION));
        out.resize(72, 0);
        for v in [0, 1, 0, 1, 0, 108, 108, 108, (108 + surface.len()) as i32] {
            out.extend(le(v));
        }
        out.extend(surface);
        out
    }

    #[test]
    fn decodes_positions_texcoords_and_normals() {
        let md3 = Md3::parse(&model()).unwrap();
        assert_eq!(md3.frame_count, 1);
        let s = &md3.surfaces[0];
        assert_eq!((s.name.as_str(), s.shader.as_str()), ("body", "models/test/skin.tga"));
        assert_eq!(s.triangles, [[0, 1, 2]]);
        assert_eq!(s.positions[0], [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 2.0, -1.0]]);
        assert_eq!(s.texcoords[2], [0.0, 1.0]);
        let n = s.normals[0][0];
        assert!(n[0].abs() < 1e-6 && n[1].abs() < 1e-6 && (n[2] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn rejects_truncated_and_out_of_range_data() {
        let data = model();
        assert!(Md3::parse(&data[..data.len() - 4]).is_err());
        let mut bad = data.clone();
        let tri = 108 + 108 + 68; // First triangle index of the surface.
        bad[tri..tri + 4].copy_from_slice(&le(7));
        assert!(Md3::parse(&bad).is_err());
    }

    #[test]
    fn parses_skin_files() {
        let skin = parse_skin("body,models/x/body.tga\ntag_weapon,\n Head , models/x/head.tga \n");
        assert_eq!(skin, [("body".into(), "models/x/body.tga".into()), ("head".into(), "models/x/head.tga".into())]);
    }
}
