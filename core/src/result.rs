use super::{Error, target::GpuId};

/// Logical operation requested through the structured GPU operation API.
///
/// This identifies the high-level operation exposed to callers in
/// [`OperationReport`] and [`BatchReport`]. It does not always name the lowest
/// level driver primitive used to implement the operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperationKind {
    QueryGpuInfo,
    QueryGpuSettings,
    QueryGpuStatus,
    QueryNvapiArchInfo,
    QueryNvapiCounterMeasureBlocked,
    QueryNvapiFreqsEnumBlocked,
    QueryPowerLimits,
    SetPowerLimit,
    QueryTemperatureThresholds,
    SetTemperatureLimit,
    /// Set the NVML acoustic target temperature (`ACOUSTIC_CURR` threshold) —
    /// the Linux-native target-temp channel. Windows rejects the NVML
    /// threshold setter family; see `SetNvmlAcousticTemp`.
    SetNvmlAcousticTemp,
    QueryPstates,
    QuerySupportedApplicationsClocks,
    QueryClockOffset,
    QueryPstateBaseVoltage,
    SetClockOffset,
    SetApplicationsClocks,
    ResetLegacyApplicationFreqLock,
    SetLockedClocks,
    ResetFreqLock,
    QueryFanInfo,
    SetFanSpeed,
    ResetFanSpeed,
    SetPstateBaseVoltage,
    ResetLegacyGpcRailOvervoltLimit,
    SetPstateClockOffset,
    SetCoolerLevels,
    QueryVfpPointVoltage,
    SetVfpFrequencyLock,
    ResetVfpFrequencyLock,
    SetVfpLockEntries,
    SetGpcVoltLock,
    ResetPublicVftableOffset,
    ResetPublicVftableGpcLock,
    SetPublicVftablePointOffset,
    SetPublicVftableRangeOffset,
    SetDomainVfpDeltas,
    QueryDomainVfpPoints,
    QueryDomainVfpIndices,
    QueryLegacyCoreOvervoltRanges,
    QueryLegacyP0CoreMaxVoltageDelta,
    QueryNvapiThermalSettings,
    GetPowerMode,
    SetPowerMode,
    SetNvapiPerfLevelLock,
    SetNvapiOvervolt,
    QueryVoltageBoost,
    SetVoltageBoost,
    QueryNvapiVfeTables,
    SetNvapiVfeVarEntry,
    SetNvapiPowerLimits,
    SetNvapiSensorLimits,
    SetNvapiDynamicBoost,
    SetNvapiTgpWatt,
    ResetNvapiTgpWatt,
    QueryNvapiTgpWattRange,
    QueryPowerControl,
    SetPowerControlRow,
    QueryNvapiTargetTempPolicies,
    QueryNvapiTargetTempPolicyIndex,
    SetNvapiTargetTemp,
    QueryNvapiDNotifier,
    SetNvapiDNotifier,
    QueryNvapiPowerCeiling,
    QueryNvapiVoltRails,
    QueryNvapiFramerateLimit,
    SetNvapiFramerateLimit,
    QueryNvapiI2cRead,
    SetNvapiI2cWrite,
    /// Enumerate the melonVolt voltage domains (0xA38ACF9D): per-domain
    /// min/step/max/default µV window (see `nvapi::VoltDevice`).
    QueryNvapiVoltDevices,
    /// PCI BAR topology (0xE4B701E3): per-BAR {tag, size-MiB, base} records
    /// (see `nvapi::BarRecord`).
    QueryNvapiBarInfo,
    /// Compute/topology capability counters (GPU-Z 2.71 audit gap-fill):
    /// VPE / raster-backend / TPC / SM / SP / core / shader-pipe /
    /// shader-sub-pipe / partition counts + active-outputs mask, each
    /// `None` where the board refuses the counter.
    QueryNvapiComputeCaps,
    /// PowerChannels policy table (0x67F31384, xOCD v4 2672B layout):
    /// per-channel (policyId, subtype, min/default/max) — board power in
    /// raw mW (policyId 0, defaults match the card TGP spec on all four
    /// live generations) and per-rail OCP current in raw mA (50-series
    /// (19,13)/(19,12), Ampere+Ada (13,19), Turing (6,19), Pascal none);
    /// plus the live control-block values with geometry detection. See
    /// docs/reverse-engineering/nvapi/xocd-oc-tool-audit.md §16.
    QueryNvapiPowerChannels,
    /// ExtendedLimits PowerCommand channel read (NDA 0x33AB0353 GET, packet
    /// stamp v1|1320): one (channel, command) cell of the kernel power-command
    /// lease — `command` 0xF8 = observed, 0xFE = the kernel power-cap request.
    /// Live: only channel 0 answers on Pascal/Ada, where 0xFE reads the board
    /// power in mW (matches NVML/the PowerChannels table); unpkg 0xF8 is the
    /// 0xFFFFFFFF unset sentinel. See xocd audit §18.6/§18.8.
    QueryNvapiPowerCommand,
    /// PerfClientLimits 7-domain lock snapshot (0xE440B867 v2 780B):
    /// clock-range locks (id 0/1, mode 2, kHz bounds — the `-lgc` family)
    /// and the V/F voltage lock (id 6, mode 3, µV). Live-verified both
    /// ways on RTX 2070 (xocd audit §16.2).
    QueryNvapiBoostLocks,
    /// ThermChannel capability map (0x0BC8163D v2) — populated channel
    /// metadata + the primary channel index per thermal type (GPU_AVG /
    /// hotspot / board / VRAM / PWR_SUPPLY), joined with the live
    /// temperatures (0x65FE3AAD v2, 8.8 fixed point ÷256 °C; index
    /// semantics 0=GPU/1=hotspot/VRAM=2(RTX50)/7(RTX40)/9(older)).
    QueryNvapiThermalChannels,
    /// ThermChannel per-channel temperature-sim input state (CONTROL half,
    /// 0xa933ce98 v3): applied flag + simulated reading, channels 0..=5.
    QueryNvapiThermalInputs,
    /// Arm one channel's temperature-sim input (0x8df19fa2, mVolt-exact
    /// recipe; standalone verified on 5060 Ti / 621.24).
    SetNvapiThermalInput,
    /// Restore temperature-sim inputs to "follow the real sensor".
    ResetNvapiThermalInputs,
    /// Write one slot's thermal-policy throttle curve (mVolt Thermal limits
    /// write face; the working policy-write path on RTX50/621.24).
    SetNvapiThermalPolicyCurve,
    /// Restore a slot's throttle curve to stock.
    ResetNvapiThermalPolicyCurve,
    /// Documented ClientThermalPoliciesGetStatus family: per-armed thermal
    /// policy — temp wall, bRemoveTdpLimit, PFF throttle curve. The read-back
    /// of `set-temp-limit --nvapi --pff-curve/--remove-tdp-limit` (10/40-series
    /// lane; RTX 50 desktop arms no policies).
    QueryNvapiThermalPoliciesStatus,
    /// Raw field-level RMW flipping bRemoveTdpLimit on every armed policy
    /// (the only TRUE-write recipe that retains on desktop — full-struct
    /// writes with touched/cleared pff bits are accepted-but-dropped).
    SetNvapiThermalPolicyRemoveTdp,
    /// Per-slot bRemoveTdpLimit mirror from the raw TARGET v2|984 buffer
    /// (entry dword14, active-low). The readout lane for GPUs where the
    /// documented STATUS family arms nothing (RTX 50 desktop).
    QueryNvapiTargetRemoveTdpFlags,
    /// Compact per-slot thermal-policy STATUS via the RM lane (impl method
    /// 0x0700018F + RM control 0x2080852C, the mVolt+ "Thermal limits"
    /// readout): temp wall + bRemoveTdpLimit + PFF curve + live throttle
    /// quad per armed slot. Stays alive where the documented family arms
    /// nothing (RTX 50 desktop).
    QueryNvapiCompactThermalPolicies,
    /// Raw-register thermal views (NvAPI_GPU_RegisterOp 0x2EB3C140, read
    /// flag): per-chip GDDR6x/GDDR7 sensor temperatures (0x9024C0 family,
    /// LACT-parity) plus the Blackwell+ aggregated hotspot register
    /// (0xAD0AA0) fallback.
    QueryNvapiRegisterThermals,
    /// PowerChannels control write (0xAFFC2279): raw driver-unit value on
    /// any populated channel identity (mA on OCP current channels, mW on
    /// the board-power row), generation-resolved by nvapi-rs
    /// (`set_power_channel_value`, RMW + readback + rollback inside);
    /// the CLI's nvvdd/msvdd aliases resolve to the generation's OCP pair,
    /// or any `get-pwr-cur-info` index can be targeted. HIGH RISK:
    /// raising an OCP ceiling disables a safety net.
    SetNvapiPowerChannelValue,
    /// ExtendedLimits PowerCommand write (NDA 0x17695269 SET, packet stamp
    /// v1|1320): raw value on one (channel, command) cell, verified by
    /// re-read inside nvapi-rs. `command` 0xFE drives the kernel-side
    /// power-cap request — the caller owns the baseline. HIGH RISK on 0xFE.
    SetNvapiPowerCommand,
    /// TopRels relation-ratio read (0xCBFF71D0, U16.16 at the resolved
    /// offset). Control GET exposes live ratios on 50-series/GB10; Windows
    /// 621.40 Ada returns 11 relation records with payload 0 and zero live
    /// control dwords (no ratio carrier), so no ratio is reported.
    QueryNvapiTopRelsRatio,
    /// TopRels relation-ratio write (0xEF3D20EA, 0.7–1.2 envelope; 0.9 =
    /// the exact hardware literal 0xE660). DANGEROUS driver-wide clock-tree
    /// write, documented on 50-series/Blackwell; GB10 relations rows 3-6 exist
    /// but its write path is not live-verified; Windows 621.40 Ada exposes 11
    /// zero-payload relation records (no carrier); full snapshot/rollback recipe.
    SetNvapiTopRelsRatio,
    /// Restore the TopRels GPC:XBAR ratio from the DRIVER-REPORTED default
    /// (GetInfo relation payload — not a hard-coded value). No-op output
    /// None when the driver exposes no default for the edge.
    ResetTopRelsRatioToDefault,
    SetTopRelsRatioSlotRaw,
    SetSubdomainFreqRatio,
    ResetSubdomainFreqRatio,
    QuerySubdomainFreqRatioSlot,
    QueryTopRelsRelations,
    SetNvapiVoltRailOffset,
    /// Set a volt-rail to an absolute target voltage (mV) by deriving the
    /// required µV offset from the live control/status snapshot. Shares the
    /// melonVolt write path with [`OperationKind::SetNvapiVoltRailOffset`].
    SetNvapiVoltRailTarget,
    /// Write one melonVolt payload slot (0..5) of a volt-rail control entry.
    /// Slot 0 = the µV offset [`OperationKind::SetNvapiVoltRailOffset`]
    /// covers; slot 2 = VRM max wall offset, slot 3 = VMIN/min-hold offset
    /// (both P100/582.41-pinned); slots 1/4/5 are firmware-opaque payload
    /// dwords.
    SetNvapiVoltRailSlot,
    /// Zero melonVolt payload slots back to stock (default: all six payload
    /// slots 0..5; `slot` narrows to one slot 0..5).
    ResetNvapiVoltRailLimit,
    /// Query the controllable clock-domain block (private ClockClient
    /// GetControl, RM 0x2080901b) — mask + per-domain type/range/offset.
    /// The Blackwell XBar family (reverse/melonvolt/xbar.txt).
    QueryNvapiClkDomains,
    /// Resolve one ClkDomains record's runtime type and xOCD semantic
    /// frequency/voltage VALUES[] slots. Read-only.
    QueryNvapiClkDomainFieldSlots,
    /// Measure one domain's physical clock (private ClockClient
    /// MEASURE_FREQ, RM 0x20809006) via two-sample Δcounter/Δtimestamp.
    QueryNvapiClkDomainFreq,
    /// Write a signed kHz offset into one clock-domain's control record
    /// (private ClockClient SET_CONTROL, RM 0x2080d01c). DANGEROUS GPU clock
    /// write: snapshots the full GetControl block, version-gates (magic
    /// 0x10964), patches a copy, SETs, readbacks, restores on mismatch;
    /// `temporary` restores the snapshot before returning.
    SetNvapiClkDomainOffset,
    /// Set the ECC memory configuration (public NvAPI_GPU_SetECCConfiguration
    /// 0x1CF639D9) — enable/disable ECC, immediately or deferred to reboot;
    /// the configuration persists in non-volatile memory.
    SetNvapiEccConfiguration,
    /// Query the private ClockClient V/F-POINTS read path (GetInfo 0x8895B510
    /// → GetStatus 0x7FEE9032) — per-bank point masks + V/F curve records
    /// (units calibrated vs the public GPC VFP curve).
    QueryNvapiClkVfPoints,
    /// Read the private V/F-POINTS CONTROL override table (GetControl
    /// 0xDA025C3E) — the raw mode/value readback for everything the private
    /// SetControl 0xFEC00D04 writes. All-zero at stock.
    QueryNvapiClkVfControl,
    /// Read the full VBIOS image via `NvAPI_GPU_GetVbiosImage`
    /// (0xFC13EE11, escape 0x0700003E). On legacy drivers this escape
    /// succeeds where the VFP-curve escape 0x0700004A is
    /// kernel-unimplemented, making it the viable path to the V/F curve
    /// (BIT VoltageTable) on old GPUs.
    QueryVbiosImage,
    /// Read the VBIOS security info block via `NvAPI_GPU_GetVbiosSecurityInfo`
    /// (0x8D3AC6B9, V1/V2/V3 layouts).
    QueryVbiosSecurityInfo,
    /// Read neutral VBIOS OEM strings via `NvAPI_GPU_GetVbiosOemInfo`
    /// (0xBCA92AD5, stamp 0x100C4).
    QueryVbiosOemInfo,
    /// Read the private `BIOS_GET_INFO` index-6 MXM version dword via
    /// `NvAPI_GPU_GetVbiosMxmVersion` (0xE1D5DABA, no stamp). Values and
    /// units are unproven; `0` does not prove a non-MXM board.
    QueryVbiosMxmVersion,
    QueryVbiosStatusString,
    /// Read the VBIOS version string via `NvAPI_GPU_GetVbiosVersionString`.
    QueryVbiosVersion,
    /// Read the vix-lane `vbios` registry override status (presence / size /
    /// prefix) across display adapters via SetupDi enumeration. Read-only.
    QueryVbiosOverrideStatus,
    /// Write the `vbios` REG_BINARY override (vix loader lane) into the GPU's
    /// display-class driver key. HIGH RISK: consumed at driver init — takes
    /// effect after a Windows restart (default mode) or a GPU restart in GSP
    /// firmware mode; `ClearVbiosOverride` restores the on-flash image.
    SetVbiosOverride,
    /// Write mVolt-lane `romOverride00..` direct-patch fragments (in-place
    /// byte patches the driver applies to the in-memory VBIOS shadow at init —
    /// no checksum/signature validation afterwards). HIGH RISK.
    SetVbiosDirectPatch,
    /// Delete the `vbios` override value (fall back to the on-flash VBIOS).
    ClearVbiosOverride,
    /// Write one V/F curve point via the private V/F-POINTS SetControl
    /// (ID 0xFEC00D04, mode 0 absolute / mode 1 delta). DANGEROUS:
    /// snapshots, patches, SETs, readbacks, restores on mismatch.
    SetNvapiVfpPointPrivate,
    /// Write a range of V/F curve points with the same delta via the
    /// private SetControl (single RMW cycle).
    SetNvapiVfpRangePrivate,
    /// Reset every present V/F curve point on a bank by clearing its
    /// mode-0 override via the private SetControl (single RMW cycle).
    ResetNvapiVfpPrivate,
    // OC-gap wraps (2026-08-26 audit follow-up)
    // QueryNvapiPowerMizer withdrawn with the op (2026-08-28) — the GET is a
    // boot-time constant, not a readback (see docs reverse-engineering notes).
    // QueryNvapiDynamicBoost withdrawn with the op (2026-08-26) — the ID is
    // PCF platform status, not the PPAB enable readback.
    QueryNvapiCoreVoltageControl,
    SetNvapiCoreVoltageControl,
    QueryNvapiPmgrVoltageArbiter,
    SetNvapiPmgrVoltageArbiter,
    QueryNvapiRatedTdp,
    SetNvapiBackgroundOcScanner,
    QueryNvapiOcScannerIncomplete,
    // PerfVfeEqu/Var ×4 query kinds withdrawn with the ops (2026-08-26) —
    // see the note in operation.rs.
    /// Temperature-simulation state GET (`GetThermalSimulationMode`) —
    /// `(enable, temperature_celsius)`; Secured-Overrides gated.
    QueryNvapiThermalSim,
    /// Temperature-simulation SET — fake the driver-visible GPU temp.
    /// DANGEROUS; Secured-Overrides gated.
    SetNvapiThermalSim,
    /// Temperature-simulation disable (restore the real sensor).
    DisableNvapiThermalSim,
    /// Batch-measure physical clocks for a set of domains (V3
    /// MEASURE_FREQ, one RM round-trip per sample for the whole set).
    QueryNvapiClkDomainFreqDetail,
    QueryNvapiClkDomainFreqsBatch,
    /// Direct physical clock for one domain — the green-curve MEASURE path
    /// (ID 0x527FC458). One call returns `freq_khz` (no two-sample Δt).
    QueryNvapiClkDomainFreqDirect,
    /// Per-domain legal frequency enumeration (ClockClkDomainFreqsEnum
    /// ID 0x40BDDB36) — a MHz table per selector. Few points = pstate-bin
    /// table; many = the domain's full legal range on its minimum
    /// granularity (moves with applied OC). `Ok(None)` = selector
    /// unsupported on this part (e.g. selector 6 on TU116).
    QueryNvapiClkDomainFreqsEnum,
    QueryNvapiPStateLevels,
    QueryNvapiPStateLockStatus,
    SetNvapiPStateNative,
    ResetNvapiPowerLimits,
    ResetNvapiSensorLimits,
    ResetCoolerLevels,
    ResetPstateGlobalFreqOffset,
    QueryTdpTempLimits,
    ProbeVoltageLimits,
    CheckVoltageFrequency,
    SetLegacyClocks,
    /// Lock one NVML P-State or a contiguous range through the NVAPI path.
    ///
    /// The implementation derives a memory VFP frequency window from the
    /// requested P-State memory clock ranges and applies that window with
    /// NVAPI. This remains distinct from a caller directly requesting
    /// [`OperationKind::SetVfpFrequencyLock`].
    SetNvapiPstateLock,
    /// Lock one NVML P-State or a contiguous range through the NVML path.
    ///
    /// The implementation derives a memory clock window from the requested
    /// P-State memory clock ranges and applies it with NVML locked clocks. This
    /// remains distinct from a caller directly requesting
    /// [`OperationKind::SetLockedClocks`].
    SetNvmlPstateLock,
    SetAutoboostStatus,
    ResetAutoboostStatus,
    QueryAutoBoost,
    SetAutoboostSupport,
    QueryApiRestriction,
    QueryDisplays,
    QueryEdid,
    SetEdid,
    ClearEdid,
    QueryThrottleReasons,
    QueryViolationStatus,
    /// Control NVIDIA's driver-side ("OEM") OC Scanner — the family MSI's
    /// MSIOCScanner drives on drivers >= 455.00 (Start 0xBC4AEE25 /
    /// Stop 0xC28B73DE / Revert 0xCC727B22). The scan runs inside the
    /// driver; the resulting V/F offsets are applied by the driver itself.
    /// Write actions (Start/Stop/Revert) pre-wake GC6; the read-only Status
    /// action uses [`OperationKind::QueryOemOcScannerStatus`] instead.
    OemOcScanner,
    /// Query the driver-side OEM OC Scanner status (read-only — no GC6
    /// pre-wake). Split from [`OperationKind::OemOcScanner`], whose
    /// Start/Stop/Revert actions are writes.
    QueryOemOcScannerStatus,
    /// Force a P-State via the private SetForcePstate (0x025BFB10).
    SetForcePstate,
    /// Release a force-locked pstate via EnableDynamicPstates(enable=0).
    /// SetForcePstate has no unlock path of its own; this is the escape hatch.
    ResetForcePstate,
    /// Restart the display driver (0xB4B26B65) — legacy "apply OC" trigger.
    RestartDisplayDriver,
    /// Battery Boost 2.0 enable/disable (0xD27D0629). Mobile-only.
    SetBb2Active,
    /// Whisper Mode 2.0 enable/disable (0xD27D0629). Mobile-only.
    SetWm2Active,
    /// Whisper Mode 2.0 acoustic mode (0xD27D0629). Mobile-only.
    SetWm2Mode,
    /// Set the GPU frequency perf-cap (PerfLimitsSetStatus NDA 0x32CA4983) —
    /// clamp the perf max/min frequency to a cap value. The ref tool's
    /// `-gpuclk:<MHz>`. Distinct from P-state lock (SetNvapiPStateNative).
    SetNvapiPerfFreqCap,
    /// Toggle the overclocked-pstate unlock (EnableOverclockedPstates NDA
    /// 0xB23B70EE) — opens the extended/OC pstate range before a
    /// SetPstates20 delta write.
    SetNvapiOverclockedPstates,
    /// Read-only raw dump of the private pstates-2.0 delta table
    /// (GetPstates20Private 0xC5DDF56E) — the frequency-ceiling storage.
    QueryNvapiPstates20Private,
    /// RMW one delta in the private pstates-2.0 table
    /// (SetPstates20Private 0x4C0B519A).
    SetNvapiPstates20PrivateDelta,
    /// Read the GPU fan-curve table (ClientFanPoliciesGetControl NDA
    /// 0xE543C540, struct magic 0x200DC) — up to 4 curve slots × 3
    /// monotonic (temperature, RPM) points. Desktop-only (mobile drives
    /// fans through the EC).
    GetFanCurves,
    /// Write one fan-curve slot (ClientFanPoliciesSetControl NDA 0xC181947A,
    /// struct magic 0x200DC) via the ref tool RMW protocol — GET snapshot,
    /// patch the target slot, SET the whole table back. Desktop-only.
    SetFanCurve,
    /// Reset one fan-curve slot to factory (FanPolicySetControl NDA
    /// 0x2B2A2A45, struct magic 0x214AC): GET the policy block, OR
    /// `1 << curve_index` into the +0x08 reset bitmask, SET. This is
    /// ref tool 2's NVAPI fan reset — works where the public
    /// RestoreCoolerSettings is rejected with NOT_SUPPORTED (desktop
    /// 3060/2070).
    ResetFanCurve,
    /// NVAPI fan reset that actually undoes a pinned level on modern
    /// cards (1650 Super / A4000 live A/B 2026-09-03): rewrite the NDA
    /// ClientFanCoolers control block with the per-cooler override flag
    /// (flags bit0) CLEARED — level None. The 0x214AC reset bitmask is
    /// accepted but leaves the pin; RestoreCoolerSettings and
    /// RestoreCoolerPolicyTable are NOT_SUPPORTED there.
    ResetNvapiFanControl,
    /// Toggle fan stop / zero-RPM for a curve slot (FanArbiterSet NDA
    /// 0x44CD3014, struct magic 0x10144, enable bit0 at +0x28).
    SetFanStop,
    /// Query per-cooler info via the private FanCoolerGetInfo (NDA
    /// 0x65CE5BFC): cooler count + per-cooler index.
    QueryNvapiCoolerInfo,
    /// Query fan-policy capabilities via the private
    /// ClientFanPoliciesGetInfo (NDA 0x52B76D12): V2 raw block on modern
    /// drivers, legacy V1 (policy list + active + flag bits) on older drivers
    /// including R391-era and legacy Windows/Turing fallback.
    QueryNvapiFanPolicyInfo,
    /// Set fan speed by RPM via the private FanCoolerSetControl (NDA
    /// 0xEB44E8AA): RMW the control block, patch enable+level per cooler
    /// type. RE'd from ref tool setFanSim.
    SetFanRpm,
    /// Set fan duty by percent through the same fan-simulation surface
    /// (percent → 0..65536 level). Fallback pin for drivers where the
    /// ClientFanCoolers control-block SET is rejected (472.12 live).
    SetFanPercent,
    /// ADC sense-device directory + live rail-voltage readings
    /// (`ClockAdcDevicesGetInfo` 0x68789E2A / `GetStatus` 0x43D9B26A) —
    /// the only dynamic per-channel µV rail-voltage stream besides
    /// VoltRails; useful as an independent cross-check of the voltage
    /// axis on V/F pages. `Ok(None)` where the part exposes no ADC
    /// devices.
    QueryNvapiAdcDevices,
}

impl OperationKind {
    /// Whether this operation *writes* GPU state through NVAPI (set/reset/lock).
    ///
    /// Used to decide whether to pre-wake the dGPU via `force_gc6_exit` on
    /// mobile platforms (610+ drivers aggressively enter GC6/GCOFF at idle,
    /// causing NVAPI writes to fail with `GpuNotPowered` -220). Query/read
    /// operations are excluded so that "GPU not powered" remains a visible,
    /// truthful state for monitoring; NVML-only writes are handled separately
    /// (they don't go through the NVAPI path that GCOFF blocks).
    pub fn is_nvapi_write(self) -> bool {
        use OperationKind::*;
        matches!(
            self,
            SetPowerLimit
                | SetTemperatureLimit
                | SetNvmlAcousticTemp
                | SetClockOffset
                | SetApplicationsClocks
                | ResetLegacyApplicationFreqLock
                | SetLockedClocks
                | ResetFreqLock
                | SetFanSpeed
                | ResetFanSpeed
                | SetPstateBaseVoltage
                | ResetLegacyGpcRailOvervoltLimit
                | SetPstateClockOffset
                | SetCoolerLevels
                | SetVfpFrequencyLock
                | ResetVfpFrequencyLock
                | SetVfpLockEntries
                | SetGpcVoltLock
                | ResetPublicVftableOffset
                | ResetPublicVftableGpcLock
                | SetPublicVftablePointOffset
                | SetPublicVftableRangeOffset
                | SetDomainVfpDeltas
                | SetPowerMode
                | SetNvapiPerfLevelLock
                | SetNvapiOvervolt
                | SetVoltageBoost
                | SetNvapiVfeVarEntry
                | SetNvapiPowerLimits
                | SetNvapiSensorLimits
                | SetNvapiDynamicBoost
                | SetNvapiTgpWatt
                | ResetNvapiTgpWatt
                | SetPowerControlRow
                | SetNvapiTargetTemp
                | SetNvapiDNotifier
                | SetNvapiFramerateLimit
                | SetNvapiI2cWrite
                | SetNvapiThermalInput
                | ResetNvapiThermalInputs
                | SetNvapiThermalPolicyCurve
                | ResetNvapiThermalPolicyCurve
                | SetNvapiThermalPolicyRemoveTdp
                | SetNvapiPowerChannelValue
                | SetNvapiPowerCommand
                | SetNvapiTopRelsRatio
                | ResetTopRelsRatioToDefault
                | SetTopRelsRatioSlotRaw
                | SetSubdomainFreqRatio
                | ResetSubdomainFreqRatio
                | SetNvapiVoltRailOffset
                | SetNvapiVoltRailTarget
                | SetNvapiVoltRailSlot
                | ResetNvapiVoltRailLimit
                | SetNvapiClkDomainOffset
                | SetNvapiEccConfiguration
                | SetVbiosOverride
                | SetVbiosDirectPatch
                | ClearVbiosOverride
                | SetNvapiVfpPointPrivate
                | SetNvapiVfpRangePrivate
                | ResetNvapiVfpPrivate
                | SetNvapiCoreVoltageControl
                | SetNvapiPmgrVoltageArbiter
                | SetNvapiBackgroundOcScanner
                | OemOcScanner
                | SetNvapiThermalSim
                | DisableNvapiThermalSim
                | SetNvapiPStateNative
                | ResetNvapiPowerLimits
                | ResetNvapiSensorLimits
                | ResetCoolerLevels
                | ResetPstateGlobalFreqOffset
                | ProbeVoltageLimits
                | SetLegacyClocks
                | SetNvapiPstateLock
                | SetNvmlPstateLock
                | SetAutoboostStatus
                | ResetAutoboostStatus
                | SetAutoboostSupport
                | SetEdid
                | ClearEdid
                | SetForcePstate
                | ResetForcePstate
                | RestartDisplayDriver
                | SetBb2Active
                | SetWm2Active
                | SetWm2Mode
                | SetNvapiPerfFreqCap
                | SetNvapiOverclockedPstates
                | SetNvapiPstates20PrivateDelta
                | SetFanCurve
                | ResetFanCurve
                | ResetNvapiFanControl
                | SetFanStop
                | SetFanRpm
                | SetFanPercent
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperationWarning {
    pub message: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OperationReport<T> {
    pub target: GpuId,
    pub operation: OperationKind,
    pub output: T,
    pub warnings: Vec<OperationWarning>,
}

#[derive(Debug)]
pub struct BatchReport<T> {
    pub operation: OperationKind,
    pub outcomes: Vec<TargetOutcome<T>>,
}

#[derive(Debug)]
pub enum TargetOutcome<T> {
    Ok(OperationReport<T>),
    Err { target: GpuId, error: Error },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PowerLimits {
    pub min_watts: f64,
    pub current_watts: f64,
    pub max_watts: f64,
}

/// One temperature→RPM point of a GPU fan curve (`ClientFanPolicies` table,
/// struct magic `0x200DC`, RE'd from ref tool `DialogFanCurve`). Desktop-only:
/// mobile boards drive fans through the EC, not NVAPI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FanCurvePointReadout {
    pub temp_c: u16,
    pub rpm: u32,
}

/// One fan-curve slot as reported by the driver. The 0x200DC table holds up
/// to 4 slots; `count` (the table's first byte after the magic) is the
/// authoritative number of populated curves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FanCurveReadout {
    pub index: u8,
    pub points: Vec<FanCurvePointReadout>,
}

/// Detailed fan-curve read result: curves plus support/layout metadata.
/// `supported` is true only for a V2 curve table; `layout == "legacy_v1"`
/// means the driver exposed only the 0x10038 policy-ID/enable-flag table
/// (no curve points), and `layout == "none"` means no table at all
/// (fanless/SoC GPU or EC-managed mobile GPU with no NVAPI-visible fan policy).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FanCurvesReadout {
    pub supported: bool,
    pub layout: &'static str,
    pub reason: Option<String>,
    pub curves: Vec<FanCurveReadout>,
    pub legacy_policy_ids: Vec<u32>,
}

/// Detailed VBIOS image read (`QueryVbiosImage`): raw bytes plus structural
/// validation metadata. Lenient checksum reads (live images with active
/// romOverride fragments / dynamic registry VBIOS patches, which cannot pass
/// the additive checksum) set `checksums_ok = false` and explain it in
/// `warnings` instead of failing the read; write paths intentionally consume
/// these live bytes as-is. The strict validator remains available for
/// offline images and tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VbiosImageReadout {
    pub bytes: Vec<u8>,
    pub image_len: usize,
    pub cap: usize,
    pub requested_cap: usize,
    pub driver_capped: bool,
    pub checksums_ok: bool,
    pub warnings: Vec<String>,
}

/// Decoded VBIOS security info (`NvAPI_GPU_GetVbiosSecurityInfo` V1/V2/V3).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VbiosSecurityInfo {
    pub flags: u32,
    pub status: u8,
    pub mode: u8,
    pub day: u8,
    pub month: u8,
    pub year: u16,
    /// Wire layout that answered: 1 (0x1000C), 2 (0x21010), or 3 (0x31014).
    pub layout_version: u8,
    /// V2/V3 second handler-local date; `None` for V1.
    pub second_day: Option<u8>,
    pub second_month: Option<u8>,
    pub second_year: Option<u16>,
    /// V2/V3 RM block slot-1 string (`escDataOEMInfo`); `None` for V1.
    pub esc_data_oem_info: Option<String>,
    /// V3 trailing derived words (semantics unproven); `None` for V1/V2.
    pub subcmd11_low16: Option<u16>,
    pub aux_24_word: Option<u16>,
}

impl VbiosSecurityInfo {
    /// `YYYY-MM-DD` when the driver filled a plausible date, else None.
    pub fn date_string(&self) -> Option<String> {
        format_security_date(self.day, self.month, self.year)
    }

    /// `YYYY-MM-DD` for the V2/V3 second date when plausible, else None.
    pub fn second_date_string(&self) -> Option<String> {
        match (self.second_day, self.second_month, self.second_year) {
            (Some(day), Some(month), Some(year)) => format_security_date(day, month, year),
            _ => None,
        }
    }
}

fn format_security_date(day: u8, month: u8, year: u16) -> Option<String> {
    if (2000..=2200).contains(&year) && (1..=12).contains(&month) && (1..=31).contains(&day) {
        Some(format!("{year:04}-{month:02}-{day:02}"))
    } else {
        None
    }
}

/// Decoded V1 VBIOS OEM info (`NvAPI_GPU_GetVbiosOemInfo`, stamp 0x100C4):
/// only the three neutral 64-byte short-string slots are exposed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VbiosOemInfo {
    pub slot0: String,
    pub slot2: String,
    pub slot3: String,
}

/// NVIDIA App power-mode view (均衡/高性能): the App's Balanced/Max toggle via
/// the ClientPowerModes family (0xF21C2D56/0x180A9468/0x3CC8C552, RE'd
/// from NVIDIA App nvxdapix). `supported` mirrors the App's gate
/// (`max_mode_idx == 1`); false on e.g. Ada mobile (0xFFFF).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PowerModeStatus {
    pub supported: bool,
    /// "Balanced" | "Max" (valid when supported).
    pub active: &'static str,
    /// Raw driver fields for diagnostics: (mode_mask, max_mode_idx).
    pub mode_mask: u16,
    pub max_mode_idx: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemperatureThreshold {
    pub name: &'static str,
    pub celsius: Option<u32>,
}

/// One sensor of the legacy 3-sensor thermal view
/// (`NvAPI_GPU_GetThermalSettings`, 0xE3640A56, struct V2/0x20044 — the
/// same call AmpereOC's thermal-attenuation estimator reads per-frame:
/// filter `target == GPU` and use `current`). Reports the sensor's
/// physical range (defaultMinTemp/defaultMaxTemp) alongside the live
/// value — data the ThermChannel view doesn't carry. Distinct from
/// ThermChannel (get-status sensors: 8 channels, finer-grained) and from
/// the policy tables (get-temp-thresholds: thresholds, not readings).
#[derive(Debug, Clone, PartialEq)]
pub struct ThermalSensorReading {
    /// Sensor target: GPU core / Memory / Board.
    pub target: ::nvapi::ThermalTarget,
    /// Controller (internal / ADM1032 / ...).
    pub controller: ::nvapi::ThermalController,
    /// Live reading.
    pub current_c: i32,
    /// Sensor physical range (defaultMinTemp..defaultMaxTemp).
    pub min_c: i32,
    pub max_c: i32,
}

/// One entry of the NVAPI target-temperature (温度墙) policy table, read via the
/// private ClientThermalTarget GET-prime (0xC4554575). `policy_index` is the
/// slot in the driver's policy table; on RTX 4060 Laptop index 2 is the "GPU
/// Target Temperature" wall (matches nvidia-smi and NVML's GpsCurr channel).
/// Used by `get-temp-thresholds --nvapi` for per-GPU index discovery.
///
/// `current` is the live value; `min`/`default`/`max` are the VBIOS range from
/// the private ClientThermalPolicies GetInfo (0x2F69F8E5), None when the driver
/// didn't expose that slot's range.
#[derive(Debug, Clone, PartialEq)]
pub struct TargetTempPolicy {
    pub policy_index: usize,
    /// Live current target temp (celsius).
    pub celsius: f32,
    /// VBIOS minimum (writable floor), if known.
    pub min: Option<f32>,
    /// VBIOS rated/default, if known.
    pub default: Option<f32>,
    /// VBIOS maximum (writable ceiling), if known.
    pub max: Option<f32>,
}

/// One armed thermal policy from the documented ClientThermalPoliciesGetStatus
/// family: the temp wall (°C), the `bRemoveTdpLimit` arm, and the PFF throttle
/// curve as `(temp_c, freq_khz)` pairs (curve-x temps joined with the per-point
/// OCY frequencies). The read-back of `set-temp-limit --nvapi
/// --pff-curve/--remove-tdp-limit`.
#[derive(Debug, Clone, PartialEq)]
pub struct ThermalPolicyStatusEntry {
    /// Raw policy id (`NV_GPU_CLIENT_THERMAL_POLICIES_POLICY_ID`; 1 = GPU).
    pub policy_id: i32,
    /// Armed temp wall (celsius).
    pub celsius: f32,
    /// `bRemoveTdpLimit`: skip the TDP-derived clamp while this policy is armed.
    pub remove_tdp_limit: bool,
    /// PFF throttle curve points (temp °C, freq kHz); empty when the policy
    /// carries no curve.
    pub pff_points: Vec<(f32, u32)>,
}

/// One armed slot of the RM-lane compact thermal-policy STATUS (mVolt+
/// "Thermal limits" readout): the read face that stays alive on RTX 50
/// desktop where the documented ClientThermalPoliciesGetStatus family arms
/// nothing.
#[derive(Debug, Clone, PartialEq)]
pub struct CompactPolicyStatusEntry {
    /// Target-policy slot (RTX 50: 0=GPU / 1=Hotspot / 4=Memory).
    pub slot: usize,
    /// Armed temp wall (celsius).
    pub celsius: f32,
    /// `bRemoveTdpLimit`.
    pub remove_tdp_limit: bool,
    /// PFF throttle-curve points (temp °C, freq kHz); empty when the policy
    /// carries no curve.
    pub pff_points: Vec<(f32, u32)>,
    /// Live throttle-curve quad (°C) — the wall the driver enforces
    /// (`[c+1,c,c-1,c-3]` after a set-thermal-limit write; may carry stale
    /// writes, e.g. the f(20 C) residue after mVolt experiments).
    pub quad: [f32; 4],
}

/// One D-Notifier (D0-notify / "extern power state") level: the D level number
/// (1..5) and the power cap it imposes when active. `None` power means
/// "Unlimited" (only ever true for D1). RE'd from the ref tool `[GPUHandle::
/// pollDNotifyLimit]` ("D{n}({power}mW)" string); mW values cross-checked live
/// on RTX 4060 Laptop (D2=55W, D3=45W, D4=33W, D5=10W, D1=Unlimited).
#[derive(Debug, Clone, PartialEq)]
pub struct DNotifierLevel {
    /// D level number, 1..5 (D1..D5). Render as `format!("D{}", level)`.
    pub level: u8,
    /// Power cap in **watts** when this level is active; `None` = Unlimited (D1).
    pub watts: Option<f64>,
}

/// D-Notifier current state read via the private ClientPowerPoliciesGetInfo
/// (0x67F31384): the active D level plus the full D1..D5 power-cap table.
/// Note the D-Notifier cap and the TGP-watts wall share the same power-policy
/// table, so the effective power limit is the SMALLER of the two — that is why
/// setting D-Notifier too low silently clamps the TGP wall.
#[derive(Debug, Clone, PartialEq)]
pub struct DNotifierInfo {
    /// The currently-active D level (None when driver reports N/A).
    pub active: Option<u8>,
    /// The D1..D5 power-cap table (always 5 entries, in D1→D5 order).
    pub levels: Vec<DNotifierLevel>,
}

/// The actually-effective power wall on PPAB mobile platforms — what nvidia-smi
/// prints as `GPU Ceiling Power Limit: Current / Requested / Default`. The
/// driver arbitrates several independent caps; the two we can read privately
/// are the requested TGP ([`crate::operation::QueryNvapiTgpWattRange`]'s
/// set-side twin, `ClientTgpWattGetStatus` 0x8B3E7343) and the active D-Notifier
/// level's cap. Live-verified on RTX 4060 Laptop against nvidia-smi: with D2
/// (55W) active the ceiling Current is 55W; with D1 (Unlimited) active it is
/// the full requested 100W — i.e. `ceiling == min(requested, dnotify cap)`.
/// All values are in **watts**.
#[derive(Debug, Clone, PartialEq)]
pub struct PowerCeilingInfo {
    /// The power-policy entry index all three reads used. When
    /// `policy_index_known` is false this is nvapi-rs's unknown-index sentinel
    /// (`usize::MAX`) — callers must not present/use it as a write target.
    pub policy_index: usize,
    /// Whether `policy_index` names an actual policy-table entry.
    pub policy_index_known: bool,
    /// Provenance of `policy_index`: `"driver_active"`, `"scanned_policy_row"`,
    /// `"unindexed_pattern_scan"`, or `"unavailable"`.
    pub policy_index_source: &'static str,
    /// Raw GetInfo buffer byte offset of the decoded triplet for the
    /// small-stamp pattern-scan fallback.
    pub raw_row_offset: Option<usize>,
    /// VBIOS rated/default TGP (nvidia-smi's "Default Power Limit"), if known.
    pub default_watt: Option<f64>,
    /// The requested TGP — what the TGP slider last wrote (nvidia-smi's
    /// "Requested Power Limit"), if the driver exposed a live value.
    pub requested_watt: Option<f64>,
    /// The active D-Notifier level's power cap; `None` when D1 (Unlimited) is
    /// active, the level is N/A, or the private interface is unavailable.
    pub dnotify_watt: Option<f64>,
    /// The effective wall = `min` of the available caps above (only `None`
    /// when neither the requested TGP nor the D-Notifier cap was readable).
    pub ceiling_watt: Option<f64>,
    /// True when the driver-reported TGP row's filtered max is absent by
    /// design (sentinel 5001000/1001000/0 or no ceiling): `max_watt` is None
    /// and callers must render unbounded/unsupported rather than a fabricated
    /// ceiling. `default_watt` may still be a real value (GB10: 140 W,
    /// `min_mw` and `max_mw` both filtered to None).
    pub unbounded: bool,
}

/// One P-State entry from the native PerfPstatesGetInfo table (`0x7B30AE0D`):
/// the pstate number and its min/max core clock in **MHz** (converted from the
/// driver's kHz for ergonomic CLI output). RE'd from the ref tool's `queryPStateInfo`.
#[derive(Debug, Clone, PartialEq)]
pub struct PStateLevelEntry {
    /// P-State number, 0..31 (e.g. 0 for P0).
    pub pstate: u8,
    /// Min core clock (MHz), if the driver exposed it.
    pub min_mhz: Option<f64>,
    /// Max core clock (MHz), if the driver exposed it.
    pub max_mhz: Option<f64>,
}

/// Native P-State level table (the the ref tool `-pstate` GET listing), read via the
/// private PerfPstatesGetInfo (`0x7B30AE0D`). Distinct from the NVML P-State
/// table — this is the driver's native P*.Max/P*.Min index used by the ref tool's
/// `-pstate:<index>` SETTER (index 0 = P0.TDP/rated, then per pstate a .Max
/// then .Min slot).
#[derive(Debug, Clone, PartialEq)]
pub struct PStateLevelsInfo {
    /// Present P-States in ascending order with min/max core clock (MHz).
    pub pstates: Vec<PStateLevelEntry>,
}

/// Native NVAPI P-State lock request (the the ref tool `-pstate:<index>` SETTER).
/// Core-level mirror of [`::nvapi::hi::PStateNativeLock`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NvapiPStateNativeLock {
    /// Reset all P-State locks to default (the ref tool `-pstate:-1`).
    Reset,
    /// Pin the active P-State without locking a frequency.
    PstateOnly { pstate: u8 },
    /// Pin the active P-State AND lock its frequency (freq_khz = MHz × 1000).
    PstateAndFreq { pstate: u8, freq_khz: u32 },
}

/// One raw `{type, pstate}` entry from ClientPStateLimitStatus
/// (0x9962C97C). `locked` is true only for verified lock types
/// (0x1A/0x7B/0x7E); non-lock rows such as Turing 0x54 stay `locked:false`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NvapiPStateLockEntry {
    pub entry_type: u8,
    pub pstate: u8,
    pub locked: bool,
}

/// Detailed P-State lock status: filtered locked P-States plus raw entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NvapiPStateLockStatus {
    pub locked_pstates: Vec<u8>,
    pub entries: Vec<NvapiPStateLockEntry>,
}

/// GPU frequency perf-cap request (the ref tool `-gpuclk:<MHz>` SETTER,
/// PerfLimitsSetStatus NDA 0x32CA4983). Core-level mirror of
/// [`::nvapi::hi::PerfFreqCap`]: clamps the perf max/min frequency to a cap
/// value (NOT an offset, NOT a P-state lock). `freq_khz` = MHz × 1000.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NvapiPerfFreqCap {
    /// Clear the perf frequency cap (`-gpuclk:-1`).
    Reset,
    /// Clamp perf frequency to `[min_khz, max_khz]` (MHz × 1000).
    Cap { max_khz: u32, min_khz: u32 },
}

/// Per-cooler info aggregated from the private FanCoolers family (NDA):
/// presence mask + control type/min/max + status current speed/level/PWM.
/// Speed fields are in the DRIVER's scale (may be the 0..65536 duty grid
/// rather than physical RPM — 2070 desktop observed); surface everything
/// so the caller can see the actual grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NvapiCoolerInfoEntry {
    pub index: u32,
    /// 0=active, 1=pwm, 2=pwm-tach
    pub cooler_type: u32,
    pub min: u32,
    pub max: u32,
    pub current: u32,
    /// Fan-speed level percent from private FanCoolerGetStatus dword 20
    /// (Q16.16 × 100 / 65536, clamped). Matches public
    /// ClientFanCoolersGetStatus level / NVML fan speed on live Turing.
    /// `None` when the driver only accepted the V1 GetStatus stamp (its
    /// payload geometry is unproven — no V2 dword offsets decoded blind).
    pub current_level_percent: Option<u32>,
    /// PWM duty percent from private FanCoolerGetStatus dword 24 (Q16.16
    /// × 100 / 65536, clamped); distinct from `current_level_percent`.
    /// `None` on the V1 GetStatus stamp.
    pub current_pwm_percent: Option<u32>,
    /// Public ClientFanCoolersGetStatus current level percent for the same
    /// ordinal cooler (None when the public family is capability-gated).
    pub public_level_percent: Option<u32>,
    /// Raw NV_COOLER_POLICY currently in force (None where the public
    /// GetCoolerSettings readback is capability-gated). Answers "which mode
    /// am I in": 1=Manual (level pinned), 8=TemperatureContinuous (duty
    /// follows the ClientFanPolicies curve table), 16=SW-silent variant,
    /// 32=firmware default.
    pub control_policy: Option<u32>,
    /// Factory default policy for this cooler.
    pub default_policy: Option<u32>,
}

/// Fan-policy capabilities (private ClientFanPoliciesGetInfo 0x52B76D12).
/// `layout` distinguishes the modern V2 block (raw payload for offline
/// decoding) from the legacy V1 block (decoded policy entries:
/// which fan policies exist, which is active, two capability flag bits;
/// older drivers include R391-era and legacy Windows/Turing fallback).
#[derive(Debug, Clone)]
pub struct NvapiFanPolicyInfo {
    /// "v2" (0x2004C raw) or "v1" (0x1003C decoded)
    pub layout: &'static str,
    /// V2 only: opaque driver payload (hex in output).
    pub raw: Vec<u8>,
    /// V1 only: decoded per-policy entries.
    pub entries: Vec<NvapiFanPolicyEntry>,
    /// False when the driver answered with an all-zero V2 block / zero-count
    /// V1 block (fanless SoC GPU or EC-managed mobile GPU with no
    /// NVAPI-visible fan policy) — callers must render unsupported + reason.
    pub supported: bool,
    /// Human-readable reason when `supported` is false.
    pub reason: Option<&'static str>,
}

/// One legacy-V1 fan-policy entry.
#[derive(Debug, Clone, Copy)]
pub struct NvapiFanPolicyEntry {
    pub dword0: u32,
    pub active: bool,
    pub flags: u32,
}

/// Result of a set_fan_rpm call (private FanCoolerSetControl NDA 0xEB44E8AA).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NvapiFanRpmResult {
    pub cooler_index: u32,
    /// 0=active, 1=pwm, 2=pwm-tach
    pub cooler_type: u32,
    pub min_rpm: u32,
    pub max_rpm: u32,
    /// None = simulation disabled (returned to auto)
    pub applied_rpm: Option<u32>,
}

/// Result of a set_fan_percent call (percent → 0..65536 duty on the same
/// fan-simulation surface).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NvapiFanPercentResult {
    pub cooler_index: u32,
    /// 0=active, 1=pwm, 2=pwm-tach
    pub cooler_type: u32,
    /// None = simulation disabled (returned to auto)
    pub applied_percent: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockOffset {
    pub mhz: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PstateBaseVoltage {
    pub pstate: ::nvapi::hi::PState,
    pub voltage_domain: ::nvapi::hi::VoltageDomain,
    pub editable: bool,
    pub voltage: ::nvapi::hi::Microvolts,
    pub delta: ::nvapi::hi::MicrovoltsDelta,
    pub min_delta: ::nvapi::hi::MicrovoltsDelta,
    pub max_delta: ::nvapi::hi::MicrovoltsDelta,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoltageBoostState {
    pub voltage_boost: Option<::nvapi::hi::Percentage>,
}

/// PerfVFE table snapshot (the "BIOS override" surface, mVolt+ lane):
/// variable directory + variable control + equation directory + equation
/// control, each degrading to None where the family is absent.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VfeTablesState {
    pub var_info: Option<::nvapi::VfeVarInfo>,
    pub var_control: Option<::nvapi::VfeVarControl>,
    pub equ_info: Option<::nvapi::VfeEquInfo>,
    pub equ_control: Option<::nvapi::VfeEquControl>,
    /// Per-table error string when that table failed/absent (partial result).
    pub var_info_error: Option<String>,
    pub var_control_error: Option<String>,
    pub equ_info_error: Option<String>,
    pub equ_control_error: Option<String>,
}

/// One typed PerfVfeVar write outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VfeVarWrite {
    pub index: usize,
    pub dword: usize,
    pub old_value: u32,
    pub new_value: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AutoBoostState {
    pub enabled: bool,
    pub default_enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApiRestrictionState {
    pub api_type: nvml_wrapper::enum_wrappers::device::Api,
    pub restricted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdidData {
    pub display_id: u32,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisplayInfo {
    pub display_id: u32,
    pub connector: String,
    pub flags_bits: u32,
    pub connected: bool,
    pub physically_connected: bool,
    pub active: bool,
    pub os_visible: bool,
    pub dynamic: bool,
    pub mst_root: bool,
    pub wireless: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PstateClockRange {
    pub pstate: nvml_wrapper::enum_wrappers::device::PerformanceState,
    pub min_core_mhz: u32,
    pub max_core_mhz: u32,
    pub min_memory_mhz: u32,
    pub max_memory_mhz: u32,
    pub core_clock_supported: bool,
    pub memory_clock_supported: bool,
    pub core_clock_error: Option<String>,
    pub memory_clock_error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupportedApplicationClocks {
    pub memory_mhz: u32,
    pub graphics_mhz: Vec<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FanInfo {
    pub count: u32,
    pub min_speed: Option<u32>,
    pub max_speed: Option<u32>,
    /// Current fan duty in percent (v1 `nvmlDeviceGetFanSpeed` on legacy
    /// NVML, v2 on modern). `None` where neither symbol answers.
    pub current_speed: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppliedValue<T> {
    pub requested: T,
    pub applied: T,
}

/// Result of the global OV SET: the applied delta plus whether the driver's
/// GET-side table reports global OV entries at all. `driver_ov_entries ==
/// false` means the SET was accepted but is observed to be silently ignored
/// on such SKUs (Ada mobile).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OvervoltApplied {
    pub applied: AppliedValue<::nvapi::hi::MicrovoltsDelta>,
    pub driver_ov_entries: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoltageLimits {
    pub lower_point: usize,
    pub upper_point: usize,
}

/// Every field is `None` when the driver reports no such limit (the old code
/// substituted hardcoded test placeholders — 2047/4095/8191 percent,
/// 127/255/511 C, and a fake 3-point PFF curve — which leaked as if they were
/// real data on GPUs with empty policy tables, e.g. V100).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TdpTempLimits {
    pub min_tdp: Option<::nvapi::hi::Percentage>,
    pub default_tdp: Option<::nvapi::hi::Percentage>,
    pub max_tdp: Option<::nvapi::hi::Percentage>,
    pub min_temp: Option<::nvapi::hi::Celsius>,
    pub default_temp: Option<::nvapi::hi::Celsius>,
    pub max_temp: Option<::nvapi::hi::Celsius>,
    pub throttle_curve: Option<::nvapi::hi::PffCurve>,
    /// Whether any temperature-limit range was produced (documented
    /// ClientThermalPoliciesGetInfo entries, or the private target-temp
    /// fallback on GB10/RTX 50 where the documented INFO table is empty).
    pub temp_limit_supported: bool,
    /// Provenance of the temperature range: `client-thermal-policies-getinfo`
    /// (documented table), `private-target-temp-policy` (fallback), or None.
    pub temp_limit_source: Option<&'static str>,
    /// Explicit reason when `temp_limit_supported` is false (never four
    /// silent nulls).
    pub temp_limit_reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoltageFrequencyCheck {
    pub precise: bool,
    pub matched_point: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThrottleReason {
    pub name: String,
    pub active: bool,
}

/// Full throttle-reason snapshot: decoded named reasons plus the raw NVML
/// event-reason mask and provenance (modern 11-bit API or legacy 9-bit
/// fallback). `unknown_active_bits` contains any active bits outside the mask
/// decoded by the selected API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThrottleStatus {
    pub reasons: Vec<ThrottleReason>,
    pub active_mask: u64,
    pub source: &'static str,
    pub unknown_active_bits: u64,
    pub fallback_reason: Option<String>,
}

/// One NVML performance-policy violation entry.
///
/// `violation_time_ns` is the cumulative time the GPU has spent in this
/// policy's violation state, measured by the driver hardware. `name` is the
/// short human label (e.g. `"Pwr"`, `"Idle"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViolationEntry {
    pub name: String,
    pub violation_time_ns: u64,
    /// Root NVML error when this policy's violation counter query failed.
    pub error: Option<String>,
}

/// Aggregated NVML violation status across all performance policies.
///
/// `reference_time_us` is the driver's reference timestamp (a Unix epoch
/// microsecond stamp) marking when the cumulative violation counters started;
/// callers format it as the "Since" wall-clock time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViolationStatusReport {
    pub entries: Vec<ViolationEntry>,
    pub reference_time_us: u64,
}

// ── vBIOS 注册表 override（vix loader 车道）───────────────────────────────

/// 一块显示适配器的 `vbios` override 状态（读取面）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VbiosOverrideAdapterStatus {
    /// 设备实例路径（SetupDi）。
    pub instance_id: String,
    pub description: String,
    pub is_nvidia: bool,
    pub bus: u16,
    pub device: u16,
    pub func: u16,
    /// 值存在时的字节数。
    pub override_len: Option<usize>,
    /// 值前 32B 的 hex（人工比对镜像用）。
    pub override_prefix_hex: Option<String>,
    /// 读取失败原因（权限等）；None = 读取成功。
    pub read_error: Option<String>,
    /// 驱动运行层 SessionbiosSource（VBIOS 来源标记；实查 2070/flash=07、
    /// 5060 Ti/override 生效=00）。
    pub session_vbios_source: Option<u32>,
    /// Sessionbios 长度（当前实际加载镜像的回显）。
    pub session_vbios_len: Option<usize>,
    /// 根部 romOverride00 是否存在（mVolt 分块 override 车道是否在写）。
    pub mvolt_romoverride_present: Option<bool>,
    /// 解码后的 romOverride 片段（驱动 init 消费的 direct patch 链）。
    pub romoverride_fragments: Vec<VbiosRomOverrideFragment>,
}

/// 一个 romOverride 片段的解码视图（见 nvlddmkm sub_140185660）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VbiosRomOverrideFragment {
    pub name: String,
    /// 版本指纹 A（BE u32，0=通配）。
    pub version_gate_a: u32,
    /// 版本指纹 B（0=通配）。
    pub version_gate_b: u8,
    pub offset: u32,
    pub len: u8,
    pub data_hex: String,
}

/// `set-vbios-override` 的本地功率 patch 回执条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VbiosOverridePowerPatch {
    pub index: usize,
    pub offset: usize,
    pub tag: u8,
    pub old_peak_mw: Option<u32>,
    pub new_peak_mw: Option<u32>,
}

/// 通用表面 patch 回执行（温度墙/出厂时钟等非功率面）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VbiosSurfacePatch {
    /// 来源（thermal-wall / factory-clock / factory-offset）。
    pub source: String,
    /// 值域的镜像内偏移。
    pub offset: usize,
    pub old_raw: i64,
    pub new_raw: i64,
}

/// `set-vbios-override` 回执。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VbiosOverrideApply {
    pub instance_id: String,
    pub description: String,
    pub image_len: usize,
    /// 本地 patch 的功率条目（--image 外部镜像直写时为空）。
    pub patched_entries: Vec<VbiosOverridePowerPatch>,
    /// 温度墙 patch 回执（--image 直写时为空）。
    pub thermal_patches: Vec<VbiosSurfacePatch>,
    /// 出厂时钟 patch 回执（--image 直写时为空）。
    pub factory_clock_patches: Vec<VbiosSurfacePatch>,
    /// 写入前的旧 override 长度（None = 原本没有）。
    pub previous_len: Option<usize>,
    /// 写入 `vbios` 前清掉的 romOverride 片段数（仿 vix：整镜像车道与
    /// 片段车道不能叠加以免片段 patch 污染新镜像基线）。
    pub cleared_romoverride: usize,
    /// `--dry-run` 时回传构建好的完整镜像（不写注册表）；正常写入为 None。
    pub image: Option<Vec<u8>>,
    pub restart_hint: String,
}

/// `set-vbios-direct-patch` 回执（mVolt direct patch 车道）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VbiosDirectPatchApply {
    pub instance_id: String,
    pub description: String,
    /// 最终写入的链长（保留+新）。
    pub fragments_written: usize,
    /// --append 合并时原样保留的既有片段数。
    pub kept_existing: usize,
    /// 同 offset 被新片段覆盖的既有片段数。
    pub replaced_existing: usize,
    /// 每片段：镜像内偏移 + 数据 hex + 旧 peak（自动 power patch 时）。
    pub patches: Vec<VbiosDirectPatchEntry>,
    /// True when this was a --dry-run plan (registry untouched).
    pub dry_run: bool,
    pub restart_hint: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VbiosDirectPatchEntry {
    /// 镜像内偏移（u32 LE @片段+5）。
    pub offset: u32,
    /// 数据 hex。
    pub data_hex: String,
    /// 写入前的旧值（board-power= mW、OCP= mA、thermal= 1/32℃ i16、
    /// factory= kHz i32、raw= 原始 u32——统一 i64 容纳各面符号域）。
    pub old_peak_mw: Option<i64>,
    /// 片段来源：board-power-cap / nvvdd-ocp / thermal-wall /
    /// factory-clock / factory-offset / raw。
    pub source: String,
}

/// `reset-vbios-override`（clear）回执。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VbiosOverrideClear {
    pub instance_id: String,
    pub description: String,
    /// 是否真的删除了值（false = 本来就不存在，幂等）。
    pub cleared: bool,
    pub restart_hint: String,
}

#[cfg(test)]
mod operation_kind_write_tests {
    use super::OperationKind;
    use super::OperationKind::*;

    const ALL: &[OperationKind] = &[
        QueryGpuInfo,
        QueryGpuSettings,
        QueryGpuStatus,
        QueryNvapiArchInfo,
        QueryNvapiCounterMeasureBlocked,
        QueryNvapiFreqsEnumBlocked,
        QueryPowerLimits,
        SetPowerLimit,
        QueryTemperatureThresholds,
        SetTemperatureLimit,
        SetNvmlAcousticTemp,
        QueryPstates,
        QuerySupportedApplicationsClocks,
        QueryClockOffset,
        QueryPstateBaseVoltage,
        SetClockOffset,
        SetApplicationsClocks,
        ResetLegacyApplicationFreqLock,
        SetLockedClocks,
        ResetFreqLock,
        QueryFanInfo,
        SetFanSpeed,
        ResetFanSpeed,
        SetPstateBaseVoltage,
        ResetLegacyGpcRailOvervoltLimit,
        SetPstateClockOffset,
        SetCoolerLevels,
        QueryVfpPointVoltage,
        SetVfpFrequencyLock,
        ResetVfpFrequencyLock,
        SetVfpLockEntries,
        SetGpcVoltLock,
        ResetPublicVftableOffset,
        ResetPublicVftableGpcLock,
        SetPublicVftablePointOffset,
        SetPublicVftableRangeOffset,
        SetDomainVfpDeltas,
        QueryDomainVfpPoints,
        QueryDomainVfpIndices,
        QueryLegacyCoreOvervoltRanges,
        QueryLegacyP0CoreMaxVoltageDelta,
        QueryNvapiThermalSettings,
        GetPowerMode,
        SetPowerMode,
        SetNvapiPerfLevelLock,
        SetNvapiOvervolt,
        QueryVoltageBoost,
        SetVoltageBoost,
        QueryNvapiVfeTables,
        SetNvapiVfeVarEntry,
        SetNvapiPowerLimits,
        SetNvapiSensorLimits,
        SetNvapiDynamicBoost,
        SetNvapiTgpWatt,
        ResetNvapiTgpWatt,
        QueryNvapiTgpWattRange,
        QueryPowerControl,
        SetPowerControlRow,
        QueryNvapiTargetTempPolicies,
        QueryNvapiTargetTempPolicyIndex,
        SetNvapiTargetTemp,
        QueryNvapiDNotifier,
        SetNvapiDNotifier,
        QueryNvapiPowerCeiling,
        QueryNvapiVoltRails,
        QueryNvapiFramerateLimit,
        SetNvapiFramerateLimit,
        QueryNvapiI2cRead,
        SetNvapiI2cWrite,
        QueryNvapiVoltDevices,
        QueryNvapiBarInfo,
        QueryNvapiComputeCaps,
        QueryNvapiPowerChannels,
        QueryNvapiPowerCommand,
        QueryNvapiBoostLocks,
        QueryNvapiThermalChannels,
        QueryNvapiThermalInputs,
        SetNvapiThermalInput,
        ResetNvapiThermalInputs,
        SetNvapiThermalPolicyCurve,
        ResetNvapiThermalPolicyCurve,
        QueryNvapiThermalPoliciesStatus,
        SetNvapiThermalPolicyRemoveTdp,
        QueryNvapiTargetRemoveTdpFlags,
        QueryNvapiCompactThermalPolicies,
        QueryNvapiRegisterThermals,
        SetNvapiPowerChannelValue,
        SetNvapiPowerCommand,
        QueryNvapiTopRelsRatio,
        SetNvapiTopRelsRatio,
        ResetTopRelsRatioToDefault,
        SetTopRelsRatioSlotRaw,
        SetSubdomainFreqRatio,
        ResetSubdomainFreqRatio,
        QuerySubdomainFreqRatioSlot,
        QueryTopRelsRelations,
        SetNvapiVoltRailOffset,
        SetNvapiVoltRailTarget,
        SetNvapiVoltRailSlot,
        ResetNvapiVoltRailLimit,
        QueryNvapiClkDomains,
        QueryNvapiClkDomainFieldSlots,
        QueryNvapiClkDomainFreq,
        SetNvapiClkDomainOffset,
        SetNvapiEccConfiguration,
        QueryNvapiClkVfPoints,
        QueryNvapiClkVfControl,
        QueryVbiosImage,
        QueryVbiosSecurityInfo,
        QueryVbiosOemInfo,
        QueryVbiosMxmVersion,
        QueryVbiosStatusString,
        QueryVbiosVersion,
        QueryVbiosOverrideStatus,
        SetVbiosOverride,
        SetVbiosDirectPatch,
        ClearVbiosOverride,
        SetNvapiVfpPointPrivate,
        SetNvapiVfpRangePrivate,
        ResetNvapiVfpPrivate,
        QueryNvapiCoreVoltageControl,
        SetNvapiCoreVoltageControl,
        QueryNvapiPmgrVoltageArbiter,
        SetNvapiPmgrVoltageArbiter,
        QueryNvapiRatedTdp,
        SetNvapiBackgroundOcScanner,
        QueryNvapiOcScannerIncomplete,
        QueryNvapiThermalSim,
        SetNvapiThermalSim,
        DisableNvapiThermalSim,
        QueryNvapiClkDomainFreqDetail,
        QueryNvapiClkDomainFreqsBatch,
        QueryNvapiClkDomainFreqDirect,
        QueryNvapiClkDomainFreqsEnum,
        QueryNvapiPStateLevels,
        QueryNvapiPStateLockStatus,
        SetNvapiPStateNative,
        ResetNvapiPowerLimits,
        ResetNvapiSensorLimits,
        ResetCoolerLevels,
        ResetPstateGlobalFreqOffset,
        QueryTdpTempLimits,
        ProbeVoltageLimits,
        CheckVoltageFrequency,
        SetLegacyClocks,
        SetNvapiPstateLock,
        SetNvmlPstateLock,
        SetAutoboostStatus,
        ResetAutoboostStatus,
        QueryAutoBoost,
        SetAutoboostSupport,
        QueryApiRestriction,
        QueryDisplays,
        QueryEdid,
        SetEdid,
        ClearEdid,
        QueryThrottleReasons,
        QueryViolationStatus,
        OemOcScanner,
        QueryOemOcScannerStatus,
        SetForcePstate,
        ResetForcePstate,
        RestartDisplayDriver,
        SetBb2Active,
        SetWm2Active,
        SetWm2Mode,
        SetNvapiPerfFreqCap,
        SetNvapiOverclockedPstates,
        QueryNvapiPstates20Private,
        SetNvapiPstates20PrivateDelta,
        GetFanCurves,
        SetFanCurve,
        ResetFanCurve,
        ResetNvapiFanControl,
        SetFanStop,
        QueryNvapiCoolerInfo,
        QueryNvapiFanPolicyInfo,
        SetFanRpm,
        SetFanPercent,
        QueryNvapiAdcDevices,
    ];

    const WRITES: &[OperationKind] = &[
        SetPowerLimit,
        SetTemperatureLimit,
        SetNvmlAcousticTemp,
        SetClockOffset,
        SetApplicationsClocks,
        ResetLegacyApplicationFreqLock,
        SetLockedClocks,
        ResetFreqLock,
        SetFanSpeed,
        ResetFanSpeed,
        SetPstateBaseVoltage,
        ResetLegacyGpcRailOvervoltLimit,
        SetPstateClockOffset,
        SetCoolerLevels,
        SetVfpFrequencyLock,
        ResetVfpFrequencyLock,
        SetVfpLockEntries,
        SetGpcVoltLock,
        ResetPublicVftableOffset,
        ResetPublicVftableGpcLock,
        SetPublicVftablePointOffset,
        SetPublicVftableRangeOffset,
        SetDomainVfpDeltas,
        SetPowerMode,
        SetNvapiPerfLevelLock,
        SetNvapiOvervolt,
        SetVoltageBoost,
        SetNvapiVfeVarEntry,
        SetNvapiPowerLimits,
        SetNvapiSensorLimits,
        SetNvapiDynamicBoost,
        SetNvapiTgpWatt,
        ResetNvapiTgpWatt,
        SetPowerControlRow,
        SetNvapiTargetTemp,
        SetNvapiDNotifier,
        SetNvapiFramerateLimit,
        SetNvapiI2cWrite,
        SetNvapiThermalInput,
        ResetNvapiThermalInputs,
        SetNvapiThermalPolicyCurve,
        ResetNvapiThermalPolicyCurve,
        SetNvapiThermalPolicyRemoveTdp,
        SetNvapiPowerChannelValue,
        SetNvapiPowerCommand,
        SetNvapiTopRelsRatio,
        ResetTopRelsRatioToDefault,
        SetTopRelsRatioSlotRaw,
        SetSubdomainFreqRatio,
        ResetSubdomainFreqRatio,
        SetNvapiVoltRailOffset,
        SetNvapiVoltRailTarget,
        SetNvapiVoltRailSlot,
        ResetNvapiVoltRailLimit,
        SetNvapiClkDomainOffset,
        SetNvapiEccConfiguration,
        SetVbiosOverride,
        SetVbiosDirectPatch,
        ClearVbiosOverride,
        SetNvapiVfpPointPrivate,
        SetNvapiVfpRangePrivate,
        ResetNvapiVfpPrivate,
        SetNvapiCoreVoltageControl,
        SetNvapiPmgrVoltageArbiter,
        SetNvapiBackgroundOcScanner,
        OemOcScanner,
        SetNvapiThermalSim,
        DisableNvapiThermalSim,
        SetNvapiPStateNative,
        ResetNvapiPowerLimits,
        ResetNvapiSensorLimits,
        ResetCoolerLevels,
        ResetPstateGlobalFreqOffset,
        ProbeVoltageLimits,
        SetLegacyClocks,
        SetNvapiPstateLock,
        SetNvmlPstateLock,
        SetAutoboostStatus,
        ResetAutoboostStatus,
        SetAutoboostSupport,
        SetEdid,
        ClearEdid,
        SetForcePstate,
        ResetForcePstate,
        RestartDisplayDriver,
        SetBb2Active,
        SetWm2Active,
        SetWm2Mode,
        SetNvapiPerfFreqCap,
        SetNvapiOverclockedPstates,
        SetNvapiPstates20PrivateDelta,
        SetFanCurve,
        ResetFanCurve,
        ResetNvapiFanControl,
        SetFanStop,
        SetFanRpm,
        SetFanPercent,
    ];

    /// Exhaustive match: adding an OperationKind variant without updating the
    /// write classification/test fails to compile.
    fn variant_name(k: OperationKind) -> &'static str {
        match k {
            QueryGpuInfo => "QueryGpuInfo",
            QueryGpuSettings => "QueryGpuSettings",
            QueryGpuStatus => "QueryGpuStatus",
            QueryNvapiArchInfo => "QueryNvapiArchInfo",
            QueryNvapiCounterMeasureBlocked => "QueryNvapiCounterMeasureBlocked",
            QueryNvapiFreqsEnumBlocked => "QueryNvapiFreqsEnumBlocked",
            QueryPowerLimits => "QueryPowerLimits",
            SetPowerLimit => "SetPowerLimit",
            QueryTemperatureThresholds => "QueryTemperatureThresholds",
            SetTemperatureLimit => "SetTemperatureLimit",
            SetNvmlAcousticTemp => "SetNvmlAcousticTemp",
            QueryPstates => "QueryPstates",
            QuerySupportedApplicationsClocks => "QuerySupportedApplicationsClocks",
            QueryClockOffset => "QueryClockOffset",
            QueryPstateBaseVoltage => "QueryPstateBaseVoltage",
            SetClockOffset => "SetClockOffset",
            SetApplicationsClocks => "SetApplicationsClocks",
            ResetLegacyApplicationFreqLock => "ResetLegacyApplicationFreqLock",
            SetLockedClocks => "SetLockedClocks",
            ResetFreqLock => "ResetFreqLock",
            QueryFanInfo => "QueryFanInfo",
            SetFanSpeed => "SetFanSpeed",
            ResetFanSpeed => "ResetFanSpeed",
            SetPstateBaseVoltage => "SetPstateBaseVoltage",
            ResetLegacyGpcRailOvervoltLimit => "ResetLegacyGpcRailOvervoltLimit",
            SetPstateClockOffset => "SetPstateClockOffset",
            SetCoolerLevels => "SetCoolerLevels",
            QueryVfpPointVoltage => "QueryVfpPointVoltage",
            SetVfpFrequencyLock => "SetVfpFrequencyLock",
            ResetVfpFrequencyLock => "ResetVfpFrequencyLock",
            SetVfpLockEntries => "SetVfpLockEntries",
            SetGpcVoltLock => "SetGpcVoltLock",
            ResetPublicVftableOffset => "ResetPublicVftableOffset",
            ResetPublicVftableGpcLock => "ResetPublicVftableGpcLock",
            SetPublicVftablePointOffset => "SetPublicVftablePointOffset",
            SetPublicVftableRangeOffset => "SetPublicVftableRangeOffset",
            SetDomainVfpDeltas => "SetDomainVfpDeltas",
            QueryDomainVfpPoints => "QueryDomainVfpPoints",
            QueryDomainVfpIndices => "QueryDomainVfpIndices",
            QueryLegacyCoreOvervoltRanges => "QueryLegacyCoreOvervoltRanges",
            QueryLegacyP0CoreMaxVoltageDelta => "QueryLegacyP0CoreMaxVoltageDelta",
            QueryNvapiThermalSettings => "QueryNvapiThermalSettings",
            GetPowerMode => "GetPowerMode",
            SetPowerMode => "SetPowerMode",
            SetNvapiPerfLevelLock => "SetNvapiPerfLevelLock",
            SetNvapiOvervolt => "SetNvapiOvervolt",
            QueryVoltageBoost => "QueryVoltageBoost",
            SetVoltageBoost => "SetVoltageBoost",
            QueryNvapiVfeTables => "QueryNvapiVfeTables",
            SetNvapiVfeVarEntry => "SetNvapiVfeVarEntry",
            SetNvapiPowerLimits => "SetNvapiPowerLimits",
            SetNvapiSensorLimits => "SetNvapiSensorLimits",
            SetNvapiDynamicBoost => "SetNvapiDynamicBoost",
            SetNvapiTgpWatt => "SetNvapiTgpWatt",
            ResetNvapiTgpWatt => "ResetNvapiTgpWatt",
            QueryNvapiTgpWattRange => "QueryNvapiTgpWattRange",
            QueryPowerControl => "QueryPowerControl",
            SetPowerControlRow => "SetPowerControlRow",
            QueryNvapiTargetTempPolicies => "QueryNvapiTargetTempPolicies",
            QueryNvapiTargetTempPolicyIndex => "QueryNvapiTargetTempPolicyIndex",
            SetNvapiTargetTemp => "SetNvapiTargetTemp",
            QueryNvapiDNotifier => "QueryNvapiDNotifier",
            SetNvapiDNotifier => "SetNvapiDNotifier",
            QueryNvapiPowerCeiling => "QueryNvapiPowerCeiling",
            QueryNvapiVoltRails => "QueryNvapiVoltRails",
            QueryNvapiFramerateLimit => "QueryNvapiFramerateLimit",
            SetNvapiFramerateLimit => "SetNvapiFramerateLimit",
            QueryNvapiI2cRead => "QueryNvapiI2cRead",
            SetNvapiI2cWrite => "SetNvapiI2cWrite",
            QueryNvapiVoltDevices => "QueryNvapiVoltDevices",
            QueryNvapiBarInfo => "QueryNvapiBarInfo",
            QueryNvapiComputeCaps => "QueryNvapiComputeCaps",
            QueryNvapiPowerChannels => "QueryNvapiPowerChannels",
            QueryNvapiPowerCommand => "QueryNvapiPowerCommand",
            QueryNvapiBoostLocks => "QueryNvapiBoostLocks",
            QueryNvapiThermalChannels => "QueryNvapiThermalChannels",
            QueryNvapiThermalInputs => "QueryNvapiThermalInputs",
            SetNvapiThermalInput => "SetNvapiThermalInput",
            ResetNvapiThermalInputs => "ResetNvapiThermalInputs",
            SetNvapiThermalPolicyCurve => "SetNvapiThermalPolicyCurve",
            ResetNvapiThermalPolicyCurve => "ResetNvapiThermalPolicyCurve",
            QueryNvapiThermalPoliciesStatus => "QueryNvapiThermalPoliciesStatus",
            SetNvapiThermalPolicyRemoveTdp => "SetNvapiThermalPolicyRemoveTdp",
            QueryNvapiTargetRemoveTdpFlags => "QueryNvapiTargetRemoveTdpFlags",
            QueryNvapiCompactThermalPolicies => "QueryNvapiCompactThermalPolicies",
            QueryNvapiRegisterThermals => "QueryNvapiRegisterThermals",
            SetNvapiPowerChannelValue => "SetNvapiPowerChannelValue",
            SetNvapiPowerCommand => "SetNvapiPowerCommand",
            QueryNvapiTopRelsRatio => "QueryNvapiTopRelsRatio",
            SetNvapiTopRelsRatio => "SetNvapiTopRelsRatio",
            ResetTopRelsRatioToDefault => "ResetTopRelsRatioToDefault",
            SetTopRelsRatioSlotRaw => "SetTopRelsRatioSlotRaw",
            SetSubdomainFreqRatio => "SetSubdomainFreqRatio",
            ResetSubdomainFreqRatio => "ResetSubdomainFreqRatio",
            QuerySubdomainFreqRatioSlot => "QuerySubdomainFreqRatioSlot",
            QueryTopRelsRelations => "QueryTopRelsRelations",
            SetNvapiVoltRailOffset => "SetNvapiVoltRailOffset",
            SetNvapiVoltRailTarget => "SetNvapiVoltRailTarget",
            SetNvapiVoltRailSlot => "SetNvapiVoltRailSlot",
            ResetNvapiVoltRailLimit => "ResetNvapiVoltRailLimit",
            QueryNvapiClkDomains => "QueryNvapiClkDomains",
            QueryNvapiClkDomainFieldSlots => "QueryNvapiClkDomainFieldSlots",
            QueryNvapiClkDomainFreq => "QueryNvapiClkDomainFreq",
            SetNvapiClkDomainOffset => "SetNvapiClkDomainOffset",
            SetNvapiEccConfiguration => "SetNvapiEccConfiguration",
            QueryNvapiClkVfPoints => "QueryNvapiClkVfPoints",
            QueryNvapiClkVfControl => "QueryNvapiClkVfControl",
            QueryVbiosImage => "QueryVbiosImage",
            QueryVbiosSecurityInfo => "QueryVbiosSecurityInfo",
            QueryVbiosOemInfo => "QueryVbiosOemInfo",
            QueryVbiosMxmVersion => "QueryVbiosMxmVersion",
            QueryVbiosStatusString => "QueryVbiosStatusString",
            QueryVbiosVersion => "QueryVbiosVersion",
            QueryVbiosOverrideStatus => "QueryVbiosOverrideStatus",
            SetVbiosOverride => "SetVbiosOverride",
            SetVbiosDirectPatch => "SetVbiosDirectPatch",
            ClearVbiosOverride => "ClearVbiosOverride",
            SetNvapiVfpPointPrivate => "SetNvapiVfpPointPrivate",
            SetNvapiVfpRangePrivate => "SetNvapiVfpRangePrivate",
            ResetNvapiVfpPrivate => "ResetNvapiVfpPrivate",
            QueryNvapiCoreVoltageControl => "QueryNvapiCoreVoltageControl",
            SetNvapiCoreVoltageControl => "SetNvapiCoreVoltageControl",
            QueryNvapiPmgrVoltageArbiter => "QueryNvapiPmgrVoltageArbiter",
            SetNvapiPmgrVoltageArbiter => "SetNvapiPmgrVoltageArbiter",
            QueryNvapiRatedTdp => "QueryNvapiRatedTdp",
            SetNvapiBackgroundOcScanner => "SetNvapiBackgroundOcScanner",
            QueryNvapiOcScannerIncomplete => "QueryNvapiOcScannerIncomplete",
            QueryNvapiThermalSim => "QueryNvapiThermalSim",
            SetNvapiThermalSim => "SetNvapiThermalSim",
            DisableNvapiThermalSim => "DisableNvapiThermalSim",
            QueryNvapiClkDomainFreqDetail => "QueryNvapiClkDomainFreqDetail",
            QueryNvapiClkDomainFreqsBatch => "QueryNvapiClkDomainFreqsBatch",
            QueryNvapiClkDomainFreqDirect => "QueryNvapiClkDomainFreqDirect",
            QueryNvapiClkDomainFreqsEnum => "QueryNvapiClkDomainFreqsEnum",
            QueryNvapiPStateLevels => "QueryNvapiPStateLevels",
            QueryNvapiPStateLockStatus => "QueryNvapiPStateLockStatus",
            SetNvapiPStateNative => "SetNvapiPStateNative",
            ResetNvapiPowerLimits => "ResetNvapiPowerLimits",
            ResetNvapiSensorLimits => "ResetNvapiSensorLimits",
            ResetCoolerLevels => "ResetCoolerLevels",
            ResetPstateGlobalFreqOffset => "ResetPstateGlobalFreqOffset",
            QueryTdpTempLimits => "QueryTdpTempLimits",
            ProbeVoltageLimits => "ProbeVoltageLimits",
            CheckVoltageFrequency => "CheckVoltageFrequency",
            SetLegacyClocks => "SetLegacyClocks",
            SetNvapiPstateLock => "SetNvapiPstateLock",
            SetNvmlPstateLock => "SetNvmlPstateLock",
            SetAutoboostStatus => "SetAutoboostStatus",
            ResetAutoboostStatus => "ResetAutoboostStatus",
            QueryAutoBoost => "QueryAutoBoost",
            SetAutoboostSupport => "SetAutoboostSupport",
            QueryApiRestriction => "QueryApiRestriction",
            QueryDisplays => "QueryDisplays",
            QueryEdid => "QueryEdid",
            SetEdid => "SetEdid",
            ClearEdid => "ClearEdid",
            QueryThrottleReasons => "QueryThrottleReasons",
            QueryViolationStatus => "QueryViolationStatus",
            OemOcScanner => "OemOcScanner",
            QueryOemOcScannerStatus => "QueryOemOcScannerStatus",
            SetForcePstate => "SetForcePstate",
            ResetForcePstate => "ResetForcePstate",
            RestartDisplayDriver => "RestartDisplayDriver",
            SetBb2Active => "SetBb2Active",
            SetWm2Active => "SetWm2Active",
            SetWm2Mode => "SetWm2Mode",
            SetNvapiPerfFreqCap => "SetNvapiPerfFreqCap",
            SetNvapiOverclockedPstates => "SetNvapiOverclockedPstates",
            QueryNvapiPstates20Private => "QueryNvapiPstates20Private",
            SetNvapiPstates20PrivateDelta => "SetNvapiPstates20PrivateDelta",
            GetFanCurves => "GetFanCurves",
            SetFanCurve => "SetFanCurve",
            ResetFanCurve => "ResetFanCurve",
            ResetNvapiFanControl => "ResetNvapiFanControl",
            SetFanStop => "SetFanStop",
            QueryNvapiCoolerInfo => "QueryNvapiCoolerInfo",
            QueryNvapiFanPolicyInfo => "QueryNvapiFanPolicyInfo",
            SetFanRpm => "SetFanRpm",
            SetFanPercent => "SetFanPercent",
            QueryNvapiAdcDevices => "QueryNvapiAdcDevices",
        }
    }

    #[test]
    fn is_nvapi_write_is_exhaustive_and_complete() {
        assert_eq!(ALL.len(), 180, "update ALL when OperationKind grows");
        assert_eq!(WRITES.len(), 97);
        for &k in ALL {
            assert_eq!(
                k.is_nvapi_write(),
                WRITES.contains(&k),
                "unexpected is_nvapi_write for {}",
                variant_name(k)
            );
        }
        // Spot-check the user-requested G41 additions and the OemOcScanner fix.
        for k in [
            SetPowerMode,
            SetNvapiPerfLevelLock,
            SetNvapiThermalInput,
            ResetNvapiThermalInputs,
            SetNvapiThermalPolicyCurve,
            ResetNvapiThermalPolicyCurve,
            SetNvapiThermalPolicyRemoveTdp,
            ResetTopRelsRatioToDefault,
            SetVbiosOverride,
            SetVbiosDirectPatch,
            ClearVbiosOverride,
            SetNvapiVfpPointPrivate,
            SetNvapiVfpRangePrivate,
            ResetNvapiVfpPrivate,
            SetNvapiCoreVoltageControl,
            SetNvapiPmgrVoltageArbiter,
            SetNvapiBackgroundOcScanner,
            SetNvapiThermalSim,
            DisableNvapiThermalSim,
            ProbeVoltageLimits,
            SetNvmlPstateLock,
        ] {
            assert!(
                k.is_nvapi_write(),
                "{} must be classified as a write",
                variant_name(k)
            );
        }
        // G41: OemOcScanner control actions pre-wake; its read-only Status
        // action is split into QueryOemOcScannerStatus and must not wake.
        assert!(OemOcScanner.is_nvapi_write());
        assert!(!QueryOemOcScannerStatus.is_nvapi_write());
    }
}
