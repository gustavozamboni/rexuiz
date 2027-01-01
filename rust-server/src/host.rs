//! Running a server: the frame loop of `rexuiz-server`, shared with the
//! viewer, which hosts games in a thread of its own.

use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use rexuiz_assets::vfs::Vfs;

use crate::net::Network;
use crate::server::Server;

/// How to start a server.
#[derive(Debug, Clone)]
pub struct Options {
    /// The game directories to mount, in order (a later one wins); empty
    /// for the Rexuiz install's ([`rexuiz_assets::default_game_dirs`]).
    pub dirs: Vec<PathBuf>,
    /// The UDP port (`port`); 0 for any free one.
    pub port: u16,
    /// Player slots (`maxplayers`), at least 1.
    pub max_players: u32,
    /// The map to start; `None` runs `startmap_dm` as the engine's
    /// dedicated server does (Rexuiz: `map _init/_init`, the
    /// `serverconfig`, then the map its `nextmap` names).
    pub map: Option<String>,
    /// Console commands run before the map, as `+` arguments are; a
    /// `load` among them starts the map itself.
    pub commands: Vec<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self { dirs: Vec::new(), port: 26000, max_players: 8, map: None, commands: Vec::new() }
    }
}

/// Stack size, in bytes, for the thread that calls [`run`]: the game's
/// rules may call one another [`crate::vm::MAX_STACK_DEPTH`] deep before
/// the program's own "stack overflow" error, and a thread's usual 2 MiB
/// would end the process first. Only what is used takes memory.
pub const STACK_SIZE: usize = 64 << 20;

/// Start a server with `options` and run it until `quit` comes from
/// `control` (one console line a message), or `control`'s sender is
/// dropped. `print` gets the console's output, line by line without
/// their ends; `listening` the UDP port bound, once the first map runs.
///
/// Errors: unreadable game data, no map loaded, a port in use, or the
/// program failing.
pub fn run(options: Options, control: &Receiver<String>, print: &mut dyn FnMut(&str), listening: &mut dyn FnMut(u16)) -> Result<()> {
    let dirs = if options.dirs.is_empty() { rexuiz_assets::default_game_dirs() } else { options.dirs.clone() };
    let mut files = Vfs::new();
    for dir in &dirs {
        files.mount_game_dir(dir).with_context(|| format!("cannot read {}", dir.display()))?;
    }
    let mut server = Server::new(files, options.max_players.max(1))?;
    let mut flush = |server: &mut Server| {
        for text in server.engine.prints.drain(..) {
            for line in text.lines() {
                print(line);
            }
        }
    };
    for c in &options.commands {
        server.engine.console.add_text(c);
    }
    server.run_console();
    // The map, unless the commands started one (`load`): as the engine,
    // `startmap_dm` when none is named.
    if server.engine.world.is_none() {
        server.engine.console.add_text(&match &options.map {
            Some(map) => format!("map \"{map}\""),
            None => "startmap_dm".to_string(),
        });
        server.run_console();
    }
    flush(&mut server);
    if server.engine.world.is_none() {
        anyhow::bail!("no map was started");
    }
    let mut address = server.engine.console.cvars.string("net_address").to_string();
    let mut network = Network::listen_on(&address, options.port)?;
    let port = network.port();
    listening(port);

    let start = Instant::now();
    let mut next_frame = 0.0;
    let mut heartbeat = crate::net::Heartbeat::default();
    loop {
        loop {
            match control.try_recv() {
                Ok(line) if line.trim() == "quit" => return Ok(()),
                Ok(line) => server.engine.console.add_text(&line),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return Ok(()),
            }
        }
        // `NetConn_UpdateSockets`: a new `net_address` opens the port
        // again on it.
        if server.engine.console.cvars.string("net_address") != address {
            address = server.engine.console.cvars.string("net_address").to_string();
            network = Network::listen_on(&address, port)?;
        }
        let now = start.elapsed().as_secs_f64();
        server.engine.realtime = now;
        network.receive(&mut server)?;
        // `sys_ticrate`: the length of a frame, at most 0.1 s.
        let tick = f64::from(server.engine.console.cvars.number("sys_ticrate")).clamp(0.001, 0.1);
        if now >= next_frame {
            // Fallen far behind: catch up from now on, no burst.
            next_frame = if now - next_frame > 0.1 { now + tick } else { next_frame + tick };
            let result = server.host_frame(now, tick);
            flush(&mut server);
            result?;
        }
        network.send(&mut server);
        flush(&mut server);
        // `NetConn_Heartbeat`: listed on the masters with `sv_public 1`.
        let e = &server.engine;
        let map = e.world.as_ref().map_or("", |w| w.name.as_str());
        let players = e.clients.iter().filter(|c| c.active && c.connection.is_some()).count();
        let cvars = &e.console.cvars;
        if heartbeat.due(now, cvars.number("sv_public"), cvars.number("sv_heartbeatperiod"), e.max_clients as usize, map, players) {
            crate::net::send_heartbeat(&network.socket, crate::net::masters(cvars));
        }
        std::thread::sleep(Duration::from_secs_f64((next_frame - start.elapsed().as_secs_f64()).clamp(0.0, 0.001)));
    }
}
