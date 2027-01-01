//! Minimal reader for Quake 3 shader scripts (`scripts/*.shader`).
//!
//! Only the properties needed to draw a map are kept: the base image, sky,
//! transparency, alpha test, culling, and whether the surface is drawn.
//! Scripts are read in alphabetical order and the first definition of a
//! name wins, as in DarkPlacesRM.

use std::collections::HashMap;

use crate::vfs::Vfs;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Blend {
    #[default]
    Opaque,
    /// `blendfunc add` or `GL_ONE GL_ONE`.
    Additive,
    /// `blendfunc blend` or source alpha with its inverse.
    Alpha,
    /// `blendfunc filter`: the image multiplies what is behind it.
    Multiply,
    /// DarkPlacesRM's decal blend (`GL_ZERO, GL_ONE_MINUS_SRC_COLOR`): the
    /// image times the vertex colour darkens what is behind it. Never read
    /// from shader scripts.
    InverseModulate,
}

/// Texture coordinate change of a stage (`tcMod`). Speeds are per second.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TcMod {
    Scroll([f32; 2]),
    Scale([f32; 2]),
    /// Degrees per second around the texture center.
    Rotate(f32),
    /// `m00 m01 m10 m11 t0 t1`.
    Transform([f32; 6]),
}

/// Affine texture transform: `s' = m[0][0] s + m[0][1] t + m[0][2]`,
/// `t' = m[1][0] s + m[1][1] t + m[1][2]`.
pub type TexMatrix = [[f32; 3]; 2];

pub const IDENTITY: TexMatrix = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];

/// Combine `tcMod`s at `time` seconds in script order, as the Quake 3
/// renderer applies them one after the other (`RB_CalcScrollTexCoords` ...).
pub fn texture_matrix(mods: &[TcMod], time: f32) -> TexMatrix {
    let mut m = IDENTITY;
    for tc in mods {
        let step: TexMatrix = match *tc {
            TcMod::Scroll([s, t]) => {
                // Only the fractional offset matters and keeps precision.
                let (s, t) = (s * time, t * time);
                [[1.0, 0.0, s - s.floor()], [0.0, 1.0, t - t.floor()]]
            }
            TcMod::Scale([s, t]) => [[s, 0.0, 0.0], [0.0, t, 0.0]],
            TcMod::Rotate(degrees) => {
                let (sin, cos) = (-degrees * time).to_radians().sin_cos();
                [[cos, -sin, 0.5 - 0.5 * cos + 0.5 * sin], [sin, cos, 0.5 - 0.5 * sin - 0.5 * cos]]
            }
            TcMod::Transform([m00, m01, m10, m11, t0, t1]) => [[m00, m10, t0], [m01, m11, t1]],
        };
        // step after m: apply m first, then step.
        m = std::array::from_fn(|r| {
            [
                step[r][0] * m[0][0] + step[r][1] * m[1][0],
                step[r][0] * m[0][1] + step[r][1] * m[1][1],
                step[r][0] * m[0][2] + step[r][1] * m[1][2] + step[r][2],
            ]
        });
    }
    m
}

#[derive(Debug, Clone, PartialEq)]
pub struct ShaderInfo {
    pub name: String,
    /// Image of the first stage that is not the lightmap, as written in the
    /// script (it may carry an extension). `None` uses the shader name.
    pub image: Option<String>,
    /// Base name of the six sky images (`<base>_rt.jpg` ...), for `skyparms`.
    pub sky_box: Option<String>,
    pub sky: bool,
    pub nodraw: bool,
    pub blend: Blend,
    pub alpha_test: bool,
    pub two_sided: bool,
    /// `nopicmip`: the images keep their full size whatever `gl_picmip`
    /// (a grating shrunk to one texel would be half transparent).
    pub no_picmip: bool,
    /// `deformVertexes autosprite`: every 4 vertices form a quad turned to
    /// face the viewer. `autosprite2` (turning around the long axis) is not
    /// read.
    pub autosprite: bool,
    /// `tcMod`s of the image stage, in order.
    pub tc_mods: Vec<TcMod>,
    /// `animMap` frames of the image stage, and frames per second.
    pub anim_frames: Vec<String>,
    pub anim_frequency: f32,
    /// Every `surfaceparm`, lower case (`nonsolid`, `playerclip`,
    /// `water`...): what a map compiler makes of a surface's contents,
    /// for a `.map` opened without compiling ([`crate::mapfile`]).
    pub surfaceparms: Vec<String>,
    /// `q3map_sun` / `q3map_sunExt`: red, green, blue, intensity, yaw and
    /// elevation (degrees), for a `.map`'s approximate lighting
    /// ([`crate::lightbake`]).
    pub sun: Option<[f32; 6]>,
    /// `q3map_surfacelight`: the light its surfaces give, 0 for none.
    pub surface_light: f32,
    /// `dp_camera`: the surface shows the view of the `func_camera` it
    /// belongs to (`MATERIALFLAG_CAMERA`), instead of its stages.
    pub camera: bool,
    /// `dpglossintensitymod` and `dpglossexponentmod` (1 when absent):
    /// how bright and how sharp the gloss is.
    pub gloss: [f32; 2],
    /// `dpoffsetmapping`: the relief's depth (1 when absent, 0 when
    /// turned off) and bias, the height drawn at the surface's own level
    /// counted down from the top.
    pub relief: [f32; 2],
    /// `dp_water` or `dp_reflect`: the surface reflects the world.
    pub reflection: Option<Reflection>,
}

/// How a surface reflects ([`ShaderInfo::reflection`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reflection {
    /// `dp_water`: the share reflected looking straight down and along the
    /// surface. `None` for `dp_reflect`, which reflects `amount` always.
    pub water: Option<[f32; 2]>,
    pub amount: f32,
    /// How much the surface's relief shakes the reflection.
    pub distortion: f32,
    pub color: [f32; 3],
    /// How much of the surface's own picture is kept over water.
    pub alpha: f32,
}

impl Default for ShaderInfo {
    fn default() -> Self {
        Self {
            name: String::new(),
            image: None,
            sky_box: None,
            sky: false,
            nodraw: false,
            blend: Blend::default(),
            alpha_test: false,
            two_sided: false,
            no_picmip: false,
            autosprite: false,
            tc_mods: Vec::new(),
            anim_frames: Vec::new(),
            anim_frequency: 0.0,
            surfaceparms: Vec::new(),
            sun: None,
            surface_light: 0.0,
            camera: false,
            gloss: [1.0, 1.0],
            relief: [1.0, 0.0],
            reflection: None,
        }
    }
}

#[derive(Debug, Default)]
pub struct ShaderLibrary {
    shaders: HashMap<String, ShaderInfo>,
    /// Load the materials' relief and gloss images too
    /// ([`crate::map::Detail`]): only when they are drawn.
    pub detail: bool,
    /// Load the relief of the surfaces that reflect.
    pub reflections: bool,
}

fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = text.char_indices().peekable();
    while let Some(&(start, c)) = chars.peek() {
        if c == '\n' {
            // Directive arguments end at the line break, as in Quake 3.
            if out.last().is_some_and(|t: &String| t != "\n") {
                out.push("\n".to_string());
            }
            chars.next();
        } else if c.is_whitespace() {
            chars.next();
        } else if text[start..].starts_with("//") {
            while chars.peek().is_some_and(|&(_, c)| c != '\n') {
                chars.next();
            }
        } else if text[start..].starts_with("/*") {
            let end = text[start + 2..].find("*/").map_or(text.len(), |e| start + 2 + e + 2);
            while chars.peek().is_some_and(|&(i, _)| i < end) {
                chars.next();
            }
        } else if c == '{' || c == '}' {
            out.push(c.to_string());
            chars.next();
        } else if c == '"' {
            chars.next();
            let mut s = String::new();
            for (_, c) in chars.by_ref() {
                if c == '"' {
                    break;
                }
                s.push(c);
            }
            out.push(s);
        } else {
            let mut s = String::new();
            while let Some(&(_, c)) = chars.peek() {
                if c.is_whitespace() || c == '{' || c == '}' {
                    break;
                }
                s.push(c);
                chars.next();
            }
            out.push(s);
        }
    }
    out
}

/// Tokens of one script line are not tracked; directives are recognized by
/// their keyword and read their known number of arguments.
fn parse_blend(args: &[String]) -> Blend {
    let lower: Vec<String> = args.iter().map(|a| a.to_ascii_lowercase()).collect();
    match lower.as_slice() {
        [a, ..] if a == "add" => Blend::Additive,
        [a, ..] if a == "blend" => Blend::Alpha,
        [a, ..] if a == "filter" => Blend::Multiply,
        [s, d, ..] if s == "gl_one" && d == "gl_one" => Blend::Additive,
        [s, d, ..] if s == "gl_src_alpha" && d == "gl_one_minus_src_alpha" => Blend::Alpha,
        [s, d, ..] if (s == "gl_dst_color" && d == "gl_zero") || (s == "gl_zero" && d == "gl_src_color") => {
            Blend::Multiply
        }
        [s, d, ..] if s == "gl_one" && d == "gl_zero" => Blend::Opaque,
        _ => Blend::Alpha,
    }
}

impl ShaderLibrary {
    /// Load every `scripts/*.shader` file visible in the file system.
    pub fn load(vfs: &Vfs) -> Self {
        let mut library = Self::default();
        for name in vfs.list("scripts/", ".shader") {
            if let Some(data) = vfs.read(&name) {
                library.add_script(&String::from_utf8_lossy(&data));
            }
        }
        library
    }

    pub fn get(&self, name: &str) -> Option<&ShaderInfo> {
        self.shaders.get(&name.to_ascii_lowercase())
    }

    /// Every shader, in no order.
    pub fn iter(&self) -> impl Iterator<Item = &ShaderInfo> {
        self.shaders.values()
    }

    pub fn len(&self) -> usize {
        self.shaders.len()
    }

    pub fn is_empty(&self) -> bool {
        self.shaders.is_empty()
    }

    pub fn add_script(&mut self, text: &str) {
        let tokens = tokens(text);
        let mut i = 0;
        while i < tokens.len() {
            let name = tokens[i].clone();
            let mut brace = i + 1;
            while tokens.get(brace).is_some_and(|t| t == "\n") {
                brace += 1;
            }
            if name == "\n" || tokens.get(brace).is_none_or(|t| t != "{") {
                i += 1;
                continue;
            }
            i = brace + 1;
            let mut info = ShaderInfo { name: name.clone(), ..Default::default() };
            let mut depth = 1;
            let mut image_stage_done = false;
            // The first stage alone says how the surface blends, whatever it
            // draws (DarkPlacesRM's `layers[0]`): a texture multiplied onto a
            // `$lightmap` stage is an opaque surface.
            let mut first_stage_done = false;
            let mut stage_has_image = false;
            let mut stage_blend = None;
            let mut stage_alpha = false;
            let mut stage_tc_mods = Vec::new();
            let mut stage_frames: Vec<String> = Vec::new();
            let mut stage_frequency = 0.0;
            while i < tokens.len() && depth > 0 {
                let token = tokens[i].to_ascii_lowercase();
                // Arguments run until the next keyword-like token; collect the
                // ones a directive needs without crossing a brace.
                let args: Vec<String> = tokens[i + 1..]
                    .iter()
                    .take_while(|t| *t != "{" && *t != "}" && *t != "\n")
                    .take(16)
                    .cloned()
                    .collect();
                let number = |k: usize| args.get(k).and_then(|a| a.parse::<f32>().ok()).unwrap_or(0.0);
                match token.as_str() {
                    "{" => {
                        depth += 1;
                        stage_has_image = false;
                        stage_blend = None;
                        stage_alpha = false;
                        stage_tc_mods = Vec::new();
                        stage_frames = Vec::new();
                    }
                    "}" => {
                        depth -= 1;
                        if depth == 1 && !first_stage_done {
                            first_stage_done = true;
                            info.blend = stage_blend.unwrap_or(info.blend);
                            info.alpha_test = stage_alpha;
                        }
                        if depth == 1 && stage_has_image && !image_stage_done {
                            image_stage_done = true;
                            info.tc_mods = std::mem::take(&mut stage_tc_mods);
                            if stage_frames.len() > 1 {
                                info.anim_frames = std::mem::take(&mut stage_frames);
                                info.anim_frequency = stage_frequency;
                            }
                        }
                    }
                    "surfaceparm" if depth == 1 => match args.first().map(|a| a.to_ascii_lowercase()).inspect(|p| info.surfaceparms.push(p.clone())).as_deref() {
                        Some("nodraw") => info.nodraw = true,
                        Some("sky") => info.sky = true,
                        // `trans` is the map compiler's: DarkPlacesRM draws
                        // the surface as its stages say.
                        _ => {}
                    },
                    "nopicmip" if depth == 1 => info.no_picmip = true,
                    "dp_camera" if depth == 1 => info.camera = true,
                    "dp_water" if depth == 1 && args.len() >= 11 => {
                        info.reflection = Some(Reflection { water: Some([number(0), number(1)]), amount: 0.0, distortion: number(3), color: [number(7), number(8), number(9)], alpha: number(10) });
                    }
                    "dp_reflect" if depth == 1 && args.len() >= 5 => {
                        info.reflection = Some(Reflection { water: None, amount: number(4), distortion: number(0), color: [number(1), number(2), number(3)], alpha: 1.0 });
                    }
                    "dpglossintensitymod" if depth == 1 && !args.is_empty() => info.gloss[0] = number(0),
                    "dpglossexponentmod" if depth == 1 && !args.is_empty() => info.gloss[1] = number(0),
                    "dpoffsetmapping" if depth == 1 && !args.is_empty() => {
                        if args.len() >= 2 {
                            info.relief[0] = number(1);
                        }
                        if args.len() >= 4 {
                            info.relief[1] = match args[2].to_ascii_lowercase().as_str() {
                                "bias" => number(3),
                                "match" => 1.0 - number(3),
                                "match8" => 1.0 - number(3) / 255.0,
                                "match16" => 1.0 - number(3) / 65535.0,
                                _ => info.relief[1],
                            };
                        }
                        if matches!(args[0].to_ascii_lowercase().as_str(), "disable" | "none" | "off") {
                            info.relief[0] = 0.0;
                        }
                    }
                    "skyparms" if depth == 1 => {
                        info.sky = true;
                        if let Some(base) = args.first().filter(|b| *b != "-") {
                            info.sky_box = Some(base.clone());
                        }
                    }
                    "q3map_sun" | "q3map_sunext" if depth == 1 && args.len() >= 6 => {
                        info.sun = Some(std::array::from_fn(number));
                    }
                    "q3map_surfacelight" if depth == 1 => info.surface_light = number(0),
                    "deformvertexes" if depth == 1 => {
                        if args.first().is_some_and(|a| a.eq_ignore_ascii_case("autosprite")) {
                            info.autosprite = true;
                        }
                    }
                    "cull" if depth == 1 => {
                        info.two_sided = matches!(
                            args.first().map(|a| a.to_ascii_lowercase()).as_deref(),
                            Some("none" | "disable" | "twosided")
                        );
                    }
                    "map" | "clampmap" | "animmap" if depth == 2 && !stage_has_image => {
                        // animMap starts with a frequency before the frames.
                        let image = if token == "animmap" { args.get(1) } else { args.first() };
                        if token == "animmap" {
                            stage_frequency = number(0);
                            stage_frames = args.iter().skip(1).take(8).cloned().collect();
                        }
                        if let Some(image) = image.filter(|i| !i.starts_with('$')) {
                            if info.image.is_none() {
                                info.image = Some(image.clone());
                            }
                            stage_has_image = true;
                        }
                    }
                    "blendfunc" if depth == 2 => stage_blend = Some(parse_blend(&args)),
                    "alphafunc" if depth == 2 => stage_alpha = true,
                    "tcmod" if depth == 2 => {
                        let kind = args.first().map(|a| a.to_ascii_lowercase()).unwrap_or_default();
                        let n = |k: usize| args.get(k).and_then(|a| a.parse::<f32>().ok()).unwrap_or(0.0);
                        match kind.as_str() {
                            "scroll" => stage_tc_mods.push(TcMod::Scroll([n(1), n(2)])),
                            "scale" => stage_tc_mods.push(TcMod::Scale([n(1), n(2)])),
                            "rotate" => stage_tc_mods.push(TcMod::Rotate(n(1))),
                            "transform" => stage_tc_mods.push(TcMod::Transform(std::array::from_fn(|k| n(k + 1)))),
                            _ => {}
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            self.shaders.entry(name.to_ascii_lowercase()).or_insert(info);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reflecting_surfaces_are_read() {
        let mut lib = super::ShaderLibrary::default();
        lib.add_script("t/w\n{\n\tdp_water 0.1 0.8  3 4  1 1 1  0.5 1 0.25  0.125\n}\nt/m\n{\n\tdp_reflect 2 1 0.4 1 0.5\n}\n");
        let (w, m) = (lib.get("t/w").unwrap().reflection.unwrap(), lib.get("t/m").unwrap().reflection.unwrap());
        assert_eq!((w.water, w.distortion, w.color, w.alpha), (Some([0.1, 0.8]), 4.0, [0.5, 1.0, 0.25], 0.125));
        assert_eq!((m.water, m.distortion, m.color, m.amount), (None, 2.0, [1.0, 0.4, 1.0], 0.5));
    }

    #[test]
    fn gloss_and_relief_keywords_are_read() {
        let mut lib = super::ShaderLibrary::default();
        lib.add_script("t/a\n{\n\tdpglossintensitymod 2\n\tdpglossexponentmod 0.5\n\tdpoffsetmapping - 4 match8 51\n\t{\n\t\tmap t/a.tga\n\t}\n}\nt/b\n{\n\tdpoffsetmapping off\n\t{\n\t\tmap t/b.tga\n\t}\n}\n");
        let (a, b) = (lib.get("t/a").unwrap(), lib.get("t/b").unwrap());
        assert_eq!((a.gloss, a.relief), ([2.0, 0.5], [4.0, 0.8]));
        assert_eq!((b.gloss, b.relief), ([1.0, 1.0], [0.0, 0.0]));
    }

    /// The usual floor: its light, then its texture multiplied onto it.
    #[test]
    fn a_texture_over_the_light_is_opaque() {
        let mut lib = super::ShaderLibrary::default();
        lib.add_script("t/floor\n{\n\t{\n\t\tmap $lightmap\n\t\trgbGen identity\n\t}\n\t{\n\t\tmap t/floor.tga\n\t\tblendfunc filter\n\t}\n}\nt/stain\n{\n\t{\n\t\tmap t/stain.tga\n\t\tblendfunc filter\n\t}\n\t{\n\t\tmap $lightmap\n\t}\n}\n");
        assert_eq!(lib.get("t/floor").unwrap().blend, super::Blend::Opaque);
        assert_eq!(lib.get("t/floor").unwrap().image.as_deref(), Some("t/floor.tga"));
        assert_eq!(lib.get("t/stain").unwrap().blend, super::Blend::Multiply);
    }

    /// `surfaceparm trans` alone does not make a surface transparent.
    #[test]
    fn the_stages_decide_the_blending_and_nopicmip_is_kept() {
        let mut lib = super::ShaderLibrary::default();
        lib.add_script("t/grate\n{\n\tsurfaceparm trans\n\tnopicmip\n\t{\n\t\tmap t/grate.tga\n\t\tblendfunc blend\n\t}\n}\nt/floor\n{\n\tsurfaceparm trans\n\t{\n\t\tmap t/floor.tga\n\t}\n}\n");
        let (grate, floor) = (lib.get("t/grate").unwrap(), lib.get("t/floor").unwrap());
        assert_eq!((grate.blend, grate.no_picmip), (super::Blend::Alpha, true));
        assert_eq!((floor.blend, floor.no_picmip), (super::Blend::Opaque, false));
    }

    use super::*;

    #[test]
    fn reads_images_blending_and_flags() {
        let mut lib = ShaderLibrary::default();
        lib.add_script(
            r#"
            // A comment with { braces }
            textures/map/glass
            {
                surfaceparm trans
                cull none
                /* block
                   comment */
                {
                    blendFunc add
                    map textures/map/glass_img.tga
                }
                { map $lightmap }
            }
            textures/map/sky { surfaceparm noimpact skyparms env/sky 512 - }
            textures/common/caulk { surfaceparm nodraw }
            textures/map/fence
            {
                {
                    map textures/map/fence.tga
                    alphaFunc GE128
                }
            }
            textures/map/lava
            {
                {
                    animMap 4 textures/lava/1.tga textures/lava/2.tga
                    tcMod scale 2 2
                    tcMod scroll 0.5 0
                }
            }
            textures/map/glass { { map other.tga } }
            models/core { deformVertexes autosprite { map core.tga } }
            models/beam { deformVertexes autosprite2 { map beam.tga } }
            "#,
        );
        assert_eq!(lib.len(), 7);
        assert!(lib.get("models/core").unwrap().autosprite);
        assert!(!lib.get("models/beam").unwrap().autosprite);
        assert!(!lib.get("textures/map/lava").unwrap().autosprite);
        let lava = lib.get("textures/map/lava").unwrap();
        assert_eq!(lava.image.as_deref(), Some("textures/lava/1.tga"));
        assert_eq!(lava.anim_frames.len(), 2);
        assert_eq!(lava.anim_frequency, 4.0);
        assert_eq!(lava.tc_mods, [TcMod::Scale([2.0, 2.0]), TcMod::Scroll([0.5, 0.0])]);
        let glass = lib.get("TEXTURES/map/glass").unwrap();
        assert_eq!(glass.image.as_deref(), Some("textures/map/glass_img.tga"));
        assert_eq!(glass.blend, Blend::Additive);
        assert!(glass.two_sided);
        let sky = lib.get("textures/map/sky").unwrap();
        assert!(sky.sky && sky.sky_box.as_deref() == Some("env/sky"));
        assert!(lib.get("textures/common/caulk").unwrap().nodraw);
        assert!(lib.get("textures/map/fence").unwrap().alpha_test);
    }

    fn apply(m: TexMatrix, st: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|r| m[r][0] * st[0] + m[r][1] * st[1] + m[r][2])
    }

    #[test]
    fn a_camera_surface_is_marked() {
        let mut lib = ShaderLibrary::default();
        lib.add_script("textures/x/camera\n{\n\tsurfaceparm trans\n\t{\n\t\tmap textures/trak5/glass.tga\n\t\tblendfunc add\n\t}\n\tdp_camera\n}\ntextures/x/wall\n{\n\t{\n\t\tmap textures/x/wall.tga\n\t}\n}\n");
        assert!(lib.get("textures/x/camera").unwrap().camera);
        assert!(!lib.get("textures/x/wall").unwrap().camera);
    }

    #[test]
    fn texture_matrix_applies_mods_in_order() {
        let m = texture_matrix(&[TcMod::Scale([2.0, 2.0]), TcMod::Scroll([0.25, 0.0])], 1.0);
        assert_eq!(apply(m, [1.0, 1.0]), [2.25, 2.0]);
        let m = texture_matrix(&[TcMod::Scroll([0.25, 0.0]), TcMod::Scale([2.0, 2.0])], 1.0);
        assert_eq!(apply(m, [1.0, 1.0]), [2.5, 2.0]);
        // A quarter turn keeps the center and moves a corner to another one.
        let m = texture_matrix(&[TcMod::Rotate(90.0)], 1.0);
        let center = apply(m, [0.5, 0.5]);
        let corner = apply(m, [1.0, 0.5]);
        assert!((center[0] - 0.5).abs() < 1e-6 && (center[1] - 0.5).abs() < 1e-6);
        assert!((corner[0] - 0.5).abs() < 1e-6 && (corner[1] - 0.0).abs() < 1e-6);
        assert_eq!(texture_matrix(&[], 5.0), IDENTITY);
    }
}
