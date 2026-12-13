#ifndef REXUIZ_RUST_MATCH_FLOW_H
#define REXUIZ_RUST_MATCH_FLOW_H

#include <stdbool.h>
#include <stdint.h>

enum rexuiz_match_action {
    REXUIZ_MATCH_CONTINUE = 0,
    REXUIZ_MATCH_START_OVERTIME = 1,
    REXUIZ_MATCH_FINISH = 2
};

/* Regulation has expired and the game-mode veto has been evaluated. */
uint32_t rexuiz_match_expiry_check(bool overtime_allowed, bool scores_tied);

/* Absolute game times are in seconds. A zero deadline means inactive. */
uint32_t rexuiz_sudden_death_check(float now, float deadline, bool scores_tied);

#endif
