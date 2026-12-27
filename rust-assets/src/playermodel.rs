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

/// The player model formats Rexuiz's QuakeC accepts.
pub const QC_EXTENSIONS: [&str; 5] = [".zym", ".dpm", ".md3", ".psk", ".iqm"];

/// The ones the Rust server and viewer add ([`crate::gltf`]): DarkPlaces
/// reads neither.
pub const GLTF_EXTENSIONS: [&str; 2] = [".gltf", ".glb"];

/// `player_model_path_check` (`1vs1/qcsrc/menu-server/player.qc`): a path
/// the game accepts for `_cl_playermodel`: lower case, a model format the
/// engine reads (`.zym`, `.dpm`, `.md3`, `.psk`, `.iqm`), no spaces, not a
/// level of detail (`_lod1`, `_lod2`), a part (`_torso`, `_head`) or a
/// `_compiled`/`_decompiled` copy, and under `models/player/` when it has
/// a directory.
pub fn path_allowed(path: &str) -> bool {
    path_allowed_with(path, false)
}

/// [`path_allowed`], with glTF ([`GLTF_EXTENSIONS`]) also accepted when
/// `gltf` is set (`sv_rust_gltf_playermodels` on the Rust server). The
/// QuakeC reads the suffixes at fixed places from the end, as if every
/// extension had 4 characters; here they are read before the extension,
/// which is the same for those.
pub fn path_allowed_with(path: &str, gltf: bool) -> bool {
    let Some(extension) = QC_EXTENSIONS.iter().chain(if gltf { &GLTF_EXTENSIONS[..] } else { &[] }).find(|e| path.ends_with(*e)) else { return false };
    let stem = &path[..path.len() - extension.len()];
    path == path.to_lowercase()
        && !path.contains(' ')
        && !["_lod1", "_lod2", "_torso", "_head", "_decompiled", "_compiled"].iter().any(|s| stem.ends_with(s))
        // `strstrofs(path, "/") > 0`: a path starting with `/` passes.
        && (path.find('/').is_none_or(|i| i == 0) || path.starts_with("models/player/"))
}

/// Whether a player model is one only Rust servers and viewers take.
pub fn rust_only(path: &str) -> bool {
    GLTF_EXTENSIONS.iter().any(|e| path.ends_with(e))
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
/// order), keeping those whose model the game accepts and exists; glTF
/// models included ([`rust_only`] tells them apart).
/// A glTF model without a selector file gets an entry of its own, titled
/// by its file name, without picture.
pub fn list(vfs: &Vfs) -> Vec<PlayerModel> {
    let mut models: Vec<PlayerModel> = vfs
        .list("models/player/", ".txt")
        .iter()
        .filter_map(|name| parse(&String::from_utf8_lossy(&vfs.read(name)?)))
        .filter(|m| path_allowed_with(&m.model, true) && vfs.exists(&m.model))
        .collect();
    for extension in GLTF_EXTENSIONS {
        for model in vfs.list("models/player/", extension) {
            if path_allowed_with(&model, true) && !models.iter().any(|m| m.model == model) {
                let title = model.rsplit('/').next().unwrap_or(&model).trim_end_matches(extension).to_string();
                models.push(PlayerModel { title, image: String::new(), skin: 0, model, description: String::new() });
            }
        }
    }
    models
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
        // The QuakeC's other rules.
        assert!(!path_allowed("models/player/carni_lod1.zym"));
        assert!(!path_allowed("models/player/carni_torso.md3"));
        assert!(!path_allowed("models/other/carni.zym"));
        assert!(path_allowed("carni.zym"));
        // glTF only when asked, with the same rules.
        assert!(!path_allowed("models/player/ual.glb"));
        assert!(path_allowed_with("models/player/ual.glb", true) && path_allowed_with("models/player/ual.gltf", true));
        assert!(!path_allowed_with("models/player/ual_lod1.gltf", true));
        assert!(!path_allowed_with("models/player/UAL.glb", true));
        assert!(rust_only("models/player/ual.glb") && !rust_only("models/player/carni.zym"));
    }
}
