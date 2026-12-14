//! The map's sound sources: `target_speaker` (`server/target.qc`).
//!
//! A speaker nobody targets loops its `noise` forever at its origin
//! (`ambientsound`, attenuation `ATTN_STATIC` by default). A targeted one
//! plays it once from its origin on `CHAN_TRIGGER` each time it is used
//! (`ATTN_NORM` by default). Both play at `VOL_BASE` times `volume`
//! (default 1); a negative `atten` means no attenuation. Its `random` and
//! `wait` keys are not read by Rexuiz (looped sounds were left to do).

use glam::Vec3;
use rexuiz_assets::Map;

use crate::audio::{ATTN_NORM, ATTN_STATIC, VOL_BASE};

/// A `target_speaker`.
#[derive(Debug, Clone, PartialEq)]
pub struct Speaker {
    pub origin: Vec3,
    pub noise: String,
    /// `VOL_BASE * volume`.
    pub volume: f32,
    pub attenuation: f32,
    /// Its `targetname` when it is targeted (`TARGET_IS_TARGETED`: a
    /// name and no `nottargeted`); `None` for an ambient one.
    pub targetname: Option<String>,
}

/// The map's speakers with a `noise`.
pub fn speakers(map: &Map) -> Vec<Speaker> {
    map.entities
        .iter()
        .filter(|e| e.classname() == "target_speaker")
        .filter_map(|e| {
            let noise = e.get("noise").filter(|n| !n.is_empty())?.to_string();
            let targetname = e.get("targetname").filter(|n| !n.is_empty() && e.float("nottargeted").unwrap_or(0.0) == 0.0);
            Some(speaker(
                e.vec3("origin").map(Vec3::from).unwrap_or(Vec3::ZERO),
                noise,
                e.float("volume").unwrap_or(0.0),
                e.float("atten").unwrap_or(0.0),
                targetname.map(str::to_string),
            ))
        })
        .collect()
}

/// `spawnfunc_target_speaker`'s defaults: 0 means the default, below 0
/// means none (`atten`).
fn speaker(origin: Vec3, noise: String, volume: f32, atten: f32, targetname: Option<String>) -> Speaker {
    let default = if targetname.is_some() { ATTN_NORM } else { ATTN_STATIC };
    let attenuation = if atten == 0.0 {
        default
    } else if atten < 0.0 {
        0.0
    } else {
        atten
    };
    let volume = VOL_BASE * if volume == 0.0 { 1.0 } else { volume };
    Speaker { origin, noise, volume, attenuation, targetname }
}

/// `sound()`'s limits (`VM_SV_sound`): a volume over 1 or an attenuation
/// outside 0 to 4 plays nothing; else the volume and attenuation as the
/// client gets them, in steps of 1/255 and 1/64.
pub fn dynamic_sound(volume: f32, attenuation: f32) -> Option<(f32, f32)> {
    let byte = (volume * 255.0) as i32;
    if !(0..=255).contains(&byte) || !(0.0..=4.0).contains(&attenuation) {
        return None;
    }
    Some((byte as f32 / 255.0, ((attenuation * 64.0) as i32 & 255) as f32 / 64.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speakers_take_their_defaults_by_being_targeted_or_not() {
        let ambient = speaker(Vec3::ZERO, "ambient/water.ogg".into(), 0.0, 0.0, None);
        assert_eq!((ambient.volume, ambient.attenuation), (VOL_BASE, ATTN_STATIC));
        let used = speaker(Vec3::ZERO, "plats/medplat2.ogg".into(), 2.0, -1.0, Some("t1".into()));
        assert_eq!((used.volume, used.attenuation), (VOL_BASE * 2.0, 0.0));
        // Too loud for `sound()`: silent.
        assert_eq!(dynamic_sound(used.volume, used.attenuation), None);
        assert_eq!(dynamic_sound(VOL_BASE, ATTN_NORM), Some((178.0 / 255.0, 0.5)));
        assert_eq!(dynamic_sound(VOL_BASE, 4.5), None);
    }

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn the_speakers_of_real_maps_and_their_sounds_load() {
        let mut vfs = rexuiz_assets::Vfs::new();
        for dir in rexuiz_assets::default_game_dirs() {
            vfs.mount_game_dir(&dir).unwrap();
        }
        let shaders = rexuiz_assets::ShaderLibrary::load(&vfs);
        let toxic = speakers(&Map::load(&vfs, &shaders, "toxic").unwrap());
        assert_eq!(toxic.len(), 13);
        assert!(toxic.iter().all(|s| s.targetname.is_none() && s.attenuation == ATTN_STATIC && s.volume == VOL_BASE));
        for s in &toxic {
            assert!(rexuiz_assets::sound::load(&vfs, &s.noise).is_some(), "{}", s.noise);
        }
        let desert = speakers(&Map::load(&vfs, &shaders, "desertfactory").unwrap());
        let radio: Vec<&Speaker> = desert.iter().filter(|s| s.targetname.as_deref() == Some("radiomessage")).collect();
        assert_eq!(radio.len(), 1);
        assert_eq!((radio[0].volume, radio[0].attenuation), (VOL_BASE * 0.75, 3.5));
        assert!(dynamic_sound(radio[0].volume, radio[0].attenuation).is_some());
        assert!(rexuiz_assets::sound::load(&vfs, &radio[0].noise).is_some());
    }
}
