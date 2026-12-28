use super::*;

pub(super) fn exec_profile_capture_stock(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let store = profile_store(invocation)?;
    let (_, identity) = profile_live_identity(target)?;
    let mut backup = capture_backup_now(target, &identity, profile_now_utc()?)?;
    backup.note = option_one(invocation, "note").map(str::to_owned);
    let path = store.save_stock(&identity, &backup)?;
    Ok(json!({
        "stock": path.display().to_string(),
        "captured_utc": backup.captured_utc,
        "power_watts": backup.power_watts,
        "fan_curves": backup.fan_curves.len(),
    }))
}

pub(super) fn exec_profile_save(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let name = invocation.positionals[0].trim().to_owned();
    let store = profile_store(invocation)?;
    let (_, identity) = profile_live_identity(target)?;
    let domains_wanted = parse_domain_selection(invocation)?;
    let settings = run(target, QueryGpuSettings)?.output;
    let context = profile_capture_context(target, identity);
    let domains = capture_domains(&settings, &context, &domains_wanted);
    if domains.present().is_empty() {
        return Err(CliError::new(
            "nothing captured: the driver reported no values for the requested domains \
                     (capturing an empty profile would wipe those planes on apply)",
        ));
    }
    let baseline = capture_baseline(&settings, context.power.as_ref());
    let mut doc = new_profile_doc(
        name.clone(),
        option_one(invocation, "note").map(str::to_owned),
        &context,
        domains,
        Some(baseline),
        profile_now_utc()?,
    );
    if store.exists(&context.identity, &name) {
        let existing = store.load_profile(&context.identity, &name)?;
        doc.created_utc = existing.created_utc;
    }
    let path = store.save_profile(&context.identity, &doc)?;
    Ok(json!({
        "saved": path.display().to_string(),
        "name": doc.name,
        "domains": doc.domains.present().iter().map(|d| d.as_str()).collect::<Vec<_>>(),
        "uuid": context.identity.uuid,
        "degraded": context.identity.uuid.is_none(),
    }))
}

pub(super) fn exec_profile_list(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let store = profile_store(invocation)?;
    let (_, identity) = profile_live_identity(target)?;
    let listed = store.list_profiles(&identity)?;
    let active = store.active_name(&identity)?;
    let mut slots = Vec::new();
    let mut listable = 0usize;
    for entry in listed {
        match entry {
            Ok(doc) => {
                listable += 1;
                slots.push(json!({
                    "name": doc.name,
                    "domains": doc.domains.present().iter().map(|d| d.as_str()).collect::<Vec<_>>(),
                    "created_utc": doc.created_utc,
                    "updated_utc": doc.updated_utc,
                    "note": doc.note,
                    "active": active.as_deref() == Some(doc.name.as_str()),
                }));
            }
            Err(reason) => slots.push(json!({"error": reason})),
        }
    }
    // Snapshot presence probing must not abort the listing when a
    // legacy/incompatible snapshot cannot be parsed: report presence
    // from the filesystem and surface a warning diagnostic instead.
    let stock = store.stock_status(&identity);
    let backup = store.backup_last_status(&identity);
    let mut warnings = Vec::new();
    if let Some(err) = &stock.error {
        warnings.push(format!("stock.json unreadable: {err}"));
    }
    if let Some(err) = &backup.error {
        warnings.push(format!("backup-last.json unreadable: {err}"));
    }
    Ok(json!({
        "uuid": identity.uuid,
        "store": store.gpu_dir(&identity).display().to_string(),
        "stock_present": stock.present,
        "stock_loadable": stock.loadable,
        "stock_error": stock.error,
        "backup_last_present": backup.present,
        "backup_last_loadable": backup.loadable,
        "backup_last_error": backup.error,
        "listable_profiles": listable,
        "warnings": warnings,
        "active": active,
        "slots": slots,
    }))
}

pub(super) fn exec_profile_show(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let store = profile_store(invocation)?;
    let (_, identity) = profile_live_identity(target)?;
    let doc = store.load_profile(&identity, invocation.positionals[0].trim())?;
    serde_json::to_value(&doc).map_err(|e| CliError::new(format!("profile render failed: {e}")))
}

pub(super) fn exec_profile_diff(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let store = profile_store(invocation)?;
    let (_, identity) = profile_live_identity(target)?;
    let doc = store.load_profile(&identity, invocation.positionals[0].trim())?;
    let settings = run(target, QueryGpuSettings)?.output;
    let toprels = run(target, QueryTopRelsRelations)
        .map(|r| r.output)
        .unwrap_or_default();
    let clk_domains = run(target, QueryNvapiClkDomains)
        .ok()
        .and_then(|r| r.output);
    let vf_points = run(target, QueryNvapiClkVfPoints { include_raw: false })
        .ok()
        .and_then(|r| r.output);
    Ok(profile_diff_value(
        &doc,
        &settings,
        &toprels,
        clk_domains.as_ref(),
        vf_points.as_ref(),
    ))
}

pub(super) fn exec_profile_apply(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let store = profile_store(invocation)?;
    let (info, identity) = profile_live_identity(target)?;
    let doc = store.load_profile(&identity, invocation.positionals[0].trim())?;
    let gpu_type = fetch_gpu_type(&info).map_err(|e| CliError::new(e.to_string()))?;
    let options = PlanOptions {
        rebase: option_bool(invocation, "rebase", false)?,
    };
    let plan = build_plan(&doc, &identity, gpu_type, &options);
    if let Some(refusal) = plan.refusal() {
        return Err(CliError::new(format!(
            "profile-apply refused: {refusal}\n(re-run with --rebase to re-bind after a VBIOS flash / hardware change)"
        )));
    }
    let dry_run = option_bool(invocation, "dry-run", false)?;
    let verify = !option_bool(invocation, "no-verify", false)? || plan.identity.requires_verify();
    let rollback = !option_bool(invocation, "no-rollback", false)?;
    if dry_run {
        return Ok(json!({
            "dry_run": true,
            "profile": doc.name,
            "plan": plan_json(&plan),
        }));
    }
    let backup = capture_backup_now(target, &identity, profile_now_utc()?)?;
    store.save_backup_last(&identity, &backup)?;
    let report = execute_profile(
        target,
        &doc,
        &plan,
        &backup,
        ApplyOptions {
            verify,
            rollback_on_failure: rollback,
        },
    );
    if report.is_success() {
        store.set_active(&identity, Some(doc.name.as_str()))?;
    }
    Ok(json!({
        "profile": doc.name,
        "active_marker": report.is_success(),
        "rolled_back": report.rolled_back,
        "warnings": plan.warnings,
        "domains": report.outcomes.iter().map(|(domain, outcome)| {
            json!({"domain": domain.as_str(), "outcome": outcome_json(outcome)})
        }).collect::<Vec<_>>(),
        "backup_last": store.gpu_dir(&identity)
            .join(nvoc_core::profile::BACKUP_LAST_FILE).display().to_string(),
    }))
}

pub(super) fn exec_profile_restore_last(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let store = profile_store(invocation)?;
    let (_, identity) = profile_live_identity(target)?;
    let backup = store.load_backup_last(&identity)?.ok_or_else(|| {
        CliError::new(
            "no backup-last.json for this GPU: nothing to restore (apply a profile first)",
        )
    })?;
    let domains = nvoc_core::profile::backup_domains(&backup);
    if domains.is_empty() {
        return Err(CliError::new(
            "backup-last.json carries no restorable domains",
        ));
    }
    let notes =
        restore_backup(target, &backup, &domains).map_err(|e| CliError::new(e.to_string()))?;
    Ok(json!({
        "restored": domains.iter().map(|d| d.as_str()).collect::<Vec<_>>(),
        "captured_utc": backup.captured_utc,
        "notes": notes.iter()
            .map(|(d, m)| json!({"domain": d.as_str(), "note": m}))
            .collect::<Vec<_>>(),
    }))
}

pub(super) fn exec_profile_rename(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let store = profile_store(invocation)?;
    let (_, identity) = profile_live_identity(target)?;
    store.rename_profile(
        &identity,
        invocation.positionals[0].trim(),
        invocation.positionals[1].trim(),
    )?;
    Ok(json!({"renamed": [invocation.positionals[0], invocation.positionals[1]]}))
}

pub(super) fn exec_profile_copy(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let store = profile_store(invocation)?;
    let (_, identity) = profile_live_identity(target)?;
    let mut doc = store.load_profile(&identity, invocation.positionals[0].trim())?;
    let new_name = invocation.positionals[1].trim().to_owned();
    if store.exists(&identity, &new_name) {
        return Err(CliError::new(format!(
            "profile {new_name:?} already exists"
        )));
    }
    doc.name = new_name.clone();
    doc.created_utc = profile_now_utc()?;
    doc.updated_utc = doc.created_utc.clone();
    let path = store.save_profile(&identity, &doc)?;
    Ok(json!({"copied": path.display().to_string(), "name": new_name}))
}

pub(super) fn exec_profile_delete(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let store = profile_store(invocation)?;
    let (_, identity) = profile_live_identity(target)?;
    store.delete_profile(&identity, invocation.positionals[0].trim())?;
    Ok(json!({"deleted": invocation.positionals[0]}))
}

pub(super) fn exec_profile_export(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let store = profile_store(invocation)?;
    let (_, identity) = profile_live_identity(target)?;
    let listed = store.list_profiles(&identity)?;
    let wanted = invocation
        .positionals
        .iter()
        .map(|s| s.trim().to_owned())
        .collect::<Vec<_>>();
    let mut docs = Vec::new();
    for entry in listed {
        let doc = match entry {
            Ok(doc) => doc,
            Err(reason) => return Err(CliError::new(reason)),
        };
        if wanted.is_empty() || wanted.iter().any(|n| n.eq_ignore_ascii_case(&doc.name)) {
            docs.push(doc);
        }
    }
    for name in &wanted {
        if !docs.iter().any(|doc| doc.name.eq_ignore_ascii_case(name)) {
            return Err(CliError::new(format!("profile {name:?} not found")));
        }
    }
    if docs.is_empty() {
        return Err(CliError::new(
            "no profiles to export (save one with profile-save first)",
        ));
    }
    let source_host = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok();
    let package = export_package(
        docs,
        source_host,
        option_one(invocation, "purpose").map(str::to_owned),
        profile_now_utc()?,
    )?;
    let out = option_one(invocation, "out").unwrap_or("nvoc-profiles.nvocprofile.json");
    let out_path = std::path::Path::new(out);
    write_package(out_path, &package)?;
    Ok(json!({
        "exported": out_path.display().to_string(),
        "profiles": package.profiles.iter().map(|doc| doc.name.clone()).collect::<Vec<_>>(),
    }))
}

pub(super) fn exec_profile_import(invocation: &Invocation) -> CliResult<Value> {
    let store = profile_store(invocation)?;
    let package = read_package_file(std::path::Path::new(invocation.positionals[0].trim()))
        .map_err(|e| CliError::new(e.to_string()))?;
    let policy = match option_one(invocation, "on-conflict").unwrap_or("skip") {
        "skip" => ImportPolicy::Skip,
        "overwrite" => ImportPolicy::Overwrite,
        "rename" => ImportPolicy::Rename,
        other => {
            return Err(CliError::new(format!(
                "invalid --on-conflict {other:?} (expected skip, overwrite or rename)"
            )));
        }
    };
    let planned = package
        .profiles
        .iter()
        .map(|doc| {
            json!({
                "name": doc.name,
                "uuid": doc.gpu.uuid,
                "exists_in_store": store.exists(&doc.gpu, &doc.name),
                "domains": doc.domains.present().iter().map(|d| d.as_str()).collect::<Vec<_>>(),
            })
        })
        .collect::<Vec<_>>();
    if option_bool(invocation, "dry-run", false)? {
        return Ok(json!({
            "dry_run": true,
            "profiles": planned,
            "on_conflict": option_one(invocation, "on-conflict").unwrap_or("skip"),
        }));
    }
    let import = import_package(&store, &package, policy)?;
    Ok(json!({
        "imported": import.imported,
        "skipped_identical": import.skipped_identical,
        "conflicts": import.conflicts,
        "package_profiles": planned,
    }))
}

pub(super) fn exec_get_display_list(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let all = option_bool(invocation, "all", false)?;
    let displays = run(target, QueryDisplays { all })?.output;
    Ok(Value::Array(
        displays
            .into_iter()
            .map(|display| {
                json!({
                    "display_id": format!("0x{:08X}", display.display_id),
                    "display_id_u32": display.display_id,
                    "connector": display.connector,
                    "flags_hex": format!("0x{:08X}", display.flags_bits),
                    "connected": display.connected,
                    "physically_connected": display.physically_connected,
                    "active": display.active,
                    "os_visible": display.os_visible,
                    "dynamic": display.dynamic,
                    "mst_root": display.mst_root,
                    "wireless": display.wireless,
                })
            })
            .collect(),
    ))
}

pub(super) fn exec_get_info(target: &GpuTarget<'_>) -> CliResult<Value> {
    let info = run(target, QueryGpuInfo)?.output;
    let uuid = info.uuid.clone();
    let mut value = serde_json::to_value(&info)?;
    if let Some(map) = value.as_object_mut() {
        // F24: GpuInfo.uuid is serde(skip_serializing); surface it in
        // the NVML-canonical GPU-... form.
        map.insert(
            "uuid".to_string(),
            json!(uuid.as_deref().map(normalize_gpu_uuid)),
        );
        // Memory provenance: GetMemoryInfo is QI-absent on Linux; core fills
        // the object from NVML and records source/error explicitly.
        let memory_supported = info.memory.is_some();
        map.insert("memory_supported".to_string(), json!(memory_supported));
        if !map.contains_key("memory_source") {
            map.insert("memory_source".to_string(), Value::Null);
        }
        if !memory_supported && !map.contains_key("memory_error") {
            map.insert(
                "memory_error".to_string(),
                json!("NvAPI_GPU_GetMemoryInfo unavailable and no NVML memory_info fallback returned data"),
            );
        }
        // GetComputeCapabilities is QI-absent on Linux: do NOT present the
        // default flags=0 word as a measured capability mask.
        if !info.compute_capabilities_supported {
            map.insert(
                "compute_capabilities".to_string(),
                json!({
                    "flags": Value::Null,
                    "note": "NvAPI_GPU_GetComputeCapabilities unavailable on this GPU/driver; flags=0 was a default, not a measurement",
                }),
            );
            if !map.contains_key("compute_capabilities_error") {
                map.insert(
                    "compute_capabilities_error".to_string(),
                    json!("NvAPI_GPU_GetComputeCapabilities unavailable on this GPU/driver"),
                );
            }
        }
        // F9: per-section availability/error provenance instead of
        // relying on the thread-global last-error ledger (which a
        // later enrichment probe can overwrite with an unrelated
        // error).
        if let Some(ecc_info) = map
            .get_mut("ecc")
            .and_then(Value::as_object_mut)
            .and_then(|ecc| ecc.get_mut("info"))
            .and_then(Value::as_object_mut)
            && ecc_info.get("supported").and_then(Value::as_bool) == Some(false)
        {
            ecc_info.insert(
                "note".to_string(),
                json!(
                    "NvAPI_GPU_GetECCStatusInfo unsupported/unavailable on this GPU/driver; \
                             serialized false/NotSupported defaults are not measured values"
                ),
            );
        }
        map.insert(
            "ecc_status_supported".to_string(),
            json!(
                map.get("ecc")
                    .and_then(|e| e.get("info"))
                    .and_then(|i| i.get("supported"))
                    .and_then(Value::as_bool)
            ),
        );
        // F21: NVAPI GetIRQ is NULL on Linux (irq defaults to 0) and
        // GetCurrentPCIEDownstreamWidth reads 0 on an integrated SoC;
        // replace with sysfs values when available.
        let (sysfs_irq, sysfs_link_width) = linux_sysfs_pci_attrs(target);
        if let Some(irq) = sysfs_irq
            && let Some(bus) = map.get_mut("bus").and_then(Value::as_object_mut)
            && bus.get("irq").and_then(Value::as_u64) == Some(0)
        {
            bus.insert("irq".to_string(), json!(irq));
            bus.insert("irq_source".to_string(), json!("linux_sysfs"));
        }
        if let Some(width) = sysfs_link_width {
            map.insert("pcie_link_width_sysfs".to_string(), json!(width));
            if let Some(lanes) = map
                .get_mut("bus")
                .and_then(Value::as_object_mut)
                .and_then(|bus| bus.get_mut("bus"))
                .and_then(Value::as_object_mut)
                .and_then(|bus| bus.get_mut("PciExpress"))
                .and_then(Value::as_object_mut)
                .and_then(|pex| pex.get_mut("lanes"))
                && lanes.as_u64() == Some(0)
            {
                *lanes = json!(width);
                map.insert(
                    "pcie_lanes_source".to_string(),
                    json!("linux_sysfs_current_link_width"),
                );
            }
        }
        // Interface version string: record the error rather than
        // silently omitting it (Linux classic ID is NULL; doctor has
        // the Ex fallback).
        match nvoc_core::nvapi_interface_version() {
            Ok(version) => {
                map.insert("nvapi_interface_version".to_string(), json!(version));
                map.insert(
                    "nvapi_interface_version_source".to_string(),
                    json!("NvAPI_GetInterfaceVersionString"),
                );
            }
            Err(e) => {
                map.insert(
                    "nvapi_interface_version_error".to_string(),
                    json!(e.to_string()),
                );
            }
        }
        // F9: emit display/bar/caps failures explicitly instead of
        // defaulting collections to [] / omitting sections silently.
        match run(target, QueryDisplays { all: false }) {
            Ok(report) => {
                let displays: Vec<Value> = report
                    .output
                    .iter()
                    .map(|display| {
                        json!({
                            "display_id": display.display_id,
                            "connector": display.connector,
                            "flags_bits": display.flags_bits,
                            "connected": display.connected,
                            "physically_connected": display.physically_connected,
                            "active": display.active,
                            "os_visible": display.os_visible,
                            "dynamic": display.dynamic,
                            "mst_root": display.mst_root,
                            "wireless": display.wireless,
                        })
                    })
                    .collect();
                map.insert("connected_displays".to_string(), json!(displays));
                map.insert("connected_displays_supported".to_string(), json!(true));
            }
            Err(e) => {
                map.insert("connected_displays".to_string(), Value::Null);
                map.insert("connected_displays_supported".to_string(), json!(false));
                map.insert("connected_displays_error".to_string(), json!(e.to_string()));
            }
        }
        // BAR topology: GetBarInfo 0xE4B701E3 is QI-absent on Linux. Try the
        // native NVAPI call first; on absence/error fall back to the sysfs
        // PCI `resource` BAR lines (BAR0..BAR5; expansion ROM excluded) and
        // record provenance + the native refusal error.
        let mut bar_native_error: Option<String> = None;
        let mut bar_written = false;
        match run(target, QueryNvapiBarInfo) {
            Ok(report) => match report.output {
                Some(bars) => {
                    map.insert(
                        "bar_info".to_string(),
                        json!(
                            bars.iter()
                                .map(|b| json!({
                                    "bar": b.index,
                                    "size_mib": b.size_mib,
                                    "base": format!("0x{:016x}", b.base),
                                }))
                                .collect::<Vec<_>>()
                        ),
                    );
                    map.insert("bar_info_supported".to_string(), json!(true));
                    map.insert("bar_info_source".to_string(), json!("nvapi"));
                    bar_written = true;
                }
                None => {
                    bar_native_error = Some(nvoc_core::last_status_error().unwrap_or_else(|| {
                        "GetBarInfo unavailable on this GPU/driver".to_string()
                    }));
                }
            },
            Err(e) => {
                bar_native_error = Some(e.to_string());
            }
        }
        if !bar_written && let Some(bars) = linux_sysfs_bars(target) {
            map.insert(
                "bar_info".to_string(),
                json!(
                    bars.iter()
                        .map(|b| json!({
                            "bar": b.index,
                            "size_mib": b.size_bytes / (1024 * 1024),
                            "size_bytes": b.size_bytes,
                            "base": format!("0x{:016x}", b.base),
                            "flags": format!("0x{:x}", b.flags),
                            "kind": if b.flags & 0x100 != 0 { "io" } else { "mem" },
                        }))
                        .collect::<Vec<_>>()
                ),
            );
            map.insert("bar_info_supported".to_string(), json!(true));
            map.insert("bar_info_source".to_string(), json!("linux_sysfs_resource"));
            bar_written = true;
        }
        if bar_written {
            if let Some(err) = bar_native_error {
                map.insert("bar_info_native_error".to_string(), json!(err));
            }
        } else {
            map.insert("bar_info".to_string(), Value::Null);
            map.insert("bar_info_supported".to_string(), json!(false));
            map.insert(
                "bar_info_error".to_string(),
                json!(bar_native_error.unwrap_or_else(|| {
                    "GetBarInfo unavailable and no sysfs resource BAR fallback".to_string()
                })),
            );
        }
        match run(target, QueryNvapiComputeCaps) {
            Ok(report) => {
                let caps = report.output;
                let details: serde_json::Map<String, Value> = caps
                    .counters
                    .iter()
                    .map(|(name, counter)| {
                        (
                            name.clone(),
                            json!({
                                "value": counter.value,
                                "source": counter.source,
                                "status_code": counter.status_code,
                                "status_name": counter.status_name,
                                "error": counter.error,
                            }),
                        )
                    })
                    .collect();
                map.insert("compute_caps".to_string(), json!(caps.values));
                map.insert("compute_caps_counters".to_string(), Value::Object(details));
                map.insert(
                    "compute_caps_supported".to_string(),
                    json!(caps.any_supported),
                );
                if !caps.any_supported {
                    map.insert(
                        "compute_caps_reason".to_string(),
                        json!(
                            "all capability counters unavailable (no NVAPI value and no RM/display fallback)"
                        ),
                    );
                }
            }
            Err(e) => {
                map.insert("compute_caps_supported".to_string(), json!(false));
                map.insert("compute_caps_error".to_string(), json!(e.to_string()));
            }
        }
    }
    // Augment with the max PCIe link generation from NVML
    // (`nvmlDeviceGetMaxPcieLinkGeneration`) — the platform/slot cap.
    if let Ok(nvml) = target.nvml()
        && let Some(map) = value.as_object_mut()
    {
        let (_current, max) = nvoc_core::nvml::query_nvml_pcie_link_gen(nvml, target.id.0);
        if let Some(max) = max {
            map.insert("max_pcie_link_gen".to_string(), json!(max));
        }
    }
    // Label GetPCIEInfo records by topology role: records[0]/[3] can be the
    // upstream root port (gen4 x32 on PVE) while the GPU endpoint is
    // gen3 x16. Roles come from sysfs link-capability matching, not a fixed
    // record index.
    if let Some((gpu_bdf, gpu_link, upstream)) = linux_sysfs_pcie_topology(target) {
        annotate_pcie_link_roles(
            &mut value,
            &gpu_bdf,
            &gpu_link,
            upstream.as_ref().map(|(bdf, link)| (bdf.as_str(), link)),
        );
    }
    // All supported:false objects above carry their own accurate
    // notes/errors; clear the shared ledger so annotate_last_error
    // cannot stamp an unrelated probe failure onto them.
    nvoc_core::clear_status_error();
    Ok(value)
}

pub(super) fn exec_get_uuid(target: &GpuTarget<'_>) -> CliResult<Value> {
    let info = run(target, QueryGpuInfo)?.output;
    Ok(Value::String(
        info.uuid
            .as_deref()
            .map(normalize_gpu_uuid)
            .unwrap_or_default(),
    ))
}

/// True when the serialized `voltage_table` is present with an empty entries
/// array. The legacy `GetVoltages` surface can return success/empty on newer
/// GPUs (Linux 580/H200); that is not proof the GPU has no voltage domains.
fn voltage_table_is_empty_success(value: Option<&Value>) -> bool {
    value
        .and_then(|v| v.get("entries"))
        .and_then(Value::as_array)
        .is_some_and(|entries| entries.is_empty())
}

/// Apply Linux ECC error provenance / fail-closed presentation to the
/// serialized `get-status` `ecc` object.
///
/// Always records `errors_source` (`"nvapi"` | `"nvml"` | `"unavailable"`).
/// When no source produced counters (NVAPI all-zero/unavailable and the NVML
/// total-ECC fallback declined), `errors` is nulled and an explicit note is
/// added instead of presenting the NVAPI zero defaults as measurements.
/// Returns `true` when the source is unavailable.
fn apply_linux_ecc_provenance(
    ecc: &mut serde_json::Map<String, Value>,
    source: &str,
    errors: Option<Value>,
) -> bool {
    match (source, errors) {
        ("unavailable", _) | (_, None) => {
            ecc.insert("errors_source".to_string(), json!("unavailable"));
            ecc.insert("errors".to_string(), Value::Null);
            ecc.insert(
                "note".to_string(),
                json!(
                    "NVAPI ECC error counters are all-zero/unavailable and the NVML \
                     total-ECC fallback did not return data; ECC error counts are \
                     unavailable, not measured zeros"
                ),
            );
            true
        }
        (_, Some(errors)) => {
            ecc.insert("errors_source".to_string(), json!(source));
            ecc.insert("errors".to_string(), errors);
            false
        }
    }
}

pub(super) fn exec_get_status(target: &GpuTarget<'_>, invocation: &Invocation) -> CliResult<Value> {
    let verbose = option_bool(invocation, "verbose", false)?;
    let status = run(target, QueryGpuStatus)?.output;
    let performance_decrease_available = status.performance_decrease.is_some();
    let mut value = serde_json::to_value(&status)?;
    // The VFP table is large; omit it from get-status unless --verbose.
    if let Some(map) = value.as_object_mut() {
        if !verbose {
            map.remove("vfp");
            // power_monitor is the research-grade raw descriptor table
            // (units/layout still under validation); keep only the
            // confirmed power_rails in the default status output.
            map.remove("power_monitor");
        }
        map.insert(
            "performance_decrease_available".to_string(),
            json!(performance_decrease_available),
        );
        if voltage_table_is_empty_success(map.get("voltage_table")) {
            map.insert(
                "voltage_table_note".to_string(),
                json!(
                    "NVAPI legacy GetVoltages returned success with an empty table \
                     (entries=[]); this is not proof the GPU has no voltage domains — \
                     VoltRails/VoltPolicies/VoltDevices are separate voltage surfaces"
                ),
            );
        }
        // F21: pcie_lanes via GetCurrentPCIEDownstreamWidth reads 0 on
        // an integrated SoC while sysfs reports the real link width.
        let (_sysfs_irq, sysfs_link_width) = linux_sysfs_pci_attrs(target);
        if let Some(width) = sysfs_link_width {
            map.insert("pcie_link_width_sysfs".to_string(), json!(width));
            if map.get("pcie_lanes").and_then(Value::as_u64).unwrap_or(0) == 0 {
                map.insert("pcie_lanes".to_string(), json!(width));
                map.insert(
                    "pcie_lanes_source".to_string(),
                    json!("linux_sysfs_current_link_width"),
                );
            }
        }
        // F11: get-status's EccStatus has no supported flag of its own;
        // GpuInfo's ECC status does. When ECC status is unsupported,
        // the serialized zero errors are fallback defaults, not
        // readings — do not present them as measured zeros.
        if let Ok(info_report) = run(target, QueryGpuInfo) {
            let ecc_supported = info_report.output.ecc.info.supported;
            if let Some(ecc) = map.get_mut("ecc").and_then(Value::as_object_mut) {
                ecc.insert("supported".to_string(), json!(ecc_supported));
                if !ecc_supported {
                    ecc.insert("enabled".to_string(), Value::Null);
                    ecc.insert("errors".to_string(), Value::Null);
                    ecc.insert(
                                "note".to_string(),
                                json!(
                                    "NvAPI GPU ECC status/error interfaces are unavailable on this GPU/driver; \
                                     null fields are absent surfaces, not measured zeros"
                                ),
                            );
                }
            }
        }
        // P2-6: on Linux, record whether the ECC counters came from NVAPI or
        // the NVML total-ECC fallback; if neither produced data (NVAPI
        // all-zero defaults and the four NVML queries failed/unavailable),
        // fail closed — null the errors and add a note instead of presenting
        // fake zeros as measured. Windows is unchanged.
        if cfg!(target_os = "linux")
            && let Some(ecc) = map.get_mut("ecc").and_then(Value::as_object_mut)
        {
            if ecc.get("supported").and_then(Value::as_bool) == Some(false) {
                // Existing unsupported-ECC note/fields stay as-is; there is no
                // measured error source.
                ecc.insert("errors_source".to_string(), json!("unavailable"));
            } else {
                let (resolved, source) = nvoc_core::operation::resolve_status_ecc_errors(target);
                let errors = match resolved {
                    Some(errors) => Some(serde_json::to_value(errors)?),
                    None => None,
                };
                apply_linux_ecc_provenance(ecc, source.as_str(), errors);
            }
        }
        // NVAPI's power topology reports a dimensionless percentage and
        // is empty on most laptop GPUs. Augment with the live board
        // power draw (watts) from NVML (`nvmlDeviceGetPowerUsage`, the
        // same source nvidia-smi uses) when an NVML backend is present.
        if let Ok(nvml) = target.nvml()
            && let Some(draw_w) = nvoc_core::nvml::query_nvml_power_draw_watts(nvml, target.id.0)
        {
            map.insert("power_draw_w".to_string(), json!(draw_w));
        }
        // Current enforced power limit (the live TGP cap), from NVML
        // `nvmlDeviceGetEnforcedPowerLimit` — the same "Current Power
        // Limit" nvidia-smi -q -d POWER reports (e.g. the `30W` in
        // `1W / 30W`). Preferred over the configurable management limit,
        // which returns NotSupported on most mobile GPUs. Available on
        // both mobile and desktop.
        if let Ok(nvml) = target.nvml()
            && let Some(limit_w) = nvoc_core::nvml::query_nvml_power_limit_watts(nvml, target.id.0)
        {
            map.insert("power_limit_w".to_string(), json!(limit_w));
        }
        // Current D-Notifier (D0-notify / "extern power state") level,
        // e.g. "D3". D-Notifier shares the TGP power-policy table, so
        // its active cap silently clamps the TGP wall above — surfacing
        // it here makes that interaction visible. Only emitted when the
        // table is actually populated: an unpopulated mobile-only tail
        // (GB10: active D1 + all D2-D5 caps absent) must not surface a
        // fabricated D1 active state (F23).
        if let Ok(Some(d)) = run(target, QueryNvapiDNotifier).map(|r| r.output) {
            let populated = dnotifier_table_populated(&d.levels);
            map.insert("d_notifier_supported".to_string(), json!(populated));
            if populated {
                if let Some(active) = d.active {
                    map.insert("d_notifier".to_string(), json!(format!("D{active}")));
                }
                if verbose && !d.levels.is_empty() {
                    let table = dnotifier_levels_json(&d.levels, d.active, true);
                    map.insert("d_notifier_table".to_string(), json!(table));
                }
            } else {
                map.insert(
                    "d_notifier_note".to_string(),
                    json!(
                        "D-Notifier power-cap table is unpopulated/zero on this GPU \
                                 (mobile-only feature); active level omitted rather than \
                                 reporting a fabricated D1 state"
                    ),
                );
            }
        }
        // P0 voltage bounds from the private VoltRails status entry
        // (melonVolt path): current / target / effective / vBIOS /
        // VRM-max walls + min-hold + offset_ceiling. The effective wall
        // (index 4) is what the driver clamps to min(target, vbios_wall,
        // vrm_max_wall); offset_ceiling is how much higher the wall can
        // still go. Only the seven-value p0 block here — the raw
        // rail_descriptors / control / status arrays live in
        // get-volt-rails.
        if let Ok(Some(rails)) = run(target, QueryNvapiVoltRails).map(|r| r.output)
            && let Some(p0) = volt_rails_p0_json(&rails)
        {
            map.insert("p0_voltage".to_string(), p0);
        }
        // Per-rail power (watts) from NVAPI PowerMonitor GetStatus,
        // keyed by the descriptor's rail IDENTITY. Keep only the
        // compact map/sum (and mismatch notes) in get-status; the
        // detailed per-rail objects + legend live in `get-power-rails`.
        let draw_w = map.get("power_draw_w").and_then(Value::as_f64);
        if let Some(rails) = map.remove("power_rails")
            && let Some(summary) = summarize_power_rails(&rails, draw_w)
        {
            if let Some(rails_w) = summary.rails_w {
                map.insert("power_rails_w".to_string(), rails_w);
            }
            map.insert("power_rails_sum_w".to_string(), json!(summary.sum_w));
            if let Some(note) = summary.sum_note {
                map.insert("power_rails_sum_mismatch".to_string(), json!(true));
                map.insert("power_rails_sum_note".to_string(), json!(note));
            }
            if let Some(note) = summary.low_draw_note {
                map.insert("power_rails_sum_low_draw_note".to_string(), json!(note));
            }
        }
        // Bidirectional real-time PCIe bandwidth (MiB/s),
        // nvitop/HWMonitor-style, from NVML `nvmlDeviceGetPcieThroughput`.
        // TX = GPU→host, RX = host→GPU. Omitted per-direction when
        // unsupported (Maxwell+ only; vGPU unsupported).
        if let Ok(nvml) = target.nvml() {
            let (tx, rx) = nvoc_core::nvml::query_nvml_pcie_throughput_mibps(nvml, target.id.0);
            if let Some(tx) = tx {
                map.insert("pcie_tx_mibps".to_string(), json!(tx));
            }
            if let Some(rx) = rx {
                map.insert("pcie_rx_mibps".to_string(), json!(rx));
            }
            if let Some(replay) = nvoc_core::nvml::query_nvml_pcie_replay_counter(nvml, target.id.0)
            {
                map.insert("pcie_replay_counter".to_string(), json!(replay));
            }
            let (current_gen, max_gen) =
                nvoc_core::nvml::query_nvml_pcie_link_gen(nvml, target.id.0);
            if let Some(current) = current_gen {
                map.insert("pcie_link_gen".to_string(), json!(current));
            }
            if let Some(max) = max_gen {
                map.insert("pcie_max_link_gen".to_string(), json!(max));
            }
        }
    }
    // All enriched sections carry their own availability notes;
    // clear the shared NVAPI error ledger so annotate_last_error does
    // not stamp a stale fallback-probe error (e.g. a V2 tier -9 that
    // was superseded by V1) onto ecc.last_error.
    nvoc_core::clear_status_error();
    Ok(value)
}

pub(super) fn exec_get_power_rails(target: &GpuTarget<'_>) -> CliResult<Value> {
    let status = run(target, QueryGpuStatus)?.output;
    let status_value = serde_json::to_value(&status)?;
    let mut map = status_value.as_object().cloned().unwrap_or_default();
    // Live NVML board draw/limit for the same comparison get-status
    // performs; best-effort (the power-rail detail still works without).
    if let Ok(nvml) = target.nvml() {
        if let Some(draw_w) = nvoc_core::nvml::query_nvml_power_draw_watts(nvml, target.id.0) {
            map.insert("power_draw_w".to_string(), json!(draw_w));
        }
        if let Some(limit_w) = nvoc_core::nvml::query_nvml_power_limit_watts(nvml, target.id.0) {
            map.insert("power_limit_w".to_string(), json!(limit_w));
        }
    }
    let draw_w = map.get("power_draw_w").and_then(Value::as_f64);
    let summary = map
        .remove("power_rails")
        .as_ref()
        .and_then(|rails| summarize_power_rails(rails, draw_w));
    let mut out = serde_json::Map::new();
    if let Some(draw) = draw_w {
        out.insert("power_draw_w".to_string(), json!(draw));
    }
    if let Some(limit) = map.get("power_limit_w") {
        out.insert("power_limit_w".to_string(), limit.clone());
    }
    match summary.filter(|s| !s.detail.is_empty()) {
        Some(summary) => {
            out.insert("supported".to_string(), json!(true));
            if let Some(rails_w) = summary.rails_w {
                out.insert("power_rails_w".to_string(), rails_w);
            }
            out.insert("power_rails_sum_w".to_string(), json!(summary.sum_w));
            out.insert(
                "power_rails_detail".to_string(),
                Value::Array(summary.detail),
            );
            out.insert("power_rails_confidence_legend".to_string(), summary.legend);
            if let Some(note) = summary.sum_note {
                out.insert("power_rails_sum_mismatch".to_string(), json!(true));
                out.insert("power_rails_sum_note".to_string(), json!(note));
            }
            if let Some(note) = summary.low_draw_note {
                out.insert("power_rails_sum_low_draw_note".to_string(), json!(note));
            }
        }
        None => {
            out.insert("supported".to_string(), json!(false));
            out.insert(
                "reason".to_string(),
                json!(
                    "NVAPI PowerMonitor returned no per-rail power readings on this \
                             GPU/driver"
                ),
            );
            out.insert("power_rails_detail".to_string(), Value::Array(Vec::new()));
            out.insert(
                "power_rails_confidence_legend".to_string(),
                power_rails_confidence_legend(),
            );
        }
    }
    nvoc_core::clear_status_error();
    Ok(Value::Object(out))
}

pub(super) fn exec_get_settings(target: &GpuTarget<'_>) -> CliResult<Value> {
    let mut value = serde_json::to_value(run(target, QueryGpuSettings)?.output)?;
    // F25: the driver does not echo clock_id on GET (the raw field
    // reads as the Graphics seed default even for Memory locks);
    // derive the lock domain from the PerfLimitId instead.
    annotate_settings_vfp_lock_domains(&mut value);
    Ok(value)
}

pub(super) fn exec_get_lock_status(target: &GpuTarget<'_>) -> CliResult<Value> {
    // The PerfClientLimits lock table (GET 0x9962C97C-adjacent view via
    // the typed ClockLockEntry decode): all 7 seeded entries with the
    // decoded lock mode. Entry 6 is the nvapioc-style VOLTAGE lock
    // (mode 3, µV); entries 4/5 are PstateSelect pins (mode 1, value =
    // pstate number) written by set-pstate-lock.
    let settings = run(target, QueryGpuSettings)?.output;
    let mut entries = Vec::new();
    let mut active = 0usize;
    use nvoc_core::PerfLimitId;
    // `id` is the human-facing field position 1..7 (kept for
    // compatibility); `perf_limit_id` is the raw API/handler enum
    // value 0..6 matching get-boost-locks and PerfClientLimits.
    // The Display names mirror the limit variants (Gpu -> "GpuUpperbound").
    // `domain` is DERIVED from the limit id (0/1 = GPU pair, 2/3 =
    // Memory pair — the id already encodes the plane); the raw
    // clock_id field is NOT shown: on GET the driver does not echo a
    // per-entry domain (it reads as our seed default, Graphics), so
    // the raw value carries no signal on this generation.
    for (index, (limit, entry)) in settings.vfp_locks.iter().enumerate() {
        let field_id = index + 1;
        let display = match limit {
            PerfLimitId::Gpu => "GpuUpperbound".to_owned(),
            PerfLimitId::Memory => "MemoryUpperbound".to_owned(),
            other => format!("{other:?}"),
        };
        let domain = match limit {
            PerfLimitId::Memory | PerfLimitId::MemoryLowerbound => "Memory",
            _ => "Graphics",
        };
        let (mode, state) = match entry.mode {
            nvoc_core::ClockLockMode::None => ("none".to_owned(), "unlocked".to_owned()),
            nvoc_core::ClockLockMode::PstateSelect => (
                "pstate-select".to_owned(),
                format!("pin P{}", entry.select_pstate.unwrap_or(0)),
            ),
            nvoc_core::ClockLockMode::ManualFrequency => (
                "manual-frequency".to_owned(),
                format!(
                    "freq lock {}",
                    entry
                        .lock_value
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "0".to_owned())
                ),
            ),
            nvoc_core::ClockLockMode::ManualVoltage => (
                "manual-voltage".to_owned(),
                format!(
                    "voltage lock {}",
                    entry
                        .lock_value
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "0".to_owned())
                ),
            ),
            other => (format!("{other:?}"), "unknown mode".to_owned()),
        };
        if entry.mode != nvoc_core::ClockLockMode::None {
            active += 1;
        }
        entries.push(json!({
            "id": field_id,
            "perf_limit_id": limit.repr(),
            "limit": limit,
            "display": display,
            "domain": domain,
            "mode": mode,
            "state": state,
            "lock_value": entry.lock_value,
            "select_pstate": entry.select_pstate,
        }));
    }
    Ok(json!({
        "active": active,
        "entries": entries,
    }))
}

/// Mark the two PerfPolicies timers with their observed clock kinds while
/// preserving the raw nanosecond fields. Observed on Linux 580 H200 and
/// Windows 621.01: `timer_ns` read as host Unix-epoch wall-clock ns while
/// `policy_timers_ns` read as host boot-uptime ns. The exact clock semantics
/// are unconfirmed (the driver does not document them) and the two clocks are
/// not directly comparable.
fn annotate_perf_policy_timers(out: &mut Value) {
    if let Some(map) = out.as_object_mut() {
        map.insert("timer_ns_kind".to_string(), json!("unix_epoch"));
        map.insert("policy_timers_ns_kind".to_string(), json!("boot_uptime"));
        map.insert(
            "timer_note".to_string(),
            json!(
                "timer_ns appears to be host Unix-epoch wall-clock nanoseconds and \
                 policy_timers_ns host boot-uptime nanoseconds (observed on Linux 580 H200 and \
                 Windows 621.01; exact clock semantics unconfirmed) — raw values are preserved; \
                 do not compare or subtract across the two clocks"
            ),
        );
    }
}

pub(super) fn exec_get_perf_policies(target: &GpuTarget<'_>) -> CliResult<Value> {
    // PerfPolicies diagnostic: supported limit mask (INFO) vs ACTIVE
    // throttling sources (STATUS `unknown` dword, same PerfFlags bit
    // semantics — bit-named below) + performance-decrease reasons.
    // The active mask is the driver-side "why below peak" readout that
    // pairs with get-lock-status's client-side lock table.
    let info = run(target, QueryGpuInfo)?.output;
    let status = run(target, QueryGpuStatus)?.output;
    let mut out = json!({
        "supported": perf_flag_names(info.perf.limits.bits()),
        "supported_raw": info.perf.limits_raw,
        "limit_flags": perf_flag_names(status.perf.limits.bits()),
        "limit_flags_raw": status.perf.limits_raw,
        "limits_note": "PerfFlags bitmask from PerfPoliciesGetStatus; raw semantics are unresolved (nvidia-smi event reasons can disagree) — treat as status flags, not a definitive active-throttle verdict",
        // `unknown@+0x18` semantics are unresolved (load-level enum
        // {1,3,7} vs active-policy bitmask; live idle reads 1). Do
        // not present it as an active throttling source.
        "active": status.perf.active.map(|bits| perf_flag_names(bits.bits())),
        "active_raw": status.perf.unknown,
        "active_note": "raw unknown@+0x18; semantics unresolved (not decoded as an active limit)",
        "timer_ns": status.perf.timer_ns,
        "policy_timers_ns": status.perf.policy_timers_ns,
        "decrease_reasons": status.performance_decrease,
        "decrease_reasons_available": status.performance_decrease.is_some(),
    });
    annotate_perf_policy_timers(&mut out);
    Ok(out)
}

pub(super) fn exec_get_framerate_limit(target: &GpuTarget<'_>) -> CliResult<Value> {
    let probe = run(target, QueryNvapiFramerateLimit)?.output;
    // AB parity: IsFramerateLimitControlSupported gates the limiter UI
    // on the DRS setting answering at all. Preserve the raw status:
    // 621.40 GetSetting handler 0x1803C6060 blacklists 0x10834FEE
    // (table 1 index 96 flag 1) and returns -160 SETTING_NOT_FOUND;
    // the allowed 0x1057EB71 path (index 94 flag 0) is unproved and
    // intentionally not used here.
    let supported = probe.status_code == 0;
    let mut out = json!({
        "supported": supported,
        "status_code": probe.status_code,
        "status_name": nvoc_core::nvapi_status_name(probe.status_code),
        "fps": probe.fps,
        "drs_setting_id": "0x10834FEE",
        "unset": probe.fps.is_none(),
    });
    if !supported {
        out["note"] = json!(if probe.status_code == -160 {
            "legacy DRS setting 0x10834FEE is blacklisted by this driver \
                     (GetSetting -160 NVAPI_SETTING_NOT_FOUND); the allowed 0x1057EB71 \
                     replacement path is unproved and not used"
        } else {
            "DRS GetSetting refused the legacy framerate-limit setting; raw status preserved"
        });
    }
    Ok(out)
}

pub(super) fn exec_set_framerate_limit(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let force = invocation.options.contains_key("force");
    let raw = invocation.positionals[0].trim().to_ascii_lowercase();
    let fps = match raw.as_str() {
        "off" | "none" | "delete" => None,
        other => Some(parse_u32_unit(other, "fps", "fps cap")?),
    };
    run(target, SetNvapiFramerateLimit { fps, force })?;
    Ok(json!({
        "applied": true,
        "fps": fps,
        "persistent": true,
    }))
}

pub(super) fn exec_get_i_2c(target: &GpuTarget<'_>, invocation: &Invocation) -> CliResult<Value> {
    // --scan-ports [START [END]]: probe each port in the range with
    // one single-byte read at --address (a known-present device);
    // lists the ports where it answers.
    if let Some(range) = invocation.options.get("scan-ports") {
        let (start, end) = match range.len() {
            0 => (0, 15),
            1 => {
                let start = parse_hex_or_dec_u32(&range[0], "scan-ports start")?;
                (start, 15)
            }
            _ => (
                parse_hex_or_dec_u32(&range[0], "scan-ports start")?,
                parse_hex_or_dec_u32(&range[1], "scan-ports end")?,
            ),
        };
        let (start, end) = (start.clamp(0, 15), end.clamp(0, 15));
        let mut tx = parse_i2c_options(invocation)?;
        tx.register.clear();
        tx.length = 1;
        let mut responding = Vec::new();
        let mut unavailable_error: Option<String> = None;
        let mut probe_errors = 0usize;
        let mut last_probe_error: Option<String> = None;
        for port in start..=end {
            tx.port = Some(port as u8);
            match run(target, QueryNvapiI2cRead(tx.clone())) {
                Ok(report) => {
                    let first = report.output.first().copied().unwrap_or(0xFF);
                    responding.push(json!({
                        "port": port,
                        "first_byte": format!("{first:02X}"),
                    }));
                }
                Err(e) if error_is_nvapi_unavailable(&e) => {
                    unavailable_error = Some(e.to_string());
                    break;
                }
                Err(e) => {
                    // Only an unavailable API is a scan failure. Any
                    // other error is a failed probe: the DLL collapses
                    // RM -19 (NACK-like) and unmapped defaults to
                    // generic -1, so this is NOT proof of no device.
                    probe_errors += 1;
                    last_probe_error = Some(e.to_string());
                }
            }
        }
        if responding.is_empty()
            && let Some(err) = unavailable_error
        {
            return Err(CliError::new(format!(
                "get-i2c --scan-ports: NVAPI I2C transport is unavailable on this GPU/driver \
                         ({err}); no scan was possible — see the kernel i2c-dev adapters if present"
            )));
        }
        let ports: Vec<u32> = responding
            .iter()
            .filter_map(|v| v.get("port").and_then(|p| p.as_u64()))
            .map(|p| p as u32)
            .collect();
        let mut out = json!({
            "scan_ports": { "start": start, "end": end, "address": format!("{:02X}", tx.address) },
            "responding": responding,
            "ports": ports,
            "count": responding.len(),
            "probe_errors": probe_errors,
        });
        if responding.is_empty() {
            out["note"] = json!(
                "no successful read from any probed port (probes failed with generic \
                         NVAPI errors; NACK and other DLL/RM errors are not distinguishable); \
                         this is a scan result, not proof of no device and not an \
                         unimplemented-API success"
            );
            if let Some(err) = &last_probe_error {
                out["last_probe_error"] = json!(err);
            }
        }
        return Ok(out);
    }
    // --scan [START [END]]: probe an address range for responding
    // slaves (one read of 1 byte each, no register); any error is
    // treated as "no device at this address". Absent = single read.
    if let Some(range) = invocation.options.get("scan") {
        let (start, end) = match range.len() {
            0 => (0x08, 0x77),
            1 => {
                let start = parse_hex_or_dec_u32(&range[0], "scan start")?;
                (start, 0x77)
            }
            _ => (
                parse_hex_or_dec_u32(&range[0], "scan start")?,
                parse_hex_or_dec_u32(&range[1], "scan end")?,
            ),
        };
        let (start, end) = (start.clamp(0x08, 0x77), end.clamp(0x08, 0x77));
        let mut tx = parse_i2c_options(invocation)?;
        tx.register.clear();
        let mut responding = Vec::new();
        let mut unavailable_error: Option<String> = None;
        let mut probe_errors = 0usize;
        let mut last_probe_error: Option<String> = None;
        for address in start..=end {
            tx.address = address as u8;
            // Any Err is a failed read — the DLL collapses RM -19
            // (NACK-like) and unmapped defaults to generic -1, so a
            // failure is "no successful read (NACK or DLL/driver
            // error)", not proof of no device. An unimplemented/
            // unsupported transport (NoImplementation/NotSupported) is
            // different: never report that as ok:true count:0.
            match run(target, QueryNvapiI2cRead(tx.clone())) {
                Ok(report) => {
                    let first = report.output.first().copied().unwrap_or(0xFF);
                    responding.push(json!({
                        "address": format!("0x{address:02X}"),
                        "first_byte": format!("{first:02X}"),
                    }));
                }
                Err(e) if error_is_nvapi_unavailable(&e) => {
                    unavailable_error = Some(e.to_string());
                    break;
                }
                Err(e) => {
                    probe_errors += 1;
                    last_probe_error = Some(e.to_string());
                }
            }
        }
        if responding.is_empty()
            && let Some(err) = unavailable_error
        {
            return Err(CliError::new(format!(
                "get-i2c --scan: NVAPI I2C transport is unavailable on this GPU/driver \
                         ({err}); no scan was possible"
            )));
        }
        let addresses: Vec<String> = responding
            .iter()
            .filter_map(|v| v.get("address").and_then(|a| a.as_str().map(String::from)))
            .collect();
        let mut out = json!({
            "scan": { "start": format!("{start:#04x}"), "end": format!("{end:#04x}") },
            "responding": responding,
            "addresses": addresses,
            "count": responding.len(),
            "probe_errors": probe_errors,
        });
        if responding.is_empty() {
            out["note"] = json!(
                "no successful read from any probed address (probes failed with \
                         generic NVAPI errors; NACK and other DLL/RM errors are not \
                         distinguishable); this is a completed scan, not proof of no device \
                         and not an unimplemented-API success"
            );
            if let Some(err) = &last_probe_error {
                out["last_probe_error"] = json!(err);
            }
        }
        return Ok(out);
    }
    let tx = parse_i2c_options(invocation)?;
    let bytes = run(target, QueryNvapiI2cRead(tx))?.output;
    let hex: Vec<String> = bytes.iter().map(|b| format!("{b:02X}")).collect();
    Ok(json!({
        "len": bytes.len(),
        "bytes_hex": hex.join(" "),
    }))
}

pub(super) fn exec_set_i_2c(target: &GpuTarget<'_>, invocation: &Invocation) -> CliResult<Value> {
    let force = invocation.options.contains_key("force");
    let tx = parse_i2c_options(invocation)?;
    let raw = invocation.positionals[0].replace(',', " ");
    let mut bytes = Vec::new();
    for token in raw.split_whitespace() {
        let token = token.trim_start_matches("0x").trim_start_matches("0X");
        bytes.push(
            u8::from_str_radix(token, 16)
                .map_err(|_| CliError::new(format!("invalid hex byte '{token}' in BYTES")))?,
        );
    }
    if bytes.is_empty() {
        return Err(CliError::new("BYTES must contain at least one hex byte"));
    }
    if bytes.len() > 4096 {
        return Err(CliError::new(format!(
            "set-i2c: {} bytes exceeds the NVAPI I2C data buffer limit (4096)",
            bytes.len()
        )));
    }
    let bytes_len = bytes.len();
    let bytes_hex = bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ");
    run(
        target,
        SetNvapiI2cWrite {
            transaction: tx,
            bytes,
            force,
        },
    )?;
    Ok(json!({
        "applied": true,
        "bytes_written": bytes_len,
        "bytes_hex": bytes_hex,
        "force": force,
        "note": "raw I2C write accepted by the driver; no readback is performed",
    }))
}

pub(super) fn exec_sync_vfp_memory_pstate(target: &GpuTarget<'_>) -> CliResult<Value> {
    sync_memory_pstate_as_p0(target)?;
    Ok(json!({"applied": true}))
}

pub(super) fn exec_get_pstate_freq_range(target: &GpuTarget<'_>) -> CliResult<Value> {
    let pstates = match run(target, QueryPstates) {
        Ok(report) => report.output,
        Err(nvoc_core::Error::Unsupported(reason)) => {
            return Ok(json!({"supported": false, "reason": reason}));
        }
        Err(err) => return Err(err.into()),
    };
    Ok(Value::Array(
        pstates
            .into_iter()
            .map(|pstate| {
                json!({
                    "pstate": nvml_pstate_to_str(pstate.pstate),
                    "min_core_mhz": pstate.min_core_mhz,
                    "max_core_mhz": pstate.max_core_mhz,
                    "min_memory_mhz": pstate.min_memory_mhz,
                    "max_memory_mhz": pstate.max_memory_mhz,
                    "core_clock_supported": pstate.core_clock_supported,
                    "memory_clock_supported": pstate.memory_clock_supported,
                    "core_clock_error": pstate.core_clock_error,
                    "memory_clock_error": pstate.memory_clock_error,
                })
            })
            .collect(),
    ))
}

pub(super) fn exec_get_p_state_lock(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // Native NVAPI P-State level table (the ref tool `-pstate` GET listing).
    // Mirrors the ref tool's "Level[N] P*.Max / Level[N+1] P*.Min" output:
    // level 0 is reserved for "P0.TDP" (the rated-TDP toggle, index 0 in
    // the ref tool's SETTER), then each present pstate contributes a .Max then
    // .Min slot. `index` is the value the ref tool's `-pstate:<index>` SETTER
    // takes; use it with set-pstate-native (TODO).
    // Query all 4 clock-domains (the private table exposes per-pstate
    // min/max for each domain: 0/1/3 are core-ish, 2 is memory on RTX
    // 4060 Laptop). `--domain` restricts to a single domain if given.
    let single_domain = option_one(invocation, "domain")
        .map(|s| s.parse::<usize>())
        .transpose()
        .map_err(|e| CliError::new(format!("invalid --domain: {e}")))?;
    let domains: Vec<usize> = match &single_domain {
        Some(d) => vec![*d],
        None => vec![0, 1, 2, 3],
    };
    // Clock-domain identity (GPU-specific in general; resolved by the ref tool
    // via 0x57B5A5DF). User-confirmed on RTX 4060 Laptop and matching
    // NVML's pstate-limits naming: 0=Graphics/core, 2=Memory, 3=Video.
    let domain_name = |d: usize| -> Option<&'static str> {
        match d {
            0 => Some("graphics"),
            1 => Some("host"), // domain 1 = Host (confirmed via TUI)
            2 => Some("memory"),
            3 => Some("video"),
            _ => None,
        }
    };
    // Pull each domain's table, keyed by the ACTUAL domain id (not
    // its position in `domains`). In the default all-domain read a
    // domain the driver does not expose (e.g. domain 1 = host on
    // Turing) is recorded in missing_domains instead of rejecting the
    // whole table; an explicit --domain request still reports
    // supported:false with that domain in missing_domains.
    let mut per_domain: Vec<(usize, Vec<nvoc_core::PStateLevelEntry>)> = Vec::new();
    let mut missing_domains: Vec<Value> = Vec::new();
    let mut domain_errors: Vec<String> = Vec::new();
    for d in &domains {
        match run(target, QueryNvapiPStateLevels { domain: *d }) {
            Ok(r) => match r.output {
                Some(mut info) => {
                    info.pstates.sort_by_key(|p| p.pstate);
                    per_domain.push((*d, info.pstates));
                }
                None => missing_domains.push(json!({
                    "domain": d,
                    "domain_name": domain_name(*d),
                    "reason": "driver returned no P-State level table for this domain",
                })),
            },
            Err(err) if domains.len() > 1 => {
                let message = err.to_string();
                domain_errors.push(format!("domain {d}: {message}"));
                missing_domains.push(json!({
                    "domain": d,
                    "domain_name": domain_name(*d),
                    "error": message,
                }));
            }
            Err(err) => return Err(err.into()),
        }
    }
    if per_domain.is_empty() {
        if !domain_errors.is_empty() {
            return Err(CliError::new(format!(
                "get-pstate-lock: P-State level table query failed for all requested domains: {}",
                domain_errors.join("; ")
            )));
        }
        return Ok(json!({
            "supported": false,
            "locked_pstates": [],
            "lock_entries": Value::Null,
            "pstates": [],
            "missing_domains": missing_domains,
            "reason": "driver returned no P-State level table for any requested domain",
        }));
    }
    // Build the union of pstate numbers across ALL queried domains
    // (not just the first): a roster carried only by a non-zero
    // domain must still surface.
    let pstates: Vec<u8> = per_domain
        .iter()
        .flat_map(|(_, entries)| entries.iter().map(|p| p.pstate))
        .collect::<std::collections::BTreeSet<u8>>()
        .into_iter()
        .collect();
    // The set of pstates currently LOCKED (via PerfClientLimits
    // 0x39442CFB), from the private limit-status (0x9962C97C). A level's
    // pstate is "locked" when it's in this set — the only way to confirm
    // a SET actually took. None when the driver doesn't expose it.
    let lock_status = run(target, QueryNvapiPStateLockStatus)?.output;
    let locked: std::collections::HashSet<u8> = lock_status
        .as_ref()
        .map(|status| status.locked_pstates.iter().copied().collect())
        .unwrap_or_default();
    let lock_entries: Option<Vec<Value>> = lock_status.as_ref().map(|status| {
        status
            .entries
            .iter()
            .map(|e| {
                json!({
                    "type": e.entry_type,
                    "type_hex": format!("0x{:02X}", e.entry_type),
                    "pstate": e.pstate,
                    "locked": e.locked,
                })
            })
            .collect()
    });
    let domain_mhz = |d: usize, pstate: u8, max: bool| -> Option<f64> {
        per_domain
            .iter()
            .find(|(id, _)| *id == d)?
            .1
            .iter()
            .find(|p| p.pstate == pstate)
            .and_then(|p| if max { p.max_mhz } else { p.min_mhz })
    };
    // We emit one sub-object per domain named after NVML's domain,
    // each with max_frequency_mhz/min_frequency_mhz so the renderer
    // compacts them to "Frequency: Max X MHz, Min Y MHz" (and we omit
    // zeroed domains entirely to keep output terse).
    let mut levels: Vec<serde_json::Value> = Vec::new();
    for pstate in pstates {
        // One flat entry per pstate: max_<domain>_mhz / min_<domain>_mhz
        // sibling keys (NVML-style) so the renderer's compact-range
        // grouping yields one line per domain ("Graphics: Max X MHz,
        // Min Y MHz"). Plus a locked flag from 0x9962C97C. Pn.Max/Min
        // are the bounds of the SAME pstate. P0 often reports nothing
        // (dynamic, not pinned) and is skipped.
        let mut entry = serde_json::Map::new();
        entry.insert("pstate".to_string(), json!(format!("P{}", pstate)));
        if locked.contains(&pstate) {
            entry.insert("locked".to_string(), json!(true));
        }
        for &d in &domains {
            let Some(name) = domain_name(d) else { continue };
            let min = domain_mhz(d, pstate, false);
            let max = domain_mhz(d, pstate, true);
            if max.unwrap_or(0.0) == 0.0 && min.unwrap_or(0.0) == 0.0 {
                continue;
            }
            entry.insert(format!("max_{name}_mhz"), json!(max));
            entry.insert(format!("min_{name}_mhz"), json!(min));
        }
        // Skip a pstate with no surviving domain ranges UNLESS it is
        // locked (a locked P0 may report all-zero clocks because it's
        // dynamic, but the user still wants to see the lock).
        let header_len = 1 + if locked.contains(&pstate) { 1 } else { 0 };
        if entry.len() <= header_len && !locked.contains(&pstate) {
            continue;
        }
        levels.push(Value::Object(entry));
    }
    Ok(json!({
        "supported": true,
        "locked_pstates": locked.iter().copied().collect::<Vec<u8>>(),
        "lock_entries": lock_entries,
        "pstates": levels,
        "missing_domains": missing_domains,
    }))
}

pub(super) fn exec_get_supported_legacy_application_freq(
    target: &GpuTarget<'_>,
) -> CliResult<Value> {
    let clocks = match run(target, QuerySupportedApplicationsClocks) {
        Ok(report) => report.output,
        Err(nvoc_core::Error::Unsupported(reason)) => {
            return Ok(json!({"supported": false, "reason": reason}));
        }
        Err(err) => return Err(err.into()),
    };
    Ok(Value::Array(
        clocks
            .into_iter()
            .map(|clock| {
                json!({
                    "memory_mhz": clock.memory_mhz,
                    "graphics_mhz": clock.graphics_mhz,
                })
            })
            .collect(),
    ))
}

pub(super) fn exec_get_fan_info(
    adapter: BackendAdapter,
    target: &GpuTarget<'_>,
) -> CliResult<Value> {
    match adapter {
        BackendAdapter::Nvapi => {
            // Private FanCoolers family: presence mask (GetInfo
            // 0x65CE5BFC) + type/min/max (GetControl 0xCF86B990) +
            // current speed/level/PWM (GetStatus 0x3CC2D181). RE'd from
            // ref tool 2 pollFanSpeed. Speed fields are in the DRIVER's
            // scale — on some GPUs that's the 0..65536 duty grid
            // (2070 desktop observed), not physical RPM.
            // current_level_percent = private status dword 20 Q16.16 level
            // (matches public ClientFanCoolersGetStatus / NVML fan speed);
            // current_pwm_percent = status dword 24 Q16.16 PWM duty (distinct
            // value that can legitimately differ). Both are null when the
            // driver only accepted the V1 GetStatus stamp (payload geometry
            // unproven). public_level_percent is the public status integer
            // percent for cross-checking.
            let coolers = run(target, QueryNvapiCoolerInfo)?.output;
            let count = coolers.len();
            let mut value = json!({
                "count": count,
                "percent_semantics": "current_level_percent = private FanCoolerGetStatus dword20 Q16.16 fan level (matches public ClientFanCoolersGetStatus/NVML fan speed); current_pwm_percent = status dword24 Q16.16 PWM duty (distinct); public_level_percent = public ClientFanCoolersGetStatus level",
                "coolers": coolers.iter().map(|c| json!({
                    "index": c.index,
                    "type": c.cooler_type,
                    "min": c.min,
                    "max": c.max,
                    "current": c.current,
                    "current_level_percent": c.current_level_percent,
                    "current_pwm_percent": c.current_pwm_percent,
                    "public_level_percent": c.public_level_percent,
                    // Raw NV_COOLER_POLICY: which mode the cooler is
                    // in (1=Manual pin, 8=SW temp curve, 16=SW
                    // silent, 32=factory default). null = the public
                    // GetCoolerSettings family is capability-gated
                    // on this card (GP104 -104); the reset path then
                    // uses control-block policy Default (32).
                    "control_policy": c.control_policy,
                    "default_policy": c.default_policy,
                })).collect::<Vec<_>>(),
            });
            if count == 0 {
                value["note"] = json!(
                    "NVAPI exposed no fan coolers (FanCoolerGetInfo presence mask 0); common on EC-managed laptop fans or fanless/SoC GPUs — this is the NVAPI-visible count, not proof of physical fan absence"
                );
            }
            Ok(value)
        }
        BackendAdapter::Nvml => match run(target, QueryFanInfo) {
            Ok(report) => {
                let fan = report.output;
                let mut value = json!({
                    "count": fan.count,
                    "min_percent": fan.min_speed,
                    "max_percent": fan.max_speed,
                    "current_percent": fan.current_speed,
                });
                if fan.count == 0 {
                    value["note"] = json!(
                        "NVML reports 0 fans (fanless/passive GPU or no NVML fan surface exposed) — \
                         count 0 is a successful query, not an error"
                    );
                }
                Ok(value)
            }
            Err(nvoc_core::Error::Unsupported(reason)) => {
                Ok(json!({"supported": false, "reason": reason}))
            }
            Err(err) => Err(err.into()),
        },
    }
}

pub(super) fn exec_get_fan_curve(target: &GpuTarget<'_>) -> CliResult<Value> {
    let info = run(target, GetFanCurves)?.output;
    Ok(json!({
        "supported": info.supported,
        "layout": info.layout,
        "reason": info.reason,
        "curves": info.curves
            .iter()
            .map(|c| json!({
                "index": c.index,
                "points": c.points.iter().map(|p| json!({
                    "temp_c": p.temp_c,
                    "rpm": p.rpm,
                })).collect::<Vec<_>>(),
            }))
            .collect::<Vec<_>>(),
        "legacy_policy_ids": info.legacy_policy_ids,
    }))
}

pub(super) fn exec_get_fan_policy_info(target: &GpuTarget<'_>) -> CliResult<Value> {
    let info = run(target, QueryNvapiFanPolicyInfo)?.output;
    Ok(match info {
        None => json!({
            "supported": false,
            "reason": nvoc_core::last_status_error().unwrap_or_else(|| {
                "driver does not expose ClientFanPoliciesGetInfo".to_string()
            }),
        }),
        Some(i) => json!({
            "supported": i.supported,
            "reason": i.reason,
            "layout": i.layout,
            "raw": i.raw.iter().map(|b| format!("{:02x}", b)).collect::<String>(),
            "entries": i.entries.iter().map(|e| json!({
                "dword0": e.dword0,
                "active": e.active,
                "flags": e.flags,
            })).collect::<Vec<_>>(),
        }),
    })
}

pub(super) fn exec_set_fan_curve(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let index: u8 = invocation.positionals[0].parse().map_err(|e| {
        CliError::new(format!(
            "invalid curve index {:?}: {e}",
            invocation.positionals[0]
        ))
    })?;
    let points = parse_fan_curve_points(&invocation.positionals[1])?;
    if points.len() != 3 {
        return Err(CliError::new(format!(
            "expected 3 points (temp:rpm,temp:rpm,temp:rpm), got {}",
            points.len()
        )));
    }
    // Driver requires strictly-increasing temperature AND RPM lanes.
    for w in points.windows(2) {
        if w[1].temp_c <= w[0].temp_c || w[1].rpm <= w[0].rpm {
            return Err(CliError::new(
                "fan-curve points must be strictly increasing in both temperature and RPM",
            ));
        }
    }
    let activated = invocation.options.contains_key("activate");
    if activated {
        // Fail closed: the NDA Cooler control block carries only an
        // override bit + level (no policy enum). Sending
        // TemperatureContinuous + level 0 now sets bit0=1 with level 0
        // (a 0% duty pin), not a curve-mode switch. Do not write the
        // curve with a misleading "activated" result; the library
        // needs a policy-only switch before this flag can be safe.
        return Err(CliError::new(
            "set-fan-curve --activate: refusing — the NDA control block cannot switch to \
                     TemperatureContinuous without sending an explicit level override (bit0=1), \
                     which would pin 0% duty instead of enabling the curve. Write the curve \
                     without --activate, then select the SW temperature-curve policy with the \
                     driver/OEM tool (or use set-fan-speed --policy manual <percent> for an \
                     explicit pinned duty).",
        ));
    }
    let curve = run(target, SetFanCurve { index, points })?;
    Ok(json!({
        "applied": curve.output.applied.iter().map(|p| json!({
            "temp_c": p.temp_c,
            "rpm": p.rpm,
        })).collect::<Vec<_>>(),
        "policy_switched_to_continuous": false,
        "policy_note": "curve slot written; the cooler policy is unchanged — check get-fan-info --nvapi control_policy",
    }))
}

pub(super) fn exec_reset_fan_curve_cmd(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // NVAPI fan reset: private FanPolicySetControl (NDA
    // 0x2B2A2A45, struct 0x214AC) — GET the policy block, OR
    // `1 << curve` into the +0x08 reset bitmask, SET. Works where the
    // public RestoreCoolerSettings is rejected with NOT_SUPPORTED
    // (desktop 3060/2070 without a user-mode cooler table).
    let curve = option_one(invocation, "curve")
        .map(|s| s.parse::<u8>())
        .transpose()
        .map_err(|e| CliError::new(format!("invalid --curve: {e}")))?
        .unwrap_or(0);
    if curve >= 4 {
        return Err(CliError::new(format!(
            "invalid --curve {curve}: slot range is 0-3"
        )));
    }
    run(target, ResetFanCurve { index: curve })?;
    Ok(json!({"applied": true, "curve": curve, "reset": true}))
}

pub(super) fn exec_set_fanstop_status(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // FanArbiterSet NDA 0x44CD3014 (struct 0x10144): toggle
    // zero-RPM fan stop for a curve slot. RE'd from ref tool's
    // setFanCurve's tail call.
    let enable = match invocation.positionals[0].to_lowercase().as_str() {
        "on" | "1" | "true" => true,
        "off" | "0" | "false" => false,
        other => {
            return Err(CliError::new(format!(
                "invalid fan-stop state {other:?}: expected on|off"
            )));
        }
    };
    let curve = option_one(invocation, "curve")
        .map(|s| s.parse::<u8>())
        .transpose()
        .map_err(|e| CliError::new(format!("invalid --curve: {e}")))?
        .unwrap_or(0);
    run(
        target,
        SetFanStop {
            curve_index: curve,
            enable,
        },
    )?;
    Ok(json!({"applied": true, "curve": curve, "fan_stop": enable}))
}

pub(super) fn exec_get_temp_limit(
    adapter: BackendAdapter,
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // Three views of "temperature threshold":
    //  - NVML: the classic Shutdown/Slowdown/GpuMax/GpsCurr/... table.
    //  - NVAPI target-temp policies: the private 温度墙 policy table —
    //    every slot the driver exposes (private GET-prime 0xC4554575).
    //    On RTX 4060 Laptop idx 2 is the "GPU Target Temperature" wall
    //    (matches nvidia-smi and NVML's GpsCurr channel); on RTX 50
    //    desktop slots 0=GPU / 1=Hotspot / 4=Memory. This is where the
    //    set-temp-limit --nvapi --slot (v2|984 curve-quad) writes read back.
    //  - NVAPI thermal-policy status: the documented
    //    ClientThermalPoliciesGetStatus family — per-armed policy temp
    //    wall + bRemoveTdpLimit + PFF throttle curve. This is the
    //    read-back of `set-temp-limit --nvapi --pff-curve /
    //    --remove-tdp-limit` (10/40-series lane); RTX 50 desktop arms
    //    no policies (empty list).
    //
    // Backend routing:
    //  - auto (default) → ALL views at once, keyed `nvml` / `nvapi`;
    //    each NVAPI section degrades to `{"supported": false, ...}`
    //    instead of failing the whole readout.
    //  - `--nvml` → legacy flat NVML array only.
    //  - `--nvapi` → legacy flat target-temp array only.
    let explicit = invocation.backend != BackendChoice::Auto;
    if explicit {
        let mut entries: Vec<Value> = Vec::new();
        if adapter == BackendAdapter::Nvapi {
            // Auto-discover the target-temp wall index (private GetInfo:
            // GPS idx, else acoustics fallback) so the "(TargetTemp)" tag
            // follows the driver's own choice instead of a hardcoded 2.
            let chosen_idx = run(target, QueryNvapiTargetTempPolicyIndex)
                .ok()
                .and_then(|r| r.output);
            let policies = run(target, QueryNvapiTargetTempPolicies)?.output;
            for p in policies {
                // Name is just the index (the human renderer prefixes the
                // "Threshold" label, so "2" -> "Threshold 2"). Only the
                // auto-discovered wall slot gets the "(TargetTemp)" tag.
                let is_wall = chosen_idx == Some(p.policy_index);
                entries.push(target_temp_policy_entry_json(&p, is_wall));
            }
        } else {
            let thresholds = run(target, QueryTemperatureThresholds)?.output;
            for item in thresholds {
                entries.push(json!({"name": item.name, "celsius": item.celsius}));
            }
        }
        return Ok(Value::Array(entries));
    }
    // Default: both backends, all three views.
    let nvml_view = match run(target, QueryTemperatureThresholds) {
        Ok(report) => Value::Array(
            report
                .output
                .iter()
                .map(|t| json!({"name": t.name, "celsius": t.celsius}))
                .collect(),
        ),
        Err(e) => json!({"supported": false, "error": e.to_string()}),
    };
    let target_temps = || -> Result<Vec<Value>, nvoc_core::Error> {
        let chosen_idx = run(target, QueryNvapiTargetTempPolicyIndex)
            .ok()
            .and_then(|r| r.output);
        let policies = run(target, QueryNvapiTargetTempPolicies)?.output;
        // Per-slot bRemoveTdpLimit mirror from the raw TARGET v2|984
        // buffer (entry dword14, active-low) — the only flag readout
        // on GPUs where the documented STATUS family arms nothing.
        // Best-effort: the section stays useful when it refuses.
        let tdp_flags = run(target, QueryNvapiTargetRemoveTdpFlags)
            .ok()
            .map(|r| r.output);
        Ok(policies
            .iter()
            .map(|p| {
                let is_wall = chosen_idx == Some(p.policy_index);
                let mut entry = target_temp_policy_entry_json(p, is_wall);
                // Turing pairing note (live-verified on 2070): slot 0
                // and slot 2 SHARE driver state — 2 is the writable
                // target-temp wall, 0 mirrors its throttle quad (a
                // --slot 2 write shows up in 0's read-back). Attached
                // as a separate note key, never overriding the slot
                // identity.
                if p.policy_index == 0
                    && policies.iter().any(|q| q.policy_index == 2)
                    && let Some(obj) = entry.as_object_mut()
                {
                    obj.insert(
                        "note".into(),
                        json!("mirrors slot 2 (shared driver state; 2 is the writable wall)"),
                    );
                }
                if let Some(obj) = entry.as_object_mut() {
                    // The d14 mirror is only meaningful on an armed
                    // policy slot (T13 verified the wall slot);
                    // elsewhere a raw 0 would decode as a phantom
                    // "remove_tdp = true".
                    if is_wall
                        && let Some(flags) = &tdp_flags
                        && let Some(v) = flags.get(p.policy_index)
                        && let Some(v) = v
                    {
                        obj.insert("remove_tdp_limit".into(), json!(v));
                    }
                }
                entry
            })
            .collect())
    };
    let policies_status = || -> Result<Vec<Value>, nvoc_core::Error> {
        let entries = run(target, QueryNvapiThermalPoliciesStatus)?.output;
        Ok(entries
            .iter()
            .map(|p| {
                let mut entry = json!({
                    "policy_id": p.policy_id,
                    "celsius": p.celsius,
                    "remove_tdp_limit": p.remove_tdp_limit,
                });
                if !p.pff_points.is_empty() {
                    entry["pff_curve"] = Value::Array(
                                p.pff_points
                                    .iter()
                                    .map(|(temp_c, freq_khz)| {
                                        json!({"temp_c": temp_c, "freq_khz": freq_khz})
                                    })
                                    .collect(),
                            );
                }
                entry
            })
            .collect())
    };
    // RM-lane compact STATUS (mVolt+ "Thermal limits" readout): the
    // read face that stays alive on RTX 50 desktop where the
    // documented family arms nothing. None = lane unavailable
    // (impl not loaded / signature absent) → supported:false.
    let compact_status = || -> Value {
        match run(target, QueryNvapiCompactThermalPolicies) {
            Ok(report) => match report.output {
                Some(v) => Value::Array(
                    v.iter()
                        .map(|p| {
                            let mut entry = json!({
                                "slot": p.slot,
                                "celsius": p.celsius,
                                "remove_tdp_limit": p.remove_tdp_limit,
                                "throttle_quad_c": p.quad,
                            });
                            if !p.pff_points.is_empty() {
                                entry["pff_curve"] = Value::Array(
                                            p.pff_points
                                                .iter()
                                                .map(|(temp_c, freq_khz)| {
                                                    json!({"temp_c": temp_c, "freq_khz": freq_khz})
                                                })
                                                .collect(),
                                        );
                            }
                            entry
                        })
                        .collect(),
                ),
                None => {
                    json!({"supported": false, "reason": "RM lane unavailable (nvapi64_impl not loaded or transport signature absent)"})
                }
            },
            Err(e) => json!({"supported": false, "error": e.to_string()}),
        }
    };
    Ok(json!({
        "nvml": nvml_view,
        "nvapi": {
            "target_temp_policies": match target_temps() {
                Ok(v) => json!(v),
                Err(e) => json!({"supported": false, "error": e.to_string()}),
            },
            "thermal_policies_status": match policies_status() {
                Ok(v) => json!(v),
                Err(e) => json!({"supported": false, "error": e.to_string()}),
            },
            "rm_lane_policies": compact_status(),
        },
    }))
}

pub(super) fn exec_get_legacy_temp_sensor(target: &GpuTarget<'_>) -> CliResult<Value> {
    let sensors = run(target, QueryNvapiThermalSettings)?.output;
    Ok(Value::Array(
        sensors
            .into_iter()
            .map(|s| {
                json!({
                    "target": format!("{:?}", s.target),
                    "controller": format!("{:?}", s.controller),
                    "current_c": s.current_c,
                    "min_c": s.min_c,
                    "max_c": s.max_c,
                })
            })
            .collect(),
    ))
}

pub(super) fn exec_get_power_mode(target: &GpuTarget<'_>) -> CliResult<Value> {
    let s = run(target, GetPowerMode)?.output;
    Ok(json!({
        "supported": s.supported,
        "active": s.active,
        "mode_mask": s.mode_mask,
        "max_mode_idx": s.max_mode_idx,
    }))
}

pub(super) fn exec_set_power_mode(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let arg = invocation.positionals[0].to_lowercase();
    let max = match arg.as_str() {
        "max" | "high" | "performance" => true,
        "balanced" | "normal" | "adaptive" => false,
        _ => {
            return Err(CliError::new(format!(
                "invalid power mode {arg:?}: expected max|balanced"
            )));
        }
    };
    run(target, SetPowerMode { max })?;
    Ok(json!({"applied": true, "power_mode": if max { "Max" } else { "Balanced" } }))
}

pub(super) fn exec_get_throttle_reasons(target: &GpuTarget<'_>) -> CliResult<Value> {
    let status = match run(target, QueryThrottleReasons) {
        Ok(report) => report.output,
        Err(nvoc_core::Error::Unsupported(reason)) => {
            return Ok(json!({"supported": false, "reason": reason}));
        }
        Err(err) => return Err(err.into()),
    };
    let reasons_json = Value::Array(
        status
            .reasons
            .into_iter()
            .map(|item| json!({"name": item.name, "active": item.active}))
            .collect(),
    );
    // NVML violation status is queried off the same NVML handle and
    // appends the driver's cumulative per-policy violation times
    // (the "how long was each modality limiting" breakdown). It is
    // best-effort: per-policy failures keep their root NVML error instead of
    // being rendered as zero seconds, and no violation report at all still
    // leaves the throttle-reason snapshot intact.
    let violation = run(target, QueryViolationStatus)?.output;
    let violation_json = violation.map(|report| {
        json!({
            "entries": report.entries.iter().map(|entry| {
                match &entry.error {
                    Some(error) => json!({
                        "name": entry.name,
                        "seconds": Value::Null,
                        "error": error,
                    }),
                    None => json!({
                        "name": entry.name,
                        "seconds": entry.violation_time_ns as f64 / 1_000_000_000.0,
                    }),
                }
            }).collect::<Vec<_>>(),
            "since": format_reference_time(report.reference_time_us),
        })
    });
    let reason_bit_limitation = if let Some(fallback) = &status.fallback_reason {
        format!(
            "NVML nvmlDeviceGetCurrentClocksEventReasons was unavailable ({fallback}); fell back to \
             nvmlDeviceGetCurrentClocksThrottleReasons, which decodes the 9 legacy bits and omits \
             Board Limit (0x200) and Reliability (0x400); the violation entries Brd-Lim/Rel carry \
             cumulative policy counters, not current-state bits"
        )
    } else {
        "NVML nvmlDeviceGetCurrentClocksEventReasons decoded all 11 known reason bits (including \
         Board Limit 0x200 and Reliability 0x400); the violation entries Brd-Lim/Rel carry \
         cumulative policy counters, not current-state bits"
            .to_string()
    };
    let mut value = json!({
        "supported": true,
        "reasons": reasons_json,
        "active_mask": status.active_mask,
        "active_mask_hex": format!("0x{:016X}", status.active_mask),
        "unknown_active_bits": status.unknown_active_bits,
        "unknown_active_bits_hex": format!("0x{:016X}", status.unknown_active_bits),
        "reason_source": status.source,
        "violation": violation_json,
        "reason_bit_limitation": reason_bit_limitation,
    });
    if let Some(fallback) = &status.fallback_reason {
        value["fallback_reason"] = json!(fallback);
    }
    Ok(value)
}

pub(super) fn exec_get_public_power_limit(
    adapter: BackendAdapter,
    target: &GpuTarget<'_>,
) -> CliResult<Value> {
    // Merged power-limit getter (old get-power-limit + the power half
    // of the old get-tdp-temp-limits). Adapter routes the plane:
    //  - NVML: the power-management limits in watts (min/current/max,
    //    nvidia-smi -pl territory).
    //  - NVAPI: the ClientPowerPolicies TDP percent range
    //    (min/default/max) — fields stay None → null when the driver
    //    reports no power-policy entries — plus the mobile TGP watt
    //    range when the private ClientTgpWatt family answers (the
    //    old get-power-limit NVAPI fallback surface).
    match adapter {
        BackendAdapter::Nvapi => {
            let limits = run(target, QueryTdpTempLimits)?.output;
            let public_percent_supported = limits.min_tdp.is_some()
                || limits.default_tdp.is_some()
                || limits.max_tdp.is_some();
            let mut value = json!({
                "min_tdp_percent": limits.min_tdp.map(|v| v.0),
                "default_tdp_percent": limits.default_tdp.map(|v| v.0),
                "max_tdp_percent": limits.max_tdp.map(|v| v.0),
                "public_tdp_percent_supported": public_percent_supported,
            });
            if !public_percent_supported {
                value["public_tdp_percent_note"] = json!(
                    "driver returned no public ClientPowerPolicies TDP-percent entries; \
                             the null percent fields are an absent surface, not an error"
                );
            }
            match run(target, QueryNvapiTgpWattRange) {
                Ok(report) => match report.output {
                    Some(range) => {
                        value["tgp_range"] = tgp_range_json(&range);
                        if range.unbounded
                            && range.default_watt.is_some()
                            && range.max_watt.is_none()
                        {
                            value["tgp_range_note"] = json!(
                                "selected row's max ceiling is an unbounded sentinel \
                                         (max_watt null); default_watt is the rated TGP"
                            );
                        }
                    }
                    None => {
                        value["tgp_range"] = Value::Null;
                        value["tgp_range_note"] =
                            json!("private ClientTgpWatt family is not exposed on this GPU/driver");
                    }
                },
                Err(e) => {
                    value["tgp_range"] = Value::Null;
                    value["tgp_range_error"] = json!(e.to_string());
                }
            }
            Ok(value)
        }
        BackendAdapter::Nvml => {
            let power = run(target, QueryPowerLimits)?.output;
            Ok(json!({
                "source": "nvml",
                "min_watt": power.min_watts,
                "current_watt": power.current_watts,
                "max_watt": power.max_watts,
            }))
        }
    }
}

pub(super) fn exec_get_public_temp_limit(target: &GpuTarget<'_>) -> CliResult<Value> {
    // Temp-limit half of the old get-tdp-temp-limits. Documented
    // entries are iterated independently of GetThermalSettings; when
    // empty (GB10/RTX 50) the private target-temp range is used and
    // `source`/`reason` make any absence explicit instead of four
    // silent nulls (F87).
    let limits = run(target, QueryTdpTempLimits)?.output;
    Ok(json!({
        "min_temp_c": limits.min_temp.map(|v| v.0),
        "default_temp_c": limits.default_temp.map(|v| v.0),
        "max_temp_c": limits.max_temp.map(|v| v.0),
        "curve": limits.throttle_curve.map(|c| format!("{:?}", c)),
        "supported": limits.temp_limit_supported,
        "source": limits.temp_limit_source,
        "reason": limits.temp_limit_reason,
    }))
}

pub(super) fn exec_get_legacy_gpc_rail_volt_range(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // Merged from get-legacy-overvolt-ranges + get-legacy-p0-core-max-voltage-delta.
    // QueryLegacyCoreOvervoltRanges returns (pstate, current, min, max) per pstate;
    // --pstate filters to one (the old P0-max-delta command was the P0 .max field).
    let pstate_filter = option_one(invocation, "pstate");
    let ranges = run(target, QueryLegacyCoreOvervoltRanges)?.output;
    let value = legacy_core_overvolt_ranges_json(&ranges, pstate_filter);
    if value.as_array().is_some_and(Vec::is_empty) {
        // An empty rc=0 array reads like a silent success. Some
        // GPUs/drivers (GB10/GB20B, Windows 621.40 Ada) expose no
        // Pstates20 baseVoltage Core/GPC entries; emit an explicit
        // unsupported result with a platform-neutral reason so
        // callers/audit can distinguish "not exposed" from "zero".
        let reason = if ranges.is_empty() {
            "Pstates20 baseVoltage exposes no Core/GPC overvolt range entries on this GPU \
                     (the legacy GPC rail voltage-range table is not exposed by this driver)"
        } else {
            "no legacy Core/GPC overvolt range entry matches the requested --pstate filter"
        };
        // Do not let an unrelated earlier probe's status leak into
        // the explicit reason object via annotate_last_error.
        nvoc_core::clear_status_error();
        return Ok(json!({
            "ranges": [],
            "supported": false,
            "reason": reason,
        }));
    }
    Ok(value)
}

pub(super) fn exec_get_legacy_gpc_rail_overvolt_limit(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let pstate = option_pstate_nvapi(invocation)?;
    let result = run(target, QueryPstateBaseVoltage { pstate }).map(|report| report.output);
    legacy_gpc_rail_overvolt_limit_json(pstate, result)
}

/// Shape the legacy GPC rail overvolt-limit output. An empty Pstates20
/// baseVoltage table is a clean capability refusal (`supported:false` +
/// reason, rc=0) matching the sibling `get-legacy-gpc-rail-volt-range`
/// command; only a genuinely missing P-State or API failure stays an error.
fn legacy_gpc_rail_overvolt_limit_json(
    pstate: PState,
    result: Result<nvoc_core::PstateBaseVoltage, nvoc_core::Error>,
) -> CliResult<Value> {
    match result {
        Ok(voltage) => Ok(json!({
            "supported": true,
            "pstate": pstate_label(voltage.pstate),
            "voltage_domain": voltage_domain_label(voltage.voltage_domain),
            "editable": voltage.editable,
            "voltage_uv": voltage.voltage.0,
            "delta_uv": voltage.delta.0,
            "min_delta_uv": voltage.min_delta.0,
            "max_delta_uv": voltage.max_delta.0,
        })),
        Err(nvoc_core::Error::Unsupported(reason)) => {
            nvoc_core::clear_status_error();
            Ok(json!({
                "supported": false,
                "pstate": pstate_label(pstate),
                "reason": reason,
            }))
        }
        Err(err) => Err(err.into()),
    }
}

#[cfg(test)]
mod legacy_overvolt_limit_tests {
    use super::legacy_gpc_rail_overvolt_limit_json;
    use nvoc_core::{Error, Microvolts, MicrovoltsDelta, PState, PstateBaseVoltage, VoltageDomain};

    #[test]
    fn empty_pstates20_basevoltages_is_structured_unsupported_not_rc1() {
        let err = Error::Unsupported(
            "P0 Core baseVoltage entry not found — Pstates20 exposes no baseVoltage entries              for this P-State (the legacy GPC rail overvolt limit is not exposed by this driver)"
                .to_string(),
        );
        let out = legacy_gpc_rail_overvolt_limit_json(PState::P0, Err(err)).unwrap();
        assert_eq!(out["supported"], false);
        assert_eq!(out["pstate"], "P0");
        assert!(
            out["reason"]
                .as_str()
                .is_some_and(|r| r.contains("no baseVoltage entries"))
        );
        // A missing P-State remains an error (explicit malformed probe).
        let missing = Error::Custom("P9 pstate not found".into());
        assert!(legacy_gpc_rail_overvolt_limit_json(PState::P0, Err(missing)).is_err());
    }

    #[test]
    fn present_entry_reports_supported_true() {
        let value = PstateBaseVoltage {
            pstate: PState::P0,
            voltage_domain: VoltageDomain::Core,
            editable: true,
            voltage: Microvolts(900_000),
            delta: MicrovoltsDelta(100_000),
            min_delta: MicrovoltsDelta(0),
            max_delta: MicrovoltsDelta(100_000),
        };
        let out = legacy_gpc_rail_overvolt_limit_json(PState::P0, Ok(value)).unwrap();
        assert_eq!(out["supported"], true);
        assert_eq!(out["voltage_uv"], 900_000);
        assert_eq!(out["delta_uv"], 100_000);
    }
}

pub(super) fn exec_get_public_gpc_rail_volt_boost(target: &GpuTarget<'_>) -> CliResult<Value> {
    let boost = run(target, QueryVoltageBoost)?.output;
    Ok(json!({"voltage_boost_percent": boost.voltage_boost.map(|v| v.0)}))
}

pub(super) fn exec_get_autoboost_status(target: &GpuTarget<'_>) -> CliResult<Value> {
    let state = match run(target, QueryAutoBoost) {
        Ok(report) => report.output,
        Err(nvoc_core::Error::Unsupported(reason)) => {
            return Ok(json!({"supported": false, "reason": reason}));
        }
        Err(err) => return Err(err.into()),
    };
    Ok(json!({
        "supported": true,
        "enabled": state.enabled,
        "default_enabled": state.default_enabled,
    }))
}

pub(super) fn exec_get_autoboost_support(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let api_type = parse_api_restriction_api(&invocation.positionals[0])?;
    let state = match run(target, QueryApiRestriction { api_type }) {
        Ok(report) => report.output,
        Err(nvoc_core::Error::Unsupported(reason)) => {
            return Ok(json!({"supported": false, "reason": reason}));
        }
        Err(err) => return Err(err.into()),
    };
    Ok(json!({
        "supported": true,
        "api": api_restriction_api_label(state.api_type),
        "restricted": state.restricted,
    }))
}

pub(super) fn exec_get_edid(target: &GpuTarget<'_>, invocation: &Invocation) -> CliResult<Value> {
    let display_id = parse_display_id(&invocation.positionals[0])?;
    let edid = run(target, QueryEdid { display_id })?.output;
    let interpreted: Vec<Value> = parse_edid(&edid.bytes)
        .into_iter()
        .map(|(k, v)| json!({ k: v }))
        .collect();
    Ok(json!({
        "display_id": format!("0x{:08X}", edid.display_id),
        "bytes": edid.bytes.len(),
        "edid_hex": bytes_to_upper_hex(&edid.bytes),
        "interpreted": interpreted,
    }))
}

pub(super) fn exec_set_pstate_global_freq_offset(
    adapter: BackendAdapter,
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let domain = option_domain(invocation, ClockDomain::Graphics)?;
    set_clock_offset(target, adapter, invocation, domain)
}

pub(super) fn exec_set_subdomain_freq_ratio(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let ratio: f64 = invocation.positionals[0]
        .trim()
        .parse()
        .map_err(|e| CliError::new(format!("invalid ratio: {e}")))?;
    let src = option_u32(invocation, "src")?.unwrap_or(0);
    let dst = option_u32(invocation, "dst")?.unwrap_or(1);
    let index = option_usize(invocation, "index")?;
    let landed = run(
        target,
        SetSubdomainFreqRatio {
            ratio,
            src,
            dst,
            index,
            force: invocation.options.contains_key("force"),
        },
    )?
    .output;
    match landed {
        Some(raw) => Ok(json!({
            "applied": true,
            "relation": match index {
                Some(i) => json!(i),
                None => json!(format!("src={src} dst={dst}")),
            },
            "raw": raw,
            "ratio": raw as f64 / 65536.0,
        })),
        None => Ok(json!({
            "applied": false,
            "note": "driver did not retain the value",
        })),
    }
}

pub(super) fn exec_reset_subdomain_freq_ratio(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let src = option_u32(invocation, "src")?.unwrap_or(0);
    let dst = option_u32(invocation, "dst")?.unwrap_or(1);
    let index = option_usize(invocation, "index")?;
    let landed = run(
        target,
        ResetSubdomainFreqRatio {
            src,
            dst,
            index,
            force: invocation.options.contains_key("force"),
        },
    )?
    .output;
    match landed {
        Some(raw) => Ok(json!({
            "applied": true,
            "relation": match index {
                Some(i) => json!(i),
                None => json!(format!("src={src} dst={dst}")),
            },
            "raw": raw,
            "ratio": raw as f64 / 65536.0,
        })),
        None => Ok(json!({
            "applied": false,
            "note": "driver did not retain the value",
        })),
    }
}

pub(super) fn exec_set_overclocked_pstates(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let enable = parse_bool(&invocation.positionals[0])?;
    run(target, SetNvapiOverclockedPstates { enable })?;
    Ok(json!({
        "applied": true,
        "overclocked_pstates": if enable { "unlocked" } else { "restored" },
    }))
}

pub(super) fn exec_get_pstates_2_0_private(target: &GpuTarget<'_>) -> CliResult<Value> {
    const REQUESTED_STAMP: u32 = 81044;
    let dump = run(
        target,
        QueryNvapiPstates20Private {
            stamp: REQUESTED_STAMP,
        },
    )?
    .output;
    // The 621.40 GetPstates20Private handler fills counts/records
    // but does not write the stamp dword at +0 back: the buffer
    // value is our caller-seeded candidate. It is accepted by
    // status 0 (nvapi-rs retries the other tier on -9), not a driver
    // echo — report it as the accepted caller-seeded tier.
    let stamp_tier = match dump.stamp {
        81044 => "base",
        146840 => "extended",
        _ => "unknown",
    };
    let source = format!("GetPstates20Private 0xC5DDF56E (stamp {})", dump.stamp);
    Ok(json!({
        "source": source,
        "stamp": dump.stamp,
        "stamp_requested": REQUESTED_STAMP,
        "stamp_tier": stamp_tier,
        "stamp_fallback_used": dump.stamp != REQUESTED_STAMP,
        "stamp_tier_known": matches!(dump.stamp, 81044 | 146840),
        "stamp_note": "621.40 GetPstates20Private handler does not write the stamp dword back; this is the caller-seeded accepted tier (status 0), not a driver echo",
        "caps_editable": dump.caps_editable,
        "flags_raw": dump.flags_raw,
        "num_pstates": dump.num_pstates,
        "num_clocks": dump.num_clocks,
        "num_voltages": dump.num_voltages,
        "raw_len": dump.raw_len,
        "pstates": dump.pstates.iter().map(|ps| json!({
            "pstate_id": ps.pstate_id,
            "enabled": ps.enabled,
            "clocks": ps.clocks.iter().map(|c| json!({
                "domain_id": c.domain_id,
                "fmt": c.fmt,
                "enabled": c.enabled,
                "delta_raw": c.delta_raw,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    }))
}

pub(super) fn exec_set_pstates_2_0_private_delta(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let delta = parse_i32_unit(&invocation.positionals[0], "delta", "delta")?;
    let pstate_id = option_one(invocation, "pstate")
        .map(|s| s.trim_start_matches('P').parse::<u32>())
        .transpose()
        .map_err(|e| CliError::new(format!("invalid --pstate: {e}")))?
        .unwrap_or(0);
    let domain_raw = option_one(invocation, "domain")
        .map(parse_private_domain_id)
        .transpose()
        .map_err(|e| CliError::new(format!("invalid --domain: {e}")))?
        .unwrap_or(0);
    let retained = run(
        target,
        SetNvapiPstates20PrivateDelta {
            pstate_id,
            domain_raw,
            delta,
            flags: option_one(invocation, "flags")
                .and_then(|s| {
                    s.strip_prefix("0x").map_or_else(
                        || s.parse::<u32>().ok(),
                        |h| u32::from_str_radix(h, 16).ok(),
                    )
                })
                .unwrap_or(0),
        },
    )?
    .output;
    Ok(json!({
        "applied": true,
        "pstate_id": pstate_id,
        "domain_raw": domain_raw,
        "delta_percent": retained,
    }))
}

pub(super) fn exec_set_public_tgp_percent(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let percent = parse_u32_unit(&invocation.positionals[0], "%", "percent")?;
    run(
        target,
        SetNvapiPowerLimits {
            limits: vec![Percentage(percent)],
        },
    )?;
    Ok(json!({"applied": true, "power_percent": percent}))
}

pub(super) fn exec_set_ppab_status(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let active = parse_bool(&invocation.positionals[0])?;
    run(target, SetNvapiDynamicBoost { active })?;
    Ok(json!({"applied": true, "dynamic_boost": active}))
}

pub(super) fn exec_set_ecc_configuration(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // NV-stored configuration write — NOT readback semantics: the
    // SET stores enable into non-volatile memory (default: takes
    // effect after the next reboot; --immediate requests the
    // Immediate mode, hardware-dependent). The readback block is a
    // separate GetECCConfigurationInfo call; null means the GET
    // failed after a successful SET.
    let enable = parse_bool(&invocation.positionals[0])?;
    let immediate = option_bool(invocation, "immediate", false)?;
    if immediate {
        // F27: precheck the GPU's ECC configurationOptions (exposed
        // via GpuInfo.ecc.info.configuration) before requesting
        // Immediate mode.
        if let Ok(report) = run(target, QueryGpuInfo)
            && let Ok(info) = serde_json::to_value(&report.output.ecc.info)
        {
            let option = info
                .get("configuration")
                .and_then(Value::as_str)
                .unwrap_or("Unknown");
            if option != "Immediate" {
                return Err(CliError::new(format!(
                    "--immediate is not supported by this GPU's ECC configuration options \
                             (configurationOptions = {option}; Immediate is the only mode that \
                             applies now) — omit --immediate for deferred/next-reboot \
                             configuration"
                )));
            }
        }
    }
    let out = run(
        target,
        SetNvapiEccConfiguration {
            enable,
            immediately: immediate,
        },
    )?
    .output;
    Ok(match out {
        Some(a) => json!({
            "applied": true,
            "enable": enable,
            "immediate": immediate,
            "readback": {
                "enabled": a.enabled,
                "enabled_by_default": a.enabled_by_default,
            },
            "readback_verified": true,
        }),
        None => {
            let reason = nvoc_core::last_status_error().unwrap_or_else(|| {
                "GetECCConfigurationInfo readback failed after a successful SET".to_string()
            });
            json!({
                "applied": true,
                "enable": enable,
                "immediate": immediate,
                "readback": null,
                "readback_verified": false,
                "readback_error": reason,
                "note": "SET returned OK but the persistent configuration readback failed; \
                         the stored state could not be confirmed (no Immediate-capability \
                         precheck is exposed through GpuInfo)",
            })
        }
    })
}

pub(super) fn exec_set_p_state_lock(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // Pin the active NVAPI P-State (mode-1 PstateSelect via 0x39442CFB).
    // <PSTATE> is a P-State number (P0, P3, ... or bare 0,3,...); also
    // settable via --pstate. To ALSO lock a frequency, use
    // set-locked-clocks-mhz; to clear, use reset-pstate-native.
    use nvoc_core::NvapiPStateNativeLock;
    let raw = option_one(invocation, "pstate")
        .map(str::to_string)
        .or_else(|| invocation.positionals.first().map(|s| s.to_string()))
        .ok_or_else(|| {
            CliError::new("set-pstate-native requires a P-State, e.g. `set-pstate-native P3`")
        })?;
    let pstate = raw
        .trim_start_matches('P')
        .trim_start_matches('p')
        .parse::<u8>()
        .map_err(|e| CliError::new(format!("invalid P-State '{raw}': {e}")))?;
    run(
        target,
        SetNvapiPStateNative {
            lock: NvapiPStateNativeLock::PstateOnly { pstate },
        },
    )?;
    Ok(json!({"applied": true, "pstate": format!("P{pstate}")}))
}

pub(super) fn exec_set_pstate_range_lock(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // CONFIRMED LIVE (2070 desktop / 610.47, band P5-P8): the
    // PstateSelect pair IS a range form — the same count=2
    // partial-write modality as set-pstate-lock's exact pin, with
    // DIFFERENT pstate numbers in ids 5/4. The driver echoes the two
    // values back faithfully (Upper=5, Lower=8 — no collapse) and
    // 0x9962C97C reports BOTH endpoints locked ("Locked: P5, P8").
    //   id5 PstateSelectUpper <- LOW pstate number (perf ceiling)
    //   id4 PstateSelectLower <- HIGH pstate number (perf floor)
    let parse_pstate = |raw: &str| -> Result<u8, CliError> {
        raw.trim_start_matches(['P', 'p'])
            .parse::<u8>()
            .map_err(|e| CliError::new(format!("invalid P-State {raw:?}: {e}")))
    };
    let low = parse_pstate(&invocation.positionals[0])?;
    let high = parse_pstate(&invocation.positionals[1])?;
    if low > high {
        return Err(CliError::new(format!(
            "pstate band inverted: {low} > {high} (LOW_PSTATE must be <= HIGH_PSTATE)"
        )));
    }
    use nvoc_core::{ClockLockEntry, ClockLockMode, PerfLimitId};
    let pins = [
        (PerfLimitId::PstateSelectUpper, low),
        (PerfLimitId::PstateSelectLower, high),
    ];
    run(
        target,
        SetVfpLockEntries {
            entries: pins
                .iter()
                .map(|&(limit, pstate)| ClockLockEntry {
                    limit,
                    mode: ClockLockMode::PstateSelect,
                    lock_value: None,
                    select_pstate: Some(pstate),
                    clock: ClockDomain::Graphics,
                })
                .collect(),
        },
    )?;
    // Self-readback: the typed table + the driver's own locked set.
    let settings = run(target, QueryGpuSettings)?.output;
    let locked_set = run(target, QueryNvapiPStateLockStatus)?.output;
    let readback: Vec<_> = [
        PerfLimitId::PstateSelectUpper,
        PerfLimitId::PstateSelectLower,
    ]
    .iter()
    .filter_map(|limit| settings.vfp_locks.get(limit))
    .map(|entry| {
        json!({
            "limit": entry.limit,
            "mode": entry.mode,
            "select_pstate": entry.select_pstate,
        })
    })
    .collect();
    Ok(json!({
        "applied": true,
        "band": format!("P{low}-P{high}"),
        "readback": readback,
        "locked_pstates": locked_set
            .map(|status| status.locked_pstates)
            .unwrap_or_default(),
    }))
}

pub(super) fn exec_reset_p_state_lock(target: &GpuTarget<'_>) -> CliResult<Value> {
    run(
        target,
        SetNvapiPStateNative {
            lock: nvoc_core::NvapiPStateNativeLock::Reset,
        },
    )?;
    Ok(json!({"applied": true}))
}

pub(super) fn exec_reset_power_limit(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let explicit_index = option_one(invocation, "policy-index")
        .map(|s| s.parse::<usize>())
        .transpose()
        .map_err(|e| CliError::new(format!("invalid --policy-index: {e}")))?;
    let range = run(target, QueryNvapiTgpWattRange)?.output;
    let (resolved, source) = match explicit_index {
        Some(idx) => (Some(idx), "explicit"),
        None => match range.as_ref() {
            Some(r) if r.policy_index_known => (Some(r.policy_index), r.policy_index_source),
            _ => (None, "unavailable"),
        },
    };
    let default_mw = run(
        target,
        ResetNvapiTgpWatt {
            policy_index: explicit_index,
        },
    )?
    .output;
    let mut out = json!({
        "applied": default_mw.is_some(),
        "policy_index": resolved,
        "policy_index_source": source,
        "default_watt": default_mw.map(|mw| mw as f64 / 1000.0),
    });
    if default_mw.is_none() {
        out["note"] = json!(
            "nothing was written: the selected policy row is missing, sentinel/unbounded, \
                     current-like, or the policy index is unknown — pass a valid --policy-index \
                     (see get-pwr-cur-info; prefer the non-sentinel row resolved by \
                     get-public-power-limit --nvapi)"
        );
    }
    Ok(out)
}

pub(super) fn exec_get_d_notifier(target: &GpuTarget<'_>) -> CliResult<Value> {
    let info = run(target, QueryNvapiDNotifier)?.output;
    Ok(match info {
        Some(d) => {
            let populated = dnotifier_table_populated(&d.levels);
            let levels = dnotifier_levels_json(&d.levels, d.active, populated);
            let mut out = json!({
                "supported": populated,
                "active": if populated {
                    json!(d.active.map(|a| format!("D{a}")))
                } else {
                    Value::Null
                },
                "levels": levels,
            });
            if !populated {
                out["reason"] = json!(
                    "D-Notifier power-cap table is unpopulated/zero on this GPU \
                             (mobile-only feature; D1 default/unlimited with all D2-D5 caps absent)"
                );
            }
            out
        }
        None => json!({"supported": false}),
    })
}

pub(super) fn exec_set_d_notifier(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let level: u8 = invocation.positionals[0]
        .parse()
        .map_err(|e| CliError::new(format!("invalid D-Notifier level: {e}")))?;
    run(target, SetNvapiDNotifier { level })?;
    Ok(json!({"applied": true, "dnotifier_level": format!("D{level}")}))
}

pub(super) fn exec_get_power_ceiling(target: &GpuTarget<'_>) -> CliResult<Value> {
    let info = run(target, QueryNvapiPowerCeiling)?.output;
    Ok(match info {
        Some(c) => {
            let mut out = json!({
                "policy_index": if c.policy_index_known {
                    json!(c.policy_index)
                } else {
                    Value::Null
                },
                "policy_index_known": c.policy_index_known,
                "policy_index_source": c.policy_index_source,
                "raw_row_offset": c.raw_row_offset,
                "default_watt": c.default_watt,
                "requested_watt": c.requested_watt,
                "dnotify_watt": c.dnotify_watt,
                "ceiling_watt": c.ceiling_watt,
                "unbounded": c.unbounded,
            });
            if c.policy_index_known
                && let Ok(Some(snap)) = run(target, QueryNvapiPowerChannels).map(|r| r.output)
                && let Some(row) = snap
                    .policies
                    .iter()
                    .find(|p| p.index as usize == c.policy_index)
            {
                out["policy_identity"] = json!(format!("({},{})", row.policy_id, row.subtype));
                out["row_is_unbounded_sentinel"] = json!(row.is_unbounded_sentinel());
                out["row_is_current_like"] = json!(row.is_current_like());
                out["row_max_is_sentinel"] = json!(power_raw_is_sentinel(row.max_raw));
                out["row_default_watt"] = if power_raw_is_sentinel(row.default_raw) {
                    Value::Null
                } else {
                    json!(row.default_raw as f64 / 1000.0)
                };
            }
            if c.unbounded {
                out["ceiling_note"] = if c.ceiling_watt.is_none() {
                    json!(
                        "driver reports no numeric power ceiling (unbounded/sentinel row); \
                                 ceiling_watt is null by design — do not render 5001 W"
                    )
                } else {
                    json!(
                        "policy row max is the unbounded sentinel (no enforced hardware \
                                 maximum); unbounded=true describes that sentinel row, while \
                                 ceiling_watt is the live effective min of requested_watt \
                                 (ClientTgpWattGetStatus) and dnotify_watt — its numeric value is \
                                 the requested TGP/default row value, not a 5001 W sentinel"
                    )
                };
            }
            out
        }
        None => json!({"supported": false}),
    })
}

pub(super) fn exec_get_core_voltage_control(target: &GpuTarget<'_>) -> CliResult<Value> {
    let out = run(target, QueryNvapiCoreVoltageControl)?.output;
    Ok(match out {
        Some(v) => json!({
            "value_raw": v,
            "note": "value_raw is the driver's core-voltage control/state word (e.g. 1), not a calibrated voltage reading",
        }),
        None => json!({"supported": false}),
    })
}

pub(super) fn exec_set_core_voltage_control(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let value = parse_u32(&invocation.positionals[0], "value")?;
    let out = run(target, SetNvapiCoreVoltageControl { value })?.output;
    Ok(match out {
        Some(()) => {
            let readback = run(target, QueryNvapiCoreVoltageControl)?.output;
            match readback {
                Some(v) if v == value => json!({
                    "applied": true,
                    "value": value,
                    "readback_value_raw": v,
                    "readback_verified": true,
                }),
                Some(v) => {
                    return Err(CliError::new(format!(
                        "set-core-voltage-control: driver accepted value {value} but readback returned {v} — not retained"
                    )));
                }
                None => json!({
                    "applied": true,
                    "value": value,
                    "readback_value_raw": Value::Null,
                    "readback_verified": false,
                    "readback_error": "GetCoreVoltageControl unavailable after SET",
                }),
            }
        }
        None => json!({"supported": false}),
    })
}

pub(super) fn exec_get_pmgr_arbiter(target: &GpuTarget<'_>) -> CliResult<Value> {
    let out = run(target, QueryNvapiPmgrVoltageArbiter)?.output;
    Ok(match out {
        PmgrArbiterProbe::Values(values) => json!({ "values": values }),
        PmgrArbiterProbe::Unsupported { status_code } => json!({
            "supported": false,
            "status_code": status_code,
            "status_name": nvapi_status_name(status_code),
        }),
    })
}

pub(super) fn exec_set_pmgr_arbiter(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let parts: Vec<&str> = invocation.positionals[0].split(',').collect();
    if parts.len() != 11 {
        return Err(CliError::new(
            "CSV must contain exactly 11 comma-separated dwords",
        ));
    }
    let mut values = [0u32; 11];
    for (i, part) in parts.iter().enumerate() {
        values[i] = part
            .trim()
            .parse()
            .map_err(|e| CliError::new(format!("invalid dword {i}: {e}")))?;
    }
    let out = run(target, SetNvapiPmgrVoltageArbiter { values })?.output;
    Ok(match out {
        Some(()) => json!({"applied": true}),
        None => json!({"supported": false}),
    })
}

pub(super) fn exec_get_rated_tdp(target: &GpuTarget<'_>) -> CliResult<Value> {
    let out = run(target, QueryNvapiRatedTdp)?.output;
    Ok(match out {
        Some((control_mode, caps, raw)) => json!({
            "control_mode": control_mode,
            "info_capabilities": caps,
            "status_raw": raw,
        }),
        None => json!({"supported": false}),
    })
}

pub(super) fn exec_get_rm_info(target: &GpuTarget<'_>) -> CliResult<Value> {
    if !nvoc_core::rm::platform_supported() {
        return Ok(json!({
            "supported": false,
            "reason": "/dev/nvidiactl RM info requires Linux",
        }));
    }
    let minor = nvoc_core::nvml::query_nvml_minor_number(target.nvml()?, target.id.0)?;
    let info = nvoc_core::rm::collect(minor)?;
    let mut out = json!({
        "device": format!("/dev/nvidia{minor}"),
        "ram_type": info.ram_type,
        "ram_vendor": info.ram_vendor,
        "bus_width": info.bus_width,
        "ram_size_kb": info.ram_size_kb,
        "l2_cache_size": info.l2_cache_size,
        "rop": {
            "unit_count": info.rop_unit_count,
            "operations_factor": info.rop_operations_factor,
            "operations_count": info.rop_operations_count,
        },
        "sm_count": info.sm_count,
        "num_tpc": info.num_tpc,
    });
    // Unified-memory SoCs and some discrete/server configurations leave the
    // FB RAM fields null while L2/GR counts remain valid — explain the nulls
    // without assuming one platform family.
    if let Some(note) = nvoc_core::rm::fb_ram_note(&info) {
        out["fb_ram_note"] = json!(note);
    }
    Ok(out)
}

pub(super) fn exec_set_private_permanent_pstate_lock_user(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let level = parse_usize(&invocation.positionals[0], "level")? as u32;
    let out = run(target, SetNvapiPerfLevelLock { level })?.output;
    Ok(json!({
        "applied": true,
        "level": out.applied,
        "note": "level is an index into this GPU's real P-State list (see get-pstate-native), not a fixed P8..P0 enum; no release value exists — reboot/driver reload clears the lock",
    }))
}

pub(super) fn exec_get_temp_sim(target: &GpuTarget<'_>) -> CliResult<Value> {
    let out = run(target, QueryNvapiThermalSim)?.output;
    Ok(match out {
        Some((enable, temp)) => json!({"enabled": enable, "temperature_c": temp}),
        None => json!({"supported": false}),
    })
}

pub(super) fn exec_set_temp_sim(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let temp = parse_i32_unit(&invocation.positionals[0], "temp-c", "celsius")?;
    let out = run(
        target,
        SetNvapiThermalSim {
            temperature_c: temp,
        },
    )?
    .output;
    Ok(match out {
        Some(()) => json!({"applied": true, "temperature_c": temp}),
        None => json!({"supported": false}),
    })
}

pub(super) fn exec_reset_temp_sim(target: &GpuTarget<'_>) -> CliResult<Value> {
    let out = run(target, DisableNvapiThermalSim)?.output;
    Ok(match out {
        Some(()) => json!({"applied": true, "disabled": true}),
        None => json!({"supported": false}),
    })
}

pub(super) fn exec_get_vfe_tables(target: &GpuTarget<'_>) -> CliResult<Value> {
    let t = run(target, QueryNvapiVfeTables)?.output;
    let meta = json!({
        "var_info": t.var_info.as_ref().map(|v| json!({
            "stamp": v.stamp,
            "entries_decoded": v.entries_decoded,
            "mask_bits": v.mask_bits.len(),
            "entries": v.entries.len(),
        })),
        "var_control": t.var_control.as_ref().map(|v| json!({
            "stamp": v.stamp,
            "count": v.count,
            "entries": v.entries.len(),
        })),
        "equ_info": t.equ_info.as_ref().map(|v| json!({
            "stamp": v.stamp,
            "entries_decoded": v.entries_decoded,
            "mask_bits": v.mask_bits.len(),
            "entries": v.entries.len(),
        })),
        "equ_control": t.equ_control.as_ref().map(|v| json!({
            "stamp": v.stamp,
            "mask_bits": v.mask_bits.len(),
            "entries": v.entries.len(),
        })),
    });
    let errors_failed: Vec<&'static str> = [
        ("var_info", t.var_info_error.is_some()),
        ("var_control", t.var_control_error.is_some()),
        ("equ_info", t.equ_info_error.is_some()),
        ("equ_control", t.equ_control_error.is_some()),
    ]
    .into_iter()
    .filter_map(|(name, failed)| failed.then_some(name))
    .collect();
    let partial = !errors_failed.is_empty() && errors_failed.len() < 4;
    Ok(json!({
        "var_info": t.var_info,
        "var_control": t.var_control,
        "equ_info": t.equ_info,
        "equ_control": t.equ_control,
        "var_info_error": t.var_info_error,
        "var_control_error": t.var_control_error,
        "equ_info_error": t.equ_info_error,
        "equ_control_error": t.equ_control_error,
        "meta": meta,
        "failed_tables": errors_failed,
        "partial": partial,
        "note": "each table is queried independently (VFE partial snapshot); failed/absent tables are null with a per-table *_error string, while successful tables are preserved; meta carries stamp/entries_decoded/counts; writable via set-vfe-var --experimental <index> <dword 1..21> <value>",
    }))
}

pub(super) fn exec_set_vfe_var_entry(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let index = parse_usize(&invocation.positionals[0], "vfe var index")?;
    let dword = parse_usize(&invocation.positionals[1], "vfe var dword")?;
    if dword == 0 || dword > 21 {
        return Err(CliError::new(format!(
            "VFE variable dword {dword} out of range: payload occupies dwords 1..=21 (dword 0 is the record type tag and is not writable)"
        )));
    }
    let raw = invocation.positionals[2].trim();
    let value = if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16)
    } else {
        raw.parse::<u32>()
    }
    .map_err(|e| CliError::Message(format!("invalid vfe value {raw:?}: {e}")))?;
    let w = run(
        target,
        SetNvapiVfeVarEntry {
            index,
            dword,
            value,
            experimental: option_bool(invocation, "experimental", false)?,
        },
    )?
    .output;
    Ok(json!({
        "applied": true,
        "experimental": true,
        "index": w.index,
        "dword": w.dword,
        "old_value": w.old_value,
        "new_value": w.new_value,
        "old_value_hex": format!("0x{:08X}", w.old_value),
        "new_value_hex": format!("0x{:08X}", w.new_value),
        "verification": "converge-readback verified by the library (boost-0%/identity gate enforced; GB10 fails closed)",
    }))
}

pub(super) fn exec_get_volt_rail_info(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let verbose = option_bool(invocation, "verbose", false)?;
    let rails = run(target, QueryNvapiVoltRails)?.output;
    // Best-effort enrichment: the melonVolt voltage-domain enumerator
    // (0xA38ACF9D) reports each domain's min/step/max/default µV
    // window. A refusal here only omits the section — never fails the
    // command (the VoltRails read above is the primary surface).
    let vrm_devices = run(target, QueryNvapiVoltDevices)
        .ok()
        .and_then(|r| r.output);
    let vrm_devices_json: Option<Vec<Value>> = vrm_devices.as_ref().map(|devices| {
        devices
            .iter()
            .map(|d| {
                let min_mv = d.min_uV as f64 / 1000.0;
                let max_mv = d.max_uV as f64 / 1000.0;
                let default_mv = d.default_uV as f64 / 1000.0;
                let step_mv = d.step_uV as f64 / 1000.0;
                let monitor = d.device_type == 3;
                let mut flags: Vec<&'static str> = Vec::new();
                if monitor {
                    flags.push("monitor");
                }
                if d.device_type != 1 && !monitor {
                    flags.push("unknown device_type");
                }
                let row_kind = if monitor {
                    "monitor"
                } else if d.device_type == 1 {
                    "voltage_rail"
                } else {
                    "unknown"
                };
                json!({
                    // present-mask slot index (never the list position)
                    "device": d.index,
                    "device_slot": d.index,
                    "id": format!("0x{:08x}", d.id),
                    "device_type": d.device_type,
                    "device_type_name": match d.device_type {
                        1 => "voltage_rail",
                        3 => "monitor",
                        _ => "unknown",
                    },
                    "domain": d.domain,
                    "monitor": monitor,
                    // driver-private opaque domain/rail reference
                    // (dword 23; NOT a VoltRails rail bit)
                    "domain_ref": d.domain_ref,
                    "type_code": d.type_code,
                    "row_kind": row_kind,
                    "flags": flags,
                    // exact µV + consistent float mV (no integer truncation)
                    "min_uV": d.min_uV,
                    "max_uV": d.max_uV,
                    "default_uV": d.default_uV,
                    "step_uV": d.step_uV,
                    "min_mV": min_mv,
                    "max_mV": max_mv,
                    "range_mV": [min_mv, max_mv],
                    "default_mV": default_mv,
                    "step_mV": step_mv,
                })
            })
            .collect()
    });
    Ok(match rails {
        Some(r) => {
            json!({
                "vrm_devices": vrm_devices_json,
                "rail_mask": format!("0x{:08X}", r.rail_mask),
                "p0_rails": volt_rails_p0_rails_json(&r),
                // Decoded descriptor fields for cross-GPU comparison
                // (rm_type = RM type tag; rail_class = rail class that
                // the V1 status back-converter copies into its entry
                // type field). The full 48-dword raw array — for
                // debugging the still-undecoded fields — only with
                // --verbose.
                "descriptor_type_note": "descriptor.rail_descriptors[].rm_type/control[].rm_type are RM type tags; rail_descriptors[].rail_class/status[].status_class are rail classes (V1 status back-copies the class into its type field)",
                "rail_descriptors": r.rail_descriptors.iter().map(|d| {
                    let mut entry = json!({
                        "rail_bit": d.rail_bit,
                        "type": d.entry_type(),
                        "rm_type": d.entry_type(),
                        "class": d.class(),
                        "rail_class": d.class(),
                        "uv_a": d.uv_a(),
                        "uv_b": d.uv_b(),
                    });
                    if verbose {
                        entry["raw"] = json!(d.raw_u32);
                    }
                    entry
                }).collect::<Vec<_>>(),
                "control": r.control.iter().map(|e| json!({
                    "rail_bit": e.rail_bit,
                    "type": e.entry_type,
                    "rm_type": e.entry_type,
                    "values_uV": e.values,
                })).collect::<Vec<_>>(),
                "status": r.status.iter().map(|e| {
                    let mut entry = json!({
                        "rail_bit": e.rail_bit,
                        "type": e.entry_type,
                        "status_class": e.entry_type,
                        "values_uV": e.values,
                    });
                    // V2 nine-slot extras (payload dwords 6..8) — the
                    // V1 status back-copies them; semantics open.
                    if let Some(extra) = e.extra_values {
                        entry["extra_values_uV"] = json!(extra);
                    }
                    entry
                }).collect::<Vec<_>>(),
            })
        }
        None => json!({"supported": false}),
    })
}

pub(super) fn exec_get_pwr_cur_info(target: &GpuTarget<'_>) -> CliResult<Value> {
    let Some(snap) = run(target, QueryNvapiPowerChannels)?.output else {
        return Ok(json!({"supported": false}));
    };
    // Row semantics come from nvapi-rs PowerChannelPolicy helpers:
    // is_current_like() (mA/A unit for OCP/GB10 (25,*) rows),
    // is_unbounded_sentinel() (5001000 sentinel rows are NOT 5001 W
    // limits), and accepts_write_raw(). The policy index is the unique
    // key: duplicate (policy_id, subtype) identities carry different
    // ranges (GB10 (19,8)@5 sentinel vs @11 140 W), so OCP/NVVDD
    // matches compare by index and the TGP-range row takes precedence
    // for the resolved target flag only.
    let tgp_range = run(target, QueryNvapiTgpWattRange)
        .ok()
        .and_then(|report| report.output);
    let resolved_tgp_index = tgp_range
        .as_ref()
        .filter(|r| r.policy_index_known)
        .map(|r| r.policy_index as u32);
    let control_values = snap.control.as_ref().map(|(values, _)| values.clone());
    let nvvdd_index = snap.nvvdd_ocp.as_ref().map(|o| o.index);
    let msvdd_index = snap.msvdd_ocp.as_ref().map(|o| o.index);
    Ok(json!({
        "policies": snap.policies.iter().enumerate().map(|(i, c)| {
            let current_raw = control_values.as_ref().and_then(|v| v.get(i)).copied();
            power_channel_policy_row(
                c.index,
                c.policy_id,
                c.subtype,
                c.min_raw,
                c.default_raw,
                c.max_raw,
                current_raw,
                c.is_current_like(),
                c.is_zeroed(),
                c.is_unbounded_sentinel(),
                c.is_board_power(),
                c.is_ocp_current(),
                c.accepts_write_raw(1000),
                nvvdd_index == Some(c.index),
                msvdd_index == Some(c.index),
                resolved_tgp_index == Some(c.index),
            )
        }).collect::<Vec<_>>(),
        "nvvdd_ocp": snap.nvvdd_ocp.map(|c| power_ocp_summary_row(
            c.index,
            c.policy_id,
            c.subtype,
            c.default_raw,
            c.max_raw,
            c.is_current_like(),
            c.is_zeroed(),
            c.is_unbounded_sentinel(),
            c.accepts_write_raw(1000),
        )),
        "msvdd_ocp": snap.msvdd_ocp.map(|c| power_ocp_summary_row(
            c.index,
            c.policy_id,
            c.subtype,
            c.default_raw,
            c.max_raw,
            c.is_current_like(),
            c.is_zeroed(),
            c.is_unbounded_sentinel(),
            c.accepts_write_raw(1000),
        )),
        "resolved_tgp_row": resolved_tgp_index,
        "tgp_range": tgp_range.as_ref().map(tgp_range_json),
        "control": snap.control.map(|(values, compact)| json!({
            "values": values,
            "values_order": "positional: values[i] pairs with policies[i] (not keyed by policy index)",
            "compact_geometry": compact,
        })),
    }))
}

pub(super) fn exec_get_power_command(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let channel = parse_power_command_channel(invocation)?;
    let command =
        parse_power_command_selector(option_one(invocation, "command").unwrap_or("request"))?;
    let value = run(target, QueryNvapiPowerCommand { channel, command })?.output;
    Ok(power_command_json(channel, command, value, false))
}

/// Unit/kind label for one power-control control row. Real writable rows keep
/// the known mW/mA units. Any mirror row matched to a policy whose value is the
/// unbounded sentinel (5001000) is not a real limit and has no trustworthy
/// physical unit, so emit raw/raw regardless of whether the policy is
/// current-like; this matches the display path, which treats every matched
/// unbounded sentinel as "raw (not a real limit)".
fn power_control_row_unit(
    writable: bool,
    identity: u32,
    matched_present: bool,
    matched_current_like: bool,
    matched_unbounded_sentinel: bool,
) -> (&'static str, &'static str) {
    if writable {
        match identity {
            0 => ("mW", "power"),
            23 => ("mA", "current"),
            _ => ("raw", "raw"),
        }
    } else if matched_present {
        if matched_unbounded_sentinel {
            ("raw", "raw")
        } else if matched_current_like {
            ("mA", "current")
        } else {
            ("mW", "power")
        }
    } else if identity == 25 {
        // GB10 policyId-25 family are min==1 current rails.
        ("mA", "current")
    } else {
        ("n/a", "unknown")
    }
}

fn power_control_class_note(class: u8, lane_writable: bool) -> &'static str {
    if !lane_writable && class == 1 {
        "class 1 = mVolt INFO-probe first hit (Turing/pre-Blackwell descriptors); on this GPU it yielded policy-id mirror rows only — mirror-only output. The identity 0xFFFFFFFF/request-0 phantom channel 255 was filtered; class 2 exposes the same real rows without it."
    } else if !lane_writable {
        "class 2 = mVolt INFO-probe/class-2 descriptors (32-channel descriptor set observed on Blackwell and Hopper/580); no identity {0,23} SET-sanctioned row is present on this GPU — all rows are driver mirror rows"
    } else {
        "mVolt INFO-probe descriptor classes: 1 = Turing/pre-Blackwell descriptors, 2 = 32-channel class-2 descriptor set observed on Blackwell and Hopper/580; identity {0,23} rows are SET-sanctioned when writable"
    }
}

pub(super) fn exec_get_power_control(target: &GpuTarget<'_>) -> CliResult<Value> {
    let Some(snap) = run(target, QueryPowerControl)?.output else {
        return Ok(json!({"supported": false}));
    };
    // Filter seed/echo artifacts from the class1 256-channel scan:
    // on GB10 class1 returns a phantom channel 255 with identity
    // 0xFFFFFFFF and request 0 (class2 returns the same real rows
    // without it). Never present it as a row.
    let mut phantom_channels = Vec::new();
    let rows: Vec<&nvoc_core::operation::PowerControlEntry> = snap
        .rows
        .iter()
        .filter(|r| {
            if r.identity == u32::MAX {
                phantom_channels.push(r.channel);
                false
            } else {
                true
            }
        })
        .collect();
    let lane_writable = rows.iter().any(|r| r.writable);
    // Cross-reference the PowerChannels policy table (best effort) so
    // mirror rows get truthful units/roles. On GB10 the control
    // identity column carries the policyId (21/18/19/25), not a SET
    // role tag; matching by (policyId, live request) resolves the
    // full (policy_id, subtype) and the current/unbounded classes.
    let policies_snapshot = run(target, QueryNvapiPowerChannels)
        .ok()
        .and_then(|r| r.output);
    let policies = policies_snapshot.as_ref().map(|s| s.policies.as_slice());
    let control_values = policies_snapshot
        .as_ref()
        .and_then(|s| s.control.as_ref().map(|(v, _)| v.as_slice()));
    let rows_json: Vec<Value> = rows
                .iter()
                .map(|r| {
                    let matched = policies.and_then(|ps| {
                        // control_values is positional in the info-table
                        // policy list (values[i] pairs with policies[i]), not
                        // keyed by policy index, so match via enumerate. When
                        // two rows share (policyId, request) (GB10 (19,8)@11
                        // and (19,9)@12 both read 5000000), prefer the candidate
                        // whose policy index equals the control channel first.
                        let candidates: Vec<_> = ps
                            .iter()
                            .enumerate()
                            .filter(|(_, p)| p.policy_id == r.identity)
                            .collect();
                        candidates
                            .iter()
                            .copied()
                            .find(|(pos, p)| {
                                p.index as usize == r.channel
                                    && (control_values
                                        .and_then(|v| v.get(*pos))
                                        .copied()
                                        == Some(r.request)
                                        || p.default_raw == r.request
                                        || p.max_raw == r.request
                                        || p.min_raw == r.request)
                            })
                            .map(|(_, p)| p)
                            .or_else(|| {
                                candidates
                                    .iter()
                                    .copied()
                                    .find(|(pos, _)| {
                                        control_values
                                            .and_then(|v| v.get(*pos))
                                            .copied()
                                            == Some(r.request)
                                    })
                                    .map(|(_, p)| p)
                            })
                            .or_else(|| {
                                candidates
                                    .iter()
                                    .copied()
                                    .find(|(_, p)| {
                                        p.default_raw == r.request
                                            || p.max_raw == r.request
                                            || p.min_raw == r.request
                                    })
                                    .map(|(_, p)| p)
                            })
                    });
                    let matched_is_current = matched.is_some_and(|p| p.is_current_like());
                    let matched_unbounded = matched.is_some_and(|p| p.is_unbounded_sentinel());
                    let (unit, unit_kind) = power_control_row_unit(
                        r.writable,
                        r.identity,
                        matched.is_some(),
                        matched_is_current,
                        matched_unbounded,
                    );
                    let identity_role = match r.identity {
                        0 => "board-power request (SET target)",
                        23 => "nvvdd-ocp request (SET target)",
                        _ => "policyId mirror row (SET refuses)",
                    };
                    let live_sentinel = power_live_raw_is_sentinel(r.request);
                    let display = if r.writable {
                        match r.identity {
                            0 => format!(
                                "{} mW ({} W board-power request; SET target)",
                                r.request,
                                r.request as f64 / 1000.0
                            ),
                            23 => format!(
                                "{} mA ({} A nvvdd-ocp request; SET target)",
                                r.request,
                                r.request as f64 / 1000.0
                            ),
                            _ => format!("{} raw (SET target)", r.request),
                        }
                    } else if matched_unbounded {
                        format!(
                            "unbounded sentinel {} raw (not a real limit; mirror row SET refuses)",
                            r.request
                        )
                    } else if let Some(p) = matched {
                        if p.is_current_like() {
                            format!(
                                "{} mA ({} A current rail ({},{}) mirror; SET refuses)",
                                r.request,
                                r.request as f64 / 1000.0,
                                p.policy_id,
                                p.subtype
                            )
                        } else if live_sentinel {
                            format!(
                                "live/power sentinel {} raw (({},{}) mirror; SET refuses)",
                                r.request, p.policy_id, p.subtype
                            )
                        } else {
                            format!(
                                "{} mW ({} W power row ({},{}) mirror; SET refuses)",
                                r.request,
                                r.request as f64 / 1000.0,
                                p.policy_id,
                                p.subtype
                            )
                        }
                    } else if live_sentinel {
                        format!(
                            "{} raw (sentinel; mirror row, SET refuses)",
                            r.request
                        )
                    } else if unit == "n/a" {
                        format!("{} raw (mirror row, SET refuses)", r.request)
                    } else {
                        format!(
                            "{} {} ({} {:.3}; mirror row, SET refuses)",
                            r.request,
                            unit,
                            unit_kind,
                            r.request as f64 / 1000.0
                        )
                    };
                    let mut entry = json!({
                        "channel": r.channel,
                        "identity": r.identity,
                        "identity_role": identity_role,
                        "identity_is_policy_id": !r.writable,
                        "writable": r.writable,
                        "unit": unit,
                        "unit_kind": unit_kind,
                        "request_raw": r.request,
                        "request_is_live_sentinel": live_sentinel,
                        "matched_policy_identity": matched.map(|p| format!("({},{})", p.policy_id, p.subtype)),
                        "matched_policy_current_like": matched_is_current,
                        "matched_policy_unbounded_sentinel": matched_unbounded,
                        "display": display,
                    });
                    if let Some(p) = matched {
                        entry["matched_policy_index"] = json!(p.index);
                    }
                    entry
                })
                .collect();
    let class_note = power_control_class_note(snap.class, lane_writable);
    let hint = if lane_writable {
        "identity {0,23} writable rows are the SET-sanctioned targets (set-power-control); other rows are driver mirrors".to_string()
    } else {
        format!(
            "no identity {{0,23}} SET-sanctioned row is present on this GPU/class — every \
                     emitted row is a driver mirror and set-power-control will refuse; the \
                     compact PowerChannels lane (set-pwr-cur-limit) is the writable surface. \
                     class={} mirror-only.",
            snap.class
        )
    };
    Ok(json!({
        "class": snap.class,
        "class_note": class_note,
        "mirror_only": !lane_writable,
        "lane_writable": lane_writable,
        "rows_total": snap.rows.len(),
        "rows_emitted": rows_json.len(),
        "filtered_phantom_channels": phantom_channels,
        "rows": rows_json,
        "hint": hint,
    }))
}

pub(super) fn exec_set_power_control(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let channel: usize = invocation.positionals[0]
        .parse()
        .map_err(|_| CliError::new("CHANNEL must be a channel index from get-power-control"))?;
    let raw: u32 = invocation.positionals[1]
                .parse()
                .map_err(|_| CliError::new("VALUE must be a raw driver-unit integer (mW on identity-0 rows, mA on identity-23 rows; no implicit multiplication)"))?;
    let out = run(target, SetPowerControlRow { channel, raw })?.output;
    Ok(json!({
        "applied": true,
        "lane": "control-v3",
        "class": out.class,
        "channel": out.channel,
        "identity": out.identity,
        "request_raw": raw,
        "previous_raw": out.previous,
        "display": if out.identity == 0 {
            format!("{} W board-power (was {} W)", raw as f64 / 1000.0, out.previous as f64 / 1000.0)
        } else {
            format!("{} A nvvdd-ocp (was {} A)", raw as f64 / 1000.0, out.previous as f64 / 1000.0)
        },
        "restore_hint": format!("set-power-control {channel} {}", out.previous),
    }))
}

pub(super) fn exec_set_thermal_input(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let celsius = parse_i32_unit(&invocation.positionals[0], "c", "celsius")?;
    if celsius == 0 {
        return Err(CliError::new(
            "celsius 0 is ambiguous in the sim lane (applied + Q8 0) — use reset-thermal-channel-override to restore the real sensor, or a nonzero value",
        ));
    }
    if !(-40..=150).contains(&celsius) {
        return Err(CliError::new(format!(
            "celsius {celsius} outside the driver-reported sim range (-40..150)"
        )));
    }
    let channel = match option_one(invocation, "channel") {
        Some(raw) => parse_thermal_input_channel(raw)?,
        None => 1,
    };
    run(
        target,
        SetNvapiThermalInput {
            channel,
            celsius: celsius as f32,
        },
    )?;
    // Retain check (T6d discipline): re-read the SET view and report
    // whether the driver kept the requested arm + value.
    let retain = run(target, QueryNvapiThermalInputs)
        .ok()
        .and_then(|r| r.output)
        .and_then(|s| s.channels.into_iter().find(|c| c.channel == channel));
    Ok(json!({
        "applied": true,
        "channel": channel,
        "sim_c": celsius,
        "retained_applied": retain.as_ref().map(|c| c.applied),
        "retained_sim_c": retain.as_ref().map(|c| c.sim_c),
        "restore": "reset-thermal-channel-override [--channel N]",
        "note": "temperature-sim input armed (mVolt Thermal inputs lane, 0x8df19fa2); sim temps alter DVFS/boost behavior",
    }))
}

pub(super) fn exec_reset_thermal_inputs(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let mask = match option_one(invocation, "channel") {
        Some(raw) => 1u32 << parse_thermal_input_channel(raw)?,
        None => 0x3F,
    };
    run(target, ResetNvapiThermalInputs { channel_mask: mask })?;
    Ok(json!({
        "applied": true,
        "restored_mask": format!("0x{mask:X}"),
        "note": "sim inputs cleared (applied=0, value=0) — real sensor readings resume",
    }))
}

/// Thermal channel range plausibility gate (same thresholds as the nvapi-rs
/// SensorDesc range gate). Raw min/max are Q8 Celsius; accept only
/// min >= -50 C (-12800), max <= 200 C (51200), and max > min. Implausible
/// payloads (e.g. the H200 ch6 [-256,255] sentinel) must not be emitted as a
/// real range_c.
const THERMAL_RANGE_MIN_Q8: i32 = -50 * 256;
const THERMAL_RANGE_MAX_Q8: i32 = 200 * 256;

fn thermal_range_plausible_q8(min_q8: i32, max_q8: i32) -> bool {
    min_q8 >= THERMAL_RANGE_MIN_Q8 && max_q8 <= THERMAL_RANGE_MAX_Q8 && max_q8 > min_q8
}

/// Annotate a thermal-channel JSON object with the raw Q8 range and its
/// plausibility verdict. Zero/zero ranges stay absent. Plausible ranges also
/// emit `range_c`; rejected payloads keep `range_raw_q8` + `range_plausible`
/// and add `range_note` while omitting `range_c`, so a sentinel range is never
/// presented as a real temperature range.
fn attach_thermal_range_fields(entry: &mut Value, min_q8: i32, max_q8: i32) {
    if min_q8 == 0 && max_q8 == 0 {
        return;
    }
    let plausible = thermal_range_plausible_q8(min_q8, max_q8);
    entry["range_raw_q8"] = json!([min_q8, max_q8]);
    entry["range_plausible"] = json!(plausible);
    if plausible {
        entry["range_c"] = json!([min_q8 / 256, max_q8 / 256]);
    } else {
        entry["range_note"] = json!(
            "raw Q8 range rejected by plausibility gate (need -50..200 C bounds \
             and max > min); range_c omitted"
        );
    }
}

pub(super) fn exec_get_thermal_channels(target: &GpuTarget<'_>) -> CliResult<Value> {
    let Some(snap) = run(target, QueryNvapiThermalChannels)?.output else {
        return Ok(json!({"supported": false}));
    };
    let type_names = [
        "GPU_AVG",
        "GPU_MAX(hotspot)",
        "BOARD",
        "MEMORY(vram)",
        "PWR_SUPPLY",
    ];
    // (dev, 0) → channel index, for the same_sensor_as backref on the
    // (dev, 1) half (the reading that already carries offset_hw).
    let raw_sibling = |want_dev: u8| -> Option<usize> {
        snap.info.channels.iter().position(|c| {
            c.as_ref()
                .is_some_and(|c| c.therm_dev_idx == want_dev && c.therm_dev_prov_idx == 0)
        })
    };
    let mut out = json!({
        "channel_mask": format!("0x{:08X}", snap.info.channel_mask),
        "primary": snap.info.primary.iter().enumerate().map(|(ty, slot)| json!({
            "type": type_names.get(ty).copied().unwrap_or("UNKNOWN"),
            "channel": slot,
            "temp_c": slot.and_then(|i| snap.status.as_ref().and_then(|s| s.get(i as usize))),
        })).collect::<Vec<_>>(),
        "channels": snap.info.channels.iter().enumerate().filter_map(|(i, c)| c.as_ref().map(|c| {
            let sibling = (c.therm_dev_prov_idx == 1)
                .then(|| raw_sibling(c.therm_dev_idx))
                .flatten();
            let mut entry = json!({
                "channel": i,
                "ch_type": c.ch_type,
                "ch_class": c.ch_class,
                "therm_dev": [c.therm_dev_idx, c.therm_dev_prov_idx],
                "same_sensor_as": sibling,
                "offset_sw": c.offset_sw,
                "offset_hw": c.offset_hw,
                "scaling": c.scaling,
                "temp_c": snap.status.as_ref().and_then(|s| s.get(i)),
            });
            attach_thermal_range_fields(&mut entry, c.min_temp, c.max_temp);
            entry
        })).collect::<Vec<_>>(),
        "status_supported": snap.status.is_some(),
        // RegisterOp raw reads (LACT parity): per-chip GDDR6x/7
        // sensors + the Blackwell+ hotspot register fallback. On
        // Blackwell prefer blackwell_hotspot_register_c over the
        // channel map's hotspot slot (LACT does the same).
        "register_views": match run(target, QueryNvapiRegisterThermals) {
            Ok(report) => {
                let views = report.output;
                json!({
                    "ram_type": views.ram_type,
                    "vram_chips": views.vram_chips.iter().map(|(label, temp)| json!({
                        "label": label,
                        "temp_c": temp,
                    })).collect::<Vec<_>>(),
                    "vram_chip_error": views.vram_chip_error,
                    "blackwell_hotspot_register_c": views.blackwell_hotspot_c,
                    "blackwell_hotspot_error": views.blackwell_hotspot_error,
                })
            }
            Err(e) => json!({"supported": false, "error": e.to_string()}),
        },
    });
    // Temperature-sim input state (the CONTROL half of the same
    // ThermChannel family, 0xa933ce98 v3 — the mVolt+ "Thermal
    // inputs" surface). Absent/"supported":false where the CONTROL
    // view refuses (pre-621 / privilege-gated SET faces still GET).
    out["inputs"] = match run(target, QueryNvapiThermalInputs) {
        Ok(report) => report
            .output
            .map(|state| thermal_inputs_json(&state, Some(&snap)))
            .unwrap_or_else(|| {
                json!({
                    "supported": false,
                    "hint": "ThermChannel CONTROL (0xa933ce98 v3) refused on this driver",
                })
            }),
        Err(e) => json!({"supported": false, "error": e.to_string()}),
    };
    Ok(out)
}

pub(super) fn exec_set_pwr_cur_limit(
    adapter: BackendAdapter,
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let target_name = invocation.positionals[0].to_ascii_lowercase();
    let raw_value = &invocation.positionals[1];
    // Feeds the pre-Ampere poison-write gate (default = refuse).
    let force = invocation.options.contains_key("force");

    // tgp/board: the board-power / TGP policy row. This is the retired
    // `set-power-limit` surface — it keeps the NVML backend (nvidia-smi
    // -pl) and `--policy-index`. Both names are the same row (xocd audit
    // §18.1: same GET/SET table); `board` is the get-pwr-cur-info
    // vocabulary, `tgp` the watts-form one.
    if matches!(target_name.as_str(), "tgp" | "board") {
        let watts = parse_u32_unit(raw_value, "w", "watt")?;
        if watts == 0 || watts == u32::MAX {
            return Err(CliError::new(
                "set-pwr-cur-limit: 0 W and the u32::MAX sentinel are not valid TGP writes; use reset-power-limit to restore the rated default",
            ));
        }
        return match adapter {
            BackendAdapter::Nvml => {
                if option_one(invocation, "policy-index").is_some() {
                    return Err(CliError::new(
                        "--policy-index selects a compact NVAPI power-policy row and is not valid with --nvml (nvidia-smi -pl targets the board limit directly)",
                    ));
                }
                run(target, SetNvmlPowerLimit { watts })?;
                Ok(json!({
                    "applied": true,
                    "backend": "nvml",
                    "target": target_name,
                    "power_watt": watts,
                }))
            }
            BackendAdapter::Nvapi => {
                let explicit_policy_index = option_one(invocation, "policy-index")
                    .map(|s| s.parse::<usize>())
                    .transpose()
                    .map_err(|e| CliError::new(format!("invalid --policy-index: {e}")))?;
                // ── V3-first 级联（2026-11-16 用户裁定终态）：CONTROL
                // 大包车道（identity-0 板载功耗 request，mW）优先——
                // 2070 实证 175000 → 功耗墙 175W；失败回落 compact
                // 车道（30 系+ 老驱动回退语义）。pre-Ampere 上 compact
                // 被毒写门拒（nvlddmkm 14/153），V3 是唯一活车道，
                // 不再需要 --force 即可写。
                // F40: an explicit --policy-index selects a compact
                // policy row; never let the V3 lane silently ignore it.
                let v3_note: Option<String>;
                if explicit_policy_index.is_some() {
                    v3_note = Some(format!(
                        "control-v3 skipped: explicit --policy-index {} selects the compact policy row",
                        explicit_policy_index.unwrap_or_default()
                    ));
                } else if watts <= u32::MAX / 1000 {
                    match run(target, QueryPowerControl)?.output {
                        Some(snap) => {
                            match snap.rows.iter().find(|r| r.identity == 0 && r.writable) {
                                Some(row) => {
                                    match run(
                                        target,
                                        SetPowerControlRow {
                                            channel: row.channel,
                                            raw: watts * 1000,
                                        },
                                    ) {
                                        Ok(out) => {
                                            let o = out.output;
                                            return Ok(json!({
                                                "applied": true,
                                                "backend": "nvapi",
                                                "lane": "control-v3",
                                                "target": target_name,
                                                "class": o.class,
                                                "channel": o.channel,
                                                "identity": o.identity,
                                                "tgp_watt": watts,
                                                "tgp_mw": watts * 1000,
                                                "previous_mw": o.previous,
                                                "v3_lane_note": "CONTROL identity-0 request write: raw mW, no driver-window clamp (retention-polled; rollback on mismatch)",
                                                "restore_hint": format!("set-power-control {} {}", o.channel, o.previous),
                                            }));
                                        }
                                        Err(e) => {
                                            v3_note = Some(format!("control-v3 write failed: {e}"))
                                        }
                                    }
                                }
                                None => {
                                    v3_note = Some(
                                        "control-v3: no writable identity-0 row on this card"
                                            .to_string(),
                                    )
                                }
                            }
                        }
                        None => {
                            v3_note =
                                Some("control-v3: lane unavailable on this GPU/driver".to_string())
                        }
                    }
                } else {
                    v3_note = Some("control-v3: watts×1000 overflows u32 mW".to_string());
                }
                let range = if explicit_policy_index.is_none() {
                    run(target, QueryNvapiTgpWattRange)
                        .ok()
                        .and_then(|r| r.output)
                } else {
                    None
                };
                let (resolved_index, resolved_source) = match explicit_policy_index {
                    Some(idx) => (Some(idx), "explicit"),
                    None => match range.as_ref() {
                        Some(r) if r.policy_index_known => {
                            (Some(r.policy_index), r.policy_index_source)
                        }
                        _ => (None, "unavailable"),
                    },
                };
                // Pre-flight the resolved row against the nvapi-rs
                // policy helpers so sentinel/current-like rows get a
                // truthful CLI refusal instead of a generic arg error.
                let mut row_identity: Option<String> = None;
                let mut row_default_watt: Option<f64> = None;
                let mut row_unbounded_sentinel = false;
                if let Some(idx) = resolved_index
                    && let Ok(Some(snapshot)) =
                        run(target, QueryNvapiPowerChannels).map(|r| r.output)
                    && let Some(row) = snapshot.policies.iter().find(|p| p.index as usize == idx)
                {
                    row_identity = Some(format!("({},{})", row.policy_id, row.subtype));
                    if !power_raw_is_sentinel(row.default_raw) {
                        row_default_watt = Some(row.default_raw as f64 / 1000.0);
                    }
                    row_unbounded_sentinel = row.is_unbounded_sentinel();
                    if row.is_zeroed() || row.is_unbounded_sentinel() || row.is_current_like() {
                        let why = if row.is_zeroed() {
                            "a zeroed/uninstantiated row (min/default/max all 0)"
                        } else if row.is_current_like() {
                            "a current-like channel"
                        } else {
                            "the unbounded sentinel row"
                        };
                        return Err(CliError::new(format!(
                            "set-pwr-cur-limit: policy index {idx} identity ({},{}) is {why} \
                                     — not a real TGP/board-power target; pick a plausible \
                                     non-sentinel power row from get-pwr-cur-info (or omit \
                                     --policy-index to use the resolved TGP range row)",
                            row.policy_id, row.subtype,
                        )));
                    }
                }
                let mw = run(
                    target,
                    SetNvapiTgpWatt {
                        watts,
                        policy_index: explicit_policy_index,
                        force,
                    },
                )?
                .output;
                let mut out = json!({
                    "applied": true,
                    "backend": "nvapi",
                    "lane": "compact-v1",
                    "target": target_name,
                    "tgp_watt": watts,
                    "tgp_mw": mw,
                    // never the library's usize::MAX unknown sentinel
                    "policy_index": resolved_index,
                    "policy_index_source": resolved_source,
                    "row_is_unbounded_sentinel": row_unbounded_sentinel,
                });
                if let Some(identity) = row_identity {
                    out["policy_identity"] = json!(identity);
                }
                if let Some(def) = row_default_watt {
                    out["row_default_watt"] = json!(def);
                }
                if let Some(note) = v3_note {
                    out["v3_fallback"] = json!(note);
                }
                Ok(out)
            }
        };
    }

    // nvvdd/msvdd/INDEX: PowerChannels rows, NVAPI-table only — the
    // OCP current channels have no NVML equivalent.
    if adapter == BackendAdapter::Nvml {
        return Err(CliError::new(format!(
            "--nvml applies to the tgp/board target only; '{target_name}' is a PowerChannels (NVAPI) channel"
        )));
    }
    let value_raw = parse_power_channel_value(raw_value)?;
    // Value validation happens after resolving the row: current-like
    // rows follow the OCP hard envelope (1000..=5001000 mA) via
    // `PowerChannelPolicy::accepts_write_raw`, while power rows reject
    // only the 0/u32::MAX driver sentinels (then clamp to the driver
    // window). See F32/F4.
    // ── V3-first 级联（nvvdd 语义目标）：CONTROL identity-23 行 =
    // NVVDD OCP request（mA；Blackwell 面）。Turing 无 id23 行 → 直接
    // 走 compact；V3 写失败也回落 compact（pre-Ampere 上由毒写门
    // 拒，行为不变）。msvdd/数字 index 目标无 V3 对应（通道号命名
    // 空间不同），一律 compact。
    let mut v3_note: Option<String> = None;
    if matches!(target_name.as_str(), "nvvdd" | "core") {
        match run(target, QueryPowerControl)?.output {
            Some(snap3) => match snap3.rows.iter().find(|r| r.identity == 23 && r.writable) {
                Some(row) => {
                    match run(
                        target,
                        SetPowerControlRow {
                            channel: row.channel,
                            raw: value_raw,
                        },
                    ) {
                        Ok(out) => {
                            let o = out.output;
                            return Ok(json!({
                                "applied": true,
                                "lane": "control-v3",
                                "target": target_name,
                                "class": o.class,
                                "channel": o.channel,
                                "identity": o.identity,
                                "raw_mA": value_raw,
                                "amperes": value_raw as f64 / 1000.0,
                                "previous_mA": o.previous,
                                "restore_hint": format!("set-power-control {} {}", o.channel, o.previous),
                            }));
                        }
                        Err(e) => v3_note = Some(format!("control-v3 write failed: {e}")),
                    }
                }
                None => {
                    v3_note = Some(
                        "control-v3: no identity-23 (nvvdd-ocp) row on this generation".to_string(),
                    )
                }
            },
            None => v3_note = Some("control-v3: lane unavailable".to_string()),
        }
    }
    let snap = run(target, QueryNvapiPowerChannels)?
        .output
        .ok_or_else(|| CliError::new("PowerChannels table not supported on this GPU/driver"))?;
    // Rail resolution: named NVVDD/MSVDD aliases, or a numeric index
    // straight off get-pwr-cur-info (any populated channel —
    // value units follow the row: A/mA on current channels, W/mW on
    // the board-power row).
    let channel = if let Ok(index) = target_name.parse::<u32>() {
        snap.policies
            .iter()
            .find(|c| c.index == index)
            .ok_or_else(|| {
                CliError::new(format!(
                    "no populated power channel at index {index} (available: {})",
                    snap.policies
                        .iter()
                        .map(|c| c.index.to_string())
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            })?
    } else {
        let named = match target_name.as_str() {
            "nvvdd" | "core" => snap.nvvdd_ocp.as_ref(),
            "msvdd" | "memory" => snap.msvdd_ocp.as_ref(),
            other => {
                return Err(CliError::new(format!(
                    "unknown target '{other}' (expected tgp|board|nvvdd|msvdd or a numeric index from get-pwr-cur-info)"
                )));
            }
        };
        named.ok_or_else(|| {
                    let candidates: Vec<String> = snap
                        .policies
                        .iter()
                        .filter(|c| c.is_current_like() && c.accepts_write_raw(1000))
                        .map(|c| format!("{} ({},{})", c.index, c.policy_id, c.subtype))
                        .collect();
                    let extra = if candidates.is_empty() {
                        String::new()
                    } else {
                        format!(
                            "; current-like rows are available by numeric index: {}",
                            candidates.join(", ")
                        )
                    };
                    CliError::new(format!(
                        "no OCP current channel resolved for '{target_name}' on this generation (Pascal has none; see get-pwr-cur-info){extra}"
                    ))
                })?
    };
    if !channel.accepts_write_raw(value_raw) {
        let why = if channel.is_zeroed() {
            "zeroed/uninstantiated row (min/default/max all 0); no writable window, \
                     every write is refused by the library"
        } else if channel.is_current_like() {
            "current-like rows must stay within the OCP hard clamp 1000..=5001000 mA; \
                     raw 0, 1..999 and u32::MAX are rejected by the library"
        } else {
            "raw 0 and u32::MAX are driver sentinel values and are rejected on ordinary \
                     power-row writes; use reset-power-limit for defaults"
        };
        return Err(CliError::new(format!(
            "set-pwr-cur-limit: raw value {value_raw} rejected for index {} identity \
                     ({},{}): {why}",
            channel.index, channel.policy_id, channel.subtype,
        )));
    }
    let applied = run(
        target,
        SetNvapiPowerChannelValue {
            index: channel.index,
            value_raw,
            force,
        },
    )?
    .output;
    // Unit-suffixed keys so the human labels carry the row's own
    // unit (is_current_like taxonomy, matching get-pwr-cur-info):
    // currentLike → mA/A, power → mW/W.
    let current = channel.is_current_like();
    let (raw_key, window_key, big_key) = if current {
        ("raw_mA", "driver_window_mA", "amperes")
    } else {
        ("raw_mW", "driver_window_mW", "watts")
    };
    let mut output = serde_json::Map::new();
    output.insert("applied".to_string(), json!(true));
    output.insert("lane".to_string(), json!("compact-v1"));
    output.insert("target".to_string(), json!(target_name));
    output.insert("index".to_string(), json!(channel.index));
    if let Some(note) = v3_note {
        output.insert("v3_fallback".to_string(), json!(note));
    }
    output.insert(
        "identity".to_string(),
        json!(format!("({},{})", channel.policy_id, channel.subtype)),
    );
    output.insert("is_current_like".to_string(), json!(current));
    output.insert(
        "is_unbounded_sentinel".to_string(),
        json!(channel.is_unbounded_sentinel()),
    );
    output.insert("accepts_write_raw".to_string(), json!(true));
    output.insert(big_key.to_string(), json!(applied as f64 / 1000.0));
    output.insert(raw_key.to_string(), json!(applied));
    output.insert(
        window_key.to_string(),
        json!([channel.min_raw, channel.max_raw]),
    );
    output.insert(
        "driver_window_raw".to_string(),
        json!([channel.min_raw, channel.max_raw]),
    );
    if current {
        output.insert(
            "ocp_envelope_raw".to_string(),
            json!([1_000u32, 5_001_000u32]),
        );
        output.insert(
            "effective_window_raw".to_string(),
            json!([channel.min_raw.max(1_000), channel.max_raw.min(5_001_000)]),
        );
    } else {
        output.insert(
            "effective_window_raw".to_string(),
            json!([channel.min_raw, channel.max_raw]),
        );
    }
    if channel.is_unbounded_sentinel() {
        output.insert(
            "sentinel_row_note".to_string(),
            json!(
                "this row carries the unbounded 5001000 default/max sentinel — it is \
                         not a real TGP limit even though an explicit numeric write was accepted"
            ),
        );
    }
    if applied != value_raw {
        // The write went through the driver's [min,max] window (the
        // user's own run: 140 A asked, 135 A window max stored).
        output.insert(
            format!("requested_{}", if current { "mA" } else { "mW" }),
            json!(value_raw),
        );
        output.insert("clamped_to_driver_window".to_string(), json!(true));
        output.insert(
                    "clamp_note".to_string(),
                    json!(if current {
                        "value passed the OCP hard envelope (1000..=5001000 mA) and was clamped to the driver's [min,max] window"
                    } else {
                        "value passed the nonzero/non-max check and was clamped to the driver's [min,max] window"
                    }),
                );
    }
    Ok(Value::Object(output))
}

pub(super) fn exec_set_power_command(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let channel = parse_power_command_channel(invocation)?;
    let command =
        parse_power_command_selector(option_one(invocation, "command").unwrap_or("request"))?;
    let value_raw = parse_power_channel_value(&invocation.positionals[0])?;
    let force = invocation.options.contains_key("force");
    let outcome = match run(
        target,
        SetNvapiPowerCommand {
            channel,
            command,
            value: value_raw,
            force,
        },
    ) {
        Ok(report) => report.output,
        Err(err) if !force => {
            // Distinguish an envelope refusal from a driver refusal:
            // re-read the anchor the gate would have used and state
            // the bound (the nvapi-rs gate itself stays silent).
            let anchor = run(target, QueryNvapiPowerChannels)
                .ok()
                .and_then(|report| report.output)
                .and_then(|snapshot| {
                    snapshot
                        .policies
                        .iter()
                        .find(|row| row.policy_id == 0)
                        .map(|row| row.default_raw)
                });
            if let Some(default_mw) = anchor {
                let max = nvoc_core::power_command_envelope_max_mw(default_mw);
                if value_raw < nvoc_core::POWER_COMMAND_ENVELOPE_FLOOR_MW || value_raw > max {
                    return Err(CliError::new(format!(
                        "set-power-command: {value_raw} mW outside the safety envelope [{} .. {max}] mW (board default {default_mw} mW × {}). Reminder: this write moves the ECHO layer only (GET/NVML/nvidia-smi), not load-time enforcement — use set-pwr-cur-limit for the enforced window, or --force to bypass the envelope",
                        nvoc_core::POWER_COMMAND_ENVELOPE_FLOOR_MW,
                        nvoc_core::POWER_COMMAND_ENVELOPE_MULTIPLE,
                    )));
                }
            }
            return Err(err.into());
        }
        Err(err) => return Err(err.into()),
    };
    let mut output = power_command_json(channel, command, outcome.applied_mw, true)
        .as_object()
        .cloned()
        .unwrap_or_default();
    if let Some(baseline) = outcome.baseline_mw {
        output.insert("baseline_before".to_string(), json!(baseline));
        if command == 0xFE && baseline != u32::MAX {
            output.insert(
                "baseline_before_W".to_string(),
                json!(baseline as f64 / 1000.0),
            );
        }
    }
    if let Some(default_mw) = outcome.board_default_mw {
        output.insert("board_default_mW".to_string(), json!(default_mw));
    }
    output.insert(
        "envelope".to_string(),
        json!(if outcome.envelope_bypassed {
            "bypassed (--force)"
        } else {
            "board_default_x2"
        }),
    );
    output.insert(
                "enforcement_note".to_string(),
                json!("echo-layer only: GET/NVML/nvidia-smi read this cell, load-time enforcement stays at the legal slider window (set-pwr-cur-limit)"),
            );
    Ok(Value::Object(output))
}

pub(super) fn exec_get_top_rels_ratio(target: &GpuTarget<'_>) -> CliResult<Value> {
    // full relation table (GetInfo): idx, src, dst, dir, default
    let relations = run(target, QueryTopRelsRelations)?.output;
    let relations_empty = relations.is_empty();
    let mut out = serde_json::Map::new();
    // Always emit the relations array (empty on drivers whose TopRels
    // GetInfo returns count 0, e.g. Turing 620.70.10) so the schema is
    // stable between empty-table and populated-table hosts.
    let rows: Vec<Value> = relations
        .iter()
        .map(|(idx, src, dst, dir, payload, live)| {
            // Non-ratio rows (payload/control <= 1, e.g. the
            // 1/2 edge-marker rows) must not be rendered as a
            // tiny U16.16 ratio (0.0000152588 / 0.0).
            let default_ratio = (*payload > 1).then_some(*payload as f64 / 65536.0);
            let live_ratio = live.and_then(|r| (r > 1).then_some(r as f64 / 65536.0));
            json!({
                "index": idx,
                "src": src,
                "dst": dst,
                "dir": dir,
                "ratio_carrier": *payload > 1,
                "default_raw": payload,
                "default_ratio": default_ratio,
                "live_raw": live,
                "live_ratio": live_ratio,
            })
        })
        .collect();
    out.insert("relations".into(), json!(rows));
    let Some((offset, raw)) = run(target, QueryNvapiTopRelsRatio)?.output else {
        let has_ratio_carrier = relations
            .iter()
            .any(|(_, _, _, _, payload, live)| *payload > 1 || live.is_some_and(|r| r > 1));
        let note = if relations_empty {
            "TopRels GetInfo reports no populated relation records on this GPU/driver; control read skipped because there is no relation mask to seed"
        } else if !has_ratio_carrier {
            "TopRels GetInfo reports relation records but none carries a ratio (all payloads are 0/default and the live GetControl records hold 0); no ratio to report on this GPU/driver"
        } else {
            "TopRels ratio not readable on this GPU/driver (no sane GetControl ratio retained; Pascal/Turing control paths return -103)"
        };
        out.insert("control".into(), json!({"supported": false, "note": note}));
        return Ok(Value::Object(out));
    };
    out.insert("offset".into(), json!(offset));
    out.insert("raw".into(), json!(raw));
    out.insert("raw_hex".into(), json!(format!("{raw:#x}")));
    out.insert("ratio".into(), json!(raw as f64 / 65536.0));
    Ok(Value::Object(out))
}

pub(super) fn exec_set_top_rels_ratio(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let ratio: f64 = invocation.positionals[0]
        .parse()
        .map_err(|e| CliError::new(format!("invalid ratio: {e}")))?;
    let readback = run(target, SetNvapiTopRelsRatio { ratio })?.output;
    Ok(json!({
        "applied": true,
        "requested": ratio,
        "readback": readback,
    }))
}

pub(super) fn exec_set_volt_rail_limit(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // Merged volt-rail setter: --offset (default) writes a µV offset
    // directly (SetNvapiVoltRailOffset); --target takes an absolute mV
    // target and derives the µV offset from the live control/status
    // snapshot (SetNvapiVoltRailTarget). Both share the melonVolt
    // write path (0x87C55C8A); the driver clamps the effective wall to
    // min(target, vbios_wall, vrm_max_wall) regardless of mode.
    let rail_bit = parse_usize(&invocation.positionals[0], "rail-bit")? as u32;
    let expect_type = option_one(invocation, "expect-type")
        .map(|s| s.parse::<u32>())
        .transpose()
        .map_err(|e| CliError::new(format!("invalid --expect-type: {e}")))?;
    let target_mode = option_bool(invocation, "target", false)?;
    let offset_explicit = option_bool(invocation, "offset", false)?;
    if target_mode && offset_explicit {
        return Err(CliError::new(
            "--offset and --target are mutually exclusive",
        ));
    }
    let slot = match option_one(invocation, "slot") {
        Some(raw) => {
            let slot = raw
                .parse::<usize>()
                .map_err(|_| CliError::new(format!("invalid --slot {raw:?} (0..5)")))?;
            if slot >= 6 {
                return Err(CliError::new(format!(
                    "--slot {slot} out of range (melonVolt payload slots are 0..5)"
                )));
            }
            Some(slot)
        }
        None => None,
    };
    if target_mode && slot.is_some_and(|v| v != 0) {
        return Err(CliError::new(
            "--target only writes slot 0 — use --offset semantics (a bare offset) for --slot > 0",
        ));
    }
    if let Some(slot) = slot.filter(|v| *v != 0) {
        // melonVolt payload slots: slot 2 = VRM max wall offset,
        // slot 3 = VMIN/min-hold offset (mV→µV like slot 0), slots
        // 1/4/5 = firmware-opaque payload dwords (raw i32 in — accept
        // the same mV/uv grammar and document the unit does not
        // survive the firmware).
        #[allow(non_snake_case)] // uV suffix matches the nvapi-rs naming
        let value_uV =
            validate_volt_rail_offset_uV(parse_domain_voltage_uV(&invocation.positionals[1])?)?;
        let out = run(
            target,
            SetNvapiVoltRailSlot {
                rail_bit,
                slot,
                value_uV,
                expected_type: expect_type,
            },
        )?
        .output;
        return Ok(match out {
            Some(a) => json!({
                "applied": true,
                "mode": "slot",
                "rail_bit": a.rail_bit,
                "slot": a.slot,
                "previous": a.previous,
                "applied": a.applied,
                "uV_note": "payload dwords are firmware-opaque for slots 1/4/5; slots 2/3 are uV offsets (VRM max wall / VMIN min-hold)",
                "vrm_max_wall_mv": a.vrm_max_wall_uV as f64 / 1000.0,
                "min_hold_mv": a.min_hold_uV as f64 / 1000.0,
            }),
            None => json!({"supported": false}),
        });
    }
    if target_mode {
        // Absolute-target convenience: the caller thinks in mV (one
        // decimal allowed — 10/20-series rail step is 12.5 mV), we
        // recover the factory/default wall from the live control
        // offset + status target wall and derive the µV offset to
        // write. The driver still clamps the effective wall itself.
        let target_mv = parse_mv_f64(&invocation.positionals[1])?;
        if !target_mv.is_finite() {
            return Err(CliError::new(format!(
                "target {target_mv}mV is not a finite number"
            )));
        }
        #[allow(non_snake_case)] // uV-suffixed local matches the nvapi-rs naming
        let target_uV = i32::try_from((target_mv * 1000.0).round() as i64)
            .map_err(|_| CliError::new(format!("target {target_mv}mV overflows the µV range")))?;
        let out = run(
            target,
            SetNvapiVoltRailTarget {
                rail_bit,
                target_uV,
                expected_type: expect_type,
            },
        )?
        .output;
        Ok(match out {
            Some(a) => json!({
                "applied": true,
                "mode": "target",
                "rail_bit": a.rail_bit,
                // all voltages in mV (the offset is the derived µV
                // value actually written into the control entry)
                "target_mv": a.target_uV as f64 / 1000.0,
                // factory/default wall recovered from
                // (status target wall) − (control current offset)
                "base_wall_mv": a.base_wall_uV as f64 / 1000.0,
                "offset_mv": a.offset_uV as f64 / 1000.0,
                "previous_offset_mv": a.previous_offset_uV as f64 / 1000.0,
                // effective wall read back after SET (clamped to
                // min(target, vbios_wall, vrm_max_wall)); 0 = driver
                // hasn't refreshed status yet — re-run get-volt-rail-info.
                "effective_wall_mv": a.effective_wall_uV as f64 / 1000.0,
            }),
            None => json!({"supported": false}),
        })
    } else {
        // mV default — same convention as --target and the
        // freq-domain voltage input (bare 1125 = 1125 mV);
        // an `uv` suffix keeps raw µV for protocol-level work.
        let uv = parse_domain_voltage_uV(&invocation.positionals[1])?;
        let uv = validate_volt_rail_offset_uV(uv)?;
        let out = run(
            target,
            SetNvapiVoltRailOffset {
                rail_bit,
                offset_uV: uv,
                expected_type: expect_type,
            },
        )?
        .output;
        Ok(match out {
            Some(a) => json!({
                "applied": true,
                "mode": "offset",
                "rail_bit": a.rail_bit,
                "previous_mv": a.previous_uV as f64 / 1000.0,
                "applied_mv": a.applied_uV as f64 / 1000.0,
                // effective wall read back after SET (clamped to
                // min(target, vbios_wall, vrm_max_wall)); 0 = driver
                // hasn't refreshed status yet — re-run get-volt-rail-info.
                "effective_wall_mv": a.effective_wall_uV as f64 / 1000.0,
            }),
            None => json!({"supported": false}),
        })
    }
}

pub(super) fn exec_reset_volt_rail_limit(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let rail_bit = parse_usize(&invocation.positionals[0], "rail-bit")? as u32;
    let expect_type = option_one(invocation, "expect-type")
        .map(|v| v.parse::<u32>())
        .transpose()
        .map_err(|e| CliError::new(format!("invalid --expect-type: {e}")))?;
    let slot = match option_one(invocation, "slot") {
        Some(raw) => {
            let slot = raw
                .parse::<usize>()
                .map_err(|_| CliError::new(format!("invalid --slot {raw:?} (0..5)")))?;
            if slot >= 6 {
                return Err(CliError::new(format!(
                    "--slot {slot} out of range (melonVolt payload slots are 0..5)"
                )));
            }
            Some(slot)
        }
        None => None,
    };
    let out = run(
        target,
        ResetNvapiVoltRailLimit {
            rail_bit,
            slot,
            expected_type: expect_type,
        },
    )?
    .output;
    Ok(match out {
        Some(a) => json!({
            "applied": true,
            "rail_bit": a.rail_bit,
            "resets": a.resets.iter().map(|r| json!({
                "slot": r.slot,
                "previous": r.previous,
            })).collect::<Vec<_>>(),
            "vrm_max_wall_mv": a.vrm_max_wall_uV as f64 / 1000.0,
            "min_hold_mv": a.min_hold_uV as f64 / 1000.0,
            "note": "payload slots zeroed = factory offsets; walls re-clamp from the driver baseline",
        }),
        None => json!({"supported": false}),
    })
}

pub(super) fn exec_get_private_freq_domain_info(target: &GpuTarget<'_>) -> CliResult<Value> {
    let ctrl = run(target, QueryNvapiClkDomains)?.output;
    // Labels come from the record-space attribution table
    // (clk_client_record_name) — plain certified names, no RTSS
    // cross-references.
    let gpu_type = run(target, QueryGpuInfo)
        .ok()
        .and_then(|r| fetch_gpu_type(&r.output).ok())
        .unwrap_or(nvoc_core::GpuType::Unknown);
    Ok(match ctrl {
        Some(c) => json!({
            "controllable_mask": format!("0x{:08X}", c.mask),
            "entries": c.entries.iter().map(|e| {
                let (freq_slot, volt_slot, pid0_freq, pid0_volt) =
                    clk_domain_slot_plan_for_type(e.entry_type);
                let note = clk_domain_ambiguity_for_type(e.entry_type);
                // false = the protocol doesn't marshal this record's
                // value fields (e.g. type 0x02) — the values below
                // are NOT driver data and no semantic slot is claimed.
                let (freq_slot_out, volt_slot_out) = if e.value_modifiable {
                    (freq_slot, Some(volt_slot))
                } else {
                    (None, None)
                };
                let slot_units: Vec<&str> = (0..8)
                    .map(|i| {
                        if !e.value_modifiable {
                            "raw"
                        } else if freq_slot_out == Some(i) {
                            "khz"
                        } else if volt_slot_out == Some(i) {
                            "uv"
                        } else {
                            "raw"
                        }
                    })
                    .collect();
                let (resolution_json, ambiguity) = if e.value_modifiable {
                    (
                        clk_domain_resolution_json(&nvoc_core::ClkDomainFieldSlotsInfo {
                            bit: e.bit,
                            entry_type: e.entry_type,
                            freq_slot: freq_slot_out,
                            volt_slot: volt_slot_out.unwrap_or(volt_slot),
                            source: "runtime-record-type",
                            freq_slot_private_id_zero: pid0_freq,
                            volt_slot_private_id_zero: pid0_volt,
                            private_id_zero_auto_detected: false,
                            ambiguity_note: Some(note),
                        }),
                        note.to_string(),
                    )
                } else {
                    let note = format!(
                        "record type {} is not marshalled by the SetControl protocol \
                         — values_raw are not driver data and no slot semantics are \
                         claimed",
                        e.entry_type
                    );
                    (
                        json!({
                            "bit": e.bit,
                            "record_type": e.entry_type,
                            "freq_slot": null,
                            "volt_slot": null,
                            "source": "not-marshalled",
                            "assumed_private_id_nonzero": true,
                            "private_id_zero_auto_detected": false,
                            "private_id_zero_variant": null,
                            "ambiguous": false,
                            "ambiguity_note": note,
                        }),
                        note,
                    )
                };
                json!({
                    "bit": e.bit,
                    "domain": clk_client_record_name(e.bit, gpu_type),
                    "type": e.entry_type,
                    "value_modifiable": e.value_modifiable,
                    // Neutral raw 8-dword record dump; per-slot units
                    // come from the runtime record-type map below.
                    "values_raw": e.values_kHz,
                    "slot_units": slot_units,
                    "freq_slot": freq_slot_out,
                    "volt_slot": volt_slot_out,
                    "freq_value_raw": freq_slot_out.map(|i| e.values_kHz[i]),
                    "volt_value_raw": volt_slot_out.map(|i| e.values_kHz[i]),
                    "slot_resolution": resolution_json,
                    "slot_ambiguity": ambiguity,
                })
            }).collect::<Vec<_>>(),
        }),
        None => json!({"supported": false}),
    })
}

pub(super) fn exec_get_private_vftable(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // --bank 0|1 (default 0): masks/segments/points all carry a bank
    // tag — filter to the requested bank's 2048-bit mask window too
    let bank = match invocation.options.get("bank").and_then(|v| v.first()) {
        Some(raw) => {
            let b = raw
                .parse::<usize>()
                .map_err(|_| CliError::new(format!("invalid --bank {raw:?}: expected 0 or 1")))?;
            if b > 1 {
                return Err(CliError::new(format!(
                    "invalid --bank {b}: expected 0 or 1"
                )));
            }
            b
        }
        None => 0,
    };
    // --domain filter: the segments carry an EMPIRICAL attribution
    // hint (gpc/xbar/msd/disp/mem — the same vocabulary as
    // reset-private-vftable-offset); points have no domain of their
    // own and are attributed by falling inside a segment's index
    // range, so the filter scopes both. Without it the full bank is
    // reported (the historical behavior).
    let domain_filter: Option<ClkVfDomainHint> = match option_one(invocation, "domain") {
        Some(raw) => Some(parse_clk_vf_domain_hint(raw)?),
        None => None,
    };
    // --dump-records: attach the raw 488B GetStatus records and emit
    // a per-offset dword slot map (which of the record's 122 dwords
    // carry data, their value ranges, and cross-slot correlations) —
    // the discovery tool for generation-specific record layouts.
    let dump_records = option_bool(invocation, "dump-records", false)?;
    let vfp = run(
        target,
        QueryNvapiClkVfPoints {
            include_raw: dump_records,
        },
    )?
    .output;
    // raw control override table (GetControl 0xDA025C3E) — the
    // direct readback of what set-private-vftable-*-offset writes;
    // joined per point by (bank, index)
    let ctrl_map: std::collections::HashMap<(u8, u16), (u32, u32)> =
        run(target, QueryNvapiClkVfControl)?
            .output
            .map(|c| {
                c.points
                    .into_iter()
                    .map(|p| ((p.bank, p.index), (p.mode, p.value)))
                    .collect()
            })
            .unwrap_or_default();
    // Pascal server/workstation private V/F axis is 2×-encoded —
    // decode the kHz→MHz display through an extra ÷2 there (see
    // pascal_private_2x_axis); every other generation is 1:1.
    let pascal_2x_axis = pascal_private_2x_axis(target);
    let mode0_khz_to_mhz = if pascal_2x_axis { 2000.0 } else { 1000.0 };
    // Faithful read by default: emit exactly what the driver
    // reported, zeros included. --infer-missing-field fills the
    // fields some kernels leave unmaintained:
    //   (a) Voltage — PASCAL ONLY (Turing's private table carries
    //       real voltage/current and must stay untouched): e.g.
    //       GP100/TCC 582.41 never fills the private voltage fields.
    //       The records are voltage-INDEXED, so the j-th point of
    //       ANY V/F segment sits at the same grid level as the j-th
    //       point of the public GPC curve — borrow that voltage by
    //       index-within-segment. (Data-gated: a segment whose
    //       voltage is already filled is never touched.)
    //   (b) Pascal semantics — the private "default" field carries
    //       the CURRENT frequency (moves with the offset) and
    //       freq_current reads 0: display current = <default field>,
    //       true default = current − decoded offset.
    let infer = option_bool(invocation, "infer-missing-field", false)?;
    let mut vfp = vfp;
    if infer && let Some(v) = vfp.as_mut() {
        let degenerate: Vec<(u8, u16, u16)> = v
            .segments
            .iter()
            .filter(|s| s.kind == nvoc_core::ClkVfSegmentKind::VfCurve && s.voltage_uV_max == 0)
            .map(|s| (s.bank, s.start_index, s.end_index))
            .collect();
        if !degenerate.is_empty() {
            // Public grid is best-effort — on failure stay
            // faithful (zero voltages) instead of failing the read.
            if let Ok(pub_report) = run(
                target,
                QueryDomainVfpPoints {
                    domain: ClockDomain::Graphics,
                    infer_missing_default: false,
                    indexed: true,
                },
            ) {
                let pub_pts = pub_report.output;
                let max_idx = pub_pts.iter().map(|(i, _)| *i).max().unwrap_or(0);
                let mut grid = vec![0u32; max_idx + 1];
                for (idx, p) in &pub_pts {
                    if *idx < grid.len() {
                        grid[*idx] = p.voltage.0;
                    }
                }
                for p in v.points.iter_mut() {
                    let off = degenerate
                        .iter()
                        .find(|(b, s, e)| {
                            *b == p.bank
                                && *s as usize <= p.index as usize
                                && p.index as usize <= *e as usize
                        })
                        .map(|&(_, s, _)| p.index as usize - s as usize);
                    if let Some(off) = off
                        && off < grid.len()
                    {
                        p.voltage_uV = grid[off];
                    }
                }
                // refresh degenerate segments' voltage ranges
                for s in v.segments.iter_mut() {
                    if s.kind != nvoc_core::ClkVfSegmentKind::VfCurve || s.voltage_uV_max != 0 {
                        continue;
                    }
                    let vals: Vec<u32> = v
                        .points
                        .iter()
                        .filter(|p| {
                            s.bank == p.bank
                                && s.start_index as usize <= p.index as usize
                                && p.index as usize <= s.end_index as usize
                        })
                        .map(|p| p.voltage_uV)
                        .collect();
                    if let (Some(&mn), Some(&mx)) = (vals.iter().min(), vals.iter().max()) {
                        s.voltage_uV_min = mn;
                        s.voltage_uV_max = mx;
                    }
                }
            }
        }
    }
    let mut value = match vfp.as_ref() {
        Some(v) => {
            // 2048 bits (= 32 u64 words) per bank, sized to the full
            // GetInfo point space — words_per_bank derives from the
            // buffer, not a hardcoded 4 (V100 fills bits past the old
            // 256-point window)
            let wpb = v.masks.len() / 2;
            // domain-scoped segment view; points are attributed by
            // falling inside one of these segments' index ranges
            let bank_all_segments: Vec<_> = v
                .segments
                .iter()
                .filter(|s| s.bank as usize == bank)
                .collect();
            let bank_segments: Vec<_> = bank_all_segments
                .iter()
                .copied()
                .filter(|s| domain_filter.is_none_or(|h| s.domain_hint == h))
                .collect();
            let mut available_domains: Vec<&'static str> = Vec::new();
            for segment in &bank_all_segments {
                let domain = segment.domain_hint.as_str();
                if !available_domains.contains(&domain) {
                    available_domains.push(domain);
                }
            }
            // Some tables (e.g. Turing) genuinely lack a requested
            // domain such as `sys`: emit an explanatory note instead of
            // leaving empty points/segments ambiguous.
            let domain_note = domain_filter.and_then(|requested| {
                if !bank_segments.is_empty() {
                    return None;
                }
                let available = if available_domains.is_empty() {
                    "none".to_string()
                } else {
                    available_domains.join(", ")
                };
                Some(format!(
                    "requested domain '{}' has no segments in bank {bank}; \
                             available domains: {available}. Empty points/segments is \
                             expected on tables that do not expose this domain (e.g. Turing sys).",
                    requested.as_str()
                ))
            });
            json!({
                "bank": bank,
                "domain": domain_filter.map(|h| h.as_str()),
                "available_domains": available_domains,
                "domain_note": domain_note,
                "infer_missing_field": infer,
                "masks": v.masks[bank * wpb..(bank + 1) * wpb]
                    .iter()
                    .map(|m| format!("0x{:016X}", m))
                    .collect::<Vec<_>>(),
                // contiguous same-type runs — bank 0 packs multiple
                // domains back-to-back (GPC curve, mem pstate bins,
                // XBAR curve, HOST curve, ...), so plot ONE curve per
                // vf_curve segment, not the whole point list
                "segments": bank_segments.iter().map(|s| json!({
                    "bank": s.bank,
                    // EMPIRICAL advisory attribution (ordinal-based;
                    // confirm by domain-offset A/B)
                    "domain": s.domain_hint.as_str(),
                    "kind": match s.kind {
                        nvoc_core::ClkVfSegmentKind::VfCurve => "vf_curve",
                        nvoc_core::ClkVfSegmentKind::PstateBins => "pstate_bins",
                    },
                    "type": s.record_type,
                    "start_index": s.start_index,
                    "end_index": s.end_index,
                    "count": s.count,
                    "voltage_uV_min": s.voltage_uV_min,
                    "voltage_uV_max": s.voltage_uV_max,
                    "freq_default_mhz_min": s.freq_default_mhz_min,
                    "freq_default_mhz_max": s.freq_default_mhz_max,
                })).collect::<Vec<_>>(),
                "points": v.points.iter().filter(|p| {
                    if p.bank as usize != bank {
                        return false;
                    }
                    match domain_filter {
                        // unfiltered → the full bank, exactly the
                        // historical output (points outside every
                        // segment included)
                        None => true,
                        Some(_) => bank_segments.iter().any(|s| {
                            s.start_index as usize <= p.index as usize
                                && p.index as usize <= s.end_index as usize
                        }),
                    }
                }).map(|p| {
                    let ctrl = ctrl_map.get(&(p.bank, p.index)).copied();
                    let (mode, value) = ctrl.unwrap_or((0, 0));
                    // effective offset in MHz: mode 0 is u32 kHz; mode 1
                    // is a raw i16 f-offset control — convert through the
                    // g(def) prior (segment domain -> class)
                    let effect_mhz = ctrl.and_then(|_| {
                        if mode == 0 {
                            // ÷1000 kHz→MHz (÷2000 on the Pascal 2× axis —
                            // see pascal_2x_axis above); VALUE is signed,
                            // see mode0_offset_effect_mhz
                            Some(mode0_offset_effect_mhz(value, mode0_khz_to_mhz))
                        } else if value == 0 {
                            // no override written — the g(def) prior's D0
                            // term would show a phantom offset at raw 0
                            Some(0.0)
                        } else {
                            let class = match v.segments.iter()
                                .find(|s| s.bank == p.bank
                                    && p.index >= s.start_index
                                    && p.index <= s.end_index)
                                .map(|s| s.domain_hint)
                            {
                                Some(nvoc_core::ClkVfDomainHint::Xbar)
                                | Some(nvoc_core::ClkVfDomainHint::Msd) => {
                                    nvoc_core::ClkVfDomainClass::Fabric
                                }
                                _ => nvoc_core::ClkVfDomainClass::Graphics,
                            };
                            // mode-1 g(def) decode is 1:1 on Pascal too —
                            // live A/B: a doubled-target write lifted
                            // #30 (stock 1215) by 215 MHz ≈ the raw
                            // Ada-effect, so the prior needs NO axis
                            // scaling on either side. Residual per-point
                            // error (±10%) is prior quantization plus
                            // decode-at-shifted-def once offsets stack.
                            nvoc_core::clk_vf_effect_for_delta(
                                p.freq_default_mhz,
                                value as i16 as i32,
                                class,
                            )
                        }
                    });
                    // Pascal semantic remap (--infer-missing-field): the
                    // readback "default" field carries the CURRENT
                    // frequency, so current = <default field> and the
                    // TRUE default = current − decoded offset. Every
                    // other generation keeps the literal fields.
                    let pascal_semantic = infer && pascal_2x_axis;
                    let (current_mhz, default_mhz) = if pascal_semantic {
                        let cur = p.freq_default_mhz as f64;
                        (
                            cur,
                            (cur - effect_mhz.unwrap_or(0.0)).max(0.0),
                        )
                    } else if p.record_type == 13 {
                        // Blackwell sparse records populate only the
                        // static +0x24 term (surfaced as default); the
                        // true current frequency is default + the
                        // readback control effect (0 at stock, where
                        // equality is expected).
                        let def = p.freq_default_mhz as f64;
                        (
                            effect_mhz.map(|e| (def + e).max(0.0)).unwrap_or(p.freq_current_mhz as f64),
                            def,
                        )
                    } else {
                        (p.freq_current_mhz as f64, p.freq_default_mhz as f64)
                    };
                    // extended-section per-domain current slots,
                    // nonzero only: slot k → [freq MHz, volt µV].
                    // Curve records only — pstate-bin records carry their
                    // slot-0 pair under pstate_bin_ext instead.
                    let domain_currents: serde_json::Map<String, Value> = p
                        .domain_freqs_mhz
                        .iter()
                        .zip(p.domain_volts_uV.iter())
                        .enumerate()
                        .filter(|(_, (f, v))| **f > 0 || **v > 0)
                        .map(|(i, (f, v))| (i.to_string(), json!([*f, *v])))
                        .collect();
                    // pstate-bin record +0x74/+0x78 pair: mem bins =
                    // PCIe gen mode per pstate (1/2/3), disp bins = Hub
                    // frequency (MHz); NOT a domain current pair.
                    let pstate_bin_ext = (p.pstate_bin_ext[0] != 0
                        || p.pstate_bin_ext[1] != 0)
                        .then(|| {
                            json!({
                                "slot": 0,
                                "value": p.pstate_bin_ext[0],
                                "volt_uV": p.pstate_bin_ext[1],
                            })
                        });
                    json!({
                        "bank": p.bank,
                        "index": p.index,
                        "type": p.record_type,
                        // the V/F grid axis (µV): 450000 = 450 mV
                        "voltage_uV": p.voltage_uV,
                        // current/effective voltage (mV; stock +
                        // applied offset; modern @rec+0x68,
                        // Ada-verified — legacy/BW not reported, 0)
                        "volt_current_mv": p.volt_current_uV as f64 / 1000.0,
                        // extended-section per-domain currents (curve
                        // records only; nonzero bits only,
                        // bit → [freq MHz, volt µV])
                        "domain_currents": Value::Object(domain_currents),
                        // pstate-bin ext slot 0 (bin-specific meaning, see
                        // above); null on curve records
                        "pstate_bin_ext": pstate_bin_ext,
                        // per-point curve voltage offset (mV) —
                        // Blackwell records only (their +0x64 slot
                        // is a signed µV term; −45 mV experiment
                        // read back as 2³²−45000); 0 elsewhere
                        "volt_offset_mv": p.volt_offset_uV as f64 / 1000.0,
                        // stock default at this voltage (Pascal+infer:
                        // current − offset; otherwise the literal field)
                        "freq_default_mhz": default_mhz,
                        // current MHz (Pascal+infer: the readback default
                        // field, which moves with the offset)
                        "freq_current_mhz": current_mhz,
                        // raw override readback (GetControl 0xDA025C3E):
                        // mode 0 = absolute kHz offset, 1 = raw delta
                        "mode": ctrl.map(|(m, _)| m),
                        "offset": ctrl.map(|(_, v)| v),
                        // effective offset MHz (mode 1 via g(def) prior)
                        "offset_effect_mhz": effect_mhz,
                    })
                }).collect::<Vec<_>>(),
            })
        }
        None => json!({"supported": false}),
    };
    // ── master → slave (ext-slot) domain relation ──────────────────
    // Always derived from the FULL table (`vfp`), never the filtered
    // view above: the roster is the pool minus every domain owning a
    // main block *anywhere* in the table, so a --domain view would
    // relabel the slots. A failed read (`vfp` = None) leaves the
    // relation unknown — `table_available: false`, no edges.
    let fabric = nvoc_core::FabricTree::from_table(vfp.as_ref());
    if let Some(obj) = value.as_object_mut() {
        obj.insert(
            "fabric_relations".to_string(),
            fabric_relations_json(&fabric),
        );
    }
    // --dump-records: attach the raw-record slot map (per-offset
    // dword stats + first-record hex) for layout judgment
    if dump_records && let Some(v) = vfp.as_ref() {
        attach_record_slot_map(&mut value, v, bank, domain_filter);
    }
    Ok(value)
}

pub(super) fn exec_get_vbios_override(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // vix loader 车道读面（SetupDi 枚举 + 驱动键 vbios 值）。只读、
    // 不需要管理员；--all 不过滤非 NVIDIA 适配器。
    // 反向解析：取 live 镜像逐片段 diff（orig→new + u32 LE 解读），
    // GPU 不可读时降级为纯解码。
    let live = run(target, QueryVbiosImage).ok().map(|r| r.output.bytes);
    let mut statuses = run(target, QueryVbiosOverrideStatus)?.output;
    if !invocation.options.contains_key("all") {
        statuses.retain(|a| a.is_nvidia);
    }
    let adapters: Vec<Value> = statuses
                .iter()
                .map(|a| {
                    json!({
                        "pci": format!("{:02x}:{:02x}.{}", a.bus, a.device, a.func),
                        "description": a.description,
                        "instance_id": a.instance_id,
                        "override_present": a.override_len.is_some(),
                        "override_len": a.override_len,
                        "override_prefix_hex": a.override_prefix_hex,
                        "romoverride_present": !a.romoverride_fragments.is_empty(),
                        "romoverride_fragment_count": a.romoverride_fragments.len(),
                        "override_any_present": a.override_len.is_some()
                            || !a.romoverride_fragments.is_empty(),
                        // 驱动运行层：来源标记（07=flash / 00=override 实查）+ 当前
                        // 加载镜像回显 + mVolt 分块车道（romOverride00~）在写否。
                        "session_vbios_source": a.session_vbios_source,
                        "session_vbios_len": a.session_vbios_len,
                        // Session 键缺失（老驱动/驱动未加载）时 read_session_state
                        // 返回 None，但根部 romOverride 链已经是存在性明证。
                        "mvolt_romoverride_present": a
                            .mvolt_romoverride_present
                            .or(Some(!a.romoverride_fragments.is_empty())),
                        "romoverride_fragments": a
                            .romoverride_fragments
                            .iter()
                            .map(|f| {
                                // 反解：orig = live 镜像同偏移字节（越界=未知）；
                                // interpreted = 两边各按 u32 LE 出十进制（mW/mA
                                // 语义由 offset 归属决定，这里只给原始量）。
                                let diff = live.as_ref().and_then(|img| {
                                    let off = f.offset as usize;
                                    let end = off.checked_add(usize::from(f.len))?;
                                    if end > img.len() {
                                        return None;
                                    }
                                    let orig = &img[off..end];
                                    // u32 LE 解读（前 4 字节；mW/mA 语义由 offset
                                    // 归属决定，这里只给原始量）。
                                    let le = |b: &[u8]| {
                                        b.first_chunk::<4>()
                                            .map(|c| u32::from_le_bytes(*c))
                                    };
                                    let new_bytes = (0..f.data_hex.len() / 2)
                                        .filter_map(|i| {
                                            u8::from_str_radix(
                                                &f.data_hex[i * 2..i * 2 + 2],
                                                16,
                                            )
                                            .ok()
                                        })
                                        .collect::<Vec<_>>();
                                    Some(json!({
                                        "orig_hex": orig.iter().map(|b| format!("{b:02x}")).collect::<String>(),
                                        "orig_u32_le": le(orig),
                                        "new_u32_le": le(&new_bytes),
                                        "modified": orig != new_bytes.as_slice(),
                                    }))
                                });
                                json!({
                                    "name": f.name,
                                    "version_gate": format!("{:08x}/{:02x}", f.version_gate_a, f.version_gate_b),
                                    "offset": f.offset,
                                    "len": f.len,
                                    "data_hex": f.data_hex,
                                    "diff_vs_live": diff,
                                })
                            })
                            .collect::<Vec<_>>(),
                        "read_error": a.read_error,
                    })
                })
                .collect();
    // --dump-dir：把驱动键里的原始字节面落盘（只读）——整镜像
    // 车道 debug 的取证入口。code 43 时 NVAPI 读面可能失败，但
    // 注册表值仍可读；manifest 带 SHA256 + 每个 PCIR/NPDS 镜像
    // 的校验状态，可直接与 stock/dry-run 镜像做 diff-vbios。
    let dump_dir = invocation
        .options
        .get("dump-dir")
        .and_then(|v| v.first())
        .map(String::as_str)
        .filter(|p| !p.is_empty());
    #[cfg(windows)]
    let dump_entries = match dump_dir {
        Some(dir) => dump_vbios_override_adapters(
            statuses.as_slice(),
            dir,
            invocation.options.contains_key("all"),
        )?,
        None => Vec::new(),
    };
    #[cfg(not(windows))]
    let dump_entries: Vec<Value> = Vec::new();
    let mut value = json!({
        "value": "vbios",
        "lane": "vix-loader registry override (driver-init consumed, 616.56+; GSP mode applies on GPU restart, default mode on Windows restart)",
        "adapters": adapters,
    });
    if let Some(dir) = dump_dir {
        value["dump_dir"] = json!(dir);
        value["dumps"] = json!(dump_entries);
    }
    Ok(value)
}

pub(super) fn exec_set_vbios_override(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // 电压墙参数（双模共用）：--volt-{rel,alt,ov,vmin}-mv。
    let mut voltage_walls_mv: Vec<(nvoc_core::vbios::tables_v3::RailRole, f64)> = Vec::new();
    for (key, role) in [
        ("volt-rel-mv", nvoc_core::vbios::tables_v3::RailRole::Rel),
        ("volt-alt-mv", nvoc_core::vbios::tables_v3::RailRole::Alt),
        ("volt-ov-mv", nvoc_core::vbios::tables_v3::RailRole::Ov),
        (
            "volt-vmin-mv",
            nvoc_core::vbios::tables_v3::RailRole::VminEvaluated,
        ),
    ] {
        if let Some(v) = invocation.options.get(key).and_then(|x| x.first()) {
            let mv = v
                .parse::<f64>()
                .map_err(|e| CliError::new(format!("--{key}: {e}")))?;
            voltage_walls_mv.push((role, mv));
        }
    }
    // 温度墙/出厂时钟参数（双模共用）：--thermal-temps INDEX:C1,C2,C3、
    // --factory-clock INDEX:MHZ、--factory-offset INDEX:MHZ。
    let mut thermal_temps: Vec<(usize, [i16; 3])> = Vec::new();
    for spec in invocation
        .options
        .get("thermal-temps")
        .into_iter()
        .flatten()
    {
        let (idx, temps) = spec.split_once(':').ok_or_else(|| {
            CliError::new(format!(
                "--thermal-temps {spec:?}: expected INDEX:C1,C2,C3 (celsius, e.g. 0:95,95,95)"
            ))
        })?;
        let idx: usize = idx
            .parse()
            .map_err(|e| CliError::new(format!("--thermal-temps index {idx:?}: {e}")))?;
        let mut raw = [0i16; 3];
        for (i, c) in temps.split(',').enumerate() {
            if i >= 3 {
                return Err(CliError::new(format!(
                    "--thermal-temps {spec:?}: at most 3 temps (C1,C2,C3)"
                )));
            }
            let c: f64 = c
                .trim()
                .parse()
                .map_err(|e| CliError::new(format!("--thermal-temps temp {c:?}: {e}")))?;
            // 无 clamp（用户裁定）：1/32 C 单元格由 i16 编码域裁。
            raw[i] = (c * 32.0).round() as i16;
        }
        thermal_temps.push((idx, raw));
    }
    let mut factory_clock_khz: Vec<(usize, i64)> = Vec::new();
    let mut factory_offset_khz: Vec<(usize, i64)> = Vec::new();
    for (key, out) in [
        ("factory-clock", &mut factory_clock_khz),
        ("factory-offset", &mut factory_offset_khz),
    ] {
        for spec in invocation.options.get(key).into_iter().flatten() {
            let (idx, mhz) = spec.split_once(':').ok_or_else(|| {
                CliError::new(format!(
                    "--{key} {spec:?}: expected INDEX:MHZ (e.g. 1:2100; offset may be negative)"
                ))
            })?;
            let idx: usize = idx
                .parse()
                .map_err(|e| CliError::new(format!("--{key} index {idx:?}: {e}")))?;
            let mhz: f64 = mhz
                .trim()
                .parse()
                .map_err(|e| CliError::new(format!("--{key} mhz {mhz:?}: {e}")))?;
            let khz = (mhz * 1000.0).round() as i64;
            if khz.abs() > 10_000_000 {
                return Err(CliError::new(format!(
                    "--{key}: {mhz} MHz out of the sane range (abs <= 10000 MHz)"
                )));
            }
            out.push((idx, khz));
        }
    }
    let mut factory_flags: Vec<(bool, usize, u8)> = Vec::new();
    for spec in invocation.options.get("factory-flag").into_iter().flatten() {
        factory_flags.push(parse_factory_flag(spec)?);
    }
    // 安全网旗标：--auto-apply（写后自动禁用/启用 + code43 回退）、
    // --failsafe（健康后 15 秒按 Y 防呆，黑屏超时自动回退）。
    let auto_apply = invocation.options.contains_key("auto-apply");
    let failsafe = invocation.options.contains_key("failsafe");
    // 整镜像 debug：--dry-run 只构建 --out 镜像，不碰注册表。
    let dry_run = invocation.options.contains_key("dry-run");
    let out_path = invocation
        .options
        .get("out")
        .and_then(|v| v.first())
        .map(String::as_str)
        .filter(|p| !p.is_empty());
    // 写后取证：在 --auto-apply 回退**之前**把刚写入的注册表值落盘。
    let dump_dir = invocation
        .options
        .get("dump-dir")
        .and_then(|v| v.first())
        .map(String::as_str)
        .filter(|p| !p.is_empty());
    if dry_run && (auto_apply || failsafe) {
        return Err(CliError::new(
            "--dry-run cannot be combined with --auto-apply/--failsafe (nothing is written)",
        ));
    }
    if out_path.is_some() && !dry_run {
        return Err(CliError::new(
            "--out in file mode requires --dry-run (build the image without touching the registry; diff it, then apply)",
        ));
    }
    let failsafe_secs: u64 = invocation
        .options
        .get("failsafe")
        .and_then(|v| v.first())
        .and_then(|v| v.parse().ok())
        .unwrap_or(15);
    if failsafe && failsafe_secs == 0 {
        return Err(CliError::new("--failsafe SECS must be >= 1"));
    }
    #[cfg(windows)]
    let safety_snapshot = if (auto_apply || failsafe) && !dry_run {
        let (instance_id, _) = nvoc_core::operation::match_nvidia_adapter(target)?;
        // Fail closed BEFORE writing if the prior registry state
        // cannot be snapshotted (G44: never claim a rollback whose
        // baseline we could not read).
        let old_vbios = nvoc_core::vbios_override::read_override(&instance_id).map_err(|e| {
            CliError::new(format!(
                "--auto-apply/--failsafe snapshot failed (vbios): {e}"
            ))
        })?;
        let old_chain = nvoc_core::vbios_override::read_romoverride_fragments(&instance_id)
            .map_err(|e| {
                CliError::new(format!(
                    "--auto-apply/--failsafe snapshot failed (romOverride): {e}"
                ))
            })?
            .into_iter()
            .map(|f| f.raw)
            .collect::<Vec<_>>();
        Some((instance_id, old_vbios, old_chain))
    } else {
        None
    };
    #[cfg(not(windows))]
    if auto_apply || failsafe {
        return Err(CliError::new(
            "--auto-apply/--failsafe are Windows-only (SetupDi device cycle)",
        ));
    }
    // Pascal P0 上限：--pascal-p0 L1[,L2[,L3]]（MHz；单值=三档同值）。
    let mut pascal_p0_limits: Option<[f64; 3]> = None;
    if let Some(spec) = invocation.options.get("pascal-p0").and_then(|v| v.first()) {
        let parts: Vec<&str> = spec.split(',').collect();
        if parts.is_empty() || parts.len() > 3 {
            return Err(CliError::new(format!(
                "--pascal-p0 {spec:?}: expected L1[,L2[,L3]] in MHz"
            )));
        }
        let mut limits = [0.0f64; 3];
        for (i, v) in parts.iter().enumerate() {
            let mhz: f64 = v
                .trim()
                .parse()
                .map_err(|e| CliError::new(format!("--pascal-p0 {v:?}: {e}")))?;
            // 无 clamp（用户裁定）：编码域检查在 patch fn（u16 half-MHz）。
            limits[i] = mhz;
        }
        if parts.len() == 1 {
            limits[1] = limits[0];
            limits[2] = limits[0];
        } else if parts.len() == 2 {
            limits[2] = limits[1];
        }
        pascal_p0_limits = Some(limits);
    }
    // Pascal 任意 profile：--pascal-profile ID:L1[,L2[,L3]]（MHz）。
    let mut pascal_profile_limits: Vec<(u8, [f64; 3])> = Vec::new();
    for spec in invocation
        .options
        .get("pascal-profile")
        .into_iter()
        .flatten()
    {
        pascal_profile_limits.push(parse_profile_limits(spec, "--pascal-profile")?);
    }
    // Turing+ P0 上限：--vp-p0 L1[,L2[,L3]]（MHz；单值=三档同值）。
    let mut vp_p0_limits: Option<[f64; 3]> = None;
    if let Some(spec) = invocation.options.get("vp-p0").and_then(|v| v.first()) {
        let parts: Vec<&str> = spec.split(',').collect();
        if parts.is_empty() || parts.len() > 3 {
            return Err(CliError::new(format!(
                "--vp-p0 {spec:?}: expected L1[,L2[,L3]] in MHz"
            )));
        }
        let mut limits = [0.0f64; 3];
        for (i, v) in parts.iter().enumerate() {
            let mhz: f64 = v
                .trim()
                .parse()
                .map_err(|e| CliError::new(format!("--vp-p0 {v:?}: {e}")))?;
            // 无 clamp：编码域检查在 plan fn（u16 quarter-MHz）。
            limits[i] = mhz;
        }
        if parts.len() == 1 {
            limits[1] = limits[0];
            limits[2] = limits[0];
        } else if parts.len() == 2 {
            limits[2] = limits[1];
        }
        vp_p0_limits = Some(limits);
    }
    // Turing+ 任意 profile：--vp-profile ID:L1[,L2[,L3]]（MHz）。
    let mut vp_profile_limits: Vec<(u8, [f64; 3])> = Vec::new();
    for spec in invocation.options.get("vp-profile").into_iter().flatten() {
        vp_profile_limits.push(parse_profile_limits(spec, "--vp-profile")?);
    }
    // V/F offset 全局门：--vf-offset-range MIN,MAX（MHz，i16 编码）
    // + --vf-domain N（0=GPC）。只做编码域检查，无数值安全 clamp。
    let vf_offset_range: Option<(i16, i16)> = invocation
        .options
        .get("vf-offset-range")
        .and_then(|v| v.first())
        .map(|spec| parse_vf_offset_range(spec))
        .transpose()?;
    let vf_domain: usize = match invocation.options.get("vf-domain").and_then(|v| v.first()) {
        Some(raw) => parse_usize(raw, "--vf-domain")?,
        None => 0,
    };
    // 风扇强制：--fan-max CH[:LEVEL]（level 默认 = 卡自身 100%）。
    let mut fan_force: Vec<(usize, Option<u8>)> = Vec::new();
    for spec in invocation.options.get("fan-max").into_iter().flatten() {
        let (ch, level) = spec
            .split_once(':')
            .map(|(a, b)| (a, Some(b)))
            .unwrap_or((spec, None));
        let ch: usize = ch
            .parse()
            .map_err(|e| CliError::new(format!("--fan-max channel {ch:?}: {e}")))?;
        let level: Option<u8> = match level {
            Some(v) => {
                let n: u16 = v
                    .trim()
                    .parse()
                    .map_err(|e| CliError::new(format!("--fan-max level {v:?}: {e}")))?;
                // 无 clamp（用户裁定）：duty 字节语义由卡/驱动裁。
                Some(n as u8)
            }
            None => None,
        };
        fan_force.push((ch, level));
    }
    // PERF_CF：--perf-cf-target INDEX:RAW、--perf-cf-policy INDEX:ON|OFF。
    let mut perf_cf_targets: Vec<(usize, u32)> = Vec::new();
    for spec in invocation
        .options
        .get("perf-cf-target")
        .into_iter()
        .flatten()
    {
        let (idx, raw) = spec.split_once(':').ok_or_else(|| {
            CliError::new(format!("--perf-cf-target {spec:?}: expected INDEX:RAW"))
        })?;
        let idx: usize = idx
            .parse()
            .map_err(|e| CliError::new(format!("--perf-cf-target index {idx:?}: {e}")))?;
        let raw: u32 = if let Some(hex) = raw.trim().strip_prefix("0x") {
            u32::from_str_radix(hex, 16)
                .map_err(|e| CliError::new(format!("--perf-cf-target raw {raw:?}: {e}")))?
        } else {
            raw.parse()
                .map_err(|e| CliError::new(format!("--perf-cf-target raw {raw:?}: {e}")))?
        };
        perf_cf_targets.push((idx, raw));
    }
    let mut perf_cf_policies: Vec<(usize, bool)> = Vec::new();
    for spec in invocation
        .options
        .get("perf-cf-policy")
        .into_iter()
        .flatten()
    {
        let (idx, state) = spec.split_once(':').ok_or_else(|| {
            CliError::new(format!("--perf-cf-policy {spec:?}: expected INDEX:ON|OFF"))
        })?;
        let idx: usize = idx
            .parse()
            .map_err(|e| CliError::new(format!("--perf-cf-policy index {idx:?}: {e}")))?;
        let active = match state.trim().to_ascii_lowercase().as_str() {
            "on" | "1" | "true" => true,
            "off" | "0" | "false" => false,
            other => {
                return Err(CliError::new(format!(
                    "--perf-cf-policy state {other:?}: expected ON|OFF"
                )));
            }
        };
        perf_cf_policies.push((idx, active));
    }
    // GP100 ladder：--pascal-ladder MHZ。
    let pascal_ladder_mhz: Option<f64> = invocation
        .options
        .get("pascal-ladder")
        .and_then(|v| v.first())
        .map(|v| {
            let mhz: f64 = v
                .trim()
                .parse()
                .map_err(|e| CliError::new(format!("--pascal-ladder {v:?}: {e}")))?;
            // 无 clamp（用户裁定）：编码域检查在 patch fn（u32 fixed-point）。
            Ok::<f64, CliError>(mhz)
        })
        .transpose()?;
    // Turing+/Ampere/Ada ladder：--vp-ladder-max MHZ。
    let vp_ladder_mhz: Option<f64> = invocation
        .options
        .get("vp-ladder-max")
        .and_then(|v| v.first())
        .map(|v| {
            let mhz: f64 = v
                .trim()
                .parse()
                .map_err(|e| CliError::new(format!("--vp-ladder-max {v:?}: {e}")))?;
            // 无 clamp；编码域检查在 plan fn（14-bit MHz）。
            Ok::<f64, CliError>(mhz)
        })
        .transpose()?;
    // 双模：--mode file（默认，vix 整镜像车道）/ --mode patch（mVolt
    // direct patch 车道：romOverride00 通配片段，驱动 init 对内存
    // VBIOS 影像就地改写、免校验）。
    let mode = invocation
        .options
        .get("mode")
        .and_then(|v| v.first())
        .map(String::as_str)
        .unwrap_or("file");
    if mode == "patch" && out_path.is_some() {
        return Err(CliError::new(
            "--out is only valid with --mode file --dry-run (patch-mode fragments are registry values, not a patched image)",
        ));
    }
    let (out, applied_instance) = if mode == "patch" {
        let watts = invocation
            .options
            .get("power-max-w")
            .and_then(|v| v.first())
            .map(|s| {
                s.parse::<f64>()
                    .map_err(|e| CliError::new(format!("--power-max-w: {e}")))
            })
            .transpose()?;
        let ocp = invocation
            .options
            .get("ocp-amps")
            .and_then(|v| v.first())
            .map(|s| {
                s.parse::<f64>()
                    .map_err(|e| CliError::new(format!("--ocp-amps: {e}")))
            })
            .transpose()?;
        let ocp_def = invocation
            .options
            .get("nvvdd-ocp-amps-default")
            .and_then(|v| v.first())
            .map(|s| {
                s.parse::<f64>()
                    .map_err(|e| CliError::new(format!("--nvvdd-ocp-amps-default: {e}")))
            })
            .transpose()?;
        let (power_minimum_mw, power_default_mw, power_policy_override) =
            parse_power_limit_opts(invocation)?;
        let mut raw_patches: Vec<(u32, Vec<u8>)> = Vec::new();
        for spec in invocation.options.get("patch").into_iter().flatten() {
            let (off, hex) = spec.split_once('=').ok_or_else(|| {
                CliError::new(format!(
                    "--patch {spec:?}: expected OFFSET=HEX (e.g. 0x57B2E=98929800)"
                ))
            })?;
            let off = u32::from_str_radix(off.trim_start_matches("0x"), 16)
                .map_err(|e| CliError::new(format!("--patch offset {off:?}: {e}")))?;
            let hex = hex
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>();
            if !hex.len().is_multiple_of(2) || hex.is_empty() || hex.len() > 492 {
                return Err(CliError::new(format!(
                    "--patch {off:#x}: hex must be 2..=492 digits (≤246 bytes)"
                )));
            }
            let mut bytes = Vec::with_capacity(hex.len() / 2);
            for i in (0..hex.len()).step_by(2) {
                bytes.push(u8::from_str_radix(&hex[i..i + 2], 16).map_err(|e| {
                    CliError::new(format!("--patch {off:#x}: bad hex at {i}: {e}"))
                })?);
            }
            raw_patches.push((off, bytes));
        }
        if watts.is_none()
            && power_minimum_mw.is_none()
            && power_default_mw.is_none()
            && power_policy_override.is_none()
            && ocp.is_none()
            && ocp_def.is_none()
            && voltage_walls_mv.is_empty()
            && thermal_temps.is_empty()
            && factory_clock_khz.is_empty()
            && factory_offset_khz.is_empty()
            && factory_flags.is_empty()
            && pascal_p0_limits.is_none()
            && pascal_profile_limits.is_empty()
            && vp_p0_limits.is_none()
            && vp_profile_limits.is_empty()
            && fan_force.is_empty()
            && perf_cf_targets.is_empty()
            && perf_cf_policies.is_empty()
            && pascal_ladder_mhz.is_none()
            && vp_ladder_mhz.is_none()
            && vf_offset_range.is_none()
            && raw_patches.is_empty()
        {
            return Err(CliError::new(
                        "set-vbios-override --mode patch: need --power-max-w / --power-min-w / --power-default / --power-policy / --ocp-amps / --nvvdd-ocp-amps-default / --volt-*-mv / --thermal-temps / --factory-clock / --factory-offset / --factory-flag / --pascal-p0 / --pascal-profile / --vp-p0 / --vp-profile / --fan-max / --perf-cf-target / --perf-cf-policy / --pascal-ladder / --vp-ladder-max / --vf-offset-range / --patch"
                            .to_string(),
                    ));
        }
        let op = SetVbiosDirectPatch {
            power_peak_mw: watts.map(|w| (w * 1000.0).round() as u32),
            power_minimum_mw,
            power_default_mw,
            power_policy_override,
            ocp_milliamps: ocp.map(|a| (a * 1000.0).round() as u32),
            ocp_default_milliamps: ocp_def.map(|a| (a * 1000.0).round() as u32),
            voltage_walls_mv,
            thermal_temps,
            factory_clock_khz,
            factory_offset_khz,
            factory_flags,
            pascal_p0_limits,
            pascal_profile_limits,
            vp_p0_limits,
            vp_profile_limits,
            fan_force,
            perf_cf_targets,
            perf_cf_policies,
            pascal_ladder_mhz,
            vp_ladder_mhz,
            vf_offset_range,
            vf_domain,
            raw_patches,
            overwrite_chain: invocation.options.contains_key("overwrite"),
            dry_run,
        };
        let a = run(target, op)?.output;
        let patches: Vec<Value> = a
            .patches
            .iter()
            .map(|p| {
                json!({
                    "offset": p.offset,
                    "source": p.source,
                    "data_hex": p.data_hex,
                    "old_value_raw": p.old_peak_mw,
                })
            })
            .collect();
        (
            json!({
                "mode": "patch",
                "merge": if invocation.options.contains_key("overwrite") { "overwrite" } else { "append" },
                "instance_id": a.instance_id,
                "description": a.description,
                "fragments_written": a.fragments_written,
                "kept_existing": a.kept_existing,
                "replaced_existing": a.replaced_existing,
                "patches": patches,
                "dry_run": a.dry_run,
                "value_family": "romOverride00..",
                "high_risk": if a.dry_run {
                    "dry run: the romOverride registry chain was NOT written (plan only)".to_string()
                } else {
                    "driver applies fragments in-place to the in-memory VBIOS shadow at init; verify with nvidia-smi -q (Power Limit -> Max) after GPU disable/enable".to_string()
                },
                "restart_hint": a.restart_hint,
            }),
            a.instance_id.clone(),
        )
    } else if mode != "file" {
        return Err(CliError::new(format!(
            "set-vbios-override: unknown --mode {mode:?} (expected file | patch)"
        )));
    } else {
        // --mode file（默认）：vix 整镜像车道。HIGH RISK：管理员 + 驱动
        // 重启才生效；输出回滚路径。
        let watts = invocation
            .options
            .get("power-max-w")
            .and_then(|v| v.first())
            .map(|s| {
                s.parse::<f64>()
                    .map_err(|e| CliError::new(format!("--power-max-w: {e}")))
            })
            .transpose()?;
        let (power_minimum_mw, power_default_mw, power_policy_override) =
            parse_power_limit_opts(invocation)?;
        let image = invocation
            .options
            .get("image")
            .and_then(|v| v.first())
            .map(|path| {
                std::fs::read(path)
                    .map_err(|e| CliError::new(format!("failed to read --image {path:?}: {e}")))
            })
            .transpose()?;
        if watts.is_none()
            && power_minimum_mw.is_none()
            && power_default_mw.is_none()
            && power_policy_override.is_none()
            && image.is_none()
            && voltage_walls_mv.is_empty()
            && thermal_temps.is_empty()
            && factory_clock_khz.is_empty()
            && factory_offset_khz.is_empty()
            && factory_flags.is_empty()
            && pascal_p0_limits.is_none()
            && pascal_profile_limits.is_empty()
            && vp_p0_limits.is_none()
            && vp_profile_limits.is_empty()
            && fan_force.is_empty()
            && perf_cf_targets.is_empty()
            && perf_cf_policies.is_empty()
            && pascal_ladder_mhz.is_none()
            && vp_ladder_mhz.is_none()
            && vf_offset_range.is_none()
        {
            return Err(CliError::new(
                    "set-vbios-override: need --power-max-w / --power-min-w / --power-default / --power-policy / --volt-*-mv / --thermal-temps / --factory-clock / --factory-offset / --factory-flag / --pascal-p0 / --pascal-profile / --vp-p0 / --vp-profile / --fan-max / --perf-cf-target / --perf-cf-policy / --pascal-ladder / --vp-ladder-max / --vf-offset-range (auto-patch the live \
                     image) or --image <file.rom> (externally patched image)"
                        .to_string(),
                ));
        }
        let op = SetVbiosOverride {
            power_peak_mw: watts.map(|w| (w * 1000.0).round() as u32),
            power_minimum_mw,
            power_default_mw,
            power_policy_override,
            image,
            voltage_walls_mv,
            thermal_temps,
            factory_clock_khz,
            factory_offset_khz,
            factory_flags,
            pascal_p0_limits,
            pascal_profile_limits,
            vp_p0_limits,
            vp_profile_limits,
            fan_force,
            perf_cf_targets,
            perf_cf_policies,
            pascal_ladder_mhz,
            vp_ladder_mhz,
            vf_offset_range,
            vf_domain,
            dry_run,
        };
        let mut a = run(target, op)?.output;
        let dry_image = a.image.take();
        if let Some(path) = out_path {
            let bytes = dry_image.as_ref().ok_or_else(|| {
                CliError::new("--out: dry-run image missing from the operation result")
            })?;
            std::fs::write(path, bytes)
                .map_err(|e| CliError::new(format!("failed to write --out {path:?}: {e}")))?;
        }
        let image_sha256 = dry_image
            .as_ref()
            .map(|bytes| nvoc_core::vbios::diff::sha256_hex(bytes));
        let patched: Vec<Value> = a
            .patched_entries
            .iter()
            .map(|p| {
                json!({
                    "index": p.index,
                    "offset": p.offset,
                    "tag": format!("{:#04x}", p.tag),
                    "old_peak_mw": p.old_peak_mw,
                    "new_peak_mw": p.new_peak_mw,
                })
            })
            .collect();
        (
            json!({
            "mode": "file",
            "dry_run": dry_run,
            "out_path": out_path,
            "image_sha256": image_sha256,
            "instance_id": a.instance_id,
            "description": a.description,
            "image_len": a.image_len,
            "cleared_romoverride_fragments": a.cleared_romoverride,
            "patched_power_entries": patched,
            "thermal_patches": a.thermal_patches.iter().map(|p| json!({
                "source": p.source,
                "offset": p.offset,
                "old_raw": p.old_raw,
                "new_raw": p.new_raw,
            })).collect::<Vec<_>>(),
            "surface_patches": a.factory_clock_patches.iter().map(|p| json!({
                "source": p.source,
                "offset": p.offset,
                "offset_hex": format!("{:#x}", p.offset),
                "old_raw": p.old_raw,
                "new_raw": p.new_raw,
                "old_mhz": vbios_surface_patch_mhz(&p.source, p.old_raw),
                "new_mhz": vbios_surface_patch_mhz(&p.source, p.new_raw),
            })).collect::<Vec<_>>(),
            "previous_override_len": a.previous_len,
            "value": "vbios",
            "high_risk": if dry_run {
                "dry run: the registry was NOT written; diff out_path against get-vbios --out / get-vbios-override --dump-dir"
            } else {
                "consumed at the next driver init; verify with nvidia-smi -q (Power Limit -> Max) after restart"
            },
            "restart_hint": a.restart_hint,
            }),
            a.instance_id.clone(),
        )
    };
    // 安全网收尾：reinit → 健康判定 →（failsafe）15 秒按 Y → 回退本次更改。
    #[cfg(not(windows))]
    let _ = dump_dir;
    #[cfg(windows)]
    let mut out = out;
    // 取证快照必须在 safety finish 之前：auto-apply 检测到 code 43
    // 会回退本次写入，回退后注册表里就只剩旧镜像，坏镜像无法再 dump。
    #[cfg(windows)]
    if let Some(dir) = dump_dir
        && !dry_run
    {
        let probe = nvoc_core::GpuTarget::without_backends(nvoc_core::GpuId(0), 0);
        let statuses =
            nvoc_core::operation::run(&probe, nvoc_core::QueryVbiosOverrideStatus)?.output;
        let dumps = dump_vbios_override_adapters(&statuses, dir, false)?;
        out["dump_dir"] = json!(dir);
        out["dumps"] = json!(dumps);
    }
    #[cfg(windows)]
    if let Some((instance_id, old_vbios, old_chain)) = safety_snapshot {
        out["safety"] =
            vbios_safety_finish(&instance_id, old_vbios, old_chain, failsafe, failsafe_secs)?;
        out["instance_id"] = json!(instance_id);
    }
    let _ = &applied_instance;
    Ok(out)
}

pub(super) fn exec_reset_vbios_override(target: &GpuTarget<'_>) -> CliResult<Value> {
    // vix loader 车道清除（幂等）。
    let c = run(target, ClearVbiosOverride)?.output;
    Ok(json!({
        "instance_id": c.instance_id,
        "description": c.description,
        "cleared": c.cleared,
        "restart_hint": c.restart_hint,
    }))
}

/// VBIOS readout provenance attached to get-vbios output. `image_cap` /
/// `requested_image_cap` / `driver_capped` are Windows
/// NvAPI_GPU_GetVbiosImage capacity-rung fields and stay `None` on the Linux
/// sysfs path; `chain` carries per-image offsets/checksum status.
#[derive(Clone, Debug)]
struct VbiosReadoutMeta {
    checksums_ok: bool,
    image_len: usize,
    image_cap: Option<usize>,
    requested_image_cap: Option<usize>,
    driver_capped: Option<bool>,
    warnings: Vec<String>,
    scope: &'static str,
    chain: Vec<Value>,
}

/// Build the Linux get-vbios readout metadata from the sysfs ROM bytes:
/// additive checksum validation of every image in the PCIR/NPDS chain,
/// structural-issue warnings, and an explicit truncation note when only the
/// option-ROM images (legacy+EFI) are present with no NPDS/E0 data image.
/// Also compiled for the cross-platform readout tests.
#[cfg(any(target_os = "linux", test))]
fn linux_vbios_readout_meta(image: &[u8]) -> VbiosReadoutMeta {
    use nvoc_core::vbios::image_chain::{ImageKind, checksum_images, scan_images};
    let (_pci, _ext, issues) = scan_images(image);
    let chain = checksum_images(image);
    let mut warnings: Vec<String> = Vec::new();
    if !issues.is_empty() {
        let codes: Vec<String> = issues
            .iter()
            .map(|i| format!("{}@{:#x}", i.code_name(), i.offset))
            .collect();
        warnings.push(format!(
            "image chain structural issue(s): {}",
            codes.join(", ")
        ));
    }
    let mut chain_json = Vec::with_capacity(chain.len());
    let mut bad_checks: Vec<String> = Vec::new();
    for im in &chain {
        let checksum_ok = im.end <= image.len()
            && im.start < im.end
            && image[im.start..im.end]
                .iter()
                .fold(0u8, |acc, &b| acc.wrapping_add(b))
                == 0;
        if !checksum_ok {
            bad_checks.push(format!("{:#x}..{:#x}", im.start, im.end));
        }
        chain_json.push(json!({
            "start": im.start,
            "end": im.end,
            "kind": if matches!(im.kind, ImageKind::Pcir) { "PCIR" } else { "NPDS" },
            "image_type": im.image_type,
            "vendor": format!("0x{:04x}", im.vendor),
            "device": format!("0x{:04x}", im.device),
            "last": im.last,
            "checksum_ok": checksum_ok,
        }));
    }
    if chain.is_empty() {
        warnings.push("no PCIR/NPDS images found in sysfs ROM read".to_string());
    }
    if !bad_checks.is_empty() {
        warnings.push(format!(
            "additive checksum invalid for image(s) at {}",
            bad_checks.join(", ")
        ));
    }
    let has_npds = chain.iter().any(|im| matches!(im.kind, ImageKind::Npds));
    if !chain.is_empty() && !has_npds {
        warnings.push(
            "sysfs PCI ROM exposes option-ROM images only (legacy+EFI PCIR); no NPDS/E0 data image follows — this is a partial option ROM, not a full flash dump"
                .to_string(),
        );
    }
    let checksums_ok = !chain.is_empty() && issues.is_empty() && bad_checks.is_empty();
    VbiosReadoutMeta {
        checksums_ok,
        image_len: image.len(),
        image_cap: None,
        requested_image_cap: None,
        driver_capped: None,
        warnings,
        scope: "linux_sysfs_pci_rom",
        chain: chain_json,
    }
}

pub(super) fn exec_get_vbios(target: &GpuTarget<'_>, invocation: &Invocation) -> CliResult<Value> {
    // NvAPI_GPU_GetVbiosImage routes through the WDDM/TCC kernel
    // escape 0x0700003E on Windows. On Linux the RM has NO
    // implementation for it (libnvidia-api carries the QI but the
    // control behind it is not implemented in GSP-RM) — the image
    // comes from pci-sysfs instead (root; the same dump channel
    // set-vbios-payload uses).
    //
    // On Linux read the sysfs ROM FIRST: cards without a ROM BAR (e.g. H200
    // SXM, where /sys/bus/pci/devices/.../rom does not exist) must return the
    // clean no-option-ROM error without first touching the private/unwrapped
    // VBIOS metadata getters (OemInfo/MxmVersion/StatusString) and SecurityInfo.
    #[cfg(target_os = "linux")]
    let (image, readout_meta, linux_bdf): (Vec<u8>, Option<VbiosReadoutMeta>, Option<String>) = {
        let (image, bdf) = crate::linux_vbios_lane::read_sysfs_vbios_image(target)?;
        let meta = linux_vbios_readout_meta(&image);
        (image, Some(meta), Some(bdf))
    };
    let security_info = run(target, QueryVbiosSecurityInfo).ok().map(|r| r.output);
    let security_flags = security_info.as_ref().map(|s| s.flags);
    let oem_info = run(target, QueryVbiosOemInfo).ok().map(|r| r.output);
    let mxm_version = run(target, QueryVbiosMxmVersion).ok().map(|r| r.output);
    let status_string_raw = run(target, QueryVbiosStatusString).ok().map(|r| r.output);
    let status_sentinel = status_string_raw
        .as_deref()
        .is_some_and(vbios_status_string_is_sentinel);
    let status_string = status_string_raw.clone().filter(|_| !status_sentinel);
    let attach_vbios_meta = |value: &mut Value| {
        if let Some(obj) = value.as_object_mut() {
            obj.insert(
                "security_flags".into(),
                json!(security_flags.map(|f| format!("{:#010x}", f))),
            );
            obj.insert(
                "security_decoded".into(),
                match &security_info {
                    Some(s) => json!({
                        "layout_version": s.layout_version,
                        "status": s.status,
                        "mode": s.mode,
                        "day": s.day,
                        "month": s.month,
                        "year": s.year,
                        "date": s.date_string(),
                        "second_day": s.second_day,
                        "second_month": s.second_month,
                        "second_year": s.second_year,
                        "second_date": s.second_date_string(),
                        "esc_data_oem_info": s.esc_data_oem_info,
                        "subcmd11_low16": s.subcmd11_low16,
                        "aux_24_word": s.aux_24_word,
                    }),
                    None => Value::Null,
                },
            );
            obj.insert("status_string".into(), json!(status_string));
            obj.insert("status_string_raw".into(), json!(status_string_raw));
            obj.insert(
                "oem_info".into(),
                match &oem_info {
                    Some(o) => json!({
                        "slot0": o.slot0,
                        "slot2": o.slot2,
                        "slot3": o.slot3,
                    }),
                    None => Value::Null,
                },
            );
            obj.insert("mxm_version".into(), json!(mxm_version));
            obj.insert(
                "status_string_known_sentinel".into(),
                json!(status_sentinel),
            );
            if status_sentinel {
                obj.insert(
                            "status_string_note".into(),
                            json!(
                                "GetVbiosStatusString handler switches on its first argument as a VBIOS status enum; passing the GPU handle hits the default \"Unexpected value \" sentinel (621.40 API contract/implementation quirk)"
                            ),
                        );
            }
        }
    };
    // Brief output by default (version, size, BIT location); --dump
    // prints the full structural dump (BIT token table + Fermi-model
    // raw blocks); --out <file> writes the raw image.
    #[cfg(not(target_os = "linux"))]
    let (image, readout_meta, linux_bdf): (Vec<u8>, Option<VbiosReadoutMeta>, Option<String>) = {
        let readout = run(target, QueryVbiosImage)?.output;
        let meta = VbiosReadoutMeta {
            checksums_ok: readout.checksums_ok,
            image_len: readout.image_len,
            image_cap: Some(readout.cap),
            requested_image_cap: Some(readout.requested_cap),
            driver_capped: Some(readout.driver_capped),
            warnings: readout.warnings,
            scope: "windows_nvapi",
            chain: Vec::new(),
        };
        (readout.bytes, Some(meta), None)
    };
    let attach_readout = |value: &mut Value| {
        if let Some(meta) = &readout_meta
            && let Some(obj) = value.as_object_mut()
        {
            obj.insert("checksums_ok".to_string(), json!(meta.checksums_ok));
            obj.insert("image_len".to_string(), json!(meta.image_len));
            obj.insert("image_cap".to_string(), json!(meta.image_cap));
            obj.insert(
                "requested_image_cap".to_string(),
                json!(meta.requested_image_cap),
            );
            obj.insert("driver_capped".to_string(), json!(meta.driver_capped));
            obj.insert("image_readout_scope".to_string(), json!(meta.scope));
            if !meta.chain.is_empty() {
                obj.insert("image_chain".to_string(), Value::Array(meta.chain.clone()));
            }
            if meta.scope == "linux_sysfs_pci_rom" {
                obj.insert(
                    "image_cap_note".to_string(),
                    json!(
                        "image_cap/requested_image_cap/driver_capped are Windows NvAPI_GPU_GetVbiosImage capacity-rung fields; null on the Linux sysfs ROM path"
                    ),
                );
            }
            merge_vbios_readout_warnings(value, &meta.warnings);
        }
    };
    // --verbose 合并了退役的 --enable-detail-parser /
    // --maxwell-vftable-decode（Boost 2.0 阶梯现为 detail 输出的一节）。
    let detail = invocation.options.contains_key("verbose");
    match invocation.options.get("out").and_then(|v| v.first()) {
        Some(path) => {
            std::fs::write(path, &image)
                .map_err(|e| CliError::new(format!("failed to write --output {path:?}: {e}")))?;
            let mut value = json!({
                "size": image.len(),
                "path": path,
                "source": linux_bdf.as_ref().map_or("nvapi", |_| "sysfs-rom"),
                "bdf": linux_bdf,
                "bit_offset": find_bit_signature(&image),
            });
            attach_vbios_meta(&mut value);
            attach_readout(&mut value);
            if detail {
                value["detail"] = decode_vbios_detail(&image)?;
            }
            Ok(value)
        }
        None => {
            if detail {
                let mut value = decode_vbios_detail(&image)?;
                attach_vbios_meta(&mut value);
                attach_readout(&mut value);
                return Ok(value);
            }
            let version = run(target, QueryVbiosVersion).ok().map(|r| r.output);
            let dump = invocation.options.contains_key("dump");
            if dump {
                let bit_summary = vbios::parse_bit(&image).ok();
                let fermi_model = bit_summary
                    .as_ref()
                    .map(|s| vbios::parse_fermi_model(&image, s));
                let mut value = json!({
                    "version": version,
                    "size": image.len(),
                    "boot_magic": format!("{:02x} {:02x}", image[0], image[1]),
                    "bit": bit_summary.as_ref().map(|s| s.to_json()),
                    "fermi_model": fermi_model,
                });
                attach_vbios_meta(&mut value);
                attach_readout(&mut value);
                Ok(value)
            } else {
                // brief: version, size, BIT offset + token count, perf
                // layout byte — everything else needs --dump
                let bit = vbios::parse_bit(&image).ok();
                let perf_layout = bit
                    .as_ref()
                    .and_then(|s| s.token_raw(&image, 'P'))
                    .and_then(|raw| vbios::perf_layout_byte(&image, raw));
                let mut value = json!({
                    "version": version,
                    "size": image.len(),
                    "bit_offset": bit.as_ref().map(|s| s.bit_offset),
                    "bit_tokens": bit.as_ref().map(|s| s.tokens.len()),
                    "perf_table_layout": perf_layout.map(|b| format!("{:#04x}", b)),
                });
                attach_vbios_meta(&mut value);
                attach_readout(&mut value);
                Ok(value)
            }
        }
    }
}

/// Pure FreqsEnum sweep selector ceiling. `None` means the sweep must be
/// skipped (fail-closed on unverified Hopper/unknown/unreadable architecture)
/// unless the caller explicitly opted in via `NVOC_FREQ_ENUM_SWEEP`.
pub(super) fn freqs_enum_sweep_max(blocked: bool, override_max: Option<u8>) -> Option<u8> {
    match override_max {
        Some(max) => Some(max.min(31)),
        None if blocked => None,
        None => Some(9),
    }
}

pub(super) fn exec_get_private_freq_domain_status(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // with a domain argument: direct-first safe MEASURE_FREQ (0x527FC458,
    // RM 0x20809006), then (only where the architecture guard permits)
    // the detailed counter-based measure with raw second-sample forensics.
    if let Some(pos) = invocation.positionals.first() {
        let domain_bit = parse_clk_domain(pos)?;
        let direct = run(target, QueryNvapiClkDomainFreqDirect { domain_bit })?
            .output
            .filter(|d| d.freq_khz > 0);
        if let Some(d) = direct {
            nvoc_core::clear_status_error();
            return Ok(json!({
                "supported": true,
                "source": "direct_measure",
                "domain_bit": domain_bit,
                "domain": format!("{:?}", d.domain),
                "freq_khz": d.freq_khz,
                "freq_mhz": (f64::from(d.freq_khz) * 1000.0).round() / 1_000_000.0,
                "mem_scale_divisor": d.mem_scale_divisor,
            }));
        }
        // Direct path yielded nothing. Never enter the counter-based detail
        // read when nvapi-rs marks the counter MEASURE family blocked
        // (GB10/SoC, unverified Hopper/GH100, unknown/unreadable arch).
        let counter_blocked = run(target, QueryNvapiCounterMeasureBlocked)
            .map(|r| r.output)
            .unwrap_or(true);
        if counter_blocked {
            nvoc_core::clear_status_error();
            let arch = run(target, QueryNvapiArchInfo)
                .ok()
                .map(|r| format!("{:?}", r.output.arch))
                .unwrap_or_else(|| "unreadable architecture".to_string());
            return Ok(json!({
                "supported": false,
                "domain_bit": domain_bit,
                "source": "blocked",
                "reason": format!(
                    "direct MEASURE_FREQ (0x527FC458, RM 0x20809006) returned no frequency \
                     for this domain and the counter-based MEASURE_FREQ detail \
                     (0xFB8F61EC, RM 0x20809018) is intentionally blocked on {arch} \
                     (GB10/SoC PMU halt hazard, unverified Hopper/GH100, or unknown/ \
                     unreadable architecture); refusing the counter read"
                ),
            }));
        }
        let detail = run(target, QueryNvapiClkDomainFreqDetail { domain_bit })?.output;
        return Ok(match detail {
            Some(d) => json!({
                "domain_bit": domain_bit,
                "domain": format!("{:?}", d.domain),
                "freq_mhz": (d.freq_mhz * 1000.0).round() / 1000.0,
                // 1 = V1 magic 0x10020 (u32 counter), 2 = V2 0x20020 (u64)
                "protocol": d.protocol,
                // raw second-sample values
                "counter": d.counter,
                "timestamp_ns": d.timestamp_ns,
                "extra": d.extra,
            }),
            None => {
                let gpu_type = run(target, QueryGpuInfo)
                    .ok()
                    .and_then(|r| fetch_gpu_type(&r.output).ok())
                    .unwrap_or(nvoc_core::GpuType::Unknown);
                // QueryGpuInfo soft-probes missing surfaces; clear the
                // shared ledger so annotate_last_error cannot stamp an
                // unrelated error onto this explained refusal.
                nvoc_core::clear_status_error();
                let reason = if gpu_type == nvoc_core::GpuType::Gb10Soc {
                    "counter-based MEASURE_FREQ detail (RM 0x20809018) is intentionally \
                             blocked on GB10/GB20B because it halts the PMU (host-reset hazard); \
                             use the no-argument path, which measures via the safe direct \
                             MEASURE_FREQ (RM 0x20809006)"
                } else {
                    "driver refused the counter-based MEASURE_FREQ detail read for this \
                             domain (RM 0x20809018; not measurable or unsupported); the \
                             no-argument path measures via direct MEASURE_FREQ (RM 0x20809006) first \
                             and only falls back to per-domain V1/V2 counter reads if direct yields nothing"
                };
                json!({
                    "supported": false,
                    "domain_bit": domain_bit,
                    "reason": reason,
                })
            }
        });
    }
    // no argument: measure EVERY controllable domain.
    //
    // THREE bit universes, three tables (see parse_clk_domain_table):
    // GET_CONTROL records (0=Gpc 1=Xbar 2=Mem 3=Sys 4=Hub 5=Msd
    // 7=Disp 8=PcieGen 9=Host) are NOT the CLK_MEASURE_FREQ universe
    // (0=Gpc 1=Xbar 2=Sys 3=Hub 4=M 5=Host 6=Disp 7=Hotclk 8=Pclk0
    // 9=Pclk1 21=Msd). Feeding record bits straight in asked the
    // driver for Hotclk/Pclk0/Pclk1 and mis-mapped mem/sys/hub/msd/
    // disp — live T10: RM stall + ERR! while the same per-domain
    // calls are safe. Translate explicitly.
    let record_bits = run(target, QueryNvapiClkDomains)?
        .output
        .map(|c| c.entries.iter().map(|e| e.bit).collect::<Vec<u32>>())
        .unwrap_or_default();
    let domains: Vec<u32> = record_bits
        .iter()
        .filter_map(|&bit| nvoc_core::clk_domain_record_bit_to_measure_domain(bit))
        .collect();
    // Direct one-call MEASURE_FREQ pre-pass (ID 0x527FC458, stamp
    // 0x1000C, RM 0x20809006; read-only, safe on GB10/SoC):
    // - The multi-entry V3 counter batch is disabled/removed from
    //   nvapi-rs: its handler has no arch gate, forwards raw per-entry
    //   domains to RM 0x20809018 and is tied to RM stalls/TDRs
    //   (621.40 Ada rejects domain>=3 with -1 and poisons later
    //   in-process measure calls with -104).
    // - On GB10 this is the mandated safe path and leaves RM
    //   0x20809018 untouched.
    let mut direct_freqs: Vec<Value> = Vec::new();
    let mut direct_bits: Vec<u32> = Vec::new();
    for &bit in &domains {
        let direct = run(target, QueryNvapiClkDomainFreqDirect { domain_bit: bit })
            .ok()
            .and_then(|report| report.output)
            .filter(|d| d.freq_khz > 0);
        if let Some(d) = direct {
            direct_bits.push(bit);
            direct_freqs.push(json!({
                "domain_bit": bit,
                "domain": format!("{:?}", d.domain),
                "freq_mhz": (d.freq_khz as f64).round() / 1000.0,
            }));
        }
    }
    nvoc_core::clear_status_error();
    // Only invoke the legacy per-domain V1/V2 counter fallback wrapper when
    // direct yielded nothing (unsupported on this GPU) AND the architecture
    // guard permits the counter MEASURE family. GB10/SoC, Hopper/GH100 and
    // unknown/unreadable architectures must return the same explicit
    // `source:"blocked"` refusal as the positional path — never call the
    // batch wrapper or report a generic "returned none" reason.
    let mut counter_blocked_reason: Option<String> = None;
    let freqs = if direct_freqs.is_empty() && !domains.is_empty() {
        let counter_blocked = run(target, QueryNvapiCounterMeasureBlocked)
            .map(|r| r.output)
            .unwrap_or(true);
        if counter_blocked {
            nvoc_core::clear_status_error();
            let arch = run(target, QueryNvapiArchInfo)
                .ok()
                .map(|r| format!("{:?}", r.output.arch))
                .unwrap_or_else(|| "unreadable architecture".to_string());
            counter_blocked_reason = Some(format!(
                "direct MEASURE_FREQ (0x527FC458, RM 0x20809006) returned no frequency for any \
                 domain and the counter-based MEASURE_FREQ batch/per-domain fallback \
                 (0xFB8F61EC, RM 0x20809018) is intentionally blocked on {arch} (GB10/SoC PMU \
                 halt hazard, unverified Hopper/GH100, or unknown/unreadable architecture); \
                 refusing the counter read"
            ));
            None
        } else {
            run(
                target,
                QueryNvapiClkDomainFreqsBatch {
                    domains: domains.clone(),
                },
            )?
            .output
        }
    } else {
        None
    };
    // Legal-frequency enumeration (FreqsEnum 0x40BDDB36, RM 0x2080901a,
    // MHz): ≤7 points = pstate-bin table; ≥8 points = full legal range.
    // Selector sweeps are unverified on GB10/SoC, Hopper/GH100 (first-live
    // H100; the 580 shim handler 0x37af0 does not validate selectors) and
    // unknown or unreadable architectures, so fail closed by default. The
    // legacy 0..=9 sweep only runs on architectures with prior live coverage;
    // NVOC_FREQ_ENUM_SWEEP=<max> / NVOC_ALLOW_FREQS_ENUM=1 are the explicit
    // bisection opt-ins (sweep ceiling at most 31).
    let override_max = std::env::var("NVOC_FREQ_ENUM_SWEEP")
        .ok()
        .and_then(|raw| raw.parse::<u8>().ok());
    let enum_blocked = run(target, QueryNvapiFreqsEnumBlocked)
        .map(|r| r.output)
        .unwrap_or(true);
    let sweep_max = freqs_enum_sweep_max(enum_blocked, override_max);
    let mut freq_ranges_note: Option<String> = None;
    let freq_ranges: Vec<Value> = match sweep_max {
        None => {
            freq_ranges_note = Some(
                "FreqsEnum sweep (0x40BDDB36, RM 0x2080901a) skipped: architecture gate is \
                 fail-closed for GB10/SoC, unverified Hopper/GH100, unknown or unreadable \
                 architectures; set NVOC_FREQ_ENUM_SWEEP=<max> or NVOC_ALLOW_FREQS_ENUM=1 \
                 for an explicit bisection opt-in"
                    .to_string(),
            );
            Vec::new()
        }
        Some(sweep_max) => (0u8..=sweep_max)
            .filter_map(|sel| {
                match run(target, QueryNvapiClkDomainFreqsEnum { selector: sel }) {
                    Ok(report) => {
                        let fe = report.output?;
                        let pts = &fe.freqs_mhz;
                        let domain = freqs_enum_selector_name(sel);
                        if pts.len() >= 8 {
                            // uniform-step range: report min/max/step; a
                            // non-uniform grid degrades to the full table
                            let step = pts[1].saturating_sub(pts[0]);
                            let uniform = pts.windows(2).all(|w| w[1] - w[0] == step);
                            Some(json!({
                                "selector": sel,
                                "domain": domain,
                                "kind": "freq_range",
                                "min_mhz": pts.first(),
                                "max_mhz": pts.last(),
                                "step_mhz": if uniform { Some(step) } else { None },
                                "points": pts.len(),
                            }))
                        } else {
                            Some(json!({
                                "selector": sel,
                                "domain": domain,
                                "kind": "pstate_bins",
                                "points_mhz": pts,
                            }))
                        }
                    }
                    _ => None,
                }
            })
            .collect(),
    };
    // The direct pass, FreqsEnum sweep, and batch fallback may leave
    // an unrelated shared status error behind; clear it so the
    // explained supported:false refusal (or measured result) does not
    // inherit a stale last_error from an optional enrichment read.
    nvoc_core::clear_status_error();
    let mut value = if domains.is_empty() {
        json!({
            "supported": false,
            "freqs": [],
            "skipped_unreadable": [],
            "freq_ranges": freq_ranges,
            "reason": "no controllable clock domains mapped to the \
                       MEASURE_FREQ universe; nothing to measure",
        })
    } else if !direct_freqs.is_empty() {
        let direct_skipped: Vec<String> = domains
            .iter()
            .filter(|b| !direct_bits.contains(b))
            .map(|b| format!("{}(bit {b})", parse_clk_domain_name(*b)))
            .collect();
        json!({
            "supported": true,
            "source": "direct_measure",
            "freqs": direct_freqs,
            "skipped_unreadable": direct_skipped,
            "freq_ranges": freq_ranges,
            "reason": "measured via direct MEASURE_FREQ (0x527FC458, \
                       RM 0x20809006); counter batch not needed",
        })
    } else {
        let skipped_all: Vec<String> = domains
            .iter()
            .map(|b| format!("{}(bit {b})", parse_clk_domain_name(*b)))
            .collect();
        if let Some(reason) = counter_blocked_reason {
            json!({
                "supported": false,
                "freqs": [],
                "skipped_unreadable": skipped_all,
                "freq_ranges": freq_ranges,
                "source": "blocked",
                "reason": reason,
            })
        } else {
            match freqs {
                Some(fs) => {
                    // readability census: requested domains that don't
                    // come back were skipped by the per-domain fallback
                    // (the driver refuses their measure — e.g. Pascal
                    // gpc/xbar)
                    let returned: Vec<u32> = fs.iter().map(|f| f.domain as u32).collect();
                    let skipped: Vec<String> = domains
                        .iter()
                        .filter(|b| !returned.contains(b))
                        .map(|b| format!("{}(bit {b})", parse_clk_domain_name(*b)))
                        .collect();
                    if fs.is_empty() || skipped.len() == domains.len() {
                        json!({
                            "supported": false,
                            "freqs": [],
                            "skipped_unreadable": skipped,
                            "freq_ranges": freq_ranges,
                            "reason": "MEASURE_FREQ returned no frequencies: direct \
                                       MEASURE_FREQ yielded none and the counter-based \
                                       batch/per-domain reads returned none",
                        })
                    } else {
                        json!({
                            "freqs": fs.iter().map(|f| json!({
                                "domain_bit": f.domain as u32,
                                "domain": format!("{:?}", f.domain),
                                "freq_mhz": (f.freq_mhz * 1000.0).round() / 1000.0,
                            })).collect::<Vec<_>>(),
                            "skipped_unreadable": skipped,
                            "freq_ranges": freq_ranges,
                        })
                    }
                }
                None => json!({
                    "supported": false,
                    "freqs": [],
                    "skipped_unreadable": skipped_all,
                    "freq_ranges": freq_ranges,
                    "reason": "MEASURE_FREQ returned no frequencies: direct MEASURE_FREQ \
                               yielded none and the counter batch returned no result",
                }),
            }
        }
    };
    if let Some(note) = freq_ranges_note
        && let Some(map) = value.as_object_mut()
    {
        map.insert("freq_ranges_note".to_string(), json!(note));
    }
    Ok(value)
}

pub(super) fn exec_set_private_vftable_point_offset(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // DANGEROUS V/F curve write via private SetControl 0xFEC00D04.
    //
    // VALUE semantics:
    //   --freq-mode: mode 0, VALUE is a kHz frequency offset (200000 = +200 MHz)
    //   --raw:       mode 1, VALUE is the raw f-offset control value
    //   default:     mode 1, VALUE is a MHz target — translated to a raw
    //                f-offset control value via the universal g(def) prior
    //                (effect_mhz = C(def)*(delta-D0)) using this point's
    //                default frequency + domain class from get-clk-vf-points.
    let bank = parse_usize(&invocation.positionals[0], "bank")?;
    let idx = parse_usize(&invocation.positionals[1], "index")?;
    let value: i32 = invocation.positionals[2]
        .trim()
        .parse()
        .map_err(|e| CliError::new(format!("invalid VALUE: {e}")))?;
    let raw_flag = option_bool(invocation, "raw", false)?;
    let raw_converted = option_bool(invocation, "raw-converted", false)?;
    if raw_flag && raw_converted {
        return Err(CliError::new(
            "--raw and --raw-converted are mutually exclusive",
        ));
    }
    // default (no flag) = freq_mode, same as public VFP but reaches
    // xbar/msd; --freq-mode is the explicit alias of the default.
    let freq_mode = !raw_flag && !raw_converted;
    let unsafe_flag = option_bool(invocation, "unsafe", false)?;
    // Pascal 2× axis: freq-mode writes the real kHz ×2; --raw is the
    // one mode that stays verbatim (raw semantics are raw semantics).
    let pascal_2x = pascal_private_2x_axis(target);
    let axis_scale: i32 = if pascal_2x && freq_mode { 2 } else { 1 };

    // Server Pascal dual-plane (80+80): the default/--freq-mode write
    // is PAIRED — both planes converge to the same raw value in the
    // invariant-safe order (raises: plane A first; lowers: plane B
    // first). --unsafe restores the legacy single-plane write (the
    // addressed plane only) for per-plane freedom.
    if freq_mode && bank == 0 && !unsafe_flag && nvoc_core::is_server_pascal_dual_plane(target)? {
        // the user may address either plane; the controller
        // coordinates are plane A (index − 80 for B-plane inputs)
        let a_idx = if idx >= 80 { idx - 80 } else { idx };
        let report = nvoc_core::set_private_vf_oc_offset(
            target,
            0,
            a_idx,
            1,
            value.saturating_mul(axis_scale) as u32,
        )?;
        return Ok(pair_report_json(
            &report,
            value,
            axis_scale,
            json!({"bank": bank, "index": idx}),
        ));
    }

    let (mode_label, raw_value, translated_mhz) = if freq_mode {
        (
            "freq_offset",
            value.saturating_mul(axis_scale),
            Some(value as f64 / 1000.0),
        )
    } else if raw_flag {
        ("raw_f_offset_control", value, None)
    } else {
        // --raw-converted: translate MHz target -> raw f-offset via
        // g(def). On the Pascal 2× axis the effect slope halves (the
        // D0 zero-point is axis-invariant), so the lift target is
        // doubled INTO the translation — the written control word is
        // what an unfixed run would compute for 2× the MHz input.
        let vfp = run(target, QueryNvapiClkVfPoints::default())?.output;
        let point = vfp
                    .as_ref()
                    .and_then(|v| v.points.iter().find(|p| p.bank as usize == bank && p.index as usize == idx))
                    .ok_or_else(|| CliError::new("could not read default frequency for this point — pass --raw to write a raw control value"))?;
        let def = point.freq_default_mhz as u32;
        if def == 0 {
            return Err(CliError::new(
                "default frequency is 0 for this point — pass --raw to write a raw control value",
            ));
        }
        let class = match vfp.as_ref().and_then(|v| {
            v.segments
                .iter()
                .find(|s| {
                    s.bank as usize == bank
                        && idx >= s.start_index as usize
                        && idx <= s.end_index as usize
                })
                .map(|s| s.domain_hint)
        }) {
            Some(nvoc_core::ClkVfDomainHint::Xbar) | Some(nvoc_core::ClkVfDomainHint::Msd) => {
                nvoc_core::ClkVfDomainClass::Fabric
            }
            _ => nvoc_core::ClkVfDomainClass::Graphics,
        };
        let delta =
            nvoc_core::clk_vf_delta_for_target(def, value as f64 * axis_scale as f64, class)
                .ok_or_else(|| {
                    CliError::new(format!("no g(def) prior for def={def} MHz — pass --raw"))
                })?;
        ("raw_f_offset_control", delta, Some(value as f64))
    };

    let out = run(
        target,
        SetNvapiVfpPointPrivate {
            bank,
            idx,
            freq_mode,
            value: raw_value as u32,
        },
    )?
    .output;
    let pairing_warning = if unsafe_flag && freq_mode && bank == 0 {
        nvoc_core::is_server_pascal_dual_plane(target)
            .unwrap_or(false)
            .then(unsafe_pairing_warning)
    } else {
        None
    };
    Ok(match out {
        Some(retained) => json!({
            "applied": true,
            "bank": bank,
            "index": idx,
            "mode": mode_label,
            // written raw control word (= VALUE ×2 on the Pascal 2×
            // axis; = VALUE verbatim elsewhere / under --raw)
            "value": raw_value,
            "pascal_2x_write": pascal_2x && freq_mode,
            "unit": translated_mhz.map(|m| format!("{:.0} MHz", m)).unwrap_or_else(|| "raw".to_string()),
            "retained": retained,
            "warning": (freq_mode && raw_value < 0)
                .then(negative_mode0_offset_warning),
            "pairing_warning": pairing_warning,
        }),
        None => json!({"supported": false}),
    })
}

pub(super) fn exec_set_private_vftable_range_offset(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let bank = parse_usize(&invocation.positionals[0], "bank")?;
    let start = parse_usize(&invocation.positionals[1], "start")?;
    let end = parse_usize(&invocation.positionals[2], "end")?;
    if start > end {
        return Err(CliError::new("start must be <= end"));
    }
    let val: i32 = invocation.positionals[3]
        .trim()
        .parse()
        .map_err(|e| CliError::new(format!("invalid VALUE: {e}")))?;
    let raw_flag = option_bool(invocation, "raw", false)?;
    let raw_converted = option_bool(invocation, "raw-converted", false)?;
    if raw_flag && raw_converted {
        return Err(CliError::new(
            "--raw and --raw-converted are mutually exclusive",
        ));
    }
    let freq_mode = !raw_flag && !raw_converted;
    // Pascal 2× axis applies to the mode-0 kHz field ONLY (live A/B:
    // mode-0 raw 129300 ↔ 64.65 MHz real; mode-1 g(def) translation
    // is 1:1 on Pascal — a doubled target lifted #30 by 215 MHz for
    // an input of 100). So: freq-mode writes VALUE ×2; --raw-converted
    // translates the MHz lift verbatim; --raw stays verbatim.
    let pascal_2x = pascal_private_2x_axis(target);
    let axis_scale: i32 = if pascal_2x && freq_mode { 2 } else { 1 };

    let unsafe_flag = option_bool(invocation, "unsafe", false)?;
    // Server Pascal dual-plane (80+80): the default/--freq-mode range
    // write is PAIRED — both planes converge to the same raw value in
    // the invariant-safe order. A range may address either plane
    // (105-115 maps to its 25-35 counterpart); a range crossing the
    // 79/80 boundary has no coherent counterpart and is refused.
    // --unsafe restores the legacy single-plane loop.
    if freq_mode && bank == 0 && !unsafe_flag && nvoc_core::is_server_pascal_dual_plane(target)? {
        let count = end - start + 1;
        let (a_start, addressed) = if end < 80 {
            (start, json!({"bank": bank, "start": start, "end": end}))
        } else if start >= 80 {
            (
                start - 80,
                json!({"bank": bank, "start": start, "end": end}),
            )
        } else {
            return Err(CliError::new(
                "range crosses the plane boundary (index 79/80) — split it into one \
                         range per plane, or pass --unsafe for a single-plane write",
            ));
        };
        let report = nvoc_core::set_private_vf_oc_offset(
            target,
            0,
            a_start,
            count,
            val.saturating_mul(axis_scale) as u32,
        )?;
        return Ok(pair_report_json(&report, val, axis_scale, addressed));
    }

    if freq_mode {
        // mode 0 kHz offset: the batch range method only writes mode 1,
        // so loop the single-point setter (verified safe). One RMW per
        // point — slower than a single SET but correct for mode 0.
        // The setter readback-verifies; if the driver silently rejects
        // (e.g. CMP 170HX doesn't support mode 0), hi returns Ok(None)
        // — surface that as "not supported" instead of "applied".
        for idx in start..=end {
            let out = run(
                target,
                SetNvapiVfpPointPrivate {
                    bank,
                    idx,
                    freq_mode: true,
                    value: val.saturating_mul(axis_scale) as u32,
                },
            )?
            .output;
            if out.is_none() {
                return Ok(json!({"supported": false}));
            }
        }
        Ok(json!({
            "applied": true,
            "bank": bank,
            "start": start,
            "end": end,
            "mode": "freq_offset",
            "value": val,
            // written raw control word (= VALUE ×2 on the Pascal 2×
            // axis; = VALUE verbatim elsewhere)
            "written_value": val.saturating_mul(axis_scale),
            "pascal_2x_write": axis_scale == 2,
            "unit": "kHz",
            "points_written": end - start + 1,
            "warning": (val < 0).then(negative_mode0_offset_warning),
            "pairing_warning": (unsafe_flag && bank == 0)
                .then(|| {
                    nvoc_core::is_server_pascal_dual_plane(target)
                        .unwrap_or(false)
                        .then(unsafe_pairing_warning)
                })
                .flatten(),
        }))
    } else if raw_flag {
        // mode 1: same raw control word on every point
        let out = run(
            target,
            SetNvapiVfpRangePrivate {
                bank,
                start,
                end,
                delta_mhz: val as i16,
            },
        )?
        .output;
        Ok(match out {
            Some(()) => json!({
                "applied": true,
                "bank": bank,
                "start": start,
                "end": end,
                "mode": "raw_f_offset_control",
                "value": val,
                "unit": "raw",
                "points_written": end - start + 1,
            }),
            None => json!({"supported": false}),
        })
    } else {
        // --raw-converted: translate the MHz target per-point via g(def)
        let vfp = run(target, QueryNvapiClkVfPoints::default())?.output;
        let vfp = vfp
            .as_ref()
            .ok_or_else(|| CliError::new("could not read V/F points — pass --raw"))?;
        let class_for = |idx: usize| -> nvoc_core::ClkVfDomainClass {
            match vfp
                .segments
                .iter()
                .find(|s| {
                    s.bank as usize == bank
                        && idx >= s.start_index as usize
                        && idx <= s.end_index as usize
                })
                .map(|s| s.domain_hint)
            {
                Some(nvoc_core::ClkVfDomainHint::Xbar) | Some(nvoc_core::ClkVfDomainHint::Msd) => {
                    nvoc_core::ClkVfDomainClass::Fabric
                }
                _ => nvoc_core::ClkVfDomainClass::Graphics,
            }
        };
        let mut deltas: Vec<i16> = Vec::with_capacity(end - start + 1);
        for idx in start..=end {
            let point = vfp
                .points
                .iter()
                .find(|p| p.bank as usize == bank && p.index as usize == idx)
                .ok_or_else(|| CliError::new(format!("point {idx} not present — pass --raw")))?;
            let def = point.freq_default_mhz as u32;
            if def == 0 {
                return Err(CliError::new(format!(
                    "point {idx} default frequency is 0 — pass --raw"
                )));
            }
            let delta = nvoc_core::clk_vf_delta_for_target(def, val as f64, class_for(idx))
                .ok_or_else(|| {
                    CliError::new(format!(
                        "no g(def) prior for point {idx} def={def} — pass --raw"
                    ))
                })?;
            deltas.push(delta.clamp(-1000, 1000) as i16);
        }
        let out = run(
            target,
            SetNvapiVfpRangePerPointPrivate {
                bank,
                start,
                end,
                deltas: deltas.clone(),
            },
        )?
        .output;
        Ok(match out {
            Some(()) => json!({
                "applied": true,
                "bank": bank,
                "start": start,
                "end": end,
                "mode": "raw_f_offset_control",
                "target_mhz": val,
                "per_point_raw_values": deltas,
                "points_written": end - start + 1,
            }),
            None => json!({"supported": false}),
        })
    }
}

pub(super) fn exec_set_private_freq_domain_global_offset(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // DANGEROUS clock write — the medium layer snapshots the full V2
    // GetControl block, version-gates (magic 0x261A4), patches a copy,
    // SETs, readbacks, and restores on mismatch. --temporary restores
    // the snapshot before returning.
    //
    // --freq / --volt are SEMANTIC aliases resolved per runtime record
    // type via nvapi-rs clk_domain_field_slots() / the xOCD map
    // (type 0x0F → freq=VALUES[2], volt=VALUES[4]; other types →
    // freq=VALUES[0], volt=VALUES[1]). The privateId==0 variant
    // (type 0x0F → freq=VALUES[1], volt=VALUES[3]) is NOT auto-detected
    // and is reported alongside the resolution. An explicit --slot N
    // writes the raw signed dword with no unit conversion.
    let domain_bit = parse_clk_domain_write(&invocation.positionals[0])?;
    let explicit_slot = option_one(invocation, "slot")
        .map(|s| {
            s.trim()
                .parse::<u32>()
                .map_err(|e| CliError::new(format!("invalid --slot: {e}")))
        })
        .transpose()?;
    if let Some(slot) = explicit_slot
        && slot >= 8
    {
        return Err(CliError::new(format!(
            "invalid --slot {slot}: the record has 8 value dwords (0-7)"
        )));
    }
    let resolution = run(
        target,
        nvoc_core::QueryNvapiClkDomainFieldSlots { domain_bit },
    )?
    .output;
    let (freq_slot, volt_slot) = match &resolution {
        Some(r) => (r.freq_slot, r.volt_slot),
        None => (Some(0), 1), // legacy fallback when the family is absent
    };
    let volt_selector = option_one(invocation, "volt").is_some();
    let freq_selector = option_one(invocation, "freq").is_some();
    let slot = if let Some(slot) = explicit_slot {
        slot
    } else if volt_selector {
        volt_slot as u32
    } else if freq_selector {
        freq_slot.ok_or_else(|| {
            CliError::new(format!(
                "domain bit {domain_bit}: record type {} exposes no VALUES[] frequency \
                         slot under the normal route (privateId==0 keeps freq at rec+264); \
                         pass --slot N with a verified raw dword",
                resolution.as_ref().map(|r| r.entry_type).unwrap_or(0)
            ))
        })? as u32
    } else {
        // no selector: historical default is the frequency plane.
        freq_slot.ok_or_else(|| {
            CliError::new(format!(
                "domain bit {domain_bit}: record type {} exposes no VALUES[] frequency \
                         slot under the normal route (privateId==0 keeps freq at rec+264); \
                         pass --slot N with a verified raw dword",
                resolution.as_ref().map(|r| r.entry_type).unwrap_or(0)
            ))
        })? as u32
    };
    if slot >= 8 {
        return Err(CliError::new(format!(
            "invalid --slot {slot}: the record has 8 value dwords (0-7)"
        )));
    }
    #[allow(non_snake_case)] // kHz/uV suffixes match the nvapi-rs field naming
    let offset_kHz = if explicit_slot.is_some() {
        parse_domain_raw_value(&invocation.positionals[1])?
    } else if slot as usize == volt_slot {
        parse_domain_voltage_uV(&invocation.positionals[1])?
    } else {
        parse_domain_offset_kHz(&invocation.positionals[1])?
    };
    let temporary = option_one(invocation, "temporary")
        .map(parse_bool)
        .transpose()?
        .unwrap_or(false);
    let out = run(
        target,
        SetNvapiClkDomainOffset {
            domain_bit,
            offset_kHz,
            slot,
            temporary,
        },
    )?
    .output;
    Ok(match out {
        Some(a) => {
            let slot_is_volt = resolution
                .as_ref()
                .is_some_and(|r| a.slot as usize == r.volt_slot);
            let slot_is_freq = resolution
                .as_ref()
                .is_some_and(|r| r.freq_slot == Some(a.slot as usize));
            #[allow(non_snake_case)]
            let unit_fields = if slot_is_volt {
                json!({
                    "slot_unit": "mv",
                    "previous_mv": a.previous_kHz as f64 / 1000.0,
                    "applied_mv": a.applied_kHz as f64 / 1000.0,
                })
            } else if slot_is_freq {
                json!({
                    "slot_unit": "khz",
                    "previous_mHz": a.previous_kHz as f64 / 1000.0,
                    "applied_mHz": a.applied_kHz as f64 / 1000.0,
                })
            } else {
                json!({
                    "slot_unit": "raw",
                    "previous_raw": a.previous_kHz,
                    "applied_raw": a.applied_kHz,
                })
            };
            let input_unit = if explicit_slot.is_some() {
                "raw"
            } else if slot_is_volt {
                "mv"
            } else {
                "mhz"
            };
            let mut out = json!({
                "applied": true,
                "bit": a.bit,
                "type": a.entry_type,
                "slot": a.slot,
                "input_unit": input_unit,
                "slots_raw": a.values_kHz,
                "temporary_restored": a.temporary_restored,
            });
            for (i, v) in a.values_kHz.iter().enumerate() {
                let label = if resolution.as_ref().is_some_and(|r| r.freq_slot == Some(i)) {
                    format!("slot{i}_khz")
                } else if resolution.as_ref().is_some_and(|r| r.volt_slot == i) {
                    format!("slot{i}_uv")
                } else {
                    format!("slot{i}_raw")
                };
                out[label] = json!(v);
            }
            if let Some(r) = &resolution {
                out["slot_resolution"] = clk_domain_resolution_json(r);
                if let Some(note) = r.ambiguity_note {
                    out["slot_ambiguity"] = json!(note);
                }
            }
            for (k, v) in unit_fields.as_object().expect("json object") {
                out[k.as_str()] = v.clone();
            }
            out
        }
        None => {
            // The soft-fail merges two distinct cases: the whole
            // ClkDomains family absent, vs THIS domain refused by
            // the write path's record-type gate (a LOCAL check — no
            // failing NVAPI call, hence no ledger entry to annotate).
            // Re-read the same GET_CONTROL block the write path used
            // and say which — a bare "Supported: no" invites reading
            // it as a driver error (it used to inherit an unrelated
            // info()-probe failure as the "last NVAPI error").
            let reason = run(target, QueryNvapiClkDomains)
                .ok()
                .and_then(|r| r.output)
                .map(|c| match c.entries.iter().find(|e| e.bit == domain_bit) {
                    Some(e) if e.value_modifiable => {
                        "record reported writable but the write soft-failed \
                                     (slot rejected?)"
                            .to_string()
                    }
                    Some(e) => format!(
                        "domain bit {domain_bit} is present (controllable mask \
                                     0x{:X}) but its record type {} is not writable through \
                                     the SetControl protocol — the driver silently drops \
                                     records of this type, so the write path refuses before \
                                     issuing SET_CONTROL",
                        c.mask, e.entry_type
                    ),
                    None => format!(
                        "domain bit {domain_bit} is not in the controllable \
                                     mask 0x{:X} — the driver maintains no writable record \
                                     for it",
                        c.mask
                    ),
                });
            match reason {
                Some(reason) => json!({"supported": false, "reason": reason}),
                None => json!({"supported": false}),
            }
        }
    })
}

pub(super) fn exec_reset_private_freq_domain_global_offset(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // Reset = write offset 0 through the exact ClkDomains WRITE path
    // set-private-freq-domain-global-offset uses (snapshot → SET →
    // readback → restore-on-mismatch in the medium layer). Default
    // scope: EVERY controllable domain from the GET_CONTROL block ×
    // its runtime-resolved plane slots (xOCD semantics: type 0x0F →
    // freq=2/volt=4, legacy → freq=0/volt=1). --domain / --slot narrow
    // it (--freq/--volt are semantic plane aliases; an explicit --slot
    // is a raw dword selector). The privateId==0 variant is reported as
    // an ambiguity and never auto-detected. A domain/slot the driver
    // refuses becomes a warning and the reset continues.
    let explicit_slot = option_one(invocation, "slot")
        .map(|raw| {
            let slot = raw
                .parse::<u32>()
                .map_err(|e| CliError::new(format!("invalid --slot: {e}")))?;
            if slot >= 8 {
                return Err(CliError::new(format!(
                    "invalid --slot {slot}: the record has 8 value dwords (0-7)"
                )));
            }
            Ok(slot)
        })
        .transpose()?;
    let domains: Vec<u32> = match option_one(invocation, "domain") {
        Some(raw) => vec![parse_clk_domain_write(raw)?],
        None => run(target, QueryNvapiClkDomains)?
            .output
            .map(|c| c.entries.iter().map(|e| e.bit).collect::<Vec<u32>>())
            .unwrap_or_default(),
    };
    let volt_only = option_one(invocation, "volt").is_some();
    let freq_only = option_one(invocation, "freq").is_some();
    let mut warnings = Vec::new();
    let mut plan: Vec<(u32, Vec<u32>, Option<nvoc_core::ClkDomainFieldSlotsInfo>)> = Vec::new();
    for domain_bit in domains {
        let res = run(
            target,
            nvoc_core::QueryNvapiClkDomainFieldSlots { domain_bit },
        )?
        .output;
        let slots_for_domain: Vec<u32> = if let Some(slot) = explicit_slot {
            vec![slot]
        } else if volt_only {
            vec![res.as_ref().map(|r| r.volt_slot).unwrap_or(1) as u32]
        } else if freq_only {
            match res.as_ref().and_then(|r| r.freq_slot) {
                Some(freq) => vec![freq as u32],
                None => {
                    warnings.push(format!(
                        "bit {domain_bit}: record type {} has no VALUES[] frequency slot \
                                 under the normal route (privateId==0 keeps freq at rec+264); \
                                 pass --slot with a verified raw dword",
                        res.as_ref().map(|r| r.entry_type).unwrap_or(0)
                    ));
                    continue;
                }
            }
        } else {
            match &res {
                Some(r) => {
                    let mut slots = Vec::new();
                    if let Some(freq) = r.freq_slot {
                        slots.push(freq as u32);
                    }
                    let volt = r.volt_slot as u32;
                    if !slots.contains(&volt) {
                        slots.push(volt);
                    }
                    slots
                }
                // Family/record type unresolved: keep the legacy
                // probe set so the Set call can report its soft-fail.
                None => vec![0, 1],
            }
        };
        plan.push((domain_bit, slots_for_domain, res));
    }
    let mut applied = Vec::new();
    let mut slot_resolution_notes: Vec<&'static str> = Vec::new();
    // display names use the VERIFIED write-record attribution (same
    // labels as get-private-freq-domain-info) — never the RTSS
    // MEASURE names, which read bit2=Sys/bit5=Host etc.
    let gpu_type = run(target, QueryGpuInfo)
        .ok()
        .and_then(|r| fetch_gpu_type(&r.output).ok())
        .unwrap_or(nvoc_core::GpuType::Unknown);
    for (domain_bit, slots_for_domain, res) in plan {
        if let Some(r) = &res
            && let Some(note) = r.ambiguity_note
            && !slot_resolution_notes.contains(&note)
        {
            slot_resolution_notes.push(note);
        }
        let name = clk_client_record_name(domain_bit, gpu_type);
        for slot in slots_for_domain {
            match run(
                target,
                SetNvapiClkDomainOffset {
                    domain_bit,
                    offset_kHz: 0,
                    slot,
                    temporary: false,
                },
            ) {
                Ok(r) => match r.output {
                    Some(a) => {
                        let slot_is_volt =
                            res.as_ref().is_some_and(|r| r.volt_slot == a.slot as usize);
                        let slot_is_freq = res
                            .as_ref()
                            .is_some_and(|r| r.freq_slot == Some(a.slot as usize));
                        let mut entry = json!({
                            "bit": a.bit,
                            "domain": name,
                            "slot": a.slot,
                        });
                        if slot_is_volt {
                            entry["slot_unit"] = json!("mv");
                            entry["previous_mv"] = json!(a.previous_kHz as f64 / 1000.0);
                            entry["applied_mv"] = json!(a.applied_kHz as f64 / 1000.0);
                        } else if slot_is_freq {
                            entry["slot_unit"] = json!("khz");
                            entry["previous_mHz"] = json!(a.previous_kHz as f64 / 1000.0);
                            entry["applied_mHz"] = json!(a.applied_kHz as f64 / 1000.0);
                        } else {
                            entry["slot_unit"] = json!("raw");
                            entry["previous_raw"] = json!(a.previous_kHz);
                            entry["applied_raw"] = json!(a.applied_kHz);
                        }
                        applied.push(entry);
                    }
                    // family present but this record has no SET path
                    None => warnings.push(format!(
                        "{name}(bit {domain_bit}) slot {slot}: not supported"
                    )),
                },
                Err(e) => warnings.push(format!("{name}(bit {domain_bit}) slot {slot}: {e}")),
            }
        }
    }
    Ok(json!({
        "applied": applied,
        "warnings": warnings,
        "slot_resolution_notes": slot_resolution_notes,
    }))
}

pub(super) fn exec_set_gpu_clock(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // GPU frequency perf-cap (PerfLimitsSetStatus NDA 0x32CA4983, the
    // ref tool `-gpuclk:<MHz>`): clamp the perf max/min frequency to a
    // cap value — NOT an offset, NOT a P-state lock. The positional is
    // the max cap; --min the min cap (defaults to max). Use
    // reset-perf-freq-caps to clear (not -1).
    let max_mhz = parse_i32_unit(&invocation.positionals[0], "mhz", "mhz")?;
    if max_mhz < 0 {
        return Err(CliError::new(
            "negative MHz is not valid for set-perf-freq-caps; use `reset-perf-freq-caps` to clear the cap",
        ));
    }
    let min_mhz = option_one(invocation, "min")
        .map(|s| s.parse::<i32>())
        .transpose()
        .map_err(|e| CliError::new(format!("invalid --min: {e}")))?
        .unwrap_or(max_mhz);
    if min_mhz < 0 {
        return Err(CliError::new(
            "negative --min is not valid for set-perf-freq-caps; use `reset-perf-freq-caps` to clear the cap",
        ));
    }
    run(
        target,
        SetNvapiPerfFreqCap {
            cap: NvapiPerfFreqCap::Cap {
                max_khz: (max_mhz as u32).saturating_mul(1000),
                min_khz: (min_mhz as u32).saturating_mul(1000),
            },
        },
    )?;
    Ok(json!({
        "applied": true,
        "max_mhz": max_mhz,
        "min_mhz": min_mhz,
    }))
}

pub(super) fn exec_reset_gpu_clock(target: &GpuTarget<'_>) -> CliResult<Value> {
    // Clear the GPU frequency perf-cap (PerfLimitsSetStatus NDA, the
    // -gpuclk:-1 path): enable=0 on both entries, no frequency written.
    run(
        target,
        SetNvapiPerfFreqCap {
            cap: NvapiPerfFreqCap::Reset,
        },
    )?;
    Ok(json!({"applied": true, "reset": true}))
}

pub(super) fn exec_set_private_target_temp_limit(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // NVAPI-only SET of one target-temperature (温度墙) policy slot.
    // --policy-index selects the slot; when omitted it is discovered
    // from the driver's private GetInfo (never a hardcoded slot 2).
    let mut celsius = parse_celsius_f32(&invocation.positionals[0])?;
    let requested_index = option_one(invocation, "policy-index")
        .map(|s| s.parse::<usize>())
        .transpose()
        .map_err(|e| CliError::new(format!("invalid --policy-index: {e}")))?;
    if let Some(idx) = requested_index
        && idx >= 16
    {
        return Err(CliError::new(format!(
            "--policy-index {idx} out of range (thermal policy slots are 0..15)"
        )));
    }
    let discovered_index = match requested_index {
        Some(_) => None,
        None => run(target, QueryNvapiTargetTempPolicyIndex)?.output,
    };
    let policies = run(target, QueryNvapiTargetTempPolicies)
        .map(|r| r.output)
        .unwrap_or_default();
    let exposed: Vec<usize> = policies.iter().map(|p| p.policy_index).collect();
    let (resolved_index, selection_note) =
        resolve_target_temp_slot(requested_index, discovered_index, &exposed)
            .map_err(CliError::new)?;
    // Clamp to the VBIOS-reported per-slot window when available.
    let mut clamped = false;
    if let Some(policy) = policies.iter().find(|p| p.policy_index == resolved_index) {
        if let Some(max) = policy.max
            && celsius > max
        {
            celsius = max;
            clamped = true;
        }
        if let Some(min) = policy.min
            && celsius < min
        {
            celsius = min;
            clamped = true;
        }
    }
    let applied_index = run(
        target,
        SetNvapiTargetTemp {
            celsius,
            policy_index: Some(resolved_index),
        },
    )?
    .output;
    let mut out = json!({
        "applied": true,
        "policy_index": applied_index,
        "policy_exposed": exposed.is_empty() || exposed.contains(&applied_index),
        "exposed_policy_indices": exposed,
        "celsius": celsius,
        "clamped_to_vbios_window": clamped,
    });
    if let Some(note) = selection_note {
        out["selection_note"] = json!(note);
    }
    Ok(out)
}

pub(super) fn exec_set_temp_limit(
    adapter: BackendAdapter,
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let celsius = parse_i32_unit(&invocation.positionals[0], "c", "celsius")?;
    match adapter {
        BackendAdapter::Nvapi => {
            if option_one(invocation, "domain").is_some() {
                return Err(CliError::new(
                    "--domain is only valid on the NVML path of set-temp-limit",
                ));
            }
            // --slot N: the TARGET RMW throttle-curve lane (v2|984
            // quad [c+1,c,c-1,c-3], retain-verified) — the only
            // working policy write on RTX 50 desktop AND the lane
            // that bypasses the Allowed soft wall on Turing slot 2
            // (live-verified both). Mutually exclusive with the
            // documented-lane options (that family has no slot).
            if let Some(raw) = option_one(invocation, "slot") {
                if invocation.options.contains_key("pff-curve")
                    || invocation.options.contains_key("remove-tdp-limit")
                {
                    return Err(CliError::new(
                        "--slot (TARGET RMW lane) cannot be combined with --pff-curve/--remove-tdp-limit (documented SetStatus lane; that family has no slot address)",
                    ));
                }
                let slot = parse_usize(raw, "--slot")?;
                if slot >= 16 {
                    return Err(CliError::new(format!(
                        "--slot {slot} out of range (policy slots are 0..15; RTX50: 0=GPU 1=Hotspot 4=Memory; Turing: 2=target-temp wall)"
                    )));
                }
                run(
                    target,
                    SetNvapiThermalPolicyCurve {
                        slot,
                        celsius: celsius as f32,
                    },
                )?;
                return Ok(json!({
                    "applied": true,
                    "lane": "target-rmw",
                    "slot": slot,
                    "limit_c": celsius,
                    "curve": [
                        (celsius + 1) as f32,
                        celsius as f32,
                        (celsius - 1) as f32,
                        (celsius - 3) as f32,
                    ],
                    "restore": "reset-temp-limit --slot N",
                    "note": "thermal-policy throttle curve written (TARGET RMW v2|984, retain-verified); raising a wall delays protective throttling",
                }));
            }
            // --curve: fan-curve-style temp:freq_mhz points (1-3,
            // strictly increasing temp) — written as the policy's PFF
            // curve (uiT{1,2,3}OCY) in the same ClientThermalPolicies
            // SetStatus transaction as the temp limit. 10/40-series
            // lane (the documented SetStatus family; RTX 50 desktop
            // refuses it — use --slot (TARGET RMW lane) there).
            let remove_tdp = invocation.options.contains_key("remove-tdp-limit");
            // Preserve the currently armed flag through the temp
            // transaction: the sensor-limits write sends the whole
            // remove_tdp field, and a cleared arm cannot be re-set
            // through that transaction (desktop drivers drop full-
            // struct writes that touch the armed pff bits — live
            // 2070/621). Flag changes go through the dedicated raw
            // field RMW below instead.
            let current_tdp = run(target, QueryNvapiThermalPoliciesStatus)
                .ok()
                .and_then(|r| r.output.first().map(|p| p.remove_tdp_limit))
                .unwrap_or(false);
            let throttle = match option_one(invocation, "pff-curve") {
                Some(raw) => {
                    let points = parse_pff_curve_points(raw)?;
                    nvoc_core::SensorThrottle {
                        value: nvoc_core::Celsius(celsius),
                        remove_tdp_limit: current_tdp,
                        curve: Some(nvoc_core::PffCurve {
                            points: points
                                .iter()
                                .map(|&(t, mhz)| nvoc_core::PffPoint {
                                    x: nvoc_core::CelsiusShifted(t * 256),
                                    y: nvoc_core::Kilohertz((mhz * 1000) as u32),
                                })
                                .collect(),
                        }),
                    }
                }
                None => nvoc_core::SensorThrottle {
                    value: nvoc_core::Celsius(celsius),
                    remove_tdp_limit: current_tdp,
                    curve: None,
                },
            };
            let curve_echo = throttle.curve.as_ref().map(|c| {
                c.points
                    .iter()
                    .map(|p| {
                        json!({
                            "temp_c": p.x.get(),
                            "freq_mhz": p.y.0 / 1000,
                        })
                    })
                    .collect::<Vec<_>>()
            });
            let requested_curve = throttle.curve.as_ref().map(|c| {
                c.points
                    .iter()
                    .map(|p| (p.x.get() as f32, p.y.0))
                    .collect::<Vec<_>>()
            });
            run(
                target,
                SetNvapiSensorLimits {
                    limits: vec![throttle],
                },
            )?;
            // Flag changes ride the dedicated raw field RMW (the only
            // TRUE-write recipe that retains on desktop — probe T13):
            // patch remove_tdp on the armed entries with the pff bits
            // untouched. HIGH RISK when enabling: releases the
            // TDP-derived thermal clamp.
            let mut flag_retained = true;
            if remove_tdp != current_tdp {
                flag_retained = run(
                    target,
                    SetNvapiThermalPolicyRemoveTdp { enable: remove_tdp },
                )?
                .output;
            }
            // Honesty: SET=0 is NOT effect — some drivers accept the
            // transaction and drop fields (live 2070/621: the PFF
            // curve drops while temp/flag apply). Re-read the
            // documented STATUS table and compare what came back
            // against what was requested.
            std::thread::sleep(std::time::Duration::from_millis(300));
            let retained = flag_retained
                && run(target, QueryNvapiThermalPoliciesStatus)
                    .ok()
                    .map(|r| {
                        r.output.iter().any(|p| {
                            let temp_ok = (p.celsius - celsius as f32).abs() < 0.01;
                            let curve_ok = match &requested_curve {
                                Some(want) => {
                                    p.pff_points.len() == want.len()
                                        && p.pff_points.iter().zip(want.iter()).all(
                                            |((t, f), (wt, wf))| (*t - wt).abs() < 0.01 && f == wf,
                                        )
                                }
                                None => true,
                            };
                            // Exact match — the flag is field-write-
                            // through (live 2070: flips stick via the
                            // dedicated RMW).
                            let tdp_ok = p.remove_tdp_limit == remove_tdp;
                            temp_ok && curve_ok && tdp_ok
                        })
                    })
                    .unwrap_or(false);
            let mut out = json!({"applied": true, "thermal_limit_c": celsius});
            if let Some(c) = curve_echo {
                out["pff_curve"] = json!(c);
            }
            if remove_tdp {
                out["remove_tdp_limit"] = json!(true);
            }
            out["retained"] = json!(retained);
            if !retained {
                out["warning"] = json!(
                    "SET returned 0 but the documented STATUS readback does not reflect the written values — accepted-but-dropped by the driver (observed on RTX 2070 desktop); verify with get-temp-thresholds"
                );
            }
            Ok(out)
        }
        BackendAdapter::Nvml => {
            // --domain picks the NVML threshold to write: gpu
            // (default) = the GPU max-temp threshold; acoustic =
            // the ACOUSTIC_CURR target temp (the old
            // set-acoustic-temp-c; Linux-native channel — Windows
            // rejects the NVML threshold setter, use
            // set-private-target-temp-limit / --nvapi there).
            match option_one(invocation, "domain").unwrap_or("gpu") {
                "gpu" => {
                    run(target, SetTemperatureLimit { celsius })?;
                    Ok(json!({
                        "applied": true,
                        "domain": "gpu",
                        "thermal_limit_c": celsius,
                    }))
                }
                "acoustic" => {
                    run(target, SetNvmlAcousticTemp { celsius })?;
                    Ok(json!({
                        "applied": true,
                        "domain": "acoustic",
                        "acoustic_target_temp_c": celsius,
                    }))
                }
                other => Err(CliError::new(format!(
                    "invalid --domain {other:?}; expected gpu or acoustic"
                ))),
            }
        }
    }
}

pub(super) fn exec_set_fan_speed(
    adapter: BackendAdapter,
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // Merged fan-speed setter: --percent (default) dispatches to the
    // cooler-level percent path (NVAPI SetCoolerLevels / NVML
    // SetFanSpeed); --rpm dispatches to the private FanCoolerSetControl
    // RPM simulation path (NVAPI-only). The --rpm path is rejected on
    // NVML with a clear error.
    let rpm_mode = option_bool(invocation, "rpm", false)?;
    if rpm_mode {
        if adapter != BackendAdapter::Nvapi {
            return Err(CliError::new(
                "set-fan-speed --rpm requires --nvapi (NVML has no RPM-direct fan simulation)",
            ));
        }
        // Private FanCoolerSetControl (NDA 0xEB44E8AA): RPM-direct
        // fan simulation. RE'd from ref tool 2's setFanSim: RMW the
        // control block, patch enable+level per cooler type. Use
        // reset-fan-speed --rpm to disable simulation.
        let rpm_raw = invocation.positionals[0]
            .parse::<i32>()
            .map_err(|e| CliError::new(format!("invalid RPM: {e}")))?;
        if rpm_raw < 0 {
            return Err(CliError::new(
                "negative RPM is not valid for set-fan-speed --rpm; use `reset-fan-speed --rpm` to disable simulation",
            ));
        }
        let cooler = option_one(invocation, "cooler")
            .map(|s| s.parse::<u32>())
            .transpose()
            .map_err(|e| CliError::new(format!("invalid --cooler: {e}")))?;
        let r = run(
            target,
            SetFanRpm {
                cooler_index: cooler,
                rpm: Some(rpm_raw as u32),
            },
        )?;
        let coolers: Vec<Value> = r
            .output
            .iter()
            .map(|c| {
                json!({
                    "cooler_index": c.cooler_index,
                    "cooler_type": c.cooler_type,
                    "min_rpm": c.min_rpm,
                    "max_rpm": c.max_rpm,
                    "applied_rpm": c.applied_rpm,
                })
            })
            .collect();
        Ok(json!({
            "applied": true,
            "mode": "rpm",
            "coolers": coolers,
        }))
    } else {
        set_fan_percent(target, adapter, invocation)
    }
}

pub(super) fn exec_set_gpc_volt_lock(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let voltage_target = parse_nvapi_locked_voltage_target(&invocation.positionals[0])?;
    run(
        target,
        SetGpcVoltLock {
            voltage_target,
            feedback: option_bool(invocation, "feedback", false)?,
        },
    )?;
    Ok(json!({"applied": true, "target": invocation.positionals[0]}))
}

pub(super) fn exec_oem_oc_scanner(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let start = option_bool(invocation, "start", false)?;
    let stop = option_bool(invocation, "stop", false)?;
    let revert = option_bool(invocation, "revert", false)?;
    let status = option_bool(invocation, "status", false)?;
    let background_on = option_bool(invocation, "background-on", false)?;
    let background_off = option_bool(invocation, "background-off", false)?;
    let incomplete = option_bool(invocation, "incomplete", false)?;
    if background_on || background_off {
        let out = run(
            target,
            SetNvapiBackgroundOcScanner {
                enable: background_on,
            },
        )?
        .output;
        return Ok(match out {
            Some(()) => json!({"applied": true, "background_scanner": background_on}),
            None => json!({"supported": false}),
        });
    }
    if incomplete {
        let out = run(target, QueryNvapiOcScannerIncomplete)?.output;
        return Ok(match out {
            Some(()) => json!({"queried": true, "incomplete_results": "accepted"}),
            None => json!({"supported": false}),
        });
    }
    let action = match (start, stop, revert, status) {
        (true, false, false, false) => OemOcScannerAction::Start,
        (false, true, false, false) => OemOcScannerAction::Stop,
        (false, false, true, false) => OemOcScannerAction::Revert,
        (false, false, false, true) => OemOcScannerAction::Status,
        _ => {
            return Err(CliError::new(
                "exactly one of --start / --stop / --revert / --status (or --background-on/--background-off/--incomplete) is required",
            ));
        }
    };
    run(target, OemOcScanner { action })?;
    Ok(json!({
        "applied": true,
        "action": match action {
            OemOcScannerAction::Start => "start",
            OemOcScannerAction::Stop => "stop",
            OemOcScannerAction::Revert => "revert",
            OemOcScannerAction::Status => "status",
        }
    }))
}

pub(super) fn exec_set_private_forced_pstate_lock_user(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let pstate = parse_u32(&invocation.positionals[0], "pstate")?;
    let set_type = match invocation.options.get("set-type").and_then(|v| v.first()) {
        Some(s) => parse_u32(s, "set-type")?,
        None => 2,
    };
    run(target, SetForcePstate { pstate, set_type })?;
    Ok(json!({"applied": true, "pstate": pstate, "set_type": set_type}))
}

pub(super) fn exec_restart_display_driver(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    if !invocation.options.contains_key("force") {
        return Err(CliError::new(
            "restart-display-driver is a global, disruptive display-driver restart \
                     (0xB4B26B65, no GPU handle; legacy apply-OC trigger) — re-run with --force",
        ));
    }
    run(target, RestartDisplayDriver)?;
    Ok(json!({
        "applied": true,
        "force": true,
        "scope": "global (ran once; API takes no per-GPU handle)",
        "legacy": true,
    }))
}

pub(super) fn exec_reset_private_forced_pstate_lock_user(
    target: &GpuTarget<'_>,
) -> CliResult<Value> {
    run(target, ResetForcePstate)?;
    Ok(json!({"applied": true, "action": "release"}))
}

pub(super) fn exec_set_battery_boost_2_status(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let enable = parse_bool(&invocation.positionals[0])?;
    run(target, SetBb2Active { enable })?;
    Ok(json!({"applied": true, "bb2": enable}))
}

pub(super) fn exec_set_whisper_mode_2_status(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let enable = parse_bool(&invocation.positionals[0])?;
    run(target, SetWm2Active { enable })?;
    let mut out = json!({"applied": true, "whispermode2": enable});
    if let Some(mode_raw) = invocation.options.get("mode").and_then(|v| v.first()) {
        let raw = mode_raw.trim().to_ascii_lowercase();
        let (mode, label) = match raw.as_str() {
            "0" | "quieter" => (Wm2AcousticMode::Quieter, "quieter"),
            "1" | "quiet" => (Wm2AcousticMode::Quiet, "quiet"),
            "2" | "balanced" => (Wm2AcousticMode::Balanced, "balanced"),
            _ => {
                return Err(CliError::new(
                    "mode must be quieter, quiet, or balanced (or 0/1/2)",
                ));
            }
        };
        run(target, SetWm2Mode { mode })?;
        out["mode"] = json!(label);
    }
    Ok(out)
}

pub(super) fn exec_set_public_vftable_point_offset(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // --import-csv mode: apply a whole CSV curve (validated positionless
    // in validate_invocation). Mirrors auto-optimizer's handle_vfp_import:
    // graphics sets points individually via SetPublicVftablePointOffset,
    // other domains (notably memory) batch via set_nvapi_domain_vfp_deltas.
    if let Some(path) = option_one(invocation, "import-csv") {
        let domain = match option_one(invocation, "domain") {
            Some(raw) => parse_domain(raw)?,
            None => ClockDomain::Graphics,
        };
        let rows = parse_vfp_csv(path)?;
        if rows.is_empty() {
            return Err(CliError::new(format!("CSV file {path:?} has no data rows")));
        }

        let deltas: Vec<(usize, KilohertzDelta)> = if domain == ClockDomain::Memory {
            let vfp_indices = query_domain_vfp_indices(target, domain)?;
            if rows.len() != vfp_indices.len() {
                return Err(CliError::new(format!(
                    "Memory VFP import row count mismatch: CSV has {} rows but GPU table \
                             has {} points; export the current curve first to ensure row counts \
                             match",
                    rows.len(),
                    vfp_indices.len()
                )));
            }
            rows.into_iter()
                .zip(vfp_indices.iter())
                .map(|((_voltage, _frequency, delta, _default), i)| (*i, KilohertzDelta(delta)))
                .collect()
        } else {
            let vfp = query_domain_vf_points_indexed(target, domain, false)?;
            rows.into_iter()
                .filter_map(|(voltage, _frequency, delta, _default)| {
                    vfp.iter()
                        .find(|&(_, v)| v.voltage.0 == voltage)
                        .map(|(i, _)| (*i, KilohertzDelta(delta)))
                })
                .collect()
        };

        let applied = deltas.len();
        if domain == ClockDomain::Graphics {
            for (point, delta) in deltas {
                run(target, SetPublicVftablePointOffset { point, delta })?;
            }
        } else {
            set_nvapi_domain_vfp_deltas(target, domain, &deltas)?;
        }
        return Ok(json!({
            "applied": true,
            "domain": domain_label(domain),
            "points": applied,
            "csv_path": path,
        }));
    }

    let point = parse_usize(&invocation.positionals[0], "point")?;
    let mhz = parse_i32_unit(&invocation.positionals[1], "mhz", "mhz")?;
    run(
        target,
        SetPublicVftablePointOffset {
            point,
            delta: KilohertzDelta(mhz_to_khz_i32(mhz)?),
        },
    )?;
    Ok(json!({"applied": true, "point": point, "delta_mhz": mhz}))
}

pub(super) fn exec_set_public_vftable_range_offset(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let start = parse_usize(&invocation.positionals[0], "start")?;
    let end = parse_usize(&invocation.positionals[1], "end")?;
    if start > end {
        return Err(CliError::new("start point must be <= end point"));
    }
    let mhz = parse_i32_unit(&invocation.positionals[2], "mhz", "mhz")?;
    run(
        target,
        SetPublicVftableRangeOffset {
            start,
            end,
            delta: KilohertzDelta(mhz_to_khz_i32(mhz)?),
        },
    )?;
    Ok(json!({"applied": true, "start": start, "end": end, "delta_mhz": mhz}))
}

pub(super) fn exec_set_pstate_lock_via_mem_range(
    adapter: BackendAdapter,
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let first = parse_nvml_pstate(&invocation.positionals[0])?;
    let second_raw = invocation
        .positionals
        .get(1)
        .map(String::as_str)
        .unwrap_or(&invocation.positionals[0]);
    let second = parse_nvml_pstate(second_raw)?;
    let (range, min_mhz, max_mhz, warning) = match adapter {
        BackendAdapter::Nvapi => {
            run(
                target,
                SetNvapiPstateLock {
                    first_pstate: first,
                    second_pstate: second,
                },
            )?
            .output
        }
        BackendAdapter::Nvml => {
            run(
                target,
                SetNvmlPstateLock {
                    first_pstate: first,
                    second_pstate: second,
                },
            )?
            .output
        }
    };
    let mut value = json!({
        "applied": true,
        "pstate_range": range,
        "min_lock_mhz": min_mhz,
        "max_lock_mhz": max_mhz,
    });
    // Overlapping P-States outside the requested range (identical
    // memory clocks, e.g. after a VBIOS edit) — applied anyway.
    if let Some(warning) = warning {
        value["warning"] = json!(warning);
    }
    Ok(value)
}

pub(super) fn exec_set_legacy_application_freq_lock(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let memory_mhz = parse_u32_unit(&invocation.positionals[0], "mhz", "mhz")?;
    let graphics_mhz = parse_u32_unit(&invocation.positionals[1], "mhz", "mhz")?;
    run(
        target,
        SetApplicationsClocks {
            memory_mhz,
            graphics_mhz,
        },
    )?;
    Ok(json!({
        "applied": true,
        "memory_mhz": memory_mhz,
        "graphics_mhz": graphics_mhz,
    }))
}

pub(super) fn exec_set_legacy_gpc_rail_overvolt_limit(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let delta_uv = parse_i32_unit(&invocation.positionals[0], "uv", "microvolt")?;
    let pstate = option_pstate_nvapi(invocation)?;
    run(
        target,
        SetPstateBaseVoltage {
            pstate,
            delta_uv: MicrovoltsDelta(delta_uv),
        },
    )?;
    Ok(json!({
        "applied": true,
        "pstate": pstate_label(pstate),
        "delta_uv": delta_uv,
    }))
}

pub(super) fn exec_set_overvolt_uv(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let delta_uv = parse_i32_unit(&invocation.positionals[0], "uv", "microvolt")?;
    let result = run(
        target,
        SetNvapiOvervolt {
            delta_uv: MicrovoltsDelta(delta_uv),
        },
    )?;
    Ok(json!({
        "applied": true,
        "overvolt_delta_uv": delta_uv,
        "driver_ov_entries": result.output.driver_ov_entries,
        "note": if result.output.driver_ov_entries { "" } else {
            "driver reports no global OV entries — SET accepted but silently ignored on this GPU (observed on Ada mobile)"
        },
    }))
}

pub(super) fn exec_set_public_gpc_rail_volt_boost(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let percent = parse_u32_unit(&invocation.positionals[0], "%", "percent")?;
    if percent > 100 {
        return Err(CliError::new(format!(
            "voltage boost {percent}% out of range: expected 0..=100"
        )));
    }
    run(
        target,
        SetVoltageBoost {
            boost: Percentage(percent),
        },
    )?;
    Ok(json!({
        "applied": true,
        "voltage_boost_percent": percent,
    }))
}

pub(super) fn exec_set_autoboost_status(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let enabled = parse_bool(&invocation.positionals[0])?;
    run(target, SetAutoboostStatus { enabled })?;
    Ok(json!({"applied": true, "enabled": enabled}))
}

pub(super) fn exec_reset_autoboost_status(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let enabled = parse_bool(&invocation.positionals[0])?;
    run(target, ResetAutoboostStatus { enabled })?;
    Ok(json!({"applied": true, "enabled": enabled}))
}

pub(super) fn exec_set_autoboost_support(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let api_type = parse_api_restriction_api(&invocation.positionals[0])?;
    let restricted = parse_api_restriction_state(&invocation.positionals[1])?;
    run(
        target,
        SetAutoboostSupport {
            api_type,
            restricted,
        },
    )?;
    Ok(json!({
        "applied": true,
        "api": invocation.positionals[0],
        "restricted": restricted,
    }))
}

pub(super) fn exec_set_edid(target: &GpuTarget<'_>, invocation: &Invocation) -> CliResult<Value> {
    let display_id = parse_display_id(&invocation.positionals[0])?;
    let edid = parse_edid_hex_validated(&invocation.positionals[1])?;
    let bytes = edid.len();
    run(
        target,
        SetEdid {
            display_id,
            bytes: edid.clone(),
        },
    )?;
    // Readback verification: reject silent truncation / refusal.
    match run(target, QueryEdid { display_id }) {
        Ok(report) => {
            let got = report.output.bytes;
            let matched = got.len() >= edid.len() && got[..edid.len()] == edid[..];
            if !matched {
                return Err(CliError::new(format!(
                    "set-edid: driver accepted SET but readback differs (wrote {bytes} bytes, \
                             read back {} bytes, content {})",
                    got.len(),
                    if got.len() == edid.len() {
                        "mismatched"
                    } else {
                        "short/mismatched"
                    }
                )));
            }
            Ok(json!({
                "applied": true,
                "display_id": format!("0x{display_id:08X}"),
                "bytes": bytes,
                "validated": true,
                "readback_verified": true,
            }))
        }
        Err(e) => Ok(json!({
            "applied": true,
            "display_id": format!("0x{display_id:08X}"),
            "bytes": bytes,
            "validated": true,
            "readback_verified": false,
            "readback_error": e.to_string(),
        })),
    }
}

pub(super) fn exec_clear_edid(target: &GpuTarget<'_>, invocation: &Invocation) -> CliResult<Value> {
    let display_id = parse_display_id(&invocation.positionals[0])?;
    run(target, ClearEdid { display_id })?;
    match run(target, QueryEdid { display_id }) {
        Ok(report) => {
            let got = report.output.bytes;
            let cleared = got.is_empty() || got.iter().all(|&b| b == 0);
            if !cleared {
                return Err(CliError::new(format!(
                    "clear-edid: driver accepted the zero-EDID SET but readback still \
                             returns {} byte(s) with {} non-zero byte(s) — clear semantics not \
                             retained on this driver",
                    got.len(),
                    got.iter().filter(|&&b| b != 0).count()
                )));
            }
            Ok(json!({
                "applied": true,
                "display_id": format!("0x{display_id:08X}"),
                "readback_verified": true,
                "cleared": true,
            }))
        }
        Err(e) => Ok(json!({
            "applied": true,
            "display_id": format!("0x{display_id:08X}"),
            "readback_verified": false,
            "readback_error": e.to_string(),
            "note": "zero-EDID SET accepted; EDID readback unavailable to confirm clear",
        })),
    }
}

pub(super) fn exec_set_legacy_freq(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // Legacy (Kepler) SetClocks 0x6F151055: single absolute MHz
    // value + --domain core (default) | mem. The untouched clock is
    // passed as 0 to the legacy call (Kepler path untested).
    let mhz = parse_u32_unit(&invocation.positionals[0], "mhz", "mhz")?;
    let domain = option_one(invocation, "domain")
        .unwrap_or("core")
        .trim()
        .to_ascii_lowercase();
    let (core_mhz, memory_mhz) = match domain.as_str() {
        "core" | "gpu" | "graphics" => (mhz, 0),
        "mem" | "memory" => (0, mhz),
        other => {
            return Err(CliError::new(format!(
                "invalid --domain {other:?}; expected core or mem"
            )));
        }
    };
    run(
        target,
        SetLegacyClocks {
            core_mhz,
            memory_mhz,
        },
    )?;
    Ok(json!({
        "applied": true,
        "domain": domain,
        "mhz": mhz,
        "core_mhz": core_mhz,
        "memory_mhz": memory_mhz,
    }))
}

pub(super) fn exec_reset_legacy_application_freq_lock(target: &GpuTarget<'_>) -> CliResult<Value> {
    run(target, ResetLegacyApplicationFreqLock)?;
    Ok(json!({"applied": true}))
}

pub(super) fn exec_reset_freq_lock(
    adapter: BackendAdapter,
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let domain = option_domain(invocation, ClockDomain::Graphics)?;
    match adapter {
        BackendAdapter::Nvapi => {
            run(target, ResetVfpFrequencyLock { domain })?;
        }
        BackendAdapter::Nvml => {
            run(target, ResetFreqLock { domain })?;
        }
    }
    Ok(json!({"applied": true, "domain": domain_label(domain)}))
}

pub(super) fn exec_reset_fan_speed(
    adapter: BackendAdapter,
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // Merged fan reset: default restores the NVAPI cooler levels /
    // NVML default fan speed; --rpm (NVAPI-only) instead disables
    // fan-speed simulation — RMW the control block and clear the
    // cooler's enable bit → auto/driver control. Without --cooler
    // the --rpm path resets EVERY present cooler.
    if option_bool(invocation, "rpm", false)? {
        if adapter != BackendAdapter::Nvapi {
            return Err(CliError::new(
                "reset-fan-speed --rpm requires --nvapi (NVML has no RPM-direct fan simulation)",
            ));
        }
        let cooler = option_one(invocation, "cooler")
            .map(|s| s.parse::<u32>())
            .transpose()
            .map_err(|e| CliError::new(format!("invalid --cooler: {e}")))?;
        let r = run(
            target,
            SetFanRpm {
                cooler_index: cooler,
                rpm: None,
            },
        )?;
        let coolers: Vec<Value> = r
            .output
            .iter()
            .map(|c| json!({ "cooler_index": c.cooler_index }))
            .collect();
        Ok(json!({
            "applied": true,
            "reset": true,
            "mode": "rpm",
            "coolers": coolers,
        }))
    } else {
        reset_fan(target, adapter, invocation)
    }
}

pub(super) fn exec_reset_public_vftable_offset(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let domain = option_vfp_reset_domain(invocation)?;
    run(target, ResetPublicVftableOffset { domain })?;
    Ok(json!({"applied": true, "domain": vfp_reset_domain_label(domain)}))
}

pub(super) fn exec_reset_public_vftable_gpc_lock(target: &GpuTarget<'_>) -> CliResult<Value> {
    run(target, ResetPublicVftableGpcLock)?;
    Ok(json!({"applied": true}))
}

pub(super) fn exec_reset_private_vftable_offset(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    let bank = parse_usize(&invocation.positionals[0], "bank")?;
    if bank > 1 {
        return Err(CliError::new("bank must be 0 or 1"));
    }
    // Plane selector: --mode freq|raw (0|1), the human aliases
    // --freq/--volt, and the numeric --slot 0/1 all pick the same
    // plane — exactly one may be given. None = both planes
    // (whole-bank path; the --domain path's documented default stays
    // mode-0 freq, matching its original footprint).
    //   freq / --slot 0 → Some(0): clear mode-0 kHz offsets
    //   volt / --slot 1 → Some(1): clear mode-1 raw values (the
    //                     voltage plane — V100 live-identified)
    let mut selectors: Vec<&str> = Vec::new();
    for (name, key) in [
        ("--mode", "mode"),
        ("--freq", "freq"),
        ("--volt", "volt"),
        ("--slot", "slot"),
    ] {
        if invocation.options.contains_key(key) {
            selectors.push(name);
        }
    }
    if selectors.len() > 1 {
        return Err(CliError::new(format!(
            "pick ONE plane selector: {} are mutually exclusive",
            selectors.join(", ")
        )));
    }
    let only_mode = if invocation.options.contains_key("freq") {
        Some(0u8)
    } else if invocation.options.contains_key("volt") {
        Some(1u8)
    } else if let Some(raw) = invocation.options.get("slot").and_then(|v| v.first()) {
        match raw.trim() {
            "0" => Some(0u8),
            "1" => Some(1u8),
            other => {
                return Err(CliError::new(format!(
                    "invalid --slot {other:?}: expected 0 (freq) or 1 (volt)"
                )));
            }
        }
    } else {
        match invocation.options.get("mode").and_then(|v| v.first()) {
            Some(raw) => match raw.trim().to_ascii_lowercase().as_str() {
                "freq" | "0" => Some(0u8),
                "raw" | "1" => Some(1u8),
                other => {
                    return Err(CliError::new(format!(
                        "invalid --mode {other:?}: expected freq or raw"
                    )));
                }
            },
            None => None,
        }
    };
    // --domain gpc|xbar|msd|disp|mem: restrict the reset to that
    // domain's segments within the bank (per-point writes via the
    // private point setter — the same write the whole-bank reset
    // performs, scoped to the segment's index range from
    // get-private-vftable's advisory attribution). The plane
    // selector routes the per-point write: freq → mode-0 kHz
    // (the documented default), volt → mode-1 raw.
    // The third curve's attribution moved twice: HOST → SYS → MSD
    // (the bit-5 offset A/B pinned MSD); sys/host remain accepted
    // as legacy aliases. The disp bins were also once mislabeled
    // host.
    //
    // Server Pascal dual-plane (80+80): reset is a sequential fill
    // of 0, and INDEX ORDER IS LETHAL — zeroing plane A point n
    // while its plane B counterpart (n+80) still holds a positive
    // offset violates the cross-plane invariant (B > A feeds the
    // GPU a non-monotonic table and soft-hangs it; recovery may
    // need a reboot). Default: ORDERED reset — plane B (OC)
    // to 0 first, then plane A (PRE-OC), through the paired
    // controller with target 0. Zeroing plane B alone is safe
    // (A >= B is preserved), so a --domain gpc_oc reset stays
    // single-plane. --unsafe restores the legacy paths (single-
    // plane resets are then the caller's responsibility).
    let unsafe_flag = option_bool(invocation, "unsafe", false)?;
    let domain_hint = option_one(invocation, "domain")
        .map(parse_clk_vf_domain_hint)
        .transpose()?;
    if bank == 0
        && !unsafe_flag
        && only_mode != Some(1)
        && nvoc_core::is_server_pascal_dual_plane(target)?
    {
        match domain_hint {
            Some(ClkVfDomainHint::GpcOc) => {
                // plane B only: lowering B keeps A >= B
                let mut reset = 0usize;
                for idx in 80..=159usize {
                    run(
                        target,
                        SetNvapiVfpPointPrivate {
                            bank: 0,
                            idx,
                            freq_mode: true,
                            value: 0,
                        },
                    )?;
                    reset += 1;
                }
                return Ok(json!({
                    "applied": true,
                    "bank": bank,
                    "domain": "gpc_oc",
                    "mode": "freq_offset_clear",
                    "ordered_reset": "plane B only (80..159 → 0; A >= B preserved)",
                    "points_reset": reset,
                }));
            }
            hint if hint.is_none()
                || hint == Some(ClkVfDomainHint::Gpc)
                || hint == Some(ClkVfDomainHint::GpcPreOc) =>
            {
                // touches plane A: both planes must come down
                // together, plane B first
                let report = nvoc_core::set_private_vf_pair_offset(target, 0, 0, 80, 0)?;
                return Ok(json!({
                    "applied": true,
                    "bank": bank,
                    "mode": "freq_offset_clear",
                    "ordered_paired_reset": true,
                    "reset_order": ["plane B (80..159) → 0", "plane A (0..79) → 0"],
                    "points_reset": report.writes.len(),
                    "plane_a_before": report.plane_a_before,
                    "plane_b_before": report.plane_b_before,
                }));
            }
            _ => {} // mem/xbar/msd/disp: legacy path below
        }
    }
    if let Some(domain_raw) = option_one(invocation, "domain") {
        // shared vocabulary with get-private-vftable's --domain
        // (same hint enum; parse_clk_vf_domain_hint also accepts the
        // bare ordinals 0-4)
        let hint = parse_clk_vf_domain_hint(domain_raw)?;
        let vfp = run(target, QueryNvapiClkVfPoints::default())?
            .output
            .ok_or_else(|| CliError::new("private V/F-POINTS family not supported"))?;
        let freq_mode = only_mode != Some(1);
        // Resolve the actual matched segment(s) BEFORE writing, and
        // report their bounds in the receipt so a misparsed --domain
        // (e.g. legacy "sys" -> msd) cannot silently clear another
        // curve's points.
        let matched: Vec<_> = vfp
            .segments
            .iter()
            .filter(|s| s.bank as usize == bank && s.domain_hint == hint)
            .collect();
        if matched.is_empty() {
            let available: Vec<Value> = vfp
                .segments
                .iter()
                .filter(|s| s.bank as usize == bank)
                .map(|s| {
                    json!({
                        "domain": s.domain_hint.as_str(),
                        "start_index": s.start_index,
                        "end_index": s.end_index,
                        "count": s.count,
                    })
                })
                .collect();
            return Err(CliError::new(format!(
                "no '{}'-attributed segments found on bank {bank} (available: {})",
                hint.as_str(),
                available
                    .iter()
                    .map(|v| v.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }
        let matched_segments: Vec<Value> = matched
            .iter()
            .map(|s| {
                json!({
                    "domain": s.domain_hint.as_str(),
                    "start_index": s.start_index,
                    "end_index": s.end_index,
                    "count": s.count,
                })
            })
            .collect();
        let mut reset = 0usize;
        for segment in &matched {
            for idx in segment.start_index as usize..=segment.end_index as usize {
                run(
                    target,
                    SetNvapiVfpPointPrivate {
                        bank,
                        idx,
                        freq_mode,
                        value: 0,
                    },
                )?;
                reset += 1;
            }
        }
        return Ok(json!({
            "applied": true,
            "bank": bank,
            "domain": hint.as_str(),
            "requested_domain": domain_raw.trim(),
            "matched_segments": matched_segments,
            "mode": if freq_mode { "freq_offset_clear" } else { "volt_offset_clear" },
            "points_reset": reset,
        }));
    }
    // No --domain: whole-bank reset through the medium layer.
    // only_mode clears just the points currently in that mode;
    // default clears BOTH (mode-1 raw leftovers survive a
    // mode-0-only reset).
    let out = run(target, ResetNvapiVfpPrivate { bank, only_mode })?.output;
    Ok(match out {
        Some(count) => json!({
            "applied": true,
            "bank": bank,
            "mode": match only_mode {
                Some(0) => "freq_offset_clear",
                Some(1) => "raw_offset_clear",
                _ => "all_offsets_clear",
            },
            "points_reset": count,
        }),
        None => json!({"supported": false}),
    })
}

pub(super) fn exec_reset_public_tgp_percent(target: &GpuTarget<'_>) -> CliResult<Value> {
    run(target, ResetNvapiPowerLimits)?;
    Ok(json!({"applied": true}))
}

pub(super) fn exec_reset_temp_limit(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // --slot N: restore that thermal-policy slot's throttle curve to
    // stock (companion of set-temp-limit --nvapi --slot); without
    // --slot reset the documented NVAPI sensor limits.
    if let Some(raw) = option_one(invocation, "slot") {
        let slot = parse_usize(raw, "--slot")?;
        if slot >= 16 {
            return Err(CliError::new(format!("--slot {slot} out of range (0..15)")));
        }
        let stock = run(target, ResetNvapiThermalPolicyCurve { slot })?.output;
        return Ok(json!({
            "applied": true,
            "lane": "target-rmw",
            "slot": slot,
            "stock_c": stock,
            "note": "throttle curve restored to stock (f(live temp-limit readback))",
        }));
    }
    run(target, ResetNvapiSensorLimits)?;
    Ok(json!({"applied": true}))
}

pub(super) fn exec_reset_legacy_gpc_rail_overvolt_limit(
    target: &GpuTarget<'_>,
) -> CliResult<Value> {
    run(target, ResetLegacyGpcRailOvervoltLimit)?;
    Ok(json!({"applied": true}))
}

pub(super) fn exec_reset_pstate_global_freq_offset(
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    // Bulk-clear every touched (pstate, domain) offset pair by
    // default; --domain filters the reset to one clock domain
    // (only that domain's offsets are set back to 0).
    let domain_filter = option_one(invocation, "domain")
        .map(parse_domain)
        .transpose()?;
    let info = run(target, QueryGpuInfo)?.output;
    let mut offsets = info
        .pstate_limits
        .iter()
        .flat_map(|(&pstate, limits)| {
            limits
                .iter()
                .filter(|&(_, info)| info.frequency_delta.is_some())
                .map(move |(&domain, _)| (pstate, domain))
        })
        .collect::<Vec<_>>();
    if let Some(domain) = domain_filter {
        offsets.retain(|&(_, d)| d == domain);
        if offsets.is_empty() {
            return Err(CliError::new(format!(
                "no P-State clock offsets set for domain {}",
                domain_label(domain)
            )));
        }
    }
    run(target, ResetPstateGlobalFreqOffset { offsets })?;
    Ok(json!({
        "applied": true,
        "domain": domain_filter.map(domain_label).unwrap_or("all"),
    }))
}

pub(super) fn exec_reset_public_gpc_rail_volt_boost(target: &GpuTarget<'_>) -> CliResult<Value> {
    run(
        target,
        SetVoltageBoost {
            boost: Percentage(0),
        },
    )?;
    Ok(json!({"applied": true, "voltage_boost_percent": 0}))
}

#[cfg(test)]
mod vbios_linux_readout_tests {
    use super::linux_vbios_readout_meta;

    fn fix_checksum(buf: &mut [u8], start: usize, size: usize) {
        let end = start + size;
        buf[end - 1] = 0;
        let sum = buf[start..end].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        buf[end - 1] = sum.wrapping_neg();
    }

    fn push_pcir(buf: &mut Vec<u8>, code: u8, last: bool, blocks: u16) {
        let start = buf.len();
        let size = usize::from(blocks) * 512;
        buf.resize(start + size, 0);
        buf[start..start + 2].copy_from_slice(&[0x55, 0xAA]);
        buf[start + 0x18..start + 0x1A].copy_from_slice(&0x40u16.to_le_bytes());
        let h = start + 0x40;
        buf[h..h + 4].copy_from_slice(b"PCIR");
        buf[h + 4..h + 6].copy_from_slice(&0x10DEu16.to_le_bytes());
        buf[h + 6..h + 8].copy_from_slice(&0x1E07u16.to_le_bytes());
        buf[h + 0x0A..h + 0x0C].copy_from_slice(&0x18u16.to_le_bytes());
        buf[h + 0x10..h + 0x12].copy_from_slice(&blocks.to_le_bytes());
        buf[h + 0x14] = code;
        buf[h + 0x15] = if last { 0x80 } else { 0 };
        fix_checksum(buf, start, size);
    }

    #[test]
    fn linux_option_rom_metadata_reports_checksums_chain_and_truncation_warning() {
        let mut img = Vec::new();
        push_pcir(&mut img, 0, false, 1); // legacy 0x0..0x200
        push_pcir(&mut img, 3, true, 2); // EFI 0x200..0x600
        let meta = linux_vbios_readout_meta(&img);
        assert!(meta.checksums_ok);
        assert_eq!(meta.image_len, 0x600);
        assert_eq!(meta.image_cap, None);
        assert_eq!(meta.requested_image_cap, None);
        assert_eq!(meta.driver_capped, None);
        assert_eq!(meta.scope, "linux_sysfs_pci_rom");
        assert_eq!(meta.chain.len(), 2);
        assert_eq!(meta.chain[0]["kind"], "PCIR");
        assert_eq!(meta.chain[1]["image_type"], 3);
        assert_eq!(meta.chain[1]["checksum_ok"], true);
        assert!(
            meta.warnings
                .iter()
                .any(|w| w.contains("no NPDS/E0 data image")),
            "{:?}",
            meta.warnings
        );
        // Corrupting one payload byte flips checksums_ok and warns.
        img[0x100] ^= 0xFF;
        let meta = linux_vbios_readout_meta(&img);
        assert!(!meta.checksums_ok);
        assert_eq!(meta.chain[0]["checksum_ok"], false);
        assert!(
            meta.warnings
                .iter()
                .any(|w| w.contains("additive checksum invalid")),
            "{:?}",
            meta.warnings
        );
    }
}

#[cfg(test)]
mod review_fix_helpers_tests {
    use super::*;

    #[test]
    fn thermal_range_plausibility_gate_accepts_plausible_ranges_and_rejects_sentinels() {
        // H200 observed ranges (Q8 raw = C * 256).
        assert!(thermal_range_plausible_q8(-41 * 256, 149 * 256));
        assert!(thermal_range_plausible_q8(0, 127 * 256));
        assert!(thermal_range_plausible_q8(-50 * 256, 200 * 256));
        // H200 ch6 sentinel [-256, 255] C must be rejected.
        assert!(!thermal_range_plausible_q8(-256 * 256, 255 * 256));
        // Bounds and ordering.
        assert!(!thermal_range_plausible_q8(-51 * 256, 100 * 256));
        assert!(!thermal_range_plausible_q8(0, 201 * 256));
        assert!(!thermal_range_plausible_q8(100 * 256, 100 * 256));
        assert!(!thermal_range_plausible_q8(100 * 256, 50 * 256));
    }

    #[test]
    fn thermal_channel_range_fields_split_plausible_and_rejected() {
        // Plausible range: raw Q8 + verdict + Celsius range, no note.
        let mut plausible = json!({"channel": 0});
        attach_thermal_range_fields(&mut plausible, -41 * 256, 149 * 256);
        assert_eq!(plausible["range_raw_q8"], json!([-41 * 256, 149 * 256]));
        assert_eq!(plausible["range_plausible"], json!(true));
        assert_eq!(plausible["range_c"], json!([-41, 149]));
        assert!(plausible.get("range_note").is_none());

        // Rejected H200 ch6 sentinel: raw Q8 + verdict false + note, no range_c.
        let mut rejected = json!({"channel": 6});
        attach_thermal_range_fields(&mut rejected, -256 * 256, 255 * 256);
        assert_eq!(rejected["range_raw_q8"], json!([-256 * 256, 255 * 256]));
        assert_eq!(rejected["range_plausible"], json!(false));
        assert!(rejected.get("range_c").is_none());
        assert_eq!(
            rejected["range_note"],
            json!(
                "raw Q8 range rejected by plausibility gate (need -50..200 C bounds and max > min); range_c omitted"
            )
        );

        // Zero/zero payload omits every range field (previous behavior).
        let mut zero = json!({"channel": 7});
        attach_thermal_range_fields(&mut zero, 0, 0);
        for key in ["range_raw_q8", "range_plausible", "range_c", "range_note"] {
            assert!(zero.get(key).is_none(), "{key} should be absent: {zero}");
        }
    }

    #[test]
    fn ecc_provenance_fails_closed_when_fallback_declined() {
        // Supported ECC whose NVAPI payload is all-zero while the NVML
        // fallback was unavailable/declined: errors must be null + source
        // unavailable + explicit note, not fake measured zeros.
        let mut ecc = serde_json::Map::new();
        ecc.insert("supported".into(), json!(true));
        ecc.insert("enabled".into(), json!(true));
        ecc.insert(
            "errors".into(),
            json!({
                "current": {"single_bit_errors": 0, "double_bit_errors": 0},
                "aggregate": {"single_bit_errors": 0, "double_bit_errors": 0}
            }),
        );
        assert!(apply_linux_ecc_provenance(&mut ecc, "unavailable", None));
        assert_eq!(ecc["errors_source"], json!("unavailable"));
        assert_eq!(ecc["errors"], Value::Null);
        assert!(
            ecc["note"]
                .as_str()
                .unwrap()
                .contains("unavailable, not measured zeros")
        );
        // Existing supported/enabled semantics are preserved.
        assert_eq!(ecc["supported"], json!(true));
        assert_eq!(ecc["enabled"], json!(true));

        // A missing payload is treated as unavailable regardless of the
        // reported source label.
        let mut ecc = serde_json::Map::new();
        assert!(apply_linux_ecc_provenance(&mut ecc, "nvml", None));
        assert_eq!(ecc["errors_source"], json!("unavailable"));
        assert_eq!(ecc["errors"], Value::Null);

        // NVAPI and NVML sources keep their counters and carry no fail-closed
        // note.
        for (source, counters) in [
            (
                "nvapi",
                json!({"current": {"single_bit_errors": 3}, "aggregate": {}}),
            ),
            (
                "nvml",
                json!({"current": {"single_bit_errors": 0}, "aggregate": {"double_bit_errors": 46}}),
            ),
        ] {
            let mut ecc = serde_json::Map::new();
            ecc.insert("supported".into(), json!(true));
            assert!(!apply_linux_ecc_provenance(
                &mut ecc,
                source,
                Some(counters.clone())
            ));
            assert_eq!(ecc["errors_source"], json!(source));
            assert_eq!(ecc["errors"], counters);
            assert!(ecc.get("note").is_none());
        }
    }

    #[test]
    fn power_control_unit_marks_non_current_unbounded_sentinel_raw() {
        // Writable SET-sanctioned rows keep their known units.
        assert_eq!(
            power_control_row_unit(true, 0, false, false, false),
            ("mW", "power")
        );
        assert_eq!(
            power_control_row_unit(true, 23, false, false, false),
            ("mA", "current")
        );
        // Any matched unbounded sentinel is not a real limit: even a
        // current-like policy reports raw/raw so unit fields agree with the
        // display path ("raw (not a real limit)").
        assert_eq!(
            power_control_row_unit(false, 14, true, true, true),
            ("raw", "raw")
        );
        // H200 ch12-like non-current policy with the same 5001000 sentinel:
        // no trustworthy unit, so raw/raw instead of mW/power.
        assert_eq!(
            power_control_row_unit(false, 14, true, false, true),
            ("raw", "raw")
        );
        // Non-sentinel current-like mirror rows keep mA/current.
        assert_eq!(
            power_control_row_unit(false, 14, true, true, false),
            ("mA", "current")
        );
        // Non-sentinel power mirror rows keep mW/power.
        assert_eq!(
            power_control_row_unit(false, 14, true, false, false),
            ("mW", "power")
        );
        // Unmatched GB10 policyId-25 and unknown rows.
        assert_eq!(
            power_control_row_unit(false, 25, false, false, false),
            ("mA", "current")
        );
        assert_eq!(
            power_control_row_unit(false, 7, false, false, false),
            ("n/a", "unknown")
        );
    }

    #[test]
    fn power_control_class_note_is_generation_neutral() {
        let writable = power_control_class_note(2, true);
        assert!(writable.contains("Blackwell and Hopper/580"), "{writable}");
        assert!(!writable.contains("2 = Blackwell"), "{writable}");
        let mirror = power_control_class_note(2, false);
        assert!(mirror.contains("Blackwell and Hopper/580"), "{mirror}");
        assert!(!mirror.contains("class 2 = Blackwell"), "{mirror}");
        let class1 = power_control_class_note(1, false);
        assert!(class1.contains("class 1 = mVolt INFO-probe"), "{class1}");
    }

    #[test]
    fn perf_policy_timer_annotations_keep_raw_values_and_add_kinds() {
        let mut out = json!({
            "timer_ns": 1_798_460_669_145_192_992u64,
            "policy_timers_ns": [1_100_363_550_873_472u64],
        });
        annotate_perf_policy_timers(&mut out);
        assert_eq!(out["timer_ns"], json!(1_798_460_669_145_192_992u64));
        assert_eq!(out["policy_timers_ns"], json!([1_100_363_550_873_472u64]));
        assert_eq!(out["timer_ns_kind"], json!("unix_epoch"));
        assert_eq!(out["policy_timers_ns_kind"], json!("boot_uptime"));
        let note = out["timer_note"].as_str().unwrap();
        // Note reflects the observation basis and uncertainty rather than
        // asserting universal clock semantics.
        assert!(note.contains("appears to be"), "{note}");
        assert!(
            note.contains("observed on Linux 580 H200 and Windows 621.01"),
            "{note}"
        );
        assert!(note.contains("unconfirmed"), "{note}");
        assert!(note.contains("raw values are preserved"), "{note}");
        assert!(note.contains("do not compare"), "{note}");
        assert!(note.contains("Unix-epoch"), "{note}");
        assert!(note.contains("boot-uptime"), "{note}");
    }

    #[test]
    fn voltage_table_empty_success_marker_detects_empty_entries_only() {
        let empty = json!({"voltage_table": {"entries": [], "flags": 0}});
        assert!(voltage_table_is_empty_success(empty.get("voltage_table")));
        let nonempty = json!({"voltage_table": {"entries": [{"voltage_uv": 800000}], "flags": 0}});
        assert!(!voltage_table_is_empty_success(
            nonempty.get("voltage_table")
        ));
        let missing_entries = json!({"voltage_table": {"flags": 0}});
        assert!(!voltage_table_is_empty_success(
            missing_entries.get("voltage_table")
        ));
        let null = json!({"voltage_table": null});
        assert!(!voltage_table_is_empty_success(null.get("voltage_table")));
    }
}
