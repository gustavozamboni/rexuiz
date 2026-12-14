//! The weapon in your hands in first person, as Rexuiz's weapon entity
//! (`server/weapon/model.qc`) and DarkPlacesRM's view model
//! (`V_CalcRefdef` in `view.c`) draw it.
//!
//! Each weapon has an `h_<name>.dpm` that animates (its framegroups play
//! the fire, idle and reload scenes) and a `v_<name>.md3` gun attached to
//! its `weapon` bone; an `h_` model without that bone is drawn alone. The
//! `h_` model sits at the eye along the view (`cl_gunalign 3` keeps the
//! right-hand offset of zero), turns down while switching weapons, and
//! sways with the gun bob (`cl_bobmodel 1`). The renderer draws it in
//! front of the world (`GL_DepthRange(0, 0.0625)`).
//!
//! Not ported: `cl_gunalpha`, the powerups' colour effects on it and the
//! `cl_followmodel` and `cl_leanmodel` sways (both 0 by default).

use glam::Vec3;
use rexuiz_assets::{AnimatedModel, Map, ModelPart, ShaderLibrary, Vfs};

use crate::weapons::WeaponView;

/// `cl_bobmodel_side`, `_up` and `_speed` (DarkPlacesRM's defaults).
const BOB_SIDE: f32 = 0.15;
const BOB_UP: f32 = 0.06;
const BOB_SPEED: f32 = 7.0;

/// A weapon's first-person models.
pub struct WeaponModel {
    pub name: String,
    pub hand: AnimatedModel,
    /// The `v_` gun and the `h_` bone it hangs from.
    pub gun: Option<(Vec<ModelPart>, usize)>,
}

impl WeaponModel {
    /// `h_<name>.dpm`, and `v_<name>.md3` on its `weapon` bone; `None`
    /// without an `h_` model.
    pub fn load(vfs: &Vfs, shaders: &ShaderLibrary, name: &str) -> Option<Self> {
        let model = rexuiz_assets::items::weapon_model_name(name).unwrap_or(name);
        let hand = rexuiz_assets::load_animated_model(vfs, shaders, &format!("models/weapons/h_{model}.dpm")).ok()?;
        let gun = hand.skeleton.bone("weapon").or_else(|| hand.skeleton.bone("tag_weapon")).and_then(|bone| {
            let parts = rexuiz_assets::load_model(vfs, shaders, &format!("models/weapons/v_{model}.md3")).ok()?;
            Some((parts, bone))
        });
        Some(Self { name: name.to_string(), hand, gun })
    }

    /// The hand's and the gun's parts posed for `view`, in model space.
    pub fn pose(&self, view: &WeaponView) -> (Vec<Vec<rexuiz_assets::bsp::Vertex>>, Vec<Vec<rexuiz_assets::bsp::Vertex>>) {
        let (hand, bones) = self.hand.pose_with_bones(view.scene as usize, view.seconds);
        let gun = match &self.gun {
            Some((parts, bone)) => rexuiz_assets::attach(parts, &bones[*bone]),
            None => Vec::new(),
        };
        (hand, gun)
    }
}

/// The view's axes: forward, left and up.
pub fn view_axes(forward: Vec3) -> [Vec3; 3] {
    let right = forward.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::NEG_Y);
    let up = right.cross(forward).normalize_or_zero();
    [forward, -right, up]
}

/// The model's axes along the view, turned down by `-90 * f * f` degrees
/// while switching (`lowered` is `f`): a positive entity pitch tilts a
/// model's nose up, so the gun drops out of sight.
pub fn model_axes(forward: Vec3, lowered: f32) -> [Vec3; 3] {
    let [f, l, u] = view_axes(forward);
    let (sin, cos) = (90.0 * lowered * lowered).to_radians().sin_cos();
    [f * cos - u * sin, l, u * cos + f * sin]
}

/// DarkPlacesRM's gun bob: how the gun follows a running player.
#[derive(Debug, Clone, Default)]
pub struct GunBob {
    on_ground: bool,
    /// `cl.hitgroundtime` and `cl.lastongroundtime`.
    hit_ground_at: f32,
    left_ground_at: f32,
}

impl GunBob {
    /// The offset from the eye at `time` (seconds, the client clock) for
    /// a player moving at `xy_speed` on the ground or not, along the view's
    /// `right` and `up`: `xyspeed * 0.01 * 0.15 * sin(7 t)` to the side and
    /// `* 0.06 * cos(14 t)` up, eased in over 0.2 s after landing and out
    /// over 0.2 s after leaving the ground.
    pub fn offset(&mut self, time: f32, on_ground: bool, xy_speed: f32, right: Vec3, up: Vec3) -> Vec3 {
        if on_ground && !self.on_ground {
            self.hit_ground_at = time;
        }
        if on_ground {
            self.left_ground_at = time;
        }
        self.on_ground = on_ground;
        let t = if on_ground {
            ((time - self.hit_ground_at).clamp(0.0, 0.2)) * 5.0
        } else {
            (0.2 - (time - self.left_ground_at).clamp(0.0, 0.2)) * 5.0
        };
        let s = time * BOB_SPEED;
        let speed = xy_speed * 0.01;
        right * (speed * BOB_SIDE * s.sin() * t) + up * (speed * BOB_UP * (s * 2.0).cos() * t)
    }
}

/// `parts` (model space) placed at `origin` along `axes`, lit at `eye`.
pub fn place(map: &Map, parts: &[Vec<rexuiz_assets::bsp::Vertex>], origin: Vec3, axes: [Vec3; 3], eye: Vec3) -> Vec<Vec<rexuiz_assets::bsp::Vertex>> {
    map.place_vertices_axes(parts.iter().map(Vec::as_slice), origin.into(), axes.map(Into::into), eye.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gun_turns_down_while_switching() {
        let [f, l, u] = model_axes(Vec3::X, 0.0);
        assert!((f - Vec3::X).length() < 1e-6 && (l - Vec3::Y).length() < 1e-6 && (u - Vec3::Z).length() < 1e-6);
        // Fully lowered: the barrel points down.
        let [f, _, u] = model_axes(Vec3::X, 1.0);
        assert!((f + Vec3::Z).length() < 1e-5 && (u - Vec3::X).length() < 1e-5);
        // Half way: f * f = 0.25, 22.5 degrees down.
        let [f, _, _] = model_axes(Vec3::X, 0.5);
        assert!((f.z + 22.5f32.to_radians().sin()).abs() < 1e-5);
    }

    #[test]
    fn the_gun_bobs_only_when_running_on_the_ground() {
        let mut bob = GunBob::default();
        // Standing still: no bob.
        assert_eq!(bob.offset(1.0, true, 0.0, Vec3::Y, Vec3::Z), Vec3::ZERO);
        // Just landed: eased in over 0.2 s.
        let mut bob = GunBob::default();
        let t = 0.1;
        let o = bob.offset(t, true, 400.0, Vec3::Y, Vec3::Z);
        assert!(o.length() == 0.0, "the landing instant has no bob yet: {o}");
        let o = bob.offset(t + 0.1, true, 400.0, Vec3::Y, Vec3::Z);
        let s: f32 = (t + 0.1) * 7.0;
        assert!((o.y - 4.0 * 0.15 * s.sin() * 0.5).abs() < 1e-5);
        assert!((o.z - 4.0 * 0.06 * (2.0 * s).cos() * 0.5).abs() < 1e-5);
        // In the air for 0.2 s: still.
        bob.offset(0.5, false, 400.0, Vec3::Y, Vec3::Z);
        assert_eq!(bob.offset(0.8, false, 400.0, Vec3::Y, Vec3::Z), Vec3::ZERO);
    }

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn every_base_weapon_has_a_hand_model_with_its_gun() {
        let mut vfs = Vfs::new();
        for dir in rexuiz_assets::default_game_dirs() {
            vfs.mount_game_dir(&dir).unwrap();
        }
        let shaders = ShaderLibrary::load(&vfs);
        for name in ["laser", "shotgun", "uzi", "grenadelauncher", "electro", "crylink", "nex", "hagar", "rocketlauncher", "porto", "minstanex", "hook", "hlac", "tuba", "campingrifle", "fireball"] {
            let model = WeaponModel::load(&vfs, &shaders, name).unwrap_or_else(|| panic!("{name}: no h_ model"));
            assert!(model.hand.scenes.len() >= 3, "{name}: {} scenes", model.hand.scenes.len());
            let view = WeaponView { weapon: name.into(), scene: crate::weapons::ViewScene::Idle, seconds: 0.0, lowered: 0.0 };
            let (hand, gun) = model.pose(&view);
            let triangles = hand.iter().chain(&gun).map(Vec::len).sum::<usize>();
            println!("{name}: gun {}, {} vertices", model.gun.is_some(), triangles);
            assert!(triangles > 0, "{name}: nothing to draw");
        }
    }
}
