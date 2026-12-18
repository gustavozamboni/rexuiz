//! DarkPlacesRM's text helpers (`common.c`), on bytes as the engine and
//! QuakeC see strings, shared by the viewer and the server: colour codes,
//! info strings (`\key\value`), the CRC-16 and URI escaping.

/// `COM_StringDecolorize`: `text` without its colour codes (`^0`..`^9`,
/// `^xRGB`). `^^` stays `^^` with `escape_carets` (safe to print again)
/// and becomes `^` without; a lone `^` stays, doubled with
/// `escape_carets` when it ends the text or starts a bad `^x`.
pub fn decolorize(text: &[u8], escape_carets: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        let c = text[i];
        i += 1;
        if c != b'^' {
            out.push(c);
            continue;
        }
        match text.get(i) {
            None => {
                out.push(b'^');
                if escape_carets {
                    out.push(b'^');
                }
            }
            Some(b'x') => {
                if text.get(i + 1..i + 4).is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit)) {
                    i += 4;
                } else {
                    out.push(b'^');
                    if escape_carets {
                        out.push(b'^');
                    }
                    out.push(b'x');
                    i += 1;
                }
            }
            Some(b'^') => {
                out.push(b'^');
                if escape_carets {
                    out.push(b'^');
                }
                i += 1;
            }
            Some(d) if d.is_ascii_digit() => i += 1,
            Some(&other) => {
                out.extend([b'^', other]);
                i += 1;
            }
        }
    }
    out
}

/// `InfoString_GetValue`: the value of `key` in `\key\value\key\value`.
/// As in the engine, `key` matches any key that starts with it, the first
/// such pair wins, and the parse stops at the first byte that is not a
/// `\` where a pair should begin. `None` for a key with `\` or `"`.
pub fn info_value<'a>(info: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    if key.is_empty() || key.contains(&b'\\') || key.contains(&b'"') {
        return None;
    }
    let mut rest = info;
    while let Some(pair) = rest.strip_prefix(b"\\") {
        let k_end = pair.iter().position(|&b| b == b'\\').unwrap_or(pair.len());
        let after = pair.get(k_end + 1..).unwrap_or(b"");
        let v_end = after.iter().position(|&b| b == b'\\').unwrap_or(after.len());
        if pair[..k_end].starts_with(key) {
            return Some(&after[..v_end]);
        }
        rest = &after[v_end..];
    }
    None
}

/// `InfoString_SetValue`: `info` with `key` set to `value` (in the place
/// of the first key starting with `key`, else at the end), or removed
/// when `value` is empty. `None` (the text unchanged) when the key is
/// empty or either holds `\` or `"`.
pub fn info_set(info: &[u8], key: &[u8], value: &[u8]) -> Option<Vec<u8>> {
    if key.is_empty() || [key, value].iter().any(|s| s.contains(&b'\\') || s.contains(&b'"')) {
        return None;
    }
    // Skip a key or a value: to the next `\` or the end.
    let skip = |mut p: usize| {
        p += 1;
        while p < info.len() && info[p] != b'\\' {
            p += 1;
        }
        p
    };
    let mut pos = 0;
    while info.get(pos) == Some(&b'\\') {
        if info[pos + 1..].starts_with(key) {
            break;
        }
        pos = skip(skip(pos));
    }
    let end = if info.get(pos) == Some(&b'\\') { skip(skip(pos)).min(info.len()) } else { pos };
    let pos = pos.min(info.len());
    let mut out = info[..pos].to_vec();
    if !value.is_empty() {
        out.push(b'\\');
        out.extend_from_slice(key);
        out.push(b'\\');
        out.extend_from_slice(value);
    }
    out.extend_from_slice(&info[end..]);
    Some(out)
}

const CRC_TABLE: [u16; 256] = {
    let mut table = [0u16; 256];
    let mut i = 0;
    while i < 256 {
        let mut crc = (i as u16) << 8;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
};

/// `CRC_Block`: the CCITT CRC-16 (XMODEM's, from 0xffff) of `data`,
/// lowercased first with `case_insensitive` (`CRC_Block_CaseInsensitive`).
pub fn crc16(data: &[u8], case_insensitive: bool) -> u16 {
    data.iter().fold(0xffff, |crc, &b| {
        let b = if case_insensitive { b.to_ascii_lowercase() } else { b };
        (crc << 8) ^ CRC_TABLE[usize::from((crc >> 8) as u8 ^ b)]
    })
}

/// `uri_escape`: every byte but letters, digits and `-_.!~'()` as `%XX`.
pub fn uri_escape(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for &b in text {
        if b.is_ascii_alphanumeric() || b"-_.!~'()".contains(&b) {
            out.push(b);
        } else {
            out.extend(format!("%{b:02X}").bytes());
        }
    }
    out
}

/// `uri_unescape`: `%XX` back to its byte; a bad escape stays as it is,
/// and `%00` is dropped (no NUL in a string).
pub fn uri_unescape(text: &[u8]) -> Vec<u8> {
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        if text[i] == b'%'
            && let (Some(h), Some(l)) = (text.get(i + 1).and_then(|&c| hex(c)), text.get(i + 2).and_then(|&c| hex(c)))
        {
            if h != 0 || l != 0 {
                out.push(h * 16 + l);
            }
            i += 3;
        } else {
            out.push(text[i]);
            i += 1;
        }
    }
    out
}

/// `matchpattern`: whether `name` matches `pattern`, where `*` stands
/// for any run and `?` for one byte, neither crossing a `/`, `\` or `:`.
/// Letters match either case with `case_insensitive`.
pub fn match_pattern(name: &[u8], pattern: &[u8], case_insensitive: bool) -> bool {
    let separator = |c: u8| matches!(c, b'/' | b'\\' | b':');
    match pattern.split_first() {
        None => name.is_empty(),
        Some((b'?', rest)) => name.first().is_some_and(|&c| !separator(c)) && match_pattern(&name[1..], rest, case_insensitive),
        Some((b'*', rest)) => {
            let mut i = 0;
            loop {
                if match_pattern(&name[i..], rest, case_insensitive) {
                    return true;
                }
                if i == name.len() || separator(name[i]) {
                    return false;
                }
                i += 1;
            }
        }
        Some((&c, rest)) => {
            name.first().is_some_and(|&n| n == c || (case_insensitive && n.eq_ignore_ascii_case(&c))) && match_pattern(&name[1..], rest, case_insensitive)
        }
    }
}

/// C's `%.Ng`: `v` with `precision` significant digits, in fixed or
/// exponent form (`1e+20`) as `printf` picks, without trailing zeros.
pub fn format_g(v: f64, precision: usize) -> String {
    let p = precision.max(1);
    if v == 0.0 {
        return if v.is_sign_negative() { "-0".into() } else { "0".into() };
    }
    if !v.is_finite() {
        return if v.is_nan() { "nan".into() } else if v > 0.0 { "inf".into() } else { "-inf".into() };
    }
    // The exponent after rounding to `p` digits.
    let sci = format!("{:.*e}", p - 1, v);
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let trim = |s: &str| if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s.to_string() };
    if exp < -4 || exp >= p as i32 {
        format!("{}e{}{:02}", trim(mantissa), if exp < 0 { '-' } else { '+' }, exp.abs())
    } else {
        trim(&format!("{:.*}", (p as i32 - 1 - exp).max(0) as usize, v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_codes_go() {
        assert_eq!(decolorize(b"^1red^7 ^xF80orange ^^ ^xZZ^", false), b"red orange ^ ^xZZ^");
        assert_eq!(decolorize(b"a^^b^", true), b"a^^b^^");
    }

    #[test]
    fn info_strings_read_and_change() {
        let info = b"\\name\\Tester\\team\\red";
        assert_eq!(info_value(info, b"team"), Some(&b"red"[..]));
        assert_eq!(info_value(info, b"nam"), Some(&b"Tester"[..]));
        assert_eq!(info_value(info, b"x"), None);
        assert_eq!(info_set(info, b"name", b"Bot").unwrap(), b"\\name\\Bot\\team\\red");
        assert_eq!(info_set(info, b"name", b"").unwrap(), b"\\team\\red");
        assert_eq!(info_set(info, b"map", b"accident").unwrap(), b"\\name\\Tester\\team\\red\\map\\accident");
        assert_eq!(info_set(info, b"a\\b", b"c"), None);
    }

    #[test]
    fn patterns_stop_at_separators() {
        assert!(match_pattern(b"maps/accident.mapinfo", b"maps/*.mapinfo", false));
        assert!(match_pattern(b"MAPS/A.MAPINFO", b"maps/?.mapinfo", true));
        assert!(!match_pattern(b"maps/sub/a.mapinfo", b"maps/*.mapinfo", true));
        assert!(match_pattern(b"maps", b"*", true) && !match_pattern(b"", b"?", true));
    }

    #[test]
    fn g_formats_like_printf() {
        let g = |v: f64| format_g(v, 9);
        assert_eq!([g(0.5), g(100.0), g(1e20), g(0.0001), g(0.00001), g(1.0 / 3.0), g(-2.5)], ["0.5", "100", "1e+20", "0.0001", "1e-05", "0.333333333", "-2.5"]);
        assert_eq!(format_g(123456.0, 3), "1.23e+05");
    }

    #[test]
    fn crc_and_uri_escapes_match_the_engine() {
        // XMODEM's check value is 0x31C3 from 0; from 0xffff it is 0x29B1.
        assert_eq!(crc16(b"123456789", false), 0x29B1);
        assert_eq!(crc16(b"ABC", true), crc16(b"abc", false));
        assert_eq!(uri_escape(b"a b/c~"), b"a%20b%2Fc~");
        assert_eq!(uri_unescape(b"a%20b%2Fc%zz%00"), b"a b/c%zz");
    }
}
