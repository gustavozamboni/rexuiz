#ifndef REXUIZ_RUST_WARMUP_H
#define REXUIZ_RUST_WARMUP_H

#include <stdint.h>

/* Compare an active warmup with its configured deadline. Returns 0 or 1. */
uint32_t rexuiz_warmup_check(float now, float warmup_limit_seconds,
                            float match_limit_minutes);

#endif
