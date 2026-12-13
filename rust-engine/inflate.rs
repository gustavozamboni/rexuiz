//! Bounded decoding for complete PK3 entries using raw DEFLATE.

use miniz_oxide::inflate::core::{decompress, inflate_flags, DecompressorOxide};
use miniz_oxide::inflate::TINFLStatus;

/// Decode exactly `output_length` bytes from a complete raw DEFLATE member.
/// Return `1` when the end of the stream and both declared sizes agree.
/// Return `0` on failure. The caller must discard any partial output on failure.
///
/// # Safety
/// Non-null input and output buffers must be initialized and valid for their
/// respective lengths, must not overlap, and must remain live during this call.
/// The caller must have exclusive access to the output buffer.
#[no_mangle]
pub unsafe extern "C" fn rexuiz_pk3_inflate_exact_v1(
    input: *const u8,
    input_length: usize,
    output: *mut u8,
    output_length: usize,
) -> u32 {
    if input.is_null() || output.is_null()
        || input_length > isize::MAX as usize || output_length > isize::MAX as usize
    {
        return 0;
    }

    let input = unsafe { std::slice::from_raw_parts(input, input_length) };
    let output = unsafe { std::slice::from_raw_parts_mut(output, output_length) };
    // A PK3 member has no zlib wrapper. Keep the entire output as history for
    // backreferences and never grow beyond the caller's declared size.
    let (status, consumed, produced) = decompress(
        &mut DecompressorOxide::new(),
        input,
        output,
        0,
        inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
    );
    u32::from(status == TINFLStatus::Done && consumed == input_length && produced == output_length)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Generated with zlib's raw-DEFLATE mode from four repeated lines.
    const COMPRESSED: [u8; 21] = [
        11, 74, 173, 40, 205, 172, 82, 8, 240, 54, 86, 72, 73, 44, 73, 228, 10, 34, 145, 15, 0,
    ];

    fn inflate(input: &[u8], output: &mut [u8]) -> u32 {
        unsafe { rexuiz_pk3_inflate_exact_v1(input.as_ptr(), input.len(), output.as_mut_ptr(), output.len()) }
    }

    #[test]
    fn decodes_a_complete_member_into_its_exact_size() {
        let mut output = [0; 64];
        assert_eq!(inflate(&COMPRESSED, &mut output), 1);
        assert_eq!(output.as_slice(), b"Rexuiz PK3 data\n".repeat(4));
    }

    #[test]
    fn rejects_smaller_and_larger_output_buffers() {
        assert_eq!(inflate(&COMPRESSED, &mut [0; 63]), 0);
        assert_eq!(inflate(&COMPRESSED, &mut [0; 65]), 0);
    }

    #[test]
    fn rejects_truncated_and_trailing_input() {
        let mut extra = COMPRESSED.to_vec();
        extra.push(0x5a);
        assert_eq!(inflate(&COMPRESSED[..COMPRESSED.len() - 2], &mut [0; 64]), 0);
        assert_eq!(inflate(&extra, &mut [0; 64]), 0);
    }

    #[test]
    fn accepts_an_empty_member_but_not_an_empty_stream() {
        assert_eq!(inflate(&[3, 0], &mut []), 1);
        assert_eq!(inflate(&[], &mut []), 0);
    }
}
