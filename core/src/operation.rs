use super::Wm2AcousticMode;
use super::error::Error;
use super::nvapi as low_nvapi;
use super::nvml as low_nvml;
use super::result::{
    ApiRestrictionState, AppliedValue, AutoBoostState, BatchReport, ClockOffset,
    CompactPolicyStatusEntry, DNotifierInfo, DNotifierLevel, DisplayInfo, EdidData,
    FanCurvePointReadout, FanCurveReadout, FanCurvesReadout, FanInfo, NvapiCoolerInfoEntry,
    NvapiFanPercentResult, NvapiFanPolicyEntry, NvapiFanPolicyInfo, NvapiFanRpmResult,
    NvapiPStateLockEntry, NvapiPStateLockStatus, NvapiPStateNativeLock, NvapiPerfFreqCap,
    OperationKind, OperationReport, OvervoltApplied, PStateLevelEntry, PStateLevelsInfo,
    PowerCeilingInfo, PowerModeStatus, PstateBaseVoltage, PstateClockRange,
    SupportedApplicationClocks, TargetOutcome, TargetTempPolicy, TdpTempLimits,
    TemperatureThreshold, ThermalPolicyStatusEntry, ThermalSensorReading, ThrottleReason,
    ThrottleStatus, VbiosImageReadout, VfeTablesState, VfeVarWrite, ViolationEntry,
    ViolationStatusReport, VoltageBoostState, VoltageFrequencyCheck,
};
use super::target::GpuTarget;
use super::types::{NvapiLockedVoltageTarget, VfpResetDomain};
use ::nvapi::hi::{
    ClockDomain, ClockLockEntry, CoolerPolicy, Gpu, Kilohertz, KilohertzDelta, MicrovoltsDelta,
    PState, Percentage, SensorThrottle, VfPoint,
};
use nvml_wrapper::enum_wrappers::device::{Api, PerformanceState};

fn nvapi_clock_domain_to_nvml(
    domain: ClockDomain,
) -> Option<nvml_wrapper::enum_wrappers::device::Clock> {
    use nvml_wrapper::enum_wrappers::device::Clock;
    match domain {
        ClockDomain::Graphics => Some(Clock::Graphics),
        ClockDomain::Memory => Some(Clock::Memory),
        ClockDomain::Processor => Some(Clock::SM),
        ClockDomain::Video => Some(Clock::Video),
        _ => None,
    }
}
use nvml_wrapper::enums::device::FanControlPolicy;

pub trait GpuOperation {
    type Output;

    fn kind(&self) -> OperationKind;
    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error>;
}

/// Non-generic preflight shared by every [`run`] monomorphization. Keeping the
/// wake classification and error-ledger reset here stops ~176 downstream
/// `GpuOperation` instantiations from duplicating this body in codegen.
fn prepare_operation(operation: OperationKind, target: &GpuTarget<'_>) {
    // Pre-wake the dGPU before NVAPI write ops. 610+ mobile drivers aggressively
    // enter GC6/GCOFF at idle (5-20s), making NVAPI writes fail with
    // GpuNotPowered (-220). force_gc6_exit independently wakes a GCOFF'd dGPU
    // (empirically verified — plain GET/SET do NOT wake it).
    //
    // Two-stage gate (GpuType::needs_gc6_wake is the single source of truth,
    // also used by the auto-optimizer's explicit native wakes):
    //  1. is_mobile() (by GPU model) filters out positively-identified desktop
    //     GPUs — those skip the wake entirely (zero escape cost).
    //  2. For mobile OR Unknown OR info()-unreadable (likely already GCOFF)
    //     GPUs, call force_gc6_exit. Its own return value is the native
    //     fallback: desktop/unknown-that's-really-desktop returns
    //     NoImplementation (-104, ignored); mobile returns OK and wakes.
    if operation.is_nvapi_write()
        && let Ok(gpu) = target.nvapi()
    {
        let need_wake = match gpu.info() {
            Ok(info) => match fetch_gpu_type(&info) {
                Ok(t) => t.needs_gc6_wake(),
                Err(_) => true, // can't classify -> conservative wake
            },
            Err(_) => true, // info() failed (likely GCOFF) -> wake
        };
        if need_wake {
            let _ = gpu.force_gc6_exit(); // best-effort; -104 etc. ignored
        }
    }
    // Scope the last-error ledger to the operation itself. The wake-gate
    // classification above probes ~30 info() surfaces with soft-fail, and
    // every tolerated failure is still RECORDED in the ledger (TCC cards:
    // GetConnectedDisplayIds -6; WDDM laptops: the GetCoolerSettings
    // fallback NotSupported, ...). Left in place, a LOCAL refusal inside
    // the operation — e.g. the ClkDomains V2 record-type gate, which
    // issues no failing NVAPI call at all — would surface one of those
    // stale probe errors as the "Last NVAPI error" under supported:false,
    // blaming the write on a display/fan probe that has nothing to do
    // with it.
    ::nvapi::clear_status_error();
}

pub fn run<O: GpuOperation>(
    target: &GpuTarget<'_>,
    op: O,
) -> Result<OperationReport<O::Output>, Error> {
    let operation = op.kind();
    prepare_operation(operation, target);
    let output = op.run(target)?;
    Ok(OperationReport {
        target: target.id,
        operation,
        output,
        warnings: Vec::new(),
    })
}

pub fn run_many<O: GpuOperation + Clone>(
    targets: &[GpuTarget<'_>],
    op: O,
) -> Result<BatchReport<O::Output>, Error> {
    let operation = op.kind();
    let outcomes = targets
        .iter()
        .map(|target| match run(target, op.clone()) {
            Ok(report) => TargetOutcome::Ok(report),
            Err(error) => TargetOutcome::Err {
                target: target.id,
                error,
            },
        })
        .collect();
    Ok(BatchReport {
        operation,
        outcomes,
    })
}

#[derive(Clone, Copy, Debug)]
pub struct QueryGpuInfo;

impl GpuOperation for QueryGpuInfo {
    type Output = ::nvapi::hi::GpuInfo;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryGpuInfo
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let mut info = target.nvapi()?.info().map_err(Error::from)?;
        if info.uuid.is_none()
            && let Ok(nvml) = target.nvml()
        {
            info.uuid = low_nvml::query_nvml_uuid(nvml, target.id.0);
        }
        // GetMemoryInfo/GetMemoryInfoEx are QI-absent on Linux libnvidia-api
        // (live 620.70.10: memory=null). Fill the NVAPI shape from NVML's
        // memory_info when the native read failed, preserving the native
        // error and tagging the provenance (`memory_source`).
        //
        // Linux-only: the NVML device-level query is unsafe on Windows
        // polling paths (a stale handle segfaults inside nvml.dll with no
        // pre-call detection — see the pynvoc dashboard constraints), and on
        // Windows NVAPI GetMemoryInfo works anyway.
        if info.memory.is_none() {
            if cfg!(target_os = "linux")
                && let Ok(nvml) = target.nvml()
                && let Some(mem) = low_nvml::query_nvml_memory_info(nvml, target.id.0)
            {
                info.memory = Some(mem);
                info.memory_source = Some("nvml".to_string());
            } else if info.memory_error.is_none() {
                info.memory_error = Some(
                    "NvAPI_GPU_GetMemoryInfo returned no data and the NVML memory_info fallback is unavailable"
                        .to_string(),
                );
            }
        } else if info.memory_source.is_none() {
            info.memory_source = Some("nvapi".to_string());
        }
        // Linux libnvidia-api doesn't implement GetGPUType/GetSystemType/
        // GetFoundry (-3/-104) — derive what we can from our own card
        // knowledge instead of reporting "Unknown" (see gpu_type.rs).
        super::gpu_type::fill_identity_gaps(&mut info);
        Ok(info)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QueryGpuSettings;

/// Lightweight read-only `NvAPI_GPU_GetArchInfo` query (no soft-probe
/// cascade): used to gate unverified RM surfaces before calling them.
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiArchInfo;

impl GpuOperation for QueryNvapiArchInfo {
    type Output = ::nvapi::ArchInfo;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiArchInfo
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target.nvapi()?.inner().architecture().map_err(Error::from)
    }
}

/// Architecture-aware predicate mirroring nvapi-rs
/// `PhysicalGpu::counter_measure_blocked()` (GB10/Hopper/Unknown or
/// unreadable arch, with `NVOC_ALLOW_COUNTER_MEASURE` /
/// `NVOC_GB10_ALLOW_COUNTER_MEASURE` opt-ins). Used to refuse the
/// counter-based MEASURE / FreqsEnum paths without even entering the guarded
/// nvapi-rs wrapper. Read-only: performs only identity/arch getters.
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiCounterMeasureBlocked;

impl GpuOperation for QueryNvapiCounterMeasureBlocked {
    type Output = bool;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiCounterMeasureBlocked
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        Ok(target.nvapi()?.inner().counter_measure_blocked())
    }
}

/// True when the per-domain `ClockClkDomainFreqsEnum` sweep (0x40BDDB36,
/// RM 0x2080901a, selectors 0..=9) is unverified for this GPU and must be
/// skipped by default: GB10/GB20B (unified-memory SoC whose ArchInfo is
/// GB200:0x0B), Hopper/GH100 (first-live H100; 580 shim handler 0x37af0
/// does not validate selectors), unknown architecture, or an unreadable
/// architecture query. Fail-closed; the single architecture guard lives in
/// `nvapi-rs` and honors `NVOC_ALLOW_FREQS_ENUM=1` /
/// `NVOC_FREQ_ENUM_SWEEP=<max>` explicit opt-ins.
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiFreqsEnumBlocked;

impl GpuOperation for QueryNvapiFreqsEnumBlocked {
    type Output = bool;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiFreqsEnumBlocked
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        Ok(target.nvapi()?.inner().freqs_enum_blocked())
    }
}

impl GpuOperation for QueryGpuSettings {
    type Output = ::nvapi::hi::GpuSettings;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryGpuSettings
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target.nvapi()?.settings().map_err(Error::from)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QueryGpuStatus;

impl GpuOperation for QueryGpuStatus {
    type Output = ::nvapi::hi::GpuStatus;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryGpuStatus
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let mut status = target.nvapi()?.status().map_err(Error::from)?;
        // Linux libnvidia-api GetMemoryInfo is QI-null; fill the status
        // memory block from NVML so get-status/pynvoc do not serialize null.
        //
        // Linux-only by the same token as QueryGpuInfo: this is the 1 Hz
        // pynvoc dashboard poll path, and an NVML device-level query on a
        // stale handle segfaults inside nvml.dll on Windows (no pre-call
        // detection). Windows keeps the NVAPI block or null.
        if status.memory.is_none()
            && cfg!(target_os = "linux")
            && let Ok(nvml) = target.nvml()
            && let Some(mem) = low_nvml::query_nvml_memory_info(nvml, target.id.0)
        {
            status.memory = Some(mem);
        }
        // Linux 580 libnvidia-api QI-absent `NvAPI_GPU_GetECCErrorInfo`
        // (LinuxAbsent); Gpu::status() degrades that failure to zero counters,
        // and the shim's GetECCErrorInfoEx returns zeros on H200/GH100. When
        // NVAPI has no nonzero counters, fill from NVML total ECC counters
        // (same source as nvidia-smi) so get-status does not display fake
        // zeros. Callers that need provenance/fail-closed presentation use
        // [`resolve_status_ecc_errors`] (get-status does).
        if cfg!(target_os = "linux")
            && let (Some(errors), EccErrorsSource::Nvml) = resolve_status_ecc_errors(target)
        {
            status.ecc.errors = errors;
        }
        Ok(status)
    }
}

/// Provenance of the ECC error counters reported by `get-status`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EccErrorsSource {
    /// NVAPI `NvAPI_GPU_GetECCErrorInfo` returned nonzero counters.
    Nvapi,
    /// NVAPI had no nonzero counters and NVML's four total-ECC queries
    /// (`nvmlDeviceGetTotalEccErrors`) all answered.
    Nvml,
    /// Neither source produced trustworthy counters. The serialized zero
    /// defaults are placeholders and must not be presented as measurements.
    Unavailable,
}

impl EccErrorsSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Nvapi => "nvapi",
            Self::Nvml => "nvml",
            Self::Unavailable => "unavailable",
        }
    }
}

/// Pure Linux ECC error source selection for `get-status`.
///
/// `nvapi_has_counters` is true only when NVAPI returned a non-all-zero
/// counter payload (the shim's all-zero payload is not treated as measured);
/// `nvml_fallback_available` is true only when all four NVML total-ECC
/// queries answered. NVAPI wins when it has real counters, otherwise NVML
/// fills, otherwise the result is [`EccErrorsSource::Unavailable`] and
/// callers must fail closed (null errors + note), never present the all-zero
/// NVAPI defaults as measured.
pub fn select_ecc_errors_source(
    nvapi_has_counters: bool,
    nvml_fallback_available: bool,
) -> EccErrorsSource {
    if nvapi_has_counters {
        EccErrorsSource::Nvapi
    } else if nvml_fallback_available {
        EccErrorsSource::Nvml
    } else {
        EccErrorsSource::Unavailable
    }
}

/// Resolve ECC error counters + provenance consistently with
/// [`QueryGpuStatus`]'s Linux NVML fallback.
///
/// `None` with [`EccErrorsSource::Unavailable`] means neither NVAPI nor NVML
/// produced trustworthy counters; callers must fail closed rather than emit
/// the all-zero NVAPI defaults as measured values. On non-Linux platforms the
/// NVML fallback is never attempted (Windows NVML device queries are unsafe
/// on stale handles), so only nonzero NVAPI counters yield a source.
pub fn resolve_status_ecc_errors(
    target: &GpuTarget<'_>,
) -> (Option<::nvapi::EccErrors>, EccErrorsSource) {
    let nvapi_errors = target
        .nvapi()
        .ok()
        .and_then(|gpu| gpu.inner().ecc_errors().ok());
    let nvapi_has_counters = nvapi_errors
        .as_ref()
        .is_some_and(|errors| !ecc_errors_all_zero(errors));
    let nvml_errors = if cfg!(target_os = "linux") && !nvapi_has_counters {
        target
            .nvml()
            .ok()
            .and_then(|nvml| low_nvml::query_nvml_ecc_errors(nvml, target.id.0))
    } else {
        None
    };
    match select_ecc_errors_source(nvapi_has_counters, nvml_errors.is_some()) {
        EccErrorsSource::Nvapi => (nvapi_errors, EccErrorsSource::Nvapi),
        EccErrorsSource::Nvml => (nvml_errors, EccErrorsSource::Nvml),
        EccErrorsSource::Unavailable => (None, EccErrorsSource::Unavailable),
    }
}

fn ecc_errors_all_zero(errors: &::nvapi::EccErrors) -> bool {
    errors.current.single_bit_errors == 0
        && errors.current.double_bit_errors == 0
        && errors.aggregate.single_bit_errors == 0
        && errors.aggregate.double_bit_errors == 0
}

#[cfg(test)]
mod ecc_source_tests {
    use super::{EccErrorsSource, ecc_errors_all_zero, select_ecc_errors_source};

    #[test]
    fn source_selection_prefers_nvapi_then_nvml_then_unavailable() {
        assert_eq!(
            select_ecc_errors_source(true, false),
            EccErrorsSource::Nvapi
        );
        assert_eq!(select_ecc_errors_source(true, true), EccErrorsSource::Nvapi);
        assert_eq!(select_ecc_errors_source(false, true), EccErrorsSource::Nvml);
        // Declined fallback (NVAPI all-zero/unavailable and any of the four
        // NVML queries failed) must report unavailable, never fake zeros.
        assert_eq!(
            select_ecc_errors_source(false, false),
            EccErrorsSource::Unavailable
        );
        assert_eq!(EccErrorsSource::Nvapi.as_str(), "nvapi");
        assert_eq!(EccErrorsSource::Nvml.as_str(), "nvml");
        assert_eq!(EccErrorsSource::Unavailable.as_str(), "unavailable");
    }

    #[test]
    fn all_zero_detection_rejects_every_nonzero_counter() {
        let zeros = ::nvapi::EccErrors::default();
        assert!(ecc_errors_all_zero(&zeros));
        for field in 0..4 {
            let mut errors = ::nvapi::EccErrors::default();
            match field {
                0 => errors.current.single_bit_errors = 1,
                1 => errors.current.double_bit_errors = 1,
                2 => errors.aggregate.single_bit_errors = 1,
                _ => errors.aggregate.double_bit_errors = 1,
            }
            assert!(!ecc_errors_all_zero(&errors), "field {field}");
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QueryPowerLimits;

impl GpuOperation for QueryPowerLimits {
    type Output = super::result::PowerLimits;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryPowerLimits
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let (min_watts, current_watts, max_watts) =
            low_nvml::query_nvml_power_watts(target.nvml()?, target.id.0).ok_or_else(|| {
                Error::Custom(format!(
                    "failed to query NVML power limits for GPU {}",
                    target.id.0
                ))
            })?;
        Ok(super::result::PowerLimits {
            min_watts,
            current_watts,
            max_watts,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SetPowerLimit {
    pub watts: u32,
}

impl GpuOperation for SetPowerLimit {
    type Output = AppliedValue<u32>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetPowerLimit
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvml::set_nvml_power_limit(target.nvml()?, target.id.0, self.watts)?;
        Ok(AppliedValue {
            requested: self.watts,
            applied: self.watts,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QueryTemperatureThresholds;

/// Legacy 3-sensor thermal view via `NvAPI_GPU_GetThermalSettings`
/// (0xE3640A56, struct V2/0x20044, sensorIndex=ALL). Reports the GPU core /
/// Memory / Board sensors with their physical ranges — the same source
/// AmpereOC's thermal-attenuation estimator reads (target==GPU → current).
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiThermalSettings;

impl GpuOperation for QueryNvapiThermalSettings {
    type Output = Vec<ThermalSensorReading>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiThermalSettings
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let sensors = target
            .nvapi()?
            .inner()
            .thermal_settings(None)
            .map_err(Error::from)?;
        Ok(sensors
            .into_iter()
            .map(|s| ThermalSensorReading {
                target: s.target,
                controller: s.controller,
                current_c: s.current_temperature.0,
                min_c: s.default_temperature_range.min.0,
                max_c: s.default_temperature_range.max.0,
            })
            .collect())
    }
}

/// NVIDIA App power-mode (均衡/高性能) read via the ClientPowerModes family —
/// the App's Balanced/Max toggle. Reports the support gate
/// (`max_mode_idx == 1`) alongside the active mode.
#[derive(Clone, Copy, Debug)]
pub struct GetPowerMode;

impl GpuOperation for GetPowerMode {
    type Output = PowerModeStatus;

    fn kind(&self) -> OperationKind {
        OperationKind::GetPowerMode
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        let (mode_mask, max_mode_idx) =
            gpu.inner().power_modes_capability().map_err(Error::from)?;
        let supported = max_mode_idx == 1;
        let active = if supported {
            gpu.inner().power_mode().map_err(Error::from)?
        } else {
            "N/A"
        };
        Ok(PowerModeStatus {
            supported,
            active,
            mode_mask,
            max_mode_idx,
        })
    }
}

/// NVIDIA App power-mode SET (`Max` = 高性能, `false` = 均衡 Balanced).
#[derive(Clone, Copy, Debug)]
pub struct SetPowerMode {
    pub max: bool,
}

impl GpuOperation for SetPowerMode {
    type Output = AppliedValue<bool>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetPowerMode
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        // Reject on unsupported GPUs with the App's own gate so the user
        // gets a clear message instead of a driver -9/-1.
        let (_, max_mode_idx) = gpu.inner().power_modes_capability().map_err(Error::from)?;
        if max_mode_idx != 1 {
            return Err(Error::Custom(format!(
                "power mode (Balanced/Max) not supported on this GPU (max_mode_idx={max_mode_idx:#x})"
            )));
        }
        gpu.inner().set_power_mode(self.max).map_err(Error::from)?;
        Ok(AppliedValue {
            requested: self.max,
            applied: self.max,
        })
    }
}

/// Read the GPU fan-curve table (`ClientFanPoliciesGetControl` NDA
/// 0xE543C540, struct magic 0x200DC). RE'd from ref tool's pollFanCurve —
/// one snapshot holds up to 4 curve slots × 3 (temp, RPM) points. Curves
/// are typically settable/readable on desktops only; mobile boards drive
/// their fans through the EC.
#[derive(Clone, Copy, Debug)]
pub struct GetFanCurves;

impl GpuOperation for GetFanCurves {
    type Output = FanCurvesReadout;

    fn kind(&self) -> OperationKind {
        OperationKind::GetFanCurves
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let info = target
            .nvapi()?
            .inner()
            .fan_curves_detailed()
            .map_err(Error::from)?;
        Ok(FanCurvesReadout {
            supported: info.supported,
            layout: info.layout,
            reason: info.reason,
            curves: info
                .curves
                .into_iter()
                .map(|c| FanCurveReadout {
                    index: c.index,
                    points: c
                        .points
                        .into_iter()
                        .map(|p| FanCurvePointReadout {
                            temp_c: p.temp_c,
                            rpm: p.rpm,
                        })
                        .collect(),
                })
                .collect(),
            legacy_policy_ids: info.legacy_flags.iter().map(|f| f.policy_id).collect(),
        })
    }
}

/// Write one fan-curve slot via the ref tool RMW protocol (GET snapshot →
/// patch the target slot's 3 (temp, RPM) points → SET the whole table back).
/// Driver enforces strict monotonicity across all lanes.
#[derive(Clone, Debug)]
pub struct SetFanCurve {
    pub index: u8,
    pub points: Vec<FanCurvePointReadout>,
}

impl GpuOperation for SetFanCurve {
    type Output = AppliedValue<Vec<FanCurvePointReadout>>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetFanCurve
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let curve = ::nvapi::hi::FanCurve {
            index: self.index,
            points: self
                .points
                .iter()
                .map(|p| ::nvapi::hi::FanCurvePoint {
                    temp_c: p.temp_c,
                    rpm: p.rpm,
                })
                .collect(),
        };
        target
            .nvapi()?
            .inner()
            .set_fan_curve(&curve)
            .map_err(Error::from)?;
        Ok(AppliedValue {
            requested: self.points.clone(),
            applied: self.points.clone(),
        })
    }
}

/// Reset one fan-curve slot to factory (ref tool 2's `GPUHandle::resetFanCurve`:
/// FanPolicySetControl NDA 0x2B2A2A45, struct magic 0x214AC — GET the policy
/// block, OR `1 << index` into the +0x08 reset bitmask, SET). This is
/// ref tool 2's NVAPI fan reset; unlike the public RestoreCoolerSettings it works
/// on GPUs whose user-mode cooler table isn't exposed (desktop 3060/2070
/// reject RestoreCoolerSettings with NOT_SUPPORTED).
#[derive(Clone, Copy, Debug)]
pub struct ResetFanCurve {
    pub index: u8,
}

impl GpuOperation for ResetFanCurve {
    type Output = AppliedValue<u8>;

    fn kind(&self) -> OperationKind {
        OperationKind::ResetFanCurve
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .inner()
            .reset_fan_curve(self.index as u32)
            .map_err(Error::from)?;
        Ok(AppliedValue {
            requested: self.index,
            applied: self.index,
        })
    }
}

/// NVAPI fan reset that actually undoes a pinned level on modern cards.
///
/// Live A/B (1650 Super + A4000, 2026-09-03, probe-fan-reset): the NDA
/// ClientFanCoolers control block carries a per-cooler level-override flag
/// (`NV_GPU_CLIENT_FAN_COOLER_CONTROL_V1.flags` bit0) next to the pinned
/// level. Applying "continuous + level %" works BECAUSE
/// `CoolerSettings::to_raw` sets bit0 with the level — and the ONLY reset
/// that takes effect is writing the same block back with bit0 CLEARED
/// (`level: None`): the A4000 returned to its auto curve (tach drifted
/// 2515→1535 rpm) and the 1650 Super returned to its stock zero-RPM idle
/// curve. What does NOT work there: the 0x214AC policy-block reset bitmask
/// (`ResetFanCurve` — accepted, leaves the pin untouched), the public
/// `RestoreCoolerSettings` and `RestoreCoolerPolicyTable` (both
/// NOT_SUPPORTED).
///
/// Chain: control-block rewrite (bit0=0) on every present cooler, then the
/// 0x214AC policy-block reset of curve-slot state (propagated on failure —
/// never silently dropped). Callers keep the public RestoreCoolerSettings
/// fallback for legacy drivers (R391 rejects the NDA family outright —
/// GT730).
#[derive(Clone, Copy, Debug)]
pub struct ResetNvapiFanControl;

impl GpuOperation for ResetNvapiFanControl {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::ResetNvapiFanControl
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        // Present coolers from the private family (both live cards report
        // exactly one); fall back to Cooler1 when the family is silent.
        // Only Cooler1/Cooler2 exist in the enum today.
        let cooler_ids: Vec<::nvapi::FanCoolerId> = match gpu.inner().cooler_info_private() {
            Ok(infos) if !infos.is_empty() => infos
                .iter()
                .enumerate()
                .filter_map(|(i, _)| match i {
                    0 => Some(::nvapi::FanCoolerId::Cooler1),
                    1 => Some(::nvapi::FanCoolerId::Cooler2),
                    _ => None,
                })
                .collect(),
            _ => vec![::nvapi::FanCoolerId::Cooler1],
        };
        // level None → to_raw writes level 0 with the override bit CLEARED.
        // Policy = Default (32): nvapioc corroborates that a control-block
        // write with policy 32 RESTORES THE DRIVER FAN CURVE — the correct
        // "back to auto" semantics for cards where the public
        // RestoreCoolerSettings is capability-gated (GP104/582.66: both the
        // read and write of that family return -104, so restore-first falls
        // through here every time). The previous TemperatureContinuous (8)
        // policy byte was the 0-RPM-stall bug: the driver honors it and the
        // SW curve's ClientFanPolicies table is unpopulated (0/2/6 RPM).
        gpu.inner()
            .set_cooler(cooler_ids.into_iter().map(|id| {
                (
                    id,
                    ::nvapi::CoolerSettings {
                        policy: ::nvapi::CoolerPolicy::Default,
                        level: None,
                    },
                )
            }))
            .map_err(Error::from)?;
        // Also clear curve-slot state in the 0x214AC block. This is a real
        // write (accepted rc=0 everywhere observed); a failure must not be
        // swallowed while the receipt still claims applied:true (G17).
        gpu.inner().reset_fan_curve(0).map_err(Error::from)?;
        Ok(())
    }
}

/// Toggle fan stop / zero-RPM for a curve slot (FanArbiterSet NDA 0x44CD3014,
/// struct magic 0x10144, enable bit0 at +0x28). RE'd from ref tool
/// setFanCurve's tail call.
#[derive(Clone, Copy, Debug)]
pub struct SetFanStop {
    pub curve_index: u8,
    pub enable: bool,
}

impl GpuOperation for SetFanStop {
    type Output = AppliedValue<bool>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetFanStop
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .inner()
            .set_fan_stop(self.curve_index as u32, self.enable)
            .map_err(Error::from)?;
        Ok(AppliedValue {
            requested: self.enable,
            applied: self.enable,
        })
    }
}

/// Query per-cooler info via the private FanCoolerGetInfo (NDA 0x65CE5BFC).
/// Returns one entry per cooler with its index. RE'd from ref tool's setFanSim —
/// the private path, richer than public GetCoolerSettings.
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiCoolerInfo;

/// Public cooler maps are keyed by the 1-based enumeration ordinal
/// (`Cooler1 = 1`, `Cooler2 = 2`) of the private `FanCoolerGetInfo` entries,
/// NOT by the raw presence-mask bit index: a sparse mask (e.g. bits 0 and 2)
/// still describes two coolers, whose public ids are Cooler1 and Cooler2.
fn fan_cooler_id_for_ordinal(ordinal: usize) -> Option<::nvapi::FanCoolerId> {
    let one_based = i32::try_from(ordinal).ok()?.checked_add(1)?;
    ::nvapi::FanCoolerId::try_from(one_based).ok()
}

fn nvapi_cooler_info_entries(
    infos: Vec<::nvapi::PrivateCoolerInfo>,
    policies: &std::collections::BTreeMap<::nvapi::FanCoolerId, CoolerPolicy>,
    default_policies: &std::collections::BTreeMap<::nvapi::FanCoolerId, CoolerPolicy>,
    statuses: &std::collections::BTreeMap<::nvapi::FanCoolerId, ::nvapi::CoolerStatus>,
) -> Vec<NvapiCoolerInfoEntry> {
    infos
        .into_iter()
        .enumerate()
        .map(|(ordinal, c)| {
            let public_id = fan_cooler_id_for_ordinal(ordinal);
            NvapiCoolerInfoEntry {
                index: c.index,
                cooler_type: c.cooler_type,
                min: c.min,
                max: c.max,
                current: c.current,
                current_level_percent: c.current_level_percent,
                current_pwm_percent: c.current_pwm_percent,
                public_level_percent: public_id
                    .and_then(|id| statuses.get(&id))
                    .map(|s| s.current_level.0),
                control_policy: public_id
                    .and_then(|id| policies.get(&id))
                    .map(|p| p.value().repr() as u32),
                default_policy: public_id
                    .and_then(|id| default_policies.get(&id))
                    .map(|p| p.value().repr() as u32),
            }
        })
        .collect()
}

impl GpuOperation for QueryNvapiCoolerInfo {
    type Output = Vec<NvapiCoolerInfoEntry>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiCoolerInfo
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let infos = target
            .nvapi()?
            .inner()
            .cooler_info_private()
            .map_err(Error::from)?;
        // Current/default policy from the public GetCoolerSettings control
        // readback (currentPolicy answers "which mode am I in" — the private
        // GetControl family does not carry it). Absent on cards where the
        // public family is capability-gated.
        let policies: std::collections::BTreeMap<::nvapi::FanCoolerId, CoolerPolicy> = target
            .nvapi()?
            .inner()
            .cooler_control()
            .unwrap_or_default()
            .into_iter()
            .map(|(id, settings)| (id, settings.policy))
            .collect();
        let default_policies: std::collections::BTreeMap<::nvapi::FanCoolerId, CoolerPolicy> =
            target
                .nvapi()?
                .inner()
                .cooler_settings()
                .unwrap_or_default()
                .into_iter()
                .map(|(id, cooler)| (id, cooler.info.default_policy))
                .collect();
        // Public status gives the tach/public fan-speed level integer percent
        // (e.g. 41 on Turing) alongside the private dword20 level (40.54% →
        // 40) and dword24 PWM duty (31.11% → 31). Best-effort: capability-
        // gated cards yield None.
        let statuses: std::collections::BTreeMap<::nvapi::FanCoolerId, ::nvapi::CoolerStatus> =
            target.nvapi()?.inner().cooler_status().unwrap_or_default();
        Ok(nvapi_cooler_info_entries(
            infos,
            &policies,
            &default_policies,
            &statuses,
        ))
    }
}

/// Query fan-policy capabilities via the private ClientFanPoliciesGetInfo
/// (NDA 0x52B76D12). Modern drivers answer the V2 block (raw); older drivers
/// (including R391-era and legacy Windows/Turing fallback) answer the legacy
/// V1 block (decoded: policy list + active marker
/// + two capability flag bits per policy — no curve points in either).
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiFanPolicyInfo;

impl GpuOperation for QueryNvapiFanPolicyInfo {
    type Output = Option<NvapiFanPolicyInfo>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiFanPolicyInfo
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let info = target.nvapi()?.fan_policy_info()?;
        Ok(info.map(|i| NvapiFanPolicyInfo {
            layout: if i.stamp == 0x1003C { "v1" } else { "v2" },
            raw: i.raw,
            entries: i
                .entries
                .into_iter()
                .map(|e| NvapiFanPolicyEntry {
                    dword0: e.dword0,
                    active: e.active,
                    flags: e.flags,
                })
                .collect(),
            supported: i.supported,
            reason: i.reason,
        }))
    }
}

/// Set fan speed by RPM via the private FanCoolerSetControl (NDA 0xEB44E8AA).
/// RE'd from ref tool's setFanSim: GET control snapshot → patch the target
/// cooler's enable+level per its type → SET back. `rpm=None` disables
/// simulation (returns to auto/driver control).
#[derive(Clone, Copy, Debug)]
pub struct SetFanRpm {
    /// `None` targets every cooler present in the info mask.
    pub cooler_index: Option<u32>,
    pub rpm: Option<u32>,
}

impl GpuOperation for SetFanRpm {
    type Output = Vec<NvapiFanRpmResult>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetFanRpm
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let rs = target
            .nvapi()?
            .inner()
            .set_fan_rpm(self.cooler_index, self.rpm)
            .map_err(Error::from)?;
        Ok(rs
            .into_iter()
            .map(|r| NvapiFanRpmResult {
                cooler_index: r.cooler_index,
                cooler_type: r.cooler_type,
                min_rpm: r.min_rpm,
                max_rpm: r.max_rpm,
                applied_rpm: r.applied_rpm,
            })
            .collect())
    }
}

/// Set fan duty by percent through the private fan-simulation surface
/// (percent → 0..65536 level, `None` = back to auto). Fallback pin for
/// drivers where the ClientFanCoolers control-block SET is rejected but the
/// simulation surface lives (472.12 live).
#[derive(Clone, Copy, Debug)]
pub struct SetFanPercent {
    /// `None` targets every cooler present in the info mask.
    pub cooler_index: Option<u32>,
    pub percent: Option<u32>,
}

impl GpuOperation for SetFanPercent {
    type Output = Vec<NvapiFanPercentResult>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetFanPercent
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let rs = target
            .nvapi()?
            .inner()
            .set_fan_percent(self.cooler_index, self.percent)
            .map_err(Error::from)?;
        Ok(rs
            .into_iter()
            .map(|r| NvapiFanPercentResult {
                cooler_index: r.cooler_index,
                cooler_type: r.cooler_type,
                applied_percent: r.applied_percent,
            })
            .collect())
    }
}

/// Admin-free pstate lock via `NvAPI_GPU_SetPerfLevel` (0x75dd3e6a, escape
/// 0x7000040). 2026-08-26 correction — NOT the NVCP power-mode dropdown:
/// `level` is an INDEX into the GPU's actual available P-State list (see
/// `QueryNvapiPstateNative`/get-pstate-native), not a fixed enum — on the
/// 4060 Laptop the measured mapping is 0=P8, 1=P5, 2=P4, 3=P3, 4=P0, but
/// other GPUs expose a different P-State set. Re-locking re-targets (last
/// call wins). No release argument exists (RM accepts only valid indices)
/// and the lock survives every other known release API — only a driver
/// reload/reboot clears it.
#[derive(Clone, Copy, Debug)]
pub struct SetNvapiPerfLevelLock {
    pub level: u32, // index into the GPU's real P-State list (driver-validated)
}

impl GpuOperation for SetNvapiPerfLevelLock {
    type Output = AppliedValue<u32>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiPerfLevelLock
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .inner()
            .set_pstate_lock(self.level)
            .map_err(Error::from)?;
        Ok(AppliedValue {
            requested: self.level,
            applied: self.level,
        })
    }
}

impl GpuOperation for QueryTemperatureThresholds {
    type Output = Vec<TemperatureThreshold>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryTemperatureThresholds
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvml::get_nvml_temperature_thresholds(target.nvml()?, target.id.0)
            .ok_or_else(|| {
                Error::Custom(format!(
                    "failed to query NVML temperature thresholds for GPU {}",
                    target.id.0
                ))
            })
            .map(|items| {
                items
                    .into_iter()
                    .map(|(name, celsius)| TemperatureThreshold { name, celsius })
                    .collect()
            })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QueryThrottleReasons;

impl GpuOperation for QueryThrottleReasons {
    type Output = ThrottleStatus;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryThrottleReasons
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let report = low_nvml::get_nvml_throttle_reasons(target.nvml()?, target.id.0)?;
        Ok(ThrottleStatus {
            reasons: report
                .reasons
                .into_iter()
                .map(|(name, active)| ThrottleReason {
                    name: name.to_string(),
                    active,
                })
                .collect(),
            active_mask: report.active_mask,
            source: report.source,
            unknown_active_bits: report.unknown_active_bits,
            fallback_reason: report.fallback_reason,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QueryViolationStatus;

fn violation_status_report(
    items: Vec<(&'static str, low_nvml::ViolationStatus)>,
) -> Option<ViolationStatusReport> {
    let reference_time_us = items.iter().find_map(|(_, status)| {
        (status.reference_time_us != 0).then_some(status.reference_time_us)
    });
    let has_error = items.iter().any(|(_, status)| status.error.is_some());
    if reference_time_us.is_none() && !has_error {
        return None;
    }

    Some(ViolationStatusReport {
        entries: items
            .into_iter()
            .map(|(name, status)| ViolationEntry {
                name: name.to_string(),
                violation_time_ns: status.violation_time_ns,
                error: status.error,
            })
            .collect(),
        reference_time_us: reference_time_us.unwrap_or(0),
    })
}

impl GpuOperation for QueryViolationStatus {
    type Output = Option<ViolationStatusReport>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryViolationStatus
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let nvml = target.nvml()?;
        let items = low_nvml::get_nvml_violation_status(nvml, target.id.0)?;
        Ok(items.and_then(violation_status_report))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SetTemperatureLimit {
    pub celsius: i32,
}

impl GpuOperation for SetTemperatureLimit {
    type Output = AppliedValue<i32>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetTemperatureLimit
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvml::set_nvml_temperature_limit(target.nvml()?, target.id.0, self.celsius)?;
        Ok(AppliedValue {
            requested: self.celsius,
            applied: self.celsius,
        })
    }
}

/// Set the NVML acoustic target temperature (`ACOUSTIC_CURR` threshold) — the
/// Linux-native target-temp channel (same one nvidia_oc / MSI Afterburner
/// "target temperature" use). Windows rejects the NVML threshold setter
/// outright; use the NVAPI wall ([`SetNvapiTargetTemp`]) there.
#[derive(Clone, Copy, Debug)]
pub struct SetNvmlAcousticTemp {
    pub celsius: i32,
}

impl GpuOperation for SetNvmlAcousticTemp {
    type Output = AppliedValue<i32>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvmlAcousticTemp
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvml::set_nvml_acoustic_temperature(target.nvml()?, target.id.0, self.celsius)?;
        Ok(AppliedValue {
            requested: self.celsius,
            applied: self.celsius,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QueryPstates;

impl GpuOperation for QueryPstates {
    type Output = Vec<PstateClockRange>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryPstates
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let items = low_nvml::get_nvml_pstate_info(target.nvml()?, target.id.0)?;
        Ok(items
            .into_iter()
            .map(|range| PstateClockRange {
                pstate: range.pstate,
                min_core_mhz: range.min_core_mhz,
                max_core_mhz: range.max_core_mhz,
                min_memory_mhz: range.min_memory_mhz,
                max_memory_mhz: range.max_memory_mhz,
                core_clock_supported: range.core_clock_supported,
                memory_clock_supported: range.memory_clock_supported,
                core_clock_error: range.core_clock_error,
                memory_clock_error: range.memory_clock_error,
            })
            .collect())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QuerySupportedApplicationsClocks;

impl GpuOperation for QuerySupportedApplicationsClocks {
    type Output = Vec<SupportedApplicationClocks>;

    fn kind(&self) -> OperationKind {
        OperationKind::QuerySupportedApplicationsClocks
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let items = low_nvml::get_nvml_supported_applications_clocks(target.nvml()?, target.id.0)?;
        Ok(items
            .into_iter()
            .map(|(memory_mhz, graphics_mhz)| SupportedApplicationClocks {
                memory_mhz,
                graphics_mhz,
            })
            .collect())
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QueryClockOffset {
    pub domain: ClockDomain,
    pub pstate: PerformanceState,
}

impl GpuOperation for QueryClockOffset {
    type Output = ClockOffset;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryClockOffset
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let nvml = target.nvml()?;
        let clock = nvapi_clock_domain_to_nvml(self.domain).ok_or_else(|| {
            Error::Custom(format!(
                "NVML clock offset does not support domain {:?}",
                self.domain
            ))
        })?;
        let mhz = low_nvml::get_nvml_clock_offset(nvml, target.id.0, clock, self.pstate)
            .ok_or_else(|| {
                Error::Custom(format!(
                    "failed to query NVML clock offset for GPU {}",
                    target.id.0
                ))
            })?;
        Ok(ClockOffset { mhz })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SetClockOffset {
    pub domain: ClockDomain,
    pub pstate: PerformanceState,
    pub mhz: i32,
}

impl GpuOperation for SetClockOffset {
    type Output = AppliedValue<i32>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetClockOffset
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let nvml = target.nvml()?;
        let clock = nvapi_clock_domain_to_nvml(self.domain).ok_or_else(|| {
            Error::Custom(format!(
                "NVML clock offset does not support domain {:?}",
                self.domain
            ))
        })?;
        low_nvml::set_nvml_clock_offset(nvml, target.id.0, clock, self.pstate, self.mhz)?;
        Ok(AppliedValue {
            requested: self.mhz,
            applied: self.mhz,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SetApplicationsClocks {
    pub memory_mhz: u32,
    pub graphics_mhz: u32,
}

impl GpuOperation for SetApplicationsClocks {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetApplicationsClocks
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvml::set_nvml_applications_clocks(
            target.nvml()?,
            target.id.0,
            self.memory_mhz,
            self.graphics_mhz,
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ResetLegacyApplicationFreqLock;

impl GpuOperation for ResetLegacyApplicationFreqLock {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::ResetLegacyApplicationFreqLock
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvml::reset_nvml_applications_clocks(target.nvml()?, target.id.0)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SetLockedClocks {
    pub domain: ClockDomain,
    pub min_mhz: u32,
    pub max_mhz: u32,
}

impl GpuOperation for SetLockedClocks {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetLockedClocks
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        match self.domain {
            ClockDomain::Graphics => low_nvml::set_nvml_core_locked_clocks(
                target.nvml()?,
                target.id.0,
                self.min_mhz,
                self.max_mhz,
            ),
            ClockDomain::Memory => low_nvml::set_nvml_mem_locked_clocks(
                target.nvml()?,
                target.id.0,
                self.min_mhz,
                self.max_mhz,
            ),
            _ => Err(Error::from(
                "NVML locked clock domain must be Graphics or Memory",
            )),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ResetFreqLock {
    pub domain: ClockDomain,
}

impl GpuOperation for ResetFreqLock {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::ResetFreqLock
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        match self.domain {
            ClockDomain::Graphics => {
                low_nvml::reset_nvml_core_locked_clocks(target.nvml()?, target.id.0)
            }
            ClockDomain::Memory => {
                low_nvml::reset_nvml_mem_locked_clocks(target.nvml()?, target.id.0)
            }
            _ => Err(Error::from(
                "NVML locked clock domain must be Graphics or Memory",
            )),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QueryFanInfo;

impl GpuOperation for QueryFanInfo {
    type Output = FanInfo;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryFanInfo
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let nvml = target.nvml()?;
        let count = low_nvml::get_nvml_num_fans(nvml, target.id.0)?;
        if count == 0 {
            // Fanless/passive GPU: a successful count=0 query has no fan
            // speed range or current duty to probe.
            return Ok(FanInfo {
                count,
                min_speed: None,
                max_speed: None,
                current_speed: None,
            });
        }
        let (min_speed, max_speed) = match low_nvml::get_nvml_min_max_fan_speed(nvml, target.id.0) {
            Some((min, max)) => (Some(min), Some(max)),
            None => (None, None),
        };
        // Best-effort: legacy NVML only answers the v1 symbol (min/max are
        // v2-only there), so current is often the single live value.
        let current_speed = low_nvml::get_nvml_fan_speed_current(nvml, target.id.0);
        Ok(FanInfo {
            count,
            min_speed,
            max_speed,
            current_speed,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SetFanSpeed {
    pub fan_index: u32,
    pub policy: FanControlPolicy,
    pub level: u32,
}

impl GpuOperation for SetFanSpeed {
    type Output = AppliedValue<u32>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetFanSpeed
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvml::set_fan_speed(
            target.nvml()?,
            target.id.0,
            self.fan_index,
            self.policy,
            self.level,
        )?;
        Ok(AppliedValue {
            requested: self.level,
            applied: self.level,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ResetFanSpeed {
    pub fan_index: u32,
}

impl GpuOperation for ResetFanSpeed {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::ResetFanSpeed
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvml::set_default_fan_speed(target.nvml()?, target.id.0, self.fan_index)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QueryPstateBaseVoltage {
    pub pstate: PState,
}

impl GpuOperation for QueryPstateBaseVoltage {
    type Output = PstateBaseVoltage;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryPstateBaseVoltage
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvapi::query_pstate_base_voltage(target.nvapi()?, self.pstate)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SetNvapiOvervolt {
    pub delta_uv: MicrovoltsDelta,
}

impl GpuOperation for SetNvapiOvervolt {
    type Output = OvervoltApplied;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiOvervolt
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let ov_reported = low_nvapi::set_nvapi_overvolt(target.nvapi()?, self.delta_uv)?;
        Ok(OvervoltApplied {
            applied: AppliedValue {
                requested: self.delta_uv,
                applied: self.delta_uv,
            },
            driver_ov_entries: ov_reported,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SetPstateBaseVoltage {
    pub pstate: PState,
    pub delta_uv: MicrovoltsDelta,
}

impl GpuOperation for SetPstateBaseVoltage {
    type Output = AppliedValue<MicrovoltsDelta>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetPstateBaseVoltage
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvapi::set_pstate_base_voltage(target.nvapi()?, self.delta_uv, self.pstate)?;
        Ok(AppliedValue {
            requested: self.delta_uv,
            applied: self.delta_uv,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ResetLegacyGpcRailOvervoltLimit;

impl GpuOperation for ResetLegacyGpcRailOvervoltLimit {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::ResetLegacyGpcRailOvervoltLimit
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvapi::reset_all_pstate_base_voltages(target.nvapi()?)
    }
}

pub struct SetPstateClockOffset {
    pub pstate: PState,
    pub domain: ClockDomain,
    pub delta: KilohertzDelta,
}

impl GpuOperation for SetPstateClockOffset {
    type Output = AppliedValue<KilohertzDelta>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetPstateClockOffset
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvapi::set_pstate_clock_offset_preserve(
            target.nvapi()?,
            self.pstate,
            self.domain,
            self.delta,
        )?;
        Ok(AppliedValue {
            requested: self.delta,
            applied: self.delta,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SetCoolerLevels {
    pub policy: CoolerPolicy,
    pub level: u32,
    pub cooler_target: low_nvapi::CoolerTarget,
}

impl GpuOperation for SetCoolerLevels {
    type Output = AppliedValue<u32>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetCoolerLevels
    }

    fn run(&self, gpu: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvapi::set_cooler_levels(&[gpu.nvapi()?], self.policy, self.level, self.cooler_target)?;
        Ok(AppliedValue {
            requested: self.level,
            applied: self.level,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QueryVfpPointVoltage {
    pub point: usize,
}

impl GpuOperation for QueryVfpPointVoltage {
    type Output = ::nvapi::hi::Microvolts;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryVfpPointVoltage
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvapi::get_voltage_by_point(target.nvapi()?, self.point)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SetVfpFrequencyLock {
    pub domain: ClockDomain,
    pub upper: Kilohertz,
    pub lower: Option<Kilohertz>,
}

impl GpuOperation for SetVfpFrequencyLock {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetVfpFrequencyLock
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvapi::set_vfp_frequency_lock(target.nvapi()?, self.domain, self.upper, self.lower)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ResetVfpFrequencyLock {
    pub domain: ClockDomain,
}

impl GpuOperation for ResetVfpFrequencyLock {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::ResetVfpFrequencyLock
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvapi::reset_vfp_frequency_lock(target.nvapi()?, self.domain)
    }
}

/// Write PerfClientLimits lock entries verbatim (caller owns the payload
/// shape). Entries carry their raw mode, so a `PstateSelect` pair (ids 4/5)
/// can be written with DIFFERENT pstate numbers — the pstate analog of the
/// id0/id1 frequency range form.
#[derive(Clone, Debug)]
pub struct SetVfpLockEntries {
    pub entries: Vec<ClockLockEntry>,
}

impl GpuOperation for SetVfpLockEntries {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetVfpLockEntries
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .set_vfp_lock_entries(&self.entries)
            .map_err(Error::from)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SetGpcVoltLock {
    pub voltage_target: NvapiLockedVoltageTarget,
    pub feedback: bool,
}

impl GpuOperation for SetGpcVoltLock {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetGpcVoltLock
    }

    fn run(&self, gpu: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let request = match self.voltage_target {
            NvapiLockedVoltageTarget::Point(point) => {
                low_nvapi::VfpLockRequest::VoltagePoint(point)
            }
            NvapiLockedVoltageTarget::Voltage(voltage) => {
                low_nvapi::VfpLockRequest::Voltage(voltage)
            }
        };
        low_nvapi::lock_vfp(&[gpu.nvapi()?], request, self.feedback)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ResetPublicVftableOffset {
    pub domain: VfpResetDomain,
}

impl GpuOperation for ResetPublicVftableOffset {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::ResetPublicVftableOffset
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvapi::reset_vfp_deltas(target.nvapi()?, self.domain)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ResetPublicVftableGpcLock;

impl GpuOperation for ResetPublicVftableGpcLock {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::ResetPublicVftableGpcLock
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target.nvapi()?.reset_vfp_lock().map_err(Error::from)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SetPublicVftablePointOffset {
    pub point: usize,
    pub delta: KilohertzDelta,
}

impl GpuOperation for SetPublicVftablePointOffset {
    type Output = AppliedValue<KilohertzDelta>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetPublicVftablePointOffset
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvapi::adjust_single_vfp_point(&[target.nvapi()?], self.point, self.delta.0)?;
        Ok(AppliedValue {
            requested: self.delta,
            applied: self.delta,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SetPublicVftableRangeOffset {
    pub start: usize,
    pub end: usize,
    pub delta: KilohertzDelta,
}

impl GpuOperation for SetPublicVftableRangeOffset {
    type Output = AppliedValue<KilohertzDelta>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetPublicVftableRangeOffset
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvapi::set_pointwise_vfp_delta(&[target.nvapi()?], self.start, self.end, self.delta.0)?;
        Ok(AppliedValue {
            requested: self.delta,
            applied: self.delta,
        })
    }
}

/// Which driver-side ("OEM"/NVIDIA) OC Scanner action to perform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OemOcScannerAction {
    Start,
    Stop,
    Revert,
    /// Query last-run status (does not write per-point results; returns Ok
    /// if idle/has-result, or a status error if busy/not-supported).
    Status,
}

/// Control NVIDIA's driver-side OC Scanner (drivers >= 455.00). The scan
/// runs inside the driver and applies the resulting V/F offsets itself;
/// Start is fire-and-forget, Revert restores the pre-scan curve.
#[derive(Clone, Copy, Debug)]
pub struct OemOcScanner {
    pub action: OemOcScannerAction,
}

impl GpuOperation for OemOcScanner {
    type Output = ();

    fn kind(&self) -> OperationKind {
        match self.action {
            OemOcScannerAction::Status => OperationKind::QueryOemOcScannerStatus,
            OemOcScannerAction::Start | OemOcScannerAction::Stop | OemOcScannerAction::Revert => {
                OperationKind::OemOcScanner
            }
        }
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        let res = match self.action {
            OemOcScannerAction::Start => gpu.oem_oc_scanner_start(),
            OemOcScannerAction::Stop => gpu.oem_oc_scanner_stop(),
            OemOcScannerAction::Revert => gpu.oem_oc_scanner_revert(),
            OemOcScannerAction::Status => gpu.oem_oc_scanner_status(),
        };
        res.map_err(Error::from)
    }
}

/// Force a P-State via the private SetForcePstate (NDA 0x025BFB10).
/// `set_type`: 2 = force until released (nvapioc convention), 0 = release.
#[derive(Clone, Copy, Debug)]
pub struct SetForcePstate {
    pub pstate: u32,
    pub set_type: u32,
}

impl GpuOperation for SetForcePstate {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetForcePstate
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .set_force_pstate(self.pstate, self.set_type)
            .map_err(Error::from)
    }
}

/// Restart the display driver (NDA 0xB4B26B65) — legacy "apply OC" trigger.
#[derive(Clone, Copy, Debug)]
pub struct RestartDisplayDriver;

impl GpuOperation for RestartDisplayDriver {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::RestartDisplayDriver
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .restart_display_driver()
            .map_err(Error::from)
    }
}

/// Release a force-locked pstate via EnableDynamicPstates(enable=0).
/// SetForcePstate (0x025BFB10) has no unlock path — all set_type values
/// force-lock. This is the escape hatch when a pstate gets stuck locked.
#[derive(Clone, Copy, Debug)]
pub struct ResetForcePstate;

impl GpuOperation for ResetForcePstate {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::ResetForcePstate
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        // Release a force-locked pstate. IDA-verified: SetForcePstate has no
        // dedicated unlock path, but pstate=16 is the "all pstates" sentinel
        // that sets bitmask=0 — the same value GetForcePstate returns (16)
        // when no force is active. So SetForcePstate(pstate=16, set_type=0)
        // is the most likely release: it sends bitmask=0 + mode=0 via the
        // same RM escape 0x7000056. EnableDynamicPstates(enable=0) was also
        // tested live and does NOT release (different escape 0x70000BB).
        target.nvapi()?.set_force_pstate(16, 0).map_err(Error::from)
    }
}

/// Battery Boost 2.0 enable/disable (0xD27D0629).
/// Mobile-only feature.
#[derive(Clone, Copy, Debug)]
pub struct SetBb2Active {
    pub enable: bool,
}

impl GpuOperation for SetBb2Active {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetBb2Active
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .set_bb2_active(self.enable)
            .map_err(Error::from)
    }
}

/// Whisper Mode 2.0 enable/disable (NDA 0xD27D0629).
/// Mobile-only feature.
#[derive(Clone, Copy, Debug)]
pub struct SetWm2Active {
    pub enable: bool,
}

impl GpuOperation for SetWm2Active {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetWm2Active
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .set_wm2_active(self.enable)
            .map_err(Error::from)
    }
}

/// Whisper Mode 2.0 acoustic mode (NDA 0xD27D0629).
/// 0=Quieter, 1=Quiet, 2=Balanced.
#[derive(Clone, Copy, Debug)]
pub struct SetWm2Mode {
    pub mode: Wm2AcousticMode,
}

impl GpuOperation for SetWm2Mode {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetWm2Mode
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target.nvapi()?.set_wm2_mode(self.mode).map_err(Error::from)
    }
}

#[derive(Clone, Debug)]
pub struct SetDomainVfpDeltas {
    pub domain: ClockDomain,
    pub deltas: Vec<(usize, KilohertzDelta)>,
}

impl GpuOperation for SetDomainVfpDeltas {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetDomainVfpDeltas
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvapi::set_nvapi_domain_vfp_deltas(target.nvapi()?, self.domain, &self.deltas)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QueryDomainVfpPoints {
    pub domain: ClockDomain,
    pub infer_missing_default: bool,
    pub indexed: bool,
}

impl GpuOperation for QueryDomainVfpPoints {
    type Output = Vec<(usize, VfPoint)>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryDomainVfpPoints
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let mut points = low_nvapi::query_domain_vf_points_indexed(
            target.nvapi()?,
            self.domain,
            self.infer_missing_default,
        )?;
        if !self.indexed {
            points = points
                .into_iter()
                .enumerate()
                .map(|(i, (_, point))| (i, point))
                .collect();
        }
        Ok(points)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QueryDomainVfpIndices {
    pub domain: ClockDomain,
}

impl GpuOperation for QueryDomainVfpIndices {
    type Output = Vec<usize>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryDomainVfpIndices
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvapi::query_domain_vfp_indices(target.nvapi()?, self.domain)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QueryLegacyCoreOvervoltRanges;

impl GpuOperation for QueryLegacyCoreOvervoltRanges {
    type Output = Vec<(PState, MicrovoltsDelta, MicrovoltsDelta, MicrovoltsDelta)>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryLegacyCoreOvervoltRanges
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvapi::legacy_core_overvolt_ranges(target.nvapi()?)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QueryLegacyP0CoreMaxVoltageDelta;

impl GpuOperation for QueryLegacyP0CoreMaxVoltageDelta {
    type Output = Option<MicrovoltsDelta>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryLegacyP0CoreMaxVoltageDelta
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvapi::legacy_p0_core_max_voltage_delta(target.nvapi()?)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QueryVoltageBoost;

impl GpuOperation for QueryVoltageBoost {
    type Output = VoltageBoostState;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryVoltageBoost
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        Ok(VoltageBoostState {
            voltage_boost: target.nvapi()?.settings()?.voltage_boost,
        })
    }
}

#[derive(Clone, Copy, Debug)]
/// Legacy volt boost percent (0xB9306D9B, 40B/0x10028). Semantics pinned
/// 2026-11-14 on RTX 5060 Ti / 621.01 (previously unknown): the percent
/// maps the rail TARGET wall along
/// `ceiling = StandardMax + (BoostMax − StandardMax) · percent/100`;
/// 100 % pinned the target wall at the VBIOS wall (1020 mV). This is the
/// CONSUMED voltage lane on Blackwell/621 — melonVolt payload-offset
/// writes (set-volt-rail-limit) are accepted-but-dropped there.
pub struct SetVoltageBoost {
    pub boost: Percentage,
}

impl GpuOperation for SetVoltageBoost {
    type Output = AppliedValue<Percentage>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetVoltageBoost
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target.nvapi()?.set_voltage_boost(self.boost)?;
        Ok(AppliedValue {
            requested: self.boost,
            applied: self.boost,
        })
    }
}

/// Read the full PerfVFE surface (the mVolt+ "BIOS override" lane): variable
/// directory + control, equation directory + control. Each side degrades to
/// None where the family is absent (pre-Turing / old drivers).
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiVfeTables;

impl GpuOperation for QueryNvapiVfeTables {
    type Output = VfeTablesState;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiVfeTables
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        // Query all four tables independently via the partial-result snapshot,
        // preserving per-table stamps/errors instead of aborting with `?`.
        let snap = target.nvapi()?.vfe_tables();
        Ok(VfeTablesState {
            var_info: snap.var_info,
            var_control: snap.var_control,
            equ_info: snap.equ_info,
            equ_control: snap.equ_control,
            var_info_error: snap.var_info_error,
            var_control_error: snap.var_control_error,
            equ_info_error: snap.equ_info_error,
            equ_control_error: snap.equ_control_error,
        })
    }
}

/// One typed PerfVfeVar write — snapshot → patch → SET → converge → rollback
/// (mVolt+ protocol). `index` picks the variable record, `dword` the 4-byte
/// word within it (1..=21; word 0 is the record type tag and is NOT writable
/// as payload). This is an EXPERIMENTAL, crash-documented lane (blind VFE
/// perturbation has caused kernel deadlocks) and requires the caller's
/// explicit `experimental` opt-in; the library additionally enforces the
/// boost-0% and identity preconditions and fails closed where they cannot be
/// established (e.g. GB10). Non-writable fields are reported honestly via the
/// converge-readback failure.
#[derive(Clone, Copy, Debug)]
pub struct SetNvapiVfeVarEntry {
    pub index: usize,
    pub dword: usize,
    pub value: u32,
    /// Explicit opt-in for the experimental VFE write lane.
    pub experimental: bool,
}

impl GpuOperation for SetNvapiVfeVarEntry {
    type Output = VfeVarWrite;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiVfeVarEntry
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        if !self.experimental {
            return Err(Error::Custom(
                "set-vfe-var is an experimental, crash-documented VFE write lane; \
                 pass --experimental to opt in"
                    .into(),
            ));
        }
        if self.dword == 0 || self.dword > 21 {
            return Err(Error::Custom(format!(
                "VFE variable dword {} out of range: payload occupies dwords 1..=21 \
                 (dword 0 is the record type tag and is not writable)",
                self.dword
            )));
        }
        let old = target
            .nvapi()?
            .set_vfe_var_entry(self.index, self.dword, self.value)?;
        Ok(VfeVarWrite {
            index: self.index,
            dword: self.dword,
            old_value: old,
            new_value: self.value,
        })
    }
}

#[derive(Clone, Debug)]
pub struct SetNvapiPowerLimits {
    pub limits: Vec<Percentage>,
}

impl GpuOperation for SetNvapiPowerLimits {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiPowerLimits
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .set_power_limits(self.limits.iter().copied())
            .map_err(Error::from)
    }
}

/// Set the PPAB / Dynamic-Boost controller enable state (notebook dGPU↔CPU
/// power coordination). NDA-private nvapi ID 0x1504FC3D; raw boolean setter.
#[derive(Clone, Debug)]
pub struct SetNvapiDynamicBoost {
    pub active: bool,
}

impl GpuOperation for SetNvapiDynamicBoost {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiDynamicBoost
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .set_dynamic_boost(self.active)
            .map_err(Error::from)
    }
}

/// Pre-Ampere poison-write gate for the 0xAFFC2279 power-channel SET paths
/// ([`SetNvapiTgpWatt`] / [`SetNvapiPowerChannelValue`]): on pre-Ampere
/// (pre-RTX-30) stacks the SET faults the driver — nvlddmkm event 14/153
/// bursts, the value applies and the control table then reverts to defaults
/// (Turing TU106 r610 desktop + Pascal GP100 r582 TCC, probe captures +
/// event-log correlation 2026-10-07) — so every write there is an honest
/// applied-then-reverted failure. Ampere+ answers Ok cleanly. Generation
/// classification reuses the project-canonical [`super::gpu_type::GpuType`]
/// (`fetch_gpu_type` off the standard [`QueryGpuInfo`] output; see
/// `GpuType::is_pre_ampere`). Refuse by default; `force` (CLI `--force`) is
/// the debugging escape hatch. The NVML `nvidia-smi -pl` path never hits
/// this gate.
fn poison_write_gate(target: &GpuTarget<'_>, force: bool) -> Result<(), Error> {
    if force {
        return Ok(());
    }
    let gpu_type = match QueryGpuInfo.run(target) {
        Ok(info) => fetch_gpu_type(&info),
        Err(e) => {
            return Err(Error::Custom(format!(
                "refused: cannot determine GPU generation ({e}) — the 0xAFFC2279 \
                 power-channel SET faults pre-Ampere (pre-RTX-30) drivers; \
                 re-run with --force to attempt anyway (debugging)"
            )));
        }
    }
    .unwrap_or(super::gpu_type::GpuType::Unknown);
    if gpu_type.is_pre_ampere() {
        Err(Error::Custom(format!(
            "refused: {:?} is pre-Ampere (pre-RTX-30) — the 0xAFFC2279 power-channel \
             SET faults these drivers (nvlddmkm 14/153 error burst; the value applies, then \
             the control table reverts to defaults). Re-run with --force to attempt anyway \
             (debugging); the NVML path (nvidia-smi -pl) is unaffected",
            gpu_type
        )))
    } else {
        Ok(())
    }
}

/// Set the GPU TGP in watts (notebook watts-form TGP slider; the range that
/// appears under the PPAB/Dynamic-Boost enable). Writes the shared power-channel
/// control table through the compact core (NDA GET 0x8B3E7343 / SET 0xAFFC2279,
/// stamp 0x0001_0A4C): mask-scoped RMW (mask = 1<<index, so OCP rows are never
/// touched), clamp to the driver window, readback, rollback. `policy_index`
/// selects the entry (use [`QueryNvapiTgpWattRange`]); if None, resolve the
/// driver-reported target index from the TGP range (no hardcoded index 2).
/// Pre-Ampere GPUs are refused unless `force` is set (see [`poison_write_gate`]).
#[derive(Clone, Debug)]
pub struct SetNvapiTgpWatt {
    pub watts: u32,
    pub policy_index: Option<usize>,
    pub force: bool,
}

impl GpuOperation for SetNvapiTgpWatt {
    type Output = u32;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiTgpWatt
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        poison_write_gate(target, self.force)?;
        let gpu = target.nvapi()?;
        let idx = match self.policy_index {
            Some(idx) => idx,
            None => {
                let range = gpu
                    .tgp_watt_range()
                    .map_err(Error::from)?
                    .ok_or_else(|| {
                        Error::Custom(
                            "TGP/watt range is unavailable on this GPU/driver; pass --policy-index explicitly"
                                .into(),
                        )
                    })?;
                if !range.has_known_policy_index() {
                    return Err(Error::Custom(format!(
                        "TGP/watt policy row index is unknown on this GPU/driver \
                         (source={}, raw_row_offset={:?}); pass --policy-index explicitly",
                        tgp_policy_index_source_label(range.policy_index_source),
                        range.raw_row_offset
                    )));
                }
                range.policy_index
            }
        };
        gpu.set_tgp_watt(self.watts, idx).map_err(Error::from)
    }
}

/// Get the mVolt engine-2 CONTROL big-packet rows (NDA 0x8B3E7343 GET /
/// 0xAFFC2279 SET, desc-driven class1/class2 geometry —
/// docs/reverse-engineering/nvapi/mvolt-ocp-control-lane.md). This is the
/// pre-Ampere-safe write lane: the compact stamp (v1|2636) faults Turing-era
/// drivers while this form is live there (2026-11-16, 2070/621.24: identity-0
/// ch2 write 175000 → power wall 175 W, retention-verified). Class detection
/// follows mVolt's INFO probe semantics (class1 first, -9 → class2).
#[derive(Clone, Debug, Default)]
pub struct QueryPowerControl;

/// One CONTROL row. identity 0 = board-power request (**mW**), identity 23 =
/// NVVDD OCP request (**mA**); other identities are driver mirror rows the
/// SET refuses (-1).
#[derive(Clone, Debug)]
pub struct PowerControlEntry {
    pub channel: usize,
    pub identity: u32,
    pub request: u32,
    pub writable: bool,
    pub unit: Option<&'static str>,
}

/// CONTROL rows snapshot for the detected class.
#[derive(Clone, Debug)]
pub struct PowerControlSnapshot {
    /// mVolt class id (1 = Turing/pre-Blackwell descriptors, 2 = class-2
    /// INFO-probe descriptors observed on Blackwell and Hopper/580).
    pub class: u8,
    pub rows: Vec<PowerControlEntry>,
}

impl GpuOperation for QueryPowerControl {
    type Output = Option<PowerControlSnapshot>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryPowerControl
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        let Some(geom) = gpu.power_control_geometry() else {
            return Ok(None);
        };
        let rows = gpu.power_control_rows(geom).map_err(Error::from)?;
        Ok(Some(PowerControlSnapshot {
            class: geom.class,
            rows: rows
                .iter()
                .map(|r| PowerControlEntry {
                    channel: r.channel,
                    identity: r.identity,
                    request: r.request,
                    writable: r.writable,
                    unit: r.unit(),
                })
                .collect(),
        }))
    }
}

/// Write one CONTROL row request (full mVolt recipe: identity {0,23} guard →
/// SET → 12×100ms poll for 2 consecutive matching readbacks, auto-restore on
/// non-retention). identity-0 = board-power request in mW (2070-proven: 175000
/// → 175 W wall), identity-23 = NVVDD OCP request in mA. **DANGEROUS
/// protection-adjacent write** — the caller owns the value choice.
#[derive(Clone, Debug)]
pub struct SetPowerControlRow {
    pub channel: usize,
    /// Raw driver unit (mW on identity-0 rows, mA on identity-23 rows).
    pub raw: u32,
}

/// Write result (previous value is the restore anchor).
#[derive(Clone, Debug)]
pub struct PowerControlWriteOutput {
    pub class: u8,
    pub channel: usize,
    pub identity: u32,
    pub previous: u32,
}

impl GpuOperation for SetPowerControlRow {
    type Output = PowerControlWriteOutput;

    fn kind(&self) -> OperationKind {
        OperationKind::SetPowerControlRow
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        let Some(geom) = gpu.power_control_geometry() else {
            return Err(Error::from(
                "power-control: CONTROL big-packet lane not available on this GPU/driver",
            ));
        };
        let (previous, identity) = gpu
            .set_power_control_row_checked(geom, self.channel, self.raw)
            .map_err(Error::from)?;
        Ok(PowerControlWriteOutput {
            class: geom.class,
            channel: self.channel,
            identity,
            previous,
        })
    }
}

/// Reset the GPU TGP to its rated/default value (the TGP slider's "Reset").
#[derive(Clone, Debug, Default)]
pub struct ResetNvapiTgpWatt {
    pub policy_index: Option<usize>,
}

impl GpuOperation for ResetNvapiTgpWatt {
    type Output = Option<u32>;

    fn kind(&self) -> OperationKind {
        OperationKind::ResetNvapiTgpWatt
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        let idx = match self.policy_index {
            Some(idx) => idx,
            None => match gpu.tgp_watt_range().map_err(Error::from)? {
                Some(range) if range.has_known_policy_index() => range.policy_index,
                Some(_) | None => return Ok(None),
            },
        };
        gpu.reset_tgp_watt(idx).map_err(Error::from)
    }
}

/// Query the TGP-watts range (min/default/max mW + active policy index) from
/// the private ClientPowerPoliciesGetInfo variant (NDA 0x67F31384).
#[derive(Clone, Debug, Default)]
pub struct QueryNvapiTgpWattRange;

/// Stable label for the policy-index provenance reported by nvapi-rs.
fn tgp_policy_index_source_label(source: ::nvapi::TgpPolicyIndexSource) -> &'static str {
    use ::nvapi::TgpPolicyIndexSource;
    match source {
        TgpPolicyIndexSource::DriverActive => "driver_active",
        TgpPolicyIndexSource::ScannedPolicyRow => "scanned_policy_row",
        TgpPolicyIndexSource::UnindexedPatternScan => "unindexed_pattern_scan",
        TgpPolicyIndexSource::Unavailable => "unavailable",
    }
}

/// TGP-watts range result (all values in **watts**, derived from the NDA
/// milliwatt struct for ergonomic CLI output).
#[derive(Clone, Debug)]
pub struct TgpWattRangeInfo {
    /// Selected policy-table row index. When `policy_index_known` is false this
    /// is nvapi-rs's `TGP_POLICY_INDEX_UNKNOWN` sentinel (`usize::MAX`) — do
    /// not use it as a write target; pass an explicit `--policy-index`.
    pub policy_index: usize,
    /// Whether `policy_index` names an actual policy-table entry.
    pub policy_index_known: bool,
    /// Provenance of `policy_index`: `"driver_active"`, `"scanned_policy_row"`,
    /// `"unindexed_pattern_scan"`, or `"unavailable"`.
    pub policy_index_source: &'static str,
    /// Raw GetInfo buffer byte offset of the decoded triplet when the
    /// small-stamp pattern-scan fallback was used.
    pub raw_row_offset: Option<usize>,
    pub min_watt: Option<f64>,
    pub default_watt: Option<f64>,
    pub max_watt: Option<f64>,
    /// True when the selected row carries the unbounded sentinel (no real
    /// numeric ceiling; max_watt is None by design).
    pub unbounded: bool,
}

impl GpuOperation for QueryNvapiTgpWattRange {
    type Output = Option<TgpWattRangeInfo>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiTgpWattRange
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        Ok(target
            .nvapi()?
            .tgp_watt_range()
            .map_err(Error::from)?
            .map(|r| TgpWattRangeInfo {
                policy_index: r.policy_index,
                policy_index_known: r.has_known_policy_index(),
                policy_index_source: tgp_policy_index_source_label(r.policy_index_source),
                raw_row_offset: r.raw_row_offset,
                min_watt: r.min_mw.map(|mw| mw as f64 / 1000.0),
                default_watt: r.default_mw.map(|mw| mw as f64 / 1000.0),
                max_watt: r.max_mw.map(|mw| mw as f64 / 1000.0),
                unbounded: r.unbounded,
            }))
    }
}

/// Query the D-Notifier (D0-notify) current level + the D1..D5 power-cap table
/// via the private ClientPowerPoliciesGetInfo (NDA 0x67F31384) — the same call
/// `QueryNvapiTgpWattRange` uses; the D-Notifier fields live in the struct's
/// tail. Returns `None` where the driver doesn't expose the private interface.
/// Power values are converted mW → watts for ergonomic CLI output.
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiDNotifier;

impl GpuOperation for QueryNvapiDNotifier {
    type Output = Option<DNotifierInfo>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiDNotifier
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        Ok(target
            .nvapi()?
            .dnotify_info()
            .map_err(Error::from)?
            .map(|r| DNotifierInfo {
                active: r.active.as_ref().map(|l| l.level),
                levels: r
                    .levels
                    .iter()
                    .map(|l| DNotifierLevel {
                        level: l.level,
                        watts: l.power_mw.map(|mw| mw as f64 / 1000.0),
                    })
                    .collect(),
            }))
    }
}

/// Query the actually-effective power wall (nvidia-smi's PPAB
/// `GPU Ceiling Power Limit` trio) by composing the three private reads:
/// the TGP range (VBIOS default + active policy index), the standalone
/// `ClientTgpWattGetStatus` (the requested TGP — the slider's live
/// position), and the active D-Notifier level's cap. The effective ceiling
/// is the MIN of the requested TGP and the D-Notifier cap (live-verified
/// against nvidia-smi on RTX 4060 Laptop: D2 active → 55W ceiling, D1
/// active → full 100W requested). This is the "you set 100W — here is what
/// actually applies" value the GUI/TUI power slider anchors to.
/// Returns `None` where the driver doesn't expose the private interface.
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiPowerCeiling;

impl GpuOperation for QueryNvapiPowerCeiling {
    type Output = Option<PowerCeilingInfo>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiPowerCeiling
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        let range = gpu.tgp_watt_range().map_err(Error::from)?;
        let status = gpu.tgp_watt_status().map_err(Error::from)?;
        let dnotify = gpu.dnotify_info().map_err(Error::from)?;
        // The private family is all-or-nothing: no range ⇒ no ceiling surface.
        let (
            policy_index,
            policy_index_known,
            policy_index_source,
            raw_row_offset,
            default_watt,
            unbounded,
        ) = match range {
            Some(r) => (
                r.policy_index,
                r.has_known_policy_index(),
                tgp_policy_index_source_label(r.policy_index_source),
                r.raw_row_offset,
                r.default_mw.map(|mw| mw as f64 / 1000.0),
                r.unbounded,
            ),
            None => return Ok(None),
        };
        // tgp_watt_status resolves its own policy index; trust it when it
        // disagrees (it re-read the same private GetInfo).
        let (requested_watt, dnotify_watt) = {
            let requested = status
                .and_then(|s| s.current_mw)
                .map(|mw| mw as f64 / 1000.0);
            // The active D level's cap; D1 (Unlimited) / N/A ⇒ None (no cap).
            let active = dnotify.and_then(|d| d.active).and_then(|l| l.power_mw);
            (requested, active.map(|mw| mw as f64 / 1000.0))
        };
        let ceiling_watt = [requested_watt, dnotify_watt]
            .into_iter()
            .flatten()
            .reduce(f64::min);
        Ok(Some(PowerCeilingInfo {
            policy_index,
            policy_index_known,
            policy_index_source,
            raw_row_offset,
            default_watt,
            requested_watt,
            dnotify_watt,
            ceiling_watt,
            unbounded,
        }))
    }
}

/// Read-only snapshot of the private VoltRails family (the "melonVolt path"):
/// rail mask + per-rail control-offset entries + live per-rail voltages, via
/// the private-but-publicly-resolvable 0x2C73AFDC (rail builder) /
/// 0xA3070DB0 (control GET) / 0x5D0634EE (live status) — see
/// `reverse/melonvolt/ANALYSIS.md` for the full RE chain. The µV-offset SET
/// sibling (0x87C55C8A) is wrapped as [`SetNvapiVoltRailOffset`] and the
/// absolute-target convenience as [`SetNvapiVoltRailTarget`].
/// Returns `None` where the driver doesn't expose the private interface.
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiVoltRails;

impl GpuOperation for QueryNvapiVoltRails {
    type Output = Option<::nvapi::VoltRails>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiVoltRails
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target.nvapi()?.volt_rails().map_err(Error::from)
    }
}

/// Enumerate the melonVolt voltage domains (`VoltVoltDevicesGetInfo`,
/// 0xA38ACF9D) — per-domain min/step/max/default µV window
/// (`nvapi::VoltDevice`). Sibling of [`QueryNvapiVoltRails`]; consumed as a
/// best-effort enrichment of get-volt-rail-info (an Err here means the
/// surface refused — the caller omits the section instead of failing).
pub struct QueryNvapiVoltDevices;

impl GpuOperation for QueryNvapiVoltDevices {
    type Output = Option<Vec<::nvapi::VoltDevice>>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiVoltDevices
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target.nvapi()?.volt_devices().map_err(Error::from)
    }
}

/// PCI BAR topology (`GetBarInfo`, 0xE4B701E3) — per-BAR {tag, size-MiB,
/// base} records (`nvapi::BarRecord`). Consumed as a best-effort
/// enrichment of get-info (a refusal only omits the section).
pub struct QueryNvapiBarInfo;

impl GpuOperation for QueryNvapiBarInfo {
    type Output = Option<Vec<::nvapi::BarRecord>>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiBarInfo
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target.nvapi()?.bar_info().map_err(Error::from)
    }
}

/// ADC sense-device directory + live rail-voltage readings
/// (`ClockAdcDevicesGetInfo` 0x68789E2A / `GetStatus` 0x43D9B26A) —
/// see [`OperationKind::QueryNvapiAdcDevices`]. Read-only telemetry:
/// a refusal means the part exposes no ADC devices (`Ok(None)`), never a
/// failure of the surrounding report.
pub struct QueryNvapiAdcDevices;

impl GpuOperation for QueryNvapiAdcDevices {
    type Output = Option<::nvapi::hi::AdcDevices>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiAdcDevices
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target.nvapi()?.adc_devices().map_err(Error::from)
    }
}

/// Per-counter capability probe result: native value + provenance, with the
/// original NVAPI refusal status/error preserved even when the RM fallback
/// supplied the value (`total_sm_count` / `total_tpc_count`).
#[derive(Clone, Debug)]
pub struct NvapiComputeCapCounter {
    pub value: Option<u32>,
    /// `"nvapi"` or `"rm"` when `value` is present; None when unavailable.
    pub source: Option<String>,
    /// Native NVAPI status code when the counter call failed (-3 QI absent,
    /// -104 NotSupported, ...), kept for provenance even after RM fill.
    pub status_code: Option<i32>,
    pub status_name: Option<String>,
    pub error: Option<String>,
}

/// Full `compute_caps` report: the legacy name → value map plus per-counter
/// provenance and an `any_supported` flag (false when EVERY counter is
/// unavailable, so get-info does not present a fully-unavailable section as
/// supported).
#[derive(Clone, Debug, Default)]
pub struct NvapiComputeCapsReport {
    pub values: std::collections::BTreeMap<String, Option<u32>>,
    pub counters: std::collections::BTreeMap<String, NvapiComputeCapCounter>,
    pub any_supported: bool,
}

/// Pure architecture gate for the Linux `/dev/nvidiactl` RM topology fallback
/// used by [`QueryNvapiComputeCaps`]. Hopper/GH100, unknown architectures and
/// unreadable ArchInfo fail closed: the RM `GR_GET_GLOBAL_SM_ORDER` lane has
/// not been verified on Hopper (on Linux 580 `GetTotalTPCCount` is
/// LinuxAbsent, so the fallback would always open `/dev/nvidiactl` for
/// O_RDWR). This fail-closed scope is intentionally broader than GH100 — any
/// older/unenumerated architecture that maps to `Architecture::Unknown` also
/// disables the RM fallback. Turing/Ampere/Ada/Blackwell keep the existing
/// fallback.
#[cfg(feature = "rm")]
pub(crate) fn compute_caps_rm_fallback_allowed(arch: Option<&::nvapi::Architecture>) -> bool {
    !matches!(
        arch,
        None | Some(
            ::nvapi::Architecture::GH100(..)
                | ::nvapi::Architecture::GH100Raw(..)
                | ::nvapi::Architecture::Unknown { .. }
        )
    )
}

/// Compute/topology capability counters (GPU-Z 2.71 audit gap-fill,
/// `docs/reverse-engineering/gpu-z/gpuz-sensor-audit.md` §9): per-counter
/// values with refusal status/reason, plus RM `SM_ORDER` fallback for
/// `total_sm_count`/`total_tpc_count` when the NVAPI counter is absent or
/// refused. Consumed as the `compute_caps` section of get-info.
pub struct QueryNvapiComputeCaps;

impl GpuOperation for QueryNvapiComputeCaps {
    type Output = NvapiComputeCapsReport;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiComputeCaps
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let mut report = NvapiComputeCapsReport::default();
        for (name, probe) in target.nvapi()?.compute_caps_detailed() {
            let status_code = probe.status_code;
            report.counters.insert(
                name.to_string(),
                NvapiComputeCapCounter {
                    value: probe.value,
                    source: probe.value.map(|_| "nvapi".to_string()),
                    status_code,
                    status_name: status_code.map(nvapi_status_name),
                    error: probe.error,
                },
            );
        }
        // RM fallback for the two topology counters NVAPI leaves absent or
        // refuses on Linux/Turing (live 620.70.10: GetTotalTPCCount QI NULL,
        // GetTotalSMCount -104; GR_GET_GLOBAL_SM_ORDER reports 34 TPC / 68 SM).
        // Gated off on Hopper/GH100, unknown and unreadable arch (fail closed).
        #[cfg(feature = "rm")]
        {
            let needs_rm = ["total_sm_count", "total_tpc_count"].iter().any(|name| {
                report
                    .counters
                    .get(*name)
                    .is_some_and(|c| c.value.is_none())
            });
            let arch = target
                .nvapi()
                .ok()
                .and_then(|gpu| gpu.inner().architecture().ok());
            if needs_rm
                && compute_caps_rm_fallback_allowed(arch.as_ref().map(|info| &info.arch))
                && let Ok(nvml) = target.nvml()
                && let Ok(minor) = low_nvml::query_nvml_minor_number(nvml, target.id.0)
                && let Ok(rm) = crate::rm::collect(minor)
            {
                for (name, fallback) in [
                    ("total_sm_count", rm.sm_count),
                    ("total_tpc_count", rm.num_tpc),
                ] {
                    if let (Some(value), Some(counter)) = (fallback, report.counters.get_mut(name))
                        && counter.value.is_none()
                    {
                        counter.value = Some(value);
                        counter.source = Some("rm".to_string());
                    }
                }
            }
        }
        for counter in report.counters.values_mut() {
            if counter.value.is_none() && counter.error.is_none() {
                // Defensive: an unavailable counter must always explain itself.
                counter.error =
                    Some("counter unavailable (no NVAPI value and no fallback source)".to_string());
            }
        }
        report.values = report
            .counters
            .iter()
            .map(|(name, counter)| (name.clone(), counter.value))
            .collect();
        report.any_supported = report.counters.values().any(|c| c.value.is_some());
        Ok(report)
    }
}

/// Set one rail's µV offset via the private VoltRails control object (the
/// melonVolt write path: GET snapshot → locate entry → type guard →
/// patch → SET → readback verify, see `reverse/melonvolt/ANALYSIS.md`).
/// Payload index 0 is the offset on RTX-5090 MSVDD (rail bit 1, type 3);
/// type semantics on other GPUs are platform-specific — set `expected_type`
/// to guard them.
///
/// No magnitude limit is enforced: the offset is passed through verbatim and
/// the driver clamps the effective wall (status index 4) to
/// `min(target, vbios_wall, vrm_max_wall)` on its own. An offset past the
/// ceiling is not wasted in a dangerous sense — it just cannot raise the
/// wall further. The post-SET readback reports the effective wall so the
/// user sees the clamp.
/// Outcome of a melonVolt payload-slot write: the slot, the value before,
/// the value the driver retained, and the post-write status walls
/// (values[3] = VRM max wall, values[5] = min-hold) for effect evidence.
#[derive(Clone, Copy, Debug)]
#[allow(non_snake_case)] // uV suffix matches the nvapi-rs field naming
pub struct NvapiVoltRailSlotApplied {
    pub rail_bit: u32,
    pub slot: usize,
    pub previous: i32,
    pub applied: i32,
    /// status values[3] after the write (VRM max wall, µV)
    pub vrm_max_wall_uV: i32,
    /// status values[5] after the write (min hold, µV)
    pub min_hold_uV: i32,
}

/// Interpret the private VoltRails write result.
///
/// The caller already read a populated family, so `Ok(None)` from the hi
/// wrapper is ambiguous: nvapi-rs folds `NotSupported`/`NoImplementation`
/// into `None` (family absent), which is also what the driver returns when
/// it refuses the write. Re-read the family to distinguish a genuine
/// disappearance from a write refusal and report the truthful unsupported
/// reason instead of "vanished".
fn volt_rail_write_retained(
    gpu: &::nvapi::hi::Gpu,
    what: &str,
    result: Result<Option<i32>, ::nvapi::hi::Error>,
) -> Result<i32, Error> {
    match result {
        Ok(Some(v)) => Ok(v),
        Ok(None) => match gpu.volt_rails() {
            Ok(Some(_)) => Err(Error::Custom(format!(
                "{what} refused by the driver/NVAPI (NVAPI_NOT_SUPPORTED/NO_IMPLEMENTATION): \
                 the volt-rails family is still readable, so this is a write refusal, not a \
                 vanished family. No value was written."
            ))),
            Ok(None) => Err(Error::Custom(
                "volt-rails family vanished between reads".into(),
            )),
            Err(e) => Err(Error::Custom(format!(
                "{what} refused by the driver/NVAPI (NVAPI_NOT_SUPPORTED/NO_IMPLEMENTATION) and \
                 the follow-up volt-rails read failed: {e}"
            ))),
        },
        Err(e) => Err(Error::from(e)),
    }
}

/// Write one melonVolt payload slot (0..5) of a volt-rail control entry.
///
/// Slot semantics pinned on Tesla P100 / 582.41 (slot-probe, live diff):
/// slot 0 = µV operating offset ([`SetNvapiVoltRailOffset`]); slot 2 =
/// VRM max wall offset (status values[3] follows 1:1); slot 3 = VMIN /
/// min-hold offset (status values[5] follows 1:1); slots 1/4/5 are
/// firmware-opaque payload dwords. Same snapshot → patch →
/// SET → readback protocol as the offset path.
///
/// Slots 4/5 are accepted like any other payload dword (the historical
/// 4060 Laptop / 610 field crash was a -300 value write, not a slot-index
/// boundary).
#[derive(Clone, Copy, Debug)]
#[allow(non_snake_case)] // uV suffix matches the nvapi-rs field naming
pub struct SetNvapiVoltRailSlot {
    pub rail_bit: u32,
    pub slot: usize,
    pub value_uV: i32,
    pub expected_type: Option<u32>,
}

impl GpuOperation for SetNvapiVoltRailSlot {
    type Output = Option<NvapiVoltRailSlotApplied>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiVoltRailSlot
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        if self.slot >= ::nvapi::sys::gpu::power::undocumented::ctrl_entry::VALUES_LEN {
            return Err(Error::Custom(format!(
                "volt-rail slot {} out of range (melonVolt payload slots are 0..5)",
                self.slot
            )));
        }
        let gpu = target.nvapi()?;
        let rails = gpu.volt_rails().map_err(Error::from)?;
        let Some(rails) = rails else {
            return Ok(None);
        };
        let entry = rails
            .control
            .iter()
            .find(|e| e.rail_bit == self.rail_bit)
            .ok_or_else(|| {
                Error::Custom(format!(
                    "rail bit {} not present (mask 0x{:08X})",
                    self.rail_bit, rails.rail_mask
                ))
            })?;
        if let Some(expected) = self.expected_type
            && entry.entry_type != expected
        {
            return Err(Error::Custom(format!(
                "rail {} entry type {} != expected {expected} — refusing to write",
                self.rail_bit, entry.entry_type
            )));
        }
        let previous = entry.values[self.slot];
        let applied = gpu
            .set_volt_rail_slot(self.rail_bit, self.slot, self.value_uV)
            .map_err(Error::from)?
            .ok_or_else(|| Error::Custom("volt-rails family vanished between reads".into()))?;
        // Post-write status walls: values[3] (VRM max) and values[5]
        // (min hold) are the two words empirically tied to slots 2/3.
        let status = gpu.volt_rails().map_err(Error::from)?.and_then(|r| {
            r.status
                .iter()
                .find(|e| e.rail_bit == self.rail_bit)
                .map(|e| (e.values[3], e.values[5]))
        });
        #[allow(non_snake_case)] // uV suffix matches the nvapi-rs field naming
        let (vrm_max_wall_uV, min_hold_uV) = status.unwrap_or((0, 0));
        Ok(Some(NvapiVoltRailSlotApplied {
            rail_bit: self.rail_bit,
            slot: self.slot,
            previous,
            applied,
            vrm_max_wall_uV,
            min_hold_uV,
        }))
    }
}

/// Reset volt-rail payload slots back to 0 (stock: payload offsets are
/// deltas from the driver baseline, so 0 = factory). Default resets all
/// six payload slots 0..5 (µV offset, VBIOS wall offset, VRM max wall
/// offset, VMIN/min-hold offset, plus the firmware-opaque slots 4/5);
/// `slot` narrows it to one slot.
#[derive(Clone, Copy, Debug)]
pub struct ResetNvapiVoltRailLimit {
    pub rail_bit: u32,
    /// `None` = reset all payload slots 0..5; `Some(n)` = only slot n (0..5).
    pub slot: Option<usize>,
    pub expected_type: Option<u32>,
}

/// Per-slot reset result.
#[derive(Clone, Copy, Debug)]
pub struct VoltRailSlotReset {
    pub slot: usize,
    pub previous: i32,
}

impl GpuOperation for ResetNvapiVoltRailLimit {
    type Output = Option<NvapiVoltRailResetApplied>;

    fn kind(&self) -> OperationKind {
        OperationKind::ResetNvapiVoltRailLimit
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        let rails = gpu.volt_rails().map_err(Error::from)?;
        let Some(rails) = rails else {
            return Ok(None);
        };
        let entry = rails
            .control
            .iter()
            .find(|e| e.rail_bit == self.rail_bit)
            .ok_or_else(|| {
                Error::Custom(format!(
                    "rail bit {} not present (mask 0x{:08X})",
                    self.rail_bit, rails.rail_mask
                ))
            })?;
        if let Some(expected) = self.expected_type
            && entry.entry_type != expected
        {
            return Err(Error::Custom(format!(
                "rail {} entry type {} != expected {expected} — refusing to write",
                self.rail_bit, entry.entry_type
            )));
        }
        let slots: Vec<usize> = match self.slot {
            Some(slot) => {
                if slot >= ::nvapi::sys::gpu::power::undocumented::ctrl_entry::VALUES_LEN {
                    return Err(Error::Custom(format!(
                        "volt-rail slot {} out of range (melonVolt payload slots are 0..5)",
                        slot
                    )));
                }
                vec![slot]
            }
            None => (0..::nvapi::sys::gpu::power::undocumented::ctrl_entry::VALUES_LEN).collect(),
        };
        let mut resets = Vec::new();
        for slot in slots {
            let previous = entry.values[slot];
            if previous == 0 {
                resets.push(VoltRailSlotReset { slot, previous });
                continue;
            }
            let _applied = gpu
                .set_volt_rail_slot(self.rail_bit, slot, 0)
                .map_err(Error::from)?
                .ok_or_else(|| Error::Custom("volt-rails family vanished between reads".into()))?;
            // Report the pre-reset offset, not the retained post-SET value
            // (which is 0 by construction) — F122.
            resets.push(VoltRailSlotReset { slot, previous });
        }
        // Post-reset walls for the record (0 = driver hasn't refreshed).
        let status = gpu.volt_rails().map_err(Error::from)?.and_then(|r| {
            r.status
                .iter()
                .find(|e| e.rail_bit == self.rail_bit)
                .map(|e| (e.values[3], e.values[5]))
        });
        #[allow(non_snake_case)] // uV suffix matches the nvapi-rs field naming
        let (vrm_max_wall_uV, min_hold_uV) = status.unwrap_or((0, 0));
        Ok(Some(NvapiVoltRailResetApplied {
            rail_bit: self.rail_bit,
            resets,
            vrm_max_wall_uV,
            min_hold_uV,
        }))
    }
}

/// See [`ResetNvapiVoltRailLimit`].
#[derive(Clone, Debug)]
#[allow(non_snake_case)] // uV suffix matches the nvapi-rs field naming
pub struct NvapiVoltRailResetApplied {
    pub rail_bit: u32,
    /// (slot, previous value) per reset slot — 0 writes are recorded too.
    pub resets: Vec<VoltRailSlotReset>,
    /// status values[3] after the reset (µV)
    pub vrm_max_wall_uV: i32,
    /// status values[5] after the reset (µV)
    pub min_hold_uV: i32,
}
#[derive(Clone, Copy, Debug)]
#[allow(non_snake_case)] // uV suffix matches the nvapi-rs field naming
pub struct SetNvapiVoltRailOffset {
    /// rail bit within the mask (RTX 5090 MSVDD = 1)
    pub rail_bit: u32,
    /// target offset in µV (absolute, not a delta; 0 = stock). Passed through
    /// verbatim — the driver clamps the effective wall itself.
    pub offset_uV: i32,
    /// refuse to write unless the entry's current type equals this
    /// (melonVolt requires 3 on 5090 MSVDD); `None` = no type check
    pub expected_type: Option<u32>,
}

impl GpuOperation for SetNvapiVoltRailOffset {
    type Output = Option<NvapiVoltRailOffsetApplied>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiVoltRailOffset
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        let rails = gpu.volt_rails().map_err(Error::from)?;
        let Some(rails) = rails else {
            return Ok(None);
        };
        let entry = rails
            .control
            .iter()
            .find(|e| e.rail_bit == self.rail_bit)
            .ok_or_else(|| {
                Error::Custom(format!(
                    "rail bit {} not present (mask 0x{:08X})",
                    self.rail_bit, rails.rail_mask
                ))
            })?;
        if let Some(expected) = self.expected_type
            && entry.entry_type != expected
        {
            return Err(Error::Custom(format!(
                "rail {} entry type {} != expected {expected} — refusing to write \
                 (type semantics differ per platform; override with a different \
                 --expect-type if you know better)",
                self.rail_bit, entry.entry_type
            )));
        }
        // No magnitude limit: the offset is passed through verbatim. The
        // driver clamps the effective wall (status index 4) to
        // min(target, vbios_wall, vrm_max_wall) on its own — an offset past
        // the ceiling cannot raise the wall further but is not dangerous, so
        // we do not reject it. The post-SET readback reports the effective
        // wall so the user sees the clamp.
        let previous = entry.values[0];
        let retained = volt_rail_write_retained(
            gpu,
            "volt-rail offset write",
            gpu.set_volt_rail_value(self.rail_bit, self.offset_uV),
        )?;
        // Read back the status entry for this rail to surface the effective
        // wall the driver actually put in force (clamped to VRM/vBIOS max).
        // The driver may not have refreshed status immediately after SET; a 0
        // here means "no status entry / not yet updated" — re-run
        // get-volt-rails to confirm.
        #[allow(non_snake_case)]
        let effective_wall_uV = gpu
            .volt_rails()
            .map_err(Error::from)?
            .and_then(|r| {
                r.status
                    .iter()
                    .find(|e| e.rail_bit == self.rail_bit)
                    // status payload index 4 = effective wall (clamped to
                    // min(target, vbios_wall, vrm_max_wall)); see
                    // nvapi-rs sys::gpu::power::undocumented::status_values.
                    // Entry type is a per-rail protocol tag (GB10/50-series
                    // Xbar status = 3), not a layout marker — match by
                    // rail_bit only.
                    .map(|e| e.values[4])
            })
            .unwrap_or(0);
        Ok(Some(NvapiVoltRailOffsetApplied {
            rail_bit: self.rail_bit,
            previous_uV: previous,
            applied_uV: retained,
            effective_wall_uV,
        }))
    }
}

/// Result of a successful volt-rail offset write.
#[derive(Clone, Copy, Debug)]
#[allow(non_snake_case)] // uV suffix matches the nvapi-rs field naming
pub struct NvapiVoltRailOffsetApplied {
    pub rail_bit: u32,
    pub previous_uV: i32,
    pub applied_uV: i32,
    /// effective wall after SET, read back from the status entry's index 4.
    /// The driver clamps this to `min(target, vbios_wall, vrm_max_wall)`, so
    /// it may be below the requested offset's implied wall. 0 = no status
    /// entry / driver hasn't refreshed yet (re-run get-volt-rails).
    pub effective_wall_uV: i32,
}

/// PowerChannels snapshot (0x67F31384 v4 + 0x8B3E7343 control read):
/// policy table (board-power mW + per-rail OCP mA, generation-skewed
/// identities), the resolved NVVDD/MSVDD OCP channels, and the live
/// control-block values with geometry detection. Read-only; `None` when
/// the surface refuses (the control GET answers on every generation once
/// the xOCD stamp/seed recipe is driven — see
/// `NV_GPU_CLIENT_TGP_WATT_STATUS_10A4C_V1::STAMP`; the pre-fix v16 typo
/// made it -9 everywhere and was mistaken for a pre-50 gate).
#[derive(Debug, Clone)]
pub struct NvapiPowerChannelSnapshot {
    pub policies: Vec<::nvapi::PowerChannelPolicy>,
    pub nvvdd_ocp: Option<::nvapi::PowerChannelPolicy>,
    pub msvdd_ocp: Option<::nvapi::PowerChannelPolicy>,
    /// Live control values (one per populated policy) + compact-geometry
    /// detection (`Some(true)` = xOCD 40B stride, `Some(false)` = R465
    /// 136B stride, `None` = ambiguous). `None` overall = control refused.
    pub control: Option<(Vec<u32>, Option<bool>)>,
}

/// Read the PowerChannels policy table + OCP channel identities + live
/// control values (see [`NvapiPowerChannelSnapshot`]). Live-verified on
/// Pascal/Turing/Ampere/Ada (xocd audit §16.1).
pub struct QueryNvapiPowerChannels;

impl GpuOperation for QueryNvapiPowerChannels {
    type Output = Option<NvapiPowerChannelSnapshot>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiPowerChannels
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        let Some(policies) = gpu.power_channel_policies().ok().flatten() else {
            return Ok(None);
        };
        let (nvvdd_ocp, msvdd_ocp) = gpu.ocp_channels().unwrap_or((None, None));
        let control = gpu.power_channel_control(&policies).ok().flatten();
        Ok(Some(NvapiPowerChannelSnapshot {
            policies,
            nvvdd_ocp,
            msvdd_ocp,
            control,
        }))
    }
}

/// PerfClientLimits 7-domain lock snapshot (0xE440B867, handler
/// 0x18028DBC0) — clock-range locks (id 0/1, mode 2, kHz bounds) and the
/// V/F voltage lock (id 6, mode 3, µV). Live-verified both ways on RTX 2070.
/// Refusals keep their raw status code instead of collapsing into `None`.
pub struct QueryNvapiBoostLocks;

/// PerfClientLimits probe outcome: decoded lock entries, or the raw NVAPI
/// status code that refused the call.
#[derive(Debug, Clone)]
pub enum BoostLockProbe {
    Entries(Vec<::nvapi::BoostLockEntry>),
    Unsupported { status_code: i32 },
}

impl GpuOperation for QueryNvapiBoostLocks {
    type Output = BoostLockProbe;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiBoostLocks
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        match gpu.inner().boost_lock_snapshot() {
            Ok(entries) => Ok(BoostLockProbe::Entries(entries)),
            Err(e) => {
                let status_code = match &e {
                    ::nvapi::Error::Nvapi(err) => {
                        err.raw_status.unwrap_or_else(|| err.status.raw())
                    }
                    _ => -1,
                };
                Ok(BoostLockProbe::Unsupported { status_code })
            }
        }
    }
}

/// ThermChannel capability map + live temperatures (0x0BC8163D v2 info fed
/// into the 0x65FE3AAD v2 status). `status` is `None` when the STATUS half
/// refuses while INFO answered.
#[derive(Debug, Clone)]
pub struct NvapiThermalChannelSnapshot {
    pub info: ::nvapi::ThermalChannelInfo,
    pub status: Option<::nvapi::ThermalChannelStatus>,
}

pub struct QueryNvapiThermalChannels;

impl GpuOperation for QueryNvapiThermalChannels {
    type Output = Option<NvapiThermalChannelSnapshot>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiThermalChannels
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        let Some(info) = gpu.thermal_channel_info().ok() else {
            return Ok(None);
        };
        let status = gpu.thermal_channel_status(info.channel_mask).ok();
        Ok(Some(NvapiThermalChannelSnapshot { info, status }))
    }
}

/// Per-channel temperature-sim input state (the ThermChannel CONTROL half,
/// 0xa933ce98 v3 10444 B): applied flag + simulated reading for the six
/// settable channels (0..=5). The SET handler consumes `channel_mask` as
/// the touched-channel bitmap, so only these six channels are addressable
/// (mVolt+ UI map `[1,3,4,5,2,0]`; 0=GPU_MAX/hotspot, 1=GPU_AVG, 2=MEMORY).
/// `None` when the surface refuses (pre-621 / pre-Turing).
#[derive(Debug, Clone)]
pub struct NvapiThermalInputState {
    /// Driver-reported populated mask from the control response.
    pub channel_mask: u32,
    pub channels: Vec<NvapiThermalInputChannel>,
}

#[derive(Debug, Clone)]
pub struct NvapiThermalInputChannel {
    pub channel: usize,
    /// Sim armed for this channel (driver consumes the reading below).
    pub applied: bool,
    /// Simulated reading in °C (Q8 ÷256). Unapplied channels report 0.
    pub sim_c: f32,
}

pub struct QueryNvapiThermalInputs;

impl GpuOperation for QueryNvapiThermalInputs {
    type Output = Option<NvapiThermalInputState>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiThermalInputs
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        // Prime mask 0x3F = the mVolt+ SET-view request (probe T6d); the
        // wide info mask reads fine for GET but this is the recipe mask.
        let Ok(control) = gpu.thermal_channel_control(0x3F) else {
            return Ok(None);
        };
        Ok(Some(NvapiThermalInputState {
            channel_mask: control.channel_mask,
            channels: (0..6)
                .map(|ch| NvapiThermalInputChannel {
                    channel: ch,
                    applied: control.entry[ch].applied != 0,
                    sim_c: control.entry[ch].sim_temp_q8 as f32 / 256.0,
                })
                .collect(),
        }))
    }
}

/// Arm one channel's temperature-sim input (mVolt+ "Thermal inputs" lane;
/// mVolt-exact recipe — standalone CONSUMED on 5060 Ti / 621.24, probe
/// T6d: Status pinned exactly, retain verified, restore clean). `celsius`
/// becomes the simulated reading; restore with
/// [`ResetNvapiThermalInputs`]. Sim temps alter DVFS/thermal behavior
/// (the "LN2 preset" exists because a cold-reported GPU boosts harder).
#[derive(Debug, Clone)]
pub struct SetNvapiThermalInput {
    /// Driver channel 0..=5.
    pub channel: usize,
    pub celsius: f32,
}

impl GpuOperation for SetNvapiThermalInput {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiThermalInput
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .set_thermal_channel_sim_temp(self.channel, self.celsius)
            .map_err(Error::from)
    }
}

/// Restore channels to "follow the real sensor" (applied = 0,
/// sim_temp_q8 = 0). `channel_mask` is clipped to the six settable bits.
#[derive(Debug, Clone)]
pub struct ResetNvapiThermalInputs {
    pub channel_mask: u32,
}

impl GpuOperation for ResetNvapiThermalInputs {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::ResetNvapiThermalInputs
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .clear_thermal_channel_sim_temps(self.channel_mask)
            .map_err(Error::from)
    }
}

/// Write one slot's thermal-policy throttle curve (the mVolt+ "Thermal
/// limits" write face; TARGET v2|984 curve-quad recipe — the ONLY working
/// policy-write path on RTX 50 desktop / 621.24, live-verified SET=0 +
/// retain). Slots: 0=GPU wall (87C stock), 1=Hotspot (105C), 4=Memory
/// (105C). HIGH RISK: raising a thermal wall delays protective throttling —
/// keep the stock value for restore (readable via
/// [`QueryNvapiTargetTempPolicies`]).
#[derive(Debug, Clone)]
pub struct SetNvapiThermalPolicyCurve {
    /// Policy slot 0..16 (0=GPU / 1=hotspot / 4=VRAM on RTX50).
    pub slot: usize,
    pub celsius: f32,
}

impl GpuOperation for SetNvapiThermalPolicyCurve {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiThermalPolicyCurve
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .set_thermal_policy_curve(self.slot, self.celsius)
            .map_err(Error::from)
    }
}

/// Restore a slot's throttle curve to stock = f(live temp-limit readback).
#[derive(Debug, Clone)]
pub struct ResetNvapiThermalPolicyCurve {
    pub slot: usize,
}

impl GpuOperation for ResetNvapiThermalPolicyCurve {
    type Output = f32;

    fn kind(&self) -> OperationKind {
        OperationKind::ResetNvapiThermalPolicyCurve
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        let stock = gpu
            .target_temperature(self.slot)
            .map_err(Error::from)?
            .ok_or_else(|| {
                Error::from(format!(
                    "slot {} temp-limit readback unavailable — cannot derive the stock curve",
                    self.slot
                ))
            })?;
        gpu.set_thermal_policy_curve(self.slot, stock)
            .map_err(Error::from)?;
        Ok(stock)
    }
}

/// Read the documented ClientThermalPoliciesGetStatus family: per-armed
/// thermal policy — temp wall (°C), `bRemoveTdpLimit`, PFF throttle curve.
/// This is the read-back of the `set-temp-limit --nvapi` write face
/// (`--pff-curve`/`--remove-tdp-limit`, the documented SetStatus lane that
/// works on 10/40-series); RTX 50 desktop arms no policies (empty vec), and
/// the mVolt-style v2|984 curve-quad writes (`set-thermal-limit`) are NOT
/// visible here — those live in the private TARGET family, surfaced by
/// [`QueryNvapiTargetTempPolicies`].
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiThermalPoliciesStatus;

impl GpuOperation for QueryNvapiThermalPoliciesStatus {
    type Output = Vec<ThermalPolicyStatusEntry>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiThermalPoliciesStatus
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let limits = target
            .nvapi()?
            .thermal_policy_status()
            .map_err(Error::from)?;
        Ok(limits
            .iter()
            .map(|l| ThermalPolicyStatusEntry {
                policy_id: l.policy as i32,
                celsius: l.value.get() as f32,
                remove_tdp_limit: l.remove_tdp_limit,
                pff_points: l
                    .pff
                    .as_ref()
                    .map(|p| p.points().map(|pt| (pt.x.get() as f32, pt.y.0)).collect())
                    .unwrap_or_default(),
            })
            .collect())
    }
}

/// Flip `bRemoveTdpLimit` on every armed thermal policy via the raw
/// field-level RMW (GET v3|1352 → patch remove_tdp dword @ entry+12 → SET
/// 0x34C0B13D → re-GET verify). The only TRUE-write recipe that retains on
/// desktop: full-struct writes that touch or clear the armed pff bits are
/// accepted-but-dropped (live 2070/621). Returns whether the flip survived.
/// HIGH RISK: TRUE releases the TDP-derived thermal clamp — restore with
/// `enable: false`.
#[derive(Clone, Copy, Debug)]
pub struct SetNvapiThermalPolicyRemoveTdp {
    pub enable: bool,
}

impl GpuOperation for SetNvapiThermalPolicyRemoveTdp {
    type Output = bool;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiThermalPolicyRemoveTdp
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .set_thermal_policy_remove_tdp(self.enable)
            .map_err(Error::from)
    }
}

/// Per-slot `bRemoveTdpLimit` mirror from the raw TARGET v2|984 buffer
/// (entry dword14, ACTIVE-LOW: 0 = TDP clamp released / remove_tdp TRUE, 1 =
/// clamp armed / FALSE — probe T13 live-verified on 2070/621). `None` for
/// unpopulated slots. The readout lane for GPUs where the documented STATUS
/// family arms nothing (RTX 50 desktop).
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiTargetRemoveTdpFlags;

impl GpuOperation for QueryNvapiTargetRemoveTdpFlags {
    type Output = Vec<Option<bool>>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiTargetRemoveTdpFlags
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .thermal_target_remove_tdp_flags()
            .map_err(Error::from)
    }
}

/// Read the RM-lane compact thermal-policy STATUS (impl method 0x0700018F +
/// RM control 0x2080852C — the mVolt+ "Thermal limits" readout):
/// per-armed-slot temp wall, `bRemoveTdpLimit`, PFF curve and the live
/// throttle quad. `None` when the lane is unavailable (nvapi64_impl.dll not
/// loaded or the transport signature absent on this build) — callers should
/// surface that as `supported: false` rather than an error.
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiCompactThermalPolicies;

impl GpuOperation for QueryNvapiCompactThermalPolicies {
    type Output = Option<Vec<CompactPolicyStatusEntry>>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiCompactThermalPolicies
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let entries = target
            .nvapi()?
            .thermal_policy_compact_status()
            .map_err(Error::from)?;
        Ok(entries.map(|v| {
            v.iter()
                .map(|e| CompactPolicyStatusEntry {
                    slot: e.slot,
                    celsius: e.temp_c.get() as f32,
                    remove_tdp_limit: e.remove_tdp_limit,
                    pff_points: e
                        .pff_points
                        .iter()
                        .map(|(t, f)| (t.get() as f32, f.0))
                        .collect(),
                    quad: e.quad.map(|q| q.get() as f32),
                })
                .collect()
        }))
    }
}

/// LACT-parity raw-register thermal views (NvAPI_GPU_RegisterOp
/// 0x2EB3C140, READ|32BIT|GLOBAL): per-chip GDDR6x/GDDR7 sensor
/// temperatures (0x9024C0/0x9024D0 family, poison-filtered, clamshell
/// Front/Back split) and the Blackwell+ aggregated hotspot register
/// (0xAD0AA0) — the fallback LACT prefers over the ThermChannel map on
/// Blackwell, where `priChIdx` often carries no usable hotspot channel.
#[derive(Debug, Clone)]
pub struct RegisterThermalViews {
    /// Driver-reported RAM type name; gates the per-chip probe.
    pub ram_type: String,
    /// Per-chip VRAM temps (label `A0`..`I1`, + `(Front)`/`(Back)` on
    /// clamshell, °C). Empty when the RAM type is not GDDR6x/GDDR7 or no
    /// partition answered.
    pub vram_chips: Vec<(String, u64)>,
    /// Error text when the per-chip walk aborted mid-partition (a failed
    /// data-register read ends the walk, mirroring LACT).
    pub vram_chip_error: Option<String>,
    /// Blackwell+ register hotspot fallback (°C); `None` off-Blackwell or
    /// when the register reports the absent-sensor sentinels (0/255).
    pub blackwell_hotspot_c: Option<u32>,
    /// Driver error from the RegisterOp hotspot read (permission/poison/
    /// unsupported) — surfaced instead of being swallowed by `.ok()`.
    pub blackwell_hotspot_error: Option<String>,
}

pub struct QueryNvapiRegisterThermals;

impl GpuOperation for QueryNvapiRegisterThermals {
    type Output = RegisterThermalViews;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiRegisterThermals
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;

        let (ram_type, vram_chips, vram_chip_error) = match gpu.ram_type() {
            Ok(ram_type) => {
                let name = ram_type.to_string();
                match gpu.vram_chip_temps(ram_type) {
                    Ok(chips) => (name, chips, None),
                    Err(e) => (name, Vec::new(), Some(e.to_string())),
                }
            }
            Err(e) => ("unknown".to_owned(), Vec::new(), Some(e.to_string())),
        };

        // LACT gates the register hotspot on Blackwell+ (arch >= Blackwell);
        // generation classification reuses the project-canonical GpuType.
        // Surface RegisterOp errors (permission/poison/not-supported) instead
        // of `.ok()`-swallowing them.
        let (blackwell_hotspot_c, blackwell_hotspot_error) = match QueryGpuInfo.run(target) {
            Ok(info) => match fetch_gpu_type(&info) {
                Ok(gpu_type) if gpu_type.is_blackwell() => {
                    match gpu.blackwell_hotspot_register_c() {
                        Ok(v) => (Some(v), None),
                        Err(e) => (None, Some(e.to_string())),
                    }
                }
                Ok(_) => (None, None),
                Err(e) => (None, Some(e.to_string())),
            },
            Err(e) => (None, Some(e.to_string())),
        };

        Ok(RegisterThermalViews {
            ram_type,
            vram_chips,
            vram_chip_error,
            blackwell_hotspot_c,
            blackwell_hotspot_error,
        })
    }
}

/// PowerChannels control write keyed by the **unique info-table index**
/// (raw driver-unit value: mA on OCP current channels, mW on the
/// board-power row; the CLI resolves numeric targets by `get-pwr-cur-info`
/// index and named nvvdd/msvdd aliases to that channel's index). The index
/// is the info-mask bit position: `(policy_id, subtype)` is not unique on
/// every platform (GB10 has `(19,8)`/`(19,9)` twice), so writes are keyed
/// by index only. nvapi-rs clamps to the driver [min,max] window (plus the
/// 1..5001 A envelope on OCP current channels) and runs the full RMW +
/// readback + rollback recipe. HIGH RISK: raising an OCP ceiling disables a
/// safety net. Every generation shares the xOCD compact control geometry
/// (stamp v1|2636, feature-detected at runtime); the old pre-50 -9
/// "fail-closed" was a stamp typo, not a generation gate. Pre-Ampere GPUs
/// are refused unless `force` is set (see [`poison_write_gate`]).
#[derive(Clone, Copy, Debug)]
pub struct SetNvapiPowerChannelValue {
    pub index: u32,
    pub value_raw: u32,
    pub force: bool,
}

impl GpuOperation for SetNvapiPowerChannelValue {
    type Output = u32;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiPowerChannelValue
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        poison_write_gate(target, self.force)?;
        target
            .nvapi()?
            .set_power_channel_index(self.index, self.value_raw)
            .map_err(Error::from)
    }
}

/// ExtendedLimits PowerCommand channel read (NDA 0x33AB0353, packet stamp
/// v1|1320; xOCD 2.0 `ReadPowerCommand`). One cell of the kernel
/// power-command lease keyed by (channel, command): `command` 0xF8 =
/// observed, 0xFE = the kernel power-cap request. Structural refusals error
/// (the packet contract is validated in nvapi-rs), so there is no `Ok(None)`
/// — an unsupported generation errors instead.
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiPowerCommand {
    pub channel: u8,
    pub command: u32,
}

impl GpuOperation for QueryNvapiPowerCommand {
    type Output = u32;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiPowerCommand
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .power_command(self.channel, self.command)
            .map_err(Error::from)
    }
}

/// Outcome of a power-command lease write: the applied cell plus the facts
/// recovery rendering needs (the pre-write cell, the envelope anchor) and
/// whether the safety envelope was bypassed.
#[derive(Clone, Copy, Debug)]
pub struct PowerCommandWriteOutcome {
    /// The cell before the write; `None` when the GET refused or the write
    /// ran with the envelope bypassed before any GET.
    pub baseline_mw: Option<u32>,
    /// The value the driver accepted and read back.
    pub applied_mw: u32,
    /// The policyId-0 board default (mW) the envelope anchored on; `None`
    /// on the bypassed path (the anchor is still read for display when it
    /// answers).
    pub board_default_mw: Option<u32>,
    pub envelope_bypassed: bool,
}

/// ExtendedLimits PowerCommand channel write (NDA 0x17695269, packet stamp
/// v1|1320; xOCD 2.0 `SetPowerCommand`).
///
/// **Echo-layer semantics** (2026-10-06 P100 load test): the lease cell is
/// what GET/NVML/`nvidia-smi` display as the cap, but load-time enforcement
/// still clamps at the legal slider window — the write does NOT move the
/// enforced wall (docs/reverse-engineering/nvapi/xocd-oc-tool-audit.md
/// §18.8.2).
///
/// Default path goes through nvapi-rs' checked write (board-power envelope:
/// policyId-0 default × 2, floor 1 W; no anchor = refuse — the nvpwrctl
/// §7.6 capability gate). `force` bypasses the envelope with the raw write
/// (baseline capture is best-effort there). No implicit restore on either
/// path — the driver has no unset write, the caller owns the baseline.
#[derive(Clone, Copy, Debug)]
pub struct SetNvapiPowerCommand {
    pub channel: u8,
    pub command: u32,
    pub value: u32,
    pub force: bool,
}

impl GpuOperation for SetNvapiPowerCommand {
    type Output = PowerCommandWriteOutcome;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiPowerCommand
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        if self.force {
            let baseline = gpu.power_command(self.channel, self.command).ok();
            let board_default_mw = gpu.board_power_default_mw().ok().flatten();
            gpu.set_power_command(self.channel, self.command, self.value)
                .map_err(Error::from)?;
            Ok(PowerCommandWriteOutcome {
                baseline_mw: baseline,
                applied_mw: self.value,
                board_default_mw,
                envelope_bypassed: true,
            })
        } else {
            let write = gpu
                .set_power_command_checked(self.channel, self.command, self.value)
                .map_err(Error::from)?;
            Ok(PowerCommandWriteOutcome {
                baseline_mw: write.baseline,
                applied_mw: write.applied,
                board_default_mw: write.board_default_mw,
                envelope_bypassed: false,
            })
        }
    }
}

/// TopRels relation ratio: (resolved absolute offset, raw U16.16). The
/// control GET answers with live ratio payloads on 50-series/Blackwell and
/// GB10 (GB10 live ratio rows 3-6) — `None` when no sane ratio exists.
/// Windows 621.40 Ada RTX 4060 Laptop returns 11 relation records whose
/// GetInfo payloads are all 0 and whose GetControl records are zero-payload,
/// so no ratio is reported there. Edge semantics (GPC→XBAR vs MSVDD:memory)
/// remain under adjudication (xocd audit contradiction ③).
pub struct QueryNvapiTopRelsRatio;

impl GpuOperation for QueryNvapiTopRelsRatio {
    type Output = Option<(usize, u32)>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiTopRelsRatio
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        Ok(target.nvapi()?.top_rels_ratio().ok().flatten())
    }
}

/// TopRels relation-ratio write (0.7–1.2 envelope; 0.9 keeps the exact
/// hardware literal 0xE660). DANGEROUS driver-wide clock-tree write with
/// the full snapshot/rollback recipe inside nvapi-rs; returns the
/// readback ratio. Documented on 50-series/Blackwell; GB10 exposes TopRels
/// relations (live ratio rows 3-6) but its write path is not live-verified;
/// Windows 621.40 Ada exposes 11 zero-payload relation records (no carrier).
#[derive(Clone, Copy, Debug)]
pub struct SetNvapiTopRelsRatio {
    pub ratio: f64,
}

impl GpuOperation for SetNvapiTopRelsRatio {
    type Output = f64;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiTopRelsRatio
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .set_top_rels_ratio(self.ratio)
            .map_err(Error::from)
    }
}

/// Resolve a (src, dst) domain pair to the TopRels relation index whose
/// GetInfo edge matches. First match wins (the five GPC:XBAR ratio slots
/// share the same (0,1) pair — the engine-tracked active one is idx 0).
pub fn resolve_toprels_relation(gpu: &Gpu, src: u32, dst: u32) -> Result<Option<usize>, Error> {
    for (idx, rsrc, rdst, _dir, _payload) in gpu.top_rels_relations().map_err(Error::from)? {
        if rsrc == src && rdst == dst {
            return Ok(Some(idx));
        }
    }
    Ok(None)
}

/// Restore the TopRels GPC:XBAR ratio from the DRIVER-REPORTED default
/// (GetInfo relation payload — the initial ratio the SKU/driver carries,
/// not a hard-coded constant). Output `None` when the driver exposes no
/// default for the edge (caller should surface "no default exposed").
pub struct ResetTopRelsRatioToDefault;

impl GpuOperation for ResetTopRelsRatioToDefault {
    type Output = Option<f64>;

    fn kind(&self) -> OperationKind {
        OperationKind::ResetTopRelsRatioToDefault
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let Some(default) = target
            .nvapi()?
            .top_rels_default_ratio()
            .map_err(Error::from)?
        else {
            return Ok(None);
        };
        let landed = target
            .nvapi()?
            .set_top_rels_ratio(default)
            .map_err(Error::from)?;
        Ok(Some(landed))
    }
}

/// Set one TopRels control slot's GPC:XBAR ratio (XBAR = ratio × GPC).
/// Slots: 0 = engine-tracked active ratio; 10-13 = regime-variant stores.
/// ALL five land verbatim at the record level, but the HAZARD matrix is
/// live-proven on 580.173.02: writing 0 to slot 0 HANGS the GPU, and
/// writing to a non-carrier edge (GetInfo payload == 1) HANGS the GPU.
/// Gate ladder (see run): hard rejects for those, soft reject below the
/// lowest experimentally-landed ratio unless --force.
#[derive(Clone, Copy, Debug)]
pub struct SetSubdomainFreqRatio {
    pub ratio: f64,
    /// Relation addressing: --src/--dst resolve to the relation index via
    /// GetInfo (default GPC=0 -> XBAR=1); --index addresses it directly.
    pub src: u32,
    pub dst: u32,
    pub index: Option<usize>,
    /// Overrides the soft below-tested-envelope rejection. Never overrides
    /// the zero-ratio or non-carrier hard rejects.
    pub force: bool,
}

/// The lowest ratio experimentally landed on this card (0x1199 = 0.0687,
/// envelope probe; clock clamped to the 884 MHz XBAR floor — no hang).
pub const TOPRELS_MIN_TESTED_RAW: u32 = 0x1199;

impl SetSubdomainFreqRatio {
    /// Effective relation index: explicit --index wins; else resolve
    /// (src, dst) via the GetInfo relation table (first match).
    pub fn slot(&self, gpu: &Gpu) -> Result<usize, Error> {
        if let Some(idx) = self.index {
            return Ok(idx);
        }
        resolve_toprels_relation(gpu, self.src, self.dst)?.ok_or_else(|| {
            Error::Custom(format!(
                "no TopRels relation matches src={} dst={} — see get-subdomain-freq-ratio --table",
                self.src, self.dst
            ))
        })
    }
}

impl GpuOperation for SetSubdomainFreqRatio {
    type Output = Option<u32>; // landed raw; None = not retained

    fn kind(&self) -> OperationKind {
        OperationKind::SetSubdomainFreqRatio
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        // HARD gate 1 — zero ratio hangs the GPU (clock-tree div-by-zero
        // class failure; live-confirmed by the operator).
        let gpu = target.nvapi()?;
        let ratio = if (self.ratio - 0.9).abs() < f64::EPSILON {
            0xE660
        } else {
            (self.ratio * 65536.0).round() as u32
        };
        if ratio == 0 {
            return Err(Error::Custom(
                "zero ratio hangs the GPU — refusing unconditionally".into(),
            ));
        }

        // HARD gate 2 — non-carrier edge (GetInfo payload 0 or 1 = edge
        // marker without a ratio carrier): writes there hang the GPU
        // (operator-confirmed on the sibling slots).
        let slot = self.slot(gpu)?;
        let carrier = gpu.top_rels_default_ratio_at(slot).map_err(Error::from)?;
        if carrier.unwrap_or(0) <= 1 {
            return Err(Error::Custom(format!(
                "TopRels relation {slot} carries no ratio (GetInfo payload {}) — write face not applicable",
                carrier.unwrap_or(0)
            )));
        }

        // SOFT gate 1 — un-enabled ratio arm: the relation carries a default
        // but its live control record reads 0. Writing a dormant arm is
        // untested enable territory — --force required.
        let live = gpu.top_rels_ratio_at(slot).map_err(Error::from)?;
        if live.unwrap_or(0) == 0 && !self.force {
            return Err(Error::Custom(format!(
                "TopRels relation {slot} ratio arm is not enabled (live record = 0) — pass --force to write it"
            )));
        }

        // SOFT gate 2 — below the lowest experimentally-landed ratio: --force
        // overrides (values 0x1..0x1198 are untested territory).
        if ratio < TOPRELS_MIN_TESTED_RAW && !self.force {
            return Err(Error::Custom(format!(
                "ratio {ratio:#x} is below the lowest tested landing (0x1199) — pass --force to override"
            )));
        }

        gpu.set_top_rels_ratio_at(slot, ratio).map_err(Error::from)
    }
}

/// Full TopRels relation table (GetInfo): index, src, dst, dir, default
/// payload, and the LIVE GetControl ratio per populated relation. GB10's
/// live ratios are rows 3-6; on 50-series the regime-variant slots 10-13
/// carry non-zero live records, while only slot 0 is engine-tracked.
/// Windows 621.40 Ada returns 11 rows (0..10) with payload 0 and live
/// control dwords 0 (no ratio carrier).
/// One TopRels relation row: (index, src, dst, dir, default payload, live
/// control ratio).
pub type TopRelsRelationRow = (usize, u32, u32, u32, u32, Option<u32>);

#[derive(Clone, Copy, Debug)]
pub struct QueryTopRelsRelations;

impl GpuOperation for QueryTopRelsRelations {
    type Output = Vec<TopRelsRelationRow>;

    fn kind(&self) -> OperationKind {
        OperationKind::QuerySubdomainFreqRatioSlot
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        let relations = gpu.top_rels_relations().map_err(Error::from)?;
        Ok(relations
            .into_iter()
            .map(|(idx, src, dst, dir, payload)| {
                let live = gpu.top_rels_ratio_at(idx).unwrap_or(None);
                (idx, src, dst, dir, payload, live)
            })
            .collect())
    }
}

/// Reset one TopRels control slot to the DRIVER-REPORTED default (GetInfo
/// relation payload for that slot — not a hard-coded constant). An
/// un-enabled ratio arm (live control record = 0) is refused unless
/// `force` — restoring a default onto a dormant arm is still an
/// untested enable write.
#[derive(Clone, Copy, Debug)]
pub struct ResetSubdomainFreqRatio {
    pub src: u32,
    pub dst: u32,
    pub index: Option<usize>,
    pub force: bool,
}

impl ResetSubdomainFreqRatio {
    fn slot(&self, gpu: &Gpu) -> Result<usize, Error> {
        if let Some(idx) = self.index {
            return Ok(idx);
        }
        resolve_toprels_relation(gpu, self.src, self.dst)?
            .ok_or_else(|| Error::Custom("no matching TopRels relation".into()))
    }
}

impl GpuOperation for ResetSubdomainFreqRatio {
    type Output = Option<u32>;

    fn kind(&self) -> OperationKind {
        OperationKind::ResetSubdomainFreqRatio
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        let slot = self.slot(gpu)?;
        let Some(default) = gpu.top_rels_default_ratio_at(slot).map_err(Error::from)? else {
            return Ok(None);
        };
        if default <= 1 {
            // payload 0 = no carrier, 1 = bare edge marker (40-series/Ada
            // shape): there is no ratio default to restore on this edge
            return Ok(None);
        }
        // Un-enabled arm: the live control record reads 0. Writing the
        // default onto a dormant arm is an enable write — --force only.
        let live = gpu.top_rels_ratio_at(slot).map_err(Error::from)?;
        if live.unwrap_or(0) == 0 && !self.force {
            return Err(Error::Custom(format!(
                "TopRels relation {slot} ratio arm is not enabled (live record = 0) — pass --force to write it"
            )));
        }
        gpu.set_top_rels_ratio_at(slot, default)
            .map_err(Error::from)
    }
}

/// Profile applier: write ONE TopRels control slot verbatim (raw U16.16
/// ratio captured by the profile). Hard gates mirror
/// [`SetSubdomainFreqRatio`] (zero ratio and non-carrier edges hang the
/// GPU); the soft gates do not apply here — a profile apply is an
/// explicit restore of a captured state, guarded by backup-last +
/// rollback.
#[derive(Clone, Copy, Debug)]
pub struct SetTopRelsRatioSlotRaw {
    pub index: usize,
    pub ratio_raw: u32,
}

impl GpuOperation for SetTopRelsRatioSlotRaw {
    type Output = Option<u32>; // landed raw; None = not retained

    fn kind(&self) -> OperationKind {
        OperationKind::SetTopRelsRatioSlotRaw
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        if self.ratio_raw == 0 {
            return Err(Error::Custom(
                "zero TopRels ratio hangs the GPU - refusing unconditionally".into(),
            ));
        }
        let gpu = target.nvapi()?;
        let carrier = gpu
            .top_rels_default_ratio_at(self.index)
            .map_err(Error::from)?;
        if carrier.unwrap_or(0) <= 1 {
            return Err(Error::Custom(format!(
                "TopRels relation {} carries no ratio (GetInfo payload {}) - write face not applicable",
                self.index,
                carrier.unwrap_or(0)
            )));
        }
        gpu.set_top_rels_ratio_at(self.index, self.ratio_raw)
            .map_err(Error::from)
    }
}

/// Set a volt-rail to an ABSOLUTE target voltage by deriving the required µV
/// offset from the live control/status snapshot. Convenience wrapper around
/// the melonVolt offset SET (see `reverse/melonvolt/ANALYSIS.md`) for
/// GUI/TUI sliders that think in absolute volts, not offsets.
///
/// Derivation (the offset is relative to the factory/default wall):
///   - `control` entry `.values[0]` = the offset currently applied (µV)
///   - `status` entry `.values[1]` = the target wall the driver holds (µV) —
///     the wall *including* the current offset, before the VRM/vBIOS clamp.
///     Status entries are matched by `rail_bit` only: the entry type is a
///     per-rail protocol tag (GB10/50-series Xbar status = 3) with the same
///     six-value layout as a type-1 core entry
///   - `base_wall = target_wall − current_offset` recovers the factory wall
///   - `offset = target_uV − base_wall` is what gets written
///
/// Because the initial offset is unknown to a caller that thinks in
/// absolute volts, this read-compute-write happens inside one operation so
/// the snapshot is consistent. The driver still clamps the effective wall
/// (status index 4) to `min(target, vbios_wall, vrm_max_wall)` on its own —
/// a target past the ceiling is not dangerous, it just caps out there.
#[derive(Clone, Copy, Debug)]
#[allow(non_snake_case)] // uV suffix matches the nvapi-rs field naming
pub struct SetNvapiVoltRailTarget {
    /// rail bit within the mask (RTX 5090 MSVDD = 1)
    pub rail_bit: u32,
    /// absolute target voltage in µV (e.g. 1150000 = 1.15V). Passed through
    /// after offset derivation — the driver clamps the effective wall itself.
    pub target_uV: i32,
    /// refuse to write unless the control entry's current type equals this
    /// (melonVolt requires 3 on 5090 MSVDD); `None` = no type check
    pub expected_type: Option<u32>,
}

impl GpuOperation for SetNvapiVoltRailTarget {
    type Output = Option<NvapiVoltRailTargetApplied>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiVoltRailTarget
    }

    #[allow(non_snake_case)] // uV-suffixed locals match the nvapi-rs field naming
    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        let rails = gpu.volt_rails().map_err(Error::from)?;
        let Some(rails) = rails else {
            return Ok(None);
        };
        let ctrl = rails
            .control
            .iter()
            .find(|e| e.rail_bit == self.rail_bit)
            .ok_or_else(|| {
                Error::Custom(format!(
                    "rail bit {} not present (mask 0x{:08X})",
                    self.rail_bit, rails.rail_mask
                ))
            })?;
        if let Some(expected) = self.expected_type
            && ctrl.entry_type != expected
        {
            return Err(Error::Custom(format!(
                "rail {} entry type {} != expected {expected} — refusing to write \
                 (type semantics differ per platform; override with a different \
                 --expect-type if you know better)",
                self.rail_bit, ctrl.entry_type
            )));
        }
        // The offset the driver currently holds for this rail (control entry
        // payload index 0).
        let previous_offset_uV = ctrl.values[0];
        // The target wall the driver currently holds (status entry for this
        // rail, payload index 1). This is the wall *including* the current
        // offset, before the VRM/vBIOS clamp — see sys status_values doc.
        // Matched by rail_bit only: the entry type is a per-rail protocol
        // tag (GB10/50-series Xbar status = 3), not a layout marker.
        let target_wall_uV = rails
            .status
            .iter()
            .find(|e| e.rail_bit == self.rail_bit)
            .and_then(|e| e.values.get(1).copied())
            .unwrap_or(0);
        if target_wall_uV == 0 {
            // The dGPU is likely asleep/idle and hasn't populated status, so
            // the base wall can't be recovered and the derived offset would
            // be garbage. The run() pre-wake should normally keep it awake,
            // but a status value of 0 means the driver hasn't reported one.
            return Err(Error::Custom(format!(
                "rail {} status target wall is 0 — the dGPU may be idle/asleep; \
                 apply a load and retry (cannot derive base wall from an empty \
                 status)",
                self.rail_bit
            )));
        }
        // Recover the factory/default wall by removing the current offset
        // from the target wall (target_wall = base + offset).
        let base_wall_uV = target_wall_uV - previous_offset_uV;
        let offset_uV = self.target_uV - base_wall_uV;
        let applied_uV = volt_rail_write_retained(
            gpu,
            "volt-rail target write",
            gpu.set_volt_rail_value(self.rail_bit, offset_uV),
        )?;
        // Read back the status entry for this rail to surface the effective
        // wall the driver actually put in force (clamped to VRM/vBIOS max).
        // The driver may not have refreshed status immediately after SET; a 0
        // here means "no status entry / not yet updated" — re-run
        // get-volt-rails to confirm.
        #[allow(non_snake_case)]
        let effective_wall_uV = gpu
            .volt_rails()
            .map_err(Error::from)?
            .and_then(|r| {
                r.status
                    .iter()
                    .find(|e| e.rail_bit == self.rail_bit)
                    .and_then(|e| e.values.get(4).copied())
            })
            .unwrap_or(0);
        Ok(Some(NvapiVoltRailTargetApplied {
            rail_bit: self.rail_bit,
            target_uV: self.target_uV,
            base_wall_uV,
            offset_uV,
            previous_offset_uV,
            applied_uV,
            effective_wall_uV,
        }))
    }
}

/// Result of a successful absolute-target volt-rail write.
#[derive(Clone, Copy, Debug)]
#[allow(non_snake_case)] // uV suffix matches the nvapi-rs field naming
pub struct NvapiVoltRailTargetApplied {
    pub rail_bit: u32,
    /// absolute target requested (µV)
    pub target_uV: i32,
    /// derived factory/default wall = target_wall − previous offset (µV)
    pub base_wall_uV: i32,
    /// derived offset actually written (µV) = target − base_wall
    pub offset_uV: i32,
    /// offset that was in effect before the write (µV)
    pub previous_offset_uV: i32,
    /// offset the driver retained (== offset_uV unless clamped)
    pub applied_uV: i32,
    /// effective wall after SET, read back from the status entry's index 4.
    /// The driver clamps this to `min(target, vbios_wall, vrm_max_wall)`, so
    /// it may be below the requested target. 0 = no status entry /
    /// driver hasn't refreshed yet (re-run get-volt-rails).
    pub effective_wall_uV: i32,
}

/// Query the controllable clock-domain block (private ClockClient
/// GetControl, RM 0x2080901b). The Blackwell XBar family
/// (reverse/melonvolt/xbar.txt). Returns `None` where the driver doesn't
/// expose the private interface.
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiClkDomains;

impl GpuOperation for QueryNvapiClkDomains {
    type Output = Option<::nvapi::ClockDomainControl>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiClkDomains
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target.nvapi()?.clk_domains_control().map_err(Error::from)
    }
}

/// Runtime ClkDomains slot resolution result (xOCD annotation).
#[derive(Clone, Copy, Debug)]
pub struct ClkDomainFieldSlotsInfo {
    pub bit: u32,
    /// Runtime record type byte (0x0F = Blackwell-family semantics).
    pub entry_type: u8,
    /// VALUES[] slot for signed kHz frequency offset under the normal
    /// (privateId != 0) routed layout; None when not addressable in VALUES[].
    pub freq_slot: Option<usize>,
    /// VALUES[] slot for µV voltage demand under the normal routed layout.
    pub volt_slot: usize,
    /// Where the mapping came from (`clk_domain_field_slots` or the V1
    /// record-type fallback).
    pub source: &'static str,
    /// privateId == 0 variant slots (never auto-detected).
    pub freq_slot_private_id_zero: Option<usize>,
    pub volt_slot_private_id_zero: Option<usize>,
    /// Always false: resolving privateId requires the 0x57B5A5DF routing
    /// table; callers must report the ambiguity or take an explicit slot.
    pub private_id_zero_auto_detected: bool,
    /// Human-readable caveat describing the assumed routed map.
    pub ambiguity_note: Option<&'static str>,
}

/// Resolve one ClkDomains record's runtime type and xOCD semantic slot pair
/// (type 0x0F → freq=VALUES[2], volt=VALUES[4]; other types → 0/1). The
/// privateId==0 shifted map is reported alongside but not auto-detected.
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiClkDomainFieldSlots {
    pub domain_bit: u32,
}

impl GpuOperation for QueryNvapiClkDomainFieldSlots {
    type Output = Option<ClkDomainFieldSlotsInfo>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiClkDomainFieldSlots
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        let control = gpu.clk_domains_control().map_err(Error::from)?;
        let Some(control) = control else {
            return Ok(None);
        };
        let control_type = control
            .entries
            .iter()
            .find(|e| e.bit == self.domain_bit)
            .map(|e| e.entry_type);
        let Some(control_type) = control_type else {
            return Ok(None);
        };
        let (entry_type, freq_slot, volt_slot, pid0_freq, pid0_volt, source) =
            match gpu.inner().clk_domain_field_slots_info(self.domain_bit) {
                Ok(info) => (
                    info.record_type,
                    info.freq_slot,
                    info.volt_slot,
                    info.freq_slot_private_id_zero,
                    info.volt_slot_private_id_zero,
                    "clk_domain_field_slots",
                ),
                Err(::nvapi::Error::Nvapi(ne))
                    if matches!(
                        ne.status,
                        ::nvapi::Status::NotSupported
                            | ::nvapi::Status::NoImplementation
                            | ::nvapi::Status::IncompatibleStructVersion
                    ) =>
                {
                    // V1/legacy fallback uses the control record type. V1
                    // writes offset via its own fixed field, but the semantic
                    // labels still need a slot pair for value parsing.
                    let (f, v) = if control_type == 0x0F {
                        (Some(2), 4)
                    } else {
                        (Some(0), 1)
                    };
                    let (pf, pv) = if control_type == 0x0F {
                        (Some(1), Some(3))
                    } else {
                        (None, Some(0))
                    };
                    (control_type, f, v, pf, pv, "legacy-v1-record-type-fallback")
                }
                Err(::nvapi::Error::ArgumentRange(_)) => return Ok(None),
                Err(e) => return Err(Error::from(e)),
            };
        let blackwell = entry_type == 0x0F;
        let ambiguity_note = if blackwell {
            "slots resolved from runtime record type 0x0F under the normal route (privateId!=0): freq=VALUES[2], volt=VALUES[4]. The privateId==0 GPC-class layout uses freq=VALUES[1], volt=VALUES[3] and is NOT auto-detected — pass --slot N to target a raw dword explicitly"
        } else {
            "slots resolved from runtime record type (non-0x0F) under the normal route (privateId!=0): freq=VALUES[0], volt=VALUES[1]. A privateId==0 layout moves freq to rec+264 (before VALUES[], not addressable via --slot) and volt to VALUES[0] and is NOT auto-detected — pass --slot N only if the layout was verified"
        };
        Ok(Some(ClkDomainFieldSlotsInfo {
            bit: self.domain_bit,
            entry_type,
            freq_slot,
            volt_slot,
            source,
            freq_slot_private_id_zero: pid0_freq,
            volt_slot_private_id_zero: pid0_volt,
            private_id_zero_auto_detected: false,
            ambiguity_note: Some(ambiguity_note),
        }))
    }
}

/// Detailed single-domain measure (private MEASURE_FREQ) — frequency plus
/// the second sample's raw {counter, timestamp, extra} and the accepted
/// protocol form (V1 0x10020 / V2 0x20020).
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiClkDomainFreqDetail {
    pub domain_bit: u32,
}

impl GpuOperation for QueryNvapiClkDomainFreqDetail {
    type Output = Option<::nvapi::ClockDomainFreqDetail>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiClkDomainFreqDetail
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .clk_domain_freq_detail(self.domain_bit)
            .map_err(Error::from)
    }
}

/// Write one V/F curve point via the private ClockClient V/F-POINTS
/// SetControl (ID 0xFEC00D04). DANGEROUS: snapshots the full control block,
/// patches one record (mode 0 freq-offset / mode 1 reverse-volt), SETs, readbacks,
/// restores on mismatch. `bank` 0 = V/F curve points, 1 = pstate-class;
/// `idx` 0..2048.
#[derive(Clone, Copy, Debug)]
pub struct SetNvapiVfpPointPrivate {
    pub bank: usize,
    pub idx: usize,
    pub freq_mode: bool,
    pub value: u32,
}

impl GpuOperation for SetNvapiVfpPointPrivate {
    type Output = Option<u32>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiVfpPointPrivate
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .set_vfp_point_private(self.bank, self.idx, self.freq_mode, self.value)
            .map_err(Error::from)
    }
}

/// Write a RANGE of V/F curve points with the same delta via the
/// private V/F-POINTS SetControl (ID 0xFEC00D04). Single RMW cycle.
#[derive(Clone, Copy, Debug)]
pub struct SetNvapiVfpRangePrivate {
    pub bank: usize,
    pub start: usize,
    pub end: usize,
    pub delta_mhz: i16,
}

impl GpuOperation for SetNvapiVfpRangePrivate {
    type Output = Option<()>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiVfpRangePrivate
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .set_vfp_range_private(self.bank, self.start, self.end, self.delta_mhz)
            .map_err(Error::from)
    }
}

/// Per-point variant of [`SetNvapiVfpRangePrivate`]: writes a DIFFERENT raw
/// mode-1 value to each point in `[start, end]` in a single RMW cycle.
/// `deltas.len()` must equal `end - start + 1`. Used by the CLI
/// `--raw-converted` path which translates one MHz target through each
/// point's own g(def) prior.
#[derive(Clone, Debug)]
pub struct SetNvapiVfpRangePerPointPrivate {
    pub bank: usize,
    pub start: usize,
    pub end: usize,
    pub deltas: Vec<i16>,
}

impl GpuOperation for SetNvapiVfpRangePerPointPrivate {
    type Output = Option<()>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiVfpRangePrivate
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .set_vfp_range_per_point_private(self.bank, self.start, self.end, &self.deltas)
            .map_err(Error::from)
    }
}

/// Reset every present V/F curve point on `bank` to default by clearing its
/// mode-0 (absolute kHz) override via the private V/F-POINTS SetControl
/// (ID 0xFEC00D04) in a single RMW cycle. Unlike `ResetPublicVftableOffset` /
/// `CoreResetVfp` (which route through the pstate20 or public Client
/// VfPoints families and cannot reach private mode-0 state), this writes
/// the same private SetControl that `SetNvapiVfpPointPrivate` uses.
/// Returns `Some(count)` of points written, or `None` where the family
/// is absent.
#[derive(Clone, Copy, Debug)]
pub struct ResetNvapiVfpPrivate {
    pub bank: usize,
    /// clear only points currently in this mode (0 = absolute kHz,
    /// 1 = raw delta); None clears both
    pub only_mode: Option<u8>,
}

impl GpuOperation for ResetNvapiVfpPrivate {
    type Output = Option<usize>;

    fn kind(&self) -> OperationKind {
        OperationKind::ResetNvapiVfpPrivate
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .reset_vfp_private(self.bank, self.only_mode.map(u32::from))
            .map_err(Error::from)
    }
}

// ---------------------------------------------------------------------------
// OC-gap wraps (2026-08-26 audit follow-up) — RE spec: docs/oc-gaps-re-spec.md
// ---------------------------------------------------------------------------

// NOTE (2026-08-28): QueryNvapiPowerMizer withdrawn. GetPowerMizerInfo
// (0x76BFA16B) is NOT a readback — elevated SET experiment (mode=6, both
// sources, rc=0) leaves the GET at its boot-time constant 7, and neither the
// NVCP power dropdown nor AC/DC transitions move it. The GET reports a
// constant; SetPowerMizerInfo (0x50016C78) has no runtime effect. Full
// evidence: docs/reverse-engineering/nvapi/power-mizer-corevolt-pmgr-semantics.md
// (probe: build/probe_pmizer.ps1).
// NOTE (2026-08-26): QueryNvapiDynamicBoost withdrawn. 0xC80068A1 reads the
// PCF controller table's platform status bytes (rec[+60]/rec[+61]), NOT the
// PPAB enable written by 0x1504FC3D — live-probed both bytes = 2 with PPAB
// enforcing (see nvapi-rs examples/probe_pcf_dynamic_boost.rs). The nvapi-rs
// layer keeps the wrap; re-expose only when a true readback is identified.

/// Core-voltage control-object GET (0xA91F88EB, escape 0x07000045) — half
/// of the RMW pair with [`SetNvapiCoreVoltageControl`]. Distinct SET path
/// from the VoltVoltRails µV-offset family.
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiCoreVoltageControl;

impl GpuOperation for QueryNvapiCoreVoltageControl {
    type Output = Option<u32>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiCoreVoltageControl
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target.nvapi()?.core_voltage_control().map_err(Error::from)
    }
}

/// Core-voltage control SET (0xDC2BD4A6, escape 0x07000044). A third
/// voltage write path (distinct from VoltVoltRails offset and
/// ClientVoltRails percent). Elevation-gated (-104 without admin).
#[derive(Clone, Copy, Debug)]
pub struct SetNvapiCoreVoltageControl {
    pub value: u32,
}

impl GpuOperation for SetNvapiCoreVoltageControl {
    type Output = Option<()>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiCoreVoltageControl
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .set_core_voltage_control(self.value)
            .map_err(Error::from)
    }
}

/// PMGR voltage-request arbiter GET (0x717648FD, escape 0x0700019F, v2
/// struct 0x20030). Calls the FFI directly instead of the hi-layer wrapper:
/// the wrapper collapses NVAPI_NOT_SUPPORTED (-104) and
/// NVAPI_NO_IMPLEMENTATION (-3) into the same `None`, hiding *why* the
/// surface is absent — live-probed, consumer SKUs return -104 because the
/// kernel-side method is not registered there at all (see
/// docs/reverse-engineering/nvapi/power-mizer-corevolt-pmgr-semantics.md).
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiPmgrVoltageArbiter;

/// Probe outcome: the 11 raw arbiter dwords, or the raw NVAPI status code
/// that rejected the call.
#[derive(Clone, Copy, Debug)]
pub enum PmgrArbiterProbe {
    Values([u32; 11]),
    Unsupported { status_code: i32 },
}

/// Compact name for a raw NVAPI status code ("NotSupported", "Error", …),
/// `UNKNOWN` outside the known enum range.
pub fn nvapi_status_name(code: i32) -> String {
    match ::nvapi::sys::Status::from_raw(code) {
        Ok(status) => format!("{status:?}"),
        Err(_) => "UNKNOWN".to_string(),
    }
}

impl GpuOperation for QueryNvapiPmgrVoltageArbiter {
    type Output = PmgrArbiterProbe;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiPmgrVoltageArbiter
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        match target.nvapi()?.inner().pmgr_voltage_arbiter() {
            Ok(values) => Ok(PmgrArbiterProbe::Values(values)),
            Err(e) => Ok(PmgrArbiterProbe::Unsupported {
                status_code: e.raw_status.unwrap_or_else(|| e.status.raw()),
            }),
        }
    }
}

/// PMGR voltage-request arbiter SET (0x9C4BB8D0). Elevation-gated. Prefer
/// GET → patch → SET (raw dwords, semantics not yet calibrated).
#[derive(Clone, Copy, Debug)]
pub struct SetNvapiPmgrVoltageArbiter {
    pub values: [u32; 11],
}

impl GpuOperation for SetNvapiPmgrVoltageArbiter {
    type Output = Option<()>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiPmgrVoltageArbiter
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .set_pmgr_voltage_arbiter(&self.values)
            .map_err(Error::from)
    }
}

/// Rated-TDP readback trio (0xED2BEA09 / 0x87BD35EF / 0xFCBDF642). Returns
/// `(control_mode, info_capabilities, status_raw[10])`.
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiRatedTdp;

impl GpuOperation for QueryNvapiRatedTdp {
    type Output = Option<(u32, u8, [u32; 10])>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiRatedTdp
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target.nvapi()?.rated_tdp_readback().map_err(Error::from)
    }
}

/// Background OC-scanner enable/disable (0x06DC7CE8, 72B struct 0x10048
/// with the validated 9-byte feature GUID).
#[derive(Clone, Copy, Debug)]
pub struct SetNvapiBackgroundOcScanner {
    pub enable: bool,
}

impl GpuOperation for SetNvapiBackgroundOcScanner {
    type Output = Option<()>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiBackgroundOcScanner
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .oem_oc_scanner_set_background(self.enable)
            .map_err(Error::from)
    }
}

/// Query the last INCOMPLETE OC-scanner run's partial results
/// (0xBE371D0A). `Ok(Some(()))` = call accepted (status-code semantics,
/// like `OemOcScannerStatus`).
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiOcScannerIncomplete;

impl GpuOperation for QueryNvapiOcScannerIncomplete {
    type Output = Option<()>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiOcScannerIncomplete
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .oem_oc_scanner_incomplete_results()
            .map_err(Error::from)
    }
}

/// Temperature-simulation GET (`NvAPI_GPU_GetThermalSimulationMode`) —
/// readback `(enable, temperature_celsius)` of the thermal-sim trio.
/// Gated by the driver's Secured-Overrides "Temp faking allowed" flag.
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiThermalSim;

impl GpuOperation for QueryNvapiThermalSim {
    type Output = Option<(bool, i32)>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiThermalSim
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target.nvapi()?.temp_sim().map_err(Error::from)
    }
}

/// Temperature-simulation SET (Extended → basic fallback): fake the GPU
/// temperature the driver sees. DANGEROUS research tool; requires the
/// Secured-Overrides gate.
#[derive(Clone, Copy, Debug)]
pub struct SetNvapiThermalSim {
    pub temperature_c: i32,
}

impl GpuOperation for SetNvapiThermalSim {
    type Output = Option<()>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiThermalSim
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .set_temp_sim(self.temperature_c)
            .map_err(Error::from)
    }
}

/// Temperature-simulation disable (restore the real sensor reading).
#[derive(Clone, Copy, Debug)]
pub struct DisableNvapiThermalSim;

impl GpuOperation for DisableNvapiThermalSim {
    type Output = Option<()>;

    fn kind(&self) -> OperationKind {
        OperationKind::DisableNvapiThermalSim
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target.nvapi()?.disable_temp_sim().map_err(Error::from)
    }
}

// NOTE (2026-08-26): the PerfVfeEqu/PerfVfeVar ×4 query operations were
// deliberately withdrawn from core/CLI/Python — the surface is not yet
// calibrated enough to expose to users (equ-control records are
// variable-length and remain raw). The nvapi-rs layer keeps the full
// wrap + tests; re-expose here only after per-type field decoding lands.

/// Translate a ClkDomains GET_CONTROL record bit into the MEASURE_FREQ
/// domain-index universe used by [`QueryNvapiClkDomainFreqDirect`] and
/// [`QueryNvapiClkDomainFreqsBatch`].
///
/// The ClkDomains records and the MEASURE_FREQ domains use different bit
/// tables: record 2=Mem, 3=Sys, 4=Hub, 5=Msd, 7=Disp, 8=PcieGen, 9=Host,
/// while measure is 2=Sys, 3=Hub, 4=M, 5=Host, 6=Disp, 21=Msd. Feeding record
/// bits straight into measure mis-maps every domain after GPC/XBAR and asks
/// for Hotclk/Pclk0/Pclk1 instead of Disp/Host. `None` = no census mapping:
/// 6 is unattributed, 8 is FreqsEnum-only, and 5 (Msd, measure slot 21) is
/// skipped because its measure slot is only certified on 40/50-series parts.
pub fn clk_domain_record_bit_to_measure_domain(bit: u32) -> Option<u32> {
    match bit {
        0 => Some(0), // Gpc
        1 => Some(1), // Xbar
        2 => Some(4), // Mem → M
        3 => Some(2), // Sys
        4 => Some(3), // Hub
        7 => Some(6), // Disp
        9 => Some(5), // Host
        _ => None,
    }
}

/// Measure physical clocks for a set of domains: safe direct one-call
/// MEASURE_FREQ first (0x527FC458, RM 0x20809006), then per-domain V1/V2
/// counter fallback where permitted. The multi-entry V3 counter batch
/// (magic 0x30178) is intentionally not called: its handler has no arch gate,
/// passes raw per-entry domains to RM 0x20809018 and is tied to RM stalls/TDRs
/// (Windows 621.40 Ada rejects domains >=3 and poisons in-process measures).
#[derive(Clone, Debug)]
pub struct QueryNvapiClkDomainFreqsBatch {
    /// sequential domain indices (GPC=0, XBAR=1, SYS=2, MCLK=4, …)
    pub domains: Vec<u32>,
}

impl GpuOperation for QueryNvapiClkDomainFreqsBatch {
    type Output = Option<Vec<::nvapi::ClockDomainFreq>>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiClkDomainFreqsBatch
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        // V3 counter batch is disabled in nvapi-rs; the wrapper tries direct
        // MEASURE_FREQ first and uses per-domain V1/V2 counter fallback only
        // for non-GB10 domains direct cannot read.
        gpu.clk_domain_freqs_batch(&self.domains, false)
            .map_err(Error::from)
    }
}

/// Per-domain legal frequency enumeration (ClockClkDomainFreqsEnum
/// ID 0x40BDDB36, MHz). Selector = the ClkDomains READ-universe domain
/// id (cross-certified: 0=Gpc 1=Xbar 2=M 3=Sys 4=Hub 5=Msd 7=Disp).
/// Few returned points = the domain's pstate-bin table; many = the full
/// legal range on the domain's minimum granularity (tracks applied OC).
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiClkDomainFreqsEnum {
    pub selector: u8,
}

impl GpuOperation for QueryNvapiClkDomainFreqsEnum {
    type Output = Option<::nvapi::ClkDomainFreqsEnum>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiClkDomainFreqsEnum
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .clk_domain_freqs_enum(self.selector)
            .map_err(Error::from)
    }
}

/// Query the private ClockClient V/F-POINTS read path (GetInfo 0x8895B510 →
/// GetStatus 0x7FEE9032, RM 0x20809061/0x20809062) — the article's per-domain
/// V/F curve family. Returns `None` where the driver doesn't expose the
/// private interface. Units live-calibrated vs the public GPC VFP curve
/// (see `::nvapi::ClkVfPointPrivate`).
#[derive(Clone, Copy, Debug, Default)]
pub struct QueryNvapiClkVfPoints {
    /// Attach the raw 488B GetStatus records (diagnostic slot-map dumps —
    /// ~64KB per 132-point table). The normal read leaves them empty.
    pub include_raw: bool,
}

impl From<bool> for QueryNvapiClkVfPoints {
    fn from(include_raw: bool) -> Self {
        Self { include_raw }
    }
}

impl GpuOperation for QueryNvapiClkVfPoints {
    type Output = Option<::nvapi::ClkVfPointsPrivate>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiClkVfPoints
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        let out = if self.include_raw {
            gpu.clk_vf_points_private_raw()
        } else {
            gpu.clk_vf_points_private()
        };
        out.map_err(Error::from)
    }
}

/// Read the private V/F-POINTS CONTROL override table (GetControl
/// 0xDA025C3E, masks seeded from GetInfo): per-point mode (0 = absolute
/// kHz offset / 1 = raw delta) + value — the direct readback of raw
/// control values written by `SetNvapiVfpPointPrivate` & friends. Returns
/// `None` where the driver doesn't expose the private interface.
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiClkVfControl;

impl GpuOperation for QueryNvapiClkVfControl {
    type Output = Option<::nvapi::ClkVfControlPrivate>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiClkVfControl
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .clk_vf_control_private()
            .map_err(Error::from)
    }
}

/// Read the full VBIOS image via `NvAPI_GPU_GetVbiosImage` (0xFC13EE11,
/// escape 0x0700003E). On legacy drivers (391.35) this escape succeeds where
/// the VFP-curve escape 0x0700004A is kernel-unimplemented, making this the
/// viable path to the V/F curve (BIT VoltageTable) on old GPUs.
#[derive(Clone, Copy, Debug)]
pub struct QueryVbiosImage;

impl GpuOperation for QueryVbiosImage {
    type Output = VbiosImageReadout;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryVbiosImage
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let image = target
            .nvapi()?
            .vbios_image_detailed()
            .map_err(Error::from)?;
        let checksums_ok = image.validation.checksums_ok;
        let mut warnings = Vec::new();
        if !checksums_ok {
            warnings.push(
                "live VBIOS image checksum mismatch (active romOverride fragments can alter patched bytes); returning image with checksums_ok=false"
                    .to_string(),
            );
        }
        Ok(VbiosImageReadout {
            bytes: image.bytes,
            image_len: image.image_len,
            cap: image.cap,
            requested_cap: image.requested_cap,
            driver_capped: image.driver_capped,
            checksums_ok,
            warnings,
        })
    }
}

/// Read the VBIOS version string (e.g. "70.08.0F.00.05") via
/// `NvAPI_GPU_GetVbiosVersionString` — the brief companion to
/// [`QueryVbiosImage`].
#[derive(Clone, Copy, Debug)]
pub struct QueryVbiosVersion;

impl GpuOperation for QueryVbiosVersion {
    type Output = String;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryVbiosVersion
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target.nvapi()?.vbios_version_string().map_err(Error::from)
    }
}

/// Read the VBIOS security info block via `NvAPI_GPU_GetVbiosSecurityInfo`
/// (0x8d3ac6b9, stamps 0x1000C/0x21010/0x31014). Returns the V1-compatible
/// flags/status/mode/date fields plus, when V2/V3 succeeds, the second date,
/// RM slot-1 `escDataOEMInfo` string, and V3 trailing words.
#[derive(Clone, Copy, Debug)]
pub struct QueryVbiosSecurityInfo;

impl GpuOperation for QueryVbiosSecurityInfo {
    type Output = super::result::VbiosSecurityInfo;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryVbiosSecurityInfo
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let info = target
            .nvapi()?
            .vbios_security_info_ex()
            .map_err(Error::from)?;
        Ok(match info {
            ::nvapi::VbiosSecurityInfoEx::V1(info) => super::result::VbiosSecurityInfo {
                flags: info.flags,
                status: info.status,
                mode: info.mode,
                day: info.day,
                month: info.month,
                year: info.year,
                layout_version: 1,
                ..Default::default()
            },
            ::nvapi::VbiosSecurityInfoEx::V2(info) => super::result::VbiosSecurityInfo {
                flags: info.flags,
                status: info.status,
                mode: info.mode,
                day: info.day,
                month: info.month,
                year: info.year,
                layout_version: 2,
                second_day: Some(info.second_day),
                second_month: Some(info.second_month),
                second_year: Some(info.second_year),
                esc_data_oem_info: Some(info.esc_data_oem_info),
                ..Default::default()
            },
            ::nvapi::VbiosSecurityInfoEx::V3(info) => super::result::VbiosSecurityInfo {
                flags: info.flags,
                status: info.status,
                mode: info.mode,
                day: info.day,
                month: info.month,
                year: info.year,
                layout_version: 3,
                second_day: Some(info.second_day),
                second_month: Some(info.second_month),
                second_year: Some(info.second_year),
                esc_data_oem_info: Some(info.esc_data_oem_info),
                subcmd11_low16: Some(info.subcmd11_low16),
                aux_24_word: Some(info.aux_24_word),
            },
        })
    }
}

/// Read neutral VBIOS OEM strings via `NvAPI_GPU_GetVbiosOemInfo`
/// (0xBCA92AD5, exact stamp 0x100C4). Exposes only the three neutral
/// short-string slots (slot0/slot2/slot3).
#[derive(Clone, Copy, Debug)]
pub struct QueryVbiosOemInfo;

impl GpuOperation for QueryVbiosOemInfo {
    type Output = super::result::VbiosOemInfo;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryVbiosOemInfo
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let info = target.nvapi()?.vbios_oem_info().map_err(Error::from)?;
        Ok(super::result::VbiosOemInfo {
            slot0: info.slot0,
            slot2: info.slot2,
            slot3: info.slot3,
        })
    }
}

/// Read the private `BIOS_GET_INFO` index-6 MXM version dword via
/// `NvAPI_GPU_GetVbiosMxmVersion` (0xE1D5DABA, no stamp). Values and units
/// are unproven; `0` does not prove a non-MXM board.
#[derive(Clone, Copy, Debug)]
pub struct QueryVbiosMxmVersion;

impl GpuOperation for QueryVbiosMxmVersion {
    type Output = u32;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryVbiosMxmVersion
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target.nvapi()?.vbios_mxm_version().map_err(Error::from)
    }
}

/// Read the human-readable VBIOS status via
/// `NvAPI_GPU_GetVbiosStatusString` (0x8011c22c). State-dependent text —
/// don't parse; compare across cards/states.
#[derive(Clone, Copy, Debug)]
pub struct QueryVbiosStatusString;

impl GpuOperation for QueryVbiosStatusString {
    type Output = String;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryVbiosStatusString
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target.nvapi()?.vbios_status_string().map_err(Error::from)
    }
}

/// Measure one clock-domain's physical clock (private ClockClient
/// counter-based MEASURE_FREQ, RM 0x20809018, ID 0xFB8F61EC) via two-sample
/// Δcounter/Δtimestamp. The direct one-call path is
/// [`QueryNvapiClkDomainFreqDirect`] (RM 0x20809006, ID 0x527FC458).
/// `domain_bit` is the sequential domain index (GPC=0, XBAR=1, SYS=2, MCLK=4).
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiClkDomainFreq {
    pub domain_bit: u32,
}

impl GpuOperation for QueryNvapiClkDomainFreq {
    type Output = Option<::nvapi::ClockDomainFreq>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiClkDomainFreq
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .clk_domain_freq(self.domain_bit)
            .map_err(Error::from)
    }
}

/// Direct physical clock for one domain — the green-curve MEASURE path
/// (ID 0x527FC458). One call returns `freq_khz` (no two-sample Δt + sleep).
/// `domain_bit`: GPC=0, XBAR=1, SYS=2, MCLK=4, HOST=5. `freq_khz == 0` when
/// the driver refuses / the domain isn't measurable through this interface.
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiClkDomainFreqDirect {
    pub domain_bit: u32,
}

impl GpuOperation for QueryNvapiClkDomainFreqDirect {
    type Output = Option<::nvapi::ClockDomainFreqDirect>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiClkDomainFreqDirect
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        // hi wrapper already folds NotSupported/NoImplementation → Ok(None).
        target
            .nvapi()?
            .clk_domain_freq_direct(self.domain_bit)
            .map_err(Error::from)
    }
}

/// Write a signed kHz offset into one clock-domain's control record (private
/// ClockClient SET_CONTROL, RM 0x2080d01c). DANGEROUS GPU clock write: the
/// operation snapshots the full GetControl block, version-gates (magic
/// 0x10964), patches a copy, SETs, readbacks, and restores on mismatch. If
/// `temporary`, the snapshot is restored before returning (the article's
/// reversible experiment recipe, xbar.txt:62-72).
///
/// No magnitude limit is enforced — the caller owns offset/range policy (the
/// article bounds XBAR ±60000 kHz on GB202). The driver may reject or clamp
/// the offset; the post-SET readback surfaces what was actually retained.
#[derive(Clone, Copy, Debug)]
#[allow(non_snake_case)] // kHz suffix matches the nvapi-rs field naming
pub struct SetNvapiClkDomainOffset {
    /// domain index / mask bit (XBAR=1)
    pub domain_bit: u32,
    /// signed kHz offset to write (0 = stock)
    pub offset_kHz: i32,
    /// which of the record's 8 value dwords to write (0-7). Identified
    /// semantics: slot 0 = the article's signed frequency offset (kHz);
    /// slot 1 = the V/F-curve horizontal voltage shift in µV (live
    /// V100/GV100 2026-09-01 — slides the whole curve along the voltage
    /// axis; a GPC slot1 shift breaks get-public-vftable readback). The
    /// rest are driver-opaque range/voltage terms
    pub slot: u32,
    /// if true, restore the pre-write snapshot before returning (safe
    /// experiment mode); if false, persist the offset
    pub temporary: bool,
}

impl GpuOperation for SetNvapiClkDomainOffset {
    type Output = Option<NvapiClkDomainOffsetApplied>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiClkDomainOffset
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        // guard BEFORE the previous-value lookup below indexes the record's
        // 8 value dwords — the medium layer checks too, but only after this
        let slot = self.slot as usize;
        if slot >= 8 {
            return Err(Error::Custom(
                "invalid slot: the clock-domain record has 8 value dwords (0-7)".to_string(),
            ));
        }
        let gpu = target.nvapi()?;
        // Capture the previous offset for the result, if the family is present.
        #[allow(non_snake_case)] // kHz suffix matches the nvapi-rs field naming
        let previous_kHz = gpu
            .clk_domains_control()
            .ok()
            .flatten()
            .and_then(|c| {
                c.entries
                    .iter()
                    .find(|e| e.bit == self.domain_bit)
                    .map(|e| e.values_kHz[slot])
            })
            .unwrap_or(0);
        let applied = gpu
            .set_clk_domain_offset(self.domain_bit, self.offset_kHz, self.slot, self.temporary)
            .map_err(Error::from)?;
        Ok(applied.map(|entry| NvapiClkDomainOffsetApplied {
            bit: entry.bit,
            entry_type: entry.entry_type,
            slot: self.slot,
            previous_kHz,
            applied_kHz: entry.values_kHz[slot],
            values_kHz: entry.values_kHz,
            temporary_restored: self.temporary,
        }))
    }
}

/// Result of a successful clock-domain offset write.
#[derive(Clone, Copy, Debug)]
#[allow(non_snake_case)] // kHz suffix matches the nvapi-rs field naming
pub struct NvapiClkDomainOffsetApplied {
    /// domain index / mask bit
    pub bit: u32,
    /// record type byte (0x0A on offset-capable domains)
    pub entry_type: u8,
    /// value-dword slot that was written (0-7)
    pub slot: u32,
    /// slot value in effect before the write (kHz, semantics per slot)
    pub previous_kHz: i32,
    /// slot value the driver retained (== requested unless rejected/clamped)
    pub applied_kHz: i32,
    /// the record's full 8 value dwords after the write (driver-opaque slots)
    pub values_kHz: [i32; 8],
    /// whether the pre-write snapshot was restored (temporary mode)
    pub temporary_restored: bool,
}

/// Set the ECC memory configuration (public `NvAPI_GPU_SetECCConfiguration`
/// 0x1CF639D9): `enable` turns ECC on/off, `immediately` applies the change
/// now instead of deferring it to the next reboot. The configuration is
/// stored in non-volatile memory either way — this is NOT a readback-style
/// SET; the post-write state comes from `GetECCConfigurationInfo`
/// (0x77A796F3), returned as the operation output when readable.
#[derive(Clone, Copy, Debug)]
pub struct SetNvapiEccConfiguration {
    /// desired ECC enable state
    pub enable: bool,
    /// apply immediately (NV_ECC_CONFIGURATION_IMMEDIATE) instead of
    /// persisting for the next reboot (DEFERRED)
    pub immediately: bool,
}

/// Result of a successful ECC configuration write: the NV-stored state
/// read back after the SET.
#[derive(Clone, Copy, Debug)]
pub struct NvapiEccConfigurationApplied {
    /// ECC enabled in the persistent configuration
    pub enabled: bool,
    /// factory default ECC configuration (static)
    pub enabled_by_default: bool,
}

impl GpuOperation for SetNvapiEccConfiguration {
    type Output = Option<NvapiEccConfigurationApplied>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiEccConfiguration
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        gpu.inner()
            .ecc_configure(self.enable, self.immediately)
            .map_err(Error::from)?;
        // readback from the NV-stored configuration; a GET failure after a
        // successful SET is surfaced as None, not an error
        let readback = gpu
            .inner()
            .ecc_configuration()
            .ok()
            .map(
                |(enabled, enabled_by_default)| NvapiEccConfigurationApplied {
                    enabled,
                    enabled_by_default,
                },
            );
        Ok(readback)
    }
}

/// Set the D-Notifier (D0-notify) limit to a D level (1..5). Maps the CLI
/// level to the signed driver code (-1=D1/Unlimited, 0..3=D2..D5) exactly as
/// the ref tool's `[GPUHandle::setDNotifyLimit]` switch does, then calls the raw
/// two-arg setter (NDA 0x48E0847D).
#[derive(Clone, Copy, Debug)]
pub struct SetNvapiDNotifier {
    /// D level, 1..5.
    pub level: u8,
}

impl SetNvapiDNotifier {
    /// Map D level (1..5) to the signed driver D-index code the setter takes.
    /// Returns `Err` for out-of-range levels.
    fn driver_index(level: u8) -> Result<i32, Error> {
        match level {
            1 => Ok(-1),
            2 => Ok(0),
            3 => Ok(1),
            4 => Ok(2),
            5 => Ok(3),
            _ => Err(Error::Custom(format!(
                "D-Notifier level must be 1..5 (D1-D5), got {level}"
            ))),
        }
    }
}

impl GpuOperation for SetNvapiDNotifier {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiDNotifier
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let didx = Self::driver_index(self.level)?;
        target.nvapi()?.set_dnotify_limit(didx).map_err(Error::from)
    }
}

/// Query the native P-State level table (the the ref tool `-pstate` GET listing) via
/// the private PerfPstatesGetInfo (NDA 0x7B30AE0D): present P-States with their
/// min/max clock for the given clock-domain (0=GPC/core by default; the ref tool
/// resolves the GPC index via 0x57B5A5DF). Returns `None` where the driver
/// doesn't expose the private interface. Clocks are converted kHz → MHz.
#[derive(Clone, Copy, Debug, Default)]
pub struct QueryNvapiPStateLevels {
    /// Clock-domain index (0=GPC/core default).
    pub domain: usize,
}

impl GpuOperation for QueryNvapiPStateLevels {
    type Output = Option<PStateLevelsInfo>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiPStateLevels
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        Ok(target
            .nvapi()?
            .pstate_levels_domain(self.domain)
            .map_err(Error::from)?
            .map(|r| PStateLevelsInfo {
                pstates: r
                    .pstates
                    .iter()
                    .map(|p| PStateLevelEntry {
                        pstate: p.pstate,
                        min_mhz: p.min_khz.map(|khz| khz as f64 / 1000.0),
                        max_mhz: p.max_khz.map(|khz| khz as f64 / 1000.0),
                    })
                    .collect(),
            }))
    }
}

/// Query the set of P-State numbers currently locked (via
/// PerfClientLimitsSetStatus 0x39442CFB), from the private
/// ClientPStateLimitStatus (NDA 0x9962C97C). Returns `None` where the driver
/// doesn't expose the private interface; an empty `Vec` means nothing locked.
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiPStateLockStatus;

impl GpuOperation for QueryNvapiPStateLockStatus {
    type Output = Option<NvapiPStateLockStatus>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiPStateLockStatus
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        Ok(target
            .nvapi()?
            .pstate_lock_status_detailed()
            .map_err(Error::from)?
            .map(|status| NvapiPStateLockStatus {
                locked_pstates: status.locked_pstates,
                entries: status
                    .entries
                    .into_iter()
                    .map(|e| NvapiPStateLockEntry {
                        entry_type: e.entry_type,
                        pstate: e.pstate,
                        locked: e.locked,
                    })
                    .collect(),
            }))
    }
}

/// Set the native NVAPI P-State lock (the the ref tool `-pstate:<index>` SETTER) via
/// PerfClientLimitsSetStatus (NDA 0x39442CFB). See [`NvapiPStateNativeLock`] for
/// the lock shapes (reset / pstate-only / pstate+frequency).
#[derive(Clone, Copy, Debug)]
pub struct SetNvapiPStateNative {
    pub lock: NvapiPStateNativeLock,
}

impl GpuOperation for SetNvapiPStateNative {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiPStateNative
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let lock = match self.lock {
            NvapiPStateNativeLock::Reset => ::nvapi::hi::PStateNativeLock::Reset,
            NvapiPStateNativeLock::PstateOnly { pstate } => {
                ::nvapi::hi::PStateNativeLock::PstateOnly { pstate }
            }
            NvapiPStateNativeLock::PstateAndFreq { pstate, freq_khz } => {
                ::nvapi::hi::PStateNativeLock::PstateAndFreq { pstate, freq_khz }
            }
        };
        target.nvapi()?.set_pstate_native(lock).map_err(Error::from)
    }
}

/// Set the GPU frequency perf-cap (the ref tool `-gpuclk:<MHz>` SETTER,
/// PerfLimitsSetStatus NDA 0x32CA4983). Clamps the perf max/min frequency to
/// a cap value — NOT an offset, NOT a P-state lock (see [`SetNvapiPStateNative`]).
/// `freq_khz` is MHz × 1000; `Reset` clears the cap (`-gpuclk:-1`).
#[derive(Clone, Copy, Debug)]
pub struct SetNvapiPerfFreqCap {
    pub cap: NvapiPerfFreqCap,
}

impl GpuOperation for SetNvapiPerfFreqCap {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiPerfFreqCap
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let cap = match self.cap {
            NvapiPerfFreqCap::Reset => ::nvapi::hi::PerfFreqCap::Reset,
            NvapiPerfFreqCap::Cap { max_khz, min_khz } => {
                ::nvapi::hi::PerfFreqCap::Cap { max_khz, min_khz }
            }
        };
        target.nvapi()?.set_perf_freq_cap(cap).map_err(Error::from)
    }
}

/// Toggle the overclocked-pstate unlock (EnableOverclockedPstates NDA
/// 0xB23B70EE, escape 0x070000BA). enable=true opens the extended/OC pstate
/// range — run BEFORE a SetPstates20 delta write so the delta can exceed the
/// stock VBIOS clamp (P100 pstate-delta-plane experiment entry).
#[derive(Clone, Copy, Debug)]
pub struct SetNvapiOverclockedPstates {
    pub enable: bool,
}

impl GpuOperation for SetNvapiOverclockedPstates {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiOverclockedPstates
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .enable_overclocked_pstates(self.enable)
            .map_err(Error::from)
    }
}

/// Read-only raw dump of the private pstates-2.0 delta table
/// (GetPstates20Private 0xC5DDF56E) — the frequency-ceiling "plane A"
/// storage. Returns header fields + the raw buffer.
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiPstates20Private {
    /// Version stamp: 81044 (base) or 146840 (extended tail).
    pub stamp: u32,
}

/// One clock slot of a private-pstates pstate block (raw table words; no
/// unit is asserted — the native delta unit is percent-of-domainMax per the
/// public-path marshalling but is unverified per SKU).
pub struct Pstates20PrivateClock {
    pub domain_id: u32,
    pub fmt: u32,
    pub enabled: bool,
    pub delta_raw: i32,
}

/// One pstate block of the private pstates table.
pub struct Pstates20PrivatePstate {
    pub pstate_id: u32,
    pub enabled: bool,
    pub clocks: Vec<Pstates20PrivateClock>,
}

/// Parsed header of the private pstates table (user layout, little-endian).
pub struct Pstates20PrivateDump {
    pub stamp: u32,
    pub caps_editable: bool,
    pub flags_raw: u32,
    pub num_pstates: u32,
    pub num_clocks: u32,
    pub num_voltages: u32,
    pub pstates: Vec<Pstates20PrivatePstate>,
    pub raw_len: usize,
}

fn parse_pstates20_private(buf: &[u8]) -> Pstates20PrivateDump {
    fn u32_at(b: &[u8], off: usize) -> u32 {
        u32::from_ne_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
    }
    let stamp = u32_at(buf, 0);
    let flags_raw = u32_at(buf, 4);
    let num_pstates = u32_at(buf, 8);
    let num_clocks = u32_at(buf, 12);
    let num_voltages = u32_at(buf, 16);
    let mut pstates = Vec::new();
    // 968-byte pstate block layout: 8-byte header + 16 x 44-byte clock
    // slots (+8..+712) + 8 x 32-byte voltage entries (+712..+968). Cap the
    // counts to the fixed layout so corrupted/adversarial headers cannot read
    // voltage or next-pstate bytes as clock slots.
    for i in 0..num_pstates.min(16) {
        let base = 20 + 968 * i as usize;
        if base + 968 > buf.len() {
            break;
        }
        let pstate_id = u32_at(buf, base);
        let enabled = u32_at(buf, base + 4) & 1 == 1;
        let mut clocks = Vec::new();
        for j in 0..num_clocks.min(16) {
            let slot = base + 8 + 44 * j as usize;
            if slot + 44 > base + 968 {
                break;
            }
            clocks.push(Pstates20PrivateClock {
                domain_id: u32_at(buf, slot),
                fmt: u32_at(buf, slot + 4),
                enabled: u32_at(buf, slot + 8) & 1 == 1,
                delta_raw: u32_at(buf, slot + 12) as i32,
            });
        }
        pstates.push(Pstates20PrivatePstate {
            pstate_id,
            enabled,
            clocks,
        });
    }
    Pstates20PrivateDump {
        stamp,
        caps_editable: flags_raw & 1 == 1,
        flags_raw,
        num_pstates,
        num_clocks,
        num_voltages,
        pstates,
        raw_len: buf.len(),
    }
}

impl GpuOperation for QueryNvapiPstates20Private {
    type Output = Pstates20PrivateDump;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiPstates20Private
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let buf = target
            .nvapi()?
            .pstates20_private_raw(self.stamp)
            .map_err(Error::from)?;
        Ok(parse_pstates20_private(&buf))
    }
}

/// RMW write of one delta in the private pstates-2.0 table
/// (SetPstates20Private 0x4C0B519A): GET → locate the exact (pstate, domain)
/// clock slot → snapshot the pre-write table → patch the delta dword → SET →
/// GET verify at the accepted caller-seeded stamp tier (the 621.40 handler
/// does not write the stamp back). `delta` is in the table's native
/// percent-of-domainMax units. `domain_raw`/`pstate_id` use the raw ids found
/// by [`QueryNvapiPstates20Private`]; both are matched exactly (no wildcard).
/// On a readback mismatch or a failed/inconsistent verification GET, the
/// pre-write snapshot is restored and any rollback failure is surfaced in the
/// returned error.
#[derive(Clone, Copy, Debug)]
pub struct SetNvapiPstates20PrivateDelta {
    pub pstate_id: u32,
    pub domain_raw: u32,
    pub delta: i32,
    /// Extra bits ORed into the flags word at byte@+4 (bit1 = the RM apply
    /// flag the public path sets from NV_GPU_PERF_PSTATES20_INFO bit1).
    pub flags: u32,
}

fn pstates20_private_u32_at(b: &[u8], off: usize) -> u32 {
    u32::from_ne_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

/// Locate the delta dword offset for the exact `(pstate_id, domain_raw)`
/// clock slot in a private pstates-2.0 table. Refuses disabled slots (the
/// kernel rejects writes to them) and missing slots.
fn locate_pstates20_private_delta_slot(
    buf: &[u8],
    pstate_id: u32,
    domain_raw: u32,
) -> Result<usize, Error> {
    if buf.len() < 20 {
        return Err(Error::from(format!(
            "private pstates table too short: {} bytes (need at least the 20-byte header)",
            buf.len()
        )));
    }
    let num_pstates = pstates20_private_u32_at(buf, 8).min(16);
    let num_clocks = pstates20_private_u32_at(buf, 12).min(16);
    let mut hit = None;
    let mut slot_disabled = false;
    'outer: for i in 0..num_pstates {
        let base = 20 + 968 * i as usize;
        if base + 968 > buf.len() {
            break;
        }
        let pid = pstates20_private_u32_at(buf, base);
        if pid != pstate_id {
            continue;
        }
        for j in 0..num_clocks {
            let slot = base + 8 + 44 * j as usize;
            if slot + 44 > base + 968 {
                break;
            }
            if pstates20_private_u32_at(buf, slot) == domain_raw {
                slot_disabled = pstates20_private_u32_at(buf, slot + 8) & 1 == 0;
                hit = Some(slot + 12);
                break 'outer;
            }
        }
    }
    if slot_disabled {
        return Err(Error::from(format!(
            "the pstate {} domain {} slot is DISABLED in the private table \
             (see get-private-legacy-pstates20-freq-domain-info) — the kernel rejects writes to \
             disabled slots with NVAPI_ERROR",
            pstate_id, domain_raw
        )));
    }
    hit.ok_or_else(|| {
        Error::from(format!(
            "no clock slot with pstate_id={} domain_raw={} in the private pstates table",
            pstate_id, domain_raw
        ))
    })
}

impl GpuOperation for SetNvapiPstates20PrivateDelta {
    type Output = i32;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiPstates20PrivateDelta
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        const STAMP: u32 = 81044;
        const ACCEPTED_STAMPS: [u32; 2] = [81044, 146840];

        let mut buf = gpu.pstates20_private_raw(STAMP).map_err(Error::from)?;
        if buf.len() < 20 {
            return Err(Error::from(format!(
                "private pstates GET returned {} bytes (need at least the 20-byte header)",
                buf.len()
            )));
        }
        // The caller-seeded stamp at +0 selects the continuation tier (81044
        // base or 146840 extended). The 621.40 handler does not write it back,
        // so re-checking only guards the prefill invariant and gives error/
        // provenance strings the tier actually used by the verification GET.
        let accepted_stamp = pstates20_private_u32_at(&buf, 0);
        if !ACCEPTED_STAMPS.contains(&accepted_stamp) {
            return Err(Error::from(format!(
                "private pstates GET returned unexpected caller-seeded stamp {accepted_stamp} (expected 81044 or 146840)"
            )));
        }
        // Full pre-write snapshot (including original flags word) for rollback
        // if the driver does not retain the patch or verification fails.
        let snapshot = buf.clone();

        if self.flags != 0 {
            buf[4] |= (self.flags & 0xFF) as u8;
        }
        let off = locate_pstates20_private_delta_slot(&buf, self.pstate_id, self.domain_raw)?;
        buf[off..off + 4].copy_from_slice(&(self.delta as u32).to_ne_bytes());
        gpu.set_pstates20_private_raw(&buf).map_err(Error::from)?;

        // Restore the pre-write table on any post-SET verification failure.
        // A rollback failure is explicitly included in the returned error.
        let rollback = |reason: String| -> Error {
            match gpu.set_pstates20_private_raw(&snapshot) {
                Ok(()) => Error::from(format!(
                    "{reason}; pre-write snapshot at stamp {accepted_stamp} restored"
                )),
                Err(rb) => Error::from(format!(
                    "{reason}; ROLLBACK FAILED restoring pre-write snapshot at stamp {accepted_stamp}: {rb}"
                )),
            }
        };

        // Verify via a fresh GET at the write's accepted caller-seeded stamp tier.
        let verify = match gpu.pstates20_private_raw(accepted_stamp) {
            Ok(v) => v,
            Err(e) => {
                return Err(rollback(format!(
                    "private pstates delta write succeeded at accepted stamp {accepted_stamp} \
                     but the verification GET failed: {e}"
                )));
            }
        };
        if verify.len() < 4 {
            return Err(rollback(format!(
                "private pstates verification GET returned {} bytes (no stamped buffer)",
                verify.len()
            )));
        }
        let verify_stamp = pstates20_private_u32_at(&verify, 0);
        if verify_stamp != accepted_stamp {
            return Err(rollback(format!(
                "private pstates verification GET returned stamp {verify_stamp}, expected the \
                 write's accepted stamp {accepted_stamp} (layout tier changed)"
            )));
        }
        if off + 4 > verify.len() {
            return Err(rollback(format!(
                "private pstates verification GET (stamp {verify_stamp}) is {} bytes, too short \
                 for delta offset {off:#x}",
                verify.len()
            )));
        }
        let got = pstates20_private_u32_at(&verify, off) as i32;
        if got != self.delta {
            return Err(rollback(format!(
                "driver did not retain the delta at stamp {accepted_stamp} (wrote {}, read back {})",
                self.delta, got
            )));
        }
        Ok(got)
    }
}

/// Query every NVAPI target-temperature (温度墙) policy slot the driver exposes
/// (private ClientThermalTarget GET-prime 0xC4554575). Returns one
/// [`TargetTempPolicy`] per slot; empty on GPUs/driver paths that don't expose
/// the table. Drives the `--nvapi` branch of `get-temp-thresholds` and
/// lets callers discover which `policy_index` is the "GPU Target Temperature"
/// wall (idx 2 on RTX 4060 Laptop) instead of hardcoding it.
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiTargetTempPolicies;

impl GpuOperation for QueryNvapiTargetTempPolicies {
    type Output = Vec<TargetTempPolicy>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiTargetTempPolicies
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        Ok(target
            .nvapi()?
            .target_temperature_policies_with_info()
            .map_err(Error::from)?
            .into_iter()
            .map(|entry| TargetTempPolicy {
                policy_index: entry.policy_index,
                celsius: entry.current,
                min: entry.min,
                default: entry.default,
                max: entry.max,
            })
            .collect())
    }
}

/// The auto-discovered target-temp policy index (private GetInfo 0x2F69F8E5):
/// GPS index if the VBIOS exposes one, else the acoustics fallback (desktop =
/// NVML AcousticCurr), else None. Lets the CLI tag the wall slot without
/// hardcoding idx 2 or touching the crate-private `target.nvapi()`.
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiTargetTempPolicyIndex;

impl GpuOperation for QueryNvapiTargetTempPolicyIndex {
    type Output = Option<usize>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiTargetTempPolicyIndex
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .target_temp_policy_index()
            .map_err(Error::from)
    }
}

/// Set one NVAPI target-temperature (温度墙) policy slot (private RMW:
/// GET-prime 0xC4554575 + SET 0xE097144F). `policy_index` defaults to the
/// auto-discovered slot (private GetInfo: GPS idx, else acoustics fallback) —
/// pass one explicitly to override or probe writability of other slots.
#[derive(Clone, Debug, Default)]
pub struct SetNvapiTargetTemp {
    pub celsius: f32,
    pub policy_index: Option<usize>,
}

impl GpuOperation for SetNvapiTargetTemp {
    /// The policy slot actually written (resolved from the driver, not a
    /// hardcoded fallback).
    type Output = usize;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiTargetTemp
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        let idx = match self.policy_index {
            Some(i) => i,
            None => gpu
                .target_temp_policy_index()
                .map_err(Error::from)?
                .ok_or_else(|| {
                    Error::Custom(
                        "no target-temperature policy slot exposed by the driver's private GetInfo; pass --policy-index explicitly"
                            .into(),
                    )
                })?,
        };
        if idx >= 16 {
            return Err(Error::Custom(format!(
                "target-temperature policy index {idx} out of range (slots are 0..15)"
            )));
        }
        gpu.set_target_temperature(self.celsius, idx)
            .map_err(Error::from)?;
        Ok(idx)
    }
}

#[derive(Clone, Debug)]
pub struct SetNvapiSensorLimits {
    pub limits: Vec<SensorThrottle>,
}

impl GpuOperation for SetNvapiSensorLimits {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiSensorLimits
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .set_sensor_limits(self.limits.iter().cloned())
            .map_err(Error::from)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ResetNvapiPowerLimits;

impl GpuOperation for ResetNvapiPowerLimits {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::ResetNvapiPowerLimits
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let info = target.nvapi()?.info()?;
        target
            .nvapi()?
            .set_power_limits(info.power_limits.iter().map(|info| info.default))
            .map_err(Error::from)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ResetNvapiSensorLimits;

impl GpuOperation for ResetNvapiSensorLimits {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::ResetNvapiSensorLimits
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let info = target.nvapi()?.info()?;
        target
            .nvapi()?
            .set_sensor_limits(
                info.sensor_limits
                    .iter()
                    .cloned()
                    .map(SensorThrottle::from_default),
            )
            .map_err(Error::from)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ResetCoolerLevels;

impl GpuOperation for ResetCoolerLevels {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::ResetCoolerLevels
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target.nvapi()?.reset_cooler_levels().map_err(Error::from)
    }
}

#[derive(Clone, Debug)]
pub struct ResetPstateGlobalFreqOffset {
    pub offsets: Vec<(PState, ClockDomain)>,
}

impl GpuOperation for ResetPstateGlobalFreqOffset {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::ResetPstateGlobalFreqOffset
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .inner()
            .set_pstates(
                self.offsets
                    .iter()
                    .map(|&(pstate, clock)| (pstate, clock, KilohertzDelta(0))),
            )
            .map_err(Error::from)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QueryTdpTempLimits;

impl GpuOperation for QueryTdpTempLimits {
    type Output = TdpTempLimits;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryTdpTempLimits
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let (
            min_tdp,
            default_tdp,
            max_tdp,
            mut min_temp,
            mut default_temp,
            mut max_temp,
            throttle_curve,
        ) = low_nvapi::get_gpu_tdp_temp_limit(&[target.nvapi()?], || {})?;
        let documented_present = min_temp.is_some() || default_temp.is_some() || max_temp.is_some();
        let mut fallback_used = false;
        let mut fallback_error: Option<String> = None;
        if !documented_present {
            // GB10 / RTX 50 desktop: documented ClientThermalPoliciesGetInfo
            // returns zero entries. Fall back to the private target-temp
            // policy range (slot 0: min/default/max) so the command is not
            // four silent nulls; provenance is surfaced below.
            match target.nvapi()?.target_temperature_policies_with_info() {
                Ok(entries) => {
                    if let Some(entry) = entries
                        .iter()
                        .find(|e| e.min.is_some() || e.default.is_some() || e.max.is_some())
                    {
                        let clean = |v: Option<f32>| {
                            v.filter(|c| c.is_finite() && *c > 0.0)
                                .map(|c| ::nvapi::hi::Celsius(c.round() as i32))
                        };
                        min_temp = clean(entry.min);
                        default_temp = clean(entry.default);
                        max_temp = clean(entry.max);
                        fallback_used =
                            min_temp.is_some() || default_temp.is_some() || max_temp.is_some();
                    }
                }
                Err(e) => fallback_error = Some(e.to_string()),
            }
        }
        let temp_limit_supported = documented_present || fallback_used;
        let temp_limit_source = if documented_present {
            Some("client-thermal-policies-getinfo")
        } else if fallback_used {
            Some("private-target-temp-policy")
        } else {
            None
        };
        let temp_limit_reason = if temp_limit_supported {
            None
        } else {
            Some(match fallback_error {
                Some(err) => format!(
 "ClientThermalPoliciesGetInfo returned no temperature-limit entries (GB10/RTX 50 desktop documented table is empty) and the private target-temp policy fallback failed: {err}"
                ),
 None => "ClientThermalPoliciesGetInfo returned no temperature-limit entries (GB10/RTX 50 desktop documented table is empty) and no private target-temp policy range was reported"
                    .to_string(),
            })
        };
        Ok(TdpTempLimits {
            min_tdp,
            default_tdp,
            max_tdp,
            min_temp,
            default_temp,
            max_temp,
            throttle_curve,
            temp_limit_supported,
            temp_limit_source,
            temp_limit_reason,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ProbeVoltageLimits;

impl GpuOperation for ProbeVoltageLimits {
    type Output = super::result::VoltageLimits;

    fn kind(&self) -> OperationKind {
        OperationKind::ProbeVoltageLimits
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let (lower_point, upper_point) =
            low_nvapi::handle_test_voltage_limits(&[target.nvapi()?], || {})?;
        Ok(super::result::VoltageLimits {
            lower_point,
            upper_point,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CheckVoltageFrequency {
    pub point: usize,
}

impl GpuOperation for CheckVoltageFrequency {
    type Output = VoltageFrequencyCheck;

    fn kind(&self) -> OperationKind {
        OperationKind::CheckVoltageFrequency
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let (precise, matched_point) =
            low_nvapi::voltage_frequency_check(&[target.nvapi()?], self.point, || {})?;
        Ok(VoltageFrequencyCheck {
            precise,
            matched_point,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QueryDisplays {
    pub all: bool,
}

impl GpuOperation for QueryDisplays {
    type Output = Vec<DisplayInfo>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryDisplays
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvapi::query_displays(target.nvapi()?, self.all)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QueryEdid {
    pub display_id: u32,
}

impl GpuOperation for QueryEdid {
    type Output = EdidData;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryEdid
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let bytes = target
            .nvapi()?
            .inner()
            .get_edid(self.display_id)
            .map_err(Error::from)?;
        Ok(EdidData {
            display_id: self.display_id,
            bytes,
        })
    }
}

#[derive(Clone, Debug)]
pub struct SetEdid {
    pub display_id: u32,
    pub bytes: Vec<u8>,
}

impl GpuOperation for SetEdid {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetEdid
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .inner()
            .set_edid(self.display_id, &self.bytes)
            .map_err(Error::from)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ClearEdid {
    pub display_id: u32,
}

impl GpuOperation for ClearEdid {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::ClearEdid
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        target
            .nvapi()?
            .inner()
            .clear_edid(self.display_id)
            .map_err(Error::from)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SetLegacyClocks {
    pub core_mhz: u32,
    pub memory_mhz: u32,
}

impl GpuOperation for SetLegacyClocks {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetLegacyClocks
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvapi::set_legacy_clocks_nvapi(target.nvapi()?, self.core_mhz, self.memory_mhz)
    }
}

/// Lock one NVML P-State or a contiguous P-State range through NVAPI.
///
/// This is a logical P-State operation in the structured API. Internally it
/// queries NVML P-State memory clock ranges, derives a memory VFP frequency
/// window, warns (but proceeds) when the window also overlaps P-States
/// outside the requested range — identical memory clocks across P-States
/// (e.g. a VBIOS edit pinning P2 to P0's clocks) make the ranges inseparable
/// by construction — then applies the window with NVAPI.
///
/// The output is `(range_label, min_lock_mhz, max_lock_mhz, warning)`.
#[derive(Clone, Copy, Debug)]
pub struct SetNvapiPstateLock {
    pub first_pstate: PerformanceState,
    pub second_pstate: PerformanceState,
}

impl GpuOperation for SetNvapiPstateLock {
    type Output = (String, u32, u32, Option<String>);

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiPstateLock
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvapi::set_nvapi_pstate_lock(
            target.nvml()?,
            target.nvapi()?,
            target.id.0,
            self.first_pstate,
            self.second_pstate,
        )
    }
}

/// Lock one NVML P-State or a contiguous P-State range through NVML.
///
/// This is a logical P-State operation in the structured API. Internally it
/// queries NVML P-State memory clock ranges, derives a memory locked-clock
/// window, warns (but proceeds) when the window also overlaps P-States
/// outside the requested range (same policy as the NVAPI variant — see
/// [`SetNvapiPstateLock`]), then applies the window with NVML memory locked
/// clocks.
///
/// The output is `(range_label, min_lock_mhz, max_lock_mhz, warning)`.
#[derive(Clone, Copy, Debug)]
pub struct SetNvmlPstateLock {
    pub first_pstate: PerformanceState,
    pub second_pstate: PerformanceState,
}

impl GpuOperation for SetNvmlPstateLock {
    type Output = (String, u32, u32, Option<String>);

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvmlPstateLock
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvml::set_nvml_pstate_lock(
            target.nvml()?,
            target.id.0,
            self.first_pstate,
            self.second_pstate,
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QueryAutoBoost;

impl GpuOperation for QueryAutoBoost {
    type Output = AutoBoostState;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryAutoBoost
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let (enabled, default_enabled) =
            low_nvml::query_nvml_auto_boost(target.nvml()?, target.id.0)?;
        Ok(AutoBoostState {
            enabled,
            default_enabled,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SetAutoboostStatus {
    pub enabled: bool,
}

impl GpuOperation for SetAutoboostStatus {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetAutoboostStatus
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvml::set_nvml_auto_boost(target.nvml()?, target.id.0, self.enabled)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ResetAutoboostStatus {
    pub enabled: bool,
}

impl GpuOperation for ResetAutoboostStatus {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::ResetAutoboostStatus
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvml::set_nvml_auto_boost_default(target.nvml()?, target.id.0, self.enabled)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct QueryApiRestriction {
    pub api_type: Api,
}

impl GpuOperation for QueryApiRestriction {
    type Output = ApiRestrictionState;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryApiRestriction
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let restricted =
            low_nvml::query_nvml_api_restriction(target.nvml()?, target.id.0, self.api_type)?;
        Ok(ApiRestrictionState {
            api_type: self.api_type,
            restricted,
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SetAutoboostSupport {
    pub api_type: Api,
    pub restricted: bool,
}

impl GpuOperation for SetAutoboostSupport {
    type Output = ();

    fn kind(&self) -> OperationKind {
        OperationKind::SetAutoboostSupport
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        low_nvml::set_nvml_api_restriction(
            target.nvml()?,
            target.id.0,
            self.api_type,
            self.restricted,
        )
    }
}

pub fn parse_nvapi_locked_voltage_target(raw: &str) -> Result<NvapiLockedVoltageTarget, Error> {
    low_nvapi::parse_nvapi_locked_voltage_target(raw)
}

pub fn parse_nvml_fan_control_policy(policy_raw: &str) -> Result<FanControlPolicy, Error> {
    low_nvml::parse_nvml_fan_control_policy(policy_raw)
}

pub fn try_parse_nvml_pstate(raw: &str) -> Result<PerformanceState, Error> {
    super::conv::try_parse_nvml_pstate(raw)
}

pub fn nvml_pstate_to_str(pstate: PerformanceState) -> &'static str {
    super::conv::nvml_pstate_to_str(pstate)
}

pub fn nvml_pstate_to_index(pstate: PerformanceState) -> Result<u8, Error> {
    super::conv::nvml_pstate_to_index(pstate)
}

pub fn parse_nvml_pstate(raw: &str) -> Result<PerformanceState, Error> {
    try_parse_nvml_pstate(raw)
}

pub fn detect_gpu_type(gpu_name: &str, codename: &str) -> super::gpu_type::GpuType {
    super::gpu_type::detect_gpu_type(gpu_name, codename)
}

pub fn fetch_gpu_type(info: &::nvapi::hi::GpuInfo) -> Result<super::gpu_type::GpuType, Error> {
    super::gpu_type::fetch_gpu_type(info)
}

pub fn find_matching_vfp_point(
    vfp_table: &std::collections::BTreeMap<usize, ::nvapi::hi::VfpPoint>,
    sensor_v: ::nvapi::hi::Microvolts,
) -> Option<(&usize, &::nvapi::hi::VfpPoint)> {
    low_nvapi::find_matching_vfp_point(vfp_table, sensor_v)
}

pub fn oc_params(gpu_type: super::gpu_type::GpuType) -> super::gpu_type::GpuOcParams {
    gpu_type.oc_params()
}

pub fn percentage(value: u32) -> Percentage {
    Percentage(value)
}

pub fn set_nvapi_vfp_curve_delta(
    target: &GpuTarget<'_>,
    point: usize,
    vfp_set_range: usize,
    flat_curve: bool,
    main_delta: i32,
    lower_delta: Option<i32>,
) -> Result<(), Error> {
    if !flat_curve {
        let start = point.checked_sub(vfp_set_range).ok_or_else(|| {
            Error::Custom(format!(
                "invalid VFP range: point ({point}) is smaller than range ({vfp_set_range})"
            ))
        })?;
        run(
            target,
            SetPublicVftableRangeOffset {
                start,
                end: point + vfp_set_range,
                delta: KilohertzDelta(main_delta),
            },
        )?;
    } else {
        run(
            target,
            SetPublicVftableRangeOffset {
                start: point,
                end: point + vfp_set_range,
                delta: KilohertzDelta(main_delta),
            },
        )?;
        if let Some(ld) = lower_delta {
            let start = point.checked_sub(vfp_set_range).ok_or_else(|| {
                Error::Custom(format!(
                    "invalid VFP range: point ({point}) is smaller than range ({vfp_set_range})"
                ))
            })?;
            let end = point.checked_sub(1).ok_or_else(|| {
                Error::Custom("invalid VFP range: point must be greater than 0".to_string())
            })?;
            run(
                target,
                SetPublicVftableRangeOffset {
                    start,
                    end,
                    delta: KilohertzDelta(ld),
                },
            )?;
        }
    }
    Ok(())
}

pub fn set_nvapi_domain_vfp_deltas(
    target: &GpuTarget<'_>,
    domain: ClockDomain,
    deltas: &[(usize, KilohertzDelta)],
) -> Result<(), Error> {
    run(
        target,
        SetDomainVfpDeltas {
            domain,
            deltas: deltas.to_vec(),
        },
    )
    .map(|report| report.output)
}

pub fn query_domain_vf_points_indexed(
    target: &GpuTarget<'_>,
    domain: ClockDomain,
    infer_missing_default: bool,
) -> Result<Vec<(usize, VfPoint)>, Error> {
    run(
        target,
        QueryDomainVfpPoints {
            domain,
            infer_missing_default,
            indexed: true,
        },
    )
    .map(|report| report.output)
}

pub fn query_domain_vfp_indices(
    target: &GpuTarget<'_>,
    domain: ClockDomain,
) -> Result<Vec<usize>, Error> {
    run(target, QueryDomainVfpIndices { domain }).map(|report| report.output)
}

pub fn legacy_core_overvolt_ranges(
    target: &GpuTarget<'_>,
) -> Result<Vec<(PState, MicrovoltsDelta, MicrovoltsDelta, MicrovoltsDelta)>, Error> {
    run(target, QueryLegacyCoreOvervoltRanges).map(|report| report.output)
}

pub fn legacy_p0_core_max_voltage_delta(
    target: &GpuTarget<'_>,
) -> Result<Option<MicrovoltsDelta>, Error> {
    run(target, QueryLegacyP0CoreMaxVoltageDelta).map(|report| report.output)
}

pub fn set_nvapi_pstate_clock_offsets<I>(target: &GpuTarget<'_>, offsets: I) -> Result<(), Error>
where
    I: IntoIterator<Item = (PState, ClockDomain, KilohertzDelta)>,
{
    target
        .nvapi()?
        .inner()
        .set_pstates(offsets)
        .map_err(Error::from)
}

pub fn set_nvapi_cooler_settings<I>(target: &GpuTarget<'_>, settings: I) -> Result<(), Error>
where
    I: IntoIterator<Item = (::nvapi::hi::FanCoolerId, ::nvapi::hi::CoolerSettings)>,
{
    target
        .nvapi()?
        .set_cooler_levels(settings)
        .map_err(Error::from)
}

pub fn sync_memory_pstate_as_p0(target: &GpuTarget<'_>) -> Result<(), Error> {
    let info = run(target, QueryGpuInfo)?.output;
    let gpu_type = fetch_gpu_type(&info).unwrap_or(super::gpu_type::GpuType::Unknown);
    let memory_points =
        query_domain_vf_points_indexed(target, ClockDomain::Memory, gpu_type.is_legacy_vfp())?;

    if memory_points.len() < 2 {
        return Err(Error::Custom(
            "memory VFP table has fewer than two points; cannot sync second stage to P0".into(),
        ));
    }

    let (p0_index, p0_point) = memory_points
        .last()
        .cloned()
        .ok_or_else(|| Error::Custom("memory VFP table is empty".into()))?;
    let (sync_index, sync_point) = memory_points[memory_points.len() - 2].clone();

    let new_delta =
        sync_point.delta.0 as i64 + (p0_point.frequency.0 as i64 - sync_point.frequency.0 as i64);
    let new_delta = i32::try_from(new_delta).map_err(|_| {
        Error::Custom(format!(
            "derived memory delta {} is out of i32 range for VFP point {}",
            new_delta, sync_index
        ))
    })?;

    set_nvapi_domain_vfp_deltas(
        target,
        ClockDomain::Memory,
        &[(sync_index, KilohertzDelta(new_delta))],
    )?;

    println!(
        "Synced memory VFP point {} to P0 point {}: current={} kHz, old_delta={} kHz, target={} kHz, new_delta={} kHz",
        sync_index,
        p0_index,
        sync_point.frequency.0,
        sync_point.delta.0,
        p0_point.frequency.0,
        new_delta
    );

    Ok(())
}

pub fn set_nvapi_legacy_clocks(
    target: &GpuTarget<'_>,
    core_mhz: u32,
    memory_mhz: u32,
) -> Result<(), Error> {
    run(
        target,
        SetLegacyClocks {
            core_mhz,
            memory_mhz,
        },
    )
    .map(|report| report.output)
}

// ---------------------------------------------------------------------------
// Pascal server dual-plane paired V/F offset write
//
// Live-derived on P100/GP100 @ 582.41 (2026-09-30 campaign, see
// docs/reverse-engineering/nvapi/p100-58241-privatevftable-audit.md §6c-6f):
// bank 0 = 80 points x 2 planes. Plane A (0..79) is the voltage-side
// PRE-OC plane; plane B (80..159, index = A + 80) is the frequency-side OC
// plane. Equal-offset writes to BOTH planes move the real frequency axis
// (+100 MHz at a constant 750 mV lock); single-plane writes only shift
// voltage or soft-hang the GPU on a non-monotonic table. The safety
// invariant is `plane A >= plane B` at EVERY instant, and the write ORDER
// (raises: A first; lowers: B first) is what maintains it.
// ---------------------------------------------------------------------------

/// One plane of the Pascal server dual-plane bank-0 GPC curve. See
/// `::nvapi::ClkVfDomainHint::GpcPreOc`/`GpcOc` for the live-derived
/// semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivateVfPairPlane {
    /// plane A: indices 0..79 — voltage-side PRE-OC
    PreOc,
    /// plane B: indices 80..159 — frequency-side OC (index = A + 80)
    Oc,
}

impl PrivateVfPairPlane {
    fn record_index(self, bank: usize, start: usize, i: usize) -> (usize, usize) {
        match self {
            PrivateVfPairPlane::PreOc => (bank, start + i),
            PrivateVfPairPlane::Oc => (bank, start + 80 + i),
        }
    }
}

/// Pure planner for ONE point of a paired write: which plane must move
/// first (and which follows) so the cross-plane invariant `A >= B` holds
/// at every intermediate instant. Case analysis over the target relative
/// to the current planes (precondition `B <= A`):
///
/// * raise (`target > A`): A leads, B follows — raising the OC plane
///   105-115 brings the PRE-OC plane 25-35 up FIRST; raising 25-35 brings
///   105-115 up AFTER (the operator's two canonical test cases);
/// * lower (`target < B`): B leads, A follows;
/// * split (`B < target < A`): the rising plane leads, the falling plane
///   follows;
/// * single-sided moves write that plane only.
///
/// `None` when both planes already sit at the target.
pub fn plan_private_vf_pair_order(
    current_a: u32,
    current_b: u32,
    target: u32,
) -> Option<(PrivateVfPairPlane, Option<PrivateVfPairPlane>)> {
    use PrivateVfPairPlane::{Oc, PreOc};
    debug_assert!(current_b <= current_a, "caller validates B <= A");
    if target > current_a {
        // both planes rise: A leads, B follows
        Some((PreOc, Some(Oc)))
    } else if target < current_b {
        // both planes fall: B leads, A follows
        Some((Oc, Some(PreOc)))
    } else {
        // current_b <= target <= current_a
        match (target > current_b, target < current_a) {
            // split: B rises first (stays <= A), then A falls onto it
            (true, true) => Some((Oc, Some(PreOc))),
            // only B rises (target == A): converges equal
            (true, false) => Some((Oc, None)),
            // only A falls (target == B): converges equal
            (false, true) => Some((PreOc, None)),
            // both planes already at the target
            (false, false) => None,
        }
    }
}

/// One executed plane write.
#[derive(Debug, Clone)]
pub struct PrivateVfPairWrite {
    pub plane: PrivateVfPairPlane,
    pub bank: usize,
    pub index: usize,
    /// raw control word read back after the SET (None = unsupported)
    pub retained_raw: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct PrivateVfPairReport {
    pub bank: usize,
    pub start: usize,
    pub count: usize,
    pub value_raw: u32,
    pub plane_a_before: Vec<u32>,
    pub plane_b_before: Vec<u32>,
    pub writes: Vec<PrivateVfPairWrite>,
}

/// Structural + generation gate for the paired write: **server Pascal**
/// with the 80+80 dual-plane bank-0 curve (planes decoded as
/// `GpcPreOc`/`GpcOc`). Everything else — consumer Pascal, Turing and
/// later, single-plane shapes — returns false and callers keep the legacy
/// single-plane behavior. Every pairing branch in every layer MUST sit
/// behind this gate.
pub fn is_server_pascal_dual_plane(target: &GpuTarget<'_>) -> Result<bool, Error> {
    let info = run(target, QueryGpuInfo)?.output;
    let gpu_type = fetch_gpu_type(&info).unwrap_or(super::gpu_type::GpuType::Unknown);
    if !matches!(gpu_type, super::gpu_type::GpuType::ServerPascal) {
        return Ok(false);
    }
    let Some(vfp) = run(target, QueryNvapiClkVfPoints::default())?.output else {
        return Ok(false);
    };
    let curves: Vec<_> = vfp
        .segments
        .iter()
        .filter(|s| s.bank == 0 && s.kind == ::nvapi::ClkVfSegmentKind::VfCurve)
        .collect();
    Ok(curves.len() >= 2
        && curves[0].domain_hint == ::nvapi::ClkVfDomainHint::GpcPreOc
        && curves[1].domain_hint == ::nvapi::ClkVfDomainHint::GpcOc)
}

/// Paired mode-0 offset write to the Pascal server dual-plane GPC curve:
/// writes the SAME raw control value to plane A (`start..start+count`,
/// indices 0..79) and plane B (`+80`) in the invariant-safe order from
/// [`plan_private_vf_pair_order`]. `value_raw` is the mode-0 control word
/// AFTER the caller's Pascal 2× axis scaling — the same number
/// `SetNvapiVfpPointPrivate.value` takes.
///
/// DANGEROUS (V/F table write), but strictly safer than two independent
/// single-plane writes: the cross-plane invariant `A >= B` is validated
/// before any write and re-checked after every phase; a pre-existing
/// violation (external tooling) is refused with a pointer to the reset.
pub fn set_private_vf_pair_offset(
    target: &GpuTarget<'_>,
    bank: usize,
    start: usize,
    count: usize,
    value_raw: u32,
) -> Result<PrivateVfPairReport, Error> {
    if count == 0 {
        return Err(Error::Custom("empty paired range".into()));
    }
    // plane A must stay inside 0..79 so plane B (= A + 80) stays inside
    // 80..159 — a range crossing the boundary has no coherent counterpart
    if bank != 0 || start + count > 80 {
        return Err(Error::Custom(
            "paired range must lie inside plane A (bank 0, indices 0..79)".into(),
        ));
    }
    if !is_server_pascal_dual_plane(target)? {
        return Err(Error::Custom(
            "paired V/F write requires a server Pascal dual-plane (80+80) curve".into(),
        ));
    }
    let ctrl = run(target, QueryNvapiClkVfControl)?
        .output
        .ok_or_else(|| Error::Custom("private V/F control table not exposed".into()))?;
    let value_of = |plane: PrivateVfPairPlane, i: usize| -> u32 {
        let (b, idx) = plane.record_index(bank, start, i);
        ctrl.points
            .iter()
            .find(|p| p.bank as usize == b && p.index as usize == idx)
            .map(|p| p.value)
            .unwrap_or(0)
    };
    let plane_a_before: Vec<u32> = (0..count)
        .map(|i| value_of(PrivateVfPairPlane::PreOc, i))
        .collect();
    let plane_b_before: Vec<u32> = (0..count)
        .map(|i| value_of(PrivateVfPairPlane::Oc, i))
        .collect();
    // entry gate: refuse an already-illegal table (external tooling may
    // have produced it) — reset first, never write into a violation
    for i in 0..count {
        if plane_b_before[i] > plane_a_before[i] {
            return Err(Error::Custom(format!(
                "plane B[{}] raw {} > plane A[{}] raw {} — cross-plane invariant already \
                 violated; run reset-private-vftable-offset before paired writes",
                start + 80 + i,
                plane_b_before[i],
                start + i,
                plane_a_before[i]
            )));
        }
    }
    let mut report = PrivateVfPairReport {
        bank,
        start,
        count,
        value_raw,
        plane_a_before,
        plane_b_before,
        writes: Vec::new(),
    };
    // two phases: every point's first-move plane, then its counterpart.
    // The plan is recomputed per point from the BEFORE snapshot, so the
    // phase-1 pass executes every "leads" write and the phase-2 pass every
    // "follows" write — no point is touched twice in one phase.
    for phase in 0..2usize {
        for i in 0..count {
            let Some((first, second)) = plan_private_vf_pair_order(
                report.plane_a_before[i],
                report.plane_b_before[i],
                value_raw,
            ) else {
                continue;
            };
            let plane = if phase == 0 {
                first
            } else {
                match second {
                    Some(p) => p,
                    None => continue,
                }
            };
            let (b, idx) = plane.record_index(bank, start, i);
            let retained = run(
                target,
                SetNvapiVfpPointPrivate {
                    bank: b,
                    idx,
                    freq_mode: true,
                    value: value_raw,
                },
            )?
            .output;
            let Some(retained_raw) = retained else {
                return Err(Error::Custom(format!(
                    "paired plane write not supported at bank{b} #{idx}"
                )));
            };
            report.writes.push(PrivateVfPairWrite {
                plane,
                bank: b,
                index: idx,
                retained_raw: Some(retained_raw),
            });
        }
    }
    Ok(report)
}

/// OC-authoritative planner: the user's OC (plane B) demand is the target;
/// plane A (PRE-OC) follows unconditionally to SATISFY it — raised to the
/// demand when short — but is never lowered by an OC edit (a pre-boost the
/// user set explicitly stays as headroom; lowering it is a PRE-OC action).
///
/// * `target > current_a`: demand exceeds the pre-boost → raise A first,
///   then B (the invariant-safe order);
/// * `current_b != target <= current_a`: B alone moves (up within the
///   headroom, or down — lowering B always keeps `A >= B`);
/// * `current_b == target <= current_a`: nothing to do → `None`.
///
/// Always converges `B = target` and ends with `A = max(A₀, target)`.
pub fn plan_private_vf_oc_order(current_a: u32, current_b: u32, target: u32) -> Option<bool> {
    debug_assert!(current_b <= current_a, "caller validates B <= A");
    if target > current_a {
        Some(true) // raise A to the demand first, then B
    } else if target != current_b {
        Some(false) // B alone (raise within headroom, or lower)
    } else {
        None
    }
}

/// OC-authoritative paired write: same coordinates and safety gate as
/// [`set_private_vf_pair_offset`], but the planes do NOT converge — plane B
/// (OC) is set to `value_raw` and plane A (PRE-OC) is raised to match ONLY
/// where it falls short (`A = max(A₀, target)` per point). This makes the
/// user's OC edit the authority: dragging OC to +200 after a PRE-OC +200
/// keeps both at +200 instead of dragging them to a middle value.
pub fn set_private_vf_oc_offset(
    target: &GpuTarget<'_>,
    bank: usize,
    start: usize,
    count: usize,
    value_raw: u32,
) -> Result<PrivateVfPairReport, Error> {
    if count == 0 {
        return Err(Error::Custom("empty paired range".into()));
    }
    if bank != 0 || start + count > 80 {
        return Err(Error::Custom(
            "paired range must lie inside plane A (bank 0, indices 0..79)".into(),
        ));
    }
    if !is_server_pascal_dual_plane(target)? {
        return Err(Error::Custom(
            "paired V/F write requires a server Pascal dual-plane (80+80) curve".into(),
        ));
    }
    let ctrl = run(target, QueryNvapiClkVfControl)?
        .output
        .ok_or_else(|| Error::Custom("private V/F control table not exposed".into()))?;
    let value_of = |plane: PrivateVfPairPlane, i: usize| -> u32 {
        let (b, idx) = plane.record_index(bank, start, i);
        ctrl.points
            .iter()
            .find(|p| p.bank as usize == b && p.index as usize == idx)
            .map(|p| p.value)
            .unwrap_or(0)
    };
    let plane_a_before: Vec<u32> = (0..count)
        .map(|i| value_of(PrivateVfPairPlane::PreOc, i))
        .collect();
    let plane_b_before: Vec<u32> = (0..count)
        .map(|i| value_of(PrivateVfPairPlane::Oc, i))
        .collect();
    for i in 0..count {
        if plane_b_before[i] > plane_a_before[i] {
            return Err(Error::Custom(format!(
                "plane B[{}] raw {} > plane A[{}] raw {} — cross-plane invariant already \
                 violated; run reset-private-vftable-offset before paired writes",
                start + 80 + i,
                plane_b_before[i],
                start + i,
                plane_a_before[i]
            )));
        }
    }
    let mut report = PrivateVfPairReport {
        bank,
        start,
        count,
        value_raw,
        plane_a_before,
        plane_b_before,
        writes: Vec::new(),
    };
    // phase 0: the raising-A writes (only where the demand exceeds A);
    // phase 1: the B writes (every point whose B differs from the demand)
    for phase in 0..2usize {
        for i in 0..count {
            let raise_a = plan_private_vf_oc_order(
                report.plane_a_before[i],
                report.plane_b_before[i],
                value_raw,
            );
            let (write_a, plane) = match (phase, raise_a) {
                (0, Some(true)) => (true, PrivateVfPairPlane::PreOc),
                (1, _) => (false, PrivateVfPairPlane::Oc),
                _ => continue,
            };
            if !write_a && report.plane_b_before[i] == value_raw {
                continue; // B already at the demand
            }
            let (b, idx) = plane.record_index(bank, start, i);
            let retained = run(
                target,
                SetNvapiVfpPointPrivate {
                    bank: b,
                    idx,
                    freq_mode: true,
                    value: value_raw,
                },
            )?
            .output;
            let Some(retained_raw) = retained else {
                return Err(Error::Custom(format!(
                    "paired plane write not supported at bank{b} #{idx}"
                )));
            };
            report.writes.push(PrivateVfPairWrite {
                plane,
                bank: b,
                index: idx,
                retained_raw: Some(retained_raw),
            });
        }
    }
    Ok(report)
}

/// Global driver frame-rate limiter read (DRS setting 0x10834FEE — the exact
/// path AB 19412's Framerate Limit uses). Driver-wide registry read: no GPU
/// state is touched, the target is only the conventional pipeline anchor.
/// `None` = unset (or GetSetting refused — AB-faithful).
#[derive(Clone, Copy, Debug)]
pub struct QueryNvapiFramerateLimit;

impl GpuOperation for QueryNvapiFramerateLimit {
    type Output = ::nvapi::FramerateLimitProbe;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiFramerateLimit
    }

    fn run(&self, _target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        ::nvapi::framerate_limit_probe().map_err(Error::from)
    }
}

/// Global driver frame-rate limiter write (DRS registry, persists via
/// SaveSettings; effective on new 3D contexts). `fps: None` deletes the
/// setting. This is a driver-profile write, not a hardware state write, but
/// it IS global and persistent — `force` is required as the intent gate.
#[derive(Clone, Copy, Debug)]
pub struct SetNvapiFramerateLimit {
    pub fps: Option<u32>,
    pub force: bool,
}

impl GpuOperation for SetNvapiFramerateLimit {
    type Output = AppliedValue<Option<u32>>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiFramerateLimit
    }

    fn run(&self, _target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        if !self.force {
            return Err(Error::Custom(
                "refused: set-framerate-limit persists into the driver profile registry (global, survives reboot). Re-run with --force".to_owned(),
            ));
        }
        nvapi::set_framerate_limit(self.fps).map_err(|e| match e {
            nvapi::Error::Nvapi(err) if err.status == nvapi::Status::SettingNotFound => Error::Custom(
                "driver has no DRS setting 0x10834FEE (the legacy Frame Rate Limiter surface AB 19412 drives; NVAPI_SETTING_NOT_FOUND): this driver branch does not carry it — NVIDIA App's Max Frame Rate (FRL2) is the modern equivalent".to_owned(),
            ),
            other => Error::from(other),
        })?;
        Ok(AppliedValue {
            requested: self.fps,
            applied: self.fps,
        })
    }
}

/// Parameters of one I2C transaction over NVAPI (the AB/VRM tooling
/// transport). Reads are the diagnostics path; writes are card-level
/// hardware writes gated behind `--force`.
#[derive(Clone, Debug)]
pub struct NvapiI2cTransaction {
    pub display_mask: u32,
    pub port: Option<u8>,
    pub port_is_ddc: bool,
    pub address: u8,
    pub register: Vec<u8>,
    pub length: usize,
    pub speed_khz: u32,
}

impl NvapiI2cTransaction {
    fn speed(&self) -> nvapi::sys::i2c::I2cSpeed {
        match self.speed_khz {
            3 => nvapi::sys::i2c::I2cSpeed::_3Khz,
            10 => nvapi::sys::i2c::I2cSpeed::_10Khz,
            33 => nvapi::sys::i2c::I2cSpeed::_33Khz,
            100 => nvapi::sys::i2c::I2cSpeed::_100Khz,
            200 => nvapi::sys::i2c::I2cSpeed::_200Khz,
            400 => nvapi::sys::i2c::I2cSpeed::_400Khz,
            _ => nvapi::sys::i2c::I2cSpeed::Default,
        }
    }
}

/// I2C read (up to `length` bytes from `address`[:`register`]).
#[derive(Clone, Debug)]
pub struct QueryNvapiI2cRead(pub NvapiI2cTransaction);

impl GpuOperation for QueryNvapiI2cRead {
    type Output = Vec<u8>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryNvapiI2cRead
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        let gpu = target.nvapi()?;
        let tx = &self.0;
        let mut buffer = vec![0u8; tx.length];
        let read = gpu
            .inner()
            .i2c_read(
                tx.display_mask,
                tx.port,
                tx.port_is_ddc,
                tx.address,
                &tx.register,
                &mut buffer,
                tx.speed(),
            )
            .map_err(Error::from)?;
        buffer.truncate(read);
        Ok(buffer)
    }
}

/// I2C write — raw bytes onto the bus. Highest-risk surface in this crate
/// (VRM controllers, EEPROMs live on these buses); `force` required.
#[derive(Clone, Debug)]
pub struct SetNvapiI2cWrite {
    pub transaction: NvapiI2cTransaction,
    pub bytes: Vec<u8>,
    pub force: bool,
}

impl GpuOperation for SetNvapiI2cWrite {
    type Output = Vec<u8>;

    fn kind(&self) -> OperationKind {
        OperationKind::SetNvapiI2cWrite
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        if !self.force {
            return Err(Error::Custom(
                "refused: I2C write drives card-level hardware (VRM/EEPROM buses). Re-run with --force".to_owned(),
            ));
        }
        let gpu = target.nvapi()?;
        let tx = &self.transaction;
        gpu.inner()
            .i2c_write(
                tx.display_mask,
                tx.port,
                tx.port_is_ddc,
                tx.address,
                &tx.register,
                &self.bytes,
                tx.speed(),
            )
            .map_err(Error::from)?;
        Ok(self.bytes.clone())
    }
}

// ── vBIOS 注册表 override（vix loader 车道，2026-11 mVolt BIOS-override RE）──
//
// 机制：GPU 显示类驱动键 Class\{4d36e968-...}\NNNN 下的 `vbios` REG_BINARY
// 存镜像字节链（非路径），驱动初始化时读取（616.56+）。默认模式需 Windows
// 完整重启生效；GSP 固件模式（EnableGpuFirmware=0x11）下设备禁用/启用即
// 可。仅校验镜像 checksum + PCI ID，不验签名。

/// 电压墙定位（按镜像族分派：GB20x → 3x Turing/Ampere/Ada）。
/// 返回 (镜像内偏移, µV) 写入点列表。
#[cfg(all(windows, feature = "vbios-override"))]
fn locate_wall_writes_any_family(
    data: &[u8],
    role: crate::vbios::tables_v3::RailRole,
    millivolts: f64,
) -> Result<Vec<(usize, f32)>, Error> {
    if let Ok(gb) = crate::vbios::gb20x::parse_layout(data) {
        let patches = crate::vbios::gb20x::locate_voltage_wall_writes(data, &gb, role, millivolts)?;
        return Ok(patches.into_iter().flat_map(|p| p.writes).collect());
    }
    let Some((family, _)) = crate::vbios::tables_v3::detect_family(data) else {
        return Err(Error::from(
            "volt wall: image family unrecognized (neither GB20x nor 3x)",
        ));
    };
    let ctx = crate::vbios::tables_v3::TableContext::new(data, family)
        .map_err(|e| Error::from(format!("volt wall: 3x context ({e})")))?;
    let patches =
        crate::vbios::tables_v3::locate_voltage_wall_writes(data, &ctx, role, millivolts)?;
    Ok(patches.into_iter().flat_map(|p| p.writes).collect())
}

/// 电压墙就地应用（按镜像族分派；整镜像车道）。
#[cfg(any(
    test,
    feature = "linux-vbios",
    all(windows, feature = "vbios-override")
))]
pub(crate) fn patch_wall_any_family(
    img: &mut [u8],
    role: crate::vbios::tables_v3::RailRole,
    millivolts: f64,
) -> Result<(), Error> {
    if let Ok(gb) = crate::vbios::gb20x::parse_layout(img) {
        return crate::vbios::gb20x::patch_voltage_wall_millivolts(img, &gb, role, millivolts)
            .map(|_| ())
            .map_err(Error::from);
    }
    let Some((family, _)) = crate::vbios::tables_v3::detect_family(img) else {
        return Err(Error::from(
            "volt wall: image family unrecognized (neither GB20x nor 3x)",
        ));
    };
    let ctx = crate::vbios::tables_v3::TableContext::new(img, family)
        .map_err(|e| Error::from(format!("volt wall: 3x context ({e})")))?;
    crate::vbios::tables_v3::patch_voltage_wall_millivolts(img, &ctx, role, millivolts)
        .map(|_| ())
        .map_err(Error::from)
}

/// 任意 Policies 行的 min/default/max 写面（3x；GB20x 该表几何未审）。
#[cfg(any(
    test,
    feature = "linux-vbios",
    all(windows, feature = "vbios-override")
))]
pub(crate) fn patch_power_policy_override_any_family(
    img: &mut [u8],
    over: &PowerPolicyOverride,
) -> Result<Vec<crate::vbios::tables_v3::PowerPolicyFieldWrite>, Error> {
    if crate::vbios::gb20x::parse_layout(img).is_ok() {
        return Err(Error::from(
            "power-policy: GB20x power-policy writer is not implemented (3x only)",
        ));
    }
    let Some((family, _)) = crate::vbios::tables_v3::detect_family(img) else {
        return Err(Error::from(
            "power-policy: image family unrecognized (3x Turing/Ampere/Ada only)",
        ));
    };
    let ctx = crate::vbios::tables_v3::TableContext::new(img, family)?;
    let (minimum, default, maximum) = power_policy_override_milli(over);
    crate::vbios::tables_v3::patch_power_policy_override(
        img, &ctx, over.row, minimum, default, maximum,
    )
    .map_err(Error::from)
}

/// fragment 车道：只定位 Policies 行字段，不写。
#[cfg(all(windows, feature = "vbios-override"))]
fn locate_power_policy_override_any_family(
    img: &[u8],
    over: &PowerPolicyOverride,
) -> Result<Vec<crate::vbios::tables_v3::PowerPolicyFieldWrite>, Error> {
    if crate::vbios::gb20x::parse_layout(img).is_ok() {
        return Err(Error::from(
            "power-policy: GB20x power-policy writer is not implemented (3x only)",
        ));
    }
    let Some((family, _)) = crate::vbios::tables_v3::detect_family(img) else {
        return Err(Error::from(
            "power-policy: image family unrecognized (3x Turing/Ampere/Ada only)",
        ));
    };
    let ctx = crate::vbios::tables_v3::TableContext::new(img, family)?;
    let (minimum, default, maximum) = power_policy_override_milli(over);
    crate::vbios::tables_v3::locate_power_policy_override(
        img, &ctx, over.row, minimum, default, maximum,
    )
    .map_err(Error::from)
}

/// CLK_DOMAIN delta range（BIT_C[2] / GV HAL row）的统一返回类型。
/// 3x（Turing/Ampere/Ada）走 `tables_v3` 的 v0x35/v0x40 表；Pascal
/// （GP100/P100 v0x10）走 `legacy::find_clock_domain_gate`。GB20x 的
/// clock-range 写面尚未实装，fail closed。
#[cfg(any(
    test,
    feature = "linux-vbios",
    all(windows, feature = "vbios-override")
))]
pub(crate) fn patch_vf_offset_range_any_family(
    img: &mut [u8],
    domain: usize,
    min_mhz: i16,
    max_mhz: i16,
) -> Result<crate::vbios::tables_v3::ClockRangeDeltaPatch, Error> {
    if crate::vbios::gb20x::parse_layout(img).is_ok() {
        return Err(Error::from(
            "vf-offset-range: GB20x clock-range writer is not implemented (3x or Pascal only)",
        ));
    }
    if let Some((family, _)) = crate::vbios::tables_v3::detect_family(img) {
        let ctx = crate::vbios::tables_v3::TableContext::new(img, family)?;
        return crate::vbios::tables_v3::patch_clock_range_delta(
            img, &ctx, domain, min_mhz, max_mhz,
        )
        .map_err(Error::from);
    }
    if domain != 0 {
        return Err(Error::from(
            "vf-offset-range: Pascal v0x10 gate only exposes domain 0 (GPC)",
        ));
    }
    let p = crate::vbios::legacy::patch_clock_domain_gate(img, min_mhz, max_mhz)?;
    Ok(crate::vbios::tables_v3::ClockRangeDeltaPatch {
        row: p.row,
        domain: "GPC",
        minimum_offset: p.minimum_offset,
        maximum_offset: p.maximum_offset,
        old_min_mhz: p.old_min_mhz,
        old_max_mhz: p.old_max_mhz,
        new_min_mhz: p.new_min_mhz,
        new_max_mhz: p.new_max_mhz,
    })
}

/// fragment 车道：只定位，不写（片段由驱动 apply）。
#[cfg(all(windows, feature = "vbios-override"))]
fn locate_vf_offset_range_any_family(
    img: &[u8],
    domain: usize,
) -> Result<crate::vbios::tables_v3::ClockRangeDeltaPatch, Error> {
    if crate::vbios::gb20x::parse_layout(img).is_ok() {
        return Err(Error::from(
            "vf-offset-range: GB20x clock-range writer is not implemented (3x or Pascal only)",
        ));
    }
    if let Some((family, _)) = crate::vbios::tables_v3::detect_family(img) {
        let ctx = crate::vbios::tables_v3::TableContext::new(img, family)?;
        return crate::vbios::tables_v3::locate_clock_range_delta(img, &ctx, domain)
            .map_err(Error::from);
    }
    if domain != 0 {
        return Err(Error::from(
            "vf-offset-range: Pascal v0x10 gate only exposes domain 0 (GPC)",
        ));
    }
    let p = crate::vbios::legacy::plan_clock_domain_gate(img, 0, 0)?;
    Ok(crate::vbios::tables_v3::ClockRangeDeltaPatch {
        row: p.row,
        domain: "GPC",
        minimum_offset: p.minimum_offset,
        maximum_offset: p.maximum_offset,
        old_min_mhz: p.old_min_mhz,
        old_max_mhz: p.old_max_mhz,
        new_min_mhz: p.new_min_mhz,
        new_max_mhz: p.new_max_mhz,
    })
}

/// 目标适配器解析结果（instance_id + 描述）。
#[cfg(all(windows, feature = "vbios-override"))]
pub fn match_nvidia_adapter(target: &GpuTarget<'_>) -> Result<(String, String), Error> {
    let adapters = crate::vbios_override::enumerate_display_adapters()?;
    let nvidia: Vec<_> = adapters.into_iter().filter(|a| a.is_nvidia).collect();
    if nvidia.is_empty() {
        return Err(Error::from("no NVIDIA display adapters (SetupDi)"));
    }
    // PCI BDF 精确匹配（NvAPI bus id / slot ↔ 实例路径 BUS_xx&DEV_xx）。
    let (bus, slot) = match target.nvapi()?.info() {
        Ok(info) => (Some(info.bus.id), Some(info.bus.slot_id)),
        Err(_) => (None, None),
    };
    if let (Some(bus), Some(slot)) = (bus, slot)
        && let Some(a) = nvidia
            .iter()
            .find(|a| u32::from(a.bus) == bus && u32::from(a.device) == slot)
    {
        return Ok((a.instance_id.clone(), a.description.clone()));
    }
    if nvidia.len() == 1 {
        return Ok((nvidia[0].instance_id.clone(), nvidia[0].description.clone()));
    }
    let list: Vec<String> = nvidia
        .iter()
        .map(|a| {
            format!(
                "  {:02x}:{:02x}.{} {} {}",
                a.bus, a.device, a.func, a.instance_id, a.description
            )
        })
        .collect();
    Err(Error::from(format!(
        "multiple NVIDIA adapters and BDF match failed (nvapi bus={bus:?} slot={slot:?}); pass --gpu matching one:\n{}",
        list.join("\n")
    )))
}

/// Rewrite the romOverride chain from a raw snapshot, then read it back.
/// Any write failure is returned in the error list rather than swallowed; a
/// readback mismatch is reported as a failed restore too (G44/F7).
#[cfg(all(windows, feature = "vbios-override"))]
fn restore_romoverride_chain_snapshot(
    instance_id: &str,
    previous_fragments: &[Vec<u8>],
) -> Vec<String> {
    let mut errs = Vec::new();
    if let Err(e) =
        crate::vbios_override::write_romoverride_fragments(instance_id, previous_fragments)
    {
        errs.push(format!("romOverride restore: {e}"));
    }
    match crate::vbios_override::read_romoverride_fragments(instance_id) {
        Ok(now) => {
            let raw: Vec<Vec<u8>> = now.into_iter().map(|f| f.raw).collect();
            if raw != previous_fragments {
                errs.push("romOverride chain readback differs from snapshot".to_string());
            }
        }
        Err(e) => errs.push(format!("romOverride chain readback failed: {e}")),
    }
    errs
}

/// Restore both VBIOS override surfaces (whole-image value + romOverride
/// chain) from snapshots and verify each readback. Returns every failed
/// step; an empty vector means the previous registry state is confirmed back.
#[cfg(all(windows, feature = "vbios-override"))]
fn restore_vbios_snapshot(
    instance_id: &str,
    previous_override: Option<&[u8]>,
    previous_fragments: &[Vec<u8>],
) -> Vec<String> {
    let mut errs = restore_romoverride_chain_snapshot(instance_id, previous_fragments);
    match previous_override {
        Some(prev) => {
            if let Err(e) = crate::vbios_override::write_override(instance_id, prev) {
                errs.push(format!("vbios restore: {e}"));
            }
        }
        None => {
            if let Err(e) = crate::vbios_override::delete_vbios_value(instance_id) {
                errs.push(format!("vbios delete: {e}"));
            }
        }
    }
    match crate::vbios_override::read_override(instance_id) {
        Ok(now) if now.as_deref() == previous_override => {}
        Ok(_) => errs.push("vbios readback differs from snapshot".to_string()),
        Err(e) => errs.push(format!("vbios readback failed: {e}")),
    }
    errs
}

#[cfg(all(windows, feature = "vbios-override"))]
fn prefix_hex(bytes: &[u8], n: usize) -> String {
    bytes.iter().take(n).map(|b| format!("{b:02x}")).collect()
}

/// 读取 vix 车道 `vbios` override 状态（每适配器：存在性/大小/前 32B）。
/// 读面；不需要管理员（驱动键对 Users 可读）。
#[derive(Clone, Copy, Debug)]
pub struct QueryVbiosOverrideStatus;

impl GpuOperation for QueryVbiosOverrideStatus {
    type Output = Vec<super::result::VbiosOverrideAdapterStatus>;

    fn kind(&self) -> OperationKind {
        OperationKind::QueryVbiosOverrideStatus
    }

    fn run(&self, _target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        #[cfg(all(windows, feature = "vbios-override"))]
        {
            let adapters = crate::vbios_override::enumerate_display_adapters()?;
            let out = adapters
                .into_iter()
                .map(|a| {
                    let session = crate::vbios_override::read_session_state(&a.instance_id);
                    let mut read_errors: Vec<String> = Vec::new();
                    let romoverride =
                        match crate::vbios_override::read_romoverride_fragments(&a.instance_id) {
                            Ok(v) => v,
                            Err(e) => {
                                read_errors.push(format!("romOverride: {e}"));
                                Vec::new()
                            }
                        };
                    let (len, prefix) = match crate::vbios_override::read_override(&a.instance_id) {
                        Ok(Some(v)) => (Some(v.len()), Some(prefix_hex(&v, 32))),
                        Ok(None) => (None, None),
                        Err(e) => {
                            read_errors.push(format!("vbios: {e}"));
                            (None, None)
                        }
                    };
                    let err = (!read_errors.is_empty()).then(|| read_errors.join("; "));
                    super::result::VbiosOverrideAdapterStatus {
                        instance_id: a.instance_id,
                        description: a.description,
                        is_nvidia: a.is_nvidia,
                        bus: a.bus,
                        device: a.device,
                        func: a.func,
                        override_len: len,
                        override_prefix_hex: prefix,
                        read_error: err,
                        session_vbios_source: session.as_ref().map(|s| s.vbios_source),
                        session_vbios_len: session.as_ref().map(|s| s.session_vbios_len),
                        mvolt_romoverride_present: session
                            .as_ref()
                            .map(|s| s.mvolt_romoverride_present),
                        romoverride_fragments: romoverride
                            .into_iter()
                            .map(|f| super::result::VbiosRomOverrideFragment {
                                name: f.name,
                                version_gate_a: f.version_gate_a,
                                version_gate_b: f.version_gate_b,
                                offset: f.offset,
                                len: f.len,
                                data_hex: f.data_hex,
                            })
                            .collect(),
                    }
                })
                .collect();
            Ok(out)
        }
        #[cfg(not(all(windows, feature = "vbios-override")))]
        {
            Err(Error::from(
                "vbios override is Windows-only (vix loader registry lane)",
            ))
        }
    }
}

/// 任意 `get-pwr-cur-info` Policies 行的 min/default/max 覆写。
/// 值单位随行：功率行 W、电流行 A（执行时 ×1000 成 mW/mA）。
#[derive(Clone, Copy, Debug)]
pub struct PowerPolicyOverride {
    /// `get-pwr-cur-info` / VBIOS `power_policy.rows[].row` 行号。
    pub row: usize,
    pub minimum: Option<f64>,
    pub default: Option<f64>,
    pub maximum: Option<f64>,
}

#[cfg(any(
    test,
    feature = "linux-vbios",
    all(windows, feature = "vbios-override")
))]
fn power_policy_override_milli(
    over: &PowerPolicyOverride,
) -> (Option<u32>, Option<u32>, Option<u32>) {
    let scale = |value: Option<f64>| value.map(|v| (v * 1000.0).round() as u32);
    (
        scale(over.minimum),
        scale(over.default),
        scale(over.maximum),
    )
}

/// 写入 `vbios` REG_BINARY override。HIGH RISK：驱动初始化时消费——默认
/// 模式重启 Windows 生效，GSP 固件模式设备禁用/启用即可。需要管理员。
#[derive(Clone, Debug)]
pub struct SetVbiosOverride {
    /// 目标功率上限（mW）：live 镜像 P+0x2C power budget 每条完整条目的
    /// peak/max 域（entry+0xA）改写后修复镜像加性校验。nvidia-smi 的
    /// Max Power Limit 源头。
    pub power_peak_mw: Option<u32>,
    /// TGP/board cap 条目的 min 域（entry+2，mW，`--power-min-w`）。
    pub power_minimum_mw: Option<u32>,
    /// TGP/board cap 条目的 default/avg 域（entry+6，mW，
    /// `--power-default`）。
    pub power_default_mw: Option<u32>,
    /// 任意 Policies 行的 min/default/max（`--power-policy INDEX:...`）。
    pub power_policy_override: Option<PowerPolicyOverride>,
    /// 外部镜像直写（vix editor patch 好的 .rom）；与 `power_peak_mw` 互斥
    /// 且优先。
    pub image: Option<Vec<u8>>,
    /// 电压墙目标（role, 毫伏）：live 镜像定位 GB20x rail×VFE 方程墙
    /// （常数墙三点同写 / 曲线墙抬 max 钳位），与 power patch 叠加。
    pub voltage_walls_mv: Vec<(crate::vbios::tables_v3::RailRole, f64)>,
    /// 温度墙目标（策略条目 index, 三温度 1/32 ℃ i16）：热策略表
    /// （P+0x50）entry+2/+4/+6 三 i16 改写——驱动节流墙源头（TU106
    /// #0 class1 [89/89/89] = 主墙）。
    pub thermal_temps: Vec<(usize, [i16; 3])>,
    /// 出厂时钟目标（clocks 表条目 index, kHz）：P+0x98 B 表 u32 频率
    /// 改写——卡面标称 boost/P0 频率源头（TU106 clocks[1] = 1650 MHz）。
    pub factory_clock_khz: Vec<(usize, i64)>,
    /// 出厂时钟偏移目标（offsets 表条目 index, kHz，可负）：P+0x98 A 表
    /// i32 改写（TU106 offsets[1] = +45 MHz）。
    pub factory_offset_khz: Vec<(usize, i64)>,
    /// 出厂时钟旗标目标（`is_clock`, 条目 index, flag 字节）：P+0x98
    /// 记录每条的 flag（TU106 clocks[1]/offsets[0] = 1，T10 全 0）。
    pub factory_flags: Vec<(bool, usize, u8)>,
    /// Pascal 任意 VP profile 上限（profile id, 三档 MHz）：0x0F 之外的
    /// P1/P2/P8 档位通用写面；`pascal_p0_limits` 是它的 0x0F 特化。
    pub pascal_profile_limits: Vec<(u8, [f64; 3])>,
    /// Pascal VPState P0 上限（三档 MHz）：VP profiles P0（id 0x0F）半
    /// MHz 直存改写——矿卡 P104-100/P102 与消费级 Pascal 的 P0 频率源头。
    pub pascal_p0_limits: Option<[f64; 3]>,
    /// Turing+/Ampere/Ada VPState P0 上限（三档 MHz）：P0 profile 的
    /// limit_raw（×4 四分之一 MHz）——`get-pstate-freq-range` P0 Core Max
    /// 的源头（T10 raw 397 → 1588 ≈ NVML 1590）。Pascal 走 pascal_p0_limits。
    pub vp_p0_limits: Option<[f64; 3]>,
    /// Turing+/Ampere/Ada 任意 VP profile 上限（profile id, 三档 MHz）：
    /// P0 之外的档位通用写面；`vp_p0_limits` 是它的 0x0F 特化。
    pub vp_profile_limits: Vec<(u8, [f64; 3])>,
    /// 风扇强制最大散热目标（channel, 自定义 level——None = 卡自身 100%）。
    pub fan_force: Vec<(usize, Option<u8>)>,
    /// PERF_CF 控制器 target 写（index, raw u32；kind1=温度阈值/kind3=µV）。
    pub perf_cf_targets: Vec<(usize, u32)>,
    /// PERF_CF 策略激活位（index, true=置 0x80/false=清）。
    pub perf_cf_policies: Vec<(usize, bool)>,
    /// Pascal GP100 ladder 顶部抬升（MHz）——P100 专用车道。
    pub pascal_ladder_mhz: Option<f64>,
    /// Turing+/Ampere/Ada VP ladder 顶部抬升（MHz）——最高频阶梯条目
    /// （两份 14 位 MHz 副本）整体抬到该值；服务器卡 P0 上限的 offset-free
    /// 参数（T10 1590→1600）。Pascal 走 `pascal_ladder_mhz`。
    pub vp_ladder_mhz: Option<f64>,
    /// GPC/V/F offset 全局门（CLK_DOMAIN delta range，i16 MHz）：原厂常见
    /// `[0,0]`，改宽后驱动才接受运行时 NVAPI/Afterburner offset。
    pub vf_offset_range: Option<(i16, i16)>,
    /// `vf_offset_range` 的 domain 索引（0=GPC）。
    pub vf_domain: usize,
    /// 只构建镜像并回传，不写注册表（`--dry-run`）：调试整镜像车道时
    /// 用 `--out` 落盘后与 stock/注册表 dump 做全量差分。
    pub dry_run: bool,
}

/// 温度墙 patch（按镜像族分派：GB20x → 3x；就地写 + 校验修复）。
#[cfg(any(
    test,
    feature = "linux-vbios",
    all(windows, feature = "vbios-override")
))]
pub(crate) fn patch_thermal_temps_any_family(
    img: &mut [u8],
    entry_index: usize,
    temps_raw: [i16; 3],
) -> Result<Vec<super::result::VbiosSurfacePatch>, Error> {
    if let Ok(gb) = crate::vbios::gb20x::parse_layout(img) {
        let p = crate::vbios::gb20x_surfaces::patch_thermal_policy_temps(
            img,
            &gb,
            entry_index,
            temps_raw,
        )?;
        return Ok(p
            .writes
            .into_iter()
            .map(|(off, old, new)| super::result::VbiosSurfacePatch {
                source: "thermal-wall".to_string(),
                offset: off,
                old_raw: i64::from(old),
                new_raw: i64::from(new),
            })
            .collect());
    }
    let Some((family, _)) = crate::vbios::tables_v3::detect_family(img) else {
        return Err(Error::from(
            "thermal wall: image family unrecognized (neither GB20x nor 3x)",
        ));
    };
    let ctx = crate::vbios::tables_v3::TableContext::new(img, family)
        .map_err(|e| Error::from(format!("thermal wall: 3x context ({e})")))?;
    let p =
        crate::vbios::tables_v3::patch_thermal_policy_temps_3x(img, &ctx, entry_index, temps_raw)?;
    Ok(p.writes
        .into_iter()
        .map(|(off, old, new)| super::result::VbiosSurfacePatch {
            source: "thermal-wall".to_string(),
            offset: off,
            old_raw: i64::from(old),
            new_raw: i64::from(new),
        })
        .collect())
}

/// 出厂时钟 patch（按镜像族分派；is_clock=false = offsets 表）。
#[cfg(any(
    test,
    feature = "linux-vbios",
    all(windows, feature = "vbios-override")
))]
pub(crate) fn patch_factory_clock_any_family(
    img: &mut [u8],
    is_clock: bool,
    entry_index: usize,
    khz: i64,
) -> Result<super::result::VbiosSurfacePatch, Error> {
    if let Ok(gb) = crate::vbios::gb20x::parse_layout(img) {
        let p = crate::vbios::gb20x_surfaces::patch_factory_clock(
            img,
            &gb,
            is_clock,
            entry_index,
            khz,
        )?;
        return Ok(super::result::VbiosSurfacePatch {
            source: if is_clock {
                "factory-clock"
            } else {
                "factory-offset"
            }
            .to_string(),
            offset: p.offset,
            old_raw: p.old_khz,
            new_raw: p.new_khz,
        });
    }
    let Some((family, _)) = crate::vbios::tables_v3::detect_family(img) else {
        return Err(Error::from(
            "factory clock: image family unrecognized (neither GB20x nor 3x)",
        ));
    };
    let ctx = crate::vbios::tables_v3::TableContext::new(img, family)
        .map_err(|e| Error::from(format!("factory clock: 3x context ({e})")))?;
    let p = crate::vbios::tables_v3::patch_factory_clock_3x(img, &ctx, is_clock, entry_index, khz)?;
    Ok(super::result::VbiosSurfacePatch {
        source: if is_clock {
            "factory-clock"
        } else {
            "factory-offset"
        }
        .to_string(),
        offset: p.offset,
        old_raw: p.old_khz,
        new_raw: p.new_khz,
    })
}

/// 出厂时钟旗标 patch（按镜像族分派；is_clock=false = offsets 表）。
/// 旗标字节在值域之前（条目 offset），是 TU106/T10 等卡上该表是否被驱动
/// 采纳的开关；`--factory-flag` 的通用写入口。
#[cfg(any(
    test,
    feature = "linux-vbios",
    all(windows, feature = "vbios-override")
))]
pub(crate) fn patch_factory_clock_flag_any_family(
    img: &mut [u8],
    is_clock: bool,
    entry_index: usize,
    flag: u8,
) -> Result<super::result::VbiosSurfacePatch, Error> {
    let (off, old) = locate_factory_clock_flag_any_family(img, is_clock, entry_index)?;
    img[off] = flag;
    crate::vbios::image_chain::repair_image_checksums(img)?;
    Ok(super::result::VbiosSurfacePatch {
        source: if is_clock {
            "factory-clock-flag"
        } else {
            "factory-offset-flag"
        }
        .to_string(),
        offset: off,
        old_raw: i64::from(old),
        new_raw: i64::from(flag),
    })
}

/// 出厂时钟旗标定位（fragment 车道）——(flag 字节 offset, 旧值)。
#[cfg(any(
    test,
    feature = "linux-vbios",
    all(windows, feature = "vbios-override")
))]
fn locate_factory_clock_flag_any_family(
    image: &[u8],
    is_clock: bool,
    entry_index: usize,
) -> Result<(usize, u8), Error> {
    if let Ok(gb) = crate::vbios::gb20x::parse_layout(image) {
        let (offsets, clocks) = crate::vbios::gb20x_surfaces::factory_clocks(image, &gb)?
            .ok_or_else(|| {
                Error::from("vbios: factory clock record not present or header unaudited")
            })?;
        let entries = if is_clock { &clocks } else { &offsets };
        let e = entries
            .iter()
            .find(|e| e.index == entry_index)
            .ok_or_else(|| {
                Error::from(format!(
                    "vbios: factory clock entry {entry_index} not found (0..{})",
                    entries.len()
                ))
            })?;
        return Ok((e.offset, e.flag));
    }
    let Some((family, _)) = crate::vbios::tables_v3::detect_family(image) else {
        return Err(Error::from(
            "factory clock flag: image family unrecognized (neither GB20x nor 3x)",
        ));
    };
    let ctx = crate::vbios::tables_v3::TableContext::new(image, family)
        .map_err(|e| Error::from(format!("factory clock flag: 3x context ({e})")))?;
    let (offsets, clocks) =
        crate::vbios::tables_v3::factory_clocks(image, &ctx)?.ok_or_else(|| {
            Error::from("vbios: factory clock record not present or header unaudited")
        })?;
    let entries = if is_clock { &clocks } else { &offsets };
    let e = entries
        .iter()
        .find(|e| e.index == entry_index)
        .ok_or_else(|| {
            Error::from(format!(
                "vbios: factory clock entry {entry_index} not found (0..{})",
                entries.len()
            ))
        })?;
    Ok((e.offset, e.flag))
}

/// 风扇强制最大散热 patch（按镜像族分派：GB20x → 3x）。
#[cfg(any(
    test,
    feature = "linux-vbios",
    all(windows, feature = "vbios-override")
))]
pub(crate) fn patch_fan_force_any_family(
    img: &mut [u8],
    channel: usize,
    level: Option<u8>,
    rpm: Option<u16>,
) -> Result<Vec<super::result::VbiosSurfacePatch>, Error> {
    if let Ok(gb) = crate::vbios::gb20x::parse_layout(img) {
        let p = crate::vbios::gb20x_surfaces::patch_fan_force(img, &gb, channel, level, rpm)?;
        return Ok(p
            .writes
            .into_iter()
            .map(|(off, old, new)| super::result::VbiosSurfacePatch {
                source: "fan-force".to_string(),
                offset: off,
                old_raw: i64::from(old),
                new_raw: i64::from(new),
            })
            .collect());
    }
    let Some((family, _)) = crate::vbios::tables_v3::detect_family(img) else {
        return Err(Error::from(
            "fan force: image family unrecognized (neither GB20x nor 3x)",
        ));
    };
    let ctx = crate::vbios::tables_v3::TableContext::new(img, family)
        .map_err(|e| Error::from(format!("fan force: 3x context ({e})")))?;
    let p = crate::vbios::tables_v3::patch_fan_force(img, &ctx, channel, level, rpm)?;
    Ok(p.writes
        .into_iter()
        .map(|(off, old, new)| super::result::VbiosSurfacePatch {
            source: "fan-force".to_string(),
            offset: off,
            old_raw: i64::from(old),
            new_raw: i64::from(new),
        })
        .collect())
}

/// PERF_CF 控制器 target patch（按镜像族分派）。
#[cfg(any(
    test,
    feature = "linux-vbios",
    all(windows, feature = "vbios-override")
))]
pub(crate) fn patch_perf_cf_target_any_family(
    img: &mut [u8],
    controller_index: usize,
    target_raw: u32,
) -> Result<super::result::VbiosSurfacePatch, Error> {
    if let Ok(gb) = crate::vbios::gb20x::parse_layout(img) {
        let p = crate::vbios::gb20x_surfaces::patch_perf_cf_target(
            img,
            &gb,
            controller_index,
            target_raw,
        )?;
        return Ok(super::result::VbiosSurfacePatch {
            source: "perf-cf-target".to_string(),
            offset: p.offset,
            old_raw: i64::from(p.old_raw),
            new_raw: i64::from(p.new_raw),
        });
    }
    let Some((family, _)) = crate::vbios::tables_v3::detect_family(img) else {
        return Err(Error::from(
            "perf-cf: image family unrecognized (neither GB20x nor 3x)",
        ));
    };
    let ctx = crate::vbios::tables_v3::TableContext::new(img, family)
        .map_err(|e| Error::from(format!("perf-cf: 3x context ({e})")))?;
    let p =
        crate::vbios::tables_v3::patch_perf_cf_target_3x(img, &ctx, controller_index, target_raw)?;
    Ok(super::result::VbiosSurfacePatch {
        source: "perf-cf-target".to_string(),
        offset: p.offset,
        old_raw: i64::from(p.old_raw),
        new_raw: i64::from(p.new_raw),
    })
}

/// PERF_CF 策略激活位 patch（按镜像族分派）。
#[cfg(any(
    test,
    feature = "linux-vbios",
    all(windows, feature = "vbios-override")
))]
pub(crate) fn patch_perf_cf_policy_any_family(
    img: &mut [u8],
    policy_index: usize,
    active: bool,
) -> Result<super::result::VbiosSurfacePatch, Error> {
    if let Ok(gb) = crate::vbios::gb20x::parse_layout(img) {
        let p = crate::vbios::gb20x_surfaces::patch_perf_cf_policy(img, &gb, policy_index, active)?;
        return Ok(super::result::VbiosSurfacePatch {
            source: "perf-cf-policy".to_string(),
            offset: p.offset,
            old_raw: i64::from(p.old_flags),
            new_raw: i64::from(p.new_flags),
        });
    }
    let Some((family, _)) = crate::vbios::tables_v3::detect_family(img) else {
        return Err(Error::from(
            "perf-cf: image family unrecognized (neither GB20x nor 3x)",
        ));
    };
    let ctx = crate::vbios::tables_v3::TableContext::new(img, family)
        .map_err(|e| Error::from(format!("perf-cf: 3x context ({e})")))?;
    let p = crate::vbios::tables_v3::patch_perf_cf_policy_3x(img, &ctx, policy_index, active)?;
    Ok(super::result::VbiosSurfacePatch {
        source: "perf-cf-policy".to_string(),
        offset: p.offset,
        old_raw: i64::from(p.old_flags),
        new_raw: i64::from(p.new_flags),
    })
}

/// Pascal VP profile 上限 patch（就地写 + 校验修复）。
#[cfg(any(
    test,
    feature = "linux-vbios",
    all(windows, feature = "vbios-override")
))]
pub(crate) fn patch_pascal_profile_any_family(
    img: &mut [u8],
    profile_id: u8,
    limits_mhz: [f64; 3],
) -> Result<Vec<super::result::VbiosSurfacePatch>, Error> {
    let patches = crate::vbios::legacy::patch_pascal_profile_limits(img, profile_id, limits_mhz)?;
    Ok(patches
        .into_iter()
        .map(|p| super::result::VbiosSurfacePatch {
            source: if profile_id == 0x0F {
                "pascal-p0".to_string()
            } else {
                format!("pascal-profile-{profile_id:02x}")
            },
            offset: p.field_offset,
            old_raw: i64::from(p.old_raw),
            new_raw: i64::from(p.new_raw),
        })
        .collect())
}

/// Pascal P0 上限 patch——[`patch_pascal_profile_any_family`] 的 0x0F 特化。
#[cfg(any(
    test,
    feature = "linux-vbios",
    all(windows, feature = "vbios-override")
))]
pub(crate) fn patch_pascal_p0_any_family(
    img: &mut [u8],
    limits_mhz: [f64; 3],
) -> Result<Vec<super::result::VbiosSurfacePatch>, Error> {
    patch_pascal_profile_any_family(img, 0x0F, limits_mhz)
}

/// Pascal VP profile 定位（fragment 车道）——返回 (offset, current raw) ×3。
#[cfg(all(windows, feature = "vbios-override"))]
fn locate_pascal_profile_any_family(
    image: &[u8],
    profile_id: u8,
) -> Result<Vec<(usize, u16)>, Error> {
    let tables = crate::vbios::legacy::find_vp_tables(image);
    let table = tables
        .iter()
        .find(|t| !t.profiles.is_empty())
        .ok_or_else(|| {
            Error::from(
                "vbios: no VP profile array in any image (P100-style ladder-only variant is not covered by this lane)",
            )
        })?;
    if table.generation != crate::vbios::legacy::VpGeneration::Pascal {
        return Err(Error::from(
            "vbios: Pascal profile lane requires a Pascal VP table; use --vp-profile",
        ));
    }
    let profile = table
        .profiles
        .iter()
        .find(|p| p.id == profile_id)
        .ok_or_else(|| {
            Error::from(format!(
                "vbios: no profile 0x{profile_id:02X} in the Pascal VP table"
            ))
        })?;
    let field_off = table.generation.profile_field_offsets();
    Ok([field_off[0], field_off[1], field_off[4]]
        .iter()
        .map(|&fo| {
            let off = profile.offset + fo;
            (off, u16::from_le_bytes([image[off], image[off + 1]]))
        })
        .collect())
}

/// Pascal P0 定位——[`locate_pascal_profile_any_family`] 的 0x0F 特化。
#[cfg(all(windows, feature = "vbios-override"))]
fn locate_pascal_p0_any_family(image: &[u8]) -> Result<Vec<(usize, u16)>, Error> {
    locate_pascal_profile_any_family(image, 0x0F)
}

/// 风扇强制定位（fragment 车道）——(offset, current, new) 混排
/// （levels 1B / rpms 2B，调用方按值域选字节宽度）。
#[cfg(all(windows, feature = "vbios-override"))]
fn locate_fan_force_any_family(
    image: &[u8],
    channel: usize,
    level: Option<u8>,
) -> Result<Vec<(usize, u16, u32)>, Error> {
    // 两族 row 类型不同——按族内联读取所需字节。
    let fan = if let Ok(gb) = crate::vbios::gb20x::parse_layout(image) {
        let rows = crate::vbios::gb20x_surfaces::fan_coolers(image, &gb)?;
        rows.map(|rs| {
            rs.iter()
                .map(|r| {
                    (
                        r.index,
                        r.offset,
                        r.policy_offset,
                        r.level_maximum,
                        r.rpm_maximum,
                    )
                })
                .collect::<Vec<_>>()
        })
    } else {
        let Some((family, _)) = crate::vbios::tables_v3::detect_family(image) else {
            return Err(Error::from(
                "fan force: image family unrecognized (neither GB20x nor 3x)",
            ));
        };
        let ctx = crate::vbios::tables_v3::TableContext::new(image, family)
            .map_err(|e| Error::from(format!("fan force: 3x context ({e})")))?;
        crate::vbios::tables_v3::fan_tables(image, &ctx)?.map(|rep| {
            rep.rows
                .iter()
                .map(|r| {
                    (
                        r.index,
                        r.cooler_offset,
                        r.policy_offset,
                        r.level_maximum,
                        r.rpm_maximum,
                    )
                })
                .collect::<Vec<_>>()
        })
    };
    let fan = fan.ok_or_else(|| Error::from("vbios: fan tables not present"))?;
    let (_, cooler_off, policy_off, level_max, rpm_max) = fan
        .iter()
        .find(|(i, ..)| *i == channel)
        .copied()
        .ok_or_else(|| {
            Error::from(format!(
                "vbios: fan channel {channel} not found (channels: {})",
                fan.iter()
                    .map(|(i, ..)| i.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            ))
        })?;
    let level = level.unwrap_or(level_max);
    let mut out = Vec::new();
    for i in 0..3 {
        let off = policy_off + 14 + i;
        out.push((off, u16::from(image[off]), u32::from(level)));
    }
    for i in 0..3 {
        let off = policy_off + 20 + 4 * i;
        let cur = u16::from(image[off]) | (u16::from(image[off + 1]) << 8);
        out.push((off, cur, u32::from(rpm_max)));
    }
    let rpm_off = cooler_off + 16;
    let cur = u16::from(image[rpm_off]) | (u16::from(image[rpm_off + 1]) << 8);
    if rpm_max > cur {
        out.push((rpm_off, cur, u32::from(rpm_max)));
    }
    Ok(out)
}

/// 温度墙定位（fragment 车道：只定位不改写）——返回 (offset, current) ×3。
#[cfg(all(windows, feature = "vbios-override"))]
fn locate_thermal_temps_any_family(
    image: &[u8],
    entry_index: usize,
) -> Result<Vec<(usize, i16)>, Error> {
    // 两族条目类型不同——分支内归一化成 (index, entry offset)。
    let listing: Vec<(usize, usize)> = if let Ok(gb) = crate::vbios::gb20x::parse_layout(image) {
        let es = crate::vbios::gb20x_surfaces::thermal_policies(image, &gb)?
            .ok_or_else(|| Error::from("vbios: thermal policy table not present"))?;
        es.iter().map(|e| (e.index, e.offset)).collect()
    } else {
        let Some((family, _)) = crate::vbios::tables_v3::detect_family(image) else {
            return Err(Error::from(
                "thermal wall: image family unrecognized (neither GB20x nor 3x)",
            ));
        };
        let ctx = crate::vbios::tables_v3::TableContext::new(image, family)
            .map_err(|e| Error::from(format!("thermal wall: 3x context ({e})")))?;
        let es = crate::vbios::tables_v3::thermal_policies(image, &ctx)?
            .ok_or_else(|| Error::from("vbios: thermal policy table not present"))?;
        es.iter().map(|e| (e.index, e.offset)).collect()
    };
    let e_offset = listing
        .iter()
        .find(|(i, _)| *i == entry_index)
        .map(|(_, o)| *o)
        .ok_or_else(|| {
            Error::from(format!(
                "vbios: thermal policy entry {entry_index} not found (populated: {})",
                listing
                    .iter()
                    .map(|(i, _)| i.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            ))
        })?;
    Ok((0..3)
        .map(|i| {
            let off = e_offset + 2 + 2 * i;
            (off, i16::from_le_bytes([image[off], image[off + 1]]))
        })
        .collect())
}

/// 出厂时钟定位（fragment 车道）——返回 (value offset, current kHz)。
#[cfg(all(windows, feature = "vbios-override"))]
fn locate_factory_clock_any_family(
    image: &[u8],
    is_clock: bool,
    entry_index: usize,
) -> Result<(usize, i64), Error> {
    // 两族条目类型不同——分支内归一化成 (index, value offset, current kHz)。
    let listing: Vec<(usize, usize, i64)> = if let Ok(gb) = crate::vbios::gb20x::parse_layout(image)
    {
        let (offs, cls) =
            crate::vbios::gb20x_surfaces::factory_clocks(image, &gb)?.ok_or_else(|| {
                Error::from("vbios: factory clock record not present or header unaudited")
            })?;
        let es = if is_clock { &cls } else { &offs };
        es.iter().map(|e| (e.index, e.offset + 1, e.khz)).collect()
    } else {
        let Some((family, _)) = crate::vbios::tables_v3::detect_family(image) else {
            return Err(Error::from(
                "factory clock: image family unrecognized (neither GB20x nor 3x)",
            ));
        };
        let ctx = crate::vbios::tables_v3::TableContext::new(image, family)
            .map_err(|e| Error::from(format!("factory clock: 3x context ({e})")))?;
        let (offs, cls) =
            crate::vbios::tables_v3::factory_clocks(image, &ctx)?.ok_or_else(|| {
                Error::from("vbios: factory clock record not present or header unaudited")
            })?;
        let es = if is_clock { &cls } else { &offs };
        es.iter().map(|e| (e.index, e.offset + 1, e.khz)).collect()
    };
    let hit = listing
        .iter()
        .find(|(i, _, _)| *i == entry_index)
        .ok_or_else(|| {
            Error::from(format!(
                "vbios: factory clock entry {entry_index} not found (0..{})",
                listing.len()
            ))
        })?;
    Ok((hit.1, hit.2))
}

impl GpuOperation for SetVbiosOverride {
    type Output = super::result::VbiosOverrideApply;

    fn kind(&self) -> OperationKind {
        OperationKind::SetVbiosOverride
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        #[cfg(all(windows, feature = "vbios-override"))]
        {
            let (instance_id, description) = match_nvidia_adapter(target)?;
            let (image, patched, thermal_patches, factory_clock_patches) = if let Some(bytes) =
                &self.image
            {
                if bytes.len() < 512 || bytes[..2] != [0x55, 0xAA] {
                    // vix 接受的是从 legacy image 起的镜像链；55 AA 不在 0
                    // 处的（如带前置头的 dump）直接拒绝，避免写废值。
                    return Err(Error::from(
                        "set-vbios-override: --image must start with the 55 AA legacy image",
                    ));
                }
                (bytes.clone(), Vec::new(), Vec::new(), Vec::new())
            } else {
                let mut img = target
                    .nvapi()?
                    .vbios_image_detailed()
                    .map_err(Error::from)?
                    .bytes;
                let mut patched = Vec::new();
                if let Some(peak) = self.power_peak_mw {
                    patched = crate::vbios::power_p2::patch_power_budget_peak_mw(&mut img, peak)?;
                }
                for (role, mv) in &self.voltage_walls_mv {
                    patch_wall_any_family(&mut img, *role, *mv)?;
                }
                let mut thermal_patches = Vec::new();
                for (entry_index, temps) in &self.thermal_temps {
                    thermal_patches.extend(patch_thermal_temps_any_family(
                        &mut img,
                        *entry_index,
                        *temps,
                    )?);
                }
                let mut factory_clock_patches = Vec::new();
                if self.power_minimum_mw.is_some() || self.power_default_mw.is_some() {
                    for p in crate::vbios::power_p2::patch_power_budget_limits_mw(
                        &mut img,
                        self.power_minimum_mw,
                        self.power_default_mw,
                        self.power_peak_mw,
                    )? {
                        if let Some((old, new)) = p.minimum {
                            factory_clock_patches.push(super::result::VbiosSurfacePatch {
                                source: "board-power-min".to_string(),
                                offset: p.minimum_offset,
                                old_raw: i64::from(old),
                                new_raw: i64::from(new),
                            });
                        }
                        if let Some((old, new)) = p.default {
                            factory_clock_patches.push(super::result::VbiosSurfacePatch {
                                source: "board-power-default".to_string(),
                                offset: p.default_offset,
                                old_raw: i64::from(old),
                                new_raw: i64::from(new),
                            });
                        }
                        if let Some((old, new)) = p.peak {
                            factory_clock_patches.push(super::result::VbiosSurfacePatch {
                                source: "board-power-cap".to_string(),
                                offset: p.peak_offset,
                                old_raw: i64::from(old),
                                new_raw: i64::from(new),
                            });
                        }
                    }
                }
                if let Some(over) = &self.power_policy_override {
                    for write in patch_power_policy_override_any_family(&mut img, over)? {
                        factory_clock_patches.push(super::result::VbiosSurfacePatch {
                            source: format!("power-policy-{}", write.field),
                            offset: write.offset,
                            old_raw: i64::from(write.old_raw),
                            new_raw: i64::from(write.new_raw),
                        });
                    }
                }
                for (entry_index, khz) in &self.factory_clock_khz {
                    factory_clock_patches.push(patch_factory_clock_any_family(
                        &mut img,
                        true,
                        *entry_index,
                        *khz,
                    )?);
                }
                for (entry_index, khz) in &self.factory_offset_khz {
                    factory_clock_patches.push(patch_factory_clock_any_family(
                        &mut img,
                        false,
                        *entry_index,
                        *khz,
                    )?);
                }
                for (is_clock, entry_index, flag) in &self.factory_flags {
                    factory_clock_patches.push(patch_factory_clock_flag_any_family(
                        &mut img,
                        *is_clock,
                        *entry_index,
                        *flag,
                    )?);
                }
                if let Some(limits) = &self.pascal_p0_limits {
                    factory_clock_patches.extend(patch_pascal_p0_any_family(&mut img, *limits)?);
                }
                for (profile_id, limits) in &self.pascal_profile_limits {
                    factory_clock_patches.extend(patch_pascal_profile_any_family(
                        &mut img,
                        *profile_id,
                        *limits,
                    )?);
                }
                if let Some(limits) = &self.vp_p0_limits {
                    factory_clock_patches.extend(
                        crate::vbios::legacy::patch_vp_p0_limits_turing(&mut img, *limits)?
                            .into_iter()
                            .map(|p| super::result::VbiosSurfacePatch {
                                source: "vp-p0".to_string(),
                                offset: p.field_offset,
                                old_raw: i64::from(p.old_raw),
                                new_raw: i64::from(p.new_raw),
                            }),
                    );
                }
                for (profile_id, limits) in &self.vp_profile_limits {
                    factory_clock_patches.extend(
                        crate::vbios::legacy::patch_vp_profile_limits_turing(
                            &mut img,
                            *profile_id,
                            *limits,
                        )?
                        .into_iter()
                        .map(|p| super::result::VbiosSurfacePatch {
                            source: format!("vp-profile-{profile_id:02x}"),
                            offset: p.field_offset,
                            old_raw: i64::from(p.old_raw),
                            new_raw: i64::from(p.new_raw),
                        }),
                    );
                }
                for (channel, level) in &self.fan_force {
                    factory_clock_patches.extend(patch_fan_force_any_family(
                        &mut img, *channel, *level, None,
                    )?);
                }
                for (index, raw) in &self.perf_cf_targets {
                    factory_clock_patches
                        .push(patch_perf_cf_target_any_family(&mut img, *index, *raw)?);
                }
                for (index, active) in &self.perf_cf_policies {
                    factory_clock_patches
                        .push(patch_perf_cf_policy_any_family(&mut img, *index, *active)?);
                }
                if let Some(mhz) = &self.pascal_ladder_mhz {
                    let ladder_patches =
                        crate::vbios::legacy::patch_pascal_ladder_max(&mut img, *mhz)?;
                    factory_clock_patches.extend(ladder_patches.into_iter().map(|p| {
                        super::result::VbiosSurfacePatch {
                            source: "pascal-ladder".to_string(),
                            offset: p.entry_offset,
                            old_raw: i64::from(p.old_raw),
                            new_raw: i64::from(p.new_raw),
                        }
                    }));
                }
                if let Some(mhz) = &self.vp_ladder_mhz {
                    let ladder_patches = crate::vbios::legacy::patch_vp_ladder_max(&mut img, *mhz)?;
                    factory_clock_patches.extend(ladder_patches.into_iter().map(|p| {
                        super::result::VbiosSurfacePatch {
                            source: "vp-ladder".to_string(),
                            offset: p.entry_offset,
                            old_raw: i64::from(p.old_raw),
                            new_raw: i64::from(p.new_raw),
                        }
                    }));
                }
                if let Some((min_mhz, max_mhz)) = self.vf_offset_range {
                    let p = patch_vf_offset_range_any_family(
                        &mut img,
                        self.vf_domain,
                        min_mhz,
                        max_mhz,
                    )?;
                    factory_clock_patches.push(super::result::VbiosSurfacePatch {
                        source: "vf-offset-min".to_string(),
                        offset: p.minimum_offset,
                        old_raw: i64::from(p.old_min_mhz),
                        new_raw: i64::from(p.new_min_mhz),
                    });
                    factory_clock_patches.push(super::result::VbiosSurfacePatch {
                        source: "vf-offset-max".to_string(),
                        offset: p.maximum_offset,
                        old_raw: i64::from(p.old_max_mhz),
                        new_raw: i64::from(p.new_max_mhz),
                    });
                }
                if self.power_peak_mw.is_none()
                    && self.power_minimum_mw.is_none()
                    && self.power_default_mw.is_none()
                    && self.power_policy_override.is_none()
                    && self.voltage_walls_mv.is_empty()
                    && self.thermal_temps.is_empty()
                    && self.factory_clock_khz.is_empty()
                    && self.factory_offset_khz.is_empty()
                    && self.factory_flags.is_empty()
                    && self.pascal_p0_limits.is_none()
                    && self.pascal_profile_limits.is_empty()
                    && self.vp_p0_limits.is_none()
                    && self.vp_profile_limits.is_empty()
                    && self.fan_force.is_empty()
                    && self.perf_cf_targets.is_empty()
                    && self.perf_cf_policies.is_empty()
                    && self.pascal_ladder_mhz.is_none()
                    && self.vp_ladder_mhz.is_none()
                    && self.vf_offset_range.is_none()
                {
                    return Err(Error::from(
                        "set-vbios-override: need --power-max-w / --power-min-w / --power-default / --power-policy / --volt-*-mv / --thermal-temps / --factory-clock / --factory-offset / --factory-flag / --pascal-p0 / --pascal-profile / --vp-p0 / --vp-profile / --fan-max / --perf-cf-target / --perf-cf-policy / --pascal-ladder / --vp-ladder-max / --vf-offset-range or --image",
                    ));
                }
                let patched = patched
                    .into_iter()
                    .map(|p| super::result::VbiosOverridePowerPatch {
                        index: p.index,
                        offset: p.offset,
                        tag: p.tag,
                        old_peak_mw: p.old_peak_mw,
                        new_peak_mw: p.new_peak_mw,
                    })
                    .collect();
                (img, patched, thermal_patches, factory_clock_patches)
            };
            // Snapshot the previous override + romOverride chain before any
            // mutation. A snapshot read failure fails closed BEFORE touching
            // the registry (F4/G44: never clear/overwrite a chain we could not
            // inspect, and never claim a rollback we cannot perform).
            let (previous_len, previous_override, previous_fragments) = if self.dry_run {
                (None, None, Vec::new())
            } else {
                let prev = crate::vbios_override::read_override(&instance_id)?;
                let prev_len = prev.as_ref().map(|v| v.len());
                let prev_frags = crate::vbios_override::read_romoverride_fragments(&instance_id)?;
                (prev_len, prev, prev_frags)
            };
            let snapshot_fragments: Vec<Vec<u8>> =
                previous_fragments.iter().map(|f| f.raw.clone()).collect();
            // 仿 vix load：整镜像车道写前清 romOverride 片段链——两车道叠
            // 加时片段会 patch 到新镜像基线上，基线必须干净。报告清除数。
            // Clear/verify failures are propagated AND the previous chain is
            // restored+verified before returning (a partial clear must not
            // destroy the prior baseline).
            let cleared_romoverride = if self.dry_run {
                0
            } else {
                let clear_result = (|| -> Result<usize, Error> {
                    let cleared = crate::vbios_override::clear_romoverride_all(&instance_id)?;
                    // Verify the chain is actually empty before writing the new
                    // whole image (stacked stale fragments would patch the new
                    // baseline at driver init). Read failures fail closed.
                    let leftover = crate::vbios_override::read_romoverride_fragments(&instance_id)?;
                    if !leftover.is_empty() {
                        return Err(Error::from(format!(
                            "romOverride clear reported success but {} fragment(s) remain — aborting before writing the new image",
                            leftover.len()
                        )));
                    }
                    Ok(cleared)
                })();
                match clear_result {
                    Ok(cleared) => cleared,
                    Err(clear_err) => {
                        let restore_errs =
                            restore_romoverride_chain_snapshot(&instance_id, &snapshot_fragments);
                        return Err(Error::from(if restore_errs.is_empty() {
                            format!(
                                "set-vbios-override: {clear_err} (previous romOverride chain restored and verified)"
                            )
                        } else {
                            format!(
                                "set-vbios-override: {clear_err}; ROLLBACK FAILED restoring previous romOverride chain: {}",
                                restore_errs.join("; ")
                            )
                        }));
                    }
                }
            };
            if !self.dry_run {
                let write_result = crate::vbios_override::write_override(&instance_id, &image);
                let mut write_failure = write_result
                    .err()
                    .map(|e| format!("vbios override write failed: {e}"));
                if write_failure.is_none() {
                    // Verify the write landed verbatim; a silent short write
                    // must trigger the same restore as an explicit error.
                    match crate::vbios_override::read_override(&instance_id) {
                        Ok(Some(now)) if now == image => {}
                        Ok(Some(now)) => {
                            write_failure = Some(format!(
                                "vbios override readback mismatch: wrote {} bytes, read back {} bytes",
                                image.len(),
                                now.len()
                            ));
                        }
                        Ok(None) => {
                            write_failure =
                                Some("vbios override readback missing after write".to_string());
                        }
                        Err(e) => {
                            write_failure = Some(format!("vbios override readback failed: {e}"));
                        }
                    }
                }
                if let Some(write_err) = write_failure {
                    // Restore the previous chain and vbios override so a
                    // failed/unverified write does not leave the registry
                    // without its prior baseline; surface restore/verify
                    // failures explicitly.
                    let restore_errs = restore_vbios_snapshot(
                        &instance_id,
                        previous_override.as_deref(),
                        &snapshot_fragments,
                    );
                    if restore_errs.is_empty() {
                        return Err(Error::from(format!(
                            "{write_err} (previous registry state restored and verified)"
                        )));
                    }
                    return Err(Error::from(format!(
                        "{write_err}; ROLLBACK FAILED: {}",
                        restore_errs.join("; ")
                    )));
                }
            }
            let restart_hint = if self.dry_run {
                "dry run: no registry write; diff this image against get-vbios --out (live) / get-vbios-override --dump-dir (registry) with diff-vbios".to_string()
            } else {
                "restart Windows (default driver mode) OR disable/enable the GPU in Device Manager (GSP firmware mode) to load; rollback = reset-vbios-override + same restart".to_string()
            };
            Ok(super::result::VbiosOverrideApply {
                instance_id: instance_id.clone(),
                description,
                image_len: image.len(),
                cleared_romoverride,
                patched_entries: patched,
                thermal_patches,
                factory_clock_patches,
                previous_len,
                image: self.dry_run.then_some(image),
                restart_hint,
            })
        }
        #[cfg(not(all(windows, feature = "vbios-override")))]
        {
            let _ = (
                target,
                &self.dry_run,
                &self.power_peak_mw,
                &self.image,
                &self.voltage_walls_mv,
                &self.thermal_temps,
                &self.factory_clock_khz,
                &self.factory_offset_khz,
                &self.pascal_p0_limits,
                &self.fan_force,
                &self.perf_cf_targets,
                &self.perf_cf_policies,
                &self.pascal_ladder_mhz,
            );
            Err(Error::from(
                "vbios override is Windows-only (vix loader registry lane)",
            ))
        }
    }
}

/// 写 mVolt 车道 direct patch：`romOverride00..` 片段链（nvlddmkm
/// sub_140185660 消费格式：[u32 BE 版本指纹A][u8 指纹B][u32 LE 偏移]
/// [u8 len][数据]，指纹全 0=通配）。驱动 init 后对内存 VBIOS 影像就地
/// 改写，patch 后免校验——与整镜像 `vbios` 车道（SetVbiosOverride）互为
/// 两级粒度。HIGH RISK：需要管理员 + 设备重启生效。
#[derive(Clone, Debug)]
pub struct SetVbiosDirectPatch {
    /// 目标功率上限（mW）：live 镜像定位 P+0x2C cap 条目 peak 域
    /// （与整镜像车道同一字节），构造通配指纹片段写入。
    pub power_peak_mw: Option<u32>,
    /// TGP/board cap 条目的 min 域（entry+2，mW）。
    pub power_minimum_mw: Option<u32>,
    /// TGP/board cap 条目的 default/avg 域（entry+6，mW）。
    pub power_default_mw: Option<u32>,
    /// 任意 Policies 行的 min/default/max（fragment 车道）。
    pub power_policy_override: Option<PowerPolicyOverride>,
    /// NVVDD OCP 电流上限（mA）：live 镜像定位功率策略表 kind==10 行
    /// （文档化 NVVDD OCP；无 kind-10 行时报错并列出全部行供 raw 片段
    /// 手动打点）。
    pub ocp_milliamps: Option<u32>,
    /// NVVDD OCP default 电流（mA）：同 kind==10 行的 default 域。
    /// 驱动要求 min<=default<=max 一致性——与 --ocp-amps 同跑或 max 先行。
    pub ocp_default_milliamps: Option<u32>,
    /// 电压墙目标（role, 毫伏）——GB20x rail×VFE 方程墙（fragment 车道）。
    pub voltage_walls_mv: Vec<(crate::vbios::tables_v3::RailRole, f64)>,
    /// 温度墙目标（策略条目 index, 三温度 1/32 ℃ i16）——fragment 车道。
    pub thermal_temps: Vec<(usize, [i16; 3])>,
    /// 出厂时钟目标（clocks 表条目 index, kHz）——fragment 车道。
    pub factory_clock_khz: Vec<(usize, i64)>,
    /// 出厂时钟偏移目标（offsets 表条目 index, kHz，可负）——fragment 车道。
    pub factory_offset_khz: Vec<(usize, i64)>,
    /// 出厂时钟旗标目标（`is_clock`, 条目 index, flag 字节）——fragment 车道。
    pub factory_flags: Vec<(bool, usize, u8)>,
    /// Pascal 任意 VP profile 上限（profile id, 三档 MHz）——fragment 车道。
    pub pascal_profile_limits: Vec<(u8, [f64; 3])>,
    /// Pascal VPState P0 上限（三档 MHz）——fragment 车道。
    pub pascal_p0_limits: Option<[f64; 3]>,
    /// Turing+/Ampere/Ada VPState P0 上限（三档 MHz）——fragment 车道。
    pub vp_p0_limits: Option<[f64; 3]>,
    /// Turing+/Ampere/Ada 任意 VP profile 上限（profile id, 三档 MHz）——
    /// fragment 车道。
    pub vp_profile_limits: Vec<(u8, [f64; 3])>,
    /// 风扇强制最大散热目标（channel, 自定义 level——None = 卡自身 100%）。
    pub fan_force: Vec<(usize, Option<u8>)>,
    /// PERF_CF 控制器 target 写（index, raw u32；kind1=温度阈值/kind3=µV）。
    pub perf_cf_targets: Vec<(usize, u32)>,
    /// PERF_CF 策略激活位（index, true=置 0x80/false=清）。
    pub perf_cf_policies: Vec<(usize, bool)>,
    /// Pascal GP100 ladder 顶部抬升（MHz）——P100 专用车道。
    pub pascal_ladder_mhz: Option<f64>,
    /// Turing+/Ampere/Ada VP ladder 顶部抬升（MHz）——最高频阶梯条目
    /// （两份 14 位 MHz 副本）整体抬到该值；服务器卡 P0 上限的 offset-free
    /// 参数（T10 1590→1600）。Pascal 走 `pascal_ladder_mhz`。
    pub vp_ladder_mhz: Option<f64>,
    /// GPC/V/F offset 全局门（CLK_DOMAIN delta range，i16 MHz）；fragment
    /// 车道写两个 2 字节片段（min@row+3 / max@row+5）。
    pub vf_offset_range: Option<(i16, i16)>,
    /// `vf_offset_range` 的 domain 索引（0=GPC）。
    pub vf_domain: usize,
    /// 原始片段（offset, data LE bytes）——绕过一切自动定位。
    pub raw_patches: Vec<(u32, Vec<u8>)>,
    /// true = --overwrite：清空既有 romOverride 链只写新片段；
    /// false = --append（默认）：按 offset 合并，保留其它既有片段。
    pub overwrite_chain: bool,
    /// true = --dry-run: build the complete fragment plan but NEVER touch
    /// the romOverride registry chain.
    pub dry_run: bool,
}

impl GpuOperation for SetVbiosDirectPatch {
    type Output = super::result::VbiosDirectPatchApply;

    fn kind(&self) -> OperationKind {
        OperationKind::SetVbiosDirectPatch
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        #[cfg(all(windows, feature = "vbios-override"))]
        {
            if self.power_peak_mw.is_none()
                && self.power_minimum_mw.is_none()
                && self.power_default_mw.is_none()
                && self.power_policy_override.is_none()
                && self.ocp_milliamps.is_none()
                && self.ocp_default_milliamps.is_none()
                && self.voltage_walls_mv.is_empty()
                && self.thermal_temps.is_empty()
                && self.factory_clock_khz.is_empty()
                && self.factory_offset_khz.is_empty()
                && self.factory_flags.is_empty()
                && self.pascal_p0_limits.is_none()
                && self.pascal_profile_limits.is_empty()
                && self.vp_p0_limits.is_none()
                && self.vp_profile_limits.is_empty()
                && self.fan_force.is_empty()
                && self.perf_cf_targets.is_empty()
                && self.perf_cf_policies.is_empty()
                && self.pascal_ladder_mhz.is_none()
                && self.vp_ladder_mhz.is_none()
                && self.vf_offset_range.is_none()
                && self.raw_patches.is_empty()
            {
                return Err(Error::from(
                    "set-vbios-override --mode patch: need --power-max-w / --power-min-w / --power-default / --power-policy / --ocp-amps / --nvvdd-ocp-amps-default / --volt-*-mv / --thermal-temps / --factory-clock / --factory-offset / --factory-flag / --pascal-p0 / --pascal-profile / --vp-p0 / --vp-profile / --fan-max / --perf-cf-target / --perf-cf-policy / --pascal-ladder / --vp-ladder-max / --vf-offset-range / --patch",
                ));
            }
            let (instance_id, description) = match_nvidia_adapter(target)?;
            // live 镜像定位（与整镜像 patch 车道共用目标选择器=同字节）。
            let image = target
                .nvapi()?
                .vbios_image_detailed()
                .map_err(Error::from)?
                .bytes;
            let mut new_pairs: Vec<(u32, Vec<u8>)> = Vec::new();
            let mut patches: Vec<super::result::VbiosDirectPatchEntry> = Vec::new();
            if let Some(peak) = self.power_peak_mw {
                let points = crate::vbios::power_p2::locate_power_budget_cap_peak(&image)?;
                for p in points {
                    new_pairs.push((p.peak_offset as u32, peak.to_le_bytes().to_vec()));
                    patches.push(super::result::VbiosDirectPatchEntry {
                        offset: p.peak_offset as u32,
                        data_hex: peak
                            .to_le_bytes()
                            .iter()
                            .map(|b| format!("{b:02x}"))
                            .collect(),
                        old_peak_mw: p.old_peak_mw.map(i64::from),
                        source: "board-power-cap".to_string(),
                    });
                }
            }
            if self.power_minimum_mw.is_some() || self.power_default_mw.is_some() {
                for p in crate::vbios::power_p2::locate_power_budget_cap_peak(&image)? {
                    let final_minimum = self.power_minimum_mw.or(p.old_minimum_mw);
                    let final_default = self.power_default_mw.or(p.old_default_mw);
                    let final_peak = self.power_peak_mw.or(p.old_peak_mw);
                    if let (Some(minimum), Some(default), Some(peak)) =
                        (final_minimum, final_default, final_peak)
                        && (minimum > default || default > peak)
                    {
                        return Err(Error::from(format!(
                            "power cap entry {} would become min/default/max = \
                             {minimum}/{default}/{peak} mW (driver requires min<=default<=max); \
                             raise --power-max-w too",
                            p.index
                        )));
                    }
                    for (offset, value, old, source) in [
                        (
                            p.minimum_offset,
                            self.power_minimum_mw,
                            p.old_minimum_mw,
                            "board-power-min",
                        ),
                        (
                            p.default_offset,
                            self.power_default_mw,
                            p.old_default_mw,
                            "board-power-default",
                        ),
                    ] {
                        let Some(value) = value else { continue };
                        new_pairs.push((offset as u32, value.to_le_bytes().to_vec()));
                        patches.push(super::result::VbiosDirectPatchEntry {
                            offset: offset as u32,
                            data_hex: value
                                .to_le_bytes()
                                .iter()
                                .map(|b| format!("{b:02x}"))
                                .collect(),
                            old_peak_mw: old.map(i64::from),
                            source: source.to_string(),
                        });
                    }
                }
            }
            if let Some(over) = &self.power_policy_override {
                for write in locate_power_policy_override_any_family(&image, over)? {
                    new_pairs.push((write.offset as u32, write.new_raw.to_le_bytes().to_vec()));
                    patches.push(super::result::VbiosDirectPatchEntry {
                        offset: write.offset as u32,
                        data_hex: write
                            .new_raw
                            .to_le_bytes()
                            .iter()
                            .map(|b| format!("{b:02x}"))
                            .collect(),
                        old_peak_mw: Some(i64::from(write.old_raw)),
                        source: format!("power-policy-{}", write.field),
                    });
                }
            }
            if self.ocp_milliamps.is_some() || self.ocp_default_milliamps.is_some() {
                let points = crate::vbios::power_p2::locate_ocp_policy_peaks(&image)?;
                for p in points {
                    if let Some(ocp) = self.ocp_milliamps {
                        new_pairs.push((p.maximum_offset as u32, ocp.to_le_bytes().to_vec()));
                        patches.push(super::result::VbiosDirectPatchEntry {
                            offset: p.maximum_offset as u32,
                            data_hex: ocp
                                .to_le_bytes()
                                .iter()
                                .map(|b| format!("{b:02x}"))
                                .collect(),
                            old_peak_mw: Some(i64::from(p.old_maximum_raw)),
                            source: "nvvdd-ocp".to_string(),
                        });
                    }
                    if let Some(def) = self.ocp_default_milliamps {
                        new_pairs.push((p.default_offset as u32, def.to_le_bytes().to_vec()));
                        patches.push(super::result::VbiosDirectPatchEntry {
                            offset: p.default_offset as u32,
                            data_hex: def
                                .to_le_bytes()
                                .iter()
                                .map(|b| format!("{b:02x}"))
                                .collect(),
                            old_peak_mw: Some(i64::from(p.old_default_raw)),
                            source: "nvvdd-ocp-default".to_string(),
                        });
                    }
                }
            }
            for (role, mv) in &self.voltage_walls_mv {
                for (off, uv) in locate_wall_writes_any_family(&image, *role, *mv)? {
                    let bytes = uv.to_le_bytes().to_vec();
                    new_pairs.push((off as u32, bytes.clone()));
                    patches.push(super::result::VbiosDirectPatchEntry {
                        offset: off as u32,
                        data_hex: bytes.iter().map(|b| format!("{b:02x}")).collect(),
                        old_peak_mw: None,
                        source: format!("volt-wall-{}", mv),
                    });
                }
            }
            for (entry_index, temps) in &self.thermal_temps {
                for (i, (off, current)) in locate_thermal_temps_any_family(&image, *entry_index)?
                    .into_iter()
                    .enumerate()
                {
                    let raw = temps[i];
                    let bytes = raw.to_le_bytes().to_vec();
                    new_pairs.push((off as u32, bytes.clone()));
                    patches.push(super::result::VbiosDirectPatchEntry {
                        offset: off as u32,
                        data_hex: bytes.iter().map(|b| format!("{b:02x}")).collect(),
                        old_peak_mw: Some(i64::from(current)),
                        source: "thermal-wall".to_string(),
                    });
                }
            }
            for (is_clock, targets, source) in [
                (true, &self.factory_clock_khz, "factory-clock"),
                (false, &self.factory_offset_khz, "factory-offset"),
            ] {
                for (entry_index, khz) in targets {
                    let (off, current) =
                        locate_factory_clock_any_family(&image, is_clock, *entry_index)?;
                    let bytes = (*khz as u32).to_le_bytes().to_vec();
                    new_pairs.push((off as u32, bytes.clone()));
                    patches.push(super::result::VbiosDirectPatchEntry {
                        offset: off as u32,
                        data_hex: bytes.iter().map(|b| format!("{b:02x}")).collect(),
                        old_peak_mw: Some(current),
                        source: source.to_string(),
                    });
                }
            }
            for (is_clock, entry_index, flag) in &self.factory_flags {
                let (off, current) =
                    locate_factory_clock_flag_any_family(&image, *is_clock, *entry_index)?;
                new_pairs.push((off as u32, vec![*flag]));
                patches.push(super::result::VbiosDirectPatchEntry {
                    offset: off as u32,
                    data_hex: format!("{flag:02x}"),
                    old_peak_mw: Some(i64::from(current)),
                    source: if *is_clock {
                        "factory-clock-flag"
                    } else {
                        "factory-offset-flag"
                    }
                    .to_string(),
                });
            }
            if let Some(limits) = &self.pascal_p0_limits {
                for (i, (off, current)) in
                    locate_pascal_p0_any_family(&image)?.into_iter().enumerate()
                {
                    let raw = (limits[i] * 2.0).round() as u16;
                    let bytes = raw.to_le_bytes().to_vec();
                    new_pairs.push((off as u32, bytes.clone()));
                    patches.push(super::result::VbiosDirectPatchEntry {
                        offset: off as u32,
                        data_hex: bytes.iter().map(|b| format!("{b:02x}")).collect(),
                        old_peak_mw: Some(i64::from(current)),
                        source: "pascal-p0".to_string(),
                    });
                }
            }
            for (profile_id, limits) in &self.pascal_profile_limits {
                for (i, (off, current)) in locate_pascal_profile_any_family(&image, *profile_id)?
                    .into_iter()
                    .enumerate()
                {
                    let raw = (limits[i] * 2.0).round() as u16;
                    let bytes = raw.to_le_bytes().to_vec();
                    new_pairs.push((off as u32, bytes.clone()));
                    patches.push(super::result::VbiosDirectPatchEntry {
                        offset: off as u32,
                        data_hex: bytes.iter().map(|b| format!("{b:02x}")).collect(),
                        old_peak_mw: Some(i64::from(current)),
                        source: format!("pascal-profile-{profile_id:02x}"),
                    });
                }
            }
            if let Some(limits) = &self.vp_p0_limits {
                for p in crate::vbios::legacy::plan_vp_p0_limits(&image, *limits)? {
                    let bytes = p.new_raw.to_le_bytes().to_vec();
                    new_pairs.push((p.field_offset as u32, bytes.clone()));
                    patches.push(super::result::VbiosDirectPatchEntry {
                        offset: p.field_offset as u32,
                        data_hex: bytes.iter().map(|b| format!("{b:02x}")).collect(),
                        old_peak_mw: Some(i64::from(p.old_raw)),
                        source: "vp-p0".to_string(),
                    });
                }
            }
            for (profile_id, limits) in &self.vp_profile_limits {
                for p in crate::vbios::legacy::plan_vp_profile_limits(&image, *profile_id, *limits)?
                {
                    let bytes = p.new_raw.to_le_bytes().to_vec();
                    new_pairs.push((p.field_offset as u32, bytes.clone()));
                    patches.push(super::result::VbiosDirectPatchEntry {
                        offset: p.field_offset as u32,
                        data_hex: bytes.iter().map(|b| format!("{b:02x}")).collect(),
                        old_peak_mw: Some(i64::from(p.old_raw)),
                        source: format!("vp-profile-{profile_id:02x}"),
                    });
                }
            }
            if let Some(mhz) = &self.pascal_ladder_mhz {
                let tables = crate::vbios::legacy::find_vp_tables(&image);
                let table = tables
                    .iter()
                    .find(|t| !t.entries.is_empty())
                    .ok_or_else(|| Error::from("vbios: no VP ladder table in any image"))?;
                let max_mhz = table
                    .entries
                    .iter()
                    .map(|e| e.freq_mhz())
                    .fold(f64::NEG_INFINITY, f64::max);
                for e in &table.entries {
                    if (e.freq_mhz() - max_mhz).abs() < 0.01 {
                        let new_raw = (mhz * 32768.0).round() as u32;
                        let bytes = new_raw.to_le_bytes().to_vec();
                        new_pairs.push((e.offset as u32, bytes.clone()));
                        patches.push(super::result::VbiosDirectPatchEntry {
                            offset: e.offset as u32,
                            data_hex: bytes.iter().map(|b| format!("{b:02x}")).collect(),
                            old_peak_mw: Some(i64::from(e.raw)),
                            source: "pascal-ladder".to_string(),
                        });
                    }
                }
            }
            if let Some(mhz) = &self.vp_ladder_mhz {
                for p in crate::vbios::legacy::plan_vp_ladder_max(&image, *mhz)? {
                    let bytes = p.new_raw.to_le_bytes().to_vec();
                    new_pairs.push((p.entry_offset as u32, bytes.clone()));
                    patches.push(super::result::VbiosDirectPatchEntry {
                        offset: p.entry_offset as u32,
                        data_hex: bytes.iter().map(|b| format!("{b:02x}")).collect(),
                        old_peak_mw: Some(i64::from(p.old_raw)),
                        source: "vp-ladder".to_string(),
                    });
                }
            }
            if let Some((min_mhz, max_mhz)) = self.vf_offset_range {
                let p = locate_vf_offset_range_any_family(&image, self.vf_domain)?;
                for (off, value, old, source) in [
                    (p.minimum_offset, min_mhz, p.old_min_mhz, "vf-offset-min"),
                    (p.maximum_offset, max_mhz, p.old_max_mhz, "vf-offset-max"),
                ] {
                    let bytes = value.to_le_bytes().to_vec();
                    new_pairs.push((off as u32, bytes.clone()));
                    patches.push(super::result::VbiosDirectPatchEntry {
                        offset: off as u32,
                        data_hex: bytes.iter().map(|b| format!("{b:02x}")).collect(),
                        old_peak_mw: Some(i64::from(old)),
                        source: source.to_string(),
                    });
                }
            }
            for (channel, level) in &self.fan_force {
                for (off, current, new) in locate_fan_force_any_family(&image, *channel, *level)? {
                    let bytes = if new > 0xFF {
                        (new as u16).to_le_bytes().to_vec()
                    } else {
                        vec![new as u8]
                    };
                    new_pairs.push((off as u32, bytes.clone()));
                    patches.push(super::result::VbiosDirectPatchEntry {
                        offset: off as u32,
                        data_hex: bytes.iter().map(|b| format!("{b:02x}")).collect(),
                        old_peak_mw: Some(i64::from(current)),
                        source: "fan-force".to_string(),
                    });
                }
            }
            for (off, bytes) in &self.raw_patches {
                if bytes.is_empty() || bytes.len() > 246 {
                    return Err(Error::from(format!(
                        "--patch offset {off:#x}: data length {} is outside 1..=246 bytes (romOverride fragment payload limit)",
                        bytes.len()
                    )));
                }
                let offset = *off as usize;
                let end = offset.checked_add(bytes.len()).ok_or_else(|| {
                    Error::from(format!("--patch offset {off:#x} length overflow"))
                })?;
                if end > image.len() {
                    return Err(Error::from(format!(
                        "--patch offset {off:#x} + {} bytes = {end:#x} exceeds the live image ({} bytes) — refusing an out-of-range fragment",
                        bytes.len(),
                        image.len()
                    )));
                }
                let old = offset
                    .checked_add(4)
                    .filter(|&e| e <= image.len())
                    .map(|e| u32::from_le_bytes(image[offset..e].try_into().unwrap()));
                patches.push(super::result::VbiosDirectPatchEntry {
                    offset: *off,
                    data_hex: bytes.iter().map(|b| format!("{b:02x}")).collect(),
                    old_peak_mw: old.map(i64::from),
                    source: "raw".to_string(),
                });
                new_pairs.push((*off, bytes.clone()));
            }
            // 同一 offset 可能被 shortcut（--power-max-w/--power-default）与
            // --power-policy 同时点名：后写者胜，避免重复片段。
            let mut deduped: Vec<(u32, Vec<u8>)> = Vec::new();
            for (offset, data) in new_pairs {
                if let Some(existing) = deduped.iter_mut().find(|(off, _)| *off == offset) {
                    existing.1 = data;
                } else {
                    deduped.push((offset, data));
                }
            }
            let new_pairs = deduped;
            // Snapshot read is fail-closed in BOTH modes: append needs the
            // chain to merge; overwrite still needs it as the rollback anchor.
            let existing = crate::vbios_override::read_romoverride_fragments(&instance_id)?;
            let previous_chain: Vec<Vec<u8>> = existing.iter().map(|f| f.raw.clone()).collect();
            let (chain, kept_existing, replaced_existing) = if self.overwrite_chain {
                // --overwrite：抹掉既有链（write 函数自身先清再写），只写新片段。
                (
                    new_pairs
                        .iter()
                        .map(|(off, data)| {
                            crate::vbios_override::build_romoverride_fragment(
                                [0, 0, 0, 0],
                                0,
                                *off,
                                data,
                            )
                        })
                        .collect(),
                    0usize,
                    0usize,
                )
            } else {
                let r = crate::vbios_override::merge_romoverride_chain(&existing, &new_pairs);
                (r.chain, r.kept, r.replaced)
            };
            for (idx, frag) in chain.iter().enumerate() {
                if frag.len() < 10 || frag.len() > 256 {
                    return Err(Error::from(format!(
                        "romOverride fragment {idx} length {} outside 10..=256 bytes",
                        frag.len()
                    )));
                }
            }
            let fragments_written = if self.dry_run {
                0
            } else {
                match crate::vbios_override::write_romoverride_fragments(&instance_id, &chain) {
                    Ok(n) => {
                        match crate::vbios_override::read_romoverride_fragments(&instance_id) {
                            Ok(now)
                                if now.iter().map(|f| f.raw.clone()).collect::<Vec<_>>()
                                    == chain => {}
                            Ok(_) => {
                                let restore_errs = restore_romoverride_chain_snapshot(
                                    &instance_id,
                                    &previous_chain,
                                );
                                return Err(Error::from(if restore_errs.is_empty() {
                                    "romOverride chain readback differs from the written chain \
                                     (previous chain restored and verified)"
                                        .to_string()
                                } else {
                                    format!(
                                        "romOverride chain readback differs from the written \
                                         chain; ROLLBACK FAILED: {}",
                                        restore_errs.join("; ")
                                    )
                                }));
                            }
                            Err(e) => {
                                let restore_errs = restore_romoverride_chain_snapshot(
                                    &instance_id,
                                    &previous_chain,
                                );
                                return Err(Error::from(if restore_errs.is_empty() {
                                    format!(
                                        "romOverride chain readback failed: {e} (previous chain restored and verified)"
                                    )
                                } else {
                                    format!(
                                        "romOverride chain readback failed: {e}; ROLLBACK FAILED: {}",
                                        restore_errs.join("; ")
                                    )
                                }));
                            }
                        }
                        n
                    }
                    Err(write_err) => {
                        let restore_errs =
                            restore_romoverride_chain_snapshot(&instance_id, &previous_chain);
                        return Err(Error::from(if restore_errs.is_empty() {
                            format!(
                                "romOverride chain write failed: {write_err} (previous chain restored and verified)"
                            )
                        } else {
                            format!(
                                "romOverride chain write failed: {write_err}; ROLLBACK FAILED: {}",
                                restore_errs.join("; ")
                            )
                        }));
                    }
                }
            };
            Ok(super::result::VbiosDirectPatchApply {
                instance_id: instance_id.clone(),
                description,
                fragments_written,
                kept_existing,
                replaced_existing,
                patches,
                dry_run: self.dry_run,
                restart_hint: if self.dry_run {
                    "dry run: the romOverride registry chain was NOT written".to_string()
                } else {
                    "disable/enable the GPU (or restart Windows) to apply; rollback = reset-vbios-override (clears the romOverride chain too)".to_string()
                },
            })
        }
        #[cfg(not(all(windows, feature = "vbios-override")))]
        {
            let _ = (
                target,
                &self.dry_run,
                &self.power_peak_mw,
                &self.ocp_milliamps,
                &self.ocp_default_milliamps,
                &self.raw_patches,
            );
            Err(Error::from(
                "vbios direct patch is Windows-only (romOverride registry lane)",
            ))
        }
    }
}

/// 删除 `vbios` override 值（回退到板载 VBIOS）。幂等；需要管理员。
#[derive(Clone, Copy, Debug)]
pub struct ClearVbiosOverride;

impl GpuOperation for ClearVbiosOverride {
    type Output = super::result::VbiosOverrideClear;

    fn kind(&self) -> OperationKind {
        OperationKind::ClearVbiosOverride
    }

    fn run(&self, target: &GpuTarget<'_>) -> Result<Self::Output, Error> {
        #[cfg(all(windows, feature = "vbios-override"))]
        {
            let (instance_id, description) = match_nvidia_adapter(target)?;
            // Clear both surfaces and surface every failure. A failed chain
            // clear must not be reported as a clean reset: stale fragments
            // would keep patching the next driver init (G44/F4).
            let chain_result = crate::vbios_override::clear_romoverride_all(&instance_id);
            let value_result = crate::vbios_override::clear_override(&instance_id);
            let cleared = match (chain_result, value_result) {
                (Ok(_), Ok(cleared)) => cleared,
                (Err(chain_err), Ok(_)) => {
                    return Err(Error::from(format!(
                        "vbios override reset: romOverride chain clear failed: {chain_err} (the `vbios` value was cleared, but the fragment chain may remain)"
                    )));
                }
                (Ok(_), Err(value_err)) => {
                    return Err(Error::from(format!(
                        "vbios override reset: `vbios` value clear failed: {value_err} (romOverride chain was cleared)"
                    )));
                }
                (Err(chain_err), Err(value_err)) => {
                    return Err(Error::from(format!(
                        "vbios override reset failed: romOverride chain: {chain_err}; `vbios` value: {value_err}"
                    )));
                }
            };
            Ok(super::result::VbiosOverrideClear {
                instance_id: instance_id.clone(),
                description,
                cleared,
                restart_hint: "the removed override keeps running until the next driver init — restart Windows (default mode) or disable/enable the GPU (GSP mode) to fall back to the on-flash VBIOS".to_string(),
            })
        }
        #[cfg(not(all(windows, feature = "vbios-override")))]
        {
            let _ = target;
            Err(Error::from(
                "vbios override is Windows-only (vix loader registry lane)",
            ))
        }
    }
}

#[cfg(test)]
mod pair_plan_tests {
    use super::PrivateVfPairPlane::{Oc, PreOc};
    use super::{PrivateVfPairPlane, plan_private_vf_oc_order, plan_private_vf_pair_order};

    /// The operator's two canonical cases (2026-09-30): raising the OC
    /// plane brings the PRE-OC plane up FIRST; raising the PRE-OC plane
    /// brings the OC plane up AFTER.
    #[test]
    fn raising_oc_bring_pre_oc_up_first() {
        assert_eq!(
            plan_private_vf_pair_order(0, 0, 100_000),
            Some((PreOc, Some(Oc)))
        );
    }

    #[test]
    fn raising_pre_oc_brings_oc_up_after() {
        assert_eq!(
            plan_private_vf_pair_order(100_000, 100_000, 200_000),
            Some((PreOc, Some(Oc)))
        );
    }

    /// Table-driven case analysis (raise / lower / split / single-sided /
    /// no-op).
    #[test]
    fn plan_case_analysis() {
        use plan_private_vf_pair_order as plan;
        // lower: B leads
        assert_eq!(plan(200_000, 200_000, 100_000), Some((Oc, Some(PreOc))));
        // split: the rising plane (B) leads
        assert_eq!(plan(200_000, 100_000, 150_000), Some((Oc, Some(PreOc))));
        // split: the rising plane (B) leads, A falls after
        assert_eq!(plan(200_000, 50_000, 120_000), Some((Oc, Some(PreOc))));
        // only B rises (A already at target)
        assert_eq!(plan(200_000, 100_000, 200_000), Some((Oc, None)));
        // only A falls (B already at target)
        assert_eq!(plan(200_000, 100_000, 100_000), Some((PreOc, None)));
        // no-op
        assert_eq!(plan(100_000, 100_000, 100_000), None);
    }

    /// The invariant simulation: for every start state with B <= A and
    /// every target, executing the planned phases step by step keeps
    /// A >= B after EVERY write and converges to A == B == target.
    #[test]
    fn pair_plan_maintains_a_ge_b_at_every_step() {
        let states = [
            (0u32, 0u32),
            (200_000, 200_000),
            (200_000, 100_000),
            (100_000, 0),
            (330_400, 165_200),
        ];
        let targets = [0u32, 25_000, 100_000, 165_200, 200_000, 330_400, 400_000];
        for &(a0, b0) in &states {
            for &target in &targets {
                let (mut a, mut b) = (a0, b0);
                assert!(b <= a);
                if let Some((first, second)) = plan_private_vf_pair_order(a, b, target) {
                    let apply = |plane: PrivateVfPairPlane, a: &mut u32, b: &mut u32| match plane {
                        PreOc => *a = target,
                        Oc => *b = target,
                    };
                    apply(first, &mut a, &mut b);
                    assert!(
                        a >= b,
                        "first phase broke A>=B: a={a} b={b} (from {a0}/{b0} → {target})"
                    );
                    if let Some(second) = second {
                        apply(second, &mut a, &mut b);
                        assert!(
                            a >= b,
                            "second phase broke A>=B: a={a} b={b} (from {a0}/{b0} → {target})"
                        );
                    }
                }
                assert_eq!(a, target, "A must converge");
                assert_eq!(b, target, "B must converge");
            }
        }
    }

    /// OC-authoritative plan: the operator's regression case — drag PRE-OC
    /// to +200 then OC to +200 must leave both at +200 (the demand is
    /// already satisfied; the old converge semantics dragged them to a
    /// middle value instead).
    #[test]
    fn oc_plan_case_analysis() {
        use plan_private_vf_oc_order as plan;
        // demand exceeds the pre-boost: A must be raised first
        assert_eq!(plan(0, 0, 200_000), Some(true));
        assert_eq!(plan(100_000, 100_000, 200_000), Some(true));
        // demand within the headroom: B alone (raise or lower)
        assert_eq!(plan(200_000, 100_000, 150_000), Some(false));
        assert_eq!(plan(200_000, 200_000, 100_000), Some(false));
        // demand already satisfied exactly: no-op
        assert_eq!(plan(200_000, 200_000, 200_000), None);
    }

    /// OC-mode simulation: B always converges to the demand, A is a
    /// ratchet (max(A₀, target)) — never lowered by an OC edit — and
    /// A >= B holds after every step.
    #[test]
    fn oc_plan_ratchets_a_and_satisfies_b() {
        let states = [
            (0u32, 0u32),
            (200_000, 200_000),
            (200_000, 100_000),
            (300_000, 50_000),
        ];
        let targets = [0u32, 100_000, 150_000, 200_000, 250_000, 400_000];
        for &(a0, b0) in &states {
            for &target in &targets {
                let (mut a, mut b) = (a0, b0);
                assert!(b <= a);
                if let Some(raise_a_first) = plan_private_vf_oc_order(a, b, target) {
                    if raise_a_first {
                        a = target; // phase 0: A to the demand
                        assert!(a >= b, "A raise broke A>=B: a={a} b={b}");
                    }
                    // phase 1: B to the demand (skipped when already there)
                    if b != target {
                        b = target;
                    }
                    assert!(
                        a >= b,
                        "B move broke A>=B: a={a} b={b} (from {a0}/{b0} → {target})"
                    );
                }
                assert_eq!(b, target, "B must satisfy the demand");
                assert_eq!(a, a0.max(target), "A must ratchet, never lower");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "rm")]
    #[test]
    fn compute_caps_rm_fallback_gate_fails_closed_on_hopper_unknown() {
        use ::nvapi::Architecture;
        use ::nvapi::sys::gpu::{
            NV_GPU_ARCHITECTURE_GB200, NV_GPU_ARCHITECTURE_GH100, NV_GPU_ARCHITECTURE_TU100,
        };

        use ::nvapi::sys::gpu::NV_GPU_ARCH_IMPLEMENTATION_ID;

        let gh100 = Architecture::from_raw(
            NV_GPU_ARCHITECTURE_GH100,
            NV_GPU_ARCH_IMPLEMENTATION_ID::with_repr(0),
        );
        assert!(matches!(gh100, Architecture::GH100(..)));
        assert!(!compute_caps_rm_fallback_allowed(Some(&gh100)));
        let gh100_raw = Architecture::from_raw(
            NV_GPU_ARCHITECTURE_GH100,
            NV_GPU_ARCH_IMPLEMENTATION_ID::with_repr(1),
        );
        assert!(matches!(gh100_raw, Architecture::GH100Raw(..)));
        assert!(!compute_caps_rm_fallback_allowed(Some(&gh100_raw)));
        // Fail-closed scope is broader than GH100: any older/unenumerated
        // architecture mapped to Unknown (and unreadable ArchInfo) disables
        // the RM fallback.
        let unknown = Architecture::Unknown {
            id: ::nvapi::sys::gpu::NV_GPU_ARCHITECTURE_ID::with_repr(0x999),
            implementation: NV_GPU_ARCH_IMPLEMENTATION_ID::with_repr(0),
        };
        assert!(!compute_caps_rm_fallback_allowed(Some(&unknown)));
        assert!(!compute_caps_rm_fallback_allowed(None));
        // Existing fallback behavior stays enabled for verified generations.
        let turing = Architecture::from_raw(
            NV_GPU_ARCHITECTURE_TU100,
            NV_GPU_ARCH_IMPLEMENTATION_ID::with_repr(0),
        );
        assert!(compute_caps_rm_fallback_allowed(Some(&turing)));
        let blackwell = Architecture::from_raw(
            NV_GPU_ARCHITECTURE_GB200,
            NV_GPU_ARCH_IMPLEMENTATION_ID::with_repr(0x0B),
        );
        assert!(compute_caps_rm_fallback_allowed(Some(&blackwell)));
    }

    /// Pascal GP100/P100：`--vf-offset-range` 走 legacy 的 v0x10 门，
    /// 不要求 `tables_v3` 的 3x family。
    #[cfg(windows)]
    #[test]
    fn pascal_vf_offset_range_dispatch_when_present() {
        const P100: &str = "../../nvoc/reverse/VBIOS/P100_GP100_86.00.3b.00.05_10DE_15FA.rom";
        let Ok(d) = std::fs::read(P100) else {
            eprintln!("skip: {P100} not present");
            return;
        };
        let mut img = d.clone();
        let p = patch_vf_offset_range_any_family(&mut img, 0, -300, 300)
            .expect("P100 vf-offset-range dispatch");
        assert_eq!(p.domain, "GPC");
        assert_eq!((p.old_min_mhz, p.old_max_mhz), (0, 0));
        assert_eq!((p.new_min_mhz, p.new_max_mhz), (-300, 300));
        assert_eq!(p.minimum_offset, 0x80C9);
        assert_eq!(p.maximum_offset, 0x80CB);
        // domain != 0 在 Pascal 上 fail closed。
        assert!(patch_vf_offset_range_any_family(&mut img, 1, 0, 100).is_err());
    }

    /// 出厂时钟旗标写面：TU106 的 clocks[1]/offsets[0] 原值 1；改 0 只动
    /// 旗标字节（值域 4B 不动），改回 1 后整镜像与 stock 一致（校验可逆）。
    #[test]
    fn factory_flag_patch_roundtrip_when_present() {
        let Ok(d0) = std::fs::read("../1.rom") else {
            eprintln!("skip: 1.rom not present");
            return;
        };
        let mut img = d0.clone();
        for (is_clock, index) in [(true, 1usize), (false, 0usize)] {
            let p = patch_factory_clock_flag_any_family(&mut img, is_clock, index, 0)
                .expect("factory flag write");
            assert_eq!(p.old_raw, 1);
            assert_eq!(p.new_raw, 0);
            assert_eq!(img[p.offset], 0);
            assert_eq!(
                &img[p.offset + 1..p.offset + 5],
                &d0[p.offset + 1..p.offset + 5]
            );
            let restored = patch_factory_clock_flag_any_family(&mut img, is_clock, index, 1)
                .expect("factory flag restore");
            assert_eq!(restored.old_raw, 0);
            assert_eq!(restored.new_raw, 1);
        }
        assert_eq!(img, d0, "flag roundtrip must restore the stock image");
    }

    #[test]
    fn oem_oc_scanner_wake_classification_is_action_aware() {
        use crate::result::OperationKind;
        for action in [
            OemOcScannerAction::Start,
            OemOcScannerAction::Stop,
            OemOcScannerAction::Revert,
        ] {
            let op = OemOcScanner { action };
            let kind = op.kind();
            assert_eq!(kind, OperationKind::OemOcScanner);
            assert!(kind.is_nvapi_write(), "{action:?} is a write");
        }
        let status = OemOcScanner {
            action: OemOcScannerAction::Status,
        };
        let kind = status.kind();
        assert_eq!(kind, OperationKind::QueryOemOcScannerStatus);
        assert!(!kind.is_nvapi_write(), "status is read-only");
    }

    #[test]
    fn violation_report_uses_first_nonzero_reference_time() {
        let report = violation_status_report(vec![
            (
                "Pwr",
                low_nvml::ViolationStatus {
                    violation_time_ns: 0,
                    reference_time_us: 0,
                    error: None,
                },
            ),
            (
                "Thrm",
                low_nvml::ViolationStatus {
                    violation_time_ns: 42,
                    reference_time_us: 1_234_567,
                    error: None,
                },
            ),
        ])
        .expect("a later successful policy should produce a report");

        assert_eq!(report.reference_time_us, 1_234_567);
        assert_eq!(report.entries.len(), 2);
        assert_eq!(report.entries[1].violation_time_ns, 42);
        assert!(report.entries[1].error.is_none());
    }

    #[test]
    fn violation_report_is_none_when_all_policies_are_unavailable() {
        let report = violation_status_report(vec![
            (
                "Pwr",
                low_nvml::ViolationStatus {
                    violation_time_ns: 0,
                    reference_time_us: 0,
                    error: None,
                },
            ),
            (
                "Thrm",
                low_nvml::ViolationStatus {
                    violation_time_ns: 0,
                    reference_time_us: 0,
                    error: None,
                },
            ),
        ]);

        assert!(report.is_none());
    }

    #[test]
    fn violation_report_preserves_policy_errors_instead_of_zero() {
        let report = violation_status_report(vec![(
            "Pwr",
            low_nvml::ViolationStatus {
                violation_time_ns: 0,
                reference_time_us: 0,
                error: Some("NVML violation_status Pwr: NotSupported".to_string()),
            },
        )])
        .expect("errors should produce a report");
        assert_eq!(report.reference_time_us, 0);
        assert_eq!(report.entries.len(), 1);
        assert!(
            report.entries[0]
                .error
                .as_deref()
                .is_some_and(|e| e.contains("NotSupported"))
        );
    }

    fn synthetic_pstates20_private(enabled: bool) -> Vec<u8> {
        let mut buf = vec![0u8; 20 + 968];
        buf[0..4].copy_from_slice(&81044u32.to_ne_bytes());
        buf[8..12].copy_from_slice(&1u32.to_ne_bytes()); // num_pstates
        buf[12..16].copy_from_slice(&1u32.to_ne_bytes()); // num_clocks
        let base = 20usize;
        buf[base..base + 4].copy_from_slice(&0u32.to_ne_bytes()); // pstate_id P0
        let slot = base + 8;
        buf[slot..slot + 4].copy_from_slice(&0u32.to_ne_bytes()); // domain_raw 0
        let enabled_word = u32::from(enabled);
        buf[slot + 8..slot + 12].copy_from_slice(&enabled_word.to_ne_bytes());
        buf
    }

    #[test]
    fn pstates20_private_delta_slot_locator_finds_exact_slot_only() {
        let buf = synthetic_pstates20_private(true);
        assert_eq!(
            locate_pstates20_private_delta_slot(&buf, 0, 0).expect("exact slot"),
            20 + 8 + 12
        );
        let missing = locate_pstates20_private_delta_slot(&buf, 0, 1)
            .expect_err("wrong domain must not match")
            .to_string();
        assert!(missing.contains("no clock slot"), "{missing}");
        let wrong_pstate = locate_pstates20_private_delta_slot(&buf, 1, 0)
            .expect_err("wrong pstate must not match")
            .to_string();
        assert!(wrong_pstate.contains("no clock slot"), "{wrong_pstate}");
        let disabled =
            locate_pstates20_private_delta_slot(&synthetic_pstates20_private(false), 0, 0)
                .expect_err("disabled slot must be refused")
                .to_string();
        assert!(disabled.contains("DISABLED"), "{disabled}");
        assert!(locate_pstates20_private_delta_slot(&[0u8; 19], 0, 0).is_err());
    }

    #[test]
    fn pstates20_private_caps_counts_to_fixed_block_layout() {
        // 968-byte block: +8..+712 = 16 clocks, +712..+968 = 8 voltages.
        // Header says 22 clocks; bytes at +712 must not parse as a clock slot.
        let mut buf = vec![0u8; 20 + 968];
        buf[0..4].copy_from_slice(&81044u32.to_ne_bytes());
        buf[8..12].copy_from_slice(&1u32.to_ne_bytes()); // num_pstates
        buf[12..16].copy_from_slice(&22u32.to_ne_bytes()); // num_clocks
        let voltage_marker = 20 + 712;
        buf[voltage_marker..voltage_marker + 4].copy_from_slice(&0xABCDu32.to_ne_bytes());
        let dump = parse_pstates20_private(&buf);
        assert_eq!(dump.num_clocks, 22);
        assert_eq!(dump.pstates.len(), 1);
        assert_eq!(dump.pstates[0].clocks.len(), 16);
        assert!(
            dump.pstates[0]
                .clocks
                .iter()
                .all(|clock| clock.domain_id != 0xABCD)
        );
        assert!(locate_pstates20_private_delta_slot(&buf, 0, 0xABCD).is_err());
    }

    #[test]
    fn clk_domain_record_bits_map_to_measure_universe() {
        assert_eq!(clk_domain_record_bit_to_measure_domain(0), Some(0));
        assert_eq!(clk_domain_record_bit_to_measure_domain(1), Some(1));
        assert_eq!(clk_domain_record_bit_to_measure_domain(2), Some(4));
        assert_eq!(clk_domain_record_bit_to_measure_domain(3), Some(2));
        assert_eq!(clk_domain_record_bit_to_measure_domain(4), Some(3));
        assert_eq!(clk_domain_record_bit_to_measure_domain(7), Some(6));
        assert_eq!(clk_domain_record_bit_to_measure_domain(9), Some(5));
        for bit in [5, 6, 8, 10, 21, 31] {
            assert_eq!(clk_domain_record_bit_to_measure_domain(bit), None);
        }
    }

    fn private_cooler(index: u32) -> ::nvapi::PrivateCoolerInfo {
        ::nvapi::PrivateCoolerInfo {
            index,
            cooler_type: 0,
            min: 100,
            max: 3000,
            current: 1500,
            current_level_percent: Some(50),
            current_pwm_percent: Some(50),
        }
    }

    #[test]
    fn private_fan_index_maps_to_one_based_fan_cooler_id() {
        use ::nvapi::FanCoolerId;
        assert_eq!(fan_cooler_id_for_ordinal(0), Some(FanCoolerId::Cooler1));
        assert_eq!(fan_cooler_id_for_ordinal(1), Some(FanCoolerId::Cooler2));
        assert_eq!(fan_cooler_id_for_ordinal(2), None);
    }

    #[test]
    fn cooler_info_policies_use_one_based_fan_cooler_id() {
        use ::nvapi::FanCoolerId;
        use std::collections::BTreeMap;

        let policies = BTreeMap::from([
            (FanCoolerId::Cooler1, CoolerPolicy::Manual),
            (
                FanCoolerId::Cooler2,
                CoolerPolicy::TemperatureContinuousSoftware,
            ),
        ]);
        let default_policies = BTreeMap::from([
            (FanCoolerId::Cooler1, CoolerPolicy::Default),
            (FanCoolerId::Cooler2, CoolerPolicy::TemperatureContinuous),
        ]);

        let entries = nvapi_cooler_info_entries(
            vec![private_cooler(0), private_cooler(1)],
            &policies,
            &default_policies,
            &BTreeMap::new(),
        );

        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].index, 0);
        assert_eq!(entries[0].control_policy, Some(1)); // Manual
        assert_eq!(entries[0].default_policy, Some(32)); // Default
        assert_eq!(entries[1].index, 1);
        assert_eq!(entries[1].control_policy, Some(16)); // TemperatureContinuousSoftware
        assert_eq!(entries[1].default_policy, Some(8)); // TemperatureContinuous
    }

    #[test]
    fn cooler_info_sparse_mask_uses_ordinal_public_ids() {
        use ::nvapi::FanCoolerId;
        use std::collections::BTreeMap;

        let policies = BTreeMap::from([
            (FanCoolerId::Cooler1, CoolerPolicy::Manual),
            (
                FanCoolerId::Cooler2,
                CoolerPolicy::TemperatureContinuousSoftware,
            ),
        ]);
        let default_policies = BTreeMap::from([
            (FanCoolerId::Cooler1, CoolerPolicy::Default),
            (FanCoolerId::Cooler2, CoolerPolicy::TemperatureContinuous),
        ]);
        // Presence mask bits 0 and 2 (sparse) still describe the two coolers.
        let entries = nvapi_cooler_info_entries(
            vec![private_cooler(0), private_cooler(2)],
            &policies,
            &default_policies,
            &BTreeMap::new(),
        );
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].index, 0);
        assert_eq!(entries[0].control_policy, Some(1));
        assert_eq!(entries[1].index, 2);
        assert_eq!(entries[1].control_policy, Some(16));
        assert_eq!(entries[1].default_policy, Some(8));
    }

    #[test]
    fn cooler_info_absent_public_policies_are_none() {
        use ::nvapi::FanCoolerId;
        use std::collections::BTreeMap;

        let infos = vec![private_cooler(0), private_cooler(1)];

        let entries = nvapi_cooler_info_entries(
            infos.clone(),
            &BTreeMap::new(),
            &BTreeMap::new(),
            &BTreeMap::new(),
        );
        for entry in &entries {
            assert_eq!(entry.control_policy, None);
            assert_eq!(entry.default_policy, None);
        }

        // Partial public readback: Cooler1 resolves, missing Cooler2 stays None.
        let policies = BTreeMap::from([(FanCoolerId::Cooler1, CoolerPolicy::Manual)]);
        let default_policies = BTreeMap::from([(FanCoolerId::Cooler1, CoolerPolicy::Default)]);
        let entries =
            nvapi_cooler_info_entries(infos, &policies, &default_policies, &BTreeMap::new());
        assert_eq!(entries[0].control_policy, Some(1));
        assert_eq!(entries[0].default_policy, Some(32));
        assert_eq!(entries[1].control_policy, None);
        assert_eq!(entries[1].default_policy, None);
    }

    #[test]
    fn cooler_info_exposes_private_level_and_public_level_distinct_from_pwm() {
        use ::nvapi::FanCoolerId;
        use std::collections::BTreeMap;

        let status = |level: u32| ::nvapi::CoolerStatus {
            current_level: Percentage(level),
            current_level_range: ::nvapi::Range {
                min: Percentage(0),
                max: Percentage(100),
            },
            active: true,
            current_tach: Some(::nvapi::Rpm(1500)),
        };
        let statuses = BTreeMap::from([
            (FanCoolerId::Cooler1, status(41)),
            (FanCoolerId::Cooler2, status(42)),
        ]);
        let entries = nvapi_cooler_info_entries(
            vec![private_cooler(0), private_cooler(1)],
            &BTreeMap::new(),
            &BTreeMap::new(),
            &statuses,
        );
        assert_eq!(entries[0].current_level_percent, Some(50));
        assert_eq!(entries[0].current_pwm_percent, Some(50));
        assert_eq!(entries[0].public_level_percent, Some(41));
        assert_eq!(entries[1].public_level_percent, Some(42));
    }
}
