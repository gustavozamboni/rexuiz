#[repr(u32)]
enum ClockResult {
    Continues = 0,
    Expired = 1,
    ForcedEnd = 2,
}

#[no_mangle]
/// Evaluate the configured time limit in seconds. A negative limit is an
/// administrator's request to end the match, including during warmup.
pub extern "C" fn rexuiz_clock_check(
    now: f32,
    match_start: f32,
    time_limit: f32,
    warmup: bool,
) -> u32 {
    let deadline = match_start + time_limit;
    let result = if time_limit < 0.0 {
        ClockResult::ForcedEnd
    } else if time_limit > 0.0 && !warmup && now > match_start && deadline != 0.0 && now >= deadline {
        ClockResult::Expired
    } else {
        ClockResult::Continues
    };

    result as u32
}
