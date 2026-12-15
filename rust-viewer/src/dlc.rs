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

use anyhow::{bail, Context, Result};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Longest a request may take, connection and body included.
pub const TIMEOUT: Duration = Duration::from_secs(120);
/// Largest package accepted, in bytes.
pub const MAX_SIZE: u64 = 1 << 30;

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
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty())?;
    Some(PathBuf::from(home).join(".rexuiz/data/dlcache"))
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

/// Fetch package `name` from `repo` into `dir`, check it, and return
/// where it now is.
pub fn fetch(repo: &str, name: &str, dir: &Path) -> Result<PathBuf> {
    if !valid_name(name) {
        bail!("{name:?} is not a package name");
    }
    if !valid_repo(repo) {
        bail!("{repo:?} is not an http(s) repository");
    }
    let file = pk3_name(name);
    let url = format!("{repo}{file}");
    let response = agent().get(&url).call().with_context(|| url.clone())?;
    let mut body = Vec::new();
    response.into_body().into_reader().take(MAX_SIZE + 1).read_to_end(&mut body).with_context(|| url.clone())?;
    if body.len() as u64 > MAX_SIZE {
        bail!("{url}: larger than {MAX_SIZE} bytes");
    }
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
pub fn fetch_pak(url: &str, name: &str, files: &[String], dir: &Path) -> Result<PathBuf> {
    if !valid_pak_name(name) {
        bail!("{name:?} is not a package name");
    }
    if !valid_repo(url) {
        bail!("{url:?} is not an http(s) address");
    }
    let response = agent().get(url).call().with_context(|| url.to_string())?;
    let mut body = Vec::new();
    response.into_body().into_reader().take(MAX_SIZE + 1).read_to_end(&mut body).with_context(|| url.to_string())?;
    if body.len() as u64 > MAX_SIZE {
        bail!("{url}: larger than {MAX_SIZE} bytes");
    }
    std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let part = dir.join(format!("{name}.part"));
    std::fs::write(&part, &body).with_context(|| format!("cannot write {}", part.display()))?;
    let mut vfs = rexuiz_assets::Vfs::new();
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
    let mut vfs = rexuiz_assets::Vfs::new();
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

    /// Fetches a real package from Rexuiz's first repository: run by hand
    /// (`cargo test -- --ignored dlc`), it needs the network.
    #[test]
    #[ignore]
    fn a_real_package_downloads() {
        let repos = vec!["https://kasymovga.github.io/rexdlc-web/".to_string()];
        let repo = find_repo(&repos).expect("no repository answered");
        let dir = std::env::temp_dir().join(format!("rexuiz-dlc-net-{}", std::process::id()));
        let path = fetch(&repo, "axe_v2", &dir).unwrap();
        assert!(path.is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
