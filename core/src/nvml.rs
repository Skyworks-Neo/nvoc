use super::conv::{nvml_pstate_to_index, nvml_pstate_to_str};
use super::error::Error;
use super::target::GpuId;
use nvml_wrapper::Nvml;
use nvml_wrapper::enum_wrappers::device::{Api, PcieUtilCounter, PerformanceState};
use nvml_wrapper::enums::device::FanControlPolicy;

pub type NvmlPStateClockRange = (PerformanceState, u32, u32, u32, u32);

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
        .map_err(|e| Error::Custom(format!("NVML Set Auto Boost Error: {:?}", e)))
}

pub fn query_nvml_auto_boost(nvml: &Nvml, gpu_id: u32) -> Result<(bool, bool), Error> {
    let device = find_nvml_device_err(nvml, gpu_id)?;
    let info = device
        .auto_boosted_clocks_enabled()
        .map_err(|e| Error::Custom(format!("NVML Query Auto Boost Error: {:?}", e)))?;
    Ok((info.is_enabled, info.is_enabled_default))
}

pub fn set_nvml_auto_boost_default(nvml: &Nvml, gpu_id: u32, enabled: bool) -> Result<(), Error> {
    let mut device = find_nvml_device_err(nvml, gpu_id)?;
    device
        .set_auto_boosted_clocks_default(enabled)
        .map_err(|e| Error::Custom(format!("NVML Set Auto Boost Default Error: {:?}", e)))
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
        .map_err(|e| Error::Custom(format!("NVML Set API Restriction Error: {:?}", e)))
}

pub fn query_nvml_api_restriction(nvml: &Nvml, gpu_id: u32, api_type: Api) -> Result<bool, Error> {
    let device = find_nvml_device_err(nvml, gpu_id)?;
    device
        .is_api_restricted(api_type)
        .map_err(|e| Error::Custom(format!("NVML Query API Restriction Error: {:?}", e)))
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

pub fn get_nvml_throttle_reasons(nvml: &Nvml, gpu_id: u32) -> Option<Vec<(&'static str, bool)>> {
    use nvml_wrapper::bitmasks::device::ThrottleReasons;
    let device = find_nvml_device(nvml, gpu_id)?;
    let reasons = device.current_throttle_reasons().ok()?;
    let names: &[(&str, ThrottleReasons)] = &[
        ("GPU Idle", ThrottleReasons::GPU_IDLE),
        (
            "App Clock Setting",
            ThrottleReasons::APPLICATIONS_CLOCKS_SETTING,
        ),
        ("SW Power Cap", ThrottleReasons::SW_POWER_CAP),
        ("HW Slowdown", ThrottleReasons::HW_SLOWDOWN),
        ("Sync Boost", ThrottleReasons::SYNC_BOOST),
        ("SW Thermal", ThrottleReasons::SW_THERMAL_SLOWDOWN),
        ("HW Thermal", ThrottleReasons::HW_THERMAL_SLOWDOWN),
        ("HW Power Brake", ThrottleReasons::HW_POWER_BRAKE_SLOWDOWN),
        ("Display Clock", ThrottleReasons::DISPLAY_CLOCK_SETTING),
    ];
    Some(
        names
            .iter()
            .map(|(name, flag)| (*name, reasons.contains(*flag)))
            .collect(),
    )
}

pub struct ViolationStatus {
    pub violation_time_ns: u64,
    pub reference_time_us: u64,
}

pub fn get_nvml_violation_status(
    nvml: &Nvml,
    gpu_id: u32,
) -> Option<Vec<(&'static str, ViolationStatus)>> {
    use nvml_wrapper::enum_wrappers::device::PerformancePolicy;
    let device = find_nvml_device(nvml, gpu_id)?;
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
        let status = device
            .violation_status(*policy)
            .ok()
            .map(|v| ViolationStatus {
                violation_time_ns: v.violation_time,
                reference_time_us: v.reference_time,
            })
            .unwrap_or(ViolationStatus {
                violation_time_ns: 0,
                reference_time_us: 0,
            });
        results.push((*name, status));
    }
    Some(results)
}

// ---------------------------------------------------------------------------
// P-State info and clock ranges
// ---------------------------------------------------------------------------

pub fn get_nvml_pstate_info(nvml: &Nvml, gpu_id: u32) -> Option<Vec<NvmlPStateClockRange>> {
    let device = find_nvml_device(nvml, gpu_id)?;
    let pstates = device.supported_performance_states().ok()?;
    let mut res = Vec::new();
    for p in pstates {
        let core_clock = device
            .min_max_clock_of_pstate(nvml_wrapper::enum_wrappers::device::Clock::Graphics, p)
            .unwrap_or((0, 0));
        let mem_clock = device
            .min_max_clock_of_pstate(nvml_wrapper::enum_wrappers::device::Clock::Memory, p)
            .unwrap_or((0, 0));
        res.push((p, core_clock.0, core_clock.1, mem_clock.0, mem_clock.1));
    }
    Some(res)
}

/// Returns supported memory clocks and, for each, the supported graphics clocks.
#[allow(clippy::type_complexity)]
pub fn get_nvml_supported_applications_clocks(
    nvml: &Nvml,
    gpu_id: u32,
) -> Option<Vec<(u32, Vec<u32>)>> {
    let device = find_nvml_device(nvml, gpu_id)?;
    let mut supported = Vec::new();
    if let Ok(mem_clocks) = device.supported_memory_clocks() {
        for mc in mem_clocks {
            if let Ok(gfx_clocks) = device.supported_graphics_clocks(mc) {
                supported.push((mc, gfx_clocks));
            } else {
                supported.push((mc, vec![]));
            }
        }
    }
    Some(supported)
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

pub fn get_nvml_num_fans(nvml: &Nvml, gpu_id: u32) -> Option<u32> {
    let device = find_nvml_device(nvml, gpu_id)?;
    if let Ok(count) = device.num_fans() {
        return Some(count);
    }
    // Legacy NVML (e.g. R391) lacks `nvmlDeviceGetNumFans` AND the wrapper's
    // `fan_speed()` binds the `_v2` symbol (also absent there) — both fail at
    // the symbol level. Fall back to a raw call of `nvmlDeviceGetFanSpeed` v1,
    // present since the earliest NVML: index 0 answering means one fan.
    // SAFETY: the handle is a live NVML device obtained from this `Nvml`.
    let speed = v1_fan_speed(unsafe { device.handle() }.cast());
    if speed.is_some() {
        return Some(1);
    }
    None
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
    if let Some(count) = get_nvml_num_fans(nvml, gpu_id)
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
    if let Some(count) = get_nvml_num_fans(nvml, gpu_id)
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
        .map(|(reported_pstate, _, _, _, _)| {
            nvml_pstate_to_str(*reported_pstate)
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
        .find(|(reported_pstate, _, _, _, _)| *reported_pstate == target_pstate)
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
    let pstates = get_nvml_pstate_info(nvml, gpu_id).ok_or_else(|| {
        Error::Custom(format!(
            "Failed to query NVML P-State information for GPU {}",
            gpu_id
        ))
    })?;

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

    let min_target_mem_clock_mhz = low_perf_entry.3;
    let max_target_mem_clock_mhz = high_perf_entry.4;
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
        .filter(|(_, _, _, min_mem_mhz, max_mem_mhz)| {
            nvml_ranges_overlap(*min_mem_mhz, *max_mem_mhz, min_lock_mhz, max_lock_mhz)
        })
        .map(|(reported_pstate, _, _, _, _)| {
            (
                nvml_pstate_to_index(*reported_pstate),
                nvml_pstate_to_str(*reported_pstate),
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

    #[test]
    fn milliwatt_conversion_avoids_f32_rounding_noise() {
        let watts = milliwatts_to_watts(16286);
        assert_eq!(watts, 16.286);
        assert_eq!(serde_json::json!(watts).to_string(), "16.286");
    }
}
