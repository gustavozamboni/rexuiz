//! Inter-Quake Models (`INTERQUAKEMODEL`, version 2), as DarkPlacesRM's
//! `Mod_INTERQUAKEMODEL_Load` reads them whatever the file's extension:
//! a DLC's `models/weapons/v_nex.md3` is one. Read two ways: into an
//! [`Md3`] in its rest pose ([`parse`]: one frame, the vertices as
//! stored), for a model without a skeleton; and into a
//! [`SkeletalModel`] ([`parse_skeletal`]) with its joints, poses and
//! animations, for one with ([`is_animated`]), as Blender's exporter
//! writes them. Each mesh is a surface named after it (so
//! `<model>_<skin>.skin` files name them as for an MD3).
//!
//! Layout (all little-endian `u32` after the 16-byte magic): version,
//! file size, flags, text (count, offset), meshes (count, offset), vertex
//! arrays (count, vertices, offset), triangles (count, offset), then
//! adjacency, joints, poses, animations, frames (count, channels,
//! offset), bounds, comments and extensions. A mesh is name and material
//! (text offsets), first
//! vertex, vertices, first triangle, triangles; a vertex array is type,
//! flags, format, components and offset; a triangle is three absolute
//! vertex indices.

use crate::md3::{Md3, Surface};
use crate::skeletal::{Scene, SkeletalModel, Weight};
use anyhow::{Context, Result, bail, ensure};

/// The magic the file starts with.
pub const MAGIC: &[u8; 16] = b"INTERQUAKEMODEL\0";
/// The header's size in bytes: the magic and 27 numbers, enough for
/// [`is_animated`].
pub const HEADER_SIZE: usize = 16 + 27 * 4;

/// Vertex array types and the float format, the only one read (every
/// position, texture coordinate and normal DarkPlacesRM loads is one).
const POSITION: u32 = 0;
const TEXCOORD: u32 = 1;
const NORMAL: u32 = 2;
const BLEND_INDEXES: u32 = 4;
const BLEND_WEIGHTS: u32 = 5;
const UBYTE: u32 = 1;
const FLOAT: u32 = 7;
/// `IQM_LOOP`: an animation that loops.
const LOOP: u32 = 1;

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

/// Whether the IQM in `data` moves: joints, and frames or animations,
/// the case where the engine requires each vertex's joints. Such a model
/// is drawn from its skeleton ([`parse_skeletal`]); the others (joints
/// alone, as `g_lpistol.md3`, without vertex weights) in their rest pose.
pub fn is_animated(data: &[u8]) -> bool {
    let h = |n: usize| u32_at(data, 16 + 4 * n).unwrap_or(0);
    is_iqm(data) && h(0) == 2 && h(13) >= 1 && (h(17) > 0 || h(19) > 0)
}

/// A rigid transform as a row-major 3x4 matrix: `origin` and the unit
/// quaternion `q` (x, y, z, w), as `Matrix4x4_FromDoom3Joint` builds it.
fn joint_matrix(origin: [f32; 3], q: [f32; 4]) -> [f32; 12] {
    let [x, y, z, w] = q;
    [
        1.0 - 2.0 * (y * y + z * z),
        2.0 * (x * y - z * w),
        2.0 * (x * z + y * w),
        origin[0],
        2.0 * (x * y + z * w),
        1.0 - 2.0 * (x * x + z * z),
        2.0 * (y * z - x * w),
        origin[1],
        2.0 * (x * z - y * w),
        2.0 * (y * z + x * w),
        1.0 - 2.0 * (x * x + y * y),
        origin[2],
    ]
}

/// A quaternion as DarkPlacesRM keeps it: w made negative, unit length
/// (a zero one becomes no turn).
fn normalized(mut q: [f32; 4]) -> [f32; 4] {
    if q[3] > 0.0 {
        q = q.map(|c| -c);
    }
    let length = q.iter().map(|c| c * c).sum::<f32>().sqrt();
    if length > 0.0 { q.map(|c| c / length) } else { [0.0, 0.0, 0.0, -1.0] }
}

/// `parent * child` for row-major 3x4 matrices.
fn concat(parent: &[f32; 12], child: &[f32; 12]) -> [f32; 12] {
    std::array::from_fn(|i| {
        let (r, c) = (i / 4, i % 4);
        let sum: f32 = (0..3).map(|k| parent[r * 4 + k] * child[k * 4 + c]).sum();
        if c == 3 { sum + parent[r * 4 + 3] } else { sum }
    })
}

/// The inverse of a rigid 3x4 matrix (a turn and a move, no scale).
fn rigid_inverse(m: &[f32; 12]) -> [f32; 12] {
    let r = |row: usize, col: usize| m[row * 4 + col];
    let t = [m[3], m[7], m[11]];
    std::array::from_fn(|i| {
        let (row, col) = (i / 4, i % 4);
        if col < 3 { r(col, row) } else { -(0..3).map(|k| r(k, row) * t[k]).sum::<f32>() }
    })
}

/// The model in `data` with its skeleton, as `Mod_INTERQUAKEMODEL_Load`
/// reads it:
/// - joints: name, parent (before the joint), origin and rotation; the
///   rest pose of every vertex. Scales are ignored, as in the engine.
/// - frames: each joint's pose, its 10 channels (origin, rotation,
///   scale) an offset plus, for those in its mask, a 16-bit value times
///   a scale, in the frame data; without frames, the joints' rest pose
///   is the one pose.
/// - animations: name, first frame, frames, frame rate, `IQM_LOOP`;
///   without any, one looping "static" scene of frame 0 at 10 fps.
/// - vertices: position, texture coordinates, up to 4 joints each from
///   the blend indexes and weights (bytes, weights out of 255), kept
///   relative to each joint's rest pose, as [`Weight`] wants them.
///
/// Triangles keep the file's order, as the engine does.
pub fn parse_skeletal(data: &[u8]) -> Result<SkeletalModel> {
    let model = parse(data)?;
    let h = |n: usize| u32_at(data, 16 + 4 * n);
    let (num_text, ofs_text) = (h(3)? as usize, h(4)? as usize);
    let (num_arrays, num_vertices, ofs_arrays) = (h(7)? as usize, h(8)? as usize, h(9)? as usize);
    let (num_joints, ofs_joints) = (h(13)? as usize, h(14)? as usize);
    let (num_poses, ofs_poses) = (h(15)? as usize, h(16)? as usize);
    let (num_anims, ofs_anims) = (h(17)? as usize, h(18)? as usize);
    let (num_frames, num_channels, ofs_frames) = (h(19)? as usize, h(20)? as usize, h(21)? as usize);
    ensure!((1..=256).contains(&num_joints), "{num_joints} joints (1 to 256 expected)");
    ensure!(num_frames == 0 || num_poses == num_joints, "{num_poses} poses for {num_joints} joints");
    ensure!(num_anims <= 1 << 16 && num_frames <= 1 << 20 && num_channels <= 10 * num_joints, "invalid animation counts");
    ensure!(ofs_joints + 48 * num_joints <= data.len(), "joints past the end");
    ensure!(ofs_poses + 88 * num_poses <= data.len(), "poses past the end");
    ensure!(ofs_anims + 20 * num_anims <= data.len(), "animations past the end");
    ensure!(ofs_frames + 2 * num_frames * num_channels <= data.len(), "frames past the end");

    // Joints, their rest pose in model space and its inverse.
    let mut parents = Vec::with_capacity(num_joints);
    let mut bone_names = Vec::with_capacity(num_joints);
    let mut rest_local = Vec::with_capacity(num_joints);
    let mut rest_world: Vec<[f32; 12]> = Vec::with_capacity(num_joints);
    for j in 0..num_joints {
        let at = ofs_joints + 48 * j;
        let f = |k: usize| f32_at(data, at + 8 + 4 * k);
        bone_names.push(text(data, ofs_text, num_text, u32_at(data, at)?));
        let parent = u32_at(data, at + 4)? as i32;
        ensure!(parent < j as i32, "joint {j} has parent {parent}");
        parents.push(parent);
        let local = joint_matrix([f(0)?, f(1)?, f(2)?], normalized([f(3)?, f(4)?, f(5)?, f(6)?]));
        let world = match usize::try_from(parent).ok().and_then(|p| rest_world.get(p)) {
            Some(p) => concat(p, &local),
            None => local,
        };
        rest_local.push(local);
        rest_world.push(world);
    }
    let inverse: Vec<[f32; 12]> = rest_world.iter().map(rigid_inverse).collect();

    // Poses, frame by frame.
    let mut poses = Vec::with_capacity(num_frames.max(1) * num_joints);
    if num_frames == 0 {
        poses.extend_from_slice(&rest_local);
    } else {
        let mut channel = ofs_frames;
        let mut next = || -> Result<f32> {
            let bytes = data.get(channel..channel + 2).context("frame data past the end")?;
            channel += 2;
            Ok(f32::from(u16::from_le_bytes([bytes[0], bytes[1]])))
        };
        for _ in 0..num_frames {
            for p in 0..num_poses {
                let at = ofs_poses + 88 * p;
                let mask = u32_at(data, at + 4)?;
                let mut value = [0.0f32; 10];
                for (k, v) in value.iter_mut().enumerate() {
                    let offset = f32_at(data, at + 8 + 4 * k)?;
                    let scale = f32_at(data, at + 48 + 4 * k)?;
                    *v = offset + if mask & (1 << k) != 0 { next()? * scale } else { 0.0 };
                }
                poses.push(joint_matrix([value[0], value[1], value[2]], normalized([value[3], value[4], value[5], value[6]])));
            }
        }
    }
    let pose_count = num_frames.max(1);

    let mut scenes = Vec::with_capacity(num_anims.max(1));
    for a in 0..num_anims {
        let at = ofs_anims + 20 * a;
        let (first, count) = (u32_at(data, at + 4)? as usize, u32_at(data, at + 8)? as usize);
        ensure!(first + count <= pose_count, "animation {a} past the frames");
        let fps = f32_at(data, at + 12)?;
        scenes.push(Scene { first, count, fps: if fps.is_finite() { fps.max(0.0) } else { 0.0 }, looped: u32_at(data, at + 16)? & LOOP != 0 });
    }
    if scenes.is_empty() {
        scenes.push(Scene { first: 0, count: 1, fps: 10.0, looped: true });
    }

    // Each vertex's joints, from the byte arrays.
    let bytes_array = |kind: u32| -> Result<Option<usize>> {
        for n in 0..num_arrays {
            let at = ofs_arrays + 20 * n;
            if u32_at(data, at)? == kind && u32_at(data, at + 8)? == UBYTE && u32_at(data, at + 12)? == 4 {
                let offset = u32_at(data, at + 16)? as usize;
                ensure!(offset + 4 * num_vertices <= data.len(), "vertex array {kind} past the end");
                return Ok(Some(offset));
            }
        }
        Ok(None)
    };
    let indexes = bytes_array(BLEND_INDEXES)?.context("no blend indexes")?;
    let weights = bytes_array(BLEND_WEIGHTS)?.context("no blend weights")?;

    // The meshes' vertices one after the other, as the surfaces number
    // them from their first.
    let h_meshes = (h(5)? as usize, h(6)? as usize);
    let mut vertices = Vec::with_capacity(num_vertices);
    let mut texcoords = Vec::with_capacity(num_vertices);
    let mut surfaces = Vec::with_capacity(model.surfaces.len());
    for (m, surface) in model.surfaces.iter().enumerate() {
        let first_vertex = u32_at(data, h_meshes.1 + 24 * m + 8)? as usize;
        let base = vertices.len() as u32;
        for (v, position) in surface.positions[0].iter().enumerate() {
            let at = first_vertex + v;
            let mut blend = Vec::with_capacity(4);
            for k in 0..4 {
                let (joint, weight) = (data[indexes + 4 * at + k] as usize, data[weights + 4 * at + k]);
                if weight == 0 {
                    continue;
                }
                ensure!(joint < num_joints, "vertex {at} has joint {joint}");
                let influence = f32::from(weight) / 255.0;
                let i = &inverse[joint];
                let local: [f32; 3] = std::array::from_fn(|r| i[r * 4] * position[0] + i[r * 4 + 1] * position[1] + i[r * 4 + 2] * position[2] + i[r * 4 + 3]);
                blend.push(Weight { bone: joint, origin: local.map(|c| c * influence), influence });
            }
            ensure!(!blend.is_empty(), "vertex {at} has no joint");
            vertices.push(blend);
        }
        texcoords.extend_from_slice(&surface.texcoords);
        let triangles = surface.triangles.iter().map(|t| t.map(|i| base + i)).collect();
        surfaces.push(crate::skeletal::Surface { name: surface.name.clone(), shader: surface.shader.clone(), triangles });
    }
    Ok(SkeletalModel { parents, bone_names, poses, pose_count, vertices, texcoords, surfaces, scenes })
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

    /// An animated IQM: one triangle, its last corner on joint `tip`
    /// (child of `root`, 10 up); one looping animation `rise` of 2 frames
    /// at 15 fps, in which the tip rises from 10 to 15 (one frame
    /// channel: its origin's z).
    fn animated() -> Vec<u8> {
        let text = b"\0body\0textures/x\0root\0tip\0rise\0";
        let (root_name, tip_name, rise_name) = (17u32, 22u32, 26u32);
        let mut d = Vec::new();
        let header_size = 16 + 27 * 4;
        let ofs_text = header_size;
        let ofs_meshes = ofs_text + text.len();
        let ofs_arrays = ofs_meshes + 24;
        let ofs_positions = ofs_arrays + 4 * 20;
        let ofs_texcoords = ofs_positions + 3 * 12;
        let ofs_indexes = ofs_texcoords + 3 * 8;
        let ofs_weights = ofs_indexes + 3 * 4;
        let ofs_triangles = ofs_weights + 3 * 4;
        let ofs_joints = ofs_triangles + 12;
        let ofs_poses = ofs_joints + 2 * 48;
        let ofs_anims = ofs_poses + 2 * 88;
        let ofs_frames = ofs_anims + 20;
        let size = ofs_frames + 2 * 2;
        let mut header = [0u32; 27];
        header[0] = 2;
        header[1] = size as u32;
        (header[3], header[4]) = (text.len() as u32, ofs_text as u32);
        (header[5], header[6]) = (1, ofs_meshes as u32);
        (header[7], header[8], header[9]) = (4, 3, ofs_arrays as u32);
        (header[10], header[11]) = (1, ofs_triangles as u32);
        (header[13], header[14]) = (2, ofs_joints as u32);
        (header[15], header[16]) = (2, ofs_poses as u32);
        (header[17], header[18]) = (1, ofs_anims as u32);
        (header[19], header[20], header[21]) = (2, 1, ofs_frames as u32);
        let u = |d: &mut Vec<u8>, v: u32| d.extend_from_slice(&v.to_le_bytes());
        let f = |d: &mut Vec<u8>, v: f32| d.extend_from_slice(&v.to_le_bytes());
        d.extend_from_slice(MAGIC);
        for v in header {
            u(&mut d, v);
        }
        d.extend_from_slice(text);
        for v in [1u32, 6, 0, 3, 0, 1] {
            u(&mut d, v);
        }
        for (kind, format, size, offset) in [(POSITION, FLOAT, 3, ofs_positions), (TEXCOORD, FLOAT, 2, ofs_texcoords), (BLEND_INDEXES, UBYTE, 4, ofs_indexes), (BLEND_WEIGHTS, UBYTE, 4, ofs_weights)] {
            for v in [kind, 0, format, size, offset as u32] {
                u(&mut d, v);
            }
        }
        for v in [0.0, 0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 10.0, 10.0] {
            f(&mut d, v);
        }
        for v in [0.0, 0.0, 1.0, 0.0, 0.0, 1.0] {
            f(&mut d, v);
        }
        d.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0]);
        d.extend_from_slice(&[255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0]);
        for v in [0u32, 1, 2] {
            u(&mut d, v);
        }
        // Joints: name, parent, origin, rotation (x, y, z, w), scale.
        for (name, parent, z) in [(root_name, -1i32, 0.0), (tip_name, 0, 10.0)] {
            u(&mut d, name);
            u(&mut d, parent as u32);
            for v in [0.0, 0.0, z, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0] {
                f(&mut d, v);
            }
        }
        // Poses: parent, mask, 10 offsets, 10 scales; the tip's z moves.
        for (parent, mask, z) in [(-1i32, 0u32, 0.0), (0, 4, 10.0)] {
            u(&mut d, parent as u32);
            u(&mut d, mask);
            for v in [0.0, 0.0, z, 0.0, 0.0, 0.0, -1.0, 1.0, 1.0, 1.0] {
                f(&mut d, v);
            }
            for _ in 0..10 {
                f(&mut d, 1.0);
            }
        }
        for v in [rise_name, 0, 2] {
            u(&mut d, v);
        }
        f(&mut d, 15.0);
        u(&mut d, LOOP);
        for v in [0u16, 5] {
            d.extend_from_slice(&v.to_le_bytes());
        }
        assert_eq!(d.len(), size);
        d
    }

    #[test]
    fn animated_models_move_with_their_joints() {
        let data = animated();
        assert!(is_animated(&data) && !is_animated(&model()));
        let m = SkeletalModel::parse(&data).unwrap();
        assert_eq!((m.bone_names.clone(), m.parents.clone(), m.pose_count), (vec!["root".to_string(), "tip".into()], vec![-1, 0], 2));
        assert_eq!(m.scenes, [Scene { first: 0, count: 2, fps: 15.0, looped: true }]);
        assert_eq!((m.surfaces[0].name.as_str(), m.surfaces[0].shader.as_str()), ("body", "textures/x"));
        let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4);
        // Frame 0 is the rest pose; frame 1 lifts the tip by 5; halfway,
        // by 2.5. The corners on the root stay.
        let rest = m.pose_vertices(0, 0, 0.0);
        assert!(close(rest[0], [0.0, 0.0, 0.0]) && close(rest[1], [10.0, 0.0, 0.0]) && close(rest[2], [0.0, 10.0, 10.0]), "{rest:?}");
        assert!(close(m.pose_vertices(1, 1, 0.0)[2], [0.0, 10.0, 15.0]));
        assert!(close(m.pose_vertices(0, 1, 0.5)[2], [0.0, 10.0, 12.5]));
        assert!(close(m.pose_vertices(1, 1, 0.0)[1], [10.0, 0.0, 0.0]));
        // A turn: the inverse undoes it.
        let turn = joint_matrix([1.0, 2.0, 3.0], normalized([0.0, 0.0, 0.7071, 0.7071]));
        let back = concat(&rigid_inverse(&turn), &turn);
        assert!(back.iter().zip([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]).all(|(a, b)| (a - b).abs() < 1e-4), "{back:?}");
        // Cut short, it is refused.
        assert!(SkeletalModel::parse(&data[..data.len() - 2]).is_err());
    }

    /// A real IQM, named by `IQM_FILE`: it parses with its skeleton,
    /// and its poses move its vertices. Run with
    /// `IQM_FILE=path cargo test -p rexuiz-assets real_iqm -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs an IQM file (IQM_FILE)"]
    fn real_iqm_animates() {
        let path = std::env::var("IQM_FILE").expect("IQM_FILE");
        let data = std::fs::read(&path).unwrap();
        assert!(is_animated(&data));
        let m = SkeletalModel::parse(&data).unwrap();
        println!("{} joints {:?}, {} poses, scenes {:?}", m.bone_names.len(), m.bone_names, m.pose_count, m.scenes);
        let (first, last) = (m.pose_vertices(0, 0, 0.0), m.pose_vertices(m.pose_count - 1, m.pose_count - 1, 0.0));
        let moved = first.iter().zip(&last).map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0f32, f32::max)).fold(0.0f32, f32::max);
        let rest = parse(&data).unwrap();
        let off = rest.surfaces.iter().flat_map(|s| &s.positions[0]).zip(&first).map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0f32, f32::max)).fold(0.0f32, f32::max);
        println!("{} vertices; first pose off the rest pose by {off}; last pose moved {moved}", first.len());
        assert!(first.iter().flatten().all(|c| c.is_finite()));
        // The joints' places in model space, pose by pose.
        for pose in [0, m.pose_count / 3, m.pose_count / 2, m.pose_count - 1] {
            let bones = m.bone_matrices(pose, pose, 0.0);
            println!("pose {pose}: {:?}", bones.iter().map(|b| [b[3], b[7], b[11]]).collect::<Vec<_>>());
        }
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
