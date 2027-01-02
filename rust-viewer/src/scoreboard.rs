//! The scores and the scoreboard of a deathmatch, as Rexuiz keeps them
//! (`score_give_frag` in `server/score.qc`) and draws them while Tab is
//! held or you are dead (`sbar_scoreboard_draw` in `client/sbar.qc`,
//! `cl_deathscoreboard 1`).
//!
//! The players are you (#1) and the figures standing at the spawn points,
//! listed like bots, named after `bots.txt`. The columns are those of the
//! default layout (`sbar_columns default`) in a deathmatch without the RM
//! mode (`rm 0`), `sv_rank 0`, `g_score_damage 0`, `g_score_bestweapon
//! 1` and no country flags (`sv_ip2country 0`): `ping pl cv name |
//! kills deaths suicides bestwep score`.
//!
//! `bestwep` follows your accuracy (`server/weapon/score.qc`): the weapon
//! that dealt the most damage, with its hits per 100 shots.
//!
//! Not ported: the time, frag and lead limits line (the viewer has none), the server's
//! message of the day, spectators, teams and the RM mode's fading.

use glam::{Vec2, Vec3};

use crate::hud::{Pic, Region, FILL};

/// `sbar_font`: `loadfont user1 gfx/vera-sans`.
pub const FONT: &str = "gfx/vera-sans";
/// `sbar_fontsize 11`, in console units.
const FONT_SIZE: Vec2 = Vec2::splat(11.0);
/// `SBAR_SCOREBOARD_OFFSET`: the top of the scoreboard.
const TOP: f32 = 50.0;
/// `sbar_scoreboard_alpha_bg`.
const ALPHA_BG: f32 = 0.6;
/// `sbar_border_thickness`.
const BORDER: f32 = 1.0;
pub const TABLE_HEADER: &str = "gfx/hud/sb_scoreboard_tableheader";
pub const TABLE_BACKGROUND: &str = "gfx/hud/sb_scoreboard_bg";
pub const ICONS: [&str; 3] = ["gfx/sb_playercolor_base", "gfx/sb_playercolor_shirt", "gfx/sb_playercolor_pants"];

/// The pictures the scoreboard draws.
pub fn pictures() -> Vec<String> {
    [FONT, TABLE_HEADER, TABLE_BACKGROUND].into_iter().chain(ICONS).map(String::from).chain(crate::osicons::pictures()).collect()
}

/// One player's scores (`SP_KILLS`, `SP_DEATHS`, `SP_SUICIDES` and
/// `SP_SCORE`, the primary one).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Score {
    pub kills: i32,
    pub deaths: i32,
    pub suicides: i32,
    pub score: i32,
}

/// A player's accuracy by weapon (`bullets_fired`, `bullets_hit`,
/// `actual_damage`) and the best weapon it makes (`WEAPON_SCORE`).
#[derive(Debug, Clone, Default)]
pub struct Accuracy {
    weapons: Vec<(&'static str, Tally)>,
    /// The best weapon and its rounded hits per 100 shots.
    pub best: Option<(&'static str, f32)>,
}

#[derive(Debug, Clone, Copy, Default)]
struct Tally {
    fired: f32,
    hits: f32,
    damage: f32,
}

impl Accuracy {
    fn tally(&mut self, weapon: &'static str) -> &mut Tally {
        let i = match self.weapons.iter().position(|(w, _)| *w == weapon) {
            Some(i) => i,
            None => {
                self.weapons.push((weapon, Tally::default()));
                self.weapons.len() - 1
            }
        };
        &mut self.weapons[i].1
    }

    /// `rint(hits * 100 / fired)`; 0 before any shot counts (QuakeC would
    /// divide by zero).
    fn percent(t: &Tally) -> f32 {
        if t.fired > 0.0 { (t.hits * 100.0 / t.fired + 0.5).floor() } else { 0.0 }
    }

    /// `weapon_score_fires`: `shots` more (the shot's `maxhits`); the best
    /// weapon's figure follows.
    pub fn fires(&mut self, weapon: &'static str, shots: f32) {
        let t = *{
            let t = self.tally(weapon);
            t.fired += shots;
            t
        };
        if self.best.map(|(w, _)| w) == Some(weapon) {
            self.best = Some((weapon, Self::percent(&t)));
        }
    }

    /// `weapon_score_hits`: one more hit of `damage` on a living player
    /// other than oneself. The weapon becomes the best one once it has
    /// dealt at least as much damage as the best one so far.
    pub fn hits(&mut self, weapon: &'static str, damage: f32) {
        let t = *{
            let t = self.tally(weapon);
            t.hits += 1.0;
            t.damage += damage;
            t
        };
        let best_damage = self.best.map_or(0.0, |(w, _)| self.weapons.iter().find(|(n, _)| *n == w).map_or(0.0, |(_, t)| t.damage));
        if best_damage <= t.damage {
            self.best = Some((weapon, Self::percent(&t)));
        }
    }
}

/// A player on the scoreboard.
#[derive(Debug, Clone)]
pub struct Player {
    /// With colour codes (`^1`, `^x1F0`).
    pub name: String,
    /// `colors`: shirt in the high nibble, pants in the low one.
    pub colors: u8,
    /// Shown as a bot in the `cv` column, else as a Rexuiz client, when
    /// `version` is unknown.
    pub bot: bool,
    /// The server's `cv` score (`CLIENT_VERSION_*`); `None` in a local
    /// game.
    pub version: Option<i32>,
    /// The server's `country` score: two lowercase letters or digits
    /// (`IP2C_SetCountry_Internal`), empty when unknown.
    pub country: String,
    pub score: Score,
    pub accuracy: Accuracy,
    /// Ping in milliseconds, 0 unknown (`N/A`); `None` for a player
    /// without scores yet (`gotscores`), shown as `>>>`.
    pub ping: Option<i32>,
    /// Packet loss in percent, 0 shown as nothing.
    pub packet_loss: i32,
    /// Listed under the table as a spectator (`TEAM_COLOR_SPECTATOR`):
    /// only the name, ping and client version show.
    pub spectator: bool,
    /// The system its viewer runs on, when a Rust server tells it
    /// (`rs_os`): the `os` column's icon ([`crate::osicons`]).
    pub os: Option<rexuiz_assets::os::Os>,
    /// Its Rust viewer: `Some` when a Rust server tells its system or
    /// build (`rs_os`, `rs_build`), with the build number when it has one.
    pub rust: Option<Option<u32>>,
}

impl Player {
    /// A player of a local game: no ping, no loss, playing.
    pub fn local(name: String, colors: u8, bot: bool) -> Self {
        Self {
            name,
            colors,
            bot,
            version: None,
            country: String::new(),
            score: Score::default(),
            accuracy: Accuracy::default(),
            ping: Some(0),
            packet_loss: 0,
            spectator: false,
            os: None,
            rust: None,
        }
    }
}

/// Everyone's scores, you first (entity #1) in a local game.
#[derive(Debug, Clone, Default)]
pub struct Scores {
    pub players: Vec<Player>,
    /// Your row, highlighted (0 in a local game).
    pub own: usize,
    /// The number after each player's name (`#N`, the entity); empty: the
    /// row's place plus one.
    pub numbers: Vec<usize>,
    /// No `cv` column: the server hides the client versions
    /// (`sv_clientversion_hidden`, its field then named `cvhidden`).
    pub hide_version: bool,
    /// The `cn` column's flag pictures' folder (`gfx/flagicons`, or a
    /// folder in it, `sv_ip2country_subpath`); `None`: no column, the
    /// server has no `country` field (`sv_ip2country 0`).
    pub flags: Option<String>,
}

/// `flag_animate`: the frame of an animated flag at `time`, if `country`
/// has one. "17" turns through 35 frames at 18 per second.
fn flag_frame(country: &str, time: f32) -> Option<u32> {
    (country == "17").then(|| ((time * 18.0).floor() as i64).rem_euclid(35) as u32)
}

/// The picture `flag_icon` asks for: `FOLDER/CC`, or `FOLDER/CC-FRAME`
/// for an animated flag, `FOLDER/xx` for no country.
pub fn flag_picture(folder: &str, country: &str, time: f32) -> String {
    match (country, flag_frame(country, time)) {
        ("", _) => format!("{folder}/xx"),
        (c, Some(frame)) => format!("{folder}/{c}-{frame}"),
        (c, None) => format!("{folder}/{c}"),
    }
}

/// `flag_icon`'s folder: `gfx/flagicons`, or `subpath` in it.
pub fn flag_folder(subpath: &str) -> String {
    if subpath.is_empty() { "gfx/flagicons".into() } else { format!("gfx/flagicons/{subpath}") }
}

impl Scores {
    /// `score_give_frag(attacker, target, 1)`: a frag of another player.
    pub fn frag(&mut self, attacker: usize, target: usize) {
        self.players[target].score.deaths += 1;
        let a = &mut self.players[attacker].score;
        a.kills += 1;
        a.score += 1;
    }

    /// `score_give_frag(target, target, -1)`: killed by oneself or the
    /// world (falls, lava, drowning, crushing, own splash damage).
    pub fn suicide(&mut self, target: usize) {
        let s = &mut self.players[target].score;
        s.deaths += 1;
        s.suicides += 1;
        s.score -= 1;
    }
}

/// The names of `bots.txt`: the first field of each line not starting
/// with `//`.
pub fn bot_names(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .filter_map(|l| l.split('\t').next().map(str::trim).filter(|n| !n.is_empty()).map(String::from))
        .collect()
}

/// A 16 by 16 character sheet's widths (`<font>.width`), in character
/// cells; 1 for each character without the file.
#[derive(Debug, Clone)]
pub struct Font {
    widths: [f32; 256],
}

impl Default for Font {
    fn default() -> Self {
        Self { widths: [1.0; 256] }
    }
}

impl Font {
    /// `LoadFont`'s width file: numbers, each plus the current
    /// `extraspacing`, for the characters in order. Its `scale` keyword is
    /// read and left out: Rexuiz's fonts do not use it.
    pub fn parse(text: &str) -> Self {
        let mut font = Self::default();
        let mut extra = 0.0;
        let mut tokens = text.split_whitespace();
        let mut ch = 0;
        while ch < 256 {
            let Some(t) = tokens.next() else { break };
            match t {
                "extraspacing" => extra = tokens.next().and_then(|v| v.parse().ok()).unwrap_or(0.0),
                "scale" => {
                    tokens.next();
                }
                _ => {
                    if let Ok(w) = t.parse::<f32>() {
                        font.widths[ch] = w + extra;
                        ch += 1;
                    }
                }
            }
        }
        font
    }

    /// `drawcolorcodedstring`: `text` from `pos`, `size` units a cell.
    pub fn draw(&self, pics: &mut Vec<Pic>, pos: Vec2, text: &str, size: f32, alpha: f32) {
        let mut x = pos.x;
        for (ch, color, alpha) in colored(text, Vec3::ONE, alpha) {
            let width = self.widths[usize::from(ch)];
            if ch != b' ' {
                pics.push(Pic { name: FONT.into(), pos: Vec2::new(x, pos.y), size: Vec2::new(size * width, size), color, alpha, additive: false, region: Region::Glyph { ch, width } });
            }
            x += width * size;
        }
    }

    /// `stringwidth(text, colors)` without a size: in character cells.
    /// With `colors`, colour codes take no room.
    pub fn width(&self, text: &str, colors: bool) -> f32 {
        if colors {
            colored(text, Vec3::ONE, 1.0).iter().map(|(ch, _, _)| self.widths[usize::from(*ch)]).sum()
        } else {
            text.bytes().map(|ch| self.widths[usize::from(ch)]).sum()
        }
    }
}

/// DarkPlacesRM's colour code colours (`string_colors`): `^0` to `^9`, the
/// alpha last.
const CODE_COLORS: [[f32; 4]; 10] = [
    [0.0, 0.0, 0.0, 1.0],
    [1.0, 0.0, 0.0, 1.0],
    [0.0, 1.0, 0.0, 1.0],
    [1.0, 1.0, 0.0, 1.0],
    [0.0, 0.0, 1.0, 1.0],
    [0.0, 1.0, 1.0, 1.0],
    [1.0, 0.0, 1.0, 1.0],
    [1.0, 1.0, 1.0, 1.0],
    [1.0, 1.0, 1.0, 0.5],
    [0.5, 0.5, 0.5, 1.0],
];

/// The characters of `text` with their colour and alpha: `^N` and
/// `^xRGB` set the colour (times `base`, from white `^7`), `^^` is a `^`.
fn colored(text: &str, base: Vec3, alpha: f32) -> Vec<(u8, Vec3, f32)> {
    let bytes: Vec<char> = text.chars().collect();
    let hex = |b: char| b.to_digit(16).map(|d| d as f32 / 15.0);
    let (mut color, mut a) = (base, alpha);
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == '^' && i + 1 < bytes.len() {
            let next = bytes[i + 1];
            if let Some(d) = next.to_digit(10) {
                let c = CODE_COLORS[d as usize];
                color = base * Vec3::new(c[0], c[1], c[2]);
                a = alpha * c[3];
                i += 2;
                continue;
            }
            if next == 'x'
                && i + 4 < bytes.len()
                && let (Some(r), Some(g), Some(b)) = (hex(bytes[i + 2]), hex(bytes[i + 3]), hex(bytes[i + 4]))
            {
                color = base * Vec3::new(r, g, b);
                a = alpha;
                i += 5;
                continue;
            }
            if next == '^' {
                out.push((b'^', color, a));
                i += 2;
                continue;
            }
        }
        out.push((glyph(bytes[i]), color, a));
        i += 1;
    }
    out
}

/// The font sheet's glyph for character `c`, as DarkPlaces' fonts map
/// them with `utf8_enable`: a code below 256 is its own glyph (128 to 255
/// are the coloured letters and symbols of Quake's character set, so a
/// name's `Ð` is the red `P`), U+E000 to U+E0FF are glyphs 0 to 255, and
/// another character, which the sheet does not have, is `?`.
pub fn glyph(c: char) -> u8 {
    match u32::from(c) {
        n @ 0..=0xff => n as u8,
        n @ 0xe000..=0xe0ff => (n - 0xe000) as u8,
        _ => b'?',
    }
}

/// `colormap_palette_color`: the scoreboard's colour of a shirt or pants
/// number; 15 cycles through the colours over `time` (seconds).
pub fn palette_color(c: u8, pants: bool, time: f32) -> Vec3 {
    let table = [
        [0.8, 0.8, 0.8],
        [0.6, 0.4, 0.0],
        [0.0, 1.0, 0.501961],
        [0.0, 1.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 0.658824, 1.0],
        [0.0, 1.0, 1.0],
        [0.501961, 1.0, 0.0],
        [0.501961, 0.0, 1.0],
        [1.0, 0.0, 1.0],
        [1.0, 0.0, 0.501961],
        [0.6, 0.6, 0.6],
        [1.0, 1.0, 0.0],
        [0.0, 0.313725, 1.0],
        [1.0, 0.501961, 0.0],
    ];
    match c {
        0..=14 => Vec3::from(table[usize::from(c)]),
        15 => {
            // Phases in sixths of a turn.
            let third = std::f32::consts::FRAC_PI_3;
            let (period, phases) = if pants {
                (std::f32::consts::E, [0.0, 2.0 * third, 4.0 * third])
            } else {
                (std::f32::consts::PI, [5.0 * third, 3.0 * third, third])
            };
            Vec3::from(phases.map(|p| 0.502 + 0.498 * (time / period + p).sin()))
        }
        _ => Vec3::ZERO,
    }
}

/// A scoreboard column (`sbar_field`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Ping,
    PacketLoss,
    Version,
    Country,
    Os,
    Name,
    Separator,
    Kills,
    Deaths,
    Suicides,
    BestWeapon,
    Score,
}

/// The default layout's columns in a deathmatch, with their titles:
/// `ping pl ?cv ?cn ?os name | ...`, the `?` columns there only when the
/// server has their fields ([`Scores::hide_version`], [`Scores::flags`]);
/// `os` (not Rexuiz's) when a player's system is known ([`Player::os`]).
const COLUMNS: [(&str, Field); 12] = [
    ("ping", Field::Ping),
    ("pl", Field::PacketLoss),
    ("cv", Field::Version),
    ("cn", Field::Country),
    ("os", Field::Os),
    ("name", Field::Name),
    ("|", Field::Separator),
    ("kills", Field::Kills),
    ("deaths", Field::Deaths),
    ("suicides", Field::Suicides),
    ("bestwep", Field::BestWeapon),
    ("score", Field::Score),
];

/// What a column shows for a player (`sbar_field_get`).
struct Cell {
    text: String,
    color: Vec3,
    /// The name's colour icons: picture and colour.
    icons: Vec<(&'static str, Vec3)>,
    /// The best weapon's icon, "named|numbered" as the HUD draws it.
    weapon: Option<String>,
}

/// `sbar_field_get`'s `SP_CLIENTVERSION`, named in full: the client and
/// colour of a `CLIENT_VERSION_*` value (`client-server/client.qh`), in
/// Rexuiz's colours (its letters R+, R, N+, N, B, U). `rust` is a Rust
/// viewer's build ([`Player::rust`]), shown in place of the unknown
/// client the game counts it as. The game sends no version number for
/// other clients, only these kinds.
fn version_cell(version: i32, rust: Option<Option<u32>>) -> (String, Vec3) {
    if let Some(build) = rust {
        let text = build.map_or_else(|| "Rust".to_string(), |b| format!("Rust b{b}"));
        return (text, Vec3::new(1.0, 0.6, 0.25));
    }
    let (text, color) = match version {
        4 => ("Rexuiz+", Vec3::new(0.25, 1.0, 0.25)),
        3 => ("Rexuiz", Vec3::new(0.75, 0.75, 0.25)),
        2 => ("Nexuiz+", Vec3::new(0.75, 0.5, 0.25)),
        1 => ("Nexuiz", Vec3::new(1.0, 0.25, 0.25)),
        7 => ("Bot", Vec3::new(0.5, 0.5, 1.0)),
        _ => ("?", Vec3::splat(0.5)),
    };
    (text.to_string(), color)
}

fn cell(field: Field, player: &Player, number: usize, time: f32) -> Cell {
    let plain = |text: String, color: Vec3| Cell { text, color, icons: Vec::new(), weapon: None };
    let s = &player.score;
    match field {
        // No scores yet: `\x8D\x8D\x8D`, arrows in the game's font, drawn
        // here as ">>>". An unknown ping (a local game's, a bot's) is
        // "N/A"; a ping goes from white at 80 ms to red at 300.
        Field::Ping => match player.ping {
            None => plain(">>>".into(), Vec3::ONE),
            Some(0) => plain("N/A".into(), Vec3::ONE),
            Some(ping) => {
                let t = (ping as f32 - 80.0).clamp(0.0, 220.0) / 220.0;
                plain(ping.to_string(), Vec3::ONE - Vec3::new(0.0, 1.0, 1.0) * t)
            }
        },
        // No scores yet: "N/A"; no loss: nothing; else from pink to red
        // at 20%.
        Field::PacketLoss => match (player.ping, player.packet_loss) {
            (None, _) => plain("N/A".into(), Vec3::ONE),
            (_, 0) => plain(String::new(), Vec3::ONE),
            (_, loss) => {
                let t = (loss as f32).clamp(0.0, 20.0) / 20.0;
                plain(loss.to_string(), Vec3::new(1.0, 0.5, 0.5) - Vec3::new(0.0, 0.5, 0.5) * t)
            }
        },
        Field::Version => {
            // A local game's players: bots, and you as a Rexuiz client.
            let (text, color) = version_cell(player.version.unwrap_or(if player.bot { 7 } else { 4 }), player.rust);
            plain(text, color)
        }
        // Drawn as a picture; the text is the country code.
        Field::Country => plain(player.country.clone(), Vec3::ONE),
        // Drawn as a picture.
        Field::Os => plain(String::new(), Vec3::ONE),
        Field::Name => Cell {
            text: format!("{}^0#{number}", player.name),
            color: Vec3::ONE,
            icons: vec![
                (ICONS[0], Vec3::ONE),
                (ICONS[1], palette_color(player.colors >> 4, false, time)),
                (ICONS[2], palette_color(player.colors & 15, true, time)),
            ],
            weapon: None,
        },
        Field::Separator => plain(String::new(), Vec3::ONE),
        Field::Kills => plain(s.kills.to_string(), Vec3::ONE),
        Field::Deaths => plain(s.deaths.to_string(), Vec3::ONE),
        Field::Suicides => plain(s.suicides.to_string(), Vec3::ONE),
        // The weapon's icon and "N%"; nothing before a hit.
        Field::BestWeapon => match player.accuracy.best {
            Some((weapon, percent)) => {
                let [named, numbered] = crate::hud::weapon_icons(weapon);
                Cell { text: format!("{percent}%"), color: Vec3::ONE, icons: Vec::new(), weapon: Some(format!("{named}|{numbered}")) }
            }
            None => plain(String::new(), Vec3::ONE),
        },
        // The primary score in yellow.
        Field::Score => plain(s.score.to_string(), Vec3::new(1.0, 1.0, 0.0)),
    }
}

/// The scoreboard's state from one frame to the next: the columns only
/// grow (`sbar_size`), the width follows the widest row of the frame
/// before (`sbar_width_wanted`), and players keep their order on a tie.
#[derive(Debug, Clone)]
pub struct Scoreboard {
    /// This frame's columns: [`COLUMNS`] but the server's missing ones.
    columns: Vec<(&'static str, Field)>,
    /// This frame's [`Scores::flags`].
    flags: Option<String>,
    sizes: Vec<f32>,
    width_wanted: f32,
    order: Vec<usize>,
}

/// What the scoreboard needs besides the scores.
pub struct View<'a> {
    pub font: &'a Font,
    /// A picture's size in pixels, if it is loaded.
    pub picture_size: &'a dyn Fn(&str) -> Option<Vec2>,
    /// The map's name without its folder nor extension.
    pub map: &'a str,
    /// Its mapinfo's `description`, if any.
    pub description: &'a str,
    /// The console's width (its height is [`crate::hud::CONSOLE_HEIGHT`]).
    pub width: f32,
    /// For the cycling colour 15, in seconds.
    pub time: f32,
    /// The titles' colour, `sbar_color_bg_r`, `_g`, `_b` (0 0.25 0.17),
    /// and how much of it tints the table, `sbar_color_bg_team` (0.5).
    pub background: Vec3,
    pub background_team: f32,
}

/// Draws into a list of pictures.
struct Pen<'a> {
    font: &'a Font,
    pics: Vec<Pic>,
}

impl Pen<'_> {
    fn pic(&mut self, name: &str, pos: Vec2, size: Vec2, color: Vec3, alpha: f32, region: Region) {
        self.pics.push(Pic { name: name.into(), pos, size, color, alpha, additive: false, region });
    }

    fn fill(&mut self, pos: Vec2, size: Vec2, color: Vec3, alpha: f32) {
        self.pic(FILL, pos, size, color, alpha, Region::Whole);
    }

    /// `drawstring` (colour codes drawn as they are) or
    /// `drawcolorcodedstring` (`colors`).
    fn text(&mut self, pos: Vec2, text: &str, color: Vec3, alpha: f32, colors: bool) {
        let chars = if colors { colored(text, color, alpha) } else { text.chars().map(|ch| (glyph(ch), color, alpha)).collect() };
        let mut x = pos.x;
        for (ch, color, alpha) in chars {
            let width = self.font.widths[usize::from(ch)];
            if ch != b' ' {
                let size = Vec2::new(FONT_SIZE.x * width, FONT_SIZE.y);
                self.pic(FONT, Vec2::new(x, pos.y), size, color, alpha, Region::Glyph { ch, width });
            }
            x += width * FONT_SIZE.x;
        }
    }

    /// `draw_borderlines`: a frame of `thickness` around the box.
    fn border(&mut self, thickness: f32, pos: Vec2, dim: Vec2, color: Vec3, alpha: f32) {
        let side = Vec2::new(thickness, dim.y);
        let left = pos - Vec2::new(thickness, 0.0);
        self.fill(left, side, color, alpha);
        self.fill(left + Vec2::new(dim.x + thickness, 0.0), side, color, alpha);
        let line = Vec2::new(dim.x + thickness * 2.0, thickness);
        let top = left - Vec2::new(0.0, thickness);
        self.fill(top, line, color, alpha);
        self.fill(top + Vec2::new(0.0, dim.y + thickness), line, color, alpha);
    }

    /// `draw_pic_tiled`: `area` covered with copies of a `tile` big
    /// picture, the last row and column cut.
    fn tiled(&mut self, pos: Vec2, name: &str, tile: Vec2, area: Vec2, color: Vec3, alpha: f32) {
        if tile.x <= 0.0 || tile.y <= 0.0 {
            return;
        }
        let end = pos + area;
        let mut y = pos.y;
        while y < end.y {
            let mut x = pos.x;
            while x < end.x {
                let size = Vec2::new(tile.x.min(end.x - x), tile.y.min(end.y - y));
                self.pic(name, Vec2::new(x, y), size, color, alpha, Region::Corner(size / tile));
                x += tile.x;
            }
            y += tile.y;
        }
    }
}

impl Default for Scoreboard {
    fn default() -> Self {
        // `sbar_field_set`: each column starts as wide as its title.
        Self { columns: Vec::new(), flags: None, sizes: Vec::new(), width_wanted: 0.0, order: Vec::new() }
    }
}

impl Scoreboard {
    /// The scoreboard's pictures for this frame.
    pub fn draw(&mut self, scores: &Scores, v: &View) -> Vec<Pic> {
        let font = v.font;
        let fs = FONT_SIZE;
        let columns: Vec<(&'static str, Field)> = COLUMNS
            .iter()
            .copied()
            .filter(|(_, f)| match f {
                Field::Version => !scores.hide_version,
                Field::Country => scores.flags.is_some(),
                Field::Os => scores.players.iter().any(|p| p.os.is_some()),
                _ => true,
            })
            .collect();
        if self.columns != columns {
            self.sizes = columns.iter().map(|(title, _)| font.width(title, false)).collect();
            self.columns = columns;
        }
        self.flags.clone_from(&scores.flags);
        // `sbar_scores_players_compare`: the higher score first; a tie
        // keeps the order of the frame before.
        self.order.retain(|&i| i < scores.players.len());
        for i in 0..scores.players.len() {
            if !self.order.contains(&i) {
                self.order.push(i);
            }
        }
        self.order.sort_by_key(|&i| std::cmp::Reverse(scores.players[i].score.score));

        let width = (self.width_wanted * fs.x).min(v.width - 13.0 * fs.x).max(400.0);
        self.width_wanted = 0.0;
        let (xmin, xmax) = (0.5 * (v.width - width), v.width - 0.5 * (v.width - width));
        let mut pen = Pen { font, pics: Vec::new() };
        let mut pos = Vec2::new(xmin, TOP);
        let centred = |pen: &mut Pen, pos: Vec2, text: &str| {
            let x = 0.5 * (width - fs.x * font.width(text, true));
            pen.text(pos + Vec2::new(x, 0.0), text, Vec3::ONE, 0.8, true);
        };
        centred(&mut pen, pos, &format!("^7Playing ^3DM^7 on ^2{}", v.map));
        pos.y += fs.y;
        if !v.description.is_empty() {
            centred(&mut pen, pos, &format!("^7({}^7)", v.description));
            pos.y += fs.y;
        }
        pos.y += fs.y;
        let tile = (v.picture_size)(TABLE_BACKGROUND).unwrap_or(Vec2::ZERO);
        let mut pos = self.table(&mut pen, pos, scores, v, width, (xmin, xmax), tile);
        // The spectators under the table, their title above them.
        let title = pos + Vec2::new(0.0, 0.75 * fs.y);
        pos.y += 2.0 * fs.y;
        let mut specs = 0;
        for &p in self.order.clone().iter().filter(|&&p| scores.players[p].spectator) {
            let number = scores.numbers.get(p).copied().unwrap_or(p + 1);
            self.row(&mut pen, pos, &scores.players[p], number, p == scores.own, specs, v, width, xmax);
            pos.y += 1.25 * fs.y;
            specs += 1;
        }
        if specs > 0 {
            pen.text(title, "Spectators", Vec3::ONE, 1.0, false);
        }
        pen.pics
    }

    /// `sbar_scoreboard_table_draw` for the players but the spectators,
    /// in the dark green of `sbar_color_bg`. Returns where the table ends,
    /// an empty row below it.
    #[allow(clippy::too_many_arguments)]
    fn table(&mut self, pen: &mut Pen, mut pos: Vec2, scores: &Scores, v: &View, width: f32, (xmin, xmax): (f32, f32), tile: Vec2) -> Vec2 {
        let fs = FONT_SIZE;
        let rgb = v.background;
        let row = 1.25 * fs.y;
        let playing = scores.players.iter().filter(|p| !p.spectator).count();
        let body = row * playing.max(1) as f32;
        pos -= Vec2::ONE;
        let mut dim = Vec2::new(width + 2.0, row);
        pen.pic(TABLE_HEADER, pos, dim, Vec3::splat(0.5), ALPHA_BG, Region::Whole);
        dim.y += BORDER + body;
        pen.border(BORDER, pos, dim, Vec3::ZERO, ALPHA_BG);
        pos.y += row;
        pen.fill(pos, Vec2::new(dim.x, BORDER), Vec3::ZERO, ALPHA_BG);
        pos.y += BORDER;
        pen.tiled(pos, TABLE_BACKGROUND, tile, Vec2::new(dim.x, body), rgb * v.background_team, ALPHA_BG);
        pos.y -= row + BORDER;
        pos += Vec2::ONE;
        // The titles, with every other column shaded
        // (`sbar_scoreboard_highlight 1`).
        let column_height = row + BORDER + body;
        let columns = self.columns.clone();
        let separator = columns.iter().position(|(_, f)| *f == Field::Separator).unwrap_or(columns.len());
        for i in 0..separator {
            let column = Vec2::new(fs.x * self.sizes[i] + fs.x, column_height);
            if i % 2 == 1 {
                pen.fill(pos - Vec2::new(fs.x / 2.0, 1.0), column, Vec3::ZERO, ALPHA_BG * 0.2);
            }
            pen.text(pos, columns[i].0, rgb, 1.0, false);
            pos.x += column.x;
        }
        pos.x = xmax;
        for i in (separator + 1..columns.len()).rev() {
            pos.x -= self.sizes[i] * fs.x;
            if i % 2 == 0 {
                let w = if i == columns.len() - 1 { fs.x * self.sizes[i] + fs.x / 2.0 + 1.0 } else { fs.x * self.sizes[i] + fs.x };
                pen.fill(pos - Vec2::new(fs.x / 2.0, 1.0), Vec2::new(w, column_height), Vec3::ZERO, ALPHA_BG * 0.2);
            }
            let title = columns[i].0;
            pen.text(pos + Vec2::new((self.sizes[i] - pen.font.width(title, false)) * fs.x, 0.0), title, rgb, 1.0, false);
            pos.x -= fs.x;
        }
        pos = Vec2::new(xmin, pos.y + row + BORDER);
        for (n, &p) in self.order.clone().iter().filter(|&&p| !scores.players[p].spectator).enumerate() {
            let number = scores.numbers.get(p).copied().unwrap_or(p + 1);
            self.row(pen, pos, &scores.players[p], number, p == scores.own, n, v, width, xmax);
            pos.y += row;
        }
        if playing == 0 {
            pos.y += row;
        }
        pos.y += row;
        pos
    }

    /// `sbar_scoreboard_columns_width_fix`: the text to draw, its width,
    /// and the name's icons' width and margin, in character cells; widens
    /// the column to fit.
    fn fit(&mut self, i: usize, cell: &Cell, v: &View, width: f32) -> (String, f32, f32, f32) {
        let font = v.font;
        let fs = FONT_SIZE;
        let icon = cell
            .icons
            .iter()
            .filter_map(|(name, _)| (v.picture_size)(name))
            .map(|s| s.x / s.y.max(1.0))
            .fold(0.0, f32::max)
            * fs.y
            / fs.x;
        let margin = if icon != 0.0 { font.width(" ", false) } else { 0.0 };
        let (text, len) = match self.columns[i].1 {
            Field::Name => {
                // The name takes the room the other columns leave; the
                // separator counts too, as in Rexuiz.
                let mut room = width / fs.x;
                for (j, size) in self.sizes.iter().enumerate() {
                    if j != i {
                        room -= size + 1.0;
                    }
                }
                room += 1.0;
                self.sizes[i] = room;
                if icon != 0.0 {
                    room -= margin + icon;
                }
                let text = shorten(font, &cell.text, room);
                let len = font.width(&text, true);
                (text, len)
            }
            Field::BestWeapon => (cell.text.clone(), font.width("XXXXXX", false)),
            Field::Country => (cell.text.clone(), font.width("XX", false)),
            Field::Os => (String::new(), font.width("XX", false)),
            _ => (cell.text.clone(), font.width(&cell.text, false)),
        };
        let needed = len + margin + icon;
        if self.sizes[i] < needed {
            self.sizes[i] = needed;
        }
        (text, len, icon, margin)
    }

    /// `sbar_scoreboard_item_draw`: one player's row, numbers right
    /// aligned in their columns.
    #[allow(clippy::too_many_arguments)]
    fn row(&mut self, pen: &mut Pen, mut pos: Vec2, player: &Player, number: usize, is_self: bool, n: usize, v: &View, width: f32, xmax: f32) {
        let fs = FONT_SIZE;
        let band = Vec2::new(width + 2.0, 1.25 * fs.y);
        if is_self {
            pen.fill(pos - Vec2::ONE, band, Vec3::ONE, 0.25);
        } else if n.is_multiple_of(2) {
            pen.fill(pos - Vec2::ONE, band, Vec3::ONE, 0.09);
        }
        let mut wanted = 0.0;
        let columns = self.columns.clone();
        let separator = columns.iter().position(|(_, f)| *f == Field::Separator).unwrap_or(columns.len());
        let draw = |board: &mut Self, pen: &mut Pen, i: usize, pos: Vec2, right: bool, wanted: &mut f32| {
            let field = columns[i].1;
            let title_width = pen.font.width(columns[i].0, false) + 1.0;
            let size = board.sizes[i];
            let c = cell(field, player, number, v.time);
            let (text, len, icon, margin) = board.fit(i, &c, v, width);
            // Each column as wide as its title or its contents (the `cv`
            // column's client names are wider than its title).
            *wanted += if field == Field::Name { (pen.font.width(&c.text, false) + margin + icon + 1.0).max(title_width) } else { (len + margin + icon + 1.0).max(title_width) };
            // Left columns: `pos` is past the column; right ones: at its
            // right edge.
            let lead = if right { 0.0 } else { fs.x };
            // A spectator shows only its name, ping, client version and
            // flag (on the right of the separator, name and ping).
            let shown = matches!(field, Field::Name | Field::Ping) || (!right && matches!(field, Field::Version | Field::Country | Field::Os));
            if player.spectator && !shown {
                return size;
            }
            match field {
                Field::Name => {
                    let x = if right { fs.x * len } else { fs.x * (size - icon - margin) + fs.x };
                    pen.text(pos - Vec2::new(x, 0.0), &text, Vec3::ONE, 1.0, true);
                    let x = fs.x * board.sizes[i] + lead;
                    for (name, color) in &c.icons {
                        pen.pic(name, pos - Vec2::new(x, 0.0), Vec2::new(fs.x * icon, fs.y), *color, 1.0, Region::Whole);
                    }
                }
                // The flag, 1.5 by 1 cells; its folder's `xx` when the
                // country's picture is missing (`flag_icon`).
                Field::Country => {
                    if let Some(folder) = &board.flags {
                        let mut name = flag_picture(folder, &c.text, v.time);
                        if (v.picture_size)(&name).is_none() {
                            name = flag_picture(folder, "", v.time);
                        }
                        pen.pic(&name, pos - Vec2::new(len * fs.x + lead, 0.0), Vec2::new(1.5, 1.0) * fs.x, Vec3::ONE, 1.0, Region::Whole);
                    }
                }
                // The system's icon, a cell's height square.
                Field::Os => {
                    if let Some(os) = player.os {
                        pen.pic(&crate::osicons::picture(os), pos - Vec2::new(len * fs.x + lead, 0.0), Vec2::splat(fs.y), Vec3::ONE, 1.0, Region::Whole);
                    }
                }
                // The icon 2 by 1 cells, then the figure 2 cells on.
                Field::BestWeapon => {
                    if let Some(icon) = &c.weapon {
                        let x = len * fs.x + lead;
                        pen.pic(icon, pos - Vec2::new(x, 0.0), Vec2::new(2.0, 1.0) * fs.x, Vec3::ONE, 1.0, Region::Whole);
                        pen.text(pos - Vec2::new(x - 2.0 * fs.x, 0.0), &text, c.color, 1.0, false);
                    }
                }
                _ => pen.text(pos - Vec2::new(len * fs.x + lead, 0.0), &text, c.color, 1.0, false),
            }
            size
        };
        for i in 0..separator {
            pos.x += fs.x * self.sizes[i] + fs.x;
            draw(self, pen, i, pos, false, &mut wanted);
        }
        pos.x = xmax;
        for i in (separator + 1..columns.len()).rev() {
            let size = draw(self, pen, i, pos, true, &mut wanted);
            pos.x -= fs.x * size + fs.x;
        }
        self.width_wanted = self.width_wanted.max(wanted);
    }
}

/// `str_shorten_to_width` with colour codes: the longest start of `text`
/// at most `room` cells wide, codes taking no room.
fn shorten(font: &Font, text: &str, room: f32) -> String {
    if font.width(text, true) <= room {
        return text.to_string();
    }
    let mut end = text.len();
    while end > 0 {
        end -= 1;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        if font.width(&text[..end], true) <= room {
            return text[..end].to_string();
        }
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name as a public server sends it: UTF-8, Quake's control
    /// symbols and red letters, colour codes. Each character is one glyph.
    #[test]
    fn names_are_drawn_by_character_not_byte() {
        let name = "^xFFF\u{4}\u{4}\u{d0}\u{c5}^xE00\u{d4}\u{c5}\u{4}\u{4}^7";
        let glyphs: Vec<u8> = colored(name, Vec3::ONE, 1.0).into_iter().map(|(g, _, _)| g).collect();
        assert_eq!(glyphs, [4, 4, 0xd0, 0xc5, 0xd4, 0xc5, 4, 4]);
        assert_eq!(glyph('\u{e012}'), 0x12);
        assert_eq!(glyph('中'), b'?');
    }

    fn players(n: usize) -> Scores {
        Scores {
            own: 0,
            numbers: Vec::new(),
            players: (0..n).map(|i| Player::local(["Ann", "Bob", "Cid"][i].into(), 102, i > 0)).collect(),
            ..Scores::default()
        }
    }

    #[test]
    fn frags_and_suicides_follow_score_give_frag() {
        let mut s = players(2);
        s.frag(0, 1);
        s.frag(0, 1);
        s.suicide(0);
        assert_eq!(s.players[0].score, Score { kills: 2, deaths: 1, suicides: 1, score: 1 });
        assert_eq!(s.players[1].score, Score { kills: 0, deaths: 2, suicides: 0, score: 0 });
    }

    #[test]
    fn widths_and_colour_codes_follow_darkplaces() {
        let font = Font::parse("extraspacing 0.5\n0.25 0.75\nscale 2\n1");
        assert_eq!(font.widths[..3], [0.75, 1.25, 1.5]);
        assert_eq!(font.widths[3], 1.0);
        let font = Font::default();
        assert_eq!(font.width("^1ab^x0F0c^^", true), 4.0);
        assert_eq!(font.width("^1ab", false), 4.0);
        let chars = colored("a^1b^8c", Vec3::ONE, 0.8);
        assert_eq!(chars[0], (b'a', Vec3::ONE, 0.8));
        assert_eq!(chars[1], (b'b', Vec3::new(1.0, 0.0, 0.0), 0.8));
        assert_eq!(chars[2], (b'c', Vec3::ONE, 0.4));
        assert_eq!(bot_names("//name\tmodel\nHellfire\tcarni\t0\n\nToxic\tcarni\n"), ["Hellfire", "Toxic"]);
        assert_eq!(shorten(&font, "^1abcdef", 3.0), "^1abc");
    }

    #[test]
    fn the_scoreboard_lists_the_best_first_and_settles_its_width() {
        let mut s = players(3);
        s.frag(2, 1);
        let font = Font::default();
        let size = |n: &str| match n {
            TABLE_BACKGROUND => Some(Vec2::new(1024.0, 384.0)),
            n if ICONS.contains(&n) => Some(Vec2::new(32.0, 16.0)),
            _ => None,
        };
        let view = View { font: &font, picture_size: &size, map: "dance", description: "", width: 1067.0, time: 0.0, background: Vec3::new(0.0, 0.25, 0.17), background_team: 0.5 };
        let mut board = Scoreboard::default();
        let first = board.draw(&s, &view);
        // At first 400 units wide, centred on a 16:9 console (600 units
        // high): the client names of the `cv` column need its width.
        let header = first.iter().find(|p| p.name == TABLE_HEADER).unwrap();
        assert_eq!(header.pos.x, (1067.0 - 400.0) / 2.0 - 1.0);
        assert_eq!(header.size.x, 402.0);
        let pics = board.draw(&s, &view);
        let names: Vec<f32> = pics
            .iter()
            .filter(|p| matches!(p.region, Region::Glyph { ch: b'#', .. }))
            .map(|p| p.pos.y)
            .collect();
        assert_eq!(names.len(), 3);
        // The fragger (#3) first, then you (#1), then the fragged (#2).
        let digit_after_hash = |y: f32| {
            pics.iter()
                .filter(|p| p.pos.y == y && p.name == FONT)
                .filter_map(|p| match p.region {
                    Region::Glyph { ch, .. } if ch.is_ascii_digit() => Some((p.pos.x, ch)),
                    _ => None,
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, ch)| ch)
        };
        let order: Vec<Option<u8>> = names.iter().map(|&y| digit_after_hash(y)).collect();
        assert_eq!(order, [Some(b'3'), Some(b'1'), Some(b'2')]);
        // Your row is lit brighter.
        assert!(pics.iter().any(|p| p.name == FILL && p.alpha == 0.25 && p.pos.y == names[1] - 1.0));
        // The width now fits the widest row, and the background is tiled
        // over the table.
        let header = pics.iter().find(|p| p.name == TABLE_HEADER).unwrap();
        assert!(header.size.x >= 402.0);
        assert!(pics.iter().any(|p| p.name == TABLE_BACKGROUND && matches!(p.region, Region::Corner(_))));
    }

    #[test]
    fn the_client_column_names_the_game_and_a_rust_viewers_build() {
        let text = |v: i32, rust: Option<Option<u32>>| version_cell(v, rust).0;
        assert_eq!([text(4, None), text(3, None), text(2, None), text(1, None), text(7, None), text(0, None)], ["Rexuiz+", "Rexuiz", "Nexuiz+", "Nexuiz", "Bot", "?"]);
        // A Rust viewer counts as unknown for the game: its build shows.
        assert_eq!(text(0, Some(Some(885))), "Rust b885");
        assert_eq!(text(0, Some(None)), "Rust");
    }

    #[test]
    fn spectators_go_under_the_table_and_pings_are_coloured() {
        let mut s = players(3);
        s.players[1].spectator = true;
        s.players[1].ping = None;
        s.players[2].ping = Some(300);
        s.players[2].packet_loss = 20;
        let font = Font::default();
        let size = |_: &str| None;
        let view = View { font: &font, picture_size: &size, map: "dance", description: "", width: 800.0, time: 0.0, background: Vec3::new(0.0, 0.25, 0.17), background_team: 0.5 };
        // The second frame, its width settled.
        let mut board = Scoreboard::default();
        board.draw(&s, &view);
        let pics = board.draw(&s, &view);
        let glyphs = |text: &str| -> Vec<&Pic> {
            let bytes = text.as_bytes();
            pics.windows(bytes.len())
                .find(|w| w.iter().zip(bytes).all(|(p, b)| matches!(p.region, Region::Glyph { ch, .. } if ch == *b)))
                .map(|w| w.iter().collect())
                .unwrap_or_default()
        };
        // The title sits under the table, the spectator's row below it,
        // its scores left out but its ">>>" ping shown.
        let title = glyphs("Spectators");
        let bob = glyphs("Bob");
        let cid = glyphs("Cid");
        let text: String = pics.iter().filter_map(|p| match p.region { Region::Glyph { ch, .. } => Some(ch as char), _ => None }).collect();
        assert!(!title.is_empty() && !bob.is_empty() && !cid.is_empty(), "{text}");
        assert!(cid[0].pos.y < title[0].pos.y && title[0].pos.y < bob[0].pos.y);
        assert!(glyphs(">>>").iter().all(|p| p.pos.y == bob[0].pos.y));
        let score_zeros = pics.iter().filter(|p| p.pos.y == bob[0].pos.y && matches!(p.region, Region::Glyph { ch: b'0', .. })).count();
        assert_eq!(score_zeros, 0);
        // 300 ms is red; 20% loss is red too.
        assert!(glyphs("300").iter().all(|p| p.color == Vec3::new(1.0, 0.0, 0.0)));
        assert!(glyphs("20").iter().any(|p| p.color == Vec3::new(1.0, 0.0, 0.0)));
    }

    #[test]
    #[ignore = "needs the Rexuiz game data"]
    fn the_scoreboard_font_pictures_and_bot_names_load() {
        let mut vfs = rexuiz_assets::Vfs::new();
        for dir in rexuiz_assets::default_game_dirs() {
            vfs.mount_game_dir(&dir).unwrap();
        }
        for name in pictures() {
            let image = rexuiz_assets::image::load(&vfs, &name).unwrap_or_else(|| panic!("{name}"));
            println!("{name}: {}x{}", image.width, image.height);
        }
        let font = Font::parse(&String::from_utf8_lossy(&vfs.read(&format!("{FONT}.width")).unwrap()));
        // Vera Sans: a space is 0.40625 cells, an "m" 0.953125.
        assert_eq!((font.widths[usize::from(b' ')], font.widths[usize::from(b'm')]), (0.40625, 0.953125));
        let bots = bot_names(&String::from_utf8_lossy(&vfs.read("bots.txt").unwrap()));
        assert_eq!(bots.first().map(String::as_str), Some("Hellfire"));
    }

    #[test]
    fn the_best_weapon_is_the_one_that_dealt_the_most_damage() {
        let mut a = Accuracy::default();
        a.fires("shotgun", 12.0);
        assert_eq!(a.best, None);
        a.hits("shotgun", 4.0);
        a.hits("shotgun", 4.0);
        // 2 of 12: 16.67 rounds to 17.
        assert_eq!(a.best, Some(("shotgun", 17.0)));
        // More shots lower the best weapon's figure.
        a.fires("shotgun", 4.0);
        assert_eq!(a.best, Some(("shotgun", 13.0)));
        // A rocket's 80 damage outweighs the shotgun's 8.
        a.fires("rocketlauncher", 1.0);
        assert_eq!(a.best, Some(("shotgun", 13.0)));
        a.hits("rocketlauncher", 80.0);
        assert_eq!(a.best, Some(("rocketlauncher", 100.0)));
        // Another weapon's shots leave the figure as it is.
        a.fires("shotgun", 10.0);
        assert_eq!(a.best, Some(("rocketlauncher", 100.0)));
    }
}
