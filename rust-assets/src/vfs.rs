//! Virtual file system that mounts game directories the way DarkPlacesRM does.
//!
//! Inside one game directory, Quake's `*.pak` files ([`crate::pak`]), then
//! the `*.pk3` files, are mounted in alphabetical order and a later archive
//! overrides an earlier one. Loose files in the directory
//! override every archive of that directory. A directory mounted later (for
//! example `~/.rexuiz/data` after the install's `data`) overrides earlier ones.
//! Like DarkPlacesRM, names inside archives are matched without case, and
//! an archive's symbolic links (entries with a Unix symlink mode, whose
//! data is a path relative to the link) are followed through every source,
//! up to 16 levels (`FS_OpenReadFile`). Rexuiz uses them, for example
//! `gfx/hud/inv_weapon10.tga` links to `inv_weapon6.tga`.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result};

type Zip = zip::ZipArchive<BufReader<File>>;

/// An archive's contents: a PK3 (ZIP) or a PAK, its entries by index.
enum Archive {
    Zip(Zip),
    Pak(File, Vec<crate::pak::PakEntry>),
}

impl Archive {
    /// The entries in the archive.
    fn len(&self) -> usize {
        match self {
            Archive::Zip(zip) => zip.len(),
            Archive::Pak(_, entries) => entries.len(),
        }
    }
}

enum Source {
    Dir(PathBuf),
    Pack {
        path: PathBuf,
        archive: Mutex<Archive>,
        /// Lower-case name to the entry index and original name.
        /// Directories are left out.
        index: HashMap<String, (usize, String)>,
    },
}

/// Read-only view over mounted directories and PK3 archives.
/// An image of [`Vfs::images`]: size, pixels and blocks while held.
pub(crate) type CachedImage = (u32, u32, std::sync::Weak<Vec<u8>>, Option<std::sync::Weak<crate::compressed::Compressed>>);

#[derive(Default)]
pub struct Vfs {
    /// Mount order: the last source has the highest priority.
    sources: Vec<Source>,
    /// The images [`crate::image::load`] decoded, by name: their pixels
    /// are shared while something holds them (weak references, freed
    /// with their last user). Emptied by each mount, which can change
    /// what a name finds.
    pub(crate) images: std::sync::Mutex<std::collections::HashMap<String, CachedImage>>,
    /// Files given in memory ([`Vfs::overlay`]), by lower-case name: read
    /// before every source.
    overlay: std::collections::HashMap<String, Vec<u8>>,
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

/// How many symbolic links a read follows (`FS_OpenReadFile`'s 16).
const SYMLINK_LEVELS: u32 = 16;

/// The path a symbolic link `name` holding `link` points to: `link` in
/// the link's directory, each leading `../` going one directory up.
/// `None` for a path DarkPlacesRM rejects (`FS_CheckNastyPath`: absolute,
/// drive letters, backslashes, empty, `.` or `..` parts left inside).
fn link_target(name: &str, link: &str) -> Option<String> {
    let mut dir: Vec<&str> = name.split('/').collect();
    dir.pop();
    let mut rest = link;
    while let Some(after) = rest.strip_prefix("../") {
        rest = after;
        dir.pop();
    }
    let target = if dir.is_empty() { rest.to_string() } else { format!("{}/{rest}", dir.join("/")) };
    let nasty = link.starts_with('/')
        || target.contains('\\')
        || target.contains(':')
        || target.split('/').any(|p| p.is_empty() || p == ".." || p == ".");
    (!nasty && !target.is_empty()).then_some(target)
}

impl Vfs {
    /// Empty the image cache ([`Vfs::images`]) before a mount.
    fn forget_images(&mut self) {
        if let Ok(images) = self.images.get_mut() {
            images.clear();
        }
    }

    pub fn new() -> Self {
        Self::default()
    }

    /// Read `data` as file `name` from now on, over every source: a map
    /// editor's text not saved yet. [`Vfs::source_path`] still gives the
    /// file on disk.
    pub fn overlay(&mut self, name: &str, data: Vec<u8>) {
        self.overlay.insert(name.trim_start_matches('/').to_ascii_lowercase(), data);
    }

    /// Mount one game directory: its PAK files, its PK3 files, then the
    /// directory itself. Returns the number of archives mounted. Unreadable
    /// archives are skipped with a message on stderr, as the engine keeps
    /// loading other packs.
    pub fn mount_game_dir(&mut self, dir: &Path) -> Result<usize> {
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .with_context(|| format!("cannot read {}", dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_file())
            .collect();
        files.sort();
        let is = |p: &Path, ext: &str| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext));
        let paks = files.iter().filter(|p| is(p, "pak")).map(|p| (p, true));
        let pk3s = files.iter().filter(|p| is(p, "pk3")).map(|p| (p, false));
        let mut mounted = 0;
        for (path, pak) in paks.chain(pk3s) {
            match if pak { Self::open_pak(path) } else { Self::open_pk3(path) } {
                Ok(source) => {
                    self.forget_images();
        self.sources.push(source);
                    mounted += 1;
                }
                Err(e) => {
                    eprintln!("skipping {}: {e:#}", path.display());
                    crate::image::note_error(|| format!("opening {}: {e:#}", path.display()));
                }
            }
        }
        self.forget_images();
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
                if matches!(&source, Source::Pack { index, .. } if index.contains_key(&bsp)) {
                    self.forget_images();
        self.sources.push(source);
                    return Some(path);
                }
            }
        }
        None
    }

    /// Mount `dlcache/<file>` (a pack the engine downloaded from a server,
    /// kept under the name it was asked for) from the last game directory
    /// that has it, above everything mounted so far. Returns the archive
    /// mounted (already mounted: nothing changes), or `None` when no game
    /// directory has it or it cannot be read.
    pub fn mount_cached_pk3(&mut self, game_dirs: &[PathBuf], file: &str) -> Option<PathBuf> {
        // A bare file name: nothing to climb out of `dlcache` with.
        if file.contains(['/', '\\']) || file.starts_with('.') {
            return None;
        }
        let path = game_dirs.iter().rev().map(|d| d.join("dlcache").join(file)).find(|p| p.is_file())?;
        if self.has_pk3(&path) {
            return Some(path);
        }
        self.mount_pk3(&path).ok()?;
        Some(path)
    }

    /// The game directories mounted ([`Vfs::mount_game_dir`]), lowest
    /// priority first.
    pub fn game_dirs(&self) -> Vec<PathBuf> {
        self.sources.iter().filter_map(|s| if let Source::Dir(d) = s { Some(d.clone()) } else { None }).collect()
    }

    /// Whether the archive at `path` is mounted.
    pub fn has_pk3(&self, path: &Path) -> bool {
        self.sources.iter().any(|s| matches!(s, Source::Pack { path: p, .. } if p == path))
    }

    /// Mount a single archive with the highest priority so far.
    pub fn mount_pk3(&mut self, path: &Path) -> Result<()> {
        let source = Self::open_pk3(path)?;
        self.forget_images();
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
        Ok(Source::Pack { path: path.to_path_buf(), archive: Mutex::new(Archive::Zip(archive)), index })
    }

    /// A PAK archive. Names are matched without case, as the engine
    /// does; of two entries with one name, the last is read.
    fn open_pak(path: &Path) -> Result<Source> {
        let mut file = File::open(path)?;
        let entries = crate::pak::read_directory(&mut file)?;
        let index = entries.iter().enumerate().map(|(i, e)| (e.name.to_ascii_lowercase(), (i, e.name.clone()))).collect();
        Ok(Source::Pack { path: path.to_path_buf(), archive: Mutex::new(Archive::Pak(file, entries)), index })
    }

    /// The mounted archives, in mounting order: path, files indexed (by
    /// name, directories left out) and entries in the archive.
    pub fn archives(&self) -> Vec<(&Path, usize, usize)> {
        self.sources
            .iter()
            .filter_map(|s| match s {
                Source::Pack { path, archive, index } => Some((path.as_path(), index.len(), archive.lock().map_or(0, |a| a.len()))),
                Source::Dir(_) => None,
            })
            .collect()
    }

    /// Read a whole file, or `None` when no mounted source has it.
    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        self.read_following(name, SYMLINK_LEVELS, None)
    }

    /// The first `bytes` bytes of a file (all of it when shorter), to
    /// tell its format by its header without reading and unpacking the
    /// rest; `None` when no mounted source has it.
    pub fn read_head(&self, name: &str, bytes: usize) -> Option<Vec<u8>> {
        self.read_following(name, SYMLINK_LEVELS, Some(bytes))
    }

    /// [`Vfs::read`] with `levels` symbolic links left to follow, up to
    /// `limit` bytes (a link itself is read whole).
    fn read_following(&self, name: &str, levels: u32, limit: Option<usize>) -> Option<Vec<u8>> {
        let name = name.trim_start_matches('/');
        let lower = name.to_ascii_lowercase();
        if let Some(data) = self.overlay.get(&lower) {
            return Some(data[..limit.map_or(data.len(), |n| n.min(data.len()))].to_vec());
        }
        for source in self.sources.iter().rev() {
            match source {
                Source::Dir(dir) => {
                    let read = |p: PathBuf| match limit {
                        Some(n) => std::fs::File::open(p).ok().and_then(|f| {
                            let mut data = Vec::new();
                            f.take(n as u64).read_to_end(&mut data).ok().map(|_| data)
                        }),
                        None => std::fs::read(p).ok(),
                    };
                    if let Some(data) = find_loose(dir, name).and_then(read) {
                        return Some(data);
                    }
                }
                Source::Pack { archive, index, path } => {
                    let Some(&(i, _)) = index.get(&lower) else { continue };
                    let mut archive = archive.lock().ok()?;
                    let zip = match &mut *archive {
                        Archive::Zip(zip) => zip,
                        Archive::Pak(file, entries) => match crate::pak::read_entry(file, &entries[i], limit) {
                            Ok(data) => return Some(data),
                            Err(e) => {
                                eprintln!("cannot read {name} in {}: {e}", path.display());
                                crate::image::note_error(|| format!("reading {name}: {e}"));
                                continue;
                            }
                        },
                    };
                    let mut entry = match zip.by_index(i) {
                        Ok(entry) => entry,
                        Err(e) => {
                            eprintln!("cannot read {name} in {}: {e}", path.display());
                            crate::image::note_error(|| format!("reading {name}: {e}"));
                            continue;
                        }
                    };
                    // `(mode & 0120000) == 0120000`, as DarkPlacesRM tests.
                    let symlink = entry.unix_mode().is_some_and(|m| m & 0o120000 == 0o120000);
                    let wanted = match limit {
                        Some(n) if !symlink => n.min(entry.size() as usize),
                        _ => entry.size() as usize,
                    };
                    let mut data = Vec::with_capacity(wanted);
                    if let Err(e) = (&mut entry).take(wanted as u64).read_to_end(&mut data) {
                        eprintln!("cannot read {name} in {}: {e}", path.display());
                        crate::image::note_error(|| format!("reading {name}: {e}"));
                        continue;
                    }
                    if !symlink {
                        return Some(data);
                    }
                    // The link is followed from the top, and a broken one
                    // hides the file, as in DarkPlacesRM.
                    drop(entry);
                    drop(archive);
                    if levels == 0 {
                        eprintln!("symlink: {name}: too many levels of symbolic links");
                        return None;
                    }
                    let target = link_target(name, &String::from_utf8_lossy(&data))?;
                    return self.read_following(&target, levels - 1, limit);
                }
            }
        }
        None
    }

    pub fn exists(&self, name: &str) -> bool {
        let name = name.trim_start_matches('/');
        let lower = name.to_ascii_lowercase();
        self.overlay.contains_key(&lower)
            || self.sources.iter().any(|s| match s {
            Source::Dir(dir) => find_loose(dir, name).is_some(),
            Source::Pack { index, .. } => index.contains_key(&lower),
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
                Source::Pack { index, .. } => {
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

    /// `FS_Search`: the files and folders matching `pattern`
    /// ([`crate::text::match_pattern`]), sorted, each once. `None` for a
    /// pattern starting with `.`, `/`, `\\` or `:`.
    pub fn search(&self, pattern: &str, case_insensitive: bool) -> Option<Vec<String>> {
        if pattern.starts_with(['.', '/', '\\', ':']) {
            return None;
        }
        let depth = pattern.matches('/').count() + 1;
        let mut names = std::collections::BTreeSet::new();
        let mut consider = |name: &str| {
            // The name and each folder above it, as the engine lists them.
            let mut part = name;
            while !part.is_empty() {
                if crate::text::match_pattern(part.as_bytes(), pattern.as_bytes(), case_insensitive) {
                    names.insert(part.to_string());
                }
                part = part.rfind(['/', '\\', ':']).map_or("", |i| &part[..i]);
            }
        };
        for source in &self.sources {
            match source {
                Source::Pack { index, .. } => index.values().for_each(|(_, name)| consider(name)),
                Source::Dir(root) => {
                    let mut stack = vec![(String::new(), 0)];
                    while let Some((dir, level)) = stack.pop() {
                        let Ok(entries) = std::fs::read_dir(root.join(&dir)) else { continue };
                        for entry in entries.flatten() {
                            let name = format!("{dir}{}", entry.file_name().to_string_lossy());
                            consider(&name);
                            if level + 1 < depth && entry.path().is_dir() {
                                stack.push((format!("{name}/"), level + 1));
                            }
                        }
                    }
                }
            }
        }
        Some(names.into_iter().collect())
    }

    /// The path of the mounted archive whose file name is `file_name`
    /// (case ignored), such as `rexuiz-base-maps.pk3`; `None` when none is.
    pub fn pack_path(&self, file_name: &str) -> Option<PathBuf> {
        self.sources.iter().rev().find_map(|source| match source {
            Source::Pack { path, .. } if path.file_name().is_some_and(|f| f.to_string_lossy().eq_ignore_ascii_case(file_name)) => Some(path.clone()),
            _ => None,
        })
    }

    /// `FS_WhichPack`: the file name of the archive `name` is read from,
    /// or `None` when it is loose or missing.
    pub fn which_pack(&self, name: &str) -> Option<String> {
        let name = name.trim_start_matches('/');
        let lower = name.to_ascii_lowercase();
        for source in self.sources.iter().rev() {
            match source {
                Source::Dir(dir) if find_loose(dir, name).is_some() => return None,
                Source::Pack { index, path, .. } if index.contains_key(&lower) => return path.file_name().map(|f| f.to_string_lossy().into_owned()),
                _ => {}
            }
        }
        None
    }

    /// The file on disk `name` is read from: the loose file, or the
    /// archive holding it; `None` when it is missing. What to watch for a
    /// change of `name` (the viewer's live mode).
    pub fn source_path(&self, name: &str) -> Option<PathBuf> {
        let name = name.trim_start_matches('/');
        let lower = name.to_ascii_lowercase();
        self.sources.iter().rev().find_map(|source| match source {
            Source::Dir(dir) => find_loose(dir, name),
            Source::Pack { index, path, .. } if index.contains_key(&lower) => Some(path.clone()),
            _ => None,
        })
    }

    /// Number of mounted archives, for diagnostics.
    pub fn archive_count(&self) -> usize {
        self.sources.iter().filter(|s| matches!(s, Source::Pack { .. })).count()
    }
}

/// `FS_CheckNastyPath`: a file name that could leave the game directory
/// or is not portable (empty, `\\`, `:`, `//`, `..`, absolute, `./`,
/// `/.`), refused by both ends of a download.
pub fn nasty_path(path: &str) -> bool {
    path.is_empty() || ["\\", ":", "//", "..", "./", "/."].iter().any(|p| path.contains(p)) || path.starts_with('/')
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
    fn links_join_the_links_directory_and_climb_up() {
        assert_eq!(link_target("gfx/hud/inv_weapon10.tga", "inv_weapon6.tga").as_deref(), Some("gfx/hud/inv_weapon6.tga"));
        assert_eq!(link_target("gfx/hud/a.tga", "../b.tga").as_deref(), Some("gfx/b.tga"));
        assert_eq!(link_target("a.tga", "b.tga").as_deref(), Some("b.tga"));
        assert_eq!(link_target("gfx/a.tga", "/etc/passwd"), None);
        assert_eq!(link_target("gfx/a.tga", "x/../../b"), None);
    }

    #[test]
    fn archive_symlinks_are_followed() {
        let dir = std::env::temp_dir().join(format!("rexuiz-vfs-link-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.pk3");
        let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
        zip.start_file("gfx/real.tga", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(b"data").unwrap();
        zip.add_symlink("gfx/link.tga", "real.tga", zip::write::SimpleFileOptions::default()).unwrap();
        zip.add_symlink("gfx/loop.tga", "loop.tga", zip::write::SimpleFileOptions::default()).unwrap();
        zip.finish().unwrap();
        let mut vfs = Vfs::new();
        vfs.mount_pk3(&path).unwrap();
        assert_eq!(vfs.read("gfx/link.tga").as_deref(), Some(&b"data"[..]));
        assert_eq!(vfs.read("gfx/loop.tga"), None);
        // A head through a link: the link read whole, the target cut.
        assert_eq!(vfs.read_head("gfx/link.tga", 2).as_deref(), Some(&b"da"[..]));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_given_in_memory_is_read_over_the_disk() {
        let dir = std::env::temp_dir().join(format!("rexuiz-vfs-overlay-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("maps")).unwrap();
        std::fs::write(dir.join("maps/a.map"), "on disk").unwrap();
        let mut vfs = Vfs::new();
        vfs.mount_game_dir(&dir).unwrap();
        vfs.overlay("Maps/A.map", b"in memory".to_vec());
        assert_eq!(vfs.read("maps/a.map").unwrap(), b"in memory");
        assert_eq!(vfs.read_head("maps/a.map", 2).unwrap(), b"in");
        // Watched on disk still; a new file exists from memory alone.
        assert_eq!(vfs.source_path("maps/a.map"), Some(dir.join("maps/a.map")));
        vfs.overlay("maps/b.map", Vec::new());
        assert!(vfs.exists("maps/b.map"));
        std::fs::remove_dir_all(&dir).unwrap();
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
        // Only the start, or all of a shorter file, from both sources.
        assert_eq!(vfs.read_head("maps/three.bsp", 3).as_deref(), Some(&b"loo"[..]));
        assert_eq!(vfs.read_head("maps/two.bsp", 10).as_deref(), Some(&b"b"[..]));
        assert!(vfs.read_head("maps/missing.bsp", 4).is_none());
        assert_eq!(vfs.list("maps/", ".bsp"), ["maps/One.bsp", "maps/Three.bsp", "maps/two.bsp"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn pak_files_are_mounted_under_the_pk3s() {
        let dir = std::env::temp_dir().join(format!("rexuiz-vfs-pak-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // `z.pak` sorts after `a.pk3`, yet a PAK is mounted before every PK3.
        std::fs::write(dir.join("Z.PAK"), crate::pak::build(&[("progs/Player.mdl", b"pak"), ("sound/x.wav", b"pak!")])).unwrap();
        write_pk3(&dir.join("a.pk3"), &[("progs/player.mdl", b"pk3")]);
        let mut vfs = Vfs::new();
        assert_eq!(vfs.mount_game_dir(&dir).unwrap(), 2);
        assert_eq!(vfs.read("progs/player.mdl").as_deref(), Some(&b"pk3"[..]));
        assert_eq!(vfs.read("SOUND/X.WAV").as_deref(), Some(&b"pak!"[..]));
        assert_eq!(vfs.read_head("sound/x.wav", 2).as_deref(), Some(&b"pa"[..]));
        assert_eq!(vfs.which_pack("sound/x.wav").as_deref(), Some("Z.PAK"));
        assert_eq!(vfs.list("progs/", ".mdl"), ["progs/Player.mdl"]);
        assert_eq!(vfs.archives().iter().map(|a| (a.1, a.2)).collect::<Vec<_>>(), [(2, 2), (1, 1)]);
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
        // A pack by its name; nothing outside `dlcache`.
        let mut named = Vfs::new();
        assert_eq!(named.mount_cached_pk3(&dirs, "other-1.pk3"), Some(dir.join("dlcache/other-1.pk3")));
        assert_eq!(named.read("textures/t.tga").as_deref(), Some(&b"other"[..]));
        assert_eq!(named.mount_cached_pk3(&dirs, "missing.pk3"), None);
        assert_eq!(named.mount_cached_pk3(&dirs, "../dlcache/zz-2.pk3"), None);
        assert_eq!(vfs.read("maps/cached.bsp").as_deref(), Some(&b"cached"[..]));
        // The map's pack overrides the data, other cached packs stay out.
        assert_eq!(vfs.read("textures/t.tga").as_deref(), Some(&b"cached"[..]));
        assert_eq!(vfs.mount_cached_map(&dirs, "missing"), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
