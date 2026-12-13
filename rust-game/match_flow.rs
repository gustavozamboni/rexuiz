#[repr(u32)]
enum MatchAction {
    Continue = 0,
    StartOvertime = 1,
    Finish = 2,
}

#[no_mangle]
/// Decide what to do when the regulation clock expires. The game mode supplies
/// its overtime veto, and the scoreboard supplies whether the leaders are tied.
pub extern "C" fn rexuiz_match_expiry_check(overtime_allowed: bool, scores_tied: bool) -> u32 {
    if overtime_allowed && scores_tied {
        MatchAction::StartOvertime as u32
    } else {
        MatchAction::Finish as u32
    }
}

#[no_mangle]
/// End an active sudden death when a leader emerges or the deadline is reached.
/// A zero deadline means that sudden death is inactive.
pub extern "C" fn rexuiz_sudden_death_check(now: f32, deadline: f32, scores_tied: bool) -> u32 {
    if deadline != 0.0 && (now >= deadline || !scores_tied) {
        MatchAction::Finish as u32
    } else {
        MatchAction::Continue as u32
    }
}
