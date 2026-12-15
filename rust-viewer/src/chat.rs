//! The server's console text on screen, as DarkPlaces' console shows it
//! (`console.c`): chat lines in the chat area, the rest as notify lines.
//!
//! `Con_PrintToHistory`: text comes in pieces, a line ending with its
//! new line. A line beginning with byte 1 is chat with a sound
//! (`misc/talk.wav`, or `misc/talk2.wav` when byte 1 is followed by `\r`,
//! Nexuiz's team chat); byte 3, chat without a sound; byte 2, a
//! notify line in yellow. Chat lines show for `con_chattime` (30 s), the
//! last `con_chat` of them (Rexuiz's `defaultNexuiz.cfg`: 5); the other
//! lines for `con_notifytime` (3 s), the last `con_notify` (4).
//!
//! Colour codes (`^0` to `^9`, `^xRGB`, `^^` for `^`) colour the text
//! that follows ([`spans`]).

use std::collections::VecDeque;

/// `con_chat` (Rexuiz) and `con_chattime`, `con_notify`, `con_notifytime`
/// (DarkPlaces' defaults).
pub const CHAT_LINES: usize = 5;
pub const CHAT_TIME: f32 = 30.0;
pub const NOTIFY_LINES: usize = 4;
pub const NOTIFY_TIME: f32 = 3.0;
/// Lines kept, the history (`CON_TEXTSIZE` holds many more).
const KEPT: usize = 64;

/// One line, without its marker byte.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub text: String,
    /// Seconds on the caller's clock when it came.
    pub at: f32,
    pub chat: bool,
}

/// What a finished line asks to play.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sound {
    Talk,
    /// `talk2.wav`, Nexuiz's sound of team chat.
    Talk2,
}

impl Sound {
    pub fn path(self) -> &'static str {
        match self {
            Sound::Talk => "misc/talk.wav",
            Sound::Talk2 => "misc/talk2.wav",
        }
    }
}

/// The lines received, newest last.
#[derive(Debug, Default)]
pub struct Chat {
    lines: VecDeque<Line>,
    /// The line being received, until its new line.
    partial: String,
}

impl Chat {
    /// Take `text` printed at `now`; returns the sounds its finished chat
    /// lines play.
    pub fn print(&mut self, text: &str, now: f32) -> Vec<Sound> {
        let mut sounds = Vec::new();
        for c in text.chars() {
            if c != '\n' {
                self.partial.push(c);
                continue;
            }
            let line = std::mem::take(&mut self.partial);
            let mut chars = line.chars();
            let (chat, rest) = match chars.next() {
                Some('\u{1}') => {
                    let rest: String = chars.collect();
                    sounds.push(if rest.starts_with('\r') { Sound::Talk2 } else { Sound::Talk });
                    (true, rest)
                }
                Some('\u{3}') => (true, chars.collect()),
                // Yellow (`^3`), as the engine colours a marked line.
                Some('\u{2}') => (false, format!("^3{}", chars.collect::<String>())),
                _ => (false, line.clone()),
            };
            let text: String = rest.chars().filter(|c| !c.is_control()).collect();
            if text.trim().is_empty() {
                continue;
            }
            self.lines.push_back(Line { text, at: now, chat });
            while self.lines.len() > KEPT {
                self.lines.pop_front();
            }
        }
        sounds
    }

    /// The chat lines to show at `now`, oldest first.
    pub fn chat_lines(&self, now: f32) -> Vec<&Line> {
        self.recent(true, CHAT_LINES, CHAT_TIME, now)
    }

    /// The notify lines to show at `now`, oldest first.
    pub fn notify_lines(&self, now: f32) -> Vec<&Line> {
        self.recent(false, NOTIFY_LINES, NOTIFY_TIME, now)
    }

    fn recent(&self, chat: bool, count: usize, time: f32, now: f32) -> Vec<&Line> {
        let mut out: Vec<&Line> = self.lines.iter().rev().filter(|l| l.chat == chat && now - l.at < time).take(count).collect();
        out.reverse();
        out
    }
}

/// DarkPlaces' `string_colors`: `^0` to `^9`, RGB 0 to 255 (`^8` is
/// white at half alpha in the engine; drawn grey here).
const COLOURS: [[u8; 3]; 10] = [
    [0, 0, 0],
    [255, 0, 0],
    [0, 255, 0],
    [255, 255, 0],
    [0, 0, 255],
    [0, 255, 255],
    [255, 0, 255],
    [255, 255, 255],
    [128, 128, 128],
    [128, 128, 128],
];

/// `text` cut where its colour codes change the colour, each piece with
/// its colour; the codes themselves left out. Text before any code is
/// white (`STRING_COLOR_DEFAULT`, 7).
pub fn spans(text: &str) -> Vec<(String, [u8; 3])> {
    let mut out: Vec<(String, [u8; 3])> = Vec::new();
    let mut colour = COLOURS[7];
    let mut piece = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let flush = |piece: &mut String, colour: [u8; 3], out: &mut Vec<(String, [u8; 3])>| {
        if !piece.is_empty() {
            out.push((std::mem::take(piece), colour));
        }
    };
    while i < chars.len() {
        if chars[i] == '^' && i + 1 < chars.len() {
            let next = chars[i + 1];
            if let Some(d) = next.to_digit(10) {
                flush(&mut piece, colour, &mut out);
                colour = COLOURS[d as usize];
                i += 2;
                continue;
            }
            if next == '^' {
                piece.push('^');
                i += 2;
                continue;
            }
            if next == 'x' && i + 4 < chars.len() {
                let hex: Option<Vec<u8>> = chars[i + 2..i + 5].iter().map(|c| c.to_digit(16).map(|v| (v * 17) as u8)).collect();
                if let Some(rgb) = hex {
                    flush(&mut piece, colour, &mut out);
                    colour = [rgb[0], rgb[1], rgb[2]];
                    i += 5;
                    continue;
                }
            }
        }
        piece.push(chars[i]);
        i += 1;
    }
    flush(&mut piece, colour, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_and_notify_lines_split_and_fade() {
        let mut c = Chat::default();
        // A chat line in two pieces, with its sound when it ends.
        assert!(c.print("\u{1}^3Gus^7: hel", 0.0).is_empty());
        assert_eq!(c.print("lo\n", 0.5), [Sound::Talk]);
        assert_eq!(c.print("\u{1}\r(team) x\n\u{3}quiet\nGus picked up the Nex\n", 1.0), [Sound::Talk2]);
        let chat: Vec<&str> = c.chat_lines(2.0).iter().map(|l| l.text.as_str()).collect();
        assert_eq!(chat, ["^3Gus^7: hello", "(team) x", "quiet"]);
        assert_eq!(c.notify_lines(2.0).len(), 1);
        // Notify lines go after 3 s, chat lines after 30 s.
        assert!(c.notify_lines(4.5).is_empty());
        assert_eq!(c.chat_lines(30.7).len(), 2);
        // At most 5 chat lines show.
        for n in 0..8 {
            c.print(&format!("\u{1}line {n}\n"), 40.0);
        }
        let shown: Vec<&str> = c.chat_lines(41.0).iter().map(|l| l.text.as_str()).collect();
        assert_eq!(shown, ["line 3", "line 4", "line 5", "line 6", "line 7"]);
    }

    #[test]
    fn colour_codes_colour_what_follows() {
        assert_eq!(spans("a^1b^^c^xF80d"), [("a".to_string(), [255, 255, 255]), ("b^c".to_string(), [255, 0, 0]), ("d".to_string(), [255, 136, 0])]);
        assert_eq!(spans("^"), [("^".to_string(), [255, 255, 255])]);
    }
}
