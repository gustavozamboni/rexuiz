//! Virtual file system that mounts game directories the way DarkPlacesRM does.
//!
//! Inside one game directory, `*.pk3` files are mounted in alphabetical order
//! and a later archive overrides an earlier one. Loose files in the directory
//! override every archive of that directory. A directory mounted later (for
//! example `~/.rexuiz/data` after the install's `data`) overrides earlier ones.
//! Like DarkPlacesRM, names inside archives are matched without case.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result};

type Archive = zip::ZipArchive<BufReader<File>>;

enum Source {
    Dir(PathBuf),
    Pk3 {
        path: PathBuf,
        archive: Mutex<Archive>,
        /// Lower-case name to the entry index and original name.
        /// Directories are left out.
        index: HashMap<String, (usize, String)>,
    },
}

/// Read-only view over mounted directories and PK3 archives.
#[derive(Default)]
pub struct Vfs {
    /// Mount order: the last source has the highest priority.
    sources: Vec<Source>,
}

/// Find a loose file, matching each path component without case when the
/// exact spelling is missing, so names behave as they do inside archives.
fn find_loose(root: &Path, name: &str) -> Option<PathBuf> {
    let exact = root.join(name);
    if exact.is_file() {
        return Some(exact);
    }
    let mut path = root.to_path_buf();
    for part in name.split('/').filter(|p| !p.is_empty()) {
        let next = path.join(part);
        path = if next.exists() {
            next
        } else {
            std::fs::read_dir(&path)
                .ok()?
                .flatten()
                .find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(part))?
                .path()
        };
    }
    path.is_file().then_some(path)
}

impl Vfs {
    pub fn new() -> Self {
        Self::default()
    }

    /// Mount one game directory: its PK3 files, then the directory itself.
    /// Returns the number of archives mounted. Unreadable archives are skipped
    /// with a message on stderr, as the engine keeps loading other packs.
    pub fn mount_game_dir(&mut self, dir: &Path) -> Result<usize> {
        let mut pk3s: Vec<PathBuf> = std::fs::read_dir(dir)
            .with_context(|| format!("cannot read {}", dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pk3")) && p.is_file())
            .collect();
        pk3s.sort();
        let mut mounted = 0;
        for path in pk3s {
            match Self::open_pk3(&path) {
                Ok(source) => {
                    self.sources.push(source);
                    mounted += 1;
                }
                Err(e) => eprintln!("skipping {}: {e:#}", path.display()),
            }
        }
        self.sources.push(Source::Dir(dir.to_path_buf()));
        Ok(mounted)
    }

    /// When `maps/<map>.bsp` is not mounted yet, look in the `dlcache`
    /// subdirectory of each game directory (where the engine keeps packs
    /// downloaded from servers) and mount the one archive that holds it,
    /// above everything mounted so far. Only that archive is mounted: the
    /// cache can hold hundreds of packs whose textures would override each
    /// other. Archives named after the map (`<map>-<hash>.pk3`, as the engine
    /// stores them) are checked first. Returns the archive mounted, or
    /// `None` when the map was already there or no cached pack has it.
    pub fn mount_cached_map(&mut self, game_dirs: &[PathBuf], map: &str) -> Option<PathBuf> {
        let map = map.trim_start_matches("maps/").trim_end_matches(".bsp");
        let bsp = format!("maps/{map}.bsp").to_ascii_lowercase();
        if self.exists(&bsp) {
            return None;
        }
        let prefix = map.to_ascii_lowercase();
        // Later game directories first, like their priority.
        for dir in game_dirs.iter().rev() {
            let Ok(entries) = std::fs::read_dir(dir.join("dlcache")) else { continue };
            let mut pk3s: Vec<PathBuf> = entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pk3")) && p.is_file())
                .collect();
            let named = |p: &PathBuf| {
                let stem = p.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
                !(stem == prefix || stem.starts_with(&format!("{prefix}-")))
            };
            pk3s.sort_by_key(|p| (named(p), p.clone()));
            for path in pk3s {
                let Ok(source) = Self::open_pk3(&path) else { continue };
                if matches!(&source, Source::Pk3 { index, .. } if index.contains_key(&bsp)) {
                    self.sources.push(source);
                    return Some(path);
                }
            }
        }
        None
    }

    /// Mount a single archive with the highest priority so far.
    pub fn mount_pk3(&mut self, path: &Path) -> Result<()> {
        let source = Self::open_pk3(path)?;
        self.sources.push(source);
        Ok(())
    }

    fn open_pk3(path: &Path) -> Result<Source> {
        let file = File::open(path)?;
        let archive = zip::ZipArchive::new(BufReader::new(file))?;
        // Entries with undecodable names are skipped, like unreadable entries.
        let index = (0..archive.len())
            .filter_map(|i| Some(archive.name_for_index(i)?.ok()?.into_owned()).map(|name| (i, name)))
            .filter(|(_, name)| !name.ends_with('/'))
            .map(|(i, name)| (name.to_ascii_lowercase(), (i, name)))
            .collect();
        Ok(Source::Pk3 { path: path.to_path_buf(), archive: Mutex::new(archive), index })
    }

    /// Read a whole file, or `None` when no mounted source has it.
    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        let name = name.trim_start_matches('/');
        let lower = name.to_ascii_lowercase();
        for source in self.sources.iter().rev() {
            match source {
                Source::Dir(dir) => {
                    if let Some(data) = find_loose(dir, name).and_then(|p| std::fs::read(p).ok()) {
                        return Some(data);
                    }
                }
                Source::Pk3 { archive, index, path } => {
                    let Some(&(i, _)) = index.get(&lower) else { continue };
                    let mut archive = archive.lock().ok()?;
                    let mut entry = match archive.by_index(i) {
                        Ok(entry) => entry,
                        Err(e) => {
                            eprintln!("cannot read {name} in {}: {e}", path.display());
                            continue;
                        }
                    };
                    let mut data = Vec::with_capacity(entry.size() as usize);
                    match entry.read_to_end(&mut data) {
                        Ok(_) => return Some(data),
                        Err(e) => eprintln!("cannot read {name} in {}: {e}", path.display()),
                    }
                }
            }
        }
        None
    }

    pub fn exists(&self, name: &str) -> bool {
        let name = name.trim_start_matches('/');
        let lower = name.to_ascii_lowercase();
        self.sources.iter().any(|s| match s {
            Source::Dir(dir) => find_loose(dir, name).is_some(),
            Source::Pk3 { index, .. } => index.contains_key(&lower),
        })
    }

    /// List the files under `dir` (for example `maps/`) whose names end with
    /// `suffix`, without case. Loose directories are listed one level deep.
    pub fn list(&self, dir: &str, suffix: &str) -> Vec<String> {
        let dir = dir.trim_start_matches('/').to_ascii_lowercase();
        let suffix = suffix.to_ascii_lowercase();
        // Lower-case name to the first original spelling seen.
        let mut names = std::collections::BTreeMap::new();
        for source in &self.sources {
            match source {
                Source::Dir(root) => {
                    let Ok(entries) = std::fs::read_dir(root.join(&dir)) else { continue };
                    for entry in entries.flatten() {
                        let name = entry.file_name().to_string_lossy().into_owned();
                        let lower = name.to_ascii_lowercase();
                        if lower.ends_with(&suffix) && entry.path().is_file() {
                            names.entry(format!("{dir}{lower}")).or_insert(format!("{dir}{name}"));
                        }
                    }
                }
                Source::Pk3 { index, .. } => {
                    for (lower, (_, name)) in index {
                        if lower.starts_with(&dir) && lower.ends_with(&suffix) && !lower[dir.len()..].contains('/') {
                            names.entry(lower.clone()).or_insert_with(|| name.clone());
                        }
                    }
                }
            }
        }
        names.into_values().collect()
    }

    /// Number of mounted archives, for diagnostics.
    pub fn archive_count(&self) -> usize {
        self.sources.iter().filter(|s| matches!(s, Source::Pk3 { .. })).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn write_pk3(path: &Path, files: &[(&str, &[u8])]) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, data) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn later_archives_and_loose_files_take_priority() {
        let dir = std::env::temp_dir().join(format!("rexuiz-vfs-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("maps")).unwrap();
        write_pk3(&dir.join("a.pk3"), &[("maps/One.bsp", b"a"), ("maps/two.bsp", b"a")]);
        write_pk3(&dir.join("b.pk3"), &[("maps/two.bsp", b"b"), ("scripts/x.shader", b"s")]);
        std::fs::write(dir.join("maps/Three.bsp"), b"loose").unwrap();

        let mut vfs = Vfs::new();
        assert_eq!(vfs.mount_game_dir(&dir).unwrap(), 2);
        assert_eq!(vfs.read("maps/one.bsp").as_deref(), Some(&b"a"[..]));
        assert_eq!(vfs.read("MAPS/TWO.BSP").as_deref(), Some(&b"b"[..]));
        assert_eq!(vfs.read("maps/three.bsp").as_deref(), Some(&b"loose"[..]));
        assert!(vfs.read("maps/missing.bsp").is_none());
        assert_eq!(vfs.list("maps/", ".bsp"), ["maps/One.bsp", "maps/Three.bsp", "maps/two.bsp"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_map_missing_from_the_data_is_mounted_from_the_download_cache() {
        let dir = std::env::temp_dir().join(format!("rexuiz-vfs-dlcache-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("dlcache")).unwrap();
        write_pk3(&dir.join("base.pk3"), &[("maps/base.bsp", b"base"), ("textures/t.tga", b"base")]);
        write_pk3(&dir.join("dlcache/other-1.pk3"), &[("textures/t.tga", b"other")]);
        write_pk3(&dir.join("dlcache/zz-2.pk3"), &[("maps/Cached.bsp", b"cached"), ("textures/t.tga", b"cached")]);

        let mut vfs = Vfs::new();
        vfs.mount_game_dir(&dir).unwrap();
        let dirs = vec![dir.clone()];
        // Already mounted: nothing to do.
        assert_eq!(vfs.mount_cached_map(&dirs, "base"), None);
        assert_eq!(vfs.mount_cached_map(&dirs, "cached"), Some(dir.join("dlcache/zz-2.pk3")));
        assert_eq!(vfs.read("maps/cached.bsp").as_deref(), Some(&b"cached"[..]));
        // The map's pack overrides the data, other cached packs stay out.
        assert_eq!(vfs.read("textures/t.tga").as_deref(), Some(&b"cached"[..]));
        assert_eq!(vfs.mount_cached_map(&dirs, "missing"), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
