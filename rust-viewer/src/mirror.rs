//! Reflections on water and mirrors (`r_water`, off by default):
//! DarkPlacesRM's `R_Water_ProcessPlanes` for one plane a frame, the one
//! that shows most. The world is drawn a second time as seen from behind
//! the surface, at half the resolution (`r_water_resolutionmultiplier`),
//! and laid on it ([`crate::render::SecondView`]). What is behind the water
//! shows through undistorted: its refraction is not drawn.

use glam::{Mat4, Vec3, Vec4};
use rexuiz_assets::Map;
use rexuiz_assets::bsp::FaceKind;

/// How far behind the surface the reflected world still shows, in units:
/// without it the sky peeps through at the water's edges
/// (`r_water_clippingplanebias`).
const CLIP_BIAS: f32 = 8.0;

/// A flat reflecting face of the map.
struct Face {
    /// Its number in the map.
    face: usize,
    triangles: Vec<[Vec3; 3]>,
    /// Reflects behind too (`cull none`).
    two_sided: bool,
}

impl Face {
    /// How much of the view from `eye` it takes: the solid angle of its
    /// triangles (Van Oosterom and Strackee).
    fn size(&self, eye: Vec3) -> f32 {
        let angle = |t: &[Vec3; 3]| {
            let [a, b, c] = t.map(|p| (p - eye).normalize_or_zero());
            2.0 * a.dot(b.cross(c)).abs().atan2(1.0 + a.dot(b) + b.dot(c) + c.dot(a))
        };
        self.triangles.iter().map(angle).sum()
    }
}

/// Faces on one plane: `normal . p = dist`.
struct Plane {
    normal: Vec3,
    dist: f32,
    faces: Vec<Face>,
}

/// The reflecting planes of a map, its moving parts left out.
#[derive(Default)]
pub struct Mirrors(Vec<Plane>);

impl Mirrors {
    pub fn find(map: &Map) -> Self {
        let mut planes: Vec<Plane> = Vec::new();
        let still = map.bsp.models.first().map_or(0..0, |m| m.first_face.max(0) as usize..(m.first_face.max(0) + m.face_count.max(0)) as usize);
        for (i, face) in map.bsp.faces.iter().enumerate().filter(|(i, _)| still.contains(i)) {
            let Some(info) = map.materials.get(face.shader as usize).and_then(|m| m.info.as_ref()).filter(|i| i.reflection.is_some()) else { continue };
            if face.kind != FaceKind::Polygon {
                continue;
            }
            let range = &map.world.face_ranges[i];
            let points: Vec<Vec3> = map.world.indices[range.start as usize..range.end as usize].iter().map(|&v| map.world.vertices[v as usize].position.into()).collect();
            let Some(&first) = points.first() else { continue };
            let normal = Vec3::from(face.normal).normalize_or_zero();
            if normal == Vec3::ZERO {
                continue;
            }
            let triangles = points.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect();
            let face = Face { face: i, triangles, two_sided: info.two_sided };
            let dist = normal.dot(first);
            match planes.iter_mut().find(|p| p.normal.dot(normal) > 0.9999 && (p.dist - dist).abs() < 0.5) {
                Some(p) => p.faces.push(face),
                None => planes.push(Plane { normal, dist, faces: vec![face] }),
            }
        }
        Self(planes)
    }

    /// How many planes reflect.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// The plane to reflect in for an `eye`: of those with a face in sight
    /// (`seen`, by number), the one whose faces take most of the view.
    /// Its normal points to the eye's side.
    pub fn choose(&self, eye: Vec3, seen: &[bool]) -> Option<Vec4> {
        let size = |p: &Plane| {
            let height = p.normal.dot(eye) - p.dist;
            let faces = p.faces.iter().filter(|f| seen.get(f.face) == Some(&true) && (f.two_sided || height > 0.0));
            if height.abs() > 1.0 { faces.map(|f| f.size(eye)).sum() } else { 0.0 }
        };
        let (_, plane) = self.0.iter().map(|p| (size(p), p)).filter(|(s, _)| *s > 0.0).max_by(|a, b| a.0.total_cmp(&b.0))?;
        let side = if plane.normal.dot(eye) > plane.dist { 1.0 } else { -1.0 };
        Some((plane.normal * side).extend(plane.dist * side))
    }
}

/// Reflection through the plane `normal . p = dist` (`plane`: normal, dist).
fn reflect(plane: Vec4) -> Mat4 {
    let (n, d) = (plane.truncate(), plane.w);
    let axis = |a: Vec3| (a - 2.0 * n.dot(a) * n).extend(0.0);
    Mat4::from_cols(axis(Vec3::X), axis(Vec3::Y), axis(Vec3::Z), (2.0 * d * n).extend(1.0))
}

/// The view `view_proj` (the sky's: `sky_view_proj`, from `eye`) in the
/// mirror `plane`: what lies behind the surface is cut off by the view's
/// near plane, laid on it. A point of the surface is at the same place of
/// the picture in both views.
pub fn view(view_proj: Mat4, sky_view_proj: Mat4, eye: Vec3, plane: Vec4) -> crate::render::SecondView {
    let reflected = view_proj * reflect(plane);
    // Lengyel's oblique near plane, for depths from 0 to 1: the depth row
    // is the plane itself, scaled so that the farthest corner stays at 1.
    let near = plane.truncate().extend(CLIP_BIAS - plane.w);
    let c = reflected.inverse().transpose() * near;
    let corner = Vec4::new(c.x.signum(), c.y.signum(), 1.0, 1.0);
    let mut rows = [reflected.row(0), reflected.row(1), near / c.dot(corner), reflected.row(3)];
    if !rows[2].is_finite() {
        rows[2] = reflected.row(2);
    }
    crate::render::SecondView {
        view_proj: Mat4::from_cols_array_2d(&rows.map(|r| r.to_array())).transpose(),
        sky_view_proj: sky_view_proj * reflect(plane.truncate().extend(0.0)),
        eye: reflect(plane).transform_point3(eye),
        mirror: Some(plane),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mirror_shows_the_world_upside_down_from_the_surface_up() {
        let plane = Vec3::Z.extend(10.0);
        assert!((reflect(plane).transform_point3(Vec3::new(1.0, 2.0, 15.0)) - Vec3::new(1.0, 2.0, 5.0)).length() < 1e-4);
        let eye = Vec3::new(0.0, 0.0, 60.0);
        let look = crate::look_to(eye, Vec3::new(1.0, 0.0, -0.5).normalize(), Vec3::Z);
        let plain = crate::perspective(1.5, 1.3, 4.0, 65536.0) * look;
        let second = view(plain, plain, eye, plane);
        assert!((second.eye - Vec3::new(0.0, 0.0, -40.0)).length() < 1e-4);
        // On the surface: the same place in both pictures.
        let on = Vec3::new(120.0, 10.0, 10.0);
        let (a, b) = (plain.project_point3(on), second.view_proj.project_point3(on));
        assert!((a.truncate() - b.truncate()).length() < 1e-4, "{a} {b}");
        // Above it, in view; well below it, cut off.
        let above = second.view_proj.project_point3(Vec3::new(200.0, 0.0, 50.0));
        assert!((0.0..=1.0).contains(&above.z), "{above}");
        let below = second.view_proj * Vec3::new(200.0, 0.0, -10.0).extend(1.0);
        assert!(below.z < 0.0, "{below}");
        // Farther along the same look is deeper.
        assert!(second.view_proj.project_point3(Vec3::new(400.0, 0.0, 140.0)).z > above.z);
    }

    #[test]
    fn the_largest_plane_in_sight_is_chosen_facing_the_eye() {
        let face = |face: usize, z: f32, side: f32, two_sided: bool| Face { face, triangles: vec![[Vec3::new(0.0, 0.0, z), Vec3::new(side, 0.0, z), Vec3::new(0.0, side, z)]], two_sided };
        let mirrors = Mirrors(vec![
            Plane { normal: Vec3::Z, dist: 0.0, faces: vec![face(0, 0.0, 100.0, true)] },
            Plane { normal: Vec3::Z, dist: 50.0, faces: vec![face(1, 50.0, 400.0, true)] },
            Plane { normal: Vec3::Z, dist: 60.0, faces: vec![face(2, 60.0, 9000.0, false)] },
        ]);
        let eye = Vec3::new(50.0, 50.0, -100.0);
        assert_eq!(mirrors.choose(eye, &[true, true, true]), Some(Vec4::new(0.0, 0.0, -1.0, -50.0)));
        assert_eq!(mirrors.choose(eye, &[true, false, true]), Some(Vec4::new(0.0, 0.0, -1.0, 0.0)));
        assert_eq!(mirrors.choose(eye, &[false, false, true]), None);
        // Half the sky from very near a large square's two triangles.
        let big = |p: [[f32; 2]; 3]| p.map(|[x, y]| Vec3::new(x * 1e5, y * 1e5, 0.0));
        let square = Face { face: 0, triangles: vec![big([[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0]]), big([[-1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]])], two_sided: true };
        assert!((square.size(Vec3::new(3.0, 9.0, 10.0)) - std::f32::consts::TAU).abs() < 0.01);
    }
}
