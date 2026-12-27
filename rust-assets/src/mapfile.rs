//! A Quake 3 `.map` file (a map's source, as NetRadiant or a script
//! writes it) turned straight into a [`Bsp`] the viewer draws and
//! collides with, without q3map2: the viewer's realtime mode for map
//! makers.
//!
//! What the compiler does and this does too:
//!
//! - brushes: each side's polygon is the base winding of its plane
//!   (`BaseWindingForPlane`) cut by every other side's plane, in the
//!   compiler's order; brush sides keep their planes for collision;
//! - texture coordinates of the old format (`shift rotate scale`, the
//!   axis of `TextureAxisFromPlane`, `QuakeTextureVecs`) and of brush
//!   primitives (`brushDef`, `ComputeAxisBase` and the texture matrix);
//! - patches (`patchDef2`): their control grid, as the BSP stores it;
//! - brush entities get their model (`*N`), `func_group` goes into the
//!   world, an `origin` brush sets the entity's origin and its brushes
//!   are moved by it;
//! - contents and surface flags from each shader's `surfaceparm`s
//!   ([`surface`]).
//!
//! What it does not do: no BSP tree, no visibility (each brush is a leaf
//! of its own, for the frustum test), no lightmaps (faces are lit by
//! their vertex colours: an ambient plus a sun from above, see
//! [`shade`]), no `misc_model` baked into the world, no fog, no detail
//! merging, no T-junction fixing. Doom 3 brushes and patches
//! (`brushDef3`, `patchDef3`) are skipped.

use crate::bsp::{Brush, Bsp, Face, FaceKind, Leaf, Model, Plane, Shader, Vertex};
use anyhow::{bail, Context, Result};

/// `MAX_WORLD_COORD`: how far the base winding of a plane reaches.
const WORLD_SIZE: f32 = 65536.0;
/// `ON_EPSILON`: a point this close to a plane is on it.
const ON_EPSILON: f32 = 0.1;

/// `CONTENTS_SOLID`, `CONTENTS_PLAYERCLIP`... as the compiler gives them.
const CONTENTS_SOLID: i32 = 1;
const CONTENTS_LAVA: i32 = 8;
const CONTENTS_SLIME: i32 = 16;
const CONTENTS_WATER: i32 = 32;
const CONTENTS_FOG: i32 = 64;
const CONTENTS_PLAYERCLIP: i32 = 0x10000;
const CONTENTS_MONSTERCLIP: i32 = 0x20000;
const CONTENTS_TRIGGER: i32 = 0x4000_0000;
const SURF_SLICK: i32 = 2;
const SURF_SKY: i32 = 4;
const SURF_NOIMPACT: i32 = 0x10;
const SURF_NOMARKS: i32 = 0x20;
const SURF_NODRAW: i32 = 0x80;
const SURF_NONSOLID: i32 = 0x4000;

/// A texture's contents and surface flags from its `surfaceparm`s, as
/// q3map2's `ApplySurfaceParm` sets them: solid unless `nonsolid`,
/// `trigger`, a liquid or fog; a tool texture without a shader script
/// (`common/...`) is guessed from its name.
pub fn surface(name: &str, parms: &[String]) -> (i32, i32) {
    let lower = name.to_ascii_lowercase();
    let mut parms: Vec<&str> = parms.iter().map(String::as_str).collect();
    if parms.is_empty() {
        let tool: &[&str] = match lower.rsplit('/').next().unwrap_or("") {
            "clip" | "full_clip" | "weapclip" => &["playerclip", "nodraw", "nonsolid"],
            "caulk" | "nodraw" => &["nodraw"],
            "trigger" => &["trigger", "nodraw", "nonsolid"],
            "hint" | "skip" | "areaportal" | "nodrawnonsolid" | "origin" => &["nodraw", "nonsolid"],
            "botclip" | "monsterclip" => &["monsterclip", "nodraw", "nonsolid"],
            _ => &[],
        };
        if lower.starts_with("textures/common/") {
            parms = tool.to_vec();
        }
    }
    let (mut contents, mut flags) = (CONTENTS_SOLID, 0);
    for p in parms {
        match p {
            "nonsolid" => {
                contents &= !CONTENTS_SOLID;
                flags |= SURF_NONSOLID;
            }
            "playerclip" => contents |= CONTENTS_PLAYERCLIP,
            "monsterclip" => contents |= CONTENTS_MONSTERCLIP,
            "trigger" => contents = (contents & !CONTENTS_SOLID) | CONTENTS_TRIGGER,
            "water" => contents = (contents & !CONTENTS_SOLID) | CONTENTS_WATER,
            "slime" => contents = (contents & !CONTENTS_SOLID) | CONTENTS_SLIME,
            "lava" => contents = (contents & !CONTENTS_SOLID) | CONTENTS_LAVA,
            "fog" => contents = (contents & !CONTENTS_SOLID) | CONTENTS_FOG,
            "sky" => flags |= SURF_SKY,
            "slick" => flags |= SURF_SLICK,
            "noimpact" => flags |= SURF_NOIMPACT,
            "nomarks" => flags |= SURF_NOMARKS,
            "nodraw" => flags |= SURF_NODRAW,
            _ => {}
        }
    }
    (contents, flags)
}

/// What [`compile`] asks of each texture: its contents and surface
/// flags, its image's width and height (64 by 64 when it has none),
/// whether it is drawn.
pub struct TextureInfo {
    pub contents: i32,
    pub flags: i32,
    pub size: [f32; 2],
    pub drawn: bool,
}

/// One brush side as written.
#[derive(Debug, Clone)]
struct Side {
    points: [[f32; 3]; 3],
    texture: String,
    /// The old format: shift s, t, rotation, scale s, t.
    legacy: Option<[f32; 5]>,
    /// Brush primitives: the texture matrix rows.
    matrix: Option<[[f32; 3]; 2]>,
}

#[derive(Debug, Clone)]
struct Patch {
    texture: String,
    width: usize,
    height: usize,
    /// Row-major as the BSP wants it: index `j * width + i`.
    points: Vec<[f32; 5]>,
}

#[derive(Debug, Clone, Default)]
struct Entity {
    keys: Vec<(String, String)>,
    brushes: Vec<Vec<Side>>,
    patches: Vec<Patch>,
}

impl Entity {
    fn get(&self, key: &str) -> Option<&str> {
        self.keys.iter().rev().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.as_str())
    }
}

/// The text's tokens: `{ } ( )` alone, quoted strings without their
/// quotes, words; `//` comments to the end of the line.
fn tokens(text: &str) -> Vec<String> {
    spanned_tokens(text).into_iter().map(|(t, _)| t).collect()
}

/// [`tokens`] with where each is in the text, in bytes (a quoted
/// string's quotes included).
fn spanned_tokens(text: &str) -> Vec<(String, std::ops::Range<usize>)> {
    let mut out = Vec::new();
    let mut chars = text.char_indices().peekable();
    let at = |c: Option<&(usize, char)>| c.map_or(text.len(), |(i, _)| *i);
    while let Some(&(start, c)) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else if c == '/' {
            chars.next();
            if chars.peek().map(|(_, c)| *c) == Some('/') {
                for (_, c) in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
            } else {
                let mut word = String::from('/');
                while let Some(&(_, c)) = chars.peek() {
                    if c.is_whitespace() {
                        break;
                    }
                    word.push(c);
                    chars.next();
                }
                out.push((word, start..at(chars.peek())));
            }
        } else if c == '"' {
            chars.next();
            let mut s = String::new();
            for (_, c) in chars.by_ref() {
                if c == '"' {
                    break;
                }
                s.push(c);
            }
            out.push((s, start..at(chars.peek())));
        } else if "{}()".contains(c) {
            chars.next();
            out.push((c.to_string(), start..start + 1));
        } else {
            let mut word = String::new();
            while let Some(&(_, c)) = chars.peek() {
                if c.is_whitespace() || "{}()\"".contains(c) {
                    break;
                }
                word.push(c);
                chars.next();
            }
            out.push((word, start..at(chars.peek())));
        }
    }
    out
}

struct Reader {
    tokens: Vec<String>,
    at: usize,
}

impl Reader {
    fn next(&mut self) -> Result<String> {
        let t = self.tokens.get(self.at).cloned().context("the map ends too soon")?;
        self.at += 1;
        Ok(t)
    }
    fn peek(&self) -> Option<&str> {
        self.tokens.get(self.at).map(String::as_str)
    }
    fn expect(&mut self, what: &str) -> Result<()> {
        let t = self.next()?;
        if t != what {
            bail!("{what} expected at token {}, found {t:?}", self.at);
        }
        Ok(())
    }
    fn number(&mut self) -> Result<f32> {
        let t = self.next()?;
        t.parse().with_context(|| format!("a number expected at token {}, found {t:?}", self.at))
    }
    fn vector<const N: usize>(&mut self) -> Result<[f32; N]> {
        self.expect("(")?;
        let mut v = [0.0; N];
        for x in &mut v {
            *x = self.number()?;
        }
        self.expect(")")?;
        Ok(v)
    }
    /// The rest of a line's numbers (contents, flags, value), as many as
    /// there are.
    fn skip_numbers(&mut self) {
        while self.peek().is_some_and(|t| t.parse::<f32>().is_ok()) {
            self.at += 1;
        }
    }
    /// Skip a `{ ... }` block, nested.
    fn skip_block(&mut self) -> Result<()> {
        self.expect("{")?;
        let mut depth = 1;
        while depth > 0 {
            match self.next()?.as_str() {
                "{" => depth += 1,
                "}" => depth -= 1,
                _ => {}
            }
        }
        Ok(())
    }
}

fn texture_name(t: &str) -> String {
    if t.contains('/') && !t.starts_with("textures/") {
        format!("textures/{t}")
    } else if t.starts_with("textures/") {
        t.to_string()
    } else {
        format!("textures/{t}")
    }
}

fn parse(text: &str) -> Result<Vec<Entity>> {
    let mut r = Reader { tokens: tokens(text), at: 0 };
    let mut entities = Vec::new();
    while r.peek().is_some() {
        r.expect("{")?;
        let mut e = Entity::default();
        loop {
            match r.peek().context("an entity is not closed")? {
                "}" => {
                    r.at += 1;
                    break;
                }
                "{" => {
                    r.at += 1;
                    match r.peek() {
                        Some("brushDef") => {
                            r.at += 1;
                            r.expect("{")?;
                            let mut sides = Vec::new();
                            while r.peek() != Some("}") {
                                let points = [r.vector::<3>()?, r.vector::<3>()?, r.vector::<3>()?];
                                r.expect("(")?;
                                let a = r.vector::<3>()?;
                                let b = r.vector::<3>()?;
                                r.expect(")")?;
                                let texture = texture_name(&r.next()?);
                                r.skip_numbers();
                                sides.push(Side { points, texture, legacy: None, matrix: Some([a, b]) });
                            }
                            r.expect("}")?;
                            r.expect("}")?;
                            e.brushes.push(sides);
                        }
                        Some("patchDef2") => {
                            r.at += 1;
                            r.expect("{")?;
                            let texture = texture_name(&r.next()?);
                            let size = r.vector::<5>()?;
                            let (width, height) = (size[0].max(0.0) as usize, size[1].max(0.0) as usize);
                            let mut points = vec![[0.0; 5]; width * height];
                            r.expect("(")?;
                            for i in 0..width {
                                r.expect("(")?;
                                for j in 0..height {
                                    points[j * width + i] = r.vector::<5>()?;
                                }
                                r.expect(")")?;
                            }
                            r.expect(")")?;
                            r.expect("}")?;
                            r.expect("}")?;
                            if width >= 3 && height >= 3 && width % 2 == 1 && height % 2 == 1 {
                                e.patches.push(Patch { texture, width, height, points });
                            }
                        }
                        Some("brushDef3") | Some("patchDef3") | Some("patchDef2WS") => {
                            r.at += 1;
                            r.skip_block()?;
                            r.expect("}")?;
                        }
                        _ => {
                            let mut sides = Vec::new();
                            while r.peek() != Some("}") {
                                let points = [r.vector::<3>()?, r.vector::<3>()?, r.vector::<3>()?];
                                let texture = texture_name(&r.next()?);
                                let legacy = [r.number()?, r.number()?, r.number()?, r.number()?, r.number()?];
                                r.skip_numbers();
                                sides.push(Side { points, texture, legacy: Some(legacy), matrix: None });
                            }
                            r.expect("}")?;
                            e.brushes.push(sides);
                        }
                    }
                }
                _ => {
                    let key = r.next()?;
                    let value = r.next()?;
                    e.keys.push((key, value));
                }
            }
        }
        entities.push(e);
    }
    Ok(entities)
}

type V3 = [f32; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: V3, s: f32) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn unit(a: V3) -> Option<V3> {
    let l = dot(a, a).sqrt();
    (l > 1e-9).then(|| scale(a, 1.0 / l))
}

/// `PlaneFromPoints`: the normal of (p0 - p1) x (p2 - p1).
fn plane_of(points: &[V3; 3]) -> Option<(V3, f32)> {
    let n = unit(cross(sub(points[0], points[1]), sub(points[2], points[1])))?;
    Some((n, dot(points[1], n)))
}

/// `BaseWindingForPlane`.
fn base_winding(normal: V3, dist: f32) -> Vec<V3> {
    let axis = (0..3).max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs())).unwrap_or(2);
    let mut up = if axis == 2 { [1.0, 0.0, 0.0] } else { [0.0, 0.0, 1.0] };
    up = unit(sub(up, scale(normal, dot(up, normal)))).unwrap_or([0.0, 0.0, 1.0]);
    let org = scale(normal, dist);
    let right = scale(cross(up, normal), WORLD_SIZE);
    let up = scale(up, WORLD_SIZE);
    vec![add(sub(org, right), up), add(add(org, right), up), sub(add(org, right), up), sub(sub(org, right), up)]
}

/// Keep what is behind the plane (`ChopWindingInPlace` by its flip).
fn clip_behind(w: &[V3], normal: V3, dist: f32) -> Vec<V3> {
    let d: Vec<f32> = w.iter().map(|p| dot(*p, normal) - dist).collect();
    let mut out = Vec::with_capacity(w.len() + 1);
    for i in 0..w.len() {
        let (p, dp) = (w[i], d[i]);
        let (q, dq) = (w[(i + 1) % w.len()], d[(i + 1) % w.len()]);
        if dp <= ON_EPSILON {
            out.push(p);
        }
        if (dp > ON_EPSILON && dq < -ON_EPSILON) || (dp < -ON_EPSILON && dq > ON_EPSILON) {
            let t = dp / (dp - dq);
            out.push(add(p, scale(sub(q, p), t)));
        }
    }
    out
}

/// `TextureAxisFromPlane`'s table: a plane's normal, and the texture's
/// s and t axes for it.
const BASE_AXES: [[V3; 3]; 6] = [
    [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, -1.0, 0.0]],
    [[0.0, 0.0, -1.0], [1.0, 0.0, 0.0], [0.0, -1.0, 0.0]],
    [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]],
    [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]],
    [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
    [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
];

/// `QuakeTextureVecs`: the s and t rows (axis over scale, then shift),
/// in texels.
fn quake_vecs(normal: V3, [shift_s, shift_t, rotate, scale_s, scale_t]: [f32; 5]) -> [[f32; 4]; 2] {
    let mut best = 0;
    let mut best_dot = 0.0;
    for (i, axes) in BASE_AXES.iter().enumerate() {
        let d = dot(normal, axes[0]);
        if d > best_dot {
            best_dot = d;
            best = i;
        }
    }
    let mut vecs = [BASE_AXES[best][1], BASE_AXES[best][2]];
    let (sin, cos) = match rotate {
        r if r == 0.0 => (0.0, 1.0),
        r if r == 90.0 => (1.0, 0.0),
        r if r == 180.0 => (0.0, -1.0),
        r if r == 270.0 => (-1.0, 0.0),
        r => r.to_radians().sin_cos(),
    };
    let index = |v: V3| if v[0] != 0.0 { 0 } else if v[1] != 0.0 { 1 } else { 2 };
    let (sv, tv) = (index(vecs[0]), index(vecs[1]));
    for v in &mut vecs {
        let (s, t) = (cos * v[sv] - sin * v[tv], sin * v[sv] + cos * v[tv]);
        v[sv] = s;
        v[tv] = t;
    }
    let scale_s = if scale_s == 0.0 { 1.0 } else { scale_s };
    let scale_t = if scale_t == 0.0 { 1.0 } else { scale_t };
    [
        [vecs[0][0] / scale_s, vecs[0][1] / scale_s, vecs[0][2] / scale_s, shift_s],
        [vecs[1][0] / scale_t, vecs[1][1] / scale_t, vecs[1][2] / scale_t, shift_t],
    ]
}

/// `ComputeAxisBase`: brush primitives' texture plane axes for a normal.
fn axis_base(normal: V3) -> (V3, V3) {
    let snap = |x: f32| if x.abs() < 1e-6 { 0.0 } else { x };
    let n = normal.map(snap);
    let rot_y = -n[2].atan2((n[0] * n[0] + n[1] * n[1]).sqrt());
    let rot_z = n[1].atan2(n[0]);
    ([-rot_z.sin(), rot_z.cos(), 0.0], [-rot_y.sin() * rot_z.cos(), -rot_y.sin() * rot_z.sin(), -rot_y.cos()])
}

/// A face's texture coordinates at `p`.
fn texcoord(side: &Side, normal: V3, p: V3, size: [f32; 2]) -> [f32; 2] {
    if let Some(m) = side.matrix {
        let (x, y) = axis_base(normal);
        let (u, v) = (dot(p, x), dot(p, y));
        return [m[0][0] * u + m[0][1] * v + m[0][2], m[1][0] * u + m[1][1] * v + m[1][2]];
    }
    let vecs = quake_vecs(normal, side.legacy.unwrap_or([0.0, 0.0, 0.0, 0.5, 0.5]));
    [
        (dot(p, [vecs[0][0], vecs[0][1], vecs[0][2]]) + vecs[0][3]) / size[0],
        (dot(p, [vecs[1][0], vecs[1][1], vecs[1][2]]) + vecs[1][3]) / size[1],
    ]
}

/// The light of a face without lightmaps: an ambient, plus a sun high
/// in the south west, as vertex colour (128 shows the texture as it is,
/// the renderer doubling it).
pub fn shade(normal: V3) -> [u8; 4] {
    const SUN: V3 = [-0.42, -0.30, 0.86];
    let light = 0.62 + 0.38 * dot(normal, SUN).max(0.0) - 0.12 * (-normal[2]).max(0.0);
    let c = (128.0 * light).round().clamp(0.0, 255.0) as u8;
    [c, c, c, 255]
}

/// Compile `text` (a `.map` file) into a [`Bsp`]; `texture(name)` tells
/// what each texture is. Errors: the text is not a map (a token out of
/// place, a number missing); a brush whose planes do not close is
/// skipped, as the compiler drops it.
pub fn compile(text: &str, texture: &mut dyn FnMut(&str) -> TextureInfo) -> Result<Bsp> {
    let mut entities = parse(text)?;
    if entities.first().is_none_or(|e| e.get("classname") != Some("worldspawn")) {
        bail!("the first entity is not the worldspawn");
    }
    // `func_group`: its brushes are the world's.
    let mut grouped = Vec::new();
    entities.retain_mut(|e| {
        if e.get("classname") == Some("func_group") {
            grouped.push((std::mem::take(&mut e.brushes), std::mem::take(&mut e.patches)));
            false
        } else {
            true
        }
    });
    for (b, p) in grouped {
        entities[0].brushes.extend(b);
        entities[0].patches.extend(p);
    }

    let mut bsp = Bsp::default();
    let mut shaders = Shaders { index: std::collections::HashMap::new(), infos: Vec::new(), texture };
    let mut pending = Vec::new();
    let mut entity_text = String::new();
    let mut model_count = 0;
    for e in &entities {
        let world = model_count == 0;
        let has_geometry = !e.brushes.is_empty() || !e.patches.is_empty();
        // An origin brush: the entity's origin, its brushes around it.
        let origin_brush = e.brushes.iter().find(|b| b.iter().any(|s| s.texture.eq_ignore_ascii_case("textures/common/origin")));
        let mut offset = [0.0; 3];
        let mut keys = e.keys.clone();
        if let Some(b) = origin_brush.filter(|_| !world) {
            let points: Vec<V3> = brush_windings(b).into_iter().flatten().flat_map(|(_, w)| w).collect();
            if !points.is_empty() {
                let lo = points.iter().fold([f32::MAX; 3], |m, p| std::array::from_fn(|i| m[i].min(p[i])));
                let hi = points.iter().fold([f32::MIN; 3], |m, p| std::array::from_fn(|i| m[i].max(p[i])));
                offset = std::array::from_fn(|i| ((lo[i] + hi[i]) / 2.0).round());
                keys.retain(|(k, _)| !k.eq_ignore_ascii_case("origin"));
                keys.push(("origin".into(), format!("{} {} {}", offset[0], offset[1], offset[2])));
            }
        }
        if has_geometry || world {
            if !world {
                keys.retain(|(k, _)| !k.eq_ignore_ascii_case("model"));
                keys.push(("model".into(), format!("*{model_count}")));
            }
            let first_face = bsp.faces.len();
            let first_brush = bsp.brushes.len();
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for sides in &e.brushes {
                if world || !origin_brush.is_some_and(|o| std::ptr::eq(sides, o)) {
                    add_brush(&mut bsp, sides, offset, &mut shaders, &mut pending);
                }
            }
            for p in &e.patches {
                add_patch(&mut bsp, p, offset, &mut shaders);
            }
            // The model's bounds: its faces'.
            for f in &bsp.faces[first_face..] {
                for v in &bsp.vertices[f.first_vertex as usize..(f.first_vertex + f.vertex_count) as usize] {
                    for i in 0..3 {
                        lo[i] = lo[i].min(v.position[i]);
                        hi[i] = hi[i].max(v.position[i]);
                    }
                }
            }
            if lo[0] > hi[0] {
                (lo, hi) = ([0.0; 3], [0.0; 3]);
            }
            bsp.models.push(Model {
                mins: lo,
                maxs: hi,
                first_face: first_face as i32,
                face_count: (bsp.faces.len() - first_face) as i32,
                first_brush: first_brush as i32,
                brush_count: (bsp.brushes.len() - first_brush) as i32,
            });
            model_count += 1;
        }
        entity_text.push_str("{\n");
        for (k, v) in &keys {
            entity_text.push_str(&format!("\"{k}\" \"{v}\"\n"));
        }
        entity_text.push_str("}\n");
    }
    bsp.entities = entity_text;
    // Texture coordinates need the images' sizes: done once all are known.
    let sizes: Vec<[f32; 2]> = shaders.infos.iter().map(|i| i.size).collect();
    let drawn: Vec<bool> = shaders.infos.iter().map(|i| i.drawn).collect();
    finish_texcoords(&mut bsp, &sizes, pending);
    // A leaf for each world face drawn, its bounds for the frustum test.
    let world_faces = bsp.models.first().map_or(0, |m| m.face_count as usize);
    for f in 0..world_faces {
        let face = &bsp.faces[f];
        if !drawn.get(face.shader as usize).copied().unwrap_or(false) {
            continue;
        }
        let verts = &bsp.vertices[face.first_vertex as usize..(face.first_vertex + face.vertex_count) as usize];
        let lo = verts.iter().fold([i32::MAX; 3], |m, v| std::array::from_fn(|i| m[i].min(v.position[i].floor() as i32 - 1)));
        let hi = verts.iter().fold([i32::MIN; 3], |m, v| std::array::from_fn(|i| m[i].max(v.position[i].ceil() as i32 + 1)));
        bsp.leaf_faces.push(f as i32);
        bsp.leafs.push(Leaf { cluster: 0, area: 0, mins: lo, maxs: hi, first_leaf_face: bsp.leaf_faces.len() as i32 - 1, leaf_face_count: 1 });
    }
    Ok(bsp)
}

/// The map's shaders as they are met: their index in the BSP's list.
struct Shaders<'a> {
    index: std::collections::HashMap<String, usize>,
    infos: Vec<TextureInfo>,
    texture: &'a mut dyn FnMut(&str) -> TextureInfo,
}

impl Shaders<'_> {
    fn of(&mut self, name: &str, bsp: &mut Bsp) -> usize {
        if let Some(&i) = self.index.get(&name.to_ascii_lowercase()) {
            return i;
        }
        let info = (self.texture)(name);
        bsp.shaders.push(Shader { name: name.to_string(), surface_flags: info.flags, contents: info.contents });
        self.infos.push(info);
        self.index.insert(name.to_ascii_lowercase(), bsp.shaders.len() - 1);
        bsp.shaders.len() - 1
    }
}

/// A face whose texture coordinates wait for its image's size: the
/// face, its side, the entity's offset.
type Pending = Vec<(usize, Side, V3)>;

/// The polygon of each side of a brush (`None` for a side that is not a
/// plane or is cut away), with its plane.
fn brush_windings(sides: &[Side]) -> Vec<Option<((V3, f32), Vec<V3>)>> {
    let planes: Vec<Option<(V3, f32)>> = sides.iter().map(|s| plane_of(&s.points)).collect();
    plane_windings(&planes)
}

/// Each plane's polygon on the convex brush the planes bound (what is
/// behind all of them); `None` for a plane not on it, or the later of
/// two same planes.
fn plane_windings(planes: &[Option<(V3, f32)>]) -> Vec<Option<((V3, f32), Vec<V3>)>> {
    planes
        .iter()
        .enumerate()
        .map(|(i, plane)| {
            let (n, d) = (*plane)?;
            let mut w = base_winding(n, d);
            for (j, other) in planes.iter().enumerate() {
                let Some((on, od)) = other else { continue };
                if i == j {
                    continue;
                }
                // The same plane twice: the later one is dropped.
                if dot(*on, n) > 0.999 && (od - d).abs() < 0.01 {
                    if j < i {
                        return None;
                    }
                    continue;
                }
                w = clip_behind(&w, *on, *od);
                if w.len() < 3 {
                    return None;
                }
            }
            Some(((n, d), w))
        })
        .collect()
}

fn add_brush(bsp: &mut Bsp, sides: &[Side], offset: V3, shaders: &mut Shaders, pending: &mut Pending) {
    let windings = brush_windings(sides);
    if windings.iter().filter(|w| w.is_some()).count() < 4 {
        return;
    }
    let first_side = bsp.brush_sides.len();
    let mut brush_shader = None;
    for (side, w) in sides.iter().zip(&windings) {
        let Some(((n, d), points)) = w else { continue };
        let d = d - dot(*n, offset);
        let shader = shaders.of(&side.texture, bsp);
        bsp.planes.push(Plane { normal: *n, dist: d });
        bsp.brush_sides.push(bsp.planes.len() as i32 - 1);
        bsp.brush_side_shaders.push(shader as i32);
        // The brush's contents: the first side's, unless another side
        // has more than solidity (a clip, a liquid).
        let contents = bsp.shaders[shader].contents;
        match brush_shader {
            None => brush_shader = Some(shader),
            Some(b) if contents & !CONTENTS_SOLID != 0 && bsp.shaders[b].contents & !CONTENTS_SOLID == 0 => brush_shader = Some(shader),
            _ => {}
        }
        if bsp.shaders[shader].surface_flags & SURF_NODRAW != 0 {
            continue;
        }
        let first_vertex = bsp.vertices.len();
        for p in points {
            let p = sub(*p, offset);
            // Texture coordinates wait for the image size (`pending`).
            bsp.vertices.push(Vertex { position: p, texcoord: [0.0; 2], lightmap_coord: [0.0; 2], normal: *n, color: shade(*n) });
        }
        let count = points.len();
        let first_mesh = bsp.mesh_verts.len();
        for k in 1..count - 1 {
            bsp.mesh_verts.extend_from_slice(&[0, k as i32, k as i32 + 1]);
        }
        bsp.faces.push(Face {
            shader: shader as i32,
            kind: FaceKind::Polygon,
            first_vertex: first_vertex as i32,
            vertex_count: count as i32,
            first_mesh_vert: first_mesh as i32,
            mesh_vert_count: (bsp.mesh_verts.len() - first_mesh) as i32,
            lightmap: -1,
            normal: *n,
            patch_size: [0, 0],
        });
        pending.push((bsp.faces.len() - 1, side.clone(), offset));
    }
    bsp.brushes.push(Brush { first_side: first_side as i32, side_count: (bsp.brush_sides.len() - first_side) as i32, shader: brush_shader.unwrap_or(0) as i32 });
}

fn finish_texcoords(bsp: &mut Bsp, sizes: &[[f32; 2]], pending: Pending) {
    for (face, side, offset) in pending {
        let f = bsp.faces[face];
        let size = sizes.get(f.shader as usize).copied().unwrap_or([64.0, 64.0]);
        for v in &mut bsp.vertices[f.first_vertex as usize..(f.first_vertex + f.vertex_count) as usize] {
            // Coordinates as the compiler sees the brush: before the move.
            v.texcoord = texcoord(&side, f.normal, add(v.position, offset), size);
        }
    }
}

fn add_patch(bsp: &mut Bsp, p: &Patch, offset: V3, shaders: &mut Shaders) {
    let shader = shaders.of(&p.texture, bsp);
    let first_vertex = bsp.vertices.len();
    let at = |i: usize, j: usize| {
        let q = p.points[j.min(p.height - 1) * p.width + i.min(p.width - 1)];
        [q[0], q[1], q[2]]
    };
    for j in 0..p.height {
        for i in 0..p.width {
            let q = p.points[j * p.width + i];
            // The normal from the grid's neighbours.
            let du = sub(at(i + 1, j), at(i.saturating_sub(1), j));
            let dv = sub(at(i, j + 1), at(i, j.saturating_sub(1)));
            let n = unit(cross(dv, du)).unwrap_or([0.0, 0.0, 1.0]);
            bsp.vertices.push(Vertex { position: sub([q[0], q[1], q[2]], offset), texcoord: [q[3], q[4]], lightmap_coord: [0.0; 2], normal: n, color: shade(n) });
        }
    }
    bsp.faces.push(Face {
        shader: shader as i32,
        kind: FaceKind::Patch,
        first_vertex: first_vertex as i32,
        vertex_count: (p.width * p.height) as i32,
        first_mesh_vert: 0,
        mesh_vert_count: 0,
        lightmap: -1,
        normal: [0.0, 0.0, 1.0],
        patch_size: [p.width as i32, p.height as i32],
    });
}

/// Where an entity is in a `.map` text, for editing it in place
/// ([`set_key`], [`remove_entity`], [`insert_entity`]): its bytes from
/// `{` to `}` and the line after, its keys and where each key-value pair
/// is, whether it has brushes or patches (a brush entity).
#[derive(Debug, Clone, PartialEq)]
pub struct EntitySpan {
    pub range: std::ops::Range<usize>,
    pub keys: Vec<(String, String)>,
    /// Each key's pair, from the key's opening quote to the value's
    /// closing one.
    pub pairs: Vec<std::ops::Range<usize>>,
    pub brushes: bool,
}

impl EntitySpan {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.keys.iter().rev().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.as_str())
    }
}

/// The entities of a `.map` text, in order, with where they are. Comments
/// and brushes are skipped; a text cut short ends the list.
pub fn entity_spans(text: &str) -> Vec<EntitySpan> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut depth = 0;
    let mut current: Option<EntitySpan> = None;
    let mut pending_key: Option<(String, usize)> = None;
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'"' => {
                let start = i;
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += 1;
                }
                let word = text[start + 1..i.min(b.len())].to_string();
                if depth == 1
                    && let Some(e) = &mut current
                {
                    match pending_key.take() {
                        None => pending_key = Some((word, start)),
                        Some((key, key_start)) => {
                            e.keys.push((key, word));
                            e.pairs.push(key_start..i + 1);
                        }
                    }
                }
            }
            b'{' => {
                depth += 1;
                if depth == 1 {
                    current = Some(EntitySpan { range: i..i, keys: Vec::new(), pairs: Vec::new(), brushes: false });
                } else if let Some(e) = &mut current {
                    e.brushes = true;
                }
            }
            b'}' => {
                depth -= 1;
                if depth == 0
                    && let Some(mut e) = current.take()
                {
                    let mut end = i + 1;
                    if b.get(end) == Some(&b'\r') {
                        end += 1;
                    }
                    if b.get(end) == Some(&b'\n') {
                        end += 1;
                    }
                    e.range.end = end;
                    out.push(e);
                    pending_key = None;
                }
            }
            _ => {}
        }
        i += 1;
    }
    out
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "'"))
}

/// `text` with key `key` of entity `entity` (counted from 0, the
/// worldspawn first) set to `value`, or removed for `None`: the pair is
/// changed in place, a new one goes on its own line after the `{`.
/// `None` when there is no such entity.
pub fn set_key(text: &str, entity: usize, key: &str, value: Option<&str>) -> Option<String> {
    let e = entity_spans(text).into_iter().nth(entity)?;
    let found = e.keys.iter().rposition(|(k, _)| k.eq_ignore_ascii_case(key));
    let mut out = String::with_capacity(text.len() + 64);
    match (found, value) {
        (Some(k), Some(v)) => {
            let r = e.pairs[k].clone();
            out.push_str(&text[..r.start]);
            out.push_str(&format!("{} {}", quote(&e.keys[k].0), quote(v)));
            out.push_str(&text[r.end..]);
        }
        (Some(k), None) => {
            let r = e.pairs[k].clone();
            // The whole line, when the pair is alone on it.
            let start = text[..r.start].rfind('\n').map_or(0, |n| n + 1);
            let end = text[r.end..].find('\n').map_or(text.len(), |n| r.end + n + 1);
            let alone = text[start..r.start].trim().is_empty() && text[r.end..end].trim().is_empty();
            let (start, end) = if alone { (start, end) } else { (r.start, r.end) };
            out.push_str(&text[..start]);
            out.push_str(&text[end..]);
        }
        (None, Some(v)) => {
            let at = e.range.start + 1;
            out.push_str(&text[..at]);
            out.push_str(&format!("\n{} {}", quote(key), quote(v)));
            out.push_str(&text[at..]);
        }
        (None, None) => out.push_str(text),
    }
    Some(out)
}

/// `text` without entity `entity` (not the worldspawn); `None` when
/// there is no such entity.
pub fn remove_entity(text: &str, entity: usize) -> Option<String> {
    if entity == 0 {
        return None;
    }
    let e = entity_spans(text).into_iter().nth(entity)?;
    Some(format!("{}{}", &text[..e.range.start], &text[e.range.end..]))
}

/// `text` with a new point entity of `keys` at its end; the new entity's
/// number.
pub fn insert_entity(text: &str, keys: &[(String, String)]) -> (String, usize) {
    let count = entity_spans(text).len();
    let mut out = text.to_string();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str("{\n");
    for (k, v) in keys {
        out.push_str(&format!("{} {}\n", quote(k), quote(v)));
    }
    out.push_str("}\n");
    (out, count)
}

/// A whole number when it is one, else two decimals at most: how edits
/// write numbers into a `.map`.
pub fn number(x: f32) -> String {
    let r = (x * 100.0).round() / 100.0;
    if r.fract() == 0.0 { format!("{}", r as i64) } else { format!("{r}") }
}

/// One brush side as a `.map` text has it, for editing in place.
#[derive(Debug, Clone, PartialEq)]
pub struct SideSpan {
    /// Its three plane points; the plane's normal (p0 - p1) x (p2 - p1)
    /// points out of the brush.
    pub points: [[f32; 3]; 3],
    /// Where each point's `( x y z )` is, in bytes.
    pub at: [std::ops::Range<usize>; 3],
    /// Its texture as written (no `textures/` added), and where.
    pub texture: String,
    pub texture_at: std::ops::Range<usize>,
    /// Its texture's numbers and where each is: the old format's shift
    /// s, t, rotation, scale s, t; brush primitives' matrix rows (s then
    /// t, three each).
    pub params: Vec<(f32, std::ops::Range<usize>)>,
    /// Brush primitives (else the old format).
    pub primitives: bool,
}

impl SideSpan {
    /// Its texture's numbers with the texture kept where it is on the
    /// side once its points move by `d` (texture lock): the shift (old
    /// format) or the matrix's offsets (primitives) take the move back.
    pub fn locked_params(&self, d: V3) -> Vec<f32> {
        let mut v: Vec<f32> = self.params.iter().map(|(x, _)| *x).collect();
        let Some((n, _)) = plane_of(&self.points) else { return v };
        if self.primitives && v.len() == 6 {
            let (x, y) = axis_base(n);
            let (u, w) = (dot(d, x), dot(d, y));
            v[2] -= v[0] * u + v[1] * w;
            v[5] -= v[3] * u + v[4] * w;
        } else if !self.primitives && v.len() == 5 {
            let vecs = quake_vecs(n, [v[0], v[1], v[2], v[3], v[4]]);
            v[0] -= dot(d, [vecs[0][0], vecs[0][1], vecs[0][2]]);
            v[1] -= dot(d, [vecs[1][0], vecs[1][1], vecs[1][2]]);
        }
        v
    }
}

/// One brush of a `.map` text ([`brush_spans`]): its entity (counted
/// from 0, the worldspawn first), its bytes from `{` to `}` and the line
/// after, its sides. Patches are not brushes.
#[derive(Debug, Clone, PartialEq)]
pub struct BrushSpan {
    pub entity: usize,
    pub range: std::ops::Range<usize>,
    pub sides: Vec<SideSpan>,
}

impl BrushSpan {
    /// Each side's polygon on the brush, `None` for a side that is not
    /// on it (or of three points in a line); the normal of each is its
    /// plane's, outward.
    pub fn polygons(&self) -> Vec<Option<(V3, Vec<V3>)>> {
        let planes: Vec<Option<(V3, f32)>> = self.sides.iter().map(|s| plane_of(&s.points)).collect();
        plane_windings(&planes).into_iter().map(|w| w.map(|((n, _), w)| (n, w))).collect()
    }

    /// Where a ray from `eye` along `dir` enters the brush, as a
    /// distance, and the side it enters by; `None` when it misses or
    /// the brush is behind (from inside, the side it leaves by at 0).
    pub fn ray(&self, eye: V3, dir: V3) -> Option<(f32, usize)> {
        let (mut near, mut far, mut side) = (0.0f32, f32::MAX, None);
        let mut exit = None;
        for (i, s) in self.sides.iter().enumerate() {
            let Some((n, d)) = plane_of(&s.points) else { continue };
            let (dn, dist) = (dot(dir, n), dot(eye, n) - d);
            if dn.abs() < 1e-9 {
                if dist > 0.0 {
                    return None;
                }
                continue;
            }
            let t = -dist / dn;
            if dn < 0.0 {
                if t > near || side.is_none() && dist > 0.0 {
                    near = near.max(t);
                    side = Some(i);
                }
            } else if t < far {
                far = t;
                exit = Some(i);
            }
        }
        (near <= far && far > 0.0).then_some((near, side.or(exit)?))
    }
}

/// The brushes of a `.map` text, in order; patches and Doom 3 blocks are
/// skipped, a text cut short ends the list.
pub fn brush_spans(text: &str) -> Vec<BrushSpan> {
    let t = spanned_tokens(text);
    let word = |i: usize| t.get(i).map(|(w, _)| w.as_str());
    let line_end = |mut end: usize| {
        let b = text.as_bytes();
        while b.get(end).is_some_and(|c| *c == b' ' || *c == b'\t' || *c == b'\r') {
            end += 1;
        }
        if b.get(end) == Some(&b'\n') { end + 1 } else { end }
    };
    let mut out = Vec::new();
    let (mut i, mut entity) = (0, 0);
    while i < t.len() {
        if word(i) != Some("{") {
            i += 1;
            continue;
        }
        i += 1;
        loop {
            match word(i) {
                None => return out,
                Some("}") => {
                    i += 1;
                    break;
                }
                Some("{") => {
                    let start = t[i].1.start;
                    i += 1;
                    let primitives = word(i) == Some("brushDef");
                    if matches!(word(i), Some("patchDef2" | "patchDef3" | "patchDef2WS" | "brushDef3")) {
                        // Past the block and its closing brace.
                        let mut depth = 1;
                        while depth > 0 {
                            match word(i) {
                                None => return out,
                                Some("{") => depth += 1,
                                Some("}") => depth -= 1,
                                _ => {}
                            }
                            i += 1;
                        }
                        continue;
                    }
                    if primitives {
                        i += 2;
                    }
                    let mut sides = Vec::new();
                    while word(i) == Some("(") {
                        let mut points = [[0.0; 3]; 3];
                        let mut at = [0..0, 0..0, 0..0];
                        for k in 0..3 {
                            if word(i) != Some("(") || word(i + 4) != Some(")") {
                                return out;
                            }
                            for (x, j) in points[k].iter_mut().zip(1..4) {
                                *x = word(i + j).and_then(|w| w.parse().ok()).unwrap_or(0.0);
                            }
                            at[k] = t[i].1.start..t[i + 4].1.end;
                            i += 5;
                        }
                        let mut params = Vec::new();
                        let mut number_at = |i: usize| {
                            if let Some(x) = word(i).and_then(|w| w.parse::<f32>().ok()) {
                                params.push((x, t[i].1.clone()));
                            }
                        };
                        // The texture matrix of brush primitives.
                        if primitives && word(i) == Some("(") {
                            let mut depth = 0;
                            loop {
                                match word(i) {
                                    None => return out,
                                    Some("(") => depth += 1,
                                    Some(")") => depth -= 1,
                                    _ => number_at(i),
                                }
                                i += 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                        }
                        let texture = word(i).unwrap_or_default().to_string();
                        let texture_at = t.get(i).map_or(0..0, |t| t.1.clone());
                        i += 1;
                        if !primitives {
                            for k in 0..5 {
                                number_at(i + k);
                            }
                        }
                        while word(i).is_some_and(|w| w != "(" && w != "}") {
                            i += 1;
                        }
                        sides.push(SideSpan { points, at, texture, texture_at, params, primitives });
                    }
                    if word(i) != Some("}") {
                        return out;
                    }
                    i += 1;
                    if primitives {
                        if word(i) != Some("}") {
                            return out;
                        }
                        i += 1;
                    }
                    out.push(BrushSpan { entity, range: start..line_end(t[i - 1].1.end), sides });
                }
                Some(_) => i += 2,
            }
        }
        entity += 1;
    }
    out
}

/// The text of `brush` with each side's points and texture numbers as
/// `side(k, side)` gives them (`None`: the numbers as they are).
fn rewritten_brush(text: &str, brush: &BrushSpan, side: &dyn Fn(usize, &SideSpan) -> ([V3; 3], Option<Vec<f32>>)) -> String {
    let mut out = String::new();
    let mut at = brush.range.start;
    for (k, s) in brush.sides.iter().enumerate() {
        let (points, params) = side(k, s);
        let mut edits: Vec<(std::ops::Range<usize>, String)> = points.iter().zip(&s.at).map(|(p, r)| (r.clone(), format!("( {} {} {} )", number(p[0]), number(p[1]), number(p[2])))).collect();
        for ((old, r), new) in s.params.iter().zip(params.unwrap_or_default()) {
            if new != *old {
                // A matrix's numbers are small: more decimals.
                let new = if s.primitives { format!("{}", (new as f64 * 1e6).round() / 1e6) } else { number(new) };
                edits.push((r.clone(), new));
            }
        }
        edits.sort_by_key(|(r, _)| r.start);
        for (r, new) in edits {
            out.push_str(&text[at..r.start]);
            out.push_str(&new);
            at = r.end;
        }
    }
    out.push_str(&text[at..brush.range.end]);
    out
}

/// The text of `brush` with side `k`'s points moved by `delta(k)`, its
/// texture kept in place ([`SideSpan::locked_params`]).
pub fn moved_brush(text: &str, brush: &BrushSpan, delta: &dyn Fn(usize) -> V3) -> String {
    rewritten_brush(text, brush, &|k, s| {
        let d = delta(k);
        (s.points.map(|p| add(p, d)), (d != [0.0; 3]).then(|| s.locked_params(d)))
    })
}

/// `p` turned `quarters` quarter turns (counter-clockwise seen from
/// above) about the vertical through `centre`.
fn quarter_turn(p: V3, centre: V3, quarters: i32) -> V3 {
    let (mut x, mut y) = (p[0] - centre[0], p[1] - centre[1]);
    for _ in 0..quarters.rem_euclid(4) {
        (x, y) = (-y, x);
    }
    [centre[0] + x, centre[1] + y, p[2]]
}

/// `text` with `brush` turned `quarters` quarter turns about the
/// vertical through `centre`, its textures turned with it: exactly for
/// brush primitives; for the old format by the rotation and scale signs
/// that give the turned axes (left as they are when none does).
pub fn turn_brush(text: &str, brush: &BrushSpan, centre: V3, quarters: i32) -> String {
    let turn = |v: V3| quarter_turn(v, [0.0; 3], quarters);
    let turned = rewritten_brush(text, brush, &|_, s| {
        let points = s.points.map(|p| quarter_turn(p, centre, quarters));
        let old: Vec<f32> = s.params.iter().map(|(x, _)| *x).collect();
        let (Some((n, _)), Some((m, _))) = (plane_of(&s.points), plane_of(&points)) else { return (points, None) };
        let params = if s.primitives && old.len() == 6 {
            // The old axes turned, in the new plane's axes.
            let ((x, y), (x2, y2)) = (axis_base(n), axis_base(m));
            let (rx, ry) = (turn(x), turn(y));
            let mut v = old.clone();
            for row in [0, 3] {
                let (a, b, c) = (old[row], old[row + 1], old[row + 2]);
                v[row] = a * dot(rx, x2) + b * dot(ry, x2);
                v[row + 1] = a * dot(rx, y2) + b * dot(ry, y2);
                v[row + 2] = c - a * dot(centre, rx) - b * dot(centre, ry) + a * dot(centre, x) + b * dot(centre, y);
            }
            Some(v)
        } else if !s.primitives && old.len() == 5 {
            let vecs = quake_vecs(n, [old[0], old[1], old[2], old[3], old[4]]);
            let want = [turn([vecs[0][0], vecs[0][1], vecs[0][2]]), turn([vecs[1][0], vecs[1][1], vecs[1][2]])];
            let close = |a: V3, b: V3| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-4);
            let mut found = None;
            // The scales' signs as they were first, then the fewest flips.
            'search: for (fs, ft) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
                for r in 0..4 {
                    let rotate = (old[2] + 90.0 * r as f32).rem_euclid(360.0);
                    let v = quake_vecs(m, [0.0, 0.0, rotate, old[3] * fs, old[4] * ft]);
                    let (v0, v1) = ([v[0][0], v[0][1], v[0][2]], [v[1][0], v[1][1], v[1][2]]);
                    if close(v0, want[0]) && close(v1, want[1]) {
                        // The shift that keeps the turn's centre's texel.
                        let (s0, s1) = ([vecs[0][0], vecs[0][1], vecs[0][2]], [vecs[1][0], vecs[1][1], vecs[1][2]]);
                        let shift_s = old[0] + dot(s0, centre) - dot(want[0], centre);
                        let shift_t = old[1] + dot(s1, centre) - dot(want[1], centre);
                        found = Some(vec![shift_s, shift_t, rotate, old[3] * fs, old[4] * ft]);
                        break 'search;
                    }
                }
            }
            found
        } else {
            None
        };
        (points, params)
    });
    format!("{}{}{}", &text[..brush.range.start], turned, &text[brush.range.end..])
}

/// `text` with `brush` moved: side `k`'s points by `delta(k)` (all by
/// the same to move it, one side's along its normal to resize it).
pub fn move_brush(text: &str, brush: &BrushSpan, delta: &dyn Fn(usize) -> V3) -> String {
    format!("{}{}{}", &text[..brush.range.start], moved_brush(text, brush, delta), &text[brush.range.end..])
}

/// `text` with the sides `sides` of `brush` given `texture` (a name
/// without `textures/`; added back on a side that had it written).
pub fn retexture(text: &str, brush: &BrushSpan, sides: &[usize], texture: &str) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    let mut at = 0;
    for (k, side) in brush.sides.iter().enumerate() {
        if !sides.contains(&k) || side.texture_at.is_empty() {
            continue;
        }
        let name = texture.trim_start_matches("textures/");
        let name = if side.texture.starts_with("textures/") { format!("textures/{name}") } else { name.to_string() };
        out.push_str(&text[at..side.texture_at.start]);
        out.push_str(&name);
        at = side.texture_at.end;
    }
    out.push_str(&text[at..]);
    out
}

/// `text` without `brush`.
pub fn remove_brush(text: &str, brush: &BrushSpan) -> String {
    format!("{}{}", &text[..brush.range.start], &text[brush.range.end..])
}

/// `text` with `brush_text` (a whole `{ ... }` brush) at the end of
/// entity `entity`, before its closing brace; `None` when there is no
/// such entity.
pub fn insert_brush(text: &str, entity: usize, brush_text: &str) -> Option<String> {
    let e = entity_spans(text).into_iter().nth(entity)?;
    let close = text[..e.range.end].rfind('}')?;
    let mut out = String::with_capacity(text.len() + brush_text.len() + 1);
    out.push_str(&text[..close]);
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(brush_text);
    if !brush_text.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&text[close..]);
    Some(out)
}

/// A box brush from `lo` to `hi` in the old format, `texture` (as a
/// `.map` writes it, without `textures/`) at half scale on every side.
pub fn box_brush(lo: V3, hi: V3, texture: &str) -> String {
    let side = |n: V3, p: V3| {
        let helper = if n[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
        let u = unit(cross(helper, n)).unwrap_or([1.0, 0.0, 0.0]);
        let v = cross(n, u);
        let p0 = add(p, scale(u, 64.0));
        let p2 = add(p, scale(v, 64.0));
        let f = |v: V3| format!("( {} {} {} )", number(v[0]), number(v[1]), number(v[2]));
        format!("{} {} {} {texture} 0 0 0 0.5 0.5 0 0 0\n", f(p0), f(p), f(p2))
    };
    format!(
        "{{\n{}{}{}{}{}{}}}\n",
        side([0.0, 0.0, 1.0], hi),
        side([0.0, 0.0, -1.0], lo),
        side([1.0, 0.0, 0.0], hi),
        side([-1.0, 0.0, 0.0], lo),
        side([0.0, 1.0, 0.0], hi),
        side([0.0, -1.0, 0.0], lo)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(name: &str) -> TextureInfo {
        let (contents, flags) = surface(name, &[]);
        TextureInfo { contents, flags, size: [64.0, 64.0], drawn: flags & SURF_NODRAW == 0 }
    }

    fn cube(lo: V3, hi: V3, tex: &str) -> String {
        box_brush(lo, hi, tex)
    }

    #[test]
    fn brushes_are_found_moved_resized_and_removed() {
        let prim = "{\nbrushDef\n{\n( 0 0 64 ) ( 0 64 64 ) ( 64 0 64 ) ( ( 0.01 0 0 ) ( 0 0.01 0 ) ) a/b 0 0 0\n}\n}\n";
        let text = format!(
            "// c\n{{\n\"classname\" \"worldspawn\"\n{}{{\npatchDef2\n{{\nx\n( 3 3 0 0 0 )\n(\n( ( 0 0 0 0 0 ) ( 0 0 0 0 0 ) ( 0 0 0 0 0 ) )\n( ( 0 0 0 0 0 ) ( 0 0 0 0 0 ) ( 0 0 0 0 0 ) )\n( ( 0 0 0 0 0 ) ( 0 0 0 0 0 ) ( 0 0 0 0 0 ) )\n)\n}}\n}}\n{prim}}}\n{{\n\"classname\" \"func_door\"\n{}}}\n",
            box_brush([-64.0, -64.0, -16.0], [64.0, 64.0, 0.0], "base/floor"),
            box_brush([0.0, 0.0, 0.0], [8.0, 8.0, 8.0], "door")
        );
        let b = brush_spans(&text);
        assert_eq!(b.len(), 3);
        assert_eq!((b[0].entity, b[1].entity, b[2].entity), (0, 0, 1));
        assert_eq!(b[0].sides.len(), 6);
        assert_eq!(b[1].sides[0].texture, "a/b");
        assert_eq!(&text[b[1].range.clone()], prim);
        // The floor: six polygons of four corners; aimed at from above,
        // entered by its top at 100 units.
        assert!(b[0].polygons().iter().all(|p| p.as_ref().is_some_and(|(_, w)| w.len() == 4)));
        let (t, side) = b[0].ray([0.0, 0.0, 100.0], [0.0, 0.0, -1.0]).unwrap();
        assert_eq!((t, b[0].sides[side].points[1][2]), (100.0, 0.0));
        assert!(b[0].ray([0.0, 0.0, 100.0], [0.0, 0.0, 1.0]).is_none());
        // Moved up 8: still the same brush, its box 8 higher; the rest as
        // written.
        let moved = move_brush(&text, &b[0], &|_| [0.0, 0.0, 8.0]);
        let m = brush_spans(&moved);
        assert_eq!(m.len(), 3);
        assert_eq!(compile(&moved, &mut info).unwrap().models[0].maxs, [64.0, 64.0, 8.0]);
        assert!(moved.starts_with("// c\n"));
        // Its top pushed up 16 more.
        let top = side;
        let taller = move_brush(&moved, &m[0], &|k| if k == top { [0.0, 0.0, 16.0] } else { [0.0; 3] });
        assert_eq!(compile(&taller, &mut info).unwrap().models[0].mins[2], -8.0);
        assert_eq!(compile(&taller, &mut info).unwrap().models[0].maxs[2], 24.0);
        // Removed, then a box added to the door.
        let fewer = remove_brush(&text, &b[1]);
        assert_eq!(brush_spans(&fewer).len(), 2);
        let more = insert_brush(&fewer, 1, &box_brush([16.0; 3], [24.0; 3], "door")).unwrap();
        let more = brush_spans(&more);
        assert_eq!((more.len(), more[2].entity), (3, 1));
        assert_eq!(number(0.5), "0.5");
        // Its sides given another texture: one, then all.
        let one = retexture(&text, &b[0], &[0], "base/wall");
        assert_eq!(brush_spans(&one)[0].sides.iter().filter(|s| s.texture == "base/wall").count(), 1);
        let all = retexture(&text, &b[1], &[0], "textures/base/wall");
        assert_eq!(brush_spans(&all)[1].sides[0].texture, "base/wall");
        assert_eq!(all.len(), text.len() + 6);
    }

    #[test]
    fn turned_brushes_turn_their_textures() {
        let prim = "{\nbrushDef\n{\n( 0 0 64 ) ( 0 64 64 ) ( 64 0 64 ) ( ( 0.01 0.002 0.1 ) ( -0.003 0.02 0.2 ) ) a/b 0 0 0\n( 0 0 0 ) ( 64 0 0 ) ( 0 64 0 ) ( ( 0.01 0 0 ) ( 0 0.01 0 ) ) a/b 0 0 0\n( 0 0 0 ) ( 0 0 64 ) ( 64 0 64 ) ( ( 0.01 0 0.3 ) ( 0 0.01 0 ) ) a/b 0 0 0\n( 64 64 0 ) ( 64 64 64 ) ( 0 64 64 ) ( ( 0.01 0 0 ) ( 0 0.01 0 ) ) a/b 0 0 0\n( 0 0 0 ) ( 0 64 0 ) ( 0 64 64 ) ( ( 0.01 0 0 ) ( 0 0.01 0.5 ) ) a/b 0 0 0\n( 64 64 0 ) ( 64 0 0 ) ( 64 0 64 ) ( ( 0.01 0 0 ) ( 0 0.01 0 ) ) a/b 0 0 0\n}\n}\n";
        let old = box_brush([0.0, 0.0, 0.0], [64.0, 32.0, 48.0], "base/floor").replacen("0 0 0 0.5 0.5", "5 -3 30 0.5 0.25", 1).replacen("0 0 0 0.5 0.5", "7 9 0 0.5 -0.25", 2);
        for brush in [old.as_str(), prim] {
            let text = format!("{{\n\"classname\" \"worldspawn\"\n{brush}}}\n");
            let centre = [24.0, 8.0, 0.0];
            for quarters in 1..4 {
                let turned = turn_brush(&text, &brush_spans(&text)[0], centre, quarters);
                let (a, b) = (compile(&text, &mut info).unwrap(), compile(&turned, &mut info).unwrap());
                assert_eq!(b.faces.len(), 6);
                // Each corner, turned, has the texture coordinates it had.
                for (f, g) in a.faces.iter().zip(&b.faces) {
                    for k in 0..f.vertex_count as usize {
                        let v = &a.vertices[f.first_vertex as usize + k];
                        let q = quarter_turn(v.position, centre, quarters);
                        let w = b.vertices[g.first_vertex as usize..][..g.vertex_count as usize].iter().find(|w| (0..3).all(|c| (w.position[c] - q[c]).abs() < 1e-3)).unwrap();
                        for c in 0..2 {
                            let diff = v.texcoord[c] - w.texcoord[c];
                            assert!((diff - diff.round()).abs() < 1e-3, "{quarters} {brush}: {:?} vs {:?}", v.texcoord, w.texcoord);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn moved_brushes_keep_their_textures_in_place() {
        let prim = "{\nbrushDef\n{\n( 0 0 64 ) ( 0 64 64 ) ( 64 0 64 ) ( ( 0.01 0.002 0.1 ) ( -0.003 0.02 0.2 ) ) a/b 0 0 0\n( 0 0 0 ) ( 64 0 0 ) ( 0 64 0 ) ( ( 0.01 0 0 ) ( 0 0.01 0 ) ) a/b 0 0 0\n( 0 0 0 ) ( 0 0 64 ) ( 64 0 64 ) ( ( 0.01 0 0 ) ( 0 0.01 0 ) ) a/b 0 0 0\n( 64 64 0 ) ( 64 64 64 ) ( 0 64 64 ) ( ( 0.01 0 0 ) ( 0 0.01 0 ) ) a/b 0 0 0\n( 0 0 0 ) ( 0 64 0 ) ( 0 64 64 ) ( ( 0.01 0 0 ) ( 0 0.01 0 ) ) a/b 0 0 0\n( 64 64 0 ) ( 64 0 0 ) ( 64 0 64 ) ( ( 0.01 0 0 ) ( 0 0.01 0 ) ) a/b 0 0 0\n}\n}\n";
        let old = box_brush([0.0; 3], [64.0; 3], "base/floor").replacen("0 0 0 0.5 0.5", "5 -3 30 0.5 0.25", 1);
        for brush in [old.as_str(), prim] {
            let text = format!("{{\n\"classname\" \"worldspawn\"\n{brush}}}\n");
            let d = [24.0, -40.0, 16.0];
            let moved = move_brush(&text, &brush_spans(&text)[0], &|_| d);
            let (a, b) = (compile(&text, &mut info).unwrap(), compile(&moved, &mut info).unwrap());
            assert_eq!(a.faces.len(), 6);
            // Each corner, moved, has the texture coordinates it had.
            for (f, g) in a.faces.iter().zip(&b.faces) {
                for k in 0..f.vertex_count as usize {
                    let (v, w) = (&a.vertices[f.first_vertex as usize + k], &b.vertices[g.first_vertex as usize + k]);
                    assert_eq!(add(v.position, d), w.position);
                    for c in 0..2 {
                        let diff = v.texcoord[c] - w.texcoord[c];
                        // The same, or a whole number of repeats off.
                        assert!((diff - diff.round()).abs() < 1e-3, "{brush}: {:?} vs {:?}", v.texcoord, w.texcoord);
                    }
                }
            }
        }
    }

    #[test]
    fn a_box_becomes_six_faces_and_a_solid_brush() {
        let text = format!("// a comment\n{{\n\"classname\" \"worldspawn\"\n{}}}\n{{\n\"classname\" \"info_player_deathmatch\"\n\"origin\" \"0 0 64\"\n}}\n", cube([-64.0, -64.0, -16.0], [64.0, 64.0, 0.0], "base/floor"));
        let bsp = compile(&text, &mut info).unwrap();
        assert_eq!(bsp.faces.len(), 6);
        assert_eq!(bsp.brushes.len(), 1);
        assert_eq!(bsp.brushes[0].side_count, 6);
        assert_eq!(bsp.shaders[0].name, "textures/base/floor");
        assert_eq!(bsp.shaders[0].contents, CONTENTS_SOLID);
        assert_eq!(bsp.models.len(), 1);
        assert_eq!(bsp.models[0].mins, [-64.0, -64.0, -16.0]);
        assert_eq!(bsp.models[0].maxs, [64.0, 64.0, 0.0]);
        // The top face: four corners at z 0, wound as the compiler winds,
        // clockwise seen from the front (above): (b - a) x (c - a) of its
        // triangles points down, as in a compiled map.
        let top = bsp.faces.iter().find(|f| f.normal == [0.0, 0.0, 1.0]).unwrap();
        assert_eq!(top.vertex_count, 4);
        let v = |k: i32| bsp.vertices[(top.first_vertex + bsp.mesh_verts[(top.first_mesh_vert + k) as usize]) as usize].position;
        let n = cross(sub(v(1), v(0)), sub(v(2), v(0)));
        assert!(bsp.vertices[top.first_vertex as usize..][..4].iter().all(|v| v.position[2] == 0.0));
        assert!(n[2] < 0.0);
        // Texture: 0.5 scale on a 64 texture, the floor's s along x.
        let corner = bsp.vertices[top.first_vertex as usize..][..4].iter().find(|v| v.position[0] == 64.0 && v.position[1] == 64.0).unwrap();
        assert_eq!(corner.texcoord, [2.0, -2.0]);
        // The entities keep their keys; a leaf for each face.
        assert!(bsp.entities.contains("\"classname\" \"info_player_deathmatch\""));
        assert_eq!(bsp.leafs.len(), 6);
    }

    #[test]
    fn brush_entities_get_their_models_and_origin_brushes_move_them() {
        let text = format!(
            "{{\n\"classname\" \"worldspawn\"\n{}}}\n{{\n\"classname\" \"func_group\"\n{}}}\n{{\n\"classname\" \"func_door\"\n{}{}}}\n",
            cube([0.0; 3], [8.0; 3], "a"),
            cube([16.0, 0.0, 0.0], [24.0, 8.0, 8.0], "a"),
            cube([100.0, 0.0, 0.0], [116.0, 16.0, 16.0], "b"),
            cube([104.0, 4.0, 4.0], [112.0, 12.0, 12.0], "common/origin"),
        );
        let bsp = compile(&text, &mut info).unwrap();
        // The group's brush is the world's; the door is model 1, around
        // its origin brush's centre.
        assert_eq!(bsp.models.len(), 2);
        assert_eq!(bsp.models[0].brush_count, 2);
        assert_eq!(bsp.models[1].brush_count, 1);
        assert!(bsp.entities.contains("\"model\" \"*1\""), "{}", bsp.entities);
        assert!(bsp.entities.contains("\"origin\" \"108 8 8\""), "{}", bsp.entities);
        assert_eq!(bsp.models[1].mins, [-8.0, -8.0, -8.0]);
        assert!(!bsp.entities.contains("func_group"));
    }

    #[test]
    fn tool_textures_and_surfaceparms_give_contents() {
        assert_eq!(surface("textures/common/clip", &[]), (CONTENTS_PLAYERCLIP, SURF_NODRAW | SURF_NONSOLID));
        assert_eq!(surface("textures/liquids/water", &["water".into(), "trans".into()]).0, CONTENTS_WATER);
        assert_eq!(surface("textures/x/sky", &["sky".into(), "noimpact".into()]), (CONTENTS_SOLID, SURF_SKY | SURF_NOIMPACT));
        // A clip brush hides its faces.
        let text = format!("{{\n\"classname\" \"worldspawn\"\n{}}}\n", cube([0.0; 3], [8.0; 3], "common/clip"));
        let bsp = compile(&text, &mut info).unwrap();
        assert_eq!(bsp.faces.len(), 0);
        assert_eq!(bsp.shaders[bsp.brushes[0].shader as usize].contents, CONTENTS_PLAYERCLIP);
    }

    #[test]
    fn brush_primitives_and_patches_are_read() {
        let text = "{\n\"classname\" \"worldspawn\"\n{\nbrushDef\n{\n\
( 0 64 64 ) ( 64 0 64 ) ( 0 0 64 ) ( ( 0.015625 0 0 ) ( 0 0.015625 0 ) ) a/b 0 0 0\n\
( 64 0 0 ) ( 0 64 0 ) ( 0 0 0 ) ( ( 0.015625 0 0 ) ( 0 0.015625 0 ) ) a/b 0 0 0\n\
( 0 0 64 ) ( 64 0 0 ) ( 0 0 0 ) ( ( 0.015625 0 0 ) ( 0 0.015625 0 ) ) a/b 0 0 0\n\
( 64 64 0 ) ( 0 64 64 ) ( 0 64 0 ) ( ( 0.015625 0 0 ) ( 0 0.015625 0 ) ) a/b 0 0 0\n\
( 0 64 0 ) ( 0 0 64 ) ( 0 0 0 ) ( ( 0.015625 0 0 ) ( 0 0.015625 0 ) ) a/b 0 0 0\n\
( 64 0 64 ) ( 64 64 0 ) ( 64 0 0 ) ( ( 0.015625 0 0 ) ( 0 0.015625 0 ) ) a/b 0 0 0\n\
}\n}\n{\npatchDef2\n{\ncurve\n( 3 3 0 0 0 )\n(\n\
( ( 0 0 0 0 0 ) ( 0 32 16 0 0.5 ) ( 0 64 0 0 1 ) )\n\
( ( 32 0 0 0.5 0 ) ( 32 32 16 0.5 0.5 ) ( 32 64 0 0.5 1 ) )\n\
( ( 64 0 0 1 0 ) ( 64 32 16 1 0.5 ) ( 64 64 0 1 1 ) )\n)\n}\n}\n}\n";
        let bsp = compile(text, &mut info).unwrap();
        assert_eq!(bsp.brushes.len(), 1);
        let patch = bsp.faces.iter().find(|f| f.kind == FaceKind::Patch).unwrap();
        assert_eq!(patch.patch_size, [3, 3]);
        // Row-major by width: the second vertex is the second column's
        // first point.
        assert_eq!(bsp.vertices[patch.first_vertex as usize + 1].position, [32.0, 0.0, 0.0]);
        assert_eq!(bsp.vertices[patch.first_vertex as usize + 1].texcoord, [0.5, 0.0]);
        assert_eq!(bsp.faces.iter().filter(|f| f.kind == FaceKind::Polygon).count(), 6);
    }

    #[test]
    fn entities_are_edited_in_place() {
        let text = "// made by hand\n{\n\"classname\" \"worldspawn\"\n{\n( 0 0 0 ) ( 1 0 0 ) ( 0 1 0 ) a 0 0 0 1 1 0 0 0\n}\n}\n{\n\"classname\" \"light\"\n\"origin\" \"1 2 3\" // lamp\n}\n";
        let spans = entity_spans(text);
        assert_eq!(spans.len(), 2);
        assert!(spans[0].brushes && !spans[1].brushes);
        assert_eq!(spans[1].get("origin"), Some("1 2 3"));
        // A key changed keeps the rest of the line; a new one gets its
        // own line; one removed goes with its line when alone on it.
        let moved = set_key(text, 1, "origin", Some("8 8 8")).unwrap();
        assert!(moved.contains("\"origin\" \"8 8 8\" // lamp"), "{moved}");
        let lit = set_key(&moved, 1, "light", Some("300")).unwrap();
        assert_eq!(entity_spans(&lit)[1].get("light"), Some("300"));
        let dark = set_key(&lit, 1, "light", None).unwrap();
        assert_eq!(dark, moved);
        assert!(set_key(text, 5, "a", Some("b")).is_none());
        // Removed, added; the worldspawn stays.
        assert!(remove_entity(text, 0).is_none());
        let gone = remove_entity(text, 1).unwrap();
        assert_eq!(entity_spans(&gone).len(), 1);
        let (added, n) = insert_entity(&gone, &[("classname".into(), "item_health_mega".into()), ("origin".into(), "0 0 32".into())]);
        assert_eq!(n, 1);
        assert_eq!(entity_spans(&added)[1].get("classname"), Some("item_health_mega"));
        assert!(compile(&added, &mut info).is_ok());
    }

    #[test]
    fn broken_maps_are_refused() {
        assert!(compile("{ \"classname\" \"worldspawn\" ", &mut info).is_err());
        assert!(compile("{ \"classname\" \"light\" }", &mut info).is_err());
        assert!(compile("{ \"classname\" \"worldspawn\" { ( 0 0 0 ) ( 1 0 0 ) foo } }", &mut info).is_err());
    }
}
