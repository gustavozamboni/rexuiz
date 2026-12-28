//! QuakeC's arithmetic as DarkPlacesRM computes it, bit for bit: the
//! `bound`, `min` and `max` builtins (C macros in `mathlib.h`, which keep
//! the second value on a tie, so `-0` against `+0` matters), the bit
//! operators on floats and the vector operators. The server's builtins
//! and the Rust rules share them, so a rule and the QuakeC agree.

/// `bound(lo, value, hi)` (`VM_bound`): `value` when it is from `lo` up
/// to `hi`, `hi` above, `lo` below (or `NaN`); `hi` when the bounds cross
/// and `value` is at least `lo`.
pub fn bound(lo: f32, value: f32, hi: f32) -> f32 {
    if value >= lo {
        if value < hi { value } else { hi }
    } else {
        lo
    }
}

/// `min` (`VM_min`) of its arguments: with two, the first only if it is
/// below the second; with more, the first lowest.
pub fn min(values: &[f32]) -> f32 {
    match values {
        [a, b] => {
            if a < b {
                *a
            } else {
                *b
            }
        }
        [first, rest @ ..] => rest.iter().fold(*first, |f, &v| if f > v { v } else { f }),
        [] => 0.0,
    }
}

/// `max` (`VM_max`) of its arguments: with two, the first only if it is
/// above the second; with more, the first highest.
pub fn max(values: &[f32]) -> f32 {
    match values {
        [a, b] => {
            if a > b {
                *a
            } else {
                *b
            }
        }
        [first, rest @ ..] => rest.iter().fold(*first, |f, &v| if f < v { v } else { f }),
        [] => 0.0,
    }
}

/// The element FTEQCC's getter of an `N`-element array (`name##GET`)
/// reads for `index`: it searches with `index < k` from 1 to `N - 1`, so
/// it gives the integer part of a fraction, 0 below 1, and the last
/// element past the end or for `NaN`.
pub fn array_index(index: f32, len: usize) -> usize {
    let last = len.saturating_sub(1);
    if index < 1.0 {
        0
    } else if index < last as f32 {
        index as usize
    } else {
        last
    }
}

/// QuakeC's `&` on floats: both truncated to integers.
pub fn bitand(a: f32, b: i32) -> f32 {
    ((a as i32) & b) as f32
}

/// QuakeC's `|` on floats: both truncated to integers.
pub fn bitor(a: f32, b: i32) -> f32 {
    ((a as i32) | b) as f32
}

/// QuakeC's `vector * float`, `float * vector` (one in the other order:
/// the products are the same).
pub fn scale(v: [f32; 3], f: f32) -> [f32; 3] {
    v.map(|c| c * f)
}

/// QuakeC's `vector + vector`.
pub fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// QuakeC's `vector - vector`.
pub fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// QuakeC's `vector * vector`: the dot product, in floats.
pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `vlen` (`VM_vlen`): in double precision.
pub fn vlen(v: [f32; 3]) -> f32 {
    let v = v.map(f64::from);
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn array_getters_floor_and_clamp() {
        let at = |i| array_index(i, 39);
        assert_eq!([at(-3.0), at(0.0), at(0.99), at(1.0), at(1.5), at(37.9), at(38.0), at(1e9), at(f32::NAN)], [0, 0, 0, 1, 1, 37, 38, 38, 38]);
        assert_eq!(array_index(5.0, 1), 0);
    }

    /// The sign of a zero.
    fn negative(x: f32) -> bool {
        x.is_sign_negative()
    }

    #[test]
    fn ties_keep_the_second_value_with_two() {
        assert!(negative(min(&[0.0, -0.0])) && !negative(min(&[-0.0, 0.0])));
        assert!(negative(max(&[0.0, -0.0])) && !negative(max(&[-0.0, 0.0])));
        // With more, the first one stays.
        assert!(!negative(max(&[0.0, -0.0, -1.0])));
        assert_eq!(max(&[1.0, 5.0, 3.0]), 5.0);
        assert_eq!(min(&[4.0, 2.0, 3.0]), 2.0);
    }

    #[test]
    fn bound_as_the_engine() {
        assert_eq!(bound(0.0, 5.0, 10.0), 5.0);
        assert_eq!(bound(0.0, -5.0, 10.0), 0.0);
        assert_eq!(bound(0.0, 15.0, 10.0), 10.0);
        // Crossed bounds: `hi` from `lo` up, `lo` below.
        assert_eq!(bound(10.0, 15.0, 0.0), 0.0);
        assert_eq!(bound(10.0, 5.0, 0.0), 10.0);
        assert_eq!(bound(0.0, f32::NAN, 10.0), 0.0);
        // A negative zero within the bounds stays.
        assert!(negative(bound(-0.0, -0.0, 1.0)));
    }

    #[test]
    fn floats_bits_and_vectors() {
        assert_eq!(bitand(577.0, !512), 65.0);
        assert_eq!(bitor(3.0, 0x800), 2051.0);
        assert_eq!(vlen([3.0, 4.0, 12.0]), 13.0);
        assert_eq!(dot([1.0, 2.0, 3.0], [4.0, 5.0, 6.0]), 32.0);
        assert_eq!(sub(add(scale([1.0, -2.0, 0.5], 2.0), [1.0, 1.0, 1.0]), [1.0; 3]), [2.0, -4.0, 1.0]);
    }
}
