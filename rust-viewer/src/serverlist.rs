//! The server browser's queries, ported from DarkPlacesRM's `netconn.c`
//! (`NetConn_QueryMasters`, `NetConn_QueryQueueFrame` and the
//! `getserversResponse` / `statusResponse` / `infoResponse` cases of
//! `NetConn_ClientParsePacket`).
//!
//! Every packet here is connectionless: four `0xFF` bytes, then text. The
//! masters (dpmaster) answer `getservers Nexuiz 3 empty full` with the
//! addresses of the servers that announced themselves under that game name
//! (Rexuiz keeps Nexuiz's `gamenetworkfiltername`) and protocol 3
//! (`NET_PROTOCOL_VERSION`). Each server is then asked `getstatus`, which
//! also measures its ping.
//!
//! [`ServerList`] only builds and reads packets; the caller owns the UDP
//! socket and the clock, so all of it runs without a network in tests.

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6, ToSocketAddrs};

/// The four bytes in front of every connectionless packet.
pub const CONNECTIONLESS: [u8; 4] = [0xFF; 4];
/// `DPMASTER_PORT`, the masters' port when their address has none.
pub const DPMASTER_PORT: u16 = 27950;
/// The masters Rexuiz asks by default (`sv_masterextra1`, `_2`).
pub const MASTERS: [&str; 2] = ["dpmaster.deathmask.net", "dpmaster.tchr.no"];
/// `gamenetworkfiltername` for `GAME_REXUIZ`: Rexuiz servers announce
/// themselves as Nexuiz.
pub const GAME_FILTER: &str = "Nexuiz";
/// `NET_PROTOCOL_VERSION`.
pub const NET_PROTOCOL_VERSION: u32 = 3;
/// `SERVERLIST_TOTALSIZE`: servers past this many are ignored.
pub const TOTAL_SIZE: usize = 2048;

/// The `net_slist_*` settings, with their defaults.
#[derive(Debug, Clone, Copy)]
pub struct Params {
    /// `net_slist_queriespersecond`.
    pub queries_per_second: f32,
    /// `net_slist_queriesperframe`: the cap whatever the frame rate.
    pub queries_per_frame: usize,
    /// `net_slist_timeout`, seconds before asking again.
    pub timeout: f64,
    /// `net_slist_maxtries`: then the server is given up on.
    pub max_tries: u32,
}

impl Default for Params {
    fn default() -> Self {
        Self { queries_per_second: 20.0, queries_per_frame: 4, timeout: 4.0, max_tries: 3 }
    }
}

/// `getservers` for IPv4 sockets, `getserversExt ... ipv4 ipv6` for IPv6
/// ones, as `NetConn_QueryMasters` writes them.
pub fn getservers(ipv6: bool) -> Vec<u8> {
    let text = if ipv6 {
        format!("getserversExt {GAME_FILTER} {NET_PROTOCOL_VERSION} empty full ipv4 ipv6")
    } else {
        format!("getservers {GAME_FILTER} {NET_PROTOCOL_VERSION} empty full")
    };
    connectionless(&text)
}

/// `text` behind the four `0xFF` bytes.
pub fn connectionless(text: &str) -> Vec<u8> {
    let mut packet = CONNECTIONLESS.to_vec();
    packet.extend_from_slice(text.as_bytes());
    packet
}

/// The masters' addresses, resolved (`LHNETADDRESS_FromString` with the
/// default port). An unresolved master is left out.
pub fn resolve_masters(masters: &[&str]) -> Vec<SocketAddr> {
    masters
        .iter()
        .filter_map(|m| {
            let with_port = if m.contains(':') && !m.starts_with('[') && m.matches(':').count() == 1 { m.to_string() } else { format!("{m}:{DPMASTER_PORT}") };
            with_port.to_socket_addrs().ok()?.next()
        })
        .collect()
}

/// `NetConn_ClientParsePacket_ServerList_ParseDPList`: the addresses of a
/// `getserversResponse` (or, `extended`, `getserversExtResponse`) body.
/// Each is `\` then 4 address bytes and a big-endian port, or, extended
/// only, `/` then 16 bytes and the port. Port 0 and 255.255.255.255 are
/// skipped (the list's end marker is `\EOT`, whose bytes parse as such an
/// entry or stop the loop); an unknown byte stops it.
pub fn parse_dp_list(mut data: &[u8], extended: bool) -> Vec<SocketAddr> {
    let mut out = Vec::new();
    while data.len() >= 7 {
        if data[0] == b'\\' {
            let port = u16::from_be_bytes([data[5], data[6]]);
            if port != 0 && data[1..5] != [0xFF; 4] {
                out.push(SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::new(data[1], data[2], data[3], data[4]), port)));
            }
            data = &data[7..];
        } else if data[0] == b'/' && extended && data.len() >= 19 {
            let port = u16::from_be_bytes([data[17], data[18]]);
            if port != 0 {
                let ip: [u8; 16] = data[1..17].try_into().unwrap();
                out.push(SocketAddr::V6(SocketAddrV6::new(Ipv6Addr::from(ip), port, 0, 0)));
            }
            data = &data[19..];
        } else {
            break;
        }
    }
    out
}

/// `InfoString_GetValue`: the value of `key` in `\key\value\key\value`.
/// As in the engine, `key` matches any key that starts with it, the first
/// such pair wins, and the parse stops at the first byte that is not a
/// `\` where a pair should begin.
pub fn info_value<'a>(info: &'a str, key: &str) -> Option<&'a str> {
    if key.is_empty() || key.contains('\\') || key.contains('"') {
        return None;
    }
    let mut rest = info;
    while let Some(pair) = rest.strip_prefix('\\') {
        let (k, after) = pair.split_once('\\').unwrap_or((pair, ""));
        let (value, next) = match after.find('\\') {
            Some(i) => (&after[..i], &after[i..]),
            None => (after, ""),
        };
        if k.starts_with(key) {
            return Some(value);
        }
        rest = next;
    }
    None
}

/// What a server says about itself (`serverlist_info_t`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ServerInfo {
    /// `gamename`.
    pub game: String,
    /// `modname`.
    pub mod_name: String,
    /// `mapname`.
    pub map: String,
    /// `hostname`, with its `^` colour codes.
    pub name: String,
    /// `protocol`, -1 when missing.
    pub protocol: i32,
    /// `clients`.
    pub players: i32,
    /// `bots`, -1 when missing.
    pub bots: i32,
    /// `sv_maxclients`.
    pub max_players: i32,
    /// `gameversion`.
    pub game_version: i32,
    /// `qcstatus`: the game type, a `:`, then the rules' details.
    pub qcstatus: String,
    /// The player lines of a `statusResponse` (`score ping "name"`, then
    /// the team with `sv_status_show_qcstatus`), joined by new lines.
    pub player_lines: String,
}

// The menu's server browser reads these; the console listing does not.
impl ServerInfo {
    /// `numhumans`: the players less the bots (none when unknown).
    pub fn humans(&self) -> i32 {
        self.players - self.bots.max(0)
    }

    /// `freeslots`, for a filter on full servers (not in the menu yet).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn free_slots(&self) -> i32 {
        self.max_players - self.players
    }

    /// The game type: `qcstatus` up to its first `:`, or nothing.
    pub fn game_type(&self) -> &str {
        self.qcstatus.split_once(':').map_or("", |(t, _)| t)
    }

    fn from_info(info: &str, player_lines: &str) -> Self {
        let text = |k| info_value(info, k).unwrap_or("").to_string();
        let number = |k, missing| info_value(info, k).map_or(missing, atoi);
        Self {
            game: text("gamename"),
            mod_name: text("modname"),
            map: text("mapname"),
            name: text("hostname"),
            protocol: number("protocol", -1),
            players: number("clients", 0),
            bots: number("bots", -1),
            max_players: number("sv_maxclients", 0),
            game_version: number("gameversion", 0),
            qcstatus: text("qcstatus"),
            player_lines: player_lines.to_string(),
        }
    }
}

/// C's `atoi`: leading blanks, a sign, then digits up to anything else;
/// 0 without digits.
fn atoi(s: &str) -> i32 {
    let s = s.trim_start();
    let (sign, digits) = match s.as_bytes().first() {
        Some(b'-') => (-1i64, &s[1..]),
        Some(b'+') => (1, &s[1..]),
        _ => (1, s),
    };
    let mut n = 0i64;
    for b in digits.bytes().take_while(u8::is_ascii_digit) {
        n = (n * 10 + (b - b'0') as i64).min(i64::from(i32::MAX) + 1);
    }
    (sign * n).clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

/// A connectionless packet the server list understands.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    /// A master's list of servers.
    Servers(Vec<SocketAddr>),
    /// A server's `statusResponse` or `infoResponse`.
    Info(ServerInfo),
}

/// Read a packet, with its four `0xFF` bytes; `None` for anything else.
pub fn parse_reply(packet: &[u8]) -> Option<Reply> {
    let body = packet.strip_prefix(&CONNECTIONLESS)?;
    if let Some(list) = body.strip_prefix(b"getserversExtResponse") {
        return Some(Reply::Servers(parse_dp_list(list, true)));
    }
    // The engine checks for `getserversResponse\` but parses from the
    // backslash.
    if body.starts_with(b"getserversResponse\\") {
        return Some(Reply::Servers(parse_dp_list(&body[18..], false)));
    }
    // The info text stops at the first NUL, as a C string would.
    let text = |b: &[u8]| String::from_utf8_lossy(b.split(|c| *c == 0).next().unwrap_or(&[])).into_owned();
    if let Some(rest) = body.strip_prefix(b"statusResponse\n") {
        let text = text(rest);
        let (info, players) = text.split_once('\n').unwrap_or((&text, ""));
        return Some(Reply::Info(ServerInfo::from_info(info, players)));
    }
    if let Some(rest) = body.strip_prefix(b"infoResponse\n") {
        return Some(Reply::Info(ServerInfo::from_info(&text(rest), "")));
    }
    None
}

/// Where a server is in the queries (`serverlist_query_state`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Query {
    /// Asked, no answer yet (`SQS_QUERYING`).
    Querying,
    /// Answered (`SQS_QUERIED`).
    Queried,
    /// Given up on after `max_tries` (`SQS_TIMEDOUT`).
    TimedOut,
}

/// One server of the list (`serverlist_entry_t`).
#[derive(Debug, Clone)]
pub struct Entry {
    pub address: SocketAddr,
    pub query: Query,
    /// Milliseconds from the last `getstatus` to the answer, 0 to 9999;
    /// `None` before any.
    pub ping: Option<u32>,
    pub info: ServerInfo,
    /// When the last `getstatus` went, and how many went.
    query_time: f64,
    tries: u32,
}

/// The server list being filled (`serverlist_cache` and the query queue).
#[derive(Debug, Default)]
pub struct ServerList {
    pub entries: Vec<Entry>,
    /// `serverlist_querywaittime`: no `getstatus` before this time, 0.25 s
    /// after each master reply, "to avoid messing up the ping times".
    wait_until: f64,
    /// `querycounter`: the fraction of a query owed to the next frame.
    owed: f32,
}

impl ServerList {
    pub fn new() -> Self {
        Self::default()
    }

    /// Ask `address` too, as a favourite or `net_slist_extra` entry is
    /// (`PrepareQuery`); a listed address changes nothing.
    pub fn add(&mut self, address: SocketAddr) {
        if self.entries.len() < TOTAL_SIZE && !self.entries.iter().any(|e| e.address == address) {
            self.entries.push(Entry { address, query: Query::Querying, ping: None, info: ServerInfo::default(), query_time: 0.0, tries: 0 });
        }
    }

    /// A master's reply, or a server's, from `from` at `now` seconds.
    pub fn receive(&mut self, now: f64, from: SocketAddr, packet: &[u8]) {
        match parse_reply(packet) {
            Some(Reply::Servers(addresses)) => {
                for address in addresses {
                    // `PrepareQuery`: already listed by another master, or
                    // a full list, changes nothing.
                    if self.entries.len() >= TOTAL_SIZE {
                        break;
                    }
                    self.add(address);
                }
                self.wait_until = now + 0.25;
            }
            Some(Reply::Info(info)) => {
                // `ProcessReply`: a server that was not asked (a LAN
                // reply) is added with the time of its answer.
                let i = match self.entries.iter().position(|e| e.address == from) {
                    Some(i) => i,
                    None if self.entries.len() < TOTAL_SIZE => {
                        self.entries.push(Entry { address: from, query: Query::Querying, ping: Some(100000), info: ServerInfo::default(), query_time: now, tries: 0 });
                        self.entries.len() - 1
                    }
                    None => return,
                };
                let e = &mut self.entries[i];
                let ping = (((now - e.query_time) * 1000.0 + 0.5) as i64).clamp(0, 9999) as u32;
                e.ping = Some(e.ping.map_or(ping, |p| p.min(ping)));
                e.info = info;
                e.query = Query::Queried;
            }
            None => {}
        }
    }

    /// `NetConn_QueryQueueFrame` for a frame of `dt` seconds ending at
    /// `now`: the `getstatus` packets to send now, at most
    /// `queries_per_second` a second and `queries_per_frame` a frame. A
    /// server is asked again after `timeout` seconds, and given up on after
    /// `max_tries` unanswered queries.
    pub fn frame(&mut self, now: f64, dt: f32, p: &Params) -> Vec<(SocketAddr, Vec<u8>)> {
        let mut out = Vec::new();
        if self.wait_until > now {
            return out;
        }
        self.owed += dt * p.queries_per_second;
        let max = (self.owed as usize).min(p.queries_per_frame);
        self.owed -= max as f32;
        if max == 0 {
            return out;
        }
        let timeout = now - p.timeout;
        for e in &mut self.entries {
            if out.len() >= max {
                break;
            }
            if e.query != Query::Querying || (e.tries != 0 && e.query_time > timeout) {
                continue;
            }
            if e.tries != p.max_tries {
                out.push((e.address, connectionless("getstatus")));
                e.query_time = now;
                e.tries += 1;
            } else {
                e.query = Query::TimedOut;
            }
        }
        out
    }

    /// Whether some server is still waiting for an answer.
    pub fn busy(&self) -> bool {
        self.entries.iter().any(|e| e.query == Query::Querying)
    }

    /// The servers that answered, as the menu's default view: full and
    /// empty servers shown (`filterShowFull`, `filterShowEmpty` on), sorted
    /// by ping, lowest first.
    pub fn answered(&self) -> Vec<&Entry> {
        let mut list: Vec<&Entry> = self.entries.iter().filter(|e| e.query == Query::Queried).collect();
        list.sort_by_key(|e| e.ping.unwrap_or(u32::MAX));
        list
    }
}

/// `line1` and `line2` of `NetConn_ClientParsePacket_ServerList_UpdateCache`
/// without their colour codes: ping, players / slots and name, then the
/// address, game, mod and map.
pub fn describe(e: &Entry) -> String {
    let i = &e.info;
    format!(
        "{:5} {:3}/{:3} {:<65.65}\n{:<21.21} {:<19.19} {:<17.17} {:<20.20}",
        e.ping.unwrap_or(0),
        i.players,
        i.max_players,
        i.name,
        e.address.to_string(),
        i.game,
        i.mod_name,
        i.map
    )
}

/// Query the `masters` (host or host:port) and the `extra` servers over
/// UDP for `seconds`, as `net_slist` does, and return the list. The
/// socket is IPv4 or IPv6 after the first master or server that resolves;
/// the masters' answers are only taken from the masters.
pub fn browse(masters: &[&str], extra: &[SocketAddr], seconds: f64, p: &Params) -> std::io::Result<ServerList> {
    browse_watched(masters, extra, seconds, p, &mut |_| true)
}

/// [`browse`], calling `watch` with the list after each round of
/// packets (every 10 ms); the browse stops early when it returns false.
pub fn browse_watched(masters: &[&str], extra: &[SocketAddr], seconds: f64, p: &Params, watch: &mut dyn FnMut(&ServerList) -> bool) -> std::io::Result<ServerList> {
    use std::net::UdpSocket;
    use std::time::{Duration, Instant};
    let masters = resolve_masters(masters);
    let ipv6 = masters.first().or(extra.first()).is_some_and(SocketAddr::is_ipv6);
    let socket = UdpSocket::bind(if ipv6 { "[::]:0" } else { "0.0.0.0:0" })?;
    socket.set_nonblocking(true)?;
    let mut list = ServerList::new();
    for address in extra {
        list.add(*address);
    }
    for master in &masters {
        // An unreachable master is skipped, as `NetConn_Write` ignores
        // its error.
        let _ = socket.send_to(&getservers(ipv6), master);
    }
    let start = Instant::now();
    let mut last = 0.0;
    let mut buffer = vec![0u8; 65536];
    loop {
        let now = start.elapsed().as_secs_f64();
        loop {
            match socket.recv_from(&mut buffer) {
                Ok((n, from)) => {
                    let from = canonical(from);
                    let packet = &buffer[..n];
                    let from_master = masters.contains(&from);
                    if matches!(parse_reply(packet), Some(Reply::Servers(_))) && !from_master {
                        continue;
                    }
                    list.receive(now, from, packet);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                // An ICMP "port unreachable" from a dead server.
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused || e.kind() == std::io::ErrorKind::ConnectionReset => {}
                Err(e) => return Err(e),
            }
        }
        for (to, packet) in list.frame(now, (now - last) as f32, p) {
            let _ = socket.send_to(&packet, to);
        }
        last = now;
        if !watch(&list) || now >= seconds || (now > 1.0 && !list.busy()) {
            return Ok(list);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// `address` with an IPv4-mapped IPv6 address (`[::ffff:1.2.3.4]`, as
/// a dual-stack socket reports IPv4 senders) written as IPv4, so a reply
/// matches the server it answers and its ping is measured.
fn canonical(address: SocketAddr) -> SocketAddr {
    SocketAddr::new(address.ip().to_canonical(), address.port())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapped_addresses_are_the_ipv4_servers() {
        assert_eq!(canonical(addr("[::ffff:195.90.208.19]:26000")), addr("195.90.208.19:26000"));
        assert_eq!(canonical(addr("[2001:db8::1]:26000")), addr("[2001:db8::1]:26000"));
    }

    fn addr(s: &str) -> SocketAddr {
        s.parse().unwrap()
    }

    #[test]
    fn the_master_query_names_nexuiz_and_protocol_3() {
        assert_eq!(getservers(false), b"\xFF\xFF\xFF\xFFgetservers Nexuiz 3 empty full");
        assert_eq!(getservers(true), b"\xFF\xFF\xFF\xFFgetserversExt Nexuiz 3 empty full ipv4 ipv6");
    }

    #[test]
    fn a_master_list_gives_addresses_and_skips_the_end_marker() {
        let mut packet = connectionless("getserversResponse");
        packet.extend_from_slice(b"\\\x7f\x00\x00\x01\x6d\x38");
        packet.extend_from_slice(b"\\\x0a\x00\x00\x02\x00\x00"); // port 0
        packet.extend_from_slice(b"\\\xff\xff\xff\xff\x6d\x38"); // broadcast
        packet.extend_from_slice(b"\\EOT\x00\x00\x00");
        assert_eq!(parse_reply(&packet), Some(Reply::Servers(vec![addr("127.0.0.1:27960")])));
        // The extended list adds IPv6.
        let mut packet = connectionless("getserversExtResponse");
        packet.push(b'/');
        packet.extend_from_slice(&Ipv6Addr::LOCALHOST.octets());
        packet.extend_from_slice(&[0x6d, 0x38]);
        packet.extend_from_slice(b"\\\x7f\x00\x00\x01\x6d\x39");
        assert_eq!(parse_reply(&packet), Some(Reply::Servers(vec![addr("[::1]:27960"), addr("127.0.0.1:27961")])));
        // IPv6 in a plain list stops it.
        assert!(parse_dp_list(b"/0123456789abcdef01", false).is_empty());
    }

    #[test]
    fn info_strings_match_keys_by_prefix_as_the_engine_does() {
        let info = "\\gamename\\Nexuiz\\clients2\\7\\clients\\3\\mapname\\aggressor";
        assert_eq!(info_value(info, "gamename"), Some("Nexuiz"));
        assert_eq!(info_value(info, "mapname"), Some("aggressor"));
        // `clients2` comes first and starts with `clients`.
        assert_eq!(info_value(info, "clients"), Some("7"));
        assert_eq!(info_value(info, "hostname"), None);
        assert_eq!(info_value("gamename\\x", "gamename"), None);
        assert_eq!(atoi(" 12abc"), 12);
        assert_eq!(atoi("-3"), -3);
        assert_eq!(atoi("x"), 0);
    }

    #[test]
    fn a_status_reply_gives_the_server_and_its_players() {
        let packet = connectionless(
            "statusResponse\n\\gamename\\Nexuiz\\modname\\data\\gameversion\\20000\\sv_maxclients\\16\\clients\\3\\bots\\1\\mapname\\aggressor\\hostname\\^1Red ^7server\\protocol\\3\\qcstatus\\dm:20000:P0:S5:F2:MRexuiz\n10 50 \"player\"\n0 0 \"[BOT]Bot\"\n",
        );
        let Some(Reply::Info(info)) = parse_reply(&packet) else { panic!() };
        assert_eq!((info.game.as_str(), info.map.as_str(), info.name.as_str()), ("Nexuiz", "aggressor", "^1Red ^7server"));
        assert_eq!((info.players, info.bots, info.max_players, info.protocol, info.game_version), (3, 1, 16, 3, 20000));
        assert_eq!((info.humans(), info.free_slots(), info.game_type()), (2, 13, "dm"));
        assert_eq!(info.player_lines, "10 50 \"player\"\n0 0 \"[BOT]Bot\"\n");
        // Without `bots` all players are people.
        let Some(Reply::Info(info)) = parse_reply(&connectionless("infoResponse\n\\clients\\4")) else { panic!() };
        assert_eq!((info.bots, info.humans(), info.protocol), (-1, 4, -1));
        assert_eq!(parse_reply(b"\xFF\xFF\xFF\xFFping"), None);
        assert_eq!(parse_reply(b"statusResponse\n"), None);
    }

    #[test]
    fn servers_are_asked_at_20_a_second_after_a_cooldown_and_given_up_after_3_tries() {
        let p = Params::default();
        let mut list = ServerList::new();
        let mut packet = connectionless("getserversResponse");
        for i in 1..=6u8 {
            packet.extend_from_slice(&[b'\\', 10, 0, 0, i, 0x6d, 0x38]);
        }
        list.receive(10.0, addr("1.2.3.4:27950"), &packet);
        // The same list from another master adds nothing.
        list.receive(10.0, addr("5.6.7.8:27950"), &packet);
        assert_eq!(list.entries.len(), 6);
        // Nothing during the 0.25 s cooldown.
        assert!(list.frame(10.1, 0.1, &p).is_empty());
        // 0.1 s at 20 a second: 2 queries; a long frame is capped at 4.
        let sent = list.frame(10.3, 0.1, &p);
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[0], (addr("10.0.0.1:27960"), connectionless("getstatus")));
        assert_eq!(list.frame(10.4, 1.0, &p).len(), 4);
        // Every server asked once; none again before the 4 s timeout.
        assert!(list.frame(11.0, 1.0, &p).is_empty());
        // The first answers 30 ms later than asked.
        list.receive(10.33, addr("10.0.0.1:27960"), &connectionless("infoResponse\n\\hostname\\a"));
        assert_eq!(list.entries[0].ping, Some(30));
        assert_eq!(list.entries[0].query, Query::Queried);
        // The rest are asked twice more, then dropped.
        let mut t = 15.0;
        for _ in 0..3 {
            for _ in 0..3 {
                list.frame(t, 1.0, &p);
            }
            t += 5.0;
        }
        assert!(list.entries[1..].iter().all(|e| e.query == Query::TimedOut), "{:?}", list.entries);
        assert!(!list.busy());
        assert_eq!(list.answered().len(), 1);
    }

    #[test]
    fn an_unasked_server_s_reply_is_listed() {
        let mut list = ServerList::new();
        list.receive(1.0, addr("192.168.1.2:26000"), &connectionless("statusResponse\n\\hostname\\lan\n"));
        assert_eq!(list.answered().len(), 1);
        assert_eq!(list.entries[0].ping, Some(0));
    }
}
