//! A Rexuiz server in Rust.
//!
//! It runs Rexuiz's own server game code, the QuakeC compiled into
//! `progs.dat` (`1vs1/qcsrc/server`), as DarkPlacesRM does, so every mode
//! and rule stays the game's. It speaks DarkPlaces' protocol, so the
//! official Rexuiz client and the Rust viewer can both join it.
//!
//! Built step by step:
//! 1. [`progs`] and [`vm`]: load `progs.dat` and run its functions
//!    (`prvm_edict.c`, `prvm_exec.c`, `prvm_execprogram.h`).
//! 2. The world: the engine's built-in functions, entities, traces and
//!    movement (`svvm_cmds.c`, `world.c`, `sv_phys.c`).
//! 3. The network: sign-on, entity updates, CSQC entities (`sv_main.c`).
//! 4. Players: input and movement (`sv_user.c`).

pub mod builtins;
pub mod console;
pub mod engine_cvars;
pub mod entframes;
pub mod extensions;
pub mod host;
pub mod net;
pub mod offsets;
pub mod physics;
pub mod progs;
pub mod qc2rs;
pub mod rules;
pub mod savegame;
pub mod server;
pub mod surfaces;
pub mod tags;
pub mod vm;
pub mod web;
pub mod world;
