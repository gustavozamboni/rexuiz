//! Quake's classic PAK archives (`FS_LoadPackPAK`): a 12-byte header
//! (`PACK`, then the directory's offset and length, little-endian), and
//! a directory of 64-byte entries (a 56-byte name, zero-terminated, then
//! the file's offset and length). Files are stored, never compressed.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use anyhow::{bail, Result};

const HEADER_SIZE: usize = 12;
const ENTRY_SIZE: usize = 64;
const NAME_SIZE: usize = 56;
/// `MAX_FILES_IN_PACK`: the most entries a directory may hold.
const MAX_FILES: usize = 65536;

/// A file in a PAK: its name as stored and its bytes' range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PakEntry {
    pub name: String,
    pub offset: u32,
    pub length: u32,
}

/// The last 8 bytes of a header or entry: an offset and a length.
fn region(record: &[u8]) -> (u32, u32) {
    let n = record.len();
    let word = |at: usize| u32::from_le_bytes([record[at], record[at + 1], record[at + 2], record[at + 3]]);
    (word(n - 8), word(n - 4))
}

/// Whether `offset + length` stays within an archive of `size` bytes.
fn fits(offset: u32, length: u32, size: u64) -> bool {
    u64::from(offset) + u64::from(length) <= size
}

/// The directory's range from a header, for an archive of `size` bytes.
/// The engine reads the header's fields as signed: a directory past
/// `i32::MAX`, not a whole number of entries, of more than
/// [`MAX_FILES`] entries or out of the archive is refused.
fn directory(header: &[u8; HEADER_SIZE], size: u64) -> Result<(u32, u32)> {
    if &header[..4] != b"PACK" {
        bail!("not a PAK file");
    }
    let (offset, length) = region(header);
    let valid = offset <= i32::MAX as u32
        && length <= i32::MAX as u32
        && length as usize % ENTRY_SIZE == 0
        && length as usize / ENTRY_SIZE <= MAX_FILES
        && fits(offset, length, size);
    if !valid {
        bail!("invalid PAK directory range");
    }
    Ok((offset, length))
}

/// The entries of a directory read whole, for an archive of `size`
/// bytes. An entry out of the archive is skipped, the others kept, as
/// the engine does. Names stop at their first zero byte (the 56th at
/// the latest) and are read as Latin-1, byte for character.
fn entries(dir: &[u8], size: u64) -> Vec<PakEntry> {
    dir.chunks_exact(ENTRY_SIZE)
        .filter_map(|entry| {
            let (offset, length) = region(entry);
            let raw = &entry[..NAME_SIZE - 1];
            let name: String = raw[..raw.iter().position(|&b| b == 0).unwrap_or(raw.len())].iter().map(|&b| b as char).collect();
            if !fits(offset, length, size) {
                eprintln!("skipping {name}: PAK entry outside the archive");
                return None;
            }
            Some(PakEntry { name, offset, length })
        })
        .collect()
}

/// Read the directory of the PAK archive `file`.
pub fn read_directory(file: &mut File) -> Result<Vec<PakEntry>> {
    let size = file.seek(SeekFrom::End(0))?;
    let mut header = [0; HEADER_SIZE];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut header)?;
    let (offset, length) = directory(&header, size)?;
    let mut dir = vec![0; length as usize];
    file.seek(SeekFrom::Start(u64::from(offset)))?;
    file.read_exact(&mut dir)?;
    Ok(entries(&dir, size))
}

/// Up to `limit` bytes (all of them for `None`) of `entry` in `file`.
pub fn read_entry(file: &mut File, entry: &PakEntry, limit: Option<usize>) -> Result<Vec<u8>> {
    let wanted = limit.map_or(entry.length as usize, |n| n.min(entry.length as usize));
    let mut data = vec![0; wanted];
    file.seek(SeekFrom::Start(u64::from(entry.offset)))?;
    file.read_exact(&mut data)?;
    Ok(data)
}

/// A PAK archive holding `files`, in order: for tests.
#[cfg(test)]
pub(crate) fn build(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut data = vec![0; HEADER_SIZE];
    let mut dir = Vec::new();
    for (name, bytes) in files {
        let mut entry = [0; ENTRY_SIZE];
        entry[..name.len()].copy_from_slice(name.as_bytes());
        entry[56..60].copy_from_slice(&(data.len() as u32).to_le_bytes());
        entry[60..64].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
        data.extend_from_slice(bytes);
        dir.extend_from_slice(&entry);
    }
    let dir_offset = data.len() as u32;
    data[..4].copy_from_slice(b"PACK");
    data[4..8].copy_from_slice(&dir_offset.to_le_bytes());
    data[8..12].copy_from_slice(&(dir.len() as u32).to_le_bytes());
    data.extend_from_slice(&dir);
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_the_header_and_refuses_bad_directories() {
        let header = |offset: u32, length: u32| {
            let mut h = *b"PACK\0\0\0\0\0\0\0\0";
            h[4..8].copy_from_slice(&offset.to_le_bytes());
            h[8..12].copy_from_slice(&length.to_le_bytes());
            h
        };
        assert_eq!(directory(&header(0x10210, 64), 0x10250).unwrap(), (0x10210, 64));
        assert!(directory(&header(0x10210, 64), 0x1024f).is_err(), "past the end");
        assert!(directory(&header(12, 63), 1000).is_err(), "not whole entries");
        assert!(directory(&header(0x8000_0000, 0), u64::MAX).is_err(), "signed offset");
        assert!(directory(&header(0, 64 * (MAX_FILES as u32 + 1)), u64::MAX).is_err(), "too many");
        let mut zip = header(12, 0);
        zip[..4].copy_from_slice(b"PK\x05\x06");
        assert!(directory(&zip, 1000).is_err());
    }

    #[test]
    fn entries_out_of_the_archive_are_skipped_and_names_end_at_zero() {
        let mut dir = vec![0xff; ENTRY_SIZE * 2];
        dir[..5].copy_from_slice(b"a.wav");
        dir[5] = 0;
        dir[56..60].copy_from_slice(&12u32.to_le_bytes());
        dir[60..64].copy_from_slice(&88u32.to_le_bytes());
        // The second entry's name fills its 56 bytes: the last is dropped.
        dir[64 + 56..64 + 60].copy_from_slice(&0x8100_0004u32.to_le_bytes());
        dir[64 + 60..64 + 64].copy_from_slice(&351u32.to_le_bytes());
        assert_eq!(entries(&dir, 100), vec![PakEntry { name: "a.wav".into(), offset: 12, length: 88 }]);
        let both = entries(&dir, 0x8100_0004 + 351);
        assert_eq!(both[1].name.chars().count(), 55);
        assert_eq!((both[1].offset, both[1].length), (0x8100_0004, 351));
    }

    #[test]
    fn reads_an_archive_whole_and_by_its_head() {
        let path = std::env::temp_dir().join(format!("rexuiz-pak-{}.pak", std::process::id()));
        std::fs::write(&path, build(&[("progs/a.mdl", b"model"), ("sound/b.wav", b"sound!")])).unwrap();
        let mut file = File::open(&path).unwrap();
        let dir = read_directory(&mut file).unwrap();
        assert_eq!(dir.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["progs/a.mdl", "sound/b.wav"]);
        assert_eq!(read_entry(&mut file, &dir[1], None).unwrap(), b"sound!");
        assert_eq!(read_entry(&mut file, &dir[0], Some(3)).unwrap(), b"mod");
        std::fs::remove_file(path).unwrap();
    }
}
