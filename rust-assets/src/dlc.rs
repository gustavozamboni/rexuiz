//! Downloading the DLC packages a server names, as Rexuiz's client does
//! (`common/dlc.qc`): the first repository whose `dlc_list.txt` answers is
//! used (`dlc_find_working_repo`), and each missing package is fetched
//! from it as `<repo>zzz-rexdlc_<name>.pk3` (`dlc_url`, `curl --pak`)
//! into the user directory's `dlcache`, where DarkPlacesRM keeps them.
//!
//! A download is kept only when it is a readable archive holding
//! `rexdlc_<name>.serverpackage` (what `dlc_ready` looks for); it is
//! written beside its final name first, then renamed. Names and URLs come
//! from the server: a name is a plain file name part, a repository an
//! `http` or `https` URL. Each request has [`TIMEOUT`], each package at
//! most [`MAX_SIZE`] bytes.
//!
//! The viewer fetches what the servers it joins need; the Rust server
//! fetches what its game code asks for (`curl --pak`, `uri_get`, [`get`]),
//! into its user game folder's `dlcache`.

use anyhow::{bail, Context, Result};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Rexuiz's base DLC (`DLC_BASE_LIST` of `menu-server/dlc.qh`): the
/// game's menu requires them at every launch, whatever the server, so a
/// server needs them only for itself (`dlc_require_server_only`) and does
/// not name them to its players. The player model (`player-rexus`) and the
/// other player models (`players_v3`) are among them.
pub const BASE: [&str; 16] = [
    "survival_pack", "survival_pack2", "survival_pack3", "spdemo_v6", "classiccampaign", "classiccampaign-p1", "classiccampaign-p2",
    "classiccampaign-p3", "rextutor", "shootingrange", "nexball_pack", "player-rexus", "players_v3", "chess", "map_pack", "rexsp_v2",
];

/// The base DLC a viewer downloads when it joins a game without them
/// (about 20 MB): the player models, without which the players are not
/// drawn. The others ([`BASE`]) are mounted when a `dlcache` has them.
pub const BASE_NEEDED: [&str; 2] = ["player-rexus", "players_v3"];

/// Longest a request may take, connection and body included.
pub const TIMEOUT: Duration = Duration::from_secs(120);
/// Largest package accepted, in bytes.
pub const MAX_SIZE: u64 = 1 << 30;

/// The player's download settings (`libcurl.c`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    /// `cl_curl_maxdownloads`: downloads at the same time (Rexuiz's 5;
    /// at least 1).
    pub parallel: usize,
    /// `cl_curl_maxspeed`: KiB a second for all of them together
    /// (Rexuiz's 10000; 0 or less: no limit).
    pub max_speed: f64,
}

impl Default for Limits {
    fn default() -> Self {
        Self { parallel: 5, max_speed: 10000.0 }
    }
}

impl Limits {
    /// `Curl_Run`'s speed: the player's limit, or a slower one a server
    /// asks for (`--maxspeed=`, KiB/s, 0 none) when lower, in bytes a
    /// second; `None` for no limit.
    pub fn bytes_per_second(&self, server: impl IntoIterator<Item = f64>) -> Option<f64> {
        let mut speed = self.max_speed;
        for s in server {
            if s > 0.0 && (s < speed || speed <= 0.0) {
                speed = s;
            }
        }
        (speed > 0.0).then_some(speed * 1024.0)
    }
}

/// A speed limit the downloads running together share: each read waits
/// until the bytes read so far fit the rate since the start.
#[derive(Debug)]
pub struct Throttle {
    rate: Option<f64>,
    state: std::sync::Mutex<(std::time::Instant, u64)>,
}

impl Throttle {
    /// At most `rate` bytes a second, or no limit.
    pub fn new(rate: Option<f64>) -> Self {
        Self { rate, state: std::sync::Mutex::new((std::time::Instant::now(), 0)) }
    }

    /// How long to wait after `bytes` more were read, `elapsed` seconds
    /// after the start with `total` before.
    fn wait(rate: f64, total: u64, elapsed: f64) -> f64 {
        (total as f64 / rate - elapsed).max(0.0)
    }

    /// Count `bytes` read, and sleep if they come too fast.
    pub fn take(&self, bytes: usize) {
        let Some(rate) = self.rate else { return };
        let wait = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.1 += bytes as u64;
            Self::wait(rate, state.1, state.0.elapsed().as_secs_f64())
        };
        if wait > 0.0 {
            std::thread::sleep(Duration::from_secs_f64(wait));
        }
    }
}

/// Read a body of at most [`MAX_SIZE`] bytes through `throttle`.
fn read_body(mut reader: impl Read, throttle: &Throttle, url: &str) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    let mut chunk = vec![0u8; 16 * 1024];
    loop {
        let n = reader.read(&mut chunk).with_context(|| url.to_string())?;
        if n == 0 {
            return Ok(body);
        }
        body.extend_from_slice(&chunk[..n]);
        if body.len() as u64 > MAX_SIZE {
            bail!("{url}: larger than {MAX_SIZE} bytes");
        }
        throttle.take(n);
    }
}

/// Run `work` on each of `items`, `parallel` at a time at most, and
/// return the results in the items' order.
pub fn parallel<T: Send, R: Send>(items: Vec<T>, parallel: usize, work: impl Fn(T) -> R + Sync) -> Vec<R> {
    let count = items.len();
    let queue = std::sync::Mutex::new(items.into_iter().enumerate().collect::<std::collections::VecDeque<_>>());
    let results = std::sync::Mutex::new((0..count).map(|_| None).collect::<Vec<Option<R>>>());
    std::thread::scope(|scope| {
        for _ in 0..parallel.clamp(1, count.max(1)) {
            scope.spawn(|| {
                loop {
                    let Some((i, item)) = queue.lock().unwrap_or_else(|e| e.into_inner()).pop_front() else { break };
                    let r = work(item);
                    results.lock().unwrap_or_else(|e| e.into_inner())[i] = Some(r);
                }
            });
        }
    });
    results.into_inner().unwrap_or_else(|e| e.into_inner()).into_iter().map(|r| r.expect("every item ran")).collect()
}

/// `dlc_pk3_name`.
pub fn pk3_name(name: &str) -> String {
    format!("zzz-rexdlc_{name}.pk3")
}

/// `dlc_serverpackage_name`: the file inside a package that marks it
/// loaded.
pub fn marker(name: &str) -> String {
    format!("rexdlc_{name}.serverpackage")
}

/// Whether a server's package name can be used in a file name: letters,
/// digits, `-`, `_` and `.`, not starting with a dot.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Whether a server's repository is an `http` or `https` URL.
pub fn valid_repo(repo: &str) -> bool {
    let lower = repo.to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://")) && !repo.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// The user directory's `dlcache` (`~/.rexuiz/data/dlcache`), where
/// downloads go; `None` without a home directory.
pub fn cache_dir() -> Option<PathBuf> {
    Some(crate::home_dir()?.join(".rexuiz/data/dlcache"))
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(TIMEOUT)).build().into()
}

/// `dlc_find_working_repo`: the first of `repos` whose `dlc_list.txt`
/// answers with success.
pub fn find_repo(repos: &[String]) -> Option<String> {
    let agent = agent();
    repos.iter().filter(|r| valid_repo(r)).find_map(|repo| {
        let url = format!("{repo}dlc_list.txt");
        match agent.get(&url).call() {
            Ok(r) if r.status().is_success() => Some(repo.clone()),
            Ok(r) => {
                eprintln!("DLC repository failed: {repo} {}", r.status());
                None
            }
            Err(e) => {
                eprintln!("DLC repository failed: {repo} {e}");
                None
            }
        }
    })
}

/// `uri_get`'s request (`VM_uri_get`): a GET of `url`, answered as the
/// engine's callback gets it: the status (0 for success, the HTTP status
/// of an error answer, -1 for a failure such as no connection or an
/// address that is not `http(s)`) and the first `keep` bytes of the body
/// (the engine keeps `MAX_INPUTLINE` - 1, 16383). Blocks until the
/// answer or [`TIMEOUT`]: call it from a thread of its own.
pub fn get(url: &str, keep: usize) -> (i32, Vec<u8>) {
    if !valid_repo(url) {
        return (-1, Vec::new());
    }
    answer(agent().get(url).call(), keep)
}

/// `uri_post`'s request: a POST of `data` as `content_type` to `url`,
/// answered as [`get`].
pub fn post(url: &str, content_type: &str, data: &[u8], keep: usize) -> (i32, Vec<u8>) {
    if !valid_repo(url) || content_type.chars().any(char::is_control) {
        return (-1, Vec::new());
    }
    answer(agent().post(url).header("Content-Type", content_type).send(data), keep)
}

/// A request's answer as `uri_get`'s callback gets it ([`get`]).
fn answer(result: Result<ureq::http::Response<ureq::Body>, ureq::Error>, keep: usize) -> (i32, Vec<u8>) {
    let mut body = Vec::new();
    match result {
        Ok(response) => {
            let read = response.into_body().into_reader().take(keep as u64).read_to_end(&mut body);
            (if read.is_ok() { 0 } else { -1 }, body)
        }
        Err(ureq::Error::StatusCode(code)) => (i32::from(code), body),
        Err(_) => (-1, body),
    }
}

/// Fetch package `name` from `repo` into `dir`, check it, and return
/// where it now is.
pub fn fetch(repo: &str, name: &str, dir: &Path, throttle: &Throttle) -> Result<PathBuf> {
    if !valid_name(name) {
        bail!("{name:?} is not a package name");
    }
    if !valid_repo(repo) {
        bail!("{repo:?} is not an http(s) repository");
    }
    let file = pk3_name(name);
    let url = format!("{repo}{file}");
    let response = agent().get(&url).call().with_context(|| url.clone())?;
    let body = read_body(response.into_body().into_reader(), throttle, &url)?;
    std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let part = dir.join(format!("{file}.part"));
    std::fs::write(&part, &body).with_context(|| format!("cannot write {}", part.display()))?;
    if let Err(e) = check(&part, name) {
        let _ = std::fs::remove_file(&part);
        return Err(e.context(url));
    }
    let path = dir.join(&file);
    std::fs::rename(&part, &path).with_context(|| format!("cannot rename {}", part.display()))?;
    Ok(path)
}

/// Whether `name` can be a downloaded package's file name: a `.pk3`
/// without a folder, `..` or a control character.
pub fn valid_pak_name(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".pk3")
        && name.len() > 4
        && !name.contains(['/', '\\'])
        && !name.contains("..")
        && !name.starts_with('.')
        && !name.chars().any(char::is_control)
}

/// Fetch a server's map package (`curl --pak`) from `url` into `dir` as
/// `name`, check that it holds `files`, and return where it now is.
pub fn fetch_pak(url: &str, name: &str, files: &[String], dir: &Path, throttle: &Throttle) -> Result<PathBuf> {
    if !valid_pak_name(name) {
        bail!("{name:?} is not a package name");
    }
    if !valid_repo(url) {
        bail!("{url:?} is not an http(s) address");
    }
    let response = agent().get(url).call().with_context(|| url.to_string())?;
    let body = read_body(response.into_body().into_reader(), throttle, url)?;
    std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let part = dir.join(format!("{name}.part"));
    std::fs::write(&part, &body).with_context(|| format!("cannot write {}", part.display()))?;
    let mut vfs = crate::Vfs::new();
    let holds = vfs.mount_pk3(&part).is_ok() && files.iter().all(|f| vfs.exists(f));
    if !holds {
        let _ = std::fs::remove_file(&part);
        bail!("{url}: not a package holding {}", files.join(", "));
    }
    let path = dir.join(name);
    std::fs::rename(&part, &path).with_context(|| format!("cannot rename {}", part.display()))?;
    Ok(path)
}

/// Whether `path` is an archive holding package `name`'s marker.
pub fn check(path: &Path, name: &str) -> Result<()> {
    let mut vfs = crate::Vfs::new();
    vfs.mount_pk3(path).context("not a readable package")?;
    if !vfs.exists(&marker(name)) {
        bail!("the package has no {}", marker(name));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_repositories_and_packages_are_checked() {
        assert_eq!((pk3_name("player-rexus"), marker("player-rexus")), ("zzz-rexdlc_player-rexus.pk3".into(), "rexdlc_player-rexus.serverpackage".into()));
        assert!(valid_name("player-rexus") && valid_name("axe_v2"));
        for bad in ["", ".hidden", "../x", "a/b", "a b", "a\\b"] {
            assert!(!valid_name(bad), "{bad}");
        }
        assert!(valid_repo("https://kasymovga.github.io/rexdlc-web/") && valid_repo("http://rexuiz.com/maps/rexdlc/"));
        for bad in ["ftp://x/", "file:///etc/", "/local/", "https://a b/"] {
            assert!(!valid_repo(bad), "{bad}");
        }
        // A package is kept only with its marker.
        let dir = std::env::temp_dir().join(format!("rexuiz-dlc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let write = |file: &str, entry: &str| {
            let path = dir.join(file);
            let mut zip = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
            zip.start_file(entry, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut zip, b"x").unwrap();
            zip.finish().unwrap();
            path
        };
        assert!(check(&write("good.pk3", "rexdlc_good.serverpackage"), "good").is_ok());
        assert!(check(&write("bad.pk3", "models/x.md3"), "bad").is_err());
        std::fs::write(dir.join("junk.pk3"), b"<html>not found</html>").unwrap();
        assert!(check(&dir.join("junk.pk3"), "junk").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// One request on a loopback server: what it received, and its
    /// answer to `get` or `post`.
    fn one_request(status: &str, body: &str, ask: impl FnOnce(&str) -> (i32, Vec<u8>)) -> (String, (i32, Vec<u8>)) {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/x?q=1", listener.local_addr().unwrap());
        let (status, body) = (status.to_string(), body.to_string());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_millis(500))).unwrap();
            let mut got = Vec::new();
            let mut chunk = [0u8; 4096];
            // Headers, then a body as long as its Content-Length.
            while let Ok(n) = stream.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                got.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&got).to_ascii_lowercase();
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text.lines().find_map(|l| l.strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                    if got.len() >= end + 4 + length {
                        break;
                    }
                }
            }
            write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            String::from_utf8_lossy(&got).into_owned()
        });
        let answer = ask(&url);
        (server.join().unwrap(), answer)
    }

    /// `uri_get`'s answers: the body (cut to what is kept) and 0, an
    /// error's HTTP status; `uri_post` sends its type and data.
    #[test]
    fn web_requests_answer_as_the_engine_callback() {
        let (asked, answer) = one_request("200 OK", "hello there", |url| get(url, 5));
        assert!(asked.starts_with("GET /x?q=1 HTTP/1.1"), "{asked}");
        assert_eq!(answer, (0, b"hello".to_vec()));
        let (_, answer) = one_request("404 Not Found", "", |url| get(url, 100));
        assert_eq!(answer.0, 404);
        let (asked, answer) = one_request("200 OK", "ok", |url| post(url, "application/json", b"{\"a\":1}", 100));
        assert!(asked.starts_with("POST /x?q=1 HTTP/1.1"), "{asked}");
        assert!(asked.to_ascii_lowercase().contains("content-type: application/json") && asked.ends_with("{\"a\":1}"), "{asked}");
        assert_eq!(answer, (0, b"ok".to_vec()));
        assert_eq!(get("file:///etc/passwd", 10).0, -1);
        // Nothing listening: a failure.
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert_eq!(get(&format!("http://127.0.0.1:{port}/"), 10).0, -1);
    }

    #[test]
    fn downloads_share_the_slowest_speed_and_run_a_few_at_a_time() {
        let limits = Limits::default();
        assert_eq!(limits.bytes_per_second([]), Some(10000.0 * 1024.0));
        assert_eq!(limits.bytes_per_second([500.0, 0.0]), Some(500.0 * 1024.0));
        assert_eq!(Limits { max_speed: 0.0, ..limits }.bytes_per_second([0.0]), None);
        assert_eq!(Limits { max_speed: 0.0, ..limits }.bytes_per_second([300.0]), Some(300.0 * 1024.0));
        // 2048 bytes at 1024 a second, 0.5 s in: 1.5 s more.
        assert_eq!(Throttle::wait(1024.0, 2048, 0.5), 1.5);
        assert_eq!(Throttle::wait(1024.0, 100, 0.5), 0.0);
        let running = std::sync::atomic::AtomicUsize::new(0);
        let most = std::sync::atomic::AtomicUsize::new(0);
        let out = parallel((0..10).collect(), 3, |i: i32| {
            use std::sync::atomic::Ordering::SeqCst;
            let now = running.fetch_add(1, SeqCst) + 1;
            most.fetch_max(now, SeqCst);
            std::thread::sleep(Duration::from_millis(20));
            running.fetch_sub(1, SeqCst);
            i * 2
        });
        assert_eq!(out, (0..10).map(|i| i * 2).collect::<Vec<_>>());
        assert!(most.into_inner() <= 3);
    }

    /// Fetches a real package from Rexuiz's first repository: run by hand
    /// (`cargo test -- --ignored dlc`), it needs the network.
    #[test]
    #[ignore]
    fn a_real_package_downloads() {
        let repos = vec!["https://kasymovga.github.io/rexdlc-web/".to_string()];
        let repo = find_repo(&repos).expect("no repository answered");
        let dir = std::env::temp_dir().join(format!("rexuiz-dlc-net-{}", std::process::id()));
        let path = fetch(&repo, "axe_v2", &dir, &Throttle::new(None)).unwrap();
        assert!(path.is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
