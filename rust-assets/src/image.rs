//! Image loading for textures and lightmaps, always decoded to RGBA8;
//! block-compressed files also keep their blocks ([`crate::compressed`]).

use crate::bsp::{Bsp, INTERNAL_LIGHTMAP_SIZE};
use crate::shader::ShaderLibrary;
use crate::vfs::Vfs;
use image::ImageEncoder;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// Rows from top to bottom, 4 bytes per pixel. Shared: a copy of the
    /// image (the skins and materials of several models using one
    /// texture) costs no pixels; `Arc::make_mut` gives a changed copy its
    /// own.
    pub rgba: Arc<Vec<u8>>,
    /// The blocks of a DDS or KTX2 file, for a GPU that samples them;
    /// see [`Image::blocks`].
    pub compressed: Option<Arc<crate::compressed::Compressed>>,
}

impl Image {
    /// The blocks to upload instead of [`Image::rgba`], if the image came
    /// compressed and its pixels are still the decoded blocks (a changed
    /// copy, such as a recoloured skin, has its own pixels and uses them).
    pub fn blocks(&self) -> Option<&crate::compressed::Compressed> {
        let c = self.compressed.as_deref()?;
        (c.decoded.as_ptr() == Arc::as_ptr(&self.rgba)).then_some(c)
    }
}

/// `r_texture_dds_load`: look for `dds/<name>.dds` before the other
/// files, as DarkPlacesRM does when it is 1 (default 0). Set by the
/// program from its settings ([`set_dds_load`]).
static DDS_LOAD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `gl_texturecompression` (0, DarkPlacesRM's default: off): the effort
/// and the cache folder for compressing the plain images loaded next
/// ([`crate::compressed::compress_cached`]), set by a program whose GPU
/// samples BC blocks ([`set_compression`]).
static COMPRESSION: std::sync::Mutex<Option<Compression>> = std::sync::Mutex::new(None);

/// What [`set_compression`] asks: the effort, the block formats and the
/// cache folder.
pub type Compression = (crate::compressed::Effort, crate::compressed::Target, std::path::PathBuf);

/// Compress the TGA, PNG and JPG images loaded from now on with `effort`
/// to `target`'s formats, cached in `cache`; `None` stops. The images already cached by a
/// [`Vfs`] stay as they are until its next mount.
pub fn set_compression(setting: Option<Compression>) {
    if let Ok(mut c) = COMPRESSION.lock() {
        *c = setting;
    }
}

/// Whether an image of this name is compressed when that is on: not the
/// 2D pictures (`gfx/`), the sky (`env/`) nor lightmaps (`maps/`), as
/// DarkPlacesRM's `gl_texturecompression_2d`, `_sky` and
/// `_q3bsplightmaps` default to 0.
fn compressible(base: &str) -> bool {
    let lower = base.to_ascii_lowercase();
    !["gfx/", "env/", "maps/"].iter().any(|dir| lower.starts_with(dir))
}

/// Set `r_texture_dds_load` for the next loads (the image cache keeps
/// what is already loaded until the next mount).
pub fn set_dds_load(on: bool) {
    DDS_LOAD.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Extensions tried in DarkPlacesRM's order when a name has none or the
/// named file is missing, then the compressed files the viewer reads
/// besides (DarkPlacesRM reads DDS only from `dds/`, [`DDS_LOAD`]).
const EXTENSIONS: [&str; 5] = ["tga", "png", "jpg", "ktx2", "dds"];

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
    match extension {
        "dds" => return crate::compressed::load_dds(data).or_else(|| {
            note_error(|| format!("decoding a dds of {} bytes: not a supported DDS", data.len()));
            None
        }),
        "ktx2" => return crate::compressed::load_ktx2(data).or_else(|| {
            note_error(|| format!("decoding a ktx2 of {} bytes: not a supported KTX2", data.len()));
            None
        }),
        _ => {}
    }
    let format = image::ImageFormat::from_extension(extension)?;
    let image = match image::load_from_memory_with_format(data, format) {
        Ok(image) => image.into_rgba8(),
        Err(e) => {
            note_error(|| format!("decoding a {extension} of {} bytes: {e}", data.len()));
            return None;
        }
    };
    Some(Image { width: image.width(), height: image.height(), rgba: Arc::new(image.into_raw()), compressed: None })
}

/// Write `rgba` (`width` × `height`, rows from the top) to `path`: a JPEG
/// at quality 90 (DarkPlaces' `scr_screenshot_jpeg_quality 0.9`, without
/// alpha) for a `.jpg`, else a PNG.
pub fn save(path: &std::path::Path, width: u32, height: u32, rgba: &[u8]) -> anyhow::Result<()> {
    use anyhow::Context;
    let jpeg = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"));
    let file = std::fs::File::create(path).with_context(|| format!("cannot create {}", path.display()))?;
    let mut out = std::io::BufWriter::new(file);
    if jpeg {
        let rgb: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90).encode(&rgb, width, height, image::ExtendedColorType::Rgb8)?;
    } else {
        image::codecs::png::PngEncoder::new(&mut out).write_image(rgba, width, height, image::ExtendedColorType::Rgba8)?;
    }
    Ok(())
}

/// `Image_Compress`: `image` as a JPEG of at most `max_size` bytes, for
/// `WritePicture` (the map vote's previews). It is halved
/// (`Image_MipReduce32`, 2×2 averages) until it has at most 32², 64²,
/// 128² or 256² pixels for a `max_size` up to 768, 1024, 4096 or more;
/// then the quality starts at DarkPlaces' guess for map pictures, plus
/// `extra_quality` (`sv_writepicture_quality`, 10), and goes down by one
/// until the JPEG fits. `None` when it never fits.
pub fn compress(image: &Image, max_size: usize, extra_quality: i32) -> Option<Vec<u8>> {
    let max_pixels = match max_size {
        0..=768 => 32 * 32,
        769..=1024 => 64 * 64,
        1025..=4096 => 128 * 128,
        _ => 256 * 256,
    };
    let (mut width, mut height) = (image.width as usize, image.height as usize);
    let mut rgba = image.rgba.to_vec();
    while width * height > max_pixels && (width > 1 || height > 1) {
        let (w, h) = ((width / 2).max(1), (height / 2).max(1));
        let mut half = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                // The 2×2 block (1 wide or high at an edge of 1).
                let xs = [(x * 2).min(width - 1), (x * 2 + 1).min(width - 1)];
                let ys = [(y * 2).min(height - 1), (y * 2 + 1).min(height - 1)];
                for c in 0..4 {
                    let mut sum = 0u32;
                    for sy in ys {
                        for sx in xs {
                            sum += u32::from(rgba[(sy * width + sx) * 4 + c]);
                        }
                    }
                    half[(y * w + x) * 4 + c] = (sum / 4) as u8;
                }
            }
        }
        (width, height, rgba) = (w, h, half);
    }
    let rgb: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
    // `JPEG_SaveImage_to_Buffer`'s guess (fits Nexuiz's map pictures).
    let guess = ((256 * max_size as i64 - 81920) / (width * height) as i64 - 8).clamp(0, 100) as i32;
    let mut quality = (guess + extra_quality).clamp(0, 100);
    while quality >= 0 {
        let mut out = Vec::new();
        // The encoder's lowest quality is 1.
        let encoded = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.max(1) as u8).encode(&rgb, width as u32, height as u32, image::ExtendedColorType::Rgb8);
        if encoded.is_ok() && out.len() <= max_size {
            return Some(out);
        }
        quality -= 1;
    }
    None
}

/// Load an image by name, trying each extension in DarkPlacesRM's order.
/// As in the engine, a file that exists but fails to decode is skipped and
/// the next extension is tried. A JPEG takes its alpha channel from the
/// blue channel of `<name>_alpha.jpg` when that file has the same size.
///
/// A name without a directory, such as a skin's `marine`, is looked up as
/// DarkPlacesRM's `imageformats_nopath` does: `override/`, then
/// `textures/`, then as given.
///
/// An image still held from an earlier load of `name` with these
/// packages is shared, not decoded again ([`Vfs`]'s cache).
pub fn load(vfs: &Vfs, name: &str) -> Option<Image> {
    // The extension does not choose the file (each one is tried in
    // order), so names differing only by it share an entry.
    let key = strip_extension(name).to_ascii_lowercase();
    let cached = vfs.images.lock().ok().and_then(|images| {
        let (width, height, rgba, compressed) = images.get(&key)?;
        Some(Image { width: *width, height: *height, rgba: rgba.upgrade()?, compressed: compressed.as_ref().and_then(std::sync::Weak::upgrade) })
    });
    if cached.is_some() {
        return cached;
    }
    let base = strip_extension(name);
    let image = if !base.contains('/') {
        ["override/", "textures/", ""].iter().find_map(|dir| load_exact(vfs, &format!("{dir}{base}")))
    } else {
        load_exact(vfs, base)
    }?;
    if let Ok(mut images) = vfs.images.lock() {
        // The entries whose images are all gone go at times, so the map
        // stays as small as what is held.
        if images.len() >= 4096 {
            images.retain(|_, (_, _, rgba, _)| rgba.strong_count() > 0);
        }
        images.insert(key, (image.width, image.height, Arc::downgrade(&image.rgba), image.compressed.as_ref().map(Arc::downgrade)));
    }
    Some(image)
}

/// Try each extension for exactly `base`, after `dds/<base>.dds` when
/// [`DDS_LOAD`] is on.
fn load_exact(vfs: &Vfs, base: &str) -> Option<Image> {
    if DDS_LOAD.load(std::sync::atomic::Ordering::Relaxed)
        && let Some(image) = vfs.read(&format!("dds/{base}.dds")).and_then(|d| decode(&d, "dds"))
    {
        return Some(image);
    }
    let compression = COMPRESSION.lock().ok().and_then(|c| c.clone()).filter(|_| compressible(base));
    EXTENSIONS.iter().find_map(|ext| {
        let data = vfs.read(&format!("{base}.{ext}"))?;
        let mut image = decode(&data, ext)?;
        if *ext == "jpg" {
            let alpha = vfs.read(&format!("{base}_alpha.jpg")).and_then(|d| decode(&d, "jpg"));
            if let Some(alpha) = alpha.filter(|a| a.width == image.width && a.height == image.height) {
                for (dst, src) in Arc::make_mut(&mut image.rgba).chunks_exact_mut(4).zip(alpha.rgba.chunks_exact(4)) {
                    dst[3] = src[2];
                }
            }
        }
        if let Some((effort, target, cache)) = &compression
            && image.compressed.is_none()
        {
            // The alpha file changes the pixels: it is part of the key.
            let key = if *ext == "jpg" { [data.as_slice(), &vfs.read(&format!("{base}_alpha.jpg")).unwrap_or_default()].concat() } else { data };
            image.compressed = crate::compressed::compress_cached(&image, &key, *effort, *target, cache);
        }
        Some(image)
    })
}

/// Image for a BSP shader: the image named by its script, else the shader name.
pub fn load_for_shader(vfs: &Vfs, shaders: &ShaderLibrary, shader: &str) -> Option<Image> {
    let scripted = shaders.get(shader).and_then(|s| s.image.as_deref());
    scripted.and_then(|image| load(vfs, image)).or_else(|| load(vfs, shader))
}

/// The name, without extension, of the image [`load_for_shader`] takes.
fn base_name(shaders: &ShaderLibrary, shader: &str) -> String {
    let image = shaders.get(shader).and_then(|s| s.image.as_deref()).unwrap_or(shader);
    image.rsplit_once('.').filter(|(_, e)| !e.contains('/')).map_or(image, |(b, _)| b).to_string()
}

/// The light given off by the surfaces that wear the image
/// [`load_for_shader`] takes: `<image>_glow`, or Tenebrae's `<image>_luma`.
pub fn load_glow(vfs: &Vfs, shaders: &ShaderLibrary, shader: &str) -> Option<Image> {
    let base = base_name(shaders, shader);
    load(vfs, &format!("{base}_glow")).or_else(|| load(vfs, &format!("{base}_luma")))
}

/// The relief and gloss images beside the one [`load_for_shader`] takes
/// (`<image>_norm` or `<image>_bump`, and `<image>_gloss`), as
/// DarkPlacesRM's `R_SkinFrame_LoadExternal`: the normals in red, green
/// and blue (128 is 0) and the height in alpha, then the gloss.
pub fn load_detail(vfs: &Vfs, shaders: &ShaderLibrary, shader: &str) -> (Option<Image>, Option<Image>) {
    let base = base_name(shaders, shader);
    // Never compressed as colours are: it would show in the reflections.
    let normal = load(vfs, &format!("{base}_norm")).or_else(|| load(vfs, &format!("{base}_bump")).map(|i| normals_from_heights(&i, 4.0)));
    (normal.map(|i| Image { compressed: None, ..i }), load(vfs, &format!("{base}_gloss")))
}

/// A height image's normals, its height kept in alpha
/// (`Image_HeightmapToNormalmap_BGRA`, `r_shadow_bumpscale_bumpmap` 4).
fn normals_from_heights(image: &Image, scale: f32) -> Image {
    let (w, h) = (image.width as usize, image.height as usize);
    let sum = |x: usize, y: usize| image.rgba[(y * w + x) * 4..][..3].iter().map(|&c| i32::from(c)).sum::<i32>();
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let across = (sum((x + w - 1) % w, y) - sum((x + 1) % w, y)) as f32;
            let down = (sum(x, (y + 1) % h) - sum(x, (y + h - 1) % h)) as f32;
            let up = 255.0 * 6.0 / scale;
            let length = (across * across + down * down + up * up).sqrt();
            rgba.extend([across, down, up].map(|n| (128.0 + n / length * 127.0) as u8));
            rgba.push((sum(x, y) / 3) as u8);
        }
    }
    Image { width: image.width, height: image.height, rgba: Arc::new(rgba), compressed: None }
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
                rgba: Arc::new(rgb.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect()),
                compressed: None,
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

    /// A slope up to the right leans the normal left; a flat image's
    /// normals point straight out.
    #[test]
    fn heights_give_normals() {
        let image = |f: &dyn Fn(u32) -> u8| Image { width: 4, height: 4, rgba: Arc::new((0..16).flat_map(|i| [f(i), f(i), f(i), 255]).collect()), compressed: None };
        let flat = normals_from_heights(&image(&|_| 90), 4.0);
        assert_eq!(flat.rgba[..4], [128, 128, 255, 90]);
        let slope = normals_from_heights(&image(&|i| (i % 4 * 60) as u8), 4.0);
        let p = &slope.rgba[4..8];
        assert!(p[0] < 128 && p[1] == 128 && p[2] > 128 && p[3] == 60, "{p:?}");
    }

    #[test]
    fn pictures_compress_to_fit_their_room() {
        // A 512×384 gradient: halved to 128×96 for 4096 bytes, and back.
        let (w, h) = (512u32, 384u32);
        let rgba: Vec<u8> = (0..w * h).flat_map(|i| [(i % w) as u8, (i / w) as u8, 128, 255]).collect();
        let image = Image { width: w, height: h, rgba: Arc::new(rgba), compressed: None };
        let jpeg = compress(&image, 4096, 10).unwrap();
        assert!(jpeg.len() <= 4096);
        let back = decode(&jpeg, "jpg").unwrap();
        assert_eq!((back.width, back.height), (128, 96));
        // 32×24 for 768 bytes; nothing fits 10.
        assert!(compress(&image, 768, 10).is_some_and(|j| j.len() <= 768));
        assert_eq!(compress(&image, 10, 10), None);
    }

    /// A folder holding `textures/a.png` (one red pixel) as a game folder.
    fn png_folder(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("rexuiz-image-cache-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("textures")).unwrap();
        image::RgbaImage::from_pixel(1, 1, image::Rgba([255, 0, 0, 255])).save(dir.join("textures/a.png")).unwrap();
        dir
    }

    #[test]
    fn a_held_image_is_shared_not_decoded_again() {
        let dir = png_folder("shared");
        let mut vfs = Vfs::new();
        vfs.mount_game_dir(&dir).unwrap();
        let first = load(&vfs, "textures/a").unwrap();
        let second = load(&vfs, "TEXTURES/A.tga").unwrap();
        assert!(Arc::ptr_eq(&first.rgba, &second.rgba));
        assert_eq!((second.width, second.height, second.rgba[0]), (1, 1, 255));
        // Once nothing holds it, it is decoded again.
        drop((first, second));
        let again = load(&vfs, "textures/a").unwrap();
        assert_eq!(again.rgba[..], [255, 0, 0, 255]);
        // A mount can change what a name finds: the cache empties.
        vfs.mount_game_dir(&dir).unwrap();
        let after_mount = load(&vfs, "textures/a").unwrap();
        assert!(!Arc::ptr_eq(&again.rgba, &after_mount.rgba));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn strips_only_a_final_extension() {
        assert_eq!(strip_extension("textures/a/b.tga"), "textures/a/b");
        assert_eq!(strip_extension("textures/a.dir/b"), "textures/a.dir/b");
        assert_eq!(strip_extension("textures/a/b"), "textures/a/b");
    }

    #[test]
    fn the_light_a_surface_gives_off_is_found_beside_its_image() {
        let dir = std::env::temp_dir().join(format!("rexuiz-glow-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("textures")).unwrap();
        // A TGA of one texel: blue, green, red.
        let tga = |bgr: [u8; 3]| [&[0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 24, 0][..], &bgr].concat();
        for (name, bgr) in [("lamp", [1, 2, 3]), ("lamp_glow", [10, 20, 30]), ("old", [1, 2, 3]), ("old_luma", [40, 50, 60]), ("wall", [1, 2, 3])] {
            std::fs::write(dir.join(format!("textures/{name}.tga")), tga(bgr)).unwrap();
        }
        let mut vfs = Vfs::new();
        vfs.mount_game_dir(&dir).unwrap();
        // Beside the image the shader names, whatever the shader's name.
        let mut shaders = ShaderLibrary::default();
        shaders.add_script("hats/pumpkin\n{\n{\nmap textures/lamp.tga\n}\n}\n");
        let light = |name: &str| load_glow(&vfs, &shaders, name).map(|i| i.rgba[..3].to_vec());
        assert_eq!(light("hats/pumpkin"), Some(vec![30, 20, 10]));
        assert_eq!(light("textures/lamp"), Some(vec![30, 20, 10]));
        assert_eq!(light("textures/old"), Some(vec![60, 50, 40]));
        assert_eq!(light("textures/wall"), None);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

