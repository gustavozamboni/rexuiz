//! RocketMinsta's buffs given to a player (`server/rm/buffs.qc`): their
//! descriptions, the announcement and the `target_buffs` entity. Switched
//! by `sv_rust_buffs_give`.

use super::{arg, ent, vec3};
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::buffs::{FIRST, LAST};
use rexuiz_game::quakec::{add, bitand, bitor, scale};

fn done(env: &RuleEnv) -> anyhow::Result<Option<[u32; 3]>> {
    Ok(Some([env.vm.globals[0]; 3]))
}

/// `string Buffs_Description(float bfs)`: a buff's description
/// (`g_buffs_<name>_description`) after its colour, lightened halfway to
/// white (`rgb_to_hexcolor`); for several buffs, theirs joined by spaces.
///
/// Compatibility: the QuakeC tests its first result, `""`, as true (a
/// string's offset, not its text), so the joined descriptions start with
/// a space.
pub(super) const BUFFS_DESCRIPTION: Rule = Rule {
    function: "Buffs_Description",
    cvar: "sv_rust_buffs_give",
    code: 0x1f7aa042a44868c1,
    parms: &[1],
    returns: 1,
    fields: &[],
    globals: &[],
    calls: &["Buffs_Description", "vm_strcat", "rm_buffs_TypeToName", "cvar_string", "rm_buffs_TypeToColor", "rgb_to_hexcolor"],
    strings: &["", " ", "g_buffs_", "_description"],
    run: RuleRun::Acts(buffs_description),
};

fn buffs_description(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const F_SELF: usize = 0;
    const F_STRCAT: usize = 1;
    const F_NAME: usize = 2;
    const F_CVAR_STRING: usize = 3;
    const F_COLOR: usize = 4;
    const F_HEX: usize = 5;
    const S_EMPTY: usize = 0;
    const S_SPACE: usize = 1;
    const S_PREFIX: usize = 2;
    const S_SUFFIX: usize = 3;
    let bfs = f32::from_bits(args[0][0]);
    if Vm::truth(bitand(bfs, (bfs - 1.0) as i32).to_bits()) {
        let mut result = env.string(S_EMPTY);
        let mut b = FIRST as f32;
        while b <= LAST as f32 {
            if Vm::truth(bitand(bfs, b as i32).to_bits()) {
                let s = env.call(F_SELF, &[arg(b)])?;
                result = if Vm::truth(result[0]) { env.call(F_STRCAT, &[result, env.string(S_SPACE), s])? } else { s };
            }
            b *= 2.0;
        }
        return Ok(Some([result[0]; 3]));
    }
    let name = env.call(F_NAME, &[arg(bfs)])?;
    let cvar = env.call(F_STRCAT, &[env.string(S_PREFIX), name, env.string(S_SUFFIX)])?;
    let d = env.call(F_CVAR_STRING, &[cvar])?;
    let c = env.call(F_COLOR, &[arg(bfs)])?.map(f32::from_bits);
    let hex = env.call(F_HEX, &[vec3(add(scale(c, 0.5), [0.5; 3]))])?;
    let r = env.call(F_STRCAT, &[hex, d])?;
    Ok(Some([r[0]; 3]))
}

/// `void(entity plr, float bfs, float tm) rm_buffs_notify`: everyone
/// told who got which buffs (and of which team, `tm` if not 0), the
/// player and their spectators shown the descriptions for 4 seconds, a
/// sound on the player.
pub(super) const RM_BUFFS_NOTIFY: Rule = Rule {
    function: "rm_buffs_notify",
    cvar: "sv_rust_buffs_give",
    code: 0x31b48db289592b90,
    parms: &[1, 1, 1],
    returns: 0,
    fields: &["netname"],
    globals: &[],
    calls: &["rm_buffs_TypeToExpandedName", "vm_strcat", "team_color_code", "team_color_name", "vm_strtoupper", "print_all", "Buffs_Description", "rm_bigprint_spec", "vm_sound"],
    strings: &["^7 + ", "^7 Buff!", " ", "", "^3{1} ^7got the {2}{3}", "You got the ", "misc/shield_respawn.wav"],
    run: RuleRun::Acts(rm_buffs_notify),
};

fn rm_buffs_notify(env: &mut RuleEnv, args: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const NETNAME: usize = 0;
    const F_EXPANDED: usize = 0;
    const F_STRCAT: usize = 1;
    const F_COLOR_CODE: usize = 2;
    const F_COLOR_NAME: usize = 3;
    const F_UPPER: usize = 4;
    const F_PRINT_ALL: usize = 5;
    const F_DESCRIPTION: usize = 6;
    const F_BIGPRINT: usize = 7;
    const F_SOUND: usize = 8;
    const S_PLUS: usize = 0;
    const S_BUFF: usize = 1;
    const S_SPACE: usize = 2;
    const S_EMPTY: usize = 3;
    const S_GOT: usize = 4;
    const S_YOU_GOT: usize = 5;
    const S_SOUND: usize = 6;
    /// `PRINT_INFO`; `CHAN_TRIGGER`, `VOL_BASE`, `ATTN_NORM`.
    const PRINT_INFO: f32 = 1.0;
    const CHAN_TRIGGER: f32 = 3.0;
    const VOL_BASE: f32 = 0.7;
    const ATTN_NORM: f32 = 0.5;
    /// How long the descriptions stay, in seconds.
    const BIGPRINT_TIME: f32 = 4.0;
    let (plr, bfs, tm) = (args[0][0], args[1], args[2]);
    let expanded = env.call(F_EXPANDED, &[bfs, env.string(S_PLUS), arg(1.0)])?;
    let bname = env.call(F_STRCAT, &[expanded, env.string(S_BUFF)])?;
    let tn = if Vm::truth(tm[0]) {
        let code = env.call(F_COLOR_CODE, &[tm])?;
        let name = env.call(F_COLOR_NAME, &[tm])?;
        let upper = env.call(F_UPPER, &[name])?;
        env.call(F_STRCAT, &[code, upper, env.string(S_SPACE)])?
    } else {
        env.string(S_EMPTY)
    };
    env.call(F_PRINT_ALL, &[arg(PRINT_INFO), env.string(S_GOT), [env.field(plr, NETNAME)?, 0, 0], tn, bname])?;
    let you = env.call(F_STRCAT, &[env.string(S_YOU_GOT), bname])?;
    let description = env.call(F_DESCRIPTION, &[bfs])?;
    env.call(F_BIGPRINT, &[ent(plr), you, description, arg(BIGPRINT_TIME)])?;
    env.call(F_SOUND, &[ent(plr), arg(CHAN_TRIGGER), env.string(S_SOUND), arg(VOL_BASE), arg(ATTN_NORM)])?;
    done(env)
}

/// `void(void) target_buffs_use`: a `target_buffs` (`self`) used by a
/// living player (`activator`) gives its buffs (`cnt` of them at random
/// if set, all but them with spawnflag 2) on top of the player's
/// (spawnflag 1) or in place of them; the player keeps the result.
///
/// Compatibility: its "and" mode is spawnflag 0 (`TBUFFS_AND`), so its
/// test is never true.
pub(super) const TARGET_BUFFS_USE: Rule = Rule {
    function: "target_buffs_use",
    cvar: "sv_rust_buffs_give",
    code: 0x19cab8d65d456282,
    parms: &[],
    returns: 0,
    fields: &["deadflag", "buffs", "cnt", "spawnflags"],
    globals: &["activator", "self"],
    calls: &["rm_randombits", "rm_buffs_give"],
    strings: &[],
    run: RuleRun::Acts(|env, _| {
        const DEADFLAG: usize = 0;
        const BUFFS: usize = 1;
        const CNT: usize = 2;
        const SPAWNFLAGS: usize = 3;
        /// `TBUFFS_AND`, `TBUFFS_OR`, `TBUFFS_NOT`.
        const AND: i32 = 0;
        const OR: i32 = 1;
        const NOT: i32 = 2;
        let (activator, me) = (env.global(0), env.global(1));
        if env.field_true(activator, DEADFLAG)? {
            return done(env);
        }
        let mut cbuffs = env.field_float(activator, BUFFS)?;
        let mut mbuffs = env.field_float(me, BUFFS)?;
        if env.field_true(me, CNT)? {
            mbuffs = f32::from_bits(env.call(0, &[arg(mbuffs), [env.field(me, CNT)?, 0, 0], arg(0.0)])?[0]);
        }
        let me = env.global(1);
        let flags = env.field_float(me, SPAWNFLAGS)?;
        let set = |m: i32| Vm::truth(bitand(flags, m).to_bits());
        if set(NOT) {
            // `~x`, compiled as `-1 - x`.
            mbuffs = -1.0 - mbuffs;
        }
        if set(AND) {
            cbuffs = bitand(cbuffs, mbuffs as i32);
        } else if set(OR) {
            cbuffs = bitor(cbuffs, mbuffs as i32);
        } else {
            env.set_field_float(activator, BUFFS, 0.0)?;
            cbuffs = mbuffs;
        }
        env.call(1, &[ent(activator), arg(cbuffs), arg(0.0)])?;
        env.set_field_float(env.global(0), BUFFS, cbuffs)?;
        done(env)
    }),
};
