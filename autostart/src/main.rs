//! `nvoc-autostart` — boot-time overclock profile auto-apply.
//!
//! The profile pipeline itself lives in `nvoc-core` and is driven by
//! `nvoc-cli profile-apply`; this binary only supplies the host hook:
//!
//! - `install` writes a systemd oneshot (driven by a boot timer) plus a
//!   health timer, or a root `cron @reboot` entry on Linux, and two Task
//!   Scheduler entries on Windows.
//! - `run` is what the hook invokes: it waits for the driver to become
//!   ready, applies the named profile to every GPU, and records the attempt
//!   in a state file so a profile that hard-crashes the machine cannot put
//!   the boot into a loop.
//! - `healthy` (fire 10 minutes after boot) clears the crash-loop counter.
//!
//! The apply is deliberately a **child process**: a stale NVML handle can
//! segfault the process, and the supervisor must survive that to persist the
//! failure and trip the guard. `profile-apply` itself is UUID-keyed per GPU,
//! so "apply `daily`" means each card loads its own `daily` slot; cards
//! without it are skipped (`--skip-missing`).

mod log;
mod plan;
mod run;
mod state;
mod units;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

use clap::{Parser, Subcommand};
use plan::{BootPlan, Scheduler, Trigger};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "nvoc-autostart",
    about = "Apply a saved NVOC overclock profile at boot (systemd/cron/Task Scheduler)"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Install the boot hook (systemd or cron on Linux, Task Scheduler on Windows).
    Install(InstallArgs),
    /// Remove the boot hook and its healthy timer.
    Uninstall(UninstallArgs),
    /// Show the installed hook, the crash-loop state and the last result.
    Status(StatusArgs),
    /// Apply the profile once (invoked by the boot hook; safe to run by hand).
    Run(RunArgs),
    /// Mark this boot healthy, clearing the crash-loop counters.
    Healthy(StateArgs),
    /// Clear the crash-loop counters after manual recovery.
    Reset(StateArgs),
}

#[derive(clap::Args)]
struct InstallArgs {
    /// Profile slot name to apply on every GPU.
    #[arg(long)]
    profile: String,
    /// Profile store root (default: platform machine-wide store).
    #[arg(long)]
    profile_root: Option<PathBuf>,
    /// nvoc-cli binary (default: sibling of this executable).
    #[arg(long)]
    nvoc_cli: Option<PathBuf>,
    /// Seconds to wait for the driver/GPU inventory before giving up.
    #[arg(long, default_value_t = 180)]
    wait_secs: u64,
    /// Consecutive unhealthy boots after which the hook stops applying.
    #[arg(long, default_value_t = 3)]
    max_boots: u32,
    /// Linux only: which supervisor owns the hook.
    #[arg(long, value_enum, default_value = "systemd")]
    scheduler: Scheduler,
    /// Windows only: boot trigger (SYSTEM) or logon trigger (current user).
    #[arg(long, value_enum, default_value = "startup")]
    trigger: Trigger,
    /// Windows only: delay before the first attempt, in seconds.
    #[arg(long, default_value_t = 30)]
    delay_secs: u64,
    /// Print the generated unit/task/cron block instead of installing it.
    #[arg(long)]
    dry_run: bool,
}

#[derive(clap::Args)]
struct UninstallArgs {
    /// Linux only: which supervisor to remove the hook from.
    #[arg(long, value_enum, default_value = "systemd")]
    scheduler: Scheduler,
    /// Print what would be removed instead of doing it.
    #[arg(long)]
    dry_run: bool,
}

#[derive(clap::Args)]
struct StatusArgs {
    /// Linux only: which supervisor to inspect.
    #[arg(long, value_enum, default_value = "systemd")]
    scheduler: Scheduler,
    /// Override the state directory (default: platform machine-wide path).
    #[arg(long)]
    state_dir: Option<PathBuf>,
}

#[derive(clap::Args)]
struct RunArgs {
    /// Profile slot name to apply on every GPU.
    #[arg(long)]
    profile: String,
    /// Profile store root (default: platform machine-wide store).
    #[arg(long)]
    profile_root: Option<PathBuf>,
    /// nvoc-cli binary (default: sibling of this executable).
    #[arg(long)]
    nvoc_cli: Option<PathBuf>,
    /// Seconds to wait for the driver/GPU inventory before giving up.
    #[arg(long, default_value_t = 180)]
    wait_secs: u64,
    /// Consecutive unhealthy boots after which the hook stops applying.
    #[arg(long, default_value_t = 3)]
    max_boots: u32,
    /// Override the state directory (default: platform machine-wide path).
    #[arg(long)]
    state_dir: Option<PathBuf>,
    /// Print the resolved plan and guard state without applying or writing.
    #[arg(long)]
    dry_run: bool,
}

#[derive(clap::Args)]
struct StateArgs {
    /// Override the state directory (default: platform machine-wide path).
    #[arg(long)]
    state_dir: Option<PathBuf>,
}

fn main() {
    let cli = Cli::parse();
    if let Err(error) = dispatch(cli.command) {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

fn dispatch(command: Command) -> Result<(), String> {
    match command {
        Command::Install(args) => install(args),
        Command::Uninstall(args) => uninstall(args),
        Command::Status(args) => status(args),
        Command::Run(args) => {
            let plan = BootPlan {
                exe: std::env::current_exe()
                    .map_err(|e| format!("cannot resolve the current executable: {e}"))?,
                profile: args.profile,
                profile_root: args.profile_root,
                nvoc_cli: plan::resolve_cli(args.nvoc_cli)?,
                wait_secs: args.wait_secs,
                max_boots: args.max_boots,
                state_dir: args.state_dir,
                trigger: Trigger::Startup,
                delay_secs: 0,
            };
            if args.dry_run {
                return run::dry_run_report(&plan);
            }
            let code = run::run(&plan)?;
            if code != 0 {
                std::process::exit(code);
            }
            Ok(())
        }
        Command::Healthy(args) => {
            let dir = plan::state_dir(args.state_dir)?;
            state::mark_healthy(&dir)?;
            state::print_state(&dir);
            Ok(())
        }
        Command::Reset(args) => {
            let dir = plan::state_dir(args.state_dir)?;
            state::reset(&dir)?;
            println!("crash-loop state cleared ({})", dir.display());
            Ok(())
        }
    }
}

fn boot_plan(args: &InstallArgs) -> Result<BootPlan, String> {
    Ok(BootPlan {
        exe: std::env::current_exe()
            .map_err(|e| format!("cannot resolve the current executable: {e}"))?,
        profile: args.profile.clone(),
        profile_root: args.profile_root.clone(),
        nvoc_cli: plan::resolve_cli(args.nvoc_cli.clone())?,
        wait_secs: args.wait_secs,
        max_boots: args.max_boots,
        state_dir: None,
        trigger: args.trigger,
        delay_secs: args.delay_secs,
    })
}

#[cfg(target_os = "linux")]
fn install(args: InstallArgs) -> Result<(), String> {
    let plan = boot_plan(&args)?;
    linux::install(&plan, args.scheduler, args.dry_run)
}

#[cfg(target_os = "linux")]
fn uninstall(args: UninstallArgs) -> Result<(), String> {
    linux::uninstall(args.scheduler, args.dry_run)
}

#[cfg(target_os = "linux")]
fn status(args: StatusArgs) -> Result<(), String> {
    linux::status(args.scheduler, args.state_dir)
}

#[cfg(windows)]
fn install(args: InstallArgs) -> Result<(), String> {
    let plan = boot_plan(&args)?;
    windows::install(&plan, args.dry_run)
}

#[cfg(windows)]
fn uninstall(args: UninstallArgs) -> Result<(), String> {
    windows::uninstall(args.dry_run)
}

#[cfg(windows)]
fn status(args: StatusArgs) -> Result<(), String> {
    windows::status(args.state_dir)
}

#[cfg(not(any(target_os = "linux", windows)))]
fn install(_args: InstallArgs) -> Result<(), String> {
    Err("nvoc-autostart supports Linux and Windows only".to_owned())
}

#[cfg(not(any(target_os = "linux", windows)))]
fn uninstall(_args: UninstallArgs) -> Result<(), String> {
    Err("nvoc-autostart supports Linux and Windows only".to_owned())
}

#[cfg(not(any(target_os = "linux", windows)))]
fn status(_args: StatusArgs) -> Result<(), String> {
    Err("nvoc-autostart supports Linux and Windows only".to_owned())
}
