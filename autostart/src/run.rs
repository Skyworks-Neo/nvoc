//! The boot hook's runtime: readiness probe, child-process apply, state.

use crate::log::Logger;
use crate::plan::{BootPlan, state_dir as resolve_state_dir};
use crate::state;
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

/// Run one boot attempt. Returns the process exit code the supervisor should
/// report: `0` for success or a deliberate crash-loop skip, `1` otherwise.
pub fn run(plan: &BootPlan) -> Result<i32, String> {
    let dir = resolve_state_dir(plan.state_dir.clone())?;
    let logger = Logger::for_boot();
    let mut state = state::load(&dir)?;

    if state.in_progress {
        logger.line(
            "warning: the previous boot's apply never recorded a result (hard crash or power loss)",
        );
        state.in_progress = false;
    }
    state.decay_if_stale();

    if state.should_skip(plan.max_boots) {
        logger.line(&format!(
            "crash-loop guard: {} consecutive unhealthy boots (limit {}); skipping apply. \
             Fix the profile, then run `nvoc-autostart reset`",
            state.boots_since_healthy, plan.max_boots
        ));
        state.last_result = Some("skipped-crash-loop".to_owned());
        state::save(&dir, &state)?;
        return Ok(0);
    }

    // Record the attempt BEFORE spawning: if NVAPI/NVML takes the process
    // down, the next boot still sees the in-progress marker and the counter.
    state.boots_since_healthy = state.boots_since_healthy.saturating_add(1);
    state.in_progress = true;
    state.last_attempt_utc = Some(state::now_utc());
    state.last_result = Some("applying".to_owned());
    state::save(&dir, &state)?;

    logger.line(&format!(
        "applying profile {:?} to all GPUs (boot attempt {} of {})",
        plan.profile, state.boots_since_healthy, plan.max_boots
    ));

    let code = match wait_for_gpu(&logger, plan) {
        Ok(()) => apply(&logger, plan),
        Err(error) => {
            logger.line(&format!("readiness failed: {error}"));
            1
        }
    };

    state.in_progress = false;
    state.last_exit_code = Some(code);
    if code == 0 {
        state.consecutive_failures = 0;
        state.last_success_utc = Some(state::now_utc());
        state.last_result = Some("ok".to_owned());
        logger.line("apply succeeded");
    } else {
        state.consecutive_failures = state.consecutive_failures.saturating_add(1);
        state.last_result = Some(format!("failed-exit-{code}"));
        logger.line(&format!(
            "apply failed (exit {code}); {} consecutive failure(s). \
             After {} unhealthy boots the guard skips the apply",
            state.consecutive_failures, plan.max_boots
        ));
    }
    state::save(&dir, &state)?;
    Ok(code)
}

/// Read-only preview used by `run --dry-run`: resolves every path, reports
/// the crash-loop verdict, and prints the exact child command — without
/// spawning anything or touching the state file.
pub fn dry_run_report(plan: &BootPlan) -> Result<(), String> {
    let dir = resolve_state_dir(plan.state_dir.clone())?;
    let state = state::load(&dir)?;
    let root = plan
        .profile_root
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "<platform default>".to_owned());
    println!("dry-run: no apply, no state write");
    println!("profile:      {}", plan.profile);
    println!("profile_root: {root}");
    println!(
        "nvoc_cli:     {} (exists: {})",
        plan.nvoc_cli.display(),
        plan.nvoc_cli.is_file()
    );
    println!("state_dir:    {}", dir.display());
    println!(
        "guard:        boots_since_healthy={} / max_boots={} -> {}",
        state.boots_since_healthy,
        plan.max_boots,
        if state.should_skip(plan.max_boots) {
            "WOULD SKIP (run `nvoc-autostart reset` after fixing the profile)"
        } else {
            "would apply"
        }
    );
    if state.in_progress {
        println!("warning:      previous attempt left `in_progress` (hard crash?)");
    }
    println!(
        "child:        {} {}",
        plan.nvoc_cli.display(),
        apply_args(plan).join(" ")
    );
    println!(
        "readiness:    nvoc-cli get-gpu-list -O json (up to {}s)",
        plan.wait_secs
    );
    Ok(())
}

fn wait_for_gpu(logger: &Logger, plan: &BootPlan) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(plan.wait_secs);
    let mut attempt = 0u32;
    let mut last_error;
    loop {
        attempt += 1;
        match Command::new(&plan.nvoc_cli)
            .args(["get-gpu-list", "-O", "json"])
            .output()
        {
            Ok(output) if output.status.success() => {
                logger.line(&format!("GPU inventory ready after {attempt} probe(s)"));
                return Ok(());
            }
            Ok(output) => {
                last_error = format!(
                    "get-gpu-list exited {:?}: {}",
                    output.status.code(),
                    snippet(&output.stderr)
                );
            }
            Err(error) => {
                last_error = format!("cannot run {}: {error}", plan.nvoc_cli.display());
            }
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "driver/GPU inventory not ready within {}s (last: {last_error})",
                plan.wait_secs
            ));
        }
        sleep(Duration::from_secs(2));
    }
}

/// Child command line for `nvoc-cli`. Split out so the boot-critical flags
/// (`--skip-missing`, `--require-success`, no `--gpu`) are unit-tested.
fn apply_args(plan: &BootPlan) -> Vec<String> {
    let mut args = vec![
        "profile-apply".to_owned(),
        plan.profile.clone(),
        "--skip-missing".to_owned(),
        "--require-success".to_owned(),
        "-O".to_owned(),
        "json".to_owned(),
    ];
    if let Some(root) = &plan.profile_root {
        args.push("--profile-root".to_owned());
        args.push(root.display().to_string());
    }
    args
}

/// Spawn `nvoc-cli profile-apply` as a child. Running it out-of-process is
/// deliberate: a stale NVML handle can segfault, and this supervisor must
/// survive to persist the failure.
fn apply(logger: &Logger, plan: &BootPlan) -> i32 {
    let mut command = Command::new(&plan.nvoc_cli);
    command.args(apply_args(plan));

    match command.output() {
        Ok(output) => {
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                logger.line(&format!("stdout| {line}"));
            }
            for line in String::from_utf8_lossy(&output.stderr).lines() {
                logger.line(&format!("stderr| {line}"));
            }
            output.status.code().unwrap_or(1)
        }
        Err(error) => {
            logger.line(&format!(
                "cannot spawn {}: {error}",
                plan.nvoc_cli.display()
            ));
            1
        }
    }
}

fn snippet(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let trimmed = text.trim();
    let mut out = trimmed.chars().take(400).collect::<String>();
    if trimmed.chars().count() > 400 {
        out.push_str("...");
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::plan::Trigger;
    use std::fs;
    use std::path::PathBuf;

    fn plan(tag: &str, max_boots: u32, wait_secs: u64) -> (super::BootPlan, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "nvoc-autostart-run-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        (
            super::BootPlan {
                exe: PathBuf::from("/nonexistent/nvoc-autostart"),
                profile: "daily".to_owned(),
                profile_root: None,
                nvoc_cli: PathBuf::from("/nonexistent/nvoc-cli"),
                wait_secs,
                max_boots,
                state_dir: Some(dir.clone()),
                trigger: Trigger::Startup,
                delay_secs: 0,
            },
            dir,
        )
    }

    #[test]
    fn crash_loop_guard_skips_without_spawning() {
        let (plan, dir) = plan("guard", 3, 0);
        let mut state = crate::state::load(&dir).unwrap();
        state.boots_since_healthy = 3;
        crate::state::save(&dir, &state).unwrap();

        let code = super::run(&plan).unwrap();
        assert_eq!(code, 0);
        let after = crate::state::load(&dir).unwrap();
        assert_eq!(after.last_result.as_deref(), Some("skipped-crash-loop"));
        // The skipped boot must not add another attempt.
        assert_eq!(after.boots_since_healthy, 3);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn readiness_failure_counts_as_a_boot_attempt() {
        let (plan, dir) = plan("ready", 3, 0);
        let code = super::run(&plan).unwrap();
        assert_eq!(code, 1);
        let after = crate::state::load(&dir).unwrap();
        assert!(!after.in_progress);
        assert_eq!(after.boots_since_healthy, 1);
        assert_eq!(after.consecutive_failures, 1);
        assert_eq!(after.last_exit_code, Some(1));
        fs::remove_dir_all(&dir).unwrap();
    }

    /// The child command must never narrow the GPU set and must gate on the
    /// apply result — the two properties the boot host relies on.
    #[test]
    fn apply_args_are_boot_safe() {
        let (plan, dir) = plan("args", 3, 0);
        let args = super::apply_args(&plan);
        assert_eq!(args[0], "profile-apply");
        assert_eq!(args[1], "daily");
        assert!(args.iter().any(|a| a == "--skip-missing"));
        assert!(args.iter().any(|a| a == "--require-success"));
        assert!(!args.iter().any(|a| a == "--gpu"));
        fs::remove_dir_all(&dir).unwrap();
    }

    /// `run --dry-run` must not create or modify the state file.
    #[test]
    fn dry_run_report_is_read_only() {
        let (plan, dir) = plan("dryrun", 3, 0);
        super::dry_run_report(&plan).unwrap();
        assert!(!crate::state::state_path(&dir).exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
