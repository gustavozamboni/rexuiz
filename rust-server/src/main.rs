//! `rexuiz-server`: a dedicated Rexuiz server (`darkplaces-dedicated`).
//!
//! ```text
//! rexuiz-server [--data DIR]... [--port PORT] [--maxplayers N] [--map NAME] [+COMMAND ARGS]...
//! ```
//!
//! - `--data DIR`: a game directory to mount (repeatable); by default the
//!   Rexuiz install's (`~/Rexuiz/data`, then `~/.rexuiz/data`).
//! - `--port PORT`: the UDP port, 26000 by default (`port`).
//! - `--maxplayers N`: player slots, 8 by default.
//! - `--map NAME`: the map to start; without, `startmap_dm` runs, as in
//!   the engine's dedicated server (Rexuiz starts the map its
//!   `serverconfig` names in `nextmap`).
//! - `+COMMAND ARGS`: console commands run before the map starts, as
//!   the engine's command line does (`+bot_number 2`).
//!
//! The console reads commands from the standard input; `quit` stops.

use anyhow::{Context, Result};
use rexuiz_server::host::{self, Options};

fn main() -> Result<()> {
    let mut options = Options::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data" => options.dirs.push(std::path::PathBuf::from(args.next().context("--data needs a directory")?)),
            "--port" => options.port = args.next().and_then(|p| p.parse().ok()).context("--port needs a number")?,
            "--maxplayers" => options.max_players = args.next().and_then(|p| p.parse().ok()).context("--maxplayers needs a number")?,
            "--map" => options.map = Some(args.next().context("--map needs a name")?),
            a if a.starts_with('+') => options.commands.push(a[1..].to_string()),
            a => match options.commands.last_mut() {
                Some(c) => {
                    c.push(' ');
                    c.push_str(a);
                }
                None => anyhow::bail!("unknown argument {a}"),
            },
        }
    }
    // The console: lines from the standard input.
    // Its end (no terminal) does not stop the server: `_keep` holds the
    // channel open.
    let (lines_in, lines) = std::sync::mpsc::channel::<String>();
    let _keep = lines_in.clone();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            if lines_in.send(line).is_err() {
                break;
            }
        }
    });
    let game = std::thread::Builder::new()
        .name("rexuiz-server".into())
        .stack_size(host::STACK_SIZE)
        .spawn(move || host::run(options, &lines, &mut |line| eprintln!("{line}"), &mut |port| eprintln!("listening on UDP port {port}")))?;
    let result = game.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic));
    if let Err(e) = &result {
        eprintln!("error: {e:#}");
    }
    result
}
