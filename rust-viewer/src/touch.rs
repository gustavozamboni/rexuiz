//! The on-screen touch controls of DarkPlacesRM (`vid_touchscreen.c`),
//! on by default on a phone as in its mobile builds (`DP_MOBILETOUCH`).
//!
//! The game's `dptouchscreen.cfg` lays the areas out, one a line:
//! `<mode> <corner> <x> <y> <width> <height> <icon> <command>`, in
//! console units. `mode` is a bit field: 1 menu or console, 2 game, 4
//! text, 32 shown only while the controls are turned off. `corner`
//! places `x` and `y` from the right (1), the bottom (2), the horizontal
//! (4) or vertical (8) centre; 16 scales them from a 640 by 480 screen.
//! `dptouchscreen_custom.cfg`, the engine's editor's file, replaces the
//! lines with the same mode and command.
//!
//! A finger belongs to the first area it went down in until it lifts.
//! An area's command is comma separated parts: `*move` walks by the
//! finger's distance from where it went down, `*aim` turns by its motion
//! since the last frame, `*menu` opens the menu, `*touchtoggle` turns
//! the controls off and on (when lifted); a `+` command holds while
//! touched, any other runs when touched.
//!
//! Not ported: the layout editor (`*toucheditortoggle`; the Input
//! settings give the scale and the mirroring instead), the menus' areas
//! (the menus take touches themselves), the screen keyboard button and
//! voice chat (`+snd_voip_talk`, no VOIP yet): their areas are dropped.

use glam::{Vec2, Vec3};

use crate::hud::{Pic, Region};

/// The parts of a command that do nothing here (see the module's doc):
/// an area with only those is dropped.
const UNSUPPORTED: [&str; 5] = ["*toucheditortoggle", "*keyboard", "*menumirrortoggle", "*click", "+snd_voip_talk"];

/// Mode bits (`dest`).
const MODE_GAME: u32 = 2;
const MODE_OFF: u32 = 32;

/// One area of the layout, in console units before its corner.
#[derive(Debug, Clone, PartialEq)]
pub struct Area {
    pub mode: u32,
    pub corner: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    /// The icon's picture name, without extension.
    pub image: String,
    pub command: String,
}

/// `VID_TouchscreenLoad`: the areas of `text`, the lines that do not
/// parse skipped (`//` comments, missing fields), and those with only
/// unsupported commands or no game mode dropped.
pub fn parse(text: &str) -> Vec<Area> {
    text.lines()
        .filter_map(|line| {
            let w: Vec<&str> = line.split_whitespace().collect();
            if w.len() < 8 || w[0].starts_with('/') {
                return None;
            }
            // `atoi`: 0 for what is not a number.
            let int = |s: &str| s.parse::<i64>().unwrap_or(0);
            let image = w[6];
            let image = image.rsplit_once('.').filter(|(_, e)| !e.contains('/')).map_or(image, |(stem, _)| stem);
            Some(Area {
                mode: int(w[0]) as u32,
                corner: int(w[1]) as u32,
                x: int(w[2]) as f32,
                y: int(w[3]) as f32,
                width: int(w[4]) as f32,
                height: int(w[5]) as f32,
                image: image.to_string(),
                command: w[7].to_string(),
            })
        })
        .collect()
}

/// The layout: `base` (`dptouchscreen.cfg`) with the lines of `custom`
/// (`dptouchscreen_custom.cfg`) over the base's with the same mode and
/// command; then only what the game mode uses and this port runs.
pub fn layout(base: &str, custom: Option<&str>) -> Vec<Area> {
    let mut areas = parse(base);
    for line in custom.map(parse).unwrap_or_default() {
        if let Some(a) = areas.iter_mut().find(|a| a.mode == line.mode && a.command == line.command) {
            *a = line;
        }
    }
    areas.retain(|a| a.mode & (MODE_GAME | MODE_OFF) != 0 && a.command.split(',').any(|p| !p.is_empty() && !UNSUPPORTED.contains(&p)));
    areas
}

/// The settings (`vid_touchscreen_*` and the speeds of `CL_Input`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// `vid_touchscreen_scale` (1; 0.1 to 10), the game areas' size.
    pub scale: f32,
    /// `vid_touchscreen_mirror` (0): the game areas swap sides.
    pub mirror: bool,
    /// `vid_touchscreen_sensitivity` (0.25), the aim's.
    pub sensitivity: f32,
    /// `vid_touchscreen_overlayalpha` (0.5), the icons' opacity.
    pub overlay_alpha: f32,
    /// `cl_forwardspeed` (400) and `cl_sidespeed` (350), the walk's at
    /// one thirty-second of the screen from where the finger went down.
    pub forward_speed: f32,
    pub side_speed: f32,
    /// `cl_pitchspeed` (150) and `cl_yawspeed` (140): degrees for each
    /// thirty-second of the screen the finger moves, times the
    /// sensitivity.
    pub pitch_speed: f32,
    pub yaw_speed: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { scale: 1.0, mirror: false, sensitivity: 0.25, overlay_alpha: 0.5, forward_speed: 400.0, side_speed: 350.0, pitch_speed: 150.0, yaw_speed: 140.0 }
    }
}

/// A finger on the screen, in fractions of the window (0 to 1, from the
/// top left).
#[derive(Debug, Clone, PartialEq)]
struct Finger {
    id: u64,
    pos: Vec2,
    start: Vec2,
    /// The area it belongs to, by index.
    area: Option<usize>,
}

/// What a frame of touches does.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frame {
    /// Commands in order: a `+` one with `true` when touched and `false`
    /// when let go, the others with `true` when touched.
    pub commands: Vec<(String, bool)>,
    /// Forward and side moves to add, in units a second
    /// (`cl.cmd.forwardmove`, `sidemove`).
    pub moves: Vec2,
    /// Degrees to add to the view: pitch (down positive, as Quake's) and
    /// yaw (left positive).
    pub turn: Vec2,
    /// `*menu` was touched: open the menu.
    pub menu: bool,
    /// The icons, in console units.
    pub pics: Vec<Pic>,
}

/// The touch controls' state.
#[derive(Debug, Clone)]
pub struct Touch {
    fingers: Vec<Finger>,
    /// Whether each area was touched last frame.
    held: Vec<bool>,
    /// `vid_touchscreen_active` (1): the controls on; off, only the
    /// button that turns them back on shows.
    pub active: bool,
}

impl Default for Touch {
    fn default() -> Self {
        Touch { fingers: Vec::new(), held: Vec::new(), active: true }
    }
}

impl Touch {
    /// A finger `id` went down at `pos` (fractions of the window).
    pub fn down(&mut self, id: u64, pos: Vec2) {
        self.fingers.retain(|f| f.id != id);
        // `MAXFINGERS` 11, one the mouse's.
        if self.fingers.len() < 10 {
            self.fingers.push(Finger { id, pos, start: pos, area: None });
        }
    }

    /// Finger `id` moved to `pos`.
    pub fn moved(&mut self, id: u64, pos: Vec2) {
        if let Some(f) = self.fingers.iter_mut().find(|f| f.id == id) {
            f.pos = pos;
        }
    }

    /// Finger `id` lifted (or the touch was cancelled).
    pub fn up(&mut self, id: u64) {
        self.fingers.retain(|f| f.id != id);
    }

    /// Every finger lifted: the game lost the input. The held areas let
    /// go at the next frame.
    pub fn clear(&mut self) {
        self.fingers.clear();
    }

    /// `VID_TouchscreenInMove`: the frame's moves, turns, commands and
    /// icons for `areas` on a console `console` units wide and high.
    pub fn frame(&mut self, areas: &[Area], s: &Settings, console: Vec2) -> Frame {
        let mut out = Frame::default();
        self.held.resize(areas.len(), false);
        let mut toggle = false;
        for (id, a) in areas.iter().enumerate() {
            let (mut x, mut y, mut w, mut h, mut corner) = (a.x, a.y, a.width, a.height, a.corner);
            // The scale and the mirror apply to the game's areas only.
            if a.mode == MODE_GAME {
                if s.scale > 0.0 && s.scale != 1.0 {
                    let k = s.scale.clamp(0.1, 10.0);
                    (x, y, w, h) = (x * k, y * k, w * k, h * k);
                }
                if s.mirror {
                    if corner & 1 != 0 {
                        x = -x - w;
                        corner &= !1;
                    } else if corner & 4 == 0 {
                        x = -x - w;
                        corner |= 1;
                    }
                }
            }
            // Off: only the areas for that; on: all but those.
            let shown = (a.mode & MODE_OFF != 0) != self.active && a.mode & MODE_GAME != 0;
            let mut touched = None;
            if shown {
                if corner & 1 != 0 {
                    x += console.x;
                }
                if corner & 2 != 0 {
                    y += console.y;
                }
                if corner & 4 != 0 {
                    x += console.x * 0.5;
                }
                if corner & 8 != 0 {
                    y += console.y * 0.5;
                }
                if corner & 16 != 0 {
                    let k = console / Vec2::new(640.0, 480.0);
                    (x, y, w, h) = (x * k.x, y * k.y, w * k.x, h * k.y);
                }
                let (min, size) = (Vec2::new(x, y) / console, Vec2::new(w, h) / console);
                touched = self.fingers.iter().position(|f| {
                    let inside = f.start.cmpge(min).all() && f.start.cmplt(min + size).all();
                    (inside && f.area.is_none()) || f.area == Some(id)
                });
                if let Some(i) = touched {
                    self.fingers[i].area = Some(id);
                }
                // `0.5 + 0.5 * active`, drawn under the areas before it.
                let alpha = s.overlay_alpha * if touched.is_some() { 1.0 } else { 0.5 };
                out.pics.push(Pic { name: a.image.clone(), pos: Vec2::new(x, y), size: Vec2::new(w, h), color: Vec3::ONE, alpha, additive: false, region: Region::Whole });
            }
            let button = touched.is_some();
            let was = self.held[id];
            // `(x - start_x) * 32`, in screen fractions.
            let rel = touched.map_or(Vec2::ZERO, |i| (self.fingers[i].pos - self.fingers[i].start) * 32.0);
            for part in a.command.split(',').filter(|p| !p.is_empty()) {
                match part {
                    "*move" => {
                        if button {
                            out.moves += Vec2::new(-rel.y * s.forward_speed, rel.x * s.side_speed);
                        }
                    }
                    "*aim" => {
                        if let Some(i) = touched {
                            out.turn += Vec2::new(rel.y * s.pitch_speed, -rel.x * s.yaw_speed) * s.sensitivity;
                            self.fingers[i].start = self.fingers[i].pos;
                        }
                    }
                    "*menu" => out.menu |= button && !was,
                    "*touchtoggle" => toggle |= !button && was,
                    _ if UNSUPPORTED.contains(&part) => {}
                    _ if button != was => {
                        if part.starts_with('+') {
                            out.commands.push((part.to_string(), button));
                        } else if button {
                            out.commands.push((part.to_string(), true));
                        }
                    }
                    _ => {}
                }
            }
            self.held[id] = button;
        }
        if toggle {
            self.active = !self.active;
        }
        // The first areas on top.
        out.pics.reverse();
        out
    }

    /// Let go of every held area (the game lost the input): the `-`
    /// commands of the `+` ones held.
    pub fn release(&mut self, areas: &[Area]) -> Vec<(String, bool)> {
        self.clear();
        let mut out = Vec::new();
        for (a, held) in areas.iter().zip(self.held.iter_mut()) {
            if std::mem::take(held) {
                out.extend(a.command.split(',').filter(|p| p.starts_with('+') && !UNSUPPORTED.contains(p)).map(|p| (p.to_string(), false)));
            }
        }
        out
    }

    /// The icons' names of `areas`, for loading.
    pub fn pictures(areas: &[Area]) -> Vec<String> {
        let mut names: Vec<String> = areas.iter().map(|a| a.image.clone()).collect();
        names.sort();
        names.dedup();
        names
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYOUT: &str = "// <mode> <corner> ...
7 0 64 0 64 64 gfx/touch_esc.tga *menu
39 0 136 0 48 48 gfx/touch_off.tga *touchtoggle
7 0 136 0 48 48 gfx/touch_on.tga *touchtoggle
7 0 192 0 48 48 gfx/touch_microphone.tga +snd_voip_talk
2 0 248 0 48 48 gfx/touch_settings.tga *toucheditortoggle
5 2 32 -32 32 32 gfx/touch_keyboard.tga *keyboard
2 2 192 -224 96 96 gfx/touch_jumpbutton.tga +jump,*move
2 2 0 -224 192 192 gfx/touch_movebutton.tga *move
2 3 -192 -224 192 192 gfx/touch_aimbutton.tga *aim
2 3 -288 -224 96 96 gfx/touch_switchbutton.tga weapnext,*aim
4 0 248 0 48 48 gfx/dptouch_mirror.tga *menumirrortoggle
";
    const CONSOLE: Vec2 = Vec2::new(800.0, 600.0);

    /// A point in console units as a window fraction.
    fn at(x: f32, y: f32) -> Vec2 {
        Vec2::new(x, y) / CONSOLE
    }

    #[test]
    fn the_layout_keeps_what_the_game_runs() {
        let areas = layout(LAYOUT, None);
        let commands: Vec<&str> = areas.iter().map(|a| a.command.as_str()).collect();
        assert_eq!(commands, ["*menu", "*touchtoggle", "*touchtoggle", "+jump,*move", "*move", "*aim", "weapnext,*aim"]);
        assert_eq!(areas[0].image, "gfx/touch_esc");
        // The custom file moves the move pad.
        let custom = layout(LAYOUT, Some("2 2 10 -300 192 192 gfx/touch_movebutton.tga *move\n"));
        assert_eq!((custom[4].x, custom[4].y), (10.0, -300.0));
    }

    #[test]
    fn the_move_pad_walks_by_the_distance_and_the_aim_by_the_motion() {
        let areas = layout(LAYOUT, None);
        let s = Settings::default();
        let mut t = Touch::default();
        // The move pad: bottom left, 0..192 by 376..568.
        t.down(1, at(96.0, 470.0));
        t.moved(1, at(96.0, 470.0) - Vec2::new(0.0, 1.0 / 64.0));
        // The aim pad: bottom right, 608..800.
        t.down(2, at(700.0, 470.0));
        t.moved(2, at(700.0, 470.0) + Vec2::new(0.01, 0.0));
        let f = t.frame(&areas, &s, CONSOLE);
        // Half of a thirty-second up: half the forward speed.
        assert!((f.moves - Vec2::new(200.0, 0.0)).length() < 1e-3, "{:?}", f.moves);
        // 0.32 * 140 * 0.25 degrees to the right.
        assert!((f.turn - Vec2::new(0.0, -11.2)).length() < 1e-3, "{:?}", f.turn);
        // The aim counts each motion once; the walk holds.
        let f = t.frame(&areas, &s, CONSOLE);
        assert_eq!(f.turn, Vec2::ZERO);
        assert!((f.moves.x - 200.0).abs() < 1e-3);
        // A finger keeps its area wherever it goes.
        t.moved(1, at(400.0, 100.0));
        assert!(t.frame(&areas, &s, CONSOLE).moves.length() > 0.0);
    }

    #[test]
    fn buttons_hold_and_press_once() {
        let areas = layout(LAYOUT, None);
        let s = Settings::default();
        let mut t = Touch::default();
        // The jump button: 192..288 by 376..472.
        t.down(1, at(240.0, 420.0));
        assert_eq!(t.frame(&areas, &s, CONSOLE).commands, [("+jump".to_string(), true)]);
        assert!(t.frame(&areas, &s, CONSOLE).commands.is_empty());
        t.up(1);
        assert_eq!(t.frame(&areas, &s, CONSOLE).commands, [("+jump".to_string(), false)]);
        // The switch button, mirrored to the left: -288 from the right is
        // 192 from the left, by 376..472.
        let mirrored = Settings { mirror: true, ..s };
        t.down(2, at(240.0, 420.0));
        let f = t.frame(&areas, &mirrored, CONSOLE);
        assert_eq!(f.commands, [("weapnext".to_string(), true)]);
        assert!(t.release(&areas).is_empty());
    }

    #[test]
    fn the_toggle_hides_the_controls_and_the_menu_button_opens_the_menu() {
        let areas = layout(LAYOUT, None);
        let s = Settings::default();
        let mut t = Touch::default();
        let names = |f: &Frame| f.pics.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        assert!(names(&t.frame(&areas, &s, CONSOLE)).contains(&"gfx/touch_movebutton".to_string()));
        // `touch_on` at 136..184 by 0..48: lifted, it turns them off.
        t.down(1, at(150.0, 20.0));
        t.frame(&areas, &s, CONSOLE);
        t.up(1);
        t.frame(&areas, &s, CONSOLE);
        assert!(!t.active);
        assert_eq!(names(&t.frame(&areas, &s, CONSOLE)), ["gfx/touch_off"]);
        t.down(2, at(80.0, 20.0));
        assert!(!t.frame(&areas, &s, CONSOLE).menu, "the menu button hides with the rest");
        t.active = true;
        t.up(2);
        t.down(3, at(80.0, 20.0));
        assert!(t.frame(&areas, &s, CONSOLE).menu);
        assert!(!t.frame(&areas, &s, CONSOLE).menu);
    }

    #[test]
    fn the_scale_grows_the_game_areas() {
        let areas = layout(LAYOUT, None);
        let mut t = Touch::default();
        let f = t.frame(&areas, &Settings { scale: 0.5, ..Settings::default() }, CONSOLE);
        let pad = f.pics.iter().find(|p| p.name == "gfx/touch_movebutton").unwrap();
        assert_eq!((pad.pos, pad.size), (Vec2::new(0.0, 488.0), Vec2::splat(96.0)));
        // The menu button (mode 7) keeps its size.
        let esc = f.pics.iter().find(|p| p.name == "gfx/touch_esc").unwrap();
        assert_eq!(esc.size, Vec2::splat(64.0));
    }
}
