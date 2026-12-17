//! Inter-Quake Models (`INTERQUAKEMODEL`, version 2), as DarkPlacesRM's
//! `Mod_INTERQUAKEMODEL_Load` reads them whatever the file's extension:
//! a DLC's `models/weapons/v_nex.md3` is one. Read here into an [`Md3`],
//! each mesh a surface named after it (so `<model>_<skin>.skin` files name
//! them as for an MD3), in its rest pose: one frame, the vertices as
//! stored, the skeleton and its animations left out.
//!
//! Layout (all little-endian `u32` after the 16-byte magic): version,
//! file size, flags, text (count, offset), meshes (count, offset), vertex
//! arrays (count, vertices, offset), triangles (count, offset), then
//! adjacency, joints, poses, animations, frames, bounds, comments and
//! extensions, not read. A mesh is name and material (text offsets), first
//! vertex, vertices, first triangle, triangles; a vertex array is type,
//! flags, format, components and offset; a triangle is three absolute
//! vertex indices.

use crate::md3::{Md3, Surface};
use anyhow::{Context, Result, bail, ensure};

/// The magic the file starts with.
pub const MAGIC: &[u8; 16] = b"INTERQUAKEMODEL\0";

/// Vertex array types and the float format, the only one read (every
/// position, texture coordinate and normal DarkPlacesRM loads is one).
const POSITION: u32 = 0;
const TEXCOORD: u32 = 1;
const NORMAL: u32 = 2;
const FLOAT: u32 = 7;

/// Whether `data` is an IQM file.
pub fn is_iqm(data: &[u8]) -> bool {
    data.starts_with(MAGIC)
}

fn u32_at(b: &[u8], o: usize) -> Result<u32> {
    let bytes = b.get(o..o + 4).with_context(|| format!("read past the end at {o}"))?;
    Ok(u32::from_le_bytes(bytes.try_into()?))
}

fn f32_at(b: &[u8], o: usize) -> Result<f32> {
    Ok(f32::from_bits(u32_at(b, o)?))
}

/// The zero-terminated string at `offset` in the text block.
fn text(b: &[u8], base: usize, size: usize, offset: u32) -> String {
    let offset = offset as usize;
    if offset >= size {
        return String::new();
    }
    let start = base + offset;
    let end = b[start..(base + size).min(b.len())].iter().position(|&c| c == 0).map_or(base + size, |n| start + n);
    String::from_utf8_lossy(&b[start..end.min(b.len())]).into_owned()
}

/// The model in `data` as an [`Md3`] of one frame.
pub fn parse(data: &[u8]) -> Result<Md3> {
    ensure!(is_iqm(data), "not an IQM file");
    let h = |n: usize| u32_at(data, 16 + 4 * n);
    let version = h(0)?;
    ensure!(version == 2, "IQM version {version} (2 expected)");
    let (num_text, ofs_text) = (h(3)? as usize, h(4)? as usize);
    let (num_meshes, ofs_meshes) = (h(5)? as usize, h(6)? as usize);
    let (num_arrays, num_vertices, ofs_arrays) = (h(7)? as usize, h(8)? as usize, h(9)? as usize);
    let (num_triangles, ofs_triangles) = (h(10)? as usize, h(11)? as usize);
    ensure!(num_meshes <= 1 << 16 && num_arrays <= 64 && num_vertices <= 1 << 22 && num_triangles <= 1 << 22, "invalid counts");
    ensure!(ofs_text.checked_add(num_text).is_some_and(|end| end <= data.len()), "text past the end");

    // The vertex arrays: each a float array of `size` components.
    let array = |kind: u32| -> Result<Option<(usize, usize)>> {
        for n in 0..num_arrays {
            let at = ofs_arrays + 20 * n;
            if u32_at(data, at)? != kind {
                continue;
            }
            let (format, size, offset) = (u32_at(data, at + 8)?, u32_at(data, at + 12)? as usize, u32_at(data, at + 16)? as usize);
            if format != FLOAT {
                bail!("vertex array {kind} in format {format} (floats expected)");
            }
            ensure!((1..=4).contains(&size), "vertex array {kind} of {size} components");
            ensure!(offset + 4 * size * num_vertices <= data.len(), "vertex array {kind} past the end");
            return Ok(Some((offset, size)));
        }
        Ok(None)
    };
    let (positions, position_size) = array(POSITION)?.context("no vertex positions")?;
    ensure!(position_size >= 3, "positions of {position_size} components");
    let texcoords = array(TEXCOORD)?;
    let normals = array(NORMAL)?.filter(|(_, size)| *size >= 3);
    let vector = |(offset, size): (usize, usize), v: usize, n: usize| f32_at(data, offset + 4 * (size * v + n));
    ensure!(ofs_triangles + 12 * num_triangles <= data.len(), "triangles past the end");

    let mut surfaces = Vec::with_capacity(num_meshes);
    for m in 0..num_meshes {
        let at = ofs_meshes + 24 * m;
        let name = text(data, ofs_text, num_text, u32_at(data, at)?);
        let material = text(data, ofs_text, num_text, u32_at(data, at + 4)?);
        let (first_vertex, vertices) = (u32_at(data, at + 8)? as usize, u32_at(data, at + 12)? as usize);
        let (first_triangle, triangles) = (u32_at(data, at + 16)? as usize, u32_at(data, at + 20)? as usize);
        ensure!(first_vertex + vertices <= num_vertices && first_triangle + triangles <= num_triangles, "mesh {name} out of range");
        let range = first_vertex..first_vertex + vertices;
        let position: Vec<[f32; 3]> = range.clone().map(|v| Ok([vector((positions, position_size), v, 0)?, vector((positions, position_size), v, 1)?, vector((positions, position_size), v, 2)?])).collect::<Result<_>>()?;
        let normal: Vec<[f32; 3]> = match normals {
            Some(array) => range.clone().map(|v| Ok([vector(array, v, 0)?, vector(array, v, 1)?, vector(array, v, 2)?])).collect::<Result<_>>()?,
            None => vec![[0.0, 0.0, 1.0]; vertices],
        };
        let texcoord: Vec<[f32; 2]> = match texcoords {
            Some(array) if array.1 >= 2 => range.clone().map(|v| Ok([vector(array, v, 0)?, vector(array, v, 1)?])).collect::<Result<_>>()?,
            _ => vec![[0.0; 2]; vertices],
        };
        // Absolute indices, made the mesh's own; one outside it is an
        // error, as in the engine.
        let mut tris = Vec::with_capacity(triangles);
        for t in first_triangle..first_triangle + triangles {
            let mut tri = [0u32; 3];
            for (k, corner) in tri.iter_mut().enumerate() {
                let index = u32_at(data, ofs_triangles + 12 * t + 4 * k)? as usize;
                ensure!(range.contains(&index), "mesh {name}: vertex {index} outside it");
                *corner = (index - first_vertex) as u32;
            }
            tris.push(tri);
        }
        surfaces.push(Surface { name, shader: material, triangles: tris, texcoords: texcoord, positions: vec![position], normals: vec![normal] });
    }
    Ok(Md3 { frame_count: 1, surfaces })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-mesh IQM: a triangle with positions, texture coordinates and
    /// normals, named `body` with material `textures/x`.
    pub(crate) fn model() -> Vec<u8> {
        let text = b"\0body\0textures/x\0";
        let header_size = 16 + 27 * 4;
        let ofs_text = header_size;
        let ofs_meshes = ofs_text + text.len();
        let ofs_arrays = ofs_meshes + 24;
        let ofs_positions = ofs_arrays + 3 * 20;
        let ofs_texcoords = ofs_positions + 3 * 12;
        let ofs_normals = ofs_texcoords + 3 * 8;
        let ofs_triangles = ofs_normals + 3 * 12;
        let size = ofs_triangles + 12;
        let mut d = Vec::with_capacity(size);
        d.extend_from_slice(MAGIC);
        let mut header = [0u32; 27];
        header[0] = 2;
        header[1] = size as u32;
        header[3] = text.len() as u32;
        header[4] = ofs_text as u32;
        header[5] = 1;
        header[6] = ofs_meshes as u32;
        header[7] = 3;
        header[8] = 3;
        header[9] = ofs_arrays as u32;
        header[10] = 1;
        header[11] = ofs_triangles as u32;
        for v in header {
            d.extend_from_slice(&v.to_le_bytes());
        }
        d.extend_from_slice(text);
        for v in [1u32, 6, 0, 3, 0, 1] {
            d.extend_from_slice(&v.to_le_bytes());
        }
        for (kind, size, offset) in [(POSITION, 3, ofs_positions), (TEXCOORD, 2, ofs_texcoords), (NORMAL, 3, ofs_normals)] {
            for v in [kind, 0, FLOAT, size, offset as u32] {
                d.extend_from_slice(&v.to_le_bytes());
            }
        }
        for v in [0.0f32, 0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 10.0, 5.0] {
            d.extend_from_slice(&v.to_le_bytes());
        }
        for v in [0.0f32, 0.0, 1.0, 0.0, 0.0, 1.0] {
            d.extend_from_slice(&v.to_le_bytes());
        }
        for _ in 0..3 {
            for v in [0.0f32, 0.0, 1.0] {
                d.extend_from_slice(&v.to_le_bytes());
            }
        }
        for v in [0u32, 1, 2] {
            d.extend_from_slice(&v.to_le_bytes());
        }
        assert_eq!(d.len(), size);
        d
    }

    #[test]
    fn reads_meshes_in_the_rest_pose() {
        let m = parse(&model()).unwrap();
        assert_eq!(m.frame_count, 1);
        let s = &m.surfaces[0];
        assert_eq!((s.name.as_str(), s.shader.as_str()), ("body", "textures/x"));
        assert_eq!(s.triangles, [[0, 1, 2]]);
        assert_eq!(s.positions[0][2], [0.0, 10.0, 5.0]);
        assert_eq!(s.texcoords[1], [1.0, 0.0]);
        assert_eq!(s.normals[0][0], [0.0, 0.0, 1.0]);
    }

    #[test]
    fn refuses_what_it_cannot_read() {
        let good = model();
        assert!(parse(&good[..good.len() - 4]).is_err());
        let mut version = good.clone();
        version[16] = 1;
        assert!(parse(&version).is_err());
        assert!(parse(b"IDP3").is_err());
    }
}
