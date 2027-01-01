//! Generates `$OUT_DIR/generated.rs`: the Rust rules of the QuakeC
//! functions of `REXUIZ_QC2RS_PROGS` (a `progs.dat`) that have no
//! hand-written rule, made by `qc2rs` (`src/qc2rs.rs`). Unset, the list is
//! empty and the server runs those functions' QuakeC, as before.
//!
//! A generated rule carries its function's fingerprint: on another
//! program whose function differs, it is left out and the QuakeC runs.
//! Its cvar is `sv_rust_generated` (default 1; 0 gives all of them back
//! to QuakeC).

#[path = "src/progs.rs"]
#[allow(dead_code)]
mod progs;
#[path = "src/qc2rs.rs"]
#[allow(dead_code)]
mod qc2rs;

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::Path;

/// The functions the hand-written rules already replace: the `function:
/// "name"` of `src/rules` (a rule a macro makes is generated too, then
/// left out when installed: a function keeps its first rule).
fn hand_written(dir: &Path, names: &mut HashSet<String>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            hand_written(&path, names);
        } else if path.extension().is_some_and(|e| e == "rs") {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            for part in text.split("function: \"").skip(1) {
                if let Some(end) = part.find('"') {
                    names.insert(part[..end].to_string());
                }
            }
        }
    }
}

fn main() {
    println!("cargo::rerun-if-env-changed=REXUIZ_QC2RS_PROGS");
    println!("cargo::rerun-if-changed=src/qc2rs.rs");
    println!("cargo::rerun-if-changed=src/progs.rs");
    println!("cargo::rerun-if-changed=src/rules");
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("generated.rs");
    let mut source = String::from(qc2rs::HELPERS);
    let mut list = String::new();
    if let Ok(path) = std::env::var("REXUIZ_QC2RS_PROGS") {
        println!("cargo::rerun-if-changed={path}");
        let data = std::fs::read(&path).unwrap_or_else(|e| panic!("REXUIZ_QC2RS_PROGS {path}: {e}"));
        let progs = progs::Progs::parse(&data).unwrap_or_else(|e| panic!("REXUIZ_QC2RS_PROGS {path}: {e}"));
        let mut done = HashSet::new();
        hand_written(Path::new("src/rules"), &mut done);
        let program = qc2rs::Program::new(&progs);
        let mut seen = HashSet::new();
        for (i, f) in progs.functions.iter().enumerate() {
            let name = String::from_utf8_lossy(progs.string(f.name)).into_owned();
            if f.first_statement <= 0 || done.contains(&name) {
                continue;
            }
            if let Ok(g) = qc2rs::generate(&program, i, "sv_rust_generated") {
                // Two functions of one name: the first, as installed.
                if seen.insert(g.constant.clone()) {
                    source.push('\n');
                    source += &g.source;
                    let _ = writeln!(list, "    {},", g.constant);
                }
            }
        }
    }
    let _ = write!(source, "\n/// The generated rules, installed after the hand-written ones.\npub static GENERATED: &[Rule] = &[\n{list}];\n");
    std::fs::write(out, source).unwrap();
}
