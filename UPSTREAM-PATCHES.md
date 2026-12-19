# Upstream patches

The Rust client and server follow the original Rexuiz code, which keeps
changing. Each upstream change is reviewed here: whether it reaches the
Rust code on its own, needs porting, or does not apply.

`tools/upstream-patches.sh` fetches the upstream repositories (without
moving the pinned submodules) and lists the commits made since the
revisions reviewed below. After a review, record the decisions and move
the "Reviewed up to" revisions forward.

## How a change reaches the Rust code

- **Server game code** (`1vs1/qcsrc/server`, `qcsrc/client-server` run on
  the server): the Rust server runs Rexuiz's compiled `progs.dat` as it
  is, so these changes arrive with the game data. Only new engine
  functions (builtins), fields or cvars they use need porting in
  `rust-server`.
- **Client game code** (`qcsrc/client`, `qcsrc/client-server` predicted on
  the client) and the menus: ported by hand in `rust-viewer` (prediction
  in `player.rs` and `predict.rs`, CSQC messages in `csqc.rs`, HUD).
- **Engine** (`DarkPlacesRM`): ported by hand where it touches the
  protocol, file formats, rendering rules or builtins; its platform layer
  (SDL, OpenGL, sound back ends) does not apply.
- **Game data** (`rexdlc`, PK3s): read as they are.

## Reviewed up to

| Repository | Revision | Date |
|---|---|---|
| kasymovga/rexuiz (`upstream/master`) | ffee853 | 2026-12-18 |
| kasymovga/1vs1 (`origin/master`) | ceb99526 | 2026-12-18 |
| kasymovga/DarkPlacesRM (`origin/master`) | 8b18516d | 2026-12-13 |
| kasymovga/rexdlc (`origin/master`) | e0e877a | 2026-10-25 |

The submodules stay pinned at their earlier revisions (1vs1 ce578a06,
DarkPlacesRM 36c24de1), with local edits; reviewing a patch does not
move them.

## Decisions

### 2026-12-19: rexuiz ffee853 ("update", 2026-12-18)

It moves 1vs1 from ce578a06 to ceb99526 (22 commits) and DarkPlacesRM
from 36c24de1 to 8b18516d (8 commits).

| Patch | What | Decision |
|---|---|---|
| 1vs1 2e155843, b5676a48, 51169d4e, 46a6e0a6 | Race times at 125 per second (`TIME_FACTOR` 125, three decimals), split timer, CTS table | Already handled: `csqc::Race` decodes 125 per second on the new game code, 100 on older servers. |
| 1vs1 47688379 | Fewer race messages (`RACE_NET_UNUSED`) | Already handled: code 4 still read for older servers. |
| 1vs1 c785f319 | `g_waterfriction_use_waterlevel` | Already ported (prediction's water friction). |
| 1vs1 cc61fac8, c6056361 | Skimming velocity kept for button impacts in `physics_move` | Not applicable yet: the Rust physics does not port skimming (`player.rs`). Port with skimming. |
| 1vs1 d7ce43c4 | Explosions with triggered movable objects: `findradius` with a chain field (`vm_findradius_field`, #22) | Already supported: the Rust server's `findradius` takes the optional chain field. |
| 1vs1 2b8b624a, 8f2630f0 | `target_speed` | Server game code: arrives with `progs.dat`. |
| 1vs1 620e5903, e6d54ff6, 8a55c515, ceb99526 | Bot navigation | Server game code: arrives with `progs.dat`. |
| 1vs1 dd41d207, 332cb514, 4439836c, d174357f, 149120be, d1ff7aea | Race roles, spawns, ghosts, records, `merge_map_records` | Server game code: arrives with `progs.dat`. |
| 1vs1 a386c1dd | Racetrack time limit in the campaign | Menu game code: check the Rust campaign's time limits when the campaign data is next compared. |
| DarkPlacesRM c94845dc, 6303e78d, c5b0899b, 8a9017a0, 8b18516d | SDL3 platform layer, sound clean-up | Not applicable (the Rust code uses winit and cpal). |
| DarkPlacesRM 564e2287, f81b3691, f9d9c984 | String copies, `O_NDELAY` | Not applicable (C internals). |
