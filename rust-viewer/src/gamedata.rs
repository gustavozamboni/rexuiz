//! The base game data, downloaded as the Rexuiz launcher installs it
//! (`flrexuizlauncher/launcher.cpp`): a signed index, then the
//! packages it names, each checked.
//!
//! Each mirror of [`MIRRORS`] is tried in order: its `index.lst` counts
//! only when `index.lst.sig` is its RSA signature (PKCS#1 v1.5, SHA-256)
//! by the launcher's key (`assets/rexuiz_pub.key`, a copy of
//! `flrexuizlauncher/rexuiz_pub.key`), so any host may carry a copy, a
//! GitHub release included. The index has one `MD5|SIZE|PATH` line per
//! file; the base packages are its `data/*.pk3` lines (the launcher's
//! other files are programs and DLC). A package whose file already has
//! the index's size is kept, as the launcher does; the others are
//! downloaded to `NAME.part`, checked for their size and MD5, and only
//! then renamed.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, bail};

/// `Rexuiz::repos`, in the launcher's order.
pub const MIRRORS: [&str; 5] = [
    "http://rexuiz.com/maps/RexuizLauncher2",
    "https://kasymovga.github.io/rexdlc-web/rl",
    "http://bnse.rexuiz.com/RexuizLauncher2",
    "http://nexuiz.mooo.com/RexuizLauncher2",
    "http://108.61.164.188/RexuizLauncher2",
];

/// The launcher's public key (RSA 4096, PEM).
const PUBLIC_KEY: &str = include_str!("../assets/rexuiz_pub.key");

/// The largest index read, in bytes (the real one is about 10 KiB).
const MAX_INDEX: u64 = 1 << 20;

/// A file of the index.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The MD5 of the file, 32 lower-case hexadecimal digits.
    pub md5: String,
    /// Bytes.
    pub size: u64,
    /// Relative to the install directory, `/`-separated (`data/x.pk3`).
    pub path: String,
}

/// `Index::itemAdd`: the `MD5|SIZE|PATH` lines (anything after a third
/// `|` ignored); malformed lines, and paths that leave the install
/// directory, are skipped.
pub fn parse_index(text: &str) -> Vec<Entry> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.trim_end_matches('\r').split('|');
            let md5 = fields.next()?;
            let size = fields.next()?.trim().parse().ok()?;
            let path = fields.next()?;
            let safe = !path.is_empty() && !path.starts_with('/') && !path.contains('\\') && path.split('/').all(|p| !p.is_empty() && p != "..");
            (md5.len() == 32 && md5.chars().all(|c| c.is_ascii_hexdigit()) && safe).then(|| Entry { md5: md5.to_ascii_lowercase(), size, path: path.to_string() })
        })
        .collect()
}

/// The base packages of `entries`: `data/NAME.pk3`, not in a
/// subdirectory (the launcher's `dlcache` DLC).
pub fn base_packages(entries: &[Entry]) -> Vec<Entry> {
    entries
        .iter()
        .filter(|e| e.path.strip_prefix("data/").is_some_and(|name| !name.contains('/') && name.to_ascii_lowercase().ends_with(".pk3")))
        .cloned()
        .collect()
}

/// `Sign::verify`: whether `signature` signs `index` with the launcher's
/// key.
pub fn verify_index(index: &[u8], signature: &[u8]) -> bool {
    use rsa::pkcs1v15::{Signature, VerifyingKey};
    use rsa::pkcs8::DecodePublicKey;
    use rsa::signature::Verifier;
    let Ok(key) = rsa::RsaPublicKey::from_public_key_pem(PUBLIC_KEY) else { return false };
    let Ok(signature) = Signature::try_from(signature) else { return false };
    VerifyingKey::<sha2::Sha256>::new(key).verify(index, &signature).is_ok()
}

/// The MD5 of `path`'s content, in lower-case hexadecimal.
pub fn file_md5(path: &Path) -> Result<String> {
    use md5::Digest;
    let mut file = std::fs::File::open(path).with_context(|| format!("cannot open {}", path.display()))?;
    let mut hasher = md5::Md5::new();
    let mut buffer = vec![0; 1 << 16];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Where the base packages go: the home directory's `Rexuiz/data`, the
/// first game directory the viewer mounts (on Android, the app's files
/// folder stands for the home directory).
pub fn install_dir() -> Option<PathBuf> {
    Some(rexuiz_assets::home_dir()?.join("Rexuiz/data"))
}

/// Whether one of the game folders `dirs` holds Rexuiz's base packages
/// (`rexuiz-base-*.pk3`, or Nexuiz's `data2009*.pk3` they extend), the
/// shared textures, models and sounds. Folders of downloaded maps and DLC
/// alone (`~/.rexuiz/data`) do not.
pub fn base_found(dirs: &[PathBuf]) -> bool {
    dirs.iter().filter_map(|d| std::fs::read_dir(d).ok()).flatten().filter_map(|e| e.ok()).any(|e| {
        let name = e.file_name().to_string_lossy().to_ascii_lowercase();
        name.ends_with(".pk3") && (name.starts_with("rexuiz-base-") || name.starts_with("data2009"))
    })
}

/// How a download goes, shared with the menus.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum State {
    #[default]
    Idle,
    /// Choosing a mirror.
    Index,
    /// Bytes done and in all, for the packages missing; the one now.
    Files { done: u64, total: u64, current: String },
    Done,
    Failed(String),
}

/// A download running in its thread, its [`State`] shared.
pub type Progress = Arc<Mutex<State>>;

fn set(progress: &Progress, state: State) {
    if let Ok(mut s) = progress.lock() {
        *s = state;
    }
}

/// Connection and read timeouts: generous for a phone, with no limit on
/// the whole transfer (a package is up to about 100 MB).
fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_body(None)
        .timeout_global(None)
        .timeout_per_call(None)
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .build()
        .into()
}

fn get(agent: &ureq::Agent, url: &str, limit: u64) -> Result<Vec<u8>> {
    let response = agent.get(url).call().with_context(|| url.to_string())?;
    let mut body = Vec::new();
    response.into_body().into_reader().take(limit + 1).read_to_end(&mut body).with_context(|| url.to_string())?;
    if body.len() as u64 > limit {
        bail!("{url}: larger than {limit} bytes");
    }
    Ok(body)
}

/// The first mirror whose index is signed: it and the index's entries.
pub fn fetch_index(agent: &ureq::Agent) -> Result<(&'static str, Vec<Entry>)> {
    let mut errors = Vec::new();
    for mirror in MIRRORS {
        let index = match get(agent, &format!("{mirror}/index.lst"), MAX_INDEX) {
            Ok(i) => i,
            Err(e) => {
                errors.push(format!("{e:#}"));
                continue;
            }
        };
        let signature = match get(agent, &format!("{mirror}/index.lst.sig"), 4096) {
            Ok(s) => s,
            Err(e) => {
                errors.push(format!("{e:#}"));
                continue;
            }
        };
        if !verify_index(&index, &signature) {
            errors.push(format!("{mirror}: the index's signature is wrong"));
            continue;
        }
        return Ok((mirror, parse_index(&String::from_utf8_lossy(&index))));
    }
    bail!("no mirror gave a signed index: {}", errors.join("; "))
}

/// Download the base packages missing from `dir`, as [`State`] in
/// `progress`.
pub fn install(dir: &Path, progress: &Progress) -> Result<()> {
    set(progress, State::Index);
    let agent = agent();
    let (mirror, entries) = fetch_index(&agent)?;
    let packages = base_packages(&entries);
    if packages.is_empty() {
        bail!("{mirror}: the index names no base package");
    }
    std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let file = |e: &Entry| dir.join(e.path.trim_start_matches("data/"));
    // As the launcher: a file of the right size is there.
    let missing: Vec<&Entry> = packages.iter().filter(|e| std::fs::metadata(file(e)).map_or(true, |m| m.len() != e.size)).collect();
    let total: u64 = missing.iter().map(|e| e.size).sum();
    let mut done = 0;
    for entry in missing {
        let name = entry.path.trim_start_matches("data/").to_string();
        set(progress, State::Files { done, total, current: name.clone() });
        let url = format!("{mirror}/{}", entry.path);
        let response = agent.get(&url).call().with_context(|| url.clone())?;
        let part = dir.join(format!("{name}.part"));
        let mut out = std::fs::File::create(&part).with_context(|| format!("cannot write {}", part.display()))?;
        let mut reader = response.into_body().into_reader().take(entry.size + 1);
        let mut buffer = vec![0; 1 << 16];
        let mut got = 0u64;
        loop {
            let n = reader.read(&mut buffer).with_context(|| url.clone())?;
            if n == 0 {
                break;
            }
            out.write_all(&buffer[..n]).with_context(|| format!("cannot write {}", part.display()))?;
            got += n as u64;
            set(progress, State::Files { done: done + got.min(entry.size), total, current: name.clone() });
        }
        drop(out);
        if got != entry.size || file_md5(&part)? != entry.md5 {
            let _ = std::fs::remove_file(&part);
            bail!("{url}: not the file the index names (size or MD5)");
        }
        std::fs::rename(&part, file(entry)).with_context(|| format!("cannot rename {}", part.display()))?;
        done += entry.size;
    }
    set(progress, State::Done);
    Ok(())
}

/// [`install`] in a thread; its end or error lands in `progress`.
pub fn start(dir: PathBuf) -> Progress {
    let progress: Progress = Arc::default();
    let shared = progress.clone();
    std::thread::spawn(move || {
        if let Err(e) = install(&dir, &shared) {
            set(&shared, State::Failed(format!("{e:#}")));
        }
    });
    progress
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Downloaded maps and DLC are not the base data.
    #[test]
    fn the_base_data_is_its_packages() {
        let root = std::env::temp_dir().join(format!("rexuiz-base-found-{}", std::process::id()));
        let (user, base) = (root.join("user"), root.join("base"));
        std::fs::create_dir_all(&user).unwrap();
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(user.join("ct3ctf2b_rex-202012012038.pk3"), b"").unwrap();
        std::fs::write(user.join("zzz-rexdlc_q3compat.pk3"), b"").unwrap();
        assert!(!base_found(std::slice::from_ref(&user)));
        std::fs::write(base.join("Rexuiz-Base-Textures.pk3"), b"").unwrap();
        assert!(base_found(&[base.clone(), user.clone()]));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn index_lines_and_base_packages() {
        let text = "3C68DBDC61E057B1051DB7B34F96D18F|1139383|data/rexuiz-data.pk3\r\n\
                    0123456789abcdef0123456789abcdef|10|data/dlcache/zzz-rexdlc_bat.pk3\n\
                    0123456789abcdef0123456789abcdef|5|bin64/x.dll|extra\n\
                    short|5|data/a.pk3\n\
                    0123456789abcdef0123456789abcdef|x|data/b.pk3\n\
                    0123456789abcdef0123456789abcdef|5|data/../../evil.pk3\n\
                    0123456789abcdef0123456789abcdef|5|/etc/passwd\n";
        let entries = parse_index(text);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0], Entry { md5: "3c68dbdc61e057b1051db7b34f96d18f".into(), size: 1139383, path: "data/rexuiz-data.pk3".into() });
        assert_eq!(entries[2].path, "bin64/x.dll");
        let base = base_packages(&entries);
        assert_eq!(base.len(), 1);
        assert_eq!(base[0].path, "data/rexuiz-data.pk3");
    }

    #[test]
    fn signatures_and_hashes_are_checked() {
        // Not the real index: any signature on other bytes fails.
        assert!(!verify_index(b"x", &[0; 512]));
        assert!(!verify_index(b"x", b"short"));
        let dir = std::env::temp_dir().join(format!("rexuiz-gamedata-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a");
        std::fs::write(&path, b"abc").unwrap();
        assert_eq!(file_md5(&path).unwrap(), "900150983cd24fb0d6963f7d28e17f72");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The real index from the mirrors, with its signature (network).
    #[test]
    #[ignore]
    fn the_mirrors_index_is_signed() {
        let (mirror, entries) = fetch_index(&agent()).unwrap();
        let base = base_packages(&entries);
        println!("{mirror}: {} base packages, {} bytes", base.len(), base.iter().map(|e| e.size).sum::<u64>());
        assert!(base.iter().any(|e| e.path == "data/rexuiz-base-maps.pk3"));
    }
}
