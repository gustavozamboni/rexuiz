#[repr(u32)]
enum OvertimeResult {
    Keep = 0,
    AddTimedRound = 1,
    StartSuddenDeath = 2,
}

#[no_mangle]
/// Choose the next overtime stage after the game-mode hook declines to handle
/// an expired, tied match. Preserve the existing nonzero-duration setting.
pub extern "C" fn rexuiz_overtime_check(
    rounds_added: f32,
    round_limit: f32,
    round_minutes: f32,
    sudden_death_active: bool,
) -> u32 {
    let result = if rounds_added >= 0.0 && rounds_added < round_limit && round_minutes != 0.0 {
        OvertimeResult::AddTimedRound
    } else if sudden_death_active {
        OvertimeResult::Keep
    } else {
        OvertimeResult::StartSuddenDeath
    };

    result as u32
}
