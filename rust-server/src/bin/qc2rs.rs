//! `qc2rs PROGS.DAT CVAR [FUNCTION...]`: Rust rules generated from the
//! QuakeC functions named (see `rexuiz_server::qc2rs`), printed on
//! standard output with their helpers; the functions it refuses listed
//! on standard error with the reason. `--all` for every function of the
//! program.

use rexuiz_server::{progs::Progs, qc2rs};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    anyhow::ensure!(args.len() >= 2, "usage: qc2rs PROGS.DAT CVAR [FUNCTION...|--all]");
    let progs = Progs::parse(&std::fs::read(&args[0])?)?;
    let program = qc2rs::Program::new(&progs);
    let names: Vec<String> = if args[2..] == ["--all".to_string()] {
        progs.functions.iter().filter(|f| f.first_statement > 0).map(|f| String::from_utf8_lossy(progs.string(f.name)).into_owned()).collect()
    } else {
        args[2..].to_vec()
    };
    print!("{}", qc2rs::HELPERS);
    let (mut made, mut refused) = (0, 0);
    for name in &names {
        let Some(i) = progs.function(name) else {
            eprintln!("{name}: not in the program");
            continue;
        };
        match qc2rs::generate(&program, i, &args[1]) {
            Ok(g) => {
                println!();
                print!("{}", g.source);
                made += 1;
            }
            Err(why) => {
                eprintln!("{name}: {why}");
                refused += 1;
            }
        }
    }
    eprintln!("{made} made, {refused} refused");
    Ok(())
}
