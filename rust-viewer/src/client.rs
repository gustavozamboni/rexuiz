//! The client side of a DarkPlacesRM connection once the server accepted
//! it: reading the server's messages (`CL_ParseServerMessage` in
//! `cl_parse.c`, with the `MSG_Read*` helpers of `common.c`), answering the
//! sign-on stages (`CL_SignonReply`) and sending the input packets
//! (`CL_SendMove`, `cl_input.c`).
//!
//! Messages are little-endian. Reading past the end gives -1 and marks
//! the read bad (`badread`), as the engine does; [`parse`] stops at a bad
//! read. Coordinates and angles depend on the protocol
//! (`MSG_ReadCoord`, `MSG_ReadAngle`): DarkPlaces 5 and later (Rexuiz
//! servers use DP7) send coordinates as floats and angles in 16 bits.
//!
//! Not ported yet: the entity frames (`svc_entities`), the client-side
//! QuakeC's entities (`svc_csqcentities`), downloads and the QuakeWorld
//! protocol. Rexuiz's own temporary entities (types 100 to 134) are read
//! by `csqc.rs`. [`parse`]
//! stops at such a message and says which: the rest of that message is
//! skipped, as nothing tells its length.

pub use rexuiz_assets::protocol::{Protocol, Reader, Writer, clc, svc};

/// `svc_serverinfo` (not QuakeWorld).
#[derive(Debug, Clone, PartialEq)]
pub struct ServerInfo {
    pub protocol: Protocol,
    /// `cl.maxclients`.
    pub max_clients: i32,
    /// `cl.gametype`.
    pub game_type: i32,
    /// The level's message (`cl.worldmessage`).
    pub level_name: String,
    /// `cl.model_name`, from index 1: the map's BSP first.
    pub models: Vec<String>,
    /// `cl.sound_name`, from index 1.
    pub sounds: Vec<String>,
}

/// An entity's state from `svc_spawnbaseline2` or `svc_spawnstatic2`
/// (`CL_ParseBaseline` with `large`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Baseline {
    pub model: u32,
    pub frame: u32,
    pub colormap: i32,
    pub skin: i32,
    pub origin: [f32; 3],
    pub angles: [f32; 3],
}

/// `svc_clientdata` for DP6 and DP7: the view entity's state the HUD and
/// the view need.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ClientData {
    /// `STAT_VIEWHEIGHT`, when sent.
    pub view_height: Option<i32>,
    pub ideal_pitch: i32,
    pub punch_angle: [f32; 3],
    pub punch_vector: [f32; 3],
    pub velocity: [f32; 3],
    /// `STAT_ITEMS`, when sent.
    pub items: Option<i32>,
    pub on_ground: bool,
    pub in_water: bool,
    /// `STAT_VIEWZOOM`, 255 for 1, when sent.
    pub view_zoom: Option<u32>,
}

/// A sound to start (`svc_sound`, `CL_ParseStartSoundPacket`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sound {
    pub entity: u32,
    pub channel: i32,
    /// Index into [`ServerInfo::sounds`] plus one.
    pub sound: u32,
    /// 0 to 255 (`DEFAULT_SOUND_PACKET_VOLUME` 255 when not sent).
    pub volume: i32,
    /// `DEFAULT_SOUND_PACKET_ATTENUATION` 1 when not sent.
    pub attenuation: f32,
    /// Playback speed, 1 when not sent.
    pub speed: f32,
    pub origin: [f32; 3],
}

/// `cl.stats`: `MAX_CL_STATS` 256 values, 0 until sent.
#[derive(Debug, Clone, PartialEq)]
pub struct Stats(pub [i32; 256]);

impl Default for Stats {
    fn default() -> Self {
        Self([0; 256])
    }
}

/// One player's scores, as `score_player_read` keeps them: each update
/// sends only the fields that changed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlayerScores {
    /// The player's slot (`sv_entnum`, sent plus one), when sent.
    pub slot: Option<usize>,
    /// The values by field, as sent.
    pub fields: std::collections::BTreeMap<usize, i32>,
}

impl PlayerScores {
    fn absorb(&mut self, e: &crate::csqc::Entity) {
        if let Some(crate::csqc::Value::Int(n)) = e.get("sv_entnum") {
            self.slot = usize::try_from(*n - 1).ok();
        }
        for (name, value) in &e.fields {
            let Some(i) = name.strip_prefix("scores[").and_then(|r| r.strip_suffix(']')).and_then(|i| i.parse().ok()) else { continue };
            if let crate::csqc::Value::Int(v) = value {
                self.fields.insert(i, *v);
            }
        }
    }

    /// The value of the field labelled `label`, 0 when not sent.
    pub fn get(&self, labels: &[String], label: &str) -> i32 {
        labels.iter().position(|l| l == label).and_then(|i| self.fields.get(&i)).copied().unwrap_or(0)
    }
}

/// The player score labels of `score_info_read`, by field.
fn score_labels(e: &crate::csqc::Entity) -> Vec<String> {
    (0..)
        .map_while(|i| match e.get(&format!("scores_label[{i}]"))? {
            crate::csqc::Value::Text(t) => Some(t.clone()),
            _ => Some(String::new()),
        })
        .collect()
}

/// The INIT entity's low-ammunition levels, reordered as shells, nails,
/// rockets and cells (the server sends shells, rockets, cells, bullets),
/// and its warning mode, when this update carries them.
fn ammo_levels(e: &crate::csqc::Entity) -> Option<([f32; 4], i32)> {
    let int = |name: &str| match e.get(name)? {
        crate::csqc::Value::Int(n) => Some(*n),
        _ => None,
    };
    let [shells, rockets, cells, bullets, warning] =
        ["weapon_ammo_shells_low", "weapon_ammo_rockets_low", "weapon_ammo_cells_low", "weapon_ammo_bullets_low", "weapon_ammo_warning"].map(int);
    Some(([shells? as f32, bullets? as f32, rockets? as f32, cells? as f32], warning?))
}

/// The weapons of the INIT entity (`weapon_info_read`), in its order.
fn weapon_list(e: &crate::csqc::Entity) -> Vec<(u32, String)> {
    (0..)
        .map_while(|i| {
            let id = match e.get(&format!("weapon[{i}].id"))? {
                // The list ends at weapon 0.
                crate::csqc::Value::Int(n) if *n > 0 => *n as u32,
                _ => return None,
            };
            let name = match e.get(&format!("weapon[{i}].netname")) {
                Some(crate::csqc::Value::Text(t)) => t.clone(),
                _ => String::new(),
            };
            Some((id, name))
        })
        .collect()
}

/// A player slot of the scoreboard (`scoreboard_t`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Score {
    pub name: String,
    pub frags: i32,
    /// Shirt × 16 + pants, the colormap's numbers (`_cl_color`).
    pub colors: u8,
    /// `qw_ping` in milliseconds, `qw_packetloss` and `qw_movementloss`
    /// in percent, from the last `pingplreport` (0 until one comes).
    pub ping: i32,
    pub packet_loss: i32,
    pub movement_loss: i32,
}

/// A `svc_temp_entity` (`CL_ParseTempEntity` for protocols other than
/// QuakeWorld), its fields in the order sent: `TE_*` number, then the
/// entity of a beam, the model of `TE_LIGHTNING4NEH`, the vectors and the
/// other numbers, raw (`TE_CUSTOMFLASH`'s radius byte is not yet turned
/// into units, and so on).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TempEntity {
    pub kind: i32,
    pub entity: Option<u32>,
    pub model: String,
    pub vectors: Vec<[f32; 3]>,
    pub numbers: Vec<f32>,
}

/// `CL_ParseTempEntity`; `None` for a type the engine does not know
/// ("bad type", a host error).
fn temp_entity(kind: i32, r: &mut Reader, p: Protocol) -> Option<TempEntity> {
    let mut t = TempEntity { kind, ..TempEntity::default() };
    // How many vectors, then which numbers: b byte, c char, s ushort,
    // o coordinate.
    let (vectors, numbers): (usize, &str) = match kind {
        // TE_SPIKE, SUPERSPIKE, GUNSHOT, EXPLOSION, TAREXPLOSION,
        // WIZSPIKE, KNIGHTSPIKE, LAVASPLASH, TELEPORT, the QUAD ones,
        // SMALLFLASH, PLASMABURN, TEI_BIGEXPLOSION.
        0 | 1 | 2 | 3 | 4 | 7 | 8 | 10 | 11 | 57 | 58 | 59 | 70 | 72 | 75 | 78 => (1, ""),
        // TE_LIGHTNING1-3, TE_BEAM: entity, start, end.
        5 | 6 | 9 | 13 => {
            t.entity = Some(r.ushort());
            (2, "")
        }
        // TE_LIGHTNING4NEH: model, entity, start, end.
        17 => {
            t.model = r.string();
            t.entity = Some(r.ushort());
            (2, "")
        }
        12 => (1, "bb"),      // TE_EXPLOSION2: start colour, colour count.
        16 => (1, "ooo"),     // TE_EXPLOSION3: red, green, blue.
        50 | 51 => (1, "cccb"), // TE_BLOOD, TE_SPARK: velocity, count.
        52 => (2, "os"),      // TE_BLOODSHOWER: speed, count.
        53 => (1, "bbb"),     // TE_EXPLOSIONRGB.
        54 => (3, "sbbo"),    // TE_PARTICLECUBE.
        55 | 56 => (3, "sb"), // TE_PARTICLERAIN, TE_PARTICLESNOW.
        73 => (1, "bbbbb"),   // TE_CUSTOMFLASH.
        74 => (2, "b"),       // TE_FLAMEJET.
        76 => (3, ""),        // TE_TEI_G3.
        77 | 79 => (2, "b"),  // TE_TEI_SMOKE, TE_TEI_PLASMAHIT.
        _ => return None,
    };
    for _ in 0..vectors {
        t.vectors.push(r.vector(p));
    }
    for n in numbers.chars() {
        t.numbers.push(match n {
            'b' => r.byte() as f32,
            'c' => r.char() as f32,
            's' => r.ushort() as f32,
            _ => r.coord(p),
        });
    }
    Some(t)
}

/// One decoded server message.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// `svc_nop`.
    Nop,
    /// `svc_downloaddata`: a block of the file being downloaded, at
    /// byte `start`.
    DownloadData(i32, Vec<u8>),
    /// `svc_disconnect`: the server dropped us.
    Disconnect,
    /// `svc_updatestat`, `svc_updatestatubyte`: a stat and its value.
    Stat(u8, i32),
    /// `svc_version`.
    Version(i32),
    /// `svc_setview`: the entity to see from.
    SetView(u32),
    Sound(Sound),
    /// `svc_time`: the server time of this frame.
    Time(f32),
    /// `svc_print`: console text.
    Print(String),
    /// `svc_stufftext`: console commands to run.
    StuffText(String),
    /// `svc_setangle`: the view angles to take.
    SetAngle([f32; 3]),
    ServerInfo(ServerInfo),
    /// `svc_lightstyle`: a style number and its brightness string.
    LightStyle(u8, String),
    /// `svc_updatename`, `svc_updatefrags`, `svc_updatecolors`: a player
    /// slot and its new value.
    UpdateName(u8, String),
    UpdateFrags(u8, i32),
    UpdateColors(u8, u8),
    ClientData(ClientData),
    /// `svc_stopsound`: entity × 8 + channel.
    StopSound(u32),
    /// `svc_particle`: origin, direction (1/16 units), count, colour.
    Particle([f32; 3], [f32; 3], i32, i32),
    /// `svc_damage`: armour and health taken, and from where.
    Damage(i32, i32, [f32; 3]),
    /// `svc_spawnstatic`, `svc_spawnstatic2`.
    SpawnStatic(Baseline),
    /// `svc_spawnbaseline`, `svc_spawnbaseline2`: entity and state.
    SpawnBaseline(u32, Baseline),
    /// `svc_setpause`.
    SetPause(bool),
    /// `svc_signonnum`: the next sign-on stage.
    SignonNum(i32),
    /// `svc_centerprint`.
    CenterPrint(String),
    /// `svc_spawnstaticsound`, `2`: origin, sound, volume, attenuation.
    StaticSound([f32; 3], u32, i32, i32),
    /// `svc_intermission`, `svc_finale` (with its text), `svc_cutscene`.
    Intermission(u8, String),
    /// `svc_cdtrack`: track and loop track.
    CdTrack(i32, i32),
    /// `svc_skybox`.
    SkyBox(String),
    /// `svc_precache`: a model (`false`) or sound (`true`) index and name.
    Precache(bool, u32, String),
    /// `svc_effect`, `svc_effect2`: origin, model, start frame, frame
    /// count, frame rate.
    Effect([f32; 3], u32, u32, i32, i32),
    /// `svc_pointparticles`, `1`: effect, origin, velocity, count.
    PointParticles(u32, [f32; 3], [f32; 3], i32),
    /// `svc_trailparticles`: entity, effect, start, end.
    TrailParticles(u32, u32, [f32; 3], [f32; 3]),
    /// `svc_showlmp`: slot, picture, x, y; `svc_hidelmp`: slot.
    ShowLmp(String, String, i32, i32),
    HideLmp(String),
    TempEntity(TempEntity),
    /// A temporary entity of Rexuiz's client QuakeC.
    CsqcTemp(crate::csqc::TempEvent),
    /// `svc_csqcentities`: the client QuakeC's entities that changed.
    CsqcEntities(Vec<crate::csqc::EntityMessage>),
    /// `svc_entities` (DP5 to DP7): the engine's entity frame; the states
    /// are in [`ParseState::entities`].
    Entities(crate::entframe::Frame),
    /// `svc_killedmonster`, `svc_foundsecret`, `svc_sellscreen`.
    Other(i32),
}

/// Why [`parse`] stopped before the end of a message.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stop {
    /// A message this port cannot read yet (or an unknown number, which
    /// the engine takes as "Illegible server message").
    Unported(i32),
    /// A message ran past the end.
    BadRead,
}

/// `CL_ParseServerMessage` for DarkPlaces protocols: the messages of one
/// packet in order, and why it stopped early if it did. `protocol` is the
/// one in use, `None` before `svc_serverinfo` (coordinates then read as
/// DP7's). A `svc_serverinfo` changes it for the rest of the packet.
/// What [`parse`] keeps between messages: the entity states that
/// updates change.
#[derive(Debug, Clone, Default)]
pub struct ParseState {
    /// The client QuakeC's entity state.
    pub csqc: crate::csqc::EntityState,
    /// The engine's entities (`cl.entities`).
    pub entities: crate::entframe::Entities,
    /// The client clock, kept in step with each `svc_time`, and each
    /// entity's smoothing between its updates.
    pub clock: crate::lerp::Clock,
    pub lerps: std::collections::HashMap<u32, crate::lerp::Lerp>,
    /// An entity frame came: the sign-on is over and the clock smooths
    /// (`cls.signon == SIGNONS`).
    pub signed_on: bool,
}

impl ParseState {
    /// Where entity `number` is drawn now: its smoothed origin and angles
    /// at the clock's time, or its state's when it has no smoothing.
    pub fn placed(&self, number: u32) -> Option<([f32; 3], [f32; 3])> {
        let e = self.entities.get(&number)?;
        Some(match self.lerps.get(&number) {
            Some(l) => l.at(self.clock.time),
            None => (e.origin, e.angles),
        })
    }
}

pub fn parse(data: &[u8], mut protocol: Option<Protocol>, state: &mut ParseState) -> (Vec<Message>, Option<Stop>) {
    let mut r = Reader::new(data);
    let mut out = Vec::new();
    while !r.done() {
        let p = protocol.unwrap_or(Protocol::Dp7);
        let cmd = r.byte();
        // A set high bit is a NetQuake fast entity update, which DP7
        // servers do not send.
        if cmd & 128 != 0 {
            return (out, Some(Stop::Unported(cmd)));
        }
        let m = match cmd {
            svc::NOP => Message::Nop,
            svc::TIME => {
                let t = r.float();
                // `CL_NetworkTimeReceived`, also before the frames read
                // after it in the message.
                state.clock.received(t as f64, state.signed_on);
                Message::Time(t)
            }
            svc::CLIENTDATA => Message::ClientData(client_data(&mut r, p)),
            svc::VERSION => Message::Version(r.long()),
            svc::DISCONNECT => Message::Disconnect,
            svc::PRINT => Message::Print(r.string()),
            svc::CENTERPRINT => Message::CenterPrint(r.string()),
            svc::STUFFTEXT => Message::StuffText(r.string()),
            svc::DOWNLOADDATA => {
                let start = r.long();
                let size = r.ushort() as usize;
                Message::DownloadData(start, r.bytes(size).to_vec())
            }
            svc::DAMAGE => {
                let armor = r.byte();
                let blood = r.byte();
                Message::Damage(armor, blood, r.vector(p))
            }
            svc::SERVERINFO => match server_info(&mut r) {
                Some(info) => {
                    protocol = Some(info.protocol);
                    // A new level restarts the client QuakeC and clears the
                    // entities (`CL_ClearState`).
                    *state = ParseState { csqc: crate::csqc::EntityState::new(info.max_clients), ..ParseState::default() };
                    Message::ServerInfo(info)
                }
                // "Server is unrecognized protocol number".
                None => return (out, Some(Stop::BadRead)),
            },
            svc::SETANGLE => Message::SetAngle([r.angle(p), r.angle(p), r.angle(p)]),
            svc::SETVIEW => Message::SetView(r.ushort()),
            svc::LIGHTSTYLE => {
                let i = r.byte();
                Message::LightStyle(i as u8, r.string())
            }
            svc::SOUND => Message::Sound(sound(&mut r, p, false)),
            svc::PRECACHE if p >= Protocol::Dp4 => {
                let i = r.ushort();
                let name = r.string();
                if i < 32768 { Message::Precache(false, i, name) } else { Message::Precache(true, i - 32768, name) }
            }
            // `svc_sound2` up to DP3.
            svc::PRECACHE => Message::Sound(sound(&mut r, p, true)),
            svc::STOPSOUND => Message::StopSound(r.ushort()),
            svc::UPDATENAME => {
                let i = r.byte();
                Message::UpdateName(i as u8, r.string())
            }
            svc::UPDATEFRAGS => {
                let i = r.byte();
                Message::UpdateFrags(i as u8, r.short())
            }
            svc::UPDATECOLORS => {
                let i = r.byte();
                Message::UpdateColors(i as u8, r.byte() as u8)
            }
            svc::PARTICLE => {
                let origin = r.vector(p);
                let dir = [r.char() as f32 / 16.0, r.char() as f32 / 16.0, r.char() as f32 / 16.0];
                let count = r.byte();
                // A count of 255 means 1024 (`CL_ParseParticleEffect`).
                Message::Particle(origin, dir, if count == 255 { 1024 } else { count }, r.byte())
            }
            svc::EFFECT => {
                let origin = r.vector(p);
                Message::Effect(origin, r.byte() as u32, r.byte() as u32, r.byte(), r.byte())
            }
            svc::EFFECT2 => {
                let origin = r.vector(p);
                Message::Effect(origin, r.ushort(), r.ushort(), r.byte(), r.byte())
            }
            svc::SPAWNBASELINE | svc::SPAWNBASELINE2 => {
                let entity = r.ushort();
                Message::SpawnBaseline(entity, baseline(&mut r, p, cmd == svc::SPAWNBASELINE2))
            }
            svc::SPAWNSTATIC | svc::SPAWNSTATIC2 => Message::SpawnStatic(baseline(&mut r, p, cmd == svc::SPAWNSTATIC2)),
            svc::SETPAUSE => Message::SetPause(r.byte() != 0),
            // `CL_ParseTempEntity` lets the client QuakeC read the types
            // it knows first (`CL_VM_Parse_TempEntity`).
            svc::TEMP_ENTITY => {
                let kind = r.byte();
                if (crate::csqc::FIRST..crate::csqc::LAST_PLUS_ONE).contains(&kind) {
                    match crate::csqc::read_temp(kind, &mut r, p, state.csqc.short_race) {
                        Some(e) => Message::CsqcTemp(e),
                        None => return (out, Some(Stop::BadRead)),
                    }
                } else {
                    match temp_entity(kind, &mut r, p) {
                        Some(t) => Message::TempEntity(t),
                        None => return (out, Some(Stop::BadRead)),
                    }
                }
            }
            // `CSQC_ReadEntities`; an entity the client QuakeC cannot read
            // is a host error there.
            svc::CSQCENTITIES => match crate::csqc::read_entities(&mut r, p, &mut state.csqc) {
                Some(list) => Message::CsqcEntities(list),
                None => return (out, Some(Stop::BadRead)),
            },
            // DP1 to DP4 send other entity frame formats, not ported.
            svc::ENTITIES if matches!(p, Protocol::Dp5 | Protocol::Dp6 | Protocol::Dp7) => {
                // The first frame ends the sign-on before it is read.
                state.signed_on = true;
                match crate::entframe::read_frame(&mut r, p, &mut state.entities, state.clock.mtime[0]) {
                    Some(f) => {
                        // `CL_MoveLerpEntityStates` for the active ones.
                        for (n, previous) in f.changed.iter().zip(&f.previous) {
                            let current = &state.entities[n];
                            if current.active {
                                state.lerps.entry(*n).or_default().update(previous, current, state.clock.mtime[1]);
                            }
                        }
                        Message::Entities(f)
                    }
                    None => return (out, Some(Stop::BadRead)),
                }
            }
            svc::SIGNONNUM => Message::SignonNum(r.byte()),
            svc::KILLEDMONSTER | svc::FOUNDSECRET | svc::SELLSCREEN => Message::Other(cmd),
            svc::UPDATESTAT => {
                let i = r.byte();
                Message::Stat(i as u8, r.long())
            }
            svc::UPDATESTATUBYTE => {
                let i = r.byte();
                Message::Stat(i as u8, r.byte())
            }
            svc::SPAWNSTATICSOUND | svc::SPAWNSTATICSOUND2 => {
                let origin = r.vector(p);
                let sound = if cmd == svc::SPAWNSTATICSOUND2 { r.ushort() } else { r.byte() as u32 };
                let volume = r.byte();
                Message::StaticSound(origin, sound, volume, r.byte())
            }
            svc::CDTRACK => {
                let track = r.byte();
                Message::CdTrack(track, r.byte())
            }
            svc::INTERMISSION => Message::Intermission(1, String::new()),
            svc::FINALE => Message::Intermission(2, r.string()),
            svc::CUTSCENE => Message::Intermission(3, r.string()),
            svc::SHOWLMP => {
                let slot = r.string();
                let picture = r.string();
                // `SHOWLMP_decodeshow`: bytes for Quake-like servers,
                // shorts otherwise.
                let (x, y) = if p.quake_like() { (r.byte(), r.byte()) } else { (r.short(), r.short()) };
                Message::ShowLmp(slot, picture, x, y)
            }
            svc::HIDELMP => Message::HideLmp(r.string()),
            svc::SKYBOX => Message::SkyBox(r.string()),
            svc::POINTPARTICLES => {
                let effect = r.ushort();
                let origin = r.vector(p);
                let velocity = r.vector(p);
                Message::PointParticles(effect, origin, velocity, r.ushort() as i32)
            }
            svc::POINTPARTICLES1 => {
                let effect = r.ushort();
                Message::PointParticles(effect, r.vector(p), [0.0; 3], 1)
            }
            svc::TRAILPARTICLES => {
                let entity = r.ushort();
                let effect = r.ushort();
                let start = r.vector(p);
                Message::TrailParticles(entity, effect, start, r.vector(p))
            }
            _ => return (out, Some(Stop::Unported(cmd))),
        };
        if r.bad {
            return (out, Some(Stop::BadRead));
        }
        out.push(m);
    }
    (out, None)
}

/// `CL_ParseServerInfo` for protocols other than QuakeWorld; `None` for an
/// unknown protocol.
fn server_info(r: &mut Reader) -> Option<ServerInfo> {
    let protocol = Protocol::from_number(r.long())?;
    let max_clients = r.byte();
    let game_type = r.byte();
    let level_name = r.string();
    let mut list = || {
        let mut names = Vec::new();
        loop {
            let s = r.string();
            if s.is_empty() || r.bad {
                return names;
            }
            names.push(s);
        }
    };
    let models = list();
    let sounds = list();
    Some(ServerInfo { protocol, max_clients, game_type, level_name, models, sounds })
}

/// `CL_ParseBaseline`.
fn baseline(r: &mut Reader, p: Protocol, large: bool) -> Baseline {
    let (model, frame) = if large { (r.ushort(), r.ushort()) } else { (r.byte() as u32, r.byte() as u32) };
    let colormap = r.byte();
    let skin = r.byte();
    let mut b = Baseline { model, frame, colormap, skin, ..Default::default() };
    for i in 0..3 {
        b.origin[i] = r.coord(p);
        b.angles[i] = r.angle(p);
    }
    b
}

/// `CL_ParseStartSoundPacket` for protocols other than QuakeWorld.
fn sound(r: &mut Reader, p: Protocol, large_sound: bool) -> Sound {
    const SND_VOLUME: i32 = 1;
    const SND_ATTENUATION: i32 = 2;
    const SND_LARGEENTITY: i32 = 8;
    const SND_LARGESOUND: i32 = 16;
    const SND_SPEEDUSHORT4000: i32 = 32;
    let mask = r.byte();
    let volume = if mask & SND_VOLUME != 0 { r.byte() } else { 255 };
    let attenuation = if mask & SND_ATTENUATION != 0 { r.byte() as f32 / 64.0 } else { 1.0 };
    let speed = if mask & SND_SPEEDUSHORT4000 != 0 { r.ushort() as f32 / 4000.0 } else { 1.0 };
    let (entity, channel) = if mask & SND_LARGEENTITY != 0 {
        let entity = r.ushort();
        (entity, r.char())
    } else {
        // Entity × 8 + channel (0 to 7) in one short.
        let both = r.ushort();
        (both >> 3, (both & 7) as i32)
    };
    let sound = if large_sound || mask & SND_LARGESOUND != 0 { r.ushort() } else { r.byte() as u32 };
    Sound { entity, channel, sound, volume, attenuation, speed, origin: r.vector(p) }
}

/// `CL_ParseClientdata` for DP6 and DP7 (the older protocols add the
/// Quake stats, which no Rexuiz server sends).
fn client_data(r: &mut Reader, p: Protocol) -> ClientData {
    const SU_VIEWHEIGHT: u32 = 1 << 0;
    const SU_IDEALPITCH: u32 = 1 << 1;
    const SU_PUNCH1: u32 = 1 << 2;
    const SU_VELOCITY1: u32 = 1 << 5;
    const SU_ITEMS: u32 = 1 << 9;
    const SU_ONGROUND: u32 = 1 << 10;
    const SU_INWATER: u32 = 1 << 11;
    const SU_EXTEND1: u32 = 1 << 15;
    const SU_PUNCHVEC1: u32 = 1 << 16;
    const SU_VIEWZOOM: u32 = 1 << 19;
    const SU_EXTEND2: u32 = 1 << 23;
    let mut bits = r.ushort();
    if bits & SU_EXTEND1 != 0 {
        bits |= (r.byte() as u32) << 16;
    }
    if bits & SU_EXTEND2 != 0 {
        bits |= (r.byte() as u32) << 24;
    }
    let mut d = ClientData::default();
    if bits & SU_VIEWHEIGHT != 0 {
        d.view_height = Some(r.char());
    }
    if bits & SU_IDEALPITCH != 0 {
        d.ideal_pitch = r.char();
    }
    for i in 0..3 {
        if bits & (SU_PUNCH1 << i) != 0 {
            d.punch_angle[i] = r.angle16();
        }
        if bits & (SU_PUNCHVEC1 << i) != 0 {
            d.punch_vector[i] = r.float();
        }
        if bits & (SU_VELOCITY1 << i) != 0 {
            d.velocity[i] = r.float();
        }
    }
    if bits & SU_ITEMS != 0 || p <= Protocol::Dp5 {
        d.items = Some(r.long());
    }
    d.on_ground = bits & SU_ONGROUND != 0;
    d.in_water = bits & SU_INWATER != 0;
    if bits & SU_VIEWZOOM != 0 {
        d.view_zoom = Some(r.ushort());
    }
    d
}

/// C's `atoi`.
fn atoi(s: &str) -> i32 {
    let s = s.trim_start();
    let (neg, digits) = match s.strip_prefix('-') {
        Some(d) => (true, d),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let n = digits.bytes().take_while(u8::is_ascii_digit).fold(0i64, |n, b| (n * 10 + (b - b'0') as i64).min(i32::MAX as i64));
    (if neg { -n } else { n }) as i32
}

/// The player settings `CL_SendPlayerInfo` sends at sign-on stage 1, with
/// the engine's defaults.
#[derive(Debug, Clone)]
pub struct PlayerInfo {
    /// `_cl_name`, "player".
    pub name: String,
    /// `_cl_color`: shirt × 16 + pants, 0.
    pub color: i32,
    /// `_cl_rate` 40000 and `_cl_rate_burstsize` 1024, bytes.
    pub rate: i32,
    pub rate_burstsize: i32,
    /// `_cl_playermodel`, `_cl_playerskin`: sent only when set.
    pub model: String,
    pub skin: String,
    /// More cvars to answer the server's `sendcvar` with (the game's
    /// settings: `cl_autoswitch`, `cl_weaponpriority`...).
    pub cvars: Vec<(String, String)>,
    /// `cl_netfps`: input packets a second (DarkPlaces' 72; kept within
    /// 1 to 1000 as `CL_SendMove` does).
    pub netfps: f32,
    /// `cl_port`: the local UDP port, 0 for any.
    pub port: u16,
    /// The HTTP downloads' limits.
    pub downloads: crate::dlc::Limits,
    /// `record NAME`: the demo file to record this join to, across its
    /// level changes.
    pub record: Option<std::path::PathBuf>,
    /// `cl_autodemo`: `cl_autodemo_nameformat`, a new demo for each level.
    pub autodemo: Option<String>,
    /// The system told in the `clientversion` ([`client_version`]);
    /// `None` with `cl_share_os 0`.
    pub os: Option<rexuiz_assets::os::Os>,
}

impl Default for PlayerInfo {
    fn default() -> Self {
        Self {
            name: "player".into(),
            color: 0,
            rate: 40000,
            rate_burstsize: 1024,
            model: String::new(),
            skin: String::new(),
            cvars: Vec::new(),
            netfps: 72.0,
            port: 0,
            downloads: crate::dlc::Limits::default(),
            record: None,
            autodemo: None,
            os: rexuiz_assets::os::Os::current(),
        }
    }
}

/// A file coming over the game connection (`cls.qw_download*`): its name,
/// the buffer of its announced size, and the end of the blocks so far.
#[derive(Debug, Default)]
pub struct UdpDownload {
    pub name: String,
    pub data: Vec<u8>,
    pub received: usize,
}

/// How a [`UdpDownload`] ended: whole (name, data), or not (name, why).
#[derive(Debug)]
pub enum DownloadEnd {
    Done(String, Vec<u8>),
    Failed(String, String),
}

/// One `curl --pak` request of a server (`Curl_SendRequirement`): a
/// package its map needs, named `name`, needed only when one of `files`
/// is missing, at `url` (`udp:/` for the game connection's own
/// download).
#[derive(Debug, Clone, PartialEq)]
pub struct PakRequest {
    pub name: String,
    pub files: Vec<String>,
    pub url: String,
    /// `--maxspeed=`: the server's download limit, KiB/s, 0 for none.
    pub max_speed: f64,
}

impl PakRequest {
    /// `curl`'s words: `Some(Ok(_))` for a package request (`--pak`, with
    /// `--as NAME`, `--for FILES...` and the URL last), `Some(Err(()))` for
    /// `--clear_autodownload`, `None` for the rest (`--finish_autodownload`,
    /// `--info`...). Without `--as`, the name is the URL's last part.
    pub fn parse(words: &[String]) -> Option<Result<Self, ()>> {
        if words.iter().any(|w| w == "--clear_autodownload") {
            return Some(Err(()));
        }
        if words.len() < 3 || !words.iter().any(|w| w == "--pak") {
            return None;
        }
        let url = words.last()?.clone();
        let mut name = None;
        let mut files = Vec::new();
        let mut max_speed = 0.0;
        let mut i = 1;
        while i < words.len() - 1 {
            match words[i].as_str() {
                "--as" if i + 1 < words.len() - 1 => {
                    name = Some(words[i + 1].clone());
                    i += 1;
                }
                w if w.starts_with("--maxspeed=") => max_speed = w["--maxspeed=".len()..].parse().unwrap_or(0.0),
                // `--for` takes every word up to the URL.
                "--for" => {
                    files.extend(words[i + 1..words.len() - 1].iter().cloned());
                    break;
                }
                _ => {}
            }
            i += 1;
        }
        let name = name.unwrap_or_else(|| url.rsplit('/').next().unwrap_or_default().to_string());
        Some(Ok(Self { name, files, url, max_speed }))
    }
}

/// Split console text into commands (`Cbuf_Execute`): a new line or a
/// `;` outside quotes ends one; then each into words (`Cmd_TokenizeString`):
/// spaces split them, quotes keep a word whole (without the quotes), and
/// `//` starts a comment.
pub fn commands(text: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    let end_word = |word: &mut Option<String>, words: &mut Vec<String>| {
        if let Some(w) = word.take() {
            words.push(w);
        }
    };
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                quoted = false;
                end_word(&mut word, &mut words);
            } else if c == '\n' {
                quoted = false;
                end_word(&mut word, &mut words);
                out.push(std::mem::take(&mut words));
            } else {
                word.get_or_insert_with(String::new).push(c);
            }
            continue;
        }
        match c {
            '"' => {
                end_word(&mut word, &mut words);
                quoted = true;
                word = Some(String::new());
            }
            '\n' | '\r' | ';' => {
                end_word(&mut word, &mut words);
                out.push(std::mem::take(&mut words));
            }
            // `Cbuf_Execute`: `//` after a space or at a line's start
            // begins a comment, to the end of the line; inside a word (an
            // `http://` address) it is part of it.
            '/' if chars.peek() == Some(&'/') && word.is_none() => {
                while chars.peek().is_some_and(|c| *c != '\n') {
                    chars.next();
                }
            }
            c if c.is_whitespace() => end_word(&mut word, &mut words),
            c => word.get_or_insert_with(String::new).push(c),
        }
    }
    end_word(&mut word, &mut words);
    out.push(words);
    out.retain(|w| !w.is_empty());
    out
}

/// What this client calls itself to the server (`cmd clientversion
/// NAME`, `client_version_cmd_client_handle`). The server logs it ("Game
/// client for PLAYER: NAME") and scores it in the `cv` field: the names
/// it knows are `newrexuiz` (R+), `rexuiz` (R), `nexuiz` (N+) and
/// `oldnexuiz` (N). Any other, this one included, counts as unknown (U),
/// and items lose their glow colour for it (`item_glow_customize`), as
/// they did before the client sent a name.
pub const CLIENT_NAME: &str = "rexuiz-rs";

/// The name sent: [`CLIENT_NAME`], the build number of `build`
/// ([`crate::update::BUILD`]) and the system `os`, as
/// `rexuiz-rs-b798-linux`; without a number for a build without one,
/// without a system with `cl_share_os 0`. One word, as the server's
/// command takes exactly one (`tokens == 2`): a number with spaces or
/// quotes is left out. Rexuiz's game takes any such name for an unknown
/// client (`CLIENT_VERSION_UNKNOWN`); a Rust server reads the system
/// ([`rexuiz_assets::os::Os::from_client_version`]).
pub fn client_version(build: Option<&str>, os: Option<rexuiz_assets::os::Os>) -> String {
    let mut name = match build.map(str::trim).filter(|b| !b.is_empty() && b.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-')) {
        Some(b) => format!("{CLIENT_NAME}-b{b}"),
        None => CLIENT_NAME.to_string(),
    };
    if let Some(os) = os {
        name.push('-');
        name.push_str(os.name());
    }
    name
}

/// The ignored server commands kept ([`Session::ignored`]).
const IGNORED_KEPT: usize = 64;

/// `SIGNONS`: the stage of a client in the game.
pub const SIGNONS: i32 = 4;

/// `LATESTFRAMENUMS`: how many entity frame numbers are kept to
/// acknowledge.
const LATESTFRAMENUMS: usize = 32;

/// The client's side of the game state it keeps for the sign-on.
#[derive(Debug, Default)]
pub struct Session {
    pub player: PlayerInfo,
    /// A file downloaded over the game connection (`udp:/`), and how it
    /// ended, for the caller to take.
    pub download: Option<UdpDownload>,
    pub download_end: Option<DownloadEnd>,
    /// `cls.dp_downloadack`: the blocks to acknowledge in the next input
    /// packet (start, size).
    download_acks: Vec<(i32, i32)>,
    pub info: Option<ServerInfo>,
    /// `cls.signon`: 0 to [`SIGNONS`].
    pub signon: i32,
    /// `cl.mtime[0]`: the last `svc_time`.
    pub server_time: f32,
    /// What to send reliably (`cls.netcon->message`), taken by the caller.
    pub reliable: Writer,
    /// Console text and commands from the server, in order.
    pub console: Vec<String>,
    /// The first unported message met, if any.
    pub unported: Option<i32>,
    /// The console variables the server may ask for or set, by name.
    /// Seeded with the engine's values of those it reads; one not here
    /// is answered as missing, as the engine does for an unknown cvar.
    pub cvars: std::collections::HashMap<String, String>,
    /// Commands from the server this port does not run, in order: the
    /// last [`IGNORED_KEPT`], for a report.
    pub ignored: Vec<String>,
    /// The entity states the readers keep.
    pub state: ParseState,
    /// `cl.cmd.sequence`: the channel's next unreliable sequence, which
    /// the caller sets before each receive and send.
    pub move_sequence: u32,
    /// `cls.servermovesequence`: the last input the server ran.
    pub server_move_sequence: u32,
    /// `cl.movecmd`: this frame's command first, then those sent, newest
    /// first ([`CL_MAX_USERCMDS`]; empty until the first command).
    pub movecmds: Vec<MoveCmd>,
    /// `cl.latestframenums` and `cl.latestsendnums`: the last entity frame
    /// numbers received, with the move sequence at their arrival, in a
    /// ring at `frames_position`.
    frames: [(i32, u32); LATESTFRAMENUMS],
    frames_position: usize,
    /// Why the last message's reading stopped early, if it did.
    pub stop: Option<Stop>,
    /// `cl.viewentity`: the entity the view follows (`svc_setview`; the
    /// player's own entity, slot + 1).
    pub view_entity: u32,
    /// `cl.realplayerentity`: your own entity (slot + 1), the first
    /// `svc_setview` of the game; 0 before it.
    pub own_entity: u32,
    /// The last `svc_clientdata`.
    pub client_data: Option<ClientData>,
    /// View angles the server set (`svc_setangle`, at a spawn or a
    /// teleport), degrees, until the caller takes them.
    pub set_angles: Option<[f32; 3]>,
    /// What a game needs to act on, in order, until it takes them: sounds,
    /// temporary entities, center prints and the like (see
    /// [`Session::receive`]).
    pub events: Vec<Message>,
    /// `cl.stats`, by number (see [`crate::nethud`]).
    pub stats: Stats,
    /// The server's weapons (`weapon_info_read`): number and short name.
    pub weapon_list: Vec<(u32, String)>,
    /// The server's low-ammunition levels (`g_weapon_ammo_*_low`), as
    /// shells, nails, rockets and cells, and its warning mode
    /// (`g_weapon_ammo_warning`: 0 none, 1 big, 2 centred message);
    /// `None` from a server older than Rexuiz 2026-12.
    pub ammo_levels: Option<([f32; 4], i32)>,
    /// The players' armour by entity, from a Rust server's `rs_armor`
    /// (`sv_armor_glow`): the players this client may see glow by it.
    pub armor_glow: std::collections::HashMap<u32, f32>,
    /// The players with megahealth by entity, from a Rust server's
    /// `rs_mega` (more health than they spawn with), seen by the same
    /// rule as `armor_glow`; the whole list each time.
    pub mega: std::collections::HashSet<u32>,
    /// How the server wants those shown, and the powerups' auras: its
    /// `rs_marks`. `Off` until it tells, so for good on any other server.
    /// Kept through a level change.
    pub marks: crate::marks::Style,
    /// The entities to draw a flag on ([`crate::flags`]), each with its
    /// player's own (slot + 1), from the server's `rs_flags`; the whole
    /// list each time, none if it wants no flags or never tells.
    pub flag_bearers: std::collections::HashMap<u32, u32>,
    /// The Rust server's `rs_os`: the players' systems, by entity (slot
    /// + 1), for the scoreboard; the whole list each time.
    pub player_os: std::collections::HashMap<u32, rexuiz_assets::os::Os>,
    /// The Rust server's `rs_build`: the build numbers of the players'
    /// Rust viewers, by entity, for the scoreboard's `cv` column.
    pub player_build: std::collections::HashMap<u32, u32>,
    /// `main_init_read`'s flags byte, once sent: 16 says the secondary
    /// fire is not a client choice (`input_button_attack2_allowed` is
    /// false: the Nex's secondary does not zoom).
    pub init_flags: Option<i32>,
    /// `main_init_read`'s `team_teams` (how many teams, 0 without) and
    /// `_teams_available` (a bit per team the player may join: red 1,
    /// blue 2, yellow 4, pink 8), once sent.
    pub teams: Option<(i32, i32)>,
    /// The server's DLC packages by name (`dlc_read`), once it sent them:
    /// each is `zzz-rexdlc_<name>.pk3`, holding `rexdlc_<name>.serverpackage`.
    pub dlc: Option<Vec<String>>,
    /// Where they can be downloaded (`sv_dlc_repository`), in order.
    pub dlc_repos: Vec<String>,
    /// Text the server printed (`svc_print`), until the game takes it
    /// for the chat and notify lines ([`crate::chat`]).
    pub prints: Vec<String>,
    /// The packages the server asked to download (`curl --pak`), since
    /// its last `curl --clear_autodownload`.
    pub paks: Vec<PakRequest>,
    /// The music asked for (`svc_cdtrack`, stuffed `cd` commands), until
    /// the game plays it ([`crate::music`]).
    pub music: Vec<crate::music::Cd>,
    /// The server's game menu items (`game_menu_read`): title and the
    /// commands its button runs ("Radio", `cl_cmd showradio;`).
    pub game_menu: Vec<(String, String)>,
    /// `sv_ip2country_subpath`: the folder of the flag pictures under
    /// `gfx/flagicons`, empty for that folder itself.
    pub flag_subpath: String,
    /// How many `svc_serverinfo` came: one more at each level the server
    /// starts (a map change), whose map then replaces the last.
    pub levels: u32,
    /// The static entities (`svc_spawnstatic`, `CL_ParseStatic`): models
    /// placed once, drawn until the next map.
    pub statics: Vec<Baseline>,
    /// The projectiles in flight ([`crate::netproj`]).
    pub projectiles: crate::netproj::Projectiles,
    /// The zapper's beams and shields ([`crate::netzapper`]).
    pub zappers: crate::netzapper::Zappers,
    /// The waypoint sprites ([`crate::markers`]).
    pub markers: crate::markers::Markers,
    /// The team radar's players, links and pings ([`crate::radar`]).
    pub radar: crate::radar::Radar,
    /// The score labels of `score_info_read`, by field (empty: unused).
    pub score_labels: Vec<String>,
    /// The players' scores (`score_player_read`), by slot (`sv_entnum`),
    /// as the game's `player_slots` keep them: every score entity of a
    /// slot updates the same row, so a player shows once even when the
    /// server sends two (DarkPlaces may move a score entity to a new
    /// number before removing the old one).
    pub player_scores: std::collections::BTreeMap<u32, PlayerScores>,
    /// The slot each score entity updates, by entity number.
    pub score_entities: std::collections::BTreeMap<u32, usize>,
    /// The map vote at the match's end, and its entity's number
    /// ([`crate::mapvote`]).
    pub map_vote: Option<(u32, crate::mapvote::MapVote)>,
    /// The players' slots (`cl.scores`), `max_clients` of them.
    pub scores: Vec<Score>,
    /// What the server's physics entity told, for prediction.
    pub physics: crate::predict::NetPhysics,
    /// How many client QuakeC entity updates came, by type name.
    pub csqc_updates: std::collections::BTreeMap<&'static str, usize>,
}

impl Session {
    pub fn new(player: PlayerInfo) -> Self {
        let mut cvars = std::collections::HashMap::new();
        for (name, value) in [
            ("_cl_name", player.name.clone()),
            ("_cl_color", player.color.to_string()),
            ("_cl_rate", player.rate.to_string()),
            ("_cl_rate_burstsize", player.rate_burstsize.to_string()),
            ("_cl_playermodel", player.model.clone()),
            ("_cl_playerskin", player.skin.clone()),
            ("cl_netfps", player.netfps.to_string()),
            // `CL_Input`'s speeds (`cl_input.c`); Rexuiz servers set them.
            ("cl_forwardspeed", "400".to_string()),
            ("cl_backspeed", "400".to_string()),
            ("cl_sidespeed", "350".to_string()),
            ("cl_upspeed", "400".to_string()),
            ("cl_movespeedkey", "2.0".to_string()),
        ] {
            cvars.insert(name.to_string(), value);
        }
        for (name, value) in &player.cvars {
            cvars.insert(name.clone(), value.clone());
        }
        Self { player, cvars, ..Self::default() }
    }

    /// Run console text the server stuffed (`svc_stufftext`), as far as
    /// the connection needs: `sendcvar` answers with `sentcvar NAME
    /// "VALUE"` (or `sentcvar NAME` for a missing one, `Host_SendCvar_f`),
    /// `set` and `seta` store a value, and `rate` stores `_cl_rate`, at
    /// least `NET_MINRATE` 1000, and tells the server (`CL_SetInfo`).
    /// Others are kept in [`Session::ignored`].
    pub fn stuff(&mut self, text: &str) {
        for words in commands(text) {
            match words[0].as_str() {
                "sendcvar" if words.len() == 2 => {
                    let reply = match self.cvars.get(&words[1]) {
                        Some(v) => format!("sentcvar {} \"{}\"", words[1], v),
                        None => format!("sentcvar {}", words[1]),
                    };
                    self.command(&reply);
                }
                // `CL_DownloadBegin_f`: the server sends the file now.
                "cl_downloadbegin" if words.len() >= 3 => {
                    let size = atoi(&words[1]);
                    let name = words[2].clone();
                    if !(0..=1 << 30).contains(&size) || rexuiz_assets::vfs::nasty_path(&name) {
                        self.download = None;
                        self.download_end = Some(DownloadEnd::Failed(name, "bogus information".into()));
                    } else if words.get(3).is_some_and(|w| w == "deflate") {
                        // Asked for plainly: compressed data is not read.
                        self.download = None;
                        self.download_end = Some(DownloadEnd::Failed(name, "compressed".into()));
                        self.command("stopdownload");
                    } else {
                        self.download = Some(UdpDownload { name, data: vec![0; size as usize], received: 0 });
                        self.command("sv_startdownload");
                    }
                }
                // `CL_DownloadFinished_f`: whole when its size and CRC match.
                "cl_downloadfinished" if words.len() >= 3 => {
                    if let Some(d) = self.download.take() {
                        let crc = i32::from(rexuiz_assets::text::crc16(&d.data, false));
                        self.download_end = Some(if d.data.len() as i32 == atoi(&words[1]) && crc == atoi(&words[2]) && d.received == d.data.len() {
                            DownloadEnd::Done(d.name, d.data)
                        } else {
                            DownloadEnd::Failed(d.name, "corrupt".into())
                        });
                    }
                }
                // `CL_StopDownload_f`: the server refused or gave up.
                "stopdownload" => {
                    let name = self.download.take().map(|d| d.name).unwrap_or_default();
                    self.download_end = Some(DownloadEnd::Failed(name, "stopped by the server".into()));
                }
                // The Rust server's armour glow: `ENTITY:ARMOR` pairs, the
                // whole list each time.
                "rs_armor" => {
                    self.armor_glow = words[1..]
                        .iter()
                        .filter_map(|w| {
                            let (e, a) = w.split_once(':')?;
                            Some((e.parse().ok()?, a.parse::<f32>().ok().filter(|a| a.is_finite() && *a > 0.0)?))
                        })
                        .collect();
                }
                "rs_mega" => self.mega = words[1..].iter().filter_map(|w| w.parse().ok()).collect(),
                "rs_marks" => self.marks = words.get(1).and_then(|w| w.parse().ok()).and_then(crate::marks::Style::from_number).unwrap_or_default(),
                "rs_flags" => {
                    self.flag_bearers = words[1..]
                        .iter()
                        .filter_map(|w| {
                            let (e, player) = w.split_once(':')?;
                            Some((e.parse().ok()?, player.parse().ok()?))
                        })
                        .collect();
                }
                "rs_os" => {
                    self.player_os = words[1..]
                        .iter()
                        .filter_map(|w| {
                            let (e, os) = w.split_once(':')?;
                            Some((e.parse().ok()?, rexuiz_assets::os::Os::from_name(os)?))
                        })
                        .collect();
                }
                "rs_build" => {
                    self.player_build = words[1..]
                        .iter()
                        .filter_map(|w| {
                            let (e, build) = w.split_once(':')?;
                            Some((e.parse().ok()?, build.parse().ok()?))
                        })
                        .collect();
                }
                "set" | "seta" if words.len() >= 3 => {
                    self.cvars.insert(words[1].clone(), words[2].clone());
                }
                // `Host_PingPLReport_f`, the answer to `pings`: a ping and
                // `loss,movementloss` for each slot. The engine reads as
                // many pairs as the command has words, the name counted.
                // `Host_Reconnect_f`, sent before the server changes
                // level: wait for the sign-on again (ignored before one).
                "reconnect" if words.len() == 1 => {
                    if self.signon != 0 {
                        self.signon = 0;
                    }
                    self.armor_glow.clear();
                    self.mega.clear();
                    self.flag_bearers.clear();
                    self.player_os.clear();
                    self.player_build.clear();
                }
                "pingplreport" => {
                    let arg = |i: usize| words.get(i).map_or("", String::as_str);
                    for i in 0..words.len().min(self.scores.len()) {
                        let (loss, movement) = arg(2 + i * 2).split_once(',').unwrap_or((arg(2 + i * 2), ""));
                        let slot = &mut self.scores[i];
                        slot.ping = atoi(arg(1 + i * 2));
                        slot.packet_loss = atoi(loss);
                        slot.movement_loss = if arg(2 + i * 2).contains(',') { atoi(movement) } else { 0 };
                    }
                }
                "rate" if words.len() == 2 => {
                    let rate = atoi(&words[1]).max(1000);
                    self.cvars.insert("_cl_rate".into(), rate.to_string());
                    self.command(&format!("rate \"{rate}\""));
                }
                // `Cvar_Command`: a cvar's name, then its new value. Only
                // the cvars this port reads are known.
                name if words.len() >= 2 && self.cvars.contains_key(name) => {
                    self.cvars.insert(words[0].clone(), words[1].clone());
                }
                // `CD_f`: the music (intermission, `netmusic` radio).
                "cd" => match crate::music::Cd::parse(&words) {
                    Some(cd) => self.music.push(cd),
                    None => self.ignored.push(words.join(" ")),
                },
                // `Curl_Curl_f`: the packages the server's map needs.
                "curl" => match PakRequest::parse(&words) {
                    Some(Ok(request)) => self.paks.push(request),
                    Some(Err(())) => self.paks.clear(),
                    None => self.ignored.push(words.join(" ")),
                },
                _ => self.ignored.push(words.join(" ")),
            }
            // A server may repeat a command forever (a Rust server's
            // lists, for an older viewer): only the last ones are kept.
            if self.ignored.len() > IGNORED_KEPT {
                self.ignored.drain(..self.ignored.len() - IGNORED_KEPT);
            }
        }
    }

    /// A cvar's value as a number (`atof`), 0 when unset.
    pub fn cvar_value(&self, name: &str) -> f32 {
        self.cvar(name).and_then(|v| v.trim().parse().ok()).unwrap_or(0.0)
    }

    /// `CL_Input`: the move speeds of held movement keys, from
    /// `cl_forwardspeed`, `cl_backspeed`, `cl_sidespeed` and `cl_upspeed`,
    /// times `cl_movespeedkey` while `+speed` is held. Returns forward,
    /// side and up moves in units a second. A key counts fully as long as
    /// it is held; the engine counts it half on the frame it goes down
    /// (`CL_KeyState`).
    pub fn moves(&self, keys: &MoveKeys) -> [f32; 3] {
        let held = |b: bool| f32::from(u8::from(b));
        let mut forward = self.cvar_value("cl_forwardspeed") * held(keys.forward) - self.cvar_value("cl_backspeed") * held(keys.back);
        let mut side = self.cvar_value("cl_sidespeed") * (held(keys.right) - held(keys.left));
        let mut up = self.cvar_value("cl_upspeed") * (held(keys.up) - held(keys.down));
        if keys.speed {
            let k = self.cvar_value("cl_movespeedkey");
            forward *= k;
            side *= k;
            up *= k;
        }
        [forward + keys.touch[0], side + keys.touch[1], up]
    }

    /// The value of a cvar, if set.
    pub fn cvar(&self, name: &str) -> Option<&str> {
        self.cvars.get(name).map(String::as_str)
    }

    /// `Cmd_ForwardStringToServer`: a `clc_stringcmd`.
    pub fn command(&mut self, text: &str) {
        self.reliable.byte(clc::STRINGCMD);
        self.reliable.string(text);
    }
    /// `score_player_read`: score entity `number`'s update goes to the
    /// row of the slot it names (or named before, when this update leaves
    /// it out). Fields it leaves out keep their values.
    fn absorb_scores(&mut self, number: u32, entity: &crate::csqc::Entity) {
        let sent = match entity.get("sv_entnum") {
            Some(crate::csqc::Value::Int(n)) => usize::try_from(*n - 1).ok(),
            _ => None,
        };
        let Some(slot) = sent.or_else(|| self.score_entities.get(&number).copied()) else { return };
        // An entity moved to another slot leaves its old one.
        if self.score_entities.get(&number).is_some_and(|&old| old != slot) {
            self.remove_score_entity(number);
        }
        self.score_entities.insert(number, slot);
        let row = self.player_scores.entry(slot as u32).or_default();
        row.absorb(entity);
        row.slot = Some(slot);
    }

    /// `score_player_remove`: the slot's scores go with its last score
    /// entity.
    fn remove_score_entity(&mut self, number: u32) {
        let Some(slot) = self.score_entities.remove(&number) else { return };
        if !self.score_entities.values().any(|&s| s == slot) {
            self.player_scores.remove(&(slot as u32));
        }
    }


    /// `CL_SignonReply` for a new `signon` stage. Stage 1 sends the player
    /// settings, then `prespawn` (the engine first runs
    /// `cl_begindownloads`, which fetches missing files and sends
    /// `prespawn` when done; here the files are expected to be there).
    fn signon_reply(&mut self) {
        match self.signon {
            1 => {
                let p = self.player.clone();
                self.command(&format!("name \"{}\"", p.name));
                self.command(&format!("color {} {}", p.color >> 4, p.color & 15));
                self.command(&format!("rate {}", p.rate));
                self.command(&format!("rate_burstsize {}", p.rate_burstsize));
                if !p.model.is_empty() {
                    self.command(&format!("playermodel {}", p.model));
                }
                if !p.skin.is_empty() {
                    self.command(&format!("playerskin {}", p.skin));
                }
                self.command("prespawn");
            }
            2 => self.command("spawn"),
            // Rexuiz's client game sends its name when it starts
            // (`CSQC_Init`); the server keeps it until the player's scores
            // exist (`client_version_set_delayed`).
            3 => {
                self.command(&format!("clientversion {}", client_version(crate::update::BUILD, self.player.os)));
                self.command("begin");
            }
            _ => {}
        }
    }

    /// Read one message from the server and act on what the sign-on
    /// needs. Returns the decoded messages.
    pub fn receive(&mut self, data: &[u8]) -> Vec<Message> {
        let protocol = self.info.as_ref().map(|i| i.protocol);
        let (messages, stop) = parse(data, protocol, &mut self.state);
        self.stop = stop;
        for m in &messages {
            match m {
                Message::ServerInfo(info) => {
                    self.info = Some(info.clone());
                    self.physics = crate::predict::NetPhysics::default();
                    self.scores = vec![Score::default(); info.max_clients.max(0) as usize];
                    self.statics.clear();
                    // The client QuakeC's entities go with the level.
                    self.markers = crate::markers::Markers::default();
                    self.map_vote = None;
                    self.radar = crate::radar::Radar::default();
                    self.own_entity = 0;
                    self.signon = 0;
                    // The list is a CSQC entity, sent again at each level.
                    self.dlc = None;
                    self.levels += 1;
                }
                Message::SignonNum(i) => {
                    // "Received signon %i when at %i" is a host error in
                    // the engine; here the stage is taken anyway, except
                    // that 1 may repeat on a reconnect.
                    self.signon = *i;
                    self.signon_reply();
                }
                // `map_vote_picture_read`: a vote's picture, asked of the
                // server.
                Message::CsqcTemp(crate::csqc::TempEvent::MapVotePicture(slot, _, jpeg)) => {
                    if let (Some((_, vote)), Ok(slot)) = (&mut self.map_vote, usize::try_from(*slot)) {
                        vote.jpegs.insert(slot, jpeg.clone());
                    }
                }
                Message::Sound(_)
                | Message::StopSound(_)
                | Message::StaticSound(..)
                | Message::TempEntity(_)
                | Message::CsqcTemp(_)
                | Message::PointParticles(..)
                | Message::TrailParticles(..)
                | Message::CenterPrint(_) => self.events.push(m.clone()),
                Message::Time(t) => self.server_time = *t,
                Message::Stat(i, value) => self.stats.0[*i as usize] = *value,
                Message::SpawnStatic(b) => self.statics.push(*b),
                Message::UpdateName(slot, name) => {
                    if let Some(p) = self.scores.get_mut(*slot as usize) {
                        p.name = name.clone();
                    }
                }
                Message::UpdateFrags(slot, frags) => {
                    if let Some(p) = self.scores.get_mut(*slot as usize) {
                        p.frags = *frags;
                    }
                }
                Message::UpdateColors(slot, colors) => {
                    if let Some(p) = self.scores.get_mut(*slot as usize) {
                        p.colors = *colors;
                    }
                }
                Message::SetView(e) => {
                    self.view_entity = *e;
                    if self.own_entity == 0 {
                        self.own_entity = *e;
                    }
                }
                Message::SetAngle(a) => self.set_angles = Some(*a),
                Message::ClientData(d) => self.client_data = Some(*d),
                Message::Entities(frame) => {
                    // The first frame is the last sign-on stage.
                    if self.signon == SIGNONS - 1 {
                        self.signon = SIGNONS;
                        self.signon_reply();
                    }
                    // `CL_NewFrameReceived`.
                    self.frames[self.frames_position] = (frame.number, self.move_sequence);
                    self.frames_position = (self.frames_position + 1) % LATESTFRAMENUMS;
                    if let Some(m) = frame.move_sequence {
                        self.server_move_sequence = m;
                    }
                }
                Message::CsqcEntities(list) => {
                    for m in list {
                        if let crate::csqc::EntityMessage::Remove(number) = m {
                            self.remove_score_entity(*number);
                            if self.map_vote.as_ref().is_some_and(|(n, _)| n == number) {
                                self.map_vote = None;
                            }
                            if self.physics.vehicle == Some(*number) {
                                self.physics.vehicle = None;
                            }
                            self.projectiles.remove(*number);
                            self.zappers.remove(*number);
                            self.markers.remove(*number);
                            self.radar.remove(*number);
                        }
                        if let crate::csqc::EntityMessage::Update { number, new, entity } = m {
                            self.physics.absorb(entity, self.state.clock.time);
                            if crate::predict::VEHICLE_KINDS.contains(&entity.kind) {
                                self.physics.vehicle = Some(*number);
                            }
                            match entity.kind_name() {
                                "INIT" => {
                                    self.weapon_list = weapon_list(entity);
                                    if let Some(levels) = ammo_levels(entity) {
                                        self.ammo_levels = Some(levels);
                                    }
                                    let int = |name: &str| match entity.get(name) {
                                        Some(crate::csqc::Value::Int(n)) => Some(*n),
                                        _ => None,
                                    };
                                    if let Some(flags) = int("flags") {
                                        self.init_flags = Some(flags);
                                    }
                                    if let Some(crate::csqc::Value::Text(t)) = entity.get("sv_ip2country_subpath") {
                                        self.flag_subpath = t.clone();
                                    }
                                    if let (Some(teams), Some(available)) = (int("team_teams"), int("_teams_available")) {
                                        self.teams = Some((teams, available));
                                    }
                                    // The game menu items, when this update
                                    // carries them (the list ends at an
                                    // empty title).
                                    let text = |name: String| match entity.get(&name) {
                                        Some(crate::csqc::Value::Text(t)) => Some(t.clone()),
                                        _ => None,
                                    };
                                    if text("game_menu_items[0]".into()).is_some() {
                                        self.game_menu = (0..16)
                                            .map_while(|i| {
                                                let title = text(format!("game_menu_items[{i}]")).filter(|t| !t.is_empty())?;
                                                Some((title, text(format!("game_menu_commands[{i}]"))?))
                                            })
                                            .collect();
                                    }
                                }
                                "SCORES_INFO" => self.score_labels = score_labels(entity),
                                "DLC_LIST" => {
                                    let words = |name: &str| match entity.get(name) {
                                        Some(crate::csqc::Value::Text(t)) => Some(t.split_whitespace().map(String::from).collect()),
                                        _ => None,
                                    };
                                    if let Some(repos) = words("dlc_repos") {
                                        self.dlc_repos = repos;
                                    }
                                    if let Some(list) = words("dlc_list") {
                                        self.dlc = Some(list);
                                    }
                                }
                                "PROJECTILE" => self.projectiles.absorb(*number, *new, entity, self.state.clock.time, &self.stats.0),
                                "ZAPPER" | "ZAPPER_SHIELD" => self.zappers.absorb(*number, *new, entity, self.state.clock.time, &self.stats.0),
                                "WAYPOINT" => {
                                    let time = self.state.clock.mtime[0] as f32;
                                    self.markers.absorb(*number, *new, entity, time);
                                    // Bit 0x80 of the radar icon pings it.
                                    if let (Some(crate::csqc::Value::Int(f)), Some(m)) = (entity.get("radar_icon"), self.markers.0.get(number)) {
                                        if f & 0x80 != 0 {
                                            self.radar.ping(m.origin, time);
                                        }
                                    }
                                }
                                "ENTCS" => self.radar.absorb_player(*number, *new, entity),
                                "RADARLINK" => self.radar.absorb_link(*number, *new, entity),
                                "SCORES" => self.absorb_scores(*number, entity),
                                "MAPVOTE" => {
                                    let (_, vote) = self.map_vote.get_or_insert_with(|| (*number, crate::mapvote::MapVote::default()));
                                    vote.absorb(entity);
                                    self.map_vote.as_mut().expect("set above").0 = *number;
                                }
                                _ => {}
                            }
                            *self.csqc_updates.entry(entity.kind_name()).or_default() += 1;
                        }
                    }
                }
                // `CL_ParseServerMessage`: the track loops
                // (`CDAudio_Play(cl.cdtrack, true)`).
                Message::CdTrack(track, _) => {
                    self.music.push(crate::music::Cd::Play { name: (track & 255).to_string(), looping: true, start: 0.0 });
                }
                Message::Print(s) => {
                    self.console.push(s.clone());
                    self.prints.push(s.clone());
                }
                Message::StuffText(s) => {
                    self.console.push(s.clone());
                    self.stuff(s);
                }
                // `CL_ParseDownload`: every block is acknowledged; one
                // past the announced size is dropped (the engine stops
                // with an error).
                Message::DownloadData(start, data) => {
                    self.download_acks.push((*start, data.len() as i32));
                    if let Some(d) = self.download.as_mut() {
                        let start = usize::try_from(*start).unwrap_or(usize::MAX);
                        if start.checked_add(data.len()).is_some_and(|end| end <= d.data.len()) {
                            d.data[start..start + data.len()].copy_from_slice(data);
                            d.received = start + data.len();
                        }
                    }
                }
                _ => {}
            }
        }
        if let Some(Stop::Unported(cmd)) = stop {
            // The first entity frame is the last sign-on stage.
            if cmd == svc::ENTITIES && self.signon == SIGNONS - 1 {
                self.signon = SIGNONS;
            }
            self.unported.get_or_insert(cmd);
        }
        messages
    }

    /// `CL_SendMove`'s first half, every frame: the input of this frame
    /// becomes `cl.movecmd[0]`, stamped with the client clock `time`, the
    /// sequence the channel will give it and the milliseconds since the
    /// last command sent (`msec`, 0 to 255, 100 past 250). It is marked
    /// predicted, as Rexuiz forces `cl_movement 1`. The first two
    /// sequences carry no input.
    /// Returns whether the move carries `impulse`: not when its time has
    /// not advanced a millisecond since the last move's, which a
    /// predicting server drops as a repeat (`moveframetime < 0.0005`),
    /// impulse and all; the caller keeps it for a later move.
    pub fn build_move(&mut self, time: f64, angles: [f32; 3], moves: [f32; 3], buttons: u32, impulse: u8) -> bool {
        if self.movecmds.len() < CL_MAX_USERCMDS {
            self.movecmds.resize(CL_MAX_USERCMDS, MoveCmd::default());
        }
        let delta = (time * 1000.0).floor() - (self.movecmds[1].time * 1000.0).floor();
        let mut msec = delta.clamp(0.0, 255.0) as u8;
        if msec > 250 {
            msec = 100;
        }
        let mut cmd = MoveCmd {
            sequence: self.move_sequence,
            time,
            msec,
            frametime: f32::from(msec) / 1000.0,
            angles,
            moves,
            buttons,
            impulse,
            predicted: true,
        };
        if cmd.sequence <= 2 {
            cmd.moves = [0.0; 3];
            cmd.buttons = 0;
            cmd.impulse = 0;
        }
        let carried = time - self.movecmds[1].time >= 0.001;
        if !carried {
            cmd.impulse = 0;
        }
        self.movecmds[0] = cmd;
        carried
    }

    /// The input packet of `CL_SendMove` for DP7: the last commands, oldest
    /// first (two when predicted, `cl_netrepeatinput 1`, so one lost
    /// packet costs nothing; one otherwise), leaving out those the server
    /// already ran; then a `clc_ackframe` for each entity frame received
    /// since the last two packets.
    pub fn input_packet(&self) -> Vec<u8> {
        let mut w = Writer::default();
        let latest = self.movecmds.first().copied().unwrap_or_default();
        let count = if latest.predicted { 2 } else { 1 };
        for i in (0..count).rev() {
            let cmd = self.movecmds.get(i).copied().unwrap_or_default();
            if cmd.sequence != 0 && cmd.sequence < self.server_move_sequence {
                continue;
            }
            w.byte(clc::MOVE);
            w.long(if cmd.predicted { cmd.sequence as i32 } else { 0 });
            w.float(cmd.time as f32);
            for a in cmd.angles {
                w.angle16(a);
            }
            for m in cmd.moves {
                w.coord16(m);
            }
            w.long(cmd.buttons as i32);
            w.byte(cmd.impulse as i32);
            w.short(0); // cursor_screen
            w.short(0);
            for _ in 0..6 {
                w.float(0.0); // cursor_start, cursor_impact
            }
            w.short(0); // cursor_entitynumber
        }
        // `bound(1, cl_netrepeatinput + 1, 3)` packets back, from 1.
        const DELTA: u32 = 2;
        let oldest = if self.move_sequence > DELTA { self.move_sequence - DELTA } else { 1 };
        for i in 0..LATESTFRAMENUMS {
            let (frame, sent) = self.frames[(self.frames_position + i) % LATESTFRAMENUMS];
            if sent >= oldest {
                w.byte(clc::ACKFRAME);
                w.long(frame);
            }
        }
        for &(start, size) in &self.download_acks {
            w.byte(clc::ACKDOWNLOADDATA);
            w.long(start);
            w.short(size);
        }
        w.0
    }

    /// After an input packet went: the commands move down one slot, for
    /// the next frame's command (`cl.movecmd[i] = cl.movecmd[i-1]`).
    pub fn sent_move(&mut self) {
        self.download_acks.clear();
        if self.movecmds.is_empty() {
            return;
        }
        self.movecmds.rotate_right(1);
        self.movecmds[0] = MoveCmd { msec: 0, frametime: 0.0, ..self.movecmds[1] };
    }

    /// `getinputstate`: the command of `sequence`, if still kept. The
    /// oldest match wins, as in the engine's loop: just after a send, slot
    /// 0 holds an empty copy of the command sent until the next is built.
    pub fn move_command(&self, sequence: u32) -> Option<&MoveCmd> {
        self.movecmds.iter().rev().find(|c| c.sequence == sequence)
    }

    /// `clientcommandframe`: the sequence of this frame's command.
    pub fn client_sequence(&self) -> u32 {
        self.movecmds.first().map_or(0, |c| c.sequence)
    }
}

/// `CL_MAX_USERCMDS`: how many commands are kept for prediction.
pub const CL_MAX_USERCMDS: usize = 128;

/// One frame's input (`usercmd_t`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MoveCmd {
    /// The channel's unreliable sequence of the packet that carries it;
    /// the server echoes the last it ran (`servermovesequence`).
    pub sequence: u32,
    /// The client clock when it was built, seconds.
    pub time: f64,
    /// Milliseconds it lasts, and the same in seconds (`frametime`).
    pub msec: u8,
    pub frametime: f32,
    /// View angles, degrees, pitch down positive.
    pub angles: [f32; 3],
    /// Forward, side and up moves, units a second.
    pub moves: [f32; 3],
    pub buttons: u32,
    pub impulse: u8,
    pub predicted: bool,
}

/// The movement keys held, for [`Session::moves`]: `+forward`, `+back`,
/// `+moveleft`, `+moveright`, `+moveup`, `+movedown`, `+speed`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MoveKeys {
    pub forward: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
    pub up: bool,
    pub down: bool,
    pub speed: bool,
    /// The touch controls' forward and side moves, units a second, added
    /// after `+speed`'s factor (`IN_Move` after `CL_Input`'s keys).
    pub touch: [f32; 2],
}

/// The button bits of `clc_move` (`CL_SendMove`), with what Rexuiz's
/// `default.cfg` binds to them.
pub mod buttons {
    /// `+attack`.
    pub const ATTACK: u32 = 1;
    /// `+jump`.
    pub const JUMP: u32 = 2;
    /// `+button3`: `+attack2`.
    pub const ATTACK2: u32 = 4;
    /// `+button4`: `+zoom`.
    pub const ZOOM: u32 = 8;
    /// `+button5`: `+crouch`.
    pub const CROUCH: u32 = 16;
    /// `+button6`: `+hook`.
    pub const HOOK: u32 = 32;
    /// `+use`.
    pub const USE: u32 = 256;
}

/// Impulses of Rexuiz's weapon commands (`default.cfg`, the engine's
/// `weapnext` and `weapprev`).
pub mod impulses {
    /// `weapnext`.
    pub const NEXT: u8 = 10;
    /// `weaplast`.
    pub const LAST: u8 = 11;
    /// `weapprev`.
    pub const PREVIOUS: u8 = 12;
}

/// What a [`Connection`] saw.
#[derive(Debug, Default)]
pub struct Joined {
    /// How the handshake ended.
    pub handshake: Option<crate::netchan::Handshake>,
    /// The session at the end: server info, sign-on stage, console text.
    pub session: Session,
    /// How many messages came, and the numbers of the unported ones met.
    pub messages: usize,
    pub unported: Vec<i32>,
}

/// A connection to a server over UDP: the handshake, then the message
/// channel and the session on top of it. [`Connection::poll`] does one
/// round of the work without waiting, so a game loop can call it each
/// frame.
pub struct Connection {
    socket: std::net::UdpSocket,
    /// The server's address.
    pub server: std::net::SocketAddr,
    start: std::time::Instant,
    connect: crate::netchan::Connect,
    channel: Option<crate::netchan::Channel>,
    buffer: Vec<u8>,
    last_packet: f64,
    /// What came so far.
    pub joined: Joined,
    /// The view angles to send, degrees (`cl.viewangles`: pitch down
    /// positive, yaw, roll).
    pub angles: [f32; 3],
    /// The movement keys and buttons held ([`buttons`]), sent with each
    /// input packet.
    pub keys: MoveKeys,
    pub buttons: u32,
    /// An impulse to send once (`in_impulse`), 0 for none: the next input
    /// packet takes it.
    pub impulse: u8,
    /// Set once the server refused, the handshake failed or the server
    /// disconnected: nothing more comes.
    pub closed: bool,
    /// `cl_netfps`, within 1 to 1000.
    net_fps: f64,
    /// The HTTP downloads' limits, for the join ([`PlayerInfo::downloads`]).
    pub downloads: crate::dlc::Limits,
    /// The packets received and sent (`shownetgraph`), on the clock of
    /// [`Self::elapsed`].
    pub incoming: crate::netgraph::Graph,
    pub outgoing: crate::netgraph::Graph,
    /// The demo being played instead of a server ([`Self::play_demo`]).
    pub playback: Option<crate::demo::Playback>,
    /// The demo being recorded, `record`'s file still to start, and
    /// `cl_autodemo`'s name format.
    pub recorder: Option<crate::demo::Recorder>,
    record: Option<std::path::PathBuf>,
    autodemo: Option<String>,
    /// The level the recording follows ([`Session::levels`]).
    recorded_level: u32,
    /// Why the connection ended, for the player (the timedemo's report).
    pub end_note: Option<String>,
}

/// The packet bytes, with their headers, of a game packet by its flags:
/// (unreliable, reliable, acknowledgement).
fn packet_bytes(packet: &[u8]) -> (u32, u32, u32) {
    let size = packet.len() as u32 + crate::netgraph::HEADERS;
    let flags = packet.get(..4).map_or(0, |w| u32::from_be_bytes(w.try_into().unwrap()));
    if flags & crate::netchan::NETFLAG_ACK != 0 {
        (0, 0, size)
    } else if flags & crate::netchan::NETFLAG_DATA != 0 {
        (0, size, 0)
    } else {
        (size, 0, 0)
    }
}

/// Add `packet`'s bytes to `item`.
fn count(item: &mut crate::netgraph::Item, packet: &[u8]) {
    let (u, r, a) = packet_bytes(packet);
    item.unreliable += u;
    item.reliable += r;
    item.ack += a;
}

impl Connection {
    /// Open a socket for `server` (nothing is sent before the first
    /// [`Self::poll`]).
    pub fn open(server: std::net::SocketAddr, player: PlayerInfo) -> std::io::Result<Self> {
        use crate::netchan::{NET_HEADERSIZE, NET_MAXMESSAGE};
        // `cl_port`, else (or when taken) any port.
        let any: std::net::IpAddr = if server.is_ipv6() { std::net::Ipv6Addr::UNSPECIFIED.into() } else { std::net::Ipv4Addr::UNSPECIFIED.into() };
        let socket = match std::net::UdpSocket::bind((any, player.port)) {
            Err(e) if player.port != 0 => {
                eprintln!("cl_port {}: {e}; using any port", player.port);
                std::net::UdpSocket::bind((any, 0))?
            }
            bound => bound?,
        };
        let net_fps = f64::from(player.netfps).clamp(1.0, 1000.0);
        let downloads = player.downloads;
        let (record, autodemo) = (player.record.clone(), player.autodemo.clone());
        socket.set_nonblocking(true)?;
        Ok(Self {
            socket,
            server,
            start: std::time::Instant::now(),
            connect: crate::netchan::Connect::new(""),
            channel: None,
            buffer: vec![0u8; NET_HEADERSIZE + NET_MAXMESSAGE],
            last_packet: 0.0,
            joined: Joined { session: Session::new(player), ..Joined::default() },
            angles: [0.0; 3],
            keys: MoveKeys::default(),
            buttons: 0,
            impulse: 0,
            closed: false,
            net_fps,
            downloads,
            incoming: crate::netgraph::Graph::default(),
            outgoing: crate::netgraph::Graph::default(),
            playback: None,
            recorder: None,
            record,
            autodemo,
            recorded_level: 0,
            end_note: None,
        })
    }

    /// Play `demo` (`playdemo`): the session reads its messages instead
    /// of a server's ([`Self::poll`]), and nothing is sent. The socket,
    /// bound to the loopback, is never used.
    pub fn play_demo(demo: crate::demo::Playback, player: PlayerInfo) -> std::io::Result<Self> {
        let player = PlayerInfo { port: 0, record: None, autodemo: None, ..player };
        let mut c = Self::open(std::net::SocketAddr::from(([127, 0, 0, 1], 0)), player)?;
        c.playback = Some(demo);
        Ok(c)
    }

    /// The name of what is played: the server's address, or the demo's.
    pub fn label(&self) -> String {
        match &self.playback {
            Some(p) => p.name.clone(),
            None => self.server.to_string(),
        }
    }

    /// `CL_ReadDemoMessage` for a frame: every message until the sign-on
    /// ends, then the next ones while the clock is past the newest server
    /// time (`timedemo`: one a frame). The end of the file, or its
    /// `svc_disconnect`, closes the connection.
    fn play(&mut self) {
        let Some(p) = &mut self.playback else { return };
        let s = &mut self.joined.session;
        if let Some(td) = &mut p.timedemo
            && s.signon == SIGNONS
        {
            td.frames += 1;
            td.start.get_or_insert_with(std::time::Instant::now);
        }
        let mut read = false;
        loop {
            if s.signon == SIGNONS {
                let wanted = if p.timedemo.is_some() { !read } else { p.wants_message(true, s.state.clock.time, s.state.clock.mtime[0]) };
                if !wanted {
                    return;
                }
            }
            let Some((message, angles)) = p.next() else {
                self.closed = true;
                break;
            };
            read = true;
            let last = s.state.clock.mtime[0];
            let decoded = s.receive(&message);
            if s.state.clock.mtime[0] != last {
                p.angles = [angles, p.angles[0]];
            }
            // Nothing goes back to a demo's server.
            s.reliable.0.clear();
            if decoded.contains(&Message::Disconnect) {
                self.closed = true;
                break;
            }
        }
        if let Some(td) = &p.timedemo {
            let seconds = td.start.map_or(0.0, |t| t.elapsed().as_secs_f64());
            self.end_note = Some(td.report(seconds));
        }
    }

    /// Record `message`, read in `level`, to the demo: a new level first starts
    /// `cl_autodemo`'s next file (the last one finished) or `record`'s,
    /// as `CL_ParseServerInfo` does, so the file starts with the level's
    /// server info.
    fn record(&mut self, message: &[u8], level: u32) {
        if level != self.recorded_level {
            self.recorded_level = level;
            let map = self.joined.session.info.as_ref().and_then(|i| i.models.first().cloned()).unwrap_or_default();
            let next = if let Some(format) = &self.autodemo {
                if let Some(r) = self.recorder.take() {
                    let _ = r.finish();
                }
                crate::demo::user_dir().and_then(|d| crate::demo::auto_path(&d, format, &map))
            } else {
                self.record.take()
            };
            if let Some(path) = next {
                match crate::demo::Recorder::start(&path) {
                    Ok(r) => {
                        println!("recording to {}", path.display());
                        self.recorder = Some(r);
                    }
                    Err(e) => eprintln!("{e:#}"),
                }
            }
        }
        if let Some(r) = &mut self.recorder
            && let Err(e) = r.write(message, self.angles)
        {
            eprintln!("demo {}: {e}", r.path.display());
            self.recorder = None;
        }
    }

    /// Seconds since [`Self::open`].
    pub fn elapsed(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    /// Read every packet waiting, then send what is due: a handshake
    /// packet, or an input packet at most `cl_netfps` times a second
    /// as `CL_SendMove` does, the reliable commands riding along. Does
    /// nothing once [`Self::closed`].
    /// `CL_DisconnectEx`: tell the server we leave, `clc_disconnect` sent
    /// three times unreliably "to improve chances of server receiving
    /// it", then close. Nothing is sent before the connection is made.
    pub fn disconnect(&mut self) {
        if let Some(r) = self.recorder.take() {
            match r.finish() {
                Ok(path) => println!("completed demo {}", path.display()),
                Err(e) => eprintln!("demo: {e}"),
            }
        }
        if self.closed {
            return;
        }
        let now = self.elapsed();
        if let Some(c) = &mut self.channel {
            for _ in 0..3 {
                for p in c.send(now, &[clc::DISCONNECT as u8], false).unwrap_or_default() {
                    let _ = self.socket.send_to(&p, self.server);
                }
            }
        }
        self.closed = true;
    }

    pub fn poll(&mut self) -> std::io::Result<()> {
        use crate::netchan::{Channel, Handshake};
        let net_fps = self.net_fps;
        if self.closed {
            return Ok(());
        }
        if self.playback.is_some() {
            self.play();
            return Ok(());
        }
        let now = self.elapsed();
        let out = &mut self.joined;
        // The messages to record, with the level each came in.
        let recording = self.recorder.is_some() || self.record.is_some() || self.autodemo.is_some();
        let mut to_record: Vec<(Vec<u8>, u32)> = Vec::new();
        loop {
            let n = match self.socket.recv_from(&mut self.buffer) {
                Ok((n, from)) if from == self.server => n,
                Ok(_) => continue,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => continue,
                Err(e) => return Err(e),
            };
            let packet = &self.buffer[..n];
            if packet.starts_with(&crate::serverlist::CONNECTIONLESS) {
                match self.connect.receive(packet) {
                    Some(Handshake::Send(p)) => {
                        self.socket.send_to(&p, self.server)?;
                    }
                    Some(Handshake::Accepted) => {
                        self.channel = Some(Channel::new(now));
                        out.handshake = Some(Handshake::Accepted);
                    }
                    Some(h) => {
                        out.handshake = Some(h);
                        self.closed = true;
                        return Ok(());
                    }
                    None => {}
                }
            } else if let Some(c) = &mut self.channel {
                out.session.move_sequence = c.unreliable_sequence();
                let r = c.receive(now, packet);
                self.incoming.lost(now, r.lost);
                count(self.incoming.start(now), packet);
                for p in r.send {
                    count(self.outgoing.last(), &p);
                    self.socket.send_to(&p, self.server)?;
                }
                if let Some(message) = r.message {
                    out.messages += 1;
                    let decoded = out.session.receive(&message);
                    if recording {
                        to_record.push((message.clone(), out.session.levels));
                    }
                    let stop = out.session.stop;
                    if std::env::var_os("REXUIZ_NET_DEBUG").is_some() {
                        let head: Vec<String> = message.iter().take(12).map(|b| format!("{b:02x}")).collect();
                        eprintln!("{:6} bytes, signon {}, stop {:?}: {}", message.len(), out.session.signon, stop, head.join(" "));
                    }
                    // A bad read counts as -1.
                    let stopped = match stop {
                        Some(Stop::Unported(cmd)) => Some(cmd),
                        Some(Stop::BadRead) => Some(-1),
                        None => None,
                    };
                    if let Some(cmd) = stopped
                        && !out.unported.contains(&cmd)
                    {
                        out.unported.push(cmd);
                    }
                    if decoded.contains(&Message::Disconnect) {
                        self.closed = true;
                        break;
                    }
                }
            }
        }
        for (message, level) in to_record {
            self.record(&message, level);
        }
        if self.closed {
            return Ok(());
        }
        let out = &mut self.joined;
        match &mut self.channel {
            None => match self.connect.frame(now) {
                Some(Handshake::Send(p)) => {
                    self.socket.send_to(&p, self.server)?;
                }
                Some(h) => {
                    out.handshake = Some(h);
                    self.closed = true;
                }
                None => {}
            },
            Some(c) => {
                // This frame's command, sent when a packet is due or at
                // once for an impulse.
                out.session.move_sequence = c.unreliable_sequence();
                let moves = out.session.moves(&self.keys);
                let time = out.session.state.clock.time;
                let carried = out.session.build_move(time, self.angles, moves, self.buttons, self.impulse);
                if now >= self.last_packet + 1.0 / net_fps || (self.impulse != 0 && carried) {
                    self.last_packet = (now * net_fps).floor() / net_fps;
                    c.reliable.append(&mut out.session.reliable.0);
                    let unreliable = out.session.input_packet();
                    let item = self.outgoing.start(now);
                    for p in c.send(now, &unreliable, false).unwrap_or_default() {
                        count(item, &p);
                        self.socket.send_to(&p, self.server)?;
                    }
                    out.session.sent_move();
                    if carried {
                        self.impulse = 0;
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_impulse_waits_for_a_move_whose_time_advanced() {
        let mut s = Session { move_sequence: 10, ..Session::default() };
        assert!(s.build_move(5.0, [0.0; 3], [0.0; 3], 0, 1));
        s.sent_move();
        // The same time: a predicting server would drop the move.
        assert!(!s.build_move(5.0, [0.0; 3], [0.0; 3], 0, 1));
        assert_eq!(s.movecmds[0].impulse, 0);
        assert!(s.build_move(5.002, [0.0; 3], [0.0; 3], 0, 1));
        assert_eq!(s.movecmds[0].impulse, 1);
    }

    #[test]
    fn two_score_entities_of_one_slot_make_one_row() {
        let scores = |slot: i32, fields: &[(usize, i32)]| crate::csqc::Entity {
            kind: 3,
            fields: std::iter::once(("sv_entnum".to_string(), crate::csqc::Value::Int(slot + 1)))
                .chain(fields.iter().map(|&(i, v)| (format!("scores[{i}]"), crate::csqc::Value::Int(v))))
                .collect(),
        };
        let mut s = Session::default();
        s.absorb_scores(40, &scores(5, &[(0, 12), (1, 3)]));
        // DarkPlaces' second entity for the same player: it updates the
        // same row, keeping the fields it leaves out.
        s.absorb_scores(41, &scores(5, &[(0, 13)]));
        s.absorb_scores(42, &scores(7, &[(0, 1)]));
        let rows: Vec<_> = s.player_scores.values().map(|r| (r.slot, r.fields.clone())).collect();
        assert_eq!(rows, [(Some(5), [(0, 13), (1, 3)].into()), (Some(7), [(0, 1)].into())]);
        // The row stays while one of its entities does.
        s.remove_score_entity(40);
        assert_eq!(s.player_scores.len(), 2);
        s.remove_score_entity(41);
        assert_eq!(s.player_scores.keys().copied().collect::<Vec<_>>(), [7]);
        // An entity that moves to another slot leaves the old one.
        s.absorb_scores(42, &scores(2, &[(0, 4)]));
        assert_eq!(s.player_scores.keys().copied().collect::<Vec<_>>(), [2]);
    }

    /// A `udp:/` download: `cl_downloadbegin` asks for the blocks, each is
    /// acknowledged in the next input packet, and the end is checked by
    /// size and CRC; a refusal and a bad CRC fail.
    #[test]
    fn files_download_over_the_game_connection() {
        let mut s = Session::new(PlayerInfo::default());
        // A Rust server's armour glow list replaces the last one; junk
        // pairs are skipped, and a new level forgets it.
        s.stuff("rs_armor 3:150 5:x 7:25");
        s.stuff("rs_armor 3:100 9:-5 4:50");
        assert_eq!(s.armor_glow, std::collections::HashMap::from([(3, 100.0), (4, 50.0)]));
        s.stuff("rs_mega 3 x 8");
        // Nothing shows before the server tells how.
        assert_eq!(s.marks, crate::marks::Style::Off);
        s.stuff("rs_marks 2");
        assert_eq!(s.marks, crate::marks::Style::Glow);
        s.stuff("rs_flags 84:3 x:4 56:5");
        assert_eq!(s.flag_bearers, std::collections::HashMap::from([(84, 3), (56, 5)]));
        s.stuff("rs_flags");
        assert!(s.flag_bearers.is_empty());
        s.stuff("rs_marks x");
        assert_eq!(s.marks, crate::marks::Style::Off);
        assert_eq!(s.mega, std::collections::HashSet::from([3, 8]));
        s.signon = 1;
        s.stuff("reconnect");
        assert!(s.armor_glow.is_empty() && s.mega.is_empty());
        // The players' systems, likewise; unknown names are skipped.
        s.stuff("rs_os 1:linux 2:beos 3:android");
        s.stuff("rs_build 1:885 3:x");
        assert_eq!(s.player_build, std::collections::HashMap::from([(1, 885)]));
        assert_eq!(s.player_os, std::collections::HashMap::from([(1, rexuiz_assets::os::Os::Linux), (3, rexuiz_assets::os::Os::Android)]));
        s.signon = 1;
        s.stuff("reconnect");
        assert!(s.player_os.is_empty() && s.player_build.is_empty());
        // Unknown commands: only the last ones are kept.
        for i in 0..200 {
            s.stuff(&format!("rs_future {i}"));
        }
        assert_eq!((s.ignored.len(), s.ignored.last().map(String::as_str)), (IGNORED_KEPT, Some("rs_future 199")));
        s.stuff("\ncl_downloadbegin 6 maps.pk3\n");
        assert!(s.reliable.0.ends_with(b"\x04sv_startdownload\0"));
        let block = |start: i32, data: &[u8]| {
            let mut w = Writer::default();
            w.byte(svc::DOWNLOADDATA);
            w.long(start);
            w.short(data.len() as i32);
            w.bytes(data);
            w.0
        };
        s.receive(&block(0, b"abc"));
        s.receive(&block(3, b"def"));
        let acks = s.input_packet();
        assert!(acks.ends_with(&[51, 0, 0, 0, 0, 3, 0, 51, 3, 0, 0, 0, 3, 0]), "{acks:?}");
        s.sent_move();
        assert!(!s.input_packet().contains(&51));
        let crc = rexuiz_assets::text::crc16(b"abcdef", false);
        s.stuff(&format!("\ncl_downloadfinished 6 {crc} maps.pk3\n"));
        assert!(matches!(s.download_end.take(), Some(DownloadEnd::Done(n, d)) if n == "maps.pk3" && d == b"abcdef"));
        s.stuff("cl_downloadbegin 3 x.pk3");
        s.receive(&block(0, b"xyz"));
        s.stuff("cl_downloadfinished 3 1 x.pk3");
        assert!(matches!(s.download_end.take(), Some(DownloadEnd::Failed(_, why)) if why == "corrupt"));
        s.stuff("cl_downloadbegin 3 ../x.pk3");
        assert!(matches!(s.download_end.take(), Some(DownloadEnd::Failed(..))) && s.download.is_none());
        s.stuff("cl_downloadbegin 3 y.pk3\nstopdownload");
        assert!(matches!(s.download_end.take(), Some(DownloadEnd::Failed(n, _)) if n == "y.pk3"));
    }

    #[test]
    fn stuffed_text_splits_into_commands_and_words() {
        assert_eq!(
            commands("sendcvar a\nset b \"x y\"; seta c 1 // note\ndisconnect;reconnect"),
            [vec!["sendcvar", "a"], vec!["set", "b", "x y"], vec!["seta", "c", "1"], vec!["disconnect"], vec!["reconnect"]]
        );
        // A quote keeps a ; inside.
        assert_eq!(commands("echo \"a;b\""), [vec!["echo", "a;b"]]);
        assert_eq!(commands("curl http://a/b // note\nx"), [vec!["curl", "http://a/b"], vec!["x"]]);
    }

    #[test]
    fn the_server_s_cvar_requests_get_answers() {
        let mut s = Session::new(PlayerInfo::default());
        s.stuff("sendcvar cl_netfps\nsendcvar _cl_id\n");
        s.stuff("seta _cl_id 2612141200001A2B\nsendcvar _cl_id\nrate 500\ncurl --clear_autodownload\n");
        let mut r = Reader::new(&s.reliable.0);
        let mut sent = Vec::new();
        while !r.done() {
            assert_eq!(r.byte(), clc::STRINGCMD);
            sent.push(r.string());
        }
        assert_eq!(sent, ["sentcvar cl_netfps \"72\"", "sentcvar _cl_id", "sentcvar _cl_id \"2612141200001A2B\"", "rate \"1000\""]);
        assert_eq!(s.cvar("_cl_rate"), Some("1000"));
        assert!(s.ignored.is_empty());
    }

    #[test]
    fn map_packages_are_kept_until_cleared() {
        let mut s = Session::new(PlayerInfo::default());
        s.stuff("curl --clear_autodownload\ncurl --pak --forthismap --as q3dust2-jb-beta6.pk3 --maxspeed=500.0 --for maps/q3dust2-jb-beta6.bsp http://example.org/maps/q3dust2-jb-beta6.pk3\ncurl --finish_autodownload\n");
        let expected = PakRequest {
            name: "q3dust2-jb-beta6.pk3".into(),
            files: vec!["maps/q3dust2-jb-beta6.bsp".into()],
            url: "http://example.org/maps/q3dust2-jb-beta6.pk3".into(),
            max_speed: 500.0,
        };
        assert_eq!(s.paks, [expected]);
        assert_eq!(s.ignored, ["curl --finish_autodownload"]);
        s.stuff("curl --clear_autodownload\n");
        assert!(s.paks.is_empty());
    }

    #[test]
    fn ping_reports_fill_the_slots() {
        let mut s = Session::new(PlayerInfo::default());
        s.scores = vec![Score::default(); 3];
        s.stuff("pingplreport 12 0,0 340 5,2 0 7\n");
        let got: Vec<(i32, i32, i32)> = s.scores.iter().map(|p| (p.ping, p.packet_loss, p.movement_loss)).collect();
        assert_eq!(got, [(12, 0, 0), (340, 5, 2), (0, 7, 0)]);
        // Fewer pairs than slots: the rest read as 0.
        s.stuff("pingplreport 50 1,1\n");
        assert_eq!((s.scores[0].ping, s.scores[1].ping, s.scores[2].packet_loss), (50, 0, 0));
        assert!(s.ignored.is_empty());
    }

    #[test]
    fn temp_entities_read_by_type() {
        let mut w = Writer::default();
        // TE_EXPLOSION at (1, 2, 3), then a TE_BEAM from entity 4.
        w.byte(svc::TEMP_ENTITY);
        w.byte(3);
        for c in [1.0, 2.0, 3.0] {
            w.float(c);
        }
        w.byte(svc::TEMP_ENTITY);
        w.byte(13);
        w.short(4);
        for c in [0.0, 0.0, 0.0, 8.0, 0.0, 0.0] {
            w.float(c);
        }
        w.byte(svc::TEMP_ENTITY);
        w.byte(51);
        for c in [0.0, 0.0, 0.0] {
            w.float(c);
        }
        w.0.extend_from_slice(&[0xff, 2, 3, 40]);
        let (m, stop) = parse(&w.0, Some(Protocol::Dp7), &mut Default::default());
        assert_eq!(stop, None);
        assert_eq!(m[0], Message::TempEntity(TempEntity { kind: 3, vectors: vec![[1.0, 2.0, 3.0]], ..Default::default() }));
        let Message::TempEntity(beam) = &m[1] else { panic!() };
        assert_eq!((beam.entity, beam.vectors.len()), (Some(4), 2));
        let Message::TempEntity(spark) = &m[2] else { panic!() };
        assert_eq!(spark.numbers, [-1.0, 2.0, 3.0, 40.0]);
        // An unknown type stops the parse.
        assert_eq!(parse(&[svc::TEMP_ENTITY as u8, 99], Some(Protocol::Dp7), &mut Default::default()).1, Some(Stop::BadRead));
        // Types 100 and up go to the client QuakeC's readers.
        let (m, stop) = parse(&[svc::TEMP_ENTITY as u8, 118], Some(Protocol::Dp7), &mut Default::default());
        assert_eq!((m, stop), (vec![Message::CsqcTemp(crate::csqc::TempEvent::Hit)], None));
    }

    #[test]
    fn reads_past_the_end_give_minus_one_and_mark_the_read_bad() {
        let mut r = Reader::new(&[0x34, 0x12, 0xff]);
        assert_eq!(r.short(), 0x1234);
        assert_eq!(r.char(), -1);
        assert!(!r.bad);
        assert_eq!(r.byte(), -1);
        assert!(r.bad);
        let mut r = Reader::new(b"abc");
        assert_eq!(r.string(), "abc");
        let mut r = Reader::new(&[0x00, 0x40]);
        assert!((r.angle16() - 90.0).abs() < 1e-4);
    }

    #[test]
    fn angles_and_moves_are_written_as_the_engine_does() {
        let mut w = Writer::default();
        w.angle16(90.0);
        w.angle16(-90.0);
        w.coord16(-1.5);
        assert_eq!(w.0, [0x00, 0x40, 0x00, 0xc0, 0xfe, 0xff]);
        // A DP7 move is 1 + 4 + 4 + 6 + 6 + 4 + 1 + 4 + 24 + 2 bytes; a
        // predicted command goes with the one before.
        let mut s = Session::default();
        s.build_move(0.0, [0.0; 3], [0.0; 3], 0, 0);
        assert_eq!(s.input_packet().len(), 2 * 56);
    }

    fn server_info_message() -> Vec<u8> {
        let mut w = Writer::default();
        w.byte(svc::PRINT);
        w.string("hello\n");
        w.byte(svc::SERVERINFO);
        w.long(3504);
        w.byte(16);
        w.byte(1);
        w.string("Aggressor");
        for m in ["maps/aggressor.bsp", "*1", ""] {
            w.string(m);
        }
        for s in ["weapons/rocket_fire.wav", ""] {
            w.string(s);
        }
        w.byte(svc::SIGNONNUM);
        w.byte(1);
        w.0
    }

    #[test]
    fn a_level_change_waits_for_a_new_sign_on() {
        let mut s = Session::new(PlayerInfo::default());
        // `reconnect` before any sign-on is ignored.
        s.stuff("reconnect\n");
        assert_eq!(s.signon, 0);
        s.receive(&server_info_message());
        s.signon = SIGNONS;
        s.dlc = Some(vec!["rm_skins".into()]);
        assert_eq!(s.levels, 1);
        // The server goes to a new level: `reconnect`, then its info.
        s.stuff("reconnect\n");
        assert_eq!(s.signon, 0);
        s.receive(&server_info_message());
        assert_eq!((s.levels, s.signon, s.dlc.clone()), (2, 1, None));
        assert!(s.ignored.is_empty());
    }

    #[test]
    fn the_client_name_carries_the_build_number() {
        assert_eq!(client_version(Some("798"), None), "rexuiz-rs-b798");
        assert_eq!(client_version(Some(" 798\n"), None), "rexuiz-rs-b798");
        assert_eq!((client_version(None, None), client_version(Some(""), None), client_version(Some("7 9"), None)), ("rexuiz-rs".into(), "rexuiz-rs".into(), "rexuiz-rs".into()));
        use rexuiz_assets::os::Os;
        assert_eq!(client_version(Some("885"), Some(Os::Windows)), "rexuiz-rs-b885-windows");
        assert_eq!(client_version(None, Some(Os::Android)), "rexuiz-rs-android");
        assert_eq!(Os::from_client_version(&client_version(Some("885"), Some(Os::Macos))), Some(Os::Macos));
    }

    #[test]
    fn server_info_and_the_sign_on_stages_get_their_replies() {
        let mut s = Session::new(PlayerInfo::default());
        let messages = s.receive(&server_info_message());
        assert_eq!(messages.len(), 3);
        let info = s.info.clone().unwrap();
        assert_eq!((info.protocol, info.max_clients, info.level_name.as_str()), (Protocol::Dp7, 16, "Aggressor"));
        assert_eq!(info.models, ["maps/aggressor.bsp", "*1"]);
        assert_eq!(info.sounds, ["weapons/rocket_fire.wav"]);
        assert_eq!(s.signon, 1);
        // The player settings, then `prespawn`.
        let mut r = Reader::new(&s.reliable.0);
        let mut commands = Vec::new();
        while !r.done() {
            assert_eq!(r.byte(), clc::STRINGCMD);
            commands.push(r.string());
        }
        assert_eq!(commands, ["name \"player\"", "color 0 0", "rate 40000", "rate_burstsize 1024", "prespawn"]);
        s.reliable.0.clear();
        s.receive(&[svc::SIGNONNUM as u8, 2]);
        s.receive(&[svc::SIGNONNUM as u8, 3]);
        assert_eq!(s.reliable.0, format!("\x04spawn\0\x04clientversion {}\0\x04begin\0", client_version(crate::update::BUILD, s.player.os)).as_bytes());
        // The first entity frame (number 9, move sequence 0, no entity)
        // ends the sign-on.
        s.move_sequence = 5;
        s.receive(&[svc::TIME as u8, 0, 0, 0x80, 0x3f, svc::ENTITIES as u8, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0x80]);
        assert_eq!((s.signon, s.server_time, s.unported, s.stop), (SIGNONS, 1.0, None, None));
        // The next input packets acknowledge it after the move, while it
        // is no more than two packets old.
        let ack = [clc::ACKFRAME as u8, 9, 0, 0, 0];
        s.build_move(1.0, [0.0; 3], [0.0; 3], 0, 0);
        assert_eq!(s.input_packet()[112..], ack);
        s.move_sequence = 7;
        assert_eq!(s.input_packet()[112..], ack);
        s.move_sequence = 8;
        assert_eq!(s.input_packet().len(), 112);
    }

    #[test]
    fn held_keys_move_at_the_speeds_the_server_sets() {
        let mut s = Session::new(PlayerInfo::default());
        let keys = MoveKeys { forward: true, left: true, ..MoveKeys::default() };
        assert_eq!(s.moves(&keys), [400.0, -350.0, 0.0]);
        // Rexuiz stuffs bare cvar assignments; unknown names stay unrun.
        s.stuff("cl_forwardspeed 600\ncl_sidespeed 600\nnot_a_cvar 1\n");
        assert_eq!(s.ignored, ["not_a_cvar 1"]);
        assert_eq!(s.moves(&keys), [600.0, -600.0, 0.0]);
        assert_eq!(s.moves(&MoveKeys { back: true, speed: true, ..MoveKeys::default() }), [-800.0, 0.0, 0.0]);
        // The first two sequences carry no input.
        s.move_sequence = 2;
        s.build_move(1.0, [0.0; 3], [600.0, 0.0, 0.0], buttons::ATTACK, 3);
        assert_eq!((s.movecmds[0].moves, s.movecmds[0].buttons, s.movecmds[0].impulse), ([0.0; 3], 0, 0));
        s.sent_move();
        // The moves, buttons and impulse go after the angles; the command
        // lasts the milliseconds since the last one sent.
        s.move_sequence = 3;
        s.build_move(1.0125, [0.0; 3], [600.0, -600.0, 0.0], buttons::ATTACK | buttons::JUMP, 3);
        assert_eq!((s.movecmds[0].msec, s.movecmds[0].frametime), (12, 0.012));
        let p = s.input_packet();
        assert_eq!(p.len(), 112);
        let mut r = Reader::new(&p[56..]);
        assert_eq!((r.byte(), r.long(), r.float()), (clc::MOVE, 3, 1.0125));
        let mut r = Reader::new(&p[56 + 15..]);
        assert_eq!((r.short(), r.short(), r.short(), r.long(), r.byte()), (600, -600, 0, 3, 3));
        // Commands the server ran are not sent again.
        s.server_move_sequence = 3;
        assert_eq!(s.input_packet().len(), 56);
        assert_eq!(s.move_command(2).map(|c| c.time), Some(1.0));
        s.sent_move();
        assert_eq!((s.movecmds[0].msec, s.movecmds[1].sequence, s.movecmds[2].sequence), (0, 3, 2));
    }

    #[test]
    fn sounds_baselines_and_client_data_read_their_fields() {
        let mut w = Writer::default();
        // A sound on entity 5, channel 3, sound 7, volume 128.
        w.byte(svc::SOUND);
        w.byte(1);
        w.byte(128);
        w.short(5 * 8 + 3);
        w.byte(7);
        for c in [1.0, 2.0, 3.0] {
            w.float(c);
        }
        // A large baseline for entity 9.
        w.byte(svc::SPAWNBASELINE2);
        w.short(9);
        w.short(300);
        w.short(2);
        w.byte(0);
        w.byte(1);
        for i in 0..3 {
            w.float(i as f32 * 10.0);
            w.angle16(45.0);
        }
        // Client data: on the ground, view height 35, velocity x 100.
        w.byte(svc::CLIENTDATA);
        w.short(1 | 1 << 5 | 1 << 10);
        w.byte(35);
        w.float(100.0);
        let (m, stop) = parse(&w.0, Some(Protocol::Dp7), &mut Default::default());
        assert_eq!(stop, None);
        let Message::Sound(snd) = &m[0] else { panic!() };
        assert_eq!((snd.entity, snd.channel, snd.sound, snd.volume, snd.attenuation, snd.origin), (5, 3, 7, 128, 1.0, [1.0, 2.0, 3.0]));
        let Message::SpawnBaseline(9, b) = &m[1] else { panic!() };
        assert_eq!((b.model, b.frame, b.skin, b.origin), (300, 2, 1, [0.0, 10.0, 20.0]));
        assert!((b.angles[1] - 45.0).abs() < 0.01);
        let Message::ClientData(d) = &m[2] else { panic!() };
        assert_eq!((d.view_height, d.velocity, d.on_ground, d.items), (Some(35), [100.0, 0.0, 0.0], true, None));
        // The INIT entity's weapons, to its 0; a stat update.
        let init = crate::csqc::Entity {
            kind: 1,
            fields: [("weapon[0].id", crate::csqc::Value::Int(2)), ("weapon[0].netname", crate::csqc::Value::Text("shotgun".into())), ("weapon[1].id", crate::csqc::Value::Int(0))]
                .into_iter()
                .map(|(n, v)| (n.to_string(), v))
                .collect(),
        };
        assert_eq!(weapon_list(&init), [(2, "shotgun".to_string())]);
        assert_eq!(ammo_levels(&init), None);
        let levels = crate::csqc::Entity {
            kind: 0,
            fields: [("weapon_ammo_shells_low", 5), ("weapon_ammo_rockets_low", 8), ("weapon_ammo_cells_low", 10), ("weapon_ammo_bullets_low", 12), ("weapon_ammo_warning", 2)]
                .map(|(n, v)| (n.to_string(), crate::csqc::Value::Int(v)))
                .into(),
        };
        // Reordered as shells, nails, rockets and cells.
        assert_eq!(ammo_levels(&levels), Some(([5.0, 12.0, 8.0, 10.0], 2)));
        let mut stat = Writer::default();
        stat.byte(svc::UPDATESTAT);
        stat.byte(33);
        stat.long(6);
        let mut session = Session::default();
        session.receive(&stat.0);
        assert_eq!(session.stats.0[33], 6);
        // A session keeps the sound for the game, and not the rest.
        let mut session = Session::default();
        session.receive(&w.0);
        assert_eq!(session.events, [m[0].clone()]);
        // Cut short: a bad read.
        assert_eq!(parse(&w.0[..w.0.len() - 2], Some(Protocol::Dp7), &mut Default::default()).1, Some(Stop::BadRead));
        // DP7 precache: models under 32768, sounds above.
        let mut w = Writer::default();
        w.byte(svc::PRECACHE);
        w.short(32768 + 4);
        w.string("misc/hit.wav");
        assert_eq!(parse(&w.0, Some(Protocol::Dp7), &mut Default::default()).0, [Message::Precache(true, 4, "misc/hit.wav".into())]);
    }
}
