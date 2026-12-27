//! Background music, as DarkPlaces emulates a CD player with sound files
//! (`cd_shared.c`): the server's `svc_cdtrack` or a `cd loop` command
//! names a track, a number `cd remap` turns into a name
//! (`g_cdtracks_remaplist`, `sound/cdtracks/NAME.ogg`), and the menu
//! plays `menu_cdtrack`. The music plays at `bgmvolume` times
//! `mastervolume`, whatever `volume` is (`CHANNELFLAG_FULLVOLUME`), and
//! pauses at a `bgmvolume` of 0.
//!
//! A track decodes as it plays ([`rexuiz_assets::sound::OggStream`]):
//! only its compressed bytes stay in memory.

use std::sync::Arc;

use rexuiz_assets::sound::{OggStream, Sound};
use rexuiz_assets::vfs::Vfs;

/// Where a track's samples come from.
enum Source {
    /// Any other format, decoded a packet at a time.
    Ogg(OggStream),
    /// A WAV file, decoded whole (the game has none as music), and the
    /// next frame to hand out.
    Whole(Arc<Sound>, bool),
}

impl Source {
    fn rate(&self) -> u32 {
        match self {
            Source::Ogg(s) => s.rate,
            Source::Whole(s, _) => s.rate,
        }
    }

    fn channels(&self) -> usize {
        match self {
            Source::Ogg(s) => s.channels as usize,
            Source::Whole(s, _) => s.channels as usize,
        }
    }

    /// The next samples, `None` at the end.
    fn next(&mut self) -> Option<Vec<i16>> {
        match self {
            Source::Ogg(s) => s.next_packet(),
            Source::Whole(s, done) if !*done => {
                *done = true;
                Some(s.samples.clone())
            }
            Source::Whole(..) => None,
        }
    }

    fn rewind(&mut self) -> bool {
        match self {
            Source::Ogg(s) => s.rewind(),
            Source::Whole(_, done) => {
                *done = false;
                true
            }
        }
    }
}

/// A track playing.
pub struct Track {
    /// The file, as found.
    pub path: String,
    /// The name asked for (a remapped number, or `menu_cdtrack`).
    pub name: String,
    looping: bool,
    source: Source,
    /// Decoded samples not yet played, interleaved.
    buffer: Vec<i16>,
    /// Frames into `buffer`, fractional (the track's rate rarely is the
    /// output's).
    position: f64,
    ended: bool,
}

impl Track {
    /// `path` of `vfs` as a track (a WAV DarkPlaces reads decoded whole,
    /// anything else streamed: Ogg Vorbis, or beyond DarkPlaces every
    /// format of [`rexuiz_assets::sound`]), or `None` if it cannot be
    /// read.
    /// It starts `start` seconds in (`cd loop N START`, the radio joining
    /// a track already playing); past its end, a looping track wraps and
    /// the others have ended.
    pub fn open(vfs: &Vfs, path: &str, name: &str, looping: bool, start: f32) -> Option<Self> {
        let data = vfs.read(path)?;
        // A WAV DarkPlaces reads is decoded whole, as there; any other
        // file (other WAVs included) streams.
        let source = match rexuiz_assets::sound::parse_wav(&data) {
            Some(sound) => Source::Whole(Arc::new(sound), false),
            None => Source::Ogg(OggStream::new(Arc::from(data))?),
        };
        let mut track = Self { path: path.to_string(), name: name.to_string(), looping, source, buffer: Vec::new(), position: 0.0, ended: false };
        track.skip(start);
        Some(track)
    }

    /// Decode and drop the first `seconds`.
    fn skip(&mut self, seconds: f32) {
        let channels = self.source.channels();
        let mut left = (seconds.max(0.0) as f64 * self.source.rate() as f64) as usize * channels;
        let mut rewound = false;
        while left > 0 {
            match self.source.next() {
                Some(p) if p.len() <= left => left -= p.len(),
                Some(p) => {
                    self.buffer.extend_from_slice(&p[left..]);
                    left = 0;
                }
                None if self.looping && !rewound && self.source.rewind() => rewound = true,
                None => {
                    self.ended = true;
                    return;
                }
            }
        }
    }

    /// Whether it has played to its end (never, looping).
    pub fn ended(&self) -> bool {
        self.ended
    }

    /// Add the next `out.len() / 2` stereo frames at `rate` per second,
    /// times `gain`, interpolating linearly; a mono track plays on both
    /// sides. At its end a looping track starts again, the others stop.
    pub fn mix(&mut self, out: &mut [f32], rate: u32, gain: f32) {
        let channels = self.source.channels();
        let step = self.source.rate() as f64 / rate.max(1) as f64;
        for frame in out.chunks_exact_mut(2) {
            let index = self.position as usize;
            // Two frames ahead, for the interpolation.
            let mut rewound = false;
            while self.buffer.len() / channels < index + 2 && !self.ended {
                match self.source.next() {
                    Some(p) => self.buffer.extend(p),
                    // A looping track joins its start to its end; a track
                    // giving nothing even from its start is over.
                    None if self.looping && !rewound && self.source.rewind() => rewound = true,
                    None => self.ended = !self.looping || rewound,
                }
                if self.ended || (rewound && self.buffer.len() / channels >= index + 2) {
                    break;
                }
            }
            let frames = self.buffer.len() / channels;
            if index >= frames {
                self.ended = true;
                break;
            }
            let frac = (self.position - index as f64) as f32;
            let next = (index + 1).min(frames - 1);
            for (side, sample) in frame.iter_mut().enumerate() {
                let k = if channels == 2 { side } else { 0 };
                let a = self.buffer[index * channels + k] as f32 / 32768.0;
                let b = self.buffer[next * channels + k] as f32 / 32768.0;
                *sample += (a + (b - a) * frac) * gain;
            }
            self.position += step;
        }
        // Drop what has been played.
        let played = (self.position as usize).min(self.buffer.len() / channels);
        self.buffer.drain(..played * channels);
        self.position -= played as f64;
    }
}

/// Carry out `cd` on `mixer`, finding tracks in `vfs`. A track not found
/// leaves silence, as DarkPlaces does, and says so.
pub fn command(mixer: &mut crate::audio::Mixer, vfs: &Vfs, cd: Cd) {
    match cd {
        Cd::Play { name, looping, start } => {
            let track = find(vfs, &name, &mixer.music_remap).and_then(|path| Track::open(vfs, &path, &name, looping, start));
            match &track {
                Some(t) => println!("music: {} ({})", t.path, if looping { "looping" } else { "once" }),
                None => println!("music: could not load track {name}"),
            }
            mixer.play_music(track);
        }
        Cd::Stop => mixer.play_music(None),
        Cd::Reset => {
            mixer.play_music(None);
            mixer.music_remap.clear();
        }
        Cd::Remap(names) => mixer.music_remap = names,
    }
}

/// `CDAudio_Play_byName`'s search: the file of track `name`, a number
/// going first through `remap` (`cd remap`'s names, the first for track
/// 1). `None` if no file is there (DarkPlaces: "Could not load BGM
/// track.").
pub fn find(vfs: &Vfs, name: &str, remap: &[String]) -> Option<String> {
    let numeric = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let mut name = name.to_string();
    if numeric(&name) {
        let track: usize = name.parse::<u32>().map_or(0, |n| (n & 255) as usize);
        if let Some(to) = track.checked_sub(1).and_then(|i| remap.get(i)).filter(|r| !r.is_empty()) {
            name = to.clone();
        }
    }
    let candidates: Vec<String> = if numeric(&name) {
        let track = name.parse::<u32>().map_or(0, |n| n & 255);
        if track < 1 {
            return None;
        }
        let mut c = Vec::new();
        for width in [3, 2] {
            let t = format!("{track:0width$}");
            c.extend([format!("sound/cdtracks/track{t}.wav"), format!("sound/cdtracks/track{t}.ogg"), format!("music/track{t}.ogg"), format!("music/cdtracks/track{t}.ogg")]);
        }
        c
    } else {
        let n = &name;
        vec![
            n.clone(),
            format!("{n}.wav"),
            format!("{n}.ogg"),
            format!("sound/{n}"),
            format!("sound/{n}.wav"),
            format!("sound/{n}.ogg"),
            format!("sound/cdtracks/{n}"),
            format!("sound/cdtracks/{n}.wav"),
            format!("sound/cdtracks/{n}.ogg"),
            format!("music/{n}.ogg"),
            format!("music/cdtracks/{n}.ogg"),
        ]
    };
    // Then the same names in the formats DarkPlaces does not read.
    let more: Vec<String> = candidates
        .iter()
        .filter_map(|c| c.rsplit_once('.').filter(|(_, e)| ["ogg", "wav"].contains(&e.to_ascii_lowercase().as_str())).map(|(b, _)| b.to_string()))
        .flat_map(|b| rexuiz_assets::sound::MORE_EXTENSIONS.iter().map(move |e| format!("{b}.{e}")))
        .collect();
    candidates.into_iter().chain(more).find(|c| vfs.exists(c))
}

/// What a `cd` command (`CD_f`) asks of the music.
#[derive(Debug, Clone, PartialEq)]
pub enum Cd {
    /// `cd play NAME` (once) or `cd loop NAME`, from `START` seconds in
    /// (a third word, 0 without).
    Play { name: String, looping: bool, start: f32 },
    /// `cd stop`.
    Stop,
    /// `cd reset`: stop, and forget the remapping.
    Reset,
    /// `cd remap NAME...`: track N plays the Nth name.
    Remap(Vec<String>),
}

impl Cd {
    /// The command of `words` (`cd` first), `None` for the others (`cd
    /// info`, `cd on`, a `cd remap` without names, which only lists).
    pub fn parse(words: &[String]) -> Option<Self> {
        if words.first().map(String::as_str) != Some("cd") {
            return None;
        }
        let arg = |i: usize| words.get(i).map(|s| s.as_str());
        match arg(1)?.to_ascii_lowercase().as_str() {
            "play" | "loop" => Some(Cd::Play {
                name: arg(2)?.to_string(),
                looping: arg(1)?.eq_ignore_ascii_case("loop"),
                start: arg(3).and_then(|s| s.parse().ok()).unwrap_or(0.0),
            }),
            "stop" => Some(Cd::Stop),
            "reset" => Some(Cd::Reset),
            "remap" if words.len() > 2 => Some(Cd::Remap(words[2..].to_vec())),
            _ => None,
        }
    }
}

/// The server's radio (`client/radio.qc`): a track in a package to
/// download from an address, played once its file is there, looping or
/// once from where the server is in it. `_radio` (on by default, "Play
/// next track" in Rexuiz's radio dialog) lets it play; a forced track
/// turns it on. Packages are fetched in the background, each once.
#[derive(Default)]
pub struct Radio {
    /// Downloads under way: address, and the package once there.
    fetches: Vec<(String, std::thread::JoinHandle<anyhow::Result<std::path::PathBuf>>)>,
    /// The addresses fetched (or failed), not fetched again.
    done: std::collections::HashSet<String>,
    /// The packages downloaded, to mount in the game's files.
    pub ready: Vec<std::path::PathBuf>,
    /// The track waiting for its file: file, looping, the server time it
    /// started at (0 looping), and when it was asked for.
    pending: Option<(String, bool, f64, std::time::Instant)>,
}

/// `radio_think`'s patience: a track whose file is not there 300 s after
/// it was asked for is dropped.
const RADIO_WAIT: std::time::Duration = std::time::Duration::from_secs(300);

impl Radio {
    /// `radio_read`: `url` to preload, or to play `play` (file, looping,
    /// forced, the server time it started at). `enabled` is `_radio`,
    /// turned on by a forced track. Returns whether `bgmvolume` 0 should
    /// be raised for it (`volume` × 0.1, for this run).
    pub fn event(&mut self, url: &str, play: Option<(String, bool, bool, f32)>, enabled: &mut bool) -> bool {
        match play {
            None => {
                if *enabled {
                    self.fetch(url, None);
                }
                false
            }
            Some((file, looping, forced, start)) => {
                if !*enabled && !forced {
                    return false;
                }
                *enabled = true;
                self.fetch(url, Some(&file));
                self.pending = Some((file, looping, if looping { 0.0 } else { start as f64 }, std::time::Instant::now()));
                true
            }
        }
    }

    /// Download `url` once, in the background, into the DLC cache, as a
    /// package holding `file` when given.
    fn fetch(&mut self, url: &str, file: Option<&str>) {
        if self.done.contains(url) || self.fetches.iter().any(|(u, _)| u == url) {
            return;
        }
        let name = url.rsplit('/').next().unwrap_or_default().split(['?', '#']).next().unwrap_or_default().to_string();
        let Some(cache) = crate::dlc::cache_dir() else { return };
        let files: Vec<String> = file.map(str::to_string).into_iter().collect();
        let address = url.to_string();
        let task = std::thread::spawn(move || {
            let existing = cache.join(&name);
            if existing.is_file() {
                return Ok(existing);
            }
            crate::dlc::fetch_pak(&address, &name, &files, &cache, &crate::dlc::Throttle::new(None))
        });
        self.fetches.push((url.to_string(), task));
    }

    /// The downloads ended since the last call go to [`Radio::ready`]; the
    /// track waiting plays once `has_file` says its file is there:
    /// returned as the `cd` command to run (`now` the server time, for
    /// the start of a track playing once).
    pub fn poll(&mut self, has_file: &dyn Fn(&str) -> bool, now: f64) -> Option<Cd> {
        let mut i = 0;
        while i < self.fetches.len() {
            if self.fetches[i].1.is_finished() {
                let (url, task) = self.fetches.remove(i);
                match task.join() {
                    Ok(Ok(path)) => {
                        println!("radio: {}", path.display());
                        self.ready.push(path);
                    }
                    Ok(Err(e)) => eprintln!("radio: {e:#}"),
                    Err(_) => eprintln!("radio: the download panicked"),
                }
                self.done.insert(url);
            } else {
                i += 1;
            }
        }
        let (file, looping, started, asked) = self.pending.as_ref()?;
        if asked.elapsed() > RADIO_WAIT {
            self.pending = None;
            return None;
        }
        if !self.ready.is_empty() || !has_file(file) {
            return None;
        }
        let start = if *looping { 0.0 } else { (now - started).max(0.0) as f32 };
        let cd = Cd::Play { name: file.clone(), looping: *looping, start };
        self.pending = None;
        Some(cd)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn the_radio_waits_for_its_switch_and_file() {
        let mut radio = Radio::default();
        let mut enabled = false;
        // Not forced, the radio off: nothing.
        assert!(!radio.event("http://x/a.pk3", Some(("sound/a.ogg".into(), false, false, 5.0)), &mut enabled));
        assert!(radio.pending.is_none() && radio.fetches.is_empty());
        // Forced: turned on, waiting for its file.
        radio.done.insert("http://x/a.pk3".into());
        assert!(radio.event("http://x/a.pk3", Some(("sound/a.ogg".into(), false, true, 5.0)), &mut enabled));
        assert!(enabled);
        assert_eq!(radio.poll(&|_| false, 20.0), None);
        // There: it plays from 15 s in, once.
        assert_eq!(radio.poll(&|f| f == "sound/a.ogg", 20.0), Some(Cd::Play { name: "sound/a.ogg".into(), looping: false, start: 15.0 }));
        assert_eq!(radio.poll(&|_| true, 21.0), None);
    }

    #[test]
    fn cd_commands_parse() {
        assert_eq!(Cd::parse(&words("cd loop 3")), Some(Cd::Play { name: "3".into(), looping: true, start: 0.0 }));
        assert_eq!(Cd::parse(&words("cd play brokenlight")), Some(Cd::Play { name: "brokenlight".into(), looping: false, start: 0.0 }));
        assert_eq!(Cd::parse(&words("cd loop 1 12.5")), Some(Cd::Play { name: "1".into(), looping: true, start: 12.5 }));
        assert_eq!(Cd::parse(&words("cd remap a b")), Some(Cd::Remap(vec!["a".into(), "b".into()])));
        assert_eq!(Cd::parse(&words("cd remap")), None);
        assert_eq!(Cd::parse(&words("cd reset")), Some(Cd::Reset));
        assert_eq!(Cd::parse(&words("say cd")), None);
    }

    #[test]
    fn tracks_are_found_as_darkplaces_finds_them() {
        let vfs = Vfs::new();
        // Nothing mounted: nothing found.
        assert_eq!(find(&vfs, "3", &[]), None);
        assert_eq!(find(&vfs, "0", &[]), None);
    }

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn the_game_tracks_play_and_loop() {
        let mut vfs = Vfs::new();
        for dir in rexuiz_assets::default_game_dirs() {
            vfs.mount_game_dir(&dir).unwrap();
        }
        let remap = words("digital-pursuit breakdown-easy brainsukker");
        let path = find(&vfs, "2", &remap).expect("track 2");
        assert_eq!(path, "sound/cdtracks/breakdown-easy.ogg");
        let mut track = Track::open(&vfs, &path, "2", true, 0.0).unwrap();
        // Joined 10 s in, the track is still on.
        assert!(!Track::open(&vfs, &path, "2", false, 10.0).unwrap().ended());
        let mut out = vec![0.0f32; 48000 * 2];
        track.mix(&mut out, 48000, 1.0);
        assert!(out.iter().any(|s| s.abs() > 0.01), "a second of silence");
        assert!(!track.ended());
        // Only what is not yet played stays decoded.
        assert!(track.buffer.len() < 44100 * 2);
    }

    #[test]
    fn a_short_track_ends_or_loops() {
        let wav = |frames: usize| {
            let pcm: Vec<u8> = (0..frames).flat_map(|i| ((i as i16) * 100).to_le_bytes()).collect();
            let mut d = b"RIFF".to_vec();
            d.extend((36 + pcm.len() as u32).to_le_bytes());
            d.extend(b"WAVEfmt ");
            d.extend(16u32.to_le_bytes());
            d.extend(1u16.to_le_bytes());
            d.extend(1u16.to_le_bytes());
            d.extend(48000u32.to_le_bytes());
            d.extend(96000u32.to_le_bytes());
            d.extend(2u16.to_le_bytes());
            d.extend(16u16.to_le_bytes());
            d.extend(b"data");
            d.extend((pcm.len() as u32).to_le_bytes());
            d.extend(pcm);
            d
        };
        let sound = Arc::new(rexuiz_assets::sound::parse_wav(&wav(100)).unwrap());
        let mut once = Track { path: String::new(), name: String::new(), looping: false, source: Source::Whole(sound.clone(), false), buffer: Vec::new(), position: 0.0, ended: false };
        let mut out = vec![0.0f32; 400];
        once.mix(&mut out, 48000, 1.0);
        assert!(once.ended());
        let mut looped = Track { looping: true, source: Source::Whole(sound, false), ..once };
        looped.ended = false;
        looped.buffer.clear();
        looped.position = 0.0;
        let mut out = vec![0.0f32; 1000];
        looped.mix(&mut out, 48000, 1.0);
        assert!(!looped.ended());
        // The second pass plays the start again.
        assert_eq!(out[2 * 100], 0.0);
        assert!(out[2 * 101] > 0.0);
    }
}
