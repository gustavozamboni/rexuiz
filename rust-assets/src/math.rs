//! Quake's math as DarkPlacesRM computes it (`mathlib.c`, C's `atof`),
//! shared by the viewer and the server: angles in degrees, computed in
//! double precision like the engine.

pub type Vec3 = [f32; 3];

pub fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn length(v: Vec3) -> f32 {
    dot(v, v).sqrt()
}

pub fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn scale(v: Vec3, s: f32) -> Vec3 {
    [v[0] * s, v[1] * s, v[2] * s]
}

/// `VM_normalize`: the unit vector, in double precision; zero stays
/// zero.
pub fn normalize(v: Vec3) -> Vec3 {
    let l = (f64::from(v[0]).powi(2) + f64::from(v[1]).powi(2) + f64::from(v[2]).powi(2)).sqrt();
    if l == 0.0 { [0.0; 3] } else { v.map(|c| (f64::from(c) / l) as f32) }
}

/// `AngleVectors`: forward, right and up of pitch, yaw, roll in
/// degrees. A positive pitch looks down.
pub fn angle_vectors(angles: Vec3) -> [Vec3; 3] {
    let rad = |d: f32| f64::from(d) * (std::f64::consts::PI * 2.0 / 360.0);
    let (sy, cy) = rad(angles[1]).sin_cos();
    let (sp, cp) = rad(angles[0]).sin_cos();
    let forward = [cp * cy, cp * sy, -sp];
    let (right, up) = if angles[2] != 0.0 {
        let (sr, cr) = rad(angles[2]).sin_cos();
        (
            [-(sr * sp * cy + cr * -sy), -(sr * sp * sy + cr * cy), -(sr * cp)],
            [cr * sp * cy + -sr * -sy, cr * sp * sy + -sr * cy, cr * cp],
        )
    } else {
        ([sy, -cy, 0.0], [sp * cy, sp * sy, cp])
    };
    [forward, right, up].map(|v| v.map(|c| c as f32))
}

/// `AnglesFromVectors` with `flippitch` (`vectoangles`): pitch, yaw and
/// roll in degrees from 0 to 360, up looking up.
pub fn vectors_angles(forward: Vec3, up: Option<Vec3>) -> Vec3 {
    let f = forward.map(f64::from);
    let up = up.map(|u| u.map(f64::from));
    let pi = std::f64::consts::PI;
    let mut a = if f[0] == 0.0 && f[1] == 0.0 {
        if f[2] > 0.0 { [-pi * 0.5, up.map_or(0.0, |u| (-u[1]).atan2(-u[0])), 0.0] } else { [pi * 0.5, up.map_or(0.0, |u| u[1].atan2(u[0])), 0.0] }
    } else {
        let yaw = f[1].atan2(f[0]);
        let pitch = -f[2].atan2((f[0] * f[0] + f[1] * f[1]).sqrt());
        let roll = up.map_or(0.0, |u| {
            let (sp, cp) = pitch.sin_cos();
            let (sy, cy) = yaw.sin_cos();
            let left = [-sy, cy, 0.0];
            let tup = [sp * cy, sp * sy, cp];
            let d = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
            -d(u, left).atan2(d(u, tup))
        });
        [pitch, yaw, roll]
    };
    for c in &mut a {
        *c *= 180.0 / pi;
    }
    a[0] = -a[0];
    for c in &mut a {
        if *c < 0.0 {
            *c += 360.0;
        }
    }
    a.map(|c| c as f32)
}

/// `VM_vectoyaw`: the yaw in whole degrees, 0 to 359.
pub fn vector_yaw(v: Vec3) -> f32 {
    if v[0] == 0.0 && v[1] == 0.0 {
        return 0.0;
    }
    let mut yaw = (f64::from(v[1]).atan2(f64::from(v[0])) * 180.0 / std::f64::consts::PI) as i32 as f32;
    if yaw < 0.0 {
        yaw += 360.0;
    }
    yaw
}

/// `VM_rint`: halves away from zero.
pub fn rint(f: f32) -> f32 {
    if f > 0.0 { (f + 0.5).floor() } else { (f - 0.5).ceil() }
}

/// C's `atof`: the longest number at the start, after spaces; 0 if none.
pub fn atof(s: &str) -> f32 {
    let s = s.trim_start();
    let b = s.as_bytes();
    let mut end = 0;
    if end < b.len() && (b[end] == b'+' || b[end] == b'-') {
        end += 1;
    }
    // Hexadecimal, as glibc's strtod reads it.
    if b.len() > end + 1 && b[end] == b'0' && (b[end + 1] | 0x20) == b'x' {
        let digits = s[end + 2..].bytes().take_while(u8::is_ascii_hexdigit).count();
        let v = u64::from_str_radix(&s[end + 2..end + 2 + digits], 16).unwrap_or(0) as f32;
        return if b[0] == b'-' { -v } else { v };
    }
    let digits = |from: usize| from + b[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    end = digits(end);
    if end < b.len() && b[end] == b'.' {
        end = digits(end + 1);
    }
    if end < b.len() && (b[end] | 0x20) == b'e' {
        let mut e = end + 1;
        if e < b.len() && (b[e] == b'+' || b[e] == b'-') {
            e += 1;
        }
        let after = digits(e);
        if after > e {
            end = after;
        }
    }
    s[..end].parse().unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4)
    }

    #[test]
    fn angles_and_vectors_agree() {
        let [f, r, u] = angle_vectors([0.0, 90.0, 0.0]);
        assert!(close(f, [0.0, 1.0, 0.0]) && close(r, [1.0, 0.0, 0.0]) && close(u, [0.0, 0.0, 1.0]));
        // Looking down 30 degrees: vectoangles gives the pitch back
        // flipped and made positive.
        let [f, _, u] = angle_vectors([30.0, 45.0, 0.0]);
        // The roll comes back as -0.00000001 + 360, the same angle as 0.
        let a = vectors_angles(f, Some(u));
        assert!(close(a.map(|c| c % 360.0), [330.0, 45.0, 0.0]), "{a:?}");
        assert!(close(vectors_angles([0.0, 0.0, 1.0], None), [90.0, 0.0, 0.0]));
        assert_eq!((vector_yaw([0.0, -1.0, 0.0]), vector_yaw([1.0, 1.0, 0.0])), (270.0, 45.0));
        assert_eq!((rint(2.5), rint(-2.5), rint(-0.4)), (3.0, -3.0, -0.0));
        assert_eq!((atof(" -1.5e2x"), atof("0x10"), atof("abc"), atof("3.")), (-150.0, 16.0, 0.0, 3.0));
    }
}
