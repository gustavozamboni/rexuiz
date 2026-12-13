#ifndef REXUIZ_RUST_CLOCK_H
#define REXUIZ_RUST_CLOCK_H

#include <stdbool.h>
#include <stdint.h>

enum rexuiz_clock_result {
    REXUIZ_CLOCK_CONTINUES = 0,
    REXUIZ_CLOCK_EXPIRED = 1,
    REXUIZ_CLOCK_FORCED_END = 2
};

/* All times are in game seconds. Overtime is decided by the caller. */
uint32_t rexuiz_clock_check(float now, float match_start, float time_limit, bool warmup);

#endif
