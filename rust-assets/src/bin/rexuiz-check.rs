//! Load every map visible in the game data and report problems.
//!
//! Usage: `rexuiz-check [GAME_DIR...]`. Without arguments, the default
//! directories are mounted (see `rexuiz_assets::default_game_dirs`).
//! The exit status is 1 when a map fails to load.

use std::path::PathBuf;
use std::time::Instant;

use std::collections::HashMap;

use rexuiz_assets::{load_animated_model, load_model, Map, ShaderLibrary, Vfs};

fn main() -> anyhow::Result<()> {
    let mut dirs: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if dirs.is_empty() {
        dirs = rexuiz_assets::default_game_dirs();
    }
    let mut vfs = Vfs::new();
    for dir in &dirs {
        let n = vfs.mount_game_dir(dir)?;
        println!("mounted {} ({n} archives)", dir.display());
    }
    let shaders = ShaderLibrary::load(&vfs);
    println!("{} shaders defined", shaders.len());

    let maps = vfs.list("maps/", ".bsp");
    let mut failures = 0;
    // Model path to whether it loaded, so each model is checked once.
    let mut models: HashMap<String, bool> = HashMap::new();
    println!(
        "{:<28} {:>7} {:>9} {:>6} {:>8} {:>8} {:>4} {:>7} {:>7}",
        "map", "faces", "triangles", "lmaps", "missing", "invalid", "sky", "models", "ms"
    );
    for path in &maps {
        let start = Instant::now();
        match Map::load(&vfs, &shaders, path) {
            Ok(map) => {
                let missing: Vec<&str> = map
                    .materials
                    .iter()
                    .filter(|m| m.image.is_none() && !m.hidden())
                    .map(|m| m.name.as_str())
                    .collect();
                let placed = map.entity_models();
                let loaded = placed
                    .iter()
                    .filter(|m| {
                        *models.entry(m.path.clone()).or_insert_with(|| match load_model(&vfs, &shaders, &m.path) {
                            Ok(_) => true,
                            Err(e) => {
                                println!("    model {}: {e:#}", m.path);
                                false
                            }
                        })
                    })
                    .count();
                println!(
                    "{:<28} {:>7} {:>9} {:>6} {:>8} {:>8} {:>4} {:>7} {:>7}",
                    map.name,
                    map.bsp.faces.len(),
                    map.world.indices.len() / 3,
                    map.lightmaps.len(),
                    missing.len(),
                    map.world.invalid_faces,
                    if map.sky_box.is_some() { "yes" } else { "no" },
                    format!("{loaded}/{}", placed.len()),
                    start.elapsed().as_millis()
                );
                if std::env::var_os("REXUIZ_CHECK_VERBOSE").is_some() {
                    for name in missing {
                        println!("    missing texture: {name}");
                    }
                }
            }
            Err(e) => {
                failures += 1;
                println!("{path}: ERROR {e:#}");
            }
        }
    }
    println!("{} maps, {failures} failed", maps.len());

    // Player models: every ZYM file, with its skin and animations.
    let players = vfs.list("models/player/", ".zym");
    let mut player_failures = 0;
    for name in &players {
        let path = name.clone();
        match load_animated_model(&vfs, &shaders, &path) {
            Ok(model) => {
                let missing = model.parts.iter().filter(|p| p.material.image.is_none()).count();
                let triangles: usize = model.parts.iter().map(|p| p.indices.len() / 3).sum();
                if std::env::var_os("REXUIZ_CHECK_VERBOSE").is_some() || missing > 0 {
                    println!(
                        "{path}: {triangles} triangles, {} poses, {} animations, {missing} missing textures",
                        model.skeleton.pose_count,
                        model.scenes.len()
                    );
                }
                if missing > 0 {
                    player_failures += 1;
                }
            }
            Err(e) => {
                player_failures += 1;
                println!("{path}: ERROR {e:#}");
            }
        }
    }
    println!("{} player models, {player_failures} with problems", players.len());
    std::process::exit(i32::from(failures > 0));
}
