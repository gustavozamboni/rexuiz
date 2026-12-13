#[no_mangle]
/// Return 1 when the active warmup must end automatically, otherwise 0.
/// A negative warmup limit is unlimited. Zero inherits a positive match
/// limit, converting its minutes to the game clock's seconds.
pub extern "C" fn rexuiz_warmup_check(
    now: f32,
    warmup_limit_seconds: f32,
    match_limit_minutes: f32,
) -> u32 {
    let elapsed = if warmup_limit_seconds > 0.0 {
        now >= warmup_limit_seconds
    } else {
        warmup_limit_seconds == 0.0
            && match_limit_minutes > 0.0
            && now >= match_limit_minutes * 60.0
    };

    u32::from(elapsed)
}
