//! Deterministic gameplay decisions shared with the Rexuiz server.
//!
//! The engine and the game modes supply configuration and state for each call.
//! This library returns decisions without changing cvars, entities, or the map.

pub mod buffs;
mod clock;
pub mod damage;
pub mod health;
pub mod quakec;
pub mod score;
mod match_flow;
mod overtime;
mod warmup;

#[cfg(test)]
mod tests {
    use super::{clock, match_flow, overtime, warmup};

    #[test]
    fn clock_keeps_the_c_result_codes() {
        assert_eq!(clock::rexuiz_clock_check(69.0, 10.0, 60.0, false), 0);
        assert_eq!(clock::rexuiz_clock_check(70.0, 10.0, 60.0, false), 1);
        assert_eq!(clock::rexuiz_clock_check(20.0, 10.0, -1.0, true), 2);
    }

    #[test]
    fn overtime_depends_on_the_server_configuration() {
        assert_eq!(overtime::rexuiz_overtime_check(0.0, 1.0, 2.0, false), 1);
        assert_eq!(overtime::rexuiz_overtime_check(1.0, 1.0, 2.0, false), 2);
        assert_eq!(overtime::rexuiz_overtime_check(1.0, 1.0, 2.0, true), 0);
    }

    #[test]
    fn match_transitions_respect_mode_rules_and_ties() {
        assert_eq!(match_flow::rexuiz_match_expiry_check(true, true), 1);
        assert_eq!(match_flow::rexuiz_match_expiry_check(false, true), 2);
        assert_eq!(match_flow::rexuiz_sudden_death_check(5.0, 6.0, true), 0);
        assert_eq!(match_flow::rexuiz_sudden_death_check(5.0, 6.0, false), 2);
    }

    #[test]
    fn inherited_warmup_limit_is_in_minutes() {
        assert_eq!(warmup::rexuiz_warmup_check(29.0, 0.0, 0.5), 0);
        assert_eq!(warmup::rexuiz_warmup_check(30.0, 0.0, 0.5), 1);
        assert_eq!(warmup::rexuiz_warmup_check(30.0, -1.0, 0.5), 0);
    }
}
