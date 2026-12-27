//! glTF 2.0 models (`.gltf` with its files, or one `.glb`), read into the
//! skeletal model the other animated formats use ([`SkeletalModel`]), so
//! they pose, animate, carry tags and hold weapons the same way. This goes
//! beyond DarkPlacesRM, which does not read glTF.
//!
//! - **Joints:** every node of the default scene is a joint, parents
//!   first, named as the node. A skinned mesh's vertices hang off its
//!   skin's joints (up to 4 weights); another mesh's off its node.
//! - **Axes and size:** glTF's +Y up, +Z forward and metres become Quake's
//!   +Z up, +X forward and units, at 39.37 units a metre (a unit is an
//!   inch). A player model stands with its feet at z = -24, as Rexuiz's.
//! - **Animations:** sampled at [`FPS`] into poses, one scene each, played
//!   at that rate. Linear and step keys are followed; cubic-spline keys
//!   are followed linearly through their values. Morph targets are not
//!   read. When animations are named as Rexuiz's player animations
//!   ([`PLAYER_ANIMATIONS`]), they take those numbers, in `body.qc`'s
//!   order, and the others follow; else they keep the file's order. A
//!   model without animations has one still pose.
//! - **Materials:** a material's name is its shader name (a shader or
//!   image of that name overrides it, as for other models), else
//!   `<model>_<number>`. Its base colour texture (inside the file, a data
//!   URI, or a file next to the model) times its base colour factor is the
//!   image. Alpha modes and the other maps are not read.

use crate::image::Image;
use crate::skeletal::{Scene, SkeletalModel, Surface, Weight};
use anyhow::{bail, ensure, Context, Result};
use std::collections::HashMap;
use std::sync::Arc;

/// Poses a second sampled from the animations.
pub const FPS: f32 = 30.0;

/// Quake units in a glTF metre.
pub const UNITS_PER_METRE: f32 = 39.37;

/// Most joints read.
const MAX_JOINTS: usize = 1024;

/// Rexuiz's player animations by number, as `body.qc` reads them from a
/// model without `.animinfo`, and whether each loops.
pub const PLAYER_ANIMATIONS: [(&str, bool); 23] = [
    ("die1", false),
    ("die2", false),
    ("draw", false),
    ("duck", false),
    ("duckwalk", true),
    ("duckjump", false),
    ("duckidle", true),
    ("idle", true),
    ("jump", false),
    ("pain1", false),
    ("pain2", false),
    ("shoot", false),
    ("taunt", true),
    ("run", true),
    ("runbackwards", true),
    ("strafeleft", true),
    ("straferight", true),
    ("dead1", false),
    ("dead2", false),
    ("forwardright", true),
    ("forwardleft", true),
    ("backright", true),
    ("backleft", true),
];

/// A glTF model: the skeletal model and the images of its materials, by
/// shader name.
pub struct GltfModel {
    pub skeleton: SkeletalModel,
    pub images: HashMap<String, Image>,
}

/// Whether `data` is a glTF: a `.glb` (binary) or JSON with an `asset`.
pub fn is_gltf(data: &[u8]) -> bool {
    if data.starts_with(b"glTF") {
        return true;
    }
    let text = data.iter().position(|b| !b.is_ascii_whitespace()).map_or(&data[..0], |i| &data[i..]);
    text.starts_with(b"{") && text.windows(7).take(4096).any(|w| w == b"\"asset\"")
}

/// A row-major 3×4 matrix.
type Matrix = [f32; 12];

const IDENTITY: Matrix = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];

fn concat(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|i| {
        let (r, c) = (i / 4, i % 4);
        let sum = a[r * 4] * b[c] + a[r * 4 + 1] * b[4 + c] + a[r * 4 + 2] * b[8 + c];
        if c == 3 { sum + a[r * 4 + 3] } else { sum }
    })
}

/// Translation, rotation (x, y, z, w) and scale as a 3×4 matrix.
fn trs(t: [f32; 3], q: [f32; 4], s: [f32; 3]) -> Matrix {
    let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt().max(1e-12);
    let [x, y, z, w] = q.map(|v| v / l);
    let r = [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ];
    std::array::from_fn(|i| {
        let (row, c) = (i / 4, i % 4);
        if c == 3 { t[row] } else { r[row][c] * s[c] }
    })
}

/// A glTF column-major 4×4 matrix as a 3×4 one.
fn from_columns(m: [[f32; 4]; 4]) -> Matrix {
    std::array::from_fn(|i| m[i % 4][i / 4])
}

fn transform(m: &Matrix, p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|r| m[r * 4] * p[0] + m[r * 4 + 1] * p[1] + m[r * 4 + 2] * p[2] + m[r * 4 + 3])
}

/// The matrix's rotation made orthonormal (its scale taken off, its
/// axes made square, Gram-Schmidt), its translation kept: rigid bones, as
/// DarkPlaces' skeletal formats have, so a weapon attached to one keeps
/// its size.
fn rigid(m: &Matrix) -> Matrix {
    let column = |c: usize| [m[c], m[4 + c], m[8 + c]];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let unit = |v: [f32; 3]| {
        let l = dot(v, v).sqrt();
        if l > 1e-12 { v.map(|x| x / l) } else { v }
    };
    let x = unit(column(0));
    let y = column(1);
    let y = unit(std::array::from_fn(|i| y[i] - x[i] * dot(x, y)));
    let z = [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]];
    [x[0], y[0], z[0], m[3], x[1], y[1], z[1], m[7], x[2], y[2], z[2], m[11]]
}

/// The inverse of a rigid matrix: transposed rotation.
fn rigid_inverse(m: &Matrix) -> Matrix {
    let t = [m[3], m[7], m[11]];
    let r = |row: usize, col: usize| m[col * 4 + row];
    std::array::from_fn(|i| {
        let (row, col) = (i / 4, i % 4);
        if col == 3 { -(r(row, 0) * t[0] + r(row, 1) * t[1] + r(row, 2) * t[2]) } else { r(row, col) }
    })
}

/// The inverse of any invertible 3×4 matrix (identity when singular).
fn affine_inverse(m: &Matrix) -> Matrix {
    let a = |r: usize, c: usize| m[r * 4 + c];
    let cof = |r: usize, c: usize| {
        let (r1, r2) = ((r + 1) % 3, (r + 2) % 3);
        let (c1, c2) = ((c + 1) % 3, (c + 2) % 3);
        a(r1, c1) * a(r2, c2) - a(r1, c2) * a(r2, c1)
    };
    let det = a(0, 0) * cof(0, 0) + a(0, 1) * cof(0, 1) + a(0, 2) * cof(0, 2);
    if det.abs() < 1e-20 {
        return IDENTITY;
    }
    // inverse[r][c] = cofactor[c][r] / det
    let inv: [[f32; 3]; 3] = std::array::from_fn(|r| std::array::from_fn(|c| cof(c, r) / det));
    let t = [m[3], m[7], m[11]];
    std::array::from_fn(|i| {
        let (r, c) = (i / 4, i % 4);
        if c == 3 { -(inv[r][0] * t[0] + inv[r][1] * t[1] + inv[r][2] * t[2]) } else { inv[r][c] }
    })
}

/// Where a player model's feet go: the bottom of Rexuiz's player box
/// (-24 to 45 units about the entity's origin).
pub const PLAYER_FEET: f32 = -24.0;

/// glTF space to Quake space: (x, y, z) → (z, x, y), in units.
fn to_quake() -> Matrix {
    let s = UNITS_PER_METRE;
    [0.0, 0.0, s, 0.0, s, 0.0, 0.0, 0.0, 0.0, s, 0.0, 0.0]
}

/// Base64 (standard alphabet, padding optional) as bytes.
fn base64(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    };
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut bits, mut count) = (0u32, 0);
    for c in text.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        bits = bits << 6 | u32::from(value(c)?);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Some(out)
}

/// A URI's bytes: a `data:` URI's, else the file of that name next to
/// the model (`%XX` escapes decoded), through `read`.
fn uri_bytes(uri: &str, dir: &str, read: &dyn Fn(&str) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    if let Some(rest) = uri.strip_prefix("data:") {
        let (_, payload) = rest.split_once(";base64,")?;
        return base64(payload);
    }
    let mut name = Vec::new();
    let bytes = uri.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let escaped = bytes.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
        if let (b'%', Some(v)) = (bytes[i], escaped) {
            name.push(v);
            i += 3;
            continue;
        }
        name.push(bytes[i]);
        i += 1;
    }
    let name = String::from_utf8(name).ok()?;
    ensure_relative(&name)?;
    read(&format!("{dir}{name}"))
}

/// `Some` for a path that stays inside the game data.
fn ensure_relative(name: &str) -> Option<()> {
    (!name.starts_with('/') && !name.contains("..") && !name.contains(':')).then_some(())
}

/// The value of a channel at `time`: keys `times`, values `values` (each
/// `width` numbers; cubic splines hold in-tangent, value, out-tangent).
fn sample(times: &[f32], values: &[f32], width: usize, interpolation: gltf::animation::Interpolation, time: f32, rotation: bool) -> Option<Vec<f32>> {
    use gltf::animation::Interpolation;
    let cubic = interpolation == Interpolation::CubicSpline;
    let value = |k: usize| -> Option<&[f32]> {
        let at = if cubic { (3 * k + 1) * width } else { k * width };
        values.get(at..at + width)
    };
    let last = times.len().checked_sub(1)?;
    let next = times.partition_point(|&t| t <= time);
    if next == 0 {
        return value(0).map(<[f32]>::to_vec);
    }
    if next > last || interpolation == Interpolation::Step {
        return value(next - 1).map(<[f32]>::to_vec);
    }
    let (a, b) = (value(next - 1)?, value(next)?);
    let span = times[next] - times[next - 1];
    let f = if span > 0.0 { (time - times[next - 1]) / span } else { 0.0 };
    // Rotations take the shorter way, then are normalized.
    let sign = if rotation && a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>() < 0.0 { -1.0 } else { 1.0 };
    Some(a.iter().zip(b).map(|(x, y)| x + (sign * y - x) * f).collect())
}

/// Read a glTF model. `path` is its name in the game data (for the
/// material names and the files next to it); `read` gives the bytes of a
/// file of the game data, and `with_images` decodes the materials'
/// images (tags need none).
pub fn parse(data: &[u8], path: &str, read: &dyn Fn(&str) -> Option<Vec<u8>>, with_images: bool) -> Result<GltfModel> {
    let gltf = gltf::Gltf::from_slice(data).context("not a valid glTF")?;
    let dir = path.rfind('/').map_or("", |i| &path[..=i]);
    let base = path.rsplit_once('.').map_or(path, |(b, _)| b);
    let buffers: Vec<Vec<u8>> = gltf
        .buffers()
        .map(|b| match b.source() {
            gltf::buffer::Source::Bin => gltf.blob.clone().context("no binary chunk"),
            gltf::buffer::Source::Uri(uri) => uri_bytes(uri, dir, read).with_context(|| format!("buffer {uri} not found")),
        })
        .collect::<Result<_>>()?;
    let get = |b: gltf::Buffer| buffers.get(b.index()).map(Vec::as_slice);

    // Joints: the scene's nodes, parents first.
    let scene = gltf.default_scene().or_else(|| gltf.scenes().next()).context("no scene")?;
    let mut order: Vec<(gltf::Node, i32)> = Vec::new();
    let mut stack: Vec<(gltf::Node, i32)> = scene.nodes().map(|n| (n, -1)).collect();
    stack.reverse();
    while let Some((node, parent)) = stack.pop() {
        ensure!(order.len() < MAX_JOINTS, "more than {MAX_JOINTS} nodes");
        let index = order.len() as i32;
        let children: Vec<_> = node.children().map(|c| (c, index)).collect();
        order.push((node, parent));
        stack.extend(children.into_iter().rev());
    }
    let bone_of: HashMap<usize, usize> = order.iter().enumerate().map(|(b, (n, _))| (n.index(), b)).collect();
    let parents: Vec<i32> = order.iter().map(|(_, p)| *p).collect();
    let bone_names: Vec<String> = order.iter().enumerate().map(|(b, (n, _))| n.name().map_or_else(|| format!("node{b}"), str::to_string)).collect();
    let rest: Vec<([f32; 3], [f32; 4], [f32; 3])> = order.iter().map(|(n, _)| n.transform().decomposed()).collect();

    // A player model: under `models/player/`, or animated as one.
    let player = path.starts_with("models/player/") || gltf.animations().any(|a| a.name().is_some_and(|n| PLAYER_ANIMATIONS.iter().any(|(p, _)| p.eq_ignore_ascii_case(n))));
    let mut root = to_quake();
    if player {
        root[11] = PLAYER_FEET;
    }
    // Each bone's world matrix (Quake space, scale included) for a set
    // of local transforms.
    let world_of = |trs_of: &[([f32; 3], [f32; 4], [f32; 3])]| -> Vec<Matrix> {
        let mut world: Vec<Matrix> = Vec::with_capacity(trs_of.len());
        for (b, t) in trs_of.iter().enumerate() {
            let local = trs(t.0, t.1, t.2);
            let parent = usize::try_from(parents[b]).ok().map_or(root, |p| world[p]);
            world.push(concat(&parent, &local));
        }
        world
    };

    // The world matrices of each animation's poses, sampled.
    let mut worlds: Vec<Vec<Matrix>> = Vec::new();
    let mut animations: Vec<(String, usize, usize)> = Vec::new();
    for animation in gltf.animations() {
        let mut channels = Vec::new();
        let mut end = 0.0f32;
        for channel in animation.channels() {
            let Some(&bone) = bone_of.get(&channel.target().node().index()) else { continue };
            let reader = channel.reader(get);
            let (Some(times), Some(outputs)) = (reader.read_inputs(), reader.read_outputs()) else { continue };
            let times: Vec<f32> = times.collect();
            use gltf::animation::util::ReadOutputs;
            let (kind, values): (usize, Vec<f32>) = match outputs {
                ReadOutputs::Translations(v) => (0, v.flatten().collect()),
                ReadOutputs::Rotations(v) => (1, v.into_f32().flatten().collect()),
                ReadOutputs::Scales(v) => (2, v.flatten().collect()),
                ReadOutputs::MorphTargetWeights(_) => continue,
            };
            end = end.max(times.last().copied().unwrap_or(0.0));
            channels.push((bone, kind, times, values, channel.sampler().interpolation()));
        }
        let first = worlds.len();
        let count = ((end * FPS).round() as usize + 1).min(100_000);
        ensure!(first + count <= 200_000, "more than 200000 poses");
        for frame in 0..count {
            let time = frame as f32 / FPS;
            let mut trs_now = rest.clone();
            for (bone, kind, times, values, interpolation) in &channels {
                let width = if *kind == 1 { 4 } else { 3 };
                let Some(v) = sample(times, values, width, *interpolation, time, *kind == 1) else { continue };
                let t = &mut trs_now[*bone];
                match kind {
                    0 => t.0 = [v[0], v[1], v[2]],
                    1 => t.1 = [v[0], v[1], v[2], v[3]],
                    _ => t.2 = [v[0], v[1], v[2]],
                }
            }
            worlds.push(world_of(&trs_now));
        }
        animations.push((animation.name().unwrap_or_default().to_ascii_lowercase(), first, count));
    }
    let rest_world = world_of(&rest);
    if animations.is_empty() {
        worlds.push(rest_world.clone());
        animations.push((String::new(), 0, 1));
    }
    let pose_count = worlds.len();
    let scenes = order_scenes(&animations);

    // Meshes: their vertices, weights and surfaces. A vertex is placed in
    // Quake units, then held by rigid bones (see [`rigid`]).
    let mut vertices: Vec<Vec<Weight>> = Vec::new();
    let mut texcoords = Vec::new();
    let mut surfaces = Vec::new();
    let mut images = HashMap::new();
    let rigid_rest: Vec<Matrix> = rest_world.iter().map(rigid).collect();
    for (b, (node, _)) in order.iter().enumerate() {
        let Some(mesh) = node.mesh() else { continue };
        // A skin's joints and their bind matrices in Quake space (the
        // inverse of the inverse bind matrices).
        let skin = node.skin().map(|skin| {
            let joints: Vec<Option<usize>> = skin.joints().map(|j| bone_of.get(&j.index()).copied()).collect();
            let binds: Vec<Matrix> = match skin.reader(get).read_inverse_bind_matrices() {
                Some(m) => m.map(|m| concat(&root, &affine_inverse(&from_columns(m)))).collect(),
                None => joints.iter().map(|j| j.map_or(root, |j| rest_world[j])).collect(),
            };
            let rigid_binds: Vec<Matrix> = binds.iter().map(rigid).collect();
            (joints, rigid_binds)
        });
        for (p, primitive) in mesh.primitives().enumerate() {
            if primitive.mode() != gltf::mesh::Mode::Triangles {
                continue;
            }
            let reader = primitive.reader(get);
            let Some(positions) = reader.read_positions() else { continue };
            let positions: Vec<[f32; 3]> = positions.collect();
            let uv: Vec<[f32; 2]> = reader.read_tex_coords(0).map_or_else(|| vec![[0.0; 2]; positions.len()], |t| t.into_f32().collect());
            let joints: Option<Vec<[u16; 4]>> = reader.read_joints(0).map(|j| j.into_u16().collect());
            let weights: Option<Vec<[f32; 4]>> = reader.read_weights(0).map(|w| w.into_f32().collect());
            let first = vertices.len() as u32;
            // Held by its own node: placed by the node's rest transform.
            let own = |position: [f32; 3]| {
                let at = transform(&rest_world[b], position);
                vec![Weight { bone: b, origin: transform(&rigid_inverse(&rigid_rest[b]), at), influence: 1.0 }]
            };
            for (v, position) in positions.iter().enumerate() {
                let blend: Vec<Weight> = match (&skin, &joints, &weights) {
                    (Some((skin_joints, binds)), Some(j), Some(w)) => {
                        // A skinned mesh's node transform is ignored.
                        let at = transform(&root, *position);
                        let total: f32 = w[v].iter().sum();
                        (0..4)
                            .filter(|&k| w[v][k] > 0.0)
                            .filter_map(|k| {
                                let i = j[v][k] as usize;
                                let bone = (*skin_joints.get(i)?)?;
                                let influence = w[v][k] / total.max(1e-6);
                                let local = transform(&rigid_inverse(binds.get(i)?), at);
                                Some(Weight { bone, origin: local.map(|c| c * influence), influence })
                            })
                            .collect()
                    }
                    _ => own(*position),
                };
                vertices.push(if blend.is_empty() { own(*position) } else { blend });
                texcoords.push(uv.get(v).copied().unwrap_or([0.0; 2]));
            }
            let indices: Vec<u32> = reader.read_indices().map_or_else(|| (0..positions.len() as u32).collect(), |i| i.into_u32().collect());
            ensure!(indices.iter().all(|&i| (i as usize) < positions.len()), "mesh {}: an index past its vertices", mesh.index());
            // Counter-clockwise in glTF, clockwise as Quake's.
            let triangles = indices.chunks_exact(3).map(|t| [first + t[0], first + t[2], first + t[1]]).collect();
            let material = primitive.material();
            let shader = material.name().map_or_else(|| format!("{base}_{}", material.index().unwrap_or(0)), str::to_string);
            if with_images && !images.contains_key(&shader) {
                if let Some(image) = material_image(&material, dir, read, &buffers) {
                    images.insert(shader.clone(), image);
                }
            }
            let name = mesh.name().map_or_else(|| format!("mesh{}_{p}", mesh.index()), str::to_string);
            surfaces.push(Surface { name, shader, triangles });
        }
    }
    if surfaces.is_empty() {
        bail!("no triangles");
    }

    // A player's weapon sockets, as `tools/blender/gltf_to_iqm.py` adds
    // them: `bip01 r hand` and `bip01 l hand` under the hands, turned so
    // that they face the model's forward in the first pose of `idle`
    // (where Rexuiz attaches the weapon, pointing along +X).
    let mut bone_names = bone_names;
    let mut parents = parents;
    let mut sockets: Vec<(usize, Matrix)> = Vec::new();
    if player {
        let reference = scenes.get(7).map_or(0, |s| s.first).min(pose_count - 1);
        for (socket, hand) in [("bip01 r hand", ["handr", "righthand", "rhand", "handright"]), ("bip01 l hand", ["handl", "lefthand", "lhand", "handleft"])] {
            if bone_names.iter().any(|n| n.eq_ignore_ascii_case(socket)) {
                continue;
            }
            let simple = |n: &str| n.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase();
            let Some(h) = bone_names.iter().position(|n| hand.iter().any(|w| simple(n) == *w || simple(n).ends_with(w))) else { continue };
            let mut turn = rigid_inverse(&rigid(&worlds[reference][h]));
            turn[3] = 0.0;
            turn[7] = 0.0;
            turn[11] = 0.0;
            bone_names.push(socket.to_string());
            parents.push(h as i32);
            sockets.push((h, turn));
        }
    }

    // Rigid local matrices, pose by pose.
    let mut poses = Vec::with_capacity(pose_count * (order.len() + sockets.len()));
    for world in &worlds {
        let rigid_world: Vec<Matrix> = world.iter().map(rigid).collect();
        for (b, w) in rigid_world.iter().enumerate() {
            poses.push(match usize::try_from(parents[b]).ok() {
                Some(p) => concat(&rigid_inverse(&rigid_world[p]), w),
                None => *w,
            });
        }
        poses.extend(sockets.iter().map(|(_, turn)| *turn));
    }
    Ok(GltfModel { skeleton: SkeletalModel { parents, bone_names, poses, pose_count, vertices, texcoords, surfaces, scenes }, images })
}

/// The scenes of the animations `(name, first pose, poses)`: in
/// [`PLAYER_ANIMATIONS`]' order when one is named so (a missing one plays
/// `idle`, else the first), the others after; else in the file's order.
fn order_scenes(animations: &[(String, usize, usize)]) -> Vec<Scene> {
    let scene = |&(_, first, count): &(String, usize, usize), looped| Scene { first, count, fps: FPS, looped };
    let named = |name: &str| animations.iter().find(|a| a.0 == name);
    if !PLAYER_ANIMATIONS.iter().any(|(n, _)| named(n).is_some()) {
        return animations.iter().map(|a| scene(a, true)).collect();
    }
    let fallback = named("idle").unwrap_or(&animations[0]);
    PLAYER_ANIMATIONS
        .iter()
        .map(|(name, looped)| scene(named(name).unwrap_or(fallback), *looped))
        .chain(animations.iter().filter(|a| !PLAYER_ANIMATIONS.iter().any(|(n, _)| *n == a.0)).map(|a| scene(a, true)))
        .collect()
}

/// A material's base colour texture times its factor; a plain colour
/// when it has no texture.
fn material_image(material: &gltf::Material, dir: &str, read: &dyn Fn(&str) -> Option<Vec<u8>>, buffers: &[Vec<u8>]) -> Option<Image> {
    let pbr = material.pbr_metallic_roughness();
    let factor = pbr.base_color_factor();
    let to_byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let Some(info) = pbr.base_color_texture() else {
        return Some(Image { width: 1, height: 1, rgba: Arc::new(factor.map(to_byte).to_vec()), compressed: None });
    };
    let (bytes, kind) = match info.texture().source().source() {
        gltf::image::Source::View { view, mime_type } => {
            let buffer = buffers.get(view.buffer().index())?;
            (buffer.get(view.offset()..view.offset() + view.length())?.to_vec(), mime_type.to_string())
        }
        gltf::image::Source::Uri { uri, mime_type } => (uri_bytes(uri, dir, read)?, mime_type.map_or_else(|| uri.to_ascii_lowercase(), str::to_string)),
    };
    let extension = if kind.contains("png") { "png" } else { "jpg" };
    let mut image = crate::image::decode(&bytes, extension)?;
    if factor != [1.0; 4] {
        for px in Arc::make_mut(&mut image.rgba).chunks_exact_mut(4) {
            for (c, f) in px.iter_mut().zip(factor) {
                *c = to_byte(f32::from(*c) / 255.0 * f);
            }
        }
    }
    Some(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A glTF of one triangle on a node turned 90° about Y, in a data URI,
    /// with an animation `idle` moving the node 1 m up over 1 s.
    fn sample_gltf(animation_name: &str) -> String {
        let mut bin = Vec::new();
        // Positions (3 × vec3), indices (3 × u16 + pad), times, translations.
        for v in [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
            for c in v {
                bin.extend(c.to_le_bytes());
            }
        }
        for i in [0u16, 1, 2, 0] {
            bin.extend(i.to_le_bytes());
        }
        for t in [0.0f32, 1.0] {
            bin.extend(t.to_le_bytes());
        }
        for v in [[0.0f32, 0.0, 0.0], [0.0, 1.0, 0.0]] {
            for c in v {
                bin.extend(c.to_le_bytes());
            }
        }
        let b64: String = {
            const T: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            bin.chunks(3)
                .flat_map(|c| {
                    let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
                    (0..4).map(move |k| if k <= c.len() { T[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' })
                })
                .collect()
        };
        format!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],
            "nodes":[{{"name":"body","mesh":0,"rotation":[0,0.7071068,0,0.7071068]}}],
            "meshes":[{{"name":"tri","primitives":[{{"attributes":{{"POSITION":0}},"indices":1,"material":0}}]}}],
            "materials":[{{"name":"red","pbrMetallicRoughness":{{"baseColorFactor":[1,0,0,1]}}}}],
            "animations":[{{"name":"{animation_name}","channels":[{{"sampler":0,"target":{{"node":0,"path":"translation"}}}}],
              "samplers":[{{"input":2,"output":3,"interpolation":"LINEAR"}}]}}],
            "buffers":[{{"byteLength":{len},"uri":"data:application/octet-stream;base64,{b64}"}}],
            "bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":36}},{{"buffer":0,"byteOffset":36,"byteLength":6}},
              {{"buffer":0,"byteOffset":44,"byteLength":8}},{{"buffer":0,"byteOffset":52,"byteLength":24}}],
            "accessors":[{{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]}},
              {{"bufferView":1,"componentType":5123,"count":3,"type":"SCALAR"}},
              {{"bufferView":2,"componentType":5126,"count":2,"type":"SCALAR","min":[0],"max":[1]}},
              {{"bufferView":3,"componentType":5126,"count":2,"type":"VEC3"}}]}}"#,
            len = bin.len()
        )
    }

    #[test]
    fn nodes_animate_in_quake_space() {
        let text = sample_gltf("idle");
        assert!(is_gltf(text.as_bytes()));
        let m = parse(text.as_bytes(), "models/x.gltf", &|_| None, true).unwrap();
        let s = &m.skeleton;
        assert_eq!((s.bone_names.as_slice(), s.pose_count), (&["body".to_string()][..], 31));
        // Rexuiz's numbers: all 23 play `idle`, the only animation.
        assert_eq!(s.scenes.len(), 23);
        assert_eq!((s.scenes[7].first, s.scenes[7].count, s.scenes[7].fps), (0, 31, FPS));
        // glTF +X turned 90° about +Y is -Z: Quake's -X, 39.37 units. An
        // animation named as a player's makes it a player: feet at -24.
        let at: Vec<[f32; 3]> = s.pose_vertices(0, 0, 0.0).into_iter().map(|p| [p[0], p[1], p[2] - PLAYER_FEET]).collect();
        let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3);
        assert!(close(at[1], [-UNITS_PER_METRE, 0.0, 0.0]), "{:?}", at[1]);
        // glTF +Y is Quake's up; the last pose is 1 m higher.
        assert!(close(at[2], [0.0, 0.0, UNITS_PER_METRE]), "{:?}", at[2]);
        let up: Vec<[f32; 3]> = s.pose_vertices(30, 30, 0.0).into_iter().map(|p| [p[0], p[1], p[2] - PLAYER_FEET]).collect();
        assert!(close(up[0], [0.0, 0.0, UNITS_PER_METRE]), "{:?}", up[0]);
        // Wound as Quake's, red from the factor.
        assert_eq!(s.surfaces[0].triangles, vec![[0, 2, 1]]);
        assert_eq!(s.surfaces[0].shader, "red");
        assert_eq!(*m.images["red"].rgba, vec![255, 0, 0, 255]);
    }

    #[test]
    fn bones_stay_rigid_and_matrices_invert() {
        // A scaled and turned matrix: rigid keeps the turn, drops the
        // scale; the inverses undo it.
        let m = trs([1.0, 2.0, 3.0], [0.0, 0.3826834, 0.0, 0.9238795], [0.01, 0.01, 0.01]);
        let r = rigid(&m);
        let unit = trs([1.0, 2.0, 3.0], [0.0, 0.3826834, 0.0, 0.9238795], [1.0; 3]);
        assert!(r.iter().zip(unit).all(|(a, b)| (a - b).abs() < 1e-5), "{r:?}");
        for (m, inverse) in [(m, affine_inverse(&m)), (r, rigid_inverse(&r))] {
            let id = concat(&m, &inverse);
            assert!(id.iter().zip(IDENTITY).all(|(a, b)| (a - b).abs() < 1e-4), "{id:?}");
        }
        // The sample's bone is rigid though the root holds 39.37 units a
        // metre: an attached weapon keeps its size.
        let s = parse(sample_gltf("wave").as_bytes(), "x.gltf", &|_| None, false).unwrap().skeleton;
        let bone = s.bone_matrices(0, 0, 0.0)[0];
        let length = |c: usize| (bone[c] * bone[c] + bone[4 + c] * bone[4 + c] + bone[8 + c] * bone[8 + c]).sqrt();
        assert!((0..3).all(|c| (length(c) - 1.0).abs() < 1e-5), "{bone:?}");
        // Under `models/player/`: feet 24 units lower.
        let player = parse(sample_gltf("wave").as_bytes(), "models/player/x.gltf", &|_| None, false).unwrap().skeleton;
        assert!((player.pose_vertices(0, 0, 0.0)[0][2] - PLAYER_FEET).abs() < 1e-4);
    }

    #[test]
    fn other_animation_names_keep_their_order() {
        let m = parse(sample_gltf("wave").as_bytes(), "x.gltf", &|_| None, false).unwrap();
        assert_eq!(m.skeleton.scenes.len(), 1);
        assert!(m.images.is_empty());
        assert!(!is_gltf(b"{\"not\": 1}"));
        assert!(parse(b"{}", "x.gltf", &|_| None, false).is_err());
    }

    #[test]
    fn base64_and_uris() {
        assert_eq!(base64("aGVsbG8=").unwrap(), b"hello");
        let read = |name: &str| (name == "models/a b.bin").then(|| vec![1, 2]);
        assert_eq!(uri_bytes("a%20b.bin", "models/", &read), Some(vec![1, 2]));
        assert_eq!(uri_bytes("../secret", "models/", &read), None);
    }

    /// `GLTF_FILE`: a real .gltf or .glb (its other files beside it).
    #[test]
    #[ignore = "needs a glTF file (GLTF_FILE)"]
    fn real_gltf_loads() {
        let path = std::path::PathBuf::from(std::env::var("GLTF_FILE").unwrap());
        let dir = path.parent().unwrap().to_path_buf();
        // Read as a player model, its files beside it.
        let read = move |name: &str| std::fs::read(dir.join(name.trim_start_matches("models/player/"))).ok();
        let name = format!("models/player/{}", path.file_name().unwrap().to_string_lossy());
        let m = parse(&std::fs::read(&path).unwrap(), &name, &read, true).unwrap();
        let s = &m.skeleton;
        println!("{} joints, {} vertices, {} surfaces, {} poses, {} scenes, {} images", s.bone_names.len(), s.vertices.len(), s.surfaces.len(), s.pose_count, s.scenes.len(), m.images.len());
        let (lo, hi) = s.pose_vertices(0, 0, 0.0).iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), p| (std::array::from_fn(|i| lo[i].min(p[i])), std::array::from_fn(|i| hi[i].max(p[i]))));
        println!("bounds {lo:?} {hi:?}");
        // A player's right hand socket faces forward (+X) in idle.
        if let Some(socket) = s.bone("bip01 r hand") {
            let idle = s.scenes.get(7).map_or(0, |s| s.first);
            let m = s.bone_matrices(idle, idle, 0.0)[socket];
            println!("right hand socket at {:?}, its forward {:?}", [m[3], m[7], m[11]], [m[0], m[4], m[8]]);
            assert!(m[0] > 0.999, "{m:?}");
        }
    }
}
