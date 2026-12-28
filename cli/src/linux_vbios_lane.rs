//! Linux B′ 车道（GSP override payload + 内核补丁模块）。
//!
//! GPU 无关系统级命令（/proc + /sys + 文件面 + 少量 shell），不经 target
//! 管线、无 OperationKind。整个模块仅在 Linux 编译；Windows CLI 只保留
//! 平台拒绝桩，不编译 core::linux_vbios / core::module_patch。
//! NVOC_LINUX_VBIOS_ROOT 可在 Linux 上把 root 指向假机树做 dry-run 预演。

use super::*;

fn linux_vbios_root() -> std::path::PathBuf {
    std::env::var_os("NVOC_LINUX_VBIOS_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/"))
}

/// Read `NVIDIA_VERSION = <x>` from an open-gpu-kernel-modules tree's
/// `version.mk` (same source as core's build_module probe, read-only here so
/// the CLI can refuse a mismatched source before patching/building).
pub(super) fn source_tree_driver_version(source: &std::path::Path) -> Option<String> {
    let text = std::fs::read_to_string(source.join("version.mk")).ok()?;
    text.lines().find_map(|line| {
        line.trim()
            .strip_prefix("NVIDIA_VERSION = ")
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
    })
}

/// Extract the installed driver version from `/proc/driver/nvidia/version`
/// under `root` (e.g. `620.73.04`).
pub(super) fn installed_driver_version(root: &std::path::Path) -> Option<String> {
    let text = std::fs::read_to_string(root.join("proc/driver/nvidia/version")).ok()?;
    text.split_whitespace().find_map(|token| {
        let trimmed = token.trim_matches(|c: char| !c.is_ascii_digit() && c != '.');
        if trimmed.matches('.').count() >= 1
            && trimmed.chars().any(|c| c.is_ascii_digit())
            && trimmed.chars().all(|c| c.is_ascii_digit() || c == '.')
        {
            Some(trimmed.to_string())
        } else {
            None
        }
    })
}

/// Valid nvidia-smi power summary query (`power.min_limit` /
/// `power.max_limit` / `power.limit` / `power.default_limit`). CLI fallback
/// for get-vbios-payload-status when the core status report returned None;
/// only invoked for the default root `/` (never for a fake/alternate root).
fn query_valid_nvidia_smi_power_summary() -> Option<String> {
    let output = std::process::Command::new("nvidia-smi")
        .args([
            "--query-gpu=index,pci.bus_id,name,power.min_limit,power.max_limit,power.limit,power.default_limit",
            "--format=csv,noheader",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// Resolve the target's NVML minor to its BDF and read the PCI sysfs ROM.
/// Used by `get-vbios` on Linux (the NVAPI image escape has no GSP-RM
/// implementation).
pub(super) fn read_sysfs_vbios_image(target: &GpuTarget<'_>) -> CliResult<(Vec<u8>, String)> {
    let minor = nvoc_core::nvml::query_nvml_minor_number(target.nvml()?, target.id.0)
        .map_err(|e| CliError::new(format!("get-vbios: NVML minor ({e})")))?;
    let root = linux_vbios_root();
    let bdf = nvoc_core::linux_vbios::bdf_for_minor(&root, minor)
        .map_err(|e| CliError::new(format!("get-vbios: {e}")))?;
    let image = match nvoc_core::linux_vbios::read_sysfs_rom(&root, &bdf) {
        Ok(image) => image,
        Err(e) => {
            // No raw image on this platform (e.g. GB10 has no ROM BAR).
            // NVML still knows the version string — report it so the
            // failure is actionable rather than bare.
            let version = nvoc_core::nvml::query_nvml_vbios_version(target.nvml()?, target.id.0)
                .unwrap_or_else(|| "unknown".to_owned());
            return Err(CliError::new(format!(
                "get-vbios: sysfs rom read for {bdf}: {e} (NVML VBIOS version: {version})"
            )));
        }
    };
    Ok((image, bdf))
}

pub(super) fn render_linux_vbios_payload_invocation(
    invocation: &Invocation,
) -> CliResult<RunOutput> {
    let root = linux_vbios_root();
    match invocation.command {
        Some(Command::SetVbiosPayload) => render_set_vbios_payload(invocation, &root),
        Some(Command::ResetVbiosPayload) => render_reset_vbios_payload(invocation, &root),
        Some(Command::GetVbiosPayloadStatus) => render_get_vbios_payload_status(invocation, &root),
        Some(Command::BuildVbiosModule) => render_build_vbios_module(invocation, &root),
        _ => unreachable!("linux vbios short-circuit covers only its four commands"),
    }
}

/// Linux lane 的补丁选项解析（与 set-vbios-override 同语义子集）。
pub(super) fn parse_linux_patch_set(
    invocation: &Invocation,
) -> CliResult<nvoc_core::linux_vbios::VbiosPatchSet> {
    let mut set = nvoc_core::linux_vbios::VbiosPatchSet::default();
    if let Some(w) = invocation
        .options
        .get("power-max-w")
        .and_then(|v| v.first())
    {
        let watts: f64 = w
            .parse()
            .map_err(|e| CliError::new(format!("--power-max-w: {e}")))?;
        set.power_peak_mw = Some((watts * 1000.0).round() as u32);
    }
    let (power_minimum_mw, power_default_mw, power_policy_override) =
        parse_power_limit_opts(invocation)?;
    set.power_minimum_mw = power_minimum_mw;
    set.power_default_mw = power_default_mw;
    set.power_policy_override = power_policy_override;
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
            set.voltage_walls_mv.push((role, mv));
        }
    }
    for spec in invocation
        .options
        .get("thermal-temps")
        .into_iter()
        .flatten()
    {
        let (idx, temps) = spec.split_once(':').ok_or_else(|| {
            CliError::new(format!("--thermal-temps {spec:?}: expected INDEX:C1,C2,C3"))
        })?;
        let idx: usize = idx
            .parse()
            .map_err(|e| CliError::new(format!("--thermal-temps: {e}")))?;
        let mut vals = [0i16; 3];
        for (i, part) in temps.split(',').enumerate().take(3) {
            vals[i] = (part
                .trim()
                .parse::<f64>()
                .map_err(|e| CliError::new(format!("--thermal-temps: {e}")))?
                * 32.0)
                .round() as i16;
        }
        set.thermal_temps.push((idx, vals));
    }
    // Help/Windows lane use MHz; the patch functions store kHz — multiply here
    // (the raw-value form was a 1000x unit bug on the Linux lane).
    for spec in invocation
        .options
        .get("factory-clock")
        .into_iter()
        .flatten()
    {
        let (idx, mhz) = spec.split_once(':').ok_or_else(|| {
            CliError::new(format!("--factory-clock {spec:?}: expected INDEX:MHZ"))
        })?;
        set.factory_clock_khz.push((
            idx.parse()
                .map_err(|e| CliError::new(format!("--factory-clock: {e}")))?,
            (mhz.trim()
                .parse::<f64>()
                .map_err(|e| CliError::new(format!("--factory-clock: {e}")))?
                * 1000.0)
                .round() as i64,
        ));
    }
    for spec in invocation
        .options
        .get("factory-offset")
        .into_iter()
        .flatten()
    {
        let (idx, mhz) = spec.split_once(':').ok_or_else(|| {
            CliError::new(format!("--factory-offset {spec:?}: expected INDEX:MHZ"))
        })?;
        set.factory_offset_khz.push((
            idx.parse()
                .map_err(|e| CliError::new(format!("--factory-offset: {e}")))?,
            (mhz.trim()
                .parse::<f64>()
                .map_err(|e| CliError::new(format!("--factory-offset: {e}")))?
                * 1000.0)
                .round() as i64,
        ));
    }
    for spec in invocation.options.get("factory-flag").into_iter().flatten() {
        set.factory_flags.push(parse_factory_flag(spec)?);
    }
    // P0 是 ID 0x0F 的特化；解析走同一套 triplet 语义。
    if let Some(spec) = invocation.options.get("pascal-p0").and_then(|v| v.first()) {
        set.pascal_p0_limits = Some(parse_profile_limits(&format!("15:{spec}"), "--pascal-p0")?.1);
    }
    for spec in invocation
        .options
        .get("pascal-profile")
        .into_iter()
        .flatten()
    {
        set.pascal_profile_limits
            .push(parse_profile_limits(spec, "--pascal-profile")?);
    }
    if let Some(spec) = invocation.options.get("vp-p0").and_then(|v| v.first()) {
        set.vp_p0_limits = Some(parse_profile_limits(&format!("15:{spec}"), "--vp-p0")?.1);
    }
    for spec in invocation.options.get("vp-profile").into_iter().flatten() {
        set.vp_profile_limits
            .push(parse_profile_limits(spec, "--vp-profile")?);
    }
    for spec in invocation.options.get("fan-max").into_iter().flatten() {
        let (ch, level) = spec
            .split_once(':')
            .map(|(a, b)| (a, Some(b)))
            .unwrap_or((spec, None));
        let ch: usize = ch
            .parse()
            .map_err(|e| CliError::new(format!("--fan-max: {e}")))?;
        let level = match level {
            Some(v) => {
                let n: u16 = v
                    .trim()
                    .parse()
                    .map_err(|e| CliError::new(format!("--fan-max: {e}")))?;
                // 无 clamp（用户裁定）：duty 字节语义由卡/驱动裁。
                Some(u8::try_from(n).map_err(|_| {
                    CliError::new(format!("--fan-max level {n}% exceeds the u8 duty byte"))
                })?)
            }
            None => None,
        };
        set.fan_force.push((ch, level));
    }
    for spec in invocation
        .options
        .get("perf-cf-target")
        .into_iter()
        .flatten()
    {
        let (idx, raw) = spec.split_once(':').ok_or_else(|| {
            CliError::new(format!("--perf-cf-target {spec:?}: expected INDEX:RAW"))
        })?;
        let raw: u32 = match raw.trim().strip_prefix("0x") {
            Some(hex) => u32::from_str_radix(hex, 16)
                .map_err(|e| CliError::new(format!("--perf-cf-target: {e}")))?,
            None => raw
                .trim()
                .parse()
                .map_err(|e| CliError::new(format!("--perf-cf-target: {e}")))?,
        };
        set.perf_cf_targets.push((
            idx.parse()
                .map_err(|e| CliError::new(format!("--perf-cf-target: {e}")))?,
            raw,
        ));
    }
    for spec in invocation
        .options
        .get("perf-cf-policy")
        .into_iter()
        .flatten()
    {
        let (idx, state) = spec.split_once(':').ok_or_else(|| {
            CliError::new(format!("--perf-cf-policy {spec:?}: expected INDEX:ON|OFF"))
        })?;
        let active = match state.trim().to_ascii_lowercase().as_str() {
            "on" | "1" | "true" => true,
            "off" | "0" | "false" => false,
            other => {
                return Err(CliError::new(format!(
                    "--perf-cf-policy state {other:?}: expected ON|OFF"
                )));
            }
        };
        set.perf_cf_policies.push((
            idx.parse()
                .map_err(|e| CliError::new(format!("--perf-cf-policy: {e}")))?,
            active,
        ));
    }
    if let Some(v) = invocation
        .options
        .get("pascal-ladder")
        .and_then(|v| v.first())
    {
        let mhz: f64 = v
            .trim()
            .parse()
            .map_err(|e| CliError::new(format!("--pascal-ladder: {e}")))?;
        // 无 clamp（用户裁定）：编码域检查在 patch fn（u32 fixed-point）。
        set.pascal_ladder_mhz = Some(mhz);
    }
    if let Some(v) = invocation
        .options
        .get("vp-ladder-max")
        .and_then(|v| v.first())
    {
        let mhz: f64 = v
            .trim()
            .parse()
            .map_err(|e| CliError::new(format!("--vp-ladder-max: {e}")))?;
        // 无 clamp；编码域检查在 plan fn（14-bit MHz）。
        set.vp_ladder_mhz = Some(mhz);
    }
    if let Some(spec) = invocation
        .options
        .get("vf-offset-range")
        .and_then(|v| v.first())
    {
        set.vf_offset_range = Some(parse_vf_offset_range(spec)?);
    }
    if let Some(raw) = invocation.options.get("vf-domain").and_then(|v| v.first()) {
        set.vf_domain = parse_usize(raw, "--vf-domain")?;
    }
    Ok(set)
}

fn render_set_vbios_payload(invocation: &Invocation, root: &Path) -> CliResult<RunOutput> {
    let patch = parse_linux_patch_set(invocation)?;
    let mode = invocation
        .options
        .get("mode")
        .and_then(|v| v.first())
        .map(String::as_str)
        .unwrap_or("none");
    let req = nvoc_core::linux_vbios::SetRequest {
        device: invocation
            .options
            .get("device")
            .and_then(|v| v.first())
            .cloned(),
        image: match invocation.options.get("image").and_then(|v| v.first()) {
            Some(path) => Some(
                std::fs::read(path)
                    .map_err(|e| CliError::new(format!("failed to read --image {path:?}: {e}")))?,
            ),
            None => None,
        },
        payload: match invocation.options.get("payload").and_then(|v| v.first()) {
            Some(path) => {
                Some(std::fs::read(path).map_err(|e| {
                    CliError::new(format!("failed to read --payload {path:?}: {e}"))
                })?)
            }
            None => None,
        },
        patch,
        mode: nvoc_core::linux_vbios::ApplyMode::parse(mode)?,
        assume_yes: invocation.options.contains_key("yes"),
        auto_apply: invocation.options.contains_key("auto-apply"),
        auto_apply_polls: 20,
        dry_run: invocation.options.contains_key("dry-run"),
    };
    let out = nvoc_core::linux_vbios::set_vbios_payload(root, &req)
        .map_err(|e| CliError::new(format!("set-vbios-payload: {e}")))?;
    let apply_requested = out.mode.as_str() != "none";
    let apply_failed = !out.dry_run
        && (out.rolled_back || (apply_requested && !out.applied && out.mode.as_str() != "none"));
    let exit_code = i32::from(apply_failed);
    match invocation.output {
        OutputFormat::Json => Ok(RunOutput {
            rendered: serde_json::to_string(&json!({
                "device": {"bdf": out.device.bdf, "vendor": out.device.vendor, "device": out.device.device, "model": out.device.model},
                "payload_path": out.payload_path,
                "payload_size": out.payload_size,
                "payload_sha256": out.payload_sha256,
                "legacy_offset": out.legacy_offset,
                "legacy_length": out.legacy_length,
                "cut_at": out.cut_at,
                "tail_trimmed": out.tail_trimmed,
                "checksum_repaired": out.checksum_repaired,
                "conf_path": out.conf_path,
                "conf_devices": out.conf_devices,
                "mode": out.mode.as_str(),
                "applied": out.applied,
                "apply_failed": apply_failed,
                "rolled_back": out.rolled_back,
                "dry_run": out.dry_run,
                "notes": out.notes,
            }))?,
            exit_code,
        }),
        OutputFormat::Human => {
            let mut text = vec![format!(
                "set-vbios-payload [{}] {} — {}",
                out.mode.as_str(),
                out.device.bdf,
                out.device.model
            )];
            text.push(format!(
                "  payload: {} ({} bytes, sha256 {}…)",
                out.payload_path,
                out.payload_size,
                &out.payload_sha256[..16.min(out.payload_sha256.len())]
            ));
            if out.cut_at.is_some() {
                text.push(format!(
                    "  first-bank cut at {:#x}, tail trimmed {} bytes",
                    out.cut_at.unwrap_or(0),
                    out.tail_trimmed
                ));
            }
            text.push(format!(
                "  conf: {} ({})",
                out.conf_path,
                out.conf_devices.join(", ")
            ));
            for n in &out.notes {
                text.push(format!("  note: {n}"));
            }
            if out.dry_run {
                text.push("  DRY RUN — nothing written".to_string());
            } else if out.rolled_back {
                text.push(
                    "  ROLLED BACK this run's payload/conf changes — verify driver state and logs                      (see notes)"
                        .to_string(),
                );
            } else if out.applied {
                text.push(
                    "  device returned — verify dmesg `vbios_override` lines, nvidia-smi                      -q -d POWER, and GSP behavior (device-up alone is not GSP acceptance)"
                        .to_string(),
                );
            } else if apply_failed {
                text.push(
                    "  apply FAILED — the payload/conf are staged but the driver was not reloaded; \
                     see notes; rollback = reset-vbios-payload"
                        .to_string(),
                );
            }
            Ok(RunOutput {
                rendered: text.join("\n"),
                exit_code,
            })
        }
    }
}

fn render_reset_vbios_payload(invocation: &Invocation, root: &Path) -> CliResult<RunOutput> {
    let mode = invocation
        .options
        .get("mode")
        .and_then(|v| v.first())
        .map(String::as_str)
        .unwrap_or("reload");
    let out = nvoc_core::linux_vbios::reset_vbios_payload_with_assume_yes(
        root,
        invocation
            .options
            .get("device")
            .and_then(|v| v.first())
            .map(String::as_str),
        nvoc_core::linux_vbios::ApplyMode::parse(mode)?,
        invocation.options.contains_key("yes"),
        invocation.options.contains_key("dry-run"),
    )
    .map_err(|e| CliError::new(format!("reset-vbios-payload: {e}")))?;
    let apply_requested = out.mode.as_str() != "none";
    let apply_failed =
        !out.dry_run && apply_requested && !out.applied && !out.conf_devices_before.is_empty();
    let exit_code = i32::from(apply_failed);
    match invocation.output {
        OutputFormat::Json => Ok(RunOutput {
            rendered: serde_json::to_string(&json!({
                "removed": out.removed,
                "conf_devices_before": out.conf_devices_before,
                "mode": out.mode.as_str(),
                "applied": out.applied,
                "apply_failed": apply_failed,
                "dry_run": out.dry_run,
                "notes": out.notes,
            }))?,
            exit_code,
        }),
        OutputFormat::Human => {
            let mut text = vec![format!("reset-vbios-payload [{}]", out.mode.as_str())];
            for r in &out.removed {
                text.push(format!("  removed: {r}"));
            }
            for n in &out.notes {
                text.push(format!("  note: {n}"));
            }
            if out.dry_run {
                text.push("  DRY RUN — nothing written".to_string());
            } else if out.applied {
                text.push(
                    "  reset applied — stock VBIOS is back (verify with nvidia-smi)".to_string(),
                );
            } else if apply_failed {
                text.push(format!(
                    "  files removed, but the {} apply failed — see notes above; the running \
                     driver may still hold the prior module state",
                    out.mode.as_str()
                ));
            } else {
                text.push("  files removed; takes effect at the next driver load".to_string());
            }
            Ok(RunOutput {
                rendered: text.join("\n"),
                exit_code,
            })
        }
    }
}

fn render_get_vbios_payload_status(invocation: &Invocation, root: &Path) -> CliResult<RunOutput> {
    let mut st = nvoc_core::linux_vbios::status(root)
        .map_err(|e| CliError::new(format!("get-vbios-payload-status: {e}")))?;
    // F20: core's power summary query used the invalid fields power.min /
    // power.max (nvidia-smi rc=2 on 620.73.04). Recover the summary here with
    // the valid min_limit/max_limit fields and record the provenance.
    let mut power_summary_source = if st.power_summary.is_some() {
        "core-status"
    } else {
        "unavailable"
    };
    if st.power_summary.is_none() {
        if root == Path::new("/") {
            if let Some(summary) = query_valid_nvidia_smi_power_summary() {
                st.power_summary = Some(summary);
                power_summary_source = "cli-valid-fields";
                st.notes.push(
                    "power_summary recovered with valid nvidia-smi power.min_limit/power.max_limit \
                     fields (core status returned none)"
                        .to_string(),
                );
            } else {
                st.notes.push(
                    "power_summary unavailable: nvidia-smi power-limit query failed even with valid \
                     power.*_limit fields (driver may report N/A or nvidia-smi is absent)"
                        .to_string(),
                );
            }
        } else {
            // Never query the host's nvidia-smi when NVOC_LINUX_VBIOS_ROOT points
            // at a fake/alternate machine tree.
            st.notes.push(
                "power_summary unavailable in the requested root; host nvidia-smi fallback \
                 skipped because NVOC_LINUX_VBIOS_ROOT is not /"
                    .to_string(),
            );
        }
    }
    match invocation.output {
        OutputFormat::Json => Ok(RunOutput {
            rendered: serde_json::to_string(&json!({
                "driver_version": st.driver_version,
                "kernel": st.kernel,
                "module_path": st.module_path,
                "patched_module": st.patched_module,
                "installed_module_srcversion": st.installed_module_srcversion,
                "loaded_module_srcversion": st.loaded_module_srcversion,
                "loaded_patched_module": st.loaded_patched_module,
                "loaded_params_match_conf": st.loaded_params_match_conf,
                "gpus": st.gpus.iter().map(|g| json!({
                    "bdf": g.bdf, "vendor": g.vendor, "device": g.device, "model": g.model,
                })).collect::<Vec<_>>(),
                "conf_path": st.conf_path,
                "conf_devices": st.conf_devices.iter().map(|d| json!({
                    "bdf": d.bdf, "size": d.size, "image_rel": d.image_rel,
                })).collect::<Vec<_>>(),
                "payloads": st.payloads.iter().map(|p| json!({
                    "name": p.name, "size": p.size, "sha256": p.sha256,
                    "expected_sha": p.expected_sha,
                    "sha_matches_name": p.sha_matches_name,
                    "referenced": p.referenced,
                    "stale": p.stale,
                })).collect::<Vec<_>>(),
                "sha_mismatches": st.sha_mismatches,
                "stale_payloads": st.stale_payloads,
                "override_log": st.override_log,
                "power_summary": st.power_summary,
                "power_summary_source": power_summary_source,
                "notes": st.notes,
            }))?,
            exit_code: 0,
        }),
        OutputFormat::Human => {
            let mut text = vec!["get-vbios-payload-status (Linux GSP override lane)".to_string()];
            text.push(format!(
                "  driver: {}  kernel: {}",
                st.driver_version.as_deref().unwrap_or("?"),
                st.kernel.as_deref().unwrap_or("?")
            ));
            text.push(format!(
                "  module (installed): {} — override patch marker: {}",
                st.module_path.as_deref().unwrap_or("?"),
                if st.patched_module {
                    "present"
                } else {
                    "MISSING (run build-vbios-module)"
                }
            ));
            match st.loaded_patched_module {
                Some(true) => text.push(format!(
                    "  loaded module: installed patched module active (srcversion {})",
                    st.loaded_module_srcversion.as_deref().unwrap_or("?")
                )),
                Some(false) => text.push(format!(
                    "  loaded module: NOT the installed patched module (loaded srcversion {}, \
                     installed {}) — reload required",
                    st.loaded_module_srcversion.as_deref().unwrap_or("?"),
                    st.installed_module_srcversion.as_deref().unwrap_or("?")
                )),
                None => text.push(format!(
                    "  loaded module: patch state unknown (loaded srcversion {})",
                    st.loaded_module_srcversion.as_deref().unwrap_or("?")
                )),
            }
            match st.loaded_params_match_conf {
                Some(true) => text.push("  loaded params: match nvoc-vbios.conf".to_string()),
                Some(false) => text.push(
                    "  loaded params: DO NOT match nvoc-vbios.conf — reload required; \
                     --mode hot cannot apply conf changes"
                        .to_string(),
                ),
                None => {}
            }
            for g in &st.gpus {
                text.push(format!(
                    "  gpu {} {:04x}:{:04x} {}",
                    g.bdf, g.vendor, g.device, g.model
                ));
            }
            if st.conf_devices.is_empty() {
                text.push(format!("  conf: none at {}", st.conf_path));
            } else {
                for d in &st.conf_devices {
                    text.push(format!(
                        "  conf {} → {} ({} bytes)",
                        d.bdf, d.image_rel, d.size
                    ));
                }
            }
            for p in &st.payloads {
                text.push(format!("  payload {} ({} bytes)", p.name, p.size));
            }
            if let Some(summary) = &st.power_summary {
                text.push(format!("  power: {summary}"));
            }
            for l in &st.override_log {
                text.push(format!("  kernel: {l}"));
            }
            for n in &st.notes {
                text.push(format!("  note: {n}"));
            }
            Ok(RunOutput {
                rendered: text.join("\n"),
                exit_code: 0,
            })
        }
    }
}

fn render_build_vbios_module(invocation: &Invocation, root: &Path) -> CliResult<RunOutput> {
    let source = invocation
        .options
        .get("source")
        .and_then(|v| v.first())
        .map(std::path::PathBuf::from);
    let dry_run = invocation.options.contains_key("dry-run");
    let Some(source) = source else {
        // 探测模式：只报驱动版本 + 补丁是否已在位（不需要 --source 树）。
        return Err(CliError::new(
            "build-vbios-module: --source <open-gpu-kernel-modules tree> required (probe: \
             point it at the tree for version/patch-state check)",
        ));
    };
    let force = invocation.options.contains_key("force");
    let source_version = source_tree_driver_version(&source);
    let installed_version = installed_driver_version(root);
    let version_match = match (&source_version, &installed_version) {
        (Some(src), Some(inst)) => Some(src == inst),
        _ => None,
    };
    let version_mismatch_note = match (&source_version, &installed_version) {
        (Some(src), Some(inst)) if src != inst => Some(format!(
            "source tree version {src} does not match installed driver version {inst} — the patched \
             module must match the installed userspace version exactly"
        )),
        _ => None,
    };
    if let Some(note) = &version_mismatch_note
        && !dry_run
        && !force
    {
        return Err(CliError::new(format!(
            "build-vbios-module: {note}; use a matching open-gpu-kernel-modules tree or pass --force"
        )));
    }
    let out = nvoc_core::linux_vbios::build_module(
        root,
        &source,
        invocation
            .options
            .get("jobs")
            .and_then(|v| v.first())
            .and_then(|v| v.parse().ok())
            .unwrap_or(8),
        invocation.options.contains_key("install"),
        invocation.options.contains_key("reload"),
        dry_run,
    )
    .map_err(|e| CliError::new(format!("build-vbios-module: {e}")))?;
    match invocation.output {
        OutputFormat::Json => Ok(RunOutput {
            rendered: serde_json::to_string(&json!({
                "driver_version": out.driver_version,
                "source_tree_driver_version": source_version,
                "installed_driver_version": installed_version,
                "version_match": version_match,
                "version_mismatch_note": version_mismatch_note,
                "force": force,
                "kernel": out.kernel,
                "already_patched": out.patch_report.already_patched,
                "patch_edits": out.patch_report.edits,
                "backups": out.patch_report.backups.iter().map(|p| p.display().to_string()).collect::<Vec<_>>(),
                "built": out.built,
                "installed": out.installed,
                "verified": out.verified,
                "reloaded": out.reloaded,
                "dry_run": out.dry_run,
                "notes": out.notes,
            }))?,
            exit_code: 0,
        }),
        OutputFormat::Human => {
            let mut text = vec![format!(
                "build-vbios-module: driver {} (kernel {})",
                out.driver_version,
                out.kernel.as_deref().unwrap_or("?")
            )];
            if let Some(note) = &version_mismatch_note {
                text.push(format!(
                    "  warning: {note}{}",
                    if force {
                        " (overridden by --force)"
                    } else {
                        ""
                    }
                ));
            }
            text.push(format!(
                "  patch: {} ({} edit(s){})",
                if out.patch_report.already_patched {
                    "already in place"
                } else {
                    "applied"
                },
                out.patch_report.edits.len(),
                if out.patch_report.backups.is_empty() {
                    String::new()
                } else {
                    format!(", {} backup(s)", out.patch_report.backups.len())
                }
            ));
            for b in &out.built {
                text.push(format!("  built: {b}"));
            }
            for i in &out.installed {
                text.push(format!("  installed: {i}"));
            }
            for n in &out.notes {
                text.push(format!("  note: {n}"));
            }
            if out.dry_run {
                text.push("  DRY RUN — nothing executed".to_string());
            } else if out.verified {
                text.push("  verified: modinfo vbios_override_per_gpu=1 — modprobe will now stage the override".to_string());
            }
            Ok(RunOutput {
                rendered: text.join("\n"),
                exit_code: 0,
            })
        }
    }
}
