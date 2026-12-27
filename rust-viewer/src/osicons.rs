//! The scoreboard's system icons (the `os` column), drawn here: a
//! penguin for Linux, four tiles for Windows, an apple for macOS and a
//! robot's head for Android. Simple shapes that evoke each system, not
//! their makers' logos.

use rexuiz_assets::image::Image;
use rexuiz_assets::os::Os;

/// The icons' side, pixels.
pub const SIZE: u32 = 32;

/// The picture name of `os`'s icon, which [`image`] draws.
pub fn picture(os: Os) -> String {
    format!("rexuiz-rs/os_{}", os.name())
}

/// The icons' picture names.
pub fn pictures() -> Vec<String> {
    Os::ALL.into_iter().map(picture).collect()
}

/// A shape in the icon's square (0 to 1, y down): whether it covers a
/// point.
enum Shape {
    Circle(f32, f32, f32),
    /// Centre, radii and turn (radians).
    Ellipse(f32, f32, f32, f32, f32),
    Rect(f32, f32, f32, f32),
    /// A line from a to b, its width.
    Line(f32, f32, f32, f32, f32),
}

impl Shape {
    fn covers(&self, x: f32, y: f32) -> bool {
        match *self {
            Shape::Circle(cx, cy, r) => (x - cx).powi(2) + (y - cy).powi(2) <= r * r,
            Shape::Ellipse(cx, cy, rx, ry, turn) => {
                let (s, c) = turn.sin_cos();
                let (dx, dy) = (x - cx, y - cy);
                let (u, v) = (dx * c + dy * s, -dx * s + dy * c);
                (u / rx).powi(2) + (v / ry).powi(2) <= 1.0
            }
            Shape::Rect(x0, y0, x1, y1) => (x0..=x1).contains(&x) && (y0..=y1).contains(&y),
            Shape::Line(ax, ay, bx, by, w) => {
                let (dx, dy) = (bx - ax, by - ay);
                let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
                (x - ax - t * dx).powi(2) + (y - ay - t * dy).powi(2) <= (w / 2.0).powi(2)
            }
        }
    }
}

/// A layer: the shapes it covers (all of `cut` taken out) and its colour;
/// `None` clears what is below.
struct Layer {
    shapes: Vec<Shape>,
    cut: Vec<Shape>,
    color: Option<[f32; 3]>,
}

fn layer(color: [f32; 3], shapes: Vec<Shape>) -> Layer {
    Layer { shapes, cut: Vec::new(), color: Some(color) }
}

/// The layers of `os`'s icon, bottom first.
fn layers(os: Os) -> Vec<Layer> {
    use Shape::*;
    match os {
        Os::Windows => {
            let blue = [0.0, 0.64, 0.94];
            vec![layer(blue, vec![Rect(0.1, 0.1, 0.47, 0.47), Rect(0.53, 0.1, 0.9, 0.47), Rect(0.1, 0.53, 0.47, 0.9), Rect(0.53, 0.53, 0.9, 0.9)])]
        }
        Os::Macos => vec![
            Layer {
                shapes: vec![Circle(0.36, 0.6, 0.27), Circle(0.64, 0.6, 0.27), Ellipse(0.5, 0.66, 0.3, 0.3, 0.0)],
                cut: vec![Circle(0.95, 0.52, 0.15), Circle(0.5, 0.97, 0.08)],
                color: Some([0.86, 0.86, 0.88]),
            },
            layer([0.86, 0.86, 0.88], vec![Ellipse(0.6, 0.17, 0.14, 0.065, -0.9)]),
        ],
        Os::Android => {
            let green = [0.24, 0.86, 0.52];
            vec![
                layer(green, vec![Line(0.35, 0.38, 0.24, 0.18, 0.05), Line(0.65, 0.38, 0.76, 0.18, 0.05)]),
                Layer { shapes: vec![Circle(0.5, 0.72, 0.38)], cut: vec![Rect(0.0, 0.73, 1.0, 1.0)], color: Some(green) },
                Layer { shapes: vec![Circle(0.36, 0.55, 0.05), Circle(0.64, 0.55, 0.05)], cut: Vec::new(), color: None },
            ]
        }
        Os::Linux => {
            let (dark, white, yellow) = ([0.12, 0.12, 0.14], [0.96, 0.96, 0.96], [0.98, 0.76, 0.1]);
            vec![
                // A light rim, for the dark body on the dark scoreboard.
                layer([0.6, 0.6, 0.62], vec![Ellipse(0.5, 0.52, 0.33, 0.43, 0.0)]),
                layer(dark, vec![Ellipse(0.5, 0.52, 0.3, 0.4, 0.0)]),
                layer(white, vec![Ellipse(0.5, 0.62, 0.19, 0.27, 0.0), Circle(0.42, 0.3, 0.065), Circle(0.58, 0.3, 0.065)]),
                layer(dark, vec![Circle(0.43, 0.31, 0.03), Circle(0.57, 0.31, 0.03)]),
                layer(yellow, vec![Ellipse(0.5, 0.41, 0.09, 0.05, 0.0), Ellipse(0.34, 0.92, 0.14, 0.06, 0.0), Ellipse(0.66, 0.92, 0.14, 0.06, 0.0)]),
            ]
        }
    }
}

/// `os`'s icon, [`SIZE`] square, each pixel averaged from 4 × 4 samples.
pub fn image(os: Os) -> Image {
    let layers = layers(os);
    const SAMPLES: u32 = 4;
    let mut rgba = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for py in 0..SIZE {
        for px in 0..SIZE {
            let (mut sum, mut covered) = ([0.0f32; 3], 0.0f32);
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let x = (px as f32 + (sx as f32 + 0.5) / SAMPLES as f32) / SIZE as f32;
                    let y = (py as f32 + (sy as f32 + 0.5) / SAMPLES as f32) / SIZE as f32;
                    let mut color = None;
                    for l in &layers {
                        if l.shapes.iter().any(|s| s.covers(x, y)) && !l.cut.iter().any(|s| s.covers(x, y)) {
                            color = l.color;
                        }
                    }
                    if let Some(c) = color {
                        for i in 0..3 {
                            sum[i] += c[i];
                        }
                        covered += 1.0;
                    }
                }
            }
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            let alpha = covered / (SAMPLES * SAMPLES) as f32;
            let c = if covered > 0.0 { sum.map(|v| v / covered) } else { [0.0; 3] };
            rgba.extend([byte(c[0]), byte(c[1]), byte(c[2]), byte(alpha)]);
        }
    }
    Image { width: SIZE, height: SIZE, rgba: std::sync::Arc::new(rgba), compressed: None }
}

/// The icon named `name` ([`picture`]), if it is one.
pub fn embedded(name: &str) -> Option<Image> {
    Os::ALL.into_iter().find(|&os| picture(os) == name).map(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_system_has_an_icon_with_a_clear_border_and_a_drawn_middle() {
        for os in Os::ALL {
            let image = embedded(&picture(os)).unwrap();
            assert_eq!((image.width, image.height, image.rgba.len()), (SIZE, SIZE, (SIZE * SIZE * 4) as usize));
            let alpha = |x: u32, y: u32| image.rgba[((y * SIZE + x) * 4 + 3) as usize];
            assert_eq!(alpha(0, 0), 0, "{os:?}");
            let drawn = (0..SIZE * SIZE).filter(|i| image.rgba[(i * 4 + 3) as usize] > 128).count();
            assert!(drawn > (SIZE * SIZE / 5) as usize, "{os:?}: {drawn}");
        }
        assert!(embedded("gfx/crosshair1").is_none());
    }
}
