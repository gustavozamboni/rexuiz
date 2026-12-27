//! The viewer's own updates, from the GitHub releases of
//! `gustavozamboni/rexuiz` (`tools/release-viewer.sh` publishes them).
//!
//! A release holds each platform's files ([`asset`] names the one an
//! installed viewer takes) and `rexuiz-viewer-version.txt`:
//!
//! ```text
//! build 412
//! rexuiz-viewer-linux-x86_64 <SHA-256, hexadecimal>
//! rexuiz-viewer.apk <SHA-256, hexadecimal>
//! rexuiz-viewer-windows-x86_64.exe <SHA-256, hexadecimal>
//! ...
//! ```
//!
//! `rust-viewer/release.sh` publishes the Linux x86_64 binary and the APK
//! (signed with the publisher's key); the `Viewer packages` workflow then
//! adds the other platforms' files and their lines, and only then marks
//! the release latest: until it has, the viewers keep reading the
//! previous release, which lists their file.
//!
//! GitHub serves the newest release's files at a fixed address
//! (`releases/latest/download/NAME`), so at launch the viewer reads that
//! file over https, and when its build number is above its own
//! ([`BUILD`]) the main menu offers the update. Taking it downloads this
//! platform's file, which must match its SHA-256, then:
//!
//! - Linux and macOS: the new binary replaces the running one (written
//!   next to it, then renamed over it; an AppImage replaces its
//!   `.AppImage` file) and the viewer starts again with the same
//!   arguments; inside `Rexuiz viewer.app` the bundle is signed again
//!   (`resign_app`); a `.deb` install installs the new `.deb` instead;
//! - Windows: the running `.exe` is renamed aside (`.old`, removed at the
//!   next start), the new one takes its name and starts with the same
//!   arguments, and this one ends;
//! - Android: `org.rexuiz.viewer.Updater` (`rust-android/java`) hands the
//!   APK to the system's package installer, which asks the player.
//!
//! The build number is the branch's commit count, set at build time in
//! `REXUIZ_BUILD` (the release script and `rust-android/build-apk.sh` do,
//! with the day in `REXUIZ_BUILD_DATE`, shown in the main menu;
//! the APK's `versionCode` is the same number). A build without it, a
//! development one, never checks. `viewer_update_check 0` turns the check
//! off. A viewer installed from the `.deb` (under `/usr`) takes the
//! new `.deb` into `~/.rexuiz/update` and installs it with
//! `pkexec apt-get install`: the system asks for the administrator's
//! password, then the viewer starts again.

use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// This build's number, `REXUIZ_BUILD` at build time; `None` for a
/// development build.
pub const BUILD: Option<&str> = option_env!("REXUIZ_BUILD");

/// The day this build was released (`REXUIZ_BUILD_DATE`, `YYYY-MM-DD`
/// in UTC, set by the same scripts); `None` without it.
pub const BUILD_DATE: Option<&str> = option_env!("REXUIZ_BUILD_DATE");

/// The main menu's line for this build: its number and release day, or
/// a development build.
pub fn build_line() -> String {
    match (build(), BUILD_DATE.map(str::trim).filter(|d| !d.is_empty())) {
        (Some(n), Some(date)) => crate::i18n::trf("Build {}, released {}", &[&n, &date]),
        (Some(n), None) => crate::i18n::trf("Build {}", &[&n]),
        (None, _) => crate::i18n::tr("Development build").to_string(),
    }
}

/// [`BUILD`] as a number.
pub fn build() -> Option<u32> {
    BUILD.and_then(|b| b.trim().parse().ok())
}

/// Where the newest release's files are: the default of
/// `viewer_update_url`, which trials point at a local server.
pub const LATEST: &str = "https://github.com/gustavozamboni/rexuiz/releases/latest/download/";

/// The release's description of itself.
pub const VERSION_FILE: &str = "rexuiz-viewer-version.txt";

/// This platform's file in a release, `None` where there is none or
/// where the viewer does not update itself ([`asset_for`] of this
/// system, the running AppImage and the binary's place).
pub fn asset() -> Option<&'static str> {
    asset_for(std::env::consts::OS, std::env::consts::ARCH, std::env::var_os("APPIMAGE").is_some(), packaged())
}

/// Whether this viewer was installed from the `.deb`: it runs from
/// `/usr` (and not from an AppImage).
fn packaged() -> bool {
    std::env::var_os("APPIMAGE").is_none() && std::env::current_exe().is_ok_and(|e| e.starts_with("/usr"))
}

/// The release file of a viewer for system `os` and processor `arch`
/// (`std::env::consts`), run from an AppImage or not, installed from the
/// `.deb` or not (then the new `.deb`).
pub fn asset_for(os: &str, arch: &str, appimage: bool, packaged: bool) -> Option<&'static str> {
    Some(match (os, arch, appimage) {
        ("linux", "x86_64", _) if packaged => "rexuiz-viewer-linux-x86_64.deb",
        ("linux", "aarch64", _) if packaged => "rexuiz-viewer-linux-aarch64.deb",
        (_, _, _) if packaged => return None,
        ("android", _, _) => "rexuiz-viewer.apk",
        ("linux", "x86_64", false) => "rexuiz-viewer-linux-x86_64",
        ("linux", "aarch64", false) => "rexuiz-viewer-linux-aarch64",
        ("linux", "x86_64", true) => "rexuiz-viewer-linux-x86_64.AppImage",
        ("linux", "aarch64", true) => "rexuiz-viewer-linux-aarch64.AppImage",
        ("windows", "x86_64", _) => "rexuiz-viewer-windows-x86_64.exe",
        ("windows", "aarch64", _) => "rexuiz-viewer-windows-aarch64.exe",
        // One binary for both processors, inside the `.app`.
        ("macos", "x86_64" | "aarch64", _) => "rexuiz-viewer-macos-universal",
        _ => return None,
    })
}

/// The file the update replaces: the running AppImage (`APPIMAGE`; the
/// binary itself is inside it, read only), else the running binary.
fn installed_file() -> Result<PathBuf> {
    match std::env::var_os("APPIMAGE").filter(|a| !a.is_empty()) {
        Some(a) => Ok(PathBuf::from(a)),
        None => std::env::current_exe().context("cannot find the running binary"),
    }
}

/// Remove what an update on Windows left: the previous `.exe`, renamed
/// aside while it ran. Nothing elsewhere.
pub fn clean_up() {
    #[cfg(windows)]
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(exe.with_extension("exe.old"));
    }
}

/// The largest version file and binary taken (bytes).
const MAX_VERSION_FILE: u64 = 64 * 1024;
const MAX_BINARY: u64 = 512 * 1024 * 1024;

/// What `rexuiz-viewer-version.txt` says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub build: u32,
    /// Each file's name and SHA-256 (32 bytes).
    pub files: Vec<(String, [u8; 32])>,
}

impl Release {
    /// The SHA-256 of file `name`.
    pub fn sha256(&self, name: &str) -> Option<[u8; 32]> {
        self.files.iter().find(|(n, _)| n == name).map(|(_, h)| *h)
    }
}

/// Read a version file: `build N` once, then `NAME SHA256` lines; blank
/// lines and `#` comments are skipped, a line of another form is an error.
pub fn parse_release(text: &str) -> Result<Release> {
    let mut build = None;
    let mut files = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let mut words = line.split_whitespace();
        let (Some(first), Some(second), None) = (words.next(), words.next(), words.next()) else {
            bail!("unexpected line {line:?}");
        };
        if first == "build" {
            build = Some(second.parse().with_context(|| format!("build number {second:?}"))?);
        } else {
            ensure!(second.len() == 64, "{first}: the SHA-256 is not 64 digits");
            let mut hash = [0u8; 32];
            for (i, byte) in hash.iter_mut().enumerate() {
                *byte = u8::from_str_radix(&second[2 * i..2 * i + 2], 16).with_context(|| format!("{first}: the SHA-256 is not hexadecimal"))?;
            }
            files.push((first.to_string(), hash));
        }
    }
    Ok(Release { build: build.context("no build number")?, files })
}

/// Where the check and the download are, for the menus.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum State {
    /// Not checked: a development build, another system, or the check is
    /// off.
    #[default]
    Off,
    Checking,
    /// This build is the newest (or newer).
    Latest,
    /// A newer build is there: its description, and why the last try to
    /// take it failed (offered again).
    Available(Release, Option<String>),
    /// Downloading it: bytes done, and in all when known.
    Downloading(u64, Option<u64>),
    /// Handed to Android's installer, which asks the player.
    Installing,
    Failed(String),
}

pub type Progress = Arc<Mutex<State>>;

fn set(progress: &Progress, state: State) {
    if let Ok(mut s) = progress.lock() {
        *s = state;
    }
}

fn agent(timeout: u64) -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(timeout))).user_agent("rexuiz-viewer").build().into()
}

/// Whether `latest` is newer than `own` (a release with the same or a
/// lower number is not offered: a local build ahead of the releases keeps
/// itself).
pub fn is_newer(latest: u32, own: u32) -> bool {
    latest > own
}

/// Ask for the newest release in a thread, when this build has a number
/// and this system a release file; the state is [`State::Off`] otherwise.
/// `base` is where the release's files are (`viewer_update_url`).
pub fn check(base: String) -> Progress {
    let progress = Progress::default();
    let (Some(own), Some(_)) = (build(), asset()) else { return progress };
    set(&progress, State::Checking);
    let shared = progress.clone();
    std::thread::spawn(move || {
        let state = match fetch_release(&base) {
            // Offered once this system's file is in it: the packages
            // (.deb, AppImage, Windows, macOS) come minutes after the
            // release, from the packaging workflow.
            Ok(release) if is_newer(release.build, own) && asset().is_some_and(|a| release.sha256(a).is_some()) => {
                println!("update: build {} is available (this is {own})", release.build);
                State::Available(release, None)
            }
            Ok(_) => State::Latest,
            Err(e) => {
                eprintln!("update check: {e:#}");
                State::Failed(format!("{e:#}"))
            }
        };
        set(&shared, state);
    });
    progress
}

fn fetch_release(base: &str) -> Result<Release> {
    let url = format!("{base}{VERSION_FILE}");
    let response = agent(20).get(&url).call().with_context(|| url.clone())?;
    let mut text = String::new();
    response.into_body().into_reader().take(MAX_VERSION_FILE).read_to_string(&mut text).with_context(|| url.clone())?;
    parse_release(&text).with_context(|| url.clone())
}

/// Download `release`'s file for this system into `dir`, check it, then
/// install it ([`install`]), in a thread; `progress` follows.
pub fn start(base: String, release: Release, dir: PathBuf, progress: Progress) {
    #[cfg(target_os = "macos")]
    if let Ok(mut b) = UPDATE_BUILD.lock() {
        *b = release.build.to_string();
    }
    std::thread::spawn(move || {
        let result = asset().context("no release file for this system").and_then(|name| download(&base, name, &release, &dir, &progress)).and_then(|path| install(&path));
        match result {
            Ok(()) => set(&progress, State::Installing),
            // Offered again with the reason (Android's "Install unknown
            // apps" not allowed yet, the network...).
            Err(e) => {
                eprintln!("update: {e:#}");
                set(&progress, State::Available(release, Some(format!("{e:#}"))));
            }
        }
    });
}

/// Download file `name` of `release` from `base` into `dir` (as
/// `NAME.update`), and check its SHA-256.
fn download(base: &str, name: &str, release: &Release, dir: &Path, progress: &Progress) -> Result<PathBuf> {
    let expected = release.sha256(name).with_context(|| format!("the release has no {name}"))?;
    let url = format!("{base}{name}");
    set(progress, State::Downloading(0, None));
    let response = agent(600).get(&url).call().with_context(|| url.clone())?;
    let total = response.headers().get("content-length").and_then(|v| v.to_str().ok()?.parse().ok());
    let mut reader = response.into_body().into_reader().take(MAX_BINARY + 1);
    let mut body = Vec::new();
    let mut chunk = vec![0u8; 256 * 1024];
    loop {
        let n = reader.read(&mut chunk).with_context(|| url.clone())?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
        set(progress, State::Downloading(body.len() as u64, total));
    }
    ensure!(body.len() as u64 <= MAX_BINARY, "{url}: larger than {MAX_BINARY} bytes");
    // A file another build than the version file names (a release being
    // uploaded), or a broken download, is refused.
    ensure!(<[u8; 32]>::from(Sha256::digest(&body)) == expected, "{name}: the download does not match the release's SHA-256");
    std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    // Another name than the running binary's: writing over a running
    // program fails.
    let path = dir.join(format!("{name}.update"));
    std::fs::write(&path, &body).with_context(|| format!("cannot write {}", path.display()))?;
    Ok(path)
}

/// The folder updates download to: next to the file replaced (the
/// rename over it must stay on one file system), the user folder's
/// `.rexuiz/update` on Android.
pub fn download_dir() -> Option<PathBuf> {
    // The binary's folder of a `.deb` install, /usr/bin, is the system's.
    if cfg!(target_os = "android") || packaged() {
        Some(rexuiz_assets::home_dir()?.join(".rexuiz/update"))
    } else {
        installed_file().ok()?.parent().map(Path::to_path_buf)
    }
}

/// Put the downloaded file `path` in place. Linux: made executable and
/// renamed over the running binary, then the viewer runs it with the same
/// arguments (this call returns only on an error); a `.deb` install
/// installs the new `.deb` instead ([`install_deb`]). Android: the APK goes
/// to the package installer, which asks the player and then replaces the
/// app (it closes this one).
fn install(path: &Path) -> Result<()> {
    #[cfg(target_os = "android")]
    {
        crate::joycon::android::install_update(path)
    }
    #[cfg(all(unix, not(target_os = "android")))]
    {
        use std::os::unix::process::CommandExt;
        let exe = installed_file()?;
        if packaged() {
            install_deb(path)?;
        } else {
            replace(path, &exe)?;
            #[cfg(target_os = "macos")]
            resign_app(&exe, &UPDATE_BUILD.lock().map(|b| b.clone()).unwrap_or_default());
        }
        println!("update: replaced {}, starting it again", exe.display());
        let error = std::process::Command::new(&exe).args(std::env::args_os().skip(1)).exec();
        Err(error).with_context(|| format!("cannot start {}", exe.display()))
    }
    #[cfg(windows)]
    {
        // A running .exe cannot be written over or removed, but it can
        // be renamed: aside, then the new one takes its name.
        let exe = installed_file()?;
        let old = exe.with_extension("exe.old");
        let _ = std::fs::remove_file(&old);
        std::fs::rename(&exe, &old).with_context(|| format!("cannot move {} aside", exe.display()))?;
        if let Err(e) = std::fs::rename(path, &exe) {
            let _ = std::fs::rename(&old, &exe);
            return Err(e).with_context(|| format!("cannot replace {}", exe.display()));
        }
        println!("update: replaced {}, starting it again", exe.display());
        std::process::Command::new(&exe).args(std::env::args_os().skip(1)).spawn().with_context(|| format!("cannot start {}", exe.display()))?;
        std::process::exit(0);
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        bail!("updates are not offered on this system")
    }
}

/// Install the `.deb` at `path` as the administrator: `pkexec` asks for
/// the password in a window of the desktop, then `apt-get` installs it
/// (a local file, given by its full path). The file is removed after.
/// An error when the password is refused or the install fails.
#[cfg(all(unix, not(target_os = "android")))]
fn install_deb(path: &Path) -> Result<()> {
    // apt takes a local package only by a name ending in .deb.
    let deb = path.with_extension("");
    std::fs::rename(path, &deb).with_context(|| format!("cannot rename {}", path.display()))?;
    let status = std::process::Command::new("pkexec")
        .args(["apt-get", "install", "-y", "--allow-downgrades"])
        .arg(&deb)
        .status()
        .context("cannot run pkexec to install the .deb")?;
    let _ = std::fs::remove_file(&deb);
    ensure!(status.success(), "the .deb was not installed ({status})");
    Ok(())
}

/// The build being installed, set by [`start`], for [`resign_app`].
#[cfg(target_os = "macos")]
static UPDATE_BUILD: Mutex<String> = Mutex::new(String::new());

/// After the binary inside `Rexuiz viewer.app` was replaced: set the
/// bundle's version to `build` and sign the bundle again (ad hoc, as
/// `packaging/macos.sh` does), else its signature still describes the old
/// binary and macOS may call the app damaged. A binary run outside an
/// `.app` is left alone; a failure is only logged (the new binary runs).
#[cfg(target_os = "macos")]
fn resign_app(exe: &Path, build: &str) {
    let Some(app) = exe.ancestors().find(|p| p.extension().is_some_and(|e| e == "app")) else { return };
    let plist = app.join("Contents/Info.plist");
    if !build.is_empty() {
        for (key, value) in [("CFBundleVersion", build.to_string()), ("CFBundleShortVersionString", format!("0.{build}"))] {
            let _ = std::process::Command::new("plutil").args(["-replace", key, "-string", &value]).arg(&plist).status();
        }
    }
    match std::process::Command::new("codesign").args(["--force", "--deep", "--sign", "-"]).arg(app).status() {
        Ok(s) if s.success() => println!("update: signed {} again", app.display()),
        Ok(s) => eprintln!("update: codesign of {} failed ({s})", app.display()),
        Err(e) => eprintln!("update: cannot run codesign: {e}"),
    }
}

/// Make `new` executable and rename it over `exe`: a running binary can
/// be replaced so (its process keeps the old file), not written over.
#[cfg(all(unix, not(target_os = "android")))]
fn replace(new: &Path, exe: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(new, std::fs::Permissions::from_mode(0o755)).with_context(|| format!("cannot make {} executable", new.display()))?;
    std::fs::rename(new, exe).with_context(|| format!("cannot replace {}", exe.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_platform_takes_its_own_file() {
        assert_eq!(asset_for("linux", "x86_64", false, false), Some("rexuiz-viewer-linux-x86_64"));
        assert_eq!(asset_for("linux", "aarch64", true, false), Some("rexuiz-viewer-linux-aarch64.AppImage"));
        assert_eq!(asset_for("windows", "x86_64", false, false), Some("rexuiz-viewer-windows-x86_64.exe"));
        assert_eq!(asset_for("windows", "aarch64", false, false), Some("rexuiz-viewer-windows-aarch64.exe"));
        assert_eq!(asset_for("macos", "aarch64", false, false), Some("rexuiz-viewer-macos-universal"));
        assert_eq!(asset_for("android", "aarch64", false, false), Some("rexuiz-viewer.apk"));
        // A .deb install takes the new .deb.
        assert_eq!(asset_for("linux", "x86_64", false, true), Some("rexuiz-viewer-linux-x86_64.deb"));
        assert_eq!(asset_for("linux", "aarch64", false, true), Some("rexuiz-viewer-linux-aarch64.deb"));
        assert_eq!(asset_for("macos", "aarch64", false, true), None);
        // The download's name, then the one apt is given.
        let download = Path::new("/home/a/.rexuiz/update/rexuiz-viewer-linux-x86_64.deb.update");
        assert_eq!(download.with_extension(""), Path::new("/home/a/.rexuiz/update/rexuiz-viewer-linux-x86_64.deb"));
        assert_eq!(asset_for("freebsd", "x86_64", false, false), None);
    }

    #[test]
    fn reads_the_version_file() {
        let hash = "00".repeat(31) + "ff";
        let text = format!("# a comment\nbuild 412\n\nrexuiz-viewer.apk {hash}\n");
        let release = parse_release(&text).unwrap();
        assert_eq!(release.build, 412);
        assert_eq!(release.sha256("rexuiz-viewer.apk").unwrap()[31], 0xff);
        assert!(release.sha256("rexuiz-viewer-linux-x86_64").is_none());
    }

    #[test]
    fn refuses_a_broken_version_file() {
        assert!(parse_release("").is_err());
        assert!(parse_release("build x").is_err());
        assert!(parse_release("build 3\nrexuiz-viewer.apk 1234").is_err());
        assert!(parse_release(&format!("build 3\nfile {}", "zz".repeat(32))).is_err());
        assert!(parse_release("build 3 extra").is_err());
    }

    /// A server on the loopback answering each request with `files`'
    /// content by path (404 otherwise), for `requests` requests.
    fn serve(files: Vec<(&'static str, Vec<u8>)>, requests: usize) -> String {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming().take(requests) {
                let mut stream = stream.unwrap();
                let mut line = String::new();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                reader.read_line(&mut line).unwrap();
                while { let mut h = String::new(); reader.read_line(&mut h).unwrap() > 2 } {}
                let path = line.split_whitespace().nth(1).unwrap_or("").trim_start_matches('/');
                match files.iter().find(|(p, _)| *p == path) {
                    Some((_, body)) => {
                        write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
                        stream.write_all(body).unwrap();
                    }
                    None => write!(stream, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap(),
                }
            }
        });
        base
    }

    fn hex(hash: [u8; 32]) -> String {
        hash.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn downloads_and_checks_a_release_file() {
        let binary = b"new viewer".to_vec();
        let good = hex(Sha256::digest(&binary).into());
        let text = format!("build 9\nviewer {good}\nbroken {}\n", "00".repeat(32));
        let base = serve(vec![(VERSION_FILE, text.into_bytes()), ("viewer", binary.clone()), ("broken", binary.clone())], 3);
        let release = fetch_release(&base).unwrap();
        assert_eq!(release.build, 9);
        let dir = std::env::temp_dir().join(format!("rexuiz-update-test-{}", std::process::id()));
        let progress = Progress::default();
        let path = download(&base, "viewer", &release, &dir, &progress).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), binary);
        assert_eq!(path.file_name().unwrap(), "viewer.update");
        assert_eq!(*progress.lock().unwrap(), State::Downloading(10, Some(10)));
        // A file whose SHA-256 is not the release's is refused, and not
        // written.
        assert!(download(&base, "broken", &release, &dir, &progress).is_err());
        assert!(!dir.join("broken.update").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(all(unix, not(target_os = "android")))]
    #[test]
    fn replaces_a_running_binary() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("rexuiz-replace-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A running copy of `sleep` stands for the running viewer.
        let exe = dir.join("viewer");
        std::fs::copy("/bin/sleep", &exe).unwrap();
        let mut running = std::process::Command::new(&exe).arg("5").spawn().unwrap();
        let new = dir.join("viewer.update");
        std::fs::write(&new, b"#!/bin/sh\necho new viewer \"$@\"\n").unwrap();
        replace(&new, &exe).unwrap();
        assert!(!new.exists());
        assert_eq!(std::fs::metadata(&exe).unwrap().permissions().mode() & 0o777, 0o755);
        let out = std::process::Command::new(&exe).arg("--play").output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "new viewer --play\n");
        running.kill().unwrap();
        let _ = running.wait();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_address_survives_the_settings_file() {
        let mut c = crate::config::Config::default();
        c.update_url = "http://10.0.2.2:8765/".into();
        assert_eq!(crate::config::Config::parse(&c.to_text()).update_url, c.update_url);
        assert_eq!(crate::config::Config::default().update_url, LATEST);
    }

    #[test]
    fn only_a_higher_build_is_offered() {
        assert!(is_newer(413, 412));
        assert!(!is_newer(412, 412));
        assert!(!is_newer(400, 412));
    }
}
