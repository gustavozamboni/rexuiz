//! DarkPlacesRM's sound mixer (`snd_main.c`, `snd_mix.c`) with its
//! default cvars: channels started by entities or at points, spatialised
//! from the listener over mono, stereo or surround speakers (4.0, 5.1,
//! 7.1: `snd_channels`, [`layout`]), mixed with linear interpolation. The output device is [`crate::audio_out`]'s; this
//! module only computes samples, so it is tested without one.

use std::collections::HashMap;
use std::sync::Arc;

use glam::Vec3;
use rexuiz_assets::sound::Sound;

/// Sound cvars, at the defaults of DarkPlacesRM and Rexuiz's
/// `cfg/engine.in`.
#[derive(Debug, Clone, Copy)]
pub struct Settings {
    /// `volume` (Rexuiz sets 0.5; the engine's default is 0.7).
    pub volume: f32,
    /// `mastervolume`.
    pub master_volume: f32,
    /// `snd_soundradius`: a sound of attenuation 1 fades to nothing over
    /// this many units (`distfade = attenuation / snd_soundradius`).
    pub sound_radius: f32,
    /// `snd_maxchannelvolume`.
    pub max_channel_volume: f32,
    /// `snd_staticvolume`, for ambient sounds.
    pub static_volume: f32,
    /// `snd_spatialization_occlusion 1`: sounds whose origin the
    /// listener's PVS does not hold are halved.
    pub occlusion: bool,
    /// `snd_swapstereo`: the left and right outputs exchanged.
    pub swap_stereo: bool,
    /// `snd_channels`: the speakers asked for, 1 (mono), 2 (stereo), 4
    /// (4.0), 6 (5.1) or 8 (7.1); another number takes the largest layout
    /// below it. A device with fewer channels lowers it
    /// ([`Mixer::device_channels`]).
    pub channels: u8,
    /// `snd_channellayout`, the order of 5.1 and 7.1 channels on the
    /// device: 0 the system's own ([`alsa_order_by_default`]), 1 the
    /// standard order (front left, front right, centre, LFE, rear left,
    /// rear right, side left, side right: Windows, macOS, Android), 2
    /// ALSA's (front left, front right, rear left, rear right, centre,
    /// LFE, side left, side right: Linux).
    pub channel_layout: u8,
    /// `snd_spatialization_control` (the menu's headphone friendly mode):
    /// sounds pan less, the more so the farther they are
    /// ([`headphone_pan`]).
    pub headphones: bool,
    /// `snd_perchannelvolumecontrol` (Rexuiz: 0, "deprecated"): the
    /// volume of channels 0 to 7 of the world's sounds, the players' and
    /// the other entities' (`snd_worldchannelNvolume`,
    /// `snd_playerchannelNvolume`, `snd_entchannelNvolume`).
    pub channel_volumes: Option<[[f32; 8]; 3]>,
    /// `bgmvolume` (engine 1, Rexuiz 0.4): the music's volume, which
    /// `volume` leaves alone; 0 pauses the music ([`crate::music`]).
    pub music_volume: f32,
}

/// `snd_spatialization_min` 0.7 and `_max` 0.95, between
/// `snd_spatialization_min_radius` 10000 and `_max_radius` 100 units on a
/// log scale (`snd_spatialization_power 0`): how much of a sound's side
/// is kept at `dist` units in headphone mode.
pub fn headphone_pan(dist: f32) -> f32 {
    let (near, far) = (100.0f32.ln(), 10000.0f32.ln());
    let t = if dist <= 0.0 { 1.0 } else { ((dist.ln() - far) / (near - far)).clamp(0.0, 1.0) };
    0.7 + 0.25 * t
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            volume: 0.5,
            master_volume: 1.0,
            sound_radius: 1200.0,
            max_channel_volume: 10.0,
            static_volume: 1.0,
            occlusion: true,
            swap_stereo: false,
            channels: 2,
            channel_layout: 0,
            headphones: false,
            channel_volumes: None,
            music_volume: 1.0,
        }
    }
}

/// Entity numbers: 0 is the world (sounds at a point, `pointsound`), and
/// the view entity's sounds play at full volume without spatialisation.
pub const WORLD: u32 = 0;
pub const VIEW_ENTITY: u32 = 1;
/// The items' entity numbers start here (`ITEMS + index`), so that a
/// respawn sound replaces its own countdown on `CHAN_TRIGGER`.
pub const ITEMS: u32 = 1 << 16;
/// The movers' entity numbers (`MOVERS + index`): their sounds follow
/// them.
pub const MOVERS: u32 = 2 << 16;
/// The speakers' entity numbers (`SPEAKERS + index`).
pub const SPEAKERS: u32 = 3 << 16;
/// The arsenal's projectiles: this plus their id (1 to 65535).
pub const PROJECTILES: u32 = 4 << 16;
/// The other players (`FIGURES + index`), for their impact sounds.
pub const FIGURES: u32 = 5 << 16;
/// A server's entities (`NET + number`, numbers below 32768).
pub const NET: u32 = 6 << 16;

/// `CHAN_*` of `client-server/sound.qh` used so far: 0 (auto) never
/// replaces a sound; 1 to 127 replace the entity's sound on the same
/// channel.
pub const CHAN_AUTO: i32 = 0;
pub const CHAN_WEAPON: i32 = 1;
pub const CHAN_TRIGGER: i32 = 3;
pub const CHAN_WEAPON2: i32 = 5;
pub const CHAN_PAIN: i32 = 6;
pub const CHAN_PLAYER: i32 = 7;

/// `VOL_BASE` and the attenuations of `sound.qh`.
pub const VOL_BASE: f32 = 0.7;
#[cfg_attr(not(test), allow(dead_code))]
pub const ATTN_NONE: f32 = 0.0;
pub const ATTN_NORM: f32 = 0.5;
pub const ATTN_IDLE: f32 = 2.0;
#[cfg_attr(not(test), allow(dead_code))]
pub const ATTN_STATIC: f32 = 3.0;

/// `MAX_DYNAMIC_CHANNELS`: sounds playing at once, ambient ones aside.
const MAX_DYNAMIC_CHANNELS: usize = 512;

/// Most speakers of a layout (`SND_LISTENERS`).
pub const MAX_SPEAKERS: usize = 8;

/// Which part of a stereo sound a speaker plays (`snd_mix.c`'s surround
/// mixing): its left, its right, or their mean.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Side {
    Left,
    Right,
    Centre,
}

/// One speaker of a layout (`listener_t`): it takes `max(0, dot ×
/// dot_scale + dot_bias)` of a sound, `dot` being the cosine between the
/// sound's direction and the speaker's (`yaw` degrees counter-clockwise
/// from straight ahead, level with the eyes), and `ambient` of the sounds
/// heard everywhere (the view's own, the music).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Speaker {
    pub yaw: f32,
    pub dot_scale: f32,
    pub dot_bias: f32,
    pub ambient: f32,
    pub side: Side,
}

const fn speaker(yaw: f32, dot_scale: f32, dot_bias: f32, ambient: f32, side: Side) -> Speaker {
    Speaker { yaw, dot_scale, dot_bias, ambient, side }
}

/// `snd_speakerlayouts`, in ALSA's channel order (the engine's own). The
/// low-frequency channel stays silent, as in the engine: game sounds
/// have no bass track of their own.
const SURROUND71: [Speaker; 8] = [
    speaker(45.0, 0.2, 0.2, 0.5, Side::Left),
    speaker(315.0, 0.2, 0.2, 0.5, Side::Right),
    speaker(135.0, 0.2, 0.2, 0.5, Side::Left),
    speaker(225.0, 0.2, 0.2, 0.5, Side::Right),
    speaker(0.0, 0.2, 0.2, 0.5, Side::Centre),
    speaker(0.0, 0.0, 0.0, 0.0, Side::Centre),
    speaker(90.0, 0.2, 0.2, 0.5, Side::Left),
    // The engine gives the side right speaker 180°, behind the listener;
    // 270° is where it stands.
    speaker(270.0, 0.2, 0.2, 0.5, Side::Right),
];
const SURROUND40: [Speaker; 4] = [
    speaker(45.0, 0.3, 0.3, 0.8, Side::Left),
    speaker(315.0, 0.3, 0.3, 0.8, Side::Right),
    speaker(135.0, 0.3, 0.3, 0.8, Side::Left),
    speaker(225.0, 0.3, 0.3, 0.8, Side::Right),
];
const STEREO: [Speaker; 2] = [speaker(90.0, 0.5, 0.5, 1.0, Side::Left), speaker(270.0, 0.5, 0.5, 1.0, Side::Right)];
const MONO: [Speaker; 1] = [speaker(0.0, 0.0, 1.0, 1.0, Side::Centre)];

/// The speakers of `channels` (`S_SetChannelLayout`): 8 is 7.1, 6 is 5.1
/// (7.1 without the sides), 4 is 4.0, 2 stereo, 1 mono; another count
/// takes the largest layout below it, where the engine falls back to
/// mono.
pub fn layout(channels: usize) -> &'static [Speaker] {
    match channels {
        8.. => &SURROUND71,
        6 | 7 => &SURROUND71[..6],
        4 | 5 => &SURROUND40,
        2 | 3 => &STEREO,
        _ => &MONO,
    }
}

/// Whether `snd_channellayout 0` means ALSA's order: on Linux and the
/// BSDs, whose sound servers take ALSA's order; Windows, macOS and
/// Android take the standard one.
pub fn alsa_order_by_default() -> bool {
    cfg!(any(target_os = "linux", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd", target_os = "dragonfly"))
}

/// The device channel of each speaker of [`layout`]`(channels)`: the
/// same index, but with 5.1 and 7.1 in the standard order the centre
/// and LFE come before the rear speakers (`S_SetChannelLayout` swaps
/// listeners 2 and 4, 3 and 5).
pub fn device_order(channels: usize, channel_layout: u8) -> [usize; MAX_SPEAKERS] {
    let mut order = std::array::from_fn(|i| i);
    let alsa = match channel_layout {
        1 => false,
        2 => true,
        _ => alsa_order_by_default(),
    };
    if channels >= 6 && !alsa {
        order.swap(2, 4);
        order.swap(3, 5);
    }
    order
}

/// Where the sounds are heard from: the eyes, the view's forward and its
/// right (level).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Listener {
    pub origin: Vec3,
    pub forward: Vec3,
    pub right: Vec3,
}

#[derive(Debug, Clone)]
struct Channel {
    sound: Arc<Sound>,
    entity: u32,
    channel: i32,
    origin: Vec3,
    /// `basevolume` (the `fvol` asked for) and `distfade`.
    volume: f32,
    distfade: f32,
    /// Looped regardless of the file (`CHANNELFLAG_FORCELOOP`), as
    /// ambient sounds are.
    force_loop: bool,
    is_static: bool,
    /// Frames into the sound, fractional.
    position: f64,
    /// Each speaker's gain from the last [`Mixer::spatialize`].
    gains: [f32; MAX_SPEAKERS],
}

impl Channel {
    fn loops(&self) -> bool {
        self.force_loop || self.sound.loop_start.is_some()
    }
}

/// The channels playing and how they mix.
pub struct Mixer {
    pub settings: Settings,
    /// Output samples per second (`snd_speed`, 48000).
    #[cfg_attr(not(any(test, feature = "sound")), allow(dead_code))]
    rate: u32,
    dynamic: Vec<Channel>,
    statics: Vec<Channel>,
    listener: Listener,
    /// `cl.maxclients` on a server: entities `NET + 1` to `NET +
    /// max_clients` are players for [`Settings::channel_volumes`].
    pub max_clients: u32,
    /// The background music playing ([`crate::music`]), apart from the
    /// game's sounds: a new map's [`Mixer::clear`] leaves it.
    music: Option<crate::music::Track>,
    /// `cd remap`'s names: track N plays the Nth.
    pub music_remap: Vec<String>,
    /// The output device's channels: the layout has no more speakers.
    pub device_channels: usize,
    /// The music's stereo frames before they go to the speakers.
    music_buffer: Vec<f32>,
}

impl Mixer {
    #[cfg_attr(not(any(test, feature = "sound")), allow(dead_code))]
    pub fn new(rate: u32, settings: Settings) -> Self {
        Self {
            settings,
            rate,
            dynamic: Vec::new(),
            statics: Vec::new(),
            listener: Listener { origin: Vec3::ZERO, forward: Vec3::X, right: Vec3::NEG_Y },
            max_clients: 0,
            music: None,
            music_remap: Vec::new(),
            device_channels: MAX_SPEAKERS,
            music_buffer: Vec::new(),
        }
    }

    /// Output samples per second, the device's.
    #[cfg_attr(not(any(test, feature = "sound")), allow(dead_code))]
    pub fn set_rate(&mut self, rate: u32) {
        self.rate = rate.max(1);
    }

    /// The speakers mixed for: `snd_channels`' layout, within the
    /// device's channels.
    pub fn speakers(&self) -> &'static [Speaker] {
        layout(usize::from(self.settings.channels.max(1)).min(self.device_channels.max(1)))
    }

    /// `S_StartSound`: `sound` from `entity` on `channel`, at `origin`,
    /// `volume` 0 to 1 and `attenuation` (0 heard everywhere at full
    /// volume, [`ATTN_NORM`] fading out over 2400 units). Returns
    /// whether a channel was found (`SND_PickChannel`).
    pub fn start(&mut self, entity: u32, channel: i32, sound: Arc<Sound>, origin: Vec3, volume: f32, attenuation: f32) -> bool {
        let Some(slot) = self.pick_channel(entity, channel) else { return false };
        let mut c = Channel {
            sound,
            entity,
            channel,
            origin,
            volume,
            distfade: attenuation / self.settings.sound_radius,
            force_loop: false,
            is_static: false,
            position: 0.0,
            gains: [0.0; MAX_SPEAKERS],
        };
        c.gains = self.gains(&c, &|_| true);
        match slot {
            Some(i) => self.dynamic[i] = c,
            None => self.dynamic.push(c),
        }
        true
    }

    /// `S_StaticSound`: an ambient sound looping forever at `origin`.
    pub fn start_static(&mut self, sound: Arc<Sound>, origin: Vec3, volume: f32, attenuation: f32) {
        let mut c = Channel {
            sound,
            entity: WORLD,
            channel: CHAN_AUTO,
            origin,
            volume,
            distfade: attenuation / self.settings.sound_radius,
            force_loop: true,
            is_static: true,
            position: 0.0,
            gains: [0.0; MAX_SPEAKERS],
        };
        c.gains = self.gains(&c, &|_| true);
        self.statics.push(c);
    }

    /// `S_StopSound`: silence the entity's sound on `channel`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn stop(&mut self, entity: u32, channel: i32) {
        self.dynamic.retain(|c| !(c.entity == entity && c.channel == channel));
    }

    /// Play `track` as the music in place of any other (`None`: stop).
    pub fn play_music(&mut self, track: Option<crate::music::Track>) {
        self.music = track;
    }

    /// The name the music playing was asked by.
    pub fn music_name(&self) -> Option<&str> {
        self.music.as_ref().map(|t| t.name.as_str())
    }

    /// `S_StopAllSounds`, statics included, as on a new map.
    pub fn clear(&mut self) {
        self.dynamic.clear();
        self.statics.clear();
    }

    /// Whether the entity has a sound playing on `channel`.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn playing(&self, entity: u32, channel: i32) -> bool {
        self.dynamic.iter().any(|c| c.entity == entity && c.channel == channel)
    }

    /// `cl_gameplayfix_soundsmovewithentities 1`: sounds of entities
    /// follow them; `origins` gives each entity's place this frame.
    pub fn move_entities(&mut self, origins: &HashMap<u32, Vec3>) {
        for c in &mut self.dynamic {
            if let Some(&o) = origins.get(&c.entity) {
                c.origin = o;
            }
        }
    }

    /// `S_Update`: hear from `listener`; `audible` says whether a point is
    /// in the listener's PVS, for the occlusion.
    pub fn spatialize(&mut self, listener: Listener, audible: &dyn Fn(Vec3) -> bool) {
        self.listener = listener;
        let gains: Vec<[f32; MAX_SPEAKERS]> = self.dynamic.iter().chain(&self.statics).map(|c| self.gains(c, audible)).collect();
        for (c, g) in self.dynamic.iter_mut().chain(self.statics.iter_mut()).zip(gains) {
            c.gains = g;
        }
    }

    /// `SND_PickChannel`: `Some(Some(i))` replaces channel `i`,
    /// `Some(None)` adds one, `None` finds no room. An entity channel
    /// (1 to 127) replaces the entity's sound on it; else a free channel,
    /// else the one closest to its end among those that do not loop and,
    /// for sounds not of the view entity, are not the view entity's.
    fn pick_channel(&mut self, entity: u32, channel: i32) -> Option<Option<usize>> {
        if (1..=127).contains(&channel)
            && let Some(i) = self.dynamic.iter().position(|c| c.entity == entity && c.channel == channel)
        {
            return Some(Some(i));
        }
        if self.dynamic.len() < MAX_DYNAMIC_CHANNELS {
            return Some(None);
        }
        let mut best: Option<(usize, f64)> = None;
        for (i, c) in self.dynamic.iter().enumerate() {
            if c.entity == VIEW_ENTITY && entity != VIEW_ENTITY {
                continue;
            }
            if c.loops() {
                continue;
            }
            let left = c.sound.frames() as f64 - c.position;
            if best.is_none_or(|(_, b)| left < b) {
                best = Some((i, left));
            }
        }
        best.map(|(i, _)| Some(i))
    }

    /// `SND_Spatialize_WithSfx` without Pro Logic: the volume, `volume`
    /// and `mastervolume` applied and clamped to `snd_maxchannelvolume`;
    /// the view entity's sounds and those without attenuation at that
    /// volume times each speaker's ambient share; others fading linearly
    /// with distance (`snd_attenuation_exponent 1`), halved when
    /// occluded, and shared between the speakers by direction.
    fn gains(&self, c: &Channel, audible: &dyn Fn(Vec3) -> bool) -> [f32; MAX_SPEAKERS] {
        let speakers = self.speakers();
        let mut gains = [0.0; MAX_SPEAKERS];
        let s = &self.settings;
        let mut volume = c.volume;
        if c.is_static {
            volume *= s.static_volume;
        } else if let Some(v) = &s.channel_volumes
            && (0..8).contains(&c.channel)
        {
            // World, player or other entity, as `SND_Spatialize_WithSfx`.
            let player = c.entity == VIEW_ENTITY
                || (FIGURES..NET).contains(&c.entity)
                || (NET + 1..=NET + self.max_clients).contains(&c.entity);
            let class = if c.entity == WORLD { 0 } else if player { 1 } else { 2 };
            volume *= v[class][c.channel as usize];
        }
        volume *= s.volume;
        volume = volume.clamp(0.0, 10.0 * s.max_channel_volume);
        volume *= s.master_volume;
        volume = volume.min(s.max_channel_volume).max(0.0);
        if c.entity == VIEW_ENTITY || c.distfade == 0.0 {
            for (g, sp) in gains.iter_mut().zip(speakers) {
                *g = volume * sp.ambient;
            }
            return gains;
        }
        let to = c.origin - self.listener.origin;
        let dist = to.length();
        let mut intensity = volume * (1.0 - (dist * c.distfade).min(1.0));
        if intensity <= 0.0 {
            return gains;
        }
        if s.occlusion && !audible(c.origin) {
            intensity *= 0.5;
        }
        // `VectorNormalize` leaves a zero vector at zero length; the
        // headphone mode shortens it (`SPATIAL_LOG`), so sounds pan less.
        let mut dir = to.normalize_or_zero();
        if s.headphones {
            dir *= headphone_pan(dist);
        }
        let (forward, left) = (self.listener.forward, -self.listener.right);
        for (g, sp) in gains.iter_mut().zip(speakers) {
            // Exact at right angles, so the stereo ears stay alike.
            let (sin, cos) = sp.yaw.to_radians().sin_cos();
            let (sin, cos) = (if sin.abs() < 1e-6 { 0.0 } else { sin }, if cos.abs() < 1e-6 { 0.0 } else { cos });
            let dot = dir.dot(forward * cos + left * sin);
            *g = intensity * (dot * sp.dot_scale + sp.dot_bias).max(0.0);
        }
        gains
    }

    /// `S_PaintChannels`: add the next frames to `out`, interleaved, one
    /// sample per speaker of [`Mixer::speakers`] in its order (1.0 is
    /// full scale), then clamp. Each channel steps through its sound at
    /// its rate over the output rate, interpolating linearly; a looping
    /// one starts again at its loop start, the others end. A stereo
    /// sound gives each speaker its side ([`Side`]).
    #[cfg_attr(not(any(test, feature = "sound")), allow(dead_code))]
    pub fn mix(&mut self, out: &mut [f32]) {
        let speakers = self.speakers();
        let n = speakers.len();
        let frames = out.len() / n;
        let rate = self.rate as f64;
        let mut ended = Vec::new();
        for (i, c) in self.dynamic.iter_mut().chain(self.statics.iter_mut()).enumerate() {
            let sound = c.sound.clone();
            let total = sound.frames();
            if total == 0 {
                ended.push(i);
                continue;
            }
            let loop_start = if c.loops() { Some(sound.loop_start.unwrap_or(0)) } else { None };
            let step = sound.rate as f64 / rate;
            let channels = sound.channels as usize;
            let at = |frame: usize, k: usize| -> f32 { sound.samples[frame * channels + k.min(channels - 1)] as f32 / 32768.0 };
            let silent = c.gains == [0.0; MAX_SPEAKERS];
            for f in 0..frames {
                let index = c.position as usize;
                if index >= total {
                    match loop_start {
                        Some(start) => {
                            c.position = start as f64 + (c.position - total as f64) % (total - start).max(1) as f64;
                            continue;
                        }
                        None => break,
                    }
                }
                if !silent {
                    let frac = (c.position - index as f64) as f32;
                    let next = if index + 1 < total {
                        Some(index + 1)
                    } else {
                        loop_start
                    };
                    let sample = |k: usize| {
                        let a = at(index, k);
                        a + (next.map_or(0.0, |n| at(n, k)) - a) * frac
                    };
                    let (left, right) = (sample(0), sample(1));
                    let centre = (left + right) * 0.5;
                    for (i, sp) in speakers.iter().enumerate() {
                        let v = match sp.side {
                            Side::Left => left,
                            Side::Right => right,
                            Side::Centre => centre,
                        };
                        out[f * n + i] += v * c.gains[i];
                    }
                }
                c.position += step;
            }
            if loop_start.is_none() && c.position as usize >= total {
                ended.push(i);
            }
        }
        let dynamic = self.dynamic.len();
        for &i in ended.iter().rev() {
            if i < dynamic {
                self.dynamic.remove(i);
            } else {
                self.statics.remove(i - dynamic);
            }
        }
        // The music, at `bgmvolume` × `mastervolume`; paused at 0.
        let gain = self.settings.music_volume * self.settings.master_volume;
        // In stereo it goes to the speakers as a sound heard everywhere.
        if let (Some(track), true) = (&mut self.music, gain > 0.0) {
            self.music_buffer.clear();
            self.music_buffer.resize(frames * 2, 0.0);
            track.mix(&mut self.music_buffer, self.rate, gain);
            for (frame, music) in out.chunks_exact_mut(n).zip(self.music_buffer.chunks_exact(2)) {
                for (o, sp) in frame.iter_mut().zip(speakers) {
                    let v = match sp.side {
                        Side::Left => music[0],
                        Side::Right => music[1],
                        Side::Centre => (music[0] + music[1]) * 0.5,
                    };
                    *o += v * sp.ambient;
                }
            }
            if track.ended() {
                self.music = None;
            }
        }
        // `snd_swapstereo`: each left speaker with its right one.
        if self.settings.swap_stereo && n >= 2 {
            let pairs: &[(usize, usize)] = match n {
                8 => &[(0, 1), (2, 3), (6, 7)],
                4 | 6 => &[(0, 1), (2, 3)],
                _ => &[(0, 1)],
            };
            for frame in out.chunks_exact_mut(n) {
                for &(a, b) in pairs {
                    frame.swap(a, b);
                }
            }
        }
        for s in out.iter_mut() {
            *s = s.clamp(-1.0, 1.0);
        }
    }
}

/// The sounds loaded so far, by the name the game asks for (`sfx_t`
/// cache): a name not found is remembered as missing.
#[derive(Default)]
pub struct SoundCache {
    sounds: HashMap<String, Option<Arc<Sound>>>,
}

impl SoundCache {
    /// `S_PrecacheSound` then the sound, or `None` if it cannot load.
    pub fn get(&mut self, vfs: &rexuiz_assets::vfs::Vfs, name: &str) -> Option<Arc<Sound>> {
        self.sounds.entry(name.to_string()).or_insert_with(|| rexuiz_assets::sound::load(vfs, name).map(Arc::new)).clone()
    }
}

/// The mixer of the output device, shared by the window's games (the
/// device opens once, [`crate::audio_out::open`]).
pub type SharedMixer = Arc<std::sync::Mutex<Mixer>>;

/// A game's sound system: the game files, the sounds loaded, and the
/// mixer of the output device if one opened. Dropped (the game ends),
/// it stops every sound of the mixer.
pub struct Sounds {
    vfs: rexuiz_assets::vfs::Vfs,
    cache: SoundCache,
    mixer: Option<SharedMixer>,
    /// `cd remap` without a mixer (the mixer keeps its own).
    music_remap: Vec<String>,
}

impl Drop for Sounds {
    fn drop(&mut self) {
        if let Some(Ok(mut m)) = self.mixer.as_ref().map(|m| m.lock()) {
            m.clear();
        }
    }
}

/// `ambientsound`'s message (`svc_spawnstaticsound`): the volume as a
/// byte of `volume * 255` and the attenuation as one of `attenuation * 64`,
/// both truncated and wrapping past 255 (a volume of 1.4 plays at 0.4).
/// The client turns them back into `byte / 255` and, through
/// `S_StaticSound`'s `distfade = byte / (64 * snd_soundradius)`, `byte /
/// 64`.
pub fn ambient_bytes(volume: f32, attenuation: f32) -> (f32, f32) {
    let byte = |v: f32| (v as i32 & 255) as f32;
    (byte(volume * 255.0) / 255.0, byte(attenuation * 64.0) / 64.0)
}

impl Sounds {
    /// Plays on `mixer` (none: silently), from a new map
    /// (`S_StopAllSounds`), and loads `precache` (`S_PrecacheSound` at
    /// map load), so that the first shot does not wait for its sound,
    /// naming those not found; and `quiet` the same way, without naming
    /// them (sounds of packages a server may not have).
    /// The sounds of `cache` are already loaded (a new game: none; one
    /// built again: its own, nothing to decode twice).
    pub fn open_with(vfs: rexuiz_assets::vfs::Vfs, cache: SoundCache, mixer: Option<SharedMixer>, precache: &[&str], quiet: &[&str]) -> Self {
        if let Some(Ok(mut m)) = mixer.as_ref().map(|m| m.lock()) {
            m.clear();
        }
        // The game's `cd remap $g_cdtracks_remaplist` (`default.cfg`).
        let music_remap = crate::cvars::default("g_cdtracks_remaplist").map(|l| l.split_whitespace().map(str::to_string).collect()).unwrap_or_default();
        let mut sounds = Self { vfs, cache, mixer, music_remap };
        if sounds.mixer.is_some() {
            let missing: Vec<&str> = precache.iter().copied().filter(|name| sounds.cache.get(&sounds.vfs, name).is_none()).collect();
            if !missing.is_empty() {
                eprintln!("sounds not found: {}", missing.join(", "));
            }
            for name in quiet {
                sounds.cache.get(&sounds.vfs, name);
            }
        }
        sounds
    }

    /// Its game files and the sounds loaded, for a game built again
    /// ([`Sounds::open_with`]); it keeps none and plays nothing after.
    pub fn take_parts(&mut self) -> (rexuiz_assets::vfs::Vfs, SoundCache) {
        (std::mem::take(&mut self.vfs), std::mem::take(&mut self.cache))
    }

    /// Its game files given back (a rebuild that failed).
    pub fn put_files(&mut self, vfs: rexuiz_assets::vfs::Vfs) {
        self.vfs = vfs;
    }

    /// `sound` or `pointsound`: see [`Mixer::start`]. A sound not found
    /// plays nothing.
    pub fn play(&mut self, entity: u32, channel: i32, name: &str, origin: Vec3, volume: f32, attenuation: f32) {
        let Some(mixer) = &self.mixer else { return };
        let Some(sound) = self.cache.get(&self.vfs, name) else { return };
        if let Ok(mut m) = mixer.lock() {
            m.start(entity, channel, sound, origin, volume, attenuation);
        }
    }

    /// `ambientsound`: see [`Mixer::start_static`], with the volume and
    /// attenuation as [`ambient_bytes`] sends them.
    pub fn play_static(&mut self, name: &str, origin: Vec3, volume: f32, attenuation: f32) {
        let (volume, attenuation) = ambient_bytes(volume, attenuation);
        let Some(mixer) = &self.mixer else { return };
        let Some(sound) = self.cache.get(&self.vfs, name) else { return };
        if let Ok(mut m) = mixer.lock() {
            m.start_static(sound, origin, volume, attenuation);
        }
    }

    /// [`Self::play_static`] with the volume and attenuation as given,
    /// already rounded as a server sends them.
    pub fn play_static_exact(&mut self, name: &str, origin: Vec3, volume: f32, attenuation: f32) {
        let Some(mixer) = &self.mixer else { return };
        let Some(sound) = self.cache.get(&self.vfs, name) else { return };
        if let Ok(mut m) = mixer.lock() {
            m.start_static(sound, origin, volume, attenuation);
        }
    }

    /// `cl.maxclients`, for [`Settings::channel_volumes`].
    pub fn set_max_clients(&mut self, max_clients: u32) {
        if let Some(Ok(mut m)) = self.mixer.as_ref().map(|m| m.lock()) {
            m.max_clients = max_clients;
        }
    }

    /// A `cd` command for the music ([`crate::music::command`]), its
    /// tracks found in the game's files.
    /// Without a device the track is only looked for and named, which a
    /// headless run reports.
    pub fn music(&mut self, cd: crate::music::Cd) {
        match &self.mixer {
            Some(mixer) => {
                if let Ok(mut m) = mixer.lock() {
                    crate::music::command(&mut m, &self.vfs, cd);
                }
            }
            None => {
                if let crate::music::Cd::Remap(names) = &cd {
                    self.music_remap.clone_from(names);
                }
                if let crate::music::Cd::Play { name, .. } = &cd {
                    match crate::music::find(&self.vfs, name, &self.music_remap) {
                        Some(path) => println!("music: {path} (no sound device)"),
                        None => println!("music: could not load track {name}"),
                    }
                }
            }
        }
    }

    /// Mount a package downloaded during the game (the radio's).
    pub fn mount_pk3(&mut self, path: &std::path::Path) {
        if let Err(e) = self.vfs.mount_pk3(path) {
            eprintln!("cannot mount {}: {e:#}", path.display());
        }
    }

    /// The game's files, the downloaded packages included.
    pub fn files(&self) -> &rexuiz_assets::vfs::Vfs {
        &self.vfs
    }

    /// Whether the game's files hold `name`, as a track is looked for.
    pub fn has_music(&self, name: &str) -> bool {
        crate::music::find(&self.vfs, name, &[]).is_some()
    }

    /// `radio_read`'s `cvar_clientsettemp("bgmvolume", volume * 0.1)`: a
    /// muted music made audible for the radio, until the settings change.
    pub fn raise_muted_music(&mut self) {
        if let Some(Ok(mut m)) = self.mixer.as_ref().map(|m| m.lock())
            && m.settings.music_volume <= 0.0
        {
            m.settings.music_volume = m.settings.volume * 0.1;
        }
    }

    /// [`Mixer::stop`].
    pub fn stop(&mut self, entity: u32, channel: i32) {
        if let Some(mixer) = &self.mixer
            && let Ok(mut m) = mixer.lock()
        {
            m.stop(entity, channel);
        }
    }

    /// [`Mixer::move_entities`].
    pub fn move_entities(&mut self, origins: &HashMap<u32, Vec3>) {
        if let Some(mixer) = &self.mixer
            && let Ok(mut m) = mixer.lock()
        {
            m.move_entities(origins);
        }
    }

    /// [`Mixer::spatialize`] for this frame.
    pub fn update(&mut self, listener: Listener, audible: &dyn Fn(Vec3) -> bool) {
        if let Some(mixer) = &self.mixer
            && let Ok(mut m) = mixer.lock()
        {
            m.spatialize(listener, audible);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frames: usize, rate: u32, loop_start: Option<usize>) -> Arc<Sound> {
        Arc::new(Sound { rate, channels: 1, samples: vec![16384; frames], loop_start })
    }

    fn listener() -> Listener {
        Listener { origin: Vec3::ZERO, forward: Vec3::X, right: Vec3::NEG_Y }
    }

    #[test]
    fn the_view_entitys_sounds_play_at_full_volume_in_both_ears() {
        let mut m = Mixer::new(100, Settings::default());
        m.start(VIEW_ENTITY, CHAN_WEAPON, tone(10, 100, None), Vec3::new(5000.0, 0.0, 0.0), VOL_BASE, ATTN_NORM);
        m.spatialize(listener(), &|_| true);
        let mut out = vec![0.0; 4];
        m.mix(&mut out);
        // 0.5 (the sample) * 0.7 (`VOL_BASE`) * 0.5 (`volume`).
        assert!(out.iter().all(|&s| (s - 0.175).abs() < 1e-6), "{out:?}");
    }

    #[test]
    fn sounds_fade_with_distance_and_pan_to_their_side() {
        let mut m = Mixer::new(100, Settings::default());
        // `ATTN_NORM` over `snd_soundradius` 1200: silent from 2400 units.
        for (x, expected) in [(0.0, 1.0), (1200.0, 0.5), (2400.0, 0.0), (3000.0, 0.0)] {
            m.clear();
            m.start(WORLD, CHAN_AUTO, tone(10, 100, None), Vec3::new(x, 0.0, 0.0), 1.0, ATTN_NORM);
            m.spatialize(listener(), &|_| true);
            let g = m.dynamic[0].gains;
            // Straight ahead, or at the listener: half to each ear.
            assert!((g[0] - 0.5 * expected * 0.5).abs() < 1e-6 && g[0] == g[1], "{x}: {g:?}");
        }
        // To the right (-Y): all in the right ear.
        m.clear();
        m.start(WORLD, CHAN_AUTO, tone(10, 100, None), Vec3::new(0.0, -600.0, 0.0), 1.0, ATTN_NORM);
        m.spatialize(listener(), &|_| true);
        let g = m.dynamic[0].gains;
        assert!(g[0].abs() < 1e-6 && (g[1] - 0.5 * 0.75).abs() < 1e-6, "{g:?}");
        // Out of the PVS: halved.
        m.spatialize(listener(), &|_| false);
        assert!((m.dynamic[0].gains[1] - 0.5 * 0.75 * 0.5).abs() < 1e-6);
    }

    #[test]
    fn headphones_pan_less_and_channels_have_their_volume() {
        // A sound 600 units to the right: 0.95 to 0.7 of the side kept,
        // ln(600) between ln(100) and ln(10000): 0.95 - 0.25 × 0.389.
        let pan = headphone_pan(600.0);
        assert!((pan - (0.7 + 0.25 * (1.0 - (600.0f32 / 100.0).ln() / 100.0f32.ln()))).abs() < 1e-5, "{pan}");
        let mut m = Mixer::new(100, Settings { headphones: true, ..Settings::default() });
        m.start(WORLD, CHAN_AUTO, tone(10, 100, None), Vec3::new(0.0, -600.0, 0.0), 1.0, ATTN_NORM);
        m.spatialize(listener(), &|_| true);
        let g = m.dynamic[0].gains;
        assert!(g[0] > 0.0 && g[1] > g[0], "{g:?}");
        // Per channel: the view entity is a player; weapons (1) at half.
        let mut v = [[1.0; 8]; 3];
        v[1][1] = 0.5;
        let mut m = Mixer::new(100, Settings { channel_volumes: Some(v), ..Settings::default() });
        m.start(VIEW_ENTITY, CHAN_WEAPON, tone(10, 100, None), Vec3::ZERO, 1.0, ATTN_NORM);
        m.start(WORLD, CHAN_WEAPON, tone(10, 100, None), Vec3::ZERO, 1.0, ATTN_NONE);
        m.spatialize(listener(), &|_| true);
        assert_eq!(m.dynamic[0].gains[0], 0.25);
        assert_eq!(m.dynamic[1].gains[0], 0.5);
    }

    #[test]
    fn stereo_swaps_or_becomes_mono() {
        // Mono: one output, every sound at full intensity.
        let mut m = Mixer::new(100, Settings { volume: 1.0, swap_stereo: true, ..Settings::default() });
        m.start(WORLD, CHAN_AUTO, tone(10, 100, None), Vec3::new(0.0, -600.0, 0.0), 1.0, ATTN_NORM);
        m.spatialize(listener(), &|_| true);
        let mut out = vec![0.0; 4];
        m.mix(&mut out);
        // Heard on the right, played on the left.
        assert!(out[0] > 0.0 && out[1].abs() < 1e-6, "{out:?}");
        m.settings = Settings { volume: 1.0, channels: 1, ..Settings::default() };
        m.spatialize(listener(), &|_| true);
        assert_eq!(m.speakers().len(), 1);
        let mut out = vec![0.0; 2];
        m.mix(&mut out);
        assert!(out[0] > 0.0 && out[0] == out[1], "{out:?}");
    }

    #[test]
    fn surround_speakers_hear_sounds_from_their_direction() {
        let mut m = Mixer::new(100, Settings { volume: 1.0, channels: 8, ..Settings::default() });
        assert_eq!(m.speakers().len(), 8);
        let gains_from = |m: &mut Mixer, at: Vec3| {
            m.clear();
            m.start(WORLD, CHAN_AUTO, tone(10, 100, None), at, 1.0, ATTN_NORM);
            m.spatialize(listener(), &|_| true);
            m.dynamic[0].gains
        };
        let loudest = |g: [f32; 8]| (0..8).max_by(|&a, &b| g[a].total_cmp(&g[b])).unwrap();
        // ALSA order: FL FR RL RR FC LFE SL SR. Facing +X, left is +Y.
        assert_eq!(loudest(gains_from(&mut m, Vec3::new(100.0, 0.0, 0.0))), 4);
        assert_eq!(loudest(gains_from(&mut m, Vec3::new(-100.0, 100.0, 0.0))), 2);
        assert_eq!(loudest(gains_from(&mut m, Vec3::new(-100.0, -100.0, 0.0))), 3);
        assert_eq!(loudest(gains_from(&mut m, Vec3::new(0.0, 100.0, 0.0))), 6);
        assert_eq!(loudest(gains_from(&mut m, Vec3::new(0.0, -100.0, 0.0))), 7);
        // Behind: the rear speakers alike, nothing from the front centre
        // beyond its bias; the LFE silent.
        let g = gains_from(&mut m, Vec3::new(-100.0, 0.0, 0.0));
        assert!((g[2] - g[3]).abs() < 1e-6 && g[2] > g[0] && g[4] < g[2] && g[5] == 0.0, "{g:?}");
        // Turning the listener turns the sound: ahead of a listener
        // facing +Y, it is on the front centre.
        m.clear();
        m.start(WORLD, CHAN_AUTO, tone(10, 100, None), Vec3::new(0.0, 100.0, 0.0), 1.0, ATTN_NORM);
        m.spatialize(Listener { origin: Vec3::ZERO, forward: Vec3::Y, right: Vec3::X }, &|_| true);
        assert_eq!(loudest(m.dynamic[0].gains), 4);
        // A stereo sound: left on the left speakers, mean on the centre.
        m.clear();
        let stereo = Arc::new(Sound { rate: 100, channels: 2, samples: vec![16384, 0, 16384, 0], loop_start: None });
        m.start(VIEW_ENTITY, CHAN_AUTO, stereo, Vec3::ZERO, 1.0, ATTN_NONE);
        let mut out = vec![0.0; 8];
        m.mix(&mut out);
        assert!(out[0] > 0.0 && out[1] == 0.0 && out[2] > 0.0 && out[3] == 0.0 && out[4] > 0.0 && out[4] < out[0] && out[5] == 0.0, "{out:?}");
        // A device of 2 channels keeps it stereo; 5 channels give 4.0.
        m.device_channels = 2;
        assert_eq!(m.speakers().len(), 2);
        m.device_channels = 8;
        m.settings.channels = 5;
        assert_eq!(m.speakers().len(), 4);
    }

    #[test]
    fn the_device_order_follows_the_system() {
        // Standard order: the centre (ALSA's 4) and LFE (5) come third
        // and fourth.
        let standard = device_order(8, 1);
        assert_eq!(&standard[..6], &[0, 1, 4, 5, 2, 3]);
        assert_eq!(device_order(8, 2), std::array::from_fn(|i| i));
        assert_eq!(device_order(4, 1), std::array::from_fn(|i| i));
        assert_eq!(device_order(6, 0)[2] == 2, alsa_order_by_default());
    }

    #[test]
    fn an_entity_channel_replaces_its_sound_and_auto_channels_add_up() {
        let mut m = Mixer::new(100, Settings::default());
        m.start(VIEW_ENTITY, CHAN_WEAPON, tone(10, 100, None), Vec3::ZERO, 1.0, ATTN_NORM);
        m.start(VIEW_ENTITY, CHAN_WEAPON, tone(20, 100, None), Vec3::ZERO, 1.0, ATTN_NORM);
        assert_eq!(m.dynamic.len(), 1);
        assert_eq!(m.dynamic[0].sound.frames(), 20);
        m.start(VIEW_ENTITY, CHAN_AUTO, tone(10, 100, None), Vec3::ZERO, 1.0, ATTN_NORM);
        m.start(VIEW_ENTITY, CHAN_AUTO, tone(10, 100, None), Vec3::ZERO, 1.0, ATTN_NORM);
        assert_eq!(m.dynamic.len(), 3);
        m.stop(VIEW_ENTITY, CHAN_WEAPON);
        assert!(!m.playing(VIEW_ENTITY, CHAN_WEAPON));
    }

    #[test]
    fn ambient_sounds_send_bytes_that_wrap() {
        assert_eq!(ambient_bytes(0.7, ATTN_STATIC), (178.0 / 255.0, 3.0));
        // `target_speaker` rain at `volume 2`: 357 wraps to 101.
        assert_eq!(ambient_bytes(1.4, 0.5).0, 101.0 / 255.0);
        // `atten 3.9`: 249.6 truncates to 249.
        assert_eq!(ambient_bytes(0.7, 3.9).1, 249.0 / 64.0);
    }

    #[test]
    fn sounds_resample_end_and_loop() {
        // A 50 Hz sound of 4 frames lasts 8 frames at 100 Hz, its values
        // interpolated between samples.
        let mut m = Mixer::new(100, Settings { volume: 1.0, ..Settings::default() });
        let ramp = Arc::new(Sound { rate: 50, channels: 1, samples: vec![0, 8192, 16384, 24576], loop_start: None });
        m.start(VIEW_ENTITY, CHAN_AUTO, ramp.clone(), Vec3::ZERO, 1.0, ATTN_NONE);
        let mut out = vec![0.0; 20];
        m.mix(&mut out);
        let left: Vec<f32> = out.iter().step_by(2).copied().collect();
        let expected = [0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.375, 0.0, 0.0];
        assert!(left.iter().zip(expected).all(|(a, b)| (a - b).abs() < 1e-6), "{left:?}");
        assert!(m.dynamic.is_empty());
        // A looping one goes on from its loop start.
        let looped = Arc::new(Sound { loop_start: Some(2), ..(*ramp).clone() });
        m.start(VIEW_ENTITY, CHAN_AUTO, looped, Vec3::ZERO, 1.0, ATTN_NONE);
        let mut out = vec![0.0; 40];
        m.mix(&mut out);
        assert_eq!(m.dynamic.len(), 1);
        assert!(out[30..].iter().any(|&s| s > 0.4));
        // Ambient sounds always loop.
        m.clear();
        m.start_static(tone(4, 100, None), Vec3::ZERO, 1.0, ATTN_STATIC);
        let mut out = vec![0.0; 40];
        m.mix(&mut out);
        assert_eq!(m.statics.len(), 1);
    }

    #[test]
    fn the_mix_clamps_to_full_scale() {
        let mut m = Mixer::new(100, Settings { volume: 1.0, ..Settings::default() });
        for _ in 0..4 {
            m.start(VIEW_ENTITY, CHAN_AUTO, tone(10, 100, None), Vec3::ZERO, 1.0, ATTN_NONE);
        }
        let mut out = vec![0.0; 4];
        m.mix(&mut out);
        assert!(out.iter().all(|&s| s == 1.0));
    }
}
