//! Entity tags (`SV_GetTagIndex`, `SV_GetTagMatrix` and their kin in
//! `svvm_cmds.c`): where a tag of an entity's model is in the world,
//! through the attachment chain (`tag_entity`, `tag_index`) and a view
//! model's player (`viewmodelforclient`). The models' tags are
//! `rexuiz_assets::tags`, which the viewer reads too.
//!
//! The pose is the entity's frames and their blend (`frame` to `frame4`,
//! `frame1time` to `frame4time`, `lerpfrac` to `lerpfrac4`). Skeletons
//! the program builds (`skeletonindex`) are not used: the model's own
//! poses are.

use rexuiz_assets::math::Vec3;
use rexuiz_assets::tags::{IDENTITY, Matrix, TagModel, concat, entity_matrix};

use crate::server::Engine;
use crate::vm::Vm;

/// `SV_GetTagMatrix`'s codes: 1 the world, 2 a free entity, 3 no model,
/// 4 no such tag, 5 a loop in the attachments.
pub mod code {
    pub const WORLD: i32 = 1;
    pub const FREE: i32 = 2;
    pub const NO_MODEL: i32 = 3;
    pub const NO_TAG: i32 = 4;
    pub const LOOP: i32 = 5;
}

impl Engine {
    /// The tags of entity `n`'s model, if it has a model with tags.
    fn tags_of(&self, vm: &Vm, n: u32) -> Option<std::sync::Arc<TagModel>> {
        let index = vm.field_float(n, self.fields.modelindex) as i64;
        self.models.get(usize::try_from(index).ok().filter(|&i| i >= 1)?)?.tags.clone()
    }

    /// Whether entity `n` has a model (`SV_GetModelFromEdict`).
    pub fn has_model(&self, vm: &Vm, n: u32) -> bool {
        let index = vm.field_float(n, self.fields.modelindex) as i64;
        usize::try_from(index).ok().filter(|&i| i >= 1).is_some_and(|i| i < self.models.len())
    }

    /// `SV_GetPitchSign`: -1 for a model of the alias kinds (their pitch
    /// is drawn the other way), else 1; without a model, -1 when
    /// `pflags` has `PFLAGS_FULLDYNAMIC` (128).
    pub fn pitch_sign(&self, vm: &Vm, n: u32) -> f32 {
        let f = self.fields;
        let index = vm.field_float(n, f.modelindex) as i64;
        let alias = match usize::try_from(index).ok().filter(|&i| i >= 1).and_then(|i| self.models.get(i)) {
            Some(m) => m.alias,
            None => (vm.field_float(n, f.pflags) as i32 as u8) & 128 != 0,
        };
        if alias { -1.0 } else { 1.0 }
    }

    /// `VM_GenerateFrameGroupBlend` then `VM_FrameBlendFromFrameGroupBlend`
    /// for entity `n`: its poses and weights in `tags`.
    fn pose_blend(&self, vm: &Vm, n: u32, tags: &TagModel) -> Vec<(usize, f32)> {
        let f = self.fields;
        let lerp = [f.lerpfrac, f.lerpfrac3, f.lerpfrac4].map(|o| vm.field_float(n, o));
        let first = 1.0 - lerp.iter().sum::<f32>();
        let frames = [f.frame, f.frame2, f.frame3, f.frame4];
        let starts = [f.frame1time, f.frame2time, f.frame3time, f.frame4time];
        let groups: Vec<(usize, f32, f32)> = (0..4)
            .map(|i| {
                let frame = vm.field_float(n, frames[i]).max(0.0) as usize;
                let played = (self.time - f64::from(vm.field_float(n, starts[i]))) as f32;
                (frame, played, if i == 0 { first } else { lerp[i - 1] })
            })
            .collect();
        tags.blend(&groups)
    }

    /// `SV_GetEntityMatrix`: entity `n` placed and turned, or for `view`
    /// at its eyes, turned by its view angles.
    pub(crate) fn placement(&self, vm: &Vm, n: u32, view: bool) -> Matrix {
        let f = self.fields;
        let scale = match vm.field_float(n, f.scale) {
            0.0 => 1.0,
            s => s,
        };
        let o = vm.field_vector(n, f.origin);
        if view {
            let eye = [o[0], o[1], o[2] + vm.field_vector(n, f.view_ofs)[2]];
            entity_matrix(eye, vm.field_vector(n, f.v_angle), scale)
        } else {
            let a = vm.field_vector(n, f.angles);
            entity_matrix(o, [self.pitch_sign(vm, n) * a[0], a[1], a[2]], scale)
        }
    }

    /// `SV_GetEntityLocalTagMatrix`: tag `tag` (from 0; -1 for none) in
    /// entity `n`'s model space, or the code [`code::NO_TAG`].
    fn local_tag(&self, vm: &Vm, n: u32, tag: i32) -> Result<Matrix, i32> {
        let Ok(tag) = usize::try_from(tag) else { return Ok(IDENTITY) };
        let Some(tags) = self.tags_of(vm, n) else { return Ok(IDENTITY) };
        tags.matrix(tag, &self.pose_blend(vm, n, &tags)).ok_or(code::NO_TAG)
    }

    /// `SV_GetTagMatrix`: tag `tag` (from 1; 0 for the entity itself) of
    /// entity `n` in the world, through what it is attached to, or a
    /// [`code`] with the identity.
    pub fn tag_matrix(&self, vm: &Vm, mut n: u32, mut tag: i32) -> (Matrix, i32) {
        let f = self.fields;
        if n == 0 {
            return (IDENTITY, code::WORLD);
        }
        if self.is_free(n) {
            return (IDENTITY, code::FREE);
        }
        if !self.has_model(vm, n) {
            return (IDENTITY, code::NO_MODEL);
        }
        let mut out = IDENTITY;
        let mut first = true;
        for depth in 0.. {
            if depth >= 256 {
                return (IDENTITY, code::LOOP);
            }
            let attach = match self.local_tag(vm, n, tag - 1) {
                Ok(m) => m,
                Err(c) if first => return (IDENTITY, c),
                Err(_) => IDENTITY,
            };
            first = false;
            out = concat(&self.placement(vm, n, false), &concat(&attach, &out));
            let parent = vm.field_int(n, f.tag_entity);
            if parent <= 0 {
                break;
            }
            tag = vm.field_float(n, f.tag_index) as i32;
            n = parent as u32;
        }
        let viewer = vm.field_int(n, f.viewmodelforclient);
        if viewer > 0 {
            out = concat(&self.placement(vm, viewer as u32, true), &out);
        }
        (out, 0)
    }

    /// `SV_GetTagIndex` through `Mod_Alias_GetTagIndexForName`: tag
    /// `name` of entity `n`'s model counted from 1, 0 when it has none.
    pub fn tag_index(&self, vm: &Vm, n: u32, name: &str) -> i32 {
        self.tags_of(vm, n).map_or(0, |t| t.index(name) as i32)
    }

    /// `SV_GetExtendedTagInfo`: tag `tag`'s (from 1) parent tag (from 1,
    /// 0 for none), name and matrix relative to the parent.
    pub fn tag_info(&self, vm: &Vm, n: u32, tag: i32) -> (i32, Option<String>, Matrix) {
        let found = usize::try_from(tag - 1).ok().and_then(|t| {
            let tags = self.tags_of(vm, n).filter(|t| matches!(**t, TagModel::Skeletal { .. }))?;
            tags.info(t, &self.pose_blend(vm, n, &tags))
        });
        match found {
            Some((parent, name, m)) => (parent + 1, Some(name), m),
            None => (0, None, IDENTITY),
        }
    }
}

/// The world position of `m`'s origin.
pub fn origin(m: &Matrix) -> Vec3 {
    [m[3], m[7], m[11]]
}
