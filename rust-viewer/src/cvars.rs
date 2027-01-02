//! The game's cvars and their defaults, as the game's configs set them:
//! `default.cfg`, which runs `rexuiz.cfg`, which runs
//! `rexuiz-extra.cfg` (about 4700 `seta` lines: the crosshairs, the weapon
//! priorities, `cl_autoswitch`...). The viewer reads them once from the
//! game data instead of copying them; the player's own values are
//! [`crate::config::Config::game`], saved in the viewer's settings file,
//! and win over these ([`crate::config::Config::game_cvar`]).

use std::collections::HashMap;
use std::sync::RwLock;

/// The defaults, empty until [`load`] found the game's configs.
static DEFAULTS: RwLock<Option<HashMap<String, String>>> = RwLock::new(None);
/// The configs' descriptions (`seta NAME VALUE "DESCRIPTION"`), for the
/// settings editor.
static DESCRIPTIONS: RwLock<Option<HashMap<String, String>>> = RwLock::new(None);

/// The deepest `exec` chain followed (the game's is 3 long).
const MAX_DEPTH: usize = 8;

/// Commands that are not a cvar's `NAME VALUE` though they have one word
/// after them.
const NOT_CVARS: [&str; 12] = ["exec", "bind", "unbind", "alias", "echo", "toggle", "cycle", "in_bind", "unalias", "cmd", "wait", "menu_cmd"];

/// The cvars `text` sets (`set`, `seta`, `NAME VALUE`), following `exec
/// FILE` through `read` (a file's text, `None` when missing), into
/// `out`: later lines win, as when the engine runs them.
#[cfg(test)]
pub fn parse(text: &str, read: &dyn Fn(&str) -> Option<String>, out: &mut HashMap<String, String>, depth: usize) {
    visit(text, read, depth, &mut |name, value, _| {
        out.insert(name, value.to_string());
    });
}

/// [`parse`]'s walk: `found` hears each cvar's lower-case name, value and
/// description (a `set` or `seta` line's fourth word).
fn visit(text: &str, read: &dyn Fn(&str) -> Option<String>, depth: usize, found: &mut dyn FnMut(String, &str, Option<&str>)) {
    for words in crate::client::commands(text) {
        match words.first().map(String::as_str) {
            Some("set" | "seta") if words.len() >= 3 => {
                found(words[1].to_ascii_lowercase(), &words[2], words.get(3).map(String::as_str).filter(|d| !d.is_empty()));
            }
            Some("exec") if words.len() >= 2 && depth < MAX_DEPTH => {
                if let Some(text) = read(&words[1]) {
                    visit(&text, read, depth + 1, found);
                }
            }
            Some(name) if words.len() == 2 && !NOT_CVARS.contains(&name) && !name.starts_with(['+', '-']) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') => {
                found(name.to_ascii_lowercase(), &words[1], None);
            }
            _ => {}
        }
    }
}

/// The engine's cvars the viewer follows that the game's configs leave
/// out: name, DarkPlaces' default (`None` where the viewer's differs:
/// `_cl_rate` falls back to the game's `rate`, `vid_touchscreen` is on
/// on a phone) and description. Only the settings editor reads them; the
/// code keeps its own fallbacks.
pub const ENGINE: [(&str, Option<&str>, &str); 26] = [
    ("_cl_rate", None, "internal storage cvar for current rate (changed by rate command)"),
    ("cl_forwardspeed", Some("400"), "forward movement speed"),
    ("cl_pitchspeed", Some("150"), "keyboard pitch turning speed"),
    ("cl_sidespeed", Some("350"), "strafe movement speed"),
    ("cl_yawspeed", Some("140"), "keyboard yaw turning speed"),
    ("con_chatsound", Some("1"), "enables chat sound to play on message"),
    ("con_chattime", Some("30"), "how long chat lines last, in seconds"),
    ("con_notify", Some("4"), "how many notify lines to show"),
    ("con_notifytime", Some("3"), "how long notify lines last, in seconds"),
    ("showdate", Some("0"), "shows current date (useful on screenshots)"),
    ("showdate_format", Some("%Y-%m-%d"), "format string for date"),
    ("showfps", Some("0"), "shows your rendered fps (frames per second)"),
    ("shownetgraph", Some("0"), "shows a graph of packet sizes and other information"),
    ("showtime", Some("0"), "shows current time of day (useful on screenshots)"),
    ("showtime_format", Some("%H:%M:%S"), "format string for time of day"),
    ("snd_channellayout", Some("0"), "channel layout. Can be 0 (auto - snd_restart needed), 1 (standard layout), or 2 (ALSA layout)"),
    ("snd_channels", Some("2"), "number of channels for the sound output (2 for stereo; up to 8 supported for 3D sound)"),
    ("snd_spatialization_control", Some("0"), "enable spatialization control (headphone friendly mode)"),
    ("snd_swapstereo", Some("0"), "swaps left/right speakers for old ISA soundblaster cards"),
    ("v_brightness", Some("0"), "brightness of black, useful for monitors that are too dark"),
    ("v_contrast", Some("1"), "brightness of white (values above 1 give a brighter image with increased color saturation, unlike v_gamma)"),
    ("v_contrastboost", Some("1"), "by how much to multiply the contrast in dark areas (1 is no change)"),
    ("vid_touchscreen", None, "Use touchscreen input"),
    ("vid_touchscreen_mirror", Some("0"), "mirroring position of touchscreen in-game items"),
    ("vid_touchscreen_scale", Some("1"), "scale of touchscreen items"),
    ("vid_touchscreen_sensitivity", Some("0.25"), "sensitivity of virtual touchpad"),
];

/// An [`ENGINE`] cvar's default, for the settings editor.
pub fn engine_default(name: &str) -> Option<&'static str> {
    ENGINE.iter().find(|(n, _, _)| *n == name).and_then(|(_, d, _)| *d)
}

/// Every cvar with a default (the configs', [`BUILT_IN`] and
/// [`ENGINE`]), sorted; none before the configs are read.
pub fn names() -> Vec<String> {
    let mut names: Vec<String> = DEFAULTS.read().ok().and_then(|d| Some(d.as_ref()?.keys().cloned().collect())).unwrap_or_default();
    if names.is_empty() {
        return names;
    }
    names.extend(BUILT_IN.iter().map(|(n, _)| n.to_string()));
    names.extend(ENGINE.iter().map(|(n, _, _)| n.to_string()));
    names.sort();
    names.dedup();
    names
}

/// The configs' description of cvar `name`, if they give one.
pub fn description(name: &str) -> Option<String> {
    let name = name.to_ascii_lowercase();
    let configs = DESCRIPTIONS.read().ok().and_then(|d| d.as_ref()?.get(&name).cloned());
    configs.or_else(|| ENGINE.iter().find(|(n, _, _)| *n == name).map(|(_, _, d)| d.to_string()))
}

/// Read the defaults from `vfs` (`default.cfg` and what it runs), unless
/// they were found already. Returns how many cvars are known.
pub fn load(vfs: &rexuiz_assets::Vfs) -> usize {
    if let Ok(d) = DEFAULTS.read()
        && let Some(d) = d.as_ref()
    {
        return d.len();
    }
    let read = |name: &str| vfs.read(name).map(|d| String::from_utf8_lossy(&d).into_owned());
    let Some(text) = read("default.cfg") else { return 0 };
    let mut out = HashMap::new();
    let mut descriptions = HashMap::new();
    visit(&text, &read, 0, &mut |name, value, description| {
        if let Some(d) = description {
            descriptions.insert(name.clone(), d.to_string());
        }
        out.insert(name, value.to_string());
    });
    if let Ok(mut d) = DESCRIPTIONS.write() {
        *d = Some(descriptions);
    }
    let n = out.len();
    if n > 0
        && let Ok(mut d) = DEFAULTS.write()
    {
        *d = Some(out);
    }
    n
}

/// The defaults the configs leave out: the client QuakeC's own
/// (`CVAR_CACHE_DEF` in `client/cvar_list.qc`, made only when no config
/// set them) and the engine's (`crosshair*` in `sbar.c` and `view.c`,
/// `voipvolume` in `snd_main.c`).
const BUILT_IN: [(&str, &str); 99] = [
    // `CVAR_CACHE_DEF(_radio, 1)`: the radio plays the server's tracks.
    ("_radio", "1"),
    // The viewer's: the menus play `menu_cdtrack`.
    ("viewer_menu_music", "1"),
    // As the server wants ([`crate::marks::Style::chosen`]).
    ("viewer_player_marks", "-1"),
    ("viewer_player_flags", "1"),
    ("cl_casings", "1"),
    ("cl_casings_bronze_time", "5"),
    ("cl_casings_shell_time", "5"),
    ("cl_nex_secondary_zoom_disable", "0"),
    ("cl_shownames_cos", "0.99"),
    ("cl_cts_strafe_helper", "1"),
    ("crosshair_dot", "0"),
    ("crosshair_dot_alpha", "1"),
    ("crosshair_dot_color_custom", "1"),
    ("crosshair_dot_size", "0.125"),
    ("cl_stairsmoothspeed", "200"),
    ("cl_recoil", "1"),
    ("cl_gunalign_force_center", "0"),
    ("_radio", "1"),
    ("sbar_weapons_fadetime", "2"),
    ("sbar_weapons_fadespeed", "1"),
    ("cl_damageindicator", "1.5"),
    ("cl_warpzone_sound_transition", "1"),
    ("cl_particles_rain_distance", "300"),
    ("cl_particles_snow_distance", "300"),
    ("cl_announcer_print", "2"),
    ("cl_showweaponspawns", "1"),
    ("cl_hints_skip", "0"),
    ("crosshair_hit_time", "0"),
    ("crosshair_hit_color_red", "1"),
    ("crosshair_hit_color_green", "0.5"),
    ("crosshair_hit_color_blue", "0.5"),
    ("crosshair_hit_size", "1.1"),
    ("sbar_timer_scale", "1"),
    ("sbar_score_scale", "1"),
    ("sbar_health_scale", "1"),
    ("sbar_armor_scale", "1"),
    ("sbar_gameinfo_scale", "1"),
    ("sbar_nadget_scale", "1"),
    ("sbar_weapons_scale", "1"),
    ("sbar_powerups_scale", "1"),
    ("sbar_ammo_scale", "1"),
    ("sbar_nadget2_scale", "1"),
    ("cl_cts_position_helper", "0"),
    ("cl_cts_position_helper_alpha", "0.5"),
    ("sbar_weapons_show_ammo", "0"),
    ("sbar_weapons_order", "0"),
    ("cl_cts_strafe_helper_position", "10"),
    ("cl_cts_strafe_helper_height", "20"),
    ("cl_voice", "1"),
    ("chase_angle", "0"),
    ("cl_cts_snap_helper", "0"),
    ("cl_cts_snap_zone_helper_position", "5"),
    ("cl_cts_snap_zone_helper_height", "10"),
    ("cl_rm_hud", "0"),
    ("cl_rm_hud_alt", "1"),
    ("cl_damage_screen_effects", "0"),
    ("sbar_score_background", "1"),
    ("sbar_timer_background", "0"),
    ("sbar_health_background", "1"),
    ("sbar_armor_background", "1"),
    ("sbar_ammo_background", "0"),
    ("sbar_gameinfo_background", "0"),
    ("sbar_nadget_background", "0"),
    ("sbar_nadget2_background", "0"),
    ("cl_showacceleration_width", "400"),
    ("cl_showacceleration_offset", "0"),
    ("cl_showacceleration_color_custom", "0"),
    ("cl_showacceleration_color", "1 0 0"),
    ("cl_showspeed_offset", "0"),
    ("cl_nopogostick", "0"),
    ("cl_weapon_wheel", "1"),
    ("cl_cts_strafe_helper_velocity_direction", "0"),
    ("sbar_scoreboard_fade_speed", "5"),
    ("rm_nobigtext", "0"),
    ("rm_simpleeffects", "0"),
    ("rm_hidebigcomments", "0"),
    ("rm_hud_crosshair_ring_size", "2"),
    ("rm_hud_crosshair_ring_alpha", "0.5"),
    ("rm_crosshealth", "0"),
    ("rm_showrankings", "0"),
    ("rm_notimer", "0"),
    ("rm_visualscore", "1"),
    ("rm_shownadgetregen", "1"),
    ("rm_hud_healthcolor", "0"),
    ("rm_noflags", "0"),
    ("rm_showspec", "1"),
    ("rm_anonspec", "0"),
    ("cl_damageindicator_alpha", "1"),
    ("cl_cts_ghost", "0"),
    ("cl_cts_split_timer", "1"),
    // Rexuiz 2026-12: the low ammunition warning, 0 the server's mode
    // (`g_weapon_ammo_warning`), 1 a tag under the crosshair, 2 a
    // centred message, -1 none.
    ("sbar_ammo_warning", "0"),
    // The Rust viewer: 1 tells servers the system it runs on (in its
    // `clientversion`), which a Rust server shows on the scoreboard of
    // other Rust viewers; 0 tells none.
    ("cl_share_os", "1"),
    ("crosshair", "0"),
    ("crosshair_color_red", "1"),
    ("crosshair_color_green", "0"),
    ("crosshair_color_blue", "0"),
    ("crosshair_color_alpha", "1"),
    ("crosshair_size", "1"),
    ("voipvolume", "1"),
];

/// The game's default for cvar `name` (any case): its configs' once
/// [`load`]ed, else the client QuakeC's or the engine's ([`BUILT_IN`]).
pub fn default(name: &str) -> Option<String> {
    let name = name.to_ascii_lowercase();
    let configs = DEFAULTS.read().ok().and_then(|d| d.as_ref()?.get(&name).cloned());
    configs.or_else(|| BUILT_IN.iter().find(|(n, _)| *n == name).map(|(_, v)| v.to_string()))
}

/// The cvars the server asks a client for (`sendcvar`): when it joins
/// (`client_cvars_request_send` in `server/client.qc`), and the voice's
/// once `cl_voice` is on (`cl_voice_directional`: 0 no voice is
/// directional, 1 all, 2 the taunts; `_taunt_attenuation`), but those the
/// connection answers itself (`cl_netfps`, `_cl_rate`) and `_cl_id`,
/// never read. The others it may ask for (`cl_cts_ghost`, `rm_showspec`,
/// `rm_anonspec`) the game does not define: answered without a value,
/// as DarkPlaces answers a missing cvar.
pub const SENT: [&str; 25] = [
    "cl_autoswitch",
    "cl_playerdetailreduction",
    "cl_gunalpha",
    "cl_weaponpriority",
    "cl_weaponpriority0",
    "cl_weaponpriority1",
    "cl_weaponpriority2",
    "cl_weaponpriority3",
    "cl_weaponpriority4",
    "cl_weaponpriority5",
    "cl_weaponpriority6",
    "cl_weaponpriority7",
    "cl_weaponpriority8",
    "cl_weaponpriority9",
    "cl_autotaunt",
    "cl_voice",
    "cl_voice_directional",
    "cl_voice_directional_taunt_attenuation",
    "cl_simpleitems",
    "cl_nopogostick",
    "voipvolume",
    "cl_gunalign",
    "cl_gunalign_force_center",
    "cl_showweaponspawns",
    "cl_damage_screen_effects",
];

#[cfg(test)]
pub(crate) fn set_defaults_for_tests(values: &[(&str, &str)]) {
    if let Ok(mut d) = DEFAULTS.write() {
        let map = d.get_or_insert_with(HashMap::new);
        for (n, v) in values {
            map.insert(n.to_string(), v.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptions_are_the_fourth_word() {
        let mut found = Vec::new();
        visit("seta fov 90 \"field of view\"\nset a 1\nseta b 2 \"\"\ncrosshair 3\n", &|_| None, 0, &mut |n, v, d| found.push((n, v.to_string(), d.map(str::to_string))));
        assert_eq!(
            found,
            [
                ("fov".to_string(), "90".to_string(), Some("field of view".to_string())),
                ("a".to_string(), "1".to_string(), None),
                ("b".to_string(), "2".to_string(), None),
                ("crosshair".to_string(), "3".to_string(), None),
            ]
        );
    }

    #[test]
    fn reads_the_configs_through_their_execs() {
        let files: HashMap<&str, &str> = HashMap::from([
            ("rexuiz.cfg", "exec rexuiz-extra.cfg\nexec missing.cfg\n"),
            ("rexuiz-extra.cfg", "seta cl_autoswitch 1 \"switch\"\nseta cl_weaponpriority \"11 9 16\" \"list\"\ncrosshair 1\nbind f1 vyes\nalias vyes \"cmd vote yes\"\n"),
        ]);
        let read = |n: &str| files.get(n).map(|t| t.to_string());
        let mut out = HashMap::new();
        parse("exec rexuiz.cfg\nset Fov 90\n", &read, &mut out, 0);
        assert_eq!(out["cl_autoswitch"], "1");
        assert_eq!(out["cl_weaponpriority"], "11 9 16");
        assert_eq!(out["crosshair"], "1");
        assert_eq!(out["fov"], "90");
        assert!(!out.contains_key("bind") && !out.contains_key("alias") && !out.contains_key("f1"));
    }

    #[test]
    fn an_exec_loop_stops() {
        let read = |_: &str| Some("exec self.cfg\nseta x 1\n".to_string());
        let mut out = HashMap::new();
        parse("exec self.cfg", &read, &mut out, 0);
        assert_eq!(out["x"], "1");
    }
}
