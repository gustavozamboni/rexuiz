//! Wavefront OBJ models, read as DarkPlacesRM's `Mod_OBJ_Load` does
//! (`model_brush.c`), into an [`Md3`] of one frame so the MD3 paths
//! (skins, drawing, bounds) take them as they are.
//!
//! Compatibility, with `mod_obj_orientation 1` (the engine's default):
//! - a position or normal `x y z` is `x z y` in the game (the file's Y
//!   is up), and each polygon is cut in a fan `first, previous, current`
//!   (the winding turned with the axes);
//! - a texture's `v` is `1 - v`;
//! - one surface per `usemtl` name, in the order first used, named after
//!   it (`silver.tga`): a `<model>_<skin>.skin` maps those names to
//!   images; faces before any `usemtl` use the model's own name;
//! - a negative index counts from the end; an index out of range leaves
//!   the corner at zero; a missing normal is zero, as in the engine (the
//!   drawing lights such a face flat: see [`parse`]);
//! - `o` and `g` (sub-models) are ignored: the engine draws them all.
//!
//! The engine tells an OBJ by its `.obj` extension ([`is_obj_name`]),
//! not by its content.

use crate::md3::{Md3, Surface};
use anyhow::{Result, ensure};

/// Whether `path` names an OBJ model: by extension, any case, as
/// `Mod_LoadModel`.
pub fn is_obj_name(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("obj"))
}

/// Parse an OBJ's text. `name` is the model's path, the surface name of
/// faces before any `usemtl`. Corners alike (position, texture
/// coordinate and normal) are shared within a surface. A face without
/// normals in the file gets its plane's, so it is not drawn black
/// (beyond the engine, which leaves them zero).
pub fn parse(data: &[u8], name: &str) -> Result<Md3> {
    let text = String::from_utf8_lossy(data);
    // Index 0 is the engine's "none": a zero entry.
    let (mut v, mut vt, mut vn) = (vec![[0.0f32; 3]], vec![[0.0f32; 2]], vec![[0.0f32; 3]]);
    // Per surface: its name and its triangles' corners.
    type Corner = ([f32; 3], [f32; 2], [f32; 3], bool);
    let mut surfaces: Vec<(String, Vec<[Corner; 3]>)> = Vec::new();
    let mut current: Option<usize> = None;
    let float = |s: Option<&str>| s.and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
    for line in text.lines() {
        let mut words = line.split_whitespace();
        match words.next() {
            Some("v") => {
                let (x, y, z) = (float(words.next()), float(words.next()), float(words.next()));
                v.push([x, z, y]);
            }
            Some("vt") => {
                let (s, t) = (float(words.next()), float(words.next()));
                vt.push([s, 1.0 - t]);
            }
            Some("vn") => {
                let (x, y, z) = (float(words.next()), float(words.next()), float(words.next()));
                vn.push([x, z, y]);
            }
            Some("usemtl") => {
                let material = words.next().unwrap_or("").to_string();
                current = Some(surfaces.iter().position(|(n, _)| *n == material).unwrap_or_else(|| {
                    surfaces.push((material, Vec::new()));
                    surfaces.len() - 1
                }));
            }
            Some("f") => {
                let s = *current.get_or_insert_with(|| {
                    surfaces.push((name.to_string(), Vec::new()));
                    surfaces.len() - 1
                });
                // `atoi` of each part of `v/vt/vn`; negative from the end.
                let index = |part: Option<&str>, count: usize| -> Option<usize> {
                    let digits: String = part?.chars().take_while(|c| c.is_ascii_digit() || *c == '-').collect();
                    let i: i64 = digits.parse().ok()?;
                    let i = if i < 0 { count as i64 + i } else { i };
                    (0..count as i64).contains(&i).then_some(i as usize)
                };
                let corners: Vec<Corner> = words
                    .map(|w| {
                        let mut parts = w.split('/');
                        let (a, b, c) = (parts.next(), parts.next(), parts.next());
                        let n = index(c, vn.len());
                        (index(a, v.len()).map_or([0.0; 3], |i| v[i]), index(b, vt.len()).map_or([0.0; 2], |i| vt[i]), n.map_or([0.0; 3], |i| vn[i]), n.is_some_and(|i| i > 0))
                    })
                    .collect();
                for k in 2..corners.len() {
                    surfaces[s].1.push([corners[0], corners[k - 1], corners[k]]);
                }
            }
            _ => {}
        }
    }
    ensure!(surfaces.iter().any(|(_, t)| !t.is_empty()), "no faces in the OBJ file");
    let mut out = Vec::new();
    for (surface_name, triangles) in surfaces {
        if triangles.is_empty() {
            continue;
        }
        let mut positions = Vec::new();
        let mut normals = Vec::new();
        let mut texcoords = Vec::new();
        let mut shared = std::collections::HashMap::new();
        let mut indices = Vec::with_capacity(triangles.len());
        for corners in triangles {
            // The plane's normal for corners without their own.
            let [a, b, c] = corners.map(|k| k.0);
            let (e1, e2) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
            let cross = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
            let length = (cross[0] * cross[0] + cross[1] * cross[1] + cross[2] * cross[2]).sqrt();
            // The axes swapped mirror the file: its counter-clockwise
            // front reads clockwise here, the engine's front.
            let plane = if length > 0.0 { cross.map(|x| -x / length) } else { [0.0, 0.0, 1.0] };
            let mut triangle = [0u32; 3];
            for (k, (p, t, n, has_normal)) in corners.into_iter().enumerate() {
                let n = if has_normal { n } else { plane };
                let key = (p.map(f32::to_bits), t.map(f32::to_bits), n.map(f32::to_bits));
                triangle[k] = *shared.entry(key).or_insert_with(|| {
                    positions.push(p);
                    normals.push(n);
                    texcoords.push(t);
                    positions.len() as u32 - 1
                });
            }
            indices.push(triangle);
        }
        out.push(Surface { shader: surface_name.clone(), name: surface_name, triangles: indices, texcoords, positions: vec![positions], normals: vec![normals] });
    }
    Ok(Md3 { frame_count: 1, surfaces: out })
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUAD: &str = "# a test\nmtllib x.mtl\no thing_Cube.001\nv 0 0 0\nv 1 0 0\nv 1 0 -1\nv 0 0 -1\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nvn 0 1 0\nusemtl silver.tga\ns 1\nf 1/1/1 2/2/1 3/3/1 4/4/1\nusemtl black.tga\nf -4 -3 -2\nusemtl silver.tga\nf 1/1/1 3/3/1 4/4/1\n";

    #[test]
    fn an_obj_reads_as_the_engine_reads_it() {
        assert!(is_obj_name("models/x/Starship.OBJ") && !is_obj_name("models/x.md3"));
        let m = parse(QUAD.as_bytes(), "models/x.obj").unwrap();
        // Surfaces by material, in the order first used.
        assert_eq!(m.surfaces.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["silver.tga", "black.tga"]);
        let silver = &m.surfaces[0];
        // The quad in a fan (two triangles) and one more, four corners
        // shared.
        assert_eq!((silver.triangles.len(), silver.positions[0].len()), (3, 4));
        // Y and Z swapped; v turned; the file's +Y normal is +Z.
        assert_eq!(silver.positions[0][2], [1.0, -1.0, 0.0]);
        assert_eq!(silver.texcoords[2], [1.0, 0.0]);
        assert_eq!(silver.normals[0][0], [0.0, 0.0, 1.0]);
        // The fan: first, previous, current.
        assert_eq!(silver.triangles[0], [0, 1, 2]);
        assert_eq!(silver.triangles[1], [0, 2, 3]);
        // Negative indices; no normal: the plane's, facing up here too.
        let black = &m.surfaces[1];
        assert_eq!(black.positions[0], vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, -1.0, 0.0]]);
        assert!(black.normals[0].iter().all(|n| (n[2].abs() - 1.0).abs() < 1e-6));
        assert!(parse(b"v 0 0 0\n", "x.obj").is_err());
        // Faces before any material: the model's name.
        assert_eq!(parse(b"v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n", "m.obj").unwrap().surfaces[0].name, "m.obj");
    }
}
