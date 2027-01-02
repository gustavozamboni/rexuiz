//! Parse the BSP entity lump: `{ "key" "value" ... }` blocks.
//!
//! Keys keep their original case and the first occurrence of a duplicate key
//! wins, as in DarkPlacesRM's entity loader. A malformed block ends parsing
//! and the entities read so far are kept.

use std::collections::HashMap;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Entity {
    pub fields: HashMap<String, String>,
}

impl Entity {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.fields.get(key).map(String::as_str)
    }

    pub fn classname(&self) -> &str {
        self.get("classname").unwrap_or("")
    }

    /// Parse a vector key such as `origin`. Missing components are zero.
    pub fn vec3(&self, key: &str) -> Option<[f32; 3]> {
        let mut parts = self.get(key)?.split_whitespace().map(|p| p.parse::<f32>().unwrap_or(0.0));
        Some([parts.next()?, parts.next().unwrap_or(0.0), parts.next().unwrap_or(0.0)])
    }

    pub fn float(&self, key: &str) -> Option<f32> {
        self.get(key)?.trim().parse().ok()
    }

    /// The brush model it shows (`model` `*N`), if it does.
    pub fn brush_model(&self) -> Option<usize> {
        self.get("model")?.strip_prefix('*')?.parse().ok()
    }

    /// Whether the entity is in games of type `game` (`dm`, `ctf`...), with
    /// `teams` or not: its `gametypefilter` (`game_type_filter`), a list
    /// with commas that may hold `teams`, `noteams` and `race` (also true
    /// for `cts`); after a `-`, the types it is not in. No key: in all.
    pub fn in_game_type(&self, game: &str, teams: bool) -> bool {
        let Some(pattern) = self.get("gametypefilter").filter(|p| !p.is_empty()) else { return true };
        let (not, list) = match pattern.strip_prefix('-') {
            Some(list) => (true, list),
            None => (false, pattern.strip_prefix('+').unwrap_or(pattern)),
        };
        let named = list.split(',').any(|w| w == game || w == if teams { "teams" } else { "noteams" } || (w == "race" && game == "cts"));
        named != not
    }
}

/// Split into tokens: braces, quoted strings, or bare words. `//` comments
/// run to the end of the line.
fn tokens(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    loop {
        rest = rest.trim_start();
        if rest.starts_with("//") {
            rest = rest.find('\n').map_or("", |n| &rest[n..]);
            continue;
        }
        let Some(c) = rest.chars().next() else { break };
        if c == '{' || c == '}' {
            out.push(&rest[..1]);
            rest = &rest[1..];
        } else if c == '"' {
            let end = rest[1..].find('"').map_or(rest.len(), |e| e + 1);
            out.push(&rest[1..end]);
            rest = rest.get(end + 1..).unwrap_or("");
        } else {
            let end = rest.find(|c: char| c.is_whitespace() || c == '{' || c == '}' || c == '"').unwrap_or(rest.len());
            out.push(&rest[..end]);
            rest = &rest[end..];
        }
    }
    out
}

/// The entities of a map, keys as [`Entity`] keeps them.
pub fn parse(text: &str) -> Vec<Entity> {
    parse_pairs(text)
        .into_iter()
        .map(|pairs| {
            let mut entity = Entity::default();
            for (key, value) in pairs {
                entity.fields.entry(key).or_insert(value);
            }
            entity
        })
        .collect()
}

/// Each block's keys and values in the map's order, duplicates kept, as
/// a server's entity loader (`PRVM_ED_ParseEdict`) reads them.
pub fn parse_pairs(text: &str) -> Vec<Vec<(String, String)>> {
    let tokens = tokens(text);
    let mut blocks = Vec::new();
    let mut i = 0;
    while tokens.get(i) == Some(&"{") {
        i += 1;
        let mut pairs = Vec::new();
        loop {
            match (tokens.get(i), tokens.get(i + 1)) {
                (Some(&"}"), _) => {
                    i += 1;
                    break;
                }
                (Some(key), Some(value)) if *value != "}" && *value != "{" => {
                    pairs.push((key.to_string(), value.to_string()));
                    i += 2;
                }
                _ => return blocks,
            }
        }
        blocks.push(pairs);
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_blocks_vectors_and_duplicates() {
        let text = "{\n\"classname\" \"worldspawn\"\n\"message\" \"a { b }\"\n}\n\
                    // comment\n{ \"classname\" \"info_player_deathmatch\" \"origin\" \"1 -2 3.5\" \"origin\" \"9 9 9\" }";
        let entities = parse(text);
        assert_eq!(entities.len(), 2);
        assert_eq!(entities[0].get("message"), Some("a { b }"));
        assert_eq!(entities[1].classname(), "info_player_deathmatch");
        assert_eq!(entities[1].vec3("origin"), Some([1.0, -2.0, 3.5]));
    }

    #[test]
    fn a_game_type_filter_keeps_or_leaves_out() {
        let within = |pattern: &str, game: &str, teams: bool| parse(&format!("{{ \"gametypefilter\" \"{pattern}\" }}"))[0].in_game_type(game, teams);
        assert!(within("", "dm", false) && parse("{ \"classname\" \"func_wall\" }")[0].in_game_type("dm", false));
        // Race's walls (aggressor), also in the time trials.
        assert!(!within("+race", "dm", false) && within("+race", "race", false) && within("+race", "cts", false));
        assert!(within("ctf,tdm", "tdm", true) && !within("ctf,tdm", "dom", true) && within("teams", "dom", true) && !within("teams", "dm", false));
        assert!(!within("-dm", "dm", false) && within("-dm", "ctf", true) && !within("-noteams", "lms", false));
    }

    #[test]
    fn keeps_complete_entities_before_an_error() {
        let entities = parse("{ \"classname\" \"a\" } { \"classname\" }");
        assert_eq!(entities.len(), 1);
    }
}
