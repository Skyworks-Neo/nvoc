//! Small JSON/Python-compatibility helpers shared by the audit heuristics.

use serde_json::Value;

/// Python truthiness for JSON values (`bool(value)`).
pub(crate) fn python_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|v| v != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// Python `str(value)` for JSON values (None for null).
pub(crate) fn python_display_value(value: &Value) -> String {
    match value {
        Value::Null => "None".to_string(),
        Value::Bool(true) => "True".to_string(),
        Value::Bool(false) => "False".to_string(),
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Array(_) | Value::Object(_) => {
            serde_json::to_string(value).unwrap_or_else(|_| value.to_string())
        }
    }
}

/// Python `str(value)` for an optional JSON value (missing -> "None").
pub(crate) fn python_display_opt_value(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => "None".to_string(),
        Some(v) => python_display_value(v),
    }
}

/// Python `repr(value)` for an optional JSON value (used in baseline diffs).
pub(crate) fn python_repr_opt_value(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => "None".to_string(),
        Some(Value::Bool(true)) => "True".to_string(),
        Some(Value::Bool(false)) => "False".to_string(),
        Some(Value::String(s)) => format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'")),
        Some(Value::Number(n)) => n.to_string(),
        Some(v) => serde_json::to_string(v).unwrap_or_else(|_| v.to_string()),
    }
}

/// Python `bool` equality-style empty check (`null`, `""`, `[]`, `{}`).
pub(crate) fn value_is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(s) => s.is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
        _ => false,
    }
}

/// Numeric JSON value as `f64` (booleans excluded by serde_json typing).
pub(crate) fn value_number(value: &Value) -> Option<f64> {
    value.as_f64()
}

/// Map lookup that normalizes JSON `null` to `None` (Python `.get()`).
pub(crate) fn get_opt(map: &serde_json::Map<String, Value>, key: &str) -> Option<Value> {
    match map.get(key) {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.clone()),
    }
}

/// `_parse_int` from the Python runner: integers, or strings with base-0/hex
/// prefixes. Floats/booleans return `None`.
pub(crate) fn parse_int_value(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(n) => n.as_i64().or_else(|| n.as_u64().map(|v| v as i64)),
        Value::String(s) => parse_int_str(s),
        _ => None,
    }
}

fn parse_int_str(text: &str) -> Option<i64> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (negative, rest) = if let Some(rest) = trimmed.strip_prefix('-') {
        (true, rest)
    } else if let Some(rest) = trimmed.strip_prefix('+') {
        (false, rest)
    } else {
        (false, trimmed)
    };
    let lower = rest.to_ascii_lowercase();
    let parsed = if let Some(hex) = lower.strip_prefix("0x") {
        i64::from_str_radix(hex, 16).ok()
    } else if let Some(oct) = lower.strip_prefix("0o") {
        i64::from_str_radix(oct, 8).ok()
    } else if let Some(bin) = lower.strip_prefix("0b") {
        i64::from_str_radix(bin, 2).ok()
    } else {
        rest.parse::<i64>().ok()
    }?;
    Some(if negative { -parsed } else { parsed })
}

/// Truncate to `limit` characters without adding a marker.
pub(crate) fn truncate_chars(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    text.chars().take(limit).collect()
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn has_word_boundary_before(text: &str, byte_idx: usize) -> bool {
    match text[..byte_idx].chars().next_back() {
        None => true,
        Some(ch) => !is_word_char(ch),
    }
}

fn has_word_boundary_after(text: &str, byte_idx: usize) -> bool {
    match text[byte_idx..].chars().next() {
        None => true,
        Some(ch) => !is_word_char(ch),
    }
}

fn matches_5001_w(text: &str, start: usize) -> bool {
    let bytes = text.as_bytes();
    let mut idx = start + 4;
    if text[idx..].starts_with(".0") {
        idx += 2;
    }
    while idx < bytes.len() {
        let ch = text[idx..].chars().next().expect("char boundary");
        if !ch.is_whitespace() {
            break;
        }
        idx += ch.len_utf8();
    }
    if !text[idx..].starts_with('W') {
        return false;
    }
    has_word_boundary_after(text, idx + 1)
}

fn string_contains_sentinel(text: &str) -> bool {
    if text.chars().count() > 200 {
        return false;
    }
    for (start, matched) in text.match_indices("5001") {
        if has_word_boundary_before(text, start) && matches_5001_w(text, start) {
            return true;
        }
        let _ = matched;
    }
    for (start, _) in text.match_indices("5001000") {
        let end = start + 7;
        if has_word_boundary_before(text, start) && has_word_boundary_after(text, end) {
            return true;
        }
    }
    false
}

/// True when a path/key names an index, mask, bit, channel or selector count
/// rather than a measured value. Numeric sentinel literals in these positions
/// (e.g. VFE `entries[853].index = 1001`, `mask_bits[999] = 1001`) are
/// legitimate identifiers, not unbounded power sentinels.
fn path_is_index_like(path: &str, key: &str) -> bool {
    let key_lower = key.to_ascii_lowercase();
    if matches!(
        key_lower.as_str(),
        "index"
            | "mask_bits"
            | "mask"
            | "bit"
            | "bits"
            | "channel"
            | "channel_num"
            | "selector"
            | "policy_index"
            | "device"
            | "device_slot"
            | "rail_index"
            | "count"
            | "type_raw"
            | "entry_type"
    ) || key_lower.ends_with("_index")
        || key_lower.contains("mask_bits")
    {
        return true;
    }
    let path_lower = path.to_ascii_lowercase();
    path_lower.contains("mask_bits[")
        || path_lower.ends_with(".index")
        || path_lower.ends_with("_index")
}

/// True when a field/path explicitly names a power/watt limit surface.
/// Sentinel magnitudes (`5001000`, `5001`, `1001000`, `1001`) are only
/// meaningful in this context; the same literals are common indices and bit
/// positions elsewhere (VFE equations, clock/frequency tables).
fn path_has_power_token(path: &str, key: &str) -> bool {
    let mut haystack = String::with_capacity(path.len() + key.len() + 1);
    haystack.push_str(path);
    haystack.push(' ');
    haystack.push_str(key);
    let lower = haystack.to_ascii_lowercase();
    lower
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .any(|token| {
            matches!(
                token,
                "power"
                    | "watt"
                    | "watts"
                    | "mw"
                    | "milliwatt"
                    | "milliwatts"
                    | "tgp"
                    | "tdp"
                    | "ceiling"
                    | "dnotify"
                    | "dnotifier"
                    | "ocp"
                    | "w"
            )
        })
}

/// Numeric unbounded sentinel check (5001000 mW / 5001 W / 1001000 mW /
/// 1001 W), scoped to power/watt field context and excluding index/mask
/// fields. Callers pass `probe_power_context` when the probe itself is a
/// power-family command or its command name names power.
pub(crate) fn number_is_sentinel(
    value: &Value,
    path: &str,
    key: &str,
    probe_power_context: bool,
) -> bool {
    let Some(n) = value_number(value) else {
        return false;
    };
    if path_is_index_like(path, key) {
        return false;
    }
    if !(probe_power_context || path_has_power_token(path, key)) {
        return false;
    }
    n == 5001000.0 || n == 5001.0 || n == 1001000.0 || n == 1001.0
}

/// True when a string value looks like a serialized unbounded sentinel.
pub(crate) fn value_is_sentinel_string(value: &Value) -> bool {
    match value {
        Value::String(s) if !s.trim().is_empty() => string_contains_sentinel(s),
        _ => false,
    }
}

/// True when a key holds human-readable diagnostic/annotation text rather
/// than a measured field. Sentinel wording inside notes/reasons/hints must not
/// be reported as a suspicious measured value.
pub(crate) fn key_is_descriptive(key: &str) -> bool {
    let key_lower = key.to_ascii_lowercase();
    key_lower == "note"
        || key_lower.ends_with("_note")
        || matches!(
            key_lower.as_str(),
            "reason" | "hint" | "message" | "description"
        )
}

/// True when a JSON value equals `0` in Python comparison terms.
pub(crate) fn value_equals_zero(value: &Value) -> bool {
    match value {
        Value::Number(n) => n.as_f64() == Some(0.0),
        Value::Bool(b) => !*b,
        _ => false,
    }
}

/// Python `json.dumps(value, ensure_ascii=False)` (default separators).
pub(crate) fn py_json_dumps_default(value: &Value) -> String {
    match value {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => serde_json::to_string(s).unwrap_or_else(|_| format!("\"{s}\"")),
        Value::Array(items) => {
            let inner: Vec<String> = items.iter().map(py_json_dumps_default).collect();
            format!("[{}]", inner.join(", "))
        }
        Value::Object(map) => {
            let inner: Vec<String> = map
                .iter()
                .map(|(key, val)| {
                    format!(
                        "{}: {}",
                        serde_json::to_string(key).unwrap_or_else(|_| format!("\"{key}\"")),
                        py_json_dumps_default(val)
                    )
                })
                .collect();
            format!("{{{}}}", inner.join(", "))
        }
    }
}

/// Format a timeout/float the way Python's `str(float)` / `{value:g}` does
/// for the common audit values.
pub(crate) fn format_timeout_g(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e16 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// Format a float using Python's `format(value, "g")` for temperature values.
pub(crate) fn format_python_g(value: f64) -> String {
    if value == 0.0 {
        return "0".to_string();
    }
    if value.fract() == 0.0 && value.abs() < 1e6 {
        return format!("{}", value as i64);
    }
    format!("{value}")
}

/// Format an f64 like Python's `str()` (keeps `.0` for integral floats).
pub(crate) fn python_float_str(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e16 {
        format!("{value:.1}")
    } else {
        format!("{value}")
    }
}
