//! Sound files as DarkPlacesRM loads them (`snd_mem.c`, `snd_wav.c`,
//! `snd_ogg.c`): PCM WAV and Ogg Vorbis, decoded whole into 16-bit
//! samples; and, beyond DarkPlacesRM, MP3 and FLAC (with `symphonia`,
//! MPL-2.0) and Ogg Opus (with `opus-pure`, BSD-3-Clause), told apart by
//! their first bytes. Opus decodes at 48 kHz. Files of more than two
//! channels are refused, as DarkPlacesRM refuses them.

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
        if path.to_ascii_lowercase().ends_with(".wav") { parse_wav(&data) } else { parse(&data) }
    })
}

/// The other extensions a sound or track is looked for under, after
/// DarkPlacesRM's `.wav` and `.ogg`.
pub const MORE_EXTENSIONS: [&str; 3] = ["flac", "opus", "mp3"];

/// `foo.wav` is tried as `foo.wav`, `foo.ogg`, then [`MORE_EXTENSIONS`];
/// `foo.ogg` (or `.ogv`) as itself then those; a name with one of those
/// extensions as itself; other names are not sounds.
fn with_fallback(path: &str) -> Vec<String> {
    let lower = path.to_ascii_lowercase();
    let Some((base, ext)) = lower.rsplit_once('.') else { return Vec::new() };
    let base = &path[..base.len()];
    let more = MORE_EXTENSIONS.iter().map(|e| format!("{base}.{e}"));
    match ext {
        "wav" => [path.to_string(), format!("{base}.ogg")].into_iter().chain(more).collect(),
        "ogg" | "ogv" => std::iter::once(path.to_string()).chain(more).collect(),
        e if MORE_EXTENSIONS.contains(&e) => vec![path.to_string()],
        _ => Vec::new(),
    }
}

/// A sound file other than a WAV, by its first bytes: Ogg Vorbis (with
/// its loop tags, [`parse_ogg`]), Ogg Opus, FLAC or MP3, decoded whole.
pub fn parse(data: &[u8]) -> Option<Sound> {
    if is_opus(data) || !data.starts_with(b"OggS") {
        let mut stream = Stream::new(std::sync::Arc::from(data))?;
        let mut samples = Vec::new();
        while let Some(packet) = stream.next_packet() {
            samples.extend(packet);
        }
        return (!samples.is_empty()).then_some(Sound { rate: stream.rate, channels: stream.channels, samples, loop_start: None });
    }
    parse_ogg(data)
}

/// Whether an Ogg file holds Opus (its first packet is `OpusHead`).
fn is_opus(data: &[u8]) -> bool {
    data.starts_with(b"OggS") && data.get(28..36) == Some(b"OpusHead")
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

/// A compressed sound file decoded a packet at a time, as DarkPlaces
/// streams its music (`OGG_FetchSound`): a track of minutes holds its
/// compressed bytes only, not tens of megabytes of samples. Ogg Vorbis,
/// Ogg Opus, FLAC or MP3.
pub struct Stream {
    data: std::sync::Arc<[u8]>,
    decoder: Decoder,
    /// Samples per second.
    pub rate: u32,
    /// 1 or 2; the packets are interleaved.
    pub channels: u16,
}

/// The decoders a [`Stream`] uses.
enum Decoder {
    Vorbis(Box<lewton::inside_ogg::OggStreamReader<Cursor<std::sync::Arc<[u8]>>>>),
    Opus {
        reader: Box<opus_pure::OggOpusReader<Cursor<std::sync::Arc<[u8]>>>>,
        decoder: Box<opus_pure::OpusDecoder>,
        /// Takes the encoder's delay off the start and the padding off
        /// the end.
        trim: opus_pure::Trim,
    },
    /// MP3 and FLAC.
    Symphonia {
        format: Box<dyn symphonia::core::formats::FormatReader>,
        decoder: Box<dyn symphonia::core::codecs::audio::AudioDecoder>,
        track: u32,
    },
}

/// The older name of [`Stream`], from when it read Ogg Vorbis only.
pub type OggStream = Stream;

impl Stream {
    /// The stream of `data`, `None` if it is none of the formats or not
    /// of one or two channels.
    pub fn new(data: std::sync::Arc<[u8]>) -> Option<Self> {
        if is_opus(&data) {
            let reader = opus_pure::OggOpusReader::new(Cursor::new(data.clone())).ok()?;
            let head = reader.head().clone();
            let channels = u16::from(head.channel_count);
            if !(1..=2).contains(&channels) {
                return None;
            }
            let decoder = head.decoder(48_000).ok()?;
            let trim = opus_pure::Trim::new(&head, 48_000, channels as usize).ok()?;
            return Some(Self { data, decoder: Decoder::Opus { reader: Box::new(reader), decoder: Box::new(decoder), trim }, rate: 48_000, channels });
        }
        if data.starts_with(b"OggS") {
            let reader = lewton::inside_ogg::OggStreamReader::new(Cursor::new(data.clone())).ok()?;
            let channels = reader.ident_hdr.audio_channels as u16;
            let rate = reader.ident_hdr.audio_sample_rate;
            return (1..=2).contains(&channels).then_some(Self { data, decoder: Decoder::Vorbis(Box::new(reader)), rate, channels });
        }
        use symphonia::core::codecs::CodecParameters;
        use symphonia::core::formats::TrackType;
        let source = symphonia::core::io::MediaSourceStream::new(Box::new(Cursor::new(data.clone())), Default::default());
        let format = symphonia::default::get_probe().probe(&Default::default(), source, Default::default(), Default::default()).ok()?;
        let track = format.default_track(TrackType::Audio)?;
        let Some(CodecParameters::Audio(params)) = &track.codec_params else { return None };
        let channels = params.channels.as_ref()?.count() as u16;
        let rate = params.sample_rate?;
        if !(1..=2).contains(&channels) {
            return None;
        }
        let decoder = symphonia::default::get_codecs().make_audio_decoder(params, &Default::default()).ok()?;
        let track = track.id;
        Some(Self { data, decoder: Decoder::Symphonia { format, decoder, track }, rate, channels })
    }

    /// The next interleaved samples, empty packets skipped; `None` at the
    /// end or on a decoding error.
    pub fn next_packet(&mut self) -> Option<Vec<i16>> {
        let channels = self.channels as usize;
        loop {
            let samples = match &mut self.decoder {
                Decoder::Vorbis(reader) => reader.read_dec_packet_itl().ok()??,
                Decoder::Opus { reader, decoder, trim } => {
                    let packet = reader.read_packet().ok()??;
                    let mut block = vec![0i16; opus_pure::MAX_PACKET_SAMPLES * channels];
                    let n = decoder.decode_s16(&packet.data, opus_pure::MAX_PACKET_SAMPLES, &mut block).ok()?;
                    trim.keep(&packet, &block[..n * channels]).to_vec()
                }
                Decoder::Symphonia { format, decoder, track } => {
                    let packet = format.next_packet().ok()??;
                    if packet.track_id != *track {
                        continue;
                    }
                    // A damaged frame is skipped, as players do.
                    let Ok(decoded) = decoder.decode(&packet) else { continue };
                    let mut samples = Vec::new();
                    decoded.copy_to_vec_interleaved::<i16>(&mut samples);
                    samples
                }
            };
            if !samples.is_empty() {
                return Some(samples);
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

    /// Half a second of a stereo 440 Hz tone, as an Ogg Opus file.
    fn opus_file() -> Vec<u8> {
        let mut encoder = opus_pure::OpusEncoder::new(48_000, 2, opus_pure::Application::Audio).unwrap();
        let pcm: Vec<f32> = (0..24_000).flat_map(|i| {
            let v = (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5;
            [v, v]
        }).collect();
        encoder.encode_ogg(&pcm, Vec::new()).unwrap()
    }

    #[test]
    fn opus_files_decode_to_their_length() {
        let sound = parse(&opus_file()).unwrap();
        assert_eq!((sound.rate, sound.channels, sound.frames()), (48_000, 2, 24_000));
        let loudest = sound.samples.iter().map(|s| s.unsigned_abs()).max().unwrap();
        assert!((8_000..=20_000).contains(&loudest), "{loudest}");
        // A stream rewinds to the start.
        let mut stream = Stream::new(std::sync::Arc::from(opus_file())).unwrap();
        let first = stream.next_packet().unwrap();
        while stream.next_packet().is_some() {}
        assert!(stream.rewind());
        assert_eq!(stream.next_packet().unwrap(), first);
    }

    #[test]
    fn sound_names_fall_back_to_the_other_formats() {
        assert_eq!(with_fallback("sound/a.wav"), ["sound/a.wav", "sound/a.ogg", "sound/a.flac", "sound/a.opus", "sound/a.mp3"]);
        assert_eq!(with_fallback("a.ogg"), ["a.ogg", "a.flac", "a.opus", "a.mp3"]);
        assert_eq!(with_fallback("a.mp3"), ["a.mp3"]);
        assert!(with_fallback("a.txt").is_empty());
        // A game sound asked as `.wav` found as an Opus file of a mod.
        let dir = std::env::temp_dir().join(format!("rexuiz-sound-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sound/misc")).unwrap();
        std::fs::write(dir.join("sound/misc/beep.opus"), opus_file()).unwrap();
        let mut vfs = Vfs::new();
        vfs.mount_game_dir(&dir).unwrap();
        assert_eq!(load(&vfs, "misc/beep.wav").unwrap().frames(), 24_000);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// `SOUND_FILES`: paths, separated by commas, of sound files to
    /// decode (FLAC, MP3, Opus... made by another program).
    #[test]
    #[ignore = "needs sound files (SOUND_FILES)"]
    fn real_sound_files_decode() {
        for path in std::env::var("SOUND_FILES").unwrap().split(',') {
            let sound = parse(&std::fs::read(path).unwrap()).unwrap_or_else(|| panic!("{path} does not decode"));
            let loudest = sound.samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
            println!("{path}: {} Hz, {} channels, {} frames, loudest {loudest}", sound.rate, sound.channels, sound.frames());
            assert!(sound.frames() > 0 && loudest > 1000);
        }
    }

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
        // DarkPlaces' two first; the other formats after.
        assert_eq!(with_fallback("sound/weapons/a.wav")[..2], ["sound/weapons/a.wav", "sound/weapons/a.ogg"]);
        assert_eq!(with_fallback("a.ogg")[0], "a.ogg");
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
