//! The server side of the player physics (`server/physics.qc`): the
//! physics settings and state sent to each client, switched by
//! `sv_rust_physics_send`.

use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun};
use rexuiz_game::quakec::{bitand, bitor};

/// The coordinates of the settings block (`sf & 1`), in the order sent.
const SETTINGS: usize = 7;
/// The switches of the first switch word with their bits (the other
/// bits: `g_dodging` 64, `g_dodging_frozen` 128, `g_cpmdoublejump`
/// 32768, `g_physics_fixed` 131072, the pogo stick 4 and the engine
/// cvars).
const SWITCHES: usize = 34;
const SWITCH_BITS: [f32; 15] = [1.0, 2.0, 8.0, 16.0, 32.0, 256.0, 1024.0, 2048.0, 4096.0, 16384.0, 65536.0, 262144.0, 2097152.0, 4194304.0, 8388608.0];
/// The second switch word's switches (bits 1, 4, 8, 16, 32, 64, 128;
/// bit 2 is the engine's `collision_surfaceflagsmerge`).
const SWITCHES2: usize = 49;
const SWITCH2_BITS: [f32; 7] = [1.0, 4.0, 8.0, 16.0, 32.0, 64.0, 128.0];

/// `physics_send(to, sf)` (`server/physics.qc`), the network send of a
/// client's physics entity (`player_physic`, its `owner` the client):
/// `NET_CSQC_PHYSICS`, then the flags `sf` (only bits 1 settings, 2
/// sizes, 4 state kept) with the client's state bits (16 the spectated
/// player on ground, 8 a player, 32 on a ladder, 128 a ladder normal,
/// 64 in a `func_water`, 256 crouched, 512 a speed modifier, 1024 not
/// walking, 2048 own gravity, 4096 teleported, 8192 wall jumped, 32768
/// on a moving BSP, 16384 a second byte follows: 1 skimming, 2 CPM
/// double jump, 4 dodging keys, 8 fixed physics, 16 no friction). The
/// settings: the movement cvars, two switch words, then each optional
/// feature's settings; the sizes; the state: origin, velocity (the
/// spectated player's for a spectator, whose speed modifier it copies),
/// flags and each flagged value. Returns `TRUE`. Switched by
/// `sv_rust_physics_send`.
pub(super) const PHYSICS_SEND: Rule = Rule {
    function: "physics_send",
    cvar: "sv_rust_physics_send",
    code: 0x4c33d0a69115efcc,
    parms: &[1, 1],
    returns: 1,
    fields: &[
        "owner",
        "clientcamera",
        "flags",
        "velocity",
        "last_maxspeedmod",
        "classname",
        "last_physics_ladder",
        "ladder_normal",
        "ladder_entity",
        "crouch",
        "movetype",
        "gravity",
        "teleport_time",
        "lastwj",
        "last_dodging_time",
        "last_FORWARD_KEY_time",
        "last_BACKWARD_KEY_time",
        "last_LEFT_KEY_time",
        "last_RIGHT_KEY_time",
        "groundentity",
        "solid",
        "skimming_time",
        "cpmdoublejump",
        "physics_nofriction_time",
        "client_flags",
        "crouch_mins",
        "crouch_maxs",
        "stand_mins",
        "stand_maxs",
        "crouch_view_ofs",
        "stand_view_ofs",
        "origin",
        "speed",
        "watertype",
        "maxs",
        "frametime_accumulator",
        "effects",
        "angles",
    ],
    globals: &[
        "self",
        "MSG_ENTITY",
        "time",
        "g_dodging",
        "g_dodging_frozen",
        "g_cpmdoublejump",
        "g_physics_fixed",
        // SETTINGS
        "sv_stepheight",
        "g_stepairslowdown",
        "sv_gravity",
        "sv_maxairspeed",
        "sv_maxspeed",
        "sv_friction",
        "sv_accelerate",
        "sv_airaccelerate",
        "sv_airaccel_sideways_friction",
        "sv_airaccel_qw",
        "sv_stopspeed",
        "sv_airstopaccelerate",
        "sv_airstrafeaccelerate",
        "sv_maxairstrafespeed",
        "sv_aircontrol",
        "sv_warsowbunny_turnaccel",
        "sv_warsowbunny_airforwardaccel",
        "sv_warsowbunny_accel",
        "sv_warsowbunny_topspeed",
        "sv_warsowbunny_backtosideratio",
        "sv_jumpvelocity",
        "sv_waterjumpvelocity",
        "g_skimming_time",
        "g_waterfriction",
        "g_wateraccelerate",
        "g_maxwaterspeed",
        "sv_pogostick",
        // SWITCHES
        "g_velocity_rounding",
        "g_slicksurfaces_allowjump",
        "sv_disable_crouch",
        "sv_gameplayfix_q2airaccelerate",
        "g_walljump",
        "g_playerclip_collisions",
        "g_q2doublejump",
        "g_doublejump_nopogostick",
        "g_slicksurfaces_levitation",
        "g_jumpvelocity_nodecrease",
        "g_jumpvelocity_noincrease",
        "g_adjust_view_offset",
        "g_sideview",
        "g_topview",
        "g_doublejump",
        // SWITCHES2
        "g_overbounce",
        "g_climb",
        "g_walk_align_to_ground",
        "g_nofriction_cpm_hacks",
        "g_steponskydamage",
        "g_steponslope",
        "g_waterfriction_use_waterlevel",
        // 56: wall jump
        "g_walljump_delay",
        "g_walljump_delay_other_plane",
        "g_walljump_force",
        "g_walljump_velocity_xy_factor",
        "g_walljump_velocity_z_factor",
        "g_walljump_velocity_reflection",
        "g_walljump_other_plane_cos",
        // 63: dodging
        "g_dodging_horiz_speed",
        "g_dodging_up_speed",
        "g_dodging_delay",
        "g_dodging_frozen_delay",
        "g_dodging_frozen_factor",
        // 68
        "g_sideview_up",
        "g_topview_angles",
        "g_climb_height",
        "g_climb_speed",
        "g_doublejump_speed",
    ],
    calls: &["vm_WriteByte", "vm_WriteShort", "vm_WriteCoord", "physics_abilities_start", "physics_abilities_end", "cvar", "net_write_vector", "physics_jump_velocity_mod", "vm_num_for_edict"],
    strings: &["func_water", "player", "mod_q3bsp_curves_collisions", "mod_collision_bih", "collision_triangle_directional", "collision_surfaceflagsmerge"],
    run: RuleRun::Acts(|env, a| {
        const F_OWNER: usize = 0;
        const F_CAMERA: usize = 1;
        const F_FLAGS: usize = 2;
        const F_VELOCITY: usize = 3;
        const F_SPEEDMOD: usize = 4;
        const F_CLASSNAME: usize = 5;
        const F_LADDER: usize = 6;
        const F_LADDER_NORMAL: usize = 7;
        const F_LADDER_ENTITY: usize = 8;
        const F_CROUCH: usize = 9;
        const F_MOVETYPE: usize = 10;
        const F_GRAVITY: usize = 11;
        const F_TELEPORT_TIME: usize = 12;
        const F_LASTWJ: usize = 13;
        const F_DODGE_TIMES: usize = 14;
        const F_GROUND: usize = 19;
        const F_SOLID: usize = 20;
        const F_SKIMMING: usize = 21;
        const F_CPMDOUBLEJUMP: usize = 22;
        const F_NOFRICTION: usize = 23;
        const F_CLIENT_FLAGS: usize = 24;
        const F_SIZES: usize = 25;
        const F_ORIGIN: usize = 31;
        const F_SPEED: usize = 32;
        const F_WATERTYPE: usize = 33;
        const F_MAXS: usize = 34;
        const F_ACCUMULATOR: usize = 35;
        const F_EFFECTS: usize = 36;
        const F_ANGLES: usize = 37;
        const G_SELF: usize = 0;
        const G_MSG: usize = 1;
        const G_TIME: usize = 2;
        const G_DODGING: usize = 3;
        const G_DODGING_FROZEN: usize = 4;
        const G_CPM: usize = 5;
        const G_FIXED: usize = 6;
        const G_POGO: usize = 33;
        const G_WALLJUMP: usize = 38;
        const G_SIDEVIEW: usize = 46;
        const G_TOPVIEW: usize = 47;
        const G_DOUBLEJUMP: usize = 48;
        const G_CLIMB: usize = 50;
        const G_WALLJUMP_SETTINGS: usize = 56;
        const G_DODGING_SETTINGS: usize = 63;
        const G_SIDEVIEW_UP: usize = 68;
        const G_TOPVIEW_ANGLES: usize = 69;
        const G_CLIMB_SETTINGS: usize = 70;
        const G_DOUBLEJUMP_SPEED: usize = 72;
        const C_BYTE: usize = 0;
        const C_SHORT: usize = 1;
        const C_COORD: usize = 2;
        const C_CVAR: usize = 5;
        const C_VECTOR: usize = 6;
        /// `NET_CSQC_PHYSICS`, `FLAG_ONGROUND`, `FLAG_ONGROUND_OR_SLICK`,
        /// `VM_MOVETYPE_QCWALK`, `VM_MOVETYPE_NONE`, `VM_SOLID_BSP`,
        /// `CLIENT_FLAG_NOPOGOSTICK`, `VM_EF_TELEPORT_BIT`: constants the
        /// program folds.
        const NET_CSQC_PHYSICS: f32 = 17.0;
        const FLAG_ONGROUND: i32 = 512;
        const FLAG_ONGROUND_OR_SLICK: i32 = 524800;
        const MOVETYPE_QCWALK: f32 = 128.0;
        const MOVETYPE_NONE: f32 = 0.0;
        const SOLID_BSP: f32 = 4.0;
        const NOPOGOSTICK: i32 = 64;
        const EF_TELEPORT_BIT: i32 = 2097152;
        fn write(env: &mut RuleEnv, how: usize, v: f32) -> anyhow::Result<()> {
            let msg = [env.global(G_MSG), 0, 0];
            env.call(how, &[msg, arg(v)])?;
            Ok(())
        }
        fn write_vector(env: &mut RuleEnv, v: [u32; 3]) -> anyhow::Result<()> {
            let msg = [env.global(G_MSG), 0, 0];
            env.call(C_VECTOR, &[msg, v])?;
            Ok(())
        }
        fn cvar(env: &mut RuleEnv, name: usize) -> anyhow::Result<f32> {
            Ok(f32::from_bits(env.call(C_CVAR, &[env.string(name)])?[0]))
        }
        // `a || b` as the program reads it (`g_dodging || g_dodging_frozen`).
        let dodging = |env: &RuleEnv| env.global_true(G_DODGING) || env.global_true(G_DODGING_FROZEN);
        write(env, C_BYTE, NET_CSQC_PHYSICS)?;
        let oldself = env.global(G_SELF);
        let me = env.field(oldself, F_OWNER)?;
        env.set_global(G_SELF, me);
        let mut dodging_flags = 0.0f32;
        let mut sf2 = 0.0f32;
        env.call(3, &[])?;
        let mut sf = bitand(f32::from_bits(a[1][0]), 7);
        let camera = env.field(me, F_CAMERA)?;
        let v = if camera != me {
            if bitand(env.field_float(camera, F_FLAGS)?, FLAG_ONGROUND) != 0.0 {
                sf = bitor(sf, 16);
            }
            let v = env.field_vector(camera, F_VELOCITY)?;
            let speedmod = env.field(camera, F_SPEEDMOD)?;
            env.set_field(me, F_SPEEDMOD, speedmod)?;
            v
        } else {
            if env.field_is(me, F_CLASSNAME, b"player")? {
                sf = bitor(sf, 8);
            }
            env.field_vector(me, F_VELOCITY)?
        };
        if env.field_true(me, F_LADDER)? {
            sf = bitor(sf, 32);
        }
        if env.field_vec(me, F_LADDER_NORMAL)? != [0.0; 3] {
            sf = bitor(sf, 128);
        }
        let ladder = env.field(me, F_LADDER_ENTITY)?;
        if env.field_is(ladder, F_CLASSNAME, b"func_water")? {
            sf = bitor(sf, 64);
        }
        if env.field_true(me, F_CROUCH)? {
            sf = bitor(sf, 256);
        }
        if env.field_float(me, F_SPEEDMOD)? != 1.0 {
            sf = bitor(sf, 512);
        }
        if env.field_float(me, F_MOVETYPE)? != MOVETYPE_QCWALK {
            sf = bitor(sf, 1024);
        }
        let gravity = env.field_float(me, F_GRAVITY)?;
        if gravity != 0.0 && gravity != 1.0 {
            sf = bitor(sf, 2048);
        }
        if env.field_float(me, F_TELEPORT_TIME)? - env.global_float(G_TIME) >= 0.0 {
            sf = bitor(sf, 4096);
        }
        if env.field_float(me, F_LASTWJ)? > 0.0 {
            sf = bitor(sf, 8192);
        }
        if dodging(env) {
            dodging_flags = 0.0;
            for k in 0..5 {
                if env.field_float(me, F_DODGE_TIMES + k)? > 0.0 {
                    dodging_flags = bitor(dodging_flags, 1 << k);
                }
            }
            if dodging_flags != 0.0 {
                sf2 = bitor(sf2, 4);
            }
        }
        let ground = env.field(me, F_GROUND)?;
        if ground != 0
            && bitand(env.field_float(me, F_FLAGS)?, FLAG_ONGROUND_OR_SLICK) != 0.0
            && env.field_float(ground, F_MOVETYPE)? != MOVETYPE_NONE
            && env.field_float(ground, F_SOLID)? == SOLID_BSP
        {
            sf = bitor(sf, 32768);
        }
        if env.field_float(me, F_SKIMMING)? > 0.0 {
            sf2 = bitor(sf2, 1);
        }
        if env.global_true(G_CPM) && env.field_true(me, F_CPMDOUBLEJUMP)? {
            sf2 = bitor(sf2, 2);
        }
        if env.global_true(G_FIXED) {
            sf2 = bitor(sf2, 8);
        }
        if env.field_true(me, F_NOFRICTION)? {
            sf2 = bitor(sf2, 16);
        }
        if sf2 != 0.0 {
            sf = bitor(sf, 16384);
        }
        write(env, C_SHORT, sf)?;
        if sf2 != 0.0 {
            write(env, C_BYTE, sf2)?;
        }
        if bitand(sf, 1) != 0.0 {
            for k in SETTINGS..SETTINGS + 26 {
                let v = env.global_float(k);
                write(env, C_COORD, v)?;
            }
            // The bits are distinct powers of two below 2^24: their sum
            // is exact in any order.
            let mut switches = 0.0f32;
            for (k, bit) in SWITCH_BITS.iter().enumerate() {
                if env.global_true(SWITCHES + k) {
                    switches += bit;
                }
            }
            for (k, bit) in [(G_DODGING, 64.0), (G_DODGING_FROZEN, 128.0), (G_CPM, 32768.0), (G_FIXED, 131072.0)] {
                if env.global_true(k) {
                    switches += bit;
                }
            }
            if env.global_true(G_POGO) && bitand(env.field_float(me, F_CLIENT_FLAGS)?, NOPOGOSTICK) == 0.0 {
                switches += 4.0;
            }
            if cvar(env, 2)? != 0.0 {
                switches += 512.0;
            }
            if cvar(env, 3)? != 0.0 {
                switches += 8192.0;
            }
            if cvar(env, 4)? < 0.0 {
                switches += 524288.0;
            }
            if cvar(env, 4)? > 0.0 {
                switches += 1048576.0;
            }
            write(env, C_COORD, switches)?;
            let mut switches = 0.0f32;
            for (k, bit) in SWITCH2_BITS.iter().enumerate() {
                if env.global_true(SWITCHES2 + k) {
                    switches += bit;
                }
            }
            if cvar(env, 5)? != 0.0 {
                switches += 2.0;
            }
            write(env, C_BYTE, switches)?;
            if env.global_true(G_WALLJUMP) {
                for k in G_WALLJUMP_SETTINGS..G_WALLJUMP_SETTINGS + 7 {
                    let v = env.global_float(k);
                    write(env, C_COORD, v)?;
                }
            }
            if dodging(env) {
                for k in G_DODGING_SETTINGS..G_DODGING_SETTINGS + 5 {
                    let v = env.global_float(k);
                    write(env, C_COORD, v)?;
                }
            }
            if env.global_true(G_SIDEVIEW) {
                let v = env.global_float(G_SIDEVIEW_UP);
                write(env, C_SHORT, v)?;
            }
            if env.global_true(G_TOPVIEW) {
                let angles = env.global_vec(G_TOPVIEW_ANGLES);
                write(env, C_SHORT, angles[0])?;
                write(env, C_SHORT, angles[1])?;
            }
            if env.global_true(G_CLIMB) {
                for k in G_CLIMB_SETTINGS..G_CLIMB_SETTINGS + 2 {
                    let v = env.global_float(k);
                    write(env, C_COORD, v)?;
                }
            }
            if env.global_true(G_DOUBLEJUMP) {
                let v = env.global_float(G_DOUBLEJUMP_SPEED);
                write(env, C_COORD, v)?;
            }
        }
        if bitand(sf, 2) != 0.0 {
            for k in F_SIZES..F_SIZES + 6 {
                for c in env.field_vec(me, k)? {
                    write(env, C_COORD, c)?;
                }
            }
        }
        if bitand(sf, 4) != 0.0 {
            for c in env.field_vec(me, F_ORIGIN)? {
                write(env, C_COORD, c)?;
            }
            for c in v {
                write(env, C_COORD, f32::from_bits(c))?;
            }
            let flags = env.field_float(me, F_FLAGS)?;
            write(env, C_COORD, flags)?;
            if bitand(sf, 32) != 0.0 && bitand(sf, 64) != 0.0 {
                let ladder = env.field(me, F_LADDER_ENTITY)?;
                let speed = env.field_float(ladder, F_SPEED)?;
                write(env, C_COORD, speed)?;
                let ladder = env.field(me, F_LADDER_ENTITY)?;
                let watertype = env.field_float(ladder, F_WATERTYPE)?;
                write(env, C_COORD, watertype)?;
                let ladder = env.field(me, F_LADDER_ENTITY)?;
                let top = env.field_vec(ladder, F_ORIGIN)?[2] + env.field_vec(ladder, F_MAXS)?[2];
                write(env, C_COORD, top)?;
            }
            if bitand(sf, 128) != 0.0 {
                let normal = env.field_vector(me, F_LADDER_NORMAL)?;
                write_vector(env, normal)?;
            }
            if bitand(sf, 512) != 0.0 {
                let speedmod = env.field_float(me, F_SPEEDMOD)?;
                write(env, C_COORD, speedmod)?;
                let jump = f32::from_bits(env.call(7, &[])?[0]);
                write(env, C_COORD, jump)?;
            }
            if bitand(sf, 1024) != 0.0 {
                let movetype = env.field_float(me, F_MOVETYPE)?;
                write(env, C_BYTE, movetype)?;
            }
            if bitand(sf, 2048) != 0.0 {
                let gravity = env.field_float(me, F_GRAVITY)?;
                write(env, C_COORD, gravity)?;
            }
            if bitand(sf, 4096) != 0.0 {
                let left = env.field_float(me, F_TELEPORT_TIME)? - env.global_float(G_TIME);
                write(env, C_COORD, left)?;
            }
            if bitand(sf, 8192) != 0.0 {
                let lastwj = env.field_float(me, F_LASTWJ)?;
                write(env, C_COORD, lastwj)?;
            }
            if bitand(sf2, 4) != 0.0 {
                write(env, C_BYTE, dodging_flags)?;
                for k in 0..5 {
                    if bitand(dodging_flags, 1 << k) != 0.0 {
                        let t = env.field_float(me, F_DODGE_TIMES + k)?;
                        write(env, C_COORD, t)?;
                    }
                }
            }
            if bitand(sf2, 8) != 0.0 {
                let accumulator = env.field_float(me, F_ACCUMULATOR)?;
                write(env, C_COORD, accumulator)?;
            }
            if bitand(sf2, 16) != 0.0 {
                let nofriction = env.field_float(me, F_NOFRICTION)?;
                write(env, C_COORD, nofriction)?;
            }
            if bitand(sf, 32768) != 0.0 {
                let g = env.field(me, F_GROUND)?;
                let number = f32::from_bits(env.call(8, &[ent(g)])?[0]);
                write(env, C_COORD, number)?;
                let origin = env.field_vector(g, F_ORIGIN)?;
                write_vector(env, origin)?;
                let still = bitand(env.field_float(g, F_EFFECTS)?, EF_TELEPORT_BIT) == 0.0;
                write(env, C_BYTE, if still { 1.0 } else { 0.0 })?;
                let angles = env.field_vector(g, F_ANGLES)?;
                write_vector(env, angles)?;
            }
            if bitand(sf2, 1) != 0.0 {
                let skimming = env.field_float(me, F_SKIMMING)?;
                write(env, C_COORD, skimming)?;
            }
            if bitand(sf2, 2) != 0.0 {
                let cpm = env.field_float(me, F_CPMDOUBLEJUMP)?;
                write(env, C_COORD, cpm)?;
            }
        }
        env.call(4, &[])?;
        env.set_global(G_SELF, oldself);
        Ok(Some(arg(1.0)))
    }),
};

/// `physics_step_on_sky()` (`server/physics.qc`): `self`, standing on
/// the sky, hurt by `g_steponskydamage` a second when positive
/// (`DEATH_HURTTRIGGER`). Switched by `sv_rust_physics_server`.
pub(super) const PHYSICS_STEP_ON_SKY: Rule = Rule {
    function: "physics_step_on_sky",
    cvar: "sv_rust_physics_server",
    code: 0x413b7b0d9d1f4956,
    parms: &[],
    returns: 0,
    fields: &["origin", "deadflag"],
    globals: &["self", "world", "g_steponskydamage", "frametime", "DEATH_HURTTRIGGER"],
    calls: &["damage"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        if env.global_float(2) > 0.0 {
            hurt(env)?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `self` hurt by global 2 (a damage a second) times `frametime`, by
/// the world (`DEATH_HURTTRIGGER`), as [`PHYSICS_STEP_ON_SKY`] and
/// [`PHYSICS_IN_NODROP`] lay out their globals.
fn hurt(env: &mut RuleEnv) -> anyhow::Result<()> {
    let me = env.global(0);
    let world = env.global(1);
    let amount = env.global_float(2) * env.global_float(3);
    let origin = env.field_vector(me, 0)?;
    let death = env.global(4);
    env.call(0, &[ent(me), ent(world), ent(world), arg(amount), [death, 0, 0], origin, super::vec3([0.0; 3])])?;
    Ok(())
}

/// `physics_in_nodrop()` (`server/physics.qc`): `self` in a no-drop
/// zone, when dead (a corpse, a frozen player), hurt by
/// `g_nodropdamage` a second when positive (`DEATH_HURTTRIGGER`).
/// Switched by `sv_rust_physics_server`.
pub(super) const PHYSICS_IN_NODROP: Rule = Rule {
    function: "physics_in_nodrop",
    code: 0x8687b4d0ff34b98d,
    globals: &["self", "world", "g_nodropdamage", "frametime", "DEATH_HURTTRIGGER"],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if env.global_float(2) > 0.0 && env.field_true(me, 1)? {
            hurt(env)?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
    ..PHYSICS_STEP_ON_SKY
};

/// `physics_sync(pl)` (`server/physics.qc`): `pl`'s physics entity, if
/// any, sent again (`SendFlags` bit 1). Switched by
/// `sv_rust_physics_server`.
pub(super) const PHYSICS_SYNC: Rule = Rule {
    function: "physics_sync",
    cvar: "sv_rust_physics_server",
    code: 0x311397da8d3836aa,
    parms: &[1],
    returns: 0,
    fields: &["player_physic", "SendFlags"],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let physic = env.field(a[0][0], 0)?;
        if physic != 0 {
            let flags = bitor(env.field_float(physic, 1)?, 1);
            env.set_field_float(physic, 1, flags)?;
        }
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `physics_client_connect_real()` (`server/physics.qc`): a real
/// client `self` given its physics entity (made once: seen only by
/// it, owned by it, sent by `physics_send`), then the next hook.
/// Switched by `sv_rust_physics_server`.
pub(super) const PHYSICS_CLIENT_CONNECT_REAL: Rule = Rule {
    function: "physics_client_connect_real",
    cvar: "sv_rust_physics_server",
    code: 0xd8ac0c59f3a20d81,
    parms: &[],
    returns: 0,
    fields: &["player_physic", "viewmodelforclient", "owner"],
    globals: &["self"],
    calls: &["physics_client_connect_real_next", "spawn", "net_link_entity", "physics_send"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if env.field(me, 0)? == 0 {
            let physic = env.call(1, &[])?[0];
            env.set_field(me, 0, physic)?;
            let me = env.global(0);
            let physic = env.field(me, 0)?;
            env.set_field(physic, 1, me)?;
            let physic = env.field(me, 0)?;
            env.set_field(physic, 2, me)?;
            let physic = env.field(me, 0)?;
            let send = env.function(3);
            env.call(2, &[ent(physic), arg(0.0), arg(0.0), [send, 0, 0]])?;
        }
        env.call(0, &[])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `physics_client_disconnect_real()` (`server/physics.qc`): a real
/// client's physics entity removed, then the next hook. Switched by
/// `sv_rust_physics_server`.
pub(super) const PHYSICS_CLIENT_DISCONNECT_REAL: Rule = Rule {
    function: "physics_client_disconnect_real",
    cvar: "sv_rust_physics_server",
    code: 0x2c246adb986f8278,
    parms: &[],
    returns: 0,
    fields: &["player_physic"],
    globals: &["self"],
    calls: &["remove", "physics_client_disconnect_real_next"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        let physic = env.field(me, 0)?;
        if physic != 0 {
            env.call(0, &[ent(physic)])?;
        }
        env.call(1, &[])?;
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};

/// `physics_cvar(s)` (`server/physics.qc`): a physics cvar's value; for
/// `sv_X` (or `X`), a non-empty `g_X` wins and is copied into it.
/// Switched by `sv_rust_physics_server`.
pub(super) const PHYSICS_CVAR: Rule = Rule {
    function: "physics_cvar",
    cvar: "sv_rust_physics_server",
    code: 0xd19593124ecf9e54,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_substring", "vm_strcat", "cvar_string", "vm_cvar_set", "cvar"],
    strings: &["sv_", "g_"],
    run: RuleRun::Acts(|env, a| {
        let sv_s = a[0];
        let mut s = a[0];
        let head = env.call(0, &[s, arg(0.0), arg(3.0)])?[0];
        if env.vm.string(head as i32) == b"sv_" {
            s = [env.call(0, &[s, arg(3.0), arg(-1.0)])?[0], 0, 0];
        }
        let g_s = [env.call(1, &[env.string(1), s])?[0], 0, 0];
        let value = [env.call(2, &[g_s])?[0], 0, 0];
        if !env.vm.string(value[0] as i32).is_empty() {
            env.call(3, &[sv_s, value])?;
            return Ok(Some(env.call(4, &[g_s])?));
        }
        Ok(Some(env.call(4, &[sv_s])?))
    }),
};

/// `physics_sideview_player_alpha_mod(plr, viewer, _alpha)`
/// (`server/physics.qc`), in side view: -1 (hidden) for a player more
/// than 880 units across or 600 units up (past `g_sideview_up`) from
/// the viewer, else the alpha faded over the last 100 units, passed to
/// the next hook. Switched by `sv_rust_physics_server`.
pub(super) const PHYSICS_SIDEVIEW_PLAYER_ALPHA_MOD: Rule = Rule {
    function: "physics_sideview_player_alpha_mod",
    cvar: "sv_rust_physics_server",
    code: 0x87849334ca795772,
    parms: &[1, 1, 1],
    returns: 1,
    fields: &["origin"],
    globals: &["g_sideview_up"],
    calls: &["fabs", "bound", "min", "physics_sideview_player_alpha_mod_next"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let (plr, viewer) = (env.field_vec(a[0][0], 0)?, env.field_vec(a[1][0], 0)?);
        let across = f32::from_bits(env.call(0, &[arg(plr[0] - viewer[0])])?[0]);
        let f1 = f32::from_bits(env.call(1, &[arg(-1.0), arg((880.0 - across) * 0.01), arg(1.0)])?[0]);
        if f1 < 0.0 {
            return Ok(Some(arg(-1.0)));
        }
        let up = f32::from_bits(env.call(0, &[arg(plr[2] - viewer[2] - env.global_float(0))])?[0]);
        let f2 = f32::from_bits(env.call(1, &[arg(-1.0), arg((600.0 - up) * 0.01), arg(1.0)])?[0]);
        if f2 < 0.0 {
            return Ok(Some(arg(-1.0)));
        }
        let m = f32::from_bits(env.call(2, &[arg(f1), arg(f2)])?[0]);
        Ok(Some(env.call(3, &[a[0], a[1], arg(f32::from_bits(a[2][0]) * m)])?))
    }),
};

/// `physics_weapon_switch_mod(f)` (`server/physics.qc`): no weapon
/// switch while climbing (`FLAG_CLIMB` on the akimbo owner of `self`),
/// else the next hook's. Switched by `sv_rust_physics_server`.
pub(super) const PHYSICS_WEAPON_SWITCH_MOD: Rule = Rule {
    function: "physics_weapon_switch_mod",
    cvar: "sv_rust_physics_server",
    code: 0x83e4313b27389825,
    parms: &[1],
    returns: 1,
    fields: &["flags"],
    globals: &["self"],
    calls: &["akimbo_owner", "physics_weapon_switch_mod_next"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        /// `FLAG_CLIMB`, a constant the program folds.
        const FLAG_CLIMB: i32 = 1048576;
        let me = env.global(0);
        let owner = env.call(0, &[ent(me)])?[0];
        if bitand(env.field_float(owner, 0)?, FLAG_CLIMB) != 0.0 {
            return Ok(Some(arg(0.0)));
        }
        Ok(Some(env.call(1, &[a[0]])?))
    }),
};

/// `physics_ability_init(e, args, set)` (`server/physics.qc`): the
/// abilities named in the space-separated `args` (`dodging`, `walljump`,
/// `doublejump`, `climb`) given to player `e`'s physics entity, all taken
/// away when `set` is false; its first `SendFlags` bit raised when they
/// change. Without `e` (the map's settings), `climb` in `args` hooks the
/// climbing in (`physics_climb_init`). The padded `args` is made as the
/// QuakeC makes it (`strcat`, one temporary string). Switched by
/// `sv_rust_physics_server`.
pub(super) const PHYSICS_ABILITY_INIT: Rule = Rule {
    function: "physics_ability_init",
    cvar: "sv_rust_physics_server",
    code: 0xacfbf7ca94edb0a2,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &["player_physic", "abilities", "SendFlags"],
    globals: &[],
    calls: &["vm_strcat", "physics_climb_init"],
    strings: &[" "],
    run: RuleRun::Acts(physics_ability_init),
};

/// `void(entity e, string args, float set)`.
fn physics_ability_init(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const PLAYER_PHYSIC: usize = 0;
    const ABILITIES: usize = 1;
    const SENDFLAGS: usize = 2;
    const F_STRCAT: usize = 0;
    const F_CLIMB_INIT: usize = 1;
    /// `PHYSICS_ABILITY_*` (`server/physics.qc`).
    const ABILITIES_NAMED: [(&[u8], i32); 4] = [(b" dodging ", 2), (b" walljump ", 1), (b" doublejump ", 4), (b" climb ", 8)];
    let (e, args, set) = (a[0][0], a[1], f32::from_bits(a[2][0]) != 0.0);
    let padded = |env: &mut RuleEnv| -> anyhow::Result<Vec<u8>> {
        let space = env.string(0);
        let s = env.call(F_STRCAT, &[space, args, space])?[0];
        Ok(env.vm.string(s as i32).to_vec())
    };
    let has = |text: &[u8], word: &[u8]| text.windows(word.len()).any(|w| w == word);
    if e == 0 {
        if has(&padded(env)?, b" climb ") {
            env.call(F_CLIMB_INIT, &[])?;
        }
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let physic = env.field(e, PLAYER_PHYSIC)?;
    if physic == 0 {
        return Ok(Some([env.vm.globals[0]; 3]));
    }
    let old = env.field_float(physic, ABILITIES)?;
    env.set_field_float(physic, ABILITIES, 0.0)?;
    let mut abilities = 0;
    if set {
        let text = padded(env)?;
        for (word, bit) in ABILITIES_NAMED {
            if has(&text, word) {
                abilities |= bit;
            }
        }
        env.set_field_float(physic, ABILITIES, abilities as f32)?;
    }
    if old != abilities as f32 {
        let flags = env.field_float(physic, SENDFLAGS)? as i32 | 1;
        env.set_field_float(physic, SENDFLAGS, flags as f32)?;
    }
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `physics_climb_init()` (`server/physics.qc`), once: the climbing's
/// weapon switch rule (`physics_weapon_switch_mod`) hooked in front of
/// the others. Switched by `sv_rust_physics_server`.
pub(super) const PHYSICS_CLIMB_INIT: Rule = Rule {
    function: "physics_climb_init",
    cvar: "sv_rust_physics_server",
    code: 0xea800b678837d550,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["physics_climb_init_done", "physics_weapon_switch_mod_next", "plugin_chain_weapon_frame_switch_mod"],
    calls: &["physics_weapon_switch_mod"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        if env.global_true(0) {
            return Ok(Some([env.vm.globals[0]; 3]));
        }
        env.set_global_float(0, 1.0);
        let chain = env.global(2);
        env.set_global(1, chain);
        let me = env.function(0);
        env.set_global(2, me);
        Ok(Some([env.vm.globals[0]; 3]))
    }),
};
