//! The engine's entity frames of protocols DP5 to DP7 (`svc_entities`,
//! `EntityFrame5_CL_ReadFrame` and `EntityState5_ReadUpdate` in
//! DarkPlacesRM's `protocol.c`).
//!
//! A frame carries its number, which the client echoes back with
//! `clc_ackframe` so the server knows which states arrived, then a list
//! of entity updates. Each update changes only the fields its bits name,
//! on top of the entity's last state; `E5_FULLUPDATE` first resets the
//! entity to the default state. The list ends with entity number 0x8000
//! (a removal of the world, which cannot happen).
//!
//! The client reads frames with [`read_frame`]; the server writes each
//! entity with [`write_update`], after [`delta_bits`] has named what
//! changed since the state the client last received.

use crate::protocol::{Protocol, Reader, Writer};
use std::collections::HashMap;

// The update bits (`E5_*`, `protocol.h`). The first byte holds bits 0-7;
// each EXTEND bit announces one more byte.
pub const FULLUPDATE: u32 = 1 << 0;
pub const ORIGIN: u32 = 1 << 1;
pub const ANGLES: u32 = 1 << 2;
pub const MODEL: u32 = 1 << 3;
pub const FRAME: u32 = 1 << 4;
pub const SKIN: u32 = 1 << 5;
pub const EFFECTS: u32 = 1 << 6;
pub const EXTEND1: u32 = 1 << 7;
pub const FLAGS: u32 = 1 << 8;
pub const ALPHA: u32 = 1 << 9;
pub const SCALE: u32 = 1 << 10;
pub const ORIGIN32: u32 = 1 << 11;
pub const ANGLES16: u32 = 1 << 12;
pub const MODEL16: u32 = 1 << 13;
pub const COLORMAP: u32 = 1 << 14;
pub const EXTEND2: u32 = 1 << 15;
pub const ATTACHMENT: u32 = 1 << 16;
pub const LIGHT: u32 = 1 << 17;
pub const GLOW: u32 = 1 << 18;
pub const EFFECTS16: u32 = 1 << 19;
pub const EFFECTS32: u32 = 1 << 20;
pub const FRAME16: u32 = 1 << 21;
pub const COLORMOD: u32 = 1 << 22;
pub const EXTEND3: u32 = 1 << 23;
pub const GLOWMOD: u32 = 1 << 24;
pub const COMPLEXANIMATION: u32 = 1 << 25;
pub const TRAILEFFECTNUM: u32 = 1 << 26;

/// Packets whose entity updates the server remembers until the client
/// acknowledges or loses them (`ENTITYFRAME5_MAXPACKETLOGS`).
pub const MAX_PACKET_LOGS: usize = 64;
/// The most entity updates in one frame (`ENTITYFRAME5_MAXSTATES`).
pub const MAX_STATES: usize = 1024;
/// Update priorities, 0 (nothing to send) to 31 (the viewer's entity)
/// (`ENTITYFRAME5_PRIORITYLEVELS`).
pub const PRIORITY_LEVELS: usize = 32;

/// `RENDER_*`: [`NetEntity::flags`], which the server derives from the
/// entity's fields (`protocol.h`).
pub mod render {
    /// Interpolated as a walking monster (`MOVETYPE_STEP`).
    pub const STEP: i32 = 1;
    pub const GLOWTRAIL: i32 = 2;
    /// Drawn relative to the view (`viewmodelforclient`).
    pub const VIEWMODEL: i32 = 4;
    /// Hidden in first person (`exteriormodeltoclient` is the viewer).
    pub const EXTERIORMODEL: i32 = 8;
    /// The origin may travel as 13-bit eighths (`EF_LOWPRECISION`).
    pub const LOWPRECISION: i32 = 16;
    pub const COLORMAPPED: i32 = 32;
    /// Frame groups or a skeleton follow (`sendcomplexanimation`).
    pub const COMPLEXANIMATION: i32 = 128;
}

/// One of the four blended frame groups of `E5_COMPLEXANIMATION`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FrameBlend {
    pub frame: i32,
    /// How long ago, in seconds, the group started playing; the engine
    /// stores `cl.time - age` as the start time. 0 for an unused group.
    pub age: f32,
    /// The group's weight, 0 to 1.
    pub lerp: f32,
}

/// An entity's networked state (`entity_state_t`, the fields DP5 to DP7
/// send). The units are the wire's: `alpha` 0-255 (255 opaque), `scale`
/// in sixteenths, `colormod` and `glowmod` in 32nds (32 is 1), `light`
/// colours ×256 and radius in units.
#[derive(Debug, Clone, PartialEq)]
pub struct NetEntity {
    /// `ACTIVE_NETWORK`: false for an entity never sent or removed.
    pub active: bool,
    pub origin: [f32; 3],
    /// Degrees.
    pub angles: [f32; 3],
    pub effects: u32,
    pub model: u32,
    pub frame: u32,
    pub skin: i32,
    pub flags: i32,
    pub alpha: i32,
    pub scale: i32,
    pub colormap: i32,
    /// `tagentity`, `tagindex`: what the entity is attached to.
    pub tag_entity: u32,
    pub tag_index: i32,
    /// Red, green, blue, radius.
    pub light: [u32; 4],
    pub light_style: i32,
    pub light_pflags: i32,
    pub glow_size: i32,
    pub glow_color: i32,
    pub colormod: [i32; 3],
    pub glowmod: [i32; 3],
    /// Set by `E5_COMPLEXANIMATION` types 0 to 3; all zero otherwise.
    pub frame_blend: [FrameBlend; 4],
    /// Set by `E5_COMPLEXANIMATION` type 4: the model and each bone's pose
    /// as 7 shorts (origin in 64ths, then a quaternion), relative to its
    /// parent.
    pub skeleton: Option<(i32, Vec<[i16; 7]>)>,
    pub trail_effect: u32,
    /// `time`: the server time of the frame that last updated it (the
    /// clock's `mtime[0]` then), seconds.
    pub time: f64,
}

impl Default for NetEntity {
    /// `defaultstate`: opaque, unscaled, glow colour 254, neutral colour
    /// and glow modulation.
    fn default() -> Self {
        Self {
            active: false,
            origin: [0.0; 3],
            angles: [0.0; 3],
            effects: 0,
            model: 0,
            frame: 0,
            skin: 0,
            flags: 0,
            alpha: 255,
            scale: 16,
            colormap: 0,
            tag_entity: 0,
            tag_index: 0,
            light: [0; 4],
            light_style: 0,
            light_pflags: 0,
            glow_size: 0,
            glow_color: 254,
            colormod: [32; 3],
            glowmod: [32; 3],
            frame_blend: [FrameBlend::default(); 4],
            skeleton: None,
            trail_effect: 0,
            time: 0.0,
        }
    }
}

/// The entities the client knows, by number (`cl.entities`).
pub type Entities = HashMap<u32, NetEntity>;

/// What one `svc_entities` carried.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    /// The frame number, to acknowledge.
    pub number: i32,
    /// `cls.servermovesequence`: the last input the server ran (DP7 only).
    pub move_sequence: Option<u32>,
    /// The numbers of the entities that changed, in order; their states
    /// are in the [`Entities`] the frame was read into. A removed entity
    /// is there in the default, inactive state.
    pub changed: Vec<u32>,
    /// The state each changed entity had before (`state_previous`), in
    /// the same order.
    pub previous: Vec<NetEntity>,
}

/// `EntityFrame5_CL_ReadFrame`: read a frame into `entities`, stamping
/// each changed state with `time` (the last server time read). Returns
/// `None` on a complex animation of an unknown type, a host error in the
/// engine; a bad read ends the list as it does there.
pub fn read_frame(r: &mut Reader, p: Protocol, entities: &mut Entities, time: f64) -> Option<Frame> {
    let number = r.long();
    let move_sequence = (p == Protocol::Dp7).then(|| r.long() as u32);
    let mut changed = Vec::new();
    let mut previous = Vec::new();
    loop {
        let n = r.ushort();
        if n == 0x8000 || r.bad {
            break;
        }
        let e = n & 0x7fff;
        let s = entities.entry(e).or_default();
        previous.push(s.clone());
        if n & 0x8000 != 0 {
            *s = NetEntity::default();
        } else {
            read_update(r, s)?;
        }
        s.time = time;
        changed.push(e);
    }
    Some(Frame { number, move_sequence, changed, previous })
}

/// `MSG_ReadAngle8i`: a signed byte in 256ths of a turn.
fn angle8(r: &mut Reader) -> f32 {
    r.char() as f32 * (360.0 / 256.0)
}

/// `EntityState5_ReadUpdate`.
fn read_update(r: &mut Reader, s: &mut NetEntity) -> Option<()> {
    let mut bits = r.byte() as u32;
    if bits & EXTEND1 != 0 {
        bits |= (r.byte() as u32) << 8;
        if bits & EXTEND2 != 0 {
            bits |= (r.byte() as u32) << 16;
            if bits & EXTEND3 != 0 {
                bits |= (r.byte() as u32) << 24;
            }
        }
    }
    if bits & FULLUPDATE != 0 {
        *s = NetEntity { active: true, ..NetEntity::default() };
    }
    if bits & FLAGS != 0 {
        s.flags = r.byte();
    }
    if bits & ORIGIN != 0 {
        for c in &mut s.origin {
            // MSG_ReadCoord32f, or MSG_ReadCoord13i: eighths of a unit.
            *c = if bits & ORIGIN32 != 0 { r.float() } else { r.short() as f32 * (1.0 / 8.0) };
        }
    }
    if bits & ANGLES != 0 {
        for a in &mut s.angles {
            *a = if bits & ANGLES16 != 0 { r.angle16() } else { angle8(r) };
        }
    }
    if bits & MODEL != 0 {
        s.model = if bits & MODEL16 != 0 { r.ushort() } else { r.byte() as u32 };
    }
    if bits & FRAME != 0 {
        s.frame = if bits & FRAME16 != 0 { r.ushort() } else { r.byte() as u32 };
    }
    if bits & SKIN != 0 {
        s.skin = r.byte();
    }
    if bits & EFFECTS != 0 {
        s.effects = if bits & EFFECTS32 != 0 {
            r.long() as u32
        } else if bits & EFFECTS16 != 0 {
            r.ushort()
        } else {
            r.byte() as u32
        };
    }
    if bits & ALPHA != 0 {
        s.alpha = r.byte();
    }
    if bits & SCALE != 0 {
        s.scale = r.byte();
    }
    if bits & COLORMAP != 0 {
        s.colormap = r.byte();
    }
    if bits & ATTACHMENT != 0 {
        s.tag_entity = r.ushort();
        s.tag_index = r.byte();
    }
    if bits & LIGHT != 0 {
        for l in &mut s.light {
            *l = r.ushort();
        }
        s.light_style = r.byte();
        s.light_pflags = r.byte();
    }
    if bits & GLOW != 0 {
        s.glow_size = r.byte();
        s.glow_color = r.byte();
    }
    if bits & COLORMOD != 0 {
        for c in &mut s.colormod {
            *c = r.byte();
        }
    }
    if bits & GLOWMOD != 0 {
        for c in &mut s.glowmod {
            *c = r.byte();
        }
    }
    if bits & COMPLEXANIMATION != 0 {
        match r.byte() {
            // Types 0 to 3 blend 1 to 4 frame groups: the frames, then
            // their ages in milliseconds, then (past one group) weights.
            t @ 0..=3 => {
                let n = t as usize + 1;
                let mut blend = [FrameBlend::default(); 4];
                for b in &mut blend[..n] {
                    b.frame = r.short();
                }
                for b in &mut blend[..n] {
                    b.age = r.ushort() as f32 * (1.0 / 1000.0);
                }
                if n == 1 {
                    blend[0].lerp = 1.0;
                } else {
                    for b in &mut blend[..n] {
                        b.lerp = r.byte() as f32 * (1.0 / 255.0);
                    }
                }
                s.frame_blend = blend;
            }
            4 => {
                // The engine also checks the bone count against the
                // model's ("model has different number of bones"); the
                // models are not loaded here.
                let model = r.short();
                let bones = r.byte().max(0) as usize;
                let mut poses = Vec::with_capacity(bones);
                for _ in 0..bones {
                    let mut pose = [0i16; 7];
                    for v in &mut pose {
                        *v = r.short() as i16;
                    }
                    poses.push(pose);
                }
                s.skeleton = Some((model, poses));
            }
            // "E5_COMPLEXANIMATION: Parse error - unknown type".
            _ => return None,
        }
    }
    if bits & TRAILEFFECTNUM != 0 {
        s.trail_effect = r.ushort();
    }
    Some(())
}

/// `EntityState5_DeltaBits`: the update bits naming what differs from
/// `o` (what the client has) to `n`. A state that comes or goes is a full
/// update; size bits (`ORIGIN32`, `MODEL16`...) are added by
/// [`write_update`].
pub fn delta_bits(o: &NetEntity, n: &NetEntity) -> u32 {
    if !n.active {
        return if o.active { FULLUPDATE } else { 0 };
    }
    let mut bits = 0;
    let mut set = |changed: bool, bit: u32| {
        if changed {
            bits |= bit;
        }
    };
    set(!o.active, FULLUPDATE);
    set(o.origin != n.origin, ORIGIN);
    set(o.angles != n.angles, ANGLES);
    set(o.model != n.model, MODEL);
    set(o.frame != n.frame, FRAME);
    set(o.skin != n.skin, SKIN);
    set(o.effects != n.effects, EFFECTS);
    set(o.flags != n.flags, FLAGS);
    set(o.alpha != n.alpha, ALPHA);
    set(o.scale != n.scale, SCALE);
    set(o.colormap != n.colormap, COLORMAP);
    set(o.tag_entity != n.tag_entity || o.tag_index != n.tag_index, ATTACHMENT);
    set(o.light != n.light || o.light_style != n.light_style || o.light_pflags != n.light_pflags, LIGHT);
    set(o.glow_size != n.glow_size || o.glow_color != n.glow_color, GLOW);
    set(o.colormod != n.colormod, COLORMOD);
    set(o.glowmod != n.glowmod, GLOWMOD);
    if n.flags & render::COMPLEXANIMATION != 0 {
        // A skeleton that comes, goes or moves, else other frame groups.
        let changed = match (&o.skeleton, &n.skeleton) {
            (None, None) => o.frame_blend != n.frame_blend,
            (Some(a), Some(b)) => a != b || o.model != n.model,
            _ => true,
        };
        set(changed, COMPLEXANIMATION);
    }
    set(o.trail_effect != n.trail_effect, TRAILEFFECTNUM);
    bits
}

/// `MSG_WriteCoord13i` and `MSG_WriteAngle8i`: rounded half away from
/// zero, as the engine does.
fn round_away(x: f64) -> i32 {
    if x >= 0.0 { (x + 0.5) as i32 } else { (x - 0.5) as i32 }
}

/// `EntityState5_WriteUpdate`: entity `number`'s update with the fields
/// `changed` names (from [`delta_bits`]), or its removal (2 bytes) when
/// `s` is inactive. The engine adds the size bits here: a 32-bit float
/// origin unless the entity is `RENDER_LOWPRECISION` and within ±4096
/// units, or `precise` (a player, an attached, view or exterior model);
/// 16-bit angles unless low precision; 16-bit model and frame numbers
/// past 255; effects in 1, 2 or 4 bytes. Frame-group ages are written in
/// milliseconds as they are (`anim_reducetime` would shorten them past
/// 65.535 s for a looping animation; the models' frame rates are not
/// known here).
pub fn write_update(w: &mut Writer, number: u32, s: &NetEntity, changed: u32, precise: bool) {
    if !s.active {
        w.short((number | 0x8000) as i32);
        return;
    }
    let mut bits = changed;
    let in_range = |c: f32| c > -4096.0625 && c < 4095.9375;
    if bits & ORIGIN != 0 && (s.flags & render::LOWPRECISION == 0 || precise || !s.origin.iter().all(|&c| in_range(c))) {
        bits |= ORIGIN32;
    }
    if bits & ANGLES != 0 && s.flags & render::LOWPRECISION == 0 {
        bits |= ANGLES16;
    }
    if bits & MODEL != 0 && s.model >= 256 {
        bits |= MODEL16;
    }
    if bits & FRAME != 0 && s.frame >= 256 {
        bits |= FRAME16;
    }
    if bits & EFFECTS != 0 {
        if s.effects & 0xFFFF_0000 != 0 {
            bits |= EFFECTS32;
        } else if s.effects & 0xFFFF_FF00 != 0 {
            bits |= EFFECTS16;
        }
    }
    if bits >= 1 << 8 {
        bits |= EXTEND1;
    }
    if bits >= 1 << 16 {
        bits |= EXTEND2;
    }
    if bits >= 1 << 24 {
        bits |= EXTEND3;
    }
    w.short(number as i32);
    w.byte((bits & 0xFF) as i32);
    for (extend, shift) in [(EXTEND1, 8), (EXTEND2, 16), (EXTEND3, 24)] {
        if bits & extend != 0 {
            w.byte(((bits >> shift) & 0xFF) as i32);
        }
    }
    if bits & FLAGS != 0 {
        w.byte(s.flags);
    }
    if bits & ORIGIN != 0 {
        for c in s.origin {
            if bits & ORIGIN32 != 0 {
                w.float(c);
            } else {
                w.short(round_away(f64::from(c) * 8.0));
            }
        }
    }
    if bits & ANGLES != 0 {
        for a in s.angles {
            if bits & ANGLES16 != 0 {
                w.angle16(a);
            } else {
                w.byte(round_away(f64::from(a) * (256.0 / 360.0)) & 255);
            }
        }
    }
    if bits & MODEL != 0 {
        if bits & MODEL16 != 0 { w.short(s.model as i32) } else { w.byte(s.model as i32) }
    }
    if bits & FRAME != 0 {
        if bits & FRAME16 != 0 { w.short(s.frame as i32) } else { w.byte(s.frame as i32) }
    }
    if bits & SKIN != 0 {
        w.byte(s.skin);
    }
    if bits & EFFECTS != 0 {
        if bits & EFFECTS32 != 0 {
            w.long(s.effects as i32);
        } else if bits & EFFECTS16 != 0 {
            w.short(s.effects as i32);
        } else {
            w.byte(s.effects as i32);
        }
    }
    if bits & ALPHA != 0 {
        w.byte(s.alpha);
    }
    if bits & SCALE != 0 {
        w.byte(s.scale);
    }
    if bits & COLORMAP != 0 {
        w.byte(s.colormap);
    }
    if bits & ATTACHMENT != 0 {
        w.short(s.tag_entity as i32);
        w.byte(s.tag_index);
    }
    if bits & LIGHT != 0 {
        for l in s.light {
            w.short(l as i32);
        }
        w.byte(s.light_style);
        w.byte(s.light_pflags);
    }
    if bits & GLOW != 0 {
        w.byte(s.glow_size);
        w.byte(s.glow_color);
    }
    if bits & COLORMOD != 0 {
        for c in s.colormod {
            w.byte(c);
        }
    }
    if bits & GLOWMOD != 0 {
        for c in s.glowmod {
            w.byte(c);
        }
    }
    if bits & COMPLEXANIMATION != 0 {
        match &s.skeleton {
            Some((model, poses)) => {
                w.byte(4);
                w.short(*model);
                w.byte(poses.len() as i32);
                for pose in poses {
                    for &v in pose {
                        w.short(i32::from(v));
                    }
                }
            }
            None => {
                // The highest group with a weight sets the type; one
                // group sends no weight.
                let n = (1..4).rev().find(|&i| s.frame_blend[i].lerp > 0.0).unwrap_or(0) + 1;
                w.byte(n as i32 - 1);
                for b in &s.frame_blend[..n] {
                    w.short(b.frame);
                }
                for b in &s.frame_blend[..n] {
                    w.short((f64::from(b.age.max(0.0)) * 1000.0) as i32);
                }
                if n > 1 {
                    for b in &s.frame_blend[..n] {
                        w.byte((b.lerp * 255.0) as i32);
                    }
                }
            }
        }
    }
    if bits & TRAILEFFECTNUM != 0 {
        w.short(s.trail_effect as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_change_only_their_fields_and_the_list_ends_at_0x8000() {
        let mut w = Writer::default();
        w.long(42); // frame
        w.long(7); // move sequence
        // Entity 3: a full update with a 13-bit origin, 8-bit angles and
        // a model, then 16-bit effects through the second byte.
        w.short(3);
        w.byte((FULLUPDATE | ORIGIN | ANGLES | MODEL | EFFECTS | EXTEND1) as i32);
        w.byte(((EXTEND2 | ALPHA) >> 8) as i32);
        w.byte((EFFECTS16 >> 16) as i32);
        w.short(80); // 10 units
        w.short(-8);
        w.short(4);
        w.byte(64); // 90 degrees
        w.byte(-64i32 & 0xff);
        w.byte(0);
        w.byte(5);
        w.short(0x1234);
        w.byte(128);
        // Entity 3 again: a float origin alone, keeping the rest.
        w.short(3);
        w.byte((ORIGIN | EXTEND1) as i32);
        w.byte((ORIGIN32 >> 8) as i32);
        for c in [1.5, 2.5, 3.5] {
            w.float(c);
        }
        // Entity 9 leaves.
        w.short(0x8000 | 9);
        w.short(0x8000);
        let mut entities = Entities::new();
        entities.insert(9, NetEntity { active: true, model: 2, ..NetEntity::default() });
        let mut r = Reader::new(&w.0);
        let f = read_frame(&mut r, Protocol::Dp7, &mut entities, 0.0).unwrap();
        assert!(r.done() && !r.bad);
        assert_eq!((f.number, f.move_sequence, f.changed), (42, Some(7), vec![3, 3, 9]));
        assert!(!f.previous[0].active && f.previous[1].active && f.previous[2].model == 2);
        let e = &entities[&3];
        assert!(e.active);
        assert_eq!((e.origin, e.angles), ([1.5, 2.5, 3.5], [90.0, -90.0, 0.0]));
        assert_eq!((e.model, e.effects, e.alpha, e.scale, e.glow_color), (5, 0x1234, 128, 16, 254));
        assert!(!entities[&9].active && entities[&9].model == 0);
    }

    #[test]
    fn a_two_group_blend_reads_frames_ages_then_weights() {
        let mut w = Writer::default();
        w.long(1);
        w.short(4);
        w.byte((FULLUPDATE | EXTEND1) as i32);
        w.byte((EXTEND2 >> 8) as i32);
        w.byte((EXTEND3 >> 16) as i32);
        w.byte(((COMPLEXANIMATION | TRAILEFFECTNUM) >> 24) as i32);
        w.byte(1);
        w.short(10);
        w.short(11);
        w.short(500);
        w.short(250);
        w.byte(255);
        w.byte(0);
        w.short(33);
        w.short(0x8000);
        let mut entities = Entities::new();
        let mut r = Reader::new(&w.0);
        // DP6 sends no move sequence.
        let f = read_frame(&mut r, Protocol::Dp6, &mut entities, 0.0).unwrap();
        assert!(r.done() && f.move_sequence.is_none());
        let e = &entities[&4];
        assert_eq!(e.frame_blend[0], FrameBlend { frame: 10, age: 0.5, lerp: 1.0 });
        assert_eq!(e.frame_blend[1], FrameBlend { frame: 11, age: 0.25, lerp: 0.0 });
        assert_eq!(e.trail_effect, 33);
        // An unknown animation type stops the reading.
        let mut r = Reader::new(&[0, 0, 0, 0, 1, 0, 0x81, 0x80, 0x80, 0x02, 9]);
        assert_eq!(read_frame(&mut r, Protocol::Dp6, &mut Entities::new(), 0.0), None);
    }

    #[test]
    fn written_updates_read_back_and_removals_take_two_bytes() {
        let mut moved = NetEntity {
            active: true,
            origin: [5000.0, -12.25, 3.0],
            angles: [0.0, 90.0, -45.0],
            model: 300,
            frame: 2,
            effects: 0x0001_0000,
            alpha: 128,
            tag_entity: 1,
            tag_index: 3,
            light: [256, 128, 0, 200],
            colormod: [64, 32, 0],
            trail_effect: 7,
            ..NetEntity::default()
        };
        let low = NetEntity { active: true, origin: [10.0, -20.5, 3.0], angles: [0.0, 90.0, 0.0], flags: render::LOWPRECISION, ..NetEntity::default() };
        moved.flags = render::COMPLEXANIMATION;
        moved.frame_blend[0] = FrameBlend { frame: 4, age: 0.5, lerp: 0.6 };
        moved.frame_blend[1] = FrameBlend { frame: 5, age: 0.25, lerp: 0.4 };
        let mut w = Writer::default();
        w.long(9);
        w.long(3);
        let base = NetEntity::default();
        for (n, s) in [(2, &moved), (3, &low)] {
            write_update(&mut w, n, s, FULLUPDATE | delta_bits(&base, s), false);
        }
        let start = w.0.len();
        write_update(&mut w, 4, &NetEntity::default(), FULLUPDATE, false);
        assert_eq!(w.0.len() - start, 2);
        w.short(0x8000);
        let mut entities = Entities::new();
        entities.insert(4, NetEntity { active: true, ..NetEntity::default() });
        let mut r = Reader::new(&w.0);
        let f = read_frame(&mut r, Protocol::Dp7, &mut entities, 0.0).unwrap();
        assert!(r.done() && !r.bad);
        assert_eq!(f.changed, vec![2, 3, 4]);
        let got = &entities[&2];
        assert_eq!((got.origin, got.model, got.effects, got.trail_effect), (moved.origin, 300, 0x0001_0000, 7));
        assert_eq!((got.tag_entity, got.tag_index, got.light, got.colormod), (1, 3, moved.light, moved.colormod));
        assert!((got.angles[2] + 45.0).abs() < 0.01);
        assert_eq!((got.frame_blend[1].frame, got.frame_blend[1].age), (5, 0.25));
        assert!((got.frame_blend[0].lerp - 0.6).abs() < 0.01);
        // Low precision: eighths of a unit and 8-bit angles.
        assert_eq!((entities[&3].origin, entities[&3].angles[1]), ([10.0, -20.5, 3.0], 90.0));
        assert!(!entities[&4].active);
        // Nothing changed, nothing to send; a removal is a full update.
        assert_eq!(delta_bits(&moved, &moved), 0);
        assert_eq!(delta_bits(&moved, &NetEntity::default()), FULLUPDATE);
    }
}
