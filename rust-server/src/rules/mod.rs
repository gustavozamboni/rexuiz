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
//!
//! By area, each rule's declaration beside its code: `health` (health
//! and armour over time, healing), `damage` (hits, splash, players' and
//! corpses' damage, teams), `buffs` (RocketMinsta's buffs on damage) and
//! `score` (the scoreboard's order).

mod buffs;
mod damage;
mod health;
mod score;

use crate::console::Cvars;
use crate::vm::{Rule, RuleMode, RuleRun, Vm};
#[cfg(test)]
use crate::progs::{OFS_PARM0, OFS_RETURN};

/// The rules, by QuakeC function.
pub static RULES: &[Rule] = &[
    health::PLAYER_CALC_ROT_REGEN,
    damage::TEAM_IS_DIFFERENT_TEAMS,
    buffs::RM_BUFFS_TENACITY_DAMAGE,
    health::PLAYER_REGEN,
    damage::DAMAGE,
    damage::PLAYER_DAMAGE,
    damage::DAMAGE_RADIUS,
    buffs::RM_BUFFS_IGNITE_DAMAGE,
    buffs::RM_BUFFS_ARC_DAMAGE,
    buffs::RM_BUFFS_VAMPIRE_DAMAGE,
    buffs::RM_BUFFS_ENDURANCE_DAMAGE,
    buffs::RM_BUFFS_CONDUIT_DAMAGE,
    buffs::RM_BUFFS_REAPER_FRAG,
    buffs::RM_BUFFS_MEDIC_DAMAGE,
    damage::PLAYER_CORPSE_DAMAGE,
    health::RM_HEAL,
    score::SCORE_COMPARE_PLAYERS,
    score::SCORE_COMPARE_TEAMS,
];

/// A float argument's slots.
pub(super) fn arg(x: f32) -> [u32; 3] {
    [x.to_bits(), 0, 0]
}

/// An entity argument's slots.
pub(super) fn ent(e: u32) -> [u32; 3] {
    [e, 0, 0]
}

/// A vector argument's slots.
pub(super) fn vec3(v: [f32; 3]) -> [u32; 3] {
    v.map(f32::to_bits)
}

/// A float result's slots.
pub(super) fn float(x: f32) -> Option<[u32; 3]> {
    Some([x.to_bits(), 0, 0])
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
