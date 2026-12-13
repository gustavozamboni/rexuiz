#ifndef REXUIZ_RUST_OVERTIME_H
#define REXUIZ_RUST_OVERTIME_H

#include <stdbool.h>
#include <stdint.h>

enum rexuiz_overtime_result {
    REXUIZ_OVERTIME_KEEP = 0,
    REXUIZ_OVERTIME_ADD_TIMED_ROUND = 1,
    REXUIZ_OVERTIME_START_SUDDEN_DEATH = 2
};

/* Call after confirming a tie and giving the game mode first refusal. */
uint32_t rexuiz_overtime_check(float rounds_added, float round_limit, float round_minutes,
                             bool sudden_death_active);

#endif
