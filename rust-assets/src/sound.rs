//! Sound files as DarkPlacesRM loads them (`snd_mem.c`, `snd_wav.c`,
//! `snd_ogg.c`): PCM WAV and Ogg Vorbis, decoded whole into 16-bit
//! samples.

use std::io::Cursor;

use crate::vfs::Vfs;

/// A decoded sound.
#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    /// Samples per second of the file.
    pub rate: u32,
    /// 1 (mono) or 2 (stereo); `samples` is interleaved.
    pub channels: u16,
    pub samples: Vec<i16>,
    /// Where a looping sound starts again, in frames (one sample per
    /// channel); `None` plays once. A WAV `cue ` chunk or an Ogg
    /// `LOOP_START` (or `LOOPSTART`, `LOOPPOINT`) tag sets it.
    pub loop_start: Option<usize>,
}

impl Sound {
    /// Frames (samples per channel).
    pub fn frames(&self) -> usize {
        self.samples.len() / self.channels.max(1) as usize
    }
}

/// `S_LoadSound`: the file of a sound name as the game precaches it, such
/// as `weapons/rocket_fire.wav`. A name not under `sound/` is first looked
/// for there; a `.wav` name falls back to the `.ogg` of the same name (the
/// game data has only those). `None` if none is found or decodes.
pub fn load(vfs: &Vfs, name: &str) -> Option<Sound> {
    let mut candidates = Vec::new();
    let lower = name.to_ascii_lowercase();
    if !lower.starts_with("sound/") {
        candidates.extend(with_fallback(&format!("sound/{name}")));
    }
    candidates.extend(with_fallback(name));
    candidates.into_iter().find_map(|path| {
        let data = vfs.read(&path)?;
        if path.to_ascii_lowercase().ends_with(".wav") { parse_wav(&data) } else { parse_ogg(&data) }
    })
}

/// `foo.wav` is tried as `foo.wav` then `foo.ogg`; `foo.ogg` (or `.ogv`)
/// only as itself; other names are not sounds.
fn with_fallback(path: &str) -> Vec<String> {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".wav") {
        vec![path.to_string(), format!("{}ogg", &path[..path.len() - 3])]
    } else if lower.ends_with(".ogg") || lower.ends_with(".ogv") {
        vec![path.to_string()]
    } else {
        Vec::new()
    }
}

/// `S_LoadWavFile`: PCM, 8 bits (unsigned) or 16 bits, mono or stereo.
/// A `cue ` chunk gives the loop start; a following `LIST` chunk with a
/// `mark` (as Cool Edit writes) ends the sound at the loop's end.
pub fn parse_wav(data: &[u8]) -> Option<Sound> {
    if data.len() < 12 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return None;
    }
    let chunks = riff_chunks(&data[12..]);
    let fmt = chunks.iter().find(|(id, _)| id == b"fmt ")?.1;
    if fmt.len() < 16 || u16::from_le_bytes([fmt[0], fmt[1]]) != 1 {
        // Not PCM.
        return None;
    }
    let channels = u16::from_le_bytes([fmt[2], fmt[3]]);
    let rate = u32::from_le_bytes([fmt[4], fmt[5], fmt[6], fmt[7]]);
    let width = u16::from_le_bytes([fmt[14], fmt[15]]) / 8;
    if !(1..=2).contains(&channels) || !(1..=2).contains(&width) || rate == 0 {
        return None;
    }
    let pcm = chunks.iter().find(|(id, _)| id == b"data")?.1;
    let mut samples: Vec<i16> = if width == 2 {
        pcm.as_chunks::<2>().0.iter().map(|&b| i16::from_le_bytes(b)).collect()
    } else {
        pcm.iter().map(|&b| ((b as i16) - 128) << 8).collect()
    };
    let mut loop_start = None;
    if let Some(i) = chunks.iter().position(|(id, _)| id == b"cue ") {
        let cue = chunks[i].1;
        // The first cue point's sample offset (`data_p += 32` from the
        // chunk's start, past its 8-byte header).
        if cue.len() >= 28 {
            let start = u32::from_le_bytes([cue[24], cue[25], cue[26], cue[27]]) as usize;
            loop_start = Some(start);
            if let Some((id, list)) = chunks.get(i + 1)
                && id == b"LIST"
                && list.len() >= 24
                && &list[20..24] == b"mark"
            {
                let length = u32::from_le_bytes([list[16], list[17], list[18], list[19]]) as usize;
                samples.truncate((start + length) * channels as usize);
            }
        }
    }
    let frames = samples.len() / channels as usize;
    Some(Sound { rate, channels, samples, loop_start: loop_start.filter(|&s| s < frames) })
}

/// The chunks of a RIFF body: id and contents, padded to even sizes.
fn riff_chunks(mut data: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let mut chunks = Vec::new();
    while data.len() >= 8 {
        let id = [data[0], data[1], data[2], data[3]];
        let size = u32::from_le_bytes([data[4], data[5], data[6], data[7]]) as usize;
        let body = &data[8..];
        let size = size.min(body.len());
        chunks.push((id, &body[..size]));
        data = &body[(size + (size & 1)).min(body.len())..];
    }
    chunks
}

/// `OGG_LoadVorbisFile`: decoded whole. The loop tags are DarkPlaces'
/// `LOOP_START` (with `LOOP_END` or `LOOP_LENGTH`), RPG Maker's
/// `LOOPSTART` (with `LOOPLENGTH` or `LOOPEND`) and `LOOPPOINT`, in
/// frames; an end shortens the sound. ReplayGain tags are not applied.
pub fn parse_ogg(data: &[u8]) -> Option<Sound> {
    let mut reader = lewton::inside_ogg::OggStreamReader::new(Cursor::new(data)).ok()?;
    let channels = reader.ident_hdr.audio_channels as u16;
    let rate = reader.ident_hdr.audio_sample_rate;
    if !(1..=2).contains(&channels) {
        return None;
    }
    let tag = |name: &str| {
        reader.comment_hdr.comment_list.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).and_then(|(_, v)| v.trim().parse::<f64>().ok())
    };
    let (start, end, length) = if let Some(start) = tag("LOOP_START") {
        (Some(start), tag("LOOP_END"), if tag("LOOP_END").is_none() { tag("LOOP_LENGTH") } else { None })
    } else if let Some(start) = tag("LOOPSTART") {
        let length = tag("LOOPLENGTH");
        (Some(start), if length.is_none() { tag("LOOPEND") } else { None }, length)
    } else {
        (tag("LOOPPOINT"), None, None)
    };
    let mut samples = Vec::new();
    while let Some(packet) = reader.read_dec_packet_itl().ok()? {
        samples.extend(packet);
    }
    let frames = samples.len() / channels as usize;
    let mut loop_start = None;
    if let Some(start) = start {
        let start = start.clamp(0.0, frames as f64) as usize;
        loop_start = Some(start);
        let end = end.or(length.map(|l| start as f64 + l)).map(|e| e.clamp(0.0, frames as f64) as usize);
        if let Some(end) = end {
            samples.truncate(end * channels as usize);
        }
    }
    let frames = samples.len() / channels as usize;
    Some(Sound { rate, channels, samples, loop_start: loop_start.filter(|&s| s < frames) })
}

/// An Ogg Vorbis file decoded a packet at a time, as DarkPlaces streams
/// its music (`OGG_FetchSound`): a track of minutes holds its compressed
/// bytes only, not tens of megabytes of samples.
pub struct OggStream {
    data: std::sync::Arc<[u8]>,
    reader: lewton::inside_ogg::OggStreamReader<Cursor<std::sync::Arc<[u8]>>>,
    /// Samples per second.
    pub rate: u32,
    /// 1 or 2; the packets are interleaved.
    pub channels: u16,
}

impl OggStream {
    /// The stream of `data`, `None` if it is not Ogg Vorbis of one or two
    /// channels.
    pub fn new(data: std::sync::Arc<[u8]>) -> Option<Self> {
        let reader = lewton::inside_ogg::OggStreamReader::new(Cursor::new(data.clone())).ok()?;
        let channels = reader.ident_hdr.audio_channels as u16;
        let rate = reader.ident_hdr.audio_sample_rate;
        (1..=2).contains(&channels).then_some(Self { data, reader, rate, channels })
    }

    /// The next interleaved samples, empty packets skipped; `None` at the
    /// end or on a decoding error.
    pub fn next_packet(&mut self) -> Option<Vec<i16>> {
        loop {
            match self.reader.read_dec_packet_itl() {
                Ok(Some(p)) if p.is_empty() => continue,
                Ok(Some(p)) => return Some(p),
                _ => return None,
            }
        }
    }

    /// Back to the first sample (a looping track ends).
    pub fn rewind(&mut self) -> bool {
        match Self::new(self.data.clone()) {
            Some(again) => {
                *self = again;
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(channels: u16, width: u16, pcm: &[u8], extra: &[u8]) -> Vec<u8> {
        let mut fmt = Vec::new();
        fmt.extend(1u16.to_le_bytes());
        fmt.extend(channels.to_le_bytes());
        fmt.extend(11025u32.to_le_bytes());
        fmt.extend((11025 * channels as u32 * width as u32).to_le_bytes());
        fmt.extend((channels * width).to_le_bytes());
        fmt.extend((width * 8).to_le_bytes());
        let mut body = b"WAVE".to_vec();
        for (id, data) in [(b"fmt ", fmt.as_slice()), (b"data", pcm)] {
            body.extend(id);
            body.extend((data.len() as u32).to_le_bytes());
            body.extend(data);
            if data.len() % 2 == 1 {
                body.push(0);
            }
        }
        body.extend(extra);
        let mut out = b"RIFF".to_vec();
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(body);
        out
    }

    #[test]
    fn wav_files_decode_8_and_16_bit_pcm() {
        let s = parse_wav(&wav(1, 1, &[128, 255, 0], &[])).unwrap();
        assert_eq!((s.rate, s.channels, s.samples.clone(), s.loop_start), (11025, 1, vec![0, 127 << 8, -128 << 8], None));
        let s = parse_wav(&wav(2, 2, &[1, 0, 0xff, 0xff], &[])).unwrap();
        assert_eq!((s.channels, s.samples.clone(), s.frames()), (2, vec![1, -1], 1));
        assert!(parse_wav(b"RIFF....WAVX").is_none());
    }

    #[test]
    fn a_wav_cue_chunk_sets_the_loop_start() {
        let mut cue = b"cue ".to_vec();
        let mut body = vec![0u8; 28];
        body[24..28].copy_from_slice(&2u32.to_le_bytes());
        cue.extend((body.len() as u32).to_le_bytes());
        cue.extend(body);
        let s = parse_wav(&wav(1, 2, &[0; 8], &cue)).unwrap();
        assert_eq!((s.frames(), s.loop_start), (4, Some(2)));
    }

    #[test]
    fn wav_names_fall_back_to_ogg_under_sound() {
        assert_eq!(with_fallback("sound/weapons/a.wav"), ["sound/weapons/a.wav", "sound/weapons/a.ogg"]);
        assert_eq!(with_fallback("a.ogg"), ["a.ogg"]);
        assert!(with_fallback("a.mod").is_empty());
    }

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn the_games_weapon_sounds_decode() {
        let mut vfs = Vfs::new();
        for dir in crate::default_game_dirs() {
            vfs.mount_game_dir(&dir).unwrap();
        }
        // Asked for as `.wav`, found as `.ogg`.
        let s = load(&vfs, "weapons/rocket_fire.wav").unwrap();
        assert!(s.frames() > s.rate as usize / 10, "{} frames at {} Hz", s.frames(), s.rate);
        assert!(s.samples.iter().any(|&x| x.abs() > 1000));
        assert!(load(&vfs, "weapons/no_such_sound.wav").is_none());
    }
}
