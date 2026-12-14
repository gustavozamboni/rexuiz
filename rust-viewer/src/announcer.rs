//! The announcer's voice for you (`announce` in `server/announce.qc`):
//! kill sprees, `botlike`, airshots, and the rifle's head shots and hits
//! on flying players (`awesome`). Each line plays with
//! `sound_play2` (to you alone, `ATTN_NONE`), unless another played less
//! than 0.8 s ago (`announcetime`). The extra lines
//! (`sv_announcer_extra_*`: first blood, double kill, push and melee
//! frags) are empty by default and not played; `g_announcer_print 0`
//! prints nothing.

/// `sv_player_killcount_<n>_announce_sound` by default (`cfg/player.in`).
const SPREES: [(u32, &str); 7] = [
    (3, "announcer/male/03kills.wav"),
    (5, "announcer/male/05kills.wav"),
    (10, "announcer/male/10kills.wav"),
    (15, "announcer/male/15kills.wav"),
    (20, "announcer/male/20kills.wav"),
    (25, "announcer/male/25kills.wav"),
    (30, "announcer/male/30kills.wav"),
];

/// `player_obituary`: said to a player whose suicide brings their score
/// to -5.
const BOTLIKE: &str = "announcer/male/botlike.wav";

/// Every line it may say, to load with the map.
pub const SOUNDS: &[&str] = &[
    "announcer/male/03kills.wav",
    "announcer/male/05kills.wav",
    "announcer/male/10kills.wav",
    "announcer/male/15kills.wav",
    "announcer/male/20kills.wav",
    "announcer/male/25kills.wav",
    "announcer/male/30kills.wav",
    BOTLIKE,
    "announcer/male/airshot.wav",
    "announcer/male/electrobitch.wav",
    "announcer/male/headshot.wav",
    "announcer/male/awesome.wav",
];

/// Your announcer state.
#[derive(Debug, Clone, Default)]
pub struct Announcer {
    /// `announcetime`: no line until then, in seconds of the caller's
    /// clock.
    until: f32,
    /// `killcount`: your frags since you last died.
    pub killcount: u32,
}

impl Announcer {
    /// `announce`: the line to play now, if none played in the last 0.8 s.
    pub fn announce(&mut self, now: f32, sound: &'static str) -> Option<&'static str> {
        if now > self.until {
            self.until = now + 0.8;
            Some(sound)
        } else {
            None
        }
    }

    /// `player_obituary` for your frag of another player: one more in the
    /// spree, which may have its line.
    pub fn frag(&mut self, now: f32) -> Option<&'static str> {
        self.killcount += 1;
        let sound = SPREES.iter().find(|(n, _)| *n == self.killcount)?.1;
        self.announce(now, sound)
    }

    /// `player_obituary` for your death: the spree ends; a suicide that
    /// leaves `score` at -5 says you play like a bot.
    pub fn died(&mut self, now: f32, suicide: bool, score: i32) -> Option<&'static str> {
        self.killcount = 0;
        if suicide && score == -5 { self.announce(now, BOTLIKE) } else { None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprees_speak_at_their_counts_and_end_with_a_death() {
        let mut a = Announcer::default();
        let said: Vec<Option<&str>> = (0..5).map(|i| a.frag(i as f32 * 2.0)).collect();
        assert_eq!(said, [None, None, Some("announcer/male/03kills.wav"), None, Some("announcer/male/05kills.wav")]);
        assert_eq!(a.died(20.0, false, 5), None);
        assert_eq!(a.killcount, 0);
        assert_eq!((0..3).filter_map(|i| a.frag(30.0 + i as f32)).count(), 1);
    }

    #[test]
    fn a_line_waits_for_the_last_to_be_older_than_0_8_s() {
        let mut a = Announcer::default();
        assert!(a.announce(1.0, "x").is_some());
        assert!(a.announce(1.8, "x").is_none());
        assert!(a.announce(1.81, "x").is_some());
    }

    #[test]
    fn the_fifth_suicide_point_is_botlike() {
        let mut a = Announcer::default();
        assert_eq!(a.died(1.0, true, -4), None);
        assert_eq!(a.died(2.0, false, -5), None);
        assert_eq!(a.died(3.0, true, -5), Some(BOTLIKE));
    }
}
