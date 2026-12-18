//! The map vote at a match's end (`client/map_vote.qc`): the server's
//! `NET_CSQC_MAPVOTE` entity lists the maps to choose from, their
//! pictures and the votes so far; a click on one (or its number key)
//! sends `impulse N` (the maps numbered from 1, "Don't care" last).
//!
//! The pictures are the client's own (`maps/NAME`, from its packages)
//! or, when it has none, asked of the server with `cmd mv_getpic SLOT`,
//! which sends the JPEG in a `NET_TE_CSQC_PICTURE` message
//! (`map_vote_picture_read`). The game's other source, downloading the
//! map's package (`curl --pak`) only for its picture, is left out.

use std::collections::HashMap;

/// `MAP_VOTE_COUNT` (`client-server/map_vote.qh`): at most this many
/// choices, "Don't care" included.
pub const COUNT: usize = 30;

/// One vote as the server sent it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MapVote {
    /// The game type voted for (`map_vote_gametype`).
    pub game_type: String,
    /// The maps, their picture names and packages, by slot; the last is
    /// "Don't care" when `abstain`.
    pub maps: Vec<(String, String, String)>,
    pub abstain: bool,
    /// Whether the votes are counted for everyone to see.
    pub detail: bool,
    /// The server time the vote ends at, seconds.
    pub timeout: f64,
    /// The slots still in the vote, a bit each.
    pub mask: i32,
    /// The votes by slot, as sent (0 without `detail`).
    pub votes: Vec<i32>,
    /// Your vote, a slot, or -1.
    pub own: i32,
    /// The pictures the server sent, by slot: JPEG bytes.
    pub jpegs: HashMap<usize, Vec<u8>>,
    /// The slots whose picture was asked of the server.
    pub asked: Vec<usize>,
}

/// One choice to show.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    /// The slot, numbered from 0; `impulse slot + 1` votes for it.
    pub slot: usize,
    /// The map's name, or "Don't care".
    pub name: String,
    /// The picture's name (empty for "Don't care").
    pub picture: String,
    /// The votes, when the server counts them for all.
    pub votes: Option<i32>,
    /// Your vote.
    pub own: bool,
}

impl MapVote {
    /// `map_vote_read`'s fields from one update of the entity.
    pub fn absorb(&mut self, e: &crate::csqc::Entity) {
        use crate::csqc::Value;
        let int = |name: &str| match e.get(name) {
            Some(Value::Int(n)) => Some(*n),
            _ => None,
        };
        let text = |name: String| match e.get(&name) {
            Some(Value::Text(t)) => Some(t.clone()),
            _ => None,
        };
        let sent = int("sendflags").unwrap_or(0);
        // `map_vote_init`: a new vote.
        if sent & 1 != 0 {
            let count = (int("map_vote_count").unwrap_or(0).max(0) as usize).min(COUNT);
            let timeout = match e.get("map_vote_timeout") {
                Some(Value::Float(t)) => f64::from(*t),
                Some(Value::Int(t)) => f64::from(*t),
                _ => 0.0,
            };
            *self = MapVote {
                game_type: text("map_vote_gametype".into()).unwrap_or_default(),
                abstain: int("map_vote_abstain").unwrap_or(0) != 0,
                detail: int("map_vote_detail").unwrap_or(0) != 0,
                timeout,
                mask: int("map_vote_maps_mask").unwrap_or(0),
                maps: (0..count)
                    .map(|i| {
                        let get = |what: &str| text(format!("map_vote_{what}[{i}]")).unwrap_or_default();
                        (get("maps"), get("pics"), get("paks"))
                    })
                    .collect(),
                votes: vec![0; count],
                own: -1,
                ..MapVote::default()
            };
        }
        // `map_vote_update_mask`: the maps left; the others' votes go.
        if sent & 2 != 0
            && let Some(mask) = int("map_vote_maps_mask")
        {
            self.mask = mask;
        }
        // `map_vote_update_votes`: the counts, and your vote (+ 1).
        if sent & 4 != 0 {
            for (i, votes) in self.votes.iter_mut().enumerate() {
                *votes = int(&format!("map_vote_votes[{i}]")).unwrap_or(0);
            }
            self.own = int("map_vote_ownvote").map_or(-1, |n| n - 1);
        }
    }

    /// The choices still in the vote, in their order; "Don't care" last
    /// when the vote has it.
    pub fn choices(&self) -> Vec<Choice> {
        let last = self.maps.len().saturating_sub(1);
        (0..self.maps.len())
            .filter(|&i| self.mask & (1 << i) != 0)
            .map(|i| {
                let dont_care = self.abstain && i == last;
                Choice {
                    slot: i,
                    name: if dont_care { "Don't care".to_string() } else { self.maps[i].0.clone() },
                    picture: if dont_care { String::new() } else { self.maps[i].1.clone() },
                    votes: self.detail.then(|| self.votes[i]),
                    own: self.own == i as i32,
                }
            })
            .collect()
    }

    /// Whole seconds left at server time `now` (`map_vote_draw`).
    pub fn seconds_left(&self, now: f64) -> i32 {
        (self.timeout - now).max(0.0).ceil() as i32
    }

    /// The `impulse` command voting for `slot`.
    pub fn vote_command(slot: usize) -> String {
        format!("impulse {}", slot + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::csqc::{Entity, Value};

    fn entity(fields: &[(&str, Value)]) -> Entity {
        Entity { kind: 13, fields: fields.iter().map(|(n, v)| (n.to_string(), v.clone())).collect() }
    }

    #[test]
    fn votes_follow_the_servers_updates() {
        let mut vote = MapVote::default();
        vote.absorb(&entity(&[
            ("sendflags", Value::Int(1 | 4)),
            ("map_vote_gametype", Value::Text("dm".into())),
            ("map_vote_count", Value::Int(3)),
            ("map_vote_abstain", Value::Int(1)),
            ("map_vote_detail", Value::Int(1)),
            ("map_vote_timeout", Value::Float(130.0)),
            ("map_vote_maps_mask", Value::Int(0b111)),
            ("map_vote_maps[0]", Value::Text("aggressor".into())),
            ("map_vote_pics[0]", Value::Text("maps/aggressor".into())),
            ("map_vote_paks[0]", Value::Text(String::new())),
            ("map_vote_maps[1]", Value::Text("toxic".into())),
            ("map_vote_pics[1]", Value::Text("maps/toxic".into())),
            ("map_vote_paks[1]", Value::Text("toxic.pk3".into())),
            ("map_vote_maps[2]", Value::Text(String::new())),
            ("map_vote_pics[2]", Value::Text(String::new())),
            ("map_vote_paks[2]", Value::Text(String::new())),
            ("map_vote_votes[0]", Value::Int(2)),
            ("map_vote_votes[1]", Value::Int(0)),
            ("map_vote_votes[2]", Value::Int(1)),
            ("map_vote_ownvote", Value::Int(0)),
        ]));
        let choices = vote.choices();
        assert_eq!(choices.iter().map(|c| (c.name.as_str(), c.votes, c.own)).collect::<Vec<_>>(), [("aggressor", Some(2), false), ("toxic", Some(0), false), ("Don't care", Some(1), false)]);
        assert_eq!((vote.seconds_left(120.2), vote.seconds_left(131.0)), (10, 0));
        // Your vote for toxic; then aggressor leaves the vote.
        vote.absorb(&entity(&[("sendflags", Value::Int(4)), ("map_vote_votes[0]", Value::Int(2)), ("map_vote_votes[1]", Value::Int(1)), ("map_vote_votes[2]", Value::Int(1)), ("map_vote_ownvote", Value::Int(2))]));
        assert!(vote.choices()[1].own);
        vote.absorb(&entity(&[("sendflags", Value::Int(2)), ("map_vote_maps_mask", Value::Int(0b110))]));
        assert_eq!(vote.choices().iter().map(|c| c.slot).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(MapVote::vote_command(1), "impulse 2");
    }
}
