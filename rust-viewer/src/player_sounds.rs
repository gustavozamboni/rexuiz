//! The player's own sounds: its model's voice (`server/player/sound.qc`)
//! and the sounds of its movement (`physics_check_ground_hook`,
//! `physics_on_jump_hook` and `server/footsteps.qc`).

use std::collections::HashMap;

use rexuiz_assets::vfs::Vfs;

/// `Q3SURFACEFLAG_METALSTEPS` and `_NOSTEPS`: the floor's steps sound of
/// metal, or not at all.
pub const SURF_METALSTEPS: i32 = 0x1000;
pub const SURF_NOSTEPS: i32 = 0x2000;

/// A model's voice: each sound's file stem and how many numbered variants
/// it has (0 for one file without a number).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Voices {
    samples: HashMap<String, (String, u32)>,
}

/// The sounds a `.sounds` file may set (`PLAYER_SOUND_ALL` and
/// `PLAYER_SOUND_VOICE_ALL`); others are ignored.
const KEYS: [&str; 15] = [
    "death", "drown", "gasp", "jump", "pain25", "pain50", "pain75", "pain100", "attack", "attackinfive", "meet", "seenflag", "taunt", "needhelp",
    "teamshoot",
];

impl Voices {
    /// `player_sound_update`: `sound/player/default.sounds`, then the
    /// model's `<model>.sounds` and `<model>_<skin>.sounds` over it, or
    /// `<model>_0.sounds` when neither exists.
    pub fn load(vfs: &Vfs, model: &str, skin: u32) -> Self {
        let mut voices = Self::default();
        let mut read = |path: &str| vfs.read(path).map(|data| voices.parse(&String::from_utf8_lossy(&data))).is_some();
        read("sound/player/default.sounds");
        let model_file = read(&format!("{model}.sounds"));
        let skin_file = read(&format!("{model}_{skin}.sounds"));
        if !model_file && !skin_file {
            read(&format!("{model}_0.sounds"));
        }
        voices
    }

    /// `player_sound_load`: lines of exactly three tokens, `name stem
    /// count`; `//` starts a comment (`tokenize_console`).
    fn parse(&mut self, text: &str) {
        for line in text.lines() {
            let line = line.split("//").next().unwrap_or("");
            let tokens: Vec<&str> = line.split_whitespace().collect();
            let [name, stem, count] = tokens[..] else { continue };
            if !KEYS.contains(&name) {
                continue;
            }
            let count = count.parse::<f32>().unwrap_or(0.0).max(0.0) as u32;
            self.samples.insert(name.to_string(), (stem.to_string(), count));
        }
    }

    /// `sound_random_by_str`: the file of `name`, `<stem>.wav`, or with
    /// `count` variants `<stem><n>.wav` with `n = floor(r * count + 1)`,
    /// `r` from 0 to 1. `None` for a name not set.
    pub fn pick(&self, name: &str, r: f32) -> Option<String> {
        let (stem, count) = self.samples.get(name)?;
        Some(random_sound(stem, *count, r))
    }
}

/// `sound_random(s, n)`: `<s>.wav` for `n < 1`, else `<s><k>.wav` with
/// `k = floor(r * n + 1)` from 1 to `n`.
pub fn random_sound(stem: &str, n: u32, r: f32) -> String {
    if n < 1 {
        format!("{stem}.wav")
    } else {
        format!("{stem}{}.wav", ((r * n as f32 + 1.0).floor() as u32).clamp(1, n))
    }
}

/// `g_jump_grunt` and `g_footsteps`, both 0 by default in Rexuiz
/// (`cfg/physics.in`, `cfg/footsteps.in`).
#[derive(Debug, Clone, Copy, Default)]
pub struct Settings {
    pub jump_grunt: bool,
    pub footsteps: bool,
}

/// A movement sound to play from the player on `CHAN_PLAYER`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveSound {
    /// The voice's `jump`.
    Jump,
    /// `misc/hitground1-4`, or `misc/metalhitground1-4` on metal.
    Land { metal: bool },
    /// `misc/outwater.wav`: landing in water from the air.
    IntoWater,
    /// `misc/footstep01-06`, or `misc/metalfootstep01-06` on metal.
    Footstep { metal: bool },
}

impl MoveSound {
    /// The file, with `r` from 0 to 1 for the random variant.
    pub fn file(self, voices: &Voices, r: f32) -> Option<String> {
        match self {
            MoveSound::Jump => voices.pick("jump", r),
            MoveSound::Land { metal } => Some(random_sound(if metal { "misc/metalhitground" } else { "misc/hitground" }, 4, r)),
            MoveSound::IntoWater => Some("misc/outwater.wav".to_string()),
            MoveSound::Footstep { metal } => Some(random_sound(if metal { "misc/metalfootstep0" } else { "misc/footstep0" }, 6, r)),
        }
    }
}

/// What a physics frame did, for [`MoveSounds::frame`].
#[derive(Debug, Clone, Copy, Default)]
pub struct Frame {
    pub dt: f32,
    pub on_ground: bool,
    /// `waterlevel` not 0.
    pub in_water: bool,
    /// Horizontal and vertical speed (`vlen(velocity)`).
    pub speed: f32,
    /// A jump off the ground this frame (`physics_on_jump_hook`).
    pub jumped: bool,
    /// A wall jump, double jump or dodge this frame, which always plays
    /// the jump sound (`player_sound` in `physics_player_jump` and
    /// `physics_dodging`).
    pub voiced: bool,
    /// On a ladder (`time < ladder_time`).
    pub ladder: bool,
    pub dead: bool,
    /// The surface flags of the floor (`trace_box` 1 unit down).
    pub floor_flags: i32,
    /// `sv_maxspeed`.
    pub max_speed: f32,
}

/// The state behind the movement sounds.
#[derive(Debug, Clone, Default)]
pub struct MoveSounds {
    time: f32,
    was_flying: bool,
    /// Last time on the ground or in water (`lastground`).
    last_ground: f32,
    /// No footstep before then (`nextstep`).
    next_step: f32,
}

impl MoveSounds {
    /// One physics frame; `r` gives random numbers from 0 to 1. Returns
    /// the sounds to play.
    pub fn frame(&mut self, f: &Frame, s: &Settings, r: &mut dyn FnMut() -> f32) -> Vec<MoveSound> {
        self.time += f.dt;
        let mut sounds = Vec::new();
        // `physics_on_jump_hook`. Starting a ledge climb (`FLAG_CLIMB`)
        // grunts too, but `g_climb` is 0 and not ported.
        if (f.jumped && s.jump_grunt) || f.voiced {
            sounds.push(MoveSound::Jump);
        }
        // `physics_check_ground_hook`: after more than 0.3 s in the air.
        if self.was_flying {
            if f.in_water {
                self.next_step = self.time + 0.5;
                sounds.push(MoveSound::IntoWater);
            } else if f.on_ground && !f.ladder && self.last_ground < self.time - 0.3 {
                self.next_step = self.time + 0.2;
                if f.floor_flags & SURF_NOSTEPS == 0 {
                    sounds.push(MoveSound::Land { metal: f.floor_flags & SURF_METALSTEPS != 0 });
                }
            }
        }
        // `physics_is_flying`.
        self.was_flying = !f.on_ground && !f.in_water;
        if !self.was_flying {
            self.last_ground = self.time;
        }
        // `footsteps_world_frame_start`: running on the ground.
        if s.footsteps
            && f.on_ground
            && f.speed > f.max_speed * 0.6
            && !f.dead
            && self.time < self.last_ground + 0.2
            && self.time > self.next_step
        {
            self.next_step = self.time + 0.3 + r() * 0.1;
            if !f.in_water && f.floor_flags & SURF_NOSTEPS == 0 {
                sounds.push(MoveSound::Footstep { metal: f.floor_flags & SURF_METALSTEPS != 0 });
            }
        }
        sounds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_files_set_stems_and_variants() {
        let mut v = Voices::default();
        v.parse("//jump sound/x/old 0\njump sound/player/marine/player/jump 0\ndeath sound/player/marine/player/death 3\nfalling a 1\nbad line\n");
        assert_eq!(v.pick("jump", 0.9).as_deref(), Some("sound/player/marine/player/jump.wav"));
        assert_eq!(v.pick("death", 0.0).as_deref(), Some("sound/player/marine/player/death1.wav"));
        assert_eq!(v.pick("death", 0.99).as_deref(), Some("sound/player/marine/player/death3.wav"));
        assert_eq!(v.pick("falling", 0.5), None);
        assert_eq!(random_sound("misc/footstep0", 6, 0.5), "misc/footstep04.wav");
    }

    fn air(dt: f32) -> Frame {
        Frame { dt, max_speed: 400.0, ..Default::default() }
    }

    #[test]
    fn a_wall_jump_double_jump_or_dodge_always_speaks() {
        let mut m = MoveSounds::default();
        let frame = Frame { voiced: true, ..air(0.1) };
        assert!(m.frame(&frame, &Settings::default(), &mut || 0.5) == [MoveSound::Jump]);
    }

    #[test]
    fn landing_after_three_tenths_of_a_second_in_the_air_sounds() {
        let s = Settings::default();
        let mut r = || 0.5;
        let mut m = MoveSounds::default();
        let ground = Frame { on_ground: true, ..air(0.1) };
        assert!(m.frame(&ground, &s, &mut r).is_empty());
        // A jump is silent with `g_jump_grunt 0`.
        assert!(m.frame(&Frame { jumped: true, ..ground }, &s, &mut r).is_empty());
        assert!(m.frame(&Frame { jumped: true, ..ground }, &Settings { jump_grunt: true, ..s }, &mut r) == [MoveSound::Jump]);
        // 0.2 s up: no landing sound.
        m.frame(&air(0.1), &s, &mut r);
        m.frame(&air(0.1), &s, &mut r);
        assert!(m.frame(&ground, &s, &mut r).is_empty());
        // 0.4 s up: one, metal on metal.
        for _ in 0..4 {
            m.frame(&air(0.1), &s, &mut r);
        }
        assert_eq!(m.frame(&Frame { floor_flags: SURF_METALSTEPS, ..ground }, &s, &mut r), [MoveSound::Land { metal: true }]);
        for _ in 0..4 {
            m.frame(&air(0.1), &s, &mut r);
        }
        assert!(m.frame(&Frame { floor_flags: SURF_NOSTEPS, ..ground }, &s, &mut r).is_empty());
        // Into water from the air.
        m.frame(&air(0.1), &s, &mut r);
        assert_eq!(m.frame(&Frame { in_water: true, ..air(0.1) }, &s, &mut r), [MoveSound::IntoWater]);
    }

    #[test]
    fn footsteps_sound_every_third_of_a_second_when_running() {
        let s = Settings { footsteps: true, ..Settings::default() };
        let mut r = || 0.0;
        let mut m = MoveSounds::default();
        let run = Frame { on_ground: true, speed: 300.0, ..air(0.01) };
        let steps: usize = (0..100).map(|_| m.frame(&run, &s, &mut r).len()).sum();
        // 1 s: at 0.01 s, then every 0.3 s.
        assert_eq!(steps, 4);
        // Walking (below 240 units/s) is silent, as without `g_footsteps`.
        let mut m = MoveSounds::default();
        assert!((0..100).all(|_| m.frame(&Frame { speed: 200.0, ..run }, &s, &mut r).is_empty()));
        let mut m = MoveSounds::default();
        assert!((0..100).all(|_| m.frame(&run, &Settings::default(), &mut r).is_empty()));
    }

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn the_marines_voice_and_the_item_sounds_load() {
        let mut vfs = Vfs::new();
        for dir in rexuiz_assets::default_game_dirs() {
            vfs.mount_game_dir(&dir).unwrap();
        }
        let v = Voices::load(&vfs, "models/player/marine.zym", 0);
        for name in ["jump", "death", "drown", "pain25", "pain100"] {
            let file = v.pick(name, 0.5).unwrap();
            assert!(rexuiz_assets::sound::load(&vfs, &file).is_some(), "{name}: {file}");
        }
        for file in crate::pickups::SOUNDS {
            assert!(rexuiz_assets::sound::load(&vfs, file).is_some(), "{file}");
        }
        for sound in [MoveSound::Land { metal: false }, MoveSound::Land { metal: true }, MoveSound::IntoWater, MoveSound::Footstep { metal: true }] {
            let file = sound.file(&v, 0.5).unwrap();
            assert!(rexuiz_assets::sound::load(&vfs, &file).is_some(), "{file}");
        }
    }
}
