//! The server's network side: connections, sign-on, the clients'
//! commands and moves, and the messages sent to them. It follows
//! DarkPlacesRM's server half of `netconn.c` (the connectionless
//! handshake, `NetConn_ServerFrame`), `sv_main.c` (`SV_ConnectClient`,
//! `SV_SendServerinfo`, `SV_SendClientMessages`), `sv_user.c`
//! (`SV_ReadClientMessage`) and `host_cmd.c` (the commands a client may
//! run: `prespawn`, `spawn`, `begin`, `name`...).
//!
//! The work is split so that it can be tested without a socket: the
//! engine reads packets given to [`Server::packet`] and queues what it
//! sends in [`Engine::outbox`]; a [`Network`] moves both through a UDP
//! socket. The protocol is DP7 (`sv_protocolname`'s default), the one
//! Rexuiz's servers speak.
//!
//! Message buffers, as in the engine:
//! - [`Engine::datagram`] (`sv.datagram`, `MSG_BROADCAST`): unreliable,
//!   copied into each playing client's [`Client::unreliable`] at once;
//! - [`Engine::reliable_datagram`] (`sv.reliable_datagram`, `MSG_ALL`):
//!   reliable, appended to every client's message each frame;
//! - [`Engine::signon`] (`sv.signon`, `MSG_INIT`): sent to each client at
//!   `prespawn`;
//! - a client's own reliable message (`MSG_ONE`), the `reliable` buffer of
//!   its [`Channel`].
//!
//! Entity updates are not sent yet: a client reaches sign-on stage 3 and
//! gets the time and its own data each frame.

use std::collections::VecDeque;
use std::net::{SocketAddr, UdpSocket};

use anyhow::{Context, Result};
use rexuiz_assets::math::{self, Vec3};
use rexuiz_assets::netchan::{CONNECTIONLESS, Channel, MAX_PACKETFRAGMENT};
use rexuiz_assets::protocol::{Protocol, Reader, Writer, clc, svc};

use crate::server::{Client, Engine, Server};
use crate::vm::Vm;

/// The protocol served (`sv.protocol`) and its number in
/// `svc_serverinfo`.
pub const PROTOCOL: Protocol = Protocol::Dp7;
const PROTOCOL_NUMBER: i32 = 3504;
/// `NUM_SPAWN_PARMS`: `parm1` to `parm16`.
pub const NUM_SPAWN_PARMS: usize = 16;
/// `NETGRAPH_PACKETS`: the packets and moves the loss counts look back on.
pub const NETGRAPH_PACKETS: usize = 256;
/// `MAX_CL_STATS`.
pub const MAX_CL_STATS: usize = 256;
/// `MAX_CHALLENGES`: addresses remembered between `getchallenge` and
/// `connect`.
const MAX_CHALLENGES: usize = 128;
/// `CL_MAX_USERCMDS`: moves kept from one packet.
const CL_MAX_USERCMDS: usize = 128;
/// `NET_PROTOCOL_VERSION`, in the status replies.
const NET_PROTOCOL_VERSION: i32 = 3;
/// `GAME_COOP` and `GAME_DEATHMATCH`, in `svc_serverinfo`.
const GAME_COOP: i32 = 0;
const GAME_DEATHMATCH: i32 = 1;
/// `DEFAULT_SOUND_PACKET_VOLUME` and `_ATTENUATION`: left out of
/// `svc_sound` when used.
const DEFAULT_SOUND_VOLUME: i32 = 255;
const DEFAULT_SOUND_ATTENUATION: f32 = 1.0;

/// `SND_*`: which fields a `svc_sound` carries.
mod snd {
    pub const VOLUME: i32 = 1 << 0;
    pub const ATTENUATION: i32 = 1 << 1;
    pub const LARGEENTITY: i32 = 1 << 3;
    pub const LARGESOUND: i32 = 1 << 4;
    pub const SPEEDUSHORT4000: i32 = 1 << 5;
}

/// `SU_*`: which fields a `svc_clientdata` carries.
mod su {
    pub const IDEALPITCH: i32 = 1 << 1;
    pub const PUNCH1: i32 = 1 << 2;
    pub const VELOCITY1: i32 = 1 << 5;
    pub const ONGROUND: i32 = 1 << 10;
    pub const INWATER: i32 = 1 << 11;
    pub const EXTEND1: i32 = 1 << 15;
    pub const PUNCHVEC1: i32 = 1 << 16;
    pub const EXTEND2: i32 = 1 << 23;
}

/// `STAT_*`: the client stats the engine fills.
pub mod stat {
    pub const HEALTH: usize = 0;
    pub const WEAPON: usize = 2;
    pub const AMMO: usize = 3;
    pub const ARMOR: usize = 4;
    pub const WEAPONFRAME: usize = 5;
    pub const SHELLS: usize = 6;
    pub const NAILS: usize = 7;
    pub const ROCKETS: usize = 8;
    pub const CELLS: usize = 9;
    pub const ACTIVEWEAPON: usize = 10;
    pub const TOTALSECRETS: usize = 11;
    pub const TOTALMONSTERS: usize = 12;
    pub const SECRETS: usize = 13;
    pub const MONSTERS: usize = 14;
    pub const ITEMS: usize = 15;
    pub const VIEWHEIGHT: usize = 16;
    pub const VIEWZOOM: usize = 21;
    pub const MOVEVARS_AIRACCEL_QW_STRETCHFACTOR: usize = 220;
    pub const MOVEVARS_AIRCONTROL_PENALTY: usize = 221;
    pub const MOVEVARS_AIRSPEEDLIMIT_NONQW: usize = 222;
    pub const MOVEVARS_AIRSTRAFEACCEL_QW: usize = 223;
    pub const MOVEVARS_AIRCONTROL_POWER: usize = 224;
    pub const MOVEFLAGS: usize = 225;
    pub const MOVEVARS_WARSOWBUNNY_AIRFORWARDACCEL: usize = 226;
    pub const MOVEVARS_WARSOWBUNNY_ACCEL: usize = 227;
    pub const MOVEVARS_WARSOWBUNNY_TOPSPEED: usize = 228;
    pub const MOVEVARS_WARSOWBUNNY_TURNACCEL: usize = 229;
    pub const MOVEVARS_WARSOWBUNNY_BACKTOSIDERATIO: usize = 230;
    pub const MOVEVARS_AIRSTOPACCELERATE: usize = 231;
    pub const MOVEVARS_AIRSTRAFEACCELERATE: usize = 232;
    pub const MOVEVARS_MAXAIRSTRAFESPEED: usize = 233;
    pub const MOVEVARS_AIRCONTROL: usize = 234;
    pub const FRAGLIMIT: usize = 235;
    pub const TIMELIMIT: usize = 236;
    pub const MOVEVARS_FRICTION: usize = 238;
    pub const MOVEVARS_WATERFRICTION: usize = 239;
    pub const MOVEVARS_TICRATE: usize = 240;
    pub const MOVEVARS_TIMESCALE: usize = 241;
    pub const MOVEVARS_GRAVITY: usize = 242;
    pub const MOVEVARS_STOPSPEED: usize = 243;
    pub const MOVEVARS_MAXSPEED: usize = 244;
    pub const MOVEVARS_SPECTATORMAXSPEED: usize = 245;
    pub const MOVEVARS_ACCELERATE: usize = 246;
    pub const MOVEVARS_AIRACCELERATE: usize = 247;
    pub const MOVEVARS_WATERACCELERATE: usize = 248;
    pub const MOVEVARS_ENTGRAVITY: usize = 249;
    pub const MOVEVARS_JUMPVELOCITY: usize = 250;
    pub const MOVEVARS_EDGEFRICTION: usize = 251;
    pub const MOVEVARS_MAXAIRSPEED: usize = 252;
    pub const MOVEVARS_STEPHEIGHT: usize = 253;
    pub const MOVEVARS_AIRACCEL_QW: usize = 254;
    pub const MOVEVARS_AIRACCEL_SIDEWAYS_FRICTION: usize = 255;
}

/// `MOVEFLAG_*`, in `STAT_MOVEFLAGS`.
const MOVEFLAG_Q2AIRACCELERATE: i32 = 1;
const MOVEFLAG_NOGRAVITYONGROUND: i32 = 2;
const MOVEFLAG_GRAVITYUNAFFECTEDBYTICRATE: i32 = 4;
const MOVEFLAG_VALID: i32 = 0x8000_0000_u32 as i32;

/// `FL_ONGROUND`.
const FL_ONGROUND: i32 = 512;

/// Seconds at least between two armour glow updates to a client, and at
/// most between two (`send_armor_glow`).
const ARMOR_GLOW_INTERVAL: f64 = 0.2;
const ARMOR_GLOW_RESEND: f64 = 5.0;

/// A player as the armour glow sees it: entity, `team`, `armorvalue`,
/// and whether it is a living player (`classname` "player").
pub struct ArmorGlowPlayer {
    pub entity: u32,
    pub team: f32,
    pub armor: f32,
    /// Health points, for `rs_mega`.
    pub health: f32,
    pub alive: bool,
}

/// The `rs_os` command: `ENTITY:SYSTEM` (`linux`, `windows`, `macos`,
/// `android`) for each player in `players` (entity, system) whose
/// system is known, the whole list each time.
pub fn os_line(players: &[(u32, Option<rexuiz_assets::os::Os>)]) -> String {
    let mut line = String::from("rs_os");
    for (entity, os) in players {
        if let Some(os) = os {
            line.push_str(&format!(" {entity}:{}", os.name()));
        }
    }
    line
}

/// The entities that draw player `player`: its `body` and that body's
/// torso (`weaponentity`, a split model's upper half) when the game has
/// those fields (`read(entity, field)`, 0 for none), else the player.
fn drawn_bodies(player: u32, read: impl Fn(u32, Option<u32>) -> u32, body: Option<u32>, torso: Option<u32>) -> Vec<u32> {
    let b = read(player, body);
    if b == 0 {
        return vec![player];
    }
    let t = read(b, torso);
    if t == 0 { vec![b] } else { vec![b, t] }
}

/// `NET_EXTRESPONSE_MAX`: the `extResponse` packets kept unread.
pub const EXTRESPONSE_MAX: usize = 16;

/// `VM_net_sendpacket`'s address: `HOST:PORT` (a numeric address; the
/// port is `default_port` when left out), `None` when unreadable.
pub fn packet_address(text: &str, default_port: u16) -> Option<SocketAddr> {
    text.parse().ok().or_else(|| text.parse::<std::net::IpAddr>().ok().map(|ip| SocketAddr::new(ip, default_port)))
}

/// The `rs_build` command: `ENTITY:BUILD` for each player in `players`
/// (entity, build number) whose Rust viewer has a number.
pub fn build_line(players: &[(u32, Option<u32>)]) -> String {
    let mut line = String::from("rs_build");
    for (entity, build) in players {
        if let Some(build) = build {
            line.push_str(&format!(" {entity}:{build}"));
        }
    }
    line
}

/// The `rs_flags` command: `BODY:PLAYER` for each of `bearers`, the entity
/// to draw a flag on and its player's own (slot + 1), the whole list each
/// time. The viewer cannot tell whose a body is: it hangs from an entity
/// of its own.
pub fn flags_line(bearers: &[(u32, u32)]) -> String {
    let mut line = String::from("rs_flags");
    for (body, player) in bearers {
        line.push_str(&format!(" {body}:{player}"));
    }
    line
}

/// The `rs_armor` command for a viewer of team `viewer`: `ENTITY:ARMOR`
/// for each living player with armour it may see, the armour rounded to
/// 5. `mode` is `sv_armor_glow`: 0 nobody, 1 teammates (in a team game,
/// the same non-zero team, the viewer included), 2 everyone.
pub fn armor_glow_line(players: &[ArmorGlowPlayer], viewer: f32, mode: i32, teamplay: bool) -> String {
    let mut line = String::from("rs_armor");
    for p in players.iter().filter(|p| glow_seen(p, viewer, mode, teamplay)) {
        let armor = ((p.armor / 5.0).round() * 5.0) as i32;
        if armor > 0 {
            line.push_str(&format!(" {}:{armor}", p.entity));
        }
    }
    line
}

/// The `rs_mega` command for a viewer of team `viewer`: the entities of
/// the living players it may see (as [`armor_glow_line`]) with more
/// than `above` health points, megahealth's mark: the caller passes the
/// health players spawn with (`g_balance_health_start`), at least 100,
/// so nobody glows just for having spawned.
pub fn mega_line(players: &[ArmorGlowPlayer], viewer: f32, mode: i32, teamplay: bool, above: f32) -> String {
    let mut line = String::from("rs_mega");
    for p in players.iter().filter(|p| glow_seen(p, viewer, mode, teamplay) && p.health > above) {
        line.push_str(&format!(" {}", p.entity));
    }
    line
}

/// Whether a viewer of team `viewer` may see `p` glow: alive, and by
/// `sv_armor_glow` (`mode`): 0 nobody, 1 teammates in a team game, 2
/// everyone.
fn glow_seen(p: &ArmorGlowPlayer, viewer: f32, mode: i32, teamplay: bool) -> bool {
    let seen = match mode {
        2 => true,
        1 => teamplay && viewer != 0.0 && p.team == viewer,
        _ => false,
    };
    seen && p.alive
}

/// A person's connection (`netconn_t`): the peer and the channel to it.
#[derive(Debug, Clone)]
pub struct Connection {
    pub address: SocketAddr,
    /// The reliable and unreliable sequences; `channel.reliable` is the
    /// client's message (`netconnection->message`).
    pub channel: Channel,
    /// When the client is dropped if nothing comes, in [`Engine::realtime`]
    /// seconds (`net_connecttimeout` after the connection,
    /// `net_messagetimeout` after each packet).
    pub timeout: f64,
    /// Whether each of the last [`NETGRAPH_PACKETS`] packets was lost
    /// (`incoming_netgraph`), newest last.
    lost: VecDeque<bool>,
}

impl Connection {
    pub fn new(address: SocketAddr, now: f64, connect_timeout: f64) -> Self {
        Self { address, channel: Channel::new(now), timeout: now + connect_timeout, lost: VecDeque::new() }
    }

    /// Note a received packet after `lost` were missed.
    fn received(&mut self, lost: u32) {
        for i in 0..=lost.min(NETGRAPH_PACKETS as u32) {
            if self.lost.len() == NETGRAPH_PACKETS {
                self.lost.pop_front();
            }
            self.lost.push_back(i < lost);
        }
    }

    /// How many of the last [`NETGRAPH_PACKETS`] packets were lost.
    pub fn packet_loss(&self) -> usize {
        self.lost.iter().filter(|&&l| l).count()
    }
}

/// A move a client sent (`usercmd_t`).
#[derive(Debug, Clone, Copy, Default)]
pub struct UserCmd {
    /// The client's numbering of its moves; 0 when it does not predict.
    pub sequence: u32,
    /// The client's clock when it was made, seconds, kept within the
    /// server's (`time`), and as sent (`clienttime`).
    pub time: f64,
    pub client_time: f64,
    /// The server time it came at; 0 for none yet.
    pub receive_time: f64,
    /// `v_angle`, degrees.
    pub view_angles: Vec3,
    /// `movement`: forward, side and up speeds.
    pub movement: Vec3,
    /// Button bits (`BUTTON_*`), and the impulse (0 for none).
    pub buttons: i32,
    pub impulse: i32,
    /// The mouse cursor, for `cursor_*` fields.
    pub cursor_screen: [f32; 2],
    pub cursor_start: Vec3,
    pub cursor_impact: Vec3,
    pub cursor_entity: u32,
    /// Given to the player's entity (`SV_ApplyClientMove`): later moves
    /// no longer carry its impulse and buttons.
    pub applied: bool,
}

/// A file a client downloads from the server (`download_name`,
/// `download_file` and its position, `download_expectedposition`,
/// `download_started`).
#[derive(Debug, Clone, Default)]
pub struct Download {
    pub name: String,
    pub data: Vec<u8>,
    /// Where the next block is read from.
    pub position: usize,
    /// The first byte the client has not acknowledged.
    pub expected: usize,
    /// `sv_startdownload` came: blocks go out.
    pub started: bool,
}

/// `csprogs.dat`, the client game the server offers (`csqc_progname`):
/// its name, size and CRC go to each client, which checks its own copy.
#[derive(Debug, Clone)]
pub struct CsqcProgs {
    pub name: String,
    pub data: Vec<u8>,
    pub crc: u16,
}

/// Write into `buffer` with the protocol's writer.
pub fn put(buffer: &mut Vec<u8>, f: impl FnOnce(&mut Writer)) {
    let mut w = Writer(std::mem::take(buffer));
    f(&mut w);
    *buffer = w.0;
}

/// Where a `Write*` built-in writes (`WriteDest`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dest {
    /// `MSG_BROADCAST`: [`Engine::datagram`].
    Datagram,
    /// `MSG_ALL`: [`Engine::reliable_datagram`].
    Reliable,
    /// `MSG_ONE`: the reliable message of the client in this slot.
    Client(usize),
    /// `MSG_INIT`: [`Engine::signon`].
    Signon,
    /// `MSG_ENTITY`: [`Engine::entity_message`], the entity update being
    /// written by a `SendEntity` function.
    Entity,
}

/// C's `atoi`: the leading whole number, 0 for none.
fn atoi(s: &str) -> i32 {
    math::atof(s) as i32
}

/// Remove `\r` and `\n` (names and model paths).
fn without_newlines(s: &str) -> String {
    s.chars().filter(|&c| c != '\r' && c != '\n').collect()
}

/// `matchpattern` with `*` and `?`, ASCII case ignored (`curl_urls.txt`).
fn wildcard_match(text: &[u8], pattern: &[u8]) -> bool {
    match pattern.split_first() {
        None => text.is_empty(),
        Some((b'*', rest)) => (0..=text.len()).any(|i| wildcard_match(&text[i..], rest)),
        Some((&p, rest)) => text.split_first().is_some_and(|(&t, tail)| (p == b'?' || t.eq_ignore_ascii_case(&p)) && wildcard_match(tail, rest)),
    }
}

/// `NetConn_BuildChallengeString`: 11 printable characters other than
/// `\ ; " % /`, from `seed`'s random sequence.
fn challenge_string(seed: &mut u64) -> String {
    let mut s = String::new();
    while s.len() < 11 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        let c = (33 + (*seed >> 33) % 94) as u8;
        if !b"\\;\"%/".contains(&c) {
            s.push(c as char);
        }
    }
    s
}

/// `InfoString_GetValue`: the value of `key` in `\key\value\...`.
fn info_value<'a>(info: &'a str, key: &str) -> Option<&'a str> {
    let mut parts = info.strip_prefix('\\').unwrap_or(info).split('\\');
    while let (Some(k), Some(v)) = (parts.next(), parts.next()) {
        if k == key {
            return Some(v);
        }
    }
    None
}

/// One `getchallenge` remembered: the peer, its challenge and when.
#[derive(Debug, Clone)]
struct Challenge {
    address: SocketAddr,
    text: String,
    time: f64,
}

impl Engine {
    /// The buffer `dest` names; a client slot without a connection gives
    /// `None`.
    pub fn dest_buffer(&mut self, dest: Dest) -> Option<&mut Vec<u8>> {
        match dest {
            Dest::Datagram => Some(&mut self.datagram),
            Dest::Reliable => Some(&mut self.reliable_datagram),
            Dest::Signon => Some(&mut self.signon),
            Dest::Entity => Some(&mut self.entity_message),
            Dest::Client(slot) => self.message(slot),
        }
    }

    /// `WriteDest`: the destination of a `Write*` built-in from its first
    /// argument. `MSG_ONE` to an entity that is not a connected client
    /// warns and writes to every client instead, as the engine does; an
    /// unknown destination too.
    pub fn write_dest(&mut self, vm: &mut Vm, dest: f32) -> Dest {
        match dest as i32 {
            0 => Dest::Datagram,
            1 => {
                let e = vm.int(self.globals.msg_entity as usize);
                match usize::try_from(e - 1).ok().filter(|&s| self.clients.get(s).is_some_and(|c| c.active && c.connection.is_some())) {
                    Some(slot) => Dest::Client(slot),
                    None => {
                        vm.warn("WriteDest: tried to write to non-client".into());
                        Dest::Reliable
                    }
                }
            }
            2 => Dest::Reliable,
            3 => Dest::Signon,
            5 => Dest::Entity,
            _ => {
                vm.warn("WriteDest: bad destination".into());
                Dest::Reliable
            }
        }
    }

    /// The reliable message of the client in `slot` (`netconnection->message`),
    /// `None` for a bot or a free slot.
    pub fn message(&mut self, slot: usize) -> Option<&mut Vec<u8>> {
        self.clients.get_mut(slot)?.connection.as_mut().map(|c| &mut c.channel.reliable)
    }

    /// Write to the client in `slot`'s reliable message, if it has one.
    fn write_to_client(&mut self, slot: usize, f: impl FnOnce(&mut Writer)) {
        if let Some(m) = self.message(slot) {
            put(m, f);
        }
    }

    /// `SV_ClientPrint`: `svc_print` to one client.
    pub fn client_print(&mut self, slot: usize, text: &[u8]) {
        self.write_to_client(slot, |w| {
            w.byte(svc::PRINT);
            w.bytes(text);
            w.byte(0);
        });
    }

    /// `Host_ClientCommands`: console text for one client to run.
    pub fn client_commands(&mut self, slot: usize, text: &[u8]) {
        self.write_to_client(slot, |w| {
            w.byte(svc::STUFFTEXT);
            w.bytes(text);
            w.byte(0);
        });
    }

    /// `SV_BroadcastPrint`: `svc_print` to every connected client, and to
    /// the server's console with `sv_echobprint`.
    pub fn broadcast_print(&mut self, text: &[u8]) {
        for slot in 0..self.clients.len() {
            if self.clients[slot].active {
                self.client_print(slot, text);
            }
        }
        if self.console.cvars.number("sv_echobprint") != 0.0 {
            self.print(String::from_utf8_lossy(text).into_owned());
        }
    }

    /// `SV_FlushBroadcastMessages`: [`Engine::datagram`] goes into the
    /// unreliable message of each client that has begun, as one piece
    /// that is sent whole or not at all.
    pub fn flush_broadcast(&mut self) {
        if self.datagram.is_empty() {
            return;
        }
        for c in &mut self.clients {
            if !c.begun || c.connection.is_none() || c.unreliable.len() + self.datagram.len() > netchan_max() || c.split_points.len() >= 1024 {
                continue;
            }
            c.unreliable.extend_from_slice(&self.datagram);
            c.split_points.push(c.unreliable.len());
        }
        #[cfg(test)]
        self.broadcasts.extend_from_slice(&self.datagram);
        self.datagram.clear();
    }

    /// `SV_StartSound`: sound `sample` from entity `e`'s center on
    /// `channel` (an engine channel, -128 to 127) to everyone, reliably
    /// or not. `volume` 0 to 255, `attenuation` 0 to 4, `speed` 1 for the
    /// normal pitch (0 too).
    #[allow(clippy::too_many_arguments)]
    pub fn start_sound(&mut self, vm: &Vm, e: u32, channel: i32, sample: &str, volume: i32, attenuation: f32, reliable: bool, speed: f32) -> Result<()> {
        if !(0..=255).contains(&volume) {
            self.print(format!("SV_StartSound: volume = {volume}"));
            return Ok(());
        }
        if !(0.0..=4.0).contains(&attenuation) {
            self.print(format!("SV_StartSound: attenuation = {attenuation}"));
            return Ok(());
        }
        if !(-128..=127).contains(&channel) {
            self.print(format!("SV_StartSound: channel = {channel}"));
            return Ok(());
        }
        // `CHAN_ENGINE2NET` keeps the number: one outside 0 to 7 needs the
        // large form below.
        if self.datagram.len() > MAX_PACKETFRAGMENT - 21 {
            return Ok(());
        }
        let sound = self.sound_index(sample, true)?;
        if sound == 0 {
            return Ok(());
        }
        let f = self.fields;
        let (o, mins, maxs) = (vm.field_vector(e, f.origin), vm.field_vector(e, f.mins), vm.field_vector(e, f.maxs));
        let at = [0, 1, 2].map(|i| o[i] + 0.5 * (mins[i] + maxs[i]));
        let speed4000 = (speed * 4000.0 + 0.5).floor() as i32;
        let mut mask = 0;
        if volume != DEFAULT_SOUND_VOLUME {
            mask |= snd::VOLUME;
        }
        if attenuation != DEFAULT_SOUND_ATTENUATION {
            mask |= snd::ATTENUATION;
        }
        if speed4000 != 0 && speed4000 != 4000 {
            mask |= snd::SPEEDUSHORT4000;
        }
        if e >= 8192 || !(0..=7).contains(&channel) {
            mask |= snd::LARGEENTITY;
        }
        if sound >= 256 {
            mask |= snd::LARGESOUND;
        }
        let dest = if reliable { &mut self.reliable_datagram } else { &mut self.datagram };
        put(dest, |w| {
            w.byte(svc::SOUND);
            w.byte(mask);
            if mask & snd::VOLUME != 0 {
                w.byte(volume);
            }
            if mask & snd::ATTENUATION != 0 {
                w.byte((attenuation * 64.0) as i32);
            }
            if mask & snd::SPEEDUSHORT4000 != 0 {
                w.short(speed4000);
            }
            if mask & snd::LARGEENTITY != 0 {
                w.short(e as i32);
                w.byte(channel);
            } else {
                w.short(((e as i32) << 3) | channel);
            }
            if mask & snd::LARGESOUND != 0 {
                w.short(sound as i32);
            } else {
                w.byte(sound as i32);
            }
            w.vector(at, PROTOCOL);
        });
        if !reliable {
            self.flush_broadcast();
        }
        Ok(())
    }

    /// `SV_StartPointSound`: sound `sample` at `origin`, from the world on
    /// the automatic channel. `speed` here is the built-in's percent / 100
    /// times 100, as the engine scales it (`speed * 40`).
    pub fn start_point_sound(&mut self, origin: Vec3, sample: &str, volume: i32, attenuation: f32, speed: f32) -> Result<()> {
        if !(0..=255).contains(&volume) {
            self.print(format!("SV_StartPointSound: volume = {volume}"));
            return Ok(());
        }
        if !(0.0..=4.0).contains(&attenuation) {
            self.print(format!("SV_StartPointSound: attenuation = {attenuation}"));
            return Ok(());
        }
        if self.datagram.len() > MAX_PACKETFRAGMENT - 21 {
            return Ok(());
        }
        let sound = self.sound_index(sample, true)?;
        if sound == 0 {
            return Ok(());
        }
        let speed4000 = (speed * 40.0) as i32;
        let mut mask = 0;
        if volume != DEFAULT_SOUND_VOLUME {
            mask |= snd::VOLUME;
        }
        if attenuation != DEFAULT_SOUND_ATTENUATION {
            mask |= snd::ATTENUATION;
        }
        if sound >= 256 {
            mask |= snd::LARGESOUND;
        }
        if speed4000 != 0 && speed4000 != 4000 {
            mask |= snd::SPEEDUSHORT4000;
        }
        put(&mut self.datagram, |w| {
            w.byte(svc::SOUND);
            w.byte(mask);
            if mask & snd::VOLUME != 0 {
                w.byte(volume);
            }
            if mask & snd::ATTENUATION != 0 {
                w.byte((attenuation * 64.0) as i32);
            }
            if mask & snd::SPEEDUSHORT4000 != 0 {
                w.short(speed4000);
            }
            w.short(0);
            if mask & snd::LARGESOUND != 0 {
                w.short(sound as i32);
            } else {
                w.byte(sound as i32);
            }
            w.vector(origin, PROTOCOL);
        });
        self.flush_broadcast();
        Ok(())
    }

    /// Copy the spawn parameters of the client in `slot` into
    /// `parm1`..`parm16`.
    fn load_spawn_parms(&self, vm: &mut Vm, slot: usize) {
        let p = self.globals.parm1;
        if p != u32::MAX {
            for (i, v) in self.clients[slot].spawn_parms.iter().enumerate() {
                vm.set_float(p as usize + i, *v);
            }
        }
    }

    /// `SV_ConnectClient`: slot `slot` becomes a client, a person with
    /// `connection` or a bot without (`spawnclient`). `SetNewParms` gives
    /// its spawn parameters and its entity is cleared; a person is then
    /// sent the server info, a bot is in the game at once.
    /// A loaded game (`loadgame`) keeps the slot's saved spawn parameters
    /// and its entity as the save left it.
    pub fn connect_client(&mut self, vm: &mut Vm, slot: usize, connection: Option<Connection>) -> Result<()> {
        let bot = connection.is_none();
        let saved_parms = self.clients[slot].spawn_parms;
        self.clients[slot] = Client {
            active: true,
            bot,
            connection: connection.map(Box::new),
            name: "unconnected".into(),
            old_name: "unconnected".into(),
            rate: 1_000_000_000,
            connect_time: self.realtime,
            movement_count: vec![0; NETGRAPH_PACKETS],
            ..Client::default()
        };
        let g = self.globals;
        if self.loadgame {
            self.clients[slot].spawn_parms = saved_parms;
        } else {
            vm.set_float(g.time as usize, self.time as f32);
            vm.set_int(g.self_ as usize, 0);
            if let Some(f) = vm.progs.function("SetNewParms") {
                vm.execute(f, self)?;
            } else {
                anyhow::bail!("QC function SetNewParms is missing");
            }
            if g.parm1 != u32::MAX {
                for (i, v) in self.clients[slot].spawn_parms.iter_mut().enumerate() {
                    *v = vm.float(g.parm1 as usize + i);
                }
            }
            self.clear(vm, slot as u32 + 1);
        }
        if bot {
            let c = &mut self.clients[slot];
            (c.prespawned, c.spawned, c.begun) = (true, true, true);
        } else {
            self.send_serverinfo(vm, slot);
        }
        Ok(())
    }

    /// `SV_SendServerinfo`: start the sign-on of the client in `slot`
    /// (again after a map change): a greeting, the client game's name,
    /// size and CRC, the packs to download, then `svc_serverinfo` with
    /// the precaches, the camera and sign-on stage 1.
    pub fn send_serverinfo(&mut self, vm: &mut Vm, slot: usize) {
        let crc = vm.progs.crc;
        let max_clients = self.max_clients as i32;
        let game = if self.console.cvars.number("coop") == 0.0 && self.console.cvars.number("deathmatch") != 0.0 { GAME_DEATHMATCH } else { GAME_COOP };
        let message = vm.string(vm.field_int(0, self.fields.message)).to_vec();
        let sounds = vm.field_float(0, self.fields.sounds) as i32;
        let init_cmd = if self.globals.sv_init_cmd != u32::MAX { vm.string(vm.int(self.globals.sv_init_cmd as usize)).to_vec() } else { Vec::new() };
        let requirements = self.curl_requirements();
        let csqc = self.csqc.as_ref().map(|c| (c.name.clone(), c.data.len(), c.crc));
        let models: Vec<String> = self.models.iter().skip(1).map(|m| m.name.clone()).collect();
        let sounds_list: Vec<String> = self.sounds.iter().skip(1).cloned().collect();
        let time = self.time;
        let c = &mut self.clients[slot];
        c.weapon_model.clear();
        c.weapon_model_index = 0;
        c.cmd = UserCmd { time, ..UserCmd::default() };
        c.stats = vec![0; MAX_CL_STATS];
        // Entity frames start over (`EntityFrame5_AllocDatabase`, the CSQC
        // scopes and the stats deltas).
        c.latest_frame = 0;
        c.frames = crate::entframes::ClientFrames::new();
        c.camera = slot as i32 + 1;
        (c.prespawned, c.spawned, c.begun) = (false, false, false);
        c.send_signon = 1;
        c.move_sequence = 0;
        c.movement_highest_seen = 0;
        c.movement_count = vec![0; NETGRAPH_PACKETS];
        c.ping = 0.0;
        let camera = c.camera;
        let realtime = self.realtime;
        let connect_timeout = f64::from(self.console.cvars.number("net_connecttimeout"));
        let Some(conn) = c.connection.as_mut() else { return };
        conn.timeout = realtime + connect_timeout;
        conn.channel.reliable.clear();
        put(&mut conn.channel.reliable, |w| {
            w.byte(svc::PRINT);
            w.string(&format!("\nServer: rexuiz-server (Rust) {} build {}, running Rexuiz (progs {crc} crc)\n", std::env::consts::OS, env!("CARGO_PKG_VERSION")));
            if let Some((name, size, crc)) = &csqc {
                for text in [format!("csqc_progname {name}\n"), format!("csqc_progsize {size}\n"), format!("csqc_progcrc {crc}\n")] {
                    w.byte(svc::STUFFTEXT);
                    w.string(&text);
                }
                // `SV_InitCmd`: an empty one still sends its newline.
                w.byte(svc::STUFFTEXT);
                w.bytes(&init_cmd);
                w.string("\n");
            }
            w.byte(svc::STUFFTEXT);
            w.string("cl_serverextension_download 2\n");
            if !requirements.is_empty() {
                w.byte(svc::STUFFTEXT);
                w.string(&requirements);
            }
            w.byte(svc::SERVERINFO);
            w.long(PROTOCOL_NUMBER);
            w.byte(max_clients);
            w.byte(game);
            w.bytes(&message);
            w.byte(0);
            for m in &models {
                w.string(m);
            }
            w.byte(0);
            for s in &sounds_list {
                w.string(s);
            }
            w.byte(0);
            w.byte(svc::CDTRACK);
            w.byte(sounds);
            w.byte(sounds);
            w.byte(svc::SETVIEW);
            w.short(camera);
            w.byte(svc::SIGNONNUM);
            w.byte(1);
        });
    }

    /// `Curl_SendRequirements`: the `curl` commands that tell a client
    /// which pack holds the map and each of `sv_curl_serverpackages`, and
    /// where to download it: the first match of `curl_urls.txt`, else
    /// `sv_curl_defaulturl`, else `udp:/` (from this server); "-" means
    /// not at all. Empty when none applies.
    pub fn curl_requirements(&self) -> String {
        let mut files = Vec::new();
        if let Some(w) = &self.world {
            files.push(format!("maps/{}.bsp", w.name));
        }
        files.extend(crate::console::tokenize(self.console.cvars.string("sv_curl_serverpackages")));
        let urls = self.files.read("curl_urls.txt").map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let default_url = self.console.cvars.string("sv_curl_defaulturl").to_string();
        let max_speed = self.console.cvars.number("sv_curl_maxspeed");
        let mut out = String::new();
        for file in files {
            let Some(pack) = self.files.which_pack(&file) else { continue };
            let pack = pack.rsplit('/').next().unwrap_or(&pack).to_string();
            let url = urls
                .lines()
                .filter_map(|l| {
                    let mut w = l.split_whitespace();
                    Some((w.next()?, w.next()?))
                })
                .find(|(pattern, _)| wildcard_match(pack.as_bytes(), pattern.as_bytes()))
                .map(|(_, url)| url.to_string())
                .unwrap_or_else(|| if default_url.is_empty() { "udp:/".into() } else { default_url.clone() });
            if url == "-" {
                continue;
            }
            if out.is_empty() {
                out.push_str("curl --clear_autodownload\n");
            }
            out.push_str(&format!("curl --pak --forthismap --as {pack}"));
            if max_speed > 0.0 {
                out.push_str(&format!(" --maxspeed={max_speed:.1}"));
            }
            out.push_str(&format!(" --for {file} {url}{pack}\n"));
        }
        if !out.is_empty() {
            out.push_str("curl --finish_autodownload\n");
        }
        out
    }

    /// The file name of the pack the map is read from, if any.
    pub fn which_pack_of_map(&self) -> Option<String> {
        let pack = self.files.which_pack(&format!("maps/{}.bsp", self.world.as_ref()?.name))?;
        Some(pack.rsplit('/').next().unwrap_or(&pack).to_string())
    }

    /// `SV_DropClient`: the client in `slot` leaves. A person is told
    /// (unless `crash`), `ClientDisconnect` runs if `ClientConnect` did,
    /// everyone learns the slot is empty and its entity is cleared.
    pub fn drop_client(&mut self, vm: &mut Vm, slot: usize, crash: bool) -> Result<()> {
        let name = self.clients[slot].name.clone();
        self.print(format!("Client \"{name}\" dropped\n"));
        let realtime = self.realtime;
        if let Some(conn) = self.clients[slot].connection.as_mut()
            && !crash
        {
            for _ in 0..3 {
                if let Some(packets) = conn.channel.send(realtime, &[svc::DISCONNECT as u8], false) {
                    self.outbox.extend(packets.into_iter().map(|p| (conn.address, p)));
                }
            }
        }
        let e = slot as u32 + 1;
        let mut result = Ok(());
        if self.clients[slot].client_connect_called && self.world.is_some() {
            self.clients[slot].client_connect_called = false;
            let g = self.globals;
            let saved = vm.int(g.self_ as usize);
            vm.set_float(g.time as usize, self.time as f32);
            vm.set_int(g.self_ as usize, e as i32);
            if let Some(f) = vm.progs.function("ClientDisconnect") {
                result = vm.execute(f, self);
            }
            vm.set_int(g.self_ as usize, saved);
        }
        put(&mut self.reliable_datagram, |w| {
            w.byte(svc::UPDATENAME);
            w.byte(slot as i32);
            w.string("");
            w.byte(svc::UPDATECOLORS);
            w.byte(slot as i32);
            w.byte(0);
            w.byte(svc::UPDATEFRAGS);
            w.byte(slot as i32);
            w.short(0);
        });
        self.clients[slot] = Client::default();
        if self.world.is_some() {
            self.clear(vm, e);
        }
        result
    }

    /// A command the client in `slot` typed (`clc_stringcmd`): the sign-on
    /// steps are the engine's, all others the game's first
    /// (`SV_ParseClientCommand`, which gives back those it does not know).
    pub fn typed_command(&mut self, vm: &mut Vm, slot: usize, text: &str) -> Result<()> {
        let lower = text.to_ascii_lowercase();
        let sign_on = ["spawn", "begin", "prespawn"].iter().any(|w| lower.starts_with(w));
        let Some(f) = vm.progs.function("SV_ParseClientCommand").filter(|_| !sign_on) else {
            return self.client_command(vm, slot, text);
        };
        let mark = vm.temp_strings_len();
        let t = vm.temp_string(text.as_bytes());
        vm.set_int(crate::progs::OFS_PARM0, t);
        vm.set_float(self.globals.time as usize, self.time as f32);
        vm.set_int(self.globals.self_ as usize, slot as i32 + 1);
        let result = vm.execute(f, self);
        vm.truncate_temp_strings(mark);
        result
    }

    /// `Cmd_ExecuteString` for a command from the client in `slot`
    /// (`src_client`): the sign-on steps and the player settings.
    /// Anything else is unknown.
    pub fn client_command(&mut self, vm: &mut Vm, slot: usize, text: &str) -> Result<()> {
        let words = crate::console::tokenize(text);
        let Some(cmd) = words.first() else { return Ok(()) };
        let args = crate::console::args_text(text).trim_end_matches(['\r', '\n']).to_string();
        let arg1 = || if words.len() == 2 { words[1].clone() } else { args.clone() };
        match cmd.to_ascii_lowercase().as_str() {
            "prespawn" => self.prespawn(slot),
            "spawn" => self.spawn_command(vm, slot)?,
            "begin" => self.begin(slot),
            "name" if words.len() > 1 => self.set_name(vm, slot, &arg1()),
            "color" if words.len() > 1 => {
                let n = atoi;
                let (top, bottom) = if words.len() == 2 { (n(&words[1]), n(&words[1])) } else { (n(&words[1]), n(&words[2])) };
                self.set_color(vm, slot, top, bottom)?;
            }
            "rate" if words.len() == 2 => self.clients[slot].rate = atoi(&words[1]),
            "rate_burstsize" if words.len() == 2 => self.clients[slot].rate_burstsize = atoi(&words[1]),
            "playermodel" if words.len() > 1 => {
                let path = without_newlines(&arg1());
                let s = self.engine_string(vm, path.as_bytes());
                vm.set_field_int(slot as u32 + 1, self.fields.playermodel, s);
                self.clients[slot].player_model = path;
            }
            "playerskin" if words.len() > 1 => {
                let path = without_newlines(&arg1());
                let s = self.engine_string(vm, path.as_bytes());
                vm.set_field_int(slot as u32 + 1, self.fields.playerskin, s);
                self.clients[slot].player_skin = path;
            }
            "kill" => {
                let e = slot as u32 + 1;
                if vm.field_float(e, self.fields.health) <= 0.0 {
                    self.client_print(slot, b"Can't suicide -- already dead!\n");
                } else if let Some(f) = vm.progs.function("ClientKill") {
                    let g = self.globals;
                    vm.set_float(g.time as usize, self.time as f32);
                    vm.set_int(g.self_ as usize, e as i32);
                    vm.execute(f, self)?;
                }
            }
            "ping" => {
                let mut text = String::from("Client ping times:\n");
                for c in self.clients.iter().filter(|c| c.active) {
                    text.push_str(&format!("{:4} {}\n", ((c.ping * 1000.0 + 0.5).floor() as i32).clamp(0, 9999), c.name));
                }
                self.client_print(slot, text.as_bytes());
            }
            "pings" => self.send_pings(slot),
            "pause" => {
                if self.console.cvars.number("pausable") == 0.0 {
                    self.client_print(slot, b"Pause not allowed.\n");
                } else {
                    self.paused = !self.paused;
                    let text = format!("{} {}paused the game\n", self.clients[slot].name, if self.paused { "" } else { "un" });
                    self.broadcast_print(text.as_bytes());
                    let paused = i32::from(self.paused);
                    put(&mut self.reliable_datagram, |w| {
                        w.byte(svc::SETPAUSE);
                        w.byte(paused);
                    });
                }
            }
            "download" => self.start_download(slot, &words),
            "sv_startdownload" => {
                if let Some(d) = self.clients[slot].download.as_mut() {
                    d.started = true;
                }
            }
            "pmodel" | "name" | "color" | "playermodel" | "playerskin" | "rate" | "rate_burstsize" => {}
            "god" | "notarget" | "fly" | "noclip" | "give" => self.client_print(slot, b"No cheats allowed, use sv_cheats 1 and restart level to enable.\n"),
            "status" => {
                let text = self.status_text();
                self.client_print(slot, text.as_bytes());
            }
            _ => self.print(format!("Unknown command \"{text}\" from {}\n", self.clients[slot].name)),
        }
        Ok(())
    }

    /// `Host_PreSpawn_f`: the sign-on buffer and stage 2.
    fn prespawn(&mut self, slot: usize) {
        let c = &mut self.clients[slot];
        if c.prespawned {
            self.print("prespawn not valid -- already prespawned\n".to_string());
            return;
        }
        c.prespawned = true;
        c.name_time = 0.0;
        let signon = self.signon.clone();
        if let Some(conn) = self.clients[slot].connection.as_mut() {
            put(&mut conn.channel.reliable, |w| {
                w.bytes(&signon);
                w.byte(svc::SIGNONNUM);
                w.byte(2);
            });
            self.clients[slot].send_signon = 0;
        }
    }

    /// `Host_Spawn_f`: `ClientConnect` and `PutClientInServer` with the
    /// client's spawn parameters, then the scores, the light styles, the
    /// level's totals, the view angles, the client's data and stage 3.
    fn spawn_command(&mut self, vm: &mut Vm, slot: usize) -> Result<()> {
        if !self.clients[slot].prespawned {
            self.print("Spawn not valid -- not yet prespawned\n".to_string());
            return Ok(());
        }
        if self.clients[slot].spawned {
            self.print("Spawn not valid -- already spawned\n".to_string());
            return Ok(());
        }
        self.clients[slot].spawned = true;
        self.clients[slot].name_time = 0.0;
        let e = slot as u32 + 1;
        let g = self.globals;
        if self.loadgame {
            // A loaded game's entities are set up already; the program
            // may fix what a load breaks (`RestoreGame`).
            if let Some(f) = vm.progs.function("RestoreGame") {
                vm.set_float(g.time as usize, self.time as f32);
                vm.set_int(g.self_ as usize, e as i32);
                vm.execute(f, self)?;
            }
        } else {
            self.load_spawn_parms(vm, slot);
            self.clients[slot].client_connect_called = true;
            vm.set_float(g.time as usize, self.time as f32);
            vm.set_int(g.self_ as usize, e as i32);
            vm.execute(vm.progs.function("ClientConnect").context("QC function ClientConnect is missing")?, self)?;
            let name = self.clients[slot].name.clone();
            self.print(format!("{name} connected\n"));
            vm.set_float(g.time as usize, self.time as f32);
            vm.execute(vm.progs.function("PutClientInServer").context("QC function PutClientInServer is missing")?, self)?;
        }
        if self.clients[slot].connection.is_none() {
            return Ok(());
        }
        let time = self.time as f32;
        let scores: Vec<(i32, String, i32, i32)> = self.clients.iter().enumerate().filter(|(_, c)| c.active).map(|(i, c)| (i as i32, c.name.clone(), c.frags, c.colors)).collect();
        let styles: Vec<(i32, Vec<u8>)> = self.light_styles.iter().enumerate().filter(|(_, s)| !s.is_empty()).map(|(i, s)| (i as i32, s.clone())).collect();
        let global = |g: u32| if g == u32::MAX { 0 } else { vm.float(g as usize) as i32 };
        let totals = [(stat::TOTALSECRETS, global(g.total_secrets)), (stat::TOTALMONSTERS, global(g.total_monsters)), (stat::SECRETS, global(g.found_secrets)), (stat::MONSTERS, global(g.killed_monsters))];
        // A loaded game turns the view as it was saved, never rolled.
        let angles = vm.field_vector(e, if self.loadgame { self.fields.v_angle } else { self.fields.angles });
        let mut data = Vec::new();
        put(&mut data, |w| {
            w.byte(svc::TIME);
            w.float(time);
            for (i, name, frags, colors) in &scores {
                w.byte(svc::UPDATENAME);
                w.byte(*i);
                w.string(name);
                w.byte(svc::UPDATEFRAGS);
                w.byte(*i);
                w.short(*frags);
                w.byte(svc::UPDATECOLORS);
                w.byte(*i);
                w.byte(*colors);
            }
            for (i, s) in &styles {
                w.byte(svc::LIGHTSTYLE);
                w.byte(*i);
                w.bytes(s);
                w.byte(0);
            }
            for (s, v) in totals {
                w.byte(svc::UPDATESTAT);
                w.byte(s as i32);
                w.long(v);
            }
            w.byte(svc::SETANGLE);
            w.angle(angles[0], PROTOCOL);
            w.angle(angles[1], PROTOCOL);
            w.angle(0.0, PROTOCOL);
        });
        self.write_clientdata(vm, slot, e, &mut data);
        put(&mut data, |w| {
            w.byte(svc::SIGNONNUM);
            w.byte(3);
        });
        if let Some(m) = self.message(slot) {
            m.extend_from_slice(&data);
        }
        Ok(())
    }

    /// `Host_Begin_f`: the client is in the game; its entity gets
    /// physics and it gets entity updates.
    fn begin(&mut self, slot: usize) {
        let c = &mut self.clients[slot];
        if !c.spawned {
            self.print("Begin not valid -- not yet spawned\n".to_string());
        } else if c.begun {
            self.print("Begin not valid -- already begun\n".to_string());
        } else {
            c.begun = true;
            // A Rust client said so before `begin`; Rexuiz's client game
            // says it once it starts: a few seconds to hear it.
            if self.world.as_ref().is_some_and(|w| w.rust_client_only) && !c.bot {
                c.rust_check_at = self.realtime + RUST_CLIENT_GRACE;
            }
            if self.loadgame && self.clients.iter().all(|c| !c.active || c.spawned) {
                self.print("Loaded game, everyone rejoined - unpausing\n".to_string());
                self.paused = false;
                self.loadgame = false;
            }
        }
    }

    /// `Host_Name_f` from a client: its name, without line breaks, with a
    /// bad color code fixed and the default color restored at the end.
    /// Everyone is told of a change.
    fn set_name(&mut self, vm: &mut Vm, slot: usize, name: &str) {
        if self.realtime < self.clients[slot].name_time {
            let t = self.console.cvars.number("sv_namechangetimer").max(0.0);
            self.client_print(slot, format!("You can't change name more than once every {t:.1} seconds!\n").as_bytes());
            return;
        }
        self.clients[slot].name_time = self.realtime + f64::from(self.console.cvars.number("sv_namechangetimer").max(0.0));
        let mut name: Vec<u8> = name.bytes().filter(|&b| b != b'\r' && b != b'\n').take(63).collect();
        if matches!(name.first(), Some(1 | 2)) {
            name.splice(0..0, *b"^7");
            name.truncate(63);
        }
        // A trailing lone ^ would color what follows the name.
        let lone_caret = name.iter().rev().take_while(|&&b| b == b'^').count() % 2 == 1;
        if lone_caret {
            if name.len() < 63 {
                name.push(b'^');
            } else {
                name.pop();
            }
        }
        // The last color code set, if not the default: end with ^7.
        let mut colored = false;
        let mut i = 0;
        while i < name.len() {
            if name[i] == b'^' {
                match name.get(i + 1) {
                    Some(d @ b'0'..=b'9') => {
                        colored = *d != b'7';
                        i += 2;
                        continue;
                    }
                    Some(b'x') if name.len() > i + 4 && name[i + 2..i + 5].iter().all(u8::is_ascii_hexdigit) => {
                        colored = true;
                        i += 5;
                        continue;
                    }
                    Some(b'^') => {
                        i += 2;
                        continue;
                    }
                    _ => {}
                }
            }
            i += 1;
        }
        if colored && name.len() < 62 {
            name.extend_from_slice(b"^7");
        }
        let name = String::from_utf8_lossy(&name).into_owned();
        let s = self.engine_string(vm, name.as_bytes());
        vm.set_field_int(slot as u32 + 1, self.fields.netname, s);
        self.clients[slot].name = name;
        self.announce_name(slot);
    }

    /// Tell everyone of a name change since the last one sent.
    fn announce_name(&mut self, slot: usize) {
        let c = &self.clients[slot];
        if c.old_name == c.name {
            return;
        }
        if c.begun {
            let text = format!("{} ^7changed name to {}\n", c.old_name, c.name);
            self.broadcast_print(text.as_bytes());
        }
        let c = &mut self.clients[slot];
        c.old_name = c.name.clone();
        let name = c.name.clone();
        put(&mut self.reliable_datagram, |w| {
            w.byte(svc::UPDATENAME);
            w.byte(slot as i32);
            w.string(&name);
        });
    }

    /// `Host_Color`: shirt `top` and pants `bottom` (0 to 15), given to the
    /// program's `SV_ChangeTeam` if it has one, else set directly.
    fn set_color(&mut self, vm: &mut Vm, slot: usize, top: i32, bottom: i32) -> Result<()> {
        let color = (top & 15) * 16 + (bottom & 15);
        let e = slot as u32 + 1;
        if let Some(f) = vm.progs.function("SV_ChangeTeam") {
            vm.set_float(crate::progs::OFS_PARM0, color as f32);
            vm.set_float(self.globals.time as usize, self.time as f32);
            vm.set_int(self.globals.self_ as usize, e as i32);
            vm.execute(f, self)?;
        } else {
            vm.set_field_float(e, self.fields.clientcolors, color as f32);
            vm.set_field_float(e, self.fields.team, ((bottom & 15) + 1) as f32);
            self.set_client_colors(slot, color);
        }
        Ok(())
    }

    /// A client's colors, sent to everyone when they changed.
    pub fn set_client_colors(&mut self, slot: usize, colors: i32) {
        let c = &mut self.clients[slot];
        c.colors = colors;
        if c.old_colors != colors {
            c.old_colors = colors;
            put(&mut self.reliable_datagram, |w| {
                w.byte(svc::UPDATECOLORS);
                w.byte(slot as i32);
                w.byte(colors);
            });
        }
    }

    /// `Host_Pings_f`: the ping and packet loss of every slot, for the
    /// scoreboard (`pingplreport`).
    fn send_pings(&mut self, slot: usize) {
        let mut text = String::from("pingplreport");
        for c in &self.clients {
            let lost = c.connection.as_ref().map_or(0, |conn| conn.packet_loss());
            let moves_lost = c.movement_count.iter().filter(|&&m| m < 0).count();
            let loss = (lost * 100).div_ceil(NETGRAPH_PACKETS);
            let move_loss = (moves_lost * 100).div_ceil(NETGRAPH_PACKETS);
            let ping = ((c.ping * 1000.0 + 0.5).floor() as i32).clamp(0, 9999);
            if move_loss != 0 {
                text.push_str(&format!(" {ping} {loss},{move_loss}"));
            } else {
                text.push_str(&format!(" {ping} {loss}"));
            }
        }
        text.push('\n');
        self.client_commands(slot, text.as_bytes());
    }

    /// `Host_Status_f`'s text, short form.
    fn status_text(&self) -> String {
        let map = self.world.as_ref().map_or("", |w| w.name.as_str());
        let players = self.clients.iter().filter(|c| c.active).count();
        let mut s = format!("host:     {}\nmap:      {map}\nplayers:  {players} active ({} max)\n", self.console.cvars.string("hostname"), self.max_clients);
        for (i, c) in self.clients.iter().enumerate().filter(|(_, c)| c.active) {
            let ping = ((c.ping * 1000.0 + 0.5).floor() as i32).clamp(0, 9999);
            s.push_str(&format!("#{:<2} {:<16.16} {ping:4} {:5}\n", i + 1, c.name, c.frags));
        }
        s
    }

    /// `SV_ReadClientMessage`: run a message from the client in `slot`:
    /// commands, moves, frame acknowledgements. Moves are run at the end
    /// (`SV_ExecuteClientMoves`). A bad message drops the client.
    pub fn read_client_message(&mut self, vm: &mut Vm, slot: usize, data: &[u8]) -> Result<()> {
        let mut r = Reader::new(data);
        let mut moves = Vec::new();
        loop {
            if !self.clients[slot].active {
                return Ok(());
            }
            if r.done() {
                return self.execute_client_moves(vm, slot, &moves);
            }
            let cmd = r.byte();
            if r.bad {
                self.print("SV_ReadClientMessage: badread\n".to_string());
                return self.drop_client(vm, slot, false);
            }
            match cmd {
                1 => {}
                clc::STRINGCMD => {
                    if self.clients[slot].send_signon == 2 {
                        self.clients[slot].send_signon = 0;
                    }
                    let s = r.string_bytes();
                    // A newline then something else could smuggle a
                    // second command: refused.
                    let text = match s.iter().position(|&b| b == b'\n' || b == b'\r') {
                        Some(i) if s[i..].iter().any(|&b| b != b'\n' && b != b'\r') => {
                            let name = self.clients[slot].name.clone();
                            self.print(format!("Received invalid stringcmd from {name}\n"));
                            continue;
                        }
                        Some(i) => &s[..i],
                        None => &s[..],
                    };
                    let text = String::from_utf8_lossy(text).into_owned();
                    let lower = text.to_ascii_lowercase();
                    // The client's version, for the extras of Rust
                    // clients; the game hears it too.
                    if let Some(version) = lower.strip_prefix("clientversion ").or_else(|| lower.strip_prefix("cmd clientversion ")) {
                        self.clients[slot].version = version.trim().trim_matches('"').to_string();
                        self.clients[slot].os = rexuiz_assets::os::Os::from_client_version(&self.clients[slot].version);
                        self.clients[slot].build = rexuiz_assets::os::build_from_client_version(&self.clients[slot].version);
                    }
                    self.typed_command(vm, slot, &text)?;
                }
                clc::DISCONNECT => return self.drop_client(vm, slot, false),
                clc::MOVE => {
                    let m = self.read_client_move(vm, slot, &mut r);
                    if moves.len() < CL_MAX_USERCMDS {
                        moves.push(m);
                    }
                }
                // `clc_ackdownloaddata`: a block arrived; a gap sends again
                // from the first missing byte.
                clc::ACKDOWNLOADDATA => {
                    let (start, count) = (r.long(), r.short());
                    self.download_acknowledged(slot, start, count);
                }
                // Ignored until the client has begun: it may come from
                // the previous map.
                clc::ACKFRAME => {
                    let n = r.long();
                    let send_entity = self.fields.send_entity;
                    let c = &mut self.clients[slot];
                    if c.begun {
                        c.frames.ack(&mut c.latest_frame, n, |e| vm.field_int(e, send_entity) != 0);
                    }
                }
                _ => {
                    self.print(format!("SV_ReadClientMessage: unknown command char {cmd}\n"));
                    return self.drop_client(vm, slot, false);
                }
            }
        }
    }

    /// `SV_ReadClientMove`: one `clc_move` (DP7's form), with the impulse
    /// and buttons of a move not yet applied kept, and the move count of
    /// its sequence noted for the movement loss.
    fn read_client_move(&mut self, vm: &Vm, slot: usize, r: &mut Reader) -> UserCmd {
        let mut m = UserCmd { sequence: r.long() as u32, ..UserCmd::default() };
        let t = f64::from(r.float());
        m.client_time = t;
        m.receive_time = self.time;
        m.time = t.min(m.receive_time + self.frame_time);
        for a in &mut m.view_angles {
            *a = r.angle16();
        }
        for v in &mut m.movement {
            *v = r.short() as f32;
        }
        m.buttons = r.long();
        m.impulse = r.byte();
        m.cursor_screen = [r.short() as f32 / 32767.0, r.short() as f32 / 32767.0];
        m.cursor_start = [r.float(), r.float(), r.float()];
        m.cursor_impact = [r.float(), r.float(), r.float()];
        m.cursor_entity = r.ushort();
        if m.cursor_entity >= vm.max_edicts || self.is_free(m.cursor_entity) {
            m.cursor_entity = 0;
        }
        let c = &mut self.clients[slot];
        if !c.cmd.applied {
            if m.impulse == 0 {
                m.impulse = c.cmd.impulse;
            }
            m.buttons |= c.cmd.buttons;
        }
        if m.sequence != 0 {
            let at = |s: u32| s as usize % NETGRAPH_PACKETS;
            if m.sequence > c.movement_highest_seen {
                if c.movement_highest_seen != 0 {
                    let gap = m.sequence - c.movement_highest_seen - 1;
                    if (gap as usize) < NETGRAPH_PACKETS {
                        for u in 0..gap {
                            c.movement_count[at(c.movement_highest_seen + 1 + u)] = -1;
                        }
                    } else {
                        c.movement_count.fill(-1);
                    }
                }
                c.movement_count[at(m.sequence)] = 1;
                c.movement_highest_seen = m.sequence;
            } else if c.movement_count[at(m.sequence)] >= 0 {
                c.movement_count[at(m.sequence)] += 1;
            }
        } else {
            c.movement_highest_seen = 0;
            c.movement_count.fill(0);
        }
        m
    }

    /// `SV_ExecuteClientMoves`: the moves of one packet. A predicting
    /// client (`sv_clmovement_enable`, a walking player) has each new move
    /// run at once for its own length, as the client ran it; otherwise the
    /// last move is kept for the next frame, with the buttons and impulse
    /// of those it replaces.
    fn execute_client_moves(&mut self, vm: &mut Vm, slot: usize, moves: &[UserCmd]) -> Result<()> {
        let Some(last) = moves.last().copied() else { return Ok(()) };
        if !self.clients[slot].begun {
            return Ok(());
        }
        let cvars = &self.console.cvars;
        let (enable, timeout) = (cvars.number("sv_clmovement_enable") != 0.0, f64::from(cvars.number("sv_clmovement_inputtimeout")));
        let (min_ping, disable_time) = (cvars.number("sv_clmovement_minping"), f64::from(cvars.number("sv_clmovement_minping_disabletime")));
        if ((last.receive_time - last.time).max(0.0) * 1000.0).ceil() < f64::from(min_ping) {
            self.clients[slot].clmovement_disable_timeout = self.realtime + disable_time / 1000.0;
        }
        let e = slot as u32 + 1;
        let f = self.fields;
        let prediction = vm.field_float(e, f.disableclientprediction);
        let walking = vm.field_float(e, f.movetype) == crate::server::movetype::WALK;
        if last.sequence != 0 && enable && timeout > 0.0 && self.clients[slot].clmovement_disable_timeout <= self.realtime && (prediction == -1.0 || (walking && prediction == 0.0)) {
            for (i, m) in moves.iter().enumerate() {
                let c = &mut self.clients[slot];
                if !(c.move_sequence < m.sequence || i == moves.len() - 1) {
                    continue;
                }
                let mut m = *m;
                m.time = m.time.clamp(self.time - 1.0, self.time).max(c.cmd.time);
                let length = (m.time - c.cmd.time).clamp(0.0, 0.1_f64.min(timeout));
                c.clmovement_inputtimeout = timeout;
                if length < 0.0005 {
                    if c.move_sequence != 0 && m.sequence > c.move_sequence {
                        c.movement_count[m.sequence as usize % NETGRAPH_PACKETS] = -1;
                    }
                    continue;
                }
                c.cmd = m;
                c.move_sequence = m.sequence;
                c.ping = c.cmd.receive_time - c.cmd.time;
                let saved = self.frame_time;
                let g = self.globals;
                let old_global = vm.float(g.frametime as usize);
                if length > 0.05 {
                    self.frame_time = length * 0.5;
                    vm.set_float(g.frametime as usize, self.frame_time as f32);
                    self.client_move_physics(vm, e)?;
                } else {
                    self.frame_time = length;
                }
                vm.set_float(g.frametime as usize, self.frame_time as f32);
                self.client_move_physics(vm, e)?;
                self.frame_time = saved;
                vm.set_float(g.frametime as usize, old_global);
            }
        } else {
            let c = &mut self.clients[slot];
            let mut keep = last;
            for m in &moves[..moves.len() - 1] {
                if c.cmd.time < m.time {
                    keep.buttons |= m.buttons;
                    if m.impulse != 0 {
                        keep.impulse = m.impulse;
                    }
                }
            }
            c.cmd = keep;
            c.cmd.time = c.cmd.time.max(self.time);
            c.move_sequence = 0;
            c.clmovement_inputtimeout = 0.0;
        }
        let c = &mut self.clients[slot];
        c.ping = c.cmd.receive_time - c.cmd.client_time;
        Ok(())
    }

    /// `SV_ApplyClientMove`: the client's last move into its entity's
    /// buttons, impulse, view angles, movement, cursor and ping fields.
    pub fn apply_client_move(&mut self, vm: &mut Vm, e: u32) {
        let slot = e as usize - 1;
        let c = &mut self.clients[slot];
        let m = c.cmd;
        if m.receive_time == 0.0 {
            return;
        }
        c.cmd.applied = true;
        c.cmd.impulse = 0;
        let lost = c.connection.as_ref().map_or(0, |conn| conn.packet_loss());
        let moves_lost = c.movement_count.iter().filter(|&&n| n < 0).count();
        let ping = c.ping;
        let f = self.fields;
        let b = |shift: i32| ((m.buttons >> shift) & 1) as f32;
        vm.set_field_float(e, f.button0, b(0));
        vm.set_field_float(e, f.button2, b(1));
        if m.impulse != 0 {
            vm.set_field_float(e, f.impulse, m.impulse as f32);
        }
        vm.set_field_vector(e, f.v_angle, m.view_angles);
        for (field, shift) in [(f.button3, 2), (f.button4, 3), (f.button5, 4), (f.button6, 5), (f.button7, 6), (f.button8, 7), (f.button9, 11), (f.button10, 12), (f.button11, 13), (f.button12, 14), (f.button13, 15), (f.button14, 16), (f.button15, 17), (f.button16, 18), (f.buttonuse, 8), (f.buttonchat, 9), (f.cursor_active, 10)] {
            vm.set_field_float(e, field, b(shift));
        }
        vm.set_field_vector(e, f.movement, m.movement);
        vm.set_field_vector(e, f.cursor_screen, [m.cursor_screen[0], m.cursor_screen[1], 0.0]);
        vm.set_field_vector(e, f.cursor_trace_start, m.cursor_start);
        vm.set_field_vector(e, f.cursor_trace_endpos, m.cursor_impact);
        vm.set_field_int(e, f.cursor_trace_ent, m.cursor_entity as i32);
        vm.set_field_float(e, f.ping, (ping * 1000.0) as f32);
        vm.set_field_float(e, f.ping_packetloss, lost as f32 / NETGRAPH_PACKETS as f32);
        vm.set_field_float(e, f.ping_movementloss, moves_lost as f32 / NETGRAPH_PACKETS as f32);
    }

    /// `SV_SetIdealPitch`: on the ground, the pitch the slope ahead
    /// suggests, from six traces down in front of the player.
    fn set_ideal_pitch(&mut self, vm: &mut Vm, e: u32) {
        const ON_EPSILON: f32 = 0.1;
        let f = self.fields;
        if vm.field_float(e, f.flags) as i32 & FL_ONGROUND == 0 {
            return;
        }
        let yaw = vm.field_vector(e, f.angles)[1].to_radians();
        let (sin, cos) = yaw.sin_cos();
        let (origin, view) = (vm.field_vector(e, f.origin), vm.field_vector(e, f.view_ofs));
        let mut z = [0.0; 6];
        for (i, zi) in z.iter_mut().enumerate() {
            let d = (i as f32 + 3.0) * 12.0;
            let top = [origin[0] + cos * d, origin[1] + sin * d, origin[2] + view[2]];
            let bottom = [top[0], top[1], top[2] - 160.0];
            let t = self.trace(vm, top, [0.0; 3], [0.0; 3], bottom, crate::world::kind::NOMONSTERS, e, rexuiz_assets::collision::supercontents::SOLID);
            if t.trace.start_solid || t.trace.fraction == 1.0 {
                return;
            }
            *zi = top[2] + t.trace.fraction * (bottom[2] - top[2]);
        }
        let (mut dir, mut steps) = (0.0_f32, 0);
        for j in 1..z.len() {
            let step = z[j] - z[j - 1];
            if step > -ON_EPSILON && step < ON_EPSILON {
                continue;
            }
            if dir != 0.0 && (step - dir > ON_EPSILON || step - dir < -ON_EPSILON) {
                return;
            }
            steps += 1;
            dir = step;
        }
        if dir == 0.0 {
            vm.set_field_float(e, f.idealpitch, 0.0);
        } else if steps >= 2 {
            vm.set_field_float(e, f.idealpitch, -dir * self.console.cvars.number("sv_idealpitchscale"));
        }
    }

    /// `SV_WriteClientdataToMessage`: the damage taken, a forced view
    /// angle and `svc_clientdata` of entity `e` (the player, or the one
    /// its `clientdataent` names) for the client in `slot`. Returns the
    /// stats the client should have, for the entity frame.
    pub fn write_clientdata(&mut self, vm: &mut Vm, slot: usize, e: u32, msg: &mut Vec<u8>) -> [i32; MAX_CL_STATS] {
        let f = self.fields;
        let (take, save) = (vm.field_float(e, f.dmg_take), vm.field_float(e, f.dmg_save));
        if take != 0.0 || save != 0.0 {
            let other = vm.field_int(e, f.dmg_inflictor).max(0) as u32;
            let (o, mins, maxs) = (vm.field_vector(other, f.origin), vm.field_vector(other, f.mins), vm.field_vector(other, f.maxs));
            put(msg, |w| {
                w.byte(svc::DAMAGE);
                w.byte(save as i32);
                w.byte(take as i32);
                for i in 0..3 {
                    w.coord(o[i] + 0.5 * (mins[i] + maxs[i]), PROTOCOL);
                }
            });
            vm.set_field_float(e, f.dmg_take, 0.0);
            vm.set_field_float(e, f.dmg_save, 0.0);
        }
        self.set_ideal_pitch(vm, slot as u32 + 1);
        let own = slot as u32 + 1;
        if own != e {
            let a = vm.field_vector(e, f.v_angle);
            put(msg, |w| {
                w.byte(svc::SETANGLE);
                for x in a {
                    w.angle(x, PROTOCOL);
                }
            });
        } else {
            if vm.field_float(e, f.fixangle) != 0.0 {
                self.clients[slot].fixangle = Some(vm.field_vector(e, f.angles));
                vm.set_field_float(e, f.fixangle, 0.0);
            }
            if let Some(a) = self.clients[slot].fixangle.take() {
                put(msg, |w| {
                    w.byte(svc::SETANGLE);
                    for x in a {
                        w.angle(x, PROTOCOL);
                    }
                });
            }
        }
        let g = self.globals;
        let serverflags = if g.serverflags == u32::MAX { 0 } else { vm.float(g.serverflags as usize) as i32 };
        let items = vm.field_float(e, f.items) as i32 | ((vm.field_float(e, f.items2) as i32) << 23) | (serverflags << 28);
        let weapon_model = String::from_utf8_lossy(vm.string(vm.field_int(e, f.weaponmodel))).into_owned();
        if weapon_model != self.clients[slot].weapon_model {
            let index = self.model_index(&weapon_model, true).unwrap_or(0);
            let c = &mut self.clients[slot];
            c.weapon_model = weapon_model;
            c.weapon_model_index = index as i32;
        }
        let mut viewzoom = (vm.field_float(e, f.viewzoom) * 255.0) as i32;
        if viewzoom == 0 {
            viewzoom = 255;
        }
        let mut bits = 0;
        if vm.field_float(e, f.flags) as i32 & FL_ONGROUND != 0 {
            bits |= su::ONGROUND;
        }
        if vm.field_float(e, f.waterlevel) >= 2.0 {
            bits |= su::INWATER;
        }
        if vm.field_float(e, f.idealpitch) != 0.0 {
            bits |= su::IDEALPITCH;
        }
        let (punch, punchvec, velocity) = (vm.field_vector(e, f.punchangle), vm.field_vector(e, f.punchvector), vm.field_vector(e, f.velocity));
        for i in 0..3 {
            if punch[i] != 0.0 {
                bits |= su::PUNCH1 << i;
            }
            if punchvec[i] != 0.0 {
                bits |= su::PUNCHVEC1 << i;
            }
            if velocity[i] != 0.0 {
                bits |= su::VELOCITY1 << i;
            }
        }
        let mut gravity = vm.field_float(e, f.gravity);
        if gravity == 0.0 {
            gravity = 1.0;
        }
        let num = |ofs: u32| vm.field_float(e, ofs) as i32;
        let global = |ofs: u32| if ofs == u32::MAX { 0 } else { vm.float(ofs as usize) as i32 };
        let mut stats = [0i32; MAX_CL_STATS];
        stats[stat::VIEWHEIGHT] = vm.field_vector(e, f.view_ofs)[2] as i32;
        stats[stat::ITEMS] = items;
        stats[stat::WEAPONFRAME] = num(f.weaponframe);
        stats[stat::ARMOR] = num(f.armorvalue);
        stats[stat::WEAPON] = self.clients[slot].weapon_model_index;
        stats[stat::HEALTH] = num(f.health);
        stats[stat::AMMO] = num(f.currentammo);
        stats[stat::SHELLS] = num(f.ammo_shells);
        stats[stat::NAILS] = num(f.ammo_nails);
        stats[stat::ROCKETS] = num(f.ammo_rockets);
        stats[stat::CELLS] = num(f.ammo_cells);
        stats[stat::ACTIVEWEAPON] = num(f.weapon);
        stats[stat::VIEWZOOM] = viewzoom;
        stats[stat::TOTALSECRETS] = global(g.total_secrets);
        stats[stat::TOTALMONSTERS] = global(g.total_monsters);
        let cv = |name: &str| self.console.cvars.number(name);
        stats[stat::MOVEFLAGS] = MOVEFLAG_VALID
            | if cv("sv_gameplayfix_q2airaccelerate") != 0.0 { MOVEFLAG_Q2AIRACCELERATE } else { 0 }
            | if cv("sv_gameplayfix_nogravityonground") != 0.0 { MOVEFLAG_NOGRAVITYONGROUND } else { 0 }
            | if cv("sv_gameplayfix_gravityunaffectedbyticrate") != 0.0 { MOVEFLAG_GRAVITYUNAFFECTEDBYTICRATE } else { 0 };
        let accelerate = cv("sv_accelerate");
        let or_accel = |v: f32| if v >= 0.0 { v } else { accelerate };
        let floats = [
            (stat::MOVEVARS_TICRATE, cv("sys_ticrate")),
            (stat::MOVEVARS_TIMESCALE, cv("slowmo")),
            (stat::MOVEVARS_GRAVITY, cv("sv_gravity")),
            (stat::MOVEVARS_STOPSPEED, cv("sv_stopspeed")),
            (stat::MOVEVARS_MAXSPEED, cv("sv_maxspeed")),
            (stat::MOVEVARS_SPECTATORMAXSPEED, cv("sv_maxspeed")),
            (stat::MOVEVARS_ACCELERATE, accelerate),
            (stat::MOVEVARS_AIRACCELERATE, or_accel(cv("sv_airaccelerate"))),
            (stat::MOVEVARS_WATERACCELERATE, or_accel(cv("sv_wateraccelerate"))),
            (stat::MOVEVARS_ENTGRAVITY, gravity),
            (stat::MOVEVARS_JUMPVELOCITY, cv("sv_jumpvelocity")),
            (stat::MOVEVARS_EDGEFRICTION, cv("edgefriction")),
            (stat::MOVEVARS_MAXAIRSPEED, cv("sv_maxairspeed")),
            (stat::MOVEVARS_STEPHEIGHT, cv("sv_stepheight")),
            (stat::MOVEVARS_AIRACCEL_QW, cv("sv_airaccel_qw")),
            (stat::MOVEVARS_AIRACCEL_QW_STRETCHFACTOR, cv("sv_airaccel_qw_stretchfactor")),
            (stat::MOVEVARS_AIRACCEL_SIDEWAYS_FRICTION, cv("sv_airaccel_sideways_friction")),
            (stat::MOVEVARS_FRICTION, cv("sv_friction")),
            (stat::MOVEVARS_WATERFRICTION, if cv("sv_waterfriction") >= 0.0 { cv("sv_waterfriction") } else { cv("sv_friction") }),
            (stat::MOVEVARS_AIRSTOPACCELERATE, cv("sv_airstopaccelerate")),
            (stat::MOVEVARS_AIRSTRAFEACCELERATE, cv("sv_airstrafeaccelerate")),
            (stat::MOVEVARS_MAXAIRSTRAFESPEED, cv("sv_maxairstrafespeed")),
            (stat::MOVEVARS_AIRSTRAFEACCEL_QW, cv("sv_airstrafeaccel_qw")),
            (stat::MOVEVARS_AIRCONTROL, cv("sv_aircontrol")),
            (stat::MOVEVARS_AIRCONTROL_POWER, cv("sv_aircontrol_power")),
            (stat::MOVEVARS_AIRCONTROL_PENALTY, cv("sv_aircontrol_penalty")),
            (stat::MOVEVARS_WARSOWBUNNY_AIRFORWARDACCEL, cv("sv_warsowbunny_airforwardaccel")),
            (stat::MOVEVARS_WARSOWBUNNY_ACCEL, cv("sv_warsowbunny_accel")),
            (stat::MOVEVARS_WARSOWBUNNY_TOPSPEED, cv("sv_warsowbunny_topspeed")),
            (stat::MOVEVARS_WARSOWBUNNY_TURNACCEL, cv("sv_warsowbunny_turnaccel")),
            (stat::MOVEVARS_WARSOWBUNNY_BACKTOSIDERATIO, cv("sv_warsowbunny_backtosideratio")),
            (stat::MOVEVARS_AIRSPEEDLIMIT_NONQW, cv("sv_airspeedlimit_nonqw")),
            (stat::FRAGLIMIT, cv("fraglimit")),
            (stat::TIMELIMIT, cv("timelimit")),
        ];
        for (i, v) in floats {
            stats[i] = v.to_bits() as i32;
        }
        if bits >= 65536 {
            bits |= su::EXTEND1;
        }
        if bits >= 16_777_216 {
            bits |= su::EXTEND2;
        }
        let idealpitch = vm.field_float(e, f.idealpitch) as i32;
        put(msg, |w| {
            w.byte(svc::CLIENTDATA);
            w.short(bits);
            if bits & su::EXTEND1 != 0 {
                w.byte(bits >> 16);
            }
            if bits & su::EXTEND2 != 0 {
                w.byte(bits >> 24);
            }
            if bits & su::IDEALPITCH != 0 {
                w.byte(idealpitch);
            }
            for i in 0..3 {
                if bits & (su::PUNCH1 << i) != 0 {
                    w.angle16(punch[i]);
                }
                if bits & (su::PUNCHVEC1 << i) != 0 {
                    w.float(punchvec[i]);
                }
                if bits & (su::VELOCITY1 << i) != 0 {
                    w.float(velocity[i]);
                }
            }
        });
        stats
    }

    /// `SV_UpdateToReliableMessages`: each slot's name, colors, model,
    /// skin, camera and frags from its entity, changes announced; then the
    /// frame's reliable data goes to every client past `ClientConnect`.
    fn update_to_reliable_messages(&mut self, vm: &mut Vm) {
        let f = self.fields;
        for slot in 0..self.clients.len() {
            let e = slot as u32 + 1;
            let name = String::from_utf8_lossy(vm.string(vm.field_int(e, f.netname))).into_owned();
            let s = self.engine_string(vm, name.as_bytes());
            vm.set_field_int(e, f.netname, s);
            self.clients[slot].name = name;
            self.announce_name(slot);
            let colors = vm.field_float(e, f.clientcolors) as i32;
            self.set_client_colors(slot, colors);
            let model = String::from_utf8_lossy(vm.string(vm.field_int(e, f.playermodel))).into_owned();
            let skin = String::from_utf8_lossy(vm.string(vm.field_int(e, f.playerskin))).into_owned();
            self.clients[slot].player_model = model;
            self.clients[slot].player_skin = skin;
            let camera = vm.field_int(e, f.clientcamera);
            if camera > 0 {
                let camera = if camera as u32 >= vm.max_edicts || self.is_free(camera as u32) { e as i32 } else { camera };
                let c = &mut self.clients[slot];
                if c.camera != camera {
                    c.camera = camera;
                    self.write_to_client(slot, |w| {
                        w.byte(svc::SETVIEW);
                        w.short(camera);
                    });
                }
            }
            let c = &mut self.clients[slot];
            c.frags = vm.field_float(e, f.frags) as i32;
            // Rexuiz's scoreboard shows a person still joining as -666.
            if !c.begun && c.connection.is_some() {
                c.frags = -666;
            }
            if c.old_frags != c.frags {
                c.old_frags = c.frags;
                let frags = c.frags;
                put(&mut self.reliable_datagram, |w| {
                    w.byte(svc::UPDATEFRAGS);
                    w.byte(slot as i32);
                    w.short(frags);
                });
            }
        }
        let data = std::mem::take(&mut self.reliable_datagram);
        for c in &mut self.clients {
            if (c.begun || c.client_connect_called)
                && let Some(conn) = c.connection.as_mut()
            {
                conn.channel.reliable.extend_from_slice(&data);
            }
        }
    }

    /// `SV_WriteUnreliableMessages`: as many whole pieces of the client's
    /// unreliable message as fit in `max` bytes (`max2` if only one).
    fn write_unreliable(c: &mut Client, msg: &mut Vec<u8>, max: usize, max2: usize) {
        if c.split_points.is_empty() {
            return;
        }
        let mut count = 1;
        while count < c.split_points.len() && msg.len() + c.split_points[count] <= max {
            count += 1;
        }
        let max = if count == 1 { max2 } else { max };
        let split = c.split_points[count - 1];
        if msg.len() + split <= max {
            msg.extend_from_slice(&c.unreliable[..split]);
        }
        c.unreliable.drain(..split);
        c.split_points.drain(..count);
        for p in &mut c.split_points {
            *p -= split;
        }
    }

    /// `SV_Download_f`: client `slot` asks for file `words[1]`. The client
    /// game is always offered (uncompressed: `deflate` is not used); other
    /// files only when `sv_allowdownloads` allows, and only loose files,
    /// not configs, the `dlcache` or archives unless the
    /// `sv_allowdownloads_*` cvars say so. The client is told the size
    /// (`cl_downloadbegin`), or `stopdownload` with the reason.
    fn start_download(&mut self, slot: usize, words: &[String]) {
        let refuse = |e: &mut Self, why: String| {
            e.client_print(slot, why.as_bytes());
            e.client_commands(slot, b"\nstopdownload\n");
        };
        let Some(name) = words.get(1).cloned() else {
            self.client_print(slot, b"usage: download <filename> {<extensions>}*\n       supported extensions: deflate\n");
            return;
        };
        if rexuiz_assets::vfs::nasty_path(&name) {
            self.client_print(slot, format!("Download rejected: nasty filename \"{name}\"\n").as_bytes());
            return;
        }
        if self.clients[slot].download.take().is_some() {
            // A new request aborts the one going on.
            self.client_commands(slot, b"\nstopdownload\n");
        }
        let csqc = self.csqc.as_ref().filter(|c| c.name == name).map(|c| c.data.clone()).or_else(|| self.rust_client_pack(slot, &name));
        let data = match csqc {
            Some(data) => data,
            None => {
                let cvars = &self.console.cvars;
                let allowed = |n: &str| cvars.number(n) != 0.0;
                if !allowed("sv_allowdownloads") {
                    self.client_print(slot, b"Downloads are disabled on this server\n");
                    self.client_commands(slot, b"\nstopdownload\n");
                    return;
                }
                let extension = name.rsplit_once('.').map_or("", |(_, e)| e).to_ascii_lowercase();
                let pack = self.files.which_pack(&name);
                let tail = "\nYou must separately download or purchase the data archives for this game/mod to get this file\n";
                let why = if !self.files.exists(&name) {
                    Some(format!("Download rejected: server does not have the file \"{name}\"\nYou may need to separately download or purchase the data archives for this game/mod to get this file\n"))
                } else if let Some(pack) = pack.filter(|_| !allowed("sv_allowdownloads_inarchive")) {
                    Some(format!("Download rejected: file \"{name}\" is in an archive (\"{pack}\"){tail}"))
                } else if extension == "cfg" && !allowed("sv_allowdownloads_config") {
                    Some(format!("Download rejected: file \"{name}\" is a .cfg file which is forbidden for security reasons{tail}"))
                } else if name.to_ascii_lowercase().starts_with("dlcache/") && !allowed("sv_allowdownloads_dlcache") {
                    Some(format!("Download rejected: file \"{name}\" is in the dlcache/ directory which is forbidden for security reasons{tail}"))
                } else if ["pak", "pk3", "cgf"].contains(&extension.as_str()) && !allowed("sv_allowdownloads_archive") {
                    Some(format!("Download rejected: file \"{name}\" is an archive{tail}"))
                } else {
                    None
                };
                if let Some(why) = why {
                    return refuse(self, why);
                }
                match self.files.read(&name) {
                    Some(d) if d.len() <= 1 << 30 => d,
                    Some(_) => return refuse(self, format!("Download rejected: file \"{name}\" is very large\n")),
                    None => return refuse(self, format!("Download rejected: server could not open the file \"{name}\"\n")),
                }
            }
        };
        self.client_commands(slot, format!("\ncl_downloadbegin {} {name}\n", data.len()).as_bytes());
        let c = &mut self.clients[slot];
        c.download = Some(Download { name, data, ..Download::default() });
        // Make sure the message goes out.
        c.send_signon = 1;
    }

    /// A Rust client's extra (`sv_rust_packdownloads`): a pack this
    /// server offers at `udp:/` for its map (`curl --pak`), read whole
    /// from where it is mounted, `dlcache` included. The engine's checks
    /// refuse archives and the `dlcache` by default, so for other clients
    /// `udp:/` packs stay refused, as on Rexuiz's servers. `None` when the
    /// client is not `rexuiz-rs`, the pack is not offered or unreadable.
    fn rust_client_pack(&self, slot: usize, name: &str) -> Option<Vec<u8>> {
        if !self.clients[slot].version.starts_with("rexuiz-rs") || self.console.cvars.number("sv_rust_packdownloads") == 0.0 {
            return None;
        }
        let offered = self.curl_requirements().lines().any(|l| l.starts_with("curl --pak") && l.ends_with(&format!(" udp:/{name}")));
        if !offered {
            return None;
        }
        let data = std::fs::read(self.files.pack_path(name)?).ok()?;
        (data.len() <= 1 << 30).then_some(data)
    }

    /// `clc_ackdownloaddata`: the client got `count` bytes at `start`. The
    /// block it expected moves the mark on, and the last one finishes the
    /// download (`cl_downloadfinished` with the size and CRC); any other
    /// means blocks were lost, so sending resumes at the mark.
    fn download_acknowledged(&mut self, slot: usize, start: i32, count: i32) {
        let Some(d) = self.clients[slot].download.as_mut().filter(|d| d.started) else { return };
        if usize::try_from(start).ok() != Some(d.expected) {
            d.position = d.expected;
            return;
        }
        d.expected = (i64::from(start) + i64::from(count)).max(0) as usize;
        if d.expected >= d.data.len() {
            let text = format!("\ncl_downloadfinished {} {} {}\n", d.data.len(), rexuiz_assets::text::crc16(&d.data, false), d.name);
            self.clients[slot].download = None;
            self.client_commands(slot, text.as_bytes());
        }
    }

    /// `SV_SendClientDatagram`: the frame's packet for the client in
    /// `slot`: once begun, the time, its data and its share of the
    /// unreliable messages; before, a `svc_nop` every 5 seconds. The
    /// reliable message goes along when the channel is free, except
    /// between stages 1 and 2 of the sign-on.
    fn send_client_datagram(&mut self, vm: &mut Vm, slot: usize) -> Result<()> {
        let mut msg = Vec::new();
        let max2 = 1400;
        // While downloading, entities take half the packet at most.
        let max = if self.clients[slot].download.is_some() { max2 / 2 } else { max2 };
        if self.clients[slot].begun {
            let e = slot as u32 + 1;
            let data_ent = vm.field_int(e, self.fields.clientdataent);
            let source = if data_ent > 0 { data_ent as u32 } else { e };
            let time = self.time as f32;
            put(&mut msg, |w| {
                w.byte(svc::TIME);
                w.float(time);
            });
            let mut stats = self.write_clientdata(vm, slot, source, &mut msg);
            self.update_custom_stats(vm, source, &mut stats);
            let c = &mut self.clients[slot];
            c.frames.update_stats(&mut c.stats, &stats);
            Self::write_unreliable(&mut self.clients[slot], &mut msg, max / 2, max2);
            self.write_entities_to_client(vm, slot, &mut msg, max)?;
        } else if self.realtime > self.clients[slot].keepalive_time {
            self.clients[slot].keepalive_time = self.realtime + 5.0;
            msg.push(svc::NOP as u8);
        }
        // Download data in the room left. At the end of the file, empty
        // blocks keep going: their acknowledgements reveal lost ones.
        let room = (max * 2).min(max2) as i64 - msg.len() as i64 - 7;
        if let Some(d) = self.clients[slot].download.as_mut().filter(|d| d.started && room > 0) {
            let start = d.position.min(d.data.len());
            let block = &d.data[start..(start + room as usize).min(d.data.len())];
            d.position = start + block.len();
            put(&mut msg, |w| {
                w.byte(svc::DOWNLOADDATA);
                w.long(start as i32);
                w.short(block.len() as i32);
                w.bytes(block);
            });
        }
        let realtime = self.realtime;
        let c = &mut self.clients[slot];
        let suppress = c.send_signon == 2;
        let Some(conn) = c.connection.as_mut() else { return Ok(()) };
        match conn.channel.send(realtime, &msg, suppress) {
            Some(packets) => self.outbox.extend(packets.into_iter().map(|p| (conn.address, p))),
            None => c.overflowed = true,
        }
        if c.send_signon == 1 && conn.channel.reliable.is_empty() {
            c.send_signon = 2;
        }
        // A Rust client's extra: more blocks, each in a packet of its own
        // (`sv_rust_downloadblocks`). A lost one shows as a gap in the
        // acknowledgements, and sending goes back to it.
        let extra = if c.version.starts_with("rexuiz-rs") { self.console.cvars.number("sv_rust_downloadblocks").clamp(0.0, 64.0) as usize } else { 0 };
        for _ in 0..extra {
            let c = &mut self.clients[slot];
            let Some(d) = c.download.as_mut().filter(|d| d.started && d.position < d.data.len()) else { break };
            let Some(conn) = c.connection.as_mut() else { break };
            let start = d.position;
            let block = &d.data[start..(start + max2 - 7).min(d.data.len())];
            d.position = start + block.len();
            let mut msg = Vec::new();
            put(&mut msg, |w| {
                w.byte(svc::DOWNLOADDATA);
                w.long(start as i32);
                w.short(block.len() as i32);
                w.bytes(block);
            });
            if let Some(packets) = conn.channel.send(realtime, &msg, true) {
                self.outbox.extend(packets.into_iter().map(|p| (conn.address, p)));
            }
        }
        Ok(())
    }

    /// `SV_SendClientMessages`: the broadcast and reliable data to the
    /// clients, then each one's packet. A client whose message grew too
    /// big is dropped.
    pub fn send_client_messages(&mut self, vm: &mut Vm) -> Result<()> {
        self.flush_broadcast();
        self.update_to_reliable_messages(vm);
        self.send_armor_glow(vm);
        self.send_os(vm);
        let mut prepared = false;
        for slot in 0..self.clients.len() {
            let c = &self.clients[slot];
            if !c.active || c.connection.is_none() {
                continue;
            }
            if c.overflowed || c.connection.as_ref().is_some_and(|conn| conn.channel.reliable.len() > rexuiz_assets::netchan::NET_MAXMESSAGE) {
                self.drop_client(vm, slot, true)?;
                continue;
            }
            // Once a frame, before the first client.
            if !prepared {
                prepared = true;
                self.prepare_entities_for_sending(vm);
            }
            self.send_client_datagram(vm, slot)?;
        }
        self.cleanup_entities(vm);
        Ok(())
    }

    /// The Rust viewer's armour glow (`sv_armor_glow`, an extra of this
    /// server): each `rexuiz-rs` client in the game is told, in a
    /// `rs_armor` command, the armour of the living players it may see,
    /// rounded to 5. Sent when that changes, at most every
    /// [`ARMOR_GLOW_INTERVAL`] seconds, and again every
    /// [`ARMOR_GLOW_RESEND`] seconds (a new map clears the viewer's).
    /// `rs_marks` comes first, `sv_armor_glow_style`: a viewer shows none
    /// of this, the powerups' auras neither, unless told.
    /// Other clients get nothing: the game's own code never sends other
    /// players' armour.
    fn send_armor_glow(&mut self, vm: &Vm) {
        // How to show it (`marks::Style` in the viewer); off sends nobody's.
        let style = (self.console.cvars.number("sv_armor_glow_style") as i32).clamp(0, 2);
        let mode = if style == 0 { 0 } else { self.console.cvars.number("sv_armor_glow") as i32 };
        let teamplay = self.console.cvars.number("teamplay") > 0.0;
        let f = self.fields;
        // Rexuiz draws a player with another entity, its `body`
        // (`player_body_spawn`), and the torso of a split model with the
        // body's `weaponentity`; the player's own entity has no model.
        let game_field = |name: &str| vm.progs.field(name).map(|d| d.ofs);
        let (body, torso) = (game_field("body"), game_field("weaponentity"));
        let players: Vec<ArmorGlowPlayer> = (0..self.clients.len())
            .filter(|&slot| self.clients[slot].active && self.clients[slot].spawned)
            .flat_map(|slot| {
                let e = slot as u32 + 1;
                let player = ArmorGlowPlayer {
                    entity: e,
                    team: vm.field_float(e, f.team),
                    armor: vm.field_float(e, f.armorvalue),
                    health: vm.field_float(e, f.health),
                    alive: vm.string(vm.field_int(e, f.classname)) == b"player" && vm.field_float(e, f.health) > 0.0 && vm.field_float(e, f.deadflag) == 0.0,
                };
                drawn_bodies(e, |entity, field| field.map_or(0, |ofs| vm.field_int(entity, ofs).max(0) as u32), body, torso)
                    .into_iter()
                    .map(move |entity| ArmorGlowPlayer { entity, ..player })
            })
            .collect();
        // Megahealth shows as more health than players spawn with.
        let above = self.console.cvars.number("g_balance_health_start").max(100.0);
        let realtime = self.realtime;
        for slot in 0..self.clients.len() {
            let c = &self.clients[slot];
            if !c.active || !c.begun || c.connection.is_none() || !c.version.starts_with("rexuiz-rs") {
                continue;
            }
            let viewer = vm.field_float(slot as u32 + 1, f.team);
            let line = format!("rs_marks {style}\n{}\n{}", armor_glow_line(&players, viewer, mode, teamplay), mega_line(&players, viewer, mode, teamplay, above));
            let since = realtime - c.armor_glow_time;
            if (line != c.armor_glow && since >= ARMOR_GLOW_INTERVAL) || since >= ARMOR_GLOW_RESEND {
                self.client_commands(slot, format!("\n{line}\n").as_bytes());
                let c = &mut self.clients[slot];
                c.armor_glow = line;
                c.armor_glow_time = realtime;
            }
        }
    }

    /// `rs_os` and `rs_build`: send each Rust viewer the systems and
    /// build numbers of the players whose Rust viewer tells them
    /// (`sv_client_os`, 1; 0 sends none), for its scoreboard; and
    /// `rs_flags`, the bodies to draw a country flag on
    /// (`sv_player_flags`, 1; 0 sends none). On a
    /// change, at most every [`ARMOR_GLOW_INTERVAL`] seconds, and again
    /// every [`ARMOR_GLOW_RESEND`] seconds.
    fn send_os(&mut self, vm: &Vm) {
        let share = self.console.cvars.number("sv_client_os") != 0.0;
        let active = || self.clients.iter().enumerate().filter(move |(_, c)| share && c.active);
        let systems: Vec<(u32, Option<rexuiz_assets::os::Os>)> = active().map(|(slot, c)| (slot as u32 + 1, c.os)).collect();
        let builds: Vec<(u32, Option<u32>)> = active().map(|(slot, c)| (slot as u32 + 1, c.build)).collect();
        let flags = self.console.cvars.number("sv_player_flags") != 0.0;
        let (body, torso) = (vm.progs.field("body").map(|d| d.ofs), vm.progs.field("weaponentity").map(|d| d.ofs));
        let bearers: Vec<(u32, u32)> = (0..self.clients.len())
            .filter(|&slot| flags && self.clients[slot].active && self.clients[slot].spawned)
            .filter_map(|slot| {
                let player = slot as u32 + 1;
                let read = |entity, field: Option<u32>| field.map_or(0, |ofs| vm.field_int(entity, ofs).max(0) as u32);
                // The torso of a split model has the back.
                Some((*drawn_bodies(player, read, body, torso).last()?, player))
            })
            .collect();
        let line = format!("{}\n{}\n{}", os_line(&systems), build_line(&builds), flags_line(&bearers));
        let realtime = self.realtime;
        for slot in 0..self.clients.len() {
            let c = &self.clients[slot];
            if !c.active || !c.begun || c.connection.is_none() || !c.version.starts_with("rexuiz-rs") {
                continue;
            }
            let since = realtime - c.os_time;
            if (line != c.os_sent && since >= ARMOR_GLOW_INTERVAL) || since >= ARMOR_GLOW_RESEND {
                self.client_commands(slot, format!("\n{line}\n").as_bytes());
                let c = &mut self.clients[slot];
                c.os_sent.clone_from(&line);
                c.os_time = realtime;
            }
        }
    }

    /// `SV_CleanupEnts`: muzzle flashes last one frame.
    fn cleanup_entities(&mut self, vm: &mut Vm) {
        let effects = self.fields.effects;
        for e in 1..self.num_edicts {
            let v = vm.field_float(e, effects) as i32;
            vm.set_field_float(e, effects, (v & !2) as f32);
        }
    }

    /// `NetConn_BuildStatusResponse`: the `infoResponse` or, `full`, the
    /// `statusResponse` with a line per player.
    pub fn status_response(&self, vm: &Vm, challenge: Option<&str>, full: bool) -> String {
        let clients = self.clients.iter().filter(|c| c.active).count();
        let bots = self.clients.iter().filter(|c| c.active && c.connection.is_none()).count();
        let world_status = if self.globals.worldstatus == u32::MAX { Vec::new() } else { vm.string(vm.int(self.globals.worldstatus as usize)).to_vec() };
        let qc_status: String = String::from_utf8_lossy(&world_status).chars().filter(|&c| c != '\\' && c != '\n').take(255).collect();
        let cvars = &self.console.cvars;
        let map = self.world.as_ref().map_or("", |w| w.name.as_str());
        let mut s = format!(
            "{}\n\\gamename\\Nexuiz\\modname\\data\\gameversion\\{}\\sv_maxclients\\{}\\clients\\{clients}\\bots\\{bots}\\mapname\\{map}\\hostname\\{}\\protocol\\{NET_PROTOCOL_VERSION}",
            if full { "statusResponse" } else { "infoResponse" },
            cvars.number("gameversion") as i32,
            self.max_clients,
            cvars.string("hostname"),
        );
        if !qc_status.is_empty() {
            s.push_str(&format!("\\qcstatus\\{qc_status}"));
        }
        if let Some(c) = challenge {
            s.push_str(&format!("\\challenge\\{c}"));
        }
        if full {
            s.push('\n');
            let teamplay = cvars.number("teamplay") > 0.0;
            for (i, c) in self.clients.iter().enumerate().filter(|(_, c)| c.active) {
                let name: String = c.name.chars().filter(|&ch| ch != '"' && ch != '\\').collect();
                let ping = if c.connection.is_some() { ((c.ping * 1000.0) as i32).clamp(1, 9999) } else { 0 };
                let status = vm.string(vm.field_int(i as u32 + 1, self.fields.clientstatus));
                let status: String = String::from_utf8_lossy(status).chars().filter(|&ch| ch != '\\' && ch != '"' && !ch.is_whitespace()).take(255).collect();
                let team = if !teamplay {
                    ""
                } else if c.frags == -666 {
                    " 0"
                } else {
                    match c.colors {
                        0x44 => " 1",
                        0xDD => " 2",
                        0xCC => " 3",
                        0x99 => " 4",
                        _ => " 0",
                    }
                };
                if status.is_empty() {
                    s.push_str(&format!("{} {ping}{team} \"{name}\"\n", c.frags));
                } else {
                    s.push_str(&format!("{status} {ping}{team} \"{name}\"\n"));
                }
            }
        }
        s
    }

    /// On a map only the Rust client draws (`World::rust_client_only`), a
    /// client that has not said it is one (`clientversion rexuiz-rs...`)
    /// within [`RUST_CLIENT_GRACE`] of `begin` is told where to get it and
    /// dropped. Bots are never checked.
    pub fn check_rust_clients(&mut self, vm: &mut Vm) -> Result<()> {
        for slot in 0..self.clients.len() {
            let c = &mut self.clients[slot];
            if c.rust_drop_at != 0.0 && self.realtime >= c.rust_drop_at {
                c.rust_drop_at = 0.0;
                let map = self.world.as_ref().map_or(String::new(), |w| w.name.clone());
                let name = c.name.clone();
                self.print(format!("{name} has no Rust client: sent away from {map}\n"));
                self.drop_client(vm, slot, false)?;
                continue;
            }
            if c.rust_check_at == 0.0 || self.realtime < c.rust_check_at {
                continue;
            }
            c.rust_check_at = 0.0;
            if c.version.starts_with("rexuiz-rs") {
                continue;
            }
            let map = self.world.as_ref().map_or(String::new(), |w| w.name.clone());
            let text = rust_client_message(&map);
            let realtime = self.realtime;
            let Some(conn) = c.connection.as_mut() else { continue };
            // In the console, and on screen until the client is dropped.
            put(&mut conn.channel.reliable, |w| {
                w.byte(svc::PRINT);
                w.string(&format!("\n{text}\n"));
                w.byte(svc::CENTERPRINT);
                w.string(&text);
            });
            if let Some(packets) = conn.channel.send(realtime, &[], false) {
                self.outbox.extend(packets.into_iter().map(|p| (conn.address, p)));
            }
            c.rust_drop_at = realtime + RUST_CLIENT_READ_TIME;
        }
        Ok(())
    }

    /// `NetConn_ServerFrame`'s timeouts: a client not heard from in time
    /// is dropped.
    pub fn check_timeouts(&mut self, vm: &mut Vm) -> Result<()> {
        for slot in 0..self.clients.len() {
            if self.clients[slot].connection.as_ref().is_some_and(|c| self.realtime > c.timeout) {
                let name = self.clients[slot].name.clone();
                self.print(format!("Client \"{name}\" connection timed out\n"));
                self.drop_client(vm, slot, false)?;
            }
        }
        Ok(())
    }
}

/// Seconds after `begin` for a client on a `rust_client_only` map to say it
/// is a Rust client.
pub const RUST_CLIENT_GRACE: f64 = 4.0;

/// Seconds the message stays on screen before the client is dropped.
pub const RUST_CLIENT_READ_TIME: f64 = 8.0;

/// Where the Rust client is published.
pub const RUST_CLIENT_URL: &str = "https://github.com/gustavozamboni/rexuiz/releases";

/// What a client without the Rust client is told on a `rust_client_only`
/// map. English: the server does not know the player's language.
pub fn rust_client_message(map: &str) -> String {
    format!("The map {map} needs the Rust client of Rexuiz.\nGet it at {RUST_CLIENT_URL}")
}

/// The largest unreliable message a client keeps (`unreliablemsg_data`).
fn netchan_max() -> usize {
    rexuiz_assets::netchan::NET_MAXMESSAGE
}

/// The handshake's state (`challenges`) and the random seed for them.
#[derive(Debug, Default)]
pub struct Handshakes {
    challenges: Vec<Challenge>,
    seed: u64,
}

impl Server {
    /// `NetConn_ServerParsePacket`: one packet from `from`. A client's
    /// packet goes through its channel and is read; a connectionless one
    /// is a query or a step of the handshake. Replies go to
    /// [`Engine::outbox`].
    pub fn packet(&mut self, from: SocketAddr, data: &[u8]) -> Result<()> {
        let Self { vm, engine: e, handshakes, .. } = self;
        if data.len() >= 5 && data[..4] == CONNECTIONLESS {
            return Self::connectionless(vm, e, handshakes, from, &data[4..]);
        }
        let Some(slot) = e.clients.iter().position(|c| c.connection.as_ref().is_some_and(|conn| conn.address == from)) else { return Ok(()) };
        let realtime = e.realtime;
        let message_timeout = f64::from(e.console.cvars.number("net_messagetimeout"));
        let conn = e.clients[slot].connection.as_mut().expect("found by its connection");
        let received = conn.channel.receive(realtime, data);
        e.outbox.extend(received.send.into_iter().map(|p| (from, p)));
        if let Some(message) = received.message {
            conn.timeout = realtime + message_timeout;
            conn.received(received.lost);
            e.read_client_message(vm, slot, &message)?;
        }
        Ok(())
    }

    /// The connectionless requests (`\xff\xff\xff\xff` then text):
    /// `getchallenge`, `connect`, `getinfo`, `getstatus`.
    fn connectionless(vm: &mut Vm, e: &mut Engine, hs: &mut Handshakes, from: SocketAddr, data: &[u8]) -> Result<()> {
        let text = String::from_utf8_lossy(data.split(|&b| b == 0).next().unwrap_or(data)).into_owned();
        let reply = |e: &mut Engine, text: &str| {
            let mut p = CONNECTIONLESS.to_vec();
            p.extend_from_slice(text.as_bytes());
            e.outbox.push((from, p));
        };
        let realtime = e.realtime;
        if text.starts_with("getchallenge") {
            if hs.seed == 0 {
                hs.seed = e.started.elapsed().as_nanos() as u64 | 1;
            }
            let i = match hs.challenges.iter().position(|c| c.address == from) {
                Some(i) => {
                    if hs.challenges[i].time > realtime - f64::from(e.console.cvars.number("net_challengefloodblockingtimeout")) {
                        return Ok(());
                    }
                    i
                }
                None => {
                    let c = Challenge { address: from, text: challenge_string(&mut hs.seed), time: realtime };
                    if hs.challenges.len() < MAX_CHALLENGES {
                        hs.challenges.push(c);
                        hs.challenges.len() - 1
                    } else {
                        let oldest = (0..hs.challenges.len()).min_by(|&a, &b| hs.challenges[a].time.total_cmp(&hs.challenges[b].time)).unwrap_or(0);
                        hs.challenges[oldest] = c;
                        oldest
                    }
                }
            };
            hs.challenges[i].time = realtime;
            // The reply carries its terminating 0.
            let mut p = CONNECTIONLESS.to_vec();
            p.extend_from_slice(format!("challenge {}", hs.challenges[i].text).as_bytes());
            p.push(0);
            e.outbox.push((from, p));
        } else if let Some(info) = text.strip_prefix("connect") {
            if !info.starts_with('\\') {
                return Ok(());
            }
            if let Some(c) = info_value(info, "challenge")
                && !hs.challenges.iter().any(|ch| ch.address == from && ch.text == c)
            {
                return Ok(());
            }
            if info_value(info, "protocol") != Some("darkplaces 3") {
                reply(e, "reject Wrong game protocol.");
                return Ok(());
            }
            if let Some(slot) = e.clients.iter().position(|c| c.connection.as_ref().is_some_and(|conn| conn.address == from)) {
                reply(e, "accept");
                if e.clients[slot].begun {
                    e.send_serverinfo(vm, slot);
                }
                return Ok(());
            }
            let Some(slot) = e.clients.iter().position(|c| !c.active) else {
                reply(e, "reject Server is full.");
                return Ok(());
            };
            reply(e, "accept");
            let timeout = f64::from(e.console.cvars.number("net_connecttimeout"));
            e.connect_client(vm, slot, Some(Connection::new(from, realtime, timeout)))?;
        } else if let Some(rest) = text.strip_prefix("extResponse ") {
            // Kept for the program (`getextresponse`), the oldest dropped
            // past the limit.
            if e.extresponses.len() >= EXTRESPONSE_MAX {
                e.extresponses.pop_front();
            }
            e.extresponses.push_back(format!("\"{from}\" {rest}"));
        } else if let Some(rest) = text.strip_prefix("getinfo").or_else(|| text.strip_prefix("getstatus")) {
            let full = text.starts_with("getstatus");
            let challenge = rest.trim();
            let challenge = (!challenge.is_empty()).then_some(challenge);
            let mut p = CONNECTIONLESS.to_vec();
            p.extend_from_slice(e.status_response(vm, challenge, full).as_bytes());
            e.outbox.push((from, p));
        }
        Ok(())
    }

    /// One host frame of a running server at `realtime` seconds: the
    /// clients' packets were read before; the world runs `frame_time`
    /// (none when paused, though the console still runs) and every
    /// client gets its packet.
    pub fn host_frame(&mut self, realtime: f64, frame_time: f64) -> Result<()> {
        self.engine.realtime = realtime;
        self.engine.check_timeouts(&mut self.vm)?;
        self.engine.check_rust_clients(&mut self.vm)?;
        if frame_time > 0.0 {
            self.frame(frame_time)?;
        }
        let Self { vm, engine, .. } = self;
        engine.send_client_messages(vm)
    }
}

/// The masters' port when a master's address has none (`DPMASTER_PORT`).
pub const DPMASTER_PORT: u16 = 27950;

/// The master server cvars (`sv_masters` of `netconn.c`): four for the
/// admin, empty by default, then the two default masters, which Rexuiz's
/// clients and the viewer's server list ask (`getservers Nexuiz 3`).
/// Emptying a cvar stops the heartbeats to that master.
pub const MASTER_CVARS: [&str; 6] = ["sv_master1", "sv_master2", "sv_master3", "sv_master4", "sv_masterextra1", "sv_masterextra2"];

/// The packet a server sends a master to be listed: the master then asks
/// it `getinfo` and lists it under the `infoResponse`'s `gamename`.
pub const HEARTBEAT: &[u8] = b"\xff\xff\xff\xffheartbeat DarkPlaces\n";

/// When to tell the masters about the server (`NetConn_Heartbeat`), as
/// DarkPlaces does: with `sv_public 1` and at least 2 slots, every
/// `sv_heartbeatperiod` seconds (kept between 30 and 270: the masters
/// forget a server after 300 s), at once when a map starts, and within
/// 30 s when the players change.
#[derive(Debug, Default)]
pub struct Heartbeat {
    /// [`Engine::realtime`] of the next periodic heartbeat.
    next: f64,
    /// The map and the human players' count at the last check.
    map: String,
    players: usize,
}

impl Heartbeat {
    /// Whether to send the heartbeat now. `public` is `sv_public`,
    /// `period` `sv_heartbeatperiod` (seconds), `slots` the server's
    /// slots, `map` the map running and `players` the human players.
    pub fn due(&mut self, now: f64, public: f32, period: f32, slots: usize, map: &str, players: usize) -> bool {
        let mut now_please = false;
        if map != self.map {
            // A new map (`Host_ShutdownServer` and `SV_SpawnServer` send
            // one at once).
            self.map = map.to_string();
            now_please = true;
        }
        if players != self.players {
            self.players = players;
            self.next = self.next.min(now + 30.0);
        }
        if public < 1.0 || slots < 2 || map.is_empty() || !(now_please || now > self.next) {
            return false;
        }
        self.next = now + f64::from(period.clamp(30.0, 270.0));
        true
    }
}

/// The masters to send the heartbeat to: the cvars of [`MASTER_CVARS`]
/// that are set, as `HOST` or `HOST:PORT`.
pub fn masters(cvars: &crate::console::Cvars) -> Vec<String> {
    MASTER_CVARS.iter().map(|c| cvars.string(c).trim().to_string()).filter(|m| !m.is_empty()).collect()
}

/// A master's `HOST`, `HOST:PORT`, `[IPV6]:PORT` or bare IPv6 address
/// as `to_socket_addrs` takes it, [`DPMASTER_PORT`] when it names none.
pub fn master_address(master: &str) -> String {
    if master.parse::<SocketAddr>().is_ok() {
        return master.to_string();
    }
    if let Ok(ip) = master.parse::<std::net::IpAddr>() {
        return SocketAddr::new(ip, DPMASTER_PORT).to_string();
    }
    match master.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') && port.parse::<u16>().is_ok() => master.to_string(),
        _ => format!("{master}:{DPMASTER_PORT}"),
    }
}

/// Send [`HEARTBEAT`] to each master from `socket` (the game's, so that
/// the master's `getinfo` comes to the game's port), on a thread of its
/// own: resolving the names can take seconds, the frames must not wait.
/// Only the addresses of the socket's family are sent to; failures are
/// printed to the standard error and otherwise ignored.
pub fn send_heartbeat(socket: &UdpSocket, masters: Vec<String>) {
    let Ok(socket) = socket.try_clone() else { return };
    let v6 = socket.local_addr().is_ok_and(|a| a.is_ipv6());
    std::thread::spawn(move || {
        for master in masters {
            let named = master_address(&master);
            match std::net::ToSocketAddrs::to_socket_addrs(&named.as_str()) {
                Ok(addresses) => {
                    if let Some(a) = addresses.filter(|a| a.is_ipv6() == v6).next() {
                        if let Err(e) = socket.send_to(HEARTBEAT, a) {
                            eprintln!("heartbeat to {master}: {e}");
                        }
                    }
                }
                Err(e) => eprintln!("heartbeat: cannot resolve {master}: {e}"),
            }
        }
    });
}

/// A UDP socket serving a [`Server`].
pub struct Network {
    pub socket: UdpSocket,
}

impl Network {
    /// Listen on `port` of every IPv4 address (`net_address`'s default).
    pub fn listen(port: u16) -> Result<Self> {
        Self::listen_on("0.0.0.0", port)
    }

    /// [`Network::listen`] on the local address `address` only
    /// (`net_address`, such as `127.0.0.1` for a game only this computer
    /// joins); empty for all of them.
    pub fn listen_on(address: &str, port: u16) -> Result<Self> {
        let address = if address.is_empty() { "0.0.0.0" } else { address };
        let socket = UdpSocket::bind((address, port)).with_context(|| format!("cannot listen on {address} UDP port {port}"))?;
        socket.set_nonblocking(true)?;
        Ok(Self { socket })
    }

    /// The UDP port bound, 0 when unknown.
    pub fn port(&self) -> u16 {
        self.socket.local_addr().map_or(0, |a| a.port())
    }

    /// Give every waiting packet to `server` (`NetConn_ServerFrame`).
    pub fn receive(&self, server: &mut Server) -> Result<()> {
        let mut buf = vec![0u8; rexuiz_assets::netchan::NET_HEADERSIZE + rexuiz_assets::netchan::NET_MAXMESSAGE];
        loop {
            match self.socket.recv_from(&mut buf) {
                Ok((n, from)) => {
                    if let Err(err) = server.packet(from, &buf[..n]) {
                        server.engine.print(format!("error in a packet from {from}: {err:#}\n"));
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return Ok(()),
                // A peer gone (ICMP unreachable on some systems): go on.
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {}
                Err(e) => return Err(e.into()),
            }
        }
    }

    /// Send what the server queued.
    pub fn send(&self, server: &mut Server) {
        for (to, packet) in server.engine.outbox.drain(..) {
            let _ = self.socket.send_to(&packet, to);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_heartbeat_goes_at_a_new_map_every_period_and_soon_after_players_change() {
        let mut h = Heartbeat::default();
        // Private, or a single slot: never.
        assert!(!h.due(0.0, 0.0, 120.0, 16, "aggressor", 0));
        assert!(!Heartbeat::default().due(0.0, 1.0, 120.0, 1, "aggressor", 0));
        // Public: at once at the first map (seen above, so a new one
        // here), then every period.
        let mut h = Heartbeat::default();
        assert!(h.due(0.0, 1.0, 120.0, 16, "aggressor", 0));
        assert!(!h.due(60.0, 1.0, 120.0, 16, "aggressor", 0));
        assert!(h.due(120.5, 1.0, 120.0, 16, "aggressor", 0));
        // A player joins: within 30 s, not at once.
        assert!(!h.due(130.0, 1.0, 120.0, 16, "aggressor", 1));
        assert!(!h.due(159.0, 1.0, 120.0, 16, "aggressor", 1));
        assert!(h.due(160.5, 1.0, 120.0, 16, "aggressor", 1));
        // A new map: at once.
        assert!(h.due(161.0, 1.0, 120.0, 16, "darkzone", 1));
        // The period is kept within 30 to 270 s.
        let mut h = Heartbeat::default();
        assert!(h.due(0.0, 1.0, 5.0, 16, "darkzone", 0));
        assert!(!h.due(29.0, 1.0, 5.0, 16, "darkzone", 0));
        assert!(h.due(30.5, 1.0, 1000.0, 16, "darkzone", 0));
        assert!(!h.due(30.5 + 269.0, 1.0, 1000.0, 16, "darkzone", 0));
        assert!(h.due(30.5 + 270.5, 1.0, 1000.0, 16, "darkzone", 0));
    }

    #[test]
    fn a_master_without_a_port_takes_dpmasters() {
        assert_eq!(master_address("dpmaster.deathmask.net"), "dpmaster.deathmask.net:27950");
        assert_eq!(master_address("master.example.org:27000"), "master.example.org:27000");
        assert_eq!(master_address("1.2.3.4"), "1.2.3.4:27950");
        assert_eq!(master_address("2001:db8::1"), "[2001:db8::1]:27950");
        assert_eq!(master_address("[2001:db8::1]:27001"), "[2001:db8::1]:27001");
    }

    #[test]
    fn the_systems_line_names_the_players_whose_viewer_tells_it() {
        use rexuiz_assets::os::Os;
        assert_eq!(os_line(&[(1, Some(Os::Linux)), (2, None), (3, Some(Os::Android))]), "rs_os 1:linux 3:android");
        assert_eq!(os_line(&[]), "rs_os");
        assert_eq!(build_line(&[(1, Some(885)), (2, None)]), "rs_build 1:885");
        assert_eq!(packet_address("108.61.164.188:16886", 26000), "108.61.164.188:16886".parse().ok());
        assert_eq!(packet_address("10.0.0.1", 26000), "10.0.0.1:26000".parse().ok());
        assert_eq!(packet_address("not an address", 26000), None);
        // A Rexuiz player glows on its body (and torso), not on itself.
        let fields = |entity: u32, field: Option<u32>| match (entity, field) {
            (3, Some(10)) => 125,
            (125, Some(11)) => 126,
            _ => 0,
        };
        assert_eq!(drawn_bodies(3, fields, Some(10), Some(11)), [125, 126]);
        assert_eq!((flags_line(&[(126, 3), (56, 4)]), flags_line(&[])), ("rs_flags 126:3 56:4".into(), "rs_flags".into()));
        assert_eq!(drawn_bodies(3, fields, None, None), [3]);
        assert_eq!(drawn_bodies(4, fields, Some(10), Some(11)), [4]);
    }

    #[test]
    fn the_armour_glow_tells_whom_the_server_lets_see() {
        let p = |entity, team, armor, alive| ArmorGlowPlayer { entity, team, armor, health: 100.0, alive };
        let players = [p(1, 5.0, 150.0, true), p(2, 14.0, 52.0, true), p(3, 5.0, 0.0, true), p(4, 5.0, 100.0, false)];
        // Teammates: team 5 sees itself and its mates, rounded to 5;
        // none without armour, none dead.
        assert_eq!(armor_glow_line(&players, 5.0, 1, true), "rs_armor 1:150");
        assert_eq!(armor_glow_line(&players, 14.0, 1, true), "rs_armor 2:50");
        // No teams, no team: nobody is a mate.
        assert_eq!(armor_glow_line(&players, 5.0, 1, false), "rs_armor");
        assert_eq!(armor_glow_line(&players, 0.0, 1, true), "rs_armor");
        // Everyone, enemies too; or nobody.
        assert_eq!(armor_glow_line(&players, 0.0, 2, false), "rs_armor 1:150 2:50");
        assert_eq!(armor_glow_line(&players, 5.0, 0, true), "rs_armor");
    }

    #[test]
    fn megahealth_shows_above_the_start_health() {
        let p = |entity, team, health, alive| ArmorGlowPlayer { entity, team, armor: 0.0, health, alive };
        let players = [p(1, 5.0, 151.0, true), p(2, 14.0, 150.0, true), p(3, 14.0, 200.0, true), p(4, 5.0, 200.0, false)];
        // Over the 150 they spawn with, alive; 150 itself is a fresh spawn.
        assert_eq!(mega_line(&players, 0.0, 2, false, 150.0), "rs_mega 1 3");
        // Seen by the same rule as the armour.
        assert_eq!(mega_line(&players, 14.0, 1, true, 150.0), "rs_mega 3");
        assert_eq!(mega_line(&players, 14.0, 0, true, 150.0), "rs_mega");
    }

    #[test]
    fn patterns_match_as_the_engine_does() {
        assert!(wildcard_match(b"rexuiz-base-maps.pk3", b"rexuiz-*.pk3"));
        assert!(wildcard_match(b"DATA1.pk3", b"data?.pk3"));
        assert!(!wildcard_match(b"maps.pk3", b"data*.pk3"));
        assert!(wildcard_match(b"anything", b"*"));
    }

    #[test]
    fn challenges_avoid_the_reserved_characters() {
        let mut seed = 12345;
        for _ in 0..100 {
            let c = challenge_string(&mut seed);
            assert_eq!(c.len(), 11);
            assert!(c.bytes().all(|b| (33..=126).contains(&b) && !b"\\;\"%/".contains(&b)));
        }
    }

    #[test]
    fn info_strings_give_their_values() {
        let info = "\\protocol\\darkplaces 3\\protocols\\DP7 DP6\\challenge\\abc";
        assert_eq!(info_value(info, "protocol"), Some("darkplaces 3"));
        assert_eq!(info_value(info, "challenge"), Some("abc"));
        assert_eq!(info_value(info, "message"), None);
    }

    #[test]
    fn lost_packets_are_counted_over_the_last_256() {
        let mut c = Connection::new("127.0.0.1:1".parse().unwrap(), 0.0, 15.0);
        c.received(0);
        c.received(3);
        assert_eq!(c.packet_loss(), 3);
        for _ in 0..300 {
            c.received(0);
        }
        assert_eq!(c.packet_loss(), 0);
    }

    /// A client goes through the whole join on `accident`, through
    /// [`Server::packet`] and the shared channel: challenge, accept,
    /// server info, `prespawn`, `spawn`, `begin`, then moves that reach
    /// its entity.
    /// A network player's moves run as they come (`SV_ExecuteClientMoves`)
    /// and touch the triggers they end in: a teleporter sends the player
    /// away.
    /// Settings for other cases: `TEST_MAP` (darkzone), `TEST_CLASS` (the
    /// trigger, `trigger_teleport`), `TEST_CFG` (a config to run first),
    /// `TEST_TICK` (the frame time, 1/60), `TEST_BACK` (start this far
    /// west and walk east into it) or `TEST_DROP` (start this far above
    /// it). A jump pad: `TEST_MAP=eggandbacon TEST_CLASS=trigger_push
    /// TEST_DROP=80`.
    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn a_network_player_is_teleported() {
        let mut files = rexuiz_assets::vfs::Vfs::new();
        for dir in rexuiz_assets::default_game_dirs() {
            files.mount_game_dir(&dir).unwrap();
        }
        let mut server = Server::new(files, 4).unwrap();
        if let Ok(cfg) = std::env::var("TEST_CFG") {
            server.engine.console.add_text(&std::fs::read_to_string(cfg).unwrap());
            server.run_console();
        }
        let map = std::env::var("TEST_MAP").unwrap_or("darkzone".into());
        server.spawn(&map).unwrap();
        {
            let f = server.engine.fields;
            let mut names: Vec<String> = (1..server.engine.num_edicts).map(|n| String::from_utf8_lossy(server.vm.string(server.vm.field_int(n, f.classname))).into_owned()).filter(|c| c.starts_with("trigger") || c.starts_with("func") || c == "plat" || c == "door" || c == "train").collect();
            names.sort();
            names.dedup();
            eprintln!("{map}: {names:?}");
        }
        let me: SocketAddr = "127.0.0.1:5555".parse().unwrap();
        let connectionless = |text: &str| [&CONNECTIONLESS[..], text.as_bytes()].concat();
        server.packet(me, &connectionless("getchallenge")).unwrap();
        let (_, reply) = server.engine.outbox.pop().unwrap();
        let reply = String::from_utf8_lossy(&reply[4..]).trim_end_matches('\0').to_string();
        let challenge = reply.strip_prefix("challenge ").unwrap().to_string();
        server.packet(me, &connectionless(&format!("connect\\protocol\\darkplaces 3\\challenge\\{challenge}"))).unwrap();
        let mut channel = Channel::new(0.0);
        let mut now = 0.0;
        let run = |server: &mut Server, channel: &mut Channel, out: &[u8], frames: usize, now: &mut f64| {
            for _ in 0..frames {
                let tick: f64 = std::env::var("TEST_TICK").ok().and_then(|t| t.parse().ok()).unwrap_or(1.0 / 60.0);
                *now += tick;
                let now = *now;
                for p in channel.send(now, out, false).unwrap() {
                    server.packet(me, &p).unwrap();
                }
                server.host_frame(now, tick).unwrap();
                for (_, p) in std::mem::take(&mut server.engine.outbox) {
                    for back in channel.receive(now, &p).send {
                        server.packet(me, &back).unwrap();
                    }
                }
            }
        };
        run(&mut server, &mut channel, &[], 60, &mut now);
        for command in ["prespawn", "spawn", "begin", "sentcvar _cl_id rust-server-test", "join"] {
            put(&mut channel.reliable, |w| {
                w.byte(clc::STRINGCMD);
                w.string(command);
            });
            run(&mut server, &mut channel, &[], 60, &mut now);
        }
        let f = server.engine.fields;
        let classname = |s: &Server, n: u32| String::from_utf8_lossy(s.vm.string(s.vm.field_int(n, f.classname))).into_owned();
        // Rexuiz puts a player in the game after a moment.
        let forward = std::cell::Cell::new(0.0f32);
        let mut sequence = 0;
        let mut send_move = |server: &mut Server, channel: &mut Channel, now: &mut f64| {
            sequence += 1;
            let mut m = Vec::new();
            put(&mut m, |w| {
                w.byte(clc::MOVE);
                w.long(sequence);
                w.float((*now + 1.0 / 60.0) as f32);
                for a in [0.0, 0.0, 0.0] {
                    w.angle16(a);
                }
                for v in [forward.get(), 0.0, 0.0] {
                    w.coord16(v);
                }
                w.long(0);
                w.byte(0);
                w.short(0);
                w.short(0);
                for _ in 0..6 {
                    w.float(0.0);
                }
                w.short(0);
                w.byte(clc::ACKFRAME);
                w.long(server.engine.clients[0].frames.latest_frame());
            });
            run(server, channel, &m, 1, now);
        };
        for _ in 0..300 {
            send_move(&mut server, &mut channel, &mut now);
        }
        eprintln!("entity 1: {}, movetype {}, health {}, disableclientprediction {}, move sequence {}", classname(&server, 1), server.vm.field_float(1, f.movetype), server.vm.field_float(1, f.health), server.vm.field_float(1, f.disableclientprediction), server.engine.clients[0].move_sequence);
        assert_eq!(classname(&server, 1), "player");
        for n in 1..server.engine.num_edicts {
            let only = server.vm.field_int(n, f.existsonlyfor);
            if only != 0 && server.vm.field_float(n, f.solid) == crate::server::solid::TRIGGER {
                eprintln!("per-player trigger {n} {} for {only}: {:?} to {:?}, touch {}", classname(&server, n), server.vm.field_vector(n, f.absmin), server.vm.field_vector(n, f.absmax), server.vm.field_int(n, f.touch));
            }
        }
        let class = std::env::var("TEST_CLASS").unwrap_or("trigger_teleport".into());
        let pad = (1..server.engine.num_edicts).find(|&n| classname(&server, n) == class).unwrap();
        let (lo, hi) = (server.vm.field_vector(pad, f.absmin), server.vm.field_vector(pad, f.absmax));
        let at = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
        eprintln!("{class} {pad}: {lo:?} to {hi:?}");
        let mut moved = 0.0f32;
        let back: f32 = std::env::var("TEST_BACK").ok().and_then(|b| b.parse().ok()).unwrap_or(0.0);
        let drop: f32 = std::env::var("TEST_DROP").ok().and_then(|b| b.parse().ok()).unwrap_or(0.0);
        let at = [at[0] - back, at[1], if back > 0.0 { lo[2] + 40.0 } else if drop > 0.0 { hi[2] + drop } else { at[2] }];
        forward.set(if back > 0.0 { 400.0 } else { 0.0 });
        for i in 0..60 {
            if i == 0 {
                server.vm.set_field_vector(1, f.origin, at);
                server.vm.set_field_vector(1, f.velocity, [0.0; 3]);
            }
            send_move(&mut server, &mut channel, &mut now);
            eprintln!("  origin {:?} velocity {:?} health {} deadflag {} class {}", server.vm.field_vector(1, f.origin), server.vm.field_vector(1, f.velocity), server.vm.field_float(1, f.health), server.vm.field_float(1, f.deadflag), classname(&server, 1));
            moved = moved.max(math::length(math::sub(server.vm.field_vector(1, f.origin), at)));
            if moved > 200.0 {
                break;
            }
        }
        eprintln!("moved {moved:.0} units");
        assert!(moved > 200.0, "the teleporter did not send the network player");
    }

    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn a_map_for_the_rust_client_sends_other_clients_away() {
        let mut files = rexuiz_assets::vfs::Vfs::new();
        for dir in rexuiz_assets::default_game_dirs() {
            files.mount_game_dir(&dir).unwrap();
        }
        let mut server = Server::new(files, 4).unwrap();
        server.spawn("accident").unwrap();
        server.engine.world.as_mut().unwrap().rust_client_only = true;
        let connectionless = |text: &str| [&CONNECTIONLESS[..], text.as_bytes()].concat();
        // Two clients: DarkPlaces with Rexuiz's client game, and ours.
        let players: [(SocketAddr, &str); 2] = [("127.0.0.1:5555".parse().unwrap(), "rexuiz"), ("127.0.0.1:5556".parse().unwrap(), "rexuiz-rs-b914")];
        let mut channels = Vec::new();
        for (me, _) in players {
            server.packet(me, &connectionless("getchallenge")).unwrap();
            let (_, reply) = server.engine.outbox.pop().unwrap();
            let reply = String::from_utf8_lossy(&reply[4..]).trim_end_matches('\0').to_string();
            let challenge = reply.strip_prefix("challenge ").unwrap().to_string();
            server.packet(me, &connectionless(&format!("connect\\protocol\\darkplaces 3\\challenge\\{challenge}"))).unwrap();
            server.engine.outbox.clear();
            channels.push((Channel::new(0.0), Vec::<Vec<u8>>::new()));
        }
        let mut now = 0.0;
        let mut run = |server: &mut Server, channels: &mut Vec<(Channel, Vec<Vec<u8>>)>, seconds: f64| {
            for _ in 0..(seconds / 0.05) as usize {
                now += 0.05;
                for (i, (channel, _)) in channels.iter_mut().enumerate() {
                    for p in channel.send(now, &[], false).unwrap() {
                        server.packet(players[i].0, &p).unwrap();
                    }
                }
                server.host_frame(now, 0.05).unwrap();
                for (to, p) in std::mem::take(&mut server.engine.outbox) {
                    // Others (a master server's heartbeat) are not ours.
                    let Some(i) = players.iter().position(|(a, _)| *a == to) else { continue };
                    let (channel, messages) = &mut channels[i];
                    let r = channel.receive(now, &p);
                    for back in r.send {
                        server.packet(to, &back).unwrap();
                    }
                    messages.extend(r.message);
                }
            }
        };
        run(&mut server, &mut channels, 2.0);
        // The sign-on, then each says what it is, as each client does.
        // The game drops a client that never answers its cvar requests: a
        // made-up answer.
        for command in ["sentcvar _cl_id rust-server-test", "prespawn", "spawn", "begin", "clientversion"] {
            for (i, (channel, _)) in channels.iter_mut().enumerate() {
                let text = if command == "clientversion" { format!("clientversion {}", players[i].1) } else { command.to_string() };
                put(&mut channel.reliable, |w| {
                    w.byte(clc::STRINGCMD);
                    w.string(&text);
                });
            }
            run(&mut server, &mut channels, 1.0);
        }
        assert!(server.engine.clients[0].begun && server.engine.clients[1].begun);
        let told = |messages: &[Vec<u8>]| {
            let text = rust_client_message("accident");
            messages.iter().any(|m| m.windows(text.len()).any(|w| w == text.as_bytes()))
        };
        // After the grace: told, still there to read it.
        run(&mut server, &mut channels, RUST_CLIENT_GRACE);
        assert!(told(&channels[0].1) && !told(&channels[1].1));
        assert!(server.engine.clients[0].active);
        // Then dropped; ours plays on.
        run(&mut server, &mut channels, RUST_CLIENT_READ_TIME + 0.5);
        assert!(!server.engine.clients[0].active, "the DarkPlaces client is dropped");
        assert!(server.engine.clients[1].active && server.engine.clients[1].begun, "the Rust client stays");
        assert!(channels[0].1.iter().any(|m| m.contains(&(svc::DISCONNECT as u8))));
    }

    #[test]
    #[ignore = "needs Rexuiz's data in ~/Rexuiz/data"]
    fn a_client_joins_a_real_map() {
        let mut files = rexuiz_assets::vfs::Vfs::new();
        for dir in rexuiz_assets::default_game_dirs() {
            files.mount_game_dir(&dir).unwrap();
        }
        let mut server = Server::new(files, 4).unwrap();
        server.spawn("accident").unwrap();
        let me: SocketAddr = "127.0.0.1:5555".parse().unwrap();
        let connectionless = |text: &str| [&CONNECTIONLESS[..], text.as_bytes()].concat();

        server.packet(me, &connectionless("getchallenge")).unwrap();
        let (_, reply) = server.engine.outbox.pop().unwrap();
        let reply = String::from_utf8_lossy(&reply[4..]).trim_end_matches('\0').to_string();
        let challenge = reply.strip_prefix("challenge ").unwrap().to_string();
        server.packet(me, &connectionless(&format!("connect\\protocol\\darkplaces 3\\challenge\\{challenge}"))).unwrap();
        assert_eq!(server.engine.outbox.pop().unwrap().1, connectionless("accept"));
        assert!(server.engine.clients[0].active && !server.engine.clients[0].bot);

        // The client's side: its channel, and the reliable messages read.
        let mut channel = Channel::new(0.0);
        let mut messages: Vec<Vec<u8>> = Vec::new();
        let mut now = 0.0;
        let run = |server: &mut Server, channel: &mut Channel, messages: &mut Vec<Vec<u8>>, out: &[u8], frames: usize, now: &mut f64| {
            for _ in 0..frames {
                *now += 0.05;
                let now = *now;
                for p in channel.send(now, out, false).unwrap() {
                    server.packet(me, &p).unwrap();
                }
                server.host_frame(now, 0.05).unwrap();
                for (to, p) in std::mem::take(&mut server.engine.outbox) {
                    // A master server's heartbeat is not for the client.
                    if to != me {
                        continue;
                    }
                    let r = channel.receive(now, &p);
                    for back in r.send {
                        server.packet(me, &back).unwrap();
                    }
                    messages.extend(r.message);
                }
            }
        };
        run(&mut server, &mut channel, &mut messages, &[], 40, &mut now);
        let first = messages.iter().find(|m| m.len() > 100).expect("the server info came");
        assert_eq!(i32::from(first[0]), svc::PRINT);
        let at = first.iter().position(|&b| i32::from(b) == svc::SERVERINFO).unwrap();
        assert_eq!(i32::from_le_bytes(first[at + 1..at + 5].try_into().unwrap()), PROTOCOL_NUMBER);
        assert_eq!(&first[first.len() - 2..], &[svc::SIGNONNUM as u8, 1]);

        for (command, check) in [("prespawn", 0), ("spawn", 1), ("begin", 2)] {
            put(&mut channel.reliable, |w| {
                w.byte(clc::STRINGCMD);
                w.string(command);
            });
            run(&mut server, &mut channel, &mut messages, &[], 40, &mut now);
            let c = &server.engine.clients[0];
            assert!([c.prespawned, c.spawned, c.begun][check], "{command}");
        }
        assert!(server.engine.clients[0].client_connect_called);
        let spawn_stage = messages.iter().any(|m| m.ends_with(&[svc::SIGNONNUM as u8, 3]));
        assert!(spawn_stage, "sign-on stage 3 came");

        // Moves: the angles reach the entity; the time and the client's
        // data come each frame.
        for i in 0..20u32 {
            let mut m = Vec::new();
            put(&mut m, |w| {
                w.byte(clc::MOVE);
                w.long(i as i32 + 1);
                w.float(now as f32 + 0.05);
                for a in [10.0, 45.0, 0.0] {
                    w.angle16(a);
                }
                for v in [400.0, 0.0, 0.0] {
                    w.coord16(v);
                }
                w.long(0);
                w.byte(0);
                w.short(0);
                w.short(0);
                for _ in 0..6 {
                    w.float(0.0);
                }
                w.short(0);
                // The frame the client last got.
                w.byte(clc::ACKFRAME);
                w.long(server.engine.clients[0].frames.latest_frame());
            });
            run(&mut server, &mut channel, &mut messages, &m, 1, &mut now);
        }
        // Entity frames went out and came back acknowledged; both kinds of
        // entities were prepared.
        let c = &server.engine.clients[0];
        assert!(c.frames.latest_frame() > 10 && c.latest_frame > 10, "{} {}", c.frames.latest_frame(), c.latest_frame);
        let sent = &server.engine.sending.entities;
        assert!(sent.iter().any(|s| s.csqc) && sent.iter().any(|s| !s.csqc && s.state.model != 0), "{} entities", sent.len());
        // A download of the client game: blocks acknowledged as they
        // come, one of them lost on purpose and sent again.
        // Cut to 60 KB to keep the test short.
        let csqc = {
            let c = server.engine.csqc.as_mut().expect("csprogs.dat");
            c.data.truncate(60_000);
            c.crc = rexuiz_assets::text::crc16(&c.data, false);
            c.clone()
        };
        // The game drops a client that never answers its cvar requests
        // (`_cl_id` is the one it waits for): a made-up answer.
        for command in ["sentcvar _cl_id rust-server-test", "download csprogs.dat deflate", "sv_startdownload"] {
            put(&mut channel.reliable, |w| {
                w.byte(clc::STRINGCMD);
                w.string(command);
            });
            run(&mut server, &mut channel, &mut messages, &[], 2, &mut now);
        }
        let has = |messages: &[Vec<u8>], text: &str| messages.iter().any(|m| m.windows(text.len()).any(|w| w == text.as_bytes()));
        assert!(has(&messages, &format!("cl_downloadbegin {} csprogs.dat\n", csqc.data.len())));
        let mut got = vec![0u8; csqc.data.len()];
        let mut lost_one = false;
        let mut acks = Vec::new();
        for _ in 0..8000 {
            if server.engine.clients[0].download.is_none() {
                break;
            }
            let seen = messages.len();
            run(&mut server, &mut channel, &mut messages, &std::mem::take(&mut acks), 1, &mut now);
            // The block ends the packet: `svc_downloaddata`, start, size.
            for m in &messages[seen..] {
                let block = (0..(m.len() + 1).saturating_sub(7)).rev().find_map(|at| {
                    let size = u16::from_le_bytes([m[at + 5], m[at + 6]]) as usize;
                    let start = i32::from_le_bytes(m[at + 1..at + 5].try_into().unwrap()) as usize;
                    let fits = i32::from(m[at]) == svc::DOWNLOADDATA && at + 7 + size == m.len() && start + size <= got.len();
                    (fits && m[at + 7..] == csqc.data[start..start + size]).then_some((start, size))
                });
                let Some((start, size)) = block else { continue };
                if !lost_one && start > 20_000 {
                    lost_one = true;
                    continue;
                }
                got[start..start + size].copy_from_slice(&m[m.len() - size..]);
                put(&mut acks, |w| {
                    w.byte(51);
                    w.long(start as i32);
                    w.short(size as i32);
                });
            }
        }
        assert!(lost_one && server.engine.clients[0].download.is_none(), "the download ended");
        assert_eq!(got, csqc.data);
        assert!(has(&messages, &format!("cl_downloadfinished {} {} csprogs.dat\n", csqc.data.len(), csqc.crc)));
        // Other files: Rexuiz allows those in its packs
        // (`sv_allowdownloads_inarchive 1`), not configs, missing or nasty
        // names; a new request replaces the one going on.
        for (command, why) in [
            ("download maps/accident.bsp", "cl_downloadbegin"),
            ("download ../secret", "nasty filename"),
            ("download default.cfg", "is a .cfg file"),
            ("download nothing.txt", "does not have the file"),
        ] {
            put(&mut channel.reliable, |w| {
                w.byte(clc::STRINGCMD);
                w.string(command);
            });
            run(&mut server, &mut channel, &mut messages, &[], 3, &mut now);
            assert!(has(&messages, why), "{command}");
        }
        // The map's pack, offered at `udp:/`: refused as an archive, as
        // the engine does, until the client says it is the Rust viewer.
        let pack = server.engine.which_pack_of_map().expect("accident is in a pack");
        let curl = server.engine.curl_requirements();
        assert!(curl.contains(&format!(" udp:/{pack}\n")), "{curl}");
        for (command, expect) in [(format!("download {pack}"), "is an archive".to_string()), ("clientversion rexuiz-rs-b1".into(), String::new()), (format!("download {pack}"), format!("cl_downloadbegin {} {pack}", std::fs::metadata(server.engine.files.pack_path(&pack).unwrap()).unwrap().len()))] {
            put(&mut channel.reliable, |w| {
                w.byte(clc::STRINGCMD);
                w.string(&command);
            });
            run(&mut server, &mut channel, &mut messages, &[], 3, &mut now);
            assert!(expect.is_empty() || has(&messages, &expect), "{command}");
        }
        assert_eq!(server.engine.clients[0].version, "rexuiz-rs-b1");
        server.engine.clients[0].download = None;
        let angles = server.vm.field_vector(1, server.engine.fields.v_angle);
        assert!((angles[0] - 10.0).abs() < 0.01 && (angles[1] - 45.0).abs() < 0.01, "{angles:?}");
        assert!(server.engine.clients[0].ping >= 0.0);
        for w in server.vm.warnings.iter().take(10) {
            eprintln!("warning: {w}");
        }
    }
}
