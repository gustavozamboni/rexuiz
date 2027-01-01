//! Quake 3 BSP (IBSP version 46), the map format used by every Rexuiz map.
//!
//! Units are Quake units, Z up. Lump layouts follow the format written by
//! q3map2. Parsing never panics on bad input: out-of-range records are
//! reported as errors or skipped and counted by [`World::build`].

use anyhow::{bail, ensure, Result};

const LUMP_COUNT: usize = 17;
const ENTITIES: usize = 0;
const SHADERS: usize = 1;
const PLANES: usize = 2;
const NODES: usize = 3;
const LEAFS: usize = 4;
const LEAF_FACES: usize = 5;
const MODELS: usize = 7;
const BRUSHES: usize = 8;
const BRUSH_SIDES: usize = 9;
const VERTICES: usize = 10;
const MESH_VERTS: usize = 11;
const FACES: usize = 13;
const LIGHTMAPS: usize = 14;
const LIGHT_GRID: usize = 15;
const VISDATA: usize = 16;

/// Side of an internal lightmap stored in the BSP. External lightmaps
/// (`maps/<name>/lm_NNNN.jpg`) have their own size and replace the lump.
pub const INTERNAL_LIGHTMAP_SIZE: usize = 128;

#[derive(Debug, Clone)]
pub struct Shader {
    /// Shader or texture name without extension, such as `textures/x/wall`.
    pub name: String,
    pub surface_flags: i32,
    pub contents: i32,
}

#[derive(Debug, Clone, Copy)]
pub struct Plane {
    pub normal: [f32; 3],
    pub dist: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct Node {
    pub plane: i32,
    /// A negative child `c` is the leaf `-(c + 1)`.
    pub children: [i32; 2],
    pub mins: [i32; 3],
    pub maxs: [i32; 3],
}

#[derive(Debug, Clone, Copy)]
pub struct Leaf {
    /// Visibility cluster, or -1 for a leaf outside the map.
    pub cluster: i32,
    pub area: i32,
    pub mins: [i32; 3],
    pub maxs: [i32; 3],
    pub first_leaf_face: i32,
    pub leaf_face_count: i32,
}

#[derive(Debug, Clone, Copy)]
pub struct Model {
    pub mins: [f32; 3],
    pub maxs: [f32; 3],
    pub first_face: i32,
    pub face_count: i32,
    pub first_brush: i32,
    pub brush_count: i32,
}

/// A convex volume bounded by planes, used for collision.
#[derive(Debug, Clone, Copy)]
pub struct Brush {
    pub first_side: i32,
    pub side_count: i32,
    pub shader: i32,
}

/// `CONTENTS_SOLID` in a shader's contents: walls that stop movement.
pub const CONTENTS_SOLID: i32 = 1;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    pub texcoord: [f32; 2],
    pub lightmap_coord: [f32; 2],
    pub normal: [f32; 3],
    pub color: [u8; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaceKind {
    Polygon,
    Patch,
    Mesh,
    Billboard,
    Unknown(i32),
}

#[derive(Debug, Clone, Copy)]
pub struct Face {
    pub shader: i32,
    pub kind: FaceKind,
    pub first_vertex: i32,
    pub vertex_count: i32,
    pub first_mesh_vert: i32,
    pub mesh_vert_count: i32,
    /// Lightmap index, or a negative value for vertex lighting.
    pub lightmap: i32,
    pub normal: [f32; 3],
    /// Control grid width and height for patches.
    pub patch_size: [i32; 2],
}

/// Cluster-to-cluster visibility. Bit `b` of row `a` is set when cluster `b`
/// may be seen from cluster `a`.
#[derive(Debug, Clone, Default)]
pub struct Visibility {
    pub cluster_count: usize,
    pub bytes_per_cluster: usize,
    pub bits: Vec<u8>,
}

impl Visibility {
    /// A map without visibility data shows every cluster.
    pub fn can_see(&self, from: i32, to: i32) -> bool {
        if self.bits.is_empty() || from < 0 {
            return true;
        }
        let (from, to) = (from as usize, to as usize);
        self.bits
            .get(from * self.bytes_per_cluster + to / 8)
            .is_none_or(|b| b & (1 << (to % 8)) != 0)
    }
}

/// A decoded map. Lump contents are kept as decoded records.
#[derive(Debug, Clone, Default)]
pub struct Bsp {
    pub entities: String,
    pub shaders: Vec<Shader>,
    pub planes: Vec<Plane>,
    pub nodes: Vec<Node>,
    pub leafs: Vec<Leaf>,
    pub leaf_faces: Vec<i32>,
    pub models: Vec<Model>,
    pub brushes: Vec<Brush>,
    /// Plane index of each brush side.
    pub brush_sides: Vec<i32>,
    /// Shader index of each brush side, for its surface flags.
    pub brush_side_shaders: Vec<i32>,
    pub vertices: Vec<Vertex>,
    pub mesh_verts: Vec<i32>,
    pub faces: Vec<Face>,
    /// Internal 128x128 RGB lightmaps. Empty when lightmaps are external.
    pub lightmaps: Vec<Vec<u8>>,
    pub visibility: Visibility,
    /// Light grid cells: ambient RGB, directed RGB, direction (longitude,
    /// latitude). See [`Bsp::light_at`].
    pub light_grid: Vec<[u8; 8]>,
}

/// Lighting sampled from the light grid. Colors are 0..1 before overbright.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridLight {
    pub ambient: [f32; 3],
    pub directed: [f32; 3],
    /// Unit vector toward the light.
    pub direction: [f32; 3],
}

/// Default light grid spacing; a worldspawn `gridsize` key overrides it.
pub const DEFAULT_GRID_SIZE: [f32; 3] = [64.0, 64.0, 128.0];

fn f32_at(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

fn i32_at(b: &[u8], o: usize) -> i32 {
    i32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

fn vec3_at(b: &[u8], o: usize) -> [f32; 3] {
    [f32_at(b, o), f32_at(b, o + 4), f32_at(b, o + 8)]
}

fn ivec3_at(b: &[u8], o: usize) -> [i32; 3] {
    [i32_at(b, o), i32_at(b, o + 4), i32_at(b, o + 8)]
}

/// Decode fixed-size records. A lump whose size is not a multiple of the
/// record size is rejected rather than truncated.
fn records<T>(lump: &[u8], size: usize, name: &str, decode: impl Fn(&[u8]) -> T) -> Result<Vec<T>> {
    ensure!(lump.len() % size == 0, "{name} lump size {} is not a multiple of {size}", lump.len());
    Ok(lump.chunks_exact(size).map(decode).collect())
}

fn c_string(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).into_owned()
}

impl Bsp {
    pub fn parse(data: &[u8]) -> Result<Self> {
        ensure!(data.len() >= 8 + LUMP_COUNT * 8, "file too short for a BSP header");
        if &data[..4] != b"IBSP" {
            bail!("not an IBSP file");
        }
        let version = i32_at(data, 4);
        ensure!(version == 46, "unsupported IBSP version {version}, expected 46");

        let mut lumps = [&data[0..0]; LUMP_COUNT];
        for (i, lump) in lumps.iter_mut().enumerate() {
            let offset = i32_at(data, 8 + i * 8);
            let length = i32_at(data, 12 + i * 8);
            ensure!(offset >= 0 && length >= 0, "lump {i} has a negative range");
            let (offset, length) = (offset as usize, length as usize);
            *lump = data
                .get(offset..offset.saturating_add(length))
                .ok_or_else(|| anyhow::anyhow!("lump {i} is outside the file"))?;
        }

        let entities = c_string(lumps[ENTITIES]);
        let shaders = records(lumps[SHADERS], 72, "shader", |r| Shader {
            name: c_string(&r[..64]),
            surface_flags: i32_at(r, 64),
            contents: i32_at(r, 68),
        })?;
        let planes = records(lumps[PLANES], 16, "plane", |r| Plane { normal: vec3_at(r, 0), dist: f32_at(r, 12) })?;
        let nodes = records(lumps[NODES], 36, "node", |r| Node {
            plane: i32_at(r, 0),
            children: [i32_at(r, 4), i32_at(r, 8)],
            mins: ivec3_at(r, 12),
            maxs: ivec3_at(r, 24),
        })?;
        let leafs = records(lumps[LEAFS], 48, "leaf", |r| Leaf {
            cluster: i32_at(r, 0),
            area: i32_at(r, 4),
            mins: ivec3_at(r, 8),
            maxs: ivec3_at(r, 20),
            first_leaf_face: i32_at(r, 32),
            leaf_face_count: i32_at(r, 36),
        })?;
        let leaf_faces = records(lumps[LEAF_FACES], 4, "leaf face", |r| i32_at(r, 0))?;
        let models = records(lumps[MODELS], 40, "model", |r| Model {
            mins: vec3_at(r, 0),
            maxs: vec3_at(r, 12),
            first_face: i32_at(r, 24),
            face_count: i32_at(r, 28),
            first_brush: i32_at(r, 32),
            brush_count: i32_at(r, 36),
        })?;
        let brushes = records(lumps[BRUSHES], 12, "brush", |r| Brush {
            first_side: i32_at(r, 0),
            side_count: i32_at(r, 4),
            shader: i32_at(r, 8),
        })?;
        let brush_sides = records(lumps[BRUSH_SIDES], 8, "brush side", |r| i32_at(r, 0))?;
        let brush_side_shaders = records(lumps[BRUSH_SIDES], 8, "brush side", |r| i32_at(r, 4))?;
        let vertices = records(lumps[VERTICES], 44, "vertex", |r| Vertex {
            position: vec3_at(r, 0),
            texcoord: [f32_at(r, 12), f32_at(r, 16)],
            lightmap_coord: [f32_at(r, 20), f32_at(r, 24)],
            normal: vec3_at(r, 28),
            color: [r[40], r[41], r[42], r[43]],
        })?;
        let mesh_verts = records(lumps[MESH_VERTS], 4, "mesh vertex", |r| i32_at(r, 0))?;
        let faces = records(lumps[FACES], 104, "face", |r| Face {
            shader: i32_at(r, 0),
            kind: match i32_at(r, 8) {
                1 => FaceKind::Polygon,
                2 => FaceKind::Patch,
                3 => FaceKind::Mesh,
                4 => FaceKind::Billboard,
                k => FaceKind::Unknown(k),
            },
            first_vertex: i32_at(r, 12),
            vertex_count: i32_at(r, 16),
            first_mesh_vert: i32_at(r, 20),
            mesh_vert_count: i32_at(r, 24),
            lightmap: i32_at(r, 28),
            normal: vec3_at(r, 84),
            patch_size: [i32_at(r, 96), i32_at(r, 100)],
        })?;
        let lightmap_bytes = INTERNAL_LIGHTMAP_SIZE * INTERNAL_LIGHTMAP_SIZE * 3;
        let lightmaps = records(lumps[LIGHTMAPS], lightmap_bytes, "lightmap", <[u8]>::to_vec)?;

        let light_grid = records(lumps[LIGHT_GRID], 8, "light grid", |r| <[u8; 8]>::try_from(r).unwrap())?;
        let vis = lumps[VISDATA];
        let visibility = if vis.len() >= 8 {
            let (count, row) = (i32_at(vis, 0), i32_at(vis, 4));
            ensure!(count >= 0 && row >= 0, "negative visibility dimensions");
            let (count, row) = (count as usize, row as usize);
            let bits = vis.get(8..8 + count * row).ok_or_else(|| anyhow::anyhow!("truncated visibility data"))?;
            Visibility { cluster_count: count, bytes_per_cluster: row, bits: bits.to_vec() }
        } else {
            Visibility::default()
        };

        Ok(Self {
            entities,
            shaders,
            planes,
            nodes,
            leafs,
            leaf_faces,
            models,
            brushes,
            brush_sides,
            brush_side_shaders,
            vertices,
            mesh_verts,
            faces,
            lightmaps,
            visibility,
            light_grid,
        })
    }

    /// Sample the light grid at the nearest cell, as the Quake 3 renderers
    /// do for models. The grid covers the world model's bounds, aligned on
    /// multiples of `grid_size`. Returns `None` without grid data.
    pub fn light_at(&self, point: [f32; 3], grid_size: [f32; 3]) -> Option<GridLight> {
        let world = self.models.first()?;
        let mut cell = [0usize; 3];
        let mut bounds = [0usize; 3];
        for i in 0..3 {
            let size = grid_size[i];
            if size <= 0.0 {
                return None;
            }
            let origin = size * (world.mins[i] / size).ceil();
            let max = size * (world.maxs[i] / size).floor();
            bounds[i] = ((max - origin) / size).max(0.0) as usize + 1;
            cell[i] = (((point[i] - origin) / size).round().max(0.0) as usize).min(bounds[i] - 1);
        }
        let index = cell[0] + cell[1] * bounds[0] + cell[2] * bounds[0] * bounds[1];
        let c = self.light_grid.get(index)?;
        let color = |o: usize| std::array::from_fn(|k| f32::from(c[o + k]) / 255.0);
        Some(GridLight {
            ambient: color(0),
            directed: color(3),
            direction: crate::md3::decode_normal(c[7], c[6]),
        })
    }

    /// Faces to draw from a camera in `cluster`: faces of world leafs that
    /// the cluster can see and that `keep_leaf` accepts (for example a
    /// frustum test on the leaf bounds), plus every face of the other models
    /// (doors, platforms), which are not stored in leafs. A camera outside
    /// the map (cluster -1) or a map without visibility data skips the
    /// cluster test.
    pub fn visible_faces(&self, cluster: i32, keep_leaf: impl Fn(&Leaf) -> bool) -> Vec<bool> {
        let any_cluster = cluster < 0 || self.visibility.bits.is_empty();
        let mut visible = vec![false; self.faces.len()];
        for leaf in &self.leafs {
            let seen = any_cluster || (leaf.cluster >= 0 && self.visibility.can_see(cluster, leaf.cluster));
            if !seen || !keep_leaf(leaf) {
                continue;
            }
            let (Ok(first), Ok(n)) = (usize::try_from(leaf.first_leaf_face), usize::try_from(leaf.leaf_face_count)) else {
                continue;
            };
            for &face in self.leaf_faces.get(first..first + n).unwrap_or(&[]) {
                if let Some(v) = usize::try_from(face).ok().and_then(|f| visible.get_mut(f)) {
                    *v = true;
                }
            }
        }
        for model in self.models.iter().skip(1) {
            let (Ok(first), Ok(n)) = (usize::try_from(model.first_face), usize::try_from(model.face_count)) else {
                continue;
            };
            for v in visible.iter_mut().skip(first).take(n) {
                *v = true;
            }
        }
        visible
    }

    /// Visibility cluster of the leaf containing `point`.
    pub fn cluster_at(&self, point: [f32; 3]) -> i32 {
        self.leafs.get(self.leaf_at(point)).map_or(-1, |l| l.cluster)
    }

    /// Index of the leaf containing `point`. Returns 0 for a map without nodes.
    pub fn leaf_at(&self, point: [f32; 3]) -> usize {
        let mut index = 0i32;
        let mut guard = self.nodes.len() + 1;
        while index >= 0 && guard > 0 {
            guard -= 1;
            let Some(node) = self.nodes.get(index as usize) else { return 0 };
            let Some(plane) = self.planes.get(node.plane as usize) else { return 0 };
            let d = plane.normal[0] * point[0] + plane.normal[1] * point[1] + plane.normal[2] * point[2] - plane.dist;
            index = node.children[usize::from(d < 0.0)];
        }
        if index < 0 { (-(index + 1)) as usize } else { 0 }
    }

    /// The node or leaf the tree starts from: node 0, or leaf 0 for a map
    /// without nodes. Children use the same numbering.
    fn root(&self) -> i32 {
        if self.nodes.is_empty() { -1 } else { 0 }
    }

    /// `PlaneDiff`: how far `p` is in front of node `index`'s plane, or
    /// `None` for a leaf or a broken node.
    fn node_plane(&self, index: i32) -> Option<(&Node, &Plane)> {
        let node = self.nodes.get(usize::try_from(index).ok()?)?;
        Some((node, self.planes.get(usize::try_from(node.plane).ok()?)?))
    }

    /// The cluster of the leaf a negative child names, -1 if unknown.
    fn leaf_cluster(&self, child: i32) -> i32 {
        usize::try_from(-(child + 1)).ok().and_then(|l| self.leafs.get(l)).map_or(-1, |l| l.cluster)
    }

    /// `Mod_Q1BSP_FatPVS`: the clusters seen from any leaf within `radius`
    /// units of `org`, one bit each (`bytes_per_cluster` bytes), OR-ed
    /// into `pvs`, which is cleared first unless `merge`. A map without
    /// visibility data, or an `org` outside every cluster, sees all: every
    /// bit is set. Returns false for a map without visibility data (no
    /// bits at all), when the caller skips PVS culling.
    pub fn fat_pvs(&self, org: [f32; 3], radius: f32, pvs: &mut Vec<u8>, merge: bool) -> bool {
        let v = &self.visibility;
        if v.bits.is_empty() || v.bytes_per_cluster == 0 {
            pvs.clear();
            return false;
        }
        pvs.resize(v.bytes_per_cluster, 0);
        if self.cluster_at(org) < 0 {
            pvs.fill(0xFF);
            return true;
        }
        if !merge {
            pvs.fill(0);
        }
        let mut stack = vec![self.root()];
        while let Some(mut index) = stack.pop() {
            while let Some((node, plane)) = self.node_plane(index) {
                let d = dot(plane.normal, org) - plane.dist;
                index = if d > radius {
                    node.children[0]
                } else if d < -radius {
                    node.children[1]
                } else {
                    stack.push(node.children[0]);
                    node.children[1]
                };
            }
            let cluster = self.leaf_cluster(index);
            if let Ok(c) = usize::try_from(cluster) {
                let row = v.bits.get(c * v.bytes_per_cluster..(c + 1) * v.bytes_per_cluster).unwrap_or(&[]);
                for (b, r) in pvs.iter_mut().zip(row) {
                    *b |= r;
                }
            }
        }
        true
    }

    /// `Mod_Q1BSP_GetPVS`: the clusters seen from `point`'s leaf, one bit
    /// each; `None` outside the map or without visibility data.
    pub fn pvs_at(&self, point: [f32; 3]) -> Option<&[u8]> {
        let v = &self.visibility;
        let c = usize::try_from(self.cluster_at(point)).ok()?;
        v.bits.get(c * v.bytes_per_cluster..(c + 1) * v.bytes_per_cluster)
    }

    /// `Mod_Q1BSP_BoxTouchingPVS`: whether a leaf the box touches is in
    /// `pvs` (1 or 0); 1 without visibility data, -1 for a NaN box. A
    /// leaf outside the map is not seen.
    pub fn box_touching_pvs(&self, pvs: &[u8], mins: [f32; 3], maxs: [f32; 3]) -> i32 {
        if self.visibility.bits.is_empty() {
            return 1;
        }
        match self.box_clusters(mins, maxs) {
            None => -1,
            Some(clusters) => i32::from(clusters.iter().any(|&c| usize::try_from(c).ok().and_then(|c| pvs.get(c >> 3)).is_some_and(|b| b & (1 << (c & 7)) != 0))),
        }
    }

    /// `Mod_Q1BSP_FindBoxClusters`: the cluster of every leaf the box
    /// touches (-1 for a leaf outside the map), or `None` for a map
    /// without visibility data. A NaN box touches nothing that can be
    /// trusted and also gives `None`.
    pub fn box_clusters(&self, mins: [f32; 3], maxs: [f32; 3]) -> Option<Vec<i32>> {
        if self.visibility.bits.is_empty() {
            return None;
        }
        let mut clusters = Vec::new();
        let mut stack = vec![self.root()];
        while let Some(mut index) = stack.pop() {
            while let Some((node, plane)) = self.node_plane(index) {
                // `BoxOnPlaneSide`: the nearest and farthest corners.
                let (mut near, mut far) = (0.0, 0.0);
                for i in 0..3 {
                    // By the normal's sign, so a NaN box stays NaN.
                    let (lo, hi) = if plane.normal[i] < 0.0 { (maxs[i], mins[i]) } else { (mins[i], maxs[i]) };
                    near += plane.normal[i] * lo;
                    far += plane.normal[i] * hi;
                }
                let sides = u8::from(far >= plane.dist) | (u8::from(near < plane.dist) << 1);
                index = match sides {
                    0 => return None,
                    1 => node.children[0],
                    2 => node.children[1],
                    _ => {
                        if stack.len() < 1024 {
                            stack.push(node.children[0]);
                        }
                        node.children[1]
                    }
                };
            }
            if !clusters.contains(&self.leaf_cluster(index)) {
                clusters.push(self.leaf_cluster(index));
            }
        }
        Some(clusters)
    }

    /// `Mod_Q3BSP_TraceLineOfSight` on the world: whether the segment
    /// stays out of the leafs outside the map (cluster -1), the walls of
    /// the node tree. Detail brushes and curves do not block it
    /// (`mod_q3bsp_tracelineofsight_brushes` 0). A segment that starts
    /// outside the map is blocked too, as in the engine.
    pub fn line_of_sight(&self, start: [f32; 3], end: [f32; 3]) -> bool {
        let p1 = start.map(f64::from);
        let p2 = end.map(f64::from);
        self.sight_check(self.root(), p1, p2, 0) == 0
    }

    /// `Mod_Q3BSP_TraceLineOfSight_RecursiveNodeCheck`: 0 open, 1 solid,
    /// 2 open then solid (blocked).
    fn sight_check(&self, mut index: i32, p1: [f64; 3], p2: [f64; 3], depth: u32) -> u8 {
        while let Some((node, plane)) = self.node_plane(index) {
            let n = plane.normal.map(f64::from);
            let d = f64::from(plane.dist);
            let t1 = n[0] * p1[0] + n[1] * p1[1] + n[2] * p1[2] - d;
            let t2 = n[0] * p2[0] + n[1] * p2[1] + n[2] * p2[2] - d;
            let side = match (t1 < 0.0, t2 < 0.0) {
                (true, true) => {
                    index = node.children[1];
                    continue;
                }
                (false, false) => {
                    index = node.children[0];
                    continue;
                }
                (true, false) => 1,
                (false, true) => 0,
            };
            if depth > 1024 {
                return 0;
            }
            let f = t1 / (t1 - t2);
            let mid = [0, 1, 2].map(|i| p1[i] + f * (p2[i] - p1[i]));
            let ret = self.sight_check(node.children[side], p1, mid, depth + 1);
            if ret != 0 {
                return ret;
            }
            let ret = self.sight_check(node.children[side ^ 1], mid, p2, depth + 1);
            return if ret != 1 { ret } else { 2 };
        }
        u8::from(self.leaf_cluster(index) < 0)
    }
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Triangles that share a shader and a lightmap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Batch {
    pub shader: usize,
    /// Lightmap index, or a negative value for vertex lighting.
    pub lightmap: i32,
    pub first_index: u32,
    pub index_count: u32,
}

/// Renderer-independent triangle geometry for a map.
#[derive(Debug, Clone, Default)]
pub struct World {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub batches: Vec<Batch>,
    /// For each BSP face, the range of `indices` it produced, before batching.
    /// Faces that produced nothing have an empty range.
    pub face_ranges: Vec<std::ops::Range<u32>>,
    /// For each batch, the faces it contains, in index order.
    pub batch_faces: Vec<Vec<u32>>,
    /// Faces skipped because a record pointed outside its lump.
    pub invalid_faces: usize,
}

/// Number of segments along each edge of a 3x3 patch section.
pub const PATCH_TESSELLATION: usize = 8;

fn lerp_vertex(a: &Vertex, b: &Vertex, wa: f32, wb: f32) -> Vertex {
    let mix = |x: f32, y: f32| x * wa + y * wb;
    Vertex {
        position: std::array::from_fn(|i| mix(a.position[i], b.position[i])),
        texcoord: std::array::from_fn(|i| mix(a.texcoord[i], b.texcoord[i])),
        lightmap_coord: std::array::from_fn(|i| mix(a.lightmap_coord[i], b.lightmap_coord[i])),
        normal: std::array::from_fn(|i| mix(a.normal[i], b.normal[i])),
        color: std::array::from_fn(|i| mix(f32::from(a.color[i]), f32::from(b.color[i])).round().clamp(0.0, 255.0) as u8),
    }
}

/// Evaluate a quadratic Bezier curve through three control vertices.
fn bezier(p: [&Vertex; 3], t: f32) -> Vertex {
    let (a, b, c) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
    let ab = lerp_vertex(p[0], p[1], a, b);
    // a + b + c = 1, so blending `ab` (weight a + b) with `c` stays affine.
    let mut v = lerp_vertex(&ab, p[2], 1.0, c);
    let len = v.normal.iter().map(|x| x * x).sum::<f32>().sqrt();
    if len > 0.0 {
        v.normal.iter_mut().for_each(|x| *x /= len);
    }
    v
}

impl Bsp {
    /// Face `face`'s own mesh, as the engine's surface of it
    /// (`msurface_t`): its vertices, and its triangles as indices into
    /// them, three a triangle. Polygons and meshes as the map stores them;
    /// a patch tessellated as the renderer does ([`PATCH_TESSELLATION`];
    /// DarkPlacesRM subdivides by its own tolerance, so a patch's counts
    /// can differ); a flare has none. `None` for a face out of range or
    /// pointing outside its lumps.
    pub fn face_mesh(&self, face: usize) -> Option<(Vec<Vertex>, Vec<u32>)> {
        let f = self.faces.get(face)?;
        let mut world = World::default();
        let mut indices = Vec::new();
        let ok = match f.kind {
            FaceKind::Polygon | FaceKind::Mesh => world.add_mesh(self, f, &mut indices),
            FaceKind::Patch => world.add_patch(self, f, &mut indices),
            FaceKind::Billboard | FaceKind::Unknown(_) => true,
        };
        ok.then_some((world.vertices, indices))
    }
}

impl World {
    /// Build triangles for the faces of every model in the map. Billboards
    /// (flares) are not geometry and are left out.
    pub fn build(bsp: &Bsp) -> Self {
        let mut world = World::default();
        let mut per_face: Vec<Vec<u32>> = Vec::with_capacity(bsp.faces.len());
        for face in &bsp.faces {
            let mut indices = Vec::new();
            let ok = match face.kind {
                FaceKind::Polygon | FaceKind::Mesh => world.add_mesh(bsp, face, &mut indices),
                FaceKind::Patch => world.add_patch(bsp, face, &mut indices),
                FaceKind::Billboard | FaceKind::Unknown(_) => true,
            };
            if !ok {
                world.invalid_faces += 1;
                indices.clear();
            }
            per_face.push(indices);
        }

        // Group faces by shader and lightmap to keep the draw count low.
        let mut order: Vec<usize> = (0..bsp.faces.len()).collect();
        // Inside a batch, keep the BSP leaf order: faces of neighboring
        // leafs are usually visible together, so culled sets stay in long
        // runs that draw in few calls. Faces outside world leafs go last.
        let mut first_leaf = vec![usize::MAX; bsp.faces.len()];
        for (l, leaf) in bsp.leafs.iter().enumerate() {
            let (Ok(first), Ok(n)) = (usize::try_from(leaf.first_leaf_face), usize::try_from(leaf.leaf_face_count)) else {
                continue;
            };
            for &face in bsp.leaf_faces.get(first..first + n).unwrap_or(&[]) {
                if let Some(slot) = usize::try_from(face).ok().and_then(|f| first_leaf.get_mut(f)) {
                    *slot = (*slot).min(l);
                }
            }
        }
        order.sort_by_key(|&i| (bsp.faces[i].shader, bsp.faces[i].lightmap, first_leaf[i], i));
        world.face_ranges = vec![0..0; bsp.faces.len()];
        for i in order {
            let face = &bsp.faces[i];
            if per_face[i].is_empty() || face.shader < 0 {
                continue;
            }
            let start = world.indices.len() as u32;
            world.indices.extend_from_slice(&per_face[i]);
            let end = world.indices.len() as u32;
            world.face_ranges[i] = start..end;
            match world.batches.last_mut() {
                Some(b) if b.shader == face.shader as usize && b.lightmap == face.lightmap => {
                    b.index_count += end - start;
                    world.batch_faces.last_mut().unwrap().push(i as u32);
                }
                _ => {
                    world.batches.push(Batch {
                        shader: face.shader as usize,
                        lightmap: face.lightmap,
                        first_index: start,
                        index_count: end - start,
                    });
                    world.batch_faces.push(vec![i as u32]);
                }
            }
        }
        world
    }

    fn add_mesh(&mut self, bsp: &Bsp, face: &Face, out: &mut Vec<u32>) -> bool {
        let (Ok(first), Ok(count)) = (usize::try_from(face.first_vertex), usize::try_from(face.vertex_count)) else {
            return false;
        };
        let (Ok(mfirst), Ok(mcount)) = (usize::try_from(face.first_mesh_vert), usize::try_from(face.mesh_vert_count))
        else {
            return false;
        };
        let (Some(verts), Some(mesh)) = (bsp.vertices.get(first..first + count), bsp.mesh_verts.get(mfirst..mfirst + mcount))
        else {
            return false;
        };
        if mesh.iter().any(|&m| m < 0 || m as usize >= count) {
            return false;
        }
        let base = self.vertices.len() as u32;
        self.vertices.extend_from_slice(verts);
        out.extend(mesh.iter().map(|&m| base + m as u32));
        true
    }

    fn add_patch(&mut self, bsp: &Bsp, face: &Face, out: &mut Vec<u32>) -> bool {
        let [w, h] = face.patch_size;
        if w < 3 || h < 3 || w % 2 == 0 || h % 2 == 0 || w.saturating_mul(h) != face.vertex_count {
            return false;
        }
        let (w, h) = (w as usize, h as usize);
        let Ok(first) = usize::try_from(face.first_vertex) else { return false };
        let Some(control) = bsp.vertices.get(first..first + w * h) else { return false };

        let n = PATCH_TESSELLATION;
        for py in 0..(h - 1) / 2 {
            for px in 0..(w - 1) / 2 {
                let c = |x: usize, y: usize| &control[(py * 2 + y) * w + px * 2 + x];
                let base = self.vertices.len() as u32;
                for j in 0..=n {
                    let v = j as f32 / n as f32;
                    // Collapse each column to one control point, then the row.
                    let col: [Vertex; 3] = std::array::from_fn(|x| bezier([c(x, 0), c(x, 1), c(x, 2)], v));
                    for i in 0..=n {
                        let u = i as f32 / n as f32;
                        self.vertices.push(bezier([&col[0], &col[1], &col[2]], u));
                    }
                }
                let row = (n + 1) as u32;
                for j in 0..n as u32 {
                    for i in 0..n as u32 {
                        let a = base + j * row + i;
                        out.extend_from_slice(&[a, a + row, a + 1, a + 1, a + row, a + row + 1]);
                    }
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use crate::collision::Collision;
    use super::*;

    fn vertex(x: f32, y: f32, z: f32) -> Vertex {
        Vertex { position: [x, y, z], normal: [0.0, 0.0, 1.0], color: [255; 4], ..Default::default() }
    }

    /// Assemble a BSP file from lumps given as byte vectors.
    fn file(lumps: &[(usize, Vec<u8>)]) -> Vec<u8> {
        let mut out = b"IBSP".to_vec();
        out.extend(46i32.to_le_bytes());
        let mut body: Vec<u8> = Vec::new();
        let mut dir = vec![(0i32, 0i32); LUMP_COUNT];
        for (i, data) in lumps {
            dir[*i] = ((8 + LUMP_COUNT * 8 + body.len()) as i32, data.len() as i32);
            body.extend(data);
        }
        for (o, l) in dir {
            out.extend(o.to_le_bytes());
            out.extend(l.to_le_bytes());
        }
        out.extend(body);
        out
    }

    fn le(values: &[i32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    fn face_record(shader: i32, kind: i32, vertex: i32, nverts: i32, mesh: i32, nmesh: i32, size: [i32; 2]) -> Vec<u8> {
        let mut r = le(&[shader, -1, kind, vertex, nverts, mesh, nmesh, -1]);
        r.resize(96, 0);
        r.extend(le(&size));
        r
    }

    fn vertex_record(v: &Vertex) -> Vec<u8> {
        let mut r = Vec::new();
        for f in v.position.iter().chain(&v.texcoord).chain(&v.lightmap_coord).chain(&v.normal) {
            r.extend(f.to_le_bytes());
        }
        r.extend(v.color);
        r
    }

    fn shader_record(name: &str) -> Vec<u8> {
        let mut r = name.as_bytes().to_vec();
        r.resize(72, 0);
        r
    }

    /// `q3dface_t`: the lightmap's origin and two vectors take the 36
    /// bytes before the normal.
    #[test]
    fn a_faces_normal_is_read() {
        let mut record = face_record(0, 1, 0, 0, 0, 0, [0, 0]);
        record[84..96].copy_from_slice(&[0.0f32, 0.0, 1.0].map(f32::to_le_bytes).concat());
        let bsp = Bsp::parse(&file(&[(FACES, record)])).unwrap();
        assert_eq!(bsp.faces[0].normal, [0.0, 0.0, 1.0]);
    }

    #[test]
    fn rejects_other_formats_and_versions() {
        assert!(Bsp::parse(b"short").is_err());
        let mut data = file(&[]);
        data[4] = 47;
        assert!(Bsp::parse(&data).is_err());
        data[0] = b'V';
        assert!(Bsp::parse(&data).is_err());
    }

    #[test]
    fn builds_a_polygon_and_batches_by_shader() {
        let quad = [vertex(0.0, 0.0, 0.0), vertex(1.0, 0.0, 0.0), vertex(1.0, 1.0, 0.0), vertex(0.0, 1.0, 0.0)];
        let mut faces = face_record(1, 1, 0, 4, 0, 6, [0, 0]);
        faces.extend(face_record(0, 1, 0, 4, 0, 6, [0, 0]));
        faces.extend(face_record(1, 1, 0, 4, 0, 7, [0, 0])); // Reads past the mesh lump.
        let data = file(&[
            (ENTITIES, b"{ \"classname\" \"worldspawn\" }\0".to_vec()),
            (SHADERS, [shader_record("textures/a"), shader_record("textures/b")].concat()),
            (VERTICES, quad.iter().flat_map(vertex_record).collect()),
            (MESH_VERTS, le(&[0, 1, 2, 0, 2, 3])),
            (FACES, faces),
        ]);
        let bsp = Bsp::parse(&data).unwrap();
        assert_eq!(bsp.shaders[1].name, "textures/b");
        assert!(bsp.entities.contains("worldspawn"));

        let world = World::build(&bsp);
        assert_eq!(world.invalid_faces, 1);
        assert_eq!(world.indices.len(), 12);
        assert_eq!(world.batches.iter().map(|b| b.shader).collect::<Vec<_>>(), [0, 1]);
        assert_eq!(world.face_ranges[0], 6..12);
        assert_eq!(world.batch_faces, [vec![1], vec![0]]);
        assert!(world.face_ranges[2].is_empty());
    }

    #[test]
    fn tessellates_a_patch_through_its_corners_and_midpoint() {
        // A 3x3 grid bent upward in the middle control point.
        let grid: Vec<Vertex> =
            (0..9).map(|i| vertex((i % 3) as f32, (i / 3) as f32, if i == 4 { 4.0 } else { 0.0 })).collect();
        let data = file(&[
            (SHADERS, shader_record("textures/curve")),
            (VERTICES, grid.iter().flat_map(vertex_record).collect()),
            (FACES, face_record(0, 2, 0, 9, 0, 0, [3, 3])),
        ]);
        let world = World::build(&Bsp::parse(&data).unwrap());
        let n = PATCH_TESSELLATION;
        assert_eq!(world.vertices.len(), (n + 1) * (n + 1));
        assert_eq!(world.indices.len(), n * n * 6);
        assert_eq!(world.vertices[0].position, [0.0, 0.0, 0.0]);
        assert_eq!(world.vertices.last().unwrap().position, [2.0, 2.0, 0.0]);
        // The surface reaches a quarter of the control height at the center.
        let center = world.vertices[(n / 2) * (n + 1) + n / 2].position;
        assert!((center[2] - 1.0).abs() < 1e-5 && (center[0] - 1.0).abs() < 1e-5);
    }

    #[test]
    fn rejects_a_patch_with_an_even_grid() {
        let data = file(&[
            (SHADERS, shader_record("textures/curve")),
            (VERTICES, (0..8).flat_map(|i| vertex_record(&vertex(i as f32, 0.0, 0.0))).collect()),
            (FACES, face_record(0, 2, 0, 8, 0, 0, [4, 2])),
        ]);
        assert_eq!(World::build(&Bsp::parse(&data).unwrap()).invalid_faces, 1);
    }

    #[test]
    fn light_grid_uses_the_nearest_cell_inside_the_world_bounds() {
        // World bounds 0..128 on X with 64-unit cells: three cells along X.
        let mut model = le(&[0; 10]);
        model[12..16].copy_from_slice(&128f32.to_le_bytes());
        let cells: Vec<u8> = (0..3u8).flat_map(|i| [i * 10, 0, 0, 0, 0, 0, 0, 0]).collect();
        let bsp = Bsp::parse(&file(&[(MODELS, model), (LIGHT_GRID, cells)])).unwrap();
        let grid = [64.0, 64.0, 128.0];
        assert_eq!(bsp.light_at([70.0, 0.0, 0.0], grid).unwrap().ambient[0], 10.0 / 255.0);
        assert_eq!(bsp.light_at([1000.0, 0.0, 0.0], grid).unwrap().ambient[0], 20.0 / 255.0);
        assert!(Bsp::default().light_at([0.0; 3], grid).is_none());
    }

    #[test]
    fn visible_faces_follow_clusters_and_keep_brush_models() {
        let leaf = |cluster: i32, first: i32| {
            let mut r = le(&[cluster, 0, 0, 0, 0, 0, 0, 0, first, 1, 0, 0]);
            r.truncate(48);
            r
        };
        let mut models = le(&[0; 6]);
        models.extend(le(&[0, 2, 0, 0]));
        models.extend(le(&[0; 6]));
        models.extend(le(&[2, 1, 0, 0]));
        let mut vis = le(&[2, 1]);
        vis.extend([0b01, 0b11]);
        let faces = [face_record(0, 1, 0, 0, 0, 0, [0, 0]), face_record(0, 1, 0, 0, 0, 0, [0, 0]), face_record(0, 1, 0, 0, 0, 0, [0, 0])].concat();
        let bsp = Bsp::parse(&file(&[
            (LEAFS, [leaf(0, 0), leaf(1, 1)].concat()),
            (LEAF_FACES, le(&[0, 1])),
            (MODELS, models),
            (FACES, faces),
            (VISDATA, vis),
        ]))
        .unwrap();
        assert_eq!(bsp.visible_faces(0, |_| true), [true, false, true]);
        assert_eq!(bsp.visible_faces(1, |_| true), [true, true, true]);
        assert_eq!(bsp.visible_faces(-1, |_| true), [true, true, true]);
        // A leaf rejected by the filter hides its faces but not brush models.
        assert_eq!(bsp.visible_faces(1, |l| l.cluster != 1), [true, false, true]);
    }

    #[test]
    fn a_box_lands_on_a_solid_floor_but_not_on_a_non_solid_one() {
        // One brush: the slab -64..64 x -64..64 x -16..0, solid or not.
        let planes: Vec<u8> = [([1.0f32, 0.0, 0.0], 64.0f32), ([-1.0, 0.0, 0.0], 64.0), ([0.0, 1.0, 0.0], 64.0),
            ([0.0, -1.0, 0.0], 64.0), ([0.0, 0.0, 1.0], 0.0), ([0.0, 0.0, -1.0], 16.0)]
            .iter()
            .flat_map(|(n, d)| n.iter().chain(std::iter::once(d)).flat_map(|f| f.to_le_bytes()).collect::<Vec<_>>())
            .collect();
        let world = |contents: i32| {
            let mut model = le(&[0; 6]);
            model.extend(le(&[0, 0, 0, 1]));
            let mut shader = shader_record("textures/floor");
            shader[68..72].copy_from_slice(&contents.to_le_bytes());
            Bsp::parse(&file(&[
                (SHADERS, shader),
                (PLANES, planes.clone()),
                (MODELS, model),
                (BRUSHES, le(&[0, 6, 0])),
                (BRUSH_SIDES, le(&[0, 0, 1, 0, 2, 0, 3, 0, 4, 0, 5, 0])),
            ]))
            .unwrap()
        };
        let (mins, maxs) = ([-16.0, -16.0, 0.0], [16.0, 16.0, 32.0]);
        let fall = |bsp: &Bsp, start: [f32; 3], end: [f32; 3]| {
            let t = Collision::new(bsp, &World::build(bsp)).trace(start, end, mins, maxs, CONTENTS_SOLID);
            if t.start_solid { 0.0 } else { t.fraction }
        };
        let solid = world(CONTENTS_SOLID);
        let f = fall(&solid, [0.0, 0.0, 100.0], [0.0, 0.0, -3996.0]);
        let z = 100.0 + f * (-3996.0 - 100.0);
        assert!((z - 0.03125).abs() < 0.01, "landed at {z}");
        assert_eq!(fall(&solid, [200.0, 0.0, 100.0], [200.0, 0.0, -3996.0]), 1.0);
        assert_eq!(fall(&solid, [0.0, 0.0, -8.0], [0.0, 0.0, -100.0]), 0.0);
        assert_eq!(fall(&world(0), [0.0, 0.0, 100.0], [0.0, 0.0, -3996.0]), 1.0);
    }

    #[test]
    fn visibility_defaults_to_visible() {
        let vis = Visibility { cluster_count: 2, bytes_per_cluster: 1, bits: vec![0b01, 0b11] };
        assert!(vis.can_see(0, 0) && !vis.can_see(0, 1) && vis.can_see(1, 0));
        assert!(Visibility::default().can_see(3, 7));
    }

    /// Two rooms split by the plane x = 0, then the outside past x = 100
    /// (leaf 2, cluster -1). Room 0 sees only itself, room 1 both.
    fn rooms() -> Bsp {
        let plane = |x: f32| Plane { normal: [1.0, 0.0, 0.0], dist: x };
        let leaf = |cluster| Leaf { cluster, area: 0, mins: [0; 3], maxs: [0; 3], first_leaf_face: 0, leaf_face_count: 0 };
        let node = |plane, children| Node { plane, children, mins: [0; 3], maxs: [0; 3] };
        Bsp {
            planes: vec![plane(0.0), plane(100.0)],
            // Node 0: x >= 0 goes to node 1, else leaf 0. Node 1: x >= 100
            // is leaf 2, else leaf 1.
            nodes: vec![node(0, [1, -1]), node(1, [-3, -2])],
            leafs: vec![leaf(0), leaf(1), leaf(-1)],
            visibility: Visibility { cluster_count: 2, bytes_per_cluster: 1, bits: vec![0b01, 0b11] },
            ..Bsp::default()
        }
    }

    #[test]
    fn the_fat_pvs_joins_the_leafs_near_the_eye() {
        let bsp = rooms();
        let mut pvs = Vec::new();
        assert!(bsp.fat_pvs([-50.0, 0.0, 0.0], 8.0, &mut pvs, false));
        assert_eq!(pvs, vec![0b01]);
        // Near the split, both rooms' rows.
        bsp.fat_pvs([-4.0, 0.0, 0.0], 8.0, &mut pvs, false);
        assert_eq!(pvs, vec![0b11]);
        // Outside the map: everything.
        bsp.fat_pvs([200.0, 0.0, 0.0], 8.0, &mut pvs, false);
        assert_eq!(pvs, vec![0xFF]);
        // No visibility data: no culling.
        assert!(!Bsp::default().fat_pvs([0.0; 3], 8.0, &mut pvs, false) && pvs.is_empty());
    }

    #[test]
    fn boxes_list_their_clusters_and_walls_block_sight() {
        let bsp = rooms();
        let mut c = bsp.box_clusters([-10.0, -1.0, -1.0], [10.0, 1.0, 1.0]).unwrap();
        c.sort();
        assert_eq!(c, vec![0, 1]);
        assert_eq!(bsp.box_clusters([150.0; 3], [160.0; 3]), Some(vec![-1]));
        assert_eq!(Bsp::default().box_clusters([0.0; 3], [1.0; 3]), None);
        assert!(bsp.line_of_sight([-50.0, 0.0, 0.0], [50.0, 0.0, 0.0]));
        assert!(!bsp.line_of_sight([-50.0, 0.0, 0.0], [150.0, 0.0, 0.0]));
        assert!(!bsp.line_of_sight([150.0, 0.0, 0.0], [50.0, 0.0, 0.0]));
        // Room 0 sees only itself; room 1 sees both; outside sees nothing.
        let room0 = bsp.pvs_at([-50.0, 0.0, 0.0]).unwrap();
        assert_eq!(bsp.box_touching_pvs(room0, [40.0; 3], [60.0; 3]), 0);
        assert_eq!(bsp.box_touching_pvs(room0, [-60.0; 3], [-40.0; 3]), 1);
        assert_eq!(bsp.box_touching_pvs(bsp.pvs_at([50.0, 0.0, 0.0]).unwrap(), [-60.0; 3], [-40.0; 3]), 1);
        assert_eq!(bsp.pvs_at([150.0, 0.0, 0.0]), None);
        assert_eq!(bsp.box_touching_pvs(room0, [f32::NAN; 3], [0.0; 3]), -1);
    }
}
