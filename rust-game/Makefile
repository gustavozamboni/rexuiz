RUSTC ?= rustc
BUILD_DIR ?= target

.PHONY: all check

all: $(BUILD_DIR)/librexuiz_game.so

$(BUILD_DIR):
	mkdir -p "$@"

$(BUILD_DIR)/librexuiz_game.so: lib.rs clock.rs match_flow.rs overtime.rs warmup.rs | $(BUILD_DIR)
	$(RUSTC) --edition=2021 --crate-name rexuiz_game --crate-type cdylib \
		-C panic=abort "$<" -o "$@"

$(BUILD_DIR)/check: check.c clock.h match_flow.h overtime.h warmup.h $(BUILD_DIR)/librexuiz_game.so
	$(CC) $(CPPFLAGS) $(CFLAGS) -std=c11 -Wall -Wextra -Werror check.c \
		$(LDFLAGS) -L"$(BUILD_DIR)" -Wl,-rpath,'$$ORIGIN' -lrexuiz_game -o "$@"

check: $(BUILD_DIR)/check
	"$(BUILD_DIR)/check"
