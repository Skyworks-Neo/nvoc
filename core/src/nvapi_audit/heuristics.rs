//! Response parsing, field selection, doctor judging and verdict heuristics
//! (port of the pure functions in `tools/nvapi_compat_audit.py`).

use super::process::{RunResult, XidCheck, truncate_text};
use super::sanity::run_sanity_checks;
use super::util::{
    format_timeout_g, get_opt, py_json_dumps_default, python_display_opt_value,
    python_display_value, python_truthy, truncate_chars, value_is_empty,
};
use super::{CATALOG_NOTES_BASIS, ProbeCatalogEntry};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// Commands where `rc=0` with empty output is a silent-success bug.
pub const SILENT_SUCCESS_EMPTY_SUSPICIOUS_COMMANDS: [&str; 2] = [
    "get-supported-legacy-application-freq",
    "get-legacy-gpc-rail-volt-range",
];

/// One interface entry reported by `doctor`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DoctorEntry {
    pub id: Option<Value>,
    pub name: Option<Value>,
    pub resolved: bool,
}

/// Summarized `doctor` output (fields match the Python reference, plus the
/// platform-aware gate fields emitted by the current CLI).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DoctorSummary {
    pub all_resolved: Option<Value>,
    pub interface_version: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interface_version_source: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interface_version_warning: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver_version: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_branch: Option<Value>,
    pub load_error: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compat_ok: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all_expected_resolved: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matrix_drift: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_missing: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matrix_baseline: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matrix_summary: Option<Value>,
    pub entry_count: usize,
    pub resolved_count: usize,
    pub missing: Vec<String>,
    pub entries: Vec<DoctorEntry>,
}

impl DoctorSummary {
    /// Summary object without the per-entry table (for `selected_fields`).
    pub fn value_without_entries(&self) -> Value {
        let mut map = Map::new();
        map.insert(
            "all_resolved".to_string(),
            self.all_resolved.clone().unwrap_or(Value::Null),
        );
        map.insert(
            "interface_version".to_string(),
            self.interface_version.clone().unwrap_or(Value::Null),
        );
        map.insert(
            "load_error".to_string(),
            self.load_error.clone().unwrap_or(Value::Null),
        );
        if let Some(platform) = &self.platform {
            map.insert("platform".to_string(), json!(platform));
        }
        for (key, value) in [
            ("interface_version_source", &self.interface_version_source),
            ("interface_version_warning", &self.interface_version_warning),
            ("driver_version", &self.driver_version),
            ("build_branch", &self.build_branch),
        ] {
            if let Some(value) = value {
                map.insert(key.to_string(), value.clone());
            }
        }
        if let Some(compat_ok) = self.compat_ok {
            map.insert("compat_ok".to_string(), json!(compat_ok));
        }
        if let Some(all_expected_resolved) = self.all_expected_resolved {
            map.insert(
                "all_expected_resolved".to_string(),
                json!(all_expected_resolved),
            );
        }
        if let Some(matrix_drift) = self.matrix_drift {
            map.insert("matrix_drift".to_string(), json!(matrix_drift));
        }
        if let Some(expected_missing) = &self.expected_missing {
            map.insert("expected_missing".to_string(), json!(expected_missing));
        }
        if let Some(matrix_baseline) = &self.matrix_baseline {
            map.insert("matrix_baseline".to_string(), json!(matrix_baseline));
        }
        if let Some(baseline_status) = &self.baseline_status {
            map.insert("baseline_status".to_string(), json!(baseline_status));
        }
        if let Some(matrix_summary) = &self.matrix_summary {
            map.insert("matrix_summary".to_string(), matrix_summary.clone());
        }
        map.insert("entry_count".to_string(), json!(self.entry_count));
        map.insert("resolved_count".to_string(), json!(self.resolved_count));
        map.insert("missing".to_string(), json!(self.missing));
        Value::Object(map)
    }
}

/// Top-level `doctor_interfaces` report block (`rc` + [`DoctorSummary`]).
/// Platform-aware gate fields and matrix_summary are optional so reports
/// produced by older binaries still deserialize.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DoctorInterfaces {
    pub rc: Option<i32>,
    pub all_resolved: Option<Value>,
    pub interface_version: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interface_version_source: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interface_version_warning: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub driver_version: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_branch: Option<Value>,
    pub load_error: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compat_ok: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all_expected_resolved: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matrix_drift: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_missing: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matrix_baseline: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matrix_summary: Option<Value>,
    pub entry_count: usize,
    pub resolved_count: usize,
    pub missing: Vec<String>,
    pub entries: Vec<DoctorEntry>,
}

impl DoctorInterfaces {
    pub fn from_summary(rc: Option<i32>, summary: &DoctorSummary) -> Self {
        Self {
            rc,
            all_resolved: summary.all_resolved.clone(),
            interface_version: summary.interface_version.clone(),
            interface_version_source: summary.interface_version_source.clone(),
            interface_version_warning: summary.interface_version_warning.clone(),
            driver_version: summary.driver_version.clone(),
            build_branch: summary.build_branch.clone(),
            load_error: summary.load_error.clone(),
            platform: summary.platform.clone(),
            compat_ok: summary.compat_ok,
            all_expected_resolved: summary.all_expected_resolved,
            matrix_drift: summary.matrix_drift,
            expected_missing: summary.expected_missing.clone(),
            matrix_baseline: summary.matrix_baseline.clone(),
            baseline_status: summary.baseline_status.clone(),
            matrix_summary: summary.matrix_summary.clone(),
            entry_count: summary.entry_count,
            resolved_count: summary.resolved_count,
            missing: summary.missing.clone(),
            entries: summary.entries.clone(),
        }
    }

    pub fn summary(&self) -> DoctorSummary {
        DoctorSummary {
            all_resolved: self.all_resolved.clone(),
            interface_version: self.interface_version.clone(),
            interface_version_source: self.interface_version_source.clone(),
            interface_version_warning: self.interface_version_warning.clone(),
            driver_version: self.driver_version.clone(),
            build_branch: self.build_branch.clone(),
            load_error: self.load_error.clone(),
            platform: self.platform.clone(),
            compat_ok: self.compat_ok,
            all_expected_resolved: self.all_expected_resolved,
            matrix_drift: self.matrix_drift,
            expected_missing: self.expected_missing.clone(),
            matrix_baseline: self.matrix_baseline.clone(),
            baseline_status: self.baseline_status.clone(),
            matrix_summary: self.matrix_summary.clone(),
            entry_count: self.entry_count,
            resolved_count: self.resolved_count,
            missing: self.missing.clone(),
            entries: self.entries.clone(),
        }
    }
}

/// Parsed response envelope analysis.
#[derive(Debug, Clone, PartialEq)]
pub struct EnvelopeInfo {
    pub envelope: bool,
    pub ok: Option<bool>,
    pub result_ok: Option<bool>,
    pub error_text: Option<String>,
    pub output: Value,
    pub results_count: Option<usize>,
}

/// One probe record in the JSON report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProbeRecord {
    pub id: String,
    pub family: String,
    pub command: String,
    pub args: Vec<String>,
    pub catalog_args: Vec<String>,
    pub mode: String,
    pub backend: String,
    pub needs_gpu: bool,
    pub nvapi_api: String,
    pub nvapi_id: Option<String>,
    pub sanity: String,
    pub notes: String,
    pub notes_basis: String,
    pub invocation: Vec<String>,
    pub rc: Option<i32>,
    pub ok: Option<bool>,
    pub status: String,
    pub error: Option<String>,
    pub selected_fields: Value,
    pub elapsed_ms: u64,
    pub timed_out: bool,
    pub verdict: String,
    pub verdict_reason: String,
    pub xid_check: XidCheck,
    pub stdout_preview: String,
    pub stderr_preview: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub results_count: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doctor_summary: Option<DoctorSummary>,
}

/// Parse JSON while distinguishing a valid literal `null` from failure.
pub fn parse_json_maybe(text: &str) -> Result<Value, String> {
    let stripped = text.trim();
    if stripped.is_empty() {
        return Err("empty stdout".to_string());
    }
    serde_json::from_str::<Value>(stripped).map_err(|err| {
        format!(
            "JSON parse error at line {} col {}: {}",
            err.line(),
            err.column(),
            err
        )
    })
}

pub(crate) fn error_to_text(err: Option<&Value>) -> Option<String> {
    match err {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }
        Some(Value::Object(map)) => {
            for key in ["message", "error", "detail", "reason"] {
                if let Some(Value::String(text)) = map.get(key) {
                    let trimmed = text.trim();
                    if !trimmed.is_empty() {
                        return Some(trimmed.to_string());
                    }
                }
            }
            serde_json::to_string(&Value::Object(map.clone())).ok()
        }
        Some(other) => Some(python_display_value(other)),
    }
}

/// Mirror `analyze_envelope` for single-result and raw-response shapes.
pub fn analyze_envelope(parsed: &Value) -> EnvelopeInfo {
    if let Value::Object(root) = parsed {
        if let Some(Value::Array(results)) = root.get("results") {
            let first = results.first().and_then(Value::as_object);
            let top_ok = root.get("ok").and_then(Value::as_bool);
            let res_ok = first.and_then(|map| map.get("ok")).and_then(Value::as_bool);
            let ok = match (top_ok, res_ok) {
                (Some(top), Some(res)) => Some(top && res),
                (Some(top), None) => Some(top),
                (None, Some(res)) => Some(res),
                (None, None) => None,
            };
            let err = first
                .and_then(|map| get_opt(map, "error"))
                .or_else(|| get_opt(root, "error"));
            let output = match first {
                Some(map) if map.contains_key("output") => {
                    map.get("output").cloned().unwrap_or(Value::Null)
                }
                Some(map) => {
                    let mut out = Map::new();
                    for (key, value) in map {
                        if !matches!(key.as_str(), "backend" | "error" | "gpu_id" | "ok") {
                            out.insert(key.clone(), value.clone());
                        }
                    }
                    Value::Object(out)
                }
                None => Value::Object(Map::new()),
            };
            return EnvelopeInfo {
                envelope: true,
                ok,
                result_ok: res_ok,
                error_text: error_to_text(err.as_ref()),
                output,
                results_count: Some(results.len()),
            };
        }
        return EnvelopeInfo {
            envelope: false,
            ok: root.get("ok").and_then(Value::as_bool),
            result_ok: None,
            error_text: error_to_text(get_opt(root, "error").as_ref()),
            output: parsed.clone(),
            results_count: None,
        };
    }
    EnvelopeInfo {
        envelope: false,
        ok: None,
        result_ok: None,
        error_text: None,
        output: parsed.clone(),
        results_count: None,
    }
}

/// Compact an arbitrary JSON value the way the Python runner does.
pub fn compact_value(value: &Value, max_chars: usize) -> Value {
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => value.clone(),
        Value::String(text) => {
            if text.chars().count() > max_chars {
                Value::String(format!("{}...", truncate_chars(text, max_chars)))
            } else {
                value.clone()
            }
        }
        Value::Array(items) => {
            let rendered = py_json_dumps_default(value);
            if rendered.chars().count() <= max_chars {
                return value.clone();
            }
            let head: Vec<Value> = items
                .iter()
                .take(3)
                .map(|item| compact_value(item, 150))
                .collect();
            let mut map = Map::new();
            map.insert("_list_len".to_string(), json!(items.len()));
            map.insert("_head".to_string(), Value::Array(head));
            Value::Object(map)
        }
        Value::Object(object) => {
            let rendered = py_json_dumps_default(value);
            if rendered.chars().count() <= max_chars {
                return value.clone();
            }
            let mut map = Map::new();
            for (key, item) in object.iter().take(8) {
                map.insert(key.clone(), compact_value(item, 150));
            }
            map.insert("_keys_total".to_string(), json!(object.len()));
            Value::Object(map)
        }
    }
}

/// Resolve a dotted object path.
pub fn get_dotted_path<'a>(obj: &'a Value, path: &str) -> Option<&'a Value> {
    let mut current = obj;
    for part in path.split('.') {
        let map = current.as_object()?;
        current = map.get(part)?;
    }
    Some(current)
}

fn top_fields(output: &Map<String, Value>) -> Value {
    let mut top = Map::new();
    for (key, value) in output.iter().take(24) {
        top.insert(key.clone(), compact_value(value, 200));
    }
    Value::Object(top)
}

/// Extract per-command selected fields for the report.
pub fn extract_selected(probe: &ProbeCatalogEntry, output: &Value) -> Value {
    let command = probe.command.as_str();
    if command == "list" {
        if let Some(groups) = output
            .as_object()
            .and_then(|map| map.get("groups"))
            .and_then(Value::as_array)
        {
            let group_maps: Vec<&Map<String, Value>> =
                groups.iter().filter_map(Value::as_object).collect();
            let command_count: usize = group_maps
                .iter()
                .map(|group| {
                    group
                        .get("commands")
                        .and_then(Value::as_array)
                        .map_or(0, Vec::len)
                })
                .sum();
            let group_names: Vec<Value> = group_maps
                .iter()
                .map(|group| {
                    group
                        .get("group")
                        .or_else(|| group.get("title"))
                        .cloned()
                        .unwrap_or(Value::Null)
                })
                .collect();
            let mut selected = Map::new();
            selected.insert("group_count".to_string(), json!(group_maps.len()));
            selected.insert("command_count".to_string(), json!(command_count));
            selected.insert("group_names".to_string(), Value::Array(group_names));
            return Value::Object(selected);
        }
    }
    if command == "doctor" {
        if let Some(map) = output.as_object() {
            if map.contains_key("entries") {
                let summary = summarize_doctor(output);
                return summary.value_without_entries();
            }
        }
    }
    let Some(output_map) = output.as_object() else {
        let mut selected = Map::new();
        selected.insert("_value".to_string(), compact_value(output, 500));
        return Value::Object(selected);
    };
    if probe.fields.is_empty() {
        let mut selected = Map::new();
        selected.insert("_top".to_string(), top_fields(output_map));
        return Value::Object(selected);
    }
    let mut selected = Map::new();
    let mut matched = 0usize;
    for path in &probe.fields {
        match get_dotted_path(output, path) {
            Some(value) => {
                matched += 1;
                selected.insert(path.clone(), compact_value(value, 500));
            }
            None => {
                selected.insert(path.clone(), Value::Null);
            }
        }
    }
    let all_none = selected.values().all(Value::is_null);
    if matched == 0 || all_none {
        selected.insert("_top".to_string(), top_fields(output_map));
    }
    Value::Object(selected)
}

/// Summarize `doctor` JSON output (including non-object outputs).
pub fn summarize_doctor(parsed: &Value) -> DoctorSummary {
    let Some(root) = parsed.as_object() else {
        return DoctorSummary {
            all_resolved: None,
            interface_version: None,
            interface_version_source: None,
            interface_version_warning: None,
            driver_version: None,
            build_branch: None,
            load_error: None,
            platform: None,
            compat_ok: None,
            all_expected_resolved: None,
            matrix_drift: None,
            expected_missing: None,
            matrix_baseline: None,
            baseline_status: None,
            matrix_summary: None,
            entry_count: 0,
            resolved_count: 0,
            missing: vec!["<doctor output not a JSON object>".to_string()],
            entries: Vec::new(),
        };
    };
    let mut entries = Vec::new();
    if let Some(Value::Array(raw_entries)) = root.get("entries") {
        for entry in raw_entries {
            let Some(entry_map) = entry.as_object() else {
                continue;
            };
            let id = get_opt(entry_map, "id");
            let name = get_opt(entry_map, "name");
            let resolved = entry_map
                .get("resolved")
                .map(python_truthy)
                .unwrap_or(false);
            entries.push(DoctorEntry { id, name, resolved });
        }
    }
    let missing: Vec<String> = entries
        .iter()
        .filter(|entry| !entry.resolved)
        .map(|entry| {
            format!(
                "{} ({})",
                python_display_opt_value(entry.name.as_ref()),
                python_display_opt_value(entry.id.as_ref())
            )
        })
        .collect();
    let resolved_count = entries.iter().filter(|entry| entry.resolved).count();
    let expected_missing = root
        .get("expected_missing")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(python_display_value)
                .collect::<Vec<String>>()
        });
    let matrix_summary = root
        .get("matrix_summary")
        .filter(|value| !value.is_null())
        .cloned();
    let baseline_field = |key: &str| {
        root.get(key)
            .and_then(Value::as_str)
            .or_else(|| {
                matrix_summary
                    .as_ref()
                    .and_then(|summary| summary.get(key))
                    .and_then(Value::as_str)
            })
            .map(str::to_string)
    };
    DoctorSummary {
        all_resolved: get_opt(root, "all_resolved"),
        interface_version: get_opt(root, "interface_version"),
        interface_version_source: get_opt(root, "interface_version_source"),
        interface_version_warning: get_opt(root, "interface_version_warning"),
        driver_version: get_opt(root, "driver_version"),
        build_branch: get_opt(root, "build_branch"),
        load_error: get_opt(root, "load_error"),
        platform: root
            .get("platform")
            .and_then(Value::as_str)
            .map(str::to_string),
        compat_ok: root.get("compat_ok").and_then(Value::as_bool),
        all_expected_resolved: root.get("all_expected_resolved").and_then(Value::as_bool),
        matrix_drift: root.get("matrix_drift").and_then(Value::as_bool),
        expected_missing,
        matrix_baseline: baseline_field("matrix_baseline"),
        baseline_status: baseline_field("baseline_status"),
        matrix_summary,
        entry_count: entries.len(),
        resolved_count,
        missing,
        entries,
    }
}

/// Judge a summarized doctor output (`OK` / `SUSPICIOUS` / `UNSUPPORTED` / `ERROR`).
pub fn judge_doctor(summary: &DoctorSummary) -> (String, String) {
    let total = summary.entry_count;
    let resolved = summary.resolved_count;
    let mut missing = summary.missing.clone();
    if missing.is_empty() {
        for entry in &summary.entries {
            if !entry.resolved {
                missing.push(format!(
                    "{} ({})",
                    python_display_opt_value(entry.name.as_ref()),
                    python_display_opt_value(entry.id.as_ref())
                ));
            }
        }
    }
    if total == 0 {
        return (
            "ERROR".to_string(),
            "doctor returned no interface entries".to_string(),
        );
    }
    if resolved == 0 {
        return (
            "UNSUPPORTED".to_string(),
            format!("0/{total} interfaces resolved"),
        );
    }
    // Current CLI emits a platform-aware `compat_ok` gate. When it is true,
    // unresolved curated entries are expected-absent/optional on this
    // platform (e.g. Linux-only SYS_GetDriverAndBranchVersionEx on Windows,
    // or Linux-absent IDs on Linux), so legacy `all_resolved:false` / partial
    // resolution is not a doctor fault.
    if summary.compat_ok == Some(true) {
        let load_error_present = summary.load_error.as_ref().is_some_and(python_truthy);
        let version_present = summary
            .interface_version
            .as_ref()
            .is_some_and(python_truthy);
        let matrix_drift = summary.matrix_drift == Some(true);
        let expected_missing = summary
            .expected_missing
            .as_ref()
            .is_some_and(|missing| !missing.is_empty());
        let all_expected_failed = summary.all_expected_resolved == Some(false);
        let baseline_unverified = summary
            .baseline_status
            .as_deref()
            .or_else(|| {
                summary
                    .matrix_summary
                    .as_ref()
                    .and_then(|matrix| matrix.get("baseline_status"))
                    .and_then(Value::as_str)
            })
            .is_some_and(|status| status != "matched")
            || summary
                .matrix_baseline
                .as_deref()
                .or_else(|| {
                    summary
                        .matrix_summary
                        .as_ref()
                        .and_then(|matrix| matrix.get("matrix_baseline"))
                        .and_then(Value::as_str)
                })
                .is_some_and(|id| {
                    !matches!(
                        id,
                        "linux-580.173.02" | "linux-620.73.04" | "linux-620.70.10" | "windows"
                    )
                });
        if !load_error_present
            && version_present
            && !matrix_drift
            && !expected_missing
            && !all_expected_failed
            && !baseline_unverified
        {
            return (
                "OK".to_string(),
                format!(
                    "{resolved}/{total} interfaces resolved (compat_ok=true; expected-absent/platform-optional entries ignored)"
                ),
            );
        }
    }
    let mut parts = vec![format!("{resolved}/{total} resolved")];
    if resolved < total {
        parts.push("partial resolution".to_string());
    }
    if !missing.is_empty() {
        let mut shown = missing
            .iter()
            .take(4)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        if missing.len() > 4 {
            shown.push_str(&format!(" (+{} more)", missing.len() - 4));
        }
        parts.push(format!("missing: {shown}"));
    }
    if let Some(load_error) = &summary.load_error {
        if python_truthy(load_error) {
            parts.push(format!(
                "load_error: {}",
                truncate_text(&python_display_value(load_error), 100)
            ));
        }
    }
    if summary.interface_version.is_none() {
        parts.push("interface_version=null".to_string());
    }
    if !matches!(summary.all_resolved, Some(Value::Bool(true))) {
        let rendered = match &summary.all_resolved {
            None => "null".to_string(),
            Some(value) => {
                serde_json::to_string(value).unwrap_or_else(|_| python_display_value(value))
            }
        };
        parts.push(format!("all_resolved={rendered}"));
    }
    if let Some(compat_ok) = summary.compat_ok {
        parts.push(format!("compat_ok={compat_ok}"));
    }
    if let Some(matrix_drift) = summary.matrix_drift {
        parts.push(format!("matrix_drift={matrix_drift}"));
    }
    if let Some(id) = summary
        .matrix_baseline
        .as_deref()
        .or_else(|| {
            summary
                .matrix_summary
                .as_ref()
                .and_then(|matrix| matrix.get("matrix_baseline"))
                .and_then(Value::as_str)
        })
        .filter(|id| {
            !matches!(
                *id,
                "linux-580.173.02" | "linux-620.73.04" | "linux-620.70.10" | "windows"
            )
        })
    {
        parts.push(format!("matrix_baseline={id}"));
    }
    if let Some(status) = summary
        .baseline_status
        .as_deref()
        .or_else(|| {
            summary
                .matrix_summary
                .as_ref()
                .and_then(|matrix| matrix.get("baseline_status"))
                .and_then(Value::as_str)
        })
        .filter(|status| *status != "matched")
    {
        parts.push(format!("baseline_status={status}"));
    }
    if parts.len() == 1 {
        return (
            "OK".to_string(),
            format!("{resolved}/{total} interfaces resolved"),
        );
    }
    ("SUSPICIOUS".to_string(), parts.join("; "))
}

fn find_nvapi_status_token(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let needle = b"NVAPI_";
    let mut i = 0usize;
    while i + needle.len() <= bytes.len() {
        if &bytes[i..i + needle.len()] == needle {
            let mut j = i + needle.len();
            while j < bytes.len()
                && (bytes[j].is_ascii_uppercase() || bytes[j].is_ascii_digit() || bytes[j] == b'_')
            {
                j += 1;
            }
            if j > i + needle.len() {
                let mut k = j;
                while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                if k < bytes.len() && bytes[k] == b'(' {
                    let mut m = k + 1;
                    if m < bytes.len() && bytes[m] == b'-' {
                        m += 1;
                    }
                    let digits_start = m;
                    while m < bytes.len() && bytes[m].is_ascii_digit() {
                        m += 1;
                    }
                    if m > digits_start && m < bytes.len() && bytes[m] == b')' {
                        return Some(text[i..=m].to_string());
                    }
                }
                return Some(text[i..j].to_string());
            }
        }
        i += 1;
    }
    None
}

fn python_opt_int_str(value: Option<i32>) -> String {
    match value {
        Some(v) => v.to_string(),
        None => "None".to_string(),
    }
}

/// Derive a compact status label from an error message or non-zero rc.
pub fn short_status_from_error(error_text: Option<&str>, rc: Option<i32>) -> String {
    if let Some(text) = error_text {
        if !text.is_empty() {
            let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
            if let Some(token) = find_nvapi_status_token(&collapsed) {
                return token;
            }
            if collapsed.to_ascii_lowercase().contains("linux-only") {
                return "linux-only".to_string();
            }
            let without_prefix = collapsed
                .strip_prefix("NVAPI error:")
                .map(str::trim_start)
                .unwrap_or(&collapsed);
            return truncate_text(without_prefix, 100);
        }
    }
    if let Some(code) = rc {
        if code != 0 {
            return format!("rc={code}");
        }
    }
    "error".to_string()
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn matches_unsupported_pattern(message: &str) -> bool {
    let lower = message.to_lowercase();
    const NEEDLES: [&str; 26] = [
        "not supported",
        "not_supported",
        "notsupported",
        "not implemented",
        "not_implemented",
        "no implementation",
        "no_implementation",
        "noimplementation",
        "windows-only",
        "linux-only",
        "does not support",
        "unsupported",
        "may not support",
        "no option-rom",
        "without a rom bar",
        "integrated/soc",
        "not available",
        "unavailable",
        "not present",
        "not exposed",
        "functionnotfound",
        "function not found",
        "function symbol failed to load",
        "couldn't be found in a shared library",
        "failedtoloadsymbol",
        "failed to load symbol",
    ];
    if NEEDLES.iter().any(|needle| lower.contains(needle)) {
        return true;
    }
    for (idx, _) in lower.match_indices("n/a") {
        let after = idx + 3;
        let boundary =
            after == lower.len() || !lower[after..].chars().next().is_some_and(is_word_char);
        if boundary {
            return true;
        }
    }
    false
}

/// Classify an error message into `EMPTY` / `UNSUPPORTED` / `ERROR`.
pub fn classify_error(probe: &ProbeCatalogEntry, message: &str) -> (String, String) {
    let command = probe.command.as_str();
    let low = message.to_lowercase();
    if matches!(command, "profile-show" | "profile-diff") {
        const PROFILE_ABSENT: [&str; 7] = [
            "not found",
            "no such",
            "does not exist",
            "missing",
            "no profile",
            "unknown profile",
            "absent",
        ];
        if PROFILE_ABSENT.iter().any(|needle| low.contains(needle)) {
            return (
                "EMPTY".to_string(),
                format!(
                    "profile slot absent on this host: {}",
                    truncate_text(message, 100)
                ),
            );
        }
    }
    if command == "get-vbios-payload-status" && low.contains("linux-only") {
        // Platform gate refusal (Windows has no registry equivalent for the
        // GSP override payload lane). Do not mask real Linux failures: that
        // path reports filesystem/parse errors without the "Linux-only" tag.
        return (
            "UNSUPPORTED".to_string(),
            format!("linux-only: {}", truncate_text(message, 160)),
        );
    }
    if command == "get-legacy-gpc-rail-overvolt-limit" {
        const SCOPED: [&str; 5] = [
            "not found",
            "may not support",
            "does not support",
            "not supported",
            "absent",
        ];
        if SCOPED.iter().any(|needle| low.contains(needle)) {
            return ("UNSUPPORTED".to_string(), truncate_text(message, 160));
        }
    }
    if matches_unsupported_pattern(message) {
        return ("UNSUPPORTED".to_string(), truncate_text(message, 160));
    }
    ("ERROR".to_string(), truncate_text(message, 160))
}

fn empty_output_verdict(probe: &ProbeCatalogEntry, detail: &str) -> (String, String) {
    if SILENT_SUCCESS_EMPTY_SUSPICIOUS_COMMANDS.contains(&probe.command.as_str()) {
        (
            "SUSPICIOUS".to_string(),
            format!(
                "rc=0 empty output ({detail}) hides errors: silent success ({})",
                probe.command
            ),
        )
    } else {
        ("EMPTY".to_string(), format!("empty output ({detail})"))
    }
}

fn python_bool_lower(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => "none".to_string(),
        Some(Value::Bool(true)) => "true".to_string(),
        Some(Value::Bool(false)) => "false".to_string(),
        Some(Value::String(text)) => text.to_lowercase(),
        Some(other) => python_display_value(other).to_lowercase(),
    }
}

/// Render Markdown `Notes` for one probe record.
pub fn notes_for_md(record: &ProbeRecord) -> String {
    let verdict = record.verdict.as_str();
    let reason = record.verdict_reason.as_str();
    let mut parts: Vec<String> = Vec::new();
    if !reason.is_empty() && (verdict != "OK" || reason != "completed rc=0") {
        parts.push(reason.to_string());
    }
    if matches!(verdict, "OK" | "SUSPICIOUS" | "UNSUPPORTED" | "EMPTY") {
        if let Some(selected) = record.selected_fields.as_object() {
            let mut snippets: Vec<String> = Vec::new();
            for (key, value) in selected {
                if key.starts_with('_') || value.is_null() {
                    continue;
                }
                let mut rendered =
                    serde_json::to_string(value).unwrap_or_else(|_| python_display_value(value));
                if rendered.chars().count() > 72 {
                    rendered = format!("{}...", truncate_chars(&rendered, 69));
                }
                snippets.push(format!("{key}={rendered}"));
                if snippets.len() >= 4 {
                    break;
                }
            }
            if !snippets.is_empty() {
                parts.push(snippets.join("; "));
            } else if let Some(value) = selected.get("_value") {
                let skip = match value {
                    Value::Null => true,
                    Value::Array(items) => items.is_empty(),
                    Value::Object(map) => map.is_empty(),
                    _ => false,
                };
                if !skip {
                    let rendered = serde_json::to_string(value)
                        .unwrap_or_else(|_| python_display_value(value));
                    let text = if rendered.chars().count() > 120 {
                        format!("{}...", truncate_chars(&rendered, 120))
                    } else {
                        rendered
                    };
                    parts.push(format!("value={text}"));
                }
            }
        }
    }
    if parts.is_empty() {
        if !record.notes.is_empty() {
            let basis = if record.notes_basis.is_empty() {
                CATALOG_NOTES_BASIS
            } else {
                record.notes_basis.as_str()
            };
            parts.push(format!("{basis}: {}", record.notes));
        } else {
            let text = truncate_text(record.error.as_deref().unwrap_or(""), 120);
            parts.push(if text.is_empty() {
                "-".to_string()
            } else {
                text
            });
        }
    }
    parts
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("; ")
}

/// Build a `NOT_RUN` record for probes skipped after an abort.
pub fn make_not_run_record(probe: &ProbeCatalogEntry, reason: &str) -> ProbeRecord {
    ProbeRecord {
        id: probe.id.clone(),
        family: probe.family.clone(),
        command: probe.command.clone(),
        args: probe.args.clone(),
        catalog_args: probe.args.clone(),
        mode: probe.mode.clone(),
        backend: probe.backend.clone(),
        needs_gpu: probe.needs_gpu,
        nvapi_api: probe.nvapi_api.clone(),
        nvapi_id: probe.nvapi_id.clone(),
        sanity: probe.sanity.clone(),
        notes: probe.notes.clone(),
        notes_basis: probe.notes_basis.clone(),
        invocation: Vec::new(),
        rc: None,
        ok: Some(false),
        status: "not-run".to_string(),
        error: Some(reason.to_string()),
        selected_fields: Value::Object(Map::new()),
        elapsed_ms: 0,
        timed_out: false,
        verdict: "NOT_RUN".to_string(),
        verdict_reason: reason.to_string(),
        xid_check: XidCheck::default(),
        stdout_preview: String::new(),
        stderr_preview: String::new(),
        results_count: None,
        doctor_summary: None,
    }
}

/// Build an `UNSUPPORTED` record for a probe skipped before spawning because
/// the runtime environment cannot satisfy its precondition (e.g. `get-edid`
/// after a successful empty display enumeration). No child process is run.
pub fn make_capability_skip_record(
    probe: &ProbeCatalogEntry,
    resolved_args: &[String],
    status: &str,
    reason: &str,
) -> ProbeRecord {
    ProbeRecord {
        id: probe.id.clone(),
        family: probe.family.clone(),
        command: probe.command.clone(),
        args: resolved_args.to_vec(),
        catalog_args: probe.args.clone(),
        mode: probe.mode.clone(),
        backend: probe.backend.clone(),
        needs_gpu: probe.needs_gpu,
        nvapi_api: probe.nvapi_api.clone(),
        nvapi_id: probe.nvapi_id.clone(),
        sanity: probe.sanity.clone(),
        notes: probe.notes.clone(),
        notes_basis: probe.notes_basis.clone(),
        invocation: Vec::new(),
        rc: None,
        ok: Some(false),
        status: status.to_string(),
        error: Some(reason.to_string()),
        selected_fields: Value::Object(Map::new()),
        elapsed_ms: 0,
        timed_out: false,
        verdict: "UNSUPPORTED".to_string(),
        verdict_reason: format!("clean capability refusal: {reason}"),
        xid_check: XidCheck::default(),
        stdout_preview: String::new(),
        stderr_preview: String::new(),
        results_count: None,
        doctor_summary: None,
    }
}

/// Evaluate one probe execution into a complete [`ProbeRecord`].
pub fn evaluate_probe(
    probe: &ProbeCatalogEntry,
    rr: &RunResult,
    argv: &[String],
    resolved_args: &[String],
    timeout_s: f64,
    doctor_interfaces: Option<&DoctorInterfaces>,
) -> ProbeRecord {
    let mut record = ProbeRecord {
        id: probe.id.clone(),
        family: probe.family.clone(),
        command: probe.command.clone(),
        args: resolved_args.to_vec(),
        catalog_args: probe.args.clone(),
        mode: probe.mode.clone(),
        backend: probe.backend.clone(),
        needs_gpu: probe.needs_gpu,
        nvapi_api: probe.nvapi_api.clone(),
        nvapi_id: probe.nvapi_id.clone(),
        sanity: probe.sanity.clone(),
        notes: probe.notes.clone(),
        notes_basis: probe.notes_basis.clone(),
        invocation: argv.to_vec(),
        rc: rr.rc,
        ok: None,
        status: String::new(),
        error: None,
        selected_fields: Value::Object(Map::new()),
        elapsed_ms: rr.elapsed_ms,
        timed_out: rr.timed_out,
        verdict: "ERROR".to_string(),
        verdict_reason: String::new(),
        xid_check: XidCheck::default(),
        stdout_preview: truncate_text(&rr.stdout, 4000),
        stderr_preview: truncate_text(&rr.stderr, 4000),
        results_count: None,
        doctor_summary: None,
    };
    if let Some(spawn_error) = &rr.spawn_error {
        record.ok = Some(false);
        record.status = "spawn-error".to_string();
        record.error = Some(spawn_error.clone());
        record.verdict = "ERROR".to_string();
        record.verdict_reason = format!("failed to spawn CLI: {spawn_error}");
        return record;
    }
    if rr.timed_out {
        let message = format!("timed out after {}s", format_timeout_g(timeout_s));
        record.ok = Some(false);
        record.status = "timeout".to_string();
        record.error = Some(message.clone());
        record.verdict = "TIMEOUT".to_string();
        record.verdict_reason = message;
        return record;
    }

    let parsed = match parse_json_maybe(&rr.stdout) {
        Ok(value) => value,
        Err(parse_error) => {
            if rr.rc == Some(0)
                && rr.stdout.trim().is_empty()
                && SILENT_SUCCESS_EMPTY_SUSPICIOUS_COMMANDS.contains(&probe.command.as_str())
            {
                let (verdict, reason) = empty_output_verdict(probe, "empty/whitespace stdout");
                record.ok = Some(true);
                record.status = "ok".to_string();
                record.error = None;
                record.verdict = verdict;
                record.verdict_reason = reason;
                return record;
            }
            let stderr_trim = rr.stderr.trim();
            let stdout_trim = rr.stdout.trim();
            let error_text = if !stderr_trim.is_empty() {
                stderr_trim.to_string()
            } else if !stdout_trim.is_empty() {
                stdout_trim.to_string()
            } else if !parse_error.is_empty() {
                parse_error.clone()
            } else {
                format!("exit code {}", python_opt_int_str(rr.rc))
            };
            if rr.rc == Some(0) && stderr_trim.is_empty() && !stdout_trim.is_empty() {
                record.ok = None;
                record.status = "non-json".to_string();
                record.error = Some(parse_error.clone());
                record.verdict = "ERROR".to_string();
                record.verdict_reason =
                    format!("rc=0 but stdout is not valid JSON ({parse_error})");
                return record;
            }
            let (verdict, reason) = classify_error(probe, &error_text);
            record.ok = Some(false);
            record.status = short_status_from_error(Some(&error_text), rr.rc);
            record.error = Some(error_text);
            record.verdict = verdict;
            record.verdict_reason = reason;
            return record;
        }
    };

    let env = analyze_envelope(&parsed);
    let output = &env.output;

    if probe.command == "doctor" {
        let summary = summarize_doctor(output);
        let (verdict, reason) = judge_doctor(&summary);
        record.ok = Some(verdict == "OK");
        let base_status = format!(
            "all_resolved={}; {}/{} resolved",
            python_bool_lower(summary.all_resolved.as_ref()),
            summary.resolved_count,
            summary.entry_count
        );
        record.status = match summary.compat_ok {
            Some(compat_ok) => format!("compat_ok={compat_ok}; {base_status}"),
            None => base_status,
        };
        record.error = summary
            .load_error
            .as_ref()
            .filter(|value| python_truthy(value))
            .map(python_display_value)
            .or_else(|| env.error_text.clone());
        record.selected_fields = summary.value_without_entries();
        record.verdict = verdict;
        record.verdict_reason = reason;
        record.doctor_summary = Some(summary);
        return record;
    }

    let selected = extract_selected(probe, output);
    if let Some(count) = env.results_count {
        record.results_count = Some(count);
    }

    let rc_ok = rr.rc == Some(0);
    let effective_ok = if env.envelope {
        match env.ok {
            None => rc_ok,
            Some(ok_flag) => rc_ok && ok_flag,
        }
    } else {
        let mut ok = rc_ok && env.ok != Some(false);
        if env.error_text.is_some() && rc_ok {
            ok = false;
        }
        ok
    };
    if !effective_ok {
        let error_text = env.error_text.clone().unwrap_or_else(|| {
            if !rr.stderr.trim().is_empty() {
                rr.stderr.trim().to_string()
            } else if !rr.stdout.trim().is_empty() {
                rr.stdout.trim().to_string()
            } else {
                format!("exit code {}", python_opt_int_str(rr.rc))
            }
        });
        let (verdict, reason) = classify_error(probe, &error_text);
        record.ok = Some(false);
        record.status = short_status_from_error(Some(&error_text), rr.rc);
        record.error = Some(error_text);
        record.verdict = verdict;
        record.verdict_reason = reason;
        return record;
    }

    record.selected_fields = selected;
    record.ok = Some(env.ok.unwrap_or(true));
    let mut status = "ok".to_string();
    if let Value::Object(map) = output {
        if map.get("supported") == Some(&Value::Bool(false)) {
            status = "ok (supported=false)".to_string();
        }
    }
    if !env.envelope && env.ok.is_none() {
        status = "ok (raw-json)".to_string();
    }
    record.status = status;
    record.error = None;

    if let Value::Object(map) = output {
        let supported_false = map.get("supported") == Some(&Value::Bool(false));
        let status_name = map.get("status_name").and_then(Value::as_str);
        let name_match = matches!(status_name, Some("NotSupported" | "NoImplementation"));
        let code_match = map
            .get("status_code")
            .and_then(Value::as_f64)
            .is_some_and(|code| code == -104.0);
        if supported_false || name_match || code_match {
            let detail = map
                .get("last_error")
                .filter(|value| python_truthy(value))
                .cloned()
                .or_else(|| {
                    map.get("reason")
                        .filter(|value| python_truthy(value))
                        .cloned()
                })
                .or_else(|| {
                    map.get("status_name")
                        .filter(|value| python_truthy(value))
                        .cloned()
                })
                .or_else(|| {
                    map.get("status_code")
                        .filter(|value| python_truthy(value))
                        .cloned()
                });
            let has_explanation = ["last_error", "reason"]
                .iter()
                .any(|field| map.get(*field).map(python_truthy).unwrap_or(false));
            let suppress = probe.id == "vfp.freq-domain-status-domain0" && !has_explanation;
            if !suppress {
                let reason = match &detail {
                    Some(value) => format!(
                        "clean capability refusal: {}",
                        truncate_text(&python_display_value(value), 120)
                    ),
                    None => "clean capability refusal".to_string(),
                };
                record.verdict = "UNSUPPORTED".to_string();
                record.verdict_reason = reason;
                return record;
            }
        }
    }

    if value_is_empty(output) {
        // A successful empty `get-display-list` is the legitimate hybrid-dGPU
        // answer (the internal display is driven by another GPU). Treat it as
        // an explained OK rather than a generic EMPTY anomaly.
        if probe.command == "get-display-list"
            && matches!(output, Value::Array(items) if items.is_empty())
        {
            record.verdict = "OK".to_string();
            record.verdict_reason =
                "completed rc=0 (display enumeration succeeded; no NVIDIA-connected display)"
                    .to_string();
            return record;
        }
        let (verdict, reason) = empty_output_verdict(probe, "null / [] / {}");
        record.verdict = verdict;
        record.verdict_reason = reason;
        return record;
    }

    let checks = run_sanity_checks(probe, output, doctor_interfaces);
    if !checks.is_empty() {
        record.verdict = "SUSPICIOUS".to_string();
        record.verdict_reason = checks
            .iter()
            .take(4)
            .cloned()
            .collect::<Vec<_>>()
            .join("; ");
        return record;
    }

    if let Value::Object(map) = output {
        if !map.is_empty() && map.values().all(value_is_empty) {
            record.verdict = "SUSPICIOUS".to_string();
            record.verdict_reason = "successful response has only null/empty fields".to_string();
            return record;
        }
    }

    record.verdict = "OK".to_string();
    record.verdict_reason = "completed rc=0".to_string();
    record
}
