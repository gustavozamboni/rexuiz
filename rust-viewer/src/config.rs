//! The viewer's saved settings: the player, the view, the mouse, the key
//! binds, the display and the graphics, kept in
//! `~/.rexuiz/data/rexuiz-viewer.cfg` in DarkPlaces' syntax (`seta NAME
//! "VALUE"`, `bind KEY "COMMAND"`), under DarkPlaces' cvar names where
//! there is one.
//!
//! The file is the viewer's own: DarkPlaces writes the game's
//! `config.cfg` itself, so the viewer never writes there. When the
//! viewer's file does not exist yet, the player's name and colours, the
//! field of view and the mouse settings are taken from `config.cfg` once
//! ([`IMPORTED`]; nothing else of it is read: not the binds, whose key
//! names follow the keyboard's layout there, nor `_cl_id`).
//!
//! Keys are bound by their place on the keyboard, named as on a QWERTY
//! keyboard (`w` is the key left of `e`, Z on an AZERTY keyboard), so the
//! default binds fall under the same fingers on every layout.

use std::collections::BTreeMap;
use std::path::PathBuf;
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

/// The cvars taken from the game's `config.cfg` when the viewer's own
/// file does not exist.
pub const IMPORTED: [&str; 6] = ["_cl_name", "_cl_color", "fov", "sensitivity", "m_pitch", "m_yaw"];

/// The settings, with DarkPlaces' defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// `_cl_name`: the name shown to the other players, colour codes
    /// allowed ("player").
    pub name: String,
    /// `_cl_color`: shirt × 16 + pants, each 0 to 15 (0).
    pub color: i32,
    /// `fov`: the horizontal field of view in degrees of a 4:3 screen, 1
    /// to 170 (90); wider screens see more at the sides.
    pub fov: f32,
    /// The zoom ([`crate::zoom`]): `cl_zoomfactor` (5), `cl_zoomspeed`
    /// (3.5), `cl_zoomsensitivity` (0), and `cl_nex_secondary_zoom_disable`
    /// (0: the Nex's secondary fire zooms).
    pub zoom_factor: f32,
    pub zoom_speed: f32,
    pub zoom_sensitivity: f32,
    pub nex_zoom_disabled: bool,
    /// `sensitivity`: the mouse's speed multiplier (3).
    pub sensitivity: f32,
    /// `m_yaw`, `m_pitch`: degrees turned per mouse count and unit of
    /// sensitivity (0.022); a negative `m_pitch` inverts the mouse.
    pub m_yaw: f32,
    pub m_pitch: f32,
    /// The binds: DarkPlaces key name ([`key_name`]) to console command.
    pub binds: BTreeMap<String, String>,
    /// `vid_fullscreen` (0).
    pub fullscreen: bool,
    /// `vid_width`, `vid_height` and `vid_refreshrate` (millihertz here)
    /// of the fullscreen mode; 0 by 0 keeps the desktop's (the default).
    pub fullscreen_mode: Option<(u32, u32, u32)>,
    /// `viewer_window_width` and `_height`: the window's size, pixels
    /// (none: the system's choice).
    pub window_size: Option<(u32, u32)>,
    /// `gl_picmip`, `gl_picmip_world` (0), `mod_q3bsp_nolightmaps` (0),
    /// `r_sky` (1), `gl_texture_anisotropy` (1).
    pub quality: crate::render::Quality,
    /// `cl_particles` (1), `cl_decals` (1).
    pub particles: bool,
    pub decals: bool,
    /// `cl_hitsound` (1): play `misc/hit.wav` when you hurt someone.
    pub hit_sound: bool,
    /// `viewer_gyro` (1): aim by turning the phone ([`crate::gyro`];
    /// Android only), `viewer_gyro_sensitivity` (1: the view turns as
    /// much as the phone), `viewer_gyro_invert` (0: tilting the top edge
    /// back looks up).
    pub gyro: bool,
    pub gyro_sensitivity: f32,
    pub gyro_invert: bool,
    /// `viewer_vibrate` (1): the phone vibrates when you are hit
    /// ([`crate::haptics`]; Android only). 0 turns it off.
    pub vibrate: bool,
    /// `viewer_joycon_sensitivity` (1: the view turns as much as the
    /// Joy-Con, [`crate::joycon`]), `viewer_joycon_invert` (0: lifting
    /// the tip looks up) and `viewer_joycon_axis` ("1 0 0": the body axis
    /// the Joy-Con points along, x y z; Home sets it to the one pointing
    /// up). Set the sensitivity to 0.1 and do not connect to aim with the
    /// sticks only; the Joy-Cons are Android only for now.
    pub joycon_sensitivity: f32,
    pub joycon_invert: bool,
    pub joycon_axis: [f32; 3],
    /// `viewer_joycon_pointer` (1): the speed of the pointer a Joy-Con
    /// moves in the menus (0.1 to 10).
    pub joycon_pointer: f32,
    /// `viewer_update_check` (1): ask GitHub for a newer release at
    /// launch, and offer it in the main menu ([`crate::update`]); 0 never
    /// asks.
    pub update_check: bool,
    /// `viewer_update_url` ([`crate::update::LATEST`], GitHub's newest
    /// release): where the release's files are; for trials against a
    /// local server.
    pub update_url: String,
    /// The game's other cvars the player set (lower case names), over the
    /// game's defaults ([`crate::cvars`]): saved as they are, read with
    /// [`Config::game_cvar`].
    pub game: BTreeMap<String, String>,
    /// The weapon model choices, by [`WEAPON_MODEL_CVARS`] (all 0, the
    /// game's defaults): which DLC each loads, [`Config::client_dlcs`].
    pub weapon_models: [i32; 8],
    /// `viewer_binds_version`: the default binds the file was written
    /// with ([`BINDS_VERSION`]); 1 when the file does not say.
    pub binds_version: u32,
}

/// The default binds' version: 2 added chat (`t` `messagemode`, `y` and
/// `z` `messagemode2`) and moved the third person from `t` to `h`; 5
/// added the game's `m` `radar` (the big team radar).
pub const BINDS_VERSION: u32 = 6;

/// The voice messages (`cmd voice NAME`, `player_sound_voice_message`)
/// on the keypad's digits 1 to 7: the taunt, heard by everyone (and its
/// animation), the team's calls, and `teamshoot`, heard by the teammate
/// who last shot you. These are the names the game code accepts
/// (`PLAYER_SOUND_VOICE_ALL`); others answer "Invalid voice". Version 6
/// of the binds.
pub const VOICE_BINDS: [(&str, &str); 7] = [
    ("KP_END", "cmd voice taunt"),
    ("KP_DOWNARROW", "cmd voice attack"),
    ("KP_PGDN", "cmd voice attackinfive"),
    ("KP_LEFTARROW", "cmd voice meet"),
    ("KP_5", "cmd voice seenflag"),
    ("KP_RIGHTARROW", "cmd voice needhelp"),
    ("KP_HOME", "cmd voice teamshoot"),
];

impl Default for Config {
    fn default() -> Self {
        Self {
            name: "player".into(),
            color: 0,
            fov: 90.0,
            zoom_factor: 5.0,
            zoom_speed: 3.5,
            zoom_sensitivity: 0.0,
            nex_zoom_disabled: false,
            sensitivity: 3.0,
            m_yaw: 0.022,
            m_pitch: 0.022,
            binds: default_binds(),
            fullscreen: false,
            fullscreen_mode: None,
            window_size: None,
            quality: crate::render::Quality::default(),
            particles: true,
            decals: true,
            hit_sound: true,
            gyro: true,
            gyro_sensitivity: 1.0,
            gyro_invert: false,
            vibrate: true,
            joycon_sensitivity: 1.0,
            joycon_invert: false,
            joycon_axis: [1.0, 0.0, 0.0],
            joycon_pointer: 1.0,
            weapon_models: [0; 8],
            update_check: true,
            update_url: crate::update::LATEST.to_string(),
            game: BTreeMap::new(),
            binds_version: BINDS_VERSION,
        }
    }
}

/// The game's default binds (`defaultNexuiz.cfg`) that the viewer runs,
/// plus the viewer's own: `noclip` (fly), `chase_active` (third person),
/// `r_overbright` and `r_lightingonly` cycles, `r_culling`.
pub fn default_binds() -> BTreeMap<String, String> {
    let mut b: Vec<(&str, &str)> = vec![
        ("w", "+forward"),
        ("s", "+back"),
        ("a", "+moveleft"),
        ("d", "+moveright"),
        ("UPARROW", "+forward"),
        ("DOWNARROW", "+back"),
        ("LEFTARROW", "+moveleft"),
        ("RIGHTARROW", "+moveright"),
        ("SPACE", "+jump"),
        ("ENTER", "+jump"),
        ("SHIFT", "+crouch"),
        ("CTRL", "+speed"),
        ("MOUSE1", "+attack"),
        ("MOUSE2", "+attack2"),
        ("MOUSE3", "+zoom"),
        ("MOUSE4", "weaplast"),
        ("MOUSE5", "+hook"),
        ("MWHEELUP", "weapnext"),
        ("MWHEELDOWN", "weapprev"),
        ("q", "weaplast"),
        ("e", "+hook"),
        ("f", "+use"),
        ("r", "reload"),
        ("g", "dropweapon"),
        ("BACKSPACE", "dropweapon"),
        ("TAB", "+showscores"),
        ("0", "impulse 14"),
        ("n", "noclip"),
        ("t", "messagemode"),
        ("m", "radar"),
        ("y", "messagemode2"),
        ("z", "messagemode2"),
        ("h", "chase_active toggle"),
        ("o", "r_overbright cycle"),
        ("l", "r_lightingonly toggle"),
        ("v", "r_culling toggle"),
    ];
    // Android: played with a keyboard and no mouse (the gyroscope aims),
    // so firing gets keys too.
    if cfg!(target_os = "android") {
        b.extend([("ALT", "+attack"), ("c", "+attack2")]);
        b.extend(JOYCON_BINDS);
    }
    b.extend(FUNCTION_KEY_BINDS);
    b.extend(VOICE_BINDS);
    let digits: Vec<(String, String)> = (1..=9).map(|n| (n.to_string(), format!("impulse {n}"))).collect();
    let mut out: BTreeMap<String, String> = b.drain(..).map(|(k, c)| (k.to_string(), c.to_string())).collect();
    out.extend(digits);
    out
}

/// The Switch 2 Joy-Cons' default binds ([`crate::joycon`], Android):
/// one right Joy-Con plays alone (ZR fires, its stick moves), a left one
/// adds a second stick and the d-pad. Plus and Minus open the menu and
/// Home recentres the aim: they cannot be bound.
pub const JOYCON_BINDS: [(&str, &str); 24] = [
    ("JOY_ZR", "+attack"),
    ("JOY_R", "+attack2"),
    ("JOY_A", "+jump"),
    ("JOY_B", "+crouch"),
    ("JOY_X", "weapnext"),
    ("JOY_Y", "weapprev"),
    ("JOY_RSTICK", "reload"),
    ("JOY_C", "+zoom"),
    ("JOY_R_UP", "+forward"),
    ("JOY_R_DOWN", "+back"),
    ("JOY_R_LEFT", "+moveleft"),
    ("JOY_R_RIGHT", "+moveright"),
    ("JOY_ZL", "+attack2"),
    ("JOY_L", "+zoom"),
    ("JOY_LSTICK", "+speed"),
    ("JOY_UP", "weapnext"),
    ("JOY_DOWN", "weapprev"),
    ("JOY_LEFT", "weaplast"),
    ("JOY_RIGHT", "reload"),
    ("JOY_CAPTURE", "+showscores"),
    ("JOY_L_UP", "+forward"),
    ("JOY_L_DOWN", "+back"),
    ("JOY_L_LEFT", "+moveleft"),
    ("JOY_L_RIGHT", "+moveright"),
];

/// The game's weapon model cvars (`rexuiz.pk3`'s defaults all 0), in the
/// order of [`Config::weapon_models`]: `cl_oldnexmodel` (-1 Xonotic, 0
/// default, 1 classic, 2 Nexuiz 1.1), `cl_lasermodel` (1 Xonotic),
/// `cl_glmodel`, `cl_rlmodel` (2 QuanRL), `cl_hagarmodel` (1 Xonotic, -1
/// Nexuiz 2.3), `cl_sgmodel`, `cl_uzimodel` (-1 Nexuiz 2.3, -2 1.1),
/// `cl_electromodel` (-1 Nexuiz 2.3).
pub const WEAPON_MODEL_CVARS: [&str; 8] = ["cl_oldnexmodel", "cl_lasermodel", "cl_glmodel", "cl_rlmodel", "cl_hagarmodel", "cl_sgmodel", "cl_uzimodel", "cl_electromodel"];

/// The game's function keys (`rexuiz-extra.cfg`); F9 is unbound there.
/// Fullscreen is Alt+Enter, F11 being the game's `disconnect`.
pub const FUNCTION_KEY_BINDS: [(&str, &str); 11] = [
    ("F1", "vyes"),
    ("F2", "vno"),
    ("F3", "spec"),
    ("F4", "ready"),
    ("F5", "menu_showteamselect"),
    ("F6", "team_auto"),
    ("F7", "quicksave"),
    ("F8", "quickload"),
    ("F10", "quit"),
    ("F11", "disconnect"),
    ("F12", "screenshot"),
];

/// The game's aliases the binds use (`rexuiz-extra.cfg`), as the server
/// commands they send (`cmd X` sends `X`); the words typed after one go
/// after its last command (`vcall gotomap NAME`, `$*`). The menu and local ones
/// (`menu_showteamselect`, `screenshot`, `quit`, `disconnect`,
/// `quickload`) are the shell's own.
pub fn alias(name: &str) -> Option<&'static [&'static str]> {
    Some(match name {
        "vyes" => &["vote yes"],
        "vno" => &["vote no"],
        "vhelp" => &["vote help"],
        "vstatus" => &["vote status"],
        "vcall" => &["vote call"],
        "vstop" => &["vote stop"],
        "vmaster" => &["vote master"],
        "vlogin" => &["vote login"],
        "vdo" => &["vote do"],
        "vdontcare" => &["vote dontcare"],
        "spec" => &["spectate"],
        "ready" => &["ready"],
        "team_auto" => &["selectteam auto", "join"],
        "quicksave" => &["quicksave"],
        _ => return None,
    })
}

/// The commands the menus offer to bind, with what they do.
pub const BINDABLE: [(&str, &str); 48] = [
    ("+forward", "Move forward"),
    ("+back", "Move back"),
    ("+moveleft", "Strafe left"),
    ("+moveright", "Strafe right"),
    ("+jump", "Jump"),
    ("+crouch", "Crouch"),
    ("+speed", "Walk faster (flying)"),
    ("+attack", "Fire"),
    ("+attack2", "Secondary fire"),
    ("+zoom", "Zoom"),
    ("+hook", "Grappling hook"),
    ("+use", "Use"),
    // Also melee, where the server sets g_balance_melee and
    // g_balance_melee_button_reload (Rexuiz's default): there is no
    // melee command.
    ("reload", "Reload / melee"),
    ("weapnext", "Next weapon"),
    ("weapprev", "Previous weapon"),
    ("weaplast", "Last weapon"),
    ("dropweapon", "Drop weapon"),
    ("impulse 1", "Weapon 1"),
    ("impulse 2", "Weapon 2"),
    ("impulse 3", "Weapon 3"),
    ("impulse 4", "Weapon 4"),
    ("impulse 5", "Weapon 5"),
    ("impulse 6", "Weapon 6"),
    ("impulse 7", "Weapon 7"),
    ("impulse 8", "Weapon 8"),
    ("impulse 9", "Weapon 9"),
    ("+showscores", "Scores"),
    ("radar", "Big radar"),
    ("cmd voice taunt", "Taunt"),
    ("cmd voice attack", "Voice: attack"),
    ("cmd voice attackinfive", "Voice: attack in five"),
    ("cmd voice meet", "Voice: meet here"),
    ("cmd voice seenflag", "Voice: flag seen"),
    ("cmd voice needhelp", "Voice: need help"),
    ("cmd voice teamshoot", "Voice: stop shooting me"),
    ("messagemode", "Chat"),
    ("messagemode2", "Team chat"),
    ("vyes", "Vote yes"),
    ("vno", "Vote no"),
    ("spec", "Spectate"),
    ("ready", "Ready"),
    ("menu_showteamselect", "Team selection"),
    ("team_auto", "Join the best team"),
    ("quicksave", "Quick save"),
    ("quickload", "Quick load"),
    ("screenshot", "Screenshot"),
    ("disconnect", "Disconnect"),
    ("quit", "Quit"),
];

/// The viewer's own commands the menus offer to bind.
pub const VIEWER_BINDABLE: [(&str, &str); 6] = [
    ("impulse 14", "Superweapons"),
    ("noclip", "Fly / walk (single player)"),
    ("chase_active toggle", "Third person"),
    ("r_overbright cycle", "Brightness"),
    ("r_lightingonly toggle", "Lighting only"),
    ("r_culling toggle", "Visibility culling"),
];

/// DarkPlaces' name of a key, by its place on the keyboard (QWERTY
/// names); `None` for keys that cannot be bound (Esc opens the menu).
pub fn key_name(code: KeyCode) -> Option<String> {
    use KeyCode::*;
    let letter = |c: char| Some(c.to_string());
    Some(match code {
        KeyA => return letter('a'),
        KeyB => return letter('b'),
        KeyC => return letter('c'),
        KeyD => return letter('d'),
        KeyE => return letter('e'),
        KeyF => return letter('f'),
        KeyG => return letter('g'),
        KeyH => return letter('h'),
        KeyI => return letter('i'),
        KeyJ => return letter('j'),
        KeyK => return letter('k'),
        KeyL => return letter('l'),
        KeyM => return letter('m'),
        KeyN => return letter('n'),
        KeyO => return letter('o'),
        KeyP => return letter('p'),
        KeyQ => return letter('q'),
        KeyR => return letter('r'),
        KeyS => return letter('s'),
        KeyT => return letter('t'),
        KeyU => return letter('u'),
        KeyV => return letter('v'),
        KeyW => return letter('w'),
        KeyX => return letter('x'),
        KeyY => return letter('y'),
        KeyZ => return letter('z'),
        Digit0 => "0",
        Digit1 => "1",
        Digit2 => "2",
        Digit3 => "3",
        Digit4 => "4",
        Digit5 => "5",
        Digit6 => "6",
        Digit7 => "7",
        Digit8 => "8",
        Digit9 => "9",
        Space => "SPACE",
        Tab => "TAB",
        Enter => "ENTER",
        Backspace => "BACKSPACE",
        ShiftLeft | ShiftRight => "SHIFT",
        ControlLeft | ControlRight => "CTRL",
        AltLeft | AltRight => "ALT",
        ArrowUp => "UPARROW",
        ArrowDown => "DOWNARROW",
        ArrowLeft => "LEFTARROW",
        ArrowRight => "RIGHTARROW",
        Insert => "INS",
        Delete => "DEL",
        Home => "HOME",
        End => "END",
        PageUp => "PGUP",
        PageDown => "PGDN",
        Backquote => "`",
        Minus => "-",
        Equal => "=",
        BracketLeft => "[",
        BracketRight => "]",
        Backslash => "\\",
        Semicolon => "SEMICOLON",
        Quote => "'",
        Comma => ",",
        Period => ".",
        Slash => "/",
        IntlBackslash => "<",
        F1 => "F1",
        F2 => "F2",
        F3 => "F3",
        F4 => "F4",
        F5 => "F5",
        F6 => "F6",
        F7 => "F7",
        F8 => "F8",
        F9 => "F9",
        F10 => "F10",
        F12 => "F12",
        Numpad0 => "KP_INS",
        Numpad1 => "KP_END",
        Numpad2 => "KP_DOWNARROW",
        Numpad3 => "KP_PGDN",
        Numpad4 => "KP_LEFTARROW",
        Numpad5 => "KP_5",
        Numpad6 => "KP_RIGHTARROW",
        Numpad7 => "KP_HOME",
        Numpad8 => "KP_UPARROW",
        Numpad9 => "KP_PGUP",
        NumpadEnter => "KP_ENTER",
        NumpadAdd => "KP_PLUS",
        NumpadSubtract => "KP_MINUS",
        _ => return None,
    }
    .to_string())
}

/// DarkPlaces' name of a mouse button: `MOUSE1` (left) to `MOUSE5`
/// (forward side button).
pub fn mouse_name(button: MouseButton) -> Option<String> {
    Some(
        match button {
            MouseButton::Left => "MOUSE1",
            MouseButton::Right => "MOUSE2",
            MouseButton::Middle => "MOUSE3",
            MouseButton::Back => "MOUSE4",
            MouseButton::Forward => "MOUSE5",
            MouseButton::Other(n @ 6..=16) => return Some(format!("MOUSE{n}")),
            _ => return None,
        }
        .to_string(),
    )
}

/// `MWHEELUP` or `MWHEELDOWN` for a wheel turned by `y`; `None` for 0.
pub fn wheel_name(y: f32) -> Option<&'static str> {
    if y > 0.0 {
        Some("MWHEELUP")
    } else if y < 0.0 {
        Some("MWHEELDOWN")
    } else {
        None
    }
}

/// Where the viewer's settings are kept; `None` without a home.
pub fn path() -> Option<PathBuf> {
    Some(rexuiz_assets::home_dir()?.join(".rexuiz/data/rexuiz-viewer.cfg"))
}

/// The game's own settings, read for [`IMPORTED`] alone.
fn game_config_path() -> Option<PathBuf> {
    Some(rexuiz_assets::home_dir()?.join(".rexuiz/data/config.cfg"))
}

fn number<T: std::str::FromStr>(value: &str) -> Option<T> {
    value.trim().parse().ok()
}

impl Config {
    /// Apply one console command; the others are ignored. With
    /// `only`, the cvars outside it are ignored too (binds included).
    fn apply(&mut self, words: &[String], only: Option<&[&str]>) {
        let Some(first) = words.first() else { return };
        match first.as_str() {
            "bind" if only.is_none() && words.len() >= 3 => {
                self.binds.insert(words[1].clone(), words[2].clone());
            }
            "unbind" if only.is_none() && words.len() >= 2 => {
                self.binds.remove(&words[1]);
            }
            "unbindall" if only.is_none() => self.binds.clear(),
            "set" | "seta" if words.len() >= 3 => self.set(&words[1], &words[2], only),
            // `NAME VALUE` sets a cvar too.
            name if words.len() == 2 && !name.starts_with('+') => self.set(name, &words[1], only),
            _ => {}
        }
    }

    /// Set the cvar `name` to `value`; an unknown name or a value that does
    /// not parse changes nothing.
    fn set(&mut self, name: &str, value: &str, only: Option<&[&str]>) {
        if only.is_some_and(|o| !o.contains(&name)) {
            return;
        }
        let flag = |v: &str| number::<f32>(v).map(|n| n != 0.0);
        if let Some(i) = WEAPON_MODEL_CVARS.iter().position(|c| *c == name) {
            self.weapon_models[i] = number::<f32>(value).map_or(self.weapon_models[i], |n| n as i32);
            return;
        }
        match name {
            "_cl_name" => self.name = value.to_string(),
            "_cl_color" => self.color = number::<f32>(value).map_or(self.color, |c| (c as i32).clamp(0, 255)),
            "fov" => self.fov = number::<f32>(value).map_or(self.fov, |f| f.clamp(1.0, 170.0)),
            "cl_zoomfactor" => self.zoom_factor = number::<f32>(value).unwrap_or(self.zoom_factor),
            "cl_zoomspeed" => self.zoom_speed = number::<f32>(value).unwrap_or(self.zoom_speed),
            "cl_zoomsensitivity" => self.zoom_sensitivity = number::<f32>(value).unwrap_or(self.zoom_sensitivity),
            "cl_nex_secondary_zoom_disable" => self.nex_zoom_disabled = flag(value).unwrap_or(self.nex_zoom_disabled),
            "sensitivity" => self.sensitivity = number(value).unwrap_or(self.sensitivity),
            "m_yaw" => self.m_yaw = number(value).unwrap_or(self.m_yaw),
            "m_pitch" => self.m_pitch = number(value).unwrap_or(self.m_pitch),
            "vid_fullscreen" => self.fullscreen = flag(value).unwrap_or(self.fullscreen),
            "vid_width" | "vid_height" | "vid_refreshrate" => {
                let n = number::<f32>(value).map_or(0, |n| n.max(0.0) as u32);
                let (mut w, mut h, mut r) = self.fullscreen_mode.unwrap_or((0, 0, 0));
                match name {
                    "vid_width" => w = n,
                    "vid_height" => h = n,
                    _ => r = n * 1000,
                }
                self.fullscreen_mode = Some((w, h, r));
            }
            "viewer_window_width" | "viewer_window_height" => {
                let n = number::<f32>(value).map_or(0, |n| n.max(0.0) as u32);
                let (mut w, mut h) = self.window_size.unwrap_or((0, 0));
                if name == "viewer_window_width" { w = n } else { h = n }
                self.window_size = Some((w, h));
            }
            "gl_picmip" => self.quality.picmip = number::<f32>(value).map_or(self.quality.picmip, |n| n.clamp(0.0, 16.0) as u32),
            "gl_picmip_world" => self.quality.picmip_world = number::<f32>(value).map_or(self.quality.picmip_world, |n| n.clamp(0.0, 16.0) as u32),
            "mod_q3bsp_nolightmaps" => self.quality.lightmaps = !flag(value).unwrap_or(!self.quality.lightmaps),
            "r_sky" => self.quality.sky = flag(value).unwrap_or(self.quality.sky),
            // DarkPlaces takes any count; the viewer 1, 2 or 4.
            "vid_samples" => self.quality.samples = number::<f32>(value).map_or(self.quality.samples, |n| if n >= 4.0 { 4 } else if n >= 2.0 { 2 } else { 1 }),
            "gl_texture_anisotropy" => self.quality.anisotropy = number::<f32>(value).map_or(self.quality.anisotropy, |n| n.clamp(1.0, 16.0) as u16),
            "r_shadow_gloss" => self.quality.gloss = number::<f32>(value).map_or(self.quality.gloss, |n| n != 0.0),
            "r_glsl_offsetmapping" => self.quality.relief = flag(value).unwrap_or(self.quality.relief),
            "r_water" => self.quality.water = flag(value).unwrap_or(self.quality.water),
            "cl_particles" => self.particles = flag(value).unwrap_or(self.particles),
            "cl_decals" => self.decals = flag(value).unwrap_or(self.decals),
            "cl_hitsound" => self.hit_sound = flag(value).unwrap_or(self.hit_sound),
            "viewer_gyro" => self.gyro = flag(value).unwrap_or(self.gyro),
            "viewer_gyro_sensitivity" => self.gyro_sensitivity = number::<f32>(value).map_or(self.gyro_sensitivity, |n| n.clamp(0.1, 10.0)),
            "viewer_gyro_invert" => self.gyro_invert = flag(value).unwrap_or(self.gyro_invert),
            "viewer_vibrate" => self.vibrate = flag(value).unwrap_or(self.vibrate),
            "viewer_joycon_sensitivity" => self.joycon_sensitivity = number::<f32>(value).map_or(self.joycon_sensitivity, |n| n.clamp(0.1, 10.0)),
            "viewer_update_check" => self.update_check = flag(value).unwrap_or(self.update_check),
            "viewer_update_url" => self.update_url = value.to_string(),
            "viewer_joycon_pointer" => self.joycon_pointer = number::<f32>(value).map_or(self.joycon_pointer, |n| n.clamp(0.1, 10.0)),
            "viewer_joycon_invert" => self.joycon_invert = flag(value).unwrap_or(self.joycon_invert),
            "viewer_joycon_axis" => {
                let axis: Vec<f32> = value.split_whitespace().filter_map(|w| w.parse().ok()).filter(|n: &f32| n.is_finite()).collect();
                if let [x, y, z] = axis[..]
                    && x * x + y * y + z * z > 0.01
                {
                    self.joycon_axis = [x, y, z];
                }
            }
            "viewer_binds_version" => self.binds_version = number::<f32>(value).map_or(self.binds_version, |n| n.max(0.0) as u32),
            // Any other cvar of the viewer's own file or console: the
            // game's (crosshairs, weapon priorities...), kept as it is.
            _ if only.is_none() => {
                self.game.insert(name.to_ascii_lowercase(), value.to_string());
            }
            _ => {}
        }
    }

    /// The game cvar `name`: the player's value, else the game's default
    /// ([`crate::cvars::default`]); `None` when neither has it.
    pub fn game_cvar(&self, name: &str) -> Option<String> {
        self.game.get(&name.to_ascii_lowercase()).cloned().or_else(|| crate::cvars::default(name))
    }

    /// `vid_touchscreen`: the touch controls show in the game; on by
    /// default on a phone (DarkPlaces' `DP_MOBILETOUCH` builds), off
    /// elsewhere. `set vid_touchscreen 0` turns them off.
    pub fn touch_enabled(&self) -> bool {
        self.game_number("vid_touchscreen", if cfg!(target_os = "android") { 1.0 } else { 0.0 }) != 0.0
    }

    /// The touch controls' settings ([`crate::touch::Settings`]) from
    /// `vid_touchscreen_scale`, `_mirror`, `_sensitivity`,
    /// `_overlayalpha` and the speeds `cl_forwardspeed`, `cl_sidespeed`,
    /// `cl_pitchspeed`, `cl_yawspeed`.
    pub fn touch_settings(&self) -> crate::touch::Settings {
        let d = crate::touch::Settings::default();
        crate::touch::Settings {
            scale: self.game_number("vid_touchscreen_scale", d.scale),
            mirror: self.game_number("vid_touchscreen_mirror", 0.0) != 0.0,
            sensitivity: self.game_number("vid_touchscreen_sensitivity", d.sensitivity),
            overlay_alpha: self.game_number("vid_touchscreen_overlayalpha", d.overlay_alpha),
            forward_speed: self.game_number("cl_forwardspeed", d.forward_speed),
            side_speed: self.game_number("cl_sidespeed", d.side_speed),
            pitch_speed: self.game_number("cl_pitchspeed", d.pitch_speed),
            yaw_speed: self.game_number("cl_yawspeed", d.yaw_speed),
        }
    }

    /// The colour controls ([`crate::render::ColorControl`]) from
    /// `v_gamma`, `v_contrast`, `v_brightness`, `v_contrastboost` and
    /// `r_glsl_saturation`.
    pub fn color_control(&self) -> crate::render::ColorControl {
        crate::render::ColorControl {
            gamma: self.game_number("v_gamma", 1.0),
            contrast: self.game_number("v_contrast", 1.0),
            brightness: self.game_number("v_brightness", 0.0),
            boost: self.game_number("v_contrastboost", 1.0),
            saturation: self.game_number("r_glsl_saturation", 1.0),
        }
    }

    /// [`Config::game_cvar`] as a number, `fallback` when missing or not
    /// one.
    pub fn game_number(&self, name: &str, fallback: f32) -> f32 {
        self.game_cvar(name).and_then(|v| number::<f32>(&v)).unwrap_or(fallback)
    }

    /// Set the game cvar `name`; a value equal to the game's default is
    /// forgotten, so the file keeps only what the player changed.
    pub fn set_game(&mut self, name: &str, value: String) {
        let name = name.to_ascii_lowercase();
        if crate::cvars::default(&name).as_deref() == Some(value.as_str()) {
            self.game.remove(&name);
        } else {
            self.game.insert(name, value);
        }
    }

    /// The settings `text` sets over the defaults.
    pub fn parse(text: &str) -> Self {
        let mut c = Self { binds_version: 1, ..Self::default() };
        for words in crate::client::commands(text) {
            c.apply(&words, None);
        }
        c.tidy();
        c.migrate();
        c
    }

    /// Bring binds written with older defaults to [`BINDS_VERSION`],
    /// keeping the player's own: version 2's chat keys and version 3's
    /// Joy-Con buttons (Android) go where nothing else is bound, and `t`
    /// leaves the third person only if it still had it.
    fn migrate(&mut self) {
        if self.binds_version < 2 {
            if self.binds.get("t").map(String::as_str) == Some("chase_active toggle") {
                self.binds.remove("t");
                self.binds.entry("h".into()).or_insert_with(|| "chase_active toggle".into());
            }
            for (key, command) in [("t", "messagemode"), ("y", "messagemode2"), ("z", "messagemode2")] {
                self.binds.entry(key.into()).or_insert_with(|| command.into());
            }
        }
        // Version 3: the Joy-Cons' buttons, where they are still free.
        if self.binds_version < 3 && cfg!(target_os = "android") {
            for (key, command) in JOYCON_BINDS {
                self.binds.entry(key.into()).or_insert_with(|| command.into());
            }
        }
        // 4: the game's function keys, where free.
        if self.binds_version < 4 {
            for (key, command) in FUNCTION_KEY_BINDS {
                self.binds.entry(key.into()).or_insert_with(|| command.into());
            }
        }
        // 5: the big radar on `m`, where free.
        if self.binds_version < 5 {
            self.binds.entry("m".into()).or_insert_with(|| "radar".into());
        }
        // 6: the voice messages on the keypad, where free.
        if self.binds_version < 6 {
            for (key, command) in VOICE_BINDS {
                self.binds.entry(key.into()).or_insert_with(|| command.into());
            }
        }
        self.binds_version = BINDS_VERSION;
    }

    /// Drop half-set sizes (one of width and height missing).
    fn tidy(&mut self) {
        self.fullscreen_mode = self.fullscreen_mode.filter(|m| m.0 > 0 && m.1 > 0);
        self.window_size = self.window_size.filter(|s| s.0 > 0 && s.1 > 0);
    }

    /// The defaults with [`IMPORTED`]'s cvars of the game's `text`.
    pub fn import(text: &str) -> Self {
        let mut c = Self::default();
        for words in crate::client::commands(text) {
            c.apply(&words, Some(&IMPORTED));
        }
        c
    }

    /// The saved settings; when there are none, the defaults with the
    /// game's player and mouse settings (see the module).
    pub fn load() -> Self {
        if let Some(text) = path().and_then(|p| std::fs::read_to_string(p).ok()) {
            return Self::parse(&text);
        }
        match game_config_path().and_then(|p| std::fs::read_to_string(p).ok()) {
            Some(text) => Self::import(&text),
            None => Self::default(),
        }
    }

    /// The file's text.
    pub fn to_text(&self) -> String {
        let quote = |s: &str| format!("\"{}\"", s.replace('"', "'"));
        let mut out = String::from("// The Rexuiz viewer's settings, rewritten when they change in its menus.\n");
        out.push_str("// Keys are named by their place on a QWERTY keyboard.\n");
        let cvars = self.cvars();
        for (name, value) in cvars {
            out.push_str(&format!("seta {name} {}\n", quote(&value)));
        }
        for (name, value) in &self.game {
            out.push_str(&format!("seta {name} {}\n", quote(value)));
        }
        out.push_str("unbindall\n");
        for (key, command) in &self.binds {
            out.push_str(&format!("bind {} {}\n", quote(key), quote(command)));
        }
        out
    }

    /// Each saved cvar with its value, in the file's order.
    pub fn cvars(&self) -> Vec<(&'static str, String)> {
        let mode = self.fullscreen_mode.unwrap_or((0, 0, 0));
        let window = self.window_size.unwrap_or((0, 0));
        let q = &self.quality;
        let mut out = vec![
            ("_cl_name", self.name.clone()),
            ("_cl_color", self.color.to_string()),
            ("fov", self.fov.to_string()),
            ("cl_zoomfactor", self.zoom_factor.to_string()),
            ("cl_zoomspeed", self.zoom_speed.to_string()),
            ("cl_zoomsensitivity", self.zoom_sensitivity.to_string()),
            ("cl_nex_secondary_zoom_disable", u8::from(self.nex_zoom_disabled).to_string()),
            ("sensitivity", self.sensitivity.to_string()),
            ("m_yaw", self.m_yaw.to_string()),
            ("m_pitch", self.m_pitch.to_string()),
            ("vid_fullscreen", u8::from(self.fullscreen).to_string()),
            ("vid_width", mode.0.to_string()),
            ("vid_height", mode.1.to_string()),
            ("vid_refreshrate", (mode.2 / 1000).to_string()),
            ("viewer_window_width", window.0.to_string()),
            ("viewer_window_height", window.1.to_string()),
            ("gl_picmip", q.picmip.to_string()),
            ("gl_picmip_world", q.picmip_world.to_string()),
            ("mod_q3bsp_nolightmaps", u8::from(!q.lightmaps).to_string()),
            ("r_sky", u8::from(q.sky).to_string()),
            ("gl_texture_anisotropy", q.anisotropy.to_string()),
            ("vid_samples", q.samples.to_string()),
            ("r_shadow_gloss", u8::from(q.gloss).to_string()),
            ("r_glsl_offsetmapping", u8::from(q.relief).to_string()),
            ("r_water", u8::from(q.water).to_string()),
            ("cl_particles", u8::from(self.particles).to_string()),
            ("cl_decals", u8::from(self.decals).to_string()),
            ("cl_hitsound", u8::from(self.hit_sound).to_string()),
            ("viewer_gyro", u8::from(self.gyro).to_string()),
            ("viewer_gyro_sensitivity", self.gyro_sensitivity.to_string()),
            ("viewer_gyro_invert", u8::from(self.gyro_invert).to_string()),
            ("viewer_vibrate", u8::from(self.vibrate).to_string()),
            ("viewer_joycon_sensitivity", self.joycon_sensitivity.to_string()),
            ("viewer_joycon_pointer", self.joycon_pointer.to_string()),
            ("viewer_update_check", u8::from(self.update_check).to_string()),
            ("viewer_update_url", self.update_url.clone()),
            ("viewer_joycon_invert", u8::from(self.joycon_invert).to_string()),
            ("viewer_joycon_axis", self.joycon_axis.map(|n| n.to_string()).join(" ")),
            ("viewer_binds_version", self.binds_version.to_string()),
        ];
        out.extend(WEAPON_MODEL_CVARS.iter().zip(self.weapon_models).map(|(name, n)| (*name, n.to_string())));
        out
    }

    /// The DLC the player's weapon model choices load (`dlc.qc`'s
    /// `dlc_menu_init` list, its weapon part), whatever the server: with
    /// the defaults `newnex` only, the Nex every Rexuiz client shows
    /// (`cl_oldnexmodel 1` keeps the base one).
    pub fn client_dlcs(&self) -> Vec<&'static str> {
        let [nex, laser, gl, rl, hagar, sg, uzi, electro] = self.weapon_models;
        let mut out = Vec::new();
        if nex != 1 {
            out.push(match nex {
                2 => "n11nex",
                n if n < 0 => "xonnex",
                _ => "newnex",
            });
        }
        out.extend(match laser {
            1 => Some("xonlaser"),
            _ => None,
        });
        out.extend(match gl {
            1 => Some("xongl"),
            -1 => Some("n23gl"),
            _ => None,
        });
        out.extend(match rl {
            2 => Some("qanrl"),
            1 => Some("xonrl"),
            -1 => Some("n23rl"),
            _ => None,
        });
        out.extend(match hagar {
            1 => Some("xonhagar"),
            -1 => Some("n23hagar"),
            _ => None,
        });
        out.extend(match sg {
            -1 => Some("n23shotgun"),
            -2 => Some("n11shotgun"),
            _ => None,
        });
        out.extend(match uzi {
            -1 => Some("n23uzi"),
            -2 => Some("n11uzi"),
            _ => None,
        });
        out.extend(match electro {
            -1 => Some("n23electro"),
            _ => None,
        });
        // Then `dlc.qc`'s bright skins and simple items: the latter needs
        // the DLCs whose item models it replaces first.
        if self.game_number("cl_brightskins", 0.0) != 0.0 {
            out.insert(0, "brightskins");
        }
        match self.game_number("cl_simpleitems", 0.0) as i32 {
            0 => {}
            n => out.extend(["chainsaw_v2", "zapper_v2", "supershotgun", "powerups", if n == 2 { "simpleitems-luma" } else { "simpleitems" }]),
        }
        out
    }

    /// The value of cvar `name`, if it is one of the saved ones.
    pub fn get(&self, name: &str) -> Option<String> {
        self.cvars().into_iter().find(|(n, _)| *n == name).map(|(_, v)| v).or_else(|| self.game_cvar(name))
    }

    /// Run console command `words` if it is a settings one: `bind KEY
    /// COMMAND`, `unbind KEY`, `unbindall`, `set`/`seta NAME VALUE`, or a
    /// saved cvar's name with a value. Returns whether it was one.
    pub fn run(&mut self, words: &[String]) -> bool {
        let Some(first) = words.first() else { return false };
        let known = matches!(first.as_str(), "bind" | "unbind" | "unbindall" | "set" | "seta") || self.get(first).is_some();
        if known {
            self.apply(words, None);
            self.tidy();
        }
        known
    }

    /// Write the settings to [`path`].
    pub fn save(&self) -> std::io::Result<()> {
        let Some(p) = path() else { return Ok(()) };
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(p, self.to_text())
    }

    /// The vertical field of view in radians for `fov`: DarkPlaces'
    /// `tan(fov / 2) × 3/4` (a 4:3 screen's height).
    pub fn fov_y(&self) -> f32 {
        2.0 * ((self.fov.clamp(1.0, 170.0).to_radians() / 2.0).tan() * 0.75).atan()
    }

    /// Radians turned by a mouse motion of `dx`, `dy` counts: yaw left
    /// positive, pitch up positive (DarkPlaces turns `m_yaw ×
    /// sensitivity` degrees a count, pitch down for a positive `m_pitch`).
    pub fn mouse_turn(&self, dx: f64, dy: f64) -> (f32, f32) {
        let yaw = -(dx as f32) * (self.m_yaw * self.sensitivity).to_radians();
        let pitch = -(dy as f32) * (self.m_pitch * self.sensitivity).to_radians();
        (yaw, pitch)
    }

    /// The keys bound to `command`, sorted.
    pub fn keys_for(&self, command: &str) -> Vec<String> {
        self.binds.iter().filter(|(_, c)| c.as_str() == command).map(|(k, _)| k.clone()).collect()
    }

    /// The mixer's settings from the Audio cvars, at the defaults of
    /// `default.cfg` (`volume` 0.5, `snd_perchannelvolumecontrol` 0).
    pub fn sound_settings(&self) -> crate::audio::Settings {
        let n = |name: &str, fallback: f32| self.game_number(name, fallback);
        let channels = |kind: &str| std::array::from_fn(|i| n(&format!("snd_{kind}channel{i}volume"), 1.0).max(0.0));
        crate::audio::Settings {
            volume: n("volume", 0.5).max(0.0),
            master_volume: n("mastervolume", 1.0).max(0.0),
            static_volume: n("snd_staticvolume", 1.0).max(0.0),
            swap_stereo: n("snd_swapstereo", 0.0) != 0.0,
            channels: n("snd_channels", 2.0).clamp(1.0, 8.0) as u8,
            channel_layout: n("snd_channellayout", 0.0).clamp(0.0, 2.0) as u8,
            headphones: n("snd_spatialization_control", 0.0) != 0.0,
            channel_volumes: (n("snd_perchannelvolumecontrol", 0.0) != 0.0).then(|| [channels("world"), channels("player"), channels("ent")]),
            music_volume: n("bgmvolume", 1.0).max(0.0),
            ..crate::audio::Settings::default()
        }
    }

    /// The player settings sent to a server.
    /// With the cvars the server asks for ([`crate::cvars::SENT`]) that
    /// have a value.
    pub fn player_info(&self) -> crate::client::PlayerInfo {
        let cvars = crate::cvars::SENT.iter().filter_map(|n| Some((n.to_string(), self.game_cvar(n)?))).collect();
        crate::client::PlayerInfo {
            name: self.name.clone(),
            color: self.color,
            cvars,
            rate: self.rate(),
            netfps: self.game_number("cl_netfps", 72.0),
            port: self.game_number("cl_port", 0.0).clamp(0.0, 65535.0) as u16,
            downloads: crate::dlc::Limits {
                parallel: self.game_number("cl_curl_maxdownloads", 5.0).max(1.0) as usize,
                max_speed: self.game_number("cl_curl_maxspeed", 10000.0).into(),
            },
            os: (self.game_number("cl_share_os", 1.0) != 0.0).then(rexuiz_assets::os::Os::current).flatten(),
            // Sent only when the game accepts the path.
            model: self.player_model().unwrap_or_default(),
            skin: self.player_model().and(self.game_cvar("_cl_playerskin")).unwrap_or_default(),
            autodemo: (self.game_number("cl_autodemo", 0.0) != 0.0).then(|| self.game_cvar("cl_autodemo_nameformat").unwrap_or_else(|| "autodemos/%Y-%m-%d_%H-%M".into())),
            ..Default::default()
        }
    }

    /// `_cl_playermodel` (yours, else the game's default) when the game
    /// accepts it ([`rexuiz_assets::playermodel::path_allowed`]); the
    /// menu's Model choice sets it with `_cl_playerskin`.
    pub fn player_model(&self) -> Option<String> {
        // glTF too: the Rust server takes it (`sv_rust_gltf_playermodels`);
        // a DarkPlaces server's game falls back to its default.
        self.game_cvar("_cl_playermodel").filter(|m| rexuiz_assets::playermodel::path_allowed_with(m, true))
    }

    /// `_cl_rate`, bytes a second: the player's, else the game's `rate`
    /// command (Rexuiz's 128000), else DarkPlaces' 40000; at least
    /// `NET_MINRATE` 1000.
    pub fn rate(&self) -> i32 {
        let rate = match self.game.get("_cl_rate") {
            Some(v) => v.parse().unwrap_or(40000.0),
            None => self.game_number("rate", 40000.0),
        };
        (rate as i32).max(1000)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_network_cvars_go_to_the_connection() {
        let c = Config::parse("seta _cl_rate 24000\nseta cl_netfps 125\nseta cl_port 26000\nseta cl_curl_maxdownloads 0\nseta cl_curl_maxspeed 500\n");
        let p = c.player_info();
        assert_eq!((p.rate, p.netfps, p.port), (24000, 125.0, 26000));
        assert_eq!(p.downloads, crate::dlc::Limits { parallel: 1, max_speed: 500.0 });
        // The `rate` command's value when `_cl_rate` is not set, and
        // `NET_MINRATE`.
        assert_eq!(Config::parse("rate 64000\n").rate(), 64000);
        assert_eq!(Config::parse("seta _cl_rate 10\n").rate(), 1000);
    }

    #[test]
    fn the_audio_cvars_set_the_mixer() {
        let c = Config::parse("seta volume 0.25\nseta snd_swapstereo 1\nseta snd_channels 1\nseta snd_perchannelvolumecontrol 1\nseta snd_playerchannel1volume 0.5\n");
        let s = c.sound_settings();
        assert_eq!((s.volume, s.swap_stereo, s.channels, s.headphones), (0.25, true, 1, false));
        let v = s.channel_volumes.unwrap();
        assert_eq!((v[1][1], v[0][1], v[2][7]), (0.5, 1.0, 1.0));
        assert_eq!(Config::parse("").sound_settings().channel_volumes, None);
    }

    #[test]
    fn multisampling_is_1_2_or_4_and_saved() {
        assert_eq!(Config::parse("seta vid_samples 8\n").quality.samples, 4);
        assert_eq!(Config::parse("seta vid_samples 3\n").quality.samples, 2);
        assert_eq!(Config::parse("seta vid_samples 0\n").quality.samples, 1);
        let c = Config::parse("seta vid_samples 2\n");
        assert_eq!(Config::parse(&c.to_text()).quality.samples, 2);
    }

    #[test]
    fn settings_survive_their_file() {
        let mut c = Config { name: "^1Gus \"x\"".into(), color: 0x4c, fov: 110.0, sensitivity: 4.5, m_pitch: -0.022, ..Config::default() };
        c.binds.insert("z".into(), "+jump".into());
        c.binds.remove("SPACE");
        c.fullscreen = true;
        c.fullscreen_mode = Some((1920, 1080, 60000));
        c.window_size = Some((1280, 720));
        c.quality.picmip = 2;
        c.quality.lightmaps = false;
        c.decals = false;
        let back = Config::parse(&c.to_text());
        // The quote in the name becomes an apostrophe.
        assert_eq!(back.name, "^1Gus 'x'");
        assert_eq!(back, Config { name: back.name.clone(), ..c });
    }

    #[test]
    fn older_binds_get_the_chat_keys() {
        let old = "unbindall\nbind t \"chase_active toggle\"\nbind y \"+jump\"\nbind w \"+forward\"\n";
        let c = Config::parse(old);
        assert_eq!(c.binds["t"], "messagemode");
        assert_eq!(c.binds["h"], "chase_active toggle");
        // The player's own key stays.
        assert_eq!(c.binds["y"], "+jump");
        assert_eq!(c.binds["z"], "messagemode2");
        assert_eq!(c.binds_version, BINDS_VERSION);
        // Written again, nothing more moves.
        assert_eq!(Config::parse(&c.to_text()), c);
    }

    #[test]
    fn the_game_config_gives_only_the_player_and_the_mouse() {
        let game = "seta _cl_name \"Gus\"\nseta _cl_color \"52\"\nseta fov \"105\"\nseta sensitivity \"5\"\nseta m_pitch \"-0.022\"\nseta _cl_id \"secret\"\nbind z \"+forward\"\nseta gl_picmip \"3\"\n";
        let c = Config::import(game);
        assert_eq!((c.name.as_str(), c.color, c.fov, c.sensitivity, c.m_pitch), ("Gus", 52, 105.0, 5.0, -0.022));
        assert_eq!((c.binds, c.quality.picmip), (default_binds(), 0));
    }

    #[test]
    fn darkplaces_defaults_and_conversions() {
        let c = Config::default();
        assert_eq!((c.fov, c.sensitivity, c.binds["w"].as_str(), c.binds["MOUSE1"].as_str()), (90.0, 3.0, "+forward", "+attack"));
        // fov 90 on a 4:3 screen is about 73.74 degrees high.
        assert!((c.fov_y().to_degrees() - 73.74).abs() < 0.01);
        let (yaw, pitch) = c.mouse_turn(10.0, -10.0);
        assert!((yaw.to_degrees() + 0.66).abs() < 1e-4 && (pitch.to_degrees() - 0.66).abs() < 1e-4);
        let inverted = Config { m_pitch: -0.022, ..c };
        assert!(inverted.mouse_turn(0.0, -10.0).1 < 0.0);
        assert_eq!((key_name(KeyCode::KeyW).as_deref(), key_name(KeyCode::ShiftRight).as_deref(), key_name(KeyCode::Escape)), (Some("w"), Some("SHIFT"), None));
        assert_eq!((mouse_name(MouseButton::Forward).as_deref(), wheel_name(-1.0)), (Some("MOUSE5"), Some("MWHEELDOWN")));
    }

    #[test]
    fn joycon_settings_round_trip() {
        let c = Config::parse("seta viewer_joycon_axis \"0 -1 0.5\"\nseta viewer_joycon_sensitivity 50\nseta viewer_joycon_invert 1\n");
        assert_eq!((c.joycon_axis, c.joycon_sensitivity, c.joycon_invert), ([0.0, -1.0, 0.5], 10.0, true));
        assert_eq!(Config::parse(&c.to_text()).joycon_axis, [0.0, -1.0, 0.5]);
        // Not three numbers, or a null axis: the default stays.
        for bad in ["1 0", "0 0 0", "a b c"] {
            assert_eq!(Config::parse(&format!("seta viewer_joycon_axis \"{bad}\"")).joycon_axis, [1.0, 0.0, 0.0]);
        }
    }

    #[test]
    fn weapon_models_choose_dlcs() {
        // The defaults load the new Nex only.
        assert_eq!(Config::default().client_dlcs(), ["newnex"]);
        let c = Config::parse("seta cl_oldnexmodel 1\nseta cl_rlmodel 2\nseta cl_uzimodel -2\n");
        assert_eq!(c.client_dlcs(), ["qanrl", "n11uzi"]);
        assert_eq!(Config::parse(&c.to_text()).weapon_models, c.weapon_models);
        assert_eq!(Config::parse("seta cl_oldnexmodel -1").client_dlcs(), ["xonnex"]);
    }

    #[test]
    fn the_function_keys_are_the_games() {
        let c = Config::default();
        assert_eq!(c.binds["F1"], "vyes");
        assert_eq!(c.binds["F5"], "menu_showteamselect");
        assert_eq!(c.binds["F12"], "screenshot");
        assert!(!c.binds.contains_key("F9"));
        // A file of older binds gets them where its keys are free.
        let old = Config::parse("viewer_binds_version 3\nbind F1 \"say hi\"\n");
        assert_eq!(old.binds["F1"], "say hi");
        assert_eq!(old.binds["F11"], "disconnect");
        assert_eq!(old.binds["m"], "radar");
        assert_eq!(old.binds_version, BINDS_VERSION);
        // 6: the voices on the free keypad digits, the player's kept.
        let old = Config::parse("viewer_binds_version 5\nbind KP_5 \"say hi\"\n");
        assert_eq!(old.binds["KP_END"], "cmd voice taunt");
        assert_eq!(old.binds["KP_HOME"], "cmd voice teamshoot");
        assert_eq!(old.binds["KP_5"], "say hi");
        assert_eq!(default_binds()["KP_5"], "cmd voice seenflag");
        // Each voice bind is offered in the Controls list.
        for (_, command) in VOICE_BINDS {
            assert!(BINDABLE.iter().any(|(c, _)| *c == command), "{command}");
        }
        assert_eq!(alias("team_auto"), Some(&["selectteam auto", "join"][..]));
        assert_eq!(alias("vyes"), Some(&["vote yes"][..]));
        assert_eq!(alias("vcall"), Some(&["vote call"][..]));
        assert_eq!(alias("screenshot"), None);
    }

    #[test]
    fn game_cvars_keep_only_the_players_changes() {
        crate::cvars::set_defaults_for_tests(&[("cl_autoswitch", "1"), ("cl_gunalign", "3")]);
        let mut c = Config::default();
        assert_eq!(c.game_cvar("cl_autoswitch").as_deref(), Some("1"));
        c.set_game("cl_autoswitch", "0".into());
        c.set_game("cl_gunalign", "3".into());
        c.set_game("crosshair_size", "0.5".into());
        // The default is not written; the changes survive the file.
        assert!(!c.game.contains_key("cl_gunalign"));
        let back = Config::parse(&c.to_text());
        assert_eq!(back.game_cvar("cl_autoswitch").as_deref(), Some("0"));
        assert_eq!(back.game_number("crosshair_size", 1.0), 0.5);
        // The server is answered with them.
        let info = back.player_info();
        assert!(info.cvars.contains(&("cl_autoswitch".into(), "0".into())));
        assert!(info.cvars.contains(&("cl_gunalign".into(), "3".into())));
        assert!(!info.cvars.iter().any(|(n, _)| n == "_cl_id"));
        assert_eq!(info.cvars.len(), crate::cvars::SENT.iter().filter(|n| back.game_cvar(n).is_some()).count());
    }

    #[test]
    fn skins_and_simple_items_load_their_dlcs() {
        let c = Config::parse("seta cl_brightskins 1\nseta cl_simpleitems 2\n");
        assert_eq!(c.client_dlcs(), ["brightskins", "newnex", "chainsaw_v2", "zapper_v2", "supershotgun", "powerups", "simpleitems-luma"]);
    }
}
