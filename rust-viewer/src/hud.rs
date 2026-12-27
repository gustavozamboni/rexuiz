//! The status bar and the crosshair, ported from Rexuiz's classic HUD
//! (`sbar_draw` in `1vs1/qcsrc/client/sbar.qc` and the crosshair of
//! `view_draw` in `client/view.qc`) with the default cvars of
//! `1vs1/cfg/sbar.in`, `client.in` and DarkPlacesRM.
//!
//! [`draw`] lists the pictures to draw, in DarkPlacesRM's console
//! coordinates: 600 units high (`vid_conheight 600`), as wide as the
//! window's shape gives (Rexuiz sets `vid_conwidth` to match it), the
//! origin at the top left. The classic HUD is the one Rexuiz draws with
//! `cl_rm_hud 0` outside the RM mode.
//!
//! Drawn: armour and health with their colours, every ammunition type
//! (`sbar_showcurrentammo 0`) or the current one with its magazine, the
//! weapon bar for 2 s after a switch or a weapon pickup, the powerups'
//! timers, the timer, and the red crosshair 1.
//! Each slot's key is written on its first weapon in the default font.
//! Not drawn: the scores, the scoreboard, team colours and backgrounds (only drawn
//! in team games), nadgets, runes and keys.

use glam::{Vec2, Vec3};

/// `vid_conheight`.
pub const CONSOLE_HEIGHT: f32 = 600.0;

/// `drawpic`: a picture by name (without extension), its top left corner
/// and size in console units, its colour and opacity. Additive pictures
/// add their light (`DRAWFLAG_ADDITIVE`), the others blend by alpha.
#[derive(Debug, Clone, PartialEq)]
pub struct Pic {
    pub name: String,
    pub pos: Vec2,
    pub size: Vec2,
    pub color: Vec3,
    pub alpha: f32,
    pub additive: bool,
    /// What part of the picture is drawn.
    pub region: Region,
}

/// The part of a picture a [`Pic`] draws.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Region {
    Whole,
    /// A character of a 16 by 16 font sheet, `width` of its cell wide
    /// from its left edge (the font's `.width` entry, 1 for a full cell).
    Glyph { ch: u8, width: f32 },
    /// The top left part of the picture, as a fraction of its size
    /// (`drawsubpic` from the corner, for tiling).
    Corner(Vec2),
    /// The whole picture turned this many quarter turns clockwise in its
    /// box (`drawrotpic` by right angles).
    Turned(u8),
    /// Any four corners (top left, top right, bottom right, bottom left
    /// in the drawing's order; a triangle repeats its last), console
    /// units, with their texture coordinates; `pos` and `size` only
    /// bound them (`R_PolygonVertex`).
    Quad { corners: [Vec2; 4], uv: [Vec2; 4] },
}

/// What the HUD shows.
#[derive(Debug, Clone, Default)]
pub struct Status<'a> {
    pub health: f32,
    pub armor: f32,
    /// Shells, nails, rockets and cells.
    pub ammo: [f32; 4],
    /// The current weapon's ammunition, an index into `ammo`.
    pub ammo_type: Option<usize>,
    /// The current weapon's magazine (`STAT_BULLETS_LOADED`), for the
    /// rifle and the flak.
    pub clip: Option<f32>,
    /// Carried weapons, by entity name, and the one switched to.
    pub weapons: &'a [String],
    pub current: &'a str,
    /// Seconds since the weapon list was last shown (`sbar_weapons_time`).
    pub since_weapon_list: f32,
    /// Powerups and their seconds left.
    pub powerups: &'a [(&'static str, f32)],
    /// Jetpack fuel, when carrying one.
    pub fuel: Option<f32>,
    /// What the timer shows.
    pub timer: Timer,
    /// The crosshair, or `None` without one ([`crosshair_style`]).
    pub crosshair: Option<Crosshair>,
    /// The panels' backgrounds.
    pub backgrounds: Backgrounds,
    /// `viewsize` 120 or more: the crosshair alone.
    pub hidden: bool,
    /// The server's low-ammunition levels, shells, nails, rockets and
    /// cells (`g_weapon_ammo_*_low`, Rexuiz 2026-12): a count at most
    /// that is drawn red. `None` from an older server: below 10.
    pub ammo_low: Option<[f32; 4]>,
    /// The current weapon's ammunition is low or out (`ITEM_LOW_AMMO`,
    /// `ITEM_NO_AMMO`), from a server that says so.
    pub ammo_warning: Option<AmmoWarning>,
}

/// What `ITEM_LOW_AMMO` and `ITEM_NO_AMMO` (`STAT_ITEMS` bits 4 and 8)
/// say about the current weapon's ammunition (`weapon_ammo_check`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AmmoWarning {
    Low,
    Out,
}

impl AmmoWarning {
    /// `sbar_ammo_low_draw`'s words: mode 1 in big letters (`LOW AMMO`
    /// yellow, `NO AMMO` red, 120 units down), mode 2 as a centred
    /// message, which replaces the other one.
    pub fn text(self, big: bool) -> &'static str {
        match (self, big) {
            (Self::Low, true) => crate::i18n::tr("LOW AMMO"),
            (Self::Out, true) => crate::i18n::tr("NO AMMO"),
            (Self::Low, false) => crate::i18n::tr("^3Low^7 ammo"),
            (Self::Out, false) => crate::i18n::tr("^1No^7 ammo"),
        }
    }

    /// The big words' colour.
    pub fn color(self) -> [u8; 3] {
        match self {
            Self::Low => [255, 255, 51],
            Self::Out => [255, 51, 51],
        }
    }

    /// From the items bits of a server that sends the levels; bit 4 was
    /// the CTF flag shield before, so an older server's is ignored.
    pub fn from_items(items: i32) -> Option<Self> {
        if items & 4 != 0 {
            Some(Self::Low)
        } else if items & 8 != 0 {
            Some(Self::Out)
        } else {
            None
        }
    }
}

/// The status bar's panel backgrounds (`sbar_position`'s `bg`): a
/// `gfx/hud/sb_ammobg` behind a panel whose flag is 1 in team games, or
/// 2 always, an eighth taller than it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Backgrounds {
    /// `sbar_alpha_bg` (0.8), 0 with `viewsize` over 100.
    pub alpha: f32,
    /// Your team's colour times `sbar_color_bg_team` (0.5) in team
    /// games, else `sbar_color_bg_r`, `_g`, `_b` (0 0.25 0.17).
    pub color: Vec3,
    /// More than one team (`team_teams > 1`).
    pub teams: bool,
    /// `sbar_armor_background` (1), `sbar_health_background` (1),
    /// `sbar_ammo_background` (0) and `sbar_timer_background` (0).
    pub armor: f32,
    pub health: f32,
    pub ammo: f32,
    pub timer: f32,
}

impl Backgrounds {
    /// From the game's cvars (`number`), `team_rgb` being your team's
    /// colour when there are teams, and `viewsize`.
    pub fn from_cvars(number: &dyn Fn(&str, f32) -> f32, team_rgb: Option<Vec3>) -> Self {
        let alpha = if number("viewsize", 100.0) > 100.0 { 0.0 } else { number("sbar_alpha_bg", 0.8) };
        let color = match team_rgb {
            Some(rgb) => rgb * number("sbar_color_bg_team", 0.5),
            None => Vec3::new(number("sbar_color_bg_r", 0.0), number("sbar_color_bg_g", 0.25), number("sbar_color_bg_b", 0.17)),
        };
        Self {
            alpha,
            color,
            teams: team_rgb.is_some(),
            armor: number("sbar_armor_background", 1.0),
            health: number("sbar_health_background", 1.0),
            ammo: number("sbar_ammo_background", 0.0),
            timer: number("sbar_timer_background", 0.0),
        }
    }
}

/// What `sbar_timer` shows: minutes (hidden in the last minute of a
/// time limit), seconds and colour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Timer {
    pub minutes: f32,
    pub seconds: f32,
    pub hide_minutes: bool,
    pub color: Vec3,
}

impl Default for Timer {
    fn default() -> Self {
        Self::elapsed(0.0)
    }
}

impl Timer {
    /// Elapsed seconds, in white (`sbar_increment_maptime 1`, or no time
    /// limit).
    pub fn elapsed(seconds: f32) -> Self {
        let elapsed = seconds.max(0.0).floor();
        let minutes = (elapsed / 60.0).floor();
        Self { minutes, seconds: elapsed - minutes * 60.0, hide_minutes: false, color: Vec3::ONE }
    }
}

/// `sbar_alpha_fg`.
const ALPHA_FG: f32 = 1.0;
/// Default positions (`SBAR_*_POSITION_DEFAULT`): x, y and the anchor
/// flags (1 centred, 2 right, 4 middle, 8 bottom).
const ARMOR_POSITION: (f32, f32, u32) = (71.0, 0.0, 9);
const HEALTH_POSITION: (f32, f32, u32) = (-39.0, 0.0, 9);
const AMMO_POSITION: (f32, f32, u32) = (-200.0, 0.0, 9);
const WEAPONS_POSITION: (f32, f32, u32) = (0.0, 84.0, 10);
const POWERUPS_POSITION: (f32, f32, u32) = (0.0, 320.0, 10);
const TIMER_POSITION: (f32, f32, u32) = (0.0, 2.0, 2);
/// `sbar_weapons_fadetime` and `_fadespeed`.
const WEAPONS_FADETIME: f32 = 2.0;
const WEAPONS_FADESPEED: f32 = 1.0;
/// The crosshair of `crosshair 1`, the game's default.
#[cfg(test)]
pub const CROSSHAIR: &str = "gfx/crosshair1";

/// The crosshair to draw: its picture, size on the 800-wide screen,
/// colour and opacity.
#[derive(Debug, Clone, PartialEq)]
pub struct Crosshair {
    pub name: String,
    pub size: Vec2,
    pub color: Vec3,
    pub alpha: f32,
}

/// The crosshair `CSQC_UpdateView` picks (`view.qc`), from the cvars
/// (`cvar`: the player's value or the game's default) and the weapon in
/// hand: `gfx/crosshair<crosshair>` in `crosshair_color_*`, alpha and
/// size; with `crosshair_per_weapon`, the weapon's own
/// (`crosshair_<weapon>`, else its name), alpha and size multiplied by
/// its `_color_alpha` and `_size`, and its colour unless
/// `crosshair_color_override`. `None` for `crosshair 0`. Returns the
/// picture, colour, alpha and size factor.
pub fn crosshair_style(cvar: &dyn Fn(&str) -> Option<String>, weapon: &str) -> Option<(String, Vec3, f32, f32)> {
    let number = |name: &str| cvar(name).and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(0.0);
    let mut style = cvar("crosshair").unwrap_or_else(|| "1".into());
    if style.trim() == "0" || style.trim().is_empty() {
        return None;
    }
    let mut alpha = number("crosshair_color_alpha");
    let mut size = number("crosshair_size");
    let mut color = Vec3::new(number("crosshair_color_red"), number("crosshair_color_green"), number("crosshair_color_blue"));
    if number("crosshair_per_weapon") != 0.0 && !weapon.is_empty() {
        let own = |suffix: &str| format!("crosshair_{weapon}{suffix}");
        style = cvar(&own("")).filter(|s| !s.is_empty()).unwrap_or_else(|| weapon.to_string());
        if number("crosshair_color_override") == 0.0 {
            color = Vec3::new(number(&own("_color_red")), number(&own("_color_green")), number(&own("_color_blue")));
        }
        alpha *= number(&own("_color_alpha"));
        size *= number(&own("_size"));
    }
    Some((format!("gfx/crosshair{}", style.trim()), color, alpha, size))
}

/// Every crosshair picture a setting can name: the numbered ones and each
/// weapon's.
pub fn crosshair_pictures() -> Vec<String> {
    let mut out: Vec<String> = (1..=21).map(|n| format!("gfx/crosshair{n}")).collect();
    out.extend(WEAPON_NAMES.iter().map(|w| format!("gfx/crosshair{w}")));
    out
}

/// The weapons' names, for their icons and crosshairs.
const WEAPON_NAMES: [&str; 21] = [
    "laser", "shotgun", "uzi", "grenadelauncher", "electro", "crylink", "nex", "hagar", "rocketlauncher", "porto", "minstanex", "hook", "hlac", "tuba",
    "campingrifle", "fireball", "supershotgun", "zapper", "chainsaw", "flak", "pryaxe",
];

/// DarkPlacesRM's built-in crosshairs 1 to 7 (`embeddedpics` in
/// `gl_draw.c`), used when no file has their name (Rexuiz's data has
/// `crosshair7` to `21`): `1` to `7` are white with an opacity of n/7,
/// `.` is clear.
const EMBEDDED_CROSSHAIRS: [(&str, u32, u32, &[&str]); 7] = [
    ("gfx/crosshair1", 16, 16, &["................", "................", "................", "...33......33...", "...355....553...", "....577..775....", ".....77..77.....", "................", "................", ".....77..77.....", "....577..775....", "...355....553...", "...33......33...", "................", "................", "................"]),
    ("gfx/crosshair2", 16, 16, &["................", "................", "................", "...3........3...", "....5......5....", ".....7....7.....", "......7..7......", "................", "................", "......7..7......", ".....7....7.....", "....5......5....", "...3........3...", "................", "................", "................"]),
    ("gfx/crosshair3", 16, 16, &["................", ".......77.......", ".......77.......", "................", "................", ".......44.......", ".......44.......", ".77..44..44..77.", ".77..44..44..77.", ".......44.......", ".......44.......", "................", "................", ".......77.......", ".......77.......", "................"]),
    ("gfx/crosshair4", 16, 16, &["................", "................", "................", "................", "................", "................", "................", "................", "........7777777.", "........752.....", "........72......", "........7.......", "........7.......", "........7.......", "........7.......", "................"]),
    ("gfx/crosshair5", 8, 8, &["........", "........", "....7...", "........", "..7.7.7.", "........", "....7...", "........"]),
    ("gfx/crosshair6", 2, 2, &["77", "77"]),
    ("gfx/crosshair7", 16, 16, &["................", ".3............3.", "..5...2332...5..", "...7.3....3.7...", "....7......7....", "...3.7....7.3...", "..2...7..7...2..", "..3..........3..", "..3..........3..", "..2...7..7...2..", "...3.7....7.3...", "....7......7....", "...7.3....3.7...", "..5...2332...5..", ".3............3.", "................"]),
];

/// A built-in picture of the engine (`draw_generatepic`), for names no
/// file provides.
pub fn embedded(name: &str) -> Option<rexuiz_assets::image::Image> {
    if let Some(icon) = crate::osicons::embedded(name) {
        return Some(icon);
    }
    if name == FILL {
        return Some(rexuiz_assets::image::Image { width: 1, height: 1, rgba: std::sync::Arc::new(vec![255; 4]), compressed: None });
    }
    let (_, width, height, rows) = EMBEDDED_CROSSHAIRS.iter().find(|(n, ..)| *n == name)?;
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for row in rows.iter() {
        for c in row.bytes() {
            // `(i - '0') * 255 / 7` in integers.
            let alpha = if (b'1'..=b'7').contains(&c) { u32::from(c - b'0') * 255 / 7 } else { 0 };
            rgba.extend([255, 255, 255, alpha as u8]);
        }
    }
    Some(rexuiz_assets::image::Image { width: *width, height: *height, rgba: std::sync::Arc::new(rgba), compressed: None })
}

/// The `WEAPON_*` number of a weapon, for its icon (`inv_weapon<n - 1>`)
/// and the bar's order. The flak and the pry axe take the numbers of the
/// super shotgun and the chainsaw they replace in the RM mode; their DLCs
/// bring `inv_weapon_flak` and `inv_weapon18`.
fn weapon_number(name: &str) -> u32 {
    match name {
        "laser" => 1,
        "shotgun" => 2,
        "uzi" => 3,
        "grenadelauncher" => 4,
        "electro" => 5,
        "crylink" => 6,
        "nex" => 7,
        "hagar" => 8,
        "rocketlauncher" => 9,
        "porto" => 10,
        "minstanex" => 11,
        "hook" => 12,
        "hlac" => 13,
        "tuba" => 14,
        "campingrifle" => 15,
        "fireball" => 16,
        "supershotgun" => 17,
        "zapper" => 18,
        "chainsaw" | "pryaxe" => 19,
        "flak" => 17,
        _ => 99,
    }
}

/// `weapon_update_icons`: `gfx/hud/inv_weapon_<name>` when it exists,
/// else the numbered icon; the renderer takes the first it has.
pub fn weapon_icons(name: &str) -> [String; 2] {
    let numbered = match name {
        "minstanex" => 10,
        "campingrifle" => 14,
        _ => weapon_number(name).saturating_sub(1),
    };
    [format!("gfx/hud/inv_weapon_{name}"), format!("gfx/hud/inv_weapon{numbered}")]
}

/// Every picture the HUD may draw, to load with the map; the weapon
/// icons come from [`weapon_icons`].
pub fn pictures() -> Vec<String> {
    let mut names: Vec<String> = [
        FONT,
        FILL,
        "gfx/hud/sb_armor",
        "gfx/hud/sb_health",
        "gfx/hud/sb_ammobg",
        "gfx/hud/sb_shells",
        "gfx/hud/sb_bullets",
        "gfx/hud/sb_rocket",
        "gfx/hud/sb_cells",
        "gfx/hud/sb_str",
        "gfx/hud/sb_invinc",
        "gfx/hud/sb_invisibility",
        "gfx/hud/sb_speed",
        "gfx/hud/sb_fuel",
        "gfx/hud/sb_akimbo",
        "gfx/hud/num_colon",
        "gfx/hud/num_minus",
        "gfx/hud/num_plus",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    names.extend((0..10).map(|d| format!("gfx/hud/num_{d}")));
    for name in WEAPON_NAMES {
        names.extend(weapon_icons(name));
    }
    names.extend(crosshair_pictures());
    names
}

/// `sbar_weapons_draw`'s slot (`impulse`): 1 to 9, and 0 drawn tenth.
fn impulse(name: &str) -> u8 {
    crate::weapons::slot(name)
}

/// Ammunition pictures, by `ammo` index.
const AMMO_PICS: [&str; 4] = ["gfx/hud/sb_shells", "gfx/hud/sb_bullets", "gfx/hud/sb_rocket", "gfx/hud/sb_cells"];

/// The default font (`drawfont` 0, DarkPlacesRM's `FONT_DEFAULT`): a 16
/// by 16 character sheet. Without a `gfx/conchars.width` file every
/// character is as wide as the font size.
pub const FONT: &str = "gfx/conchars";

/// A white picture for `drawfill`: plain rectangles in a colour.
pub const FILL: &str = "*fill";

struct Canvas {
    width: f32,
    pics: Vec<Pic>,
    backgrounds: Backgrounds,
}

impl Canvas {
    /// [`Canvas::position`], drawing the panel's background first when
    /// its flag `bg` asks for one (`sbar_position`).
    fn panel(&mut self, at: (f32, f32, u32), size: Vec2, bg: f32) -> Vec2 {
        let pos = self.position(at, size);
        let b = self.backgrounds;
        if bg != 0.0 && b.alpha > 0.0 && (b.teams || bg > 1.0) {
            let back = Vec2::new(size.x, size.y * 1.125);
            self.pic("gfx/hud/sb_ammobg", pos - Vec2::new(0.0, size.y * 0.0625), back, b.color, b.alpha);
        }
        pos
    }

    fn pic(&mut self, name: &str, pos: Vec2, size: Vec2, color: Vec3, alpha: f32) {
        self.pics.push(Pic { name: name.to_string(), pos, size, color, alpha, additive: false, region: Region::Whole });
    }

    /// `drawstring` in the default font: characters `size` big, from
    /// `pos` rightwards.
    fn string(&mut self, pos: Vec2, text: &str, size: Vec2, color: Vec3, alpha: f32) {
        for (i, ch) in text.bytes().enumerate() {
            let at = pos + Vec2::new(size.x * i as f32, 0.0);
            self.pics.push(Pic { name: FONT.into(), pos: at, size, color, alpha, additive: false, region: Region::Glyph { ch, width: 1.0 } });
        }
    }

    /// `sbar_position` without backgrounds: the top left corner of a box
    /// of `size` placed by `(x, y, flags)`.
    fn position(&self, (x, y, flags): (f32, f32, u32), size: Vec2) -> Vec2 {
        let px = if flags & 1 != 0 {
            x + (self.width - size.x) * 0.5
        } else if flags & 2 != 0 {
            self.width - x - size.x
        } else {
            x
        };
        let py = if flags & 4 != 0 {
            y + (CONSOLE_HEIGHT - size.y) * 0.5
        } else if flags & 8 != 0 {
            CONSOLE_HEIGHT - y - size.y
        } else {
            y
        };
        Vec2::new(px, py)
    }

    /// `sbar_draw_num` without sign options or stroke: `num` in at most
    /// `digits` digits (the last ones), right-aligned; a negative `digits`
    /// pads with zeros.
    fn num(&mut self, mut pos: Vec2, num: f32, digits: i32, size: f32, color: Vec3, alpha: f32) {
        let letter = Vec2::splat(size);
        let mut num = num;
        if num < 0.0 {
            num = -num;
            pos.x -= size;
            self.pic("gfx/hud/num_minus", pos, letter, color, alpha);
            pos.x += size;
        }
        // `ftos` of a whole number.
        let mut text = format!("{}", num.round() as i64);
        let wanted = digits.unsigned_abs() as usize;
        if digits < 0 && text.len() < wanted {
            text = format!("{text:0>wanted$}");
        }
        if text.len() > wanted {
            text = text[text.len() - wanted..].to_string();
        } else {
            pos.x += (wanted - text.len()) as f32 * size;
        }
        for c in text.chars() {
            self.pic(&format!("gfx/hud/num_{c}"), pos, letter, color, alpha);
            pos.x += size;
        }
    }
}

/// `sbar_draw_num_colored`'s colour: green above 200, through white at
/// 100 and yellow at 50, to red at 20 and below.
pub fn value_color(x: f32) -> Vec3 {
    if x > 200.0 {
        Vec3::new(0.0, 1.0, 0.0)
    } else if x > 150.0 {
        let f = (x - 150.0) * 0.02;
        Vec3::new(0.4 - f * 0.4, 0.9 + f * 0.1, 0.0)
    } else if x > 100.0 {
        let f = (x - 100.0) * 0.02;
        Vec3::new(1.0 - f * 0.6, 1.0 - f * 0.1, 1.0 - f)
    } else if x > 50.0 {
        Vec3::new(1.0, 1.0, 0.2 + (x - 50.0) * 0.02 * 0.8)
    } else if x > 20.0 {
        let g = (x - 20.0) * 90.0 / 27.0 / 100.0;
        Vec3::new(1.0, g, g * 0.2)
    } else {
        Vec3::new(1.0, 0.0, 0.0)
    }
}

/// The HUD of `s` on a console `width` units wide, back to front.
pub fn draw(s: &Status, width: f32) -> Vec<Pic> {
    let mut c = Canvas { width, pics: Vec::new(), backgrounds: s.backgrounds };
    // `viewsize` 120 or more skips `sbar_draw`.
    if !s.hidden {
        panels(&mut c, s);
    }
    // The crosshair goes last, at the centre (`weapon_cross_origin`).
    if let Some(cross) = &s.crosshair {
        c.pic(&cross.name, Vec2::new(width, CONSOLE_HEIGHT) * 0.5 - cross.size * 0.5, cross.size, cross.color, cross.alpha);
    }
    c.pics
}

/// The status bar's panels, back to front.
fn panels(c: &mut Canvas, s: &Status) {
    let white = Vec3::ONE;
    if s.health > 0.0 {
        // Armour, then health.
        if s.armor > 0.0 {
            let pos = c.panel(ARMOR_POSITION, Vec2::new(110.0, 32.0), s.backgrounds.armor);
            c.pic("gfx/hud/sb_armor", pos + Vec2::new(78.0, 0.0), Vec2::splat(32.0), white, ALPHA_FG);
            c.num(pos + Vec2::new(6.0, 4.0), s.armor, 3, 24.0, value_color(s.armor), ALPHA_FG);
        }
        let pos = c.panel(HEALTH_POSITION, Vec2::new(110.0, 32.0), s.backgrounds.health);
        c.pic("gfx/hud/sb_health", pos + Vec2::new(78.0, 0.0), Vec2::splat(32.0), white, ALPHA_FG);
        c.num(pos + Vec2::new(6.0, 4.0), s.health, 3, 24.0, value_color(s.health), ALPHA_FG);
        weapons(c, s);
        ammo(c, s);
    }
    timer(c, s);
    if s.health > 0.0 {
        powerups(c, s);
    }
}

/// `sbar_weapons_draw` in a vertical bar on the right (`flags` 10), the
/// slot 1 lowest, weapons of the same slot side by side to the left.
fn weapons(c: &mut Canvas, s: &Status) {
    let fade = (WEAPONS_FADETIME - s.since_weapon_list * WEAPONS_FADESPEED).clamp(0.0, 1.0);
    if fade <= 0.0 {
        return;
    }
    let w_size = Vec2::new(48.0, 24.0);
    let origin = c.position(WEAPONS_POSITION, Vec2::new(98.0, 240.0)) + Vec2::new(48.0, 216.0);
    let (shift, shift2) = (Vec2::new(-w_size.x, 0.0), Vec2::new(0.0, -w_size.y));
    let mut carried: Vec<&String> = s.weapons.iter().collect();
    carried.sort_by_key(|n| weapon_number(n));
    let mut space = [0u32; 10];
    for name in carried {
        let imp = impulse(name);
        let idx = if imp == 0 { 9 } else { usize::from(imp) - 1 };
        let active = name == s.current;
        let value = if active { 2.0 } else { 0.75 };
        let sp = space[idx];
        let pos = origin + shift2 * idx as f32 + shift * sp as f32;
        space[idx] += 1;
        if active {
            c.pic("gfx/hud/sb_ammobg", pos, w_size, Vec3::ONE, fade * ALPHA_FG);
        }
        // The renderer draws the first icon it has.
        let [named, numbered] = weapon_icons(name);
        c.pic(&format!("{named}|{numbered}"), pos, w_size, Vec3::splat(value), fade * ALPHA_FG);
        // `sbar_weapons_show_ammo 0`: the slot's key on its first weapon,
        // `w_space` (2) from the icon's left edge.
        if sp == 0 {
            c.string(pos + Vec2::new(2.0, 0.0), &imp.to_string(), Vec2::splat(12.0), Vec3::ONE, fade * ALPHA_FG);
        }
    }
}

/// The ammunition box (`sbar_ammo_*`), bottom right of the centre.
fn ammo(c: &mut Canvas, s: &Status) {
    let pos = c.panel(AMMO_POSITION, Vec2::new(172.0, 48.0), s.backgrounds.ammo);
    if let Some(clip) = s.clip {
        // The current ammunition above its magazine.
        let Some(kind) = s.ammo_type else { return };
        let a = s.ammo[kind];
        c.pic(AMMO_PICS[kind], pos + Vec2::new(106.0, 13.0), Vec2::splat(24.0), Vec3::ONE, ALPHA_FG);
        // A server with levels says when it is low (`sbar_ammo_low_draw`).
        let low = match s.ammo_low {
            Some(_) => s.ammo_warning.is_some(),
            None => a < 10.0,
        };
        let color = if low { Vec3::new(0.7, 0.0, 0.0) } else { Vec3::ONE };
        c.num(pos + Vec2::new(35.0, 8.0), a, 3, 16.0, color, ALPHA_FG);
        c.num(pos + Vec2::new(35.0, 28.0), clip.max(0.0), 3, 16.0, Vec3::new(1.0, 1.0, 0.5), ALPHA_FG);
        return;
    }
    // `sbar_showcurrentammo 0`: each type held, the current one lit.
    let offsets = [Vec2::ZERO, Vec2::new(0.0, 26.0), Vec2::new(86.0, 0.0), Vec2::new(86.0, 26.0)];
    for kind in 0..4 {
        let a = s.ammo[kind];
        if a <= 0.0 {
            continue;
        }
        let at = pos + offsets[kind];
        // `sbar_ammo_draw`.
        let alpha = if s.ammo_type == Some(kind) {
            c.pic("gfx/hud/sb_ammobg", at + Vec2::new(0.0, 1.5), Vec2::new(80.0, 22.0), Vec3::ONE, ALPHA_FG);
            1.0
        } else {
            0.7
        };
        c.pic(AMMO_PICS[kind], at + Vec2::new(56.0, 3.0), Vec2::splat(18.0), Vec3::ONE, ALPHA_FG);
        let low = match s.ammo_low {
            Some(levels) => a <= levels[kind],
            None => a < 10.0,
        };
        let color = if low { Vec3::new(1.0, 0.0, 0.0) } else { Vec3::ONE };
        c.num(at + Vec2::new(6.0, 4.5), a, 3, 16.0, color, ALPHA_FG * alpha);
    }
}

/// `sbar_timer`: minutes, a colon and seconds, top right; in the last
/// minute of a time limit only the seconds.
fn timer(c: &mut Canvas, s: &Status) {
    let t = s.timer;
    let pos = c.panel(TIMER_POSITION, Vec2::new(103.0, 20.0), s.backgrounds.timer);
    if !t.hide_minutes {
        c.num(pos, t.minutes, 3, 18.0, t.color, ALPHA_FG);
        c.pic("gfx/hud/num_colon", pos + Vec2::new(50.0, 0.0), Vec2::splat(18.0), t.color, ALPHA_FG);
    }
    c.num(pos + Vec2::new(64.0, 0.0), t.seconds, -2, 18.0, t.color, ALPHA_FG);
}

/// `sbar_powerups_draw`: each powerup's icon and seconds, upwards from
/// the right; the last 5 seconds blink outwards, once a second.
fn powerups(c: &mut Canvas, s: &Status) {
    let mut pos = c.position(POWERUPS_POSITION, Vec2::new(64.0, 200.0)) + Vec2::new(40.0, 160.0);
    let left = |name: &str| s.powerups.iter().find(|(n, _)| *n == name).map(|(_, t)| *t);
    let timers = [
        (left("strength"), "gfx/hud/sb_str"),
        (left("invincible"), "gfx/hud/sb_invinc"),
        (left("invisibility"), "gfx/hud/sb_invisibility"),
        (left("speed"), "gfx/hud/sb_speed"),
        (s.fuel.filter(|&f| f != 0.0), "gfx/hud/sb_fuel"),
        (left("akimbo"), "gfx/hud/sb_akimbo"),
    ];
    let size = Vec2::splat(22.0);
    for (dt, image) in timers {
        let Some(dt) = dt else { continue };
        // `sbar_powerup_timer_draw`.
        if dt > 0.0 {
            if dt < 5.0 {
                let lerp = ((dt.ceil() - dt) / 0.5).clamp(0.0, 1.0);
                expanding(c, pos, image, size, lerp);
                c.pics.push(Pic { name: image.into(), pos, size, color: Vec3::ONE, alpha: ALPHA_FG * lerp, additive: true, region: Region::Whole });
            } else {
                c.pics.push(Pic { name: image.into(), pos, size, color: Vec3::ONE, alpha: ALPHA_FG, additive: true, region: Region::Whole });
            }
            c.num(pos - Vec2::new(40.0, -2.0), dt.min(99.0).ceil(), 2, 18.0, Vec3::ONE, ALPHA_FG);
        }
        pos.y -= 40.0;
    }
}

/// `draw_pic_expanding`: the picture grown by `1.2 / (1.2 - lerp)` around
/// its centre, fading as it grows.
fn expanding(c: &mut Canvas, pos: Vec2, image: &str, size: Vec2, lerp: f32) {
    let factor = 1.2 / (1.2 - lerp);
    let offset = size * (0.5 * (1.0 - factor));
    c.pics.push(Pic { name: image.into(), pos: pos + offset, size: size * factor, color: Vec3::ONE, alpha: ALPHA_FG * (1.0 - lerp), additive: true, region: Region::Whole });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(pics: &[Pic]) -> Vec<&str> {
        pics.iter().map(|p| p.name.as_str()).collect()
    }

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn the_hud_pictures_and_a_weapon_icon_each_load() {
        let mut vfs = rexuiz_assets::Vfs::new();
        for dir in rexuiz_assets::default_game_dirs() {
            vfs.mount_game_dir(&dir).unwrap();
        }
        let loads = |n: &str| rexuiz_assets::image::load(&vfs, n).is_some();
        let missing: Vec<String> = pictures().into_iter().filter(|n| !n.contains("inv_weapon") && !loads(n)).collect();
        // Rexuiz has no speed, invisibility or akimbo icons in its base
        // data: those timers show only their seconds.
        // The engine draws crosshairs 1 to 6 itself; the game has the
        // others and each weapon's.
        let crosshairs: Vec<String> = (1..=6).map(|n| format!("gfx/crosshair{n}")).collect();
        let mut expected: Vec<String> = [FILL, "gfx/hud/sb_invisibility", "gfx/hud/sb_speed", "gfx/hud/sb_akimbo"].map(String::from).to_vec();
        expected.extend(crosshairs.iter().cloned());
        // The DLC weapons' crosshairs come with them.
        let missing: Vec<String> = missing.into_iter().filter(|n| !["supershotgun", "zapper", "chainsaw", "flak", "pryaxe"].iter().any(|w| n.ends_with(w))).collect();
        assert_eq!(missing, expected);
        assert!(crosshairs.iter().all(|n| embedded(n).is_some()));
        // The DLC weapons' icons come with their DLCs.
        for name in ["laser", "shotgun", "uzi", "grenadelauncher", "electro", "crylink", "nex", "hagar", "rocketlauncher", "porto", "minstanex", "hook", "hlac", "tuba", "campingrifle", "fireball"] {
            assert!(weapon_icons(name).iter().any(|n| loads(n)), "{name}");
        }
        // The engine's own crosshair stands in.
        let cross = embedded(CROSSHAIR).unwrap();
        assert_eq!((cross.width, cross.height, cross.rgba.len()), (16, 16, 1024));
        assert_eq!(cross.rgba[(3 * 16 + 3) * 4 + 3], 109);
    }

    #[test]
    fn numbers_are_right_aligned_digits_cut_to_their_count() {
        let mut c = Canvas { width: 800.0, pics: Vec::new(), backgrounds: Backgrounds::default() };
        c.num(Vec2::ZERO, 7.0, 3, 10.0, Vec3::ONE, 1.0);
        assert_eq!(names(&c.pics), ["gfx/hud/num_7"]);
        assert_eq!(c.pics[0].pos, Vec2::new(20.0, 0.0));
        c.pics.clear();
        c.num(Vec2::ZERO, 1234.0, 3, 10.0, Vec3::ONE, 1.0);
        assert_eq!(names(&c.pics), ["gfx/hud/num_2", "gfx/hud/num_3", "gfx/hud/num_4"]);
        c.pics.clear();
        // The timer's seconds: two digits, padded.
        c.num(Vec2::ZERO, 5.0, -2, 10.0, Vec3::ONE, 1.0);
        assert_eq!(names(&c.pics), ["gfx/hud/num_0", "gfx/hud/num_5"]);
    }

    #[test]
    fn health_colours_run_from_red_through_white_to_green() {
        assert_eq!(value_color(10.0), Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(value_color(100.0), Vec3::new(1.0, 1.0, 1.0));
        assert!((value_color(150.0) - Vec3::new(0.4, 0.9, 0.0)).length() < 1e-6);
        assert_eq!(value_color(250.0), Vec3::new(0.0, 1.0, 0.0));
        assert!((value_color(47.0) - Vec3::new(1.0, 0.9, 0.18)).length() < 1e-5);
    }

    #[test]
    fn panels_get_their_team_coloured_backgrounds() {
        let red = Backgrounds::from_cvars(&|_, d| d, Some(Vec3::X));
        assert_eq!((red.alpha, red.color, red.armor, red.ammo), (0.8, Vec3::new(0.5, 0.0, 0.0), 1.0, 0.0));
        let s = Status { health: 100.0, armor: 50.0, backgrounds: red, ..Default::default() };
        let pics = draw(&s, 800.0);
        let backs: Vec<&Pic> = pics.iter().filter(|p| p.name == "gfx/hud/sb_ammobg").collect();
        // Armour and health, each an eighth taller, before their numbers.
        assert_eq!(backs.len(), 2);
        assert_eq!((backs[1].pos, backs[1].size), (Vec2::new(306.0, 568.0 - 2.0), Vec2::new(110.0, 36.0)));
        // Without teams a flag of 1 draws none; `viewsize` 120 hides all
        // but the crosshair.
        let alone = Status { backgrounds: Backgrounds::from_cvars(&|_, d| d, None), ..s.clone() };
        assert!(!draw(&alone, 800.0).iter().any(|p| p.name == "gfx/hud/sb_ammobg"));
        assert!(draw(&Status { hidden: true, ..s }, 800.0).is_empty());
    }

    #[test]
    fn the_status_bar_places_health_ammo_weapons_and_crosshair() {
        let weapons = vec!["laser".to_string(), "shotgun".to_string(), "uzi".to_string(), "campingrifle".to_string()];
        let s = Status {
            health: 150.0,
            armor: 0.0,
            ammo: [40.0, 5.0, 0.0, 0.0],
            ammo_type: Some(0),
            weapons: &weapons,
            current: "shotgun",
            crosshair: Some(Crosshair { name: CROSSHAIR.into(), size: Vec2::splat(32.0), color: Vec3::X, alpha: 1.0 }),
            timer: Timer::elapsed(75.0),
            ..Default::default()
        };
        let pics = draw(&s, 800.0);
        // Health at the bottom, 39 left of the centre: (800 - 110) / 2 - 39.
        let health = pics.iter().find(|p| p.name == "gfx/hud/sb_health").unwrap();
        assert_eq!(health.pos, Vec2::new(306.0 + 78.0, 600.0 - 32.0));
        // No armour, no armour picture.
        assert!(!pics.iter().any(|p| p.name == "gfx/hud/sb_armor"));
        // Shells lit, nails in red below 10.
        assert_eq!(pics.iter().filter(|p| p.name == "gfx/hud/sb_ammobg").count(), 2);
        let nails = pics.iter().find(|p| p.name == "gfx/hud/num_5" && p.color == Vec3::new(1.0, 0.0, 0.0)).unwrap();
        assert!((nails.alpha - 0.7).abs() < 1e-6);
        // The weapon bar: slot 1 at the bottom right, slot 3 two rows up
        // with the rifle beside the machine gun.
        let icon = |n: &str| pics.iter().find(|p| p.name.starts_with(&format!("gfx/hud/inv_weapon_{n}|"))).unwrap();
        assert_eq!(icon("laser").pos, Vec2::new(800.0 - 98.0 + 48.0, 600.0 - 84.0 - 240.0 + 216.0));
        assert_eq!(icon("uzi").pos, icon("laser").pos - Vec2::new(0.0, 48.0));
        assert_eq!(icon("campingrifle").pos, icon("uzi").pos - Vec2::new(48.0, 0.0));
        assert_eq!(icon("shotgun").color, Vec3::splat(2.0));
        // Each slot's key on its first weapon only: 1, 2 and 3, 2 units
        // into the icon, 12 units big.
        let keys: Vec<(u8, Vec2)> = pics
            .iter()
            .filter_map(|p| match p.region {
                Region::Glyph { ch, .. } if p.name == FONT => Some((ch, p.pos)),
                _ => None,
            })
            .collect();
        assert_eq!(keys.len(), 3);
        assert!(keys.contains(&(b'1', icon("laser").pos + Vec2::new(2.0, 0.0))));
        assert!(keys.contains(&(b'3', icon("uzi").pos + Vec2::new(2.0, 0.0))));
        assert!(pics.iter().filter(|p| p.name == FONT).all(|p| p.size == Vec2::splat(12.0)));
        // 1:15 at the top right.
        let timer: Vec<&str> = pics.iter().map(|p| p.name.as_str()).filter(|n| n.starts_with("gfx/hud/num_") && !n.contains("colon")).collect();
        assert!(timer.ends_with(&["gfx/hud/num_1", "gfx/hud/num_1", "gfx/hud/num_5"]));
        // The crosshair last, centred.
        let cross = pics.last().unwrap();
        assert_eq!((cross.name.as_str(), cross.pos), (CROSSHAIR, Vec2::new(384.0, 284.0)));
        // After 2 s the weapon bar is gone.
        let later = draw(&Status { since_weapon_list: 2.5, ..s.clone() }, 800.0);
        assert!(!later.iter().any(|p| p.name.starts_with("gfx/hud/inv_weapon")));
    }

    #[test]
    fn the_rifle_shows_its_magazine_and_powerups_blink_at_the_end() {
        let weapons = vec!["campingrifle".to_string()];
        let powerups = [("strength", 3.75)];
        let s = Status {
            health: 100.0,
            ammo: [0.0, 30.0, 0.0, 0.0],
            ammo_type: Some(1),
            clip: Some(4.0),
            weapons: &weapons,
            current: "campingrifle",
            powerups: &powerups,
            since_weapon_list: 10.0,
            ..Default::default()
        };
        let pics = draw(&s, 800.0);
        let bullets = pics.iter().find(|p| p.name == "gfx/hud/sb_bullets").unwrap();
        assert_eq!(bullets.size, Vec2::splat(24.0));
        assert!(pics.iter().any(|p| p.name == "gfx/hud/num_4" && p.color == Vec3::new(1.0, 1.0, 0.5)));
        // 3.75 s left: a quarter second into the blink, half grown.
        let strength: Vec<&Pic> = pics.iter().filter(|p| p.name == "gfx/hud/sb_str").collect();
        assert_eq!(strength.len(), 2);
        assert!((strength[1].alpha - 0.5).abs() < 1e-6 && strength[1].additive);
        assert!(strength[0].size.x > 22.0);
        // Dead: only the timer and the crosshair (none here).
        let dead = draw(&Status { health: 0.0, ..s }, 800.0);
        assert!(dead.iter().all(|p| p.name.starts_with("gfx/hud/num_")));
    }

    #[test]
    fn the_crosshair_follows_its_cvars() {
        let cvars: std::collections::HashMap<&str, &str> = [
            ("crosshair", "7"),
            ("crosshair_size", "0.5"),
            ("crosshair_color_alpha", "1"),
            ("crosshair_color_red", "1"),
            ("crosshair_color_green", "0"),
            ("crosshair_color_blue", "0"),
            ("crosshair_per_weapon", "0"),
            ("crosshair_color_override", "0"),
            ("crosshair_nex", ""),
            ("crosshair_nex_color_red", "0"),
            ("crosshair_nex_color_green", "0.9"),
            ("crosshair_nex_color_blue", "1"),
            ("crosshair_nex_color_alpha", "0.5"),
            ("crosshair_nex_size", "2"),
        ]
        .into();
        let with = |changes: &[(&'static str, &'static str)]| {
            let mut c = cvars.clone();
            c.extend(changes.iter().copied());
            move |n: &str| c.get(n).map(|v| v.to_string())
        };
        assert_eq!(crosshair_style(&with(&[]), "nex"), Some(("gfx/crosshair7".into(), Vec3::X, 1.0, 0.5)));
        // Per weapon: the weapon's picture, colour, alpha and size.
        let (name, color, alpha, size) = crosshair_style(&with(&[("crosshair_per_weapon", "1")]), "nex").unwrap();
        assert_eq!((name.as_str(), color, alpha, size), ("gfx/crosshairnex", Vec3::new(0.0, 0.9, 1.0), 0.5, 1.0));
        // ... in the common colour with the override.
        assert_eq!(crosshair_style(&with(&[("crosshair_per_weapon", "1"), ("crosshair_color_override", "1")]), "nex").unwrap().1, Vec3::X);
        assert_eq!(crosshair_style(&with(&[("crosshair", "0")]), "nex"), None);
    }
}
