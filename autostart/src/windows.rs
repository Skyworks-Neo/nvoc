//! Windows boot hooks: Task Scheduler entries created through `schtasks`.
//!
//! Two tasks are installed: `\NVOC\ProfileBoot` (apply at boot/logon) and
//! `\NVOC\ProfileHealthy` (clear the crash-loop counter ten minutes later).
//! XML is used instead of `schtasks /TR` so battery/AC and execution-time
//! settings are explicit rather than left at locale-dependent defaults.

use crate::plan::{BootPlan, Trigger, state_dir};
use crate::state;
use crate::units;
use nvoc_cli_common::elevation;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

pub fn install(plan: &BootPlan, dry_run: bool) -> Result<(), String> {
    let sid = match plan.trigger {
        Trigger::Startup => None,
        Trigger::Logon => Some(current_user_sid()?),
    };
    let boot = units::windows_boot_task(plan, sid.as_deref())?;
    let healthy = units::windows_healthy_task(plan, sid.as_deref())?;

    if dry_run {
        println!("<!-- {} -->\n{boot}", units::WINDOWS_BOOT_TASK);
        println!("<!-- {} -->\n{healthy}", units::WINDOWS_HEALTHY_TASK);
        return Ok(());
    }
    require_admin("installing scheduled tasks")?;

    create_task(units::WINDOWS_BOOT_TASK, &boot)?;
    create_task(units::WINDOWS_HEALTHY_TASK, &healthy)?;

    let who = match plan.trigger {
        Trigger::Startup => "SYSTEM at boot".to_owned(),
        Trigger::Logon => format!("user {sid:?} at logon"),
    };
    println!(
        "installed {} and {} for profile {:?} as {who}.\n\
         Try it now:   schtasks /Run /TN {}\n\
         Inspect:      schtasks /Query /TN {} /V /FO LIST\n\
         Log:          %PROGRAMDATA%\\nvoc\\logs\\nvoc-autostart.log\n\
         Crash guard:  nvoc-autostart reset",
        units::WINDOWS_BOOT_TASK,
        units::WINDOWS_HEALTHY_TASK,
        plan.profile,
        units::WINDOWS_BOOT_TASK,
        units::WINDOWS_BOOT_TASK
    );
    Ok(())
}

pub fn uninstall(dry_run: bool) -> Result<(), String> {
    if dry_run {
        println!("# would delete {}", units::WINDOWS_BOOT_TASK);
        println!("# would delete {}", units::WINDOWS_HEALTHY_TASK);
        return Ok(());
    }
    require_admin("removing scheduled tasks")?;

    for name in [units::WINDOWS_BOOT_TASK, units::WINDOWS_HEALTHY_TASK] {
        if query_task(name)?.is_none() {
            println!("{name} is not installed");
            continue;
        }
        let output = Command::new("schtasks")
            .args(["/Delete", "/TN", name, "/F"])
            .output()
            .map_err(|e| format!("cannot run schtasks /Delete: {e}"))?;
        if output.status.success() {
            println!("deleted {name}");
        } else {
            return Err(format!(
                "schtasks /Delete {name} failed: {}",
                command_text(&output)
            ));
        }
    }
    Ok(())
}

pub fn status(override_state: Option<PathBuf>) -> Result<(), String> {
    for name in [units::WINDOWS_BOOT_TASK, units::WINDOWS_HEALTHY_TASK] {
        match query_task(name)? {
            Some(text) => {
                println!("{name}: installed");
                for line in text.lines().filter(|line| {
                    line.starts_with("Status")
                        || line.starts_with("TaskName")
                        || line.starts_with("Next Run Time")
                        || line.starts_with("Last Run Time")
                        || line.starts_with("Last Result")
                }) {
                    println!("  {line}");
                }
            }
            None => println!("{name}: not installed"),
        }
    }
    let dir = state_dir(override_state)?;
    state::print_state(&dir);
    Ok(())
}

fn require_admin(action: &str) -> Result<(), String> {
    if elevation::is_elevated() {
        Ok(())
    } else {
        Err(format!(
            "{action} needs an elevated (Administrator) process"
        ))
    }
}

fn query_task(name: &str) -> Result<Option<String>, String> {
    let output = Command::new("schtasks")
        .args(["/Query", "/TN", name, "/FO", "LIST"])
        .output()
        .map_err(|e| format!("cannot run schtasks /Query: {e}"))?;
    if output.status.success() {
        Ok(Some(String::from_utf8_lossy(&output.stdout).into_owned()))
    } else {
        Ok(None)
    }
}

fn create_task(name: &str, xml: &str) -> Result<(), String> {
    let path = xml_temp_path();
    write_utf16le(&path, xml)?;
    let output = Command::new("schtasks")
        .args([
            "/Create",
            "/TN",
            name,
            "/XML",
            &path.display().to_string(),
            "/F",
        ])
        .output()
        .map_err(|e| {
            let _ = fs::remove_file(&path);
            format!("cannot run schtasks /Create: {e}")
        })?;
    let _ = fs::remove_file(&path);
    if output.status.success() {
        println!("created {name}");
        Ok(())
    } else {
        Err(format!(
            "schtasks /Create {name} failed: {}",
            command_text(&output)
        ))
    }
}

fn write_utf16le(path: &PathBuf, body: &str) -> Result<(), String> {
    // `schtasks /XML` only accepts UTF-16; a UTF-8 file fails with a
    // locale-dependent parse error.
    let mut bytes = Vec::with_capacity(2 + body.len() * 2);
    bytes.extend_from_slice(&[0xFF, 0xFE]);
    for unit in body.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    fs::write(path, bytes).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

fn xml_temp_path() -> PathBuf {
    std::env::temp_dir().join(format!("nvoc-autostart-{}.xml", std::process::id()))
}

fn current_user_sid() -> Result<String, String> {
    let output = Command::new("whoami")
        .args(["/user", "/fo", "csv", "/nh"])
        .output()
        .map_err(|e| format!("cannot resolve the current user SID: {e}"))?;
    if !output.status.success() {
        return Err(format!("whoami /user failed: {}", command_text(&output)));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let sid = text
        .trim()
        .rsplit(',')
        .next()
        .map(|field| field.trim().trim_matches('"').to_owned())
        .filter(|field| field.starts_with("S-1-"))
        .ok_or_else(|| format!("cannot parse the current user SID from {text:?}"))?;
    Ok(sid)
}

fn command_text(output: &std::process::Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let text = format!("{}{}", stdout.trim(), stderr.trim());
    text.trim().to_owned()
}
