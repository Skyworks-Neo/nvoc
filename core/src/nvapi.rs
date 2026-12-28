use super::error::Error;
use super::gpu_type::{GpuType, fetch_gpu_type};
use super::nvml::{build_pstate_lock_plan, get_nvml_pstate_info};
use super::result::PstateBaseVoltage;
use super::types::{NvapiLockedVoltageTarget, VfpResetDomain};
use ::nvapi::hi::{
    Celsius, ClockDomain, ClockLockEntry, ClockLockValue, ConnectedIdsFlags, CoolerPolicy,
    CoolerSettings, FanCoolerId, Gpu, Kilohertz, KilohertzDelta, Microvolts, MicrovoltsDelta,
    PState, Percentage, PerfLimitId, PffCurve, VfpPoint,
};
use ::nvapi::{ClockLockMode, DisplayIdsFlags, VoltageDomain};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::iter;
use std::str::FromStr;
use std::thread::sleep;
use std::time::Duration;

/// All seven fields are `Option` — `None` means the driver reported no such
/// limit (e.g. V100 exposes no thermal-policy entries at all). The old code
/// seeded `2047/4095/8191` percent and `127/255/511` C plus a fake
/// 3-point PFF curve as "test placeholders"; those leaked verbatim whenever
/// the underlying tables were empty, so they were removed in favor of
/// faithfully reporting the missing data.
pub type GpuTdpTempLimits = (
    Option<Percentage>,
    Option<Percentage>,
    Option<Percentage>,
    Option<Celsius>,
    Option<Celsius>,
    Option<Celsius>,
    Option<PffCurve>,
);

#[derive(Clone, Copy, Debug)]
pub enum CoolerTarget {
    All,
    Cooler1,
    Cooler2,
}

#[derive(Clone, Copy, Debug)]
pub enum VfpLockRequest {
    VoltagePoint(usize),
    Voltage(Microvolts),
    Frequency {
        domain: ClockDomain,
        upper: Kilohertz,
        lower: Option<Kilohertz>,
    },
}

pub fn query_pstate_base_voltage(
    gpu: &Gpu,
    target_pstate: PState,
) -> Result<PstateBaseVoltage, Error> {
    let pstates = gpu
        .inner()
        .pstates()
        .map_err(|e| Error::from(format!("Failed to read pstates: {:?}", e)))?;

    let target_ps = pstates
        .pstates
        .iter()
        .find(|p| p.id == target_pstate)
        .ok_or_else(|| Error::from(format!("{:?} pstate not found", target_pstate)))?;

    let base_volt = target_ps
        .base_voltages
        .iter()
        .find(|v| v.voltage_domain == VoltageDomain::Core)
        .ok_or_else(|| {
            // An empty baseVoltage table is a clean capability refusal, not
            // an API error: Pstates20 reports numBaseVoltages=0 on Turing /
            // GB10 / some Ada drivers (live RTX 2080 Ti / 620.70.10). Report
            // it as Unsupported so the CLI emits a structured
            // `supported:false` result instead of rc=1.
            let detail = if target_ps.base_voltages.is_empty() {
                "Pstates20 exposes no baseVoltage entries for this P-State"
            } else {
                "no Core baseVoltage entry is present"
            };
            Error::Unsupported(format!(
                "{:?} Core baseVoltage entry not found — {} (the legacy GPC rail overvolt limit is not exposed by this driver)",
                target_pstate, detail
            ))
        })?;

    Ok(PstateBaseVoltage {
        pstate: target_ps.id,
        voltage_domain: base_volt.voltage_domain,
        editable: base_volt.editable,
        voltage: base_volt.voltage,
        delta: base_volt.voltage_delta.value,
        min_delta: base_volt.voltage_delta.range.min,
        max_delta: base_volt.voltage_delta.range.max,
    })
}

pub fn query_displays(gpu: &Gpu, all: bool) -> Result<Vec<super::result::DisplayInfo>, Error> {
    let displays = if all {
        gpu.inner().display_ids_all()
    } else {
        gpu.inner()
            .display_ids_connected(ConnectedIdsFlags::empty())
    }
    .map_err(Error::from)?;

    Ok(displays
        .into_iter()
        .map(|display| {
            let flags = display.flags;
            super::result::DisplayInfo {
                display_id: display.display_id,
                connector: display.connector.to_string(),
                flags_bits: flags.bits(),
                connected: flags.contains(DisplayIdsFlags::CONNECTED),
                physically_connected: flags.contains(DisplayIdsFlags::PHYSICALLY_CONNECTED),
                active: flags.contains(DisplayIdsFlags::ACTIVE),
                os_visible: flags.contains(DisplayIdsFlags::OS_VISIBLE),
                dynamic: flags.contains(DisplayIdsFlags::DYNAMIC),
                mst_root: flags.contains(DisplayIdsFlags::MST_ROOT_NODE),
                wireless: flags.contains(DisplayIdsFlags::WIRELESS),
            }
        })
        .collect())
}

/// 通过 NvAPI_GPU_SetPstates20 的 baseVoltages 字段写入指定 pstate 的核心电压 delta。
/// 适用于 900 系（Maxwell）及更早不支持 ClientVoltRailsSetControl 的 GPU。
/// delta_uv 单位为 μV，正值加压，负值降压，范围由 GPU 自身 voltDelta_uV.{min,max} 决定。
/// target_pstate 指定目标 pstate，默认应传入 PState::P0。
#[allow(clippy::field_reassign_with_default)] // struct literal form fails: NV_GPU_PERF_PSTATES20_INFO V1/V2 type alias mismatch
pub fn set_pstate_base_voltage(
    gpu: &Gpu,
    delta_uv: MicrovoltsDelta,
    target_pstate: PState,
) -> Result<(), Error> {
    use ::nvapi::sys::gpu::pstate as sys_pstate;

    // 1. 先读取当前 pstate 信息，确认目标 pstate 的 baseVoltages 可写并取得允许范围
    let pstates = gpu
        .inner()
        .pstates()
        .map_err(|e| Error::from(format!("Failed to read pstates: {:?}", e)))?;

    let target_ps = pstates
        .pstates
        .iter()
        .find(|p| p.id == target_pstate)
        .ok_or_else(|| Error::from(format!("{:?} pstate not found", target_pstate)))?;

    let base_volt = target_ps
        .base_voltages
        .iter()
        .find(|v| v.voltage_domain == VoltageDomain::Core)
        .ok_or_else(|| {
            Error::from(format!(
            "{:?} Core baseVoltage entry not found — GPU may not support pstate voltage control",
            target_pstate
        ))
        })?;

    if !base_volt.editable {
        return Err(Error::from(format!(
            "{:?} Core baseVoltage is not editable on this GPU",
            target_pstate
        )));
    }

    let range = base_volt.voltage_delta.range;
    if delta_uv.0 < range.min.0 || delta_uv.0 > range.max.0 {
        return Err(Error::from(format!(
            "voltage delta {}μV out of allowed range [{}μV, {}μV]",
            delta_uv.0, range.min.0, range.max.0
        )));
    }

    // 2. 构造最小化的 NV_GPU_PERF_PSTATES20_INFO，只填目标 pstate 的 baseVoltages，不修改时钟
    let mut info = sys_pstate::NV_GPU_PERF_PSTATES20_INFO::default();
    info.bIsEditable = ::nvapi::sys::types::BoolU32::from(true);
    info.numPstates = 1;
    info.numClocks = 0; // 不修改时钟
    info.numBaseVoltages = 1; // 一个核心电压条目

    {
        let pe = &mut info.pstates[0];
        pe.pstateId = target_pstate.value();
        pe.bIsEditable = ::nvapi::sys::types::BoolU32::from(true);

        let ve = &mut pe.baseVoltages[0];
        ve.domainId = VoltageDomain::Core.value();
        ve.bIsEditable = ::nvapi::sys::types::BoolU32::from(true);
        ve.volt_uV = base_volt.voltage.0;
        ve.voltDelta_uV.value = delta_uv.0;
        ve.voltDelta_uV.min = range.min.0;
        ve.voltDelta_uV.max = range.max.0;
    }

    // 3. 调用私有 undocumented API，返回值 0 = NVAPI_OK
    let status =
        unsafe { sys_pstate::undocumented::NvAPI_GPU_SetPstates20(*gpu.inner().handle(), &info) };

    if status != 0 {
        return Err(Error::from(format!(
            "NvAPI_GPU_SetPstates20 failed with status code {}",
            status
        )));
    }

    Ok(())
}

pub fn legacy_p0_core_max_voltage_delta(gpu: &Gpu) -> Result<Option<MicrovoltsDelta>, Error> {
    let pstates = gpu
        .inner()
        .pstates()
        .map_err(|e| Error::from(format!("Failed to read pstates: {:?}", e)))?;

    Ok(pstates
        .pstates
        .into_iter()
        .find(|p| p.id == PState::P0)
        .and_then(|p0| {
            p0.base_voltages
                .into_iter()
                .find(|v| v.voltage_domain == VoltageDomain::Core)
                .map(|v| v.voltage_delta.range.max)
        }))
}

/// Global over-voltage offset via the PSTATES20 V2 `voltages[]` OV array
/// (HYDRA 2.2B PRO "NvApiSetOverVoltageOffset" path: numVoltages@+7316 /
/// voltages[0].voltDelta_uV@+7332 on the 7416B V2 struct). Distinct from
/// per-pstate baseVoltage deltas: one core-domain OV offset, clamped to the
/// range the GET-side `pstates().overvolt` reports.
/// Whether the driver's GET-side pstates table reports global OV entries
/// (Core domain). False → the V2 OV SET is accepted but observed to be
/// silently ignored on such SKUs (Ada mobile).
pub fn nvapi_overvolt_reported(gpu: &Gpu) -> Result<bool, Error> {
    let pstates = gpu.inner().pstates().map_err(Error::from)?;
    Ok(pstates
        .overvolt
        .iter()
        .any(|v| v.voltage_domain == VoltageDomain::Core))
}

/// Returns whether the driver's GET-side pstates table reports any global
/// OV entries. When false the SET is still issued (the driver accepts it),
/// but live testing on such SKUs (Ada mobile observed) shows the write is
/// silently ignored — the caller should surface that.
pub fn set_nvapi_overvolt(gpu: &Gpu, delta_uv: MicrovoltsDelta) -> Result<bool, Error> {
    let pstates = gpu.inner().pstates().map_err(Error::from)?;
    // Clamp when the GET-side OV array reports a range.
    let reported = pstates
        .overvolt
        .iter()
        .find(|v| v.voltage_domain == VoltageDomain::Core);
    if let Some(ov) = reported {
        let range = ov.voltage_delta.range;
        if delta_uv.0 < range.min.0 || delta_uv.0 > range.max.0 {
            return Err(Error::from(format!(
                "overvolt delta {}μV out of allowed range [{}μV, {}μV]",
                delta_uv.0, range.min.0, range.max.0
            )));
        }
    }
    gpu.inner().set_overvolt(delta_uv).map_err(Error::from)?;
    Ok(reported.is_some())
}

pub fn legacy_core_overvolt_ranges(
    gpu: &Gpu,
) -> Result<Vec<(PState, MicrovoltsDelta, MicrovoltsDelta, MicrovoltsDelta)>, Error> {
    let pstates = gpu.inner().pstates().map_err(Error::from)?;
    Ok(pstates
        .pstates
        .iter()
        .filter_map(|ps| {
            ps.base_voltages
                .iter()
                .find(|v| v.voltage_domain == VoltageDomain::Core && v.editable)
                .map(|v| {
                    (
                        ps.id,
                        v.voltage_delta.value,
                        v.voltage_delta.range.min,
                        v.voltage_delta.range.max,
                    )
                })
        })
        .collect())
}

/// Preserve all editable clock deltas in the target P-State, overriding only one domain.
/// This avoids `NvAPI_GPU_SetPstates20` clearing sibling domains when the caller wants
/// to change only Graphics or Memory.
pub fn set_pstate_clock_offset_preserve(
    gpu: &Gpu,
    target_pstate: PState,
    target_domain: ClockDomain,
    target_delta: KilohertzDelta,
) -> Result<(), Error> {
    // On legacy GPUs (Maxwell and earlier: Fermi/Kepler/Maxwell, Volta
    // compute, Unknown) the private VFP SetControl that the graphics-VFP
    // save/restore relies on is kernel-unimplemented → the restore would fail
    // with NVAPI_ERROR and block the whole mem-offset path. On those GPUs the
    // pstates20 write carries BOTH core and mem deltas (from target_ps.clocks),
    // so the global core/gpc offset is preserved by pstates20 itself and no VFP
    // round-trip is needed (the SetPstates20 "clears graphics VFP" side-effect
    // only happens on modern GPUs where the private VFP path exists). Skip the
    // capture → `graphics_vfp = None` → the restore below is a no-op. Same
    // legacy set as `reset_vfp_deltas` (nvapi.rs:779).
    let info = gpu.info().map_err(Error::from)?;
    let is_legacy = matches!(
        fetch_gpu_type(&info),
        Ok(GpuType::Mobile9Series)
            | Ok(GpuType::Desktop9Series)
            | Ok(GpuType::MobileKepler)
            | Ok(GpuType::DesktopKepler)
            | Ok(GpuType::MobileFermi)
            | Ok(GpuType::DesktopFermi)
            | Ok(GpuType::WorkstationKepler)
            | Ok(GpuType::WorkstationFermi)
            | Ok(GpuType::ServerVolta)
            | Ok(GpuType::Unknown)
            | Err(_)
    );
    let graphics_vfp = if target_domain == ClockDomain::Memory && !is_legacy {
        capture_graphics_vfp(gpu)?
    } else {
        None
    };

    let pstates = gpu
        .inner()
        .pstates()
        .map_err(|e| Error::from(format!("Failed to read pstates: {:?}", e)))?;

    let target_ps = pstates
        .pstates
        .iter()
        .find(|p| p.id == target_pstate)
        .ok_or_else(|| Error::from(format!("{:?} pstate not found", target_pstate)))?;

    let mut entries: Vec<(PState, ClockDomain, KilohertzDelta)> = target_ps
        .clocks
        .iter()
        .filter(|clock| clock.editable())
        .map(|clock| {
            let delta = if clock.domain() == target_domain {
                target_delta
            } else {
                clock.frequency_delta().value
            };
            (target_pstate, clock.domain(), delta)
        })
        .collect();

    // SEAL REMOVAL (2026-09-01): when the target domain is missing from the
    // editable set — server/Volta parts report P0 clocks editable=false —
    // this used to hard-error with "no editable clock entries" / "not
    // editable". That message is NOT the driver's NotSupported/-104, so the
    // GUI/TUI ClkDomains fallback matcher never fired and BOTH OC paths
    // (pstate20 AND the fallback) were sealed off before any driver call.
    // Instead append the target entry to the write set: editable siblings
    // (if any) keep their preserve semantics, and the driver now arbitrates
    // for real — NotSupported surfaces and fires the ClkDomains fallback,
    // success means pstates20 took the offset.
    if !entries
        .iter()
        .any(|(_, domain, _)| *domain == target_domain)
    {
        entries.push((target_pstate, target_domain, target_delta));
    }

    gpu.inner()
        .set_pstates(entries.drain(..))
        .map_err(Error::from)?;

    if let Some(vfp) = graphics_vfp {
        restore_graphics_vfp(gpu, &vfp)?;
    }

    Ok(())
}

fn capture_graphics_vfp(gpu: &Gpu) -> Result<Option<BTreeMap<usize, KilohertzDelta>>, Error> {
    let settings = gpu.settings().map_err(Error::from)?;
    Ok(settings.vfp.map(|vfp| vfp.graphics))
}

fn restore_graphics_vfp(gpu: &Gpu, vfp: &BTreeMap<usize, KilohertzDelta>) -> Result<(), Error> {
    gpu.set_vfp(
        vfp.iter().map(|(&point, &delta)| (point, delta)),
        iter::empty(),
    )?;
    Ok(())
}
//core reset 快速路径会导致 memory domain 显存部分 vfp 的 P0 P2/3 逐点超频值丢失,全部变成 P0 的，不确定是底层库还是驱动问题。
fn capture_memory_vfp(gpu: &Gpu) -> Result<Option<BTreeMap<usize, KilohertzDelta>>, Error> {
    let settings = gpu.settings().map_err(Error::from)?;
    Ok(settings.vfp.map(|vfp| vfp.memory))
}

fn restore_memory_vfp(gpu: &Gpu, vfp: &BTreeMap<usize, KilohertzDelta>) -> Result<(), Error> {
    // Restore memory VFP using the same code path as CSV import but with
    // verification and retry. Some drivers asynchronously rewrite the VFP
    // table after a P-State change, so a best-effort restore must verify the
    // result and retry a few times.

    // Build a deltas vector in the GPU's memory-domain index order.
    let indices = query_domain_vfp_indices(gpu, ClockDomain::Memory)?;
    let deltas: Vec<(usize, KilohertzDelta)> = indices
        .into_iter()
        .map(|i| (i, *vfp.get(&i).unwrap_or(&KilohertzDelta(0))))
        .collect();

    const MAX_RETRIES: usize = 3;
    for attempt in 0..MAX_RETRIES {
        // Small delay before attempting restore to allow driver to settle.
        if attempt > 0 {
            sleep(Duration::from_millis(150 * attempt as u64));
        }

        // Set the domain deltas using the low-level setter (same as CSV import).
        let res = set_nvapi_domain_vfp_deltas(gpu, ClockDomain::Memory, &deltas);
        if let Err(e) = res {
            // If the setter fails, try again (best-effort) — don't abort immediately.
            if attempt + 1 == MAX_RETRIES {
                return Err(e);
            }
            continue;
        }

        // Read back table and verify all requested deltas applied.
        let read_back = query_domain_vf_points_indexed(gpu, ClockDomain::Memory, false)?;
        let mut ok = true;
        let map: BTreeMap<usize, KilohertzDelta> =
            read_back.into_iter().map(|(i, p)| (i, p.delta)).collect();

        for (i, desired) in &deltas {
            let actual = map.get(i).copied().unwrap_or(KilohertzDelta(0));
            if actual != *desired {
                ok = false;
                break;
            }
        }

        if ok {
            return Ok(());
        }
        // otherwise retry
    }

    // Last attempt failed to verify — return an error so caller can fall back.
    Err(Error::Custom(
        "Failed to reliably restore memory VFP after P-State change".into(),
    ))
}

/// 将所有 pstate 的 Core baseVoltage delta 清零（适用于 Maxwell / 9 系及更早）。
/// 对每个含有可编辑 Core baseVoltage 的 pstate 发起单独写入；写入错误立即传播
/// （不再 `let _ = status`），随后重新读取 P-States 校验每个目标 delta 已归零。
/// 没有任何可编辑 Core baseVoltage 条目的 GPU（如 GB10/SoC）返回明确的
/// unsupported/no-op 错误，绝不假装 `applied:true`。
#[allow(clippy::field_reassign_with_default)] // struct literal form fails: NV_GPU_PERF_PSTATES20_INFO V1/V2 type alias mismatch
pub fn reset_all_pstate_base_voltages(gpu: &Gpu) -> Result<(), Error> {
    use ::nvapi::sys::gpu::pstate as sys_pstate;

    let pstates = gpu
        .inner()
        .pstates()
        .map_err(|e| Error::from(format!("Failed to read pstates: {:?}", e)))?;

    let mut editable_targets = Vec::new();
    for ps in &pstates.pstates {
        let base_volt = match ps
            .base_voltages
            .iter()
            .find(|v| v.voltage_domain == VoltageDomain::Core)
        {
            Some(v) if v.editable => v,
            _ => continue,
        };
        editable_targets.push((ps.id, base_volt.voltage.0, base_volt.voltage_delta.range));
    }

    if editable_targets.is_empty() {
        let roster: Vec<String> = pstates
            .pstates
            .iter()
            .map(|p| format!("{:?}", p.id))
            .collect();
        return Err(Error::Custom(format!(
            "no editable Core baseVoltage entries on this GPU (P-States: [{}]) — \
             SetPstates20 base-voltage reset is unsupported/no-op here (e.g. GB10/SoC)",
            roster.join(", ")
        )));
    }

    for (pstate, volt_uv, range) in &editable_targets {
        // 构造单 pstate 写入结构
        let mut info = sys_pstate::NV_GPU_PERF_PSTATES20_INFO::default();
        info.bIsEditable = ::nvapi::sys::types::BoolU32::from(true);
        info.numPstates = 1;
        info.numClocks = 0;
        info.numBaseVoltages = 1;

        {
            let pe = &mut info.pstates[0];
            pe.pstateId = pstate.value();
            pe.bIsEditable = ::nvapi::sys::types::BoolU32::from(true);

            let ve = &mut pe.baseVoltages[0];
            ve.domainId = VoltageDomain::Core.value();
            ve.bIsEditable = ::nvapi::sys::types::BoolU32::from(true);
            ve.volt_uV = *volt_uv;
            ve.voltDelta_uV.value = 0; // 清零
            ve.voltDelta_uV.min = range.min.0;
            ve.voltDelta_uV.max = range.max.0;
        }

        let status = unsafe {
            sys_pstate::undocumented::NvAPI_GPU_SetPstates20(*gpu.inner().handle(), &info)
        };
        if status != 0 {
            return Err(Error::Custom(format!(
                "NvAPI_GPU_SetPstates20 failed for {:?} while resetting Core baseVoltage: {} (raw {})",
                pstate,
                super::operation::nvapi_status_name(status),
                status
            )));
        }
    }

    // Readback: every target P-State must now report delta 0. A driver that
    // accepted SET but silently kept the delta is reported as a failure.
    let after = gpu
        .inner()
        .pstates()
        .map_err(|e| Error::from(format!("Failed to read back pstates after reset: {:?}", e)))?;
    let mut mismatches = Vec::new();
    for (pstate, _, _) in &editable_targets {
        let delta = after
            .pstates
            .iter()
            .find(|p| p.id == *pstate)
            .and_then(|p| {
                p.base_voltages
                    .iter()
                    .find(|v| v.voltage_domain == VoltageDomain::Core)
            })
            .map(|v| v.voltage_delta.value.0);
        if delta != Some(0) {
            mismatches.push(format!(
                "{:?}: readback delta {:?} (expected Some(0))",
                pstate, delta
            ));
        }
    }
    if !mismatches.is_empty() {
        return Err(Error::Custom(format!(
            "SetPstates20 base-voltage reset did not retain zero delta: {}",
            mismatches.join("; ")
        )));
    }
    Ok(())
}

pub fn set_cooler_levels(
    gpus: &[&Gpu],
    mode: CoolerPolicy,
    level: u32,
    target: CoolerTarget,
) -> Result<(), Error> {
    let settings = CoolerSettings {
        policy: mode,
        level: Some(Percentage(level)),
    };

    for gpu in gpus {
        // Presence-derived entry list for `All`: the driver rejects the whole
        // SET when it names a cooler the GPU doesn't have (472.12 live:
        // Cooler1+Cooler2 count=2 on a single-fan card → generic NVAPI_ERROR
        // -1 for the transaction). Enumerate real coolers from the private
        // family first, like ResetNvapiFanControl; keep the fixed pair as the
        // fallback when that family is silent (R391-era, public SET path).
        let cooler_ids: Vec<FanCoolerId> = match target {
            CoolerTarget::Cooler1 => vec![FanCoolerId::Cooler1],
            CoolerTarget::Cooler2 => vec![FanCoolerId::Cooler2],
            CoolerTarget::All => match gpu.inner().cooler_info_private() {
                Ok(infos) if !infos.is_empty() => infos
                    .iter()
                    .enumerate()
                    .filter_map(|(i, _)| match i {
                        0 => Some(FanCoolerId::Cooler1),
                        1 => Some(FanCoolerId::Cooler2),
                        _ => None,
                    })
                    .collect(),
                _ => vec![FanCoolerId::Cooler1, FanCoolerId::Cooler2],
            },
        };

        gpu.set_cooler_levels(cooler_ids.iter().map(|id| (*id, settings)))?;
    }
    Ok(())
}

pub fn get_voltage_by_point(gpu: &Gpu, point: usize) -> Result<Microvolts, Error> {
    let status = gpu.status()?;
    let v = status
        .vfp
        .ok_or(Error::VfpUnsupported)?
        .graphics
        .get(&(point))
        .ok_or(Error::Str("invalid point index"))?
        .voltage;

    Ok(v)
}

pub fn set_vfp_frequency_lock(
    gpu: &Gpu,
    domain: ClockDomain,
    upper: Kilohertz,
    lower: Option<Kilohertz>,
) -> Result<(), Error> {
    if upper.0 == 0 {
        return Err(Error::from(
            "VFP frequency lock upper bound must be non-zero",
        ));
    }
    if let Some(lower) = lower {
        if lower.0 == 0 {
            return Err(Error::from(
                "VFP frequency lock lower bound must be non-zero",
            ));
        }
        if lower.0 > upper.0 {
            return Err(Error::from(
                "VFP frequency lock lower bound must not exceed upper bound",
            ));
        }
    }
    match lower {
        None => {
            gpu.set_vfp_lock(domain, Some(upper))?;
        }
        Some(lower) => {
            let (upper_limit, lower_limit) = perf_limits_for_domain(domain)?;

            gpu.inner()
                .set_vfp_locks([
                    ClockLockEntry {
                        limit: upper_limit,
                        mode: ClockLockMode::None,
                        lock_value: Some(ClockLockValue::Frequency(upper)),
                        select_pstate: None,
                        clock: domain,
                    },
                    ClockLockEntry {
                        limit: lower_limit,
                        mode: ClockLockMode::None,
                        lock_value: Some(ClockLockValue::Frequency(lower)),
                        select_pstate: None,
                        clock: domain,
                    },
                ])
                .map_err(Error::from)?;
        }
    }
    Ok(())
}

fn perf_limits_for_domain(domain: ClockDomain) -> Result<(PerfLimitId, PerfLimitId), Error> {
    match domain {
        ClockDomain::Graphics => Ok((PerfLimitId::Gpu, PerfLimitId::GpuLowerbound)),
        ClockDomain::Memory => Ok((PerfLimitId::Memory, PerfLimitId::MemoryLowerbound)),
        _ => Err(Error::from(
            "--domain must be Graphics or Memory in --clock mode",
        )),
    }
}

pub fn reset_vfp_frequency_lock(gpu: &Gpu, domain: ClockDomain) -> Result<(), Error> {
    let (upper_limit, lower_limit) = perf_limits_for_domain(domain)?;

    gpu.inner()
        .set_vfp_locks([
            ClockLockEntry {
                limit: upper_limit,
                mode: ClockLockMode::None,
                lock_value: None,
                select_pstate: None,
                clock: domain,
            },
            ClockLockEntry {
                limit: lower_limit,
                mode: ClockLockMode::None,
                lock_value: None,
                select_pstate: None,
                clock: domain,
            },
        ])
        .map_err(Error::from)?;

    Ok(())
}

pub fn parse_nvapi_locked_voltage_target(raw: &str) -> Result<NvapiLockedVoltageTarget, Error> {
    let input = raw.trim();
    let lower = input.to_ascii_lowercase();

    if let Some(v) = lower.strip_suffix("mv") {
        // mV accepts one decimal — the hardware grid is 12.5/6.25 mV-class,
        // so "981.25mV" is a legitimate target. Rounds to the nearest µV.
        let mv: f64 = v.trim().parse().map_err(|_| {
            Error::from("Invalid --nvapi-locked-voltage value: expected POINT or <N>mV/<N>uV")
        })?;
        if !mv.is_finite() || !(0.0..10_000.0).contains(&mv) {
            return Err(Error::from(
                "Invalid --nvapi-locked-voltage value: expected POINT or <N>mV/<N>uV",
            ));
        }
        return Ok(NvapiLockedVoltageTarget::Voltage(Microvolts(
            (mv * 1000.0).round() as u32,
        )));
    }

    if let Some(v) = lower.strip_suffix("uv") {
        let uv = u32::from_str(v.trim()).map_err(|_| {
            Error::from("Invalid --nvapi-locked-voltage value: expected POINT or <N>mV/<N>uV")
        })?;
        return Ok(NvapiLockedVoltageTarget::Voltage(Microvolts(uv)));
    }

    let point = usize::from_str(input).map_err(|_| {
        Error::from("Invalid --nvapi-locked-voltage value: expected POINT or <N>mV/<N>uV")
    })?;
    Ok(NvapiLockedVoltageTarget::Point(point))
}

// ---------------------------------------------------------------------------
// P-State lock (via memory VFP frequency window)
// ---------------------------------------------------------------------------

const NVAPI_PSTATE_LOCK_MARGIN_MHZ: u32 = 50;

pub fn set_nvapi_pstate_lock(
    nvml: &nvml_wrapper::Nvml,
    gpu: &Gpu,
    gpu_id: u32,
    first_pstate: nvml_wrapper::enum_wrappers::device::PerformanceState,
    second_pstate: nvml_wrapper::enum_wrappers::device::PerformanceState,
) -> Result<(String, u32, u32, Option<String>), Error> {
    let pstates = get_nvml_pstate_info(nvml, gpu_id)?;
    let plan = build_pstate_lock_plan(
        &pstates,
        first_pstate,
        second_pstate,
        gpu_id,
        NVAPI_PSTATE_LOCK_MARGIN_MHZ,
        "--locked-mem-clocks",
    )?;

    set_vfp_frequency_lock(
        gpu,
        ClockDomain::Memory,
        Kilohertz(plan.max_lock_mhz.saturating_mul(1000)),
        Some(Kilohertz(plan.min_lock_mhz.saturating_mul(1000))),
    )?;

    Ok((
        plan.range_label,
        plan.min_lock_mhz,
        plan.max_lock_mhz,
        plan.warning,
    ))
}

pub fn lock_vfp(gpus: &[&Gpu], request: VfpLockRequest, feedback_flag: bool) -> Result<(), Error> {
    if let VfpLockRequest::Frequency {
        domain,
        upper,
        lower,
    } = request
    {
        for gpu in gpus {
            set_vfp_frequency_lock(gpu, domain, upper, lower)?;
        }
        return Ok(());
    }

    for gpu in gpus {
        let v = match request {
            VfpLockRequest::VoltagePoint(point) => get_voltage_by_point(gpu, point)?,
            VfpLockRequest::Voltage(voltage) => voltage,
            VfpLockRequest::Frequency { .. } => unreachable!(),
        };

        let info = gpu.info()?;
        let gpu_type = fetch_gpu_type(&info);
        let lock_params = gpu_type
            .as_ref()
            .map(|t| t.voltage_lock_params())
            .unwrap_or_default();
        let skew_rate_enabled = if lock_params.skew_rate_enabled { 1 } else { 0 };
        let crit_volt_margin = lock_params.crit_volt_margin;

        gpu.set_vfp_lock_voltage(Some(v))?;
        if !feedback_flag {
            sleep(Duration::from_millis(500));
            return Ok(());
        }

        let mut core_v = gpu.inner().core_voltage()?;

        let mut count = 0;
        let mut flag = 0;
        let mut skew_rate = 45;

        while (v.0 as i32 - core_v.0 as i32) / 1000 > crit_volt_margin
            || (core_v.0 as i32 - v.0 as i32) / 1000 > crit_volt_margin
        {
            if count >= 4 {
                flag = 1;
                break;
            }

            if skew_rate_enabled == 1 {
                sleep(Duration::from_millis(
                    ((v.0 as i32 - core_v.0 as i32).abs() / skew_rate) as u64,
                ));
            }
            gpu.set_vfp_lock_voltage(Some(v))?;
            if skew_rate_enabled == 1 {
                sleep(Duration::from_millis(
                    ((v.0 as i32 - core_v.0 as i32).abs() / skew_rate) as u64,
                ));
            }
            core_v = gpu.inner().core_voltage()?;
            if skew_rate_enabled == 1 {
                sleep(Duration::from_millis(
                    ((v.0 as i32 - core_v.0 as i32).abs() / skew_rate) as u64,
                ));
            }
            count += 1;
            skew_rate -= 4;
        }

        if flag == 1 {
            return Err(Error::Str("Failed to lock voltage"));
        }
    }
    Ok(())
}

pub fn reset_vfp_deltas(gpu: &Gpu, domain: VfpResetDomain) -> Result<(), Error> {
    let info = gpu.info().map_err(Error::from)?;
    let gpu_type = fetch_gpu_type(&info);

    // 9 系及更早（Maxwell/Kepler/Fermi）不支持 VFP 曲线，只能通过 set_pstates
    // 单点清零。Volta 计算卡（含 V100/Titan V，均归 ServerVolta）同样走此路径。
    let is_legacy = matches!(
        gpu_type,
        Ok(GpuType::Mobile9Series)
            | Ok(GpuType::Desktop9Series)
            | Ok(GpuType::MobileKepler)
            | Ok(GpuType::DesktopKepler)
            | Ok(GpuType::MobileFermi)
            | Ok(GpuType::DesktopFermi)
            | Ok(GpuType::WorkstationKepler)
            | Ok(GpuType::WorkstationFermi)
            | Ok(GpuType::ServerVolta)
            | Ok(GpuType::Unknown)
            | Err(_)
    );

    let reset_graphics = matches!(domain, VfpResetDomain::All | VfpResetDomain::Core);
    let reset_memory = matches!(domain, VfpResetDomain::All | VfpResetDomain::Memory);

    let try_set_p0 = |domain| {
        gpu.inner()
            .set_pstates([(PState::P0, domain, KilohertzDelta(0))].iter().cloned())
            .is_ok()
    };

    // Track per-domain fast-path success. We return Ok only once EVERY
    // requested domain is verified; any requested domain whose fast path
    // failed or was skipped falls through to the per-point VFP reset below.
    let mut graphics_verified = false;
    let mut memory_verified = false;

    if is_legacy {
        if reset_graphics {
            graphics_verified = try_set_p0(ClockDomain::Graphics);
        }
        if reset_memory {
            memory_verified = try_set_p0(ClockDomain::Memory);
        }
    }

    // 快速路径：通过 set_pstates 分别清零 Graphics 和 Memory 的 P0 偏置
    // 等价于命令行 `set OC -p P0`，速度远快于逐点 VFP 循环。
    // 每个域独立尝试，但只有所有请求域都成功才返回 Ok（否则未验证的域走
    // 逐点保底路径，不能因为另一个域成功就掩盖失败）。
    if reset_graphics && !graphics_verified {
        // Backup memory VFP before touching Graphics P0 because some drivers
        // rewrite Memory VFP / default-frequency entries when Graphics P0 is modified.
        let mem_backup = capture_memory_vfp(gpu)?;

        let r = gpu.inner().set_pstates(
            [(PState::P0, ClockDomain::Graphics, KilohertzDelta(0))]
                .iter()
                .cloned(),
        );
        graphics_verified = r.is_ok();

        if let Some(mem) = mem_backup {
            // Restoring the memory VFP snapshot is part of the reset contract:
            // touching Graphics P0 can rewrite Memory VFP, and a restore
            // failure must surface (it cannot be hidden by the graphics success
            // or retried by the slow path — that path only clears requested
            // domain deltas, it does not rebuild the prior memory curve).
            restore_memory_vfp(gpu, &mem).map_err(|e| {
                Error::Custom(format!(
                    "graphics P0 VFP reset triggered a memory-VFP rewrite and restoring the memory VFP snapshot failed: {e}"
                ))
            })?;
        }
    }

    if reset_memory && !memory_verified {
        let r = gpu.inner().set_pstates(
            [(PState::P0, ClockDomain::Memory, KilohertzDelta(0))]
                .iter()
                .cloned(),
        );
        memory_verified = r.is_ok();
    }

    let all_verified = (!reset_graphics || graphics_verified) && (!reset_memory || memory_verified);
    if all_verified {
        return Ok(());
    }

    // 保底路径：对快速路径未能验证的请求域逐点清零 VFP 曲线。已验证的域不再
    // 重复写入；所有未验证域必须成功，否则错误向上传播（Ok 仅代表全部请求域
    // 最终确认成功）。
    let reset_graphics_points = reset_graphics && !graphics_verified;
    let reset_memory_points = reset_memory && !memory_verified;
    let point_range: usize = gpu_type
        .as_ref()
        .map(|t| t.vfp_point_range())
        .unwrap_or(126);

    for point in 0..=point_range {
        let graphics_points: Vec<(usize, KilohertzDelta)> = if reset_graphics_points {
            vec![(point, KilohertzDelta(0))]
        } else {
            Vec::new()
        };
        let memory_points: Vec<(usize, KilohertzDelta)> = if reset_memory_points {
            vec![(point, KilohertzDelta(0))]
        } else {
            Vec::new()
        };
        gpu.set_vfp(graphics_points.into_iter(), memory_points.into_iter())
            .map_err(Error::from)?;
    }
    Ok(())
}

pub fn core_reset_vfp(gpu: &Gpu) -> Result<(), Error> {
    reset_vfp_deltas(gpu, VfpResetDomain::All)
}

pub fn adjust_single_vfp_point(gpus: &[&Gpu], point: usize, delta_khz: i32) -> Result<(), Error> {
    for gpu in gpus {
        gpu.set_vfp(
            iter::once((point, KilohertzDelta(delta_khz))),
            iter::empty(),
        )?;
    }

    Ok(())
}

pub fn set_pointwise_vfp_delta(
    gpus: &[&Gpu],
    start: usize,
    end: usize,
    delta_khz: i32,
) -> Result<(), Error> {
    if start > end {
        return Err(Error::from(format!(
            "Range start ({}) must be <= end ({}).",
            start, end
        )));
    }
    for gpu in gpus {
        set_vfp_range(gpu, start..=end, delta_khz)?;
    }

    Ok(())
}

/// Scope for private-table default inference when the public VFP
/// `point_default` is empty.
#[derive(Debug, Clone)]
enum PrivateVfpDefaults {
    /// Server/workstation Pascal: `default` field carries current and the
    /// mode-0 control offset is on the 2× axis (`(default_mhz, mode, raw)`).
    PascalFixed(HashMap<u16, (u32, u32, u32)>),
    /// Turing (TU10x/TU11x + Tesla T4) and Hopper (GH100/H200): private
    /// `freq_default_mhz` is the stock default for the same absolute point
    /// index.
    PrivateStock(HashMap<u16, u32>),
}

/// Turing-generation GPU classes whose public VFP V3 omits `point_default`.
fn is_turing_gpu_type(t: GpuType) -> bool {
    matches!(
        t,
        GpuType::Desktop20Series
            | GpuType::Mobile20Series
            | GpuType::Desktop16Series
            | GpuType::Mobile16Series
            | GpuType::WorkstationTuring
            | GpuType::ServerTuringTesla
    )
}

/// GPU family whose public VFP omits `point_default` and whose stock defaults
/// must come from the private V/F table (`freq_default_mhz`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PrivateStockFamily {
    Turing,
    Hopper,
}

impl PrivateStockFamily {
    fn label(self) -> &'static str {
        match self {
            Self::Turing => "Turing",
            Self::Hopper => "Hopper",
        }
    }
}

fn private_stock_default_family(t: GpuType) -> Option<PrivateStockFamily> {
    if is_turing_gpu_type(t) {
        Some(PrivateStockFamily::Turing)
    } else if matches!(t, GpuType::ServerHopper) {
        Some(PrivateStockFamily::Hopper)
    } else {
        None
    }
}

/// Fill `point.default_frequency` when the driver left it 0.
///
/// Pascal/Turing/Hopper entries are explicit-error scopes: the private table
/// must supply every missing default, because generic `current − delta` would
/// fabricate stock == current. `None` keeps the generic fallback for modern
/// drivers whose public VFP curve carries usable deltas.
fn infer_missing_vfp_default(
    point: &mut ::nvapi::hi::VfPoint,
    index: usize,
    defaults: Option<&PrivateVfpDefaults>,
) -> Result<(), Error> {
    if point.default_frequency.0 != 0 {
        return Ok(());
    }
    let idx = u16::try_from(index).ok();
    match defaults {
        Some(PrivateVfpDefaults::PascalFixed(map)) => {
            let &(def_mhz, mode, raw) = idx
                .and_then(|i| map.get(&i))
                .filter(|&&(def_mhz, _, _)| def_mhz > 0)
                .ok_or_else(|| {
                    Error::Custom(format!(
                        "private V/F stock default missing for Pascal point {index}"
                    ))
                })?;
            // Pascal 2× axis: mode-0 value is 2× the real kHz → real
            // offset kHz = raw / 2. Mode-1 (raw f-offset control) has no
            // Pascal calibration — keep the private default as-is rather
            // than applying the Ada g(def) prior to the wrong axis.
            let offset_khz = if mode == 0 { raw / 2 } else { 0 };
            point.default_frequency =
                Kilohertz((def_mhz as i64 * 1000 - offset_khz as i64).max(0) as u32);
        }
        Some(PrivateVfpDefaults::PrivateStock(map)) => {
            let mhz = idx.and_then(|i| map.get(&i)).ok_or_else(|| {
                Error::Custom(format!(
                    "private V/F stock default missing for point {index}"
                ))
            })?;
            point.default_frequency = Kilohertz(mhz.saturating_mul(1000));
        }
        None => {
            let base = point.frequency.0 as i64 - point.delta.0 as i64;
            point.default_frequency = Kilohertz(base.max(0) as u32);
        }
    }
    Ok(())
}

/// Turing/Hopper stock-default map (absolute point index →
/// `freq_default_mhz`) from the private V/F table: keep every
/// positively-reported default, deduplicated by index. Pure so the 2080 Ti
/// fixture test drives the production collection path.
fn turing_stock_defaults(pts: &::nvapi::ClkVfPointsPrivate) -> HashMap<u16, u32> {
    pts.points
        .iter()
        .filter(|p| p.freq_default_mhz > 0)
        .map(|p| (p.index, p.freq_default_mhz))
        .collect()
}

/// Build a private stock-default scope; an empty/zero-default private table is
/// an explicit inference failure, not a reason to fabricate stock defaults
/// from current−delta.
fn private_stock_defaults(
    pts: &::nvapi::ClkVfPointsPrivate,
    family: &str,
) -> Result<PrivateVfpDefaults, Error> {
    let map = turing_stock_defaults(pts);
    if map.is_empty() {
        return Err(Error::Custom(format!(
            "private V/F table for {family} has no positive stock defaults"
        )));
    }
    Ok(PrivateVfpDefaults::PrivateStock(map))
}

/// Build the Turing private-default scope.
fn turing_private_defaults(pts: &::nvapi::ClkVfPointsPrivate) -> Result<PrivateVfpDefaults, Error> {
    private_stock_defaults(pts, "Turing")
}

/// Build the Hopper private-default scope (H200/580 public VFP leaves
/// `point_default` and `delta` both 0).
fn hopper_private_defaults(pts: &::nvapi::ClkVfPointsPrivate) -> Result<PrivateVfpDefaults, Error> {
    private_stock_defaults(pts, "Hopper")
}

/// Build the Pascal private-default scope; reject an empty or all-zero
/// default table so Pascal cannot silently fabricate defaults either.
fn pascal_private_defaults(
    pts: &::nvapi::ClkVfPointsPrivate,
    ctrl: &::nvapi::ClkVfControlPrivate,
) -> Result<PrivateVfpDefaults, Error> {
    let mut map: HashMap<u16, (u32, u32, u32)> = HashMap::new();
    for p in &ctrl.points {
        map.insert(p.index, (0, p.mode, p.value));
    }
    for p in &pts.points {
        let e = map.entry(p.index).or_insert((p.freq_default_mhz, 0, 0));
        e.0 = p.freq_default_mhz;
    }
    if !map.values().any(|(def_mhz, _, _)| *def_mhz > 0) {
        return Err(Error::Custom(
            "private V/F table for Pascal has no positive stock defaults".into(),
        ));
    }
    Ok(PrivateVfpDefaults::PascalFixed(map))
}

pub fn query_domain_vf_points_indexed(
    gpu: &Gpu,
    domain: ClockDomain,
    infer_missing_default: bool,
) -> Result<Vec<(usize, ::nvapi::hi::VfPoint)>, Error> {
    let info = gpu.inner().vfp_info()?;
    let curve = gpu.inner().vfp_curve(&info)?;
    let table = gpu.inner().vfp_table(&info)?;

    let points = curve.points.get(&domain).cloned().unwrap_or_default();
    let deltas = table.delta_points.get(&domain).cloned().unwrap_or_default();

    // Private-table default inference for drivers whose public VFP default is
    // empty.
    //
    // Pascal server/workstation: the public VFP table is read-only (every
    // point Fixed) and `delta` stays 0 even with an offset active (offsets
    // reach the hardware only through the private SetControl), so the generic
    // `current − delta` inference would just echo the OC'd current. There the
    // TRUE stock default comes from the private table, where — Pascal
    // semantics — the `default` field carries the CURRENT frequency (moves
    // with the offset) and the mode-0 control offset sits on the 2× axis (raw
    // 129300 = 64.65 MHz, live P100; GTX 1080 cross-check: public OC +f →
    // private reads 2f):
    //   true_default = private.freq_default − private_offset_raw / 2
    //
    // Turing: public VFP V3 (0x21537AD4) returns `point_default = 0` for every
    // point and copies the running curve into `point_overclocked`, so
    // `current − delta` (delta 0) fabricates default == current (live RTX
    // 2080 Ti / 620.70.10: 465..2040 instead of the true stock 405..1980,
    // +60 MHz bias; memory bins already match). The private table's
    // `freq_default_mhz` (+0x24) holds the stock default on the same absolute
    // point index (graphics 0..127, memory 128..132). Use it verbatim.
    //
    // Hopper: public VFP on H200/580.173.02 likewise reports
    // `point_default = 0` and `delta = 0`, so `current − delta` would
    // fabricate stock == current. Derive the stock defaults from the private
    // V/F table (`freq_default_mhz`) and fail closed if the private read or a
    // row is unavailable.
    let private_defaults = if infer_missing_default {
        let gpu_type = fetch_gpu_type(&gpu.info()?).ok();
        match gpu_type {
            Some(GpuType::ServerPascal | GpuType::WorkstationPascal) => {
                // A private-family read failure must NOT fall back to the
                // generic current−delta inference: Pascal's delta stays 0
                // with an offset active, so the fallback would echo the OC'd
                // current as a "stock" default (main's behavior — restored).
                match (
                    gpu.inner().clk_vf_points_private(),
                    gpu.inner().clk_vf_control_private(),
                ) {
                    (Ok(pts), Ok(ctrl)) => Some(pascal_private_defaults(&pts, &ctrl)?),
                    _ => {
                        return Err(Error::Custom(
                            "private V/F table unavailable for Pascal default inference".into(),
                        ));
                    }
                }
            }
            Some(t) => match private_stock_default_family(t) {
                Some(family) => match gpu.inner().clk_vf_points_private() {
                    Ok(pts) => Some(match family {
                        PrivateStockFamily::Turing => turing_private_defaults(&pts)?,
                        PrivateStockFamily::Hopper => hopper_private_defaults(&pts)?,
                    }),
                    // Same fabrication hazard as Pascal: Turing/Hopper public
                    // tables leave the default plane empty (Turing copies the
                    // running curve into point_overclocked; Hopper reports
                    // default=0/delta=0), so the generic inference would
                    // fabricate default == current. Surface the read failure
                    // instead of silently reporting wrong stock defaults.
                    Err(err) => {
                        return Err(Error::Custom(format!(
                            "private V/F table unavailable for {} default inference: {err}",
                            family.label()
                        )));
                    }
                },
                None => None,
            },
            None => None,
        }
    } else {
        None
    };

    let mut pts = points.into_iter().peekable();
    let mut dts = deltas.into_iter().peekable();
    let mut result = Vec::new();
    loop {
        let ord = match (pts.peek(), dts.peek()) {
            (None, _) | (_, None) => break,
            (Some((i0, _)), Some((i1, _))) => i0.cmp(i1),
        };
        match ord {
            Ordering::Equal => {
                let (i, point) = pts.next().unwrap();
                let (_, delta) = dts.next().unwrap();
                let mut point = ::nvapi::hi::VfPoint {
                    point_type: point.point_type,
                    voltage: point.configured().voltage,
                    frequency: point.configured().frequency,
                    default_frequency: point.default().map(|p| p.frequency).unwrap_or_default(),
                    delta,
                };
                if infer_missing_default {
                    infer_missing_vfp_default(&mut point, i, private_defaults.as_ref())?;
                }
                result.push((i, point));
            }
            Ordering::Less => {
                pts.next();
            }
            Ordering::Greater => {
                dts.next();
            }
        }
    }
    Ok(result)
}

pub fn query_domain_vfp_indices(gpu: &Gpu, domain: ClockDomain) -> Result<Vec<usize>, Error> {
    let info = gpu.inner().vfp_info()?;
    Ok(info.iter(domain).collect())
}

pub fn set_nvapi_domain_vfp_deltas(
    gpu: &Gpu,
    domain: ClockDomain,
    deltas: &[(usize, KilohertzDelta)],
) -> Result<(), Error> {
    use ::nvapi::sys::gpu::clock::undocumented::NV_GPU_CLOCK_CLIENT_CLK_VF_POINTS_CONTROL;

    let info = gpu
        .inner()
        .vfp_info()
        .map_err(|e| Error::Custom(format!("NvAPI vfp_info failed: {}", e)))?;
    let domain_indices: HashSet<usize> = info.iter(domain).collect();

    let mut data = NV_GPU_CLOCK_CLIENT_CLK_VF_POINTS_CONTROL {
        mask: info.mask.mask,
        ..Default::default()
    };

    unsafe {
        let status = ::nvapi::sys::api::NvAPI_GPU_ClockClientClkVfPointsGetControl(
            *gpu.inner().handle(),
            &mut data,
        );
        ::nvapi::sys::status_result(status).map_err(|e| {
            Error::Custom(format!(
                "NvAPI_GPU_ClockClientClkVfPointsGetControl failed: {:?}",
                e
            ))
        })?;
    }

    for &(i, delta) in deltas {
        if !domain_indices.contains(&i) {
            return Err(Error::Custom(format!(
                "VFP point index {i} is not a {:?} domain point",
                domain
            )));
        }
        data.points[i].freqDeltaKHz = delta.0;
        data.mask.set_bit(i);
    }

    unsafe {
        let status = ::nvapi::sys::api::NvAPI_GPU_ClockClientClkVfPointsSetControl(
            *gpu.inner().handle(),
            &data,
        );
        ::nvapi::sys::status_result(status).map_err(|e| {
            Error::Custom(format!(
                "NvAPI_GPU_ClockClientClkVfPointsSetControl failed: {:?}",
                e
            ))
        })?;
    }

    Ok(())
}

pub fn handle_test_voltage_limits(
    gpus: &[&Gpu],
    mut print_separator: impl FnMut(),
) -> Result<(usize, usize), Error> {
    let mut upper_init_point: usize = 70;
    let mut lower_init_point: usize = 60;
    let mut vfp_strict_inc_flag = 0;
    let mut margin_threshold_check = 0;

    // SAFETY G70/F70: this probe mutates VFP locks and voltage boost.
    // Refuse on GB10/GB20B integrated SoCs before ANY write, and validate
    // ALL selected GPUs up front so a mixed desktop+SoC selection cannot
    // mutate the first GPU before a later GPU triggers the refusal.
    let mut classified = Vec::with_capacity(gpus.len());
    for gpu in gpus {
        let info = gpu.info()?;
        let gpu_type = fetch_gpu_type(&info);
        if super::gpu_type::is_gb10_soc_identity(&info.name, &info.codename)
            || matches!(gpu_type, Ok(GpuType::Gb10Soc))
        {
            return Err(Error::Custom(
                "refused: probe-voltage-limits mutates VFP locks/voltage boost and is not qualified on GB10/GB20B integrated SoC"
                    .into(),
            ));
        }
        classified.push(gpu_type);
    }

    for (gpu, gpu_type) in gpus.iter().zip(classified) {
        core_reset_vfp(gpu)?;

        // 桌面端先拉满 voltage boost 再探测电压界限；移动端、Blackwell
        // (non-GB, guarded refusal) 与未识别型号跳过。
        let skip_boost_max = match gpu_type {
            Ok(ref t) => t.is_mobile() || t.is_unknown() || t.is_blackwell(),
            Err(_) => true,
        };
        if !skip_boost_max {
            gpu.set_voltage_boost(Percentage(100))?;
        }

        if let Ok(ref t) = gpu_type {
            let vlp = t.voltage_limit_params();
            upper_init_point = vlp.upper_init_point;
            lower_init_point = vlp.lower_init_point;
            if vlp.vfp_strict_inc_flag {
                vfp_strict_inc_flag = 1;
            }
            if vlp.margin_threshold_check {
                margin_threshold_check = 1;
            }

            if matches!(
                t,
                GpuType::Mobile9Series
                    | GpuType::Desktop9Series
                    | GpuType::MobileKepler
                    | GpuType::DesktopKepler
                    | GpuType::MobileFermi
                    | GpuType::DesktopFermi
                    | GpuType::WorkstationKepler
                    | GpuType::WorkstationFermi
            ) {
                drop(Error::VfpUnsupported);
            }
        }
    }

    let mut current_test_point = upper_init_point;
    let mut voltage: Option<Microvolts> = None;
    let mut flat_curve_modifier_flag = vfp_strict_inc_flag;
    let mut revert_scan_flag = 0;
    let mut upper_target_point: usize = 0;

    // Iterate over a range of test voltage values
    let lower_target_point: usize = loop {
        for gpu in gpus {
            let gpu_status = gpu.status()?;
            voltage = Some(
                gpu_status
                    .vfp
                    .ok_or(Error::VfpUnsupported)?
                    .graphics
                    .get(&(current_test_point))
                    .ok_or(Error::Str("invalid point index"))?
                    .voltage,
            );
        }

        voltage.ok_or(Error::VfpUnsupported)?;

        match lock_vfp(gpus, VfpLockRequest::VoltagePoint(current_test_point), true) {
            Ok(_) => {
                if revert_scan_flag == 0 {
                    current_test_point += 1;
                } else {
                    current_test_point -= 1;
                }
                if vfp_strict_inc_flag == 1 {
                    flat_curve_modifier_flag = 1;
                }
            }
            Err(e) => {
                drop(e);

                if vfp_strict_inc_flag == 1 && flat_curve_modifier_flag == 1 {
                    for gpu in gpus {
                        if revert_scan_flag == 0 {
                            gpu.set_vfp(
                                iter::once((current_test_point - 1, KilohertzDelta(-45000))),
                                iter::empty(),
                            )?;
                        } else {
                            gpu.set_vfp(
                                iter::once((current_test_point, KilohertzDelta(45000))),
                                iter::empty(),
                            )?;
                        }
                    }
                    flat_curve_modifier_flag = 0;
                    continue;
                }

                if revert_scan_flag == 0 {
                    upper_target_point = current_test_point - 1;
                    print_separator();
                    print_separator();
                    revert_scan_flag = 1;
                    flat_curve_modifier_flag = 1;
                    for gpu in gpus {
                        core_reset_vfp(gpu)?;
                    }
                    current_test_point = lower_init_point;
                } else {
                    let lower_target_point = current_test_point + 1;
                    print_separator();
                    print_separator();
                    break lower_target_point;
                }
            }
        }
    };
    for gpu in gpus {
        core_reset_vfp(gpu)?;
    }
    Ok((
        lower_target_point + margin_threshold_check,
        upper_target_point - margin_threshold_check,
    ))
}

/// Pair each documented thermal-policy limit with the sensor at the same
/// positional index when one exists. The limits are the authoritative list:
/// a shorter/empty `GetThermalSettings` sensor table must never drop them
/// (F87's zip bug). Kept as an iterator so callers can retain optional sensor
/// context/error visibility without tying the two arrays' lengths together.
fn sensor_limits_with_optional_sensor<'a>(
    sensors: &'a [::nvapi::hi::SensorDesc],
    sensor_limits: &'a [::nvapi::hi::SensorLimit],
) -> impl Iterator<
    Item = (
        Option<&'a ::nvapi::hi::SensorDesc>,
        &'a ::nvapi::hi::SensorLimit,
    ),
> {
    sensor_limits
        .iter()
        .enumerate()
        .map(move |(idx, limit)| (sensors.get(idx), limit))
}

pub fn get_gpu_tdp_temp_limit(
    gpus: &[&Gpu],
    mut print_separator: impl FnMut(),
) -> Result<GpuTdpTempLimits, Error> {
    // None until a GPU actually reports the limit — see GpuTdpTempLimits.
    let mut min_tdp_percentage = None;
    let mut max_tdp_percentage = None;
    let mut default_tdp_percentage = None;

    let mut min_temp_lim = None;
    let mut max_temp_lim = None;
    let mut default_temp_lim = None;
    let mut current_pff_curve = None;

    for gpu in gpus {
        let info = gpu.info()?;

        //power limit readout
        for limit in info.power_limits.iter() {
            max_tdp_percentage = Some(limit.range.max);
            min_tdp_percentage = Some(limit.range.min);
            default_tdp_percentage = Some(limit.default);
            print_separator();
            print_separator();
        }

        //temp limit readout — iterate sensor_limits independently; the
        // optional sensor is paired by position when present, never required.
        for (_sensor, limit) in
            sensor_limits_with_optional_sensor(&info.sensors, &info.sensor_limits)
        {
            min_temp_lim = Some(limit.range.min);
            max_temp_lim = Some(limit.range.max);
            default_temp_lim = Some(limit.default);
            if let Some(pff) = &limit.throttle_curve {
                current_pff_curve = Some(pff.clone());
            }
        }
    }

    Ok((
        min_tdp_percentage,
        default_tdp_percentage,
        max_tdp_percentage,
        min_temp_lim,
        default_temp_lim,
        max_temp_lim,
        current_pff_curve,
    ))
}

pub fn find_matching_vfp_point(
    vfp_table: &BTreeMap<usize, VfpPoint>,
    sensor_v: Microvolts,
) -> Option<(&usize, &VfpPoint)> {
    vfp_table
        .iter()
        .min_by_key(|(_, point)| (point.voltage.0 as i64 - sensor_v.0 as i64).abs())
    // Find closest voltage
}

pub fn voltage_frequency_check(
    gpus: &[&Gpu],
    point: usize,
    mut print_separator: impl FnMut(),
) -> Result<(bool, Option<usize>), Error> {
    let mut precise_flag = false;
    let mut matched_point = None;

    for gpu in gpus {
        let status = gpu.status()?;
        let _readout_v = status.voltage.ok_or_else(|| Error::Custom("GPU did not report voltage in status; check if the GPU supports voltage monitoring".into()))?;
        let _readout_f = status.clone().clocks;
        print_separator();

        let current_point = status.clone().vfp.ok_or(Error::VfpUnsupported)?.graphics;

        let _default_v = current_point
            .get(&(point))
            .ok_or(Error::Str("invalid point index"))?
            .voltage;

        let sensor_v = gpu.inner().core_voltage()?;

        if let Some((index, _vfp_point)) = find_matching_vfp_point(&current_point, sensor_v) {
            precise_flag = index.abs_diff(point) < 5;
            matched_point = Some(*index);
        } else {
            precise_flag = false;
            matched_point = None;
        }
        print_separator();
    }
    Ok((precise_flag, matched_point))
}

// ---------------------------------------------------------------------------
// VFP batch-setting helpers used by the CLI autoscan path.
// ---------------------------------------------------------------------------

/// Set the same frequency delta on a VFP point range, propagating errors.
pub fn set_vfp_range(
    gpu: &&Gpu,
    range: std::ops::RangeInclusive<usize>,
    delta_khz: i32,
) -> Result<(), Error> {
    Ok(gpu.set_vfp(
        range.map(|offset| (offset, KilohertzDelta(delta_khz))),
        iter::empty(),
    )?)
}

/// Build the legacy `NvAPI_GPU_SetClocks` V1 (stamp `0x10104`, 260 B)
/// request. SetClocks shares GetAllClocks' 64-slot clock layout: slot 8 is
/// memory kHz (`MHz * 1000`) and slot 30 is core kHz (`MHz * 2000`).
fn build_legacy_set_clocks_v1(
    core_mhz: u32,
    mem_mhz: u32,
) -> ::nvapi::sys::api::NV_GPU_SET_CLOCKS_V1 {
    use ::nvapi::sys::api::{NV_GPU_SET_CLOCKS_V1, NV_GPU_SET_CLOCKS_V1_STAMP};

    let mut info = NV_GPU_SET_CLOCKS_V1::new();
    debug_assert_eq!(info.version.data, NV_GPU_SET_CLOCKS_V1_STAMP);
    let rest = &mut info.rest.data[..];
    rest[8 * 4..8 * 4 + 4].copy_from_slice(&mem_mhz.saturating_mul(1000).to_ne_bytes());
    rest[30 * 4..30 * 4 + 4].copy_from_slice(&core_mhz.saturating_mul(2000).to_ne_bytes());
    info
}

pub fn set_legacy_clocks_nvapi(gpu: &Gpu, core_mhz: u32, mem_mhz: u32) -> Result<(), Error> {
    use ::nvapi::sys::api::{NV_GPU_SET_CLOCKS, NV_GPU_SET_CLOCKS_V1, NvAPI_GPU_SetClocks};

    // 621.40 handler 0x180227200 is a 3-arg ABI:
    // `(hPhysicalGpu, flags: u32, params: *mut NV_GPU_SET_CLOCKS)` with the
    // params pointer in R8. The old hand-written 2-arg call put the pointer in
    // RDX, so the handler read garbage/wrong fields. `flags` is only consumed
    // as a bool (`a2 != 0`) and its semantics are not pinned; pass 0 (no
    // special option). V1 `0x10104` remains the driver-verified 260 B layout.
    let mut info = build_legacy_set_clocks_v1(core_mhz, mem_mhz);
    let status = unsafe {
        NvAPI_GPU_SetClocks(
            *gpu.inner().handle(),
            0,
            (&mut info as *mut NV_GPU_SET_CLOCKS_V1).cast::<NV_GPU_SET_CLOCKS>(),
        )
    };

    if status != ::nvapi::sys::status::NVAPI_OK {
        return Err(Error::Custom(format!(
            "Failed to call legacy interface NvAPI_GPU_SetClocks, error code: {:?}",
            status
        )));
    }

    Ok(())
}

#[cfg(test)]
mod vfp_default_inference_tests {
    use super::{
        PrivateStockFamily, PrivateVfpDefaults, hopper_private_defaults, infer_missing_vfp_default,
        is_turing_gpu_type, pascal_private_defaults, private_stock_default_family,
        turing_private_defaults, turing_stock_defaults,
    };
    use ::nvapi::hi::{Kilohertz, KilohertzDelta, Microvolts, VfPoint, VfPointType};
    use std::collections::HashMap;

    // Raw captures from the live RTX 2080 Ti / 620.70.10 audit:
    // public VFP V3 GetStatus 0x21537AD4 (point_default empty, overclocked
    // copy == current) + private VFP GetStatus 0x7FEE9032 (stock defaults).
    const TURING_2080TI: &str = include_str!("../tests/fixtures/turing-2080ti-vfp.json");

    // Build the defaults through the PRODUCTION collection path
    // (`turing_stock_defaults`) from the fixture's private rows
    // [index, record_type, default_mhz, current_mhz, voltage_uV] instead of
    // re-deriving the map by hand — a collection/filter regression now fails
    // the test instead of silently passing.
    fn load_defaults() -> PrivateVfpDefaults {
        let doc: serde_json::Value = serde_json::from_str(TURING_2080TI).unwrap();
        let pts = load_private_points(&doc);
        let map = super::turing_stock_defaults(&pts);
        assert_eq!(
            map.len(),
            138,
            "every fixture row carries a positive default"
        );
        PrivateVfpDefaults::PrivateStock(map)
    }

    fn load_private_points(doc: &serde_json::Value) -> ::nvapi::ClkVfPointsPrivate {
        use ::nvapi::{ClkVfPointPrivate, ClkVfPointsPrivate};
        let points = doc["private_vftable"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| ClkVfPointPrivate {
                bank: 0,
                index: row[0].as_u64().unwrap() as u16,
                record_type: row[1].as_u64().unwrap() as u8,
                freq_default_mhz: row[2].as_u64().unwrap() as u32,
                freq_current_mhz: row[3].as_u64().unwrap() as u32,
                voltage_uV: row[4].as_u64().unwrap() as u32,
                ..Default::default()
            })
            .collect();
        ClkVfPointsPrivate {
            points,
            ..Default::default()
        }
    }

    #[test]
    fn turing_public_vfp_defaults_use_private_stock_curve() {
        let defaults = load_defaults();
        let doc: serde_json::Value = serde_json::from_str(TURING_2080TI).unwrap();
        let mut graphics = Vec::new();
        let mut memory = Vec::new();
        for row in doc["public_v3"].as_array().unwrap() {
            let index = row[0].as_u64().unwrap() as usize;
            let domain = row[1].as_str().unwrap();
            let freq_khz = row[3].as_u64().unwrap() as u32;
            let public_default = row[4].as_u64().unwrap() as u32;
            let delta_khz = row[5].as_u64().unwrap() as u32;
            let voltage_uv = row[6].as_u64().unwrap() as u32;
            // The live V3 status leaves the default plane empty.
            assert_eq!(public_default, 0);
            assert_eq!(delta_khz, 0);
            let point_type = match row[2].as_str().unwrap() {
                "programmable" => VfPointType::Prog,
                "fixed" => VfPointType::Fixed,
                "dyn" => VfPointType::Dyn,
                other => panic!("unexpected point type {other}"),
            };
            let mut point = VfPoint {
                point_type,
                voltage: Microvolts(voltage_uv),
                frequency: Kilohertz(freq_khz),
                delta: KilohertzDelta(delta_khz as i32),
                default_frequency: Kilohertz(public_default),
            };
            infer_missing_vfp_default(&mut point, index, Some(&defaults)).unwrap();
            // Inference must never move the configured/current frequency.
            assert_eq!(point.frequency.0, freq_khz);
            match domain {
                "graphics" => graphics.push((index, point)),
                "memory" => memory.push((index, point)),
                other => panic!("unexpected domain {other}"),
            }
        }
        assert_eq!(graphics.len(), 128);
        assert_eq!(memory.len(), 5);
        // Boundary values reconciled against the private table:
        // current 465..2040 MHz, stock default 405..1980 MHz.
        assert_eq!(graphics[0].1.frequency.0, 465_000);
        assert_eq!(graphics[0].1.default_frequency.0, 405_000);
        assert_eq!(graphics[127].1.frequency.0, 2_040_000);
        assert_eq!(graphics[127].1.default_frequency.0, 1_980_000);
        for ((index, point), _) in graphics.iter().zip(0..) {
            assert!(
                point.frequency.0 > point.default_frequency.0,
                "graphics point {index} should keep the +60 MHz current/default gap"
            );
            assert_eq!(point.frequency.0 - point.default_frequency.0, 60_000);
        }
        // Memory bins already have matching public/private values.
        assert_eq!(memory[0].1.frequency.0, 405_000);
        assert_eq!(memory[0].1.default_frequency.0, 405_000);
        assert_eq!(memory[4].1.frequency.0, 7_000_000);
        assert_eq!(memory[4].1.default_frequency.0, 7_000_000);
    }

    #[test]
    fn missing_private_entry_is_refused_and_present_default_kept() {
        let defaults = PrivateVfpDefaults::PrivateStock(HashMap::new());
        let mut point = VfPoint {
            point_type: VfPointType::Prog,
            voltage: Microvolts(900_000),
            frequency: Kilohertz(1_800_000),
            delta: KilohertzDelta(-50_000),
            default_frequency: Kilohertz(0),
        };
        // A partial/missing Turing private row must fail explicitly instead
        // of fabricating current − delta (65 MHz bias on the live 2080 Ti).
        let err = infer_missing_vfp_default(&mut point, 3, Some(&defaults)).unwrap_err();
        assert!(err.to_string().contains("missing"), "{err}");
        assert_eq!(point.default_frequency.0, 0);
        // A present default is never overwritten, even if the map is empty.
        let mut present = point.clone();
        present.default_frequency = Kilohertz(1_900_000);
        infer_missing_vfp_default(&mut present, 3, Some(&defaults)).unwrap();
        assert_eq!(present.default_frequency.0, 1_900_000);
        // Modern drivers (no Pascal/Turing scope) keep the generic fallback.
        let mut modern = VfPoint {
            default_frequency: Kilohertz(0),
            ..point
        };
        infer_missing_vfp_default(&mut modern, 3, None).unwrap();
        assert_eq!(modern.default_frequency.0, 1_850_000);
    }

    #[test]
    fn empty_or_zero_private_tables_are_rejected() {
        let pts = ::nvapi::ClkVfPointsPrivate::default();
        let ctrl = ::nvapi::ClkVfControlPrivate::default();
        assert!(turing_stock_defaults(&pts).is_empty());
        assert!(turing_private_defaults(&pts).is_err());
        assert!(hopper_private_defaults(&pts).is_err());
        assert!(pascal_private_defaults(&pts, &ctrl).is_err());
    }

    #[test]
    fn hopper_public_vfp_defaults_use_private_stock_and_fail_closed() {
        use ::nvapi::{ClkVfPointPrivate, ClkVfPointsPrivate};

        assert_eq!(
            private_stock_default_family(super::GpuType::ServerHopper),
            Some(PrivateStockFamily::Hopper)
        );
        assert_eq!(
            private_stock_default_family(super::GpuType::Desktop20Series),
            Some(PrivateStockFamily::Turing)
        );
        assert_eq!(
            private_stock_default_family(super::GpuType::Desktop40Series),
            None
        );

        // Synthetic H200-like Hopper private table: stock defaults on the
        // same absolute indices as the public graphics curve; current may be
        // higher when an offset is active.
        let pts = ClkVfPointsPrivate {
            points: vec![
                ClkVfPointPrivate {
                    bank: 0,
                    index: 0,
                    record_type: 8,
                    voltage_uV: 450_000,
                    freq_default_mhz: 210,
                    freq_current_mhz: 210,
                    ..Default::default()
                },
                ClkVfPointPrivate {
                    bank: 0,
                    index: 1,
                    record_type: 8,
                    voltage_uV: 1_000_000,
                    freq_default_mhz: 1_980,
                    freq_current_mhz: 2_040,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let defaults = hopper_private_defaults(&pts).unwrap();

        // Public H200 VFP: default_frequency=0 and delta=0. Hopper inference
        // must take the private stock default, never current − delta.
        let mut point = VfPoint {
            point_type: VfPointType::Fixed,
            voltage: Microvolts(1_000_000),
            frequency: Kilohertz(2_040_000),
            delta: KilohertzDelta(0),
            default_frequency: Kilohertz(0),
        };
        infer_missing_vfp_default(&mut point, 1, Some(&defaults)).unwrap();
        assert_eq!(point.default_frequency.0, 1_980_000);
        assert_eq!(point.frequency.0, 2_040_000);

        // A point with no private stock row is an explicit failure and keeps
        // default_frequency=0 (no fabricated current − delta default).
        let mut missing = point.clone();
        missing.default_frequency = Kilohertz(0);
        let err = infer_missing_vfp_default(&mut missing, 9, Some(&defaults)).unwrap_err();
        assert!(err.to_string().contains("missing"), "{err}");
        assert_eq!(missing.default_frequency.0, 0);
    }

    #[test]
    fn pascal_fixed_inference_still_applies_half_axis_offset() {
        let mut map = HashMap::new();
        map.insert(5u16, (1_900u32, 0u32, 129_300u32));
        map.insert(6u16, (1_900u32, 1u32, 129_300u32));
        let defaults = PrivateVfpDefaults::PascalFixed(map);
        let mut mode0 = VfPoint {
            point_type: VfPointType::Fixed,
            voltage: Microvolts(1_000_000),
            frequency: Kilohertz(1_927_500),
            delta: KilohertzDelta(0),
            default_frequency: Kilohertz(0),
        };
        let mut mode1 = mode0.clone();
        infer_missing_vfp_default(&mut mode0, 5, Some(&defaults)).unwrap();
        assert_eq!(mode0.default_frequency.0, 1_900_000 - 129_300 / 2);
        infer_missing_vfp_default(&mut mode1, 6, Some(&defaults)).unwrap();
        assert_eq!(mode1.default_frequency.0, 1_900_000);
    }

    #[test]
    fn turing_scope_covers_tu10x_tu11x_but_not_ampere() {
        for t in [
            super::GpuType::Desktop20Series,
            super::GpuType::Mobile20Series,
            super::GpuType::Desktop16Series,
            super::GpuType::Mobile16Series,
            super::GpuType::WorkstationTuring,
            super::GpuType::ServerTuringTesla,
        ] {
            assert!(is_turing_gpu_type(t), "{t:?}");
        }
        for t in [
            super::GpuType::Desktop30Series,
            super::GpuType::Desktop40Series,
            super::GpuType::Desktop10Series,
            super::GpuType::ServerPascal,
        ] {
            assert!(!is_turing_gpu_type(t), "{t:?}");
        }
    }
}

#[cfg(test)]
mod temp_limit_iter_tests {
    use super::sensor_limits_with_optional_sensor;
    use ::nvapi::hi::{Celsius, Range, SensorDesc, SensorLimit, ThermalController, ThermalTarget};

    fn limit(min: i32, max: i32, default: i32) -> SensorLimit {
        SensorLimit {
            range: Range {
                min: Celsius(min),
                max: Celsius(max),
            },
            default: Celsius(default),
            flags: 0,
            throttle_curve: None,
        }
    }

    fn sensor(target: ThermalTarget) -> SensorDesc {
        SensorDesc {
            controller: ThermalController::GpuInternal,
            target,
            range: Range {
                min: Celsius(-40),
                max: Celsius(150),
            },
            channel_num: None,
            channel_type: None,
            offset_sw: None,
            offset_hw: None,
            scaling: None,
            same_sensor_as: None,
        }
    }

    #[test]
    fn legacy_set_clocks_v1_uses_typed_3arg_abi_and_clock_offsets() {
        use super::build_legacy_set_clocks_v1;
        use ::nvapi::sys::api::{
            NV_GPU_SET_CLOCKS, NV_GPU_SET_CLOCKS_V1, NV_GPU_SET_CLOCKS_V1_STAMP,
            NvAPI_GPU_SetClocks,
        };

        let req = build_legacy_set_clocks_v1(1800, 7000);
        assert_eq!(req.version.data, NV_GPU_SET_CLOCKS_V1_STAMP);
        assert_eq!(
            std::mem::size_of::<NV_GPU_SET_CLOCKS_V1>(),
            260,
            "V1 SetClocks layout is version + 64 clock slots"
        );
        let rest = &req.rest.data[..];
        assert_eq!(
            u32::from_ne_bytes(rest[8 * 4..8 * 4 + 4].try_into().unwrap()),
            7_000_000
        );
        assert_eq!(
            u32::from_ne_bytes(rest[30 * 4..30 * 4 + 4].try_into().unwrap()),
            3_600_000
        );

        // Compile-time ABI pin: handle RCX, flags EDX, typed params R8.
        let _: unsafe fn(
            ::nvapi::sys::api::NvPhysicalGpuHandle,
            u32,
            *mut NV_GPU_SET_CLOCKS,
        ) -> ::nvapi::sys::NvAPI_Status = NvAPI_GPU_SetClocks;
    }

    #[test]
    fn sensor_limits_survive_empty_or_shorter_sensor_table() {
        let limits = [limit(65, 91, 83), limit(70, 95, 87)];

        // Empty sensors: all documented limits are still yielded.
        let empty: Vec<_> = sensor_limits_with_optional_sensor(&[], &limits).collect();
        assert_eq!(empty.len(), 2);
        assert!(empty.iter().all(|(s, _)| s.is_none()));
        assert_eq!(empty[0].1.range.min, Celsius(65));
        assert_eq!(empty[1].1.default, Celsius(87));

        // One sensor but two limits: the second survives without pairing.
        let sensors = [sensor(ThermalTarget::Gpu)];
        let paired: Vec<_> = sensor_limits_with_optional_sensor(&sensors, &limits).collect();
        assert_eq!(paired.len(), 2);
        assert_eq!(paired[0].0.map(|s| s.target), Some(ThermalTarget::Gpu));
        assert!(paired[1].0.is_none());
        assert_eq!(paired[1].1.range.max, Celsius(95));

        // More sensors than limits: array length is limit-driven.
        let many_sensors = [sensor(ThermalTarget::Gpu), sensor(ThermalTarget::Gpu)];
        let short_limits = [limit(65, 91, 83)];
        let out: Vec<_> =
            sensor_limits_with_optional_sensor(&many_sensors, &short_limits).collect();
        assert_eq!(out.len(), 1);
        assert!(out[0].0.is_some());
    }
}
