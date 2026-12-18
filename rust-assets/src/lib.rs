//! Read Rexuiz game data: PK3 archives, Quake 3 maps, shader scripts and
//! images. Nothing here depends on a renderer, so it can feed a viewer, a
//! dedicated server, or tests.

pub mod bsp;
pub mod collision;
pub mod colormap;
pub mod dlc;
pub mod entframe;
pub mod entities;
pub mod image;
pub mod iqm;
pub mod items;
pub mod map;
pub mod math;
pub mod md3;
pub mod mdl;
pub mod netchan;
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

/// Game directories to mount when none is given: the install's `data`
/// directory, then the user's `~/.rexuiz/data`, which overrides it.
pub fn default_game_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    [home.join("Rexuiz/data"), home.join(".rexuiz/data")].into_iter().filter(|d| d.is_dir()).collect()
}
