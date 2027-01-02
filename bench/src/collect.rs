//! Read-only hardware observations. CUDA ordinals need not match NVML.
use anyhow::{Context, Result, ensure};
use nvml_wrapper::Nvml;
use nvml_wrapper::enum_wrappers::device::{Clock, PerformanceState};
use nvoc_core::{gpu_id_from_nvml_device, nvml};
use nvoc_vbios::families;

use crate::proto::{GPU, OC, public_model, valid_driver, valid_vbios};
use crate::unlock::{parse_pci_bdf, pci_arch, product_arch};

#[derive(Default)]
pub struct Hardware {
    pub gpu: GPU,
    pub bar1_mib: Option<i32>,
    pub oc: Option<OC>,
}

fn pci_pair(id: u32) -> String {
    format!("{:04x}:{:04x}", id & 0xffff, id >> 16)
}

fn live_oc(
    current_mw: Option<u32>,
    default_mw: Option<u32>,
    core: Option<i32>,
    memory: Option<i32>,
) -> Option<OC> {
    let modified = current_mw.zip(default_mw).is_some_and(|(a, b)| a != b)
        || core.unwrap_or_default() != 0
        || memory.unwrap_or_default() != 0;
    // NVML reports the settings, but cannot identify which tool applied them.
    modified.then(|| OC {
        power_limit_w: current_mw
            .map(|mw| mw.div_ceil(1000) as i32 - i32::from(mw % 1000 < 500 && mw % 1000 != 0)),
        core_offset_mhz: core,
        mem_offset_mhz: memory,
        ..OC::default()
    })
}

pub fn preflight_nvml() -> Result<()> {
    let nvml = Nvml::init().context("failed to initialize NVML")?;
    let count = nvml
        .device_count()
        .context("failed to query NVML devices")?;
    ensure!(count > 0, "NVML reported no NVIDIA GPUs");
    Ok(())
}

/// Never borrow readings from another GPU if a CUDA BDF fails to resolve.
/// With no BDF, an ordinal is unambiguous only on a single-device system.
pub fn collect(gpu_index: u32, pci_bdf: Option<&str>) -> Result<Hardware> {
    let nvml = Nvml::init().context("failed to initialize NVML")?;
    let device = if let Some(bdf) = pci_bdf {
        let address = parse_pci_bdf(bdf).context("invalid CUDA PCI BDF")?;
        nvml.device_by_pci_bus_id(address.to_string())
            .with_context(|| format!("NVML could not find GPU at {address}"))?
    } else {
        let count = nvml
            .device_count()
            .context("failed to query NVML devices")?;
        ensure!(
            count == 1,
            "cannot resolve GPU ordinal {gpu_index} without a PCI BDF on a {count}-GPU system"
        );
        nvml.device_by_index(gpu_index)
            .with_context(|| format!("NVML could not open GPU {gpu_index}"))?
    };
    let pci = device.pci_info().context("failed to read NVML PCI info")?;
    let pci_id = pci_pair(pci.pci_device_id);
    let subsys_id = pci
        .pci_sub_system_id
        .filter(|id| *id != 0 && *id != u32::MAX)
        .map(pci_pair)
        .unwrap_or_default();
    let vbios = device
        .vbios_version()
        .ok()
        .filter(|v| valid_vbios(v))
        .unwrap_or_default()
        .to_ascii_lowercase();
    let driver = nvml
        .sys_driver_version()
        .ok()
        .filter(|v| valid_driver(v))
        .unwrap_or_default();
    let info = families::architecture((pci.pci_device_id >> 16) as u16, &[&vbios]);
    let raw_name = device.name().unwrap_or_default();
    let mut name = public_model(&raw_name);
    if name.is_empty() && info.product != "unknown PCI device" {
        name = public_model(&info.product);
    }
    let mut arch = pci_arch(&pci_id);
    if arch.is_empty()
        && let Some(family) = info.family.filter(|f| f.in_scope())
    {
        arch = family.name();
    }
    if arch.is_empty() {
        let hint = if !raw_name.is_empty() {
            raw_name.as_str()
        } else {
            info.product.as_str()
        };
        arch = product_arch(hint);
    }
    let bar1_mib = device
        .bar1_memory_info()
        .ok()
        .and_then(|m| i32::try_from(m.total >> 20).ok());
    let id = gpu_id_from_nvml_device(&device).ok();
    let offset = |clock| nvml::get_nvml_clock_offset(&nvml, id?.0, clock, PerformanceState::Zero);
    let oc = live_oc(
        device.power_management_limit().ok(),
        device.power_management_limit_default().ok(),
        offset(Clock::Graphics),
        offset(Clock::Memory),
    );
    Ok(Hardware {
        gpu: GPU {
            pci_id,
            subsys_id,
            arch: arch.into(),
            name,
            vbios,
            driver,
        },
        bar1_mib,
        oc,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vendor_is_the_low_word() {
        assert_eq!(pci_pair(0x2216_10de), "10de:2216");
        assert_eq!(pci_pair(0x138b_196e), "196e:138b");
    }

    #[test]
    fn stock_or_missing_measurements_do_not_imply_oc() {
        assert!(live_oc(None, None, None, None).is_none());
        assert!(live_oc(Some(320000), None, None, Some(0)).is_none());
        assert!(live_oc(Some(320000), Some(320000), Some(0), Some(0)).is_none());
        let oc = live_oc(Some(350000), Some(320000), None, Some(0)).unwrap();
        assert_eq!(oc.power_limit_w, Some(350));
        assert_eq!(oc.core_offset_mhz, None);
        assert_eq!(oc.mem_offset_mhz, Some(0));
        assert!(oc.tuned_by.is_empty());
        assert_eq!(
            live_oc(None, None, Some(-50), None)
                .unwrap()
                .core_offset_mhz,
            Some(-50)
        );
    }
}
