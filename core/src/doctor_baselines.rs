//! Driver-version-aware NVAPI `doctor` baselines.
//!
//! The 688-row [`crate::doctor_matrix::MATRIX`] is generated from the Linux
//! 620.73.04 NVAPI shim. The local Linux 580.173.02 shim
//! (`/usr/lib/x86_64-linux-gnu/libnvidia-api.so.1`, QI table statically parsed
//! from VA 0xAE280 / file offset 0xAD280, 16-byte
//! `{u64 fnptr, u32 id, u32 pad}` entries) exposes 547 unique IDs:
//!
//! * 543 of the 620 matrix rows (191 Wrapped + 352 Unwrapped);
//! * 4 legacy `NvAPI_Unnamed_*` IDs (`LINUX_580_LEGACY_EXTRA`) that are not in
//!   the 620 matrix (also present in the R610.74 QI evidence table);
//! * 48 620 Unwrapped rows and `NvAPI_GPU_GetUUID` (`0xDC95673D`, Wrapped) are
//!   absent on 580 (`LINUX_580_ABSENT_FROM_620`).
//!
//! The 96 `LinuxAbsent` matrix rows are expected absent on Linux for both
//! 580 and 620. The 620.73.04 baseline therefore stays 592 required matrix
//! rows; the 580 baseline requires 543 shared matrix rows plus the 4 legacy
//! extras (547 total), reports the 48 newer Unwrapped rows as informational
//! `newer_surface_missing`, and reports `NvAPI_GPU_GetUUID` as the known
//! `degraded_missing` surface gap (NVML UUID fallback covers it for most
//! commands; forced `--nvapi get-gpu-list` keeps `uuid: null`).
//!
//! The exact Linux `620.70.10` shim is a second 620-generation manifest
//! (RTX 2080 Ti / Turing validation host; QI table statically parsed at the
//! same table layout: 596 entries = all 592 required matrix rows plus the 4
//! legacy extras, 0 unexpected present, 96 `LinuxAbsent` absent). Its
//! baseline therefore requires 592 matrix IDs + 4 legacy extras = 596.
//!
//! Driver versions other than the exact `580.173.02` / `620.73.04` /
//! `620.70.10` manifests on Linux (including other 580.x/620.x patch levels,
//! 610.*, or a missing version) have no repository baseline; they are marked
//! `unverified` / `unmatched` and fail closed (`compat_ok=false`) without
//! fabricating drift from the 620 matrix. The build branch (e.g. `r582_69`
//! for driver 580.173.02) is never used to infer the driver version because
//! the branch number does not track the driver version.

use crate::doctor::DoctorPlatform;

/// 620.73.04 shim matrix IDs that are absent from the Linux 580.173.02 shim
/// (statically parsed QI table). Sorted ascending; 48 `Unwrapped` rows plus
/// `NvAPI_GPU_GetUUID` (`0xDC95673D`, `Wrapped`).
pub const LINUX_580_ABSENT_FROM_620: &[u32] = &[
    0x0EF6_8E1F,
    0x15D9_BFB9,
    0x1A10_2DFB,
    0x27A7_7671,
    0x2A34_DF25,
    0x2C5A_2275,
    0x311B_EE83,
    0x3954_5A7D,
    0x3BB5_0E77,
    0x3C2E_04E9,
    0x3FC4_D4C8,
    0x44E3_1823,
    0x479B_C143,
    0x4820_1EE3,
    0x48A3_6529,
    0x4A1F_6712,
    0x4B54_5875,
    0x56C6_B129,
    0x5AD9_E0F6,
    0x5D73_BB2F,
    0x6194_B19D,
    0x62FE_DDDF,
    0x65AF_1E25,
    0x66BC_2DE4,
    0x6A45_7201,
    0x86A3_28A1,
    0x9268_BFF6,
    0x92FF_0307,
    0x94C0_4D7C,
    0x9C3F_0CAC,
    0x9F86_2880,
    0xAE8B_8E03,
    0xBE94_281E,
    0xC268_BC22,
    0xC328_2B80,
    0xC374_C29E,
    0xC78A_B939,
    0xCC16_585C,
    0xD974_E707,
    0xD977_E2C0,
    0xDC95_673D,
    0xE348_E803,
    0xE6AA_ED18,
    0xE7B6_93A4,
    0xE7D1_2D55,
    0xEF5D_7395,
    0xF28F_1BE0,
    0xFDB5_B3FA,
    0xFDCF_2BC1,
];

/// `NvAPI_GPU_GetUUID` — Wrapped ID present in the 620 matrix but absent on
/// Linux 580 (known degraded surface, covered by the NVML UUID fallback).
pub const DEGRADED_GET_UUID_ID: u32 = 0xDC95_673D;

/// Legacy `NvAPI_Unnamed_*` IDs present in the Linux 580.173.02 (and R610.74)
/// QI table and the 620.70.10 shim but absent from the 620 matrix. Sorted
/// ascending by ID.
pub const LINUX_580_LEGACY_EXTRA: &[(&str, u32)] = &[
    ("NvAPI_Unnamed_49D79D13", 0x49D7_9D13),
    ("NvAPI_Unnamed_5F46AFE7", 0x5F46_AFE7),
    ("NvAPI_Unnamed_6D15CC29", 0x6D15_CC29),
    ("NvAPI_Unnamed_9D95ACBF", 0x9D95_ACBF),
];

/// True when `id` is one of the 620 matrix IDs absent from the Linux 580 shim.
pub fn is_absent_on_linux_580(id: u32) -> bool {
    LINUX_580_ABSENT_FROM_620.binary_search(&id).is_ok()
}

/// Driver-version baseline selected for matrix expectations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DoctorBaseline {
    /// Linux 580.173.02 — exact static QI reference surface (other 580.x
    /// patch levels are unmatched and fail closed).
    Linux580,
    /// Linux 620.73.04 — exact generated matrix baseline (other 620.x patch
    /// levels are unmatched and fail closed).
    Linux620,
    /// Linux 620.70.10 — exact Turing-host shim manifest: the full 592-row
    /// matrix surface plus the 4 legacy extras (596 total).
    Linux620_70,
    /// Linux 610.* — recognized driver generation but no per-ID manifest in
    /// this repository; informational only, fail closed.
    Linux610Unverified,
    /// Non-Linux (Windows / other) or unmatched Linux driver version; when
    /// constructed from a Linux version it means no known baseline (fail
    /// closed, no fabricated matrix drift).
    #[default]
    Unmatched,
    /// Windows (and other non-Linux hosts, which share Windows expectations).
    Windows,
}

impl DoctorBaseline {
    /// Stable baseline identifier for JSON/human output.
    pub fn id(self) -> &'static str {
        match self {
            Self::Linux580 => "linux-580.173.02",
            Self::Linux620 => "linux-620.73.04",
            Self::Linux620_70 => "linux-620.70.10",
            Self::Linux610Unverified => "unverified",
            Self::Unmatched => "unmatched",
            Self::Windows => "windows",
        }
    }

    /// Baseline verification status: `matched`, `unverified` or `unmatched`.
    pub fn status(self) -> &'static str {
        match self {
            Self::Linux580 | Self::Linux620 | Self::Linux620_70 | Self::Windows => "matched",
            Self::Linux610Unverified => "unverified",
            Self::Unmatched => "unmatched",
        }
    }

    /// True when this baseline has concrete per-ID expectations.
    pub fn is_matched(self) -> bool {
        matches!(
            self,
            Self::Linux580 | Self::Linux620 | Self::Linux620_70 | Self::Windows
        )
    }

    /// True for the Linux 580 reference baseline.
    pub fn is_linux_580(self) -> bool {
        matches!(self, Self::Linux580)
    }

    /// True when the 4 legacy `NvAPI_Unnamed_*` extras are part of this
    /// baseline's required QI surface.
    pub fn expects_legacy_extras(self) -> bool {
        matches!(self, Self::Linux580 | Self::Linux620_70)
    }
}

/// Select the matrix baseline from the host platform and resolved driver
/// version. `build_branch` is accepted for diagnostics but intentionally not
/// consulted: e.g. driver 580.173.02 reports branch `r582_69`.
///
/// The 580/620.x baselines are exact-version manifests: a different patch
/// level within the same major (e.g. `580.65.06` or `620.73.05`) does not
/// match a pinned manifest and fails closed as `unmatched` rather than
/// borrowing another release's per-ID expectations. `620.73.04` expects the
/// 592-row matrix (LinuxAbsent absent); `620.70.10` expects those 592 rows
/// plus the 4 required legacy `NvAPI_Unnamed_*` extras (596 total). The build
/// branch is recorded diagnostically and ignored (live Turing 620.70.10
/// reports branch `r621_02`). Linux 610.x is reported as `unverified`
/// (recognized generation, no manifest).
pub fn baseline_for(
    platform: DoctorPlatform,
    driver_version: Option<&str>,
    _build_branch: Option<&str>,
) -> DoctorBaseline {
    if !platform.is_linux() {
        return DoctorBaseline::Windows;
    }
    match driver_version.map(str::trim) {
        Some("580.173.02") => DoctorBaseline::Linux580,
        Some("620.73.04") => DoctorBaseline::Linux620,
        Some("620.70.10") => DoctorBaseline::Linux620_70,
        Some(version) if version.starts_with("610.") => DoctorBaseline::Linux610Unverified,
        _ => DoctorBaseline::Unmatched,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_580_lists_are_sorted_unique_and_consistent() {
        assert_eq!(LINUX_580_ABSENT_FROM_620.len(), 49);
        assert!(
            LINUX_580_ABSENT_FROM_620
                .windows(2)
                .all(|pair| pair[0] < pair[1])
        );
        assert!(is_absent_on_linux_580(DEGRADED_GET_UUID_ID));
        assert_eq!(
            LINUX_580_ABSENT_FROM_620
                .iter()
                .filter(|&&id| id != DEGRADED_GET_UUID_ID)
                .count(),
            48
        );
        assert_eq!(LINUX_580_LEGACY_EXTRA.len(), 4);
        assert!(
            LINUX_580_LEGACY_EXTRA
                .windows(2)
                .all(|pair| pair[0].1 < pair[1].1)
        );
        for &(name, id) in LINUX_580_LEGACY_EXTRA {
            assert_eq!(format!("NvAPI_Unnamed_{id:08X}"), name);
        }
    }

    #[test]
    fn baseline_selection_matches_exact_manifest_version_not_branch() {
        assert_eq!(
            baseline_for(DoctorPlatform::Linux, Some("580.173.02"), Some("r582_69")),
            DoctorBaseline::Linux580
        );
        assert_eq!(
            baseline_for(DoctorPlatform::Linux, Some("620.73.04"), Some("r621_20")),
            DoctorBaseline::Linux620
        );
        assert_eq!(
            baseline_for(DoctorPlatform::Linux, Some("620.70.10"), Some("r621_02")),
            DoctorBaseline::Linux620_70
        );
        assert_eq!(
            baseline_for(DoctorPlatform::Linux, Some("620.70.10"), Some("r620_70")),
            DoctorBaseline::Linux620_70
        );
        // Same major but a different patch level must not borrow the pinned
        // per-ID manifest; it fails closed as unmatched.
        assert_eq!(
            baseline_for(DoctorPlatform::Linux, Some("580.65.06"), Some("r580_00")),
            DoctorBaseline::Unmatched
        );
        assert_eq!(
            baseline_for(DoctorPlatform::Linux, Some("620.73.05"), Some("r621_20")),
            DoctorBaseline::Unmatched
        );
        assert_eq!(
            baseline_for(DoctorPlatform::Linux, Some("610.74.01"), Some("r611_20")),
            DoctorBaseline::Linux610Unverified
        );
        assert_eq!(
            baseline_for(DoctorPlatform::Linux, Some("590.10.01"), None),
            DoctorBaseline::Unmatched
        );
        assert_eq!(
            baseline_for(DoctorPlatform::Linux, None, Some("r582_69")),
            DoctorBaseline::Unmatched
        );
        assert_eq!(
            baseline_for(DoctorPlatform::Windows, None, None),
            DoctorBaseline::Windows
        );
        // Non-Linux platforms always take the Windows baseline, even when the
        // reported driver version collides with a pinned Linux manifest.
        assert_eq!(
            baseline_for(DoctorPlatform::Windows, Some("620.70.10"), Some("r621_02")),
            DoctorBaseline::Windows
        );
        assert_eq!(
            baseline_for(DoctorPlatform::Windows, Some("580.173.02"), None),
            DoctorBaseline::Windows
        );
        // Same 620 major but a different patch level than the pinned 620.70.10
        // manifest fails closed as unmatched (no prefix/major-only borrowing).
        assert_eq!(
            baseline_for(DoctorPlatform::Linux, Some("620.70.11"), Some("r621_02")),
            DoctorBaseline::Unmatched
        );
        assert_eq!(
            baseline_for(DoctorPlatform::Linux, Some("620.70"), Some("r621_02")),
            DoctorBaseline::Unmatched
        );
        assert_eq!(DoctorBaseline::Linux580.id(), "linux-580.173.02");
        assert_eq!(DoctorBaseline::Linux620.id(), "linux-620.73.04");
        assert_eq!(DoctorBaseline::Linux620_70.id(), "linux-620.70.10");
        assert_eq!(DoctorBaseline::Linux610Unverified.id(), "unverified");
        assert_eq!(DoctorBaseline::Unmatched.id(), "unmatched");
        assert_eq!(DoctorBaseline::Windows.id(), "windows");
        assert_eq!(DoctorBaseline::Linux580.status(), "matched");
        assert_eq!(DoctorBaseline::Linux610Unverified.status(), "unverified");
        assert_eq!(DoctorBaseline::Unmatched.status(), "unmatched");
        assert!(DoctorBaseline::Linux620.is_matched());
        assert!(DoctorBaseline::Linux620_70.is_matched());
        assert_eq!(DoctorBaseline::Linux620_70.status(), "matched");
        assert!(DoctorBaseline::Linux620_70.expects_legacy_extras());
        assert!(!DoctorBaseline::Linux620.expects_legacy_extras());
        assert!(!DoctorBaseline::Linux610Unverified.is_matched());
        assert!(!DoctorBaseline::Unmatched.is_matched());
    }
}
