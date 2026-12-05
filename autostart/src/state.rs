//! Crash-loop state: how many consecutive boots have applied the profile
//! without the machine surviving long enough for the `healthy` hook to fire.
//!
//! The file is written **before** the apply is spawned (`in_progress = true`)
//! so a hard crash in NVAPI/NVML still leaves evidence behind. Every write is
//! atomic (temp file + rename).

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

pub const STATE_FILE: &str = "state.json";
/// A counter older than this is treated as stale: an occasional quick reboot
/// must not accumulate toward the guard forever.
const DECAY_HOURS: i64 = 24;

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct BootState {
    /// Incremented by every `run`; cleared by `healthy`.
    #[serde(default)]
    pub boots_since_healthy: u32,
    /// Diagnostic count of consecutive failed applies; cleared by `healthy`.
    #[serde(default)]
    pub consecutive_failures: u32,
    /// True from just before the apply spawn until its result is recorded.
    #[serde(default)]
    pub in_progress: bool,
    #[serde(default)]
    pub last_attempt_utc: Option<String>,
    #[serde(default)]
    pub last_success_utc: Option<String>,
    #[serde(default)]
    pub last_exit_code: Option<i32>,
    #[serde(default)]
    pub last_result: Option<String>,
}

impl BootState {
    /// Drop counters that are too old to say anything about this boot.
    pub fn decay_if_stale(&mut self) {
        let Some(raw) = self.last_attempt_utc.as_deref() else {
            return;
        };
        let Ok(then) = OffsetDateTime::parse(raw, &Rfc3339) else {
            return;
        };
        if OffsetDateTime::now_utc() - then > time::Duration::hours(DECAY_HOURS) {
            self.boots_since_healthy = 0;
            self.consecutive_failures = 0;
        }
    }

    /// Whether the guard should refuse this boot's apply.
    pub fn should_skip(&self, max_boots: u32) -> bool {
        max_boots > 0 && self.boots_since_healthy >= max_boots
    }
}

pub fn now_utc() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_owned())
}

pub fn state_path(dir: &Path) -> PathBuf {
    dir.join(STATE_FILE)
}

pub fn load(dir: &Path) -> Result<BootState, String> {
    let path = state_path(dir);
    match fs::read_to_string(&path) {
        Ok(raw) => serde_json::from_str(&raw)
            .map_err(|e| format!("{} is not valid state JSON: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BootState::default()),
        Err(e) => Err(format!("cannot read {}: {e}", path.display())),
    }
}

pub fn save(dir: &Path, state: &BootState) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let path = state_path(dir);
    let tmp = dir.join(format!(".state.json.tmp-{}", std::process::id()));
    let body =
        serde_json::to_vec_pretty(state).map_err(|e| format!("cannot serialize state: {e}"))?;
    fs::write(&tmp, body).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, &path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("cannot replace {}: {e}", path.display())
    })
}

pub fn mark_healthy(dir: &Path) -> Result<(), String> {
    let mut state = load(dir)?;
    state.boots_since_healthy = 0;
    state.consecutive_failures = 0;
    state.in_progress = false;
    state.last_result = Some("healthy".to_owned());
    save(dir, &state)
}

pub fn reset(dir: &Path) -> Result<(), String> {
    let mut state = load(dir)?;
    state.boots_since_healthy = 0;
    state.consecutive_failures = 0;
    state.in_progress = false;
    state.last_result = Some("reset".to_owned());
    save(dir, &state)
}

pub fn print_state(dir: &Path) {
    match load(dir) {
        Ok(state) => {
            let body = serde_json::to_string_pretty(&state).unwrap_or_else(|_| "<invalid>".into());
            println!("state: {}\n{body}", state_path(dir).display());
        }
        Err(e) => println!("state: {}", e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "nvoc-autostart-test-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn missing_file_is_default_and_roundtrips() {
        let dir = temp_dir("state");
        let state = load(&dir).unwrap();
        assert_eq!(state.boots_since_healthy, 0);
        assert!(!state.in_progress);

        save(
            &dir,
            &BootState {
                boots_since_healthy: 2,
                in_progress: true,
                last_attempt_utc: Some(now_utc()),
                ..BootState::default()
            },
        )
        .unwrap();
        let reloaded = load(&dir).unwrap();
        assert_eq!(reloaded.boots_since_healthy, 2);
        assert!(reloaded.in_progress);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn guard_skips_only_after_the_budget_is_spent() {
        let mut state = BootState::default();
        assert!(!state.should_skip(3));
        state.boots_since_healthy = 2;
        assert!(!state.should_skip(3));
        state.boots_since_healthy = 3;
        assert!(state.should_skip(3));
        // A zero budget disables the guard rather than skipping every boot.
        assert!(!state.should_skip(0));
    }

    #[test]
    fn stale_counters_decay_after_24h() {
        let mut state = BootState {
            boots_since_healthy: 3,
            consecutive_failures: 3,
            last_attempt_utc: Some("2020-01-01T00:00:00Z".to_owned()),
            ..BootState::default()
        };
        state.decay_if_stale();
        assert_eq!(state.boots_since_healthy, 0);
        assert_eq!(state.consecutive_failures, 0);

        let mut fresh = BootState {
            boots_since_healthy: 3,
            last_attempt_utc: Some(now_utc()),
            ..BootState::default()
        };
        fresh.decay_if_stale();
        assert_eq!(fresh.boots_since_healthy, 3);
    }

    #[test]
    fn healthy_and_reset_clear_counters() {
        let dir = temp_dir("healthy");
        save(
            &dir,
            &BootState {
                boots_since_healthy: 3,
                consecutive_failures: 2,
                in_progress: true,
                ..BootState::default()
            },
        )
        .unwrap();
        mark_healthy(&dir).unwrap();
        let state = load(&dir).unwrap();
        assert_eq!(state.boots_since_healthy, 0);
        assert_eq!(state.consecutive_failures, 0);
        assert!(!state.in_progress);
        assert_eq!(state.last_result.as_deref(), Some("healthy"));
        fs::remove_dir_all(&dir).unwrap();
    }
}
