//! DarkPlaces' demos (`cl_demo.c`): a game on a server, kept as the
//! messages the server sent, to watch again.
//!
//! A `.dem` file starts with the forced CD track as text and a new line
//! ("-1\n"), then holds each message the client received (after the
//! network layer: a whole reliable message, or an unreliable one) as a
//! little-endian 32-bit length, the three view angles (little-endian
//! floats, degrees: pitch down positive, yaw, roll) and the message.
//! A length with its top bit set (`DEMOMSG_CLIENT_TO_SERVER`) marks a
//! message the client sent, which playback skips. Recording ends with an
//! `svc_disconnect` message.
//!
//! Demos go to the user directory's `data/demos` (`record NAME`), and
//! for `cl_autodemo` where `cl_autodemo_nameformat` says (the game's
//! "demos/%Y-%m-%d_%H-%M", DarkPlaces' "autodemos/..."), as the game
//! keeps them. The
//! demos recorded here hold no `csprogs.dat` (the viewer does not use
//! one): DarkPlaces plays them with the game's own.

use anyhow::{Context, Result, bail};
use std::io::Write;
use std::path::{Path, PathBuf};

/// `DEMOMSG_CLIENT_TO_SERVER`.
const CLIENT_TO_SERVER: u32 = 0x8000_0000;
/// `svc_disconnect`.
const SVC_DISCONNECT: u8 = 2;
/// The largest message read (`NET_MAXMESSAGE`).
const MAX_MESSAGE: usize = crate::netchan::NET_MAXMESSAGE;

/// The user directory's game data, where demos are written; `None`
/// without a home.
pub fn user_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty())?;
    Some(PathBuf::from(home).join(".rexuiz/data"))
}

/// `record`'s file for `name`: under `demos/` (a name with a folder
/// keeps it), with `.dem` added when missing (`FS_DefaultExtension`).
/// `None` for a name with `..` ("Relative pathnames are not allowed"),
/// an absolute path or nothing.
pub fn record_path(dir: &Path, name: &str) -> Option<PathBuf> {
    let name = name.trim();
    if name.is_empty() || name.contains("..") || name.starts_with(['/', '\\']) || name.contains(':') {
        return None;
    }
    let name = if name.contains('/') { name.to_string() } else { format!("demos/{name}") };
    let name = if Path::new(&name).extension().is_none() { format!("{name}.dem") } else { name };
    Some(dir.join(name))
}

/// `cl_autodemo`'s file for a level: `format` (`cl_autodemo_nameformat`,
/// "autodemos/%Y-%m-%d_%H-%M") in local time, then `_` and the map's
/// name without its folder and extension (`cl.worldbasename`).
pub fn auto_path(dir: &Path, format: &str, map: &str) -> Option<PathBuf> {
    let base = Path::new(map).file_stem()?.to_string_lossy().into_owned();
    let stamp = crate::infobar::local_time(format);
    record_path(dir, &format!("{stamp}_{base}.dem"))
}

/// The demos to choose from in `dirs` (each a game data folder's
/// `demos`, `autodemos` and their subfolders), as their path from the
/// data folder (`demos/x.dem`) with their file, sorted, each name once
/// (the first folder wins, as the game's search path).
pub fn list(dirs: &[PathBuf]) -> Vec<(String, PathBuf)> {
    fn walk(base: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>, depth: usize) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let path = e.path();
            if path.is_dir() && depth < 4 {
                walk(base, &path, out, depth + 1);
            } else if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("dem"))
                && let Ok(rel) = path.strip_prefix(base)
            {
                out.push((rel.to_string_lossy().replace('\\', "/"), path));
            }
        }
    }
    let mut out = Vec::new();
    for dir in dirs {
        for sub in ["demos", "autodemos"] {
            walk(dir, &dir.join(sub), &mut out, 0);
        }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|(name, _)| seen.insert(name.clone()));
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// A demo being written.
#[derive(Debug)]
pub struct Recorder {
    file: std::io::BufWriter<std::fs::File>,
    pub path: PathBuf,
    finished: bool,
}

impl Recorder {
    /// Create `path` (and its folders) and write the header (`CL_Record_f`).
    pub fn start(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).with_context(|| format!("cannot create {}", parent.display()))?;
        }
        let file = std::fs::File::create(path).with_context(|| format!("cannot create {}", path.display()))?;
        let mut file = std::io::BufWriter::new(file);
        file.write_all(b"-1\n")?;
        Ok(Self { file, path: path.to_path_buf(), finished: false })
    }

    /// `CL_WriteDemoMessage`: `message` with the view `angles`.
    pub fn write(&mut self, message: &[u8], angles: [f32; 3]) -> std::io::Result<()> {
        self.file.write_all(&(message.len() as u32).to_le_bytes())?;
        for a in angles {
            self.file.write_all(&a.to_le_bytes())?;
        }
        self.file.write_all(message)
    }

    /// `CL_Stop_f`: the closing `svc_disconnect`, and the file flushed.
    pub fn finish(mut self) -> std::io::Result<PathBuf> {
        self.end()?;
        Ok(self.path.clone())
    }

    fn end(&mut self) -> std::io::Result<()> {
        if !self.finished {
            self.finished = true;
            self.write(&[SVC_DISCONNECT], [0.0; 3])?;
            self.file.flush()?;
        }
        Ok(())
    }
}

impl Drop for Recorder {
    /// A game that ends without [`Recorder::finish`] still closes its
    /// demo properly.
    fn drop(&mut self) {
        let _ = self.end();
    }
}

/// The demo the demo player's previous or next button plays after
/// `current` (`demo_track`): among the demos directly in `demos/` of
/// `list` ([`list`]'s names), the one before (`forward` false) or after,
/// wrapping round; `None` when `current` is not one of them (the player
/// then stops).
pub fn track<'a>(list: &'a [(String, PathBuf)], current: &str, forward: bool) -> Option<&'a (String, PathBuf)> {
    let demos: Vec<&(String, PathBuf)> = list.iter().filter(|(n, _)| n.strip_prefix("demos/").is_some_and(|rest| !rest.contains('/'))).collect();
    let i = demos.iter().position(|(n, _)| n == current)?;
    let n = demos.len();
    Some(demos[if forward { (i + 1) % n } else { (i + n - 1) % n }])
}

/// The demo player's title for demo `name`: without `demos/` and `.dem`.
pub fn title(name: &str) -> &str {
    let name = name.strip_prefix("demos/").unwrap_or(name);
    name.strip_suffix(".dem").unwrap_or(name)
}

/// How a demo started again for a seek back goes on: where to read up
/// to without waiting, its speed and whether it stays paused.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Resume {
    pub seek_to: Option<f64>,
    pub speed: f32,
    pub paused: bool,
}

impl Default for Resume {
    fn default() -> Self {
        Self { seek_to: None, speed: 1.0, paused: false }
    }
}

/// A demo being played (`CL_PlayDemo_f`, `CL_ReadDemoMessage`).
#[derive(Debug)]
pub struct Playback {
    data: Vec<u8>,
    at: usize,
    pub name: String,
    /// The file, to start again for a seek back (empty when read from
    /// bytes).
    pub path: PathBuf,
    /// `pausedemo`: the clock stands still (`cls.demopaused`).
    pub paused: bool,
    /// `slowmo`: how fast the clock runs, 1 the recorded speed.
    pub speed: f32,
    /// `rewind`'s target (`cls.td_starttime` abused): the messages are
    /// read without waiting until the clock passes this server time.
    pub seek_to: Option<f64>,
    /// `cl.mviewangles`: the angles of the newest message with a new
    /// server time, and of the one before.
    pub angles: [[f32; 3]; 2],
    /// `timedemo`: one message a frame, as fast as it draws, with the
    /// frames counted from the end of the sign-on.
    pub timedemo: Option<TimeDemo>,
}

/// `timedemo`'s count (`cls.td_frames`, `cls.td_starttime`).
#[derive(Debug, Clone, Copy)]
pub struct TimeDemo {
    pub frames: u32,
    pub start: Option<std::time::Instant>,
}

impl TimeDemo {
    /// `CL_FinishTimeDemo`'s report, `seconds` after the first frame.
    pub fn report(&self, seconds: f64) -> String {
        let fps = if seconds > 0.0 { f64::from(self.frames) / seconds } else { 0.0 };
        format!("{} frames {seconds:5.7} seconds {fps:5.7} fps", self.frames)
    }
}

impl Playback {
    /// Read demo file `path`, shown as `name`.
    pub fn open(path: &Path, name: &str, timedemo: bool) -> Result<Self> {
        let data = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
        let mut p = Self::from_bytes(data, name, timedemo)?;
        p.path = path.to_path_buf();
        Ok(p)
    }

    /// A demo of `data`: past its CD track line.
    pub fn from_bytes(data: Vec<u8>, name: &str, timedemo: bool) -> Result<Self> {
        let Some(newline) = data.iter().take(32).position(|&b| b == b'\n') else {
            bail!("{name}: not a demo (no track line)");
        };
        Ok(Self {
            data,
            at: newline + 1,
            name: name.to_string(),
            path: PathBuf::new(),
            paused: false,
            speed: 1.0,
            seek_to: None,
            angles: [[0.0; 3]; 2],
            timedemo: timedemo.then_some(TimeDemo { frames: 0, start: None }),
        })
    }

    /// The next message the server sent and its view angles; `None` at
    /// the end, or where the file is cut short or a length is too big.
    pub fn next(&mut self) -> Option<(Vec<u8>, [f32; 3])> {
        loop {
            let word = |at: usize| self.data.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
            let len = word(self.at)?;
            if len & CLIENT_TO_SERVER != 0 {
                // A message the client sent: its angles and bytes skipped.
                self.at += 4 + 12 + (len & !CLIENT_TO_SERVER) as usize;
                continue;
            }
            let len = len as usize;
            if len > MAX_MESSAGE {
                return None;
            }
            let angles = [0, 1, 2].map(|i| f32::from_bits(word(self.at + 4 + 4 * i).unwrap_or(0)));
            let message = self.data.get(self.at + 16..self.at + 16 + len)?.to_vec();
            self.at += 16 + len;
            return Some((message, angles));
        }
    }

    /// How much of a frame's time the clock moves on: 0 paused, else
    /// [`Self::speed`] (DarkPlaces' `clframetime *= slowmo`).
    pub fn time_scale(&self) -> f64 {
        if self.paused { 0.0 } else { f64::from(self.speed.max(0.0)) }
    }

    /// Whether to read the next message now: always before the sign-on
    /// ends (`signed_on` false) and during a seek, else once the clock
    /// `time` passed the newest server time `mtime` (`CL_ReadDemoMessage`).
    /// A seek ends when the clock passed its target.
    pub fn wants_message(&mut self, signed_on: bool, time: f64, mtime: f64) -> bool {
        if self.seek_to.is_some_and(|t| t < time) {
            self.seek_to = None;
        }
        !signed_on || self.seek_to.is_some() || time > mtime
    }

    /// The view angles at `frac` (0 the older message, 1 the newer), the
    /// shortest way round (`CL_LerpPoint`'s `mviewangles` blend).
    pub fn view_angles(&self, frac: f32) -> [f32; 3] {
        let [new, old] = self.angles;
        std::array::from_fn(|i| {
            let mut d = new[i] - old[i];
            if d > 180.0 {
                d -= 360.0;
            } else if d < -180.0 {
                d += 360.0;
            }
            old[i] + frac.clamp(0.0, 1.0) * d
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_player_goes_round_the_demos() {
        let list: Vec<(String, PathBuf)> = ["autodemos/a.dem", "demos/b.dem", "demos/c.dem", "demos/sub/d.dem"].iter().map(|n| (n.to_string(), PathBuf::from(n))).collect();
        assert_eq!(track(&list, "demos/b.dem", true).unwrap().0, "demos/c.dem");
        assert_eq!(track(&list, "demos/c.dem", true).unwrap().0, "demos/b.dem");
        assert_eq!(track(&list, "demos/b.dem", false).unwrap().0, "demos/c.dem");
        assert!(track(&list, "autodemos/a.dem", true).is_none());
        assert_eq!(title("demos/b.dem"), "b");
    }

    #[test]
    fn pause_speed_and_seek() {
        let mut p = Playback::from_bytes(b"-1\n".to_vec(), "x", false).unwrap();
        assert_eq!(p.time_scale(), 1.0);
        p.speed = 2.0;
        assert_eq!(p.time_scale(), 2.0);
        p.paused = true;
        assert_eq!(p.time_scale(), 0.0);
        // Before the sign-on: always; after it, once the clock passed the
        // newest server time.
        assert!(p.wants_message(false, 0.0, 5.0));
        assert!(!p.wants_message(true, 4.0, 5.0));
        assert!(p.wants_message(true, 5.5, 5.0));
        // A seek reads on until the clock passed its target, then ends.
        p.seek_to = Some(20.0);
        assert!(p.wants_message(true, 4.0, 5.0));
        assert!(p.wants_message(true, 19.9, 20.0));
        assert!(!p.wants_message(true, 20.05, 20.1));
        assert_eq!(p.seek_to, None);
    }

    #[test]
    fn a_recorded_demo_plays_back_its_messages() {
        let dir = std::env::temp_dir().join(format!("rexuiz-demo-{}", std::process::id()));
        let path = record_path(&dir, "test").unwrap();
        assert!(path.ends_with("demos/test.dem"));
        let mut r = Recorder::start(&path).unwrap();
        r.write(b"\x07abc", [10.0, 20.0, 0.0]).unwrap();
        r.write(b"xyz", [11.0, 21.0, 0.0]).unwrap();
        drop(r);
        let data = std::fs::read(&path).unwrap();
        assert!(data.starts_with(b"-1\n\x04\x00\x00\x00"));
        // A client message in between is skipped.
        let mut with_client = data[..3 + 4 + 12 + 4].to_vec();
        with_client.extend_from_slice(&(2u32 | CLIENT_TO_SERVER).to_le_bytes());
        with_client.extend_from_slice(&[0; 14]);
        with_client.extend_from_slice(&data[3 + 4 + 12 + 4..]);
        let mut p = Playback::from_bytes(with_client, "test", false).unwrap();
        assert_eq!(p.next(), Some((b"\x07abc".to_vec(), [10.0, 20.0, 0.0])));
        assert_eq!(p.next(), Some((b"xyz".to_vec(), [11.0, 21.0, 0.0])));
        // The closing `svc_disconnect`, then the end.
        assert_eq!(p.next().map(|m| m.0), Some(vec![SVC_DISCONNECT]));
        assert_eq!(p.next(), None);
        assert_eq!(list(std::slice::from_ref(&dir)), [("demos/test.dem".to_string(), path.clone())]);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(Playback::from_bytes(b"no track line at all, just bytes".to_vec(), "x", false).is_err());
    }

    #[test]
    fn demo_names_stay_in_the_data_folder() {
        let dir = Path::new("/data");
        assert_eq!(record_path(dir, "duel"), Some(PathBuf::from("/data/demos/duel.dem")));
        assert_eq!(record_path(dir, "autodemos/x.dem"), Some(PathBuf::from("/data/autodemos/x.dem")));
        for bad in ["", "../x", "/etc/x", "c:x"] {
            assert_eq!(record_path(dir, bad), None, "{bad}");
        }
        let auto = auto_path(dir, "autodemos/fixed", "maps/accident.bsp").unwrap();
        assert_eq!(auto, PathBuf::from("/data/autodemos/fixed_accident.dem"));
    }

    #[test]
    fn view_angles_turn_the_short_way() {
        let mut p = Playback::from_bytes(b"-1\n".to_vec(), "x", false).unwrap();
        p.angles = [[0.0, -170.0, 0.0], [10.0, 170.0, 0.0]];
        let a = p.view_angles(0.5);
        assert_eq!(a[0], 5.0);
        assert!((a[1] - 180.0).abs() < 1e-4, "{a:?}");
        assert!(TimeDemo { frames: 100, start: None }.report(2.0).starts_with("100 frames 2.0000000 seconds 50.0000000 fps"));
    }
}
