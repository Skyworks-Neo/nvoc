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
    QueryNvapiArchInfo, QueryNvapiBarInfo, QueryNvapiBoostLocks, QueryNvapiClkDomainFreqDetail,
    QueryNvapiClkDomainFreqDirect, QueryNvapiClkDomainFreqsBatch, QueryNvapiClkDomainFreqsEnum,
    QueryNvapiClkDomains, QueryNvapiClkVfControl, QueryNvapiClkVfPoints,
    QueryNvapiCompactThermalPolicies, QueryNvapiComputeCaps, QueryNvapiCoolerInfo,
    QueryNvapiCoreVoltageControl, QueryNvapiCounterMeasureBlocked, QueryNvapiDNotifier,
    QueryNvapiFanPolicyInfo, QueryNvapiFramerateLimit, QueryNvapiFreqsEnumBlocked,
    QueryNvapiI2cRead, QueryNvapiOcScannerIncomplete, QueryNvapiPStateLevels,
    QueryNvapiPStateLockStatus, QueryNvapiPmgrVoltageArbiter, QueryNvapiPowerCeiling,
    QueryNvapiPowerChannels, QueryNvapiPowerCommand, QueryNvapiPstates20Private,
    QueryNvapiRatedTdp, QueryNvapiRegisterThermals, QueryNvapiTargetRemoveTdpFlags,
    QueryNvapiTargetTempPolicies, QueryNvapiTargetTempPolicyIndex, QueryNvapiTgpWattRange,
    QueryNvapiThermalChannels, QueryNvapiThermalInputs, QueryNvapiThermalPoliciesStatus,
    QueryNvapiThermalSettings, QueryNvapiThermalSim, QueryNvapiTopRelsRatio, QueryNvapiVfeTables,
    QueryNvapiVoltDevices, QueryNvapiVoltRails, QueryPowerControl, QueryPowerLimits,
    QueryPstateBaseVoltage, QueryPstates, QuerySupportedApplicationsClocks, QueryTdpTempLimits,
    QueryTemperatureThresholds, QueryThrottleReasons, QueryTopRelsRelations, QueryVbiosImage,
    QueryVbiosMxmVersion, QueryVbiosOemInfo, QueryVbiosOverrideStatus, QueryVbiosSecurityInfo,
    QueryVbiosStatusString, QueryVbiosVersion, QueryViolationStatus, QueryVoltageBoost,
    ResetAutoboostStatus, ResetCoolerLevels, ResetFanCurve, ResetFanSpeed, ResetForcePstate,
    ResetFreqLock, ResetLegacyApplicationFreqLock, ResetLegacyGpcRailOvervoltLimit,
    ResetNvapiFanControl, ResetNvapiPowerLimits, ResetNvapiSensorLimits, ResetNvapiTgpWatt,
    ResetNvapiThermalInputs, ResetNvapiThermalPolicyCurve, ResetNvapiVfpPrivate,
    ResetNvapiVoltRailLimit, ResetPstateGlobalFreqOffset, ResetPublicVftableGpcLock,
    ResetPublicVftableOffset, ResetSubdomainFreqRatio, ResetVfpFrequencyLock, RestartDisplayDriver,
    SetApplicationsClocks, SetAutoboostStatus, SetAutoboostSupport, SetBb2Active, SetClockOffset,
    SetCoolerLevels, SetEdid, SetFanCurve, SetFanRpm, SetFanSpeed, SetFanStop, SetForcePstate,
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
    SetNvmlPstateLock, SetPowerControlRow, SetPowerLimit as SetNvmlPowerLimit, SetPowerMode,
    SetPstateBaseVoltage, SetPstateClockOffset, SetPublicVftablePointOffset,
    SetPublicVftableRangeOffset, SetSubdomainFreqRatio, SetTemperatureLimit, SetVbiosDirectPatch,
    SetVbiosOverride, SetVfpFrequencyLock, SetVfpLockEntries, SetVoltageBoost, SetWm2Active,
    SetWm2Mode, VfPointType, VfpResetDomain, Wm2AcousticMode, discover_targets, fetch_gpu_type,
    nvapi_status_name, nvml_pstate_to_str, parse_nvapi_locked_voltage_target,
    parse_nvml_fan_control_policy, parse_nvml_pstate, query_domain_vf_points_indexed,
    query_domain_vfp_indices, run, select_targets, set_nvapi_domain_vfp_deltas,
    sync_memory_pstate_as_p0,
};
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::macros::format_description;

mod execute;
#[cfg(target_os = "linux")]
mod linux_vbios_lane;
mod output;
mod vbios;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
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

impl From<nvoc_core::vbios::Error> for CliError {
    fn from(value: nvoc_core::vbios::Error) -> Self {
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
                    ..CommandSpec::new("get-fan-info", Group::Fan, "Read fan/cooler info (NVML: count + min/max percent; fanless/passive GPUs report count 0 with a note, NVML NotSupported returns structured supported:false; NVAPI: per-cooler info via private FanCoolerGetInfo/GetStatus — current_level_percent matches public/NVML fan speed, current_pwm_percent is the distinct PWM duty, public_level_percent is the public status level)")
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
                CommandSpec::new("get-power-control", Group::Power, "Read the mVolt engine-2 CONTROL big-packet rows (NDA 0x8B3E7343 GET, desc-driven class1/class2 geometry — generation-neutral class wording: class 1 = Turing/pre-Blackwell descriptors, class 2 = the 32-channel descriptor set observed on Blackwell and Hopper/580 (H200 returns class 2); the pre-Ampere-safe lane where the compact stamp faults; docs/reverse-engineering/nvapi/mvolt-ocp-control-lane.md). Full-channel sweep: each populated row carries its identity (0 = board-power request, live unit mW; 23 = NVVDD OCP request, live unit mA; other values are driver policy-id mirror rows the SET refuses with -1), the current request value, and the writable flag (identity in {0,23}). Phantom/unfilled seed-echo rows (identity 0xFFFFFFFF, e.g. class1 channel 255 on GB10) are filtered; when no identity {0,23} row exists the output is marked mirror_only with an aligned hint/class note (class2 returns the same real rows without the phantom). Live 2070 verdict: identity-0 ch2 write 175000 → power wall 175 W (retention-verified)")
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
                    ..CommandSpec::new("get-private-freq-domain-status", Group::Vfp, "Measure clock domain frequencies: direct single-call MEASURE_FREQ first (safe 0x527FC458 / RM 0x20809006), then architecture-gated counter fallback only on verified families; counter MEASURE 0xFB8F61EC / RM 0x20809018 is blocked (explained supported:false) on GB10/SoC, unverified Hopper/GH100 and unknown architectures. DOMAIN uses the MEASURE-bit universe, RTSS order: GPC=0, XBar=1, Sys=2, Hub=3, M=4, Host=5, Disp=6 (NOT the FreqsEnum/record space: its disp is 7; omit DOMAIN to measure every controllable domain and list FreqsEnum ranges, whose sweep is likewise gated on unverified architectures)")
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
                    ..CommandSpec::new("get-pstate-freq-range", Group::Clock, "Read NVML P-State clock ranges. Per-domain availability is explicit (core_clock_supported/memory_clock_supported + *_clock_error); unsupported NVML pstate APIs return a structured supported:false refusal instead of fake 0/0 values")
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
                    ..CommandSpec::new("get-public-vftable", Group::Vfp, "Read the public V-F curve table: default dumps all domains (graphics points plus the trailing memory entries, e.g. index 127..131 on 30/40 series); --domain gpc|memory narrows to one segment; --output-csv PATH writes the single-domain curve as CSV (voltage,frequency,delta,default_frequency). Faithful read by default (driver-reported default column, zeros included); --infer-missing-field fills empty defaults from the private stock table on Pascal and Turing (Turing public V3 leaves point_default empty, so current − delta would echo the OC'd current)")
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
                    ..CommandSpec::new("get-supported-legacy-application-freq", Group::Clock, "Read NVML supported application clocks. NVML NotSupported/symbol-missing errors return a structured supported:false refusal with the root status instead of a silent empty list")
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
                    ..CommandSpec::new("get-throttle-reasons", Group::Info, "Read NVML clocks event reasons: prefers nvmlDeviceGetCurrentClocksEventReasons (11-bit mask incl. Board Limit 0x200 and Reliability 0x400), falls back to legacy 9-bit throttle reasons, and reports active_mask/source/unknown bits plus per-policy violation status (preserving per-policy NVML errors)")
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
                    ..CommandSpec::new("get-vbios-payload-status", Group::Power, "Linux B′ lane: read-only reconciliation of the GSP vBIOS override state — driver version + kernel, whether the installed nvidia module carries the vbios_override_per_gpu marker and whether that module is actually loaded (installed vs loaded srcversion), whether loaded module registry parameters match nvoc-vbios.conf, per-GPU /proc+/sys identity, the nvoc modprobe conf entries (mode=2/size/image), the installed payload files with SHA256, the kernel log's vbios_override lines (staged/rejected) and an nvidia-smi power-limit summary (recovered with valid power.*_limit fields when the core status query returned none). Meta command: JSON is the raw status object (not the per-GPU Execution envelope). Companion of set/reset-vbios-payload and build-vbios-module")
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
                        "Deterministic, read-only NVAPI compatibility audit: runs a read-only get-gpu-list preflight to resolve the target GPU(s) (-g/--gpu accepts an NVAPI GPU id or index; omitted audits the single GPU or, on a multi-GPU host, every enumerated GPU sequentially in ascending GPU-id order with one report pair per card), runs the hard-whitelisted catalog of read-only nvoc-cli probes (63 probes across info/meta/power/clock/vfp/thermal-fan/voltage/perf; all 88 mutating commands are catalogued but never executed), guards every step with Linux kernel-log reset/fault markers or Windows Event Log nvlddmkm TDR/FECS events and nvidia-smi health checks, strips all NVOC_* env overrides from child processes, and writes JSON + Markdown summary tables per GPU generation. Safe meta command: ignores --nvapi/--nvml; -g/--gpu selects the NVAPI GPU id or index. Options: --out-dir DIR (default ./nvapi-compat-audit), --tag TAG, --timeout SECS (default 30, > 0), repeatable --only-family FAMILY, --list (catalog only), --compare BASELINE_JSON, --no-xid-check, --skip-identity. -O json prints one report object or an array of per-GPU report objects. Exit codes: 0 completed, 2 usage/baseline error, 3 ABORTED_XID, 4 GPU unhealthy/requires reset, 5 preflight/fault-guard failure",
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
                    options: Box::leak(Box::new(["device", "mode", "yes", "dry-run"])),
                    ..CommandSpec::new("reset-vbios-payload", Group::Power, "Linux B′ lane: remove the GSP vBIOS override — deletes /etc/modprobe.d/nvoc-vbios.conf (nvoc-owned) and the installed payload(s) under /lib/firmware/nvidia/nvoc/, then reloads the modules (--mode reload, default) or hot-unbinds/bind one GPU (--mode hot --device BDF; GPU holders require --yes, which only overrides the /dev/nvidia* holder check — root/module/conf preflights still apply) or only removes files (--mode none; takes effect at the next driver load). Preflights holders/root/module and restores removed files if apply fails; --dry-run reports without writing. The GSP falls back to the on-flash VBIOS automatically when no payload is staged; --device BDF clears just that card's conf entry (single-GPU conf removal deletes the whole file). Recovery entry point when a rejected payload leaves the card on stock anyway")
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
                    ..CommandSpec::new("set-vbios-payload", Group::Power, "Linux B′ lane (admin): build a GSP vBIOS override payload and stage it — dump (sysfs ROM read, or --image FILE), apply the same full-surface patch set as set-vbios-override (--power-max-w/--power-min-w/--power-default/--power-policy / --volt-*-mv / --thermal-temps / --factory-clock/--factory-offset/--factory-flag / --pascal-p0/--pascal-profile / --vp-p0/--vp-profile / --vp-ladder-max / --vf-offset-range / --fan-max / --perf-cf-target / --perf-cf-policy / --pascal-ladder; offset-fragment semantics do not exist on Linux — the payload IS the whole patched image), check the GSP receiver contract as warnings (exactly one checksum-clean legacy image, PCI ID match, the reported 512 KiB GSP receiver baseline), write /lib/firmware/nvidia/nvoc/<bdf>-<sha16>.bin, maintain /etc/modprobe.d/nvoc-vbios.conf (RmLinuxVbiosOverride=2 + Size + RegistryBinaryFilePerDevice), and apply: --mode hot (per-GPU unbind/bind — re-reads the payload at probe and re-runs GSP boot args; needs the card idle, --yes overrides the /dev/nvidia* holder check) / reload (rmmod+modprobe) / none (default — files only, effective at the next driver load). A same-size payload re-hot-swaps without touching the module parameters; a size change needs --mode reload. All known VBIOS families (Turing/Ampere/Ada/Hopper/data-center Blackwell) are accepted with no Hopper exclusion; only unknown PCI IDs and Pascal/older warn (no GSP-RM lane — the payload is inert); payloads over the reported 512 KiB baseline ship with a warning and the GSP either accepts or silently falls back to stock (relocation drops the EFI image when the geometry allows). --payload FILE stages a prebuilt image byte-for-byte (still reconciled). --auto-apply polls for the device to come back after a hot/reload apply and automatically reverts THIS command's conf+payload changes (previous payload bytes and conf text restored, second reinit) when the GSP does not re-init — the boot-time rejection path already falls back to stock on its own. Rollback = reset-vbios-payload")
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
// 整套实现位于 `linux_vbios_lane`，仅在 Linux 编译；Windows 只保留平台
// 拒绝桩，不引用 core::linux_vbios / core::module_patch。

#[cfg(target_os = "linux")]
fn render_linux_vbios_payload_invocation(invocation: &Invocation) -> CliResult<RunOutput> {
    linux_vbios_lane::render_linux_vbios_payload_invocation(invocation)
}

#[cfg(not(target_os = "linux"))]
fn render_linux_vbios_payload_invocation(_invocation: &Invocation) -> CliResult<RunOutput> {
    Err(CliError::new(
        "linux vbios lane: Linux-only (GSP override payload + kernel-module patch lane; no Windows registry equivalent)",
    ))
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
        && report.matrix_summary.matrix_baseline.is_matched()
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
                "matrix_baseline": summary.matrix_baseline.id(),
                "baseline_status": summary.matrix_baseline.status(),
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
                    "matrix_baseline": summary.matrix_baseline.id(),
                    "baseline_status": summary.matrix_baseline.status(),
                    "baseline_expected": summary.baseline_expected,
                    "baseline_resolved": summary.baseline_resolved,
                    "newer_surface_missing": summary.newer_surface_missing,
                    "degraded_missing": summary.degraded_missing,
                    "legacy_extra_expected": summary.legacy_extra_expected,
                    "legacy_extra_resolved": summary.legacy_extra_resolved,
                    "legacy_extra_missing": summary.legacy_extra_missing,
                },
                "matrix": matrix,
                "exit_basis": "exit 0 iff interface_version resolved, matrix baseline matched (580/620.73.04/620.70.10/Windows), and no unexpected matrix missing/present",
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
                "Matrix baseline: {} ({}) — baseline expected {}/{}; newer-surface missing {}; \
                 degraded missing {}; legacy extras {}/{}",
                s.matrix_baseline.id(),
                s.matrix_baseline.status(),
                s.baseline_expected,
                s.baseline_resolved,
                s.newer_surface_missing.len(),
                if s.degraded_missing.is_empty() {
                    "none".to_string()
                } else {
                    s.degraded_missing.join(", ")
                },
                s.legacy_extra_resolved,
                s.legacy_extra_expected
            ));
            if !s.newer_surface_missing.is_empty() {
                text.push(format!(
                    "Newer-surface IDs absent vs baseline ({}): {}",
                    s.newer_surface_missing.len(),
                    s.newer_surface_missing.join(", ")
                ));
            }
            if !s.legacy_extra_missing.is_empty() {
                text.push(format!(
                    "Legacy extras missing: {}",
                    s.legacy_extra_missing.join(", ")
                ));
            }
            text.push(format!(
                "Compat gate: {}",
                if compat_ok {
                    "OK".to_string()
                } else if report.interface_version.is_none() {
                    "FAIL (no interface version resolved)".to_string()
                } else if !s.matrix_baseline.is_matched() {
                    format!(
                        "FAIL (matrix baseline {} is {} — no verified per-ID manifest for this driver)",
                        s.matrix_baseline.id(),
                        s.matrix_baseline.status()
                    )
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

/// `nvapi-audit` option helper: optional GPU selector from the global
/// `-g/--gpu` (repeatable globally, but one report covers one GPU). `None`
/// lets the audit preflight enumerate the live inventory and audit every
/// detected GPU sequentially (one report per GPU; explicit `-g` narrows to
/// one GPU).
fn nvapi_audit_gpu(invocation: &Invocation) -> Result<Option<String>, String> {
    match invocation.gpu_specs.as_slice() {
        [] => Ok(None),
        [single] => {
            let trimmed = single.trim();
            if trimmed.is_empty() {
                return Err("-g/--gpu selector must not be empty".to_string());
            }
            Ok(Some(trimmed.to_string()))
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
/// command — the audit engine runs a read-only `get-gpu-list` preflight to
/// resolve the target GPU(s) (`-g` omitted enumerates the live inventory and
/// audits every GPU sequentially with one JSON+Markdown report pair per card;
/// explicit `-g` narrows to one card), then spawns the hard-whitelisted
/// read-only probe catalog and writes reports.
///
/// Output: `-O json` prints the report document raw for a single GPU (same
/// schema as the written JSON file), or a JSON array of report documents when
/// multiple GPUs were audited; human prints a summary line + artifact paths
/// per GPU. `--list` prints the read-only probe catalog and non-executed
/// mutating catalog without touching the GPU. Exit codes follow the runner
/// semantics: 0 completed, 2 usage/baseline error, 3 ABORTED_XID, 4 unhealthy
/// GPU, 5 preflight/fault-guard failure (multi-GPU runs stop after a failing
/// card and use its exit code).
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
    let batch = nvoc_core::nvapi_audit::run(&options).map_err(CliError::from)?;
    let rendered = match invocation.output {
        OutputFormat::Json => {
            if batch.outcomes.len() == 1 {
                serde_json::to_string_pretty(&batch.outcomes[0].report).map_err(|err| {
                    nvapi_audit_usage(format!("cannot serialize audit report JSON: {err}"))
                })?
            } else {
                let reports: Vec<&nvoc_core::nvapi_audit::AuditReport> = batch
                    .outcomes
                    .iter()
                    .map(|outcome| &outcome.report)
                    .collect();
                serde_json::to_string_pretty(&reports).map_err(|err| {
                    nvapi_audit_usage(format!("cannot serialize audit report JSON: {err}"))
                })?
            }
        }
        OutputFormat::Human => batch.output_lines().join("\n"),
    };
    Ok(RunOutput {
        rendered,
        exit_code: batch.exit_code(),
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
            .help("Fill driver-unmaintained VFP fields (public: empty defaults come from the private stock table on Pascal/Turing; private: PASCAL ONLY — voltage from the public grid + default/current semantic remap; Turing's private table is fully populated)"),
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
            .help("set-vbios-payload/reset-vbios-payload --mode hot: proceed even though /dev/nvidia* is held by running processes (they will be killed or the unbind hangs — stop them instead); overrides only the holder check, not root/module/conf preflights"),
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
    // 少量 shell），绕开 target 发现；Linux 走实现模块，Windows 在桩内拒绝。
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
        Command::ProfileCaptureStock => execute::exec_profile_capture_stock(target, invocation),
        Command::ProfileSave => execute::exec_profile_save(target, invocation),
        Command::ProfileList => execute::exec_profile_list(target, invocation),
        Command::ProfileShow => execute::exec_profile_show(target, invocation),
        Command::ProfileDiff => execute::exec_profile_diff(target, invocation),
        Command::ProfileApply => execute::exec_profile_apply(target, invocation),
        Command::ProfileRestoreLast => execute::exec_profile_restore_last(target, invocation),
        Command::ProfileRename => execute::exec_profile_rename(target, invocation),
        Command::ProfileCopy => execute::exec_profile_copy(target, invocation),
        Command::ProfileDelete => execute::exec_profile_delete(target, invocation),
        Command::ProfileExport => execute::exec_profile_export(target, invocation),
        Command::ProfileImport => execute::exec_profile_import(invocation),
        Command::GetDisplayList => execute::exec_get_display_list(target, invocation),
        Command::GetInfo => execute::exec_get_info(target),
        Command::GetUuid => execute::exec_get_uuid(target),
        Command::GetStatus => execute::exec_get_status(target, invocation),
        Command::GetPowerRails => execute::exec_get_power_rails(target),
        Command::GetSettings => execute::exec_get_settings(target),
        Command::GetLockStatus => execute::exec_get_lock_status(target),
        Command::GetPerfPolicies => execute::exec_get_perf_policies(target),
        Command::GetFramerateLimit => execute::exec_get_framerate_limit(target),
        Command::SetFramerateLimit => execute::exec_set_framerate_limit(target, invocation),
        Command::GetI2c => execute::exec_get_i_2c(target, invocation),
        Command::SetI2c => execute::exec_set_i_2c(target, invocation),
        Command::GetPublicVftable => get_vfp(target, invocation),
        Command::SyncVfpMemoryPstate => execute::exec_sync_vfp_memory_pstate(target),
        Command::GetPstateGlobalFreqOffset => get_clock_offset(target, adapter, invocation),
        Command::GetPstateFreqRange => execute::exec_get_pstate_freq_range(target),
        Command::GetPStateLock => execute::exec_get_p_state_lock(target, invocation),
        Command::GetSupportedLegacyApplicationFreq => {
            execute::exec_get_supported_legacy_application_freq(target)
        }
        Command::GetFanInfo => execute::exec_get_fan_info(adapter, target),
        Command::GetFanCurve => execute::exec_get_fan_curve(target),
        Command::GetFanPolicyInfo => execute::exec_get_fan_policy_info(target),
        Command::SetFanCurve => execute::exec_set_fan_curve(target, invocation),
        Command::ResetFanCurveCmd => execute::exec_reset_fan_curve_cmd(target, invocation),
        Command::SetFanstopStatus => execute::exec_set_fanstop_status(target, invocation),
        Command::GetTempLimit => execute::exec_get_temp_limit(adapter, target, invocation),
        Command::GetLegacyTempSensor => execute::exec_get_legacy_temp_sensor(target),
        Command::GetPowerMode => execute::exec_get_power_mode(target),
        Command::SetPowerMode => execute::exec_set_power_mode(target, invocation),
        Command::GetThrottleReasons => execute::exec_get_throttle_reasons(target),
        Command::GetPublicPowerLimit => execute::exec_get_public_power_limit(adapter, target),
        Command::GetPublicTempLimit => execute::exec_get_public_temp_limit(target),
        Command::GetLegacyGpcRailVoltRange => {
            execute::exec_get_legacy_gpc_rail_volt_range(target, invocation)
        }
        Command::GetLegacyGpcRailOvervoltLimit => {
            execute::exec_get_legacy_gpc_rail_overvolt_limit(target, invocation)
        }
        Command::GetPublicGpcRailVoltBoost => execute::exec_get_public_gpc_rail_volt_boost(target),
        Command::GetAutoboostStatus => execute::exec_get_autoboost_status(target),
        Command::GetAutoboostSupport => execute::exec_get_autoboost_support(target, invocation),
        Command::GetEdid => execute::exec_get_edid(target, invocation),
        Command::SetPstateGlobalFreqOffset => {
            execute::exec_set_pstate_global_freq_offset(adapter, target, invocation)
        }
        Command::SetSubdomainFreqRatio => {
            execute::exec_set_subdomain_freq_ratio(target, invocation)
        }
        Command::ResetSubdomainFreqRatio => {
            execute::exec_reset_subdomain_freq_ratio(target, invocation)
        }
        Command::SetOverclockedPstates => execute::exec_set_overclocked_pstates(target, invocation),
        Command::GetPstates20Private => execute::exec_get_pstates_2_0_private(target),
        Command::SetPstates20PrivateDelta => {
            execute::exec_set_pstates_2_0_private_delta(target, invocation)
        }
        Command::SetPublicTgpPercent => execute::exec_set_public_tgp_percent(target, invocation),
        Command::SetPpabStatus => execute::exec_set_ppab_status(target, invocation),
        Command::SetEccConfiguration => execute::exec_set_ecc_configuration(target, invocation),
        Command::SetPStateLock => execute::exec_set_p_state_lock(target, invocation),
        Command::SetPstateRangeLock => execute::exec_set_pstate_range_lock(target, invocation),
        Command::ResetPStateLock => execute::exec_reset_p_state_lock(target),

        Command::ResetPowerLimit => execute::exec_reset_power_limit(target, invocation),
        Command::GetDNotifier => execute::exec_get_d_notifier(target),
        Command::SetDNotifier => execute::exec_set_d_notifier(target, invocation),
        Command::GetPowerCeiling => execute::exec_get_power_ceiling(target),
        Command::GetCoreVoltageControl => execute::exec_get_core_voltage_control(target),
        Command::SetCoreVoltageControl => {
            execute::exec_set_core_voltage_control(target, invocation)
        }
        Command::GetPmgrArbiter => execute::exec_get_pmgr_arbiter(target),
        Command::SetPmgrArbiter => execute::exec_set_pmgr_arbiter(target, invocation),
        Command::GetRatedTdp => execute::exec_get_rated_tdp(target),
        Command::GetRmInfo => execute::exec_get_rm_info(target),
        Command::SetPrivatePermanentPstateLockUser => {
            execute::exec_set_private_permanent_pstate_lock_user(target, invocation)
        }
        Command::GetTempSim => execute::exec_get_temp_sim(target),
        Command::SetTempSim => execute::exec_set_temp_sim(target, invocation),
        Command::ResetTempSim => execute::exec_reset_temp_sim(target),
        Command::GetVfeTables => execute::exec_get_vfe_tables(target),
        Command::SetVfeVarEntry => execute::exec_set_vfe_var_entry(target, invocation),
        Command::GetVoltRailInfo => execute::exec_get_volt_rail_info(target, invocation),
        Command::GetPwrCurInfo => execute::exec_get_pwr_cur_info(target),
        Command::GetPowerCommand => execute::exec_get_power_command(target, invocation),
        Command::GetPowerControl => execute::exec_get_power_control(target),
        Command::SetPowerControl => execute::exec_set_power_control(target, invocation),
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
        Command::SetThermalInput => execute::exec_set_thermal_input(target, invocation),
        Command::ResetThermalInputs => execute::exec_reset_thermal_inputs(target, invocation),
        Command::GetThermalChannels => execute::exec_get_thermal_channels(target),
        Command::SetPwrCurLimit => execute::exec_set_pwr_cur_limit(adapter, target, invocation),
        Command::SetPowerCommand => execute::exec_set_power_command(target, invocation),
        Command::GetTopRelsRatio => execute::exec_get_top_rels_ratio(target),
        Command::SetTopRelsRatio => execute::exec_set_top_rels_ratio(target, invocation),
        Command::SetVoltRailLimit => execute::exec_set_volt_rail_limit(target, invocation),
        Command::ResetVoltRailLimit => execute::exec_reset_volt_rail_limit(target, invocation),
        Command::GetPrivateFreqDomainInfo => execute::exec_get_private_freq_domain_info(target),
        Command::GetPrivateVftable => execute::exec_get_private_vftable(target, invocation),
        Command::GetVbiosOverride => execute::exec_get_vbios_override(target, invocation),
        Command::SetVbiosOverride => execute::exec_set_vbios_override(target, invocation),
        Command::ResetVbiosOverride => execute::exec_reset_vbios_override(target),
        Command::DiffVbios => Err(CliError::new(
            "diff-vbios is offline (LEFT/RIGHT file arguments); it does not use a GPU target",
        )),
        Command::GetVbios => execute::exec_get_vbios(target, invocation),
        Command::GetPrivateFreqDomainStatus => {
            execute::exec_get_private_freq_domain_status(target, invocation)
        }
        Command::SetPrivateVftablePointOffset => {
            execute::exec_set_private_vftable_point_offset(target, invocation)
        }
        Command::SetPrivateVftableRangeOffset => {
            execute::exec_set_private_vftable_range_offset(target, invocation)
        }
        Command::SetPrivateFreqDomainGlobalOffset => {
            execute::exec_set_private_freq_domain_global_offset(target, invocation)
        }
        Command::ResetPrivateFreqDomainGlobalOffset => {
            execute::exec_reset_private_freq_domain_global_offset(target, invocation)
        }
        Command::SetGpuClock => execute::exec_set_gpu_clock(target, invocation),
        Command::ResetGpuClock => execute::exec_reset_gpu_clock(target),
        Command::SetPrivateTargetTempLimit => {
            execute::exec_set_private_target_temp_limit(target, invocation)
        }
        Command::SetTempLimit => execute::exec_set_temp_limit(adapter, target, invocation),
        Command::SetFanSpeed => execute::exec_set_fan_speed(adapter, target, invocation),
        Command::SetFreqLock => set_locked_clocks(target, adapter, invocation),
        Command::SetGpcVoltLock => execute::exec_set_gpc_volt_lock(target, invocation),
        Command::OemOcScanner => execute::exec_oem_oc_scanner(target, invocation),
        Command::SetPrivateForcedPstateLockUser => {
            execute::exec_set_private_forced_pstate_lock_user(target, invocation)
        }
        Command::RestartDisplayDriver => execute::exec_restart_display_driver(target, invocation),
        Command::ResetPrivateForcedPstateLockUser => {
            execute::exec_reset_private_forced_pstate_lock_user(target)
        }
        Command::SetBatteryBoost2Status => {
            execute::exec_set_battery_boost_2_status(target, invocation)
        }
        Command::SetWhisperMode2Status => {
            execute::exec_set_whisper_mode_2_status(target, invocation)
        }
        Command::SetPublicVftablePointOffset => {
            execute::exec_set_public_vftable_point_offset(target, invocation)
        }
        Command::SetPublicVftableRangeOffset => {
            execute::exec_set_public_vftable_range_offset(target, invocation)
        }
        Command::SetPstateLockViaMemRange => {
            execute::exec_set_pstate_lock_via_mem_range(adapter, target, invocation)
        }
        Command::SetLegacyApplicationFreqLock => {
            execute::exec_set_legacy_application_freq_lock(target, invocation)
        }
        Command::SetLegacyGpcRailOvervoltLimit => {
            execute::exec_set_legacy_gpc_rail_overvolt_limit(target, invocation)
        }
        Command::SetOvervoltUv => execute::exec_set_overvolt_uv(target, invocation),
        Command::SetPublicGpcRailVoltBoost => {
            execute::exec_set_public_gpc_rail_volt_boost(target, invocation)
        }
        Command::SetAutoboostStatus => execute::exec_set_autoboost_status(target, invocation),
        Command::ResetAutoboostStatus => execute::exec_reset_autoboost_status(target, invocation),
        Command::SetAutoboostSupport => execute::exec_set_autoboost_support(target, invocation),
        Command::SetEdid => execute::exec_set_edid(target, invocation),
        Command::ClearEdid => execute::exec_clear_edid(target, invocation),
        Command::SetLegacyFreq => execute::exec_set_legacy_freq(target, invocation),
        Command::ResetLegacyApplicationFreqLock => {
            execute::exec_reset_legacy_application_freq_lock(target)
        }
        Command::ResetFreqLock => execute::exec_reset_freq_lock(adapter, target, invocation),
        Command::ResetFanSpeed => execute::exec_reset_fan_speed(adapter, target, invocation),
        Command::ResetPublicVftableOffset => {
            execute::exec_reset_public_vftable_offset(target, invocation)
        }
        Command::ResetPublicVftableGpcLock => execute::exec_reset_public_vftable_gpc_lock(target),
        Command::ResetPrivateVftableOffset => {
            execute::exec_reset_private_vftable_offset(target, invocation)
        }
        Command::ResetPublicTgpPercent => execute::exec_reset_public_tgp_percent(target),
        Command::ResetTempLimit => execute::exec_reset_temp_limit(target, invocation),
        Command::ResetLegacyGpcRailOvervoltLimit => {
            execute::exec_reset_legacy_gpc_rail_overvolt_limit(target)
        }
        Command::ResetPstateGlobalFreqOffset => {
            execute::exec_reset_pstate_global_freq_offset(target, invocation)
        }
        Command::ResetPublicGpcRailVoltBoost => {
            execute::exec_reset_public_gpc_rail_volt_boost(target)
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
    // Faithful read by default; the flag opts into filling empty defaults
    // from the private stock table on Pascal and Turing (Turing's public V3
    // point_default is empty and delta is 0, so current − delta would echo
    // the OC'd current).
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
        (Some(0), 1, None, Some(0))
    }
}

fn clk_domain_ambiguity_for_type(entry_type: u8) -> &'static str {
    if entry_type == 0x0F {
        "record type 0x0F: freq=VALUES[2]/volt=VALUES[4] assumes the normal route (privateId!=0); the privateId==0 GPC-class layout is freq=VALUES[1]/volt=VALUES[3] and is NOT auto-detected — pass --slot N to target a raw dword explicitly"
    } else {
        "non-0x0F record: freq=VALUES[0]/volt=VALUES[1] assumes the normal route (privateId!=0); a privateId==0 layout moves freq to rec+264 (before VALUES[], not addressable via --slot) and volt to VALUES[0] and is NOT auto-detected"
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
        "measured": "plain key; fixed-slot channel reading (0x08 + 12*bit); repeated rail names use Name[bitN]",
        "inferred": "~ suffix; disambiguated reading (legacy heuristic); repeated names keep the suffix after the bracket tag",
        "ambiguous": "? suffix; excluded from sum (shared full-board offset); repeated names keep the suffix after the bracket tag",
        "unavailable": "omitted",
        "duplicate_names": "when a rail_name occurs more than once or confidence-adjusted keys collide, every occurrence keeps its own key: Name[bitN] from channel_bit, falling back to Name[ordN] (1-based occurrence order) when channel_bit is absent; if that key is already taken (duplicate same-bit or a literal rail name colliding with a generated key) a deterministic #N suffix is inserted inside the bracket (Name[bitN#2] / Name[ordN#2])",
        "sum": "power_rails_sum_w includes only the driver-declared total channel (is_total_channel=true); component/aggregate rails are listed for detail"
    })
}

fn power_rail_confidence_name(r: &Value) -> String {
    let confidence_value = r.get("confidence").cloned().unwrap_or(Value::Null);
    confidence_value
        .as_str()
        .map(str::to_string)
        .or_else(|| {
            confidence_value
                .get("bits")
                .and_then(Value::as_u64)
                .map(|b| format!("bits {b}"))
        })
        .unwrap_or_else(|| confidence_value.to_string())
}

fn power_rail_confidence_suffix(confidence_key: &str) -> &'static str {
    match confidence_key {
        "measured" => "",
        "inferred" => "~",
        _ => "?",
    }
}

fn power_rail_base_key(name: &str, confidence_key: &str) -> String {
    format!("{name}{}", power_rail_confidence_suffix(confidence_key))
}

/// Return `desired` when unused, else a deterministic non-colliding key by
/// inserting `#N` before any closing bracket (`Name[bit1]` ->
/// `Name[bit1#2]`), preserving the trailing confidence suffix.
fn power_rail_unique_key(desired: &str, suffix: &str, used: &HashSet<String>) -> String {
    if !used.contains(desired) {
        return desired.to_string();
    }
    let stem = desired.strip_suffix(suffix).unwrap_or(desired);
    let mut n = 2usize;
    loop {
        let candidate = if let Some(inner) = stem.strip_suffix(']') {
            format!("{inner}#{n}]{suffix}")
        } else {
            format!("{stem}#{n}{suffix}")
        };
        if !used.contains(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

fn summarize_power_rails(rails: &Value, draw_w: Option<f64>) -> Option<PowerRailsSummary> {
    let rail_array = rails.as_array()?;
    // Duplicate rail names occur on real descriptors (H200: InputNvvdd bits
    // 1/8, InputSram bits 2/9, OutputNvvdd bits 17/19/20). Pre-count emitted
    // (nonzero-mw) readings by rail_name and by confidence-adjusted key so a
    // collision disambiguates every occurrence instead of overwriting earlier
    // readings in the compact JSON map.
    let mut name_counts: HashMap<String, usize> = HashMap::new();
    let mut base_key_counts: HashMap<String, usize> = HashMap::new();
    for r in rail_array {
        let mw = r.get("pwr_mw").and_then(Value::as_u64).unwrap_or(0);
        if mw == 0 {
            continue;
        }
        let name = r
            .get("rail_name")
            .and_then(Value::as_str)
            .unwrap_or("UNNAMED");
        let confidence_name = power_rail_confidence_name(r);
        let confidence_key = confidence_name.to_ascii_lowercase();
        *name_counts.entry(name.to_string()).or_insert(0) += 1;
        *base_key_counts
            .entry(power_rail_base_key(name, &confidence_key))
            .or_insert(0) += 1;
    }
    let mut rail_map = serde_json::Map::new();
    let mut detail = Vec::new();
    let mut sum_w = 0.0f64;
    let mut name_ordinals: HashMap<String, usize> = HashMap::new();
    let mut used_keys: HashSet<String> = HashSet::new();
    for r in rail_array {
        let name = r
            .get("rail_name")
            .and_then(|v| v.as_str())
            .unwrap_or("UNNAMED");
        let mw = r.get("pwr_mw").and_then(Value::as_u64).unwrap_or(0);
        let watts = mw as f64 / 1000.0;
        let confidence_name = power_rail_confidence_name(r);
        let confidence_key = confidence_name.to_ascii_lowercase();
        let trusted = matches!(confidence_key.as_str(), "measured" | "inferred") && mw != 0;
        let contributes = match r.get("is_total_channel").and_then(Value::as_bool) {
            Some(is_total) => is_total && trusted,
            None => trusted,
        };
        if contributes {
            sum_w += watts;
        }
        if mw != 0 {
            let base_key = power_rail_base_key(name, &confidence_key);
            let name_count = name_counts.get(name).copied().unwrap_or(0);
            let key_count = base_key_counts.get(&base_key).copied().unwrap_or(0);
            let suffix = power_rail_confidence_suffix(&confidence_key);
            let desired = if name_count > 1 || key_count > 1 {
                let ordinal = name_ordinals.entry(name.to_string()).or_insert(0);
                *ordinal += 1;
                match r.get("channel_bit").and_then(Value::as_u64) {
                    Some(bit) => format!("{name}[bit{bit}]{suffix}"),
                    None => format!("{name}[ord{ordinal}]{suffix}"),
                }
            } else {
                base_key
            };
            // Track every emitted key: a literal unique rail name such as
            // `Foo[bit1]` can collide with a generated duplicate-name key (and
            // repeated same-channel_bit rows collide with each other). Choose a
            // deterministic fallback rather than overwriting an earlier reading.
            let key = power_rail_unique_key(&desired, suffix, &used_keys);
            used_keys.insert(key.clone());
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
fn linux_sysfs_pci_path(target: &nvoc_core::GpuTarget<'_>) -> Option<String> {
    let nvml = target.nvml().ok()?;
    let count = nvml.device_count().ok()?;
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
    addr.map(|pci| format!("/sys/bus/pci/devices/{pci}"))
}

#[cfg(target_os = "linux")]
fn linux_sysfs_pci_attrs(target: &nvoc_core::GpuTarget<'_>) -> (Option<u32>, Option<u32>) {
    let Some(base) = linux_sysfs_pci_path(target) else {
        return (None, None);
    };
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

/// Linux sysfs PCIe link capability/state for one PCI function
/// (`max_link_speed`/`max_link_width`/`current_link_speed`/`current_link_width`).
/// Speeds are stored in MT/s (sysfs reports e.g. `"8.0 GT/s PCIe"`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SysfsPciLink {
    pub max_speed_mts: Option<u32>,
    pub max_gen: Option<u32>,
    pub max_width: Option<u32>,
    pub current_speed_mts: Option<u32>,
    pub current_gen: Option<u32>,
    pub current_width: Option<u32>,
}

impl SysfsPciLink {
    // Only the Linux topology reader consumes emptiness; the struct itself is
    // shared with the cross-platform role annotation and its tests.
    #[cfg(target_os = "linux")]
    fn is_empty(&self) -> bool {
        self.max_speed_mts.is_none()
            && self.max_width.is_none()
            && self.current_speed_mts.is_none()
            && self.current_width.is_none()
    }
}

/// PCIe per-lane data rate (MT/s) → generation for the speeds sysfs can
/// report. Unknown/nonstandard rates map to None rather than a guess.
fn pcie_speed_mts_to_gen(speed_mts: u32) -> Option<u32> {
    match speed_mts {
        2500 => Some(1),
        5000 => Some(2),
        8000 => Some(3),
        16000 => Some(4),
        32000 => Some(5),
        64000 => Some(6),
        _ => None,
    }
}

fn pcie_gen_to_speed_mts(generation: u32) -> Option<u32> {
    match generation {
        1 => Some(2500),
        2 => Some(5000),
        3 => Some(8000),
        4 => Some(16000),
        5 => Some(32000),
        6 => Some(64000),
        _ => None,
    }
}

/// Parse a Linux sysfs `*_link_speed` value (`"2.5 GT/s PCIe"`,
/// `"8.0 GT/s"`, `"16.0 GT/s PCIe"`) into MT/s. Returns None for
/// `Unknown`/malformed values. Pure: also exercised by cross-platform tests.
#[cfg(any(target_os = "linux", test))]
fn parse_sysfs_link_speed(raw: &str) -> Option<u32> {
    let text = raw.trim();
    let mut parts = text.split_whitespace();
    let number = parts.next()?;
    let value: f64 = number.parse().ok()?;
    let rest = text[number.len()..].trim().to_ascii_lowercase();
    if !(rest.starts_with("gt/s") || rest.starts_with("gb/s")) {
        return None;
    }
    let mts = (value * 1000.0).round();
    if mts.is_finite() && mts > 0.0 && mts <= 1_000_000.0 {
        Some(mts as u32)
    } else {
        None
    }
}

#[cfg(target_os = "linux")]
fn read_sysfs_u32(base: &str, file: &str) -> Option<u32> {
    std::fs::read_to_string(format!("{base}/{file}"))
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .filter(|&v| v > 0)
}

#[cfg(target_os = "linux")]
fn read_sysfs_link(base: &str) -> SysfsPciLink {
    let max_speed_mts = std::fs::read_to_string(format!("{base}/max_link_speed"))
        .ok()
        .and_then(|s| parse_sysfs_link_speed(&s));
    let current_speed_mts = std::fs::read_to_string(format!("{base}/current_link_speed"))
        .ok()
        .and_then(|s| parse_sysfs_link_speed(&s));
    SysfsPciLink {
        max_speed_mts,
        max_gen: max_speed_mts.and_then(pcie_speed_mts_to_gen),
        max_width: read_sysfs_u32(base, "max_link_width"),
        current_speed_mts,
        current_gen: current_speed_mts.and_then(pcie_speed_mts_to_gen),
        current_width: read_sysfs_u32(base, "current_link_width"),
    }
}

type PcieSysfsTopology = (String, SysfsPciLink, Option<(String, SysfsPciLink)>);

/// PCI class code upper byte: 0x06 = bridge device (e.g. 0x060400 PCI-to-PCI
/// bridge, 0x060000 host bridge).
#[cfg(target_os = "linux")]
fn pci_class_is_bridge(class: u32) -> bool {
    class >> 16 == 0x06
}

/// Read the target GPU's sysfs PCIe link attributes plus its upstream PCI
/// bridge (if the canonical sysfs parent is a PCI bridge class 0x06xxxx).
#[cfg(target_os = "linux")]
fn linux_sysfs_pcie_topology(target: &nvoc_core::GpuTarget<'_>) -> Option<PcieSysfsTopology> {
    let base = linux_sysfs_pci_path(target)?;
    let gpu_bdf = Path::new(&base)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())?;
    let gpu_link = read_sysfs_link(&base);
    if gpu_link.is_empty() {
        return None;
    }
    let upstream = std::fs::canonicalize(&base)
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .and_then(|parent| {
            let class_raw = std::fs::read_to_string(parent.join("class")).ok()?;
            let class = u32::from_str_radix(class_raw.trim().trim_start_matches("0x"), 16).ok()?;
            if !pci_class_is_bridge(class) {
                return None;
            }
            let bdf = parent.file_name()?.to_string_lossy().into_owned();
            let link = read_sysfs_link(&parent.to_string_lossy());
            (!link.is_empty()).then_some((bdf, link))
        });
    Some((gpu_bdf, gpu_link, upstream))
}

#[cfg(not(target_os = "linux"))]
fn linux_sysfs_pcie_topology(_target: &nvoc_core::GpuTarget<'_>) -> Option<PcieSysfsTopology> {
    None
}

/// Compare one GetPCIEInfo record's B-side max capability against a sysfs
/// link's max speed/gen/width. Returns Some(true/false) when at least one
/// field could be compared, None when there is no usable sysfs data.
fn pcie_record_matches_link(
    record: &serde_json::Map<String, Value>,
    link: &SysfsPciLink,
) -> Option<bool> {
    let expected_gen = link
        .max_gen
        .or_else(|| link.max_speed_mts.and_then(pcie_speed_mts_to_gen));
    let expected_speed = link
        .max_speed_mts
        .or_else(|| link.max_gen.and_then(pcie_gen_to_speed_mts));
    let expected_width = link.max_width;
    if expected_gen.is_none() && expected_speed.is_none() && expected_width.is_none() {
        return None;
    }
    let rec_gen = record
        .get("gen_b")
        .and_then(Value::as_u64)
        .filter(|&g| g != 0xFFFF_FFFF);
    let rec_speed = record.get("speed_max").and_then(Value::as_u64);
    let rec_width = record.get("width_max").and_then(Value::as_u64);
    let mut compared = false;
    if let Some(expected) = expected_gen.map(u64::from)
        && let Some(actual) = rec_gen
    {
        compared = true;
        if actual != expected {
            return Some(false);
        }
    }
    if let Some(expected) = expected_speed.map(u64::from)
        && let Some(actual) = rec_speed
    {
        compared = true;
        if actual != expected {
            return Some(false);
        }
    }
    if let Some(expected) = expected_width.map(u64::from)
        && let Some(actual) = rec_width
    {
        compared = true;
        if actual != expected {
            return Some(false);
        }
    }
    compared.then_some(true)
}

/// Label `get-info`'s `pcie_info.records` by topology role using Linux sysfs
/// link capabilities. GetPCIEInfo's records are topology link entries (B side
/// = endpoint max capability, A side = current state); record order is
/// driver/topology-dependent (on PVE/QEMU the upstream root port precedes the
/// GPU endpoint). Emits per-record `role` + match booleans and a top-level
/// `pcie_link_roles` summary.
pub(crate) fn annotate_pcie_link_roles(
    value: &mut Value,
    gpu_bdf: &str,
    gpu_link: &SysfsPciLink,
    upstream: Option<(&str, &SysfsPciLink)>,
) {
    let Some(map) = value.as_object_mut() else {
        return;
    };
    let Some(pcie) = map.get_mut("pcie_info").and_then(Value::as_object_mut) else {
        return;
    };
    let Some(records) = pcie.get_mut("records").and_then(Value::as_array_mut) else {
        return;
    };
    let mut gpu_indices = Vec::new();
    let mut upstream_indices = Vec::new();
    let mut ambiguous_indices = Vec::new();
    let mut unmatched_indices = Vec::new();
    for (idx, record_value) in records.iter_mut().enumerate() {
        let Some(record) = record_value.as_object_mut() else {
            continue;
        };
        let gpu_match = pcie_record_matches_link(record, gpu_link);
        let upstream_match = upstream.and_then(|(_, link)| pcie_record_matches_link(record, link));
        let role = match (gpu_match, upstream_match) {
            (Some(true), Some(true)) => {
                ambiguous_indices.push(idx);
                "gpu_endpoint_or_upstream_bridge"
            }
            (Some(true), _) => {
                gpu_indices.push(idx);
                "gpu_endpoint"
            }
            (_, Some(true)) => {
                upstream_indices.push(idx);
                "upstream_bridge"
            }
            _ => {
                unmatched_indices.push(idx);
                "unmatched"
            }
        };
        record.insert("role".to_string(), json!(role));
        record.insert("matches_gpu_max".to_string(), json!(gpu_match));
        record.insert(
            "matches_upstream_bridge_max".to_string(),
            json!(upstream_match),
        );
    }
    let link_json = |link: &SysfsPciLink| {
        json!({
            "max_speed_mts": link.max_speed_mts,
            "max_gen": link.max_gen,
            "max_width": link.max_width,
            "current_speed_mts": link.current_speed_mts,
            "current_gen": link.current_gen,
            "current_width": link.current_width,
        })
    };
    let mut roles = json!({
        "gpu_bdf": gpu_bdf,
        "gpu_link_sysfs": link_json(gpu_link),
        "gpu_endpoint_record_indices": gpu_indices,
        "upstream_bridge_record_indices": upstream_indices,
        "ambiguous_record_indices": ambiguous_indices,
        "unmatched_record_indices": unmatched_indices,
        "role_basis": "record B-side max speed/gen/width compared with Linux sysfs max_link_* attributes",
        "note": "GetPCIEInfo records are topology link entries: B-side fields are endpoint max capability and A-side fields are current/negotiated state. Record order is not guaranteed GPU-first; use record role labels and gpu_endpoint_record_indices rather than records[0] for GPU capability. Unmatched records are not assumed to be the GPU.",
    });
    if let Some((bdf, link)) = upstream {
        roles["upstream_bdf"] = json!(bdf);
        roles["upstream_link_sysfs"] = link_json(link);
    }
    map.insert("pcie_link_roles".to_string(), roles);
}

/// One PCI BAR parsed from Linux's `/sys/bus/pci/devices/<bdf>/resource`
/// (lines 0..5 = BAR0..BAR5; line 6 is the expansion ROM and is excluded).
/// The type stays compiled everywhere (the non-Linux `linux_sysfs_bars`
/// stub references it); dead-code is allowed where the parser is gated out.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SysfsBar {
    pub index: u32,
    pub base: u64,
    pub size_bytes: u64,
    pub flags: u64,
}

/// Parse the first six lines of a sysfs `resource` file, skipping empty /
/// unassigned BARs (flags == 0 or end < start). Pure for unit tests.
#[cfg(any(target_os = "linux", test))]
fn parse_sysfs_resource(text: &str) -> Vec<SysfsBar> {
    fn hex(raw: &str) -> Option<u64> {
        let s = raw.trim().trim_start_matches("0x");
        (!s.is_empty())
            .then(|| u64::from_str_radix(s, 16).ok())
            .flatten()
    }
    let mut out = Vec::new();
    for (line_idx, line) in text.lines().enumerate().take(6) {
        let mut fields = line.split_whitespace();
        let (Some(start_raw), Some(end_raw), Some(flags_raw)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let (Some(start), Some(end), Some(flags)) = (hex(start_raw), hex(end_raw), hex(flags_raw))
        else {
            continue;
        };
        if flags == 0 || end < start {
            continue;
        }
        out.push(SysfsBar {
            index: line_idx as u32,
            base: start,
            size_bytes: end - start + 1,
            flags,
        });
    }
    out
}

/// Sysfs BAR fallback for Linux where NvAPI_GPU_GetBarInfo (0xE4B701E3) is
/// QI-absent. Reads the PCI `resource` file for the target's BDF.
#[cfg(target_os = "linux")]
pub(crate) fn linux_sysfs_bars(target: &nvoc_core::GpuTarget<'_>) -> Option<Vec<SysfsBar>> {
    let base = linux_sysfs_pci_path(target)?;
    let text = std::fs::read_to_string(format!("{base}/resource")).ok()?;
    let bars = parse_sysfs_resource(&text);
    (!bars.is_empty()).then_some(bars)
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn linux_sysfs_bars(_target: &nvoc_core::GpuTarget<'_>) -> Option<Vec<SysfsBar>> {
    None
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
    for (block, chunk) in bytes.as_chunks::<128>().0.iter().enumerate() {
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

    #[test]
    fn freqs_enum_sweep_is_gated_for_unverified_architectures() {
        // Verified/known architectures keep the documented 0..=9 sweep.
        assert_eq!(crate::execute::freqs_enum_sweep_max(false, None), Some(9));
        // Hopper/GH100, unknown or unreadable architectures skip the sweep.
        assert_eq!(crate::execute::freqs_enum_sweep_max(true, None), None);
        // Explicit NVOC_FREQ_ENUM_SWEEP opt-in overrides the gate and caps 31.
        assert_eq!(
            crate::execute::freqs_enum_sweep_max(true, Some(15)),
            Some(15)
        );
        assert_eq!(
            crate::execute::freqs_enum_sweep_max(false, Some(0)),
            Some(0)
        );
        assert_eq!(
            crate::execute::freqs_enum_sweep_max(true, Some(200)),
            Some(31)
        );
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

    #[cfg(not(target_os = "linux"))]
    #[test]
    fn linux_vbios_lane_commands_refuse_on_non_linux() {
        for command in [
            "set-vbios-payload",
            "reset-vbios-payload",
            "get-vbios-payload-status",
            "build-vbios-module",
        ] {
            let invocation = parse_args([command]).unwrap();
            let err = run_invocation(&invocation)
                .expect_err("non-Linux Linux-vbios commands must refuse")
                .to_string();
            assert!(err.contains("Linux-only"), "{command}: {err}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_vbios_patch_set_parses_options() {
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
        let set = crate::linux_vbios_lane::parse_linux_patch_set(&invocation).unwrap();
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
        let set = crate::linux_vbios_lane::parse_linux_patch_set(&invocation).unwrap();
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
            (Some(0), 1, None, Some(0))
        );
        assert!(
            clk_domain_ambiguity_for_type(0x0F).contains("privateId==0")
                && clk_domain_ambiguity_for_type(0x0F).contains("VALUES[1]")
        );
        assert!(clk_domain_ambiguity_for_type(0x0A).contains("rec+264"));
        assert!(clk_domain_ambiguity_for_type(0x0A).contains("VALUES[0]"));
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

    #[cfg(target_os = "linux")]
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
            crate::linux_vbios_lane::source_tree_driver_version(&root.join("src-tree")).as_deref(),
            Some("620.73.04")
        );
        assert_eq!(
            crate::linux_vbios_lane::installed_driver_version(&root).as_deref(),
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
                    matrix_baseline: nvoc_core::DoctorBaseline::Linux620,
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
        // 580 and Windows matched baselines pass; unverified/unmatched fail
        // closed even with no drift arrays.
        for baseline in [
            nvoc_core::DoctorBaseline::Linux580,
            nvoc_core::DoctorBaseline::Linux620,
            nvoc_core::DoctorBaseline::Linux620_70,
            nvoc_core::DoctorBaseline::Windows,
        ] {
            let mut matched = report(Some("r582_69"), vec![], vec![]);
            matched.matrix_summary.matrix_baseline = baseline;
            assert!(doctor_compat_ok(&matched), "{baseline:?}");
        }
        for baseline in [
            nvoc_core::DoctorBaseline::Linux610Unverified,
            nvoc_core::DoctorBaseline::Unmatched,
        ] {
            let mut unmatched = report(Some("r611_20"), vec![], vec![]);
            unmatched.matrix_summary.matrix_baseline = baseline;
            assert!(!doctor_compat_ok(&unmatched), "{baseline:?}");
        }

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
        assert_eq!(
            nvapi_audit_gpu(&invocation).unwrap().as_deref(),
            Some("0xF0100")
        );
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
        assert_eq!(nvapi_audit_gpu(&defaults).unwrap(), None);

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
        assert!(help.contains("every enumerated GPU sequentially"), "{help}");
        assert!(help.contains("array of per-GPU report objects"), "{help}");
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
        assert!(summary.legend.get("duplicate_names").is_some());
    }

    #[test]
    fn power_rails_summary_disambiguates_duplicate_rail_names_with_channel_bit() {
        // H200-like PowerMonitor descriptors: repeated InputNvvdd/InputSram/
        // OutputNvvdd names across distinct channel bits. Every reading must
        // survive in the compact map; only the declared total channel enters
        // the sum.
        let rails = json!([
            {"rail_name": "InputTotalBoard", "pwr_mw": 109364, "confidence": "Measured",
             "channel_bit": 0, "is_total_channel": true},
            {"rail_name": "InputNvvdd", "pwr_mw": 35773, "confidence": "Measured",
             "channel_bit": 1, "is_total_channel": false},
            {"rail_name": "InputSram", "pwr_mw": 43724, "confidence": "Measured",
             "channel_bit": 2, "is_total_channel": false},
            {"rail_name": "InputNvvdd", "pwr_mw": 3537, "confidence": "Measured",
             "channel_bit": 8, "is_total_channel": false},
            {"rail_name": "InputSram", "pwr_mw": 42427, "confidence": "Measured",
             "channel_bit": 9, "is_total_channel": false},
            {"rail_name": "OutputNvvdd", "pwr_mw": 22229, "confidence": "Measured",
             "channel_bit": 17, "is_total_channel": false},
            {"rail_name": "OutputNvvdd", "pwr_mw": 13527, "confidence": "Measured",
             "channel_bit": 19, "is_total_channel": false},
            {"rail_name": "OutputNvvdd", "pwr_mw": 13497, "confidence": "Measured",
             "channel_bit": 20, "is_total_channel": false}
        ]);
        let summary = summarize_power_rails(&rails, Some(109.389)).unwrap();
        // Sum semantics unchanged: only InputTotalBoard contributes.
        assert!((summary.sum_w - 109.364).abs() < 1e-9);
        assert_eq!(summary.detail.len(), 8);
        let rails_w = summary.rails_w.unwrap();
        assert_eq!(rails_w["InputTotalBoard"], json!(109.364));
        assert_eq!(rails_w["InputNvvdd[bit1]"], json!(35.773));
        assert_eq!(rails_w["InputNvvdd[bit8]"], json!(3.537));
        assert_eq!(rails_w["InputSram[bit2]"], json!(43.724));
        assert_eq!(rails_w["InputSram[bit9]"], json!(42.427));
        assert_eq!(rails_w["OutputNvvdd[bit17]"], json!(22.229));
        assert_eq!(rails_w["OutputNvvdd[bit19]"], json!(13.527));
        assert_eq!(rails_w["OutputNvvdd[bit20]"], json!(13.497));
        assert_eq!(rails_w.as_object().unwrap().len(), 8);
        assert!(summary.sum_note.is_none());
    }

    #[test]
    fn power_rails_summary_uses_ordinal_fallback_and_keeps_unique_keys() {
        let rails = json!([
            {"rail_name": "InputNvvdd", "pwr_mw": 1000, "confidence": "Measured"},
            {"rail_name": "InputNvvdd", "pwr_mw": 2000, "confidence": "Inferred"},
            {"rail_name": "Unique", "pwr_mw": 3000, "confidence": "Measured"},
            // Confidence-adjusted key collision between distinct raw names:
            // inferred "Foo" -> "Foo~" vs measured "Foo~" -> "Foo~".
            {"rail_name": "Foo", "pwr_mw": 4000, "confidence": "Inferred", "channel_bit": 4},
            {"rail_name": "Foo~", "pwr_mw": 5000, "confidence": "Measured", "channel_bit": 5}
        ]);
        let summary = summarize_power_rails(&rails, None).unwrap();
        let rails_w = summary.rails_w.unwrap();
        assert_eq!(rails_w["InputNvvdd[ord1]"], json!(1.0));
        assert_eq!(rails_w["InputNvvdd[ord2]~"], json!(2.0));
        assert_eq!(rails_w["Unique"], json!(3.0));
        assert_eq!(rails_w["Foo[bit4]~"], json!(4.0));
        assert_eq!(rails_w["Foo~[bit5]"], json!(5.0));
        assert_eq!(rails_w.as_object().unwrap().len(), 5);
    }

    #[test]
    fn power_rails_summary_keeps_literal_and_generated_keys_distinct() {
        // A literal unique rail named `InputNvvdd[bit1]` must not be
        // overwritten by (or overwrite) the generated key for a duplicate
        // `InputNvvdd` pair with channel_bit 1 — in either insertion order.
        let literal_first = json!([
            {"rail_name": "InputNvvdd[bit1]", "pwr_mw": 1000, "confidence": "Measured"},
            {"rail_name": "InputNvvdd", "pwr_mw": 2000, "confidence": "Measured", "channel_bit": 1},
            {"rail_name": "InputNvvdd", "pwr_mw": 3000, "confidence": "Measured", "channel_bit": 8}
        ]);
        let summary = summarize_power_rails(&literal_first, None).unwrap();
        let rails_w = summary.rails_w.unwrap();
        assert_eq!(rails_w["InputNvvdd[bit1]"], json!(1.0));
        assert_eq!(rails_w["InputNvvdd[bit1#2]"], json!(2.0));
        assert_eq!(rails_w["InputNvvdd[bit8]"], json!(3.0));
        assert_eq!(rails_w.as_object().unwrap().len(), 3);

        let generated_first = json!([
            {"rail_name": "InputNvvdd", "pwr_mw": 2000, "confidence": "Measured", "channel_bit": 1},
            {"rail_name": "InputNvvdd", "pwr_mw": 3000, "confidence": "Measured", "channel_bit": 8},
            {"rail_name": "InputNvvdd[bit1]", "pwr_mw": 1000, "confidence": "Measured"}
        ]);
        let summary = summarize_power_rails(&generated_first, None).unwrap();
        let rails_w = summary.rails_w.unwrap();
        assert_eq!(rails_w["InputNvvdd[bit1]"], json!(2.0));
        assert_eq!(rails_w["InputNvvdd[bit8]"], json!(3.0));
        assert_eq!(rails_w["InputNvvdd[bit1#2]"], json!(1.0));
        assert_eq!(rails_w.as_object().unwrap().len(), 3);

        // Duplicate same-bit rows get deterministic #N suffixes with the
        // confidence marker preserved at the end.
        let same_bit = json!([
            {"rail_name": "InputNvvdd", "pwr_mw": 1000, "confidence": "Inferred", "channel_bit": 1},
            {"rail_name": "InputNvvdd", "pwr_mw": 2000, "confidence": "Inferred", "channel_bit": 1},
            {"rail_name": "InputNvvdd", "pwr_mw": 3000, "confidence": "Inferred", "channel_bit": 1}
        ]);
        let summary = summarize_power_rails(&same_bit, None).unwrap();
        let rails_w = summary.rails_w.unwrap();
        assert_eq!(rails_w["InputNvvdd[bit1]~"], json!(1.0));
        assert_eq!(rails_w["InputNvvdd[bit1#2]~"], json!(2.0));
        assert_eq!(rails_w["InputNvvdd[bit1#3]~"], json!(3.0));
        assert_eq!(rails_w.as_object().unwrap().len(), 3);
    }

    #[test]
    fn get_power_rails_command_is_registered_read_only() {
        let inv = parse_args(["get-power-rails"]).unwrap();
        assert_eq!(inv.command, Some(Command::GetPowerRails));
        assert!(!Command::GetPowerRails.is_mutating());
        assert_eq!(Command::GetPowerRails.name(), "get-power-rails");
    }
}

#[cfg(test)]
mod sysfs_bar_tests {
    #[cfg(target_os = "linux")]
    use super::pci_class_is_bridge;
    use super::{
        SysfsPciLink, annotate_pcie_link_roles, parse_sysfs_link_speed, parse_sysfs_resource,
    };

    #[cfg(target_os = "linux")]
    #[test]
    fn pci_class_bridge_check_uses_upper_byte() {
        assert!(pci_class_is_bridge(0x06_04_00)); // PCI-to-PCI bridge
        assert!(pci_class_is_bridge(0x06_00_00)); // host bridge
        assert!(!pci_class_is_bridge(0x03_00_00)); // VGA controller
        assert!(!pci_class_is_bridge(0x00_06_04)); // wrong alignment
    }

    #[test]
    fn parses_assigned_bars_and_skips_unassigned_and_rom() {
        // Live /sys/bus/pci/devices/0000:01:00.0/resource on the RTX 2080 Ti:
        // BAR0 16 MiB, BAR1 256 MiB, BAR2/4 unassigned, BAR3 32 MiB,
        // BAR5 I/O 128 B, line 6 expansion ROM (must not be a BAR).
        let text = "80000000 80ffffff 40200\n\
                    380000000000 38000fffffff 14220c\n\
                    0 0 0\n\
                    380010000000 380011ffffff 14220c\n\
                    0 0 0\n\
                    8000 807f 40101\n\
                    81080000 810fffff 46200\n";
        let bars = parse_sysfs_resource(text);
        assert_eq!(
            bars.iter().map(|b| b.index).collect::<Vec<_>>(),
            vec![0, 1, 3, 5]
        );
        let b0 = &bars[0];
        assert_eq!(b0.base, 0x8000_0000);
        assert_eq!(b0.size_bytes, 16 * 1024 * 1024);
        assert_eq!(b0.flags, 0x40200);
        let b1 = &bars[1];
        assert_eq!(b1.base, 0x3800_0000_0000);
        assert_eq!(b1.size_bytes, 256 * 1024 * 1024);
        assert_eq!(bars[2].size_bytes, 32 * 1024 * 1024);
        assert_eq!(bars[3].index, 5);
        assert_eq!(bars[3].base, 0x8000);
        assert_eq!(bars[3].size_bytes, 128);
        // Malformed lines are ignored rather than panicking.
        assert!(parse_sysfs_resource("garbage\n").is_empty());
        assert!(parse_sysfs_resource("0 0 0\n").is_empty());
    }

    #[test]
    fn parses_sysfs_link_speeds_and_ignores_unknown() {
        assert_eq!(parse_sysfs_link_speed("2.5 GT/s PCIe\n"), Some(2500));
        assert_eq!(parse_sysfs_link_speed("5.0 GT/s PCIe"), Some(5000));
        assert_eq!(parse_sysfs_link_speed("8.0 GT/s PCIe"), Some(8000));
        assert_eq!(parse_sysfs_link_speed("16.0 GT/s PCIe"), Some(16000));
        assert_eq!(parse_sysfs_link_speed("32 GT/s"), Some(32000));
        assert_eq!(parse_sysfs_link_speed("Unknown"), None);
        assert_eq!(parse_sysfs_link_speed("8.0"), None);
        assert_eq!(parse_sysfs_link_speed("0 GT/s"), None);
    }

    #[test]
    fn annotate_pcie_roles_distinguishes_upstream_root_port_from_gpu_endpoint() {
        use serde_json::json;
        // Live PVE/TU102 V4 shape: records 0/3 = QEMU root port (gen4 x32),
        // records 1/2/4 = RTX 2080 Ti (gen3 x16); A side = current gen1 x16.
        let record = |max_speed: u32, max_gen: u32, max_width: u32| {
            json!({
                "speed_max": max_speed,
                "gen_b": max_gen,
                "width_max": max_width,
                "flags_b": 1,
                "speed_a": 2500,
                "gen_a": 1,
                "width_a": 16,
                "flags_a": 0,
            })
        };
        let mut value = json!({
            "pcie_info": {
                "version": 4,
                "stamp": 0x400B4,
                "records": [
                    record(16000, 4, 32),
                    record(8000, 3, 16),
                    record(8000, 3, 16),
                    record(16000, 4, 32),
                    record(8000, 3, 16),
                ],
            },
        });
        let gpu = SysfsPciLink {
            max_speed_mts: Some(8000),
            max_gen: Some(3),
            max_width: Some(16),
            current_speed_mts: Some(2500),
            current_gen: Some(1),
            current_width: Some(16),
        };
        let upstream = SysfsPciLink {
            max_speed_mts: Some(16000),
            max_gen: Some(4),
            max_width: Some(32),
            current_speed_mts: Some(2500),
            current_gen: Some(1),
            current_width: Some(16),
        };
        annotate_pcie_link_roles(
            &mut value,
            "0000:01:00.0",
            &gpu,
            Some(("0000:00:1c.0", &upstream)),
        );
        let records = value["pcie_info"]["records"].as_array().unwrap();
        let roles: Vec<&str> = records
            .iter()
            .map(|r| r["role"].as_str().unwrap())
            .collect();
        assert_eq!(
            roles,
            [
                "upstream_bridge",
                "gpu_endpoint",
                "gpu_endpoint",
                "upstream_bridge",
                "gpu_endpoint"
            ]
        );
        assert_eq!(records[0]["matches_gpu_max"], json!(false));
        assert_eq!(records[1]["matches_gpu_max"], json!(true));
        let summary = &value["pcie_link_roles"];
        assert_eq!(summary["gpu_bdf"], json!("0000:01:00.0"));
        assert_eq!(summary["upstream_bdf"], json!("0000:00:1c.0"));
        assert_eq!(summary["gpu_endpoint_record_indices"], json!([1, 2, 4]));
        assert_eq!(summary["upstream_bridge_record_indices"], json!([0, 3]));
        assert_eq!(summary["unmatched_record_indices"], json!([]));
        assert_eq!(summary["gpu_link_sysfs"]["max_gen"], json!(3));

        // Identical GPU/upstream capability cannot distinguish the roles:
        // both matches are reported and indices are ambiguous, not guessed GPU.
        let same = SysfsPciLink {
            max_speed_mts: Some(8000),
            max_gen: Some(3),
            max_width: Some(16),
            ..Default::default()
        };
        let mut twin = json!({
            "pcie_info": {
                "records": [record(8000, 3, 16)],
            },
        });
        annotate_pcie_link_roles(
            &mut twin,
            "0000:01:00.0",
            &same,
            Some(("0000:00:1c.0", &same)),
        );
        assert_eq!(
            twin["pcie_info"]["records"][0]["role"],
            json!("gpu_endpoint_or_upstream_bridge")
        );
        assert_eq!(
            twin["pcie_link_roles"]["ambiguous_record_indices"],
            json!([0])
        );
        assert_eq!(
            twin["pcie_link_roles"]["gpu_endpoint_record_indices"],
            json!([])
        );
    }
}
