//! Shared plan/argument plumbing for the installers and the runner.

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Trigger {
    /// Windows: run as SYSTEM at boot. Linux: the unit/cron entry itself.
    Startup,
    /// Windows: run as the interactive user at logon (Fast Startup hosts).
    Logon,
}

/// Linux supervisor that owns the boot hook.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Scheduler {
    Systemd,
    Cron,
}

/// Everything the unit/task renderers and `run` need.
#[derive(Clone, Debug)]
pub struct BootPlan {
    /// Absolute path of this `nvoc-autostart` binary.
    pub exe: PathBuf,
    pub profile: String,
    pub profile_root: Option<PathBuf>,
    /// Absolute path of `nvoc-cli`, spawned as a child process.
    pub nvoc_cli: PathBuf,
    pub wait_secs: u64,
    pub max_boots: u32,
    pub state_dir: Option<PathBuf>,
    pub trigger: Trigger,
    pub delay_secs: u64,
}

impl BootPlan {
    /// Arguments for the boot hook's `run` invocation.
    pub fn run_args(&self) -> Vec<String> {
        let mut args = vec![
            "run".to_owned(),
            "--profile".to_owned(),
            self.profile.clone(),
            "--nvoc-cli".to_owned(),
            self.nvoc_cli.display().to_string(),
            "--wait-secs".to_owned(),
            self.wait_secs.to_string(),
            "--max-boots".to_owned(),
            self.max_boots.to_string(),
        ];
        if let Some(root) = &self.profile_root {
            args.push("--profile-root".to_owned());
            args.push(root.display().to_string());
        }
        if let Some(dir) = &self.state_dir {
            args.push("--state-dir".to_owned());
            args.push(dir.display().to_string());
        }
        args
    }

    /// Arguments for the delayed `healthy` invocation.
    pub fn healthy_args(&self) -> Vec<String> {
        let mut args = vec!["healthy".to_owned()];
        if let Some(dir) = &self.state_dir {
            args.push("--state-dir".to_owned());
            args.push(dir.display().to_string());
        }
        args
    }
}

/// Resolve `nvoc-cli`: explicit flag, else the sibling of this executable.
///
/// The apply runs as a child process on purpose — a stale NVML handle can
/// segfault the process, and the supervisor must survive to persist the
/// failure and feed the crash-loop guard.
pub fn resolve_cli(explicit: Option<PathBuf>) -> Result<PathBuf, String> {
    if let Some(path) = explicit {
        return absolute(path);
    }
    let exe = std::env::current_exe()
        .map_err(|e| format!("cannot resolve the current executable: {e}"))?;
    let name = if cfg!(windows) {
        "nvoc-cli.exe"
    } else {
        "nvoc-cli"
    };
    let sibling = exe.with_file_name(name);
    if sibling.is_file() {
        Ok(sibling)
    } else {
        Err(format!(
            "{} not found next to {}; pass --nvoc-cli <PATH>",
            name,
            exe.display()
        ))
    }
}

fn absolute(path: PathBuf) -> Result<PathBuf, String> {
    if path.is_absolute() {
        Ok(path)
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(&path))
            .map_err(|e| format!("cannot resolve {}: {e}", path.display()))
    }
}

/// Machine-wide state directory (override wins).
pub fn state_dir(override_dir: Option<PathBuf>) -> Result<PathBuf, String> {
    if let Some(dir) = override_dir {
        return Ok(dir);
    }
    if cfg!(windows) {
        let program_data = std::env::var("PROGRAMDATA")
            .map_err(|_| "PROGRAMDATA is not set; pass --state-dir".to_owned())?;
        Ok(PathBuf::from(program_data).join("nvoc").join("autostart"))
    } else {
        Ok(PathBuf::from("/var/lib/nvoc/autostart"))
    }
}

/// POSIX shell single-quote.
#[allow(dead_code)] // Linux-only; compiled everywhere so the tests cover it.
pub fn shell_quote(value: &str) -> String {
    if !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=,+@".contains(c))
    {
        return value.to_owned();
    }
    format!("'{}'", value.replace('\'', r"'\''"))
}

/// systemd `ExecStart` argument: quote only when needed, escape `\` and `"`.
#[allow(dead_code)] // Linux-only; compiled everywhere so the tests cover it.
pub fn systemd_quote(value: &str) -> String {
    if !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=,+@".contains(c))
    {
        return value.to_owned();
    }
    let escaped = value.replace('\\', r"\\").replace('"', r#"\"#);
    format!("\"{escaped}\"")
}

/// Windows command-line quoting for a single argument.
pub fn windows_quote(value: &str) -> String {
    if !value.is_empty() && !value.chars().any(|c| c.is_whitespace() || c == '"') {
        return value.to_owned();
    }
    format!("\"{}\"", value.replace('"', r#"\""#))
}

pub fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_is_conservative() {
        assert_eq!(
            shell_quote("/usr/local/bin/nvoc-autostart"),
            "/usr/local/bin/nvoc-autostart"
        );
        assert_eq!(
            shell_quote("/opt/my tools/nvoc-cli"),
            "'/opt/my tools/nvoc-cli'"
        );
        assert_eq!(shell_quote("it's"), r"'it'\''s'");
        assert_eq!(systemd_quote("/opt/my tools/x"), "\"/opt/my tools/x\"");
        assert_eq!(
            windows_quote(r"C:\Program Files\nvoc-cli.exe"),
            r#""C:\Program Files\nvoc-cli.exe""#
        );
        assert_eq!(xml_escape("a&b<c>\"d\""), "a&amp;b&lt;c&gt;&quot;d&quot;");
    }

    #[test]
    fn run_args_include_optional_paths() {
        let plan = BootPlan {
            exe: PathBuf::from("/usr/local/bin/nvoc-autostart"),
            profile: "daily".to_owned(),
            profile_root: Some(PathBuf::from("/etc/nvoc/profiles")),
            nvoc_cli: PathBuf::from("/usr/local/bin/nvoc-cli"),
            wait_secs: 180,
            max_boots: 3,
            state_dir: None,
            trigger: Trigger::Startup,
            delay_secs: 30,
        };
        let args = plan.run_args();
        assert_eq!(args[0], "run");
        assert!(args.windows(2).any(|w| w == ["--profile", "daily"]));
        assert!(
            args.windows(2)
                .any(|w| w == ["--profile-root", "/etc/nvoc/profiles"])
        );
        assert_eq!(plan.healthy_args(), vec!["healthy".to_owned()]);
    }
}
