//! Rexuiz's saved games (`dialog_saveload.qc`, `server/single.qc`):
//! DarkPlaces' `save` and `load` of the hosted server, in 14 slots of the
//! player's `data/` folder, `slot1.sav` to `slot14.sav`: 1 to 10 the
//! player's, 11 and 13 the autosaves, 12 and 14 the quick saves (F7
//! `quicksave`; `quickload` takes the last one, as
//! `_slot_quick_secondary` says). Each slot's line in the menu is the
//! `_slot_descriptionN` cvar ("MAP - DATE") of the player's `config.cfg`.
//!
//! The game's server QuakeC follows each save with `saveconfig`. Our
//! server is a dedicated one sharing the player's folder, so that writes
//! the server's cvars over the player's `config.cfg` (and its binds with
//! them): [`ConfigGuard`] puts the player's file back, keeping only the
//! `_slot_*` lines from the server's, as Rexuiz itself would have saved.

use std::path::{Path, PathBuf};

/// The slots of the Load Game dialog.
pub const SLOTS: u32 = 14;
/// The player's own slots, those a Save writes.
pub const PLAYER_SLOTS: u32 = 10;

/// A slot's file name.
pub fn file_name(slot: u32) -> String {
    format!("slot{slot}.sav")
}

/// What a slot is for, as the dialog names an empty one.
pub fn kind(slot: u32) -> &'static str {
    match slot {
        11 | 13 => "Autosave",
        12 | 14 => "Quicksave",
        _ => "Empty slot",
    }
}

/// One slot holding a game.
#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    pub number: u32,
    /// `_slot_descriptionN`, else the save's own map name.
    pub description: String,
    /// The map the save is on (its header's).
    pub map: String,
    /// When the file was written.
    pub modified: Option<std::time::SystemTime>,
}

/// The map of a save file's text: its version line, its comment, the 16
/// spawn parameters and the skill come first (`Host_Savegame_to`).
pub fn map_of(text: &str) -> Option<String> {
    let line = text.lines().nth(19)?.trim();
    (!line.is_empty()).then(|| line.to_string())
}

/// The cvar `name`'s value in the config `text` (`set` or `seta`, the
/// last one), unquoted.
pub fn cvar(text: &str, name: &str) -> Option<String> {
    text.lines().filter_map(|l| setting(l)).filter(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v).last()
}

/// A config line's cvar name and unquoted value: `set NAME VALUE`,
/// `seta NAME VALUE`, or `saveconfig`'s `"NAME" "VALUE"` and `seta "NAME"
/// "VALUE"` (`Cvar_WriteVariables`).
fn setting(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    let rest = match line.strip_prefix("seta ").or_else(|| line.strip_prefix("set ")) {
        Some(rest) => rest.trim_start(),
        None if line.starts_with('"') => line,
        None => return None,
    };
    let (name, value) = match rest.strip_prefix('"') {
        Some(quoted) => quoted.split_once('"')?,
        None => rest.split_once(char::is_whitespace).unwrap_or((rest, "")),
    };
    let value = value.trim();
    let value = value.strip_prefix('"').and_then(|v| v.rsplit_once('"').map(|(v, _)| v)).unwrap_or(value);
    Some((name.to_string(), value.to_string()))
}

/// The slots of the player's `data` folder holding a game, with their
/// descriptions from `config` (`config.cfg`'s text).
pub fn list(data: &Path, config: &str) -> Vec<Slot> {
    (1..=SLOTS)
        .filter_map(|n| {
            let path = data.join(file_name(n));
            let text = std::fs::read(&path).ok()?;
            let map = map_of(&String::from_utf8_lossy(&text[..text.len().min(4096)])).unwrap_or_default();
            let description = cvar(config, &format!("_slot_description{n}")).filter(|d| !d.is_empty()).unwrap_or_else(|| map.clone());
            let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            Some(Slot { number: n, description, map, modified })
        })
        .collect()
}

/// The models and sounds a save's game had loaded: its DarkPlaces
/// extension's `sv.model_precache N NAME` and `sv.sound_precache N NAME`
/// lines, with `maps/MAP.bsp`.
pub fn precached(text: &str) -> Vec<String> {
    let mut names: Vec<String> = map_of(text).map(|m| format!("maps/{m}.bsp")).into_iter().collect();
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("sv.model_precache ").or_else(|| line.strip_prefix("sv.sound_precache ")) else { continue };
        let Some((_, name)) = rest.split_once(' ') else { continue };
        let name = name.trim();
        // Sounds are named from `sound/`; inline models (`*N`) are the map's.
        let name = if line.starts_with("sv.sound_precache") { format!("sound/{name}") } else { name.to_string() };
        if !name.starts_with('*') && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// The Rexuiz DLC packs (`dlcache/zzz-rexdlc_*.pk3`) of the game
/// folders `dirs` a load mounts: for each of `names` the game folders
/// lack, the first pack holding it, as the game's DLC code had them
/// mounted before the save (packs that only replace a model the game
/// has, as the alternative weapons do, stay out).
pub fn packs_for(dirs: &[PathBuf], names: &[String]) -> Vec<String> {
    let mut base = rexuiz_assets::vfs::Vfs::new();
    for dir in dirs {
        let _ = base.mount_game_dir(dir);
    }
    let missing: Vec<&String> = names.iter().filter(|n| !base.exists(n)).collect();
    let mut packs: Vec<PathBuf> = dirs
        .iter()
        .filter_map(|d| std::fs::read_dir(d.join("dlcache")).ok())
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("zzz-rexdlc_") && n.to_string_lossy().ends_with(".pk3")))
        .collect();
    packs.sort_by_key(|p| p.file_name().map(|n| n.to_os_string()));
    let opened: Vec<(String, rexuiz_assets::vfs::Vfs)> = packs
        .iter()
        .filter_map(|p| {
            let mut vfs = rexuiz_assets::vfs::Vfs::new();
            vfs.mount_pk3(p).ok()?;
            Some((p.file_name()?.to_string_lossy().into_owned(), vfs))
        })
        .collect();
    let mut out: Vec<String> = Vec::new();
    for name in missing {
        if let Some((file, _)) = opened.iter().find(|(_, v)| v.exists(name)) {
            if !out.contains(file) {
                out.push(file.clone());
            }
        }
    }
    out
}

/// The slot `quickload` loads: the last quick save
/// (`quickloadslot$_slot_quick_secondary`: 0 slot 12, 1 slot 14).
pub fn quick_slot(config: &str) -> u32 {
    if cvar(config, "_slot_quick_secondary").and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0) != 0.0 { 14 } else { 12 }
}

/// Whether a config line sets one of the save slots' cvars.
fn slot_line(line: &str) -> Option<String> {
    setting(line).map(|(n, _)| n.to_ascii_lowercase()).filter(|n| n.starts_with("_slot_"))
}

/// The player's config `kept` with the `_slot_*` lines of `written` (the
/// server's `saveconfig`) in place of its own.
pub fn merge(kept: &str, written: &str) -> String {
    let new: Vec<(String, &str)> = written.lines().filter_map(|l| Some((slot_line(l)?, l))).collect();
    let mut out: String = kept.lines().filter(|l| slot_line(l).is_none_or(|n| !new.iter().any(|(m, _)| *m == n))).flat_map(|l| [l, "\n"]).collect();
    for (_, line) in new {
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// `kept` with the line `seta NAME "VALUE"` in place of NAME's.
pub fn with_cvar(kept: &str, name: &str, value: &str) -> String {
    let value: String = value.chars().filter(|c| !matches!(c, '"' | '\n' | '\r' | ';')).collect();
    merge(kept, &format!("seta {name} \"{value}\"\n"))
}

/// Keeps the player's `config.cfg` from the hosted server's `saveconfig`.
#[derive(Debug)]
pub struct ConfigGuard {
    path: PathBuf,
    /// The file as the player has it (`None`: there was none).
    kept: Option<String>,
}

impl ConfigGuard {
    /// Watch `data/config.cfg`, as it is now.
    pub fn new(data: &Path) -> Self {
        let path = data.join("config.cfg");
        let kept = std::fs::read_to_string(&path).ok();
        Self { path, kept }
    }

    /// Put the player's file back if something else wrote it, keeping
    /// the save slots' cvars it wrote. Returns whether it did.
    pub fn check(&mut self) -> bool {
        let now = std::fs::read_to_string(&self.path).ok();
        if now == self.kept {
            return false;
        }
        let Some(written) = now else {
            // Removed: the player's own doing, not the server's.
            self.kept = None;
            return false;
        };
        let merged = merge(self.kept.as_deref().unwrap_or(""), &written);
        if let Err(e) = std::fs::write(&self.path, &merged) {
            eprintln!("putting back {}: {e}", self.path.display());
            return false;
        }
        println!("put back the player's {} after the server wrote it", self.path.display());
        self.kept = Some(merged);
        true
    }

    /// Set the cvar `name` to `value` in the player's file (a slot's
    /// description).
    pub fn set(&mut self, name: &str, value: &str) {
        self.check();
        let merged = with_cvar(self.kept.as_deref().unwrap_or(""), name, value);
        match std::fs::write(&self.path, &merged) {
            Ok(()) => self.kept = Some(merged),
            Err(e) => eprintln!("writing {}: {e}", self.path.display()),
        }
    }
}

/// The description a save gets: "MAP - YYYY Mon D HH:MM:SS", local time
/// (`strftime(TRUE, "%Y %b %e %H:%M:%S")`).
pub fn description(map: &str) -> String {
    format!("{map} - {}", chrono_like_now())
}

/// The local time as `%Y %b %e %H:%M:%S`.
fn chrono_like_now() -> String {
    crate::infobar::local_time("%Y %b %e %H:%M:%S")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_players_config_keeps_all_but_the_slot_lines() {
        let kept = "unbindall\nbind TAB \"+showscores\"\nseta _slot_description3 \"old\"\nseta name \"Me\"\n";
        // `saveconfig`'s two forms.
        let written = "\"name\" \"server\"\nseta \"_slot_description12\" \"e1m1 - 2026 Dec 18 10:00:00\"\n\"_slot_quick_secondary\" \"1\"\nseta _slot_description3 \"new\"\n";
        let m = merge(kept, written);
        assert!(m.contains("bind TAB") && m.contains("seta name \"Me\"") && !m.contains("server"));
        assert_eq!(cvar(&m, "_slot_description12").as_deref(), Some("e1m1 - 2026 Dec 18 10:00:00"));
        assert_eq!(cvar(&m, "_slot_description3").as_deref(), Some("new"));
        assert!(!m.contains("old"));
        assert_eq!(quick_slot(&m), 14);
        assert_eq!(quick_slot(""), 12);
        assert_eq!(cvar(&with_cvar(&m, "_slot_description1", "a\"b"), "_slot_description1").as_deref(), Some("ab"));
    }

    #[test]
    fn a_save_names_its_map_and_the_guard_puts_the_config_back() {
        let mut text = String::from("5\nhelp_message\n");
        for _ in 0..16 {
            text.push_str("0.000000\n");
        }
        text.push_str("2\ne1m1\n123.4\n");
        assert_eq!(map_of(&text).as_deref(), Some("e1m1"));
        let dir = std::env::temp_dir().join(format!("rexuiz-saves-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.cfg"), "bind m radar\n").unwrap();
        std::fs::write(dir.join(file_name(12)), &text).unwrap();
        let mut guard = ConfigGuard::new(&dir);
        assert!(!guard.check());
        std::fs::write(dir.join("config.cfg"), "seta _slot_description12 \"e1m1 - now\"\nseta sv_public \"-1\"\n").unwrap();
        assert!(guard.check());
        let config = std::fs::read_to_string(dir.join("config.cfg")).unwrap();
        assert_eq!(config, "bind m radar\nseta _slot_description12 \"e1m1 - now\"\n");
        let slots = list(&dir, &config);
        assert_eq!((slots.len(), slots[0].number, slots[0].description.as_str(), slots[0].map.as_str()), (1, 12, "e1m1 - now", "e1m1"));
        guard.set("_slot_description1", "x");
        assert!(std::fs::read_to_string(dir.join("config.cfg")).unwrap().contains("_slot_description1 \"x\""));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
