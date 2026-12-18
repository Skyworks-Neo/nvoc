//! Identity capture, baseline comparison and report rendering for the native
//! NVAPI compatibility audit.

use super::heuristics::{
    DoctorInterfaces, ProbeRecord, analyze_envelope, notes_for_md, summarize_doctor,
};
use super::process::{HealthReport, ProcessExecutor};
use super::util::{
    get_opt, python_display_opt_value, python_display_value, python_float_str,
    python_repr_opt_value, python_truthy, truncate_chars,
};
use super::{EnvironmentGpu, FAMILIES, ProbeCatalogEntry, VERDICTS, catalog, mutating_catalog};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use time::OffsetDateTime;
use time::macros::format_description;

// ---------------------------------------------------------------------------
// Baseline comparison
// ---------------------------------------------------------------------------

/// Baseline metadata captured in a diff report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompareBaseline {
    pub path: String,
    pub schema: Option<Value>,
    pub generated_at: Option<Value>,
    pub tag: Option<Value>,
    pub run_status: Option<Value>,
    pub gpu_slug: Option<Value>,
    pub gpu_name: Option<Value>,
    pub codename: Option<Value>,
    pub driver_version: Option<Value>,
}

/// Current-run metadata captured in a diff report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompareCurrent {
    pub gpu_slug: Option<Value>,
    pub generated_at: Option<Value>,
    pub driver_version: Option<Value>,
    pub run_status: Option<Value>,
}

/// Diff counters for `--compare`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompareSummary {
    pub baseline_probe_count: usize,
    pub current_probe_count: usize,
    pub compared: usize,
    pub identical: usize,
    pub changed: usize,
    pub new_probes: usize,
    pub missing_probes: usize,
}

/// One verdict/status change against the baseline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompareChange {
    pub id: String,
    pub command: Option<Value>,
    pub baseline_verdict: Option<Value>,
    pub current_verdict: Option<Value>,
    pub baseline_status: Option<Value>,
    pub current_status: Option<Value>,
    pub change: String,
    pub baseline_reason: Option<Value>,
    pub current_reason: Option<Value>,
}

/// Probe reference for new/missing baseline entries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompareProbeRef {
    pub id: String,
    pub command: Option<Value>,
    pub verdict: Option<Value>,
    pub status: Option<Value>,
}

/// Full `--compare` report block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompareReport {
    pub baseline: CompareBaseline,
    pub current: CompareCurrent,
    pub summary: CompareSummary,
    pub changes: Vec<CompareChange>,
    pub new_probes: Vec<CompareProbeRef>,
    pub missing_probes: Vec<CompareProbeRef>,
}

/// Expand a leading `~` (Python `Path.expanduser` subset).
pub(crate) fn expand_tilde(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if text == "~" {
        if let Some(home) = home_dir() {
            return home;
        }
    } else if let Some(rest) = text.strip_prefix("~/") {
        if let Some(home) = home_dir() {
            return home.join(rest);
        }
    }
    path.to_path_buf()
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// Normalize `./`-prefixed path display to match Python `pathlib.Path` output.
pub(crate) fn clean_path_display(path: &Path) -> String {
    let text = path.to_string_lossy();
    let mut display = text.as_ref();
    while let Some(rest) = display.strip_prefix("./") {
        display = rest;
    }
    if display.is_empty() {
        ".".to_string()
    } else {
        display.to_string()
    }
}

/// Load and validate a baseline report (`probes[]` required).
pub fn load_baseline(path: &Path) -> Result<Value, String> {
    let expanded = expand_tilde(path);
    if !expanded.is_file() {
        return Err(format!("baseline file not found: {}", expanded.display()));
    }
    let text = std::fs::read_to_string(&expanded)
        .map_err(|err| format!("cannot read baseline JSON {}: {}", expanded.display(), err))?;
    let data: Value = serde_json::from_str(&text)
        .map_err(|err| format!("cannot read baseline JSON {}: {}", expanded.display(), err))?;
    if !data.is_object() || !matches!(data.get("probes"), Some(Value::Array(_))) {
        return Err(format!(
            "baseline JSON {} is not an nvapi-compat report (missing probes[])",
            expanded.display()
        ));
    }
    Ok(data)
}

fn as_object(value: Option<&Value>) -> Option<&Map<String, Value>> {
    value.and_then(Value::as_object)
}

fn get_norm(value: Option<&Value>, key: &str) -> Option<Value> {
    as_object(value).and_then(|map| get_opt(map, key))
}

fn probe_key_value(record: &Value) -> String {
    if let Some(id) = record.get("id").and_then(Value::as_str) {
        if !id.is_empty() {
            return id.to_string();
        }
    }
    let command = match record.get("command") {
        Some(value) => python_display_value(value),
        None => "?".to_string(),
    };
    let args = record
        .get("args")
        .and_then(Value::as_array)
        .map(|args| {
            args.iter()
                .map(python_display_value)
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default();
    format!("{command}:{args}")
}

fn upsert_ordered<T>(map: &mut Vec<(String, T)>, key: String, value: T) {
    if let Some(existing) = map
        .iter_mut()
        .find(|(existing_key, _)| *existing_key == key)
    {
        existing.1 = value;
    } else {
        map.push((key, value));
    }
}

/// Diff current probe verdicts/statuses against a loaded baseline report.
pub fn compare_with_baseline(
    baseline: &Value,
    baseline_path: &str,
    current_report: &super::AuditReport,
) -> CompareReport {
    let baseline_env = baseline.get("environment");
    let baseline_gpu = as_object(baseline_env).and_then(|map| map.get("gpu"));
    let env_driver = get_norm(baseline_env, "driver_version");
    let driver_version = if env_driver.as_ref().is_some_and(python_truthy) {
        env_driver
    } else {
        get_norm(baseline_gpu, "driver_version")
    };
    let baseline_meta = CompareBaseline {
        path: baseline_path.to_string(),
        schema: get_norm(Some(baseline), "schema"),
        generated_at: get_norm(Some(baseline), "generated_at"),
        tag: get_norm(Some(baseline), "tag"),
        run_status: get_norm(Some(baseline), "run_status"),
        gpu_slug: get_norm(Some(baseline), "gpu_slug"),
        gpu_name: get_norm(baseline_gpu, "name"),
        codename: get_norm(baseline_gpu, "codename"),
        driver_version,
    };
    let mut baseline_map: Vec<(String, &Value)> = Vec::new();
    if let Some(probes) = baseline.get("probes").and_then(Value::as_array) {
        for record in probes {
            if !record.is_object() {
                continue;
            }
            let key = probe_key_value(record);
            upsert_ordered(&mut baseline_map, key, record);
        }
    }
    let mut current_map: Vec<(String, &ProbeRecord)> = Vec::new();
    for record in &current_report.probes {
        let key = if !record.id.is_empty() {
            record.id.clone()
        } else {
            format!("{}:{}", record.command, record.args.join(" "))
        };
        upsert_ordered(&mut current_map, key, record);
    }

    let mut changes: Vec<CompareChange> = Vec::new();
    let mut identical = 0usize;
    for (key, current) in &current_map {
        let Some(previous) = baseline_map
            .iter()
            .find(|(existing_key, _)| existing_key == key)
            .map(|(_, record)| *record)
        else {
            continue;
        };
        let prev_verdict = get_norm(Some(previous), "verdict");
        let curr_verdict = Some(Value::String(current.verdict.clone()));
        let prev_status = get_norm(Some(previous), "status");
        let curr_status = Some(Value::String(current.status.clone()));
        if prev_verdict == curr_verdict && prev_status == curr_status {
            identical += 1;
            continue;
        }
        let mut parts: Vec<String> = Vec::new();
        if prev_verdict != curr_verdict {
            parts.push(format!(
                "verdict {} -> {}",
                python_display_opt_value(prev_verdict.as_ref()),
                python_display_opt_value(curr_verdict.as_ref())
            ));
        }
        if prev_status != curr_status {
            parts.push(format!(
                "status {} -> {}",
                python_repr_opt_value(prev_status.as_ref()),
                python_repr_opt_value(curr_status.as_ref())
            ));
        }
        changes.push(CompareChange {
            id: key.clone(),
            command: Some(Value::String(current.command.clone())),
            baseline_verdict: prev_verdict,
            current_verdict: curr_verdict,
            baseline_status: prev_status,
            current_status: curr_status,
            change: parts.join("; "),
            baseline_reason: get_norm(Some(previous), "verdict_reason"),
            current_reason: Some(Value::String(current.verdict_reason.clone())),
        });
    }
    let new_probes: Vec<CompareProbeRef> = current_map
        .iter()
        .filter(|(key, _)| !baseline_map.iter().any(|(base_key, _)| base_key == key))
        .map(|(key, record)| CompareProbeRef {
            id: key.clone(),
            command: Some(Value::String(record.command.clone())),
            verdict: Some(Value::String(record.verdict.clone())),
            status: Some(Value::String(record.status.clone())),
        })
        .collect();
    let missing_probes: Vec<CompareProbeRef> = baseline_map
        .iter()
        .filter(|(key, _)| !current_map.iter().any(|(cur_key, _)| cur_key == key))
        .map(|(key, record)| CompareProbeRef {
            id: key.clone(),
            command: get_norm(Some(record), "command"),
            verdict: get_norm(Some(record), "verdict"),
            status: get_norm(Some(record), "status"),
        })
        .collect();
    let compared = current_map.len() - new_probes.len();
    let summary = CompareSummary {
        baseline_probe_count: baseline_map.len(),
        current_probe_count: current_map.len(),
        compared,
        identical,
        changed: changes.len(),
        new_probes: new_probes.len(),
        missing_probes: missing_probes.len(),
    };
    CompareReport {
        baseline: baseline_meta,
        current: CompareCurrent {
            gpu_slug: Some(Value::String(current_report.gpu_slug.clone())),
            generated_at: Some(Value::String(current_report.generated_at.clone())),
            driver_version: current_report
                .environment
                .driver_version
                .as_ref()
                .map(|value| Value::String(value.clone())),
            run_status: Some(Value::String(current_report.run_status.clone())),
        },
        summary,
        changes,
        new_probes,
        missing_probes,
    }
}

// ---------------------------------------------------------------------------
// Time, host identity, fixtures and slug helpers
// ---------------------------------------------------------------------------

pub(crate) fn local_now_iso() -> String {
    format_offset_iso(OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc()))
}

pub(crate) fn utc_now_iso() -> String {
    format_offset_iso(OffsetDateTime::now_utc())
}

fn format_offset_iso(dt: OffsetDateTime) -> String {
    let format = format_description!(
        "[year]-[month]-[day]T[hour]:[minute]:[second][offset_hour sign:mandatory]:[offset_minute]"
    );
    dt.format(&format)
        .unwrap_or_else(|_| dt.to_string().replace('Z', "+00:00"))
}

pub(crate) fn local_timestamp() -> String {
    let dt = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
    let format = format_description!("[year][month][day]-[hour][minute][second]");
    dt.format(&format)
        .unwrap_or_else(|_| "00000000-000000".to_string())
}

pub(crate) fn epoch_seconds_now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs_f64())
        .unwrap_or(0.0)
}

#[cfg(target_os = "linux")]
fn uname_parts() -> (String, String, String, String) {
    use std::ffi::CStr;
    // SAFETY: `uname` fills a `utsname`; all fields are NUL-terminated arrays.
    unsafe {
        let mut uts: libc::utsname = std::mem::zeroed();
        if libc::uname(&mut uts) == 0 {
            let field = |arr: &[libc::c_char]| -> String {
                CStr::from_ptr(arr.as_ptr()).to_string_lossy().into_owned()
            };
            return (
                field(&uts.sysname),
                field(&uts.release),
                field(&uts.version),
                field(&uts.machine),
            );
        }
    }
    fallback_uname_parts()
}

#[cfg(not(target_os = "linux"))]
fn uname_parts() -> (String, String, String, String) {
    fallback_uname_parts()
}

fn fallback_uname_parts() -> (String, String, String, String) {
    let system = match std::env::consts::OS {
        "linux" => "Linux",
        "windows" => "Windows",
        "macos" => "Darwin",
        other => other,
    };
    (
        system.to_string(),
        "unknown".to_string(),
        String::new(),
        std::env::consts::ARCH.to_string(),
    )
}

pub(crate) fn uname_string() -> String {
    let (system, release, version, machine) = uname_parts();
    format!("{system} {release} {version} {machine}")
}

pub(crate) fn platform_string() -> String {
    let (system, release, _, machine) = uname_parts();
    format!("{system}-{release}-{machine}")
}

pub(crate) fn kernel_release() -> String {
    uname_parts().1
}

pub(crate) fn hostname() -> String {
    #[cfg(target_os = "linux")]
    if let Ok(text) = std::fs::read_to_string("/proc/sys/kernel/hostname") {
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .unwrap_or_else(|_| "unknown".to_string())
}

/// Derive the report GPU slug from `get-info` name/codename + selector.
pub fn slugify_gpu(get_info_output: Option<&Value>, gpu_selector: &str) -> String {
    fn sanitize(raw: &str) -> String {
        let mut out = String::new();
        let mut in_dash = false;
        for ch in raw.to_lowercase().chars() {
            if ch.is_ascii_alphanumeric() {
                out.push(ch);
                in_dash = false;
            } else if !in_dash {
                out.push('-');
                in_dash = true;
            }
        }
        out.trim_matches('-').to_string()
    }
    let mut parts: Vec<String> = Vec::new();
    if let Some(map) = get_info_output.and_then(Value::as_object) {
        for key in ["name", "codename"] {
            if let Some(Value::String(raw)) = map.get(key) {
                if !raw.trim().is_empty() {
                    let token = sanitize(raw);
                    if !token.is_empty() && !parts.contains(&token) {
                        parts.push(token);
                    }
                }
            }
        }
    }
    let filtered: String = gpu_selector
        .to_lowercase()
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .collect();
    let gpu_token = if filtered.is_empty() {
        "gpu".to_string()
    } else {
        filtered
    };
    if parts.is_empty() {
        return format!("gpu-{gpu_token}");
    }
    if !parts.contains(&gpu_token) {
        parts.push(gpu_token);
    }
    parts.join("-")
}

pub(crate) fn new_temp_dir() -> Result<PathBuf, String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!(
        "nvapi-compat-fixtures-{}-{nanos}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir)
        .map_err(|err| format!("cannot create fixture directory {}: {err}", dir.display()))?;
    Ok(dir)
}

/// Write the two 64-byte VBIOS fixtures differing at offsets 20 and 40.
pub(crate) fn make_diff_fixtures(temp_dir: &Path) -> Result<HashMap<String, String>, String> {
    let left: Vec<u8> = (0..64usize).map(|idx| (idx % 251) as u8).collect();
    let mut right = left.clone();
    right[20] = 0xAA;
    right[40] = 0xBB;
    let left_path = temp_dir.join("fixture-a.bin");
    let right_path = temp_dir.join("fixture-b.bin");
    std::fs::write(&left_path, &left)
        .map_err(|err| format!("cannot write fixture {}: {err}", left_path.display()))?;
    std::fs::write(&right_path, &right)
        .map_err(|err| format!("cannot write fixture {}: {err}", right_path.display()))?;
    let mut fixtures = HashMap::new();
    fixtures.insert(
        "{fixture_a}".to_string(),
        left_path.to_string_lossy().into_owned(),
    );
    fixtures.insert(
        "{fixture_b}".to_string(),
        right_path.to_string_lossy().into_owned(),
    );
    Ok(fixtures)
}

/// Fallback display ID for `get-edid` when no display enumeration is
/// available (preserves the historical Linux/audit behavior).
pub const DEFAULT_EDID_DISPLAY_ID: &str = "0x00010001";

/// Substitute `{fixture_*}` catalog placeholders with generated paths.
pub fn resolve_probe_args(
    probe: &ProbeCatalogEntry,
    fixtures: &HashMap<String, String>,
) -> Vec<String> {
    resolve_probe_args_with_display_id(probe, fixtures, None)
}

/// Like [`resolve_probe_args`], additionally substituting `{display_id}` (and
/// legacy hardcoded `0x00010001` EDID args) with the display ID discovered from
/// `get-display-list` when available, falling back to
/// [`DEFAULT_EDID_DISPLAY_ID`] to preserve Linux behavior.
pub fn resolve_probe_args_with_display_id(
    probe: &ProbeCatalogEntry,
    fixtures: &HashMap<String, String>,
    display_id: Option<&str>,
) -> Vec<String> {
    probe
        .args
        .iter()
        .map(|arg| {
            if arg == "{display_id}"
                || (probe.command == "get-edid"
                    && display_id.is_some()
                    && arg.eq_ignore_ascii_case(DEFAULT_EDID_DISPLAY_ID))
            {
                return display_id
                    .filter(|id| !id.trim().is_empty())
                    .unwrap_or(DEFAULT_EDID_DISPLAY_ID)
                    .to_string();
            }
            fixtures.get(arg).cloned().unwrap_or_else(|| arg.clone())
        })
        .collect()
}

fn display_id_from_value(value: &Value) -> Option<u32> {
    match value {
        Value::Number(number) => number.as_u64().and_then(|v| u32::try_from(v).ok()),
        Value::String(text) => {
            let trimmed = text.trim();
            let trimmed = trimmed
                .strip_prefix("0x")
                .or_else(|| trimmed.strip_prefix("0X"))
                .unwrap_or(trimmed);
            u32::from_str_radix(trimmed, 16).ok()
        }
        _ => None,
    }
}

fn display_entry_id(entry: &Value) -> Option<u32> {
    let map = entry.as_object()?;
    map.get("display_id")
        .and_then(display_id_from_value)
        .or_else(|| map.get("display_id_u32").and_then(display_id_from_value))
}

const DISPLAY_CONNECTION_FLAGS: [&str; 4] =
    ["connected", "physically_connected", "active", "os_visible"];

fn display_entry_connected(entry: &Value) -> bool {
    let Some(map) = entry.as_object() else {
        return false;
    };
    DISPLAY_CONNECTION_FLAGS
        .iter()
        .any(|flag| map.get(*flag).and_then(Value::as_bool) == Some(true))
}

/// True when an entry explicitly carries any connection flag key (true or
/// false). An all-false flagged entry is known-disconnected and must not be
/// selected as a fallback when no connected display exists.
fn display_entry_has_connection_flags(entry: &Value) -> bool {
    let Some(map) = entry.as_object() else {
        return false;
    };
    DISPLAY_CONNECTION_FLAGS
        .iter()
        .any(|flag| map.contains_key(*flag))
}

/// Outcome of parsing `get-display-list` for the later `get-edid` probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisplayEnumeration {
    /// A usable connected/active display ID was found.
    Connected(String),
    /// The display enumeration succeeded but reported no NVIDIA-connected
    /// display (empty list, or entries explicitly flagged disconnected).
    /// Probing the historical `0x00010001` fallback would only produce a
    /// misleading NVAPI_INVALID_ARGUMENT, so `get-edid` is reported as an
    /// explained capability skip instead.
    NoNvidiaDisplay,
    /// The enumeration probe was unavailable, unsupported, failed, or returned
    /// a shape we could not interpret. Preserve the historical Linux fallback
    /// to `DEFAULT_EDID_DISPLAY_ID`.
    Unavailable,
}

impl DisplayEnumeration {
    pub fn connected_id(&self) -> Option<&str> {
        match self {
            Self::Connected(id) => Some(id),
            Self::NoNvidiaDisplay | Self::Unavailable => None,
        }
    }
}

/// Classify `get-display-list` output for `get-edid` argument resolution.
/// Prefers a connected/active entry; entries without connection flags retain
/// the historical first-ID fallback. An empty successfully-parsed list or an
/// explicitly all-disconnected list yields [`DisplayEnumeration::NoNvidiaDisplay`];
/// unsupported/error/malformed responses yield
/// [`DisplayEnumeration::Unavailable`].
pub fn classify_display_list(stdout: &str) -> DisplayEnumeration {
    let Ok(parsed) = serde_json::from_str::<Value>(stdout.trim()) else {
        return DisplayEnumeration::Unavailable;
    };
    let env = analyze_envelope(&parsed);
    if env.ok == Some(false) || env.error_text.is_some() {
        return DisplayEnumeration::Unavailable;
    }
    let output = &env.output;
    let entries: Vec<&Value> = match output {
        Value::Array(items) => {
            if items.is_empty() {
                return DisplayEnumeration::NoNvidiaDisplay;
            }
            items.iter().collect()
        }
        Value::Object(map) => {
            if let Some(Value::Array(items)) = map
                .get("displays")
                .or_else(|| map.get("results"))
                .or_else(|| map.get("entries"))
                .or_else(|| map.get("display_ids"))
            {
                if items.is_empty() {
                    return DisplayEnumeration::NoNvidiaDisplay;
                }
                items.iter().collect()
            } else {
                vec![output]
            }
        }
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            return DisplayEnumeration::Unavailable;
        }
    };
    let mut fallback = None;
    let mut saw_connection_flags = false;
    let mut saw_valid_id = false;
    for entry in entries {
        let Some(id) = display_entry_id(entry) else {
            continue;
        };
        if id == 0 {
            continue;
        }
        saw_valid_id = true;
        if display_entry_connected(entry) {
            return DisplayEnumeration::Connected(format!("0x{id:08X}"));
        }
        if display_entry_has_connection_flags(entry) {
            saw_connection_flags = true;
        }
        if fallback.is_none() {
            fallback = Some(format!("0x{id:08X}"));
        }
    }
    if !saw_valid_id {
        return DisplayEnumeration::Unavailable;
    }
    if saw_connection_flags {
        DisplayEnumeration::NoNvidiaDisplay
    } else {
        DisplayEnumeration::Connected(fallback.expect("saw_valid_id guarantees a fallback"))
    }
}

// ---------------------------------------------------------------------------
// Identity capture
// ---------------------------------------------------------------------------

pub(crate) struct IdentityData {
    pub captured_at: String,
    pub captured_at_utc: String,
    pub hostname: String,
    pub uname: String,
    pub platform: String,
    pub kernel: String,
    pub driver_version: Option<String>,
    pub nvrm_version_file: Option<String>,
    pub get_info: Option<Value>,
    pub doctor: Option<Value>,
    pub doctor_interfaces: Option<DoctorInterfaces>,
}

fn safe_read_text(path: &Path, limit: usize) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    let mut handle = file.take((limit as u64).saturating_mul(4).saturating_add(16));
    let mut bytes = Vec::new();
    handle.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let limited: String = text.chars().take(limit).collect();
    Some(limited.trim().to_string())
}

pub(crate) fn parse_driver_version_from_nvrm(text: &str) -> Option<String> {
    let marker = text.find("NVRM version:")?;
    let line = text[marker..].lines().next().unwrap_or("");
    let tail = &line["NVRM version:".len()..];
    let bytes = tail.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if !bytes[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i < bytes.len() && bytes[i] == b'.' {
            let mut j = i + 1;
            let frac_start = j;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > frac_start {
                let mut end = j;
                if j < bytes.len() && bytes[j] == b'.' {
                    let mut k = j + 1;
                    let patch_start = k;
                    while k < bytes.len() && bytes[k].is_ascii_digit() {
                        k += 1;
                    }
                    if k > patch_start {
                        end = k;
                    }
                }
                return Some(tail[start..end].to_string());
            }
        }
    }
    None
}

fn opt_i32_value(value: Option<i32>) -> Value {
    value.map_or(Value::Null, |v| Value::Number(v.into()))
}

/// Select the `nvidia-smi` row matching the resolved NVAPI GPU id (derived
/// from `pci_bus_id` with domain awareness). Only a single-device host may
/// fall back to its sole row when the selector does not map.
pub(crate) fn selected_health_device<'a>(
    health: &'a HealthReport,
    gpu_selector: &str,
) -> Option<&'a BTreeMap<String, String>> {
    if let Some(target) = super::windows_events::parse_gpu_selector_id(gpu_selector) {
        if let Some(device) = health.devices.iter().find(|device| {
            device
                .get("pci_bus_id")
                .and_then(|bus| super::windows_events::parse_pci_bus_gpu_id(bus))
                == Some(target)
        }) {
            return Some(device);
        }
    }
    if health.devices.len() == 1 {
        health.devices.first()
    } else {
        None
    }
}

/// Capture `get-info`, `doctor`, driver version and host identity.
pub(crate) fn capture_identity(
    exec: &dyn ProcessExecutor,
    cli: &Path,
    gpu: &str,
    child_env: &[(OsString, OsString)],
    health: &HealthReport,
    skip_identity: bool,
) -> IdentityData {
    let captured_at = local_now_iso();
    let captured_at_utc = utc_now_iso();
    let hostname = hostname();
    let uname = uname_string();
    let platform = platform_string();
    let kernel = kernel_release();
    let nvrm_version_file = safe_read_text(Path::new("/proc/driver/nvidia/version"), 2000);
    let mut driver_version = selected_health_device(health, gpu)
        .and_then(|device| device.get("driver_version"))
        .filter(|value| !value.is_empty())
        .cloned();
    if driver_version.is_none() {
        if let Some(text) = &nvrm_version_file {
            driver_version = parse_driver_version_from_nvrm(text);
        }
    }
    let mut identity = IdentityData {
        captured_at,
        captured_at_utc,
        hostname,
        uname,
        platform,
        kernel,
        driver_version,
        nvrm_version_file,
        get_info: None,
        doctor: None,
        doctor_interfaces: None,
    };
    if skip_identity {
        return identity;
    }
    let cli_text = cli.to_string_lossy().into_owned();
    let info_argv = vec![
        cli_text.clone(),
        "-O".to_string(),
        "json".to_string(),
        "--nvapi".to_string(),
        "-g".to_string(),
        gpu.to_string(),
        "get-info".to_string(),
    ];
    let info_rr = exec.run(&info_argv, Duration::from_secs(30), child_env);
    match super::heuristics::parse_json_maybe(&info_rr.stdout) {
        Ok(parsed) => {
            let env = analyze_envelope(&parsed);
            let mut map = Map::new();
            map.insert("rc".to_string(), opt_i32_value(info_rr.rc));
            map.insert("ok".to_string(), env.ok.map_or(Value::Null, Value::Bool));
            map.insert(
                "error".to_string(),
                env.error_text.clone().map_or(Value::Null, Value::String),
            );
            map.insert("output".to_string(), env.output);
            identity.get_info = Some(Value::Object(map));
        }
        Err(_parse_error) => {
            let mut map = Map::new();
            map.insert("rc".to_string(), opt_i32_value(info_rr.rc));
            map.insert("ok".to_string(), Value::Bool(false));
            map.insert("output".to_string(), Value::Null);
            identity.get_info = Some(Value::Object(map));
        }
    }

    let doctor_argv = vec![
        cli_text,
        "-O".to_string(),
        "json".to_string(),
        "doctor".to_string(),
    ];
    let doc_rr = exec.run(&doctor_argv, Duration::from_secs(30), child_env);
    match super::heuristics::parse_json_maybe(&doc_rr.stdout) {
        Ok(parsed) => {
            let summary = summarize_doctor(&parsed);
            let mut map = Map::new();
            map.insert("rc".to_string(), opt_i32_value(doc_rr.rc));
            map.insert("error".to_string(), Value::Null);
            if let Value::Object(summary_fields) = summary.value_without_entries() {
                for (key, value) in summary_fields {
                    map.insert(key, value);
                }
            }
            identity.doctor = Some(Value::Object(map));
            identity.doctor_interfaces = Some(DoctorInterfaces::from_summary(doc_rr.rc, &summary));
        }
        Err(parse_error) => {
            let error_text = if !doc_rr.stderr.trim().is_empty() {
                doc_rr.stderr.trim().to_string()
            } else if !doc_rr.stdout.trim().is_empty() {
                doc_rr.stdout.trim().to_string()
            } else {
                parse_error
            };
            let mut map = Map::new();
            map.insert("rc".to_string(), opt_i32_value(doc_rr.rc));
            map.insert("error".to_string(), Value::String(error_text));
            identity.doctor = Some(Value::Object(map));
        }
    }
    identity
}

fn truthy_string_from_map(map: Option<&Map<String, Value>>, key: &str) -> Option<String> {
    let value = map?.get(key)?;
    if !python_truthy(value) {
        return None;
    }
    match value {
        Value::String(text) => Some(text.clone()),
        other => Some(python_display_value(other)),
    }
}

fn opt_string_from_map(map: Option<&Map<String, Value>>, key: &str) -> Option<String> {
    let value = map?.get(key)?;
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        other => Some(python_display_value(other)),
    }
}

fn device_string(device: Option<&BTreeMap<String, String>>, key: &str) -> Option<String> {
    device.and_then(|map| map.get(key)).cloned()
}

pub(crate) fn build_gpu_summary(
    identity: &IdentityData,
    health: &HealthReport,
    gpu_selector: &str,
    slug: &str,
) -> EnvironmentGpu {
    let info_map = identity
        .get_info
        .as_ref()
        .and_then(Value::as_object)
        .and_then(|map| map.get("output"))
        .and_then(Value::as_object);
    let device = selected_health_device(health, gpu_selector);
    let gpu_id = match info_map.and_then(|map| map.get("id")) {
        Some(Value::Number(number)) => {
            if let Some(value) = number.as_u64() {
                format!("0x{value:X}")
            } else if let Some(value) = number.as_i64() {
                if value < 0 {
                    format!("-0x{:X}", value.unsigned_abs())
                } else {
                    format!("0x{value:X}")
                }
            } else {
                gpu_selector.to_string()
            }
        }
        Some(Value::String(raw)) if !raw.is_empty() => raw.clone(),
        _ => gpu_selector.to_string(),
    };
    let name = truthy_string_from_map(info_map, "name").or_else(|| device_string(device, "name"));
    let codename = truthy_string_from_map(info_map, "codename");
    let arch = info_map.and_then(|map| get_opt(map, "arch"));
    let bios_version = truthy_string_from_map(info_map, "bios_version")
        .or_else(|| device_string(device, "vbios_version"));
    let gpu_type = opt_string_from_map(info_map, "gpu_type");
    let system_type = opt_string_from_map(info_map, "system_type");
    let driver_version = identity
        .driver_version
        .clone()
        .or_else(|| device_string(device, "driver_version"));
    EnvironmentGpu {
        selector: gpu_selector.to_string(),
        slug: slug.to_string(),
        gpu_id: Some(gpu_id),
        name,
        codename,
        arch,
        bios_version,
        gpu_type,
        system_type,
        driver_version,
        pci_bus_id: device_string(device, "pci_bus_id"),
        uuid: device_string(device, "uuid"),
    }
}

// ---------------------------------------------------------------------------
// Markdown rendering
// ---------------------------------------------------------------------------

fn md_cell_str(value: &str, max_len: usize) -> String {
    let text = value.replace('|', "\\|").replace(['\r', '\n'], " ");
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return "-".to_string();
    }
    if collapsed.chars().count() > max_len {
        format!(
            "{}...",
            truncate_chars(&collapsed, max_len.saturating_sub(3))
        )
    } else {
        collapsed
    }
}

fn md_cell_opt_value(value: Option<&Value>, max_len: usize) -> String {
    match value {
        None | Some(Value::Null) => "-".to_string(),
        Some(v) => md_cell_str(&python_display_value(v), max_len),
    }
}

fn render_json_value_opt(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => "null".to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => serde_json::to_string(other).unwrap_or_else(|_| python_display_value(other)),
    }
}

fn render_rc_opt(value: Option<i32>) -> String {
    match value {
        None => "null".to_string(),
        Some(rc) => rc.to_string(),
    }
}

fn family_order(present: impl Fn(&str) -> bool, extra_keys: Vec<String>) -> Vec<String> {
    let mut order: Vec<String> = FAMILIES
        .iter()
        .filter(|family| present(family))
        .map(|family| (*family).to_string())
        .collect();
    let mut extras: Vec<String> = extra_keys
        .into_iter()
        .filter(|family| !FAMILIES.contains(&family.as_str()))
        .collect();
    extras.sort();
    extras.dedup();
    order.extend(extras);
    order
}

/// Render the Markdown summary report.
pub fn render_markdown(report: &super::AuditReport) -> String {
    let env = &report.environment;
    let gpu = &env.gpu;
    let summary = &report.summary;
    let runner = &report.runner;
    let mut lines: Vec<String> = Vec::new();
    let title_gpu = [
        gpu.name.as_deref(),
        Some(gpu.selector.as_str()),
        Some(report.gpu_slug.as_str()),
    ]
    .into_iter()
    .flatten()
    .find(|value| !value.is_empty())
    .unwrap_or("GPU");
    lines.push(format!("# NVAPI Compatibility Audit - {title_gpu}"));
    lines.push(String::new());
    lines.push(
        "> Generated by `nvoc-cli nvapi-audit` (deterministic read-only probe runner). \
         No mutating CLI command was executed; no `--force` was passed; all `NVOC_*` env \
         overrides were stripped from child env. Catalog `notes` are prior manual-audit \
         annotations; verdicts come only from deterministic heuristics (see README coverage limits)."
            .to_string(),
    );
    lines.push(String::new());
    lines.push(format!("- Generated: `{}`", report.generated_at));
    if let Some(tag) = report.tag.as_deref().filter(|value| !value.is_empty()) {
        lines.push(format!("- Tag: `{tag}`"));
    }
    lines.push(format!(
        "- Run status: **{}** (exit code {})",
        report.run_status, report.exit_code
    ));
    if let Some(reason) = report
        .abort_reason
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        lines.push(format!("- Abort reason: {reason}"));
    }
    lines.push(format!("- Report JSON: `{}`", report.json_path));
    lines.push(String::new());

    lines.push("## Environment".to_string());
    lines.push(String::new());
    lines.push("| Field | Value |".to_string());
    lines.push("|---|---|".to_string());
    let gpu_type_parts: Vec<&str> = [gpu.gpu_type.as_deref(), gpu.system_type.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    let gpu_type_value = if gpu_type_parts.is_empty() {
        None
    } else {
        Some(gpu_type_parts.join(" / "))
    };
    let arch_value = gpu
        .arch
        .as_ref()
        .map(|value| serde_json::to_string(value).unwrap_or_else(|_| python_display_value(value)));
    let nvapi_gpu_id = gpu
        .gpu_id
        .as_deref()
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| Some(gpu.selector.clone()));
    let env_stripped = if runner.env_vars_stripped.is_empty() {
        "(none)".to_string()
    } else {
        runner.env_vars_stripped.join(", ")
    };
    let health_reason = env
        .nvidia_smi
        .as_ref()
        .map(|report| report.health.reason.clone());
    let rows: Vec<(&str, Option<String>)> = vec![
        ("GPU", gpu.name.clone()),
        ("Codename", gpu.codename.clone()),
        ("NVAPI GPU id", nvapi_gpu_id),
        ("GPU type / system type", gpu_type_value),
        ("Architecture", arch_value),
        ("VBIOS", gpu.bios_version.clone()),
        ("Driver / KMD", env.driver_version.clone()),
        ("Kernel", Some(env.kernel.clone())),
        ("Host", Some(env.hostname.clone())),
        ("Uname", Some(env.uname.clone())),
        ("CLI", Some(runner.cli.clone())),
        (
            "Requested GPU selector",
            runner.requested_gpu_selector.clone(),
        ),
        ("GPU selector source", runner.gpu_selector_source.clone()),
        ("CLI timeout (s)", Some(python_float_str(runner.timeout_s))),
        ("Xid guard", Some(runner.xid_guard_summary.clone())),
        ("Env stripped from child", Some(env_stripped)),
        ("GPU health", health_reason),
    ];
    for (key, value) in rows {
        let Some(value) = value else {
            continue;
        };
        lines.push(format!(
            "| {} | {} |",
            md_cell_str(key, 180),
            md_cell_str(&value, 500)
        ));
    }
    lines.push(String::new());

    lines.push("## Coverage".to_string());
    lines.push(String::new());
    lines.push("| Metric | Value |".to_string());
    lines.push("|---|---|".to_string());
    let commands: BTreeSet<&str> = catalog()
        .iter()
        .map(|probe| probe.command.as_str())
        .collect();
    lines.push(format!(
        "| Read-only catalog probes | {} ({} commands + variants) |",
        catalog().len(),
        commands.len()
    ));
    lines.push(format!("| Selected probes | {} |", summary.total_probes));
    lines.push(format!("| Executed | {} |", summary.executed));
    lines.push(format!("| Not run | {} |", summary.not_run));
    for verdict in VERDICTS {
        lines.push(format!(
            "| Verdict {verdict} | {} |",
            summary.verdict_counts.get(verdict)
        ));
    }
    lines.push(format!(
        "| Mutating catalog entries (never executed) | {} |",
        mutating_catalog().len()
    ));
    let families_text = if summary.families_selected.is_empty() {
        "(all)".to_string()
    } else {
        summary.families_selected.join(", ")
    };
    lines.push(format!("| Families selected | {families_text} |"));
    if let Some(doctor_total) = summary.doctor_total {
        let resolved = summary
            .doctor_resolved
            .map(|value| value.to_string())
            .unwrap_or_else(|| "None".to_string());
        lines.push(format!(
            "| Doctor interfaces resolved | {resolved}/{doctor_total} |"
        ));
    }
    lines.push(format!(
        "| Xid/PMU/RESET events seen | {} |",
        summary.xid_events
    ));
    lines.push(String::new());

    if !summary.family_counts.is_empty() {
        lines.push("### Coverage by family".to_string());
        lines.push(String::new());
        let mut header = String::from("| Family | Probes | Executed | Not run | ");
        header.push_str(&VERDICTS.join(" | "));
        header.push_str(" |");
        lines.push(header);
        lines.push(format!("|{}", "---|".repeat(4 + VERDICTS.len())));
        let order = family_order(
            |family| summary.family_counts.contains_key(family),
            summary.family_counts.keys().cloned().collect(),
        );
        for family in order {
            let Some(entry) = summary.family_counts.get(&family) else {
                continue;
            };
            let total = entry.total;
            let executed = entry.executed;
            let mut values = vec![
                md_cell_str(&family, 40),
                total.to_string(),
                executed.to_string(),
                (total - executed).to_string(),
            ];
            for verdict in VERDICTS {
                values.push(
                    entry
                        .verdicts
                        .get(verdict)
                        .copied()
                        .unwrap_or(0)
                        .to_string(),
                );
            }
            lines.push(format!("| {} |", values.join(" | ")));
        }
        lines.push(String::new());
    }

    lines.push("## Doctor interface resolution".to_string());
    lines.push(String::new());
    if let Some(doctor) = &report.doctor_interfaces {
        lines.push(format!(
            "- `nvoc-cli -O json doctor` rc={}",
            render_rc_opt(doctor.rc)
        ));
        lines.push(format!(
            "- all_resolved: `{}`",
            render_json_value_opt(doctor.all_resolved.as_ref())
        ));
        if let Some(platform) = &doctor.platform {
            lines.push(format!("- platform: `{platform}`"));
        }
        if let Some(compat_ok) = doctor.compat_ok {
            lines.push(format!("- compat_ok: `{compat_ok}`"));
        }
        if let Some(all_expected_resolved) = doctor.all_expected_resolved {
            lines.push(format!(
                "- all_expected_resolved: `{all_expected_resolved}`"
            ));
        }
        if let Some(matrix_drift) = doctor.matrix_drift {
            lines.push(format!("- matrix_drift: `{matrix_drift}`"));
        }
        if let Some(expected_missing) = &doctor.expected_missing {
            lines.push(format!(
                "- expected_missing: {}",
                if expected_missing.is_empty() {
                    "none".to_string()
                } else {
                    expected_missing
                        .iter()
                        .map(|item| format!("`{item}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                }
            ));
        }
        lines.push(format!(
            "- interface_version: `{}`",
            render_json_value_opt(doctor.interface_version.as_ref())
        ));
        if let Some(source) = doctor
            .interface_version_source
            .as_ref()
            .filter(|value| python_truthy(value))
        {
            lines.push(format!(
                "- interface_version_source: `{}`",
                md_cell_str(&python_display_value(source), 120)
            ));
        }
        if let Some(warning) = doctor
            .interface_version_warning
            .as_ref()
            .filter(|value| python_truthy(value))
        {
            lines.push(format!(
                "- interface_version_warning: `{}`",
                md_cell_str(&python_display_value(warning), 300)
            ));
        }
        if let Some(driver) = doctor
            .driver_version
            .as_ref()
            .filter(|value| python_truthy(value))
        {
            if let Some(branch) = doctor
                .build_branch
                .as_ref()
                .filter(|value| python_truthy(value))
            {
                lines.push(format!(
                    "- driver_version: `{}` (build branch `{}`)",
                    md_cell_str(&python_display_value(driver), 80),
                    md_cell_str(&python_display_value(branch), 80)
                ));
            } else {
                lines.push(format!(
                    "- driver_version: `{}`",
                    md_cell_str(&python_display_value(driver), 80)
                ));
            }
        }
        if let Some(matrix_baseline) = &doctor.matrix_baseline {
            lines.push(format!(
                "- matrix_baseline: `{}`{}",
                md_cell_str(matrix_baseline, 80),
                doctor
                    .baseline_status
                    .as_deref()
                    .map(|status| format!(" ({})", md_cell_str(status, 40)))
                    .unwrap_or_default()
            ));
        }
        if let Some(load_error) = doctor
            .load_error
            .as_ref()
            .filter(|value| python_truthy(value))
        {
            lines.push(format!(
                "- load_error: `{}`",
                md_cell_str(&python_display_value(load_error), 300)
            ));
        }
        if let Some(matrix) = &doctor.matrix_summary {
            lines.push(format!(
                "- matrix_summary: `{}`",
                md_cell_str(&python_display_value(matrix), 400)
            ));
            if let Some(object) = matrix.as_object() {
                for key in [
                    "matrix_baseline",
                    "baseline_status",
                    "baseline_expected",
                    "baseline_resolved",
                    "newer_surface_missing",
                    "degraded_missing",
                    "legacy_extra_expected",
                    "legacy_extra_resolved",
                    "legacy_extra_missing",
                ] {
                    if let Some(value) = object.get(key) {
                        lines.push(format!(
                            "- matrix_summary.{key}: `{}`",
                            md_cell_str(&python_display_value(value), 500)
                        ));
                    }
                }
            }
        }
        lines.push(format!(
            "- entries: {} total, {} resolved, {} missing",
            doctor.entry_count,
            doctor.resolved_count,
            doctor.missing.len()
        ));
        if doctor.missing.is_empty() {
            lines.push("- missing: none".to_string());
        } else {
            lines.push(format!(
                "- missing: {}",
                doctor
                    .missing
                    .iter()
                    .map(|item| format!("`{item}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if doctor.entry_count > 0 {
            lines.push(format!(
                "- full {}-entry resolution table is in the JSON report under \
                 `doctor_interfaces.entries`.",
                doctor.entry_count
            ));
        } else {
            lines.push(
                "- full resolution table is in the JSON report under \
                 `doctor_interfaces.entries`."
                    .to_string(),
            );
        }
    } else {
        lines.push("- not captured (doctor unavailable or --skip-identity)".to_string());
    }
    lines.push(String::new());

    let mut probes_by_family: BTreeMap<String, Vec<&ProbeRecord>> = BTreeMap::new();
    for record in &report.probes {
        probes_by_family
            .entry(record.family.clone())
            .or_default()
            .push(record);
    }
    lines.push("## Read-only probe results".to_string());
    lines.push(String::new());
    let order = family_order(
        |family| probes_by_family.contains_key(family),
        probes_by_family.keys().cloned().collect(),
    );
    for family in order {
        let Some(family_probes) = probes_by_family.get(&family) else {
            continue;
        };
        lines.push(format!("### {family} ({} probes)", family_probes.len()));
        lines.push(String::new());
        lines.push("| Command | NVAPI API / ID | rc | Status | Verdict | Notes |".to_string());
        lines.push("|---|---|---|---|---|---|".to_string());
        for record in family_probes {
            let display_args: Vec<String> = if record
                .catalog_args
                .iter()
                .any(|arg| arg.starts_with("{fixture_"))
            {
                record
                    .catalog_args
                    .iter()
                    .map(|arg| match arg.as_str() {
                        "{fixture_a}" => "<fixture_a>".to_string(),
                        "{fixture_b}" => "<fixture_b>".to_string(),
                        other => other.to_string(),
                    })
                    .collect()
            } else {
                record.args.clone()
            };
            let mut command_text = record.command.clone();
            if !display_args.is_empty() {
                command_text.push(' ');
                command_text.push_str(&display_args.join(" "));
            }
            let api = if record.nvapi_api.is_empty() {
                "-"
            } else {
                record.nvapi_api.as_str()
            };
            let api_text = match record.nvapi_id.as_deref() {
                Some(id) if !id.is_empty() => format!("{api} ({id})"),
                _ => api.to_string(),
            };
            let rc_text = record
                .rc
                .map(|rc| rc.to_string())
                .unwrap_or_else(|| "-".to_string());
            let columns = [
                md_cell_str(&format!("`{command_text}`"), 140),
                md_cell_str(&api_text, 140),
                md_cell_str(&rc_text, 12),
                md_cell_str(&record.status, 90),
                md_cell_str(&record.verdict, 30),
                md_cell_str(&notes_for_md(record), 240),
            ];
            lines.push(format!("| {} |", columns.join(" | ")));
        }
        lines.push(String::new());
    }

    lines.push("## Mutating catalog - NOT executed".to_string());
    lines.push(String::new());
    lines.push(format!(
        "The runner hard-refuses any command not in the read-only whitelist; \
         all {} mutating commands below are catalogued for reference and were **not** \
         executed. Never pass `--force`.",
        mutating_catalog().len()
    ));
    lines.push(String::new());
    lines.push("| Command | Family | NVAPI API / ID | Risk note |".to_string());
    lines.push("|---|---|---|---|".to_string());
    for entry in mutating_catalog() {
        let api = if entry.nvapi_api.is_empty() {
            "-"
        } else {
            entry.nvapi_api.as_str()
        };
        let api_text = match entry.nvapi_id.as_deref() {
            Some(id) if !id.is_empty() => format!("{api} ({id})"),
            _ => api.to_string(),
        };
        let columns = [
            md_cell_str(&format!("`{}`", entry.command), 80),
            md_cell_str(&entry.family, 20),
            md_cell_str(&api_text, 140),
            md_cell_str(&entry.risk, 240),
        ];
        lines.push(format!("| {} |", columns.join(" | ")));
    }
    lines.push(String::new());

    if let Some(comparison) = &report.compare {
        let base_meta = &comparison.baseline;
        let diff_summary = &comparison.summary;
        lines.push(format!("## Diff vs baseline `{}`", base_meta.path));
        lines.push(String::new());
        lines.push(format!(
            "- Baseline: GPU `{}` / codename `{}` / driver `{}` / generated `{}` / status `{}`",
            python_display_opt_value(base_meta.gpu_name.as_ref()),
            python_display_opt_value(base_meta.codename.as_ref()),
            python_display_opt_value(base_meta.driver_version.as_ref()),
            python_display_opt_value(base_meta.generated_at.as_ref()),
            python_display_opt_value(base_meta.run_status.as_ref()),
        ));
        lines.push(format!(
            "- Compared {} probe(s): {} identical, {} changed, {} new, {} missing from current run",
            diff_summary.compared,
            diff_summary.identical,
            diff_summary.changed,
            diff_summary.new_probes,
            diff_summary.missing_probes,
        ));
        lines.push(String::new());
        if comparison.changes.is_empty() {
            lines.push("No verdict/status differences across the compared probes.".to_string());
            lines.push(String::new());
        } else {
            lines.push(
                "| Probe | Command | Baseline verdict | Current verdict | Change |".to_string(),
            );
            lines.push("|---|---|---|---|---|".to_string());
            for change in &comparison.changes {
                let command_text =
                    format!("`{}`", python_display_opt_value(change.command.as_ref()));
                let columns = [
                    md_cell_str(&change.id, 80),
                    md_cell_str(&command_text, 80),
                    md_cell_opt_value(change.baseline_verdict.as_ref(), 40),
                    md_cell_opt_value(change.current_verdict.as_ref(), 40),
                    md_cell_str(&change.change, 220),
                ];
                lines.push(format!("| {} |", columns.join(" | ")));
            }
            lines.push(String::new());
        }
        if !comparison.new_probes.is_empty() {
            lines.push(format!(
                "- New probes not in baseline: {}",
                comparison
                    .new_probes
                    .iter()
                    .map(|item| format!("`{}`", item.id))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if !comparison.missing_probes.is_empty() {
            lines.push(format!(
                "- Baseline probes not in current run: {}",
                comparison
                    .missing_probes
                    .iter()
                    .map(|item| format!("`{}`", item.id))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if !comparison.new_probes.is_empty() || !comparison.missing_probes.is_empty() {
            lines.push(String::new());
        }
    }

    lines.join("\n").trim_end().to_string() + "\n"
}

/// Render the `--list` catalog output (matches Python `print_catalog`).
pub fn render_catalog_text(families: Option<&[String]>) -> String {
    let filter: Option<BTreeSet<&str>> =
        families.map(|list| list.iter().map(String::as_str).collect());
    let selected: Vec<&ProbeCatalogEntry> = catalog()
        .iter()
        .filter(|entry| {
            filter
                .as_ref()
                .is_none_or(|set| set.contains(entry.family.as_str()))
        })
        .collect();
    let unique_commands: BTreeSet<&str> = selected
        .iter()
        .map(|entry| entry.command.as_str())
        .collect();
    let mut lines: Vec<String> = Vec::new();
    lines.push(format!(
        "READ-ONLY CATALOG: {} probes / {} commands (mode=read-only)",
        selected.len(),
        unique_commands.len()
    ));
    lines.push(
        "ID\tFAMILY\tCOMMAND\tARGS\tBACKEND\tNVAPI_API\tNVAPI_ID\tSANITY\tNOTES (manual audit annotations)"
            .to_string(),
    );
    for entry in &selected {
        let args = if entry.args.is_empty() {
            "-".to_string()
        } else {
            entry.args.join(" ")
        };
        let api = if entry.nvapi_api.is_empty() {
            "-"
        } else {
            entry.nvapi_api.as_str()
        };
        let id = entry
            .nvapi_id
            .as_deref()
            .filter(|value| !value.is_empty())
            .unwrap_or("-");
        let sanity = if entry.sanity.is_empty() {
            "-"
        } else {
            entry.sanity.as_str()
        };
        let notes = if entry.notes.is_empty() {
            "-"
        } else {
            entry.notes.as_str()
        };
        lines.push(
            [
                entry.id.as_str(),
                entry.family.as_str(),
                entry.command.as_str(),
                args.as_str(),
                entry.backend.as_str(),
                api,
                id,
                sanity,
                notes,
            ]
            .join("\t"),
        );
    }
    lines.push(String::new());
    let mutating: Vec<_> = mutating_catalog()
        .iter()
        .filter(|entry| {
            filter
                .as_ref()
                .is_none_or(|set| set.contains(entry.family.as_str()))
        })
        .collect();
    lines.push(format!(
        "NON-EXECUTED MUTATING CATALOG: {} commands (mode=mutating, executed=false)",
        mutating.len()
    ));
    lines.push("COMMAND\tFAMILY\tNVAPI_API\tNVAPI_ID\tRISK".to_string());
    for entry in &mutating {
        let api = if entry.nvapi_api.is_empty() {
            "-"
        } else {
            entry.nvapi_api.as_str()
        };
        let id = entry
            .nvapi_id
            .as_deref()
            .filter(|value| !value.is_empty())
            .unwrap_or("-");
        lines.push(
            [
                entry.command.as_str(),
                entry.family.as_str(),
                api,
                id,
                entry.risk.as_str(),
            ]
            .join("\t"),
        );
    }
    lines.join("\n") + "\n"
}
