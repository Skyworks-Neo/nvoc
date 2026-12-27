mod conv;
pub mod dll_path;
#[cfg(feature = "doctor")]
pub mod doctor;
#[cfg(feature = "doctor")]
pub mod doctor_baselines;
#[cfg(feature = "doctor")]
pub(crate) mod doctor_matrix;
mod error;
mod gpu;
mod gpu_type;
#[cfg(feature = "kmd")]
pub mod kmd;
/// Linux B′ 车道：GSP vBIOS override 的 conf/firmware/apply/status/reset
/// （Linux-only；Windows 不编译该模块）。
#[cfg(all(target_os = "linux", feature = "linux-vbios"))]
pub mod linux_vbios;

pub use gpu::nvapi_init_attempted;
/// open-gpu-kernel-modules 的 GSP vBIOS override 补丁器（锚点插入，幂等；
/// Linux-only，Windows 不编译该模块）。
#[cfg(all(target_os = "linux", feature = "module-patch"))]
pub mod module_patch;
mod nvapi;
/// Native deterministic read-only NVAPI compatibility audit (catalog probes,
/// Xid guard, verdict heuristics, JSON/Markdown reports + baseline diff).
#[cfg(feature = "nvapi-audit")]
pub mod nvapi_audit;
pub mod nvml;
pub mod operation;
#[cfg(feature = "profile")]
pub mod profile;
pub mod result;
#[cfg(feature = "rm")]
pub mod rm;
pub mod target;
mod types;
pub use nvoc_vbios as vbios;
/// vix loader 车道（`vbios` REG_BINARY 注册表 override）——Windows-only，
/// 内容已 cfg 门控。
#[cfg(feature = "vbios-override")]
pub mod vbios_override;

pub use self::nvapi::{
    CoolerTarget, GpuTdpTempLimits, VfpLockRequest, nvapi_overvolt_reported, set_nvapi_overvolt,
};
pub use ::nvapi::sys::gpu::power::undocumented::Wm2AcousticMode;
pub use ::nvapi::{CelsiusShifted, PffCurve, PffPoint};
pub use ::nvapi::{ClockDomainControl, P0VoltageBounds, VoltRails};
pub use ::nvapi::{FramerateLimitProbe, framerate_limit_probe, framerate_limit_supported};
pub use ::nvapi::{
    POWER_COMMAND_ENVELOPE_FLOOR_MW, POWER_COMMAND_ENVELOPE_MULTIPLE, power_command_envelope_max_mw,
};
pub use conv::ConvertEnum;
#[cfg(feature = "doctor")]
pub use doctor::{
    INTERFACE_VERSION_EX_ID, INTERFACE_VERSION_STRING_ID, NvapiDoctorEntry, NvapiDoctorMatrixEntry,
    NvapiDoctorMatrixSummary, NvapiDoctorReport, NvapiInterfaceClass, nvapi_doctor_report,
};
#[cfg(feature = "doctor")]
pub use doctor_baselines::DoctorBaseline;
pub use error::Error;
pub use gpu::{GpuSelector, nvapi_interface_version};
pub use gpu_type::{
    ArchOcPrior, FabricDomain, FabricTree, GpuOcParams, GpuType, GpuVoltageLimitParams,
    GpuVoltageLockParams, OcPriorPoint,
};
pub use operation::{
    BoostLockProbe, CheckVoltageFrequency, ClearEdid, ClearVbiosOverride, ClkDomainFieldSlotsInfo,
    DisableNvapiThermalSim, GetFanCurves, GetPowerMode, GpuOperation, NvapiI2cTransaction,
    NvapiThermalChannelSnapshot, NvapiThermalInputChannel, NvapiThermalInputState, OemOcScanner,
    OemOcScannerAction, PmgrArbiterProbe, PrivateVfPairPlane, PrivateVfPairReport,
    PrivateVfPairWrite, ProbeVoltageLimits, QueryApiRestriction, QueryAutoBoost, QueryClockOffset,
    QueryDisplays, QueryDomainVfpIndices, QueryDomainVfpPoints, QueryEdid, QueryFanInfo,
    QueryGpuInfo, QueryGpuSettings, QueryGpuStatus, QueryLegacyCoreOvervoltRanges,
    QueryLegacyP0CoreMaxVoltageDelta, QueryNvapiAdcDevices, QueryNvapiArchInfo, QueryNvapiBarInfo,
    QueryNvapiBoostLocks, QueryNvapiClkDomainFieldSlots, QueryNvapiClkDomainFreq,
    QueryNvapiClkDomainFreqDetail, QueryNvapiClkDomainFreqDirect, QueryNvapiClkDomainFreqsBatch,
    QueryNvapiClkDomainFreqsEnum, QueryNvapiClkDomains, QueryNvapiClkVfControl,
    QueryNvapiClkVfPoints, QueryNvapiCompactThermalPolicies, QueryNvapiComputeCaps,
    QueryNvapiCoolerInfo, QueryNvapiCoreVoltageControl, QueryNvapiCounterMeasureBlocked,
    QueryNvapiDNotifier, QueryNvapiFanPolicyInfo, QueryNvapiFramerateLimit,
    QueryNvapiFreqsEnumBlocked, QueryNvapiI2cRead, QueryNvapiOcScannerIncomplete,
    QueryNvapiPStateLevels, QueryNvapiPStateLockStatus, QueryNvapiPmgrVoltageArbiter,
    QueryNvapiPowerCeiling, QueryNvapiPowerChannels, QueryNvapiPowerCommand,
    QueryNvapiPstates20Private, QueryNvapiRatedTdp, QueryNvapiRegisterThermals,
    QueryNvapiTargetRemoveTdpFlags, QueryNvapiTargetTempPolicies, QueryNvapiTargetTempPolicyIndex,
    QueryNvapiTgpWattRange, QueryNvapiThermalChannels, QueryNvapiThermalInputs,
    QueryNvapiThermalPoliciesStatus, QueryNvapiThermalSettings, QueryNvapiThermalSim,
    QueryNvapiTopRelsRatio, QueryNvapiVfeTables, QueryNvapiVoltDevices, QueryNvapiVoltRails,
    QueryPowerControl, QueryPowerLimits, QueryPstateBaseVoltage, QueryPstates,
    QuerySupportedApplicationsClocks, QueryTdpTempLimits, QueryTemperatureThresholds,
    QueryThrottleReasons, QueryTopRelsRelations, QueryVbiosImage, QueryVbiosMxmVersion,
    QueryVbiosOemInfo, QueryVbiosOverrideStatus, QueryVbiosSecurityInfo, QueryVbiosStatusString,
    QueryVbiosVersion, QueryVfpPointVoltage, QueryViolationStatus, QueryVoltageBoost,
    ResetAutoboostStatus, ResetCoolerLevels, ResetFanCurve, ResetFanSpeed, ResetForcePstate,
    ResetFreqLock, ResetLegacyApplicationFreqLock, ResetLegacyGpcRailOvervoltLimit,
    ResetNvapiFanControl, ResetNvapiPowerLimits, ResetNvapiSensorLimits, ResetNvapiTgpWatt,
    ResetNvapiThermalInputs, ResetNvapiThermalPolicyCurve, ResetNvapiVfpPrivate,
    ResetNvapiVoltRailLimit, ResetPstateGlobalFreqOffset, ResetPublicVftableGpcLock,
    ResetPublicVftableOffset, ResetSubdomainFreqRatio, ResetTopRelsRatioToDefault,
    ResetVfpFrequencyLock, RestartDisplayDriver, SetApplicationsClocks, SetAutoboostStatus,
    SetAutoboostSupport, SetBb2Active, SetClockOffset, SetCoolerLevels, SetDomainVfpDeltas,
    SetEdid, SetFanCurve, SetFanPercent, SetFanRpm, SetFanSpeed, SetFanStop, SetForcePstate,
    SetGpcVoltLock, SetLegacyClocks, SetLockedClocks, SetNvapiBackgroundOcScanner,
    SetNvapiClkDomainOffset, SetNvapiCoreVoltageControl, SetNvapiDNotifier, SetNvapiDynamicBoost,
    SetNvapiEccConfiguration, SetNvapiFramerateLimit, SetNvapiI2cWrite, SetNvapiOverclockedPstates,
    SetNvapiOvervolt, SetNvapiPStateNative, SetNvapiPerfFreqCap, SetNvapiPerfLevelLock,
    SetNvapiPmgrVoltageArbiter, SetNvapiPowerChannelValue, SetNvapiPowerCommand,
    SetNvapiPowerLimits, SetNvapiPstateLock, SetNvapiPstates20PrivateDelta, SetNvapiSensorLimits,
    SetNvapiTargetTemp, SetNvapiTgpWatt, SetNvapiThermalInput, SetNvapiThermalPolicyCurve,
    SetNvapiThermalPolicyRemoveTdp, SetNvapiThermalSim, SetNvapiTopRelsRatio, SetNvapiVfeVarEntry,
    SetNvapiVfpPointPrivate, SetNvapiVfpRangePerPointPrivate, SetNvapiVfpRangePrivate,
    SetNvapiVoltRailOffset, SetNvapiVoltRailSlot, SetNvapiVoltRailTarget, SetNvmlAcousticTemp,
    SetNvmlPstateLock, SetPowerControlRow, SetPowerLimit, SetPowerMode, SetPstateBaseVoltage,
    SetPstateClockOffset, SetPublicVftablePointOffset, SetPublicVftableRangeOffset,
    SetSubdomainFreqRatio, SetTemperatureLimit, SetVbiosDirectPatch, SetVbiosOverride,
    SetVfpFrequencyLock, SetVfpLockEntries, SetVoltageBoost, SetWm2Active, SetWm2Mode,
    TOPRELS_MIN_TESTED_RAW, TgpWattRangeInfo, TopRelsRelationRow,
    clk_domain_record_bit_to_measure_domain, detect_gpu_type, fetch_gpu_type,
    find_matching_vfp_point, is_server_pascal_dual_plane, legacy_core_overvolt_ranges,
    legacy_p0_core_max_voltage_delta, nvapi_status_name, nvml_pstate_to_index, nvml_pstate_to_str,
    parse_nvapi_locked_voltage_target, parse_nvml_fan_control_policy, parse_nvml_pstate,
    plan_private_vf_oc_order, plan_private_vf_pair_order, query_domain_vf_points_indexed,
    query_domain_vfp_indices, resolve_toprels_relation, run, run_many, set_nvapi_cooler_settings,
    set_nvapi_domain_vfp_deltas, set_nvapi_legacy_clocks, set_nvapi_pstate_clock_offsets,
    set_nvapi_vfp_curve_delta, set_private_vf_oc_offset, set_private_vf_pair_offset,
    sync_memory_pstate_as_p0, try_parse_nvml_pstate,
};
pub use result::{
    ApiRestrictionState, AppliedValue, AutoBoostState, BatchReport, ClockOffset,
    CompactPolicyStatusEntry, DNotifierInfo, DNotifierLevel, DisplayInfo, EdidData,
    FanCurvePointReadout, FanCurveReadout, FanCurvesReadout, FanInfo, NvapiCoolerInfoEntry,
    NvapiFanPolicyEntry, NvapiFanPolicyInfo, NvapiFanRpmResult, NvapiPStateLockEntry,
    NvapiPStateLockStatus, NvapiPStateNativeLock, NvapiPerfFreqCap, OperationKind, OperationReport,
    OperationWarning, PStateLevelEntry, PStateLevelsInfo, PowerLimits, PowerModeStatus,
    PstateBaseVoltage, PstateClockRange, SupportedApplicationClocks, TargetOutcome,
    TargetTempPolicy, TdpTempLimits, TemperatureThreshold, ThermalPolicyStatusEntry,
    ThermalSensorReading, ThrottleReason, ThrottleStatus, VbiosDirectPatchApply,
    VbiosDirectPatchEntry, VbiosImageReadout, VbiosOemInfo, VbiosOverrideAdapterStatus,
    VbiosOverrideApply, VbiosOverrideClear, VbiosOverridePowerPatch, VbiosRomOverrideFragment,
    VbiosSecurityInfo, VfeTablesState, VfeVarWrite, ViolationEntry, ViolationStatusReport,
    VoltageBoostState, VoltageFrequencyCheck, VoltageLimits,
};
pub use target::{
    BackendSet, GpuId, GpuTarget, PciAddress, TargetInventory, discover_targets,
    gpu_id_from_nvml_device, pci_address_from_nvml_device, select_targets,
};
pub use types::{NvapiLockedVoltageTarget, VfpResetDomain};

pub use ::nvapi::hi::{
    Celsius, ClkVfControlPointPrivate, ClkVfControlPrivate, ClkVfDomainClass, ClkVfDomainHint,
    ClkVfPointPrivate, ClkVfPointsPrivate, ClkVfRawRecord, ClkVfSegmentKind, ClockDomain,
    ClockLockEntry, ClockLockMode, CoolerControl, CoolerPolicy, CoolerSettings, DisplayId,
    FanCoolerId, GpuInfo, GpuSettings, GpuStatus, Kilohertz, KilohertzDelta, Microvolts,
    MicrovoltsDelta, PState, Percentage, PerfLimitId, SensorThrottle, VfPoint, VfPointType,
    VoltageDomain,
};
pub use ::nvapi::{ClkVfSegment, clk_vf_delta_for_target, clk_vf_effect_for_delta};

/// Most recent NVAPI status failure on this thread, or `None`. nvapi
/// records it in a thread-local as every failed call funnels through
/// `status_result`, so wrapper layers that swallow the error into
/// `Option::None` (rendered downstream as "supported: no") no longer hide
/// the original status code — e.g. `-9 INCOMPATIBLE_STRUCT_VERSION` on a
/// stamp-gated family reads completely differently from a true absence.
pub fn last_status_error() -> Option<String> {
    ::nvapi::last_status_error()
}

/// Forget the recorded failure — call at the start of each top-level
/// command so annotations describe the current run only.
pub fn clear_status_error() {
    ::nvapi::clear_status_error()
}

#[cfg(all(windows, feature = "vbios-override"))]
pub use operation::match_nvidia_adapter;
