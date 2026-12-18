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
//! - `--map NAME`: the map to start, `accident` by default.
//! - `+COMMAND ARGS`: console commands run before the map starts, as
//!   the engine's command line does (`+bot_number 2`).
//!
//! The console reads commands from the standard input; `quit` stops.

use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use rexuiz_assets::vfs::Vfs;
use rexuiz_server::net::Network;
use rexuiz_server::server::Server;

fn main() -> Result<()> {
    let mut dirs = Vec::new();
    let (mut port, mut max_players, mut map) = (26000u16, 8u32, "accident".to_string());
    let mut commands: Vec<String> = Vec::new();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--data" => dirs.push(std::path::PathBuf::from(args.next().context("--data needs a directory")?)),
            "--port" => port = args.next().and_then(|p| p.parse().ok()).context("--port needs a number")?,
            "--maxplayers" => max_players = args.next().and_then(|p| p.parse().ok()).context("--maxplayers needs a number")?,
            "--map" => map = args.next().context("--map needs a name")?,
            a if a.starts_with('+') => commands.push(a[1..].to_string()),
            a => match commands.last_mut() {
                Some(c) => {
                    c.push(' ');
                    c.push_str(a);
                }
                None => anyhow::bail!("unknown argument {a}"),
            },
        }
    }
    if dirs.is_empty() {
        dirs = rexuiz_assets::default_game_dirs();
    }
    let mut files = Vfs::new();
    for dir in &dirs {
        files.mount_game_dir(dir).with_context(|| format!("cannot read {}", dir.display()))?;
    }
    let mut server = Server::new(files, max_players)?;
    for c in &commands {
        server.engine.console.add_text(c);
    }
    server.run_console();
    let (spawned, _) = server.spawn(&map)?;
    eprintln!("{map}: {spawned} entities spawned; listening on UDP port {port}");
    let network = Network::listen(port)?;

    // The console: lines from the standard input.
    let (lines_in, lines) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            if lines_in.send(line).is_err() {
                break;
            }
        }
    });

    let start = Instant::now();
    let mut next_frame = 0.0;
    loop {
        while let Ok(line) = lines.try_recv() {
            if line.trim() == "quit" {
                return Ok(());
            }
            server.engine.console.add_text(&line);
        }
        let now = start.elapsed().as_secs_f64();
        server.engine.realtime = now;
        network.receive(&mut server)?;
        // `sys_ticrate`: the length of a frame, at most 0.1 s.
        let tick = f64::from(server.engine.console.cvars.number("sys_ticrate")).clamp(0.001, 0.1);
        if now >= next_frame {
            // Fallen far behind: catch up from now on, no burst.
            next_frame = if now - next_frame > 0.1 { now + tick } else { next_frame + tick };
            if let Err(e) = server.host_frame(now, tick) {
                eprintln!("error: {e:#}");
                return Err(e);
            }
        }
        network.send(&mut server);
        for line in server.engine.prints.drain(..) {
            eprint!("{line}");
            if !line.ends_with('\n') {
                eprintln!();
            }
        }
        std::thread::sleep(Duration::from_secs_f64((next_frame - start.elapsed().as_secs_f64()).clamp(0.0, 0.001)));
    }
}
