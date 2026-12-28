//! Read Rexuiz game data: PK3 archives, Quake 3 maps, shader scripts and
//! images. Nothing here depends on a renderer, so it can feed a viewer, a
//! dedicated server, or tests.

pub mod bsp;
pub mod collision;
pub mod colormap;
pub mod compressed;
pub mod dlc;
pub mod effects;
pub mod entframe;
pub mod entities;
pub mod etc;
pub mod gltf;
pub mod image;
pub mod iqm;
pub mod items;
pub mod lightbake;
pub mod map;
pub mod mapfile;
pub mod math;
pub mod md3;
pub mod mdl;
pub mod netchan;
pub mod obj;
pub mod os;
pub mod pak;
pub mod playermodel;
pub mod protocol;
pub mod shader;
pub mod skeletal;
pub mod tags;
pub mod sound;
pub mod sprite;
pub mod text;
pub mod vfs;

pub use map::{attach, load_animated_model, load_animated_model_skin, load_model, load_model_skin, load_vertex_model_skin, skin_count, AnimatedModel, AnimatedPart, EntityModel, Map, Material, ModelPart, VertexModel};
pub use shader::ShaderLibrary;
pub use vfs::Vfs;

use std::path::PathBuf;

/// The user's home folder: `HOME`, else `USERPROFILE` (Windows sets
/// that one, `C:\Users\NAME`, and rarely `HOME`); `None` without
/// either. On Android the app sets `HOME` to its files folder. The game
/// data is in its `Rexuiz/data`, the settings and downloads in its
/// `.rexuiz/data`, on every system.
pub fn home_dir() -> Option<PathBuf> {
    ["HOME", "USERPROFILE"].into_iter().find_map(|name| std::env::var_os(name).filter(|h| !h.is_empty())).map(PathBuf::from)
}

/// Game directories to mount when none is given: the install's `data`
/// directory, then the user's `~/.rexuiz/data`, which overrides it.
pub fn default_game_dirs() -> Vec<PathBuf> {
    let home = home_dir().unwrap_or_default();
    [home.join("Rexuiz/data"), home.join(".rexuiz/data")].into_iter().filter(|d| d.is_dir()).collect()
}
