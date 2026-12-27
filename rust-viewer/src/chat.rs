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
    /// Every finished line, until the console takes them ([`Chat::take_log`]).
    log: Vec<String>,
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
            self.log.push(text.clone());
            self.lines.push_back(Line { text, at: now, chat });
            while self.lines.len() > KEPT {
                self.lines.pop_front();
            }
        }
        sounds
    }

    /// The lines finished since the last call, for the console.
    pub fn take_log(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }

    /// The chat lines to show at `now`, oldest first: the last `count`
    /// (`con_chat`) younger than `time` seconds (`con_chattime`).
    pub fn chat_lines(&self, now: f32, (count, time): (usize, f32)) -> Vec<&Line> {
        self.recent(true, count, time, now)
    }

    /// The notify lines to show at `now`, oldest first: the last `count`
    /// (`con_notify`) younger than `time` seconds (`con_notifytime`).
    pub fn notify_lines(&self, now: f32, (count, time): (usize, f32)) -> Vec<&Line> {
        self.recent(false, count, time, now)
    }

    fn recent(&self, chat: bool, count: usize, time: f32, now: f32) -> Vec<&Line> {
        let mut out: Vec<&Line> = self.lines.iter().rev().filter(|l| l.chat == chat && now - l.at < time).take(count).collect();
        out.reverse();
        out
    }
}

/// `scr_centertime`: how long a centred message shows, in seconds
/// (DarkPlaces' default), then it fades over a quarter of a second.
pub const CENTER_TIME: f32 = 2.0;

/// `PRINT_CENTER_MAX_LINES`.
const CENTER_LINES: usize = 16;

/// The centred messages (`print_center.qc`, its plain path): the lines
/// shown, and until when.
#[derive(Debug, Default)]
pub struct Center {
    lines: Vec<String>,
    expire: f32,
    last: f32,
}

impl Center {
    /// Show `message` at `now`. Leading and trailing new lines go; a
    /// message whose every line already shows only keeps them longer
    /// (the idle countdown repeats); one within half a second of the last
    /// adds its lines under it, another replaces them. 16 lines at most
    /// (Rexuiz 2026-12): the oldest go from the top.
    pub fn show(&mut self, message: &str, now: f32) {
        let message = message.trim_matches('\n');
        if message.is_empty() {
            self.expire = self.expire.min(now);
            return;
        }
        if !self.lines.is_empty() && self.last + 0.5 <= now {
            self.lines.clear();
        }
        let new: Vec<&str> = message.split('\n').take(CENTER_LINES).collect();
        if new.len() <= self.lines.len() && new.iter().all(|l| self.lines.iter().any(|s| s == l)) {
            self.expire = now + CENTER_TIME;
            return;
        }
        self.lines.extend(new.into_iter().map(String::from));
        let over = self.lines.len().saturating_sub(CENTER_LINES);
        self.lines.drain(..over);
        self.expire = now + CENTER_TIME;
        self.last = now;
    }

    /// `print_center_replace`: show `new` at `now`, in place of a line
    /// `old` when one shows; a line `new` already showing only stays
    /// longer. The low and no ammunition warnings swap this way.
    pub fn replace(&mut self, new: &str, old: &str, now: f32) {
        if self.lines.iter().any(|l| l == new) {
            self.expire = now + CENTER_TIME;
        } else if let Some(line) = self.lines.iter_mut().find(|l| *l == old) {
            *line = new.to_string();
            self.expire = now + CENTER_TIME;
        } else {
            self.show(new, now);
        }
    }

    /// The lines to show at `now` and their opacity, 0 to 1.
    pub fn shown(&self, now: f32) -> (&[String], f32) {
        let alpha = (1.0 - 4.0 * (now - self.expire)).clamp(0.0, 1.0);
        if alpha <= 0.0 { (&[], 0.0) } else { (&self.lines, alpha) }
    }
}

/// `print_text_prepare_long`: `{1}` to `{6}` and `{$1}` to `{$6}` become
/// the arguments, `{}` a `{`, and another `{NAME}` the keys bound to
/// command NAME (`input_command_key`, as `key(NAME)` gives them, NAME
/// itself when none is).
pub fn prepare(text: &str, args: &[String], key: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}').map(|c| open + c) else { break };
        out.push_str(&rest[..open]);
        let inner = &rest[open + 1..close];
        let arg = |n: &str| n.parse::<usize>().ok().filter(|n| (1..=6).contains(n)).map(|n| args.get(n - 1).cloned().unwrap_or_default());
        let replaced = if inner.is_empty() {
            "{".to_string()
        } else if inner.len() == 1 && let Some(a) = arg(inner) {
            a
        } else if inner.len() == 2 && inner.starts_with('$') && let Some(a) = arg(&inner[1..]) {
            a
        } else {
            key(inner).unwrap_or_else(|| inner.to_string())
        };
        out.push_str(&replaced);
        rest = &rest[close + 1..];
    }
    out.push_str(rest);
    out
}

/// `input_command_key`: how `{NAME}` shows in a message for the keys
/// bound to command NAME, by `sbar_showbinds` (`mode`): 0 the command
/// name (`None`), 1 the first key (the game's `sbar_showbinds_limit 2`
/// test stops after one), else the name and the key in brackets, or
/// "(not bound)". The keys are upper-cased, as the game's HUD shows them.
pub fn command_key(command: &str, keys: &[String], mode: i32) -> Option<String> {
    let key = keys.first().map(|k| k.to_uppercase());
    match (mode, key) {
        (m, _) if m <= 0 => None,
        (1, key) => key,
        (_, Some(key)) => Some(format!("{command} ({key})")),
        (_, None) => Some(format!("{command} (not bound)")),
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
        push_shown(&mut piece, chars[i]);
        i += 1;
    }
    flush(&mut piece, colour, &mut out);
    out
}

/// What the overlays draw for Rexuiz's font symbols (`gfx/conchars`,
/// `gfx/vera-sans`: control codes 0 to 31 and 128 to 159, or U+E000 to
/// U+E0FF with `utf8_enable`), which text fonts do not have: a look-alike
/// character, by glyph. Its coloured letters (U+E0A0 to U+E0FF) are
/// their plain ones. Latin-1 letters stay letters (`é` in a French
/// message), unlike the bitmap fonts' coloured copies.
pub(crate) const SYMBOLS: [&str; 32] = [
    "", "-", "—", "-", "_", "✱", "✝", "·", "🔫", "", " ", "■", "·", "➤", "✱", "✱", //
    "[", "]", "👽", "☺", "☹", "😵", "😕", "😆", "«", "»", "•", "¯", "✱", "━", "━", "━",
];
pub(crate) const SYMBOLS_HIGH: [&str; 32] = [
    "(", "=", ")", "▲", "ǀ", "O", "U", "I", "C", "©", "®", "■", "¿", "▶", "✱", "✱", //
    "[", "]", "👽", "☺", "☹", "😵", "😕", "😆", "«", "»", "✱", "✖", "✱", "━", "━", "━",
];

/// Append `c` to `piece` as the overlays show it (see [`SYMBOLS`]).
pub fn push_shown(piece: &mut String, c: char) {
    let glyph = match u32::from(c) {
        n @ (0..=0x1f | 0x80..=0x9f) if c != '\n' && c != '\t' => n,
        n @ 0xe000..=0xe0ff => n - 0xe000,
        _ => {
            piece.push(c);
            return;
        }
    };
    match glyph {
        0..=0x1f => piece.push_str(SYMBOLS[glyph as usize]),
        0x80..=0x9f => piece.push_str(SYMBOLS_HIGH[glyph as usize - 0x80]),
        // The rest of the sheet is ASCII, plain or coloured.
        _ => piece.push(char::from((glyph & 0x7f) as u8)),
    }
}

/// `text` with Rexuiz's font symbols as the overlays show them.
pub fn shown(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        push_shown(&mut out, c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oldest_centred_lines_make_room() {
        let mut c = Center::default();
        let many: Vec<String> = (0..20).map(|i| i.to_string()).collect();
        c.show(&many.join("\n"), 0.0);
        assert_eq!(c.shown(0.0).0.len(), 16);
        c.show("new", 0.1);
        let (lines, _) = c.shown(0.1);
        assert_eq!((lines.len(), lines[0].as_str(), lines[15].as_str()), (16, "1", "new"));
    }

    #[test]
    fn the_ammo_warnings_replace_each_other() {
        let mut c = Center::default();
        c.show("Kill!", 0.0);
        c.replace("Low ammo", "No ammo", 0.1);
        assert_eq!(c.shown(0.1).0, ["Kill!", "Low ammo"]);
        // Out of ammo takes the low warning's place, not another line.
        c.replace("No ammo", "Low ammo", 1.0);
        assert_eq!(c.shown(1.0).0, ["Kill!", "No ammo"]);
        // Again: it only stays longer.
        c.replace("No ammo", "Low ammo", 2.5);
        assert_eq!(c.shown(4.0).0, ["Kill!", "No ammo"]);
    }

    #[test]
    fn font_symbols_become_look_alikes() {
        let spans = spans("^xFFF\u{4}\u{d0}\u{e012}\u{e0d0}^7é\u{86}");
        let text: String = spans.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(text, "_\u{d0}👽PéU");
        assert_eq!(shown("a\nb"), "a\nb");
    }

    #[test]
    fn chat_and_notify_lines_split_and_fade() {
        let mut c = Chat::default();
        // A chat line in two pieces, with its sound when it ends.
        assert!(c.print("\u{1}^3Gus^7: hel", 0.0).is_empty());
        assert_eq!(c.print("lo\n", 0.5), [Sound::Talk]);
        assert_eq!(c.print("\u{1}\r(team) x\n\u{3}quiet\nGus picked up the Nex\n", 1.0), [Sound::Talk2]);
        let chat: Vec<&str> = c.chat_lines(2.0, (CHAT_LINES, CHAT_TIME)).iter().map(|l| l.text.as_str()).collect();
        assert_eq!(chat, ["^3Gus^7: hello", "(team) x", "quiet"]);
        assert_eq!(c.notify_lines(2.0, (NOTIFY_LINES, NOTIFY_TIME)).len(), 1);
        // Notify lines go after 3 s, chat lines after 30 s.
        assert!(c.notify_lines(4.5, (NOTIFY_LINES, NOTIFY_TIME)).is_empty());
        assert_eq!(c.chat_lines(30.7, (CHAT_LINES, CHAT_TIME)).len(), 2);
        // At most 5 chat lines show.
        for n in 0..8 {
            c.print(&format!("\u{1}line {n}\n"), 40.0);
        }
        let shown: Vec<&str> = c.chat_lines(41.0, (CHAT_LINES, CHAT_TIME)).iter().map(|l| l.text.as_str()).collect();
        assert_eq!(shown, ["line 3", "line 4", "line 5", "line 6", "line 7"]);
    }

    #[test]
    fn centred_messages_repeat_add_and_fade() {
        let mut c = Center::default();
        c.show("^3Stop idling!\n^3Moving to spectators in 5...", 0.0);
        assert_eq!(c.shown(1.0).0.len(), 2);
        // The next second's count replaces it.
        c.show("^3Stop idling!\n^3Moving to spectators in 4...", 1.0);
        assert_eq!(c.shown(1.5).0, ["^3Stop idling!", "^3Moving to spectators in 4..."]);
        // The same again keeps it longer; it fades a quarter second
        // after it ends.
        c.show("\n^3Moving to spectators in 4...\n", 2.5);
        assert_eq!(c.shown(4.5).1, 1.0);
        assert!((c.shown(4.625).1 - 0.5).abs() < 1e-4);
        assert!(c.shown(4.8).0.is_empty());
        // Within half a second, lines add up.
        c.show("a", 10.0);
        c.show("b", 10.2);
        assert_eq!(c.shown(10.3).0, ["a", "b"]);
    }

    #[test]
    fn print_arguments_and_keys_fill_in() {
        let args = vec!["Gus".to_string(), "Bot".to_string()];
        let key = |c: &str| (c == "+jump").then(|| "SPACE".to_string());
        assert_eq!(prepare("{1} fragged {$2}, press {+jump} or {ready} {}x", &args, key), "Gus fragged Bot, press SPACE or ready {x");
        assert_eq!(prepare("in {3}... {", &args, key), "in ... {");
    }

    #[test]
    fn colour_codes_colour_what_follows() {
        assert_eq!(spans("a^1b^^c^xF80d"), [("a".to_string(), [255, 255, 255]), ("b^c".to_string(), [255, 0, 0]), ("d".to_string(), [255, 136, 0])]);
        assert_eq!(spans("^"), [("^".to_string(), [255, 255, 255])]);
    }

    #[test]
    fn binds_show_as_keys_names_or_both() {
        let keys = vec!["mouse2".to_string(), "e".to_string()];
        assert_eq!(command_key("+hook", &keys, 0), None);
        assert_eq!(command_key("+hook", &keys, 1).as_deref(), Some("MOUSE2"));
        assert_eq!(command_key("+hook", &keys, 2).as_deref(), Some("+hook (MOUSE2)"));
        assert_eq!(command_key("+hook", &[], 2).as_deref(), Some("+hook (not bound)"));
        assert_eq!(command_key("+hook", &[], 1), None);
    }
}
