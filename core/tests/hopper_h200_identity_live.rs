//! Live read-only Hopper (H100/H200) public-getter identity probe.
//!
//! SAFETY: only documented/public NVAPI getters are issued here
//! (`EnumPhysicalGPUs`, `GetShortName`, `GetFullName`, `GetVbiosVersionString`,
//! `GetArchInfo`, `GetRamBusWidth`, `GetBusId`, `GetBusSlotId`). This file
//! deliberately does NOT call:
//!   * counter MEASURE (`0xFB8F61EC`, RM `0x20809018`),
//!   * FreqsEnum (`0x40BDDB36`, RM `0x2080901a`),
//!   * direct MEASURE (`0x527FC458`, RM `0x20809006`),
//!   * private ClkDomains/VFP/PerfPolicies handlers,
//!   * the raw RM ioctl lane (`core::rm`),
//!   * or any Set/SetControl write API.
//!
//! Run only after explicit approval on the target host:
//!   cargo test -p nvoc-core --test hopper_h200_identity_live -- --nocapture --ignored
//!
//! Purpose: first-live confirmation of the static GH100 model on an H200
//! (driver 580.173.02): raw `GetArchInfo` id/implementation/revision,
//! short/full name, VBIOS version string, RAM bus width and NVAPI bus ids.
//! It is intentionally narrower and safer than
//! `nvapi-rs/tests/hopper_h100_identity_live.rs`, which also attempts the
//! direct MEASURE path.

use nvapi::hi::Gpu;
use nvapi::sys::gpu::{NV_GPU_ARCH_INFO_V1, NvAPI_GPU_GetArchInfo};

#[test]
#[ignore = "live read-only H200/H100 public-getter identity probe; explicit approval required"]
fn hopper_h200_identity_safe_live() {
    nvapi::initialize().expect("NVAPI init");
    let gpus = Gpu::enumerate().expect("enumerate NVAPI GPUs");
    println!("NVAPI enumerated {} GPU(s)", gpus.len());
    for (idx, hi) in gpus.iter().enumerate() {
        let gpu = hi.inner();
        let h = *gpu.handle();
        println!("== NVAPI GPU {idx} ==");
        println!("  short_name  = {:?}", gpu.short_name());
        println!("  full_name   = {:?}", gpu.full_name());
        println!("  vbios       = {:?}", gpu.vbios_version_string());
        println!("  uuid        = {:?}", gpu.uuid());
        println!(
            "  architecture= {:?}",
            gpu.architecture().map(|a| a.to_string())
        );
        println!("  ram_bus_width = {:?}", gpu.ram_bus_width());
        println!("  bus_id      = {:?}", gpu.bus_id());
        println!("  bus_slot_id = {:?}", gpu.bus_slot_id());

        let mut arch = NV_GPU_ARCH_INFO_V1::default();
        // SAFETY: `h` is a live physical-GPU handle from enumeration and
        // `arch` is a properly initialized versioned V1 struct matching the
        // API contract; the call is a read-only public Getter.
        let rc = unsafe { NvAPI_GPU_GetArchInfo(h, std::ptr::from_mut(&mut arch).cast()) };
        println!(
            "  GetArchInfo rc={rc} version={:#x} raw={arch:?}",
            arch.version.data
        );
    }
}
