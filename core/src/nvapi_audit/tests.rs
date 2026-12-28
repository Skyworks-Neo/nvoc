//! Synthetic-fixture tests for the native NVAPI compatibility audit.

use super::heuristics::*;
use super::process::*;
use super::render::*;
use super::windows_events::{WindowsGpuEvent, WindowsGpuEventSource};
use super::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn probe(id: &str) -> &'static ProbeCatalogEntry {
    find_probe(id).unwrap_or_else(|| panic!("missing catalog probe {id}"))
}

fn run_result(output: Value, rc: i32, ok: bool, error: Option<&str>) -> RunResult {
    let payload = json!({
        "backend": "nvapi",
        "function": "test",
        "ok": ok,
        "results": [{
            "backend": "nvapi",
            "error": error,
            "gpu_id": 1,
            "ok": ok,
            "output": output,
        }],
        "warnings": [],
    });
    RunResult {
        rc: Some(rc),
        stdout: payload.to_string(),
        stderr: String::new(),
        elapsed_ms: 1,
        timed_out: false,
        spawn_error: None,
    }
}

fn raw_result(stdout: &str, rc: i32, stderr: &str, timed_out: bool) -> RunResult {
    RunResult {
        rc: Some(rc),
        stdout: stdout.to_string(),
        stderr: stderr.to_string(),
        elapsed_ms: 1,
        timed_out,
        spawn_error: None,
    }
}

fn evaluate(probe: &ProbeCatalogEntry, rr: &RunResult) -> ProbeRecord {
    evaluate_probe(probe, rr, &[], &[], 30.0, None)
}

// ---------------------------------------------------------------------------
// Catalog and safety
// ---------------------------------------------------------------------------

#[test]
fn catalog_counts_and_disjointness() {
    let stats = catalog_stats();
    assert_eq!(stats.probe_count, 63);
    assert_eq!(stats.probe_command_count, 59);
    assert_eq!(stats.mutating_count, 88);
    assert_eq!(stats.mutating_command_count, 88);
    assert_eq!(catalog().len(), 63);
    assert_eq!(mutating_catalog().len(), 88);
    assert_eq!(FAMILIES.len(), 8);
    assert_eq!(VERDICTS.len(), 8);

    let ids: std::collections::BTreeSet<&str> =
        catalog().iter().map(|entry| entry.id.as_str()).collect();
    assert_eq!(ids.len(), 63, "probe ids must be unique");

    let mut mutating_commands: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    for entry in mutating_catalog() {
        assert_eq!(entry.mode, "mutating");
        assert!(!entry.executed);
        assert_eq!(entry.risk, entry.risk_note);
        assert!(
            is_mutating_command_name(&entry.command),
            "{}",
            entry.command
        );
        assert!(mutating_commands.insert(entry.command.as_str()));
    }
    let mut backends = std::collections::BTreeMap::new();
    for entry in catalog() {
        assert_eq!(entry.mode, "read-only", "{}", entry.id);
        assert!(FAMILIES.contains(&entry.family.as_str()), "{}", entry.id);
        assert!(
            matches!(entry.backend.as_str(), "nvapi" | "nvml" | "none"),
            "{}",
            entry.id
        );
        *backends.entry(entry.backend.as_str()).or_insert(0usize) += 1;
        assert!(!mutating_commands.contains(entry.command.as_str()));
        assert!(!is_mutating_command_name(&entry.command));
        if !entry.notes.is_empty() {
            assert_eq!(entry.notes_basis, CATALOG_NOTES_BASIS);
        }
        assert_probe_allowed(entry, &entry.args)
            .unwrap_or_else(|err| panic!("probe {} refused: {err}", entry.id));
        let argv = build_argv("nvoc-cli", "0xF0100", entry, &entry.args).unwrap();
        assert_eq!(argv[0], "nvoc-cli");
        assert_eq!(&argv[1..3], ["-O", "json"]);
        assert!(!argv.iter().any(|arg| arg == "--force"));
    }
    assert_eq!(backends.get("nvapi"), Some(&53));
    assert_eq!(backends.get("nvml"), Some(&7));
    assert_eq!(backends.get("none"), Some(&3));
    let no_gpu: Vec<&str> = catalog()
        .iter()
        .filter(|entry| !entry.needs_gpu)
        .map(|entry| entry.id.as_str())
        .collect();
    assert_eq!(
        no_gpu,
        [
            "meta.doctor",
            "meta.list",
            "meta.diff-vbios",
            "info.get-gpu-list"
        ]
    );
}

const AUDIT_PROBE_SHAPES_FIXTURE: &str =
    include_str!("../../tests/fixtures/linux-620-rtx2080ti-audit-shapes.json");

#[test]
fn catalog_fields_match_captured_probe_shapes() {
    let fixture: Value =
        serde_json::from_str(AUDIT_PROBE_SHAPES_FIXTURE).expect("captured shape fixture JSON");
    assert_eq!(fixture["schema"], "nvoc.audit-probe-shapes/v1");
    let captured = fixture["probes"]
        .as_object()
        .expect("fixture probes object");
    assert_eq!(
        captured.len(),
        47,
        "captured probe-shape fixture should cover every successful probe with fields"
    );

    let mut confirmed_fields = 0usize;
    for (id, shape) in captured {
        let entry = find_probe(id).unwrap_or_else(|| panic!("fixture has unknown probe {id}"));
        let keys: std::collections::BTreeSet<&str> = shape["output_keys"]
            .as_array()
            .unwrap_or_else(|| panic!("{id}: output_keys array"))
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .unwrap_or_else(|| panic!("{id}: output_keys must be strings"))
            })
            .collect();
        let conditional: std::collections::BTreeSet<&str> = shape["conditional_fields"]
            .as_array()
            .unwrap_or_else(|| panic!("{id}: conditional_fields array"))
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .unwrap_or_else(|| panic!("{id}: conditional_fields must be strings"))
            })
            .collect();

        for field in &entry.fields {
            let root = field.split('.').next().unwrap_or(field);
            if keys.contains(root) {
                confirmed_fields += 1;
            } else {
                assert!(
                    conditional.contains(field.as_str()),
                    "probe {id}: catalog field {field} is neither in the captured output \
                     shape nor marked conditional in {AUDIT_PROBE_SHAPES_FIXTURE:?}"
                );
            }
        }
        for field in &conditional {
            assert!(
                entry.fields.iter().any(|declared| declared == field),
                "probe {id}: fixture conditional field {field} is no longer declared by the catalog"
            );
            let root = field.split('.').next().unwrap_or(field);
            assert!(
                !keys.contains(root),
                "probe {id}: field {field} is both observed and marked conditional"
            );
        }
    }
    assert!(
        confirmed_fields >= 200,
        "captured shapes should confirm the catalog fields (got {confirmed_fields})"
    );
}

/// Exact field-list pins for catalog probes with declared `fields` that are
/// not present in the captured 2080 Ti fixture. Bidirectional `assert_eq!`
/// keeps accidental catalog field renames/additions visible; the coverage
/// test below ensures no probe with fields can fall through both mechanisms.
const UNCAPTURED_PROBE_FIELD_PINS: &[(&str, &[&str])] = &[
    (
        "meta.diff-vbios",
        &[
            "left_len",
            "right_len",
            "common_prefix_len",
            "common_suffix_len",
            "runs_total",
        ],
    ),
    (
        "info.get-vbios",
        &[
            "version",
            "checksums_ok",
            "image_len",
            "image_cap",
            "requested_image_cap",
            "driver_capped",
            "warnings",
            "image_readout_scope",
            "image_chain",
            "image_cap_note",
            "security_flags",
            "security_decoded",
            "oem_info",
            "mxm_version",
            "status_string",
            "status_string_raw",
            "status_string_note",
            "status_string_known_sentinel",
        ],
    ),
    ("info.get-vbios-override", &["error", "adapters"]),
    (
        "info.get-edid",
        &["display_id", "bytes", "edid_hex", "interpreted"],
    ),
    (
        "info.get-i2c",
        &["bytes", "data", "count", "responding", "addresses"],
    ),
    ("info.get-i2c-scan", &["count", "responding", "addresses"]),
    (
        "perf.get-framerate-limit",
        &[
            "supported",
            "status_code",
            "status_name",
            "fps",
            "drs_setting_id",
            "unset",
            "note",
        ],
    ),
    (
        "perf.profile-show",
        &[
            "schema_version",
            "kind",
            "name",
            "created_utc",
            "updated_utc",
            "note",
            "gpu",
            "domains",
            "baseline",
            "validation",
        ],
    ),
    ("perf.profile-diff", &["profile", "domains"]),
];

#[test]
fn catalog_fields_pin_uncaptured_probes_and_cover_every_probe() {
    let fixture: Value =
        serde_json::from_str(AUDIT_PROBE_SHAPES_FIXTURE).expect("captured shape fixture JSON");
    let captured = fixture["probes"]
        .as_object()
        .expect("fixture probes object");
    let pinned: std::collections::BTreeSet<&str> = UNCAPTURED_PROBE_FIELD_PINS
        .iter()
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(
        pinned.len(),
        UNCAPTURED_PROBE_FIELD_PINS.len(),
        "uncaptured probe pins must have unique ids"
    );
    for (id, fields) in UNCAPTURED_PROBE_FIELD_PINS {
        let entry = find_probe(id).unwrap_or_else(|| panic!("pin has unknown probe {id}"));
        assert!(
            !fields.is_empty(),
            "pin for {id} must not be empty — captured probes belong in the fixture test"
        );
        assert!(
            !captured.contains_key(*id),
            "probe {id} is in the captured fixture; remove its reference pin"
        );
        assert_eq!(entry.fields, *fields, "probe {id}");
    }
    for entry in catalog() {
        if entry.fields.is_empty() {
            continue;
        }
        assert!(
            captured.contains_key(entry.id.as_str()) || pinned.contains(entry.id.as_str()),
            "probe {} declares fields but is covered by neither {AUDIT_PROBE_SHAPES_FIXTURE:?} nor UNCAPTURED_PROBE_FIELD_PINS",
            entry.id
        );
    }
}

#[test]
fn env_stripping_removes_all_nvoc_controls() {
    let stripped_names = [
        "NVOC_ALLOW_COUNTER_MEASURE",
        "NVOC_GB10_ALLOW_COUNTER_MEASURE",
        "NVOC_GB10_DISABLE_DIRECT_MEASURE",
        "NVOC_ALLOW_VFE_VAR0_WRITE",
        "NVOC_GB10_ALLOW_SOMETHING_ELSE",
        "NVOC_GB10_DISABLE_SOMETHING_ELSE",
        "NVOC_FREQ_ENUM_SWEEP",
        "NVOC_CLK_MASK_SEED",
        "NVOC_NVAPI_PATH",
        "NVOC_NVML_PATH",
        "NVOC_LINUX_VBIOS_ROOT",
        "NVOC_FUTURE_BEHAVIOR_CONTROL",
    ];
    let mut vars: Vec<(std::ffi::OsString, std::ffi::OsString)> = stripped_names
        .iter()
        .map(|name| (name.into(), "1".into()))
        .collect();
    vars.push(("NON_NVOC_KEEP_ME".into(), "keep".into()));
    vars.push(("PATH".into(), "/usr/bin".into()));
    let (env, stripped) = strip_nvoc_env(vars);
    let kept: HashMap<String, String> = env
        .into_iter()
        .map(|(key, value)| {
            (
                key.to_string_lossy().into_owned(),
                value.to_string_lossy().into_owned(),
            )
        })
        .collect();
    for name in stripped_names {
        assert!(!kept.contains_key(name), "{name} should be stripped");
        assert!(stripped.iter().any(|item| item == name));
    }
    assert_eq!(
        kept.get("NON_NVOC_KEEP_ME").map(String::as_str),
        Some("keep")
    );
    assert_eq!(kept.get("PATH").map(String::as_str), Some("/usr/bin"));
    assert!(!stripped.iter().any(|item| item == "NON_NVOC_KEEP_ME"));
    assert_eq!(stripped.len(), stripped_names.len());
    assert!(stripped.windows(2).all(|pair| pair[0] <= pair[1]));
    for name in DANGEROUS_ENV_EXACT {
        assert!(is_dangerous_env_key(name));
    }
    assert!(is_dangerous_env_key("NVOC_ANYTHING"));
    assert!(!is_dangerous_env_key("NON_NVOC"));
}

#[test]
fn safety_guard_rejects_unsafe_probes_and_flags() {
    let base = probe("info.get-uuid").clone();

    let mut mutating_mode = base.clone();
    mutating_mode.mode = "mutating".to_string();
    let err = assert_probe_allowed(&mutating_mode, &[]).unwrap_err();
    assert!(err.0.contains("refusing non-read-only probe mode"));

    let mut unknown = base.clone();
    unknown.command = "frobnicate".to_string();
    let err = assert_probe_allowed(&unknown, &[]).unwrap_err();
    assert!(err.0.contains("not in read-only whitelist"));

    let mut mutating_command = base.clone();
    mutating_command.command = "set-fan-speed".to_string();
    let err = assert_probe_allowed(&mutating_command, &[]).unwrap_err();
    assert!(err.0.contains("not in read-only whitelist"));

    let err = assert_probe_allowed(&base, &["--force".to_string()]).unwrap_err();
    assert!(err.0.contains("refusing forbidden flag '--force'"));
    let err = assert_probe_allowed(&base, &["--force=1".to_string()]).unwrap_err();
    assert!(err.0.contains("refusing forbidden flag '--force=1'"));
    let err = assert_probe_allowed(&base, &["bad\0arg".to_string()]).unwrap_err();
    assert!(err.0.contains("invalid argument"));

    assert!(is_mutating_command_name("set-pwr-cur-limit"));
    assert!(is_mutating_command_name("reset-power-limit"));
    assert!(is_mutating_command_name("sync-vfp-memory-pstate"));
    assert!(is_mutating_command_name("restart-display-driver"));
    assert!(is_mutating_command_name("clear-edid"));
    assert!(is_mutating_command_name("build-vbios-module"));
    assert!(is_mutating_command_name("oem-oc-scanner"));
    assert!(is_mutating_command_name("profile-apply"));
    assert!(is_mutating_command_name("profile-restore-last"));
    assert!(is_mutating_command_name("profile-capture-stock"));
    assert!(is_mutating_command_name("profile-export"));
    for allowed in [
        "get-info",
        "doctor",
        "list",
        "profile-show",
        "profile-list",
        "profile-diff",
        "diff-vbios",
    ] {
        assert!(!is_mutating_command_name(allowed), "{allowed}");
    }
}

#[test]
fn build_argv_matches_backend_and_gpu_shape() {
    let doctor = build_argv("cli", "0xGPU", probe("meta.doctor"), &[]).unwrap();
    assert_eq!(doctor, ["cli", "-O", "json", "doctor"]);

    let list = build_argv("cli", "0xGPU", probe("meta.list"), &[]).unwrap();
    assert_eq!(list, ["cli", "-O", "json", "list"]);

    let gpu_list = build_argv("cli", "0xGPU", probe("info.get-gpu-list"), &[]).unwrap();
    assert_eq!(gpu_list, ["cli", "-O", "json", "--nvapi", "get-gpu-list"]);

    let uuid = build_argv("cli", "0xGPU", probe("info.get-uuid"), &[]).unwrap();
    assert_eq!(
        uuid,
        ["cli", "-O", "json", "--nvapi", "-g", "0xGPU", "get-uuid"]
    );

    let vfp = build_argv(
        "cli",
        "0xGPU",
        probe("vfp.private-vftable-sys"),
        &["--domain".to_string(), "sys".to_string()],
    )
    .unwrap();
    assert_eq!(
        vfp,
        [
            "cli",
            "-O",
            "json",
            "--nvapi",
            "-g",
            "0xGPU",
            "get-private-vftable",
            "--domain",
            "sys"
        ]
    );

    let nvml_probe = catalog()
        .iter()
        .find(|entry| entry.backend == "nvml")
        .expect("nvml probe present");
    let nvml = build_argv("cli", "0xGPU", nvml_probe, &[]).unwrap();
    assert_eq!(&nvml[..4], ["cli", "-O", "json", "--nvml"]);

    let mut bad = probe("info.get-uuid").clone();
    bad.backend = "bogus".to_string();
    let err = build_argv("cli", "0xGPU", &bad, &[]).unwrap_err();
    assert!(err.0.contains("unknown backend"));
}

// ---------------------------------------------------------------------------
// Parsing, JSON null, envelope and selected fields
// ---------------------------------------------------------------------------

#[test]
fn parse_json_maybe_distinguishes_null_from_failure() {
    assert_eq!(parse_json_maybe("null"), Ok(Value::Null));
    assert_eq!(parse_json_maybe(" \n\tnull \n"), Ok(Value::Null));
    assert_eq!(parse_json_maybe(""), Err("empty stdout".to_string()));
    assert_eq!(parse_json_maybe(" \n\t"), Err("empty stdout".to_string()));
    let err = parse_json_maybe("{\"broken\":").unwrap_err();
    assert!(err.starts_with("JSON parse error"), "{err}");
    assert_eq!(parse_json_maybe("\"\"\n"), Ok(json!("")));
}

#[test]
fn raw_json_null_reaches_empty_output_path() {
    let read_only = probe("info.get-uuid");
    let record = evaluate(read_only, &raw_result("null\n", 0, "", false));
    assert_eq!(record.verdict, "EMPTY");
    assert_ne!(record.status, "non-json");
    assert_eq!(record.status, "ok (raw-json)");

    for id in [
        "clock.get-supported-legacy-application-freq",
        "voltage.get-legacy-gpc-rail-volt-range",
    ] {
        let entry = probe(id);
        let record = evaluate(entry, &raw_result("null", 0, "", false));
        assert_eq!(record.verdict, "SUSPICIOUS", "{id}");
        assert!(record.verdict_reason.contains("silent success"), "{id}");
    }

    let doctor_record = evaluate(probe("meta.doctor"), &raw_result("null", 0, "", false));
    assert_eq!(doctor_record.verdict, "ERROR");
    assert!(
        doctor_record
            .verdict_reason
            .contains("no interface entries")
    );
}

#[test]
fn silent_commands_empty_strings_and_raw_empty_are_suspicious() {
    for id in [
        "clock.get-supported-legacy-application-freq",
        "voltage.get-legacy-gpc-rail-volt-range",
    ] {
        let entry = probe(id);
        for stdout in ["", "  \n\t", "\"\"", "\"\"\n"] {
            let record = evaluate(entry, &raw_result(stdout, 0, "", false));
            assert_eq!(record.verdict, "SUSPICIOUS", "{id} {stdout:?}");
            assert!(record.verdict_reason.contains("silent success"));
        }
    }
    let normal = probe("info.get-uuid");
    let record = evaluate(normal, &raw_result("\"\"", 0, "", false));
    assert_eq!(record.verdict, "EMPTY");
    let record = evaluate(normal, &raw_result("", 0, "", false));
    assert_eq!(record.verdict, "ERROR");
}

#[test]
fn envelope_analysis_handles_single_result_and_raw_shapes() {
    let payload = json!({
        "ok": true,
        "results": [{
            "backend": "nvapi",
            "error": null,
            "gpu_id": 1,
            "ok": true,
            "output": {"value": 7},
        }],
        "warnings": [],
    });
    let env = analyze_envelope(&payload);
    assert!(env.envelope);
    assert_eq!(env.ok, Some(true));
    assert_eq!(env.result_ok, Some(true));
    assert_eq!(env.error_text, None);
    assert_eq!(env.output, json!({"value": 7}));
    assert_eq!(env.results_count, Some(1));

    let no_output = json!({
        "ok": true,
        "results": [{"backend": "nvapi", "ok": true, "a": 1, "error": null}],
    });
    let env = analyze_envelope(&no_output);
    assert_eq!(env.output, json!({"a": 1}));
    assert_eq!(env.results_count, Some(1));

    let raw = json!({"ok": false, "error": {"message": "boom"}, "x": 1});
    let env = analyze_envelope(&raw);
    assert!(!env.envelope);
    assert_eq!(env.ok, Some(false));
    assert_eq!(env.error_text.as_deref(), Some("boom"));
    assert_eq!(env.output, raw);
    assert_eq!(env.results_count, None);

    let array = json!([1, 2]);
    let env = analyze_envelope(&array);
    assert!(!env.envelope);
    assert_eq!(env.output, array);
}

#[test]
fn extract_selected_supports_fields_list_doctor_and_fallbacks() {
    let uuid = probe("info.get-uuid");
    let selected = extract_selected(uuid, &json!({"value": "abc", "extra": 1}));
    assert_eq!(selected["_top"]["value"], json!("abc"));
    assert_eq!(selected["_top"]["extra"], json!(1));

    let synthetic = ProbeCatalogEntry {
        id: "synthetic".to_string(),
        family: "info".to_string(),
        command: "some-cmd".to_string(),
        args: vec![],
        backend: "nvapi".to_string(),
        needs_gpu: true,
        mode: "read-only".to_string(),
        nvapi_api: String::new(),
        nvapi_id: None,
        sanity: String::new(),
        notes: String::new(),
        notes_basis: String::new(),
        fields: vec!["a".to_string(), "b".to_string()],
    };
    let selected = extract_selected(&synthetic, &json!({"a": null, "b": null, "c": 42}));
    assert!(selected.get("a").unwrap().is_null());
    assert!(selected.get("b").unwrap().is_null());
    assert_eq!(selected["_top"]["c"], json!(42));

    let selected = extract_selected(&synthetic, &json!({"a": {"b": 3}, "c": 1}));
    assert_eq!(selected["a"], json!({"b": 3}));
    assert_eq!(
        get_dotted_path(&json!({"a": {"b": 3}}), "a.b"),
        Some(&json!(3))
    );

    let list = extract_selected(
        probe("meta.list"),
        &json!({
            "groups": [
                {"group": "info", "commands": [{"name": "get-info"}, {"name": "get-uuid"}]},
                {"title": "power", "commands": []}
            ]
        }),
    );
    assert_eq!(list["group_count"], json!(2));
    assert_eq!(list["command_count"], json!(2));
    assert_eq!(list["group_names"], json!(["info", "power"]));

    let doctor = extract_selected(
        probe("meta.doctor"),
        &json!({"entries": [], "all_resolved": true, "interface_version": "1.0"}),
    );
    assert_eq!(doctor["entry_count"], json!(0));
    assert!(doctor.get("entries").is_none());

    let non_dict = extract_selected(uuid, &json!("raw"));
    assert_eq!(non_dict["_value"], json!("raw"));
}

#[test]
fn compact_value_truncates_strings_lists_and_dicts() {
    let long = "x".repeat(12);
    assert_eq!(compact_value(&json!(long), 5), json!("xxxxx..."));
    assert_eq!(compact_value(&json!({"a": 1}), 100), json!({"a": 1}));

    let list: Vec<Value> = (0..10).map(|idx| json!({"v": idx})).collect();
    let compact = compact_value(&Value::Array(list), 10);
    assert_eq!(compact["_list_len"], json!(10));
    assert_eq!(compact["_head"].as_array().unwrap().len(), 3);

    let mut map = serde_json::Map::new();
    for idx in 0..12 {
        map.insert(format!("k{idx:02}"), json!(idx));
    }
    let compact = compact_value(&Value::Object(map), 10);
    assert_eq!(compact["_keys_total"], json!(12));
    assert_eq!(compact.as_object().unwrap().len(), 9);
}

#[test]
fn pwr_cur_info_fields_extract_live_shape_and_notes_skip_null() {
    let pwr = probe("power.get-pwr-cur-info");
    assert_eq!(
        pwr.fields,
        [
            "control.compact_geometry",
            "control.values_order",
            "policies",
            "nvvdd_ocp",
            "msvdd_ocp",
            "resolved_tgp_row",
            "tgp_range"
        ]
    );
    let output = json!({
        "control": {
            "compact_geometry": true,
            "values": [5001000, 265000],
            "values_order": "positional: values[i] pairs with policies[i]",
        },
        "policies": [{"index": 2, "role": "power rail", "subtype": 10}],
        "nvvdd_ocp": null,
        "msvdd_ocp": null,
        "resolved_tgp_row": 11,
        "tgp_range": {"min_w": 100, "max_w": 175},
    });
    let selected = extract_selected(pwr, &output);
    assert_eq!(selected["control.compact_geometry"], json!(true));
    assert_eq!(
        selected["policies"],
        json!([{"index": 2, "role": "power rail", "subtype": 10}])
    );
    assert!(selected["nvvdd_ocp"].is_null());
    assert!(selected["msvdd_ocp"].is_null());
    assert!(selected.get("_top").is_none());

    let record = evaluate(pwr, &run_result(output, 0, true, None));
    assert_eq!(record.verdict, "OK");
    let notes = notes_for_md(&record);
    assert!(notes.contains("compact_geometry=true"), "{notes}");
    assert!(notes.contains("policies="), "{notes}");
    assert!(!notes.contains("nvvdd_ocp"), "{notes}");
    assert!(!notes.contains("msvdd_ocp"), "{notes}");
    assert!(!notes.contains("=null"), "{notes}");
}

// ---------------------------------------------------------------------------
// Doctor and error classification
// ---------------------------------------------------------------------------

#[test]
fn summarize_and_judge_doctor() {
    let non_object = summarize_doctor(&Value::Null);
    assert_eq!(non_object.entry_count, 0);
    assert_eq!(non_object.missing, ["<doctor output not a JSON object>"]);

    let base = json!({
        "all_resolved": true,
        "interface_version": "1.0",
        "load_error": null,
        "entries": [
            {"id": "0x1", "name": "NvAPI_A", "resolved": true},
            {"id": "0x2", "name": "NvAPI_B", "resolved": true},
        ],
    });
    let summary = summarize_doctor(&base);
    assert_eq!(summary.entry_count, 2);
    assert_eq!(summary.resolved_count, 2);
    assert_eq!(
        judge_doctor(&summary),
        ("OK".into(), "2/2 interfaces resolved".into())
    );

    let mut null_version = base.clone();
    null_version["interface_version"] = Value::Null;
    let summary = summarize_doctor(&null_version);
    let (verdict, reason) = judge_doctor(&summary);
    assert_eq!(verdict, "SUSPICIOUS");
    assert!(reason.contains("interface_version=null"), "{reason}");

    for all_resolved in [json!(false), Value::Null] {
        let mut payload = base.clone();
        payload["all_resolved"] = all_resolved;
        let (verdict, reason) = judge_doctor(&summarize_doctor(&payload));
        assert_eq!(verdict, "SUSPICIOUS");
        assert!(reason.contains("all_resolved"), "{reason}");
    }

    let mut partial = base.clone();
    partial["all_resolved"] = json!(false);
    partial["entries"][1]["resolved"] = json!(false);
    let summary = summarize_doctor(&partial);
    assert_eq!(summary.resolved_count, 1);
    assert_eq!(summary.missing, ["NvAPI_B (0x2)"]);
    let (verdict, reason) = judge_doctor(&summary);
    assert_eq!(verdict, "SUSPICIOUS");
    assert!(reason.contains("partial resolution"), "{reason}");

    let mut load_error = base.clone();
    load_error["load_error"] = json!("boom");
    let (verdict, reason) = judge_doctor(&summarize_doctor(&load_error));
    assert_eq!(verdict, "SUSPICIOUS");
    assert!(reason.contains("load_error: boom"), "{reason}");

    let mut zero = base.clone();
    zero["all_resolved"] = json!(false);
    for entry in zero["entries"].as_array_mut().unwrap() {
        entry["resolved"] = json!(false);
    }
    let (verdict, reason) = judge_doctor(&summarize_doctor(&zero));
    assert_eq!(verdict, "UNSUPPORTED");
    assert_eq!(reason, "0/2 interfaces resolved");

    let empty = summarize_doctor(&json!({"all_resolved": true, "interface_version": "1.0"}));
    assert_eq!(judge_doctor(&empty).0, "ERROR");
    let empty_entries = summarize_doctor(&json!({"entries": []}));
    assert_eq!(judge_doctor(&empty_entries).0, "ERROR");
}

#[test]
fn judge_doctor_recognizes_platform_aware_compat_ok() {
    // Windows 621.01 shape: legacy all_resolved=false because Linux-only
    // curated IDs are missing, but compat_ok=true (no platform drift).
    let payload = json!({
        "all_resolved": false,
        "interface_version": "r621_20 (driver 621.01)",
        "load_error": null,
        "platform": "windows",
        "compat_ok": true,
        "all_expected_resolved": true,
        "matrix_drift": false,
        "expected_missing": [],
        "entries": [
            {"id": "0x0150E828", "name": "NvAPI_Initialize", "resolved": true},
            {"id": "0xBF75A81E", "name": "NvAPI_SYS_GetDriverAndBranchVersionEx", "resolved": false}
        ],
    });
    let summary = summarize_doctor(&payload);
    assert_eq!(summary.platform.as_deref(), Some("windows"));
    assert_eq!(summary.compat_ok, Some(true));
    assert_eq!(summary.all_expected_resolved, Some(true));
    assert_eq!(summary.matrix_drift, Some(false));
    assert_eq!(summary.expected_missing, Some(vec![]));
    let (verdict, reason) = judge_doctor(&summary);
    assert_eq!(verdict, "OK", "{reason}");
    assert!(reason.contains("compat_ok=true"), "{reason}");
    assert!(!reason.contains("partial resolution"), "{reason}");

    // A load_error still overrides compat_ok.
    let mut with_load_error = payload.clone();
    with_load_error["load_error"] = json!("driver init failed");
    let (verdict, reason) = judge_doctor(&summarize_doctor(&with_load_error));
    assert_eq!(verdict, "SUSPICIOUS");
    assert!(reason.contains("load_error"), "{reason}");

    // compat_ok=false keeps the drift verdict and exposes both flags.
    let mut drift = payload.clone();
    drift["compat_ok"] = json!(false);
    drift["matrix_drift"] = json!(true);
    drift["expected_missing"] = json!(["NvAPI_GPU_GetIRQ (0xE4715417)"]);
    let (verdict, reason) = judge_doctor(&summarize_doctor(&drift));
    assert_eq!(verdict, "SUSPICIOUS");
    assert!(reason.contains("compat_ok=false"), "{reason}");
    assert!(reason.contains("matrix_drift=true"), "{reason}");

    let doctor = probe("meta.doctor");
    let record = evaluate(doctor, &raw_result(&payload.to_string(), 0, "", false));
    assert_eq!(record.verdict, "OK");
    assert_eq!(record.ok, Some(true));
    assert!(
        record.status.starts_with("compat_ok=true;"),
        "{}",
        record.status
    );
    assert_eq!(record.selected_fields["compat_ok"], json!(true));
    assert_eq!(record.selected_fields["platform"], json!("windows"));
}

#[test]
fn doctor_summary_preserves_matrix_summary_through_interfaces() {
    let payload = json!({
        "all_resolved": false,
        "interface_version": "r621_20 (driver 621.40)",
        "load_error": null,
        "platform": "windows",
        "compat_ok": true,
        "all_expected_resolved": true,
        "matrix_drift": false,
        "expected_missing": [],
        "matrix_summary": {
            "total": 688,
            "resolved": 683,
            "shim_total": 589,
            "shim_resolved": 589,
            "wrapped": 192,
            "unwrapped": 400,
            "linux_absent": 96,
            "linux_absent_resolved": 94,
            "unexpected_missing": [],
            "unexpected_present": [],
        },
        "entries": [
            {"id": "0xBF75A81E", "name": "NvAPI_SYS_GetDriverAndBranchVersionEx", "resolved": false}
        ],
    });
    let summary = summarize_doctor(&payload);
    let matrix = summary
        .matrix_summary
        .as_ref()
        .expect("matrix_summary parsed");
    assert_eq!(matrix["total"], json!(688));
    assert_eq!(matrix["shim_resolved"], json!(589));
    assert_eq!(
        summary.value_without_entries()["matrix_summary"]["linux_absent_resolved"],
        json!(94)
    );
    let interfaces = DoctorInterfaces::from_summary(Some(0), &summary);
    assert_eq!(interfaces.matrix_summary, summary.matrix_summary);
    assert_eq!(interfaces.summary().matrix_summary, summary.matrix_summary);
}

#[test]
fn judge_doctor_accepts_linux580_baseline_with_degraded_uuid_and_renders_fields() {
    let payload = json!({
        "all_resolved": false,
        "interface_version": "r582_69 (driver 580.173.02)",
        "interface_version_source": "NvAPI_SYS_GetDriverAndBranchVersionEx",
        "interface_version_warning": "NvAPI_GetInterfaceVersionString unavailable (-3)",
        "driver_version": "580.173.02",
        "build_branch": "r582_69",
        "load_error": null,
        "platform": "linux",
        "compat_ok": true,
        "all_expected_resolved": true,
        "matrix_drift": false,
        "expected_missing": [],
        "matrix_summary": {
            "total": 688,
            "resolved": 543,
            "shim_total": 543,
            "shim_resolved": 543,
            "wrapped": 192,
            "unwrapped": 400,
            "linux_absent": 96,
            "linux_absent_resolved": 0,
            "unexpected_missing": [],
            "unexpected_present": [],
            "matrix_baseline": "linux-580.173.02",
            "baseline_status": "matched",
            "baseline_expected": 547,
            "baseline_resolved": 547,
            "newer_surface_missing": ["NvAPI_Diag_GetDiagnosticData"],
            "degraded_missing": ["NvAPI_GPU_GetUUID"],
            "legacy_extra_expected": 4,
            "legacy_extra_resolved": 4,
            "legacy_extra_missing": [],
        },
        "entries": [
            {"id": "0x0150E828", "name": "NvAPI_Initialize", "resolved": true},
            {"id": "0xDC95673D", "name": "NvAPI_GPU_GetUUID", "resolved": false}
        ],
    });
    let summary = summarize_doctor(&payload);
    assert_eq!(summary.platform.as_deref(), Some("linux"));
    assert_eq!(
        summary
            .interface_version_source
            .as_ref()
            .and_then(Value::as_str),
        Some("NvAPI_SYS_GetDriverAndBranchVersionEx")
    );
    assert_eq!(
        summary.driver_version.as_ref().and_then(Value::as_str),
        Some("580.173.02")
    );
    assert_eq!(
        summary.build_branch.as_ref().and_then(Value::as_str),
        Some("r582_69")
    );
    assert_eq!(summary.matrix_baseline.as_deref(), Some("linux-580.173.02"));
    assert_eq!(summary.baseline_status.as_deref(), Some("matched"));
    let selected = summary.value_without_entries();
    assert_eq!(selected["driver_version"], json!("580.173.02"));
    assert_eq!(selected["matrix_baseline"], json!("linux-580.173.02"));
    assert_eq!(
        selected["matrix_summary"]["degraded_missing"],
        json!(["NvAPI_GPU_GetUUID"])
    );
    let (verdict, reason) = judge_doctor(&summary);
    assert_eq!(verdict, "OK", "{reason}");
    assert!(reason.contains("compat_ok=true"), "{reason}");

    let interfaces = DoctorInterfaces::from_summary(Some(0), &summary);
    let mut report = sample_report(Vec::new());
    report.doctor_interfaces = Some(interfaces);
    let markdown = render_markdown(&report);
    assert!(
        markdown.contains("- interface_version_source: `NvAPI_SYS_GetDriverAndBranchVersionEx`"),
        "{markdown}"
    );
    assert!(
        markdown.contains("- driver_version: `580.173.02` (build branch `r582_69`)"),
        "{markdown}"
    );
    assert!(
        markdown.contains("- matrix_baseline: `linux-580.173.02` (matched)"),
        "{markdown}"
    );
    assert!(
        markdown.contains("- matrix_summary.degraded_missing: `[\"NvAPI_GPU_GetUUID\"]`"),
        "{markdown}"
    );
}

#[test]
fn judge_doctor_accepts_linux620_70_turing_baseline_and_ignores_branch() {
    let payload = json!({
        "all_resolved": false,
        "interface_version": "r621_02 (driver 620.70.10)",
        "interface_version_source": "NvAPI_SYS_GetDriverAndBranchVersionEx",
        "interface_version_warning": null,
        "driver_version": "620.70.10",
        "build_branch": "r621_02",
        "load_error": null,
        "platform": "linux",
        "compat_ok": true,
        "all_expected_resolved": true,
        "matrix_drift": false,
        "expected_missing": [],
        "matrix_summary": {
            "total": 688,
            "resolved": 592,
            "shim_total": 592,
            "shim_resolved": 592,
            "wrapped": 192,
            "unwrapped": 400,
            "linux_absent": 96,
            "linux_absent_resolved": 0,
            "unexpected_missing": [],
            "unexpected_present": [],
            "matrix_baseline": "linux-620.70.10",
            "baseline_status": "matched",
            "baseline_expected": 596,
            "baseline_resolved": 596,
            "legacy_extra_expected": 4,
            "legacy_extra_resolved": 4,
            "legacy_extra_missing": [],
        },
        "entries": [
            {"id": "0x0150E828", "name": "NvAPI_Initialize", "resolved": true},
            {"id": "0x49D79D13", "name": "NvAPI_Unnamed_49D79D13", "resolved": true}
        ],
    });
    let summary = summarize_doctor(&payload);
    assert_eq!(summary.platform.as_deref(), Some("linux"));
    assert_eq!(
        summary.build_branch.as_ref().and_then(Value::as_str),
        Some("r621_02")
    );
    assert_eq!(summary.matrix_baseline.as_deref(), Some("linux-620.70.10"));
    assert_eq!(summary.baseline_status.as_deref(), Some("matched"));
    let (verdict, reason) = judge_doctor(&summary);
    assert_eq!(verdict, "OK", "{reason}");
    assert!(reason.contains("compat_ok=true"), "{reason}");

    // An unmatched 620.x patch level must fail closed even if the payload
    // claims compat_ok=true; the r621_02 branch does not rescue it.
    let mut unmatched = payload.clone();
    unmatched["driver_version"] = json!("620.70.11");
    unmatched["matrix_summary"]["matrix_baseline"] = json!("unmatched");
    unmatched["matrix_summary"]["baseline_status"] = json!("unmatched");
    let (verdict, reason) = judge_doctor(&summarize_doctor(&unmatched));
    assert_eq!(verdict, "SUSPICIOUS", "{reason}");
    assert!(reason.contains("baseline_status=unmatched"), "{reason}");
}

#[test]
fn judge_doctor_rejects_unverified_baseline_despite_compat_ok_true() {
    for status in ["unverified", "unmatched"] {
        let payload = json!({
            "all_resolved": false,
            "interface_version": "r611_20 (driver 610.74.01)",
            "load_error": null,
            "platform": "linux",
            "compat_ok": true,
            "all_expected_resolved": true,
            "matrix_drift": false,
            "expected_missing": [],
            "matrix_summary": {
                "matrix_baseline": status,
                "baseline_status": status,
                "baseline_expected": 0,
                "baseline_resolved": 0,
                "unexpected_missing": [],
                "unexpected_present": [],
            },
            "entries": [
                {"id": "0x0150E828", "name": "NvAPI_Initialize", "resolved": true}
            ],
        });
        let (verdict, reason) = judge_doctor(&summarize_doctor(&payload));
        assert_eq!(verdict, "SUSPICIOUS", "{status}: {reason}");
        assert!(
            reason.contains(&format!("baseline_status={status}")),
            "{status}: {reason}"
        );
    }
}

#[test]
fn judge_doctor_rejects_contradictory_compat_ok() {
    let coherent = json!({
        "all_resolved": false,
        "interface_version": "r621_20 (driver 621.01)",
        "load_error": null,
        "platform": "windows",
        "compat_ok": true,
        "all_expected_resolved": true,
        "matrix_drift": false,
        "expected_missing": [],
        "entries": [
            {"id": "0x0150E828", "name": "NvAPI_Initialize", "resolved": true},
            {"id": "0xBF75A81E", "name": "NvAPI_SYS_GetDriverAndBranchVersionEx", "resolved": false}
        ],
    });
    for (key, value) in [
        ("matrix_drift", json!(true)),
        ("all_expected_resolved", json!(false)),
        ("expected_missing", json!(["NvAPI_GPU_GetIRQ (0xE4715417)"])),
        ("interface_version", json!("")),
        ("load_error", json!("boom")),
    ] {
        let mut payload = coherent.clone();
        payload[key] = value;
        let (verdict, reason) = judge_doctor(&summarize_doctor(&payload));
        assert_ne!(verdict, "OK", "contradictory {key}: {reason}");
        assert_eq!(verdict, "SUSPICIOUS", "contradictory {key}: {reason}");
    }
}

#[test]
fn evaluate_doctor_payloads() {
    let doctor = probe("meta.doctor");
    let ok_payload = json!({
        "entries": [
            {"id": "0x1", "name": "NvAPI_A", "resolved": true},
            {"id": "0x2", "name": "NvAPI_B", "resolved": true},
        ],
        "all_resolved": true,
        "interface_version": "1.0",
        "load_error": null,
    });
    let record = evaluate(doctor, &raw_result(&ok_payload.to_string(), 0, "", false));
    assert_eq!(record.verdict, "OK");
    assert_eq!(record.ok, Some(true));
    assert!(record.doctor_summary.is_some());
    assert_eq!(record.selected_fields["entry_count"], json!(2));

    let mut null_version = ok_payload.clone();
    null_version["interface_version"] = Value::Null;
    let record = evaluate(doctor, &raw_result(&null_version.to_string(), 0, "", false));
    assert_eq!(record.verdict, "SUSPICIOUS");
    assert!(record.verdict_reason.contains("interface_version=null"));

    for payload in [
        json!({}),
        json!({"all_resolved": true, "interface_version": "1.0"}),
        json!({
            "entries": [],
            "all_resolved": true,
            "interface_version": "1.0",
        }),
    ] {
        let record = evaluate(doctor, &raw_result(&payload.to_string(), 0, "", false));
        assert_eq!(record.verdict, "ERROR");
        assert_eq!(record.ok, Some(false));
        assert!(record.verdict_reason.contains("no interface entries"));
    }

    let zero_payload = json!({
        "entries": [
            {"id": "0x1", "name": "NvAPI_A", "resolved": false},
            {"id": "0x2", "name": "NvAPI_B", "resolved": false},
        ],
        "all_resolved": false,
        "interface_version": "1.0",
        "load_error": null,
    });
    let record = evaluate(doctor, &raw_result(&zero_payload.to_string(), 1, "", false));
    assert_eq!(record.verdict, "UNSUPPORTED");
    assert_eq!(record.ok, Some(false));

    let partial_payload = json!({
        "entries": [
            {"id": "0x1", "name": "NvAPI_A", "resolved": true},
            {"id": "0x2", "name": "NvAPI_B", "resolved": false},
        ],
        "all_resolved": false,
        "interface_version": "1.0",
        "load_error": null,
    });
    let record = evaluate(
        doctor,
        &raw_result(&partial_payload.to_string(), 1, "", false),
    );
    assert_eq!(record.verdict, "SUSPICIOUS");
}

#[test]
fn classify_error_scoped_and_general_patterns() {
    let overvolt = probe("voltage.get-legacy-gpc-rail-overvolt-limit");
    let message =
        "P0 Core baseVoltage entry not found — GPU may not support pstate voltage control";
    assert_eq!(classify_error(overvolt, message).0, "UNSUPPORTED");
    let record = evaluate(overvolt, &run_result(Value::Null, 1, false, Some(message)));
    assert_eq!(record.verdict, "UNSUPPORTED");

    let profile = probe("perf.profile-show");
    let (verdict, reason) = classify_error(profile, "profile slot 'daily' not found");
    assert_eq!(verdict, "EMPTY");
    assert!(reason.contains("profile slot absent"));

    let generic = probe("info.get-uuid");
    assert_eq!(
        classify_error(generic, "NVAPI error: NVAPI_NO_IMPLEMENTATION (-3)").0,
        "UNSUPPORTED"
    );
    assert_eq!(classify_error(generic, "device closed").0, "ERROR");
    assert_eq!(
        classify_error(generic, "feature is not available on this GPU").0,
        "UNSUPPORTED"
    );
    assert_eq!(classify_error(generic, "n/a").0, "UNSUPPORTED");

    assert_eq!(
        short_status_from_error(
            Some("NVAPI error: NvAPI_GPU_X failed: NVAPI_NO_IMPLEMENTATION (-3)"),
            Some(1)
        ),
        "NVAPI_NO_IMPLEMENTATION (-3)"
    );
    assert_eq!(
        short_status_from_error(Some("NVAPI error: something bad"), Some(1)),
        "something bad"
    );
    assert_eq!(short_status_from_error(None, Some(1)), "rc=1");
    assert_eq!(short_status_from_error(None, Some(0)), "error");
    assert_eq!(short_status_from_error(None, None), "error");

    // Linux-only platform gate refusal on Windows -> UNSUPPORTED/linux-only.
    let vbios_payload = probe("info.get-vbios-payload-status");
    let linux_only_message = "linux vbios lane: Linux-only (GSP override payload + \
                              kernel-module patch lane; no Windows registry equivalent)";
    let (verdict, reason) = classify_error(vbios_payload, linux_only_message);
    assert_eq!(verdict, "UNSUPPORTED");
    assert!(reason.starts_with("linux-only:"), "{reason}");
    let record = evaluate(vbios_payload, &raw_result("", 1, linux_only_message, false));
    assert_eq!(record.verdict, "UNSUPPORTED");
    assert_eq!(record.status, "linux-only");
    assert_eq!(
        short_status_from_error(Some(linux_only_message), Some(1)),
        "linux-only"
    );

    // Real Linux failures (filesystem/parse) are not masked as linux-only.
    let real_linux_failure = "linux vbios lane: cannot list /proc/driver/nvidia/gpus: \
                              No such file or directory";
    let (verdict, _) = classify_error(vbios_payload, real_linux_failure);
    assert_eq!(verdict, "ERROR");
    let record = evaluate(vbios_payload, &raw_result("", 1, real_linux_failure, false));
    assert_eq!(record.verdict, "ERROR");
    assert_ne!(record.status, "linux-only");

    // Missing NVML function/symbol errors are capability refusals, not hard
    // errors.
    for message in [
        "NVML num_fans for GPU 1: FailedToLoadSymbol(\"missing\")",
        "function symbol failed to load: nvmlDeviceGetNumFans",
        "NVML violation_status Pwr: FunctionNotFound",
        "NVML Query Auto Boost Error: NotSupported",
    ] {
        assert_eq!(
            classify_error(generic, message).0,
            "UNSUPPORTED",
            "{message}"
        );
    }

    // H100/Linux 580 surface gaps: missing wrapped/unwrapped NVAPI interfaces
    // are QI NULL -> NVAPI_NO_IMPLEMENTATION (-3) / NOT_SUPPORTED (-104); the
    // no-ROM-BAR sysfs error is platform neutral. All are UNSUPPORTED, not
    // ERROR.
    let h100_580_missing: &[(&str, &str)] = &[
        (
            "info.get-display-list",
            "NVAPI error: NvAPI_GPU_GetConnectedDisplayIds failed: NVAPI_NO_IMPLEMENTATION (-3)",
        ),
        (
            "info.get-edid",
            "NVAPI error: NvAPI_GPU_GetEDID failed: NVAPI_NO_IMPLEMENTATION (-3)",
        ),
        (
            "info.get-i2c",
            "NVAPI error: NvAPI_I2CRead failed: NVAPI_NO_IMPLEMENTATION (-3)",
        ),
        (
            "perf.get-perf-policies",
            "NVAPI error: NvAPI_GPU_GetPerfDecreaseInfo failed: NVAPI_NOT_SUPPORTED (-104)",
        ),
        (
            "perf.get-framerate-limit",
            "NVAPI error: NvAPI_DRS_CreateSession failed: NVAPI_NO_IMPLEMENTATION (-3)",
        ),
        (
            "info.get-vbios",
            "linux vbios: 0000:98:00.0 exposes no option-ROM sysfs attribute \
             (no ROM BAR exposed: integrated/SoC GPU, platform or firmware restricted)",
        ),
    ];
    for (id, message) in h100_580_missing {
        let entry = probe(id);
        let (verdict, reason) = classify_error(entry, message);
        assert_eq!(verdict, "UNSUPPORTED", "{id}: {reason}");
        let record = evaluate(entry, &raw_result("", 1, message, false));
        assert_eq!(record.verdict, "UNSUPPORTED", "{id}");
    }
}

// ---------------------------------------------------------------------------
// Sanity heuristics
// ---------------------------------------------------------------------------

#[test]
fn deterministic_sanity_rules() {
    // D1 Unlimited legitimately has watts:null (live RTX 4060 Laptop:
    // D1 active/null, D2=55W, D3=40W, D4=33W, D5=10W). Only active finite
    // levels (D2..D5) with null caps indicate an unpopulated table.
    let dnotifier = run_sanity_checks(
        probe("power.get-dnotifier"),
        &json!({
            "active": "D1",
            "levels": [
                {"active": true, "level": "D1", "watts": null},
                {"active": false, "level": "D2", "watts": 0.0},
            ],
        }),
        None,
    );
    assert!(dnotifier.is_empty(), "{dnotifier:?}");
    let dnotifier_unpopulated = run_sanity_checks(
        probe("power.get-dnotifier"),
        &json!({
            "active": "D2",
            "levels": [
                {"active": false, "level": "D1", "watts": null},
                {"active": true, "level": "D2", "watts": null},
            ],
        }),
        None,
    );
    assert!(
        dnotifier_unpopulated
            .iter()
            .any(|check| check.contains("null watts")),
        "{dnotifier_unpopulated:?}"
    );

    // VoltDevices dword23 is an opaque driver-reported domain/rail reference
    // (now emitted as domain_ref/type_code), NOT a VoltRails rail_mask bit.
    // Values 4/18/5/19 outside mask 0x3 are legitimate, not suspicious.
    for devices in [
        json!([
            {"domain_ref": 4, "type_code": 0},
            {"domain_ref": 18, "type_code": 1},
            {"domain_ref": 5, "type_code": 2},
            {"domain_ref": 19, "type_code": 3},
        ]),
        json!([
            {"rail_index": 4},
            {"rail_index": 18},
            {"rail_index": 5},
            {"rail_index": 19},
        ]),
    ] {
        let checks = run_sanity_checks(
            probe("voltage.get-volt-rail-info"),
            &json!({
                "rail_mask": "0x00000003",
                "vrm_devices": devices,
            }),
            None,
        );
        assert!(checks.is_empty(), "{checks:?}");
    }

    let perf = probe("perf.get-perf-policies");
    let perf_output = json!({
        "decrease_reasons": {"bits": 0},
        "limit_flags": ["voltage-rel-limit"],
        "supported": ["power-limit"],
    });
    let doctor_missing = DoctorInterfaces {
        rc: Some(1),
        all_resolved: Some(json!(false)),
        interface_version: Some(json!("1.0")),
        load_error: None,
        entry_count: 1,
        resolved_count: 0,
        missing: vec!["NvAPI_GPU_GetPerfDecreaseInfo (mVolt+) (0x7F7F4600)".to_string()],
        entries: vec![DoctorEntry {
            id: Some(json!("0x7F7F4600")),
            name: Some(json!("NvAPI_GPU_GetPerfDecreaseInfo")),
            resolved: false,
        }],
        ..Default::default()
    };
    let checks = run_sanity_checks(perf, &perf_output, Some(&doctor_missing));
    assert!(
        checks
            .iter()
            .any(|check| check.contains("GetPerfDecreaseInfo"))
    );
    let doctor_resolved = DoctorInterfaces {
        resolved_count: 1,
        missing: vec![],
        entries: vec![DoctorEntry {
            id: Some(json!("0x7F7F4600")),
            name: Some(json!("NvAPI_GPU_GetPerfDecreaseInfo")),
            resolved: true,
        }],
        ..doctor_missing
    };
    let checks = run_sanity_checks(perf, &perf_output, Some(&doctor_resolved));
    assert!(
        !checks
            .iter()
            .any(|check| check.contains("GetPerfDecreaseInfo"))
    );

    let thermal = probe("thermal-fan.get-thermal-channels");
    let poison = run_sanity_checks(
        thermal,
        &json!({
            "primary": [{"type": "GPU_AVG", "temp_c": 45.5}],
            "register_views": {"blackwell_hotspot_register_c": 17},
        }),
        None,
    );
    assert!(poison.iter().any(|check| check.contains("0xBADF1100")));
    let below = run_sanity_checks(
        thermal,
        &json!({
            "primary": [{"type": "GPU_AVG", "temp_c": 45.5}],
            "register_views": {"blackwell_hotspot_register_c": 30},
        }),
        None,
    );
    assert!(below.iter().any(|check| check.contains("below GPU_AVG")));
    let healthy = run_sanity_checks(
        thermal,
        &json!({
            "primary": [{"type": "GPU_AVG", "temp_c": 45.5}],
            "register_views": {"blackwell_hotspot_register_c": 60},
        }),
        None,
    );
    assert!(healthy.is_empty());

    let public_temp = evaluate(
        probe("thermal-fan.get-public-temp-limit"),
        &run_result(
            json!({
                "min_temp_c": null,
                "max_temp_c": null,
                "default_temp_c": null,
                "curve": null,
            }),
            0,
            true,
            None,
        ),
    );
    assert_eq!(public_temp.verdict, "SUSPICIOUS");
    assert!(public_temp.verdict_reason.contains("temperature-limit"));
    assert!(
        !public_temp
            .verdict_reason
            .contains("only null/empty fields")
    );
}

#[test]
fn additional_sanity_rules_cover_sentinels_and_domains() {
    // Nested last_error + numeric/string sentinels + u32::MAX + tiny MHz.
    let checks = run_sanity_checks(
        probe("info.get-info"),
        &json!({
            "watt": 5001.0,
            "label": "limit 5001 W",
            "mask": 4294967295u64,
            "freq_mhz": 0.5,
            "nested": {"last_error": "NVAPI error: boom"},
        }),
        None,
    );
    assert!(
        checks
            .iter()
            .any(|check| check.contains("nested last_error"))
    );
    assert!(
        checks
            .iter()
            .any(|check| check.contains("unbounded sentinel"))
    );
    assert!(
        checks
            .iter()
            .any(|check| check.contains("u32::MAX sentinel"))
    );
    assert!(checks.iter().any(|check| check.contains("<1 MHz")));

    // power.get-power-command exposes the xOCD 0xFFFFFFFF lease sentinel as
    // value=u32::MAX with unset:true — documented, not an unclassified leak.
    let checks = run_sanity_checks(
        probe("power.get-power-command"),
        &json!({
            "channel": 0,
            "command": "request",
            "command_raw": 254,
            "value": 4294967295u64,
            "unset": true,
        }),
        None,
    );
    assert!(
        !checks
            .iter()
            .any(|check| check.contains("u32::MAX sentinel")),
        "{checks:?}"
    );

    // Unknown architecture decode.
    let checks = run_sanity_checks(
        probe("info.get-info"),
        &json!({"arch": {"Unknown": {"id": 432, "implementation": 11}}}),
        None,
    );
    assert!(checks.iter().any(|check| check.contains("Unknown")));

    // Status rail sum > 1.5x draw.
    let checks = run_sanity_checks(
        probe("info.get-status"),
        &json!({"power_rails_w": {"a": 20.0, "b": 20.0}, "power_draw_w": 18.0}),
        None,
    );
    assert!(
        checks
            .iter()
            .any(|check| check.contains("power_rails_w sum 40.00 W"))
    );
    let checks = run_sanity_checks(
        probe("info.get-status"),
        &json!({"power_rails_w": {"a": 10.0}, "power_draw_w": 18.0}),
        None,
    );
    assert!(checks.is_empty());
    // Fixed-slot payloads list every rail in power_rails_w but only the
    // declared total channel in power_rails_sum_w; the sanity check must use
    // the declared sum rather than flagging component/input detail rails.
    let checks = run_sanity_checks(
        probe("info.get-status"),
        &json!({
            "power_rails_w": {"InputNvvdd": 11.9, "InputTotalBoard": 29.9, "Output": 7.9},
            "power_rails_sum_w": 29.924,
            "power_draw_w": 34.388,
        }),
        None,
    );
    assert!(checks.is_empty(), "{checks:?}");
    let checks = run_sanity_checks(
        probe("info.get-status"),
        &json!({
            "power_rails_w": {"InputTotalBoard": 60.0},
            "power_rails_sum_w": 60.0,
            "power_draw_w": 20.0,
        }),
        None,
    );
    assert!(
        checks
            .iter()
            .any(|check| check.contains("power_rails_sum_w 60.00 W")),
        "{checks:?}"
    );
    // A declared sum of 0.0 is legitimate (total channel unreadable): the
    // detail-map re-sum must NOT kick in and fabricate a duplicate-rail hit.
    let checks = run_sanity_checks(
        probe("info.get-status"),
        &json!({
            "power_rails_w": {"a": 20.0, "b": 20.0},
            "power_rails_sum_w": 0.0,
            "power_draw_w": 20.0,
        }),
        None,
    );
    assert!(checks.is_empty(), "{checks:?}");
    // Older payloads without the declared key still get the map re-sum.
    let checks = run_sanity_checks(
        probe("info.get-status"),
        &json!({
            "power_rails_w": {"a": 20.0, "b": 20.0},
            "power_draw_w": 20.0,
        }),
        None,
    );
    assert!(
        checks
            .iter()
            .any(|check| check.contains("power_rails_w sum 40.00 W")),
        "{checks:?}"
    );

    // VBIOS payload null power_summary: silent null (no provenance) stays
    // flagged; a null with source or a dedicated power_summary note is the
    // normal unavailable/skipped path and must not be suspicious.
    let checks = run_sanity_checks(
        probe("info.get-vbios-payload-status"),
        &json!({"power_summary": null}),
        None,
    );
    assert!(checks.iter().any(|check| check.contains("power_summary")));
    let checks = run_sanity_checks(
        probe("info.get-vbios-payload-status"),
        &json!({
            "power_summary": null,
            "power_summary_source": "unavailable",
            "notes": [
                "power_summary unavailable in the requested root; host nvidia-smi fallback skipped because NVOC_LINUX_VBIOS_ROOT is not /"
            ],
        }),
        None,
    );
    assert!(checks.is_empty(), "{checks:?}");
    // An unrelated note must NOT count as power_summary provenance.
    let checks = run_sanity_checks(
        probe("info.get-vbios-payload-status"),
        &json!({
            "power_summary": null,
            "notes": ["no conf at /etc/modprobe.d/nvoc-vbios.conf"],
        }),
        None,
    );
    assert!(
        checks.iter().any(|check| check.contains("power_summary")),
        "{checks:?}"
    );
    // A dedicated power_summary note (without power_summary_source) still
    // documents why the summary is null.
    let checks = run_sanity_checks(
        probe("info.get-vbios-payload-status"),
        &json!({
            "power_summary": null,
            "notes": ["power_summary unavailable: nvidia-smi not installed"],
        }),
        None,
    );
    assert!(checks.is_empty(), "{checks:?}");

    // I2C scan count=0 is suspicious only for scan variants.
    let i2c_scan = probe("info.get-i2c-scan");
    let checks = run_sanity_checks(i2c_scan, &json!({"count": 0}), None);
    assert!(checks.iter().any(|check| check.contains("count=0")));
    let checks = run_sanity_checks(probe("info.get-i2c"), &json!({"count": 0}), None);
    assert!(checks.is_empty());

    // P-State memory range 0/0.
    let checks = run_sanity_checks(
        probe("clock.get-pstate-freq-range"),
        &json!([{
            "pstate": "P8",
            "max_core_mhz": 884,
            "min_memory_mhz": 0,
            "max_memory_mhz": 0,
        }]),
        None,
    );
    assert!(checks.iter().any(|check| check.contains("0/0")));
    // Explicitly unsupported memory domain is not suspicious; claimed
    // supported memory 0/0 still is.
    let checks = run_sanity_checks(
        probe("clock.get-pstate-freq-range"),
        &json!([{
            "pstate": "P0",
            "max_core_mhz": 1980,
            "min_memory_mhz": 0,
            "max_memory_mhz": 0,
            "memory_clock_supported": false,
            "memory_clock_error": "NVML P-State memory clock range: NotSupported",
        }]),
        None,
    );
    assert!(checks.is_empty(), "{checks:?}");
    let checks = run_sanity_checks(
        probe("clock.get-pstate-freq-range"),
        &json!([{
            "pstate": "P0",
            "max_core_mhz": 1980,
            "min_memory_mhz": 0,
            "max_memory_mhz": 0,
            "memory_clock_supported": true,
        }]),
        None,
    );
    assert!(checks.iter().any(|check| check.contains("0/0")));

    // Legacy fan policy all-zero raw + empty entries.
    let checks = run_sanity_checks(
        probe("thermal-fan.get-legacy-fan-policy"),
        &json!({"raw": "00000000", "entries": []}),
        None,
    );
    assert!(checks.iter().any(|check| check.contains("all-zero raw")));

    // Private VFT all-zero defaults with populated currents.
    let checks = run_sanity_checks(
        probe("vfp.get-private-vftable"),
        &json!({"points": [
            {"freq_default_mhz": 0, "freq_current_mhz": 1000},
            {"freq_default_mhz": null, "freq_current_mhz": 2000},
        ]}),
        None,
    );
    assert!(
        checks
            .iter()
            .any(|check| check.contains("freq_default_mhz=0"))
    );

    // Wrong domain mapping sys -> msd.
    let checks = run_sanity_checks(
        probe("vfp.private-vftable-sys"),
        &json!({"domain": "msd", "points": []}),
        None,
    );
    assert!(
        checks
            .iter()
            .any(|check| check.contains("wrong-domain mapping"))
    );
}

#[test]
fn capability_refusal_and_empty_response_rules() {
    let mode = probe("power.get-power-mode");
    let record = evaluate(
        mode,
        &run_result(
            json!({"supported": false, "last_error": null}),
            0,
            true,
            None,
        ),
    );
    assert_eq!(record.verdict, "UNSUPPORTED");
    assert_eq!(record.status, "ok (supported=false)");
    assert!(record.verdict_reason.contains("clean capability refusal"));

    let uuid = probe("info.get-uuid");
    let record = evaluate(
        uuid,
        &run_result(json!({"status_name": "NoImplementation"}), 0, true, None),
    );
    assert_eq!(record.verdict, "UNSUPPORTED");
    let record = evaluate(
        uuid,
        &run_result(json!({"status_code": -104}), 0, true, None),
    );
    assert_eq!(record.verdict, "UNSUPPORTED");

    // Positional domain supported:false without last_error is SUSPICIOUS.
    let status_domain = probe("vfp.freq-domain-status-domain0");
    let record = evaluate(
        status_domain,
        &run_result(json!({"supported": false}), 0, true, None),
    );
    assert_eq!(record.verdict, "SUSPICIOUS");
    assert!(record.verdict_reason.contains("positional domain"));
    let record = evaluate(
        status_domain,
        &run_result(
            json!({"supported": false, "last_error": "NotSupported"}),
            0,
            true,
            None,
        ),
    );
    assert_eq!(record.verdict, "UNSUPPORTED");

    let record = evaluate(uuid, &run_result(json!({}), 0, true, None));
    assert_eq!(record.verdict, "EMPTY");
    let record = evaluate(
        uuid,
        &run_result(json!({"a": null, "b": ""}), 0, true, None),
    );
    assert_eq!(record.verdict, "SUSPICIOUS");
    assert!(record.verdict_reason.contains("only null/empty fields"));
}

#[test]
fn evaluate_probe_handles_timeout_spawn_error_and_non_json() {
    let uuid = probe("info.get-uuid");

    let mut timeout = raw_result(
        "partial out\nNVRM: Xid (PCI:0000:01:00): 62\n",
        0,
        "PMU has halted\n",
        true,
    );
    timeout.rc = None;
    let record = evaluate_probe(
        uuid,
        &timeout,
        &["cli".to_string(), "get-uuid".to_string()],
        &[],
        30.0,
        None,
    );
    assert_eq!(record.verdict, "TIMEOUT");
    assert_eq!(record.status, "timeout");
    assert_eq!(record.ok, Some(false));
    assert_eq!(record.error.as_deref(), Some("timed out after 30s"));
    assert!(record.stdout_preview.contains("NVRM: Xid"));
    assert!(record.stderr_preview.contains("PMU has halted"));
    assert_eq!(record.invocation, ["cli", "get-uuid"]);
    let hits = extract_cli_xid_lines(&timeout.stdout, &timeout.stderr);
    assert_eq!(hits.len(), 2);

    let spawn_error = RunResult {
        rc: None,
        stdout: String::new(),
        stderr: "no such file".to_string(),
        elapsed_ms: 2,
        timed_out: false,
        spawn_error: Some("no such file".to_string()),
    };
    let record = evaluate(uuid, &spawn_error);
    assert_eq!(record.verdict, "ERROR");
    assert_eq!(record.status, "spawn-error");
    assert!(record.verdict_reason.contains("failed to spawn CLI"));

    let record = evaluate(uuid, &raw_result("not-json", 0, "", false));
    assert_eq!(record.verdict, "ERROR");
    assert_eq!(record.status, "non-json");
    assert_eq!(record.ok, None);
    assert!(record.verdict_reason.contains("not valid JSON"));

    let record = evaluate(uuid, &raw_result("", 1, "boom", false));
    assert_eq!(record.verdict, "ERROR");
    assert_eq!(record.status, "boom");
    assert_eq!(record.error.as_deref(), Some("boom"));

    let record = evaluate(
        uuid,
        &run_result(Value::Null, 1, false, Some("NVAPI_NO_IMPLEMENTATION (-3)")),
    );
    assert_eq!(record.verdict, "UNSUPPORTED");
    assert_eq!(record.status, "NVAPI_NO_IMPLEMENTATION (-3)");

    let record = evaluate(uuid, &run_result(json!("x"), 0, true, None));
    assert_eq!(record.verdict, "OK");
    assert_eq!(record.status, "ok");
    assert_eq!(record.ok, Some(true));
    assert_eq!(record.results_count, Some(1));
    assert_eq!(record.verdict_reason, "completed rc=0");
    assert_eq!(notes_for_md(&record), "value=\"x\"");

    let raw_ok = evaluate(uuid, &raw_result("{\"value\":\"x\"}", 0, "", false));
    assert_eq!(raw_ok.verdict, "OK");
    assert_eq!(raw_ok.status, "ok (raw-json)");
}

#[test]
fn xid_extraction_dedupes_truncates_and_counts() {
    let hits = extract_cli_xid_lines(
        "partial line\nNVRM: Xid (PCI:0000:01:00): 62, pid=1\n",
        "PMU has halted\nRESET_REQUIRED\nPMU has halted\n",
    );
    assert_eq!(hits.len(), 3);
    assert!(hits.iter().any(|hit| hit.contains("Xid")));
    assert!(hits.iter().any(|hit| hit.contains("PMU has halted")));
    assert!(hits.iter().any(|hit| hit.contains("RESET_REQUIRED")));

    let lines = extract_xid_lines("clean\n  Xid one  \nXid one\nXid two\n");
    assert_eq!(lines, ["Xid one", "Xid two"]);
    let long_line = format!("Xid {}", "x".repeat(700));
    let lines = extract_xid_lines(&long_line);
    assert_eq!(lines[0].chars().count(), 600);
}

// ---------------------------------------------------------------------------
// Process runner / timeout / Xid guard
// ---------------------------------------------------------------------------

static TEST_DIR_COUNTER: AtomicUsize = AtomicUsize::new(0);

struct TestDir(PathBuf);

impl TestDir {
    fn new(prefix: &str) -> Self {
        let id = TEST_DIR_COUNTER.fetch_add(1, Ordering::SeqCst);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "nvoc-audit-test-{prefix}-{}-{nanos}-{id}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn cmd_result(stdout: &str, rc: i32, stderr: &str) -> RunResult {
    RunResult {
        rc: Some(rc),
        stdout: stdout.to_string(),
        stderr: stderr.to_string(),
        elapsed_ms: 1,
        timed_out: false,
        spawn_error: None,
    }
}

type FakeHandler = Box<dyn Fn(&[String], &[(OsString, OsString)]) -> RunResult + Send + Sync>;

struct FakeExecutor {
    handler: FakeHandler,
}

impl FakeExecutor {
    fn new<F>(handler: F) -> Self
    where
        F: Fn(&[String], &[(OsString, OsString)]) -> RunResult + Send + Sync + 'static,
    {
        Self {
            handler: Box::new(handler),
        }
    }
}

impl ProcessExecutor for FakeExecutor {
    fn run(&self, argv: &[String], _timeout: Duration, env: &[(OsString, OsString)]) -> RunResult {
        (self.handler)(argv, env)
    }
}

#[cfg(unix)]
fn shell_env() -> Vec<(OsString, OsString)> {
    vec![(
        OsString::from("PATH"),
        std::env::var_os("PATH").unwrap_or_default(),
    )]
}

#[cfg(unix)]
#[test]
fn run_process_timeout_retains_partial_output() {
    let argv = vec![
        "sh".to_string(),
        "-c".to_string(),
        r#"printf 'partial out\nNVRM: Xid (PCI:0000:01:00): 62, pid=1\n'; printf 'PMU has halted\n' >&2; sleep 5"#
            .to_string(),
    ];
    let result = run_process(&argv, Duration::from_millis(300), &shell_env());
    assert!(result.timed_out);
    assert_eq!(result.rc, None);
    assert!(result.spawn_error.is_none());
    assert!(result.elapsed_ms < 3000, "elapsed {}", result.elapsed_ms);
    assert!(result.stdout.contains("partial out"), "{}", result.stdout);
    assert!(result.stdout.contains("NVRM: Xid"), "{}", result.stdout);
    assert!(
        result.stderr.contains("PMU has halted"),
        "{}",
        result.stderr
    );
    let hits = extract_cli_xid_lines(&result.stdout, &result.stderr);
    assert_eq!(hits.len(), 2);
    assert!(hits.iter().any(|hit| hit.contains("Xid")));
    assert!(hits.iter().any(|hit| hit.contains("PMU has halted")));
}

#[cfg(unix)]
#[test]
fn run_process_retains_partial_output_when_drain_times_out() {
    if !Path::new("/usr/bin/setsid").exists() && !Path::new("/bin/setsid").exists() {
        return;
    }
    let argv = vec![
        "sh".to_string(),
        "-c".to_string(),
        r#"setsid sleep 1 & printf 'drain out\nRESET_REQUIRED\n'; sleep 2"#.to_string(),
    ];
    let result = run_process_with_drain(
        &argv,
        Duration::from_millis(300),
        &shell_env(),
        Duration::from_millis(200),
    );
    assert!(result.timed_out);
    assert_eq!(result.rc, None);
    assert!(result.elapsed_ms < 1500, "elapsed {}", result.elapsed_ms);
    assert!(result.stdout.contains("drain out"), "{:?}", result.stdout);
    assert!(
        result.stdout.contains("RESET_REQUIRED"),
        "{:?}",
        result.stdout
    );
}

#[cfg(unix)]
#[test]
fn run_process_captures_rc_output_and_clears_env() {
    let argv = vec![
        "sh".to_string(),
        "-c".to_string(),
        r#"printf '{"ok":true}'; printf 'err-line' >&2; printf '%s|%s' "${KEEP-unset}" "${HOME-unset}" >&2; exit 3"#
            .to_string(),
    ];
    let mut env = shell_env();
    env.push((OsString::from("KEEP"), OsString::from("ok")));
    let result = run_process(&argv, Duration::from_secs(5), &env);
    assert!(!result.timed_out);
    assert_eq!(result.rc, Some(3));
    assert_eq!(result.stdout, "{\"ok\":true}");
    assert!(result.stderr.contains("err-line"));
    assert!(result.stderr.contains("ok|unset"), "{}", result.stderr);
}

#[test]
fn run_process_spawn_error_is_reported() {
    let argv = vec!["/definitely/not/a/real/nvoc-binary-xyz".to_string()];
    let result = run_process(&argv, Duration::from_secs(1), &[]);
    assert!(!result.timed_out);
    assert_eq!(result.rc, None);
    let err = result.spawn_error.expect("spawn error");
    assert!(!err.is_empty());
    assert_eq!(result.stderr, err);
}

#[test]
fn unhealthy_marker_detection_is_case_insensitive() {
    assert_eq!(
        find_unhealthy_marker("GPU requires a reset now"),
        Some("requires a reset".to_string())
    );
    assert_eq!(
        find_unhealthy_marker("NVIDIA-SMI has failed because of an error"),
        Some("NVIDIA-SMI has failed".to_string())
    );
    assert_eq!(
        find_unhealthy_marker("Couldn't communicate with the NVIDIA driver"),
        Some("Couldn't communicate".to_string())
    );
    assert_eq!(find_unhealthy_marker("all good, healthy"), None);
}

#[test]
fn check_gpu_health_detects_gpu_recovery_action_reset() {
    let exec = FakeExecutor::new(|argv, _env| {
        if argv.iter().any(|arg| arg.contains("gpu_recovery_action")) {
            cmd_result(
                "NVIDIA H200, GPU-0, 580.173.02, 96.00.cf.00.02, \
                 00000000:16:00.0, P0, 50, 107.00 W, 0, Reset",
                0,
                "",
            )
        } else if argv.iter().any(|arg| arg.contains("--query-gpu")) {
            panic!("legacy query must not run when primary query succeeds")
        } else {
            cmd_result("NVIDIA-SMI 580.173.02", 0, "")
        }
    });
    let health = check_gpu_health(&exec, &[]);
    assert!(!health.ok);
    assert_eq!(
        health.unhealthy_match.as_deref(),
        Some(
            "gpu_recovery_action=Reset (uuid=GPU-0, \
             pci_bus_id=00000000:16:00.0)"
        )
    );
    assert!(health.reason.contains("unhealthy GPU recovery action"));
    assert!(health.reason.contains("uuid=GPU-0"));
    assert!(health.reason.contains("pci_bus_id=00000000:16:00.0"));
    assert_eq!(
        health.devices[0]
            .get("gpu_recovery_action")
            .map(String::as_str),
        Some("Reset")
    );
}

#[test]
fn check_gpu_health_rejects_missing_or_empty_recovery_action() {
    for (case, stdout, expected_marker) in [
        (
            "missing",
            "NVIDIA H200, GPU-0, 580.173.02, 96.00.cf.00.02, \
             00000000:16:00.0, P0, 50, 107.00 W, 0",
            "gpu_recovery_action=<missing> (uuid=GPU-0, pci_bus_id=00000000:16:00.0)",
        ),
        (
            "empty",
            "NVIDIA H200, GPU-0, 580.173.02, 96.00.cf.00.02, \
             00000000:16:00.0, P0, 50, 107.00 W, 0, ",
            "gpu_recovery_action=<empty> (uuid=GPU-0, pci_bus_id=00000000:16:00.0)",
        ),
    ] {
        let exec = FakeExecutor::new(move |argv, _env| {
            if argv.iter().any(|arg| arg.contains("--query-gpu")) {
                assert!(
                    argv.iter().any(|arg| arg.contains("gpu_recovery_action")),
                    "primary query must not fall back"
                );
                cmd_result(stdout, 0, "")
            } else {
                cmd_result("NVIDIA-SMI 580.173.02", 0, "")
            }
        });
        let health = check_gpu_health(&exec, &[]);
        assert!(!health.ok, "{case}: {}", health.reason);
        assert_eq!(
            health.unhealthy_match.as_deref(),
            Some(expected_marker),
            "{case}"
        );
        assert!(
            health.reason.contains("missing or empty"),
            "{case}: {}",
            health.reason
        );
    }
}

#[test]
fn check_gpu_health_does_not_fall_back_on_non_field_failure() {
    let legacy_calls = Arc::new(AtomicUsize::new(0));
    let legacy_calls_clone = Arc::clone(&legacy_calls);
    let exec = FakeExecutor::new(move |argv, _env| {
        if argv.iter().any(|arg| arg.contains("gpu_recovery_action")) {
            cmd_result(
                "",
                1,
                "nvidia-smi: permission denied opening /dev/nvidiactl",
            )
        } else if argv.iter().any(|arg| arg.contains("--query-gpu")) {
            legacy_calls_clone.fetch_add(1, Ordering::SeqCst);
            cmd_result("unexpected legacy row", 0, "")
        } else {
            cmd_result("NVIDIA-SMI 580.173.02", 0, "")
        }
    });
    let health = check_gpu_health(&exec, &[]);
    assert!(!health.ok);
    assert_eq!(health.query_rc, Some(1));
    assert_eq!(legacy_calls.load(Ordering::SeqCst), 0);
    assert!(
        health.query_stderr.contains("permission denied"),
        "{}",
        health.query_stderr
    );
    assert!(
        health.reason.contains("permission denied"),
        "{}",
        health.reason
    );
}

#[test]
fn check_gpu_health_does_not_fall_back_on_primary_timeout() {
    let legacy_calls = Arc::new(AtomicUsize::new(0));
    let legacy_calls_clone = Arc::clone(&legacy_calls);
    let exec = FakeExecutor::new(move |argv, _env| {
        if argv.iter().any(|arg| arg.contains("gpu_recovery_action")) {
            RunResult {
                rc: None,
                stdout: String::new(),
                stderr: "timed out after 15s".to_string(),
                elapsed_ms: 15_000,
                timed_out: true,
                spawn_error: None,
            }
        } else if argv.iter().any(|arg| arg.contains("--query-gpu")) {
            legacy_calls_clone.fetch_add(1, Ordering::SeqCst);
            cmd_result("unexpected legacy row", 0, "")
        } else {
            cmd_result("NVIDIA-SMI 580.173.02", 0, "")
        }
    });
    let health = check_gpu_health(&exec, &[]);
    assert!(!health.ok);
    assert_eq!(health.query_rc, None);
    assert_eq!(legacy_calls.load(Ordering::SeqCst), 0);
    assert!(
        health.query_stderr.contains("timed out"),
        "{}",
        health.query_stderr
    );
    assert!(health.reason.contains("timed out"), "{}", health.reason);
}

#[test]
fn check_gpu_health_accepts_benign_bracketed_recovery_action() {
    for value in [
        "None",
        "none",
        "N/A",
        "n/a",
        "[N/A]",
        "[Not Supported]",
        "[not supported]",
        " Not Supported ",
        "(N/A)",
    ] {
        let stdout = format!(
            "NVIDIA H200, GPU-0, 580.173.02, 96.00.cf.00.02, \
             00000000:16:00.0, P0, 50, 107.00 W, 0, {value}"
        );
        let exec = FakeExecutor::new(move |argv, _env| {
            if argv.iter().any(|arg| arg.contains("gpu_recovery_action")) {
                cmd_result(&stdout, 0, "")
            } else if argv.iter().any(|arg| arg.contains("--query-gpu")) {
                panic!("legacy query must not run when primary query succeeds")
            } else {
                cmd_result("NVIDIA-SMI 580.173.02", 0, "")
            }
        });
        let health = check_gpu_health(&exec, &[]);
        assert!(health.ok, "value {value:?}: {}", health.reason);
        assert_eq!(health.unhealthy_match, None, "value {value:?}");
    }

    let exec = FakeExecutor::new(move |argv, _env| {
        if argv.iter().any(|arg| arg.contains("gpu_recovery_action")) {
            cmd_result(
                "NVIDIA H200, GPU-0, 580.173.02, 96.00.cf.00.02, \
                 00000000:16:00.0, P0, 50, 107.00 W, 0, [Reset]",
                0,
                "",
            )
        } else if argv.iter().any(|arg| arg.contains("--query-gpu")) {
            panic!("legacy query must not run when primary query succeeds")
        } else {
            cmd_result("NVIDIA-SMI 580.173.02", 0, "")
        }
    });
    let health = check_gpu_health(&exec, &[]);
    assert!(!health.ok);
    assert_eq!(
        health.unhealthy_match.as_deref(),
        Some(
            "gpu_recovery_action=Reset (uuid=GPU-0, \
             pci_bus_id=00000000:16:00.0)"
        )
    );
}

#[test]
fn check_gpu_health_falls_back_when_recovery_field_is_unsupported() {
    let legacy_calls = Arc::new(AtomicUsize::new(0));
    let legacy_calls_clone = Arc::clone(&legacy_calls);
    let exec = FakeExecutor::new(move |argv, _env| {
        if argv.iter().any(|arg| arg.contains("gpu_recovery_action")) {
            cmd_result(
                "",
                2,
                "Field 'gpu_recovery_action' is not a valid field to query.",
            )
        } else if argv.iter().any(|arg| arg.contains("--query-gpu")) {
            legacy_calls_clone.fetch_add(1, Ordering::SeqCst);
            cmd_result(
                "NVIDIA H100 80GB HBM3, GPU-0, 580.173.02, 96.00.74.00.01, \
                 00000000:98:00.0, P0, 40, 400.00 W, 50",
                0,
                "",
            )
        } else {
            cmd_result("NVIDIA-SMI 580.173.02", 0, "")
        }
    });
    let health = check_gpu_health(&exec, &[]);
    assert!(health.ok, "{}", health.reason);
    assert_eq!(health.query_rc, Some(0));
    assert_eq!(legacy_calls.load(Ordering::SeqCst), 1);
    assert_eq!(health.devices.len(), 1);
    assert!(!health.devices[0].contains_key("gpu_recovery_action"));
}

#[test]
fn xid_guard_initializes_scans_and_reports_errors() {
    let calls: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(Vec::new()));
    let calls_clone = Arc::clone(&calls);
    let exec = FakeExecutor::new(move |argv, _env| {
        calls_clone.lock().unwrap().push(argv.to_vec());
        if argv[0].ends_with("journalctl") {
            if argv.iter().any(|arg| arg == "--since") {
                cmd_result("NVRM: Xid (PCI:0000:01:00): 62, pid=1\n", 0, "")
            } else {
                cmd_result("clean baseline\n", 0, "")
            }
        } else {
            cmd_result("", 1, "unexpected")
        }
    });
    let mut guard = XidGuard::with_binaries(
        true,
        Some(PathBuf::from("/fake/journalctl")),
        None,
        Vec::new(),
    );
    guard.initialize(&exec).unwrap();
    assert_eq!(guard.backend, "journalctl");
    assert!(guard.baseline_hits.is_empty());
    let hits = guard.scan_since(Some(1234.9), &exec).unwrap();
    assert_eq!(hits, ["NVRM: Xid (PCI:0000:01:00): 62, pid=1"]);
    let recorded = calls.lock().unwrap().clone();
    assert_eq!(recorded.len(), 2);
    assert!(recorded[0].iter().any(|arg| arg == "-k"));
    assert!(!recorded[0].iter().any(|arg| arg == "--since"));
    assert!(recorded[1].iter().any(|arg| arg == "--since"));
    assert!(recorded[1].iter().any(|arg| arg == "@1234"));
}

#[test]
fn xid_guard_rejects_empty_journal_stdout_and_falls_back_or_fails_closed() {
    // Non-root journalctl -k -b can exit 0 with empty stdout and no stderr
    // (journal read permission is filtered silently). That must not be
    // accepted as a clean baseline.
    let calls = Arc::new(Mutex::new(Vec::<String>::new()));
    let calls_clone = Arc::clone(&calls);
    let fallback_exec = FakeExecutor::new(move |argv, _env| {
        let binary = argv.first().map(String::as_str).unwrap_or("");
        calls_clone.lock().unwrap().push(binary.to_string());
        if binary.ends_with("journalctl") {
            cmd_result("   \n", 0, "")
        } else if binary.ends_with("dmesg") {
            cmd_result("clean dmesg\n", 0, "")
        } else {
            cmd_result("", 1, "unexpected")
        }
    });
    let mut fallback = XidGuard::with_binaries(
        true,
        Some(PathBuf::from("/fake/journalctl")),
        Some(PathBuf::from("/fake/dmesg")),
        Vec::new(),
    );
    fallback.initialize(&fallback_exec).unwrap();
    assert_eq!(fallback.backend, "dmesg");
    assert!(fallback.baseline_hits.is_empty());
    assert_eq!(
        calls.lock().unwrap().as_slice(),
        ["/fake/journalctl", "/fake/dmesg"]
    );

    // Empty journal stdout + unreadable dmesg must fail closed, not report
    // a clean journalctl baseline.
    let denied_exec = FakeExecutor::new(|argv, _env| {
        if argv[0].ends_with("journalctl") {
            cmd_result("", 0, "")
        } else {
            cmd_result("", 1, "permission denied")
        }
    });
    let mut denied = XidGuard::with_binaries(
        true,
        Some(PathBuf::from("/fake/journalctl")),
        Some(PathBuf::from("/fake/dmesg")),
        Vec::new(),
    );
    let err = denied.initialize(&denied_exec).unwrap_err();
    assert!(err.contains("cannot read kernel log"), "{err}");
    assert!(err.contains("--no-xid-check"), "{err}");
    assert_ne!(denied.backend, "journalctl");
    assert_ne!(denied.backend, "dmesg");
}

#[test]
fn xid_guard_rejects_placeholder_kernel_log_payloads() {
    // journalctl's `-- No entries --` placeholder is rc 0 but is not a
    // readable kernel-log baseline; it must fall through to dmesg.
    let calls = Arc::new(Mutex::new(Vec::<String>::new()));
    let calls_clone = Arc::clone(&calls);
    let fallback_exec = FakeExecutor::new(move |argv, _env| {
        let binary = argv.first().map(String::as_str).unwrap_or("");
        calls_clone.lock().unwrap().push(binary.to_string());
        if binary.ends_with("journalctl") {
            cmd_result("-- No entries --\n", 0, "")
        } else if binary.ends_with("dmesg") {
            cmd_result("clean dmesg\n", 0, "")
        } else {
            cmd_result("", 1, "unexpected")
        }
    });
    let mut fallback = XidGuard::with_binaries(
        true,
        Some(PathBuf::from("/fake/journalctl")),
        Some(PathBuf::from("/fake/dmesg")),
        Vec::new(),
    );
    fallback.initialize(&fallback_exec).unwrap();
    assert_eq!(fallback.backend, "dmesg");
    assert!(fallback.baseline_hits.is_empty());
    assert_eq!(
        calls.lock().unwrap().as_slice(),
        ["/fake/journalctl", "/fake/dmesg"]
    );

    // Case-insensitive/bracketed placeholders from both backends fail closed.
    let denied_exec = FakeExecutor::new(|argv, _env| {
        if argv[0].ends_with("journalctl") {
            cmd_result("[NO ENTRIES]\n", 0, "")
        } else if argv[0].ends_with("dmesg") {
            cmd_result("-- no entries found --\n", 0, "")
        } else {
            cmd_result("", 1, "unexpected")
        }
    });
    let mut denied = XidGuard::with_binaries(
        true,
        Some(PathBuf::from("/fake/journalctl")),
        Some(PathBuf::from("/fake/dmesg")),
        Vec::new(),
    );
    let err = denied.initialize(&denied_exec).unwrap_err();
    assert!(err.contains("cannot read kernel log"), "{err}");
    assert_eq!(denied.backend, "uninitialised");
}

#[test]
fn xid_guard_baseline_hit_dmesg_fallback_and_unavailable() {
    let baseline_exec = FakeExecutor::new(|argv, _env| {
        if argv[0].ends_with("journalctl") {
            cmd_result("kernel: Xid (PCI:0000:01:00): 62\nPMU has halted\n", 0, "")
        } else {
            cmd_result("", 1, "")
        }
    });
    let mut guard = XidGuard::with_binaries(
        true,
        Some(PathBuf::from("/fake/journalctl")),
        None,
        Vec::new(),
    );
    guard.initialize(&baseline_exec).unwrap();
    assert_eq!(guard.baseline_hits.len(), 2);
    assert!(guard.baseline_hits[0].contains("Xid"));

    let dmesg_calls = Arc::new(AtomicUsize::new(0));
    let dmesg_calls_clone = Arc::clone(&dmesg_calls);
    let dmesg_exec = FakeExecutor::new(move |argv, _env| {
        if argv[0].ends_with("journalctl") {
            cmd_result("", 1, "journal unavailable")
        } else if argv[0].ends_with("dmesg") {
            let call = dmesg_calls_clone.fetch_add(1, Ordering::SeqCst);
            if call == 0 {
                cmd_result("clean dmesg\n", 0, "")
            } else {
                cmd_result("RESET_REQUIRED\n", 0, "")
            }
        } else {
            cmd_result("", 1, "")
        }
    });
    let mut fallback = XidGuard::with_binaries(
        true,
        Some(PathBuf::from("/fake/journalctl")),
        Some(PathBuf::from("/fake/dmesg")),
        Vec::new(),
    );
    fallback.initialize(&dmesg_exec).unwrap();
    assert_eq!(fallback.backend, "dmesg");
    assert!(fallback.baseline_hits.is_empty());
    let hits = fallback.scan_since(None, &dmesg_exec).unwrap();
    assert_eq!(hits, ["RESET_REQUIRED"]);

    let mut unavailable = XidGuard::with_binaries(true, None, None, Vec::new());
    let err = unavailable.initialize(&dmesg_exec).unwrap_err();
    assert!(err.contains("cannot read kernel log"));
    assert!(err.contains("--no-xid-check"));

    let disabled_exec = FakeExecutor::new(|_argv, _env| panic!("disabled guard must not run"));
    let mut disabled = XidGuard::with_binaries(false, None, None, Vec::new());
    disabled.initialize(&disabled_exec).unwrap();
    assert!(
        disabled
            .scan_since(None, &disabled_exec)
            .unwrap()
            .is_empty()
    );

    let scan_error_calls = Arc::new(AtomicUsize::new(0));
    let scan_error_calls_clone = Arc::clone(&scan_error_calls);
    let scan_error_exec = FakeExecutor::new(move |_argv, _env| {
        let call = scan_error_calls_clone.fetch_add(1, Ordering::SeqCst);
        if call == 0 {
            cmd_result("clean\n", 0, "")
        } else {
            cmd_result("", 1, "permission denied")
        }
    });
    let mut scan_error_guard = XidGuard::with_binaries(
        true,
        Some(PathBuf::from("/fake/journalctl")),
        None,
        Vec::new(),
    );
    scan_error_guard.initialize(&scan_error_exec).unwrap();
    let err = scan_error_guard
        .scan_since(Some(1.0), &scan_error_exec)
        .unwrap_err();
    assert!(err.contains("journalctl scan failed: rc=1"), "{err}");
    assert!(err.contains("permission denied"), "{err}");
}

#[test]
fn xid_guard_windows_event_log_baseline_scan_and_target_filter() {
    let now_ms = super::windows_events::current_unix_millis();
    let source = FakeWindowsEvents::new(vec![
        windows_gpu_event(153, Some("100"), now_ms, "Restarting TDR occurred"),
        windows_gpu_event(13, Some("100"), now_ms, "Graphics FECS Exception"),
        windows_gpu_event(153, Some("200"), now_ms, "Reset TDR occurred on other GPU"),
    ]);
    let exec = FakeExecutor::new(|_argv, _env| panic!("Windows Event Log guard must not spawn"));
    let mut guard = XidGuard::with_binaries(true, None, None, Vec::new());
    guard.set_windows_event_source(Some(Arc::new(source.clone())));
    guard.set_target_gpu_id(Some(0x100));
    guard.initialize(&exec).unwrap();
    assert_eq!(guard.backend, "windows_event_log");
    assert!(guard.uses_windows_event_log());
    assert_eq!(guard.baseline_hits.len(), 2, "{:?}", guard.baseline_hits);
    assert!(guard.baseline_hits.iter().any(|line| line.contains("TDR")));
    assert!(guard.baseline_hits.iter().any(|line| line.contains("FECS")));
    assert!(
        guard
            .baseline_hits
            .iter()
            .all(|line| !line.contains("GPUID=200"))
    );

    let queries = source.queries.lock().unwrap().clone();
    assert_eq!(queries.len(), 1);
    assert_eq!(queries[0].1 - queries[0].0, 30_000);

    let since = (now_ms as f64) / 1000.0 - 1.0;
    let hits = guard.scan_since(Some(since), &exec).unwrap();
    assert_eq!(hits.len(), 2, "{hits:?}");
    let hits = guard.scan_since(None, &exec).unwrap();
    assert_eq!(hits.len(), 2, "{hits:?}");
    let queries = source.queries.lock().unwrap().clone();
    assert_eq!(queries.len(), 3);
    assert_eq!(queries[2].0, queries[0].0, "final scan starts at baseline");

    guard.set_target_gpu_id(Some(0x200));
    let refreshed = guard.refresh_windows_baseline().unwrap();
    assert_eq!(refreshed.len(), 1);
    assert!(refreshed[0].contains("GPUID=200"));
    assert_eq!(guard.baseline_hits.len(), 1);
}

#[test]
fn xid_guard_windows_event_log_unavailable_and_scan_error() {
    let exec = FakeExecutor::new(|_argv, _env| panic!("no process for Windows Event Log guard"));
    let mut failing = XidGuard::with_binaries(true, None, None, Vec::new());
    failing.set_windows_event_source(Some(Arc::new(FakeWindowsEvents::failing())));
    let err = failing.initialize(&exec).unwrap_err();
    assert!(err.contains("cannot read Windows Event Log"), "{err}");
    assert!(err.contains("--no-xid-check"), "{err}");

    struct FailAfterInit {
        calls: AtomicUsize,
    }
    impl WindowsGpuEventSource for FailAfterInit {
        fn query(&self, _start_ms: i128, _end_ms: i128) -> Option<Vec<WindowsGpuEvent>> {
            if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
                Some(Vec::new())
            } else {
                None
            }
        }
    }
    let mut guard = XidGuard::with_binaries(true, None, None, Vec::new());
    guard.set_windows_event_source(Some(Arc::new(FailAfterInit {
        calls: AtomicUsize::new(0),
    })));
    guard.initialize(&exec).unwrap();
    assert_eq!(guard.backend, "windows_event_log");
    let err = guard.scan_since(None, &exec).unwrap_err();
    assert!(err.contains("Windows Event Log query failed"), "{err}");
}

#[test]
fn run_uses_windows_event_log_guard_for_clean_run() {
    let dir = TestDir::new("run-win-event-clean");
    let mut options = meta_options(dir.path(), None);
    options.gpu = Some("0xF0100".to_string());
    let source = FakeWindowsEvents::new(Vec::new());
    let exec = FakeExecutor::new(|argv, _env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            return healthy_smi_reply(argv);
        }
        if first.ends_with("journalctl") || first.ends_with("dmesg") {
            panic!("Windows Event Log backend must not spawn journalctl/dmesg");
        }
        fake_cli_reply(argv)
    });
    let deps = super::AuditDeps {
        executor: &exec,
        journalctl: None,
        dmesg: None,
        windows_events: Some(Arc::new(source.clone())),
    };
    let outcome = run_with_deps(&options, &deps)
        .expect("clean windows guard run")
        .into_single();
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(outcome.run_status, "COMPLETED");
    let report = &outcome.report;
    assert!(report.runner.xid_check_enabled);
    assert_eq!(report.runner.xid_guard_backend, "windows_event_log");
    assert_eq!(
        report.runner.xid_guard_summary,
        "windows_event_log: baseline clean"
    );
    assert!(report.probes.iter().all(|record| record.verdict == "OK"
        && record.xid_check.checked
        && record.xid_check.backend.as_deref() == Some("windows_event_log")));
    assert!(report.xid_events.is_empty());
    assert!(!source.queries.lock().unwrap().is_empty());
}

#[test]
fn run_windows_event_log_guard_aborts_on_probe_tdr() {
    let dir = TestDir::new("run-win-event-tdr");
    let mut options = meta_options(dir.path(), None);
    options.gpu = Some("0xF0100".to_string());
    let source = FakeWindowsEvents::new(Vec::new());
    let source_for_exec = source.clone();
    let doctor_calls = Arc::new(AtomicUsize::new(0));
    let doctor_calls_clone = Arc::clone(&doctor_calls);
    let exec = FakeExecutor::new(move |argv, _env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            return healthy_smi_reply(argv);
        }
        if first.ends_with("journalctl") || first.ends_with("dmesg") {
            panic!("Windows Event Log backend must not spawn journalctl/dmesg");
        }
        if command_of(argv) == "doctor" && doctor_calls_clone.fetch_add(1, Ordering::SeqCst) == 1 {
            // Identity capture calls doctor first; the meta.doctor probe is
            // call #1 and is where the simulated TDR occurs.
            source_for_exec.push(windows_gpu_event(
                153,
                Some("100"),
                super::windows_events::current_unix_millis(),
                "Restarting TDR occurred on GPUID:100",
            ));
        }
        fake_cli_reply(argv)
    });
    let deps = super::AuditDeps {
        executor: &exec,
        journalctl: None,
        dmesg: None,
        windows_events: Some(Arc::new(source)),
    };
    let outcome = run_with_deps(&options, &deps)
        .expect("windows event abort report")
        .into_single();
    assert_eq!(outcome.exit_code, EXIT_ABORTED_XID);
    assert_eq!(outcome.run_status, "ABORTED_XID");
    let report = &outcome.report;
    assert_eq!(report.runner.xid_guard_backend, "windows_event_log");
    assert_eq!(
        report.runner.xid_guard_summary,
        "windows_event_log 1: GPU event hit after probe meta.doctor (1 lines)"
    );
    assert_eq!(report.probes[0].id, "meta.doctor");
    assert_eq!(report.probes[0].verdict, "ABORTED_XID");
    assert_eq!(
        report.probes[0].xid_check.backend.as_deref(),
        Some("windows_event_log")
    );
    assert_eq!(report.probes[0].xid_check.hits.len(), 1);
    assert!(
        report.probes[0].xid_check.hits[0].contains("nvlddmkm EventID=153 TDR GPUID=100"),
        "{:?}",
        report.probes[0].xid_check.hits
    );
    assert!(
        report.probes[0]
            .verdict_reason
            .starts_with("Windows GPU event (TDR/FECS) detected after probe:")
    );
    assert_eq!(report.xid_events.len(), 1);
    assert_eq!(report.xid_events[0].phase, "probe");
    assert_eq!(
        report.xid_events[0].probe_id.as_deref(),
        Some("meta.doctor")
    );
    assert_eq!(report.xid_events[0].source, "windows_event_log");
    assert_eq!(report.probes[1].verdict, "NOT_RUN");
    assert_eq!(
        report.abort_reason.as_deref(),
        Some("Windows GPU event (TDR/FECS) detected after probe meta.doctor")
    );
}

#[test]
fn run_windows_event_log_guard_binds_numeric_index_selector_to_selected_gpu() {
    let dir = TestDir::new("run-win-event-index");
    let mut options = meta_options(dir.path(), None);
    options.gpu = Some("1".to_string());
    let source = FakeWindowsEvents::new(vec![windows_gpu_event(
        153,
        Some("200"),
        super::windows_events::current_unix_millis(),
        "Restarting TDR occurred on GPUID:200",
    )]);
    let exec = FakeExecutor::new(|argv, _env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            if argv.iter().any(|arg| arg.contains("--query-gpu")) {
                return cmd_result(
                    "NVIDIA GPU0, GPU-0, 621.40, vbios0, 00000000:01:00.0, P8, 40, 20.00 W, 1, None\n\
                     NVIDIA GPU1, GPU-1, 621.40, vbios1, 00000000:02:00.0, P8, 40, 20.00 W, 2, None",
                    0,
                    "",
                );
            }
            return cmd_result("NVIDIA-SMI 621.40", 0, "");
        }
        if first.ends_with("journalctl") || first.ends_with("dmesg") {
            panic!("Windows Event Log backend must not spawn journalctl/dmesg");
        }
        if command_of(argv) == "get-gpu-list" {
            let payload = json!({
                "backend": "nvapi",
                "ok": true,
                "results": [
                    {
                        "ok": true,
                        "gpu_id": 0x100,
                        "output": {
                            "gpu_id": 0x100,
                            "gpu_id_hex": "0x100",
                            "name": "NVIDIA GPU0",
                            "uuid": "GPU-0",
                        },
                    },
                    {
                        "ok": true,
                        "gpu_id": 0x200,
                        "output": {
                            "gpu_id": 0x200,
                            "gpu_id_hex": "0x200",
                            "name": "NVIDIA GPU1",
                            "uuid": "GPU-1",
                        },
                    },
                ],
                "warnings": [],
            });
            return cmd_result(&payload.to_string(), 0, "");
        }
        fake_cli_reply(argv)
    });
    let deps = super::AuditDeps {
        executor: &exec,
        journalctl: None,
        dmesg: None,
        windows_events: Some(Arc::new(source)),
    };
    let outcome = run_with_deps(&options, &deps)
        .expect("windows index baseline abort report")
        .into_single();
    assert_eq!(outcome.exit_code, EXIT_ABORTED_XID);
    assert_eq!(outcome.run_status, "ABORTED_XID");
    let report = &outcome.report;
    assert_eq!(report.runner.xid_guard_backend, "windows_event_log");
    assert_eq!(
        report.runner.xid_guard_summary,
        "windows_event_log: baseline GPU event hit (1 lines)"
    );
    assert_eq!(report.xid_events.len(), 1);
    assert_eq!(report.xid_events[0].phase, "baseline");
    assert!(report.xid_events[0].line.contains("GPUID=200"));
    // Early baseline abort carries the selected card's identity, not health[0].
    assert_eq!(report.environment.gpu.selector, "0x200");
    assert_eq!(report.environment.gpu.name.as_deref(), Some("NVIDIA GPU1"));
    assert_eq!(
        report.environment.gpu.pci_bus_id.as_deref(),
        Some("00000000:02:00.0")
    );
    assert_eq!(report.environment.gpu.uuid.as_deref(), Some("GPU-1"));
}

#[test]
fn run_windows_event_log_guard_ignores_other_gpu_event_for_index_selector() {
    let dir = TestDir::new("run-win-event-index-other");
    let mut options = meta_options(dir.path(), None);
    options.gpu = Some("1".to_string());
    let source = FakeWindowsEvents::new(vec![windows_gpu_event(
        153,
        Some("100"),
        super::windows_events::current_unix_millis(),
        "Restarting TDR occurred on GPUID:100",
    )]);
    let exec = FakeExecutor::new(|argv, _env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            if argv.iter().any(|arg| arg.contains("--query-gpu")) {
                return cmd_result(
                    "NVIDIA GPU0, GPU-0, 621.40, vbios0, 00000000:01:00.0, P8, 40, 20.00 W, 1, None
                     NVIDIA GPU1, GPU-1, 621.40, vbios1, 00000000:02:00.0, P8, 40, 20.00 W, 2, None",
                    0,
                    "",
                );
            }
            return cmd_result("NVIDIA-SMI 621.40", 0, "");
        }
        if first.ends_with("journalctl") || first.ends_with("dmesg") {
            panic!("Windows Event Log backend must not spawn journalctl/dmesg");
        }
        if command_of(argv) == "get-gpu-list" {
            let payload = json!({
                "backend": "nvapi",
                "ok": true,
                "results": [
                    {
                        "ok": true,
                        "gpu_id": 0x200,
                        "output": {
                            "gpu_id": 0x200,
                            "gpu_id_hex": "0x200",
                            "name": "NVIDIA GPU1",
                            "uuid": "GPU-1",
                        },
                    },
                    {
                        "ok": true,
                        "gpu_id": 0x100,
                        "output": {
                            "gpu_id": 0x100,
                            "gpu_id_hex": "0x100",
                            "name": "NVIDIA GPU0",
                            "uuid": "GPU-0",
                        },
                    },
                ],
                "warnings": [],
            });
            return cmd_result(&payload.to_string(), 0, "");
        }
        fake_cli_reply(argv)
    });
    let deps = super::AuditDeps {
        executor: &exec,
        journalctl: None,
        dmesg: None,
        windows_events: Some(Arc::new(source)),
    };
    let outcome = run_with_deps(&options, &deps)
        .expect("windows index clean report")
        .into_single();
    assert_eq!(
        outcome.run_status, "COMPLETED",
        "{:?}",
        outcome.report.abort_reason
    );
    let report = &outcome.report;
    assert_eq!(report.runner.gpu_selector, "0x200");
    assert_eq!(
        report.runner.xid_guard_summary,
        "windows_event_log: baseline clean"
    );
    assert!(report.xid_events.is_empty());
}

#[test]
fn run_windows_multi_gpu_preflight_scan_covers_prior_card_runtime() {
    let dir = TestDir::new("run-win-multi-preflight-start");
    let mut options = meta_options(dir.path(), None);
    options.gpu = None;
    let source = FakeWindowsEvents::new(Vec::new());
    let source_handle = source.clone();
    let exec = FakeExecutor::new(|argv, _env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            return two_h100_smi_reply(argv);
        }
        if first.ends_with("journalctl") || first.ends_with("dmesg") {
            panic!("Windows Event Log backend must not spawn journalctl/dmesg");
        }
        match command_of(argv) {
            "get-gpu-list" => two_h100_gpu_list(),
            "get-info" => {
                // Widen card-1 runtime so a fresh per-card preflight start
                // would visibly lag behind the batch preflight start.
                std::thread::sleep(Duration::from_millis(25));
                let gpu_id = gpu_arg(argv)
                    .and_then(|raw| raw.strip_prefix("0x"))
                    .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                    .unwrap_or(0);
                ok_envelope(h100_info_output(gpu_id))
            }
            _ => fake_cli_reply(argv),
        }
    });
    let deps = super::AuditDeps {
        executor: &exec,
        journalctl: None,
        dmesg: None,
        windows_events: Some(Arc::new(source)),
    };
    let batch = run_with_deps(&options, &deps).expect("windows multi-GPU run");
    assert_eq!(
        batch.outcomes.len(),
        2,
        "{:?}",
        batch
            .outcomes
            .iter()
            .map(|outcome| (&outcome.run_status, &outcome.abort_reason))
            .collect::<Vec<_>>()
    );
    assert_eq!(batch.exit_code(), EXIT_OK);
    let queries = source_handle.queries.lock().unwrap().clone();
    // Query order per card: baseline refresh, preflight scan, 3 probes, final.
    assert_eq!(queries.len(), 13, "{queries:?}");
    assert_eq!(
        queries[8].0, queries[2].0,
        "card-2 preflight scan must start at the batch preflight timestamp: {queries:?}"
    );
}

#[test]
fn run_windows_event_log_guard_aborts_on_baseline_tdr() {
    let dir = TestDir::new("run-win-event-baseline");
    let mut options = meta_options(dir.path(), None);
    options.gpu = Some("0xF0100".to_string());
    let source = FakeWindowsEvents::new(vec![windows_gpu_event(
        153,
        Some("100"),
        super::windows_events::current_unix_millis(),
        "Restarting TDR occurred on GPUID:100",
    )]);
    let exec = FakeExecutor::new(|argv, _env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            panic!("CLI/health probes must not run after baseline Windows TDR event");
        }
        panic!("no process should run after baseline Windows TDR event: {argv:?}");
    });
    let deps = super::AuditDeps {
        executor: &exec,
        journalctl: None,
        dmesg: None,
        windows_events: Some(Arc::new(source)),
    };
    let outcome = run_with_deps(&options, &deps)
        .expect("windows baseline abort report")
        .into_single();
    assert_eq!(outcome.exit_code, EXIT_ABORTED_XID);
    assert_eq!(outcome.run_status, "ABORTED_XID");
    let report = &outcome.report;
    assert_eq!(report.runner.xid_guard_backend, "windows_event_log");
    assert_eq!(
        report.runner.xid_guard_summary,
        "windows_event_log: baseline GPU event hit (1 lines)"
    );
    assert_eq!(report.xid_events.len(), 1);
    assert_eq!(report.xid_events[0].phase, "baseline");
    assert_eq!(report.xid_events[0].source, "windows_event_log");
    assert_eq!(
        report.abort_reason.as_deref(),
        Some(
            "baseline Windows Event Log contains target-GPU TDR/FECS events; \
             refusing to probe until investigated"
        )
    );
    assert!(
        report
            .probes
            .iter()
            .all(|record| record.verdict == "NOT_RUN")
    );
}

// ---------------------------------------------------------------------------
// Compare, markdown and catalog listing
// ---------------------------------------------------------------------------

fn record_for(id: &str, verdict: &str, status: &str, reason: &str) -> ProbeRecord {
    let entry = probe(id);
    ProbeRecord {
        id: entry.id.clone(),
        family: entry.family.clone(),
        command: entry.command.clone(),
        args: entry.args.clone(),
        catalog_args: entry.args.clone(),
        mode: entry.mode.clone(),
        backend: entry.backend.clone(),
        needs_gpu: entry.needs_gpu,
        nvapi_api: entry.nvapi_api.clone(),
        nvapi_id: entry.nvapi_id.clone(),
        sanity: entry.sanity.clone(),
        notes: entry.notes.clone(),
        notes_basis: entry.notes_basis.clone(),
        invocation: vec![
            "nvoc-cli".to_string(),
            "-O".to_string(),
            "json".to_string(),
            entry.command.clone(),
        ],
        rc: Some(0),
        ok: Some(true),
        status: status.to_string(),
        error: None,
        selected_fields: json!({}),
        elapsed_ms: 1,
        timed_out: false,
        verdict: verdict.to_string(),
        verdict_reason: reason.to_string(),
        xid_check: XidCheck::default(),
        stdout_preview: String::new(),
        stderr_preview: String::new(),
        results_count: None,
        doctor_summary: None,
    }
}

fn sample_report(probes: Vec<ProbeRecord>) -> AuditReport {
    let count = probes.len();
    let mut family_counts = std::collections::BTreeMap::new();
    family_counts.insert(
        "info".to_string(),
        FamilyCount {
            total: count,
            executed: count,
            verdicts: std::collections::BTreeMap::from([("OK".to_string(), count)]),
        },
    );
    AuditReport {
        schema: SCHEMA_VERSION.to_string(),
        generated_at: "2026-01-01T00:00:00+00:00".to_string(),
        generated_at_utc: "2026-01-01T00:00:00+00:00".to_string(),
        tag: None,
        run_status: "COMPLETED".to_string(),
        abort_reason: None,
        exit_code: 0,
        gpu_slug: "gpu-test".to_string(),
        runner: RunnerInfo {
            script: "nvoc-cli".to_string(),
            cli: "nvoc-cli".to_string(),
            gpu_selector: "0xF0100".to_string(),
            requested_gpu_selector: Some("0xF0100".to_string()),
            gpu_selector_source: Some("explicit-id".to_string()),
            timeout_s: 30.0,
            out_dir: ".".to_string(),
            only_family: None,
            xid_check_enabled: true,
            xid_guard_backend: "journalctl".to_string(),
            xid_guard_summary: "journalctl: baseline clean".to_string(),
            env_vars_stripped: Vec::new(),
            never_pass_flags: vec!["--force".to_string()],
            skip_identity: false,
            read_only_whitelist_commands: 59,
            mutating_commands_catalogued: 88,
            catalog_notes_basis: CATALOG_NOTES_BASIS.to_string(),
        },
        environment: EnvironmentInfo {
            date: "2026-01-01T00:00:00+00:00".to_string(),
            date_utc: "2026-01-01T00:00:00+00:00".to_string(),
            hostname: "host".to_string(),
            uname: "Linux test".to_string(),
            platform: "Linux-test".to_string(),
            kernel: "6.0".to_string(),
            driver_version: Some("620.0".to_string()),
            gpu: EnvironmentGpu {
                selector: "0xF0100".to_string(),
                slug: "gpu-test".to_string(),
                gpu_id: Some("0xF0100".to_string()),
                name: Some("Test GPU".to_string()),
                codename: Some("GB20B".to_string()),
                arch: None,
                bios_version: None,
                gpu_type: None,
                system_type: None,
                driver_version: Some("620.0".to_string()),
                pci_bus_id: None,
                uuid: None,
            },
            nvidia_smi: Some(NvidiaSmiReport {
                health: HealthReport {
                    ok: true,
                    reason: "healthy".to_string(),
                    plain_rc: Some(0),
                    query_rc: Some(0),
                    unhealthy_match: None,
                    devices: Vec::new(),
                    plain_output_excerpt: String::new(),
                    plain_stderr: String::new(),
                    query_stderr: String::new(),
                },
                devices: Vec::new(),
            }),
            get_info: None,
            doctor: None,
            identity_skipped: false,
            captured_at: None,
            captured_at_utc: None,
            nvrm_version_file: None,
            post_run_health: None,
            gpu_inventory: Vec::new(),
        },
        doctor_interfaces: Some(DoctorInterfaces {
            rc: Some(1),
            all_resolved: Some(json!(false)),
            interface_version: None,
            load_error: None,
            entry_count: 17,
            resolved_count: 16,
            missing: vec!["NvAPI_Test (0x1)".to_string()],
            entries: Vec::new(),
            ..Default::default()
        }),
        summary: AuditSummary {
            total_probes: count,
            executed: count,
            not_run: 0,
            verdict_counts: VerdictCounts {
                ok: count,
                ..VerdictCounts::default()
            },
            family_counts,
            families_selected: vec!["info".to_string()],
            mutating_not_executed: 88,
            doctor_total: Some(17),
            doctor_resolved: Some(16),
            xid_events: 0,
        },
        probes,
        mutating_not_executed: mutating_catalog().to_vec(),
        xid_events: Vec::new(),
        compare: None,
        json_path: "out.json".to_string(),
        md_path: "out.md".to_string(),
    }
}

#[test]
fn markdown_renders_doctor_null_entry_count_and_tables() {
    let report = sample_report(vec![record_for(
        "info.get-uuid",
        "OK",
        "ok",
        "completed rc=0",
    )]);
    let markdown = render_markdown(&report);
    assert!(
        markdown.contains("- interface_version: `null`"),
        "{markdown}"
    );
    assert!(!markdown.contains("`None`"));
    assert!(
        markdown.contains("full 17-entry resolution table"),
        "{markdown}"
    );
    assert!(!markdown.contains("full 53-entry"));
    assert!(markdown.contains("## Environment"));
    assert!(markdown.contains("| GPU | Test GPU |"));
    assert!(markdown.contains("| CLI timeout (s) | 30.0 |"));
    assert!(markdown.contains("| Verdict OK | 1 |"));
    assert!(markdown.contains("| Doctor interfaces resolved | 16/17 |"));
    assert!(markdown.contains("| Mutating catalog entries (never executed) | 88 |"));
    assert!(markdown.contains("### info (1 probes)"));
    assert!(markdown.contains("| Command | NVAPI API / ID | rc | Status | Verdict | Notes |"));
    assert!(markdown.contains("## Mutating catalog - NOT executed"));
    assert!(markdown.contains("`set-fan-speed`"));
    assert!(markdown.contains("Never pass `--force`"));
    assert!(markdown.ends_with("\n"));
}

#[test]
fn compare_with_baseline_reports_changes_new_and_missing() {
    let current_probes = vec![
        record_for("info.get-uuid", "OK", "ok", "completed rc=0"),
        record_for("info.get-info", "OK", "ok", "completed rc=0"),
        record_for("info.get-gpu-list", "OK", "ok", "completed rc=0"),
    ];
    let mut report = sample_report(current_probes);
    let baseline = json!({
        "schema": SCHEMA_VERSION,
        "generated_at": "2025-01-01T00:00:00+00:00",
        "tag": "base",
        "run_status": "COMPLETED",
        "gpu_slug": "nvidia-gb10",
        "environment": {
            "driver_version": "619.0",
            "gpu": {
                "name": "NVIDIA GB10",
                "codename": "GB20B",
                "driver_version": "618.0",
            },
        },
        "probes": [
            {
                "id": "info.get-uuid",
                "command": "get-uuid",
                "verdict": "OK",
                "status": "ok",
                "verdict_reason": "completed rc=0",
            },
            {
                "id": "info.get-info",
                "command": "get-info",
                "verdict": "ERROR",
                "status": "boom",
                "verdict_reason": "boom",
            },
            {
                "id": "gone.probe",
                "command": "get-gone",
                "verdict": "EMPTY",
                "status": "empty",
                "verdict_reason": "empty",
            },
        ],
    });
    let comparison = compare_with_baseline(&baseline, "baseline.json", &report);
    assert_eq!(comparison.summary.baseline_probe_count, 3);
    assert_eq!(comparison.summary.current_probe_count, 3);
    assert_eq!(comparison.summary.compared, 2);
    assert_eq!(comparison.summary.identical, 1);
    assert_eq!(comparison.summary.changed, 1);
    assert_eq!(comparison.summary.new_probes, 1);
    assert_eq!(comparison.summary.missing_probes, 1);
    assert_eq!(comparison.baseline.driver_version, Some(json!("619.0")));
    assert_eq!(comparison.baseline.gpu_name, Some(json!("NVIDIA GB10")));
    assert_eq!(comparison.current.driver_version, Some(json!("620.0")));
    assert_eq!(comparison.changes.len(), 1);
    let change = &comparison.changes[0];
    assert_eq!(change.id, "info.get-info");
    assert_eq!(change.baseline_verdict, Some(json!("ERROR")));
    assert_eq!(change.current_verdict, Some(json!("OK")));
    assert_eq!(change.change, "verdict ERROR -> OK; status 'boom' -> 'ok'");
    assert_eq!(comparison.new_probes[0].id, "info.get-gpu-list");
    assert_eq!(comparison.missing_probes[0].id, "gone.probe");

    let mut fallback_baseline = baseline.clone();
    fallback_baseline["environment"]["driver_version"] = Value::Null;
    let fallback = compare_with_baseline(&fallback_baseline, "baseline.json", &report);
    assert_eq!(fallback.baseline.driver_version, Some(json!("618.0")));

    report.compare = Some(comparison);
    let markdown = render_markdown(&report);
    assert!(markdown.contains("## Diff vs baseline `baseline.json`"));
    assert!(markdown.contains(
        "- Compared 2 probe(s): 1 identical, 1 changed, 1 new, 1 missing from current run"
    ));
    assert!(markdown.contains("| Probe | Command | Baseline verdict | Current verdict | Change |"));
    assert!(markdown.contains(
        "| info.get-info | `get-info` | ERROR | OK | verdict ERROR -> OK; status 'boom' -> 'ok' |"
    ));
    assert!(markdown.contains("- New probes not in baseline: `info.get-gpu-list`"));
    assert!(markdown.contains("- Baseline probes not in current run: `gone.probe`"));
}

#[test]
fn load_baseline_validates_file_json_and_probes() {
    let dir = TestDir::new("baseline");
    let missing = dir.path().join("missing.json");
    let err = load_baseline(&missing).unwrap_err();
    assert!(err.contains("baseline file not found"), "{err}");

    let bad_json = dir.path().join("bad.json");
    std::fs::write(&bad_json, "{not json").unwrap();
    let err = load_baseline(&bad_json).unwrap_err();
    assert!(err.contains("cannot read baseline JSON"), "{err}");

    let no_probes = dir.path().join("no-probes.json");
    std::fs::write(&no_probes, "{\"schema\":\"x\"}").unwrap();
    let err = load_baseline(&no_probes).unwrap_err();
    assert!(err.contains("missing probes[]"), "{err}");

    let good = dir.path().join("good.json");
    std::fs::write(&good, "{\"probes\":[]}").unwrap();
    let data = load_baseline(&good).unwrap();
    assert_eq!(data["probes"], json!([]));
}

#[test]
fn render_catalog_text_matches_listing_shape() {
    let text = render_catalog_text(None);
    assert!(text.starts_with("READ-ONLY CATALOG: 63 probes / 59 commands (mode=read-only)\n"));
    assert!(text.contains("ID\tFAMILY\tCOMMAND\tARGS\tBACKEND\tNVAPI_API\tNVAPI_ID\tSANITY\tNOTES (manual audit annotations)"));
    assert!(
        text.contains(
            "meta.doctor\tmeta\tdoctor\t-\tnone\tnvapi_QueryInterface (63 curated probes / 90 curated doctor entries + platform-aware 688-entry matrix)\t-\t"
        )
    );
    assert!(text.contains(
        "\nNON-EXECUTED MUTATING CATALOG: 88 commands (mode=mutating, executed=false)\n"
    ));
    assert!(text.contains("COMMAND\tFAMILY\tNVAPI_API\tNVAPI_ID\tRISK"));
    assert!(text.contains("set-fan-speed\tthermal-fan\t"));
    assert!(text.ends_with('\n'));

    let filtered = render_catalog_text(Some(&["meta".to_string()]));
    assert!(filtered.starts_with("READ-ONLY CATALOG: 3 probes / 3 commands (mode=read-only)"));
    assert!(filtered.contains("NON-EXECUTED MUTATING CATALOG: 0 commands"));
}

#[test]
fn slug_fixtures_versions_and_time_helpers() {
    assert_eq!(
        slugify_gpu(
            Some(&json!({"name": "NVIDIA GB10", "codename": "GB20B"})),
            "0xF0100"
        ),
        "nvidia-gb10-gb20b-0xf0100"
    );
    assert_eq!(slugify_gpu(None, "0xF0100"), "gpu-0xf0100");
    assert_eq!(
        slugify_gpu(
            Some(&json!({"name": "GB20B", "codename": "GB20B"})),
            "0xF0100"
        ),
        "gb20b-0xf0100"
    );
    assert_eq!(
        slugify_gpu(
            Some(&json!({"name": "NVIDIA GB10", "codename": "GB20B"})),
            "0xf0100"
        ),
        "nvidia-gb10-gb20b-0xf0100"
    );
    assert_eq!(slugify_gpu(None, "---"), "gpu-gpu");

    let dir = TestDir::new("fixtures");
    let fixtures = make_diff_fixtures(dir.path()).unwrap();
    assert_eq!(fixtures.len(), 2);
    let left_path = PathBuf::from(&fixtures["{fixture_a}"]);
    let right_path = PathBuf::from(&fixtures["{fixture_b}"]);
    let left = std::fs::read(&left_path).unwrap();
    let right = std::fs::read(&right_path).unwrap();
    assert_eq!(left.len(), 64);
    assert_eq!(right.len(), 64);
    assert_eq!(right[20], 0xAA);
    assert_eq!(right[40], 0xBB);
    for idx in 0..64 {
        if idx != 20 && idx != 40 {
            assert_eq!(left[idx], right[idx], "offset {idx}");
        }
    }
    let resolved = resolve_probe_args(probe("meta.diff-vbios"), &fixtures);
    assert_eq!(
        resolved,
        vec![
            fixtures["{fixture_a}"].clone(),
            fixtures["{fixture_b}"].clone()
        ]
    );

    // get-edid uses the dynamically resolved display ID with the historical
    // 0x00010001 Linux fallback when enumeration is unavailable.
    let edid = probe("info.get-edid");
    assert_eq!(
        resolve_probe_args(edid, &fixtures),
        vec![DEFAULT_EDID_DISPLAY_ID.to_string()]
    );
    assert_eq!(
        resolve_probe_args_with_display_id(edid, &fixtures, Some("0x80061086")),
        vec!["0x80061086".to_string()]
    );
    let display_list_stdout = json!([
        {
            "display_id": "0x00000001",
            "connected": false,
            "physically_connected": false,
            "active": false
        },
        {
            "display_id": "0x80061086",
            "connected": true,
            "physically_connected": true,
            "active": true
        }
    ])
    .to_string();
    assert_eq!(
        classify_display_list(&display_list_stdout),
        DisplayEnumeration::Connected("0x80061086".to_string())
    );
    let envelope_stdout = json!({
        "ok": true,
        "results": [{
            "ok": true,
            "output": [{"display_id_u32": 0x80061086u32, "connected": true}]
        }]
    })
    .to_string();
    assert_eq!(
        classify_display_list(&envelope_stdout),
        DisplayEnumeration::Connected("0x80061086".to_string())
    );
    // Unsupported/error/malformed responses keep the Linux fallback.
    assert_eq!(
        classify_display_list(
            &json!({"ok": false, "error": "NVAPI_NO_IMPLEMENTATION (-3)"}).to_string()
        ),
        DisplayEnumeration::Unavailable
    );
    assert_eq!(
        classify_display_list("not json"),
        DisplayEnumeration::Unavailable
    );
    // A successful empty list is authoritative: no NVIDIA-connected display.
    assert_eq!(
        classify_display_list("[]"),
        DisplayEnumeration::NoNvidiaDisplay
    );
    let empty_envelope = json!({
        "backend": "nvapi",
        "ok": true,
        "results": [{"ok": true, "output": []}],
        "warnings": []
    })
    .to_string();
    assert_eq!(
        classify_display_list(&empty_envelope),
        DisplayEnumeration::NoNvidiaDisplay
    );
    // Explicitly disconnected entries (flags present, all false) are also a
    // known no-display result; unflagged entries retain the historical fallback.
    assert_eq!(
        classify_display_list(
            &json!([{
                "display_id": "0x80061086",
                "connected": false,
                "physically_connected": false,
                "active": false,
                "os_visible": false
            }])
            .to_string()
        ),
        DisplayEnumeration::NoNvidiaDisplay
    );
    assert_eq!(
        classify_display_list(&json!([{"display_id": "0x80061086"}]).to_string()),
        DisplayEnumeration::Connected("0x80061086".to_string())
    );

    assert_eq!(
        parse_driver_version_from_nvrm(
            "NVRM version: NVIDIA UNIX Open Kernel Module for aarch64  620.73.04  Release Build  (dvs-builder@U22)\nGCC version: x"
        ),
        Some("620.73.04".to_string())
    );
    assert_eq!(parse_driver_version_from_nvrm("no version here"), None);

    let utc = utc_now_iso();
    assert!(utc.ends_with("+00:00"), "{utc}");
    assert_eq!(utc.len(), 25, "{utc}");
    let local = local_now_iso();
    assert_eq!(local.len(), 25, "{local}");
    let stamp = local_timestamp();
    assert_eq!(stamp.len(), 15, "{stamp}");
    assert_eq!(&stamp[8..9], "-");
    assert_eq!(
        clean_path_display(Path::new("./nvapi-compat-audit/x.json")),
        "nvapi-compat-audit/x.json"
    );
    assert!(!hostname().is_empty());
    assert!(!uname_string().is_empty());
}

// ---------------------------------------------------------------------------
// End-to-end runner with synthetic fake executor
// ---------------------------------------------------------------------------

fn ok_envelope(output: Value) -> RunResult {
    let gpu_id = output.get("gpu_id").and_then(Value::as_u64).unwrap_or(1);
    let payload = json!({
        "backend": "nvapi",
        "function": "test",
        "ok": true,
        "results": [{
            "backend": "nvapi",
            "error": null,
            "gpu_id": gpu_id,
            "ok": true,
            "output": output,
        }],
        "warnings": [],
    });
    cmd_result(&payload.to_string(), 0, "")
}

fn command_of(argv: &[String]) -> &str {
    let mut idx = 3;
    while idx < argv.len() {
        match argv[idx].as_str() {
            "--nvapi" | "--nvml" => idx += 1,
            "-g" => idx += 2,
            command => return command,
        }
    }
    ""
}

fn get_info_output() -> Value {
    json!({
        "id": 983296,
        "name": "NVIDIA GB10",
        "codename": "GB20B",
        "arch": {"GB200": "GB20B"},
        "bios_version": "9a.0b.34.00.00",
        "gpu_type": "Discrete",
        "system_type": "Desktop",
        "uuid": "GPU-bbc68b9e",
    })
}

fn doctor_payload() -> String {
    json!({
        "all_resolved": true,
        "interface_version": "r621_20 (driver 620.73.04)",
        "load_error": null,
        "entries": [
            {"id": "0x0150E828", "name": "NvAPI_Initialize", "resolved": true}
        ],
    })
    .to_string()
}

fn fake_cli_reply(argv: &[String]) -> RunResult {
    match command_of(argv) {
        "get-gpu-list" => ok_envelope(json!({
            "gpu_id": 983296,
            "gpu_id_hex": "0xF0100",
            "name": "NVIDIA GB10",
            "uuid": null,
        })),
        "get-info" => ok_envelope(get_info_output()),
        "doctor" => cmd_result(&doctor_payload(), 0, ""),
        "list" => ok_envelope(json!({
            "groups": [
                {"group": "meta", "commands": [{"name": "doctor"}, {"name": "list"}]}
            ]
        })),
        "diff-vbios" => ok_envelope(json!({
            "left_len": 64,
            "right_len": 64,
            "common_prefix_len": 20,
            "common_suffix_len": 23,
            "runs_total": 2,
        })),
        _ => ok_envelope(json!({"value": 1})),
    }
}

fn healthy_smi_reply(argv: &[String]) -> RunResult {
    if argv.iter().any(|arg| arg.contains("--query-gpu")) {
        cmd_result(
            "NVIDIA GB10, GPU-bbc68b9e, 620.73.04, 9a.0b.34.00.00, \
             0000000F:01:00.0, P8, 40, 20.00 W, 1, None",
            0,
            "",
        )
    } else {
        cmd_result("NVIDIA-SMI 620.73.04", 0, "")
    }
}

fn gpu_arg(argv: &[String]) -> Option<&str> {
    argv.windows(2)
        .find(|pair| pair[0] == "-g")
        .map(|pair| pair[1].as_str())
}

fn two_h100_gpu_list() -> RunResult {
    let payload = json!({
        "backend": "nvapi",
        "ok": true,
        "results": [
            {
                "ok": true,
                "gpu_id": 0x9800,
                "output": {
                    "gpu_id": 0x9800,
                    "gpu_id_hex": "0x9800",
                    "name": "NVIDIA H100 80GB HBM3",
                    "uuid": null,
                },
            },
            {
                "ok": true,
                "gpu_id": 0xD800,
                "output": {
                    "gpu_id": 0xD800,
                    "gpu_id_hex": "0xD800",
                    "name": "NVIDIA H100 80GB HBM3",
                    "uuid": null,
                },
            },
        ],
        "warnings": [],
    });
    cmd_result(&payload.to_string(), 0, "")
}

fn two_h100_smi_reply(argv: &[String]) -> RunResult {
    if argv.iter().any(|arg| arg.contains("--query-gpu")) {
        cmd_result(
            "NVIDIA H100 80GB HBM3, GPU-1111, 580.173.02, 96.00.74.00.01, \
             00000000:98:00.0, P0, 40, 400.00 W, 50, None\n\
             NVIDIA H100 80GB HBM3, GPU-2222, 580.173.02, 96.00.74.00.01, \
             00000000:D8:00.0, P0, 40, 400.00 W, 50, None",
            0,
            "",
        )
    } else {
        cmd_result("NVIDIA-SMI 580.173.02", 0, "")
    }
}

fn h100_info_output(gpu_id: u32) -> Value {
    json!({
        "id": gpu_id,
        "name": "NVIDIA H100 80GB HBM3",
        "codename": "GH100",
        "arch": {"GH100": "GH100"},
        "bios_version": "96.00.74.00.01",
        "gpu_type": "Discrete",
        "system_type": "Server",
        "uuid": if gpu_id == 0x9800 { "GPU-1111" } else { "GPU-2222" },
    })
}

fn meta_options(out_dir: &Path, tag: Option<&str>) -> AuditOptions {
    let mut options = AuditOptions::new();
    options.cli = std::env::current_exe().unwrap();
    options.gpu = Some("0xF0100".to_string());
    options.out_dir = out_dir.to_path_buf();
    options.tag = tag.map(str::to_string);
    options.only_family = vec!["meta".to_string()];
    options
}

fn deps_with_journal<'a>(exec: &'a dyn ProcessExecutor, journalctl: bool) -> super::AuditDeps<'a> {
    super::AuditDeps {
        executor: exec,
        journalctl: if journalctl {
            Some(PathBuf::from("/fake/journalctl"))
        } else {
            None
        },
        dmesg: None,
        windows_events: None,
    }
}

#[derive(Clone, Default)]
struct FakeWindowsEvents {
    events: Arc<Mutex<Vec<WindowsGpuEvent>>>,
    queries: Arc<Mutex<Vec<(i128, i128)>>>,
    fail: bool,
}

impl FakeWindowsEvents {
    fn new(events: Vec<WindowsGpuEvent>) -> Self {
        Self {
            events: Arc::new(Mutex::new(events)),
            queries: Arc::new(Mutex::new(Vec::new())),
            fail: false,
        }
    }

    fn failing() -> Self {
        Self {
            events: Arc::new(Mutex::new(Vec::new())),
            queries: Arc::new(Mutex::new(Vec::new())),
            fail: true,
        }
    }

    fn push(&self, event: WindowsGpuEvent) {
        self.events.lock().unwrap().push(event);
    }
}

impl WindowsGpuEventSource for FakeWindowsEvents {
    fn query(&self, start_ms: i128, end_ms: i128) -> Option<Vec<WindowsGpuEvent>> {
        self.queries.lock().unwrap().push((start_ms, end_ms));
        if self.fail {
            return None;
        }
        let events = self.events.lock().unwrap();
        Some(
            events
                .iter()
                .filter(|event| event.timestamp_ms >= start_ms && event.timestamp_ms <= end_ms)
                .cloned()
                .collect(),
        )
    }
}

fn windows_gpu_event(
    event_id: u32,
    gpu_id: Option<&str>,
    timestamp_ms: i128,
    detail: &str,
) -> WindowsGpuEvent {
    WindowsGpuEvent {
        event_id,
        provider: "nvlddmkm".to_string(),
        gpu_id_raw: gpu_id.map(str::to_string),
        is_fecs: detail.contains("FECS"),
        is_tdr: event_id == 153 || detail.contains("TDR"),
        timestamp_ms,
        detail: detail.to_string(),
    }
}

#[test]
fn run_completed_writes_json_markdown_and_compatible_schema() {
    let dir = TestDir::new("run-complete");
    let options = meta_options(dir.path(), Some("gb10 test"));
    let cli_calls: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(Vec::new()));
    let env_keys: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(Vec::new()));
    let fixture_present: Arc<Mutex<Vec<bool>>> = Arc::new(Mutex::new(Vec::new()));
    let cli_calls_clone = Arc::clone(&cli_calls);
    let env_keys_clone = Arc::clone(&env_keys);
    let fixture_present_clone = Arc::clone(&fixture_present);
    let exec = FakeExecutor::new(move |argv, env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            return healthy_smi_reply(argv);
        }
        if first.ends_with("journalctl") {
            return cmd_result("kernel log clean\n", 0, "");
        }
        cli_calls_clone.lock().unwrap().push(argv.to_vec());
        let keys: Vec<String> = env
            .iter()
            .map(|(key, _)| key.to_string_lossy().into_owned())
            .collect();
        env_keys_clone.lock().unwrap().push(keys);
        if command_of(argv) == "diff-vbios" {
            let present = argv
                .iter()
                .rev()
                .take(2)
                .all(|arg| Path::new(arg).is_file());
            fixture_present_clone.lock().unwrap().push(present);
        }
        fake_cli_reply(argv)
    });
    let deps = deps_with_journal(&exec, true);
    let outcome = run_with_deps(&options, &deps)
        .expect("completed run")
        .into_single();
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(outcome.run_status, "COMPLETED");
    assert!(outcome.abort_reason.is_none());
    assert_eq!(outcome.report.exit_code, 0);

    let report = &outcome.report;
    assert_eq!(report.schema, SCHEMA_VERSION);
    assert_eq!(report.gpu_slug, "nvidia-gb10-gb20b-0xf0100");
    assert_eq!(report.tag.as_deref(), Some("gb10 test"));
    assert_eq!(report.probes.len(), 3);
    let ids: Vec<&str> = report
        .probes
        .iter()
        .map(|record| record.id.as_str())
        .collect();
    assert_eq!(ids, ["meta.doctor", "meta.list", "meta.diff-vbios"]);
    assert!(report.probes.iter().all(|record| record.verdict == "OK"));
    let doctor_record = &report.probes[0];
    assert_eq!(doctor_record.status, "all_resolved=true; 1/1 resolved");
    assert_eq!(doctor_record.verdict_reason, "1/1 interfaces resolved");
    assert!(doctor_record.doctor_summary.is_some());
    assert_eq!(doctor_record.selected_fields["entry_count"], json!(1));
    assert!(doctor_record.xid_check.checked);
    assert_eq!(
        doctor_record.xid_check.backend.as_deref(),
        Some("journalctl")
    );
    assert!(doctor_record.xid_check.hits.is_empty());

    let summary = &report.summary;
    assert_eq!(summary.total_probes, 3);
    assert_eq!(summary.executed, 3);
    assert_eq!(summary.not_run, 0);
    assert_eq!(summary.verdict_counts.ok, 3);
    assert_eq!(summary.verdict_counts.not_run, 0);
    assert_eq!(summary.families_selected, ["meta"]);
    assert_eq!(summary.family_counts["meta"].total, 3);
    assert_eq!(summary.family_counts["meta"].executed, 3);
    assert_eq!(summary.family_counts["meta"].verdicts["OK"], 3);
    assert_eq!(summary.mutating_not_executed, 88);
    assert_eq!(summary.doctor_total, Some(1));
    assert_eq!(summary.doctor_resolved, Some(1));
    assert_eq!(summary.xid_events, 0);
    assert_eq!(report.mutating_not_executed.len(), 88);
    assert!(report.xid_events.is_empty());
    assert!(report.compare.is_none());

    let runner = &report.runner;
    assert_eq!(
        runner.cli,
        clean_path_display(&std::env::current_exe().unwrap())
    );
    assert_eq!(runner.gpu_selector, "0xF0100");
    assert_eq!(runner.timeout_s, 30.0);
    assert_eq!(runner.out_dir, clean_path_display(dir.path()));
    assert_eq!(runner.only_family, Some(vec!["meta".to_string()]));
    assert_eq!(runner.xid_guard_backend, "journalctl");
    assert_eq!(runner.xid_guard_summary, "journalctl: baseline clean");
    assert_eq!(runner.read_only_whitelist_commands, 59);
    assert_eq!(runner.mutating_commands_catalogued, 88);
    assert!(runner.script.contains("nvapi_audit.rs"));
    assert_eq!(runner.never_pass_flags, ["--force"]);
    assert!(!runner.skip_identity);
    assert!(
        runner
            .env_vars_stripped
            .iter()
            .all(|name| is_dangerous_env_key(name)),
        "unexpected stripped env names: {:?}",
        runner.env_vars_stripped
    );

    let env = &report.environment;
    assert_eq!(env.driver_version.as_deref(), Some("620.73.04"));
    assert_eq!(env.gpu.gpu_id.as_deref(), Some("0xF0100"));
    assert_eq!(env.gpu.name.as_deref(), Some("NVIDIA GB10"));
    assert_eq!(env.gpu.codename.as_deref(), Some("GB20B"));
    assert_eq!(env.gpu.slug, "nvidia-gb10-gb20b-0xf0100");
    assert_eq!(env.gpu.bios_version.as_deref(), Some("9a.0b.34.00.00"));
    assert_eq!(env.gpu.gpu_type.as_deref(), Some("Discrete"));
    assert_eq!(env.gpu.system_type.as_deref(), Some("Desktop"));
    assert_eq!(env.gpu.pci_bus_id.as_deref(), Some("0000000F:01:00.0"));
    assert_eq!(env.gpu.uuid.as_deref(), Some("GPU-bbc68b9e"));
    assert!(env.captured_at.is_some());
    assert!(env.captured_at_utc.is_some());
    assert!(env.get_info.is_some());
    assert!(env.doctor.is_some());
    assert!(env.nvidia_smi.as_ref().is_some_and(|smi| smi.health.ok));
    assert!(env.post_run_health.as_ref().is_some_and(|health| health.ok));
    assert!(!env.identity_skipped);

    let doctor = report
        .doctor_interfaces
        .as_ref()
        .expect("doctor interfaces");
    assert_eq!(doctor.rc, Some(0));
    assert_eq!(doctor.entry_count, 1);
    assert_eq!(doctor.resolved_count, 1);
    assert_eq!(doctor.all_resolved, Some(json!(true)));
    assert_eq!(
        doctor.interface_version.as_ref().and_then(Value::as_str),
        Some("r621_20 (driver 620.73.04)")
    );

    let file_name = outcome.json_path.file_name().unwrap().to_string_lossy();
    assert!(
        file_name.starts_with("nvapi-compat-nvidia-gb10-gb20b-0xf0100-gb10-test-"),
        "{file_name}"
    );
    assert!(file_name.ends_with(".json"));
    assert!(outcome.json_path.is_file());
    assert!(outcome.md_path.is_file());
    assert_eq!(report.json_path, clean_path_display(&outcome.json_path));
    assert_eq!(report.md_path, clean_path_display(&outcome.md_path));

    let json_value: Value =
        serde_json::from_str(&std::fs::read_to_string(&outcome.json_path).unwrap()).unwrap();
    let roundtrip: AuditReport = serde_json::from_value(json_value.clone()).unwrap();
    assert_eq!(roundtrip, outcome.report);
    let required_keys = [
        "schema",
        "generated_at",
        "generated_at_utc",
        "tag",
        "run_status",
        "abort_reason",
        "exit_code",
        "gpu_slug",
        "runner",
        "environment",
        "doctor_interfaces",
        "summary",
        "probes",
        "mutating_not_executed",
        "xid_events",
        "compare",
        "json_path",
        "md_path",
    ];
    for key in required_keys {
        assert!(
            json_value.get(key).is_some(),
            "report JSON missing top-level key {key}"
        );
    }
    assert_eq!(json_value["schema"], json!(SCHEMA_VERSION));
    assert_eq!(json_value["run_status"], json!("COMPLETED"));
    assert_eq!(json_value["tag"], json!("gb10 test"));
    assert_eq!(json_value["compare"], Value::Null);
    assert_eq!(
        json_value["mutating_not_executed"]
            .as_array()
            .unwrap()
            .len(),
        88
    );
    assert_eq!(json_value["probes"].as_array().unwrap().len(), 3);
    assert_eq!(json_value["summary"]["verdict_counts"]["OK"], json!(3));
    assert_eq!(json_value["summary"]["verdict_counts"]["NOT_RUN"], json!(0));

    let markdown = std::fs::read_to_string(&outcome.md_path).unwrap();
    assert!(markdown.contains("# NVAPI Compatibility Audit - NVIDIA GB10"));
    assert!(markdown.contains("- Run status: **COMPLETED** (exit code 0)"));
    assert!(markdown.contains("- Tag: `gb10 test`"));
    assert!(markdown.contains("### meta (3 probes)"));
    assert!(markdown.contains("| Doctor interfaces resolved | 1/1 |"));
    assert!(markdown.contains("`diff-vbios <fixture_a> <fixture_b>`"));
    assert!(markdown.contains("## Mutating catalog - NOT executed"));
    assert!(markdown.contains("| Verdict OK | 3 |"));

    let lines = outcome.output_lines();
    assert_eq!(lines.len(), 3);
    assert_eq!(
        lines[0],
        "[nvapi-compat] status=COMPLETED probes=3/3 OK=3 UNSUPPORTED=0 ERROR=0 \
         TIMEOUT=0 EMPTY=0 SUSPICIOUS=0 ABORTED_XID=0 NOT_RUN=0"
    );
    assert!(lines[1].starts_with("[nvapi-compat] json: "));
    assert!(lines[2].starts_with("[nvapi-compat] md:   "));

    let calls = cli_calls.lock().unwrap().clone();
    assert!(
        calls.len() >= 5,
        "expected identity + 3 probes, got {}",
        calls.len()
    );
    for argv in &calls {
        let command = command_of(argv);
        assert!(
            !is_mutating_command_name(command),
            "mutating command {command}"
        );
        assert!(
            !argv
                .iter()
                .any(|arg| arg == "--force" || arg.starts_with("--force="))
        );
    }
    for keys in env_keys.lock().unwrap().iter() {
        assert!(
            keys.iter().all(|key| !key.starts_with("NVOC_")),
            "NVOC_* leaked: {keys:?}"
        );
    }
    assert_eq!(fixture_present.lock().unwrap().as_slice(), [true]);
    let diff_record = &report.probes[2];
    assert_eq!(diff_record.args.len(), 2);
    for arg in &diff_record.args {
        assert!(
            !Path::new(arg).exists(),
            "fixture should be cleaned up: {arg}"
        );
    }
    assert_eq!(diff_record.catalog_args, ["{fixture_a}", "{fixture_b}"]);
}

#[test]
fn run_resolves_get_edid_display_id_from_display_list() {
    let dir = TestDir::new("run-edid-display-id");
    let mut options = meta_options(dir.path(), None);
    options.only_family = vec!["info".to_string()];
    let edid_args: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let edid_args_clone = Arc::clone(&edid_args);
    let exec = FakeExecutor::new(move |argv, _env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            return healthy_smi_reply(argv);
        }
        if first.ends_with("journalctl") {
            return cmd_result("clean\n", 0, "");
        }
        match command_of(argv) {
            "get-display-list" => ok_envelope(json!([
                {
                    "display_id": "0x00000001",
                    "connected": false,
                    "physically_connected": false,
                    "active": false
                },
                {
                    "display_id": "0x80061086",
                    "connected": true,
                    "physically_connected": true,
                    "active": true
                }
            ])),
            "get-edid" => {
                if let Some(pos) = argv.iter().position(|arg| arg == "get-edid")
                    && let Some(arg) = argv.get(pos + 1)
                {
                    edid_args_clone.lock().unwrap().push(arg.clone());
                }
                ok_envelope(json!({
                    "display_id": "0x80061086",
                    "bytes": 0,
                    "edid_hex": "",
                    "interpreted": []
                }))
            }
            _ => fake_cli_reply(argv),
        }
    });
    let deps = deps_with_journal(&exec, true);
    let outcome = run_with_deps(&options, &deps)
        .expect("info run")
        .into_single();
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(
        edid_args.lock().unwrap().as_slice(),
        ["0x80061086".to_string()]
    );
    let edid_record = outcome
        .report
        .probes
        .iter()
        .find(|record| record.id == "info.get-edid")
        .expect("get-edid probe");
    assert_eq!(edid_record.args, ["0x80061086"]);
    assert_eq!(edid_record.catalog_args, ["{display_id}"]);
    assert_eq!(edid_record.verdict, "OK");
}

#[test]
fn run_skips_edid_when_display_list_succeeds_empty() {
    let dir = TestDir::new("run-edid-display-empty");
    let mut options = meta_options(dir.path(), None);
    options.only_family = vec!["info".to_string()];
    let commands: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let commands_clone = Arc::clone(&commands);
    let exec = FakeExecutor::new(move |argv, _env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            return healthy_smi_reply(argv);
        }
        if first.ends_with("journalctl") {
            return cmd_result("clean\n", 0, "");
        }
        let command = command_of(argv).to_string();
        commands_clone.lock().unwrap().push(command.clone());
        match command.as_str() {
            "get-display-list" => ok_envelope(json!([])),
            "get-edid" => panic!("get-edid must not be spawned when no display is connected"),
            _ => fake_cli_reply(argv),
        }
    });
    let deps = deps_with_journal(&exec, true);
    let outcome = run_with_deps(&options, &deps)
        .expect("info run")
        .into_single();
    assert_eq!(outcome.exit_code, 0);
    assert!(
        !commands.lock().unwrap().iter().any(|c| c == "get-edid"),
        "{:?}",
        commands.lock().unwrap()
    );
    let edid_record = outcome
        .report
        .probes
        .iter()
        .find(|record| record.id == "info.get-edid")
        .expect("get-edid record");
    assert_eq!(edid_record.verdict, "UNSUPPORTED");
    assert_eq!(edid_record.status, "no-nvidia-display");
    assert!(edid_record.args.is_empty(), "{:?}", edid_record.args);
    assert!(edid_record.invocation.is_empty());
    let reason = edid_record.verdict_reason.as_str();
    assert!(reason.contains("no NVIDIA-connected display"), "{reason}");
}

#[test]
fn run_keeps_edid_fallback_when_display_list_is_unavailable() {
    let dir = TestDir::new("run-edid-display-unavailable");
    let mut options = meta_options(dir.path(), None);
    options.only_family = vec!["info".to_string()];
    let edid_args: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let edid_args_clone = Arc::clone(&edid_args);
    let exec = FakeExecutor::new(move |argv, _env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            return healthy_smi_reply(argv);
        }
        if first.ends_with("journalctl") {
            return cmd_result("clean\n", 0, "");
        }
        match command_of(argv) {
            "get-display-list" => cmd_result(
                &json!({"ok": false, "error": "NVAPI_NO_IMPLEMENTATION (-3)"}).to_string(),
                1,
                "",
            ),
            "get-edid" => {
                if let Some(pos) = argv.iter().position(|arg| arg == "get-edid")
                    && let Some(arg) = argv.get(pos + 1)
                {
                    edid_args_clone.lock().unwrap().push(arg.clone());
                }
                ok_envelope(json!({
                    "display_id": "0x00010001",
                    "bytes": 0,
                    "edid_hex": "",
                    "interpreted": []
                }))
            }
            _ => fake_cli_reply(argv),
        }
    });
    let deps = deps_with_journal(&exec, true);
    let outcome = run_with_deps(&options, &deps)
        .expect("info run")
        .into_single();
    assert_eq!(
        edid_args.lock().unwrap().as_slice(),
        [DEFAULT_EDID_DISPLAY_ID.to_string()]
    );
    let edid_record = outcome
        .report
        .probes
        .iter()
        .find(|record| record.id == "info.get-edid")
        .expect("get-edid probe");
    assert_eq!(edid_record.args, [DEFAULT_EDID_DISPLAY_ID.to_string()]);
    assert_eq!(edid_record.verdict, "OK");
}

#[test]
fn run_skip_identity_uses_selector_slug_and_skips_identity_calls() {
    let dir = TestDir::new("run-skip-id");
    let mut options = meta_options(dir.path(), None);
    options.skip_identity = true;
    let cli_calls: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let cli_calls_clone = Arc::clone(&cli_calls);
    let exec = FakeExecutor::new(move |argv, _env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            return healthy_smi_reply(argv);
        }
        if first.ends_with("journalctl") {
            return cmd_result("clean\n", 0, "");
        }
        cli_calls_clone
            .lock()
            .unwrap()
            .push(command_of(argv).to_string());
        fake_cli_reply(argv)
    });
    let deps = deps_with_journal(&exec, true);
    let outcome = run_with_deps(&options, &deps)
        .expect("skip identity run")
        .into_single();
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(outcome.report.gpu_slug, "gpu-0xf0100");
    assert_eq!(outcome.report.probes.len(), 3);
    assert_eq!(
        outcome.report.probes[0].status,
        "all_resolved=true; 1/1 resolved"
    );
    assert!(outcome.report.doctor_interfaces.is_some());
    assert!(outcome.report.environment.get_info.is_none());
    assert!(outcome.report.environment.doctor.is_none());
    assert!(outcome.report.environment.identity_skipped);
    assert!(outcome.report.runner.skip_identity);
    assert_eq!(
        outcome.report.environment.gpu.name.as_deref(),
        Some("NVIDIA GB10")
    );
    assert_eq!(
        outcome.report.environment.gpu.gpu_id.as_deref(),
        Some("0xF0100")
    );
    let calls = cli_calls.lock().unwrap().clone();
    assert_eq!(calls, ["get-gpu-list", "doctor", "list", "diff-vbios"]);
    let file_name = outcome.json_path.file_name().unwrap().to_string_lossy();
    assert!(
        file_name.starts_with("nvapi-compat-gpu-0xf0100-"),
        "{file_name}"
    );
}

#[test]
fn run_auto_selector_audits_all_h100_gpus_sequentially() {
    let dir = TestDir::new("run-two-h100-auto");
    let mut options = meta_options(dir.path(), Some("h100"));
    options.gpu = None;
    let cli_calls: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(Vec::new()));
    let cli_calls_clone = Arc::clone(&cli_calls);
    let exec = FakeExecutor::new(move |argv, _env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            return two_h100_smi_reply(argv);
        }
        if first.ends_with("journalctl") {
            return cmd_result("clean\n", 0, "");
        }
        cli_calls_clone.lock().unwrap().push(argv.to_vec());
        match command_of(argv) {
            "get-gpu-list" => two_h100_gpu_list(),
            "get-info" => {
                let gpu_id = gpu_arg(argv)
                    .and_then(|raw| raw.strip_prefix("0x"))
                    .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                    .unwrap_or(0);
                ok_envelope(h100_info_output(gpu_id))
            }
            _ => fake_cli_reply(argv),
        }
    });
    let deps = deps_with_journal(&exec, true);
    let batch = run_with_deps(&options, &deps).expect("multi-GPU auto run");
    assert_eq!(batch.outcomes.len(), 2);
    assert_eq!(batch.exit_code(), EXIT_OK);

    let expected = [
        (0x9800u32, "0x9800", "00000000:98:00.0", "GPU-1111", 0usize),
        (0xD800u32, "0xD800", "00000000:D8:00.0", "GPU-2222", 1usize),
    ];
    let mut json_paths = Vec::new();
    for (outcome, (gpu_id, selector, pci, uuid, selected_idx)) in
        batch.outcomes.iter().zip(expected)
    {
        assert_eq!(outcome.exit_code, EXIT_OK);
        assert_eq!(outcome.run_status, "COMPLETED");
        assert!(outcome.abort_reason.is_none());
        let report = &outcome.report;
        assert_eq!(report.runner.gpu_selector, selector);
        assert_eq!(report.runner.requested_gpu_selector, None);
        assert_eq!(
            report.runner.gpu_selector_source.as_deref(),
            Some("auto-multi")
        );
        assert_eq!(
            report.runner.xid_guard_summary,
            "journalctl: baseline clean"
        );
        assert_eq!(report.environment.gpu.selector, selector);
        assert_eq!(report.environment.gpu.gpu_id.as_deref(), Some(selector));
        assert_eq!(report.environment.gpu.pci_bus_id.as_deref(), Some(pci));
        assert_eq!(report.environment.gpu.uuid.as_deref(), Some(uuid));
        assert_eq!(
            report.environment.gpu.name.as_deref(),
            Some("NVIDIA H100 80GB HBM3")
        );
        assert_eq!(
            report.gpu_slug,
            format!("nvidia-h100-80gb-hbm3-gh100-{}", selector.to_lowercase())
        );
        assert_eq!(report.probes.len(), 3);
        assert!(report.probes.iter().all(|record| record.verdict == "OK"));
        assert_eq!(report.summary.executed, 3);
        assert_eq!(report.summary.verdict_counts.ok, 3);
        let inventory = &report.environment.gpu_inventory;
        assert_eq!(inventory.len(), 2);
        assert_eq!(
            inventory
                .iter()
                .filter(|candidate| candidate.selected)
                .count(),
            1
        );
        assert!(inventory[selected_idx].selected);
        assert_eq!(inventory[selected_idx].gpu_id, gpu_id);
        assert_eq!(inventory[selected_idx].gpu_id_hex, selector);
        assert!(outcome.json_path.is_file());
        assert!(outcome.md_path.is_file());
        let file_name = outcome.json_path.file_name().unwrap().to_string_lossy();
        assert!(
            file_name.starts_with(&format!(
                "nvapi-compat-nvidia-h100-80gb-hbm3-gh100-{}-h100-",
                selector.to_lowercase()
            )),
            "{file_name}"
        );
        json_paths.push(outcome.json_path.clone());
        let markdown = std::fs::read_to_string(&outcome.md_path).unwrap();
        assert!(markdown.contains(&format!("| NVAPI GPU id | {selector} |")));
    }
    assert_ne!(json_paths[0], json_paths[1]);

    let lines = batch.output_lines();
    assert_eq!(lines.len(), 8);
    assert_eq!(
        lines[0],
        "[nvapi-compat] gpu: 0x9800 (NVIDIA H100 80GB HBM3)"
    );
    assert_eq!(
        lines[1],
        "[nvapi-compat] status=COMPLETED probes=3/3 OK=3 UNSUPPORTED=0 ERROR=0 \
         TIMEOUT=0 EMPTY=0 SUSPICIOUS=0 ABORTED_XID=0 NOT_RUN=0"
    );
    assert_eq!(
        lines[4],
        "[nvapi-compat] gpu: 0xD800 (NVIDIA H100 80GB HBM3)"
    );
    assert!(lines[5].starts_with("[nvapi-compat] status=COMPLETED probes=3/3 OK=3"));

    let calls = cli_calls.lock().unwrap().clone();
    let commands: Vec<String> = calls
        .iter()
        .map(|argv| command_of(argv).to_string())
        .collect();
    assert_eq!(commands.first().map(String::as_str), Some("get-gpu-list"));
    assert_eq!(
        commands
            .iter()
            .filter(|command| command.as_str() == "get-gpu-list")
            .count(),
        1
    );
    let info_gpus: Vec<&str> = calls
        .iter()
        .filter(|argv| command_of(argv) == "get-info")
        .filter_map(|argv| gpu_arg(argv))
        .collect();
    assert_eq!(info_gpus, ["0x9800", "0xD800"]);
    assert!(calls.iter().all(|argv| {
        !argv
            .iter()
            .any(|arg| arg == "--force" || arg.starts_with("--force="))
    }));
}

#[test]
fn run_auto_multi_stops_after_first_card_xid_abort() {
    let dir = TestDir::new("run-two-h100-auto-xid");
    let mut options = meta_options(dir.path(), None);
    options.gpu = None;
    let since_calls = Arc::new(AtomicUsize::new(0));
    let since_calls_clone = Arc::clone(&since_calls);
    let cli_calls: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::new(Vec::new()));
    let cli_calls_clone = Arc::clone(&cli_calls);
    let exec = FakeExecutor::new(move |argv, _env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            return two_h100_smi_reply(argv);
        }
        if first.ends_with("journalctl") {
            if argv.iter().any(|arg| arg == "--since") {
                let call = since_calls_clone.fetch_add(1, Ordering::SeqCst);
                if call == 1 {
                    return cmd_result(
                        "NVRM: Xid (PCI:0000:98:00): 62, pid=123, name=nvoc-cli\n",
                        0,
                        "",
                    );
                }
            }
            return cmd_result("clean\n", 0, "");
        }
        cli_calls_clone.lock().unwrap().push(argv.to_vec());
        match command_of(argv) {
            "get-gpu-list" => two_h100_gpu_list(),
            "get-info" => {
                let gpu_id = gpu_arg(argv)
                    .and_then(|raw| raw.strip_prefix("0x"))
                    .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                    .unwrap_or(0);
                ok_envelope(h100_info_output(gpu_id))
            }
            _ => fake_cli_reply(argv),
        }
    });
    let deps = deps_with_journal(&exec, true);
    let batch = run_with_deps(&options, &deps).expect("multi-GPU xid abort");
    assert_eq!(batch.outcomes.len(), 1);
    assert_eq!(batch.exit_code(), EXIT_ABORTED_XID);
    let outcome = &batch.outcomes[0];
    assert_eq!(outcome.exit_code, EXIT_ABORTED_XID);
    assert_eq!(outcome.run_status, "ABORTED_XID");
    assert_eq!(outcome.report.runner.gpu_selector, "0x9800");
    assert_eq!(outcome.report.probes[0].verdict, "ABORTED_XID");
    assert_eq!(outcome.report.probes[1].verdict, "NOT_RUN");
    let calls = cli_calls.lock().unwrap().clone();
    let info_gpus: Vec<&str> = calls
        .iter()
        .filter(|argv| command_of(argv) == "get-info")
        .filter_map(|argv| gpu_arg(argv))
        .collect();
    assert_eq!(info_gpus, ["0x9800"]);
    assert!(calls.iter().all(|argv| gpu_arg(argv) != Some("0xD800")));
}

#[test]
fn run_explicit_index_selects_second_h100_and_binds_identity_inventory() {
    let dir = TestDir::new("run-two-h100-index");
    let mut options = meta_options(dir.path(), None);
    options.gpu = Some("1".to_string());
    let exec = FakeExecutor::new(|argv, _env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            return two_h100_smi_reply(argv);
        }
        if first.ends_with("journalctl") {
            return cmd_result("clean\n", 0, "");
        }
        match command_of(argv) {
            "get-gpu-list" => two_h100_gpu_list(),
            "get-info" => {
                let gpu_id = gpu_arg(argv)
                    .and_then(|raw| raw.strip_prefix("0x"))
                    .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                    .unwrap_or(0);
                ok_envelope(h100_info_output(gpu_id))
            }
            _ => fake_cli_reply(argv),
        }
    });
    let deps = deps_with_journal(&exec, true);
    let outcome = run_with_deps(&options, &deps)
        .expect("indexed H100 run")
        .into_single();
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(outcome.run_status, "COMPLETED");
    let report = &outcome.report;
    assert_eq!(report.runner.gpu_selector, "0xD800");
    assert_eq!(report.runner.requested_gpu_selector.as_deref(), Some("1"));
    assert_eq!(
        report.runner.gpu_selector_source.as_deref(),
        Some("explicit-index")
    );
    assert_eq!(report.gpu_slug, "nvidia-h100-80gb-hbm3-gh100-0xd800");
    assert_eq!(report.environment.gpu.selector, "0xD800");
    assert_eq!(report.environment.gpu.gpu_id.as_deref(), Some("0xD800"));
    assert_eq!(
        report.environment.gpu.pci_bus_id.as_deref(),
        Some("00000000:D8:00.0")
    );
    assert_eq!(report.environment.gpu.uuid.as_deref(), Some("GPU-2222"));
    assert_eq!(
        report.environment.gpu.name.as_deref(),
        Some("NVIDIA H100 80GB HBM3")
    );
    assert_eq!(
        report.environment.driver_version.as_deref(),
        Some("580.173.02")
    );
    let inventory = &report.environment.gpu_inventory;
    assert_eq!(inventory.len(), 2);
    assert!(!inventory[0].selected);
    assert!(inventory[1].selected);
    assert_eq!(inventory[1].gpu_id, 0xD800);
    assert!(report.probes.iter().all(|record| record.verdict == "OK"));
}

#[test]
fn run_explicit_selector_mismatch_aborts_without_probing() {
    let dir = TestDir::new("run-two-h100-mismatch");
    let mut options = meta_options(dir.path(), None);
    options.gpu = Some("0xF0100".to_string());
    let cli_calls: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let cli_calls_clone = Arc::clone(&cli_calls);
    let exec = FakeExecutor::new(move |argv, _env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            return two_h100_smi_reply(argv);
        }
        if first.ends_with("journalctl") {
            return cmd_result("clean\n", 0, "");
        }
        cli_calls_clone
            .lock()
            .unwrap()
            .push(command_of(argv).to_string());
        if command_of(argv) == "get-gpu-list" {
            return two_h100_gpu_list();
        }
        panic!("selector mismatch must not spawn probe/identity command: {argv:?}");
    });
    let deps = deps_with_journal(&exec, true);
    let outcome = run_with_deps(&options, &deps)
        .expect("mismatch report")
        .into_single();
    assert_eq!(outcome.exit_code, EXIT_PREFLIGHT);
    assert_eq!(outcome.run_status, "GPU_SELECTOR_MISMATCH");
    let reason = outcome.abort_reason.as_deref().unwrap();
    assert!(reason.contains("0xF0100"), "{reason}");
    assert!(
        reason.contains("0x9800") && reason.contains("0xD800"),
        "{reason}"
    );
    assert_eq!(cli_calls.lock().unwrap().as_slice(), ["get-gpu-list"]);
    assert_eq!(
        outcome.report.runner.requested_gpu_selector.as_deref(),
        Some("0xF0100")
    );
    assert!(
        outcome
            .report
            .probes
            .iter()
            .all(|record| record.verdict == "NOT_RUN")
    );
    assert_eq!(outcome.report.environment.gpu_inventory.len(), 2);
}

#[test]
fn run_auto_selector_accepts_single_gpu_inventory() {
    let dir = TestDir::new("run-single-auto");
    let mut options = meta_options(dir.path(), None);
    options.gpu = None;
    let exec = FakeExecutor::new(|argv, _env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            return healthy_smi_reply(argv);
        }
        if first.ends_with("journalctl") {
            return cmd_result("clean\n", 0, "");
        }
        fake_cli_reply(argv)
    });
    let deps = deps_with_journal(&exec, true);
    let outcome = run_with_deps(&options, &deps)
        .expect("single-GPU auto run")
        .into_single();
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(outcome.report.runner.gpu_selector, "0xF0100");
    assert_eq!(outcome.report.runner.requested_gpu_selector, None);
    assert_eq!(
        outcome.report.runner.gpu_selector_source.as_deref(),
        Some("auto-single")
    );
    assert_eq!(outcome.report.gpu_slug, "nvidia-gb10-gb20b-0xf0100");
    assert_eq!(outcome.report.environment.gpu_inventory.len(), 1);
    assert!(outcome.report.environment.gpu_inventory[0].selected);
    assert_eq!(
        outcome.report.environment.gpu_inventory[0]
            .pci_bus_id
            .as_deref(),
        Some("0000000F:01:00.0")
    );
}

#[test]
fn run_with_compare_writes_diff_section_and_summary() {
    let dir_a = TestDir::new("run-compare-a");
    let dir_b = TestDir::new("run-compare-b");
    let normal_exec = FakeExecutor::new(|argv, _env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            return healthy_smi_reply(argv);
        }
        if first.ends_with("journalctl") {
            return cmd_result("clean\n", 0, "");
        }
        fake_cli_reply(argv)
    });
    let options_a = meta_options(dir_a.path(), Some("base"));
    let deps_a = deps_with_journal(&normal_exec, true);
    let outcome_a = run_with_deps(&options_a, &deps_a)
        .expect("baseline run")
        .into_single();
    assert_eq!(outcome_a.exit_code, 0);

    let mut baseline_value = serde_json::to_value(&outcome_a.report).unwrap();
    let probes = baseline_value["probes"].as_array_mut().unwrap();
    probes[0]["verdict"] = json!("SUSPICIOUS");
    probes[0]["status"] = json!("old status");
    probes[0]["verdict_reason"] = json!("old reason");
    probes.push(json!({
        "id": "gone.probe",
        "command": "get-gone",
        "verdict": "EMPTY",
        "status": "empty",
        "verdict_reason": "empty",
    }));
    let baseline_path = dir_a.path().join("baseline.json");
    std::fs::write(
        &baseline_path,
        serde_json::to_string_pretty(&baseline_value).unwrap(),
    )
    .unwrap();

    let mut options_b = meta_options(dir_b.path(), Some("next"));
    options_b.compare = Some(baseline_path.clone());
    let deps_b = deps_with_journal(&normal_exec, true);
    let outcome_b = run_with_deps(&options_b, &deps_b)
        .expect("compare run")
        .into_single();
    assert_eq!(outcome_b.exit_code, 0);
    let comparison = outcome_b.report.compare.as_ref().expect("compare block");
    assert_eq!(comparison.baseline.path, clean_path_display(&baseline_path));
    assert_eq!(comparison.baseline.gpu_name, Some(json!("NVIDIA GB10")));
    assert_eq!(comparison.baseline.codename, Some(json!("GB20B")));
    assert_eq!(comparison.baseline.driver_version, Some(json!("620.73.04")));
    assert_eq!(comparison.summary.baseline_probe_count, 4);
    assert_eq!(comparison.summary.current_probe_count, 3);
    assert_eq!(comparison.summary.compared, 3);
    assert_eq!(comparison.summary.identical, 2);
    assert_eq!(comparison.summary.changed, 1);
    assert_eq!(comparison.summary.new_probes, 0);
    assert_eq!(comparison.summary.missing_probes, 1);
    assert_eq!(comparison.changes.len(), 1);
    assert_eq!(comparison.changes[0].id, "meta.doctor");
    assert_eq!(
        comparison.changes[0].change,
        "verdict SUSPICIOUS -> OK; status 'old status' -> 'all_resolved=true; 1/1 resolved'"
    );
    assert_eq!(comparison.missing_probes[0].id, "gone.probe");
    let markdown = std::fs::read_to_string(&outcome_b.md_path).unwrap();
    assert!(markdown.contains("## Diff vs baseline"));
    assert!(markdown.contains("2 identical, 1 changed, 0 new, 1 missing"));
    assert!(markdown.contains("| meta.doctor | `doctor` | SUSPICIOUS | OK |"));
    assert!(markdown.contains("- Baseline probes not in current run: `gone.probe`"));
}

#[test]
fn run_aborts_on_kernel_xid_after_probe() {
    let dir = TestDir::new("run-xid");
    let options = meta_options(dir.path(), Some("xid"));
    let since_calls = Arc::new(AtomicUsize::new(0));
    let since_calls_clone = Arc::clone(&since_calls);
    let exec = FakeExecutor::new(move |argv, _env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            return healthy_smi_reply(argv);
        }
        if first.ends_with("journalctl") {
            if argv.iter().any(|arg| arg == "--since") {
                let call = since_calls_clone.fetch_add(1, Ordering::SeqCst);
                if call == 0 {
                    cmd_result("clean\n", 0, "")
                } else {
                    cmd_result(
                        "NVRM: Xid (PCI:0000:01:00): 62, pid=123, name=nvoc-cli\n",
                        0,
                        "",
                    )
                }
            } else {
                cmd_result("baseline clean\n", 0, "")
            }
        } else {
            fake_cli_reply(argv)
        }
    });
    let deps = deps_with_journal(&exec, true);
    let outcome = run_with_deps(&options, &deps)
        .expect("xid abort report")
        .into_single();
    assert_eq!(outcome.exit_code, EXIT_ABORTED_XID);
    assert_eq!(outcome.run_status, "ABORTED_XID");
    assert_eq!(outcome.exit_code, 3);
    let reason = outcome.abort_reason.as_deref().unwrap();
    assert!(reason.contains("after probe meta.doctor"), "{reason}");

    let report = &outcome.report;
    assert_eq!(report.probes.len(), 3);
    assert_eq!(report.probes[0].id, "meta.doctor");
    assert_eq!(report.probes[0].verdict, "ABORTED_XID");
    assert_eq!(report.probes[0].rc, Some(0));
    assert!(report.probes[0].xid_check.checked);
    assert_eq!(
        report.probes[0].xid_check.backend.as_deref(),
        Some("journalctl")
    );
    assert_eq!(report.probes[0].xid_check.hits.len(), 1);
    assert!(report.probes[0].xid_check.hits[0].contains("Xid"));
    assert!(
        report.probes[0]
            .verdict_reason
            .starts_with("Xid / PMU has halted / RESET_REQUIRED detected after probe:")
    );
    for record in &report.probes[1..] {
        assert_eq!(record.verdict, "NOT_RUN");
        assert_eq!(record.status, "not-run");
        assert!(record.invocation.is_empty());
        assert!(!record.xid_check.checked);
        assert_eq!(record.error.as_deref(), Some(reason));
    }
    assert_eq!(report.xid_events.len(), 1);
    assert_eq!(report.xid_events[0].phase, "probe");
    assert_eq!(
        report.xid_events[0].probe_id.as_deref(),
        Some("meta.doctor")
    );
    assert_eq!(report.xid_events[0].source, "journalctl");
    assert_eq!(
        report.runner.xid_guard_summary,
        "journalctl 1: Xid hit after probe meta.doctor (1 lines)"
    );
    assert_eq!(report.summary.executed, 1);
    assert_eq!(report.summary.not_run, 2);
    assert_eq!(report.summary.verdict_counts.aborted_xid, 1);
    assert_eq!(report.summary.verdict_counts.not_run, 2);
    let markdown = std::fs::read_to_string(&outcome.md_path).unwrap();
    assert!(markdown.contains("Run status: **ABORTED_XID** (exit code 3)"));
    assert!(markdown.contains("Abort reason: Xid / PMU has halted"));
}

#[test]
fn run_scans_cli_output_for_xid_when_kernel_guard_disabled() {
    let dir = TestDir::new("run-cli-xid");
    let mut options = meta_options(dir.path(), None);
    options.no_xid_check = true;
    let doctor_calls = Arc::new(AtomicUsize::new(0));
    let doctor_calls_clone = Arc::clone(&doctor_calls);
    let exec = FakeExecutor::new(move |argv, _env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            return healthy_smi_reply(argv);
        }
        if first.ends_with("journalctl") {
            panic!("journalctl must not be invoked when --no-xid-check is set");
        }
        if command_of(argv) == "doctor" {
            let call = doctor_calls_clone.fetch_add(1, Ordering::SeqCst);
            if call == 0 {
                return cmd_result(&doctor_payload(), 0, "");
            }
            return cmd_result(
                "{\"ok\":true,\"results\":[{\"ok\":true,\"output\":{\"note\":\"NVRM: Xid (PCI:0000:01:00): 62\"}}]}",
                0,
                "",
            );
        }
        fake_cli_reply(argv)
    });
    let deps = deps_with_journal(&exec, true);
    let outcome = run_with_deps(&options, &deps)
        .expect("cli xid abort")
        .into_single();
    assert_eq!(outcome.exit_code, 3);
    assert_eq!(outcome.run_status, "ABORTED_XID");
    let record = &outcome.report.probes[0];
    assert_eq!(record.verdict, "ABORTED_XID");
    assert!(!record.xid_check.checked);
    assert_eq!(record.xid_check.backend.as_deref(), Some("disabled"));
    assert_eq!(record.xid_check.hits.len(), 1);
    assert!(record.xid_check.hits[0].starts_with("cli_output: "));
    assert_eq!(outcome.report.xid_events[0].source, "cli_output");
    assert_eq!(outcome.report.probes[1].verdict, "NOT_RUN");
    assert_eq!(
        outcome.report.runner.xid_guard_summary,
        "cli_output 1: Xid hit after probe meta.doctor (1 lines)"
    );
    assert_eq!(outcome.report.runner.xid_guard_backend, "disabled");
}

#[test]
fn run_reports_unhealthy_gpu_and_guard_unavailable() {
    let dir = TestDir::new("run-health");
    let mut options = meta_options(dir.path(), None);
    options.no_xid_check = true;
    let exec = FakeExecutor::new(|argv, _env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            if argv.iter().any(|arg| arg.contains("--query-gpu")) {
                cmd_result(
                    "NVIDIA GB10, GPU-x, 620.73.04, vbios, pci, P8, 40, 20 W, 1, None",
                    0,
                    "",
                )
            } else {
                cmd_result("GPU requires a reset", 0, "")
            }
        } else {
            panic!("CLI must not be invoked on unhealthy GPU");
        }
    });
    let deps = deps_with_journal(&exec, false);
    let outcome = run_with_deps(&options, &deps)
        .expect("unhealthy report")
        .into_single();
    assert_eq!(outcome.exit_code, EXIT_GPU_UNHEALTHY);
    assert_eq!(outcome.run_status, "GPU_UNHEALTHY");
    assert_eq!(
        outcome.abort_reason.as_deref(),
        Some("unhealthy marker: requires a reset")
    );
    assert_eq!(outcome.report.probes.len(), 3);
    assert!(
        outcome
            .report
            .probes
            .iter()
            .all(|record| record.verdict == "NOT_RUN")
    );
    assert_eq!(outcome.report.summary.executed, 0);
    assert_eq!(outcome.report.summary.not_run, 3);
    assert!(outcome.json_path.is_file());
    assert!(outcome.md_path.is_file());

    // Kernel-log guard absence is a strict preflight error only on Linux,
    // where journalctl/dmesg are the expected backend. Non-Linux hosts
    // auto-disable the kernel-log guard with an explicit note (tested below).
    if cfg!(target_os = "linux") {
        let dir2 = TestDir::new("run-guard-unavailable");
        let options2 = meta_options(dir2.path(), None);
        let panic_exec =
            FakeExecutor::new(|_argv, _env| panic!("no process should run without guard"));
        let deps2 = deps_with_journal(&panic_exec, false);
        let outcome2 = run_with_deps(&options2, &deps2)
            .expect("guard unavailable report")
            .into_single();
        assert_eq!(outcome2.exit_code, EXIT_PREFLIGHT);
        assert_eq!(outcome2.run_status, "XID_GUARD_UNAVAILABLE");
        let reason = outcome2.abort_reason.as_deref().unwrap();
        assert!(reason.contains("cannot read kernel log"), "{reason}");
        assert_eq!(outcome2.report.runner.xid_guard_backend, "unavailable");
        assert!(
            outcome2
                .report
                .runner
                .xid_guard_summary
                .starts_with("unavailable:")
        );
        assert_eq!(outcome2.report.probes.len(), 3);
        assert!(
            outcome2
                .report
                .probes
                .iter()
                .all(|record| record.verdict == "NOT_RUN")
        );
        assert_eq!(outcome2.report.summary.not_run, 3);
        assert_eq!(outcome2.report.gpu_slug, "gpu-0xf0100");
        let file_name = outcome2.json_path.file_name().unwrap().to_string_lossy();
        assert!(
            file_name.starts_with("nvapi-compat-gpu-0xf0100-"),
            "{file_name}"
        );
        assert!(outcome2.json_path.is_file());
        assert!(outcome2.md_path.is_file());
    }
}

#[cfg(not(target_os = "linux"))]
#[test]
fn run_auto_disables_kernel_xid_guard_on_non_linux_with_note() {
    let dir = TestDir::new("run-auto-disable-xid");
    let options = meta_options(dir.path(), None);
    let observed_commands: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let observed_commands_clone = Arc::clone(&observed_commands);
    let exec = FakeExecutor::new(move |argv, _env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            return healthy_smi_reply(argv);
        }
        if first.ends_with("journalctl") || first.ends_with("dmesg") {
            panic!("kernel-log guard must be auto-disabled on non-Linux");
        }
        observed_commands_clone
            .lock()
            .unwrap()
            .push(command_of(argv).to_string());
        fake_cli_reply(argv)
    });
    let deps = deps_with_journal(&exec, false);
    let outcome = run_with_deps(&options, &deps)
        .expect("auto-disabled guard run")
        .into_single();
    assert_eq!(outcome.exit_code, 0);
    assert_eq!(outcome.run_status, "COMPLETED");
    let report = &outcome.report;
    assert_eq!(report.probes.len(), 3);
    assert!(
        report
            .probes
            .iter()
            .all(|record| record.verdict == "OK" && !record.xid_check.checked)
    );
    assert_eq!(
        report.probes[0].xid_check.backend.as_deref(),
        Some("disabled (non-linux)")
    );
    assert!(!report.runner.xid_check_enabled);
    assert_eq!(report.runner.xid_guard_backend, "disabled (non-linux)");
    assert!(
        report
            .runner
            .xid_guard_summary
            .contains("auto-disabled on non-linux"),
        "{}",
        report.runner.xid_guard_summary
    );
    assert!(
        report.runner.xid_guard_summary.contains("Linux-only"),
        "{}",
        report.runner.xid_guard_summary
    );
    assert!(
        report
            .runner
            .xid_guard_summary
            .contains("CLI output is still scanned"),
        "{}",
        report.runner.xid_guard_summary
    );
    assert!(report.xid_events.is_empty());
    // Journalctl/dmesg were never spawned, while all meta probes ran.
    assert!(
        observed_commands
            .lock()
            .unwrap()
            .iter()
            .any(|command| command == "doctor")
    );
}

#[cfg(not(target_os = "linux"))]
#[test]
fn run_auto_disabled_guard_still_scans_cli_output_for_xid() {
    let dir = TestDir::new("run-auto-disable-cli-xid");
    let options = meta_options(dir.path(), None);
    let doctor_calls = Arc::new(AtomicUsize::new(0));
    let doctor_calls_clone = Arc::clone(&doctor_calls);
    let exec = FakeExecutor::new(move |argv, _env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            return healthy_smi_reply(argv);
        }
        if first.ends_with("journalctl") || first.ends_with("dmesg") {
            panic!("kernel-log guard must be auto-disabled on non-Linux");
        }
        if command_of(argv) == "doctor" {
            let call = doctor_calls_clone.fetch_add(1, Ordering::SeqCst);
            if call == 0 {
                return cmd_result(&doctor_payload(), 0, "");
            }
            return cmd_result(
                "{\"ok\":true,\"results\":[{\"ok\":true,\"output\":{\"note\":\"NVRM: Xid (PCI:0000:01:00): 62\"}}]}",
                0,
                "",
            );
        }
        fake_cli_reply(argv)
    });
    let deps = deps_with_journal(&exec, false);
    let outcome = run_with_deps(&options, &deps)
        .expect("auto-disabled cli xid abort")
        .into_single();
    assert_eq!(outcome.exit_code, 3);
    assert_eq!(outcome.run_status, "ABORTED_XID");
    let record = &outcome.report.probes[0];
    assert_eq!(record.verdict, "ABORTED_XID");
    assert!(!record.xid_check.checked);
    assert_eq!(
        record.xid_check.backend.as_deref(),
        Some("disabled (non-linux)")
    );
    assert_eq!(record.xid_check.hits.len(), 1);
    assert!(record.xid_check.hits[0].starts_with("cli_output: "));
    assert_eq!(outcome.report.xid_events[0].source, "cli_output");
    assert_eq!(outcome.report.probes[1].verdict, "NOT_RUN");
}

#[test]
fn run_usage_and_baseline_errors_return_err_without_report() {
    let dir = TestDir::new("run-errors");
    let panic_exec = FakeExecutor::new(|_argv, _env| panic!("should not spawn"));

    let mut bad_timeout = meta_options(dir.path(), None);
    bad_timeout.timeout_s = 0.0;
    let err = run_with_deps(&bad_timeout, &deps_with_journal(&panic_exec, false)).unwrap_err();
    assert_eq!(err.exit_code(), 2);
    assert!(err.message().contains("--timeout must be positive"));

    let mut bad_family = meta_options(dir.path(), None);
    bad_family.only_family = vec!["bogus".to_string()];
    let err = run_with_deps(&bad_family, &deps_with_journal(&panic_exec, false)).unwrap_err();
    assert!(err.message().contains("invalid family 'bogus'"));

    let mut missing_cli = meta_options(dir.path(), None);
    missing_cli.cli = PathBuf::from("/definitely/not/a/real/nvoc-cli");
    let err = run_with_deps(&missing_cli, &deps_with_journal(&panic_exec, false)).unwrap_err();
    assert!(
        err.message()
            .contains("CLI binary not found or not executable")
    );

    let mut missing_baseline = meta_options(dir.path(), None);
    missing_baseline.compare = Some(dir.path().join("missing-baseline.json"));
    let err = run_with_deps(&missing_baseline, &deps_with_journal(&panic_exec, false)).unwrap_err();
    assert!(err.message().contains("baseline file not found"));

    let bad_baseline = dir.path().join("bad-baseline.json");
    std::fs::write(&bad_baseline, "{\"schema\":\"x\"}").unwrap();
    let mut invalid_baseline = meta_options(dir.path(), None);
    invalid_baseline.compare = Some(bad_baseline);
    let err = run_with_deps(&invalid_baseline, &deps_with_journal(&panic_exec, false)).unwrap_err();
    assert!(err.message().contains("missing probes[]"));

    let out_file = dir.path().join("not-a-dir");
    std::fs::write(&out_file, "file").unwrap();
    let mut bad_out = meta_options(&out_file, None);
    bad_out.out_dir = out_file;
    let err = run_with_deps(&bad_out, &deps_with_journal(&panic_exec, false)).unwrap_err();
    assert!(err.message().contains("cannot create output directory"));
}

#[test]
fn numeric_sentinels_are_scoped_to_power_context_and_skip_indices() {
    // VFE equation/mask indices legitimately contain 1001 — not a power
    // sentinel. The VFE probe must stay clean.
    let vfe = probe("voltage.get-vfe-tables");
    let vfe_output = json!({
        "equ_control": {
            "entries": [{"index": 1001, "type_raw": 2, "dwords": [1, 2, 3]}],
            "mask_bits": [1001],
        },
        "equ_info": {"entries": [{"index": 3}]},
        "failed_tables": [],
        "partial": false,
    });
    let checks = run_sanity_checks(vfe, &vfe_output, None);
    assert!(checks.is_empty(), "{checks:?}");

    // Power/watt fields (and power-family probes) still surface sentinels,
    // including the watts form 1001 of the 1_001_000 mW marker.
    let info = probe("info.get-info");
    let checks = run_sanity_checks(info, &json!({"watt": 1001}), None);
    assert!(
        checks
            .iter()
            .any(|check| check.contains("unbounded sentinel")),
        "{checks:?}"
    );
    let checks = run_sanity_checks(info, &json!({"index": 1001}), None);
    assert!(checks.is_empty(), "{checks:?}");
    // Raw control.values (positional driver array) and `*_raw` / display
    // annotations legitimately carry sentinel values and must stay clean.
    let checks = run_sanity_checks(
        probe("power.get-pwr-cur-info"),
        &json!({"control": {"values": [5001000, 265000]}}),
        None,
    );
    assert!(checks.is_empty(), "{checks:?}");

    let raw_pwr_cur = json!({
        "policies": [
            {
                "index": 2,
                "policy_id": 21,
                "subtype": 10,
                "min_raw": 0,
                "default_raw": 5001000,
                "max_raw": 5001000,
                "current_raw": 5001000,
                "display": "unbounded sentinel (no real limit): min 0 raw / default 5001000 raw (sentinel) / current 5001000 raw (live sentinel) / max 5001000 raw (sentinel/unbounded)",
            }
        ],
        "control": {"values": [5001000], "compact_geometry": true},
    });
    let checks = run_sanity_checks(probe("power.get-pwr-cur-info"), &raw_pwr_cur, None);
    assert!(checks.is_empty(), "{checks:?}");
    let record = evaluate(
        probe("power.get-pwr-cur-info"),
        &run_result(raw_pwr_cur, 0, true, None),
    );
    assert_eq!(record.verdict, "OK", "{}", record.verdict_reason);

    // Fixed top-level OCP summaries: sentinel mA/A fields are null, raw
    // driver values stay under *_raw, and the explanatory display is exempt.
    let sanitized_pwr_cur = json!({
        "nvvdd_ocp": {
            "index": 13,
            "identity": "(13,19)",
            "default_raw": 135000,
            "max_raw": 135000,
            "default_mA": 135000,
            "max_mA": 135000,
            "default_A": 135.0,
            "max_A": 135.0,
            "is_unbounded_sentinel": false,
            "unbounded": false,
            "display": "default 135.000 A / max 135.000 A",
        },
        "msvdd_ocp": {
            "index": 12,
            "identity": "(14,19)",
            "default_raw": 5001000,
            "max_raw": 5001000,
            "default_mA": null,
            "max_mA": null,
            "default_A": null,
            "max_A": null,
            "is_unbounded_sentinel": true,
            "unbounded": true,
            "display": "unbounded sentinel (no real limit): default 5001000 raw (sentinel) / max 5001000 raw (sentinel/unbounded)",
        },
        "control": {"values": [5001000], "compact_geometry": true},
    });
    let checks = run_sanity_checks(probe("power.get-pwr-cur-info"), &sanitized_pwr_cur, None);
    assert!(checks.is_empty(), "{checks:?}");
    let record = evaluate(
        probe("power.get-pwr-cur-info"),
        &run_result(sanitized_pwr_cur, 0, true, None),
    );
    assert_eq!(record.verdict, "OK", "{}", record.verdict_reason);

    // All-skipped no-arg freq status is now an explained capability refusal.
    let freq_status = probe("vfp.get-private-freq-domain-status");
    let record = evaluate(
        freq_status,
        &run_result(
            json!({
                "supported": false,
                "freqs": [],
                "skipped_unreadable": ["Gpc(bit 0)", "Xbar(bit 1)"],
                "freq_ranges": [],
                "reason": "MEASURE_FREQ returned no frequencies: all requested clock domains were skipped",
            }),
            0,
            true,
            None,
        ),
    );
    assert_eq!(record.verdict, "UNSUPPORTED");
    assert!(record.verdict_reason.contains("clean capability refusal"));

    let raw_power_control = json!({
        "class": 1,
        "rows": [
            {
                "channel": 5,
                "identity": 19,
                "identity_role": "policyId mirror row (SET refuses)",
                "writable": false,
                "request_raw": 5001000,
                "display": "unbounded sentinel 5001000 raw (not a real limit; mirror row SET refuses)",
            }
        ],
        "hint": "class=1 mirror-only.",
    });
    let checks = run_sanity_checks(probe("power.get-power-control"), &raw_power_control, None);
    assert!(checks.is_empty(), "{checks:?}");
    let record = evaluate(
        probe("power.get-power-control"),
        &run_result(raw_power_control, 0, true, None),
    );
    assert_eq!(record.verdict, "OK", "{}", record.verdict_reason);
}

#[test]
fn pstate_lock_sanity_rejects_unfiltered_nonlock_entry_and_accepts_filtered_shape() {
    let lock = probe("clock.get-pstate-lock");
    // Raw live Turing 620.70.10 shape: {type:0x54, pstate:0} is a non-lock row.
    let filtered = json!({
        "supported": true,
        "locked_pstates": [],
        "lock_entries": [
            {"type": 0x54, "type_hex": "0x54", "pstate": 0, "locked": false}
        ],
        "pstates": [],
        "missing_domains": [],
    });
    let checks = run_sanity_checks(lock, &filtered, None);
    assert!(checks.is_empty(), "{checks:?}");

    let with_real_lock = json!({
        "supported": true,
        "locked_pstates": [3],
        "lock_entries": [
            {"type": 0x54, "type_hex": "0x54", "pstate": 0, "locked": false},
            {"type": 0x1A, "type_hex": "0x1A", "pstate": 3, "locked": true},
        ],
        "pstates": [],
        "missing_domains": [],
    });
    let checks = run_sanity_checks(lock, &with_real_lock, None);
    assert!(checks.is_empty(), "{checks:?}");

    // Old-bug shape: phantom P0 lock from non-lock type 0x54.
    let phantom = json!({
        "supported": true,
        "locked_pstates": [0],
        "lock_entries": [
            {"type": 0x54, "type_hex": "0x54", "pstate": 0, "locked": false}
        ],
        "pstates": [{"pstate": "P0", "locked": true}],
        "missing_domains": [],
    });
    let checks = run_sanity_checks(lock, &phantom, None);
    assert!(
        checks
            .iter()
            .any(|c| c.contains("disagrees with lock_entries")),
        "{checks:?}"
    );
    let mislabeled = json!({
        "supported": true,
        "locked_pstates": [0],
        "lock_entries": [
            {"type": 0x54, "type_hex": "0x54", "pstate": 0, "locked": true}
        ],
    });
    let checks = run_sanity_checks(lock, &mislabeled, None);
    assert!(
        checks.iter().any(|c| c.contains("non-lock type 0x54")),
        "{checks:?}"
    );
}

#[test]
fn pcie_info_sanity_accepts_sentinels_and_flags_shape_violations() {
    let info = probe("info.get-info");
    let record = |generation: u32| {
        json!({
            "speed_max": 8000,
            "gen_b": generation,
            "width_max": 8,
            "flags_b": 1,
            "speed_a": 8000,
            "gen_a": generation,
            "width_a": 8,
            "flags_a": 1,
        })
    };
    let valid = json!({
        "pcie_info": {
            "stamp": 0x400B4,
            "version": 4,
            "records": [record(0xFFFFFFFFu32), record(4), record(4), record(4), record(4)],
            "trailer": {
                "a4": 0,
                "a8": 0,
                "flags_ac": 0,
                "flag_ac_bit0": false,
                "mode_b0": 0,
            },
            "trailer_may_be_zero": true,
        },
        "pcie_ltr": {
            "flags": 7,
            "flag_bits": [true, true, true],
            "value_a": 0,
            "scale_a": 0,
            "value_b": 0,
            "scale_b": 0,
        },
    });
    let checks = run_sanity_checks(info, &valid, None);
    assert!(checks.is_empty(), "{checks:?}");

    let mut bad_width = valid.clone();
    bad_width["pcie_info"]["records"][0]["width_max"] = json!(64);
    let checks = run_sanity_checks(info, &bad_width, None);
    assert!(
        checks.iter().any(|c| c.contains("exceeds 6-bit width")),
        "{checks:?}"
    );

    let mut bad_stamp = valid.clone();
    bad_stamp["pcie_info"]["stamp"] = json!(0x300B0);
    let checks = run_sanity_checks(info, &bad_stamp, None);
    assert!(
        checks.iter().any(|c| c.contains("stamp mismatch")),
        "{checks:?}"
    );

    let mut bad_len = valid.clone();
    bad_len["pcie_info"]["records"] = json!([record(4)]);
    let checks = run_sanity_checks(info, &bad_len, None);
    assert!(
        checks.iter().any(|c| c.contains("records length Some(1)")),
        "{checks:?}"
    );

    let mut bad_ltr = valid.clone();
    bad_ltr["pcie_ltr"]["flags"] = json!(0x80);
    let checks = run_sanity_checks(info, &bad_ltr, None);
    assert!(checks.iter().any(|c| c.contains("bits 3..7")), "{checks:?}");

    // Role-labeled topology: upstream root-port gen4 x32 may exceed the GPU
    // max (NVML max_pcie_link_gen=3); only records labeled gpu_endpoint are
    // cross-checked against the GPU capability.
    let roles_output = json!({
        "max_pcie_link_gen": 3,
        "pcie_info": {
            "stamp": 0x400B4,
            "version": 4,
            "records": [
                {
                    "speed_max": 16000, "gen_b": 4, "width_max": 32, "flags_b": 1,
                    "speed_a": 2500, "gen_a": 1, "width_a": 16, "flags_a": 0,
                    "role": "upstream_bridge",
                },
                {
                    "speed_max": 8000, "gen_b": 3, "width_max": 16, "flags_b": 3,
                    "speed_a": 2500, "gen_a": 1, "width_a": 16, "flags_a": 0,
                    "role": "gpu_endpoint",
                },
                record(3), record(4), record(3),
            ],
            "trailer": {
                "a4": 0, "a8": 0, "flags_ac": 0,
                "flag_ac_bit0": false, "mode_b0": 0,
            },
            "trailer_may_be_zero": true,
        },
        "pcie_link_roles": {
            "gpu_endpoint_record_indices": [1],
            "upstream_bridge_record_indices": [0],
            "ambiguous_record_indices": [],
            "unmatched_record_indices": [2, 3, 4],
        },
    });
    let checks = run_sanity_checks(probe("info.get-info"), &roles_output, None);
    assert!(
        !checks.iter().any(|c| c.contains("GetPCIEInfo")),
        "{checks:?}"
    );

    let mut bad_gpu_role = roles_output.clone();
    bad_gpu_role["pcie_link_roles"]["gpu_endpoint_record_indices"] = json!([3]);
    let checks = run_sanity_checks(probe("info.get-info"), &bad_gpu_role, None);
    assert!(
        checks
            .iter()
            .any(|c| c.contains("GPU-endpoint records[3].gen_b=4")
                && c.contains("max_pcie_link_gen=3")),
        "{checks:?}"
    );

    let mut no_gpu_role = roles_output.clone();
    no_gpu_role["pcie_link_roles"]["gpu_endpoint_record_indices"] = json!([]);
    let checks = run_sanity_checks(probe("info.get-info"), &no_gpu_role, None);
    assert!(
        checks
            .iter()
            .any(|c| c.contains("gpu_endpoint_record_indices is empty")),
        "{checks:?}"
    );

    let status = probe("info.get-status");
    let checks = run_sanity_checks(
        status,
        &json!({"pcie_link_switch_error_info": {"value_a": 0, "value_b": 42}}),
        None,
    );
    assert!(checks.is_empty(), "{checks:?}");
    let checks = run_sanity_checks(
        status,
        &json!({"pcie_link_switch_error_info": {"value_a": 0}}),
        None,
    );
    assert!(
        checks.iter().any(|c| c.contains("missing numeric value_b")),
        "{checks:?}"
    );
}

#[test]
fn power_rail_mismatch_ignores_low_idle_draw() {
    let status = probe("info.get-status");
    // GB10 idle P8: 8.6 W across two rails vs 5.4 W NVML draw is not flagged.
    let checks = run_sanity_checks(
        status,
        &json!({"power_rails_w": {"a": 0.8, "b": 7.8}, "power_draw_w": 5.4}),
        None,
    );
    assert!(checks.is_empty(), "{checks:?}");
    // At meaningful load (>10 W) the >1.5x mismatch still flags.
    let checks = run_sanity_checks(
        status,
        &json!({"power_rails_w": {"a": 20.0, "b": 20.0}, "power_draw_w": 18.0}),
        None,
    );
    assert!(
        checks
            .iter()
            .any(|check| check.contains("power_rails_w sum 40.00 W")),
        "{checks:?}"
    );
}

#[test]
fn h100_nvml_adaptation_outputs_classify_cleanly() {
    // Unsupported NVML surfaces become clean capability refusals instead of
    // ERROR or silent empty output.
    for id in [
        "clock.get-pstate-freq-range",
        "clock.get-supported-legacy-application-freq",
        "thermal-fan.fan-info-nvml",
        "thermal-fan.get-fan-info",
        "info.get-throttle-reasons",
        "perf.get-autoboost-status",
        "perf.get-autoboost-support",
    ] {
        let entry = probe(id);
        let record = evaluate(
            entry,
            &run_result(
                json!({
                    "supported": false,
                    "reason": "NVML num_fans for GPU 1: NotSupported (not available)",
                }),
                0,
                true,
                None,
            ),
        );
        assert_eq!(record.verdict, "UNSUPPORTED", "{id}");
        assert!(
            record.verdict_reason.contains("NotSupported"),
            "{id}: {}",
            record.verdict_reason
        );
    }

    // Genuine empty legacy app-clock list remains suspicious; fanless
    // count=0 with a note is a successful response.
    let legacy = probe("clock.get-supported-legacy-application-freq");
    let record = evaluate(legacy, &run_result(json!([]), 0, true, None));
    assert_eq!(record.verdict, "SUSPICIOUS");
    let fan = probe("thermal-fan.fan-info-nvml");
    let record = evaluate(
        fan,
        &run_result(
            json!({
                "count": 0,
                "min_percent": null,
                "max_percent": null,
                "current_percent": null,
                "note": "NVML reports 0 fans (fanless/passive GPU)",
            }),
            0,
            true,
            None,
        ),
    );
    assert_eq!(record.verdict, "OK", "{}", record.verdict_reason);

    // P-State row with explicitly unsupported memory domain is OK; supported
    // 0/0 stays suspicious.
    let pstate = probe("clock.get-pstate-freq-range");
    let row_unsupported = json!([{
        "pstate": "P0",
        "min_core_mhz": 345,
        "max_core_mhz": 1980,
        "min_memory_mhz": 0,
        "max_memory_mhz": 0,
        "core_clock_supported": true,
        "memory_clock_supported": false,
        "core_clock_error": null,
        "memory_clock_error": "NVML P-State memory clock range: NotSupported",
    }]);
    let record = evaluate(pstate, &run_result(row_unsupported, 0, true, None));
    assert_eq!(record.verdict, "OK", "{}", record.verdict_reason);
    let row_supported = json!([{
        "pstate": "P0",
        "min_core_mhz": 345,
        "max_core_mhz": 1980,
        "min_memory_mhz": 0,
        "max_memory_mhz": 0,
        "core_clock_supported": true,
        "memory_clock_supported": true,
    }]);
    let record = evaluate(pstate, &run_result(row_supported, 0, true, None));
    assert_eq!(record.verdict, "SUSPICIOUS");
    assert!(record.verdict_reason.contains("0/0"));

    // Full 11-bit event-reason output: Board Limit / Reliability are decoded,
    // raw mask and provenance are preserved in selected fields.
    let throttle = probe("info.get-throttle-reasons");
    let payload = json!({
        "supported": true,
        "reasons": [
            {"name": "GPU Idle", "active": false},
            {"name": "Board Limit", "active": false},
            {"name": "Reliability", "active": true},
        ],
        "active_mask": 0x400,
        "active_mask_hex": "0x0000000000000400",
        "unknown_active_bits": 0,
        "unknown_active_bits_hex": "0x0000000000000000",
        "reason_source": "nvmlDeviceGetCurrentClocksEventReasons",
        "violation": {
            "entries": [
                {"name": "Pwr", "seconds": null, "error": "NVML violation_status Pwr: NotSupported"}
            ],
            "since": null,
        },
        "reason_bit_limitation": "all 11 known bits decoded",
    });
    let record = evaluate(throttle, &run_result(payload, 0, true, None));
    assert_eq!(record.verdict, "OK", "{}", record.verdict_reason);
    assert_eq!(record.selected_fields["active_mask"], json!(0x400));
    assert_eq!(
        record.selected_fields["reason_source"],
        json!("nvmlDeviceGetCurrentClocksEventReasons")
    );
    assert_eq!(record.selected_fields["unknown_active_bits"], json!(0));
    assert!(
        record.selected_fields["violation"]["entries"][0]["error"]
            .as_str()
            .is_some_and(|e| e.contains("NotSupported"))
    );
}

#[test]
fn explicit_reason_turns_supported_false_refusals_clean() {
    let legacy = probe("voltage.get-legacy-gpc-rail-volt-range");
    let record = evaluate(
        legacy,
        &run_result(
            json!({
                "ranges": [],
                "supported": false,
                "reason": "Pstates20 baseVoltage exposes no Core/GPC entries on GB10",
            }),
            0,
            true,
            None,
        ),
    );
    assert_eq!(record.verdict, "UNSUPPORTED");
    assert!(
        record
            .verdict_reason
            .contains("Pstates20 baseVoltage exposes no Core/GPC"),
        "{}",
        record.verdict_reason
    );

    let domain = probe("vfp.freq-domain-status-domain0");
    let record = evaluate(
        domain,
        &run_result(
            json!({
                "supported": false,
                "domain_bit": 0,
                "reason": "counter-based MEASURE_FREQ is blocked on GB10",
            }),
            0,
            true,
            None,
        ),
    );
    assert_eq!(record.verdict, "UNSUPPORTED");
    assert!(
        record
            .verdict_reason
            .contains("counter-based MEASURE_FREQ is blocked"),
        "{}",
        record.verdict_reason
    );
}

#[test]
fn sanity_exempts_self_disclosed_rail_mismatch_and_probed_i2c_scan() {
    let rails = json!({
        "power_draw_w": 20.0,
        "power_rails_w": { "Input": 40.0 },
    });
    let silent = run_sanity_checks(probe("info.get-status"), &rails, None);
    assert!(silent.iter().any(|c| c.contains("power_rails_w sum")));
    let annotated = run_sanity_checks(
        probe("info.get-status"),
        &json!({
            "power_draw_w": 20.0,
            "power_rails_w": { "Input": 40.0 },
            "power_rails_sum_mismatch": true,
            "power_rails_sum_note": "sum exceeds NVML draw; treat with caution",
        }),
        None,
    );
    assert!(annotated.is_empty(), "{annotated:?}");

    let scan = probe("info.get-i2c-scan");
    let fake = run_sanity_checks(scan, &json!({"count": 0}), None);
    assert!(fake.iter().any(|c| c.contains("fake-OK")));
    let probed = run_sanity_checks(
        scan,
        &json!({
            "count": 0,
            "probe_errors": 1,
            "last_probe_error": "NVAPI error: NvAPI_I2CReadEx failed: NVAPI_ERROR (-1)",
        }),
        None,
    );
    assert!(probed.is_empty(), "{probed:?}");

    // A descriptive ceiling_note mentioning the 5001 W sentinel must not be
    // flagged as a measured sentinel value.
    let ceiling = probe("power.get-power-ceiling");
    for note in [
        "driver row max is unbounded sentinel 5001 W; numeric ceiling unavailable",
        "unbounded sentinel 5001000 raw maps to 5001 W (no real limit)",
    ] {
        let checks = run_sanity_checks(
            ceiling,
            &json!({
                "unbounded": true,
                "ceiling_watt": null,
                "ceiling_note": note,
            }),
            None,
        );
        assert!(checks.is_empty(), "{checks:?}");
    }
    let measured = run_sanity_checks(ceiling, &json!({"ceiling_watt": 5001.0}), None);
    assert!(
        measured.iter().any(|c| c.contains("unbounded sentinel")),
        "{measured:?}"
    );
}

#[test]
fn preflight_parser_fails_closed_on_partial_or_malformed_enumeration() {
    let top_failed = json!({
        "ok": false,
        "error": {"message": "NVAPI unavailable"},
        "results": [{"ok": true, "gpu_id": 0x100, "output": {"gpu_id": 0x100}}],
    });
    let err = parse_gpu_list_candidates(&top_failed.to_string()).unwrap_err();
    assert!(err.contains("ok=true"), "{err}");
    assert!(err.contains("NVAPI unavailable"), "{err}");

    let partial = json!({
        "ok": true,
        "results": [
            {"ok": true, "gpu_id": 0x100, "output": {"gpu_id": 0x100}},
            {"ok": false, "error": "gpu lost", "gpu_id": 0x200},
        ],
    });
    let err = parse_gpu_list_candidates(&partial.to_string()).unwrap_err();
    assert!(err.contains("partial/invalid"), "{err}");
    assert!(err.contains("results[1]"), "{err}");
    assert!(err.contains("gpu lost"), "{err}");

    let mismatch = json!({
        "ok": true,
        "results": [{
            "ok": true,
            "gpu_id": 0x100,
            "output": {"gpu_id": 0x200},
        }],
    });
    let err = parse_gpu_list_candidates(&mismatch.to_string()).unwrap_err();
    assert!(err.contains("gpu_id mismatch"), "{err}");

    let duplicate = json!({
        "ok": true,
        "results": [
            {"ok": true, "gpu_id": 0x100, "output": {"gpu_id": 0x100}},
            {"ok": true, "gpu_id": 0x100, "output": {"gpu_id": 0x100}},
        ],
    });
    let err = parse_gpu_list_candidates(&duplicate.to_string()).unwrap_err();
    assert!(err.contains("duplicate gpu_id"), "{err}");

    let missing_id = json!({
        "ok": true,
        "results": [{"ok": true, "output": {"name": "GPU"}}],
    });
    let err = parse_gpu_list_candidates(&missing_id.to_string()).unwrap_err();
    assert!(err.contains("missing gpu_id"), "{err}");
}

#[test]
fn run_auto_selector_rejects_inconsistent_health_and_nvapi_inventory() {
    let dir = TestDir::new("run-inventory-mismatch");
    let mut options = meta_options(dir.path(), None);
    options.gpu = None;
    let exec = FakeExecutor::new(|argv, _env| {
        let first = argv.first().map(String::as_str).unwrap_or("");
        if first == "nvidia-smi" {
            return healthy_smi_reply(argv);
        }
        if first.ends_with("journalctl") || first.ends_with("dmesg") {
            return cmd_result("clean\n", 0, "");
        }
        if command_of(argv) == "get-gpu-list" {
            return two_h100_gpu_list();
        }
        panic!("inventory mismatch must abort before probes: {argv:?}");
    });
    let deps = deps_with_journal(&exec, true);
    let outcome = run_with_deps(&options, &deps)
        .expect("inventory mismatch report")
        .into_single();
    assert_eq!(outcome.exit_code, EXIT_PREFLIGHT);
    assert_eq!(outcome.run_status, "GPU_ENUMERATION_FAILED");
    let reason = outcome.abort_reason.as_deref().unwrap();
    assert!(reason.contains("does not match nvidia-smi"), "{reason}");
    assert!(reason.contains("0xF0100"), "{reason}");
    assert!(
        reason.contains("0x9800") && reason.contains("0xD800"),
        "{reason}"
    );
    assert!(
        outcome
            .report
            .probes
            .iter()
            .all(|record| record.verdict == "NOT_RUN")
    );
}

#[test]
fn audit_selector_rejects_values_over_u32_max() {
    let err = parse_audit_selector("0x100000F01").unwrap_err();
    assert!(matches!(err, PreflightFailure::Usage(ref msg) if msg.contains("out of range")));
    assert_eq!(parse_audit_selector("0xF0100").unwrap(), 0xF0100);
    assert_eq!(parse_audit_selector("256").unwrap(), 256);
}

#[test]
fn judge_doctor_rejects_unverified_matrix_baseline_even_if_status_matched() {
    let payload = json!({
        "all_resolved": false,
        "interface_version": "r580_00 (driver 580.65.06)",
        "load_error": null,
        "platform": "linux",
        "compat_ok": true,
        "all_expected_resolved": true,
        "matrix_drift": false,
        "expected_missing": [],
        "matrix_baseline": "unmatched",
        "baseline_status": "matched",
        "matrix_summary": {
            "matrix_baseline": "unmatched",
            "baseline_status": "matched",
            "baseline_expected": 0,
            "baseline_resolved": 0,
            "unexpected_missing": [],
            "unexpected_present": [],
        },
        "entries": [
            {"id": "0x0150E828", "name": "NvAPI_Initialize", "resolved": true}
        ],
    });
    let (verdict, reason) = judge_doctor(&summarize_doctor(&payload));
    assert_eq!(verdict, "SUSPICIOUS", "{reason}");
    assert!(reason.contains("matrix_baseline=unmatched"), "{reason}");
}
