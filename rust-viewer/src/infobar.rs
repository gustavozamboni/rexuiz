//! The game's Interface indicators:
//!
//! - DarkPlaces' info lines (`Sbar_ShowFPS`, sbar.c), bottom right, 12 by
//!   12 characters on a half-black strip each, from the bottom of the
//!   screen up: `showfps` ("%4i fps", once a second; in red "%4i spf"
//!   below 1 fps; 2: "%7.3f mspf"), `showtime` (`showtime_format`,
//!   "%H:%M:%S") and `showdate` (`showdate_format`, "%Y-%m-%d"), local
//!   time.
//! - Rexuiz's speedometer (`sbar_speed_draw`): the horizontal speed
//!   (`cl_showspeed_z 1`: the whole speed) in `cl_showspeed_unit`, 30
//!   units big, centred at `cl_showspeed_position` (0.7) of the height.
//! - Its accelerometer (`sbar_acceleration_draw`): a bar from the centre,
//!   `atan(acceleration × 0.0004 × scale) / π × 400` wide, light green speeding
//!   up and red slowing down.
//! - Its pressed keys (`sbar_pressedkeys_draw`, `STAT_PRESSED_KEYS`): the
//!   movement keys, jump, crouch and both attacks of the player you watch
//!   (`cl_showpressedkeys 1`) or yours too (2), at
//!   `cl_showpressedkeys_position` (0.5 0.8).

use glam::{Vec2, Vec3};

use crate::hud::{CONSOLE_HEIGHT, FILL, FONT, Pic, Region};

/// `STAT_PRESSED_KEYS` (`client-server/stat.qh`).
pub const PRESSED_KEYS: usize = 42;

/// `KEY_*` of `client-server/key.qh`.
pub const KEY_FORWARD: i32 = 1;
pub const KEY_BACKWARD: i32 = 2;
pub const KEY_LEFT: i32 = 4;
pub const KEY_RIGHT: i32 = 8;
pub const KEY_JUMP: i32 = 16;
pub const KEY_CROUCH: i32 = 32;
pub const KEY_ATTACK: i32 = 64;
pub const KEY_ATTACK2: i32 = 128;

const GRADIENT: &str = "gfx/hud/accelerometer_gradient";

/// The pictures the indicators draw, to load with the HUD's.
pub fn pictures() -> Vec<String> {
    let mut names = vec![GRADIENT.to_string(), "gfx/hud/keys/key_bg".to_string()];
    for key in ["crouch", "forward", "jump", "left", "backward", "right"] {
        names.push(format!("gfx/hud/keys/key_{key}"));
        names.push(format!("gfx/hud/keys/key_{key}_inv"));
    }
    names
}

/// `Sbar_ShowFPS_Update`: the frame rate measured over each second.
#[derive(Debug, Default)]
pub struct FpsCounter {
    count: u32,
    last: f64,
    next: f64,
    rate: f32,
}

impl FpsCounter {
    /// Count a frame drawn at `now` seconds.
    pub fn frame(&mut self, now: f64) {
        if now >= self.next {
            if now > self.last {
                self.rate = (f64::from(self.count) / (now - self.last)) as f32;
            }
            if self.next < now - 1.5 {
                self.next = now;
            }
            self.last = now;
            self.next += 1.0;
            self.count = 0;
        }
        self.count += 1;
    }

    /// The `showfps` line and whether it shows in red (below 1 fps).
    pub fn text(&self, mode: i32) -> (String, bool) {
        let rate = self.rate.max(1e-6);
        let red = rate < 1.0;
        let text = if mode == 2 {
            format!("{:7.3} mspf", 1000.0 / rate)
        } else if red {
            format!("{:4} spf", (1.0 / rate + 0.5) as i32)
        } else {
            format!("{:4} fps", (rate + 0.5) as i32)
        };
        (text, red)
    }
}

/// The local time in a `strftime` `format` (`Sys_TimeString`); an
/// invalid format shows as it is.
pub fn local_time(format: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    if write!(out, "{}", chrono::Local::now().format(format)).is_err() {
        return format.to_string();
    }
    out
}

/// `text`'s width in the console font at `size` (square characters).
pub fn text_width(text: &str, size: f32) -> f32 {
    text.len() as f32 * size
}

/// `text` in the console font, `size` units a character, from `pos`.
pub fn glyphs(pics: &mut Vec<Pic>, pos: Vec2, text: &str, size: f32, color: Vec3, alpha: f32) {
    for (i, ch) in text.bytes().enumerate() {
        let at = pos + Vec2::new(size * i as f32, 0.0);
        pics.push(Pic { name: FONT.into(), pos: at, size: Vec2::splat(size), color, alpha, additive: false, region: Region::Glyph { ch, width: 1.0 } });
    }
}

fn pic(name: &str, pos: Vec2, size: Vec2, color: Vec3, alpha: f32) -> Pic {
    Pic { name: name.into(), pos, size, color, alpha, additive: false, region: Region::Whole }
}

/// The info `lines` (text, red) bottom right of a console `width` units
/// wide, the first highest.
pub fn info_lines(lines: &[(String, bool)], width: f32) -> Vec<Pic> {
    let mut pics = Vec::new();
    let mut y = CONSOLE_HEIGHT - lines.len() as f32 * 12.0;
    for (text, red) in lines {
        let x = width - text.len() as f32 * 12.0;
        pics.push(pic(FILL, Vec2::new(x, y), Vec2::new(width - x, 12.0), Vec3::ZERO, 0.5));
        glyphs(&mut pics, Vec2::new(x, y), text, 12.0, if *red { Vec3::X } else { Vec3::ONE }, 1.0);
        y += 12.0;
    }
    pics
}

/// `sbar_speed_draw`'s text for a speed in units a second, in
/// `cl_showspeed_unit` `unit` (0 bare units, 1 qu/s, 2 m/s, 3 km/h, 4 mph,
/// 5 knots; a unit being 1 inch).
pub fn speed_text(speed: f32, unit: i32) -> String {
    let (suffix, factor) = match unit {
        1 => (" qu/s", 1.0),
        2 => (" m/s", 0.0254),
        3 => (" km/h", 0.0254 * 3.6),
        4 => (" mph", 0.0254 * 3.6 * 0.621_371_2),
        5 => (" knots", 0.0254 * 1.943_844_5),
        _ => ("", 1.0),
    };
    format!("{}{suffix}", (speed * factor + 0.5).floor() as i64)
}

/// The speedometer: `text` centred, `size` units big, its top at
/// `position` of the free height, on a console `width` wide.
pub fn speedometer(text: &str, size: f32, position: f32, width: f32) -> Vec<Pic> {
    let mut pics = Vec::new();
    let y = (CONSOLE_HEIGHT - size) * position;
    let x = (width - text.len() as f32 * size) * 0.5;
    glyphs(&mut pics, Vec2::new(x, y), text, size, Vec3::ONE, 1.0);
    pics
}

/// The accelerometer's bar for `acceleration` units/s², `scale`
/// (`cl_showacceleration_scale` 5), `size` high (40), `alpha` (0.5), its
/// middle at `position` (0.6) of the height; nothing at 0.
/// `custom` is `cl_showacceleration_color` when
/// `cl_showacceleration_color_custom` is on.
pub fn accelerometer(acceleration: f32, scale: f32, size: f32, alpha: f32, position: f32, width: f32, custom: Option<Vec3>) -> Option<Pic> {
    if acceleration == 0.0 || !acceleration.is_finite() {
        return None;
    }
    let bar = (acceleration * 0.0004 * scale).atan() / std::f32::consts::PI * 400.0;
    let top = Vec2::new(width / 2.0, position * CONSOLE_HEIGHT - size / 2.0);
    // Rexuiz 2026-12: a light red or green, drawn twice over itself
    // (the alpha of two layers, 1 - (1 - a)²).
    let color = custom.unwrap_or(if acceleration < 0.0 { Vec3::new(1.0, 0.25, 0.25) } else { Vec3::new(0.25, 1.0, 0.25) });
    let alpha = 1.0 - (1.0 - alpha) * (1.0 - alpha);
    Some(if acceleration > 0.0 {
        pic(GRADIENT, top, Vec2::new(bar, size), color, alpha)
    } else {
        pic(GRADIENT, top + Vec2::new(bar, 0.0), Vec2::new(-bar, size), color, alpha)
    })
}

/// The pressed keys `keys` (`KEY_*` bits) at `position` (0 to 1 each way)
/// of a console `width` wide.
pub fn pressed_keys(keys: i32, position: Vec2, width: f32) -> Vec<Pic> {
    let bg = Vec2::new(126.0, 75.0);
    let pos = Vec2::new((width - bg.x) * position.x, (CONSOLE_HEIGHT - bg.y) * position.y);
    let mut pics = vec![pic("gfx/hud/keys/key_bg", pos, bg, Vec3::ONE, 0.1)];
    for (bit, name, at, size) in [
        (KEY_CROUCH, "crouch", Vec2::new(98.5, 15.0), 24.0),
        (KEY_FORWARD, "forward", Vec2::new(47.0, 4.5), 32.0),
        (KEY_JUMP, "jump", Vec2::new(3.5, 15.0), 24.0),
        (KEY_LEFT, "left", Vec2::new(14.0, 38.0), 32.0),
        (KEY_BACKWARD, "backward", Vec2::new(47.0, 38.0), 32.0),
        (KEY_RIGHT, "right", Vec2::new(80.0, 38.0), 32.0),
    ] {
        let name = if keys & bit != 0 { format!("gfx/hud/keys/key_{name}_inv") } else { format!("gfx/hud/keys/key_{name}") };
        pics.push(pic(&name, pos + at, Vec2::splat(size), Vec3::ONE, 1.0));
    }
    for (bit, text, x) in [(KEY_ATTACK, "M1", 20.0), (KEY_ATTACK2, "M2", 88.0)] {
        let color = if keys & bit != 0 { Vec3::ONE } else { Vec3::splat(0.1) };
        glyphs(&mut pics, pos + Vec2::new(x, 0.0), text, 12.0, color, 1.0);
    }
    pics
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_rate_counts_each_second() {
        let mut f = FpsCounter::default();
        for i in 0..=250 {
            f.frame(f64::from(i) / 125.0);
        }
        assert_eq!(f.text(1).0, " 125 fps");
        assert_eq!(f.text(2).0, "  8.000 mspf");
        let slow = FpsCounter { rate: 0.5, ..FpsCounter::default() };
        assert_eq!(slow.text(1), ("   2 spf".to_string(), true));
    }

    #[test]
    fn speeds_convert_to_the_units() {
        assert_eq!(speed_text(400.0, 0), "400");
        assert_eq!(speed_text(400.0, 1), "400 qu/s");
        assert_eq!(speed_text(400.0, 2), "10 m/s");
        assert_eq!(speed_text(400.0, 3), "37 km/h");
        assert_eq!(speed_text(400.0, 4), "23 mph");
        assert_eq!(speed_text(400.0, 5), "20 knots");
    }

    #[test]
    fn the_accelerometer_grows_both_ways() {
        let up = accelerometer(1000.0, 5.0, 40.0, 0.5, 0.6, 640.0, None).unwrap();
        // atan(2) / π × 400 ≈ 141 units right of the centre, green.
        assert!((up.size.x - 2.0f32.atan() / std::f32::consts::PI * 400.0).abs() < 1e-3);
        assert_eq!(up.pos.x, 320.0);
        assert!(up.color.y > up.color.x);
        let down = accelerometer(-1000.0, 5.0, 40.0, 0.5, 0.6, 640.0, None).unwrap();
        assert!((down.pos.x + down.size.x - 320.0).abs() < 1e-3 && down.color.x > down.color.y);
        assert!(accelerometer(0.0, 5.0, 40.0, 0.5, 0.6, 640.0, None).is_none());
        // Two layers of 0.5.
        assert_eq!((up.color, up.alpha), (Vec3::new(0.25, 1.0, 0.25), 0.75));
        let red = Vec3::new(1.0, 0.0, 0.0);
        assert_eq!(accelerometer(1000.0, 5.0, 40.0, 0.5, 0.6, 640.0, Some(red)).unwrap().color, red);
    }

    #[test]
    fn pressed_keys_use_the_inverted_pictures() {
        let pics = pressed_keys(KEY_FORWARD | KEY_ATTACK, Vec2::new(0.5, 0.8), 640.0);
        assert!(pics.iter().any(|p| p.name == "gfx/hud/keys/key_forward_inv"));
        assert!(pics.iter().any(|p| p.name == "gfx/hud/keys/key_left"));
        assert_eq!(pics[0].pos, Vec2::new(257.0, 420.0));
    }
}
