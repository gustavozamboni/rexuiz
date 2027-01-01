//! The weapons' small pieces left in `server/weapon/`: the map spawn
//! functions of the standard weapons, the axe (the chainsaw's code), the
//! Electro's and Hagar's secondary bursts, the muzzle flash models, the Nex beam's
//! particles, the weapon list sent to clients and looked up by name, the
//! accuracy sent to a player and the best-weapon score, the two-weapon
//! mode (`g_twoweapons`). Switched by `sv_rust_weapon_bits`.
//!
//! Compatibility kept from the QuakeC as compiled:
//! - `!x` on a float compares it with 0, `if (x)` tests its bits;
//! - a weapon is listed only with a `weapon` number
//!   (`WEAPON_INFO_FOR_EACH`), the last of a name winning in
//!   `weapon_two_weapons_init`;
//! - `weapon_score_send` reads the spectated player's accuracy (`cl`'s
//!   `clientcamera` when it is another entity).

use super::{arg, ent};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};

/// A void function's result: the return slot left as it is.
fn void(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// A float result of a call.
fn f(v: [u32; 3]) -> f32 {
    f32::from_bits(v[0])
}

/// Whether the strings `a` and `b` have the same text (`==` on strings).
fn same(env: &RuleEnv, a: u32, b: u32) -> bool {
    env.vm.string(a as i32) == env.vm.string(b as i32)
}

/// `MSG_BROADCAST`, `MSG_ONE` and `MSG_ENTITY`.
const MSG_BROADCAST: f32 = 0.0;
const MSG_ONE: f32 = 1.0;
const MSG_ENTITY: f32 = 5.0;
/// `SVC_TEMPENTITY`.
const SVC_TEMPENTITY: f32 = 23.0;
/// `NET_TE_CSQC_NEXGUNBEAMPARTICLE` and `NET_TE_CSQC_WEAPON_SCORE`.
const NET_TE_CSQC_NEXGUNBEAMPARTICLE: f32 = 103.0;
const NET_TE_CSQC_WEAPON_SCORE: f32 = 134.0;
/// `WEAPON_FRAME_FIRE2`.
const WEAPON_FRAME_FIRE2: f32 = 1.0;
/// `ITEM_UNLIMITED_WEAPON_AMMO`.
const ITEM_UNLIMITED_WEAPON_AMMO: i32 = 1;
/// `WEAPON_FIRST` and `WEAPON_COUNT_EXTRA`.
const WEAPON_FIRST: f32 = 1.0;
const WEAPON_COUNT_EXTRA: f32 = 40.0;
/// `WEAPON_FLASH_UZI`, `WEAPON_FLASH_SHOTGUN` and `WEAPON_FLASH_ROCKET`.
const FLASH_UZI: f32 = 1.0;
const FLASH_SHOTGUN: f32 = 2.0;
const FLASH_ROCKET: f32 = 3.0;

/// A standard weapon's map spawn function: `weapon_defaultspawnfunc` of
/// its number.
macro_rules! weapon_spawnfunc {
    ($name:ident, $function:literal, $code:literal, $weapon:literal) => {
        #[doc = concat!("`void() ", $function, "`: `weapon_defaultspawnfunc(", stringify!($weapon), ")`.")]
        pub(super) const $name: Rule = Rule {
            function: $function,
            cvar: "sv_rust_weapon_bits",
            code: $code,
            parms: &[],
            returns: 0,
            fields: &[],
            globals: &[],
            calls: &["weapon_defaultspawnfunc"],
            strings: &[],
            run: RuleRun::Acts(|env, _| {
                env.call(0, &[arg($weapon)])?;
                void(env)
            }),
        };
    };
}

weapon_spawnfunc!(SPAWNFUNC_WEAPON_LASER, "spawnfunc_weapon_laser", 0x7a619e096713f1a3, 1.0);
weapon_spawnfunc!(SPAWNFUNC_WEAPON_SHOTGUN, "spawnfunc_weapon_shotgun", 0x1fd882adaf7816d2, 2.0);
weapon_spawnfunc!(SPAWNFUNC_WEAPON_UZI, "spawnfunc_weapon_uzi", 0xbe7eb3f720f59212, 3.0);
weapon_spawnfunc!(SPAWNFUNC_WEAPON_GRENADELAUNCHER, "spawnfunc_weapon_grenadelauncher", 0xbae0b02308bd3e52, 4.0);
weapon_spawnfunc!(SPAWNFUNC_WEAPON_ELECTRO, "spawnfunc_weapon_electro", 0x368de6f3c85336b2, 5.0);
weapon_spawnfunc!(SPAWNFUNC_WEAPON_CRYLINK, "spawnfunc_weapon_crylink", 0x64c2fcfb79d0b792, 6.0);
weapon_spawnfunc!(SPAWNFUNC_WEAPON_NEX, "spawnfunc_weapon_nex", 0x14506d3cecc6fef2, 7.0);
weapon_spawnfunc!(SPAWNFUNC_WEAPON_HAGAR, "spawnfunc_weapon_hagar", 0x3af93a36242118c9, 8.0);
weapon_spawnfunc!(SPAWNFUNC_WEAPON_ROCKETLAUNCHER, "spawnfunc_weapon_rocketlauncher", 0x24d1a44f072f4cf9, 9.0);
weapon_spawnfunc!(SPAWNFUNC_WEAPON_PORTO, "spawnfunc_weapon_porto", 0xa824f8bc78f75229, 10.0);
weapon_spawnfunc!(SPAWNFUNC_WEAPON_HOOK, "spawnfunc_weapon_hook", 0xe46bfb9a594e4509, 12.0);
weapon_spawnfunc!(SPAWNFUNC_WEAPON_HLAC, "spawnfunc_weapon_hlac", 0x3930be259495ac39, 13.0);
weapon_spawnfunc!(SPAWNFUNC_WEAPON_TUBA, "spawnfunc_weapon_tuba", 0x7b223cbbf45df969, 14.0);
weapon_spawnfunc!(SPAWNFUNC_WEAPON_CAMPINGRIFLE, "spawnfunc_weapon_campingrifle", 0x6f68542854e3a119, 15.0);
weapon_spawnfunc!(SPAWNFUNC_WEAPON_FIREBALL, "spawnfunc_weapon_fireball", 0x87daf669ebbbda49, 16.0);

/// `float(float req) weapon_axe`: the chainsaw's answer to `req`.
pub(super) const WEAPON_AXE: Rule = Rule {
    function: "weapon_axe",
    cvar: "sv_rust_weapon_bits",
    code: 0xc7e82b39572d44ce,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["weapon_chainsaw"],
    strings: &[],
    run: RuleRun::Acts(|env, a| Ok(Some(env.call(0, &[a[0]])?))),
};

/// `void(void) weapon_electro_checkattack`: while the secondary button
/// is held and more than one orb is left, another orb
/// (`weapon_electro_attack2`) every `g_balance_electro_secondary_animtime`;
/// otherwise ready.
pub(super) const WEAPON_ELECTRO_CHECKATTACK: Rule = Rule {
    function: "weapon_electro_checkattack",
    cvar: "sv_rust_weapon_bits",
    code: 0x6780f2dc75f78fc9,
    parms: &[],
    returns: 0,
    fields: &["electro_count"],
    globals: &["self", "electro_buttonatck2", "g_balance_electro_secondary_animtime"],
    calls: &["weapon_prepareattack", "weapon_electro_attack2", "weapon_thinkf", "weapon_ready", "weapon_electro_checkattack"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if env.field_float(me, 0)? > 1.0 {
            let Some(held) = env.field_by_ofs(me, env.global(1))? else { return Ok(None) };
            if Vm::truth(held) && Vm::truth(env.call(0, &[arg(1.0), arg(-1.0)])?[0]) {
                env.call(1, &[])?;
                let me = env.global(0);
                let count = env.field_float(me, 0)? - 1.0;
                env.set_field_float(me, 0, count)?;
                let again = [env.function(4), 0, 0];
                env.call(2, &[arg(WEAPON_FRAME_FIRE2), [env.global(2), 0, 0], again])?;
                return void(env);
            }
        }
        env.call(3, &[])?;
        void(env)
    }),
};

/// The Hagar's secondary burst: another rocket when `self` has the
/// ammunition (or unlimited), then `next` after the refire time; ready
/// otherwise.
fn hagar_burst(env: &mut RuleEnv, next: u32) -> anyhow::Result<Option<[u32; 3]>> {
    let me = env.global(0);
    let can = env.field_float(me, 0)? >= env.global_float(1) || rexuiz_game::quakec::bitand(env.field_float(me, 1)?, ITEM_UNLIMITED_WEAPON_AMMO) != 0.0;
    if !can {
        env.call(2, &[])?;
        return void(env);
    }
    env.call(0, &[])?;
    env.call(1, &[arg(WEAPON_FRAME_FIRE2), [env.global(2), 0, 0], [next, 0, 0]])?;
    void(env)
}

/// `void(void) weapon_hagar_burst_3`: the last rocket of a secondary
/// burst, then ready.
pub(super) const WEAPON_HAGAR_BURST_3: Rule = Rule {
    function: "weapon_hagar_burst_3",
    cvar: "sv_rust_weapon_bits",
    code: 0xc6115b5e08117b28,
    parms: &[],
    returns: 0,
    fields: &["ammo_rockets", "items"],
    globals: &["self", "g_balance_hagar_secondary_ammo", "g_balance_hagar_secondary_refire"],
    calls: &["weapon_hagar_attack2", "weapon_thinkf", "weapon_ready"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let ready = env.function(2);
        hagar_burst(env, ready)
    }),
};

/// `void(void) weapon_hagar_burst_2`: the second rocket of a secondary
/// burst, then the third (`g_balance_hagar_secondary_burst`) or ready.
pub(super) const WEAPON_HAGAR_BURST_2: Rule = Rule {
    function: "weapon_hagar_burst_2",
    cvar: "sv_rust_weapon_bits",
    code: 0xa0ab1e47b9f7cde2,
    parms: &[],
    returns: 0,
    fields: &["ammo_rockets", "items"],
    globals: &["self", "g_balance_hagar_secondary_ammo", "g_balance_hagar_secondary_refire", "g_balance_hagar_secondary_burst"],
    calls: &["weapon_hagar_attack2", "weapon_thinkf", "weapon_ready", "weapon_hagar_burst_3"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let next = if env.global_true(3) { env.function(3) } else { env.function(2) };
        hagar_burst(env, next)
    }),
};

/// `void(float t) weapon_flash_precache`: the muzzle flash model of
/// kind `t` precached (the machine gun's and shotgun's, the rocket's).
pub(super) const WEAPON_FLASH_PRECACHE: Rule = Rule {
    function: "weapon_flash_precache",
    cvar: "sv_rust_weapon_bits",
    code: 0x26682771e24e07d2,
    parms: &[1],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["precache_model"],
    strings: &["models/uziflash.md3", "models/flash.md3"],
    run: RuleRun::Acts(|env, a| {
        let t = f32::from_bits(a[0][0]);
        if t == FLASH_UZI || t == FLASH_SHOTGUN {
            env.call(0, &[env.string(0)])?;
        } else if t == FLASH_ROCKET {
            env.call(0, &[env.string(1)])?;
        }
        void(env)
    }),
};

/// `void(vector start, vector endpos, vector to)
/// weapon_nex_beam_particles`: a Nex beam's whoosh, then its particles
/// from `start` to `endpos` to everyone.
pub(super) const WEAPON_NEX_BEAM_PARTICLES: Rule = Rule {
    function: "weapon_nex_beam_particles",
    cvar: "sv_rust_weapon_bits",
    code: 0xc6ecaa1a8e221dfc,
    parms: &[3, 3, 3],
    returns: 0,
    fields: &[],
    globals: &[],
    calls: &["weapon_nex_whoosh", "vm_WriteByte", "vm_WriteCoord"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let (start, end) = (a[0], a[1]);
        env.call(0, &[start, end])?;
        env.call(1, &[arg(MSG_BROADCAST), arg(SVC_TEMPENTITY)])?;
        env.call(1, &[arg(MSG_BROADCAST), arg(NET_TE_CSQC_NEXGUNBEAMPARTICLE)])?;
        for v in start.into_iter().chain(end) {
            env.call(2, &[arg(MSG_BROADCAST), [v, 0, 0]])?;
        }
        void(env)
    }),
};

/// The next weapon of the chain after `e` (`WEAPON_INFO_FOR_EACH`: from
/// `weapon_info_chain` along `enemy`, those with a `weapon` number), 0
/// at the end: `chain` the global's place, `weapon` and `enemy` the
/// fields'.
fn next_weapon(env: &RuleEnv, e: Option<u32>, chain: usize, weapon: usize, enemy: usize) -> anyhow::Result<u32> {
    let mut e = match e {
        None => env.global(chain),
        Some(e) => env.field(e, enemy)?,
    };
    while Vm::truth(e) && !env.field_true(e, weapon)? {
        e = env.field(e, enemy)?;
    }
    Ok(if Vm::truth(e) { e } else { 0 })
}

/// `void(void) weapon_info_send`: the weapon list's message: the low
/// ammunition levels and warning, then each weapon's number, impulse,
/// items, name and ammunition kind, ending with 0.
pub(super) const WEAPON_INFO_SEND: Rule = Rule {
    function: "weapon_info_send",
    cvar: "sv_rust_weapon_bits",
    code: 0x626462747ae5abbb,
    parms: &[],
    returns: 0,
    fields: &["weapon", "enemy", "impulse", "items", "netname", "ammo_rockets"],
    globals: &[
        "weapon_info_chain",
        "g_weapon_ammo_shells_low",
        "g_weapon_ammo_rockets_low",
        "g_weapon_ammo_cells_low",
        "g_weapon_ammo_bullets_low",
        "g_weapon_ammo_warning",
    ],
    calls: &["vm_WriteByte", "net_write_int24", "vm_WriteString", "vm_WriteShort"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        for g in 1..6 {
            env.call(0, &[arg(MSG_ENTITY), [env.global(g), 0, 0]])?;
        }
        let mut e = next_weapon(env, None, 0, 0, 1)?;
        while e != 0 {
            env.call(0, &[arg(MSG_ENTITY), [env.field(e, 0)?, 0, 0]])?;
            env.call(0, &[arg(MSG_ENTITY), [env.field(e, 2)?, 0, 0]])?;
            env.call(1, &[arg(MSG_ENTITY), [env.field(e, 3)?, 0, 0]])?;
            env.call(2, &[arg(MSG_ENTITY), [env.field(e, 4)?, 0, 0]])?;
            env.call(3, &[arg(MSG_ENTITY), [env.field(e, 5)?, 0, 0]])?;
            e = next_weapon(env, Some(e), 0, 0, 1)?;
        }
        env.call(0, &[arg(MSG_ENTITY), arg(0.0)])?;
        void(env)
    }),
};

/// `entity(string s) weapon_info_by_name`: the weapon named `s`, the
/// world when none.
pub(super) const WEAPON_INFO_BY_NAME: Rule = Rule {
    function: "weapon_info_by_name",
    cvar: "sv_rust_weapon_bits",
    code: 0x229e13cb07ffc8eb,
    parms: &[1],
    returns: 1,
    fields: &["weapon", "enemy", "netname"],
    globals: &["weapon_info_chain"],
    calls: &[],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let mut e = next_weapon(env, None, 0, 0, 1)?;
        while e != 0 {
            if same(env, env.field(e, 2)?, a[0][0]) {
                return Ok(Some([e, 0, 0]));
            }
            e = next_weapon(env, Some(e), 0, 0, 1)?;
        }
        Ok(Some([0, 0, 0]))
    }),
};

/// `void(entity cl) weapon_score_send`: a real client's accuracy
/// message (that of the player it spectates): each weapon fired, its
/// shots and hits, ending with 0.
pub(super) const WEAPON_SCORE_SEND: Rule = Rule {
    function: "weapon_score_send",
    cvar: "sv_rust_weapon_bits",
    code: 0x1d2a5cf10d7488f1,
    parms: &[1],
    returns: 0,
    fields: &["clientcamera"],
    globals: &["msg_entity"],
    calls: &["clienttype", "vm_WriteByte", "bullets_fired##GETFP", "vm_WriteShort", "bullets_hit##GETFP"],
    strings: &[],
    run: RuleRun::Acts(|env, a| {
        let cl = a[0][0];
        if f(env.call(0, &[ent(cl)])?) != 1.0 {
            return void(env);
        }
        env.set_global(0, cl);
        let camera = env.field(cl, 0)?;
        let src = if camera != cl { camera } else { cl };
        env.call(1, &[arg(MSG_ONE), arg(SVC_TEMPENTITY)])?;
        env.call(1, &[arg(MSG_ONE), arg(NET_TE_CSQC_WEAPON_SCORE)])?;
        let mut w = WEAPON_FIRST;
        while w < WEAPON_COUNT_EXTRA {
            let ofs = env.call(2, &[arg(w)])?[0];
            let Some(fired) = env.field_by_ofs(src, ofs)? else { anyhow::bail!("field {ofs} past the entity's fields") };
            if Vm::truth(fired) {
                env.call(1, &[arg(MSG_ONE), arg(w)])?;
                env.call(3, &[arg(MSG_ONE), [fired, 0, 0]])?;
                let ofs = env.call(4, &[arg(w)])?[0];
                let Some(hits) = env.field_by_ofs(src, ofs)? else { anyhow::bail!("field {ofs} past the entity's fields") };
                env.call(3, &[arg(MSG_ONE), [hits, 0, 0]])?;
            }
            w += 1.0;
        }
        env.call(1, &[arg(MSG_ONE), arg(0.0)])?;
        void(env)
    }),
};

/// `void(void) weapon_score_score_basics_end`: the best weapon's score
/// column (`bestwep`) registered, then the next score setup.
pub(super) const WEAPON_SCORE_SCORE_BASICS_END: Rule = Rule {
    function: "weapon_score_score_basics_end",
    cvar: "sv_rust_weapon_bits",
    code: 0x5b58b1f2313da7ae,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["WEAPON_SCORE", "weapon_score_score_basics_end_next"],
    calls: &["score_register"],
    strings: &["bestwep"],
    run: RuleRun::Acts(|env, _| {
        if env.global(1) == 0 {
            return Ok(None);
        }
        let column = env.call(0, &[env.string(0), arg(0.0)])?;
        env.set_global(0, column[0]);
        env.call_function(env.global(1) as usize, &[])?;
        void(env)
    }),
};

/// `void(void) weapon_score_init`: `g_score_bestweapon` cached; set, the
/// best weapon's column joins the score setup.
pub(super) const WEAPON_SCORE_INIT: Rule = Rule {
    function: "weapon_score_init",
    cvar: "sv_rust_weapon_bits",
    code: 0xec539d9683bf759b,
    parms: &[],
    returns: 0,
    fields: &[],
    globals: &["g_score_bestweapon", "weapon_score_score_basics_end_next", "plugin_chain_score_basics_end"],
    calls: &["cvar", "weapon_score_score_basics_end"],
    strings: &["g_score_bestweapon"],
    run: RuleRun::Acts(|env, _| {
        let v = env.call(0, &[env.string(0)])?;
        env.set_global(0, v[0]);
        if env.global_true(0) {
            let chain = env.global(2);
            env.set_global(1, chain);
            let hook = env.function(1);
            env.set_global(2, hook);
        }
        void(env)
    }),
};

/// `void() weapon_two_weapons_init`: the two-weapon mode's weapon
/// (`g_twoweapons`, by name); with one, the buttons swapped by
/// `g_twoweapons_invert_buttons` and the mode's think chained to the
/// players'.
pub(super) const WEAPON_TWO_WEAPONS_INIT: Rule = Rule {
    function: "weapon_two_weapons_init",
    cvar: "sv_rust_weapon_bits",
    code: 0x5baeead2a218fb25,
    parms: &[],
    returns: 0,
    fields: &["weapon", "enemy", "netname", "button3", "button0"],
    globals: &[
        "weapon_info_chain",
        "g_twoweapons",
        "twoweapons_buttonatck1",
        "twoweapons_buttonatck2",
        "weapon_two_weapons_player_think_next",
        "plugin_chain_player_think",
    ],
    calls: &["cvar_string", "cvar", "weapon_two_weapons_player_think"],
    strings: &["g_twoweapons", "g_twoweapons_invert_buttons"],
    run: RuleRun::Acts(|env, _| {
        let name = env.call(0, &[env.string(0)])?[0];
        let mut e = next_weapon(env, None, 0, 0, 1)?;
        while e != 0 {
            if same(env, name, env.field(e, 2)?) {
                let w = env.field(e, 0)?;
                env.set_global(1, w);
            }
            e = next_weapon(env, Some(e), 0, 0, 1)?;
        }
        if !env.global_true(1) {
            return void(env);
        }
        if Vm::truth(env.call(1, &[env.string(1)])?[0]) {
            let (b3, b0) = (env.field_ofs(3), env.field_ofs(4));
            env.set_global(2, b3);
            env.set_global(3, b0);
        }
        let chain = env.global(5);
        env.set_global(4, chain);
        let hook = env.function(2);
        env.set_global(5, hook);
        void(env)
    }),
};

/// `void() weapon_two_weapons_player_think`: in the two-weapon mode, the
/// first attack button switches to the mode's weapon, the second back
/// to the last other weapon (or the next one); then the next player
/// think.
pub(super) const WEAPON_TWO_WEAPONS_PLAYER_THINK: Rule = Rule {
    function: "weapon_two_weapons_player_think",
    cvar: "sv_rust_weapon_bits",
    code: 0x8b220defbb8e8bc3,
    parms: &[],
    returns: 0,
    fields: &["switchweapon", "cnt"],
    globals: &["self", "twoweapons_buttonatck1", "twoweapons_buttonatck2", "g_twoweapons", "weapon_two_weapons_player_think_next"],
    calls: &["weapon_switch", "weapon_next"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        let me = env.global(0);
        if env.global(4) == 0 {
            return Ok(None);
        }
        let Some(first) = env.field_by_ofs(me, env.global(1))? else { return Ok(None) };
        if Vm::truth(first) {
            env.call(0, &[[env.global(3), 0, 0]])?;
        } else {
            let Some(second) = env.field_by_ofs(me, env.global(2))? else { return Ok(None) };
            if Vm::truth(second) {
                let switch = env.field_float(me, 0)?;
                if switch == 0.0 || switch == env.global_float(3) {
                    let last = env.field(me, 1)?;
                    if Vm::truth(last) && f32::from_bits(last) != env.global_float(3) {
                        env.call(0, &[[last, 0, 0]])?;
                        let me = env.global(0);
                        if env.field_float(me, 0)? != f32::from_bits(last) {
                            env.call(1, &[arg(0.0)])?;
                        }
                    } else {
                        env.call(1, &[arg(0.0)])?;
                    }
                }
            }
        }
        env.call_function(env.global(4) as usize, &[])?;
        void(env)
    }),
};
