//! Joining a DarkPlacesRM server: the connectionless handshake and the
//! message channel, ported from `netconn.c` (`NetConn_ClientFrame`'s
//! connect retries, the `challenge` / `accept` / `reject` cases of
//! `NetConn_ClientParsePacket`, `NetConn_SendUnreliableMessage` and
//! `NetConn_ReceivedMessage`) for protocols other than QuakeWorld.
//!
//! The handshake: `getchallenge` once a second, at most 12 times; the
//! server answers `challenge <text>`, the client sends
//! `connect\protocol\darkplaces 3\protocols\<names><userinfo>\challenge\<text>`
//! and the server answers `accept` or `reject <reason>`. The old NetQuake
//! `CCREQ_CONNECT` the engine also sends, for servers that predate the
//! challenge, is not: every Rexuiz server answers the challenge. Encryption
//! (`d0_blind_id`) is not ported either: without keys the engine sends
//! plain packets, as here.
//!
//! The channel: every packet starts with a big-endian length and flags
//! word, then a big-endian sequence number. Unreliable messages
//! (`NETFLAG_UNRELIABLE`) are numbered on their own and late ones are
//! dropped. A reliable message goes in fragments of up to 1024 bytes
//! (`NETFLAG_DATA`, the last with `NETFLAG_EOM`), one at a time: each is
//! acknowledged (`NETFLAG_ACK`) before the next goes, and resent after a
//! second without an acknowledgement. [`Channel`] works the same for a
//! client or a server.

/// `NETFLAG_*`, the high bits of the first word.
pub const NETFLAG_LENGTH_MASK: u32 = 0x0000_ffff;
pub const NETFLAG_DATA: u32 = 0x0001_0000;
pub const NETFLAG_ACK: u32 = 0x0002_0000;
pub const NETFLAG_EOM: u32 = 0x0008_0000;
pub const NETFLAG_UNRELIABLE: u32 = 0x0010_0000;
pub const NETFLAG_CTL: u32 = 0x8000_0000;
/// `NET_HEADERSIZE`: the flags word and the sequence.
pub const NET_HEADERSIZE: usize = 8;
/// `MAX_PACKETFRAGMENT`.
pub const MAX_PACKETFRAGMENT: usize = 1024;
/// `NET_MAXMESSAGE`: the largest reliable message.
pub const NET_MAXMESSAGE: usize = 65536;

/// `Protocol_Names` as the engine builds it: the names of
/// `protocolversioninfo` joined by spaces, except that the loop adds a
/// space only from the third name on, so the first two run together.
/// The server reads only `protocol`, so the list is informative.
pub fn protocol_names() -> String {
    let names = ["DP7", "DP6", "DP5", "DP4", "DP3", "DP2", "DP1", "QUAKEDP", "QUAKE", "QW"];
    let mut out = String::new();
    for (i, name) in names.iter().enumerate() {
        if i > 1 {
            out.push(' ');
        }
        out.push_str(name);
    }
    out
}

/// What the handshake asks the caller to do.
#[derive(Debug, Clone, PartialEq)]
pub enum Handshake {
    /// Send these bytes to the server.
    Send(Vec<u8>),
    /// The server accepted: open a [`Channel`].
    Accepted,
    /// The server refused, with its reason (at most 127 bytes).
    Rejected(String),
    /// No answer after the last try (`Connect: Failed`).
    Failed,
}

/// The connect attempt (`cls.connect_*`).
#[derive(Debug, Clone)]
pub struct Connect {
    /// `connect_userinfo`: `\key\value` pairs from `connect HOST KEY
    /// VALUE...`, empty by default.
    pub userinfo: String,
    remaining_tries: i32,
    next_send: f64,
    done: bool,
}

// The client reads `done` and the channel's sending side once it answers
// the sign-on; for now only the probe and the tests use them.
#[cfg_attr(not(test), allow(dead_code))]
impl Connect {
    pub fn new(userinfo: &str) -> Self {
        // `CL_Connect`: 3 tries, the first one at once.
        Self { userinfo: userinfo.to_string(), remaining_tries: 3, next_send: 0.0, done: false }
    }

    /// Whether the attempt is over.
    pub fn done(&self) -> bool {
        self.done
    }

    /// `NetConn_ClientFrame`: a `getchallenge` once a second; after 12
    /// unanswered ones (the tries go from 3 down to -9), failure.
    pub fn frame(&mut self, now: f64) -> Option<Handshake> {
        if self.done || self.next_send >= now {
            return None;
        }
        self.next_send = now + 1.0;
        self.remaining_tries -= 1;
        if self.remaining_tries <= -10 {
            self.done = true;
            return Some(Handshake::Failed);
        }
        Some(Handshake::Send(crate::serverlist::connectionless("getchallenge")))
    }

    /// A connectionless packet from the server (the caller checks it
    /// comes from the server's address, as `net_sourceaddresscheck 1`).
    pub fn receive(&mut self, packet: &[u8]) -> Option<Handshake> {
        if self.done {
            return None;
        }
        let body = packet.strip_prefix(&crate::serverlist::CONNECTIONLESS)?;
        if let Some(challenge) = body.strip_prefix(b"challenge ") {
            // The challenge runs to the end of the C string.
            let challenge = challenge.split(|b| *b == 0).next().unwrap_or(&[]);
            let mut out = crate::serverlist::connectionless(&format!("connect\\protocol\\darkplaces 3\\protocols\\{}{}\\challenge\\", protocol_names(), self.userinfo));
            out.extend_from_slice(challenge);
            return Some(Handshake::Send(out));
        }
        if body == b"accept" {
            self.done = true;
            return Some(Handshake::Accepted);
        }
        if body.len() > 7 && body.starts_with(b"reject ") {
            self.done = true;
            let reason = &body[7..body.len().min(7 + 127)];
            return Some(Handshake::Rejected(String::from_utf8_lossy(reason).into_owned()));
        }
        None
    }
}

/// A packet's header word and sequence, in network order.
fn header(flags: u32, length: usize, sequence: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(length);
    out.extend_from_slice(&(length as u32 | flags).to_be_bytes());
    out.extend_from_slice(&sequence.to_be_bytes());
    out
}

/// What a received packet brought.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Received {
    /// Packets to send back at once: the acknowledgement of a reliable
    /// fragment, or the next fragment of ours once the last was
    /// acknowledged.
    pub send: Vec<Vec<u8>>,
    /// A complete message (an unreliable one, or a whole reliable one).
    pub message: Option<Vec<u8>>,
}

/// One side of a connection (`netconn_t` for protocols other than
/// QuakeWorld).
#[derive(Debug, Clone, Default)]
#[cfg_attr(not(test), allow(dead_code))]
pub struct Channel {
    /// `message`: reliable data written since the last send.
    pub reliable: Vec<u8>,
    /// `sendMessage`: the reliable message being sent, from the fragment
    /// in flight on.
    send_message: Vec<u8>,
    /// `nq.sendSequence`, `nq.ackSequence`, `nq.receiveSequence`,
    /// `nq.unreliableReceiveSequence`, `outgoing_unreliable_sequence`.
    send_sequence: u32,
    ack_sequence: u32,
    receive_sequence: u32,
    unreliable_receive_sequence: u32,
    unreliable_send_sequence: u32,
    /// `receiveMessage`: the fragments of the reliable message coming in.
    receive_message: Vec<u8>,
    /// `lastSendTime`: when the fragment in flight last went.
    last_send: f64,
    /// `lastMessageTime`: when the peer was last heard from.
    pub last_message: f64,
}

#[cfg_attr(not(test), allow(dead_code))]
impl Channel {
    pub fn new(now: f64) -> Self {
        Self { last_message: now, ..Self::default() }
    }

    /// Whether a reliable message is still on its way.
    pub fn sending(&self) -> bool {
        !self.send_message.is_empty()
    }

    /// The fragment at the front of `send_message`, numbered `sequence`.
    fn fragment(&self, sequence: u32) -> Vec<u8> {
        let (len, eom) = if self.send_message.len() <= MAX_PACKETFRAGMENT { (self.send_message.len(), NETFLAG_EOM) } else { (MAX_PACKETFRAGMENT, 0) };
        let mut packet = header(NETFLAG_DATA | eom, NET_HEADERSIZE + len, sequence);
        packet.extend_from_slice(&self.send_message[..len]);
        packet
    }

    /// `NetConn_SendUnreliableMessage` at `now`: resend the reliable
    /// fragment in flight after a second, start the next reliable message
    /// if none is (and `suppress_reliables` is off, as during a NetQuake
    /// sign-on), then send `unreliable` if not empty. Returns the packets,
    /// or `None` if a message is too big.
    pub fn send(&mut self, now: f64, unreliable: &[u8], suppress_reliables: bool) -> Option<Vec<Vec<u8>>> {
        let mut out = Vec::new();
        if self.sending() && now - self.last_send > 1.0 {
            out.push(self.fragment(self.send_sequence.wrapping_sub(1)));
            self.last_send = now;
        }
        if !self.sending() && !self.reliable.is_empty() && !suppress_reliables {
            if self.reliable.len() > NET_MAXMESSAGE {
                return None;
            }
            self.send_message = std::mem::take(&mut self.reliable);
            out.push(self.fragment(self.send_sequence));
            self.send_sequence = self.send_sequence.wrapping_add(1);
            self.last_send = now;
        }
        if !unreliable.is_empty() {
            if NET_HEADERSIZE + unreliable.len() > NET_HEADERSIZE + NET_MAXMESSAGE {
                return None;
            }
            let mut packet = header(NETFLAG_UNRELIABLE, NET_HEADERSIZE + unreliable.len(), self.unreliable_send_sequence);
            packet.extend_from_slice(unreliable);
            self.unreliable_send_sequence = self.unreliable_send_sequence.wrapping_add(1);
            out.push(packet);
        }
        Some(out)
    }

    /// `NetConn_ReceivedMessage` for a packet from the peer at `now`.
    /// Control packets and packets whose length word does not match are
    /// ignored.
    pub fn receive(&mut self, now: f64, packet: &[u8]) -> Received {
        let mut r = Received::default();
        if packet.len() < NET_HEADERSIZE {
            return r;
        }
        let word = u32::from_be_bytes(packet[0..4].try_into().unwrap());
        let flags = word & !NETFLAG_LENGTH_MASK;
        if flags & NETFLAG_CTL != 0 || (word & NETFLAG_LENGTH_MASK) as usize != packet.len() {
            return r;
        }
        let sequence = u32::from_be_bytes(packet[4..8].try_into().unwrap());
        let data = &packet[NET_HEADERSIZE..];
        if flags & NETFLAG_UNRELIABLE != 0 {
            // Late or repeated ones are dropped; a gap is lost packets.
            if sequence >= self.unreliable_receive_sequence {
                self.unreliable_receive_sequence = sequence.wrapping_add(1);
                self.last_message = now;
                if !data.is_empty() {
                    r.message = Some(data.to_vec());
                }
            }
        } else if flags & NETFLAG_ACK != 0 {
            if sequence == self.send_sequence.wrapping_sub(1) && sequence == self.ack_sequence {
                self.ack_sequence = self.ack_sequence.wrapping_add(1);
                self.last_message = now;
                if self.send_message.len() > MAX_PACKETFRAGMENT {
                    self.send_message.drain(..MAX_PACKETFRAGMENT);
                    r.send.push(self.fragment(self.send_sequence));
                    self.send_sequence = self.send_sequence.wrapping_add(1);
                    self.last_send = now;
                } else {
                    self.send_message.clear();
                }
            }
        } else if flags & NETFLAG_DATA != 0 {
            // Every fragment is acknowledged, a repeat too (its first
            // acknowledgement may have been lost).
            r.send.push(header(NETFLAG_ACK, NET_HEADERSIZE, sequence));
            if sequence == self.receive_sequence {
                self.last_message = now;
                self.receive_sequence = self.receive_sequence.wrapping_add(1);
                if self.receive_message.len() + data.len() <= NET_MAXMESSAGE {
                    self.receive_message.extend_from_slice(data);
                } else {
                    // "Reliable message too big for message buffer!"
                    self.receive_message.clear();
                    return r;
                }
                if flags & NETFLAG_EOM != 0 {
                    let message = std::mem::take(&mut self.receive_message);
                    if !message.is_empty() {
                        r.message = Some(message);
                    }
                }
            }
        }
        r
    }
}

/// What [`probe`] saw.
#[derive(Debug, Default)]
pub struct Probe {
    /// How the handshake ended.
    pub handshake: Option<Handshake>,
    /// The messages received, reliable or not, in order.
    pub messages: Vec<Vec<u8>>,
}

/// Connect to `server` over UDP and listen for `seconds`, acknowledging
/// what comes but sending nothing else: enough to see the server's first
/// sign-on messages. The full client reads them; this checks the
/// handshake and the channel against a real server.
pub fn probe(server: std::net::SocketAddr, seconds: f64) -> std::io::Result<Probe> {
    use std::net::UdpSocket;
    use std::time::{Duration, Instant};
    let socket = UdpSocket::bind(if server.is_ipv6() { "[::]:0" } else { "0.0.0.0:0" })?;
    socket.set_nonblocking(true)?;
    let start = Instant::now();
    let mut connect = Connect::new("");
    let mut channel: Option<Channel> = None;
    let mut out = Probe::default();
    let mut buffer = vec![0u8; NET_HEADERSIZE + NET_MAXMESSAGE];
    loop {
        let now = start.elapsed().as_secs_f64();
        if now >= seconds {
            return Ok(out);
        }
        loop {
            let n = match socket.recv_from(&mut buffer) {
                Ok((n, from)) if from == server => n,
                Ok(_) => continue,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => continue,
                Err(e) => return Err(e),
            };
            let packet = &buffer[..n];
            if packet.starts_with(&crate::serverlist::CONNECTIONLESS) {
                match connect.receive(packet) {
                    Some(Handshake::Send(p)) => {
                        socket.send_to(&p, server)?;
                    }
                    Some(h) => {
                        if h == Handshake::Accepted {
                            channel = Some(Channel::new(now));
                        }
                        let over = h != Handshake::Accepted;
                        out.handshake = Some(h);
                        if over {
                            return Ok(out);
                        }
                    }
                    None => {}
                }
            } else if let Some(c) = &mut channel {
                let r = c.receive(now, packet);
                for p in r.send {
                    socket.send_to(&p, server)?;
                }
                out.messages.extend(r.message);
            }
        }
        match connect.frame(now) {
            Some(Handshake::Send(p)) => {
                socket.send_to(&p, server)?;
            }
            Some(h) => {
                out.handshake = Some(h);
                return Ok(out);
            }
            None => {}
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::serverlist::connectionless;

    #[test]
    fn the_protocol_names_run_the_first_two_together() {
        assert_eq!(protocol_names(), "DP7DP6 DP5 DP4 DP3 DP2 DP1 QUAKEDP QUAKE QW");
    }

    #[test]
    fn the_handshake_asks_a_challenge_then_connects_with_it() {
        let mut c = Connect::new("");
        assert_eq!(c.frame(0.01), Some(Handshake::Send(connectionless("getchallenge"))));
        // Once a second.
        assert_eq!(c.frame(0.5), None);
        assert!(c.frame(1.02).is_some());
        let reply = c.receive(&connectionless("challenge abc123"));
        assert_eq!(
            reply,
            Some(Handshake::Send(connectionless("connect\\protocol\\darkplaces 3\\protocols\\DP7DP6 DP5 DP4 DP3 DP2 DP1 QUAKEDP QUAKE QW\\challenge\\abc123")))
        );
        assert_eq!(c.receive(b"accept"), None);
        assert_eq!(c.receive(&connectionless("accept")), Some(Handshake::Accepted));
        assert!(c.done() && c.frame(10.0).is_none());
        // A refusal ends it too.
        let mut c = Connect::new("\\name\\x");
        assert_eq!(c.receive(&connectionless("reject Server is full.")), Some(Handshake::Rejected("Server is full.".into())));
        // Twelve tries, then failure.
        let mut c = Connect::new("");
        let sent = (0..20).filter_map(|t| c.frame(0.01 + t as f64 * 1.01)).collect::<Vec<_>>();
        assert_eq!(sent.len(), 13);
        assert_eq!(sent[12], Handshake::Failed);
    }

    #[test]
    fn unreliable_messages_arrive_in_order_or_not_at_all() {
        let mut a = Channel::new(0.0);
        let mut b = Channel::new(0.0);
        let p1 = a.send(0.0, b"one", false).unwrap();
        let p2 = a.send(0.0, b"two", false).unwrap();
        assert_eq!(p1[0][..8], [0x00, 0x10, 0x00, 11, 0, 0, 0, 0]);
        assert_eq!(b.receive(0.1, &p2[0]).message.as_deref(), Some(&b"two"[..]));
        // The older one comes late: dropped.
        assert_eq!(b.receive(0.1, &p1[0]).message, None);
        // A wrong length word is ignored.
        let mut bad = a.send(0.0, b"three", false).unwrap().remove(0);
        bad.push(0);
        assert_eq!(b.receive(0.2, &bad), Received::default());
    }

    #[test]
    fn a_long_reliable_message_goes_in_acknowledged_fragments() {
        let mut a = Channel::new(0.0);
        let mut b = Channel::new(0.0);
        let message: Vec<u8> = (0..2500u32).map(|i| i as u8).collect();
        a.reliable.extend_from_slice(&message);
        let first = a.send(0.0, &[], false).unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(u32::from_be_bytes(first[0][..4].try_into().unwrap()), NETFLAG_DATA | (8 + 1024));
        // Nothing new goes before the acknowledgement; after a second the
        // fragment goes again, with the same number.
        assert!(a.send(0.5, &[], false).unwrap().is_empty());
        let again = a.send(1.6, &[], false).unwrap();
        assert_eq!(again, first);
        let mut got = None;
        let mut to_b = first;
        for _ in 0..10 {
            let mut to_a = Vec::new();
            for p in to_b.drain(..) {
                let r = b.receive(2.0, &p);
                to_a.extend(r.send);
                got = got.or(r.message);
            }
            for p in to_a {
                to_b.extend(a.receive(2.0, &p).send);
            }
        }
        assert_eq!(got.as_deref(), Some(&message[..]));
        assert!(!a.sending());
        // The last fragment carried EOM and 452 bytes.
        let mut c = Channel::new(0.0);
        c.reliable.extend_from_slice(&message[..452]);
        let p = c.send(0.0, &[], false).unwrap();
        assert_eq!(u32::from_be_bytes(p[0][..4].try_into().unwrap()), NETFLAG_DATA | NETFLAG_EOM | (8 + 452));
        // A repeated fragment is acknowledged again but delivered once.
        let mut d = Channel::new(0.0);
        assert!(d.receive(0.0, &p[0]).message.is_some());
        let r = d.receive(0.0, &p[0]);
        assert_eq!((r.send.len(), r.message), (1, None));
    }
}
