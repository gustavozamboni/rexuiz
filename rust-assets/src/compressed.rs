//! Block-compressed textures: DDS (DirectDraw Surface, as DarkPlaces'
//! `R_LoadTextureDDSFile` reads them and newer DX10 ones) and KTX2
//! (Khronos), with the mipmaps they carry.
//!
//! A file gives an [`Image`] whose pixels are decoded to RGBA8 (the
//! software decode of `r_texture_dds_swdecode`, which every GPU can use)
//! and, for the block formats GPUs sample directly (BC1, BC2, BC3, BC7),
//! the blocks themselves in [`Image::compressed`], which a renderer that
//! supports them uploads instead: 4 (BC2, BC3, BC7) to 8 (BC1) times
//! less video memory than RGBA8.
//!
//! Supported:
//! - DDS: `DXT1` (BC1), `DXT2`/`DXT3` (BC2), `DXT4`/`DXT5` (BC3), `ATI1`
//!   /`BC4U` (BC4), `ATI2`/`BC5U` (BC5), the DX10 header's BC1 to BC5 and
//!   BC7 (UNORM and SRGB), and uncompressed 32-bit RGBA or BGRA (with or
//!   without alpha) and 24-bit BGR.
//! - KTX2: the same BC formats and `R8G8B8A8`, 2D, one layer and face,
//!   without supercompression (Basis and zstd files are refused).
//!
//! Plain images can be compressed on load ([`compress`], DarkPlaces'
//! `gl_texturecompression`): to BC1/BC3 with the `texpresso` encoder
//! (MIT) for desktop GPUs, or to ETC2 with [`crate::etc`] for the GPUs
//! without BC (most phones). They are kept in a cache, BC as DDS and ETC2
//! as KTX2 files, so that only the first load pays ([`compress_cached`]).
//! ETC2 files are decoded with `texture2ddecoder` (MIT or Apache-2.0) for
//! the GPUs without ETC2.
//!
//! sRGB formats are read as their bytes, like the rest of the textures
//! (DarkPlaces' default `vid_sRGB 0`). BC4 decodes to grey and BC5 to red
//! and green with blue 0 (both are usually masks or normal maps); they are
//! never uploaded compressed, as GPUs read them with other channels.

use crate::image::Image;
use std::sync::Arc;

/// A block format: 4×4 pixels a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockFormat {
    /// 8 bytes a block: RGB and 1-bit alpha (DXT1).
    Bc1,
    /// 16 bytes: explicit 4-bit alpha (DXT3).
    Bc2,
    /// 16 bytes: interpolated alpha (DXT5).
    Bc3,
    /// 8 bytes: one channel.
    Bc4,
    /// 16 bytes: two channels.
    Bc5,
    /// 16 bytes: RGBA, high quality.
    Bc7,
    /// 8 bytes: ETC2 RGB.
    Etc2Rgb,
    /// 16 bytes: EAC alpha, then ETC2 RGB.
    Etc2Rgba,
}

/// The block formats a GPU samples: what [`compress`] makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// BC1 or BC3: desktop GPUs (`TEXTURE_COMPRESSION_BC`).
    Bc,
    /// ETC2 RGB or RGBA: OpenGL ES 3 and most Vulkan phone GPUs
    /// (`TEXTURE_COMPRESSION_ETC2`).
    Etc2,
}

impl BlockFormat {
    /// Bytes per 4×4 block.
    pub fn block_bytes(self) -> usize {
        match self {
            BlockFormat::Bc1 | BlockFormat::Bc4 | BlockFormat::Etc2Rgb => 8,
            _ => 16,
        }
    }

    /// Whether a GPU samples the blocks as the decoded RGBA: true for the
    /// colour formats (BC1, BC2, BC3, BC7, ETC2).
    pub fn uploadable(self) -> bool {
        !matches!(self, BlockFormat::Bc4 | BlockFormat::Bc5)
    }
}

/// The blocks of a compressed texture, from the largest mip level down.
#[derive(Debug)]
pub struct Compressed {
    pub format: BlockFormat,
    /// Level 0's size in pixels.
    pub width: u32,
    pub height: u32,
    /// Each level's blocks, `ceil(w/4) × ceil(h/4)` of them, row by row.
    pub levels: Vec<Vec<u8>>,
    /// The decoded pixels these blocks stand for: a renderer uses the
    /// blocks only while the image's pixels are still these
    /// ([`Image::blocks`]).
    pub(crate) decoded: std::sync::Weak<Vec<u8>>,
}

/// Equal when the format, size and blocks are.
impl PartialEq for Compressed {
    fn eq(&self, other: &Self) -> bool {
        (self.format, self.width, self.height, &self.levels) == (other.format, other.width, other.height, &other.levels)
    }
}

impl Eq for Compressed {}

/// Bytes of the blocks of a `width` × `height` level.
pub fn level_size(format: BlockFormat, width: u32, height: u32) -> usize {
    width.div_ceil(4) as usize * height.div_ceil(4) as usize * format.block_bytes()
}

/// Level `level`'s size: halved, at least 1.
pub fn mip_size(width: u32, height: u32, level: usize) -> (u32, u32) {
    ((width >> level).max(1), (height >> level).max(1))
}

/// The RGBA8 pixels of one level of blocks.
pub fn decode_level(format: BlockFormat, width: u32, height: u32, blocks: &[u8]) -> Option<Vec<u8>> {
    if blocks.len() < level_size(format, width, height) {
        return None;
    }
    let (w, h) = (width as usize, height as usize);
    let mut rgba = vec![0u8; w * h * 4];
    let mut block = [0u8; 4 * 4 * 4];
    let mut two = [0u8; 4 * 4 * 2];
    let size = format.block_bytes();
    for (n, data) in blocks.chunks_exact(size).take(level_size(format, width, height) / size).enumerate() {
        let (bx, by) = (n % w.div_ceil(4), n / w.div_ceil(4));
        match format {
            BlockFormat::Bc1 => bcdec_rs::bc1(data, &mut block, 16),
            BlockFormat::Bc2 => bcdec_rs::bc2(data, &mut block, 16),
            BlockFormat::Bc3 => bcdec_rs::bc3(data, &mut block, 16),
            BlockFormat::Bc7 => bcdec_rs::bc7(data, &mut block, 16),
            BlockFormat::Etc2Rgb | BlockFormat::Etc2Rgba => {
                let mut out = [0u32; 16];
                if format == BlockFormat::Etc2Rgb {
                    texture2ddecoder::decode_etc2_rgb_block(data, &mut out);
                } else {
                    texture2ddecoder::decode_etc2_rgba8_block(data, &mut out);
                }
                // Row by row, each B, G, R, A.
                for (i, px) in out.iter().enumerate() {
                    let [b, g, r, a] = px.to_le_bytes();
                    block[i * 4..i * 4 + 4].copy_from_slice(&[r, g, b, a]);
                }
            }
            BlockFormat::Bc4 => {
                bcdec_rs::bc4(data, &mut two[..16], 4, false);
                for i in 0..16 {
                    block[i * 4..i * 4 + 4].copy_from_slice(&[two[i], two[i], two[i], 255]);
                }
            }
            BlockFormat::Bc5 => {
                bcdec_rs::bc5(data, &mut two, 8, false);
                for i in 0..16 {
                    block[i * 4..i * 4 + 4].copy_from_slice(&[two[i * 2], two[i * 2 + 1], 0, 255]);
                }
            }
        }
        // The block's pixels inside the level (edge blocks are cut).
        for y in 0..4 {
            for x in 0..4 {
                let (px, py) = (bx * 4 + x, by * 4 + y);
                if px < w && py < h {
                    rgba[(py * w + px) * 4..][..4].copy_from_slice(&block[(y * 4 + x) * 4..][..4]);
                }
            }
        }
    }
    Some(rgba)
}

/// An image from level 0 of `levels`, with the blocks kept when the GPU
/// can use them.
fn from_blocks(format: BlockFormat, width: u32, height: u32, levels: Vec<Vec<u8>>) -> Option<Image> {
    let rgba = Arc::new(decode_level(format, width, height, levels.first()?)?);
    let compressed = format.uploadable().then(|| Arc::new(Compressed { format, width, height, levels, decoded: Arc::downgrade(&rgba) }));
    Some(Image { width, height, rgba, compressed })
}

/// Cut `data` from `at` into up to `count` levels of blocks; stops at the
/// first level the data does not hold.
fn cut_levels(format: BlockFormat, width: u32, height: u32, data: &[u8], mut at: usize, count: usize) -> Vec<Vec<u8>> {
    let mut levels = Vec::new();
    for level in 0..count.max(1) {
        let (w, h) = mip_size(width, height, level);
        let size = level_size(format, w, h);
        let Some(bytes) = data.get(at..at + size) else { break };
        levels.push(bytes.to_vec());
        at += size;
    }
    levels
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

const DDSD_MIPMAPCOUNT: u32 = 0x20000;
const DDPF_ALPHAPIXELS: u32 = 0x1;
const DDPF_FOURCC: u32 = 0x4;
const DDPF_RGB: u32 = 0x40;

/// DXGI formats of the DX10 header.
fn dxgi_format(code: u32) -> Option<BlockFormat> {
    Some(match code {
        70..=72 => BlockFormat::Bc1,
        73..=75 => BlockFormat::Bc2,
        76..=78 => BlockFormat::Bc3,
        79..=81 => BlockFormat::Bc4,
        82..=84 => BlockFormat::Bc5,
        97..=99 => BlockFormat::Bc7,
        _ => return None,
    })
}

/// The blocks of a compressed DDS file, without decoding them: format,
/// size and levels; `None` for other files.
pub fn dds_blocks(data: &[u8]) -> Option<(BlockFormat, u32, u32, Vec<Vec<u8>>)> {
    if data.get(..4)? != b"DDS " || u32_at(data, 4)? != 124 || u32_at(data, 80)? & DDPF_FOURCC == 0 {
        return None;
    }
    let format = match data.get(84..88)? {
        b"DXT1" => BlockFormat::Bc1,
        b"DXT3" => BlockFormat::Bc2,
        b"DXT5" => BlockFormat::Bc3,
        b"DX10" => return None,
        _ => return None,
    };
    let (height, width) = (u32_at(data, 12)?, u32_at(data, 16)?);
    let mips = if u32_at(data, 8)? & DDSD_MIPMAPCOUNT != 0 { u32_at(data, 28)?.max(1) as usize } else { 1 };
    let levels = cut_levels(format, width, height, data, 128, mips);
    (!levels.is_empty()).then_some((format, width, height, levels))
}

/// A DDS file of `format` blocks (BC1, BC2 or BC3) with `levels`, as
/// [`load_dds`] and DarkPlacesRM's `R_LoadTextureDDSFile` read them.
pub fn write_dds(format: BlockFormat, width: u32, height: u32, levels: &[Vec<u8>]) -> Option<Vec<u8>> {
    let fourcc = match format {
        BlockFormat::Bc1 => b"DXT1",
        BlockFormat::Bc2 => b"DXT3",
        BlockFormat::Bc3 => b"DXT5",
        _ => return None,
    };
    let mut d = vec![0u8; 128];
    d[..4].copy_from_slice(b"DDS ");
    let mut put = |at: usize, v: u32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
    put(4, 124);
    // Caps, height, width, pixel format, linear size and mipmap count.
    put(8, 0x1 | 0x2 | 0x4 | 0x1000 | 0x80000 | DDSD_MIPMAPCOUNT);
    put(12, height);
    put(16, width);
    put(20, levels.first()?.len() as u32);
    put(28, levels.len() as u32);
    put(76, 32);
    put(80, DDPF_FOURCC);
    // DDSCAPS_TEXTURE, plus COMPLEX and MIPMAP with mipmaps.
    put(108, 0x1000 | if levels.len() > 1 { 0x8 | 0x400000 } else { 0 });
    d[84..88].copy_from_slice(fourcc);
    for level in levels {
        d.extend_from_slice(level);
    }
    Some(d)
}

/// How hard [`compress`] works: DarkPlaces' `gl_texturecompression` 1
/// (fast, lower quality) or 2 (slow, high quality).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effort {
    Fast,
    High,
}

/// Halve RGBA8 pixels with a 2×2 box filter (odd sizes repeat the last
/// row or column), as the renderer makes its mipmaps.
pub fn half(width: u32, height: u32, rgba: &[u8]) -> (u32, u32, Vec<u8>) {
    let (w, h) = ((width / 2).max(1), (height / 2).max(1));
    let at = |x: u32, y: u32, c: usize| u32::from(rgba[((y.min(height - 1) * width + x.min(width - 1)) * 4) as usize + c]);
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            for c in 0..4 {
                let sum = at(2 * x, 2 * y, c) + at(2 * x + 1, 2 * y, c) + at(2 * x, 2 * y + 1, c) + at(2 * x + 1, 2 * y + 1, c);
                out.push(((sum + 2) / 4) as u8);
            }
        }
    }
    (w, h, out)
}

/// `image`'s blocks with a full mipmap chain for `target`: BC1 or ETC2 RGB
/// when it is opaque, BC3 or ETC2 RGBA (smooth alpha) otherwise, as
/// DarkPlaces picks DXT1 or DXT5. `None` when a side is not a multiple of
/// 4 (GPUs need whole blocks) or below 4.
pub fn compress(image: &Image, effort: Effort, target: Target) -> Option<Compressed> {
    let (width, height) = (image.width, image.height);
    if width % 4 != 0 || height % 4 != 0 || width < 4 || height < 4 {
        return None;
    }
    let opaque = image.rgba.chunks_exact(4).all(|p| p[3] == 255);
    if target == Target::Etc2 {
        let format = if opaque { BlockFormat::Etc2Rgb } else { BlockFormat::Etc2Rgba };
        let mut levels = Vec::new();
        let (mut w, mut h, mut pixels) = (width, height, image.rgba.to_vec());
        loop {
            levels.push(crate::etc::encode(&pixels, w, h, !opaque, effort));
            if w == 1 && h == 1 {
                break;
            }
            (w, h, pixels) = half(w, h, &pixels);
        }
        return Some(Compressed { format, width, height, levels, decoded: Arc::downgrade(&image.rgba) });
    }
    let (format, encoder) = if opaque { (BlockFormat::Bc1, texpresso::Format::Bc1) } else { (BlockFormat::Bc3, texpresso::Format::Bc3) };
    let params = texpresso::Params {
        algorithm: match effort {
            Effort::Fast => texpresso::Algorithm::RangeFit,
            Effort::High => texpresso::Algorithm::ClusterFit,
        },
        ..Default::default()
    };
    let mut levels = Vec::new();
    let (mut w, mut h, mut pixels) = (width, height, image.rgba.to_vec());
    loop {
        let mut blocks = vec![0u8; encoder.compressed_size(w as usize, h as usize)];
        encoder.compress(&pixels, w as usize, h as usize, params, &mut blocks);
        levels.push(blocks);
        if w == 1 && h == 1 {
            break;
        }
        (w, h, pixels) = half(w, h, &pixels);
    }
    Some(Compressed { format, width, height, levels, decoded: Arc::downgrade(&image.rgba) })
}

/// FNV-1a, 64 bits: the cache's key for a file's bytes.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3))
}

/// [`compress`] `image`, decoded from the file bytes `source`, through a
/// cache in `cache` of DDS files (BC) or KTX2 files (ETC2): named by the
/// bytes' hash, length and the effort, so a changed file is compressed
/// again. A cache that cannot be read or written only costs the time to
/// compress.
pub fn compress_cached(image: &Image, source: &[u8], effort: Effort, target: Target, cache: &std::path::Path) -> Option<Arc<Compressed>> {
    let effort_tag = match effort {
        Effort::Fast => 1,
        Effort::High => 2,
    };
    let extension = match target {
        Target::Bc => "dds",
        Target::Etc2 => "ktx2",
    };
    let path = cache.join(format!("{:016x}-{:x}-{effort_tag}.{extension}", fnv(source), source.len()));
    let read = |d: Vec<u8>| match target {
        Target::Bc => dds_blocks(&d),
        Target::Etc2 => ktx2_blocks(&d),
    };
    if let Some((format, width, height, levels)) = std::fs::read(&path).ok().and_then(read)
        && (width, height) == (image.width, image.height)
    {
        return Some(Arc::new(Compressed { format, width, height, levels, decoded: Arc::downgrade(&image.rgba) }));
    }
    let compressed = compress(image, effort, target)?;
    let file = match target {
        Target::Bc => write_dds(compressed.format, compressed.width, compressed.height, &compressed.levels),
        Target::Etc2 => write_ktx2(compressed.format, compressed.width, compressed.height, &compressed.levels),
    };
    if let Some(data) = file {
        // Written aside then renamed: a reader never sees half a file.
        let partial = path.with_extension(format!("{}.part", std::process::id()));
        if std::fs::create_dir_all(cache).is_ok() && std::fs::write(&partial, data).is_ok() && std::fs::rename(&partial, &path).is_err() {
            let _ = std::fs::remove_file(&partial);
        }
    }
    Some(Arc::new(compressed))
}

/// A DDS file; `None` when it is not one or its format is not supported.
pub fn load_dds(data: &[u8]) -> Option<Image> {
    if data.get(..4)? != b"DDS " || u32_at(data, 4)? != 124 {
        return None;
    }
    let flags = u32_at(data, 8)?;
    let height = u32_at(data, 12)?;
    let width = u32_at(data, 16)?;
    if width == 0 || height == 0 || width > 16384 || height > 16384 {
        return None;
    }
    let mips = if flags & DDSD_MIPMAPCOUNT != 0 { u32_at(data, 28)?.max(1) as usize } else { 1 };
    // The pixel format, at 76.
    let pf_flags = u32_at(data, 80)?;
    let fourcc = data.get(84..88)?;
    let mut at = 128;
    if pf_flags & DDPF_FOURCC != 0 {
        let format = match fourcc {
            b"DXT1" => BlockFormat::Bc1,
            b"DXT2" | b"DXT3" => BlockFormat::Bc2,
            b"DXT4" | b"DXT5" => BlockFormat::Bc3,
            b"ATI1" | b"BC4U" => BlockFormat::Bc4,
            b"ATI2" | b"BC5U" => BlockFormat::Bc5,
            b"DX10" => {
                at += 20;
                // Only 2D textures (resource dimension 3), one of them.
                if u32_at(data, 132)? != 3 || u32_at(data, 140)? > 1 {
                    return None;
                }
                dxgi_format(u32_at(data, 128)?)?
            }
            _ => return None,
        };
        return from_blocks(format, width, height, cut_levels(format, width, height, data, at, mips));
    }
    if pf_flags & DDPF_RGB == 0 {
        return None;
    }
    // Uncompressed: the bit count and the channel masks.
    let bits = u32_at(data, 88)?;
    let masks = [u32_at(data, 92)?, u32_at(data, 96)?, u32_at(data, 100)?, u32_at(data, 104)?];
    let has_alpha = pf_flags & DDPF_ALPHAPIXELS != 0;
    let bytes = match bits {
        32 => 4,
        24 => 3,
        _ => return None,
    };
    let shift = |mask: u32| (mask != 0).then(|| mask.trailing_zeros());
    let pixels = data.get(at..at + width as usize * height as usize * bytes)?;
    let rgba = pixels
        .chunks_exact(bytes)
        .flat_map(|p| {
            let v = p.iter().rev().fold(0u32, |v, b| v << 8 | u32::from(*b));
            let channel = |mask: u32, default: u8| shift(mask).map_or(default, |s| ((v & mask) >> s) as u8);
            [channel(masks[0], 0), channel(masks[1], 0), channel(masks[2], 0), if has_alpha { channel(masks[3], 255) } else { 255 }]
        })
        .collect();
    Some(Image { width, height, rgba: Arc::new(rgba), compressed: None })
}

/// KTX2's Vulkan formats: blocks, or `None` for RGBA8.
fn vk_format(code: u32) -> Option<Option<BlockFormat>> {
    Some(match code {
        37 | 43 => None,
        131..=134 => Some(BlockFormat::Bc1),
        135 | 136 => Some(BlockFormat::Bc2),
        137 | 138 => Some(BlockFormat::Bc3),
        139 | 140 => Some(BlockFormat::Bc4),
        141 | 142 => Some(BlockFormat::Bc5),
        145 | 146 => Some(BlockFormat::Bc7),
        147 | 148 => Some(BlockFormat::Etc2Rgb),
        151 | 152 => Some(BlockFormat::Etc2Rgba),
        _ => return None,
    })
}

const KTX2_MAGIC: [u8; 12] = [0xAB, b'K', b'T', b'X', b' ', b'2', b'0', 0xBB, b'\r', b'\n', 0x1A, b'\n'];

/// The blocks of a block-compressed KTX2 file, without decoding them:
/// format, size and levels; `None` for other files.
pub fn ktx2_blocks(data: &[u8]) -> Option<(BlockFormat, u32, u32, Vec<Vec<u8>>)> {
    let (format, width, height, levels) = ktx2_levels(data)?;
    Some((format?, width, height, levels))
}

/// A KTX2 file of ETC2 blocks with `levels`, without supercompression,
/// with the basic format descriptor the KTX2 specification asks for.
pub fn write_ktx2(format: BlockFormat, width: u32, height: u32, levels: &[Vec<u8>]) -> Option<Vec<u8>> {
    // Vulkan format, and the descriptor's samples: (bit offset, channel).
    let (vk, samples): (u32, &[(u16, u8)]) = match format {
        BlockFormat::Etc2Rgb => (147, &[(0, 2)]),
        BlockFormat::Etc2Rgba => (151, &[(0, 15), (64, 2)]),
        _ => return None,
    };
    let mut dfd = Vec::new();
    let block_size = 24 + 16 * samples.len() as u32;
    dfd.extend((4 + block_size).to_le_bytes());
    dfd.extend(0u32.to_le_bytes()); // Khronos vendor, basic descriptor
    dfd.extend(2u16.to_le_bytes()); // version
    dfd.extend((block_size as u16).to_le_bytes());
    // ETC2 colour model, BT.709 primaries, linear transfer, straight alpha;
    // 4×4 blocks of `block_bytes`.
    dfd.extend([161, 1, 1, 0, 3, 3, 0, 0, format.block_bytes() as u8, 0, 0, 0, 0, 0, 0, 0]);
    for &(offset, channel) in samples {
        dfd.extend(offset.to_le_bytes());
        dfd.extend([63, channel, 0, 0, 0, 0]);
        dfd.extend(0u32.to_le_bytes());
        dfd.extend(u32::MAX.to_le_bytes());
    }
    let header = 80 + 24 * levels.len();
    let mut out = KTX2_MAGIC.to_vec();
    for v in [vk, 1, width, height, 0, 0, 1, levels.len() as u32, 0] {
        out.extend(v.to_le_bytes());
    }
    out.extend((header as u32).to_le_bytes());
    out.extend((dfd.len() as u32).to_le_bytes());
    out.extend([0u8; 24]); // no key/value data, no supercompression data
    // The levels follow the descriptor, smallest first, each aligned on
    // its block size.
    let mut at = header + dfd.len();
    let mut offsets = vec![0usize; levels.len()];
    for (n, level) in levels.iter().enumerate().rev() {
        at = at.next_multiple_of(format.block_bytes());
        offsets[n] = at;
        at += level.len();
    }
    for (n, level) in levels.iter().enumerate() {
        out.extend((offsets[n] as u64).to_le_bytes());
        out.extend((level.len() as u64).to_le_bytes());
        out.extend((level.len() as u64).to_le_bytes());
    }
    out.extend(dfd);
    for (n, level) in levels.iter().enumerate().rev() {
        out.resize(offsets[n], 0);
        out.extend(level);
    }
    Some(out)
}

/// A KTX2 file's format (`None` for RGBA8), size and levels.
#[allow(clippy::type_complexity)]
fn ktx2_levels(data: &[u8]) -> Option<(Option<BlockFormat>, u32, u32, Vec<Vec<u8>>)> {
    if data.get(..12)? != KTX2_MAGIC {
        return None;
    }
    let format = vk_format(u32_at(data, 12)?)?;
    let (width, height) = (u32_at(data, 20)?, u32_at(data, 24)?);
    let (depth, layers, faces) = (u32_at(data, 28)?, u32_at(data, 32)?, u32_at(data, 36)?);
    let levels = u32_at(data, 40)?.max(1) as usize;
    let supercompression = u32_at(data, 44)?;
    if width == 0 || height == 0 || width > 16384 || height > 16384 || depth > 1 || layers > 1 || faces != 1 || supercompression != 0 {
        return None;
    }
    // The level index at 80: offset and length (u64 each), then the
    // uncompressed length, for each level from the largest.
    let level = |n: usize| -> Option<&[u8]> {
        let at = 80 + n * 24;
        let offset = usize::try_from(u64::from_le_bytes(data.get(at..at + 8)?.try_into().ok()?)).ok()?;
        let length = usize::try_from(u64::from_le_bytes(data.get(at + 8..at + 16)?.try_into().ok()?)).ok()?;
        data.get(offset..offset.checked_add(length)?)
    };
    let mut blocks = Vec::new();
    for n in 0..levels {
        let (w, h) = mip_size(width, height, n);
        let size = match format {
            None => w as usize * h as usize * 4,
            Some(format) => level_size(format, w, h),
        };
        match level(n).and_then(|l| l.get(..size)) {
            Some(l) => blocks.push(l.to_vec()),
            None => break,
        }
    }
    (!blocks.is_empty()).then_some((format, width, height, blocks))
}

/// A KTX2 file; `None` when it is not one or holds what is not supported
/// (supercompression, 3D, arrays, cube maps, other formats).
pub fn load_ktx2(data: &[u8]) -> Option<Image> {
    match ktx2_levels(data)? {
        (None, width, height, mut levels) => Some(Image { width, height, rgba: Arc::new(levels.swap_remove(0)), compressed: None }),
        (Some(format), width, height, levels) => from_blocks(format, width, height, levels),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A BC1 block of one colour: both end points `color` (RGB565), all
    /// indices 0.
    fn bc1_block(color: u16) -> [u8; 8] {
        let c = color.to_le_bytes();
        [c[0], c[1], c[0], c[1], 0, 0, 0, 0]
    }

    fn dds_header(width: u32, height: u32, mips: u32, fourcc: &[u8; 4]) -> Vec<u8> {
        let mut d = vec![0u8; 128];
        d[..4].copy_from_slice(b"DDS ");
        d[4..8].copy_from_slice(&124u32.to_le_bytes());
        d[8..12].copy_from_slice(&(0x1007 | DDSD_MIPMAPCOUNT).to_le_bytes());
        d[12..16].copy_from_slice(&height.to_le_bytes());
        d[16..20].copy_from_slice(&width.to_le_bytes());
        d[28..32].copy_from_slice(&mips.to_le_bytes());
        d[76..80].copy_from_slice(&32u32.to_le_bytes());
        d[80..84].copy_from_slice(&DDPF_FOURCC.to_le_bytes());
        d[84..88].copy_from_slice(fourcc);
        d
    }

    #[test]
    fn dxt1_files_decode_and_keep_their_mipmaps() {
        // 8×4: two red blocks, then the 4×2 and 2×1 levels (one block
        // each), green and blue.
        let mut d = dds_header(8, 4, 3, b"DXT1");
        d.extend(bc1_block(0xF800));
        d.extend(bc1_block(0xF800));
        d.extend(bc1_block(0x07E0));
        d.extend(bc1_block(0x001F));
        let image = load_dds(&d).unwrap();
        assert_eq!((image.width, image.height), (8, 4));
        assert_eq!(&image.rgba[..4], &[255, 0, 0, 255]);
        assert_eq!(&image.rgba[(3 * 8 + 7) * 4..], &[255, 0, 0, 255]);
        let blocks = image.blocks().unwrap();
        assert_eq!(blocks.format, BlockFormat::Bc1);
        assert_eq!(blocks.levels.len(), 3);
        assert_eq!(decode_level(BlockFormat::Bc1, 2, 1, &blocks.levels[2]).unwrap(), vec![0, 0, 255, 255, 0, 0, 255, 255]);
        // Missing levels are left out; a cut first level is no image.
        assert_eq!(load_dds(&d[..d.len() - 8]).unwrap().blocks().unwrap().levels.len(), 2);
        assert!(load_dds(&d[..128 + 8]).is_none());
    }

    #[test]
    fn changed_pixels_drop_the_blocks() {
        let mut d = dds_header(4, 4, 1, b"DXT1");
        d.extend(bc1_block(0xFFFF));
        let mut image = load_dds(&d).unwrap();
        let copy = image.clone();
        assert!(copy.blocks().is_some());
        Arc::make_mut(&mut image.rgba)[0] = 0;
        assert!(image.blocks().is_none(), "the pixels are no longer the blocks'");
        assert!(copy.blocks().is_some());
    }

    #[test]
    fn compressed_images_round_trip_through_the_cache() {
        // 8×4: left half red, right half see-through green.
        let rgba: Vec<u8> = (0..32).flat_map(|i| if i % 8 < 4 { [255, 0, 0, 255] } else { [0, 255, 0, 0] }).collect();
        let image = Image { width: 8, height: 4, rgba: Arc::new(rgba), compressed: None };
        let c = compress(&image, Effort::Fast, Target::Bc).unwrap();
        // Alpha: BC3; 8×4, 4×2, 2×1, 1×1.
        assert_eq!((c.format, c.levels.len()), (BlockFormat::Bc3, 4));
        assert_eq!(decode_level(c.format, 8, 4, &c.levels[0]).unwrap(), *image.rgba);
        let opaque = Image { width: 4, height: 4, rgba: Arc::new(vec![9; 64].iter().enumerate().map(|(i, v)| if i % 4 == 3 { 255 } else { *v }).collect()), compressed: None };
        assert_eq!(compress(&opaque, Effort::High, Target::Bc).unwrap().format, BlockFormat::Bc1);
        assert!(compress(&Image { width: 6, height: 4, rgba: Arc::new(vec![0; 96]), compressed: None }, Effort::Fast, Target::Bc).is_none());
        // The cache: written once, then read back as the same blocks.
        let dir = std::env::temp_dir().join(format!("rexuiz-texture-cache-test-{}", std::process::id()));
        let first = compress_cached(&image, b"source", Effort::Fast, Target::Bc, &dir).unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let file = std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
        assert!(dds_blocks(&std::fs::read(&file).unwrap()).is_some(), "the cache reads its own files");
        let again = compress_cached(&image, b"source", Effort::Fast, Target::Bc, &dir).unwrap();
        assert_eq!(*first, *again);
        let loaded = load_dds(&std::fs::read(std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path()).unwrap()).unwrap();
        assert_eq!(loaded.rgba, image.rgba);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn etc2_images_round_trip_through_a_ktx2_cache() {
        // 8×8 in four flat quarters, half of it see-through.
        let rgba: Vec<u8> = (0..64)
            .flat_map(|i| {
                let (x, y) = (i % 8, i / 8);
                [if x < 4 { 200 } else { 30 }, if y < 4 { 160 } else { 60 }, 90, if x < 4 { 255 } else { 0 }]
            })
            .collect();
        let image = Image { width: 8, height: 8, rgba: Arc::new(rgba), compressed: None };
        let c = compress(&image, Effort::Fast, Target::Etc2).unwrap();
        assert_eq!((c.format, c.levels.len(), c.levels[0].len()), (BlockFormat::Etc2Rgba, 4, 4 * 16));
        let back = decode_level(c.format, 8, 8, &c.levels[0]).unwrap();
        assert!(back.iter().zip(image.rgba.iter()).all(|(a, b)| a.abs_diff(*b) <= 8), "{back:?}");
        let dir = std::env::temp_dir().join(format!("rexuiz-etc2-cache-test-{}", std::process::id()));
        let first = compress_cached(&image, b"etc", Effort::Fast, Target::Etc2, &dir).unwrap();
        let file = std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
        assert_eq!(file.extension().unwrap(), "ktx2");
        let data = std::fs::read(&file).unwrap();
        assert!(ktx2_blocks(&data).is_some(), "the cache reads its own files");
        assert_eq!(*first, *compress_cached(&image, b"etc", Effort::Fast, Target::Etc2, &dir).unwrap());
        // A loaded ETC2 file keeps its blocks and decodes to the same pixels.
        let loaded = load_ktx2(&data).unwrap();
        assert_eq!(*loaded.rgba, back);
        assert_eq!(loaded.blocks().unwrap().levels, c.levels);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn uncompressed_dds_follow_their_masks() {
        let mut d = dds_header(1, 1, 1, b"\0\0\0\0");
        d[80..84].copy_from_slice(&(DDPF_RGB | DDPF_ALPHAPIXELS).to_le_bytes());
        d[88..92].copy_from_slice(&32u32.to_le_bytes());
        // BGRA in memory: A8R8G8B8.
        for (i, m) in [0x00FF_0000u32, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000].iter().enumerate() {
            d[92 + i * 4..96 + i * 4].copy_from_slice(&m.to_le_bytes());
        }
        d.extend([30, 20, 10, 40]);
        let image = load_dds(&d).unwrap();
        assert_eq!(*image.rgba, vec![10, 20, 30, 40]);
        assert!(image.compressed.is_none());
    }

    #[test]
    fn ktx2_bc1_files_load_and_supercompressed_ones_do_not() {
        let mut d = KTX2_MAGIC.to_vec();
        for v in [131u32, 1, 4, 4, 0, 0, 1, 1, 0] {
            d.extend(v.to_le_bytes());
        }
        d.resize(80, 0);
        let offset = 80 + 24u64;
        d.extend(offset.to_le_bytes());
        d.extend(8u64.to_le_bytes());
        d.extend(8u64.to_le_bytes());
        d.extend(bc1_block(0x07E0));
        let image = load_ktx2(&d).unwrap();
        assert_eq!(&image.rgba[..4], &[0, 255, 0, 255]);
        assert_eq!(image.blocks().unwrap().levels.len(), 1);
        d[44] = 2; // zstd
        assert!(load_ktx2(&d).is_none());
    }
}
