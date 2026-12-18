//! Traces through the world and the entities (`SV_TraceBox`,
//! `SV_PointSuperContents` in `sv_phys.c`), on the collision code the
//! viewer uses too (`rexuiz_assets::collision`).
//!
//! Masks and contents are DarkPlaces' supercontents
//! ([`supercontents`], the QuakeC's `DPCONTENTS_*`). Every linked entity
//! is tested: DarkPlacesRM first narrows them with its area grid, which
//! gives the same result.

use rexuiz_assets::collision::{Collision, Trace, supercontents, trace_box};

use rexuiz_assets::math::{self, Vec3};
use crate::server::{Engine, solid};
use crate::vm::Vm;

/// `MOVE_*`: what a trace hits.
pub mod kind {
    pub const NORMAL: i32 = 0;
    pub const NOMONSTERS: i32 = 1;
    pub const MISSILE: i32 = 2;
    pub const WORLDONLY: i32 = 3;
    pub const HITMODEL: i32 = 4;
}

/// `FL_MONSTER`.
const FL_MONSTER: i32 = 32;

/// A trace's result (`trace_t`), for the `trace_*` globals. The trace's
/// `contents` are supercontents.
#[derive(Debug, Clone, Copy)]
pub struct TraceResult {
    pub trace: Trace,
    /// What was hit: an entity (0 the world), or none.
    pub ent: Option<u32>,
    /// What the start point is in (`trace_dpstartcontents`).
    pub start_contents: i32,
    /// The box started in the world's solid (`worldstartsolid`).
    pub world_start_solid: bool,
    /// The box started in the world's or a brush entity's solid
    /// (`bmodelstartsolid`).
    pub bmodel_start_solid: bool,
}

impl TraceResult {
    /// Nothing hit on the way to `end`.
    pub fn miss(end: Vec3) -> Self {
        Self { trace: Trace::miss(end), ent: None, start_contents: 0, world_start_solid: false, bmodel_start_solid: false }
    }
}

impl Engine {
    /// `SV_GenericHitSuperContentsMask`: what `pass` collides with.
    pub fn hit_mask(&self, vm: &Vm, pass: u32) -> i32 {
        use supercontents::*;
        if pass == 0 {
            return SOLID | BODY | CORPSE;
        }
        let f = self.fields;
        let mask = vm.field_float(pass, f.dphitcontentsmask) as i32;
        if mask != 0 {
            return mask;
        }
        match vm.field_float(pass, f.solid) {
            solid::SLIDEBOX if (vm.field_float(pass, f.flags) as i32) & FL_MONSTER != 0 => SOLID | BODY | MONSTERCLIP,
            solid::SLIDEBOX => SOLID | BODY | PLAYERCLIP,
            solid::CORPSE | solid::TRIGGER => SOLID | BODY,
            _ => SOLID | BODY | CORPSE,
        }
    }

    /// `SV_TraceSkip`: whether a trace for `pass` goes through `touch`
    /// (itself, its owner or what it owns, its clip group, and
    /// `existsonlyfor`).
    fn trace_skip(&self, vm: &Vm, pass: u32, owner: i32, touch: u32, clipgroup: i32) -> bool {
        let f = self.fields;
        if pass == touch || owner == touch as i32 || vm.field_int(touch, f.owner) == pass as i32 {
            return true;
        }
        if clipgroup != 0 && clipgroup == vm.field_float(touch, f.clipgroup) as i32 {
            return true;
        }
        let pass_only = vm.field_int(pass, f.existsonlyfor);
        let touch_only = vm.field_int(touch, f.existsonlyfor);
        if touch_only != 0 && touch_only != pass as i32 && touch_only != pass_only && touch_only != vm.field_int(pass, f.owner) {
            return true;
        }
        pass_only != 0 && pass_only != touch as i32 && pass_only != touch_only && pass_only != vm.field_int(touch, f.owner)
    }

    /// The brushes of entity `n`'s model, if it is a brush model.
    pub(crate) fn brush_of(&self, vm: &Vm, n: u32) -> Option<&Collision> {
        let index = vm.field_float(n, self.fields.modelindex).max(0.0) as usize;
        let brush = self.models.get(index)?.brush?;
        let world = self.world.as_ref()?;
        if brush == 0 { Some(&world.collision) } else { world.submodels.get(brush) }
    }

    /// `SV_TraceBox`: move the box `mins..maxs` from `start` to `end` for
    /// entity `pass` (0: none), stopping at what `mask` hits; `kind` is a
    /// [`kind`] value.
    #[allow(clippy::too_many_arguments)]
    pub fn trace(&self, vm: &Vm, start: Vec3, mins: Vec3, maxs: Vec3, end: Vec3, kind: i32, pass: u32, mask: i32) -> TraceResult {
        let f = self.fields;
        let keep = |native: i32| supercontents::from_map(native) & mask != 0;
        let start_contents = self.point_contents(vm, start);
        let Some(world) = self.world.as_ref() else { return TraceResult { start_contents, ..TraceResult::miss(end) } };
        let mut trace = world.collision.trace_filtered(start, end, mins, maxs, keep);
        trace.contents = supercontents::from_map(trace.contents);
        let mut out = TraceResult { trace, ent: trace.hit().then_some(0), start_contents, world_start_solid: trace.start_solid, bmodel_start_solid: trace.start_solid };
        if kind == kind::WORLDONLY {
            return out;
        }
        // Missiles are 15 units wider against monsters.
        let (mut mins2, mut maxs2) = (mins, maxs);
        if kind == kind::MISSILE {
            mins2 = math::sub(mins2, [15.0; 3]);
            maxs2 = math::add(maxs2, [15.0; 3]);
        }
        let point = mins == maxs;
        let reach = out.trace.end;
        let lo: Vec3 = std::array::from_fn(|i| start[i].min(reach[i]) + mins[i].min(mins2[i]) - 1.0);
        let hi: Vec3 = std::array::from_fn(|i| start[i].max(reach[i]) + maxs[i].max(maxs2[i]) + 1.0);
        let owner = if pass != 0 { vm.field_int(pass, f.owner) } else { 0 };
        let clipgroup = if pass != 0 { vm.field_float(pass, f.clipgroup) as i32 } else { 0 };
        for touch in 1..self.num_edicts {
            let e = &self.edicts[touch as usize];
            if e.free || !e.linked || (0..3).any(|i| e.absmax[i] < lo[i] || e.absmin[i] > hi[i]) {
                continue;
            }
            let touch_solid = vm.field_float(touch, f.solid);
            if touch_solid < solid::BBOX || (kind == kind::NOMONSTERS && touch_solid != solid::BSP) {
                continue;
            }
            let monster = (vm.field_float(touch, f.flags) as i32) & FL_MONSTER != 0;
            if pass != 0 {
                if self.trace_skip(vm, pass, owner, touch, clipgroup) {
                    continue;
                }
                if point && vm.field_vector(touch, f.mins) == vm.field_vector(touch, f.maxs) && (kind != kind::MISSILE || !monster) {
                    continue;
                }
            }
            let (bmins, bmaxs) = if kind == kind::MISSILE && monster { (mins2, maxs2) } else { (mins, maxs) };
            let origin = vm.field_vector(touch, f.origin);
            let brush = if touch_solid == solid::BSP || kind == kind::HITMODEL { self.brush_of(vm, touch) } else { None };
            let t = match brush {
                Some(c) => {
                    let mut t = c.trace_placed(origin, vm.field_vector(touch, f.angles), start, end, bmins, bmaxs, keep);
                    t.contents = supercontents::from_map(t.contents);
                    out.bmodel_start_solid |= t.start_solid;
                    t
                }
                None => {
                    let body = if touch_solid == solid::CORPSE { supercontents::CORPSE } else { supercontents::BODY };
                    if body & mask == 0 {
                        continue;
                    }
                    let (emins, emaxs) = (math::add(origin, vm.field_vector(touch, f.mins)), math::add(origin, vm.field_vector(touch, f.maxs)));
                    trace_box(emins, emaxs, body, start, end, bmins, bmaxs)
                }
            };
            if out.trace.combine(&t) {
                out.ent = Some(touch);
            }
        }
        out
    }

    /// `SV_PointSuperContents`: the world's contents at `point`, and those
    /// of the brush entities (`SOLID_BSP`) containing it.
    pub fn point_contents(&self, vm: &Vm, point: Vec3) -> i32 {
        let Some(world) = self.world.as_ref() else { return 0 };
        let mut c = supercontents::from_map(world.collision.point_contents(point));
        let f = self.fields;
        for n in 1..self.num_edicts {
            let e = &self.edicts[n as usize];
            if e.free || !e.linked || (0..3).any(|i| point[i] < e.absmin[i] || point[i] > e.absmax[i]) || vm.field_float(n, f.solid) != solid::BSP {
                continue;
            }
            if let Some(m) = self.brush_of(vm, n) {
                let inside = m.point_contents_placed(vm.field_vector(n, f.origin), vm.field_vector(n, f.angles), point);
                if inside != 0 {
                    c |= supercontents::from_map(inside);
                }
            }
        }
        c
    }
}
