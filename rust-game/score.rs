//! The scores' order (`server/score.qc`): which of two players ranks
//! first, comparing their score fields by priority. As in
//! [`crate::health`], every result is QuakeC's, bit for bit.

use crate::quakec::bitand;

/// `SCORE_FILEDS_MAX` (sic): the score fields per player.
pub const FIELDS: usize = 20;
/// `SCORE_TEAM_FIELDS_MAX`: the score fields per team.
pub const TEAM_FIELDS: usize = 2;
/// Score field flags (`client-server/score.qh`).
pub const FLAG_LOWER_IS_BETTER: i32 = 1;
pub const FLAG_SORT_PRIO_MASK: i32 = 12;
/// `SCORE_FLAG_ZERO_IS_WORST`, which is `SCORE_FLAG_TIME`.
pub const FLAG_ZERO_IS_WORST: i32 = 64;
/// The priorities under [`FLAG_SORT_PRIO_MASK`].
pub const FLAG_SORT_PRIO_PRIMARY: i32 = 8;
pub const FLAG_SORT_PRIO_SECONDARY: i32 = 4;

/// Whether a field with `flags` goes in part `part` of a status string
/// (`score_player_string`, `score_team_string`): 0 the primary fields,
/// 1 the secondary, 2 the others. `short` (0 to 2) leaves out the
/// parts from `2 - short + 1` on: 2 keeps only the primary.
pub fn status_part(flags: f32, part: usize, short: f32) -> bool {
    let prio = bitand(flags, FLAG_SORT_PRIO_MASK);
    match part {
        0 => prio == FLAG_SORT_PRIO_PRIMARY as f32,
        1 => short < 2.0 && prio == FLAG_SORT_PRIO_SECONDARY as f32,
        _ => short < 1.0 && prio != FLAG_SORT_PRIO_PRIMARY as f32 && prio != FLAG_SORT_PRIO_SECONDARY as f32,
    }
}

/// `score_field_compare`: one field's say in a comparison so far,
/// `previous` (x: the difference, positive when the first player ranks
/// first; y: the priority that decided it). A field that does not sort
/// or is equal changes nothing; otherwise it decides, 0 being worst for
/// times.
pub fn field_compare(first: f32, second: f32, flags: f32, previous: [f32; 3]) -> [f32; 3] {
    let mut previous = previous;
    let priority = bitand(flags, FLAG_SORT_PRIO_MASK);
    // `fieldflags & SCORE_FLAG_SORT_PRIO_MASK < previous_y` compiles as
    // `fieldflags & (12 < previous_y)`, never true for a priority (12 at
    // most): a later field decides over an earlier one, whatever their
    // priorities. Kept so, for the servers to rank players alike.
    let below = i32::from((FLAG_SORT_PRIO_MASK as f32) < previous[1]);
    if priority == 0.0 || bitand(flags, below) != 0.0 || first == second {
        return previous;
    }
    previous[1] = priority;
    if bitand(flags, FLAG_ZERO_IS_WORST) != 0.0 {
        if first == 0.0 {
            previous[0] = -1.0;
            return previous;
        } else if second == 0.0 {
            previous[0] = 1.0;
            return previous;
        }
    }
    previous[0] = if bitand(flags, FLAG_LOWER_IS_BETTER) != 0.0 { second - first } else { first - second };
    previous
}

/// `score_compare_players`, `score_compare_teams`: positive when the
/// first player (or team) ranks first, negative when the second does, 0
/// for a tie, from each field's values (first, second) and flags in
/// order.
pub fn compare_players(fields: impl Iterator<Item = (f32, f32, f32)>) -> f32 {
    fields.fold([0.0; 3], |result, (first, second, flags)| field_compare(first, second, flags, result))[0]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_strings_take_fields_by_priority() {
        let parts = |flags: f32, short: f32| [0, 1, 2].map(|p| status_part(flags, p, short));
        assert_eq!(parts(8.0 + 1.0, 2.0), [true, false, false]);
        assert_eq!(parts(4.0, 2.0), [false, false, false]);
        assert_eq!(parts(4.0, 1.0), [false, true, false]);
        assert_eq!(parts(0.0, 1.0), [false, false, false]);
        assert_eq!(parts(64.0, 0.0), [false, false, true]);
        assert_eq!(parts(12.0, 0.0), [false, false, true]);
    }

    const PRIMARY: f32 = 8.0;
    const SECONDARY: f32 = 4.0;

    #[test]
    fn the_last_field_that_differs_decides() {
        // Frags (primary), then deaths (secondary, lower is better).
        let fields = |a: [f32; 2], b: [f32; 2]| [(a[0], b[0], PRIMARY), (a[1], b[1], SECONDARY + 1.0)].into_iter();
        assert_eq!(compare_players(fields([10.0, 5.0], [7.0, 0.0])), -5.0);
        // A tie on frags: fewer deaths first.
        assert_eq!(compare_players(fields([10.0, 5.0], [10.0, 2.0])), -3.0);
        assert_eq!(compare_players(fields([10.0, 2.0], [10.0, 2.0])), 0.0);
        // The games register their primary field last, which decides.
        let fields = [(1.0, 9.0, SECONDARY), (5.0, 4.0, PRIMARY)].into_iter();
        assert_eq!(compare_players(fields), 1.0);
    }

    #[test]
    fn fields_that_do_not_sort_or_time_zero() {
        assert_eq!(compare_players([(1.0, 9.0, 2.0)].into_iter()), 0.0);
        // A time of 0 is the worst.
        let time = PRIMARY + FLAG_ZERO_IS_WORST as f32 + 1.0;
        assert_eq!(compare_players([(0.0, 90.0, time)].into_iter()), -1.0);
        assert_eq!(compare_players([(80.0, 0.0, time)].into_iter()), 1.0);
        assert_eq!(compare_players([(80.0, 90.0, time)].into_iter()), 10.0);
    }
}
