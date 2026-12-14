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

use crate::client::{Protocol, Reader};
use std::collections::HashMap;

// The update bits (`E5_*`, `protocol.h`). The first byte holds bits 0-7;
// each EXTEND bit announces one more byte.
const FULLUPDATE: u32 = 1 << 0;
const ORIGIN: u32 = 1 << 1;
const ANGLES: u32 = 1 << 2;
const MODEL: u32 = 1 << 3;
const FRAME: u32 = 1 << 4;
const SKIN: u32 = 1 << 5;
const EFFECTS: u32 = 1 << 6;
const EXTEND1: u32 = 1 << 7;
const FLAGS: u32 = 1 << 8;
const ALPHA: u32 = 1 << 9;
const SCALE: u32 = 1 << 10;
const ORIGIN32: u32 = 1 << 11;
const ANGLES16: u32 = 1 << 12;
const MODEL16: u32 = 1 << 13;
const COLORMAP: u32 = 1 << 14;
const EXTEND2: u32 = 1 << 15;
const ATTACHMENT: u32 = 1 << 16;
const LIGHT: u32 = 1 << 17;
const GLOW: u32 = 1 << 18;
const EFFECTS16: u32 = 1 << 19;
const EFFECTS32: u32 = 1 << 20;
const FRAME16: u32 = 1 << 21;
const COLORMOD: u32 = 1 << 22;
const EXTEND3: u32 = 1 << 23;
const GLOWMOD: u32 = 1 << 24;
const COMPLEXANIMATION: u32 = 1 << 25;
const TRAILEFFECTNUM: u32 = 1 << 26;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::Writer;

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
}
