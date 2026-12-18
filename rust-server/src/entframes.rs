//! The entities each client is sent (DarkPlacesRM's `sv_main.c`
//! `SV_PrepareEntitiesForSending` and `SV_WriteEntitiesToClient`, and
//! `protocol.c`'s `EntityFrame5_*`, `EntityFrameCSQC_*` and
//! `Protocol_UpdateClientStats`).
//!
//! Once a frame, every entity that can be seen is turned into a network
//! state ([`SendEntity`]). Then, for each client:
//!
//! 1. the states it may see are picked: its own entity, then whatever
//!    passes the `customizeentityforclient` function, the
//!    `nodrawtoclient` and `drawonlytoclient` fields, the PVS around its
//!    eyes (`sv_cullentities_pvs`) and lines of sight to the entity's box
//!    (`sv_cullentities_trace`, which Rexuiz turns on);
//! 2. the entities that have a `SendEntity` function (CSQC entities) go
//!    as `svc_csqcentities`, written by that function;
//! 3. the others go as DP7 `svc_entities` deltas against what the client
//!    is assumed to have, most urgent first, with the stats that changed.
//!
//! The client acknowledges frames (`clc_ackframe`); the updates of a
//! frame it skipped are marked to send again (`EntityFrame5_LostFrame`).

use crate::server::{Engine, movetype};
use crate::vm::Vm;
use anyhow::Result;
use rexuiz_assets::entframe::{self, MAX_PACKET_LOGS, MAX_STATES, NetEntity, PRIORITY_LEVELS, render};
use rexuiz_assets::protocol::{Writer, svc};

/// The most eyes a client sees from: its own, the predicted one and
/// cameras (`MAX_CLIENTNETWORKEYES`).
const MAX_CLIENT_EYES: usize = 16;
/// The most cameras looked for in a map (`MAX_LEVELNETWORKEYES`).
const MAX_LEVEL_EYES: usize = 512;
/// `MAX_LINEOFSIGHTTRACES`.
const MAX_SIGHT_TRACES: usize = 64;
/// CSQC entities sent per frame, and frames remembered for packet loss
/// (`NUM_CSQCENTITIES_PER_FRAME`, `NUM_CSQCENTITYDB_FRAMES`).
const CSQC_PER_FRAME: usize = 256;
const CSQC_HISTORY: usize = 256;
/// The stats (`MAX_CL_STATS`), one bit each in the delta masks.
const STATS: usize = crate::net::MAX_CL_STATS;
const STAT_BYTES: usize = STATS / 8;
/// A CSQC entity's every send flag (`0xFFFFFF`).
const ALL_FLAGS: u32 = 0xFF_FFFF;

/// `SCOPE_*`: what a client is assumed to know of a CSQC entity.
mod scope {
    /// A removal is to be sent; never set with `WANT_UPDATE`.
    pub const WANT_REMOVE: u8 = 1;
    pub const WANT_UPDATE: u8 = 2;
    pub const WANT_SEND: u8 = WANT_REMOVE | WANT_UPDATE;
    /// Sent once: sent again in full when frames are lost too far back.
    pub const EXISTED_ONCE: u8 = 4;
    /// The client is assumed to have it, so leaving needs a removal.
    pub const ASSUMED_EXISTING: u8 = 8;
}

/// `EF_*` effects the server reads (`protocol.h`).
mod ef {
    pub const BRIGHTFIELD: u32 = 1;
    pub const MUZZLEFLASH: u32 = 2;
    pub const BRIGHTLIGHT: u32 = 4;
    pub const DIMLIGHT: u32 = 8;
    pub const NODRAW: u32 = 16;
    pub const BLUE: u32 = 64;
    pub const RED: u32 = 128;
    pub const FULLBRIGHT: u32 = 512;
    pub const FLAME: u32 = 1024;
    pub const STARDUST: u32 = 2048;
    pub const NODEPTHTEST: u32 = 8192;
    pub const LOWPRECISION: u32 = 4_194_304;
    pub const ROTATE: u32 = 134_217_728;
}

/// `PFLAGS_FULLDYNAMIC`: the light fields count.
const PFLAGS_FULLDYNAMIC: u8 = 128;

/// `CULLTRACEMODE_*`: the `culltracemode` field; 0 picks one.
const CULLTRACE_PLAYER: i32 = 1;
const CULLTRACE_EXTRA: i32 = 2;
const CULLTRACE_NONE: i32 = 4;

/// An entity prepared for this frame (an `entity_state_t` of
/// `sv.sendentities`).
#[derive(Debug, Clone, Default)]
pub struct SendEntity {
    pub number: u32,
    /// What goes on the wire.
    pub state: NetEntity,
    /// It has a `SendEntity` function (`ACTIVE_SHARED`): sent by CSQC.
    pub csqc: bool,
    /// The middle of its culling box, to rank updates by distance.
    pub netcenter: [f32; 3],
    /// `customizeentityforclient`, run for each client; 0 for none.
    pub customize: i32,
    /// Entity numbers, 0 for none: shown only as that client's view model,
    /// hidden in that client's first person view, never shown to that
    /// client, shown only to that client.
    pub viewmodel_for: u32,
    pub exterior_for: u32,
    pub nodraw_to: u32,
    pub drawonly_to: u32,
    /// How far its lights and effects reach, in units: it is seen from
    /// that far even without a model (`specialvisibilityradius`).
    pub special_radius: u32,
}

impl SendEntity {
    /// The update must carry a 32-bit origin whatever its precision: a
    /// player, an attached, view or exterior model.
    fn precise(&self, max_clients: u32) -> bool {
        self.exterior_for != 0 || self.state.tag_entity != 0 || self.viewmodel_for != 0 || (1..=max_clients).contains(&self.number)
    }
}

/// An entity's culling box and the PVS clusters it touches, kept until the
/// box changes (`cullmins`, `cullmaxs`, `pvs_clusterlist`).
#[derive(Debug, Clone, Default)]
pub struct Cull {
    pub mins: [f32; 3],
    pub maxs: [f32; 3],
    pub clusters: Vec<i32>,
    /// The clusters are unknown (a NaN box): it counts as seen.
    pub unknown: bool,
}

/// The server's side of the sending, rebuilt each frame.
#[derive(Debug, Clone, Default)]
pub struct Sending {
    /// The entities prepared (`sv.sendentities`), in entity order.
    pub entities: Vec<SendEntity>,
    /// For each entity number, its index in `entities`
    /// (`sv.sendentitiesindex`).
    pub index: Vec<Option<usize>>,
    /// Culling boxes, by entity number.
    pub cull: Vec<Cull>,
    /// Each entity's last `Version` (`sv.csqcentityversion`): a new one
    /// sends it whole.
    pub csqc_version: Vec<u32>,
    /// The entity of the client being written
    /// (`writeentitiestoclient_cliententitynumber`): the last one between
    /// frames, as the engine leaves it.
    pub client_entity: u32,
}

/// One remembered packet: which entities and stats it updated
/// (`entityframe5_packetlog_t`). Number 0 is a free log.
#[derive(Debug, Clone, Default)]
struct PacketLog {
    number: i32,
    /// Entity numbers and the update bits sent.
    states: Vec<(u32, u32)>,
    stats: [u8; STAT_BYTES],
}

/// What a client is assumed to have of the network entities
/// (`entityframe5_database_t`).
#[derive(Debug, Clone, Default)]
struct Database {
    latest_frame: i32,
    view_entity: u32,
    /// Per entity: the state the client will have once all sent updates
    /// arrive, its centre, whether its origin must be precise, the bits
    /// still to send, its update priority, the frame it was last sent in
    /// and whether it is in view.
    states: Vec<NetEntity>,
    netcenter: Vec<[f32; 3]>,
    precise: Vec<bool>,
    delta_bits: Vec<u32>,
    priorities: Vec<u8>,
    update_frame: Vec<i32>,
    visible: Vec<bool>,
    packet_logs: Vec<PacketLog>,
}

/// One frame of CSQC updates (`csqcentityframedb_t`): the entities sent
/// and their flags, -1 for a removal. Frame -1 is unused.
#[derive(Debug, Clone)]
struct CsqcFrame {
    number: i32,
    entries: Vec<(u32, i32)>,
}

/// What a client is assumed to have of the CSQC entities.
#[derive(Debug, Clone, Default)]
struct Csqc {
    /// `SCOPE_*` and the flags still to send, by entity.
    scope: Vec<u8>,
    send_flags: Vec<u32>,
    /// Entities followed (`csqcnumedicts`).
    num_edicts: usize,
    /// The frames sent, oldest at `next`.
    history: Vec<CsqcFrame>,
    next: usize,
    /// Frames before it need no recovery (`csqcentityframe_lastreset`);
    /// -1 to start over.
    last_reset: i32,
}

/// One client's entity frames, reset on each map.
#[derive(Debug, Clone, Default)]
pub struct ClientFrames {
    db: Database,
    csqc: Csqc,
    /// Stats changed and not yet sent (`statsdeltabits`).
    stats_delta: [u8; STAT_BYTES],
    /// Frames that wrote nothing in a row (`num_skippedentityframes`).
    skipped: u32,
    /// The move sequence the last frame acknowledged (`lastmovesequence`).
    last_move_sequence: u32,
    /// Until when each entity counts as seen by the trace culling, real
    /// seconds (`visibletime`).
    visible_time: Vec<f64>,
}

impl ClientFrames {
    /// A fresh start (`SV_SendServerinfo`): nothing known, every CSQC
    /// entity to send whole.
    pub fn new() -> Self {
        let mut f = Self::default();
        f.csqc.history = vec![CsqcFrame { number: -1, entries: Vec::new() }; CSQC_HISTORY];
        f.db.packet_logs = vec![PacketLog::default(); MAX_PACKET_LOGS];
        f
    }

    /// The latest entity frame written.
    pub fn latest_frame(&self) -> i32 {
        self.db.latest_frame
    }

    /// `SVVM_free_edict`'s share: a freed entity is sent whole if it
    /// comes back.
    pub fn entity_freed(&mut self, n: u32) {
        if let Some(f) = self.csqc.send_flags.get_mut(n as usize) {
            *f = ALL_FLAGS;
        }
    }

    /// `Protocol_UpdateClientStats`: note the stats that differ from
    /// `old`, which takes the new values.
    pub fn update_stats(&mut self, old: &mut [i32], stats: &[i32]) {
        for (i, (o, &n)) in old.iter_mut().zip(stats).enumerate().take(STATS) {
            if *o != n {
                self.stats_delta[i >> 3] |= 1 << (i & 7);
                *o = n;
            }
        }
    }

    /// Room for entity numbers below `n`.
    fn grow(&mut self, n: usize) {
        let db = &mut self.db;
        if db.states.len() < n {
            db.states.resize(n, NetEntity::default());
            db.netcenter.resize(n, [0.0; 3]);
            db.precise.resize(n, false);
            db.delta_bits.resize(n, 0);
            db.priorities.resize(n, 0);
            db.update_frame.resize(n, 0);
            db.visible.resize(n, false);
        }
        if self.csqc.scope.len() < n {
            self.csqc.scope.resize(n, 0);
            self.csqc.send_flags.resize(n, ALL_FLAGS);
        }
        if self.visible_time.len() < n {
            self.visible_time.resize(n, 0.0);
        }
    }

    /// `clc_ackframe` (`SV_ReadClientMessage`, `SV_FrameLost`,
    /// `SV_FrameAck`): the frames between the last acknowledged one and
    /// `frame` were lost; their updates are sent again.
    pub fn ack(&mut self, latest: &mut i32, frame: i32, has_send_entity: impl Fn(u32) -> bool) {
        if *latest >= frame {
            return;
        }
        for lost in *latest + 1..frame {
            if lost > self.db.latest_frame {
                break;
            }
            self.lost_frame(lost);
            self.csqc_lost_frame(lost, &has_send_entity);
        }
        for p in &mut self.db.packet_logs {
            if p.number <= frame {
                p.number = 0;
            }
        }
        *latest = frame;
    }

    /// `EntityFrame5_LostFrame`: the updates of the packets up to `frame`
    /// that later packets did not cover are to send again.
    fn lost_frame(&mut self, frame: i32) {
        let n = self.db.states.len();
        let mut bits = vec![0u32; n];
        let mut stats = [0u8; STAT_BYTES];
        // The engine sorts its logs by packet number with a mistaken
        // `qsort` call; this sorts them as it means to.
        let mut order: Vec<usize> = (0..self.db.packet_logs.len()).collect();
        order.sort_by_key(|&i| self.db.packet_logs[i].number);
        for i in order {
            let p = &mut self.db.packet_logs[i];
            if p.number == 0 {
                continue;
            }
            if p.number <= frame {
                for &(e, b) in &p.states {
                    if let Some(x) = bits.get_mut(e as usize) {
                        *x |= b;
                    }
                }
                for (s, l) in stats.iter_mut().zip(&p.stats) {
                    *s |= l;
                }
                p.number = 0;
            } else {
                for &(e, b) in &p.states {
                    if let Some(x) = bits.get_mut(e as usize) {
                        *x &= !b;
                    }
                }
                for (s, l) in stats.iter_mut().zip(&p.stats) {
                    *s &= !l;
                }
            }
        }
        let db = &mut self.db;
        for (i, b) in bits.into_iter().enumerate() {
            let b = b & !db.delta_bits[i];
            if b != 0 {
                db.delta_bits[i] |= b;
                let least = if b & (entframe::FULLUPDATE | entframe::ATTACHMENT | entframe::MODEL | entframe::COLORMAP) != 0 { 4 } else { 1 };
                db.priorities[i] = db.priorities[i].max(least);
            }
        }
        for (d, s) in self.stats_delta.iter_mut().zip(stats) {
            *d |= s;
        }
    }

    /// `EntityFrameCSQC_LostAllFrames`: every CSQC entity once sent goes
    /// whole again; one no longer CSQC is removed.
    fn csqc_lost_all(&mut self, has_send_entity: &impl Fn(u32) -> bool) {
        let c = &mut self.csqc;
        for i in 0..c.num_edicts.min(c.scope.len()) {
            if c.scope[i] & scope::EXISTED_ONCE != 0 {
                c.send_flags[i] |= ALL_FLAGS;
                if !has_send_entity(i as u32) {
                    c.scope[i] |= scope::ASSUMED_EXISTING;
                }
            }
        }
    }

    /// `EntityFrameCSQC_LostFrame`: the flags of CSQC frame `frame` that
    /// later frames did not send again are to send; its removals too.
    fn csqc_lost_frame(&mut self, frame: i32, has_send_entity: &impl Fn(u32) -> bool) {
        let c = &mut self.csqc;
        if c.last_reset < 0 || frame < c.last_reset {
            return;
        }
        let first = c.next;
        let mut found = None;
        let mut older = false;
        for j in 0..CSQC_HISTORY {
            let d = &c.history[(first + j) % CSQC_HISTORY];
            if d.number < 0 {
                continue;
            }
            if d.number == frame {
                found = Some(j);
                break;
            }
            if d.number < frame {
                older = true;
            }
        }
        let Some(j) = found else {
            // A frame without CSQC updates, or one too old to recover.
            if !older {
                self.csqc_lost_all(has_send_entity);
                self.csqc.last_reset = -1;
            }
            return;
        };
        let n = c.scope.len();
        let mut recover = vec![0i64; n];
        for k in j..CSQC_HISTORY {
            let d = &c.history[(first + k) % CSQC_HISTORY];
            if d.number < 0 {
                continue;
            }
            if d.number == frame {
                for &(e, f) in &d.entries {
                    if let Some(r) = recover.get_mut(e as usize) {
                        // A removal asks for every bit, the sign included.
                        *r |= if f < 0 { -1 } else { i64::from(f) };
                    }
                }
            } else if d.number > frame {
                for &(e, f) in &d.entries {
                    let Some(r) = recover.get_mut(e as usize) else { continue };
                    if f < 0 {
                        // A later removal already fixes it; the engine
                        // stops reading this frame here.
                        *r = 0;
                        break;
                    }
                    *r &= !i64::from(f);
                }
            }
        }
        for i in 0..c.num_edicts.min(n) {
            if recover[i] < 0 {
                c.scope[i] |= scope::ASSUMED_EXISTING;
            } else {
                c.send_flags[i] |= recover[i] as u32;
            }
        }
    }
}

/// The client being written, and what it can see from.
struct Viewer {
    slot: usize,
    /// Its entity number.
    entity: u32,
    /// The clusters seen from its eyes, `None` without visibility data.
    pvs: Option<Vec<u8>>,
    eyes: Vec<[f32; 3]>,
    /// Per entity: 1 considered, 2 sent (`sententitiesconsideration`,
    /// `sententities`).
    marks: Vec<u8>,
}

/// `(unsigned)` of a QuakeC float: the integer part, kept to 32 bits.
fn unsigned(f: f32) -> u32 {
    f as i64 as u32
}

fn byte(f: f32) -> i32 {
    (f as i64 & 255) as i32
}

impl Engine {
    /// `SV_PrepareEntitiesForSending`: every entity in use that can be
    /// sent, once a frame before the clients are written.
    pub fn prepare_entities_for_sending(&mut self, vm: &mut Vm) {
        let n = self.num_edicts as usize;
        let mut entities = std::mem::take(&mut self.sending.entities);
        entities.clear();
        self.sending.index.clear();
        self.sending.index.resize(n, None);
        if self.sending.cull.len() < n {
            self.sending.cull.resize(n, Cull::default());
            self.sending.csqc_version.resize(n, 0);
        }
        for e in 1..n as u32 {
            if !self.is_free(e)
                && let Some(s) = self.prepare_entity(vm, e)
            {
                self.sending.index[e as usize] = Some(entities.len());
                entities.push(s);
            }
        }
        self.sending.entities = entities;
    }

    /// `SV_PrepareEntityForSending`: entity `e`'s network state, or `None`
    /// when it has nothing to show (no model, light or effect, and no
    /// `customizeentityforclient` to give it one). Updates its culling
    /// box, and hands the `SendFlags` of a CSQC entity to every client.
    fn prepare_entity(&mut self, vm: &mut Vm, e: u32) -> Option<SendEntity> {
        let f = self.fields;
        let send_entity = vm.field_int(e, f.send_entity);
        if self.console.cvars.number("sv_onlycsqcnetworking") != 0.0 && send_entity == 0 && e > self.max_clients {
            return None;
        }
        let origin = vm.field_vector(e, f.origin);
        let length2 = origin.iter().map(|&c| f64::from(c) * f64::from(c)).sum::<f64>();
        // Also refuses a NaN origin.
        if length2.is_nan() || length2 >= 2.0e9 * 2.0e9 {
            return None;
        }
        let mut effects = unsigned(vm.field_float(e, f.effects));
        let i = vm.field_float(e, f.modelindex) as i32;
        let model_set = !vm.string(vm.field_int(e, f.model)).is_empty();
        let model_index = if i >= 1 && (i as usize) < self.models.len() && model_set && !self.models[i as usize].name.is_empty() { i as u32 } else { 0 };
        let mut flags = 0;
        let glow_size = ((vm.field_float(e, f.glow_size) * 0.25) as i32).clamp(0, 255);
        if vm.field_float(e, f.glow_trail) != 0.0 {
            flags |= render::GLOWTRAIL;
        }
        let viewmodel_for = vm.field_int(e, f.viewmodelforclient).max(0) as u32;
        if viewmodel_for != 0 {
            flags |= render::VIEWMODEL;
        }
        let color = vm.field_vector(e, f.color);
        let light_level = vm.field_float(e, f.light_lev);
        let light = [color[0] * 256.0, color[1] * 256.0, color[2] * 256.0, light_level].map(|v| v.clamp(0.0, 65535.0) as u32);
        let light_style = byte(vm.field_float(e, f.style));
        let light_pflags = byte(vm.field_float(e, f.pflags));
        let mut special = 0u32;
        if light_pflags as u8 & PFLAGS_FULLDYNAMIC != 0 {
            special = special.max(light[3]);
        }
        if glow_size != 0 {
            special = special.max(glow_size as u32 * 4);
        }
        if flags & render::GLOWTRAIL != 0 {
            special = special.max(100);
        }
        for (bit, radius) in [
            (ef::BRIGHTFIELD, 80),
            (ef::MUZZLEFLASH, 100),
            (ef::BRIGHTLIGHT, 400),
            (ef::DIMLIGHT, 200),
            (ef::RED, 200),
            (ef::BLUE, 200),
            (ef::FLAME, 250),
            (ef::STARDUST, 100),
        ] {
            if effects & bit != 0 {
                special = special.max(radius);
            }
        }
        let customize = vm.field_int(e, f.customizeentityforclient);
        if customize == 0 && e > self.max_clients && model_index == 0 && special == 0 {
            return None;
        }
        let colormap_value = vm.field_float(e, f.colormap);
        let mut s = NetEntity {
            active: true,
            origin,
            angles: vm.field_vector(e, f.angles),
            flags,
            colormap: unsigned(colormap_value) as i32 & 255,
            model: model_index,
            skin: unsigned(vm.field_float(e, f.skin)) as i32 & 255,
            frame: unsigned(vm.field_float(e, f.frame)) & 0xFFFF,
            tag_entity: vm.field_int(e, f.tag_entity).max(0) as u32 & 0xFFFF,
            tag_index: byte(vm.field_float(e, f.tag_index)),
            glow_size,
            trail_effect: unsigned(vm.field_float(e, f.traileffectnum)) & 0xFFFF,
            light,
            light_style,
            light_pflags,
            ..NetEntity::default()
        };
        let existsonlyfor = vm.field_int(e, f.existsonlyfor).max(0) as u32;
        let drawonly_to = if existsonlyfor != 0 { existsonlyfor } else { vm.field_int(e, f.drawonlytoclient).max(0) as u32 };
        let scaled = |v: [f32; 3]| v.map(|c| ((c * 32.0) as i32).clamp(0, 255));
        let colormod = vm.field_vector(e, f.colormod);
        if colormod.iter().any(|&c| c != 0.0) {
            s.colormod = scaled(colormod);
        }
        let glowmod = vm.field_vector(e, f.glowmod);
        if glowmod.iter().any(|&c| c != 0.0) {
            s.glowmod = scaled(glowmod);
        }
        // Each of these keeps the default when the field is 0.
        let alpha = vm.field_float(e, f.alpha) * 255.0;
        if alpha != 0.0 {
            s.alpha = (alpha as i32).clamp(0, 255);
        }
        let renderamt = vm.field_float(e, f.renderamt);
        if renderamt != 0.0 {
            s.alpha = (renderamt as i32).clamp(0, 255);
        }
        let scale = vm.field_float(e, f.scale) * 16.0;
        if scale != 0.0 {
            s.scale = (scale as i32).clamp(0, 255);
        }
        let glow_color = vm.field_float(e, f.glow_color);
        if glow_color != 0.0 {
            s.glow_color = byte(glow_color);
        }
        if vm.field_float(e, f.fullbright) != 0.0 {
            effects |= ef::FULLBRIGHT;
        }
        let model_flags = vm.field_float(e, f.modelflags);
        if model_flags != 0.0 {
            effects |= (unsigned(model_flags) & 0xFF) << 24;
        }
        s.effects = effects;
        if vm.field_float(e, f.movetype) == movetype::STEP {
            s.flags |= render::STEP;
        }
        if e != self.sending.client_entity && effects & ef::LOWPRECISION != 0 && origin.iter().all(|&c| (-32768.0..=32767.0).contains(&c)) {
            s.flags |= render::LOWPRECISION;
        }
        if colormap_value >= 1024.0 {
            s.flags |= render::COLORMAPPED;
        }
        if vm.field_float(e, f.sendcomplexanimation) != 0.0 {
            // Frame groups: up to 4 frames, their start times and weights;
            // the first takes the weight the others leave. Skeletons
            // (`skeletonindex`) are not kept by this server.
            s.flags |= render::COMPLEXANIMATION;
            let frames = [f.frame, f.frame2, f.frame3, f.frame4];
            let starts = [f.frame1time, f.frame2time, f.frame3time, f.frame4time];
            let lerps = [0.0, vm.field_float(e, f.lerpfrac), vm.field_float(e, f.lerpfrac3), vm.field_float(e, f.lerpfrac4)];
            for k in 0..4 {
                let b = &mut s.frame_blend[k];
                b.frame = vm.field_float(e, frames[k]) as i32;
                b.age = (self.time - f64::from(vm.field_float(e, starts[k]))) as f32;
                b.lerp = lerps[k];
            }
            s.frame_blend[0].lerp = 1.0 - lerps[1] - lerps[2] - lerps[3];
            s.frame = 0;
        }
        // The culling box: the model's bounds for its rotation, scaled,
        // else the entity's own box; widened by what its lights reach.
        let (mut mins, mut maxs);
        match self.models.get(model_index as usize).filter(|_| model_index != 0) {
            Some(m) => {
                let k = s.scale as f32 / 16.0;
                let bounds = if s.angles[0] != 0.0 || s.angles[2] != 0.0 {
                    m.rotated
                } else if s.angles[1] != 0.0 || effects & ef::ROTATE != 0 {
                    m.yaw
                } else {
                    m.normal
                };
                mins = std::array::from_fn(|i| origin[i] + k * bounds.0[i]);
                maxs = std::array::from_fn(|i| origin[i] + k * bounds.1[i]);
            }
            None => {
                let (a, b) = (vm.field_vector(e, f.mins), vm.field_vector(e, f.maxs));
                mins = std::array::from_fn(|i| origin[i] + a[i]);
                maxs = std::array::from_fn(|i| origin[i] + b[i]);
            }
        }
        if special != 0 {
            let r = special as f32;
            for i in 0..3 {
                mins[i] = mins[i].min(origin[i] - r);
                maxs[i] = maxs[i].max(origin[i] + r);
            }
        }
        let netcenter = std::array::from_fn(|i| 0.5 * mins[i] + 0.5 * maxs[i]);
        let cull = &mut self.sending.cull[e as usize];
        if cull.mins != mins || cull.maxs != maxs {
            cull.mins = mins;
            cull.maxs = maxs;
            let clusters = self.world.as_ref().and_then(|w| w.bsp.box_clusters(mins, maxs));
            cull.unknown = clusters.is_none();
            cull.clusters = clusters.unwrap_or_default();
        }
        let mut csqc = false;
        if send_entity != 0 {
            let mut send_flags = unsigned(vm.field_float(e, f.send_flags));
            vm.set_field_float(e, f.send_flags, 0.0);
            let version = unsigned(vm.field_float(e, f.version));
            if version != 0 {
                if self.sending.csqc_version[e as usize] != version {
                    send_flags = ALL_FLAGS;
                }
                self.sending.csqc_version[e as usize] = version;
            }
            if send_flags != 0 {
                let n = self.num_edicts.max(e + 1) as usize;
                for c in self.clients.iter_mut().take(self.max_clients as usize) {
                    c.frames.grow(n);
                    c.frames.csqc.send_flags[e as usize] |= send_flags;
                }
            }
            csqc = true;
        }
        Some(SendEntity {
            number: e,
            state: s,
            csqc,
            netcenter,
            customize,
            viewmodel_for,
            exterior_for: vm.field_int(e, f.exteriormodeltoclient).max(0) as u32,
            nodraw_to: vm.field_int(e, f.nodrawtoclient).max(0) as u32,
            drawonly_to,
            special_radius: special,
        })
    }

    /// `SV_CanSeeBox`: whether any of `samples` lines from `eye` to the
    /// box (grown by `enlarge` times its size on each side) gets through
    /// the map: the first to its centre, the others to random points.
    /// Doors and other brush entities do not block
    /// (`sv_cullentities_trace_entityocclusion` 0 is the only mode here).
    fn can_see_box(&mut self, samples: usize, enlarge: f32, eye: [f32; 3], mins: [f32; 3], maxs: [f32; 3]) -> bool {
        let samples = samples.min(MAX_SIGHT_TRACES);
        let lo: [f32; 3] = std::array::from_fn(|i| (enlarge + 1.0) * mins[i] - enlarge * maxs[i]);
        let hi: [f32; 3] = std::array::from_fn(|i| (enlarge + 1.0) * maxs[i] - enlarge * mins[i]);
        let mut ends = vec![std::array::from_fn(|i| 0.5 * lo[i] + 0.5 * hi[i])];
        for _ in 1..samples {
            ends.push(std::array::from_fn(|i| lo[i] + self.random() * (hi[i] - lo[i])));
        }
        let Some(world) = self.world.as_ref() else { return samples > 0 };
        ends.into_iter().take(samples).any(|end| world.bsp.line_of_sight(eye, end))
    }

    /// Whether the client's PVS takes in one of `cull`'s clusters.
    fn pvs_sees(pvs: &[u8], cull: &Cull) -> bool {
        cull.unknown
            || cull.clusters.iter().any(|&c| usize::try_from(c).ok().and_then(|c| pvs.get(c >> 3)).is_some_and(|b| b & (1 << (c & 7)) != 0))
    }

    /// `SV_MarkWriteEntityStateToClient`: whether entity `index` (of the
    /// prepared ones) is shown to the viewer, noted in its marks. An
    /// attached entity is shown when its parent is.
    fn mark_for_client(&mut self, vm: &mut Vm, v: &mut Viewer, index: usize) -> Result<()> {
        let number = self.sending.entities[index].number;
        if v.marks[number as usize] != 0 {
            return Ok(());
        }
        v.marks[number as usize] = 1;
        let customize = self.sending.entities[index].customize;
        if customize != 0 {
            let g = self.globals;
            vm.set_float(g.time as usize, self.time as f32);
            vm.set_int(g.self_ as usize, number as i32);
            vm.set_int(g.other as usize, v.entity as i32);
            vm.execute(customize as usize, self)?;
            if vm.float(crate::progs::OFS_RETURN) == 0.0 {
                return Ok(());
            }
            // The function may change the entity: prepared again, in
            // place, for the clients that follow too.
            match self.prepare_entity(vm, number) {
                Some(s) => self.sending.entities[index] = s,
                None => return Ok(()),
            }
        }
        let s = &self.sending.entities[index];
        if number != v.entity {
            if s.nodraw_to == v.entity || (s.drawonly_to != 0 && s.drawonly_to != v.entity) {
                return Ok(());
            }
            if s.state.effects & ef::NODRAW != 0 || (s.state.model == 0 && s.special_radius == 0) {
                return Ok(());
            }
            let is_bmodel = self.models.get(s.state.model as usize).is_some_and(|m| m.name.starts_with('*'));
            let (effects, special, tag) = (s.state.effects, s.special_radius, s.state.tag_entity);
            if s.viewmodel_for != 0 {
                if s.viewmodel_for != v.entity {
                    return Ok(());
                }
            } else if tag != 0 {
                let Some(parent) = self.sending.index.get(tag as usize).copied().flatten() else { return Ok(()) };
                self.mark_for_client(vm, v, parent)?;
                if v.marks.get(tag as usize) != Some(&2) {
                    return Ok(());
                }
            } else if effects & ef::NODEPTHTEST == 0 && (!is_bmodel || self.console.cvars.number("sv_cullentities_nevercullbmodels") == 0.0) {
                let cvars = &self.console.cvars;
                let cull = &self.sending.cull[number as usize];
                if cvars.number("sv_cullentities_pvs") != 0.0
                    && let Some(pvs) = &v.pvs
                    && !Self::pvs_sees(pvs, cull)
                {
                    return Ok(());
                }
                if cvars.number("sv_cullentities_trace") != 0.0 && !is_bmodel && self.world.is_some() {
                    let mut mode = vm.field_float(number, self.fields.culltracemode) as i32;
                    if mode == 0 {
                        mode = if number <= self.max_clients {
                            CULLTRACE_PLAYER
                        } else if special != 0 {
                            CULLTRACE_EXTRA
                        } else {
                            3
                        };
                    }
                    let samples = match mode {
                        CULLTRACE_PLAYER => cvars.number("sv_cullentities_trace_samples_players"),
                        CULLTRACE_EXTRA => cvars.number("sv_cullentities_trace_samples_extra"),
                        _ => cvars.number("sv_cullentities_trace_samples"),
                    } as i32;
                    if samples > 0 && mode != CULLTRACE_NONE {
                        let delay = f64::from(cvars.number(if mode == CULLTRACE_PLAYER { "sv_cullentities_trace_delay_players" } else { "sv_cullentities_trace_delay" }));
                        let enlarge = cvars.number("sv_cullentities_trace_enlarge");
                        let (mins, maxs) = (cull.mins, cull.maxs);
                        let realtime = self.realtime;
                        let seen_until = self.clients[v.slot].frames.visible_time[number as usize];
                        if seen_until - delay * 0.5 <= realtime {
                            let eyes = v.eyes.clone();
                            if eyes.iter().any(|&eye| self.can_see_box(samples as usize, enlarge, eye, mins, maxs)) {
                                self.clients[v.slot].frames.visible_time[number as usize] = realtime + delay * 1.5;
                            } else if realtime > seen_until {
                                return Ok(());
                            }
                        }
                    }
                }
            }
        }
        v.marks[number as usize] = 2;
        Ok(())
    }

    /// `SV_AddCameraEyes`: the places entities with a `camera_transform`
    /// function (warpzones, cameras) show the viewer, added to its eyes
    /// when the camera itself is in view.
    fn add_camera_eyes(&mut self, vm: &mut Vm, v: &mut Viewer) -> Result<()> {
        let f = self.fields;
        let g = self.globals;
        let mut cameras = Vec::new();
        for e in 1..self.num_edicts {
            if self.is_free(e) {
                continue;
            }
            let function = vm.field_int(e, f.camera_transform);
            if function <= 0 {
                continue;
            }
            vm.set_float(g.time as usize, self.time as f32);
            vm.set_int(g.self_ as usize, e as i32);
            vm.set_int(g.other as usize, v.entity as i32);
            vm.set_vector(g.trace_endpos as usize, v.eyes[0]);
            vm.set_vector(crate::progs::OFS_PARM0, v.eyes[0]);
            vm.set_vector(crate::progs::OFS_PARM0 + 3, [0.0; 3]);
            vm.execute(function as usize, self)?;
            let end = vm.vector(g.trace_endpos as usize);
            if end != v.eyes[0] {
                cameras.push((e, end));
                if cameras.len() >= MAX_LEVEL_EYES {
                    break;
                }
            }
        }
        let use_pvs = v.pvs.is_some() && self.world.as_ref().is_some_and(|w| w.bsp.visibility.cluster_count > 1);
        for (e, origin) in cameras {
            if v.eyes.len() >= MAX_CLIENT_EYES {
                break;
            }
            if use_pvs {
                let cull = self.sending.cull.get(e as usize).cloned().unwrap_or_default();
                // A camera never prepared has no clusters and passes.
                if !cull.clusters.is_empty() && !Self::pvs_sees(v.pvs.as_deref().unwrap_or(&[]), &cull) {
                    continue;
                }
            } else {
                let o = vm.field_vector(e, f.origin);
                let (a, b) = (vm.field_vector(e, f.mins), vm.field_vector(e, f.maxs));
                let samples = self.console.cvars.number("sv_cullentities_trace_samples_players") as usize;
                let enlarge = self.console.cvars.number("sv_cullentities_trace_enlarge");
                let eye = v.eyes[0];
                if !self.can_see_box(samples, enlarge, eye, std::array::from_fn(|i| o[i] + a[i]), std::array::from_fn(|i| o[i] + b[i])) {
                    continue;
                }
            }
            v.eyes.push(origin);
        }
        Ok(())
    }

    /// `SV_WriteEntitiesToClient`: the CSQC and network entities client
    /// `slot` sees, and the stats that changed, appended to `msg` within
    /// `max_size` bytes.
    pub fn write_entities_to_client(&mut self, vm: &mut Vm, slot: usize, msg: &mut Vec<u8>, max_size: usize) -> Result<()> {
        if msg.len() + 25 > max_size {
            return Ok(());
        }
        let f = self.fields;
        let entity = slot as u32 + 1;
        self.sending.client_entity = entity;
        let camera = self.clients[slot].camera.max(0) as u32;
        let data_ent = vm.field_int(entity, f.clientdataent);
        let view_ent = if data_ent > 0 { data_ent as u32 } else { entity };
        let (o, ofs) = (vm.field_vector(camera, f.origin), vm.field_vector(view_ent, f.view_ofs));
        let eye = std::array::from_fn(|i| o[i] + ofs[i]);
        let mut pvs = Vec::new();
        let has_pvs = self.world.as_ref().is_some_and(|w| w.bsp.fat_pvs(eye, 8.0, &mut pvs, false));
        let n = (self.num_edicts as usize).max(vm.max_edicts as usize);
        self.clients[slot].frames.grow(n);
        let mut v = Viewer { slot, entity, pvs: has_pvs.then_some(pvs), eyes: vec![eye], marks: vec![0; n] };
        if self.console.cvars.number("sv_cullentities_trace_prediction") != 0.0 {
            let time = self.clients[slot].ping.clamp(0.0, f64::from(self.console.cvars.number("sv_cullentities_trace_prediction_time"))) as f32;
            let velocity = vm.field_vector(camera, f.velocity);
            let predicted = std::array::from_fn(|i| eye[i] + time * velocity[i]);
            if self.can_see_box(1, 0.0, eye, predicted, predicted) {
                v.eyes.push(predicted);
            }
        }
        self.add_camera_eyes(vm, &mut v)?;
        if let (Some(pvs), Some(world)) = (v.pvs.as_mut(), self.world.as_ref()) {
            for &e in &v.eyes[1..] {
                world.bsp.fat_pvs(e, 8.0, pvs, true);
            }
        }
        for i in 0..self.sending.entities.len() {
            self.mark_for_client(vm, &mut v, i)?;
        }
        let mut states = Vec::new();
        let mut csqc = Vec::new();
        for s in &mut self.sending.entities {
            if v.marks[s.number as usize] != 2 {
                continue;
            }
            if s.csqc {
                csqc.push(s.number);
            } else {
                if s.exterior_for != 0 {
                    if s.exterior_for == entity {
                        s.state.flags |= render::EXTERIORMODEL;
                    } else {
                        s.state.flags &= !render::EXTERIORMODEL;
                    }
                }
                states.push(s.clone());
            }
        }
        let frame = self.clients[slot].frames.db.latest_frame + 1;
        let mut need_empty = self.write_csqc_frame(vm, slot, msg, max_size, &csqc, frame)?;
        let c = &mut self.clients[slot];
        if c.frames.skipped >= 16 || c.move_sequence != c.frames.last_move_sequence {
            need_empty = true;
        }
        c.frames.last_move_sequence = c.move_sequence;
        let has_send_entity = |e: u32| vm.field_int(e, f.send_entity) != 0;
        let max_clients = self.max_clients;
        let c = &mut self.clients[slot];
        let move_sequence = c.move_sequence;
        let stats = c.stats.clone();
        let written = write_frame(&mut c.frames, msg, max_size, &states, entity, move_sequence, need_empty, &stats, max_clients, has_send_entity);
        if written {
            c.frames.skipped = 0;
        } else {
            c.frames.skipped += 1;
        }
        Ok(())
    }

    /// `EntityFrameCSQC_WriteFrame`: the updates and removals of CSQC
    /// entities, each written by its `SendEntity` function, in a
    /// `svc_csqcentities` section. `numbers` are the CSQC entities in
    /// view, in order. Returns whether a section was written.
    fn write_csqc_frame(&mut self, vm: &mut Vm, slot: usize, msg: &mut Vec<u8>, max_size: usize, numbers: &[u32], frame: i32) -> Result<bool> {
        let f = self.fields;
        let client_entity = slot as u32 + 1;
        let num_edicts = self.num_edicts as usize;
        let mut entries = Vec::new();
        let mut started = false;
        {
            let c = &mut self.clients[slot].frames.csqc;
            if c.last_reset < 0 {
                c.last_reset = frame;
            }
        }
        // Room is always kept for an empty `svc_entities`, which tells of
        // packet loss.
        let max_size = max_size.saturating_sub(24);
        if msg.len() + 32 >= max_size {
            // The engine returns here with the frame allocated and empty.
            self.alloc_csqc_frame(slot, frame, entries, true);
            return Ok(false);
        }
        {
            let c = &mut self.clients[slot].frames.csqc;
            c.num_edicts = c.num_edicts.max(num_edicts).min(c.scope.len());
            fn want(c: &mut Csqc, number: usize, update: bool) {
                c.scope[number] &= !scope::WANT_SEND;
                if update {
                    c.scope[number] |= scope::WANT_UPDATE;
                } else {
                    if c.scope[number] & scope::ASSUMED_EXISTING != 0 {
                        c.scope[number] |= scope::WANT_REMOVE;
                    }
                    c.send_flags[number] = ALL_FLAGS;
                }
            }
            let mut number = 1usize;
            for &end in numbers {
                let end = end as usize;
                while number < end {
                    want(c, number, false);
                    number += 1;
                }
                want(c, number, vm.field_int(number as u32, f.send_entity) != 0);
                number += 1;
            }
            while number < c.num_edicts {
                want(c, number, false);
                number += 1;
            }
        }
        let end = self.clients[slot].frames.csqc.num_edicts;
        for number in 1..end {
            let scope_bits = self.clients[slot].frames.csqc.scope[number];
            if scope_bits & scope::WANT_SEND == 0 {
                continue;
            }
            if entries.len() >= CSQC_PER_FRAME {
                break;
            }
            if scope_bits & scope::WANT_REMOVE != 0 {
                if !started {
                    started = true;
                    msg.push(svc::CSQCENTITIES as u8);
                }
                msg.extend_from_slice(&((number as u16) | 0x8000).to_le_bytes());
                let c = &mut self.clients[slot].frames.csqc;
                c.scope[number] &= !(scope::WANT_SEND | scope::ASSUMED_EXISTING);
                c.send_flags[number] = ALL_FLAGS;
                entries.push((number as u32, -1));
                if msg.len() + 17 >= max_size {
                    break;
                }
                continue;
            }
            let old_len = msg.len();
            let mut send_flags = self.clients[slot].frames.csqc.send_flags[number];
            if send_flags == 0 {
                continue;
            }
            if scope_bits & scope::ASSUMED_EXISTING == 0 {
                send_flags = ALL_FLAGS;
            }
            let function = vm.field_int(number as u32, f.send_entity);
            if function > 0 {
                if !started {
                    msg.push(svc::CSQCENTITIES as u8);
                }
                let before_number = msg.len();
                msg.extend_from_slice(&(number as u16).to_le_bytes());
                // `MSG_ENTITY` writes go straight into the packet.
                let mut buffer = std::mem::take(msg);
                std::mem::swap(&mut self.entity_message, &mut buffer);
                let g = self.globals;
                vm.set_int(crate::progs::OFS_PARM0, client_entity as i32);
                vm.set_float(crate::progs::OFS_PARM0 + 3, send_flags as f32);
                vm.set_int(g.self_ as usize, number as i32);
                let run = vm.execute(function as usize, self);
                std::mem::swap(&mut self.entity_message, &mut buffer);
                *msg = buffer;
                run?;
                let c = &mut self.clients[slot].frames.csqc;
                if vm.float(crate::progs::OFS_RETURN) == 0.0 {
                    if c.scope[number] & scope::ASSUMED_EXISTING != 0 {
                        // Refused while the client has it: a removal.
                        msg.truncate(before_number);
                        msg.extend_from_slice(&((number as u16) | 0x8000).to_le_bytes());
                        c.scope[number] &= !(scope::WANT_SEND | scope::ASSUMED_EXISTING);
                        c.send_flags[number] = 0;
                        entries.push((number as u32, -1));
                        started = true;
                        if msg.len() + 17 >= max_size {
                            break;
                        }
                    } else {
                        msg.truncate(old_len);
                        c.scope[number] &= !scope::WANT_SEND;
                        c.send_flags[number] = 0;
                    }
                    continue;
                } else if msg.len() + 2 <= max_size {
                    c.send_flags[number] = 0;
                    entries.push((number as u32, send_flags as i32));
                    c.scope[number] &= !scope::WANT_SEND;
                    c.scope[number] |= scope::EXISTED_ONCE | scope::ASSUMED_EXISTING;
                    started = true;
                    if msg.len() + 17 >= max_size {
                        break;
                    }
                    continue;
                }
            }
            // No function, or too big: tried again next frame.
            msg.truncate(old_len);
        }
        if started {
            msg.extend_from_slice(&0u16.to_le_bytes());
        }
        self.alloc_csqc_frame(slot, frame, entries, false);
        Ok(started)
    }

    /// `EntityFrameCSQC_AllocFrame` and `_DeallocFrame`: remember the
    /// entries of CSQC frame `frame` in place of the oldest. A frame
    /// without entries is let go again unless `keep_empty`, but the oldest
    /// one is lost all the same, as in the engine.
    fn alloc_csqc_frame(&mut self, slot: usize, frame: i32, entries: Vec<(u32, i32)>, keep_empty: bool) {
        let c = &mut self.clients[slot].frames.csqc;
        let i = c.next;
        if entries.is_empty() && !keep_empty {
            c.history[i] = CsqcFrame { number: -1, entries };
        } else {
            c.history[i] = CsqcFrame { number: frame, entries };
            c.next = (i + 1) % CSQC_HISTORY;
        }
    }

    /// `VM_SV_UpdateCustomStats`: the `addstat` fields of entity `e` into
    /// `stats` (32 and up): a string's first 16 bytes as 4 stats, a float
    /// as an integer, or a field's bits as they are.
    pub fn update_custom_stats(&self, vm: &Vm, e: u32, stats: &mut [i32]) {
        for &(number, kind, field) in &self.stats {
            let i = number as usize;
            match kind {
                1 => {
                    for (k, v) in string_stats(vm.string(vm.field_int(e, field))).into_iter().enumerate() {
                        if let Some(x) = stats.get_mut(i + k) {
                            *x = v;
                        }
                    }
                }
                8 => {
                    if let Some(x) = stats.get_mut(i) {
                        *x = vm.field_int(e, field);
                    }
                }
                2 => {
                    if let Some(x) = stats.get_mut(i) {
                        *x = vm.field_float(e, field) as i32;
                    }
                }
                _ => {}
            }
        }
    }
}

/// A string stat: its first 15 bytes and a 0, 4 to a stat, the first
/// lowest. `char` is signed on the engine's platforms, so a byte past
/// 127 takes from the next ones.
fn string_stats(text: &[u8]) -> [i32; 4] {
    let mut s = [0u8; 16];
    for (d, &b) in s.iter_mut().zip(text.iter().take(15)) {
        *d = b;
    }
    std::array::from_fn(|k| (0..4).map(|j| i32::from(s[k * 4 + j] as i8).wrapping_shl(8 * j as u32)).fold(0, i32::wrapping_add))
}

/// `EntityState5_Priority`: how urgent entity `index`'s update is, 1 to
/// 31. The viewer's own entity is always 31; the others gain each frame
/// they wait, more for players, removals, big changes and entities (or
/// what they are attached to) within 1024 units of the viewer.
fn priority(db: &Database, mut index: usize, max_clients: u32) -> u8 {
    let top = (PRIORITY_LEVELS - 1) as i32;
    if index == db.view_entity as usize {
        return top as u8;
    }
    let mut p = i32::from(db.priorities[index]) + 1;
    if index <= max_clients as usize {
        p += 1;
    }
    if !db.states[index].active {
        return (p + 1).clamp(1, top) as u8;
    }
    if db.delta_bits[index] & (entframe::FULLUPDATE | entframe::ATTACHMENT | entframe::MODEL | entframe::FLAGS | entframe::COLORMAP) != 0 {
        p += 1;
    }
    for _ in 0..256 {
        let s = &db.states[index];
        let next = if s.flags & render::VIEWMODEL != 0 {
            db.view_entity as usize
        } else if s.tag_entity != 0 {
            s.tag_entity as usize
        } else {
            break;
        };
        if next >= db.states.len() {
            break;
        }
        index = next;
    }
    let (a, b) = (db.netcenter[db.view_entity as usize], db.netcenter[index]);
    let d2: f32 = (0..3).map(|i| (a[i] - b[i]) * (a[i] - b[i])).sum();
    if d2 < 1024.0 * 1024.0 {
        p += 1;
    }
    p.clamp(1, top) as u8
}

/// `EntityFrame5_WriteFrame`: bring the client's database up to the
/// entities in view (`states`, in entity order), then write the stats that
/// changed and a `svc_entities` frame of the most urgent updates that fit
/// in `max_size`. Writes nothing when there is nothing to tell, unless
/// `need_empty` (packet loss detection, new moves). Returns whether a
/// frame was written.
#[allow(clippy::too_many_arguments)]
fn write_frame(
    frames: &mut ClientFrames,
    msg: &mut Vec<u8>,
    max_size: usize,
    states: &[SendEntity],
    view_entity: u32,
    move_sequence: u32,
    need_empty: bool,
    stats: &[i32],
    max_clients: u32,
    has_send_entity: impl Fn(u32) -> bool,
) -> bool {
    let frame = frames.db.latest_frame + 1;
    frames.db.view_entity = view_entity;
    let log = match frames.db.packet_logs.iter().position(|p| p.number == 0) {
        Some(i) => i,
        None => {
            // "packetlog overflow for a client, resetting".
            frames.lost_frame(frame);
            0
        }
    };
    let db = &mut frames.db;
    let max = db.states.len();
    let leave = |db: &mut Database, num: usize| {
        if db.visible[num] {
            db.visible[num] = false;
            db.delta_bits[num] = entframe::FULLUPDATE;
            // Removals are cheap.
            db.priorities[num] = db.priorities[num].max(8);
            db.states[num] = NetEntity::default();
            db.netcenter[num] = [0.0; 3];
            db.precise[num] = false;
        }
    };
    let mut num = 1usize;
    for s in states {
        let n = s.number as usize;
        if n >= max {
            break;
        }
        while num < n {
            leave(db, num);
            num += 1;
        }
        if !db.visible[num] {
            db.update_frame[num] = frame;
            db.priorities[num] = db.priorities[num].max(4);
        }
        db.visible[num] = true;
        db.delta_bits[num] |= entframe::delta_bits(&db.states[num], &s.state);
        db.priorities[num] = db.priorities[num].max(1);
        db.states[num] = s.state.clone();
        db.netcenter[num] = s.netcenter;
        db.precise[num] = s.precise(max_clients);
        num += 1;
    }
    while num < max {
        leave(db, num);
        num += 1;
    }
    let mut chains: Vec<Vec<usize>> = vec![Vec::new(); PRIORITY_LEVELS];
    let mut anything = false;
    for num in 0..max {
        if db.priorities[num] == 0 {
            continue;
        }
        if db.delta_bits[num] == 0 {
            db.priorities[num] = 0;
            continue;
        }
        if usize::from(db.priorities[num]) < PRIORITY_LEVELS - 1 {
            db.priorities[num] = priority(db, num, max_clients);
        }
        anything |= num != 0;
        let p = usize::from(db.priorities[num]);
        if chains[p].len() < MAX_STATES {
            chains[p].push(num);
        }
    }
    let mut packet = PacketLog { number: frame, ..PacketLog::default() };
    for i in 0..STATS {
        if msg.len() + 6 + 11 > max_size {
            break;
        }
        if frames.stats_delta[i >> 3] & (1 << (i & 7)) == 0 {
            continue;
        }
        frames.stats_delta[i >> 3] &= !(1 << (i & 7));
        packet.stats[i >> 3] |= 1 << (i & 7);
        let value = stats.get(i).copied().unwrap_or(0);
        let mut w = Writer::default();
        if (0..256).contains(&value) {
            w.byte(svc::UPDATESTATUBYTE);
            w.byte(i as i32);
            w.byte(value);
        } else {
            w.byte(svc::UPDATESTAT);
            w.byte(i as i32);
            w.long(value);
        }
        msg.extend_from_slice(&w.0);
        anything = true;
    }
    if !anything && !need_empty {
        return false;
    }
    let db = &mut frames.db;
    db.latest_frame = frame;
    let mut w = Writer::default();
    w.byte(svc::ENTITIES);
    w.long(frame);
    w.long(move_sequence as i32);
    msg.extend_from_slice(&w.0);
    'priorities: for p in (0..PRIORITY_LEVELS).rev() {
        for &num in &chains[p] {
            if packet.states.len() >= MAX_STATES {
                break 'priorities;
            }
            if db.delta_bits[num] & entframe::FULLUPDATE != 0 {
                db.delta_bits[num] = entframe::FULLUPDATE | entframe::delta_bits(&NetEntity::default(), &db.states[num]);
            }
            let mut buf = Writer::default();
            // A CSQC entity sends nothing here, but counts as sent.
            if !(db.states[num].active && has_send_entity(num as u32)) {
                entframe::write_update(&mut buf, num as u32, &db.states[num], db.delta_bits[num], db.precise[num]);
            }
            if msg.len() + buf.0.len() + 2 > max_size {
                continue;
            }
            msg.extend_from_slice(&buf.0);
            db.update_frame[num] = frame;
            packet.states.push((num as u32, db.delta_bits[num]));
            db.delta_bits[num] = 0;
            db.priorities[num] = 0;
        }
    }
    msg.extend_from_slice(&0x8000u16.to_le_bytes());
    db.packet_logs[log] = packet;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use rexuiz_assets::protocol::{Protocol, Reader};

    fn entity(number: u32, x: f32) -> SendEntity {
        SendEntity { number, state: NetEntity { active: true, origin: [x, 0.0, 0.0], model: 1, ..NetEntity::default() }, ..SendEntity::default() }
    }

    /// Read the `svc_entities` frame `msg` holds into `known`.
    fn read(msg: &[u8], known: &mut entframe::Entities) -> entframe::Frame {
        let mut r = Reader::new(msg);
        loop {
            let cmd = r.byte();
            assert!(!r.bad, "no frame");
            match cmd {
                c if c == svc::ENTITIES => return entframe::read_frame(&mut r, Protocol::Dp7, known, 0.0).unwrap(),
                c if c == svc::UPDATESTATUBYTE => {
                    r.byte();
                    r.byte();
                }
                c if c == svc::UPDATESTAT => {
                    r.byte();
                    r.long();
                }
                c => panic!("unexpected {c}"),
            }
        }
    }

    #[test]
    fn frames_send_changes_and_removals_then_resend_lost_ones() {
        let mut f = ClientFrames::new();
        f.grow(16);
        let mut known = entframe::Entities::new();
        let never = |_| false;
        let mut msg = Vec::new();
        // Frame 1: two entities and a stat.
        let mut stats = vec![0; STATS];
        f.update_stats(&mut stats, &{
            let mut s = vec![0; STATS];
            s[3] = 300;
            s
        });
        assert!(write_frame(&mut f, &mut msg, 1400, &[entity(2, 10.0), entity(5, 20.0)], 1, 7, false, &stats, 8, never));
        // The stat goes before the frame, as a long past 255.
        assert_eq!(msg[..2], [svc::UPDATESTAT as u8, 3]);
        let frame = read(&msg, &mut known);
        assert_eq!((frame.number, frame.move_sequence, frame.changed.clone()), (1, Some(7), vec![2, 5]));
        assert_eq!(known[&5].origin, [20.0, 0.0, 0.0]);
        // Frame 2: nothing changed, nothing to write.
        msg.clear();
        assert!(!write_frame(&mut f, &mut msg, 1400, &[entity(2, 10.0), entity(5, 20.0)], 1, 7, false, &stats, 8, never));
        assert!(msg.is_empty());
        // Frame 2 again: entity 5 left and 2 moved.
        assert!(write_frame(&mut f, &mut msg, 1400, &[entity(2, 12.0)], 1, 8, false, &stats, 8, never));
        let frame = read(&msg, &mut known);
        // The removal is the more urgent.
        assert_eq!(frame.changed, vec![5, 2]);
        assert!(!known[&5].active && known[&2].origin[0] == 12.0);
        // Frame 3: nothing new; the client then says frames 1 and 2 were
        // lost by acknowledging 3: everything goes again.
        msg.clear();
        assert!(write_frame(&mut f, &mut msg, 1400, &[entity(2, 12.0)], 1, 8, true, &stats, 8, never));
        let mut latest = 0;
        f.ack(&mut latest, 3, never);
        assert_eq!(latest, 3);
        msg.clear();
        assert!(write_frame(&mut f, &mut msg, 1400, &[entity(2, 12.0)], 1, 8, false, &stats, 8, never));
        let mut fresh = entframe::Entities::new();
        let mut frame = read(&msg, &mut fresh);
        frame.changed.sort();
        assert_eq!(frame.changed, vec![2, 5]);
        assert_eq!(fresh[&2].origin, [12.0, 0.0, 0.0]);
        assert_eq!(msg[..2], [svc::UPDATESTAT as u8, 3]);
    }

    #[test]
    fn the_viewer_goes_first_and_a_full_packet_waits() {
        let mut f = ClientFrames::new();
        f.grow(64);
        let states: Vec<SendEntity> = (2..60).map(|n| entity(n, n as f32 * 100.0)).collect();
        let mut msg = Vec::new();
        // Room for the header and a few updates only.
        assert!(write_frame(&mut f, &mut msg, 80, &states, 40, 0, false, &[0; STATS], 8, |_| false));
        let mut known = entframe::Entities::new();
        let frame = read(&msg, &mut known);
        assert_eq!(frame.changed[0], 40);
        assert!(frame.changed.len() < 10);
        // The rest follow in the next frames.
        let mut seen: std::collections::HashSet<u32> = frame.changed.into_iter().collect();
        for _ in 0..20 {
            msg.clear();
            if write_frame(&mut f, &mut msg, 80, &states, 40, 0, false, &[0; STATS], 8, |_| false) {
                seen.extend(read(&msg, &mut known).changed);
            }
        }
        assert_eq!(seen.len(), states.len());
    }

    #[test]
    fn string_stats_pack_four_bytes_each_and_stop_at_15() {
        let s = string_stats(b"abcdefghijklmnopqrstu");
        assert_eq!(s[0], i32::from_le_bytes(*b"abcd"));
        assert_eq!(s[3], i32::from_le_bytes(*b"mno\0"));
        // A high byte is negative and borrows from the next.
        assert_eq!(string_stats(&[0xFF, 1])[0], -1 + 256);
    }
}
