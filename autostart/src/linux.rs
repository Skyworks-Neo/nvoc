//! Linux boot hooks: systemd (oneshot + health timer) or root `cron @reboot`.

use crate::plan::{BootPlan, Scheduler, state_dir};
use crate::state;
use crate::units;
use nvoc_cli_common::elevation;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const UNIT_DIR: &str = "/etc/systemd/system";
const CRON_LOG_DIR: &str = "/var/log/nvoc";
const CRON_LOG: &str = "/var/log/nvoc/autostart.log";

pub fn install(plan: &BootPlan, scheduler: Scheduler, dry_run: bool) -> Result<(), String> {
    match scheduler {
        Scheduler::Systemd => install_systemd(plan, dry_run),
        Scheduler::Cron => install_cron(plan, dry_run),
    }
}

pub fn uninstall(scheduler: Scheduler, dry_run: bool) -> Result<(), String> {
    match scheduler {
        Scheduler::Systemd => uninstall_systemd(dry_run),
        Scheduler::Cron => uninstall_cron(dry_run),
    }
}

pub fn status(scheduler: Scheduler, override_state: Option<PathBuf>) -> Result<(), String> {
    match scheduler {
        Scheduler::Systemd => status_systemd()?,
        Scheduler::Cron => status_cron()?,
    }
    let dir = state_dir(override_state)?;
    state::print_state(&dir);
    Ok(())
}

fn require_root(action: &str) -> Result<(), String> {
    if elevation::is_elevated() {
        Ok(())
    } else {
        Err(format!("{action} needs root: re-run with sudo"))
    }
}

fn unit_path(name: &str) -> PathBuf {
    Path::new(UNIT_DIR).join(name)
}

fn write_unit(name: &str, body: &str) -> Result<(), String> {
    let path = unit_path(name);
    fs::write(&path, body).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    println!("wrote {}", path.display());
    Ok(())
}

fn systemctl(args: &[&str]) -> Result<String, String> {
    let output = Command::new("systemctl")
        .args(args)
        .output()
        .map_err(|e| format!("cannot run systemctl {}: {e}", args.join(" ")))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        Err(format!(
            "systemctl {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

fn install_systemd(plan: &BootPlan, dry_run: bool) -> Result<(), String> {
    let boot = units::systemd_boot_service(plan);
    let healthy = units::systemd_healthy_service(plan);
    let boot_timer = units::systemd_boot_timer();
    let timer = units::systemd_healthy_timer();

    if dry_run {
        println!("# {}", unit_path(units::SYSTEMD_BOOT_UNIT).display());
        print!("{boot}");
        println!("# {}", unit_path(units::SYSTEMD_BOOT_TIMER).display());
        print!("{boot_timer}");
        println!("# {}", unit_path(units::SYSTEMD_HEALTHY_UNIT).display());
        print!("{healthy}");
        println!("# {}", unit_path(units::SYSTEMD_HEALTHY_TIMER).display());
        print!("{timer}");
        return Ok(());
    }
    require_root("installing systemd units")?;

    write_unit(units::SYSTEMD_BOOT_UNIT, &boot)?;
    write_unit(units::SYSTEMD_BOOT_TIMER, &boot_timer)?;
    write_unit(units::SYSTEMD_HEALTHY_UNIT, &healthy)?;
    write_unit(units::SYSTEMD_HEALTHY_TIMER, &timer)?;

    systemctl(&["daemon-reload"])?;
    // The boot apply is timer-driven: enabling the oneshot directly would
    // make the readiness wait block multi-user.target.
    systemctl(&[
        "enable",
        units::SYSTEMD_BOOT_TIMER,
        units::SYSTEMD_HEALTHY_TIMER,
    ])?;

    println!(
        "enabled {} and {} (profile {:?}).\n\
         Try it now:   systemctl start {}\n\
         Inspect:      systemctl status {} ; journalctl -u {} -b\n\
         Crash guard:  nvoc-autostart reset",
        units::SYSTEMD_BOOT_TIMER,
        units::SYSTEMD_HEALTHY_TIMER,
        plan.profile,
        units::SYSTEMD_BOOT_UNIT,
        units::SYSTEMD_BOOT_UNIT,
        units::SYSTEMD_BOOT_UNIT
    );
    Ok(())
}

fn uninstall_systemd(dry_run: bool) -> Result<(), String> {
    if dry_run {
        println!(
            "# would run: systemctl disable --now {} {}",
            units::SYSTEMD_BOOT_TIMER,
            units::SYSTEMD_HEALTHY_TIMER
        );
        for name in [
            units::SYSTEMD_BOOT_TIMER,
            units::SYSTEMD_BOOT_UNIT,
            units::SYSTEMD_HEALTHY_UNIT,
            units::SYSTEMD_HEALTHY_TIMER,
        ] {
            println!("# would remove {}", unit_path(name).display());
        }
        return Ok(());
    }
    require_root("removing systemd units")?;

    // `disable --now` fails when the unit is already gone; the removal below
    // is the source of truth, so ignore the exit status here.
    let _ = Command::new("systemctl")
        .args([
            "disable",
            "--now",
            units::SYSTEMD_BOOT_TIMER,
            units::SYSTEMD_HEALTHY_TIMER,
        ])
        .output();

    for name in [
        units::SYSTEMD_BOOT_TIMER,
        units::SYSTEMD_BOOT_UNIT,
        units::SYSTEMD_HEALTHY_UNIT,
        units::SYSTEMD_HEALTHY_TIMER,
    ] {
        let path = unit_path(name);
        match fs::remove_file(&path) {
            Ok(()) => println!("removed {}", path.display()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("cannot remove {}: {e}", path.display())),
        }
    }
    systemctl(&["daemon-reload"])?;
    Ok(())
}

fn status_systemd() -> Result<(), String> {
    for name in [
        units::SYSTEMD_BOOT_TIMER,
        units::SYSTEMD_BOOT_UNIT,
        units::SYSTEMD_HEALTHY_UNIT,
        units::SYSTEMD_HEALTHY_TIMER,
    ] {
        let path = unit_path(name);
        let installed = if path.is_file() { "yes" } else { "no" };
        println!("{name}: file={} installed={installed}", path.display());
    }
    for (name, verb) in [
        (units::SYSTEMD_BOOT_TIMER, "is-enabled"),
        (units::SYSTEMD_HEALTHY_TIMER, "is-enabled"),
        (units::SYSTEMD_BOOT_UNIT, "is-active"),
    ] {
        match systemctl(&[verb, name]) {
            Ok(text) => println!("{name} {verb}: {text}"),
            Err(error) => println!("{name} {verb}: {error}"),
        }
    }
    Ok(())
}

fn read_crontab() -> Result<String, String> {
    let output = Command::new("crontab").arg("-l").output().map_err(|e| {
        format!("cannot run crontab: {e} (install cron or use --scheduler systemd)")
    })?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    // No crontab for this user is the common case; treat it as empty.
    let stderr = String::from_utf8_lossy(&output.stderr);
    if stderr.to_lowercase().contains("no crontab") {
        Ok(String::new())
    } else {
        Err(format!("crontab -l failed: {}", stderr.trim()))
    }
}

fn write_crontab(body: &str) -> Result<(), String> {
    let mut child = Command::new("crontab")
        .arg("-")
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run crontab -: {e}"))?;
    {
        let stdin = child
            .stdin
            .as_mut()
            .ok_or_else(|| "cannot open crontab stdin".to_owned())?;
        stdin
            .write_all(body.as_bytes())
            .map_err(|e| format!("cannot write crontab: {e}"))?;
    }
    let status = child
        .wait()
        .map_err(|e| format!("cannot wait for crontab: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("crontab - exited with {status}"))
    }
}

fn install_cron(plan: &BootPlan, dry_run: bool) -> Result<(), String> {
    let block = units::cron_block(plan);
    if dry_run {
        println!("{block}");
        return Ok(());
    }
    require_root("installing the root crontab entry")?;

    fs::create_dir_all(CRON_LOG_DIR).map_err(|e| format!("cannot create {CRON_LOG_DIR}: {e}"))?;
    let existing = read_crontab()?;
    let (mut kept, _) = units::strip_cron_block(&existing);
    if !kept.is_empty() && !kept.ends_with('\n') {
        kept.push('\n');
    }
    kept.push_str(&block);
    write_crontab(&kept)?;

    println!(
        "installed the @reboot hook for profile {:?} (log: {CRON_LOG}).\n\
         Inspect:      crontab -l\n\
         Crash guard:  nvoc-autostart reset",
        plan.profile
    );
    Ok(())
}

fn uninstall_cron(dry_run: bool) -> Result<(), String> {
    let existing = read_crontab()?;
    let (kept, removed) = units::strip_cron_block(&existing);
    if !removed {
        println!("no nvoc-autostart block in the root crontab");
        return Ok(());
    }
    if dry_run {
        println!("# would remove the nvoc-autostart block; remaining crontab:\n{kept}");
        return Ok(());
    }
    require_root("removing the root crontab entry")?;
    if kept.trim().is_empty() {
        let _ = Command::new("crontab").arg("-r").output();
        println!("removed the nvoc-autostart block (crontab is now empty)");
    } else {
        write_crontab(&kept)?;
        println!("removed the nvoc-autostart block");
    }
    Ok(())
}

fn status_cron() -> Result<(), String> {
    let existing = read_crontab()?;
    let installed = existing.lines().any(|l| l.trim() == units::CRON_BEGIN);
    println!(
        "cron @reboot hook: {}",
        if installed {
            "installed"
        } else {
            "not installed"
        }
    );
    if installed {
        println!("log: {CRON_LOG}");
    }
    Ok(())
}
