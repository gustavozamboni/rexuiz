//! Drawing the laser shots in flight.
//!
//! The client draws a `PROJECTILE_LASER` with `models/laser.mdl`
//! (`client/projectile.qc`), turned along its velocity (`vectoangles`). That
//! file is an MD3 despite its extension, as the engine detects models by
//! their magic. Its shaders (`lasercore`, `lasertrail`) glow on their own, so
//! the shots are drawn full bright instead of lit by the light grid. The
//! core is one quad with `deformVertexes autosprite`, turned here to face
//! the camera, as `RB_AutospriteDeform` does in Quake 3's renderer.
//!
//! The bolt flies at 9000 units/s and is 32 units long, so in the game it
//! is barely seen between the gun and the wall. To show its path, the
//! viewer stretches the model's trail back towards where it was fired, up
//! to [`Shots::trace`] units (`--laser-trace`, 0 keeps the game's look).
//!
//! The renderer has a fixed set of model copies, so a pool of
//! [`POOL`] copies is made at startup and the unused ones are hidden.

use glam::{Mat3, Vec3};
use rexuiz_assets::bsp::Vertex;

/// Model of a laser shot.
pub const MODEL: &str = "models/laser.mdl";
/// Model of a rocket (`PROJECTILE_ROCKET`), drawn twice its size.
pub const ROCKET_MODEL: &str = "models/rocket.md3";
/// Model of a grenade (`PROJECTILE_GRENADE`, `_BOUNCING`).
pub const GRENADE_MODEL: &str = "models/grenademodel.md3";
/// The thrown pry axe (`PROJECTILE_RM_PRYAXE`), from the `pryaxe` DLC.
pub const PRYAXE_MODEL: &str = "models/weapons/pryaxe2_thrown.md3";
/// Model of the electro's beam (`PROJECTILE_ELECTRO_BEAM`), a Quake 1 model.
pub const ELECTRO_BEAM_MODEL: &str = "models/elaser.mdl";
/// Model of the electro's ball (`PROJECTILE_ELECTRO`), an MD3 despite its
/// extension.
pub const ELECTRO_BALL_MODEL: &str = "models/ebomb.mdl";
/// Model of a crylink projectile (`PROJECTILE_CRYLINK`), an MD3 despite
/// its extension.
pub const CRYLINK_MODEL: &str = "models/plasmatrail.mdl";
/// Model of a hagar missile or mine, a Quake 1 MDL, drawn at 0.4 times
/// its size for a missile (`PROJECTILE_HAGAR`) and full size for a mine.
pub const HAGAR_MODEL: &str = "models/hagarmissile.mdl";
/// Model of an HLAC bolt (`PROJECTILE_HLAC`).
pub const HLAC_MODEL: &str = "models/hlac_bullet.md3";
/// Model of a super shotgun pellet (`PROJECTILE_BULLET_BIG`), drawn 3
/// times its size.
pub const BIG_PELLET_MODEL: &str = "models/tracer.mdl";
/// Model of the grappling hook's grapple (`setmodel` in `hook_fire`).
pub const HOOK_MODEL: &str = "models/hook.md3";
/// Shots drawn at once. The laser refires every 0.7 s and its shots fly at
/// 9000 units/s, so a few are in the air at a time; more are not drawn.
pub const POOL: usize = 16;

/// The pool of shot copies: the model's vertices, whether each part is an
/// autosprite, and the renderer number of its first copy.
pub struct Shots {
    pub base: Vec<Vec<Vertex>>,
    pub autosprite: Vec<bool>,
    pub first: usize,
    /// Longest trace drawn behind a shot, in units; 0 draws the model as is.
    pub trace: f32,
    /// The entity's `scale`: 2 for rockets (`client/projectile.qc`).
    pub scale: f32,
    /// Vertex colour, white but for tinted shots (`colormod`).
    pub color: [u8; 4],
}

/// Default of `--laser-trace`, in units.
pub const TRACE: f32 = 400.0;

/// The camera's right and up directions, for autosprites.
#[derive(Clone, Copy)]
pub struct View {
    pub right: Vec3,
    pub up: Vec3,
}

impl View {
    /// Right and up of a camera looking along `forward`, Z up.
    pub fn looking(forward: Vec3) -> Self {
        let right = forward.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::Y);
        Self { right, up: right.cross(forward).normalize_or(Vec3::Z) }
    }
}

impl Shots {
    /// Vertices of each part for a shot at `origin` heading along
    /// `heading`, turned `spin` degrees about its own up axis
    /// (`anglestransform_multiply` of the spin onto `vectoangles`), fired
    /// from `start`.
    pub fn place(&self, origin: Vec3, heading: Vec3, spin: f32, start: Vec3, view: View) -> Vec<Vec<Vertex>> {
        let turn = facing(heading) * Mat3::from_rotation_z(spin.to_radians());
        let travelled = (origin - start).length().min(self.trace);
        self.base
            .iter()
            .enumerate()
            .map(|(p, part)| {
                let sprite = self.autosprite.get(p).copied().unwrap_or(false);
                // The trail lies behind the origin (negative X): stretch it
                // so that its tail reaches back `travelled` units, never
                // shorter than the model's own.
                let tail = part.iter().map(|v| -v.position[0]).fold(0.0f32, f32::max);
                let stretch = if sprite || tail <= 0.0 { 1.0 } else { (travelled / tail).max(1.0) };
                let mut placed: Vec<Vertex> = part
                    .iter()
                    .map(|v| {
                        let mut local = Vec3::from(v.position);
                        if local.x < 0.0 {
                            local.x *= stretch;
                        }
                        local *= self.scale;
                        (v, local)
                    })
                    .map(|(v, local)| Vertex {
                        position: (origin + turn * local).into(),
                        normal: (turn * Vec3::from(v.normal)).into(),
                        color: self.color,
                        ..*v
                    })
                    .collect();
                if sprite {
                    face_viewer(&mut placed, view);
                }
                placed
            })
            .collect()
    }
}

/// `RB_AutospriteDeform`: each group of 4 vertices becomes a square around
/// its centre, facing the viewer, with a half-width of 0.707 times the
/// centre-to-first-vertex distance, and its texture coordinates are reset to
/// the corners in Quake 3's order (top left, top right, bottom right, bottom
/// left as seen). The model's own indices still cover the square, since
/// both triangles share the 0-2 diagonal. Leftover vertices are kept.
pub fn face_viewer(vertices: &mut [Vertex], view: View) {
    const CORNERS: [([f32; 2], f32, f32); 4] =
        [([0.0, 0.0], -1.0, 1.0), ([1.0, 0.0], 1.0, 1.0), ([1.0, 1.0], 1.0, -1.0), ([0.0, 1.0], -1.0, -1.0)];
    for quad in vertices.chunks_exact_mut(4) {
        let mid = quad.iter().map(|v| Vec3::from(v.position)).sum::<Vec3>() / 4.0;
        let radius = (Vec3::from(quad[0].position) - mid).length() * 0.707;
        for (v, (st, r, u)) in quad.iter_mut().zip(CORNERS) {
            v.position = (mid + view.right * (r * radius) + view.up * (u * radius)).into();
            v.texcoord = st;
            v.normal = view.right.cross(view.up).into();
        }
    }
}

/// Rotation that turns a model's forward axis (+X) along `velocity`:
/// `vectoangles` gives yaw then pitch, and roll stays 0. A shot without
/// speed keeps the model's own axes.
pub fn facing(velocity: Vec3) -> Mat3 {
    let Some(forward) = velocity.try_normalize() else { return Mat3::IDENTITY };
    let yaw = forward.y.atan2(forward.x);
    let pitch = forward.z.clamp(-1.0, 1.0).asin();
    // A positive turn around Y tips +X down, so pitch up is negative.
    Mat3::from_rotation_z(yaw) * Mat3::from_rotation_y(-pitch)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spinning_shot_turns_about_its_own_up_axis() {
        let v = Vertex { position: [10.0, 0.0, 0.0], ..Default::default() };
        let shots = Shots { base: vec![vec![v]], autosprite: vec![false], first: 0, trace: 0.0, scale: 1.0, color: [255; 4] };
        // Flying along +Y, turned -90°: its nose points to +X.
        let placed = shots.place(Vec3::ZERO, Vec3::Y, -90.0, Vec3::ZERO, View::looking(Vec3::X));
        assert!(close(Vec3::from(placed[0][0].position), Vec3::X * 10.0), "{:?}", placed[0][0].position);
    }

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-4
    }

    #[test]
    fn the_model_points_along_the_flight() {
        for dir in [Vec3::X, Vec3::Y, -Vec3::X, Vec3::new(1.0, 1.0, 1.0).normalize(), Vec3::new(0.0, -1.0, -2.0).normalize()] {
            assert!(close(facing(dir * 9000.0) * Vec3::X, dir), "{dir:?}");
        }
        // Straight up or still: no NaN.
        assert!(close(facing(Vec3::Z) * Vec3::X, Vec3::Z));
        assert_eq!(facing(Vec3::ZERO), Mat3::IDENTITY);
    }

    #[test]
    fn placed_vertices_are_moved_and_full_bright() {
        let v = Vertex { position: [10.0, 0.0, 0.0], texcoord: [0.5, 0.5], lightmap_coord: [0.0; 2], normal: [1.0, 0.0, 0.0], color: [0; 4] };
        let shots = Shots { base: vec![vec![v]], autosprite: vec![false], first: 0, trace: TRACE, scale: 1.0, color: [255; 4] };
        let placed = shots.place(Vec3::new(100.0, 0.0, 50.0), Vec3::Y * 9000.0, 0.0, Vec3::new(100.0, 0.0, 50.0), View::looking(Vec3::X));
        let p = placed[0][0];
        assert!(close(Vec3::from(p.position), Vec3::new(100.0, 10.0, 50.0)));
        assert!(close(Vec3::from(p.normal), Vec3::Y));
        assert_eq!(p.color, [255; 4]);
        assert_eq!(p.texcoord, [0.5, 0.5]);
    }

    #[test]
    fn an_autosprite_quad_faces_the_camera_whatever_the_flight() {
        // The laser core: a square of half-width 8.7 in the model's XZ plane.
        let corner = |x: f32, z: f32| Vertex { position: [x, 0.0, z], ..Default::default() };
        let quad = vec![corner(8.7, 8.7), corner(-8.7, 8.7), corner(-8.7, -8.7), corner(8.7, -8.7)];
        let shots = Shots { base: vec![quad], autosprite: vec![true], first: 0, trace: TRACE, scale: 1.0, color: [255; 4] };
        let view = View::looking(Vec3::new(0.0, 1.0, 0.0));
        let origin = Vec3::new(10.0, 20.0, 30.0);
        for velocity in [Vec3::Y, Vec3::X, Vec3::new(1.0, 2.0, 3.0)] {
            let placed = &shots.place(origin, velocity * 9000.0, 0.0, origin, view)[0];
            // Centred on the shot, in the plane facing the camera (+Y),
            // with the corners at half-width 8.7 * sqrt(2) * 0.707.
            for v in placed {
                let d = Vec3::from(v.position) - origin;
                assert!(d.y.abs() < 1e-3, "{d:?}");
                assert!((d.x.abs() - 8.7).abs() < 0.01 && (d.z.abs() - 8.7).abs() < 0.01, "{d:?}");
            }
            // Quake 3's corner order for the texture.
            assert_eq!(placed[0].texcoord, [0.0, 0.0]);
            assert_eq!(placed[2].texcoord, [1.0, 1.0]);
        }
        let first = Vec3::from(shots.place(origin, Vec3::Y, 0.0, origin, view)[0][0].position) - origin;
        assert!(first.dot(view.right) < 0.0 && first.dot(view.up) > 0.0);
    }

    #[test]
    fn the_view_axes_are_right_and_up() {
        let v = View::looking(Vec3::X);
        assert!(close(v.right, -Vec3::Y) && close(v.up, Vec3::Z));
        // Looking straight down still gives usable axes.
        let v = View::looking(-Vec3::Z);
        assert!(v.right.is_normalized() && v.up.is_normalized() && v.right.dot(v.up).abs() < 1e-5);
    }

    #[test]
    fn the_trail_stretches_back_to_the_gun_up_to_the_trace_length() {
        // The laser trail: from 2.5 in front to 30 behind the origin.
        let at = |x: f32| Vertex { position: [x, 0.0, 3.0], ..Default::default() };
        let mut shots = Shots { base: vec![vec![at(2.5), at(-30.0)]], autosprite: vec![false], first: 0, trace: TRACE, scale: 1.0, color: [255; 4] };
        let tail_x = |shots: &Shots, travelled: f32| {
            let placed = shots.place(Vec3::new(travelled, 0.0, 0.0), Vec3::X * 9000.0, 0.0, Vec3::ZERO, View::looking(Vec3::Y));
            (placed[0][0].position[0], placed[0][1].position[0])
        };
        // Just fired: the model as is.
        assert_eq!(tail_x(&shots, 10.0), (12.5, -20.0));
        // 200 units out: the tail is back at the gun, the head unchanged.
        let (head, tail) = tail_x(&shots, 200.0);
        assert!((head - 202.5).abs() < 1e-3 && tail.abs() < 1e-3, "{head} {tail}");
        // Far away: at most `trace` units long.
        let (_, tail) = tail_x(&shots, 3000.0);
        assert!((tail - (3000.0 - TRACE)).abs() < 1e-2, "{tail}");
        // `--laser-trace 0`: the game's look.
        shots.trace = 0.0;
        assert_eq!(tail_x(&shots, 3000.0).1, 2970.0);
    }
}
