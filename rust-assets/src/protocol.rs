//! The DarkPlaces network messages' basic types, shared by the viewer's
//! client and the Rust server: the protocol versions, reading
//! (`MSG_Read*`) and writing (`MSG_Write*`) little-endian values, and
//! the message numbers (`svc_*` from the server, `clc_*` from the
//! client), from DarkPlacesRM's `common.c` and `protocol.h`.

/// A protocol a server can speak (`protocolversion_t`), by its number in
/// `svc_serverinfo` (`protocolversioninfo`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Protocol {
    /// Never read from a number: 15 is QUAKEDP's too.
    #[allow(dead_code)]
    Quake,
    QuakeDp,
    QuakeWorld,
    Dp1,
    Dp2,
    Dp3,
    Dp4,
    Dp5,
    Dp6,
    Dp7,
}

impl Protocol {
    /// `Protocol_EnumForNumber`: the first table entry with the number,
    /// so 15 reads as QUAKEDP (listed before QUAKE).
    pub fn from_number(n: i32) -> Option<Self> {
        Some(match n {
            3504 => Protocol::Dp7,
            3503 => Protocol::Dp6,
            3502 => Protocol::Dp5,
            3501 => Protocol::Dp4,
            3500 => Protocol::Dp3,
            97 => Protocol::Dp2,
            96 => Protocol::Dp1,
            15 => Protocol::QuakeDp,
            28 => Protocol::QuakeWorld,
            _ => return None,
        })
    }

    /// Quake, QUAKEDP or QuakeWorld: coordinates and angles in their
    /// small forms.
    pub fn quake_like(self) -> bool {
        matches!(self, Protocol::Quake | Protocol::QuakeDp | Protocol::QuakeWorld)
    }
}

/// `sizebuf_t` being read (`MSG_Read*`). A clone reads on from the same
/// place without moving the original: a format can be tried first.
#[derive(Clone)]
pub struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
    /// `badread`: something was read past the end.
    pub bad: bool,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0, bad: false }
    }

    /// Whether everything was read.
    pub fn done(&self) -> bool {
        self.pos >= self.data.len()
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.pos + n > self.data.len() {
            self.bad = true;
            return None;
        }
        self.pos += n;
        Some(&self.data[self.pos - n..self.pos])
    }

    /// `MSG_ReadBytes`: the next `n` bytes; fewer past the end, which
    /// marks the read bad.
    pub fn bytes(&mut self, n: usize) -> &'a [u8] {
        match self.take(n) {
            Some(b) => b,
            None => {
                let rest = &self.data[self.pos.min(self.data.len())..];
                self.pos = self.data.len();
                rest
            }
        }
    }

    /// `MSG_ReadByte`: 0 to 255, or -1 past the end.
    pub fn byte(&mut self) -> i32 {
        self.take(1).map_or(-1, |b| b[0] as i32)
    }

    /// `MSG_ReadChar`: -128 to 127, or -1 past the end.
    pub fn char(&mut self) -> i32 {
        self.take(1).map_or(-1, |b| b[0] as i8 as i32)
    }

    /// `MSG_ReadShort`: signed, or -1 past the end.
    pub fn short(&mut self) -> i32 {
        self.take(2).map_or(-1, |b| i16::from_le_bytes([b[0], b[1]]) as i32)
    }

    /// `(unsigned short) MSG_ReadShort`; 65535 past the end, as the cast
    /// of -1 gives.
    pub fn ushort(&mut self) -> u32 {
        self.short() as u16 as u32
    }

    /// `MSG_ReadLong`, or -1 past the end.
    pub fn long(&mut self) -> i32 {
        self.take(4).map_or(-1, |b| i32::from_le_bytes(b.try_into().unwrap()))
    }

    /// `MSG_ReadFloat`, or -1 past the end.
    pub fn float(&mut self) -> f32 {
        self.take(4).map_or(-1.0, |b| f32::from_le_bytes(b.try_into().unwrap()))
    }

    /// `MSG_ReadString`: bytes up to a 0 or the end (a byte read as -1
    /// ends it too), kept as Latin-1 where not UTF-8.
    pub fn string(&mut self) -> String {
        let bytes = self.string_bytes();
        String::from_utf8(bytes).unwrap_or_else(|e| e.into_bytes().iter().map(|&b| b as char).collect())
    }

    /// `MSG_ReadString` as raw bytes.
    pub fn string_bytes(&mut self) -> Vec<u8> {
        let mut bytes = Vec::new();
        loop {
            let c = self.byte();
            if c <= 0 {
                break;
            }
            bytes.push(c as u8);
        }
        bytes
    }

    /// `MSG_ReadCoord`: 1/8 units in 16 bits for Quake, whole units in
    /// 16 bits for DP2 to DP4, a float otherwise.
    pub fn coord(&mut self, p: Protocol) -> f32 {
        if p.quake_like() {
            self.short() as f32 * (1.0 / 8.0)
        } else if matches!(p, Protocol::Dp2 | Protocol::Dp3 | Protocol::Dp4) {
            self.short() as f32
        } else {
            self.float()
        }
    }

    /// `MSG_ReadVector`.
    pub fn vector(&mut self, p: Protocol) -> [f32; 3] {
        [self.coord(p), self.coord(p), self.coord(p)]
    }

    /// `MSG_ReadAngle`: 360/256 degree steps up to DP4 (and QuakeWorld),
    /// 360/65536 after.
    pub fn angle(&mut self, p: Protocol) -> f32 {
        if p.quake_like() || p <= Protocol::Dp4 {
            self.char() as f32 * (360.0 / 256.0)
        } else {
            self.angle16()
        }
    }

    /// `MSG_ReadAngle16i`.
    pub fn angle16(&mut self) -> f32 {
        self.short() as f32 * (360.0 / 65536.0)
    }
}

/// `sizebuf_t` being written (`MSG_Write*`).
#[derive(Debug, Default, Clone)]
pub struct Writer(pub Vec<u8>);

impl Writer {
    pub fn byte(&mut self, b: i32) {
        self.0.push(b as u8);
    }

    pub fn short(&mut self, s: i32) {
        self.0.extend_from_slice(&(s as u16).to_le_bytes());
    }

    pub fn long(&mut self, l: i32) {
        self.0.extend_from_slice(&l.to_le_bytes());
    }

    pub fn float(&mut self, f: f32) {
        self.0.extend_from_slice(&f.to_le_bytes());
    }

    /// `MSG_WriteString`: the bytes and a 0.
    pub fn string(&mut self, s: &str) {
        self.0.extend_from_slice(s.as_bytes());
        self.0.push(0);
    }

    /// `MSG_WriteAngle16i`: rounded half away from zero, kept to 16 bits.
    pub fn angle16(&mut self, f: f32) {
        let units = f as f64 * (65536.0 / 360.0);
        let i = if f >= 0.0 { (units + 0.5) as i32 } else { (units - 0.5) as i32 };
        self.short(i & 65535);
    }

    /// The bytes as they are.
    pub fn bytes(&mut self, b: &[u8]) {
        self.0.extend_from_slice(b);
    }

    /// `MSG_WriteCoord`, as [`Reader::coord`] reads it.
    pub fn coord(&mut self, f: f32, p: Protocol) {
        if p.quake_like() {
            self.short((f * 8.0).round() as i32);
        } else if matches!(p, Protocol::Dp2 | Protocol::Dp3 | Protocol::Dp4) {
            self.coord16(f);
        } else {
            self.float(f);
        }
    }

    /// `MSG_WriteVector`.
    pub fn vector(&mut self, v: [f32; 3], p: Protocol) {
        for x in v {
            self.coord(x, p);
        }
    }

    /// `MSG_WriteAngle`: `MSG_WriteAngle8i` up to DP4, else 16 bits.
    pub fn angle(&mut self, f: f32, p: Protocol) {
        if p.quake_like() || p <= Protocol::Dp4 {
            let units = f64::from(f) * (256.0 / 360.0);
            let i = if f >= 0.0 { (units + 0.5) as i32 } else { (units - 0.5) as i32 };
            self.byte(i & 255);
        } else {
            self.angle16(f);
        }
    }

    /// `MSG_WriteCoord16i`: rounded half away from zero.
    pub fn coord16(&mut self, f: f32) {
        self.short(if f >= 0.0 { (f + 0.5) as i32 } else { (f - 0.5) as i32 });
    }
}

/// `svc_*`, the server's message numbers: the whole table of
/// `protocol.h`, read or not.
#[allow(dead_code)]
pub mod svc {
    pub const NOP: i32 = 1;
    pub const DISCONNECT: i32 = 2;
    pub const UPDATESTAT: i32 = 3;
    pub const VERSION: i32 = 4;
    pub const SETVIEW: i32 = 5;
    pub const SOUND: i32 = 6;
    pub const TIME: i32 = 7;
    pub const PRINT: i32 = 8;
    pub const STUFFTEXT: i32 = 9;
    pub const SETANGLE: i32 = 10;
    pub const SERVERINFO: i32 = 11;
    pub const LIGHTSTYLE: i32 = 12;
    pub const UPDATENAME: i32 = 13;
    pub const UPDATEFRAGS: i32 = 14;
    pub const CLIENTDATA: i32 = 15;
    pub const STOPSOUND: i32 = 16;
    pub const UPDATECOLORS: i32 = 17;
    pub const PARTICLE: i32 = 18;
    pub const DAMAGE: i32 = 19;
    pub const SPAWNSTATIC: i32 = 20;
    pub const SPAWNBASELINE: i32 = 22;
    pub const TEMP_ENTITY: i32 = 23;
    pub const SETPAUSE: i32 = 24;
    pub const SIGNONNUM: i32 = 25;
    pub const CENTERPRINT: i32 = 26;
    pub const KILLEDMONSTER: i32 = 27;
    pub const FOUNDSECRET: i32 = 28;
    pub const SPAWNSTATICSOUND: i32 = 29;
    pub const INTERMISSION: i32 = 30;
    pub const FINALE: i32 = 31;
    pub const CDTRACK: i32 = 32;
    pub const SELLSCREEN: i32 = 33;
    pub const CUTSCENE: i32 = 34;
    pub const SHOWLMP: i32 = 35;
    pub const HIDELMP: i32 = 36;
    pub const SKYBOX: i32 = 37;
    pub const DOWNLOADDATA: i32 = 50;
    pub const UPDATESTATUBYTE: i32 = 51;
    pub const EFFECT: i32 = 52;
    pub const EFFECT2: i32 = 53;
    /// `svc_sound2` before DP4, `svc_precache` after.
    pub const PRECACHE: i32 = 54;
    pub const SPAWNBASELINE2: i32 = 55;
    pub const SPAWNSTATIC2: i32 = 56;
    pub const ENTITIES: i32 = 57;
    pub const CSQCENTITIES: i32 = 58;
    pub const SPAWNSTATICSOUND2: i32 = 59;
    pub const TRAILPARTICLES: i32 = 60;
    pub const POINTPARTICLES: i32 = 61;
    pub const POINTPARTICLES1: i32 = 62;
}

/// `clc_*`, the client's message numbers.
#[allow(dead_code)]
pub mod clc {
    pub const DISCONNECT: i32 = 2;
    pub const MOVE: i32 = 3;
    pub const STRINGCMD: i32 = 4;
    pub const ACKFRAME: i32 = 50;
    /// `clc_ackdownloaddata`: a download block arrived (start, size).
    pub const ACKDOWNLOADDATA: i32 = 51;
}

