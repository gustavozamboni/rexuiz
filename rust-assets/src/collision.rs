//! Box traces against a map's solid geometry, for movement and item drops.
//!
//! The map is turned into convex hulls once: one per brush, and one per
//! triangle of every curved surface (patch), so players can walk on curves
//! as in DarkPlacesRM (`mod_q3bsp_curves_collisions 1`). A trace sweeps an
//! axis-aligned box through them with Quake 3's `CM_TraceThroughBrush`
//! rules, including its 1/32 unit gap left in front of surfaces.

use crate::bsp::{Bsp, FaceKind, World};

/// `CONTENTS_PLAYERCLIP`: invisible walls that stop players only.
pub const CONTENTS_PLAYERCLIP: i32 = 0x10000;

/// Distance kept between a stopped box and the surface it hit, in units.
const EPSILON: f32 = 0.03125;

/// Result of a box trace.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Trace {
    /// Part of the move done, from 0 to 1.
    pub fraction: f32,
    /// Where the box stopped.
    pub end: [f32; 3],
    /// Normal of the surface hit, or zero when nothing was hit.
    pub normal: [f32; 3],
    /// The box started inside solid geometry. The move still goes on until
    /// it enters another hull, as in Quake 3, so a box can leave a wall.
    pub start_solid: bool,
    /// The whole move stays inside one hull; `fraction` is then 0.
    pub all_solid: bool,
}

/// A convex volume: inside means behind every plane.
#[derive(Debug, Clone)]
struct Hull {
    /// Outward plane normals and distances.
    planes: Vec<([f32; 3], f32)>,
    mins: [f32; 3],
    maxs: [f32; 3],
    contents: i32,
}

/// Solid geometry of a map, ready for traces.
#[derive(Debug, Clone, Default)]
pub struct Collision {
    hulls: Vec<Hull>,
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn normalize(v: [f32; 3]) -> Option<[f32; 3]> {
    let length = dot(v, v).sqrt();
    (length > 1e-6).then(|| v.map(|x| x / length))
}

impl Collision {
    /// Hulls of the world model's brushes and of its curved surfaces.
    /// Brush models (doors, platforms) are left out: they move.
    pub fn new(bsp: &Bsp, world: &World) -> Self {
        let mut hulls = Vec::new();
        let contents_of = |shader: i32| {
            usize::try_from(shader).ok().and_then(|s| bsp.shaders.get(s)).map_or(0, |s| s.contents)
        };
        if let Some(model) = bsp.models.first() {
            let (first, count) = (model.first_brush.max(0) as usize, model.brush_count.max(0) as usize);
            for brush in bsp.brushes.get(first..first + count).unwrap_or(&[]) {
                let (side0, sides) = (brush.first_side.max(0) as usize, brush.side_count.max(0) as usize);
                let Some(sides) = bsp.brush_sides.get(side0..side0 + sides).filter(|s| !s.is_empty()) else {
                    continue;
                };
                let planes: Option<Vec<_>> = sides
                    .iter()
                    .map(|&p| usize::try_from(p).ok().and_then(|p| bsp.planes.get(p)).map(|p| (p.normal, p.dist)))
                    .collect();
                let Some(planes) = planes else { continue };
                // Quake 3 compilers start every brush with its six axial
                // sides; a missing one leaves that bound open.
                let (mut mins, mut maxs) = ([f32::NEG_INFINITY; 3], [f32::INFINITY; 3]);
                for &(n, d) in &planes {
                    for axis in 0..3 {
                        let other = (n[(axis + 1) % 3], n[(axis + 2) % 3]);
                        if other == (0.0, 0.0) && n[axis] == 1.0 {
                            maxs[axis] = d;
                        } else if other == (0.0, 0.0) && n[axis] == -1.0 {
                            mins[axis] = -d;
                        }
                    }
                }
                hulls.push(Hull { planes, mins, maxs, contents: contents_of(brush.shader) });
            }
        }
        for (face, range) in bsp.faces.iter().zip(&world.face_ranges) {
            if face.kind != FaceKind::Patch {
                continue;
            }
            let contents = contents_of(face.shader);
            let indices = world.indices.get(range.start as usize..range.end as usize).unwrap_or(&[]);
            for triangle in indices.chunks_exact(3) {
                let points: Option<Vec<[f32; 3]>> =
                    triangle.iter().map(|&i| world.vertices.get(i as usize).map(|v| v.position)).collect();
                if let Some(hull) = points.and_then(|p| triangle_hull([p[0], p[1], p[2]], contents)) {
                    hulls.push(hull);
                }
            }
        }
        Self { hulls }
    }

    /// Number of convex hulls, for statistics.
    pub fn hull_count(&self) -> usize {
        self.hulls.len()
    }

    /// Sweep the box `mins..maxs` (relative to its origin) from `start` to
    /// `end` through every hull whose contents share a bit with `mask`, such
    /// as `CONTENTS_SOLID | CONTENTS_PLAYERCLIP` for a player.
    pub fn trace(&self, start: [f32; 3], end: [f32; 3], mins: [f32; 3], maxs: [f32; 3], mask: i32) -> Trace {
        let mut result = Trace { fraction: 1.0, end, normal: [0.0; 3], start_solid: false, all_solid: false };
        // Space swept by the box, to skip hulls quickly.
        let lo: [f32; 3] = std::array::from_fn(|i| start[i].min(end[i]) + mins[i] - 1.0);
        let hi: [f32; 3] = std::array::from_fn(|i| start[i].max(end[i]) + maxs[i] + 1.0);
        for hull in &self.hulls {
            if hull.contents & mask == 0 || (0..3).any(|i| hull.maxs[i] < lo[i] || hull.mins[i] > hi[i]) {
                continue;
            }
            let (mut enter, mut leave) = (-1.0f32, 1.0f32);
            let mut enter_normal = [0.0; 3];
            let (mut starts_out, mut ends_out, mut misses) = (false, false, false);
            for &(normal, plane_dist) in &hull.planes {
                // Push the plane out by the box corner that reaches it first.
                let offset: [f32; 3] = std::array::from_fn(|i| if normal[i] < 0.0 { maxs[i] } else { mins[i] });
                let dist = plane_dist - dot(offset, normal);
                let d1 = dot(start, normal) - dist;
                let d2 = dot(end, normal) - dist;
                starts_out |= d1 > 0.0;
                ends_out |= d2 > 0.0;
                if d1 > 0.0 && (d2 >= EPSILON || d2 >= d1) {
                    misses = true;
                    break;
                }
                if d1 <= 0.0 && d2 <= 0.0 {
                    continue;
                }
                if d1 > d2 {
                    let f = ((d1 - EPSILON) / (d1 - d2)).max(0.0);
                    if f > enter {
                        enter = f;
                        enter_normal = normal;
                    }
                } else {
                    leave = leave.min(((d1 + EPSILON) / (d1 - d2)).min(1.0));
                }
            }
            if misses {
                continue;
            }
            if !starts_out {
                result.start_solid = true;
                if !ends_out {
                    result.all_solid = true;
                    result.fraction = 0.0;
                    result.end = start;
                    return result;
                }
                continue;
            }
            if enter < leave && enter > -1.0 && enter < result.fraction {
                result.fraction = enter.max(0.0);
                result.normal = enter_normal;
            }
        }
        if result.fraction < 1.0 {
            result.end = std::array::from_fn(|i| start[i] + (end[i] - start[i]) * result.fraction);
        }
        result
    }
}

/// A thin hull around one triangle of a curved surface: its plane on both
/// sides, a plane through each edge, and its bounding box as bevels so that
/// boxes do not catch on the sharp edges.
fn triangle_hull(p: [[f32; 3]; 3], contents: i32) -> Option<Hull> {
    let normal = normalize(cross(sub(p[1], p[0]), sub(p[2], p[0])))?;
    let d = dot(normal, p[0]);
    let mut planes = vec![(normal, d), (normal.map(|x| -x), -d)];
    for i in 0..3 {
        let (a, b) = (p[i], p[(i + 1) % 3]);
        let edge = normalize(cross(sub(b, a), normal))?;
        planes.push((edge, dot(edge, a)));
    }
    let mins: [f32; 3] = std::array::from_fn(|i| p[0][i].min(p[1][i]).min(p[2][i]));
    let maxs: [f32; 3] = std::array::from_fn(|i| p[0][i].max(p[1][i]).max(p[2][i]));
    for axis in 0..3 {
        let mut n = [0.0; 3];
        n[axis] = 1.0;
        planes.push((n, maxs[axis]));
        n[axis] = -1.0;
        planes.push((n, -mins[axis]));
    }
    Some(Hull { planes, mins, maxs, contents })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bsp::CONTENTS_SOLID;

    /// The solid box `mins..maxs` as a brush hull.
    fn block(mins: [f32; 3], maxs: [f32; 3], contents: i32) -> Hull {
        let mut planes = Vec::new();
        for axis in 0..3 {
            let mut n = [0.0; 3];
            n[axis] = 1.0;
            planes.push((n, maxs[axis]));
            n[axis] = -1.0;
            planes.push((n, -mins[axis]));
        }
        Hull { planes, mins, maxs, contents }
    }

    const PLAYER: ([f32; 3], [f32; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 45.0]);

    #[test]
    fn a_falling_box_stops_just_above_the_floor_and_reports_its_normal() {
        let world = Collision { hulls: vec![block([-512.0, -512.0, -16.0], [512.0, 512.0, 0.0], CONTENTS_SOLID)] };
        let t = world.trace([0.0, 0.0, 100.0], [0.0, 0.0, -100.0], PLAYER.0, PLAYER.1, CONTENTS_SOLID);
        assert!((t.end[2] - 24.03125).abs() < 0.01, "stopped at {:?}", t.end);
        assert_eq!(t.normal, [0.0, 0.0, 1.0]);
        assert!(!t.start_solid);
        // Not solid for this mask: nothing is hit.
        let clip = Collision { hulls: vec![block([-512.0, -512.0, -16.0], [512.0, 512.0, 0.0], CONTENTS_PLAYERCLIP)] };
        assert_eq!(clip.trace([0.0, 0.0, 100.0], [0.0, 0.0, -100.0], PLAYER.0, PLAYER.1, CONTENTS_SOLID).fraction, 1.0);
    }

    #[test]
    fn a_box_inside_a_wall_is_start_solid_and_can_leave_it() {
        let world = Collision { hulls: vec![block([-64.0, -64.0, -64.0], [64.0, 64.0, 64.0], CONTENTS_SOLID)] };
        let stuck = world.trace([0.0; 3], [0.0; 3], [-1.0; 3], [1.0; 3], CONTENTS_SOLID);
        assert!(stuck.start_solid && stuck.all_solid && stuck.fraction == 0.0);
        let out = world.trace([0.0; 3], [200.0, 0.0, 0.0], [-1.0; 3], [1.0; 3], CONTENTS_SOLID);
        assert!(out.start_solid && !out.all_solid && out.fraction == 1.0);
    }

    #[test]
    fn a_box_lands_on_a_sloped_triangle() {
        // A ramp rising along +X, its triangle wide enough for the box.
        let ramp = triangle_hull([[-200.0, -200.0, -100.0], [200.0, -200.0, 100.0], [0.0, 400.0, 0.0]], CONTENTS_SOLID)
            .unwrap();
        let world = Collision { hulls: vec![ramp] };
        let t = world.trace([0.0, 0.0, 200.0], [0.0, 0.0, -200.0], [-1.0; 3], [1.0; 3], CONTENTS_SOLID);
        assert!(t.fraction < 1.0 && t.normal[2] > 0.8 && t.normal[0] < 0.0, "{t:?}");
        // Under the ramp's edge, nothing is hit.
        let miss = world.trace([0.0, -300.0, 200.0], [0.0, -300.0, -200.0], [-1.0; 3], [1.0; 3], CONTENTS_SOLID);
        assert_eq!(miss.fraction, 1.0);
    }
}
