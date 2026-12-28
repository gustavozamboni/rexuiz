//! Box traces against a map's solid geometry, for movement and item drops.
//!
//! The map is turned into convex hulls once: one per brush, and one per
//! triangle of every curved surface (patch), so players can walk on curves
//! as in DarkPlacesRM (`mod_q3bsp_curves_collisions 1`). A trace sweeps an
//! axis-aligned box through them with Quake 3's `CM_TraceThroughBrush`
//! rules, including its 1/32 unit gap left in front of surfaces.
//!
//! The hulls of the map sit in a bounding-volume tree, built at the first
//! query after they change, so that a trace only tests the hulls near its
//! path: maps made of many curved surfaces have tens of thousands of
//! triangles. Boxes from [`Collision::add_box`] move, so they stay out of
//! the tree and are always tested, as are hulls with an open side.

use crate::bsp::{Bsp, FaceKind, World};

/// `CONTENTS_PLAYERCLIP`: invisible walls that stop players only.
pub const CONTENTS_PLAYERCLIP: i32 = 0x10000;

/// Liquids, which slow players and let them swim.
/// A player or monster box (Q3's `CONTENTS_BODY`, DarkPlacesRM's
/// `SUPERCONTENTS_BODY`), solid to players but not to dropped items.
pub const CONTENTS_BODY: i32 = 0x0200_0000;
pub const CONTENTS_LAVA: i32 = 8;
pub const CONTENTS_SLIME: i32 = 16;
pub const CONTENTS_WATER: i32 = 32;
pub const CONTENTS_LIQUID: i32 = CONTENTS_LAVA | CONTENTS_SLIME | CONTENTS_WATER;

/// `Q3SURFACEFLAG_SLICK`: a surface without friction (`surfaceparm slick`).
pub const SURF_SLICK: i32 = 2;
/// `Q3SURFACEFLAG_NOIMPACT`: projectiles vanish on it, set on the sky.
pub const SURF_NOIMPACT: i32 = 16;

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
    /// Surface flags of the side hit (`trace_dphitq3surfaceflags`), such
    /// as [`SURF_SLICK`]; 0 when nothing was hit and on boxes.
    pub surface_flags: i32,
    /// Contents of the hull hit (`trace_dphitcontents`), such as
    /// [`CONTENTS_PLAYERCLIP`]; 0 when nothing was hit.
    pub contents: i32,
}

/// A convex volume: inside means behind every plane.
#[derive(Debug, Clone)]
struct Hull {
    /// Outward plane normals and distances.
    planes: Vec<([f32; 3], f32)>,
    mins: [f32; 3],
    maxs: [f32; 3],
    contents: i32,
    /// Surface flags of each plane, in the order of `planes`; empty when
    /// all are 0.
    flags: Vec<i32>,
}

/// Solid geometry of a map, ready for traces.
#[derive(Debug, Clone, Default)]
pub struct Collision {
    hulls: Vec<Hull>,
    /// Indices of the boxes of [`Collision::add_box`].
    boxes: Vec<usize>,
    /// The tree over every other hull, built when first needed.
    tree: std::sync::OnceLock<Tree>,
}

/// A bounding-volume tree over hull indices.
#[derive(Debug, Clone, Default)]
struct Tree {
    nodes: Vec<Node>,
    /// Hull indices, each leaf holding a run of them.
    items: Vec<u32>,
    /// Hulls left out of the tree and always tested: moving boxes and
    /// hulls with infinite bounds.
    always: Vec<u32>,
}

#[derive(Debug, Clone, Copy)]
struct Node {
    mins: [f32; 3],
    maxs: [f32; 3],
    /// A leaf's run in `items` (`count > 0`), or the inner node's first
    /// child (the second is `first + 1`) when `count == 0`.
    first: u32,
    count: u32,
}

thread_local! {
    /// [`Collision::trace_masked`]'s candidate hulls, kept between traces.
    static CANDIDATES: std::cell::Cell<Vec<u32>> = const { std::cell::Cell::new(Vec::new()) };
}

/// Hulls per leaf at most.
const LEAF_SIZE: usize = 4;

impl Tree {
    fn build(hulls: &[Hull], boxes: &[usize]) -> Self {
        let mut tree = Tree::default();
        let mut items = Vec::new();
        for (i, h) in hulls.iter().enumerate() {
            let finite = h.mins.iter().chain(&h.maxs).all(|v| v.is_finite());
            if boxes.contains(&i) || !finite {
                tree.always.push(i as u32);
            } else {
                items.push(i as u32);
            }
        }
        if !items.is_empty() {
            tree.nodes.push(Node { mins: [0.0; 3], maxs: [0.0; 3], first: 0, count: 0 });
            tree.split(0, &mut items, 0, hulls);
        }
        tree.items = items;
        tree
    }

    /// Fill node `node` with `items[start..]` (the slice given), splitting
    /// at the median of the longest axis of the hulls' centres.
    fn split(&mut self, node: usize, items: &mut [u32], start: usize, hulls: &[Hull]) {
        let mut mins = [f32::INFINITY; 3];
        let mut maxs = [f32::NEG_INFINITY; 3];
        let (mut cmin, mut cmax) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for &i in items.iter() {
            let h = &hulls[i as usize];
            for a in 0..3 {
                mins[a] = mins[a].min(h.mins[a]);
                maxs[a] = maxs[a].max(h.maxs[a]);
                let c = (h.mins[a] + h.maxs[a]) * 0.5;
                cmin[a] = cmin[a].min(c);
                cmax[a] = cmax[a].max(c);
            }
        }
        if items.len() <= LEAF_SIZE {
            self.nodes[node] = Node { mins, maxs, first: start as u32, count: items.len() as u32 };
            return;
        }
        let axis = (0..3).max_by(|&a, &b| (cmax[a] - cmin[a]).total_cmp(&(cmax[b] - cmin[b]))).unwrap_or(0);
        let centre = |i: &u32| hulls[*i as usize].mins[axis] + hulls[*i as usize].maxs[axis];
        let half = items.len() / 2;
        items.select_nth_unstable_by(half, |a, b| centre(a).total_cmp(&centre(b)));
        let first = self.nodes.len();
        self.nodes[node] = Node { mins, maxs, first: first as u32, count: 0 };
        self.nodes.push(Node { mins, maxs, first: 0, count: 0 });
        self.nodes.push(Node { mins, maxs, first: 0, count: 0 });
        let (left, right) = items.split_at_mut(half);
        self.split(first, left, start, hulls);
        self.split(first + 1, right, start + half, hulls);
    }

    /// Call `f` with every hull of the nodes `enter` accepts (by their
    /// bounds), and with the hulls always tested. The walk keeps its
    /// stack on the stack: a node holds at least half its parent's hulls
    /// less one, so the depth stays under 33 for 2^32 hulls, and the
    /// stack holds at most one node a level plus one.
    fn walk(&self, enter: impl Fn(&Node) -> bool, mut f: impl FnMut(usize)) {
        for &i in &self.always {
            f(i as usize);
        }
        if self.nodes.is_empty() {
            return;
        }
        let mut stack = [0u32; 64];
        let mut depth = 1;
        while depth > 0 {
            depth -= 1;
            let node = &self.nodes[stack[depth] as usize];
            if !enter(node) {
                continue;
            }
            if node.count > 0 {
                let run = node.first as usize..(node.first + node.count) as usize;
                for &i in &self.items[run] {
                    f(i as usize);
                }
            } else {
                stack[depth] = node.first;
                stack[depth + 1] = node.first + 1;
                depth += 2;
            }
        }
    }

    /// Call `f` with every hull whose bounds `sweep` may touch.
    fn visit_sweep(&self, sweep: &Sweep, f: impl FnMut(usize)) {
        self.walk(|node| sweep.touches(node.mins, node.maxs), f);
    }

    /// Call `f` with every hull whose bounds may overlap `lo..hi`.
    fn visit(&self, lo: [f32; 3], hi: [f32; 3], f: impl FnMut(usize)) {
        self.walk(|node| !(0..3).any(|a| node.maxs[a] < lo[a] || node.mins[a] > hi[a]), f);
    }
}

/// A box's move from `start` to `end`, for skipping hulls: the bounds a
/// hull must touch to meet the box somewhere along the way, with the
/// 1-unit margin of the swept-box test it refines. A long diagonal move
/// (a bot's sight line) sweeps a box over much of the map, while the
/// hulls near its segment are few.
struct Sweep {
    start: [f32; 3],
    delta: [f32; 3],
    /// The box's `mins` less the margin, and `maxs` plus it.
    lo: [f32; 3],
    hi: [f32; 3],
}

impl Sweep {
    fn new(start: [f32; 3], end: [f32; 3], mins: [f32; 3], maxs: [f32; 3]) -> Self {
        Self { start, delta: std::array::from_fn(|i| end[i] - start[i]), lo: mins.map(|m| m - 1.0), hi: maxs.map(|m| m + 1.0) }
    }

    /// Whether the box, somewhere along the move, overlaps `mins..maxs`
    /// (with the margin): the box's position must lie in `mins - hi ..
    /// maxs - lo` on each axis, for a common part of the move. Rounding
    /// keeps a hull rather than skips it (a little slack on the times).
    fn touches(&self, mins: [f32; 3], maxs: [f32; 3]) -> bool {
        let (mut first, mut last) = (0.0f32, 1.0f32);
        for a in 0..3 {
            let (lo, hi) = (mins[a] - self.hi[a], maxs[a] - self.lo[a]);
            let (s, d) = (self.start[a], self.delta[a]);
            if d.abs() < 1e-6 {
                if s < lo || s > hi {
                    return false;
                }
                continue;
            }
            let (mut t0, mut t1) = ((lo - s) / d, (hi - s) / d);
            if t0 > t1 {
                std::mem::swap(&mut t0, &mut t1);
            }
            first = first.max(t0);
            last = last.min(t1);
            if first > last + 1e-4 {
                return false;
            }
        }
        true
    }
}

/// The six outward planes of an axis-aligned box: +x, -x, +y, -y, +z, -z.
fn box_plane_array(mins: [f32; 3], maxs: [f32; 3]) -> [([f32; 3], f32); 6] {
    std::array::from_fn(|i| {
        let axis = i / 2;
        let mut n = [0.0; 3];
        if i % 2 == 0 {
            n[axis] = 1.0;
            (n, maxs[axis])
        } else {
            n[axis] = -1.0;
            (n, -mins[axis])
        }
    })
}

/// [`box_plane_array`] for a [`Hull`].
fn box_planes(mins: [f32; 3], maxs: [f32; 3]) -> Vec<([f32; 3], f32)> {
    box_plane_array(mins, maxs).to_vec()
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
    /// Brush models (doors, platforms, triggers) are left out; add the
    /// static ones with [`Collision::add_model`].
    pub fn new(bsp: &Bsp, world: &World) -> Self {
        let mut collision = Self::model(bsp, 0);
        let contents_of = |shader: i32| {
            usize::try_from(shader).ok().and_then(|s| bsp.shaders.get(s)).map_or(0, |s| s.contents)
        };
        let flags_of = |shader: i32| {
            usize::try_from(shader).ok().and_then(|s| bsp.shaders.get(s)).map_or(0, |s| s.surface_flags)
        };
        let hulls = &mut collision.hulls;
        for (face, range) in bsp.faces.iter().zip(&world.face_ranges) {
            if face.kind != FaceKind::Patch {
                continue;
            }
            let contents = contents_of(face.shader);
            let flags = flags_of(face.shader);
            let indices = world.indices.get(range.start as usize..range.end as usize).unwrap_or(&[]);
            for triangle in indices.chunks_exact(3) {
                let points: Option<Vec<[f32; 3]>> =
                    triangle.iter().map(|&i| world.vertices.get(i as usize).map(|v| v.position)).collect();
                if let Some(mut hull) = points.and_then(|p| triangle_hull([p[0], p[1], p[2]], contents)) {
                    hull.flags = vec![flags; hull.planes.len()];
                    hulls.push(hull);
                }
            }
        }
        collision
    }

    /// Hulls of one brush model (0 is the world), with each brush's contents.
    /// Trigger brushes usually have no solid bit: test them with
    /// [`Collision::touches`].
    pub fn model(bsp: &Bsp, index: usize) -> Self {
        let mut collision = Self::default();
        collision.add_model(bsp, index);
        collision
    }

    /// Add the brushes of brush model `index`, such as a `func_wall`.
    /// Each side keeps its shader's surface flags as compiled in the BSP;
    /// DarkPlacesRM reads them from the shader script's `surfaceparm`s,
    /// from which the compiler wrote them.
    pub fn add_model(&mut self, bsp: &Bsp, index: usize) {
        let contents_of = |shader: i32| {
            usize::try_from(shader).ok().and_then(|s| bsp.shaders.get(s)).map_or(0, |s| s.contents)
        };
        let flags_of = |shader: i32| {
            usize::try_from(shader).ok().and_then(|s| bsp.shaders.get(s)).map_or(0, |s| s.surface_flags)
        };
        let Some(model) = bsp.models.get(index) else { return };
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
            let flags: Vec<i32> = (side0..side0 + planes.len())
                .map(|i| bsp.brush_side_shaders.get(i).map_or(0, |&s| flags_of(s)))
                .collect();
            let flags = if flags.iter().all(|&f| f == 0) { Vec::new() } else { flags };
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
            self.hulls.push(Hull { planes, mins, maxs, contents: contents_of(brush.shader), flags });
        }
        self.tree = Default::default();
    }

    fn tree(&self) -> &Tree {
        self.tree.get_or_init(|| Tree::build(&self.hulls, &self.boxes))
    }

    /// Add the axis-aligned box `mins..maxs` (absolute), such as a
    /// standing player with [`CONTENTS_BODY`]. Returns its number for
    /// [`Collision::set_box`].
    pub fn add_box(&mut self, mins: [f32; 3], maxs: [f32; 3], contents: i32) -> usize {
        self.hulls.push(Hull { planes: box_planes(mins, maxs), mins, maxs, contents, flags: Vec::new() });
        self.boxes.push(self.hulls.len() - 1);
        self.tree = Default::default();
        self.hulls.len() - 1
    }

    /// Move or resize box `index` from [`Collision::add_box`], such as a
    /// player's box shrinking to a corpse's. Other hulls are left alone.
    pub fn set_box(&mut self, index: usize, mins: [f32; 3], maxs: [f32; 3]) {
        if let Some(hull) = self.hulls.get_mut(index) {
            *hull = Hull { planes: box_planes(mins, maxs), mins, maxs, contents: hull.contents, flags: Vec::new() };
        }
    }

    /// Contents bits of every hull containing `point`, such as
    /// [`CONTENTS_WATER`].
    pub fn point_contents(&self, point: [f32; 3]) -> i32 {
        let mut contents = 0;
        self.tree().visit(point, point, |i| {
            let h = &self.hulls[i];
            if (0..3).all(|a| point[a] >= h.mins[a] && point[a] <= h.maxs[a]) && h.planes.iter().all(|&(n, d)| dot(point, n) <= d) {
                contents |= h.contents;
            }
        });
        contents
    }

    /// Whether the box `mins..maxs` at `origin` overlaps any hull, whatever
    /// its contents: QuakeC's `trigger_exact_hit` for a trigger's brushes.
    pub fn touches(&self, origin: [f32; 3], mins: [f32; 3], maxs: [f32; 3]) -> bool {
        self.trace_masked(origin, origin, mins, maxs, |_| true).start_solid
    }

    /// Number of convex hulls, for statistics.
    pub fn hull_count(&self) -> usize {
        self.hulls.len()
    }

    /// Sweep the box `mins..maxs` (relative to its origin) from `start` to
    /// `end` through every hull whose contents share a bit with `mask`, such
    /// as `CONTENTS_SOLID | CONTENTS_PLAYERCLIP` for a player.
    pub fn trace(&self, start: [f32; 3], end: [f32; 3], mins: [f32; 3], maxs: [f32; 3], mask: i32) -> Trace {
        self.trace_masked(start, end, mins, maxs, |contents| contents & mask != 0)
    }

    /// [`Collision::trace`] through the hulls whose contents `keep`
    /// accepts, for a mask in other units (DarkPlaces' supercontents).
    pub fn trace_filtered(&self, start: [f32; 3], end: [f32; 3], mins: [f32; 3], maxs: [f32; 3], keep: impl Fn(i32) -> bool) -> Trace {
        self.trace_masked(start, end, mins, maxs, keep)
    }

    /// [`Collision::point_contents`] of this model placed at `origin` and
    /// turned by `angles`, as in [`Collision::trace_placed`].
    pub fn point_contents_placed(&self, origin: [f32; 3], angles: [f32; 3], point: [f32; 3]) -> i32 {
        self.point_contents(to_model(origin, angles, point))
    }

    /// Trace in world space through this model placed at `origin` and
    /// turned by `angles` (pitch, yaw, roll in degrees): a moving brush
    /// entity, as `Collision_ClipToGenericEntity` clips one. Like
    /// DarkPlacesRM, the move turns into the model's space but the box
    /// keeps its axes. The normal comes back in world space.
    #[allow(clippy::too_many_arguments)]
    pub fn trace_placed(&self, origin: [f32; 3], angles: [f32; 3], start: [f32; 3], end: [f32; 3], mins: [f32; 3], maxs: [f32; 3], keep: impl Fn(i32) -> bool) -> Trace {
        let turned = angles != [0.0; 3];
        let axes = rotation(angles);
        let local = |p| to_model(origin, angles, p);
        let mut t = self.trace_masked(local(start), local(end), mins, maxs, keep);
        if turned {
            t.normal = std::array::from_fn(|i| axes[0][i] * t.normal[0] + axes[1][i] * t.normal[1] + axes[2][i] * t.normal[2]);
        }
        t.end = if t.all_solid { start } else { std::array::from_fn(|i| start[i] + (end[i] - start[i]) * t.fraction) };
        t
    }


    fn trace_masked(
        &self,
        start: [f32; 3],
        end: [f32; 3],
        mins: [f32; 3],
        maxs: [f32; 3],
        keep: impl Fn(i32) -> bool,
    ) -> Trace {
        let mut result = Trace { fraction: 1.0, end, normal: [0.0; 3], start_solid: false, all_solid: false, surface_flags: 0, contents: 0 };
        // Space swept by the box, to skip hulls quickly.
        let lo: [f32; 3] = std::array::from_fn(|i| start[i].min(end[i]) + mins[i] - 1.0);
        let hi: [f32; 3] = std::array::from_fn(|i| start[i].max(end[i]) + maxs[i] + 1.0);
        // Only the hulls near the move's segment: the same as the swept
        // box finds, fewer for long diagonal moves.
        let sweep = Sweep::new(start, end, mins, maxs);
        // The candidates, in a buffer each thread keeps (a trace allocates
        // nothing once it has grown). The hulls are clipped in map order,
        // as without the tree; `clip_hull` does not trace again.
        let stuck = CANDIDATES.with(|buffer| {
            let mut candidates = buffer.take();
            candidates.clear();
            self.tree().visit_sweep(&sweep, |i| candidates.push(i as u32));
            candidates.sort_unstable();
            let stuck = candidates.iter().map(|&i| &self.hulls[i as usize]).any(|hull| {
                let skip = !keep(hull.contents) || (0..3).any(|i| hull.maxs[i] < lo[i] || hull.mins[i] > hi[i]) || !sweep.touches(hull.mins, hull.maxs);
                !skip && clip_hull(hull, start, end, mins, maxs, &mut result)
            });
            buffer.set(candidates);
            stuck
        });
        if stuck {
            return result;
        }
        if result.fraction < 1.0 {
            result.end = std::array::from_fn(|i| start[i] + (end[i] - start[i]) * result.fraction);
        }
        result
    }
}

/// Clip the box `mins..maxs` moving from `start` to `end` against `hull`,
/// keeping the nearest hit in `result`. Returns true when the whole move
/// stays inside the hull (`result` is then final).
fn clip_hull(hull: &Hull, start: [f32; 3], end: [f32; 3], mins: [f32; 3], maxs: [f32; 3], result: &mut Trace) -> bool {
    clip_planes(&hull.planes, &hull.flags, hull.contents, start, end, mins, maxs, result)
}

/// [`clip_hull`] for a hull given by its `planes`, their surface `flags`
/// (empty when all are 0) and its `contents`.
#[allow(clippy::too_many_arguments)]
fn clip_planes(planes: &[([f32; 3], f32)], flags: &[i32], contents: i32, start: [f32; 3], end: [f32; 3], mins: [f32; 3], maxs: [f32; 3], result: &mut Trace) -> bool {
    let (mut enter, mut leave) = (-1.0f32, 1.0f32);
    let mut enter_normal = [0.0; 3];
    let mut enter_flags = 0;
    let (mut starts_out, mut ends_out, mut misses) = (false, false, false);
    for (side, &(normal, plane_dist)) in planes.iter().enumerate() {
        // Push the plane out by the box corner that reaches it first.
        let offset: [f32; 3] = std::array::from_fn(|i| if normal[i] < 0.0 { maxs[i] } else { mins[i] });
        let dist = plane_dist - dot(offset, normal);
        let d1 = dot(start, normal) - dist;
        let d2 = dot(end, normal) - dist;
        starts_out |= d1 > 0.0;
        ends_out |= d2 > 0.0;
        // Outside this plane for the whole move: no contact with the
        // hull. As DarkPlaces' `Collision_TraceBrushBrushFloat`, a box
        // exactly touching the plane (`d1 == 0`) that does not move into
        // it is outside: a box resting on a floor, or the waypoints that
        // maps place exactly on it, are not stuck.
        if (d1 > 0.0 && (d2 >= EPSILON || d2 >= d1)) || (d1 >= 0.0 && d2 >= d1) {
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
                enter_flags = flags.get(side).copied().unwrap_or(0);
            }
        } else {
            leave = leave.min(((d1 + EPSILON) / (d1 - d2)).min(1.0));
        }
    }
    if misses {
        return false;
    }
    if !starts_out {
        result.start_solid = true;
        // A box that does not move only starts inside: as DarkPlaces'
        // `Collision_TraceBrushBrushFloat` (`allsolid` needs a leave
        // fraction under 1), the fraction stays 1 and the trace is not
        // all solid, so that an entity it also starts in becomes the hit
        // ([`Trace::combine`]). Rexuiz's exact trigger test (teleporters,
        // jump pads) traces a player's box in place this way.
        if start == end {
            return false;
        }
        if !ends_out {
            result.all_solid = true;
            result.fraction = 0.0;
            result.end = start;
            return true;
        }
        return false;
    }
    if enter < leave && enter > -1.0 && enter < result.fraction {
        result.fraction = enter.max(0.0);
        result.normal = enter_normal;
        result.surface_flags = enter_flags;
        result.contents = contents;
    }
    false
}

/// World point `p` in the space of a model placed at `origin` and turned
/// by `angles`.
fn to_model(origin: [f32; 3], angles: [f32; 3], p: [f32; 3]) -> [f32; 3] {
    let d = sub(p, origin);
    if angles == [0.0; 3] { d } else { rotation(angles).map(|a| dot(a, d)) }
}

/// The axes of Quake angles (pitch, yaw, roll in degrees): forward, left
/// and up, as `Matrix4x4_CreateFromQuakeEntity` builds them (yaw, then
/// pitch, then roll). A point `p` of a model turned so is at
/// `forward * p.x + left * p.y + up * p.z`.
pub fn rotation(angles: [f32; 3]) -> [[f32; 3]; 3] {
    let [forward, right, up] = crate::math::angle_vectors(angles);
    [forward, right.map(|c| -c), up]
}

/// Trace the box `mins..maxs` from `start` to `end` against the solid
/// box `box_mins..box_maxs` (world space) of contents `contents`: an
/// entity without a brush model, such as a player or an item.
pub fn trace_box(box_mins: [f32; 3], box_maxs: [f32; 3], contents: i32, start: [f32; 3], end: [f32; 3], mins: [f32; 3], maxs: [f32; 3]) -> Trace {
    // On the stack: the players' and items' boxes are met by most traces.
    let planes = box_plane_array(box_mins, box_maxs);
    let mut t = Trace::miss(end);
    if !clip_planes(&planes, &[], contents, start, end, mins, maxs, &mut t) && t.fraction < 1.0 {
        t.end = std::array::from_fn(|i| start[i] + (end[i] - start[i]) * t.fraction);
    }
    t
}

impl Trace {
    /// A move that hit nothing and ended at `end`.
    pub fn miss(end: [f32; 3]) -> Self {
        Self { fraction: 1.0, end, normal: [0.0; 3], start_solid: false, all_solid: false, surface_flags: 0, contents: 0 }
    }

    /// Whether it hit something or started inside something.
    pub fn hit(&self) -> bool {
        self.fraction < 1.0 || self.start_solid
    }

    /// `Collision_CombineTraces`: merge `other`, a trace of the same move
    /// through something else, into this one. The nearer hit wins; the
    /// solid starts add up. Returns true when `other` became the hit (to
    /// note what was hit); a solid start counts while nothing was hit (the
    /// fraction is 1), even when the trace already started in something.
    pub fn combine(&mut self, other: &Trace) -> bool {
        let mut took = false;
        self.all_solid |= other.all_solid;
        if other.start_solid {
            // As DarkPlaces: while nothing was hit, the last thing the
            // trace starts in is what it hit, even after the world.
            took = self.fraction == 1.0;
            self.start_solid = true;
        }
        if other.fraction < self.fraction {
            *self = Trace { start_solid: self.start_solid, all_solid: self.all_solid, ..*other };
            took = true;
        }
        took
    }
}

/// DarkPlaces' contents bits (`SUPERCONTENTS_*`, QuakeC's `DPCONTENTS_*`),
/// which the server's traces and masks use instead of the map's own.
pub mod supercontents {
    pub const SOLID: i32 = 0x1;
    pub const WATER: i32 = 0x2;
    pub const SLIME: i32 = 0x4;
    pub const LAVA: i32 = 0x8;
    pub const SKY: i32 = 0x10;
    pub const BODY: i32 = 0x20;
    pub const CORPSE: i32 = 0x40;
    pub const NODROP: i32 = 0x80;
    pub const PLAYERCLIP: i32 = 0x100;
    pub const MONSTERCLIP: i32 = 0x200;
    pub const DONOTENTER: i32 = 0x400;
    pub const BOTCLIP: i32 = 0x800;
    pub const OPAQUE: i32 = 0x1000;

    /// The map's (Quake 3's) contents bits as DarkPlaces' ones
    /// (`Mod_Q3BSP_SuperContentsFromNativeContents`): anything not
    /// translucent is also opaque.
    pub fn from_map(n: i32) -> i32 {
        const PAIRS: [(u32, i32); 11] = [
            (0x1, SOLID),
            (0x20, WATER),
            (0x10, SLIME),
            (0x8, LAVA),
            (0x0200_0000, BODY),
            (0x0400_0000, CORPSE),
            (0x8000_0000, NODROP),
            (0x10000, PLAYERCLIP),
            (0x20000, MONSTERCLIP),
            (0x0020_0000, DONOTENTER),
            (0x0040_0000, BOTCLIP),
        ];
        let n = n as u32;
        let s = PAIRS.iter().filter(|(map, _)| n & map != 0).fold(0, |s, (_, dp)| s | dp);
        if n & 0x2000_0000 == 0 { s | OPAQUE } else { s }
    }
}

/// Depth of a curved surface's triangle hull behind its face, in units.
/// With no depth, a point trace (zero-size box, as for shots and
/// particles) enters and leaves the hull at the same fraction and goes
/// through; four collision epsilons keep the two apart. The face itself
/// stays in place, so boxes land exactly as before.
const TRIANGLE_DEPTH: f32 = 4.0 * EPSILON;

/// A thin hull around one triangle of a curved surface: its plane, the same
/// plane [`TRIANGLE_DEPTH`] behind it, a plane through each edge, and its
/// bounding box as bevels so that boxes do not catch on the sharp edges.
fn triangle_hull(p: [[f32; 3]; 3], contents: i32) -> Option<Hull> {
    let normal = normalize(cross(sub(p[1], p[0]), sub(p[2], p[0])))?;
    let d = dot(normal, p[0]);
    let mut planes = vec![(normal, d), (normal.map(|x| -x), -(d - TRIANGLE_DEPTH))];
    for i in 0..3 {
        let (a, b) = (p[i], p[(i + 1) % 3]);
        let edge = normalize(cross(sub(b, a), normal))?;
        planes.push((edge, dot(edge, a)));
    }
    // The bounding box covers the face and the back face.
    let back = normal.map(|x| -x * TRIANGLE_DEPTH);
    let corner = |i: usize, f: fn(f32, f32) -> f32| f(f(p[0][i], p[1][i]), p[2][i]);
    let mins: [f32; 3] = std::array::from_fn(|i| corner(i, f32::min) + back[i].min(0.0));
    let maxs: [f32; 3] = std::array::from_fn(|i| corner(i, f32::max) + back[i].max(0.0));
    for axis in 0..3 {
        let mut n = [0.0; 3];
        n[axis] = 1.0;
        planes.push((n, maxs[axis]));
        n[axis] = -1.0;
        planes.push((n, -mins[axis]));
    }
    Some(Hull { planes, mins, maxs, contents, flags: Vec::new() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bsp::CONTENTS_SOLID;

    /// The solid box `mins..maxs` as a brush hull.
    fn block(mins: [f32; 3], maxs: [f32; 3], contents: i32) -> Hull {
        let mut c = Collision::default();
        c.add_box(mins, maxs, contents);
        c.hulls.pop().unwrap()
    }

    const PLAYER: ([f32; 3], [f32; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 45.0]);

    #[test]
    fn a_box_can_shrink_to_a_corpse() {
        let mut c = Collision::default();
        let i = c.add_box([-16.0, -16.0, -24.0], [16.0, 16.0, 45.0], CONTENTS_SOLID);
        let over = |c: &Collision| c.trace([-64.0, 0.0, 20.0], [64.0, 0.0, 20.0], [0.0; 3], [0.0; 3], CONTENTS_SOLID).fraction;
        assert!(over(&c) < 1.0);
        c.set_box(i, [-16.0, -16.0, -24.0], [16.0, 16.0, 5.0]);
        assert_eq!(over(&c), 1.0);
        assert_eq!(c.point_contents([0.0, 0.0, 0.0]), CONTENTS_SOLID);
    }

    #[test]
    fn a_falling_box_stops_just_above_the_floor_and_reports_its_normal() {
        let world = Collision { hulls: vec![block([-512.0, -512.0, -16.0], [512.0, 512.0, 0.0], CONTENTS_SOLID)], ..Default::default() };
        let t = world.trace([0.0, 0.0, 100.0], [0.0, 0.0, -100.0], PLAYER.0, PLAYER.1, CONTENTS_SOLID);
        assert!((t.end[2] - 24.03125).abs() < 0.01, "stopped at {:?}", t.end);
        assert_eq!(t.normal, [0.0, 0.0, 1.0]);
        assert!(!t.start_solid);
        // Not solid for this mask: nothing is hit.
        let clip = Collision { hulls: vec![block([-512.0, -512.0, -16.0], [512.0, 512.0, 0.0], CONTENTS_PLAYERCLIP)], ..Default::default() };
        assert_eq!(clip.trace([0.0, 0.0, 100.0], [0.0, 0.0, -100.0], PLAYER.0, PLAYER.1, CONTENTS_SOLID).fraction, 1.0);
    }

    #[test]
    fn a_box_inside_a_wall_is_start_solid_and_can_leave_it() {
        let world = Collision { hulls: vec![block([-64.0, -64.0, -64.0], [64.0, 64.0, 64.0], CONTENTS_SOLID)], ..Default::default() };
        // In place: only started inside, as DarkPlaces (fraction 1).
        let stuck = world.trace([0.0; 3], [0.0; 3], [-1.0; 3], [1.0; 3], CONTENTS_SOLID);
        assert!(stuck.start_solid && !stuck.all_solid && stuck.fraction == 1.0);
        // Moving and staying inside: all solid.
        let inside = world.trace([0.0; 3], [10.0, 0.0, 0.0], [-1.0; 3], [1.0; 3], CONTENTS_SOLID);
        assert!(inside.start_solid && inside.all_solid && inside.fraction == 0.0);
        let out = world.trace([0.0; 3], [200.0, 0.0, 0.0], [-1.0; 3], [1.0; 3], CONTENTS_SOLID);
        assert!(out.start_solid && !out.all_solid && out.fraction == 1.0);
    }

    /// A box exactly on a floor, or moving away from it, is not inside it
    /// (DarkPlaces): maps place waypoints so, and Rexuiz deletes the
    /// waypoints it finds stuck.
    #[test]
    fn a_box_touching_a_floor_is_not_inside_it() {
        let world = Collision { hulls: vec![block([-512.0, -512.0, -16.0], [512.0, 512.0, 0.0], CONTENTS_SOLID)], ..Default::default() };
        let resting = world.trace([0.0, 0.0, 24.0], [0.0, 0.0, 24.0], PLAYER.0, PLAYER.1, CONTENTS_SOLID);
        assert!(!resting.start_solid && resting.fraction == 1.0);
        let leaving = world.trace([0.0, 0.0, 24.0], [0.0, 0.0, 40.0], PLAYER.0, PLAYER.1, CONTENTS_SOLID);
        assert!(!leaving.start_solid && leaving.fraction == 1.0);
        let sunk = world.trace([0.0, 0.0, 23.0], [0.0, 0.0, 23.0], PLAYER.0, PLAYER.1, CONTENTS_SOLID);
        assert!(sunk.start_solid);
    }

    /// `Collision_CombineTraces`: with nothing hit, something else the
    /// trace starts in becomes the hit, even after the world.
    #[test]
    fn a_later_solid_start_becomes_the_hit() {
        let mut world = Trace::miss([0.0; 3]);
        world.start_solid = true;
        let mut other = Trace::miss([0.0; 3]);
        other.start_solid = true;
        assert!(world.combine(&other));
        assert!(world.start_solid && world.fraction == 1.0);
    }

    #[test]
    fn point_contents_and_touches_see_non_solid_brushes() {
        let world = Collision {
            hulls: vec![
                block([0.0; 3], [100.0; 3], CONTENTS_WATER),
                block([50.0, 0.0, 0.0], [60.0, 100.0, 100.0], CONTENTS_SOLID),
            ],
            ..Default::default()
        };
        assert_eq!(world.point_contents([10.0; 3]), CONTENTS_WATER);
        assert_eq!(world.point_contents([55.0, 10.0, 10.0]), CONTENTS_WATER | CONTENTS_SOLID);
        assert_eq!(world.point_contents([-10.0; 3]), 0);
        assert!(world.touches([-10.0, 50.0, 50.0], [-16.0; 3], [16.0; 3]));
        assert!(!world.touches([-20.0, 50.0, 50.0], [-16.0; 3], [16.0; 3]));
        // Water does not stop a trace for solid things.
        assert_eq!(world.trace([10.0; 3], [40.0, 10.0, 10.0], [-1.0; 3], [1.0; 3], CONTENTS_SOLID).fraction, 1.0);
    }

    #[test]
    fn a_box_lands_on_a_sloped_triangle() {
        // A ramp rising along +X, its triangle wide enough for the box.
        let ramp = triangle_hull([[-200.0, -200.0, -100.0], [200.0, -200.0, 100.0], [0.0, 400.0, 0.0]], CONTENTS_SOLID)
            .unwrap();
        let world = Collision { hulls: vec![ramp], ..Default::default() };
        let t = world.trace([0.0, 0.0, 200.0], [0.0, 0.0, -200.0], [-1.0; 3], [1.0; 3], CONTENTS_SOLID);
        assert!(t.fraction < 1.0 && t.normal[2] > 0.8 && t.normal[0] < 0.0, "{t:?}");
        // Under the ramp's edge, nothing is hit.
        let miss = world.trace([0.0, -300.0, 200.0], [0.0, -300.0, -200.0], [-1.0; 3], [1.0; 3], CONTENTS_SOLID);
        assert_eq!(miss.fraction, 1.0);
    }

    #[test]
    fn traces_find_the_same_hits_as_clipping_every_hull() {
        // The same scattered blocks, once in the tree and once as boxes
        // (always tested, one by one).
        let mut seed = 12345u32;
        let mut next = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };
        let mut tree = Collision::default();
        let mut linear = Collision::default();
        for _ in 0..500 {
            let at: [f32; 3] = std::array::from_fn(|_| next() * 2000.0 - 1000.0);
            let size: [f32; 3] = std::array::from_fn(|_| 4.0 + next() * 60.0);
            let maxs = std::array::from_fn(|i| at[i] + size[i]);
            let contents = if next() < 0.2 { CONTENTS_WATER } else { CONTENTS_SOLID };
            tree.hulls.push(block(at, maxs, contents));
            linear.add_box(at, maxs, contents);
        }
        // Every hull clipped, in map order, nothing skipped.
        let every = |c: &Collision, start: [f32; 3], end: [f32; 3], mins: [f32; 3], maxs: [f32; 3]| {
            let mut result = Trace { fraction: 1.0, end, normal: [0.0; 3], start_solid: false, all_solid: false, surface_flags: 0, contents: 0 };
            for hull in c.hulls.iter().filter(|h| h.contents & CONTENTS_SOLID != 0) {
                if clip_hull(hull, start, end, mins, maxs, &mut result) {
                    return result;
                }
            }
            if result.fraction < 1.0 {
                result.end = std::array::from_fn(|i| start[i] + (end[i] - start[i]) * result.fraction);
            }
            result
        };
        for k in 0..3000 {
            let start: [f32; 3] = std::array::from_fn(|_| next() * 2400.0 - 1200.0);
            let mut end: [f32; 3] = std::array::from_fn(|_| next() * 2400.0 - 1200.0);
            // Moves along an axis, very short ones, none at all, and
            // ones grazing a block's face.
            match k % 5 {
                1 => end = [start[0], start[1], end[2]],
                2 => end = std::array::from_fn(|i| start[i] + (end[i] - start[i]) * 1e-4),
                3 => end = start,
                4 => end = [end[0], start[1], start[2]],
                _ => {}
            }
            let half = if k % 2 == 0 { 0.0 } else { next() * 16.0 };
            let (mins, maxs) = ([-half; 3], [half; 3]);
            let expected = every(&tree, start, end, mins, maxs);
            assert_eq!(tree.trace(start, end, mins, maxs, CONTENTS_SOLID), expected, "{start:?} {end:?} {half}");
            assert_eq!(linear.trace(start, end, mins, maxs, CONTENTS_SOLID), expected);
            assert_eq!(tree.point_contents(start), linear.point_contents(start));
        }
    }

    #[test]
    fn a_point_trace_stops_on_a_flat_curved_floor() {
        // A floor triangle of a patch at z = 160: shots and particles are
        // points and must not go through it.
        let floor = triangle_hull([[-200.0, -200.0, 160.0], [200.0, -200.0, 160.0], [0.0, 400.0, 160.0]], CONTENTS_SOLID)
            .unwrap();
        let world = Collision { hulls: vec![floor], ..Default::default() };
        let t = world.trace([0.0, 0.0, 190.0], [0.0, 0.0, -1000.0], [0.0; 3], [0.0; 3], CONTENTS_SOLID);
        assert!(t.fraction < 1.0, "{t:?}");
        assert!((t.end[2] - 160.0).abs() <= EPSILON + 1e-3, "{t:?}");
        assert_eq!(t.normal, [0.0, 0.0, 1.0]);
        // Fast, from far above: still stopped.
        let t = world.trace([0.0, 0.0, 5000.0], [0.0, 0.0, -5000.0], [0.0; 3], [0.0; 3], CONTENTS_SOLID);
        assert!((t.end[2] - 160.0).abs() <= 0.1, "{t:?}");
        // A box still lands exactly on the face.
        let t = world.trace([0.0, 0.0, 300.0], [0.0, 0.0, 0.0], [-16.0, -16.0, -24.0], [16.0, 16.0, 45.0], CONTENTS_SOLID);
        assert!((t.end[2] - 184.0).abs() <= EPSILON + 1e-3, "{t:?}");
        // From below, a point stops on the back face.
        let t = world.trace([0.0, 0.0, 100.0], [0.0, 0.0, 200.0], [0.0; 3], [0.0; 3], CONTENTS_SOLID);
        assert!(t.fraction < 1.0 && t.normal == [0.0, 0.0, -1.0], "{t:?}");
    }

    #[test]
    fn a_trace_reports_the_surface_flags_of_the_side_it_hits() {
        // A block whose top is slick and whose other sides are plain.
        let mut block = block([-64.0, -64.0, -64.0], [64.0, 64.0, 0.0], CONTENTS_SOLID);
        block.flags = block.planes.iter().map(|&(n, _)| if n == [0.0, 0.0, 1.0] { SURF_SLICK } else { 0 }).collect();
        let world = Collision { hulls: vec![block], ..Default::default() };
        let t = world.trace([0.0, 0.0, 100.0], [0.0, 0.0, -100.0], [0.0; 3], [0.0; 3], CONTENTS_SOLID);
        assert_eq!((t.normal, t.surface_flags, t.contents), ([0.0, 0.0, 1.0], SURF_SLICK, CONTENTS_SOLID));
        let t = world.trace([200.0, 0.0, -10.0], [0.0, 0.0, -10.0], [0.0; 3], [0.0; 3], CONTENTS_SOLID);
        assert_eq!((t.normal, t.surface_flags), ([1.0, 0.0, 0.0], 0));
        // A miss has none.
        let t = world.trace([200.0, 0.0, 100.0], [300.0, 0.0, 100.0], [0.0; 3], [0.0; 3], CONTENTS_SOLID);
        assert_eq!((t.surface_flags, t.contents), (0, 0));
    }

    #[test]
    fn the_rotation_axes_follow_quake_angles() {
        let close = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-5);
        // Yaw 90: forward is +y, left is -x.
        let r = rotation([0.0, 90.0, 0.0]);
        assert!(close(r[0], [0.0, 1.0, 0.0]) && close(r[1], [-1.0, 0.0, 0.0]) && close(r[2], [0.0, 0.0, 1.0]));
        // Pitch 90 looks down, as `makevectors`.
        assert!(close(rotation([90.0, 0.0, 0.0])[0], [0.0, 0.0, -1.0]));
    }

    #[test]
    fn a_placed_model_is_traced_where_it_stands() {
        let mut door = Collision::default();
        door.add_box([0.0, -32.0, 0.0], [8.0, 32.0, 64.0], CONTENTS_SOLID);
        // Moved 100 forward, a shot along x stops at its face.
        let t = door.trace_placed([100.0, 0.0, 0.0], [0.0; 3], [0.0, 0.0, 32.0], [200.0, 0.0, 32.0], [0.0; 3], [0.0; 3], |c| c & CONTENTS_SOLID != 0);
        assert!((t.end[0] - 100.0).abs() < 0.1 && t.normal == [-1.0, 0.0, 0.0], "{t:?}");
        // Turned 90 degrees, it spans x and is hit along y.
        let t = door.trace_placed([0.0; 3], [0.0, 90.0, 0.0], [0.0, -100.0, 32.0], [0.0, 100.0, 32.0], [0.0; 3], [0.0; 3], |_| true);
        assert!(t.fraction < 1.0 && (t.normal[1] + 1.0).abs() < 1e-5, "{t:?}");
    }

    #[test]
    fn boxes_and_combined_traces_keep_the_nearest_hit() {
        let far = trace_box([100.0, -16.0, -16.0], [132.0, 16.0, 16.0], CONTENTS_BODY, [0.0; 3], [200.0, 0.0, 0.0], [0.0; 3], [0.0; 3]);
        let near = trace_box([50.0, -16.0, -16.0], [60.0, 16.0, 16.0], CONTENTS_BODY, [0.0; 3], [200.0, 0.0, 0.0], [0.0; 3], [0.0; 3]);
        assert!((far.end[0] - 100.0).abs() < 0.1 && far.contents == CONTENTS_BODY);
        let mut t = Trace::miss([200.0, 0.0, 0.0]);
        assert!(t.combine(&far) && t.combine(&near) && !t.combine(&far));
        assert!((t.end[0] - 50.0).abs() < 0.1);
        assert_eq!(supercontents::from_map(CONTENTS_BODY), supercontents::BODY | supercontents::OPAQUE);
    }
}
