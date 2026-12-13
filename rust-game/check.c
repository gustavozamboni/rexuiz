#include "clock.h"
#include "match_flow.h"
#include "overtime.h"
#include "warmup.h"

#include <stdio.h>
#include <stdlib.h>

int main(void)
{
    const struct {
        const char *description;
        float now;
        float start;
        float limit;
        bool warmup;
        uint32_t expected;
    } cases[] = {
        {"before the deadline", 69.5f, 10.0f, 60.0f, false, REXUIZ_CLOCK_CONTINUES},
        {"at the deadline", 70.0f, 10.0f, 60.0f, false, REXUIZ_CLOCK_EXPIRED},
        {"after the deadline", 71.0f, 10.0f, 60.0f, false, REXUIZ_CLOCK_EXPIRED},
        {"no time limit", 100.0f, 10.0f, 0.0f, false, REXUIZ_CLOCK_CONTINUES},
        {"deadline rounds to the start tick", 16777216.0f, 16777216.0f, 0.25f, false, REXUIZ_CLOCK_CONTINUES},
        {"zero absolute deadline", 0.5f, -1.0f, 1.0f, false, REXUIZ_CLOCK_CONTINUES},
        {"still warming up", 100.0f, 10.0f, 60.0f, true, REXUIZ_CLOCK_CONTINUES},
        {"forced end during warmup", 12.0f, 10.0f, -1.0f, true, REXUIZ_CLOCK_FORCED_END},
    };
    const struct {
        const char *description;
        float rounds_added;
        float round_limit;
        float round_minutes;
        bool sudden_death_active;
        uint32_t expected;
    } overtime_cases[] = {
        {"first timed round", 0, 1, 0.5f, false, REXUIZ_OVERTIME_ADD_TIMED_ROUND},
        {"timed rounds exhausted", 1, 1, 0.5f, false, REXUIZ_OVERTIME_START_SUDDEN_DEATH},
        {"timed rounds disabled", -1, 1, 0.5f, false, REXUIZ_OVERTIME_START_SUDDEN_DEATH},
        {"timed round with no duration", 0, 1, 0, false, REXUIZ_OVERTIME_START_SUDDEN_DEATH},
        {"sudden death already running", 1, 1, 0.5f, true, REXUIZ_OVERTIME_KEEP},
        {"existing timed round priority", 0, 1, 0.5f, true, REXUIZ_OVERTIME_ADD_TIMED_ROUND},
        {"legacy nonzero negative duration", 0, 1, -0.5f, false, REXUIZ_OVERTIME_ADD_TIMED_ROUND},
    };
    const struct {
        bool allowed;
        bool tied;
        uint32_t expected;
    } expiry_cases[] = {
        {true, true, REXUIZ_MATCH_START_OVERTIME},
        {true, false, REXUIZ_MATCH_FINISH},
        {false, true, REXUIZ_MATCH_FINISH},
        {false, false, REXUIZ_MATCH_FINISH},
    };
    const struct {
        float now;
        float deadline;
        bool tied;
        uint32_t expected;
    } sudden_death_cases[] = {
        {30, 0, false, REXUIZ_MATCH_CONTINUE},
        {29, 30, true, REXUIZ_MATCH_CONTINUE},
        {29, 30, false, REXUIZ_MATCH_FINISH},
        {30, 30, true, REXUIZ_MATCH_FINISH},
    };
    const struct {
        float now;
        float warmup_seconds;
        float match_minutes;
        uint32_t expected;
    } warmup_cases[] = {
        {5, 6, 0.01f, 0},
        {6, 6, 10, 1},
        {29.99f, 0, 0.5f, 0},
        {30, 0, 0.5f, 1},
        {60, 0, 0, 0},
        {60, 0, -1, 0},
        {60, -1, 0.5f, 0},
    };

    for (size_t i = 0; i < sizeof(cases) / sizeof(cases[0]); ++i) {
        const uint32_t actual = rexuiz_clock_check(
            cases[i].now, cases[i].start, cases[i].limit, cases[i].warmup);
        if (actual != cases[i].expected) {
            fprintf(stderr, "Clock check failed: %s\n", cases[i].description);
            return EXIT_FAILURE;
        }
    }

    for (size_t i = 0; i < sizeof(overtime_cases) / sizeof(overtime_cases[0]); ++i) {
        const uint32_t actual = rexuiz_overtime_check(
            overtime_cases[i].rounds_added, overtime_cases[i].round_limit,
            overtime_cases[i].round_minutes, overtime_cases[i].sudden_death_active);
        if (actual != overtime_cases[i].expected) {
            fprintf(stderr, "Overtime check failed: %s\n", overtime_cases[i].description);
            return EXIT_FAILURE;
        }
    }

    for (size_t i = 0; i < sizeof(expiry_cases) / sizeof(expiry_cases[0]); ++i) {
        if (rexuiz_match_expiry_check(expiry_cases[i].allowed, expiry_cases[i].tied)
                != expiry_cases[i].expected) {
            fprintf(stderr, "Regulation expiry check failed: case %zu\n", i);
            return EXIT_FAILURE;
        }
    }

    for (size_t i = 0; i < sizeof(sudden_death_cases) / sizeof(sudden_death_cases[0]); ++i) {
        if (rexuiz_sudden_death_check(sudden_death_cases[i].now, sudden_death_cases[i].deadline,
                                    sudden_death_cases[i].tied) != sudden_death_cases[i].expected) {
            fprintf(stderr, "Sudden death check failed: case %zu\n", i);
            return EXIT_FAILURE;
        }
    }

    for (size_t i = 0; i < sizeof(warmup_cases) / sizeof(warmup_cases[0]); ++i) {
        if (rexuiz_warmup_check(warmup_cases[i].now, warmup_cases[i].warmup_seconds,
                               warmup_cases[i].match_minutes) != warmup_cases[i].expected) {
            fprintf(stderr, "Warmup check failed: case %zu\n", i);
            return EXIT_FAILURE;
        }
    }

    puts("Rust C ABI: clock, overtime, match transitions and warmup checks passed");
    return EXIT_SUCCESS;
}
