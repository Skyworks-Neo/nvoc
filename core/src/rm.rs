//! Linux RM info lane (`/dev/nvidiactl`) — LACT-parity driver-handle summary.
//!
//! LACT's `DriverHandle` opens the NVIDIA character devices, allocates
//! client/device/subdevice objects through `NV_ESC_RM_ALLOC` and runs
//! `NV_ESC_RM_CONTROL` (`NVOS54`) against the subdevice to read the FB/GR
//! facts NVAPI does not expose: RAM type & vendor, bus width, VRAM size,
//! L2 cache size, ROP cluster info and the global SM order. This module is
//! the read-only equivalent for nvoc's Linux path. Non-Linux builds carry
//! the data shape and report `platform_supported() == false`.

use crate::error::Error;

/// The `/dev/nvidiactl` FB/GR summary for one GPU.
#[derive(Debug, Clone, Default)]
pub struct RmGpuInfo {
    /// FB_INFO RAM_TYPE decoded (`GDDR6`, `GDDR6X`, `HBM2`, ...).
    pub ram_type: Option<String>,
    /// FB_INFO MEMORYINFO_VENDOR_ID decoded (`Samsung`, `Micron`, ...).
    pub ram_vendor: Option<String>,
    /// FB_INFO BUS_WIDTH (bits).
    pub bus_width: Option<u32>,
    /// FB_INFO RAM_SIZE (KiB).
    pub ram_size_kb: Option<u32>,
    /// FB_INFO L2CACHE_SIZE (bytes).
    pub l2_cache_size: Option<u32>,
    /// GR_GET_ROP_INFO trio.
    pub rop_unit_count: Option<u32>,
    pub rop_operations_factor: Option<u32>,
    pub rop_operations_count: Option<u32>,
    /// GR_GET_GLOBAL_SM_ORDER `numSm`.
    pub sm_count: Option<u32>,
    /// GR_GET_GLOBAL_SM_ORDER `numTpc`.
    pub num_tpc: Option<u32>,
}

/// Whether the RM lane can run on this platform (Linux with the NVIDIA
/// character devices present).
pub fn platform_supported() -> bool {
    imp::platform_supported()
}

/// Open the RM handle stack for device `minor_number` (from NVML
/// `minor_number()`) and collect the FB/GR summary.
pub fn collect(minor_number: u32) -> Result<RmGpuInfo, Error> {
    imp::collect(minor_number)
}

/// Explanatory note when FB_INFO RAM fields are absent while the GR/L2
/// summary succeeded. Kept platform-neutral: unified-memory SoCs and some
/// discrete/server configurations can omit these FB_INFO indices or return
/// zero; the absence is not proof of a unified-memory design.
pub fn fb_ram_note(info: &RmGpuInfo) -> Option<&'static str> {
    if info.ram_size_kb.is_none()
        && info.bus_width.is_none()
        && info.ram_type.is_none()
        && info.ram_vendor.is_none()
        && (info.l2_cache_size.is_some() || info.sm_count.is_some() || info.num_tpc.is_some())
    {
        Some(
            "FB_INFO RAM size/bus width/type/vendor are unavailable or unpopulated on this \
             GPU/platform (e.g. unified-memory SoC or unsupported FB_INFO fields); L2 cache, \
             ROP, SM and TPC counts remain valid",
        )
    } else {
        None
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use std::ffi::c_void;
    use std::fs::{File, OpenOptions};
    use std::os::fd::AsRawFd;
    use std::os::raw::c_int;
    use std::ptr;

    use crate::error::Error;

    use super::RmGpuInfo;

    pub fn platform_supported() -> bool {
        true
    }

    // --- constants (nv-ioctl-numbers.h / nv_escape.h / class headers) -------

    const NV_IOCTL_MAGIC: u64 = 0x46; // 'F'
    const NV_ESC_REGISTER_FD: u64 = 201; // NV_IOCTL_BASE + 1
    const NV_ESC_RM_ALLOC: u64 = 0x2B;
    const NV_ESC_RM_CONTROL: u64 = 0x2A;

    const NV01_DEVICE_0: u32 = 0x80;
    const NV20_SUBDEVICE_0: u32 = 0x2080;

    const NV2080_CTRL_CMD_FB_GET_INFO: u32 = 0x2080_1301;
    const NV2080_CTRL_CMD_GR_GET_ROP_INFO: u32 = 0x2080_1213;
    const NV2080_CTRL_CMD_GR_GET_GLOBAL_SM_ORDER: u32 = 0x2080_121B;

    const FB_INFO_INDEX_RAM_SIZE: u32 = 0x7;
    const FB_INFO_INDEX_BUS_WIDTH: u32 = 0xB;
    const FB_INFO_INDEX_RAM_TYPE: u32 = 0xD;
    const FB_INFO_INDEX_L2CACHE_SIZE: u32 = 0x1B;
    const FB_INFO_INDEX_MEMORYINFO_VENDOR_ID: u32 = 0x1C;

    // --- ioctl plumbing ------------------------------------------------------

    /// Linux uapi `_IOWR(TYPE, NR, SIZE)`: direction 3 (read|write).
    fn iowr(nr: u64, size: usize) -> u64 {
        (3u64 << 30) | ((size as u64 & 0x3FFF) << 16) | (NV_IOCTL_MAGIC << 8) | nr
    }

    unsafe extern "C" {
        fn ioctl(fd: c_int, request: std::os::raw::c_ulong, ...) -> c_int;
    }

    fn raw_ioctl(fd: c_int, nr: u64, request_size: usize, arg: *mut c_void) -> Result<(), Error> {
        // SAFETY: each call passes the request struct the RM ABI expects for
        // `nr` at the size baked into the request code (see the size asserts
        // on the Nvos* types below).
        let rc = unsafe { ioctl(fd, iowr(nr, request_size) as std::os::raw::c_ulong, arg) };
        if rc < 0 {
            return Err(Error::Custom(format!(
                "ioctl {nr:#x} failed: {}",
                std::io::Error::last_os_error()
            )));
        }
        Ok(())
    }

    // --- RM ABI structs (nvos.h / cl0080.h / cl2080.h / ctrl2080*) ----------

    #[repr(C)]
    #[derive(Default)]
    struct Nvos21Parameters {
        h_root: u32,
        h_object_parent: u32,
        h_object_new: u32,
        h_class: i32,
        p_alloc_parms: u64,
        params_size: u32,
        status: i32,
    }
    const _: () = assert!(std::mem::size_of::<Nvos21Parameters>() == 32);

    #[repr(C)]
    #[derive(Default)]
    struct Nvos64Parameters {
        h_root: u32,
        h_object_parent: u32,
        h_object_new: u32,
        h_class: i32,
        p_alloc_parms: u64,
        p_rights_requested: u64,
        params_size: u32,
        flags: u32,
        status: i32,
    }
    const _: () = assert!(std::mem::size_of::<Nvos64Parameters>() == 48);

    #[repr(C)]
    #[derive(Default)]
    struct Nvos54Parameters {
        h_client: u32,
        h_object: u32,
        cmd: i32,
        flags: u32,
        params: u64,
        params_size: u32,
        status: i32,
    }
    const _: () = assert!(std::mem::size_of::<Nvos54Parameters>() == 32);

    #[repr(C)]
    #[derive(Default)]
    struct Nv0080AllocParameters {
        device_id: u32,
        h_client_share: u32,
        h_target_client: u32,
        h_target_device: u32,
        flags: i32,
        va_space_size: u64,
        va_start_internal: u64,
        va_limit_internal: u64,
        va_mode: i32,
    }
    const _: () = assert!(std::mem::size_of::<Nv0080AllocParameters>() == 56);

    #[repr(C)]
    #[derive(Default)]
    struct Nv2080AllocParameters {
        sub_device_id: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Nv2080FbInfo {
        index: u32,
        data: u32,
    }

    #[repr(C)]
    struct Nv2080FbGetInfoParams {
        fb_info_list_size: u32,
        fb_info_list: u64,
    }
    const _: () = assert!(std::mem::size_of::<Nv2080FbGetInfoParams>() == 16);

    #[repr(C)]
    #[derive(Default)]
    struct Nv2080GrRopInfoParams {
        rop_unit_count: u32,
        rop_operations_factor: u32,
        rop_operations_count: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct GrGlobalSmId {
        gpc_id: u16,
        local_tpc_id: u16,
        local_sm_id: u16,
        global_tpc_id: u16,
        virtual_gpc_id: u16,
        migratable_tpc_id: u16,
        ugpu_id: u16,
        physical_cpc_id: u16,
        virtual_tpc_id: u16,
        /// 20-byte record stride (10 u16): the RM layout pads each SM
        /// record to 20 B so 512 records span 0x2800 exactly, placing
        /// numSm@0x2800 / numTpc@0x2802.
        reserved: u16,
    }
    const _: () = assert!(std::mem::size_of::<GrGlobalSmId>() == 20);

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Nv0080GrRouteInfo {
        flags: u32,
        _pad: u32,
        route: u64,
    }

    #[repr(C)]
    struct Nv2080GrGlobalSmOrderParams {
        global_sm_id: [GrGlobalSmId; 512],
        num_sm: u16,
        num_tpc: u16,
        _align: [u8; 4],
        gr_route_info: Nv0080GrRouteInfo,
    }
    const _: () = assert!(std::mem::size_of::<Nv2080GrGlobalSmOrderParams>() == 10264);

    // --- handle stack ---------------------------------------------------------

    struct RmHandle {
        nvidiactl: File,
        _device: File,
        client_handle: u32,
        subdevice_handle: u32,
    }

    impl RmHandle {
        fn open(minor_number: u32) -> Result<Self, Error> {
            let nvidiactl = OpenOptions::new()
                .read(true)
                .write(true)
                .open("/dev/nvidiactl")
                .map_err(|e| Error::Custom(format!("could not open /dev/nvidiactl: {e}")))?;

            // Client allocation: all-zero NVOS21 request, RM returns the new
            // client handle in hObjectNew (LACT DriverHandle::open parity).
            let mut client = Nvos21Parameters::default();
            raw_ioctl(
                nvidiactl.as_raw_fd(),
                NV_ESC_RM_ALLOC,
                std::mem::size_of::<Nvos21Parameters>(),
                ptr::from_mut(&mut client).cast(),
            )?;
            if client.status != 0 {
                return Err(Error::Custom(format!(
                    "RM client alloc failed with status {:#x}",
                    client.status
                )));
            }
            let client_handle = client.h_object_new;

            let device = OpenOptions::new()
                .read(true)
                .write(true)
                .open(format!("/dev/nvidia{minor_number}"))
                .map_err(|e| {
                    Error::Custom(format!("could not open /dev/nvidia{minor_number}: {e}"))
                })?;

            // Bind the device fd to the client. Correct ABI (LACT / RM
            // nv-ioctl): ioctl(device_fd, _IOWR('F', 0xC9, u32), &ctl_fd)
            // where the argument is the nvidiactl fd — the old reversed form
            // (ioctl on nvidiactl with device_fd by value) always failed.
            let mut ctl_fd = nvidiactl.as_raw_fd();
            raw_ioctl(
                device.as_raw_fd(),
                NV_ESC_REGISTER_FD,
                std::mem::size_of::<c_int>(),
                ptr::from_mut(&mut ctl_fd).cast(),
            )?;

            let mut device_params = Nv0080AllocParameters {
                device_id: minor_number,
                ..Nv0080AllocParameters::default()
            };
            let device_handle = alloc_object(
                nvidiactl.as_raw_fd(),
                client_handle,
                client_handle,
                NV01_DEVICE_0,
                ptr::from_mut(&mut device_params).cast(),
                std::mem::size_of::<Nv0080AllocParameters>(),
            )?;

            let mut subdevice_params = Nv2080AllocParameters::default();
            let subdevice_handle = alloc_object(
                nvidiactl.as_raw_fd(),
                client_handle,
                device_handle,
                NV20_SUBDEVICE_0,
                ptr::from_mut(&mut subdevice_params).cast(),
                std::mem::size_of::<Nv2080AllocParameters>(),
            )?;

            Ok(Self {
                nvidiactl,
                _device: device,
                client_handle,
                subdevice_handle,
            })
        }

        fn rm_control<T>(&self, cmd: u32, params: &mut T) -> Result<(), Error> {
            let mut request = Nvos54Parameters {
                h_client: self.client_handle,
                h_object: self.subdevice_handle,
                cmd: cmd as i32,
                flags: 0,
                params: ptr::from_mut(params).addr() as u64,
                params_size: std::mem::size_of::<T>() as u32,
                status: 0,
            };
            raw_ioctl(
                self.nvidiactl.as_raw_fd(),
                NV_ESC_RM_CONTROL,
                std::mem::size_of::<Nvos54Parameters>(),
                ptr::from_mut(&mut request).cast(),
            )?;
            if request.status != 0 {
                return Err(Error::Custom(format!(
                    "RM control {cmd:#x} failed with status {:#x}",
                    request.status
                )));
            }
            Ok(())
        }

        fn fb_info(&self, indices: &[u32]) -> Result<Vec<Nv2080FbInfo>, Error> {
            if indices.is_empty() {
                return Ok(Vec::new());
            }
            let mut infos: Vec<Nv2080FbInfo> = indices
                .iter()
                .map(|&index| Nv2080FbInfo { index, data: 0 })
                .collect();
            let mut params = fb_get_info_params(&mut infos);
            self.rm_control(NV2080_CTRL_CMD_FB_GET_INFO, &mut params)?;
            Ok(infos)
        }

        fn collect_info(&self) -> Result<RmGpuInfo, Error> {
            let mut info = RmGpuInfo::default();

            let fb = self.fb_info(&[
                FB_INFO_INDEX_RAM_SIZE,
                FB_INFO_INDEX_BUS_WIDTH,
                FB_INFO_INDEX_RAM_TYPE,
                FB_INFO_INDEX_L2CACHE_SIZE,
                FB_INFO_INDEX_MEMORYINFO_VENDOR_ID,
            ])?;
            apply_fb_info(&mut info, &fb);

            let mut rop = Nv2080GrRopInfoParams::default();
            if self
                .rm_control(NV2080_CTRL_CMD_GR_GET_ROP_INFO, &mut rop)
                .is_ok()
            {
                info.rop_unit_count = Some(rop.rop_unit_count).filter(|&v| v != 0);
                info.rop_operations_factor = Some(rop.rop_operations_factor);
                info.rop_operations_count = Some(rop.rop_operations_count).filter(|&v| v != 0);
            }

            // ~10 KB params blob — keep it heap-side (exact 10264 B layout).
            let mut sm_order = Box::new(Nv2080GrGlobalSmOrderParams {
                global_sm_id: [GrGlobalSmId::default(); 512],
                num_sm: 0,
                num_tpc: 0,
                _align: [0; 4],
                gr_route_info: Nv0080GrRouteInfo::default(),
            });
            if self
                .rm_control(NV2080_CTRL_CMD_GR_GET_GLOBAL_SM_ORDER, &mut *sm_order)
                .is_ok()
            {
                apply_sm_order(&mut info, sm_order.num_sm, sm_order.num_tpc);
            }

            Ok(info)
        }
    }

    fn alloc_object(
        fd: c_int,
        root: u32,
        parent: u32,
        class: u32,
        params: *mut c_void,
        params_size: usize,
    ) -> Result<u32, Error> {
        let mut request = Nvos64Parameters {
            h_root: root,
            h_object_parent: parent,
            h_object_new: 0,
            h_class: class as i32,
            p_alloc_parms: params.addr() as u64,
            p_rights_requested: 0,
            params_size: params_size as u32,
            flags: 0,
            status: 0,
        };
        raw_ioctl(
            fd,
            NV_ESC_RM_ALLOC,
            std::mem::size_of::<Nvos64Parameters>(),
            ptr::from_mut(&mut request).cast(),
        )?;
        if request.status != 0 {
            return Err(Error::Custom(format!(
                "RM alloc of class {class:#x} failed with status {:#x}",
                request.status
            )));
        }
        Ok(request.h_object_new)
    }

    /// Build the RM FB_GET_INFO request parameters. `fb_info_list` must point
    /// at the Vec's element buffer (`fb_info_list_size` × 8 B, in/out), NOT at
    /// the Vec header on the stack: the kernel writes the returned `data`
    /// dwords through this pointer, and passing `&mut infos` overwrites the
    /// Vec's (ptr, cap, len) metadata and crashes on the next access (F1/G31).
    fn fb_get_info_params(infos: &mut [Nv2080FbInfo]) -> Nv2080FbGetInfoParams {
        Nv2080FbGetInfoParams {
            fb_info_list_size: infos.len() as u32,
            fb_info_list: infos.as_mut_ptr() as u64,
        }
    }

    /// Apply the known-5 FB_INFO batch (RAM size/bus width/type/L2/vendor) to
    /// the summary, keeping each field None for a zero/unknown value.
    fn apply_fb_info(info: &mut RmGpuInfo, fb: &[Nv2080FbInfo]) {
        info.ram_size_kb = fb.first().map(|i| i.data).filter(|&d| d != 0);
        info.bus_width = fb.get(1).map(|i| i.data).filter(|&d| d != 0);
        info.ram_type = fb.get(2).and_then(|i| decode_ram_type(i.data));
        info.l2_cache_size = fb.get(3).map(|i| i.data).filter(|&d| d != 0);
        info.ram_vendor = fb.get(4).and_then(|i| decode_ram_vendor(i.data));
    }

    /// Apply the GR_GET_GLOBAL_SM_ORDER counts to the summary, keeping each
    /// field None for a zero count.
    fn apply_sm_order(info: &mut RmGpuInfo, num_sm: u16, num_tpc: u16) {
        info.sm_count = Some(u32::from(num_sm)).filter(|&v| v != 0);
        info.num_tpc = Some(u32::from(num_tpc)).filter(|&v| v != 0);
    }

    fn decode_ram_type(value: u32) -> Option<String> {
        let name = match value {
            0x1 => "SDRAM",
            0x2 => "DDR1",
            0x3 => "DDR2",
            0x4 => "GDDR2",
            0x5 => "GDDR3",
            0x6 => "GDDR4",
            0x7 => "DDR3",
            0x8 => "GDDR5",
            0x9 => "LPDDR2",
            0xC => "SDDR4",
            0xD => "LPDDR4",
            0xE => "HBM1",
            0xF => "HBM2",
            0x10 => "GDDR5X",
            0x11 => "GDDR6",
            0x12 => "GDDR6X",
            0x13 => "LPDDR5",
            0x14 => "HBM3",
            0x15 => "GDDR7",
            0x16 => "HBM4",
            _ => return None,
        };
        Some(name.to_owned())
    }

    fn decode_ram_vendor(value: u32) -> Option<String> {
        let name = match value {
            0x1 => "Samsung",
            0x2 => "Qimonda",
            0x3 => "Elpida",
            0x4 => "Etron",
            0x5 => "Nanya",
            0x6 => "SK Hynix",
            0x7 => "Mosel",
            0x8 => "Winbond",
            0x9 => "ESMT",
            0xF => "Micron",
            _ => return None,
        };
        Some(name.to_owned())
    }

    pub fn collect(minor_number: u32) -> Result<RmGpuInfo, Error> {
        RmHandle::open(minor_number)?.collect_info()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Regression F1/G31: the FB_GET_INFO request must pass the element
        /// buffer address, not the Vec header address. The old code passed
        /// `ptr::from_mut(&mut infos)`, so the kernel's in-place answer
        /// overwrote the Vec's ptr/len/cap and the caller SIGSEGV'd.
        #[test]
        fn fb_batch_request_points_at_vec_elements_not_header() {
            let mut infos: Vec<Nv2080FbInfo> = (0..5u32)
                .map(|index| Nv2080FbInfo { index, data: 0 })
                .collect();
            let header_addr = ptr::from_mut(&mut infos).addr() as u64;
            let element_addr = infos.as_ptr() as u64;
            let params = fb_get_info_params(&mut infos);
            assert_eq!(params.fb_info_list_size, 5);
            assert_eq!(params.fb_info_list, element_addr);
            assert_ne!(params.fb_info_list, header_addr);
            assert_eq!(
                params.fb_info_list as usize % std::mem::align_of::<Nv2080FbInfo>(),
                0
            );
            // Empty batches never issue a request.
            let mut empty: Vec<Nv2080FbInfo> = Vec::new();
            assert_eq!(fb_get_info_params(&mut empty).fb_info_list_size, 0);
        }

        /// GR_GET_GLOBAL_SM_ORDER exposes both SM and TPC counts (GB10 G32
        /// audit: 48 SM / 24 TPC); zero counts stay None.
        #[test]
        fn sm_order_apply_sets_sm_and_tpc_counts() {
            let mut info = RmGpuInfo::default();
            apply_sm_order(&mut info, 48, 24);
            assert_eq!(info.sm_count, Some(48));
            assert_eq!(info.num_tpc, Some(24));

            let mut empty = RmGpuInfo::default();
            apply_sm_order(&mut empty, 0, 0);
            assert_eq!(empty.sm_count, None);
            assert_eq!(empty.num_tpc, None);
        }

        /// Regression F1/G31 known-5 batch decode: the five canonical
        /// FB_INFO indices map to the public summary fields in order.
        #[test]
        fn fb_known_five_batch_decodes_summary_fields() {
            let fb = [
                Nv2080FbInfo {
                    index: FB_INFO_INDEX_RAM_SIZE,
                    data: 0x00C0_0000, // 12 GiB in KiB
                },
                Nv2080FbInfo {
                    index: FB_INFO_INDEX_BUS_WIDTH,
                    data: 384,
                },
                Nv2080FbInfo {
                    index: FB_INFO_INDEX_RAM_TYPE,
                    data: 0x11, // GDDR6
                },
                Nv2080FbInfo {
                    index: FB_INFO_INDEX_L2CACHE_SIZE,
                    data: 0x0060_0000,
                },
                Nv2080FbInfo {
                    index: FB_INFO_INDEX_MEMORYINFO_VENDOR_ID,
                    data: 0x0F, // Micron
                },
            ];
            let mut info = RmGpuInfo::default();
            apply_fb_info(&mut info, &fb);
            assert_eq!(info.ram_size_kb, Some(0x00C0_0000));
            assert_eq!(info.bus_width, Some(384));
            assert_eq!(info.ram_type.as_deref(), Some("GDDR6"));
            assert_eq!(info.l2_cache_size, Some(0x0060_0000));
            assert_eq!(info.ram_vendor.as_deref(), Some("Micron"));

            // Short batch / zero / unknown values stay None instead of
            // mis-indexing or inventing a decode.
            let mut partial = RmGpuInfo::default();
            apply_fb_info(&mut partial, &[Nv2080FbInfo { index: 7, data: 0 }]);
            assert_eq!(partial.ram_size_kb, None);
            assert_eq!(partial.bus_width, None);
            assert_eq!(partial.ram_type, None);
            assert_eq!(partial.l2_cache_size, None);
            assert_eq!(partial.ram_vendor, None);
        }

        #[test]
        fn fb_ram_note_is_platform_neutral_and_requires_gr_proof() {
            let mut info = RmGpuInfo::default();
            assert!(super::super::fb_ram_note(&info).is_none());
            info.sm_count = Some(132);
            info.l2_cache_size = Some(50 * 1024 * 1024);
            let note = super::super::fb_ram_note(&info).expect("note for populated GR/L2");
            assert!(note.contains("unavailable or unpopulated"), "{note}");
            assert!(note.contains("GPU/platform"), "{note}");
            assert!(!note.contains("unified-memory SoC;"), "{note}");
            info.ram_size_kb = Some(80 * 1024 * 1024);
            assert!(super::super::fb_ram_note(&info).is_none());
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use crate::error::Error;

    use super::RmGpuInfo;

    pub fn platform_supported() -> bool {
        false
    }

    pub fn collect(_minor_number: u32) -> Result<RmGpuInfo, Error> {
        Err(Error::Custom(
            "the /dev/nvidiactl RM info lane requires Linux".to_owned(),
        ))
    }
}
