//! Child-process execution, environment stripping, Xid kernel-log guard and
//! `nvidia-smi` health checks for the native NVAPI compatibility audit.
//!
//! Mirrors the safety-critical parts of `tools/nvapi_compat_audit.py`:
//! * every `NVOC_*` environment variable is stripped from the child env,
//! * probes run in their own process group and are killed on timeout while
//!   retaining partial stdout/stderr,
//! * kernel log (`journalctl -k` / `dmesg` fallback) or, on Windows, the
//!   Event Log (`nvlddmkm` TDR/FECS events) is scanned before and after probes.

use super::windows_events::{
    SystemWindowsGpuEventSource, WindowsGpuEventSource, current_unix_millis,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Environment controls/overrides that must never reach a probed child.
/// In addition to exact names, all `NVOC_*` variables are stripped.
pub const DANGEROUS_ENV_EXACT: [&str; 9] = [
    "NVOC_ALLOW_COUNTER_MEASURE",
    "NVOC_GB10_ALLOW_COUNTER_MEASURE",
    "NVOC_GB10_DISABLE_DIRECT_MEASURE",
    "NVOC_ALLOW_VFE_VAR0_WRITE",
    "NVOC_FREQ_ENUM_SWEEP",
    "NVOC_CLK_MASK_SEED",
    "NVOC_NVAPI_PATH",
    "NVOC_NVML_PATH",
    "NVOC_LINUX_VBIOS_ROOT",
];
/// Prefix-based environment stripping (covers all `NVOC_*` knobs).
pub const DANGEROUS_ENV_PREFIXES: [&str; 1] = ["NVOC_"];
/// Bounded drain after killing a timed-out child process group.
pub const TIMEOUT_DRAIN_SECONDS: f64 = 5.0;
/// Maximum Xid lines retained per scan.
pub const XID_LINE_LIMIT: usize = 50;
/// `nvidia-smi --query-gpu` fields read by the health check.
pub const SMI_QUERY_FIELDS: [&str; 10] = [
    "name",
    "uuid",
    "driver_version",
    "vbios_version",
    "pci_bus_id",
    "pstate",
    "temperature_gpu",
    "power_draw",
    "utilization_gpu",
    "gpu_recovery_action",
];
/// `nvidia-smi --query-gpu` argument matching [`SMI_QUERY_FIELDS`].
pub const SMI_QUERY_ARG: &str = "--query-gpu=name,uuid,driver_version,vbios_version,pci.bus_id,pstate,temperature.gpu,power.draw,utilization.gpu,gpu_recovery_action";
/// Legacy query (pre-recovery-action nvidia-smi) with the first 9 fields.
const SMI_LEGACY_QUERY_ARG: &str = "--query-gpu=name,uuid,driver_version,vbios_version,pci.bus_id,pstate,temperature.gpu,power.draw,utilization.gpu";
const SMI_LEGACY_FIELD_COUNT: usize = 9;

/// True when a failed primary health query failed specifically because the
/// `nvidia-smi` build does not recognize the requested recovery field/query.
/// Timeouts, spawn errors, and unrelated failures must keep the primary
/// diagnostics instead of falling back to the legacy 9-field query.
fn recovery_query_field_unsupported(res: &RunResult) -> bool {
    if res.spawn_error.is_some() || res.timed_out || res.rc == Some(0) {
        return false;
    }
    let stderr = res.stderr.to_ascii_lowercase();
    stderr.contains("gpu_recovery_action")
        || stderr.contains("not a valid field")
        || stderr.contains("invalid field")
        || stderr.contains("unknown field")
        || stderr.contains("invalid query")
        || stderr.contains("unknown query")
}

/// True when a kernel-log payload is empty or contains only no-entries
/// placeholder notices (e.g. journalctl's `-- No entries --`). Such payloads
/// are not proof that the kernel log was readable.
fn kernel_log_payload_is_placeholder(stdout: &str) -> bool {
    for line in stdout.lines() {
        let normalized = line
            .trim()
            .trim_matches(|ch: char| ch == '-' || ch == '[' || ch == ']' || ch.is_whitespace())
            .trim()
            .to_ascii_lowercase();
        if normalized.is_empty() {
            continue;
        }
        if !matches!(
            normalized.as_str(),
            "no entries" | "no entries found" | "no kernel entries"
        ) {
            return false;
        }
    }
    true
}

/// Child environment as a vector of key/value pairs.
pub type ChildEnv = Vec<(OsString, OsString)>;

/// True when an environment variable name must be stripped from child env.
pub fn is_dangerous_env_key(key: &str) -> bool {
    DANGEROUS_ENV_EXACT.contains(&key)
        || DANGEROUS_ENV_PREFIXES
            .iter()
            .any(|prefix| key.starts_with(prefix))
}

/// Remove every dangerous/`NVOC_*` variable from an explicit env map.
/// Returns the filtered environment and sorted stripped names.
pub fn strip_nvoc_env<I>(vars: I) -> (ChildEnv, Vec<String>)
where
    I: IntoIterator<Item = (OsString, OsString)>,
{
    let mut kept = Vec::new();
    let mut stripped = Vec::new();
    for (key, value) in vars {
        let key_str = key.to_string_lossy();
        if is_dangerous_env_key(&key_str) {
            stripped.push(key_str.into_owned());
        } else {
            kept.push((key, value));
        }
    }
    stripped.sort();
    (kept, stripped)
}

/// Copy the current process environment, stripping all `NVOC_*` controls.
pub fn make_child_env() -> (ChildEnv, Vec<String>) {
    strip_nvoc_env(std::env::vars_os())
}

/// Result of one child process invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunResult {
    pub rc: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub elapsed_ms: u64,
    pub timed_out: bool,
    pub spawn_error: Option<String>,
}

impl RunResult {
    fn spawn_failed(message: String, elapsed_ms: u64) -> Self {
        Self {
            rc: None,
            stdout: String::new(),
            stderr: message.clone(),
            elapsed_ms,
            timed_out: false,
            spawn_error: Some(message),
        }
    }
}

/// Process executor abstraction (real OS processes by default; injectable in
/// tests for deterministic end-to-end runner coverage).
pub trait ProcessExecutor {
    fn run(&self, argv: &[String], timeout: Duration, env: &[(OsString, OsString)]) -> RunResult;
}

/// Default executor spawning real child processes.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemExecutor;

impl ProcessExecutor for SystemExecutor {
    fn run(&self, argv: &[String], timeout: Duration, env: &[(OsString, OsString)]) -> RunResult {
        run_process(argv, timeout, env)
    }
}

struct CapturedReader {
    buf: Arc<Mutex<Vec<u8>>>,
    done: mpsc::Receiver<()>,
    handle: Option<thread::JoinHandle<()>>,
    completed: bool,
}

impl CapturedReader {
    fn spawn<R: Read + Send + 'static>(mut reader: R) -> Self {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let buf_thread = Arc::clone(&buf);
        let (tx, done) = mpsc::channel();
        let handle = thread::spawn(move || {
            let mut chunk = [0u8; 4096];
            loop {
                match reader.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        if let Ok(mut guard) = buf_thread.lock() {
                            guard.extend_from_slice(&chunk[..n]);
                        }
                    }
                    Err(ref err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
            let _ = tx.send(());
        });
        Self {
            buf,
            done,
            handle: Some(handle),
            completed: false,
        }
    }

    fn finish(&mut self) {
        self.completed = true;
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }

    fn poll(&mut self) {
        if self.completed {
            return;
        }
        match self.done.try_recv() {
            Ok(()) | Err(mpsc::TryRecvError::Disconnected) => self.finish(),
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }

    fn wait_bounded(&mut self, timeout: Duration) {
        if self.completed {
            return;
        }
        match self.done.recv_timeout(timeout) {
            Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => self.finish(),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    }

    fn snapshot(&self) -> String {
        let bytes = self
            .buf
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        normalize_newlines(&String::from_utf8_lossy(&bytes))
    }
}

fn normalize_newlines(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            out.push('\n');
        } else {
            out.push(ch);
        }
    }
    out
}

fn exit_code_from_status(status: ExitStatus) -> Option<i32> {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        status.code().or_else(|| status.signal().map(|sig| -sig))
    }
    #[cfg(not(unix))]
    {
        status.code()
    }
}

fn kill_process_group(child: &mut std::process::Child) {
    #[cfg(target_os = "linux")]
    {
        // Negative pid targets the whole process group created with
        // `process_group(0)` (mirrors Python's os.killpg(proc.pid, SIGKILL)).
        let pid = child.id() as i32;
        if pid > 0 {
            // SAFETY: plain syscall wrapper; no memory pointers involved.
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
        }
    }
    let _ = child.kill();
}

/// Run one child process, enforcing `timeout` and retaining partial output.
pub fn run_process(argv: &[String], timeout: Duration, env: &[(OsString, OsString)]) -> RunResult {
    run_process_with_drain(
        argv,
        timeout,
        env,
        Duration::from_secs_f64(TIMEOUT_DRAIN_SECONDS),
    )
}

pub(crate) fn run_process_with_drain(
    argv: &[String],
    timeout: Duration,
    env: &[(OsString, OsString)],
    drain_timeout: Duration,
) -> RunResult {
    let start = Instant::now();
    if argv.is_empty() {
        return RunResult::spawn_failed("empty argv".to_string(), 0);
    }
    let mut command = Command::new(&argv[0]);
    command
        .args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_clear()
        .envs(env.iter().cloned());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => {
            let elapsed_ms = start.elapsed().as_millis() as u64;
            return RunResult::spawn_failed(err.to_string(), elapsed_ms);
        }
    };
    let stdout_pipe = child.stdout.take().expect("stdout piped");
    let stderr_pipe = child.stderr.take().expect("stderr piped");
    let mut stdout_reader = CapturedReader::spawn(stdout_pipe);
    let mut stderr_reader = CapturedReader::spawn(stderr_pipe);

    let deadline = start + timeout;
    let mut status: Option<ExitStatus> = None;
    let mut timed_out = false;
    loop {
        if status.is_none() {
            match child.try_wait() {
                Ok(Some(st)) => status = Some(st),
                Ok(None) => {}
                Err(_) => {}
            }
        }
        stdout_reader.poll();
        stderr_reader.poll();
        if status.is_some() && stdout_reader.completed && stderr_reader.completed {
            break;
        }
        if Instant::now() >= deadline {
            timed_out = true;
            break;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        thread::sleep(remaining.min(Duration::from_millis(10)));
    }

    if timed_out {
        kill_process_group(&mut child);
        let drain_deadline = Instant::now() + drain_timeout;
        for reader in [&mut stdout_reader, &mut stderr_reader] {
            let remaining = drain_deadline.saturating_duration_since(Instant::now());
            if !remaining.is_zero() {
                reader.wait_bounded(remaining);
            }
        }
        // Best-effort reap of the SIGKILLed leader (a detached grandchild may
        // still hold the pipes open, so never block indefinitely here).
        let reap_deadline = Instant::now() + Duration::from_millis(500);
        while Instant::now() < reap_deadline {
            match child.try_wait() {
                Ok(Some(_)) | Err(_) => break,
                Ok(None) => thread::sleep(Duration::from_millis(5)),
            }
        }
    }

    let stdout = stdout_reader.snapshot();
    let stderr = stderr_reader.snapshot();
    let elapsed_ms = start.elapsed().as_millis() as u64;
    let rc = if timed_out {
        None
    } else {
        status.and_then(exit_code_from_status)
    };
    RunResult {
        rc,
        stdout,
        stderr,
        elapsed_ms,
        timed_out,
        spawn_error: None,
    }
}

fn line_matches_xid(line: &str) -> bool {
    line.contains("Xid") || line.contains("PMU has halted") || line.contains("RESET_REQUIRED")
}

fn truncate_chars(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    text.chars().take(limit).collect()
}

/// Extract unique kernel-log lines matching the Xid / PMU-halt / reset markers.
pub fn extract_xid_lines(text: &str) -> Vec<String> {
    let mut hits = Vec::new();
    for raw_line in text.lines() {
        if !line_matches_xid(raw_line) {
            continue;
        }
        let line = truncate_chars(raw_line.trim(), 600);
        if !line.is_empty() && !hits.contains(&line) {
            hits.push(line);
            if hits.len() >= XID_LINE_LIMIT {
                break;
            }
        }
    }
    hits
}

/// Scan CLI stdout/stderr (including partial timeout output) for Xid markers.
pub fn extract_cli_xid_lines(stdout: &str, stderr: &str) -> Vec<String> {
    let combined = format!("{stdout}\n{stderr}");
    let mut hits: Vec<String> = Vec::new();
    for line in combined.lines() {
        if !line_matches_xid(line) {
            continue;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let hit = truncate_chars(trimmed, 300);
        if !hits.contains(&hit) {
            hits.push(hit);
            if hits.len() >= XID_LINE_LIMIT {
                break;
            }
        }
    }
    hits
}

/// Auto-optimizer's instability baseline/recovery window (seconds before a
/// stress run). Used for the initial Windows Event Log baseline query.
pub const WINDOWS_EVENT_BASELINE_SECONDS: i64 = 30;

/// Kernel-log / Windows Event Log Xid-TDR-FECS scanner.
#[derive(Clone)]
pub struct XidGuard {
    pub enabled: bool,
    pub backend: String,
    pub baseline_hits: Vec<String>,
    journalctl: Option<PathBuf>,
    dmesg: Option<PathBuf>,
    scan_env: ChildEnv,
    windows_events: Option<Arc<dyn WindowsGpuEventSource>>,
    windows_baseline_start_ms: Option<i128>,
    windows_baseline_end_ms: Option<i128>,
    windows_target_gpu_id: Option<u32>,
}

impl std::fmt::Debug for XidGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("XidGuard")
            .field("enabled", &self.enabled)
            .field("backend", &self.backend)
            .field("baseline_hits", &self.baseline_hits)
            .field("journalctl", &self.journalctl)
            .field("dmesg", &self.dmesg)
            .field("windows_target_gpu_id", &self.windows_target_gpu_id)
            .finish()
    }
}

impl XidGuard {
    /// Construct a guard resolving `journalctl`/`dmesg` from `PATH` and
    /// wiring the real Windows Event Log source on Windows hosts.
    pub fn new(enabled: bool) -> Self {
        let scan_env: ChildEnv = std::env::vars_os().collect();
        let mut guard = Self::with_binaries(
            enabled,
            find_in_path("journalctl"),
            find_in_path("dmesg"),
            scan_env,
        );
        if cfg!(windows) {
            guard.set_windows_event_source(Some(Arc::new(SystemWindowsGpuEventSource)));
        }
        guard
    }

    pub(crate) fn with_binaries(
        enabled: bool,
        journalctl: Option<PathBuf>,
        dmesg: Option<PathBuf>,
        scan_env: ChildEnv,
    ) -> Self {
        let backend = if enabled {
            "uninitialised".to_string()
        } else {
            "disabled".to_string()
        };
        Self {
            enabled,
            backend,
            baseline_hits: Vec::new(),
            journalctl,
            dmesg,
            scan_env,
            windows_events: None,
            windows_baseline_start_ms: None,
            windows_baseline_end_ms: None,
            windows_target_gpu_id: None,
        }
    }

    /// Attach/replace the Windows Event Log query backend.
    pub fn set_windows_event_source(&mut self, source: Option<Arc<dyn WindowsGpuEventSource>>) {
        self.windows_events = source;
    }

    /// Restrict Windows Event Log hits to one GPU id (`pci_bus * 256`).
    /// `None` matches system-wide events and every GPU.
    pub fn set_target_gpu_id(&mut self, target_gpu_id: Option<u32>) {
        self.windows_target_gpu_id = target_gpu_id;
    }

    pub fn target_gpu_id(&self) -> Option<u32> {
        self.windows_target_gpu_id
    }

    pub fn uses_windows_event_log(&self) -> bool {
        self.backend == "windows_event_log"
    }

    fn windows_hits(&self, events: &[super::windows_events::WindowsGpuEvent]) -> Vec<String> {
        let mut hits: Vec<String> = events
            .iter()
            .filter(|event| event.matches_target_gpu(self.windows_target_gpu_id))
            .map(|event| event.report_line())
            .collect();
        hits.sort();
        hits.dedup();
        hits.truncate(XID_LINE_LIMIT);
        hits
    }

    /// Re-run the initial 30s Windows Event Log baseline query after the
    /// target GPU id was refined (e.g. from `nvidia-smi` `pci.bus_id`).
    pub fn refresh_windows_baseline(&mut self) -> Result<Vec<String>, String> {
        if !self.enabled || self.backend != "windows_event_log" {
            return Ok(Vec::new());
        }
        let source = self
            .windows_events
            .as_ref()
            .ok_or_else(|| "Windows Event Log backend is not configured".to_string())?;
        let start_ms = self.windows_baseline_start_ms.unwrap_or_else(|| {
            current_unix_millis() - WINDOWS_EVENT_BASELINE_SECONDS as i128 * 1000
        });
        let end_ms = self
            .windows_baseline_end_ms
            .unwrap_or_else(current_unix_millis);
        let events = source.query(start_ms, end_ms).ok_or_else(|| {
            "Windows Event Log query failed (System / DriverFrameworks-UserMode/Operational)"
                .to_string()
        })?;
        self.baseline_hits = self.windows_hits(&events);
        Ok(self.baseline_hits.clone())
    }

    /// Establish the guard backend and capture baseline fault/event hits.
    ///
    /// A successful exit code is not enough: on hosts where the caller lacks
    /// journal read permission (e.g. not in `systemd-journal`/`adm`),
    /// `journalctl -k -b` can exit 0 with empty stdout and no error. Only a
    /// non-empty kernel-log payload proves the log was actually readable, so
    /// empty output is rejected and falls through to `dmesg` (or fails closed
    /// with the guard-unavailable error).
    pub fn initialize(&mut self, exec: &dyn ProcessExecutor) -> Result<(), String> {
        if !self.enabled {
            return Ok(());
        }
        if let Some(journalctl) = &self.journalctl {
            let argv = vec![
                journalctl.to_string_lossy().into_owned(),
                "-k".to_string(),
                "-b".to_string(),
                "--no-pager".to_string(),
                "-o".to_string(),
                "cat".to_string(),
            ];
            let res = exec.run(&argv, Duration::from_secs(15), &self.scan_env);
            if res.rc == Some(0)
                && !res.timed_out
                && !kernel_log_payload_is_placeholder(&res.stdout)
            {
                self.backend = "journalctl".to_string();
                self.baseline_hits = extract_xid_lines(&res.stdout);
                return Ok(());
            }
        }
        if let Some(dmesg) = &self.dmesg {
            let argv = vec![dmesg.to_string_lossy().into_owned()];
            let res = exec.run(&argv, Duration::from_secs(15), &self.scan_env);
            if res.rc == Some(0)
                && !res.timed_out
                && !kernel_log_payload_is_placeholder(&res.stdout)
            {
                self.backend = "dmesg".to_string();
                self.baseline_hits = extract_xid_lines(&res.stdout);
                return Ok(());
            }
        }
        if let Some(source) = self.windows_events.clone() {
            let end_ms = current_unix_millis();
            let start_ms = end_ms - WINDOWS_EVENT_BASELINE_SECONDS as i128 * 1000;
            if let Some(events) = source.query(start_ms, end_ms) {
                self.windows_baseline_start_ms = Some(start_ms);
                self.windows_baseline_end_ms = Some(end_ms);
                self.backend = "windows_event_log".to_string();
                self.baseline_hits = self.windows_hits(&events);
                return Ok(());
            }
        }
        let message = if self.windows_events.is_some() {
            "cannot read Windows Event Log (System / DriverFrameworks nvlddmkm events); \
             rerun with --no-xid-check to explicitly disable the Xid guard"
        } else {
            "cannot read kernel log via `journalctl -k` or `dmesg`; rerun with \
             --no-xid-check to explicitly disable the Xid guard"
        };
        Err(message.to_string())
    }

    /// Scan kernel-log or Windows Event Log fault lines since an epoch
    /// timestamp (or the run baseline start for the Windows final scan).
    pub fn scan_since(
        &self,
        since_epoch: Option<f64>,
        exec: &dyn ProcessExecutor,
    ) -> Result<Vec<String>, String> {
        if !self.enabled {
            return Ok(Vec::new());
        }
        if self.backend == "journalctl" {
            if let Some(journalctl) = &self.journalctl {
                let mut argv = vec![
                    journalctl.to_string_lossy().into_owned(),
                    "-k".to_string(),
                    "-b".to_string(),
                    "--no-pager".to_string(),
                    "-o".to_string(),
                    "cat".to_string(),
                ];
                if let Some(epoch) = since_epoch {
                    argv.push("--since".to_string());
                    argv.push(format!("@{}", epoch as i64));
                }
                let res = exec.run(&argv, Duration::from_secs(15), &self.scan_env);
                if res.timed_out || res.rc != Some(0) {
                    return Err(format!(
                        "journalctl scan failed: rc={} {}",
                        python_opt_int(res.rc),
                        truncate_chars(res.stderr.trim(), 200)
                    ));
                }
                return Ok(extract_xid_lines(&res.stdout));
            }
        }
        if self.backend == "dmesg" {
            if let Some(dmesg) = &self.dmesg {
                let argv = vec![dmesg.to_string_lossy().into_owned()];
                let res = exec.run(&argv, Duration::from_secs(15), &self.scan_env);
                if res.timed_out || res.rc != Some(0) {
                    return Err(format!(
                        "dmesg scan failed: rc={} {}",
                        python_opt_int(res.rc),
                        truncate_chars(res.stderr.trim(), 200)
                    ));
                }
                return Ok(extract_xid_lines(&res.stdout));
            }
        }
        if self.backend == "windows_event_log" {
            let source = self
                .windows_events
                .as_ref()
                .ok_or_else(|| "Windows Event Log backend is not configured".to_string())?;
            let end_ms = current_unix_millis();
            let start_ms = match since_epoch {
                Some(epoch) => (epoch * 1000.0).floor() as i128,
                None => self
                    .windows_baseline_start_ms
                    .unwrap_or_else(|| end_ms - WINDOWS_EVENT_BASELINE_SECONDS as i128 * 1000),
            };
            let events = source.query(start_ms, end_ms).ok_or_else(|| {
                "Windows Event Log query failed (System / DriverFrameworks-UserMode/Operational)"
                    .to_string()
            })?;
            return Ok(self.windows_hits(&events));
        }
        Ok(Vec::new())
    }
}

fn python_opt_int(value: Option<i32>) -> String {
    match value {
        Some(v) => v.to_string(),
        None => "None".to_string(),
    }
}

pub(crate) fn is_executable_file(path: &Path) -> bool {
    #[cfg(unix)]
    {
        if !path.is_file() {
            return false;
        }
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .map(|meta| meta.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

/// Resolve an executable name on `PATH` (Python `shutil.which` subset).
pub(crate) fn find_in_path(binary: &str) -> Option<PathBuf> {
    #[cfg(not(unix))]
    {
        let _ = binary;
        None
    }
    #[cfg(unix)]
    {
        let path_var = std::env::var_os("PATH")?;
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(binary);
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
        None
    }
}

/// Truncate text with the Python reference marker (`limit` in characters).
pub fn truncate_text(text: &str, limit: usize) -> String {
    let total = text.chars().count();
    if total <= limit {
        return text.to_string();
    }
    let head: String = text.chars().take(limit).collect();
    format!("{head}\n...[truncated {} chars]", total - limit)
}

/// Unhealthy GPU markers (case-insensitive alternatives from the Python spec).
pub fn find_unhealthy_marker(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let fixed = [
        "requires reset",
        "requires a reset",
        "reset required",
        "gpu is lost",
        "fallen off the bus",
        "no devices were found",
        "unable to determine the device handle",
        "nvidia-smi has failed",
        "could not communicate",
        "couldnot communicate",
        "could n't communicate",
        "couldn't communicate",
        "could nt communicate",
        "couldnt communicate",
    ];
    let mut best: Option<(usize, usize)> = None;
    for pattern in fixed {
        if let Some(start) = lower.find(pattern) {
            let end = start + pattern.len();
            if best.is_none_or(|(best_start, _)| start < best_start) {
                best = Some((start, end));
            }
        }
    }
    best.map(|(start, end)| text[start..end].to_string())
}

/// Result of the `nvidia-smi` health probe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HealthReport {
    pub ok: bool,
    pub reason: String,
    pub plain_rc: Option<i32>,
    pub query_rc: Option<i32>,
    pub unhealthy_match: Option<String>,
    pub devices: Vec<BTreeMap<String, String>>,
    pub plain_output_excerpt: String,
    pub plain_stderr: String,
    pub query_stderr: String,
}

/// Normalize a `gpu_recovery_action` cell by trimming whitespace and any
/// enclosing brackets/parentheses (e.g. `[N/A]`, `[Not Supported]`).
fn normalize_recovery_action_value(value: &str) -> &str {
    let mut trimmed = value.trim();
    loop {
        let bytes = trimmed.as_bytes();
        if bytes.len() >= 2
            && matches!(
                (bytes[0], bytes[bytes.len() - 1]),
                (b'[', b']') | (b'(', b')') | (b'{', b'}')
            )
        {
            trimmed = trimmed[1..trimmed.len() - 1].trim();
        } else {
            break;
        }
    }
    trimmed
}

/// `nvidia-smi` reports no recovery action with `None`, `N/A` or
/// `Not Supported` (case-insensitive, optionally bracketed).
fn is_benign_recovery_action(value: &str) -> bool {
    matches!(
        normalize_recovery_action_value(value)
            .to_ascii_lowercase()
            .as_str(),
        "none" | "n/a" | "not supported"
    )
}

fn gpu_row_identity(row: &BTreeMap<String, String>) -> String {
    let uuid = row.get("uuid").map(|v| v.trim()).filter(|v| !v.is_empty());
    let pci_bus_id = row
        .get("pci_bus_id")
        .map(|v| v.trim())
        .filter(|v| !v.is_empty());
    match (uuid, pci_bus_id) {
        (Some(uuid), Some(pci_bus_id)) => format!("uuid={uuid}, pci_bus_id={pci_bus_id}"),
        (Some(uuid), None) => format!("uuid={uuid}"),
        (None, Some(pci_bus_id)) => format!("pci_bus_id={pci_bus_id}"),
        (None, None) => "identity=unknown".to_string(),
    }
}

/// Verify `nvidia-smi` works and the GPU does not report "requires reset".
///
/// The `nvidia-smi` query is host-global (no `-g` selector):
/// `gpu_recovery_action` is checked for every visible GPU, so one GPU marked
/// `Reset` fails the health check even when a probe targets another GPU with
/// `-g`. This is intentional — a reset-required GPU makes the host unsafe for
/// further catalog probes.
pub fn check_gpu_health(
    exec: &dyn ProcessExecutor,
    child_env: &[(OsString, OsString)],
) -> HealthReport {
    let timeout = Duration::from_secs(15);
    let plain_argv = vec!["nvidia-smi".to_string()];
    let query_argv = vec![
        "nvidia-smi".to_string(),
        SMI_QUERY_ARG.to_string(),
        "--format=csv,noheader".to_string(),
    ];
    let legacy_query_argv = vec![
        "nvidia-smi".to_string(),
        SMI_LEGACY_QUERY_ARG.to_string(),
        "--format=csv,noheader".to_string(),
    ];
    let plain = exec.run(&plain_argv, timeout, child_env);
    let mut query = exec.run(&query_argv, timeout, child_env);
    let mut query_fields: &[&str] = &SMI_QUERY_FIELDS;
    if recovery_query_field_unsupported(&query) {
        let legacy = exec.run(&legacy_query_argv, timeout, child_env);
        if legacy.spawn_error.is_none()
            && legacy.rc == Some(0)
            && !legacy.timed_out
            && !legacy.stdout.trim().is_empty()
        {
            query = legacy;
            query_fields = &SMI_QUERY_FIELDS[..SMI_LEGACY_FIELD_COUNT];
        }
    }
    let combined = format!(
        "{}\n{}\n{}\n{}",
        plain.stdout, plain.stderr, query.stdout, query.stderr
    );
    let mut rows: Vec<BTreeMap<String, String>> = Vec::new();
    if query.rc == Some(0) && !query.stdout.trim().is_empty() {
        for line in query.stdout.lines() {
            let cells: Vec<String> = line
                .split(',')
                .map(|cell| cell.trim().to_string())
                .collect();
            if cells.iter().all(|cell| cell.is_empty()) {
                continue;
            }
            let mut row = BTreeMap::new();
            for (idx, cell) in cells.into_iter().enumerate() {
                if let Some(field) = query_fields.get(idx) {
                    row.insert((*field).to_string(), cell);
                }
            }
            if !row.is_empty() {
                rows.push(row);
            }
        }
    }
    let recovery_field_requested = query_fields.contains(&"gpu_recovery_action");
    let mut recovery_match: Option<String> = None;
    let mut recovery_unavailable = false;
    if query.rc == Some(0) && !query.stdout.trim().is_empty() && recovery_field_requested {
        for row in &rows {
            let identity = gpu_row_identity(row);
            match row.get("gpu_recovery_action").map(|value| value.trim()) {
                Some(value) if !value.is_empty() => {
                    if !is_benign_recovery_action(value) {
                        recovery_match = Some(format!(
                            "gpu_recovery_action={} ({identity})",
                            normalize_recovery_action_value(value)
                        ));
                        break;
                    }
                }
                Some(_) => {
                    recovery_unavailable = true;
                    recovery_match = Some(format!("gpu_recovery_action=<empty> ({identity})"));
                    break;
                }
                None => {
                    recovery_unavailable = true;
                    recovery_match = Some(format!("gpu_recovery_action=<missing> ({identity})"));
                    break;
                }
            }
        }
    }
    let bad_match = find_unhealthy_marker(&combined);
    let mut ok = plain.rc == Some(0)
        && query.rc == Some(0)
        && !rows.is_empty()
        && bad_match.is_none()
        && recovery_match.is_none();
    let mut reason = "healthy".to_string();
    let spawn_error = plain
        .spawn_error
        .as_ref()
        .or(query.spawn_error.as_ref())
        .cloned();
    if let Some(err) = spawn_error {
        ok = false;
        reason = format!("nvidia-smi unavailable: {err}");
    } else if let Some(marker) = &bad_match {
        ok = false;
        reason = format!("unhealthy marker: {marker}");
    } else if let Some(marker) = &recovery_match {
        ok = false;
        reason = if recovery_unavailable {
            format!("GPU recovery action missing or empty: {marker}")
        } else {
            format!("unhealthy GPU recovery action: {marker}")
        };
    } else if plain.rc != Some(0) || query.rc != Some(0) {
        ok = false;
        let stderr = if !plain.stderr.is_empty() {
            &plain.stderr
        } else {
            &query.stderr
        };
        reason = format!(
            "nvidia-smi failed (plain rc={}, query rc={}): {}",
            python_opt_int(plain.rc),
            python_opt_int(query.rc),
            truncate_chars(stderr.trim(), 200)
        );
    } else if rows.is_empty() {
        ok = false;
        reason = "nvidia-smi query returned no GPU rows".to_string();
    }
    let unhealthy_match = bad_match.or(recovery_match);
    HealthReport {
        ok,
        reason,
        plain_rc: plain.rc,
        query_rc: query.rc,
        unhealthy_match,
        devices: rows,
        plain_output_excerpt: truncate_text(&plain.stdout, 1500),
        plain_stderr: truncate_text(&plain.stderr, 500),
        query_stderr: truncate_text(&query.stderr, 500),
    }
}

/// One kernel-log or CLI-output Xid event recorded in the report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct XidEvent {
    pub phase: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub probe_id: Option<String>,
    pub source: String,
    pub line: String,
}

/// Per-probe Xid check metadata.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct XidCheck {
    pub checked: bool,
    pub backend: Option<String>,
    pub hits: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}
