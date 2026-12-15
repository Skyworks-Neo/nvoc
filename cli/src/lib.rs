use clap::{
    Arg, ArgAction, ColorChoice, Command as ClapCommand,
    builder::{PossibleValue, PossibleValuesParser},
};
use nvoc_core::profile::{
    ApplyOptions, ApplyPlan, DomainKind, DomainOutcome, ImportPolicy, PlanOptions, ProfileDoc,
    ProfileStore, build_plan, capture_backup_now, capture_baseline, capture_domains,
    execute_profile, export_package, import_package, new_profile_doc, read_package_file,
    restore_backup, write_package,
};
use nvoc_core::{
    BackendSet, ClearEdid, ClearVbiosOverride, ClkVfDomainHint, ClockDomain, ConvertEnum,
    CoolerPolicy, CoolerTarget, DisableNvapiThermalSim, FanCurvePointReadout, GetFanCurves,
    GetPowerMode, GpuSelector, GpuTarget, Kilohertz, KilohertzDelta, MicrovoltsDelta,
    NvapiI2cTransaction, NvapiPerfFreqCap, NvapiThermalChannelSnapshot, NvapiThermalInputState,
    OemOcScanner, OemOcScannerAction, PState, Percentage, PmgrArbiterProbe, QueryApiRestriction,
    QueryAutoBoost, QueryClockOffset, QueryDisplays, QueryDomainVfpPoints, QueryEdid, QueryFanInfo,
    QueryGpuInfo, QueryGpuSettings, QueryGpuStatus, QueryLegacyCoreOvervoltRanges,
    QueryNvapiBarInfo, QueryNvapiBoostLocks, QueryNvapiClkDomainFreqDetail,
    QueryNvapiClkDomainFreqDirect, QueryNvapiClkDomainFreqsBatch, QueryNvapiClkDomainFreqsEnum,
    QueryNvapiClkDomains, QueryNvapiClkVfControl, QueryNvapiClkVfPoints,
    QueryNvapiCompactThermalPolicies, QueryNvapiComputeCaps, QueryNvapiCoolerInfo,
    QueryNvapiCoreVoltageControl, QueryNvapiDNotifier, QueryNvapiFanPolicyInfo,
    QueryNvapiFramerateLimit, QueryNvapiI2cRead, QueryNvapiOcScannerIncomplete,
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
    QueryVbiosVersion, QueryViolationStatus, QueryVoltageBoost, ResetAutoboostStatus,
    ResetCoolerLevels, ResetFanCurve, ResetFanSpeed, ResetForcePstate, ResetFreqLock,
    ResetLegacyApplicationFreqLock, ResetLegacyGpcRailOvervoltLimit, ResetNvapiFanControl,
    ResetNvapiPowerLimits, ResetNvapiSensorLimits, ResetNvapiTgpWatt, ResetNvapiThermalInputs,
    ResetNvapiThermalPolicyCurve, ResetNvapiVfpPrivate, ResetNvapiVoltRailLimit,
    ResetPstateGlobalFreqOffset, ResetPublicVftableGpcLock, ResetPublicVftableOffset,
    ResetSubdomainFreqRatio, ResetVfpFrequencyLock, RestartDisplayDriver, SetApplicationsClocks,
    SetAutoboostStatus, SetAutoboostSupport, SetBb2Active, SetClockOffset, SetCoolerLevels,
    SetEdid, SetFanCurve, SetFanRpm, SetFanSpeed, SetFanStop, SetForcePstate, SetGpcVoltLock,
    SetLegacyClocks, SetLockedClocks, SetNvapiBackgroundOcScanner, SetNvapiClkDomainOffset,
    SetNvapiCoreVoltageControl, SetNvapiDNotifier, SetNvapiDynamicBoost, SetNvapiEccConfiguration,
    SetNvapiFramerateLimit, SetNvapiI2cWrite, SetNvapiOverclockedPstates, SetNvapiOvervolt,
    SetNvapiPStateNative, SetNvapiPerfFreqCap, SetNvapiPerfLevelLock, SetNvapiPmgrVoltageArbiter,
    SetNvapiPowerChannelValue, SetNvapiPowerCommand, SetNvapiPowerLimits, SetNvapiPstateLock,
    SetNvapiPstates20PrivateDelta, SetNvapiSensorLimits, SetNvapiTargetTemp, SetNvapiTgpWatt,
    SetNvapiThermalInput, SetNvapiThermalPolicyCurve, SetNvapiThermalPolicyRemoveTdp,
    SetNvapiThermalSim, SetNvapiTopRelsRatio, SetNvapiVfeVarEntry, SetNvapiVfpPointPrivate,
    SetNvapiVfpRangePerPointPrivate, SetNvapiVfpRangePrivate, SetNvapiVoltRailOffset,
    SetNvapiVoltRailSlot, SetNvapiVoltRailTarget, SetNvmlAcousticTemp, SetNvmlPstateLock,
    SetPowerControlRow, SetPowerLimit as SetNvmlPowerLimit, SetPowerMode, SetPstateBaseVoltage,
    SetPstateClockOffset, SetPublicVftablePointOffset, SetPublicVftableRangeOffset,
    SetSubdomainFreqRatio, SetTemperatureLimit, SetVbiosDirectPatch, SetVbiosOverride,
    SetVfpFrequencyLock, SetVfpLockEntries, SetVoltageBoost, SetWm2Active, SetWm2Mode, VfPointType,
    VfpResetDomain, Wm2AcousticMode, discover_targets, fetch_gpu_type, nvapi_status_name,
    nvml_pstate_to_str, parse_nvapi_locked_voltage_target, parse_nvml_fan_control_policy,
    parse_nvml_pstate, query_domain_vf_points_indexed, query_domain_vfp_indices, run,
    select_targets, set_nvapi_domain_vfp_deltas, sync_memory_pstate_as_p0,
};
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::macros::format_description;

mod output;
mod vbios;
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error as StdError;
use std::fmt;
use std::path::Path;

#[derive(Debug)]
pub enum CliError {
    Message(String),
    /// Pre-rendered stderr message paired with an explicit process exit code.
    /// Meta commands with their own runner semantics (e.g. `nvapi-audit`
    /// usage/baseline errors -> exit 2) return this so `main` prints it and
    /// exits with `exit_code()` without touching the generic error path.
    Exit {
        message: String,
        code: i32,
    },
    Clap(clap::Error),
    /// Pre-rendered root help (`nvoc-cli`, `nvoc-cli --help`): grouped by
    /// command family instead of clap's flat subcommand wall.
    RootHelp(String),
}

impl CliError {
    fn new(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }

    pub fn print_clap(&self) -> bool {
        match self {
            Self::Clap(err) => {
                let _ = err.print();
                true
            }
            Self::Exit { message, .. } => {
                eprintln!("error: {message}");
                true
            }
            Self::RootHelp(text) => {
                println!("{text}");
                true
            }
            Self::Message(_) => false,
        }
    }

    pub fn exit_code(&self) -> i32 {
        match self {
            Self::Message(_) => 2,
            Self::Exit { code, .. } => *code,
            Self::Clap(err) => err.exit_code(),
            Self::RootHelp(_) => 0,
        }
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Message(message) => f.write_str(message),
            Self::Exit { message, .. } => f.write_str(message),
            Self::Clap(err) if err.kind() == clap::error::ErrorKind::ArgumentConflict => {
                write!(f, "argument conflicts: {err}")
            }
            Self::Clap(err) => write!(f, "{err}"),
            Self::RootHelp(_) => f.write_str("help requested"),
        }
    }
}

impl StdError for CliError {}

impl From<nvoc_core::Error> for CliError {
    fn from(value: nvoc_core::Error) -> Self {
        Self::new(value.to_string())
    }
}

impl From<nvoc_core::nvapi_audit::AuditError> for CliError {
    fn from(value: nvoc_core::nvapi_audit::AuditError) -> Self {
        Self::Exit {
            message: value.to_string(),
            code: value.exit_code(),
        }
    }
}

impl From<serde_json::Error> for CliError {
    fn from(value: serde_json::Error) -> Self {
        Self::new(value.to_string())
    }
}

type CliResult<T> = Result<T, CliError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendChoice {
    Auto,
    Nvapi,
    Nvml,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendAdapter {
    Nvapi,
    Nvml,
}

impl BackendAdapter {
    fn label(self) -> &'static str {
        match self {
            Self::Nvapi => "nvapi",
            Self::Nvml => "nvml",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Human,
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    List,
    /// Meta command (no GPU target): resolve the NVAPI interfaces nvoc
    /// depends on and report availability — mVolt+-style self-inventory,
    /// see docs/reverse-engineering/nvapi/mvolt-plus-nvapi-surface.md.
    Doctor,
    /// Meta command (no GPU target): deterministic read-only NVAPI
    /// compatibility audit. Spawns the hard-whitelisted read-only probe
    /// catalog against one GPU and writes JSON + Markdown reports.
    NvapiAudit,
    GetGpuList,
    GetDisplayList,
    GetInfo,
    GetUuid,
    GetStatus,
    GetSettings,
    GetPublicVftable,
    SyncVfpMemoryPstate,
    GetPstateGlobalFreqOffset,
    GetPstateFreqRange,
    GetSupportedLegacyApplicationFreq,
    GetFanInfo,
    GetFanCurve,
    GetFanPolicyInfo,
    SetFanCurve,
    ResetFanCurveCmd,
    SetFanstopStatus,
    GetTempLimit,
    GetLegacyTempSensor,
    GetPowerMode,
    GetPowerRails,
    SetPowerMode,
    GetThrottleReasons,
    GetPublicPowerLimit,
    GetPublicTempLimit,
    GetLegacyGpcRailVoltRange,
    GetLegacyGpcRailOvervoltLimit,
    GetPublicGpcRailVoltBoost,
    GetAutoboostStatus,
    GetAutoboostSupport,
    GetEdid,
    SetPstateGlobalFreqOffset,
    SetSubdomainFreqRatio,
    ResetSubdomainFreqRatio,
    SetOverclockedPstates,
    GetPstates20Private,
    SetPstates20PrivateDelta,
    SetPublicTgpPercent,
    SetPpabStatus,
    ResetPowerLimit,
    GetDNotifier,
    SetDNotifier,
    GetPowerCeiling,
    GetPwrCurInfo,
    GetPowerCommand,
    GetBoostLocks,
    GetThermalChannels,
    ResetThermalInputs,
    SetThermalInput,
    SetPwrCurLimit,
    SetPowerCommand,
    GetPowerControl,
    SetPowerControl,
    GetTopRelsRatio,
    SetTopRelsRatio,
    GetVfeTables,
    GetVoltRailInfo,
    SetVfeVarEntry,
    SetVoltRailLimit,
    ResetVoltRailLimit,
    GetCoreVoltageControl,
    SetCoreVoltageControl,
    GetPmgrArbiter,
    SetPmgrArbiter,
    GetRatedTdp,
    GetRmInfo,
    GetPrivateFreqDomainInfo,
    GetPrivateFreqDomainStatus,
    SetPrivateFreqDomainGlobalOffset,
    SetGpuClock,
    ResetGpuClock,
    SetPrivateVftablePointOffset,
    SetPrivateVftableRangeOffset,
    GetPrivateVftable,
    GetVbios,
    /// 离线整镜像差分（debug）：逐字节 run + 每个 PCIR/NPDS 镜像校验。
    DiffVbios,
    GetVbiosOverride,
    SetPrivatePermanentPstateLockUser,
    GetTempSim,
    SetTempSim,
    ResetTempSim,
    SetPrivateTargetTempLimit,
    SetTempLimit,
    SetVbiosOverride,
    /// Linux B′ 车道（GSP override payload）：补丁 + 全镜像 payload + conf。
    SetVbiosPayload,
    /// Linux B′：删 conf + payload，回落 stock。
    ResetVbiosPayload,
    /// Linux B′：只读对账（模块补丁判据/conf/payload/kernel log）。
    GetVbiosPayloadStatus,
    /// Linux B′：open-gpu-kernel-modules 补丁 + 编译 + 安装 + 重载。
    BuildVbiosModule,
    SetFanSpeed,
    SetFreqLock,
    SetGpcVoltLock,
    OemOcScanner,
    SetPrivateForcedPstateLockUser,
    ResetPrivateForcedPstateLockUser,
    RestartDisplayDriver,
    SetBatteryBoost2Status,
    SetWhisperMode2Status,
    SetPublicVftablePointOffset,
    SetPublicVftableRangeOffset,
    SetPstateLockViaMemRange,
    GetPStateLock,
    GetLockStatus,
    GetPerfPolicies,
    GetFramerateLimit,
    SetFramerateLimit,
    GetI2c,
    SetI2c,
    SetPStateLock,
    SetPstateRangeLock,
    ResetPStateLock,
    SetLegacyApplicationFreqLock,
    SetLegacyGpcRailOvervoltLimit,
    SetOvervoltUv,
    SetPublicGpcRailVoltBoost,
    SetAutoboostStatus,
    ResetAutoboostStatus,
    SetAutoboostSupport,
    SetEdid,
    SetEccConfiguration,
    ClearEdid,
    SetLegacyFreq,
    ResetLegacyApplicationFreqLock,
    ResetFreqLock,
    ResetFanSpeed,
    ResetPublicVftableOffset,
    ResetPublicVftableGpcLock,
    ResetPrivateVftableOffset,
    ResetPrivateFreqDomainGlobalOffset,
    ResetPublicTgpPercent,
    ResetTempLimit,
    ResetVbiosOverride,
    ResetLegacyGpcRailOvervoltLimit,
    ResetPstateGlobalFreqOffset,
    ResetPublicGpcRailVoltBoost,
    ProfileCaptureStock,
    ProfileSave,
    ProfileList,
    ProfileShow,
    ProfileDiff,
    ProfileApply,
    ProfileRestoreLast,
    ProfileRename,
    ProfileCopy,
    ProfileDelete,
    ProfileExport,
    ProfileImport,
}

static NVAPI_ONLY: [BackendAdapter; 1] = [BackendAdapter::Nvapi];
static NVML_ONLY: [BackendAdapter; 1] = [BackendAdapter::Nvml];
static BOTH_BACKENDS: [BackendAdapter; 2] = [BackendAdapter::Nvapi, BackendAdapter::Nvml];

impl Command {
    pub fn name(self) -> &'static str {
        self.spec().name
    }

    fn about(self) -> &'static str {
        self.spec().about
    }

    fn adapters(self) -> &'static [BackendAdapter] {
        self.spec().adapters
    }

    /// Backend an `auto` run should prefer when the command advertises both
    /// (`BOTH_BACKENDS`). Defaults to Nvapi; overridden per-command where the
    /// classic backend is the more useful default. `GetTempLimit`
    /// prefers NVML because the Shutdown/Slowdown/... table is the established
    /// primary view — the dispatch merges the NVAPI sections into the same
    /// readout on auto; `--nvml`/`--nvapi` filter to the legacy flat arrays.
    fn auto_preferred_backend(self) -> BackendAdapter {
        self.spec().preferred
    }

    /// Whether this command may mutate GPU state (or local recovery state).
    /// Used by auto-backend fallback: a failing mutating NVAPI attempt must
    /// never be replayed over the whole selected GPU set on NVML, because the
    /// NVAPI write may already have partially applied (G42).
    fn is_mutating(self) -> bool {
        use Command::*;
        match self {
            List
            | Doctor
            | NvapiAudit
            | GetGpuList
            | GetDisplayList
            | GetInfo
            | GetUuid
            | GetStatus
            | GetSettings
            | GetPublicVftable
            | GetPstateGlobalFreqOffset
            | GetPstateFreqRange
            | GetSupportedLegacyApplicationFreq
            | GetFanInfo
            | GetFanCurve
            | GetFanPolicyInfo
            | GetTempLimit
            | GetLegacyTempSensor
            | GetPowerMode
            | GetPowerRails
            | GetThrottleReasons
            | GetPublicPowerLimit
            | GetPublicTempLimit
            | GetLegacyGpcRailVoltRange
            | GetLegacyGpcRailOvervoltLimit
            | GetPublicGpcRailVoltBoost
            | GetAutoboostStatus
            | GetAutoboostSupport
            | GetEdid
            | GetPstates20Private
            | GetDNotifier
            | GetPowerCeiling
            | GetPwrCurInfo
            | GetPowerCommand
            | GetBoostLocks
            | GetThermalChannels
            | GetPowerControl
            | GetTopRelsRatio
            | GetVfeTables
            | GetVoltRailInfo
            | GetCoreVoltageControl
            | GetPmgrArbiter
            | GetRatedTdp
            | GetRmInfo
            | GetPrivateFreqDomainInfo
            | GetPrivateFreqDomainStatus
            | GetPrivateVftable
            | GetVbios
            | DiffVbios
            | GetVbiosOverride
            | GetTempSim
            | GetVbiosPayloadStatus
            | GetPStateLock
            | GetLockStatus
            | GetPerfPolicies
            | GetFramerateLimit
            | GetI2c
            | ProfileList
            | ProfileShow
            | ProfileDiff
            | ProfileExport => false,
            SyncVfpMemoryPstate
            | SetFanCurve
            | ResetFanCurveCmd
            | SetFanstopStatus
            | SetPowerMode
            | SetPstateGlobalFreqOffset
            | SetSubdomainFreqRatio
            | ResetSubdomainFreqRatio
            | SetOverclockedPstates
            | SetPstates20PrivateDelta
            | SetPublicTgpPercent
            | SetPpabStatus
            | ResetPowerLimit
            | SetDNotifier
            | ResetThermalInputs
            | SetThermalInput
            | SetPwrCurLimit
            | SetPowerCommand
            | SetPowerControl
            | SetTopRelsRatio
            | SetVfeVarEntry
            | SetVoltRailLimit
            | ResetVoltRailLimit
            | SetCoreVoltageControl
            | SetPmgrArbiter
            | SetPrivateFreqDomainGlobalOffset
            | SetGpuClock
            | ResetGpuClock
            | SetPrivateVftablePointOffset
            | SetPrivateVftableRangeOffset
            | SetPrivatePermanentPstateLockUser
            | SetTempSim
            | ResetTempSim
            | SetPrivateTargetTempLimit
            | SetTempLimit
            | SetVbiosOverride
            | SetVbiosPayload
            | ResetVbiosPayload
            | BuildVbiosModule
            | SetFanSpeed
            | SetFreqLock
            | SetGpcVoltLock
            | OemOcScanner
            | SetPrivateForcedPstateLockUser
            | ResetPrivateForcedPstateLockUser
            | RestartDisplayDriver
            | SetBatteryBoost2Status
            | SetWhisperMode2Status
            | SetPublicVftablePointOffset
            | SetPublicVftableRangeOffset
            | SetPstateLockViaMemRange
            | SetFramerateLimit
            | SetI2c
            | SetPStateLock
            | SetPstateRangeLock
            | ResetPStateLock
            | SetLegacyApplicationFreqLock
            | SetLegacyGpcRailOvervoltLimit
            | SetOvervoltUv
            | SetPublicGpcRailVoltBoost
            | SetAutoboostStatus
            | ResetAutoboostStatus
            | SetAutoboostSupport
            | SetEdid
            | SetEccConfiguration
            | ClearEdid
            | SetLegacyFreq
            | ResetLegacyApplicationFreqLock
            | ResetFreqLock
            | ResetFanSpeed
            | ResetPublicVftableOffset
            | ResetPublicVftableGpcLock
            | ResetPrivateVftableOffset
            | ResetPrivateFreqDomainGlobalOffset
            | ResetPublicTgpPercent
            | ResetTempLimit
            | ResetVbiosOverride
            | ResetLegacyGpcRailOvervoltLimit
            | ResetPstateGlobalFreqOffset
            | ResetPublicGpcRailVoltBoost
            | ProfileCaptureStock
            | ProfileSave
            | ProfileApply
            | ProfileRestoreLast
            | ProfileRename
            | ProfileCopy
            | ProfileDelete
            | ProfileImport => true,
        }
    }

    fn arity(self) -> (usize, usize) {
        self.spec().arity
    }

    fn allowed_options(self) -> &'static [&'static str] {
        self.spec().options
    }

    fn positional_args(self) -> &'static [PositionalArg] {
        self.spec().positionals
    }

    fn spec(self) -> CommandSpec {
        command_specs()
            .iter()
            .find(|(command, _)| *command == self)
            .map(|(_, spec)| *spec)
            .expect("every Command variant must have a command_specs() row")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PositionalValueKind {
    Free,
    ApiRestrictionApi,
    ApiRestrictionState,
    Bool,
    Pstate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PositionalArg {
    id: &'static str,
    value_name: &'static str,
    help: &'static str,
    allow_hyphen_values: bool,
    value_kind: PositionalValueKind,
}

impl PositionalArg {
    const fn free(id: &'static str, value_name: &'static str, help: &'static str) -> Self {
        Self {
            id,
            value_name,
            help,
            allow_hyphen_values: false,
            value_kind: PositionalValueKind::Free,
        }
    }

    const fn hyphen(id: &'static str, value_name: &'static str, help: &'static str) -> Self {
        Self {
            id,
            value_name,
            help,
            allow_hyphen_values: true,
            value_kind: PositionalValueKind::Free,
        }
    }

    const fn finite(
        id: &'static str,
        value_name: &'static str,
        help: &'static str,
        value_kind: PositionalValueKind,
    ) -> Self {
        Self {
            id,
            value_name,
            help,
            allow_hyphen_values: false,
            value_kind,
        }
    }
}

/// Command families for `nvoc-cli list` and the grouped root help. Pure
/// presentation metadata: the command surface stays flat.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Info,
    Power,
    Thermal,
    Fan,
    Clock,
    Voltage,
    Vfp,
    Perf,
    Scanner,
    Profile,
}

impl Group {
    /// `list <group>` selector key.
    fn key(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Power => "power",
            Self::Thermal => "thermal",
            Self::Fan => "fan",
            Self::Clock => "clock",
            Self::Voltage => "voltage",
            Self::Vfp => "vfp",
            Self::Perf => "perf",
            Self::Scanner => "scanner",
            Self::Profile => "profile",
        }
    }

    /// Heading used by `list` and the grouped root help.
    fn title(self) -> &'static str {
        match self {
            Self::Info => "GPU & display info",
            Self::Power => "Power / TGP",
            Self::Thermal => "Thermal",
            Self::Fan => "Fan",
            Self::Clock => "Clocks, offsets & P-State locks",
            Self::Voltage => "Voltage",
            Self::Vfp => "V/F curve tables",
            Self::Perf => "Performance policies",
            Self::Scanner => "OC scanner",
            Self::Profile => "Overclock profiles (multi-slot save / load / import / export)",
        }
    }

    fn from_key(raw: &str) -> Option<Self> {
        let raw = raw.trim().to_ascii_lowercase();
        GROUP_ORDER.iter().copied().find(|group| group.key() == raw)
    }
}

/// Display order for `list` output and the grouped root help.
const GROUP_ORDER: &[Group] = &[
    Group::Info,
    Group::Power,
    Group::Thermal,
    Group::Fan,
    Group::Clock,
    Group::Voltage,
    Group::Vfp,
    Group::Perf,
    Group::Scanner,
    Group::Profile,
];

/// Everything the CLI needs to know about one command, in one row. The
/// per-command behaviour itself stays in `execute_target`'s match.
#[derive(Clone, Copy)]
struct CommandSpec {
    name: &'static str,
    about: &'static str,
    group: Group,
    adapters: &'static [BackendAdapter],
    /// Backend `auto` prefers when the command advertises both.
    preferred: BackendAdapter,
    /// (min, max) positional-argument count.
    arity: (usize, usize),
    options: &'static [&'static str],
    positionals: &'static [PositionalArg],
    /// Dedicated human renderer; `None` falls back to the generic value block.
    formatter: Option<fn(&Value) -> Vec<String>>,
}

impl CommandSpec {
    fn new(name: &'static str, group: Group, about: &'static str) -> Self {
        Self {
            name,
            about,
            group,
            adapters: &NVAPI_ONLY,
            preferred: BackendAdapter::Nvapi,
            arity: (0, 0),
            options: &[],
            positionals: &[],
            formatter: None,
        }
    }
}

/// Single source of truth for command metadata, sorted by CLI name (the
/// Locate the NVIDIA BIT (BIOS Information Table) signature in a VBIOS image.
fn find_bit_signature(image: &[u8]) -> Option<usize> {
    vbios::find_bit(image)
}

/// PerfFlags bit names for the get-perf-policies view (nvapi-rs
/// `NV_GPU_PERF_FLAGS`; AB 19412 RE + ccminer cross-refs agree on semantics).
const PERF_FLAG_NAMES: &[(u32, &str)] = &[
    (1, "power-limit"),
    (2, "thermal-limit"),
    (4, "voltage-rel-limit"),
    (8, "voltage-op-limit"),
    (16, "no-load-limit"),
    (32, "unknown-32"),
];

fn perf_flag_names(bits: u32) -> Vec<String> {
    let mut names: Vec<String> = PERF_FLAG_NAMES
        .iter()
        .filter(|(bit, _)| bits & bit != 0)
        .map(|(_, name)| (*name).to_owned())
        .collect();
    let named = PERF_FLAG_NAMES.iter().fold(0u32, |acc, (bit, _)| acc | bit);
    let unknown = bits & !named;
    if unknown != 0 {
        names.push(format!("unknown-{unknown:#x}"));
    }
    names
}

/// `--help` listing order; kept sorted by test). Adding a command = one enum
/// variant, one row here, one `execute_target` arm; the
/// `table_covers_every_variant` test rejects a variant with no row.
fn command_specs() -> &'static [(Command, CommandSpec)] {
    static SPECS: std::sync::OnceLock<Vec<(Command, CommandSpec)>> = std::sync::OnceLock::new();
    SPECS.get_or_init(|| {
        vec![
            (
                Command::BuildVbiosModule,
                CommandSpec {
                    options: Box::leak(Box::new(["source", "jobs", "install", "reload", "dry-run", "force"])),
                    ..CommandSpec::new("build-vbios-module", Group::Power, "Linux B′ lane: patch an open-gpu-kernel-modules source tree with the GSP vBIOS override glue (anchor-inserted, fail-closed on unsupported driver versions — the ~100 lines stock 615+/620 lack: gpuReadVbiosOverrideRegkeys is an NV_ERR_NOT_SUPPORTED stub), run `make modules`, verify `modinfo -F vbios_override_per_gpu nvidia.ko` == 1, and optionally install every .ko into /usr/lib/modules/$(uname -r)/updates/vbios-override/ + depmod -a, then reload. --source <tree> required; --jobs N (default 8); --install/--reload. Requires kernel headers + gcc on the target machine; the patched module must match the installed userspace version exactly (the CLI checks version.mk against /proc/driver/nvidia/version and refuses a mismatch for non-dry-run builds unless --force)")
                },
            ),
            (
                Command::ClearEdid,
                CommandSpec {
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_display_id",
                    "DISPLAY_ID",
                    "NVAPI display ID as hex, for example 0x00010001",
                )])),
                    ..CommandSpec::new("clear-edid", Group::Info, "Clear display EDID through NVAPI")
                },
            ),
            (
                Command::DiffVbios,
                CommandSpec {
                    arity: (2, 2),
                    positionals: Box::leak(Box::new([
                        PositionalArg::free(
                            "arg_left",
                            "LEFT",
                            "Left/first image: a raw .rom dump, `get-vbios --out` live image, or a dumped registry `vbios.bin`",
                        ),
                        PositionalArg::free(
                            "arg_right",
                            "RIGHT",
                            "Right/second image (same acceptance as LEFT)",
                        ),
                    ])),
                    options: Box::leak(Box::new(["max-runs"])),
                    formatter: Some(output::format_vbios_diff),
                    ..CommandSpec::new("diff-vbios", Group::Info, "Offline byte-level VBIOS image diff (no GPU/NvAPI): reports size/SHA256, the common prefix/suffix, every contiguous differing byte run (offset/len/hex, u32-friendly), and the PCIR/NPDS image chain of both sides with each image's additive checksum status (ok/BAD). The debug companion of set-vbios-override --mode file: `--dry-run --out expected.rom`, then diff `expected.rom` against `get-vbios --out live.rom` and against `get-vbios-override --dump-dir DIR` -> `vbios.bin`. `--max-runs N` caps recorded runs (default 2048; 0 = unlimited) and runs_total always reports the true count")
                },
            ),
            (
                Command::Doctor,
                CommandSpec::new(
                    "doctor",
                    Group::Info,
                    "Resolve the NVAPI interfaces nvoc depends on and report availability (QueryInterface null-checks only — never calls the handlers; safe with no GPU). Emits the curated entries plus the complete 688-row Linux interface matrix (wrapped/unwrapped/linux_absent) with per-entry provenance and interface-version fallback (NvAPI_SYS_GetDriverAndBranchVersionEx on Linux). Exit code is 0 when the interface version resolved and the expected-shim matrix has no unexpected missing/present drift (legacy all_resolved stays in JSON for compatibility but is commonly false on Linux due to expected Linux-absent IDs). Use after driver bumps to triage interface drift, e.g. 576.x → 617.42",
                ),
            ),
            (
                Command::GetAutoboostStatus,
                CommandSpec {
                    adapters: &NVML_ONLY,
                    ..CommandSpec::new("get-autoboost-status", Group::Perf, "Read NVML auto-boost state")
                },
            ),
            (
                Command::GetAutoboostSupport,
                CommandSpec {
                    adapters: &NVML_ONLY,
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::finite(
                    "arg_api",
                    "API",
                    "NVML API to query",
                    PositionalValueKind::ApiRestrictionApi,
                )])),
                    ..CommandSpec::new("get-autoboost-support", Group::Perf, "Read NVML API restriction state")
                },
            ),
            (
                Command::GetBoostLocks,
                CommandSpec::new("get-boost-locks", Group::Perf, "Read the PerfClientLimits 7-domain lock table (0xE440B867 v2): clock-range locks (id 0/1, mode 2, kHz bounds — the -lgc family) and the V/F voltage lock (id 6, mode 3, µV); all mode 0 = unlocked. Live-verified on RTX 2070 both ways")
            ),
            (Command::GetCoreVoltageControl, CommandSpec::new("get-core-voltage-control", Group::Voltage, "Read the core-voltage control object (0xA91F88EB, escape 0x07000045)")),
            (
                Command::GetDisplayList,
                CommandSpec {
                    options: Box::leak(Box::new(["all"])),
                    ..CommandSpec::new("get-display-list", Group::Info, "List NVAPI display IDs for EDID operations")
                },
            ),
            (Command::GetDNotifier, CommandSpec::new("get-dnotifier", Group::Power, "Read NVAPI D-Notifier (D0-notify) level + D1-D5 power-cap table (mobile)")),
            (
                Command::GetEdid,
                CommandSpec {
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_display_id",
                    "DISPLAY_ID",
                    "NVAPI display ID as hex, for example 0x00010001",
                )])),
                    ..CommandSpec::new("get-edid", Group::Info, "Read display EDID through NVAPI")
                },
            ),
            (Command::GetFanCurve, CommandSpec::new("get-fan-curve", Group::Fan, "Read the NVAPI fan-curve table (ClientFanPolicies, struct 0x200DC; desktop-only)")),
            (
                Command::GetFanInfo,
                CommandSpec {
                    adapters: &BOTH_BACKENDS,
                    ..CommandSpec::new("get-fan-info", Group::Fan, "Read fan/cooler info (NVML: count + min/max percent; NVAPI: per-cooler info via private FanCoolerGetInfo)")
                },
            ),
            (
                Command::GetFramerateLimit,
                CommandSpec {
                    ..CommandSpec::new("get-framerate-limit", Group::Perf, "Read the global driver Frame Rate Limiter (DRS setting 0x10834FEE — the exact path AB 19412's framerate cap uses: CreateSession→LoadSettings→GetBaseProfile→GetSetting). Driver-registry global, no per-GPU state")
                },
            ),
            (
                Command::GetGpuList,
                CommandSpec {
                    adapters: &BOTH_BACKENDS,
                    ..CommandSpec::new("get-gpu-list", Group::Info, "List discovered GPUs and available backends")
                },
            ),
            (
                Command::GetI2c,
                CommandSpec {
                    options: Box::leak(Box::new(["port", "address", "register", "len", "speed", "ddc", "display-mask", "scan", "scan-ports"])),
                    ..CommandSpec::new("get-i2c", Group::Info, "Read bytes from an I2C slave on the card's I2C bus (NVAPI I2CRead — the transport AB's VRM tooling uses; 24 controller drivers catalogued in the RE archive). --port N (access port), --address 0xXX (7-bit slave address, default 0x2F; shifted to 8-bit internally), --register 0xXX (repeated reg bytes, default none), --len N (default 1), --speed KHZ (3/10/33/100/200/400, default driver default), --ddc (DDC port), --display-mask 0xX (default 0x1; ports 0-2 auto-map to DDC mask bits per AB convention). --scan [START [END]] probes a 7-bit address range for responding slaves (default 0x08-0x77, the standard addressable range) instead of a single read; --scan-ports [START [END]] (default 0-15) probes ports instead, paired with --address")
                },
            ),
            (
                Command::GetInfo,
                CommandSpec {
                    formatter: Some(output::format_gpu_info),
                    ..CommandSpec::new("get-info", Group::Info, "Read NVAPI GPU identity and capability information")
                },
            ),
            (Command::GetFanPolicyInfo, CommandSpec::new("get-legacy-fan-policy", Group::Fan, "Read fan-policy capabilities (ClientFanPoliciesGetInfo NDA 0x52B76D12: V2 raw block on modern drivers; legacy V1 decoded on older drivers including R391-era and legacy Windows/Turing fallback — policy list + active marker + flag bits, no curve points)")),
            (
                Command::GetLegacyGpcRailOvervoltLimit,
                CommandSpec {
                    options: Box::leak(Box::new(["pstate"])),
                    ..CommandSpec::new("get-legacy-gpc-rail-overvolt-limit", Group::Voltage, "Read NVAPI P-State base voltage delta in microvolts")
                },
            ),
            (
                Command::GetLegacyGpcRailVoltRange,
                CommandSpec {
                    options: Box::leak(Box::new(["pstate"])),
                    formatter: Some(output::format_legacy_gpc_rail_volt_range),
                    ..CommandSpec::new("get-legacy-gpc-rail-volt-range", Group::Voltage, "Read NVAPI legacy core overvolt ranges (per-pstate min/current/max; --pstate filters to one)")
                },
            ),
            (
                Command::GetLegacyTempSensor,
                CommandSpec {
                    formatter: Some(output::format_legacy_temp_sensor),
                    ..CommandSpec::new("get-legacy-temp-sensor", Group::Thermal, "Read NVAPI legacy 3-sensor thermal view (GPU/Memory/Board, live + physical range)")
                },
            ),
            (
                Command::GetLockStatus,
                CommandSpec {
                    ..CommandSpec::new("get-lock-status", Group::Voltage, "Read the PerfClientLimits lock table — all 7 entries (GPU/Memory frequency upper+lower bounds, P-State select pins, Voltage lock) with decoded mode and value. Dual-named interface: AB 19412 drives the same id (0x39442CFB) as its VFCurve_SetCurve writer")
                },
            ),
            (
                Command::GetPerfPolicies,
                CommandSpec {
                    ..CommandSpec::new("get-perf-policies", Group::Perf, "Read the performance-policy diagnostic view: supported limit mask (PerfPoliciesGetInfo 0x409D9841), armed limit-source bits (GetStatus 0x3D358A0C — power/thermal/voltage/no-load; RAW SEMANTICS: idle desktops read 15 constantly while decrease-reasons stay 0, so treat the mask as 'sources present/armed', not 'currently throttling' — ccminer-era cross-refs saw it vary under load, confirm with an idle-vs-load A/B), raw+named, plus performance-decrease reasons — the 'why is the GPU below peak' readout; AB 19412 names the same family GetRelPower/PowerPolicies")
                },
            ),
            (Command::GetPmgrArbiter, CommandSpec::new("get-pmgr-arbiter", Group::Perf, "Read the PMGR voltage-request arbiter values (0x717648FD, escape 0x0700019F)")),
            (
                Command::GetPowerCeiling,
                CommandSpec {
                    formatter: Some(output::format_power_ceiling),
                    ..CommandSpec::new("get-power-ceiling", Group::Power, "Read the effective power wall on PPAB mobiles (nvidia-smi's Ceiling trio): requested TGP (ClientTgpWattGetStatus) + active D-Notifier cap, ceiling = min of the two")
                },
            ),
            (
                Command::GetPowerCommand,
                CommandSpec {
                    options: Box::leak(Box::new(["channel", "command"])),
                    formatter: Some(output::format_power_command),
                    ..CommandSpec::new("get-power-command", Group::Power, "Read one ExtendedLimits power-command lease cell (NDA 0x33AB0353 GET, packet stamp v1|1320; xOCD 2.0 ReadPowerCommand) — a per-channel command/lease surface distinct from the TGP-watt/PowerChannels control (0x8B3E7343/0xAFFC2279). --command observed (0xF8, observed-only readback) | request (0xFE, the writable request/lease; live unit mW); --channel 0..31 (default 0; only channel 0 carries data on Pascal/Ada). 0xFFFFFFFF = unset sentinel. ECHO LAYER: the request cell is what GET/NVML/nvidia-smi display as the cap, but load-time enforcement stays at the legal slider window (P100 load-proven 2026-10-06)")
                },
            ),
            (
                Command::GetPowerControl,
                CommandSpec::new("get-power-control", Group::Power, "Read the mVolt engine-2 CONTROL big-packet rows (NDA 0x8B3E7343 GET, desc-driven class1/class2 geometry — the pre-Ampere-safe lane where the compact stamp faults; docs/reverse-engineering/nvapi/mvolt-ocp-control-lane.md). Full-channel sweep: each populated row carries its identity (0 = board-power request, live unit mW; 23 = NVVDD OCP request, live unit mA; other values are driver policy-id mirror rows the SET refuses with -1), the current request value, and the writable flag (identity in {0,23}). Phantom/unfilled seed-echo rows (identity 0xFFFFFFFF, e.g. class1 channel 255 on GB10) are filtered; when no identity {0,23} row exists the output is marked mirror_only with an aligned hint/class note (class2 returns the same real rows without the phantom). Live 2070 verdict: identity-0 ch2 write 175000 → power wall 175 W (retention-verified)")
            ),
            (
                Command::GetPowerMode,
                CommandSpec {
                    formatter: Some(output::format_power_mode),
                    ..CommandSpec::new("get-power-mode", Group::Power, "Read NVIDIA App power mode (Balanced/Max with support gate)")
                },
            ),
            (
                Command::GetPowerRails,
                CommandSpec {
                    formatter: Some(output::format_power_rails),
                    ..CommandSpec::new("get-power-rails", Group::Power, "Read detailed PowerMonitor per-rail power telemetry: per-rail watts with confidence markers (Measured plain / Inferred ~ / Ambiguous ?), contributing sum vs NVML board draw, full per-rail detail (raw offsets/confidence), and confidence legend")
                },
            ),
            (Command::GetPrivateFreqDomainInfo, CommandSpec::new("get-private-freq-domain-info", Group::Vfp, "Read the private ClockClient domain-control block: controllable mask + per-domain offset/range records (XBar physical-clock path)")),
            (
                Command::GetPrivateFreqDomainStatus,
                CommandSpec {
                    arity: (0, 1),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_domain",
                    "DOMAIN",
                    "Clock domain: gpc/core (0), xbar (1), sys (2), hub (3), mem/mclk (4), host (5), or disp (6); omit to measure every controllable domain",
                )])),
                    ..CommandSpec::new("get-private-freq-domain-status", Group::Vfp, "Measure one clock domain's physical clock via two-sample MEASURE_FREQ — MEASURE-bit universe, RTSS order: GPC=0, XBar=1, Sys=2, Hub=3, M=4, Host=5, Disp=6 (NOT the FreqsEnum/record space: its disp is 7; the batch output's Freq Ranges section lists the enum space)")
                },
            ),
            (
                Command::GetPstates20Private,
                CommandSpec {
                    formatter: Some(output::format_pstates20_private),
                    ..CommandSpec::new("get-private-legacy-pstates20-freq-domain-info", Group::Clock, "Read-only dump of the private pstates-2.0 delta table (GetPstates20Private 0xC5DDF56E) — the storage whose deltas move the frequency-request ceiling; caps bit0 = kernel 'editable'")
                },
            ),
            (
                Command::GetPrivateVftable,
                CommandSpec {
                    options: Box::leak(Box::new([
                        "bank",
                        "domain",
                        "infer-missing-field",
                        "dump-records",
                    ])),
                    formatter: Some(output::format_private_vfp_output),
                    ..CommandSpec::new("get-private-vftable", Group::Vfp, "Read the private ClockClient V/F-points family: per-bank point masks + V/F curve records (voltage-indexed, units calibrated vs the public GPC VFP); --bank 0|1 selects the mask window (default 0); --domain gpc|xbar|msd|sys|pwr_uproc|disp|mem|gpc_pre_oc|gpc_oc filters points to one attributed segment group (same vocabulary as reset-private-vftable-offset; legacy 'host' is rejected rather than aliasing msd; the gpc_pre_oc/gpc_oc pair is the server-Pascal dual-plane curve). Faithful read by default; --infer-missing-field fills driver-unmaintained fields — PASCAL ONLY (voltage borrowed from the public grid; the default field is shown as current and the true default = current − offset). Turing's private table is fully populated and needs no inference")
                },
            ),
            (
                Command::GetPstateFreqRange,
                CommandSpec {
                    adapters: &NVML_ONLY,
                    formatter: Some(output::format_pstate_freq_range),
                    ..CommandSpec::new("get-pstate-freq-range", Group::Clock, "Read NVML P-State clock ranges")
                },
            ),
            (
                Command::GetPstateGlobalFreqOffset,
                CommandSpec {
                    adapters: &BOTH_BACKENDS,
                    options: Box::leak(Box::new(["domain", "pstate"])),
                    ..CommandSpec::new("get-pstate-global-freq-offset", Group::Clock, "Read clock offset in MHz")
                },
            ),
            (
                Command::GetPStateLock,
                CommandSpec {
                    // Reuses the shared global --domain selector (like
                    // set-legacy-freq); a dedicated "pstate-domain" arg with
                    // long --domain collided with the global one in clap's
                    // debug long-uniqueness assert.
                    options: Box::leak(Box::new(["domain"])),
                    formatter: Some(output::format_pstate_native_output),
                    ..CommandSpec::new("get-pstate-lock", Group::Clock, "Read the native NVAPI P-State level table")
                },
            ),
            (Command::GetPublicGpcRailVoltBoost, CommandSpec::new("get-public-gpc-rail-volt-boost", Group::Voltage, "Read NVAPI voltage boost percent")),
            (
                Command::GetPublicPowerLimit,
                CommandSpec {
                    adapters: &BOTH_BACKENDS,
                    preferred: BackendAdapter::Nvml,
                    ..CommandSpec::new("get-public-power-limit", Group::Power, "Read the power-limit range: --nvml (auto default) reports the NVML power-management limits in watts (min/current/max); --nvapi reports the ClientPowerPolicies TDP percent range (min/default/max) plus the mobile TGP watt range (tgp_range) when the private ClientTgpWatt family is exposed")
                },
            ),
            (Command::GetPublicTempLimit, CommandSpec::new("get-public-temp-limit", Group::Thermal, "Read the NVAPI public temp-limit range (min/default/max Celsius + throttle curve)")),
            (
                Command::GetPublicVftable,
                CommandSpec {
                    options: Box::leak(Box::new(["domain", "indexed", "infer-missing-field", "output-csv"])),
                    formatter: Some(output::format_vfp_output),
                    ..CommandSpec::new("get-public-vftable", Group::Vfp, "Read the public V-F curve table: default dumps all domains (graphics points plus the trailing memory entries, e.g. index 127..131 on 30/40 series); --domain gpc|memory narrows to one segment; --output-csv PATH writes the single-domain curve as CSV (voltage,frequency,delta,default_frequency). Faithful read by default (driver-reported default column, zeros included); --infer-missing-field derives the default as current − delta where the driver leaves it empty (Pascal/Turing)")
                },
            ),
            (
                Command::GetPwrCurInfo,
                CommandSpec::new("get-pwr-cur-info", Group::Power, "Read the power/current info table (0x67F31384 v4): board power in raw mW (policyId 0, defaults = the card TGP spec) + per-rail OCP current in raw mA (50-series (19,13)/(19,12), Ampere+Ada (13,19), Turing (6,19), Pascal none) with the resolved NVVDD/MSVDD OCP channels, the live control value paired to each row, and the geometry detection (xocd audit §16.1). Classification uses nvapi-rs PowerChannelPolicy helpers (is_current_like determines A/W units; is_unbounded_sentinel/5001000 sentinels are annotated as unbounded instead of rendered as 5001 W; live 5000000 readings are marked live sentinel; accepts_write_raw/write_rule are reported). Duplicate (policy_id,subtype) rows stay keyed by unique index; the row resolved by the TGP range is marked is_resolved_tgp_target and top-level tgp_range carries policy_index_known/source/raw_row_offset. Each row's `index` is a valid set-pwr-cur-limit write target")
            ),
            (Command::GetRatedTdp, CommandSpec::new("get-rated-tdp", Group::Power, "Rated-TDP readback trio (0xED2BEA09/0x87BD35EF/0xFCBDF642)")),
            (
                Command::GetRmInfo,
                CommandSpec {
                    adapters: &NVML_ONLY,
                    ..CommandSpec::new("get-rm-info", Group::Info, "Read the Linux RM info summary through /dev/nvidiactl (NVOS54 RM control on a client/device/subdevice stack, LACT parity): FB_INFO RAM type/vendor, bus width, VRAM size, L2 cache + GR ROP trio and global SM order SM/TPC counts — the surfaces NVAPI does not expose. NVML resolves the /dev/nvidiaN minor number; Linux-only (other platforms report supported:false). Unified-memory SoCs leave the discrete FB RAM fields null with fb_ram_note")
                },
            ),
            (
                Command::GetSettings,
                CommandSpec {
                    formatter: Some(output::format_get_settings_output),
                    ..CommandSpec::new("get-settings", Group::Info, "Read NVAPI overclock settings")
                },
            ),
            (
                Command::GetStatus,
                CommandSpec {
                    options: Box::leak(Box::new(["verbose"])),
                    ..CommandSpec::new("get-status", Group::Info, "Read NVAPI live GPU status")
                },
            ),
            (
                Command::GetTopRelsRatio,
                CommandSpec::new("get-subdomain-freq-ratio", Group::Clock, "Read the TopRels GPC:XBAR propagation ratio (XBAR = ratio x GPC; raw U16.16). LIVE-VERIFIED on Blackwell server 580.173.02: down-free 0.70-0.90 instant/reversible, up-clamped at the devinit 0.9 by engine policy (five ratio slots 0.8/0.9/1.2/1.5/2.0 exist; only the 0.9 slot is engine-tracked)"),
            ),
            (
                Command::GetSupportedLegacyApplicationFreq,
                CommandSpec {
                    adapters: &NVML_ONLY,
                    formatter: Some(output::format_supported_legacy_app_freq),
                    ..CommandSpec::new("get-supported-legacy-application-freq", Group::Clock, "Read NVML supported application clocks")
                },
            ),
            (
                Command::GetTempLimit,
                CommandSpec {
                    adapters: &BOTH_BACKENDS,
                    preferred: BackendAdapter::Nvml,
                    formatter: Some(output::format_temperature_thresholds_output),
                    ..CommandSpec::new("get-temp-limit", Group::Thermal, "Read temperature thresholds — default emits BOTH backends: NVML's classic Shutdown/Slowdown table + the NVAPI views (private target-temp policy slots — on Turing only 0 and 2 exist and slot 0 is the READ-ONLY PROJECTION of slot 2, the writable target-temp wall: writing set-temp-limit --nvapi --slot 2 mirrors into slot 0's throttle quad; on RTX50 slots 0=GPU/1=Hotspot/4=Memory, 0/1/4 = the set-temp-limit --nvapi --slot read-back; documented ClientThermalPoliciesGetStatus with per-policy bRemoveTdpLimit + PFF curve, the read-back of set-temp-limit --nvapi; RM-lane compact STATUS (mVolt thermal-limits readout)); --nvml/--nvapi filter to the legacy single-backend flat arrays")
                },
            ),
            (Command::GetTempSim, CommandSpec::new("get-temp-sim", Group::Thermal, "Read the temperature-simulation state (GetThermalSimulationMode; Secured-Overrides 'Temp faking allowed' gated)")),
            (
                Command::GetThermalChannels,
                CommandSpec {
                    formatter: Some(output::format_thermal_channels),
                    ..CommandSpec::new("get-thermal-channels", Group::Thermal, "Read the FULL ThermChannel map (the research-detail view; get-status only surfaces the classified primaries): populated channel metadata (type/offset_sw/offset_hw/scaling/range) + the primary channel per thermal type (GPU_AVG/hotspot/board/VRAM/PWR_SUPPLY) joined with live temperatures (0x0BC8163D + 0x65FE3AAD, 8.8 fixed point; hotspot=idx1, VRAM=idx2 on RTX50 / 7 on RTX40 / 9 on older), plus the temperature-sim input state in the `inputs` section (ThermChannel CONTROL 0xa933ce98 v3, the writable half of the mVolt+ 'Thermal inputs' lane: per settable channel 0..5 the applied flag + simulated reading; write with set-thermal-channel-override, restore with reset-thermal-channel-override)")
                },
            ),
            (
                Command::GetThrottleReasons,
                CommandSpec {
                    adapters: &NVML_ONLY,
                    formatter: Some(output::format_throttle_reasons_output),
                    ..CommandSpec::new("get-throttle-reasons", Group::Info, "Read NVML throttle reasons")
                },
            ),
            (Command::GetUuid, CommandSpec::new("get-uuid", Group::Info, "Read GPU UUID")),
            (
                Command::GetVbios,
                CommandSpec {
                    options: Box::leak(Box::new(["out", "dump", "verbose", "input"])),
                    formatter: Some(output::format_maxwell_vftable_output),
                    ..CommandSpec::new("get-vbios", Group::Info, "Read and decode a VBIOS image. -i/--input <file> parses a local ROM dump OFFLINE (no GPU/NvAPI needed — works on Linux); without it the live image is read via NvAPI_GPU_GetVbiosImage (0xFC13EE11, escape 0x0700003E) on Windows, or the pci-sysfs ROM (root) on Linux. Live: --out <file> writes the raw image; --dump prints the full BIT token table + Fermi-model raw blocks. Both modes: --verbose runs the full detail decoder — Pascal+ Virtual P-State ladder + profiles + footers, Maxwell/Kepler GPU Boost 2.0 ladder (BIT 'P'+0x34), power/thermal/fan tables, DCB display map + pointer subtables (I2C PMGR ports/GPIO named lines/EXTDEV devices/CONN), BIT 'P' v2 power budget/sense/base-clock, BIT token directory with 'M'/'I'/'C'/'d' tables, memory tables, falcon ucode inventory + FWSEC DMEM interface/FRTS mapper, board identity, plus the structural layer (PCIR/EFI header details) (PCI/NPDS image chain, per-family power policy/channels, rail/VFE voltage limits, clock ranges, fan tables; GB20x SHA384 object-directory integrity and override profiles). --verbose merges the retired --enable-detail-parser / --maxwell-vftable-decode")
                },
            ),
            (
                Command::GetVbiosOverride,
                CommandSpec {
                    options: Box::leak(Box::new(["all", "dump-dir"])),
                    ..CommandSpec::new("get-vbios-override", Group::Info, "Read the vix-loader lane: the `vbios` REG_BINARY override value AND the `romOverride00..` fragment chain in each display adapter's driver key (Class\\{4d36e968-...}\\NNNN, SetupDi enumeration — read-only, no admin needed). Reports vbios presence/size/prefix plus every decoded fragment (offset/len/data + live-image diff) per adapter; these are the registry surfaces the driver consumes at init (616.56+) instead of the on-flash image. --dump-dir DIR additionally writes the raw bytes per adapter (`vbios.bin`, `session-vbios.bin`, `romOverride-NN.bin`, `manifest.json` with SHA256 + PCIR/NPDS image checksums) for byte-level diffing with diff-vbios. Companion of set/reset-vbios-override")
                },
            ),
            (
                Command::GetVbiosPayloadStatus,
                CommandSpec {
                    ..CommandSpec::new("get-vbios-payload-status", Group::Power, "Linux B′ lane: read-only reconciliation of the GSP vBIOS override state — driver version + kernel, whether the loaded nvidia module carries the vbios_override_per_gpu marker (the patch judge), per-GPU /proc+/sys identity, the nvoc modprobe conf entries (mode=2/size/image), the installed payload files with SHA256, the kernel log's vbios_override lines (staged/rejected) and an nvidia-smi power-limit summary (recovered with valid power.*_limit fields when the core status query returned none). Meta command: JSON is the raw status object (not the per-GPU Execution envelope). Companion of set/reset-vbios-payload and build-vbios-module")
                },
            ),
            (
                Command::GetVfeTables,
                CommandSpec {
                    arity: (0, 0),
                    ..CommandSpec::new("get-vfe-tables", Group::Voltage, "Read the full PerfVFE surface (the mVolt+ 'BIOS override' lane): variable directory (0xB9DA41D6) + variable control (0x5D387298) + equation directory (0x8D49471C) + equation control (0x4C75C9FE). Var entries are the policy variables the driver consumes (voltage walls REL/OP/OV/VMIN, power/current limits, offset ranges, Speedo calibrations); the writable surface maps 1:1 onto set-vfe-var indexes")
                },
            ),
            (
                Command::GetVoltRailInfo,
                CommandSpec {
                    options: Box::leak(Box::new(["verbose"])),
                    ..CommandSpec::new("get-volt-rail-info", Group::Voltage, "Read private VoltRails family: rail mask + per-rail offsets + live voltages (melonVolt path) + VRM device voltage windows (0xA38ACF9D). --verbose adds each rail descriptor's raw 48-dword array (undecoded fields, cross-GPU comparison)")
                },
            ),
            (
                Command::List,
                CommandSpec {
                    arity: (0, 1),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                        "arg_group",
                        "GROUP",
                        "Optional group filter: info, power, thermal, fan, clock, voltage, vfp, perf, or scanner",
                    )])),
                    ..CommandSpec::new(
                        "list",
                        Group::Info,
                        "List all commands grouped by family (optionally filtered to one group). Meta command: JSON output is the raw {groups:[...]} object (not the per-GPU {backend,function,ok,results} envelope)",
                    )
                },
            ),
            (
                Command::NvapiAudit,
                CommandSpec {
                    options: Box::leak(Box::new(["out-dir", "tag", "timeout", "only-family", "list", "compare", "no-xid-check", "skip-identity"])),
                    ..CommandSpec::new(
                        "nvapi-audit",
                        Group::Info,
                        "Deterministic, read-only NVAPI compatibility audit for one GPU generation: runs the hard-whitelisted catalog of read-only nvoc-cli probes (63 probes across info/meta/power/clock/vfp/thermal-fan/voltage/perf; all 88 mutating commands are catalogued but never executed), guards every step with Linux kernel-log reset/fault markers or Windows Event Log nvlddmkm TDR/FECS events and nvidia-smi health checks, strips all NVOC_* env overrides from child processes, and writes JSON + Markdown summary tables per GPU generation. Safe meta command: no GPU target discovery, ignores --nvapi/--nvml; -g/--gpu selects the NVAPI GPU id (default 0xF0100). Options: --out-dir DIR (default ./nvapi-compat-audit), --tag TAG, --timeout SECS (default 30, > 0), repeatable --only-family FAMILY, --list (catalog only), --compare BASELINE_JSON, --no-xid-check, --skip-identity. Exit codes: 0 completed, 2 usage/baseline error, 3 ABORTED_XID, 4 GPU unhealthy/requires reset, 5 preflight/fault-guard failure",
                    )
                },
            ),
            (
                Command::OemOcScanner,
                CommandSpec {
                    options: Box::leak(Box::new(["start", "stop", "revert", "status", "background-on", "background-off", "incomplete"])),
                    ..CommandSpec::new("oem-oc-scanner", Group::Scanner, "Control NVIDIA's driver-side (OEM) OC Scanner: --start (driver scans in background and applies V/F offsets itself), --stop, --revert (restore pre-scan curve); drivers >= 455.00; no console progress output")
                },
            ),
            (
                Command::ProfileApply,
                CommandSpec {
                    arity: (1, 1),
                    options: Box::leak(Box::new(["dry-run", "no-verify", "no-rollback", "rebase", "profile-root"])),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_name",
                    "NAME",
                    "Profile slot to apply",
                )])),
                    ..CommandSpec::new("profile-apply", Group::Profile, "Apply a saved profile to every selected GPU (default: all; narrow with --gpu): per GPU identity check -> plan -> backup-last.json -> write -> read-back verify -> rollback on failure; --dry-run prints the plan only")
                },
            ),
            (
                Command::ProfileCaptureStock,
                CommandSpec {
                    options: Box::leak(Box::new(["note", "profile-root"])),
                    ..CommandSpec::new("profile-capture-stock", Group::Profile, "Snapshot the CURRENT settings as each selected GPU's stock.json reference (run at stock for a meaningful baseline)")
                },
            ),
            (
                Command::ProfileCopy,
                CommandSpec {
                    options: Box::leak(Box::new(["profile-root"])),
                    arity: (2, 2),
                    positionals: Box::leak(Box::new([
                    PositionalArg::free("arg_source", "SOURCE", "Existing profile name"),
                    PositionalArg::free("arg_new_name", "NEW_NAME", "Copy target name"),
                ])),
                    ..CommandSpec::new("profile-copy", Group::Profile, "Copy a profile slot under a new name")
                },
            ),
            (
                Command::ProfileDelete,
                CommandSpec {
                    options: Box::leak(Box::new(["profile-root"])),
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_name",
                    "NAME",
                    "Profile slot to delete",
                )])),
                    ..CommandSpec::new("profile-delete", Group::Profile, "Delete a profile slot (clears the active marker if it pointed at it)")
                },
            ),
            (
                Command::ProfileDiff,
                CommandSpec {
                    options: Box::leak(Box::new(["profile-root"])),
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_name",
                    "NAME",
                    "Profile slot to compare",
                )])),
                    ..CommandSpec::new("profile-diff", Group::Profile, "Compare a profile's captured domains against the live driver state (per-domain in-sync / drift)")
                },
            ),
            (
                Command::ProfileExport,
                CommandSpec {
                    options: Box::leak(Box::new(["out", "profile-root", "purpose"])),
                    ..CommandSpec::new("profile-export", Group::Profile, "Export every selected GPU's profile slots (all, or the named ones) into one portable .nvocprofile.json package; default output ./nvoc-profiles.nvocprofile.json")
                },
            ),
            (
                Command::ProfileImport,
                CommandSpec {
                    options: Box::leak(Box::new(["on-conflict", "dry-run", "profile-root"])),
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_file",
                    "FILE",
                    "Package file to import (*.nvocprofile.json)",
                )])),
                    ..CommandSpec::new("profile-import", Group::Profile, "Import a portable profile package into the store (slots stay bound to their captured GPU identity); --on-conflict skip|overwrite|rename")
                },
            ),
            (
                Command::ProfileList,
                CommandSpec {
                    options: Box::leak(Box::new(["profile-root"])),
                    ..CommandSpec::new("profile-list", Group::Profile, "List each selected GPU's saved profile slots plus stock/backup/active markers")
                },
            ),
            (
                Command::ProfileRename,
                CommandSpec {
                    options: Box::leak(Box::new(["profile-root"])),
                    arity: (2, 2),
                    positionals: Box::leak(Box::new([
                    PositionalArg::free("arg_old_name", "OLD_NAME", "Existing profile name"),
                    PositionalArg::free("arg_new_name", "NEW_NAME", "New profile name"),
                ])),
                    ..CommandSpec::new("profile-rename", Group::Profile, "Rename a profile slot (keeps the active marker pointing at it)")
                },
            ),
            (
                Command::ProfileRestoreLast,
                CommandSpec {
                    options: Box::leak(Box::new(["profile-root"])),
                    ..CommandSpec::new("profile-restore-last", Group::Profile, "Replay backup-last.json: restore the pre-apply settings snapshot (values the snapshot lacks are reported, never silently skipped)")
                },
            ),
            (
                Command::ProfileSave,
                CommandSpec {
                    options: Box::leak(Box::new(["domains", "note", "profile-root"])),
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_name",
                    "NAME",
                    "Profile slot name to create/overwrite",
                )])),
                    ..CommandSpec::new("profile-save", Group::Profile, "Capture the live overclocking state of every selected GPU (default: all; narrow with --gpu) into a named slot per GPU (default domains: clock-offsets, clk-domain-offsets, private-vf-offsets, public-vftable, voltage, volt-rails, power, thermal, fan, toprels-ratios, vfp-locks; --domains narrows)")
                },
            ),
            (
                Command::ProfileShow,
                CommandSpec {
                    options: Box::leak(Box::new(["profile-root"])),
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_name",
                    "NAME",
                    "Profile slot to display",
                )])),
                    ..CommandSpec::new("profile-show", Group::Profile, "Print one profile slot's full JSON document")
                },
            ),
            (
                Command::ResetAutoboostStatus,
                CommandSpec {
                    adapters: &NVML_ONLY,
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::finite(
                    "arg_enabled",
                    "ENABLED",
                    "Whether auto-boost is enabled",
                    PositionalValueKind::Bool,
                )])),
                    ..CommandSpec::new("reset-autoboost-status", Group::Perf, "Set NVML default auto-boost state")
                },
            ),
            (
                Command::ResetFanCurveCmd,
                CommandSpec {
                    options: Box::leak(Box::new(["curve"])),
                    ..CommandSpec::new("reset-fan-curve", Group::Fan, "Reset one fan-curve slot to factory (Private FanPolicy path 0x2B2A2A45; works where restore-fan/cooler-settings is NOT_SUPPORTED, e.g. desktop 3060/2070)")
                },
            ),
            (
                Command::ResetFanSpeed,
                CommandSpec {
                    adapters: &BOTH_BACKENDS,
                    options: Box::leak(Box::new(["fan", "cooler", "rpm"])),
                    ..CommandSpec::new("reset-fan-speed", Group::Fan, "Restore fan/cooler control: default clears the NVAPI cooler level override (control-block bit0 — the only reset that unpins modern cards) / NVML fan to default; --rpm (NVAPI-only) instead disables fan-speed simulation and clears the enable bit (--cooler N picks one cooler)")
                },
            ),
            (
                Command::ResetFreqLock,
                CommandSpec {
                    adapters: &BOTH_BACKENDS,
                    options: Box::leak(Box::new(["domain"])),
                    ..CommandSpec::new("reset-freq-lock", Group::Clock, "Reset core or memory locked clocks")
                },
            ),
            (
                Command::ResetLegacyApplicationFreqLock,
                CommandSpec {
                    adapters: &NVML_ONLY,
                    ..CommandSpec::new("reset-legacy-application-freq-lock", Group::Clock, "Reset NVML application clocks")
                },
            ),
            (Command::ResetLegacyGpcRailOvervoltLimit, CommandSpec::new("reset-legacy-gpc-rail-overvolt-limit", Group::Voltage, "Reset NVAPI P-State base voltages")),
            (Command::ResetGpuClock, CommandSpec::new("reset-perf-freq-caps", Group::Perf, "Clear the GPU frequency perf-cap (PerfLimitsSetStatus, enable=0 on both entries;)")),
            (
                Command::ResetPowerLimit,
                CommandSpec {
                    options: Box::leak(Box::new(["policy-index"])),
                    ..CommandSpec::new("reset-power-limit", Group::Power, "Reset NVAPI TGP to rated/default (mobile)")
                },
            ),
            (Command::ResetPrivateForcedPstateLockUser, CommandSpec::new("reset-private-forced-pstate-lock-user", Group::Clock, "Release a force-locked pstate via SetForcePstate(pstate=16, set_type=0) — pstate=16 is the bitmask=0 sentinel (GetForcePstate returns 16 when no force active). IDA-verified as the most likely release path.")),
            (
                Command::ResetPrivateFreqDomainGlobalOffset,
                CommandSpec {
                    options: Box::leak(Box::new(["domain", "slot", "freq", "volt"])),
                    ..CommandSpec::new("reset-private-freq-domain-global-offset", Group::Vfp, "Reset private clock-domain global offsets to stock (offset 0) through the same ClkDomains WRITE path as set-private-freq-domain-global-offset; default resets EVERY controllable domain x both runtime-resolved plane slots (xOCD map: type 0x0F → freq=VALUES[2]/volt=VALUES[4], legacy → 0/1; the privateId==0 variant is reported as an ambiguity, not auto-detected), --domain/--slot narrow the scope (--freq/--volt alias the frequency/voltage planes resolved per runtime record type; explicit --slot N is a raw dword); domains the driver refuses (e.g. the unattributed bit 6) are reported as warnings and the reset continues; RAW record channel — offset 0 goes to the domains named and no net re-parking follows, so a domain the driver's table attaches to one of them is dragged along, not held (get-private-vftable fabric_relations)")
                },
            ),
            (
                Command::ResetPrivateVftableOffset,
                CommandSpec {
                    arity: (1, 1),
                    options: Box::leak(Box::new(["domain", "mode", "freq", "volt", "slot", "unsafe"])),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_bank",
                    "BANK",
                    "Bank to reset: 0 = V/F curve points (clears mode-0 kHz offsets written via set-vfp-point/range-private default/--freq-mode), 1 = pstate-class records; --domain gpc|xbar|msd|sys|pwr_uproc|disp|mem|gpc_pre_oc|gpc_oc restricts the reset to that domain's segments (bank 0 only; canonical ClkVfDomainHint vocabulary — legacy 'host' is rejected rather than aliasing msd); --freq/--volt (or --mode freq|raw, --slot 0/1) pick ONE plane: freq = mode-0 kHz offsets, volt = mode-1 raw values. Default: without --domain the whole bank resets BOTH planes; WITH --domain and no selector only mode-0 frequency is cleared (pass --volt/--mode raw/--slot 1 to clear mode-1 raw values)",
                )])),
                    ..CommandSpec::new("reset-private-vftable-offset", Group::Vfp, "Reset private V/F-POINTS overrides (clear freq/raw offsets the public/pstate20 reset paths cannot reach; --freq/--volt --mode freq|raw --slot 0/1 are equivalent plane selectors). Default plane scope: the whole-bank path (no --domain) clears BOTH planes, while the --domain path without a selector clears mode-0 frequency only. On server Pascal dual-plane cards the default/--freq reset is ORDERED (plane B to 0 first, then plane A - index-order resets are lethal there); --unsafe restores the legacy paths)")
                },
            ),
            (
                Command::ResetPstateGlobalFreqOffset,
                CommandSpec {
                    options: Box::leak(Box::new(["domain"])),
                    ..CommandSpec::new("reset-pstate-global-freq-offset", Group::Clock, "Reset NVAPI P-State clock offsets (all touched pstate/domain pairs by default; --domain filters to one clock domain)")
                },
            ),
                        (Command::ResetPStateLock, CommandSpec::new("reset-pstate-lock", Group::Clock, "Clear all native NVAPI P-State locks")),
            (Command::ResetPublicGpcRailVoltBoost, CommandSpec::new("reset-public-gpc-rail-volt-boost", Group::Voltage, "Reset NVAPI voltage boost percent")),
            (Command::ResetPublicTgpPercent, CommandSpec::new("reset-public-tgp-percent", Group::Power, "Reset NVAPI power limits")),
            (Command::ResetPublicVftableGpcLock, CommandSpec::new("reset-public-vftable-gpc-lock", Group::Vfp, "Reset NVAPI VFP lock")),
            (
                Command::ResetPublicVftableOffset,
                CommandSpec {
                    options: Box::leak(Box::new(["domain"])),
                    ..CommandSpec::new("reset-public-vftable-offset", Group::Vfp, "Reset NVAPI VFP deltas")
                },
            ),
            (
                Command::ResetSubdomainFreqRatio,
                CommandSpec {
                    adapters: &BOTH_BACKENDS,
                    options: Box::leak(Box::new(["src", "dst", "index", "force"])),
                    ..CommandSpec::new("reset-subdomain-freq-ratio", Group::Clock, "Restore the addressed TopRels relation ratio to the DRIVER-REPORTED default (GetInfo payload — 0xE660 = 0.90 on Blackwell GPC:XBAR). --src/--dst (default GPC=0 -> XBAR=1) or --index address the relation; an un-enabled ratio arm (live control record = 0) is refused unless --force")
                },
            ),
            (
                Command::ResetTempLimit,
                CommandSpec {
                    options: Box::leak(Box::new(["slot"])),
                    ..CommandSpec::new("reset-temp-limit", Group::Thermal, "Reset thermal limits — --slot N restores that thermal-policy slot's throttle curve to stock (re-derives [c+1,c,c-1,c-3] from the live temp-limit readback; companion of set-temp-limit --nvapi --slot); without --slot resets the documented NVAPI sensor limits")
                },
            ),
            (Command::ResetTempSim, CommandSpec::new("reset-temp-sim", Group::Thermal, "Disable temperature simulation and restore the real sensor reading")),
            (
                Command::ResetThermalInputs,
                CommandSpec {
                    options: Box::leak(Box::new(["channel"])),
                    ..CommandSpec::new("reset-thermal-channel-override", Group::Thermal, "Restore temperature-sim inputs to 'follow the real sensor' (applied=0 + value=0): default clears all six settable channels (0..5); --channel N clears one. Companion of set-thermal-channel-override")
                },
            ),
            (
                Command::ResetVbiosOverride,
                CommandSpec {
                    ..CommandSpec::new("reset-vbios-override", Group::Power, "Delete the `vbios` registry override AND the entire `romOverride00..` fragment chain (vix-loader / mVolt lanes) from every NVIDIA display adapter's driver key — the driver falls back to the on-flash VBIOS at the next init (restart Windows / re-enable the GPU). Admin required for the delete (a failed delete now errors instead of reporting 'cleared: no'). Reports, per adapter, whether a `vbios` value and how many romOverride fragments were present and how many were cleared (a chain-only override counts as present). GPU-INDEPENDENT (pure SetupDi + registry, never touches NVAPI): works when the GPU is dead with code 43 from a rejected override — this is the recovery entry point. Idempotent: no override present is a success")
                },
            ),
            (
                Command::ResetVbiosPayload,
                CommandSpec {
                    options: Box::leak(Box::new(["device", "mode", "dry-run"])),
                    ..CommandSpec::new("reset-vbios-payload", Group::Power, "Linux B′ lane: remove the GSP vBIOS override — deletes /etc/modprobe.d/nvoc-vbios.conf (nvoc-owned) and the installed payload(s) under /lib/firmware/nvidia/nvoc/, then reloads the modules (--mode reload, default) or hot-unbinds/bind one GPU (--mode hot --device BDF) or only removes files (--mode none; takes effect at the next driver load). The GSP falls back to the on-flash VBIOS automatically when no payload is staged; --device BDF clears just that card's conf entry (single-GPU conf removal deletes the whole file). Recovery entry point when a rejected payload leaves the card on stock anyway")
                },
            ),
            (
                Command::ResetVoltRailLimit,
                CommandSpec {
                    arity: (1, 1),
                    options: Box::leak(Box::new(["expect-type", "slot"])),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                        "arg_rail_bit",
                        "RAIL_BIT",
                        "Volt-rail bit index from get-volt-rail-info (e.g. 0 for the single rail on a 4060 laptop, 1 for 5090 MSVDD)",
                    )])),
                    ..CommandSpec::new("reset-volt-rail-limit", Group::Voltage, "Zero melonVolt payload slots back to stock (offsets are deltas from the driver baseline — 0 = factory). Default resets all six payload slots 0..5 (uV offset, VBIOS wall offset, VRM max wall offset, VMIN/min-hold offset, plus firmware-opaque slots 4/5; slot 2/3 semantics P100/582.41-pinned); --slot N (0..5) resets only that slot. Post-reset VRM wall / Min Hold echoed for verification")
                },
            ),
            (
                Command::RestartDisplayDriver,
                CommandSpec {
                    options: Box::leak(Box::new(["force"])),
                    ..CommandSpec::new("restart-display-driver", Group::Info, "Restart the display driver (0xB4B26B65); legacy apply-OC trigger. GLOBAL no-handle API — runs exactly once per invocation (never fanned out per GPU). Disruptive display restart: requires --force; Linux reports NotSupported/NoImplementation")
                },
            ),
            (
                Command::SetAutoboostStatus,
                CommandSpec {
                    adapters: &NVML_ONLY,
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::finite(
                    "arg_enabled",
                    "ENABLED",
                    "Whether auto-boost is enabled",
                    PositionalValueKind::Bool,
                )])),
                    ..CommandSpec::new("set-autoboost-status", Group::Perf, "Set NVML auto-boost state")
                },
            ),
            (
                Command::SetAutoboostSupport,
                CommandSpec {
                    adapters: &NVML_ONLY,
                    arity: (2, 2),
                    positionals: Box::leak(Box::new([PositionalArg::finite(
                        "arg_api",
                        "API",
                        "NVML API to restrict",
                        PositionalValueKind::ApiRestrictionApi,
                    ),
                    PositionalArg::finite(
                        "arg_restriction_state",
                        "STATE",
                        "Restriction state",
                        PositionalValueKind::ApiRestrictionState,
                    )])),
                    ..CommandSpec::new("set-autoboost-support", Group::Perf, "Set NVML API restriction state")
                },
            ),
            (
                Command::SetBatteryBoost2Status,
                CommandSpec {
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_state",
                    "ENABLE",
                    "1=enable, 0=disable",
                )])),
                    ..CommandSpec::new("set-batteryboost2-status", Group::Power, "Battery Boost 2.0 enable/disable (0xD27D0629); mobile-only; 1=enable 0=disable")
                },
            ),
            (
                Command::SetCoreVoltageControl,
                CommandSpec {
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::hyphen(
                    "arg_value",
                    "VALUE",
                    "Raw control word to write (units uncalibrated — read with get-core-voltage-control first)",
                )])),
                    ..CommandSpec::new("set-core-voltage-control", Group::Voltage, "Set the core-voltage control (0xDC2BD4A6, escape 0x07000044; admin; distinct from volt-rail paths)")
                },
            ),
            (
                Command::SetDNotifier,
                CommandSpec {
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_dnotifier_level",
                    "LEVEL",
                    "D-Notifier level 1-5 (D1=Unlimited .. D5=lowest cap)",
                )])),
                    ..CommandSpec::new("set-dnotifier", Group::Power, "Set NVAPI D-Notifier limit level (D1-D5; shares the TGP power-policy table)")
                },
            ),
            (
                Command::SetEccConfiguration,
                CommandSpec {
                    arity: (1, 1),
                    options: Box::leak(Box::new(["immediate"])),
                    positionals: Box::leak(Box::new([PositionalArg::finite(
                    "arg_enabled",
                    "ENABLED",
                    "Whether to enable ECC memory (on/off, yes/no, 1/0)",
                    PositionalValueKind::Bool,
                )])),
                    ..CommandSpec::new("set-ecc-configuration", Group::Info, "Set NVAPI ECC memory configuration (NvAPI_GPU_SetECCConfiguration 0x1CF639D9): persists in non-volatile memory — default defers to the next reboot, --immediate applies now (whether Immediate mode is supported is hardware-dependent, see get-status Ecc). Post-SET readback (enabled / factory default) comes from GetECCConfigurationInfo. GeForce consumer GPUs typically return NotSupported")
                },
            ),
            (
                Command::SetEdid,
                CommandSpec {
                    arity: (2, 2),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                        "arg_display_id",
                        "DISPLAY_ID",
                        "NVAPI display ID as hex, for example 0x00010001",
                    ),
                    PositionalArg::free(
                        "arg_edid_hex",
                        "EDID_HEX",
                        "EDID bytes as an even-length hex string",
                    )])),
                    ..CommandSpec::new("set-edid", Group::Info, "Set display EDID through NVAPI")
                },
            ),
            (
                Command::SetFanCurve,
                CommandSpec {
                    arity: (2, 2),
                    options: Box::leak(Box::new(["activate"])),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                        "arg_curve",
                        "CURVE",
                        "Fan-curve slot index (0-3, driver count reports available slots)",
                    ),
                    PositionalArg::free(
                        "arg_points",
                        "POINTS",
                        "Three monotonic points temp:rpm, e.g. 40:800,60:1200,75:1800",
                    )])),
                    ..CommandSpec::new("set-fan-curve", Group::Fan, "Write one fan-curve slot (RMW: --curve idx --points ...). The written slot only drives the fan while the cooler policy is TemperatureContinuous (8) — check get-fan-info --nvapi control_policy. --activate is refused for safety: the NDA control block has no policy enum and a TemperatureContinuous+level-0 write would pin 0% duty rather than enabling curve mode; select the SW curve policy with the driver/OEM tool after writing the slot")
                },
            ),
            (
                Command::SetFanSpeed,
                CommandSpec {
                    adapters: &BOTH_BACKENDS,
                    arity: (1, 1),
                    options: Box::leak(Box::new(["fan", "policy", "cooler", "percent", "rpm"])),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_fan_value",
                    "VALUE",
                    "Fan speed value: --percent (default) = percentage 0-100; --rpm = physical RPM (NVAPI-only, clamped to cooler [min, max] from get-fan-info --nvapi)",
                )])),
                    ..CommandSpec::new("set-fan-speed", Group::Fan, "Set fan speed: --percent (default) sets cooler level in percent (NVAPI SetCoolerLevels / NVML set_fan_speed); --rpm sets physical RPM via private FanCoolerSetControl (NVAPI-only)")
                },
            ),
            (
                Command::SetFanstopStatus,
                CommandSpec {
                    arity: (1, 1),
                    options: Box::leak(Box::new(["curve"])),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_state",
                    "STATE",
                    "on = allow the fan to stop at idle (zero-RPM), off = always spin",
                )])),
                    ..CommandSpec::new("set-fanstop-status", Group::Fan, "Toggle fan stop / zero-RPM for a curve slot (FanArbiterSet NDA 0x44CD3014): on | off")
                },
            ),
            (
                Command::SetFramerateLimit,
                CommandSpec {
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                        "arg_fps",
                        "FPS|off",
                        "FPS cap (e.g. 60, 165) or 'off' to delete the setting",
                    )])),
                    options: Box::leak(Box::new(["force"])),
                    ..CommandSpec::new("set-framerate-limit", Group::Perf, "Write the global driver Frame Rate Limiter (DRS SetSetting + SaveSettings, value fps|0xF0000000; 'off' deletes the setting). Persists in the driver profile registry and survives reboot — --force required. Takes effect on new 3D contexts")
                },
            ),
            (
                Command::SetFreqLock,
                CommandSpec {
                    adapters: &BOTH_BACKENDS,
                    arity: (2, 2),
                    options: Box::leak(Box::new(["domain"])),
                    positionals: Box::leak(Box::new([PositionalArg::free("arg_min_mhz", "MIN_MHZ", "Minimum clock in MHz"),
                    PositionalArg::free("arg_max_mhz", "MAX_MHZ", "Maximum clock in MHz")])),
                    ..CommandSpec::new("set-freq-lock", Group::Clock, "Lock core or memory clocks to a MHz range")
                },
            ),
            (
                Command::SetGpcVoltLock,
                CommandSpec {
                    arity: (1, 1),
                    options: Box::leak(Box::new(["feedback"])),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_voltage_target",
                    "TARGET",
                    "VFP point index or voltage, for example 42, 900mV, or 900000uV",
                )])),
                    ..CommandSpec::new("set-gpc-volt-lock", Group::Voltage, "Lock VFP by point or voltage")
                },
            ),
            (
                Command::SetI2c,
                CommandSpec {
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                        "arg_bytes",
                        "BYTES",
                        "Hex bytes to write, e.g. 0xA5,00 or a5 00",
                    )])),
                    options: Box::leak(Box::new(["port", "address", "register", "speed", "ddc", "display-mask", "force"])),
                    ..CommandSpec::new("set-i2c", Group::Info, "Write raw bytes to an I2C slave on the card's I2C bus (NVAPI I2CWrite). CARD-LEVEL HARDWARE WRITE — VRM controllers and EEPROMs live on these buses; wrong bytes can brick a board. --force required. Same port/address/register/speed/ddc/display-mask options as get-i2c (port 0-2 auto-map to DDC mask bits; 0F-style bare hex accepted)")
                },
            ),
            (
                Command::SetLegacyApplicationFreqLock,
                CommandSpec {
                    adapters: &NVML_ONLY,
                    arity: (2, 2),
                    positionals: Box::leak(Box::new([PositionalArg::free("arg_memory_mhz", "MEMORY_MHZ", "Memory clock in MHz"),
                    PositionalArg::free("arg_graphics_mhz", "GRAPHICS_MHZ", "Graphics clock in MHz")])),
                    ..CommandSpec::new("set-legacy-application-freq-lock", Group::Clock, "Set NVML application clocks in MHz")
                },
            ),
            (
                Command::SetLegacyFreq,
                CommandSpec {
                    arity: (1, 1),
                    options: Box::leak(Box::new(["domain"])),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_mhz",
                    "MHZ",
                    "Absolute clock in MHz for --domain core (default) or mem; the other clock is left untouched (passed as 0 to the legacy SetClocks call)",
                )])),
                    ..CommandSpec::new("set-legacy-freq", Group::Clock, "Set an absolute clock for legacy (Kepler) GPUs in MHz: --domain core (default) or mem picks which clock the value targets")
                },
            ),
            (
                Command::SetLegacyGpcRailOvervoltLimit,
                CommandSpec {
                    arity: (1, 1),
                    options: Box::leak(Box::new(["pstate"])),
                    positionals: Box::leak(Box::new([PositionalArg::hyphen(
                    "arg_delta_uv",
                    "DELTA_UV",
                    "Base voltage delta in microvolts, for example 100000 or -25000uV",
                )])),
                    ..CommandSpec::new("set-legacy-gpc-rail-overvolt-limit", Group::Voltage, "Set NVAPI P-State base voltage delta in microvolts")
                },
            ),
            (
                Command::SetOverclockedPstates,
                CommandSpec {
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::finite(
                        "arg_enable",
                        "ENABLE",
                        "Whether to unlock the overclocked-pstate range (on/off, yes/no, 1/0)",
                        PositionalValueKind::Bool,
                    )])),
                    ..CommandSpec::new("set-overclocked-pstates", Group::Clock, "Toggle the overclocked-pstate unlock (EnableOverclockedPstates 0xB23B70EE): 1 opens the extended/OC pstate range before a set-pstate-global-freq-offset --nvapi delta write, 0 restores")
                },
            ),
            (
                Command::SetOvervoltUv,
                CommandSpec {
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::hyphen(
                    "arg_delta_uv",
                    "DELTA_UV",
                    "Global over-voltage offset in microvolts (PSTATES20 V2 OV array; HYDRA NvApiSetOverVoltageOffset path)",
                )])),
                    ..CommandSpec::new("set-overvolt-uv", Group::Voltage, "Set global NVAPI over-voltage offset in microvolts (PSTATES20 V2 OV array)")
                },
            ),
            (
                Command::SetGpuClock,
                CommandSpec {
                    arity: (1, 1),
                    options: Box::leak(Box::new(["min"])),
                    positionals: Box::leak(Box::new([PositionalArg::hyphen(
                    "arg_max_mhz",
                    "MAX_MHZ",
                    "Perf max-frequency cap in MHz (e.g. 300). --min sets the min-frequency cap (defaults to MAX_MHZ); both are clamped by the driver. Distinct from a clock offset or P-state lock; use reset-perf-freq-caps to clear",
                )])),
                    ..CommandSpec::new("set-perf-freq-caps", Group::Perf, "Set the GPU frequency perf-cap in MHz (PerfLimitsSetStatus; clamp perf max/min freq; --min for the lower bound, default both bounds equal). Use reset-perf-freq-caps to clear")
                },
            ),
            (
                Command::SetPmgrArbiter,
                CommandSpec {
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::hyphen(
                    "arg_values",
                    "CSV",
                    "Exactly 11 comma-separated dwords (get-pmgr-arbiter output order)",
                )])),
                    ..CommandSpec::new("set-pmgr-arbiter", Group::Perf, "Set the PMGR voltage-request arbiter values (0x9C4BB8D0; admin; GET-patch-SET RMW recommended)")
                },
            ),
            (
                Command::SetPowerCommand,
                CommandSpec {
                    arity: (1, 1),
                    options: Box::leak(Box::new(["channel", "command", "force", "kmd", "pmxdrvpath"])),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_value",
                    "VALUE",
                    "Raw cell value; a bare number is watts (×1000 = the mW driver unit), a `mw` suffix is the raw integer. 0 and 0xFFFFFFFF are rejected (unset sentinels)",
                )])),
                    formatter: Some(output::format_set_power_command),
                    ..CommandSpec::new("set-power-command", Group::Power, "Write one ExtendedLimits power-command lease cell (NDA 0x17695269 SET, packet stamp v1|1320; xOCD 2.0 SetPowerCommand) — distinct from set-pwr-cur-limit (0x8B3E7343/0xAFFC2279). --command request (0xFE, default; the writable request/lease, live unit mW) | observed (0xF8, readback-only); --channel 0..31 (default 0); --force bypasses the safety envelope (board default × 2, floor 1 W; no anchor = refuse). ECHO-LAYER ONLY (P100 load-proven 2026-10-06): GET/NVML/nvidia-smi read back the new value but load-time enforcement stays at the legal slider window (set-pwr-cur-limit). Safety envelope on by default; no implicit restore — the printed baseline is the restore value. --kmd KERNEL PATH (HIGH RISK, admin): one-shot kernel cycle via the kmd lane (pmxdrv service register → page-walk + static layout probe → GPU-table chain walk → arm select: ROOT ARM (armed PowerRoot, mobile/board-config form) UPPER single-u32 write with readback + native tgp write (window follows UPPER) | BOARD ARM (desktop form: PowerRoot never arms, constructor finds no board-config object) live-window triplet locate of the Board control table → window-max single-u32 write with readback + GET follow verification (mirror-copy guard) + percent write (0xAD95F5ED safe path; the poisonous 0xAFFC2279 SET is never touched) → this lease write LAST (echo sync) → re-verify → service unregister). --pmxdrvpath <file> overrides the embedded pmxdrv.sys (optional; embedded by default on windows x64). The wall field is volatile (resets on reboot); absolute cap 500 W; --force required (it also bypasses the lease envelope)")
                },
            ),
            (
                Command::SetPowerControl,
                CommandSpec {
                    arity: (2, 2),
                    positionals: Box::leak(Box::new([
                        PositionalArg::free(
                            "arg_channel",
                            "CHANNEL",
                            "CONTROL row channel index from get-power-control (the sweep's `channel` key)",
                        ),
                        PositionalArg::hyphen(
                            "arg_value",
                            "VALUE",
                            "Raw driver-unit request: mW on identity-0 rows (175000 = 175 W, 2070 wall-proven), mA on identity-23 rows (NVVDD OCP); no implicit multiplication",
                        ),
                    ])),
                    ..CommandSpec::new("set-power-control", Group::Power, "Write one CONTROL big-packet row request (NDA 0xAFFC2279 SET; the V3 lane — works on pre-Ampere where the compact stamp faults, 2070 wall-proven 175000 → 175 W). Full mVolt recipe: identity {0,23} guard (mirror rows refused), SET, then 12×100ms poll for 2 consecutive matching readbacks with auto-restore on non-retention (the printed `previous_mw`/`previous_raw` is the restore anchor). set-pwr-cur-limit uses this lane first and falls back to the compact lane on 30-series+; this command pins the V3 lane for explicit writes")
                },
            ),
            (
                Command::SetPowerMode,
                CommandSpec {
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_mode",
                    "MODE",
                    "Power mode: max | balanced",
                )])),
                    formatter: Some(output::format_set_power_mode),
                    ..CommandSpec::new("set-power-mode", Group::Power, "Set NVIDIA App power mode: max | balanced (the App's Balanced/Max toggle)")
                },
            ),
            (
                Command::SetPpabStatus,
                CommandSpec {
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::finite(
                    "arg_dynamic_boost",
                    "ENABLED",
                    "Whether to enable Dynamic Boost / PPAB (on/off, yes/no, 1/0)",
                    PositionalValueKind::Bool,
                )])),
                    ..CommandSpec::new("set-ppab-status", Group::Power, "Set NVAPI PPAB / Dynamic-Boost enable (on/off)")
                },
            ),
            (
                Command::SetPrivateForcedPstateLockUser,
                CommandSpec {
                    arity: (1, 1),
                    options: Box::leak(Box::new(["set-type"])),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_pstate",
                    "PSTATE",
                    "P-State number to force (e.g. 0 for P0)",
                )])),
                    ..CommandSpec::new("set-private-forced-pstate-lock-user", Group::Clock, "Force a P-State via private SetForcePstate (0x025BFB10); set_type 0/1/2 all force-lock, none release (to unlock use reset-private-forced-pstate-lock-user)")
                },
            ),
            (
                Command::SetPrivateFreqDomainGlobalOffset,
                CommandSpec {
                    arity: (2, 2),
                    options: Box::leak(Box::new(["temporary", "slot", "freq", "volt"])),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                        "arg_domain",
                        "DOMAIN",
                        "Clock domain to offset (WRITE map): gpc/core (0), xbar (1), mem (2), sys (3), msd (5), disp (7), host (9), or a raw bit 0-31 (hub=4, bit6=unattributed)",
                    ),
                    PositionalArg::hyphen(
                        "arg_offset",
                        "OFFSET",
                        "--freq (default): signed frequency offset in MHz (one decimal allowed), for example -60, +15.5 or 0 (no-op stock write); an explicit khz/kilohertz suffix keeps the legacy unit. --volt: per-domain V/F-curve voltage addend in mV (one decimal allowed), for example +25, -12.5 or 0. Plane slots are resolved from the RUNTIME RECORD TYPE via clk_domain_field_slots() (xOCD map: type 0x0F → freq=VALUES[2]/volt=VALUES[4], legacy → freq=VALUES[0]/volt=VALUES[1]; the privateId==0 layout 0x0F → 1/3 is reported as an ambiguity and not auto-detected). --slot writes the RAW signed integer dword with NO MHz/mV conversion and is never remapped. The driver may reject or clamp; the post-SET readback is returned. Pass --temporary to restore the snapshot before returning",
                    )])),
                    ..CommandSpec::new("set-private-freq-domain-global-offset", Group::Vfp, "Write a signed offset into one clock-domain control record plane (dangerous XBar clock write; --temporary restores the snapshot; --freq/--volt = semantic frequency/voltage planes resolved from the runtime record type via clk_domain_field_slots(): 0x0F → VALUES[2]/VALUES[4], legacy → VALUES[0]/VALUES[1]; privateId==0 variant reported as ambiguity and not auto-detected; explicit --slot writes the raw dword unconverted). RAW record channel: the value lands on the domain named, and whatever the driver's own table attaches to it (get-private-vftable fabric_relations, master → slave) is dragged along by the driver — no net conversion and no re-parking here (the GUI/TUI fabric rows are the net view). Names use the record-space attribution (certified: gpc=0, xbar=1, mem=2, sys=3, msd=5, disp=7, pciegen=8, host=9; hub=4, bit6 unattributed; see get-private-freq-domain-info). Cross-generation A/B: address records by bare integer")
                },
            ),
            (
                Command::SetPstates20PrivateDelta,
                CommandSpec {
                    arity: (1, 1),
                    options: Box::leak(Box::new(["pstate", "domain", "flags"])),
                    positionals: Box::leak(Box::new([PositionalArg::hyphen(
                        "arg_delta",
                        "DELTA",
                        "Raw delta word written verbatim into the table slot. Native unit NOT live-calibrated: the public-path marshalling stores 100*delta_kHz/domainMax (i.e. percent of domain max), but the kernel-side interpretation is unverified — on P100 writes are not retained",
                    )])),
                    ..CommandSpec::new("set-private-legacy-pstates20-freq-domain-global-offset", Group::Clock, "DANGEROUS RMW of one delta in the private pstates table (SetPstates20Private 0x4C0B519A); --domain takes a domain name (gpc/xbar/m/gpc2/…) or the raw id printed by get-private-legacy-pstates20-freq-domain-info; --flags ORs bits into the byte@+4 flags word (bit1 = RM apply flag)")
                },
            ),
            (
                Command::SetPrivatePermanentPstateLockUser,
                CommandSpec {
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_level",
                    "LEVEL",
                    "Index into this GPU's real P-State list (get-pstate-native; on the 4060 Laptop: 0=P8, 1=P5, 2=P4, 3=P3, 4=P0). Admin-free; no release value — reboot clears",
                )])),
                    ..CommandSpec::new("set-private-permanent-pstate-lock-user", Group::Clock, "Admin-free pstate lock (SetPerfLevel 0x75DD3E6A, escape 0x7000040): level is an INDEX into the GPU's real available P-State list (see get-pstate-lock) — NOT a fixed P8..P0 enum and NOT the NVCP power-mode dropdown. No release value exists (only valid indices accepted); the lock survives reset-private-forced-pstate-lock-user/reset-pstate-lock and only a reboot/driver reload clears it; re-locking re-targets")
                },
            ),
            (
                Command::SetPrivateTargetTempLimit,
                CommandSpec {
                    arity: (1, 1),
                    options: Box::leak(Box::new(["policy-index"])),
                    positionals: Box::leak(Box::new([PositionalArg::hyphen(
                    "arg_celsius",
                    "CELSIUS",
                    "Target-temperature threshold in Celsius, for example 85 or 85C",
                )])),
                    ..CommandSpec::new("set-private-target-temp-limit", Group::Thermal, "Set an NVAPI target-temp (temp-limit) policy slot in Celsius for mobile sku")
                },
            ),
            (
                Command::SetPrivateVftablePointOffset,
                CommandSpec {
                    arity: (3, 3),
                    options: Box::leak(Box::new(["freq-mode", "raw", "raw-converted", "unsafe"])),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                        "arg_bank",
                        "BANK",
                        "Bank: 0 = V/F curve points, 1 = pstate-class records",
                    ),
                    PositionalArg::free(
                        "arg_index",
                        "INDEX",
                        "Point index within the bank (0-2047; use get-clk-vf-points to see which indices are present)",
                    ),
                    PositionalArg::hyphen(
                        "arg_value",
                        "VALUE",
                        "default/--freq-mode: kHz freq offset (e.g. 200000 = +200 MHz). --raw-converted: MHz target translated to a raw f-offset control value via the universal g(def) prior (effect_mhz = C(def)*(delta-D0)). --raw: raw f-offset control value verbatim",
                    )])),
                    ..CommandSpec::new("set-private-vftable-point-offset", Group::Vfp, "Write one V/F curve point via the private SetControl (dangerous V/F edit; bank 0=V/F curve, 1=pstate-class; default/--freq-mode = kHz freq offset (same as public VFP, safest; also reaches xbar/msd domains); --raw-converted = MHz target translated to a raw f-offset control value via the universal g(def) prior; --raw = write the raw f-offset control value verbatim). On server Pascal dual-plane cards the default/--freq-mode write is PAIRED (both planes, safe order) — --unsafe writes the single addressed plane only")
                },
            ),
            (
                Command::SetPrivateVftableRangeOffset,
                CommandSpec {
                    arity: (4, 4),
                    options: Box::leak(Box::new(["freq-mode", "raw", "raw-converted", "unsafe"])),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                        "arg_bank",
                        "BANK",
                        "Bank: 0 = V/F curve points, 1 = pstate-class records",
                    ),
                    PositionalArg::free("arg_start", "START", "Start point index (inclusive)"),
                    PositionalArg::free("arg_end", "END", "End point index (inclusive)"),
                    PositionalArg::hyphen(
                        "arg_delta",
                        "VALUE",
                        "default/--freq-mode: kHz freq offset applied to every point (e.g. 200000 = +200 MHz). --raw-converted: MHz target translated per-point to a raw f-offset control value via g(def) (each point gets its own C(def)/D0). --raw: raw f-offset control word applied to every point",
                    )])),
                    ..CommandSpec::new("set-private-vftable-range-offset", Group::Vfp, "Write a range of V/F curve points via the private SetControl (dangerous batch V/F edit; single RMW cycle; default/--freq-mode = same kHz freq offset on every point, --raw-converted = one MHz target translated per-point via g(def), --raw = one raw control word on every point). On server Pascal dual-plane cards the default/--freq-mode write is PAIRED (both planes, safe order) — --unsafe writes the single addressed plane only")
                },
            ),
            (
                Command::SetPstateGlobalFreqOffset,
                CommandSpec {
                    adapters: &BOTH_BACKENDS,
                    arity: (1, 1),
                    options: Box::leak(Box::new(["domain", "pstate"])),
                    positionals: Box::leak(Box::new([PositionalArg::hyphen(
                        "arg_offset_mhz",
                        "OFFSET_MHZ",
                        "Clock offset in MHz, for example -100 or 125MHz",
                    )])),
                    ..CommandSpec::new("set-pstate-global-freq-offset", Group::Clock, "Set clock offset in MHz for any clock domain")
                },
            ),
            (
                Command::SetPStateLock,
                CommandSpec {
                    arity: (1, 1),
                    options: Box::leak(Box::new(["pstate"])),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_pstate_native_pstate",
                    "PSTATE",
                    "P-State to pin (e.g. P3 or 3); also settable via --pstate",
                )])),
                    ..CommandSpec::new("set-pstate-lock", Group::Clock, "Lock the native NVAPI P-State")
                },
            ),
            (
                Command::SetPstateLockViaMemRange,
                CommandSpec {
                    adapters: &BOTH_BACKENDS,
                    arity: (1, 2),
                    positionals: Box::leak(Box::new([PositionalArg::finite(
                        "arg_first_pstate",
                        "FIRST_PSTATE",
                        "First P-State to lock",
                        PositionalValueKind::Pstate,
                    ),
                    PositionalArg::finite(
                        "arg_second_pstate",
                        "SECOND_PSTATE",
                        "Optional final P-State to lock",
                        PositionalValueKind::Pstate,
                    )])),
                    ..CommandSpec::new("set-pstate-lock-via-mem-range", Group::Clock, "Lock one NVML P-State or a contiguous range via memory freq range")
                },
            ),
            (
                Command::SetPstateRangeLock,
                CommandSpec {
                    arity: (2, 2),
                    positionals: Box::leak(Box::new([
                    PositionalArg::free("arg_low_pstate", "LOW_PSTATE", "Perf-ceiling end of the band: lowest P-State number (e.g. P2)"),
                    PositionalArg::free("arg_high_pstate", "HIGH_PSTATE", "Perf-floor end of the band: highest P-State number (e.g. P5)"),
                ])),
                    ..CommandSpec::new("set-pstate-range-lock", Group::Clock, "Lock the native NVAPI P-State to a RANGE: PstateSelect pair (ids 5/4) written with DIFFERENT pstates — the band analog of set-pstate-lock's exact pin. Self-verifies via the lock table + the locked-pstate set")
                },
            ),
            (
                Command::SetPublicGpcRailVoltBoost,
                CommandSpec {
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_boost_percent",
                    "PERCENT",
                    "Voltage boost percentage",
                )])),
                    ..CommandSpec::new("set-public-gpc-rail-volt-boost", Group::Voltage, "Set NVAPI voltage boost percent — maps the rail target wall along ceiling = StandardMax + (BoostMax−StandardMax)·% (5060 Ti/621.01 live: 100% pins the target wall at the VBIOS wall, 1020 mV; the CONSUMED voltage lane on Blackwell/621 where set-volt-rail-limit payload writes are accepted-but-dropped)")
                },
            ),
            (
                Command::SetPublicTgpPercent,
                CommandSpec {
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_power_percent",
                    "PERCENT",
                    "Power limit percentage, for example 90 or 90%",
                )])),
                    ..CommandSpec::new("set-public-tgp-percent", Group::Power, "Set NVAPI power limit in percent")
                },
            ),
            (
                Command::SetPublicVftablePointOffset,
                CommandSpec {
                    arity: (2, 2),
                    options: Box::leak(Box::new(["domain", "import-csv"])),
                    positionals: Box::leak(Box::new([PositionalArg::free("arg_point", "POINT", "VFP point index"),
                    PositionalArg::hyphen(
                        "arg_delta_mhz",
                        "DELTA_MHZ",
                        "Frequency delta in MHz, for example -30 or 15MHz",
                    )])),
                    ..CommandSpec::new("set-public-vftable-point-offset", Group::Vfp, "Set one VFP point delta in MHz; --import-csv PATH (with no positionals) applies a whole CSV curve (voltage,frequency,delta,default_frequency) instead — graphics domain sets points individually, other domains batch")
                },
            ),
            (
                Command::SetPublicVftableRangeOffset,
                CommandSpec {
                    arity: (3, 3),
                    positionals: Box::leak(Box::new([PositionalArg::free("arg_start_point", "START_POINT", "First VFP point index"),
                    PositionalArg::free("arg_end_point", "END_POINT", "Last VFP point index"),
                    PositionalArg::hyphen(
                        "arg_delta_mhz",
                        "DELTA_MHZ",
                        "Frequency delta in MHz, for example -30 or 15MHz",
                    )])),
                    ..CommandSpec::new("set-public-vftable-range-offset", Group::Vfp, "Set a VFP point range delta in MHz")
                },
            ),
            (
                Command::SetPwrCurLimit,
                CommandSpec {
                    adapters: &BOTH_BACKENDS,
                    arity: (2, 2),
                    options: Box::leak(Box::new(["policy-index", "force"])),
                    positionals: Box::leak(Box::new([
                        PositionalArg::free(
                            "arg_target",
                            "TARGET",
                            "Write target: tgp/board (the board-power / TGP policy row; `--policy-index` and `--nvml` apply here), nvvdd (core OCP) / msvdd (memory OCP), or a numeric index from get-pwr-cur-info to write any populated channel (value units then follow the row: A/mA on current channels, W/mW on board power)",
                        ),
                        PositionalArg::hyphen(
                            "arg_value",
                            "VALUE",
                            "Limit value: watts on tgp/board (one decimal allowed), amperes on OCP current channels; `ma`/`mw` suffix (case-insensitive) = raw driver integer in the row's own unit (e.g. 240 or 240000ma)",
                        ),
                    ])),
                    ..CommandSpec::new("set-pwr-cur-limit", Group::Power, "Set a power/current limit. Unified writer with the V3-first lane cascade (2026-11-16): tgp/board and nvvdd/core targets try the CONTROL big-packet lane first (NDA 0xAFFC2279, identity-0 board mW / identity-23 nvvdd-ocp mA; pre-Ampere-safe — 2070 wall-proven 175000 → 175 W) and fall back to the compact lane (v1|2636; works 30-series+, faults pre-Ampere drivers nvlddmkm 14/153) on V3 absence/failure; msvdd/numeric-index targets go straight to compact. HIGH RISK — raising an OCP ceiling disables a safety net, no confirmation gate. nvvdd/msvdd/INDEX writes any populated channel printed by get-pwr-cur-info; the compact core resolves the identity, clamps to the driver [min,max] window (plus the 1..5001 A envelope on OCP current channels), and runs the full RMW + readback + rollback recipe; the CONTROL lane runs the mVolt retention recipe (12×100ms poll, auto-restore). --policy-index/--nvml apply to the tgp/board target only (--nvml = nvidia-smi -pl, unaffected by lanes); --force feeds the compact pre-Ampere poison gate only")
                },
            ),
            (
                Command::SetSubdomainFreqRatio,
                CommandSpec {
                    adapters: &BOTH_BACKENDS,
                    arity: (1, 1),
                    options: Box::leak(Box::new(["src", "dst", "index", "force"])),
                    positionals: Box::leak(Box::new([PositionalArg::hyphen(
                        "arg_ratio",
                        "RATIO",
                        "GPC:XBAR propagation ratio 0.70-1.20 (XBAR = ratio x GPC; e.g. 0.85 = -10% XBAR)",
                    )])),
                    ..CommandSpec::new("set-subdomain-freq-ratio", Group::Clock, "Set the TopRels GPC:XBAR propagation ratio (XBAR = ratio x GPC; XBAR down-clock trim). LIVE on Blackwell server 580.173.02: 0.70-0.90 applies instantly and reversibly; values above the devinit 0.9 are stored but engine-clamped (down-only policy). Gates: zero ratio and non-carrier relations are hard-rejected; an un-enabled ratio arm (live control record = 0) or a ratio below the lowest tested landing (0x1199) requires --force. Dangerous policy write — rescales the whole XBAR interconnect")
                },
            ),
            (
                Command::SetTempLimit,
                CommandSpec {
                    adapters: &BOTH_BACKENDS,
                    arity: (1, 1),
                    options: Box::leak(Box::new([
                        "domain",
                        "pff-curve",
                        "remove-tdp-limit",
                        "slot",
                    ])),
                    positionals: Box::leak(Box::new([PositionalArg::hyphen(
                    "arg_celsius",
                    "CELSIUS",
                    "Temperature limit in Celsius, for example 83 or 83C. Lane decides semantics: --slot N (TARGET RMW) writes that slot's throttle-curve center (quad [c+1,c,c-1,c-3]); without --slot (documented SetStatus) it is the sensor limit; NVML path: GPU max-temp threshold, or the acoustic temp with --domain acoustic",
                )])),
                    ..CommandSpec::new("set-temp-limit", Group::Thermal, "Set thermal limit in Celsius — NVAPI path, two lanes: --slot N writes that thermal-policy slot's THROTTLE CURVE (TARGET RMW v2|984 quad [c+1,c,c-1,c-3], retain-verified — the only working policy write on RTX 50 desktop, live-verified 5060 Ti/621.24 AND 2070/621.01 slot 2 where it bypasses the Allowed soft wall; RTX50 slots 0=GPU/1=Hotspot/4=Memory, Turing 2=target-temp wall; 610.x mobile REFUSES this recipe (SET=-1 and the slot quad zeroed as a side effect — quads 0/0/0/0 = neutral, GPU unaffected; use the documented lane there); HIGH RISK: raising a wall delays protective throttling — restore with reset-temp-limit --slot N); without --slot the documented SetStatus family writes the sensor limit (+ --pff-curve \"temp:freq_mhz,...\" 1-3 points fan-curve style and --remove-tdp-limit — 10/40-series lane, RTX 50 desktop refuses it); NVML path writes the GPU max-temp threshold, or the acoustic target temp with --domain acoustic (Linux channel; Windows rejects the NVML threshold setter -- use set-private-target-temp-limit there)")
                },
            ),
            (
                Command::SetTempSim,
                CommandSpec {
                    arity: (1, 1),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_temp_c",
                    "TEMP_C",
                    "Fake temperature in Celsius the driver will see (DANGEROUS research tool)",
                )])),
                    ..CommandSpec::new("set-temp-sim", Group::Thermal, "Fake the driver-visible GPU temperature in Celsius (DANGEROUS research tool; Extended->basic fallback; Secured-Overrides gated)")
                },
            ),
            (
                Command::SetThermalInput,
                CommandSpec {
                    arity: (1, 1),
                    options: Box::leak(Box::new(["channel"])),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                    "arg_sim_c",
                    "SIM_C",
                    "Simulated reading in Celsius, for example 30 or -20; 0 is rejected (ambiguous with disabled in the sim lane) — clear with reset-thermal-channel-override instead",
                )])),
                    ..CommandSpec::new("set-thermal-channel-override", Group::Thermal, "Arm one temperature-sim input (0x8df19fa2, mVolt+ 0.50.13 exact recipe — live-verified standalone on RTX 5060 Ti / 621.24, probe T6d: Status pinned exactly + retain verified): --channel N (0..5, default 1=GPU_AVG; 0=GPU_MAX/hotspot, 2=VRAM on RTX50) + positional celsius (negative allowed, mVolt uses -20 on an aux input). Sim temps alter DVFS/boost behavior (LN2-preset semantics: a cold-reported GPU boosts harder) — restore with reset-thermal-channel-override")
                },
            ),
            (
                Command::SetVbiosOverride,
                CommandSpec {
                    options: Box::leak(Box::new([
                        "mode",
                        "power-max-w",
                        "power-min-w",
                        "power-default",
                        "power-policy",
                        "ocp-amps",
                        "nvvdd-ocp-amps-default",
                        "volt-rel-mv",
                        "volt-alt-mv",
                        "volt-ov-mv",
                        "volt-vmin-mv",
                        "patch",
                        "image",
                        "append",
                        "overwrite",
                        "thermal-temps",
                        "factory-clock",
                        "factory-offset",
                        "factory-flag",
                        "auto-apply",
                        "failsafe",
                        "dry-run",
                        "out",
                        "dump-dir",
                        "pascal-p0",
                        "pascal-profile",
                        "vp-p0",
                        "vp-profile",
                        "fan-max",
                        "perf-cf-target",
                        "perf-cf-policy",
                        "pascal-ladder",
                        "vp-ladder-max",
                        "vf-offset-range",
                        "vf-domain",
                        "force",
                    ])),
                    ..CommandSpec::new("set-vbios-override", Group::Power, "Write a VBIOS override into the selected GPU's display-class driver key (admin). --mode file (default, vix lane): patch the LIVE image's BIT 'P'+0x2C power-budget cap entry only (cap_entry slot / tag 0x21 — nvidia-smi Max Power Limit source; a blind full-table rewrite bricks driver init with code 43, the 2026-11-16 Turing lesson), repair the checksum, and write the `vbios` REG_BINARY whole image; --image <file.rom> writes an externally patched image as-is (GPU-independent) — the live GetVbiosImage read previously truncated Blackwell ROMs (~1.9 MB flash vs our old 1 MiB buffer) into a core-segment illusion; fixed by the 4 MiB buffer (Turing live == nvflash byte-verified; re-verify Blackwell on hardware once). --mode patch (mVolt direct lane): write wildcard romOverride00 fragments for the same cap byte — the driver applies fragments in-place to the in-memory VBIOS shadow at init, no checksum/signature validation afterwards; applies on GPU disable/enable (RTX 50 needs no GSP toggle). Fragment offsets (--mode patch --patch / all locate-based patches) are LIVE-IMAGE-relative — the driver's rebased extraction starts at the legacy image (GA10x+/GB20x flash prefixes like 0x9200/0x35400 are NOT included); never reuse offsets measured on full-flash dumps (subtract the prefix offset first). Full-surface patches (both modes): --thermal-temps INDEX:C1,C2,C3 (thermal-policy wall, 1/32C cells — TU106 #0 class1 [89/89/89] is the primary wall), --factory-clock INDEX:MHZ (P+0x98 clocks table = the rated boost / P0 ceiling source; TU106 clocks[1]=1650 MHz), --factory-offset INDEX:MHZ (signed clock offset; server-card P0 unlock = raise these), --factory-flag clocks|offsets:INDEX:VALUE (write the per-entry flag byte; T10/P100 records are all 0 = inert, TU106 clocks[1]/offsets[0] are 1), --pascal-p0 L1[,L2[,L3]] (Pascal VPState P0 limits in MHz, raw = MHz/2; P104-100/P102 mining-card unlock; single value = all three); --pascal-profile ID:L1[,L2[,L3]] (any Pascal VP profile by id; --pascal-p0 = id 0x0F), --vp-p0 L1[,L2[,L3]] (Turing+/Ampere/Ada VPState P0 limits in MHz — P0 profile limit_raw cells, raw = MHz/4 (display = raw×4); T10 P0 397→1588 matches NVML P0 Core Max 1590, P8 161→644 matches 645; a profile limiter, not the only range source — every VP table present in the image is written (the Windows live `vbios` image is one bank/one table; a full-flash dump carries two banks/two tables), and --vp-ladder-max must be raised first so the ladder/P-State view is >= the profile; single value = all three), --vp-profile ID:L1[,L2[,L3]] (any Turing+/Ampere/Ada VP profile by id; --vp-p0 = id 0x0F); --fan-max CH[:LEVEL] = force the fan curve to LEVEL duty (default = the card's own max) at all temps with RPMs at the rated max — zero-RPM disappears (high-power vBIOS cooling rescue); --perf-cf-target INDEX:RAW = PERF_CF controller target rewrite (TU106 #5 kind3 target=1200000 uV = the 1.2V VMAX); --perf-cf-policy INDEX:ON|OFF = PERF_CF policy active bit; --pascal-ladder MHZ = GP100 (P100) ladder top lift (ladder-only variant); --vp-ladder-max MHZ = Turing+/Ampere/Ada VP ladder top lift (every entry at the current max rewritten in ALL VP tables — the live image carries one table, a full-flash dump two; two 14-bit MHz copies at bits[13:0]/[27:14], bits[28:31] preserved) — the V/F curve top; it does not move get-pstate-freq-range alone, so combine it with --vp-p0. Debug: --dry-run builds the whole patched image without touching the registry; --out FILE (requires --dry-run) writes it so it can be compared byte-for-byte against `get-vbios --out` (live) or `get-vbios-override --dump-dir` (registry) with diff-vbios; --dump-dir DIR snapshots the just-written registry state BEFORE --auto-apply rolls a code-43 image back (the forensic copy of the rejected value). Safety nets: --auto-apply runs the device-manager disable/enable cycle right after the write, polls the devnode problem code (code 43 = CM_PROB 0x31) and ROLLS BACK THIS COMMAND'S registry changes only (previous vbios bytes + previous romOverride chain restored, second reinit) on failure; --failsafe [SECS] (default 15) additionally prints a press-Y confirm after a healthy reinit — a black screen means no Y arrives and the write rolls back automatically. Both modes take effect at the next driver init; rollback = reset-vbios-override (clears vbios AND the romOverride chain). Turing --mode file was EXPERIMENTAL; the 2026-12-10 T10 code 43 was traced to only repairing the last image checksum — repair_image_checksums now fixes every PCIR/NPDS image. Verify with --dry-run --out + diff-vbios before applying. --image validates the image chain (one NVIDIA legacy image), additive checksums and legacy PCI device ID against the enumerated NVIDIA adapter before touching the registry; --force overrides only the adapter PCI-ID mismatch (recorded as a warning). HIGH RISK: a rejected image bricks GPU init until the value is deleted")
                },
            ),
            (
                Command::SetVbiosPayload,
                CommandSpec {
                    options: Box::leak(Box::new([
                        "device",
                        "image",
                        "payload",
                        "mode",
                        "power-max-w",
                        "power-min-w",
                        "power-default",
                        "power-policy",
                        "volt-rel-mv",
                        "volt-alt-mv",
                        "volt-ov-mv",
                        "volt-vmin-mv",
                        "thermal-temps",
                        "factory-clock",
                        "factory-offset",
                        "factory-flag",
                        "pascal-p0",
                        "pascal-profile",
                        "vp-p0",
                        "vp-profile",
                        "fan-max",
                        "perf-cf-target",
                        "perf-cf-policy",
                        "pascal-ladder",
                        "vp-ladder-max",
                        "vf-offset-range",
                        "vf-domain",
                        "auto-apply",
                        "dry-run",
                        "yes",
                    ])),
                    ..CommandSpec::new("set-vbios-payload", Group::Power, "Linux B′ lane (admin): build a GSP vBIOS override payload and stage it — dump (sysfs ROM read, or --image FILE), apply the same full-surface patch set as set-vbios-override (--power-max-w/--power-min-w/--power-default/--power-policy / --volt-*-mv / --thermal-temps / --factory-clock/--factory-offset/--factory-flag / --pascal-p0/--pascal-profile / --vp-p0/--vp-profile / --vp-ladder-max / --vf-offset-range / --fan-max / --perf-cf-target / --perf-cf-policy / --pascal-ladder; offset-fragment semantics do not exist on Linux — the payload IS the whole patched image), check the GSP receiver contract as warnings (exactly one checksum-clean legacy image, PCI ID match, the reported 512 KiB GSP receiver baseline), write /lib/firmware/nvidia/nvoc/<bdf>-<sha16>.bin, maintain /etc/modprobe.d/nvoc-vbios.conf (RmLinuxVbiosOverride=2 + Size + RegistryBinaryFilePerDevice), and apply: --mode hot (per-GPU unbind/bind — re-reads the payload at probe and re-runs GSP boot args; needs the card idle, --yes overrides the /dev/nvidia* holder check) / reload (rmmod+modprobe) / none (default — files only, effective at the next driver load). A same-size payload re-hot-swaps without touching the module parameters; a size change needs --mode reload. Pascal has no GSP lane (warning only — the payload is inert); payloads over the reported 512 KiB baseline ship with a warning and the GSP either accepts or silently falls back to stock (relocation drops the EFI image when the geometry allows). --payload FILE stages a prebuilt image byte-for-byte (still reconciled). --auto-apply polls for the device to come back after a hot/reload apply and automatically reverts THIS command's conf+payload changes (previous payload bytes and conf text restored, second reinit) when the GSP does not re-init — the boot-time rejection path already falls back to stock on its own. Rollback = reset-vbios-payload")
                },
            ),
            (
                Command::SetVfeVarEntry,
                CommandSpec {
                    arity: (3, 3),
                    options: Box::leak(Box::new(["experimental"])),
                    positionals: Box::leak(Box::new([
                        PositionalArg::free("arg_index", "INDEX", "VFE variable record index (see get-vfe-tables var_control)"),
                        PositionalArg::free("arg_dword", "DWORD", "4-byte word within the variable record (1..21; dword 0 is the type tag and is not writable)"),
                        PositionalArg::free("arg_value", "VALUE", "raw u32 value (`0x` prefix = hex)"),
                    ])),
                    ..CommandSpec::new("set-vfe-var", Group::Voltage, "EXPERIMENTAL (requires --experimental): write one dword of one PerfVFE variable record — the mVolt+ 'BIOS override' push lane (PerfVfeVarSetControl 0x79FA23A2 with snapshot->patch->SET->converge->rollback). Payload is dwords 1..21 (dword 0 = type tag, refused). Requires boost 0% and the identity gate (fails closed on GB10). Non-writable fields are refused honestly via the converge-readback (driver did not retain)")
                },
            ),
            (
                Command::SetVoltRailLimit,
                CommandSpec {
                    arity: (2, 2),
                    options: Box::leak(Box::new(["expect-type", "offset", "target", "slot"])),
                    positionals: Box::leak(Box::new([PositionalArg::free(
                        "arg_rail_bit",
                        "RAIL_BIT",
                        "Volt-rail bit index from get-volt-rail-info (e.g. 0 for the single rail on a 4060 laptop, 1 for 5090 MSVDD)",
                    ),
                    PositionalArg::hyphen(
                        "arg_value",
                        "VALUE",
                        "Volt-rail limit value, millivolts in both modes (e.g. 1125 or 56.25; `uv` suffix = raw µV): --offset (default) writes the offset directly; --target takes an absolute target and derives the offset from the live control/status snapshot. The driver clamps the effective wall to min(target, vbios_wall, vrm_max_wall)",
                    )])),
                    ..CommandSpec::new("set-volt-rail-limit", Group::Voltage, "Set a volt-rail limit: --offset (default) writes an mV offset directly (melonVolt write path; 5090 MSVDD = rail 1 type 3); --target takes an absolute mV target and derives the offset from the live control/status snapshot. Both take millivolts by default, `uv` suffix = raw µV --slot N (0..5, default 0) selects the melonVolt payload dword: 0 = the uV offset (offset/target modes above); 1 = VBIOS max wall offset (user A/B); 2 = VRM max wall offset; 3 = VMIN/min-hold offset (all mV-in/uV-out like offset mode; 2/3 pinned on P100/582.41, status VRM wall/Min Hold follow 1:1); 4/5 = firmware-opaque payload dwords (accepted; the historical 4060L/610 crash was a -300 value write, not a slot-index boundary). --slot >0 conflicts with --target")
                },
            ),
                        (
                Command::SetWhisperMode2Status,
                CommandSpec {
                    arity: (1, 1),
                    options: Box::leak(Box::new(["mode"])),
                    positionals: Box::leak(Box::new([PositionalArg::finite(
                    "arg_state",
                    "ENABLE",
                    "Whether to enable Whisper Mode 2.0 (on/off, yes/no, 1/0)",
                    PositionalValueKind::Bool,
                )])),
                    ..CommandSpec::new("set-whispermode2-status", Group::Power, "Whisper Mode 2.0 status (0xD27D0629, mobile-only): on/off enable; --mode quieter|quiet|balanced also writes the acoustic mode (0xD2561B69)")
                },
            ),
            (Command::SyncVfpMemoryPstate, CommandSpec::new("sync-vfp-memory-pstate", Group::Vfp, "Copy the memory VFP second-stage curve onto P0 (same core path as auto-optimizer's sync-vfp-memory-pstate)")),
        ]
    })
}

fn all_commands() -> impl Iterator<Item = Command> {
    command_specs().iter().map(|(command, _)| *command)
}

/// Greedy word-wrap for help text; returns one string per rendered line.
fn wrap_help_line(text: &str, indent: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if !current.is_empty() && current.chars().count() + 1 + word.chars().count() > width {
            lines.push(format!("{indent}{current}"));
            current.clear();
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    if !current.is_empty() {
        lines.push(format!("{indent}{current}"));
    }
    lines
}

/// Grouped command listing shared by the root help and `nvoc-cli list`.
fn render_grouped_commands(filter: Option<Group>) -> String {
    let mut text = String::new();
    for &group in GROUP_ORDER {
        if filter.is_some_and(|filter| filter != group) {
            continue;
        }
        let commands: Vec<&CommandSpec> = command_specs()
            .iter()
            .filter(|(command, spec)| *command != Command::List && spec.group == group)
            .map(|(_, spec)| spec)
            .collect();
        if commands.is_empty() {
            continue;
        }
        let heading = format!("{} ({})", group.title(), commands.len());
        text.push_str(&format!(
            "  {}\n",
            nvoc_cli_common::color::stylize_group_heading(group.key(), &heading)
        ));
        for spec in commands {
            text.push_str(&format!(
                "    {}\n",
                nvoc_cli_common::color::stylize_help_command(spec.name)
            ));
            for line in wrap_help_line(spec.about, "            ", 100) {
                text.push_str(&line);
                text.push('\n');
            }
        }
    }
    text
}

/// Root help: usage, grouped command families, and the global options. Clap
/// still renders per-command help; the flat root wall of 90+ subcommands is
/// why this hand-render exists.
fn render_root_help() -> String {
    let mut text = String::new();
    text.push_str("Focused command-line wrapper for nvoc-core\n\n");
    text.push_str("Usage: nvoc-cli [OPTIONS] <COMMAND>\n\n");
    text.push_str("Commands:\n");
    text.push_str(&render_grouped_commands(None));
    text.push_str("\nOptions:\n");
    text.push_str("  -g, --gpu <GPU_ID>     GPU selector; repeat for multiple GPUs\n");
    text.push_str("      --nvapi            Force the NVAPI backend\n");
    text.push_str("      --nvml             Force the NVML backend\n");
    text.push_str("  -O, --output <FORMAT>  Output format: human or json [default: human]\n");
    text.push_str("      --no-color         Disable ANSI color output\n");
    text.push_str("  -h, --help             Print help\n");
    text.push_str("  -V, --version          Print version\n");
    text.push_str(
        "\nRun `nvoc-cli <COMMAND> --help` for a command's options, or `nvoc-cli list <GROUP>` \
         to list one family (info, power, thermal, fan, clock, voltage, vfp, perf, scanner).\n",
    );
    text
}

/// `nvoc-cli list [GROUP]`: scriptable grouped command listing.
/// VBIOS override 安全网：设备禁用/启用一轮 → 轮询 devnode 问题码 →
/// （failsafe）15 秒按 Y 确认 → 失败/超时回退**本次指令**的注册表更改
/// （旧 vbios 字节 + 旧 romOverride 链全量还原 + 第二轮 reinit）。
#[cfg(windows)]
fn vbios_safety_finish(
    instance_id: &str,
    old_vbios: Option<Vec<u8>>,
    old_fragments: Vec<Vec<u8>>,
    failsafe: bool,
    failsafe_secs: u64,
) -> CliResult<Value> {
    use nvoc_core::vbios_override as vbo;
    vbo::trigger_reinit(instance_id)
        .map_err(|e| CliError::new(format!("--auto-apply reinit: {e}")))?;
    let mut problem: Option<u32> = None;
    let mut lookup_error: Option<String> = None;
    for _ in 0..3 {
        std::thread::sleep(std::time::Duration::from_millis(1500));
        match vbo::device_problem(instance_id) {
            Ok(Some(p)) => {
                problem = Some(p);
                break;
            }
            Ok(None) => {}
            Err(e) => {
                // A lookup failure is NOT evidence of health: force rollback.
                lookup_error = Some(e.to_string());
                break;
            }
        }
    }
    let mut rolled_back = false;
    let mut rollback_errors: Vec<String> = Vec::new();
    let mut prompt: Option<String> = None;
    let dead = problem.is_some() || lookup_error.is_some();
    let mut keep = !dead;
    if !dead && failsafe {
        let line = format!(
            "==== KEEP the override? press Y within {failsafe_secs}s (anything else / no input = ROLL BACK) ===="
        );
        println!("{line}");
        eprintln!("{line}");
        use std::io::Write;
        let _ = std::io::stdout().flush();
        let _ = std::io::stderr().flush();
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        std::thread::spawn(move || {
            let mut buf = String::new();
            if std::io::stdin().read_line(&mut buf).is_ok() {
                let _ = tx.send(buf.trim().to_lowercase());
            }
        });
        match rx.recv_timeout(std::time::Duration::from_secs(failsafe_secs)) {
            Ok(v) if v.starts_with('y') => prompt = Some("y".to_string()),
            Ok(v) => {
                prompt = Some(if v.is_empty() { "timeout" } else { "n" }.to_string());
                keep = false;
            }
            Err(_) => {
                prompt = Some("timeout".to_string());
                keep = false;
            }
        }
    }
    if !keep {
        // 回退**本次**更改：romOverride 链全量还原 + vbios 值还原
        // （file 车道清掉的链随快照恢复），第二轮 reinit 回到基线。
        // 每一步失败都被收集；rolled_back 只在读回验证一致后置 true。
        if let Err(e) = vbo::clear_romoverride_all(instance_id) {
            rollback_errors.push(format!("clear romOverride: {e}"));
        }
        match &old_vbios {
            Some(bytes) => {
                if let Err(e) = vbo::write_override(instance_id, bytes) {
                    rollback_errors.push(format!("restore vbios: {e}"));
                }
            }
            None => {
                if let Err(e) = vbo::delete_vbios_value(instance_id) {
                    rollback_errors.push(format!("delete vbios: {e}"));
                }
            }
        }
        if let Err(e) = vbo::write_romoverride_fragments(instance_id, &old_fragments) {
            rollback_errors.push(format!("restore romOverride chain: {e}"));
        }
        if let Err(e) = vbo::trigger_reinit(instance_id) {
            rollback_errors.push(format!("rollback reinit: {e}"));
        }
        std::thread::sleep(std::time::Duration::from_millis(2000));
        // Readback verification of both registry surfaces.
        match vbo::read_override(instance_id) {
            Ok(now) if now == old_vbios => {}
            Ok(_) => rollback_errors.push("vbios readback differs from snapshot".to_string()),
            Err(e) => rollback_errors.push(format!("vbios readback failed: {e}")),
        }
        match vbo::read_romoverride_fragments(instance_id) {
            Ok(now) => {
                let now_raw: Vec<Vec<u8>> = now.into_iter().map(|f| f.raw).collect();
                if now_raw != old_fragments {
                    rollback_errors
                        .push("romOverride chain readback differs from snapshot".to_string());
                }
            }
            Err(e) => rollback_errors.push(format!("romOverride readback failed: {e}")),
        }
        rolled_back = rollback_errors.is_empty();
    }
    // 驱动运行层回执：Session\vbiosSource 00 = override 生效，07 = 回退
    // flash（默认驱动模式只 disable/enable 不够，需整机重启）。这不是
    // nvoc 写入的位置——是驱动 init 后自己写的运行态；reset 不动它。
    let session = vbo::read_session_state(instance_id);
    let session_source = session.as_ref().map(|s| s.vbios_source);
    let override_active = session_source.map(|s| s == 0);
    let session_note = match session_source {
        Some(s) if s != 0 => Some(format!(
            "Session\\vbiosSource={s:#04x} (flash): the driver did not load the override — disable/enable only reloads it in GSP firmware mode; default driver mode needs a full Windows restart"
        )),
        _ => None,
    };
    Ok(json!({
        "reinit": true,
        "health": match (problem, &lookup_error) {
            (Some(code), _) => format!("problem(CM_PROB {code:#x})"),
            (None, Some(err)) => format!("lookup-error({err})"),
            (None, None) => "ok".to_string(),
        },
        "prompt": prompt,
        "rolled_back": rolled_back,
        "rollback_errors": rollback_errors,
        "session_vbios_source": session_source,
        "override_active": override_active,
        "session_note": session_note,
    }))
}

/// reset-vbios-override：GPU 无关纯注册表路径（run_invocation 短路进入，Windows-only）。
/// GPU 代码 43 / 驱动拒载 override 时这是唯一的恢复入口——vix loader 的
/// unload 同样不依赖 GPU 存活。
#[cfg(windows)]
fn render_reset_vbios_override_invocation(invocation: &Invocation) -> CliResult<RunOutput> {
    let entries = nvoc_core::vbios_override::clear_all_nvidia_overrides()
        .map_err(|e| CliError::new(format!("reset-vbios-override: {e}")))?;
    match invocation.output {
        OutputFormat::Json => {
            let list: Vec<Value> = entries
                .iter()
                .map(|e| {
                    json!({
                        "instance_id": e.instance_id,
                        "description": e.description,
                        "override_was_present": e.had_value,
                        "had_vbios": e.had_vbios,
                        "had_romoverride_fragments": e.had_romoverride,
                        "cleared": e.cleared,
                        "cleared_vbios": e.cleared_vbios,
                        "cleared_romoverride_fragments": e.cleared_romoverride,
                    })
                })
                .collect();
            let rendered = serde_json::to_string(&json!({
                "adapters": list,
                "restart_hint": "the removed override keeps running until the next driver init — restart Windows or disable/enable the GPU to fall back to the on-flash VBIOS",
            }))?;
            Ok(RunOutput {
                rendered,
                exit_code: 0,
            })
        }
        OutputFormat::Human => {
            let mut text = vec!["reset-vbios-override (GPU-independent registry lane)".to_string()];
            for e in &entries {
                text.push(format!(
                    "  {} [{}]: override was present: {} (vbios: {}, romOverride: {} fragment(s)), cleared: {} (vbios: {}, romOverride: {} fragment(s))",
                    e.description,
                    e.instance_id,
                    if e.had_value { "yes" } else { "no" },
                    if e.had_vbios { "yes" } else { "no" },
                    e.had_romoverride,
                    if e.cleared { "yes" } else { "no" },
                    if e.cleared_vbios { "yes" } else { "no" },
                    e.cleared_romoverride
                ));
            }
            if entries.is_empty() {
                text.push("  (no NVIDIA display adapters found)".to_string());
            }
            text.push(
                "restart Windows (or disable/enable the GPU) to fall back to the on-flash VBIOS"
                    .to_string(),
            );
            Ok(RunOutput {
                rendered: text.join("\n"),
                exit_code: 0,
            })
        }
    }
}

/// `get-vbios-override --dump-dir` 的 code-43 安全路径：只走 SetupDi +
/// 注册表（`GpuTarget::without_backends`），不碰 NVAPI live 镜像。GPU 驱动
/// 初始化失败（code 43）时这是唯一还能取证的读面。
#[cfg(windows)]
fn render_vbios_override_dump_invocation(invocation: &Invocation) -> CliResult<RunOutput> {
    let dir = invocation
        .options
        .get("dump-dir")
        .and_then(|v| v.first())
        .filter(|p| !p.is_empty())
        .ok_or_else(|| CliError::new("--dump-dir requires a directory"))?;
    let target = nvoc_core::GpuTarget::without_backends(nvoc_core::GpuId(0), 0);
    let statuses = nvoc_core::operation::run(&target, nvoc_core::QueryVbiosOverrideStatus)
        .map_err(|e| CliError::new(format!("get-vbios-override: {e}")))?
        .output;
    let dumps = dump_vbios_override_adapters(
        statuses.as_slice(),
        dir,
        invocation.options.contains_key("all"),
    )?;
    match invocation.output {
        OutputFormat::Json => {
            let adapters: Vec<Value> = statuses
                .iter()
                .filter(|a| invocation.options.contains_key("all") || a.is_nvidia)
                .map(|a| {
                    json!({
                        "pci": format!("{:02x}:{:02x}.{}", a.bus, a.device, a.func),
                        "instance_id": a.instance_id,
                        "description": a.description,
                        "override_present": a.override_len.is_some(),
                        "override_len": a.override_len,
                        "romoverride_fragments": a.romoverride_fragments.len(),
                        "session_vbios_source": a.session_vbios_source,
                        "session_vbios_len": a.session_vbios_len,
                    })
                })
                .collect();
            let rendered = serde_json::to_string(&json!({
                "dump_dir": dir,
                "adapters": adapters,
                "dumps": dumps,
                "source": "registry-only (SetupDi + devreg; no live GPU/NVAPI read)",
                "note": "safe while the GPU is code 43; manifest.json in each subdir carries SHA256 + per-PCIR/NPDS checksum status",
            }))?;
            Ok(RunOutput {
                rendered,
                exit_code: 0,
            })
        }
        OutputFormat::Human => {
            let mut text = vec!["get-vbios-override (registry-only, code-43 safe)".to_string()];
            for d in &dumps {
                text.push(format!(
                    "  {} [{}] -> {}{}",
                    d["instance_id"].as_str().unwrap_or("-"),
                    d["pci"].as_str().unwrap_or("-"),
                    d["dir"].as_str().unwrap_or("-"),
                    match d["vbios_sha256"].as_str() {
                        Some(sha) => format!("  vbios sha256 {sha}"),
                        None => "  vbios: absent".to_string(),
                    }
                ));
            }
            if dumps.is_empty() {
                text.push("  (no display adapters matched)".to_string());
            }
            text.push(
                "diff vbios.bin against get-vbios --out / set-vbios-override --dry-run --out with: nvoc-cli diff-vbios LEFT RIGHT"
                    .to_string(),
            );
            Ok(RunOutput {
                rendered: text.join("\n"),
                exit_code: 0,
            })
        }
    }
}

/// `VbiosSurfacePatch` 的 raw 编码按 source 不同；回执统一解码成 MHz，
/// 避免把 profile/ladder 的 raw 当成 kHz（旧回执把 8400 显示成 8.4 MHz）。
/// - factory-clock / factory-offset: kHz（÷1000）
/// - pascal-p0 / pascal-profile-XX: raw = MHz/2（×2）
/// - vp-p0 / vp-profile-XX: raw = MHz/4（×4）
/// - pascal-ladder: MHz×2^15 定点（÷32768）
/// - vp-ladder: 低 14 位直存 MHz（&0x3FFF）
/// - vf-offset-min/max: 直存 i16 MHz
fn vbios_surface_patch_mhz(source: &str, raw: i64) -> Option<f64> {
    match source {
        "factory-clock" | "factory-offset" => Some(raw as f64 / 1000.0),
        "pascal-p0" => Some(raw as f64 * 2.0),
        "vp-p0" => Some(raw as f64 * 4.0),
        s if s.starts_with("pascal-profile-") => Some(raw as f64 * 2.0),
        s if s.starts_with("vp-profile-") => Some(raw as f64 * 4.0),
        "pascal-ladder" => Some(raw as f64 / 32768.0),
        "vp-ladder" => Some((raw as u32 & 0x3FFF) as f64),
        "vf-offset-min" | "vf-offset-max" => Some(raw as f64),
        _ => None,
    }
}

// ── Linux B′ 车道（GSP override payload + 内核补丁模块，2026-11-29）──────
//
// GPU 无关系统级命令（/proc + /sys + 文件面 + 少量 shell），不经 target
// 管线、无 OperationKind。平台门在 renderer 内：Windows 上默认报
// Linux-only；设 NVOC_LINUX_VBIOS_ROOT 指向假机树可在任意主机上做
// dry-run 预演（测试/演示用）。

fn linux_vbios_root() -> std::path::PathBuf {
    std::env::var_os("NVOC_LINUX_VBIOS_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/"))
}

/// Read `NVIDIA_VERSION = <x>` from an open-gpu-kernel-modules tree's
/// `version.mk` (same source as core's build_module probe, read-only here so
/// the CLI can refuse a mismatched source before patching/building).
fn source_tree_driver_version(source: &std::path::Path) -> Option<String> {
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
fn installed_driver_version(root: &std::path::Path) -> Option<String> {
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
/// `power.max_limit`; core's older `power.min`/`power.max` query fails with
/// rc=2 on 620.73.04). CLI fallback for get-vbios-payload-status when the
/// core status report returned None.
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

fn render_linux_vbios_payload_invocation(invocation: &Invocation) -> CliResult<RunOutput> {
    let root = linux_vbios_root();
    if !nvoc_core::linux_vbios::platform_supported()
        && std::env::var_os("NVOC_LINUX_VBIOS_ROOT").is_none()
    {
        return Err(CliError::new(
            "linux vbios lane: Linux-only (GSP override payload + kernel-module patch lane; \
             no Windows registry equivalent) — set NVOC_LINUX_VBIOS_ROOT to preview against \
             a fake machine tree",
        ));
    }
    match invocation.command {
        Some(Command::SetVbiosPayload) => render_set_vbios_payload(invocation, &root),
        Some(Command::ResetVbiosPayload) => render_reset_vbios_payload(invocation, &root),
        Some(Command::GetVbiosPayloadStatus) => render_get_vbios_payload_status(invocation, &root),
        Some(Command::BuildVbiosModule) => render_build_vbios_module(invocation, &root),
        _ => unreachable!("linux vbios short-circuit covers only its four commands"),
    }
}

/// Linux lane 的补丁选项解析（与 set-vbios-override 同语义子集）。
fn parse_linux_patch_set(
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
                text.push("  auto-apply ROLLED BACK this run's changes — the device did not come back; stock is in place".to_string());
            } else if out.applied {
                text.push(
                    "  applied — check dmesg `vbios_override` lines and nvidia-smi -q -d POWER"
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
    let out = nvoc_core::linux_vbios::reset_vbios_payload(
        root,
        invocation
            .options
            .get("device")
            .and_then(|v| v.first())
            .map(String::as_str),
        nvoc_core::linux_vbios::ApplyMode::parse(mode)?,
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
        if let Some(summary) = query_valid_nvidia_smi_power_summary() {
            st.power_summary = Some(summary);
            power_summary_source = "cli-valid-fields";
            st.notes.push(
                "power_summary recovered with valid nvidia-smi power.min_limit/power.max_limit \
                 fields (core status query used invalid power.min/power.max)"
                    .to_string(),
            );
        } else {
            st.notes.push(
                "power_summary unavailable: nvidia-smi power-limit query failed even with valid \
                 power.*_limit fields (driver may report N/A or nvidia-smi is absent)"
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
                "  module: {} — override patch marker: {}",
                st.module_path.as_deref().unwrap_or("?"),
                if st.patched_module {
                    "present"
                } else {
                    "MISSING (run build-vbios-module)"
                }
            ));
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

/// set-vbios-override --image：GPU 无关直写（外部镜像不需要 live GPU；
/// --power-max-w 的 live 镜像路径仍走 target 管线）。
#[cfg(windows)]
fn render_set_vbios_override_image_invocation(invocation: &Invocation) -> CliResult<RunOutput> {
    let Some(path) = invocation.options.get("image").and_then(|v| v.first()) else {
        return Err(CliError::new(
            "set-vbios-override --image: path required".to_string(),
        ));
    };
    let image = std::fs::read(path)
        .map_err(|e| CliError::new(format!("failed to read --image {path:?}: {e}")))?;
    if image.len() < 512 || image[..2] != [0x55, 0xAA] {
        return Err(CliError::new(
            "set-vbios-override: --image must start with the 55 AA legacy image".to_string(),
        ));
    }
    if let Some(mode) = option_one(invocation, "mode") {
        if mode.eq_ignore_ascii_case("patch") {
            return Err(CliError::new(
                "set-vbios-override: --mode patch cannot be combined with --image (patch mode writes romOverride fragments; --image writes a whole `vbios` image)",
            ));
        }
        if !mode.eq_ignore_ascii_case("file") {
            return Err(CliError::new(format!(
                "set-vbios-override --image: unknown --mode {mode:?} (expected file; patch mode cannot be combined with --image)"
            )));
        }
    }
    if invocation.options.contains_key("auto-apply") || invocation.options.contains_key("failsafe")
    {
        return Err(CliError::new(
            "set-vbios-override --image: the GPU-independent lane does not support --auto-apply/--failsafe (no GPU target for reinit); omit them or use the GPU-targeted file lane",
        ));
    }
    // Validate the image chain, NVIDIA PCI identity and additive checksums
    // before the whole-image registry write.
    let (pci_images, _ext_images, issues) = nvoc_core::vbios::image_chain::scan_images(&image);
    if !issues.is_empty() {
        return Err(CliError::new(format!(
            "set-vbios-override --image: image chain has {} structural issue(s) (e.g. {:?} at {:#x}); repair/diff-vbios first",
            issues.len(),
            issues[0].code,
            issues[0].offset
        )));
    }
    let nvidia_legacy_imgs: Vec<_> = pci_images
        .iter()
        .filter(|im| im.vendor == 0x10DE && im.is_legacy())
        .collect();
    if nvidia_legacy_imgs.len() != 1 {
        return Err(CliError::new(format!(
            "set-vbios-override --image: expected exactly one NVIDIA (10DE) legacy image, found {}",
            nvidia_legacy_imgs.len()
        )));
    }
    let legacy_vendor = nvidia_legacy_imgs[0].vendor;
    let legacy_device = nvidia_legacy_imgs[0].device;
    let bad_checks: Vec<usize> = nvoc_core::vbios::image_chain::checksum_images(&image)
        .into_iter()
        .filter(|im| {
            image[im.start..im.end]
                .iter()
                .fold(0u8, |acc, &b| acc.wrapping_add(b))
                != 0
        })
        .map(|im| im.start)
        .collect();
    if !bad_checks.is_empty() {
        return Err(CliError::new(format!(
            "set-vbios-override --image: additive checksum invalid for image(s) at {:?}; repair the checksums before applying",
            bad_checks
        )));
    }
    let dry_run = invocation.options.contains_key("dry-run");
    let out_path = invocation
        .options
        .get("out")
        .and_then(|v| v.first())
        .map(String::as_str)
        .filter(|p| !p.is_empty());
    if out_path.is_some() && !dry_run {
        return Err(CliError::new(
            "--out with --image requires --dry-run (the image is already a file; --out only re-writes it without touching the registry)",
        ));
    }
    if dry_run {
        if let Some(path) = out_path {
            std::fs::write(path, &image)
                .map_err(|e| CliError::new(format!("failed to write --out {path:?}: {e}")))?;
        }
        return match invocation.output {
            OutputFormat::Json => {
                let rendered = serde_json::to_string(&json!({
                    "dry_run": true,
                    "out_path": out_path,
                    "image_len": image.len(),
                    "image_sha256": nvoc_core::vbios::diff::sha256_hex(&image),
                    "image_pci_vendor": format!("{legacy_vendor:04x}"),
                    "image_pci_device": format!("{legacy_device:04x}"),
                    "pci_identity_vs_adapter": "not checked in dry-run (GPU-independent lane has no adapter snapshot); the live lane validates against the enumerated adapter before any registry write",
                    "value": "vbios",
                    "restart_hint": "dry run: no registry write; the --image bytes are already the payload",
                }))?;
                Ok(RunOutput {
                    rendered,
                    exit_code: 0,
                })
            }
            OutputFormat::Human => Ok(RunOutput {
                rendered: format!(
                    "set-vbios-override --image (dry run)\n  Image: {} bytes, sha256 {}, PCI {legacy_vendor:04x}:{legacy_device:04x}{}\n  registry NOT written",
                    image.len(),
                    nvoc_core::vbios::diff::sha256_hex(&image),
                    out_path
                        .map(|p| format!("\n  written to: {p}"))
                        .unwrap_or_default()
                ),
                exit_code: 0,
            }),
        };
    }
    let adapters = nvoc_core::vbios_override::enumerate_display_adapters()
        .map_err(|e| CliError::new(format!("set-vbios-override: {e}")))?;
    let nvidia: Vec<_> = adapters.iter().filter(|a| a.is_nvidia).collect();
    let adapter = if nvidia.len() == 1 {
        nvidia[0]
    } else {
        return Err(CliError::new(format!(
            "expected exactly one NVIDIA display adapter (GPU-independent lane has no BDF match); found {} — use the GPU-targeted lane while the GPU is alive",
            nvidia.len()
        )));
    };
    // Validate the image's legacy PCI device ID against the enumerated
    // adapter before touching the registry (an explicit --force overrides a
    // mismatch with a recorded warning).
    let force_pci_mismatch = invocation.options.contains_key("force");
    let pci_identity_note = validate_vbios_image_adapter_identity(
        legacy_vendor,
        legacy_device,
        &adapter.instance_id,
        force_pci_mismatch,
    )
    .map_err(|e| CliError::new(format!("set-vbios-override --image: {e}")))?;
    // Fail closed on snapshot errors, clear the old romOverride chain (the
    // whole-image baseline must be clean) and restore the prior state if the
    // write fails.
    let previous = nvoc_core::vbios_override::read_override(&adapter.instance_id)
        .map_err(|e| CliError::new(format!("set-vbios-override: snapshot read failed: {e}")))?;
    let previous_len = previous.as_ref().map(|v| v.len());
    let previous_frags = nvoc_core::vbios_override::read_romoverride_fragments(
        &adapter.instance_id,
    )
    .map_err(|e| CliError::new(format!("set-vbios-override: fragment snapshot failed: {e}")))?;
    let frags: Vec<Vec<u8>> = previous_frags.iter().map(|f| f.raw.clone()).collect();
    let clear_result: Result<(), String> = (|| {
        nvoc_core::vbios_override::clear_romoverride_all(&adapter.instance_id)
            .map_err(|e| format!("romOverride clear failed: {e}"))?;
        let leftover = nvoc_core::vbios_override::read_romoverride_fragments(&adapter.instance_id)
            .map_err(|e| format!("post-clear romOverride chain read failed: {e}"))?;
        if !leftover.is_empty() {
            return Err(format!(
                "romOverride clear reported success but {} fragment(s) remain — aborting before writing the whole image",
                leftover.len()
            ));
        }
        Ok(())
    })();
    if let Err(clear_err) = clear_result {
        let mut restore_errs = Vec::new();
        if let Err(e) =
            nvoc_core::vbios_override::write_romoverride_fragments(&adapter.instance_id, &frags)
        {
            restore_errs.push(format!("romOverride restore: {e}"));
        }
        match nvoc_core::vbios_override::read_romoverride_fragments(&adapter.instance_id) {
            Ok(now) => {
                let raw: Vec<Vec<u8>> = now.into_iter().map(|f| f.raw).collect();
                if raw != frags {
                    restore_errs
                        .push("romOverride chain readback differs from snapshot".to_string());
                }
            }
            Err(e) => restore_errs.push(format!("romOverride chain readback failed: {e}")),
        }
        return Err(CliError::new(if restore_errs.is_empty() {
            format!(
                "set-vbios-override: {clear_err} (previous romOverride chain restored and verified)"
            )
        } else {
            format!(
                "set-vbios-override: {clear_err}; ROLLBACK FAILED: {}",
                restore_errs.join("; ")
            )
        }));
    }
    let write_failure: Option<String> =
        match nvoc_core::vbios_override::write_override(&adapter.instance_id, &image) {
            Ok(()) => match nvoc_core::vbios_override::read_override(&adapter.instance_id) {
                Ok(Some(now)) if now == image => None,
                Ok(Some(now)) => Some(format!(
                    "vbios override readback mismatch: wrote {} bytes, read back {} bytes",
                    image.len(),
                    now.len()
                )),
                Ok(None) => Some("vbios override readback missing after write".to_string()),
                Err(e) => Some(format!("vbios override readback failed: {e}")),
            },
            Err(e) => Some(format!("vbios override write failed: {e}")),
        };
    if let Some(write_err) = write_failure {
        let mut restore_errs = Vec::new();
        if let Err(e) =
            nvoc_core::vbios_override::write_romoverride_fragments(&adapter.instance_id, &frags)
        {
            restore_errs.push(format!("romOverride restore: {e}"));
        }
        match &previous {
            Some(prev) => {
                if let Err(e) =
                    nvoc_core::vbios_override::write_override(&adapter.instance_id, prev)
                {
                    restore_errs.push(format!("vbios restore: {e}"));
                }
            }
            None => {
                if let Err(e) = nvoc_core::vbios_override::delete_vbios_value(&adapter.instance_id)
                {
                    restore_errs.push(format!("vbios delete: {e}"));
                }
            }
        }
        match nvoc_core::vbios_override::read_override(&adapter.instance_id) {
            Ok(now) if now == previous => {}
            Ok(_) => restore_errs.push("vbios readback differs from snapshot".to_string()),
            Err(e) => restore_errs.push(format!("vbios readback failed: {e}")),
        }
        match nvoc_core::vbios_override::read_romoverride_fragments(&adapter.instance_id) {
            Ok(now) => {
                let raw: Vec<Vec<u8>> = now.into_iter().map(|f| f.raw).collect();
                if raw != frags {
                    restore_errs
                        .push("romOverride chain readback differs from snapshot".to_string());
                }
            }
            Err(e) => restore_errs.push(format!("romOverride chain readback failed: {e}")),
        }
        return Err(CliError::new(if restore_errs.is_empty() {
            format!(
                "set-vbios-override: {write_err} (previous registry state restored and verified)"
            )
        } else {
            format!(
                "set-vbios-override: {write_err}; ROLLBACK FAILED: {}",
                restore_errs.join("; ")
            )
        }));
    }
    let dump_dir = invocation
        .options
        .get("dump-dir")
        .and_then(|v| v.first())
        .map(String::as_str)
        .filter(|p| !p.is_empty());
    let dumps = match dump_dir {
        Some(dir) => {
            let probe = nvoc_core::GpuTarget::without_backends(nvoc_core::GpuId(0), 0);
            let statuses =
                nvoc_core::operation::run(&probe, nvoc_core::QueryVbiosOverrideStatus)?.output;
            dump_vbios_override_adapters(&statuses, dir, false)?
        }
        None => Vec::new(),
    };
    match invocation.output {
        OutputFormat::Json => {
            let rendered = serde_json::to_string(&json!({
                "instance_id": adapter.instance_id,
                "description": adapter.description,
                "image_len": image.len(),
                "image_pci_vendor": format!("{legacy_vendor:04x}"),
                "image_pci_device": format!("{legacy_device:04x}"),
                "pci_identity_checked": true,
                "pci_identity_override": pci_identity_note,
                "previous_override_len": previous_len,
                "dump_dir": dump_dir,
                "dumps": dumps,
                "value": "vbios",
                "restart_hint": "restart Windows (default driver mode) OR disable/enable the GPU (GSP firmware mode) to load; rollback = reset-vbios-override (works with the GPU dead)",
            }))?;
            Ok(RunOutput {
                rendered,
                exit_code: 0,
            })
        }
        OutputFormat::Human => Ok(RunOutput {
            rendered: format!(
                "set-vbios-override --image (GPU-independent registry lane)\n  {} [{}]\n  Image: {} bytes, PCI {legacy_vendor:04x}:{legacy_device:04x} (previous override: {}){}\n  restart: Windows restart (default) / disable+enable GPU (GSP mode); rollback: reset-vbios-override",
                adapter.description,
                adapter.instance_id,
                image.len(),
                previous_len
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "none".into()),
                pci_identity_note
                    .map(|n| format!("\n  warning: {n}"))
                    .unwrap_or_default()
            ),
            exit_code: 0,
        }),
    }
}

fn render_list_invocation(invocation: &Invocation) -> CliResult<RunOutput> {
    let filter = invocation
        .positionals
        .first()
        .map(|raw| {
            Group::from_key(raw).ok_or_else(|| {
                CliError::new(format!(
                    "unknown group {raw:?}; expected one of: {}",
                    GROUP_ORDER
                        .iter()
                        .map(|group| group.key())
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            })
        })
        .transpose()?;

    let rendered = match invocation.output {
        OutputFormat::Json => {
            let groups: Vec<Value> = GROUP_ORDER
                .iter()
                .filter(|group| filter.is_none_or(|filter| filter == **group))
                .map(|group| {
                    json!({
                        "group": group.key(),
                        "title": group.title(),
                        "commands": command_specs()
                            .iter()
                            .filter(|(command, spec)| {
                                *command != Command::List && spec.group == *group
                            })
                            .map(|(_, spec)| json!({"name": spec.name, "about": spec.about}))
                            .collect::<Vec<_>>(),
                    })
                })
                .collect();
            serde_json::to_string_pretty(&json!({ "groups": groups }))?
        }
        OutputFormat::Human => {
            let mut text = render_grouped_commands(filter);
            if text.is_empty() {
                text.push_str("(no commands)\n");
            }
            text
        }
    };
    Ok(RunOutput {
        rendered,
        exit_code: 0,
    })
}

/// Compatibility gate for `doctor`: interface version resolved (primary or
/// Linux driver/branch fallback), no expected-on-platform matrix entry
/// missing, and no expected-absent ID unexpectedly present. Expectations are
/// platform-aware (`DoctorPlatform`): Linux keeps the 620 shim matrix
/// semantics; Windows ignores Linux-absent optional rows and expects curated
/// Linux-only IDs to be absent. Legacy `all_resolved` is retained in JSON for
/// compatibility but is normally false because curated entries include
/// expected-absent IDs.
fn doctor_compat_ok(report: &nvoc_core::NvapiDoctorReport) -> bool {
    report.interface_version.is_some()
        && report.all_expected_resolved()
        && report.matrix_summary.unexpected_present.is_empty()
}

/// `doctor`: resolve every NVAPI interface nvoc depends on and report
/// availability. Meta command — no GPU discovery, no handler calls.
/// Human output groups resolved/missing; JSON output is the full curated +
/// matrix table for diffing across driver versions.
fn render_doctor_invocation(invocation: &Invocation) -> CliResult<RunOutput> {
    let report = nvoc_core::nvapi_doctor_report();
    let compat_ok = doctor_compat_ok(&report);
    let rendered = match invocation.output {
        OutputFormat::Json => {
            let entries: Vec<Value> = report
                .entries
                .iter()
                .map(|e| {
                    json!({
                        "name": e.name,
                        "id": format!("0x{:08X}", e.id),
                        "resolved": e.resolved,
                        "family": e.family,
                        "classification": e.classification.as_str(),
                    })
                })
                .collect();
            let matrix: Vec<Value> = report
                .matrix
                .iter()
                .map(|e| {
                    json!({
                        "name": e.name,
                        "id": format!("0x{:08X}", e.id),
                        "family": e.family,
                        "classification": e.classification.as_str(),
                        "resolved": e.resolved,
                        "curated": e.curated,
                    })
                })
                .collect();
            let summary = &report.matrix_summary;
            let all_resolved_note = if report.platform.is_linux() {
                "legacy gate: curated entries include Linux-absent IDs, so this is commonly false on Linux; use compat_ok / all_expected_resolved / matrix_drift for drift gating"
            } else {
                "legacy gate: curated entries include Linux-only/Linux-absent IDs, so this is commonly false outside Linux; use compat_ok / all_expected_resolved / matrix_drift for platform-aware drift gating"
            };
            serde_json::to_string_pretty(&json!({
                "interface_version": report.interface_version,
                "interface_version_source": report.interface_version_source,
                "interface_version_warning": report.interface_version_warning,
                "driver_version": report.driver_version,
                "build_branch": report.build_branch,
                "load_error": report.load_error,
                "platform": report.platform.as_str(),
                "compat_ok": compat_ok,
                "all_resolved": report.all_resolved(),
                "all_resolved_note": all_resolved_note,
                "all_expected_resolved": report.all_expected_resolved(),
                "matrix_drift": report.matrix_drift(),
                "missing": report.missing(),
                "expected_missing": report.expected_missing(),
                "entries": entries,
                "matrix_summary": {
                    "total": summary.total,
                    "resolved": summary.resolved,
                    "wrapped": summary.wrapped,
                    "unwrapped": summary.unwrapped,
                    "linux_absent": summary.linux_absent,
                    "shim_total": summary.shim_total,
                    "shim_resolved": summary.shim_resolved,
                    "linux_absent_resolved": summary.linux_absent_resolved,
                    "unexpected_missing": summary.unexpected_missing,
                    "unexpected_present": summary.unexpected_present,
                },
                "matrix": matrix,
                "exit_basis": "exit 0 iff interface_version resolved and no unexpected matrix missing/present",
            }))?
        }
        OutputFormat::Human => {
            let mut text = Vec::new();
            match (&report.interface_version, &report.load_error) {
                (Some(v), _) => text.push(format!("NVAPI interface: {v}")),
                (None, Some(err)) => text.push(format!("NVAPI unavailable: {err}")),
                (None, None) => text.push("NVAPI unavailable".to_string()),
            }
            if let Some(source) = report.interface_version_source {
                text.push(format!("Interface version source: {source}"));
            }
            if let Some(warning) = &report.interface_version_warning {
                text.push(format!("Interface version warning: {warning}"));
            }
            if let (Some(driver), Some(branch)) = (&report.driver_version, &report.build_branch) {
                text.push(format!("Driver: {driver} (branch {branch})"));
            }
            let (resolved, total) = (
                report.entries.iter().filter(|e| e.resolved).count(),
                report.entries.len(),
            );
            text.push(format!(
                "Curated interfaces resolved: {resolved}/{total}{}",
                if report.all_resolved() {
                    String::new()
                } else if report.platform.is_linux() {
                    " (includes expected Linux-absent IDs; see compat gate below)".to_string()
                } else {
                    " (includes Linux-only/Linux-absent IDs; see compat gate below)".to_string()
                }
            ));
            let s = &report.matrix_summary;
            text.push(format!(
                "Matrix platform: {} (expected-on-platform {}/{}; wrapped {}, unwrapped {}, \
                 linux_absent {}; unexpected missing {}, unexpected present {})",
                report.platform.as_str(),
                s.shim_resolved,
                s.shim_total,
                s.wrapped,
                s.unwrapped,
                s.linux_absent,
                s.unexpected_missing.len(),
                s.unexpected_present.len()
            ));
            text.push(format!(
                "Compat gate: {}",
                if compat_ok {
                    "OK".to_string()
                } else if report.interface_version.is_none() {
                    "FAIL (no interface version resolved)".to_string()
                } else {
                    "FAIL (matrix drift — see unexpected entries below)".to_string()
                }
            ));
            if !s.unexpected_missing.is_empty() {
                text.push(format!(
                    "Unexpected missing expected-shim IDs: {}",
                    s.unexpected_missing.join(", ")
                ));
            }
            if !s.unexpected_present.is_empty() {
                text.push(format!(
                    "Unexpectedly present platform-absent IDs: {}",
                    s.unexpected_present.join(", ")
                ));
            }
            if !report.expected_missing().is_empty() {
                text.push(format!(
                    "Expected-on-platform curated IDs missing: {}",
                    report.expected_missing().join(", ")
                ));
            }
            for entry in &report.entries {
                let marker = if entry.resolved { "ok " } else { "MISS" };
                text.push(format!(
                    "  [{marker}] {} (0x{:08X}) [{} / {}]",
                    entry.name,
                    entry.id,
                    entry.family,
                    entry.classification.as_str()
                ));
            }
            text.join("\n")
        }
    };
    Ok(RunOutput {
        rendered,
        exit_code: i32::from(!compat_ok),
    })
}

/// `nvapi-audit` option helper: validate and deduplicate `--only-family`
/// values in first-seen order, using the core catalog's family names.
fn nvapi_audit_families(invocation: &Invocation) -> Result<Vec<String>, String> {
    let mut families = Vec::new();
    for raw in invocation.options.get("only-family").into_iter().flatten() {
        if !nvoc_core::nvapi_audit::FAMILIES.contains(&raw.as_str()) {
            return Err(format!(
                "invalid family '{}': choices: {}",
                raw,
                nvoc_core::nvapi_audit::FAMILIES.join(", ")
            ));
        }
        if !families.contains(raw) {
            families.push(raw.clone());
        }
    }
    Ok(families)
}

/// `nvapi-audit` option helper: parse `--timeout SECS` (default 30 s,
/// finite and > 0).
fn nvapi_audit_timeout(invocation: &Invocation) -> Result<f64, String> {
    match option_one(invocation, "timeout") {
        None => Ok(nvoc_core::nvapi_audit::DEFAULT_TIMEOUT_SECS),
        Some(raw) => {
            let parsed = raw
                .trim()
                .parse::<f64>()
                .map_err(|_| format!("invalid --timeout {raw:?}: expected seconds"))?;
            if !parsed.is_finite() || parsed <= 0.0 {
                return Err("--timeout must be positive".to_string());
            }
            Ok(parsed)
        }
    }
}

/// `nvapi-audit` option helper: one GPU selector from the global
/// `-g/--gpu` (repeatable globally, but one report covers one GPU).
fn nvapi_audit_gpu(invocation: &Invocation) -> Result<String, String> {
    match invocation.gpu_specs.as_slice() {
        [] => Ok(nvoc_core::nvapi_audit::DEFAULT_GPU.to_string()),
        [single] => {
            let trimmed = single.trim();
            if trimmed.is_empty() {
                return Err("-g/--gpu selector must not be empty".to_string());
            }
            Ok(trimmed.to_string())
        }
        many => Err(format!(
            "nvapi-audit accepts only one -g/--gpu selector, got {}",
            many.len()
        )),
    }
}

fn nvapi_audit_usage(message: impl Into<String>) -> CliError {
    CliError::Exit {
        message: message.into(),
        code: nvoc_core::nvapi_audit::EXIT_USAGE,
    }
}

/// Build core audit options from the parsed invocation. The probe runner
/// re-invokes this same binary for each catalog entry, so the CLI path is
/// resolved from `current_exe()` (works for debug and release binaries) and
/// recorded in the report's `runner.cli`.
fn build_nvapi_audit_options(
    invocation: &Invocation,
) -> CliResult<nvoc_core::nvapi_audit::AuditOptions> {
    let only_family = nvapi_audit_families(invocation).map_err(nvapi_audit_usage)?;
    let timeout_s = nvapi_audit_timeout(invocation).map_err(nvapi_audit_usage)?;
    let gpu = nvapi_audit_gpu(invocation).map_err(nvapi_audit_usage)?;
    let cli = std::env::current_exe().map_err(|err| {
        nvapi_audit_usage(format!(
            "cannot resolve current executable path for probe subprocesses: {err}"
        ))
    })?;
    let out_dir = option_one(invocation, "out-dir")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(nvoc_core::nvapi_audit::DEFAULT_OUT_DIR));
    let tag = option_one(invocation, "tag").map(str::to_owned);
    let compare = option_one(invocation, "compare").map(std::path::PathBuf::from);
    let no_xid_check = option_bool(invocation, "no-xid-check", false)
        .map_err(|err| nvapi_audit_usage(err.to_string()))?;
    let skip_identity = option_bool(invocation, "skip-identity", false)
        .map_err(|err| nvapi_audit_usage(err.to_string()))?;
    Ok(nvoc_core::nvapi_audit::AuditOptions {
        cli,
        gpu,
        out_dir,
        tag,
        timeout_s,
        only_family,
        compare,
        no_xid_check,
        skip_identity,
    })
}

/// `nvapi-audit`: deterministic read-only NVAPI compatibility audit. Meta
/// command — no GPU target discovery or validation; the audit engine spawns
/// the hard-whitelisted read-only probe catalog against one GPU and writes
/// JSON + Markdown reports.
///
/// Output: `-O json` prints the report document raw (same schema as the
/// written JSON file); human prints the summary line + artifact paths.
/// `--list` prints the read-only probe catalog and non-executed mutating
/// catalog without touching the GPU. Exit codes follow the runner semantics:
/// 0 completed, 2 usage/baseline error, 3 ABORTED_XID, 4 unhealthy GPU,
/// 5 preflight/fault-guard failure.
fn render_nvapi_audit_invocation(invocation: &Invocation) -> CliResult<RunOutput> {
    let listing =
        option_bool(invocation, "list", false).map_err(|err| nvapi_audit_usage(err.to_string()))?;
    if listing {
        let families = nvapi_audit_families(invocation).map_err(nvapi_audit_usage)?;
        let filter = if families.is_empty() {
            None
        } else {
            Some(families.as_slice())
        };
        let rendered = nvoc_core::nvapi_audit::render_catalog_text(filter);
        // `RunOutput.rendered` is printed with `println!`, so strip the
        // catalog's own trailing newline to avoid an extra blank line.
        return Ok(RunOutput {
            rendered: rendered.trim_end_matches('\n').to_string(),
            exit_code: nvoc_core::nvapi_audit::EXIT_OK,
        });
    }

    let options = build_nvapi_audit_options(invocation)?;
    let outcome = nvoc_core::nvapi_audit::run(&options).map_err(CliError::from)?;
    let rendered = match invocation.output {
        OutputFormat::Json => serde_json::to_string_pretty(&outcome.report).map_err(|err| {
            nvapi_audit_usage(format!("cannot serialize audit report JSON: {err}"))
        })?,
        OutputFormat::Human => outcome.output_lines().join("\n"),
    };
    Ok(RunOutput {
        rendered,
        exit_code: outcome.exit_code,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    pub backend: BackendChoice,
    pub output: OutputFormat,
    pub no_color: bool,
    /// `--nvml-path`: explicit NVML library path (Windows: nvml.dll file;
    /// Linux: libnvidia-ml.so.1 file or directory). Also injected into
    /// `nvoc_core::dll_path::NVML_PATH_ENV` at parse time so core's NVML
    /// resolution picks it up (GUI/pynvoc use the env directly).
    pub nvml_path: Option<String>,
    /// `--nvapi-path`: explicit NVAPI library override (Windows: search-path
    /// directory or nvapi64.dll file; Linux: libnvidia-api.so.1 file or
    /// directory). Injected into `nvoc_core::dll_path::NVAPI_PATH_ENV` at
    /// parse time.
    pub nvapi_path: Option<String>,
    pub gpu_specs: Vec<String>,
    pub command: Option<Command>,
    pub positionals: Vec<String>,
    options: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone)]
pub struct RunOutput {
    pub rendered: String,
    pub exit_code: i32,
}

#[derive(Debug, Clone)]
struct TargetResult {
    gpu_id: Option<u32>,
    backend: &'static str,
    ok: bool,
    output: Option<Value>,
    error: Option<String>,
}

#[derive(Debug, Clone)]
struct Execution {
    function: &'static str,
    command: Command,
    backend: String,
    warnings: Vec<String>,
    results: Vec<TargetResult>,
}

impl Execution {
    fn has_errors(&self) -> bool {
        self.results.iter().any(|result| !result.ok)
    }
}

pub fn parse_args<I, S>(args: I) -> CliResult<Invocation>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut argv = vec!["nvoc-cli".to_string()];
    argv.extend(args.into_iter().map(Into::into));

    // Root help (`nvoc-cli` bare, or `--help`/`-h` with no command token) is
    // hand-rendered grouped by family; per-command help stays clap-rendered.
    let user_argv = &argv[1..];
    let help_requested =
        user_argv.is_empty() || user_argv.iter().any(|t| t == "--help" || t == "-h");
    if help_requested && command_hint_from_argv(user_argv).is_none() {
        // Hand-rendered help: init the color state ourselves (the main.rs
        // init only runs after a successful parse, which this path skips).
        let no_color =
            argv.iter().any(|arg| arg == "--no-color") || std::env::var_os("NO_COLOR").is_some();
        nvoc_cli_common::color::init(no_color);
        return Err(CliError::RootHelp(render_root_help()));
    }

    let command_hint = command_hint_from_argv(&argv[1..]);
    let mut cli = cli_command(command_hint);
    if argv.iter().any(|arg| arg == "--no-color") || std::env::var_os("NO_COLOR").is_some() {
        cli = cli.color(ColorChoice::Never);
    }

    let matches = match cli.try_get_matches_from(argv) {
        Ok(matches) => matches,
        Err(err) => return Err(CliError::Clap(err)),
    };

    let (command_name, command_matches) = matches
        .subcommand()
        .ok_or_else(|| CliError::new("missing function name"))?;
    let parsed_command = parse_command(command_name)?;
    let command = Some(parsed_command);
    let backend = if command_matches.get_flag("nvapi") {
        BackendChoice::Nvapi
    } else if command_matches.get_flag("nvml") {
        BackendChoice::Nvml
    } else {
        BackendChoice::Auto
    };
    let output = command_matches
        .get_one::<String>("output")
        .map_or(Ok(OutputFormat::Human), |raw| parse_output_format(raw))?;
    let no_color = command_matches.get_flag("no-color");
    let nvml_path = command_matches.get_one::<String>("nvml-path").cloned();
    let nvapi_path = command_matches.get_one::<String>("nvapi-path").cloned();
    // 注入 env(core 的 dll_path 解析读 env 而非传参——GUI/pynvoc 不经 CLI,
    // 用同一开关即可)。parse_args 返回前完成,先于任何后端 discovery;
    // edition 2024 下 set_var 为 unsafe,此处进程启动期单线程,安全。
    // SAFETY: single-threaded process startup; no other threads read these
    // vars concurrently at this point.
    unsafe {
        if let Some(path) = &nvml_path {
            std::env::set_var(nvoc_core::dll_path::NVML_PATH_ENV, path);
        }
        if let Some(path) = &nvapi_path {
            std::env::set_var(nvoc_core::dll_path::NVAPI_PATH_ENV, path);
        }
    }
    let gpu_specs = command_matches
        .get_many::<String>("gpu")
        .map(|values| values.cloned().collect())
        .unwrap_or_default();
    let positionals = parsed_command
        .positional_args()
        .iter()
        .filter_map(|arg| command_matches.get_one::<String>(arg.id).cloned())
        .collect();
    let mut options = collect_named_options(command_matches, parsed_command.allowed_options());
    // Non-global command options given BEFORE the command token live on the
    // root ArgMatches. `nvapi-audit` accepts its options anywhere on the
    // command line, so merge the root values instead of silently dropping
    // them (global options are already propagated by clap).
    if parsed_command == Command::NvapiAudit && command_hint.is_some() {
        for (name, values) in collect_named_options(&matches, parsed_command.allowed_options()) {
            options.entry(name).or_insert(values);
        }
    }

    let invocation = Invocation {
        backend,
        output,
        no_color,
        nvml_path,
        nvapi_path,
        gpu_specs,
        command,
        positionals,
        options,
    };

    validate_invocation(&invocation)?;
    Ok(invocation)
}

fn validate_invocation(invocation: &Invocation) -> CliResult<()> {
    let command = invocation
        .command
        .ok_or_else(|| CliError::new("missing function name"))?;

    // `list`, `doctor` and `nvapi-audit` are meta commands: they read no GPU
    // targets through the normal backend pipeline and ignore --nvapi/--nvml.
    if !matches!(
        command,
        Command::List | Command::Doctor | Command::NvapiAudit
    ) {
        let supported = command.adapters();
        match invocation.backend {
            BackendChoice::Nvapi if !supported.contains(&BackendAdapter::Nvapi) => {
                return Err(CliError::new(format!(
                    "{} does not support --nvapi",
                    command.name()
                )));
            }
            BackendChoice::Nvml if !supported.contains(&BackendAdapter::Nvml) => {
                return Err(CliError::new(format!(
                    "{} does not support --nvml",
                    command.name()
                )));
            }
            _ => {}
        }
    }

    let (min_args, max_args) = command.arity();
    // --import-csv replaces the positional single-point mode entirely: the CSV
    // path carries the payload, so the 2 required positionals are waived (and
    // must not be mixed in).
    let (min_args, max_args) = if command == Command::SetPublicVftablePointOffset
        && invocation.options.contains_key("import-csv")
    {
        if !invocation.positionals.is_empty() {
            return Err(CliError::new(
                "set-public-vftable-point-offset: positional args cannot be combined with --import-csv",
            ));
        }
        (0, 0)
    } else {
        (min_args, max_args)
    };
    if invocation.positionals.len() < min_args || invocation.positionals.len() > max_args {
        let expected = if min_args == max_args {
            min_args.to_string()
        } else {
            format!("{min_args}..={max_args}")
        };
        return Err(CliError::new(format!(
            "{} expects {expected} positional args, got {}",
            command.name(),
            invocation.positionals.len()
        )));
    }

    for option in invocation.options.keys() {
        if !command.allowed_options().contains(&option.as_str()) {
            return Err(CliError::new(format!(
                "--{option} is not valid for {}",
                command.name()
            )));
        }
    }

    // Protocol/library bound: the melonVolt entry carries six payload dwords
    // (slots 0..5). Reject malformed or out-of-payload indices early.
    if matches!(
        command,
        Command::SetVoltRailLimit | Command::ResetVoltRailLimit
    ) && option_one(invocation, "slot")
        .is_some_and(|raw| raw.parse::<usize>().map(|v| v >= 6).unwrap_or(true))
    {
        return Err(CliError::new(
            "--slot out of range: melonVolt payload slots are 0..5",
        ));
    }

    if command == Command::ResetFanSpeed
        && option_one(invocation, "fan").is_some_and(|fan| !fan.eq_ignore_ascii_case("all"))
        && invocation.backend != BackendChoice::Nvml
    {
        return Err(CliError::new(
            "reset-fan-speed with a specific --fan requires --nvml; NVAPI resets all coolers",
        ));
    }

    if command == Command::NvapiAudit {
        nvapi_audit_families(invocation).map_err(CliError::new)?;
        nvapi_audit_timeout(invocation).map_err(CliError::new)?;
        // `--list` never runs a probe and ignores the GPU selector (matching
        // the standalone runner's catalog-only path).
        if !option_bool(invocation, "list", false)? {
            nvapi_audit_gpu(invocation).map_err(CliError::new)?;
        }
    }

    Ok(())
}

fn parse_output_format(raw: &str) -> CliResult<OutputFormat> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "human" => Ok(OutputFormat::Human),
        "json" => Ok(OutputFormat::Json),
        other => Err(CliError::new(format!(
            "invalid output format {other:?}; expected human or json"
        ))),
    }
}

/// Power-channel value grammar (set-pwr-cur-limit): the plain number is the
/// channel's natural big unit — amperes on OCP current channels, watts on
/// the board-power row (both ×1000 = the raw driver unit) — and a `ma`/`mw`
/// suffix (case-insensitive) is the raw integer in that same driver unit,
/// whatever it is.
fn parse_power_channel_value(raw: &str) -> CliResult<u32> {
    let raw = raw.trim();
    let lower = raw.to_ascii_lowercase();
    if lower.ends_with("ma") || lower.ends_with("mw") {
        return raw[..raw.len() - 2]
            .trim()
            .parse::<u32>()
            .map_err(|e| CliError::new(format!("invalid raw value: {e}")));
    }
    let big: f64 = raw
        .parse()
        .map_err(|e| CliError::new(format!("invalid value: {e}")))?;
    if !big.is_finite() || big < 0.0 {
        return Err(CliError::new(format!("invalid value: {raw}")));
    }
    let scaled = big * 1000.0;
    if !scaled.is_finite() || scaled > u32::MAX as f64 {
        return Err(CliError::new(format!(
            "value {raw} overflows the raw u32 driver range"
        )));
    }
    Ok(scaled.round() as u32)
}

/// ExtendedLimits power-command channel: 0..=31 (the packet mask is 32 bits;
/// nvapi-rs validates the same bound). Live, only channel 0 carries data.
fn parse_power_command_channel(invocation: &Invocation) -> CliResult<u8> {
    let Some(raw) = option_one(invocation, "channel") else {
        return Ok(0);
    };
    let channel: u8 = raw
        .trim()
        .parse()
        .map_err(|_| CliError::new(format!("invalid --channel value {raw:?} (0..31)")))?;
    if channel > 31 {
        return Err(CliError::new(format!(
            "--channel {channel} out of range (the power-command mask is 32 bits, 0..31)"
        )));
    }
    Ok(channel)
}

/// ExtendedLimits power-command selector: observed (0xF8, the observed-only
/// readback command) | request (0xFE, the writable request/lease that xOCD
/// drives; live unit mW), or the raw dword.
fn parse_power_command_selector(raw: &str) -> CliResult<u32> {
    let lower = raw.trim().to_ascii_lowercase();
    match lower.as_str() {
        "observed" | "0xf8" | "248" => Ok(0xF8),
        "request" | "0xfe" | "254" => Ok(0xFE),
        other => Err(CliError::new(format!(
            "invalid --command {other:?}; expected observed (0xF8) or request (0xFE)"
        ))),
    }
}

/// JSON shape shared by get-power-command / set-power-command: the raw cell
/// plus the derived mW/W view on the request command (0xFE — the one whose
/// live unit is known: the board power in mW). `unset` marks the
/// 0xFFFFFFFF xOCD sentinel.
fn power_command_json(channel: u8, command: u32, value: u32, applied: bool) -> Value {
    let name = match command {
        0xF8 => "observed",
        0xFE => "request",
        _ => "unknown",
    };
    let unset = value == u32::MAX;
    let mut out = json!({
        "channel": channel,
        "command": name,
        "command_raw": command,
        "value": value,
        "unset": unset,
    });
    if applied {
        out["applied"] = json!(true);
    }
    if command == 0xFE && !unset {
        out["value_mW"] = json!(value);
        out["value_W"] = json!(value as f64 / 1000.0);
    }
    out
}

/// Temperature-sim input lane (`set/reset-thermal-channel-override` (state in get-thermal-channels `inputs`), the mVolt+
/// "Thermal inputs" surface): control-view state joined with the
/// get-thermal-channels primary mapping for the per-channel role labels
/// (the 0/1 GPU↔hotspot order is generation-dependent — 2070 flips it).
fn thermal_inputs_json(
    state: &NvapiThermalInputState,
    primaries: Option<&NvapiThermalChannelSnapshot>,
) -> Value {
    const TYPE_NAMES: [&str; 5] = [
        "GPU_AVG",
        "GPU_MAX(hotspot)",
        "BOARD",
        "MEMORY(vram)",
        "PWR_SUPPLY",
    ];
    let role_of = |ch: usize| -> Option<&'static str> {
        primaries.and_then(|snap| {
            snap.info
                .primary
                .iter()
                .position(|slot| slot.is_some_and(|i| i as usize == ch))
                .and_then(|ty| TYPE_NAMES.get(ty).copied())
        })
    };
    json!({
        "supported": true,
        "channel_mask": format!("0x{:08X}", state.channel_mask),
        "channels": state.channels.iter().map(|c| json!({
            "channel": c.channel,
            "role": role_of(c.channel),
            "applied": c.applied,
            "sim_c": c.sim_c,
        })).collect::<Vec<_>>(),
        "hint": "settable set = channels 0..5 (mVolt UI map [1,3,4,5,2,0]); set-thermal-channel-override arms one, reset-thermal-channel-override restores the real sensor",
    })
}

/// `--channel` parser for the thermal-channel-override lane: the settable set
/// is the six mVolt UI-mapped driver channels (0..5).
fn parse_thermal_input_channel(raw: &str) -> CliResult<usize> {
    let ch = parse_usize(raw, "--channel")?;
    if ch > 5 {
        return Err(CliError::new(format!(
            "--channel {ch} out of range (temperature-sim inputs are 0..5; on RTX50: 0=GPU_MAX/hotspot 1=GPU_AVG 2=VRAM, 3..5 aux)"
        )));
    }
    Ok(ch)
}

fn parse_command(raw: &str) -> CliResult<Command> {
    // Naming-compat aliases: the per-pstate baseVoltage SET predates the
    // "legacy overvolt" GET naming; alias keeps the get/set pair obvious.
    let raw = match raw {
        "set-legacy-overvolt-uv" => "set-legacy-gpc-rail-overvolt-limit",
        _ => raw,
    };
    command_specs()
        .iter()
        .find(|(_, spec)| spec.name == raw)
        .map(|(command, _)| *command)
        .ok_or_else(|| CliError::new(format!("unknown function {raw:?}")))
}

fn command_hint_from_argv(argv: &[String]) -> Option<Command> {
    let mut index = 0;
    while index < argv.len() {
        let token = argv[index].as_str();
        if token == "--" {
            return None;
        }
        if option_takes_value(token) {
            index += 2;
            continue;
        }
        if let Ok(command) = parse_command(token) {
            return Some(command);
        }
        index += 1;
    }
    None
}

fn option_takes_value(token: &str) -> bool {
    matches!(
        token,
        "-g" | "-O"
            | "--gpu"
            | "--output"
            | "--domain"
            | "--pstate"
            | "--fan"
            | "--policy"
            | "--policy-index"
            | "--slot"
            | "--channel"
            | "--command"
            | "--out-dir"
            | "--tag"
            | "--timeout"
            | "--only-family"
            | "--compare"
    )
}

fn cli_command(command_hint: Option<Command>) -> ClapCommand {
    let mut command = ClapCommand::new("nvoc-cli")
        .version(env!("CARGO_PKG_VERSION"))
        .about("Focused command-line wrapper for nvoc-core")
        .arg_required_else_help(true)
        .disable_help_subcommand(true)
        .arg(
            Arg::new("gpu")
                .short('g')
                .long("gpu")
                .value_name("GPU_ID")
                .action(ArgAction::Append)
                .global(true)
                .help("GPU selector; repeat for multiple GPUs"),
        )
        .arg(
            Arg::new("nvapi")
                .long("nvapi")
                .action(ArgAction::SetTrue)
                .conflicts_with("nvml")
                .global(true)
                .help("Force the NVAPI backend"),
        )
        .arg(
            Arg::new("nvml")
                .long("nvml")
                .action(ArgAction::SetTrue)
                .conflicts_with("nvapi")
                .global(true)
                .help("Force the NVML backend"),
        )
        .arg(
            Arg::new("nvml-path")
                .long("nvml-path")
                .value_name("PATH")
                .global(true)
                .help("Explicit NVML library path (overrides NVOC_NVML_PATH / auto-probe). Windows: nvml.dll (legacy drivers keep it outside the DLL search path, e.g. ...\\NVSMI\\nvml.dll); Linux: libnvidia-ml.so.1 file (or its directory)"),
        )
        .arg(
            Arg::new("nvapi-path")
                .long("nvapi-path")
                .value_name("PATH")
                .global(true)
                .help("Explicit NVAPI library override (overrides NVOC_NVAPI_PATH). Windows: directory (or nvapi64.dll file) inserted into the DLL search path; Linux: libnvidia-api.so.1 file (or its directory), preloaded so the SONAME lookup hits it"),
        )
        .arg(
            Arg::new("output")
                .short('O')
                .long("output")
                .value_name("FORMAT")
                .value_parser(["human", "json"])
                .default_value("human")
                .global(true)
                .help("Output format"),
        )
        .arg(
            Arg::new("no-color")
                .long("no-color")
                .action(ArgAction::SetTrue)
                .global(true)
                .help("Disable ANSI color output"),
        );

    if let Some(command_hint) = command_hint {
        for option in command_hint.allowed_options() {
            // --freq/--volt are subcommand-ONLY options on the three
            // slot/mode-selecting commands (set / both resets): the plane
            // they pick decides the OFFSET positional's unit (MHz vs mV) or
            // which plane a reset clears. The root registration below
            // exists so command-specific options can be given BEFORE the
            // command token, but options are COLLECTED from the subcommand
            // matches — a non-global root arg is silently dropped there. A
            // dropped --volt would silently turn a +25 mV voltage intent
            // into a +25 MHz slot-0 frequency write (or a both-planes reset
            // instead of volt-only), so refuse the root form outright (clap:
            // unexpected argument) instead of silently misinterpreting it.
            if matches!(
                command_hint,
                Command::SetPrivateFreqDomainGlobalOffset
                    | Command::ResetPrivateFreqDomainGlobalOffset
                    | Command::ResetPrivateVftableOffset
            ) && matches!(*option, "freq" | "volt")
            {
                continue;
            }
            command = command.arg(command_specific_arg(option));
        }
    }

    for nvoc_command in all_commands() {
        command = command.subcommand(clap_subcommand(nvoc_command));
    }
    command
}

fn command_specific_arg(name: &'static str) -> Arg {
    match name {
        "domains" => Arg::new("domains")
            .long("domains")
            .value_name("DOMAINS")
            .action(ArgAction::Set)
            .help("Comma-separated profile domains to capture: clock-offsets, clk-domain-offsets, private-vf-offsets, public-vftable, voltage, volt-rails, power, thermal, fan, toprels-ratios, locked-clocks, vfp-locks (default: all except locked-clocks)"),
        "note" => Arg::new("note")
            .long("note")
            .value_name("TEXT")
            .action(ArgAction::Set)
            .help("Free-form note stored with the profile / stock snapshot"),
        "dry-run" => Arg::new("dry-run")
            .long("dry-run")
            .action(ArgAction::SetTrue)
            .help("Print the plan (or the import result) without writing anything"),
        "no-verify" => Arg::new("no-verify")
            .long("no-verify")
            .action(ArgAction::SetTrue)
            .help("Skip the post-apply read-back verification"),
        "no-rollback" => Arg::new("no-rollback")
            .long("no-rollback")
            .action(ArgAction::SetTrue)
            .help("Do NOT restore the pre-apply snapshot when a domain fails"),
        "rebase" => Arg::new("rebase")
            .long("rebase")
            .action(ArgAction::SetTrue)
            .help("Re-bind the profile to this GPU despite a hardware-fingerprint drift (VBIOS flash / subsystem change); refresh the baseline afterwards"),
        "on-conflict" => Arg::new("on-conflict")
            .long("on-conflict")
            .value_name("POLICY")
            .action(ArgAction::Set)
            .help("profile-import name-conflict policy: skip (default), overwrite, rename"),
        "purpose" => Arg::new("purpose")
            .long("purpose")
            .value_name("TEXT")
            .action(ArgAction::Set)
            .help("Purpose text embedded in the exported package"),
        "profile-root" => Arg::new("profile-root")
            .long("profile-root")
            .value_name("DIR")
            .action(ArgAction::Set)
            .help("Profile store root (default: <PROGRAMDATA>/nvoc/profiles on Windows, $XDG_CONFIG_HOME/nvoc/profiles or /etc/nvoc/profiles on Linux)"),
        "verbose" => Arg::new("verbose")
            .long("verbose")
            .action(ArgAction::SetTrue)
            .help("Verbose mode. get-vbios: runs the full detail decoder (merges the retired --enable-detail-parser / --maxwell-vftable-decode) — Pascal+ VP ladder, Maxwell/Kepler Boost 2.0 V/F ladder, power/thermal/fan/DCB/memory/falcon/identity, plus the structural layer (PCI/NPDS image chain, per-family power policy/channels, rail/VFE REL ceiling + evaluated VMIN, GV HAL clock ranges, five-table fan channels; GB20x SHA384 object-directory integrity + override profiles). get-status/get-public-vftable: VFP table, raw power-monitor descriptors, D-Notifier D1-D5 cap table"),
        "bank" => Arg::new("bank")
            .long("bank")
            .value_name("BANK")
            .help("ClockClient V/F-points bank selector (0 or 1; default 0)"),
        "domain" => Arg::new("domain")
            .long("domain")
            .value_name("DOMAIN")
            .action(ArgAction::Append)
            .global(true)
            .help("Domain selector, meaning depends on the command: clock domain (core/memory/processor/video), gpu|acoustic (set-temp-limit NVML path), core|mem (set-legacy-freq), gpc|xbar|msd|sys|pwr_uproc|disp|mem|gpc_pre_oc|gpc_oc (private-vftable commands; canonical ClkVfDomainHint vocabulary — legacy 'host' is rejected rather than aliasing msd), or a 0-3 clock-domain index (get-pstate-lock; 0=GPC/core, 2=memory)"),
        "output-csv" => Arg::new("output-csv")
            .long("output-csv")
            .value_name("PATH")
            .action(ArgAction::Set)
            .help("get-public-vftable: write the single-domain curve to this CSV file (voltage,frequency,delta,default_frequency) instead of the JSON dump; requires --domain"),
        "import-csv" => Arg::new("import-csv")
            .long("import-csv")
            .value_name("PATH")
            .action(ArgAction::Set)
            .help("set-public-vftable-point-offset: apply a whole CSV curve (voltage,frequency,delta,default_frequency) instead of a single point; takes no positionals (see --domain)"),
        "pstate" => Arg::new("pstate")
            .long("pstate")
            .value_name("PSTATE")
            .action(ArgAction::Append)
            .global(true)
            .help("P-State such as P0 or P2"),
        "fan" => Arg::new("fan")
            .long("fan")
            .value_name("FAN")
            .action(ArgAction::Append)
            .global(true)
            .help("Fan/cooler target: all, 0, 1, or 2"),
        "policy" => Arg::new("policy")
            .long("policy")
            .value_name("POLICY")
            .action(ArgAction::Append)
            .global(true)
            .help("Fan control policy, default manual. NVML: manual, auto (= continuous, temperature-driven). NVAPI: those plus perf, discrete, hybrid, software (silent-ODT), default, default32"),
        "policy-index" => Arg::new("policy-index")
            .long("policy-index")
            .value_name("INDEX")
            .action(ArgAction::Set)
            .help("TGP power-policy table index (default: driver-resolved target index from get-public-power-limit --nvapi tgp_range — no hardcoded index 2)"),
        "channel" => Arg::new("channel")
            .long("channel")
            .value_name("CHANNEL")
            .action(ArgAction::Set)
            .help("ExtendedLimits power-command channel (0..31; only channel 0 carries data on Pascal/Ada)"),
        "command" => Arg::new("command")
            .long("command")
            .value_name("COMMAND")
            .action(ArgAction::Set)
            .help("ExtendedLimits power-command selector: observed (0xF8, observed-only readback) | request (0xFE, writable request/lease). Only these two commands are accepted by the parser (the handler also tolerates 0xF7, which this CLI does not expose)."),
        "infer-missing-field" => Arg::new("infer-missing-field")
            .long("infer-missing-field")
            .action(ArgAction::SetTrue)
            .global(true)
            .help("Fill driver-unmaintained VFP fields (public: default = current − delta on Pascal/Turing; private: PASCAL ONLY — voltage from the public grid + default/current semantic remap; Turing's private table is fully populated)"),
        "indexed" => Arg::new("indexed")
            .long("indexed")
            .action(ArgAction::SetTrue)
            .global(true)
            .help("Preserve hardware VFP indices"),
        "feedback" => Arg::new("feedback")
            .long("feedback")
            .action(ArgAction::SetTrue)
            .global(true)
            .help("Enable feedback for VFP voltage lock"),
        "start" => Arg::new("start")
            .long("start")
            .action(ArgAction::SetTrue)
            .help("Start the driver-side (OEM) OC scanner; it runs in the background and applies the resulting V/F offsets itself (no console progress output)"),
        "stop" => Arg::new("stop")
            .long("stop")
            .action(ArgAction::SetTrue)
            .help("Stop the driver-side OC scanner"),
        "revert" => Arg::new("revert")
            .long("revert")
            .action(ArgAction::SetTrue)
            .help("Revert the OC applied by the driver-side scanner (restore the pre-scan curve)"),
        "status" => Arg::new("status")
            .long("status")
            .action(ArgAction::SetTrue)
            .help("Query the last OC scanner run status (Ok = idle/has-result; error = busy/not-supported)"),
        "set-type" => Arg::new("set-type")
            .long("set-type")
            .value_name("TYPE")
            .action(ArgAction::Set)
            .help("SetPrivateForcedPstateLockUser type (0/1/2 all force-lock; none release; default 2 = nvapioc convention)"),
        "all" => Arg::new("all")
            .long("all")
            .action(ArgAction::SetTrue)
            .global(true)
            .help("List all display IDs instead of only connected display IDs"),
        "percent" => Arg::new("percent")
            .long("percent")
            .action(ArgAction::SetTrue)
            .help("Fan speed mode: VALUE is a percentage 0-100 (default)"),
        "rpm" => Arg::new("rpm")
            .long("rpm")
            .action(ArgAction::SetTrue)
            .help("Fan speed mode: VALUE is physical RPM (NVAPI-only, private FanCoolerSetControl)"),
        "offset" => Arg::new("offset")
            .long("offset")
            .action(ArgAction::SetTrue)
            .help("Volt-rail limit mode: VALUE is a microvolt offset (default)"),
        "target" => Arg::new("target")
            .long("target")
            .action(ArgAction::SetTrue)
            .help("Volt-rail limit mode: VALUE is an absolute target in millivolts"),
        "expect-type" => Arg::new("expect-type")
            .long("expect-type")
            .value_name("TYPE")
            .action(ArgAction::Set)
            .help("Require the rail control entry to report this type (e.g. 3 = 5090 MSVDD µV offset); omit to skip the guard"),
        "temporary" => Arg::new("temporary")
            .long("temporary")
            .action(ArgAction::SetTrue)
            .help("Restore the pre-write control snapshot before returning (safe XBar experiment mode; see xbar.txt safety recipe)"),
        "freq-mode" => Arg::new("freq-mode")
            .long("freq-mode")
            .action(ArgAction::SetTrue)
            .help("kHz frequency offset mode (same as public VFP freqDeltaKHz; this is the DEFAULT — flag is an explicit alias. Reaches xbar/msd domains unlike the public API)"),
        "dump-records" => Arg::new("dump-records")
            .long("dump-records")
            .action(ArgAction::SetTrue)
            .help("get-private-vftable: attach the raw GetStatus records (488B modern / 76B Volta-legacy) and emit a per-offset dword slot map (value range, distinct count, i32 range when signed, exact cross-slot correlations) plus a hex dump of the first record — the layout-discovery tool for generation-specific record slots (e.g. Blackwell's +0x64 signed µV voltage offset)"),
        "slot" => Arg::new("slot")
            .long("slot")
            .value_name("SLOT")
            .action(ArgAction::Set)
            .help("set/reset-temp-limit --nvapi: thermal-policy slot 0..15 whose throttle curve to write/restore (TARGET RMW lane; RTX 50: 0=GPU wall 87C / 1=Hotspot 105C / 4=Memory 105C; Turing: 2=target-temp wall [65,81,88], bypasses the Allowed soft wall). set-volt-rail-limit: melonVolt payload dword 0..5 (0 = the uV offset; 1 = VBIOS max wall offset, user A/B; 2 = VRM max wall offset; 3 = VMIN/min-hold offset, P100/582.41-pinned; 4/5 = firmware-opaque payload dwords). ClkDomains family (set/reset-private-freq-domain-global-offset): RAW record dword 0-7, never remapped; semantic --freq/--volt resolve by runtime record type from clk_domain_field_slots() (type 0x0F → freq=VALUES[2]/volt=VALUES[4], legacy → 0/1; the privateId==0 layout (0x0F → 1/3) is reported but not auto-detected; raw --slot integers undergo no MHz/mV conversion). reset-private-vftable-offset: 0 = freq plane (mode-0 kHz offsets), 1 = volt plane (mode-1 raw values)"),
        "freq" => Arg::new("freq")
            .long("freq")
            .action(ArgAction::SetTrue)
            .conflicts_with_all(["volt", "slot"])
            .help("Semantic alias for the FREQUENCY plane (the DEFAULT): VALUE is the signed frequency offset in MHz (khz/kilohertz suffix accepted). Slot is resolved from the runtime record type via clk_domain_field_slots(): type 0x0F → VALUES[2], legacy → VALUES[0]; the privateId==0 variant is reported as an ambiguity and not auto-detected"),
        "volt" => Arg::new("volt")
            .long("volt")
            .action(ArgAction::SetTrue)
            .conflicts_with_all(["freq", "slot"])
            .help("Semantic alias for the VOLTAGE plane: VALUE is the per-domain V/F-curve VOLTAGE addend in mV or <N>uv (single-rail arbitration: final voltage = MAX over domains of built-in curve + domain offset). Slot is resolved from the runtime record type via clk_domain_field_slots(): type 0x0F → VALUES[4], legacy → VALUES[1]; the privateId==0 variant (0x0F → VALUES[3]) is reported as an ambiguity and not auto-detected"),
        "raw" => Arg::new("raw")
            .long("raw")
            .action(ArgAction::SetTrue)
            .help("Write VALUE as the raw f-offset control value (mode 1) verbatim"),
        "raw-converted" => Arg::new("raw-converted")
            .long("raw-converted")
            .action(ArgAction::SetTrue)
            .help("Translate VALUE (a MHz target) to a raw f-offset control value via the universal g(def) prior"),
        "min" => Arg::new("min")
            .long("min")
            .value_name("MIN_MHZ")
            .action(ArgAction::Set)
            .help("Perf min-frequency cap in MHz (defaults to MAX_MHZ); both bounds are clamped by the driver"),
        "curve" => Arg::new("curve")
            .long("curve")
            .value_name("IDX")
            .action(ArgAction::Set)
            .help("Fan-curve slot index (0-3; default 0)"),
        "pff-curve" => Arg::new("pff-curve")
            .long("pff-curve")
            .value_name("TEMP:MHZ,...")
            .action(ArgAction::Set)
            .help("set-temp-limit --nvapi: PFF throttle curve, fan-curve style \"temp:freq_mhz,temp:freq_mhz,temp:freq_mhz\" (1-3 points, strictly increasing temp; uiT{1,2,3}OCY — 10/40-series lane; RTX 50 desktop refuses this family, use --slot (TARGET RMW lane))"),
        "remove-tdp-limit" => Arg::new("remove-tdp-limit")
            .long("remove-tdp-limit")
            .action(ArgAction::SetTrue)
            .help("set-temp-limit --nvapi: also set bRemoveTdpLimit on the policy entry (strip the TDP-based throttle alongside the temp wall)"),
        "cooler" => Arg::new("cooler")
            .long("cooler")
            .value_name("IDX")
            .action(ArgAction::Set)
            .help("Cooler index (0-31; default 0 — see get-fan-info --nvapi for the presence mask)"),
        "background-on" => Arg::new("background-on")
            .long("background-on")
            .action(ArgAction::SetTrue)
            .help("Enable the background OC scanner (0x06DC7CE8)"),
        "background-off" => Arg::new("background-off")
            .long("background-off")
            .action(ArgAction::SetTrue)
            .help("Disable the background OC scanner"),
        "incomplete" => Arg::new("incomplete")
            .long("incomplete")
            .action(ArgAction::SetTrue)
            .help("Query the last INCOMPLETE OC-scanner run's partial results (0xBE371D0A)"),
        "mode" => Arg::new("mode")
            .long("mode")
            .value_name("MODE")
            .action(ArgAction::Set)
            .help("Whisper Mode 2.0 acoustic mode: quieter, quiet, or balanced (or 0/1/2); on reset-private-vftable-offset: freq or raw (clear only that mode's offsets; default both on the whole-bank path, mode-0 freq only when --domain is given — same plane as --freq/--volt and --slot 0/1); on set-vbios-override: file (default — whole-image `vbios` value, vix lane) or patch (mVolt direct lane — romOverride wildcard fragment for the cap byte); on set-vbios-payload/reset-vbios-payload: hot (per-GPU unbind/bind), reload (rmmod+modprobe), or none (files only — default for set, reload for reset)"),
        "out" => Arg::new("out")
            .long("out")
            .value_name("FILE")
            .action(ArgAction::Set)
            .help("get-vbios: write the VBIOS image to FILE (e.g. vbios.rom); set-vbios-override --mode file: with --dry-run, write the patched image to FILE without touching the registry; profile-export: output package path (.nvocprofile.json, default ./nvoc-profiles.nvocprofile.json)"),
        "dump-dir" => Arg::new("dump-dir")
            .long("dump-dir")
            .value_name("DIR")
            .action(ArgAction::Set)
            .help("get-vbios-override: dump the raw registry surfaces per adapter into DIR (vbios.bin, session-vbios.bin, romOverride-NN.bin, manifest.json with SHA256 and per-image checksums). Read-only; works with the GPU in code 43. set-vbios-override: snapshot the just-written registry state into DIR immediately after the write and BEFORE --auto-apply rollback — the forensic copy of a rejected image"),
        "max-runs" => Arg::new("max-runs")
            .long("max-runs")
            .value_name("N")
            .action(ArgAction::Set)
            .help("diff-vbios: cap the number of recorded byte-diff runs (default 2048, 0 = unlimited); runs_total still reports the full count"),
        "dump" => Arg::new("dump")
            .long("dump")
            .action(ArgAction::SetTrue)
            .help("Print the full BIT token table + Fermi-model raw blocks instead of the brief summary"),
        "input" => Arg::new("input")
            .short('i')
            .long("input")
            .value_name("FILE")
            .action(ArgAction::Set)
            .help("Parse a local VBIOS ROM dump instead of reading the live GPU image (offline mode: no NvAPI, works on Linux)"),
        "flags" => Arg::new("flags")
            .long("flags")
            .value_name("BITS")
            .action(ArgAction::Set)
            .help("Extra bits ORed into the byte@+4 flags word of the private pstates table (bit1 = RM apply flag)"),
        "immediate" => Arg::new("immediate")
            .long("immediate")
            .action(ArgAction::SetTrue)
            .help("Apply the ECC configuration change now instead of deferring it to the next reboot (Immediate mode support is hardware-dependent)"),
        "activate" => Arg::new("activate")
            .long("activate")
            .action(ArgAction::SetTrue)
            .help("set-fan-curve: historically switched the cooler policy to TemperatureContinuous in the same transaction; now REFUSED for safety because the NDA control block has no policy field and TemperatureContinuous+level-0 would pin 0% duty (bit0=1) instead of enabling curve mode"),
        "experimental" => Arg::new("experimental")
            .long("experimental")
            .action(ArgAction::SetTrue)
            .help("set-vfe-var: explicit opt-in for the experimental, crash-documented VFE write lane (also requires boost 0% and the identity gate)"),
        "force" => Arg::new("force")
            .long("force")
            .action(ArgAction::SetTrue)
            .help("set-power-command: bypass the safety envelope (board default × 2, floor 1 W). The write still only moves the echo layer (GET/NVML/nvidia-smi readback), not load-time enforcement. set/reset-subdomain-freq-ratio: override the soft gates — write an un-enabled ratio arm (live control record = 0) or a ratio below the lowest tested landing (0x1199). Never overrides the zero-ratio or non-carrier hard rejects. restart-display-driver: required acknowledgement for the disruptive global display-driver restart. set-vbios-override --image: override the PCI device-ID mismatch check against the enumerated adapter (recorded as a warning). build-vbios-module: override the source-tree-vs-installed-driver version mismatch check"),
        "src" => Arg::new("src")
            .long("src")
            .value_name("DOMAIN")
            .action(ArgAction::Set)
            .help("subdomain-freq-ratio: source domain of the TopRels edge (default 0 = GPC)"),
        "dst" => Arg::new("dst")
            .long("dst")
            .value_name("DOMAIN")
            .action(ArgAction::Set)
            .help("subdomain-freq-ratio: destination domain of the TopRels edge (default 1 = XBAR)"),
        "index" => Arg::new("index")
            .long("index")
            .value_name("IDX")
            .action(ArgAction::Set)
            .help("subdomain-freq-ratio: address the TopRels relation by table index directly (overrides --src/--dst; see get-subdomain-freq-ratio --table)"),
        "kmd" => Arg::new("kmd")
            .long("kmd")
            .action(ArgAction::SetTrue)
            .conflicts_with("channel")
            .conflicts_with("command")
            .help("set-power-command: KERNEL wall raise via the kmd lane (pmxdrv). The positional becomes the target wall in watts; the command runs the full one-shot cycle (service register -> chain walk -> arm select (root: UPPER+tgp / board: window max+percent) -> lease -> verify -> unregister). Admin + --force required; pmxdrv.sys ships embedded (windows x64) or via --pmxdrvpath; the wall field is volatile; hard cap 500 W"),
        "pmxdrvpath" => Arg::new("pmxdrvpath")
            .long("pmxdrvpath")
            .value_name("FILE")
            .help("set-power-command --kmd: optional path to pmxdrv.sys (defaults to the embedded Intel2019 signed build, windows x64)"),
        "port" => Arg::new("port")
            .long("port")
            .value_name("N")
            .action(ArgAction::Set)
            .help("get/set-i2c: access port id"),
        "address" => Arg::new("address")
            .long("address")
            .value_name("0xXX")
            .action(ArgAction::Set)
            .help("get/set-i2c: 7-bit slave address (default 0x2F)"),
        "register" => Arg::new("register")
            .long("register")
            .value_name("0xXX[,0xYY...]")
            .action(ArgAction::Set)
            .help("get/set-i2c: register address byte(s) sent before the payload"),
        "len" => Arg::new("len")
            .long("len")
            .value_name("N")
            .action(ArgAction::Set)
            .help("get-i2c: number of bytes to read (default 1)"),
        "scan-ports" => Arg::new("scan-ports")
            .long("scan-ports")
            .num_args(0..=2)
            .value_names(["START", "END"])
            .help("get-i2c: probe a port range instead of an address range (pair with --address of a device you know answers, e.g. --address 0x50); no values = 0-15 (driver accepts u8; 0-2 = DDC per AB convention, >=3 = access ports, 0xFF = driver auto-probe)"),
        "scan" => Arg::new("scan")
            .long("scan")
            .num_args(0..=2)
            .value_names(["START", "END"])
            .help("get-i2c: probe a 7-bit address range for responding slaves instead of a single read; no values = full standard range (0x08-0x77), one value = start..0x77, two values = start..end"),
        "speed" => Arg::new("speed")
            .long("speed")
            .value_name("KHZ")
            .action(ArgAction::Set)
            .help("get/set-i2c: bus speed 3/10/33/100/200/400 kHz (default driver default)"),
        "ddc" => Arg::new("ddc")
            .long("ddc")
            .action(ArgAction::SetTrue)
            .help("get/set-i2c: address the DDC port instead of the communication port"),
        "display-mask" => Arg::new("display-mask")
            .long("display-mask")
            .value_name("0xX")
            .action(ArgAction::Set)
            .help("get/set-i2c: 24-bit display mask (default 0x1; ports 0-2 auto-map to DDC mask bits on the Ex path). Bits above 0xFFFFFF are rejected"),
        "unsafe" => Arg::new("unsafe")
            .long("unsafe")
            .action(ArgAction::SetTrue)
            .help("set-private-vftable-{point,range}-offset on a server Pascal dual-plane card: write the ONE addressed plane instead of the default paired write (both planes converged, safe order). Single-plane writes are your responsibility: plane B > plane A feeds the GPU a non-monotonic table and soft-hangs it"),
        "power-max-w" => Arg::new("power-max-w")
            .long("power-max-w")
            .value_name("W")
            .action(ArgAction::Set)
            .help("set-vbios-override: target power ceiling in watts (nvidia-smi Max Power Limit source; the P+0x2C power-budget cap entry). --mode file patches the image + checksum + writes the `vbios` whole-image value; --mode patch writes a wildcard romOverride fragment for the same byte. Admin; consumed at the next driver init"),
        "power-min-w" => Arg::new("power-min-w")
            .long("power-min-w")
            .value_name("W")
            .action(ArgAction::Set)
            .help("set-vbios-override (both modes): TGP/board cap entry MIN in watts (entry+2, the same P+0x2C cap entry as --power-max-w). The driver requires min<=default<=max, so raise --power-default/--power-max-w with it; values are passed through verbatim (no safety clamp)"),
        "power-default" => Arg::new("power-default")
            .long("power-default")
            .value_name("W")
            .action(ArgAction::Set)
            .help("set-vbios-override (both modes): TGP/board cap entry DEFAULT/avg in watts (entry+6, same cap entry as --power-max-w; the value NVAPI/`get-pwr-cur-info` reports as default). Pair with --power-max-w (and --power-min-w if needed) so min<=default<=max holds"),
        "power-policy" => Arg::new("power-policy")
            .long("power-policy")
            .value_name("INDEX:MIN,DEFAULT,MAX")
            .action(ArgAction::Set)
            .help("set-vbios-override (both modes): override any `get-pwr-cur-info` Policies row's min/default/max. INDEX = the row index (VBIOS power-policy row = NVAPI Policies index); values use the row's display unit (power rows W, current rows A); use '-' or an empty field to skip, e.g. '2:100,150,350' or '2::,350'. The final triple must satisfy min<=default<=max (driver consistency). 3x Turing/Ampere/Ada only; GB20x/Pascal fail closed"),
        "ocp-amps" => Arg::new("ocp-amps")
            .long("ocp-amps")
            .value_name("A")
            .action(ArgAction::Set)
            .help("set-vbios-override --mode patch: NVVDD OCP current ceiling in amps — locates the kind-10 (NVVDD OCP) row in the live image's power-policy table and writes a wildcard romOverride fragment (mA units). If the image has no kind-10 row (GB20x often), the error lists every row (kind/max-offset/default) for manual --patch"),
        "append" => Arg::new("append")
            .long("append")
            .action(ArgAction::SetTrue)
            .conflicts_with("overwrite")
            .help("set-vbios-override --mode patch (default behavior): merge by offset — existing romOverride fragments are KEPT (e.g. mVolt's OCP patches), same-offset fragments replaced by yours; the report shows kept/replaced/added counts"),
        "overwrite" => Arg::new("overwrite")
            .long("overwrite")
            .action(ArgAction::SetTrue)
            .help("set-vbios-override --mode patch: wipe the ENTIRE existing romOverride chain (00..FF + 000..999) and write only your fragments — use when the old chain is known-bad"),
        "nvvdd-ocp-amps-default" => Arg::new("nvvdd-ocp-amps-default")
            .long("nvvdd-ocp-amps-default")
            .value_name("A")
            .action(ArgAction::Set)
            .help("set-vbios-override --mode patch: NVVDD OCP DEFAULT current in amps — patches the same kind-10 row's default field (the min..DEFAULT..max triple; companion of --ocp-amps which sets the max)"),
        "volt-rel-mv" => Arg::new("volt-rel-mv")
            .long("volt-rel-mv")
            .value_name("MV")
            .action(ArgAction::Set)
            .help("set-vbios-override: NVVDD REL (runtime ceiling, temperature-derated curve) target in mV — file mode patches the curve equation's max clamp (+7); patch mode writes wildcard romOverride fragments for the same bytes. Stock 5060 Ti clamp 900..1120 mV"),
        "volt-alt-mv" => Arg::new("volt-alt-mv")
            .long("volt-alt-mv")
            .value_name("MV")
            .action(ArgAction::Set)
            .help("set-vbios-override: NVVDD ALT/OP (backup ceiling) target in mV — the stock equation on GB20x is a small increment constant (e.g. +20 mV), so the value you pass REPLACES the equation clamp/value, not an increment"),
        "volt-ov-mv" => Arg::new("volt-ov-mv")
            .long("volt-ov-mv")
            .value_name("MV")
            .action(ArgAction::Set)
            .help("set-vbios-override: NVVDD OV (fixed ceiling = the driver's Vrm Max Wall, follow-OV constant) target in mV — stock 5060 Ti 1200 mV. This is the wall mVolt's Voltage page shows as 'OV' with theoretical max 1280"),
        "volt-vmin-mv" => Arg::new("volt-vmin-mv")
            .long("volt-vmin-mv")
            .value_name("MV")
            .action(ArgAction::Set)
            .help("set-vbios-override: NVVDD VMIN (evaluated @+0x13) target in mV — stock is a min/max tree (state 'stock', driver computes it); a value pins the root clamp"),
        "patch" => Arg::new("patch")
            .long("patch")
            .value_name("OFFSET=HEX")
            .action(ArgAction::Append)
            .help("set-vbios-override --mode patch: raw wildcard fragment, repeatable — write HEX bytes (LE) at image OFFSET, e.g. --patch 0x57B2E=98929800 (mVolt's 5060 Ti sample offsets: 0x57B2E / 0x57B30 board-power trio, 0x57B94). Bypasses all auto-location"),
        "image" => Arg::new("image")
            .long("image")
            .value_name("FILE")
            .action(ArgAction::Set)
            .help("set-vbios-override: write an externally patched VBIOS image (.rom, vix editor output) as-is instead of auto-patching power"),
        "thermal-temps" => Arg::new("thermal-temps")
            .long("thermal-temps")
            .value_name("INDEX:C1,C2,C3")
            .action(ArgAction::Append)
            .help("set-vbios-override (both modes): thermal-policy wall patch, repeatable — write three 1/32C cells of entry INDEX, e.g. --thermal-temps 0:95,95,95 (TU106 #0 class1 [89/89/89] = the primary throttle wall). Sane range -60..200 C"),
        "factory-clock" => Arg::new("factory-clock")
            .long("factory-clock")
            .value_name("INDEX:MHZ")
            .action(ArgAction::Append)
            .help("set-vbios-override (both modes): factory boost clock patch, repeatable — P+0x98 clocks table entry INDEX to MHZ (TU106 clocks[1]=1650 MHz is the rated boost; this is the first-order server-card P0 ceiling patch)"),
        "factory-offset" => Arg::new("factory-offset")
            .long("factory-offset")
            .value_name("INDEX:MHZ")
            .action(ArgAction::Append)
            .help("set-vbios-override (both modes): factory clock offset patch, repeatable — P+0x98 offsets table entry INDEX to signed MHZ (TU106 offsets[1]=+45 MHz)"),
        "factory-flag" => Arg::new("factory-flag")
            .long("factory-flag")
            .value_name("TABLE:INDEX:VALUE")
            .action(ArgAction::Append)
            .help("set-vbios-override/set-vbios-payload (both modes): write a P+0x98 factory-clock entry's flag byte — TABLE = clocks|clock or offsets|offset, INDEX = 0..1, VALUE = 0x.. or decimal u8 (raw, no clamp). The frequency writers (--factory-clock/--factory-offset) preserve this byte; on T10/P100 the record flags are 0 (table inert), TU106 clocks[1]/offsets[0] are 1. Use this to enable/disable an entry explicitly"),
        "pascal-profile" => Arg::new("pascal-profile")
            .long("pascal-profile")
            .value_name("ID:L1[,L2[,L3]]")
            .action(ArgAction::Append)
            .help("set-vbios-override (both modes): Pascal VP profile limits by ID (0x.. or decimal; e.g. 0x0f = P0, 0x0e = P1, 0x07 = P8) in MHz — generic form of --pascal-p0 (raw = MHz/2, display = raw×2). Single value = all three limits; repeatable for multiple profiles"),
        "vp-profile" => Arg::new("vp-profile")
            .long("vp-profile")
            .value_name("ID:L1[,L2[,L3]]")
            .action(ArgAction::Append)
            .help("set-vbios-override/set-vbios-payload (both modes): Turing+/Ampere/Ada VP profile limits by ID (0x.. or decimal; 0x0f = P0, 0x0e = P1, 0x07 = P8) in MHz — generic form of --vp-p0 (raw = MHz/4, display = raw×4). Writes the ID in EVERY VP table present; single value = all three limits; repeatable for multiple profiles"),
        "fan-max" => Arg::new("fan-max")
            .long("fan-max")
            .value_name("CH[:LEVEL]")
            .action(ArgAction::Append)
            .help("set-vbios-override (both modes): force a fan channel's curve to a fixed duty (default = the card's own level_maximum = 100%) at all three curve temps, RPMs raised to the rated rpm_maximum, zero-RPM removed — the high-power-vBIOS cooling rescue"),
        "perf-cf-target" => Arg::new("perf-cf-target")
            .long("perf-cf-target")
            .value_name("INDEX:RAW")
            .action(ArgAction::Append)
            .help("set-vbios-override (both modes): PERF_CF controller target_raw rewrite (u32, semantic follows kind: 1 = temp-step threshold, 3 = uV voltage cap — TU106 #5 kind3 1200000 = the 1.2V VMAX). See get-vbios --verbose perf_cf"),
        "perf-cf-policy" => Arg::new("perf-cf-policy")
            .long("perf-cf-policy")
            .value_name("INDEX:ON|OFF")
            .action(ArgAction::Append)
            .help("set-vbios-override (both modes): PERF_CF policy active-bit (flags 0x80) set/clear"),
        "pascal-ladder" => Arg::new("pascal-ladder")
            .long("pascal-ladder")
            .value_name("MHZ")
            .action(ArgAction::Set)
            .help("set-vbios-override (both modes): GP100 (P100) ladder top lift — every ladder entry at the current max frequency is rewritten to MHZ (Pascal fixed-point MHz x 2^15); P100's ladder-only VP table has no profiles so this is its P0 lane"),
        "vp-ladder-max" => Arg::new("vp-ladder-max")
            .long("vp-ladder-max")
            .value_name("MHZ")
            .action(ArgAction::Set)
            .help("set-vbios-override (both modes): Turing+/Ampere/Ada VP ladder top lift — every ladder entry at the current max frequency is rewritten to MHZ in EVERY VP table present (the Windows live image is one bank/one table; a full-flash dump carries two banks/two tables). Two 14-bit MHz copies at bits[13:0]/[27:14]; bits[28:31] preserved; bit15 is part of the high copy, not a flag. V/F curve top (does not move get-pstate-freq-range alone; combine with --vp-p0 for the profile); --pascal-ladder is the Pascal fixed-point variant"),
        "pascal-p0" => Arg::new("pascal-p0")
            .long("pascal-p0")
            .value_name("L1[,L2[,L3]]")
            .action(ArgAction::Set)
            .help("set-vbios-override (both modes): Pascal VPState P0 limits in MHz — patches the P0 profile's three limit_raw cells (raw = MHz/2; display = raw×2) in the VP table; P104-100/P102 mining cards = GP104 profiles variant (P100 ladder-only is a separate lane). Single value = all three limits"),
        "vp-p0" => Arg::new("vp-p0")
            .long("vp-p0")
            .value_name("L1[,L2[,L3]]")
            .action(ArgAction::Set)
            .help("set-vbios-override (both modes): Turing+/Ampere/Ada VPState P0 limits in MHz — patches the P0 profile's three limit_raw cells in EVERY VP table present (the live image is one bank/one table; a full-flash dump two banks/two tables). raw = MHz/4 (display = raw×4; T10 P0 raw 397 -> 1588 ~= NVML P0 Core Max 1590, P8 raw 161 -> 644 ~= 645). This is a profile limiter, not the only range source: raise --vp-ladder-max first so every table's ladder/P-State view is >= the profile. --pascal-p0 is the Pascal raw = MHz/2 variant. Single value = all three limits"),
        "vf-offset-range" => Arg::new("vf-offset-range")
            .long("vf-offset-range")
            .value_name("MIN,MAX")
            .action(ArgAction::Set)
            .help("set-vbios-override (both modes): patch the V/F-offset GLOBAL GATE in BIT_C[2] CLK_DOMAIN (GV HAL row), not the VPState P0 profile. Writes the row's signed i16 freqDeltaMin/Max (row+3/+5, MHz) so the driver exposes runtime NVAPI/Afterburner V/F offset control. Stock is commonly 0,0 = no offset allowed; GV100 Tuner Studio uses -500,500. Works on Turing/Ampere/Ada (v0x35/v0x40 tables) and Pascal GP100/P100 (v0x10; domain 0 only). Default domain 0 = GPC. Only the i16 encoding domain is checked (no safety clamp); min > max is rejected. After the gate, apply the actual offset with the existing NVAPI lane (e.g. set-pstate-global-freq-offset / set-clock-offset)"),
        "vf-domain" => Arg::new("vf-domain")
            .long("vf-domain")
            .value_name("N")
            .action(ArgAction::Set)
            .help("set-vbios-override --vf-offset-range: CLK_DOMAIN row index (GV HAL order 0=GPC, 1=XBAR, 2=DRAM, 3=SYS, 4=HUB, 5=VID, 6=PWR, 7=DISP, 8=PCIEGEN, 9=HOST). Default 0 = GPC (the core V/F curve). Only rows that store a delta range (range_stored) are writable; fail closed otherwise"),
        "auto-apply" => Arg::new("auto-apply")
            .long("auto-apply")
            .action(ArgAction::SetTrue)
            .help("set-vbios-override (both modes): run the device-manager disable/enable cycle right after the write, poll the devnode problem code, and roll back THIS command's registry changes (previous vbios bytes + previous romOverride chain) automatically on code 43. Also reports the driver's Session\\vbiosSource (00 = override active, 07 = flash): disable/enable only reloads the override in GSP firmware mode — default driver mode still needs a full Windows restart"),
        "failsafe" => Arg::new("failsafe")
            .long("failsafe")
            .value_name("SECS")
            .action(ArgAction::Set)
            .num_args(0..=1)
            .default_missing_value("15")
            .help("set-vbios-override (both modes): after a healthy reinit print a press-Y confirm with the given timeout (default 15s) — a black screen means no Y arrives and the write rolls back automatically (same restore path as --auto-apply)"),
        "device" => Arg::new("device")
            .long("device")
            .value_name("BDF")
            .action(ArgAction::Set)
            .help("linux vbios lane: target GPU PCI address (0000:03:00.0, as /proc/driver/nvidia/gpus lists); default = the only GPU when exactly one is present"),
        "payload" => Arg::new("payload")
            .long("payload")
            .value_name("FILE")
            .action(ArgAction::Set)
            .help("set-vbios-payload: stage a prebuilt payload .bin (skips the dump+patch stage; still reconciled against the GSP receiver contract — warnings only)"),
        "yes" => Arg::new("yes")
            .long("yes")
            .action(ArgAction::SetTrue)
            .help("set-vbios-payload --mode hot: proceed even though /dev/nvidia* is held by running processes (they will be killed or the unbind hangs — stop them instead)"),
        "source" => Arg::new("source")
            .long("source")
            .value_name("TREE")
            .action(ArgAction::Set)
            .help("build-vbios-module: open-gpu-kernel-modules source tree matching the INSTALLED driver version exactly (version.mk is checked against anchors)"),
        "jobs" => Arg::new("jobs")
            .long("jobs")
            .value_name("N")
            .action(ArgAction::Set)
            .help("build-vbios-module: parallel make jobs (default 8)"),
        "install" => Arg::new("install")
            .long("install")
            .action(ArgAction::SetTrue)
            .help("build-vbios-module: copy every built .ko into /usr/lib/modules/$(uname -r)/updates/vbios-override/ and run depmod -a (updates/ wins on the next modprobe)"),
        "reload" => Arg::new("reload")
            .long("reload")
            .action(ArgAction::SetTrue)
            .help("build-vbios-module --install: rmmod/modprobe the nvidia stack right after install (kills any GPU session on that driver)"),
        "out-dir" => Arg::new("out-dir")
            .long("out-dir")
            .value_name("DIR")
            .action(ArgAction::Set)
            .help("nvapi-audit: output directory for JSON/Markdown reports (default: ./nvapi-compat-audit)"),
        "tag" => Arg::new("tag")
            .long("tag")
            .value_name("TAG")
            .action(ArgAction::Set)
            .help("nvapi-audit: optional tag included in report filenames (e.g. gb10-driver620)"),
        "timeout" => Arg::new("timeout")
            .long("timeout")
            .value_name("SECS")
            .action(ArgAction::Set)
            .allow_hyphen_values(true)
            .help("nvapi-audit: per-probe timeout in seconds (default: 30; must be > 0)"),
        "only-family" => Arg::new("only-family")
            .long("only-family")
            .value_name("FAMILY")
            .action(ArgAction::Append)
            .value_parser([
                "info",
                "meta",
                "power",
                "clock",
                "vfp",
                "thermal-fan",
                "voltage",
                "perf",
            ])
            .help("nvapi-audit: run only probes in this family; repeatable. Choices: info, meta, power, clock, vfp, thermal-fan, voltage, perf"),
        "list" => Arg::new("list")
            .long("list")
            .action(ArgAction::SetTrue)
            .help("nvapi-audit: print the read-only probe catalog and non-executed mutating catalog, then exit"),
        "compare" => Arg::new("compare")
            .long("compare")
            .value_name("BASELINE_JSON")
            .action(ArgAction::Set)
            .help("nvapi-audit: diff verdicts/status of this run against a previous report JSON"),
        "no-xid-check" => Arg::new("no-xid-check")
            .long("no-xid-check")
            .action(ArgAction::SetTrue)
            .help("nvapi-audit: disable the Linux kernel-log or Windows Event Log fault guard (Linux non-root fallback when journalctl/dmesg are unreadable); CLI output is still scanned for reset markers"),
        "skip-identity" => Arg::new("skip-identity")
            .long("skip-identity")
            .action(ArgAction::SetTrue)
            .help("nvapi-audit: skip CLI identity capture (get-info/doctor) and use a GPU-selector slug; nvidia-smi health check still runs"),
        _ => unreachable!("unknown command-specific option {name}"),
    }
}

fn clap_subcommand(command: Command) -> ClapCommand {
    let mut subcommand = ClapCommand::new(command.name()).about(command.about());
    // Zero-arg invocation prints the FULL help (including every option)
    // instead of a terse usage line that hides the options — the error
    // usage line only lists missing positionals, which made e.g.
    // `set-fan-rpm` (no args) not show --cooler at all.
    let (min_args, _) = command.arity();
    if min_args > 0 {
        subcommand = subcommand.arg_required_else_help(true);
    }
    // Naming-compat alias: pairs the per-pstate baseVoltage SET with the
    // "legacy overvolt" GET naming (same operation, Maxwell-era path).
    if command == Command::SetLegacyGpcRailOvervoltLimit {
        subcommand = subcommand.alias("set-legacy-overvolt-uv");
    }
    for (index, positional) in command.positional_args().iter().enumerate() {
        let arg = positional_arg(*positional, index < min_args);
        // --import-csv replaces the positional single-point payload; see
        // validate_invocation for the matching arity waiver.
        let arg = if command == Command::SetPublicVftablePointOffset {
            arg.required(false).required_unless_present("import-csv")
        } else {
            arg
        };
        subcommand = subcommand.arg(arg);
    }
    for option in command.allowed_options() {
        subcommand = subcommand.arg(command_specific_arg(option));
    }
    subcommand
}

fn positional_arg(spec: PositionalArg, required: bool) -> Arg {
    let mut arg = Arg::new(spec.id)
        .value_name(spec.value_name)
        .help(spec.help)
        .required(required)
        .num_args(1)
        .allow_hyphen_values(spec.allow_hyphen_values);

    if let Some(parser) = possible_values_parser(spec.value_kind) {
        arg = arg.value_parser(parser).ignore_case(true);
    }

    arg
}

fn possible_values_parser(kind: PositionalValueKind) -> Option<PossibleValuesParser> {
    match kind {
        PositionalValueKind::Free => None,
        PositionalValueKind::ApiRestrictionApi => Some(PossibleValuesParser::new([
            PossibleValue::new("app-clocks").alias("application-clocks"),
            PossibleValue::new("auto-boost").alias("autoboost"),
        ])),
        PositionalValueKind::ApiRestrictionState => Some(PossibleValuesParser::new([
            PossibleValue::new("open"),
            PossibleValue::new("restricted"),
        ])),
        PositionalValueKind::Bool => Some(PossibleValuesParser::new([
            PossibleValue::new("on").aliases(["true", "yes", "1"]),
            PossibleValue::new("off").aliases(["false", "no", "0"]),
        ])),
        PositionalValueKind::Pstate => Some(PossibleValuesParser::new([
            PossibleValue::new("P0").alias("0"),
            PossibleValue::new("P1").alias("1"),
            PossibleValue::new("P2").alias("2"),
            PossibleValue::new("P3").alias("3"),
            PossibleValue::new("P4").alias("4"),
            PossibleValue::new("P5").alias("5"),
            PossibleValue::new("P6").alias("6"),
            PossibleValue::new("P7").alias("7"),
            PossibleValue::new("P8").alias("8"),
            PossibleValue::new("P9").alias("9"),
            PossibleValue::new("P10").alias("10"),
            PossibleValue::new("P11").alias("11"),
            PossibleValue::new("P12").alias("12"),
            PossibleValue::new("P13").alias("13"),
            PossibleValue::new("P14").alias("14"),
            PossibleValue::new("P15").alias("15"),
        ])),
    }
}

fn collect_named_options(
    matches: &clap::ArgMatches,
    allowed_options: &[&'static str],
) -> BTreeMap<String, Vec<String>> {
    let mut options = BTreeMap::new();
    for name in allowed_options {
        match *name {
            "indexed"
            | "infer-missing-field"
            | "feedback"
            | "all"
            | "verbose"
            | "temporary"
            | "immediate"
            | "dry-run"
            | "no-verify"
            | "no-rollback"
            | "rebase"
            | "freq-mode"
            | "raw"
            | "raw-converted"
            | "start"
            | "stop"
            | "revert"
            | "status"
            | "background-on"
            | "background-off"
            | "incomplete"
            | "activate"
            | "percent"
            | "rpm"
            | "offset"
            | "dump"
            | "target"
            | "freq"
            | "volt"
            | "dump-records"
            | "auto-apply"
            | "append"
            | "overwrite"
            | "force"
            | "kmd"
            | "ddc"
            | "unsafe"
            | "remove-tdp-limit"
            | "yes"
            | "install"
            | "reload"
            | "experimental"
            | "list"
            | "no-xid-check"
            | "skip-identity" => {
                if matches.get_flag(name) {
                    options.insert(name.to_string(), vec!["true".to_string()]);
                }
            }
            _ => {
                if let Some(values) = matches.get_many::<String>(name) {
                    options.insert(name.to_string(), values.cloned().collect());
                }
            }
        }
    }
    options
}

pub fn run_invocation(invocation: &Invocation) -> CliResult<RunOutput> {
    // Fresh last-error ledger per command run — the recorded NVAPI status
    // failures annotate `supported: false` outputs below, and a stale one
    // from earlier work on this thread would mislead.
    nvoc_core::clear_status_error();
    // Meta command: no GPU targets, no per-GPU Execution scaffolding.
    if invocation.command == Some(Command::List) {
        return render_list_invocation(invocation);
    }
    // Meta command: interface-resolution probe, no GPU targets either.
    if invocation.command == Some(Command::Doctor) {
        return render_doctor_invocation(invocation);
    }
    // Meta command: native deterministic NVAPI compatibility audit (spawns
    // its own read-only probe catalog; no target discovery here).
    if invocation.command == Some(Command::NvapiAudit) {
        return render_nvapi_audit_invocation(invocation);
    }
    // Linux B′ 车道四命令：GPU 无关系统级命令（/proc + /sys + 文件面 +
    // 少量 shell），绕开 target 发现；平台门在 renderer 内。
    if matches!(
        invocation.command,
        Some(Command::BuildVbiosModule)
            | Some(Command::GetVbiosPayloadStatus)
            | Some(Command::ResetVbiosPayload)
            | Some(Command::SetVbiosPayload)
    ) {
        return render_linux_vbios_payload_invocation(invocation);
    }
    // GPU 无关命令（纯 SetupDi + 注册表，vix loader unload 语义）：GPU 代码
    // 43 / 驱动拒载 override 时 NVAPI 枚举死路，reset 必须绕开 target 发现。
    // set --image 同理（外部镜像直写不需要 live GPU）。Windows-only（注册表
    // 车道无 POSIX 等价物）。
    #[cfg(windows)]
    {
        if invocation.command == Some(Command::ResetVbiosOverride) {
            return render_reset_vbios_override_invocation(invocation);
        }
        // --dump-dir 只读取证：code 43 时 NVAPI live 读面不可用，注册表
        // 值仍可 dump（SetupDi + devreg），必须绕开 target 发现。
        if invocation.command == Some(Command::GetVbiosOverride)
            && invocation.options.contains_key("dump-dir")
        {
            return render_vbios_override_dump_invocation(invocation);
        }
        if invocation.command == Some(Command::SetVbiosOverride)
            && invocation.options.contains_key("image")
        {
            return render_set_vbios_override_image_invocation(invocation);
        }
    }
    #[cfg(not(windows))]
    {
        if invocation.command == Some(Command::ResetVbiosOverride)
            || (invocation.command == Some(Command::SetVbiosOverride)
                && invocation.options.contains_key("image"))
        {
            return Err(CliError::new(
                "vbios registry override: Windows-only (SetupDi + devreg lane; no POSIX equivalent)",
            ));
        }
    }

    let execution = execute(invocation)?;
    let rendered = match invocation.output {
        OutputFormat::Human => output::format_human(&execution),
        OutputFormat::Json => {
            let mut value = output::execution_to_json(&execution);
            output::annotate_last_error(&mut value);
            serde_json::to_string(&value)?
        }
    };
    Ok(RunOutput {
        rendered,
        exit_code: i32::from(execution.has_errors()),
    })
}

fn execute(invocation: &Invocation) -> CliResult<Execution> {
    let command = invocation
        .command
        .ok_or_else(|| CliError::new("missing function name"))?;

    // get-vbios -i <file>: offline ROM parsing. Short-circuits before any
    // GPU discovery so it works with NvAPI unavailable and on Linux; every
    // decoder below is a pure function over the image bytes.
    if command == Command::GetVbios
        && let Some(path) = invocation
            .options
            .get("input")
            .and_then(|v| v.first())
            .filter(|p| !p.is_empty())
    {
        return execute_get_vbios_file(invocation, command, path);
    }

    // diff-vbios <LEFT> <RIGHT>: 纯离线字节差分，不需要 GPU/NVAPI。
    if command == Command::DiffVbios {
        return execute_diff_vbios(invocation, command);
    }

    // set-power-command --kmd:内核功率墙原子流。系统级(无 GPU backend、
    // 无 NVAPI 依赖的入口),在 backend 机器前短路。
    if command == Command::SetPowerCommand && invocation.options.contains_key("kmd") {
        return execute_set_power_command_kmd(invocation, command);
    }

    match invocation.backend {
        BackendChoice::Nvapi => execute_backend(invocation, command, BackendAdapter::Nvapi),
        BackendChoice::Nvml => execute_backend(invocation, command, BackendAdapter::Nvml),
        BackendChoice::Auto => execute_auto(invocation, command),
    }
}

/// Invocation-level mutation predicate: mostly `Command::is_mutating`, with
/// OemOcScanner's read-only actions (--status / --incomplete) carved out so
/// their auto fallback keeps the non-mutating path. Conservative default: any
/// unparseable/ambiguous action counts as mutating.
fn invocation_may_mutate(invocation: &Invocation) -> bool {
    let Some(command) = invocation.command else {
        return false;
    };
    if command == Command::OemOcScanner {
        let mutating_action = ["start", "stop", "revert", "background-on", "background-off"]
            .iter()
            .any(|opt| invocation.options.contains_key(*opt));
        return mutating_action;
    }
    command.is_mutating()
}

/// GPU ids whose NVAPI per-target attempt failed; `None` means at least one
/// failure carried no gpu_id (Once/Aggregate command) so a targeted fallback
/// is not addressable.
fn failed_nvapi_gpu_ids(execution: &Execution) -> Option<Vec<u32>> {
    let mut ids = Vec::new();
    for result in &execution.results {
        if !result.ok {
            match result.gpu_id {
                Some(id) if !ids.contains(&id) => ids.push(id),
                Some(_) => {}
                None => return None,
            }
        }
    }
    Some(ids)
}

/// Merge an NVML fallback that was run for `failed_ids` into the NVAPI
/// execution: successful NVAPI outcomes are preserved verbatim, failed NVAPI
/// target rows are replaced by the corresponding NVML target row, and any
/// unmatched NVML rows are appended. Warnings record the original failure.
fn merge_nvapi_with_nvml_fallback(
    mut nvapi: Execution,
    nvml: Execution,
    failed_ids: &[u32],
    command: Command,
) -> Execution {
    let nvapi_errors = summarize_errors(&nvapi);
    for nvml_result in nvml.results {
        if let Some(id) = nvml_result.gpu_id
            && let Some(pos) = nvapi
                .results
                .iter()
                .position(|r| r.gpu_id == Some(id) && !r.ok)
        {
            nvapi.results[pos] = nvml_result;
            continue;
        }
        nvapi.results.push(nvml_result);
    }
    nvapi.backend = "auto".to_string();
    let mut warning = format!(
        "NVAPI attempt for {} failed on GPU(s) {failed_ids:?}; fell back to NVML \
         only for those targets",
        command.name()
    );
    if nvapi.has_errors() {
        warning.push_str(&format!(
            "; NVML fallback was also unsuccessful for the remaining failure(s): {nvapi_errors}"
        ));
    }
    nvapi.warnings.insert(0, warning);
    nvapi
}

fn execute_auto(invocation: &Invocation, command: Command) -> CliResult<Execution> {
    if command == Command::GetGpuList {
        return execute_list_gpus_auto(invocation);
    }

    let supports_nvapi = command.adapters().contains(&BackendAdapter::Nvapi);
    let supports_nvml = command.adapters().contains(&BackendAdapter::Nvml);

    // Where a command advertises both backends, honour its preferred default
    // before falling back. Commands that prefer NVML (e.g. GetTempLimit)
    // short-circuit straight to the NVML path on auto; the NVAPI branch stays
    // reachable via an explicit `--nvapi`.
    //
    // Resilience: when the NVML-preferred attempt cannot serve the command at
    // all (NVML unavailable — `discover(Nvml)` hard-errors, or the degraded
    // `discover(Both)` leaves no NVML-backed target), fall back to the NVAPI
    // branch instead of hard-failing. This preserves the NVML-preferred default
    // on machines where NVML is available and only rescues the no-NVML case.
    // `execute_backend` returns `Err` solely for discovery/no-applicable-target
    // failures; per-target runtime errors are captured in the `Ok` Execution, so
    // this fallback never masks a genuine NVML query failure on a working NVML.
    let may_mutate = invocation_may_mutate(invocation);
    if supports_nvml && command.auto_preferred_backend() == BackendAdapter::Nvml {
        return match execute_backend(invocation, command, BackendAdapter::Nvml) {
            Ok(execution) => Ok(execution),
            Err(nvml_err) if supports_nvapi && !may_mutate => {
                let mut execution = execute_backend(invocation, command, BackendAdapter::Nvapi)?;
                execution.warnings.insert(
                    0,
                    format!("NVML preferred backend failed; fell back to NVAPI: {nvml_err}"),
                );
                Ok(execution)
            }
            Err(err) => Err(err),
        };
    }

    if supports_nvapi {
        let nvapi_attempt = execute_backend(invocation, command, BackendAdapter::Nvapi);
        match nvapi_attempt {
            Ok(mut execution) if !execution.has_errors() => {
                if supports_nvml && let Ok(selected_ids) = selected_auto_target_ids(invocation) {
                    let missing_ids = uncovered_target_ids(&selected_ids, &execution);
                    if !missing_ids.is_empty() {
                        let nvml_execution = execute_backend_for_gpu_ids(
                            invocation,
                            command,
                            BackendAdapter::Nvml,
                            &missing_ids,
                        )?;
                        execution.backend = "auto".to_string();
                        execution.results.extend(nvml_execution.results);
                    }
                }
                return Ok(execution);
            }
            Ok(mut nvapi_execution)
                if supports_nvml && nvml_fallback_applies(invocation, command) =>
            {
                if may_mutate {
                    // Never replay a failed mutating auto attempt over the
                    // whole selection: the NVAPI side may already have
                    // partially written and successes must be preserved.
                    // Require an explicit --nvml / --nvapi for mutation
                    // fallback (G42/F83).
                    nvapi_execution.warnings.insert(
                        0,
                        format!(
                            "NVAPI attempt for {} failed; auto mode does not fall back to \
                             NVML for a mutating command — per-GPU outcomes are preserved; \
                             re-run with an explicit --nvml or --nvapi",
                            command.name()
                        ),
                    );
                    return Ok(nvapi_execution);
                }
                // Read-only: preserve NVAPI successes and fall back ONLY for
                // the GPU ids whose NVAPI target actually failed.
                match failed_nvapi_gpu_ids(&nvapi_execution) {
                    Some(failed_ids) if !failed_ids.is_empty() => {
                        match execute_backend_for_gpu_ids(
                            invocation,
                            command,
                            BackendAdapter::Nvml,
                            &failed_ids,
                        ) {
                            Ok(nvml_execution) => {
                                return Ok(merge_nvapi_with_nvml_fallback(
                                    nvapi_execution,
                                    nvml_execution,
                                    &failed_ids,
                                    command,
                                ));
                            }
                            Err(nvml_err) => {
                                nvapi_execution.warnings.insert(
                                    0,
                                    format!(
                                        "NVML fallback for failed GPU(s) {failed_ids:?} \
                                         unavailable: {nvml_err}"
                                    ),
                                );
                                return Ok(nvapi_execution);
                            }
                        }
                    }
                    Some(_) => return Ok(nvapi_execution),
                    None => {
                        let mut nvml_execution =
                            execute_backend(invocation, command, BackendAdapter::Nvml)?;
                        nvml_execution.warnings.insert(
                            0,
                            format!(
                                "NVAPI attempt for {} failed; fell back to NVML",
                                command.name()
                            ),
                        );
                        if nvml_execution.has_errors() {
                            nvml_execution.warnings.insert(
                                1,
                                format!(
                                    "NVAPI result was also unsuccessful: {}",
                                    summarize_errors(&nvapi_execution)
                                ),
                            );
                        }
                        return Ok(nvml_execution);
                    }
                }
            }
            Ok(execution) => return Ok(execution),
            Err(nvapi_error)
                if supports_nvml && nvml_fallback_applies(invocation, command) && !may_mutate =>
            {
                let mut nvml_execution =
                    execute_backend(invocation, command, BackendAdapter::Nvml)?;
                nvml_execution.warnings.insert(
                    0,
                    format!("NVAPI attempt failed; fell back to NVML: {nvapi_error}"),
                );
                return Ok(nvml_execution);
            }
            Err(error) => return Err(error),
        }
    }

    if supports_nvml {
        return execute_backend(invocation, command, BackendAdapter::Nvml);
    }

    Err(CliError::new(format!(
        "{} has no runnable backend",
        command.name()
    )))
}

/// Whether an auto-mode NVML fallback can act on this invocation at all.
/// set-pwr-cur-limit's nvvdd/msvdd/INDEX targets are PowerChannels-only —
/// an NVML fallback can only re-reject the target string there and bury the
/// real NVAPI error, so it must not run for them.
fn nvml_fallback_applies(invocation: &Invocation, command: Command) -> bool {
    if command != Command::SetPwrCurLimit {
        return true;
    }
    invocation
        .positionals
        .first()
        .is_some_and(|target| matches!(target.to_ascii_lowercase().as_str(), "tgp" | "board"))
}

fn execute_backend(
    invocation: &Invocation,
    command: Command,
    adapter: BackendAdapter,
) -> CliResult<Execution> {
    let discovery = discovery_backend_set(command, adapter);
    let inventory = discover_targets(discovery)?;
    let all_targets = inventory.targets();

    if command == Command::GetGpuList {
        return list_gpus_execution(
            command,
            adapter.label().to_string(),
            &all_targets,
            invocation,
            adapter,
        );
    }

    let selector = gpu_selector(invocation);
    let selected = select_targets(&all_targets, &selector)?;
    let filtered = selected
        .into_iter()
        .filter(|target| target_supports(*target, command, adapter))
        .collect::<Vec<_>>();

    if filtered.is_empty() {
        return Err(CliError::new(format!(
            "no selected GPUs expose the {} backend required by {}",
            adapter.label(),
            command.name()
        )));
    }

    match multi_gpu_mode(command) {
        MultiGpuMode::Once => {
            // The handler never reads the live target (package slots carry
            // their own captured identities), so it runs exactly once per
            // invocation no matter how many GPUs are selected.
            let result = match execute_target(command, adapter, &filtered[0], invocation) {
                Ok(output) => TargetResult {
                    gpu_id: None,
                    backend: adapter.label(),
                    ok: true,
                    output: Some(output),
                    error: None,
                },
                Err(error) => TargetResult {
                    gpu_id: None,
                    backend: adapter.label(),
                    ok: false,
                    output: None,
                    error: Some(error.to_string()),
                },
            };
            return Ok(Execution {
                function: command.name(),
                command,
                backend: adapter.label().to_string(),
                warnings: Vec::new(),
                results: vec![result],
            });
        }
        MultiGpuMode::Aggregate => {
            return execute_profile_export(invocation, command, adapter, filtered);
        }
        MultiGpuMode::PerGpu => {}
    }

    let mut results = Vec::with_capacity(filtered.len());
    for target in filtered {
        let result = match execute_target(command, adapter, &target, invocation) {
            Ok(output) => TargetResult {
                gpu_id: Some(target.id.0),
                backend: adapter.label(),
                ok: true,
                output: Some(output),
                error: None,
            },
            Err(error) => TargetResult {
                gpu_id: Some(target.id.0),
                backend: adapter.label(),
                ok: false,
                output: None,
                error: Some(error.to_string()),
            },
        };
        results.push(result);
    }

    Ok(Execution {
        function: command.name(),
        command,
        backend: adapter.label().to_string(),
        warnings: Vec::new(),
        results,
    })
}

/// How a command scales when more than one GPU is selected. Profile commands
/// fan out per GPU safely: the store is keyed per GPU identity, so each GPU
/// only ever reads and writes its own slot directory (apply-time identity
/// checks stay per GPU). The exceptions are the package commands — import
/// routes every slot by its own captured identity and export must produce one
/// file — classified here so `execute_backend` can special-case them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MultiGpuMode {
    /// One `TargetResult` per GPU; per-GPU errors are isolated and visible.
    PerGpu,
    /// Run the handler exactly once per invocation (it ignores the live
    /// target). A per-target fan-out would double-apply the work — with
    /// `profile-import --on-conflict rename` it would mint duplicate renamed
    /// slots.
    Once,
    /// Aggregate every selected GPU before producing a single result: the
    /// output file is shared, so a fan-out would clobber it (last write wins).
    Aggregate,
}

fn multi_gpu_mode(command: Command) -> MultiGpuMode {
    match command {
        Command::ProfileImport | Command::RestartDisplayDriver => MultiGpuMode::Once,
        Command::ProfileExport => MultiGpuMode::Aggregate,
        _ => MultiGpuMode::PerGpu,
    }
}

/// `profile-export`: collect the matching slots from EVERY selected GPU into
/// one portable package, written once to `--out`. A wanted name counts as
/// found when it exists on at least one selected GPU; per-GPU presence is
/// reported so partial coverage is visible.
fn execute_profile_export(
    invocation: &Invocation,
    command: Command,
    adapter: BackendAdapter,
    filtered: Vec<GpuTarget<'_>>,
) -> CliResult<Execution> {
    let store = profile_store(invocation)?;
    let wanted = invocation
        .positionals
        .iter()
        .map(|s| s.trim().to_owned())
        .collect::<Vec<_>>();
    let mut docs = Vec::new();
    let mut per_gpu = Vec::new();
    for target in &filtered {
        let (_, identity) = profile_live_identity(target)?;
        let listed = store.list_profiles(&identity)?;
        let mut names = Vec::new();
        for entry in listed {
            let doc = entry.map_err(CliError::new)?;
            if wanted.is_empty() || wanted.iter().any(|n| n.eq_ignore_ascii_case(&doc.name)) {
                names.push(doc.name.clone());
                docs.push(doc);
            }
        }
        per_gpu.push(json!({
            "gpu_id": target.id.0,
            "uuid": identity.uuid,
            "profiles": names,
        }));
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
    Ok(Execution {
        function: command.name(),
        command,
        backend: adapter.label().to_string(),
        warnings: Vec::new(),
        results: vec![TargetResult {
            gpu_id: None,
            backend: adapter.label(),
            ok: true,
            output: Some(json!({
                "exported": out_path.display().to_string(),
                "profiles": package.profiles.iter().map(|doc| doc.name.clone()).collect::<Vec<_>>(),
                "per_gpu": per_gpu,
            })),
            error: None,
        }],
    })
}

fn selected_auto_target_ids(invocation: &Invocation) -> CliResult<Vec<u32>> {
    let inventory = discover_targets(BackendSet::Both)?;
    let all_targets = inventory.targets();
    let selector = gpu_selector(invocation);
    let selected = select_targets(&all_targets, &selector)?;
    Ok(selected.into_iter().map(|target| target.id.0).collect())
}

fn execute_backend_for_gpu_ids(
    invocation: &Invocation,
    command: Command,
    adapter: BackendAdapter,
    gpu_ids: &[u32],
) -> CliResult<Execution> {
    let discovery = discovery_backend_set(command, adapter);
    let inventory = discover_targets(discovery)?;
    let all_targets = inventory.targets();
    let requested = gpu_ids.iter().copied().collect::<BTreeSet<_>>();
    let filtered = all_targets
        .into_iter()
        .filter(|target| requested.contains(&target.id.0))
        .filter(|target| target_supports(*target, command, adapter))
        .collect::<Vec<_>>();

    execute_targets(invocation, command, adapter, filtered)
}

fn execute_targets(
    invocation: &Invocation,
    command: Command,
    adapter: BackendAdapter,
    filtered: Vec<GpuTarget<'_>>,
) -> CliResult<Execution> {
    if filtered.is_empty() {
        return Err(CliError::new(format!(
            "no selected GPUs expose the {} backend required by {}",
            adapter.label(),
            command.name()
        )));
    }

    let mut results = Vec::with_capacity(filtered.len());
    for target in filtered {
        let result = match execute_target(command, adapter, &target, invocation) {
            Ok(output) => TargetResult {
                gpu_id: Some(target.id.0),
                backend: adapter.label(),
                ok: true,
                output: Some(output),
                error: None,
            },
            Err(error) => TargetResult {
                gpu_id: Some(target.id.0),
                backend: adapter.label(),
                ok: false,
                output: None,
                error: Some(error.to_string()),
            },
        };
        results.push(result);
    }

    Ok(Execution {
        function: command.name(),
        command,
        backend: adapter.label().to_string(),
        warnings: Vec::new(),
        results,
    })
}

fn uncovered_target_ids(target_ids: &[u32], execution: &Execution) -> Vec<u32> {
    let covered = execution
        .results
        .iter()
        .filter_map(|result| result.gpu_id)
        .collect::<BTreeSet<_>>();
    target_ids
        .iter()
        .copied()
        .filter(|id| !covered.contains(id))
        .collect()
}

fn execute_list_gpus_auto(invocation: &Invocation) -> CliResult<Execution> {
    let inventory = discover_targets(BackendSet::Both)
        .or_else(|_| discover_targets(BackendSet::Nvapi))
        .or_else(|_| discover_targets(BackendSet::Nvml))?;
    let all_targets = inventory.targets();
    list_gpus_execution(
        Command::GetGpuList,
        "auto".to_string(),
        &all_targets,
        invocation,
        BackendAdapter::Nvapi,
    )
}

fn list_gpus_execution(
    command: Command,
    backend: String,
    all_targets: &[GpuTarget<'_>],
    invocation: &Invocation,
    adapter_filter: BackendAdapter,
) -> CliResult<Execution> {
    let selector = gpu_selector(invocation);
    let selected = select_targets(all_targets, &selector)?;
    let explicit_backend = invocation.backend != BackendChoice::Auto;
    let mut results = Vec::new();

    for target in selected {
        if explicit_backend && !target_supports(target, command, adapter_filter) {
            continue;
        }

        let (mut name, mut uuid) = if target.has_nvapi() {
            run(&target, QueryGpuInfo)
                .ok()
                .map(|report| (Some(report.output.name), report.output.uuid))
                .unwrap_or((None, None))
        } else {
            (None, None)
        };
        if uuid.is_none()
            && let Ok(nvml) = target.nvml()
        {
            uuid = nvoc_core::nvml::query_nvml_uuid(nvml, target.id.0);
        }
        if name.is_none()
            && let Ok(nvml) = target.nvml()
        {
            name = nvoc_core::nvml::query_nvml_name(nvml, target.id.0);
        }
        let uuid = uuid.as_deref().map(normalize_gpu_uuid);

        results.push(TargetResult {
            gpu_id: Some(target.id.0),
            backend: if target.has_nvapi() && target.has_nvml() {
                "both"
            } else if target.has_nvapi() {
                "nvapi"
            } else {
                "nvml"
            },
            ok: true,
            output: Some(json!({
                "index": target.index,
                "gpu_id": target.id.0,
                "gpu_id_hex": format!("0x{:04X}", target.id.0),
                "pci_bus": target.id.pci_bus(),
                "backend_nvapi": target.has_nvapi(),
                "backend_nvml": target.has_nvml(),
                "uuid": uuid,
                "name": name,
            })),
            error: None,
        });
    }

    if results.is_empty() {
        return Err(CliError::new("no GPUs matched the selector"));
    }

    Ok(Execution {
        function: command.name(),
        command,
        backend,
        warnings: Vec::new(),
        results,
    })
}

fn discovery_backend_set(command: Command, adapter: BackendAdapter) -> BackendSet {
    match (command, adapter) {
        (Command::GetInfo, BackendAdapter::Nvapi) => BackendSet::Both,
        (Command::GetStatus | Command::GetPowerRails, BackendAdapter::Nvapi) => BackendSet::Both,
        // Linux get-vbios reads the image from pci-sysfs and needs the NVML
        // minor number to resolve the BDF (the NVAPI image read has no
        // implementation in GSP-RM). Without `Both`, discovery never calls
        // `Nvml::init()` and the handler's `target.nvml()` reports a misleading
        // "has no NVML backend" on every Linux box. Windows keeps the
        // NVAPI-only inventory — it reads the image via
        // NvAPI_GPU_GetVbiosImage and never touches NVML.
        #[cfg(target_os = "linux")]
        (Command::GetVbios, BackendAdapter::Nvapi) => BackendSet::Both,
        // The auto view of get-temp-thresholds merges BOTH backends into one
        // readout, so the NVML-preferred route must still discover the NVAPI
        // inventory — otherwise the NVAPI sections degrade to "no NvAPI
        // backend" on every target (the routing picks NVML first, discovery
        // must not narrow behind it).
        (Command::GetTempLimit, BackendAdapter::Nvml) => BackendSet::Both,
        (Command::GetUuid, BackendAdapter::Nvapi) => BackendSet::Both,
        (Command::SetPstateLockViaMemRange, BackendAdapter::Nvapi) => BackendSet::Both,
        // Profile binding keys on the NVML UUID and verifies power via NVML,
        // so discovery must include the NVML inventory even on the NVAPI path
        // (degrades gracefully to fingerprint-only when NVML is absent).
        (_, BackendAdapter::Nvapi) if is_profile_command(command) => BackendSet::Both,
        (_, BackendAdapter::Nvapi) => BackendSet::Nvapi,
        (_, BackendAdapter::Nvml) => BackendSet::Nvml,
    }
}

/// Profile commands touch the per-GPU slot directories and need the NVML
/// inventory even on the NVAPI path (see `discovery_backend_set`: profile
/// binding keys on the NVML UUID). Multi-GPU scaling is classified by
/// [`multi_gpu_mode`]; the default fan-out is safe because each GPU only
/// ever reads and writes its own identity-keyed directory.
fn is_profile_command(command: Command) -> bool {
    matches!(
        command,
        Command::ProfileApply
            | Command::ProfileCaptureStock
            | Command::ProfileCopy
            | Command::ProfileDelete
            | Command::ProfileDiff
            | Command::ProfileExport
            | Command::ProfileImport
            | Command::ProfileList
            | Command::ProfileRename
            | Command::ProfileRestoreLast
            | Command::ProfileSave
            | Command::ProfileShow
    )
}

fn gpu_selector(invocation: &Invocation) -> GpuSelector {
    if invocation.gpu_specs.is_empty() {
        GpuSelector::all()
    } else {
        GpuSelector::from_specs(invocation.gpu_specs.clone())
    }
}

fn target_supports(target: GpuTarget<'_>, command: Command, adapter: BackendAdapter) -> bool {
    match adapter {
        BackendAdapter::Nvapi => {
            target.has_nvapi()
                && (command != Command::SetPstateLockViaMemRange || target.has_nvml())
        }
        BackendAdapter::Nvml => target.has_nvml(),
    }
}

fn execute_target(
    command: Command,
    adapter: BackendAdapter,
    target: &GpuTarget<'_>,
    invocation: &Invocation,
) -> CliResult<Value> {
    match command {
        Command::GetGpuList => unreachable!("get-gpu-list is handled before target execution"),
        Command::List => unreachable!("list is handled in run_invocation"),
        Command::Doctor => unreachable!("doctor is handled in run_invocation"),
        Command::NvapiAudit => unreachable!("nvapi-audit is handled in run_invocation"),
        // Linux B′ 车道四命令：run_invocation 短路（GPU 无关系统级命令，
        // 无 target 管线）。
        Command::SetVbiosPayload
        | Command::ResetVbiosPayload
        | Command::GetVbiosPayloadStatus
        | Command::BuildVbiosModule => unreachable!(
            "linux vbios lane commands short-circuit in run_invocation (no GPU target)"
        ),
        Command::ProfileCaptureStock => {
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
        Command::ProfileSave => {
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
        Command::ProfileList => {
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
        Command::ProfileShow => {
            let store = profile_store(invocation)?;
            let (_, identity) = profile_live_identity(target)?;
            let doc = store.load_profile(&identity, invocation.positionals[0].trim())?;
            serde_json::to_value(&doc)
                .map_err(|e| CliError::new(format!("profile render failed: {e}")))
        }
        Command::ProfileDiff => {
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
        Command::ProfileApply => {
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
            let verify =
                !option_bool(invocation, "no-verify", false)? || plan.identity.requires_verify();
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
        Command::ProfileRestoreLast => {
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
            let notes = restore_backup(target, &backup, &domains)
                .map_err(|e| CliError::new(e.to_string()))?;
            Ok(json!({
                "restored": domains.iter().map(|d| d.as_str()).collect::<Vec<_>>(),
                "captured_utc": backup.captured_utc,
                "notes": notes.iter()
                    .map(|(d, m)| json!({"domain": d.as_str(), "note": m}))
                    .collect::<Vec<_>>(),
            }))
        }
        Command::ProfileRename => {
            let store = profile_store(invocation)?;
            let (_, identity) = profile_live_identity(target)?;
            store.rename_profile(
                &identity,
                invocation.positionals[0].trim(),
                invocation.positionals[1].trim(),
            )?;
            Ok(json!({"renamed": [invocation.positionals[0], invocation.positionals[1]]}))
        }
        Command::ProfileCopy => {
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
        Command::ProfileDelete => {
            let store = profile_store(invocation)?;
            let (_, identity) = profile_live_identity(target)?;
            store.delete_profile(&identity, invocation.positionals[0].trim())?;
            Ok(json!({"deleted": invocation.positionals[0]}))
        }
        Command::ProfileExport => {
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
        Command::ProfileImport => {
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
        Command::GetDisplayList => {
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
        Command::GetInfo => {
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
                        }
                        None => {
                            map.insert("bar_info_supported".to_string(), json!(false));
                            map.insert(
                                "bar_info_error".to_string(),
                                json!(nvoc_core::last_status_error().unwrap_or_else(|| {
                                    "GetBarInfo unavailable on this GPU/driver".to_string()
                                })),
                            );
                        }
                    },
                    Err(e) => {
                        map.insert("bar_info_error".to_string(), json!(e.to_string()));
                    }
                }
                match run(target, QueryNvapiComputeCaps) {
                    Ok(report) => {
                        map.insert("compute_caps".to_string(), json!(report.output));
                        map.insert("compute_caps_supported".to_string(), json!(true));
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
            // All supported:false objects above carry their own accurate
            // notes/errors; clear the shared ledger so annotate_last_error
            // cannot stamp an unrelated probe failure onto them.
            nvoc_core::clear_status_error();
            Ok(value)
        }
        Command::GetUuid => {
            let info = run(target, QueryGpuInfo)?.output;
            Ok(Value::String(
                info.uuid
                    .as_deref()
                    .map(normalize_gpu_uuid)
                    .unwrap_or_default(),
            ))
        }
        Command::GetStatus => {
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
                // NVAPI's power topology reports a dimensionless percentage and
                // is empty on most laptop GPUs. Augment with the live board
                // power draw (watts) from NVML (`nvmlDeviceGetPowerUsage`, the
                // same source nvidia-smi uses) when an NVML backend is present.
                if let Ok(nvml) = target.nvml()
                    && let Some(draw_w) =
                        nvoc_core::nvml::query_nvml_power_draw_watts(nvml, target.id.0)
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
                    && let Some(limit_w) =
                        nvoc_core::nvml::query_nvml_power_limit_watts(nvml, target.id.0)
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
                    let (tx, rx) =
                        nvoc_core::nvml::query_nvml_pcie_throughput_mibps(nvml, target.id.0);
                    if let Some(tx) = tx {
                        map.insert("pcie_tx_mibps".to_string(), json!(tx));
                    }
                    if let Some(rx) = rx {
                        map.insert("pcie_rx_mibps".to_string(), json!(rx));
                    }
                    if let Some(replay) =
                        nvoc_core::nvml::query_nvml_pcie_replay_counter(nvml, target.id.0)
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
        Command::GetPowerRails => {
            let status = run(target, QueryGpuStatus)?.output;
            let status_value = serde_json::to_value(&status)?;
            let mut map = status_value.as_object().cloned().unwrap_or_default();
            // Live NVML board draw/limit for the same comparison get-status
            // performs; best-effort (the power-rail detail still works without).
            if let Ok(nvml) = target.nvml() {
                if let Some(draw_w) =
                    nvoc_core::nvml::query_nvml_power_draw_watts(nvml, target.id.0)
                {
                    map.insert("power_draw_w".to_string(), json!(draw_w));
                }
                if let Some(limit_w) =
                    nvoc_core::nvml::query_nvml_power_limit_watts(nvml, target.id.0)
                {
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
        Command::GetSettings => {
            let mut value = serde_json::to_value(run(target, QueryGpuSettings)?.output)?;
            // F25: the driver does not echo clock_id on GET (the raw field
            // reads as the Graphics seed default even for Memory locks);
            // derive the lock domain from the PerfLimitId instead.
            annotate_settings_vfp_lock_domains(&mut value);
            Ok(value)
        }
        Command::GetLockStatus => {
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
        Command::GetPerfPolicies => {
            // PerfPolicies diagnostic: supported limit mask (INFO) vs ACTIVE
            // throttling sources (STATUS `unknown` dword, same PerfFlags bit
            // semantics — bit-named below) + performance-decrease reasons.
            // The active mask is the driver-side "why below peak" readout that
            // pairs with get-lock-status's client-side lock table.
            let info = run(target, QueryGpuInfo)?.output;
            let status = run(target, QueryGpuStatus)?.output;
            Ok(json!({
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
            }))
        }
        Command::GetFramerateLimit => {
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
        Command::SetFramerateLimit => {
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
        Command::GetI2c => {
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
        Command::SetI2c => {
            let force = invocation.options.contains_key("force");
            let tx = parse_i2c_options(invocation)?;
            let raw = invocation.positionals[0].replace(',', " ");
            let mut bytes = Vec::new();
            for token in raw.split_whitespace() {
                let token = token.trim_start_matches("0x").trim_start_matches("0X");
                bytes.push(
                    u8::from_str_radix(token, 16).map_err(|_| {
                        CliError::new(format!("invalid hex byte '{token}' in BYTES"))
                    })?,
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
        Command::GetPublicVftable => get_vfp(target, invocation),
        Command::SyncVfpMemoryPstate => {
            sync_memory_pstate_as_p0(target)?;
            Ok(json!({"applied": true}))
        }
        Command::GetPstateGlobalFreqOffset => get_clock_offset(target, adapter, invocation),
        Command::GetPstateFreqRange => {
            let pstates = run(target, QueryPstates)?.output;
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
                        })
                    })
                    .collect(),
            ))
        }
        Command::GetPStateLock => {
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
            let locked: std::collections::HashSet<u8> = run(target, QueryNvapiPStateLockStatus)?
                .output
                .unwrap_or_default()
                .into_iter()
                .collect();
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
                "pstates": levels,
                "missing_domains": missing_domains,
            }))
        }
        Command::GetSupportedLegacyApplicationFreq => {
            let clocks = run(target, QuerySupportedApplicationsClocks)?.output;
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
        Command::GetFanInfo => {
            match adapter {
                BackendAdapter::Nvapi => {
                    // Private FanCoolers family: presence mask (GetInfo
                    // 0x65CE5BFC) + type/min/max (GetControl 0xCF86B990) +
                    // current speed/PWM (GetStatus 0x3CC2D181). RE'd from
                    // ref tool 2 pollFanSpeed. Speed fields are in the DRIVER's
                    // scale — on some GPUs that's the 0..65536 duty grid
                    // (2070 desktop observed), not physical RPM; the duty
                    // percent is the cross-checkable observable.
                    let coolers = run(target, QueryNvapiCoolerInfo)?.output;
                    let count = coolers.len();
                    let mut value = json!({
                        "count": count,
                        "coolers": coolers.iter().map(|c| json!({
                            "index": c.index,
                            "type": c.cooler_type,
                            "min": c.min,
                            "max": c.max,
                            "current": c.current,
                            "current_pwm_percent": c.current_pwm_percent,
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
                BackendAdapter::Nvml => {
                    let fan = run(target, QueryFanInfo)?.output;
                    Ok(json!({
                        "count": fan.count,
                        "min_percent": fan.min_speed,
                        "max_percent": fan.max_speed,
                        "current_percent": fan.current_speed,
                    }))
                }
            }
        }
        Command::GetFanCurve => {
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
        Command::GetFanPolicyInfo => {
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
        Command::SetFanCurve => {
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
        Command::ResetFanCurveCmd => {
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
        Command::SetFanstopStatus => {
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
        Command::GetTempLimit => {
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
                                json!(
                                    "mirrors slot 2 (shared driver state; 2 is the writable wall)"
                                ),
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
        Command::GetLegacyTempSensor => {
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
        Command::GetPowerMode => {
            let s = run(target, GetPowerMode)?.output;
            Ok(json!({
                "supported": s.supported,
                "active": s.active,
                "mode_mask": s.mode_mask,
                "max_mode_idx": s.max_mode_idx,
            }))
        }
        Command::SetPowerMode => {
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
        Command::GetThrottleReasons => {
            let reasons = run(target, QueryThrottleReasons)?.output;
            let reasons_json = Value::Array(
                reasons
                    .into_iter()
                    .map(|item| json!({"name": item.name, "active": item.active}))
                    .collect(),
            );
            // NVML violation status is queried off the same NVML handle and
            // appends the driver's cumulative per-policy violation times
            // (the "how long was each modality limiting" breakdown). It is
            // best-effort: if the device exposes no violation counters we
            // still return the throttle-reason snapshot.
            let violation = run(target, QueryViolationStatus)?.output;
            let violation_json = violation.map(|report| {
                json!({
                    "entries": report.entries.iter().map(|entry| {
                        json!({
                            "name": entry.name,
                            "seconds": entry.violation_time_ns as f64 / 1_000_000_000.0,
                        })
                    }).collect::<Vec<_>>(),
                    "since": format_reference_time(report.reference_time_us),
                })
            });
            Ok(json!({
                "reasons": reasons_json,
                "violation": violation_json,
                "reason_bit_limitation": "NVML's legacy nvmlDeviceGetCurrentClocksThrottleReasons exposes 9 bits and omits Board Limit and Reliability reasons shown by newer nvidia-smi builds; the violation entries Brd-Lim/Rel carry cumulative policy counters, not current-state bits",
            }))
        }
        Command::GetPublicPowerLimit => {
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
                                value["tgp_range_note"] = json!(
                                    "private ClientTgpWatt family is not exposed on this GPU/driver"
                                );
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
        Command::GetPublicTempLimit => {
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
        Command::GetLegacyGpcRailVoltRange => {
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
        Command::GetLegacyGpcRailOvervoltLimit => {
            let pstate = option_pstate_nvapi(invocation)?;
            let voltage = run(target, QueryPstateBaseVoltage { pstate })?.output;
            Ok(json!({
                "pstate": pstate_label(voltage.pstate),
                "voltage_domain": voltage_domain_label(voltage.voltage_domain),
                "editable": voltage.editable,
                "voltage_uv": voltage.voltage.0,
                "delta_uv": voltage.delta.0,
                "min_delta_uv": voltage.min_delta.0,
                "max_delta_uv": voltage.max_delta.0,
            }))
        }
        Command::GetPublicGpcRailVoltBoost => {
            let boost = run(target, QueryVoltageBoost)?.output;
            Ok(json!({"voltage_boost_percent": boost.voltage_boost.map(|v| v.0)}))
        }
        Command::GetAutoboostStatus => {
            let state = run(target, QueryAutoBoost)?.output;
            Ok(json!({
                "enabled": state.enabled,
                "default_enabled": state.default_enabled,
            }))
        }
        Command::GetAutoboostSupport => {
            let api_type = parse_api_restriction_api(&invocation.positionals[0])?;
            let state = run(target, QueryApiRestriction { api_type })?.output;
            Ok(json!({
                "api": api_restriction_api_label(state.api_type),
                "restricted": state.restricted,
            }))
        }
        Command::GetEdid => {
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
        Command::SetPstateGlobalFreqOffset => {
            let domain = option_domain(invocation, ClockDomain::Graphics)?;
            set_clock_offset(target, adapter, invocation, domain)
        }
        Command::SetSubdomainFreqRatio => {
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
        Command::ResetSubdomainFreqRatio => {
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
        Command::SetOverclockedPstates => {
            let enable = parse_bool(&invocation.positionals[0])?;
            run(target, SetNvapiOverclockedPstates { enable })?;
            Ok(json!({
                "applied": true,
                "overclocked_pstates": if enable { "unlocked" } else { "restored" },
            }))
        }
        Command::GetPstates20Private => {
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
        Command::SetPstates20PrivateDelta => {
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
        Command::SetPublicTgpPercent => {
            let percent = parse_u32_unit(&invocation.positionals[0], "%", "percent")?;
            run(
                target,
                SetNvapiPowerLimits {
                    limits: vec![Percentage(percent)],
                },
            )?;
            Ok(json!({"applied": true, "power_percent": percent}))
        }
        Command::SetPpabStatus => {
            let active = parse_bool(&invocation.positionals[0])?;
            run(target, SetNvapiDynamicBoost { active })?;
            Ok(json!({"applied": true, "dynamic_boost": active}))
        }
        Command::SetEccConfiguration => {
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
        Command::SetPStateLock => {
            // Pin the active NVAPI P-State (mode-1 PstateSelect via 0x39442CFB).
            // <PSTATE> is a P-State number (P0, P3, ... or bare 0,3,...); also
            // settable via --pstate. To ALSO lock a frequency, use
            // set-locked-clocks-mhz; to clear, use reset-pstate-native.
            use nvoc_core::NvapiPStateNativeLock;
            let raw = option_one(invocation, "pstate")
                .map(str::to_string)
                .or_else(|| invocation.positionals.first().map(|s| s.to_string()))
                .ok_or_else(|| {
                    CliError::new(
                        "set-pstate-native requires a P-State, e.g. `set-pstate-native P3`",
                    )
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
        Command::SetPstateRangeLock => {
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
                "locked_pstates": locked_set.unwrap_or_default(),
            }))
        }
        Command::ResetPStateLock => {
            run(
                target,
                SetNvapiPStateNative {
                    lock: nvoc_core::NvapiPStateNativeLock::Reset,
                },
            )?;
            Ok(json!({"applied": true}))
        }

        Command::ResetPowerLimit => {
            let explicit_index = option_one(invocation, "policy-index")
                .map(|s| s.parse::<usize>())
                .transpose()
                .map_err(|e| CliError::new(format!("invalid --policy-index: {e}")))?;
            let range = run(target, QueryNvapiTgpWattRange)?.output;
            let (resolved, source) = match explicit_index {
                Some(idx) => (Some(idx), "explicit"),
                None => match range.as_ref() {
                    Some(r) if r.policy_index_known => {
                        (Some(r.policy_index), r.policy_index_source)
                    }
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
        Command::GetDNotifier => {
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
        Command::SetDNotifier => {
            let level: u8 = invocation.positionals[0]
                .parse()
                .map_err(|e| CliError::new(format!("invalid D-Notifier level: {e}")))?;
            run(target, SetNvapiDNotifier { level })?;
            Ok(json!({"applied": true, "dnotifier_level": format!("D{level}")}))
        }
        Command::GetPowerCeiling => {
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
                        && let Ok(Some(snap)) =
                            run(target, QueryNvapiPowerChannels).map(|r| r.output)
                        && let Some(row) = snap
                            .policies
                            .iter()
                            .find(|p| p.index as usize == c.policy_index)
                    {
                        out["policy_identity"] =
                            json!(format!("({},{})", row.policy_id, row.subtype));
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
        Command::GetCoreVoltageControl => {
            let out = run(target, QueryNvapiCoreVoltageControl)?.output;
            Ok(match out {
                Some(v) => json!({
                    "value_raw": v,
                    "note": "value_raw is the driver's core-voltage control/state word (e.g. 1), not a calibrated voltage reading",
                }),
                None => json!({"supported": false}),
            })
        }
        Command::SetCoreVoltageControl => {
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
        Command::GetPmgrArbiter => {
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
        Command::SetPmgrArbiter => {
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
        Command::GetRatedTdp => {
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
        Command::GetRmInfo => {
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
            // Unified-memory SoCs (e.g. GB10/GB20B) leave the discrete FB RAM
            // fields unpopulated while L2/GR counts are still valid — explain
            // the nulls instead of implying a failed decode.
            if info.ram_size_kb.is_none()
                && info.bus_width.is_none()
                && info.ram_type.is_none()
                && info.ram_vendor.is_none()
                && (info.l2_cache_size.is_some()
                    || info.sm_count.is_some()
                    || info.num_tpc.is_some())
            {
                out["fb_ram_note"] = json!(
                    "FB_INFO RAM size/bus width/type/vendor are unpopulated on this \
                     unified-memory SoC; L2 cache, ROP, SM and TPC counts remain valid"
                );
            }
            Ok(out)
        }
        Command::SetPrivatePermanentPstateLockUser => {
            let level = parse_usize(&invocation.positionals[0], "level")? as u32;
            let out = run(target, SetNvapiPerfLevelLock { level })?.output;
            Ok(json!({
                "applied": true,
                "level": out.applied,
                "note": "level is an index into this GPU's real P-State list (see get-pstate-native), not a fixed P8..P0 enum; no release value exists — reboot/driver reload clears the lock",
            }))
        }
        Command::GetTempSim => {
            let out = run(target, QueryNvapiThermalSim)?.output;
            Ok(match out {
                Some((enable, temp)) => json!({"enabled": enable, "temperature_c": temp}),
                None => json!({"supported": false}),
            })
        }
        Command::SetTempSim => {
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
        Command::ResetTempSim => {
            let out = run(target, DisableNvapiThermalSim)?.output;
            Ok(match out {
                Some(()) => json!({"applied": true, "disabled": true}),
                None => json!({"supported": false}),
            })
        }
        Command::GetVfeTables => {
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
        Command::SetVfeVarEntry => {
            let index = parse_usize(&invocation.positionals[0], "vfe var index")?;
            let dword = parse_usize(&invocation.positionals[1], "vfe var dword")?;
            if dword == 0 || dword > 21 {
                return Err(CliError::new(format!(
                    "VFE variable dword {dword} out of range: payload occupies dwords 1..=21 (dword 0 is the record type tag and is not writable)"
                )));
            }
            let raw = invocation.positionals[2].trim();
            let value =
                if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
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
        Command::GetVoltRailInfo => {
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
        Command::GetPwrCurInfo => {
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
        Command::GetPowerCommand => {
            let channel = parse_power_command_channel(invocation)?;
            let command = parse_power_command_selector(
                option_one(invocation, "command").unwrap_or("request"),
            )?;
            let value = run(target, QueryNvapiPowerCommand { channel, command })?.output;
            Ok(power_command_json(channel, command, value, false))
        }
        Command::GetPowerControl => {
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
                    let (unit, unit_kind) = if r.writable {
                        match r.identity {
                            0 => ("mW", "power"),
                            23 => ("mA", "current"),
                            _ => ("raw", "raw"),
                        }
                    } else if let Some(p) = matched {
                        if p.is_current_like() {
                            ("mA", "current")
                        } else {
                            ("mW", "power")
                        }
                    } else if r.identity == 25 {
                        // GB10 policyId-25 family are min==1 current rails.
                        ("mA", "current")
                    } else {
                        ("n/a", "unknown")
                    };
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
            let class_note = if !lane_writable && snap.class == 1 {
                "class 1 = mVolt INFO-probe first hit (Turing/pre-Blackwell descriptors); on this GPU it yielded policy-id mirror rows only — mirror-only output. The identity 0xFFFFFFFF/request-0 phantom channel 255 was filtered; class 2 exposes the same real rows without it."
            } else if !lane_writable {
                "class 2 = Blackwell mVolt INFO-probe descriptors; no identity {0,23} SET-sanctioned row is present on this GPU — all rows are driver mirror rows"
            } else {
                "1 = Turing/pre-Blackwell descriptors, 2 = Blackwell (mVolt INFO-probe semantics)"
            };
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
        Command::SetPowerControl => {
            let channel: usize = invocation.positionals[0].parse().map_err(|_| {
                CliError::new("CHANNEL must be a channel index from get-power-control")
            })?;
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
        Command::GetBoostLocks => match run(target, QueryNvapiBoostLocks)?.output {
            nvoc_core::BoostLockProbe::Entries(entries) => Ok(json!({
                "supported": true,
                "entries": entries.iter().map(|e| json!({
                    "id": e.id,
                    "mode": e.mode,
                    "value": e.value,
                    "clock_range_lock": e.is_clock_range_lock(),
                    "voltage_lock": e.is_voltage_lock(),
                })).collect::<Vec<_>>(),
                "hint": "id0/1+mode2 = clock-range lock (kHz bounds, -lgc family); id6+mode3 = V/F voltage lock (uV); all mode 0 = unlocked",
            })),
            nvoc_core::BoostLockProbe::Unsupported { status_code } => Ok(json!({
                "supported": false,
                "status_code": status_code,
                "status_name": nvoc_core::nvapi_status_name(status_code),
            })),
        },
        Command::SetThermalInput => {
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
        Command::ResetThermalInputs => {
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
        Command::GetThermalChannels => {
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
                    json!({
                        "channel": i,
                        "ch_type": c.ch_type,
                        "ch_class": c.ch_class,
                        "therm_dev": [c.therm_dev_idx, c.therm_dev_prov_idx],
                        "same_sensor_as": sibling,
                        "offset_sw": c.offset_sw,
                        "offset_hw": c.offset_hw,
                        "scaling": c.scaling,
                        "range_c": (c.min_temp != 0 || c.max_temp != 0)
                            .then_some([c.min_temp / 256, c.max_temp / 256]),
                        "temp_c": snap.status.as_ref().and_then(|s| s.get(i)),
                    })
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
        Command::SetPwrCurLimit => {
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
                                                    v3_note = Some(format!(
                                                        "control-v3 write failed: {e}"
                                                    ))
                                                }
                                            }
                                        }
                                        None => v3_note = Some(
                                            "control-v3: no writable identity-0 row on this card"
                                                .to_string(),
                                        ),
                                    }
                                }
                                None => {
                                    v3_note = Some(
                                        "control-v3: lane unavailable on this GPU/driver"
                                            .to_string(),
                                    )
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
                            && let Some(row) =
                                snapshot.policies.iter().find(|p| p.index as usize == idx)
                        {
                            row_identity = Some(format!("({},{})", row.policy_id, row.subtype));
                            if !power_raw_is_sentinel(row.default_raw) {
                                row_default_watt = Some(row.default_raw as f64 / 1000.0);
                            }
                            row_unbounded_sentinel = row.is_unbounded_sentinel();
                            if row.is_zeroed()
                                || row.is_unbounded_sentinel()
                                || row.is_current_like()
                            {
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
                    Some(snap3) => match snap3.rows.iter().find(|r| r.identity == 23 && r.writable)
                    {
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
                                "control-v3: no identity-23 (nvvdd-ocp) row on this generation"
                                    .to_string(),
                            )
                        }
                    },
                    None => v3_note = Some("control-v3: lane unavailable".to_string()),
                }
            }
            let snap = run(target, QueryNvapiPowerChannels)?
                .output
                .ok_or_else(|| {
                    CliError::new("PowerChannels table not supported on this GPU/driver")
                })?;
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
        Command::SetPowerCommand => {
            let channel = parse_power_command_channel(invocation)?;
            let command = parse_power_command_selector(
                option_one(invocation, "command").unwrap_or("request"),
            )?;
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
                        if value_raw < nvoc_core::POWER_COMMAND_ENVELOPE_FLOOR_MW || value_raw > max
                        {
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
        Command::GetTopRelsRatio => {
            // full relation table (GetInfo): idx, src, dst, dir, default
            let relations = run(target, QueryTopRelsRelations)?.output;
            let relations_empty = relations.is_empty();
            let mut out = serde_json::Map::new();
            if !relations.is_empty() {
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
            }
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
        Command::SetTopRelsRatio => {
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
        Command::SetVoltRailLimit => {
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
                let value_uV = validate_volt_rail_offset_uV(parse_domain_voltage_uV(
                    &invocation.positionals[1],
                )?)?;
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
                let target_uV =
                    i32::try_from((target_mv * 1000.0).round() as i64).map_err(|_| {
                        CliError::new(format!("target {target_mv}mV overflows the µV range"))
                    })?;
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
        Command::ResetVoltRailLimit => {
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
        Command::GetPrivateFreqDomainInfo => {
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
        Command::GetPrivateVftable => {
            // --bank 0|1 (default 0): masks/segments/points all carry a bank
            // tag — filter to the requested bank's 2048-bit mask window too
            let bank = match invocation.options.get("bank").and_then(|v| v.first()) {
                Some(raw) => {
                    let b = raw.parse::<usize>().map_err(|_| {
                        CliError::new(format!("invalid --bank {raw:?}: expected 0 or 1"))
                    })?;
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
                    .filter(|s| {
                        s.kind == nvoc_core::ClkVfSegmentKind::VfCurve && s.voltage_uV_max == 0
                    })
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
                            if s.kind != nvoc_core::ClkVfSegmentKind::VfCurve
                                || s.voltage_uV_max != 0
                            {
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
                            // nonzero only: slot k → [freq MHz, volt µV]
                            let domain_currents: serde_json::Map<String, Value> = p
                                .domain_freqs_mhz
                                .iter()
                                .zip(p.domain_volts_uV.iter())
                                .enumerate()
                                .filter(|(_, (f, v))| **f > 0 || **v > 0)
                                .map(|(i, (f, v))| (i.to_string(), json!([*f, *v])))
                                .collect();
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
                                // extended-section per-domain currents
                                // (Turing-verified; nonzero bits only,
                                // bit → [freq MHz, volt µV])
                                "domain_currents": Value::Object(domain_currents),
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
        Command::GetVbiosOverride => {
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
        Command::SetVbiosOverride => {
            // 电压墙参数（双模共用）：--volt-{rel,alt,ov,vmin}-mv。
            let mut voltage_walls_mv: Vec<(nvoc_core::vbios::tables_v3::RailRole, f64)> =
                Vec::new();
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
                let old_vbios =
                    nvoc_core::vbios_override::read_override(&instance_id).map_err(|e| {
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
            let vf_domain: usize = match invocation.options.get("vf-domain").and_then(|v| v.first())
            {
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
                        std::fs::read(path).map_err(|e| {
                            CliError::new(format!("failed to read --image {path:?}: {e}"))
                        })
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
                    std::fs::write(path, bytes).map_err(|e| {
                        CliError::new(format!("failed to write --out {path:?}: {e}"))
                    })?;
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
                out["safety"] = vbios_safety_finish(
                    &instance_id,
                    old_vbios,
                    old_chain,
                    failsafe,
                    failsafe_secs,
                )?;
                out["instance_id"] = json!(instance_id);
            }
            let _ = &applied_instance;
            Ok(out)
        }
        Command::ResetVbiosOverride => {
            // vix loader 车道清除（幂等）。
            let c = run(target, ClearVbiosOverride)?.output;
            Ok(json!({
                "instance_id": c.instance_id,
                "description": c.description,
                "cleared": c.cleared,
                "restart_hint": c.restart_hint,
            }))
        }
        Command::DiffVbios => Err(CliError::new(
            "diff-vbios is offline (LEFT/RIGHT file arguments); it does not use a GPU target",
        )),
        Command::GetVbios => {
            // NvAPI_GPU_GetVbiosImage routes through the WDDM/TCC kernel
            // escape 0x0700003E on Windows. On Linux the RM has NO
            // implementation for it (libnvidia-api carries the QI but the
            // control behind it is not implemented in GSP-RM) — the image
            // comes from pci-sysfs instead (root; the same dump channel
            // set-vbios-payload uses).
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
            let mut linux_bdf: Option<String> = None;
            let (image, readout_meta) = if cfg!(target_os = "linux") {
                let minor = nvoc_core::nvml::query_nvml_minor_number(target.nvml()?, target.id.0)
                    .map_err(|e| CliError::new(format!("get-vbios: NVML minor ({e})")))?;
                let root = linux_vbios_root();
                let bdf = nvoc_core::linux_vbios::bdf_for_minor(&root, minor)
                    .map_err(|e| CliError::new(format!("get-vbios: {e}")))?;
                let image = match nvoc_core::linux_vbios::read_sysfs_rom(&root, &bdf) {
                    Ok(image) => image,
                    Err(e) => {
                        // No raw image on this platform (e.g. GB10 has no ROM
                        // BAR). NVML still knows the version string — report
                        // it so the failure is actionable rather than bare.
                        let version =
                            nvoc_core::nvml::query_nvml_vbios_version(target.nvml()?, target.id.0)
                                .unwrap_or_else(|| "unknown".to_owned());
                        return Err(CliError::new(format!(
                            "get-vbios: sysfs rom read for {bdf}: {e} \
                             (NVML VBIOS version: {version})"
                        )));
                    }
                };
                linux_bdf = Some(bdf);
                (image, None)
            } else {
                let readout = run(target, QueryVbiosImage)?.output;
                let meta = (
                    readout.checksums_ok,
                    readout.image_len,
                    readout.cap,
                    readout.requested_cap,
                    readout.driver_capped,
                    readout.warnings,
                );
                (readout.bytes, Some(meta))
            };
            let attach_readout = |value: &mut Value| {
                if let Some((checksums_ok, image_len, cap, requested_cap, driver_capped, warnings)) =
                    &readout_meta
                    && let Some(obj) = value.as_object_mut()
                {
                    obj.insert("checksums_ok".to_string(), json!(checksums_ok));
                    obj.insert("image_len".to_string(), json!(image_len));
                    obj.insert("image_cap".to_string(), json!(cap));
                    obj.insert("requested_image_cap".to_string(), json!(requested_cap));
                    obj.insert("driver_capped".to_string(), json!(driver_capped));
                    merge_vbios_readout_warnings(value, warnings);
                }
            };
            // --verbose 合并了退役的 --enable-detail-parser /
            // --maxwell-vftable-decode（Boost 2.0 阶梯现为 detail 输出的一节）。
            let detail = invocation.options.contains_key("verbose");
            match invocation.options.get("out").and_then(|v| v.first()) {
                Some(path) => {
                    std::fs::write(path, &image).map_err(|e| {
                        CliError::new(format!("failed to write --output {path:?}: {e}"))
                    })?;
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
        Command::GetPrivateFreqDomainStatus => {
            // with a domain argument: detailed single-domain measure — the
            // raw second-sample {counter, timestamp, extra} plus the
            // accepted protocol form (V1 0x10020 / V2 0x20020), for
            // counter-unit calibration (Pascal M) and forensics
            if let Some(pos) = invocation.positionals.first() {
                let domain_bit = parse_clk_domain(pos)?;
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
            // Only invoke the legacy per-domain V1/V2 counter fallback
            // wrapper when direct yielded nothing (unsupported on this GPU).
            let freqs = if direct_freqs.is_empty() && !domains.is_empty() {
                run(
                    target,
                    QueryNvapiClkDomainFreqsBatch {
                        domains: domains.clone(),
                    },
                )?
                .output
            } else {
                None
            };
            // Legal-frequency enumeration (FreqsEnum 0x40BDDB36, MHz):
            // ≤7 points = the domain's pstate-bin table; ≥8 points = the
            // full legal range on the domain's minimum granularity (tracks
            // applied OC). The documented selector window is 0..=9 (the
            // ClkDomains CONTROL mask); 10..=31 is an unattributed research
            // sweep — pre-Ada/GRID handler bounds are unverified and an
            // out-of-table selector can stall RM. Default 0..=9;
            // NVOC_FREQ_ENUM_SWEEP raises the ceiling for deliberate probe
            // work.
            let sweep_max = std::env::var("NVOC_FREQ_ENUM_SWEEP")
                .ok()
                .and_then(|raw| raw.parse::<u8>().ok())
                .unwrap_or(9)
                .min(31);
            let freq_ranges: Vec<Value> = (0u8..=sweep_max)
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
                .collect();
            // The direct pass, FreqsEnum sweep, and batch fallback may leave
            // an unrelated shared status error behind; clear it so the
            // explained supported:false refusal (or measured result) does not
            // inherit a stale last_error from an optional enrichment read.
            nvoc_core::clear_status_error();
            Ok(if domains.is_empty() {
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
            })
        }
        Command::SetPrivateVftablePointOffset => {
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
            if freq_mode
                && bank == 0
                && !unsafe_flag
                && nvoc_core::is_server_pascal_dual_plane(target)?
            {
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
                    Some(nvoc_core::ClkVfDomainHint::Xbar)
                    | Some(nvoc_core::ClkVfDomainHint::Msd) => nvoc_core::ClkVfDomainClass::Fabric,
                    _ => nvoc_core::ClkVfDomainClass::Graphics,
                };
                let delta = nvoc_core::clk_vf_delta_for_target(
                    def,
                    value as f64 * axis_scale as f64,
                    class,
                )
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
        Command::SetPrivateVftableRangeOffset => {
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
            if freq_mode
                && bank == 0
                && !unsafe_flag
                && nvoc_core::is_server_pascal_dual_plane(target)?
            {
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
                        Some(nvoc_core::ClkVfDomainHint::Xbar)
                        | Some(nvoc_core::ClkVfDomainHint::Msd) => {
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
                        .ok_or_else(|| {
                            CliError::new(format!("point {idx} not present — pass --raw"))
                        })?;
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
        Command::SetPrivateFreqDomainGlobalOffset => {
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
        Command::ResetPrivateFreqDomainGlobalOffset => {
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
            let mut plan: Vec<(u32, Vec<u32>, Option<nvoc_core::ClkDomainFieldSlotsInfo>)> =
                Vec::new();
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
                        Err(e) => {
                            warnings.push(format!("{name}(bit {domain_bit}) slot {slot}: {e}"))
                        }
                    }
                }
            }
            Ok(json!({
                "applied": applied,
                "warnings": warnings,
                "slot_resolution_notes": slot_resolution_notes,
            }))
        }
        Command::SetGpuClock => {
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
        Command::ResetGpuClock => {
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
        Command::SetPrivateTargetTempLimit => {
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
        Command::SetTempLimit => {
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
                                                    |((t, f), (wt, wf))| {
                                                        (*t - wt).abs() < 0.01 && f == wf
                                                    },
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
        Command::SetFanSpeed => {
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
        Command::SetFreqLock => set_locked_clocks(target, adapter, invocation),
        Command::SetGpcVoltLock => {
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
        Command::OemOcScanner => {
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
        Command::SetPrivateForcedPstateLockUser => {
            let pstate = parse_u32(&invocation.positionals[0], "pstate")?;
            let set_type = match invocation.options.get("set-type").and_then(|v| v.first()) {
                Some(s) => parse_u32(s, "set-type")?,
                None => 2,
            };
            run(target, SetForcePstate { pstate, set_type })?;
            Ok(json!({"applied": true, "pstate": pstate, "set_type": set_type}))
        }
        Command::RestartDisplayDriver => {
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
        Command::ResetPrivateForcedPstateLockUser => {
            run(target, ResetForcePstate)?;
            Ok(json!({"applied": true, "action": "release"}))
        }
        Command::SetBatteryBoost2Status => {
            let enable = parse_bool(&invocation.positionals[0])?;
            run(target, SetBb2Active { enable })?;
            Ok(json!({"applied": true, "bb2": enable}))
        }
        Command::SetWhisperMode2Status => {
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
        Command::SetPublicVftablePointOffset => {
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
                        .map(|((_voltage, _frequency, delta, _default), i)| {
                            (*i, KilohertzDelta(delta))
                        })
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
        Command::SetPublicVftableRangeOffset => {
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
        Command::SetPstateLockViaMemRange => {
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
        Command::SetLegacyApplicationFreqLock => {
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
        Command::SetLegacyGpcRailOvervoltLimit => {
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
        Command::SetOvervoltUv => {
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
        Command::SetPublicGpcRailVoltBoost => {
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
        Command::SetAutoboostStatus => {
            let enabled = parse_bool(&invocation.positionals[0])?;
            run(target, SetAutoboostStatus { enabled })?;
            Ok(json!({"applied": true, "enabled": enabled}))
        }
        Command::ResetAutoboostStatus => {
            let enabled = parse_bool(&invocation.positionals[0])?;
            run(target, ResetAutoboostStatus { enabled })?;
            Ok(json!({"applied": true, "enabled": enabled}))
        }
        Command::SetAutoboostSupport => {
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
        Command::SetEdid => {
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
        Command::ClearEdid => {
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
        Command::SetLegacyFreq => {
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
        Command::ResetLegacyApplicationFreqLock => {
            run(target, ResetLegacyApplicationFreqLock)?;
            Ok(json!({"applied": true}))
        }
        Command::ResetFreqLock => {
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
        Command::ResetFanSpeed => {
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
        Command::ResetPublicVftableOffset => {
            let domain = option_vfp_reset_domain(invocation)?;
            run(target, ResetPublicVftableOffset { domain })?;
            Ok(json!({"applied": true, "domain": vfp_reset_domain_label(domain)}))
        }
        Command::ResetPublicVftableGpcLock => {
            run(target, ResetPublicVftableGpcLock)?;
            Ok(json!({"applied": true}))
        }
        Command::ResetPrivateVftableOffset => {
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
        Command::ResetPublicTgpPercent => {
            run(target, ResetNvapiPowerLimits)?;
            Ok(json!({"applied": true}))
        }
        Command::ResetTempLimit => {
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
        Command::ResetLegacyGpcRailOvervoltLimit => {
            run(target, ResetLegacyGpcRailOvervoltLimit)?;
            Ok(json!({"applied": true}))
        }
        Command::ResetPstateGlobalFreqOffset => {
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
        Command::ResetPublicGpcRailVoltBoost => {
            run(
                target,
                SetVoltageBoost {
                    boost: Percentage(0),
                },
            )?;
            Ok(json!({"applied": true, "voltage_boost_percent": 0}))
        }
    }
}

/// Parse a VFP CSV file (header `voltage,frequency,delta,default_frequency`,
/// then one row per curve point). Fixed 4-column plain-integer format — same
/// as the auto-optimizer exporter wrote, no quoting to handle.
fn parse_vfp_csv(path: &str) -> CliResult<Vec<(u32, u32, i32, u32)>> {
    let text = std::fs::read_to_string(path)
        .map_err(|err| CliError::new(format!("cannot read CSV file {path:?}: {err}")))?;
    let mut rows = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        // Optional header (the exporter writes one); skip it.
        if number == 0 && line.starts_with("voltage") {
            continue;
        }
        let mut fields = line.split(',');
        let parse = |field: Option<&str>, column: &str| -> CliResult<i64> {
            field
                .and_then(|raw| raw.trim().parse().ok())
                .ok_or_else(|| {
                    CliError::new(format!(
                        "{path:?} line {}: missing or non-numeric {column}",
                        number + 1
                    ))
                })
        };
        let voltage = parse(fields.next(), "voltage")? as u32;
        let frequency = parse(fields.next(), "frequency")? as u32;
        let delta = parse(fields.next(), "delta")? as i32;
        let default_frequency = parse(fields.next(), "default_frequency")? as u32;
        rows.push((voltage, frequency, delta, default_frequency));
    }
    Ok(rows)
}

fn get_vfp(target: &GpuTarget<'_>, invocation: &Invocation) -> CliResult<Value> {
    // CSV variant: single-domain curve to a file, same column order the
    // auto-optimizer exporter wrote (voltage,frequency,delta,default_frequency).
    if let Some(path) = option_one(invocation, "output-csv") {
        let domain = option_one(invocation, "domain")
            .map(parse_domain)
            .transpose()?
            .ok_or_else(|| {
                CliError::new(
                    "get-public-vftable --output-csv requires --domain (a CSV file carries one \
                     domain's curve; use gpc or memory)",
                )
            })?;
        let infer_missing_default = option_bool(invocation, "infer-missing-field", false)?;
        let points = run(
            target,
            QueryDomainVfpPoints {
                domain,
                infer_missing_default,
                indexed: true,
            },
        )?
        .output;
        let mut csv = String::from("voltage,frequency,delta,default_frequency\n");
        for (_, point) in &points {
            csv.push_str(&format!(
                "{},{},{},{}\n",
                point.voltage.0, point.frequency.0, point.delta.0, point.default_frequency.0
            ));
        }
        std::fs::write(path, &csv)
            .map_err(|err| CliError::new(format!("cannot write CSV file {path:?}: {err}")))?;
        return Ok(json!({
            "csv_path": path,
            "domain": domain_label(domain),
            "rows": points.len(),
        }));
    }

    // Default: dump every domain the public VFP table exposes (graphics 0..N
    // plus the trailing memory entries, e.g. 127..131 on 30/40 series);
    // --domain gpc|memory narrows to one segment via the per-domain table.
    let domains: Vec<ClockDomain> = match option_one(invocation, "domain") {
        Some(raw) => vec![parse_domain(raw)?],
        None => vec![ClockDomain::Graphics, ClockDomain::Memory],
    };
    let indexed = option_bool(invocation, "indexed", true)?;
    // Faithful read by default; the flag opts into deriving the default as
    // current − delta where the driver leaves it empty (Pascal/Turing).
    let infer_missing_default = option_bool(invocation, "infer-missing-field", false)?;

    let mut points = Vec::new();
    let mut segments = Vec::new();
    let mut missing_domains = Vec::new();
    for &domain in &domains {
        match run(
            target,
            QueryDomainVfpPoints {
                domain,
                infer_missing_default,
                indexed,
            },
        ) {
            Ok(out) => {
                let output = out.output;
                let seg_count = output.len();
                let first_index = output.first().map(|(i, _)| *i);
                let last_index = output.last().map(|(i, _)| *i);
                for (index, point) in output {
                    points.push(json!({
                        "domain": domain_label(domain),
                        "index": index,
                        "point_type": vfp_point_type_label(point.point_type),
                        "voltage_uv": point.voltage.0,
                        "voltage_mv": point.voltage.0 as f64 / 1000.0,
                        "frequency_khz": point.frequency.0,
                        "frequency_mhz": point.frequency.0 as f64 / 1000.0,
                        "delta_khz": point.delta.0,
                        "delta_mhz": point.delta.0 as f64 / 1000.0,
                        "default_frequency_khz": point.default_frequency.0,
                        "default_frequency_mhz": point.default_frequency.0 as f64 / 1000.0,
                    }));
                }
                segments.push(json!({
                    "domain": domain_label(domain),
                    "count": seg_count,
                    "first_index": first_index,
                    "last_index": last_index,
                }));
            }
            // A GPU without a memory V/F segment (or a driver that rejects the
            // domain) is not fatal for the default all-domains dump — report
            // it and still emit the graphics curve.
            Err(err) if domains.len() > 1 => missing_domains.push(json!({
                "domain": domain_label(domain),
                "error": err.to_string(),
            })),
            Err(err) => return Err(err.into()),
        }
    }

    Ok(json!({
        "domain": if domains.len() == 1 { json!(domain_label(domains[0])) } else { json!("all") },
        "indexed": indexed,
        "infer_missing_field": infer_missing_default,
        "segments": segments,
        "missing_domains": missing_domains,
        "points": points,
    }))
}

/// Human-friendly label for the public VFP point type
/// (NV_GPU_CLOCK_CLIENT_CLK_VF_POINT_TYPE).
fn vfp_point_type_label(point_type: VfPointType) -> &'static str {
    match point_type {
        VfPointType::Prog => "programmable",
        VfPointType::Fixed => "fixed",
        VfPointType::Dyn => "dyn",
        _ => "unknown",
    }
}

/// `get-vbios -i <file>`: parse a local ROM dump offline. Mirrors the live
/// paths' output shapes (same decode functions, same formatter sniffing);
/// NvAPI-only metadata (security_flags, status_string) is absent by design.
/// `set-power-command --kmd` 处理器:位置参数 = 目标墙(W 或 mw 后缀),
/// 调 core::kmd::power 的全周期原子流,输出步骤日志与已验证事实。
fn execute_set_power_command_kmd(
    invocation: &Invocation,
    command: Command,
) -> CliResult<Execution> {
    if !invocation.options.contains_key("force") {
        return Err(CliError::new(
            "--kmd requires --force (kernel wall raise is beyond every driver envelope)",
        ));
    }
    #[cfg(not(windows))]
    {
        let _ = invocation;
        let _ = command;
        Err(CliError::new("--kmd is Windows-only"))
    }
    #[cfg(windows)]
    {
        #[cfg(target_arch = "aarch64")]
        {
            let _ = invocation;
            let _ = command;
            // pmxdrv.sys 只有 x64 构建;WoA 内核无 x64 模拟,任何路径都装载
            // 不上 —— fail-fast,不等到 StartService 报坏 exe 格式(193)。
            Err(CliError::new(
                "--kmd requires an x64 kernel driver; Windows ARM64 cannot load x64 drivers (no kernel-mode emulation)",
            ))
        }

        #[cfg(target_arch = "x86_64")]
        {
            let value_raw = parse_power_channel_value(&invocation.positionals[0])?;
            // kmd 语义:目标墙(租约单位 mW;墙下限 50 W 由 core 门把守)
            let wall_mw = value_raw;
            // --pmxdrvpath 缺省用内嵌载荷;显式路径仍走手动副本(向后兼容)
            let outcome = match option_one(invocation, "pmxdrvpath") {
                Some(raw) => {
                    nvoc_core::kmd::power::set_power_wall_kmd(wall_mw, std::path::Path::new(raw))
                }
                None => nvoc_core::kmd::power::set_power_wall_kmd_embedded(wall_mw),
            }
            .map_err(|e| CliError::new(format!("kmd wall raise failed: {e}")))?;
            let steps = outcome
                .steps
                .iter()
                .map(|s| format!("  {s}"))
                .collect::<Vec<_>>();
            let mut value = json!({
                "kmd": true,
                "arm": outcome.arm.as_str(),
                "wall_before_mw": outcome.wall_before_mw,
                "wall_after_mw": outcome.wall_after_mw,
                "tgp_written_w": outcome.tgp_written_w,
                "tgp_note": outcome.tgp_write_note,
                "lease_written_mw": outcome.lease_written_mw,
                "lease_note": outcome.lease_note,
                "layout": outcome.layout_summary,
                "service": outcome.service,
                "steps": steps,
                "note": "wall field write is volatile (resets on reboot); repeat per boot. Load test before trusting the new wall",
            });
            if let Some(root) = &outcome.root {
                value["root_va"] = json!(format!("{:#016X}", root.root_va));
                value["root_frame"] = json!(format!("{:#X}", root.frame_root));
                value["upper_frame"] = json!(format!("{:#X}", root.frame_upper));
            }
            if let Some(board) = &outcome.board {
                value["board_page_va"] = json!(format!("{:#016X}", board.page_va));
                value["board_frame"] = json!(format!("{:#X}", board.frame));
                value["window_offsets"] = json!({
                    "kind": board.row_kind,
                    "max": board.max_off,
                    "max_all": board.max_offs,
                    "cur": board.cur_off,
                    "def": board.def_off,
                    "min": board.min_off,
                });
                value["live_window"] = json!({
                    "current_mw": board.live_current_mw,
                    "default_mw": board.live_default_mw,
                    "max_mw": board.live_max_mw,
                    "min_mw": board.live_min_mw,
                });
                value["window_followed"] = json!(board.window_followed);
                value["followers"] = json!(board.followers);
                value["percent_written"] = json!(board.percent_written);
                value["current_readback_mw"] = json!(board.current_readback_mw);
                value["candidates_seen"] = json!(board.candidates_seen);
            }
            Ok(Execution {
                function: command.name(),
                command,
                backend: "kmd".to_string(),
                warnings: Vec::new(),
                results: vec![TargetResult {
                    gpu_id: None,
                    backend: "kmd",
                    ok: true,
                    output: Some(value),
                    error: None,
                }],
            })
        }
    }
}

fn execute_get_vbios_file(
    invocation: &Invocation,
    command: Command,
    path: &str,
) -> CliResult<Execution> {
    if invocation.options.contains_key("out") {
        return Err(CliError::new(
            "--out writes the live-read image and is not applicable with -i/--input",
        ));
    }
    let image = std::fs::read(path)
        .map_err(|e| CliError::new(format!("failed to read VBIOS file {path:?}: {e}")))?;
    if image.len() < 0x40 {
        return Err(CliError::new(format!(
            "VBIOS file {path:?} too small ({:?} bytes)",
            image.len()
        )));
    }

    // --verbose 合并了退役的 --enable-detail-parser / --maxwell-vftable-decode。
    let detail = invocation.options.contains_key("verbose");
    let dump = invocation.options.contains_key("dump");
    let value = if detail {
        decode_vbios_detail(&image)?
    } else if dump {
        let bit_summary = vbios::parse_bit(&image).ok();
        let fermi_model = bit_summary
            .as_ref()
            .map(|s| vbios::parse_fermi_model(&image, s));
        json!({
            "size": image.len(),
            "path": path,
            "boot_magic": format!("{:02x} {:02x}", image[0], image[1]),
            "bit": bit_summary.as_ref().map(|s| s.to_json()),
            "fermi_model": fermi_model,
        })
    } else {
        let bit = vbios::parse_bit(&image).ok();
        json!({
            "size": image.len(),
            "path": path,
            "boot_magic": format!("{:02x} {:02x}", image[0], image[1]),
            "bit_offset": find_bit_signature(&image),
            "bit_tokens": bit.as_ref().map(|s| s.tokens.len()),
            "nvgi": nvoc_core::vbios::legacy::parse_nvgi(&image).map(|n| json!({
                "version": n.version,
                "total_data_size": n.total_data_size,
                "xve_sub_vendor": format!("{:#06x}", n.xve_sub_vendor),
                "xve_subsystem_id": format!("{:#06x}", n.xve_subsystem_id),
            })),
        })
    };

    Ok(Execution {
        function: "get-vbios",
        command,
        backend: "file".to_string(),
        warnings: vec![],
        results: vec![TargetResult {
            gpu_id: None,
            backend: "file",
            ok: true,
            output: Some(value),
            error: None,
        }],
    })
}

/// `diff-vbios LEFT RIGHT`：离线全量差分（无 GPU/NVAPI 依赖）。
fn execute_diff_vbios(invocation: &Invocation, command: Command) -> CliResult<Execution> {
    if invocation.positionals.len() != 2 {
        return Err(CliError::new(
            "diff-vbios: expected exactly two image paths (LEFT RIGHT)",
        ));
    }
    let left_path = invocation.positionals[0].as_str();
    let right_path = invocation.positionals[1].as_str();
    let left = std::fs::read(left_path)
        .map_err(|e| CliError::new(format!("failed to read LEFT {left_path:?}: {e}")))?;
    let right = std::fs::read(right_path)
        .map_err(|e| CliError::new(format!("failed to read RIGHT {right_path:?}: {e}")))?;
    let max_runs = match invocation.options.get("max-runs").and_then(|v| v.first()) {
        Some(raw) => parse_usize(raw, "--max-runs")?,
        None => 2048,
    };
    let diff = nvoc_core::vbios::diff::diff_images(&left, &right, max_runs);
    let mut value = serde_json::to_value(&diff)?;
    value["left_path"] = json!(left_path);
    value["right_path"] = json!(right_path);
    Ok(Execution {
        function: "diff-vbios",
        command,
        backend: "file".to_string(),
        warnings: vec![],
        results: vec![TargetResult {
            gpu_id: None,
            backend: "file",
            ok: true,
            output: Some(value),
            error: None,
        }],
    })
}

/// `get-vbios-override --dump-dir` 的落盘实现（只读）：每个 NVIDIA 适配器
/// 一个子目录 + `manifest.json`。返回顶部清单；handler 与 code-43 安全的
/// registry-only 渲染器共用。
#[cfg(windows)]
fn dump_vbios_override_adapters(
    statuses: &[nvoc_core::result::VbiosOverrideAdapterStatus],
    dir: &str,
    include_all: bool,
) -> CliResult<Vec<Value>> {
    std::fs::create_dir_all(dir)
        .map_err(|e| CliError::new(format!("failed to create --dump-dir {dir:?}: {e}")))?;
    let mut dump_entries: Vec<Value> = Vec::new();
    for a in statuses.iter().filter(|a| include_all || a.is_nvidia) {
        let sub = format!("{:02x}-{:02x}-{}", a.bus, a.device, a.func);
        let subdir = Path::new(dir).join(&sub);
        std::fs::create_dir_all(&subdir)
            .map_err(|e| CliError::new(format!("failed to create dump dir {subdir:?}: {e}")))?;
        let vbios = nvoc_core::vbios_override::read_override(&a.instance_id)
            .map_err(|e| CliError::new(format!("dump vbios: {e}")))?;
        let session = nvoc_core::vbios_override::read_session_vbios(&a.instance_id)
            .map_err(|e| CliError::new(format!("dump Session\\vbios: {e}")))?;
        let fragments = nvoc_core::vbios_override::read_romoverride_fragments(&a.instance_id)
            .map_err(|e| CliError::new(format!("dump romOverride: {e}")))?;
        let mut manifest = json!({
            "instance_id": a.instance_id,
            "description": a.description,
            "pci": format!("{:02x}:{:02x}.{}", a.bus, a.device, a.func),
            "session_vbios_source": a.session_vbios_source,
            "session_vbios_len": a.session_vbios_len,
            "mvolt_romoverride_present": !fragments.is_empty(),
        });
        let write_image = |value: &mut Value, key: &str, file: &str, bytes: &[u8]| {
            std::fs::write(subdir.join(file), bytes)
                .map_err(|e| CliError::new(format!("failed to write {file:?}: {e}")))?;
            value[key] = json!({
                "file": file,
                "len": bytes.len(),
                "sha256": nvoc_core::vbios::diff::sha256_hex(bytes),
                "images": nvoc_core::vbios::diff::image_spans(bytes),
            });
            Ok::<(), CliError>(())
        };
        match &vbios {
            Some(bytes) => write_image(&mut manifest, "vbios", "vbios.bin", bytes)?,
            None => manifest["vbios"] = Value::Null,
        }
        match &session {
            Some(bytes) => write_image(&mut manifest, "session_vbios", "session-vbios.bin", bytes)?,
            None => manifest["session_vbios"] = Value::Null,
        }
        let mut fragment_rows = Vec::with_capacity(fragments.len());
        for f in &fragments {
            let file = format!("{}.bin", f.name);
            std::fs::write(subdir.join(&file), &f.raw)
                .map_err(|e| CliError::new(format!("failed to write {file:?}: {e}")))?;
            fragment_rows.push(json!({
                "name": f.name,
                "file": file,
                "version_gate": format!("{:08x}/{:02x}", f.version_gate_a, f.version_gate_b),
                "offset": f.offset,
                "len": f.len,
                "data_hex": f.data_hex,
                "raw_len": f.raw.len(),
            }));
        }
        manifest["fragments"] = json!(fragment_rows);
        std::fs::write(
            subdir.join("manifest.json"),
            serde_json::to_vec_pretty(&manifest)
                .map_err(|e| CliError::new(format!("manifest json: {e}")))?,
        )
        .map_err(|e| CliError::new(format!("failed to write manifest: {e}")))?;
        dump_entries.push(json!({
            "pci": format!("{:02x}:{:02x}.{}", a.bus, a.device, a.func),
            "instance_id": a.instance_id,
            "dir": subdir.to_string_lossy(),
            "vbios_sha256": manifest["vbios"]["sha256"],
            "session_vbios_sha256": manifest["session_vbios"]["sha256"],
            "fragment_count": fragments.len(),
        }));
    }
    let top = json!({
        "value": "vbios",
        "note": "raw registry dump: diff vbios.bin / session-vbios.bin against get-vbios --out and set-vbios-override --dry-run --out with `nvoc-cli diff-vbios`",
        "adapters": &dump_entries,
    });
    std::fs::write(
        Path::new(dir).join("manifest.json"),
        serde_json::to_vec_pretty(&top)
            .map_err(|e| CliError::new(format!("manifest json: {e}")))?,
    )
    .map_err(|e| CliError::new(format!("failed to write dump manifest: {e}")))?;
    Ok(dump_entries)
}

/// Boost 2.0 V/F ladder JSON (get-public-vftable points shape), or `None` when
/// the image carries no ladder. The ladder lives at BIT 'P'+0x34 (v0x10, RE'd
/// off MaxwellBiosTweaker 1.36 via ILSpy): 79×5B GPC points (u16 half-MHz +
/// vmap index) plus 6×8B pstate boundary marks. Point voltage =
/// vmap[entry.vmap_index]. Present on Maxwell/Kepler; Pascal+ replaced it with
/// the Virtual P-State tables.
fn boost_ladder_json(image: &[u8]) -> CliResult<Option<Value>> {
    let vb = nvoc_core::vbios::legacy::parse(image)?;
    let Some(ladder) = &vb.boost_ladder else {
        return Ok(None);
    };
    let last_index = ladder.entries.len().saturating_sub(1);
    let points: Vec<Value> = ladder
        .entries
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let (voltage_uv, voltage_max_uv) = vb.ladder_voltage_uv(e.vmap_index).unwrap_or((0, 0));
            json!({
                "index": i,
                "frequency_khz": u32::from(e.freq_mhz_x2) * 500,
                "frequency_mhz": f64::from(e.freq_mhz_x2) / 2.0,
                "voltage_uv": voltage_uv,
                "voltage_mv": f64::from(voltage_uv) / 1000.0,
                "voltage_max_uv": voltage_max_uv,
                "vmap_index": e.vmap_index,
            })
        })
        .collect();
    let pstate_marks: Vec<Value> = ladder
        .marks
        .iter()
        .map(|m| {
            json!({
                "pstate": nvoc_core::vbios::legacy::pstate_display_name(m.pstate_raw),
                "code_raw": format!("{:#06x}", m.code_raw),
                "index": m.ladder_index,
            })
        })
        .collect();
    Ok(Some(json!({
        "domain": "graphics",
        "indexed": true,
        "source": "vbios-boost-ladder",
        "table_version": format!("{:#04x}", ladder.ver),
        "segments": [{
            "domain": "graphics",
            "count": ladder.entries.len(),
            "first_index": 0,
            "last_index": last_index,
        }],
        "missing_domains": [],
        "pstate_marks": pstate_marks,
        "points": points,
        "warnings": vb.warnings,
    })))
}

/// Full detail decoder for `get-vbios --verbose` (née --pascal-vp-decode).
/// Unlike the Maxwell ladder (BIT 'P'+0x34), the
/// Pascal+ VP table sits outside the BIT pointer chain and is pattern-scanned:
/// a `20 XX 01` header whose length byte encodes the generation (0x10/12
/// Pascal, 0x13 Turing, 0x15 Ampere, 0x17 Ada), boost profiles walking
/// backwards from the header, and 41B-stride ladder entries (u32 LE = MHz ×
/// 2^15, 15 fractional bits) terminated at freq 0. VP points carry NO voltage
/// — Pascal per-point voltage lives in a separate BIT table, which is why
/// voltage editing was never achieved by the reference tooling. On pre-Pascal
/// images (no VP table) the decoder falls back to the Boost 2.0 ladder as the
/// top-level points source, so Maxwell/Kepler stay a subset of this output.
/// VP semantics per JadeRover's Nvidia-vBIOS-Clock-Power-Tweaker RE; pending
/// bit-level calibration against a real programmer dump (raw values are
/// included for that purpose).
/// Blackwell（50 系）detail 解码。容器与 NVGI 族完全不同（`4C` 头、
/// BIT token 相对 55AA 镜像基址、'P' 槽需 per-build delta 重定位、功率
/// 走 TLV 记录锚），VP/boost-ladder 均不存在——独立 JSON 分支。
fn decode_blackwell_detail(image: &[u8]) -> CliResult<Value> {
    let info = nvoc_core::vbios::legacy::find_blackwell(image)
        .ok_or_else(|| CliError::new("not a Blackwell container (4C C0/4C FF)"))?;
    let bit_entries =
        nvoc_core::vbios::legacy::bit_entries(image, info.bit_offset, info.image_base)
            .unwrap_or_default();
    // 'B' 版本（BCD BE 段）。
    let bios_version = bit_entries.iter().find(|e| e.id == b'B').and_then(|e| {
        let t = info.image_base + usize::from(e.offset);
        if t + 5 > image.len() {
            return None;
        }
        let v = u32::from(image[t])
            | u32::from(image[t + 1]) << 8
            | u32::from(image[t + 2]) << 16
            | u32::from(image[t + 3]) << 24;
        Some(format!(
            "{:02x}.{:02x}.{:02x}.{:02x}.{:02X}",
            (v >> 24) & 0xFF,
            (v >> 16) & 0xFF,
            (v >> 8) & 0xFF,
            v & 0xFF,
            image[t + 4]
        ))
    });
    // 'i' InternalUse（同一布局，基址 = info.image_base）。
    let internal_use = match nvoc_core::vbios::legacy::find_internal_use_at(image, info.image_base)
    {
        Ok(Some(iu)) => json!({
            "present": true,
            "version": iu.version,
            "build_date": iu.build_date,
            "project": iu.project,
            "project_sku": iu.project_sku,
            "chip_sku": iu.chip_sku,
            "board_id": iu.board_id,
            "cert_flag": iu.cert_flag,
            "build_guid": iu.build_guid
                .map(|g| g.iter().map(|b| format!("{b:02x}")).collect::<String>()),
            "tail_len": iu.tail_raw.len(),
        }),
        Ok(None) => json!({"present": false}),
        Err(e) => json!({"present": false, "note": format!("{e}")}),
    };
    let perf = json!({
        "table_offset": info.perf.as_ref().map(|p| p.table_offset),
        "slot_count": info.perf.as_ref().map(|p| p.slots.len()),
        "delta": info.perf.as_ref().and_then(|p| p.delta).map(|d| format!("{d:#x}")),
    });
    let power = info.power.map(|p| {
        json!({
            "anchor_offset": p.anchor_offset,
            "budget_raw": p.budget_raw,
            "rated_mw": p.rated_mw,
            "max_mw": p.max_mw,
            "rated_watt": f64::from(p.rated_mw) / 1000.0,
            "max_watt": f64::from(p.max_mw) / 1000.0,
        })
    });
    Ok(json!({
        "domain": "graphics",
        "indexed": false,
        "source": "vbios-blackwell",
        "container": {
            "magic": format!("{:02x} {:02x}", image[0], image[1]),
            "size": image.len(),
            "bit_offset": info.bit_offset,
            "image_base": info.image_base,
            "token_count": info.token_count,
        },
        "bios_version": bios_version,
        "internal_use": internal_use,
        "perf_pointers": perf,
        "power": power,
        "thermal": {
            "slowdown_c": info.slowdown_c,
        },
        "fan": {
            "curve": info.fan_curves.iter().map(|p| json!({
                "temp_c": p.temp_c,
                "rpm": p.rpm,
            })).collect::<Vec<_>>(),
            "cooler_pairs": info.fan_cooler_pairs.iter().map(|(min, max)| json!({
                "min_rpm": min,
                "max_rpm": max,
            })).collect::<Vec<_>>(),
        },
        "nvgi": nvoc_core::vbios::legacy::parse_nvgi(image).map(|n| json!({
            "version": n.version,
            "header_len": n.header_len,
            "total_data_size": n.total_data_size,
            "xve_sub_vendor": format!("{:#06x}", n.xve_sub_vendor),
            "xve_subsystem_id": format!("{:#06x}", n.xve_subsystem_id),
        })),
        "structural": structural_sections_json(image),
        "warnings": Vec::<String>::new(),
    }))
}

/// 结构层（vix-editor 对照补差）detail JSON：镜像链 + 架构门 + 按族表解码。
/// 任何一层解不出都降级为段落内 `unsupported`——fail-closed 的形状（如
/// compare REL、未审时钟布局）就地标注，而不是让整个 detail 失败。
fn structural_sections_json(image: &[u8]) -> Value {
    use nvoc_core::vbios::families::Family;
    let (pci, extended, issues) = nvoc_core::vbios::image_chain::scan_images(image);
    let image_entry = |p: &nvoc_core::vbios::image_chain::RomImage| {
        json!({
            "kind": if p.kind == nvoc_core::vbios::image_chain::ImageKind::Pcir { "PCIR" } else { "NPDS" },
            "start": p.start,
            "end": p.end,
            "size": p.size,
            "vendor": format!("{:04x}", p.vendor),
            "device": format!("{:04x}", p.device),
            "type": format!("{:#04x}", p.image_type),
            "last": p.last,
            // PCIR 版本（2=2.2、3=3.0）与 EFI 头细节（subsystem/机器类型/
            // 压缩类型；GOP 镜像的压缩类型是 envytools bios.c 的 EFI 头
            // +0xC 字段，1 = NVIDIA 自定义压缩容器）。
            "pcir_rev": if p.kind == nvoc_core::vbios::image_chain::ImageKind::Pcir {
                json!(p.pcir_rev)
            } else {
                Value::Null
            },
            "efi_subsystem": p.efi_subsystem,
            "efi_machine": p.efi_machine.map(|m| format!("{m:#06x}")),
            "efi_compression": p.efi_compression,
        })
    };
    let mut chain = json!({
        "pci_images": pci.iter().map(image_entry).collect::<Vec<_>>(),
        "npds_images": extended.iter().map(image_entry).collect::<Vec<_>>(),
        "issues": issues.iter().map(|i| json!({"code": i.code_name(), "offset": i.offset})).collect::<Vec<_>>(),
    });
    let Some(legacy) = pci.iter().find(|p| p.is_legacy()) else {
        chain["status"] = json!("no-legacy-image");
        return json!({"image_chain": chain});
    };
    let versions = nvoc_core::vbios::families::scan_bios_versions(image);
    let refs: Vec<&str> = versions.iter().map(|s| s.as_str()).collect();
    let arch = nvoc_core::vbios::families::architecture(legacy.device, &refs);
    let mut out = json!({
        "image_chain": chain,
        "architecture": {
            "pci_device": format!("10de:{:04x}", legacy.device),
            "family": arch.family.map(|f| f.name()),
            "product": arch.product,
            "in_scope": arch.in_scope,
            "bios_family_consistent": arch.bios_family_consistent,
            "bios_versions": versions,
        },
    });
    // BIT_C[2] CLK_DOMAIN 全局 V/F offset 范围门（Pascal v0x10 / Turing
    // v0x35 / Ampere-Ada v0x40 共用 entry+3/+5 的 i16 MHz 字段）。
    if let Ok(Some(gate)) = nvoc_core::vbios::legacy::find_clock_domain_gate(image) {
        out["clock_domain_gate"] = json!({
            "table_offset": gate.table_offset,
            "version": format!("{:#04x}", gate.version),
            "header_size": gate.header_size,
            "entry_size": gate.entry_size,
            "entry_count": gate.entry_count,
            "master_flags": format!("{:#04x}", gate.master_flags),
            "minimum_offset": gate.minimum_offset,
            "maximum_offset": gate.maximum_offset,
            "minimum_mhz": gate.minimum_mhz,
            "maximum_mhz": gate.maximum_mhz,
            "rows": gate.rows.iter().map(|r| json!({
                "index": r.index,
                "entry_offset": r.entry_offset,
                "master": r.master,
                "flags": format!("{:#04x}", r.flags),
                "minimum_mhz": r.minimum_mhz,
                "maximum_mhz": r.maximum_mhz,
            })).collect::<Vec<_>>(),
        });
    }
    let Some((family, inferred)) = nvoc_core::vbios::tables_v3::detect_family(image) else {
        out["status"] = json!("pre-vliw-legacy");
        return out;
    };
    if inferred {
        out["architecture"]["family_inferred"] = json!(true);
    }
    if family == Family::BlackwellGb20x {
        let layout = match nvoc_core::vbios::gb20x::parse_layout(image) {
            Ok(l) => l,
            Err(e) => {
                out["gb20x"] = json!({"status": "unsupported", "reason": e.to_string()});
                return out;
            }
        };
        let integrity = nvoc_core::vbios::gb20x::integrity(image, &layout);
        out["gb20x"] = json!({
            "integrity": {
                "valid": integrity.valid,
                "object_count": integrity.object_count,
                "directory_sha384_valid": integrity.directory_sha384_valid,
                "bad_object_ids": integrity.bad_object_ids,
                "image_checksums": integrity.image_checksums,
                "legacy_directory_present": layout.legacy_dir.is_some(),
            },
            "rails": nvoc_core::vbios::gb20x::rails(image, &layout).ok().map(|t| json!(t.rows.iter().map(|r| json!({
                "name": r.name, "boot_voltage_uv": r.boot_voltage_uv,
                "selectors": r.selectors.iter().map(|(role, off, raw)| json!({
                    "role": role.name(), "offset": off, "raw": raw, "absent": *raw == 0xFFFF,
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>())),
            "voltage_walls": nvoc_core::vbios::gb20x::voltage_walls(image, &layout).ok().map(|w| json!(w.iter().map(|x| json!({
                "rail": x.rail_name, "role": x.role_name,
                "selector": format!("{:#06x}", x.selector_raw), "absent": x.absent,
                "equation_offset": x.equation_offset,
                "kind": x.equation_kind_raw,
                "clamp_mv": x.clamp_uv.map(|(a, b)| (a as f64 / 1000.0, b as f64 / 1000.0)),
                "constant_mv": x.constant_uv.map(|v| v as f64 / 1000.0),
                "tree_state": x.tree_state,
                "pinned_mv": x.pinned_uv.map(|v| v as f64 / 1000.0),
                "min_offset": x.minimum_offset,
                "max_offset": x.maximum_offset,
                "constant_offset": x.constant_offset,
                "editable_ceiling": x.editable_ceiling,
            })).collect::<Vec<_>>())),
            "vmin": nvoc_core::vbios::gb20x::rail_vmin(image, &layout).ok().map(|v| json!(v.iter().map(|r| json!({
                "rail": r.rail_name, "pinned": r.pinned,
                "value_mv": r.value_uv.map(|u| u as f64 / 1000.0),
                "diagnostic": r.diagnostic,
            })).collect::<Vec<_>>())),
            "clocks": nvoc_core::vbios::gb20x::clock_ranges(image, &layout).ok().map(|c| json!(c.iter().map(|r| json!({
                "domain": r.domain, "min_mhz": r.minimum_mhz, "max_mhz": r.maximum_mhz,
                "range_stored": r.range_stored,
                "minimum_offset": r.minimum_offset, "maximum_offset": r.maximum_offset,
            })).collect::<Vec<_>>())),
            "profiles": nvoc_core::vbios::gb20x::power_profiles(image, &layout).ok().map(|p| json!(p.iter().map(|prof| json!({
                "index": prof.index,
                "entries": prof.entries.iter().map(|e| json!({
                    "policy": e.policy, "field": if e.default_field { "default" } else { "maximum" },
                    "value_raw": e.value_raw,
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>())),
        });
        // vix-editor 对照补差（surfaces 模块）：逐段独立赋值。
        if let Ok(w) = nvoc_core::vbios::gb20x::voltage_walls(image, &layout) {
            let items: Vec<Value> = w
                .iter()
                .map(|x| {
                    json!({
                        "rail": x.rail_name, "role": x.role_name,
                        "selector": format!("{:#06x}", x.selector_raw), "absent": x.absent,
                        "equation_offset": x.equation_offset, "kind": x.equation_kind_raw,
                        "clamp_mv": x.clamp_uv.map(|(a, b)| (a as f64 / 1000.0, b as f64 / 1000.0)),
                        "constant_mv": x.constant_uv.map(|v| v as f64 / 1000.0),
                        "tree_state": x.tree_state, "pinned_mv": x.pinned_uv.map(|v| v as f64 / 1000.0),
                        "min_offset": x.minimum_offset, "max_offset": x.maximum_offset,
                        "constant_offset": x.constant_offset, "editable_ceiling": x.editable_ceiling,
                    })
                })
                .collect();
            out["gb20x"]["voltage_walls"] = Value::Array(items);
        }
        match nvoc_core::vbios::gb20x_surfaces::power_rows_full(image, &layout) {
            Ok(r) => {
                let items: Vec<Value> = r
                    .iter()
                    .map(|x| {
                        // 行语义名 = kind 字节名 + 通道 role 名（26B 判定，
                        // 与 3x power rows 渲染同源——用户裁定统一格式）。
                        let role = nvoc_core::vbios::gb20x_surfaces::power_channel_bytes(
                            image,
                            &layout,
                            x.monitor,
                        )
                        .and_then(|c| {
                            let name = nvoc_core::vbios::gb20x_surfaces::channel_role_name(&c);
                            (!name.is_empty()).then(|| name.to_string())
                        });
                        json!({
                            "row": x.row, "kind": x.kind, "kind_name": x.kind_name,
                            "unit": if x.unit_ma { "mA" } else { "mW" }, "monitor": x.monitor,
                            "role": role,
                            "min_raw": x.minimum_raw, "default_raw": x.default_raw, "max_raw": x.maximum_raw,
                            "min_offset": x.minimum_offset, "default_offset": x.default_offset,
                            "max_offset": x.maximum_offset, "ordered": x.ordered,
                        })
                    })
                    .collect();
                out["gb20x"]["power_rows"] = Value::Array(items);
            }
            Err(e) => out["gb20x"]["power_rows"] = json!({"error": e.to_string()}),
        }
        out["gb20x"]["notebook_power_layout"] =
            nvoc_core::vbios::gb20x_surfaces::notebook_power_layout(image, &layout)
                .ok()
                .map(|v| json!(v))
                .unwrap_or(Value::Null);
        if let Ok(Some((off, row, state))) =
            nvoc_core::vbios::gb20x_surfaces::runtime_limit_slot(image, &layout)
        {
            out["gb20x"]["runtime_limit_slot"] = json!({"offset": off, "row": row, "state": state});
        }
        if let Ok(Some(v)) = nvoc_core::vbios::gb20x_surfaces::notebook_base_tgp(image, &layout) {
            out["gb20x"]["notebook_base_tgp"] = json!(v);
        }
        if let Ok(Some(e)) = nvoc_core::vbios::gb20x_surfaces::thermal_policies(image, &layout) {
            let items: Vec<Value> = e
                .iter()
                .map(|x| {
                    json!({
                        "index": x.index, "offset": x.offset, "policy_class": x.policy_class,
                        "byte1": x.byte1, "temperatures_raw_1_32c": x.temperatures_raw,
                    })
                })
                .collect();
            out["gb20x"]["thermal_policies"] = Value::Array(items);
        }
        if let Ok(Some((offsets, clocks))) =
            nvoc_core::vbios::gb20x_surfaces::factory_clocks(image, &layout)
        {
            out["gb20x"]["factory_clocks"] = json!({
                "offsets": offsets.iter().map(|x| json!({"index": x.index, "offset": x.offset, "flag": x.flag, "khz": x.khz})).collect::<Vec<_>>(),
                "clocks": clocks.iter().map(|x| json!({"index": x.index, "offset": x.offset, "flag": x.flag, "khz": x.khz})).collect::<Vec<_>>(),
            });
        }
        if let Ok(Some((controllers, policies))) =
            nvoc_core::vbios::gb20x_surfaces::perf_cf(image, &layout)
        {
            out["gb20x"]["perf_cf"] = json!({
                "controllers": controllers.iter().map(|c| json!({
                    "index": c.index, "kind": c.kind, "target_raw": c.target_raw, "jump_raw": c.jump_raw,
                    "domain": c.domain, "hysteresis_up": c.hysteresis_up, "hysteresis_down": c.hysteresis_down,
                })).collect::<Vec<_>>(),
                "policies": policies.iter().map(|p| json!({
                    "index": p.index, "kind": p.kind, "active": p.active,
                    "conflicts": p.conflicts, "controllers": p.controllers,
                })).collect::<Vec<_>>(),
            });
        }
        if let Ok(t) = nvoc_core::vbios::gb20x_surfaces::lpwr_tables(image, &layout) {
            let items: Vec<Value> = t
                .iter()
                .map(|x| {
                    json!({
                        "name": x.name, "offset": x.offset,
                        "object": format!("{:#x}", x.object_id), "entries": x.entries,
                    })
                })
                .collect();
            out["gb20x"]["lpwr"] = Value::Array(items);
        }
        if let Ok(p) = nvoc_core::vbios::gb20x_surfaces::dram_points(image, &layout) {
            let items: Vec<Value> = p
                .iter()
                .map(|x| {
                    json!({
                        "index": x.index, "offset": x.offset,
                        "flags": format!("{:#04x}", x.flags), "mhz": x.mhz,
                    })
                })
                .collect();
            out["gb20x"]["dram_points"] = Value::Array(items);
        }
        if let Ok(g) = nvoc_core::vbios::gb20x_surfaces::gpc_curve(image, &layout) {
            out["gb20x"]["gpc_curve"] = json!({
                "root": g.root, "root_offset": g.root_offset, "variable": g.variable,
                "slot": g.slot, "slot_offset": g.slot_offset, "current_offset_mhz": g.current_mhz,
            });
        }
        if let Ok(Some(rows)) = nvoc_core::vbios::gb20x_surfaces::fan_coolers(image, &layout) {
            let items: Vec<Value> = rows
                .iter()
                .map(|x| {
                    json!({
                        "index": x.index, "active": x.active, "enable": x.enable,
                        "pwm_frequency_hz": x.pwm_frequency_hz,
                        "pwm_frequency_offset": x.pwm_frequency_offset,
                        "level_min": x.level_minimum, "level_max": x.level_maximum,
                        "rpm_min": x.rpm_minimum, "rpm_max": x.rpm_maximum,
                        "curve_levels": x.curve_levels, "curve_points_temp_rpm": x.curve_points,
                        "stored": x.stored, "flag_byte": x.flag_byte,
                        "row_offset": x.offset, "policy_offset": x.policy_offset,
                        "mapping_offset": x.mapping_offset, "control_offset": x.control_offset,
                        "speed_offset": x.speed_offset,
                    })
                })
                .collect();
            out["gb20x"]["fan_channels"] = Value::Array(items);
        }
        if let Ok(h) = nvoc_core::vbios::gb20x_surfaces::runtime_hooks(image, &layout) {
            out["gb20x"]["runtime_hooks"] = json!({
                "state": h.state, "layout_ok": h.layout_ok, "unused_tail": h.unused_tail,
                "reference_variable": h.reference, "diagnostic": h.diagnostic, "blocked": h.blocked,
                "slots": h.slots.iter().map(|s| json!({
                    "rail": s.rail, "role": s.role, "selector_offset": s.selector_offset,
                    "word": s.word, "hooked": s.hooked, "hook": s.hook,
                    "variable": s.variable, "target": s.target,
                })).collect::<Vec<_>>(),
            });
        }
        if let Ok(Some(f)) = nvoc_core::vbios::gb20x_surfaces::follow_ov(image, &layout) {
            out["gb20x"]["follow_ov"] = json!({
                "index": f.index, "offset": f.offset, "value_mv": f.value_uv as f64 / 1000.0,
                "dedicated": f.dedicated, "copy_slot": f.slot,
            });
        }
        return out;
    }
    // 3x 世代（Turing/Ampere/Ada）
    let ctx = match nvoc_core::vbios::tables_v3::TableContext::new(image, family) {
        Ok(c) => c,
        Err(e) => {
            out["tables_v3"] = json!({"status": "unsupported", "reason": e.to_string()});
            return out;
        }
    };
    out["tables_v3"] = json!({
        "family": family.name(),
        "chain_images": ctx.chain.len(),
        "duplicate_banks": ctx.chain_count,
        "integrity": ctx.integrity(image).into_iter().map(|(name, ok)| json!({"image": name, "checksum_zero": ok})).collect::<Vec<_>>(),
        "power_policy": nvoc_core::vbios::tables_v3::power_policy(image, &ctx).ok().map(|p| {
            let roles = nvoc_core::vbios::tables_v3::power_channels(image, &ctx).ok().map(|c| {
                let mut v = vec![""; usize::from(c.count)];
                for (i, e) in c.entries.iter().enumerate() {
                    v[i] = e.role_name();
                }
                v
            });
            let rows: Vec<Value> = p.rows
                .iter()
                .map(|r| {
                    let role = roles
                        .as_ref()
                        .and_then(|v| v.get(usize::from(r.channel_index)))
                        .copied()
                        .unwrap_or("");
                    json!({
                        "row": r.row, "kind": r.kind, "channel": r.channel_index,
                        "role": role,
                        "minimum_raw": r.minimum_raw, "default_raw": r.default_raw, "maximum_raw": r.maximum_raw,
                        "unit": if r.unit_ma { "mA" } else { "mW" },
                        "maximum_offset": r.maximum_offset,
                    })
                })
                .collect();
            json!({
                "version": format!("{:#04x}", p.version),
                "notebook": p.notebook,
                "tgp_index": p.tgp_index,
                "rows": rows,
            })
        }),
        "power_channels": nvoc_core::vbios::tables_v3::power_channels(image, &ctx).ok().map(|c| json!({
            "count": c.count, "entry_size": c.entry_size,
            "total_board_channels": c.entries.iter().enumerate().filter(|(_, e)| e.is_total_board()).map(|(i, _)| i).collect::<Vec<_>>(),
            "twelve_v_inputs": c.entries.iter().enumerate().filter(|(_, e)| e.is_12v_input()).map(|(i, _)| i).collect::<Vec<_>>(),
            // 每通道监视点角色（vix 通道模板；空 = 未识别）。
            "roles": c.entries.iter().map(|e| e.role_name()).collect::<Vec<_>>(),
            // 每通道标称电压（µV）与感测倍率（Q4.12；1.0 = 标称 shunt）。
            "channel_scaling": c.entries.iter().map(|e| json!({
                "voltage_uv": e.voltage_uv(),
                "scale": e.sense_scale(),
            })).collect::<Vec<_>>(),
        })),
        "rails": nvoc_core::vbios::tables_v3::rails(image, &ctx).ok().map(|t| json!(t.rows.iter().map(|r| json!({
            "name": r.name, "boot_voltage_uv": r.boot_voltage_uv,
            "selectors": r.selectors.iter().map(|(role, off, raw)| json!({
                "role": role.name(), "offset": off, "raw": raw, "absent": *raw == 0xFF,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>())),
        "vmin": nvoc_core::vbios::tables_v3::rail_vmin(image, &ctx).ok().map(|v| json!(v.iter().map(|r| json!({
            "rail": r.rail_name, "pinned": r.pinned,
            "value_mv": r.value_uv.map(|u| u as f64 / 1000.0),
            "diagnostic": r.diagnostic,
        })).collect::<Vec<_>>())),
        "clocks": nvoc_core::vbios::tables_v3::clock_ranges(image, &ctx).ok().map(|c| json!(c.iter().map(|r| json!({
            "domain": r.domain, "min_mhz": r.minimum_mhz, "max_mhz": r.maximum_mhz,
            "range_stored": r.range_stored,
            "minimum_offset": r.minimum_offset, "maximum_offset": r.maximum_offset,
        })).collect::<Vec<_>>())),
        "fans": match nvoc_core::vbios::tables_v3::fan_tables(image, &ctx) {
            Ok(None) => json!({"present": false}),
            Ok(Some(f)) => json!({
                "present": true,
                "channels": f.channels,
                "rows": f.rows.iter().map(|r| json!({
                    "index": r.index, "active": r.active,
                    "level_min": r.level_minimum, "level_max": r.level_maximum,
                    "rpm_min": r.rpm_minimum, "rpm_max": r.rpm_maximum,
                    "pwm_frequency_hz": r.pwm_frequency_hz,
                    "curve_levels": r.curve.levels,
                    "curve_points": r.curve.points.iter().map(|(t, rpm)| json!({
                        "temp_c": f64::from(*t) / 32.0, "rpm": rpm,
                    })).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
                // 活跃通道数之外的策略条目曲线（vix extra_curves；4090 的
                // "Extra fan curve 1/2" 为热保护曲线 98..108°C / 92..102°C）。
                "extra_curves": f.extra_curves.iter().map(|(off, c)| json!({
                    "policy_offset": off,
                    "levels": c.levels,
                    "points": c.points.iter().map(|(t, rpm)| json!({
                        "temp_c": f64::from(*t) / 32.0, "rpm": rpm,
                    })).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
                "warnings": f.warnings,
            }),
            Err(e) => json!({"present": "unknown", "reason": e.to_string()}),
        },
    });
    // vix tables.py 对照补差（3x surfaces）：独立赋值。
    match nvoc_core::vbios::tables_v3::voltage_walls(image, &ctx) {
        Ok(w) => {
            let items: Vec<Value> = w
                    .iter()
                    .map(|x| {
                        json!({
                            "rail": x.rail_name, "role": x.role_name,
                            "selector": format!("{:#06x}", x.selector_raw), "absent": x.absent,
                            "equation_offset": x.equation_offset, "kind": x.equation_kind_raw,
                            "clamp_mv": x.clamp_uv.map(|(a, b)| (a as f64 / 1000.0, b as f64 / 1000.0)),
                            "constant_mv": x.constant_uv.map(|v| v as f64 / 1000.0),
                            "tree_state": x.tree_state, "pinned_mv": x.pinned_uv.map(|v| v as f64 / 1000.0),
                            "min_offset": x.minimum_offset, "max_offset": x.maximum_offset,
                            "constant_offset": x.constant_offset, "editable_ceiling": x.editable_ceiling,
                        })
                    })
                    .collect();
            out["tables_v3"]["voltage_walls"] = Value::Array(items);
        }
        Err(e) => out["tables_v3"]["voltage_walls"] = json!({"error": e.to_string()}),
    }
    if let Ok(p) = nvoc_core::vbios::tables_v3::power_policy(image, &ctx) {
        let pick = |kind: u8| -> Vec<Value> {
            p.rows
                    .iter()
                    .filter(|r| r.kind == kind)
                    .map(|r| {
                        json!({
                            "row": r.row, "kind": r.kind,
                            "unit": if r.unit_ma { "mA" } else { "mW" }, "channel": r.channel_index,
                            "min_raw": r.minimum_raw, "default_raw": r.default_raw, "max_raw": r.maximum_raw,
                            "max_offset": r.maximum_offset,
                        })
                    })
                    .collect()
        };
        let ocp: Vec<Value> = pick(10);
        if !ocp.is_empty() {
            out["tables_v3"]["ocp_policies"] = Value::Array(ocp);
        }
        let ic: Vec<Value> = pick(11);
        if let Some(x) = ic.first() {
            out["tables_v3"]["input_current"] = x.clone();
        }
        let slot: Vec<Value> = pick(2);
        if let Some(x) = slot.first() {
            out["tables_v3"]["slot_power"] = x.clone();
        }
    }
    if let Ok(Some(e)) = nvoc_core::vbios::tables_v3::thermal_policies(image, &ctx) {
        let items: Vec<Value> = e
            .iter()
            .map(|x| {
                json!({
                    "index": x.index, "offset": x.offset, "policy_class": x.policy_class,
                    "byte1": x.byte1, "temperatures_raw_1_32c": x.temperatures_raw,
                })
            })
            .collect();
        out["tables_v3"]["thermal_policies"] = Value::Array(items);
    }
    if let Ok(Some((offsets, clocks))) = nvoc_core::vbios::tables_v3::factory_clocks(image, &ctx) {
        out["tables_v3"]["factory_clocks"] = json!({
            "offsets": offsets.iter().map(|x| json!({"index": x.index, "offset": x.offset, "flag": x.flag, "khz": x.khz})).collect::<Vec<_>>(),
            "clocks": clocks.iter().map(|x| json!({"index": x.index, "offset": x.offset, "flag": x.flag, "khz": x.khz})).collect::<Vec<_>>(),
        });
    }
    if let Ok(Some((controllers, policies))) = nvoc_core::vbios::tables_v3::perf_cf(image, &ctx) {
        out["tables_v3"]["perf_cf"] = json!({
            "controllers": controllers.iter().map(|c| json!({
                "index": c.index, "kind": c.kind, "target_raw": c.target_raw, "jump_raw": c.jump_raw,
                "domain": c.domain, "hysteresis_up": c.hysteresis_up, "hysteresis_down": c.hysteresis_down,
            })).collect::<Vec<_>>(),
            "policies": policies.iter().map(|p| json!({
                "index": p.index, "kind": p.kind, "active": p.active,
                "conflicts": p.conflicts, "controllers": p.controllers,
            })).collect::<Vec<_>>(),
        });
    }
    if let Ok(t) = nvoc_core::vbios::tables_v3::lpwr_tables(image, &ctx) {
        let items: Vec<Value> = t
            .iter()
            .map(|x| {
                json!({
                    "name": x.name, "offset": x.offset, "entries": x.entries,
                })
            })
            .collect();
        out["tables_v3"]["lpwr"] = Value::Array(items);
    }
    if let Ok(p) = nvoc_core::vbios::tables_v3::dram_points(image, &ctx) {
        let items: Vec<Value> = p
            .iter()
            .map(|x| {
                json!({
                    "index": x.index, "offset": x.offset,
                    "flags": format!("{:#04x}", x.flags), "mhz": x.mhz,
                })
            })
            .collect();
        out["tables_v3"]["dram_points"] = Value::Array(items);
    }
    if let Ok(g) = nvoc_core::vbios::tables_v3::gpc_curve(image, &ctx) {
        out["tables_v3"]["gpc_curve"] = json!({
            "root": g.root, "root_offset": g.root_offset,
            "slot": g.slot, "slot_offset": g.slot_offset, "current_offset_mhz": g.current_mhz,
        });
    }
    if let Ok(Some((off, row, state))) =
        nvoc_core::vbios::tables_v3::runtime_limit_slot(image, &ctx)
    {
        out["tables_v3"]["runtime_limit_slot"] = json!({"offset": off, "row": row, "state": state});
    }
    if let Ok(profiles) = nvoc_core::vbios::tables_v3::power_profiles(image, &ctx)
        && !profiles.is_empty()
    {
        let items: Vec<Value> = profiles
            .iter()
            .enumerate()
            .map(|(idx, entries)| {
                json!({
                    "index": idx,
                    "entries": entries.iter().map(|x| json!({
                        "policy": x.policy, "field": x.field,
                        "value_raw": x.value_raw, "value_offset": x.value_offset,
                    })).collect::<Vec<_>>(),
                })
            })
            .collect();
        out["tables_v3"]["power_profiles"] = Value::Array(items);
    }
    out
}

/// VP bank 可比摘要：points 频率序列 + profiles (id, limit1/3) + footers
/// (id, DDR MHz) + mem clock。双 bank 对照的单位（Value 相等即一致）。
fn vp_bank_summary(t: &nvoc_core::vbios::legacy::VpTable) -> Value {
    json!({
        "points": t.entries.iter().map(|e| json!({
            "freq_mhz": e.freq_mhz(),
        })).collect::<Vec<_>>(),
        "profiles": t.profiles.iter().filter(|p| !p.is_empty()).map(|p| json!({
            "id": format!("{:#04x}", p.id),
            "limits": p.limit_mhz(),
        })).collect::<Vec<_>>(),
        "footers": t.footers.iter().filter(|f| !f.is_empty()).map(|f| json!({
            "id": format!("{:#04x}", f.id),
            "mem_clock_ddr_mhz": f.mem_clock_ddr_mhz(),
        })).collect::<Vec<_>>(),
        "mem_clock_mhz": t.mem_clock_mhz(),
    })
}

/// 双 bank 对照：逐字段找差异；一致时 `identical: true`，否则列出每个
/// 不同字段的两边值（对照模式——一致不展开，不一致才展开）。
fn dual_bank_report(tables: &[nvoc_core::vbios::legacy::VpTable]) -> Option<Value> {
    if tables.len() < 2 {
        return None;
    }
    let a = vp_bank_summary(&tables[0]);
    let b = vp_bank_summary(&tables[1]);
    if a == b {
        return Some(json!({
            "banks": tables.len(),
            "identical": true,
        }));
    }
    let mut differences = Vec::new();
    for key in ["points", "profiles", "footers", "mem_clock_mhz"] {
        if a.get(key) != b.get(key) {
            differences.push(json!({
                "field": key,
                "bank0": a.get(key),
                "bank1": b.get(key),
            }));
        }
    }
    Some(json!({
        "banks": tables.len(),
        "identical": false,
        "differences": differences,
    }))
}

fn decode_vbios_detail(image: &[u8]) -> CliResult<Value> {
    if nvoc_core::vbios::legacy::is_blackwell_container(image) {
        return decode_blackwell_detail(image);
    }
    let ladder = boost_ladder_json(image)?;
    let tables = nvoc_core::vbios::legacy::find_vp_tables(image);
    if tables.is_empty() && ladder.is_none() {
        return Err(CliError::new(
            "no VP table (pattern '20 XX 01' with a 0x0F denominator and a \
             sane first clock; Pascal..Ada) and no boost-ladder table (BIT \
             'P'+0x34 v0x10; Maxwell/Kepler) found in this VBIOS image",
        ));
    }
    // VP-dependent builders (points/profiles/footers). On pre-Pascal images
    // there is no VP table: the builders stay empty and the Boost 2.0 ladder
    // is promoted to the top-level points source instead (final assembly).
    let vp = tables.first();
    let points: Vec<Value> = vp
        .map(|t| {
            t.entries
                .iter()
                .enumerate()
                .map(|(i, e)| {
                    json!({
                        "index": i,
                        "frequency_khz": (e.freq_mhz() * 1000.0).round() as u32,
                        "frequency_mhz": e.freq_mhz(),
                        "raw": format!("{:#010x}", e.raw),
                        "offset": e.offset,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let profiles: Vec<Value> = vp
        .map(|t| {
            t.profiles
                .iter()
                .filter(|p| !p.is_empty())
                .map(|p| {
                    let limits: Vec<f64> = p.limit_mhz().to_vec();
                    json!({
                        "id": format!("{:#04x}", p.id),
                        "pstate": nvoc_core::vbios::legacy::pstate_display_name(p.id),
                        "limit1_mhz": limits[0],
                        "limit2_mhz": limits[1],
                        "limit3_mhz": limits[2],
                        "mem_clock_mhz": p.mem_clock_mhz(),
                        "mem_clock_ddr_mhz": p.mem_clock_ddr_mhz(),
                        "mem_long_raw": format!("{:#06x}", p.mem_long_raw),
                        "offset": p.offset,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let footers: Vec<Value> = vp
        .map(|t| {
            t.footers
                .iter()
                .filter(|f| !f.is_empty())
                .map(|f| {
                    json!({
                        "id": format!("{:#04x}", f.id),
                        "pstate": nvoc_core::vbios::legacy::pstate_display_name(f.id),
                        "mem_clock_mhz": f.mem_clock_mhz(),
                        "mem_clock_ddr_mhz": f.mem_clock_ddr_mhz(),
                        "mem_x2_raw": format!("{:#06x}", f.mem_x2_raw),
                        "offset": f.offset,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let footer_slots = vp.map(|t| t.footers.len()).unwrap_or(0);
    let mut power: Vec<Value> = nvoc_core::vbios::legacy::find_power_tables(image)
        .iter()
        .map(|p| {
            let lo = p
                .min_mw
                .map(|m| (m as f64 - p.target_mw as f64) / p.target_mw as f64 * 100.0);
            let hi = Some((p.limit_mw as f64 - p.target_mw as f64) / p.target_mw as f64 * 100.0);
            json!({
                "platform": p.platform.name(),
                "min_watt": p.min_mw.map(|m| m as f64 / 1000.0),
                "target_watt": p.target_mw as f64 / 1000.0,
                "limit_watt": p.limit_mw as f64 / 1000.0,
                "target_mw": p.target_mw,
                "limit_mw": p.limit_mw,
                "adjustment_percent": match (lo, hi) {
                    (Some(lo), Some(hi)) => Some(format!("{lo:.0}% to +{hi:.0}%")),
                    _ => None,
                },
                "anchor_offset": p.anchor_offset,
                "slider": p.sliders.first().map(|s| json!({
                    "enabled": s.enabled,
                    "offset": s.offset,
                })),
            })
        })
        .collect();
    // Maxwell/Pascal 前缀三元组补充扫描（GM204/TITAN X 无 CPR 锚；与锚点
    // 扫描按 (target, limit) 去重）。
    for t in nvoc_core::vbios::legacy::find_power_triples(image) {
        let dup = power.iter().any(|p| {
            p.get("target_mw").and_then(Value::as_u64) == Some(u64::from(t.target_mw))
                && p.get("limit_mw").and_then(Value::as_u64) == Some(u64::from(t.limit_mw))
        });
        if dup {
            continue;
        }
        let lo = (t.min_mw as f64 - t.target_mw as f64) / t.target_mw as f64 * 100.0;
        let hi = (t.limit_mw as f64 - t.target_mw as f64) / t.target_mw as f64 * 100.0;
        power.push(json!({
            "platform": "prefix-triple",
            "min_watt": t.min_mw as f64 / 1000.0,
            "target_watt": t.target_mw as f64 / 1000.0,
            "limit_watt": t.limit_mw as f64 / 1000.0,
            "target_mw": t.target_mw,
            "limit_mw": t.limit_mw,
            "adjustment_percent": format!("{lo:.0}% to +{hi:.0}%"),
            "anchor_offset": t.offset,
            "prefix": format!("{:02x} {:02x}", t.prefix[0], t.prefix[1]),
            "slider": Value::Null,
        }));
    }
    let thermal = match nvoc_core::vbios::legacy::find_thermal(image) {
        Ok(Some(th)) => {
            fn pack(t: Option<nvoc_core::vbios::legacy::TempThreshold>) -> serde_json::Value {
                match t {
                    Some(x) => json!({"temp_c": x.temp_c, "hysteresis": x.hysteresis}),
                    None => serde_json::Value::Null,
                }
            }
            let thresholds = json!({
                "critical": pack(th.thresholds.critical),
                "down_clock": pack(th.thresholds.down_clock),
                "fan_boost": pack(th.thresholds.fan_boost),
                "shutdown": pack(th.thresholds.shutdown),
            });
            let sensor = json!({
                "offset_constant": th.sensor.offset_constant,
                "offset_num": th.sensor.offset_num,
                "offset_den": th.sensor.offset_den,
                "slope_mult": th.sensor.slope_mult,
                "slope_div": th.sensor.slope_div,
            });
            json!({
                "present": true,
                "table_offset": th.table_offset,
                "table_version": format!("{:#04x}", th.ver),
                "fan_mode": th.fan_mode.map(|m| m.name()),
                "min_duty_percent": th.min_duty,
                "max_duty_percent": th.max_duty,
                "pwm_freq": th.pwm_freq,
                "linear_min_temp_c": th.linear_min_temp,
                "linear_max_temp_c": th.linear_max_temp,
                "trips": th.trips.iter().map(|t| json!({
                    "temp_c": t.temp_c,
                    "hysteresis": t.hysteresis,
                    "duty_percent": t.duty_percent,
                })).collect::<Vec<_>>(),
                "thresholds": thresholds,
                "sensor": sensor,
                "unknown_tags": th.unknown_entries.iter().map(|u| format!("{:#04x}", u.tag)).collect::<Vec<_>>(),
            })
        }
        Ok(None) => json!({
            "present": false,
            "note": "nouveau-style BIT 'P'+0x10 thermal pointer is zero; modern
                     PERF_PTRS slots (ThermalPolicy +0x50, FanCooler +0x58,
                     FanPolicy +0x5C, FanTest +0x64) do carry plaintext tables
                     after EFI-gap rebase — see perf_pointers; field layouts
                     not yet decoded",
        }),
        Err(e) => json!({"present": false, "note": format!("thermal table lookup failed: {e}")}),
    };
    let dcb = nvoc_core::vbios::dcb::DcbBlock::primary(image).map(|block| {
        let map = block.display_map();
        let pads: Vec<Value> = map
            .iter()
            .filter(|p| !p.roles.is_empty())
            .map(|p| {
                json!({
                    "pad": p.name,
                    "roles": p.roles,
                    "connectors": p.connectors.iter().map(|c| json!({
                        "raw": format!("{:02x} {:02x} {:02x} {:02x}", c.raw[0], c.raw[1], c.raw[2], c.raw[3]),
                        "type": c.connector_type.short_role(),
                        "index": c.index,
                    })).collect::<Vec<_>>(),
                    "internal_panel": p.is_internal_panel,
                })
            })
            .collect();
        json!({
            "offset": block.offset,
            "version": format!("{:#04x}", block.version),
            "connector_offset": block.connector_offset,
            "internal_panel": map.iter().any(|p| p.is_internal_panel),
            "pads": pads,
        })
    });
    // DCB v3/v4 头指针子表族（envytools nvbios 移植）：I2C 端口（4.1+
    // PMGR 语义）、GPIO 线（tag 全名表）、EXTDEV 外设（INA3221 等功率计
    // ——get-i2c 扫描的 VBIOS 侧对照面）、CONN、MUX。
    let dcb_ext = nvoc_core::vbios::dcb_ext::parse_all(image)
        .map(|ext| {
            json!({
                "dcb_offset": ext.dcb_offset,
                "header_ptrs": {
                    "i2c": ext.header_ptrs.i2c,
                    "gpio": ext.header_ptrs.gpio,
                    "inputdev": ext.header_ptrs.inputdev,
                    "cinema": ext.header_ptrs.cinema,
                    "spreadspectrum": ext.header_ptrs.spreadspectrum,
                    "extdev": ext.header_ptrs.extdev,
                    "conn": ext.header_ptrs.conn,
                    "hdtvtt": ext.header_ptrs.hdtvtt,
                    "mux": ext.header_ptrs.mux,
                },
                "i2c": ext.i2c.map(|t| json!({
                    "offset": t.offset,
                    "version": format!("{:#04x}", t.version),
                    "default_ports": t.default_ports,
                    "ports": t.ports.iter().map(|p| json!({
                        "index": p.index,
                        "kind": p.kind.name(),
                        "drive": match p.kind { nvoc_core::vbios::dcb_ext::I2cPortKind::Pmgr { drive, .. } => drive, _ => None },
                        "auxch": match p.kind { nvoc_core::vbios::dcb_ext::I2cPortKind::Pmgr { auxch, .. } => auxch, _ => None },
                        "write_index": p.write_index,
                        "read_index": p.read_index,
                        "loc": p.loc,
                        "address": p.address,
                        "shared": p.shared,
                        "shared_id": p.shared_id,
                    })).collect::<Vec<_>>(),
                })),
                "gpio": ext.gpio.map(|t| json!({
                    "offset": t.offset,
                    "version": format!("{:#04x}", t.version),
                    "lines": t.entries.iter().map(|l| json!({
                        "index": l.index,
                        "line": l.line,
                        "tag": format!("{:#04x}", l.tag),
                        "name": l.tag_name,
                        "log": l.log,
                        "param": l.param,
                        "default": l.default_val,
                        "spec_out": l.spec_out,
                        "spec_in": l.spec_in,
                        "lockpin": l.lockpin,
                    })).collect::<Vec<_>>(),
                    "xpio_tables": t.xpio_tables.iter().map(|x| json!({
                        "offset": x.offset,
                        "version": format!("{:#04x}", x.version),
                        "extender_type": format!("{:#04x}", x.extender_type),
                        "address": x.address,
                        "bus": x.bus,
                        "entries": x.entries,
                    })).collect::<Vec<_>>(),
                })),
                "extdev": ext.extdev.map(|t| json!({
                    "offset": t.offset,
                    "version": format!("{:#04x}", t.version),
                    "devices": t.entries.iter().filter(|e| e.type_code != 0xFF).map(|e| json!({
                        "index": e.index,
                        "type": format!("{:#04x}", e.type_code),
                        "name": e.type_name,
                        "address": format!("{:#04x}", e.address),
                        "bus": e.bus,
                    })).collect::<Vec<_>>(),
                    "unused_entries": t.entries.iter().filter(|e| e.type_code == 0xFF).count(),
                })),
                "conn": ext.conn.map(|t| json!({
                    "offset": t.offset,
                    "version": format!("{:#04x}", t.version),
                    "entries": t.entries.iter().filter(|e| e.type_code != 0xFF).map(|e| json!({
                        "index": e.index,
                        "type": e.type_name,
                        "tag": e.tag,
                        "hpd": e.hpd,
                        "dp_ext": e.dp_ext,
                    })).collect::<Vec<_>>(),
                })),
                "mux": ext.mux.map(|t| json!({
                    "offset": t.offset,
                    "version": format!("{:#04x}", t.version),
                    "entries": t.entries.iter().map(|e| json!({
                        "index": e.index,
                        "dcb_index": e.dcb_index,
                        "lanes": e.lanes.iter().map(|(loc, line, val)| json!({
                            "loc": loc, "line": line, "val": val,
                        })).collect::<Vec<_>>(),
                    })).collect::<Vec<_>>(),
                })),
            })
        })
        .unwrap_or(Value::Null);
    // BIT 'P' v2 功率子表（envytools power.c 移植）：PowerBudget 的
    // cap_entry 条目即 nvidia-smi 功率墙三元组（TU106 实测 105/175/219
    // W）、PowerSense 功率计配置、PowerBaseClock per-Pstate 基准。
    let power_v2 = {
        let budget = nvoc_core::vbios::power_p2::find_power_budget(image)
            .ok()
            .flatten();
        let sense = nvoc_core::vbios::power_p2::find_power_sense(image)
            .ok()
            .flatten();
        let base_clock = nvoc_core::vbios::power_p2::find_power_base_clock(image)
            .ok()
            .flatten();
        let voltage = nvoc_core::vbios::power_p2::find_voltage(image)
            .ok()
            .flatten();
        let volt_map = nvoc_core::vbios::power_p2::find_volt_map(image)
            .ok()
            .flatten();
        let therm_devices = nvoc_core::vbios::power_p2::find_thermal_devices(image)
            .ok()
            .flatten();
        let therm_coolers = nvoc_core::vbios::power_p2::find_thermal_coolers(image)
            .ok()
            .flatten();
        json!({
            "budget": budget.map(|b| json!({
                "offset": b.offset,
                "version": format!("{:#04x}", b.version),
                "cap_entry": b.cap_entry,
                "cap_entry_power": b.cap_entry.and_then(|i| b.entries.get(usize::from(i))).map(|e| json!({
                    "min_mw": e.min_mw,
                    "avg_mw": e.avg_mw,
                    "peak_mw": e.peak_mw,
                })),
                "entries": b.entries.iter().filter(|e| e.avg_mw.unwrap_or(0) > 0 || e.min_mw.unwrap_or(0) > 0).map(|e| json!({
                    "index": e.index,
                    "tag": format!("{:#04x}", e.tag),
                    "min_mw": e.min_mw,
                    "avg_mw": e.avg_mw,
                    "peak_mw": e.peak_mw,
                })).collect::<Vec<_>>(),
            })),
            "sense": sense.map(|s| json!({
                "offset": s.offset,
                "version": format!("{:#04x}", s.version),
                "entries": s.entries.iter().map(|e| json!({
                    "index": e.index,
                    "mode": e.mode,
                    "extdev_id": e.extdev_id,
                    "raw_hex": e.raw_hex,
                })).collect::<Vec<_>>(),
            })),
            "base_clock": base_clock.map(|b| json!({
                "offset": b.offset,
                "version": format!("{:#04x}", b.version),
                "secount": b.secount,
                "selen": b.selen,
                "roles": {
                    "boost": b.roles.boost,
                    "turbo_boost": b.roles.turbo_boost,
                    "rated_tdp": b.roles.rated_tdp,
                    "vrhot": b.roles.vrhot,
                    "max_batt": b.roles.max_batt,
                },
                "entries": b.entries.iter().map(|e| json!({
                    "pstate": nvoc_core::vbios::legacy::pstate_display_name(e.pstate_code),
                    "pstate_code": format!("{:#04x}", e.pstate_code),
                    "req_power_mw": e.req_power_mw,
                    "req_slowdown_power_mw": e.req_slowdown_power_mw,
                    "subentries_hex": e.subentries_hex,
                })).collect::<Vec<_>>(),
            })),
            "voltage": voltage.map(|v| json!({
                "offset": v.offset,
                "version": format!("{:#04x}", v.version),
                "gpio_mask": v.gpio_mask,
                "volt_uv": v.volt_uv,
                "step_uv": v.step_uv,
                "max_uv_used": v.max_uv_used,
                "flags": v.flags,
                "entry_count": v.entry_count,
            })),
            "volt_map": volt_map.map(|v| json!({
                "offset": v.offset,
                "version": format!("{:#04x}", v.version),
                "entries": v.entries.iter().map(|e| json!({
                    "index": e.index,
                    "mode": e.mode,
                    "min_uv": e.min_uv,
                    "max_uv": e.max_uv,
                })).collect::<Vec<_>>(),
            })),
            "thermal_devices": therm_devices.map(|t| json!({
                "offset": t.offset,
                "version": format!("{:#04x}", t.version),
                "entries": t.entries.iter().map(|e| json!({
                    "class_id": e.class_id,
                    "i2c_device": e.i2c_device,
                    "flags": e.flags,
                })).collect::<Vec<_>>(),
            })),
            "thermal_coolers": therm_coolers.map(|t| json!({
                "offset": t.offset,
                "version": format!("{:#04x}", t.version),
                "entries": t.entries.iter().map(|e| json!({
                    "enable": e.enable,
                    "mode_high": e.mode_high,
                    "mode_low": e.mode_low,
                    "pwm_freq": e.pwm_freq,
                    "duty_max": e.duty_max,
                    "duty_offset": e.duty_offset,
                })).collect::<Vec<_>>(),
            })),
        })
    };
    // BIT token 级子表（目录 + 'M'/'I'/'C'/'d'/'2' + 无布局 token 的 u16 槽）。
    let bit_tokens = {
        let dir = nvoc_core::vbios::bitsubs::directory(image)
            .ok()
            .unwrap_or_default();
        let mem = nvoc_core::vbios::bitsubs::find_mem_table(image)
            .ok()
            .flatten();
        let nvinit = nvoc_core::vbios::bitsubs::find_nvinit(image).ok().flatten();
        let pll = nvoc_core::vbios::bitsubs::find_pll_limits(image)
            .ok()
            .flatten();
        let dp = nvoc_core::vbios::bitsubs::find_dp_info(image)
            .ok()
            .flatten();
        let i2c_script = nvoc_core::vbios::bitsubs::find_i2c_script(image)
            .ok()
            .flatten();
        json!({
            "directory": dir.iter().map(|t| json!({
                "id": t.id_char.map(|c| c.to_string()).unwrap_or_else(|| format!("{:#04x}", t.id)),
                "ver": t.ver,
                "len": t.len,
                "offset": t.offset,
            })).collect::<Vec<_>>(),
            "mem": mem.map(|m| json!({
                "offset": m.offset,
                "version": m.version,
                "group_count": m.group_count,
                "ptrs": {
                    "restrict": m.ptrs.restrict,
                    "ram_type": m.ptrs.ram_type,
                    "train": m.ptrs.train,
                    "train_pattern": m.ptrs.train_pattern,
                    "unk0d": m.ptrs.unk0d,
                },
                "type_table": m.type_table.map(|tt| json!({
                    "offset": tt.offset,
                    "entries": tt.entries.iter().map(|e| json!({
                        "strap": e.index,
                        "ram_type": e.ram_type,
                        "name": e.ram_type_name,
                    })).collect::<Vec<_>>(),
                })),
                "train_header": m.train_header,
            })),
            "nvinit": nvinit.map(|n| json!({
                "offset": n.offset,
                "slots": n.slots.iter().zip(n.slots_abs.iter()).enumerate().map(|(i, ((_, v), abs))| json!({
                    "slot": nvoc_core::vbios::bitsubs::NVINIT_SLOT_NAMES.get(i).copied().unwrap_or("unnamed"),
                    "ptr": v,
                    "abs": abs,
                })).collect::<Vec<_>>(),
            })),
            "pll_limits": pll.map(|c| json!({
                "target": c.target,
                "abs": c.target_abs,
                "version": c.version,
                "header": c.header,
            })),
            "dp_info": dp.map(|d| json!({
                "offset": d.offset,
                "version": format!("{:#04x}", d.version),
                "target_size": d.target_size,
                "level_entry_tables": d.level_entry_tables,
                "level_entry_size": d.level_entry_size,
                "level_entry_count": d.level_entry_count,
                "flags": d.flags,
                "regular_vswing": d.regular_vswing,
                "low_vswing": d.low_vswing,
            })),
            "i2c_script": i2c_script,
            // envytools 无布局细节的 token：u16 槽如实携带。
            "tmds": nvoc_core::vbios::bitsubs::find_token_words(image, b'T').ok().flatten(),
            "display_script": nvoc_core::vbios::bitsubs::find_token_words(image, b'U').ok().flatten(),
            "virtual_strap": nvoc_core::vbios::bitsubs::find_token_words(image, b'V').ok().flatten(),
        })
    };
    let identity = match nvoc_core::vbios::legacy::find_bios_identity(image) {
        Ok(id) => json!({
            "version": id.version,
            "oem_version": id.oem_version,
            "build_date": id.build_date,
            "internal_build_date": id.internal_build_date,
            "message": id.message,
            "board_id": id.board_id,
            "cert_flag": id.cert_flag,
            "h264_hevc_caps": id.h264_hevc_caps,
            "max_heads": id.max_heads,
        }),
        Err(e) => json!({"error": format!("{e}")}),
    };
    // BIT 'i' InternalUse 全解（board id/编译日期/SKU/Project/P4/GUID）。
    let internal_use = match nvoc_core::vbios::legacy::find_internal_use(image) {
        Ok(Some(iu)) => json!({
            "present": true,
            "offset": iu.table_offset,
            "token_len": iu.token_len,
            "version": iu.version,
            "oem_version": iu.oem_version,
            "features": iu.features,
            "p4_magic": iu.p4_magic,
            "board_id": iu.board_id,
            "build_date": iu.build_date,
            "chip_sku": iu.chip_sku,
            "project": iu.project,
            "project_sku": iu.project_sku,
            "business_cycle": iu.business_cycle,
            "cert_flag": iu.cert_flag,
            "alternate_board_id": iu.alternate_board_id,
            "build_guid": iu.build_guid
                .map(|g| g.iter().map(|b| format!("{b:02x}")).collect::<String>()),
            "min_netlist_rev": iu.min_netlist_rev,
            "revlock": iu.revlock.map(|r| format!("{:02x} {:02x}", r[0], r[1])),
            "tail_len": iu.tail_raw.len(),
        }),
        Ok(None) => json!({"present": false}),
        Err(e) => json!({"present": false, "note": format!("{e}")}),
    };
    // RFFS/RFRD flash 目录（NVGI full dump 专有；Turing+ 实测定案布局）。
    let flash_directory = match nvoc_core::vbios::legacy::find_flash_directory(image) {
        Some(fd) => json!({
            "present": true,
            "rffs_version": fd.rffs.version,
            "ledger_entry_size": fd.rffs.entry_size,
            "ledger_size": fd.rffs.ledger_size,
            "rom_dir_version": fd.rom_dir.version,
            "rom_dir_struct_size": fd.rom_dir.struct_size,
            "pci_option_rom_offset": fd.rom_dir.pci_option_rom_offset,
            "pci_option_rom_size": fd.rom_dir.pci_option_rom_size,
            "pci_rom_magic_ok": fd.pci_rom_magic_ok,
            "inforom_offset": fd.rom_dir.inforom_offset,
            "inforom_size": fd.rom_dir.inforom_size,
            "bootloader_ucode_offset": fd.rom_dir.bootloader_ucode_offset,
            "secondary_base": fd.rom_dir.secondary_base,
        }),
        None => json!({"present": false}),
    };
    // Clock States（perf 表 v0x40 per-Pstate 时钟域；Kepler/Maxwell）。
    let clock_states = match nvoc_core::vbios::legacy::find_perf_states(image) {
        Ok(Some(states)) => json!({
            "present": true,
            "domain_names": nvoc_core::vbios::legacy::PERF_DOMAIN_NAMES,
            "states": states.iter().map(|s| json!({
                "pstate": nvoc_core::vbios::legacy::pstate_display_name(s.pstate_code),
                "pstate_code": format!("{:#04x}", s.pstate_code),
                "vmap_index": s.vmap_index,
                "offset": s.offset,
                "domains_mhz": s.domains_mhz,
            })).collect::<Vec<_>>(),
        }),
        Ok(None) => json!({"present": false}),
        Err(e) => json!({"present": false, "note": format!("{e}")}),
    };
    // Boost States（P+0x30 表，per-Pstate 域 min/max）。
    let boost_states = match nvoc_core::vbios::legacy::find_boost_states(image) {
        Ok(Some(groups)) => json!({
            "present": true,
            "states": groups.iter().map(|g| json!({
                "pstate": nvoc_core::vbios::legacy::pstate_display_name(g.pstate_code),
                "pstate_code": format!("{:#04x}", g.pstate_code),
                "ranges": g.ranges.iter().map(|r| json!({
                    "domain": r.domain,
                    "min_mhz": f64::from(r.min_mhz_x2) / 2.0,
                    "max_mhz": f64::from(r.max_mhz_x2) / 2.0,
                })).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        }),
        Ok(None) => json!({"present": false}),
        Err(e) => json!({"present": false, "note": format!("{e}")}),
    };
    let thermal_policy = match nvoc_core::vbios::legacy::find_thermal_policy(image) {
        Ok(Some(tp)) => json!({
            "present": true,
            "entries": tp.entries.iter().map(|e| json!({
                "enabled": e.enabled,
                "temp_a_c": e.temp_a_c,
                "temp_b_c": e.temp_b_c,
                "temp_c_c": e.temp_c_c,
                "hysteresis_raw": e.hysteresis_raw,
            })).collect::<Vec<_>>(),
        }),
        Ok(None) => json!({"present": false}),
        Err(e) => json!({"present": false, "note": format!("{e}")}),
    };
    // FanCooler：签名定位跨代通用（含 min RPM 字段）；槽位路径兜底。
    let fan_cooler = {
        let sig = nvoc_core::vbios::legacy::find_fan_cooler_by_signature(image);
        let from_table = |fc: &nvoc_core::vbios::legacy::FanCoolerTable| {
            json!({
                "present": true,
                "offset": fc.table_offset,
                // 条目数 = fan cooler 控制器数候选（NVAPI cooler Count 同语义）
                "cooler_count": fc.coolers.len(),
                "coolers": fc.coolers.iter().map(|c| json!({
                    "max_duty_percent": c.max_duty_percent,
                    "min_rpm": c.min_rpm,
                    "max_rpm": c.max_rpm,
                })).collect::<Vec<_>>(),
            })
        };
        if sig.coolers.is_empty() {
            match nvoc_core::vbios::legacy::find_fan_cooler(image) {
                Ok(Some(fc)) => from_table(&fc),
                Ok(None) => json!({"present": false}),
                Err(e) => json!({"present": false, "note": format!("{e}")}),
            }
        } else {
            from_table(&sig)
        }
    };
    // FanPolicy：签名定位优先（Maxwell PERF+0x5C 槽位在 Pascal 上是压缩
    // 数据）；槽位路径兜底。
    let fan_policy = {
        let sig = nvoc_core::vbios::legacy::find_fan_policy_by_signature(image);
        let has_curves = sig.curves.iter().any(|c| !c.is_empty());
        let from_table = |fp: &nvoc_core::vbios::legacy::FanPolicyTable| {
            json!({
                "present": true,
                "offset": fp.table_offset,
                "entry_len": fp.entry_len,
                "curves": fp.curves.iter().map(|curve| curve.iter().map(|p| json!({
                    "temp_c": p.temp_c,
                    "rpm": p.rpm,
                })).collect::<Vec<_>>()).collect::<Vec<_>>(),
                "raw": fp.raw_entries.iter().map(|e| e.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>(),
            })
        };
        if has_curves {
            from_table(&sig)
        } else {
            match nvoc_core::vbios::legacy::find_fan_policy(image) {
                Ok(Some(fp)) => from_table(&fp),
                Ok(None) => json!({"present": false}),
                Err(e) => json!({"present": false, "note": format!("{e}")}),
            }
        }
    };
    let fan_test = match nvoc_core::vbios::legacy::find_fan_test(image) {
        Ok(Some(ft)) => json!({
            "present": true,
            "offset": ft.table_offset,
            "raw": ft.entries.iter().map(|e| e.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>(),
        }),
        Ok(None) => json!({"present": false}),
        Err(e) => json!({"present": false, "note": format!("{e}")}),
    };
    let memory = {
        let clock = nvoc_core::vbios::legacy::find_memory_clock_table(image)
            .ok()
            .flatten();
        let tweak = nvoc_core::vbios::legacy::find_memory_tweak_table(image)
            .ok()
            .flatten();
        let info = nvoc_core::vbios::legacy::find_memory_info(image)
            .ok()
            .flatten();
        json!({
            "clock_table": clock.map(|c| json!({
                "offset": c.table_offset,
                "version": format!("{:#04x}", c.ver),
                "freq_ranges": c.entries.iter().map(|e| json!({
                    "freq_min_raw": e.freq_min_raw,
                    "freq_max_raw": e.freq_max_raw,
                    "strap_copies": e.straps.len(),
                    // 每 strap 的 MemTweak 条目号（0xFF = 无）——freq range
                    // ↔ timing set 的关联键（hexpat tweak_timings_index）。
                    "tweak_indices": e.straps.iter().map(|s| s.tweak_timings_index).collect::<Vec<_>>(),
                    "straps": e.straps.iter().map(|s| json!({
                        "tweak_timings_index": s.tweak_timings_index,
                        "cmos_clock_delay": s.cmos_clock_delay,
                        "write_barrel_shift": s.write_barrel_shift,
                        "vrefd_offsets": s.vrefd_offsets,
                        "quse_ddll": s.quse_ddll,
                        "flags": [s.flags0, s.flags1, s.flags2, s.flags3, s.flags4],
                        "flags5": s.flags5,
                        "mrs14_micron_offset": s.mrs14_micron_offset,
                        "raw_hex": s.raw.iter().map(|b| format!("{b:02x}")).collect::<String>(),
                    })).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            })),
            "tweak_table": tweak.map(|t| json!({
                "offset": t.table_offset,
                "version": format!("{:#04x}", t.ver),
                "base_entry_size": t.base_entry_size,
                "extended_entry_size": t.extended_entry_size,
                "extended_entry_count": t.extended_entry_count,
                "timing_sets": t.entries.len(),
                // 每组位段解码（v0x20；NVRM 内嵌 RM 读取路径逆向）。
                "decoded": t.decoded.iter().map(|d| json!({
                    "cl_ramtype2": d.cl_ramtype2,
                    "cl_otherram": d.cl_otherram,
                    "param35": d.param35, "param36": d.param36,
                    "param40": d.param40, "param41": d.param41,
                    "param44": d.param44, "param45": d.param45,
                    "param46": d.param46, "param47": d.param47,
                    "param48": d.param48, "param49": d.param49,
                    "param50": d.param50, "param51": d.param51,
                    "param52": d.param52, "param53": d.param53,
                    "param54": d.param54,
                    "param114": d.param114, "param115": d.param115,
                    "ccdl": d.ccdl, "ccds": d.ccds,
                    "configs": d.configs,
                    "reg_overrides": d.reg_overrides.iter().map(|(a, v)| json!({
                        "addr": format!("{:#x}", a), "value": format!("{:#x}", v),
                    })).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
                // 每组时序的完整字节（时序位段 hexpat 亦未命名，如实携带；
                // base 段 + 扩展寄存器段分开）。
                "entries_hex": t.entries.iter().map(|e| {
                    let base = usize::from(t.base_entry_size).min(e.len());
                    json!({
                        "base_hex": e[..base].iter().map(|b| format!("{b:02x}")).collect::<String>(),
                        "ext_hex": e[base..].iter().map(|b| format!("{b:02x}")).collect::<String>(),
                    })
                }).collect::<Vec<_>>(),
            })),
            "info": info.map(|i| json!({
                "offset": i.table_offset,
                "strap_count": i.strap_count,
                "variants": i.entries.iter().map(|e| {
                    let v = e.variant;
                    json!({
                        "type": nvoc_core::vbios::legacy::memory_type_name(v.mem_type),
                        "vendor": nvoc_core::vbios::legacy::memory_vendor_name(v.vendor_id),
                        "density": nvoc_core::vbios::legacy::memory_density_name(v.density),
                        "strap": v.strap,
                        "rev": v.rev_id,
                        "org": v.org,
                        "tj_max_fan_limit": e.tj_max_fan_limit,
                        "therm_policy": e.therm_policy,
                        "pwr_adjustment_slope": e.pwr_adjustment_slope,
                        "pwr_adjustment_intercept_mw": e.pwr_adjustment_intercept_mw,
                    })
                }).collect::<Vec<_>>(),
            })),
        })
    };
    let falcon = match nvoc_core::vbios::legacy::find_falcon_table(image) {
        Ok(Some(f)) => json!({
            "present": true,
            "table_offset": f.table_offset,
            "raw_ptr": format!("{:#010x}", f.raw_ptr),
            "entries": f.entries.iter().map(|e| json!({
                "application": e.application,
                "application_id": e.application_id,
                "target": e.target,
                "target_id": e.target_id,
                "desc_offset": e.desc_offset,
                "desc": e.desc.as_ref().map(|d| json!({
                    "has_version_crypt": d.has_version_crypt,
                    "version": d.version,
                    "desc_size": d.desc_size,
                    "encrypted": d.encrypted,
                    "stored_size": d.stored_size,
                    "uncompressed_size": d.uncompressed_size,
                    "virtual_entry": d.virtual_entry,
                    "interface_offset": d.interface_offset,
                    "imem_phys_base": d.imem_phys_base,
                    "imem_load_size": d.imem_load_size,
                    "imem_virt_base": d.imem_virt_base,
                    "imem_sec_base": d.imem_sec_base,
                    "imem_sec_size": d.imem_sec_size,
                    "dmem_phys_base": d.dmem_phys_base,
                    "dmem_load_size": d.dmem_load_size,
                    "signature_count": d.signature_count,
                    "signature_versions": d.signature_versions,
                })),
                // FWSEC DMEM 侧结构（gpu-unlock vbios_610.c 同源）：RM
                // interface 表 + type=4 的 FRTS mapper。命令块在 ROM 内通
                // 常全零——页号/页数由驱动运行时填充。
                "dmem": e.dmem.as_ref().map(|m| json!({
                    "interface_offset": m.interface_offset,
                    "interface_version": m.interface_version,
                    "entries": m.entries.iter().map(|(kind, dest)| json!({
                        "kind": kind, "dest": dest,
                    })).collect::<Vec<_>>(),
                    "mapper_offset": m.mapper_offset,
                    "mapper_magic": m.mapper_magic.map(|mg| String::from_utf8_lossy(&mg).to_string()),
                    "mapper_version": m.mapper_version,
                    "mapper_size": m.mapper_size,
                    "mapper_cmd_offset": m.mapper_cmd_offset,
                    "mapper_cmd_size": m.mapper_cmd_size,
                    "mapper_marker": m.mapper_marker,
                    "command_hex": m.command_hex,
                })),
            })).collect::<Vec<_>>(),
        }),
        Ok(None) => json!({"present": false}),
        Err(e) => json!({"present": false, "note": format!("{e}")}),
    };
    let nvgi = nvoc_core::vbios::legacy::parse_nvgi(image).map(|n| {
        json!({
            "version": n.version,
            "header_len": n.header_len,
            "fixed_byte": format!("{:#04x}", n.fixed_byte),
            "flags_hi": format!("{:#04x}", n.flags_hi),
            "total_data_size": n.total_data_size,
            "flags": format!("{:#04x}", n.flags),
            "xve_sub_vendor": format!("{:#06x}", n.xve_sub_vendor),
            "xve_subsystem_id": format!("{:#06x}", n.xve_subsystem_id),
        })
    });
    let perf_pointers = match nvoc_core::vbios::legacy::find_perf_ptr_map(image) {
        Ok(m) => json!({
            "ptab_offset": m.ptab_offset,
            "p_len": m.p_len,
            "slots": m.slots.iter().map(|s| json!({
                "slot_offset": s.slot_offset,
                "name": s.name,
                "target": format!("{:#010x}", s.target),
                "abs_offset": s.abs_offset,
                "header": s.header.map(|h| format!("{:02x} {:02x} {:02x} {:02x}", h[0], h[1], h[2], h[3])),
                "plausible": s.plausible,
            })).collect::<Vec<_>>(),
        }),
        Err(e) => json!({"error": format!("{e}")}),
    };
    match vp {
        Some(table) => Ok(json!({
            "domain": "graphics",
            "indexed": true,
            "source": "vbios-vp-ladder",
            "generation": table.generation.name(),
            "table_count": tables.len(),
            "header_offset": table.header_offset,
            "ladder_offset": table.ladder_offset,
            "mem_clock_ddr_mhz": table.mem_clock_mhz(),
            "mem_clock_raw": format!("{:#06x}", table.mem_clock_raw),
            "profiles": profiles,
            "footer_slots": footer_slots,
            "footers": footers,
            "power": power,
            "thermal_fan": thermal,
            "dcb": dcb,
            "dcb_ext": dcb_ext,
            "power_v2": power_v2,
            "bit_tokens": bit_tokens,
            "perf_pointers": perf_pointers,
            "memory": memory,
            "identity": identity,
            "thermal_policy": thermal_policy,
            "fan_cooler": fan_cooler,
            "fan_policy": fan_policy,
            "fan_test": fan_test,
            "falcon": falcon,
            "nvgi": nvgi,
            "internal_use": internal_use,
            "flash_directory": flash_directory,
            "clock_states": clock_states,
            "boost_states": boost_states,
            "voltage_freq_ladder": ladder,
            "points": points,
            "dual_bank": dual_bank_report(&tables),
            "structural": structural_sections_json(image),
            "warnings": match dual_bank_report(&tables) {
                Some(r) if r.get("identical").and_then(Value::as_bool) == Some(false) => {
                    vec![format!(
                        "dual VP banks differ: {} field(s) diverge (see dual_bank.differences; bank0 rendered)",
                        r.get("differences").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0)
                    )]
                }
                _ => vec![],
            },
        })),
        None => {
            // Pre-Pascal fallback (Maxwell/Kepler): promote the Boost 2.0
            // ladder to the top-level points so the human formatter renders
            // the Id/V/F table, and attach every shared detail section under
            // the same keys as the VP branch.
            let mut base = ladder.expect("checked above: ladder or VP table");
            base["generation"] = json!("pre-pascal");
            base["vp_table"] = json!(false);
            base["power"] = json!(power);
            base["thermal_fan"] = thermal;
            base["dcb"] = json!(dcb);
            base["dcb_ext"] = json!(dcb_ext);
            base["power_v2"] = json!(power_v2);
            base["bit_tokens"] = json!(bit_tokens);
            base["perf_pointers"] = perf_pointers;
            base["memory"] = memory;
            base["identity"] = identity;
            base["thermal_policy"] = thermal_policy;
            base["fan_cooler"] = fan_cooler;
            base["fan_policy"] = fan_policy;
            base["fan_test"] = fan_test;
            base["falcon"] = falcon;
            base["nvgi"] = json!(nvgi);
            base["internal_use"] = internal_use;
            base["flash_directory"] = flash_directory;
            base["clock_states"] = clock_states;
            base["boost_states"] = boost_states;
            base["structural"] = structural_sections_json(image);
            Ok(base)
        }
    }
}

fn get_clock_offset(
    target: &GpuTarget<'_>,
    adapter: BackendAdapter,
    invocation: &Invocation,
) -> CliResult<Value> {
    let domain = option_domain(invocation, ClockDomain::Graphics)?;
    match adapter {
        BackendAdapter::Nvapi => {
            let pstate = option_pstate_nvapi(invocation)?;
            let settings = run(target, QueryGpuSettings)?.output;
            let offset_khz = settings
                .pstate_deltas
                .get(&pstate)
                .and_then(|domains| domains.get(&domain))
                .map(|delta| delta.0)
                .unwrap_or(0);
            Ok(json!({
                "domain": domain_label(domain),
                "pstate": pstate_label(pstate),
                "offset_mhz": offset_khz as f64 / 1000.0,
                "offset_khz": offset_khz,
            }))
        }
        BackendAdapter::Nvml => {
            let pstate = option_pstate_nvml(invocation)?;
            let offset = run(target, QueryClockOffset { domain, pstate })?.output;
            Ok(json!({
                "domain": domain_label(domain),
                "pstate": nvml_pstate_to_str(pstate),
                "offset_mhz": offset.mhz,
            }))
        }
    }
}

fn set_clock_offset(
    target: &GpuTarget<'_>,
    adapter: BackendAdapter,
    invocation: &Invocation,
    domain: ClockDomain,
) -> CliResult<Value> {
    let mhz = parse_i32_unit(&invocation.positionals[0], "mhz", "mhz")?;
    match adapter {
        BackendAdapter::Nvapi => {
            let pstate = option_pstate_nvapi(invocation)?;
            run(
                target,
                SetPstateClockOffset {
                    pstate,
                    domain,
                    delta: KilohertzDelta(mhz_to_khz_i32(mhz)?),
                },
            )?;
            Ok(json!({
                "applied": true,
                "backend": adapter.label(),
                "domain": domain_label(domain),
                "pstate": pstate_label(pstate),
                "offset_mhz": mhz,
            }))
        }
        BackendAdapter::Nvml => {
            let pstate = option_pstate_nvml(invocation)?;
            run(
                target,
                SetClockOffset {
                    domain,
                    pstate,
                    mhz,
                },
            )?;
            Ok(json!({
                "applied": true,
                "backend": adapter.label(),
                "domain": domain_label(domain),
                "pstate": nvml_pstate_to_str(pstate),
                "offset_mhz": mhz,
            }))
        }
    }
}

fn set_fan_percent(
    target: &GpuTarget<'_>,
    adapter: BackendAdapter,
    invocation: &Invocation,
) -> CliResult<Value> {
    let level = parse_u32_unit(&invocation.positionals[0], "%", "percent")?;
    let fan = option_one(invocation, "fan").unwrap_or("all");
    let policy = option_one(invocation, "policy").unwrap_or("manual");

    match adapter {
        BackendAdapter::Nvapi => {
            let cooler_target = parse_cooler_target(fan)?;
            let policy = parse_nvapi_cooler_policy(policy)?;
            run(
                target,
                SetCoolerLevels {
                    policy,
                    level,
                    cooler_target,
                },
            )?;
            Ok(json!({
                "applied": true,
                "fan": fan,
                "policy": policy_label(policy),
                "level_percent": level,
            }))
        }
        BackendAdapter::Nvml => {
            let policy = parse_nvml_fan_control_policy(policy)?;
            let fan_indices = nvml_fan_indices(target, fan)?;
            if fan_indices.is_empty() {
                return Ok(json!({
                    "applied": false,
                    "supported": false,
                    "fan_indices": [],
                    "reason": "NVML reports no controllable fans on this GPU (fanless / integrated SoC or EC-managed mobile GPU)",
                }));
            }
            for fan_index in &fan_indices {
                run(
                    target,
                    SetFanSpeed {
                        fan_index: *fan_index,
                        policy,
                        level,
                    },
                )?;
            }
            Ok(json!({
                "applied": true,
                "fan_indices": fan_indices,
                "policy": format!("{policy:?}"),
                "level_percent": level,
            }))
        }
    }
}

fn set_locked_clocks(
    target: &GpuTarget<'_>,
    adapter: BackendAdapter,
    invocation: &Invocation,
) -> CliResult<Value> {
    let min_mhz = parse_u32_unit(&invocation.positionals[0], "mhz", "mhz")?;
    let max_mhz = parse_u32_unit(&invocation.positionals[1], "mhz", "mhz")?;
    if min_mhz > max_mhz {
        return Err(CliError::new("min MHz must be <= max MHz"));
    }
    let domain = option_domain(invocation, ClockDomain::Graphics)?;

    match adapter {
        BackendAdapter::Nvapi => {
            run(
                target,
                SetVfpFrequencyLock {
                    domain,
                    upper: Kilohertz(mhz_to_khz_u32(max_mhz)?),
                    lower: Some(Kilohertz(mhz_to_khz_u32(min_mhz)?)),
                },
            )?;
        }
        BackendAdapter::Nvml => {
            run(
                target,
                SetLockedClocks {
                    domain,
                    min_mhz,
                    max_mhz,
                },
            )?;
        }
    }

    Ok(json!({
        "applied": true,
        "domain": domain_label(domain),
        "min_mhz": min_mhz,
        "max_mhz": max_mhz,
    }))
}

fn reset_fan(
    target: &GpuTarget<'_>,
    adapter: BackendAdapter,
    invocation: &Invocation,
) -> CliResult<Value> {
    let fan = option_one(invocation, "fan").unwrap_or("all");
    match adapter {
        BackendAdapter::Nvapi => {
            if !fan.eq_ignore_ascii_case("all") {
                return Err(CliError::new(
                    "reset-fan-speed with a specific --fan requires --nvml; NVAPI resets all coolers",
                ));
            }
            // Restore-first: the public RestoreCoolerSettings is the
            // vendor-intended reset and never writes the control-block
            // policy byte. On GP104/582.66 the control-block write
            // (ResetNvapiFanControl) carries policy TemperatureContinuous,
            // which the driver honors — the fan switches to the SW
            // temperature-curve mode and its unpopulated ClientFanPolicies
            // table (0/2/6 RPM stall). Cards without the public surface
            // (1650S/A4000, NOT_SUPPORTED there; live A/B) fall through to
            // the control-block clear, the only unpin on those. Legacy
            // drivers (R391) reject the NDA family entirely (GT730 uses the
            // public path directly).
            if run(target, ResetCoolerLevels).is_ok() {
                return Ok(json!({"applied": true, "fan": fan}));
            }
            if let Err(modern_err) = run(target, ResetNvapiFanControl)
                && let Err(public_err) = run(target, ResetCoolerLevels)
            {
                return Err(CliError::new(format!(
                    "fan reset failed on both NVAPI paths: \
                     control-block override clear: {modern_err}; \
                     public RestoreCoolerSettings: {public_err}"
                )));
            }
            Ok(json!({"applied": true, "fan": fan}))
        }
        BackendAdapter::Nvml => {
            let fan_indices = nvml_fan_indices(target, fan)?;
            if fan_indices.is_empty() {
                return Ok(json!({
                    "applied": false,
                    "supported": false,
                    "fan_indices": [],
                    "reason": "NVML reports no controllable fans on this GPU (fanless / integrated SoC or EC-managed mobile GPU)",
                }));
            }
            for fan_index in &fan_indices {
                run(
                    target,
                    ResetFanSpeed {
                        fan_index: *fan_index,
                    },
                )?;
            }
            Ok(json!({"applied": true, "fan_indices": fan_indices}))
        }
    }
}

/// Resolve a `--fan` selector against the NVML-reported fan count. `all`
/// expands to every controllable fan (empty on fanless GPUs, which callers
/// surface as supported:false); an explicit N is range-checked instead of
/// blindly forwarded (G42/F83).
fn resolve_nvml_fan_indices(raw: &str, fan_count: u32) -> CliResult<Vec<u32>> {
    if raw.eq_ignore_ascii_case("all") {
        return Ok((0..fan_count).collect());
    }
    let index = parse_u32(raw, "fan")?;
    if index >= fan_count {
        let detail = if fan_count == 0 {
            "NVML reports no controllable fans on this GPU (fanless / integrated SoC or EC-managed mobile GPU)"
        } else {
            "valid fan indices start at 0"
        };
        return Err(CliError::new(format!(
            "fan index {index} out of range: NVML reports {fan_count} fan(s) on this GPU \
             ({detail})"
        )));
    }
    Ok(vec![index])
}

fn nvml_fan_indices(target: &GpuTarget<'_>, raw: &str) -> CliResult<Vec<u32>> {
    let fan_count = run(target, QueryFanInfo)?.output.count;
    resolve_nvml_fan_indices(raw, fan_count)
}

fn parse_api_restriction_api(raw: &str) -> CliResult<nvml_wrapper::enum_wrappers::device::Api> {
    use nvml_wrapper::enum_wrappers::device::Api;
    match raw.trim().to_ascii_lowercase().as_str() {
        "app-clocks" | "application-clocks" => Ok(Api::ApplicationClocks),
        "auto-boost" | "autoboost" => Ok(Api::AutoBoostedClocks),
        other => Err(CliError::new(format!(
            "invalid API {other:?}; expected app-clocks or auto-boost"
        ))),
    }
}

fn api_restriction_api_label(api_type: nvml_wrapper::enum_wrappers::device::Api) -> &'static str {
    use nvml_wrapper::enum_wrappers::device::Api;
    match api_type {
        Api::ApplicationClocks => "app-clocks",
        Api::AutoBoostedClocks => "auto-boost",
    }
}

fn voltage_domain_label(domain: nvoc_core::VoltageDomain) -> &'static str {
    match domain {
        nvoc_core::VoltageDomain::Core => "core",
        nvoc_core::VoltageDomain::Undefined => "undefined",
        _ => "unknown",
    }
}

fn bytes_to_upper_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0F) as usize] as char);
    }
    out
}

/// Interpret a raw EDID base block into a list of `(label, value)` pairs.
///
/// Ported from the recovered commit 4b31b1a (`auto-optimizer/src/human.rs::parse_edid`):
/// decodes the manufacturer PNP code, product code, manufacture date, screen size,
/// gamma, DPMS/color features, the native detailed timing, and the `0xFC`/`0xFF`/`0xFD`
/// descriptor tags (model name / serial number / range limits). Returns an empty vec
/// for anything that is not a valid 128-byte EDID base block.
fn parse_edid(edid: &[u8]) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    if edid.len() < 128 || &edid[0..8] != b"\x00\xFF\xFF\xFF\xFF\xFF\xFF\x00" {
        return out;
    }

    let mfg = u16::from_be_bytes([edid[8], edid[9]]);
    let mfg_id = format!(
        "{}{}{}",
        (((mfg >> 10) & 0x1F) as u8 + b'A' - 1) as char,
        (((mfg >> 5) & 0x1F) as u8 + b'A' - 1) as char,
        ((mfg & 0x1F) as u8 + b'A' - 1) as char,
    );
    out.push(("Manufacturer".into(), json!(mfg_id)));

    let product_code = u16::from_le_bytes([edid[10], edid[11]]);
    out.push((
        "Product Code".into(),
        json!(format!("0x{:04X}", product_code)),
    ));

    let s_no = u32::from_le_bytes([edid[12], edid[13], edid[14], edid[15]]);
    if s_no != 0 {
        out.push(("Serial Number".into(), json!(s_no)));
    }

    let week = edid[16];
    let year = edid[17] as u16 + 1990;
    out.push((
        "Manufactured".into(),
        if week > 0 && week <= 54 {
            json!(format!("Week {}, {}", week, year))
        } else {
            json!(year.to_string())
        },
    ));

    let digital = (edid[20] & 0x80) != 0;
    out.push((
        "Input Signal".into(),
        json!(if digital { "Digital" } else { "Analog" }),
    ));

    let width_cm = edid[21];
    let height_cm = edid[22];
    if width_cm > 0 && height_cm > 0 {
        out.push((
            "Screen Size".into(),
            json!(format!("{} cm x {} cm", width_cm, height_cm)),
        ));
    }

    let gamma = edid[23];
    if gamma > 0 && gamma != 0xFF {
        out.push((
            "Gamma".into(),
            json!(format!("{:.2}", (gamma as f32 + 100.0) / 100.0)),
        ));
    }

    let features = edid[24];
    let mut dpms = Vec::new();
    if features & 0x80 != 0 {
        dpms.push("Standby");
    }
    if features & 0x40 != 0 {
        dpms.push("Suspend");
    }
    if features & 0x20 != 0 {
        dpms.push("ActiveOff");
    }
    if !dpms.is_empty() {
        out.push(("DPMS Features".into(), json!(dpms.join(", "))));
    }

    let color_type = if digital {
        match (features >> 3) & 0x03 {
            0 => "RGB 4:4:4",
            1 => "RGB 4:4:4 & YCrCb 4:4:4",
            2 => "RGB 4:4:4 & YCrCb 4:2:2",
            _ => "RGB 4:4:4 & YCrCb 4:4:4 & 4:2:2",
        }
    } else {
        match (features >> 3) & 0x03 {
            0 => "Monochrome",
            1 => "RGB",
            2 => "Non-RGB",
            _ => "Undefined",
        }
    };
    out.push(("Color Format".into(), json!(color_type)));

    let mut name = String::new();
    let mut serial_str = String::new();
    let mut range_limits = String::new();

    for i in 0..4 {
        let offset = 54 + i * 18;
        if offset + 18 > edid.len() {
            continue;
        }
        let block = &edid[offset..offset + 18];
        if block[0] != 0 || block[1] != 0 || block[2] != 0 {
            if i == 0 {
                let pixel_clock = u16::from_le_bytes([block[0], block[1]]);
                if pixel_clock > 0 {
                    let hactive = block[2] as u16 | (((block[4] >> 4) as u16) << 8);
                    let vactive = block[5] as u16 | (((block[7] >> 4) as u16) << 8);
                    out.push((
                        "Native Res".into(),
                        json!(format!("{}x{}", hactive, vactive)),
                    ));
                }
            }
        } else {
            let tag = block[3];
            if tag == 0xFC || tag == 0xFF {
                let mut text = String::new();
                for &b in &block[5..18] {
                    if b == 0x0A {
                        break;
                    }
                    if b.is_ascii_graphic() || b == b' ' {
                        text.push(b as char);
                    }
                }
                let text = text.trim().to_string();
                if tag == 0xFC {
                    name = text;
                } else if tag == 0xFF {
                    serial_str = text;
                }
            } else if tag == 0xFD {
                let v_min = block[5];
                let v_max = block[6];
                let h_min = block[7];
                let h_max = block[8];
                let max_clock = (block[9] as u16) * 10;
                range_limits = format!(
                    "{}~{} Hz (V) | {}~{} kHz (H) | Max {} MHz",
                    v_min, v_max, h_min, h_max, max_clock
                );
            }
        }
    }

    if !name.is_empty() {
        out.push(("Model Name".into(), json!(name)));
    }
    if !serial_str.is_empty() {
        out.push(("Serial Number".into(), json!(serial_str)));
    }
    if !range_limits.is_empty() {
        out.push(("Range Limits".into(), json!(range_limits)));
    }

    out
}

fn parse_api_restriction_state(raw: &str) -> CliResult<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "restricted" => Ok(true),
        "open" => Ok(false),
        other => Err(CliError::new(format!(
            "invalid API restriction state {other:?}; expected open or restricted"
        ))),
    }
}

fn parse_display_id(raw: &str) -> CliResult<u32> {
    let trimmed = raw.trim();
    let digits = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    u32::from_str_radix(digits, 16)
        .map_err(|_| CliError::new(format!("invalid display ID {raw:?}; expected hex")))
}

fn parse_edid_hex(raw: &str) -> CliResult<Vec<u8>> {
    let hex = raw.trim();
    if !hex.len().is_multiple_of(2) {
        return Err(CliError::new(
            "EDID hex must contain an even number of digits",
        ));
    }
    (0..hex.len())
        .step_by(2)
        .map(|index| {
            u8::from_str_radix(&hex[index..index + 2], 16)
                .map_err(|_| CliError::new(format!("invalid EDID hex byte at offset {index}")))
        })
        .collect()
}

fn option_usize(invocation: &Invocation, name: &str) -> CliResult<Option<usize>> {
    match option_one(invocation, name) {
        Some(raw) => raw
            .parse::<usize>()
            .map(Some)
            .map_err(|e| CliError::new(format!("invalid --{name}: {e}"))),
        None => Ok(None),
    }
}

fn option_u32(invocation: &Invocation, name: &str) -> CliResult<Option<u32>> {
    match option_one(invocation, name) {
        Some(raw) => raw
            .parse::<u32>()
            .map(Some)
            .map_err(|e| CliError::new(format!("invalid --{name}: {e}"))),
        None => Ok(None),
    }
}

/// Append live-readout warnings to a decoded VBIOS value without dropping
/// warnings already emitted by the detail decoder (e.g. dual VP banks differ).
/// Existing entries are preserved and duplicates are skipped.
fn merge_vbios_readout_warnings(value: &mut Value, new_warnings: &[String]) {
    let Some(obj) = value.as_object_mut() else {
        return;
    };
    let mut merged: Vec<Value> = obj
        .get("warnings")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for warning in new_warnings {
        let item = json!(warning);
        if !merged.contains(&item) {
            merged.push(item);
        }
    }
    obj.insert("warnings".to_string(), Value::Array(merged));
}

fn option_one<'a>(invocation: &'a Invocation, name: &str) -> Option<&'a str> {
    invocation
        .options
        .get(name)
        .and_then(|values| values.last())
        .map(String::as_str)
}

/// Build one rail's P0 voltage-bounds JSON object (µV fields), matched by
/// `rail_bit` — the status entry type is a per-rail protocol tag (GB10 /
/// 50-series Xbar status = 3), not a layout marker. Returns `None` if the
/// rail has no status entry or it fails the p0_bounds plausibility check.
#[allow(non_snake_case)]
fn volt_rails_p0_json_for(rails: &nvoc_core::VoltRails, rail_bit: u32) -> Option<Value> {
    let b = rails.p0_bounds_for(rail_bit)?;
    // ceiling = min(vbios_wall, vrm_max_wall) − base wall; the µV still
    // available before the driver clamps the effective wall.
    let ceiling_uV = rails
        .offset_ceiling_uV(rail_bit)
        .or_else(|| {
            let mut c = b.vrm_max_wall_uV;
            if b.vbios_wall_uV > 0 && b.vbios_wall_uV < c {
                c = b.vbios_wall_uV;
            }
            Some((c - b.effective_wall_uV).max(0))
        })
        .unwrap_or(0);
    Some(json!({
        "current_uV": b.current_uV,
        "target_wall_uV": b.target_wall_uV,
        "effective_wall_uV": b.effective_wall_uV,
        "vbios_wall_uV": b.vbios_wall_uV,
        "vrm_max_wall_uV": b.vrm_max_wall_uV,
        "min_hold_uV": b.min_hold_uV,
        "offset_ceiling_uV": ceiling_uV,
    }))
}

/// Rail bits present in the volt-rails status list, ascending.
fn volt_rail_bits(rails: &nvoc_core::VoltRails) -> Vec<u32> {
    let mut bits: Vec<u32> = rails.status.iter().map(|e| e.rail_bit).collect();
    bits.sort_unstable();
    bits.dedup();
    bits
}

/// Build the core-rail P0 voltage-bounds JSON block shared by get-status and
/// get-volt-rails: the lowest rail_bit whose status entry parses (rail 0,
/// the core, on every observed platform). Returns `None` if no status entry
/// passes the p0_bounds() plausibility check.
fn volt_rails_p0_json(rails: &nvoc_core::VoltRails) -> Option<Value> {
    volt_rail_bits(rails)
        .into_iter()
        .find_map(|bit| volt_rails_p0_json_for(rails, bit))
}

/// Per-rail P0 voltage-bounds blocks for every rail in the mask whose status
/// entry parses — on multi-rail parts (GB10 / 50-series: core + Xbar) this
/// surfaces the same bounds for the Xbar rail that the core-rail `p0` block
/// shows, each tagged with its `rail_bit`.
fn volt_rails_p0_rails_json(rails: &nvoc_core::VoltRails) -> Value {
    Value::Array(
        volt_rail_bits(rails)
            .into_iter()
            .filter_map(|bit| {
                volt_rails_p0_json_for(rails, bit).map(|v| {
                    let mut obj = v.as_object().cloned().unwrap_or_default();
                    obj.insert("rail_bit".to_string(), json!(bit));
                    Value::Object(obj)
                })
            })
            .collect(),
    )
}

// ---------------------------------------------------------------------------
// Profile commands (profile-*) helpers
// ---------------------------------------------------------------------------

fn profile_now_utc() -> CliResult<String> {
    OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(|e| CliError::new(format!("timestamp format failed: {e}")))
}

fn profile_store(invocation: &Invocation) -> CliResult<ProfileStore> {
    match option_one(invocation, "profile-root") {
        Some(dir) => Ok(ProfileStore::new(dir)),
        None => ProfileStore::default_root()
            .map(ProfileStore::new)
            .map_err(|e| CliError::new(e.to_string())),
    }
}

fn profile_live_identity(
    target: &GpuTarget<'_>,
) -> CliResult<(nvoc_core::GpuInfo, nvoc_core::profile::GpuIdentity)> {
    nvoc_core::profile::live_identity(target).map_err(|e| CliError::new(e.to_string()))
}

fn profile_capture_context(
    target: &GpuTarget<'_>,
    identity: nvoc_core::profile::GpuIdentity,
) -> nvoc_core::profile::CaptureContext {
    nvoc_core::profile::capture_context(target, identity)
}

fn parse_domain_selection(invocation: &Invocation) -> CliResult<Vec<DomainKind>> {
    match option_one(invocation, "domains") {
        None => Ok(DomainKind::DEFAULT_CAPTURE.to_vec()),
        Some(raw) => raw
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| {
                DomainKind::parse(s).ok_or_else(|| {
                    CliError::new(format!(
                        "unknown profile domain {s:?} (expected one of: {})",
                        DomainKind::ALL
                            .iter()
                            .map(|d| d.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ))
                })
            })
            .collect(),
    }
}

fn plan_json(plan: &ApplyPlan) -> Value {
    json!({
        "identity": plan.identity.to_string(),
        "steps": plan.steps.iter().map(|d| d.as_str()).collect::<Vec<_>>(),
        "not_applicable": plan.not_applicable.iter()
            .map(|(d, r)| json!({"domain": d.as_str(), "reason": r})).collect::<Vec<_>>(),
        "unimplemented": plan.unimplemented.iter()
            .map(|(d, r)| json!({"domain": d.as_str(), "reason": r})).collect::<Vec<_>>(),
        "warnings": plan.warnings,
    })
}

fn outcome_json(outcome: &DomainOutcome) -> Value {
    match outcome {
        DomainOutcome::Applied { verified } => json!({"state": "applied", "verified": verified}),
        DomainOutcome::Failed { error, rolled_back } => json!({
            "state": "failed",
            "error": error,
            "rolled_back": rolled_back,
        }),
        DomainOutcome::Unavailable { error } => json!({"state": "unavailable", "error": error}),
    }
}

/// Per-domain comparison of a profile against the live driver state.
fn profile_diff_value(
    doc: &ProfileDoc,
    settings: &nvoc_core::GpuSettings,
    toprels: &[nvoc_core::TopRelsRelationRow],
    clk_domains: Option<&nvoc_core::ClockDomainControl>,
    vf_points: Option<&nvoc_core::ClkVfPointsPrivate>,
) -> Value {
    use nvoc_core::profile::ProfileDomains;

    let mut entries = Vec::new();
    let domains: &ProfileDomains = &doc.domains;
    for domain in domains.present() {
        let (in_sync, detail) = match domain {
            DomainKind::ClockOffsets => (
                domains.clock_offsets.as_ref() == Some(&settings.pstate_deltas),
                "pstate delta map",
            ),
            DomainKind::PublicVftable => (
                domains.public_vftable.as_ref() == settings.vfp.as_ref(),
                "per-point delta map",
            ),
            DomainKind::Voltage => {
                let expected = domains.voltage.as_ref();
                let live_boost_ok = expected.and_then(|v| v.boost_percent)
                    == settings.voltage_boost
                    || expected.and_then(|v| v.boost_percent).is_none();
                let live_ov_ok = expected
                    .map(|v| v.overvolt_uv == settings.overvolt)
                    .unwrap_or(true);
                (live_boost_ok && live_ov_ok, "boost percent / overvolt")
            }
            DomainKind::VoltRails => {
                let recorded = domains.volt_rails.as_ref().map(|v| v.len()).unwrap_or(0);
                (recorded == 0, "volt-rail offsets (recorded intent only)")
            }
            DomainKind::Power => {
                // Live watts verification needs NVML; here the diff only
                // reports the recorded intent — `profile-apply --verify`
                // does the read-back comparison.
                (true, "recorded intent (live watts not compared)")
            }
            DomainKind::Thermal => (
                domains.thermal.as_ref() == Some(&settings.sensor_limits),
                "sensor limit table",
            ),
            DomainKind::Fan => {
                let recorded = domains.fan.as_ref().map(|f| f.curves.len()).unwrap_or(0);
                (recorded == 0, "fan curves (recorded intent only)")
            }
            DomainKind::ClkDomainOffsets => {
                let all_match = match (domains.clk_domain_offsets.as_ref(), clk_domains) {
                    (Some(records), Some(live)) => records.iter().all(|record| {
                        live.entries
                            .iter()
                            .find(|e| e.bit == record.bit)
                            .map(|e| e.values_kHz == record.values)
                            .unwrap_or(false)
                    }),
                    (Some(_), None) => false,
                    (None, _) => true,
                };
                (all_match, "ClkDomains control records")
            }
            DomainKind::PrivateVfOffsets => {
                let all_match = match (domains.private_vf_offsets.as_ref(), vf_points) {
                    (Some(records), Some(live)) => records.iter().all(|record| {
                        live.points
                            .iter()
                            .find(|p| p.bank == record.bank && p.index == record.index)
                            .map(|p| {
                                ((p.freq_current_mhz as i64 - p.freq_default_mhz as i64) * 1000)
                                    as i32
                                    == record.offset_khz
                            })
                            .unwrap_or(false)
                    }),
                    (Some(_), None) => false,
                    (None, _) => true,
                };
                (all_match, "private V/F point offsets")
            }
            DomainKind::TopRelsRatios => {
                let all_match = match domains.toprels_ratios.as_ref() {
                    Some(records) => records.iter().all(|record| {
                        toprels
                            .iter()
                            .find(|(index, ..)| index == &record.index)
                            .map(|entry| entry.5 == Some(record.ratio_raw))
                            .unwrap_or(false)
                    }),
                    None => true,
                };
                (all_match, "TopRels slot ratios")
            }
            DomainKind::LockedClocks | DomainKind::VfpLocks => (true, "recorded intent only in v1"),
        };
        entries.push(json!({
            "domain": domain.as_str(),
            "status": if in_sync { "in-sync" } else { "drift" },
            "detail": detail,
        }));
    }
    json!({
        "profile": doc.name,
        "domains": entries,
    })
}

fn option_bool(invocation: &Invocation, name: &str, default: bool) -> CliResult<bool> {
    option_one(invocation, name).map_or(Ok(default), parse_bool)
}

fn option_domain(invocation: &Invocation, default: ClockDomain) -> CliResult<ClockDomain> {
    option_one(invocation, "domain").map_or(Ok(default), parse_domain)
}

fn option_pstate_nvapi(invocation: &Invocation) -> CliResult<PState> {
    option_one(invocation, "pstate").map_or(Ok(PState::P0), parse_pstate_nvapi)
}

fn option_pstate_nvml(
    invocation: &Invocation,
) -> CliResult<nvml_wrapper::enum_wrappers::device::PerformanceState> {
    option_one(invocation, "pstate")
        .map_or_else(|| parse_nvml_pstate("P0"), parse_nvml_pstate)
        .map_err(CliError::from)
}

fn option_vfp_reset_domain(invocation: &Invocation) -> CliResult<VfpResetDomain> {
    match option_one(invocation, "domain")
        .unwrap_or("all")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "all" => Ok(VfpResetDomain::All),
        "core" | "graphics" | "gpu" => Ok(VfpResetDomain::Core),
        "mem" | "memory" => Ok(VfpResetDomain::Memory),
        other => Err(CliError::new(format!(
            "invalid VFP reset domain {other:?}; expected all, core, or memory"
        ))),
    }
}

fn parse_bool(raw: &str) -> CliResult<bool> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Ok(true),
        "0" | "false" | "no" | "off" => Ok(false),
        other => Err(CliError::new(format!(
            "invalid bool {other:?}; expected on/off"
        ))),
    }
}

fn parse_domain(raw: &str) -> CliResult<ClockDomain> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "core" | "gpu" | "gpc" | "graphics" => Ok(ClockDomain::Graphics),
        "mem" | "memory" => Ok(ClockDomain::Memory),
        "processor" | "sm" => Ok(ClockDomain::Processor),
        "video" => Ok(ClockDomain::Video),
        other => Err(CliError::new(format!(
            "invalid domain {other:?}; expected core, memory, processor, or video"
        ))),
    }
}

/// Parse a clock-domain name or numeric bit for the private ClockClient
/// family. Unlike `parse_domain` (which maps to the 4-value public
/// `ClockDomain`), this returns the raw domain bit used by GET_CONTROL /
/// MEASURE_FREQ — XBAR (1) is not representable in the public enum. Accepts
/// names (xbar/gpc/sys/mclk) or a bare integer bit.
/// Display name for a private ClockClient CONTROL-RECORD bit (the
/// get-private-freq-domain-info listing / the SET write map). The record
/// bit indexes the SAME domain-object space as the FreqsEnum selectors
/// (mask 0x3FF = bits 0..9 where populated) — verified live 2026-08/09
/// A/B sweeps across Pascal/Turing/Ampere/Ada/Volta plus 2026-09-06
/// cross-certification:
/// - bit0=Gpc, bit1=Xbar (the Sys movement once A/B'd on it belongs to the
///   CARD's coupling, not the record's identity — which domains ride which
///   is declared by the driver's own table, get-private-vftable's
///   `fabric_relations`; earlier "Sys+Xbar" naming was that pre-2026-09-06
///   legacy), bit2=Mem, bit3=Sys, bit5=Msd (SET unsupported on Pascal —
///   no MSD domain),
///   bit7=Disp (slot-1 voltage-offset A/B + FreqsEnum sel7 agreement;
///   the earlier bit6=Disp attribution was wrong), bit8=PcieGen
///   (FreqsEnum bins [1,2,3] = the gen ladder behind the mem bins' ext0
///   column), bit9=Host (FreqsEnum 30..1380 = MEASURE Host reading).
/// - bit4=Hub (user-certified 2026-09-06; the old write-A/B saw no
///   GetAllClocks reaction because Hub is off that observation face).
///   bit6 is the sole unattributed record. Plain names only — no RTSS
///   cross-references (that table belongs to the MEASURE universe).
///
fn clk_client_record_name(bit: u32, gpu_type: nvoc_core::GpuType) -> String {
    use nvoc_core::GpuType;
    // Pascal has no MSD domain (bit5 SET unsupported) — the one
    // generation-dependent capability in this space.
    let msd = !matches!(
        gpu_type,
        GpuType::Mobile10Series
            | GpuType::Desktop10Series
            | GpuType::WorkstationPascal
            | GpuType::ServerPascal
    );
    match bit {
        0 => "Gpc".into(),
        1 => "Xbar".into(),
        2 => "Mem".into(),
        3 => "Sys".into(),
        4 => "Hub".into(),
        5 if msd => "Msd".into(),
        5 => "SET not supported — no MSD domain this gen".into(),
        6 => "Unattributed".into(),
        7 => "Disp".into(),
        8 => "PcieGen".into(),
        9 => "Host".into(),
        _ => format!("bit {bit}"),
    }
}

/// Canonical domain name for a raw domain bit (reverse of
/// [`parse_clk_domain`]'s alias table; "bit N" when unmapped).
fn parse_clk_domain_name(bit: u32) -> String {
    // MEASURE-bit universe labels (RTSS order — live: bit2 measures the
    // SYS clock, bit3 HUB, bit5 HOST). For FreqsEnum selector labels use
    // [`freqs_enum_selector_name`]; for WRITE-record bits use
    // clk_client_record_name. Bits without live attribution print raw.
    match bit {
        0 => "Gpc".into(),
        1 => "Xbar".into(),
        2 => "Sys".into(),
        3 => "Hub".into(),
        4 => "M".into(),
        5 => "Host".into(),
        6 => "Disp".into(),
        7 => "Hotclk".into(),
        8 => "Pclk0".into(),
        9 => "Pclk1".into(),
        _ => format!("bit {bit}"),
    }
}

fn parse_clk_domain(raw: &str) -> CliResult<u32> {
    // NOTE: this is the MEASURE/ENUMERATE name→bit resolver, cross-certified
    // 2026-09-06 against ClockClkDomainFreqsEnum frequency-point tables (see
    // parse_clk_domain_table): 0=Gpc 1=Xbar 2=M 3=Sys 4=Hub 5=Msd 7=Disp
    // (6 is NOT Disp). The WRITE-record path uses the separately-verified
    // [parse_clk_domain_write] map — do not merge the two tables.
    let trimmed = raw.trim();
    parse_clk_domain_table(trimmed)
}

/// Resolve a clock-domain name for the ClkDomains offset WRITE path
/// (`set-private-freq-domain-global-offset`).
///
/// NO ALIAS ROUTING: names resolve through the plain RTSS position table
/// only (`parse_clk_domain_table`), same as the MEASURE path. The record
/// bits do NOT follow the RTSS labels — the historical msd/sys/host→bit-5
/// remap was removed (2026-08-31) because it papered over exactly that
/// mismatch. The card-level A/B record behind this map
/// ([`clk_client_record_name`]): Ada 4060 slot-0 — bit1 moves SYS+XBAR,
/// bit2 moves memory M, bit3 pure SYS, bit5 MSD, bit9 pure Host; Pascal 1080
/// (live-reported) — bit 5 moves GetAllClocks SYS. Those movements are
/// observations of what the CARD couples, not part of what a record IS; the
/// authority on them is the paragraph below.
///
/// For cross-generation A/B work, address records by BARE INTEGER — the
/// name table is advisory only. The medium layer rejects bits outside
/// the driver's controllable mask.
///
/// READBACK NOTE: a global offset written here does NOT project into the
/// per-point V/F control readback (get-private-vftable's `offset:` field,
/// ClkVfPoints GetControl 0xDA025C3E) — verified 2026-08-31 on the 4060
/// for bits 0 and 5, before and after a genuine bank-0 point reset. It
/// surfaces in exactly two places: this command's own record dump
/// (get-private-freq-domain-info slot 0) and the curve points' freq_current
/// shifting away from freq_default.
/// WRITE-record domain resolver for set/reset-private-freq-domain-global-
/// offset — the experimentally VERIFIED map (A/B sweep 2026-08/09 across
/// Pascal/Turing/Ampere/Ada + Volta, see clk_client_record_name):
/// bit0=Gpc, bit1=Xbar, bit2=Mem, bit3=Sys,
/// bit5=Msd (SET unsupported on Pascal),
/// bit7=Disp (slot-1 voltage-offset A/B 2026-09-06; the earlier
/// bit6=Disp attribution was wrong — bit6 is unattributed), bit8=PcieGen
/// (FreqsEnum bins [1,2,3]), bit9=Host. Bits 4/6 are unattributed —
/// raw bit only. Which domains a WRITE actually drags is NOT this map's
/// business and not a per-generation rule: the driver's own table declares
/// it (get-private-vftable's `fabric_relations`, the ext slots of each
/// bank's vf_curve record) and the front-ends resolve net offsets against
/// that. Deliberately NOT the MEASURE name table
/// ([parse_clk_domain_table]): that is the MEASURE-domain universe, a
/// different table — its "sys"→2/"mem"→4/"host"→5 would route WRITE
/// records to the wrong domains entirely (live-caused misroutes on the
/// V100 bench, fixed 2026-09-01).
fn parse_clk_domain_write(raw: &str) -> CliResult<u32> {
    let trimmed = raw.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "gpc" | "core" | "gpu" | "graphics" => Ok(0),
        "xbar" | "xbarclk" => Ok(1),
        "mem" | "memory" | "vram" | "mclk" => Ok(2),
        "sys" => Ok(3),
        "msd" => Ok(5),
        // DISP record bit is 7 (NOT RTSS 6): live-certified by driving a
        // slot-1 voltage offset into the bit-7 record and observing the
        // display clock respond; FreqsEnum (0x40BDDB36) independently
        // serves Disp at selector 7 and rejects 6 — the two universes
        // AGREE on disp here.
        "disp" | "display" => Ok(7),
        "host" => Ok(9),
        _ => trimmed.parse::<u32>().map_err(|_| {
            CliError::new(format!(
                "invalid write domain {trimmed:?}: verified WRITE map is gpc=0, xbar=1, \
                 mem=2, sys=3, msd=5, disp=7, host=9 — or a raw record bit (0-31)"
            ))
        }),
    }
}

/// Resolve a `ClkVfDomainHint` selector for the private V/F-POINTS family
/// (`get-private-vftable` / `reset-private-vftable-offset`) via the canonical
/// `ClkVfDomainHint::parse_name` vocabulary (0=gpc, 1=xbar, 2=msd, 3=sys,
/// 4=pwr_uproc, 5=disp, 6=mem; dual-plane names gpc_pre_oc/gpc_oc).
fn parse_clk_vf_domain_hint(raw: &str) -> CliResult<ClkVfDomainHint> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    // Delegate to the canonical nvapi-rs parser (enum-aligned names/ordinals).
    // The CLI keeps two spelling aliases for the server-Pascal dual-plane
    // names, but "host" is deliberately NOT an alias for Msd (a real Msd/Sys
    // segment must not be silently retargeted).
    let canonical = match lower.as_str() {
        "gpc-pre-oc" | "pre-oc" | "pre_oc" => "gpc_pre_oc",
        "gpc-oc" | "oc" => "gpc_oc",
        _ => lower.as_str(),
    };
    ClkVfDomainHint::parse_name(canonical).ok_or_else(|| {
        CliError::new(format!(
            "invalid --domain {trimmed:?}: expected gpc, xbar, msd, sys, pwr_uproc, disp, mem, \
             gpc_pre_oc, or gpc_oc (canonical ClkVfDomainHint::parse_name vocabulary; \
             'host' is rejected rather than silently aliasing msd)"
        ))
    })
}

/// Attach the raw-record slot map (`--dump-records`) to a get-private-
/// vftable payload: per-dword-offset statistics over the filtered present
/// records — value range, distinct count, signed (i32) range when any
/// value has the top bit set, and exact cross-slot correlations — plus a
/// hex dump of the first record. This is the discovery tool for
/// generation-specific record layouts (Blackwell's +0x64 signed µV
/// voltage-offset slot was identified exactly this way: a −45 mV
/// experiment read back as 4294922296 = 2³² + (−45000)).
///
/// Stride-adaptive: the modern GetStatus layout packs 488 B records
/// (122 aligned dwords), the Volta/R391 LEGACY layout 0x4C (76) B records
/// (19 dwords) — the reference slots for correlation tagging follow the
/// layout.
fn attach_record_slot_map(
    value: &mut Value,
    vfp: &nvoc_core::ClkVfPointsPrivate,
    bank: usize,
    domain_filter: Option<ClkVfDomainHint>,
) {
    // keep the records matching the same bank/domain filter as the points
    let kept = |r: &nvoc_core::ClkVfRawRecord| {
        r.bank as usize == bank
            && domain_filter.is_none_or(|h| {
                vfp.segments.iter().any(|s| {
                    s.bank as usize == bank
                        && s.domain_hint == h
                        && s.start_index as usize <= r.index as usize
                        && r.index as usize <= s.end_index as usize
                })
            })
    };
    let raws: Vec<&nvoc_core::ClkVfRawRecord> =
        vfp.raw_records.iter().filter(|r| kept(r)).collect();
    if raws.is_empty() {
        if let Some(obj) = value.as_object_mut() {
            obj.insert(
                "record_slot_map".into(),
                json!({"error": "raw records unavailable (no present records in the filtered view)"}),
            );
        }
        return;
    }
    let stride = raws[0].bytes.len();
    if stride < 4 || raws.iter().any(|r| r.bytes.len() != stride) {
        if let Some(obj) = value.as_object_mut() {
            obj.insert(
                "record_slot_map".into(),
                json!({"error": "inconsistent raw record sizes — unexpected layout"}),
            );
        }
        return;
    }
    let rd = |r: &nvoc_core::ClkVfRawRecord, off: usize| -> u32 {
        u32::from_le_bytes(r.bytes[off..off + 4].try_into().expect("in-bounds"))
    };
    // reference columns for exact-correlation tags, per layout
    let refs: Vec<(&str, usize)> = if stride >= 488 {
        vec![
            ("+0x058 (voltage_uV)", 0x58),
            ("+0x024 (freq_default / BW current)", 0x24),
            ("+0x064 (freq_current / BW volt-offset)", 0x64),
            ("+0x068 (volt_current / BW default?)", 0x68),
            // extended section: presence markers + per-domain current
            // slots at 0x10 stride (roster-minus-owner packing)
            ("+0x02C (ext marker A)", 0x2C),
            ("+0x038 (unknown; == ext1 on Ada)", 0x38),
            ("+0x040 (ext marker B)", 0x40),
            ("+0x074 (ext0 cur f)", 0x74),
            ("+0x078 (ext0 cur v)", 0x78),
            ("+0x084 (ext1 cur f)", 0x84),
            ("+0x088 (ext1 cur v)", 0x88),
            ("+0x094 (ext2 cur f)", 0x94),
            ("+0x098 (ext2 cur v)", 0x98),
            ("+0x0A4 (ext3 cur f)", 0xA4),
            ("+0x0A8 (ext3 cur v)", 0xA8),
        ]
    } else if stride == 292 {
        // R535-era CANONICAL layout (stamp 300164): type u32@0, freq
        // u16@0x24, volt u32@0x28 (types 0/1/2) or u32@0x58 (curve types,
        // UNVERIFIED), then five (u16,u32) domain pairs @0x64+0x10*k
        vec![
            ("+0x024 (freq u16 lo)", 0x24),
            ("+0x028 (volt small / ?)", 0x28),
            ("+0x058 (volt curve?)", 0x58),
            ("+0x064 (dom0 f)", 0x64),
            ("+0x068 (dom0 v)", 0x68),
            ("+0x074 (dom1 f)", 0x74),
            ("+0x078 (dom1 v)", 0x78),
            ("+0x084 (dom2 f)", 0x84),
            ("+0x088 (dom2 v)", 0x88),
            ("+0x094 (dom3 f)", 0x94),
            ("+0x098 (dom3 v)", 0x98),
            ("+0x0A4 (dom4 f)", 0xA4),
            ("+0x0A8 (dom4 v)", 0xA8),
        ]
    } else {
        // LEGACY layout: flags@0, voltage µV@4, freq MHz@8
        vec![("+0x004 (voltage_uV)", 4), ("+0x008 (freq MHz)", 8)]
    };
    let mut slots_json: Vec<Value> = Vec::new();
    let mut human: Vec<String> = Vec::new();
    let mut zero_slots: Vec<String> = Vec::new();
    for dword in 0..stride / 4 {
        let off = dword * 4;
        let vals: Vec<u32> = raws.iter().map(|r| rd(r, off)).collect();
        let tag = format!("+0x{off:03X}");
        if vals.iter().all(|&v| v == 0) {
            zero_slots.push(tag.clone());
            continue;
        }
        let min = *vals.iter().min().expect("non-empty");
        let max = *vals.iter().max().expect("non-empty");
        let mut distinct: Vec<u32> = vals.clone();
        distinct.sort_unstable();
        distinct.dedup();
        let mut entry = json!({
            "offset_hex": tag,
            "min": min,
            "max": max,
            "distinct": distinct.len(),
        });
        let mut line = if min == max {
            format!("    {tag}: constant {min} (0x{min:08X})")
        } else {
            format!("    {tag}: {min}..{max} ({} distinct)", distinct.len())
        };
        if min >= 0x8000_0000 || max >= 0x8000_0000 {
            let imin = min as i32;
            let imax = max as i32;
            entry["i32_min"] = json!(imin);
            entry["i32_max"] = json!(imax);
            line.push_str(&format!("  [i32 {imin}..{imax}]"));
        }
        let mut equals: Vec<String> = Vec::new();
        for (label, roff) in &refs {
            if *roff == off {
                continue;
            }
            if raws
                .iter()
                .zip(vals.iter())
                .all(|(r, &v)| rd(r, *roff) == v)
            {
                equals.push((*label).to_string());
            }
        }
        if !equals.is_empty() {
            entry["equals"] = json!(equals);
            line.push_str(&format!("  [= {}]", equals.join(" = ")));
        }
        slots_json.push(entry);
        human.push(line);
    }
    // hex dump of the first kept record (16 bytes per row, tail partial)
    let first = raws[0];
    let mut hex_rows: Vec<String> = Vec::new();
    for base in (0..stride).step_by(16) {
        let end = (base + 16).min(stride);
        let bytes: Vec<String> = first.bytes[base..end]
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        hex_rows.push(format!("+0x{base:03X}: {}", bytes.join(" ")));
    }
    if let Some(obj) = value.as_object_mut() {
        obj.insert(
            "record_slot_map".into(),
            json!({
                "stride": stride,
                "records": raws.len(),
                "first_record_index": first.index,
                "layout": if stride >= 488 {
                    "modern (R610 large-table)"
                } else if stride == 292 {
                    "R535 canonical (stamp 0x49484, full-payload records)"
                } else {
                    "legacy (Volta/R391 small-table)"
                },
                "slots": slots_json,
                "zero_slot_count": zero_slots.len(),
                "zero_slots": zero_slots,
                "record_hex": hex_rows,
            }),
        );
    }
    // `human` lines are re-derived by the renderer from the structured map
    let _ = human;
}

/// The shared RTSS-derived name→bit table used by parse_clk_domain and
/// parse_clk_domain_write.
fn parse_clk_domain_table(trimmed: &str) -> CliResult<u32> {
    // MEASURE_FREQ bit universe (get-private-freq-domain-status DOMAIN arg).
    // Live ground truth (TU116/462.96 batch measure): bit0 reads the GPC
    // clock, bit1 XBAR-class, bit2 the SYS clock (1980), bit3 the HUB clock
    // (810), bit5 the HOST clock (1380) — the RTSS ORDER holds for MEASURE
    // on this generation. This is NOT the FreqsEnum selector space (whose
    // certified map is 0=Gpc 1=Xbar 2=M 3=Sys 4=Hub 5=Msd 7=Disp — see
    // [`freqs_enum_selector_name`]) and NOT the WRITE-record bit space
    // ([parse_clk_domain_write]). Three universes, three tables.
    match trimmed.to_ascii_lowercase().as_str() {
        "gpc" | "core" | "gpu" | "graphics" | "nv" => Ok(0),
        "xbar" | "xbarclk" => Ok(1),
        "sys" => Ok(2),
        "hub" => Ok(3),
        "mclk" | "mem" | "memory" | "m" => Ok(4),
        "host" => Ok(5),
        "disp" | "display" => Ok(6),
        "hotclk" => Ok(7),
        "pclk0" => Ok(8),
        "pclk1" => Ok(9),
        "bypclk" => Ok(10),
        "xclk" => Ok(11),
        "vpv" => Ok(12),
        "vps" => Ok(13),
        "gpucacheclk" | "cache" => Ok(14),
        "gpc2" => Ok(15),
        "xbar2" | "xbar2clk" => Ok(16),
        "sys2" => Ok(17),
        "hub2" => Ok(18),
        "leg" => Ok(19),
        // 20 = Pwr (RTSS) = uProc (xOCD / 50-series third-party): on GB202 it
        // reads core-adjacent 1990.8 MHz (was a fixed 540 MHz on Ada 4060L).
        "pwr" | "uproc" => Ok(20),
        "msd" => Ok(21),
        "utils" => Ok(22),
        "coldnv" => Ok(23),
        "coldhotclk" => Ok(24),
        "ltc2" => Ok(25),
        "host1x" => Ok(28),
        _ => trimmed.parse::<u32>().map_err(|_| {
            CliError::new(format!(
                "invalid clock domain {trimmed:?}: use a domain name (gpc/xbar/sys/hub/mclk/host/disp/... ) or a raw domain bit (0-31)"
            ))
        }),
    }
}

/// FreqsEnum (0x40BDDB36) selector → domain label — its OWN universe,
/// cross-certified 2026-09-06 against the returned frequency-point tables
/// on TU116/462.96: 0=Gpc (141 pts 30..2130 step15), 1=Xbar (135 pts),
/// 2=M (mem pstates [405,810,5001,5751,6001]), 3=Sys (142 pts), 4=Hub
/// ([147,324,405,540,648,810] — ALSO the ext0 column of the disp
/// pstate-bin segment, point-for-point), 5=Msd (131 pts), 6=unsupported
/// (-104, NOT Disp), 7=Disp ([810,945,1080,1330] — the disp bins' F_cur
/// set). Selectors ≥8 unattributed — never label them.
fn freqs_enum_selector_name(sel: u8) -> &'static str {
    // Selector space = the ClkDomains CONTROL record bits (0..9 serve on
    // TU116/462.96 = mask 0x3FF; handler static bound 32). 8's bins are
    // the PCIe gen ladder [1,2,3] (the mem bins' ext0 column); 9's range
    // max 1380 matches the MEASURE Host reading exactly; 4=Hub is
    // user-certified on the record side too (2026-09-06).
    match sel {
        0 => "Gpc",
        1 => "Xbar",
        2 => "M",
        3 => "Sys",
        4 => "Hub",
        5 => "Msd",
        7 => "Disp",
        8 => "PcieGen",
        9 => "Host",
        _ => "sel",
    }
}

fn parse_pstate_nvapi(raw: &str) -> CliResult<PState> {
    let normalized = raw.trim().to_ascii_uppercase();
    <PState as ConvertEnum>::from_str(&normalized).map_err(CliError::from)
}

fn parse_nvapi_cooler_policy(raw: &str) -> CliResult<CoolerPolicy> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "auto" | "continuous" => Ok(CoolerPolicy::TemperatureContinuous),
        "manual" => Ok(CoolerPolicy::Manual),
        other => <CoolerPolicy as ConvertEnum>::from_str(other).map_err(CliError::from),
    }
}

fn parse_cooler_target(raw: &str) -> CliResult<CoolerTarget> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "all" => Ok(CoolerTarget::All),
        "0" | "1" => Ok(CoolerTarget::Cooler1),
        "2" => Ok(CoolerTarget::Cooler2),
        other => Err(CliError::new(format!(
            "invalid fan target {other:?}; expected all, 1, or 2"
        ))),
    }
}

fn parse_usize(raw: &str, label: &str) -> CliResult<usize> {
    raw.trim()
        .parse::<usize>()
        .map_err(|_| CliError::new(format!("invalid {label} {raw:?}")))
}

fn parse_u32(raw: &str, label: &str) -> CliResult<u32> {
    raw.trim()
        .parse::<u32>()
        .map_err(|_| CliError::new(format!("invalid {label} {raw:?}")))
}

/// `0x..` 或十进制 u8（profile id / factory flag 值共用）。
fn parse_u8(raw: &str, label: &str) -> CliResult<u8> {
    let raw = raw.trim();
    if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
        u8::from_str_radix(hex, 16).map_err(|_| CliError::new(format!("invalid {label} {raw:?}")))
    } else {
        raw.parse::<u8>()
            .map_err(|_| CliError::new(format!("invalid {label} {raw:?}")))
    }
}

/// `--vp-profile ID:L1[,L2[,L3]]` / `--pascal-profile ID:L1[,...]`：
/// profile id（0x.. 或十进制）+ MHz 三档；单值/双值按 P0 参数的历史规则
/// 补齐（单值 = 三档同值，双值 = L3 跟 L2）。
fn parse_profile_limits(spec: &str, label: &str) -> CliResult<(u8, [f64; 3])> {
    let (id_raw, limits_raw) = spec.split_once(':').ok_or_else(|| {
        CliError::new(format!("{label} {spec:?}: expected ID:L1[,L2[,L3]] (MHz)"))
    })?;
    let profile_id = parse_u8(id_raw, &format!("{label} profile id"))?;
    let parts: Vec<&str> = limits_raw.split(',').collect();
    if parts.is_empty() || parts.len() > 3 {
        return Err(CliError::new(format!(
            "{label} {spec:?}: expected ID:L1[,L2[,L3]] (MHz)"
        )));
    }
    let mut limits = [0.0f64; 3];
    for (i, v) in parts.iter().enumerate() {
        limits[i] = v
            .trim()
            .parse()
            .map_err(|e| CliError::new(format!("{label} {v:?}: {e}")))?;
    }
    if parts.len() == 1 {
        limits[1] = limits[0];
        limits[2] = limits[0];
    } else if parts.len() == 2 {
        limits[2] = limits[1];
    }
    Ok((profile_id, limits))
}

/// `--factory-flag TABLE:INDEX:VALUE`：TABLE = clocks|clock 或 offsets|offset，
/// VALUE = 0x.. 或十进制 u8（写入旗标字节，无 clamp）。
fn parse_factory_flag(spec: &str) -> CliResult<(bool, usize, u8)> {
    let mut parts = spec.split(':');
    let table = parts.next().unwrap_or("").trim();
    let index_raw = parts.next().ok_or_else(|| {
        CliError::new(format!(
            "--factory-flag {spec:?}: expected TABLE:INDEX:VALUE (clocks|offsets)"
        ))
    })?;
    let value_raw = parts.next().ok_or_else(|| {
        CliError::new(format!(
            "--factory-flag {spec:?}: expected TABLE:INDEX:VALUE (clocks|offsets)"
        ))
    })?;
    if parts.next().is_some() {
        return Err(CliError::new(format!(
            "--factory-flag {spec:?}: expected TABLE:INDEX:VALUE (clocks|offsets)"
        )));
    }
    let is_clock = match table.to_ascii_lowercase().as_str() {
        "clocks" | "clock" => true,
        "offsets" | "offset" => false,
        other => {
            return Err(CliError::new(format!(
                "--factory-flag table {other:?}: expected clocks|offsets"
            )));
        }
    };
    let index: usize = index_raw
        .trim()
        .parse()
        .map_err(|e| CliError::new(format!("--factory-flag index {index_raw:?}: {e}")))?;
    let value = parse_u8(value_raw, "--factory-flag value")?;
    Ok((is_clock, index, value))
}

/// `--power-policy INDEX:MIN,DEFAULT,MAX`：行号 + 三字段（空/- 跳过）。
/// 值按行单位（功率 W、电流 A），执行时 ×1000 成 mW/mA。
fn parse_power_policy_override(spec: &str) -> CliResult<nvoc_core::operation::PowerPolicyOverride> {
    let (index_raw, fields_raw) = spec.split_once(':').ok_or_else(|| {
        CliError::new(format!(
            "--power-policy {spec:?}: expected INDEX:MIN,DEFAULT,MAX (e.g. 2:100,150,350)"
        ))
    })?;
    let row = parse_usize(index_raw, "--power-policy index")?;
    let fields: Vec<&str> = fields_raw.split(',').collect();
    if fields.len() != 3 {
        return Err(CliError::new(format!(
            "--power-policy {spec:?}: expected exactly MIN,DEFAULT,MAX (use '-' to skip)"
        )));
    }
    let parse_field = |raw: &str| -> CliResult<Option<f64>> {
        let raw = raw.trim();
        if raw.is_empty() || raw == "-" {
            return Ok(None);
        }
        let value: f64 = raw
            .parse()
            .map_err(|e| CliError::new(format!("--power-policy {raw:?}: {e}")))?;
        if !value.is_finite() || value < 0.0 {
            return Err(CliError::new(format!(
                "--power-policy {raw:?}: must be a finite non-negative number"
            )));
        }
        // ×1000 后必须落进 u32（mW/mA）。
        if value > (f64::from(u32::MAX) / 1000.0) {
            return Err(CliError::new(format!(
                "--power-policy {raw:?}: value too large for u32 milli-units"
            )));
        }
        Ok(Some(value))
    };
    let minimum = parse_field(fields[0])?;
    let default = parse_field(fields[1])?;
    let maximum = parse_field(fields[2])?;
    if minimum.is_none() && default.is_none() && maximum.is_none() {
        return Err(CliError::new(format!(
            "--power-policy {spec:?}: at least one of MIN/DEFAULT/MAX must be set"
        )));
    }
    Ok(nvoc_core::operation::PowerPolicyOverride {
        row,
        minimum,
        default,
        maximum,
    })
}

/// set-vbios-override 的两条车道共用：`--power-min-w` / `--power-default`
/// （W→mW）+ `--power-policy` 行覆写。
fn parse_power_limit_opts(
    invocation: &Invocation,
) -> CliResult<(
    Option<u32>,
    Option<u32>,
    Option<nvoc_core::operation::PowerPolicyOverride>,
)> {
    let parse_watts = |name: &str| -> CliResult<Option<u32>> {
        let Some(raw) = invocation.options.get(name).and_then(|v| v.first()) else {
            return Ok(None);
        };
        let value: f64 = raw
            .parse()
            .map_err(|e| CliError::new(format!("--{name}: {e}")))?;
        if !value.is_finite() || value < 0.0 || value > (f64::from(u32::MAX) / 1000.0) {
            return Err(CliError::new(format!(
                "--{name} {raw:?}: must be a finite 0..={} W value",
                u32::MAX / 1000
            )));
        }
        Ok(Some((value * 1000.0).round() as u32))
    };
    let minimum = parse_watts("power-min-w")?;
    let default = parse_watts("power-default")?;
    let policy = invocation
        .options
        .get("power-policy")
        .and_then(|v| v.first())
        .map(|spec| parse_power_policy_override(spec))
        .transpose()?;
    Ok((minimum, default, policy))
}

/// `--vf-offset-range MIN,MAX`：MHz，round 后只做 i16 编码域检查（无数值
/// clamp），并要求 MIN <= MAX。
fn parse_vf_offset_range(spec: &str) -> CliResult<(i16, i16)> {
    let (min_raw, max_raw) = spec.split_once(',').ok_or_else(|| {
        CliError::new(format!(
            "--vf-offset-range {spec:?}: expected MIN,MAX in MHz (e.g. -300,300)"
        ))
    })?;
    let parse_i16_mhz = |raw: &str| -> CliResult<i16> {
        let mhz: f64 = raw
            .trim()
            .parse()
            .map_err(|e| CliError::new(format!("--vf-offset-range {raw:?}: {e}")))?;
        let rounded = mhz.round();
        if !(-32768.0..=32767.0).contains(&rounded) {
            return Err(CliError::new(format!(
                "--vf-offset-range {raw:?}: {mhz} MHz outside the i16 domain (-32768..32767)"
            )));
        }
        Ok(rounded as i16)
    };
    let min_mhz = parse_i16_mhz(min_raw)?;
    let max_mhz = parse_i16_mhz(max_raw)?;
    if min_mhz > max_mhz {
        return Err(CliError::new(format!(
            "--vf-offset-range {spec:?}: MIN ({min_mhz}) > MAX ({max_mhz})"
        )));
    }
    Ok((min_mhz, max_mhz))
}

/// Parse a fan-curve points positional (`40:800,60:1200,75:1800`) into
/// strictly-applied `FanCurvePointReadout`s. The driver requires strictly
/// increasing temperature AND RPM across the three points.
/// `--curve` points for `set-temp-limit --nvapi` (PFF throttle curve,
/// fan-curve style): `temp_c:freq_mhz` pairs, 1-3 points, strictly
/// increasing temperature. Freq is given in MHz (rendered back as kHz —
/// the wire format uiT{1,2,3}Y is kHz).
fn parse_pff_curve_points(raw: &str) -> CliResult<Vec<(i32, i64)>> {
    let pairs: Vec<&str> = raw.split(',').collect();
    if pairs.is_empty() || pairs.len() > 3 {
        return Err(CliError::new(format!(
            "expected 1-3 curve points (temp:freq_mhz,...), got {}",
            pairs.len()
        )));
    }
    let mut out = Vec::with_capacity(pairs.len());
    for pair in &pairs {
        let (t, f) = pair.split_once(':').ok_or_else(|| {
            CliError::new(format!(
                "invalid curve point {pair:?}: expected temp:freq_mhz"
            ))
        })?;
        let temp: i32 = t
            .trim()
            .parse()
            .map_err(|_| CliError::new(format!("invalid curve temperature {t:?}")))?;
        let mhz: i64 = f
            .trim()
            .parse()
            .map_err(|_| CliError::new(format!("invalid curve frequency {f:?} (MHz)")))?;
        out.push((temp, mhz));
    }
    for w in out.windows(2) {
        if w[1].0 <= w[0].0 {
            return Err(CliError::new(
                "curve points must be strictly increasing in temperature",
            ));
        }
    }
    Ok(out)
}

fn parse_fan_curve_points(raw: &str) -> CliResult<Vec<FanCurvePointReadout>> {
    raw.split(',')
        .map(|pair| {
            let (t, r) = pair.split_once(':').ok_or_else(|| {
                CliError::new(format!(
                    "invalid fan-curve point {pair:?}: expected temp:rpm"
                ))
            })?;
            Ok(FanCurvePointReadout {
                temp_c: t
                    .trim()
                    .parse()
                    .map_err(|_| CliError::new(format!("invalid fan-curve temperature {t:?}")))?,
                rpm: r
                    .trim()
                    .parse()
                    .map_err(|_| CliError::new(format!("invalid fan-curve rpm {r:?}")))?,
            })
        })
        .collect()
}

fn parse_i32_unit(raw: &str, suffix: &str, label: &str) -> CliResult<i32> {
    strip_unit(raw, suffix, label)
        .parse::<i32>()
        .map_err(|_| CliError::new(format!("invalid {label} value {raw:?}")))
}

/// Signed effect in MHz of a mode-0 control VALUE dword. The field is an i32
/// kHz offset; the write path casts through u32 and RM stores two's
/// complement, so the readback must re-interpret as i32 BEFORE scaling
/// (÷1000 kHz→MHz, ÷2000 on the Pascal 2× axis). A plain u32 read renders
/// -200000 as +2147383.6 — the 2026-09-30 P100 incident signature.
fn mode0_offset_effect_mhz(value: u32, mode0_khz_to_mhz: f64) -> f64 {
    value as i32 as f64 / mode0_khz_to_mhz
}

/// Negative mode-0 offsets are NOT clamped by the RM back-interpolation
/// slope cap that bounds single-point mode-1 negatives (live P100/582.41:
/// 16 single-point setter calls all retained -200000). Range-scale negative
/// writes can collapse the rail and wedge SetControl with -1 until device
/// disable/enable or reboot. Surfaced as a non-blocking output field.
fn negative_mode0_offset_warning() -> &'static str {
    "negative mode-0 offsets bypass the RM slope cap that clamps single-point \
     mode-1 negatives; large magnitudes can collapse voltage/clock state and \
     wedge SetControl (-1, recovery: write 0 > reset-private-vftable-offset > \
     device disable/enable or reboot) — P100 582.41 incident 2026-09-30"
}

/// Single-plane write (--unsafe) on a server Pascal dual-plane card: warn
/// that the paired default exists and that the cross-plane invariant is
/// now the caller's responsibility.
fn unsafe_pairing_warning() -> &'static str {
    "server Pascal dual-plane card: --unsafe wrote ONE plane only — the \
     paired default keeps both planes converged with plane A >= plane B \
     (B > A feeds the GPU a non-monotonic table and soft-hangs it); keep \
     the other plane <= this value"
}

/// JSON shape for a paired dual-plane write report (shared by the point
/// and range commands). `addressed` carries the user-facing coordinates
/// (the controller always reports plane-A coordinates in `plane_a_start`).
fn pair_report_json(
    report: &nvoc_core::PrivateVfPairReport,
    value: i32,
    axis_scale: i32,
    addressed: Value,
) -> Value {
    json!({
        "applied": true,
        "paired": true,
        "addressed": addressed,
        "plane_a_start": report.start,
        "count": report.count,
        "mode": "freq_offset",
        "value": value,
        // written raw control word (= VALUE ×2 on the Pascal 2× axis)
        "written_value": value.saturating_mul(axis_scale),
        "pascal_2x_write": axis_scale == 2,
        "unit": "kHz",
        "plane_a_before": report.plane_a_before,
        "plane_b_before": report.plane_b_before,
        "writes": report
            .writes
            .iter()
            .map(|w| {
                json!({
                    "plane": match w.plane {
                        nvoc_core::PrivateVfPairPlane::PreOc => "pre_oc",
                        nvoc_core::PrivateVfPairPlane::Oc => "oc",
                    },
                    "bank": w.bank,
                    "index": w.index,
                    "retained_raw": w.retained_raw,
                })
            })
            .collect::<Vec<_>>(),
    })
}

/// Pascal private V/F control axis is 2×-encoded for the mode-0 kHz field on
/// ALL Pascal generations (see GpuType::is_pascal): the mode-0 control value
/// is 2× the real kHz (live P100: raw 129300 ↔ 64.65 MHz real; GTX 1080
/// cross-check: a public OC of +f reads back 2f in the private mode-0
/// field). Consumer cards normally write through the public path (no 2×
/// issue), but the private path is 2× for them too. Freq-mode writes
/// therefore DOUBLE the kHz value; --raw-converted and --raw stay verbatim
/// (mode-1's g(def) prior is 1:1 on Pascal — live A/B: a doubled target
/// lifted a mid-curve point 2.15× the request). Read paths decode
/// symmetrically (see get-private-vftable's mode0_khz_to_mhz).
fn pascal_private_2x_axis(target: &GpuTarget) -> bool {
    run(target, QueryGpuInfo)
        .ok()
        .and_then(|r| fetch_gpu_type(&r.output).ok())
        .is_some_and(|t| t.is_pascal())
}

/// `fabric_relations` payload fragment: which fabric domains ride into which
/// other ones (master → slave), per the driver's own ext-slot declaration (see
/// `nvoc_core::FabricTree`). MUST be derived from the unfiltered table — the
/// roster is a whole-table property, so a `--bank/--domain` filtered view
/// would mislabel slots. `table_available: false` = no relation: the
/// front-ends refuse fabric writes. pynvoc's `query_private_vftable` builds
/// the same shape; keep the two in lockstep.
fn fabric_relations_json(tree: &nvoc_core::FabricTree) -> Value {
    json!({
        "source": "vftable-ext",
        "table_available": tree.table_available(),
        "roster": tree.roster().iter().map(|d| d.slug()).collect::<Vec<_>>(),
        "edges": tree.edges().iter().map(|(parent, child)| json!({
            "parent": parent.slug(),
            "parent_bit": parent.bit(),
            "child": child.slug(),
            "child_bit": child.bit(),
        })).collect::<Vec<_>>(),
    })
}

/// Parse a voltage value for ClkDomains WRITE-record slot 1 — identified
/// live (V100/GV100, 2026-09-01) as the per-domain V/F-curve voltage
/// addend in µV (single-rail arbitration: MAX over domains of curve
/// voltage + slot1 offset). USER UNIT IS mV — consistent with the
/// frequency positional (MHz→kHz ×1000): a bare number is mV, converted
/// to the record's µV; an explicit `uv` suffix passes raw µV through for
/// record-level experiments.
#[allow(non_snake_case)]
fn parse_domain_voltage_uV(raw: &str) -> CliResult<i32> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    if let Some(without) = lower.strip_suffix("uv") {
        return trimmed[..without.len()]
            .trim()
            .parse::<i32>()
            .map_err(|_| CliError::new(format!("invalid uV voltage {raw:?}")));
    }
    let mv_str = match lower.strip_suffix("mv") {
        Some(without) => trimmed[..without.len()].trim(),
        None => trimmed,
    };
    let mv: f64 = mv_str.parse().map_err(|_| {
        CliError::new(format!(
            "invalid voltage {raw:?}: expected mV (e.g. -50) or <N>uv for raw µV"
        ))
    })?;
    if !mv.is_finite() {
        return Err(CliError::new(format!(
            "invalid voltage {raw:?}: value must be finite"
        )));
    }
    let uv = mv * 1000.0;
    if !uv.is_finite() || uv < i32::MIN as f64 || uv > i32::MAX as f64 {
        return Err(CliError::new(format!(
            "voltage {raw:?} overflows the µV i32 range"
        )));
    }
    Ok(uv.round() as i32)
}

/// Parse the freq-domain offset positional for
/// `set-private-freq-domain-global-offset`. Default unit is MHz (one
/// decimal allowed — the record itself resolves to kHz); an explicit
/// `khz`/`kilohertz` suffix keeps the legacy kHz unit for old scripts.
#[allow(non_snake_case)]
fn parse_domain_offset_kHz(raw: &str) -> CliResult<i32> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    for suffix in ["khz", "kilohertz"] {
        if let Some(without) = lower.strip_suffix(suffix) {
            return trimmed[..without.len()]
                .trim()
                .parse::<i32>()
                .map_err(|_| CliError::new(format!("invalid kHz offset {raw:?}")));
        }
    }
    let mhz_str = match lower
        .strip_suffix("mhz")
        .or_else(|| lower.strip_suffix("megahertz"))
    {
        Some(without) => trimmed[..without.len()].trim(),
        None => trimmed,
    };
    let mhz: f64 = mhz_str
        .parse()
        .map_err(|_| CliError::new(format!("invalid MHz offset {raw:?}")))?;
    if !mhz.is_finite() || mhz.abs() >= 2_000_000.0 {
        return Err(CliError::new(format!("invalid MHz offset {raw:?}")));
    }
    Ok((mhz * 1000.0).round() as i32)
}

/// Parse the positional for an explicit raw ClkDomains `--slot N` write.
/// Raw means the signed integer dword exactly as the driver stores it — no
/// MHz/mV scaling. Frequency/voltage semantic aliases use the unit parsers.
fn parse_domain_raw_value(raw: &str) -> CliResult<i32> {
    let trimmed = raw.trim();
    trimmed.parse::<i32>().map_err(|_| {
        CliError::new(format!(
 "invalid raw slot value {raw:?}: --slot takes a signed integer raw dword with no unit conversion (use --freq/--volt for MHz/mV)"
        ))
    })
}

/// Pure module-level mapping mirroring sys `clk_ctrl_entry_v2_semantics`
/// for a runtime record type: normal routed layout + the privateId==0
/// variant (never auto-detected).
fn clk_domain_slot_plan_for_type(
    entry_type: u8,
) -> (Option<usize>, usize, Option<usize>, Option<usize>) {
    if entry_type == 0x0F {
        (Some(2), 4, Some(1), Some(3))
    } else {
        (Some(0), 1, None, Some(1))
    }
}

fn clk_domain_ambiguity_for_type(entry_type: u8) -> &'static str {
    if entry_type == 0x0F {
        "record type 0x0F: freq=VALUES[2]/volt=VALUES[4] assumes the normal route (privateId!=0); the privateId==0 GPC-class layout is freq=VALUES[1]/volt=VALUES[3] and is NOT auto-detected — pass --slot N to target a raw dword explicitly"
    } else {
        "non-0x0F record: freq=VALUES[0]/volt=VALUES[1] assumes the normal route (privateId!=0); a privateId==0 layout moves freq to rec+264 (before VALUES[], not addressable via --slot) and is NOT auto-detected"
    }
}

fn clk_domain_resolution_json(r: &nvoc_core::ClkDomainFieldSlotsInfo) -> Value {
    json!({
        "bit": r.bit,
        "record_type": r.entry_type,
        "freq_slot": r.freq_slot,
        "volt_slot": r.volt_slot,
        "source": r.source,
        "assumed_private_id_nonzero": true,
        "private_id_zero_auto_detected": r.private_id_zero_auto_detected,
        "private_id_zero_variant": {
            "freq_slot": r.freq_slot_private_id_zero,
            "volt_slot": r.volt_slot_private_id_zero,
        },
        "ambiguous": true,
        "ambiguity_note": r.ambiguity_note.unwrap_or(""),
    })
}

/// Shared `--port/--address/--register/--len/--speed/--ddc/--display-mask`
/// option parser behind get-i2c / set-i2c.
fn parse_i2c_options(invocation: &Invocation) -> CliResult<NvapiI2cTransaction> {
    // AB never sends displayMask=0xFFFF on the I2C Ex path (INVALID_ARGUMENT);
    // default to display 1, override with --display-mask.
    let mut transaction = NvapiI2cTransaction {
        display_mask: 0x1,
        port: None,
        port_is_ddc: false,
        address: 0x2F,
        register: Vec::new(),
        length: 1,
        speed_khz: 0,
    };
    if let Some(port) = option_one(invocation, "port") {
        let raw = parse_u32_unit(port, "", "port")?;
        if raw > u8::MAX as u32 {
            return Err(CliError::new(format!(
                "--port {raw} out of range (driver port id is 0..=255)"
            )));
        }
        transaction.port = Some(raw as u8);
    }
    if let Some(address) = option_one(invocation, "address") {
        let raw = parse_hex_or_dec_u32(address, "address")?;
        if raw > 0x7F {
            return Err(CliError::new(format!(
                "I2C address {raw:#x} out of range: --address takes a 7-bit slave address (0x00..=0x7F; 8-bit addresses are shifted internally)"
            )));
        }
        transaction.address = raw as u8;
    }
    if let Some(register) = option_one(invocation, "register") {
        for token in register.replace(',', " ").split_whitespace() {
            let raw = parse_hex_or_dec_u32(token, "register")?;
            if raw > 0xFF {
                return Err(CliError::new(format!(
                    "register byte {raw:#x} out of range (each register address token is one byte 0x00..=0xFF)"
                )));
            }
            transaction.register.push(raw as u8);
        }
        if transaction.register.len() > 4 {
            return Err(CliError::new(format!(
                "--register carries {} bytes, exceeding the NVAPI limit of 4 register-address bytes (NVAPI_MAX_SIZEOF_I2C_REG_ADDRESS)",
                transaction.register.len()
            )));
        }
    }
    if let Some(len) = option_one(invocation, "len") {
        let raw = parse_u32_unit(len, "", "len")?;
        let max = 4096u32; // NVAPI_MAX_SIZEOF_I2C_DATA_BUFFER
        if raw == 0 || raw > max {
            return Err(CliError::new(format!(
                "--len {raw} out of range: I2C data buffer is 1..={max} bytes (NVAPI_MAX_SIZEOF_I2C_DATA_BUFFER)"
            )));
        }
        transaction.length = raw as usize;
    }
    if let Some(speed) = option_one(invocation, "speed") {
        let raw = parse_u32_unit(speed, "", "speed")?;
        if !matches!(raw, 3 | 10 | 33 | 100 | 200 | 400) {
            return Err(CliError::new(format!(
                "--speed {raw} kHz unsupported: expected one of 3, 10, 33, 100, 200, 400 kHz"
            )));
        }
        transaction.speed_khz = raw;
    }
    transaction.port_is_ddc = option_bool(invocation, "ddc", false)?;
    if let Some(mask) = option_one(invocation, "display-mask") {
        let raw = parse_hex_or_dec_u32(mask, "display-mask")?;
        if raw == 0 || raw > 0x00FF_FFFF {
            return Err(CliError::new(format!(
                "--display-mask {raw:#x} out of range: expected a nonzero 24-bit display mask (0x1..=0xFFFFFF; default 0x1)"
            )));
        }
        transaction.display_mask = raw;
    }
    Ok(transaction)
}

/// Accepts `0x1A`-style hex or decimal.
fn parse_hex_or_dec_u32(raw: &str, label: &str) -> CliResult<u32> {
    let trimmed = raw.trim();
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        u32::from_str_radix(hex, 16)
            .map_err(|_| CliError::new(format!("invalid {label} hex value '{raw}'")))
    } else if let Ok(dec) = trimmed.parse::<u32>() {
        Ok(dec)
    } else if trimmed.chars().all(|c| c.is_ascii_hexdigit()) && !trimmed.is_empty() {
        u32::from_str_radix(trimmed, 16)
            .map_err(|_| CliError::new(format!("invalid {label} hex value '{raw}'")))
    } else {
        Err(CliError::new(format!(
            "invalid {label} value '{raw}' (accepts 0x-prefixed hex, bare hex, or decimal)"
        )))
    }
}

fn parse_u32_unit(raw: &str, suffix: &str, label: &str) -> CliResult<u32> {
    strip_unit(raw, suffix, label)
        .parse::<u32>()
        .map_err(|_| CliError::new(format!("invalid {label} value {raw:?}")))
}

/// Parse a Celsius positional (`85`, `85C`, `85c`) into f32 for the
/// target-temperature threshold setter (Q8 fixed-point accepts sub-degree).
fn parse_celsius_f32(raw: &str) -> CliResult<f32> {
    strip_unit(raw, "c", "celsius")
        .parse::<f32>()
        .map_err(|_| CliError::new(format!("invalid celsius value {raw:?}")))
}

/// Parse a millivolt positional (`1082.5`, `1082.5mV`, `1082.5millivolts`)
/// into f64. Volt-rail targets may carry one decimal on 10/20-series GPUs
/// whose hardware step is 12.5 mV; the value is floored to µV downstream.
fn parse_mv_f64(raw: &str) -> CliResult<f64> {
    strip_unit(raw, "mv", "millivolt")
        .parse::<f64>()
        .map_err(|_| CliError::new(format!("invalid millivolt value {raw:?}")))
}

fn strip_unit<'a>(raw: &'a str, suffix: &str, label: &str) -> &'a str {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    for candidate in [suffix, label] {
        if let Some(without) = lower.strip_suffix(candidate) {
            return trimmed[..without.len()].trim();
        }
    }
    let plural_label = format!("{label}s");
    if let Some(without) = lower.strip_suffix(&plural_label) {
        return trimmed[..without.len()].trim();
    }
    trimmed
}

fn mhz_to_khz_i32(mhz: i32) -> CliResult<i32> {
    mhz.checked_mul(1000)
        .ok_or_else(|| CliError::new("MHz value is too large"))
}

fn mhz_to_khz_u32(mhz: u32) -> CliResult<u32> {
    mhz.checked_mul(1000)
        .ok_or_else(|| CliError::new("MHz value is too large"))
}

fn domain_label(domain: ClockDomain) -> &'static str {
    match domain {
        ClockDomain::Graphics => "graphics",
        ClockDomain::Memory => "memory",
        ClockDomain::Processor => "processor",
        ClockDomain::Video => "video",
        _ => "unknown",
    }
}

/// Resolve a `set-private-legacy-pstates20-freq-domain-global-offset --domain` argument into the
/// private pstates table's 32-domain clock-domain id (RTSS naming space —
/// same ids `get-private-legacy-pstates20-freq-domain-info` prints). Accepts the domain name
/// (case-insensitive, e.g. `gpc`, `Gpc2`, `mem`/`m`) or a bare integer 0-31.
fn parse_private_domain_id(raw: &str) -> Result<u32, String> {
    const NAMES: &[(&str, u32)] = &[
        ("gpc", 0),
        ("xbar", 1),
        ("sys", 2),
        ("hub", 3),
        ("m", 4),
        ("mem", 4),
        ("host", 5),
        ("disp", 6),
        ("hotclk", 7),
        ("pclk0", 8),
        ("pclk1", 9),
        ("bypclk", 10),
        ("xclk", 11),
        ("vpv", 12),
        ("vps", 13),
        ("gpucacheclk", 14),
        ("gpc2", 15),
        ("xbar2", 16),
        ("sys2", 17),
        ("hub2", 18),
        ("leg", 19),
        ("pwr", 20),
        ("uproc", 20),
        ("msd", 21),
        ("utils", 22),
        ("coldnv", 23),
        ("coldhotclk", 24),
        ("ltc2", 25),
        ("2d", 26),
        ("3d", 27),
        ("host1x", 28),
        ("disp0", 29),
        ("disp1", 30),
        ("pciegen", 31),
    ];
    let lowered = raw.trim().to_ascii_lowercase();
    for (name, id) in NAMES {
        if lowered == *name {
            return Ok(*id);
        }
    }
    lowered
        .parse::<u32>()
        .ok()
        .filter(|id| *id <= 31)
        .ok_or_else(|| {
            format!("unknown domain {raw:?} — use a name (gpc, xbar, m, gpc2, …) or 0-31")
        })
}

/// Render the `(pstate, current, min, max)` tuples returned by
/// [`QueryLegacyCoreOvervoltRanges`] as the CLI JSON array. Kept as a pure
/// helper so the field order (current_uv = current delta, min_uv = range.min)
/// is pinned by a unit test.
fn legacy_core_overvolt_ranges_json(
    ranges: &[(PState, MicrovoltsDelta, MicrovoltsDelta, MicrovoltsDelta)],
    pstate_filter: Option<&str>,
) -> Value {
    Value::Array(
        ranges
            .iter()
            .filter(|(pstate, _, _, _)| {
                pstate_filter
                    .map(|s| pstate_label(*pstate).eq_ignore_ascii_case(s.trim()))
                    .unwrap_or(true)
            })
            .map(|(pstate, current, min, max)| {
                json!({
                    "pstate": pstate_label(*pstate),
                    "min_uv": min.0,
                    "current_uv": current.0,
                    "max_uv": max.0,
                })
            })
            .collect(),
    )
}

fn pstate_label(pstate: PState) -> &'static str {
    <PState as ConvertEnum>::to_str(&pstate)
}

/// Format an NVML violation-status `reference_time` (a Unix epoch microsecond
/// stamp marking when the driver's cumulative counters started) as a UTC
/// wall-clock string. Returns `None` when the stamp is missing/zero.
fn format_reference_time(reference_time_us: u64) -> Option<String> {
    if reference_time_us == 0 {
        return None;
    }
    let nanos = reference_time_us as i128 * 1000;
    let dt = OffsetDateTime::from_unix_timestamp_nanos(nanos).ok()?;
    dt.format(&format_description!(
        "[year]-[month]-[day] [hour]:[minute]:[second] UTC"
    ))
    .ok()
}

fn policy_label(policy: CoolerPolicy) -> &'static str {
    <CoolerPolicy as ConvertEnum>::to_str(&policy)
}

fn vfp_reset_domain_label(domain: VfpResetDomain) -> &'static str {
    match domain {
        VfpResetDomain::All => "all",
        VfpResetDomain::Core => "core",
        VfpResetDomain::Memory => "memory",
    }
}

/// Documented power/TGP sentinel raw values (mW or mA depending on row):
/// 0, the 1_001_000 marker, and the 5_001_000 "unbounded" sentinel. Mirrors
/// nvapi-rs `power_limit_raw_is_sentinel` (the library does not re-export the
/// free function through nvoc-core; every row classification still uses the
/// authoritative `PowerChannelPolicy::{is_current_like,is_unbounded_sentinel,
/// accepts_write_raw}` methods).
fn power_raw_is_sentinel(raw: u32) -> bool {
    matches!(raw, 0 | 1_001_000 | 5_001_000)
}

/// Live/requested readings >= 5_000_000 are sentinel values (GB10 rows 11/12
/// carry 5_000_000 in the control block); mirrors nvapi-rs
/// `power_live_raw_is_sentinel`.
fn power_live_raw_is_sentinel(raw: u32) -> bool {
    power_raw_is_sentinel(raw) || raw >= 5_000_000
}

/// Per-rail NVAPI PowerMonitor summary shared by `get-status` (compact
/// summary only) and `get-power-rails` (full detail + legend).
struct PowerRailsSummary {
    rails_w: Option<Value>,
    sum_w: f64,
    detail: Vec<Value>,
    legend: Value,
    sum_note: Option<String>,
    low_draw_note: Option<String>,
}

fn power_rails_confidence_legend() -> Value {
    json!({
        "measured": "plain key; included in power_rails_sum_w",
        "inferred": "~ suffix; disambiguated from shared offset; included in sum",
        "ambiguous": "? suffix; excluded from sum (shared full-board offset)",
        "unavailable": "omitted",
    })
}

fn summarize_power_rails(rails: &Value, draw_w: Option<f64>) -> Option<PowerRailsSummary> {
    let rail_array = rails.as_array()?;
    let mut rail_map = serde_json::Map::new();
    let mut detail = Vec::new();
    let mut sum_w = 0.0f64;
    for r in rail_array {
        let name = r
            .get("rail_name")
            .and_then(|v| v.as_str())
            .unwrap_or("UNNAMED");
        let mw = r.get("pwr_mw").and_then(Value::as_u64).unwrap_or(0);
        let watts = mw as f64 / 1000.0;
        let confidence_value = r.get("confidence").cloned().unwrap_or(Value::Null);
        let confidence_name = confidence_value
            .as_str()
            .map(str::to_string)
            .or_else(|| {
                confidence_value
                    .get("bits")
                    .and_then(Value::as_u64)
                    .map(|b| format!("bits {b}"))
            })
            .unwrap_or_else(|| confidence_value.to_string());
        let confidence_key = confidence_name.to_ascii_lowercase();
        let contributes = matches!(confidence_key.as_str(), "measured" | "inferred") && mw != 0;
        if contributes {
            sum_w += watts;
        }
        if mw != 0 {
            let key = match confidence_key.as_str() {
                "measured" => name.to_string(),
                "inferred" => format!("{name}~"),
                _ => format!("{name}?"),
            };
            rail_map.insert(key, json!(watts));
        }
        let mut detail_obj = r.as_object().cloned().unwrap_or_default();
        detail_obj.insert("watts".to_string(), json!(watts));
        detail_obj.insert("contributes_to_total".to_string(), json!(contributes));
        detail_obj.insert("confidence_name".to_string(), json!(confidence_name));
        detail.push(Value::Object(detail_obj));
    }
    let mut sum_note = None;
    let mut low_draw_note = None;
    if let Some(draw_w) = draw_w
        && draw_w > 0.0
        && sum_w > draw_w * 1.5
    {
        if draw_w >= 10.0 {
            sum_note = Some(format!(
                "sum of contributing rails {sum_w:.3} W exceeds NVML power_draw_w \
                 {draw_w:.3} W by more than 50% — treat the per-rail split with \
                 caution"
            ));
        } else {
            low_draw_note = Some(format!(
                "sum of contributing rails {sum_w:.3} W exceeds NVML power_draw_w \
                 {draw_w:.3} W at low idle draw (<10 W); per-rail telemetry is \
                 not a reliable board-power sum at idle — mismatch flag suppressed"
            ));
        }
    }
    Some(PowerRailsSummary {
        rails_w: (!rail_map.is_empty()).then_some(Value::Object(rail_map)),
        sum_w,
        detail,
        legend: power_rails_confidence_legend(),
        sum_note,
        low_draw_note,
    })
}

/// Machine JSON for a TgpWattRangeInfo: policy_index is null when unknown
/// (never usize::MAX), with provenance fields always present.
fn tgp_range_json(range: &nvoc_core::TgpWattRangeInfo) -> Value {
    json!({
        "policy_index": if range.policy_index_known {
            json!(range.policy_index)
        } else {
            Value::Null
        },
        "policy_index_known": range.policy_index_known,
        "policy_index_source": range.policy_index_source,
        "raw_row_offset": range.raw_row_offset,
        "min_watt": range.min_watt,
        "default_watt": range.default_watt,
        "max_watt": range.max_watt,
        "unbounded": range.unbounded,
    })
}

/// Compact OCP summary entry for `get-pwr-cur-info`'s top-level
/// `nvvdd_ocp`/`msvdd_ocp` fields. Uses the same sentinel taxonomy as
/// [`power_channel_policy_row`]: raw driver values stay under `*_raw`, while
/// sentinel values (`0`/`1_001_000`/`5_001_000`) never masquerade as
/// `5001.0 A`/`5001000 mA` limits. `*_mA`/`*_A` become null for sentinels.
#[allow(clippy::too_many_arguments)]
fn power_ocp_summary_row(
    index: u32,
    policy_id: u32,
    subtype: u32,
    default_raw: u32,
    max_raw: u32,
    is_current_like: bool,
    is_zeroed: bool,
    is_unbounded_sentinel: bool,
    accepts_write_1000: bool,
) -> Value {
    let default_sentinel = power_raw_is_sentinel(default_raw);
    let max_sentinel = power_raw_is_sentinel(max_raw);
    let default_ma = (!default_sentinel).then_some(default_raw);
    let max_ma = (!max_sentinel).then_some(max_raw);
    let default_a = default_ma.map(|raw| raw as f64 / 1000.0);
    let max_a = max_ma.map(|raw| raw as f64 / 1000.0);
    let unbounded = is_unbounded_sentinel || (max_sentinel && !is_zeroed);
    let unit = if is_current_like { "A" } else { "W" };
    let unit_kind = if is_current_like { "current" } else { "power" };
    let display = if is_zeroed {
        format!("zeroed row (not instantiated): default {default_raw} raw / max {max_raw} raw")
    } else if is_unbounded_sentinel {
        format!(
            "unbounded sentinel (no real limit): default {default_raw} raw (sentinel) / \
             max {max_raw} raw (sentinel/unbounded)"
        )
    } else {
        format!(
            "default {:.3} {unit} / max {:.3} {unit}",
            default_raw as f64 / 1000.0,
            max_raw as f64 / 1000.0
        )
    };
    let write_rule = if is_zeroed {
        "zeroed_uninstantiated_row"
    } else if is_current_like {
        "current_like_ocp_envelope_1000_5001000_mA"
    } else if is_unbounded_sentinel {
        "unbounded_sentinel_row"
    } else {
        "power_row_nonzero_nonmax_driver_window_clamped"
    };
    json!({
        "index": index,
        "identity": format!("({policy_id},{subtype})"),
        "unit": unit,
        "unit_kind": unit_kind,
        "is_current_like": is_current_like,
        "is_zeroed": is_zeroed,
        "is_unbounded_sentinel": is_unbounded_sentinel,
        "unbounded": unbounded,
        "default_raw": default_raw,
        "max_raw": max_raw,
        "default_mA": default_ma,
        "max_mA": max_ma,
        "default_A": default_a,
        "max_A": max_a,
        "default_is_sentinel": default_sentinel,
        "max_is_sentinel": max_sentinel,
        "accepts_write_raw_1000": accepts_write_1000,
        "write_rule": write_rule,
        "display": display,
    })
}

/// Render one PowerChannels policy row using the nvapi-rs
/// `PowerChannelPolicy` classifications (passed in as booleans so this view is
/// pure and testable without constructing the foreign type):
/// - unit kind follows `is_current_like()` (current rails are mA/A, power rows
///   mW/W);
/// - zeroed/uninstantiated rows (`is_zeroed()`) are annotated as
///   `zeroed_uninstantiated_row` before sentinel/nonzero window rules;
/// - `is_unbounded_sentinel()` and the max sentinel are annotated instead of
///   rendering 5001 W as a real limit;
/// - a live current reading >= 5_000_000 is annotated as a live sentinel rather
///   than rendered as 5000 W;
/// - duplicates with the same `(policy_id, subtype)` stay distinguished by the
///   unique info-table `index`, and only the row resolved by the TGP range is
///   marked as the resolved TGP target.
#[allow(clippy::too_many_arguments)]
fn power_channel_policy_row(
    index: u32,
    policy_id: u32,
    subtype: u32,
    min_raw: u32,
    default_raw: u32,
    max_raw: u32,
    current_raw: Option<u32>,
    is_current_like: bool,
    is_zeroed: bool,
    is_unbounded_sentinel: bool,
    is_board_power: bool,
    is_ocp_current: bool,
    accepts_write_1000: bool,
    nvvdd_match: bool,
    msvdd_match: bool,
    is_resolved_tgp_target: bool,
) -> Value {
    let zeroed = is_zeroed || (min_raw == 0 && default_raw == 0 && max_raw == 0);
    let min_zero_sentinel = min_raw == 0;
    let min_marker = min_raw == 1;
    let min_sentinel = power_raw_is_sentinel(min_raw) || min_marker;
    let default_sentinel = power_raw_is_sentinel(default_raw);
    let max_sentinel = power_raw_is_sentinel(max_raw);
    let current_sentinel = current_raw.is_some_and(power_live_raw_is_sentinel);
    let current_outside_window = current_raw.is_some_and(|v| {
        !power_live_raw_is_sentinel(v)
            && ((max_raw != 0 && !max_sentinel && v > max_raw)
                || (!power_raw_is_sentinel(min_raw) && min_raw != 0 && v < min_raw))
    });
    let unbounded = is_unbounded_sentinel || (max_sentinel && !zeroed);
    let role = if zeroed {
        "zeroed (not instantiated)"
    } else if is_unbounded_sentinel {
        "unbounded sentinel (no real limit)"
    } else if is_board_power {
        if is_resolved_tgp_target {
            "board-power/TGP (resolved TGP target)"
        } else {
            "board-power/TGP"
        }
    } else if is_resolved_tgp_target {
        "TGP candidate (resolved TGP target)"
    } else if is_current_like {
        if nvvdd_match {
            "nvvdd-ocp"
        } else if msvdd_match {
            "msvdd-ocp"
        } else if is_ocp_current {
            "ocp-current"
        } else {
            "current rail (current-like)"
        }
    } else if is_ocp_current {
        "ocp-current"
    } else {
        "power rail"
    };
    let unit_kind = if is_current_like { "current" } else { "power" };
    let unit = if is_current_like { "A" } else { "W" };
    let raw_to_big = |raw: u32| raw as f64 / 1000.0;
    let min_segment = if min_marker && is_current_like {
        format!("min {min_raw} raw (current-channel marker)")
    } else if power_raw_is_sentinel(min_raw) {
        format!("min {min_raw} raw (sentinel/no floor)")
    } else {
        format!("{:.3} {unit} min", raw_to_big(min_raw))
    };
    let default_segment = if default_sentinel {
        format!("default {default_raw} raw (sentinel)")
    } else {
        format!("{:.3} {unit} default", raw_to_big(default_raw))
    };
    let max_segment = if max_sentinel {
        format!("max {max_raw} raw (sentinel/unbounded)")
    } else {
        format!("{:.3} {unit} max", raw_to_big(max_raw))
    };
    let mut parts = vec![min_segment, default_segment];
    if let Some(raw) = current_raw {
        parts.push(if power_live_raw_is_sentinel(raw) {
            format!("current {raw} raw (live sentinel)")
        } else {
            format!("{:.3} {unit} current", raw_to_big(raw))
        });
    }
    parts.push(max_segment);
    let mut display = parts.join(" / ");
    if zeroed {
        display = format!("zeroed row (not instantiated): {display}");
    } else if is_unbounded_sentinel {
        display = format!("unbounded sentinel (no real limit): {display}");
    }
    let write_rule = if zeroed {
        "zeroed_uninstantiated_row"
    } else if is_current_like {
        "current_like_ocp_envelope_1000_5001000_mA"
    } else if is_unbounded_sentinel {
        "unbounded_sentinel_row"
    } else {
        "power_row_nonzero_nonmax_driver_window_clamped"
    };
    let min_value = (!min_sentinel).then(|| raw_to_big(min_raw));
    let default_value = (!default_sentinel).then(|| raw_to_big(default_raw));
    let max_value = (!max_sentinel).then(|| raw_to_big(max_raw));
    let current_value = current_raw
        .filter(|&raw| !power_live_raw_is_sentinel(raw))
        .map(raw_to_big);
    json!({
        "index": index,
        "policy_id": policy_id,
        "subtype": subtype,
        "role": role,
        "unit_kind": unit_kind,
        "unit": unit,
        "is_board_power": is_board_power,
        "is_ocp_current": is_ocp_current,
        "is_current_like": is_current_like,
        "is_zeroed": zeroed,
        "is_unbounded_sentinel": is_unbounded_sentinel,
        "unbounded": unbounded,
        "min_raw": min_raw,
        "default_raw": default_raw,
        "max_raw": max_raw,
        "current_raw": current_raw,
        "min_value": min_value,
        "default_value": default_value,
        "max_value": max_value,
        "current_value": current_value,
        "min_is_sentinel": power_raw_is_sentinel(min_raw),
        "min_is_zero_sentinel": min_zero_sentinel,
        "min_is_current_marker": min_marker,
        "default_is_sentinel": default_sentinel,
        "max_is_sentinel": max_sentinel,
        "current_is_sentinel": current_sentinel,
        "current_outside_window": current_outside_window,
        "is_resolved_tgp_target": is_resolved_tgp_target,
        "accepts_write_raw_1000": accepts_write_1000,
        "write_rule": write_rule,
        "display": display,
    })
}

/// Build one `get-temp-limit --nvapi` target-temp policy entry. The private
/// VBIOS range is reported raw (on GB10 slot 0: min 0 / default 99 / max 99);
/// `min_c == 0` is an unconstrained/unknown floor rather than a measured
/// temperature limit, so attach an explicit `range_note` instead of leaving
/// the raw zero unexplained.
fn target_temp_policy_entry_json(
    p: &nvoc_core::TargetTempPolicy,
    is_wall: bool,
) -> serde_json::Value {
    let name = if is_wall {
        format!("{} (TargetTemp)", p.policy_index)
    } else {
        format!("{}", p.policy_index)
    };
    let mut entry = json!({
        "name": name,
        "policy_index": p.policy_index,
        "celsius": p.celsius,
    });
    if let Some(obj) = entry.as_object_mut() {
        if let Some(mn) = p.min {
            obj.insert("min_c".into(), json!(mn));
        }
        if let Some(def) = p.default {
            obj.insert("default_c".into(), json!(def));
        }
        if let Some(mx) = p.max {
            obj.insert("max_c".into(), json!(mx));
        }
        if p.min.is_some_and(|mn| mn == 0.0) {
            obj.insert(
                "range_note".into(),
                json!(
                    "min_c=0 is the raw private target-temp policy range floor \
                     (0 = unconstrained/unknown lower bound), not a measured temperature limit"
                ),
            );
        }
    }
    entry
}

/// D-Notifier table is considered populated only when at least one D2..D5
/// slot carries a real (non-null) cap. GB10's unpopulated private tail reads
/// zeros/sentinels (filtered to None by nvapi-rs), so active D1 alone is not
/// evidence of a usable mobile D-Notifier table.
fn dnotifier_table_populated(levels: &[nvoc_core::DNotifierLevel]) -> bool {
    levels.iter().any(|l| l.watts.is_some())
}

/// Render the D1..D5 table. When the table is unpopulated (`supported:false`)
/// every per-level `active` is null, matching the top-level `active:null` —
/// GB10's private tail carries a raw D1 active code with all D2..D5 caps
/// absent, and reporting `levels[0].active:true` there would fabricate a
/// usable D-Notifier state.
fn dnotifier_levels_json(
    levels: &[nvoc_core::DNotifierLevel],
    active: Option<u8>,
    populated: bool,
) -> Vec<serde_json::Value> {
    levels
        .iter()
        .map(|l| {
            json!({
                "level": format!("D{}", l.level),
                "watts": l.watts,
                "active": if populated {
                    json!(active == Some(l.level))
                } else {
                    Value::Null
                },
            })
        })
        .collect()
}

/// CLI-side voltage offset bound mirroring nvapi-rs `set_volt_rail_slot`'s
/// ±1 V magnitude cap (and the documented 50-series +175 mV ceiling context).
/// Absolute targets use `--target` and are not bound by this helper.
#[allow(non_snake_case)]
fn validate_volt_rail_offset_uV(value_uV: i32) -> CliResult<i32> {
    if value_uV.unsigned_abs() > 1_000_000 {
        return Err(CliError::new(format!(
            "voltage offset {value_uV} uV exceeds the ±1,000,000 uV (±1 V) library cap \
             (documented 50-series ceiling is +175 mV)"
        )));
    }
    Ok(value_uV)
}

/// Derive a stable clock-domain label for a get-settings vfp_locks entry from
/// its PerfLimitId name (the driver does not echo clock_id on GET; it reads as
/// the seed default Graphics, so the raw field carries no signal).
fn lock_domain_from_limit(limit_name: &str) -> &'static str {
    match limit_name {
        "Memory" | "MemoryLowerbound" => "memory",
        "Gpu" | "GpuLowerbound" | "PstateSelectLower" | "PstateSelectUpper" => "graphics",
        "Voltage" => "voltage",
        _ => "unknown",
    }
}

fn annotate_settings_vfp_lock_domains(value: &mut Value) {
    let Some(locks) = value.get_mut("vfp_locks").and_then(Value::as_object_mut) else {
        return;
    };
    for (key, entry) in locks.iter_mut() {
        let limit_name = entry
            .get("limit")
            .and_then(Value::as_str)
            .unwrap_or(key.as_str())
            .to_string();
        let domain = lock_domain_from_limit(&limit_name);
        if let Some(obj) = entry.as_object_mut() {
            let raw_clock = obj.get("clock").cloned();
            if let Some(raw) = raw_clock {
                obj.insert("clock_raw_driver_field".into(), raw);
            }
            obj.insert("clock".into(), json!(domain));
            obj.insert("clock_source".into(), json!("derived_from_limit_id"));
        }
    }
}

/// Normalize a GPU UUID to NVML's canonical `GPU-...` form so get-uuid,
/// get-gpu-list, get-info, and NVML-backed identity agree.
fn normalize_gpu_uuid(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with("GPU-") {
        trimmed.to_string()
    } else {
        format!("GPU-{trimmed}")
    }
}

/// Best-effort Linux sysfs PCI attributes for the target: (irq, current link
/// width). Used on read-only info/status paths to replace NVAPI fields that
/// are silently defaulted on Linux (GetIRQ NULL -> irq 0;
/// GetCurrentPCIEDownstreamWidth 0 on an integrated SoC while sysfs reports
/// the real link width).
#[cfg(target_os = "linux")]
fn linux_sysfs_pci_attrs(target: &nvoc_core::GpuTarget<'_>) -> (Option<u32>, Option<u32>) {
    let Ok(nvml) = target.nvml() else {
        return (None, None);
    };
    let Ok(count) = nvml.device_count() else {
        return (None, None);
    };
    let mut addr = None;
    for i in 0..count {
        let Ok(dev) = nvml.device_by_index(i) else {
            continue;
        };
        let Ok(pci) = dev.pci_info() else {
            continue;
        };
        let candidate = nvoc_core::PciAddress {
            domain: pci.domain,
            bus: pci.bus,
            device: pci.device,
            function: 0,
        };
        if nvoc_core::GpuId::from_pci_address(candidate) == target.id {
            addr = Some(candidate);
            break;
        }
    }
    let Some(pci) = addr else {
        return (None, None);
    };
    let base = format!("/sys/bus/pci/devices/{pci}");
    let irq = std::fs::read_to_string(format!("{base}/irq"))
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok());
    let link_width = std::fs::read_to_string(format!("{base}/current_link_width"))
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .filter(|&w| w > 0);
    (irq, link_width)
}

#[cfg(not(target_os = "linux"))]
fn linux_sysfs_pci_attrs(_target: &nvoc_core::GpuTarget<'_>) -> (Option<u32>, Option<u32>) {
    (None, None)
}

/// True when an NVAPI error indicates the interface/implementation is absent
/// rather than a generic per-address read failure (the DLL collapses RM -19
/// and unmapped defaults to -1, so a failure is not provably NACK).
fn error_is_nvapi_unavailable(err: &nvoc_core::Error) -> bool {
    let text = err.to_string();
    [
        "NVAPI_NO_IMPLEMENTATION",
        "NVAPI_NOT_SUPPORTED",
        "NVAPI_LIBRARY_NOT_FOUND",
        "NVAPI_API_NOT_INITIALIZED",
    ]
    .iter()
    .any(|needle| text.contains(needle))
}

/// Parse the PCI vendor/device IDs out of a Windows device instance path such
/// as `PCI\VEN_10DE&DEV_1F02&SUBSYS_...&BUS_01&DEV_00&FUNC_0\...`.
#[cfg_attr(not(windows), allow(dead_code))]
fn parse_instance_pci_ids(instance_id: &str) -> Option<(u16, u16)> {
    let upper = instance_id.to_ascii_uppercase();
    let ven_pos = upper.find("VEN_")?;
    let ven_hex = upper.get(ven_pos + 4..ven_pos + 8)?;
    let vendor = u16::from_str_radix(ven_hex, 16).ok()?;
    let dev_pos = upper.get(ven_pos + 8..)?.find("DEV_")? + ven_pos + 8;
    let dev_hex = upper.get(dev_pos + 4..dev_pos + 8)?;
    let device = u16::from_str_radix(dev_hex, 16).ok()?;
    Some((vendor, device))
}

/// 621.40 `GetVbiosStatusString` treats its first argument as a VBIOS status
/// enum; a GPU handle hits the default branch and returns `"Unexpected value "`.
/// Recognize the exact trailing-space sentinel (and bare variant) without
/// normalizing legitimate enum strings such as `"OK "`.
fn vbios_status_string_is_sentinel(s: &str) -> bool {
    s.trim_end() == "Unexpected value"
}

/// Validate an external VBIOS image's legacy PCI identity against the
/// enumerated display adapter. Returns `Ok(None)` on match, `Ok(Some(note))`
/// when an explicit `--force` overrides a mismatch, and an error otherwise.
#[cfg_attr(not(windows), allow(dead_code))]
fn validate_vbios_image_adapter_identity(
    image_vendor: u16,
    image_device: u16,
    instance_id: &str,
    force: bool,
) -> Result<Option<String>, String> {
    let Some((adapter_vendor, adapter_device)) = parse_instance_pci_ids(instance_id) else {
        return if force {
            Ok(Some(format!(
                "PCI identity check skipped/forced: could not parse adapter PCI IDs from {instance_id:?}"
            )))
        } else {
            Err(format!(
                "could not parse adapter PCI IDs from device instance path {instance_id:?}; \
                 refusing to write without --force"
            ))
        };
    };
    if image_vendor == adapter_vendor && image_device == adapter_device {
        Ok(None)
    } else if force {
        Ok(Some(format!(
            "PCI identity mismatch overridden by --force: image {:04x}:{:04x} != adapter {:04x}:{:04x}",
            image_vendor, image_device, adapter_vendor, adapter_device
        )))
    } else {
        Err(format!(
            "image PCI device {:04x}:{:04x} does not match the enumerated NVIDIA adapter {:04x}:{:04x} ({instance_id}); refusing to write — pass --force only if you intentionally target a different board",
            image_vendor, image_device, adapter_vendor, adapter_device
        ))
    }
}

/// Validate an EDID payload for set-edid: 128/256-byte block(s), fixed header,
/// and a zero additive checksum per 128-byte block. Returns the byte length.
fn validate_edid_bytes(bytes: &[u8]) -> Result<usize, String> {
    if bytes.is_empty() {
        return Err("EDID payload is empty".to_string());
    }
    if !bytes.len().is_multiple_of(128) || bytes.len() > 256 {
        return Err(format!(
            "EDID payload length {} is invalid: expected 128 or 256 bytes (whole 128-byte blocks; 256 is the NVAPI NV_EDID buffer limit)",
            bytes.len()
        ));
    }
    if bytes.len() < 8 || bytes[..8] != [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00] {
        return Err("EDID header must start with 00 FF FF FF FF FF FF 00".to_string());
    }
    for (block, chunk) in bytes.chunks_exact(128).enumerate() {
        let sum = chunk.iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
        if sum != 0 {
            return Err(format!(
                "EDID block {block} additive checksum invalid (byte sum {sum:#04x}, expected 0x00)"
            ));
        }
    }
    Ok(bytes.len())
}

/// Decide the target-temp policy slot to write and whether it is exposed.
/// Returns `(slot, note)`; errors when automatic discovery yields a slot that
/// is not in the exposed policy table (unless exactly one slot is exposed, in
/// which case that sole exposed slot is selected).
fn resolve_target_temp_slot(
    requested: Option<usize>,
    discovered: Option<usize>,
    exposed: &[usize],
) -> Result<(usize, Option<String>), String> {
    if let Some(idx) = requested {
        let note = (!exposed.is_empty() && !exposed.contains(&idx)).then(|| {
            format!(
                "explicit --policy-index {idx} is not in the driver-exposed target-temp slots {exposed:?}"
            )
        });
        return Ok((idx, note));
    }
    if let Some(idx) = discovered {
        if exposed.is_empty() || exposed.contains(&idx) {
            return Ok((idx, None));
        }
        if exposed.len() == 1 {
            return Ok((
                exposed[0],
                Some(format!(
                    "auto-discovered slot {idx} is not exposed; selecting the sole exposed slot {}",
                    exposed[0]
                )),
            ));
        }
        return Err(format!(
            "auto-discovered target-temp slot {idx} is not in the driver-exposed slots {exposed:?}; pass --policy-index explicitly"
        ));
    }
    if exposed.len() == 1 {
        return Ok((
            exposed[0],
            Some(format!(
                "driver exposes no auto-discovered target-temp index; selecting the sole exposed slot {}",
                exposed[0]
            )),
        ));
    }
    Err(
        "driver exposes no target-temperature policy slot; pass --policy-index explicitly"
            .to_string(),
    )
}

/// Validated wrapper around `parse_edid_hex` for set-edid.
fn parse_edid_hex_validated(raw: &str) -> CliResult<Vec<u8>> {
    let bytes = parse_edid_hex(raw)?;
    validate_edid_bytes(&bytes).map_err(CliError::new)?;
    Ok(bytes)
}

fn summarize_errors(execution: &Execution) -> String {
    execution
        .results
        .iter()
        .filter_map(|result| result.error.as_ref())
        .cloned()
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
mod tests {
    /// The no-arg `get-private-freq-domain-status` path must translate
    /// GET_CONTROL record bits into the MEASURE_FREQ universe. Feeding record
    /// bits straight through requested Hotclk/Pclk0/Pclk1 (record 7/8/9) and
    /// stalled RM on a T10.
    #[test]
    fn record_bits_map_to_measure_domains() {
        assert_eq!(
            nvoc_core::clk_domain_record_bit_to_measure_domain(0),
            Some(0)
        ); // Gpc
        assert_eq!(
            nvoc_core::clk_domain_record_bit_to_measure_domain(1),
            Some(1)
        ); // Xbar
        assert_eq!(
            nvoc_core::clk_domain_record_bit_to_measure_domain(2),
            Some(4)
        ); // Mem → M
        assert_eq!(
            nvoc_core::clk_domain_record_bit_to_measure_domain(3),
            Some(2)
        ); // Sys
        assert_eq!(
            nvoc_core::clk_domain_record_bit_to_measure_domain(4),
            Some(3)
        ); // Hub
        assert_eq!(
            nvoc_core::clk_domain_record_bit_to_measure_domain(7),
            Some(6)
        ); // Disp
        assert_eq!(
            nvoc_core::clk_domain_record_bit_to_measure_domain(9),
            Some(5)
        ); // Host
        for bit in [5, 6, 8, 10, 21, 31] {
            assert_eq!(
                nvoc_core::clk_domain_record_bit_to_measure_domain(bit),
                None,
                "bit {bit}"
            );
        }
    }

    /// 双 bank 对照：一致 → identical:true（不展开）；footers 差异 →
    /// identical:false 且 differences 指名 bank0/bank1 两侧（对照模式）。
    #[test]
    fn dual_bank_report_compare_mode() {
        use nvoc_core::vbios::legacy::{VpFooter, VpGeneration, VpTable};
        let bank = |half: u16| VpTable {
            generation: VpGeneration::TuringPlus,
            header_offset: 0,
            ladder_offset: 0,
            profiles: vec![],
            entries: vec![],
            footers: vec![VpFooter {
                id: 0x0f,
                offset: 0,
                mem_x2_raw: 0x4000 | half,
                mem_half_raw: half,
            }],
            mem_clock_raw: 0x4000 | half,
        };
        let identical = dual_bank_report(&[bank(2002), bank(2002)]).unwrap();
        assert_eq!(identical.get("identical"), Some(&json!(true)));
        assert!(identical.get("differences").is_none());
        let diff = dual_bank_report(&[bank(2002), bank(2500)]).unwrap();
        assert_eq!(diff.get("identical"), Some(&json!(false)));
        let diffs = diff.get("differences").and_then(Value::as_array).unwrap();
        assert_eq!(diffs.len(), 2, "footers + mem_clock_mhz diverge: {diffs:?}");
        assert_eq!(
            diffs[0].get("field").and_then(Value::as_str),
            Some("footers")
        );
    }

    use super::*;

    /// set-pwr-cur-limit value grammar: the plain number is the channel's big
    /// unit (A on OCP rows, W on the board-power row) ×1000 = raw; a `ma`/
    /// `mw` suffix (case-insensitive) is the raw driver integer; negatives/
    /// NaN are rejected.
    #[test]
    fn power_channel_value_grammar() {
        assert_eq!(parse_power_channel_value("240").unwrap(), 240_000);
        assert_eq!(parse_power_channel_value("0.5").unwrap(), 500);
        assert_eq!(parse_power_channel_value("240000ma").unwrap(), 240_000);
        assert_eq!(parse_power_channel_value(" 125000ma ").unwrap(), 125_000);
        assert_eq!(parse_power_channel_value("140000mA").unwrap(), 140_000);
        assert_eq!(parse_power_channel_value("175mw").unwrap(), 175);
        assert_eq!(parse_power_channel_value("250 MW").unwrap(), 250);
        assert!(parse_power_channel_value("-5").is_err());
        assert!(parse_power_channel_value("abc").is_err());
        assert!(parse_power_channel_value("nan").is_err());
        assert!(parse_power_channel_value("inf").is_err());
    }

    /// Profile commands fan out per GPU (the store is keyed per GPU
    /// identity); only the package commands deviate — import runs once,
    /// export aggregates into one file.
    #[test]
    fn profile_multi_gpu_modes() {
        for command in [
            Command::ProfileSave,
            Command::ProfileApply,
            Command::ProfileList,
            Command::ProfileShow,
            Command::ProfileDiff,
            Command::ProfileDelete,
            Command::ProfileRename,
            Command::ProfileCopy,
            Command::ProfileCaptureStock,
            Command::ProfileRestoreLast,
        ] {
            assert_eq!(multi_gpu_mode(command), MultiGpuMode::PerGpu);
        }
        assert_eq!(multi_gpu_mode(Command::ProfileImport), MultiGpuMode::Once);
        assert_eq!(
            multi_gpu_mode(Command::ProfileExport),
            MultiGpuMode::Aggregate
        );
        assert_eq!(multi_gpu_mode(Command::GetStatus), MultiGpuMode::PerGpu);
    }

    /// Mode-0 control VALUE is signed (i32 kHz, stored two's complement):
    /// -100000 kHz ×2 Pascal axis must render -100.0 MHz, not the
    /// u32/2000 = +2147383.648 wrap seen in the 2026-09-30 P100 incident.
    #[test]
    fn mode0_offset_effect_is_signed_on_pascal_axis() {
        let written = (-200000_i32) as u32;
        assert!((mode0_offset_effect_mhz(written, 2000.0) + 100.0).abs() < 1e-9);
        // the pre-fix signature, for contrast
        assert!((written as f64 / 2000.0 - 2_147_383.648).abs() < 0.001);
        assert!((mode0_offset_effect_mhz(200_000, 2000.0) - 100.0).abs() < 1e-9);
        assert_eq!(mode0_offset_effect_mhz(0, 2000.0), 0.0);
        // non-Pascal axis divides by 1000
        assert!((mode0_offset_effect_mhz((-50_000_i32) as u32, 1000.0) + 50.0).abs() < 1e-9);
    }

    /// `get-vbios -i <file>` 离线模式：不触碰 GPU 发现/NvAPI，直接产出与
    /// 在线路径同形的解码结果（机会性真文件；GP104 Pascal dump）。
    #[test]
    fn get_vbios_file_mode_offline_decodes() {
        let path = "../reverse/gp104-1070.rom";
        let Ok(_) = std::fs::read(path) else {
            eprintln!("skip: {path} not present");
            return;
        };
        let mut invocation = Invocation {
            backend: crate::BackendChoice::Auto,
            output: crate::OutputFormat::Human,
            no_color: true,
            nvml_path: None,
            nvapi_path: None,
            gpu_specs: vec![],
            command: Some(Command::GetVbios),
            positionals: vec![],
            options: Default::default(),
        };
        invocation
            .options
            .insert("input".to_string(), vec![path.to_string()]);
        invocation
            .options
            .insert("verbose".to_string(), vec!["true".to_string()]);

        let execution = execute(&invocation).expect("file mode executes");
        assert_eq!(execution.backend, "file");
        assert!(!execution.has_errors());
        let output = execution.results[0].output.as_ref().expect("output");
        assert_eq!(
            output.get("source").and_then(Value::as_str),
            Some("vbios-vp-ladder")
        );
        assert_eq!(
            output.get("generation").and_then(Value::as_str),
            Some("Pascal")
        );
        // min power (GPU-Z Minimum 90 W) present in offline path too
        let power = output.get("power").and_then(Value::as_array).unwrap();
        assert_eq!(power[0].get("min_watt").and_then(Value::as_f64), Some(90.0));
    }

    /// Maxwell ROM：无 VP 表时 detail 解码回落到 Boost 2.0 阶梯（顶层 points
    /// 带电压），并保留全部共享 detail 节 —— 旧 --maxwell-vftable-decode 的
    /// 输出成为本路径的子集（机会性真文件）。
    #[test]
    fn get_vbios_file_mode_maxwell_falls_back_to_boost_ladder() {
        let path = "../reverse/Palit.GTX980.4096.141009.rom";
        let Ok(_) = std::fs::read(path) else {
            eprintln!("skip: {path} not present");
            return;
        };
        let mut invocation = Invocation {
            backend: crate::BackendChoice::Auto,
            output: crate::OutputFormat::Human,
            no_color: true,
            nvml_path: None,
            nvapi_path: None,
            gpu_specs: vec![],
            command: Some(Command::GetVbios),
            positionals: vec![],
            options: Default::default(),
        };
        invocation
            .options
            .insert("input".to_string(), vec![path.to_string()]);
        invocation
            .options
            .insert("verbose".to_string(), vec!["true".to_string()]);

        let execution = execute(&invocation).expect("file mode executes");
        assert!(!execution.has_errors());
        let output = execution.results[0].output.as_ref().expect("output");
        assert_eq!(
            output.get("source").and_then(Value::as_str),
            Some("vbios-boost-ladder")
        );
        assert_eq!(
            output.get("generation").and_then(Value::as_str),
            Some("pre-pascal")
        );
        // ladder points carry resolved voltage (the old maxwell-vftable shape)
        let points = output.get("points").and_then(Value::as_array).unwrap();
        assert!(!points.is_empty());
        assert!(points[0].get("voltage_uv").and_then(Value::as_u64).unwrap() > 0);
        // shared detail sections ride along
        assert!(output.get("power").is_some());
        assert!(output.get("memory").is_some());
        assert!(output.get("identity").is_some());
    }

    /// `-i` + `--out` 组合必须报错（--out 属于在线读取路径）。
    #[test]
    fn get_vbios_file_mode_rejects_out() {
        let mut invocation = Invocation {
            backend: crate::BackendChoice::Auto,
            output: crate::OutputFormat::Human,
            no_color: true,
            nvml_path: None,
            nvapi_path: None,
            gpu_specs: vec![],
            command: Some(Command::GetVbios),
            positionals: vec![],
            options: Default::default(),
        };
        invocation
            .options
            .insert("input".to_string(), vec!["whatever.rom".to_string()]);
        invocation
            .options
            .insert("out".to_string(), vec!["copy.rom".to_string()]);
        let err = execute(&invocation).expect_err("--out must conflict with -i");
        assert!(err.to_string().contains("--out"));
    }

    #[test]
    fn vfe_commands_parse() {
        // get-vfe-tables: no args
        let inv = parse_args(["get-vfe-tables"]).unwrap();
        assert_eq!(inv.command, Some(Command::GetVfeTables));
        // set-vfe-var: index/dword/value, hex accepted
        let inv = parse_args(["set-vfe-var", "5", "1", "0x3D0900"]).unwrap();
        assert_eq!(inv.command, Some(Command::SetVfeVarEntry));
        assert_eq!(inv.positionals, ["5", "1", "0x3D0900"]);
        // arity: missing value refused
        assert!(parse_args(["set-vfe-var", "5", "1"]).is_err());
    }

    #[test]
    fn commands_listed_in_lexicographic_order() {
        let names: Vec<&str> = all_commands().map(|c| c.name()).collect();
        let mut sorted = names.clone();
        sorted.sort();
        assert_eq!(
            names, sorted,
            "command_specs() must stay sorted by CLI name"
        );
        assert_eq!(names.len(), command_specs().len(), "duplicate table rows");
    }

    /// Compile-time exhaustiveness guard: a new Command variant fails to
    /// compile here until it is listed, and `table_covers_every_variant`
    /// then rejects it until it also has a command_specs() row.
    #[cfg(test)]
    fn require_every_variant_listed(command: Command) {
        match command {
            Command::List
            | Command::Doctor
            | Command::NvapiAudit
            | Command::GetGpuList
            | Command::GetDisplayList
            | Command::GetInfo
            | Command::GetUuid
            | Command::GetStatus
            | Command::GetSettings
            | Command::GetPublicVftable
            | Command::SyncVfpMemoryPstate
            | Command::GetPstateGlobalFreqOffset
            | Command::GetPstateFreqRange
            | Command::GetPstates20Private
            | Command::GetSupportedLegacyApplicationFreq
            | Command::GetFanInfo
            | Command::GetFanCurve
            | Command::GetFanPolicyInfo
            | Command::SetFanCurve
            | Command::ResetFanCurveCmd
            | Command::SetFanstopStatus
            | Command::GetTempLimit
            | Command::GetLegacyTempSensor
            | Command::GetPowerMode
            | Command::GetPowerRails
            | Command::SetPowerMode
            | Command::GetThrottleReasons
            | Command::GetPublicPowerLimit
            | Command::GetPublicTempLimit
            | Command::GetLegacyGpcRailVoltRange
            | Command::GetLegacyGpcRailOvervoltLimit
            | Command::GetPublicGpcRailVoltBoost
            | Command::GetAutoboostStatus
            | Command::GetAutoboostSupport
            | Command::GetEdid
            | Command::SetPstateGlobalFreqOffset
            | Command::SetSubdomainFreqRatio
            | Command::ResetSubdomainFreqRatio
            | Command::SetPstates20PrivateDelta
            | Command::SetOverclockedPstates
            | Command::SetPublicTgpPercent
            | Command::SetPpabStatus
            | Command::ResetPowerLimit
            | Command::GetDNotifier
            | Command::SetDNotifier
            | Command::GetPowerCeiling
            | Command::GetPwrCurInfo
            | Command::GetPowerCommand
            | Command::GetPowerControl
            | Command::GetBoostLocks
            | Command::GetThermalChannels
            | Command::ResetThermalInputs
            | Command::SetThermalInput
            | Command::SetPwrCurLimit
            | Command::SetPowerCommand
            | Command::SetPowerControl
            | Command::GetTopRelsRatio
            | Command::SetTopRelsRatio
            | Command::GetVfeTables
            | Command::SetVfeVarEntry
            | Command::GetVoltRailInfo
            | Command::SetVoltRailLimit
            | Command::ResetVoltRailLimit
            | Command::GetCoreVoltageControl
            | Command::SetCoreVoltageControl
            | Command::GetPmgrArbiter
            | Command::SetPmgrArbiter
            | Command::GetRatedTdp
            | Command::GetRmInfo
            | Command::GetPrivateFreqDomainInfo
            | Command::GetPrivateFreqDomainStatus
            | Command::SetPrivateFreqDomainGlobalOffset
            | Command::SetGpuClock
            | Command::ResetGpuClock
            | Command::SetPrivateVftablePointOffset
            | Command::SetPrivateVftableRangeOffset
            | Command::GetPrivateVftable
            | Command::SetPrivatePermanentPstateLockUser
            | Command::GetTempSim
            | Command::SetTempSim
            | Command::ResetTempSim
            | Command::SetPrivateTargetTempLimit
            | Command::SetTempLimit
            | Command::SetFanSpeed
            | Command::SetFreqLock
            | Command::SetGpcVoltLock
            | Command::OemOcScanner
            | Command::SetPrivateForcedPstateLockUser
            | Command::ResetPrivateForcedPstateLockUser
            | Command::RestartDisplayDriver
            | Command::SetBatteryBoost2Status
            | Command::SetWhisperMode2Status
            | Command::SetPublicVftablePointOffset
            | Command::SetPublicVftableRangeOffset
            | Command::SetPstateLockViaMemRange
            | Command::GetPStateLock
            | Command::GetLockStatus
            | Command::GetPerfPolicies
            | Command::GetFramerateLimit
            | Command::SetFramerateLimit
            | Command::GetI2c
            | Command::SetI2c
            | Command::SetPstateRangeLock
            | Command::SetPStateLock
            | Command::ResetPStateLock
            | Command::SetLegacyApplicationFreqLock
            | Command::SetLegacyGpcRailOvervoltLimit
            | Command::SetOvervoltUv
            | Command::SetPublicGpcRailVoltBoost
            | Command::SetAutoboostStatus
            | Command::ResetAutoboostStatus
            | Command::SetAutoboostSupport
            | Command::SetEdid
            | Command::SetEccConfiguration
            | Command::ClearEdid
            | Command::SetLegacyFreq
            | Command::ResetLegacyApplicationFreqLock
            | Command::ResetFreqLock
            | Command::ResetFanSpeed
            | Command::ResetPublicVftableOffset
            | Command::ResetPublicVftableGpcLock
            | Command::ResetPrivateVftableOffset
            | Command::ResetPrivateFreqDomainGlobalOffset
            | Command::ResetPublicTgpPercent
            | Command::ResetTempLimit
            | Command::ResetLegacyGpcRailOvervoltLimit
            | Command::ResetPstateGlobalFreqOffset
            | Command::GetVbios
            | Command::DiffVbios
            | Command::GetVbiosOverride
            | Command::SetVbiosOverride
            | Command::ResetVbiosOverride
            | Command::ResetPublicGpcRailVoltBoost
            | Command::ProfileCaptureStock
            | Command::ProfileSave
            | Command::ProfileList
            | Command::ProfileShow
            | Command::ProfileDiff
            | Command::ProfileApply
            | Command::ProfileRestoreLast
            | Command::ProfileRename
            | Command::ProfileCopy
            | Command::ProfileDelete
            | Command::ProfileExport
            | Command::ProfileImport
            | Command::SetVbiosPayload
            | Command::ResetVbiosPayload
            | Command::GetVbiosPayloadStatus
            | Command::BuildVbiosModule => {}
        }
    }

    #[test]
    fn table_covers_every_variant() {
        let table: std::collections::BTreeSet<&str> =
            command_specs().iter().map(|(_, spec)| spec.name).collect();
        for command in command_specs().iter().map(|(command, _)| *command) {
            require_every_variant_listed(command);
            let spec = command.spec();
            assert!(
                !spec.name.is_empty(),
                "{command:?} resolved to an empty spec"
            );
            assert!(
                table.contains(spec.name),
                "{} missing from the table",
                spec.name
            );
        }
        // Every grouped listing must know its family.
        for command in all_commands() {
            let _ = command.spec().group.key();
        }
    }

    #[test]
    fn every_command_builds_a_clap_subcommand() {
        // Building each subcommand registers its allowed options through
        // command_specific_arg; an unregistered option name panics there.
        for command in all_commands() {
            clap_subcommand(command);
        }
    }

    #[test]
    fn list_command_renders_grouped_help() {
        let rendered = render_root_help();
        assert!(rendered.contains("Commands:"));
        assert!(rendered.contains("Power / TGP"));
        assert!(rendered.contains("get-public-power-limit"));
        assert!(rendered.contains("V/F curve tables"));
        // the list meta command itself stays out of the listing
        assert!(!rendered.contains("    list\n"));

        let filtered = render_grouped_commands(Some(Group::Fan));
        assert!(filtered.contains("get-fan-info"));
        assert!(filtered.contains("reset-fan-speed"));
        assert!(!filtered.contains("get-public-power-limit"));
    }

    #[test]
    fn list_group_filter_rejects_unknown_groups() {
        // group validity is checked at execution time, not parse time
        let invocation = parse_args(["list", "nosuchgroup"]).unwrap();
        assert_eq!(invocation.command, Some(Command::List));
        assert!(render_list_invocation(&invocation).is_err());

        let invocation = parse_args(["list", "thermal"]).unwrap();
        assert_eq!(invocation.command, Some(Command::List));
        assert_eq!(invocation.positionals, vec!["thermal"]);
        assert!(render_list_invocation(&invocation).is_ok());
    }

    #[test]
    fn parses_named_args_before_and_after_function() {
        let invocation = parse_args([
            "--domain",
            "memory",
            "get-public-vftable",
            "--gpu",
            "0",
            "--output=json",
            "--indexed",
        ])
        .unwrap();

        assert_eq!(invocation.command, Some(Command::GetPublicVftable));
        assert_eq!(invocation.output, OutputFormat::Json);
        assert_eq!(invocation.gpu_specs, vec!["0"]);
        assert_eq!(option_one(&invocation, "domain"), Some("memory"));
        assert!(option_bool(&invocation, "indexed", false).unwrap());
    }

    #[test]
    fn parses_negative_positional_after_function() {
        let invocation = parse_args(["set-pstate-global-freq-offset", "-100", "--nvml"]).unwrap();
        assert_eq!(invocation.command, Some(Command::SetPstateGlobalFreqOffset));
        assert_eq!(invocation.backend, BackendChoice::Nvml);
        assert_eq!(invocation.positionals, vec!["-100"]);
    }

    #[test]
    fn parses_command_specific_named_args_before_function() {
        let invocation = parse_args(["--fan", "1", "set-fan-speed", "65"]).unwrap();
        assert_eq!(invocation.command, Some(Command::SetFanSpeed));
        assert_eq!(invocation.positionals, vec!["65"]);
        assert_eq!(option_one(&invocation, "fan"), Some("1"));
    }

    #[test]
    fn parses_new_getter_commands() {
        let invocation = parse_args(["get-display-list", "--all"]).unwrap();
        assert_eq!(invocation.command, Some(Command::GetDisplayList));
        assert!(option_bool(&invocation, "all", false).unwrap());

        let invocation =
            parse_args(["get-legacy-gpc-rail-overvolt-limit", "--pstate", "P2"]).unwrap();
        assert_eq!(
            invocation.command,
            Some(Command::GetLegacyGpcRailOvervoltLimit)
        );
        assert_eq!(option_one(&invocation, "pstate"), Some("P2"));

        let invocation = parse_args(["get-autoboost-support", "auto-boost"]).unwrap();
        assert_eq!(invocation.command, Some(Command::GetAutoboostSupport));
        assert_eq!(invocation.positionals, vec!["auto-boost"]);

        let invocation = parse_args(["get-edid", "0x00010001"]).unwrap();
        assert_eq!(invocation.command, Some(Command::GetEdid));
        assert_eq!(invocation.positionals, vec!["0x00010001"]);

        let invocation = parse_args(["set-edid", "0x00010001", "00FFFFFF"]).unwrap();
        assert_eq!(invocation.command, Some(Command::SetEdid));
        assert_eq!(invocation.positionals, vec!["0x00010001", "00FFFFFF"]);

        let invocation = parse_args(["clear-edid", "0x00010001"]).unwrap();
        assert_eq!(invocation.command, Some(Command::ClearEdid));
        assert_eq!(invocation.positionals, vec!["0x00010001"]);
    }

    #[test]
    fn command_help_names_positionals_and_lists_finite_values() {
        let help = parse_args(["get-autoboost-support", "--help"])
            .unwrap_err()
            .to_string();
        assert!(help.contains("<API>"));
        assert!(help.contains("[possible values: app-clocks, auto-boost]"));
        assert!(!help.contains("[ARGS]"));

        let help = parse_args(["set-autoboost-support", "--help"])
            .unwrap_err()
            .to_string();
        assert!(help.contains("<API> <STATE>"));
        assert!(help.contains("[possible values: app-clocks, auto-boost]"));
        assert!(help.contains("[possible values: open, restricted]"));

        let help = parse_args(["set-autoboost-status", "--help"])
            .unwrap_err()
            .to_string();
        assert!(help.contains("<ENABLED>"));
        assert!(help.contains("[possible values: on, off]"));
    }

    #[test]
    fn finite_positionals_keep_existing_aliases() {
        let invocation =
            parse_args(["set-autoboost-support", "application-clocks", "restricted"]).unwrap();
        assert_eq!(
            invocation.positionals,
            vec!["application-clocks", "restricted"]
        );

        let invocation = parse_args(["set-autoboost-status", "yes"]).unwrap();
        assert_eq!(invocation.positionals, vec!["yes"]);

        let invocation = parse_args(["set-ppab-status", "on"]).unwrap();
        assert_eq!(invocation.command, Some(Command::SetPpabStatus));
        assert_eq!(invocation.positionals, vec!["on"]);

        let invocation = parse_args(["set-pstate-lock-via-mem-range", "0", "p2"]).unwrap();
        assert_eq!(invocation.positionals, vec!["0", "p2"]);
    }

    #[test]
    fn rejects_backend_conflict() {
        let err = parse_args(["--nvapi", "--nvml", "get-gpu-list"])
            .unwrap_err()
            .to_string();
        assert!(err.contains("conflicts"));
    }

    #[test]
    fn vbios_discovery_includes_nvml_on_linux() {
        // get-vbios advertises NVAPI only (Windows reads the image through
        // NvAPI_GPU_GetVbiosImage), but the Linux handler resolves the BDF
        // through the NVML minor number. Discovery must therefore initialize
        // NVML on Linux, otherwise `target.nvml()` reports a bogus
        // "has no NVML backend" before the sysfs lane is ever reached.
        assert_eq!(Command::GetVbios.adapters(), &[BackendAdapter::Nvapi]);
        #[cfg(target_os = "linux")]
        assert_eq!(
            discovery_backend_set(Command::GetVbios, BackendAdapter::Nvapi),
            BackendSet::Both
        );
        #[cfg(not(target_os = "linux"))]
        assert_eq!(
            discovery_backend_set(Command::GetVbios, BackendAdapter::Nvapi),
            BackendSet::Nvapi
        );
    }

    #[test]
    fn temperature_thresholds_supports_both_backends() {
        // get-temp-thresholds advertises BOTH backends; auto prefers NVML
        // routing (the classic Shutdown/Slowdown/... table stays primary) but
        // the auto dispatch merges the NVAPI views into the same readout.
        assert!(
            Command::GetTempLimit
                .adapters()
                .contains(&BackendAdapter::Nvapi)
        );
        assert!(
            Command::GetTempLimit
                .adapters()
                .contains(&BackendAdapter::Nvml)
        );
        assert_eq!(
            Command::GetTempLimit.auto_preferred_backend(),
            BackendAdapter::Nvml
        );
        // Explicit --nvapi parses and routes to the nvapi backend (legacy flat
        // target-temp array); --nvml keeps the legacy flat NVML array.
        let invocation = parse_args(["get-temp-limit", "--nvapi"]).unwrap();
        assert_eq!(invocation.command, Some(Command::GetTempLimit));
        assert_eq!(invocation.backend, BackendChoice::Nvapi);
        let invocation = parse_args(["get-temp-limit", "--nvml"]).unwrap();
        assert_eq!(invocation.backend, BackendChoice::Nvml);
        // No flag parses to auto (NVML routing + merged NVAPI sections).
        let invocation = parse_args(["get-temp-limit"]).unwrap();
        assert_eq!(invocation.backend, BackendChoice::Auto);
    }

    #[test]
    fn rejects_option_not_valid_for_command() {
        let err = parse_args(["get-public-power-limit", "--domain", "memory"])
            .unwrap_err()
            .to_string();
        assert!(err.contains("--domain"));
    }

    #[test]
    fn command_help_only_lists_supported_named_args() {
        let get_info_help = parse_args(["get-info", "--help"]).unwrap_err().to_string();
        assert!(!get_info_help.contains("--fan"));
        assert!(!get_info_help.contains("--domain"));

        let set_fan_help = parse_args(["set-fan-speed", "--help"])
            .unwrap_err()
            .to_string();
        assert!(set_fan_help.contains("--fan"));
        assert!(set_fan_help.contains("--policy"));
        assert!(!set_fan_help.contains("--domain"));

        let reset_fan_help = parse_args(["reset-fan-speed", "--help"])
            .unwrap_err()
            .to_string();
        assert!(reset_fan_help.contains("--fan"));
        assert!(!reset_fan_help.contains("--policy"));
    }

    #[test]
    fn rejects_command_specific_named_args_on_other_commands() {
        let err = parse_args(["--fan", "1", "get-info"])
            .unwrap_err()
            .to_string();
        assert!(err.contains("--fan"));

        let err = parse_args(["--all", "get-info"]).unwrap_err().to_string();
        assert!(err.contains("--all"));
    }

    #[test]
    fn reset_fan_rejects_ignored_policy_and_nvapi_specific_fan() {
        let err = parse_args(["reset-fan-speed", "--policy", "manual"])
            .unwrap_err()
            .to_string();
        assert!(err.contains("--policy"));

        let err = parse_args(["--fan", "1", "reset-fan-speed"])
            .unwrap_err()
            .to_string();
        assert!(err.contains("requires --nvml"));

        let invocation = parse_args(["--nvml", "--fan", "1", "reset-fan-speed"]).unwrap();
        assert_eq!(invocation.backend, BackendChoice::Nvml);
        assert_eq!(option_one(&invocation, "fan"), Some("1"));
    }

    #[test]
    fn parses_units() {
        assert_eq!(parse_i32_unit("-125MHz", "mhz", "mhz").unwrap(), -125);
        assert_eq!(parse_u32_unit("350W", "w", "watt").unwrap(), 350);
        assert_eq!(parse_u32_unit("350watts", "w", "watt").unwrap(), 350);
        assert_eq!(parse_u32_unit("90%", "%", "percent").unwrap(), 90);
        assert_eq!(parse_u32_unit("90percent", "%", "percent").unwrap(), 90);
        assert_eq!(parse_i32_unit("83celsius", "c", "celsius").unwrap(), 83);
        assert_eq!(mhz_to_khz_i32(150).unwrap(), 150_000);
        assert_eq!(mhz_to_khz_u32(150).unwrap(), 150_000);
        assert!(mhz_to_khz_u32(u32::MAX).is_err());
        assert_eq!(bytes_to_upper_hex(&[0x00, 0xab, 0xff]), "00ABFF");
        assert_eq!(parse_display_id("0x00010001").unwrap(), 0x00010001);
        assert_eq!(parse_display_id("00010001").unwrap(), 0x00010001);
        assert_eq!(parse_edid_hex("00abFF").unwrap(), vec![0x00, 0xab, 0xff]);
        assert!(parse_display_id("display-1").is_err());
        assert!(parse_edid_hex("ABC").is_err());
        assert!(parse_edid_hex("00GG").is_err());
    }

    #[test]
    fn parses_volt_rail_target_mv_as_f64() {
        // One decimal mV is allowed (2.5 mV rail step on 10/20-series).
        assert_eq!(parse_mv_f64("1082.5").unwrap(), 1082.5);
        assert_eq!(parse_mv_f64("1085").unwrap(), 1085.0);
        // Unit suffixes are accepted (mirrors parse_*_unit).
        assert_eq!(parse_mv_f64("1082.5mV").unwrap(), 1082.5);
        assert_eq!(parse_mv_f64("1082.5millivolts").unwrap(), 1082.5);
        assert!(parse_mv_f64("abc").is_err());
    }

    #[test]
    fn set_volt_rail_target_floors_decimal_mv_to_uv() {
        // The command path converts the f64 mV to i32 µV (rounds to nearest µV).
        // Exercise the same parse+convert the dispatcher runs, without needing
        // a live GPU.
        let mv = parse_mv_f64("1082.5").unwrap();
        let uv = i32::try_from((mv * 1000.0).round() as i64).unwrap();
        assert_eq!(uv, 1_082_500);
        let mv = parse_mv_f64("1085").unwrap();
        let uv = i32::try_from((mv * 1000.0).round() as i64).unwrap();
        assert_eq!(uv, 1_085_000);
    }

    #[test]
    fn parse_edid_interprets_real_u2790b_block() {
        // Real EDID dumped via `nvoc-cli get-edid 0x80061086` (U2790B 4K monitor).
        let hex = "00FFFFFFFFFFFF0005E39027B91401001F1D0103803C22782A67A1A5554DA2270E5054BFEF00D1C0B30095008180814081C0010101014DD000A0F0703E803020350055502100001AA36600A0F0701F803020350055502100001A000000FC005532373930420A202020202020000000FD0017501EA03C000A20202020202001DC020333F14C9004031F1301125D5E5F606123090707830100006D030C001000387820006001020367D85DC401788003E30F000C565E00A0A0A029503020350055502100001E023A801871382D40582C450055502100001E011D007251D01E206E28550055502100001E4D6C80A070703E8030203A0055502100001A000000004E";
        let edid = parse_edid_hex(hex).unwrap();
        let fields = parse_edid(&edid);

        let lookup = |key: &str| -> String {
            fields
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str().unwrap_or("").to_string())
                .unwrap_or_default()
        };

        assert_eq!(lookup("Manufacturer"), "AOC");
        assert_eq!(lookup("Model Name"), "U2790B");
        assert_eq!(lookup("Input Signal"), "Digital");
        assert_eq!(
            lookup("Range Limits"),
            "23~80 Hz (V) | 30~160 kHz (H) | Max 600 MHz"
        );
        // Header is parsed (non-empty), and invalid input yields nothing.
        assert!(!fields.is_empty());
        assert!(parse_edid(&[0u8; 64]).is_empty());
        assert!(parse_edid(&[0xFFu8; 128]).is_empty());
    }

    #[test]
    fn parses_domain_aliases() {
        assert_eq!(parse_domain("core").unwrap(), ClockDomain::Graphics);
        assert_eq!(parse_domain("mem").unwrap(), ClockDomain::Memory);
    }

    #[test]
    fn command_backend_support_is_explicit() {
        assert!(
            Command::SetTempLimit
                .adapters()
                .contains(&BackendAdapter::Nvapi)
        );
        assert!(
            Command::SetTempLimit
                .adapters()
                .contains(&BackendAdapter::Nvml)
        );
        assert_eq!(Command::SetPwrCurLimit.adapters(), &BOTH_BACKENDS);
        assert_eq!(Command::SetPublicTgpPercent.adapters(), &NVAPI_ONLY);
        assert_eq!(Command::GetDisplayList.adapters(), &NVAPI_ONLY);
        assert_eq!(Command::GetAutoboostStatus.adapters(), &NVML_ONLY);
        assert_eq!(Command::GetAutoboostSupport.adapters(), &NVML_ONLY);
        assert_eq!(Command::GetEdid.adapters(), &NVAPI_ONLY);
        assert_eq!(Command::SetEdid.adapters(), &NVAPI_ONLY);
        assert_eq!(Command::ClearEdid.adapters(), &NVAPI_ONLY);
        assert_eq!(Command::GetPwrCurInfo.adapters(), &NVAPI_ONLY);
        assert_eq!(Command::GetPowerCommand.adapters(), &NVAPI_ONLY);
        assert_eq!(Command::SetPowerCommand.adapters(), &NVAPI_ONLY);
    }

    #[test]
    fn power_command_commands_parse() {
        // Renamed read command: get-power-channels is gone.
        let invocation = parse_args(["get-pwr-cur-info"]).unwrap();
        assert_eq!(invocation.command, Some(Command::GetPwrCurInfo));
        assert!(parse_args(["get-power-channels"]).is_err());

        // ExtendedLimits power-command lease read: channel + selector options.
        let invocation = parse_args([
            "get-power-command",
            "--channel",
            "0",
            "--command",
            "observed",
        ])
        .unwrap();
        assert_eq!(invocation.command, Some(Command::GetPowerCommand));
        assert_eq!(option_one(&invocation, "channel"), Some("0"));
        assert_eq!(option_one(&invocation, "command"), Some("observed"));
        // Defaults + validation live in the dispatch helpers.
        assert_eq!(
            parse_power_command_channel(&parse_args(["get-power-command"]).unwrap()).unwrap(),
            0
        );
        assert!(
            parse_power_command_channel(
                &parse_args(["get-power-command", "--channel", "32"]).unwrap()
            )
            .is_err()
        );
        assert_eq!(parse_power_command_selector("observed").unwrap(), 0xF8);
        assert_eq!(parse_power_command_selector("REQUEST").unwrap(), 0xFE);
        assert_eq!(parse_power_command_selector("0xfe").unwrap(), 0xFE);
        assert!(parse_power_command_selector("0xAA").is_err());

        // Write form takes one VALUE positional.
        let invocation = parse_args(["set-power-command", "100", "--command", "request"]).unwrap();
        assert_eq!(invocation.command, Some(Command::SetPowerCommand));
        assert_eq!(invocation.positionals, vec!["100"]);
        assert_eq!(option_one(&invocation, "command"), Some("request"));
        assert!(!invocation.options.contains_key("force"));
        assert!(parse_args(["set-power-command"]).is_err());
        // --force is a flag (no value), collected as "true".
        let invocation = parse_args(["set-power-command", "100000", "--force"]).unwrap();
        assert_eq!(
            invocation.options.get("force").map(Vec::as_slice),
            Some(&["true".to_string()][..])
        );
    }

    #[test]
    fn get_i2c_options_parse_without_flag_downcast_panic() {
        // Regression: `--ddc` is a SetTrue flag; before it joined the flag
        // list in collect_named_options, the value branch downcast it to
        // String and panicked the parser.
        let invocation = parse_args([
            "get-i2c",
            "--ddc",
            "--address",
            "0x49",
            "--register",
            "0x00,0x01",
            "--len",
            "4",
            "--speed",
            "100",
            "--port",
            "2",
        ])
        .expect("parse get-i2c");
        let tx = parse_i2c_options(&invocation).expect("i2c options");
        assert!(tx.port_is_ddc);
        assert_eq!(tx.address, 0x49);
        assert_eq!(tx.register, vec![0x00, 0x01]);
        assert_eq!(tx.length, 4);
        assert_eq!(tx.speed_khz, 100);
        assert_eq!(tx.port, Some(2));
    }

    #[test]
    fn vbios_safety_options_parse() {
        let invocation = parse_args([
            "set-vbios-override",
            "--mode",
            "patch",
            "--power-max-w",
            "200",
            "--auto-apply",
        ])
        .unwrap();
        assert!(invocation.options.contains_key("auto-apply"));
        assert!(!invocation.options.contains_key("failsafe"));
        let invocation = parse_args([
            "set-vbios-override",
            "--mode",
            "patch",
            "--power-max-w",
            "200",
            "--failsafe",
            "30",
        ])
        .unwrap();
        assert_eq!(
            invocation.options.get("failsafe").and_then(|v| v.first()),
            Some(&"30".to_string())
        );
        let invocation =
            parse_args(["set-vbios-override", "--mode", "file", "--failsafe"]).unwrap();
        assert_eq!(
            invocation.options.get("failsafe").and_then(|v| v.first()),
            Some(&"15".to_string())
        );
    }

    #[test]
    fn vbios_dry_run_and_diff_options_parse() {
        let invocation = parse_args([
            "set-vbios-override",
            "--mode",
            "file",
            "--vp-ladder-max",
            "1610",
            "--dry-run",
            "--out",
            "expected.rom",
        ])
        .unwrap();
        assert!(invocation.options.contains_key("dry-run"));
        assert_eq!(
            invocation.options.get("out").and_then(|v| v.first()),
            Some(&"expected.rom".to_string())
        );
        let invocation =
            parse_args(["diff-vbios", "stock.rom", "vbios.bin", "--max-runs", "32"]).unwrap();
        assert_eq!(invocation.command, Some(Command::DiffVbios));
        assert_eq!(invocation.positionals, vec!["stock.rom", "vbios.bin"]);
        assert_eq!(
            invocation.options.get("max-runs").and_then(|v| v.first()),
            Some(&"32".to_string())
        );
    }

    #[test]
    fn set_vbios_override_vp_ladder_option_parses() {
        let invocation = parse_args([
            "set-vbios-override",
            "--mode",
            "patch",
            "--vp-ladder-max",
            "1600",
        ])
        .unwrap();
        assert_eq!(invocation.command, Some(Command::SetVbiosOverride));
        assert_eq!(
            invocation
                .options
                .get("vp-ladder-max")
                .and_then(|v| v.first()),
            Some(&"1600".to_string())
        );
        let invocation = parse_args([
            "set-vbios-override",
            "--mode",
            "patch",
            "--vp-p0",
            "1700,1650,1600",
        ])
        .unwrap();
        assert_eq!(
            invocation.options.get("vp-p0").and_then(|v| v.first()),
            Some(&"1700,1650,1600".to_string())
        );
    }

    #[test]
    fn set_vbios_override_power_policy_options_parse() {
        let invocation = parse_args([
            "set-vbios-override",
            "--mode",
            "patch",
            "--power-max-w",
            "350",
            "--power-default",
            "350",
            "--power-min-w",
            "100",
            "--power-policy",
            "2:100,150,350",
        ])
        .unwrap();
        assert_eq!(
            invocation
                .options
                .get("power-max-w")
                .and_then(|v| v.first()),
            Some(&"350".to_string())
        );
        assert_eq!(
            invocation
                .options
                .get("power-default")
                .and_then(|v| v.first()),
            Some(&"350".to_string())
        );
        assert_eq!(
            invocation
                .options
                .get("power-min-w")
                .and_then(|v| v.first()),
            Some(&"100".to_string())
        );
        assert_eq!(
            invocation
                .options
                .get("power-policy")
                .and_then(|v| v.first()),
            Some(&"2:100,150,350".to_string())
        );
    }

    #[test]
    fn factory_flag_and_profile_specs_parse() {
        assert_eq!(parse_factory_flag("clocks:1:0").unwrap(), (true, 1, 0));
        assert_eq!(parse_factory_flag("offsets:0:0x01").unwrap(), (false, 0, 1));
        assert!(parse_factory_flag("fans:0:1").is_err());
        assert!(parse_factory_flag("clocks:0").is_err());
        assert!(parse_factory_flag("clocks:0:1:2").is_err());
        assert!(parse_factory_flag("clocks:0:256").is_err());

        let (id, limits) = parse_profile_limits("0x07:700,650,600", "--vp-profile").unwrap();
        assert_eq!(id, 0x07);
        assert_eq!(limits, [700.0, 650.0, 600.0]);
        let (id, limits) = parse_profile_limits("14:1800", "--pascal-profile").unwrap();
        assert_eq!(id, 0x0E);
        assert_eq!(limits, [1800.0; 3]);
        let (_, limits) = parse_profile_limits("0x0f:1700,1600", "--vp-profile").unwrap();
        assert_eq!(limits, [1700.0, 1600.0, 1600.0]);
        assert!(parse_profile_limits("0x07", "--vp-profile").is_err());
        assert!(parse_profile_limits("0x07:1,2,3,4", "--vp-profile").is_err());
        assert!(parse_profile_limits("0x107:1", "--vp-profile").is_err());
    }

    #[test]
    fn power_policy_spec_parses_and_skips_fields() {
        let over = parse_power_policy_override("2:100,150,350").unwrap();
        assert_eq!(over.row, 2);
        assert_eq!(over.minimum, Some(100.0));
        assert_eq!(over.default, Some(150.0));
        assert_eq!(over.maximum, Some(350.0));
        let over = parse_power_policy_override("13:,,216").unwrap();
        assert_eq!(over.row, 13);
        assert!(over.minimum.is_none());
        assert!(over.default.is_none());
        assert_eq!(over.maximum, Some(216.0));
        assert!(parse_power_policy_override("2:100,150").is_err());
        assert!(parse_power_policy_override("2:-,-,-").is_err());
        assert!(parse_power_policy_override("2:-100,0,0").is_err());
    }

    #[test]
    fn set_vbios_override_vf_offset_range_option_parses() {
        let invocation = parse_args([
            "set-vbios-override",
            "--mode",
            "patch",
            "--vf-offset-range=-300,300",
            "--vf-domain",
            "0",
        ])
        .unwrap();
        assert_eq!(invocation.command, Some(Command::SetVbiosOverride));
        assert_eq!(
            invocation
                .options
                .get("vf-offset-range")
                .and_then(|v| v.first()),
            Some(&"-300,300".to_string())
        );
        assert_eq!(
            invocation.options.get("vf-domain").and_then(|v| v.first()),
            Some(&"0".to_string())
        );
        // --overwrite / --append 必须真正接线（曾只有 Arg 定义、不在
        // CommandSpec.options 里，clap 报 unexpected argument）。
        let invocation = parse_args([
            "set-vbios-override",
            "--mode",
            "patch",
            "--vf-offset-range=-500,500",
            "--overwrite",
        ])
        .unwrap();
        assert!(invocation.options.contains_key("overwrite"));
        let invocation = parse_args([
            "set-vbios-override",
            "--mode",
            "patch",
            "--vf-offset-range=-500,500",
            "--append",
        ])
        .unwrap();
        assert!(invocation.options.contains_key("append"));
    }

    #[test]
    fn vf_offset_range_spec_only_checks_i16_domain() {
        assert_eq!(parse_vf_offset_range("-300,300").unwrap(), (-300, 300));
        // round（不是截断）；不施加任何数值安全 clamp。
        assert_eq!(parse_vf_offset_range(" -12.6 , 12.4 ").unwrap(), (-13, 12));
        assert_eq!(
            parse_vf_offset_range("-32768,32767").unwrap(),
            (i16::MIN, i16::MAX)
        );
        assert!(parse_vf_offset_range("300,-300").is_err());
        assert!(parse_vf_offset_range("0").is_err());
        assert!(parse_vf_offset_range("-32769,0").is_err());
        assert!(parse_vf_offset_range("0,40000").is_err());
    }

    #[test]
    fn vbios_surface_patch_mhz_decodes_each_source() {
        // factory clock/offset：raw 是 kHz。
        assert_eq!(
            vbios_surface_patch_mhz("factory-clock", 1_650_000),
            Some(1650.0)
        );
        assert_eq!(
            vbios_surface_patch_mhz("factory-offset", -45_000),
            Some(-45.0)
        );
        // Pascal profile raw = MHz/2；Turing+ profile raw = MHz/4。
        assert_eq!(vbios_surface_patch_mhz("pascal-p0", 955), Some(1910.0));
        assert_eq!(vbios_surface_patch_mhz("vp-p0", 525), Some(2100.0));
        assert_eq!(vbios_surface_patch_mhz("vp-p0", 397), Some(1588.0));
        // Pascal ladder 定点；Turing+ ladder 双 14-bit 副本。
        assert_eq!(vbios_surface_patch_mhz("pascal-ladder", 32768), Some(1.0));
        let vp_raw = 2250 | (2250 << 14);
        assert_eq!(vbios_surface_patch_mhz("vp-ladder", vp_raw), Some(2250.0));
    }

    #[test]
    fn linux_vbios_payload_options_parse() {
        // 四命令全部可解析 + bool 旗标进 contains_key（死代码防线，同
        // auto-apply 教训）。
        let invocation = parse_args([
            "set-vbios-payload",
            "--device",
            "0000:03:00.0",
            "--power-max-w",
            "175",
            "--thermal-temps",
            "0:95,95,95",
            "--mode",
            "hot",
            "--yes",
            "--auto-apply",
        ])
        .unwrap();
        assert_eq!(invocation.command, Some(Command::SetVbiosPayload));
        assert!(invocation.options.contains_key("yes"));
        assert!(invocation.options.contains_key("auto-apply"));
        assert!(invocation.options.contains_key("device"));
        assert_eq!(
            invocation.options.get("mode").and_then(|v| v.first()),
            Some(&"hot".to_string())
        );
        let invocation = parse_args(["set-vbios-payload", "--mode", "hot", "--dry-run"]).unwrap();
        assert!(invocation.options.contains_key("dry-run"));
        // MHz -> kHz: the patch functions store kHz; help and the Windows lane
        // use MHz (the raw-value form was a 1000x unit bug).
        let invocation = parse_args([
            "set-vbios-payload",
            "--factory-clock",
            "1:1650",
            "--factory-offset",
            "1:-45",
        ])
        .unwrap();
        let set = parse_linux_patch_set(&invocation).unwrap();
        assert_eq!(set.factory_clock_khz, vec![(1, 1_650_000)]);
        assert_eq!(set.factory_offset_khz, vec![(1, -45_000)]);
        // 通用补丁集与 Windows 车道对齐：power policy、factory flag、
        // 任意 VP profile、VP ladder、VF 门都能从 payload 入口解析。
        let invocation = parse_args([
            "set-vbios-payload",
            "--power-min-w",
            "120",
            "--power-default",
            "200",
            "--power-policy",
            "2:100,150,350",
            "--factory-flag",
            "clocks:1:0",
            "--pascal-p0",
            "1900",
            "--pascal-profile",
            "14:1800",
            "--vp-p0",
            "1700",
            "--vp-profile",
            "7:700,650,600",
            "--vp-ladder-max",
            "1710",
            "--vf-offset-range=-300,300",
            "--vf-domain",
            "0",
        ])
        .unwrap();
        let set = parse_linux_patch_set(&invocation).unwrap();
        assert_eq!(set.power_minimum_mw, Some(120_000));
        assert_eq!(set.power_default_mw, Some(200_000));
        let over = set.power_policy_override.expect("power policy");
        assert_eq!(over.row, 2);
        assert_eq!(
            (over.minimum, over.default, over.maximum),
            (Some(100.0), Some(150.0), Some(350.0))
        );
        assert_eq!(set.factory_flags, vec![(true, 1, 0)]);
        assert_eq!(set.pascal_p0_limits, Some([1900.0; 3]));
        assert_eq!(set.pascal_profile_limits, vec![(14, [1800.0; 3])]);
        assert_eq!(set.vp_p0_limits, Some([1700.0; 3]));
        assert_eq!(set.vp_profile_limits, vec![(7, [700.0, 650.0, 600.0])]);
        assert_eq!(set.vp_ladder_mhz, Some(1710.0));
        assert_eq!(set.vf_offset_range, Some((-300, 300)));
        assert_eq!(set.vf_domain, 0);
        let invocation = parse_args([
            "reset-vbios-payload",
            "--device",
            "0000:03:00.0",
            "--mode",
            "none",
        ])
        .unwrap();
        assert_eq!(invocation.command, Some(Command::ResetVbiosPayload));
        assert_eq!(
            invocation.options.get("mode").and_then(|v| v.first()),
            Some(&"none".to_string())
        );
        let invocation = parse_args(["get-vbios-payload-status"]).unwrap();
        assert_eq!(invocation.command, Some(Command::GetVbiosPayloadStatus));
        let invocation = parse_args([
            "build-vbios-module",
            "--source",
            "/tmp/open-gpu-kernel-modules",
            "--jobs",
            "16",
            "--install",
            "--reload",
        ])
        .unwrap();
        assert_eq!(invocation.command, Some(Command::BuildVbiosModule));
        assert!(invocation.options.contains_key("install"));
        assert!(invocation.options.contains_key("reload"));
        assert_eq!(
            invocation.options.get("jobs").and_then(|v| v.first()),
            Some(&"16".to_string())
        );
    }

    #[test]
    fn power_control_parses() {
        let invocation = parse_args(["get-power-control"]).unwrap();
        assert_eq!(invocation.command, Some(Command::GetPowerControl));
        let invocation = parse_args(["set-power-control", "2", "175000"]).unwrap();
        assert_eq!(invocation.command, Some(Command::SetPowerControl));
        assert_eq!(invocation.positionals, ["2", "175000"]);
        assert!(parse_args(["set-power-control", "2"]).is_err());
        assert!(parse_args(["set-power-control"]).is_err());
    }

    #[test]
    fn set_pwr_cur_limit_parses_all_targets() {
        // Merged power/current writer: every target name, and the NVML flag
        // only meaningful for the tgp/board form.
        for target in ["tgp", "board", "nvvdd", "msvdd", "2"] {
            let invocation =
                parse_args(["set-pwr-cur-limit", target, "140"]).expect("target parses");
            assert_eq!(invocation.command, Some(Command::SetPwrCurLimit));
            assert_eq!(invocation.positionals, vec![target, "140"]);
        }
        // --policy-index + --nvml are accepted (tgp/board form).
        let invocation =
            parse_args(["set-pwr-cur-limit", "tgp", "140", "--policy-index", "2"]).unwrap();
        assert_eq!(option_one(&invocation, "policy-index"), Some("2"));
        let invocation = parse_args(["set-pwr-cur-limit", "board", "140", "--nvml"]).unwrap();
        assert_eq!(invocation.backend, BackendChoice::Nvml);
        // --force feeds the pre-Ampere poison-write gate (default = refuse).
        let invocation = parse_args(["set-pwr-cur-limit", "nvvdd", "150", "--force"]).unwrap();
        assert!(invocation.options.contains_key("force"));
        // --slot selects the melonVolt payload dword (0..5); raw passthrough.
        let invocation = parse_args(["set-volt-rail-limit", "0", "12.5", "--slot", "3"]).unwrap();
        assert_eq!(invocation.command, Some(Command::SetVoltRailLimit));
        assert_eq!(option_one(&invocation, "slot"), Some("3"));
        assert!(parse_args(["set-volt-rail-limit", "0", "12.5", "--slot", "6"]).is_err());
        // Slots 4/5 are ordinary payload dwords (historical 4060L/610 crash
        // was a -300 value write, not a slot-index boundary).
        assert!(parse_args(["set-volt-rail-limit", "0", "12.5", "--slot", "4"]).is_ok());
        assert!(parse_args(["set-volt-rail-limit", "0", "12.5", "--slot", "5"]).is_ok());
        assert!(parse_args(["reset-volt-rail-limit", "0", "--slot", "4"]).is_ok());
        assert!(parse_args(["reset-volt-rail-limit", "0", "--slot", "5"]).is_ok());

        // reset command: rail-bit positional + optional --slot (0..5)
        let invocation = parse_args(["reset-volt-rail-limit", "0"]).unwrap();
        assert_eq!(invocation.command, Some(Command::ResetVoltRailLimit));
        assert_eq!(invocation.positionals, vec!["0"]);
        let invocation = parse_args(["reset-volt-rail-limit", "1", "--slot", "3"]).unwrap();
        assert_eq!(option_one(&invocation, "slot"), Some("3"));
        assert!(parse_args(["reset-volt-rail-limit", "1", "--slot", "6"]).is_err());
        assert!(parse_args(["reset-volt-rail-limit"]).is_err());
        // Old names are gone.
        assert!(parse_args(["set-power-limit", "140"]).is_err());
        assert!(parse_args(["set-ocp-limit", "nvvdd", "140"]).is_err());
    }

    #[test]
    fn auto_fallback_is_restricted_to_failed_readonly_targets() {
        assert!(Command::SetFanSpeed.is_mutating());
        assert!(Command::ResetFanSpeed.is_mutating());
        assert!(Command::SetPwrCurLimit.is_mutating());
        assert!(!Command::GetFanInfo.is_mutating());
        assert!(!Command::GetPublicPowerLimit.is_mutating());
        assert!(!Command::GetStatus.is_mutating());
        let set_fan = parse_args(["set-fan-speed", "50"]).unwrap();
        let reset_fan = parse_args(["reset-fan-speed"]).unwrap();
        let get_fan = parse_args(["get-fan-info"]).unwrap();
        assert!(invocation_may_mutate(&set_fan));
        assert!(invocation_may_mutate(&reset_fan));
        assert!(!invocation_may_mutate(&get_fan));
        // OemOcScanner read status actions are read-only; Start/Stop/Revert
        // are mutating.
        let status = parse_args(["oem-oc-scanner", "--status"]).unwrap();
        let start = parse_args(["oem-oc-scanner", "--start"]).unwrap();
        assert!(!invocation_may_mutate(&status));
        assert!(invocation_may_mutate(&start));

        // Failed-target extraction + merge preserves NVAPI successes and
        // replaces only the failed GPU with its NVML fallback row.
        let execution = Execution {
            function: "test",
            command: Command::GetFanInfo,
            backend: "nvapi".to_string(),
            warnings: Vec::new(),
            results: vec![
                TargetResult {
                    gpu_id: Some(1),
                    backend: "nvapi",
                    ok: true,
                    output: Some(json!({"source": "nvapi", "gpu": 1})),
                    error: None,
                },
                TargetResult {
                    gpu_id: Some(2),
                    backend: "nvapi",
                    ok: false,
                    output: None,
                    error: Some("nvapi failed".to_string()),
                },
            ],
        };
        let failed = failed_nvapi_gpu_ids(&execution).expect("identified failures");
        assert_eq!(failed, vec![2]);
        let nvml = Execution {
            function: "test",
            command: Command::GetFanInfo,
            backend: "nvml".to_string(),
            warnings: Vec::new(),
            results: vec![TargetResult {
                gpu_id: Some(2),
                backend: "nvml",
                ok: true,
                output: Some(json!({"source": "nvml", "gpu": 2})),
                error: None,
            }],
        };
        let merged = merge_nvapi_with_nvml_fallback(execution, nvml, &failed, Command::GetFanInfo);
        assert_eq!(merged.backend, "auto");
        assert!(!merged.has_errors());
        assert_eq!(merged.results.len(), 2);
        assert_eq!(merged.results[0].backend, "nvapi");
        assert_eq!(merged.results[1].backend, "nvml");
        assert!(merged.warnings[0].contains("only for those targets"));
    }

    #[test]
    fn nvml_fan_indices_validate_explicit_targets_against_count() {
        assert_eq!(
            resolve_nvml_fan_indices("all", 0).unwrap(),
            Vec::<u32>::new()
        );
        assert_eq!(resolve_nvml_fan_indices("all", 2).unwrap(), vec![0, 1]);
        assert_eq!(resolve_nvml_fan_indices("1", 2).unwrap(), vec![1]);
        let err = resolve_nvml_fan_indices("0", 0).unwrap_err().to_string();
        assert!(
            err.contains("out of range") && err.contains("no controllable fans"),
            "{err}"
        );
        let err = resolve_nvml_fan_indices("2", 2).unwrap_err().to_string();
        assert!(
            err.contains("out of range") && err.contains("2 fan(s)"),
            "{err}"
        );
        assert!(resolve_nvml_fan_indices("-1", 2).is_err());
    }

    #[test]
    fn merged_fan_and_thermal_commands_parse() {
        // set-fan-speed --rpm (merged setter)
        let invocation = parse_args(["set-fan-speed", "--rpm", "1200", "--cooler", "0"]).unwrap();
        assert_eq!(invocation.command, Some(Command::SetFanSpeed));
        assert_eq!(invocation.positionals, vec!["1200"]);
        assert!(option_bool(&invocation, "rpm", false).unwrap());
        assert_eq!(option_one(&invocation, "cooler"), Some("0"));

        // set-whispermode2-status on --mode quiet (merged set-wm2 + set-wm2-mode)
        let invocation = parse_args(["set-whispermode2-status", "--mode", "quiet", "on"]).unwrap();
        assert_eq!(invocation.command, Some(Command::SetWhisperMode2Status));
        assert_eq!(invocation.positionals, vec!["on"]);
        assert_eq!(option_one(&invocation, "mode"), Some("quiet"));
        let invocation = parse_args(["set-whispermode2-status", "off"]).unwrap();
        assert_eq!(invocation.command, Some(Command::SetWhisperMode2Status));
        assert_eq!(option_one(&invocation, "mode"), None);

        // set-fanstop-status (renamed set-fan-stop; fanstop is a proper noun)
        let invocation = parse_args(["set-fanstop-status", "on"]).unwrap();
        assert_eq!(invocation.command, Some(Command::SetFanstopStatus));

        // set-ppab-status / set-batteryboost2-status / set-private-target-temp-limit
        let invocation = parse_args(["set-ppab-status", "on"]).unwrap();
        assert_eq!(invocation.command, Some(Command::SetPpabStatus));
        let invocation = parse_args(["set-batteryboost2-status", "1"]).unwrap();
        assert_eq!(invocation.command, Some(Command::SetBatteryBoost2Status));
        let invocation = parse_args(["set-private-target-temp-limit", "80"]).unwrap();
        assert_eq!(invocation.command, Some(Command::SetPrivateTargetTempLimit));

        // reset-fan-speed --rpm (merged reset; --cooler picks one cooler)
        let invocation =
            parse_args(["reset-fan-speed", "--rpm", "--nvapi", "--cooler", "1"]).unwrap();
        assert_eq!(invocation.command, Some(Command::ResetFanSpeed));
        assert_eq!(invocation.backend, BackendChoice::Nvapi);
        assert!(option_bool(&invocation, "rpm", false).unwrap());
        assert_eq!(option_one(&invocation, "cooler"), Some("1"));

        // default reset-fan-speed keeps the plain reset behavior
        let invocation = parse_args(["reset-fan-speed"]).unwrap();
        assert_eq!(invocation.command, Some(Command::ResetFanSpeed));
        assert!(!option_bool(&invocation, "rpm", false).unwrap());

        // get-public-power-limit (merged old get-power-limit + the power half
        // of get-tdp-temp-limits): dual backend, auto prefers NVML watts,
        // both explicit flags route to their own plane.
        let invocation = parse_args(["get-public-power-limit"]).unwrap();
        assert_eq!(invocation.command, Some(Command::GetPublicPowerLimit));
        assert_eq!(invocation.backend, BackendChoice::Auto);
        assert_eq!(Command::GetPublicPowerLimit.adapters(), &BOTH_BACKENDS);
        assert_eq!(
            Command::GetPublicPowerLimit.auto_preferred_backend(),
            BackendAdapter::Nvml
        );
        let invocation = parse_args(["get-public-power-limit", "--nvapi"]).unwrap();
        assert_eq!(invocation.backend, BackendChoice::Nvapi);
        let invocation = parse_args(["get-public-power-limit", "--nvml"]).unwrap();
        assert_eq!(invocation.backend, BackendChoice::Nvml);
        // the retired name is gone
        assert!(parse_args(["get-power-limit"]).is_err());

        // get-public-temp-limit (temp half of the old get-tdp-temp-limits
        // split) stays NVAPI-only
        let invocation = parse_args(["get-public-temp-limit"]).unwrap();
        assert_eq!(invocation.command, Some(Command::GetPublicTempLimit));
        assert_eq!(Command::GetPublicTempLimit.adapters(), &NVAPI_ONLY);

        // set-temp-limit --domain acoustic (folded set-acoustic-temp-c)
        let invocation =
            parse_args(["set-temp-limit", "--domain", "acoustic", "80", "--nvml"]).unwrap();
        assert_eq!(invocation.command, Some(Command::SetTempLimit));
        assert_eq!(invocation.positionals, vec!["80"]);
        assert_eq!(option_one(&invocation, "domain"), Some("acoustic"));
        // plain set-temp-limit still parses (default gpu domain)
        let invocation = parse_args(["set-temp-limit", "83"]).unwrap();
        assert_eq!(invocation.positionals, vec!["83"]);
        assert_eq!(option_one(&invocation, "domain"), None);
    }

    #[test]
    fn clk_domain_slot_semantic_aliases_parse() {
        // set-private-freq-domain-global-offset --freq ≡ --slot 0 (the
        // default) and --volt ≡ --slot 1 — the flags select the slot so
        // the OFFSET positional gets the right unit parser (MHz vs mV).
        let invocation = parse_args([
            "set-private-freq-domain-global-offset",
            "gpc",
            "+25",
            "--freq",
        ])
        .unwrap();
        assert_eq!(
            invocation.command,
            Some(Command::SetPrivateFreqDomainGlobalOffset)
        );
        assert_eq!(invocation.positionals, vec!["gpc", "+25"]);
        assert!(option_bool(&invocation, "freq", false).unwrap());
        assert!(option_one(&invocation, "volt").is_none());

        let invocation = parse_args([
            "set-private-freq-domain-global-offset",
            "gpc",
            "-12.5",
            "--volt",
        ])
        .unwrap();
        assert_eq!(invocation.positionals, vec!["gpc", "-12.5"]);
        assert!(option_bool(&invocation, "volt", false).unwrap());
        assert!(option_one(&invocation, "freq").is_none());

        // the aliases are subcommand-ONLY: a --volt before the command token
        // must be a hard parse error, not a silent drop — a dropped --volt
        // would reinterpret the mV positional as a slot-0 MHz frequency write.
        let err = parse_args([
            "--volt",
            "set-private-freq-domain-global-offset",
            "gpc",
            "0",
        ])
        .unwrap_err()
        .to_string();
        assert!(err.contains("unexpected argument"), "{err}");

        let err = parse_args([
            "--freq",
            "set-private-freq-domain-global-offset",
            "gpc",
            "0",
        ])
        .unwrap_err()
        .to_string();
        assert!(err.contains("unexpected argument"), "{err}");

        // legacy --slot 1 parses exactly like --volt
        let invocation = parse_args([
            "set-private-freq-domain-global-offset",
            "gpc",
            "5",
            "--slot",
            "1",
        ])
        .unwrap();
        assert_eq!(option_one(&invocation, "slot"), Some("1"));
        assert!(option_one(&invocation, "volt").is_none());

        // the three slot selectors are mutually exclusive (clap conflict)
        let err = parse_args([
            "set-private-freq-domain-global-offset",
            "gpc",
            "+25",
            "--freq",
            "--volt",
        ])
        .unwrap_err()
        .to_string();
        assert!(err.contains("cannot be used with"), "{err}");

        let err = parse_args([
            "set-private-freq-domain-global-offset",
            "gpc",
            "+25",
            "--volt",
            "--slot",
            "1",
        ])
        .unwrap_err()
        .to_string();
        assert!(err.contains("cannot be used with"), "{err}");

        // and the alias is rejected on commands without a slot record
        let err = parse_args(["get-public-power-limit", "--volt"])
            .unwrap_err()
            .to_string();
        assert!(err.contains("--volt"), "{err}");
    }

    #[test]
    fn clk_domain_runtime_slot_plan_and_raw_value_parse() {
        // xOCD clk_ctrl_entry_v2_semantics: type 0x0F → freq VALUES[2] /
        // volt VALUES[4]; privateId==0 variant (1,3). Legacy → (0,1) with
        // privateId==0 freq outside VALUES[] and volt at 1.
        assert_eq!(
            clk_domain_slot_plan_for_type(0x0F),
            (Some(2), 4, Some(1), Some(3))
        );
        assert_eq!(
            clk_domain_slot_plan_for_type(0x0A),
            (Some(0), 1, None, Some(1))
        );
        assert!(
            clk_domain_ambiguity_for_type(0x0F).contains("privateId==0")
                && clk_domain_ambiguity_for_type(0x0F).contains("VALUES[1]")
        );
        assert!(clk_domain_ambiguity_for_type(0x0A).contains("rec+264"));
        // Explicit --slot values are raw signed integers: no MHz/mV scaling.
        assert_eq!(parse_domain_raw_value("-50").unwrap(), -50);
        assert_eq!(parse_domain_raw_value("+7").unwrap(), 7);
        assert!(parse_domain_raw_value("12.5").is_err());
        assert!(parse_domain_raw_value("5mv").is_err());
        assert!(parse_domain_raw_value("5khz").is_err());
        // Help must not retain the old hardcoded Blackwell 2/3 mapping.
        let help = parse_args(["set-private-freq-domain-global-offset", "--help"])
            .unwrap_err()
            .to_string();
        assert!(help.contains("clk_domain_field_slots()"), "{help}");
        assert!(!help.contains("slot 2/3 on Blackwell"), "{help}");
        // Stale reset/volt-rail help mismatches (11122/F74/F121).
        let help = parse_args(["reset-private-vftable-offset", "--help"])
            .unwrap_err()
            .to_string();
        assert!(
            help.contains("pwr_uproc") && help.contains("rejected"),
            "{help}"
        );
        assert!(!help.contains("legacy sys/host alias"), "{help}");
        assert!(help.contains("mode-0 frequency only"), "{help}");
        let help = parse_args(["reset-volt-rail-limit", "--help"])
            .unwrap_err()
            .to_string();
        assert!(
            help.contains("0..5") && !help.contains("crash-documented"),
            "{help}"
        );
        assert!(!help.contains("honored as-is"), "{help}");
    }

    #[test]
    fn reset_private_vftable_offset_plane_selectors_parse() {
        // reset-private-vftable-offset: --freq/--volt/--slot 0/1/--mode
        // freq|raw are all plane selectors; exactly one may be given.
        let invocation = parse_args(["reset-private-vftable-offset", "0"]).unwrap();
        assert_eq!(invocation.command, Some(Command::ResetPrivateVftableOffset));
        assert!(option_one(&invocation, "volt").is_none());

        let invocation = parse_args(["reset-private-vftable-offset", "0", "--freq"]).unwrap();
        assert!(option_one(&invocation, "freq").is_some());

        let invocation = parse_args(["reset-private-vftable-offset", "0", "--slot", "1"]).unwrap();
        assert_eq!(option_one(&invocation, "slot"), Some("1"));

        // combined with --domain (the domain-scoped path honours the plane)
        let invocation = parse_args([
            "reset-private-vftable-offset",
            "--domain",
            "gpc",
            "0",
            "--volt",
        ])
        .unwrap();
        assert_eq!(option_one(&invocation, "domain"), Some("gpc"));
        assert!(option_one(&invocation, "volt").is_some());

        // selectors are mutually exclusive (clap: freq/volt/slot conflict)
        let err = parse_args(["reset-private-vftable-offset", "0", "--freq", "--volt"])
            .unwrap_err()
            .to_string();
        assert!(err.contains("cannot be used with"), "{err}");

        let err = parse_args(["reset-private-vftable-offset", "0", "--volt", "--slot", "1"])
            .unwrap_err()
            .to_string();
        assert!(err.contains("cannot be used with"), "{err}");

        // --mode overlaps with the aliases: caught at validate/execute time
        // (mode is shared with whispermode, so no clap conflict there) —
        // assert via the handler's selector-count guard
        let invocation = parse_args([
            "reset-private-vftable-offset",
            "0",
            "--mode",
            "raw",
            "--volt",
        ])
        .unwrap();
        // execution needs a GPU; validate_invocation is the parse-side
        // contract and must PASS (both options are legal individually)
        assert!(validate_invocation(&invocation).is_ok());

        // root form (before the command token) is refused for the same
        // silent-drop reason as the set command
        let err = parse_args(["--volt", "reset-private-vftable-offset", "0"])
            .unwrap_err()
            .to_string();
        assert!(err.contains("unexpected argument"), "{err}");
        let err = parse_args(["--freq", "reset-private-vftable-offset", "0"])
            .unwrap_err()
            .to_string();
        assert!(err.contains("unexpected argument"), "{err}");
    }

    #[test]
    fn clk_vf_domain_hint_vocabulary() {
        // The shared --domain vocabulary delegates to ClkVfDomainHint::parse_name:
        // canonical slugs, case-insensitive, enum-aligned bare ordinals, and
        // explicit Sys/PwrUproc; "host" is rejected (not a silent Msd alias).
        assert!(matches!(
            parse_clk_vf_domain_hint("gpc").unwrap(),
            ClkVfDomainHint::Gpc
        ));
        assert!(matches!(
            parse_clk_vf_domain_hint("GPC").unwrap(),
            ClkVfDomainHint::Gpc
        ));
        assert!(matches!(
            parse_clk_vf_domain_hint("core").unwrap(),
            ClkVfDomainHint::Gpc
        ));
        assert!(matches!(
            parse_clk_vf_domain_hint("xbar").unwrap(),
            ClkVfDomainHint::Xbar
        ));
        assert!(matches!(
            parse_clk_vf_domain_hint(" msd ").unwrap(),
            ClkVfDomainHint::Msd
        ));
        // Canonical sys/pwr_uproc are distinct from msd; legacy host alias
        // must be refused rather than silently retargeting MSD.
        assert!(matches!(
            parse_clk_vf_domain_hint("sys").unwrap(),
            ClkVfDomainHint::Sys
        ));
        assert!(matches!(
            parse_clk_vf_domain_hint("pwr_uproc").unwrap(),
            ClkVfDomainHint::PwrUproc
        ));
        assert!(parse_clk_vf_domain_hint("host").is_err());
        assert!(matches!(
            parse_clk_vf_domain_hint("disp").unwrap(),
            ClkVfDomainHint::Disp
        ));
        assert!(matches!(
            parse_clk_vf_domain_hint("memory").unwrap(),
            ClkVfDomainHint::Mem
        ));
        // Bare ordinals follow ClkVfDomainHint::parse_name (0=gpc, 1=xbar,
        // 2=msd, 3=sys, 4=pwr_uproc, 5=disp, 6=mem).
        assert!(matches!(
            parse_clk_vf_domain_hint("2").unwrap(),
            ClkVfDomainHint::Msd
        ));
        assert!(matches!(
            parse_clk_vf_domain_hint("3").unwrap(),
            ClkVfDomainHint::Sys
        ));
        assert!(matches!(
            parse_clk_vf_domain_hint("4").unwrap(),
            ClkVfDomainHint::PwrUproc
        ));
        assert!(matches!(
            parse_clk_vf_domain_hint("6").unwrap(),
            ClkVfDomainHint::Mem
        ));
        // server Pascal dual-plane vocabulary (2026-09-30 P100 campaign):
        // plane A = PRE-OC (voltage side), plane B = OC (frequency side)
        assert!(matches!(
            parse_clk_vf_domain_hint("gpc_pre_oc").unwrap(),
            ClkVfDomainHint::GpcPreOc
        ));
        assert!(matches!(
            parse_clk_vf_domain_hint("pre-oc").unwrap(),
            ClkVfDomainHint::GpcPreOc
        ));
        assert!(matches!(
            parse_clk_vf_domain_hint("gpc_oc").unwrap(),
            ClkVfDomainHint::GpcOc
        ));
        assert!(matches!(
            parse_clk_vf_domain_hint("oc").unwrap(),
            ClkVfDomainHint::GpcOc
        ));
        assert!(parse_clk_vf_domain_hint("gpc2").is_err());
        assert!(parse_clk_vf_domain_hint("").is_err());
    }

    #[test]
    fn get_private_vftable_domain_option_parses() {
        // --domain is a registered option on get-private-vftable (the filter
        // itself runs against live hardware in the handler)
        let invocation = parse_args(["get-private-vftable", "--domain", "gpc"]).unwrap();
        assert_eq!(invocation.command, Some(Command::GetPrivateVftable));
        assert_eq!(option_one(&invocation, "domain"), Some("gpc"));
    }

    #[test]
    fn reset_private_freq_domain_global_offset_plane_aliases_parse() {
        // reset-private-freq-domain-global-offset: --freq/--volt alias
        // --slot 0/1 (narrowing the whole-bank default both-planes reset).
        let invocation = parse_args(["reset-private-freq-domain-global-offset", "--volt"]).unwrap();
        assert_eq!(
            invocation.command,
            Some(Command::ResetPrivateFreqDomainGlobalOffset)
        );
        assert!(option_one(&invocation, "volt").is_some());

        let invocation = parse_args([
            "reset-private-freq-domain-global-offset",
            "--domain",
            "gpc",
            "--freq",
        ])
        .unwrap();
        assert_eq!(option_one(&invocation, "domain"), Some("gpc"));
        assert!(option_one(&invocation, "freq").is_some());

        // the aliases conflict with --slot (clap)
        let err = parse_args([
            "reset-private-freq-domain-global-offset",
            "--volt",
            "--slot",
            "1",
        ])
        .unwrap_err()
        .to_string();
        assert!(err.contains("cannot be used with"), "{err}");

        // root form refused (silent-drop hazard)
        let err = parse_args(["--volt", "reset-private-freq-domain-global-offset"])
            .unwrap_err()
            .to_string();
        assert!(err.contains("unexpected argument"), "{err}");
    }

    #[test]
    fn domain_filtered_resets_and_legacy_freq_parse() {
        // reset-private-vftable-offset --domain gpc
        let invocation =
            parse_args(["reset-private-vftable-offset", "--domain", "gpc", "0"]).unwrap();
        assert_eq!(invocation.command, Some(Command::ResetPrivateVftableOffset));
        assert_eq!(invocation.positionals, vec!["0"]);
        assert_eq!(option_one(&invocation, "domain"), Some("gpc"));

        // reset-pstate-global-freq-offset --domain mem
        let invocation =
            parse_args(["reset-pstate-global-freq-offset", "--domain", "mem"]).unwrap();
        assert_eq!(
            invocation.command,
            Some(Command::ResetPstateGlobalFreqOffset)
        );
        assert_eq!(option_one(&invocation, "domain"), Some("mem"));

        // set-legacy-freq single value + --domain core/mem
        let invocation = parse_args(["set-legacy-freq", "--domain", "mem", "4001"]).unwrap();
        assert_eq!(invocation.command, Some(Command::SetLegacyFreq));
        assert_eq!(invocation.positionals, vec!["4001"]);
        assert_eq!(option_one(&invocation, "domain"), Some("mem"));

        // get-pstate-lock shares the global --domain selector as a numeric
        // clock-domain index (regression: a dedicated pstate-domain arg with
        // the same --domain long tripped clap's debug uniqueness assert).
        let invocation = parse_args(["get-pstate-lock", "--domain", "2"]).unwrap();
        assert_eq!(invocation.command, Some(Command::GetPStateLock));
        assert_eq!(option_one(&invocation, "domain"), Some("2"));
        // core is the default domain
        let invocation = parse_args(["set-legacy-freq", "900"]).unwrap();
        assert_eq!(invocation.positionals, vec!["900"]);
        assert_eq!(option_one(&invocation, "domain"), None);
    }

    #[test]
    fn finds_auto_targets_not_covered_by_primary_backend() {
        let execution = Execution {
            function: "get-pstate-global-freq-offset",
            command: Command::GetPstateGlobalFreqOffset,
            backend: "nvapi".to_string(),
            warnings: Vec::new(),
            results: vec![
                TargetResult {
                    gpu_id: Some(256),
                    backend: "nvapi",
                    ok: true,
                    output: None,
                    error: None,
                },
                TargetResult {
                    gpu_id: Some(768),
                    backend: "nvapi",
                    ok: true,
                    output: None,
                    error: None,
                },
            ],
        };

        assert_eq!(
            uncovered_target_ids(&[256, 512, 768], &execution),
            vec![512]
        );
    }
}

#[cfg(test)]
mod fixer_regression_tests {
    use super::*;

    #[test]
    fn legacy_core_overvolt_range_uses_current_then_min_max_order() {
        let ranges = vec![(
            PState::P0,
            MicrovoltsDelta(11_111),
            MicrovoltsDelta(-22_222),
            MicrovoltsDelta(33_333),
        )];
        let out = legacy_core_overvolt_ranges_json(&ranges, None);
        assert_eq!(
            out,
            json!([{
                "pstate": pstate_label(PState::P0),
                "min_uv": -22_222,
                "current_uv": 11_111,
                "max_uv": 33_333,
            }])
        );
        // Filter still matches on the pstate label.
        assert_eq!(
            legacy_core_overvolt_ranges_json(&ranges, Some(pstate_label(PState::P0)))
                .as_array()
                .map(Vec::len),
            Some(1)
        );
        assert!(
            legacy_core_overvolt_ranges_json(&ranges, Some("P8"))
                .as_array()
                .is_some_and(Vec::is_empty)
        );
    }

    #[test]
    fn power_policy_rows_annotate_sentinels_units_and_tgp_target() {
        // GB10 sentinel row 2: min=0 default/max=current=5001000.
        let sentinel = power_channel_policy_row(
            2,
            21,
            10,
            0,
            5_001_000,
            5_001_000,
            Some(5_001_000),
            false,
            false,
            true,
            false,
            false,
            true,
            false,
            false,
            false,
        );
        assert_eq!(sentinel["role"], "unbounded sentinel (no real limit)");
        assert_eq!(sentinel["unit_kind"], "power");
        assert_eq!(sentinel["is_unbounded_sentinel"], true);
        assert_eq!(sentinel["unbounded"], true);
        let disp = sentinel["display"].as_str().unwrap();
        assert!(disp.contains("unbounded sentinel"));
        assert!(disp.contains("raw"));
        assert!(!disp.contains("5001.000"), "{disp}");

        // GB10 current-like row 9: min=1 marker, mA/A units.
        let current = power_channel_policy_row(
            9,
            25,
            10,
            1,
            156_000,
            156_000,
            Some(156_000),
            true,
            false,
            false,
            false,
            false,
            true,
            false,
            false,
            false,
        );
        assert_eq!(current["role"], "current rail (current-like)");
        assert_eq!(current["unit_kind"], "current");
        assert_eq!(current["min_is_current_marker"], true);
        assert_eq!(current["accepts_write_raw_1000"], true);
        assert_eq!(current["default_value"], 156.0);

        // GB10 row 11 is the resolved TGP target (default 140 W, max
        // sentinel, live current 5000000 sentinel) — never 5000 W display.
        let tgp = power_channel_policy_row(
            11,
            19,
            8,
            0,
            140_000,
            5_001_000,
            Some(5_000_000),
            false,
            false,
            false,
            false,
            false,
            true,
            false,
            false,
            true,
        );
        assert_eq!(tgp["role"], "TGP candidate (resolved TGP target)");
        assert_eq!(tgp["is_resolved_tgp_target"], true);
        assert_eq!(tgp["unbounded"], true);
        assert_eq!(tgp["max_is_sentinel"], true);
        assert_eq!(tgp["current_is_sentinel"], true);
        assert_eq!(tgp["current_value"], Value::Null);
        assert_eq!(tgp["min_value"], Value::Null);
        assert_eq!(tgp["default_value"], 140.0);
        let disp = tgp["display"].as_str().unwrap();
        assert!(disp.contains("140.000 W default"), "{disp}");
        assert!(disp.contains("5000000 raw (live sentinel)"), "{disp}");
        assert!(!disp.contains("5000.000"), "{disp}");

        // Duplicate identity sentinel row 5 is NOT the resolved TGP target.
        let dup = power_channel_policy_row(
            5,
            19,
            8,
            0,
            5_001_000,
            5_001_000,
            Some(5_001_000),
            false,
            false,
            true,
            false,
            false,
            true,
            false,
            false,
            false,
        );
        assert_eq!(dup["is_resolved_tgp_target"], false);
        assert_eq!(dup["role"], "unbounded sentinel (no real limit)");

        // RTX 2070 / driver 621.01 index 11 (11,0): zeroed/uninstantiated row.
        // It must be identified before sentinel/nonzero window classification
        // and must not accept writes or report as an unbounded sentinel.
        let zeroed = power_channel_policy_row(
            11,
            11,
            0,
            0,
            0,
            0,
            Some(0),
            false,
            true,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
        );
        assert_eq!(zeroed["is_zeroed"], true);
        assert_eq!(zeroed["role"], "zeroed (not instantiated)");
        assert_eq!(zeroed["write_rule"], "zeroed_uninstantiated_row");
        assert_eq!(zeroed["accepts_write_raw_1000"], false);
        assert_eq!(zeroed["is_unbounded_sentinel"], false);
        assert_eq!(zeroed["unbounded"], false);
        assert!(
            zeroed["display"]
                .as_str()
                .unwrap()
                .contains("zeroed row (not instantiated)")
        );
    }

    #[test]
    fn tgp_range_json_renders_unknown_index_as_null() {
        let unknown = nvoc_core::TgpWattRangeInfo {
            policy_index: usize::MAX,
            policy_index_known: false,
            policy_index_source: "unavailable",
            raw_row_offset: Some(0x40),
            min_watt: None,
            default_watt: Some(140.0),
            max_watt: None,
            unbounded: true,
        };
        let out = tgp_range_json(&unknown);
        assert_eq!(out["policy_index"], Value::Null);
        assert_eq!(out["policy_index_known"], false);
        assert_eq!(out["policy_index_source"], "unavailable");
        assert_eq!(out["raw_row_offset"], 0x40);
        assert_eq!(out["unbounded"], true);
    }

    #[test]
    fn target_temp_slot_resolution_prefers_exposed_slots() {
        assert_eq!(
            resolve_target_temp_slot(None, Some(0), &[0]).unwrap(),
            (0, None)
        );
        // discovery points at an unexposed slot; sole exposed slot is chosen.
        let (slot, note) = resolve_target_temp_slot(None, Some(2), &[0]).unwrap();
        assert_eq!(slot, 0);
        assert!(note.unwrap().contains("sole exposed slot"));
        // multiple exposed slots: unexposed discovery is an error.
        assert!(resolve_target_temp_slot(None, Some(2), &[0, 1]).is_err());
        // explicit targets are preserved, with a non-exposed note.
        let (slot, note) = resolve_target_temp_slot(Some(5), Some(0), &[0]).unwrap();
        assert_eq!(slot, 5);
        assert!(note.unwrap().contains("not in the driver-exposed"));
        assert!(resolve_target_temp_slot(None, None, &[]).is_err());
    }

    #[test]
    fn vbios_status_sentinel_detection() {
        assert!(vbios_status_string_is_sentinel("Unexpected value "));
        assert!(vbios_status_string_is_sentinel("Unexpected value"));
        assert!(!vbios_status_string_is_sentinel("OK "));
        assert!(!vbios_status_string_is_sentinel("EXPIRED "));
        assert!(!vbios_status_string_is_sentinel(""));
    }

    #[test]
    fn vbios_image_adapter_identity_validation() {
        let adapter = r"PCI\VEN_10DE&DEV_1F02&SUBSYS_12345678&BUS_01&DEV_00&FUNC_0\abcdef";
        assert_eq!(parse_instance_pci_ids(adapter), Some((0x10DE, 0x1F02)));
        assert_eq!(
            parse_instance_pci_ids(r"pci\ven_10de&dev_2e12&subsys_10de21ec&rev_a1"),
            Some((0x10DE, 0x2E12))
        );
        assert!(parse_instance_pci_ids("not a pci path").is_none());
        assert!(
            validate_vbios_image_adapter_identity(0x10DE, 0x1F02, adapter, false)
                .unwrap()
                .is_none()
        );
        let err =
            validate_vbios_image_adapter_identity(0x10DE, 0x2E12, adapter, false).unwrap_err();
        assert!(err.contains("does not match"), "{err}");
        assert!(err.contains("--force"), "{err}");
        let note = validate_vbios_image_adapter_identity(0x10DE, 0x2E12, adapter, true)
            .unwrap()
            .unwrap();
        assert!(note.contains("overridden by --force"), "{note}");
        assert!(validate_vbios_image_adapter_identity(0x10DE, 0x1F02, "garbage", false).is_err());
    }

    #[test]
    fn edid_validation_checks_blocks_header_and_checksum() {
        let mut edid = vec![0u8; 128];
        edid[..8].copy_from_slice(&[0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00]);
        let sum = edid[..127].iter().fold(0u8, |acc, &b| acc.wrapping_add(b));
        edid[127] = 0u8.wrapping_sub(sum);
        assert_eq!(validate_edid_bytes(&edid), Ok(128));

        let mut two_blocks = edid.clone();
        two_blocks.extend_from_slice(&edid);
        assert_eq!(validate_edid_bytes(&two_blocks), Ok(256));

        let mut bad_checksum = edid.clone();
        bad_checksum[100] = 1;
        let err = validate_edid_bytes(&bad_checksum).unwrap_err();
        assert!(err.contains("checksum"), "{err}");

        let mut bad_header = edid.clone();
        bad_header[0] = 1;
        assert!(
            validate_edid_bytes(&bad_header)
                .unwrap_err()
                .contains("header")
        );
        assert!(validate_edid_bytes(&[0u8; 64]).is_err());
        assert!(validate_edid_bytes(&vec![0u8; 384]).is_err());
        assert!(validate_edid_bytes(&[]).is_err());
        // parse_edid_hex_validated applies the same checks.
        let hex: String = edid.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(parse_edid_hex_validated(&hex).unwrap(), edid);
    }

    #[test]
    fn i2c_option_bounds_and_errors() {
        for args in [
            vec!["get-i2c", "--address", "0x80"],
            vec!["get-i2c", "--port", "256"],
            vec!["get-i2c", "--register", "0x00,0x01,0x02,0x03,0x04"],
            vec!["get-i2c", "--register", "0x100"],
            vec!["get-i2c", "--len", "0"],
            vec!["get-i2c", "--len", "4097"],
            vec!["get-i2c", "--speed", "50"],
            vec!["get-i2c", "--display-mask", "0"],
            vec!["get-i2c", "--display-mask", "0x1000000"],
        ] {
            let invocation = parse_args(args.clone()).unwrap();
            assert!(
                parse_i2c_options(&invocation).is_err(),
                "expected reject for {args:?}"
            );
        }
        let invocation = parse_args([
            "get-i2c",
            "--address",
            "0x50",
            "--port",
            "2",
            "--register",
            "0x00,0x01,0x02,0x03",
            "--len",
            "4096",
            "--speed",
            "400",
            "--display-mask",
            "0x1",
        ])
        .unwrap();
        let tx = parse_i2c_options(&invocation).unwrap();
        assert_eq!(tx.address, 0x50);
        assert_eq!(tx.port, Some(2));
        assert_eq!(tx.register.len(), 4);
        assert_eq!(tx.length, 4096);
        assert_eq!(tx.speed_khz, 400);
        assert_eq!(tx.display_mask, 1);
        // scan modes classify unavailable APIs separately from generic read failures.
        assert!(error_is_nvapi_unavailable(&nvoc_core::Error::Custom(
            "NVAPI_NO_IMPLEMENTATION (-3)".to_string()
        )));
        assert!(error_is_nvapi_unavailable(&nvoc_core::Error::Custom(
            "NVAPI_NOT_SUPPORTED (-104)".to_string()
        )));
        assert!(!error_is_nvapi_unavailable(&nvoc_core::Error::Custom(
            "NACK at 0x50".to_string()
        )));
    }

    #[test]
    fn settings_lock_domains_and_uuid_normalization() {
        let mut settings = json!({
            "vfp_locks": {
                "Gpu": {"limit": "Gpu", "mode": "None", "clock": "Graphics"},
                "Memory": {"limit": "Memory", "mode": "None", "clock": "Graphics"},
                "MemoryLowerbound": {"limit": "MemoryLowerbound", "mode": "None", "clock": "Graphics"},
                "Voltage": {"limit": "Voltage", "mode": "None", "clock": "Graphics"}
            }
        });
        annotate_settings_vfp_lock_domains(&mut settings);
        let locks = settings["vfp_locks"].as_object().unwrap();
        assert_eq!(locks["Gpu"]["clock"], "graphics");
        assert_eq!(locks["Memory"]["clock"], "memory");
        assert_eq!(locks["MemoryLowerbound"]["clock"], "memory");
        assert_eq!(locks["Voltage"]["clock"], "voltage");
        assert_eq!(locks["Memory"]["clock_raw_driver_field"], "Graphics");
        assert_eq!(locks["Memory"]["clock_source"], "derived_from_limit_id");

        assert_eq!(
            normalize_gpu_uuid("bbc68b9e-2de3-5468-b881-483dd9312b72"),
            "GPU-bbc68b9e-2de3-5468-b881-483dd9312b72"
        );
        assert_eq!(
            normalize_gpu_uuid("GPU-bbc68b9e-2de3-5468-b881-483dd9312b72"),
            "GPU-bbc68b9e-2de3-5468-b881-483dd9312b72"
        );
        assert_eq!(normalize_gpu_uuid(""), "");
    }

    #[test]
    fn voltage_offset_bound_and_dnotifier_population() {
        assert_eq!(validate_volt_rail_offset_uV(1_000_000).unwrap(), 1_000_000);
        assert_eq!(
            validate_volt_rail_offset_uV(-1_000_000).unwrap(),
            -1_000_000
        );
        assert!(validate_volt_rail_offset_uV(1_000_001).is_err());
        assert!(parse_domain_voltage_uV("NaN").is_err());
        assert!(parse_domain_voltage_uV("inf").is_err());
        assert!(parse_domain_voltage_uV("1e12").is_err());
        assert_eq!(parse_domain_voltage_uV("1.125").unwrap(), 1125);

        let empty = vec![
            nvoc_core::DNotifierLevel {
                level: 1,
                watts: None,
            },
            nvoc_core::DNotifierLevel {
                level: 2,
                watts: None,
            },
        ];
        assert!(!dnotifier_table_populated(&empty));
        let populated = vec![nvoc_core::DNotifierLevel {
            level: 2,
            watts: Some(55.0),
        }];
        assert!(dnotifier_table_populated(&populated));
    }

    #[test]
    fn build_module_version_parsing_helpers() {
        let root =
            std::env::temp_dir().join(format!("nvoc-cli-version-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("proc/driver/nvidia")).unwrap();
        std::fs::create_dir_all(root.join("src-tree")).unwrap();
        std::fs::write(
            root.join("src-tree/version.mk"),
            "NVIDIA_VERSION = 620.73.04\n",
        )
        .unwrap();
        std::fs::write(
            root.join("proc/driver/nvidia/version"),
            "NVRM version: NVIDIA UNIX Open Kernel Module for aarch64  620.73.04  Release Build\n",
        )
        .unwrap();
        assert_eq!(
            source_tree_driver_version(&root.join("src-tree")).as_deref(),
            Some("620.73.04")
        );
        assert_eq!(
            installed_driver_version(&root).as_deref(),
            Some("620.73.04")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn doctor_compat_gate_and_restart_driver_scope() {
        fn report(
            version: Option<&str>,
            unexpected_missing: Vec<&'static str>,
            unexpected_present: Vec<&'static str>,
        ) -> nvoc_core::NvapiDoctorReport {
            nvoc_core::NvapiDoctorReport {
                interface_version: version.map(str::to_string),
                interface_version_source: version.map(|_| "NvAPI_SYS_GetDriverAndBranchVersionEx"),
                interface_version_warning: None,
                driver_version: None,
                build_branch: None,
                load_error: None,
                platform: nvoc_core::doctor::DoctorPlatform::Linux,
                entries: Vec::new(),
                matrix: Vec::new(),
                matrix_summary: nvoc_core::NvapiDoctorMatrixSummary {
                    unexpected_missing,
                    unexpected_present,
                    ..Default::default()
                },
            }
        }
        assert!(doctor_compat_ok(&report(Some("r621_20"), vec![], vec![])));
        assert!(!doctor_compat_ok(&report(None, vec![], vec![])));
        assert!(!doctor_compat_ok(&report(
            Some("r621_20"),
            vec!["NvAPI_Foo"],
            vec![]
        )));
        assert!(!doctor_compat_ok(&report(
            Some("r621_20"),
            vec![],
            vec!["NvAPI_Bar"]
        )));

        assert_eq!(
            multi_gpu_mode(Command::RestartDisplayDriver),
            MultiGpuMode::Once
        );
        let invocation = parse_args(["restart-display-driver"]).unwrap();
        assert!(!invocation.options.contains_key("force"));
        let invocation = parse_args(["restart-display-driver", "--force"]).unwrap();
        assert!(invocation.options.contains_key("force"));
    }

    #[test]
    fn power_ceiling_and_pstates_formatters_label_sentinels_and_stamp() {
        nvoc_cli_common::color::init(true);
        let ceiling = json!({
            "policy_index": 11,
            "policy_index_known": true,
            "policy_index_source": "scanned_policy_row",
            "policy_identity": "(19,8)",
            "default_watt": 140.0,
            "requested_watt": null,
            "dnotify_watt": null,
            "ceiling_watt": null,
            "unbounded": true,
            "ceiling_note": "driver reports no numeric power ceiling (unbounded/sentinel row)",
        });
        let rendered = output::format_power_ceiling(&ceiling).join("\n");
        assert!(rendered.contains("unbounded"), "{rendered}");
        assert!(rendered.contains("Policy row: 11"), "{rendered}");
        assert!(rendered.contains("scanned_policy_row"), "{rendered}");
        assert!(!rendered.contains("5001"), "{rendered}");

        let pstates = json!({
            "source": "GetPstates20Private 0xC5DDF56E (stamp 146840)",
            "stamp": 146840,
            "caps_editable": true,
            "flags_raw": 1,
            "num_pstates": 0,
            "num_clocks": 0,
            "num_voltages": 0,
            "pstates": [],
        });
        let rendered = output::format_pstates20_private(&pstates).join("\n");
        assert!(
            rendered.contains("Source GetPstates20Private"),
            "{rendered}"
        );
        assert!(rendered.contains("stamp 146840"), "{rendered}");
        assert!(rendered.contains("Stamp 146840"), "{rendered}");
    }

    #[test]
    fn nvapi_audit_options_parse_and_map_to_core() {
        let invocation = parse_args([
            "--nvapi",
            "nvapi-audit",
            "--gpu",
            "0xF0100",
            "--out-dir",
            "/tmp/nvapi-audit-out",
            "--tag",
            "gb10-native",
            "--timeout",
            "12.5",
            "--only-family",
            "info",
            "--only-family",
            "meta",
            "--only-family",
            "info",
            "--compare",
            "baseline.json",
            "--no-xid-check",
            "--skip-identity",
        ])
        .unwrap();
        assert_eq!(invocation.command, Some(Command::NvapiAudit));
        assert_eq!(invocation.backend, BackendChoice::Nvapi);
        assert_eq!(invocation.gpu_specs, vec!["0xF0100"]);
        assert_eq!(
            option_one(&invocation, "out-dir"),
            Some("/tmp/nvapi-audit-out")
        );
        assert_eq!(option_one(&invocation, "tag"), Some("gb10-native"));
        assert_eq!(option_one(&invocation, "compare"), Some("baseline.json"));
        assert_eq!(
            nvapi_audit_families(&invocation).unwrap(),
            vec!["info".to_string(), "meta".to_string()]
        );
        assert_eq!(nvapi_audit_timeout(&invocation).unwrap(), 12.5);
        assert_eq!(nvapi_audit_gpu(&invocation).unwrap(), "0xF0100");
        assert!(option_bool(&invocation, "no-xid-check", false).unwrap());
        assert!(option_bool(&invocation, "skip-identity", false).unwrap());
        assert!(!Command::NvapiAudit.is_mutating());

        let defaults = parse_args(["nvapi-audit", "--nvml"]).unwrap();
        assert_eq!(defaults.command, Some(Command::NvapiAudit));
        assert_eq!(defaults.backend, BackendChoice::Nvml);
        assert!(nvapi_audit_families(&defaults).unwrap().is_empty());
        assert_eq!(
            nvapi_audit_timeout(&defaults).unwrap(),
            nvoc_core::nvapi_audit::DEFAULT_TIMEOUT_SECS
        );
        assert_eq!(
            nvapi_audit_gpu(&defaults).unwrap(),
            nvoc_core::nvapi_audit::DEFAULT_GPU
        );

        // Options may also be placed before the command token (root
        // ArgMatches); they must not be silently dropped.
        let before = parse_args([
            "--only-family",
            "meta",
            "--tag",
            "pre",
            "--timeout",
            "9",
            "--list",
            "--no-xid-check",
            "nvapi-audit",
        ])
        .unwrap();
        assert_eq!(before.command, Some(Command::NvapiAudit));
        assert_eq!(
            nvapi_audit_families(&before).unwrap(),
            vec!["meta".to_string()]
        );
        assert_eq!(option_one(&before, "tag"), Some("pre"));
        assert_eq!(nvapi_audit_timeout(&before).unwrap(), 9.0);
        assert!(option_bool(&before, "list", false).unwrap());
        assert!(option_bool(&before, "no-xid-check", false).unwrap());
    }

    #[test]
    fn nvapi_audit_help_lists_audit_options_and_metadata() {
        let help = parse_args(["nvapi-audit", "--help"])
            .unwrap_err()
            .to_string();
        for flag in [
            "--out-dir",
            "--tag",
            "--timeout",
            "--only-family",
            "--list",
            "--compare",
            "--no-xid-check",
            "--skip-identity",
        ] {
            assert!(help.contains(flag), "help missing {flag}: {help}");
        }
        assert!(
            help.contains("read-only NVAPI compatibility audit"),
            "{help}"
        );
        assert!(help.contains("JSON + Markdown"), "{help}");
        assert!(help.contains("never executed"), "{help}");
        assert!(help.contains("Exit codes: 0 completed"), "{help}");
        // --force is never exposed by the audit subcommand.
        assert!(!help.contains("--force"), "{help}");
    }

    #[test]
    fn nvapi_audit_rejects_invalid_usage_and_force() {
        assert!(parse_args(["nvapi-audit", "--only-family", "bogus"]).is_err());
        assert!(parse_args(["nvapi-audit", "--timeout", "0"]).is_err());
        assert!(parse_args(["nvapi-audit", "--timeout=-1"]).is_err());
        assert!(parse_args(["nvapi-audit", "--timeout", "nan"]).is_err());
        assert!(parse_args(["nvapi-audit", "--timeout", "inf"]).is_err());
        assert!(parse_args(["nvapi-audit", "--timeout", "abc"]).is_err());
        assert!(parse_args(["nvapi-audit", "--force"]).is_err());
        assert!(parse_args(["nvapi-audit", "extra"]).is_err());
        assert!(parse_args(["nvapi-audit", "-g", "0xF0100", "-g", "0xF0101"]).is_err());
        // --list is catalog-only and ignores the GPU selector.
        assert!(parse_args(["nvapi-audit", "--list", "-g", "0xF0100", "-g", "0xF0101"]).is_ok());

        // A missing --compare baseline surfaces as usage exit code 2 via core.
        let missing = std::env::temp_dir().join(format!(
            "nvoc-cli-nvapi-audit-missing-{}.json",
            std::process::id()
        ));
        let invocation =
            parse_args(["nvapi-audit", "--compare", missing.to_str().unwrap()]).unwrap();
        let err = render_nvapi_audit_invocation(&invocation).expect_err("missing baseline");
        assert_eq!(err.exit_code(), 2);
        assert!(err.to_string().contains("baseline"), "{err}");
    }

    #[test]
    fn nvapi_audit_list_prints_filtered_catalog_without_gpu() {
        let invocation = parse_args(["nvapi-audit", "--list", "--only-family", "meta"]).unwrap();
        let rendered = render_nvapi_audit_invocation(&invocation).unwrap();
        assert_eq!(rendered.exit_code, 0);
        assert!(
            rendered.rendered.starts_with("READ-ONLY CATALOG:"),
            "{}",
            rendered.rendered
        );
        assert!(rendered.rendered.contains("NON-EXECUTED MUTATING CATALOG:"));
        assert!(rendered.rendered.contains("doctor"));
        assert!(!rendered.rendered.contains("get-vbios"));
        assert!(!rendered.rendered.ends_with('\n'));

        let root = render_root_help();
        assert!(root.contains("nvapi-audit"));
        let info_list = render_list_invocation(&parse_args(["list", "info"]).unwrap()).unwrap();
        assert!(info_list.rendered.contains("nvapi-audit"));
    }
    #[test]
    fn target_temp_entry_notes_raw_zero_min_range() {
        let policy = nvoc_core::TargetTempPolicy {
            policy_index: 0,
            celsius: 99.0,
            min: Some(0.0),
            default: Some(99.0),
            max: Some(99.0),
        };
        let entry = target_temp_policy_entry_json(&policy, true);
        assert_eq!(entry["name"], json!("0 (TargetTemp)"));
        assert_eq!(entry["min_c"], json!(0.0));
        assert_eq!(entry["default_c"], json!(99.0));
        assert_eq!(entry["max_c"], json!(99.0));
        assert!(
            entry["range_note"]
                .as_str()
                .is_some_and(|note| note.contains("min_c=0")),
            "{entry}"
        );

        let bounded = nvoc_core::TargetTempPolicy {
            policy_index: 2,
            celsius: 87.0,
            min: Some(75.0),
            default: Some(87.0),
            max: Some(88.0),
        };
        let entry = target_temp_policy_entry_json(&bounded, false);
        assert_eq!(entry["name"], json!("2"));
        assert!(entry.get("range_note").is_none(), "{entry}");
    }

    #[test]
    fn dnotifier_levels_mask_active_when_table_unpopulated() {
        let levels = [
            nvoc_core::DNotifierLevel {
                level: 1,
                watts: None,
            },
            nvoc_core::DNotifierLevel {
                level: 2,
                watts: None,
            },
        ];
        let unpopulated = dnotifier_levels_json(&levels, Some(1), false);
        assert!(unpopulated[0]["active"].is_null(), "{unpopulated:?}");
        assert!(unpopulated[1]["active"].is_null(), "{unpopulated:?}");

        let populated = dnotifier_levels_json(&levels, Some(2), true);
        assert_eq!(populated[0]["active"], json!(false));
        assert_eq!(populated[1]["active"], json!(true));
    }
    #[test]
    fn power_ocp_summary_sanitizes_sentinels_and_keeps_raw_values() {
        let sentinel =
            power_ocp_summary_row(12, 14, 19, 5_001_000, 5_001_000, true, false, true, true);
        assert_eq!(sentinel["identity"], "(14,19)");
        assert_eq!(sentinel["default_raw"], 5_001_000);
        assert_eq!(sentinel["max_raw"], 5_001_000);
        assert!(sentinel["default_mA"].is_null());
        assert!(sentinel["max_mA"].is_null());
        assert!(sentinel["default_A"].is_null());
        assert!(sentinel["max_A"].is_null());
        assert_eq!(sentinel["is_unbounded_sentinel"], true);
        assert_eq!(sentinel["unbounded"], true);
        assert_eq!(sentinel["default_is_sentinel"], true);
        assert_eq!(sentinel["max_is_sentinel"], true);
        let display = sentinel["display"].as_str().unwrap();
        assert!(display.contains("unbounded sentinel"), "{display}");
        assert!(!display.contains("5001.0"), "{display}");

        let real = power_ocp_summary_row(13, 13, 19, 135_000, 135_000, true, false, false, true);
        assert_eq!(real["default_mA"], 135_000);
        assert_eq!(real["max_mA"], 135_000);
        assert_eq!(real["default_A"], 135.0);
        assert_eq!(real["max_A"], 135.0);
        assert_eq!(real["unbounded"], false);
        assert_eq!(real["display"], "default 135.000 A / max 135.000 A");
    }
    #[test]
    fn merge_vbios_readout_warnings_preserves_detail_and_dedupes() {
        let mut detail = json!({"warnings": ["dual VP banks differ"]});
        merge_vbios_readout_warnings(
            &mut detail,
            &[
                "dual VP banks differ".to_string(),
                "checksum mismatch".to_string(),
            ],
        );
        assert_eq!(
            detail["warnings"],
            json!(["dual VP banks differ", "checksum mismatch"])
        );
        let mut empty = json!({"size": 1});
        merge_vbios_readout_warnings(&mut empty, &[]);
        assert_eq!(empty["warnings"], json!([]));
    }

    #[test]
    fn power_rails_summary_keeps_detail_but_marks_contribution() {
        let rails = json!([
            {"rail_name": "InputMisc0", "pwr_mw": 896, "confidence": "Measured"},
            {"rail_name": "OutputFbvdd", "pwr_mw": 7740, "confidence": "Measured"},
            {"rail_name": "Shared", "pwr_mw": 1000, "confidence": "Ambiguous"}
        ]);
        let summary = summarize_power_rails(&rails, Some(16.286)).unwrap();
        assert!((summary.sum_w - 8.636).abs() < 1e-9);
        assert_eq!(summary.detail.len(), 3);
        assert_eq!(summary.detail[2]["contributes_to_total"], json!(false));
        assert_eq!(summary.detail[0]["contributes_to_total"], json!(true));
        let rails_w = summary.rails_w.unwrap();
        assert_eq!(rails_w["InputMisc0"], json!(0.896));
        assert_eq!(rails_w["Shared?"], json!(1.0));
        assert!(summary.sum_note.is_none());
        assert!(summary.legend.get("measured").is_some());
    }

    #[test]
    fn get_power_rails_command_is_registered_read_only() {
        let inv = parse_args(["get-power-rails"]).unwrap();
        assert_eq!(inv.command, Some(Command::GetPowerRails));
        assert!(!Command::GetPowerRails.is_mutating());
        assert_eq!(Command::GetPowerRails.name(), "get-power-rails");
    }
}
