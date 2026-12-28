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

/// `score_field_compare`: one field's say in a comparison so far,
/// `previous` (x: the difference, positive when the first player ranks
/// first; y: the priority that decided it). A field that does not sort,
/// sorts at a lower priority than the one that decided, or is equal
/// changes nothing; otherwise it decides at its priority, 0 being worst
/// for times.
pub fn field_compare(first: f32, second: f32, flags: f32, previous: [f32; 3]) -> [f32; 3] {
    let mut previous = previous;
    let priority = bitand(flags, FLAG_SORT_PRIO_MASK);
    // `fieldflags & SCORE_FLAG_SORT_PRIO_MASK < previous_y`: QuakeC's `&`
    // binds tighter than `<`.
    if priority == 0.0 || priority < previous[1] || first == second {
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

    const PRIMARY: f32 = 8.0;
    const SECONDARY: f32 = 4.0;

    #[test]
    fn the_primary_field_decides_first() {
        // Frags (primary) against deaths (secondary, lower is better).
        let fields = |a: [f32; 2], b: [f32; 2]| [(a[0], b[0], PRIMARY), (a[1], b[1], SECONDARY + 1.0)].into_iter();
        assert_eq!(compare_players(fields([10.0, 5.0], [7.0, 0.0])), 3.0);
        // A tie on frags: fewer deaths first.
        assert_eq!(compare_players(fields([10.0, 5.0], [10.0, 2.0])), -3.0);
        assert_eq!(compare_players(fields([10.0, 2.0], [10.0, 2.0])), 0.0);
        // A secondary field before the primary is overruled by it.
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
