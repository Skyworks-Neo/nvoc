use super::conv::{nvml_pstate_to_index, nvml_pstate_to_str};
use super::error::Error;
use super::target::GpuId;
use nvml_wrapper::Nvml;
use nvml_wrapper::enum_wrappers::device::{Api, PcieUtilCounter, PerformanceState};
use nvml_wrapper::enums::device::FanControlPolicy;
use nvml_wrapper::error::NvmlError;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::OnceLock;

/// One P-State's core/memory clock bounds plus per-domain availability.
///
/// NVML reports some clock domains as unsupported on unified-memory SoCs,
/// server parts, or legacy drivers. Keeping the numeric fields at 0 while
/// recording `*_supported`/`*_error` lets the CLI preserve the root NVML
/// status instead of fabricating a plausible-looking 0/0 range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NvmlPStateClockRange {
    pub pstate: PerformanceState,
    pub min_core_mhz: u32,
    pub max_core_mhz: u32,
    pub min_memory_mhz: u32,
    pub max_memory_mhz: u32,
    pub core_clock_supported: bool,
    pub memory_clock_supported: bool,
    pub core_clock_error: Option<String>,
    pub memory_clock_error: Option<String>,
}

fn nvml_error_is_capability_refusal(err: &NvmlError) -> bool {
    matches!(
        err,
        NvmlError::NotSupported
            | NvmlError::FunctionNotFound
            | NvmlError::FailedToLoadSymbol(_)
            | NvmlError::VgpuEccNotSupported
            | NvmlError::InvalidArg
    )
}

fn format_nvml_error_text(context: &str, err: &NvmlError) -> String {
    format!("{context}: {err:?} ({err})")
}

/// Map an NVML error to the core error type. Capability refusals become
/// `Error::Unsupported` so callers can report a structured `supported:false`
/// refusal; all other failures remain hard errors with the root variant.
fn format_nvml_error(context: &str, err: &NvmlError) -> Error {
    if nvml_error_is_capability_refusal(err) {
        Error::Unsupported(format_nvml_error_text(context, err))
    } else {
        Error::Custom(format_nvml_error_text(context, err))
    }
}

struct RawNvmlLibrary(libloading::Library);
// SAFETY: libloading owns the dlopen handle; NVML symbol calls are
// internally synchronized by the driver. We only cache the handle.
unsafe impl Send for RawNvmlLibrary {}
unsafe impl Sync for RawNvmlLibrary {}

fn raw_nvml_library_path() -> PathBuf {
    if let Some(value) = std::env::var_os(crate::dll_path::NVML_PATH_ENV) {
        let path = PathBuf::from(value);
        if !path.as_os_str().is_empty() {
            #[cfg(unix)]
            if path.is_dir() {
                return path.join("libnvidia-ml.so.1");
            }
            return path;
        }
    }
    #[cfg(unix)]
    {
        PathBuf::from("libnvidia-ml.so.1")
    }
    #[cfg(windows)]
    {
        crate::dll_path::resolved_nvml_path().unwrap_or_else(|| PathBuf::from("nvml.dll"))
    }
}

fn raw_nvml_library() -> Option<&'static libloading::Library> {
    static LIB: OnceLock<Option<RawNvmlLibrary>> = OnceLock::new();
    LIB.get_or_init(|| {
        let path = raw_nvml_library_path();
        // SAFETY: opening the NVML shared library (same path/soname that
        // nvml-wrapper already loaded); only read-only queries use it.
        unsafe { libloading::Library::new(&path) }
            .ok()
            .map(RawNvmlLibrary)
    })
    .as_ref()
    .map(|raw| &raw.0)
}

fn raw_clocks_event_reasons(device: *mut c_void) -> Result<u64, Error> {
    let lib = raw_nvml_library().ok_or_else(|| {
        Error::Unsupported(format!(
            "nvmlDeviceGetCurrentClocksEventReasons: raw NVML library {} could not be loaded",
            raw_nvml_library_path().display()
        ))
    })?;
    type EventReasonsFn = unsafe extern "C" fn(*mut c_void, *mut u64) -> u32;
    let sym: libloading::Symbol<EventReasonsFn> =
        unsafe { lib.get(b"nvmlDeviceGetCurrentClocksEventReasons\0") }.map_err(|e| {
            Error::Unsupported(format!(
                "nvmlDeviceGetCurrentClocksEventReasons symbol unavailable: {e}"
            ))
        })?;
    let mut mask: u64 = 0;
    // SAFETY: `device` is the live handle owned by the caller's `Nvml`;
    // `mask` points to a valid stack u64.
    let rc = unsafe { sym(device, &mut mask) };
    if rc == 0 {
        Ok(mask)
    } else {
        let err = NvmlError::from(rc);
        Err(format_nvml_error(
            "nvmlDeviceGetCurrentClocksEventReasons failed",
            &err,
        ))
    }
}

// ---------------------------------------------------------------------------
// Private helper: find an NVML device by NVAPI-style GPU ID
// ((domain << 16) | (bus << 8))
// ---------------------------------------------------------------------------

fn find_nvml_device(nvml: &'_ Nvml, gpu_id: u32) -> Option<nvml_wrapper::Device<'_>> {
    let id = GpuId(gpu_id);
    let pci_bus = id.pci_bus();
    let want_domain = id.pci_domain();
    let count = nvml.device_count().ok()?;
    // Exact domain+bus wins; a bus-only hit is kept as a fallback for IDs
    // that do not encode a domain (domain 0 / older NVAPI handles).
    let mut bus_only = None;
    for i in 0..count {
        if let Ok(dev) = nvml.device_by_index(i)
            && let Ok(pci) = dev.pci_info()
            && pci.bus == pci_bus
        {
            if pci.domain == want_domain {
                return Some(dev);
            }
            bus_only.get_or_insert(dev);
        }
    }
    bus_only
}

fn find_nvml_device_err(nvml: &'_ Nvml, gpu_id: u32) -> Result<nvml_wrapper::Device<'_>, Error> {
    find_nvml_device(nvml, gpu_id)
        .ok_or_else(|| Error::Custom(format!("GPU {} not found in NVML", gpu_id)))
}

// ---------------------------------------------------------------------------
// UUID query
// ---------------------------------------------------------------------------

/// Query GPU UUID via NVML.
///
/// `gpu_id` uses the NVAPI encoding: `PCI_Bus_Number × 256`.
pub fn query_nvml_uuid(nvml: &Nvml, gpu_id: u32) -> Option<String> {
    let device = find_nvml_device(nvml, gpu_id)?;
    device.uuid().ok()
}

/// Query the NVML product name string (e.g. `"NVIDIA GB10"`). Used as a
/// fallback identity signal when NVAPI is unavailable.
pub fn query_nvml_name(nvml: &Nvml, gpu_id: u32) -> Option<String> {
    let device = find_nvml_device(nvml, gpu_id)?;
    device.name().ok()
}

/// Query the VBIOS version string via NVML (e.g. `9A.0B.34.00.00`).
///
/// This is the only VBIOS surface NVML exposes — it is what `nvidia-smi`
/// reports and what `/proc/driver/nvidia/gpus/*/information` carries as
/// `Video BIOS:`. It is used as a fallback when the raw image cannot be read
/// (so Linux platforms without a PCI option ROM, like GB10, still report a
/// useful identity instead of a bare failure).
pub fn query_nvml_vbios_version(nvml: &Nvml, gpu_id: u32) -> Option<String> {
    let device = find_nvml_device(nvml, gpu_id)?;
    device.vbios_version().ok()
}

/// Query the driver minor number (`/dev/nvidia{N}` device index) via NVML —
/// the handle-open key for the Linux RM lane (`rm::collect`). NVML only
/// exposes the query on Linux; elsewhere this is a defined error (the CLI
/// gate `rm::platform_supported()` intercepts first).
pub fn query_nvml_minor_number(nvml: &Nvml, gpu_id: u32) -> Result<u32, Error> {
    #[cfg(target_os = "linux")]
    {
        let device = find_nvml_device_err(nvml, gpu_id)?;
        device
            .minor_number()
            .map_err(|e| Error::Custom(format!("NVML minor number query failed: {e}")))
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (nvml, gpu_id);
        Err(Error::Custom("NVML minor number requires Linux".to_owned()))
    }
}

// ---------------------------------------------------------------------------
// Power queries
// ---------------------------------------------------------------------------

/// Convert NVML's integer milliwatt readings to watts in binary64.
///
/// NVML reports power in integer milliwatts. Dividing in `f32` quantizes
/// e.g. 16286 mW to 16.285999298095703 W; binary64 keeps the 3-decimal
/// milliwatt value exact enough that JSON/human output renders `16.286`.
fn milliwatts_to_watts(mw: u32) -> f64 {
    mw as f64 / 1000.0
}

/// Query power limits for a GPU via NVML.
///
/// `gpu_id` uses the NVAPI encoding: `PCI_Bus_Number × 256`.
pub fn query_nvml_power_watts(nvml: &Nvml, gpu_id: u32) -> Option<(f64, f64, f64)> {
    let device = find_nvml_device(nvml, gpu_id)?;
    let current_mw = device.power_management_limit().ok()?;
    let constraints = device.power_management_limit_constraints();
    let (min_mw, max_mw) = match constraints {
        Ok(c) => (c.min_limit, c.max_limit),
        Err(_) => (0, 0),
    };
    Some((
        milliwatts_to_watts(min_mw),
        milliwatts_to_watts(current_mw),
        milliwatts_to_watts(max_mw),
    ))
}

/// Read-only PCIe link telemetry available through NVML.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NvmlPcieTelemetry {
    /// GPU-to-host throughput, averaged by NVML over its sampling interval.
    pub tx_mibps: Option<f64>,
    /// Host-to-GPU throughput, averaged by NVML over its sampling interval.
    pub rx_mibps: Option<f64>,
    /// Cumulative transaction replay count since the driver was loaded.
    pub replay_counter: Option<u32>,
    /// Currently negotiated PCIe generation.
    pub current_generation: Option<u32>,
    /// Maximum PCIe generation exposed by this NVML API.
    pub max_generation: Option<u32>,
}

/// Query PCIe throughput, replay count, and link generation without waking or
/// modifying the GPU. Unsupported counters are returned as `None` individually.
pub fn query_nvml_pcie_telemetry(nvml: &Nvml, gpu_id: u32) -> NvmlPcieTelemetry {
    let Some(device) = find_nvml_device(nvml, gpu_id) else {
        return NvmlPcieTelemetry::default();
    };

    NvmlPcieTelemetry {
        tx_mibps: device
            .pcie_throughput(PcieUtilCounter::Send)
            .ok()
            .map(|kbps| kbps as f64 / 1024.0),
        rx_mibps: device
            .pcie_throughput(PcieUtilCounter::Receive)
            .ok()
            .map(|kbps| kbps as f64 / 1024.0),
        replay_counter: device.pcie_replay_counter().ok(),
        current_generation: device.current_pcie_link_gen().ok(),
        max_generation: device.max_pcie_link_gen().ok(),
    }
}

/// Query the live (instantaneous) GPU power draw in watts via NVML.
///
/// Wraps `nvmlDeviceGetPowerUsage` (`Device::power_usage`), which reports the
/// current board power draw in milliwatts — the same reading `nvidia-smi`
/// shows. This is the only reliable live-draw source on laptop GPUs: the
/// NVAPI power-topology path (`NvAPI_GPU_ClientPowerTopologyGetStatus`) returns
/// a dimensionless percentage and is typically empty on mobile parts, while
/// [`query_nvml_power_watts`] reads the configurable power *limit*, not the
/// actual draw (and laptops usually have no user-configurable limit, so it
/// returns `None`).
///
/// `gpu_id` uses the NVAPI encoding: `PCI_Bus_Number × 256`.
pub fn query_nvml_power_draw_watts(nvml: &Nvml, gpu_id: u32) -> Option<f64> {
    let device = find_nvml_device(nvml, gpu_id)?;
    let mw = device.power_usage().ok()?;
    Some(milliwatts_to_watts(mw))
}

/// Query the current enforced power limit (live TGP cap) via NVML
/// `nvmlDeviceGetEnforcedPowerLimit` — the same "Current Power Limit"
/// nvidia-smi -q -d POWER reports. Preferred over the configurable management
/// limit, which returns NotSupported on most mobile GPUs.
pub fn query_nvml_power_limit_watts(nvml: &Nvml, gpu_id: u32) -> Option<f64> {
    let device = find_nvml_device(nvml, gpu_id)?;
    let mw = device.enforced_power_limit().ok()?;
    Some(milliwatts_to_watts(mw))
}

/// Query bidirectional real-time PCIe bandwidth (TX, RX) in MiB/s, as a thin
/// wrapper over [`query_nvml_pcie_telemetry`].
pub fn query_nvml_pcie_throughput_mibps(nvml: &Nvml, gpu_id: u32) -> (Option<f64>, Option<f64>) {
    let t = query_nvml_pcie_telemetry(nvml, gpu_id);
    (t.tx_mibps, t.rx_mibps)
}

/// Query the cumulative PCIe replay counter, as a thin wrapper over
/// [`query_nvml_pcie_telemetry`].
pub fn query_nvml_pcie_replay_counter(nvml: &Nvml, gpu_id: u32) -> Option<u32> {
    query_nvml_pcie_telemetry(nvml, gpu_id).replay_counter
}

/// Query VRAM usage in KiB via NVML `nvmlDeviceGetMemoryInfo`
/// (returns `(used_kib, total_kib, free_kib)`).
///
/// Fills the dashboard VRAM row on GPUs where NVAPI `GetMemoryInfo` yields
/// nothing — live on RTX PRO 6000 Blackwell Server / libnvidia-api 580.173.02
/// (`get-status` "Memory: N/A") — see
/// docs/reverse-engineering/nvapi/blackwell-pro6000-580-173-02-audit.md T2.
pub fn query_nvml_memory_kib(nvml: &Nvml, gpu_id: u32) -> Option<(u64, u64, u64)> {
    let device = find_nvml_device(nvml, gpu_id)?;
    let mem = device.memory_info().ok()?;
    Some((mem.used / 1024, mem.total / 1024, mem.free / 1024))
}

/// Query the current and maximum PCIe link generation, as a thin wrapper
/// over [`query_nvml_pcie_telemetry`]. Returns `(current, max)`.
pub fn query_nvml_pcie_link_gen(nvml: &Nvml, gpu_id: u32) -> (Option<u32>, Option<u32>) {
    let t = query_nvml_pcie_telemetry(nvml, gpu_id);
    (t.current_generation, t.max_generation)
}

pub fn set_nvml_auto_boost(nvml: &Nvml, gpu_id: u32, enabled: bool) -> Result<(), Error> {
    let mut device = find_nvml_device_err(nvml, gpu_id)?;
    device
        .set_auto_boosted_clocks(enabled)
        .map_err(|e| format_nvml_error("NVML Set Auto Boost Error", &e))
}

pub fn query_nvml_auto_boost(nvml: &Nvml, gpu_id: u32) -> Result<(bool, bool), Error> {
    let device = find_nvml_device_err(nvml, gpu_id)?;
    let info = device
        .auto_boosted_clocks_enabled()
        .map_err(|e| format_nvml_error("NVML Query Auto Boost Error", &e))?;
    Ok((info.is_enabled, info.is_enabled_default))
}

pub fn set_nvml_auto_boost_default(nvml: &Nvml, gpu_id: u32, enabled: bool) -> Result<(), Error> {
    let mut device = find_nvml_device_err(nvml, gpu_id)?;
    device
        .set_auto_boosted_clocks_default(enabled)
        .map_err(|e| format_nvml_error("NVML Set Auto Boost Default Error", &e))
}

pub fn set_nvml_api_restriction(
    nvml: &Nvml,
    gpu_id: u32,
    api_type: Api,
    restricted: bool,
) -> Result<(), Error> {
    let mut device = find_nvml_device_err(nvml, gpu_id)?;
    device
        .set_api_restricted(api_type, restricted)
        .map_err(|e| format_nvml_error("NVML Set API Restriction Error", &e))
}

pub fn query_nvml_api_restriction(nvml: &Nvml, gpu_id: u32, api_type: Api) -> Result<bool, Error> {
    let device = find_nvml_device_err(nvml, gpu_id)?;
    device
        .is_api_restricted(api_type)
        .map_err(|e| format_nvml_error("NVML Query API Restriction Error", &e))
}

pub fn set_nvml_power_limit(nvml: &Nvml, gpu_id: u32, limit_w: u32) -> Result<(), Error> {
    let mut device = find_nvml_device_err(nvml, gpu_id)?;
    device
        .set_power_management_limit(limit_w.saturating_mul(1000))
        .map_err(|e| Error::Custom(format!("NVML Set Power Limit Error: {:?}", e)))
}

// ---------------------------------------------------------------------------
// Clock offset get/set
// ---------------------------------------------------------------------------

/// Scale factor for NVML memory clock offsets (GDDR historical reason:
/// NVML reports/expects double the actual frequency).
const MEM_CLOCK_OFFSET_SCALE: i32 = 2;

/// Map a NVML `Clock` domain to the offset scale factor.
fn clock_offset_scale(clock: nvml_wrapper::enum_wrappers::device::Clock) -> i32 {
    match clock {
        nvml_wrapper::enum_wrappers::device::Clock::Memory => MEM_CLOCK_OFFSET_SCALE,
        _ => 1,
    }
}

pub fn get_nvml_clock_offset(
    nvml: &Nvml,
    gpu_id: u32,
    clock: nvml_wrapper::enum_wrappers::device::Clock,
    pstate: PerformanceState,
) -> Option<i32> {
    let device = find_nvml_device(nvml, gpu_id)?;
    let scale = clock_offset_scale(clock);
    device
        .clock_offset(clock, pstate)
        .ok()
        .map(|o| o.clock_offset_mhz / scale)
}

pub fn set_nvml_clock_offset(
    nvml: &Nvml,
    gpu_id: u32,
    clock: nvml_wrapper::enum_wrappers::device::Clock,
    pstate: PerformanceState,
    offset: i32,
) -> Result<(), Error> {
    let mut device = find_nvml_device_err(nvml, gpu_id)?;
    let scale = clock_offset_scale(clock);
    device
        .set_clock_offset(clock, pstate, offset.saturating_mul(scale))
        .map_err(|e| Error::Custom(format!("NVML Set Clock Offset Error: {:?}", e)))
}

// ---------------------------------------------------------------------------
// Temperature thresholds
// ---------------------------------------------------------------------------

#[allow(dead_code)]
pub fn set_nvml_temperature_threshold(
    nvml: &Nvml,
    gpu_id: u32,
    threshold: nvml_wrapper::enum_wrappers::device::TemperatureThreshold,
    limit_c: i32,
) -> Result<(), Error> {
    let device = find_nvml_device_err(nvml, gpu_id)?;
    device
        .set_temperature_threshold(threshold, limit_c)
        .map_err(|e| Error::Custom(format!("NVML Set Temperature Threshold Error: {:?}", e)))
}

#[allow(dead_code)]
pub fn set_nvml_temperature_limit(nvml: &Nvml, gpu_id: u32, limit_c: i32) -> Result<(), Error> {
    set_nvml_temperature_threshold(
        nvml,
        gpu_id,
        nvml_wrapper::enum_wrappers::device::TemperatureThreshold::GpuMax,
        limit_c,
    )
}

/// Set NVML's acoustic target-temperature channel (`ACOUSTIC_CURR`).
pub fn set_nvml_acoustic_temperature(nvml: &Nvml, gpu_id: u32, limit_c: i32) -> Result<(), Error> {
    set_nvml_temperature_threshold(
        nvml,
        gpu_id,
        nvml_wrapper::enum_wrappers::device::TemperatureThreshold::AcousticCurr,
        limit_c,
    )
}

#[allow(clippy::type_complexity)]
pub fn get_nvml_temperature_thresholds(
    nvml: &Nvml,
    gpu_id: u32,
) -> Option<Vec<(&'static str, Option<u32>)>> {
    let device = find_nvml_device(nvml, gpu_id)?;
    let thresholds = [
        (
            "Shutdown",
            nvml_wrapper::enum_wrappers::device::TemperatureThreshold::Shutdown,
        ),
        (
            "Slowdown",
            nvml_wrapper::enum_wrappers::device::TemperatureThreshold::Slowdown,
        ),
        (
            "MemoryMax",
            nvml_wrapper::enum_wrappers::device::TemperatureThreshold::MemoryMax,
        ),
        (
            "GpuMax",
            nvml_wrapper::enum_wrappers::device::TemperatureThreshold::GpuMax,
        ),
        (
            "AcousticMin",
            nvml_wrapper::enum_wrappers::device::TemperatureThreshold::AcousticMin,
        ),
        (
            "AcousticCurr",
            nvml_wrapper::enum_wrappers::device::TemperatureThreshold::AcousticCurr,
        ),
        (
            "AcousticMax",
            nvml_wrapper::enum_wrappers::device::TemperatureThreshold::AcousticMax,
        ),
        (
            "GpsCurr",
            nvml_wrapper::enum_wrappers::device::TemperatureThreshold::GpsCurr,
        ),
    ];
    Some(
        thresholds
            .iter()
            .map(|(name, threshold)| (*name, device.temperature_threshold(*threshold).ok()))
            .collect(),
    )
}

/// Legacy 9-bit NVML clocks-event-reason mask.
const THROTTLE_REASON_LEGACY_MASK: u64 = 0x1FF;
/// Full modern NVML clocks-event-reason mask, including Board Limit (0x200)
/// and Reliability (0x400) defined by current NVML headers.
const THROTTLE_REASON_EVENT_MASK: u64 = 0x7FF;
const THROTTLE_REASON_NAMES: [(&str, u64); 11] = [
    ("GPU Idle", 0x001),
    ("App Clock Setting", 0x002),
    ("SW Power Cap", 0x004),
    ("HW Slowdown", 0x008),
    ("Sync Boost", 0x010),
    ("SW Thermal", 0x020),
    ("HW Thermal", 0x040),
    ("HW Power Brake", 0x080),
    ("Display Clock", 0x100),
    ("Board Limit", 0x200),
    ("Reliability", 0x400),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NvmlThrottleReport {
    pub active_mask: u64,
    pub source: &'static str,
    pub unknown_active_bits: u64,
    pub fallback_reason: Option<String>,
    pub reasons: Vec<(&'static str, bool)>,
}

fn decode_throttle_reasons(
    active_mask: u64,
    include_extended: bool,
    source: &'static str,
    fallback_reason: Option<String>,
) -> NvmlThrottleReport {
    let known_mask = if include_extended {
        THROTTLE_REASON_EVENT_MASK
    } else {
        THROTTLE_REASON_LEGACY_MASK
    };
    let reason_count = if include_extended {
        THROTTLE_REASON_NAMES.len()
    } else {
        9
    };
    NvmlThrottleReport {
        active_mask,
        source,
        unknown_active_bits: active_mask & !known_mask,
        fallback_reason,
        reasons: THROTTLE_REASON_NAMES
            .iter()
            .take(reason_count)
            .map(|(name, flag)| (*name, active_mask & flag != 0))
            .collect(),
    }
}

/// Read the full clocks-event-reason bitmask. Prefer the modern
/// `nvmlDeviceGetCurrentClocksEventReasons` symbol (which exposes all 11
/// bits, including Board Limit and Reliability) and fall back to the legacy
/// 9-bit `nvmlDeviceGetCurrentClocksThrottleReasons` on older libraries.
pub fn get_nvml_throttle_reasons(nvml: &Nvml, gpu_id: u32) -> Result<NvmlThrottleReport, Error> {
    let device = find_nvml_device_err(nvml, gpu_id)?;
    // SAFETY: live NVML device handle from this `Nvml`.
    let handle = unsafe { device.handle() }.cast::<c_void>();
    let event_err = match raw_clocks_event_reasons(handle) {
        Ok(mask) => {
            return Ok(decode_throttle_reasons(
                mask,
                true,
                "nvmlDeviceGetCurrentClocksEventReasons",
                None,
            ));
        }
        Err(err) => err,
    };

    match device.current_throttle_reasons() {
        Ok(flags) => Ok(decode_throttle_reasons(
            flags.bits(),
            false,
            "nvmlDeviceGetCurrentClocksThrottleReasons",
            Some(event_err.to_string()),
        )),
        Err(legacy_err) => {
            let legacy = format_nvml_error(
                "nvmlDeviceGetCurrentClocksThrottleReasons failed",
                &legacy_err,
            );
            match (&event_err, &legacy) {
                (Error::Unsupported(_), Error::Unsupported(_)) => Err(Error::Unsupported(format!(
                    "NVML clocks event reasons unavailable: {event_err}; legacy fallback: {legacy}"
                ))),
                (Error::Unsupported(_), _) => Err(legacy),
                (_, Error::Unsupported(_)) => Err(event_err),
                _ => Err(Error::Custom(format!(
                    "NVML clocks event reasons failed: {event_err}; legacy fallback: {legacy}"
                ))),
            }
        }
    }
}

pub struct ViolationStatus {
    pub violation_time_ns: u64,
    pub reference_time_us: u64,
    pub error: Option<String>,
}

pub fn get_nvml_violation_status(
    nvml: &Nvml,
    gpu_id: u32,
) -> Result<Option<Vec<(&'static str, ViolationStatus)>>, Error> {
    use nvml_wrapper::enum_wrappers::device::PerformancePolicy;
    let device = find_nvml_device_err(nvml, gpu_id)?;
    let policies: &[(&str, PerformancePolicy)] = &[
        ("Pwr", PerformancePolicy::Power),
        ("Thrm", PerformancePolicy::Thermal),
        ("Syn-Boost", PerformancePolicy::SyncBoost),
        ("Brd-Lim", PerformancePolicy::BoardLimit),
        ("Idle", PerformancePolicy::LowUtilization),
        ("Rel", PerformancePolicy::Reliability),
        ("AppClk", PerformancePolicy::TotalAppClocks),
        ("BaseClk", PerformancePolicy::TotalBaseClocks),
    ];
    let mut results = Vec::new();
    for (name, policy) in policies {
        let status = match device.violation_status(*policy) {
            Ok(v) => ViolationStatus {
                violation_time_ns: v.violation_time,
                reference_time_us: v.reference_time,
                error: None,
            },
            Err(err) => ViolationStatus {
                violation_time_ns: 0,
                reference_time_us: 0,
                error: Some(format_nvml_error_text(
                    &format!("NVML violation_status {name}"),
                    &err,
                )),
            },
        };
        results.push((*name, status));
    }
    Ok(Some(results))
}

// ---------------------------------------------------------------------------
// P-State info and clock ranges
// ---------------------------------------------------------------------------

fn query_pstate_clock_range(
    device: &nvml_wrapper::Device<'_>,
    clock: nvml_wrapper::enum_wrappers::device::Clock,
    pstate: PerformanceState,
    domain: &str,
    gpu_id: u32,
) -> Result<(bool, u32, u32, Option<String>), Error> {
    match device.min_max_clock_of_pstate(clock, pstate) {
        Ok((min, max)) => Ok((true, min, max, None)),
        Err(err) if nvml_error_is_capability_refusal(&err) => Ok((
            false,
            0,
            0,
            Some(format_nvml_error_text(
                &format!("NVML P-State {domain} clock range for GPU {gpu_id}"),
                &err,
            )),
        )),
        Err(err) => Err(format_nvml_error(
            &format!("NVML P-State {domain} clock range for GPU {gpu_id}"),
            &err,
        )),
    }
}

pub fn get_nvml_pstate_info(nvml: &Nvml, gpu_id: u32) -> Result<Vec<NvmlPStateClockRange>, Error> {
    let device = find_nvml_device_err(nvml, gpu_id)?;
    let pstates = device.supported_performance_states().map_err(|err| {
        format_nvml_error(
            &format!("NVML supported_performance_states for GPU {gpu_id}"),
            &err,
        )
    })?;
    let mut res = Vec::with_capacity(pstates.len());
    for p in pstates {
        let (core_supported, min_core_mhz, max_core_mhz, core_clock_error) =
            query_pstate_clock_range(
                &device,
                nvml_wrapper::enum_wrappers::device::Clock::Graphics,
                p,
                "core",
                gpu_id,
            )?;
        let (memory_supported, min_memory_mhz, max_memory_mhz, memory_clock_error) =
            query_pstate_clock_range(
                &device,
                nvml_wrapper::enum_wrappers::device::Clock::Memory,
                p,
                "memory",
                gpu_id,
            )?;
        res.push(NvmlPStateClockRange {
            pstate: p,
            min_core_mhz,
            max_core_mhz,
            min_memory_mhz,
            max_memory_mhz,
            core_clock_supported: core_supported,
            memory_clock_supported: memory_supported,
            core_clock_error,
            memory_clock_error,
        });
    }
    Ok(res)
}

/// Returns supported memory clocks and, for each, the supported graphics clocks.
#[allow(clippy::type_complexity)]
pub fn get_nvml_supported_applications_clocks(
    nvml: &Nvml,
    gpu_id: u32,
) -> Result<Vec<(u32, Vec<u32>)>, Error> {
    let device = find_nvml_device_err(nvml, gpu_id)?;
    let mem_clocks = device.supported_memory_clocks().map_err(|err| {
        format_nvml_error(
            &format!("NVML supported_memory_clocks for GPU {gpu_id}"),
            &err,
        )
    })?;
    let mut supported = Vec::with_capacity(mem_clocks.len());
    for mc in mem_clocks {
        let gfx_clocks = device.supported_graphics_clocks(mc).map_err(|err| {
            format_nvml_error(
                &format!("NVML supported_graphics_clocks({mc} MHz) for GPU {gpu_id}"),
                &err,
            )
        })?;
        supported.push((mc, gfx_clocks));
    }
    Ok(supported)
}

// ---------------------------------------------------------------------------
// Fan speed queries
// ---------------------------------------------------------------------------

pub fn get_nvml_min_max_fan_speed(nvml: &Nvml, gpu_id: u32) -> Option<(u32, u32)> {
    let device = find_nvml_device(nvml, gpu_id)?;
    device.min_max_fan_speed().ok()
}

/// Current fan duty in percent. Tries the v2 symbol (modern NVML) first,
/// then falls back to the v1 `nvmlDeviceGetFanSpeed` raw call — legacy NVML
/// (R391) only exports the latter, and it answers on GPUs where the v2
/// family is absent (verified: nvidia-smi renders the same number).
pub fn get_nvml_fan_speed_current(nvml: &Nvml, gpu_id: u32) -> Option<u32> {
    let device = find_nvml_device(nvml, gpu_id)?;
    if let Ok(speed) = device.fan_speed(0) {
        return Some(speed);
    }
    // SAFETY: live NVML device handle from this `Nvml`.
    v1_fan_speed(unsafe { device.handle() }.cast())
}

/// Query the number of fans, preserving the root NVML status. Fanless
/// server GPUs legitimately return `Ok(0)`; an unsupported query surfaces
/// `Error::Unsupported` instead of collapsing to `None`.
pub fn get_nvml_num_fans(nvml: &Nvml, gpu_id: u32) -> Result<u32, Error> {
    let device = find_nvml_device_err(nvml, gpu_id)?;
    match device.num_fans() {
        Ok(count) => Ok(count),
        Err(num_err) => {
            // Legacy NVML (e.g. R391) lacks `nvmlDeviceGetNumFans` AND the
            // wrapper's `fan_speed()` binds the `_v2` symbol (also absent
            // there) — both fail at the symbol level. Fall back to a raw call
            // of `nvmlDeviceGetFanSpeed` v1, present since the earliest NVML:
            // index 0 answering means one fan.
            #[cfg(windows)]
            {
                // SAFETY: the handle is a live NVML device obtained from this `Nvml`.
                if v1_fan_speed(unsafe { device.handle() }.cast()).is_some() {
                    return Ok(1);
                }
            }
            Err(format_nvml_error(
                &format!("NVML num_fans for GPU {gpu_id}"),
                &num_err,
            ))
        }
    }
}

/// Raw `nvmlDeviceGetFanSpeed` (v1) call against the resolved nvml.dll.
/// Windows reuses the already-loaded module for the same absolute path, so
/// this never double-loads the library nvml-wrapper initialized. The handle
/// is cached for the process lifetime on purpose — dlclose would only drop
/// OUR reference, but re-opening per call is wasted work.
#[cfg(windows)]
fn v1_fan_speed(device: *mut std::ffi::c_void) -> Option<u32> {
    use std::sync::OnceLock;

    struct RawLib(libloading::Library);
    unsafe impl Send for RawLib {}
    unsafe impl Sync for RawLib {}

    static LIB: OnceLock<Option<RawLib>> = OnceLock::new();
    let lib = LIB
        .get_or_init(|| {
            // SAFETY: Library::new only loads a DLL (same-path loads reuse the
            // module nvml-wrapper already loaded).
            crate::dll_path::resolved_nvml_path()
                .and_then(|path| unsafe { libloading::Library::new(path) }.ok())
                .map(RawLib)
        })
        .as_ref()?;

    type FanSpeedFn = unsafe extern "C" fn(device: *mut std::ffi::c_void, speed: *mut u32) -> i32;
    let sym: libloading::Symbol<FanSpeedFn> =
        unsafe { lib.0.get(b"nvmlDeviceGetFanSpeed\0") }.ok()?;
    let mut speed: u32 = 0;
    let rc = unsafe { sym(device, &mut speed) };
    if rc == 0 { Some(speed) } else { None }
}

#[cfg(not(windows))]
fn v1_fan_speed(_device: *mut std::ffi::c_void) -> Option<u32> {
    None
}

// ---------------------------------------------------------------------------
// Fan control
// ---------------------------------------------------------------------------

pub fn parse_nvml_fan_control_policy(policy_raw: &str) -> Result<FanControlPolicy, Error> {
    // "auto" is deliberately NOT an alias here: it is reset semantics
    // (restore the firmware/default control policy), not a curve strategy.
    // Routing it to TemperatureContinousSw switches the fan onto the
    // ClientFanPolicies table, which is unpopulated by default (0/2/6 RPM
    // stall until 84C).
    match policy_raw.to_ascii_lowercase().as_str() {
        "continuous" => Ok(FanControlPolicy::TemperatureContinousSw),
        "manual" => Ok(FanControlPolicy::Manual),
        _ => Err(Error::Custom(format!(
            "Invalid NVML fan policy '{}'. Expected continuous/manual",
            policy_raw
        ))),
    }
}

pub fn set_fan_speed(
    nvml: &Nvml,
    gpu_id: u32,
    fan_idx: u32,
    policy: FanControlPolicy,
    level: u32,
) -> Result<(), Error> {
    if level > 100 {
        return Err(Error::Custom(format!(
            "Invalid fan level {}: expected 0..100",
            level
        )));
    }
    if let Ok(count) = get_nvml_num_fans(nvml, gpu_id)
        && fan_idx >= count
    {
        return Err(Error::Custom(if count == 0 {
            format!("fanless GPU {gpu_id} (NVML reports 0 fans) — cannot set fan index {fan_idx}")
        } else {
            format!(
                "fan index {fan_idx} out of range: GPU {gpu_id} reports {count} fan(s) (valid 0..{})",
                count - 1
            )
        }));
    }
    let mut device = find_nvml_device_err(nvml, gpu_id)?;
    device
        .set_fan_control_policy(fan_idx, policy)
        .map_err(|e| Error::Custom(format!("NVML Set Fan Control Policy Error: {:?}", e)))?;
    device
        .set_fan_speed(fan_idx, level)
        .map_err(|e| Error::Custom(format!("NVML Set Fan Speed Error: {:?}", e)))
}

pub fn set_default_fan_speed(nvml: &Nvml, gpu_id: u32, fan_idx: u32) -> Result<(), Error> {
    if let Ok(count) = get_nvml_num_fans(nvml, gpu_id)
        && fan_idx >= count
    {
        return Err(Error::Custom(if count == 0 {
            format!("fanless GPU {gpu_id} (NVML reports 0 fans) — cannot reset fan index {fan_idx}")
        } else {
            format!(
                "fan index {fan_idx} out of range: GPU {gpu_id} reports {count} fan(s) (valid 0..{})",
                count - 1
            )
        }));
    }
    let mut device = find_nvml_device_err(nvml, gpu_id)?;
    device
        .set_default_fan_speed(fan_idx)
        .map_err(|e| Error::Custom(format!("NVML Set Default Fan Speed Error: {:?}", e)))
}

/// 全局 nvmlShutdown —— TDR/驱动重启恢复专用。
///
/// TDR(OC 不稳定超时 → 驱动重启)后,进程缓存的 [`Nvml`] 实例与内核的
/// 通道已死,设备/冷却器策略调用报 NotFound(风扇控制surface成"找不到
/// policy");而 [`Nvml::init()`] 对已初始化的库直接返回 AlreadyInitialized
/// (nvmlInit_v2 语义),`Nvml` 的 Drop 又不会 shutdown —— 普通
/// refresh 重建不出活的 NVML 实例。恢复必须先显式 nvmlShutdown 复位
/// 进程级 NVML 状态,再重新 init 重枚举。
///
/// 实现走 raw 符号(libloading 直调 nvmlShutdown):旧 Nvml 实例的 Arc
/// 快照可能仍被并发轮询持有拿不到所有权;Windows 对同路径重复加载复用
/// 同一模块,这里新开的 Library 句柄就是 nvml-wrapper 已加载的那个实例。
/// shutdown 后旧实例的全部调用返回 Uninitialized —— 调用方必须紧跟重新
/// init 并重建 inventory 缓存。
///
/// 库不可达/符号缺失 → `Ok`(进程本就没有可复位的 NVML 状态,让随后的
/// init 报真实错误);shutdown 调用本身返回非零 → `Err`。
pub fn force_nvml_shutdown() -> Result<(), Error> {
    use std::sync::OnceLock;

    struct RawLib(libloading::Library);
    unsafe impl Send for RawLib {}
    unsafe impl Sync for RawLib {}

    // 进程生命周期缓存(与 v1_fan_speed 同一模式):同路径重复加载复用
    // 同一模块,缓存只省重复解析,不改变语义。
    static LIB: OnceLock<Option<RawLib>> = OnceLock::new();
    let lib = LIB
        .get_or_init(|| {
            crate::dll_path::resolved_nvml_path()
                .and_then(|path| unsafe { libloading::Library::new(path) }.ok())
                .map(RawLib)
        })
        .as_ref()
        .ok_or_else(|| {
            Error::Custom("nvmlShutdown recovery: nvml.dll not resolvable".to_string())
        })?;
    let sym: libloading::Symbol<unsafe extern "C" fn() -> i32> =
        unsafe { lib.0.get(b"nvmlShutdown\0") }
            .map_err(|e| Error::Custom(format!("nvmlShutdown symbol lookup failed: {e}")))?;
    let rc = unsafe { sym() };
    if rc == 0 {
        Ok(())
    } else {
        Err(Error::Custom(format!("nvmlShutdown returned code {rc}")))
    }
}

// ---------------------------------------------------------------------------
// P-State lock (via memory clock window)
// ---------------------------------------------------------------------------

const NVML_PSTATE_LOCK_MARGIN_MHZ: u32 = 50;

fn nvml_ranges_overlap(a_min: u32, a_max: u32, b_min: u32, b_max: u32) -> bool {
    a_min <= b_max && b_min <= a_max
}

pub(crate) fn build_supported_pstate_list(pstates: &[NvmlPStateClockRange]) -> String {
    pstates
        .iter()
        .map(|range| {
            nvml_pstate_to_str(range.pstate)
                .trim_start_matches('P')
                .to_string()
        })
        .collect::<Vec<_>>()
        .join(",")
}

pub(crate) fn find_pstate_entry<'a>(
    pstates: &'a [NvmlPStateClockRange],
    target_pstate: PerformanceState,
    gpu_id: u32,
    supported_list: &str,
) -> Result<&'a NvmlPStateClockRange, Error> {
    pstates
        .iter()
        .find(|range| range.pstate == target_pstate)
        .ok_or_else(|| {
            Error::Custom(format!(
                "{} is not reported by NVML for GPU {}. Supported NVML P-States: {}",
                nvml_pstate_to_str(target_pstate),
                gpu_id,
                supported_list
            ))
        })
}

pub(crate) fn collect_outside_requested_range(
    overlapping_pstates: &[(Result<u8, Error>, &'static str)],
    min_index: u8,
    max_index: u8,
) -> Vec<&'static str> {
    overlapping_pstates
        .iter()
        .filter_map(|(reported_index, reported_label)| {
            reported_index.as_ref().ok().and_then(|reported_index| {
                if *reported_index < min_index || *reported_index > max_index {
                    Some(*reported_label)
                } else {
                    None
                }
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// P-State lock (via memory clock window)
// ---------------------------------------------------------------------------

pub fn set_nvml_pstate_lock(
    nvml: &Nvml,
    gpu_id: u32,
    first_pstate: PerformanceState,
    second_pstate: PerformanceState,
) -> Result<(String, u32, u32, Option<String>), Error> {
    let pstates = get_nvml_pstate_info(nvml, gpu_id)?;

    let first_index = nvml_pstate_to_index(first_pstate)?;
    let second_index = nvml_pstate_to_index(second_pstate)?;
    let (high_perf_pstate, low_perf_pstate, min_index, max_index) = if first_index <= second_index {
        (first_pstate, second_pstate, first_index, second_index)
    } else {
        (second_pstate, first_pstate, second_index, first_index)
    };
    let range_label = if min_index == max_index {
        nvml_pstate_to_str(high_perf_pstate).to_string()
    } else {
        format!(
            "{}-{}",
            nvml_pstate_to_str(high_perf_pstate),
            nvml_pstate_to_str(low_perf_pstate)
        )
    };
    let supported_list = build_supported_pstate_list(&pstates);
    let high_perf_entry = find_pstate_entry(&pstates, high_perf_pstate, gpu_id, &supported_list)?;
    let low_perf_entry = find_pstate_entry(&pstates, low_perf_pstate, gpu_id, &supported_list)?;

    let min_target_mem_clock_mhz = low_perf_entry.min_memory_mhz;
    let max_target_mem_clock_mhz = high_perf_entry.max_memory_mhz;
    if min_target_mem_clock_mhz == 0 && max_target_mem_clock_mhz == 0 {
        return Err(Error::Custom(format!(
            "memory P-State clock range is unavailable/zero for {range_label} on GPU {gpu_id} \
             (unified-memory / GB10 SoC or NVML memory reporting N/A) — refusing to derive a \
             spurious 0-{margin} MHz memory lock; use an explicit locked-memory-clock window instead",
            margin = NVML_PSTATE_LOCK_MARGIN_MHZ
        )));
    }
    if max_target_mem_clock_mhz == 0 || max_target_mem_clock_mhz < min_target_mem_clock_mhz {
        return Err(Error::Custom(format!(
            "memory P-State clock range for {range_label} on GPU {gpu_id} is invalid \
             (min={min_target_mem_clock_mhz} MHz, max={max_target_mem_clock_mhz} MHz) — refusing to derive a memory lock"
        )));
    }
    let min_lock_mhz = min_target_mem_clock_mhz.saturating_sub(NVML_PSTATE_LOCK_MARGIN_MHZ);
    let max_lock_mhz = max_target_mem_clock_mhz.saturating_add(NVML_PSTATE_LOCK_MARGIN_MHZ);

    let overlapping_pstates = pstates
        .iter()
        .filter(|range| {
            nvml_ranges_overlap(
                range.min_memory_mhz,
                range.max_memory_mhz,
                min_lock_mhz,
                max_lock_mhz,
            )
        })
        .map(|range| {
            (
                nvml_pstate_to_index(range.pstate),
                nvml_pstate_to_str(range.pstate),
            )
        })
        .collect::<Vec<_>>();

    let outside_requested_range =
        collect_outside_requested_range(&overlapping_pstates, min_index, max_index);

    // Mirror the NVAPI variant's policy: overlapping P-States outside the
    // requested range (identical memory clocks after a VBIOS edit) are a
    // warning, not an error — the window cannot exclude them by construction,
    // so lock anyway and surface the caveat via the 4th output element.
    let warning = if outside_requested_range.is_empty() {
        None
    } else {
        Some(format!(
            "{} maps to memory lock window {}-{} MHz, which also overlaps NVML P-States outside the requested range: {} — applying anyway (the window cannot exclude them; use --nvml-locked-mem-clocks for a manual range if exclusion is required).",
            range_label,
            min_lock_mhz,
            max_lock_mhz,
            outside_requested_range.join(", "),
        ))
    };

    set_nvml_mem_locked_clocks(nvml, gpu_id, min_lock_mhz, max_lock_mhz)?;
    Ok((range_label, min_lock_mhz, max_lock_mhz, warning))
}

// ---------------------------------------------------------------------------
// Application clocks and locked clocks
// ---------------------------------------------------------------------------

pub fn set_nvml_applications_clocks(
    nvml: &Nvml,
    gpu_id: u32,
    mem_clock_mhz: u32,
    graphics_clock_mhz: u32,
) -> Result<(), Error> {
    let mut device = find_nvml_device_err(nvml, gpu_id)?;
    device
        .set_applications_clocks(mem_clock_mhz, graphics_clock_mhz)
        .map_err(|e| Error::Custom(format!("NVML Set Applications Clocks Error: {:?}", e)))
}

pub fn reset_nvml_applications_clocks(nvml: &Nvml, gpu_id: u32) -> Result<(), Error> {
    let mut device = find_nvml_device_err(nvml, gpu_id)?;
    device
        .reset_applications_clocks()
        .map_err(|e| Error::Custom(format!("NVML Reset Applications Clocks Error: {:?}", e)))
}

pub fn set_nvml_core_locked_clocks(
    nvml: &Nvml,
    gpu_id: u32,
    min_clock_mhz: u32,
    max_clock_mhz: u32,
) -> Result<(), Error> {
    let mut device = find_nvml_device_err(nvml, gpu_id)?;
    device
        .set_gpu_locked_clocks(
            nvml_wrapper::enums::device::GpuLockedClocksSetting::Numeric {
                min_clock_mhz,
                max_clock_mhz,
            },
        )
        .map_err(|e| Error::Custom(format!("NVML Set GPU Locked Clocks Error: {:?}", e)))
}

pub fn reset_nvml_core_locked_clocks(nvml: &Nvml, gpu_id: u32) -> Result<(), Error> {
    let mut device = find_nvml_device_err(nvml, gpu_id)?;
    device
        .reset_gpu_locked_clocks()
        .map_err(|e| Error::Custom(format!("NVML Reset GPU Locked Clocks Error: {:?}", e)))
}

pub fn set_nvml_mem_locked_clocks(
    nvml: &Nvml,
    gpu_id: u32,
    min_clock_mhz: u32,
    max_clock_mhz: u32,
) -> Result<(), Error> {
    let mut device = find_nvml_device_err(nvml, gpu_id)?;
    device
        .set_mem_locked_clocks(min_clock_mhz, max_clock_mhz)
        .map_err(|e| Error::Custom(format!("NVML Set Memory Locked Clocks Error: {:?}", e)))
}

pub fn reset_nvml_mem_locked_clocks(nvml: &Nvml, gpu_id: u32) -> Result<(), Error> {
    let mut device = find_nvml_device_err(nvml, gpu_id)?;
    device
        .reset_mem_locked_clocks()
        .map_err(|e| Error::Custom(format!("NVML Reset Memory Locked Clocks Error: {:?}", e)))
}

#[cfg(test)]
mod tests {
    use super::milliwatts_to_watts;
    use super::*;

    #[test]
    fn milliwatt_conversion_avoids_f32_rounding_noise() {
        let watts = milliwatts_to_watts(16286);
        assert_eq!(watts, 16.286);
        assert_eq!(serde_json::json!(watts).to_string(), "16.286");
    }

    #[test]
    fn decode_throttle_reasons_event_mask_exposes_board_limit_and_reliability() {
        let report = decode_throttle_reasons(
            0x400 | 0x004,
            true,
            "nvmlDeviceGetCurrentClocksEventReasons",
            None,
        );
        assert_eq!(report.active_mask, 0x404);
        assert_eq!(report.unknown_active_bits, 0);
        assert_eq!(report.reasons.len(), 11);
        assert!(report.reasons.contains(&("Board Limit", false)));
        assert!(report.reasons.contains(&("Reliability", true)));
        assert!(report.reasons.contains(&("SW Power Cap", true)));
        assert!(report.reasons.contains(&("GPU Idle", false)));

        let unknown = decode_throttle_reasons(0x800 | 0x4, true, "event", None);
        assert_eq!(unknown.unknown_active_bits, 0x800);

        let legacy = decode_throttle_reasons(
            0x400 | 0x2,
            false,
            "nvmlDeviceGetCurrentClocksThrottleReasons",
            Some("event fallback".to_string()),
        );
        assert_eq!(legacy.reasons.len(), 9);
        assert_eq!(legacy.unknown_active_bits, 0x400);
        assert!(legacy.reasons.contains(&("App Clock Setting", true)));
    }

    #[test]
    fn format_nvml_error_maps_capability_refusals_to_unsupported() {
        let err = format_nvml_error("NVML num_fans for GPU 1", &NvmlError::NotSupported);
        assert!(matches!(err, Error::Unsupported(_)));
        assert!(err.to_string().contains("not supported"));
        let err = format_nvml_error(
            "NVML supported_memory_clocks for GPU 1",
            &NvmlError::FunctionNotFound,
        );
        assert!(matches!(err, Error::Unsupported(_)));
        let err = format_nvml_error(
            "NVML num_fans for GPU 1",
            &NvmlError::FailedToLoadSymbol("missing".to_string()),
        );
        assert!(matches!(err, Error::Unsupported(_)));
        let err = format_nvml_error("NVML probe", &NvmlError::GpuLost);
        assert!(matches!(err, Error::Custom(_)));
        assert!(!err.to_string().starts_with("not supported"));
    }
}
