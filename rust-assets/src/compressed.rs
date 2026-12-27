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
}

impl BlockFormat {
    /// Bytes per 4×4 block.
    pub fn block_bytes(self) -> usize {
        match self {
            BlockFormat::Bc1 | BlockFormat::Bc4 => 8,
            _ => 16,
        }
    }

    /// Whether a GPU samples the blocks as the decoded RGBA: true for the
    /// colour formats (BC1, BC2, BC3, BC7).
    pub fn uploadable(self) -> bool {
        matches!(self, BlockFormat::Bc1 | BlockFormat::Bc2 | BlockFormat::Bc3 | BlockFormat::Bc7)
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
        _ => return None,
    })
}

const KTX2_MAGIC: [u8; 12] = [0xAB, b'K', b'T', b'X', b' ', b'2', b'0', 0xBB, b'\r', b'\n', 0x1A, b'\n'];

/// A KTX2 file; `None` when it is not one or holds what is not supported
/// (supercompression, 3D, arrays, cube maps, other formats).
pub fn load_ktx2(data: &[u8]) -> Option<Image> {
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
    match format {
        None => {
            let rgba = level(0)?.get(..width as usize * height as usize * 4)?.to_vec();
            Some(Image { width, height, rgba: Arc::new(rgba), compressed: None })
        }
        Some(format) => {
            let mut blocks = Vec::new();
            for n in 0..levels {
                let (w, h) = mip_size(width, height, n);
                match level(n).and_then(|l| l.get(..level_size(format, w, h))) {
                    Some(l) => blocks.push(l.to_vec()),
                    None => break,
                }
            }
            from_blocks(format, width, height, blocks)
        }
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
