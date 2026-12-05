//! Minimal append-only logger.
//!
//! On Linux the boot hook's stderr already lands in journald (systemd) or in
//! the file the `@reboot` line redirects to (cron), so the file sink is
//! disabled there. On Windows a SYSTEM task has no console, so the runner
//! owns `%PROGRAMDATA%\nvoc\logs\nvoc-autostart.log`.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

const ROTATE_BYTES: u64 = 10 * 1024 * 1024;

pub struct Logger {
    path: Option<PathBuf>,
}

impl Logger {
    /// Platform default: a file on Windows, stderr-only on Linux.
    pub fn for_boot() -> Self {
        if cfg!(windows) {
            let path = std::env::var("PROGRAMDATA").ok().map(|root| {
                PathBuf::from(root)
                    .join("nvoc")
                    .join("logs")
                    .join("nvoc-autostart.log")
            });
            Self { path }
        } else {
            Self { path: None }
        }
    }

    #[allow(dead_code)] // used by the log tests; kept for ad-hoc debugging
    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self {
            path: Some(path.into()),
        }
    }

    /// Emit one timestamped line to stderr and (when configured) the file.
    /// Logging never fails the caller: a broken sink must not turn a good
    /// apply into a failed boot.
    pub fn line(&self, message: &str) {
        let stamp = crate::state::now_utc();
        let line = format!("{stamp} {message}");
        eprintln!("{line}");
        let Some(path) = &self.path else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        rotate_if_needed(path);
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(file, "{line}");
        }
    }
}

fn rotate_if_needed(path: &Path) {
    let oversized = fs::metadata(path)
        .map(|meta| meta.len() > ROTATE_BYTES)
        .unwrap_or(false);
    if oversized {
        let _ = fs::rename(path, path.with_extension("log.1"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_sink_appends() {
        let dir = std::env::temp_dir().join(format!(
            "nvoc-autostart-log-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("autostart.log");
        let logger = Logger::at(&path);
        logger.line("first");
        logger.line("second");
        let body = fs::read_to_string(&path).unwrap();
        assert!(body.contains("first"));
        assert!(body.contains("second"));
        assert_eq!(body.lines().count(), 2);
        fs::remove_dir_all(&dir).unwrap();
    }
}
