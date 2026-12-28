//! NVAPI interface doctor — resolve the interface IDs nvoc depends on and
//! report availability, one `nvapi_QueryInterface` null-check per entry.
//!
//! Modeled on mVolt+ 0.50.5's self-inventory compat report (see
//! `docs/reverse-engineering/nvapi/mvolt-plus-nvapi-surface.md`): resolution
//! is never a call (except the Linux-only read-only driver/branch version
//! fallback below), so the probe is safe on any driver and answers "which of
//! the surfaces this build depends on did the driver stop exporting" after a
//! driver bump — the same interface-drift triage mVolt+ ships as its core
//! feature.
//!
//! Two layers:
//! * [`NvapiDoctorReport::entries`] — the fast curated summary of nvoc's write
//!   paths, dashboard read families, and the slice interfaces audited in
//!   F8/F126/F150/F151. Existing consumers can keep using
//!   `all_resolved`/`missing`/`entries`.
//! * [`NvapiDoctorReport::matrix`] — the complete 688-entry NVAPI interface
//!   matrix generated from the Linux 620.73.04 shim QI inventory (592 present:
//!   192 typed-wrapped + 400 unwrapped) plus the 96 wrapped IDs that are
//!   absent on Linux (`09-gap-fill-2-qi-matrix.json` /
//!   `09-gap-fill-2-wrapped-linux-absent.json`). Each row carries a
//!   classification so callers can distinguish expected Linux-absent nulls
//!   from true interface drift ([`NvapiDoctorMatrixSummary`]).
//!
//! IDs are the `nvid.rs` spellings; curated entries mVolt+ 0.50.5 also probes
//! keep their `(mVolt+)` suffix so a disagreement with its compat report on
//! the same machine is easy to spot.

use crate::doctor_baselines::{
    DEGRADED_GET_UUID_ID, DoctorBaseline, LINUX_580_LEGACY_EXTRA, baseline_for,
    is_absent_on_linux_580,
};
use crate::doctor_matrix::MATRIX;
use std::collections::BTreeSet;

/// `NvAPI_GetInterfaceVersionString` (Windows classic interface generation,
/// e.g. "R580"; QI NULL / -3 on Linux 620.73.04). Historically this was the
/// only source for [`NvapiDoctorReport::interface_version`].
pub const INTERFACE_VERSION_STRING_ID: u32 = 0x0105_3FA5;

/// `NvAPI_SYS_GetDriverAndBranchVersionEx` (Linux-only; present in the
/// 620.73.04 shim, returns `driver_version` "620.73.04" and `build_branch`
/// "r621_20"). Used as the read-only fallback when the classic interface
/// version string is unavailable.
pub const INTERFACE_VERSION_EX_ID: u32 = 0xBF75_A81E;

/// Platform family used to decide which matrix rows are expected to resolve.
///
/// The 688-row [`MATRIX`] is generated from the Linux 620.73.04 shim, so the
/// raw row classification alone cannot be used as an expectation on Windows:
/// most `LinuxAbsent` IDs are Windows interfaces, while
/// `NvAPI_SYS_GetDriverAndBranchVersionEx` exists only on Linux.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DoctorPlatform {
    /// Linux (the reference host for the shim matrix and GB10 expectations).
    #[default]
    Linux,
    /// Windows desktop drivers (expects wrapped/unwrapped IDs except curated
    /// Linux-only interfaces; Linux-absent rows are optional).
    Windows,
    /// Any other host: treated like Windows (no Linux shim assumptions).
    Other,
}

impl DoctorPlatform {
    /// Host platform this build is running on.
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "linux") {
            Self::Linux
        } else {
            Self::Other
        }
    }

    /// Stable lowercase label for JSON/human output.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Linux => "linux",
            Self::Windows => "windows",
            Self::Other => "other",
        }
    }

    /// True on the Linux reference host where the 620 shim expectations apply.
    pub fn is_linux(self) -> bool {
        matches!(self, Self::Linux)
    }
}

/// IDs that exist only in the Linux NVAPI shim and are expected to be absent
/// on Windows. The two unnamed NDA GET/SET companion IIDs are present in the
/// Linux 610/620/580 QI tables and documented as Linux-only in the version
/// coverage audit; they are absent from Windows R610.74 and 621.01 QI tables.
/// Keep this list curated; the full matrix remains the Linux shim inventory.
pub const LINUX_ONLY_INTERFACE_IDS: &[u32] = &[
    INTERFACE_VERSION_EX_ID,
    0x4E0B_05ED, // Unknown_4E0B05ED (Linux NDA device/platform GET)
    0x7B96_81DA, // Unknown_7B9681DA (Linux NDA device/platform SET)
];

/// True when `id` is a curated Linux-only NVAPI interface.
pub fn is_linux_only_interface(id: u32) -> bool {
    LINUX_ONLY_INTERFACE_IDS.contains(&id)
}

/// Platform-specific expectation for one matrix row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NvapiExpectedResolution {
    /// Must resolve on this platform; failure is unexpected drift.
    Present,
    /// Platform-optional (e.g. Linux-absent rows on Windows): neither
    /// resolution nor absence is drift.
    Optional,
    /// Must not resolve on this platform; resolution is unexpected drift.
    Absent,
}

/// Expected resolution for a matrix row on `platform`.
pub fn expected_resolution(
    id: u32,
    classification: NvapiInterfaceClass,
    platform: DoctorPlatform,
) -> NvapiExpectedResolution {
    if is_linux_only_interface(id) && !platform.is_linux() {
        return NvapiExpectedResolution::Absent;
    }
    match classification {
        NvapiInterfaceClass::Wrapped | NvapiInterfaceClass::Unwrapped => {
            NvapiExpectedResolution::Present
        }
        NvapiInterfaceClass::LinuxAbsent => {
            if platform.is_linux() {
                NvapiExpectedResolution::Absent
            } else {
                NvapiExpectedResolution::Optional
            }
        }
    }
}

/// Baseline-aware expectation used internally by the report summary. On the
/// Linux 580 baseline the 49 620-matrix rows absent from the 580 shim are
/// optional (48 newer surface rows + the degraded GetUUID gap) while the 543
/// shared rows remain required and the 96 LinuxAbsent rows remain absent.
/// Linux 610/unmatched baselines have no per-ID manifest, so every row is
/// optional and the report fails closed through the baseline status instead
/// of fabricating 620 drift.
fn expected_resolution_for_baseline(
    id: u32,
    classification: NvapiInterfaceClass,
    platform: DoctorPlatform,
    baseline: DoctorBaseline,
) -> NvapiExpectedResolution {
    match baseline {
        DoctorBaseline::Linux580 => {
            if is_absent_on_linux_580(id) {
                NvapiExpectedResolution::Optional
            } else {
                expected_resolution(id, classification, platform)
            }
        }
        DoctorBaseline::Linux620 | DoctorBaseline::Linux620_70 | DoctorBaseline::Windows => {
            expected_resolution(id, classification, platform)
        }
        DoctorBaseline::Linux610Unverified | DoctorBaseline::Unmatched => {
            NvapiExpectedResolution::Optional
        }
    }
}

/// Classification of one interface in the complete doctor matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NvapiInterfaceClass {
    /// A typed nvapi-rs sys wrapper exists and the Linux 620.73.04 shim
    /// exports the ID (expected QI-resolved on Linux 620).
    Wrapped,
    /// Present in the Linux 620.73.04 shim without a pre-existing typed sys
    /// wrapper (raw/QI-only surface, or a raw sys wrapper added during the
    /// remediation pass). Expected QI-resolved on Linux 620.
    Unwrapped,
    /// A wrapped ID absent from the Linux 620.73.04 shim (expected QI NULL /
    /// `-3` on Linux; Windows-only or otherwise unimplemented there).
    LinuxAbsent,
}

impl NvapiInterfaceClass {
    /// Stable lowercase label for JSON/human output.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Wrapped => "wrapped",
            Self::Unwrapped => "unwrapped",
            Self::LinuxAbsent => "linux_absent",
        }
    }

    /// True when a typed sys wrapper exists (`Wrapped` or `LinuxAbsent`).
    pub fn is_wrapped(self) -> bool {
        !matches!(self, Self::Unwrapped)
    }

    /// True when the ID is expected to resolve in the Linux 620.73.04 shim
    /// (`Wrapped`/`Unwrapped`); false for `LinuxAbsent`.
    pub fn expected_on_linux620(self) -> bool {
        !matches!(self, Self::LinuxAbsent)
    }
}

/// One curated interface probe result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NvapiDoctorEntry {
    /// Human-facing interface name (the `nvid.rs` spelling; curated entries
    /// keep their historical `(mVolt+)` suffix).
    pub name: &'static str,
    /// 32-bit QueryInterface selector.
    pub id: u32,
    /// `true` iff the loaded driver returned a handler for the ID.
    pub resolved: bool,
    /// Matrix family label (`Initialize`, `GPU`, `Clock`, …).
    pub family: &'static str,
    /// Matrix classification of the ID.
    pub classification: NvapiInterfaceClass,
}

/// One row of the complete doctor matrix with the live resolution result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NvapiDoctorMatrixEntry {
    /// Interface name (from the shim audit table).
    pub name: &'static str,
    /// 32-bit QueryInterface selector.
    pub id: u32,
    /// Audit family label.
    pub family: &'static str,
    /// Wrapped / unwrapped / Linux-absent classification.
    pub classification: NvapiInterfaceClass,
    /// `true` iff the loaded driver returned a handler for the ID.
    pub resolved: bool,
    /// `true` iff the ID is also in the curated summary.
    pub curated: bool,
}

/// Drift-triage counters over the complete interface matrix.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NvapiDoctorMatrixSummary {
    /// Total matrix rows (688 for the Linux 620.73.04 inventory).
    pub total: usize,
    /// Rows whose QI probe returned a non-null handler.
    pub resolved: usize,
    /// Rows classified `Wrapped` (typed sys wrapper + shim-present).
    pub wrapped: usize,
    /// Rows classified `Unwrapped` (shim-present, no pre-existing typed sys wrapper).
    pub unwrapped: usize,
    /// Rows classified `LinuxAbsent` (wrapped but absent from the Linux 620 shim).
    pub linux_absent: usize,
    /// Rows expected to resolve on the active platform. On Linux this is the
    /// 592-row 620 shim surface (`Wrapped` + `Unwrapped`); on Windows it
    /// excludes curated Linux-only IDs.
    pub shim_total: usize,
    /// Expected-on-platform rows that resolved.
    pub shim_resolved: usize,
    /// `LinuxAbsent` rows that resolved (Linux: unexpected surface growth;
    /// Windows/non-Linux: informational optional rows).
    pub linux_absent_resolved: usize,
    /// Expected-on-platform IDs that did NOT resolve — true interface drift.
    pub unexpected_missing: Vec<&'static str>,
    /// IDs expected absent on the active platform that resolved — new/changed
    /// driver surface (Linux: `LinuxAbsent` rows; Windows: Linux-only IDs).
    pub unexpected_present: Vec<&'static str>,
    /// Selected driver-version baseline for this summary.
    pub matrix_baseline: DoctorBaseline,
    /// Total baseline-required IDs (`shim_total + legacy_extra_expected`):
    /// 547 on Linux 580 (543 shared matrix + 4 legacy), 592 on Linux
    /// 620.73.04, 596 on Linux 620.70.10 (592 matrix + 4 legacy), 589 on
    /// Windows; 0 when no baseline is matched.
    pub baseline_expected: usize,
    /// Baseline-required IDs that resolved (547 / 592 / 596 / 589 when
    /// healthy; 0 when no baseline is matched).
    pub baseline_resolved: usize,
    /// 620-matrix rows absent from the Linux 580 shim (48 informational
    /// Unwrapped IDs; excludes `NvAPI_GPU_GetUUID`, reported as degraded).
    pub newer_surface_missing: Vec<&'static str>,
    /// Known degraded 580 surface gaps: `NvAPI_GPU_GetUUID` by default.
    pub degraded_missing: Vec<&'static str>,
    /// Legacy `NvAPI_Unnamed_*` extras expected to resolve (4 on Linux 580
    /// and Linux 620.70.10; 0 on Linux 620.73.04 / Windows / unknown
    /// baselines).
    pub legacy_extra_expected: usize,
    /// Legacy extras that resolved (informational on Linux 620.73.04 /
    /// Windows).
    pub legacy_extra_resolved: usize,
    /// Expected legacy extras that did NOT resolve (drift on Linux 580 and
    /// Linux 620.70.10).
    pub legacy_extra_missing: Vec<&'static str>,
}

/// Full doctor report: interface generation + curated summary + full matrix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NvapiDoctorReport {
    /// Interface generation marker. Prefers
    /// `NvAPI_GetInterfaceVersionString` (e.g. "R580"); when that ID is
    /// absent (Linux 620), falls back to the read-only Linux-only
    /// `NvAPI_SYS_GetDriverAndBranchVersionEx` as
    /// `"<build_branch> (driver <driver_version>)"`. `None` only when both
    /// sources fail/are empty (then [`Self::load_error`] explains why).
    pub interface_version: Option<String>,
    /// Which interface supplied [`Self::interface_version`]:
    /// `"NvAPI_GetInterfaceVersionString"`,
    /// `"NvAPI_SYS_GetDriverAndBranchVersionEx"`, or `None`.
    pub interface_version_source: Option<&'static str>,
    /// Non-fatal version-probe note: the primary source failed and the
    /// fallback supplied the version (or both returned empty strings).
    pub interface_version_warning: Option<String>,
    /// Driver version string from the Linux-only
    /// `NvAPI_SYS_GetDriverAndBranchVersionEx` fallback (e.g. "620.73.04").
    pub driver_version: Option<String>,
    /// Driver build branch from the same fallback (e.g. "r621_20").
    pub build_branch: Option<String>,
    /// Loader/init/version failure detail, set when [`Self::interface_version`]
    /// is `None`.
    pub load_error: Option<String>,
    /// Platform whose expectations gate [`Self::matrix_summary`].
    pub platform: DoctorPlatform,
    /// Curated summary probes (fast, compatibility-preserving shape).
    pub entries: Vec<NvapiDoctorEntry>,
    /// Complete 688-entry interface matrix (sorted by ID).
    pub matrix: Vec<NvapiDoctorMatrixEntry>,
    /// Drift-triage summary over `matrix`.
    pub matrix_summary: NvapiDoctorMatrixSummary,
}

impl NvapiDoctorReport {
    /// True when every curated entry resolved — a quick gate for callers
    /// (kept for compatibility; includes Linux-absent curated entries, so on
    /// Linux this is normally false). Use
    /// [`Self::all_expected_resolved`] to ignore expected Linux-absent IDs.
    pub fn all_resolved(&self) -> bool {
        self.entries.iter().all(|e| e.resolved)
    }

    /// Names of the curated interfaces the loaded driver does NOT export.
    pub fn missing(&self) -> Vec<&'static str> {
        self.entries
            .iter()
            .filter(|e| !e.resolved)
            .map(|e| e.name)
            .collect()
    }

    /// Names of curated entries expected on the active platform that did not
    /// resolve (on Linux this ignores expected `LinuxAbsent` curated entries;
    /// on Windows it ignores curated Linux-only entries and Linux-absent
    /// optional rows).
    pub fn expected_missing(&self) -> Vec<&'static str> {
        let baseline = self.matrix_summary.matrix_baseline;
        self.entries
            .iter()
            .filter(|e| {
                expected_resolution_for_baseline(e.id, e.classification, self.platform, baseline)
                    == NvapiExpectedResolution::Present
                    && !e.resolved
            })
            .map(|e| e.name)
            .collect()
    }

    /// True when every matrix entry expected on the active platform resolved
    /// (expected-absent/optional entries are allowed to be null). Drift where
    /// an expected-absent ID resolved is reported separately by
    /// [`Self::matrix_drift`]. Unverified/unmatched baselines fail closed.
    pub fn all_expected_resolved(&self) -> bool {
        self.matrix_summary.matrix_baseline.is_matched()
            && self.matrix_summary.unexpected_missing.is_empty()
    }

    /// True when the live QI table deviates from the platform-aware matrix
    /// expectations in either direction.
    pub fn matrix_drift(&self) -> bool {
        !self.matrix_summary.unexpected_missing.is_empty()
            || !self.matrix_summary.unexpected_present.is_empty()
    }

    /// Names of every matrix entry that did not resolve, in matrix (ID) order.
    pub fn matrix_missing(&self) -> Vec<&'static str> {
        self.matrix
            .iter()
            .filter(|e| !e.resolved)
            .map(|e| e.name)
            .collect()
    }
}

/// Curated (name, ID) probe list: nvoc's write paths, dashboard read
/// families, and the F8/F126/F150 slice interfaces. `(mVolt+)` marks
/// interfaces mVolt+ 0.50.5 also resolves, so its compat report doubles as a
/// second opinion on the same machine. Every ID must exist in the generated
/// [`MATRIX`] (enforced by tests).
static PROBES: &[(&str, u32)] = &[
    // --- init / enumeration -------------------------------------------------
    ("NvAPI_Initialize", 0x0150_E828),
    ("NvAPI_EnumPhysicalGPUs", 0xE5AC_921F),
    // --- interface version (classic + Linux-only fallback) ------------------
    ("NvAPI_GetInterfaceVersionString", 0x0105_3FA5),
    ("NvAPI_SYS_GetDriverAndBranchVersionEx", 0xBF75_A81E),
    // --- GPU identity (mVolt+ plain table) ----------------------------------
    ("NvAPI_GPU_GetFullName (mVolt+)", 0xCEEE_8E9F),
    ("NvAPI_GPU_GetVbiosVersionString (mVolt+)", 0xA561_FD7D),
    ("NvAPI_GPU_GetPCIIdentifiers (mVolt+)", 0x2DDF_B66E),
    ("NvAPI_GPU_GetBusId (mVolt+)", 0x1BE0_B8E5),
    ("NvAPI_GPU_GetBusSlotId (mVolt+)", 0x2A0A_350F),
    ("NvAPI_GPU_GetArchInfo (mVolt+)", 0xD826_5D24),
    ("NvAPI_GPU_GetPhysicalFrameBufferSize (mVolt+)", 0x46FB_EB03),
    // --- F8 slice interfaces: identity / memory / display / VBIOS / ECC -----
    ("NvAPI_GPU_GetGPUType", 0xC33B_AEB1),
    ("NvAPI_GPU_GetSystemType", 0xBAAA_BFCC),
    ("NvAPI_GPU_GetIRQ", 0xE471_5417),
    ("NvAPI_GPU_GetMemoryInfo", 0x07F9_B368),
    ("NvAPI_GPU_GetMemoryInfoEx", 0xC059_9498),
    ("NvAPI_GPU_GetRamBankCount", 0x1707_3A3C),
    ("NvAPI_GPU_GetActiveOutputs", 0xE3E8_9B6F),
    ("NvAPI_GPU_GetConnectedDisplayIds", 0x0078_DBA2),
    ("NvAPI_GPU_GetAllDisplayIds", 0x7852_10A2),
    ("NvAPI_GPU_GetEDID", 0x37D3_2E69),
    ("NvAPI_GPU_SetEDID", 0xE83D_6456),
    ("NvAPI_I2CRead", 0x2FDE_12C5),
    ("NvAPI_I2CReadEx", 0x4D7B_0709),
    ("NvAPI_I2CWrite", 0xE812_EB07),
    ("NvAPI_I2CWriteEx", 0x283A_C65A),
    ("NvAPI_GPU_GetVbiosImage", 0xFC13_EE11),
    ("NvAPI_GPU_GetVbiosStatusString", 0x8011_C22C),
    ("NvAPI_GPU_GetVbiosSecurityInfo", 0x8D3A_C6B9),
    ("NvAPI_GPU_SetECCConfiguration", 0x1CF6_39D9),
    ("NvAPI_GPU_GetECCErrorInfo", 0xC71F_85A6),
    ("NvAPI_GPU_ResetECCErrorInfo", 0xC02E_EC20),
    ("NvAPI_GPU_GetComputeCapabilities", 0xB7BC_F50D),
    ("NvAPI_GetDriverModel", 0x25EE_B2C4),
    ("NvAPI_RestartDisplayDriver", 0xB4B2_6B65),
    // --- pstates 2.0 (public + private delta table) --------------------------
    ("NvAPI_GPU_GetPstates20 (mVolt+)", 0x6FF8_1213),
    ("NvAPI_GPU_SetPstates20 (mVolt+)", 0x0F4D_AE6B),
    ("NvAPI_GPU_GetPstates20Private", 0xC5DD_F56E),
    ("NvAPI_GPU_SetPstates20Private", 0x4C0B_519A),
    ("NvAPI_GPU_SetForcePstate", 0x025B_FB10),
    ("NvAPI_GPU_GetCurrentPstate (mVolt+)", 0x927D_A4F6),
    // --- V/F curve / clock offsets (core OC surface) -------------------------
    (
        "NvAPI_GPU_ClockClientClkDomainsGetInfo (mVolt+)",
        0x64B4_3A6A,
    ),
    (
        "NvAPI_GPU_ClockClientClkVfPointsGetInfo (mVolt+)",
        0x507B_4B59,
    ),
    (
        "NvAPI_GPU_ClockClientClkVfPointsGetStatus (mVolt+)",
        0x2153_7AD4,
    ),
    (
        "NvAPI_GPU_ClockClientClkVfPointsGetControl (mVolt+)",
        0x23F1_B133,
    ),
    (
        "NvAPI_GPU_ClockClientClkVfPointsSetControl (mVolt+)",
        0x0733_E009,
    ),
    ("NvAPI_GPU_PerfClientLimitsGetStatus (mVolt+)", 0xE440_B867),
    ("NvAPI_GPU_PerfClientLimitsSetStatus (mVolt+)", 0x3944_2CFB),
    ("NvAPI_GPU_GetAllClocks (mVolt+)", 0x1BD6_9F49),
    ("NvAPI_GPU_ClockClkDomainsGetControl (mVolt+)", 0xF589_38F5),
    ("NvAPI_GPU_ClockClkDomainsSetControl (mVolt+)", 0xD14B_69CF),
    ("NvAPI_GPU_ClockClkDomainsMeasureFreq (mVolt+)", 0x527F_C458),
    // --- PerfVFE + core voltage (F126 slice coverage) ------------------------
    ("NvAPI_GPU_GetCoreVoltage", 0x5833_7FA3),
    ("NvAPI_GPU_GetCoreVoltageControl", 0xA91F_88EB),
    ("NvAPI_GPU_SetCoreVoltageControl", 0xDC2B_D4A6),
    ("NvAPI_GPU_PerfVfeEquGetInfo", 0x8D49_471C),
    ("NvAPI_GPU_PerfVfeEquGetControl", 0x4C75_C9FE),
    ("NvAPI_GPU_PerfVfeEquSetControl", 0x68B7_98C4),
    ("NvAPI_GPU_PerfVfeVarGetInfo", 0xB9DA_41D6),
    ("NvAPI_GPU_PerfVfeVarGetControl", 0x5D38_7298),
    ("NvAPI_GPU_PerfVfeVarSetControl", 0x79FA_23A2),
    // --- power / TGP ---------------------------------------------------------
    ("NvAPI_GPU_ClientPowerPoliciesGetInfo (mVolt+)", 0x3420_6D86),
    (
        "NvAPI_GPU_ClientPowerPoliciesGetStatus (mVolt+)",
        0x7091_6171,
    ),
    (
        "NvAPI_GPU_ClientPowerPoliciesSetStatus (mVolt+)",
        0xAD95_F5ED,
    ),
    ("NvAPI_GPU_ClientTgpWattGetStatus", 0x8B3E_7343),
    ("NvAPI_GPU_ClientTgpWattSetStatus", 0xAFFC_2279),
    (
        "NvAPI_GPU_ClientPowerTopologyGetStatus (mVolt+)",
        0xEDCF_624E,
    ),
    ("NvAPI_GPU_PowerMonitorGetInfo (mVolt+)", 0xC12E_B19E),
    ("NvAPI_GPU_PowerMonitorGetStatus (mVolt+)", 0xF402_38EF),
    // --- thermal -------------------------------------------------------------
    ("NvAPI_GPU_GetThermalSettings", 0xE364_0A56),
    ("NvAPI_GPU_ClientThermalPoliciesGetInfo", 0x0D25_8BB5),
    ("NvAPI_GPU_ClientThermalPoliciesGetStatus", 0xE9C4_25A1),
    ("NvAPI_GPU_ClientThermalPoliciesSetStatus", 0x34C0_B13D),
    ("NvAPI_GPU_GetPerfDecreaseInfo (mVolt+)", 0x7F7F_4600),
    // --- voltage rails / boost / devices (melonVolt family) ------------------
    ("NvAPI_GPU_VoltVoltRailsGetInfo (mVolt+)", 0x2C73_AFDC),
    ("NvAPI_GPU_VoltVoltRailsGetControl (mVolt+)", 0xA307_0DB0),
    ("NvAPI_GPU_VoltVoltRailsGetStatus (mVolt+)", 0x5D06_34EE),
    ("NvAPI_GPU_VoltVoltRailsSetControl (mVolt+)", 0x87C5_5C8A),
    ("NvAPI_GPU_ClientVoltRailsGetControl", 0x9DF2_3CA1),
    ("NvAPI_GPU_ClientVoltRailsGetStatus", 0x465F_9BCF),
    ("NvAPI_GPU_ClientVoltRailsSetControl", 0xB930_6D9B),
    ("NvAPI_GPU_VoltVoltDevicesGetInfo", 0xA38A_CF9D),
    // --- fan -----------------------------------------------------------------
    ("NvAPI_GPU_ClientFanCoolersGetInfo (mVolt+)", 0xFB85_B01E),
    ("NvAPI_GPU_ClientFanCoolersGetStatus (mVolt+)", 0x35AE_D5E8),
    ("NvAPI_GPU_ClientFanCoolersGetControl (mVolt+)", 0x814B_209F),
    ("NvAPI_GPU_ClientFanCoolersSetControl (mVolt+)", 0xA589_71A5),
    // --- ADC sense devices (rail-voltage telemetry) ---------------------------
    ("NvAPI_GPU_ClockAdcDevicesGetInfo (mVolt+)", 0x6878_9E2A),
    ("NvAPI_GPU_ClockAdcDevicesGetStatus (mVolt+)", 0x43D9_B26A),
    // --- clock topology (research-grade; GET only in nvoc) --------------------
    ("NvAPI_GPU_ClockClkPropTopRelsGetInfo (mVolt+)", 0xE826_E4F0),
    (
        "NvAPI_GPU_ClockClkPropTopRelsGetControl (mVolt+)",
        0xCBFF_71D0,
    ),
];

/// Result of resolving the driver/interface version string.
struct InterfaceVersionResolution {
    interface_version: Option<String>,
    interface_version_source: Option<&'static str>,
    interface_version_warning: Option<String>,
    driver_version: Option<String>,
    build_branch: Option<String>,
    load_error: Option<String>,
}

fn clean_version_string(raw: &str) -> String {
    raw.trim_matches(|c: char| c == '\0' || c.is_whitespace())
        .to_string()
}

/// Resolve the interface version robustly:
/// 1. Prefer `NvAPI_GetInterfaceVersionString` (classic Rxxx generation).
/// 2. If it fails or is empty, try the Linux-only read-only
///    `NvAPI_SYS_GetDriverAndBranchVersionEx` (`driver_version` +
///    `build_branch`) and synthesize `"<branch> (driver <version>)"`.
/// 3. If both fail, report `interface_version = None` plus a combined
///    `load_error` (explicitly unavailable instead of a bare null).
///
/// The fallback closure is only invoked when the primary source fails.
fn resolve_interface_version(
    primary: Result<String, String>,
    fallback: impl FnOnce() -> Result<(String, String), String>,
) -> InterfaceVersionResolution {
    let primary = primary.and_then(|raw| {
        let cleaned = clean_version_string(&raw);
        if cleaned.is_empty() {
            Err("empty version string".to_string())
        } else {
            Ok(cleaned)
        }
    });
    match primary {
        Ok(version) => InterfaceVersionResolution {
            interface_version: Some(version),
            interface_version_source: Some("NvAPI_GetInterfaceVersionString"),
            interface_version_warning: None,
            driver_version: None,
            build_branch: None,
            load_error: None,
        },
        Err(primary_err) => match fallback() {
            Ok((driver_version, build_branch)) => {
                let driver_version = clean_version_string(&driver_version);
                let build_branch = clean_version_string(&build_branch);
                let version = match (build_branch.is_empty(), driver_version.is_empty()) {
                    (false, false) => Some(format!("{build_branch} (driver {driver_version})")),
                    (false, true) => Some(build_branch.clone()),
                    (true, false) => Some(driver_version.clone()),
                    (true, true) => None,
                };
                let driver_version = (!driver_version.is_empty()).then_some(driver_version);
                let build_branch = (!build_branch.is_empty()).then_some(build_branch);
                match version {
                    Some(version) => InterfaceVersionResolution {
                        interface_version: Some(version),
                        interface_version_source: Some("NvAPI_SYS_GetDriverAndBranchVersionEx"),
                        interface_version_warning: Some(format!(
                            "NvAPI_GetInterfaceVersionString unavailable ({primary_err}); interface version derived from NvAPI_SYS_GetDriverAndBranchVersionEx"
                        )),
                        driver_version,
                        build_branch,
                        load_error: None,
                    },
                    None => InterfaceVersionResolution {
                        interface_version: None,
                        interface_version_source: None,
                        interface_version_warning: None,
                        driver_version,
                        build_branch,
                        load_error: Some(format!(
                            "NvAPI_GetInterfaceVersionString failed ({primary_err}); NvAPI_SYS_GetDriverAndBranchVersionEx returned empty version strings"
                        )),
                    },
                }
            }
            Err(fallback_err) => InterfaceVersionResolution {
                interface_version: None,
                interface_version_source: None,
                interface_version_warning: None,
                driver_version: None,
                build_branch: None,
                load_error: Some(format!(
                    "NvAPI_GetInterfaceVersionString failed ({primary_err}); NvAPI_SYS_GetDriverAndBranchVersionEx failed ({fallback_err})"
                )),
            },
        },
    }
}

/// QI resolution cache shared by the curated summary and full matrix. Once
/// `nvapi_QueryInterface` proves the NVAPI library itself is missing, avoid
/// retrying the failing dynamic load for every remaining matrix row.
struct ProbeCache {
    resolved: std::collections::BTreeMap<u32, bool>,
    library_unavailable: bool,
}

impl ProbeCache {
    fn new() -> Self {
        Self {
            resolved: std::collections::BTreeMap::new(),
            library_unavailable: false,
        }
    }

    fn resolve(&mut self, id: u32) -> bool {
        if let Some(&resolved) = self.resolved.get(&id) {
            return resolved;
        }
        let resolved = if self.library_unavailable {
            false
        } else {
            match ::nvapi::sys::nvapi::nvapi_QueryInterface(id) {
                Ok(_) => true,
                Err(::nvapi::Status::LibraryNotFound) => {
                    self.library_unavailable = true;
                    false
                }
                Err(_) => false,
            }
        };
        self.resolved.insert(id, resolved);
        resolved
    }
}

fn matrix_entry_by_id(
    matrix: &[NvapiDoctorMatrixEntry],
    id: u32,
) -> Option<&NvapiDoctorMatrixEntry> {
    matrix
        .binary_search_by_key(&id, |entry| entry.id)
        .ok()
        .map(|index| &matrix[index])
}

fn summarize_matrix(
    matrix: &[NvapiDoctorMatrixEntry],
    platform: DoctorPlatform,
    baseline: DoctorBaseline,
    legacy_resolved: &[(&'static str, bool)],
) -> NvapiDoctorMatrixSummary {
    let mut summary = NvapiDoctorMatrixSummary {
        total: matrix.len(),
        matrix_baseline: baseline,
        ..Default::default()
    };
    for entry in matrix {
        match entry.classification {
            NvapiInterfaceClass::Wrapped => summary.wrapped += 1,
            NvapiInterfaceClass::Unwrapped => summary.unwrapped += 1,
            NvapiInterfaceClass::LinuxAbsent => summary.linux_absent += 1,
        }
        if entry.resolved {
            summary.resolved += 1;
            if entry.classification == NvapiInterfaceClass::LinuxAbsent {
                summary.linux_absent_resolved += 1;
            }
        }
        match expected_resolution_for_baseline(entry.id, entry.classification, platform, baseline) {
            NvapiExpectedResolution::Present => {
                summary.shim_total += 1;
                if entry.resolved {
                    summary.shim_resolved += 1;
                    summary.baseline_resolved += 1;
                } else {
                    summary.unexpected_missing.push(entry.name);
                }
            }
            NvapiExpectedResolution::Absent => {
                if entry.resolved {
                    summary.unexpected_present.push(entry.name);
                }
            }
            NvapiExpectedResolution::Optional => {
                if baseline.is_linux_580() && is_absent_on_linux_580(entry.id) && !entry.resolved {
                    if entry.id == DEGRADED_GET_UUID_ID {
                        summary.degraded_missing.push(entry.name);
                    } else {
                        summary.newer_surface_missing.push(entry.name);
                    }
                }
            }
        }
    }
    for &(name, resolved) in legacy_resolved {
        if resolved {
            summary.legacy_extra_resolved += 1;
        }
        if baseline.expects_legacy_extras() {
            summary.legacy_extra_expected += 1;
            if resolved {
                summary.baseline_resolved += 1;
            } else {
                summary.legacy_extra_missing.push(name);
                summary.unexpected_missing.push(name);
            }
        }
    }
    if baseline.is_matched() {
        summary.baseline_expected = summary.shim_total + summary.legacy_extra_expected;
    }
    summary
}

/// Build a report from a resolved version block and an arbitrary QI resolver.
/// Pure apart from the injected resolver (unit-testable without NVAPI). Uses
/// the host platform for matrix expectations.
fn build_report(
    resolution: InterfaceVersionResolution,
    resolve: impl FnMut(u32) -> bool,
) -> NvapiDoctorReport {
    build_report_for_platform(resolution, DoctorPlatform::current(), resolve)
}

/// Platform-explicit variant of [`build_report`] for tests and cross-platform
/// diagnostics.
fn build_report_for_platform(
    resolution: InterfaceVersionResolution,
    platform: DoctorPlatform,
    resolve: impl FnMut(u32) -> bool,
) -> NvapiDoctorReport {
    let baseline = baseline_for(
        platform,
        resolution.driver_version.as_deref(),
        resolution.build_branch.as_deref(),
    );
    build_report_for_platform_with_baseline(resolution, platform, baseline, resolve)
}

fn build_report_for_platform_with_baseline(
    resolution: InterfaceVersionResolution,
    platform: DoctorPlatform,
    baseline: DoctorBaseline,
    mut resolve: impl FnMut(u32) -> bool,
) -> NvapiDoctorReport {
    let matrix: Vec<NvapiDoctorMatrixEntry> = MATRIX
        .iter()
        .map(
            |&(name, id, family, classification)| NvapiDoctorMatrixEntry {
                name,
                id,
                family,
                classification,
                resolved: resolve(id),
                curated: false,
            },
        )
        .collect();
    let curated_ids: BTreeSet<u32> = PROBES.iter().map(|&(_, id)| id).collect();
    let matrix: Vec<NvapiDoctorMatrixEntry> = matrix
        .into_iter()
        .map(|mut entry| {
            entry.curated = curated_ids.contains(&entry.id);
            entry
        })
        .collect();
    let entries: Vec<NvapiDoctorEntry> = PROBES
        .iter()
        .map(|&(name, id)| {
            let row = matrix_entry_by_id(&matrix, id);
            NvapiDoctorEntry {
                name,
                id,
                resolved: row.map(|r| r.resolved).unwrap_or(false),
                family: row.map(|r| r.family).unwrap_or("Unknown"),
                classification: row
                    .map(|r| r.classification)
                    .unwrap_or(NvapiInterfaceClass::Unwrapped),
            }
        })
        .collect();
    let legacy_resolved: Vec<(&'static str, bool)> = LINUX_580_LEGACY_EXTRA
        .iter()
        .map(|&(name, id)| (name, resolve(id)))
        .collect();
    let matrix_summary = summarize_matrix(&matrix, platform, baseline, &legacy_resolved);
    NvapiDoctorReport {
        interface_version: resolution.interface_version,
        interface_version_source: resolution.interface_version_source,
        interface_version_warning: resolution.interface_version_warning,
        driver_version: resolution.driver_version,
        build_branch: resolution.build_branch,
        load_error: resolution.load_error,
        platform,
        entries,
        matrix,
        matrix_summary,
    }
}

/// Run the probe. Initializes NVAPI exactly once (the same explicit-init gate
/// every GPU call goes through), resolves the interface/driver version
/// (falling back to the Linux-only read-only Ex wrapper), then resolves each
/// unique ID once via `nvapi_QueryInterface`. No resolved handler other than
/// the read-only version fallback is called, so this is safe on any driver,
/// any GPU, and with no GPU present at all.
pub fn nvapi_doctor_report() -> NvapiDoctorReport {
    let primary = crate::nvapi_interface_version().map_err(|e| e.to_string());
    let resolution = resolve_interface_version(primary, || {
        ::nvapi::driver_and_branch_version_ex()
            .map(|v| (v.driver_version, v.build_branch))
            .map_err(|e| e.to_string())
    });
    let mut probes = ProbeCache::new();
    build_report(resolution, |id| probes.resolve(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_row(name: &'static str) -> &'static str {
        name.strip_suffix(" (mVolt+)").unwrap_or(name)
    }

    const LINUX_620_QI_EVIDENCE: &str = include_str!(
        "../../docs/reverse-engineering/nvapi/evidence/query-interface-table-linux620.70.10-rtx2080ti.txt"
    );

    fn captured_linux620_qi_ids() -> std::collections::BTreeSet<u32> {
        LINUX_620_QI_EVIDENCE
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(|line| {
                let hex = line
                    .strip_prefix("0x")
                    .unwrap_or_else(|| panic!("malformed QI evidence line: {line}"));
                u32::from_str_radix(hex, 16)
                    .unwrap_or_else(|e| panic!("invalid QI evidence line {line}: {e}"))
            })
            .collect()
    }

    #[test]
    fn probe_ids_are_unique() {
        let mut ids: Vec<u32> = PROBES.iter().map(|(_, id)| *id).collect();
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n, "duplicate probe ID in doctor list");
    }

    #[test]
    fn probe_ids_sort_clean_hex() {
        for (_, id) in PROBES {
            assert_eq!(format!("{id:08X}").len(), 8);
        }
    }

    #[test]
    fn curated_probes_are_all_present_in_generated_matrix() {
        let mut missing = Vec::new();
        for &(name, id) in PROBES {
            let row = MATRIX.iter().find(|row| row.1 == id);
            match row {
                Some(&(matrix_name, _, _, _)) => {
                    assert_eq!(
                        base_row(name),
                        matrix_name,
                        "curated probe {name} ({id:#x}) name differs from matrix"
                    );
                }
                None => missing.push((name, id)),
            }
        }
        assert!(missing.is_empty(), "curated probes absent: {missing:?}");
    }

    #[test]
    fn curated_probes_include_required_audit_interfaces() {
        let mut ids: Vec<u32> = PROBES.iter().map(|(_, id)| *id).collect();
        ids.sort_unstable();
        for required in [
            INTERFACE_VERSION_STRING_ID,
            INTERFACE_VERSION_EX_ID,
            0x7F7F_4600, // NvAPI_GPU_GetPerfDecreaseInfo
            0xFC13_EE11, // NvAPI_GPU_GetVbiosImage
            0x1CF6_39D9, // NvAPI_GPU_SetECCConfiguration
            0x4C75_C9FE, // NvAPI_GPU_PerfVfeEquGetControl
            0x465F_9BCF, // NvAPI_GPU_ClientVoltRailsGetStatus
            0xA38A_CF9D, // NvAPI_GPU_VoltVoltDevicesGetInfo
        ] {
            assert!(
                ids.binary_search(&required).is_ok(),
                "required interface {required:#010X} missing from curated probes"
            );
        }
        assert!(
            PROBES.len() > 53,
            "curated list should cover F8/F126 additions"
        );
    }

    #[test]
    fn matrix_shape_ids_and_classification_counts() {
        assert_eq!(MATRIX.len(), 688);
        for pair in MATRIX.windows(2) {
            assert!(
                pair[0].1 < pair[1].1,
                "matrix must be strictly sorted by ID: {:#x} then {:#x}",
                pair[0].1,
                pair[1].1
            );
        }
        let mut names = BTreeSet::new();
        let mut ids = BTreeSet::new();
        let mut wrapped = 0usize;
        let mut unwrapped = 0usize;
        let mut linux_absent = 0usize;
        for &(name, id, family, class) in MATRIX {
            assert!(names.insert(name), "duplicate matrix name {name}");
            assert!(ids.insert(id), "duplicate matrix id {id:#x}");
            assert!(!family.is_empty(), "empty family for {name}");
            match class {
                NvapiInterfaceClass::Wrapped => wrapped += 1,
                NvapiInterfaceClass::Unwrapped => unwrapped += 1,
                NvapiInterfaceClass::LinuxAbsent => linux_absent += 1,
            }
        }
        assert_eq!(wrapped, 192);
        assert_eq!(unwrapped, 400);
        assert_eq!(linux_absent, 96);
        assert_eq!(wrapped + unwrapped + linux_absent, MATRIX.len());

        let find = |id: u32| {
            MATRIX
                .binary_search_by_key(&id, |row| row.1)
                .ok()
                .map(|i| &MATRIX[i])
        };
        assert_eq!(
            find(INTERFACE_VERSION_EX_ID).map(|r| (r.0, r.3)),
            Some((
                "NvAPI_SYS_GetDriverAndBranchVersionEx",
                NvapiInterfaceClass::Unwrapped
            ))
        );
        assert_eq!(
            find(0x7F7F_4600).map(|r| (r.0, r.3)),
            Some((
                "NvAPI_GPU_GetPerfDecreaseInfo",
                NvapiInterfaceClass::LinuxAbsent
            ))
        );
        assert_eq!(
            find(INTERFACE_VERSION_STRING_ID).map(|r| (r.0, r.3)),
            Some((
                "NvAPI_GetInterfaceVersionString",
                NvapiInterfaceClass::LinuxAbsent
            ))
        );
        assert_eq!(
            find(0x0150_E828).map(|r| r.3),
            Some(NvapiInterfaceClass::Wrapped)
        );
        assert_eq!(NvapiInterfaceClass::Wrapped.as_str(), "wrapped");
        assert_eq!(NvapiInterfaceClass::Unwrapped.as_str(), "unwrapped");
        assert_eq!(NvapiInterfaceClass::LinuxAbsent.as_str(), "linux_absent");
        assert!(NvapiInterfaceClass::Wrapped.is_wrapped());
        assert!(NvapiInterfaceClass::LinuxAbsent.is_wrapped());
        assert!(!NvapiInterfaceClass::Unwrapped.is_wrapped());
        assert!(NvapiInterfaceClass::Unwrapped.expected_on_linux620());
        assert!(!NvapiInterfaceClass::LinuxAbsent.expected_on_linux620());
    }

    fn test_resolution() -> InterfaceVersionResolution {
        resolve_interface_version(Ok("R580".to_string()), || {
            panic!("fallback must not run when primary succeeded")
        })
    }

    #[test]
    fn report_all_expected_resolved_when_linux620_matrix_matches_live() {
        let report = build_report_for_platform_with_baseline(
            test_resolution(),
            DoctorPlatform::Linux,
            DoctorBaseline::Linux620,
            |id| {
                MATRIX
                    .binary_search_by_key(&id, |row| row.1)
                    .ok()
                    .map(|i| MATRIX[i].3.expected_on_linux620())
                    .unwrap_or(false)
            },
        );
        assert_eq!(report.platform, DoctorPlatform::Linux);
        assert!(!report.matrix_drift());
        assert!(report.all_expected_resolved());
        assert_eq!(report.matrix_summary.total, 688);
        assert_eq!(report.matrix_summary.resolved, 592);
        assert_eq!(report.matrix_summary.shim_total, 592);
        assert_eq!(report.matrix_summary.shim_resolved, 592);
        assert_eq!(
            report.matrix_summary.matrix_baseline,
            DoctorBaseline::Linux620
        );
        assert_eq!(report.matrix_summary.baseline_expected, 592);
        assert_eq!(report.matrix_summary.baseline_resolved, 592);
        assert_eq!(report.matrix_summary.legacy_extra_expected, 0);
        assert!(report.matrix_summary.newer_surface_missing.is_empty());
        assert!(report.matrix_summary.degraded_missing.is_empty());
        assert_eq!(report.matrix_summary.wrapped, 192);
        assert_eq!(report.matrix_summary.unwrapped, 400);
        assert_eq!(report.matrix_summary.linux_absent, 96);
        assert_eq!(report.matrix_summary.linux_absent_resolved, 0);
        assert!(report.matrix_summary.unexpected_missing.is_empty());
        assert!(report.matrix_summary.unexpected_present.is_empty());
        assert_eq!(report.matrix_missing().len(), 96);
        assert!(
            report
                .matrix
                .iter()
                .filter(|e| e.curated)
                .all(|e| e.classification.expected_on_linux620() == e.resolved),
            "curated rows must inherit resolution"
        );
        // Legacy fields remain coherent: curated entries include expected
        // Linux-absent probes, so all_resolved()/missing() report them.
        assert!(!report.all_resolved());
        assert!(
            report
                .missing()
                .contains(&"NvAPI_GPU_GetPerfDecreaseInfo (mVolt+)")
        );
        assert_eq!(report.interface_version.as_deref(), Some("R580"));
        assert_eq!(
            report.interface_version_source,
            Some("NvAPI_GetInterfaceVersionString")
        );
        assert!(report.expected_missing().is_empty());
    }

    #[test]
    fn report_linux620_70_baseline_matches_full_matrix_plus_legacy_extras() {
        // Validate MATRIX/legacy expectations against the committed live
        // 620.70.10 capture, not against the same tables the resolver uses.
        let captured = captured_linux620_qi_ids();
        assert_eq!(captured.len(), 596);
        for &(name, id, _, classification) in MATRIX {
            assert_eq!(
                captured.contains(&id),
                classification.expected_on_linux620(),
                "MATRIX row {name} ({id:#x}) disagrees with live 620.70.10 capture"
            );
        }
        for &(name, id) in LINUX_580_LEGACY_EXTRA {
            assert!(
                captured.contains(&id),
                "legacy extra {name} ({id:#x}) absent from live 620.70.10 capture"
            );
        }
        let resolver = |id: u32| captured.contains(&id);
        let report = build_report_for_platform(
            resolution_with_driver(Some("620.70.10")),
            DoctorPlatform::Linux,
            resolver,
        );
        assert_eq!(report.platform, DoctorPlatform::Linux);
        assert_eq!(
            report.matrix_summary.matrix_baseline,
            DoctorBaseline::Linux620_70
        );
        assert_eq!(
            report.matrix_summary.matrix_baseline.id(),
            "linux-620.70.10"
        );
        assert_eq!(report.matrix_summary.matrix_baseline.status(), "matched");
        assert!(!report.matrix_drift());
        assert!(report.all_expected_resolved());
        assert_eq!(report.matrix_summary.total, 688);
        assert_eq!(report.matrix_summary.resolved, 592);
        assert_eq!(report.matrix_summary.wrapped, 192);
        assert_eq!(report.matrix_summary.unwrapped, 400);
        assert_eq!(report.matrix_summary.linux_absent, 96);
        assert_eq!(report.matrix_summary.shim_total, 592);
        assert_eq!(report.matrix_summary.shim_resolved, 592);
        assert_eq!(report.matrix_summary.linux_absent_resolved, 0);
        assert_eq!(report.matrix_summary.baseline_expected, 596);
        assert_eq!(report.matrix_summary.baseline_resolved, 596);
        assert_eq!(report.matrix_summary.legacy_extra_expected, 4);
        assert_eq!(report.matrix_summary.legacy_extra_resolved, 4);
        assert!(report.matrix_summary.legacy_extra_missing.is_empty());
        assert!(report.matrix_summary.unexpected_missing.is_empty());
        assert!(report.matrix_summary.unexpected_present.is_empty());
        assert!(report.expected_missing().is_empty());
        assert_eq!(report.matrix_missing().len(), 96);

        // A missing legacy extra is real drift on the 620.70.10 manifest.
        let missing_legacy = build_report_for_platform(
            resolution_with_driver(Some("620.70.10")),
            DoctorPlatform::Linux,
            |id| {
                if id == 0x49D7_9D13 {
                    return false;
                }
                captured.contains(&id)
            },
        );
        assert!(missing_legacy.matrix_drift());
        assert!(!missing_legacy.all_expected_resolved());
        assert_eq!(
            missing_legacy.matrix_summary.unexpected_missing,
            vec!["NvAPI_Unnamed_49D79D13"]
        );
        assert_eq!(missing_legacy.matrix_summary.baseline_resolved, 595);
    }

    #[test]
    fn report_windows_expectations_tolerate_linux_absent_and_exempt_linux_only() {
        // RTX 2070 / 621.01 observation: every wrapped/unwrapped ID except
        // the Linux-only IDs (one curated 0xBF75A81E plus two matrix-only
        // rows 0x4E0B05ED/0x7B9681DA) resolves, and the Linux-absent rows
        // resolve too (94 observed; simulate all 96 to prove Linux-absent
        // resolution never registers as Windows drift).
        let linux_only = INTERFACE_VERSION_EX_ID;
        let report = build_report_for_platform_with_baseline(
            test_resolution(),
            DoctorPlatform::Windows,
            DoctorBaseline::Windows,
            |id| {
                if is_linux_only_interface(id) {
                    return false;
                }
                MATRIX.binary_search_by_key(&id, |row| row.1).is_ok()
            },
        );
        assert_eq!(report.platform, DoctorPlatform::Windows);
        assert!(!report.matrix_drift());
        assert!(report.all_expected_resolved());
        // 592 Linux shim rows minus the three Linux-only IDs (1 curated +
        // 2 matrix-only).
        assert_eq!(report.matrix_summary.shim_total, 589);
        assert_eq!(report.matrix_summary.shim_resolved, 589);
        assert_eq!(
            report.matrix_summary.matrix_baseline,
            DoctorBaseline::Windows
        );
        assert_eq!(report.matrix_summary.baseline_expected, 589);
        assert_eq!(report.matrix_summary.baseline_resolved, 589);
        assert_eq!(report.matrix_summary.legacy_extra_expected, 0);
        assert_eq!(report.matrix_summary.linux_absent_resolved, 96);
        assert!(report.matrix_summary.unexpected_missing.is_empty());
        assert!(report.matrix_summary.unexpected_present.is_empty());
        // Linux-only is curated but expected absent on Windows, so it must
        // not appear in expected_missing; legacy missing() still lists it.
        assert!(report.expected_missing().is_empty());
        assert!(
            report
                .missing()
                .contains(&"NvAPI_SYS_GetDriverAndBranchVersionEx")
        );
        let row = report
            .matrix
            .iter()
            .find(|e| e.id == linux_only)
            .expect("linux-only row in matrix");
        assert!(!row.resolved);

        // A real expected interface missing on Windows is still drift.
        let drift = build_report_for_platform_with_baseline(
            test_resolution(),
            DoctorPlatform::Windows,
            DoctorBaseline::Windows,
            |id| {
                if is_linux_only_interface(id) || id == 0xC5DD_F56E {
                    return false;
                }
                MATRIX.binary_search_by_key(&id, |row| row.1).is_ok()
            },
        );
        assert!(drift.matrix_drift());
        assert_eq!(
            drift.matrix_summary.unexpected_missing,
            vec!["NvAPI_GPU_GetPstates20Private"]
        );
        assert_eq!(
            drift.expected_missing(),
            vec!["NvAPI_GPU_GetPstates20Private"]
        );

        // A Linux-only ID resolving on Windows is unexpected surface change.
        let present_linux_only = build_report_for_platform_with_baseline(
            test_resolution(),
            DoctorPlatform::Windows,
            DoctorBaseline::Windows,
            |id| MATRIX.binary_search_by_key(&id, |row| row.1).is_ok(),
        );
        assert!(present_linux_only.matrix_drift());
        assert_eq!(
            present_linux_only.matrix_summary.unexpected_present,
            vec![
                "Unknown_4E0B05ED",
                "Unknown_7B9681DA",
                "NvAPI_SYS_GetDriverAndBranchVersionEx",
            ]
        );
    }

    #[test]
    fn platform_expectation_helpers_preserve_linux_and_gate_windows() {
        assert_eq!(DoctorPlatform::Linux.as_str(), "linux");
        assert_eq!(DoctorPlatform::Windows.as_str(), "windows");
        assert_eq!(DoctorPlatform::Other.as_str(), "other");
        assert!(DoctorPlatform::Linux.is_linux());
        assert!(!DoctorPlatform::Windows.is_linux());
        assert!(is_linux_only_interface(INTERFACE_VERSION_EX_ID));
        assert!(is_linux_only_interface(0x4E0B_05ED));
        assert!(is_linux_only_interface(0x7B96_81DA));
        assert!(!is_linux_only_interface(INTERFACE_VERSION_STRING_ID));
        assert_eq!(
            expected_resolution(
                INTERFACE_VERSION_EX_ID,
                NvapiInterfaceClass::Unwrapped,
                DoctorPlatform::Linux
            ),
            NvapiExpectedResolution::Present
        );
        assert_eq!(
            expected_resolution(
                INTERFACE_VERSION_EX_ID,
                NvapiInterfaceClass::Unwrapped,
                DoctorPlatform::Windows
            ),
            NvapiExpectedResolution::Absent
        );
        assert_eq!(
            expected_resolution(
                INTERFACE_VERSION_STRING_ID,
                NvapiInterfaceClass::LinuxAbsent,
                DoctorPlatform::Linux
            ),
            NvapiExpectedResolution::Absent
        );
        assert_eq!(
            expected_resolution(
                INTERFACE_VERSION_STRING_ID,
                NvapiInterfaceClass::LinuxAbsent,
                DoctorPlatform::Windows
            ),
            NvapiExpectedResolution::Optional
        );
        assert_eq!(
            expected_resolution(
                0x0150_E828,
                NvapiInterfaceClass::Wrapped,
                DoctorPlatform::Windows
            ),
            NvapiExpectedResolution::Present
        );
    }

    #[test]
    fn report_flags_unexpected_missing_and_newly_present_interfaces() {
        let vanished_shim_id = 0xC5DD_F56E; // NvAPI_GPU_GetPstates20Private (Wrapped)
        let newly_present_id = INTERFACE_VERSION_STRING_ID; // LinuxAbsent
        let report = build_report_for_platform_with_baseline(
            test_resolution(),
            DoctorPlatform::Linux,
            DoctorBaseline::Linux620,
            |id| {
                if id == vanished_shim_id {
                    return false;
                }
                if id == newly_present_id {
                    return true;
                }
                MATRIX
                    .binary_search_by_key(&id, |row| row.1)
                    .ok()
                    .map(|i| MATRIX[i].3.expected_on_linux620())
                    .unwrap_or(false)
            },
        );
        assert!(report.matrix_drift());
        assert!(!report.all_expected_resolved());
        assert_eq!(
            report.matrix_summary.unexpected_missing,
            vec!["NvAPI_GPU_GetPstates20Private"]
        );
        assert_eq!(
            report.matrix_summary.unexpected_present,
            vec!["NvAPI_GetInterfaceVersionString"]
        );
        assert_eq!(report.matrix_summary.resolved, 592);
        assert_eq!(report.matrix_summary.linux_absent_resolved, 1);
        assert_eq!(report.matrix_summary.baseline_resolved, 591);
        // Curated computed expected-missing also catches the vanished ID.
        assert_eq!(
            report.expected_missing(),
            vec!["NvAPI_GPU_GetPstates20Private"]
        );
        let curated = report
            .matrix
            .iter()
            .find(|e| e.id == vanished_shim_id)
            .expect("row present");
        assert!(curated.curated);
        assert!(!curated.resolved);
    }

    #[test]
    fn interface_version_primary_ok_does_not_call_fallback() {
        let res = resolve_interface_version(Ok(" R580\0 ".to_string()), || {
            panic!("fallback must not be called")
        });
        assert_eq!(res.interface_version.as_deref(), Some("R580"));
        assert_eq!(
            res.interface_version_source,
            Some("NvAPI_GetInterfaceVersionString")
        );
        assert_eq!(res.interface_version_warning, None);
        assert_eq!(res.load_error, None);
        assert_eq!(res.driver_version, None);
        assert_eq!(res.build_branch, None);
    }

    #[test]
    fn interface_version_falls_back_to_linux_driver_branch_wrapper() {
        let res = resolve_interface_version(Err("NVAPI error: NotSupported".to_string()), || {
            Ok(("620.73.04".to_string(), "r621_20".to_string()))
        });
        assert_eq!(
            res.interface_version.as_deref(),
            Some("r621_20 (driver 620.73.04)")
        );
        assert_eq!(
            res.interface_version_source,
            Some("NvAPI_SYS_GetDriverAndBranchVersionEx")
        );
        assert_eq!(res.driver_version.as_deref(), Some("620.73.04"));
        assert_eq!(res.build_branch.as_deref(), Some("r621_20"));
        assert!(res.interface_version_warning.is_some());
        assert_eq!(res.load_error, None);
    }

    #[test]
    fn interface_version_empty_primary_and_fallback_failures_are_explicit() {
        // Empty primary triggers the fallback.
        let res = resolve_interface_version(Ok("   \0 ".to_string()), || {
            Ok(("620.73.04".to_string(), "".to_string()))
        });
        assert_eq!(res.interface_version.as_deref(), Some("620.73.04"));
        assert_eq!(res.driver_version.as_deref(), Some("620.73.04"));
        assert_eq!(res.build_branch, None);

        // Both sources fail -> explicit unavailable with combined load_error.
        let res =
            resolve_interface_version(Err("primary -3".to_string()), || Err("ex -3".to_string()));
        assert_eq!(res.interface_version, None);
        assert_eq!(res.interface_version_source, None);
        assert_eq!(res.interface_version_warning, None);
        let err = res
            .load_error
            .expect("load_error must explain total failure");
        assert!(err.contains("NvAPI_GetInterfaceVersionString failed (primary -3)"));
        assert!(err.contains("NvAPI_SYS_GetDriverAndBranchVersionEx failed (ex -3)"));

        // Fallback succeeds but both strings empty -> still explicit unavailable.
        let res = resolve_interface_version(Err("primary -3".to_string()), || {
            Ok(("".to_string(), " \0".to_string()))
        });
        assert_eq!(res.interface_version, None);
        let err = res.load_error.expect("empty fallback must be explained");
        assert!(err.contains("empty version strings"));
    }

    fn resolution_with_driver(driver_version: Option<&str>) -> InterfaceVersionResolution {
        InterfaceVersionResolution {
            interface_version: Some("test-version".to_string()),
            interface_version_source: Some("NvAPI_SYS_GetDriverAndBranchVersionEx"),
            interface_version_warning: None,
            driver_version: driver_version.map(str::to_string),
            build_branch: None,
            load_error: None,
        }
    }

    fn linux_580_resolver(id: u32) -> bool {
        use crate::doctor_baselines::is_absent_on_linux_580;
        if LINUX_580_LEGACY_EXTRA
            .iter()
            .any(|&(_, legacy_id)| legacy_id == id)
        {
            return true;
        }
        let Some(row) = MATRIX
            .binary_search_by_key(&id, |row| row.1)
            .ok()
            .map(|index| MATRIX[index])
        else {
            return false;
        };
        if is_absent_on_linux_580(id) {
            return false;
        }
        !matches!(row.3, NvapiInterfaceClass::LinuxAbsent)
    }

    #[test]
    fn report_linux580_baseline_matches_static_580_surface() {
        let resolution = resolve_interface_version(
            Err("NVAPI_GetInterfaceVersionString unavailable".to_string()),
            || Ok(("580.173.02".to_string(), "r582_69".to_string())),
        );
        let report =
            build_report_for_platform(resolution, DoctorPlatform::Linux, linux_580_resolver);
        assert_eq!(report.platform, DoctorPlatform::Linux);
        assert_eq!(
            report.matrix_summary.matrix_baseline,
            DoctorBaseline::Linux580
        );
        assert_eq!(report.matrix_summary.matrix_baseline.status(), "matched");
        assert_eq!(report.matrix_summary.total, 688);
        assert_eq!(report.matrix_summary.resolved, 543);
        assert_eq!(report.matrix_summary.wrapped, 192);
        assert_eq!(report.matrix_summary.unwrapped, 400);
        assert_eq!(report.matrix_summary.linux_absent, 96);
        assert_eq!(report.matrix_summary.shim_total, 543);
        assert_eq!(report.matrix_summary.shim_resolved, 543);
        assert_eq!(report.matrix_summary.linux_absent_resolved, 0);
        assert_eq!(report.matrix_summary.baseline_expected, 547);
        assert_eq!(report.matrix_summary.baseline_resolved, 547);
        assert_eq!(report.matrix_summary.legacy_extra_expected, 4);
        assert_eq!(report.matrix_summary.legacy_extra_resolved, 4);
        assert!(report.matrix_summary.legacy_extra_missing.is_empty());
        assert_eq!(
            report.matrix_summary.degraded_missing,
            vec!["NvAPI_GPU_GetUUID"]
        );
        assert_eq!(report.matrix_summary.newer_surface_missing.len(), 48);
        assert!(
            !report
                .matrix_summary
                .newer_surface_missing
                .contains(&"NvAPI_GPU_GetUUID")
        );
        assert!(
            report
                .matrix_summary
                .newer_surface_missing
                .contains(&"NvAPI_Diag_GetDiagnosticData")
        );
        assert!(report.matrix_summary.unexpected_missing.is_empty());
        assert!(report.matrix_summary.unexpected_present.is_empty());
        assert!(!report.matrix_drift());
        assert!(report.all_expected_resolved());
        assert!(report.expected_missing().is_empty());
        assert_eq!(report.matrix_missing().len(), 145);
        assert!(!report.all_resolved());
        assert_eq!(
            report.interface_version.as_deref(),
            Some("r582_69 (driver 580.173.02)")
        );
        assert_eq!(report.driver_version.as_deref(), Some("580.173.02"));
        assert_eq!(report.build_branch.as_deref(), Some("r582_69"));
    }

    #[test]
    fn report_linux580_baseline_detects_real_drift_but_tolerates_newer_surface() {
        let base_resolver = linux_580_resolver;
        // One required shared matrix row missing (NvAPI_Initialize, Wrapped).
        let missing_shared = build_report_for_platform(
            resolution_with_driver(Some("580.173.02")),
            DoctorPlatform::Linux,
            |id| {
                if id == 0x0150_E828 {
                    return false;
                }
                base_resolver(id)
            },
        );
        assert!(missing_shared.matrix_drift());
        assert!(!missing_shared.all_expected_resolved());
        assert_eq!(
            missing_shared.matrix_summary.unexpected_missing,
            vec!["NvAPI_Initialize"]
        );
        assert_eq!(missing_shared.expected_missing(), vec!["NvAPI_Initialize"]);
        assert_eq!(missing_shared.matrix_summary.baseline_resolved, 546);
        assert_eq!(missing_shared.matrix_summary.shim_resolved, 542);

        // One required legacy extra missing.
        let missing_legacy = build_report_for_platform(
            resolution_with_driver(Some("580.173.02")),
            DoctorPlatform::Linux,
            |id| {
                if id == 0x49D7_9D13 {
                    return false;
                }
                base_resolver(id)
            },
        );
        assert!(missing_legacy.matrix_drift());
        assert!(!missing_legacy.all_expected_resolved());
        assert_eq!(
            missing_legacy.matrix_summary.unexpected_missing,
            vec!["NvAPI_Unnamed_49D79D13"]
        );
        assert_eq!(
            missing_legacy.matrix_summary.legacy_extra_missing,
            vec!["NvAPI_Unnamed_49D79D13"]
        );
        assert_eq!(missing_legacy.matrix_summary.legacy_extra_expected, 4);
        assert_eq!(missing_legacy.matrix_summary.legacy_extra_resolved, 3);
        assert_eq!(missing_legacy.matrix_summary.baseline_resolved, 546);

        // LinuxAbsent row unexpectedly present on 580 is drift.
        let unexpected_present = build_report_for_platform(
            resolution_with_driver(Some("580.173.02")),
            DoctorPlatform::Linux,
            |id| {
                if id == INTERFACE_VERSION_STRING_ID {
                    return true;
                }
                base_resolver(id)
            },
        );
        assert!(unexpected_present.matrix_drift());
        assert_eq!(
            unexpected_present.matrix_summary.unexpected_present,
            vec!["NvAPI_GetInterfaceVersionString"]
        );
        assert_eq!(unexpected_present.matrix_summary.resolved, 544);
        assert_eq!(unexpected_present.matrix_summary.baseline_resolved, 547);

        // A backported GetUUID or newer Unwrapped row is informational, not drift.
        let backported = build_report_for_platform(
            resolution_with_driver(Some("580.173.02")),
            DoctorPlatform::Linux,
            |id| {
                if id == DEGRADED_GET_UUID_ID || id == 0x3C2E_04E9 {
                    return true;
                }
                base_resolver(id)
            },
        );
        assert!(!backported.matrix_drift());
        assert!(backported.all_expected_resolved());
        assert!(backported.matrix_summary.degraded_missing.is_empty());
        assert_eq!(backported.matrix_summary.newer_surface_missing.len(), 47);
        assert_eq!(backported.matrix_summary.resolved, 545);
        assert_eq!(backported.matrix_summary.baseline_resolved, 547);
    }

    #[test]
    fn report_unverified_and_unmatched_baselines_fail_closed_without_fake_drift() {
        for (driver, expected_baseline, expected_status) in [
            (
                Some("610.74.01"),
                DoctorBaseline::Linux610Unverified,
                "unverified",
            ),
            (Some("590.10.01"), DoctorBaseline::Unmatched, "unmatched"),
            (None, DoctorBaseline::Unmatched, "unmatched"),
        ] {
            let report = build_report_for_platform(
                resolution_with_driver(driver),
                DoctorPlatform::Linux,
                |id| {
                    MATRIX
                        .binary_search_by_key(&id, |row| row.1)
                        .ok()
                        .map(|index| MATRIX[index].3.expected_on_linux620())
                        .unwrap_or(false)
                },
            );
            let summary = &report.matrix_summary;
            assert_eq!(summary.matrix_baseline, expected_baseline, "{driver:?}");
            assert_eq!(summary.matrix_baseline.status(), expected_status);
            assert!(!summary.matrix_baseline.is_matched());
            assert!(!report.all_expected_resolved());
            assert!(!report.matrix_drift());
            assert!(summary.unexpected_missing.is_empty());
            assert!(summary.unexpected_present.is_empty());
            assert_eq!(summary.baseline_expected, 0);
            assert_eq!(summary.baseline_resolved, 0);
            assert!(summary.newer_surface_missing.is_empty());
            assert!(summary.degraded_missing.is_empty());
            assert_eq!(summary.legacy_extra_expected, 0);
            assert!(summary.legacy_extra_missing.is_empty());
            assert_eq!(summary.resolved, 592);
            assert!(report.expected_missing().is_empty());
        }
    }

    #[test]
    fn static_580_lists_match_matrix_classification() {
        use crate::doctor_baselines::{LINUX_580_ABSENT_FROM_620, LINUX_580_LEGACY_EXTRA};
        let mut unwrapped = 0usize;
        let mut wrapped = 0usize;
        for &id in LINUX_580_ABSENT_FROM_620 {
            let row = MATRIX
                .binary_search_by_key(&id, |row| row.1)
                .ok()
                .map(|index| &MATRIX[index])
                .unwrap_or_else(|| panic!("580-absent ID {id:#010X} missing from MATRIX"));
            match row.3 {
                NvapiInterfaceClass::Unwrapped => unwrapped += 1,
                NvapiInterfaceClass::Wrapped => wrapped += 1,
                NvapiInterfaceClass::LinuxAbsent => panic!("unexpected LinuxAbsent {id:#010X}"),
            }
        }
        assert_eq!(unwrapped, 48);
        assert_eq!(wrapped, 1);
        assert_eq!(wrapped + unwrapped, LINUX_580_ABSENT_FROM_620.len());
        for &(_, id) in LINUX_580_LEGACY_EXTRA {
            assert!(
                MATRIX.binary_search_by_key(&id, |row| row.1).is_err(),
                "legacy 580 ID {id:#010X} must not be in the 620 MATRIX"
            );
        }
    }
}
