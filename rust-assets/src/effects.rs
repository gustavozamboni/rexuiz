//! Particle effect numbers, shared by the server and the viewer: a server
//! sends an effect as a number (`particleeffectnum`, then
//! `pointparticles` and `trailparticles`), and both sides number the
//! names the same way from the same files, as DarkPlacesRM does. Nothing
//! sends the table itself.

/// DarkPlacesRM's `standardeffectnames`: effect numbers 0 to 35 on any
/// server, before the effect files' names.
pub const STANDARD_EFFECTS: [&str; 36] = [
    "", "TE_GUNSHOT", "TE_GUNSHOTQUAD", "TE_SPIKE", "TE_SPIKEQUAD", "TE_SUPERSPIKE", "TE_SUPERSPIKEQUAD", "TE_WIZSPIKE", "TE_KNIGHTSPIKE",
    "TE_EXPLOSION", "TE_EXPLOSIONQUAD", "TE_TAREXPLOSION", "TE_TELEPORT", "TE_LAVASPLASH", "TE_SMALLFLASH", "TE_FLAMEJET", "EF_FLAME",
    "TE_BLOOD", "TE_SPARK", "TE_PLASMABURN", "TE_TEI_G3", "TE_TEI_SMOKE", "TE_TEI_BIGEXPLOSION", "TE_TEI_PLASMAHIT", "EF_STARDUST",
    "TR_ROCKET", "TR_GRENADE", "TR_BLOOD", "TR_WIZSPIKE", "TR_SLIGHTBLOOD", "TR_KNIGHTSPIKE", "TR_VORESPIKE", "TR_NEHAHRASMOKE",
    "TR_NEXUIZPLASMA", "TR_GLOWTRAIL", "SVC_PARTICLE",
];

/// `MAX_PARTICLEEFFECTNAME`: names past it are not numbered.
pub const MAX_EFFECT_NAMES: usize = 4096;

/// The effect numbers a server sends (`particleeffectnum`, then
/// `pointparticles` and `trailparticles`), as `SV_ParticleEffectIndex`
/// gives them: the standard names, then each new name of a line holding
/// exactly `effect NAME` in `files` (`effectinfo.txt`, then the map's
/// `maps/<map>_effectinfo.txt`), in order. Number `n` is entry `n`.
pub fn effect_names(files: &[&str]) -> Vec<String> {
    let mut names: Vec<String> = STANDARD_EFFECTS.iter().map(|n| n.to_string()).collect();
    for text in files {
        for line in text.lines() {
            let words: Vec<&str> = line.split("//").next().unwrap_or_default().split_whitespace().collect();
            if let ["effect", name] = words[..] {
                // The empty name 0 is never matched.
                if !names[1..].iter().any(|n| n == name) {
                    if names.len() == MAX_EFFECT_NAMES {
                        return names;
                    }
                    names.push(name.to_string());
                }
            }
        }
    }
    names
}
