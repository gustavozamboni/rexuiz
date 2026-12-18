//! Saved games (`Host_Savegame_to`, `Host_Loadgame_f`): DarkPlaces'
//! version 5 text format, which Rexuiz's own program reads and writes
//! too.
//!
//! A save holds, one per line: the version, a description, the 16
//! spawn parameters of the first player, the skill, the map, the server
//! time, then the light styles; then the saved globals in a `{ }` block
//! and every entity in one each (an empty block for a free one), and a
//! `/* */` block of DarkPlaces' extras: all light styles and the model
//! and sound precaches. String buffers kept in saves (`sv.buffer`) are
//! neither written nor read: Rexuiz's server code makes none.

use anyhow::{Context, Result, bail};
use rexuiz_assets::text::format_g;

use crate::net::NUM_SPAWN_PARMS;
use crate::progs::Type;
use crate::server::{MapCommand, Server};
use crate::vm::Vm;

/// `SAVEGAME_VERSION`.
pub const VERSION: i32 = 5;
/// `SAVEGAME_COMMENT_LENGTH`: the description's characters.
const COMMENT_LENGTH: usize = 39;
/// `MAX_LIGHTSTYLES`.
const MAX_LIGHTSTYLES: usize = 256;

/// `PRVM_UglyValueString`: a value as a save writes it. Strings get their
/// line breaks, backslashes and quotes escaped; numbers have 9
/// significant digits (`%.9g`), enough to read back the same float.
fn value_text(vm: &Vm, kind: Type, slots: &[i32]) -> String {
    let float = |i: usize| format_g(f64::from(f32::from_bits(slots[i] as u32)), 9);
    match kind {
        Type::String => {
            let mut out = String::new();
            for c in String::from_utf8_lossy(vm.string(slots[0])).chars() {
                match c {
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\\' => out.push_str("\\\\"),
                    '"' => out.push_str("\\\""),
                    c => out.push(c),
                }
            }
            out
        }
        Type::Entity => slots[0].to_string(),
        Type::Function => vm.progs.functions.get(slots[0] as usize).map(|f| String::from_utf8_lossy(vm.progs.string(f.name)).into_owned()).unwrap_or_default(),
        Type::Field => match vm.progs.fields.iter().find(|d| d.ofs as i32 == slots[0]) {
            Some(d) => format!(".{}", String::from_utf8_lossy(vm.progs.string(d.name))),
            None => ".".into(),
        },
        Type::Void => "void".into(),
        Type::Float => float(0),
        Type::Vector => format!("{} {} {}", float(0), float(1), float(2)),
        Type::Pointer | Type::Other(_) => "bad type".into(),
    }
}

/// `Host_Savegame_to`: the text of a save of the running game.
pub fn write(server: &Server) -> String {
    let (vm, e) = (&server.vm, &server.engine);
    let g = e.globals;
    let mut out = format!("{VERSION}\n");
    // "%-21.21s kills:%3i/%3i", blanks and controls as '_'.
    let message: String = e.world.as_ref().map(|_| String::from_utf8_lossy(vm.string(vm.field_int(0, e.fields.message))).chars().take(21).collect()).unwrap_or_default();
    let global = |slot: u32| if slot == u32::MAX { 0 } else { vm.float(slot as usize) as i32 };
    let comment = format!("{message:<21} kills:{:3}/{:3}", global(g.killed_monsters), global(g.total_monsters));
    // Padded to its 39 characters: the engine's buffer is zeroed, and its
    // zeros turn to '_' as well.
    let comment: String = format!("{comment:\0<COMMENT_LENGTH$}").chars().take(COMMENT_LENGTH).map(|c| if c.is_whitespace() || c.is_control() { '_' } else { c }).collect();
    out.push_str(&format!("{comment}\n"));
    for p in e.clients.first().map(|c| c.spawn_parms).unwrap_or_default() {
        out.push_str(&format!("{p:.6}\n"));
    }
    out.push_str(&format!("{}\n", (e.console.cvars.number("skill") + 0.5) as i32));
    out.push_str(&format!("{}\n", e.world.as_ref().map_or("", |w| w.name.as_str())));
    out.push_str(&format!("{:.6}\n", e.time));
    // Quake's 64 light styles, or up to the last one used.
    let styles = (64..MAX_LIGHTSTYLES).filter(|&i| e.light_styles.get(i).is_some_and(|s| !s.is_empty())).map(|i| i + 1).max().unwrap_or(64);
    for i in 0..styles {
        match e.light_styles.get(i).filter(|s| !s.is_empty()) {
            Some(s) => out.push_str(&format!("{}\n", String::from_utf8_lossy(s))),
            None => out.push_str("m\n"),
        }
    }
    // `PRVM_ED_WriteGlobals`: the strings, numbers and entities marked
    // for saving.
    out.push_str("{\n");
    for def in vm.progs.globals.iter().filter(|d| d.saved && matches!(d.kind, Type::String | Type::Float | Type::Entity)) {
        let name = String::from_utf8_lossy(vm.progs.string(def.name));
        out.push_str(&format!("\"{name}\" \"{}\"\n", value_text(vm, def.kind, &[vm.int(def.ofs as usize)])));
    }
    out.push_str("}\n");
    // `PRVM_ED_Write`: each entity's fields that are not zero, but those
    // named `*_?` (a vector's parts, and what mods keep out of saves).
    for n in 0..e.num_edicts {
        out.push_str(&format!("// edict {n}\n{{\n"));
        if !e.is_free(n) {
            for def in vm.progs.fields.iter().skip(1) {
                let name = String::from_utf8_lossy(vm.progs.string(def.name));
                if name.len() > 1 && name.as_bytes()[name.len() - 2] == b'_' {
                    continue;
                }
                let slots: Vec<i32> = (0..def.kind.size()).map(|i| vm.field_int(n, def.ofs + i)).collect();
                if slots.iter().all(|&s| s == 0) {
                    continue;
                }
                out.push_str(&format!("\"{name}\" \"{}\"\n", value_text(vm, def.kind, &slots)));
            }
        }
        out.push_str("}\n");
    }
    out.push_str("/*\n// DarkPlaces extended savegame\n");
    for (i, s) in e.light_styles.iter().enumerate().filter(|(_, s)| !s.is_empty()) {
        out.push_str(&format!("sv.lightstyles {i} {}\n", String::from_utf8_lossy(s)));
    }
    for (i, m) in e.models.iter().enumerate().skip(1).filter(|(_, m)| !m.name.is_empty()) {
        out.push_str(&format!("sv.model_precache {i} {}\n", m.name));
    }
    for (i, s) in e.sounds.iter().enumerate().skip(1).filter(|(_, s)| !s.is_empty()) {
        out.push_str(&format!("sv.sound_precache {i} {s}\n"));
    }
    out.push_str("*/\n");
    out
}

/// `COM_ParseToken_Simple` over a save: the tokens after `at`, blanks
/// and `//` and `/* */` comments skipped; a quoted token keeps its
/// insides, with `\n`, `\t` and `\c` read as escapes when `backslash`.
struct Tokens<'a> {
    text: &'a [u8],
    at: usize,
}

impl<'a> Tokens<'a> {
    fn new(text: &'a str) -> Self {
        Self { text: text.as_bytes(), at: 0 }
    }

    fn peek(&self, i: usize) -> u8 {
        self.text.get(self.at + i).copied().unwrap_or(0)
    }

    /// The next token, `None` at the end.
    fn next(&mut self, backslash: bool) -> Option<String> {
        loop {
            while self.at < self.text.len() && self.peek(0) <= b' ' {
                self.at += 1;
            }
            if self.at >= self.text.len() {
                return None;
            }
            if self.peek(0) == b'/' && self.peek(1) == b'/' {
                while self.at < self.text.len() && !matches!(self.peek(0), b'\n' | b'\r') {
                    self.at += 1;
                }
            } else if self.peek(0) == b'/' && self.peek(1) == b'*' {
                self.at += 1;
                while self.at < self.text.len() && !(self.peek(0) == b'*' && self.peek(1) == b'/') {
                    self.at += 1;
                }
                self.at = (self.at + 2).min(self.text.len());
            } else {
                break;
            }
        }
        let mut token = Vec::new();
        if self.peek(0) == b'"' {
            self.at += 1;
            while self.at < self.text.len() && self.peek(0) != b'"' {
                let mut c = self.peek(0);
                if c == b'\\' && backslash {
                    self.at += 1;
                    c = match self.peek(0) {
                        b'n' => b'\n',
                        b't' => b'\t',
                        c => c,
                    };
                }
                token.push(c);
                self.at += 1;
            }
            self.at = (self.at + 1).min(self.text.len());
        } else {
            // A word runs to the next blank (no punctuation split).
            while self.at < self.text.len() && self.peek(0) > b' ' {
                token.push(self.peek(0));
                self.at += 1;
            }
        }
        Some(String::from_utf8_lossy(&token).into_owned())
    }

    /// The key and value pairs of a block whose `{` was read, up to its
    /// `}`; values read with `backslash` escapes.
    fn block(&mut self, backslash: bool) -> Result<Vec<(String, String)>> {
        let mut pairs = Vec::new();
        loop {
            let key = self.next(false).context("end of file without a closing brace")?;
            if key == "}" {
                return Ok(pairs);
            }
            let value = self.next(backslash).context("end of file without a closing brace")?;
            if value == "}" {
                bail!("closing brace without data");
            }
            pairs.push((key, value));
        }
    }
}

/// What the start of a save says: the spawn parameters, skill, map and
/// time.
#[derive(Debug, Clone, PartialEq)]
pub struct Header {
    pub spawn_parms: [f32; NUM_SPAWN_PARMS],
    pub skill: i32,
    pub map: String,
    pub time: f64,
}

/// Read a save's header from `tokens`.
fn header(tokens: &mut Tokens) -> Result<Header> {
    let mut next = || tokens.next(false).context("the save is cut short");
    let version: i32 = next()?.parse().unwrap_or(0);
    if version != VERSION {
        bail!("Savegame is version {version}, not {VERSION}");
    }
    next()?; // the description
    let mut spawn_parms = [0.0; NUM_SPAWN_PARMS];
    for p in &mut spawn_parms {
        *p = rexuiz_assets::math::atof(&next()?);
    }
    let skill = (rexuiz_assets::math::atof(&next()?) + 0.5) as i32;
    let map = next()?;
    let time = f64::from(rexuiz_assets::math::atof(&next()?));
    Ok(Header { spawn_parms, skill, map, time })
}

impl Server {
    /// `save NAME`: write the game to `NAME.sav` in the user's game
    /// directory (the last mounted), as Rexuiz's program does. Errors: no
    /// map runs, the name leaves the directory or is not a `.sav`, or the
    /// file cannot be written.
    pub fn save_game(&mut self, name: &str) -> Result<()> {
        if self.engine.world.is_none() {
            bail!("Can't save - no server running.");
        }
        if name.contains("..") {
            bail!("Relative pathnames are not allowed.");
        }
        let name = if name.rsplit('/').next().is_some_and(|f| f.contains('.')) { name.to_string() } else { format!("{name}.sav") };
        if !name.to_ascii_lowercase().ends_with(".sav") {
            bail!("Save files can have only \"sav\" extension.");
        }
        let dir = self.engine.files.game_dirs().last().cloned().context("no game directory to save in")?;
        let path = dir.join(&name);
        self.engine.print(format!("Saving game to {name}...\n"));
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, write(self)).with_context(|| format!("ERROR: couldn't open {}", path.display()))?;
        self.engine.print("done.\n".to_string());
        Ok(())
    }

    /// `load NAME`: start the map of `NAME.sav` and put the saved
    /// globals, entities, time, light styles and precaches back. The
    /// game stays paused until the players are back (`sv.loadgame`):
    /// they keep the saved spawn parameters and `RestoreGame` runs for
    /// each instead of `ClientConnect`. Errors: no such file, another
    /// version, a map that does not load, or a broken entity block.
    pub fn load_game(&mut self, name: &str) -> Result<()> {
        let name = if name.rsplit('/').next().is_some_and(|f| f.contains('.')) { name.to_string() } else { format!("{name}.sav") };
        self.engine.print(format!("Loading game from {name}...\n"));
        let text = self.engine.files.game_dirs().iter().rev().find_map(|d| std::fs::read(d.join(&name)).ok()).or_else(|| self.engine.files.read(&name)).context("ERROR: couldn't open.")?;
        let text = String::from_utf8_lossy(&text).into_owned();
        let mut tokens = Tokens::new(&text);
        let head = header(&mut tokens)?;
        self.engine.console.cvars.set("skill", &head.skill.to_string());
        self.map_command(&MapCommand::Map(head.map.clone()))?;
        if self.engine.world.as_ref().is_none_or(|w| w.name != head.map) {
            bail!("Couldn't load map");
        }
        self.engine.paused = true;
        self.engine.loadgame = true;
        // The light styles, up to the first brace.
        for style in self.engine.light_styles.iter_mut().take(MAX_LIGHTSTYLES) {
            let at = tokens.at;
            match tokens.next(false) {
                Some(t) if t == "{" => {
                    tokens.at = at;
                    break;
                }
                Some(t) => *style = t.into_bytes(),
                None => break,
            }
        }
        // Anything else up to the globals is skipped.
        loop {
            let at = tokens.at;
            match tokens.next(false) {
                Some(t) if t == "{" => {
                    tokens.at = at;
                    break;
                }
                Some(_) => {}
                None => break,
            }
        }
        for n in 0..self.engine.num_edicts {
            self.engine.unlink(n);
        }
        let mut entity: i64 = -1;
        let mut end = tokens.at;
        while let Some(t) = tokens.next(false) {
            if t != "{" {
                bail!("First token isn't a brace");
            }
            if entity == -1 {
                for (key, value) in tokens.block(true)? {
                    match self.vm.progs.global(&key).cloned() {
                        Some(def) => {
                            crate::server::parse_global_epair(&mut self.vm, &def, &value, true);
                        }
                        None => self.engine.print(format!("'{key}' is not a global\n")),
                    }
                }
            } else {
                let n = u32::try_from(entity)?;
                if n >= crate::server::MAX_EDICTS {
                    bail!("too many edicts in save file");
                }
                self.engine.grow(&mut self.vm, n + 1);
                self.vm.clear_entity(n);
                self.engine.edicts[n as usize] = crate::server::Edict::default();
                let pairs = tokens.block(false)?;
                if pairs.is_empty() {
                    let e = &mut self.engine.edicts[n as usize];
                    e.free = true;
                    e.free_time = self.engine.realtime;
                } else {
                    self.parse_saved_edict(n, &pairs);
                    self.engine.link(&mut self.vm, n);
                }
            }
            end = tokens.at;
            entity += 1;
        }
        self.engine.num_edicts = u32::try_from(entity.max(1))?;
        self.engine.time = head.time;
        if let Some(c) = self.engine.clients.first_mut() {
            c.spawn_parms = head.spawn_parms;
        }
        // DarkPlaces' extras, in the comment after the last entity.
        let rest = text[end..].trim_start_matches(['\r', '\n']);
        if let Some(extended) = rest.strip_prefix("/*").filter(|r| r.starts_with(['\r', '\n'])) {
            self.engine.print("Loading extended DarkPlaces savegame\n".to_string());
            self.load_extended(extended)?;
        }
        Ok(())
    }

    /// `PRVM_ED_ParseEdict` for a save (`loadgame`): no `*_str` copies.
    fn parse_saved_edict(&mut self, n: u32, pairs: &[(String, String)]) {
        for (key, value) in pairs {
            let mut key = key.trim_end_matches(' ').to_string();
            let mut value = value.clone();
            if key == "angle" {
                key = "angles".into();
                value = format!("0 {value} 0");
            }
            if key == "light" {
                key = "light_lev".into();
            }
            if key.is_empty() || key.starts_with('_') {
                continue;
            }
            let Some(def) = self.vm.progs.field(&key).cloned() else { continue };
            crate::server::parse_epair(&mut self.vm, n, &def, &value, key != "wad");
        }
    }

    /// The `/* */` block of a save: light styles and precaches, which
    /// replace the map's own. Each line is one; others are skipped.
    fn load_extended(&mut self, text: &str) -> Result<()> {
        for s in &mut self.engine.light_styles {
            s.clear();
        }
        let mut models: Vec<(usize, String)> = Vec::new();
        let mut sounds: Vec<(usize, String)> = Vec::new();
        for line in text.lines() {
            let mut tokens = Tokens::new(line);
            let Some(kind) = tokens.next(false) else { continue };
            let index = tokens.next(false).and_then(|i| i.parse::<usize>().ok());
            let value = tokens.next(false).unwrap_or_default();
            match (kind.as_str(), index) {
                ("sv.lightstyles", Some(i)) if i < MAX_LIGHTSTYLES => self.engine.light_styles[i] = value.into_bytes(),
                ("sv.model_precache", Some(i)) if i < crate::server::MAX_MODELS => models.push((i, value)),
                ("sv.sound_precache", Some(i)) if i < crate::server::MAX_SOUNDS => sounds.push((i, value)),
                ("sv.lightstyles" | "sv.model_precache" | "sv.sound_precache", _) => self.engine.print(format!("unsupported {kind} {line}\n")),
                _ => {}
            }
        }
        self.engine.set_model_precaches(&models);
        let last = sounds.iter().map(|(i, _)| i + 1).max().unwrap_or(1);
        let mut list = vec![String::new(); last];
        for (i, s) in sounds {
            list[i] = s;
        }
        self.engine.sounds = list;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_skip_comments_and_read_escapes() {
        let mut t = Tokens::new("// edict 0\n{\n\"a\" \"x\\\"y\\nz\"\n}\n/*\nsv.lightstyles 1 m\n*/");
        let mut all = Vec::new();
        while let Some(token) = t.next(true) {
            all.push(token);
        }
        assert_eq!(all, ["{", "a", "x\"y\nz", "}"]);
        // Without escapes a quote ends the string, as in the engine.
        let mut t = Tokens::new("\"x\\\"y\"");
        assert_eq!(t.next(false).as_deref(), Some("x\\"));
    }

    #[test]
    fn headers_read_back() {
        let mut text = format!("{VERSION}\nDesc____kills:__0/__0\n");
        for i in 0..NUM_SPAWN_PARMS {
            text.push_str(&format!("{}.000000\n", i));
        }
        text.push_str("2\naccident\n12.500000\nm\n");
        let h = header(&mut Tokens::new(&text)).unwrap();
        assert_eq!((h.skill, h.map.as_str(), h.time, h.spawn_parms[3]), (2, "accident", 12.5, 3.0));
        assert!(header(&mut Tokens::new("4\nx\n")).is_err());
    }
}
