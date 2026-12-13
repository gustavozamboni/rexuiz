CARGO ?= cargo
BUILD_DIR ?= target

.PHONY: all check

all:
	$(CARGO) build --locked --release --package rexuiz-engine --target-dir "$(BUILD_DIR)"

check:
	$(CARGO) test --locked --package rexuiz-engine --target-dir "$(BUILD_DIR)"
