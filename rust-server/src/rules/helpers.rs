//! Small helpers every game runs (`common/file.qc`,
//! `client-server/math.qc`, `server/entity.qc`, `server/trigger.qc`,
//! `server/debris.qc`, `server/weapon/*.qc`): a file's existence, the
//! cross product, fading entities, the nearest point of a box, exact
//! trigger hits, debris, weapon models and the shotgun's slaps. Switched
//! by `sv_rust_helpers`.

use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{bitand, bound};

fn done(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

fn vec(a: [u32; 3]) -> [f32; 3] {
    a.map(f32::from_bits)
}

fn bits(v: [f32; 3]) -> [u32; 3] {
    v.map(f32::to_bits)
}

/// `file_exists(path)` (`common/file.qc`): whether `path` opens for
/// reading (closed again).
pub(super) const FILE_EXISTS: Rule = Rule {
    function: "file_exists",
    cvar: "sv_rust_helpers",
    code: 0x69852f284ec4d31e,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["fopen", "fclose"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        // `FILE_READ`.
        let f = env.call(0, &[a[0], arg(0.0)])?;
        if f32::from_bits(f[0]) < 0.0 {
            return Ok(Some(arg(0.0)));
        }
        env.call(1, &[f])?;
        Ok(Some(arg(1.0)))
    }),
};

/// `math_cross(a, b)` (`client-server/math.qc`): `a × b`, summed as the
/// QuakeC writes it, `'1 0 0' * x + '0 1 0' * y + '0 0 1' * z` (so its
/// zeros keep the signs those products give).
pub(super) const MATH_CROSS: Rule = Rule {
    function: "math_cross",
    cvar: "sv_rust_helpers",
    code: 0xde3c737f17effd6f,
    parms: &[3, 3],
    returns: 3,
    fields: &[],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|_, a| Ok(Some(bits(cross(vec(a[0]), vec(a[1])))))),
};

/// The cross product as `math_cross` computes it.
pub(super) fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    let x = a[1] * b[2] - a[2] * b[1];
    let y = a[2] * b[0] - a[0] * b[2];
    let z = a[0] * b[1] - a[1] * b[0];
    let (vx, vy, vz) = ([1.0 * x, 0.0 * x, 0.0 * x], [0.0 * y, 1.0 * y, 0.0 * y], [0.0 * z, 0.0 * z, 1.0 * z]);
    std::array::from_fn(|i| (vx[i] + vy[i]) + vz[i])
}

/// `entity_fade_think()` (`server/entity.qc`), each frame of a fading
/// entity: its alpha down by `fade_rate` a second since `fade_time`;
/// below 0.01 a client vanishes, anything else goes; the alpha kept
/// within [0.01, 1].
pub(super) const ENTITY_FADE_THINK: Rule = Rule {
    function: "entity_fade_think",
    cvar: "sv_rust_helpers",
    code: 0xe3b088bfef25a132,
    parms: &[],
    returns: 0,
    fields: &["nextthink", "fade_time", "alpha", "fade_rate"],
    globals: &["self", "time"],
    calls: &["entity_fade_vanish_or_remove"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const NEXTTHINK: usize = 0;
        const FADE_TIME: usize = 1;
        const ALPHA: usize = 2;
        const FADE_RATE: usize = 3;
        let me = env.global(0);
        let fade = env.field(me, FADE_TIME)?;
        env.set_field(me, NEXTTHINK, fade)?;
        let alpha = 1.0 - (env.global_float(1) - f32::from_bits(fade)) * env.field_float(me, FADE_RATE)?;
        env.set_field_float(me, ALPHA, alpha)?;
        if alpha < 0.01 {
            env.call(0, &[ent(me)])?;
        }
        let me = env.global(0);
        let alpha = bound(0.01, env.field_float(me, ALPHA)?, 1.0);
        env.set_field_float(me, ALPHA, alpha)?;
        done(env)
    }),
};

/// `entity_fade_vanish_or_remove(ent)` (`server/entity.qc`): a client
/// made invisible (no model, effects, glow or light), anything else
/// removed.
pub(super) const ENTITY_FADE_VANISH_OR_REMOVE: Rule = Rule {
    function: "entity_fade_vanish_or_remove",
    cvar: "sv_rust_helpers",
    code: 0xf634e5100b1d713b,
    parms: &[1],
    returns: 0,
    fields: &["flags", "model", "effects", "glow_size", "pflags"],
    globals: &[],
    calls: &["remove"],
    strings: &[""],
    run: RuleRun::Acts(|env, a| {
        /// `FLAG_CLIENT` (`VM_FL_CLIENT`).
        const FL_CLIENT: i32 = 8;
        let e = a[0][0];
        if bitand(env.field_float(e, 0)?, FL_CLIENT) != 0.0 {
            let empty = env.string(0)[0];
            env.set_field(e, 1, empty)?;
            for k in 2..5 {
                env.set_field_float(e, k, 0.0)?;
            }
        } else {
            env.call(0, &[ent(e)])?;
        }
        done(env)
    }),
};

/// `entity_nearest_point_on_box(box, org)` (`server/entity.qc`): the
/// point of `box`'s box (its `mins` and `maxs` around its origin)
/// nearest to `org`.
pub(super) const ENTITY_NEAREST_POINT_ON_BOX: Rule = Rule {
    function: "entity_nearest_point_on_box",
    cvar: "sv_rust_helpers",
    code: 0x775a2eb8c5aa16c4,
    parms: &[1, 3],
    returns: 3,
    fields: &["mins", "maxs", "origin"],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let b = a[0][0];
        let (lo, hi, o) = (env.field_vec(b, 0)?, env.field_vec(b, 1)?, env.field_vec(b, 2)?);
        let org = vec(a[1]);
        Ok(Some(bits(std::array::from_fn(|i| bound(lo[i] + o[i], org[i], hi[i] + o[i])))))
    }),
};

/// `trigger_exact_hit_recurse()` (`server/trigger.qc`): whether a box
/// from the hit's mins to maxs (`trigger_exact_hit_mins`, `_maxs`)
/// touches the trigger (`self`): 1 when the first thing in it is the
/// trigger, 0 when nothing; else that thing is made not solid for the
/// time of the next try.
pub(super) const TRIGGER_EXACT_HIT_RECURSE: Rule = Rule {
    function: "trigger_exact_hit_recurse",
    cvar: "sv_rust_helpers",
    code: 0x21e767608a9b6227,
    parms: &[],
    returns: 1,
    fields: &["solid"],
    globals: &["self", "other", "trace_ent", "trigger_exact_hit_mins", "trigger_exact_hit_maxs"],
    calls: &["vm_tracebox", "trigger_exact_hit_recurse"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let (lo, hi) = (env.global_vec(3), env.global_vec(4));
        let other = env.global(1);
        // `TRACE_MOVE_NORMAL`.
        env.call(0, &[[0; 3], bits(lo), bits(hi), [0; 3], arg(0.0), ent(other)])?;
        let hit = env.global(2);
        if !Vm::truth(hit) {
            return Ok(Some(arg(0.0)));
        }
        if hit == env.global(0) {
            return Ok(Some(arg(1.0)));
        }
        let solid = env.field(hit, 0)?;
        // `VM_SOLID_NOT`.
        env.set_field_float(hit, 0, 0.0)?;
        let f = env.call(1, &[])?;
        env.set_field(hit, 0, solid)?;
        Ok(Some(f))
    }),
};

/// `trigger_exact_hit()` (`server/trigger.qc`): whether the toucher
/// (`other`) really touches the trigger's brushes: always without a
/// model; else the trigger solid as a BSP for the test, the toucher's
/// box (1 unit wider with `g_trigger_collisions_exact_extend`), with
/// `collision_triangle_directional` 0 meanwhile for
/// `g_trigger_collisions_exact` above 1.
pub(super) const TRIGGER_EXACT_HIT: Rule = Rule {
    function: "trigger_exact_hit",
    cvar: "sv_rust_helpers",
    code: 0x7ae396eb0cea3725,
    parms: &[],
    returns: 1,
    fields: &["modelindex", "solid", "mins", "maxs", "origin"],
    globals: &["self", "other", "trigger_exact_hit_mins", "trigger_exact_hit_maxs", "g_trigger_collisions_exact_extend", "g_trigger_collisions_exact"],
    calls: &["trigger_exact_hit_recurse", "cvar_string", "cvar_set"],
    strings: &["collision_triangle_directional", "0"],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if env.field_float(me, 0)? == 0.0 {
            return Ok(Some(arg(1.0)));
        }
        let solid = env.field(me, 1)?;
        // `VM_SOLID_BSP`.
        env.set_field_float(me, 1, 4.0)?;
        let other = env.global(1);
        let (lo, hi, o) = (env.field_vec(other, 2)?, env.field_vec(other, 3)?, env.field_vec(other, 4)?);
        let extend = if env.global_true(4) { 1.0 } else { 0.0 };
        env.set_global_vec(2, std::array::from_fn(|i| (lo[i] + o[i]) + (if extend != 0.0 { -1.0 } else { 0.0 })));
        env.set_global_vec(3, std::array::from_fn(|i| (hi[i] + o[i]) + extend));
        let f = if env.global_float(5) > 1.0 {
            let name = env.string(0);
            let dir = env.call(1, &[name])?;
            let zero = env.string(1);
            env.call(2, &[name, zero])?;
            let f = env.call(0, &[])?;
            env.call(2, &[name, dir])?;
            f
        } else {
            env.call(0, &[])?
        };
        let me = env.global(0);
        env.set_field(me, 1, solid)?;
        Ok(Some(f))
    }),
};

/// `debris_throw(force)` (`server/debris.qc`): each model of its
/// `debris` list launched with `force`.
pub(super) const DEBRIS_THROW: Rule = Rule {
    function: "debris_throw",
    cvar: "sv_rust_helpers",
    code: 0x48b548450334d2f5,
    parms: &[3],
    returns: 0,
    fields: &["debris"],
    globals: &["self"],
    calls: &["tokenize_console", "debris_launch", "argv"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let list = env.field(env.global(0), 0)?;
        let n = f32::from_bits(env.call(0, &[[list, 0, 0]])?[0]);
        let mut i = 0.0f32;
        while i < n {
            let model = env.call(2, &[arg(i)])?;
            env.call(1, &[model, a[0]])?;
            i += 1.0;
        }
        done(env)
    }),
};

/// `weapon_model_remove(e)` (`server/weapon/model.qc`): a weapon model
/// removed with its parts (view model, exterior model and its own part).
pub(super) const WEAPON_MODEL_REMOVE: Rule = Rule {
    function: "weapon_model_remove",
    cvar: "sv_rust_helpers",
    code: 0xaf02e7bd6a236dda,
    parms: &[1],
    returns: 0,
    fields: &["weaponentity", "exteriorweaponentity"],
    globals: &[],
    calls: &["remove"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let e = a[0][0];
        let view = env.field(e, 0)?;
        if Vm::truth(view) {
            env.call(0, &[ent(view)])?;
        }
        let exterior = env.field(e, 1)?;
        if Vm::truth(exterior) {
            let part = env.field(exterior, 1)?;
            if Vm::truth(part) {
                env.call(0, &[ent(part)])?;
            }
            let exterior = env.field(e, 1)?;
            env.call(0, &[ent(exterior)])?;
        }
        env.call(0, &[ent(e)])?;
        done(env)
    }),
};

/// `weapon_porto_remove(p)` (`server/weapon/porto.qc`): a player's
/// Port-O-Launch shots in flight (in, then out) fail.
pub(super) const WEAPON_PORTO_REMOVE: Rule = Rule {
    function: "weapon_porto_remove",
    cvar: "sv_rust_helpers",
    code: 0x308b5c4f99201b4a,
    parms: &[1],
    returns: 0,
    fields: &["porto_current_in", "porto_current_out"],
    globals: &["self"],
    calls: &["weapoon_porto_fail"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let (p, old) = (a[0][0], env.global(0));
        for k in 0..2 {
            let shot = env.field(p, k)?;
            if Vm::truth(shot) {
                env.set_global(0, shot);
                env.call(0, &[])?;
            }
        }
        env.set_global(0, old);
        done(env)
    }),
};

/// `weapon_ammo_item_code(wpn)` (`server/weapon.qc`): the item flag of
/// a weapon's ammo (its `weapon_info`'s `items`).
pub(super) const WEAPON_AMMO_ITEM_CODE: Rule = Rule {
    function: "weapon_ammo_item_code",
    cvar: "sv_rust_helpers",
    code: 0xc409b9b8a7d0ab81,
    parms: &[1],
    returns: 1,
    fields: &["items"],
    globals: &[],
    calls: &["weapon_info"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let info = env.call(0, &[a[0]])?[0];
        Ok(Some([env.field(info, 0)?, 0, 0]))
    }),
};

/// `weapon_shotgun_fire2_02` and `_03` (`server/weapon/shotgun.qc`): the
/// shotgun's second and third slaps, each over
/// `g_balance_shotgun_secondary_animtime` (frame `WEAPON_FRAME_FIRE2`,
/// 1), then the next slap or ready.
macro_rules! slap_rule {
    ($rule:ident, $name:literal, $code:literal, $next:literal) => {
        pub(super) const $rule: Rule = Rule {
            function: $name,
            cvar: "sv_rust_helpers",
            code: $code,
            parms: &[],
            returns: 0,
            fields: &[],
            globals: &["g_balance_shotgun_secondary_animtime"],
            calls: &["weapon_shotgun_attack2", "weapon_thinkf", $next],
            strings: &[],
            run: RuleRun::Acts(|env, _| {
                env.call(0, &[])?;
                let (time, next) = (env.global(0), env.function(2));
                env.call(1, &[arg(1.0), [time, 0, 0], [next, 0, 0]])?;
                done(env)
            }),
        };
    };
}

slap_rule!(WEAPON_SHOTGUN_FIRE2_02, "weapon_shotgun_fire2_02", 0xfe94c4bfb5eedc19, "weapon_shotgun_fire2_03");
slap_rule!(WEAPON_SHOTGUN_FIRE2_03, "weapon_shotgun_fire2_03", 0xc389e49598feefd3, "weapon_ready");

/// `client_put` (`PutClientInServer`, `server/client.qc`): a client
/// enters the game or comes back after death or a team change. Just
/// connected, it has no team yet (-1) and, more than 5 seconds before the
/// map starts, hears "Prepare for Battle". Its health and armor are shown
/// again; a bot plays; at the map's end everyone observes. A player
/// without a team joins the best one, then spawns at a spot, or observes
/// when there is none (with a message: centered to a real client, to the
/// console for all); an observer spawns as one. A changed team updates its
/// scores. `self` is read again after each call, as the QuakeC does.
/// Switched by `sv_rust_client_put`.
pub(super) const CLIENT_PUT: Rule = Rule {
    function: "PutClientInServer",
    cvar: "sv_rust_client_put",
    code: 0x5b95120c0784e694,
    parms: &[],
    returns: 0,
    fields: &["just_connected", "team", "classname", "netname"],
    globals: &["self", "time", "map_starttime", "map_finished"],
    calls: &["announce", "player_info_health_armor_update", "clienttype", "team_join_best", "player_spawn_spot", "print_to", "print", "spectator_observer_spawn", "player_spawn", "score_touch"],
    strings: &["announcer/robotic/prepareforbattle.wav", "^3Prepare for Battle", "player", "observer", "Sorry, no spawnpoints available!\nHope your team can fix it...", "", " not have place to spawn\n"],
    run: RuleRun::Acts(client_put),
};

/// `void(void)`.
fn client_put(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const JUST_CONNECTED: usize = 0;
    const TEAM: usize = 1;
    const CLASSNAME: usize = 2;
    const NETNAME: usize = 3;
    const G_SELF: usize = 0;
    const F_ANNOUNCE: usize = 0;
    const F_HEALTH_ARMOR: usize = 1;
    const F_CLIENTTYPE: usize = 2;
    const F_JOIN_BEST: usize = 3;
    const F_SPAWN_SPOT: usize = 4;
    const F_PRINT_TO: usize = 5;
    const F_PRINT: usize = 6;
    const F_OBSERVER_SPAWN: usize = 7;
    const F_PLAYER_SPAWN: usize = 8;
    const F_SCORE_TOUCH: usize = 9;
    const S_PLAYER: usize = 2;
    const S_OBSERVER: usize = 3;
    /// `VM_CLIENTTYPE_REAL`, `VM_CLIENTTYPE_BOT`.
    const REAL: f32 = 1.0;
    const BOT: f32 = 2.0;
    let me = env.global(G_SELF);
    if env.field_true(me, JUST_CONNECTED)? {
        env.set_field_float(me, TEAM, -1.0)?;
        env.set_field_float(me, JUST_CONNECTED, 0.0)?;
        if env.global_float(1) + 5.0 < env.global_float(2) {
            let (sound, text) = (env.string(0), env.string(1));
            env.call(F_ANNOUNCE, &[ent(me), sound, text])?;
        }
    }
    env.call(F_HEALTH_ARMOR, &[])?;
    let me = env.global(G_SELF);
    let old_team = env.field_float(me, TEAM)?;
    let kind = |env: &mut RuleEnv| -> anyhow::Result<f32> {
        let me = env.global(G_SELF);
        Ok(f32::from_bits(env.call(F_CLIENTTYPE, &[ent(me)])?[0]))
    };
    if kind(env)? == BOT {
        let me = env.global(G_SELF);
        env.set_field(me, CLASSNAME, env.string(S_PLAYER)[0])?;
    }
    if env.global_true(3) {
        let me = env.global(G_SELF);
        env.set_field(me, CLASSNAME, env.string(S_OBSERVER)[0])?;
    }
    let class_is = |env: &mut RuleEnv, text: &[u8]| -> anyhow::Result<bool> {
        let me = env.global(G_SELF);
        env.field_is(me, CLASSNAME, text)
    };
    if class_is(env, b"player")? {
        let me = env.global(G_SELF);
        if env.field_float(me, TEAM)? < 0.0 {
            env.call(F_JOIN_BEST, &[ent(me), arg(0.0)])?;
        }
        let spot = env.call(F_SPAWN_SPOT, &[])?[0];
        if !Vm::truth(spot) {
            if kind(env)? == REAL {
                let me = env.global(G_SELF);
                let (text, empty) = (env.string(4), env.string(5));
                // `PRINT_CENTER`.
                env.call(F_PRINT_TO, &[ent(me), arg(0.0), text, empty, empty, empty])?;
            }
            let me = env.global(G_SELF);
            let name = env.field(me, NETNAME)?;
            let tail = env.string(6);
            env.call(F_PRINT, &[[name, 0, 0], tail])?;
            env.call(F_OBSERVER_SPAWN, &[arg(0.0)])?;
        } else {
            env.call(F_PLAYER_SPAWN, &[ent(spot)])?;
        }
    } else if class_is(env, b"observer")? {
        env.call(F_OBSERVER_SPAWN, &[arg(1.0)])?;
    }
    let me = env.global(G_SELF);
    if env.field_float(me, TEAM)? != old_team {
        env.call(F_SCORE_TOUCH, &[ent(me)])?;
    }
    done(env)
}

/// `weapon_show_list(pl)` (`server/weapon.qc`): each real client
/// watching `pl` (or `pl` itself) told to show its weapon list
/// (`NET_TE_CSQC_WEAPONLIST`, 110, in a temporary entity). Switched by
/// `sv_rust_helpers`.
pub(super) const WEAPON_SHOW_LIST: Rule = Rule {
    function: "weapon_show_list",
    cvar: "sv_rust_helpers",
    code: 0x1681c1a15f082a20,
    parms: &[1],
    returns: 0,
    fields: &["flags", "clientcamera"],
    globals: &["client_max_count", "msg_entity", "MSG_ONE", "SVC_TEMPENTITY"],
    calls: &["nextent", "vm_num_for_edict", "clienttype", "vm_WriteByte"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let pl = a[0][0];
        let mut e = 0;
        loop {
            e = super::common::next_real_client(env, e, 0, (0, 1, 2), 0)?;
            if e == 0 {
                break;
            }
            if env.field(e, 1)? == pl {
                env.set_global(1, e);
                let one = [env.global(2), 0, 0];
                env.call(3, &[one, [env.global(3), 0, 0]])?;
                let one = [env.global(2), 0, 0];
                env.call(3, &[one, arg(110.0)])?;
            }
        }
        done(env)
    }),
};

/// The items `item_spawnfunc_for` knows, in its order, each with its
/// `spawnfunc_item_` function at the same place in the rule's calls
/// (after `vm_strcat` and `plugin_chain_ItemForbidden`).
const SPAWNFUNC_ITEMS: [&[u8]; 17] = [b"health_small", b"health_medium", b"health_large", b"health_mega", b"armor_small", b"armor_medium", b"armor_big", b"armor_large", b"bullets", b"cells", b"rockets", b"shells", b"strength", b"invincible", b"invisibility", b"speed", b"akimbo"];

/// `item_spawnfunc_for(s)` (`server/item.qc`): the spawn function of the
/// item named `s` ("nails" being "bullets"), none (0) when unknown or
/// forbidden by a mode (`plugin_chain_ItemForbidden("item_" + s)`).
/// Switched by `sv_rust_helpers`.
pub(super) const ITEM_SPAWNFUNC_FOR: Rule = Rule {
    function: "item_spawnfunc_for",
    cvar: "sv_rust_helpers",
    code: 0x6491fc3956567449,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["vm_strcat", "plugin_chain_ItemForbidden", "spawnfunc_item_health_small", "spawnfunc_item_health_medium", "spawnfunc_item_health_large", "spawnfunc_item_health_mega", "spawnfunc_item_armor_small", "spawnfunc_item_armor_medium", "spawnfunc_item_armor_big", "spawnfunc_item_armor_large", "spawnfunc_item_bullets", "spawnfunc_item_cells", "spawnfunc_item_rockets", "spawnfunc_item_shells", "spawnfunc_item_strength", "spawnfunc_item_invincible", "spawnfunc_item_invisibility", "spawnfunc_item_speed", "spawnfunc_item_akimbo"],
    strings: &["bullets", "item_"],
    run: RuleRun::Acts(|env, a| {
        let mut s = a[0];
        if env.vm.string(s[0] as i32) == b"nails" {
            s = env.string(0);
        }
        let prefix = env.string(1);
        let name = env.call(0, &[prefix, s])?;
        if Vm::truth(env.call(1, &[name])?[0]) {
            return Ok(Some([0; 3]));
        }
        let text = env.vm.string(s[0] as i32).to_vec();
        match SPAWNFUNC_ITEMS.iter().position(|x| *x == text.as_slice()) {
            Some(k) => Ok(Some([env.function(2 + k), 0, 0])),
            None => Ok(Some([0; 3])),
        }
    }),
};

/// `chat_formatmessage(pl, msg)` (`server/chat.qc`): the escapes of a
/// chat message replaced, at most 7, from left to right after each
/// replacement: `%%`/`\\` themselves, `\n` a new line, `%a` armor, `%h`
/// health, `%l` `%y` `%d` the locations nearest to the player, to where
/// it aims and to where it died, `%s` the speed of `self` (not `pl`),
/// `%w` the weapon's name (the switching or the last one when empty),
/// `%W` its ammo, `%x` what it aims at, `%p` the player it aims at.
/// Other escapes stay as they are. The builtins are called in the
/// QuakeC's order, its temporary strings kept. Switched by
/// `sv_rust_helpers`.
pub(super) const CHAT_FORMATMESSAGE: Rule = Rule {
    function: "chat_formatmessage",
    cvar: "sv_rust_helpers",
    code: 0x8811d3593760445f,
    parms: &[1, 1],
    returns: 1,
    fields: &["armorvalue", "health", "origin", "cursor_trace_endpos", "death_origin", "velocity", "weapon", "switchweapon", "cnt", "items", "cursor_trace_ent", "netname", "classname"],
    globals: &["self"],
    calls: &["vm_strstrofs", "vm_substring", "vm_strlen", "vm_strcat", "floor", "vm_ftos", "target_location_nearest", "vlen", "weapon_name"],
    strings: &["%", "\\", "\n", "shells", "bullets", "rockets", "cells", "batteries", "nothing", "(nobody)"],
    run: RuleRun::Acts(chat_formatmessage),
};

/// `string(entity pl, string msg)`.
fn chat_formatmessage(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ARMORVALUE: usize = 0;
    const HEALTH: usize = 1;
    const ORIGIN: usize = 2;
    const CURSOR_TRACE_ENDPOS: usize = 3;
    const DEATH_ORIGIN: usize = 4;
    const VELOCITY: usize = 5;
    const WEAPON: usize = 6;
    const SWITCHWEAPON: usize = 7;
    const CNT: usize = 8;
    const ITEMS: usize = 9;
    const CURSOR_TRACE_ENT: usize = 10;
    const NETNAME: usize = 11;
    const CLASSNAME: usize = 12;
    const F_STRSTROFS: usize = 0;
    const F_SUBSTRING: usize = 1;
    const F_STRLEN: usize = 2;
    const F_STRCAT: usize = 3;
    const F_FLOOR: usize = 4;
    const F_FTOS: usize = 5;
    const F_LOCATION: usize = 6;
    const F_VLEN: usize = 7;
    const F_WEAPON_NAME: usize = 8;
    /// `ITEM_SHELLS`, `ITEM_NAILS`, `ITEM_ROCKETS`, `ITEM_CELLS`, each
    /// with its string's key.
    const AMMO: [(i32, usize); 4] = [(256, 3), (512, 4), (1024, 5), (2048, 6)];
    let pl = a[0][0];
    let mut msg = a[1];
    let mut p = 0.0f32;
    let call_f = |env: &mut RuleEnv, k: usize, args: &[[u32; 3]]| -> anyhow::Result<f32> { Ok(f32::from_bits(env.call(k, args)?[0])) };
    for _ in 0..7 {
        let (percent, backslash) = (env.string(0), env.string(1));
        let mut p1 = call_f(env, F_STRSTROFS, &[msg, percent, arg(p)])?;
        let mut p2 = call_f(env, F_STRSTROFS, &[msg, backslash, arg(p)])?;
        if p1 < 0.0 {
            p1 = p2;
        }
        if p2 < 0.0 {
            p2 = p1;
        }
        p = rexuiz_game::quakec::min(&[p1, p2]);
        if p < 0.0 {
            break;
        }
        let mut replacement = env.call(F_SUBSTRING, &[msg, arg(p), arg(2.0)])?;
        let escape = env.call(F_SUBSTRING, &[msg, arg(p + 1.0), arg(1.0)])?;
        let escape = env.vm.string(escape[0] as i32).to_vec();
        let ftos_floor = |env: &mut RuleEnv, x: f32| -> anyhow::Result<[u32; 3]> {
            let x = env.call(F_FLOOR, &[arg(x)])?;
            env.call(F_FTOS, &[x])
        };
        match escape.as_slice() {
            b"%" => replacement = env.string(0),
            b"\\" => replacement = env.string(1),
            b"n" => replacement = env.string(2),
            b"a" => replacement = ftos_floor(env, env.field_float(pl, ARMORVALUE)?)?,
            b"h" => replacement = ftos_floor(env, env.field_float(pl, HEALTH)?)?,
            b"l" | b"y" | b"d" => {
                let k = match escape[0] {
                    b'l' => ORIGIN,
                    b'y' => CURSOR_TRACE_ENDPOS,
                    _ => DEATH_ORIGIN,
                };
                let at = env.field_vector(pl, k)?;
                replacement = env.call(F_LOCATION, &[at])?;
            }
            b"s" => {
                let me = env.global(0);
                let v = env.field_vector(me, VELOCITY)?;
                let speed = call_f(env, F_VLEN, &[v])?;
                replacement = ftos_floor(env, speed)?;
            }
            b"w" => {
                let mut wep = env.field_float(pl, WEAPON)?;
                if wep == 0.0 {
                    wep = env.field_float(pl, SWITCHWEAPON)?;
                }
                if wep == 0.0 {
                    wep = env.field_float(pl, CNT)?;
                }
                replacement = env.call(F_WEAPON_NAME, &[arg(wep)])?;
            }
            b"W" => {
                let items = env.field_float(pl, ITEMS)?;
                let k = AMMO.iter().find(|(bit, _)| rexuiz_game::quakec::bitand(items, *bit) != 0.0).map_or(7, |(_, k)| *k);
                replacement = env.string(k);
            }
            b"x" => {
                let target = env.field(pl, CURSOR_TRACE_ENT)?;
                replacement = [env.field(target, NETNAME)?, 0, 0];
                // `!replacement` compiles as `NOT_F`: only the null string,
                // not an empty one.
                if !Vm::truth(replacement[0]) || !Vm::truth(target) {
                    replacement = env.string(8);
                }
            }
            b"p" => {
                let target = env.field(pl, CURSOR_TRACE_ENT)?;
                replacement = if Vm::truth(target) && env.field_is(target, CLASSNAME, b"player")? {
                    [env.field(target, NETNAME)?, 0, 0]
                } else {
                    env.string(9)
                };
            }
            _ => {}
        }
        let head = env.call(F_SUBSTRING, &[msg, arg(0.0), arg(p)])?;
        let length = call_f(env, F_STRLEN, &[msg])?;
        let tail = env.call(F_SUBSTRING, &[msg, arg(p + 2.0), arg(length - (p + 2.0))])?;
        msg = env.call(F_STRCAT, &[head, replacement, tail])?;
        p += call_f(env, F_STRLEN, &[replacement])?;
    }
    Ok(Some(msg))
}

/// `x & ~y` as FTEQCC compiles it: `x & (-1 - y)`.
fn and_not(x: f32, y: f32) -> f32 {
    bitand(x, (-1.0 - y) as i32)
}

/// `entity_drop_entities(platform)` (`server/entity.qc`): what stands on
/// a moving platform (on the ground, its box 1 unit wider overlapping the
/// platform's) leaves the ground, then what follows it (`aiment`, moving
/// as `MOVETYPE_FOLLOW`, 12) is let go to fall (`MOVETYPE_TOSS`, 6); each
/// projectile updated next frame. The second search goes on from where
/// the first ended (the world), as the QuakeC's shared `e`.
pub(super) const ENTITY_DROP_ENTITIES: Rule = Rule {
    function: "entity_drop_entities",
    cvar: "sv_rust_helpers",
    code: 0xecb6195fd903b8c1,
    parms: &[1],
    returns: 0,
    fields: &["groundentity", "aiment", "flags", "absmin", "absmax", "movetype"],
    globals: &[],
    calls: &["findentity", "math_boxes_overlap", "projectile_update_next_frame"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const GROUNDENTITY: usize = 0;
        const AIMENT: usize = 1;
        const FLAGS: usize = 2;
        const ABSMIN: usize = 3;
        const ABSMAX: usize = 4;
        const MOVETYPE: usize = 5;
        /// `FLAG_ONGROUND`.
        const ONGROUND: f32 = 512.0;
        let platform = a[0][0];
        let mut e = 0;
        loop {
            let field = env.field_ofs(GROUNDENTITY);
            e = env.call(0, &[ent(e), [field, 0, 0], ent(platform)])?[0];
            if !Vm::truth(e) {
                break;
            }
            if bitand(env.field_float(e, FLAGS)?, ONGROUND as i32) == 0.0 {
                continue;
            }
            let (pmin, pmax) = (env.field_vector(platform, ABSMIN)?, env.field_vector(platform, ABSMAX)?);
            let (emin, emax) = (env.field_vec(e, ABSMIN)?, env.field_vec(e, ABSMAX)?);
            let overlap = env.call(1, &[pmin, pmax, bits(emin.map(|x| x - 1.0)), bits(emax.map(|x| x + 1.0))])?;
            if f32::from_bits(overlap[0]) != 0.0 {
                let flags = and_not(env.field_float(e, FLAGS)?, ONGROUND);
                env.set_field_float(e, FLAGS, flags)?;
                env.call(2, &[ent(e)])?;
            }
        }
        loop {
            let field = env.field_ofs(AIMENT);
            e = env.call(0, &[ent(e), [field, 0, 0], ent(platform)])?[0];
            if !Vm::truth(e) {
                break;
            }
            if env.field_float(e, MOVETYPE)? == 12.0 {
                env.set_field_float(e, MOVETYPE, 6.0)?;
                env.set_field(e, AIMENT, 0)?;
                let flags = and_not(env.field_float(e, FLAGS)?, ONGROUND);
                env.set_field_float(e, FLAGS, flags)?;
                env.call(2, &[ent(e)])?;
            }
        }
        done(env)
    }),
};

/// `akimbo_weapon_throw(w)` (`server/akimbo.qc`): whether `self`'s
/// akimbo ghost had weapon `w` (as a weapon, then as an extra one, each
/// only when akimbo allows such weapons), taken from it.
pub(super) const AKIMBO_WEAPON_THROW: Rule = Rule {
    function: "akimbo_weapon_throw",
    cvar: "sv_rust_helpers",
    code: 0x19dffc688de11de9,
    parms: &[1],
    returns: 1,
    fields: &["weapons", "weapons_extra"],
    globals: &["self", "g_akimbo_weapons", "g_akimbo_weapons_extra"],
    calls: &["weapon_info", "akimbo_ghost_get_if_exists"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let wi = env.call(0, &[a[0]])?[0];
        let me = env.global(0);
        let ag = env.call(1, &[ent(me), arg(0.0)])?[0];
        if !Vm::truth(ag) {
            return Ok(Some(arg(0.0)));
        }
        for (k, g) in [(0, 1), (1, 2)] {
            if env.global_true(g) {
                let (have, w) = (env.field_float(ag, k)?, env.field_float(wi, k)?);
                if bitand(have, w as i32) != 0.0 {
                    env.set_field_float(ag, k, and_not(have, w))?;
                    return Ok(Some(arg(1.0)));
                }
            }
        }
        Ok(Some(arg(0.0)))
    }),
};

/// `akimbo_weapon_give(p, wpn, name)` (`server/akimbo.qc`): whether `p`
/// gets weapon `wpn` for its akimbo ghost: one akimbo allows
/// (`g_akimbo_weapons`, `_extra`) that the ghost lacks; a real client
/// told ("You got Akimbo name").
pub(super) const AKIMBO_WEAPON_GIVE: Rule = Rule {
    function: "akimbo_weapon_give",
    cvar: "sv_rust_helpers",
    code: 0xd35c568bffda0650,
    parms: &[1, 1, 1],
    returns: 1,
    fields: &["weapons", "weapons_extra"],
    globals: &["g_akimbo_weapons", "g_akimbo_weapons_extra"],
    calls: &["weapon_info", "akimbo_ghost_get", "clienttype", "print_to"],
    strings: &["You got ^4Akimbo ^2{1}", ""],
    run: RuleRun::Acts(|env, a| {
        let wi = env.call(0, &[a[1]])?[0];
        let (ww, wx) = (env.field_float(wi, 0)?, env.field_float(wi, 1)?);
        if bitand(env.global_float(0), ww as i32) == 0.0 && bitand(env.global_float(1), wx as i32) == 0.0 {
            return Ok(Some(arg(0.0)));
        }
        let ag = env.call(1, &[a[0], arg(0.0)])?[0];
        let (ww, wx) = (env.field_float(wi, 0)?, env.field_float(wi, 1)?);
        if bitand(ww, env.field_float(ag, 0)? as i32) != 0.0 || bitand(wx, env.field_float(ag, 1)? as i32) != 0.0 {
            return Ok(Some(arg(0.0)));
        }
        let have = env.field_float(ag, 0)?;
        env.set_field_float(ag, 0, rexuiz_game::quakec::bitor(have, ww as i32))?;
        let have = env.field_float(ag, 1)?;
        env.set_field_float(ag, 1, rexuiz_game::quakec::bitor(have, wx as i32))?;
        // `VM_CLIENTTYPE_REAL`.
        if f32::from_bits(env.call(2, &[a[0]])?[0]) == 1.0 {
            let (text, empty) = (env.string(0), env.string(1));
            // `PRINT_INFO`.
            env.call(3, &[a[0], arg(1.0), text, a[2], empty, empty])?;
        }
        Ok(Some(arg(1.0)))
    }),
};

/// `weapon_thrown_think()` (`server/weapon.qc`): a thrown weapon, once
/// away from its thrower, can be picked up by anyone (a trigger without
/// owner) and fades after `g_weapon_thrown_lifetime`.
pub(super) const WEAPON_THROWN_THINK: Rule = Rule {
    function: "weapon_thrown_think",
    cvar: "sv_rust_helpers",
    code: 0xbd20dca6984ce98c,
    parms: &[],
    returns: 0,
    fields: &["solid", "owner"],
    globals: &["self", "time", "g_weapon_thrown_lifetime"],
    calls: &["entity_fade_setup"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        // `VM_SOLID_TRIGGER`.
        env.set_field_float(me, 0, 1.0)?;
        env.set_field(me, 1, 0)?;
        let until = env.global_float(1) + env.global_float(2);
        env.call(0, &[ent(me), arg(until), arg(1.0)])?;
        done(env)
    }),
};

/// `item_counter_field_name(it)` (`server/item.qc`): the name of an
/// ammo's item flag (`ITEM_SHELLS` 256, `NAILS` 512, `ROCKETS` 1024,
/// `CELLS` 2048), none (null) for others.
pub(super) const ITEM_COUNTER_FIELD_NAME: Rule = Rule {
    function: "item_counter_field_name",
    cvar: "sv_rust_helpers",
    code: 0x4402a6cc69011fac,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &[],
    strings: &["shells", "nails", "rockets", "cells"],
    run: RuleRun::Acts(|env, a| {
        let k = match f32::from_bits(a[0][0]) {
            256.0 => 0,
            512.0 => 1,
            1024.0 => 2,
            2048.0 => 3,
            _ => return Ok(Some([0; 3])),
        };
        Ok(Some(env.string(k)))
    }),
};

/// `item_counter_field(it)` (`server/item.qc`): the field counting an
/// item flag's amount: the four ammos, `ITEM_HEALTH` (32768) and
/// `ITEM_ARMOR` (8192); none (0) for others.
pub(super) const ITEM_COUNTER_FIELD: Rule = Rule {
    function: "item_counter_field",
    cvar: "sv_rust_helpers",
    code: 0x1b9fa0c7fd28271b,
    parms: &[1],
    returns: 1,
    fields: &["ammo_shells", "ammo_nails", "ammo_rockets", "ammo_cells", "health", "armorvalue"],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let k = match f32::from_bits(a[0][0]) {
            256.0 => 0,
            512.0 => 1,
            1024.0 => 2,
            2048.0 => 3,
            32768.0 => 4,
            8192.0 => 5,
            _ => return Ok(Some([0; 3])),
        };
        Ok(Some([env.field_ofs(k), 0, 0]))
    }),
};

/// `item_generic_pickupevalfunc(player, item)` (`server/item.qc`): an
/// item's base value to the bots (`bot_pickupbasevalue`).
pub(super) const ITEM_GENERIC_PICKUPEVALFUNC: Rule = Rule {
    function: "item_generic_pickupevalfunc",
    cvar: "sv_rust_helpers",
    code: 0xbe3c1c140343e36a,
    parms: &[1, 1],
    returns: 1,
    fields: &["bot_pickupbasevalue"],
    globals: &[],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| Ok(Some([env.field(a[1][0], 0)?, 0, 0]))),
};

/// The warp zones' stand-ins (`server/warpzone.qc`) without warp zones:
/// `warpzone_refsys_transform_velocity_stub(from, to, vel)` and
/// `_origin_stub(from, to, org)` return the vector as it is,
/// `warpzone_refsys_copy_stub(e, e_orig)` does nothing.
macro_rules! stub_rule {
    ($rule:ident, $name:literal, $code:literal, $parms:expr, $returns:literal) => {
        pub(super) const $rule: Rule = Rule {
            function: $name,
            cvar: "sv_rust_helpers",
            code: $code,
            parms: $parms,
            returns: $returns,
            fields: &[],
            globals: &[],
            calls: &[],
            strings: &[],
            run: RuleRun::Acts(|env, a| if $returns == 3 { Ok(Some(a[2])) } else { done(env) }),
        };
    };
}

stub_rule!(WARPZONE_REFSYS_TRANSFORM_VELOCITY_STUB, "warpzone_refsys_transform_velocity_stub", 0x43cd1fe2aaa1fc70, &[1, 1, 3], 3);
stub_rule!(WARPZONE_REFSYS_TRANSFORM_ORIGIN_STUB, "warpzone_refsys_transform_origin_stub", 0x43cd1fe2aaa1fc70, &[1, 1, 3], 3);
stub_rule!(WARPZONE_REFSYS_COPY_STUB, "warpzone_refsys_copy_stub", 0x44a413d5826d1d14, &[1, 1], 0);

/// `entity_move_out_of_solid_with_type(e, t)` (`server/entity.qc`):
/// whether `e` is free (its box traced in place with move type `t`) or
/// could be moved out (`entity_move_out_of_solid_to`, by its size, toward
/// +x, +y, -x, -y, the four diagonals, up then down: the first that
/// works).
pub(super) const ENTITY_MOVE_OUT_OF_SOLID_WITH_TYPE: Rule = Rule {
    function: "entity_move_out_of_solid_with_type",
    cvar: "sv_rust_helpers",
    code: 0xf68ebbb2aa7d919f,
    parms: &[1, 1],
    returns: 1,
    fields: &["origin", "mins", "maxs"],
    globals: &["trace_startsolid"],
    calls: &["vm_tracebox", "entity_move_out_of_solid_to"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        const DIRECTIONS: [[f32; 3]; 10] = [
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [-1.0, 0.0, 0.0],
            [0.0, -1.0, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, -1.0, 0.0],
            [-1.0, 1.0, 0.0],
            [-1.0, -1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.0, 0.0, -1.0],
        ];
        let e = a[0][0];
        let (o, m0, m1) = (env.field_vector(e, 0)?, env.field_vector(e, 1)?, env.field_vector(e, 2)?);
        env.call(0, &[o, m0, m1, o, a[1], ent(e)])?;
        if !env.global_true(0) {
            return Ok(Some(arg(1.0)));
        }
        for to in DIRECTIONS {
            if Vm::truth(env.call(1, &[ent(e), m0, m1, a[1], bits(to)])?[0]) {
                return Ok(Some(arg(1.0)));
            }
        }
        Ok(Some(arg(0.0)))
    }),
};

/// `entity_move_out_of_solid_to(e, m0, m1, t, to)` (`server/entity.qc`):
/// whether `e`, its box `m0`..`m1` moved by `to` times its size, is free
/// there; then traced back toward its origin and put where it stops.
pub(super) const ENTITY_MOVE_OUT_OF_SOLID_TO: Rule = Rule {
    function: "entity_move_out_of_solid_to",
    cvar: "sv_rust_helpers",
    code: 0x42e8eede3d98c3fb,
    parms: &[1, 3, 3, 1, 3],
    returns: 1,
    fields: &["origin"],
    globals: &["trace_startsolid", "trace_endpos"],
    calls: &["vm_tracebox", "setorigin"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let e = a[0][0];
        let (m0, m1, mut to) = (vec(a[1]), vec(a[2]), vec(a[4]));
        for i in 0..3 {
            to[i] *= m1[i] - m0[i];
        }
        let o = env.field_vec(e, 0)?;
        let from = std::array::from_fn(|i| o[i] + to[i]);
        env.call(0, &[bits(from), a[1], a[2], bits(o), a[3], ent(e)])?;
        if env.global_true(0) {
            return Ok(Some(arg(0.0)));
        }
        let end = env.global_vec(1);
        env.call(1, &[ent(e), bits(end)])?;
        Ok(Some(arg(1.0)))
    }),
};

/// `target_location_find_nearest(point, field, value, axismod)`
/// (`server/target.qc`): among the entities whose `field` is `value`, the
/// nearest to `point` (each axis's distance scaled by `axismod`) that
/// `point` sees (a trace without monsters reaching it); the nearest
/// unseen when none is seen, the world when there are none. The nearest
/// `TARGET_LOCATION_NEAREST_ENTITIES_COUNT` (4) are kept sorted in the
/// `target_location_nearest_length` and `_entity` arrays through their
/// accessors, as the QuakeC: its shift writes one slot past their end.
/// Switched by `sv_rust_helpers`.
pub(super) const TARGET_LOCATION_FIND_NEAREST: Rule = Rule {
    function: "target_location_find_nearest",
    cvar: "sv_rust_helpers",
    code: 0x740591b56d16e5a1,
    parms: &[3, 1, 1, 3],
    returns: 1,
    fields: &["origin"],
    globals: &["TARGET_LOCATION_NEAREST_ENTITIES_COUNT", "trace_fraction"],
    calls: &["find", "vlen", "target_location_nearest_length##GET", "target_location_nearest_length##SET", "target_location_nearest_entity##GET", "target_location_nearest_entity##SET", "vm_traceline"],
    strings: &[],
    run: RuleRun::Acts(target_location_find_nearest),
};

/// `entity(vector point, .string field, string value, vector axismod)`.
fn target_location_find_nearest(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const ORIGIN: usize = 0;
    const G_COUNT: usize = 0;
    const G_TRACE_FRACTION: usize = 1;
    const F_FIND: usize = 0;
    const F_VLEN: usize = 1;
    const F_LEN_GET: usize = 2;
    const F_LEN_SET: usize = 3;
    const F_ENT_GET: usize = 4;
    const F_ENT_SET: usize = 5;
    const F_TRACELINE: usize = 6;
    let (point, field, value, axismod) = (vec(a[0]), a[1], a[2], vec(a[3]));
    let get = |env: &mut RuleEnv, k: usize, i: f32| -> anyhow::Result<u32> { Ok(env.call(k, &[arg(i)])?[0]) };
    let mut num_nearest = 0.0f32;
    let mut head = env.call(F_FIND, &[[0; 3], field, value])?[0];
    while Vm::truth(head) {
        let o = env.field_vec(head, ORIGIN)?;
        let d: [f32; 3] = std::array::from_fn(|k| o[k] - point[k]);
        // `dist_x * axismod_x * '1 0 0' + ... * '0 1 0' + ... * '0 0 1'`.
        let (x, y, z) = (d[0] * axismod[0], d[1] * axismod[1], d[2] * axismod[2]);
        let (vx, vy, vz) = ([x, x * 0.0, x * 0.0], [y * 0.0, y, y * 0.0], [z * 0.0, z * 0.0, z]);
        let dist: [f32; 3] = std::array::from_fn(|k| (vx[k] + vy[k]) + vz[k]);
        let len = f32::from_bits(env.call(F_VLEN, &[bits(dist)])?[0]);
        let mut i = 0.0f32;
        while i < num_nearest {
            if len < f32::from_bits(get(env, F_LEN_GET, i)?) {
                break;
            }
            i += 1.0;
        }
        let count = env.global_float(G_COUNT);
        if i < count {
            let mut j = count - 1.0;
            while j >= i {
                let l = get(env, F_LEN_GET, j)?;
                env.call(F_LEN_SET, &[arg(j + 1.0), [l, 0, 0]])?;
                let e = get(env, F_ENT_GET, j)?;
                env.call(F_ENT_SET, &[arg(j + 1.0), ent(e)])?;
                j -= 1.0;
            }
            env.call(F_LEN_SET, &[arg(i), arg(len)])?;
            env.call(F_ENT_SET, &[arg(i), ent(head)])?;
            if num_nearest < env.global_float(G_COUNT) {
                num_nearest += 1.0;
            }
        }
        head = env.call(F_FIND, &[ent(head), field, value])?[0];
    }
    let mut i = 0.0f32;
    while i < num_nearest {
        let e = get(env, F_ENT_GET, i)?;
        let to = env.field_vector(e, ORIGIN)?;
        env.call(F_TRACELINE, &[bits(point), to, arg(1.0), [0; 3]])?;
        if env.global_float(G_TRACE_FRACTION) == 1.0 {
            return Ok(Some([get(env, F_ENT_GET, i)?, 0, 0]));
        }
        i += 1.0;
    }
    if num_nearest == 0.0 {
        return Ok(Some([0; 3]));
    }
    Ok(Some([get(env, F_ENT_GET, 0.0)?, 0, 0]))
}

/// The colours of `colormap_palette_color`'s colours 0 to 14, as the
/// progs store them (bits of `f32`).
const PALETTE: [[u32; 3]; 15] = [
    [0x3f4ccccd, 0x3f4ccccd, 0x3f4ccccd],
    [0x3f19999a, 0x3ecccccd, 0],
    [0, 0x3f800000, 0x3f008084],
    [0, 0x3f800000, 0],
    [0x3f800000, 0, 0],
    [0, 0x3f28a8b1, 0x3f800000],
    [0, 0x3f800000, 0x3f800000],
    [0x3f008084, 0x3f800000, 0],
    [0x3f008084, 0, 0x3f800000],
    [0x3f800000, 0, 0x3f800000],
    [0x3f800000, 0, 0x3f008084],
    [0x3f19999a, 0x3f19999a, 0x3f19999a],
    [0x3f800000, 0x3f800000, 0],
    [0, 0x3ea0a090, 0x3f800000],
    [0x3f800000, 0x3f008084, 0],
];

/// `colormap_palette_color(c, isPants)` (`common/colormap.qc`): the
/// colour of palette entry `c` (0 to 14); 15 cycles through the colours
/// with `time` (its pants and shirt in different phases and speeds);
/// black for others. The cycle's constants are the progs' own: FTEQCC
/// turned `time / e` and `time / pi` into products by their inverses and
/// dropped the `+ 0`. Switched by `sv_rust_helpers`.
pub(super) const COLORMAP_PALETTE_COLOR: Rule = Rule {
    function: "colormap_palette_color",
    cvar: "sv_rust_helpers",
    code: 0x381d978394d19561,
    parms: &[1, 1],
    returns: 3,
    fields: &[],
    globals: &["time"],
    calls: &["sin"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let c = f32::from_bits(a[0][0]);
        if c != 15.0 {
            let k = (0..15).find(|&k| k as f32 == c);
            return Ok(Some(k.map_or([0; 3], |k| PALETTE[k])));
        }
        let f = |b: u32| f32::from_bits(b);
        // `1 / e` and its phases, `1 / pi` and its phases.
        let (rate, phases): (f32, [Option<f32>; 3]) = if f32::from_bits(a[1][0]) != 0.0 {
            (f(0x3ebc5ab2), [None, Some(f(0x40060a92)), Some(f(0x40860a92))])
        } else {
            (f(0x3ea2f983), [Some(f(0x40a78d36)), Some(f(0x40490fdb)), Some(f(0x3f860a92))])
        };
        let mut parts = [[0.0f32; 3]; 3];
        for (k, phase) in phases.into_iter().enumerate() {
            let t = env.global_float(0) * rate;
            let x = phase.map_or(t, |p| t + p);
            let s = f32::from_bits(env.call(0, &[arg(x)])?[0]);
            let v = f(0x3f008312) + f(0x3efef9db) * s;
            parts[k] = std::array::from_fn(|i| if i == k { 1.0 * v } else { 0.0 * v });
        }
        Ok(Some(bits(std::array::from_fn(|i| (parts[0][i] + parts[1][i]) + parts[2][i]))))
    }),
};

/// `world_get_min_max(mode)` (`server/world.qc`): the world's bounds
/// (`world_min`, `world_max`) from its box; with `mode`, each side
/// narrowed to where a slab of the box, traced across from that side
/// through the world only (`TRACE_MOVE_WORLDONLY`, 3), first meets it
/// (unless it starts in a solid). The QuakeC's vectors are built as it
/// builds them (`'0 1 0' * y + '0 0 1' * z`). Switched by
/// `sv_rust_helpers`.
pub(super) const WORLD_GET_MIN_MAX: Rule = Rule {
    function: "world_get_min_max",
    cvar: "sv_rust_helpers",
    code: 0xd9c9a0465aec1bae,
    parms: &[1],
    returns: 0,
    fields: &["absmin", "absmax"],
    globals: &["world_min", "world_max", "trace_startsolid", "trace_endpos"],
    calls: &["vm_tracebox"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let (mi, ma) = (env.field_vec(0, 0)?, env.field_vec(0, 1)?);
        env.set_global_vec(0, mi);
        env.set_global_vec(1, ma);
        if f32::from_bits(a[0][0]) == 0.0 {
            return done(env);
        }
        // `'1 0 0' * x` and the like.
        let unit = |axis: usize, v: f32| -> [f32; 3] { std::array::from_fn(|i| if i == axis { 1.0 * v } else { 0.0 * v }) };
        let sum = |p: [f32; 3], q: [f32; 3]| -> [f32; 3] { std::array::from_fn(|i| p[i] + q[i]) };
        // Each axis, from the low side then the high side: the start's
        // and end's coordinates and the target bound (0 low, 1 high).
        for (axis, (from, to), target) in [(0, (mi, ma), 0), (1, (mi, ma), 0), (2, (mi, ma), 0), (0, (ma, mi), 1), (1, (ma, mi), 1), (2, (ma, mi), 1)] {
            let (b, c) = ((axis + 1) % 3, (axis + 2) % 3);
            // The other two axes in increasing order, as the QuakeC.
            let (b, c) = (b.min(c), b.max(c));
            let start = unit(axis, from[axis]);
            let lo = sum(unit(b, mi[b]), unit(c, mi[c]));
            let hi = sum(unit(b, ma[b]), unit(c, ma[c]));
            let end = unit(axis, to[axis]);
            env.call(0, &[bits(start), bits(lo), bits(hi), bits(end), arg(3.0), [0; 3]])?;
            if !env.global_true(2) {
                let mut bound = env.global_vec(target);
                bound[axis] = env.global_vec(3)[axis];
                env.set_global_vec(target, bound);
            }
        }
        done(env)
    }),
};

/// `client_connect` (`ClientConnect`, `server/client.qc`): a client
/// (`self`) connects. A new one may be refused
/// (`client_preconnect_abort`), else becomes a client whose demo is kept.
/// It spectates itself, an abuser gets `sv_abuserplayername`, its parms
/// are decoded, it joins without prediction nor team, it gets a score
/// (rank 1000 at first; its play time in RocketMinsta), the bots are told,
/// it plays in a campaign or when spectators are forbidden, else
/// observes. It gets the next player id; everyone hears "name#slot
/// connected"; its settings are sent and asked for, its info attached,
/// the bots' player list relinked, its join and spectate times set, its
/// timeouts given; it is warned when spectators are blocked. A real
/// client gets the map's fog (unless `sv_foginterval`), then the modes
/// and votes are told. `self` is read again after each call. Switched by
/// `sv_rust_client_put`.
pub(super) const CLIENT_CONNECT: Rule = Rule {
    function: "ClientConnect",
    cvar: "sv_rust_client_put",
    code: 0x59e0a4d7a4544984,
    parms: &[],
    returns: 0,
    fields: &["flags", "discardabledemo", "spectatee_status", "abuser", "netname", "disableclientprediction", "classname", "team", "scorekeeper", "rank", "play_time", "playerid", "spectatortime", "jointime", "allowedTimeouts"],
    globals: &[
        "self", "client_abuserplayername", "player_count", "rm_active", "SP_PLAYTIME", "time", "g_campaign", "campaign_bots_may_start", "client_playerid_last", "spectator_block",
        "g_maxplayers_spectator_blocktime", "sv_timeout_number", "sv_foginterval", "client_fog",
    ],
    calls: &[
        "client_preconnect_abort", "vm_num_for_edict", "client_parms_decode", "score_attach", "score_player_set", "score_touch", "bot_clientconnect", "plugin_forbid_specatators", "vm_ftos", "vm_strcat",
        "print_all", "client_send_stuff", "client_cvars_request", "player_info_attach", "bot_relinkplayerlist", "vm_sprint", "clienttype", "stuffcmd", "plugin_chain_client_connect_real",
        "vote_client_connect", "plugin_chain_client_connect",
    ],
    strings: &[
        "player_joining", "player", "observer", "^0#", "^4{1}^4 connected", "", "^7You have to become a player within the next ",
        " seconds, otherwise you will be kicked, because spectators aren't allowed at this time!\n", "\nfog ", "\nr_fog_exp2 0\nr_drawfog 1\n",
    ],
    run: RuleRun::Acts(client_connect),
};

/// `void(void)`.
fn client_connect(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const FLAGS: usize = 0;
    const DISCARDABLEDEMO: usize = 1;
    const SPECTATEE_STATUS: usize = 2;
    const ABUSER: usize = 3;
    const NETNAME: usize = 4;
    const DISABLECLIENTPREDICTION: usize = 5;
    const CLASSNAME: usize = 6;
    const TEAM: usize = 7;
    const SCOREKEEPER: usize = 8;
    const RANK: usize = 9;
    const PLAY_TIME: usize = 10;
    const PLAYERID: usize = 11;
    const SPECTATORTIME: usize = 12;
    const JOINTIME: usize = 13;
    const ALLOWEDTIMEOUTS: usize = 14;
    const G_SELF: usize = 0;
    const G_ABUSERNAME: usize = 1;
    const G_PLAYER_COUNT: usize = 2;
    const G_RM_ACTIVE: usize = 3;
    const G_SP_PLAYTIME: usize = 4;
    const G_TIME: usize = 5;
    const G_CAMPAIGN: usize = 6;
    const G_BOTS_MAY_START: usize = 7;
    const G_PLAYERID_LAST: usize = 8;
    const G_SPECTATOR_BLOCK: usize = 9;
    const G_BLOCKTIME: usize = 10;
    const G_TIMEOUT_NUMBER: usize = 11;
    const G_FOGINTERVAL: usize = 12;
    const G_FOG: usize = 13;
    const F_PRECONNECT_ABORT: usize = 0;
    const F_NUM_FOR_EDICT: usize = 1;
    const F_PARMS_DECODE: usize = 2;
    const F_SCORE_ATTACH: usize = 3;
    const F_SCORE_PLAYER_SET: usize = 4;
    const F_SCORE_TOUCH: usize = 5;
    const F_BOT_CLIENTCONNECT: usize = 6;
    const F_FORBID_SPECTATORS: usize = 7;
    const F_FTOS: usize = 8;
    const F_STRCAT: usize = 9;
    const F_PRINT_ALL: usize = 10;
    const F_SEND_STUFF: usize = 11;
    const F_CVARS_REQUEST: usize = 12;
    const F_INFO_ATTACH: usize = 13;
    const F_RELINK: usize = 14;
    const F_SPRINT: usize = 15;
    const F_CLIENTTYPE: usize = 16;
    const F_STUFFCMD: usize = 17;
    const F_CONNECT_REAL: usize = 18;
    const F_VOTE_CONNECT: usize = 19;
    const F_CONNECT: usize = 20;
    /// `FLAG_CLIENT`.
    const FL_CLIENT: i32 = 8;
    let me = env.global(G_SELF);
    if bitand(env.field_float(me, FLAGS)?, FL_CLIENT) == 0.0 {
        if f32::from_bits(env.call(F_PRECONNECT_ABORT, &[])?[0]) != 0.0 {
            return done(env);
        }
        let me = env.global(G_SELF);
        env.set_field_float(me, FLAGS, FL_CLIENT as f32)?;
        env.set_field_float(me, DISCARDABLEDEMO, 0.0)?;
    }
    let me = env.global(G_SELF);
    let slot = env.call(F_NUM_FOR_EDICT, &[ent(me)])?[0];
    env.set_field(me, SPECTATEE_STATUS, slot)?;
    if env.field_float(me, ABUSER)? > 0.0 {
        env.set_field(me, NETNAME, env.global(G_ABUSERNAME))?;
    }
    env.call(F_PARMS_DECODE, &[])?;
    let me = env.global(G_SELF);
    env.set_field_float(me, DISABLECLIENTPREDICTION, -1.0)?;
    env.set_field(me, CLASSNAME, env.string(0)[0])?;
    env.set_field_float(me, TEAM, -1.0)?;
    if env.global_float(G_PLAYER_COUNT) < 0.0 {
        env.set_global_float(G_PLAYER_COUNT, 0.0);
    }
    env.call(F_SCORE_ATTACH, &[ent(me)])?;
    let me = env.global(G_SELF);
    let keeper = env.field(me, SCOREKEEPER)?;
    if env.field_float(keeper, RANK)? == 0.0 {
        let keeper = env.field(me, SCOREKEEPER)?;
        env.set_field_float(keeper, RANK, 1000.0)?;
    }
    env.set_field_float(me, PLAY_TIME, 0.0)?;
    if env.global_true(G_RM_ACTIVE) {
        let (field, time) = ([env.global(G_SP_PLAYTIME), 0, 0], [env.global(G_TIME), 0, 0]);
        env.call(F_SCORE_PLAYER_SET, &[ent(me), field, time])?;
    }
    let me = env.global(G_SELF);
    env.call(F_SCORE_TOUCH, &[ent(me)])?;
    env.call(F_BOT_CLIENTCONNECT, &[])?;
    if env.global_true(G_CAMPAIGN) {
        let me = env.global(G_SELF);
        env.set_field(me, CLASSNAME, env.string(1)[0])?;
        env.set_global_float(G_BOTS_MAY_START, 1.0);
    } else if f32::from_bits(env.call(F_FORBID_SPECTATORS, &[])?[0]) != 0.0 {
        let me = env.global(G_SELF);
        env.set_field(me, CLASSNAME, env.string(1)[0])?;
    } else {
        let me = env.global(G_SELF);
        env.set_field(me, CLASSNAME, env.string(2)[0])?;
    }
    let me = env.global(G_SELF);
    let id = env.global_float(G_PLAYERID_LAST) + 1.0;
    env.set_global_float(G_PLAYERID_LAST, id);
    env.set_field_float(me, PLAYERID, id)?;
    // `PLAYER_NAME_WITH_SLOT(self)`: the name read first.
    let name = [env.field(me, NETNAME)?, 0, 0];
    let slot = env.call(F_NUM_FOR_EDICT, &[ent(me)])?;
    let slot = env.call(F_FTOS, &[slot])?;
    let mark = env.string(3);
    let name = env.call(F_STRCAT, &[name, mark, slot])?;
    let (text, empty) = (env.string(4), env.string(5));
    // `PRINT_INFO`.
    env.call(F_PRINT_ALL, &[arg(1.0), text, name, empty, empty])?;
    let me = env.global(G_SELF);
    env.call(F_SEND_STUFF, &[ent(me)])?;
    env.call(F_CVARS_REQUEST, &[])?;
    env.call(F_INFO_ATTACH, &[])?;
    env.call(F_RELINK, &[])?;
    let me = env.global(G_SELF);
    env.set_field(me, SPECTATORTIME, env.global(G_TIME))?;
    if env.global_true(G_SPECTATOR_BLOCK) {
        let seconds = env.call(F_FTOS, &[[env.global(G_BLOCKTIME), 0, 0]])?;
        let (head, tail) = (env.string(6), env.string(7));
        let text = env.call(F_STRCAT, &[head, seconds, tail])?;
        let me = env.global(G_SELF);
        env.call(F_SPRINT, &[ent(me), text])?;
    }
    let me = env.global(G_SELF);
    env.set_field(me, JOINTIME, env.global(G_TIME))?;
    env.set_field(me, ALLOWEDTIMEOUTS, env.global(G_TIMEOUT_NUMBER))?;
    // `VM_CLIENTTYPE_REAL`.
    if f32::from_bits(env.call(F_CLIENTTYPE, &[ent(me)])?[0]) == 1.0 {
        let fog = env.global(G_FOG);
        if env.global_float(G_FOGINTERVAL) == 0.0 && env.vm.string(fog as i32) != b"" {
            let (head, tail) = (env.string(8), env.string(9));
            let command = env.call(F_STRCAT, &[head, [env.global(G_FOG), 0, 0], tail])?;
            let me = env.global(G_SELF);
            env.call(F_STUFFCMD, &[ent(me), command])?;
        }
        env.call(F_CONNECT_REAL, &[])?;
        env.call(F_VOTE_CONNECT, &[])?;
    }
    env.call(F_CONNECT, &[])?;
    done(env)
}

/// `client_disconnect` (`ClientDisconnect`, `server/client.qc`): a
/// client (`self`) leaves. The bots and player infos are told, everyone
/// hears "name#slot disconnected"; with a `g_ragequit_message`, a real
/// player leaving a running match (not one-team, not finished) has it
/// said in chat when another real player is there to read it. It stops
/// being a client (`disconnecting`, cleared, no team), its kill indicator
/// goes, its markers, bot links and scores are dropped, its status freed,
/// its sounds cleared, its ids and flags (`abuser`, `saboteur`, `stacker`,
/// `muted`) reset; the ready count is redone, the modes and votes told,
/// the teams audited, and it leaves. One that never connected only gets a
/// warning. Switched by `sv_rust_client_put`.
pub(super) const CLIENT_DISCONNECT: Rule = Rule {
    function: "ClientDisconnect",
    cvar: "sv_rust_client_put",
    code: 0xac49e30a798e61c8,
    parms: &[],
    returns: 0,
    fields: &["flags", "netname", "classname", "just_connected", "team", "killindicator", "clientstatus", "playerid", "abuser", "saboteur", "stacker", "muted"],
    globals: &["self", "time", "map_starttime", "team_teams", "map_finished", "client_max_count"],
    calls: &[
        "print", "bot_clientdisconnect", "player_info_detach", "vm_num_for_edict", "vm_ftos", "vm_strcat", "print_all", "cvar_string", "clienttype", "nextent", "chat_print", "player_clear", "remove",
        "marker_PlayerGone", "bot_relinkplayerlist", "score_detach", "str_unzone_ifneeded", "player_sound_clear", "ready_count", "plugin_chain_client_disconnect_real", "vote_client_connect",
        "team_balance_audit", "player_leave", "client_cvars_free",
    ],
    strings: &["Warning: client_disconnect without client_connect\n", "^0#", "^4{1}^4 disconnected", "", "g_ragequit_message", "^3* ", " ", "\n", "disconnecting"],
    run: RuleRun::Acts(client_disconnect),
};

/// `void(void)`.
fn client_disconnect(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const FLAGS: usize = 0;
    const NETNAME: usize = 1;
    const CLASSNAME: usize = 2;
    const JUST_CONNECTED: usize = 3;
    const TEAM: usize = 4;
    const KILLINDICATOR: usize = 5;
    const CLIENTSTATUS: usize = 6;
    const PLAYERID: usize = 7;
    const G_SELF: usize = 0;
    const G_TIME: usize = 1;
    const G_STARTTIME: usize = 2;
    const G_TEAMS: usize = 3;
    const G_FINISHED: usize = 4;
    const G_CLIENT_MAX: usize = 5;
    const F_PRINT: usize = 0;
    const F_BOT_DISCONNECT: usize = 1;
    const F_INFO_DETACH: usize = 2;
    const F_NUM_FOR_EDICT: usize = 3;
    const F_FTOS: usize = 4;
    const F_STRCAT: usize = 5;
    const F_PRINT_ALL: usize = 6;
    const F_CVAR_STRING: usize = 7;
    const F_CLIENTTYPE: usize = 8;
    const F_NEXTENT: usize = 9;
    const F_CHAT_PRINT: usize = 10;
    const F_PLAYER_CLEAR: usize = 11;
    const F_REMOVE: usize = 12;
    const F_MARKER_GONE: usize = 13;
    const F_RELINK: usize = 14;
    const F_SCORE_DETACH: usize = 15;
    const F_UNZONE: usize = 16;
    const F_SOUND_CLEAR: usize = 17;
    const F_READY_COUNT: usize = 18;
    const F_DISCONNECT_REAL: usize = 19;
    const F_VOTE_CONNECT: usize = 20;
    const F_BALANCE_AUDIT: usize = 21;
    const F_LEAVE: usize = 22;
    const F_CVARS_FREE: usize = 23;
    /// `FLAG_CLIENT`, `VM_CLIENTTYPE_REAL`, `PRINT_INFO`.
    const FL_CLIENT: i32 = 8;
    const REAL: f32 = 1.0;
    let kind = |env: &mut RuleEnv, e: u32| -> anyhow::Result<f32> { Ok(f32::from_bits(env.call(F_CLIENTTYPE, &[ent(e)])?[0])) };
    let me = env.global(G_SELF);
    if bitand(env.field_float(me, FLAGS)?, FL_CLIENT) == 0.0 {
        let text = env.string(0);
        env.call(F_PRINT, &[text])?;
        return done(env);
    }
    env.call(F_BOT_DISCONNECT, &[])?;
    env.call(F_INFO_DETACH, &[])?;
    // `PLAYER_NAME_WITH_SLOT(self)`: the name read first.
    let me = env.global(G_SELF);
    let name = [env.field(me, NETNAME)?, 0, 0];
    let slot = env.call(F_NUM_FOR_EDICT, &[ent(me)])?;
    let slot = env.call(F_FTOS, &[slot])?;
    let mark = env.string(1);
    let name = env.call(F_STRCAT, &[name, mark, slot])?;
    let (text, empty) = (env.string(2), env.string(3));
    env.call(F_PRINT_ALL, &[arg(1.0), text, name, empty, empty])?;
    let cvar = env.string(4);
    let message = env.call(F_CVAR_STRING, &[cvar])?;
    if env.vm.string(message[0] as i32) != b"" && kind(env, env.global(G_SELF))? == REAL {
        let quitting = env.global_float(G_TIME) > env.global_float(G_STARTTIME)
            && env.global_float(G_TEAMS) != 1.0
            && !env.global_true(G_FINISHED)
            && env.field_is(env.global(G_SELF), CLASSNAME, b"player")?;
        if quitting {
            // `PLAYER_FOR_EACH_REAL(e)`: told once another real player
            // is found.
            let mut e = 0;
            loop {
                e = env.call(F_NEXTENT, &[ent(e)])?[0];
                if !Vm::truth(e) || !(f32::from_bits(env.call(F_NUM_FOR_EDICT, &[ent(e)])?[0]) <= env.global_float(G_CLIENT_MAX)) {
                    break;
                }
                if bitand(env.field_float(e, FLAGS)?, FL_CLIENT) == 0.0 || kind(env, e)? != REAL || !env.field_is(e, CLASSNAME, b"player")? {
                    continue;
                }
                if e != env.global(G_SELF) {
                    let me = env.global(G_SELF);
                    let (head, space, tail) = (env.string(5), env.string(6), env.string(7));
                    let line = env.call(F_STRCAT, &[head, [env.field(me, NETNAME)?, 0, 0], space, message, tail])?;
                    env.call(F_CHAT_PRINT, &[line])?;
                    break;
                }
            }
        }
    }
    let me = env.global(G_SELF);
    env.set_field(me, CLASSNAME, env.string(8)[0])?;
    env.call(F_PLAYER_CLEAR, &[arg(0.0)])?;
    let me = env.global(G_SELF);
    let flags = bitand(env.field_float(me, FLAGS)?, -9);
    env.set_field_float(me, FLAGS, flags)?;
    env.set_field_float(me, JUST_CONNECTED, 0.0)?;
    env.set_field_float(me, TEAM, -1.0)?;
    let indicator = env.field(me, KILLINDICATOR)?;
    if Vm::truth(indicator) {
        env.call(F_REMOVE, &[ent(indicator)])?;
    }
    env.call(F_MARKER_GONE, &[])?;
    env.call(F_RELINK, &[])?;
    let me = env.global(G_SELF);
    env.call(F_SCORE_DETACH, &[ent(me)])?;
    let me = env.global(G_SELF);
    let status = env.field(me, CLIENTSTATUS)?;
    if Vm::truth(status) {
        env.call(F_UNZONE, &[[status, 0, 0]])?;
    }
    env.call(F_SOUND_CLEAR, &[])?;
    let me = env.global(G_SELF);
    for k in PLAYERID..PLAYERID + 5 {
        env.set_field_float(me, k, 0.0)?;
    }
    env.call(F_READY_COUNT, &[])?;
    if kind(env, env.global(G_SELF))? == REAL {
        env.call(F_DISCONNECT_REAL, &[])?;
        env.call(F_VOTE_CONNECT, &[])?;
    }
    if env.global_float(G_TEAMS) > 1.0 {
        env.call(F_BALANCE_AUDIT, &[arg(0.0)])?;
    }
    env.call(F_LEAVE, &[])?;
    env.call(F_CVARS_FREE, &[])?;
    done(env)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crosses_axes() {
        assert_eq!(cross([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]), [0.0, 0.0, 1.0]);
        assert_eq!(cross([0.0, 0.0, 2.0], [3.0, 0.0, 0.0]), [0.0, 6.0, 0.0]);
        // `'1 0 0' * x` with x < 0 gives -0 elsewhere: summed with +0 it
        // is +0.
        assert_eq!(cross([0.0, 1.0, 0.0], [0.0, 0.0, -1.0]).map(f32::to_bits), [(-1.0f32).to_bits(), 0, 0]);
    }
}
