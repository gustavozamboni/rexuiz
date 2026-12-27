//! Sound files as DarkPlacesRM loads them (`snd_mem.c`, `snd_wav.c`,
//! `snd_ogg.c`): PCM WAV and Ogg Vorbis, decoded whole into 16-bit
//! samples. Beyond DarkPlacesRM, told apart by their first bytes, not
//! their names:
//!
//! - Ogg Opus (`opus-pure`, BSD-3-Clause), at 48 kHz, surround included,
//!   with its output gain applied;
//! - with `symphonia` (MPL-2.0): FLAC (also in Ogg), MP3, MP2 and MP1,
//!   AAC and ALAC (in MP4/M4A or CAF), AIFF, and WAV files DarkPlacesRM
//!   refuses (24 and 32-bit, floating point, A-law, mu-law, ADPCM,
//!   WAVE_FORMAT_EXTENSIBLE).
//!
//! DarkPlacesRM refuses files of more than two channels; here they are
//! mixed down to stereo ([`downmix_gains`]). Loop points come from the
//! tags of every tagged format ([`loop_points`]) and from WAV `cue ` and
//! `smpl` chunks.

use std::io::Cursor;
use std::sync::Arc;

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
    /// channel); `None` plays once. A WAV `cue ` (or `smpl`) chunk or a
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
/// game data has only those), then to [`MORE_EXTENSIONS`]. `None` if none
/// is found or decodes.
pub fn load(vfs: &Vfs, name: &str) -> Option<Sound> {
    let mut candidates = Vec::new();
    let lower = name.to_ascii_lowercase();
    if !lower.starts_with("sound/") {
        candidates.extend(with_fallback(&format!("sound/{name}")));
    }
    candidates.extend(with_fallback(name));
    candidates.into_iter().find_map(|path| parse(&vfs.read(&path)?))
}

/// The other extensions a sound or track is looked for under, after
/// DarkPlacesRM's `.wav` and `.ogg`, best compression first.
pub const MORE_EXTENSIONS: [&str; 9] = ["opus", "flac", "mp3", "m4a", "aac", "aiff", "aif", "caf", "mp2"];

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

/// Any sound file, by its first bytes, decoded whole: a WAV DarkPlacesRM
/// reads goes through [`parse_wav`], as in the engine; anything else
/// through a [`Stream`], with its loop tags or WAV loop chunks.
pub fn parse(data: &[u8]) -> Option<Sound> {
    if let Some(sound) = parse_wav(data) {
        return Some(sound);
    }
    let mut stream = Stream::new(Arc::from(data))?;
    let mut samples = Vec::new();
    while let Some(packet) = stream.next_packet() {
        samples.extend(packet);
    }
    if samples.is_empty() {
        return None;
    }
    let channels = stream.channels;
    let frames = samples.len() / channels as usize;
    let (start, end) = if is_wav(data) { wav_loop(&riff_chunks(&data[12..])) } else { loop_points(&stream.tags, frames) };
    if let Some(end) = end.filter(|_| start.is_some()) {
        samples.truncate(end * channels as usize);
    }
    let frames = samples.len() / channels as usize;
    Some(Sound { rate: stream.rate, channels, samples, loop_start: start.filter(|&s| s < frames) })
}

/// `OGG_LoadVorbisFile`, now any format: see [`parse`].
pub fn parse_ogg(data: &[u8]) -> Option<Sound> {
    parse(data)
}

/// Whether an Ogg file holds Opus (its first packet is `OpusHead`).
fn is_opus(data: &[u8]) -> bool {
    data.starts_with(b"OggS") && data.get(28..36) == Some(b"OpusHead")
}

fn is_wav(data: &[u8]) -> bool {
    data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WAVE"
}

/// `S_LoadWavFile`: PCM, 8 bits (unsigned) or 16 bits, mono or stereo;
/// `None` for any other WAV, which [`parse`] then decodes. A `cue ` chunk
/// gives the loop start; a following `LIST` chunk with a `mark` (as Cool
/// Edit writes) ends the sound at the loop's end.
pub fn parse_wav(data: &[u8]) -> Option<Sound> {
    if !is_wav(data) {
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
    // DarkPlacesRM reads only `cue `.
    let (loop_start, end) = cue_loop(&chunks);
    if let (Some(_), Some(end)) = (loop_start, end) {
        samples.truncate(end * channels as usize);
    }
    let frames = samples.len() / channels as usize;
    Some(Sound { rate, channels, samples, loop_start: loop_start.filter(|&s| s < frames) })
}

/// The loop of a `cue ` chunk: the first cue point's sample offset
/// (`data_p += 32` from the chunk's start, past its 8-byte header), and
/// its end when a `LIST` `mark` follows.
fn cue_loop(chunks: &[([u8; 4], &[u8])]) -> (Option<usize>, Option<usize>) {
    let Some(i) = chunks.iter().position(|(id, _)| id == b"cue ") else { return (None, None) };
    let cue = chunks[i].1;
    if cue.len() < 28 {
        return (None, None);
    }
    let start = u32::from_le_bytes([cue[24], cue[25], cue[26], cue[27]]) as usize;
    let end = match chunks.get(i + 1) {
        Some((id, list)) if id == b"LIST" && list.len() >= 24 && &list[20..24] == b"mark" => {
            Some(start + u32::from_le_bytes([list[16], list[17], list[18], list[19]]) as usize)
        }
        _ => None,
    };
    (Some(start), end)
}

/// A WAV's loop: its `cue ` chunk's, else the first loop of its `smpl`
/// chunk (start, and end inclusive), as samplers write.
fn wav_loop(chunks: &[([u8; 4], &[u8])]) -> (Option<usize>, Option<usize>) {
    let cue = cue_loop(chunks);
    if cue.0.is_some() {
        return cue;
    }
    let Some((_, smpl)) = chunks.iter().find(|(id, _)| id == b"smpl") else { return (None, None) };
    let word = |at: usize| smpl.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    match (word(28), word(44), word(48)) {
        (Some(loops), Some(start), Some(end)) if loops > 0 && end >= start => (Some(start), Some(end + 1)),
        _ => (None, None),
    }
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

/// The loop in tags `(name, value)`, as DarkPlaces reads Ogg Vorbis
/// comments (`OGG_LoadVorbisFile`), for every tagged format: DarkPlaces'
/// `LOOP_START` (with `LOOP_END` or `LOOP_LENGTH`), RPG Maker's
/// `LOOPSTART` (with `LOOPLENGTH` or `LOOPEND`) and `LOOPPOINT`, in
/// frames of the decoded sound (at 48 kHz for Opus), names in any case;
/// an ID3 `TXXX:` prefix is ignored. Returns the start and the end, both
/// clamped to `frames`. ReplayGain tags are not applied.
pub fn loop_points(tags: &[(String, String)], frames: usize) -> (Option<usize>, Option<usize>) {
    let tag = |name: &str| {
        tags.iter()
            .find(|(k, _)| k.trim_start_matches("TXXX:").eq_ignore_ascii_case(name))
            .and_then(|(_, v)| v.trim().parse::<f64>().ok())
    };
    let (start, end, length) = if let Some(start) = tag("LOOP_START") {
        (Some(start), tag("LOOP_END"), if tag("LOOP_END").is_none() { tag("LOOP_LENGTH") } else { None })
    } else if let Some(start) = tag("LOOPSTART") {
        let length = tag("LOOPLENGTH");
        (Some(start), if length.is_none() { tag("LOOPEND") } else { None }, length)
    } else {
        (tag("LOOPPOINT"), None, None)
    };
    let Some(start) = start else { return (None, None) };
    let start = start.clamp(0.0, frames as f64) as usize;
    let end = end.or(length.map(|l| start as f64 + l)).map(|e| e.clamp(0.0, frames as f64) as usize);
    (Some(start), end)
}

/// Where a channel sits, to mix it down to stereo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Speaker {
    Left,
    Right,
    Centre,
    /// Low frequencies: left out, as most stereo downmixes do.
    Lfe,
    SurroundLeft,
    SurroundRight,
    SurroundCentre,
}

/// The order of the channels of Vorbis and of Opus mapping family 1
/// (Vorbis I specification, section 4.3.9), for 3 to 8 channels.
pub fn vorbis_speakers(channels: usize) -> Option<Vec<Speaker>> {
    use Speaker::*;
    Some(match channels {
        3 => vec![Left, Centre, Right],
        4 => vec![Left, Right, SurroundLeft, SurroundRight],
        5 => vec![Left, Centre, Right, SurroundLeft, SurroundRight],
        6 => vec![Left, Centre, Right, SurroundLeft, SurroundRight, Lfe],
        7 => vec![Left, Centre, Right, SurroundLeft, SurroundRight, SurroundCentre, Lfe],
        8 => vec![Left, Centre, Right, SurroundLeft, SurroundRight, SurroundLeft, SurroundRight, Lfe],
        _ => return None,
    })
}

/// Channels without known places: even ones on the left, odd ones on
/// the right.
fn plain_speakers(channels: usize) -> Vec<Speaker> {
    (0..channels).map(|c| if c % 2 == 0 { Speaker::Left } else { Speaker::Right }).collect()
}

/// Each channel's share of the left and the right ear (ITU-R BS.775:
/// centre and surrounds at -3 dB), scaled so that a full-scale signal on
/// every channel at once does not clip.
pub fn downmix_gains(speakers: &[Speaker]) -> Vec<[f32; 2]> {
    use Speaker::*;
    const H: f32 = std::f32::consts::FRAC_1_SQRT_2;
    let gains: Vec<[f32; 2]> = speakers
        .iter()
        .map(|s| match s {
            Left => [1.0, 0.0],
            Right => [0.0, 1.0],
            Centre => [H, H],
            Lfe => [0.0, 0.0],
            SurroundLeft => [H, 0.0],
            SurroundRight => [0.0, H],
            SurroundCentre => [0.5, 0.5],
        })
        .collect();
    let loudest = (0..2).map(|e| gains.iter().map(|g| g[e]).sum::<f32>()).fold(1.0f32, f32::max);
    gains.into_iter().map(|g| g.map(|v| v / loudest)).collect()
}

/// A compressed sound file decoded a packet at a time, as DarkPlaces
/// streams its music (`OGG_FetchSound`): a track of minutes holds its
/// compressed bytes only, not tens of megabytes of samples. Any format of
/// the module's list but the WAVs DarkPlacesRM reads itself.
pub struct Stream {
    data: Arc<[u8]>,
    decoder: Decoder,
    /// Samples per second.
    pub rate: u32,
    /// 1 or 2 (after mixing down); the packets are interleaved.
    pub channels: u16,
    /// The file's own channels.
    pub source_channels: u16,
    /// The file's tags (`name`, `value`), for [`loop_points`].
    pub tags: Vec<(String, String)>,
    /// How each of the file's channels goes to the left and right, when
    /// it has more than two or a gain applies.
    mix: Option<Vec<[f32; 2]>>,
    /// A factor on every sample (Opus' output gain), when not 1.
    gain: f32,
}

/// The decoders a [`Stream`] uses.
enum Decoder {
    Vorbis(Box<lewton::inside_ogg::OggStreamReader<Cursor<Arc<[u8]>>>>),
    Opus {
        reader: Box<opus_pure::OggOpusReader<Cursor<Arc<[u8]>>>>,
        decoder: OpusDecoder,
        /// Takes the encoder's delay off the start and the padding off
        /// the end.
        trim: opus_pure::Trim,
    },
    Symphonia {
        format: Box<dyn symphonia::core::formats::FormatReader>,
        decoder: Box<dyn symphonia::core::codecs::audio::AudioDecoder>,
        track: u32,
    },
}

/// Opus of one stream (mono or stereo) or several (surround).
enum OpusDecoder {
    Single(Box<opus_pure::OpusDecoder>),
    Multi(Box<opus_pure::OpusMSDecoder>),
}

/// The older name of [`Stream`], from when it read Ogg Vorbis only.
pub type OggStream = Stream;

impl Stream {
    /// The stream of `data`, `None` if it is none of the formats or has no
    /// channels.
    pub fn new(data: Arc<[u8]>) -> Option<Self> {
        if is_opus(&data) {
            return Self::opus(data);
        }
        if data.starts_with(b"OggS")
            && let Ok(reader) = lewton::inside_ogg::OggStreamReader::new(Cursor::new(data.clone()))
        {
            let channels = reader.ident_hdr.audio_channels as usize;
            let rate = reader.ident_hdr.audio_sample_rate;
            let tags = reader.comment_hdr.comment_list.clone();
            let speakers = vorbis_speakers(channels).unwrap_or_else(|| plain_speakers(channels));
            return Self::finish(data, Decoder::Vorbis(Box::new(reader)), rate, channels, &speakers, tags, 1.0);
        }
        // Ogg FLAC, and every other format.
        Self::symphonia(data)
    }

    fn opus(data: Arc<[u8]>) -> Option<Self> {
        let reader = opus_pure::OggOpusReader::new(Cursor::new(data.clone())).ok()?;
        let head = reader.head().clone();
        let channels = usize::from(head.channel_count);
        let decoder = if head.mapping_family == 0 {
            OpusDecoder::Single(Box::new(head.decoder(48_000).ok()?))
        } else {
            OpusDecoder::Multi(Box::new(opus_pure::OpusMSDecoder::new(48_000, channels, head.mapping_family).ok()?))
        };
        let trim = opus_pure::Trim::new(&head, 48_000, channels).ok()?;
        let tags = reader.tags().comments.iter().filter_map(|c| c.split_once('=')).map(|(k, v)| (k.to_string(), v.to_string())).collect();
        let speakers = match head.mapping_family {
            1 => vorbis_speakers(channels).unwrap_or_else(|| plain_speakers(channels)),
            _ => plain_speakers(channels),
        };
        // RFC 7845: players apply the output gain, in Q7.8 dB.
        let gain = 10f32.powf(f32::from(head.output_gain_q8) / (20.0 * 256.0));
        Self::finish(data, Decoder::Opus { reader: Box::new(reader), decoder, trim }, 48_000, channels, &speakers, tags, gain)
    }

    fn symphonia(data: Arc<[u8]>) -> Option<Self> {
        use symphonia::core::audio::{Channels, Position};
        use symphonia::core::codecs::CodecParameters;
        use symphonia::core::formats::TrackType;
        let source = symphonia::core::io::MediaSourceStream::new(Box::new(Cursor::new(data.clone())), Default::default());
        let mut format = symphonia::default::get_probe().probe(&Default::default(), source, Default::default(), Default::default()).ok()?;
        let track = format.default_track(TrackType::Audio)?;
        let Some(CodecParameters::Audio(params)) = &track.codec_params else { return None };
        let channels = params.channels.clone()?;
        let rate = params.sample_rate?;
        let decoder = symphonia::default::get_codecs().make_audio_decoder(params, &Default::default()).ok()?;
        let track = track.id;
        // Symphonia orders positioned channels by their position's bit.
        let speakers = match &channels {
            Channels::Positioned(positions) => positions
                .iter()
                .map(|p| {
                    if p.intersects(Position::LFE1 | Position::LFE2) {
                        Speaker::Lfe
                    } else if p.intersects(Position::FRONT_CENTER | Position::TOP_CENTER | Position::TOP_FRONT_CENTER) {
                        Speaker::Centre
                    } else if p.intersects(Position::REAR_CENTER | Position::TOP_REAR_CENTER) {
                        Speaker::SurroundCentre
                    } else if p.intersects(Position::FRONT_LEFT | Position::FRONT_LEFT_CENTER | Position::FRONT_LEFT_WIDE | Position::TOP_FRONT_LEFT) {
                        Speaker::Left
                    } else if p.intersects(Position::FRONT_RIGHT | Position::FRONT_RIGHT_CENTER | Position::FRONT_RIGHT_WIDE | Position::TOP_FRONT_RIGHT) {
                        Speaker::Right
                    } else if p.bits().trailing_zeros() % 2 == 0 {
                        // The other places alternate left, right.
                        Speaker::SurroundLeft
                    } else {
                        Speaker::SurroundRight
                    }
                })
                .collect(),
            other => plain_speakers(other.count()),
        };
        // Tags of the file and of its track; an ID3 `TXXX` tag's name is
        // its description.
        let mut tags = Vec::new();
        let mut metadata = format.metadata();
        // `pop` gives the older revisions; the latest stays `current`.
        let mut revisions = Vec::new();
        while let Some(revision) = metadata.pop() {
            revisions.push(revision);
        }
        revisions.extend(metadata.current().cloned());
        drop(metadata);
        for revision in &revisions {
            for tag in revision.media.tags.iter().chain(revision.per_track.iter().flat_map(|t| &t.metadata.tags)) {
                let description = tag.raw.sub_fields.iter().flat_map(|f| f.iter()).find(|f| f.field.eq_ignore_ascii_case("description"));
                let name = description.map_or_else(|| tag.raw.key.clone(), |f| f.value.to_string());
                tags.push((name, tag.raw.value.to_string()));
            }
        }
        let count = speakers.len();
        Self::finish(data, Decoder::Symphonia { format, decoder, track }, rate, count, &speakers, tags, 1.0)
    }

    fn finish(data: Arc<[u8]>, decoder: Decoder, rate: u32, channels: usize, speakers: &[Speaker], tags: Vec<(String, String)>, gain: f32) -> Option<Self> {
        if channels == 0 || channels > 255 || rate == 0 {
            return None;
        }
        let mix = (channels > 2).then(|| downmix_gains(speakers));
        let gain = if (gain - 1.0).abs() < 1e-4 { 1.0 } else { gain };
        Some(Self { data, decoder, rate, channels: channels.min(2) as u16, source_channels: channels as u16, tags, mix, gain })
    }

    /// The next interleaved samples (mixed down to stereo, gain applied),
    /// empty packets skipped; `None` at the end or on a decoding error.
    pub fn next_packet(&mut self) -> Option<Vec<i16>> {
        let channels = self.source_channels as usize;
        loop {
            let samples = match &mut self.decoder {
                Decoder::Vorbis(reader) => reader.read_dec_packet_itl().ok()??,
                Decoder::Opus { reader, decoder, trim } => {
                    let packet = reader.read_packet().ok()??;
                    let mut block = vec![0i16; opus_pure::MAX_PACKET_SAMPLES * channels];
                    let n = match decoder {
                        OpusDecoder::Single(d) => d.decode_s16(&packet.data, opus_pure::MAX_PACKET_SAMPLES, &mut block).ok()?,
                        OpusDecoder::Multi(d) => d.decode_s16(&packet.data, opus_pure::MAX_PACKET_SAMPLES, &mut block).ok()?,
                    };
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
                return Some(self.mixed(samples));
            }
        }
    }

    /// `samples` of the file's channels, mixed down and scaled.
    fn mixed(&self, samples: Vec<i16>) -> Vec<i16> {
        let to_i16 = |v: f32| v.round().clamp(-32768.0, 32767.0) as i16;
        match &self.mix {
            None if self.gain == 1.0 => samples,
            None => samples.into_iter().map(|s| to_i16(f32::from(s) * self.gain)).collect(),
            Some(gains) => samples
                .chunks_exact(gains.len())
                .flat_map(|frame| {
                    let ear = |e: usize| frame.iter().zip(gains).map(|(&s, g)| f32::from(s) * g[e]).sum::<f32>() * self.gain;
                    [to_i16(ear(0)), to_i16(ear(1))]
                })
                .collect(),
        }
    }

    /// Start again from the beginning; `false` if the data no longer
    /// decodes.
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
    fn surround_mixes_down_to_stereo() {
        use Speaker::*;
        // 5.1 in Vorbis order: the centre to both ears, LFE left out, a
        // full-scale signal everywhere no louder than 1 on either ear.
        let gains = downmix_gains(&vorbis_speakers(6).unwrap());
        assert_eq!(gains[5], [0.0, 0.0]);
        assert!((gains[1][0] - gains[1][1]).abs() < 1e-6 && gains[1][0] > 0.0);
        assert_eq!((gains[0][1], gains[2][0]), (0.0, 0.0));
        for e in 0..2 {
            assert!((gains.iter().map(|g| g[e]).sum::<f32>() - 1.0).abs() < 1e-5);
        }
        // Stereo stays as it is.
        assert_eq!(downmix_gains(&[Left, Right]), vec![[1.0, 0.0], [0.0, 1.0]]);
        assert_eq!(plain_speakers(3), vec![Left, Right, Left]);
    }

    #[test]
    fn loop_tags_of_every_format() {
        let tags = |list: &[(&str, &str)]| list.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>();
        assert_eq!(loop_points(&tags(&[("TXXX:LOOPSTART", "100"), ("LOOPLENGTH", "50")]), 1000), (Some(100), Some(150)));
        assert_eq!(loop_points(&tags(&[("loop_start", "10"), ("LOOP_END", "5000")]), 1000), (Some(10), Some(1000)));
        assert_eq!(loop_points(&tags(&[("LOOPPOINT", "7")]), 1000), (Some(7), None));
        assert_eq!(loop_points(&tags(&[("TITLE", "x")]), 1000), (None, None));
    }

    #[test]
    fn a_24_bit_wav_decodes_with_its_smpl_loop() {
        // 4 frames of 24-bit mono, which DarkPlacesRM refuses.
        let mut fmt = vec![1, 0, 1, 0];
        fmt.extend(8000u32.to_le_bytes());
        fmt.extend(24000u32.to_le_bytes());
        fmt.extend([3, 0, 24, 0]);
        let pcm: Vec<u8> = [0i32, 0x400000, -0x400000, 0x100000].iter().flat_map(|v| v.to_le_bytes()[..3].to_vec()).collect();
        // A `smpl` chunk with one loop over frames 1 to 2.
        let mut smpl = vec![0u8; 36];
        smpl[28] = 1;
        smpl.extend([0u8; 8]);
        smpl.extend(1u32.to_le_bytes());
        smpl.extend(2u32.to_le_bytes());
        smpl.extend([0u8; 8]);
        let mut body = b"WAVE".to_vec();
        for (id, chunk) in [(b"fmt ", &fmt), (b"data", &pcm), (b"smpl", &smpl)] {
            body.extend(id);
            body.extend((chunk.len() as u32).to_le_bytes());
            body.extend(chunk);
        }
        let mut wav = b"RIFF".to_vec();
        wav.extend((body.len() as u32).to_le_bytes());
        wav.extend(body);
        assert!(parse_wav(&wav).is_none());
        let sound = parse(&wav).unwrap();
        assert_eq!((sound.rate, sound.channels, sound.loop_start), (8000, 1, Some(1)));
        assert_eq!(sound.samples, vec![0, 16384, -16384]);
    }

    #[test]
    fn sound_names_fall_back_to_the_other_formats() {
        assert_eq!(with_fallback("sound/a.wav")[..4], ["sound/a.wav", "sound/a.ogg", "sound/a.opus", "sound/a.flac"]);
        assert_eq!(with_fallback("a.ogg").len(), 1 + MORE_EXTENSIONS.len());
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
        let mut failed = Vec::new();
        let list = std::env::var("SOUND_FILES").unwrap();
        for path in list.split(',') {
            let Some(sound) = parse(&std::fs::read(path).unwrap()) else {
                failed.push(path);
                continue;
            };
            let loudest = sound.samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
            let ear = |e: usize| sound.samples.iter().skip(e).step_by(sound.channels as usize).map(|s| s.unsigned_abs()).max().unwrap_or(0);
            println!("{path}: {} Hz, {} channels, {} frames, loudest {loudest} (left {}, right {}), loop {:?}", sound.rate, sound.channels, sound.frames(), ear(0), ear(1), sound.loop_start);
            assert!(sound.frames() > 0 && loudest > 1000);
        }
        assert!(failed.is_empty(), "do not decode: {failed:?}");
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
