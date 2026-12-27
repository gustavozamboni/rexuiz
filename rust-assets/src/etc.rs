//! An ETC2 encoder for the textures of GPUs without BC compression (most
//! phones: every OpenGL ES 3 and Vulkan Android GPU samples ETC2).
//!
//! Colour blocks use ETC2's "individual" and "differential" modes, the
//! ETC1 ones (every ETC2 decoder reads them): two 2×4 or 4×2 halves, each
//! a base colour and one of 8 tables of brightness steps, 2 bits a pixel.
//! The differential mode is only written when its second colour stays in
//! range, where ETC2 would read the T, H or planar modes instead. Alpha
//! uses EAC: a base value, a multiplier and one of 16 tables, 3 bits a
//! pixel.
//!
//! A block is 8 bytes of colour (`Etc2Rgb`, 4 bits a pixel) or 8 of alpha
//! then 8 of colour (`Etc2Rgba`, 8 bits a pixel). Pixels are numbered down
//! the columns (`x * 4 + y`), as the format stores their bits.

use crate::compressed::Effort;

/// ETC1's brightness steps: index 0 is +small, 1 +large, 2 -small,
/// 3 -large.
const TABLES: [[i32; 2]; 8] = [[2, 8], [5, 17], [9, 29], [13, 42], [18, 60], [24, 80], [33, 106], [47, 183]];

/// EAC's alpha steps.
const ALPHA_TABLES: [[i32; 8]; 16] = [
    [-3, -6, -9, -15, 2, 5, 8, 14],
    [-3, -7, -10, -13, 2, 6, 9, 12],
    [-2, -5, -8, -13, 1, 4, 7, 12],
    [-2, -4, -6, -13, 1, 3, 5, 12],
    [-3, -6, -8, -12, 2, 5, 7, 11],
    [-3, -7, -9, -11, 2, 6, 8, 10],
    [-4, -7, -8, -11, 3, 6, 7, 10],
    [-3, -5, -8, -11, 2, 4, 7, 10],
    [-2, -6, -8, -10, 1, 5, 7, 9],
    [-2, -5, -8, -10, 1, 4, 7, 9],
    [-2, -4, -8, -10, 1, 3, 7, 9],
    [-2, -5, -7, -10, 1, 4, 6, 9],
    [-3, -4, -7, -10, 2, 3, 6, 9],
    [-1, -2, -3, -10, 0, 1, 2, 9],
    [-4, -6, -8, -9, 3, 5, 7, 8],
    [-3, -5, -7, -9, 2, 4, 6, 8],
];

/// Error weights of red, green and blue (the eye sees green best).
const WEIGHTS: [i32; 3] = [3, 6, 1];

/// A 4×4 block's pixels, by `x * 4 + y`.
pub type Block = [[u8; 4]; 16];

fn modifier(table: usize, index: usize) -> i32 {
    let step = TABLES[table][index & 1];
    if index & 2 == 0 { step } else { -step }
}

/// A half block: its 8 pixels' numbers (`x * 4 + y`) and colours.
type Half = [(usize, [i32; 3]); 8];

/// A fit of a half: error, table, and each pixel's step index (in the
/// half's order).
#[derive(Clone, Copy)]
struct Fit {
    error: i64,
    table: usize,
    indices: [u8; 8],
}

/// The best table and steps for `half` around `base`. A step adds the
/// same to the three channels, so each pixel takes the step nearest its
/// weighted difference from the base, then the clamped error is counted.
fn fit_half(base: [i32; 3], half: &Half) -> Fit {
    let total: i32 = WEIGHTS.iter().sum();
    let wanted: [i32; 8] = half.map(|(_, px)| (0..3).map(|c| WEIGHTS[c] * (px[c] - base[c])).sum::<i32>() / total);
    let mut best = Fit { error: i64::MAX, table: 0, indices: [0; 8] };
    for table in 0..8 {
        let [small, large] = TABLES[table];
        let mut error = 0i64;
        let mut indices = [0u8; 8];
        for (n, &(_, px)) in half.iter().enumerate() {
            let d = wanted[n];
            // +small, +large, -small, -large: the nearest by size and sign.
            let index = match (d >= 0, d.abs() * 2 > small + large) {
                (true, false) => 0,
                (true, true) => 1,
                (false, false) => 2,
                (false, true) => 3,
            };
            let m = modifier(table, index);
            error += i64::from((0..3).map(|c| WEIGHTS[c] * ((base[c] + m).clamp(0, 255) - px[c]).pow(2)).sum::<i32>());
            indices[n] = index as u8;
            if error >= best.error {
                break;
            }
        }
        if error < best.error {
            best = Fit { error, table, indices };
        }
    }
    best
}

/// A colour of `bits` bits a channel as 8 bits.
fn expand(c: i32, bits: u32) -> i32 {
    if bits == 4 { c << 4 | c } else { c << 3 | c >> 2 }
}

/// The colours of `bits` bits to try for a half whose average is `avg`:
/// the nearest, and with more effort its neighbours along each channel
/// and the grey axis.
fn candidates(avg: [f32; 3], bits: u32, effort: Effort) -> Vec<[i32; 3]> {
    let max = (1 << bits) - 1;
    let q: [i32; 3] = avg.map(|v| ((v / 255.0) * max as f32).round() as i32);
    let mut out = vec![q];
    if effort == Effort::High {
        for d in [-1, 1] {
            out.push(q.map(|c| c + d));
            for c in 0..3 {
                let mut n = q;
                n[c] += d;
                out.push(n);
            }
        }
    }
    out.retain(|c| c.iter().all(|v| (0..=max).contains(v)));
    out.dedup();
    out
}

/// One colour block (8 bytes) for `block`.
pub fn encode_color(block: &Block, effort: Effort) -> [u8; 8] {
    let mut best: Option<(i64, [u8; 8])> = None;
    for flip in [false, true] {
        // The two halves: left and right columns, or top and bottom rows.
        let mut halves: [Half; 2] = [[(0, [0; 3]); 8]; 2];
        let mut counts = [0usize; 2];
        for (p, px) in block.iter().enumerate() {
            let h = usize::from(if flip { p % 4 >= 2 } else { p / 4 >= 2 });
            halves[h][counts[h]] = (p, [0, 1, 2].map(|c| i32::from(px[c])));
            counts[h] += 1;
        }
        let avg = |h: usize| [0, 1, 2].map(|c| halves[h].iter().map(|(_, px)| px[c] as f32).sum::<f32>() / 8.0);
        let fits = |bits: u32, h: usize| -> Vec<([i32; 3], Fit)> {
            candidates(avg(h), bits, effort).into_iter().map(|c| (c, fit_half(c.map(|v| expand(v, bits)), &halves[h]))).collect()
        };
        // Differential: 5-bit colours, the second within -4..3 of the first.
        let (d0, d1) = (fits(5, 0), fits(5, 1));
        let mut modes = Vec::with_capacity(2);
        if let Some((a, b)) = d0
            .iter()
            .flat_map(|a| d1.iter().map(move |b| (a, b)))
            .filter(|(a, b)| (0..3).all(|c| (-4..=3).contains(&(b.0[c] - a.0[c]))))
            .min_by_key(|(a, b)| a.1.error + b.1.error)
        {
            modes.push((true, *a, *b));
        }
        // Individual: 4-bit colours, unless the differential fit is exact.
        if modes.first().is_none_or(|(_, a, b)| a.1.error + b.1.error > 0) {
            let pick = |v: Vec<([i32; 3], Fit)>| v.into_iter().min_by_key(|f| f.1.error);
            if let (Some(a), Some(b)) = (pick(fits(4, 0)), pick(fits(4, 1))) {
                modes.push((false, a, b));
            }
        }
        for (diff, a, b) in modes {
            let error = a.1.error + b.1.error;
            if best.as_ref().is_some_and(|(e, _)| *e <= error) {
                continue;
            }
            let mut out = [0u8; 8];
            for c in 0..3 {
                out[c] = if diff {
                    ((a.0[c] << 3) | ((b.0[c] - a.0[c]) & 7)) as u8
                } else {
                    ((a.0[c] << 4) | b.0[c]) as u8
                };
            }
            out[3] = ((a.1.table << 5) | (b.1.table << 2) | (usize::from(diff) << 1) | usize::from(flip)) as u8;
            let mut bits = 0u32;
            for (h, fit) in [(0, &a.1), (1, &b.1)] {
                for (n, &(p, _)) in halves[h].iter().enumerate() {
                    let i = u32::from(fit.indices[n]);
                    bits |= ((i >> 1) & 1) << (16 + p) | (i & 1) << p;
                }
            }
            out[4..].copy_from_slice(&bits.to_be_bytes());
            best = Some((error, out));
        }
    }
    best.map_or([0; 8], |(_, b)| b)
}

/// One EAC alpha block (8 bytes) for `alpha`, by `x * 4 + y`.
pub fn encode_alpha(alpha: &[u8; 16], effort: Effort) -> [u8; 8] {
    let (lo, hi) = (i32::from(*alpha.iter().min().unwrap_or(&0)), i32::from(*alpha.iter().max().unwrap_or(&0)));
    let mut best = (i64::MAX, [0u8; 8]);
    for (t, table) in ALPHA_TABLES.iter().enumerate() {
        if lo == hi && t != 13 {
            continue;
        }
        let (min_step, max_step) = (table[3], table[7]);
        // The multiplier that stretches the table over the values, and
        // its neighbours.
        let fit = ((hi - lo) as f32 / (max_step - min_step) as f32).ceil() as i32;
        let spread = if effort == Effort::High { 2 } else { 1 };
        for multiplier in (fit - spread).max(1)..=(fit + spread).min(15) {
            let centre = lo - min_step * multiplier;
            for base in [centre - 1, centre, centre + 1, (lo + hi) / 2].map(|b| b.clamp(0, 255)) {
                let mut error = 0i64;
                let mut bits = 0u64;
                for (p, &a) in alpha.iter().enumerate() {
                    let (e, i) = (0..8).map(|i| (((base + table[i] * multiplier).clamp(0, 255) - i32::from(a)).pow(2), i)).min().unwrap_or((0, 0));
                    error += i64::from(e);
                    bits |= (i as u64) << (45 - 3 * p);
                }
                if error < best.0 {
                    let mut out = [0u8; 8];
                    out[0] = base as u8;
                    out[1] = ((multiplier as u8) << 4) | t as u8;
                    out[2..].copy_from_slice(&bits.to_be_bytes()[2..]);
                    best = (error, out);
                }
            }
        }
    }
    best.1
}

/// The blocks of an RGBA8 image (`width` × `height`, rows from the top),
/// with alpha (16 bytes a block) or without (8). Edge blocks repeat the
/// last row or column.
///
/// Rows of blocks are shared among the processors when there are many.
pub fn encode(rgba: &[u8], width: u32, height: u32, with_alpha: bool, effort: Effort) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let size = if with_alpha { 16 } else { 8 };
    let row_bytes = w.div_ceil(4) * size;
    let mut out = vec![0u8; row_bytes * h.div_ceil(4)];
    let encode_row = |by: usize, row: &mut [u8]| {
        for (bx, dst) in row.chunks_exact_mut(size).enumerate() {
            let mut block: Block = [[0; 4]; 16];
            for (p, px) in block.iter_mut().enumerate() {
                let (x, y) = ((bx * 4 + p / 4).min(w - 1), (by * 4 + p % 4).min(h - 1));
                px.copy_from_slice(&rgba[(y * w + x) * 4..][..4]);
            }
            if with_alpha {
                dst[..8].copy_from_slice(&encode_alpha(&block.map(|p| p[3]), effort));
            }
            dst[size - 8..].copy_from_slice(&encode_color(&block, effort));
        }
    };
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    // Small images are not worth a thread.
    if threads == 1 || w * h < 128 * 128 {
        for (by, row) in out.chunks_exact_mut(row_bytes).enumerate() {
            encode_row(by, row);
        }
        return out;
    }
    let rows_each = h.div_ceil(4).div_ceil(threads);
    std::thread::scope(|scope| {
        for (n, rows) in out.chunks_mut(rows_each * row_bytes).enumerate() {
            let encode_row = &encode_row;
            scope.spawn(move || {
                for (i, row) in rows.chunks_exact_mut(row_bytes).enumerate() {
                    encode_row(n * rows_each + i, row);
                }
            });
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A block decoded by `texture2ddecoder` (an independent decoder) as
    /// RGBA by `x * 4 + y`.
    fn decoded(data: &[u8], with_alpha: bool) -> Block {
        let mut out = [0u32; 16];
        if with_alpha {
            texture2ddecoder::decode_etc2_rgba8_block(data, &mut out);
        } else {
            texture2ddecoder::decode_etc2_rgb_block(data, &mut out);
        }
        // Its pixels are row by row, each B, G, R, A.
        std::array::from_fn(|p| {
            let [b, g, r, a] = out[(p % 4) * 4 + p / 4].to_le_bytes();
            [r, g, b, a]
        })
    }

    fn error(a: &Block, b: &Block, channels: std::ops::Range<usize>) -> i32 {
        a.iter().zip(b).map(|(x, y)| channels.clone().map(|c| (i32::from(x[c]) - i32::from(y[c])).abs()).max().unwrap_or(0)).max().unwrap_or(0)
    }

    #[test]
    fn flat_and_split_blocks_come_back_close() {
        for effort in [Effort::Fast, Effort::High] {
            let flat: Block = [[90, 140, 200, 255]; 16];
            assert!(error(&flat, &decoded(&encode_color(&flat, effort), false), 0..3) <= 8);
            // Left half dark red, right half light blue: two halves far
            // apart need the individual mode, or a vertical split.
            let split: Block = std::array::from_fn(|p| if p / 4 < 2 { [120, 10, 10, 255] } else { [40, 180, 250, 255] });
            assert!(error(&split, &decoded(&encode_color(&split, effort), false), 0..3) <= 24, "{effort:?}");
            // Top and bottom: the flipped halves.
            let rows: Block = std::array::from_fn(|p| if p % 4 < 2 { [250, 250, 250, 255] } else { [0, 0, 0, 255] });
            assert!(error(&rows, &decoded(&encode_color(&rows, effort), false), 0..3) <= 24, "{effort:?}");
        }
    }

    #[test]
    fn alpha_follows_eac() {
        let ramp: Block = std::array::from_fn(|p| [200, 100, 50, (p * 17) as u8]);
        let mut data = encode_alpha(&ramp.map(|p| p[3]), Effort::High).to_vec();
        data.extend(encode_color(&ramp, Effort::High));
        let back = decoded(&data, true);
        // 16 values over 0 to 255 with 8 levels: about 17 apart at worst.
        assert!(error(&ramp, &back, 3..4) <= 20, "{:?}", back.map(|p| p[3]));
        // A see-through mask: 0 and 255 exactly.
        let mask: [u8; 16] = std::array::from_fn(|p| if p % 3 == 0 { 0 } else { 255 });
        let mut data = encode_alpha(&mask, Effort::Fast).to_vec();
        data.extend([0; 8]);
        assert_eq!(decoded(&data, true).map(|p| p[3]), mask);
        let flat = [77u8; 16];
        let mut data = encode_alpha(&flat, Effort::Fast).to_vec();
        data.extend([0; 8]);
        assert_eq!(decoded(&data, true).map(|p| p[3]), flat);
    }

    #[test]
    fn images_cut_into_blocks_with_edges_repeated() {
        // 6×2: two blocks across, one down.
        let rgba: Vec<u8> = (0..12).flat_map(|i| [(i * 20) as u8, 0, 0, 255]).collect();
        assert_eq!(encode(&rgba, 6, 2, false, Effort::Fast).len(), 16);
        assert_eq!(encode(&rgba, 6, 2, true, Effort::Fast).len(), 32);
    }
}
