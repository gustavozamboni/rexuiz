//! The server's console: its cvars and command buffer, as DarkPlacesRM's
//! `cvar.c` and `cmd.c` run them.
//!
//! - **Command buffer** (`Cbuf_Execute`): text is cut into commands at
//!   line ends and at `;` outside quotes; `//` after a space starts a
//!   comment. `exec` and aliases insert their text at the front, so it
//!   runs before what followed them. `wait` stops the buffer until the
//!   next frame.
//! - **Expansion** (`Cmd_PreprocessString`): `$NAME` and `${NAME}` become
//!   the cvar's value with `"` and `\` escaped; `${NAME asis}` as it is;
//!   `${NAME ?}` empty when missing; `${NAME !}` drops the command when
//!   missing; `$$` is a `$`. In an alias, `$1`... are its arguments, `$*`
//!   all of them and `$#` their count. Lines starting with `alias`,
//!   `bind` or `in_bind` are not expanded.
//! - **Tokens** (`COM_ParseToken_Console`): words split at spaces;
//!   quotes group words, with `\"` and `\\` inside them.
//!
//! The commands the console does not run itself go to the server.

use rexuiz_assets::math::atof;
use std::collections::{HashMap, VecDeque};

/// A cvar (`cvar_t`).
#[derive(Debug, Clone)]
pub struct Cvar {
    pub value: String,
    pub default: String,
    /// `seta` or the engine's `CVAR_SAVE`: kept in `config.cfg`.
    pub saved: bool,
    pub read_only: bool,
    /// Made by the engine, not by `set` or `registercvar`.
    pub engine: bool,
    pub description: Option<String>,
}

/// The cvar type flags of `cvar_type` (`CVAR_TYPEFLAG_*`).
pub mod type_flag {
    pub const EXISTS: i32 = 1;
    pub const SAVED: i32 = 2;
    pub const PRIVATE: i32 = 4;
    pub const ENGINE: i32 = 8;
    pub const HAS_DESCRIPTION: i32 = 16;
    pub const READ_ONLY: i32 = 32;
    pub const MODIFIED: i32 = 64;
}

/// All cvars, by exact name (DarkPlacesRM compares names with `strcmp`).
#[derive(Debug, Clone, Default)]
pub struct Cvars {
    vars: HashMap<String, Cvar>,
}

impl Cvars {
    /// The engine's cvars at their defaults ([`crate::engine_cvars`]).
    pub fn engine() -> Self {
        let mut c = Self::default();
        for &(name, default, saved, read_only) in crate::engine_cvars::ENGINE_CVARS {
            c.vars.insert(name.into(), Cvar { value: default.into(), default: default.into(), saved, read_only, engine: true, description: None });
        }
        c
    }

    pub fn get(&self, name: &str) -> Option<&Cvar> {
        self.vars.get(name)
    }

    /// The value, "" when there is no such cvar (`cvar_string`).
    pub fn string(&self, name: &str) -> &str {
        self.vars.get(name).map_or("", |c| &c.value)
    }

    /// The value as a number, 0 when missing or not a number (`cvar`,
    /// which reads it with `atof`).
    pub fn number(&self, name: &str) -> f32 {
        atof(self.string(name))
    }

    /// Tests: what `name` counts as unchanged at.
    #[cfg(test)]
    pub fn set_default(&mut self, name: &str, value: &str) {
        if let Some(c) = self.vars.get_mut(name) {
            c.default = value.into();
        }
    }

    /// `Cvar_Set`: change a cvar, or make it (`set`); a read-only one
    /// keeps its value.
    pub fn set(&mut self, name: &str, value: &str) {
        match self.vars.get_mut(name) {
            Some(c) if c.read_only => {}
            Some(c) => c.value = value.into(),
            None => {
                self.vars.insert(name.into(), Cvar { value: value.into(), default: value.into(), saved: false, read_only: false, engine: false, description: None });
            }
        }
    }

    /// `unset NAME` (`Cvar_Del_f`): remove a cvar that `set` or the game
    /// made; `Err`: why it stays.
    pub fn remove(&mut self, name: &str) -> Result<(), &'static str> {
        match self.vars.get(name) {
            None => Err("is not defined"),
            Some(c) if c.read_only => Err("is read-only"),
            Some(c) if c.engine => Err("is static and cannot be deleted"),
            Some(_) => {
                self.vars.remove(name);
                Ok(())
            }
        }
    }

    /// `set` or `seta NAME VALUE [DESCRIPTION]` (`Cvar_Set_f`): `seta`
    /// marks it saved; a description is kept.
    pub fn set_command(&mut self, name: &str, value: &str, saved: bool, description: Option<&str>) {
        self.set(name, value);
        if let Some(c) = self.vars.get_mut(name) {
            c.saved |= saved;
            if let Some(d) = description {
                c.description = Some(d.into());
            }
        }
    }

    /// `registercvar(NAME, VALUE)`: make it unless it is there; returns
    /// whether it was made.
    pub fn register(&mut self, name: &str, value: &str) -> bool {
        if self.vars.contains_key(name) {
            return false;
        }
        self.set(name, value);
        true
    }

    /// `Cvar_WriteVariables`: the saved cvars as `config.cfg` lists them,
    /// one a line, sorted by name: the engine's only when changed, as
    /// `"NAME" "VALUE"`; the others (`seta`) always, as `seta "NAME"
    /// "VALUE"`. Quotes and backslashes are escaped, `$` doubled
    /// (`Cmd_QuoteString`).
    pub fn write_variables(&self) -> String {
        let quote = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "$$");
        let mut names: Vec<&String> = self.vars.iter().filter(|(_, c)| c.saved && (!c.engine || c.value != c.default)).map(|(n, _)| n).collect();
        names.sort();
        let mut out = String::new();
        for name in names {
            let c = &self.vars[name];
            out.push_str(&format!("{}\"{}\" \"{}\"\n", if c.engine { "" } else { "seta " }, quote(name), quote(&c.value)));
        }
        out
    }

    /// `cvar_type`'s flags; 0 when there is no such cvar.
    pub fn type_flags(&self, name: &str) -> i32 {
        let Some(c) = self.vars.get(name) else { return 0 };
        let mut f = type_flag::EXISTS;
        if c.saved {
            f |= type_flag::SAVED;
        }
        if c.engine {
            f |= type_flag::ENGINE | type_flag::HAS_DESCRIPTION;
        } else if c.description.is_some() {
            f |= type_flag::HAS_DESCRIPTION;
        }
        if c.read_only {
            f |= type_flag::READ_ONLY;
        }
        if c.value != c.default {
            f |= type_flag::MODIFIED;
        }
        f
    }

    /// The names starting with `prefix`, sorted.
    pub fn names(&self, prefix: &str) -> Vec<&str> {
        let mut v: Vec<&str> = self.vars.keys().map(String::as_str).filter(|n| n.starts_with(prefix)).collect();
        v.sort_unstable();
        v
    }
}

/// `COM_ParseToken_Console`: the words of a command.
pub fn tokenize(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut chars = line.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| c.is_whitespace() || (*c as u32) < 32) {
            chars.next();
        }
        let Some(&c) = chars.peek() else { break };
        let mut word = String::new();
        if c == '"' {
            chars.next();
            while let Some(c) = chars.next() {
                match c {
                    '"' => break,
                    '\\' if matches!(chars.peek(), Some('"' | '\\')) => word.push(chars.next().unwrap_or('\\')),
                    c => word.push(c),
                }
            }
        } else {
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() || (c as u32) < 32 {
                    break;
                }
                word.push(c);
                chars.next();
            }
        }
        words.push(word);
    }
    words
}

/// `Cmd_QuoteString` with `"` and `\` in the quote set.
fn quote(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// The console: cvars, aliases and the command buffer.
#[derive(Debug, Default)]
pub struct Console {
    pub cvars: Cvars,
    pub aliases: HashMap<String, String>,
    pub(crate) buffer: VecDeque<String>,
    /// What it printed (`echo`, warnings), oldest first.
    pub output: Vec<String>,
    /// `defer SECONDS COMMAND`: the commands to come, with the seconds
    /// left; and the real time they were last counted down.
    deferred: Vec<(f64, String)>,
    deferred_at: f64,
}

/// An alias being run: its words, for `$1` and `$#`, and the raw text
/// after its name, for `$*` and `$N-` (`Cmd_Args`).
struct AliasArgs<'a> {
    words: &'a [String],
    raw: &'a str,
}

/// The text after a command's first word and the spaces after it
/// (`Cmd_Args`).
pub(crate) fn args_text(line: &str) -> &str {
    let s = line.trim_start();
    let rest = if let Some(q) = s.strip_prefix('"') {
        let b = q.as_bytes();
        let mut i = 0;
        while i < b.len() && b[i] != b'"' {
            i += if b[i] == b'\\' && matches!(b.get(i + 1), Some(b'"' | b'\\')) { 2 } else { 1 };
        }
        &q[(i + 1).min(q.len())..]
    } else {
        &s[s.find(char::is_whitespace).unwrap_or(s.len())..]
    };
    rest.trim_start()
}

impl Console {
    pub fn new(cvars: Cvars) -> Self {
        Self { cvars, ..Self::default() }
    }

    /// `Cbuf_AddText`: run `text` after what is waiting.
    pub fn add_text(&mut self, text: &str) {
        self.buffer.extend(split(text));
    }

    /// `Cbuf_Execute_Deferred`: count the commands of `defer` down to the
    /// real time `now` (seconds) and queue those due, in the order given.
    pub fn run_deferred(&mut self, now: f64) {
        if !(0.0..=1800.0).contains(&(now - self.deferred_at)) {
            self.deferred_at = now;
        }
        let gone = now - self.deferred_at;
        if gone < 1.0 / 120.0 {
            return;
        }
        self.deferred_at = now;
        for (left, command) in std::mem::take(&mut self.deferred) {
            if left - gone <= 0.0 {
                self.add_text(&command);
            } else {
                self.deferred.push((left - gone, command));
            }
        }
    }

    /// The commands waiting, taken out of the buffer: for tests, which
    /// compare what two servers queued (a map change, say) without
    /// running it.
    #[cfg(test)]
    pub(crate) fn take_text(&mut self) -> Vec<String> {
        self.buffer.drain(..).collect()
    }

    /// `Cbuf_InsertText`: run `text` before what is waiting.
    pub fn insert_text(&mut self, text: &str) {
        for line in split(text).into_iter().rev() {
            self.buffer.push_front(line);
        }
    }

    pub(crate) fn print(&mut self, line: String) {
        self.output.push(line);
    }

    /// `Cmd_GetDirectCvarValue`.
    fn direct_value(&self, name: &str, alias: Option<&AliasArgs>) -> Option<(String, bool)> {
        if name.is_empty() {
            return None;
        }
        if let Some(a) = alias {
            if name == "*" {
                return Some((a.raw.to_string(), true));
            }
            if name == "#" {
                return Some((a.words.len().to_string(), false));
            }
            if let Some(n) = name.strip_suffix('-').and_then(|n| n.parse::<usize>().ok()) {
                let mut rest = a.raw;
                for _ in 1..n {
                    rest = args_text(rest);
                }
                return Some((rest.to_string(), true));
            }
            if let Ok(n) = name.parse::<usize>() {
                if n < a.words.len() {
                    return Some((a.words[n].clone(), false));
                }
            }
        }
        self.cvars.get(name).map(|c| (c.value.clone(), false))
    }

    /// `Cmd_GetCvarValue`: `None` drops the command (`!`).
    fn cvar_value(&mut self, spec: &str, alias: Option<&AliasArgs>) -> Option<String> {
        let (name, func) = match spec.split_once(' ') {
            Some((n, f)) => (n, Some(f)),
            None => (spec, None),
        };
        if name.is_empty() {
            self.print("Warning: Could not expand $".into());
            return Some("$".into());
        }
        let (mut optional, mut required, mut func) = (false, false, func.map(|f| f.replace(' ', "")));
        if let Some(f) = &mut func {
            optional = f.contains('?');
            required = f.contains('!');
            *f = f.replace(['?', '!'], "");
            if f.is_empty() {
                func = None;
            }
        }
        let found = if let Some(inner) = name.strip_prefix('$') {
            self.direct_value(inner, alias).and_then(|(n, _)| self.direct_value(&n, alias))
        } else {
            self.direct_value(name, alias)
        };
        let Some((value, multiple)) = found else {
            if required {
                self.print(format!("Error: Could not expand ${name}"));
                return None;
            }
            if optional {
                return Some(String::new());
            }
            self.print(format!("Warning: Could not expand ${name}"));
            return Some(format!("${name}"));
        };
        let func = func.or(multiple.then(|| "asis".into()));
        Some(match func.as_deref() {
            None | Some("q") => quote(&value),
            _ => value,
        })
    }

    /// `Cmd_PreprocessString`: `None` when a required value is missing.
    fn preprocess(&mut self, text: &str, alias: Option<&AliasArgs>) -> Option<String> {
        let mut out = String::new();
        let mut rest = text;
        while let Some(at) = rest.find('$') {
            out.push_str(&rest[..at]);
            let after = &rest[at + 1..];
            if let Some(r) = after.strip_prefix('$') {
                out.push('$');
                rest = r;
            } else if let Some(r) = after.strip_prefix('{') {
                match r.find('}') {
                    Some(end) => {
                        out.push_str(&self.cvar_value(&r[..end], alias)?);
                        rest = &r[end + 1..];
                    }
                    None => {
                        out.push('$');
                        out.push_str(after);
                        rest = "";
                    }
                }
            } else {
                let len = after.bytes().take_while(|c| c.is_ascii_alphanumeric() || b"#*_-".contains(c)).count();
                out.push_str(&self.cvar_value(&after[..len], alias)?);
                rest = &after[len..];
            }
        }
        out.push_str(rest);
        Some(out)
    }

    /// Run the buffer until it is empty or a `wait` (`Cbuf_Execute`).
    /// `read` gives a file's text for `exec`; `other` gets each command
    /// the console does not run itself, with the console to add text to.
    pub fn execute(&mut self, read: &dyn Fn(&str) -> Option<String>, other: &mut dyn FnMut(&mut Console, &[String])) {
        // A loop guard: aliases that call themselves forever.
        let mut budget = 100_000;
        while let Some(line) = self.buffer.pop_front() {
            budget -= 1;
            if budget == 0 {
                self.print("Warning: the command buffer ran too long; the rest is dropped".into());
                self.buffer.clear();
                break;
            }
            let trimmed = line.trim_start();
            let first = trimmed.split_whitespace().next().unwrap_or("");
            let text = if matches!(first, "alias" | "bind" | "in_bind") {
                line.clone()
            } else {
                match self.preprocess(&line, None) {
                    Some(t) => t,
                    None => continue,
                }
            };
            let words = tokenize(&text);
            if words.is_empty() {
                continue;
            }
            if words[0] == "wait" {
                break;
            }
            self.command(&words, args_text(&text), read, other);
        }
    }

    /// `Cmd_ExecuteString` for one command.
    fn command(&mut self, words: &[String], raw: &str, read: &dyn Fn(&str) -> Option<String>, other: &mut dyn FnMut(&mut Console, &[String])) {
        let w = |i: usize| words.get(i).map_or("", String::as_str);
        match w(0) {
            "set" | "seta" if words.len() >= 3 => self.cvars.set_command(w(1), w(2), w(0) == "seta", words.get(3).map(String::as_str)),
            "set" | "seta" => self.print(format!("usage: {} <variablename> <value> [<description>]", w(0))),
            "exec" => match read(w(1)) {
                Some(text) => self.insert_text(&text),
                None => self.print(format!("couldn't exec {}", w(1))),
            },
            // `alias NAME` alone makes an empty alias (the configs' hooks);
            // `alias` alone lists them.
            "alias" if words.len() >= 2 => {
                let value = words[2..].join(" ");
                self.aliases.insert(w(1).into(), value);
            }
            "alias" => {
                let mut list: Vec<String> = self.aliases.iter().map(|(k, v)| format!("{k} : {v}")).collect();
                list.sort();
                self.print("Current alias commands:".into());
                for line in list {
                    self.print(line);
                }
            }
            "unalias" => {
                self.aliases.remove(w(1));
            }
            "echo" => {
                let text = words[1..].join(" ");
                self.print(text);
            }
            "defer" => match words.len() {
                1 if self.deferred.is_empty() => self.print("No commands are pending.".into()),
                1 => {
                    let list: Vec<String> = self.deferred.iter().map(|(left, command)| format!("-> In {left:9.2}: {command}")).collect();
                    list.into_iter().for_each(|l| self.print(l));
                }
                2 if w(1).eq_ignore_ascii_case("clear") => self.deferred.clear(),
                3 => self.deferred.push((f64::from(atof(w(1))), w(2).into())),
                _ => self.print("usage: defer <seconds> <command>\n       defer clear".into()),
            },
            "unset" if words.len() < 2 => self.print("Del: wrong number of parameters, useage: unset <variablename1> [<variablename2> ...]".into()),
            "unset" => {
                for name in &words[1..] {
                    if let Err(why) = self.cvars.remove(name) {
                        self.print(format!("Del: {name} {why}"));
                    }
                }
            }
            "toggle" if words.len() >= 2 => {
                let value = if self.cvars.number(w(1)) != 0.0 { "0" } else { "1" };
                self.cvars.set(w(1), value);
            }
            name => {
                if words.len() >= 2 && self.cvars.get(name).is_some() {
                    // `NAME VALUE` sets an existing cvar.
                    self.cvars.set(name, w(1));
                } else if let Some(body) = self.aliases.get(name).cloned() {
                    let args = AliasArgs { words, raw };
                    if let Some(text) = self.preprocess(&body, Some(&args)) {
                        // Quoted so the buffer's own expansion leaves its
                        // `$` alone (`Cmd_ExecuteAlias`).
                        self.insert_text(&text.replace('$', "$$"));
                    }
                } else if words.len() == 1 && self.cvars.get(name).is_some() {
                    let value = self.cvars.string(name).to_string();
                    self.print(format!("\"{name}\" is \"{value}\""));
                } else {
                    other(self, words);
                }
            }
        }
    }
}

/// Cut `text` into commands (`Cbuf_Execute`'s scan).
pub fn split(text: &str) -> Vec<String> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let (mut start, mut i, mut quotes, mut comment) = (0, 0, false, None);
    while i < b.len() {
        let c = b[i];
        if comment.is_none() {
            if c == b'"' {
                quotes = !quotes;
            }
            if quotes {
                if c == b'\\' && matches!(b.get(i + 1), Some(b'"' | b'\\')) {
                    i += 2;
                    continue;
                }
            } else {
                if c == b'/' && b.get(i + 1) == Some(&b'/') && (i == 0 || b[i - 1].is_ascii_whitespace()) {
                    comment = Some(i);
                }
                if c == b';' && comment.is_none() {
                    out.push(text[start..i].to_string());
                    start = i + 1;
                    i += 1;
                    continue;
                }
            }
        }
        if c == b'\n' || c == b'\r' {
            out.push(text[start..comment.unwrap_or(i)].to_string());
            start = i + 1;
            quotes = false;
            comment = None;
        }
        i += 1;
    }
    if start < b.len() {
        out.push(text[start..comment.unwrap_or(b.len())].to_string());
    }
    out.retain(|l| !l.trim().is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(c: &mut Console, text: &str) -> Vec<Vec<String>> {
        let mut others = Vec::new();
        c.add_text(text);
        let files = |name: &str| (name == "a.cfg").then(|| "set fromfile 1; echo in a".to_string());
        c.execute(&files, &mut |_, w| others.push(w.to_vec()));
        others
    }

    /// `saveconfig`'s lines: `seta` cvars always, the engine's saved ones
    /// only when changed, escaped.
    #[test]
    fn deferred_commands_wait_and_unset_removes_only_made_cvars() {
        let mut c = Console::new(Cvars::engine());
        let run = |c: &mut Console, text: &str, now: f64| {
            c.add_text(text);
            c.run_deferred(now);
            c.execute(&|_| None, &mut |_, words| panic!("unknown {words:?}"));
            std::mem::take(&mut c.output)
        };
        run(&mut c, "set a 1; defer 2 \"echo second; echo third\"; defer 1 \"echo first\"", 10.0);
        assert_eq!(run(&mut c, "", 10.9), Vec::<String>::new());
        assert_eq!(run(&mut c, "defer", 11.1), ["-> In      0.90: echo second; echo third", "first"]);
        assert_eq!(run(&mut c, "", 12.1), ["second", "third"]);
        assert_eq!(run(&mut c, "unset a nothing sv_maxrate", 12.2), ["Del: nothing is not defined", "Del: sv_maxrate is static and cannot be deleted"]);
        assert!(c.cvars.get("a").is_none());
    }

    #[test]
    fn saved_cvars_are_written() {
        let mut c = Console::new(Cvars::engine());
        run(&mut c, "seta _slot_description3 \"accident - 2026 Dec 18\"; seta q \"a\\\"b$\"; set temp 1; _cl_name gus");
        let text = c.cvars.write_variables();
        assert!(text.contains("seta \"_slot_description3\" \"accident - 2026 Dec 18\"\n"), "{text}");
        assert!(text.contains("seta \"q\" \"a\\\"b$$\"\n") && text.lines().any(|l| l == "\"_cl_name\" \"gus\""), "{text}");
        assert!(!text.contains("temp") && !text.contains("_cl_color"), "{text}");
    }

    #[test]
    fn commands_split_and_tokenize() {
        assert_eq!(split("a 1; b \"x;y\" // c; d\ne"), ["a 1", " b \"x;y\" ", "e"]);
        assert_eq!(split("say \"a\\\"b;c\";next"), ["say \"a\\\"b;c\"", "next"]);
        assert_eq!(tokenize("  set  x \"a b\" \"q\\\"z\""), ["set", "x", "a b", "q\"z"]);
        assert_eq!((atof(" 12.5e1x"), atof("-.5"), atof("abc"), atof("0x10")), (125.0, -0.5, 0.0, 16.0));
    }

    #[test]
    fn cvars_expand_and_aliases_take_arguments() {
        let mut c = Console::new(Cvars::engine());
        assert_eq!(c.cvars.string("sv_gravity"), "800");
        let others = run(&mut c, "set g 3; seta s \"a\\\"b\" \"desc\"; exec a.cfg; sv_gravity 600; say $g ${s} ${missing ?}x; say ${missing !}; alias two \"say $2 $1 $#; say $*\"; two x \"y z\"; foo $$g; toggle t");
        assert_eq!(c.cvars.string("fromfile"), "1");
        assert_eq!(c.cvars.number("sv_gravity"), 600.0);
        assert_eq!(c.cvars.string("s"), "a\"b");
        assert_eq!(c.cvars.string("t"), "1");
        let flags = c.cvars.type_flags("s");
        assert_eq!(flags & (type_flag::SAVED | type_flag::HAS_DESCRIPTION | type_flag::ENGINE), type_flag::SAVED | type_flag::HAS_DESCRIPTION);
        assert_ne!(c.cvars.type_flags("sv_gravity") & type_flag::ENGINE, 0);
        assert_eq!(c.cvars.type_flags("nothing"), 0);
        let said: Vec<String> = others.iter().map(|w| w.join("|")).collect();
        // `$2` goes in without quotes; `$*` is the raw text, quotes kept.
        // `${s}` escapes its quote; outside quotes the backslash stays.
        assert_eq!(said, ["say|3|a\\\"b|x", "say|y|z|x|3", "say|x|y z", "foo|$g"]);
        assert_eq!(args_text("two x \"y z\""), "x \"y z\"");
        assert_eq!(args_text("\"a b\"  c"), "c");
        assert!(c.output.contains(&"in a".to_string()));
        assert!(c.output.iter().any(|l| l.contains("Could not expand $missing")));
    }

    #[test]
    fn wait_stops_until_the_next_run() {
        let mut c = Console::new(Cvars::default());
        let others = run(&mut c, "a; wait; b");
        assert_eq!(others, [vec!["a".to_string()]]);
        let mut rest = Vec::new();
        c.execute(&|_| None, &mut |_, w| rest.push(w.to_vec()));
        assert_eq!(rest, [vec!["b".to_string()]]);
    }
}
