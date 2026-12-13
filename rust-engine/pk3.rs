//! Decode classic ZIP central directories for Rexuiz's PK3 filesystem.

const END_RECORD_SIGNATURE: [u8; 4] = *b"PK\x05\x06";
const END_RECORD_SIZE: usize = 22;
const MAX_TAIL_SIZE: usize = END_RECORD_SIZE + u16::MAX as usize;
const CENTRAL_ENTRY_SIGNATURE: [u8; 4] = *b"PK\x01\x02";
const CENTRAL_ENTRY_SIZE: usize = 46;
const LOCAL_ENTRY_SIGNATURE: [u8; 4] = *b"PK\x03\x04";
const LOCAL_ENTRY_SIZE: usize = 30;

/// Decoded fields used by DarkPlacesRM to mount the archive. Keep the C
/// layout in `DarkPlacesRM/fs.c` in sync with this version of the interface.
#[repr(C)]
#[derive(Debug, PartialEq, Eq)]
pub struct Pk3EndRecord {
    prepended_garbage: i64,
    cdir_size: u32,
    cdir_offset: u32,
    disknum: u16,
    cdir_disknum: u16,
    nbentries: u16,
}

/// Decoded ZIP32 entry fields. `record_size` includes the fixed header, name,
/// extra field and comment. `local_offset` excludes any archive prefix.
/// Keep the version 1 C layout in `DarkPlacesRM/fs.c` in sync.
#[repr(C)]
#[derive(Debug, PartialEq, Eq)]
pub struct Pk3CentralEntry {
    record_size: u32,
    local_offset: u32,
    packed_size: u32,
    real_size: u32,
    name_size: u16,
    compression: u16,
    unix_mode: u16,
    general_flags: u8,
    dos_attributes: u8,
    creator_os: u8,
}

fn end_record_offset(tail: &[u8]) -> Option<usize> {
    // DarkPlacesRM uses the last matching signature with a full fixed header.
    // Field decoding and the archive range checks are separate steps.
    tail.windows(END_RECORD_SIZE)
        .rposition(|record| record.starts_with(&END_RECORD_SIGNATURE))
}

fn decode_end_record(record: &[u8; END_RECORD_SIZE], file_offset: i64) -> Option<Pk3EndRecord> {
    if file_offset < 0 || !record.starts_with(&END_RECORD_SIGNATURE) {
        return None;
    }

    let cdir_size = u32::from_le_bytes(record[12..16].try_into().ok()?);
    let relative_cdir_offset = u32::from_le_bytes(record[16..20].try_into().ok()?);
    let absolute_cdir_offset = file_offset - i64::from(cdir_size);

    Some(Pk3EndRecord {
        // A self-extracting ZIP can prepend bytes without updating the ZIP offsets.
        prepended_garbage: absolute_cdir_offset - i64::from(relative_cdir_offset),
        cdir_size,
        // The legacy loader stores this intermediate value in a ZIP32 field.
        // The engine checks its range against the complete archive afterward.
        cdir_offset: absolute_cdir_offset as u32,
        disknum: u16::from_le_bytes(record[4..6].try_into().ok()?),
        cdir_disknum: u16::from_le_bytes(record[6..8].try_into().ok()?),
        nbentries: u16::from_le_bytes(record[10..12].try_into().ok()?),
    })
}

/// Decode a fixed 22-byte record at its absolute byte offset in the archive.
/// Return `1` and initialize `output` on success. Return `0` without writing it
/// if either pointer is null, the offset is negative, or the signature differs.
/// The caller still validates the directory range and supported disk numbers.
///
/// # Safety
/// With non-null pointers, `record` must point to 22 initialized readable bytes,
/// and `output` must be aligned and writable for one `Pk3EndRecord`.
#[no_mangle]
pub unsafe extern "C" fn rexuiz_pk3_decode_end_record_v1(
    record: *const u8,
    file_offset: i64,
    output: *mut Pk3EndRecord,
) -> u32 {
    if record.is_null() || output.is_null() {
        return 0;
    }

    let record = unsafe { &*record.cast::<[u8; END_RECORD_SIZE]>() };
    let Some(decoded) = decode_end_record(record, file_offset) else {
        return 0;
    };

    unsafe { output.write(decoded) };
    1
}

/// Return an offset relative to the supplied tail, or `usize::MAX` if absent.
///
/// # Safety
/// For a non-null input in the accepted size range, `tail` must point to
/// `length` initialized bytes readable for the duration of this call.
#[no_mangle]
pub unsafe extern "C" fn rexuiz_pk3_end_record_offset(tail: *const u8, length: usize) -> usize {
    if tail.is_null() || !(END_RECORD_SIZE..=MAX_TAIL_SIZE).contains(&length) {
        return usize::MAX;
    }

    // The engine owns the buffer. This borrow cannot outlive this call.
    let tail = unsafe { std::slice::from_raw_parts(tail, length) };
    end_record_offset(tail).unwrap_or(usize::MAX)
}

fn decode_central_entry(header: &[u8; CENTRAL_ENTRY_SIZE], remaining: usize) -> Option<Pk3CentralEntry> {
    if !header.starts_with(&CENTRAL_ENTRY_SIGNATURE) {
        return None;
    }

    let name_size = u16::from_le_bytes([header[28], header[29]]);
    let extra_size = u16::from_le_bytes([header[30], header[31]]);
    let comment_size = u16::from_le_bytes([header[32], header[33]]);
    let record_size = CENTRAL_ENTRY_SIZE + usize::from(name_size)
        + usize::from(extra_size) + usize::from(comment_size);
    if record_size > remaining {
        return None;
    }

    Some(Pk3CentralEntry {
        record_size: record_size as u32,
        local_offset: u32::from_le_bytes(header[42..46].try_into().ok()?),
        packed_size: u32::from_le_bytes(header[20..24].try_into().ok()?),
        real_size: u32::from_le_bytes(header[24..28].try_into().ok()?),
        name_size,
        compression: u16::from_le_bytes([header[10], header[11]]),
        unix_mode: u16::from_le_bytes([header[40], header[41]]),
        general_flags: header[8],
        dos_attributes: header[38],
        creator_os: header[5],
    })
}

/// Decode a central entry and check that all its fields fit in `remaining`
/// bytes from `entry`. Return `1` and initialize `output` on success;
/// otherwise return `0` and leave `output` alone.
///
/// # Safety
/// If neither pointer is null and `remaining` is at least 46, `entry` must
/// point to 46 initialized readable bytes and `output` must be aligned and
/// writable for one `Pk3CentralEntry`. Only the fixed header is read here;
/// the engine still owns the variable-length fields and mounting policy.
#[no_mangle]
pub unsafe extern "C" fn rexuiz_pk3_decode_central_entry_v1(
    entry: *const u8,
    remaining: usize,
    output: *mut Pk3CentralEntry,
) -> u32 {
    if entry.is_null() || output.is_null() || remaining < CENTRAL_ENTRY_SIZE {
        return 0;
    }

    let header = unsafe { &*entry.cast::<[u8; CENTRAL_ENTRY_SIZE]>() };
    let Some(decoded) = decode_central_entry(header, remaining) else {
        return 0;
    };

    unsafe { output.write(decoded) };
    1
}

/// Return the byte offset of the payload relative to its local ZIP header.
/// Return `0` for a null pointer, a short header, or an invalid signature.
/// Only the local name and extra-field lengths are used here. The central
/// directory remains the source of sizes when a data descriptor is present.
///
/// # Safety
/// If `header` is non-null and `length` is at least 30, it must point to
/// at least 30 initialized bytes readable for the duration of this call.
#[no_mangle]
pub unsafe extern "C" fn rexuiz_pk3_local_data_offset_v1(header: *const u8, length: usize) -> u32 {
    if header.is_null() || length < LOCAL_ENTRY_SIZE {
        return 0;
    }

    let header = unsafe { &*header.cast::<[u8; LOCAL_ENTRY_SIZE]>() };
    if !header.starts_with(&LOCAL_ENTRY_SIGNATURE) {
        return 0;
    }

    let name_size = u16::from_le_bytes([header[26], header[27]]);
    let extra_size = u16::from_le_bytes([header[28], header[29]]);
    LOCAL_ENTRY_SIZE as u32 + u32::from(name_size) + u32::from(extra_size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_data_offset_uses_the_local_name_and_extra_lengths() {
        let mut header = [0; LOCAL_ENTRY_SIZE];
        header[..4].copy_from_slice(&LOCAL_ENTRY_SIGNATURE);
        header[6] = 8; // Data descriptor: sizes in this header can be zero.
        header[26..28].copy_from_slice(&300u16.to_le_bytes());
        header[28..30].copy_from_slice(&8u16.to_le_bytes());
        assert_eq!(unsafe { rexuiz_pk3_local_data_offset_v1(header.as_ptr(), header.len()) }, 338);

        header[26..30].fill(0xff);
        assert_eq!(unsafe { rexuiz_pk3_local_data_offset_v1(header.as_ptr(), header.len()) }, 131100);
    }

    #[test]
    fn local_data_offset_rejects_non_local_or_incomplete_headers() {
        let mut header = [0; LOCAL_ENTRY_SIZE];
        header[..4].copy_from_slice(&CENTRAL_ENTRY_SIGNATURE);
        assert_eq!(unsafe { rexuiz_pk3_local_data_offset_v1(header.as_ptr(), header.len()) }, 0);
        header[..4].copy_from_slice(&LOCAL_ENTRY_SIGNATURE);
        assert_eq!(unsafe { rexuiz_pk3_local_data_offset_v1(header.as_ptr(), header.len() - 1) }, 0);
        assert_eq!(unsafe { rexuiz_pk3_local_data_offset_v1(std::ptr::null(), header.len()) }, 0);
        assert_eq!(unsafe { rexuiz_pk3_local_data_offset_v1(header.as_ptr(), header.len()) }, 30);
    }

    fn central_header() -> [u8; CENTRAL_ENTRY_SIZE] {
        let mut header = [0; CENTRAL_ENTRY_SIZE];
        header[..4].copy_from_slice(&CENTRAL_ENTRY_SIGNATURE);
        header[5] = 3;
        header[8] = 8; // Data descriptor: use sizes from the central header.
        header[10..12].copy_from_slice(&8u16.to_le_bytes());
        header[20..24].copy_from_slice(&0x0102_0304u32.to_le_bytes());
        header[24..28].copy_from_slice(&0x8000_0040u32.to_le_bytes());
        header[28..30].copy_from_slice(&300u16.to_le_bytes());
        header[30..32].copy_from_slice(&20u16.to_le_bytes());
        header[32..34].copy_from_slice(&11u16.to_le_bytes());
        header[38] = 16;
        header[40..42].copy_from_slice(&0o120777u16.to_le_bytes());
        header[42..46].copy_from_slice(&0x1234_5678u32.to_le_bytes());
        header
    }

    #[test]
    fn central_entry_keeps_the_encoded_name_length_and_zip_metadata() {
        let header = central_header();
        let mut output = std::mem::MaybeUninit::uninit();
        let status = unsafe {
            rexuiz_pk3_decode_central_entry_v1(header.as_ptr(), CENTRAL_ENTRY_SIZE + 331, output.as_mut_ptr())
        };
        assert_eq!(status, 1);
        assert_eq!(unsafe { output.assume_init() }, Pk3CentralEntry {
            record_size: 377,
            local_offset: 0x1234_5678,
            packed_size: 0x0102_0304,
            real_size: 0x8000_0040,
            name_size: 300,
            compression: 8,
            unix_mode: 0o120777,
            general_flags: 8,
            dos_attributes: 16,
            creator_os: 3,
        });
    }

    #[test]
    fn central_entry_requires_room_for_the_entire_variable_part() {
        let header = central_header();
        for remaining in [0, CENTRAL_ENTRY_SIZE - 1, CENTRAL_ENTRY_SIZE, CENTRAL_ENTRY_SIZE + 330] {
            assert!(decode_central_entry(&header, remaining).is_none());
        }
        assert!(decode_central_entry(&header, CENTRAL_ENTRY_SIZE + 331).is_some());
    }

    #[test]
    fn rejected_entry_leaves_the_output_intact() {
        let mut header = central_header();
        let mut output = decode_central_entry(&header, CENTRAL_ENTRY_SIZE + 331).unwrap();
        header[2] = 0;
        assert_eq!(unsafe { rexuiz_pk3_decode_central_entry_v1(header.as_ptr(), 400, &mut output) }, 0);
        assert_eq!(unsafe { rexuiz_pk3_decode_central_entry_v1(std::ptr::null(), 400, &mut output) }, 0);
        assert_eq!(output.name_size, 300);
    }

    #[test]
    fn finds_a_record_at_either_end_of_the_scan() {
        let mut tail = [0; END_RECORD_SIZE * 2];
        tail[..4].copy_from_slice(&END_RECORD_SIGNATURE);
        assert_eq!(end_record_offset(&tail), Some(0));

        tail[END_RECORD_SIZE..END_RECORD_SIZE + 4].copy_from_slice(&END_RECORD_SIGNATURE);
        assert_eq!(end_record_offset(&tail), Some(END_RECORD_SIZE));
    }

    #[test]
    fn skips_a_signature_with_no_room_for_the_fixed_record() {
        let mut tail = [0; END_RECORD_SIZE + 4];
        tail[END_RECORD_SIZE..].copy_from_slice(&END_RECORD_SIGNATURE);
        assert_eq!(end_record_offset(&tail), None);

        tail[..4].copy_from_slice(&END_RECORD_SIGNATURE);
        assert_eq!(end_record_offset(&tail), Some(0));
    }

    #[test]
    fn scans_the_full_zip_comment_range() {
        let mut tail = vec![0; MAX_TAIL_SIZE];
        tail[..4].copy_from_slice(&END_RECORD_SIGNATURE);
        assert_eq!(unsafe { rexuiz_pk3_end_record_offset(tail.as_ptr(), tail.len()) }, 0);
    }

    #[test]
    fn rejects_null_truncated_and_oversized_input() {
        let short = END_RECORD_SIGNATURE;
        let long = vec![0; MAX_TAIL_SIZE + 1];
        assert_eq!(unsafe { rexuiz_pk3_end_record_offset(std::ptr::null(), END_RECORD_SIZE) }, usize::MAX);
        assert_eq!(unsafe { rexuiz_pk3_end_record_offset(short.as_ptr(), short.len()) }, usize::MAX);
        assert_eq!(unsafe { rexuiz_pk3_end_record_offset(long.as_ptr(), long.len()) }, usize::MAX);
    }

    #[test]
    fn decodes_little_endian_fields_and_accounts_for_an_archive_prefix() {
        let record = [
            b'P', b'K', 5, 6, 2, 1, 4, 3, 5, 6, 0x34, 0x12, 0x40, 0x01, 0, 0,
            0, 0x10, 0, 0, 0xff, 0xff,
        ];
        let mut output = std::mem::MaybeUninit::uninit();
        let status = unsafe {
            rexuiz_pk3_decode_end_record_v1(record.as_ptr(), 0x1140 + 128, output.as_mut_ptr())
        };
        assert_eq!(status, 1);
        assert_eq!(
            unsafe { output.assume_init() },
            Pk3EndRecord {
                prepended_garbage: 128,
                cdir_size: 0x140,
                cdir_offset: 0x1080,
                disknum: 0x102,
                cdir_disknum: 0x304,
                nbentries: 0x1234,
            }
        );
    }

    #[test]
    fn preserves_legacy_negative_prefix_and_zip32_offset() {
        let mut record = [0; END_RECORD_SIZE];
        record[..4].copy_from_slice(&END_RECORD_SIGNATURE);
        record[12..16].copy_from_slice(&32u32.to_le_bytes());
        record[16..20].copy_from_slice(&100u32.to_le_bytes());
        let parsed = decode_end_record(&record, 128).unwrap();
        assert_eq!(parsed.prepended_garbage, -4);
        assert_eq!(parsed.cdir_offset, 96);

        let parsed = decode_end_record(&record, 31).unwrap();
        assert_eq!(parsed.cdir_offset, u32::MAX);
    }

    #[test]
    fn rejects_invalid_records_without_replacing_output() {
        let mut record = [0; END_RECORD_SIZE];
        let mut output = Pk3EndRecord {
            prepended_garbage: 42, cdir_size: 1, cdir_offset: 2,
            disknum: 3, cdir_disknum: 4, nbentries: 5,
        };
        assert_eq!(unsafe { rexuiz_pk3_decode_end_record_v1(record.as_ptr(), 0, &mut output) }, 0);
        record[..4].copy_from_slice(&END_RECORD_SIGNATURE);
        assert_eq!(unsafe { rexuiz_pk3_decode_end_record_v1(record.as_ptr(), -1, &mut output) }, 0);
        assert_eq!(unsafe { rexuiz_pk3_decode_end_record_v1(record.as_ptr(), 0, std::ptr::null_mut()) }, 0);
        assert_eq!(output.prepended_garbage, 42);
        assert_eq!(output.nbentries, 5);
    }
}
