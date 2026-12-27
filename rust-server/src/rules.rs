//! The game's rules done in Rust: QuakeC functions of Rexuiz's
//! `progs.dat` that the VM runs as Rust code ([`crate::vm::Rule`]), their
//! arithmetic shared with the viewer through the `rexuiz-game` crate.
//! The program is unchanged: a `progs.dat` whose function is missing or
//! has other parameters keeps its QuakeC.
//!
//! Settings, read each frame:
//!
//! - `sv_rust_rules` (default 1): 0 runs every rule's QuakeC, 1 the Rust
//!   rules, 2 both, the QuakeC result used and any Rust result that
//!   differs logged (the first 5 per rule and map) and counted. Rules
//!   that change the game's state ([`RuleRun::Acts`]) cannot run twice:
//!   2 runs their QuakeC, and the lockstep test checks them
//!   (`rust_rules_keep_games_identical` in `server.rs`);
//! - one cvar per rule (default 1), 0 giving that rule alone back to
//!   QuakeC, in every mode: see [`RULES`].
//!
//! The console command `rust_rules` lists them with their counts.

use crate::console::Cvars;
use crate::vm::{Rule, RuleCtx, RuleEnv, RuleMode, RuleRun, Vm};
#[cfg(test)]
use crate::progs::{OFS_PARM0, OFS_RETURN};
use rexuiz_game::damage::{Tenacity, different_teams, tenacity_damage};
use rexuiz_game::health::{Drift, drift_seconds, rot_regen};

/// The rules, by QuakeC function.
pub static RULES: &[Rule] = &[
    // `player_calc_rot_regen` (`server/player.qc`): health, armour and
    // jetpack fuel moving towards their stable values each frame.
    // Switched by `sv_rust_rot_regen`.
    Rule {
        function: "player_calc_rot_regen",
        cvar: "sv_rust_rot_regen",
        parms: &[1; 10],
        returns: 1,
        fields: &[],
        globals: &[],
        calls: &[],
        run: RuleRun::Reads(player_calc_rot_regen),
    },
    // `team_is_different_teams` (`server/team.qc`): whether two entities
    // are foes, asked on every hit, kill and pickup. `sv_rust_teams`.
    Rule {
        function: "team_is_different_teams",
        cvar: "sv_rust_teams",
        parms: &[1, 1],
        returns: 1,
        fields: &["team"],
        globals: &["team_teams"],
        calls: &[],
        run: RuleRun::Reads(team_is_different_teams),
    },
    // `rm_buffs_tenacity_damage` (`server/rm/buffs.qc`): the damage a
    // player with the Tenacity buff takes. `sv_rust_tenacity`.
    Rule {
        function: "rm_buffs_tenacity_damage",
        cvar: "sv_rust_tenacity",
        parms: &[1, 1, 1, 1],
        returns: 1,
        fields: &["effective_buffs"],
        globals: &["g_buffs_tenacity_takedamage", "g_buffs_tenacity_takedamage_aoe", "g_buffs_tenacity_takedamage_self"],
        calls: &[],
        run: RuleRun::Reads(rm_buffs_tenacity_damage),
    },
    // `player_regen` (`server/player.qc`): each frame, a player's health
    // and armour drift with the plugins' modifiers, and a player rotted
    // below 1 health dies (`event_damage` with `DEATH_ROT`). Its drift is
    // the Rust `player_calc_rot_regen`'s. `sv_rust_player_regen`.
    Rule {
        function: "player_regen",
        cvar: "sv_rust_player_regen",
        parms: &[],
        returns: 1,
        fields: &["health", "armorvalue", "pauseregen_finished", "pauserothealth_finished", "pauserotarmor_finished", "origin", "event_damage"],
        globals: &[
            "self",
            "time",
            "frametime",
            "plugin_player_health_armor_rot_regen",
            "plugin_player_health_max_mod",
            "plugin_player_armor_health_limit_mod",
            "plugin_player_regen_mod",
            "plugin_player_rot_mod",
            "g_balance_health_limit",
            "g_balance_health_rotstable",
            "g_balance_health_regenstable",
            "g_balance_health_regen",
            "g_balance_health_regenlinear",
            "g_balance_health_rot",
            "g_balance_health_rotlinear",
            "g_balance_armor_limit",
            "g_balance_armor_regenstable",
            "g_balance_armor_regen",
            "g_balance_armor_regenlinear",
            "g_balance_armor_rotstable",
            "g_balance_armor_rot",
            "g_balance_armor_rotlinear",
            "DEATH_ROT",
        ],
        calls: &["plugin_chain_player_health_armor_mods_set"],
        run: RuleRun::Acts(player_regen),
    },
];

/// `void()`, on `self`. Every value is read where the QuakeC reads it:
/// `event_damage` may change the player, the plugins' modifiers and the
/// time pauses before the armour's turn.
fn player_regen(env: &mut RuleEnv, _: &[[u32; 3]]) -> anyhow::Result<Option<[u32; 3]>> {
    // Fields.
    const HEALTH: usize = 0;
    const ARMOR: usize = 1;
    const PAUSE_REGEN: usize = 2;
    const PAUSE_ROT_HEALTH: usize = 3;
    const PAUSE_ROT_ARMOR: usize = 4;
    const ORIGIN: usize = 5;
    const EVENT_DAMAGE: usize = 6;
    // Globals.
    const SELF: usize = 0;
    const TIME: usize = 1;
    const FRAMETIME: usize = 2;
    const ROT_REGEN: usize = 3;
    const MAX_MOD: usize = 4;
    const LIMIT_MOD: usize = 5;
    const REGEN_MOD: usize = 6;
    const ROT_MOD: usize = 7;
    const DEATH_ROT: usize = 22;
    for k in [ROT_REGEN, MAX_MOD, LIMIT_MOD, REGEN_MOD, ROT_MOD] {
        env.set_global_float(k, 1.0);
    }
    env.call(0, &[])?;
    if env.global_true(ROT_REGEN) {
        let g = |env: &RuleEnv, k: usize| env.global_float(k);
        let me = env.global(SELF);
        let limit = g(env, 8) * g(env, LIMIT_MOD);
        let rot_stable = g(env, 9) * g(env, MAX_MOD);
        let regen_stable = g(env, 10) * g(env, MAX_MOD);
        let (now, frame) = (g(env, TIME), g(env, FRAMETIME));
        let regen = Drift { stable: regen_stable, factor: g(env, 11), linear: g(env, 12), seconds: drift_seconds(g(env, REGEN_MOD), frame, now, env.field_float(me, PAUSE_REGEN)?) };
        let rot = Drift { stable: rot_stable, factor: g(env, 13), linear: g(env, 14), seconds: drift_seconds(g(env, ROT_MOD), frame, now, env.field_float(me, PAUSE_ROT_HEALTH)?) };
        let health = rot_regen(env.field_float(me, HEALTH)?, regen, rot, limit);
        env.set_field_float(me, HEALTH, health)?;
        // Rotted to death: `self.event_damage(self, self, 1, DEATH_ROT,
        // self.origin, '0 0 0')`.
        if env.field_float(me, HEALTH)? < 1.0 {
            let event = env.field(me, EVENT_DAMAGE)? as usize;
            let args = [[me, 0, 0], [me, 0, 0], [1.0f32.to_bits(), 0, 0], [env.global(DEATH_ROT), 0, 0], env.field_vector(me, ORIGIN)?, [0, 0, 0]];
            env.call_function(event, &args)?;
        }
        let me = env.global(SELF);
        let limit = g(env, 15) * g(env, LIMIT_MOD);
        let (now, frame) = (g(env, TIME), g(env, FRAMETIME));
        let regen = Drift { stable: g(env, 16), factor: g(env, 17), linear: g(env, 18), seconds: drift_seconds(g(env, REGEN_MOD), frame, now, env.field_float(me, PAUSE_REGEN)?) };
        let rot = Drift { stable: g(env, 19), factor: g(env, 20), linear: g(env, 21), seconds: drift_seconds(g(env, ROT_MOD), frame, now, env.field_float(me, PAUSE_ROT_ARMOR)?) };
        let armor = rot_regen(env.field_float(me, ARMOR)?, regen, rot, limit);
        env.set_field_float(me, ARMOR, armor)?;
    }
    // A function without a result leaves `OFS_RETURN` as `DONE` does:
    // global 0 copied into its three slots.
    let zero = env.vm.globals[0];
    Ok(Some([zero; 3]))
}

/// A float result's slots.
fn float(x: f32) -> Option<[u32; 3]> {
    Some([x.to_bits(), 0, 0])
}

/// `float(entity a, entity b)`.
fn team_is_different_teams(ctx: &RuleCtx, a: &[[u32; 3]]) -> Option<[u32; 3]> {
    let (x, y) = (a[0][0], a[1][0]);
    let foes = different_teams(ctx.global_true(0), x, ctx.field_float(x, 0)?, y, ctx.field_float(y, 0)?);
    float(if foes { 1.0 } else { 0.0 })
}

/// `float(entity targ, entity attacker, float damage, float deathtype)`.
fn rm_buffs_tenacity_damage(ctx: &RuleCtx, a: &[[u32; 3]]) -> Option<[u32; 3]> {
    let (target, attacker) = (a[0][0], a[1][0]);
    let f = |k: usize| f32::from_bits(a[k][0]);
    let t = Tenacity { direct: ctx.global_float(0), area: ctx.global_float(1), own: ctx.global_float(2) };
    float(tenacity_damage(ctx.field_float(target, 0)?, target == attacker, f(2), f(3), t))
}

/// `float(float current, float regenstable, float regenfactor, float
/// regenlinear, float regenframetime, float rotstable, float rotfactor,
/// float rotlinear, float rotframetime, float limit)`.
fn player_calc_rot_regen(_: &RuleCtx, a: &[[u32; 3]]) -> Option<[u32; 3]> {
    let f = |k: usize| f32::from_bits(a[k][0]);
    let regen = Drift { stable: f(1), factor: f(2), linear: f(3), seconds: f(4) };
    let rot = Drift { stable: f(5), factor: f(6), linear: f(7), seconds: f(8) };
    float(rot_regen(f(0), regen, rot, f(9)))
}

/// Each rule's mode from the settings.
pub fn set_modes(vm: &mut Vm, cvars: &Cvars) {
    let mode = match cvars.number("sv_rust_rules") as i32 {
        0 => RuleMode::QuakeC,
        2 => RuleMode::Compare,
        _ => RuleMode::Rust,
    };
    for state in &mut vm.rules {
        state.mode = if cvars.number(state.rule.cvar) == 0.0 { RuleMode::QuakeC } else { mode };
    }
}

/// The `rust_rules` listing: each rule, its mode and counts since the
/// map started, then those the program left to QuakeC.
pub fn listing(vm: &Vm) -> String {
    let mut text = String::new();
    for s in &vm.rules {
        let acts = matches!(s.rule.run, RuleRun::Acts(_));
        let mode = match s.mode {
            RuleMode::QuakeC => "QuakeC",
            RuleMode::Rust => "Rust",
            RuleMode::Compare if acts => "QuakeC (acts: checked in lockstep tests, not compared)",
            RuleMode::Compare => "compare",
        };
        text += &format!(
            "{} ({} {}): {mode}, {} calls, {} by Rust, {} differences, {} without a Rust result\n",
            s.rule.function,
            s.rule.cvar,
            if s.mode == RuleMode::QuakeC { 0 } else { 1 },
            s.calls,
            s.rust,
            s.mismatches,
            s.invalid
        );
    }
    for rule in RULES.iter().filter(|r| !vm.rules.iter().any(|s| s.rule.function == r.function)) {
        text += &format!("{}: QuakeC, not in this progs.dat or with other parameters\n", rule.function);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rule_has_its_cvar() {
        let known = |name: &str| crate::engine_cvars::ENGINE_CVARS.iter().any(|c| c.0 == name);
        assert!(known("sv_rust_rules"));
        for rule in RULES {
            assert!(known(rule.cvar), "{} has no cvar {}", rule.function, rule.cvar);
        }
    }

    /// Rexuiz's own `progs.dat`, its rules installed.
    fn rexuiz_vm() -> Vm {
        let home = std::env::var("HOME").unwrap();
        let mut vfs = rexuiz_assets::vfs::Vfs::new();
        vfs.mount_game_dir(std::path::Path::new(&format!("{home}/Rexuiz/data"))).unwrap();
        let progs = crate::progs::Progs::parse(&vfs.read("progs.dat").expect("progs.dat")).unwrap();
        let mut vm = Vm::new(progs, crate::offsets::ENGINE_FIELDS, crate::offsets::ENGINE_GLOBALS, 4);
        assert!(vm.install_rules(RULES).is_empty(), "every rule fits this progs.dat");
        vm
    }

    /// Rule `name` against its QuakeC, the arguments `args` (floats or
    /// entity numbers, one slot each) set as the callers set them: the
    /// same bits.
    fn same_as_quakec(vm: &mut Vm, name: &str, args: &[u32]) {
        let i = vm.rules.iter().position(|r| r.rule.function == name).unwrap();
        let f = vm.rules[i].function;
        for (k, &a) in args.iter().enumerate() {
            let at = if k < 8 { OFS_PARM0 + k * 3 } else { vm.progs.global(&format!("EXTPARM#{}", k - 8)).unwrap().ofs as usize };
            vm.globals[at] = a;
        }
        let rust = vm.rule_result(i).expect("a Rust result")[0];
        vm.execute(f, &mut NoBuiltins).unwrap();
        assert_eq!(rust, vm.globals[OFS_RETURN], "{name}{args:?}: Rust {}, QuakeC {}", f32::from_bits(rust), vm.float(OFS_RETURN));
    }

    #[test]
    #[ignore = "needs the Rexuiz data in ~/Rexuiz/data"]
    fn rot_regen_gives_the_quakec_results() {
        let mut vm = rexuiz_vm();
        let values = [-5.0, 0.0, 0.1, 1.0, 24.9, 25.0, 74.8, 99.76, 99.8, 100.0, 100.2, 100.25, 120.0, 150.0, 199.9, 250.0, 1000.0];
        let rates = [(0.0, 0.0), (0.1, 0.0), (0.005, 0.0), (0.1, 1.0), (0.0, 4.5), (2.0, 0.0)];
        let times = [0.0, 0.0078125, 0.0333, 0.05, 1.0];
        let mut tried = 0;
        for &current in &values {
            for &(factor, linear) in &rates {
                for &t in &times {
                    for &(regen_t, rot_t) in &[(t, t), (t, 0.0), (0.0, t)] {
                        let args: [f32; 10] = [current, 100.0, factor, linear, regen_t, 100.0 + linear * 10.0, factor, linear, rot_t, 200.0];
                        same_as_quakec(&mut vm, "player_calc_rot_regen", &args.map(f32::to_bits));
                        tried += 1;
                    }
                }
            }
        }
        assert_eq!(tried, 1530);
    }

    #[test]
    #[ignore = "needs the Rexuiz data in ~/Rexuiz/data"]
    fn damage_rules_give_the_quakec_results() {
        let mut vm = rexuiz_vm();
        let field = |vm: &Vm, name: &str| vm.progs.field(name).unwrap().ofs;
        let global = |vm: &Vm, name: &str| vm.progs.global(name).unwrap().ofs as usize;
        let (team, buffs) = (field(&vm, "team"), field(&vm, "effective_buffs"));
        // Entities 1 to 3: teams 5, 5, 14.
        for (e, t) in [(1, 5.0), (2, 5.0), (3, 14.0)] {
            vm.set_field_float(e, team, t);
        }
        for teams in [0.0, 1.0, -0.0] {
            let at = global(&vm, "team_teams");
            vm.globals[at] = f32::to_bits(teams);
            for a in 1..4u32 {
                for b in 1..4u32 {
                    same_as_quakec(&mut vm, "team_is_different_teams", &[a, b]);
                }
            }
        }
        for (name, value) in [("g_buffs_tenacity_takedamage", 0.6), ("g_buffs_tenacity_takedamage_aoe", 0.35), ("g_buffs_tenacity_takedamage_self", 0.8)] {
            let at = global(&vm, name);
            vm.globals[at] = f32::to_bits(value);
        }
        let deathtypes = [0.0, 3.0, 3.0 + 512.0, 99.0, 100.0, 105.0, 113.0, 114.0, 105.0 + 256.0, 9999.0, 10000.0, 10021.0, 10022.0, 10023.0, 10021.0 + 512.0];
        for b in [0.0, 128.0, 127.0, 128.0 + 1.0 + 4096.0, 32767.0] {
            vm.set_field_float(1, buffs, b);
            for attacker in [1u32, 2] {
                for &dt in &deathtypes {
                    for damage in [0.0f32, 1.0, 37.5, 100.0] {
                        same_as_quakec(&mut vm, "rm_buffs_tenacity_damage", &[1, attacker, damage.to_bits(), f32::to_bits(dt)]);
                    }
                }
            }
        }
    }

    /// `min` and `max` (#94, #95), all the function calls.
    struct NoBuiltins;
    impl crate::vm::Builtins for NoBuiltins {
        fn call(&mut self, vm: &mut Vm, number: u32) -> anyhow::Result<()> {
            let (a, b) = (vm.parm_float(0), vm.parm_float(1));
            match number {
                94 => vm.set_return_float(if a < b { a } else { b }),
                95 => vm.set_return_float(if a > b { a } else { b }),
                n => anyhow::bail!("built-in #{n}"),
            }
            Ok(())
        }
    }
}
