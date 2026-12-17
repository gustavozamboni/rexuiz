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

/// The deepest `exec` chain followed (the game's is 3 long).
const MAX_DEPTH: usize = 8;

/// Commands that are not a cvar's `NAME VALUE` though they have one word
/// after them.
const NOT_CVARS: [&str; 12] = ["exec", "bind", "unbind", "alias", "echo", "toggle", "cycle", "in_bind", "unalias", "cmd", "wait", "menu_cmd"];

/// The cvars `text` sets (`set`, `seta`, `NAME VALUE`), following `exec
/// FILE` through `read` (a file's text, `None` when missing), into
/// `out`: later lines win, as when the engine runs them.
pub fn parse(text: &str, read: &dyn Fn(&str) -> Option<String>, out: &mut HashMap<String, String>, depth: usize) {
    for words in crate::client::commands(text) {
        match words.first().map(String::as_str) {
            Some("set" | "seta") if words.len() >= 3 => {
                out.insert(words[1].to_ascii_lowercase(), words[2].clone());
            }
            Some("exec") if words.len() >= 2 && depth < MAX_DEPTH => {
                if let Some(text) = read(&words[1]) {
                    parse(&text, read, out, depth + 1);
                }
            }
            Some(name) if words.len() == 2 && !NOT_CVARS.contains(&name) && !name.starts_with(['+', '-']) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') => {
                out.insert(name.to_ascii_lowercase(), words[1].clone());
            }
            _ => {}
        }
    }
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
    parse(&text, &read, &mut out, 0);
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
const BUILT_IN: [(&str, &str); 91] = [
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
