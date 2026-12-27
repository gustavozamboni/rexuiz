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
//!   differs logged (the first 5 per rule and map) and counted;
//! - one cvar per rule (default 1), 0 giving that rule alone back to
//!   QuakeC, in every mode: see [`RULES`].
//!
//! The console command `rust_rules` lists them with their counts.

use crate::console::Cvars;
use crate::vm::{Rule, RuleMode, Vm};
#[cfg(test)]
use crate::progs::{OFS_PARM0, OFS_RETURN};
use rexuiz_game::health::{Drift, rot_regen};

/// The rules, by QuakeC function.
pub static RULES: &[Rule] = &[
    // `player_calc_rot_regen` (`server/player.qc`): health, armour and
    // jetpack fuel moving towards their stable values each frame.
    // Switched by `sv_rust_rot_regen`.
    Rule { function: "player_calc_rot_regen", cvar: "sv_rust_rot_regen", parms: &[1; 10], returns: 1, run: player_calc_rot_regen },
];

/// `float(float current, float regenstable, float regenfactor, float
/// regenlinear, float regenframetime, float rotstable, float rotfactor,
/// float rotlinear, float rotframetime, float limit)`.
fn player_calc_rot_regen(a: &[[u32; 3]]) -> Option<[u32; 3]> {
    let f = |k: usize| f32::from_bits(a[k][0]);
    let regen = Drift { stable: f(1), factor: f(2), linear: f(3), seconds: f(4) };
    let rot = Drift { stable: f(5), factor: f(6), linear: f(7), seconds: f(8) };
    Some([rot_regen(f(0), regen, rot, f(9)).to_bits(), 0, 0])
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
        let mode = match s.mode {
            RuleMode::QuakeC => "QuakeC",
            RuleMode::Rust => "Rust",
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

    /// Each rule against the QuakeC function it replaces, in Rexuiz's own
    /// `progs.dat`: the same bits for every argument tried.
    #[test]
    #[ignore = "needs the Rexuiz data in ~/Rexuiz/data"]
    fn rules_give_the_quakec_results() {
        let home = std::env::var("HOME").unwrap();
        let mut vfs = rexuiz_assets::vfs::Vfs::new();
        vfs.mount_game_dir(std::path::Path::new(&format!("{home}/Rexuiz/data"))).unwrap();
        let progs = crate::progs::Progs::parse(&vfs.read("progs.dat").expect("progs.dat")).unwrap();
        let mut vm = Vm::new(progs, crate::offsets::ENGINE_FIELDS, crate::offsets::ENGINE_GLOBALS, 4);
        assert!(vm.install_rules(RULES).is_empty(), "every rule fits this progs.dat");
        let f = vm.progs.function("player_calc_rot_regen").unwrap();
        let ext: Vec<usize> = (0..2).map(|k| vm.progs.global(&format!("EXTPARM#{k}")).unwrap().ofs as usize).collect();
        let values = [-5.0, 0.0, 0.1, 1.0, 24.9, 25.0, 74.8, 99.76, 99.8, 100.0, 100.2, 100.25, 120.0, 150.0, 199.9, 250.0, 1000.0];
        let rates = [(0.0, 0.0), (0.1, 0.0), (0.005, 0.0), (0.1, 1.0), (0.0, 4.5), (2.0, 0.0)];
        let times = [0.0, 0.0078125, 0.0333, 0.05, 1.0];
        let mut tried = 0;
        for &current in &values {
            for &(factor, linear) in &rates {
                for &t in &times {
                    for &(regen_t, rot_t) in &[(t, t), (t, 0.0), (0.0, t)] {
                        let args = [current, 100.0, factor, linear, regen_t, 100.0 + linear * 10.0, factor, linear, rot_t, 200.0];
                        for (k, &a) in args.iter().enumerate() {
                            // The first 8 in the parameter slots, the rest
                            // in `EXTPARM#0`…, as its callers do.
                            vm.set_float(if k < 8 { OFS_PARM0 + k * 3 } else { ext[k - 8] }, a);
                        }
                        let all: Vec<[u32; 3]> = args.iter().map(|a| [a.to_bits(), 0, 0]).collect();
                        let rust = (RULES[0].run)(&all).unwrap()[0];
                        vm.execute(f, &mut NoBuiltins).unwrap();
                        assert_eq!(rust, vm.globals[OFS_RETURN], "{args:?}: Rust {}, QuakeC {}", f32::from_bits(rust), vm.float(OFS_RETURN));
                        tried += 1;
                    }
                }
            }
        }
        assert_eq!(tried, values.len() * rates.len() * times.len() * 3);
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
