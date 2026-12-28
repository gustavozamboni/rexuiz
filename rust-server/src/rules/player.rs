//! The players' visibility (`server/player.qc`).

use super::float;
use crate::vm::{Rule, RuleEnv, RuleRun, Vm};
use rexuiz_game::quakec::{sub, vlen};

/// `1 / 330` as FTEQCC folds `x / 330` into `x * (1 / 330)`.
const INV_330: f32 = 1.0 / 330.0;

/// `player_alpha` (`server/player.qc`): how visible player `plr` (an
/// akimbo ghost counts as its owner) is to `viewer` (or to whom a
/// spectating viewer follows), from 0.01 to 1, or -1 when not at all:
/// observers are seen only by themselves, spectators by no one, the
/// dead fully; a teammate sharing a clip group fades within 320 units;
/// then the plugins' `plugin_chain_player_alpha_mod` (invisibility,
/// cloaks, war fog...) have their say, and the player itself or a
/// flag carrier stays at 0.01 at least. Sending entities and the bots'
/// targeting call it. Switched by `sv_rust_player_alpha`.
pub(super) const PLAYER_ALPHA: Rule = Rule {
    function: "player_alpha",
    cvar: "sv_rust_player_alpha",
    parms: &[1, 1],
    returns: 1,
    fields: &["classname", "deadflag", "clientcamera", "enemy", "clipgroup", "origin"],
    globals: &[],
    calls: &["akimbo_owner", "plugin_chain_player_alpha_mod", "plugin_player_is_carrier"],
    strings: &[],
    run: RuleRun::Acts(player_alpha),
};

/// `float(entity plr, entity viewer)`.
fn player_alpha(env: &mut RuleEnv, a: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    const CLASSNAME: usize = 0;
    const DEADFLAG: usize = 1;
    const CLIENTCAMERA: usize = 2;
    const ENEMY: usize = 3;
    const CLIPGROUP: usize = 4;
    const ORIGIN: usize = 5;
    const F_AKIMBO_OWNER: usize = 0;
    const F_ALPHA_MOD: usize = 1;
    const F_IS_CARRIER: usize = 2;
    let (plr, mut viewer) = (a[0][0], a[1][0]);
    let plr = env.call(F_AKIMBO_OWNER, &[[plr, 0, 0]])?[0];
    let mut alpha = 1.0f32;
    if env.field_is(plr, CLASSNAME, b"observer")? {
        return Ok(float(if plr == viewer { alpha } else { -1.0 }));
    } else if env.field_is(plr, CLASSNAME, b"spectator")? {
        return Ok(float(-1.0));
    }
    if env.field_true(plr, DEADFLAG)? {
        return Ok(float(alpha));
    }
    // `SPECTATOR_IS_SPECTATOR`: one following another sees what it sees.
    if env.field(viewer, CLIENTCAMERA)? != viewer {
        viewer = env.field(viewer, ENEMY)?;
    }
    let clipgroup = env.field_float(plr, CLIPGROUP)?;
    if Vm::truth(clipgroup.to_bits()) && clipgroup == env.field_float(viewer, CLIPGROUP)? && plr != viewer {
        let d = vlen(sub(env.field_vec(plr, ORIGIN)?, env.field_vec(viewer, ORIGIN)?));
        if d < 320.0 {
            alpha *= (d + 10.0) * INV_330;
        }
    }
    let mut seen = f32::from_bits(env.call(F_ALPHA_MOD, &[[plr, 0, 0], [viewer, 0, 0], [alpha.to_bits(), 0, 0]])?[0]);
    let kept = plr == viewer || Vm::truth(env.call(F_IS_CARRIER, &[[plr, 0, 0]])?[0]);
    if kept && seen < 0.01 {
        seen = 0.01;
    } else if seen <= 0.0 {
        seen = -1.0;
    }
    Ok(float(seen))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fade_constant_is_fteqccs() {
        assert_eq!(INV_330.to_bits(), 0x3b46980c);
    }
}
