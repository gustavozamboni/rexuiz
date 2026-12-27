//! The player models offered to choose from: `models/player/*.txt`, as the
//! game menu's model selector reads them
//! (`1vs1/qcsrc/menu/gui/rexuiz/playermodel.qc`).
//!
//! Each file is lines of text: the title, the preview picture (without
//! extension), the skin number, the model's path, the species (`species
//! NAME`), then a description of any length. One model can appear in
//! several files, one per skin.

use crate::vfs::Vfs;

/// One entry of the model selector.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerModel {
    /// The name shown, as written (colour codes kept).
    pub title: String,
    /// The preview picture's path without extension, e.g.
    /// `models/player/carni`; may be missing from the data.
    pub image: String,
    /// `_cl_playerskin`.
    pub skin: i32,
    /// `_cl_playermodel`, e.g. `models/player/carni.zym`.
    pub model: String,
    /// The lines after the species, joined with newlines.
    pub description: String,
}

/// `player_model_path_check` (`1vs1/qcsrc/menu-server/player.qc`): a path
/// the game accepts for `_cl_playermodel`: lower case, a model format the
/// engine reads (`.zym`, `.dpm`, `.md3`, `.psk`, `.iqm`), no spaces.
pub fn path_allowed(path: &str) -> bool {
    path == path.to_lowercase()
        && [".zym", ".dpm", ".md3", ".psk", ".iqm"].iter().any(|e| path.ends_with(e))
        && !path.contains(' ')
}

/// One selector file's text; `None` when a line before the description
/// is missing or the skin is not a number.
pub fn parse(text: &str) -> Option<PlayerModel> {
    let mut lines = text.lines().map(|l| l.trim_end_matches('\r'));
    let title = lines.next()?.to_string();
    let image = lines.next()?.to_string();
    let skin = lines.next()?.trim().parse::<f32>().ok()? as i32;
    let model = lines.next()?.trim().to_string();
    lines.next()?; // species
    let description = lines.collect::<Vec<_>>().join("\n").trim().to_string();
    Some(PlayerModel { title, image, skin, model, description })
}

/// The selector's entries, in file name order (the menu's `search_begin`
/// order), keeping those whose model the game accepts and exists.
pub fn list(vfs: &Vfs) -> Vec<PlayerModel> {
    vfs.list("models/player/", ".txt")
        .iter()
        .filter_map(|name| parse(&String::from_utf8_lossy(&vfs.read(name)?)))
        .filter(|m| path_allowed(&m.model) && vfs.exists(&m.model))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selector_files_give_title_skin_model_and_description() {
        let m = parse("Armored Carni\nmodels/player/carniarmor\n1\nmodels/player/carni.zym\nspecies alien\n\nMutated Warrior\n\nSex: Male\n").unwrap();
        assert_eq!(m.title, "Armored Carni");
        assert_eq!(m.image, "models/player/carniarmor");
        assert_eq!((m.skin, m.model.as_str()), (1, "models/player/carni.zym"));
        assert_eq!(m.description, "Mutated Warrior\n\nSex: Male");
        // Cut before the species: not an entry.
        assert_eq!(parse("Carni\nmodels/player/carni\n0\nmodels/player/carni.zym"), None);
        assert_eq!(parse("Carni\nx\nnot a number\nmodels/player/carni.zym\nspecies alien"), None);
    }

    #[test]
    fn only_lower_case_model_formats_without_spaces_are_allowed() {
        assert!(path_allowed("models/player/qhero.iqm"));
        assert!(path_allowed("models/player/carni.zym"));
        assert!(!path_allowed("models/player/Carni.zym"));
        assert!(!path_allowed("models/player/carni.txt"));
        assert!(!path_allowed("models/player/my model.dpm"));
    }
}
