//! Fixed, single-stream GEMM benchmark. The engine returns only measurements
//! and local device identifiers. Publishing a score is the caller's decision.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const GEMM4K_SUITE: &str = "gemm4k_v1";
pub const GEMM4K_MATRIX_N: usize = 4096;

#[derive(Clone, Debug)]
pub struct BenchSuiteConfig {
    pub gpu_index: u32,
    pub warmup_iters: u32,
    pub iters: u32,
    pub cuda_lib_version: Option<String>,
    pub cuda_lib_mirror: Option<String>,
    pub cuda_lib_dir: Option<PathBuf>,
}

impl Default for BenchSuiteConfig {
    fn default() -> Self {
        Self {
            gpu_index: 0,
            warmup_iters: 3,
            iters: 20,
            cuda_lib_version: None,
            cuda_lib_mirror: None,
            cuda_lib_dir: None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct BenchReceipt {
    pub suite: String,
    pub matrix_n: usize,
    pub iters: u32,
    pub fp16_tflops: f64,
    pub bf16_tflops: f64,
    pub tf32_tflops: f64,
    pub fp32_tflops: f64,
    pub clock_med_mhz: u32,
    pub clock_max_mhz: u32,
    pub power_med_w: f64,
    pub power_max_w: f64,
    pub temp_max_c: u32,
    /// Worst sampled relative L2 error across the measured precisions.
    pub rel_err: f64,
    /// A nonzero value invalidates the measurement, even with low rel_err.
    pub sdc_errors: u64,
    pub active_sm_count: Option<u32>,
    pub active_tpc_count: Option<u32>,
    pub sm_per_tpc: Option<u32>,
    pub pci_bdf: Option<String>,
    pub device_name: Option<String>,
}

#[cfg(not(feature = "cuda"))]
pub fn run_gemm4k_v1(_: &BenchSuiteConfig) -> Result<BenchReceipt, String> {
    Err("nvbench was built without CUDA support".into())
}

#[cfg(any(feature = "cuda", test))]
fn median(samples: &mut [f64]) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    samples.sort_unstable_by(f64::total_cmp);
    let mid = samples.len() / 2;
    samples[(samples.len() - 1) / 2].midpoint(samples[mid])
}

#[cfg(any(feature = "cuda", test))]
fn sm_per_tpc(major: i32, minor: i32) -> Option<u32> {
    match (major, minor) {
        (6, 0) | (7, 5..) | (8.., _) => Some(2), // GP100 and Turing or newer
        (6, 1) => Some(1),                       // GP102 through GP108
        _ => None,
    }
}

#[cfg(any(feature = "cuda", test))]
fn ptx_target(major: i32, minor: i32) -> i32 {
    (major * 10 + minor).min(75)
}

#[cfg(any(feature = "cuda", test))]
fn fastest(
    count: usize,
    mut time: impl FnMut(usize) -> Result<f64, crate::BackendError>,
) -> Result<usize, crate::BackendError> {
    let mut best = Err(crate::BackendError::Unsupported(
        "no GEMM candidates".into(),
    ));
    let mut seconds = f64::INFINITY;
    for index in 0..count {
        match time(index) {
            Ok(t) if t > 0.0 && t < seconds => {
                best = Ok(index);
                seconds = t;
            }
            Err(e) if best.is_err() => best = Err(e),
            _ => {}
        }
    }
    best
}

#[cfg(feature = "cuda")]
pub use cuda::run_gemm4k_v1;

#[cfg(feature = "cuda")]
mod cuda {
    use super::*;
    use crate::cuda_backend::{
        CudaBackend, enumerate_cuda_devices,
        gemm_lt::{LtDtype, LtShapeKey},
        lib_provision::{self, CudaLibProvision},
    };
    use crate::{
        Backend, BackendError, PrecisionKind, PrecisionSpec, Telemetry, TelemetrySample,
        VerifyConfig, make_random_host_matrix, parse_precision_list,
    };
    use cudarc::driver::{CudaStream, DevicePtr, DevicePtrMut, DeviceRepr, ValidAsZeroBits};
    use half::{bf16, f16};
    use libloading::Library;
    use std::ffi::{CString, c_char, c_void};
    use std::ptr::{from_mut, from_ref, null_mut};
    use std::sync::Arc;
    use std::time::Instant;

    const N: usize = GEMM4K_MATRIX_N;

    // Run in the backend's current CUDA context. One writer per block records
    // its SM, not a mask indexed by %smid (IDs can be sparse). Encode id + 1
    // so an unwritten zero never counts as an observation of SM 0.
    fn probe_sms(stream: &Arc<CudaStream>, target: i32) -> Option<u32> {
        const BLOCKS: u32 = 16384;
        let ptx = CString::new(format!(
            r#".version 6.4
.target sm_{target}
.address_size 64
.visible .entry sample_sms(.param .u64 dest)
{{
    .reg .pred %p;
    .reg .u32 %r<3>;
    .reg .u64 %rd<3>;
    mov.u32 %r0, %tid.x;
    setp.ne.u32 %p, %r0, 0;
    @%p ret;
    ld.param.u64 %rd0, [dest];
    mov.u32 %r1, %ctaid.x;
    mul.wide.u32 %rd1, %r1, 4;
    add.u64 %rd2, %rd0, %rd1;
    mov.u32 %r2, %smid;
    add.u32 %r2, %r2, 1;
    st.global.u32 [%rd2], %r2;
    ret;
}}
"#
        ))
        .ok()?;
        type Handle = *mut c_void;
        type Load = unsafe extern "system" fn(*mut Handle, *const c_void) -> i32;
        type Get = unsafe extern "system" fn(*mut Handle, Handle, *const c_char) -> i32;
        type Launch = unsafe extern "system" fn(
            Handle,
            u32,
            u32,
            u32,
            u32,
            u32,
            u32,
            u32,
            Handle,
            *mut Handle,
            *mut Handle,
        ) -> i32;
        type Unload = unsafe extern "system" fn(Handle) -> i32;

        let mut ids = stream.alloc_zeros::<u32>(BLOCKS as usize).ok()?;
        let driver = if cfg!(windows) {
            "nvcuda.dll"
        } else {
            "libcuda.so.1"
        };
        // SAFETY: driver API signatures use CUDAAPI, CUresult and opaque
        // handles. All symbols outlive the launches. The sole kernel argument
        // is a device pointer to BLOCKS words, held until the stream finishes.
        unsafe {
            let lib = Library::new(driver).ok()?;
            let load = lib.get::<Load>(b"cuModuleLoadData\0").ok()?;
            let get = lib.get::<Get>(b"cuModuleGetFunction\0").ok()?;
            let launch = lib.get::<Launch>(b"cuLaunchKernel\0").ok()?;
            let unload = lib.get::<Unload>(b"cuModuleUnload\0").ok()?;
            let mut module = null_mut();
            let mut function = null_mut();
            if load(&mut module, ptx.as_ptr().cast()) != 0 {
                return None;
            }
            let (mut ptr, _guard) = ids.device_ptr_mut(stream);
            let mut args = [from_mut(&mut ptr).cast()];
            let ok = get(&mut function, module, c"sample_sms".as_ptr()) == 0
                && launch(
                    function,
                    BLOCKS,
                    1,
                    1,
                    256,
                    1,
                    1,
                    0,
                    stream.cu_stream().cast(),
                    args.as_mut_ptr(),
                    null_mut(),
                ) == 0
                && stream.synchronize().is_ok();
            unload(module);
            if !ok {
                return None;
            }
        }
        let mut ids = stream.clone_dtoh(&ids).ok()?;
        ids.sort_unstable();
        ids.dedup();
        if ids.first() == Some(&0) {
            None
        } else {
            Some(ids.len() as u32)
        }
    }

    fn driver_error(err: impl std::fmt::Display) -> BackendError {
        BackendError::Other(err.to_string())
    }

    // A^T B in column-major layout: the first output column consists of
    // contiguous dot products with B's first column. An independent f64
    // reference complements the device detector's tolerance pass/fail counts.
    fn relative_error<T: Copy + Into<f32>>(a: &[T], b: &[T], output: &[T]) -> f64 {
        let mut error = 0.0;
        let mut norm = 0.0;
        for (row, value) in a.as_chunks::<N>().0.iter().zip(output) {
            let expected: f64 = row
                .iter()
                .zip(b)
                .map(|(&x, &y)| f64::from(x.into()) * f64::from(y.into()))
                .sum();
            error += (expected - f64::from((*value).into())).powi(2);
            norm += expected.powi(2);
        }
        (error / norm).sqrt()
    }

    struct PrecisionPlan<T> {
        dtype: LtDtype,
        type_code: u32,
        convert: fn(f32) -> T,
    }

    fn measure<T: DeviceRepr + ValidAsZeroBits + Copy + Into<f32>>(
        backend: &mut CudaBackend,
        cfg: &BenchSuiteConfig,
        spec: &PrecisionSpec,
        plan: PrecisionPlan<T>,
        nvml_target: Option<(u32, [u8; 16])>,
        samples: &mut Vec<TelemetrySample>,
    ) -> Result<(f64, f64, u64), BackendError> {
        let PrecisionPlan {
            dtype,
            type_code,
            convert,
        } = plan;
        let key = LtShapeKey {
            dtype,
            size: N as u32,
            ta: true,
            tb: false,
            fast_accum: false,
        };
        let stream = backend.stream_handle();
        let lane = backend.lt_for_lane_mut(0);
        let count = lane.heuristic_count(key)?;
        if count == 0 {
            return Err(BackendError::Unsupported(format!(
                "no {} kernel",
                spec.name
            )));
        }
        let matrix = |seed| {
            make_random_host_matrix(N, seed)
                .data
                .into_iter()
                .map(convert)
                .collect::<Vec<_>>()
        };
        let (host_a, host_b) = (matrix(1), matrix(2));
        let a = stream.clone_htod(&host_a).map_err(driver_error)?;
        let b = stream.clone_htod(&host_b).map_err(driver_error)?;
        let mut c = stream.alloc_zeros::<T>(N * N).map_err(driver_error)?;
        let seconds = {
            let (ap, _a) = a.device_ptr(&stream);
            let (bp, _b) = b.device_ptr(&stream);
            let (cp, _c) = c.device_ptr_mut(&stream);
            let (alpha, beta) = (1.0f32, 0.0f32);
            let mut time = |index, warmup, iters| -> Result<f64, BackendError> {
                let mut launch = || {
                    lane.launch(
                        &stream,
                        key,
                        index,
                        ap as *const _,
                        bp as *const _,
                        cp as *mut _,
                        None,
                        None,
                        from_ref(&alpha).cast(),
                        from_ref(&beta).cast(),
                    )
                };
                for _ in 0..warmup {
                    launch()?;
                }
                stream.synchronize().map_err(driver_error)?;
                let start = Instant::now();
                for _ in 0..iters {
                    launch()?;
                }
                stream.synchronize().map_err(driver_error)?;
                Ok(start.elapsed().as_secs_f64())
            };
            let index = fastest(count, |i| time(i, 1, 3))?;
            if let Some((idx, uuid)) = nvml_target {
                use std::sync::{
                    Arc,
                    atomic::{AtomicBool, Ordering},
                };
                let stop = Arc::new(AtomicBool::new(false));
                let flag = Arc::clone(&stop);
                let handle = std::thread::spawn(move || {
                    let t = Telemetry::open(idx, Some(uuid));
                    let mut collected = Vec::new();
                    while !flag.load(Ordering::Relaxed) {
                        if let Some(s) = t.sample() {
                            collected.push(s);
                        }
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                    collected
                });
                let result = time(index, cfg.warmup_iters, cfg.iters);
                stop.store(true, Ordering::Relaxed);
                if let Ok(collected) = handle.join() {
                    samples.extend(collected);
                }
                result?
            } else {
                time(index, cfg.warmup_iters, cfg.iters)?
            }
        };
        if seconds <= 0.0 {
            return Err(driver_error("GEMM timer did not advance"));
        }
        let output = stream.clone_dtoh(&c.slice(..128)).map_err(driver_error)?;
        let relative = relative_error(&host_a, &host_b, &output);
        backend.run_gemm_verify(
            spec,
            &[a],
            &[b],
            &[c],
            N,
            key.ta,
            key.tb,
            type_code,
            type_code,
            type_code,
            None,
            None,
            42,
            VerifyConfig {
                gemm_every: 1,
                ..VerifyConfig::default()
            },
        )?;
        let stats = backend.verify_drain();
        if stats.ops_checked == 0 {
            return Err(driver_error("ride-on-load GEMM verification did not run"));
        }
        let errors = (stats.total_errors + stats.mismatches + stats.nonfinite).max(u64::from(
            stats.first_error.is_some() || !relative.is_finite(),
        ));
        let tflops = 2.0 * (N as f64).powi(3) * f64::from(cfg.iters) / seconds / 1e12;
        Ok((
            tflops,
            if relative.is_finite() { relative } else { 1.0 },
            errors,
        ))
    }

    // prepare() already preloads Windows DLLs. On Linux, resolve the
    // versioned SONAMEs in-process before cudarc's first lookup. The dynamic
    // loader doesn't re-read LD_LIBRARY_PATH after the process starts.
    #[cfg(target_os = "linux")]
    fn preload(dir: &std::path::Path, major: u32) -> Result<Vec<Library>, String> {
        let mut libs = Vec::new();
        for name in ["cudart", "nvrtc", "cublasLt", "cublas"] {
            let Some(path) = [format!("lib{name}.so.{major}"), format!("lib{name}.so")]
                .into_iter()
                .map(|file| dir.join(file))
                .find(|path| path.is_file())
            else {
                if name == "cublasLt" {
                    return Err(format!("cuBLASLt missing from {}", dir.display()));
                }
                continue;
            };
            // SAFETY: the cache is populated by the existing CUDA provisioner
            // or supplied explicitly via --cuda-lib-dir. Hold the libraries
            // for the whole lifetime of the backend.
            libs.push(
                unsafe { Library::new(&path) }
                    .map_err(|err| format!("loading {}: {err}", path.display()))?,
            );
        }
        Ok(libs)
    }

    /// Measure all supported gemm4k_v1 precisions on one CUDA ordinal.
    pub fn run_gemm4k_v1(cfg: &BenchSuiteConfig) -> Result<BenchReceipt, String> {
        if cfg.iters == 0 {
            return Err("gemm4k_v1 requires a positive iteration count".into());
        }
        // Verify the driver and ordinal before attempting runtime provisioning.
        let device = enumerate_cuda_devices()
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|d| d.device_index == cfg.gpu_index)
            .ok_or_else(|| format!("CUDA device {} not found", cfg.gpu_index))?;
        let major = lib_provision::build_cuda_major();
        let mut provision = CudaLibProvision {
            version: cfg.cuda_lib_version.clone(),
            mirror: cfg.cuda_lib_mirror.clone(),
            dir: cfg.cuda_lib_dir.clone(),
        };
        if provision.dir.is_none() {
            if provision.version.is_none()
                && !unsafe {
                    cudarc::cublaslt::sys::is_culib_present()
                        && cudarc::cublas::sys::is_culib_present()
                        && cudarc::nvrtc::sys::is_culib_present()
                }
            {
                let version = match major {
                    11 => {
                        return Err("CUDA 11 libraries missing; supply --cuda-lib-dir or --cuda-lib-version".into());
                    }
                    12 => "12.8",
                    _ => "13.0",
                };
                provision.version = Some(version.into());
            }
            if let Some(version) = &provision.version {
                if !cfg!(target_arch = "x86_64") {
                    return Err(
                        "CUDA wheels require x86_64, use --cuda-lib-dir for this platform".into(),
                    );
                }
                if !version.contains('.')
                    || version
                        .split('.')
                        .any(|v| v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()))
                {
                    return Err("expected a numeric CUDA library version, e.g. 12.8".into());
                }
            }
        }
        let provisioned_dir = lib_provision::prepare(&provision).map_err(|e| e.to_string())?;
        #[cfg(target_os = "linux")]
        let _libs = provisioned_dir
            .as_deref()
            .map(|dir| preload(dir, major))
            .transpose()?;
        #[cfg(not(target_os = "linux"))]
        let _ = provisioned_dir;
        if !unsafe { cudarc::nvrtc::sys::is_culib_present() } {
            return Err("NVRTC unavailable, required for ride-on-load SDC verification".into());
        }
        let mut backend = CudaBackend::new_with_device(cfg.gpu_index).map_err(|e| e.to_string())?;
        if backend.verify_engine().is_none() {
            return Err(
                "ride-on-load SDC verification unavailable, check NVRTC and driver compatibility"
                    .into(),
            );
        }
        backend.configure_gemm_lt(16, None, false, None, false, false);
        let (major, minor) = device
            .compute_capability
            .ok_or("missing CUDA compute capability")?;
        let sm_per_tpc = sm_per_tpc(major, minor);
        let active_sm_count = probe_sms(&backend.stream_handle(), ptx_target(major, minor));
        let active_tpc_count = active_sm_count
            .zip(sm_per_tpc)
            .and_then(|(sms, per)| sms.is_multiple_of(per).then_some(sms / per));
        let pci_bdf = device.pci_bus.map(|p| {
            format!(
                "{:04x}:{:02x}:{:02x}.{}",
                p.domain, p.bus, p.device, p.function
            )
        });
        // CUDA and NVML can enumerate devices in different orders; leave telemetry
        // unset if neither BDF nor normalized UUID uniquely resolves the device.
        let nvml_index = nvml_wrapper::Nvml::init().ok().and_then(|nvml| {
            if let Some(bdf) = pci_bdf.as_deref()
                && let Ok(dev) = nvml.device_by_pci_bus_id(bdf)
            {
                return dev.index().ok();
            }
            let want_uuid: String = device.uuid.iter().map(|b| format!("{b:02x}")).collect();
            let count = nvml.device_count().ok()?;
            for idx in 0..count {
                let Ok(dev) = nvml.device_by_index(idx) else {
                    continue;
                };
                let Ok(uuid) = dev.uuid() else { continue };
                let normalized: String = uuid
                    .chars()
                    .filter(|c| c.is_ascii_hexdigit())
                    .map(|c| c.to_ascii_lowercase())
                    .collect();
                if normalized.ends_with(&want_uuid) {
                    return Some(idx);
                }
            }
            None
        });
        let nvml_target = nvml_index.map(|idx| (idx, device.uuid));
        let mut samples = Vec::<TelemetrySample>::new();
        let mut receipt = BenchReceipt {
            suite: GEMM4K_SUITE.to_owned(),
            matrix_n: N,
            iters: cfg.iters,
            sm_per_tpc,
            active_sm_count,
            active_tpc_count,
            pci_bdf,
            device_name: Some(device.device_name),
            ..BenchReceipt::default()
        };
        for spec in parse_precision_list("fp32,tf32,fp16,bf16")? {
            if backend.supports_precision(&spec).is_err()
                || (spec.kind == PrecisionKind::TF32 && major < 8)
            {
                continue;
            }
            let (slot, result) = match spec.kind {
                PrecisionKind::FP32 => (
                    &mut receipt.fp32_tflops,
                    measure(
                        &mut backend,
                        cfg,
                        &spec,
                        PrecisionPlan {
                            dtype: LtDtype::F32,
                            type_code: 0,
                            convert: std::convert::identity::<f32>,
                        },
                        nvml_target,
                        &mut samples,
                    ),
                ),
                PrecisionKind::TF32 => (
                    &mut receipt.tf32_tflops,
                    measure(
                        &mut backend,
                        cfg,
                        &spec,
                        PrecisionPlan {
                            dtype: LtDtype::Tf32,
                            type_code: 0,
                            convert: std::convert::identity::<f32>,
                        },
                        nvml_target,
                        &mut samples,
                    ),
                ),
                PrecisionKind::FP16 => (
                    &mut receipt.fp16_tflops,
                    measure(
                        &mut backend,
                        cfg,
                        &spec,
                        PrecisionPlan {
                            dtype: LtDtype::F16,
                            type_code: 2,
                            convert: f16::from_f32,
                        },
                        nvml_target,
                        &mut samples,
                    ),
                ),
                PrecisionKind::BF16 => (
                    &mut receipt.bf16_tflops,
                    measure(
                        &mut backend,
                        cfg,
                        &spec,
                        PrecisionPlan {
                            dtype: LtDtype::Bf16,
                            type_code: 3,
                            convert: bf16::from_f32,
                        },
                        nvml_target,
                        &mut samples,
                    ),
                ),
                _ => unreachable!(),
            };
            let (rate, err, faults) = match result {
                Err(BackendError::Unsupported(_)) if spec.kind != PrecisionKind::FP32 => continue,
                result => result.map_err(|e| format!("{}: {e}", spec.name))?,
            };
            *slot = rate;
            receipt.rel_err = receipt.rel_err.max(err);
            receipt.sdc_errors += faults;
            if faults != 0 {
                break;
            }
        }
        let mut clocks: Vec<_> = samples
            .iter()
            .filter_map(|s| s.graphics_clock_mhz.map(f64::from))
            .collect();
        let mut power: Vec<_> = samples
            .iter()
            .filter_map(|s| s.power_watts.map(f64::from))
            .collect();
        receipt.clock_med_mhz = median(&mut clocks).round() as u32;
        receipt.clock_max_mhz = clocks.iter().copied().fold(0.0_f64, f64::max) as u32;
        receipt.power_med_w = median(&mut power);
        receipt.power_max_w = power.iter().copied().fold(0.0_f64, f64::max);
        receipt.temp_max_c = samples
            .iter()
            .filter_map(|s| s.temp_gpu_c)
            .max()
            .unwrap_or_default();
        Ok(receipt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suite_defaults() {
        let cfg = BenchSuiteConfig::default();
        assert_eq!((cfg.gpu_index, cfg.warmup_iters, cfg.iters), (0, 3, 20));
        assert!(cfg.cuda_lib_version.is_none());
        assert!(cfg.cuda_lib_mirror.is_none());
        assert!(cfg.cuda_lib_dir.is_none());
        assert_eq!((GEMM4K_SUITE, GEMM4K_MATRIX_N), ("gemm4k_v1", 4096));
        #[cfg(not(feature = "cuda"))]
        assert_eq!(
            run_gemm4k_v1(&cfg).unwrap_err(),
            "nvbench was built without CUDA support"
        );
    }

    #[test]
    fn median_handles_missing_even_and_odd_samples() {
        assert_eq!(median(&mut []), 0.0);
        assert_eq!(median(&mut [3.0, 8.0, 1.0]), 3.0);
        assert_eq!(median(&mut [10.0, 1.0, 4.0, 5.0]), 4.5);
    }

    #[test]
    fn uses_fastest_runnable_kernel_even_if_others_fail() {
        let timings = [None, Some(2.0), Some(1.0), Some(3.0), None];
        let index = fastest(timings.len(), |i| {
            timings[i].ok_or(crate::BackendError::Disabled)
        });
        assert_eq!(index.unwrap(), 2);
        assert!(fastest(2, |_| Err(crate::BackendError::Disabled)).is_err());
    }

    #[test]
    fn architecture_specific_tpc_width() {
        assert_eq!(sm_per_tpc(5, 2), None);
        assert_eq!(sm_per_tpc(6, 0), Some(2));
        assert_eq!(sm_per_tpc(6, 1), Some(1));
        for (major, minor) in [(7, 5), (8, 6), (8, 9), (12, 0)] {
            assert_eq!(sm_per_tpc(major, minor), Some(2));
        }
    }

    #[test]
    fn ptx_64_target_caps_at_turing() {
        assert_eq!(ptx_target(6, 1), 61);
        assert_eq!(ptx_target(7, 5), 75);
        assert_eq!(ptx_target(8, 9), 75);
        assert_eq!(ptx_target(12, 0), 75);
    }
}
