//! The engine's web requests (`libcurl.c`): `uri_get` and `curl --pak`
//! downloads, each on a thread of its own, their results taken back by
//! the server's frame ([`Web::finished`]) so the program and the file
//! system only change between runs, as the engine's `Curl_Run`.
//!
//! The requests themselves are the viewer's ([`rexuiz_assets::dlc`]):
//! only `http` and `https` addresses, [`dlc::TIMEOUT`] each, packs at
//! most [`dlc::MAX_SIZE`] bytes and kept only when they can be read.

use rexuiz_assets::dlc;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

/// What `uri_get` keeps of an answer: `MAX_INPUTLINE` - 1 bytes.
pub const URI_KEEP: usize = 16383;

/// A request that ended.
#[derive(Debug)]
pub enum Done {
    /// `uri_get`'s answer, for `URI_Get_Callback(id, status, data)`:
    /// `status` 0 for success, an HTTP status or -1 (`CURLCBSTATUS_*`).
    /// `program` is the program load that asked: a later map's program
    /// does not get it (the engine compares `prog->starttime`).
    Uri { id: f32, status: i32, data: Vec<u8>, program: u64 },
    /// A `curl --pak` download: the pack's file name and where it now is,
    /// or why it failed.
    Pak { name: String, result: Result<PathBuf, String> },
}

/// The requests running.
#[derive(Debug)]
pub struct Web {
    sender: Sender<Done>,
    receiver: Receiver<Done>,
    /// Packs being downloaded, by file name: a second `curl` for one
    /// waits for the first (`Curl_Begin`'s existing download).
    packs: HashSet<String>,
    /// Start nothing: each request is taken as started and never ends.
    /// For tests, which call the game's functions with any address.
    pub offline: bool,
}

impl Default for Web {
    fn default() -> Self {
        let (sender, receiver) = channel();
        Self { sender, receiver, packs: HashSet::new(), offline: false }
    }
}

impl Web {
    /// `uri_get(url, id)`: start a GET, or with `post` (content type and
    /// data) a POST; false (nothing started) when the address is not
    /// `http(s)`.
    pub fn uri_get(&self, url: &str, id: f32, program: u64, post: Option<(String, Vec<u8>)>) -> bool {
        if !dlc::valid_repo(url) {
            return false;
        }
        if self.offline {
            return true;
        }
        let (url, sender) = (url.to_string(), self.sender.clone());
        std::thread::spawn(move || {
            let (status, data) = match post {
                Some((kind, body)) => dlc::post(&url, &kind, &body, URI_KEEP),
                None => dlc::get(&url, URI_KEEP),
            };
            let _ = sender.send(Done::Uri { id, status, data, program });
        });
        true
    }

    /// `curl --pak URL`: download the pack `name` from `url` into `dir`
    /// (the user game folder's `dlcache`). False when it is already
    /// coming, or the address or name cannot be used.
    pub fn pak(&mut self, url: &str, name: &str, dir: &Path) -> bool {
        if !dlc::valid_repo(url) || !dlc::valid_pak_name(name) || !self.packs.insert(name.to_string()) {
            return false;
        }
        if self.offline {
            return true;
        }
        let (url, name, dir, sender) = (url.to_string(), name.to_string(), dir.to_path_buf(), self.sender.clone());
        std::thread::spawn(move || {
            let throttle = dlc::Throttle::new(None);
            let result = dlc::fetch_pak(&url, &name, &[], &dir, &throttle).map_err(|e| format!("{e:#}"));
            let _ = sender.send(Done::Pak { name, result });
        });
        true
    }

    /// Whether pack `name` is being downloaded.
    pub fn downloading(&self, name: &str) -> bool {
        self.packs.contains(name)
    }

    /// The requests that ended since the last call.
    pub fn finished(&mut self) -> Vec<Done> {
        let done: Vec<Done> = self.receiver.try_iter().collect();
        for d in &done {
            if let Done::Pak { name, .. } = d {
                self.packs.remove(name);
            }
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Addresses that are not `http(s)` start nothing; a pack asked twice
    /// is downloaded once.
    #[test]
    fn only_web_addresses_start_and_packs_come_once() {
        let mut web = Web::default();
        assert!(!web.uri_get("file:///etc/passwd", 1.0, 0, None));
        assert!(!web.pak("ftp://host/x.pk3", "x.pk3", Path::new("/nonexistent")));
        assert!(!web.pak("https://host/../x", "../x", Path::new("/nonexistent")));
        // An address nothing answers (a reserved name): it fails, once.
        assert!(web.pak("http://rexuiz.invalid/zzz-rexdlc_x.pk3", "zzz-rexdlc_x.pk3", Path::new("/nonexistent")));
        assert!(!web.pak("http://rexuiz.invalid/zzz-rexdlc_x.pk3", "zzz-rexdlc_x.pk3", Path::new("/nonexistent")));
        assert!(web.downloading("zzz-rexdlc_x.pk3"));
        let mut done = Vec::new();
        for _ in 0..600 {
            done.extend(web.finished());
            if !done.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(matches!(&done[..], [Done::Pak { name, result: Err(_) }] if name == "zzz-rexdlc_x.pk3"), "{done:?}");
        assert!(!web.downloading("zzz-rexdlc_x.pk3"));
    }
}
