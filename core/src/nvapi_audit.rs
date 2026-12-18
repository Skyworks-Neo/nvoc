//! Native deterministic read-only NVAPI compatibility audit.
//!
//! This module replaces the standalone Python probe runner
//! (`tools/nvapi_compat_audit.py`) with an in-process `nvoc-core` engine that
//! the CLI can call directly. It keeps the exact safety model:
//!
//! * only the embedded 62-probe read-only catalog can ever be spawned;
//! * the 88 mutating commands are catalogued for reference and never executed;
//! * `--force` is rejected and all `NVOC_*` env overrides are stripped from
//!   child processes;
//! * a kernel-log Xid guard (`journalctl -k`, `dmesg` fallback) on Linux and
//!   a Windows Event Log guard (`nvlddmkm` TDR/FECS events, matching the
//!   auto-optimizer criteria) on Windows, plus `nvidia-smi` health checks,
//!   abort the run on fault events (exit 3) or an unhealthy GPU (exit 4);
//! * verdicts come only from deterministic heuristics, and the JSON/Markdown
//!   report schema stays compatible with the Python runner and workflow.
//!
//! The public entry points are [`run`] (with [`AuditOptions`] returning an
//! [`AuditBatch`] of per-GPU [`AuditOutcome`]s: an explicit `-g/--gpu` audits
//! one GPU, while an omitted selector audits every enumerated GPU sequentially
//! with one report per card), the embedded [`catalog`] / [`mutating_catalog`]
//! accessors, and [`render_catalog_text`] for a `--list`-style listing. Pure
//! helpers ([`evaluate_probe`], [`judge_doctor`], [`run_sanity_checks`],
//! [`compare_with_baseline`], [`render_markdown`], ...) are exported for tests
//! and CLI reuse.

// Command-specific heuristics mirror the Python reference's nested
// `if command == ... { if let Value::Object(..) = output { .. } }` shape for
// line-by-line parity; keep the explicit nesting.
#![allow(clippy::collapsible_if)]

mod heuristics;
mod process;
mod render;
mod sanity;
#[cfg(test)]
mod tests;
mod util;
pub(crate) mod windows_events;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

pub use heuristics::{
    DoctorEntry, DoctorInterfaces, DoctorSummary, EnvelopeInfo, ProbeRecord,
    SILENT_SUCCESS_EMPTY_SUSPICIOUS_COMMANDS, analyze_envelope, classify_error, compact_value,
    evaluate_probe, extract_selected, get_dotted_path, judge_doctor, make_capability_skip_record,
    make_not_run_record, notes_for_md, parse_json_maybe, short_status_from_error, summarize_doctor,
};
pub use process::{
    ChildEnv, DANGEROUS_ENV_EXACT, DANGEROUS_ENV_PREFIXES, HealthReport, ProcessExecutor,
    RunResult, SMI_QUERY_ARG, SMI_QUERY_FIELDS, SystemExecutor, TIMEOUT_DRAIN_SECONDS, XidCheck,
    XidEvent, XidGuard, check_gpu_health, extract_cli_xid_lines, extract_xid_lines,
    find_unhealthy_marker, is_dangerous_env_key, make_child_env, run_process, strip_nvoc_env,
    truncate_text,
};
pub use render::{
    CompareBaseline, CompareChange, CompareCurrent, CompareProbeRef, CompareReport, CompareSummary,
    compare_with_baseline, load_baseline, render_catalog_text, render_markdown, resolve_probe_args,
    slugify_gpu,
};
pub use sanity::run_sanity_checks;

/// Report schema identifier shared with the Python runner.
pub const SCHEMA_VERSION: &str = "nvoc.nvapi-compat-audit/v1";
/// Default `nvoc-cli` binary path.
pub const DEFAULT_CLI_PATH: &str = "/home/dgx/nvoc/target/release/nvoc-cli";
/// Default report output directory.
pub const DEFAULT_OUT_DIR: &str = "./nvapi-compat-audit";
/// Default per-probe timeout in seconds.
pub const DEFAULT_TIMEOUT_SECS: f64 = 30.0;
/// Known audit families in report display order.
pub const FAMILIES: [&str; 8] = [
    "info",
    "meta",
    "power",
    "clock",
    "vfp",
    "thermal-fan",
    "voltage",
    "perf",
];
/// Verdict vocabulary in report summary order.
pub const VERDICTS: [&str; 8] = [
    "OK",
    "UNSUPPORTED",
    "ERROR",
    "TIMEOUT",
    "EMPTY",
    "SUSPICIOUS",
    "ABORTED_XID",
    "NOT_RUN",
];
/// Flags that must never be passed to a probed child command.
pub const FORBIDDEN_FLAGS: [&str; 1] = ["--force"];
/// Provenance label for catalog `notes`/`sanity` annotations.
pub const CATALOG_NOTES_BASIS: &str = "manual audit annotations (GB10 620.73.04 reference + Windows 621.01/621.40 findings); not automatically derived from live output";
/// Exit code: completed run.
pub const EXIT_OK: i32 = 0;
/// Exit code: usage/baseline/safety refusal error.
pub const EXIT_USAGE: i32 = 2;
/// Exit code: Xid / PMU halt / reset required detected.
pub const EXIT_ABORTED_XID: i32 = 3;
/// Exit code: GPU unhealthy / requires reset.
pub const EXIT_GPU_UNHEALTHY: i32 = 4;
/// Exit code: preflight/Xid-guard failure.
pub const EXIT_PREFLIGHT: i32 = 5;

const CATALOG_JSON: &str = include_str!("nvapi_audit_catalog.json");

/// One embedded read-only probe entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProbeCatalogEntry {
    pub id: String,
    pub family: String,
    pub command: String,
    pub args: Vec<String>,
    pub backend: String,
    pub needs_gpu: bool,
    pub mode: String,
    pub nvapi_api: String,
    pub nvapi_id: Option<String>,
    pub sanity: String,
    pub notes: String,
    pub notes_basis: String,
    pub fields: Vec<String>,
}

/// One embedded mutating catalog entry (never executed).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MutatingCatalogEntry {
    pub command: String,
    pub family: String,
    pub nvapi_api: String,
    pub nvapi_id: Option<String>,
    pub risk: String,
    pub risk_note: String,
    pub mode: String,
    pub executed: bool,
}

#[derive(Debug, Deserialize)]
struct CatalogData {
    probes: Vec<ProbeCatalogEntry>,
    mutating: Vec<MutatingCatalogEntry>,
}

static CATALOG_DATA: LazyLock<CatalogData> = LazyLock::new(|| {
    serde_json::from_str::<CatalogData>(CATALOG_JSON)
        .expect("embedded nvapi_audit_catalog.json must be valid")
});

/// All embedded read-only probe entries.
pub fn catalog() -> &'static [ProbeCatalogEntry] {
    &CATALOG_DATA.probes
}

/// All embedded mutating catalog entries (reference only).
pub fn mutating_catalog() -> &'static [MutatingCatalogEntry] {
    &CATALOG_DATA.mutating
}

/// Summary counters for the embedded catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogStats {
    pub probe_count: usize,
    pub probe_command_count: usize,
    pub mutating_count: usize,
    pub mutating_command_count: usize,
}

/// Catalog size/coverage counters.
pub fn catalog_stats() -> CatalogStats {
    let probe_commands: BTreeSet<&str> = catalog()
        .iter()
        .map(|entry| entry.command.as_str())
        .collect();
    let mutating_commands: BTreeSet<&str> = mutating_catalog()
        .iter()
        .map(|entry| entry.command.as_str())
        .collect();
    CatalogStats {
        probe_count: catalog().len(),
        probe_command_count: probe_commands.len(),
        mutating_count: mutating_catalog().len(),
        mutating_command_count: mutating_commands.len(),
    }
}

/// Find a probe catalog entry by stable probe id.
pub fn find_probe(id: &str) -> Option<&'static ProbeCatalogEntry> {
    catalog().iter().find(|entry| entry.id == id)
}

/// Safety-whitelist refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SafetyError(pub String);

impl fmt::Display for SafetyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for SafetyError {}

/// True when a command name matches the mutating-command pattern.
pub fn is_mutating_command_name(command: &str) -> bool {
    if ["set-", "reset-", "sync-", "restart-", "clear-", "build-"]
        .iter()
        .any(|prefix| command.starts_with(prefix))
    {
        return true;
    }
    if command == "oem-oc-scanner" {
        return true;
    }
    if let Some(suffix) = command.strip_prefix("profile-") {
        return matches!(
            suffix,
            "apply"
                | "restore-last"
                | "restore"
                | "save"
                | "capture-stock"
                | "capture"
                | "copy"
                | "delete"
                | "rename"
                | "export"
                | "import"
        );
    }
    false
}

/// Hard read-only whitelist guard: refuses anything not catalogued read-only.
pub fn assert_probe_allowed(
    probe: &ProbeCatalogEntry,
    resolved_args: &[String],
) -> Result<(), SafetyError> {
    if probe.mode != "read-only" {
        return Err(SafetyError(format!(
            "refusing non-read-only probe mode: '{}'",
            probe.mode
        )));
    }
    let entries: Vec<&ProbeCatalogEntry> = catalog()
        .iter()
        .filter(|entry| entry.command == probe.command)
        .collect();
    if entries.is_empty() {
        return Err(SafetyError(format!(
            "refusing command not in read-only whitelist: '{}'",
            probe.command
        )));
    }
    if entries.iter().any(|entry| entry.mode != "read-only") {
        return Err(SafetyError(format!(
            "read-only whitelist corrupted for command '{}'",
            probe.command
        )));
    }
    if mutating_catalog()
        .iter()
        .any(|entry| entry.command == probe.command)
    {
        return Err(SafetyError(format!(
            "refusing mutating command: '{}'",
            probe.command
        )));
    }
    if is_mutating_command_name(&probe.command) {
        return Err(SafetyError(format!(
            "refusing command matching mutating pattern: '{}'",
            probe.command
        )));
    }
    for arg in probe.args.iter().chain(resolved_args.iter()) {
        if arg.contains('\0') {
            return Err(SafetyError(format!(
                "invalid argument for '{}'",
                probe.command
            )));
        }
        for flag in FORBIDDEN_FLAGS {
            if arg == flag || arg.starts_with(&format!("{flag}=")) {
                return Err(SafetyError(format!(
                    "refusing forbidden flag '{}' for '{}'",
                    arg, probe.command
                )));
            }
        }
    }
    Ok(())
}

/// Build the CLI argv for one probe (`-O json` + backend/GPU + command/args).
pub fn build_argv(
    cli: &str,
    gpu: &str,
    probe: &ProbeCatalogEntry,
    resolved_args: &[String],
) -> Result<Vec<String>, SafetyError> {
    let mut argv = vec![cli.to_string(), "-O".to_string(), "json".to_string()];
    match probe.backend.as_str() {
        "nvapi" => argv.push("--nvapi".to_string()),
        "nvml" => argv.push("--nvml".to_string()),
        "none" => {}
        other => {
            return Err(SafetyError(format!(
                "unknown backend '{}' for probe {}",
                other, probe.id
            )));
        }
    }
    if probe.needs_gpu {
        argv.push("-g".to_string());
        argv.push(gpu.to_string());
    }
    argv.push(probe.command.clone());
    argv.extend(resolved_args.iter().cloned());
    Ok(argv)
}

/// Options controlling a native audit run.
#[derive(Debug, Clone)]
pub struct AuditOptions {
    pub cli: PathBuf,
    /// Explicit `-g/--gpu` selector; `None` enumerates the live inventory and
    /// audits every detected GPU sequentially (one report per GPU).
    pub gpu: Option<String>,
    pub out_dir: PathBuf,
    pub tag: Option<String>,
    pub timeout_s: f64,
    pub only_family: Vec<String>,
    pub compare: Option<PathBuf>,
    pub no_xid_check: bool,
    pub skip_identity: bool,
}

impl Default for AuditOptions {
    fn default() -> Self {
        Self {
            cli: PathBuf::from(DEFAULT_CLI_PATH),
            gpu: None,
            out_dir: PathBuf::from(DEFAULT_OUT_DIR),
            tag: None,
            timeout_s: DEFAULT_TIMEOUT_SECS,
            only_family: Vec::new(),
            compare: None,
            no_xid_check: false,
            skip_identity: false,
        }
    }
}

impl AuditOptions {
    /// Options with reference defaults.
    pub fn new() -> Self {
        Self::default()
    }
}

/// Usage/baseline error (exit code 2; no report emitted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditError {
    Usage(String),
    Baseline(String),
}

impl AuditError {
    /// Process exit code for this error (always 2).
    pub fn exit_code(&self) -> i32 {
        EXIT_USAGE
    }

    /// Human-readable message.
    pub fn message(&self) -> &str {
        match self {
            Self::Usage(message) | Self::Baseline(message) => message,
        }
    }
}

impl fmt::Display for AuditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message())
    }
}

impl std::error::Error for AuditError {}

/// GPU identity block in `environment.gpu`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnvironmentGpu {
    pub selector: String,
    pub slug: String,
    pub gpu_id: Option<String>,
    pub name: Option<String>,
    pub codename: Option<String>,
    pub arch: Option<Value>,
    pub bios_version: Option<String>,
    pub gpu_type: Option<String>,
    pub system_type: Option<String>,
    pub driver_version: Option<String>,
    pub pci_bus_id: Option<String>,
    pub uuid: Option<String>,
}

impl EnvironmentGpu {
    fn initial(selector: &str, slug: &str) -> Self {
        Self {
            selector: selector.to_string(),
            slug: slug.to_string(),
            gpu_id: None,
            name: None,
            codename: None,
            arch: None,
            bios_version: None,
            gpu_type: None,
            system_type: None,
            driver_version: None,
            pci_bus_id: None,
            uuid: None,
        }
    }
}

/// One GPU discovered during preflight enumeration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuCandidate {
    pub gpu_id: u32,
    pub gpu_id_hex: String,
    pub pci_bus_id: Option<String>,
    pub name: Option<String>,
    pub uuid: Option<String>,
    pub selected: bool,
}

/// `environment.nvidia_smi` block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NvidiaSmiReport {
    pub health: HealthReport,
    pub devices: Vec<BTreeMap<String, String>>,
}

/// Environment/identity capture in the JSON report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EnvironmentInfo {
    pub date: String,
    pub date_utc: String,
    pub hostname: String,
    pub uname: String,
    pub platform: String,
    pub kernel: String,
    pub driver_version: Option<String>,
    pub gpu: EnvironmentGpu,
    pub nvidia_smi: Option<NvidiaSmiReport>,
    pub get_info: Option<Value>,
    pub doctor: Option<Value>,
    pub identity_skipped: bool,
    pub captured_at: Option<String>,
    pub captured_at_utc: Option<String>,
    pub nvrm_version_file: Option<String>,
    pub post_run_health: Option<HealthReport>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gpu_inventory: Vec<GpuCandidate>,
}

/// Runner configuration/audit metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunnerInfo {
    pub script: String,
    pub cli: String,
    pub gpu_selector: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requested_gpu_selector: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_selector_source: Option<String>,
    pub timeout_s: f64,
    pub out_dir: String,
    pub only_family: Option<Vec<String>>,
    pub xid_check_enabled: bool,
    pub xid_guard_backend: String,
    pub xid_guard_summary: String,
    pub env_vars_stripped: Vec<String>,
    pub never_pass_flags: Vec<String>,
    pub skip_identity: bool,
    pub read_only_whitelist_commands: usize,
    pub mutating_commands_catalogued: usize,
    pub catalog_notes_basis: String,
}

/// Verdict counters with the reference UPPERCASE JSON keys.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerdictCounts {
    #[serde(rename = "OK")]
    pub ok: usize,
    #[serde(rename = "UNSUPPORTED")]
    pub unsupported: usize,
    #[serde(rename = "ERROR")]
    pub error: usize,
    #[serde(rename = "TIMEOUT")]
    pub timeout: usize,
    #[serde(rename = "EMPTY")]
    pub empty: usize,
    #[serde(rename = "SUSPICIOUS")]
    pub suspicious: usize,
    #[serde(rename = "ABORTED_XID")]
    pub aborted_xid: usize,
    #[serde(rename = "NOT_RUN")]
    pub not_run: usize,
}

impl VerdictCounts {
    /// Read one counter by verdict name.
    pub fn get(&self, verdict: &str) -> usize {
        match verdict {
            "OK" => self.ok,
            "UNSUPPORTED" => self.unsupported,
            "ERROR" => self.error,
            "TIMEOUT" => self.timeout,
            "EMPTY" => self.empty,
            "SUSPICIOUS" => self.suspicious,
            "ABORTED_XID" => self.aborted_xid,
            "NOT_RUN" => self.not_run,
            _ => 0,
        }
    }

    fn increment(&mut self, verdict: &str) {
        match verdict {
            "OK" => self.ok += 1,
            "UNSUPPORTED" => self.unsupported += 1,
            "ERROR" => self.error += 1,
            "TIMEOUT" => self.timeout += 1,
            "EMPTY" => self.empty += 1,
            "SUSPICIOUS" => self.suspicious += 1,
            "ABORTED_XID" => self.aborted_xid += 1,
            "NOT_RUN" => self.not_run += 1,
            _ => {}
        }
    }
}

/// Per-family coverage counters.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FamilyCount {
    pub total: usize,
    pub executed: usize,
    pub verdicts: BTreeMap<String, usize>,
}

/// Report summary block.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditSummary {
    pub total_probes: usize,
    pub executed: usize,
    pub not_run: usize,
    pub verdict_counts: VerdictCounts,
    pub family_counts: BTreeMap<String, FamilyCount>,
    pub families_selected: Vec<String>,
    pub mutating_not_executed: usize,
    pub doctor_total: Option<usize>,
    pub doctor_resolved: Option<usize>,
    pub xid_events: usize,
}

/// Complete JSON report (schema compatible with the Python runner).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditReport {
    pub schema: String,
    pub generated_at: String,
    pub generated_at_utc: String,
    pub tag: Option<String>,
    pub run_status: String,
    pub abort_reason: Option<String>,
    pub exit_code: i32,
    pub gpu_slug: String,
    pub runner: RunnerInfo,
    pub environment: EnvironmentInfo,
    pub doctor_interfaces: Option<DoctorInterfaces>,
    pub summary: AuditSummary,
    pub probes: Vec<ProbeRecord>,
    pub mutating_not_executed: Vec<MutatingCatalogEntry>,
    pub xid_events: Vec<XidEvent>,
    pub compare: Option<CompareReport>,
    pub json_path: String,
    pub md_path: String,
}

/// Result of a completed/aborted audit run and its written artifacts.
#[derive(Debug, Clone)]
pub struct AuditOutcome {
    pub exit_code: i32,
    pub run_status: String,
    pub abort_reason: Option<String>,
    pub json_path: PathBuf,
    pub md_path: PathBuf,
    pub report: AuditReport,
}

/// One or more per-GPU outcomes produced by a single audit invocation.
#[derive(Debug, Clone)]
pub struct AuditBatch {
    pub outcomes: Vec<AuditOutcome>,
}

impl AuditBatch {
    /// Aggregate process exit code: the first non-zero per-GPU exit code, or
    /// `EXIT_OK` when every audited GPU completed. A preflight/abort report
    /// still yields one outcome; an empty batch fails closed with
    /// `EXIT_PREFLIGHT`.
    pub fn exit_code(&self) -> i32 {
        if self.outcomes.is_empty() {
            return EXIT_PREFLIGHT;
        }
        self.outcomes
            .iter()
            .map(|outcome| outcome.exit_code)
            .find(|code| *code != EXIT_OK)
            .unwrap_or(EXIT_OK)
    }

    /// Human-readable output lines. Single-GPU runs keep the original three
    /// lines; multi-GPU runs add a per-card `gpu:` header before each block.
    pub fn output_lines(&self) -> Vec<String> {
        let multi = self.outcomes.len() > 1;
        let mut lines = Vec::new();
        for outcome in &self.outcomes {
            if multi {
                let selector = if outcome.report.runner.gpu_selector.is_empty() {
                    outcome.report.environment.gpu.selector.as_str()
                } else {
                    outcome.report.runner.gpu_selector.as_str()
                };
                let name = outcome
                    .report
                    .environment
                    .gpu
                    .name
                    .as_deref()
                    .filter(|name| !name.is_empty())
                    .unwrap_or("unknown GPU");
                lines.push(format!("[nvapi-compat] gpu: {selector} ({name})"));
            }
            lines.extend(outcome.output_lines());
        }
        lines
    }

    /// Consume a batch expected to contain exactly one outcome.
    #[cfg(test)]
    pub(crate) fn into_single(mut self) -> AuditOutcome {
        assert_eq!(
            self.outcomes.len(),
            1,
            "expected exactly one audit outcome, got {}",
            self.outcomes.len()
        );
        self.outcomes.remove(0)
    }
}

impl AuditOutcome {
    /// One-line status summary matching the Python runner's stdout line.
    pub fn summary_line(&self) -> String {
        let counts = &self.report.summary.verdict_counts;
        format!(
            "[nvapi-compat] status={} probes={}/{} OK={} UNSUPPORTED={} ERROR={} \
             TIMEOUT={} EMPTY={} SUSPICIOUS={} ABORTED_XID={} NOT_RUN={}",
            self.run_status,
            self.report.summary.executed,
            self.report.summary.total_probes,
            counts.ok,
            counts.unsupported,
            counts.error,
            counts.timeout,
            counts.empty,
            counts.suspicious,
            counts.aborted_xid,
            counts.not_run
        )
    }

    /// Three output lines (summary + artifact paths) for CLI printing.
    pub fn output_lines(&self) -> Vec<String> {
        vec![
            self.summary_line(),
            format!("[nvapi-compat] json: {}", self.json_path.display()),
            format!("[nvapi-compat] md:   {}", self.md_path.display()),
        ]
    }
}

pub(crate) struct AuditDeps<'a> {
    pub executor: &'a dyn ProcessExecutor,
    pub journalctl: Option<PathBuf>,
    pub dmesg: Option<PathBuf>,
    pub windows_events: Option<Arc<dyn windows_events::WindowsGpuEventSource>>,
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ResolvedGpuSelection {
    gpu_id: u32,
    selector: String,
    requested: Option<String>,
    source: String,
    candidates: Vec<GpuCandidate>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PreflightFailure {
    Usage(String),
    Abort {
        status: &'static str,
        reason: String,
        candidates: Vec<GpuCandidate>,
    },
}

#[derive(Debug, Clone)]
struct RawGpuCandidate {
    gpu_id: u32,
    name: Option<String>,
    uuid: Option<String>,
}

fn selector_slug(selector: Option<&str>) -> String {
    let token: String = selector
        .unwrap_or("")
        .to_lowercase()
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .collect();
    if token.is_empty() {
        "gpu".to_string()
    } else {
        format!("gpu-{token}")
    }
}

fn parse_audit_selector(raw: &str) -> Result<u64, PreflightFailure> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(PreflightFailure::Usage(
            "-g/--gpu selector must not be empty".to_string(),
        ));
    }
    if !raw.starts_with(|c: char| c.is_ascii_digit()) {
        return Err(PreflightFailure::Usage(format!(
            "invalid GPU id {raw:?}: expected a decimal or hex (0x...) number"
        )));
    }
    let value = if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16)
            .map_err(|_| PreflightFailure::Usage(format!("invalid hex GPU id {raw:?}")))?
    } else {
        raw.parse::<u64>()
            .map_err(|_| PreflightFailure::Usage(format!("invalid decimal GPU id {raw:?}")))?
    };
    if value > u64::from(u32::MAX) {
        return Err(PreflightFailure::Usage(format!(
            "GPU id {raw:?} is out of range (must fit in u32; larger selectors would alias after truncation)"
        )));
    }
    Ok(value)
}

fn describe_candidates(candidates: &[GpuCandidate]) -> String {
    if candidates.is_empty() {
        return "none".to_string();
    }
    candidates
        .iter()
        .enumerate()
        .map(|(index, candidate)| {
            let mut parts = vec![format!(
                "index {index}: gpu_id=0x{:X} ({})",
                candidate.gpu_id, candidate.gpu_id
            )];
            if let Some(bdf) = candidate.pci_bus_id.as_deref() {
                parts.push(format!("pci={bdf}"));
            }
            if let Some(name) = candidate.name.as_deref() {
                parts.push(format!("name={name}"));
            }
            parts.join(" ")
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn audit_json_error_text(value: &Value, fallback: &str) -> String {
    value
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| match value {
            Value::Null => fallback.to_string(),
            other => other.to_string(),
        })
}

fn parse_gpu_list_candidates(stdout: &str) -> Result<Vec<RawGpuCandidate>, String> {
    let value: Value =
        serde_json::from_str(stdout).map_err(|err| format!("invalid JSON ({err})"))?;
    let top_ok = value.get("ok").and_then(Value::as_bool);
    if top_ok != Some(true) {
        let detail = value
            .get("error")
            .map(|err| audit_json_error_text(err, "top-level ok is not true"))
            .unwrap_or_else(|| format!("top-level ok={top_ok:?}"));
        return Err(format!("get-gpu-list did not report ok=true ({detail})"));
    }
    let results = value
        .get("results")
        .and_then(Value::as_array)
        .ok_or_else(|| "missing results[] array".to_string())?;
    if results.is_empty() {
        return Err("no GPUs enumerated (empty results)".to_string());
    }
    let mut out = Vec::new();
    let mut errors = Vec::new();
    let mut seen_ids = std::collections::BTreeSet::new();
    for (index, result) in results.iter().enumerate() {
        let ok = result.get("ok").and_then(Value::as_bool);
        if ok != Some(true) {
            let detail = result
                .get("error")
                .map(|err| audit_json_error_text(err, "result marked failed"))
                .unwrap_or_else(|| format!("ok={ok:?}"));
            errors.push(format!("results[{index}] failed ({detail})"));
            continue;
        }
        let output = result.get("output");
        let output_gpu_id = output
            .and_then(|obj| obj.get("gpu_id"))
            .and_then(Value::as_u64);
        let result_gpu_id = result.get("gpu_id").and_then(Value::as_u64);
        if let (Some(a), Some(b)) = (output_gpu_id, result_gpu_id)
            && a != b
        {
            errors.push(format!(
                "results[{index}] gpu_id mismatch (output={a}, result={b})"
            ));
            continue;
        }
        let Some(gpu_id) = output_gpu_id.or(result_gpu_id) else {
            errors.push(format!("results[{index}] missing gpu_id"));
            continue;
        };
        if gpu_id > u64::from(u32::MAX) {
            errors.push(format!("results[{index}] gpu_id {gpu_id} out of range"));
            continue;
        }
        if !seen_ids.insert(gpu_id as u32) {
            errors.push(format!("results[{index}] duplicate gpu_id {gpu_id}"));
            continue;
        }
        let name = output
            .and_then(|obj| obj.get("name"))
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .map(str::to_string);
        let uuid = output
            .and_then(|obj| obj.get("uuid"))
            .and_then(Value::as_str)
            .filter(|uuid| !uuid.is_empty())
            .map(str::to_string);
        out.push(RawGpuCandidate {
            gpu_id: gpu_id as u32,
            name,
            uuid,
        });
    }
    if !errors.is_empty() {
        return Err(format!(
            "partial/invalid results[] rejected ({})",
            errors.join("; ")
        ));
    }
    if out.is_empty() {
        return Err("no GPUs enumerated (empty results)".to_string());
    }
    Ok(out)
}

fn resolve_audit_gpu_selections(
    executor: &dyn ProcessExecutor,
    cli: &Path,
    requested: Option<&str>,
    health: &HealthReport,
    child_env: &process::ChildEnv,
    timeout: Duration,
) -> Result<Vec<ResolvedGpuSelection>, PreflightFailure> {
    let argv = vec![
        cli.to_string_lossy().into_owned(),
        "-O".to_string(),
        "json".to_string(),
        "--nvapi".to_string(),
        "get-gpu-list".to_string(),
    ];
    let rr = executor.run(&argv, timeout, child_env);
    let enumeration_error = |detail: String| PreflightFailure::Abort {
        status: "GPU_ENUMERATION_FAILED",
        reason: format!(
            "cannot enumerate NVAPI GPUs via `get-gpu-list --nvapi` before probing: {detail}"
        ),
        candidates: Vec::new(),
    };
    if let Some(err) = &rr.spawn_error {
        return Err(enumeration_error(format!("spawn failed: {err}")));
    }
    if rr.timed_out {
        return Err(enumeration_error("get-gpu-list timed out".to_string()));
    }
    if rr.rc != Some(0) {
        let detail = if !rr.stderr.trim().is_empty() {
            rr.stderr.trim().to_string()
        } else if !rr.stdout.trim().is_empty() {
            rr.stdout.trim().to_string()
        } else {
            format!("rc={:?}", rr.rc)
        };
        return Err(enumeration_error(truncate_text(&detail, 300)));
    }
    let raw = parse_gpu_list_candidates(&rr.stdout)
        .map_err(|err| enumeration_error(format!("get-gpu-list output rejected: {err}")))?;

    let smi_by_id: BTreeMap<u32, &BTreeMap<String, String>> = health
        .devices
        .iter()
        .filter_map(|device| {
            device
                .get("pci_bus_id")
                .and_then(|bdf| crate::target::GpuId::from_pci_str(bdf).ok())
                .map(|id| (id.0, device))
        })
        .collect();
    let mut candidates: Vec<GpuCandidate> = raw
        .into_iter()
        .map(|item| {
            let device = smi_by_id.get(&item.gpu_id).copied();
            let uuid = device
                .and_then(|row| row.get("uuid"))
                .filter(|value| !value.is_empty())
                .cloned()
                .or(item.uuid);
            let name = item
                .name
                .or_else(|| device.and_then(|row| row.get("name")).cloned());
            let pci_bus_id = device.and_then(|row| row.get("pci_bus_id")).cloned();
            GpuCandidate {
                gpu_id: item.gpu_id,
                gpu_id_hex: format!("0x{:X}", item.gpu_id),
                pci_bus_id,
                name,
                uuid,
                selected: false,
            }
        })
        .collect();
    candidates.sort_by_key(|candidate| candidate.gpu_id);
    candidates.dedup_by_key(|candidate| candidate.gpu_id);

    // Fail closed on an incomplete/inconsistent inventory: the NVAPI
    // enumeration must agree with the `nvidia-smi` health rows (mapped by
    // domain-aware PCI BDF, the same id packing used everywhere else). Without
    // this cross-check an NVAPI subset could silently pass as the full host
    // inventory during auto-multi auditing.
    let health_ids = health
        .devices
        .iter()
        .enumerate()
        .map(|(index, device)| {
            device
                .get("pci_bus_id")
                .ok_or_else(|| format!("health device {index}: missing pci_bus_id"))
                .and_then(|bdf| {
                    crate::target::GpuId::from_pci_str(bdf)
                        .map(|id| id.0)
                        .map_err(|err| {
                            format!("health device {index}: invalid pci_bus_id {bdf:?} ({err})")
                        })
                })
        })
        .collect::<Result<BTreeSet<u32>, String>>();
    let candidate_ids: BTreeSet<u32> = candidates.iter().map(|c| c.gpu_id).collect();
    match health_ids {
        Ok(ids) if ids == candidate_ids => {}
        Ok(ids) => {
            let fmt_ids = |set: &BTreeSet<u32>| {
                set.iter()
                    .map(|id| format!("0x{id:X}"))
                    .collect::<Vec<_>>()
                    .join(",")
            };
            return Err(PreflightFailure::Abort {
                status: "GPU_ENUMERATION_FAILED",
                reason: format!(
                    "NVAPI get-gpu-list inventory [{}] does not match nvidia-smi health inventory [{}]; \
                     refusing partial/inconsistent GPU selection (candidates: {})",
                    fmt_ids(&candidate_ids),
                    fmt_ids(&ids),
                    describe_candidates(&candidates)
                ),
                candidates,
            });
        }
        Err(err) => {
            return Err(PreflightFailure::Abort {
                status: "GPU_ENUMERATION_FAILED",
                reason: format!(
                    "cannot validate NVAPI get-gpu-list inventory against nvidia-smi health rows: {err}"
                ),
                candidates,
            });
        }
    }

    let requested_raw = requested.map(str::trim).map(str::to_string);
    match requested_raw.as_deref() {
        Some("") => Err(PreflightFailure::Usage(
            "-g/--gpu selector must not be empty".to_string(),
        )),
        Some(raw_selector) => {
            let input = parse_audit_selector(raw_selector)?;
            let (index, source) = if input < 256 {
                let index = input as usize;
                if index >= candidates.len() {
                    return Err(PreflightFailure::Abort {
                        status: "GPU_SELECTOR_MISMATCH",
                        reason: format!(
                            "-g/--gpu index {index} is out of range (candidates: {})",
                            describe_candidates(&candidates)
                        ),
                        candidates,
                    });
                }
                (index, "explicit-index")
            } else if let Some((index, _)) = candidates
                .iter()
                .enumerate()
                .find(|(_, candidate)| u64::from(candidate.gpu_id) == input)
            {
                (index, "explicit-id")
            } else if let Some(legacy) = input
                .checked_mul(256)
                .and_then(|value| u32::try_from(value).ok())
                && let Some((index, _)) = candidates
                    .iter()
                    .enumerate()
                    .find(|(_, candidate)| candidate.gpu_id == legacy)
            {
                (index, "explicit-legacy-id")
            } else {
                return Err(PreflightFailure::Abort {
                    status: "GPU_SELECTOR_MISMATCH",
                    reason: format!(
                        "-g/--gpu selector {raw_selector} does not match any enumerated GPU \
                         (candidates: {})",
                        describe_candidates(&candidates)
                    ),
                    candidates,
                });
            };
            Ok(vec![build_gpu_selection(
                &candidates,
                index,
                requested_raw,
                source,
            )])
        }
        None => {
            if candidates.is_empty() {
                return Err(PreflightFailure::Abort {
                    status: "GPU_ENUMERATION_FAILED",
                    reason: "get-gpu-list returned no GPUs".to_string(),
                    candidates: Vec::new(),
                });
            }
            if candidates.len() == 1 {
                return Ok(vec![build_gpu_selection(
                    &candidates,
                    0,
                    None,
                    "auto-single",
                )]);
            }
            // Default multi-GPU behavior: audit each enumerated card
            // sequentially in deterministic GPU-id order, one report per card.
            Ok((0..candidates.len())
                .map(|index| build_gpu_selection(&candidates, index, None, "auto-multi"))
                .collect())
        }
    }
}

fn build_gpu_selection(
    candidates: &[GpuCandidate],
    selected_index: usize,
    requested: Option<String>,
    source: &str,
) -> ResolvedGpuSelection {
    let selected_id = candidates[selected_index].gpu_id;
    let marked = candidates
        .iter()
        .cloned()
        .map(|mut candidate| {
            candidate.selected = candidate.gpu_id == selected_id;
            candidate
        })
        .collect();
    ResolvedGpuSelection {
        gpu_id: selected_id,
        selector: format!("0x{selected_id:X}"),
        requested,
        source: source.to_string(),
        candidates: marked,
    }
}

/// Run the deterministic read-only audit and write JSON + Markdown reports.
///
/// An omitted `-g/--gpu` audits every enumerated GPU sequentially (one report
/// pair per card); an explicit selector or single-GPU host yields one outcome.
/// Returns `Err` for usage/baseline problems (exit code 2, no report); all
/// completed, aborted (Xid/unhealthy/preflight) runs return `Ok` with the
/// per-GPU reports, artifact paths, statuses and process exit codes.
pub fn run(options: &AuditOptions) -> Result<AuditBatch, AuditError> {
    let executor = SystemExecutor;
    let windows_events: Option<Arc<dyn windows_events::WindowsGpuEventSource>> = if cfg!(windows) {
        Some(Arc::new(windows_events::SystemWindowsGpuEventSource))
    } else {
        None
    };
    let deps = AuditDeps {
        executor: &executor,
        journalctl: process::find_in_path("journalctl"),
        dmesg: process::find_in_path("dmesg"),
        windows_events,
    };
    run_with_deps(options, &deps)
}

fn clean_path(path: &Path) -> PathBuf {
    let expanded = render::expand_tilde(path);
    PathBuf::from(render::clean_path_display(&expanded))
}

fn sanitize_tag(tag: &str) -> String {
    let mut out = String::new();
    let mut in_dash = false;
    for ch in tag.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-') {
            out.push(ch);
            in_dash = false;
        } else if !in_dash {
            out.push('-');
            in_dash = true;
        }
    }
    out.trim_matches('-').to_string()
}

fn finalize_and_write_report(
    report: &mut AuditReport,
    tag: &Option<String>,
    timestamp: &str,
    out_dir: &Path,
    selected_probes: &[&ProbeCatalogEntry],
    baseline: Option<(&Value, &Path)>,
) -> Result<AuditOutcome, AuditError> {
    let mut probes = std::mem::take(&mut report.probes);
    if probes.len() < selected_probes.len() {
        let reason = report
            .abort_reason
            .clone()
            .unwrap_or_else(|| "not executed".to_string());
        for probe in &selected_probes[probes.len()..] {
            probes.push(make_not_run_record(probe, &reason));
        }
    }
    report.probes = probes;
    if report.doctor_interfaces.is_none() {
        for record in &report.probes {
            if record.command == "doctor" {
                if let Some(summary) = &record.doctor_summary {
                    report.doctor_interfaces =
                        Some(DoctorInterfaces::from_summary(record.rc, summary));
                    break;
                }
            }
        }
    }
    let mut verdict_counts = VerdictCounts::default();
    let mut family_map: BTreeMap<String, FamilyCount> = BTreeMap::new();
    let mut families_selected: Vec<String> = Vec::new();
    for record in &report.probes {
        let verdict = if record.verdict.is_empty() {
            "ERROR"
        } else {
            record.verdict.as_str()
        };
        verdict_counts.increment(verdict);
        let family = if record.family.is_empty() {
            "?"
        } else {
            record.family.as_str()
        };
        if !families_selected.iter().any(|item| item == family) {
            families_selected.push(family.to_string());
        }
        let entry = family_map.entry(family.to_string()).or_default();
        entry.total += 1;
        if verdict != "NOT_RUN" {
            entry.executed += 1;
        }
        *entry.verdicts.entry(verdict.to_string()).or_insert(0) += 1;
    }
    let executed = report
        .probes
        .iter()
        .filter(|record| record.verdict != "NOT_RUN")
        .count();
    let (doctor_total, doctor_resolved) = match &report.doctor_interfaces {
        Some(doctor) => (Some(doctor.entry_count), Some(doctor.resolved_count)),
        None => (None, None),
    };
    report.summary = AuditSummary {
        total_probes: report.probes.len(),
        executed,
        not_run: report.probes.len() - executed,
        verdict_counts,
        family_counts: family_map,
        families_selected,
        mutating_not_executed: mutating_catalog().len(),
        doctor_total,
        doctor_resolved,
        xid_events: report.xid_events.len(),
    };
    if let Some((baseline_data, baseline_path)) = baseline {
        let path_display = render::clean_path_display(baseline_path);
        let comparison = render::compare_with_baseline(baseline_data, &path_display, report);
        report.compare = Some(comparison);
    }
    let tag_slug = tag.as_deref().map(sanitize_tag).unwrap_or_default();
    let mut base = format!("nvapi-compat-{}", report.gpu_slug);
    if !tag_slug.is_empty() {
        base.push('-');
        base.push_str(&tag_slug);
    }
    base.push('-');
    base.push_str(timestamp);
    let json_path = out_dir.join(format!("{base}.json"));
    let md_path = out_dir.join(format!("{base}.md"));
    report.json_path = render::clean_path_display(&json_path);
    report.md_path = render::clean_path_display(&md_path);
    let markdown = render::render_markdown(report);
    let mut json_text = serde_json::to_string_pretty(report)
        .map_err(|err| AuditError::Usage(format!("cannot serialize report JSON: {err}")))?;
    json_text.push('\n');
    std::fs::write(&json_path, json_text).map_err(|err| {
        AuditError::Usage(format!(
            "cannot write report JSON {}: {err}",
            json_path.display()
        ))
    })?;
    std::fs::write(&md_path, markdown).map_err(|err| {
        AuditError::Usage(format!(
            "cannot write report Markdown {}: {err}",
            md_path.display()
        ))
    })?;
    Ok(AuditOutcome {
        exit_code: report.exit_code,
        run_status: report.run_status.clone(),
        abort_reason: report.abort_reason.clone(),
        json_path,
        md_path,
        report: report.clone(),
    })
}

struct PreparedAudit {
    cli_path: PathBuf,
    out_dir: PathBuf,
    families: Option<Vec<String>>,
    compare_path: Option<PathBuf>,
    baseline_data: Option<Value>,
    selected_probes: Vec<&'static ProbeCatalogEntry>,
    kernel_guard_enabled: bool,
    auto_disabled_non_linux: bool,
    auto_disable_note: String,
    disabled_backend: &'static str,
    stats: CatalogStats,
}

#[derive(Clone)]
struct AuditClock {
    timestamp: String,
    local: String,
    utc: String,
}

impl AuditClock {
    fn now() -> Self {
        Self {
            timestamp: render::local_timestamp(),
            local: render::local_now_iso(),
            utc: render::utc_now_iso(),
        }
    }
}

fn prepare_audit(
    options: &AuditOptions,
    deps: &AuditDeps<'_>,
) -> Result<PreparedAudit, AuditError> {
    if !options.timeout_s.is_finite() || options.timeout_s <= 0.0 {
        return Err(AuditError::Usage("--timeout must be positive".to_string()));
    }
    let families: Option<Vec<String>> = if options.only_family.is_empty() {
        None
    } else {
        let mut dedup: Vec<String> = Vec::new();
        for family in &options.only_family {
            if !FAMILIES.contains(&family.as_str()) {
                return Err(AuditError::Usage(format!(
                    "invalid family '{}': choices: {}",
                    family,
                    FAMILIES.join(", ")
                )));
            }
            if !dedup.contains(family) {
                dedup.push(family.clone());
            }
        }
        Some(dedup)
    };
    let cli_path = clean_path(&options.cli);
    if !process::is_executable_file(&cli_path) {
        return Err(AuditError::Usage(format!(
            "CLI binary not found or not executable: {}",
            cli_path.display()
        )));
    }
    let out_dir = clean_path(&options.out_dir);
    let compare_path = options.compare.as_deref().map(clean_path);
    let baseline_data: Option<Value> = match &compare_path {
        Some(path) => match render::load_baseline(path) {
            Ok(data) => Some(data),
            Err(message) => return Err(AuditError::Baseline(message)),
        },
        None => None,
    };
    let selected_probes: Vec<&'static ProbeCatalogEntry> = catalog()
        .iter()
        .filter(|probe| {
            families
                .as_ref()
                .is_none_or(|selected| selected.contains(&probe.family))
        })
        .collect();
    if selected_probes.is_empty() {
        return Err(AuditError::Usage(format!(
            "no probes selected for families {:?}",
            families
        )));
    }
    std::fs::create_dir_all(&out_dir).map_err(|err| {
        AuditError::Usage(format!(
            "cannot create output directory {}: {err}",
            out_dir.display()
        ))
    })?;

    // Kernel-log Xid guard (`journalctl -k` / `dmesg`) is Linux-only; Windows
    // uses the Event Log (`nvlddmkm` TDR/FECS events). On other non-Linux
    // hosts without a configured Event Log backend, auto-disable with an
    // explicit note instead of failing preflight and forcing callers to pass
    // --no-xid-check. Injected test backends still exercise the Linux path on
    // any host; explicit --no-xid-check keeps its existing behavior/note.
    let auto_disabled_non_linux = !options.no_xid_check
        && !cfg!(target_os = "linux")
        && deps.windows_events.is_none()
        && deps.journalctl.is_none()
        && deps.dmesg.is_none();
    let kernel_guard_enabled = !options.no_xid_check && !auto_disabled_non_linux;
    let disabled_backend = if auto_disabled_non_linux {
        "disabled (non-linux)"
    } else {
        "disabled"
    };
    let auto_disable_note = format!(
        "auto-disabled on non-linux ({}): kernel-log Xid guard is Linux-only \
         (journalctl/dmesg absent) and no Windows Event Log source is available; \
         CLI output is still scanned for Xid/RESET markers",
        std::env::consts::OS
    );
    Ok(PreparedAudit {
        cli_path,
        out_dir,
        families,
        compare_path,
        baseline_data,
        selected_probes,
        kernel_guard_enabled,
        auto_disabled_non_linux,
        auto_disable_note,
        disabled_backend,
        stats: catalog_stats(),
    })
}

fn build_audit_report(
    options: &AuditOptions,
    prep: &PreparedAudit,
    clock: &AuditClock,
    stripped_env: &[String],
    guard_backend: &str,
    guard_summary: &str,
) -> AuditReport {
    let fallback_slug = selector_slug(options.gpu.as_deref());
    AuditReport {
        schema: SCHEMA_VERSION.to_string(),
        generated_at: clock.local.clone(),
        generated_at_utc: clock.utc.clone(),
        tag: options.tag.clone(),
        run_status: "IN_PROGRESS".to_string(),
        abort_reason: None,
        exit_code: EXIT_OK,
        gpu_slug: fallback_slug.clone(),
        runner: RunnerInfo {
            script: concat!(env!("CARGO_MANIFEST_DIR"), "/src/nvapi_audit.rs").to_string(),
            cli: render::clean_path_display(&prep.cli_path),
            gpu_selector: options.gpu.clone().unwrap_or_default(),
            requested_gpu_selector: options.gpu.clone(),
            gpu_selector_source: None,
            timeout_s: options.timeout_s,
            out_dir: render::clean_path_display(&prep.out_dir),
            only_family: prep.families.clone(),
            xid_check_enabled: prep.kernel_guard_enabled,
            xid_guard_backend: guard_backend.to_string(),
            xid_guard_summary: guard_summary.to_string(),
            env_vars_stripped: stripped_env.to_vec(),
            never_pass_flags: FORBIDDEN_FLAGS
                .iter()
                .map(|flag| (*flag).to_string())
                .collect(),
            skip_identity: options.skip_identity,
            read_only_whitelist_commands: prep.stats.probe_command_count,
            mutating_commands_catalogued: prep.stats.mutating_command_count,
            catalog_notes_basis: CATALOG_NOTES_BASIS.to_string(),
        },
        environment: EnvironmentInfo {
            date: clock.local.clone(),
            date_utc: clock.utc.clone(),
            hostname: render::hostname(),
            uname: render::uname_string(),
            platform: render::platform_string(),
            kernel: render::kernel_release(),
            driver_version: None,
            gpu: EnvironmentGpu::initial(options.gpu.as_deref().unwrap_or(""), &fallback_slug),
            nvidia_smi: None,
            get_info: None,
            doctor: None,
            identity_skipped: options.skip_identity,
            captured_at: None,
            captured_at_utc: None,
            nvrm_version_file: None,
            post_run_health: None,
            gpu_inventory: Vec::new(),
        },
        doctor_interfaces: None,
        summary: AuditSummary::default(),
        probes: Vec::new(),
        mutating_not_executed: mutating_catalog().to_vec(),
        xid_events: Vec::new(),
        compare: None,
        json_path: String::new(),
        md_path: String::new(),
    }
}

fn populate_health_fields(
    report: &mut AuditReport,
    health: &HealthReport,
    selector: &str,
    slug: &str,
) {
    report.environment.nvidia_smi = Some(NvidiaSmiReport {
        health: health.clone(),
        devices: health.devices.clone(),
    });
    // Never fall back to the first device on a multi-GPU host: an unresolved
    // early-abort report must leave identity empty rather than attribute GPU 0
    // to a selector that points at another card.
    let first_device = render::selected_health_device(health, selector);
    report.environment.driver_version = first_device
        .and_then(|device| device.get("driver_version"))
        .cloned();
    report.environment.gpu = EnvironmentGpu {
        selector: selector.to_string(),
        slug: slug.to_string(),
        gpu_id: None,
        name: first_device.and_then(|device| device.get("name")).cloned(),
        codename: None,
        arch: None,
        bios_version: None,
        gpu_type: None,
        system_type: None,
        driver_version: first_device
            .and_then(|device| device.get("driver_version"))
            .cloned(),
        pci_bus_id: first_device
            .and_then(|device| device.get("pci_bus_id"))
            .cloned(),
        uuid: first_device.and_then(|device| device.get("uuid")).cloned(),
    };
}

#[allow(clippy::too_many_arguments)]
fn emit_audit_report(
    options: &AuditOptions,
    prep: &PreparedAudit,
    clock: &AuditClock,
    report: &mut AuditReport,
    guard_backend: &str,
    status: &str,
    reason: Option<String>,
    code: i32,
) -> Result<AuditOutcome, AuditError> {
    report.run_status = status.to_string();
    report.abort_reason = reason;
    report.exit_code = code;
    report.runner.xid_guard_backend = guard_backend.to_string();
    finalize_and_write_report(
        report,
        &options.tag,
        &clock.timestamp,
        &prep.out_dir,
        &prep.selected_probes,
        prep.baseline_data.as_ref().map(|data| {
            (
                data,
                prep.compare_path
                    .as_deref()
                    .unwrap_or_else(|| Path::new("")),
            )
        }),
    )
}

pub(crate) fn run_with_deps(
    options: &AuditOptions,
    deps: &AuditDeps<'_>,
) -> Result<AuditBatch, AuditError> {
    let prep = prepare_audit(options, deps)?;
    let (child_env, stripped_env) = make_child_env();
    let clock = AuditClock::now();

    let initial_backend = if options.no_xid_check {
        "disabled"
    } else if prep.auto_disabled_non_linux {
        prep.disabled_backend
    } else {
        "uninitialised"
    };
    let initial_summary = if options.no_xid_check {
        "disabled (--no-xid-check)".to_string()
    } else if prep.auto_disabled_non_linux {
        prep.auto_disable_note.clone()
    } else {
        "pending".to_string()
    };
    let mut report = build_audit_report(
        options,
        &prep,
        &clock,
        &stripped_env,
        initial_backend,
        &initial_summary,
    );

    let scan_env: ChildEnv = std::env::vars_os().collect();
    let mut guard = XidGuard::with_binaries(
        prep.kernel_guard_enabled,
        deps.journalctl.clone(),
        deps.dmesg.clone(),
        scan_env,
    );
    guard.set_windows_event_source(deps.windows_events.clone());
    // Explicit canonical NVAPI GPU ids (>= 256) can bind the Windows Event
    // Log guard before any preflight process runs, so a TDR/FECS on the
    // selected card still aborts immediately while events from other GPUs are
    // ignored. Index selectors (< 256) and omitted/auto selection cannot be
    // mapped until `nvidia-smi` health + `get-gpu-list` resolve the card; in
    // that case the baseline decision is deferred to the selected-card path.
    let preliminary_windows_target = options
        .gpu
        .as_deref()
        .and_then(windows_events::parse_gpu_selector_id)
        .filter(|gpu_id| *gpu_id >= 256);
    guard.set_target_gpu_id(preliminary_windows_target);
    if !guard.enabled {
        guard.backend = prep.disabled_backend.to_string();
    }

    if guard.enabled {
        match guard.initialize(deps.executor) {
            Ok(()) => {
                report.runner.xid_guard_backend = guard.backend.clone();
                let windows_guard = guard.uses_windows_event_log();
                let windows_baseline_deferred = windows_guard && guard.target_gpu_id().is_none();
                if windows_baseline_deferred {
                    // We cannot tell which GPU the Windows events belong to
                    // yet. Do not abort on another card's event; the selected
                    // card's baseline is refreshed and checked in
                    // `run_selected_card` before any identity/probe runs.
                    guard.baseline_hits.clear();
                    report.runner.xid_guard_summary =
                        format!("{}: baseline deferred until GPU selection", guard.backend);
                } else if !guard.baseline_hits.is_empty() {
                    for line in &guard.baseline_hits {
                        report.xid_events.push(XidEvent {
                            phase: "baseline".to_string(),
                            probe_id: None,
                            source: guard.backend.clone(),
                            line: line.clone(),
                        });
                    }
                    report.runner.xid_guard_summary = if windows_guard {
                        format!(
                            "{}: baseline GPU event hit ({} lines)",
                            guard.backend,
                            guard.baseline_hits.len()
                        )
                    } else {
                        format!(
                            "{}: baseline Xid hit ({} lines)",
                            guard.backend,
                            guard.baseline_hits.len()
                        )
                    };
                    let backend = guard.backend.clone();
                    let reason = if windows_guard {
                        "baseline Windows Event Log contains target-GPU TDR/FECS events; \
                         refusing to probe until investigated"
                    } else {
                        "baseline kernel log contains Xid / PMU has halted / \
                         RESET_REQUIRED; refusing to probe until investigated"
                    };
                    let outcome = emit_audit_report(
                        options,
                        &prep,
                        &clock,
                        &mut report,
                        &backend,
                        "ABORTED_XID",
                        Some(reason.to_string()),
                        EXIT_ABORTED_XID,
                    )?;
                    return Ok(AuditBatch {
                        outcomes: vec![outcome],
                    });
                } else {
                    report.runner.xid_guard_summary = format!("{}: baseline clean", guard.backend);
                }
            }
            Err(err) => {
                guard.backend = "unavailable".to_string();
                report.runner.xid_guard_backend = guard.backend.clone();
                report.runner.xid_guard_summary = format!("unavailable: {err}");
                let backend = guard.backend.clone();
                let outcome = emit_audit_report(
                    options,
                    &prep,
                    &clock,
                    &mut report,
                    &backend,
                    "XID_GUARD_UNAVAILABLE",
                    Some(err),
                    EXIT_PREFLIGHT,
                )?;
                return Ok(AuditBatch {
                    outcomes: vec![outcome],
                });
            }
        }
    } else if options.no_xid_check {
        report.runner.xid_guard_summary =
            "disabled (--no-xid-check; CLI output still scanned for Xid/RESET markers)".to_string();
    } else if prep.auto_disabled_non_linux {
        report.runner.xid_guard_summary = prep.auto_disable_note.clone();
    }

    let preflight_start = render::epoch_seconds_now();
    let mut health = check_gpu_health(deps.executor, &child_env);
    let fallback_slug = selector_slug(options.gpu.as_deref());
    populate_health_fields(
        &mut report,
        &health,
        options.gpu.as_deref().unwrap_or(""),
        &fallback_slug,
    );
    if !health.ok {
        let backend = guard.backend.clone();
        let outcome = emit_audit_report(
            options,
            &prep,
            &clock,
            &mut report,
            &backend,
            "GPU_UNHEALTHY",
            Some(health.reason.clone()),
            EXIT_GPU_UNHEALTHY,
        )?;
        return Ok(AuditBatch {
            outcomes: vec![outcome],
        });
    }

    let probe_timeout = Duration::from_secs_f64(options.timeout_s);
    let selections = match resolve_audit_gpu_selections(
        deps.executor,
        &prep.cli_path,
        options.gpu.as_deref(),
        &health,
        &child_env,
        probe_timeout,
    ) {
        Ok(selections) => selections,
        Err(PreflightFailure::Usage(message)) => return Err(AuditError::Usage(message)),
        Err(PreflightFailure::Abort {
            status,
            reason,
            candidates,
        }) => {
            report.runner.requested_gpu_selector = options.gpu.clone();
            report.environment.gpu_inventory = candidates;
            let backend = guard.backend.clone();
            let outcome = emit_audit_report(
                options,
                &prep,
                &clock,
                &mut report,
                &backend,
                status,
                Some(reason),
                EXIT_PREFLIGHT,
            )?;
            return Ok(AuditBatch {
                outcomes: vec![outcome],
            });
        }
    };
    let guard_initial_backend = report.runner.xid_guard_backend.clone();
    let guard_initial_summary = report.runner.xid_guard_summary.clone();
    let mut first_report = Some(report);

    let mut outcomes = Vec::new();
    for (index, selection) in selections.iter().enumerate() {
        let card_clock = if index == 0 {
            clock.clone()
        } else {
            AuditClock::now()
        };
        // Keep the batch-level preflight timestamp for every card: on Windows
        // the guard filters events by target GPU, so a card-2 TDR/FECS that
        // occurred while card 1 was probing would otherwise fall between
        // card 1's final scan and card 2's per-iteration preflight window.
        let card_preflight_start = preflight_start;
        let mut card_report = if index == 0 {
            first_report
                .take()
                .expect("first selection consumes the preflight report")
        } else {
            let mut fresh = build_audit_report(
                options,
                &prep,
                &card_clock,
                &stripped_env,
                &guard_initial_backend,
                &guard_initial_summary,
            );
            populate_health_fields(
                &mut fresh,
                &health,
                &selection.selector,
                &selector_slug(Some(&selection.selector)),
            );
            fresh
        };
        let outcome = run_selected_card(
            options,
            &prep,
            deps,
            &child_env,
            &mut guard,
            &mut health,
            selection,
            &mut card_report,
            &card_clock,
            card_preflight_start,
        )?;
        let stop = outcome.exit_code != EXIT_OK;
        outcomes.push(outcome);
        if stop {
            break;
        }
    }
    Ok(AuditBatch { outcomes })
}

#[allow(clippy::too_many_arguments)]
fn run_selected_card(
    options: &AuditOptions,
    prep: &PreparedAudit,
    deps: &AuditDeps<'_>,
    child_env: &process::ChildEnv,
    guard: &mut XidGuard,
    health: &mut HealthReport,
    resolved_gpu: &ResolvedGpuSelection,
    report: &mut AuditReport,
    clock: &AuditClock,
    preflight_start: f64,
) -> Result<AuditOutcome, AuditError> {
    let resolved_selector = resolved_gpu.selector.clone();
    let resolved_id = resolved_gpu.gpu_id;
    let resolved_fallback_slug = selector_slug(Some(&resolved_selector));
    report.runner.gpu_selector = resolved_selector.clone();
    report.runner.requested_gpu_selector = resolved_gpu.requested.clone();
    report.runner.gpu_selector_source = Some(resolved_gpu.source.clone());
    report.environment.gpu_inventory = resolved_gpu.candidates.clone();
    report.environment.gpu.selector = resolved_selector.clone();
    report.environment.gpu.slug = resolved_fallback_slug.clone();
    report.gpu_slug = resolved_fallback_slug.clone();
    // Populate identity from the selected health row before any baseline
    // abort path so an early abort carries the selected card's name/uuid/pci.
    populate_health_fields(report, health, &resolved_selector, &resolved_fallback_slug);

    if guard.enabled && guard.uses_windows_event_log() {
        // `resolved_id` is the canonical GPU id from preflight selection;
        // guard binding must use it directly. Deriving the id again from the
        // selector/PCI table could pick a different card on a single-GPU host
        // or a mismatched row and silently guard the wrong GPU.
        let target_gpu_id = Some(resolved_id);
        if guard.target_gpu_id() != target_gpu_id {
            guard.set_target_gpu_id(target_gpu_id);
            match guard.refresh_windows_baseline() {
                Ok(hits) if !hits.is_empty() => {
                    for line in &hits {
                        report.xid_events.push(XidEvent {
                            phase: "baseline".to_string(),
                            probe_id: None,
                            source: guard.backend.clone(),
                            line: line.clone(),
                        });
                    }
                    report.runner.xid_guard_summary = format!(
                        "{}: baseline GPU event hit ({} lines)",
                        guard.backend,
                        hits.len()
                    );
                    let backend = guard.backend.clone();
                    return emit_audit_report(
                        options,
                        prep,
                        clock,
                        report,
                        &backend,
                        "ABORTED_XID",
                        Some(
                            "baseline Windows Event Log contains target-GPU TDR/FECS \
                             events; refusing to probe until investigated"
                                .to_string(),
                        ),
                        EXIT_ABORTED_XID,
                    );
                }
                Ok(_) => {
                    report.runner.xid_guard_summary = format!("{}: baseline clean", guard.backend);
                }
                Err(err) => {
                    report.runner.xid_guard_summary =
                        format!("{}: baseline rescan failed: {}", guard.backend, err);
                    let backend = guard.backend.clone();
                    return emit_audit_report(
                        options,
                        prep,
                        clock,
                        report,
                        &backend,
                        "XID_GUARD_FAILED",
                        Some(err),
                        EXIT_PREFLIGHT,
                    );
                }
            }
        }
    }

    let identity = render::capture_identity(
        deps.executor,
        &prep.cli_path,
        &resolved_selector,
        child_env,
        health,
        options.skip_identity,
    );
    let info_output = identity
        .get_info
        .as_ref()
        .and_then(Value::as_object)
        .and_then(|map| map.get("output"));
    let slug = if options.skip_identity {
        resolved_fallback_slug.clone()
    } else {
        render::slugify_gpu(info_output, &resolved_selector)
    };
    report.gpu_slug = slug.clone();
    let gpu_summary = render::build_gpu_summary(&identity, health, &resolved_selector, &slug);
    let first_driver = health
        .devices
        .first()
        .and_then(|device| device.get("driver_version"))
        .cloned();
    report.environment.captured_at = Some(identity.captured_at.clone());
    report.environment.captured_at_utc = Some(identity.captured_at_utc.clone());
    report.environment.hostname = identity.hostname.clone();
    report.environment.uname = identity.uname.clone();
    report.environment.platform = identity.platform.clone();
    report.environment.kernel = identity.kernel.clone();
    report.environment.driver_version = identity.driver_version.clone().or(first_driver);
    report.environment.nvrm_version_file = identity.nvrm_version_file.clone();
    report.environment.gpu = gpu_summary;
    report.environment.get_info = identity.get_info.clone();
    report.environment.doctor = identity.doctor.clone();
    report.environment.identity_skipped = options.skip_identity;
    report.doctor_interfaces = identity.doctor_interfaces.clone();
    let doctor_interfaces = identity.doctor_interfaces;

    if guard.enabled {
        match guard.scan_since(Some(preflight_start - 1.0), deps.executor) {
            Err(err) => {
                report.xid_events.push(XidEvent {
                    phase: "preflight".to_string(),
                    probe_id: None,
                    source: guard.backend.clone(),
                    line: err.clone(),
                });
                report.runner.xid_guard_summary =
                    format!("{}: preflight scan failed: {}", guard.backend, err);
                let backend = guard.backend.clone();
                return emit_audit_report(
                    options,
                    prep,
                    clock,
                    report,
                    &backend,
                    "XID_GUARD_FAILED",
                    Some(err),
                    EXIT_PREFLIGHT,
                );
            }
            Ok(hits) if !hits.is_empty() => {
                for line in &hits {
                    report.xid_events.push(XidEvent {
                        phase: "preflight".to_string(),
                        probe_id: None,
                        source: guard.backend.clone(),
                        line: line.clone(),
                    });
                }
                let windows_guard = guard.uses_windows_event_log();
                report.runner.xid_guard_summary = if windows_guard {
                    format!(
                        "{}: preflight GPU event hit ({} lines)",
                        guard.backend,
                        hits.len()
                    )
                } else {
                    format!(
                        "{}: preflight Xid hit ({} lines)",
                        guard.backend,
                        hits.len()
                    )
                };
                let backend = guard.backend.clone();
                let reason = if windows_guard {
                    "Windows Event Log TDR/FECS event detected during identity/preflight"
                } else {
                    "Xid / PMU has halted / RESET_REQUIRED detected during \
                     identity/preflight"
                };
                return emit_audit_report(
                    options,
                    prep,
                    clock,
                    report,
                    &backend,
                    "ABORTED_XID",
                    Some(reason.to_string()),
                    EXIT_ABORTED_XID,
                );
            }
            Ok(_) => {}
        }
    }

    let need_fixtures = prep
        .selected_probes
        .iter()
        .any(|probe| probe.args.iter().any(|arg| arg.starts_with("{fixture_")));
    let mut fixtures: HashMap<String, String> = HashMap::new();
    let _fixture_guard: Option<TempDirGuard> = if need_fixtures {
        let dir = render::new_temp_dir().map_err(AuditError::Usage)?;
        match render::make_diff_fixtures(&dir) {
            Ok(map) => {
                fixtures = map;
                Some(TempDirGuard(dir))
            }
            Err(err) => {
                let _ = std::fs::remove_dir_all(&dir);
                return Err(AuditError::Usage(err));
            }
        }
    } else {
        None
    };

    let mut results: Vec<ProbeRecord> = Vec::new();
    let mut display_enumeration = render::DisplayEnumeration::Unavailable;
    let mut aborted = false;
    let mut abort_status: Option<String> = None;
    let mut abort_reason: Option<String> = None;
    let mut abort_code = EXIT_OK;
    let timeout = Duration::from_secs_f64(options.timeout_s);
    for probe in &prep.selected_probes {
        if aborted {
            results.push(make_not_run_record(
                probe,
                abort_reason
                    .as_deref()
                    .unwrap_or("not executed after abort"),
            ));
            continue;
        }
        let resolved_args = if probe.command == "get-edid" {
            render::resolve_probe_args_with_display_id(
                probe,
                &fixtures,
                display_enumeration.connected_id(),
            )
        } else {
            render::resolve_probe_args(probe, &fixtures)
        };
        if probe.command == "get-edid"
            && matches!(
                display_enumeration,
                render::DisplayEnumeration::NoNvidiaDisplay
            )
        {
            // A successful display enumeration with no NVIDIA-connected
            // display makes the historical 0x00010001 fallback meaningless
            // (it produces NVAPI_INVALID_ARGUMENT). Record an explained
            // capability skip without spawning a doomed probe.
            let mut record = make_capability_skip_record(
                probe,
                &[],
                "no-nvidia-display",
                "get-display-list succeeded but reported no NVIDIA-connected display; \
                 skipped get-edid probe instead of probing the 0x00010001 fallback",
            );
            record.xid_check = XidCheck {
                checked: guard.enabled,
                backend: Some(if guard.enabled {
                    guard.backend.clone()
                } else {
                    prep.disabled_backend.to_string()
                }),
                hits: Vec::new(),
                error: None,
            };
            results.push(record);
            continue;
        }
        if let Err(err) = assert_probe_allowed(probe, &resolved_args) {
            let backend = guard.backend.clone();
            return emit_audit_report(
                options,
                prep,
                clock,
                report,
                &backend,
                "SAFETY_REFUSAL",
                Some(err.0),
                EXIT_USAGE,
            );
        }
        let cli_text = prep.cli_path.to_string_lossy().into_owned();
        let argv = match build_argv(&cli_text, &resolved_selector, probe, &resolved_args) {
            Ok(argv) => argv,
            Err(err) => {
                let backend = guard.backend.clone();
                return emit_audit_report(
                    options,
                    prep,
                    clock,
                    report,
                    &backend,
                    "SAFETY_REFUSAL",
                    Some(err.0),
                    EXIT_USAGE,
                );
            }
        };
        let probe_start = render::epoch_seconds_now();
        let rr = deps.executor.run(&argv, timeout, child_env);
        if probe.command == "get-display-list" {
            // Feed the real connected display ID to the later `get-edid` probe
            // on platforms where enumeration works (Windows). A successful
            // empty/all-disconnected list suppresses the doomed EDID fallback;
            // unsupported/error responses leave it at the Linux fallback.
            display_enumeration = render::classify_display_list(&rr.stdout);
        }
        let mut record = evaluate_probe(
            probe,
            &rr,
            &argv,
            &resolved_args,
            options.timeout_s,
            doctor_interfaces.as_ref(),
        );
        let out_hits = extract_cli_xid_lines(&rr.stdout, &rr.stderr);
        let mut journal_hits: Vec<String> = Vec::new();
        let mut guard_error: Option<String> = None;
        if guard.enabled {
            match guard.scan_since(Some(probe_start - 1.0), deps.executor) {
                Ok(hits) => journal_hits = hits,
                Err(err) => guard_error = Some(err),
            }
        }
        let mut combined_hits: Vec<String> = journal_hits.clone();
        for line in out_hits.iter().take(process::XID_LINE_LIMIT) {
            combined_hits.push(format!("cli_output: {line}"));
        }
        record.xid_check = XidCheck {
            checked: guard.enabled,
            backend: Some(if guard.enabled {
                guard.backend.clone()
            } else {
                prep.disabled_backend.to_string()
            }),
            hits: combined_hits.clone(),
            error: None,
        };
        if let Some(err) = &guard_error {
            record.xid_check.error = Some(err.clone());
            aborted = true;
            abort_status = Some("XID_GUARD_FAILED".to_string());
            abort_reason = Some(if guard.uses_windows_event_log() {
                format!(
                    "Windows Event Log scan failed after probe {}: {}",
                    probe.id, err
                )
            } else {
                format!("kernel log scan failed after probe {}: {}", probe.id, err)
            });
            abort_code = EXIT_PREFLIGHT;
            report.runner.xid_guard_summary = format!(
                "{}: probe scan failed after {}: {}",
                guard.backend, probe.id, err
            );
        }
        if !combined_hits.is_empty() {
            for line in &journal_hits {
                report.xid_events.push(XidEvent {
                    phase: "probe".to_string(),
                    probe_id: Some(probe.id.clone()),
                    source: guard.backend.clone(),
                    line: line.clone(),
                });
            }
            for line in out_hits.iter().take(process::XID_LINE_LIMIT) {
                report.xid_events.push(XidEvent {
                    phase: "probe".to_string(),
                    probe_id: Some(probe.id.clone()),
                    source: "cli_output".to_string(),
                    line: line.clone(),
                });
            }
            let mut hit_sources: Vec<String> = Vec::new();
            if !journal_hits.is_empty() {
                hit_sources.push(format!("{} {}", guard.backend, journal_hits.len()));
            }
            if !out_hits.is_empty() {
                hit_sources.push(format!(
                    "cli_output {}",
                    out_hits.len().min(process::XID_LINE_LIMIT)
                ));
            }
            let source_text = if hit_sources.is_empty() {
                guard.backend.clone()
            } else {
                hit_sources.join(", ")
            };
            let windows_guard = guard.uses_windows_event_log();
            report.runner.xid_guard_summary = if windows_guard {
                format!(
                    "{}: GPU event hit after probe {} ({} lines)",
                    source_text,
                    probe.id,
                    combined_hits.len()
                )
            } else {
                format!(
                    "{}: Xid hit after probe {} ({} lines)",
                    source_text,
                    probe.id,
                    combined_hits.len()
                )
            };
            record.verdict = "ABORTED_XID".to_string();
            record.verdict_reason = if windows_guard {
                format!(
                    "Windows GPU event (TDR/FECS) detected after probe: {}",
                    truncate_text(&combined_hits[0], 140)
                )
            } else {
                format!(
                    "Xid / PMU has halted / RESET_REQUIRED detected after probe: {}",
                    truncate_text(&combined_hits[0], 140)
                )
            };
            aborted = true;
            abort_status = Some("ABORTED_XID".to_string());
            abort_reason = Some(if windows_guard {
                format!(
                    "Windows GPU event (TDR/FECS) detected after probe {}",
                    probe.id
                )
            } else {
                format!(
                    "Xid / PMU has halted / RESET_REQUIRED detected after probe {}",
                    probe.id
                )
            });
            abort_code = EXIT_ABORTED_XID;
        }
        results.push(record);
    }
    report.probes = results;
    if let Some(status) = abort_status {
        let backend = guard.backend.clone();
        return emit_audit_report(
            options,
            prep,
            clock,
            report,
            &backend,
            &status,
            abort_reason,
            abort_code,
        );
    }

    if guard.enabled {
        match guard.scan_since(None, deps.executor) {
            Err(err) => {
                report.runner.xid_guard_summary =
                    format!("{}: final scan failed: {}", guard.backend, err);
                let backend = guard.backend.clone();
                let reason = if guard.uses_windows_event_log() {
                    format!("final Windows Event Log scan failed: {err}")
                } else {
                    format!("final kernel log scan failed: {err}")
                };
                return emit_audit_report(
                    options,
                    prep,
                    clock,
                    report,
                    &backend,
                    "XID_GUARD_FAILED",
                    Some(reason),
                    EXIT_PREFLIGHT,
                );
            }
            Ok(hits) if !hits.is_empty() => {
                for line in &hits {
                    report.xid_events.push(XidEvent {
                        phase: "final".to_string(),
                        probe_id: None,
                        source: guard.backend.clone(),
                        line: line.clone(),
                    });
                }
                let windows_guard = guard.uses_windows_event_log();
                report.runner.xid_guard_summary = if windows_guard {
                    format!(
                        "{}: final GPU event hit ({} lines)",
                        guard.backend,
                        hits.len()
                    )
                } else {
                    format!("{}: final Xid hit ({} lines)", guard.backend, hits.len())
                };
                let backend = guard.backend.clone();
                let reason = if windows_guard {
                    "Windows Event Log TDR/FECS event detected in final scan"
                } else {
                    "Xid / PMU has halted / RESET_REQUIRED detected in final \
                     kernel log scan"
                };
                return emit_audit_report(
                    options,
                    prep,
                    clock,
                    report,
                    &backend,
                    "ABORTED_XID",
                    Some(reason.to_string()),
                    EXIT_ABORTED_XID,
                );
            }
            Ok(_) => {}
        }
    }

    let post_health = check_gpu_health(deps.executor, child_env);
    let post_reason = post_health.reason.clone();
    report.environment.post_run_health = Some(post_health.clone());
    if !post_health.ok {
        let backend = guard.backend.clone();
        return emit_audit_report(
            options,
            prep,
            clock,
            report,
            &backend,
            "GPU_UNHEALTHY_AFTER",
            Some(post_reason),
            EXIT_GPU_UNHEALTHY,
        );
    }
    *health = post_health;
    let backend = guard.backend.clone();
    emit_audit_report(
        options,
        prep,
        clock,
        report,
        &backend,
        "COMPLETED",
        None,
        EXIT_OK,
    )
}
