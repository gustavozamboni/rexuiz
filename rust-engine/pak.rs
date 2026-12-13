//! Decode the classic Quake PAK header and fixed-width directory entries.

const HEADER_SIZE: usize = 12;
const ENTRY_SIZE: usize = 64;
const ENTRY_NAME_SIZE: usize = 56;

/// Byte range inside the PAK, mirrored by `pak_region_t` in DarkPlacesRM.
#[repr(C)]
#[derive(Debug, PartialEq, Eq)]
pub struct PakRegion {
    offset: u32,
    length: u32,
}

fn decode_region(bytes: &[u8]) -> Option<PakRegion> {
    let &[o0, o1, o2, o3, l0, l1, l2, l3] = bytes else {
        return None;
    };
    Some(PakRegion {
        offset: u32::from_le_bytes([o0, o1, o2, o3]),
        length: u32::from_le_bytes([l0, l1, l2, l3]),
    })
}

/// Decode the directory range from a 12-byte `PACK` header. Return `1` and
/// write `output` on success, or `0` and leave it alone for an invalid header.
/// The caller checks the range against the archive size and entry count limit.
///
/// # Safety
/// With non-null pointers and `length >= 12`, `header` must point to 12 readable
/// initialized bytes and `output` must be writable and aligned for `PakRegion`.
#[no_mangle]
pub unsafe extern "C" fn rexuiz_pak_decode_header_v1(
    header: *const u8,
    length: usize,
    output: *mut PakRegion,
) -> u32 {
    if header.is_null() || output.is_null() || length < HEADER_SIZE {
        return 0;
    }

    let header = unsafe { &*header.cast::<[u8; HEADER_SIZE]>() };
    if !header.starts_with(b"PACK") {
        return 0;
    }
    let Some(region) = decode_region(&header[4..]) else {
        return 0;
    };
    unsafe { output.write(region) };
    1
}

/// Decode the payload range from a 64-byte directory entry. Return `1` and
/// write `output` on success, or `0` and leave it alone when the input is short
/// or null. The engine keeps filenames as bytes and applies its own lookup rules.
///
/// # Safety
/// With non-null pointers and `length >= 64`, `entry` must point to 64 readable
/// initialized bytes and `output` must be writable and aligned for `PakRegion`.
#[no_mangle]
pub unsafe extern "C" fn rexuiz_pak_decode_entry_v1(
    entry: *const u8,
    length: usize,
    output: *mut PakRegion,
) -> u32 {
    if entry.is_null() || output.is_null() || length < ENTRY_SIZE {
        return 0;
    }

    let entry = unsafe { &*entry.cast::<[u8; ENTRY_SIZE]>() };
    let Some(region) = decode_region(&entry[ENTRY_NAME_SIZE..]) else {
        return 0;
    };
    unsafe { output.write(region) };
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_header_directory_range() {
        let header = *b"PACK\x10\x02\x01\x00\x40\x00\x00\x00";
        let mut output = PakRegion { offset: 0, length: 0 };
        assert_eq!(unsafe { rexuiz_pak_decode_header_v1(header.as_ptr(), header.len(), &mut output) }, 1);
        assert_eq!(output, PakRegion { offset: 0x10210, length: 64 });
    }

    #[test]
    fn decodes_unsigned_entry_fields_without_interpreting_name_bytes() {
        let mut entry = [0xff; ENTRY_SIZE];
        entry[56..60].copy_from_slice(&0x8100_0004u32.to_le_bytes());
        entry[60..64].copy_from_slice(&351u32.to_le_bytes());
        let mut output = PakRegion { offset: 0, length: 0 };
        assert_eq!(unsafe { rexuiz_pak_decode_entry_v1(entry.as_ptr(), entry.len(), &mut output) }, 1);
        assert_eq!(output, PakRegion { offset: 0x8100_0004, length: 351 });
    }

    #[test]
    fn rejects_bad_signature_and_short_records_without_writing() {
        let header = *b"PK\x05\x06\x00\x00\x00\x00\x00\x00\x00\x00";
        let mut output = PakRegion { offset: 21, length: 42 };
        assert_eq!(unsafe { rexuiz_pak_decode_header_v1(header.as_ptr(), header.len(), &mut output) }, 0);
        assert_eq!(unsafe { rexuiz_pak_decode_entry_v1(header.as_ptr(), header.len(), &mut output) }, 0);
        assert_eq!(unsafe { rexuiz_pak_decode_header_v1(std::ptr::null(), HEADER_SIZE, &mut output) }, 0);
        assert_eq!(output, PakRegion { offset: 21, length: 42 });
    }
}
