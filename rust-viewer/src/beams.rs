//! Textured beams: the client's `draw_cylindric_line` (`client/draw.qc`),
//! used for the grappling hook's rope and the zapper's beams.
//!
//! Each beam is one quad from `from` to `to`, `thickness` units wide,
//! turned about its axis to face the camera. Along the beam the texture
//! coordinate runs from `shift` to `shift + aspect * length / thickness`,
//! so the texture repeats every `thickness / aspect` units; across it runs
//! from 0 to 1.
//!
//! The renderer has a fixed set of model copies, so each texture and blend
//! gets one copy of [`CAPACITY`] quads at startup, rewritten every frame;
//! unused quads are collapsed to a point.
//!
//! Colours above 1 (the zapper's `'0.5 1 5'`) only saturate when
//! DarkPlacesRM blends, since its vertex colours are floats. The vertex
//! colours here are bytes, so an additive beam brighter than 1 is drawn as
//! several layers of the colour divided by their number: the sums
//! saturate as in the engine.

use glam::Vec3;
use rexuiz_assets::bsp::Vertex;

/// Quads of one texture drawn at once; more are not drawn (a coop map's
/// many lightning monsters). Sent only when some are drawn.
pub const CAPACITY: usize = 256;

/// One `draw_cylindric_line` call.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Beam {
    pub from: Vec3,
    pub to: Vec3,
    /// Width in units.
    pub thickness: f32,
    /// Texture repeats per `thickness` units of length.
    pub aspect: f32,
    /// Texture offset along the beam.
    pub shift: f32,
    /// Colour, each channel possibly above 1.
    pub rgb: Vec3,
    pub alpha: f32,
}

/// How a texture's beams blend, as the client's draw flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blend {
    /// `VM_DRAWFLAG_NORMAL`: source alpha over what is behind.
    Alpha,
    /// `VM_DRAWFLAG_ADDITIVE`: source alpha times the colour added.
    Add,
}

/// The four corners of `b` facing `eye`, in the order of
/// `draw_cylindric_line` (A, B, C, D), with their texture coordinates.
/// A beam seen end on, or of no length, has no quad.
pub fn corners(b: &Beam, eye: Vec3) -> Option<[(Vec3, [f32; 2]); 4]> {
    let along = b.to - b.from;
    let axis = along.try_normalize()?;
    let thick = axis.cross(eye - b.from).try_normalize()? * (b.thickness / 2.0);
    let length = b.aspect * along.length() / b.thickness;
    // `R_PolygonVertex`'s texture coordinate: x along, y across.
    Some([
        (b.from - thick, [b.shift, 0.0]),
        (b.from + thick, [b.shift, 1.0]),
        (b.to + thick, [b.shift + length, 1.0]),
        (b.to - thick, [b.shift + length, 0.0]),
    ])
}

/// The vertices of the copy for one texture: [`CAPACITY`] quads, the
/// unused ones collapsed. The renderer multiplies colours by `overbright`,
/// which is undone here as for particles.
pub fn vertices(beams: &[Beam], eye: Vec3, blend: Blend, overbright: f32) -> Vec<Vertex> {
    let byte = |x: f32| (x.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let mut out = Vec::with_capacity(CAPACITY * 4);
    'beams: for b in beams {
        let Some(quad) = corners(b, eye) else { continue };
        let (layers, color) = match blend {
            Blend::Add => {
                let rgb = b.rgb * b.alpha.clamp(0.0, 1.0);
                let layers = rgb.max_element().ceil().max(1.0);
                let c = rgb / layers / overbright.max(1e-3);
                (layers as usize, [byte(c.x), byte(c.y), byte(c.z), 255])
            }
            Blend::Alpha => {
                let c = b.rgb / overbright.max(1e-3);
                (1, [byte(c.x), byte(c.y), byte(c.z), byte(b.alpha)])
            }
        };
        for _ in 0..layers {
            if out.len() >= CAPACITY * 4 {
                break 'beams;
            }
            for (position, texcoord) in quad {
                out.push(Vertex { position: position.into(), texcoord, lightmap_coord: [0.5, 0.5], normal: [0.0, 0.0, 1.0], color });
            }
        }
    }
    out.resize(CAPACITY * 4, Vertex::default());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn beam(rgb: Vec3) -> Beam {
        Beam { from: Vec3::ZERO, to: Vec3::new(100.0, 0.0, 0.0), thickness: 8.0, aspect: 0.25, shift: 0.5, rgb, alpha: 1.0 }
    }

    #[test]
    fn a_beam_faces_the_eye_and_repeats_its_texture_along_its_length() {
        let quad = corners(&beam(Vec3::ONE), Vec3::new(50.0, 0.0, 100.0)).unwrap();
        // Seen from above, it spreads across Y, 8 units wide.
        assert_eq!(quad[0].0, Vec3::new(0.0, 4.0, 0.0));
        assert_eq!(quad[1].0, Vec3::new(0.0, -4.0, 0.0));
        assert_eq!(quad[2].0, Vec3::new(100.0, -4.0, 0.0));
        // 0.25 * 100 / 8 repeats after the shift.
        assert_eq!(quad[2].1, [0.5 + 3.125, 1.0]);
        assert_eq!(quad[3].1, [0.5 + 3.125, 0.0]);
        // Seen end on: nothing to draw.
        assert!(corners(&beam(Vec3::ONE), Vec3::new(-50.0, 0.0, 0.0)).is_none());
    }

    #[test]
    fn bright_additive_beams_are_drawn_in_layers_that_add_up() {
        let eye = Vec3::new(50.0, 0.0, 100.0);
        let v = vertices(&[beam(Vec3::new(0.5, 1.0, 5.0))], eye, Blend::Add, 1.0);
        assert_eq!(v.len(), CAPACITY * 4);
        // Five layers of a fifth: 0.1, 0.2 and 1.
        let drawn: Vec<&Vertex> = v.iter().filter(|v| v.color[3] == 255).collect();
        assert_eq!(drawn.len(), 5 * 4);
        assert_eq!(drawn[0].color, [26, 51, 255, 255]);
        // The rope blends normally, once.
        let v = vertices(&[beam(Vec3::ONE)], eye, Blend::Alpha, 2.0);
        assert_eq!(v.iter().filter(|v| v.color[3] == 255).count(), 4);
        assert_eq!(v[0].color, [128, 128, 128, 255]);
    }
}
