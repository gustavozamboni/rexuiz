# Match rules in Rust

`health.rs` holds the health and armour arithmetic of `server/player.qc`
(`player_calc_rot_regen`, `player_damage`'s armour split), and
`damage.rs` who may hurt whom and the Tenacity buff's share, bit for bit
QuakeC's. The Rust server runs it in place of the QuakeC functions (see
[its README](../rust-server/README.md), "The game's rules in Rust"), and
the viewer's offline game uses it too. The crate is a C library for
DarkPlacesRM and a Rust library for those two.

From the root, `cargo test --workspace --locked` checks the Rust rules on
Linux, macOS or Windows. `cargo build --workspace --release --locked`
produces the system's native library in `target/release/`:
`librexuiz_game.so` on Linux, `librexuiz_game.dylib` on macOS,
`rexuiz_game.dll` on Windows. Use one of the DarkPlacesRM process's
architecture.
On Linux, `make -C rust-game check` also checks the C interface.

To compare decisions in game, rebuild the DarkPlacesRM server and
`progs.dat` from the modified sources. Then start the server binary with
`-rust-gameplay-library <absolute-path>`. The library is in
`target/release/` after the Cargo build, and in `rust-game/target/` after
`make -C rust-game`.

The log shows the first match for each result and the first mismatch on
each map. For the clock, `0` means the match goes on, `1` that the limit is
reached and `2` that an end was forced. For overtime, `0` keeps the state,
`1` adds a timed period and `2` starts sudden death.

In comparison mode, QuakeC provides the result the game uses. Add
`-rust-gameplay-authority` to use the Rust decisions. The old names
`-rust-clock-library` and `-rust-clock-authority` are still accepted.
The server uses the QuakeC result if the library or the symbol is missing,
or if the result is invalid for the rule.

## Server customisation

The following variables can be set in `server.cfg` or in the admin console.
The value `0` gives the decision back to QuakeC for that rule and keeps the
comparison log if Rust is loaded. The value `1` lets the
`-rust-gameplay-authority` option select the Rust decision. All these
variables default to `1`.

| Variable | Decision driven by Rust |
| --- | --- |
| `sv_rust_clock` | Time limit and forced end |
| `sv_rust_overtime` | Timed overtime or switch to sudden death |
| `sv_rust_match_flow` | Outcome at the end of regulation time or sudden death |
| `sv_rust_warmup` | Automatic end of warmup |

The game cvars remain the source of configuration. Mode-specific rules keep
priority over the generic logic. Announcements, translations and transition
effects stay in `1vs1` and the data packs.

On a test server, `g_dm_timelimit` sets the duration in minutes for
deathmatch. `g_timelimit_overtimes` sets the number of periods and
`g_timelimit_overtime` their duration in minutes. The `endmatch` command
lets you try the forced end.

For warmup, `g_warmup` enables the mode and `g_warmup_limit` picks its
duration in seconds. A negative value leaves warmup without a limit. The
value `0` inherits the positive match limit, expressed in minutes.
