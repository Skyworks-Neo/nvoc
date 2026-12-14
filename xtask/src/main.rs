//! `cargo xtask`: the one-stop development entry point for the nvoc workspace.
//!
//! Dependency-free by design; see args::HELP for the command surface.

mod args;
mod builder;
mod checker;
mod diff;
mod doctor;
mod nvapi_cache;
mod pathenv;
mod runner;
mod tester;
mod util;

use args::Command;
use std::process::ExitCode;

fn main() -> ExitCode {
    let tokens: Vec<String> = std::env::args().skip(1).collect();
    let command = match args::parse(&tokens) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("{message}");
            return ExitCode::FAILURE;
        }
    };

    // Every build-bearing command needs the nvapi-rs submodule at the commit
    // recorded by HEAD and a cargo cache consistent with its current content;
    // a stale checkout or a poisoned nvapi unit otherwise surfaces as cryptic
    // E0425/E0599 errors in nvoc-core. setup runs its own richer doctor.
    if !matches!(command, Command::Help | Command::Setup(_)) {
        let root = util::repo_root();
        if let Err(message) =
            doctor::ensure_submodule_synced(&root).and_then(|()| nvapi_cache::ensure_fresh(&root))
        {
            eprintln!("xtask: {message}");
            return ExitCode::FAILURE;
        }
    }

    let result = match command {
        Command::Help => {
            print!("{}", args::HELP);
            return ExitCode::SUCCESS;
        }
        Command::Setup(setup) => doctor::setup(&setup),
        Command::Build(build) => builder::build(&build),
        Command::Check => checker::check(),
        Command::Test(tier) => {
            let plan = diff::resolve(false, None);
            tester::test(tier, &plan)
        }
        Command::Run {
            target,
            passthrough,
        } => runner::run(target, &passthrough),
        Command::Ci(ci) => {
            let fixed = if ci.fmt { checker::fix_all() } else { Ok(()) };
            fixed.and_then(|()| checker::check()).and_then(|()| {
                let plan = diff::resolve(ci.full, ci.diff_base.as_deref());
                tester::test(args::Tier::Safe, &plan)
            })
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("\n{} {message}", util::ansi_stderr("1;31", "xtask:"));
            ExitCode::FAILURE
        }
    }
}
