//! Deterministic anomaly heuristics for read-only probe outputs.
//!
//! Port of `run_sanity_checks` / `_doctor_reports_missing_interface` from
//! `tools/nvapi_compat_audit.py`; each check returns zero or more reasons.

use super::ProbeCatalogEntry;
use super::heuristics::DoctorInterfaces;
use super::process::truncate_text;
use super::util::{
    format_python_g, key_is_descriptive, number_is_sentinel, parse_int_value, python_display_value,
    python_truthy, truncate_chars, value_equals_zero, value_is_empty, value_is_sentinel_string,
    value_number,
};
use serde_json::Value;

fn add_reason(checks: &mut Vec<String>, reason: String) {
    if !checks.contains(&reason) {
        checks.push(reason);
    }
}

/// Keys whose values are human-readable display strings rather than machine
/// measurements (e.g. `display` on power rows). Sentinel text inside them is
/// explanatory, not evidence of a fabricated limit.
fn key_is_display(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower == "display" || lower.ends_with("_display")
}

/// Path segments naming a `display` / `*_display` field.
fn path_is_display(path: &str) -> bool {
    path.split(['.', '[']).any(key_is_display)
}

/// Raw driver-unit fields (`*_raw`, `raw`) intentionally carry sentinel values
/// (5001000 / u32::MAX) as annotations; they are not parsed limits.
fn key_is_raw(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower == "raw" || lower.ends_with("_raw")
}

fn path_is_raw(path: &str) -> bool {
    path.split(['.', '[']).any(key_is_raw)
}

/// `control.values` is the positional raw driver control array paired with the
/// `policies` table. Its values are raw sentinels by contract, not rendered
/// limits, so they are exempt from sentinel/u32::MAX heuristics.
fn path_is_raw_control_values(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower == "control.values"
        || lower.starts_with("control.values[")
        || lower.contains(".control.values")
}

/// `GetPCIEInfo` generation fields legitimately use `0xFFFFFFFF` as the
/// "generation unavailable/unknown" sentinel, so it is not an unclassified
/// u32::MAX leak.
fn path_is_pcie_generation(path: &str) -> bool {
    path.contains("pcie_info.records[") && (path.ends_with(".gen_a") || path.ends_with(".gen_b"))
}

fn walk_values<'a>(value: &'a Value, path: &str, out: &mut Vec<(String, String, &'a Value)>) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let child_path = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                out.push((child_path.clone(), key.clone(), child));
                walk_values(child, &child_path, out);
            }
        }
        Value::Array(items) => {
            for (idx, child) in items.iter().enumerate() {
                let child_path = format!("{path}[{idx}]");
                out.push((child_path.clone(), format!("[{idx}]"), child));
                walk_values(child, &child_path, out);
            }
        }
        _ => {}
    }
}

fn find_vf_point_dicts<'a>(value: &'a Value, found: &mut Vec<&'a Value>) {
    match value {
        Value::Object(map) => {
            if map.contains_key("freq_default_mhz") && map.contains_key("freq_current_mhz") {
                found.push(value);
                return;
            }
            for child in map.values() {
                find_vf_point_dicts(child, found);
            }
        }
        Value::Array(items) => {
            for item in items {
                find_vf_point_dicts(item, found);
            }
        }
        _ => {}
    }
}

fn has_msd_domain(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            if matches!(map.get("domain"), Some(Value::String(s)) if s == "msd") {
                return true;
            }
            map.values().any(has_msd_domain)
        }
        Value::Array(items) => items.iter().any(has_msd_domain),
        _ => false,
    }
}

fn doctor_entry_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(v) if python_truthy(v) => python_display_value(v),
        _ => String::new(),
    }
}

/// True when doctor data shows the named interface unresolved (QI NULL).
pub(crate) fn doctor_reports_missing_interface(
    doctor_interfaces: Option<&DoctorInterfaces>,
    name_substr: &str,
    id_hex: &str,
) -> bool {
    let Some(doctor) = doctor_interfaces else {
        return false;
    };
    let needle_name = name_substr.to_lowercase();
    let needle_id = id_hex.to_lowercase();
    for entry in &doctor.entries {
        if entry.resolved {
            continue;
        }
        let id_text = doctor_entry_text(entry.id.as_ref()).to_lowercase();
        let name_text = doctor_entry_text(entry.name.as_ref()).to_lowercase();
        if name_text.contains(&needle_name) || id_text == needle_id {
            return true;
        }
    }
    for item in &doctor.missing {
        let text = item.to_lowercase();
        if text.contains(&needle_name) || text.contains(&needle_id) {
            return true;
        }
    }
    false
}

fn check_pcie_info_shape(map: &serde_json::Map<String, Value>, checks: &mut Vec<String>) {
    let Some(pcie) = map.get("pcie_info").and_then(Value::as_object) else {
        return;
    };
    const STAMPS: [u64; 4] = [0x10064, 0x200A4, 0x300B0, 0x400B4];
    match pcie.get("version").and_then(Value::as_u64) {
        Some(version) if (1..=4).contains(&version) => {
            let idx = (version - 1) as usize;
            if pcie.get("stamp").and_then(Value::as_u64) != Some(STAMPS[idx]) {
                add_reason(
                    checks,
                    format!(
                        "GetPCIEInfo V{version} stamp mismatch: {:?} != {:#x}",
                        pcie.get("stamp"),
                        STAMPS[idx]
                    ),
                );
            }
            let expected_records = if version == 1 { 4 } else { 5 };
            let records_len = pcie.get("records").and_then(Value::as_array).map(Vec::len);
            if records_len != Some(expected_records) {
                add_reason(
                    checks,
                    format!(
                        "GetPCIEInfo V{version} records length {records_len:?} (expected {expected_records})"
                    ),
                );
            }
            let has_trailer = pcie
                .get("trailer")
                .is_some_and(|trailer| trailer.is_object());
            let trailer_expected = version >= 3;
            if has_trailer != trailer_expected {
                add_reason(
                    checks,
                    format!(
                        "GetPCIEInfo V{version} trailer presence inconsistent (has_trailer={has_trailer}, expected={trailer_expected})"
                    ),
                );
            }
        }
        Some(version) => add_reason(
            checks,
            format!("GetPCIEInfo unsupported layout version {version}"),
        ),
        None => add_reason(
            checks,
            "GetPCIEInfo output missing numeric version".to_string(),
        ),
    }
    if let Some(records) = pcie.get("records").and_then(Value::as_array) {
        for (idx, record) in records.iter().enumerate() {
            let Some(record) = record.as_object() else {
                continue;
            };
            for width_key in ["width_max", "width_a"] {
                if record
                    .get(width_key)
                    .and_then(Value::as_u64)
                    .is_some_and(|width| width > 0x3f)
                {
                    add_reason(
                        checks,
                        format!("GetPCIEInfo records[{idx}].{width_key} exceeds 6-bit width field"),
                    );
                }
            }
            for flags_key in ["flags_a", "flags_b"] {
                if record
                    .get(flags_key)
                    .and_then(Value::as_u64)
                    .is_some_and(|flags| flags > 3)
                {
                    add_reason(
                        checks,
                        format!("GetPCIEInfo records[{idx}].{flags_key} exceeds 2-bit field"),
                    );
                }
            }
        }
    }
    // Cross-check role-annotated GPU endpoint records against the NVML GPU
    // capability. Records explicitly labeled upstream_bridge (e.g. PVE/QEMU
    // root port gen4 x32) are allowed to exceed the GPU max; only records
    // claimed to be the GPU endpoint must agree with max_pcie_link_gen.
    if let Some(roles) = map.get("pcie_link_roles").and_then(Value::as_object) {
        let records_len = pcie
            .get("records")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        let gpu_indices = roles
            .get("gpu_endpoint_record_indices")
            .and_then(Value::as_array);
        let ambiguous_len = roles
            .get("ambiguous_record_indices")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        if records_len > 0 && gpu_indices.is_some_and(Vec::is_empty) && ambiguous_len == 0 {
            add_reason(
                checks,
                "GetPCIEInfo records: no record matched the sysfs GPU link capability \
                 (pcie_link_roles.gpu_endpoint_record_indices is empty)"
                    .to_string(),
            );
        }
        if let (Some(indices), Some(records)) =
            (gpu_indices, pcie.get("records").and_then(Value::as_array))
            && let Some(max_gen) = map.get("max_pcie_link_gen").and_then(Value::as_u64)
        {
            for idx in indices.iter().filter_map(Value::as_u64) {
                let Some(gen_b) = records
                    .get(idx as usize)
                    .and_then(Value::as_object)
                    .and_then(|record| record.get("gen_b"))
                    .and_then(Value::as_u64)
                else {
                    continue;
                };
                if gen_b != 0xFFFF_FFFF && gen_b != max_gen {
                    add_reason(
                        checks,
                        format!(
                            "GetPCIEInfo GPU-endpoint records[{idx}].gen_b={gen_b} \
                             disagrees with max_pcie_link_gen={max_gen}"
                        ),
                    );
                }
            }
        }
    }
}

fn check_pcie_ltr_shape(map: &serde_json::Map<String, Value>, checks: &mut Vec<String>) {
    let Some(ltr) = map.get("pcie_ltr").and_then(Value::as_object) else {
        return;
    };
    if ltr
        .get("flags")
        .and_then(Value::as_u64)
        .is_some_and(|flags| flags > 7)
    {
        add_reason(
            checks,
            format!(
                "GetPCIELtrInfo flags contains bits 3..7: {:?}",
                ltr.get("flags")
            ),
        );
    }
    if ltr
        .get("flag_bits")
        .and_then(Value::as_array)
        .is_some_and(|bits| bits.len() != 3)
    {
        add_reason(
            checks,
            "GetPCIELtrInfo flag_bits length is not 3".to_string(),
        );
    }
}

fn check_pcie_link_switch_shape(map: &serde_json::Map<String, Value>, checks: &mut Vec<String>) {
    let Some(link) = map
        .get("pcie_link_switch_error_info")
        .and_then(Value::as_object)
    else {
        return;
    };
    for key in ["value_a", "value_b"] {
        if !link.get(key).is_some_and(Value::is_u64) {
            add_reason(
                checks,
                format!("GetPCIELinkSwitchErrorInfo output missing numeric {key}"),
            );
        }
    }
}

/// Run every deterministic anomaly heuristic against a successful output.
pub fn run_sanity_checks(
    probe: &ProbeCatalogEntry,
    output: &Value,
    doctor_interfaces: Option<&DoctorInterfaces>,
) -> Vec<String> {
    let mut checks: Vec<String> = Vec::new();
    let command = probe.command.as_str();

    if probe.id == "vfp.freq-domain-status-domain0" {
        if let Value::Object(map) = output {
            if map.get("supported") == Some(&Value::Bool(false)) {
                let has_explanation = ["last_error", "reason"]
                    .iter()
                    .any(|field| map.get(*field).map(python_truthy).unwrap_or(false));
                if !has_explanation {
                    add_reason(
                        &mut checks,
                        "positional domain reported supported:false without error/reason \
                         (guard may hide refusal; no-arg path works)"
                            .to_string(),
                    );
                }
            }
        }
    }

    if command == "get-pstate-lock"
        && let Value::Object(map) = output
        && let Some(entries) = map.get("lock_entries").and_then(Value::as_array)
    {
        let reported: std::collections::BTreeSet<u64> = map
            .get("locked_pstates")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_u64).collect())
            .unwrap_or_default();
        let mut derived = std::collections::BTreeSet::new();
        for entry in entries {
            let Some(entry) = entry.as_object() else {
                continue;
            };
            let locked = entry.get("locked").and_then(Value::as_bool) == Some(true);
            let entry_type = entry.get("type").and_then(Value::as_u64);
            let pstate = entry.get("pstate").and_then(Value::as_u64);
            if locked {
                if let Some(pstate) = pstate {
                    derived.insert(pstate);
                }
                if let Some(entry_type) = entry_type
                    && !matches!(entry_type, 0x1A | 0x7B | 0x7E)
                {
                    add_reason(
                        &mut checks,
                        format!(
                            "get-pstate-lock lock_entries marks non-lock type {entry_type:#x} as locked"
                        ),
                    );
                }
            }
        }
        if reported != derived {
            add_reason(
                &mut checks,
                format!(
                    "get-pstate-lock locked_pstates {reported:?} disagrees with lock_entries locked flags {derived:?}"
                ),
            );
        }
    }

    let probe_power_context =
        probe.family == "power" || probe.command.to_ascii_lowercase().contains("power");
    let mut walked: Vec<(String, String, &Value)> = Vec::new();
    walk_values(output, "", &mut walked);
    let mut nested_errors: Vec<String> = Vec::new();
    let mut sentinel_paths: Vec<String> = Vec::new();
    let mut u32max_paths: Vec<String> = Vec::new();
    let mut tiny_mhz: Vec<String> = Vec::new();
    for (path, key, value) in walked {
        let sentinel_exempt = path_is_display(&path)
            || path_is_raw(&path)
            || path_is_raw_control_values(&path)
            || key_is_descriptive(&key);
        match value {
            Value::String(text) if !text.trim().is_empty() => {
                if key == "last_error" {
                    nested_errors.push(format!("{path}={}", truncate_text(text, 80)));
                } else if !sentinel_exempt && value_is_sentinel_string(value) {
                    sentinel_paths.push(path);
                }
            }
            Value::Number(_) if !sentinel_exempt => {
                if number_is_sentinel(value, &path, &key, probe_power_context) {
                    sentinel_paths.push(path.clone());
                }
                // `value: 4294967295` paired with top-level `unset: true`
                // is the documented power-command lease sentinel (xOCD
                // 0xFFFFFFFF), not an unclassified leak of the raw sentinel.
                let documented_unset =
                    key == "value" && output.get("unset").and_then(Value::as_bool) == Some(true);
                let documented_pcie_gen = path_is_pcie_generation(&path);
                if value_number(value) == Some(4294967295.0)
                    && !documented_unset
                    && !documented_pcie_gen
                {
                    u32max_paths.push(path.clone());
                }
                if key.ends_with("_mhz") {
                    if let Some(number) = value_number(value) {
                        if number > 0.0 && number < 1.0 {
                            tiny_mhz.push(format!("{path}={}", python_display_value(value)));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if !nested_errors.is_empty() {
        add_reason(
            &mut checks,
            format!(
                "nested last_error in successful response: {}",
                nested_errors
                    .iter()
                    .take(2)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
        );
    }
    if !sentinel_paths.is_empty() {
        add_reason(
            &mut checks,
            format!(
                "unbounded sentinel value (5001000 / 5001 W) in output at {}",
                sentinel_paths
                    .iter()
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        );
    }
    if !u32max_paths.is_empty() {
        add_reason(
            &mut checks,
            format!(
                "u32::MAX sentinel (4294967295) in output at {}",
                u32max_paths
                    .iter()
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        );
    }
    if !tiny_mhz.is_empty() {
        add_reason(
            &mut checks,
            format!(
                "implausibly small MHz value (<1 MHz) at {}",
                tiny_mhz
                    .iter()
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        );
    }

    if command == "get-info" {
        if let Value::Object(map) = output {
            let arch_text = py_json_arch(map.get("arch"));
            if arch_text.contains("Unknown") {
                add_reason(
                    &mut checks,
                    format!(
                        "architecture decoded as Unknown ({})",
                        truncate_chars(&arch_text, 100)
                    ),
                );
            }
            check_pcie_info_shape(map, &mut checks);
            check_pcie_ltr_shape(map, &mut checks);
        }
    }

    if command == "get-private-vftable" {
        let mut points: Vec<&Value> = Vec::new();
        find_vf_point_dicts(output, &mut points);
        if points.len() >= 2 {
            let defaults_ok = points.iter().all(|point| {
                let value = point
                    .as_object()
                    .and_then(|map| map.get("freq_default_mhz"));
                match value {
                    None | Some(Value::Null) => true,
                    Some(Value::Number(n)) => n.as_f64() == Some(0.0),
                    Some(Value::Bool(false)) => true,
                    _ => false,
                }
            });
            let currents_positive = points.iter().any(|point| {
                point
                    .as_object()
                    .and_then(|map| map.get("freq_current_mhz"))
                    .and_then(value_number)
                    .is_some_and(|value| value > 0.0)
            });
            if defaults_ok && currents_positive {
                add_reason(
                    &mut checks,
                    format!(
                        "all {} V/F points report freq_default_mhz=0 while current \
                         frequencies are populated",
                        points.len()
                    ),
                );
            }
        }
        if let Some(pos) = probe.args.iter().position(|arg| arg == "--domain") {
            let requested = probe.args.get(pos + 1).map(String::as_str).unwrap_or("");
            if requested == "sys" && has_msd_domain(output) {
                add_reason(
                    &mut checks,
                    "requested --domain sys resolved to domain 'msd' (wrong-domain mapping)"
                        .to_string(),
                );
            }
        }
    }

    if command == "get-legacy-fan-policy" {
        if let Value::Object(map) = output {
            let raw_all_zero = matches!(
                map.get("raw"),
                Some(Value::String(raw)) if !raw.is_empty() && raw.chars().all(|c| c == '0')
            );
            let entries_empty =
                matches!(map.get("entries"), Some(Value::Array(items)) if items.is_empty());
            if raw_all_zero && entries_empty {
                add_reason(
                    &mut checks,
                    "supported=true with all-zero raw block and empty entries".to_string(),
                );
            }
        }
    }

    if command == "get-status" {
        if let Value::Object(map) = output {
            check_pcie_link_switch_shape(map, &mut checks);
            let draw = map.get("power_draw_w").and_then(value_number);
            if let (Some(Value::Object(rails)), Some(draw)) = (map.get("power_rails_w"), draw) {
                if !rails.is_empty() && draw > 0.0 {
                    let numeric: Vec<f64> = rails.values().filter_map(value_number).collect();
                    if !numeric.is_empty() {
                        // With the fixed 12-byte PowerMonitor slot decoder,
                        // `power_rails_w` lists every rail (components,
                        // inputs, outputs) while only the driver-declared
                        // total channel contributes to `power_rails_sum_w`.
                        // Compare the declared sum whenever the CLI reports
                        // one (0.0 included — the fixed-slot decoder emits
                        // sum 0.0 when the total channel is unreadable, and
                        // re-summing the component/input detail rails then
                        // would reintroduce the duplicate-rail false alarm);
                        // fall back to summing the map only for older
                        // payloads without the key.
                        let declared_sum = map.get("power_rails_sum_w").and_then(value_number);
                        let (sum, label) = match declared_sum {
                            Some(sum) => (sum, "power_rails_sum_w"),
                            None => (numeric.iter().sum(), "power_rails_w sum"),
                        };
                        // At idle P8 (~5 W on GB10) the two measured rails
                        // (InputMisc0 + OutputFbvdd) can exceed NVML draw by
                        // >1.5x; the rail telemetry is not a board-power sum
                        // at low idle draw. Compare only at >=10 W, matching
                        // the CLI's mismatch-flag threshold.
                        // The CLI already emits power_rails_sum_mismatch + an
                        // explicit caution note when it detects the same >1.5x
                        // overcount; do not report a self-disclosed rail-sum
                        // caveat as a silent audit defect.
                        let self_disclosed =
                            map.get("power_rails_sum_mismatch").and_then(Value::as_bool)
                                == Some(true)
                                && map
                                    .get("power_rails_sum_note")
                                    .and_then(Value::as_str)
                                    .is_some_and(|note| !note.is_empty());
                        if draw >= 10.0 && sum > 1.5 * draw && !self_disclosed {
                            add_reason(
                                &mut checks,
                                format!(
                                    "{label} {sum:.2} W vs power_draw_w {draw:.2} W \
                                     ({} rails; possible duplicate/ambiguous rails)",
                                    numeric.len()
                                ),
                            );
                        }
                    }
                }
            }
        }
    }

    if command == "get-vbios-payload-status" {
        if let Value::Object(map) = output {
            let null_summary = matches!(map.get("power_summary"), None | Some(Value::Null));
            if null_summary {
                // A null summary is expected whenever the host nvidia-smi
                // query is unavailable or skipped (fake
                // NVOC_LINUX_VBIOS_ROOT, missing nvidia-smi, N/A power rows)
                // — the CLI records provenance in `power_summary_source`
                // plus an explanatory note. The historical invalid-field
                // cause (power.min/power.max) is fixed at the query site, so
                // only a silent null with no provenance at all is flagged.
                let has_provenance = map
                    .get("power_summary_source")
                    .and_then(Value::as_str)
                    .is_some_and(|source| !source.is_empty())
                    || map
                        .get("notes")
                        .and_then(Value::as_array)
                        .is_some_and(|notes| {
                            notes
                                .iter()
                                .filter_map(Value::as_str)
                                .any(|note| note.contains("power_summary"))
                        });
                if !has_provenance {
                    add_reason(
                        &mut checks,
                        "power_summary is null with no power_summary_source/power_summary \
                         note provenance"
                            .to_string(),
                    );
                }
            }
        }
    }

    if command == "get-i2c"
        && probe
            .args
            .iter()
            .any(|arg| arg == "--scan" || arg == "--scan-ports")
    {
        if let Value::Object(map) = output {
            // A completed scan where every address failed has count=0 AND
            // probe_errors>0 + last_probe_error (>0 probes were actually
            // issued). The fake-OK signature is count=0 with no probe-error
            // evidence at all.
            let probe_errors = map
                .get("probe_errors")
                .and_then(value_number)
                .unwrap_or(0.0);
            let has_probe_error = map
                .get("last_probe_error")
                .and_then(Value::as_str)
                .is_some_and(|err| !err.is_empty());
            if map.get("count").is_some_and(value_equals_zero)
                && probe_errors <= 0.0
                && !has_probe_error
            {
                add_reason(
                    &mut checks,
                    "scan returned count=0 with ok=true (possible fake-OK when I2C API is absent)"
                        .to_string(),
                );
            }
        }
    }

    if command == "get-pstate-freq-range" {
        if let Value::Array(items) = output {
            for item in items {
                let Some(map) = item.as_object() else {
                    continue;
                };
                let max_core = map
                    .get("max_core_mhz")
                    .and_then(value_number)
                    .unwrap_or(0.0);
                let memory_clock_supported = map
                    .get("memory_clock_supported")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let min_mem_zero = map.get("min_memory_mhz").is_some_and(value_equals_zero);
                let max_mem_zero = map.get("max_memory_mhz").is_some_and(value_equals_zero);
                if memory_clock_supported && max_core > 0.0 && min_mem_zero && max_mem_zero {
                    add_reason(
                        &mut checks,
                        "memory clock range reported supported but decoded as 0/0 \
                         (N/A hidden as zero)"
                            .to_string(),
                    );
                    break;
                }
            }
        }
    }

    if command == "get-public-temp-limit" {
        if let Value::Object(map) = output {
            if map.values().all(value_is_empty) {
                add_reason(
                    &mut checks,
                    "all temperature-limit fields null/empty (INFO returned no entries?)"
                        .to_string(),
                );
            }
        }
    }

    if command == "get-dnotifier" {
        if let Value::Object(map) = output {
            if let Some(Value::Array(levels)) = map.get("levels") {
                for level in levels {
                    let Some(level_map) = level.as_object() else {
                        continue;
                    };
                    let active = matches!(level_map.get("active"), Some(Value::Bool(true)));
                    let watts_null = matches!(level_map.get("watts"), None | Some(Value::Null));
                    let is_d1_unlimited = match level_map.get("level") {
                        Some(Value::String(text)) => matches!(
                            text.trim().to_ascii_uppercase().as_str(),
                            "D1" | "1" | "UNLIMITED"
                        ),
                        Some(Value::Number(number)) => number.as_u64() == Some(1),
                        _ => false,
                    };
                    // D1 is the Unlimited level: a null cap is its documented
                    // semantics (only D2..D5 carry finite caps). Flagging it
                    // turns a healthy mobile table into a false SUSPICIOUS.
                    if active && watts_null && !is_d1_unlimited {
                        let level_name = match level_map.get("level") {
                            Some(v) if python_truthy(v) => python_display_value(v),
                            _ => "?".to_string(),
                        };
                        add_reason(
                            &mut checks,
                            format!(
                                "active D-Notifier level {level_name} reports null watts \
                                 (unpopulated D-Notifier cap table)"
                            ),
                        );
                        break;
                    }
                }
            }
        }
    }

    if command == "get-thermal-channels" {
        if let Value::Object(map) = output {
            if let Some(Value::Object(views)) = map.get("register_views") {
                if let Some(hotspot) = views
                    .get("blackwell_hotspot_register_c")
                    .and_then(value_number)
                {
                    let mut gpu_avg: Option<f64> = None;
                    if let Some(Value::Array(primary)) = map.get("primary") {
                        for item in primary {
                            let Some(primary_map) = item.as_object() else {
                                continue;
                            };
                            if matches!(primary_map.get("type"), Some(Value::String(t)) if t == "GPU_AVG")
                            {
                                gpu_avg = primary_map.get("temp_c").and_then(value_number);
                                break;
                            }
                        }
                    }
                    if (hotspot - 17.0).abs() < 1e-9 {
                        add_reason(
                            &mut checks,
                            "blackwell_hotspot_register_c=17 C matches poison decode of \
                             0xBADF1100 (0x1100 / 256)"
                                .to_string(),
                        );
                    } else if let Some(avg) = gpu_avg {
                        if hotspot < avg {
                            let hotspot_text = views
                                .get("blackwell_hotspot_register_c")
                                .map(python_display_value)
                                .unwrap_or_else(|| hotspot.to_string());
                            add_reason(
                                &mut checks,
                                format!(
                                    "blackwell_hotspot_register_c={hotspot_text} C below GPU_AVG \
                                     {} C (possible poison/wrong decode)",
                                    format_python_g(avg)
                                ),
                            );
                        }
                    }
                }
            }
        }
    }

    if command == "get-perf-policies" {
        if let Value::Object(map) = output {
            let decrease = map.get("decrease_reasons");
            let bits_zero = match decrease {
                Some(Value::Object(decrease_map)) => {
                    decrease_map.get("bits").is_some_and(value_equals_zero)
                }
                Some(other) => parse_int_value(Some(other)) == Some(0),
                None => false,
            };
            if bits_zero
                && doctor_reports_missing_interface(
                    doctor_interfaces,
                    "GetPerfDecreaseInfo",
                    "0x7F7F4600",
                )
            {
                add_reason(
                    &mut checks,
                    "decrease_reasons bits=0 fabricated while doctor reports \
                     NvAPI_GPU_GetPerfDecreaseInfo (0x7F7F4600) QI NULL"
                        .to_string(),
                );
            }
        }
    }

    checks
}

fn py_json_arch(value: Option<&Value>) -> String {
    use super::util::py_json_dumps_default;
    value
        .map(py_json_dumps_default)
        .unwrap_or_else(|| "null".to_string())
}
