//! Model tags, the points other models and effects attach to
//! (`Mod_Alias_GetTagIndexForName`, `Mod_Alias_GetTagMatrix` and
//! `Mod_Alias_GetExtendedTagInfoForIndex` in DarkPlacesRM's
//! `model_alias.c`): a skeletal model's bones (DPM, ZYM) or an MD3's
//! tags. The server's `gettagindex` and `gettaginfo` and the viewer's
//! weapon muzzles read them.
//!
//! Matrices are row-major 3x4 (`[f32; 12]`, translation in the last
//! column, Quake units), as [`crate::skeletal`] gives them: the columns
//! are forward, left and up.

use crate::skeletal::{Scene, SkeletalModel, blend_scenes, parse_framegroups};

/// A 3x4 matrix: rotation and scale, then translation.
pub type Matrix = [f32; 12];

/// The identity.
pub const IDENTITY: Matrix = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];

/// A model's tags.
#[derive(Debug, Clone)]
pub enum TagModel {
    /// Bones: each tag is a bone, relative to its parent.
    Skeletal { model: SkeletalModel, scenes: Vec<Scene> },
    /// MD3 tags: one matrix per frame and tag, in model space.
    Md3 { names: Vec<String>, frames: Vec<Vec<Matrix>> },
}

/// `Matrix4x4_Concat`: `a` applied after `b`.
pub fn concat(a: &Matrix, b: &Matrix) -> Matrix {
    let mut out = [0.0; 12];
    for r in 0..3 {
        for c in 0..4 {
            let mut v = a[r * 4] * b[c] + a[r * 4 + 1] * b[4 + c] + a[r * 4 + 2] * b[8 + c];
            if c == 3 {
                v += a[r * 4 + 3];
            }
            out[r * 4 + c] = v;
        }
    }
    out
}

/// `Matrix4x4_CreateFromQuakeEntity`: an entity at `origin` turned by
/// Quake `angles` (pitch, yaw, roll; degrees) and grown by `scale`.
pub fn entity_matrix(origin: [f32; 3], angles: [f32; 3], scale: f32) -> Matrix {
    let rad = |d: f32| d * (std::f32::consts::TAU / 360.0);
    let (sy, cy) = rad(angles[1]).sin_cos();
    let (sp, cp) = rad(angles[0]).sin_cos();
    let (sr, cr) = rad(angles[2]).sin_cos();
    [
        cp * cy * scale,
        (sr * sp * cy - cr * sy) * scale,
        (cr * sp * cy + sr * sy) * scale,
        origin[0],
        cp * sy * scale,
        (sr * sp * sy + cr * cy) * scale,
        (cr * sp * sy - sr * cy) * scale,
        origin[1],
        -sp * scale,
        sr * cp * scale,
        cr * cp * scale,
        origin[2],
    ]
}

/// `Matrix4x4_ToVectors`: forward, left, up and the origin.
pub fn vectors(m: &Matrix) -> [[f32; 3]; 4] {
    std::array::from_fn(|c| [m[c], m[4 + c], m[8 + c]])
}

/// The MD3 tags of `data`: names and, per frame, each tag's matrix
/// (`ofs_tags`: 64-byte name, origin, three axes).
fn md3_tags(data: &[u8]) -> Option<(Vec<String>, Vec<Vec<Matrix>>)> {
    let int = |at: usize| Some(i32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let float = |at: usize| Some(f32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let (frames, count, at) = (int(76)?, int(80)?, int(96)?);
    if !(0..=1 << 16).contains(&frames) || !(0..=1 << 12).contains(&count) || at < 0 {
        return None;
    }
    let (frames, count, at) = (frames as usize, count as usize, at as usize);
    let mut names = Vec::with_capacity(count);
    let mut out = Vec::with_capacity(frames);
    for f in 0..frames {
        let mut tags = Vec::with_capacity(count);
        for t in 0..count {
            let base = at + (f * count + t) * 112;
            if f == 0 {
                let raw = data.get(base..base + 64)?;
                let end = raw.iter().position(|&b| b == 0).unwrap_or(64);
                names.push(String::from_utf8_lossy(&raw[..end]).into_owned());
            }
            let v = |i: usize| float(base + 64 + i * 4);
            let (o, x, y, z) = ([v(0)?, v(1)?, v(2)?], [v(3)?, v(4)?, v(5)?], [v(6)?, v(7)?, v(8)?], [v(9)?, v(10)?, v(11)?]);
            // `Matrix4x4_FromArray12FloatGL`: the axes are the columns.
            tags.push([x[0], y[0], z[0], o[0], x[1], y[1], z[1], o[1], x[2], y[2], z[2], o[2]]);
        }
        out.push(tags);
    }
    Some((names, out))
}

impl TagModel {
    /// The tags of model file `data`, with `framegroups` (the model's
    /// `.framegroups` file) for a skeletal model's scenes; `None` for a
    /// model without tags or bones.
    pub fn parse(data: &[u8], framegroups: Option<&str>) -> Option<Self> {
        Self::parse_files(data, framegroups, "", &|_| None)
    }

    /// [`Self::parse`] for the model at `path`, whose other files `read`
    /// gives: a glTF's buffers beside it.
    pub fn parse_files(data: &[u8], framegroups: Option<&str>, path: &str, read: &dyn Fn(&str) -> Option<Vec<u8>>) -> Option<Self> {
        if data.starts_with(b"IDP3") {
            let (names, frames) = md3_tags(data)?;
            return (!names.is_empty()).then_some(Self::Md3 { names, frames });
        }
        // An IQM's joints are its tags too.
        if data.starts_with(b"DARKPLACESMODEL") || data.starts_with(b"ZYMOTICMODEL") || crate::iqm::is_animated(data) || crate::gltf::is_gltf(data) {
            let model = if crate::gltf::is_gltf(data) { crate::gltf::parse(data, path, read, false).ok()?.skeleton } else { SkeletalModel::parse(data).ok()? };
            if model.bone_names.is_empty() {
                return None;
            }
            let mut scenes = framegroups.map(|t| parse_framegroups(t, model.pose_count)).unwrap_or_default();
            if scenes.is_empty() {
                scenes.clone_from(&model.scenes);
            }
            if scenes.is_empty() {
                scenes = (0..model.pose_count).map(|first| Scene { first, count: 1, fps: 10.0, looped: true }).collect();
            }
            return Some(Self::Skeletal { model, scenes });
        }
        None
    }

    /// `Mod_Alias_GetTagIndexForName`: tag `name` (case ignored) counted
    /// from 1, 0 when the model has none by that name.
    pub fn index(&self, name: &str) -> usize {
        let names = match self {
            Self::Skeletal { model, .. } => &model.bone_names,
            Self::Md3 { names, .. } => names,
        };
        names.iter().position(|n| n.eq_ignore_ascii_case(name)).map_or(0, |i| i + 1)
    }

    /// Poses and weights for `groups` of `(frame, seconds played,
    /// weight)` (`VM_FrameBlendFromFrameGroupBlend`): a skeletal model's
    /// frames are scenes; an MD3's are its frames.
    pub fn blend(&self, groups: &[(usize, f32, f32)]) -> Vec<(usize, f32)> {
        match self {
            Self::Skeletal { scenes, .. } => blend_scenes(scenes, groups),
            Self::Md3 { frames, .. } => {
                let last = frames.len().saturating_sub(1);
                groups.iter().filter(|g| g.2 > 0.0).map(|&(f, _, w)| (if f > last { 0 } else { f }, w)).collect()
            }
        }
    }

    /// `Mod_Alias_GetTagMatrix`: tag `tag` (from 0) in model space for
    /// the poses `blend`; `None` past the last tag.
    pub fn matrix(&self, tag: usize, blend: &[(usize, f32)]) -> Option<Matrix> {
        let mut out = [0.0; 12];
        match self {
            Self::Skeletal { model, .. } => {
                if tag >= model.bone_names.len() {
                    return None;
                }
                for &(pose, w) in blend.iter().filter(|b| b.1 > 0.0) {
                    let m = model.bone_matrices(pose, pose, 0.0)[tag];
                    out.iter_mut().zip(m).for_each(|(o, x)| *o += x * w);
                }
            }
            Self::Md3 { names, frames } => {
                if tag >= names.len() {
                    return None;
                }
                for &(frame, w) in blend.iter().filter(|b| b.1 > 0.0) {
                    let m = frames.get(frame)?[tag];
                    out.iter_mut().zip(m).for_each(|(o, x)| *o += x * w);
                }
            }
        }
        Some(out)
    }

    /// `Mod_Alias_GetExtendedTagInfoForIndex`: tag `tag`'s parent (from
    /// 0, -1 for none), name and matrix relative to the parent.
    pub fn info(&self, tag: usize, blend: &[(usize, f32)]) -> Option<(i32, String, Matrix)> {
        match self {
            Self::Skeletal { model, .. } => {
                let name = model.bone_names.get(tag)?.clone();
                let bones = model.bone_names.len();
                let last = model.pose_count.saturating_sub(1);
                let mut out = [0.0; 12];
                for &(pose, w) in blend.iter().filter(|b| b.1 > 0.0) {
                    let m = model.poses[pose.min(last) * bones + tag];
                    out.iter_mut().zip(m).for_each(|(o, x)| *o += x * w);
                }
                Some((model.parents[tag], name, out))
            }
            Self::Md3 { names, .. } => Some((-1, names.get(tag)?.clone(), self.matrix(tag, blend)?)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_matrices_turn_and_move() {
        let m = entity_matrix([10.0, 20.0, 30.0], [0.0, 90.0, 0.0], 1.0);
        let [forward, left, up, origin] = vectors(&m);
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5);
        assert!(near(forward, [0.0, 1.0, 0.0]));
        assert!(near(left, [-1.0, 0.0, 0.0]));
        assert!(near(up, [0.0, 0.0, 1.0]));
        assert_eq!(origin, [10.0, 20.0, 30.0]);
        // Quake's pitch: positive looks down.
        let [forward, ..] = vectors(&entity_matrix([0.0; 3], [30.0, 0.0, 0.0], 1.0));
        assert!(forward[2] < 0.0);
    }

    #[test]
    fn concatenation_applies_the_right_one_first() {
        let turn = entity_matrix([0.0; 3], [0.0, 90.0, 0.0], 1.0);
        let shift = entity_matrix([5.0, 0.0, 0.0], [0.0; 3], 1.0);
        let [.., origin] = vectors(&concat(&turn, &shift));
        assert!((origin[0]).abs() < 1e-5 && (origin[1] - 5.0).abs() < 1e-5);
        assert_eq!(concat(&IDENTITY, &shift), shift);
    }

    #[test]
    fn md3_tags_are_read() {
        // A header with one frame and one tag, `tag_weapon` at (1, 2, 3).
        let mut data = vec![0u8; 108];
        data[..4].copy_from_slice(b"IDP3");
        data[76..80].copy_from_slice(&1i32.to_le_bytes());
        data[80..84].copy_from_slice(&1i32.to_le_bytes());
        data[96..100].copy_from_slice(&108i32.to_le_bytes());
        let mut tag = vec![0u8; 112];
        tag[..10].copy_from_slice(b"tag_weapon");
        for (i, v) in [1.0f32, 2.0, 3.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0].iter().enumerate() {
            tag[64 + i * 4..68 + i * 4].copy_from_slice(&v.to_le_bytes());
        }
        data.extend(tag);
        let tags = TagModel::parse(&data, None).unwrap();
        assert_eq!(tags.index("TAG_WEAPON"), 1);
        assert_eq!(tags.index("tag_head"), 0);
        let m = tags.matrix(0, &tags.blend(&[(0, 0.0, 1.0)])).unwrap();
        assert_eq!(vectors(&m)[3], [1.0, 2.0, 3.0]);
        assert_eq!(tags.info(0, &[(0, 1.0)]).unwrap().0, -1);
    }
}
