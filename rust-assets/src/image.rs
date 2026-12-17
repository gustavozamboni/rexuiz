//! Image loading for textures and lightmaps, always decoded to RGBA8.

use crate::bsp::{Bsp, INTERNAL_LIGHTMAP_SIZE};
use crate::shader::ShaderLibrary;
use crate::vfs::Vfs;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// Rows from top to bottom, 4 bytes per pixel.
    pub rgba: Vec<u8>,
}

/// Extensions tried in DarkPlacesRM's order when a name has none or the
/// named file is missing.
const EXTENSIONS: [&str; 3] = ["tga", "png", "jpg"];

fn strip_extension(name: &str) -> &str {
    match name.rfind('.') {
        Some(dot) if !name[dot..].contains('/') => &name[..dot],
        _ => name,
    }
}

/// The first file that could not be read or decoded, and why, for the
/// player's report when textures go missing ([`first_error`]).
static FIRST_ERROR: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Keep `text` as the first error, unless one is kept already.
pub(crate) fn note_error(text: impl FnOnce() -> String) {
    if let Ok(mut first) = FIRST_ERROR.lock()
        && first.is_none()
    {
        *first = Some(text());
    }
}

/// The first file the process failed to read or decode, with the reason;
/// `None` while every one worked.
pub fn first_error() -> Option<String> {
    FIRST_ERROR.lock().ok().and_then(|f| f.clone())
}

/// Decode an image whose format is given by its extension. TGA files have
/// no signature, so the format cannot be guessed from the bytes. A
/// failure is kept for [`first_error`].
pub fn decode(data: &[u8], extension: &str) -> Option<Image> {
    let format = image::ImageFormat::from_extension(extension)?;
    let image = match image::load_from_memory_with_format(data, format) {
        Ok(image) => image.into_rgba8(),
        Err(e) => {
            note_error(|| format!("decoding a {extension} of {} bytes: {e}", data.len()));
            return None;
        }
    };
    Some(Image { width: image.width(), height: image.height(), rgba: image.into_raw() })
}

/// Load an image by name, trying each extension in DarkPlacesRM's order.
/// As in the engine, a file that exists but fails to decode is skipped and
/// the next extension is tried. A JPEG takes its alpha channel from the
/// blue channel of `<name>_alpha.jpg` when that file has the same size.
///
/// A name without a directory, such as a skin's `marine`, is looked up as
/// DarkPlacesRM's `imageformats_nopath` does: `override/`, then
/// `textures/`, then as given.
pub fn load(vfs: &Vfs, name: &str) -> Option<Image> {
    let base = strip_extension(name);
    if !base.contains('/') {
        return ["override/", "textures/", ""].iter().find_map(|dir| load_exact(vfs, &format!("{dir}{base}")));
    }
    load_exact(vfs, base)
}

/// Try each extension for exactly `base`.
fn load_exact(vfs: &Vfs, base: &str) -> Option<Image> {
    EXTENSIONS.iter().find_map(|ext| {
        let mut image = decode(&vfs.read(&format!("{base}.{ext}"))?, ext)?;
        if *ext == "jpg" {
            let alpha = vfs.read(&format!("{base}_alpha.jpg")).and_then(|d| decode(&d, "jpg"));
            if let Some(alpha) = alpha.filter(|a| a.width == image.width && a.height == image.height) {
                for (dst, src) in image.rgba.chunks_exact_mut(4).zip(alpha.rgba.chunks_exact(4)) {
                    dst[3] = src[2];
                }
            }
        }
        Some(image)
    })
}

/// Image for a BSP shader: the image named by its script, else the shader name.
pub fn load_for_shader(vfs: &Vfs, shaders: &ShaderLibrary, shader: &str) -> Option<Image> {
    let scripted = shaders.get(shader).and_then(|s| s.image.as_deref());
    scripted.and_then(|image| load(vfs, image)).or_else(|| load(vfs, shader))
}

/// Lightmaps for a map: the BSP lump when present, otherwise the external
/// files `maps/<name>/lm_NNNN` written by q3map2, read until one is missing.
pub fn load_lightmaps(vfs: &Vfs, map_name: &str, bsp: &Bsp) -> Vec<Image> {
    if !bsp.lightmaps.is_empty() {
        let size = INTERNAL_LIGHTMAP_SIZE as u32;
        return bsp
            .lightmaps
            .iter()
            .map(|rgb| Image {
                width: size,
                height: size,
                rgba: rgb.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
            })
            .collect();
    }
    (0..)
        .map_while(|i| load(vfs, &format!("maps/{map_name}/lm_{i:04}")))
        .collect()
}

/// Sides of a Quake 3 sky box, in the order of [`load_sky_box`]'s result:
/// +X, -X, +Y, -Y, +Z, -Z.
pub const SKY_SUFFIXES: [&str; 6] = ["rt", "bk", "lf", "ft", "up", "dn"];

/// Load the six images of a sky box such as `env/mysky` (`env/mysky_rt.jpg`
/// ...). Names without the underscore are also tried, as DarkPlacesRM does.
/// Returns `None` unless all six images load.
pub fn load_sky_box(vfs: &Vfs, base: &str) -> Option<Vec<Image>> {
    let base = base.trim_end_matches('_');
    SKY_SUFFIXES
        .iter()
        .map(|side| load(vfs, &format!("{base}_{side}")).or_else(|| load(vfs, &format!("{base}{side}"))))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_only_a_final_extension() {
        assert_eq!(strip_extension("textures/a/b.tga"), "textures/a/b");
        assert_eq!(strip_extension("textures/a.dir/b"), "textures/a.dir/b");
        assert_eq!(strip_extension("textures/a/b"), "textures/a/b");
    }
}

