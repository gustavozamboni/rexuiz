# Rexuiz

## Porting target

- Gradually port the QuakeC rules and the DarkPlacesRM engine to Rust.
  Linux Mint 22.3 x86_64 is the primary validation platform.
- `origin` points to `gustavozamboni/rexuiz` and `upstream` to
  `kasymovga/rexuiz`. Preserve local work and the submodules' revisions.
  Ask for approval before a merge, a rebase or a push.
- `rust-game/` holds the game rules, `rust-assets/` the engine's formats
  and functions shared by `rust-viewer/` and `rust-server/`. `1vs1/` and `DarkPlacesRM/` remain the behaviour references
  during the port.

## Comment and preserve customisation

- Document every exported Rust interface, with its units, return codes,
  optional inputs and memory guarantees at the C boundary.
- Comment the priorities between rules, sentinel values, inherited
  roundings and any compatibility behaviour that cannot be read from the
  code.
- Keep the existing cvars, scripts, PK3s, translations and mode hooks.
  Document new settings, their default values and how to disable a Rust
  rule independently of the others during the transition.
- Pass the parameters and the game state to the Rust functions. Keep side
  effects and configurable decisions separate from testable computations.
- Write code comments and documentation in English.

## Validation

- On Linux, macOS and Windows, use `cargo test --workspace --locked` and
  `cargo build --workspace --release --locked`. On Linux, add
  `make -C rust-game check` to check the C interface.
- Pick a Rust library matching the system and architecture of the
  DarkPlacesRM process. Keep the sizes and alignment of the C interface
  compatible across platforms. Distinguish a native validation from a
  cross-compilation in the report.
- For a migrated rule, check the reference result, an edge case, the
  comparison mode and the Rust mode. Check the fallback to the historical
  path when the module is missing or its result is invalid.
- For an engine change, check a real case on top of the unit tests, for
  example loading a map from a custom PK3.
- Build the game and engine sources in an isolated space. The main Makefile
  downloads files and produces artifacts in the sources. Keep binaries and
  generated test data out of Git changes.
- Use a temporary profile and a loopback server for trials. State the tests
  run and the validations still pending.
