//! Skeletal models of Rexuiz's players, in DarkPlacesRM's formats: ZYM
//! ("ZYMOTICMODEL" type 1, `Mod_ZYMOTICMODEL_Load`), DPM
//! ("DARKPLACESMODEL" type 2, `Mod_DARKPLACESMODEL_Load`) and IQM
//! ([`crate::iqm::parse_skeletal`]); beyond the engine, glTF
//! ([`crate::gltf`]). As in the engine, the format comes
//! from the first bytes, not the extension: Rexuiz ships DPM files named
//! `.zym`.
//!
//! Every number is big-endian. A pose gives every bone a 3x4 matrix
//! relative to its parent. A ZYM vertex hangs off one bone; a DPM vertex
//! blends several, each with a position already scaled by its influence.
//! Scenes (or the `<model>.framegroups` file that replaces them) name
//! ranges of poses played at a frame rate.

use anyhow::{bail, ensure, Context, Result};

/// A range of poses played as one animation.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub first: usize,
    pub count: usize,
    /// Frames per second.
    pub fps: f32,
    pub looped: bool,
}

#[derive(Debug, Clone)]
pub struct Surface {
    /// The name `<model>_<skin>.skin` files give a shader to: the shader
    /// itself in ZYM and DPM, the mesh's name in IQM.
    pub name: String,
    pub shader: String,
    /// Triangles, already turned to the winding used by the renderer.
    pub triangles: Vec<[u32; 3]>,
}

/// One bone's share of a vertex.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Weight {
    pub bone: usize,
    /// Position relative to the bone, already multiplied by `influence`.
    pub origin: [f32; 3],
    /// Share of the bone's translation, from 0 to 1.
    pub influence: f32,
}

#[derive(Debug, Clone)]
pub struct SkeletalModel {
    /// Parent of each bone, or a negative value for a root. Parents come
    /// before their children.
    pub parents: Vec<i32>,
    /// Name of each bone, such as `bip01 r hand` where the game attaches
    /// the weapon.
    pub bone_names: Vec<String>,
    /// `pose_count * bone_count` row-major 3x4 matrices, relative to the
    /// parent bone.
    pub poses: Vec<[f32; 12]>,
    pub pose_count: usize,
    /// For each vertex, the bones that move it.
    pub vertices: Vec<Vec<Weight>>,
    /// Texture coordinates (ZYM's t is flipped, as DarkPlacesRM does).
    pub texcoords: Vec<[f32; 2]>,
    pub surfaces: Vec<Surface>,
    pub scenes: Vec<Scene>,
}

struct Reader<'a> {
    data: &'a [u8],
}

impl Reader<'_> {
    fn bytes(&self, at: usize, n: usize) -> Result<&[u8]> {
        self.data.get(at..at.checked_add(n).context("offset overflow")?).context("model data out of bounds")
    }

    fn int(&self, at: usize) -> Result<i32> {
        Ok(i32::from_be_bytes(self.bytes(at, 4)?.try_into()?))
    }

    fn float(&self, at: usize) -> Result<f32> {
        Ok(f32::from_be_bytes(self.bytes(at, 4)?.try_into()?))
    }

    fn name(&self, at: usize) -> Result<String> {
        let raw = self.bytes(at, 32)?;
        let end = raw.iter().position(|&b| b == 0).unwrap_or(32);
        Ok(String::from_utf8_lossy(&raw[..end]).into_owned())
    }

    /// A lump: start and length, checked against the file.
    fn lump(&self, index: usize) -> Result<(usize, usize)> {
        let at = 68 + index * 8;
        let (start, length) = (self.int(at)?, self.int(at + 4)?);
        ensure!(start >= 0 && length >= 0, "negative lump {index}");
        let (start, length) = (start as usize, length as usize);
        self.bytes(start, length)?;
        Ok((start, length))
    }
}

/// Lumps in header order.
const SCENES: usize = 0;
const POSES: usize = 1;
const BONES: usize = 2;
const VERT_BONE_COUNTS: usize = 3;
const VERTS: usize = 4;
const TEXCOORDS: usize = 5;
const RENDER: usize = 6;
const SHADERS: usize = 7;

impl SkeletalModel {
    /// Parse a ZYM, DPM or IQM model, chosen by its first bytes.
    pub fn parse(data: &[u8]) -> Result<Self> {
        if data.starts_with(b"DARKPLACESMODEL\0") {
            return Self::parse_dpm(data);
        }
        if crate::iqm::is_iqm(data) {
            return crate::iqm::parse_skeletal(data);
        }
        // A glTF whose data is all inside (a `.glb`, or data URIs): one
        // with files beside it needs [`crate::gltf::parse`]'s reader.
        if crate::gltf::is_gltf(data) {
            return crate::gltf::parse(data, "", &|_| None, false).map(|m| m.skeleton);
        }
        Self::parse_zym(data)
    }

    fn parse_zym(data: &[u8]) -> Result<Self> {
        let r = Reader { data };
        ensure!(r.bytes(0, 12)? == b"ZYMOTICMODEL", "not a ZYM or DPM model");
        ensure!(r.int(12)? == 1, "only skeletal pose (type 1) ZYM models are supported");
        let count = |at: usize| -> Result<usize> {
            let n = r.int(at)?;
            ensure!(n >= 0, "negative count");
            Ok(n as usize)
        };
        let (vertex_count, triangle_count, shader_count, bone_count, scene_count) =
            (count(48)?, count(52)?, count(56)?, count(60)?, count(64)?);
        ensure!(vertex_count >= 3 && triangle_count >= 1 && shader_count >= 1, "no geometry");
        ensure!(bone_count >= 1 && scene_count >= 1, "no animation");

        let (bones_at, _) = r.lump(BONES)?;
        let mut parents = Vec::with_capacity(bone_count);
        let mut bone_names = Vec::with_capacity(bone_count);
        for i in 0..bone_count {
            // name[32], flags, parent.
            let parent = r.int(bones_at + i * 40 + 36)?;
            ensure!(parent < i as i32, "bone {i} has parent {parent}");
            parents.push(parent);
            bone_names.push(r.name(bones_at + i * 40)?);
        }

        let (poses_at, poses_len) = r.lump(POSES)?;
        let pose_count = poses_len / 48 / bone_count;
        ensure!(pose_count >= 1, "no poses");
        let mut poses = Vec::with_capacity(pose_count * bone_count);
        for i in 0..pose_count * bone_count {
            let mut m = [0.0; 12];
            for (k, value) in m.iter_mut().enumerate() {
                *value = r.float(poses_at + (i * 12 + k) * 4)?;
            }
            poses.push(m);
        }

        let (scenes_at, _) = r.lump(SCENES)?;
        let mut scenes = Vec::with_capacity(scene_count);
        for i in 0..scene_count {
            let at = scenes_at + i * 76;
            let (first, length) = (r.int(at + 68)?, r.int(at + 72)?);
            ensure!(first >= 0 && length >= 0 && (first + length) as usize <= pose_count, "scene {i} out of range");
            // name[32], mins, maxs, radius, then framerate at 60.
            let fps = r.float(at + 60)?;
            ensure!(fps >= 0.0, "scene {i} has a negative frame rate");
            scenes.push(Scene { first: first as usize, count: length as usize, fps, looped: r.int(at + 64)? & 1 == 0 });
        }

        let (counts_at, _) = r.lump(VERT_BONE_COUNTS)?;
        let (verts_at, _) = r.lump(VERTS)?;
        let mut vertices = Vec::with_capacity(vertex_count);
        for i in 0..vertex_count {
            // "vertex weight support is impossible in this format"
            ensure!(r.int(counts_at + i * 4)? == 1, "vertex {i} has several bones");
            let at = verts_at + i * 16;
            let bone = r.int(at)?;
            ensure!(bone >= 0 && (bone as usize) < bone_count, "vertex {i} has bone {bone}");
            let origin = [r.float(at + 4)?, r.float(at + 8)?, r.float(at + 12)?];
            vertices.push(vec![Weight { bone: bone as usize, origin, influence: 1.0 }]);
        }

        let (tc_at, _) = r.lump(TEXCOORDS)?;
        let texcoords = (0..vertex_count)
            .map(|i| Ok([r.float(tc_at + i * 8)?, 1.0 - r.float(tc_at + i * 8 + 4)?]))
            .collect::<Result<Vec<_>>>()?;

        let (render_at, render_len) = r.lump(RENDER)?;
        ensure!(render_len == shader_count * 4 + triangle_count * 12, "render list has the wrong size");
        let (shaders_at, _) = r.lump(SHADERS)?;
        let mut at = render_at;
        let mut surfaces = Vec::with_capacity(shader_count);
        for s in 0..shader_count {
            let n = r.int(at)?;
            ensure!(n >= 0, "negative triangle count");
            at += 4;
            let mut triangles = Vec::with_capacity(n as usize);
            for _ in 0..n {
                let index = |k: usize| -> Result<u32> {
                    let i = r.int(at + k * 4)?;
                    if i < 0 || i as usize >= vertex_count {
                        bail!("triangle index {i} out of range");
                    }
                    Ok(i as u32)
                };
                // DarkPlacesRM stores them as 2, 1, 0.
                triangles.push([index(2)?, index(1)?, index(0)?]);
                at += 12;
            }
            let shader = r.name(shaders_at + s * 32)?;
            surfaces.push(Surface { name: shader.clone(), shader, triangles });
        }
        ensure!(at == render_at + render_len, "render list has the wrong size");
        Ok(Self { parents, bone_names, poses, pose_count, vertices, texcoords, surfaces, scenes })
    }

    /// DPM: header, then bones, meshes and frames at the offsets it gives.
    fn parse_dpm(data: &[u8]) -> Result<Self> {
        let r = Reader { data };
        ensure!(r.int(16)? == 2, "only hierarchical skeletal (type 2) DPM models are supported");
        let count = |at: usize| -> Result<usize> {
            let n = r.int(at)?;
            ensure!(n >= 0, "negative count");
            Ok(n as usize)
        };
        // id[16], type, filesize, mins[3], maxs[3], yawradius, allradius.
        let (bone_count, mesh_count, frame_count) = (count(56)?, count(60)?, count(64)?);
        let (bones_at, meshes_at, frames_at) = (count(68)?, count(72)?, count(76)?);
        ensure!(bone_count >= 1 && mesh_count >= 1 && frame_count >= 1, "empty DPM model");

        let mut parents = Vec::with_capacity(bone_count);
        let mut bone_names = Vec::with_capacity(bone_count);
        for i in 0..bone_count {
            // name[32], parent, flags.
            let parent = r.int(bones_at + i * 40 + 32)?;
            ensure!(parent < i as i32, "bone {i} has parent {parent}");
            parents.push(parent);
            bone_names.push(r.name(bones_at + i * 40)?);
        }
        // Each frame is one pose, played on its own at 10 fps by default.
        let mut poses = Vec::with_capacity(frame_count * bone_count);
        let mut scenes = Vec::with_capacity(frame_count);
        for f in 0..frame_count {
            // name[32], mins, maxs, yawradius, allradius, then the poses.
            let at = count(frames_at + f * 68 + 64)?;
            for b in 0..bone_count {
                let mut m = [0.0; 12];
                for (k, value) in m.iter_mut().enumerate() {
                    *value = r.float(at + (b * 12 + k) * 4)?;
                }
                poses.push(m);
            }
            scenes.push(Scene { first: f, count: 1, fps: 10.0, looped: true });
        }

        let mut vertices = Vec::new();
        let mut texcoords = Vec::new();
        let mut surfaces = Vec::with_capacity(mesh_count);
        for m in 0..mesh_count {
            let at = meshes_at + m * 56;
            let (vertex_count, triangle_count) = (count(at + 32)?, count(at + 36)?);
            let (verts_at, tc_at, indices_at) = (count(at + 40)?, count(at + 44)?, count(at + 48)?);
            let first = vertices.len() as u32;
            let mut p = verts_at;
            for _ in 0..vertex_count {
                let n = count(p)?;
                ensure!(n >= 1, "vertex without bones");
                p += 4;
                let mut weights = Vec::with_capacity(n);
                for _ in 0..n {
                    let bone = count(p + 28)?;
                    ensure!(bone < bone_count, "vertex has bone {bone}");
                    weights.push(Weight {
                        bone,
                        origin: [r.float(p)?, r.float(p + 4)?, r.float(p + 8)?],
                        influence: r.float(p + 12)?,
                    });
                    p += 32;
                }
                vertices.push(weights);
            }
            for v in 0..vertex_count {
                texcoords.push([r.float(tc_at + v * 8)?, r.float(tc_at + v * 8 + 4)?]);
            }
            let mut triangles = Vec::with_capacity(triangle_count);
            for t in 0..triangle_count {
                let index = |k: usize| -> Result<u32> {
                    let i = count(indices_at + (t * 3 + k) * 4)?;
                    ensure!(i < vertex_count, "triangle index {i} out of range");
                    Ok(first + i as u32)
                };
                triangles.push([index(2)?, index(1)?, index(0)?]);
            }
            let shader = r.name(at)?;
            surfaces.push(Surface { name: shader.clone(), shader, triangles });
        }
        // DarkPlacesRM rescales child bones by the length of the root's
        // first row, for old exporters. Every Rexuiz player has 1; refuse
        // the others rather than draw them wrong.
        let root = poses[0];
        let scale = (root[0] * root[0] + root[1] * root[1] + root[2] * root[2]).sqrt();
        ensure!((scale - 1.0).abs() < 1e-3, "DPM model scale {scale} is not supported");
        Ok(Self { parents, bone_names, poses, pose_count: frame_count, vertices, texcoords, surfaces, scenes })
    }

    fn bone_count(&self) -> usize {
        self.parents.len()
    }

    /// Index of the bone named `name`, ignoring case.
    pub fn bone(&self, name: &str) -> Option<usize> {
        self.bone_names.iter().position(|b| b.eq_ignore_ascii_case(name))
    }

    /// Vertex positions for a blend of poses `a` and `b` (`lerp` 0 is `a`).
    pub fn pose_vertices(&self, a: usize, b: usize, lerp: f32) -> Vec<[f32; 3]> {
        self.skin(&self.bone_matrices(a, b, lerp))
    }

    /// Each bone's matrix in model space for a blend of poses `a` and `b`.
    /// The blended rows are not renormalized: a bone shrinks slightly
    /// between two distant poses, as with any linear blend.
    pub fn bone_matrices(&self, a: usize, b: usize, lerp: f32) -> Vec<[f32; 12]> {
        self.blended_bone_matrices(&[(a, 1.0 - lerp), (b, lerp)])
    }

    /// Each bone's matrix in model space for poses blended by weight
    /// (`frameblend_t`: `(pose, lerp)`), as `Mod_Skeletal_AnimateVertices`
    /// does: each bone's matrix relative to its parent is the weighted sum
    /// of the poses', then the parents' are applied. The weights are used
    /// as given (DarkPlacesRM's add up to 1). A pose past the last is the
    /// last.
    pub fn blended_bone_matrices(&self, blend: &[(usize, f32)]) -> Vec<[f32; 12]> {
        let n = self.bone_count();
        let last = self.pose_count.saturating_sub(1);
        let mut world: Vec<[f32; 12]> = Vec::with_capacity(n);
        for bone in 0..n {
            let mut local = [0.0f32; 12];
            for &(pose, weight) in blend.iter().filter(|(_, w)| *w > 0.0) {
                let p = &self.poses[pose.min(last) * n + bone];
                for (l, v) in local.iter_mut().zip(p) {
                    *l += v * weight;
                }
            }
            let m = match usize::try_from(self.parents[bone]).ok().and_then(|p| world.get(p)) {
                Some(parent) => concat(parent, &local),
                None => local,
            };
            world.push(m);
        }
        world
    }

    /// Vertex positions for bone matrices from [`Self::bone_matrices`].
    pub fn skin(&self, world: &[[f32; 12]]) -> Vec<[f32; 3]> {
        self.vertices
            .iter()
            .map(|weights| {
                let mut out = [0.0; 3];
                for w in weights {
                    let (m, p) = (&world[w.bone], w.origin);
                    for (r, value) in out.iter_mut().enumerate() {
                        *value += m[r * 4] * p[0] + m[r * 4 + 1] * p[1] + m[r * 4 + 2] * p[2] + w.influence * m[r * 4 + 3];
                    }
                }
                out
            })
            .collect()
    }
}

/// `R_ConcatTransforms`: `parent * child` for 3x4 matrices.
fn concat(parent: &[f32; 12], child: &[f32; 12]) -> [f32; 12] {
    std::array::from_fn(|i| {
        let (r, c) = (i / 4, i % 4);
        let sum: f32 = (0..3).map(|k| parent[r * 4 + k] * child[k * 4 + c]).sum();
        if c == 3 { sum + parent[r * 4 + 3] } else { sum }
    })
}

/// Parse a `.framegroups` file as `Mod_FrameGroupify` does, for a model
/// of `pose_count` poses: one `first count [fps [loop [name]]]` scene per
/// line, anything after `//` a comment, fps 20 and looping when left
/// out, a line without a count skipped. Numbers read as `atoi` and
/// `atof` do (a leading number, else 0). Each scene is bounded to the
/// poses: its first in `0..pose_count`, its count at least 1 and not
/// past the last pose, its fps at least 1. Empty when no scene is found,
/// which keeps the model's own scenes.
pub fn parse_framegroups(text: &str, pose_count: usize) -> Vec<Scene> {
    let last = pose_count.max(1) as i64 - 1;
    text.lines()
        .filter_map(|line| {
            let words: Vec<&str> = line.split("//").next().unwrap_or("").split_whitespace().collect();
            let (start, count) = (atoi(words.first()?), atoi(words.get(1)?));
            let fps = words.get(2).map_or(20.0, |w| atof(w));
            let looped = words.get(3).is_none_or(|w| atoi(w) != 0);
            let first = start.clamp(0, last);
            Some(Scene { first: first as usize, count: count.clamp(1, (last + 1 - first).max(1)) as usize, fps: fps.max(1.0), looped })
        })
        .collect()
}

/// C's `atoi`: the leading integer of `word`, else 0.
fn atoi(word: &str) -> i64 {
    let end = word.char_indices().find(|&(i, c)| !(c.is_ascii_digit() || (i == 0 && (c == '-' || c == '+')))).map_or(word.len(), |(i, _)| i);
    word[..end].parse().unwrap_or(0)
}

use crate::math::atof;

/// `VM_FrameBlendFromFrameGroupBlend`: the poses and weights of scenes
/// blended by weight, `(scene, seconds played, weight)`. Each scene
/// gives its two poses ([`scene_frame`]) shared by its weight; a pose
/// met twice adds up. A scene past the last is scene 0; weights of 0 or
/// less are skipped.
pub fn blend_scenes(scenes: &[Scene], groups: &[(usize, f32, f32)]) -> Vec<(usize, f32)> {
    let mut out: Vec<(usize, f32)> = Vec::new();
    let mut add = |pose: usize, weight: f32| {
        if weight <= 0.0 {
            return;
        }
        match out.iter_mut().find(|(p, _)| *p == pose) {
            Some(entry) => entry.1 += weight,
            None => out.push((pose, weight)),
        }
    };
    for &(scene, seconds, weight) in groups.iter().filter(|g| g.2 > 0.0) {
        let (a, b, lerp) = match scenes.get(scene).or(scenes.first()) {
            Some(s) => scene_frame(s, seconds),
            None => (0, 0, 0.0),
        };
        add(a, (1.0 - lerp) * weight);
        add(b, lerp * weight);
    }
    out
}

/// Poses to blend for `scene` played for `seconds`: `(a, b, lerp)`. A
/// looping scene wraps around; the others hold their last pose.
pub fn scene_frame(scene: &Scene, seconds: f32) -> (usize, usize, f32) {
    if scene.count <= 1 || scene.fps <= 0.0 {
        return (scene.first, scene.first, 0.0);
    }
    let f = seconds.max(0.0) * scene.fps;
    let whole = f.floor() as usize;
    let lerp = f - f.floor();
    if scene.looped {
        let i = whole % scene.count;
        (scene.first + i, scene.first + (i + 1) % scene.count, lerp)
    } else if whole + 1 >= scene.count {
        let last = scene.first + scene.count - 1;
        (last, last, 0.0)
    } else {
        (scene.first + whole, scene.first + whole + 1, lerp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A two-bone model: bone 1 sits 10 units up bone 0's X axis; one
    /// triangle; two poses, the second turning bone 0 by 90 degrees.
    fn sample() -> Vec<u8> {
        let mut out = Vec::new();
        let int = |o: &mut Vec<u8>, v: i32| o.extend(v.to_be_bytes());
        let float = |o: &mut Vec<u8>, v: f32| o.extend(v.to_be_bytes());
        let name = |o: &mut Vec<u8>, s: &str| {
            let mut b = [0u8; 32];
            b[..s.len()].copy_from_slice(s.as_bytes());
            o.extend(b);
        };
        // Lumps after the 140 byte header.
        let mut body = Vec::new();
        let mut lumps = Vec::new();
        let mut lump = |body: &mut Vec<u8>, bytes: Vec<u8>| {
            lumps.push((140 + body.len() as i32, bytes.len() as i32));
            body.extend(bytes);
        };
        let mut scenes = Vec::new();
        name(&mut scenes, "all");
        for _ in 0..7 {
            float(&mut scenes, 0.0);
        }
        float(&mut scenes, 10.0);
        int(&mut scenes, 0);
        int(&mut scenes, 0);
        int(&mut scenes, 2);
        lump(&mut body, scenes);
        let identity = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let child = [1.0, 0.0, 0.0, 10.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let turned = [0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let mut poses = Vec::new();
        for m in [identity, child, turned, child] {
            for v in m {
                float(&mut poses, v);
            }
        }
        lump(&mut body, poses);
        let mut bones = Vec::new();
        for (n, parent) in [("root", -1), ("arm", 0)] {
            name(&mut bones, n);
            int(&mut bones, 0);
            int(&mut bones, parent);
        }
        lump(&mut body, bones);
        let mut counts = Vec::new();
        for _ in 0..3 {
            int(&mut counts, 1);
        }
        lump(&mut body, counts);
        let mut verts = Vec::new();
        for (bone, p) in [(0, [0.0, 0.0, 0.0]), (1, [0.0, 0.0, 0.0]), (1, [0.0, 0.0, 5.0])] {
            int(&mut verts, bone);
            for v in p {
                float(&mut verts, v);
            }
        }
        lump(&mut body, verts);
        let mut tcs = Vec::new();
        for v in [0.0, 0.25, 1.0, 0.0, 0.0, 1.0] {
            float(&mut tcs, v);
        }
        lump(&mut body, tcs);
        let mut render = Vec::new();
        for v in [1, 0, 1, 2] {
            int(&mut render, v);
        }
        lump(&mut body, render);
        let mut shaders = Vec::new();
        name(&mut shaders, "skin");
        lump(&mut body, shaders);
        lump(&mut body, Vec::new());

        out.extend(b"ZYMOTICMODEL");
        int(&mut out, 1);
        int(&mut out, 140 + body.len() as i32);
        for _ in 0..7 {
            float(&mut out, 0.0);
        }
        for v in [3, 1, 1, 2, 1] {
            int(&mut out, v);
        }
        for (start, length) in lumps {
            int(&mut out, start);
            int(&mut out, length);
        }
        assert_eq!(out.len(), 140);
        out.extend(body);
        out
    }

    #[test]
    fn poses_chain_bones_and_blend() {
        let zym = SkeletalModel::parse(&sample()).unwrap();
        assert_eq!((zym.parents.clone(), zym.pose_count), (vec![-1, 0], 2));
        assert_eq!(zym.surfaces[0].triangles, [[2, 1, 0]]);
        assert_eq!(zym.surfaces[0].shader, "skin");
        assert_eq!(zym.texcoords[0], [0.0, 0.75]);
        let rest = zym.pose_vertices(0, 0, 0.0);
        assert_eq!(rest, [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 0.0, 5.0]]);
        // Turning the root carries the child bone around with it.
        let turned = zym.pose_vertices(1, 1, 0.0);
        assert!((turned[1][0]).abs() < 1e-6 && (turned[1][1] - 10.0).abs() < 1e-6, "{turned:?}");
        let half = zym.pose_vertices(0, 1, 0.5);
        assert!((half[1][0] - 5.0).abs() < 1e-5 && (half[1][1] - 5.0).abs() < 1e-5, "{half:?}");
    }

    #[test]
    fn scenes_blend_by_weight() {
        let zym = SkeletalModel::parse(&sample()).unwrap();
        // Two one-pose scenes, a quarter of the second: the two-pose lerp.
        let scenes = [Scene { first: 0, count: 1, fps: 10.0, looped: true }, Scene { first: 1, count: 1, fps: 10.0, looped: true }];
        let blend = blend_scenes(&scenes, &[(1, 0.0, 0.25), (0, 0.0, 0.75)]);
        assert_eq!(blend, [(1, 0.25), (0, 0.75)]);
        assert_eq!(zym.blended_bone_matrices(&blend), zym.bone_matrices(0, 1, 0.25));
        // A scene of both poses half way, half weighted, with scene 0:
        // pose 0 met twice adds up. A scene past the last is scene 0, and
        // weightless groups are left out.
        let both = [Scene { first: 0, count: 2, fps: 10.0, looped: true }];
        assert_eq!(blend_scenes(&both, &[(0, 0.05, 0.5), (7, 0.0, 0.5), (0, 0.0, 0.0)]), [(0, 0.75), (1, 0.25)]);
    }

    #[test]
    fn framegroups_read_like_darkplaces() {
        // The turret's file: groups past its 61 poses are cut to them;
        // optional fields default; a line without a count is skipped.
        let groups = parse_framegroups("1 1 1 0 // stop\n30 59 15 1 // back\n\n// note\n5\n70 3\n2 0 0.5 1 name extra\n-4 2 12x 7\n", 61);
        let read: Vec<(usize, usize, f32, bool)> = groups.iter().map(|g| (g.first, g.count, g.fps, g.looped)).collect();
        assert_eq!(read, [(1, 1, 1.0, false), (30, 31, 15.0, true), (60, 1, 20.0, true), (2, 1, 1.0, true), (0, 2, 12.0, true)]);
        assert!(parse_framegroups("// nothing\n", 10).is_empty());
    }

    #[test]
    fn framegroups_and_scene_timing() {
        let groups = parse_framegroups("1 36 10.000000 0 // anim1\n37 20 10 1 // anim2\n", 57);
        assert_eq!(groups, [Scene { first: 1, count: 36, fps: 10.0, looped: false }, Scene { first: 37, count: 20, fps: 10.0, looped: true }]);
        // Looping wraps; non-looping holds the last pose.
        let (a, b, lerp) = scene_frame(&groups[1], 2.05);
        assert_eq!((a, b), (37, 38));
        assert!((lerp - 0.5).abs() < 1e-4);
        assert_eq!(scene_frame(&groups[0], 100.0), (36, 36, 0.0));
        let (a, b, lerp) = scene_frame(&groups[1], 1.95);
        assert_eq!((a, b), (37 + 19, 37));
        assert!((lerp - 0.5).abs() < 1e-4);
    }
}
