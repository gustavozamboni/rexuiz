//! Hosting a game: the Create tab of the game's Multiplayer menu
//! (`tab_multiplayer_create.qc`, `maplist.qc`) and the map information it
//! filters with (`menu-server/map_info.qc`, `game_type.qc`).
//!
//! The game hosts with a listen server inside its own engine; the viewer
//! has no server of its own, so it starts Rexuiz's dedicated server
//! (`rexuiz-dedicated`, from the Rexuiz install whose data it reads) on a
//! local UDP port and joins it as it would any server. The server reads
//! the same game folders (`-basedir`, `-userdir`), so the same maps and
//! downloaded packs, and the player's game cvars through a generated
//! [`CFG_NAME`] (as the listen server shares the client's cvars).
//!
//! A dedicated server always starts through `startmap_dm` (`engine.in`):
//! it loads the `_init/_init` map, executes `$serverconfig`, reloads
//! `_init/_init` with `_sv_init` 1, then goes to the next map
//! (`init_dedicated_think`), a `+map` being overridden. So [`CFG_NAME`] is
//! given as `serverconfig` (the player's `server.cfg` is not read), and
//! it ends by setting `nextmap` to the chosen map, which the first map
//! change takes (`map_do_next_override`) and the map's start clears. It stops
//! when the player leaves the game, as a listen server does. Without the
//! dedicated server (phones, or an install without it) the tab says so.

use std::collections::VecDeque;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// `MAP_INFO_TYPE_*` (`map_info.qc`): a map's supported game types, bits.
pub const TYPE_CTF: u32 = 1;
pub const TYPE_SHOOTINGRANGE: u32 = 2;
pub const TYPE_ONSLAUGHT: u32 = 4;
pub const TYPE_RACE: u32 = 8;
pub const TYPE_DEATHMATCH: u32 = 16;
pub const TYPE_TEAM_DEATHMATCH: u32 = 32;
pub const TYPE_DOMINATION: u32 = 64;
pub const TYPE_CONQUEST: u32 = 256;
pub const TYPE_KEYHUNT: u32 = 1024;
pub const TYPE_NEXBALL: u32 = 2048;
pub const TYPE_CTS: u32 = 4096;
pub const TYPE_CHESS: u32 = 8192;
pub const TYPE_SURVIVE: u32 = 32768;
pub const TYPE_SINGLE: u32 = 65536;
pub const TYPE_JAILBREAK: u32 = 131072;
/// `MAP_INFO_TYPE_ALL`.
pub const TYPE_ALL: u32 = 2097151;

/// `MAP_INFO_FLAG_*`: `hidden` (not listed), `forbidden` (never
/// playable from a list), `frustrating` (near impossible).
pub const FLAG_HIDDEN: u32 = 1;
pub const FLAG_FORBIDDEN: u32 = 2;
pub const FLAG_FRUSTRATING: u32 = 4;
/// `MAP_INFO_FEATURE_WEAPONS`: the map has weapon pickups (`has weapons`);
/// without, the map info dialog says "MinstaGib only".
pub const FEATURE_WEAPONS: u32 = 1;

/// The file the server executes before its map, written at each start
/// in the user's game folder.
pub const CFG_NAME: &str = "viewer-server.cfg";

/// A score limit's slider (`rexuiz_gui_tab_multiplayer_create_type_change`):
/// its label, cvar and range.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limit {
    pub label: &'static str,
    pub cvar: &'static str,
    pub min: f32,
    pub max: f32,
    pub step: f32,
}

/// A game type the menu offers (`GAME_TYPE_*` from deathmatch to jail
/// break; single player is the campaign's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GameType {
    /// `game_type_name`: the `_gametype` value ("dm").
    pub name: &'static str,
    /// `game_type_name_long` ("Deathmatch").
    pub title: &'static str,
    /// `map_info_type_from_game_type`: the maps that can host it.
    pub maps: u32,
    /// The score limit, `None` for the types without one (the menu's
    /// `g_no_point_limit`, disabled).
    pub limit: Option<Limit>,
    /// The cvar of the number of teams, for the team types.
    pub teams: Option<&'static str>,
}

const fn limit(label: &'static str, cvar: &'static str, min: f32, max: f32, step: f32) -> Option<Limit> {
    Some(Limit { label, cvar, min, max, step })
}

/// The menu's `default:` limit: the generic `g_scorelimit`.
const POINTS: Option<Limit> = limit("Point limit", "g_scorelimit", 5.0, 100.0, 5.0);

/// The game types in the menu's order (`GAME_TYPE_DEATHMATCH` to
/// `GAME_TYPE_JAILBREAK`).
pub const GAME_TYPES: &[GameType] = &[
    GameType { name: "dm", title: "Deathmatch", maps: TYPE_DEATHMATCH, limit: POINTS, teams: None },
    GameType { name: "tdm", title: "Team Deathmatch", maps: TYPE_TEAM_DEATHMATCH, limit: limit("Frag limit", "g_tdm_scorelimit", 5.0, 200.0, 5.0), teams: Some("g_tdm_teams") },
    GameType { name: "dom", title: "Domination", maps: TYPE_DOMINATION, limit: limit("Point limit", "g_dom_scorelimit", 50.0, 500.0, 10.0), teams: Some("g_dom_teams") },
    GameType { name: "ctf", title: "Capture The Flag", maps: TYPE_CTF, limit: limit("Capture limit", "g_ctf_scorelimit", 1.0, 20.0, 1.0), teams: None },
    GameType { name: "catf", title: "CTF with CA", maps: TYPE_CTF, limit: limit("Win limit", "g_catf_scorelimit", 1.0, 20.0, 1.0), teams: None },
    GameType { name: "ctft", title: "CTF with FT", maps: TYPE_CTF, limit: limit("Win limit", "g_ctft_scorelimit", 1.0, 20.0, 1.0), teams: None },
    GameType { name: "conq", title: "Conquest", maps: TYPE_CONQUEST, limit: None, teams: None },
    GameType { name: "kh", title: "Key Hunt", maps: TYPE_KEYHUNT, limit: limit("Point limit", "g_kh_scorelimit", 200.0, 1500.0, 50.0), teams: Some("g_kh_teams") },
    GameType { name: "khca", title: "Key Hunt with CA", maps: TYPE_KEYHUNT, limit: limit("Win limit", "g_khca_scorelimit", 1.0, 30.0, 1.0), teams: Some("g_kh_teams") },
    GameType { name: "khft", title: "Key Hunt with FT", maps: TYPE_KEYHUNT, limit: limit("Win limit", "g_khft_scorelimit", 1.0, 30.0, 1.0), teams: Some("g_kh_teams") },
    GameType { name: "ons", title: "Onslaught", maps: TYPE_ONSLAUGHT, limit: None, teams: None },
    GameType { name: "race", title: "Race", maps: TYPE_RACE, limit: limit("Laps", "g_race_scorelimit", 1.0, 25.0, 1.0), teams: None },
    GameType { name: "nexball", title: "Nexball", maps: TYPE_NEXBALL, limit: limit("Goals", "g_nexball_scorelimit", 1.0, 50.0, 1.0), teams: None },
    GameType { name: "cts", title: "CTS", maps: TYPE_CTS, limit: None, teams: None },
    GameType { name: "ft", title: "Freeze Tag", maps: TYPE_TEAM_DEATHMATCH, limit: limit("Win limit", "g_ft_scorelimit", 1.0, 50.0, 1.0), teams: Some("g_tdm_teams") },
    GameType { name: "ca", title: "Clan Arena", maps: TYPE_TEAM_DEATHMATCH, limit: limit("Win limit", "g_ca_scorelimit", 1.0, 50.0, 1.0), teams: Some("g_tdm_teams") },
    GameType { name: "surv", title: "Survival", maps: TYPE_SURVIVE, limit: None, teams: None },
    GameType { name: "lms", title: "Last Man Standing", maps: TYPE_DEATHMATCH, limit: POINTS, teams: None },
    GameType { name: "coop", title: "Cooperative", maps: TYPE_SINGLE, limit: None, teams: None },
    GameType { name: "sr", title: "Shooting Range", maps: TYPE_SHOOTINGRANGE, limit: None, teams: None },
    GameType { name: "chess", title: "Chess", maps: TYPE_CHESS, limit: None, teams: None },
    GameType { name: "jb", title: "Jail Break", maps: TYPE_JAILBREAK, limit: POINTS, teams: None },
];

/// The other cvars the teams slider sets with its own
/// (`gui_make_multi(e, "g_dom_teams g_kh_teams")`).
pub const TEAMS_ALSO: [&str; 2] = ["g_dom_teams", "g_kh_teams"];

/// The cvars the Create tab sets: written to the server's config even at
/// their defaults, since the server also reads the game's own
/// `config.cfg`, which may hold other values.
pub fn tab_cvars() -> Vec<&'static str> {
    let mut names = vec!["_gametype", "g_timelimit", "bot_number", "skill", "g_maplist", "rm", "sv_pin_code", "g_tdm_teams", "g_dom_teams", "g_kh_teams", "g_maplist_allow_frustrating", "g_profile"];
    names.extend(OLD_MUTATORS);
    for t in GAME_TYPES {
        if let Some(l) = t.limit {
            if !names.contains(&l.cvar) {
                names.push(l.cvar);
            }
        }
    }
    names
}

/// The most profiles `g_profile` takes from the Mutators dialog
/// (`GUI_REXUIZ_PROFILELIST_MAX`).
pub const PROFILES_MAX: usize = 4;

/// The profiles the Mutators dialog offers, from the names of the known
/// cvars: each `NAME_profile` but those starting with `g_`
/// (`str_array_cvar_list(h, "*_profile", "g_")`), as `NAME`, sorted.
/// A profile's cvars are `NAME_CVAR`, read over the defaults by the game
/// code when `g_profile` names it.
pub fn profiles(cvar_names: &[String]) -> Vec<String> {
    let mut out: Vec<String> = cvar_names.iter().filter(|n| !n.starts_with("g_")).filter_map(|n| n.strip_suffix("_profile")).filter(|n| !n.is_empty()).map(str::to_string).collect();
    out.sort();
    out.dedup();
    out
}

/// The profiles `g_profile` enables, in its order: names apart by spaces
/// or `+` (`cvar_init` reads both).
pub fn enabled_profiles(g_profile: &str) -> Vec<&str> {
    g_profile.split([' ', '+']).filter(|p| !p.is_empty()).collect()
}

/// `g_profile` with `profile` added at its end, unless it is there
/// already or [`PROFILES_MAX`] are; joined by single spaces.
pub fn profile_add(g_profile: &str, profile: &str) -> String {
    let mut list = enabled_profiles(g_profile);
    if !profile.is_empty() && !list.contains(&profile) && list.len() < PROFILES_MAX {
        list.push(profile);
    }
    list.join(" ")
}

/// `g_profile` without `profile`, joined by single spaces.
pub fn profile_remove(g_profile: &str, profile: &str) -> String {
    enabled_profiles(g_profile).into_iter().filter(|p| *p != profile).collect::<Vec<_>>().join(" ")
}

/// How the Create tab names `g_profile`
/// (`gui_rexuiz_dialog_mutators_profile_description`): "Default" when
/// empty, the list itself when it names several, else the profile's
/// `NAME_profile` text, else its name.
pub fn profile_description(g_profile: &str, cvar: &dyn Fn(&str) -> Option<String>) -> String {
    if g_profile.is_empty() {
        return "Default".into();
    }
    if g_profile.contains(' ') {
        return g_profile.into();
    }
    cvar(&format!("{g_profile}_profile")).filter(|s| !s.is_empty()).unwrap_or_else(|| g_profile.into())
}

/// The Old mutators dialog's cvars (`dialog_oldmutators.qc`), written to
/// the server's config with the tab's.
pub const OLD_MUTATORS: [&str; 34] = [
    "g_footsteps", "g_gravity", "g_runes", "g_grappling_hook", "g_jetpack", "g_pinata", "g_pinata_drop_all", "g_pickup_items", "g_pickup_weapons", "g_weapon_stay", "g_use_ammunition", "g_minstagib", "g_akimbo_weapons",
    "g_start_weapon_chainsaw", "g_start_weapon_laser", "g_start_weapon_shotgun", "g_start_weapon_uzi", "g_start_weapon_campingrifle", "g_start_weapon_grenadelauncher", "g_start_weapon_crylink", "g_start_weapon_hlac", "g_start_weapon_electro", "g_start_weapon_nex", "g_start_weapon_hagar", "g_start_weapon_rocketlauncher", "g_start_weapon_fireball", "g_start_weapon_hook", "g_start_weapon_porto", "g_start_weapon_supershotgun", "g_start_weapon_zapper",
    "g_start_ammo_shells", "g_start_ammo_rockets", "g_start_ammo_nails", "g_start_ammo_cells",
];

/// The Old mutators dialog's start weapons: label and weapon name of
/// `g_start_weapon_NAME`, in its order.
pub const START_WEAPONS: [(&str, &str); 17] = [
    ("Chainsaw", "chainsaw"), ("Laser", "laser"), ("Shotgun", "shotgun"), ("Uzi", "uzi"), ("Camping Rifle", "campingrifle"), ("Mortar", "grenadelauncher"), ("Crylink", "crylink"), ("HLAC", "hlac"), ("Electro", "electro"), ("Nex", "nex"), ("Hagar", "hagar"), ("Rocket Launcher", "rocketlauncher"),
    ("FireBall", "fireball"), ("HookGun", "hook"), ("Porto", "porto"), ("Supershotgun", "supershotgun"), ("Zapper", "zapper"),
];

/// The Old mutators summary the Create tab shows
/// (`gui_rexuiz_dialog_oldmutators_to_string`), from cvar `cvar`'s
/// number: "None" when no listed mutator is on.
pub fn old_mutators_summary(cvar: &dyn Fn(&str) -> f32) -> String {
    let mut on = Vec::new();
    for (test, name) in [
        (cvar("g_minstagib") != 0.0, "MinstaGib"),
        (cvar("g_start_weapon_laser") == 0.0, "No start weapons"),
        (cvar("g_gravity") < 800.0, "Low gravity"),
        (cvar("g_footsteps") != 0.0, "Steps"),
        (cvar("g_grappling_hook") != 0.0, "Hook"),
        (cvar("g_pinata") != 0.0, "Pinata"),
        (cvar("g_weapon_stay") != 0.0, "Weapons stay"),
        (cvar("g_jetpack") != 0.0, "Jet pack"),
    ] {
        if test {
            on.push(name);
        }
    }
    if on.is_empty() { "None".into() } else { on.join(", ") }
}

/// `game_type_from_name` with its aliases; `None` for an unknown name
/// (`game_type_current` then falls back to deathmatch).
pub fn game_type(name: &str) -> Option<&'static GameType> {
    let name = match name {
        "freeze" | "frezetag" => "ft",
        "clanarena" => "ca",
        "domination" => "dom",
        "conquest" => "conq",
        "keyhunt" => "kh",
        "onslaught" => "ons",
        "rc" => "race",
        "nb" => "nexball",
        "survive" => "surv",
        "shootingrange" => "sr",
        "jailbreak" => "jb",
        other => other,
    };
    GAME_TYPES.iter().find(|t| t.name == name)
}

/// `map_info_type_from_game_type(game_type_from_name(name))`, also for the
/// names the menu does not offer ("single"); 0 when unknown.
fn map_type(name: &str) -> u32 {
    match name {
        "single" => TYPE_SINGLE,
        _ => game_type(name).map_or(0, |t| t.maps),
    }
}

/// A map's `.mapinfo` as the menu reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapInfo {
    pub title: String,
    pub author: String,
    pub description: String,
    /// `TYPE_*` bits.
    pub types: u32,
    /// `FLAG_*` bits.
    pub flags: u32,
    /// `FEATURE_*` bits.
    pub features: u32,
}

impl MapInfo {
    /// `map_info_get_by_name`'s reading: `cvar` gives the game cvars the
    /// `type` lines depend on (`g_tdm_use_dm_maps`...). Unknown lines and
    /// comments (`#`, `//`, `_`) are skipped.
    pub fn parse(text: &str, cvar: &dyn Fn(&str) -> f32) -> Self {
        let mut m = Self { title: "<TITLE>".into(), author: "<AUTHOR>".into(), description: "<DESCRIPTION>".into(), ..Self::default() };
        for line in text.lines() {
            let line = line.trim_end_matches('\r');
            if line.is_empty() || line.starts_with('#') || line.starts_with("//") || line.starts_with('_') {
                continue;
            }
            let (key, rest) = line.split_once(' ').unwrap_or((line, ""));
            match key {
                "title" => m.title = rest.to_string(),
                "description" => m.description = rest.to_string(),
                "author" => m.author = rest.to_string(),
                "has" => {
                    if rest.split(' ').next() == Some("weapons") {
                        m.features |= FEATURE_WEAPONS;
                    }
                }
                "hidden" => m.flags |= FLAG_HIDDEN,
                "forbidden" => m.flags |= FLAG_FORBIDDEN,
                "frustrating" => m.flags |= FLAG_FRUSTRATING,
                "type" | "gametype" => {
                    let name = rest.split(' ').next().unwrap_or("");
                    m.types |= map_type(name);
                    // In this order, each seeing the ones before.
                    let rules = [
                        (TYPE_DEATHMATCH, "g_tdm_use_dm_maps", TYPE_TEAM_DEATHMATCH),
                        (TYPE_RACE, "g_cts_use_race_maps", TYPE_CTS),
                        (TYPE_CTF, "g_tdm_use_ctf_maps", TYPE_TEAM_DEATHMATCH),
                        (TYPE_TEAM_DEATHMATCH, "g_dm_use_tdm_maps", TYPE_DEATHMATCH),
                        (TYPE_TEAM_DEATHMATCH, "g_kh_use_tdm_maps", TYPE_KEYHUNT),
                    ];
                    for (has, name, adds) in rules {
                        if m.types & has != 0 && cvar(name) != 0.0 {
                            m.types |= adds;
                        }
                    }
                }
                _ => {}
            }
        }
        m
    }

    /// The title shown in the list: "bspname: title" (`maplist.qc`).
    pub fn label(&self, map: &str) -> String {
        format!("{map}: {}", self.title)
    }
}

/// The pictures `map_info_get_by_name` tries for map `map`, in its order
/// (each with any image extension): its own beside the BSP, a level
/// shot, a small one, then the game's "no map" picture.
pub fn picture_names(map: &str) -> [String; 4] {
    [format!("maps/{map}"), format!("levelshots/{map}"), format!("gfx/{map}_mini"), "gfx/m_nomap".into()]
}

/// The map info dialog's features line: "Full item placement" with
/// [`FEATURE_WEAPONS`], else "MinstaGib only".
pub fn features_text(features: u32) -> &'static str {
    if features & FEATURE_WEAPONS != 0 { "Full item placement" } else { "MinstaGib only" }
}

/// `map_info_generate`: the `.mapinfo` text the game writes for a map
/// without one, from its entities (`entities`: the `.ent` file or the
/// BSP's entity lump); `defrag` when `scripts/<map>.defi` exists. Its
/// `type` lines are then read as any mapinfo's ([`MapInfo::parse`]).
pub fn generate(entities: &str, defrag: bool) -> String {
    let mut types = 0u32;
    let mut weapons = false;
    let (mut title, mut author, mut description) = ("<TITLE>".to_string(), "<AUTHOR>".to_string(), "<DESCRIPTION>".to_string());
    if defrag {
        types |= TYPE_CTS;
    } else {
        let (mut mins, mut maxs) = ([0f32; 3], [0f32; 3]);
        let (mut spawnpoints, mut places) = (0, false);
        for (i, e) in rexuiz_assets::entities::parse(entities).iter().enumerate() {
            if i == 0 && e.classname() == "worldspawn" {
                if let Some(a) = e.get("author") {
                    author = a.to_string();
                }
                if let Some(d) = e.get("_description") {
                    description = d.to_string();
                }
                if let Some(m) = e.get("message") {
                    match m.split_once(" by ") {
                        Some((t, a)) if author == "<AUTHOR>" => {
                            title = t.to_string();
                            author = a.to_string();
                        }
                        _ => title = m.to_string(),
                    }
                }
                continue;
            }
            if let Some(o) = e.vec3("origin") {
                for k in 0..3 {
                    mins[k] = mins[k].min(o[k]);
                    maxs[k] = maxs[k].max(o[k]);
                }
            }
            if e.float("race_place").is_some_and(|p| p > 0.0) {
                places = true;
            }
            let c = e.classname();
            match c {
                "dom_controlpoint" => types |= TYPE_DOMINATION,
                "item_flag_team2" | "team_CTF_blueflag" => types |= TYPE_CTF,
                "onslaught_generator" => types |= TYPE_ONSLAUGHT,
                "info_player_team1" | "info_player_team2" | "info_player_start" | "info_player_deathmatch" => spawnpoints += 1,
                "trigger_race_checkpoint" => types |= TYPE_RACE,
                "target_startTimer" => types |= TYPE_CTS,
                "shootingrange_target" => types |= TYPE_SHOOTINGRANGE,
                _ if c.starts_with("weapon_") => weapons = true,
                _ if c.starts_with("nexball_") || c.starts_with("ball") => types |= TYPE_NEXBALL,
                _ => {}
            }
        }
        let diameter = (0..3).map(|k| (maxs[k] - mins[k]).powi(2)).sum::<f32>().sqrt();
        let two_bases = types & (TYPE_CTF | TYPE_RACE | TYPE_NEXBALL);
        if two_bases != 0 && types == two_bases {
            // A CTF-only or race-only map: too symmetric for the others.
        } else if types & TYPE_CTS == 0 {
            types |= TYPE_DEATHMATCH;
            if spawnpoints >= 8 && diameter > 4096.0 {
                types |= TYPE_TEAM_DEATHMATCH;
            }
            if spawnpoints >= 12 && diameter > 5120.0 {
                types |= TYPE_KEYHUNT;
            }
        }
        if types & TYPE_RACE != 0 && !places {
            types = (types & !TYPE_RACE) | TYPE_CTS;
        }
    }
    let mut text = format!("title {title}\ndescription {description}\nauthor {author}\n");
    text.push_str(if weapons { "has weapons\n" } else { "// uncomment this if you added weapon pickups: has weapons\n" });
    for (bit, line) in [
        (TYPE_DEATHMATCH, "type dm 30 20"),
        (TYPE_TEAM_DEATHMATCH, "type tdm 50 20 2"),
        (TYPE_DOMINATION, "type dom 200 20"),
        (TYPE_CTF, "type ctf 300 20 10"),
        (TYPE_KEYHUNT, "type kh 1000 20 3"),
        (TYPE_RACE, "type rc 20 5 7 15"),
        (TYPE_ONSLAUGHT, "type ons 20"),
        (TYPE_NEXBALL, "type nexball 5 20"),
        (TYPE_CTS, "type cts 20 -1"),
    ] {
        if types & bit != 0 {
            text.push_str(line);
            text.push('\n');
        }
    }
    text
}

/// The entity text of a BSP file: lump 0 of a Quake 3 or Quake 2 map
/// (`IBSP`/`RBSP`/`FBSP`, lumps after the version at byte 8) or of a
/// Quake 1 map (version 29 or `BSP2`, lumps at byte 4). `None` when the
/// file is none of these or the lump lies outside it.
pub fn bsp_entities(bsp: &[u8]) -> Option<String> {
    let word = |at: usize| bsp.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let lumps = match bsp.get(0..4)? {
        b"IBSP" | b"RBSP" | b"FBSP" => 8,
        b"BSP2" => 4,
        _ if word(0)? == 29 => 4,
        _ => return None,
    };
    let (offset, length) = (word(lumps)?, word(lumps + 4)?);
    let lump = bsp.get(offset..offset.checked_add(length)?)?;
    let end = lump.iter().position(|&b| b == 0).unwrap_or(lump.len());
    Some(String::from_utf8_lossy(&lump[..end]).into_owned())
}

/// The maps of `vfs` with their information, sorted by name
/// (`map_info_filter_game_type` over every `maps/*.bsp`); a map without a
/// `.mapinfo` gets the generated one ([`generate`]). Names with a `/` are
/// skipped, as the game does.
pub fn maps(vfs: &rexuiz_assets::Vfs, cvar: &dyn Fn(&str) -> f32) -> Vec<(String, MapInfo)> {
    let mut out: Vec<(String, MapInfo)> = vfs
        .list("maps/", ".bsp")
        .into_iter()
        .filter_map(|path| {
            let stem = path.strip_prefix("maps/")?.strip_suffix(".bsp")?.to_string();
            if stem.contains('/') {
                return None;
            }
            let text = match vfs.read(&format!("maps/{stem}.mapinfo")) {
                Some(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
                None => {
                    let entities = vfs
                        .read(&format!("maps/{stem}.ent"))
                        .map(|b| String::from_utf8_lossy(&b).into_owned())
                        .or_else(|| vfs.read(&path).and_then(|b| bsp_entities(&b)))?;
                    generate(&entities, vfs.exists(&format!("scripts/{stem}.defi")))
                }
            };
            Some((stem, MapInfo::parse(&text, cvar)))
        })
        .collect();
    out.sort_by_key(|(name, _)| name.to_ascii_lowercase());
    out.dedup_by(|a, b| a.0.eq_ignore_ascii_case(&b.0));
    out
}

/// `map_info_forbidden_flags` and `map_info_required_flags` of the menu
/// for `g_maplist_allow_frustrating` (`frustrating`): hidden and
/// forbidden maps never list; frustrating ones list at 1, only they at 2.
pub fn listed(info: &MapInfo, types: u32, frustrating: f32) -> bool {
    let mut forbidden = FLAG_FORBIDDEN | FLAG_HIDDEN;
    if frustrating == 0.0 {
        forbidden |= FLAG_FRUSTRATING;
    }
    let required = if frustrating > 1.0 { FLAG_FRUSTRATING } else { 0 };
    info.types & types != 0 && info.flags & forbidden == 0 && info.flags & required == required
}

/// The maps the All button puts in the rotation (`gui_rexuiz_maplist_all`):
/// any type, only the forbidden ones left out.
pub fn listed_all(info: &MapInfo) -> bool {
    info.types & TYPE_ALL != 0 && info.flags & FLAG_FORBIDDEN == 0
}

/// `menu_public`: who can find and join the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// -1: only this computer (`sv_public -1`, and the viewer binds the
    /// server to the loopback).
    Single,
    /// 0: not on the master server; joinable by address.
    Private,
    /// 1: listed on the master server.
    Public,
}

/// What the Start button sends to the server, from the player's game
/// cvars (`gui_rexuiz_maplist_start`).
#[derive(Clone, Debug, PartialEq)]
pub struct Start {
    /// The map's name, without `maps/` and `.bsp`.
    pub map: String,
    pub mode: Mode,
    /// `maxplayers`: `max(bot_number + 1, minplayers, menu_maxplayers)`,
    /// at least 2 (DarkPlaces only opens its UDP ports for more than one).
    pub max_players: u32,
    /// `minplayers` (`menu_minplayers`; 0 in single player).
    pub min_players: u32,
    /// `hostname`, when `menu_use_default_hostname` is on: "NAME's Rexuiz
    /// server" with the player's name without colours.
    pub hostname: Option<String>,
    /// The UDP port (`port`).
    pub port: u16,
    /// A campaign level instead of the Create tab's match.
    pub campaign: Option<crate::campaign::Start>,
    /// A saved game's slot to load instead ([`crate::saves`]), and the
    /// downloaded packs (`dlcache/`) to mount first: the one holding its
    /// map, which a server mounts only as a map starts.
    pub load: Option<u32>,
    pub packs: Vec<String>,
}

impl Start {
    /// The start of `map` with the cvars `cvar` reads (numbers) and the
    /// player's name `name` (colours removed).
    pub fn new(map: &str, cvar: &dyn Fn(&str) -> f32, name: &str, port: u16) -> Self {
        let mode = match cvar("menu_public") {
            p if p < 0.0 => Mode::Single,
            p if p > 0.0 => Mode::Public,
            _ => Mode::Private,
        };
        let min_players = if mode == Mode::Single { 0 } else { cvar("menu_minplayers").max(0.0) as u32 };
        let bots = cvar("bot_number").max(0.0) as u32;
        let max_players = (bots + 1).max(min_players).max(cvar("menu_maxplayers").max(0.0) as u32).max(2);
        let hostname = (cvar("menu_use_default_hostname") != 0.0).then(|| format!("{name}'s Rexuiz server"));
        Self { map: map.to_string(), mode, max_players, min_players, hostname, port, campaign: None, load: None, packs: Vec::new() }
    }

    /// A campaign level (`campaign_setup`): single player, its bots'
    /// slots, the player's server name.
    pub fn campaign(level: crate::campaign::Start, name: &str, port: u16) -> Self {
        let map = level.level().map.to_string();
        Self { map, mode: Mode::Single, max_players: level.max_players(), min_players: 0, hostname: Some(format!("{name}'s Rexuiz server")), port, campaign: Some(level), load: None, packs: Vec::new() }
    }

    /// The saved game of `slot` on `map` (`gui_rexuiz_dialog_saveload_game_load`:
    /// `set _restore_game 1; maxplayers 1; load slotN`).
    pub fn load(slot: u32, map: &str, name: &str, port: u16) -> Self {
        Self { map: map.to_string(), mode: Mode::Single, max_players: 1, min_players: 0, hostname: Some(format!("{name}'s Rexuiz server")), port, campaign: None, load: Some(slot), packs: Vec::new() }
    }

    /// The text of [`CFG_NAME`]: the player's game cvars `game` (name,
    /// value), then the start's own settings, which win.
    pub fn config(&self, game: &std::collections::BTreeMap<String, String>) -> String {
        let mut text = String::from("// Written by the Rexuiz viewer each time it starts a server: the\n// player's settings, then the Create tab's. Changes are lost.\n");
        for (name, value) in game {
            // Names are cvar names; the value is quoted, its quotes and
            // line ends dropped (the console has no escapes).
            if name.chars().all(|c| c.is_ascii_alphanumeric() || "_.-+".contains(c)) {
                let value: String = value.chars().filter(|c| !matches!(c, '"' | '\n' | '\r' | ';')).collect();
                text.push_str(&format!("set {name} \"{value}\"\n"));
            }
        }
        let public = match self.mode {
            Mode::Single => -1,
            Mode::Private => 0,
            Mode::Public => 1,
        };
        text.push_str(&format!("set sv_public {public}\nset minplayers {}\n", self.min_players));
        match (&self.campaign, self.load) {
            (Some(level), _) => text.push_str(&level.config()),
            // The save's server code sets the campaign up again
            // (`campaign_preinit` with `_restore_game`).
            (None, Some(_)) => {}
            (None, None) => text.push_str("set g_campaign 0\n"),
        }
        if self.mode == Mode::Single {
            text.push_str("set net_address 127.0.0.1\nset net_address_ipv6 ::1\n");
        }
        if let Some(h) = &self.hostname {
            let h: String = h.chars().filter(|c| !matches!(c, '"' | '\n' | '\r' | ';')).collect();
            text.push_str(&format!("set hostname \"{h}\"\n"));
        }
        // `menu_loadmap_prepare`'s shuffle of the rotation (the `_init`
        // map's game code runs it), then the map to go to; a load starts
        // from the command line instead ([`Start::arguments`]).
        if self.load.is_none() {
            text.push_str(&format!("g_maplist_shufflenow\nset nextmap \"{}\"\n", self.map));
        }
        // `curl --pak` mounts a pack already downloaded at once, as the
        // game's `dlc_load` does (in the file: on the command line its
        // `--pak` would start a new option).
        for pack in &self.packs {
            let pack: String = pack.chars().filter(|c| !matches!(c, '"' | '\n' | '\r' | ';')).collect();
            text.push_str(&format!("curl --pak \"{pack}\"\n"));
        }
        text
    }

    /// The server's command line after the program: its folders, then the
    /// config it executes as it starts, the port and the slots (the map
    /// comes from the config's `nextmap`).
    pub fn arguments(&self, folders: &Folders) -> Vec<String> {
        let mut a = vec!["-basedir".to_string(), folders.base.display().to_string()];
        if let Some(user) = &folders.user {
            a.extend(["-userdir".to_string(), user.display().to_string()]);
        }
        a.extend(["+set".into(), "serverconfig".into(), CFG_NAME.into()]);
        for (command, value) in [("port", self.port.to_string()), ("maxplayers", self.max_players.to_string())] {
            a.push(format!("+{command}"));
            a.push(value);
        }
        // A load runs the config itself and then loads: a server running
        // after the command line skips `startmap_dm` (and its `map
        // _init/_init`, which would replace the loaded game).
        if let Some(slot) = self.load {
            a.extend(["+exec".into(), CFG_NAME.into()]);
            a.extend(["+set".into(), "_restore_game".into(), "1".into(), "+load".into(), format!("slot{slot}")]);
        }
        a
    }
}

/// Where the dedicated server is and the folders it reads.
#[derive(Clone, Debug, PartialEq)]
pub struct Folders {
    /// Rexuiz's dedicated server; `None` when the install has none (the
    /// Rust server hosts then, [`Engine`]).
    pub program: Option<PathBuf>,
    /// `-basedir`: the Rexuiz install (holding `data/`).
    pub base: PathBuf,
    /// `-userdir`: the folder of the player's own `data/` (`~/.rexuiz`).
    pub user: Option<PathBuf>,
    /// The game's own program, run with `-dedicated` for the games only
    /// this computer joins: the dedicated build leaves out `save` and
    /// `load` (`CONFIG_SV`), which single player needs ([`crate::saves`]).
    pub game: Option<PathBuf>,
}

impl Folders {
    /// The `data/` folder the config goes to: the user's, else the
    /// install's.
    pub fn data(&self) -> PathBuf {
        self.user.as_ref().unwrap_or(&self.base).join("data")
    }
}

/// The names the dedicated server has in a Rexuiz install, for this
/// system and processor: `linux-bins/<arch>/rexuiz-dedicated` on Linux
/// (the `server/` scripts around it also update the install, so they are
/// not used), `rexuiz-dedicated*.exe` on Windows, `rexuiz-dedicated`
/// elsewhere.
fn candidates(base: &Path) -> Vec<PathBuf> {
    let arch = match std::env::consts::ARCH {
        "x86" => "i686",
        other => other,
    };
    if cfg!(target_os = "linux") {
        vec![base.join("linux-bins").join(arch).join("rexuiz-dedicated"), base.join("rexuiz-dedicated")]
    } else if cfg!(windows) {
        let bits = if cfg!(target_pointer_width = "64") { "x86_64" } else { "i686" };
        vec![base.join(format!("rexuiz-dedicated-{bits}.exe")), base.join("rexuiz-dedicated.exe")]
    } else {
        vec![base.join("rexuiz-dedicated")]
    }
}

/// The game's own program in a Rexuiz install, as [`candidates`] the
/// server's: `linux-bins/<arch>/rexuiz-sdl` on Linux.
fn game_candidates(base: &Path) -> Vec<PathBuf> {
    let arch = match std::env::consts::ARCH {
        "x86" => "i686",
        other => other,
    };
    if cfg!(target_os = "linux") {
        vec![base.join("linux-bins").join(arch).join("rexuiz-sdl")]
    } else if cfg!(windows) {
        let bits = if cfg!(target_pointer_width = "64") { "x86_64" } else { "i686" };
        vec![base.join(format!("rexuiz-sdl-{bits}.exe")), base.join(format!("rexuiz-{bits}.exe")), base.join("rexuiz-sdl.exe"), base.join("rexuiz.exe")]
    } else {
        vec![base.join("Rexuiz.app/Contents/MacOS/rexuiz-sdl"), base.join("rexuiz-sdl")]
    }
}

/// Find the dedicated server for the game folders `dirs` (the install's
/// `data/` first, then the user's, as [`rexuiz_assets::default_game_dirs`]
/// gives them): `program` when given (`viewer_server_binary`), else the
/// install's ([`candidates`]), `None` when there is none (as on
/// Android, where none can run): the Rust server hosts alone then.
/// `None` without game folders.
pub fn find(dirs: &[PathBuf], program: Option<&Path>) -> Option<Folders> {
    let parent = |d: &PathBuf| d.parent().map(Path::to_path_buf);
    let base = parent(dirs.first()?)?;
    let user = dirs.get(1).and_then(parent).filter(|u| *u != base);
    let program = match program {
        Some(p) => p.is_file().then(|| p.to_path_buf()),
        None => candidates(&base).into_iter().find(|p| p.is_file()),
    };
    let game = game_candidates(&base).into_iter().find(|p| p.is_file());
    Some(Folders { program, base, user, game })
}

/// A UDP port free on this computer from `first` (the `port` cvar) on:
/// the first of 16 that binds, else `first`.
pub fn free_port(first: u16) -> u16 {
    (0..16).map(|i| first.saturating_add(i)).find(|&p| std::net::UdpSocket::bind(("0.0.0.0", p)).is_ok()).unwrap_or(first)
}

/// The output lines the server's log keeps.
const LOG_LINES: usize = 200;
/// The line the game prints once its map runs (`game_type_init`).
const READY: &str = "--- Game started ---";

/// What the server printed, shared with the threads reading it.
#[derive(Debug, Default)]
pub struct Log {
    /// The last [`LOG_LINES`] lines.
    pub lines: VecDeque<String>,
    /// The map runs.
    pub ready: bool,
    /// The output closed: the server ended.
    pub ended: bool,
}

impl Log {
    /// Keep `line`, and note the map running.
    pub fn push(&mut self, line: String) {
        if line.contains(READY) {
            self.ready = true;
        }
        if self.lines.len() == LOG_LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
    }

    /// The last `n` lines, oldest first, for an error.
    pub fn tail(&self, n: usize) -> String {
        let skip = self.lines.len().saturating_sub(n);
        self.lines.iter().skip(skip).cloned().collect::<Vec<_>>().join("\n")
    }
}

/// Which server hosts (`viewer_server`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    /// The Rust server, in a thread of the viewer ([`rexuiz_server`]).
    Rust,
    /// Rexuiz's own program, in a process.
    Rexuiz,
}

impl Engine {
    /// The server for `start` with `folders` and the `viewer_server`
    /// setting: `rexuiz` uses Rexuiz's programs when they are there (the
    /// game's own for a game this computer alone joins, which saves);
    /// anything else (`auto`, the default, or `rust`) the Rust server,
    /// which saves and loads in the same format.
    pub fn choose(setting: &str, folders: &Folders, start: &Start) -> Self {
        let rexuiz = setting.trim() == "rexuiz" && (folders.program.is_some() || (start.mode == Mode::Single && folders.game.is_some()));
        if rexuiz { Self::Rexuiz } else { Self::Rust }
    }
}

/// The process or thread serving.
enum Backend {
    Process(std::process::Child),
    /// The console's lines go through `control`; the thread ends on
    /// `quit`.
    Thread { control: std::sync::mpsc::Sender<String>, thread: std::thread::JoinHandle<()> },
}

/// A running server; dropping it stops it (`quit`, then a kill after two
/// seconds; a thread is left to end alone).
pub struct Hosted {
    backend: Backend,
    /// The player's `config.cfg`, kept from the server's `saveconfig`
    /// ([`crate::saves::ConfigGuard`]), checked twice a second until the
    /// server stops, and the flag that stops the checks.
    pub guard: Arc<Mutex<crate::saves::ConfigGuard>>,
    guarding: Arc<std::sync::atomic::AtomicBool>,
    /// The address to join: the loopback and the server's port.
    pub address: std::net::SocketAddr,
    pub log: Arc<Mutex<Log>>,
    /// What runs: the program started (the dedicated server or the
    /// game's own), or the Rust server.
    pub program: String,
    /// It is the game's own, which can `save` (a game for this computer).
    pub saves: bool,
}

impl Hosted {
    /// Start the server of `start` with `folders` on `engine`, the
    /// player's game cvars `game` written to its config first. When the
    /// Rust server cannot start, Rexuiz's takes over if there is one.
    pub fn start(folders: &Folders, start: &Start, game: &std::collections::BTreeMap<String, String>, engine: Engine) -> anyhow::Result<Self> {
        use anyhow::Context;
        let data = folders.data();
        std::fs::create_dir_all(&data).with_context(|| format!("creating {}", data.display()))?;
        let cfg = data.join(CFG_NAME);
        std::fs::write(&cfg, start.config(game)).with_context(|| format!("writing {}", cfg.display()))?;
        if engine == Engine::Rust {
            match Self::start_rust(folders, start) {
                Ok(hosted) => return Ok(hosted),
                Err(e) if folders.program.is_some() => eprintln!("the Rust server did not start ({e:#}): Rexuiz's instead"),
                Err(e) => return Err(e),
            }
        }
        // The game's own program for a game only this computer joins (it
        // can save and load), else the dedicated server.
        let (program, game_program) = match (&folders.game, start.mode, &folders.program) {
            (Some(g), Mode::Single, _) => (g.clone(), true),
            (_, _, Some(p)) => (p.clone(), false),
            (Some(g), _, None) => (g.clone(), true),
            (None, _, None) => anyhow::bail!("Rexuiz's dedicated server was not found"),
        };
        // The install ships the server without its executable bit; the
        // game's own launch script (`server/rexuiz-linux-dedicated-*`)
        // sets 755 at each start, and so does the viewer when the bit is
        // missing.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(meta) = std::fs::metadata(&program) {
                if meta.permissions().mode() & 0o111 == 0 {
                    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).with_context(|| format!("making {} executable", program.display()))?;
                }
            }
        }
        let mut command = std::process::Command::new(&program);
        if game_program {
            // No window, sound nor input: SDL's dummy video if it looks.
            command.arg("-dedicated").env("SDL_VIDEODRIVER", "dummy");
        }
        command.args(start.arguments(folders)).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
        // Its libraries (libcurl's fallback) lie beside it.
        if cfg!(target_os = "linux") {
            if let Some(dir) = program.parent() {
                let mut paths: Vec<PathBuf> = std::env::var_os("LD_LIBRARY_PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
                paths.push(dir.to_path_buf());
                if let Ok(joined) = std::env::join_paths(paths) {
                    command.env("LD_LIBRARY_PATH", joined);
                }
            }
        }
        let mut child = command.spawn().with_context(|| format!("starting {}", program.display()))?;
        let log = Arc::new(Mutex::new(Log::default()));
        // Both outputs read to their end, so the server never blocks on a
        // full pipe; the log ends with the first to close.
        let readers: Vec<Box<dyn std::io::Read + Send>> = [child.stdout.take().map(|o| Box::new(o) as Box<dyn std::io::Read + Send>), child.stderr.take().map(|e| Box::new(e) as Box<dyn std::io::Read + Send>)].into_iter().flatten().collect();
        for reader in readers {
            let log = log.clone();
            std::thread::spawn(move || {
                for line in std::io::BufReader::new(reader).lines() {
                    let Ok(line) = line else { break };
                    log.lock().unwrap_or_else(|e| e.into_inner()).push(line);
                }
                log.lock().unwrap_or_else(|e| e.into_inner()).ended = true;
            });
        }
        let address = std::net::SocketAddr::from(([127, 0, 0, 1], start.port));
        let (guard, guarding) = Self::guard_config(&data);
        Ok(Self { backend: Backend::Process(child), address, log, guard, guarding, program: program.display().to_string(), saves: game_program })
    }

    /// Start the Rust server in a thread on the game folders, with the
    /// config [`Hosted::start`] wrote (`serverconfig`, which Rexuiz's
    /// `startmap_dm` runs), the port and the slots; ready once it
    /// listens. Errors: the thread could not start, or the server stopped
    /// before listening (no game data, no map, the port in use).
    fn start_rust(folders: &Folders, start: &Start) -> anyhow::Result<Self> {
        let dirs: Vec<PathBuf> = std::iter::once(folders.base.join("data")).chain(folders.user.as_ref().map(|u| u.join("data"))).collect();
        let options = rexuiz_server::host::Options {
            dirs,
            port: start.port,
            max_players: start.max_players,
            map: None,
            commands: Self::rust_commands(start),
        };
        let log = Arc::new(Mutex::new(Log::default()));
        let (control, lines) = std::sync::mpsc::channel::<String>();
        let (bound_tx, bound) = std::sync::mpsc::channel::<anyhow::Result<u16>>();
        let thread = {
            let log = log.clone();
            std::thread::Builder::new().name("rust-server".into()).stack_size(rexuiz_server::host::STACK_SIZE).spawn(move || {
                let print_log = log.clone();
                let mut print = |line: &str| print_log.lock().unwrap_or_else(|e| e.into_inner()).push(line.to_string());
                let listened = bound_tx.clone();
                let result = rexuiz_server::host::run(options, &lines, &mut print, &mut |port| {
                    let _ = listened.send(Ok(port));
                });
                let mut l = log.lock().unwrap_or_else(|e| e.into_inner());
                if let Err(e) = result {
                    l.push(format!("error: {e:#}"));
                    let _ = bound_tx.send(Err(e));
                }
                l.ended = true;
            })?
        };
        let port = bound.recv().map_err(|_| anyhow::anyhow!("the Rust server stopped"))??;
        let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let (guard, guarding) = Self::guard_config(&folders.data());
        // A game for this computer alone saves, as on the game's own
        // program.
        let saves = start.mode == Mode::Single;
        Ok(Self { backend: Backend::Thread { control, thread }, address, log, guard, guarding, program: "the Rust server".into(), saves })
    }

    /// The Rust server's first commands: the config Rexuiz's
    /// `startmap_dm` runs (`serverconfig`); for a saved game, the config
    /// at once and then `load`, as [`Start::arguments`] gives Rexuiz's.
    fn rust_commands(start: &Start) -> Vec<String> {
        let mut commands = vec![format!("set serverconfig {CFG_NAME}")];
        if let Some(slot) = start.load {
            commands.extend([format!("exec {CFG_NAME}"), "set _restore_game 1".into(), format!("load slot{slot}")]);
        }
        commands
    }

    /// Keep the player's `config.cfg` in `data` from the server's
    /// `saveconfig`, checked twice a second until the flag is cleared.
    fn guard_config(data: &Path) -> (Arc<Mutex<crate::saves::ConfigGuard>>, Arc<std::sync::atomic::AtomicBool>) {
        let guard = Arc::new(Mutex::new(crate::saves::ConfigGuard::new(data)));
        let guarding = Arc::new(std::sync::atomic::AtomicBool::new(true));
        {
            let (guard, guarding) = (guard.clone(), guarding.clone());
            std::thread::spawn(move || {
                while guarding.load(std::sync::atomic::Ordering::Relaxed) {
                    guard.lock().unwrap_or_else(|e| e.into_inner()).check();
                    std::thread::sleep(std::time::Duration::from_millis(500));
                }
            });
        }
        (guard, guarding)
    }

    /// Run `command` on the server's console.
    pub fn command(&mut self, command: &str) {
        let line: String = command.chars().filter(|c| *c != '\n').collect();
        match &mut self.backend {
            Backend::Process(child) => {
                if let Some(stdin) = &mut child.stdin {
                    let _ = stdin.write_all(format!("{line}\n").as_bytes()).and_then(|()| stdin.flush());
                }
            }
            Backend::Thread { control, .. } => {
                let _ = control.send(line);
            }
        }
    }

    /// Save the game in the player's `slot` with the `description`
    /// (`gui_rexuiz_dialog_saveload_game_save`).
    pub fn save(&mut self, slot: u32, description: &str) {
        self.guard.lock().unwrap_or_else(|e| e.into_inner()).set(&format!("_slot_description{slot}"), description);
        self.command(&format!("save slot{slot}"));
    }

    /// The process id; the viewer's own for the Rust server.
    pub fn id(&self) -> u32 {
        match &self.backend {
            Backend::Process(child) => child.id(),
            Backend::Thread { .. } => std::process::id(),
        }
    }
}

/// Host `map` with `folders`' server and the Create tab's settings of
/// `config` (the player named `name`, colours removed): the port is
/// `port`'s, or the next free one.
pub fn host(config: &crate::config::Config, folders: &Folders, map: &str, name: &str) -> anyhow::Result<Hosted> {
    let port = free_port(config.game_number("port", 26000.0).clamp(1.0, 65535.0) as u16);
    host_start(config, folders, &Start::new(map, &|n| config.game_number(n, 0.0), name, port))
}

/// [`host`] for a campaign level `level`.
pub fn host_campaign(config: &crate::config::Config, folders: &Folders, level: crate::campaign::Start, name: &str) -> anyhow::Result<Hosted> {
    let port = free_port(config.game_number("port", 26000.0).clamp(1.0, 65535.0) as u16);
    host_start(config, folders, &Start::campaign(level, name, port))
}

/// Load the saved game of `slot` (on `map`) with `folders`' server, as
/// [`host`] does a map.
pub fn host_load(config: &crate::config::Config, folders: &Folders, slot: u32, map: &str, name: &str) -> anyhow::Result<Hosted> {
    let port = free_port(config.game_number("port", 26000.0).clamp(1.0, 65535.0) as u16);
    let mut start = Start::load(slot, map, name, port);
    let dirs: Vec<PathBuf> = std::iter::once(folders.base.join("data")).chain(folders.user.as_ref().map(|u| u.join("data"))).collect();
    // The packs of what the saved game had loaded, its map's first.
    let pack = rexuiz_assets::vfs::Vfs::new().mount_cached_map(&dirs, map);
    start.packs = pack.and_then(|p| Some(p.file_name()?.to_string_lossy().into_owned())).into_iter().collect();
    let text = std::fs::read(folders.data().join(crate::saves::file_name(slot))).map(|t| String::from_utf8_lossy(&t).into_owned()).unwrap_or_default();
    for pack in crate::saves::packs_for(&dirs, &crate::saves::precached(&text)) {
        if !start.packs.contains(&pack) {
            start.packs.push(pack);
        }
    }
    host_start(config, folders, &start)
}

/// Start the server of `start` with the player's game cvars and the
/// Create tab's.
fn host_start(config: &crate::config::Config, folders: &Folders, start: &Start) -> anyhow::Result<Hosted> {
    let mut cvars = config.game.clone();
    for name in tab_cvars() {
        if let Some(v) = config.game_cvar(name) {
            cvars.insert(name.to_string(), v);
        }
    }
    let engine = Engine::choose(&config.game_cvar("viewer_server").unwrap_or_default(), folders, start);
    Hosted::start(folders, start, &cvars, engine)
}

/// Wait for the server of `log` to run its map, `timeout` at most; an
/// error with its last lines when it ends first or takes too long.
pub fn wait_ready(log: &Mutex<Log>, timeout: std::time::Duration) -> anyhow::Result<()> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        {
            let l = log.lock().unwrap_or_else(|e| e.into_inner());
            if l.ready {
                return Ok(());
            }
            if l.ended {
                anyhow::bail!("the server stopped:\n{}", l.tail(6));
            }
            if std::time::Instant::now() > deadline {
                anyhow::bail!("the server did not start in {} s:\n{}", timeout.as_secs(), l.tail(6));
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

impl Drop for Hosted {
    fn drop(&mut self) {
        self.command("quit");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        match &mut self.backend {
            Backend::Process(child) => {
                while std::time::Instant::now() < deadline && matches!(child.try_wait(), Ok(None)) {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                if matches!(child.try_wait(), Ok(None)) {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            }
            Backend::Thread { thread, .. } => {
                while std::time::Instant::now() < deadline && !thread.is_finished() {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            }
        }
        // A last look once it is gone.
        self.guarding.store(false, std::sync::atomic::Ordering::Relaxed);
        self.guard.lock().unwrap_or_else(|e| e.into_inner()).check();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cvars(on: &'static [&'static str]) -> impl Fn(&str) -> f32 {
        move |name| if on.contains(&name) { 1.0 } else { 0.0 }
    }

    #[test]
    fn mutator_profiles() {
        let names: Vec<String> = ["minsta_profile", "g_profile", "duel_profile", "minsta_inherit", "duel_profile", "cl_x"].map(String::from).to_vec();
        assert_eq!(profiles(&names), ["duel", "minsta"]);
        assert_eq!(enabled_profiles(" minsta+duel  cra"), ["minsta", "duel", "cra"]);
        assert_eq!(profile_add("minsta+duel", "cra"), "minsta duel cra");
        assert_eq!(profile_add("minsta", "minsta"), "minsta");
        assert_eq!(profile_add("a b c d", "e"), "a b c d");
        assert_eq!(profile_remove("a b+c", "b"), "a c");
        let text = |n: &str| (n == "minsta_profile").then(|| "Minsta+Hook".to_string());
        assert_eq!(profile_description("", &text), "Default");
        assert_eq!(profile_description("minsta", &text), "Minsta+Hook");
        assert_eq!(profile_description("duel", &text), "duel");
        assert_eq!(profile_description("minsta duel", &text), "minsta duel");
    }

    #[test]
    fn old_mutators_summary_names_what_is_on() {
        let defaults = |n: &str| match n {
            "g_gravity" => 800.0,
            "g_start_weapon_laser" => 1.0,
            _ => 0.0,
        };
        assert_eq!(old_mutators_summary(&defaults), "None");
        let some = |n: &str| match n {
            "g_gravity" => 400.0,
            "g_minstagib" | "g_jetpack" => 1.0,
            _ => 0.0,
        };
        assert_eq!(old_mutators_summary(&some), "MinstaGib, No start weapons, Low gravity, Jet pack");
        assert!(tab_cvars().contains(&"g_profile") && tab_cvars().contains(&"g_start_ammo_cells"));
    }

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn the_game_maps_have_pictures() {
        let mut vfs = rexuiz_assets::Vfs::new();
        for dir in rexuiz_assets::default_game_dirs() {
            vfs.mount_game_dir(&dir).unwrap();
        }
        let first = |map: &str| picture_names(map).into_iter().find(|n| rexuiz_assets::image::load(&vfs, n).is_some());
        // A JPEG beside the map, a small TGA, and the fallback.
        assert_eq!(first("accident").as_deref(), Some("maps/accident"));
        assert!(first("aggressor").is_some());
        assert_eq!(first("no_such_map").as_deref(), Some("gfx/m_nomap"));
    }

    #[test]
    fn a_mapinfo_gives_its_types_and_flags() {
        let text = "title Accident\ndescription Symetrical CTF map\nauthor Morphed\n// type dm\n_q3map line\nhas weapons\ntype ctf 300 20 10\nfrustrating\n";
        let m = MapInfo::parse(text, &cvars(&[]));
        assert_eq!((m.title.as_str(), m.author.as_str()), ("Accident", "Morphed"));
        assert_eq!(m.types, TYPE_CTF);
        assert_eq!(m.flags, FLAG_FRUSTRATING);
        assert_eq!(features_text(m.features), "Full item placement");
        // `g_tdm_use_ctf_maps` adds team deathmatch, and then
        // `g_kh_use_tdm_maps` (the game's default, 1) key hunt.
        let m = MapInfo::parse(text, &cvars(&["g_tdm_use_ctf_maps", "g_kh_use_tdm_maps"]));
        assert_eq!(m.types, TYPE_CTF | TYPE_TEAM_DEATHMATCH | TYPE_KEYHUNT);
        assert_eq!(MapInfo::parse("type rc\ntype coop", &cvars(&["g_cts_use_race_maps"])).types, TYPE_RACE | TYPE_CTS | TYPE_SINGLE);
    }

    #[test]
    fn the_list_hides_forbidden_hidden_and_frustrating_maps() {
        let map = |flags| MapInfo { types: TYPE_DEATHMATCH, flags, ..MapInfo::default() };
        assert!(listed(&map(0), TYPE_DEATHMATCH, 0.0));
        assert!(!listed(&map(0), TYPE_CTF, 0.0));
        assert!(!listed(&map(FLAG_HIDDEN), TYPE_DEATHMATCH, 1.0));
        assert!(!listed(&map(FLAG_FORBIDDEN), TYPE_DEATHMATCH, 1.0));
        assert!(!listed(&map(FLAG_FRUSTRATING), TYPE_DEATHMATCH, 0.0));
        assert!(listed(&map(FLAG_FRUSTRATING), TYPE_DEATHMATCH, 1.0));
        assert!(!listed(&map(0), TYPE_DEATHMATCH, 2.0));
    }

    #[test]
    fn a_map_without_mapinfo_is_read_from_its_entities() {
        // Eight spawns far apart: deathmatch and team deathmatch.
        let mut ents = String::from("{\n\"classname\" \"worldspawn\"\n\"message\" \"Big Room by Someone\"\n}\n");
        for i in 0..8 {
            ents.push_str(&format!("{{\n\"classname\" \"info_player_deathmatch\"\n\"origin\" \"{} 0 0\"\n}}\n", i * 1000));
        }
        let m = MapInfo::parse(&generate(&ents, false), &cvars(&[]));
        assert_eq!((m.title.as_str(), m.author.as_str()), ("Big Room", "Someone"));
        assert_eq!(m.types, TYPE_DEATHMATCH | TYPE_TEAM_DEATHMATCH);
        assert_eq!(features_text(m.features), "MinstaGib only");
        ents.push_str("{\n\"classname\" \"weapon_nex\"\n}\n");
        assert_eq!(MapInfo::parse(&generate(&ents, false), &cvars(&[])).features, FEATURE_WEAPONS);
        assert_eq!(picture_names("dance")[1], "levelshots/dance");
        // A flag only: CTF alone.
        let ctf = "{\n\"classname\" \"worldspawn\"\n}\n{\n\"classname\" \"item_flag_team2\"\n}\n";
        assert_eq!(MapInfo::parse(&generate(ctf, false), &cvars(&[])).types, TYPE_CTF);
        // Race checkpoints without places: CTS.
        let race = "{\n\"classname\" \"worldspawn\"\n}\n{\n\"classname\" \"trigger_race_checkpoint\"\n}\n";
        assert_eq!(MapInfo::parse(&generate(race, false), &cvars(&[])).types, TYPE_CTS);
        assert_eq!(MapInfo::parse(&generate("", true), &cvars(&[])).types, TYPE_CTS);
    }

    #[test]
    fn the_entity_lump_is_found_in_a_bsp() {
        let text = b"{\n\"classname\" \"worldspawn\"\n}\n\0";
        let mut bsp = b"IBSP".to_vec();
        bsp.extend(46u32.to_le_bytes());
        bsp.extend(16u32.to_le_bytes());
        bsp.extend((text.len() as u32).to_le_bytes());
        bsp.extend(text);
        assert_eq!(bsp_entities(&bsp).as_deref(), Some("{\n\"classname\" \"worldspawn\"\n}\n"));
        let mut q1 = 29u32.to_le_bytes().to_vec();
        q1.extend(12u32.to_le_bytes());
        q1.extend(3u32.to_le_bytes());
        q1.extend(b"{x}");
        assert_eq!(bsp_entities(&q1).as_deref(), Some("{x}"));
        assert_eq!(bsp_entities(b"IBSP\0\0\0\0\xff\0\0\0\x05\0\0\0"), None);
        assert_eq!(bsp_entities(b"PK"), None);
    }

    #[test]
    fn the_start_follows_the_menu() {
        let values = |name: &str| match name {
            "menu_public" => 0.0,
            "menu_minplayers" => 3.0,
            "bot_number" => 9.0,
            "menu_maxplayers" => 8.0,
            "menu_use_default_hostname" => 1.0,
            _ => 0.0,
        };
        let s = Start::new("accident", &values, "Gus", 26000);
        assert_eq!((s.mode, s.max_players, s.min_players), (Mode::Private, 10, 3));
        let mut game = std::collections::BTreeMap::new();
        game.insert("g_ctf_scorelimit".to_string(), "5".to_string());
        game.insert("bad name".to_string(), "x".to_string());
        game.insert("hostname".to_string(), "a\"b;quit".to_string());
        let cfg = s.config(&game);
        assert!(cfg.contains("set g_ctf_scorelimit \"5\"\n"));
        assert!(!cfg.contains("bad name"));
        assert!(cfg.contains("set hostname \"abquit\"\n"));
        // The Create tab's settings come last, so they win.
        assert!(cfg.ends_with("set sv_public 0\nset minplayers 3\nset g_campaign 0\nset hostname \"Gus's Rexuiz server\"\ng_maplist_shufflenow\nset nextmap \"accident\"\n"));
        let folders = Folders { program: Some("/r/linux-bins/x86_64/rexuiz-dedicated".into()), base: "/r".into(), user: Some("/home/p/.rexuiz".into()), game: None };
        assert_eq!(folders.data(), PathBuf::from("/home/p/.rexuiz/data"));
        assert_eq!(s.arguments(&folders).join(" "), "-basedir /r -userdir /home/p/.rexuiz +set serverconfig viewer-server.cfg +port 26000 +maxplayers 10");
        // Single player: no extra players, and the loopback only.
        let single = Start::new("x", &|n| if n == "menu_public" { -1.0 } else { 0.0 }, "p", 26000);
        assert_eq!((single.mode, single.min_players, single.max_players, single.hostname.clone()), (Mode::Single, 0, 2, None));
        assert!(single.config(&Default::default()).contains("set net_address 127.0.0.1\n"));
    }

    #[test]
    fn game_types_have_their_aliases() {
        assert_eq!(game_type("freeze").map(|t| t.title), Some("Freeze Tag"));
        assert_eq!(game_type("rc").map(|t| t.name), Some("race"));
        assert_eq!(game_type("single"), None);
        assert_eq!(GAME_TYPES.len(), 22);
    }
}
