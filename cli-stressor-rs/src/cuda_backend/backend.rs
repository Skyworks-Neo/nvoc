//! [`CudaBackend`] definition, constructor, and the [`Backend`] trait impl that
//! dispatches to the per-workload submodules (`gemm`, `mem_ops`, `atomic`, …).

use std::collections::HashSet;
use std::sync::Arc;

use cudarc::cublas::{CudaBlas, Gemm, GemmConfig, sys as cublas_sys};
use cudarc::driver::sys as cuda_sys;
use cudarc::driver::{CudaContext, CudaFunction, CudaModule, CudaStream};
use half::{bf16, f16};

use cli_stressor_rs::{
    Backend, BackendError, DetectorStats, DeviceInfo, HostMatrix, IntAluMode, KernelPathRequest,
    KernelType, MemMode, PrecisionKind, PrecisionSpec, SdcTickEvent, resident_words_for_l2,
};

use super::atomic::build_atomic_kernel;
use super::device::{ensure_cuda_driver_available, query_device_info_for_index};
use super::gemm::GemmPathConfig;
use super::gemm_lt::{LtLane, LtOptions, LtShapeKey};
use super::verify_kernels::VerifyEngine;

#[cfg(feature = "vulkan")]
use cli_stressor_rs::PciBusAddress;

#[cfg(feature = "vulkan")]
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct CudaDeviceIdentity {
    pub uuid: [u8; 16],
    pub pci_bus: Option<PciBusAddress>,
}

pub struct CudaBackend {
    #[cfg_attr(not(feature = "vulkan"), allow(dead_code))]
    pub(super) device_index: u32,
    pub(super) _ctx: Arc<CudaContext>,
    pub(super) stream: Arc<CudaStream>,
    pub(super) aux_streams: Vec<Arc<CudaStream>>,
    pub(super) blas: CudaBlas,
    pub(super) aux_blas: Vec<CudaBlas>,
    /// cublasLt lanes (one per stream): descriptor cache + heuristic lists
    /// for the FP16/BF16/FP8/FP4/INT8/INT4 GEMM stress paths.
    pub(super) lt: LtLane,
    pub(super) aux_lt: Vec<LtLane>,
    /// Shapes already covered by a first-encounter `[GEMM-LT]` algo report.
    pub(super) lt_reported: HashSet<LtShapeKey>,
    /// First-encounter algo report lines (consumed by the verdict JSON).
    pub(super) gemm_algo_reports: Vec<String>,
    /// `--gemm-legacy-cublas`: route FP16/BF16/INT8 GEMM stress through the
    /// classic cublas path instead of cublasLt (A/B comparability).
    pub(super) gemm_legacy_cublas: bool,
    /// `--fp8-fast-accum`: FP8 GEMM uses CUBLASLT_MATMUL_DESC_FAST_ACCUM.
    pub(super) fp8_fast_accum: bool,
    /// `--gemm-classic-algo N`: pinned classic-cublasGemmEx algorithm index
    /// (parse-validated to 0..23 plain / 99 default-tensor / 100..115 tensor
    /// ops; docs claim sm_80+ ignores the index, but Blackwell accepts the
    /// full zoo with ~+-5% spread — DEFAULT lands in the best cluster).
    pub(super) classic_algo: Option<i32>,
    /// `--gemm-classic-algo-list`: time the classic algorithm zoo at the
    /// first encounter of each classic-path shape.
    pub(super) classic_algo_list: bool,
    /// (precision, size) shapes already covered by a classic-algo listing.
    pub(super) classic_reported: HashSet<(PrecisionKind, usize)>,
    /// `--memcpy-alignment-probe`: byte-offset sweep at the first encounter
    /// of each memcpy size (walks the driver's copy-kernel / CE-vs-SM
    /// dispatch variants).
    pub(super) memcpy_probe: bool,
    pub(super) memcpy_probe_reported: HashSet<usize>,
    /// Sizes whose FP4 scale-mode availability line was already printed.
    pub(super) fp4_probe_reported: HashSet<usize>,
    /// Wall time spent on first-encounter diagnostics (candidate listing /
    /// full kernel enumeration). The mixed stress loop drains this and
    /// excludes it from the duration budget — diagnostics must not consume
    /// the user-requested stressing time.
    diag_ns: std::cell::Cell<u64>,
    pub(super) _atomic_module: Option<Arc<CudaModule>>,
    pub(super) atomic_fn: Option<CudaFunction>,
    pub(super) _intalu_module: Option<Arc<CudaModule>>,
    pub(super) intalu_fn: Option<CudaFunction>,
    pub(super) _intalu_mad_module: Option<Arc<CudaModule>>,
    pub(super) intalu_mad_fn: Option<CudaFunction>,
    pub(super) _intalu_dp4a_module: Option<Arc<CudaModule>>,
    pub(super) intalu_dp4a_fn: Option<CudaFunction>,
    /// `--intalu-mode`: datapath selection for the intalu stress path.
    pub(super) intalu_mode: IntAluMode,
    /// Per-lane speed report from the last op (drained by the stress loop).
    pub(super) lane_report: std::cell::RefCell<Option<String>>,
    /// Ride-on-load verification engine (None when NVRTC build failed).
    pub(super) verify: Option<VerifyEngine>,
    /// Highest-priority stream the resident tick runs on (falls back to the
    /// default stream when the driver reports no priority range).
    pub(super) verify_stream: Arc<CudaStream>,
    /// Memory-pressure mode the resident block was sized for.
    pub(super) mem_mode: MemMode,
    /// Opt-in device-side stress-buffer generation (`--gpu-generate`).
    pub(super) gpu_generate: bool,
    pub(super) gpu_fill: Option<super::gpu_fill::GpuFillKernels>,
    pub(super) info: DeviceInfo,
}

pub enum CudaMatrix {
    BF16 {
        data: cudarc::driver::CudaSlice<bf16>,
        size: usize,
    },
    F16 {
        data: cudarc::driver::CudaSlice<f16>,
        size: usize,
    },
    F32 {
        data: cudarc::driver::CudaSlice<f32>,
        size: usize,
    },
    F64 {
        data: cudarc::driver::CudaSlice<f64>,
        size: usize,
    },
}

pub enum CudaOutput {
    BF16 {
        data: cudarc::driver::CudaSlice<bf16>,
    },
    F16 {
        data: cudarc::driver::CudaSlice<f16>,
    },
    F32 {
        data: cudarc::driver::CudaSlice<f32>,
    },
    F64 {
        data: cudarc::driver::CudaSlice<f64>,
    },
}

impl CudaBackend {
    #[allow(dead_code)]
    pub fn new() -> Result<Self, BackendError> {
        Self::new_with_device(0)
    }

    pub fn new_with_device(gpu_index: u32) -> Result<Self, BackendError> {
        Self::new_with_device_and_mem_mode(gpu_index, MemMode::default(), &Default::default(), 1)
    }

    /// Like [`Self::new_with_device`], but sizes the ride-on-load verify
    /// engine's resident pattern block from the requested memory-pressure
    /// mode (L2-derived working set for Auto/Resident, historical 64 MiB
    /// for Stream — the slab walk is the amplifier there).
    pub fn new_with_device_and_mem_mode(
        gpu_index: u32,
        mem_mode: MemMode,
        dll: &super::lib_provision::CudaLibProvision,
        stream_count: usize,
    ) -> Result<Self, BackendError> {
        // Provision + preload the requested CUDA libraries BEFORE any CUDA
        // API use: the versions/dlls lines below then report exactly the
        // preloaded files, and cudarc's name-based lookups hit them.
        if let Some(dir) = super::lib_provision::prepare(dll)? {
            // Windows: the DLLs were LoadLibrary'd by absolute path. Linux:
            // nothing is preloaded in-process (prepare printed the
            // LD_LIBRARY_PATH setup hints) — skip the misleading line.
            if cfg!(windows) {
                println!("[CUDA] lib provision: preloaded from {}", dir.display());
            }
        }
        ensure_cuda_driver_available()?;
        ensure_cuda_runtime_libraries_available()?;
        unsafe {
            let res = cuda_sys::cuInit(0);
            if res as u32 != 0 {
                return Err(BackendError::Other(format!(
                    "cuInit failed: error code {}",
                    res as u32
                )));
            }
        }
        // Record the loaded CUDA library versions up front: FP8/FP4 kernel
        // availability varies by cublasLt build (e.g. zero E5M2 candidates on
        // Ada in some builds), so the matrix-collection record needs the exact
        // driver/cublasLt/nvrtc versions alongside every reading. cublas and
        // cublasLt are required above; NVRTC is optional and guarded here so
        // its absence does not panic inside cudarc's dynamic loader either.
        let mut driver_api_ver: i32 = 0;
        let (lt_ver, cudart_ver) = unsafe {
            cuda_sys::cuDriverGetVersion(&mut driver_api_ver);
            (
                cudarc::cublaslt::sys::cublasLtGetVersion(),
                cudarc::cublas::sys::cublasGetCudartVersion(),
            )
        };
        let nvrtc_present = unsafe { cudarc::nvrtc::sys::is_culib_present() };
        let (nvrtc_major, nvrtc_minor) = if nvrtc_present {
            unsafe {
                let (mut mj, mut mn): (i32, i32) = (0, 0);
                cudarc::nvrtc::sys::nvrtcVersion(&mut mj, &mut mn);
                (mj, mn)
            }
        } else {
            (0, 0)
        };
        let nvrtc_version = if nvrtc_present {
            format!("{nvrtc_major}.{nvrtc_minor}")
        } else {
            "unavailable".to_string()
        };
        println!(
            "[CUDA] versions: driver-api={driver_api_ver} cublasLt={lt_ver} cublas-cudart={cudart_ver} nvrtc={nvrtc_version}"
        );
        let ctx = CudaContext::new(gpu_index as usize)
            .map_err(|err| BackendError::Other(err.to_string()))?;
        let stream = ctx.default_stream();
        // MODS-borrowed (vkstress.jse SCG priority split): the SDC check keeps
        // its rhythm while the burst lanes saturate the GPU — the resident
        // tick runs on a stream at the highest CUDA scheduling priority.
        // In-process only: cross-client RM priority has no public API on the
        // production driver (that needed MODS' registry keys via /dev/mods).
        let verify_stream = match cudarc::driver::result::stream::get_priority_range() {
            Ok((_least, greatest)) => match ctx.new_stream_with_priority(greatest) {
                Ok(high) => {
                    println!(
                        "[VERIFY] resident tick on high-priority CUDA stream (priority {greatest})"
                    );
                    high
                }
                Err(err) => {
                    println!(
                        "Warning: priority stream creation failed, resident tick shares the default stream: {err}"
                    );
                    stream.clone()
                }
            },
            Err(err) => {
                println!(
                    "Warning: stream priority range unavailable, resident tick shares the default stream: {err}"
                );
                stream.clone()
            }
        };
        let stream2 = stream
            .fork()
            .map_err(|err| BackendError::Other(err.to_string()))?;
        let stream3 = stream
            .fork()
            .map_err(|err| BackendError::Other(err.to_string()))?;
        let aux_streams = match stream_count {
            1 => Vec::new(),
            2 => vec![stream2],
            3 => vec![stream2, stream3],
            // Arbitrary lanes (`--stream-mode 4..8`): fork as many aux
            // streams as lanes. Each lane carries its own cuBLAS/Lt handle
            // and operand buffers, so VRAM scales linearly — the caller
            // warns about that.
            n => {
                let mut aux = vec![stream2, stream3];
                for _ in 3..n as u32 {
                    aux.push(
                        stream
                            .fork()
                            .map_err(|err| BackendError::Other(err.to_string()))?,
                    );
                }
                aux
            }
        };
        let blas =
            CudaBlas::new(stream.clone()).map_err(|err| BackendError::Other(err.to_string()))?;
        let mut aux_blas = Vec::with_capacity(aux_streams.len());
        for aux_stream in &aux_streams {
            aux_blas.push(
                CudaBlas::new(aux_stream.clone())
                    .map_err(|err| BackendError::Other(err.to_string()))?,
            );
        }
        // Which cublasLt64.dll (etc.) actually won the DLL search order is a
        // matrix-collection record: FP8/FP4 kernel availability is a property
        // of that file, not of the installed driver.
        let dll_paths = loaded_cuda_dll_paths();
        println!("[CUDA] dlls: {dll_paths}");
        // NVRTC drives every NVRTC-built kernel (atomic, intalu, gpu-fill)
        // AND the ride-on-load verification engine. Unlike nvcuda/libcuda it
        // is NOT shipped by the display driver on either OS (Windows installs
        // only nvcuda.dll/nvapi64.dll; Linux driver packages only libcuda.so.1)
        // — it comes from a CUDA toolkit, pip CUDA wheels, or app bundles. A
        // machine without one silently loses ALL SDC detection, so say so
        // loudly before any of the per-component warnings fire.
        if !nvrtc_present {
            println!(
                "Warning: NVRTC is not available on this machine — the ride-on-load verification engine, atomic, intalu, and --gpu-generate are DISABLED: the stress will run WITHOUT SDC detection."
            );
            println!(
                "Warning: remediation: install the CUDA toolkit, or provision one with --cuda-lib-version <ver> [--cuda-lib-mirror tuna] (a provisioned NVRTC must not be newer than your driver's JIT — see any UNSUPPORTED_PTX_VERSION warnings)"
            );
        }
        let (atomic_module, atomic_fn) = match build_atomic_kernel(&ctx) {
            Ok((module, func)) => (Some(module), Some(func)),
            Err(err) => {
                println!(
                    "Warning: Atomic kernel build failed (possibly CUDA vs GPU mismatch): {}",
                    err
                );
                (None, None)
            }
        };
        // INT ALU kernel is arch-targeted (needs DeviceInfo), so query SM first.
        let info = query_device_info_for_index(gpu_index)?;
        if stream_count > 3 {
            println!(
                "Warning: {} stream lanes each carry their own operand buffers (fp16 8192^2 ≈ 388 MiB/lane, fp32 ≈ 772 MiB/lane) — VRAM scales linearly. Large GEMMs already fill the SMs and gain nothing from extra lanes; small sizes and the bandwidth kernels do.",
                stream_count
            );
        }
        // cublasLt lanes (one per stream) for the FP16/BF16/FP8/FP4/INT8/INT4
        // GEMM stress paths; options arrive post-construction via
        // [`Self::configure_gemm_lt`].
        let lt_sm_major = info.compute_capability.map_or(0, |(major, _)| major);
        let lt = LtLane::new(&stream, lt_sm_major, LtOptions::default())?;
        let aux_lt = aux_streams
            .iter()
            .map(|aux_stream| LtLane::new(aux_stream, lt_sm_major, LtOptions::default()))
            .collect::<Result<Vec<_>, BackendError>>()?;
        // Three intalu variants (terms = DP4A folds after the MAD chain):
        // `both` is the historical default, `mad`/`dp4a` serve
        // `--intalu-mode` selection. Build failures disable the path quietly
        // per variant.
        let (intalu_module, intalu_fn) = match super::int_alu::build_intalu_kernel(
            &ctx,
            &info,
            super::int_alu::INTALU_TERMS_BOTH,
        ) {
            Ok((module, func)) => (Some(module), Some(func)),
            Err(err) => {
                println!(
                    "Warning: INT ALU kernel build failed (INT stress path disabled): {}",
                    err
                );
                (None, None)
            }
        };
        let (intalu_mad_module, intalu_mad_fn) = match super::int_alu::build_intalu_kernel(
            &ctx,
            &info,
            super::int_alu::INTALU_TERMS_MAD,
        ) {
            Ok((module, func)) => (Some(module), Some(func)),
            Err(_) => (None, None),
        };
        let (intalu_dp4a_module, intalu_dp4a_fn) = match super::int_alu::build_intalu_kernel(
            &ctx,
            &info,
            super::int_alu::INTALU_TERMS_DP4A,
        ) {
            Ok((module, func)) => (Some(module), Some(func)),
            Err(_) => (None, None),
        };
        // Ride-on-load verification engine (up to 3 lanes share the reports).
        // Address-walk slab is OPT-IN via --verify-slab (enable_verify_slab
        // below); the verify loop always runs pattern rotation + the
        // write-density cadence on dedicated buffers either way.
        // (Historical note: earlier "slab segfaults" on GP104 were actually
        // launch-site param-count mismatches against the pattern-rotation
        // kernels, not WDDM pressure — fixed, slab runs clean in the triple
        // mix.)
        let verify_slab_pct: u32 = 0;
        let resident_words = match mem_mode {
            MemMode::Auto | MemMode::Resident => resident_words_for_l2(info.l2_cache_bytes),
            MemMode::Stream => resident_words_for_l2(None),
        };
        if let Some(l2) = info.l2_cache_bytes {
            println!(
                "[VERIFY] mem-mode {:?}: L2 = {} MiB, resident block = {} KiB",
                mem_mode,
                l2 / 1024 / 1024,
                resident_words * 4 / 1024
            );
        } else {
            println!(
                "[VERIFY] mem-mode {:?}: L2 size unavailable, resident block = {} KiB (default)",
                mem_mode,
                resident_words * 4 / 1024
            );
        }
        let verify = match VerifyEngine::build(&ctx, &info, 3, verify_slab_pct, resident_words) {
            Ok(engine) => Some(engine),
            Err(err) => {
                println!(
                    "Warning: verify engine build failed (ride-on-load detectors disabled): {}",
                    err
                );
                None
            }
        };
        Ok(Self {
            device_index: gpu_index,
            _ctx: ctx,
            stream,
            aux_streams,
            blas,
            aux_blas,
            lt,
            aux_lt,
            lt_reported: HashSet::new(),
            gemm_algo_reports: Vec::new(),
            gemm_legacy_cublas: false,
            fp8_fast_accum: false,
            classic_algo: None,
            classic_algo_list: false,
            classic_reported: HashSet::new(),
            memcpy_probe: false,
            memcpy_probe_reported: HashSet::new(),
            fp4_probe_reported: HashSet::new(),
            diag_ns: std::cell::Cell::new(0),
            _atomic_module: atomic_module,
            atomic_fn,
            _intalu_module: intalu_module,
            intalu_fn,
            _intalu_mad_module: intalu_mad_module,
            intalu_mad_fn,
            _intalu_dp4a_module: intalu_dp4a_module,
            intalu_dp4a_fn,
            intalu_mode: IntAluMode::Both,
            lane_report: std::cell::RefCell::new(None),
            verify,
            verify_stream,
            mem_mode,
            gpu_generate: false,
            gpu_fill: None,
            info,
        })
    }

    /// Configure the cublasLt GEMM lane behavior (CLI wiring; defaults keep
    /// every path on the Lt lane with the library's top heuristic pick).
    pub fn configure_gemm_lt(
        &mut self,
        heuristic_count: usize,
        algo_index: Option<usize>,
        listing: bool,
        enumerate_cap: Option<usize>,
        legacy_cublas: bool,
        fp8_fast_accum: bool,
    ) {
        for lane in std::iter::once(&mut self.lt).chain(self.aux_lt.iter_mut()) {
            lane.set_options(LtOptions {
                heuristic_count,
                algo_index,
                listing,
                enumerate_cap,
            });
        }
        self.gemm_legacy_cublas = legacy_cublas;
        self.fp8_fast_accum = fp8_fast_accum;
    }

    /// Record diagnostic wall time (candidate listing / enumeration) so the
    /// stress loop can exclude it from the duration budget.
    pub(super) fn add_diagnostic(&self, d: std::time::Duration) {
        self.diag_ns.set(self.diag_ns.get() + d.as_nanos() as u64);
    }

    /// Classic-path GEMM algorithm pin/list wiring (`--gemm-classic-algo`,
    /// `--gemm-classic-algo-list`). The index is parse-validated upstream.
    pub fn configure_classic_gemm(&mut self, algo: Option<i32>, listing: bool) {
        if let Some(idx) = algo {
            println!(
                "[GEMM-CLASSIC] pinning classic algo #{idx} (docs claim sm_80+ ignores it; Blackwell empirically converges ~+-5%)"
            );
        }
        self.classic_algo = algo;
        self.classic_algo_list = listing;
    }

    /// `--memcpy-alignment-probe` wiring.
    pub fn configure_memcpy_probe(&mut self, enabled: bool) {
        self.memcpy_probe = enabled;
    }
    /// `--intalu-mode` wiring.
    pub fn configure_intalu_mode(&mut self, mode: IntAluMode) {
        self.intalu_mode = mode;
    }

    /// Store the per-lane speed report for the stress loop to print.
    pub(super) fn set_lane_report(&self, report: String) {
        *self.lane_report.borrow_mut() = Some(report);
    }

    /// Drain the per-lane speed report (resets to None).
    pub fn take_lane_report(&self) -> Option<String> {
        self.lane_report.borrow_mut().take()
    }

    /// Drain the accumulated diagnostic time (seconds; resets the counter).
    pub fn take_diagnostic_secs(&self) -> f64 {
        self.diag_ns.replace(0) as f64 / 1e9
    }

    /// Consume the accumulated `[GEMM-LT]` first-encounter algo report lines
    /// (verdict JSON side channel; also printed live as they happen).
    pub fn take_gemm_algo_reports(&mut self) -> Vec<String> {
        std::mem::take(&mut self.gemm_algo_reports)
    }

    /// Opt-in the address-walk slab (lazy allocation; --verify-slab). The
    /// env var NVOC_VERIFY_SLAB_PCT overrides the VRAM share (default 25%).
    pub fn enable_verify_slab(&self, default_pct: u32) {
        let pct = std::env::var("NVOC_VERIFY_SLAB_PCT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default_pct);
        if let Some(engine) = &self.verify {
            engine.enable_slab_walk(&self._ctx, &self.stream, pct);
        }
    }

    #[cfg(feature = "vulkan")]
    pub fn device_identity(&self) -> Result<CudaDeviceIdentity, BackendError> {
        let uuid = super::device::query_cuda_device_uuid(self.device_index)?;
        let pci_bus = super::device::query_cuda_device_pci_bus_address(self.device_index)?;
        Ok(CudaDeviceIdentity { uuid, pci_bus })
    }

    /// CUDA device UUID (for NVML device matching in the telemetry sampler).
    pub fn device_uuid(&self) -> Result<[u8; 16], BackendError> {
        super::device::query_cuda_device_uuid(self.device_index)
    }

    /// The ride-on-load verification engine, when built successfully.
    pub fn verify_engine(&self) -> Option<&VerifyEngine> {
        self.verify.as_ref()
    }

    /// Memory-pressure mode the resident block was sized for.
    pub fn mem_mode(&self) -> MemMode {
        self.mem_mode
    }

    /// Resident-block working set in u32 words (0 when verify is disabled).
    pub fn resident_words(&self) -> usize {
        self.verify
            .as_ref()
            .map(|engine| engine.resident_words())
            .unwrap_or(0)
    }

    /// The default stream (diagnostics).
    pub fn stream_handle(&self) -> std::sync::Arc<cudarc::driver::CudaStream> {
        std::sync::Arc::clone(&self.stream)
    }

    /// Run the detector injection self-test and return its report. None when
    /// the engine failed to build (detectors disabled).
    pub fn run_verify_self_test(&self) -> Option<cli_stressor_rs::SelfTestReport> {
        let engine = self.verify.as_ref()?;
        engine.run_self_test();
        engine.take_self_test()
    }
}

impl Backend for CudaBackend {
    type Matrix = CudaMatrix;
    type Output = CudaOutput;

    fn device_info(&self) -> DeviceInfo {
        self.info.clone()
    }

    fn take_diagnostic_secs(&self) -> f64 {
        CudaBackend::take_diagnostic_secs(self)
    }

    fn take_lane_report(&self) -> Option<String> {
        CudaBackend::take_lane_report(self)
    }

    fn intalu_mode_label(&self) -> &str {
        self.intalu_mode.as_str()
    }

    fn supports_precision(&self, spec: &PrecisionSpec) -> Result<(), String> {
        self.info.supports_precision(spec)
    }

    fn supports_kernel(&self, kind: KernelType) -> bool {
        match kind {
            KernelType::Atomic => self.atomic_fn.is_some(),
            KernelType::IntAlu => self.intalu_fn.is_some(),
            _ => true,
        }
    }

    fn set_tf32(&mut self, enabled: Option<bool>) -> Result<(), BackendError> {
        if enabled.is_none() {
            return Ok(());
        }
        let mode = if enabled == Some(true) {
            cublas_sys::cublasMath_t::CUBLAS_TF32_TENSOR_OP_MATH
        } else {
            cublas_sys::cublasMath_t::CUBLAS_DEFAULT_MATH
        };
        for blas in std::iter::once(&self.blas).chain(self.aux_blas.iter()) {
            let status = unsafe { cublas_sys::cublasSetMathMode(*blas.handle(), mode) };
            if status != cublas_sys::cublasStatus_t::CUBLAS_STATUS_SUCCESS {
                return Err(BackendError::Other(format!(
                    "cublasSetMathMode failed: {:?}",
                    status
                )));
            }
        }
        Ok(())
    }

    fn upload_matrix(
        &self,
        host: &HostMatrix,
        spec: &PrecisionSpec,
    ) -> Result<Self::Matrix, BackendError> {
        match spec.kind {
            PrecisionKind::BF16 => {
                let data: Vec<bf16> = host.data.iter().map(|v| bf16::from_f32(*v)).collect();
                let dev = self
                    .stream
                    .clone_htod(&data)
                    .map_err(|err| BackendError::Other(err.to_string()))?;
                Ok(CudaMatrix::BF16 {
                    data: dev,
                    size: host.size,
                })
            }
            PrecisionKind::FP16 => {
                let data: Vec<f16> = host.data.iter().map(|v| f16::from_f32(*v)).collect();
                let dev = self
                    .stream
                    .clone_htod(&data)
                    .map_err(|err| BackendError::Other(err.to_string()))?;
                Ok(CudaMatrix::F16 {
                    data: dev,
                    size: host.size,
                })
            }
            PrecisionKind::FP32 | PrecisionKind::TF32 => {
                let dev = self
                    .stream
                    .clone_htod(&host.data)
                    .map_err(|err| BackendError::Other(err.to_string()))?;
                Ok(CudaMatrix::F32 {
                    data: dev,
                    size: host.size,
                })
            }
            PrecisionKind::FP64 => {
                let data: Vec<f64> = host.data.iter().map(|v| *v as f64).collect();
                let dev = self
                    .stream
                    .clone_htod(&data)
                    .map_err(|err| BackendError::Other(err.to_string()))?;
                Ok(CudaMatrix::F64 {
                    data: dev,
                    size: host.size,
                })
            }
            PrecisionKind::FP8E4M3FN | PrecisionKind::FP8E5M2 => Err(BackendError::Other(
                "precision not supported in CUDA backend".to_string(),
            )),
            // FP4/INT4 are cublasLt GEMM-only modes with packed half-byte
            // operands — no FP upload path (has_fp_upload_path excludes them).
            PrecisionKind::FP4E2M1 | PrecisionKind::INT4 => Err(BackendError::Other(
                "precision not supported in CUDA backend".to_string(),
            )),
            // INT precisions are exercised through the dedicated `gemm` (INT8)
            // and `intalu` kernel paths, not the FP validation/upload pipeline.
            PrecisionKind::INT8 | PrecisionKind::INT16 | PrecisionKind::INT32 => Err(
                BackendError::Other("INT precision has no FP upload_matrix path".to_string()),
            ),
        }
    }

    fn gemm(
        &mut self,
        a: &Self::Matrix,
        b: &Self::Matrix,
        transpose_a: bool,
        transpose_b: bool,
    ) -> Result<Self::Output, BackendError> {
        let op_a = if transpose_a {
            cublas_sys::cublasOperation_t::CUBLAS_OP_T
        } else {
            cublas_sys::cublasOperation_t::CUBLAS_OP_N
        };
        let op_b = if transpose_b {
            cublas_sys::cublasOperation_t::CUBLAS_OP_T
        } else {
            cublas_sys::cublasOperation_t::CUBLAS_OP_N
        };

        match (a, b) {
            (CudaMatrix::BF16 { data: a, size }, CudaMatrix::BF16 { data: b, .. }) => {
                let mut c = self
                    .stream
                    .alloc_zeros::<bf16>(size * size)
                    .map_err(|err| BackendError::Other(err.to_string()))?;
                let cfg = GemmConfig {
                    transa: op_a,
                    transb: op_b,
                    m: *size as i32,
                    n: *size as i32,
                    k: *size as i32,
                    alpha: bf16::from_f32(1.0),
                    lda: *size as i32,
                    ldb: *size as i32,
                    beta: bf16::from_f32(0.0),
                    ldc: *size as i32,
                };
                unsafe {
                    self.blas
                        .gemm(cfg, a, b, &mut c)
                        .map_err(|err| BackendError::Other(err.to_string()))?;
                }
                Ok(CudaOutput::BF16 { data: c })
            }
            (CudaMatrix::F16 { data: a, size }, CudaMatrix::F16 { data: b, .. }) => {
                let mut c = self
                    .stream
                    .alloc_zeros::<f16>(size * size)
                    .map_err(|err| BackendError::Other(err.to_string()))?;
                let cfg = GemmConfig {
                    transa: op_a,
                    transb: op_b,
                    m: *size as i32,
                    n: *size as i32,
                    k: *size as i32,
                    alpha: f16::from_f32(1.0),
                    lda: *size as i32,
                    ldb: *size as i32,
                    beta: f16::from_f32(0.0),
                    ldc: *size as i32,
                };
                unsafe {
                    self.blas
                        .gemm(cfg, a, b, &mut c)
                        .map_err(|err| BackendError::Other(err.to_string()))?;
                }
                Ok(CudaOutput::F16 { data: c })
            }
            (CudaMatrix::F32 { data: a, size }, CudaMatrix::F32 { data: b, .. }) => {
                let mut c = self
                    .stream
                    .alloc_zeros::<f32>(size * size)
                    .map_err(|err| BackendError::Other(err.to_string()))?;
                let cfg = GemmConfig {
                    transa: op_a,
                    transb: op_b,
                    m: *size as i32,
                    n: *size as i32,
                    k: *size as i32,
                    alpha: 1.0f32,
                    lda: *size as i32,
                    ldb: *size as i32,
                    beta: 0.0f32,
                    ldc: *size as i32,
                };
                unsafe {
                    self.blas
                        .gemm(cfg, a, b, &mut c)
                        .map_err(|err| BackendError::Other(err.to_string()))?;
                }
                Ok(CudaOutput::F32 { data: c })
            }
            (CudaMatrix::F64 { data: a, size }, CudaMatrix::F64 { data: b, .. }) => {
                let mut c = self
                    .stream
                    .alloc_zeros::<f64>(size * size)
                    .map_err(|err| BackendError::Other(err.to_string()))?;
                let cfg = GemmConfig {
                    transa: op_a,
                    transb: op_b,
                    m: *size as i32,
                    n: *size as i32,
                    k: *size as i32,
                    alpha: 1.0f64,
                    lda: *size as i32,
                    ldb: *size as i32,
                    beta: 0.0f64,
                    ldc: *size as i32,
                };
                unsafe {
                    self.blas
                        .gemm(cfg, a, b, &mut c)
                        .map_err(|err| BackendError::Other(err.to_string()))?;
                }
                Ok(CudaOutput::F64 { data: c })
            }
            _ => Err(BackendError::Other(
                "mismatched matrix precision".to_string(),
            )),
        }
    }

    fn output_to_f32(&self, output: &Self::Output) -> Result<Vec<f32>, BackendError> {
        match output {
            CudaOutput::BF16 { data, .. } => {
                let host: Vec<bf16> = self
                    .stream
                    .clone_dtoh(data)
                    .map_err(|err| BackendError::Other(err.to_string()))?;
                self.stream
                    .synchronize()
                    .map_err(|err| BackendError::Other(err.to_string()))?;
                Ok(host.into_iter().map(|v| v.to_f32()).collect())
            }
            CudaOutput::F16 { data, .. } => {
                let host: Vec<f16> = self
                    .stream
                    .clone_dtoh(data)
                    .map_err(|err| BackendError::Other(err.to_string()))?;
                self.stream
                    .synchronize()
                    .map_err(|err| BackendError::Other(err.to_string()))?;
                Ok(host.into_iter().map(|v| v.to_f32()).collect())
            }
            CudaOutput::F32 { data, .. } => self
                .stream
                .clone_dtoh(data)
                .map_err(|err| BackendError::Other(err.to_string()))
                .and_then(|host| {
                    self.stream
                        .synchronize()
                        .map_err(|err| BackendError::Other(err.to_string()))?;
                    Ok(host)
                }),
            CudaOutput::F64 { data, .. } => {
                let host: Vec<f64> = self
                    .stream
                    .clone_dtoh(data)
                    .map_err(|err| BackendError::Other(err.to_string()))?;
                self.stream
                    .synchronize()
                    .map_err(|err| BackendError::Other(err.to_string()))?;
                Ok(host.into_iter().map(|v| v as f32).collect())
            }
        }
    }

    fn run_kernel_path(&mut self, request: KernelPathRequest<'_>) -> Result<f64, BackendError> {
        let KernelPathRequest {
            spec,
            kind,
            size,
            warmup_iters,
            burst_iters,
            transpose_prob,
            seed,
            stream_mode,
            verify,
        } = request;

        match kind {
            KernelType::Gemm => self.run_gemm_path(GemmPathConfig {
                spec,
                size,
                warmup_iters,
                burst_iters,
                transpose_prob,
                seed,
                stream_mode,
                verify,
            }),
            KernelType::Memcpy => self.run_memcpy_path(
                spec,
                size,
                warmup_iters,
                burst_iters,
                seed,
                stream_mode,
                verify,
            ),
            KernelType::Memset => self.run_memset_path(
                spec,
                size,
                warmup_iters,
                burst_iters,
                seed,
                stream_mode,
                verify,
            ),
            KernelType::Transpose => {
                self.run_sgeam_path(size, warmup_iters, burst_iters, true, seed, stream_mode)
            }
            KernelType::Elementwise => {
                self.run_sgeam_path(size, warmup_iters, burst_iters, false, seed, stream_mode)
            }
            KernelType::Reduction => {
                self.run_reduction_path(size, warmup_iters, burst_iters, seed, stream_mode)
            }
            KernelType::Atomic => {
                self.run_atomic_path(size, warmup_iters, burst_iters, seed, stream_mode)
            }
            KernelType::IntAlu => self.run_intalu_path(
                spec,
                size,
                warmup_iters,
                burst_iters,
                seed,
                stream_mode,
                verify,
            ),
        }
    }

    fn synchronize(&self) -> Result<(), BackendError> {
        self.stream
            .synchronize()
            .map_err(|err| BackendError::Other(err.to_string()))?;
        for stream in &self.aux_streams {
            stream
                .synchronize()
                .map_err(|err| BackendError::Other(err.to_string()))?;
        }
        Ok(())
    }

    fn empty_cache(&self) -> Result<(), BackendError> {
        Ok(())
    }

    fn verify_failure(&self) -> Option<String> {
        self.verify.as_ref().and_then(|engine| engine.failure())
    }

    fn verify_drain(&mut self) -> DetectorStats {
        match &self.verify {
            Some(engine) => engine.drain(),
            None => DetectorStats::default(),
        }
    }

    fn verify_tick(&self, interval_s: f64) {
        if let Some(engine) = &self.verify {
            // Resident tick only touches its own block (filled + synced at
            // build), so the high-priority stream is race-free here.
            engine.tick(&self.verify_stream, interval_s);
        }
    }

    fn sdc_tick_fault(&self) -> Option<SdcTickEvent> {
        let fault = self.verify.as_ref()?.take_tick_fault()?;
        Some(SdcTickEvent {
            total_errors: fault.total_errors,
            idx_min: fault.idx_min,
            idx_max: fault.idx_max,
            first_expected: fault.first_expected,
            first_actual: fault.first_actual,
            unix_ms: fault.unix_ms,
        })
    }

    fn verify_tick_stats(&self) -> (u64, u64) {
        self.verify
            .as_ref()
            .map(|engine| engine.tick_stats())
            .unwrap_or((0, 0))
    }

    fn validate_int_exact(
        &mut self,
        kind: PrecisionKind,
        size: usize,
        seed: u64,
    ) -> Result<(bool, Option<String>), BackendError> {
        self.validate_int_exact_impl(kind, size, seed)
    }
}

// The per-workload `run_*_path` / `stream_for_lane` / `blas_for_lane` /
// `lane_count` methods are defined in the sibling submodules (`gemm`,
// `mem_ops`, `atomic`, `lanes`) as additional `impl CudaBackend` blocks. They
// share the struct via the `pub(super)` fields/helpers above.

fn missing_cuda_runtime_libraries(
    cublas_present: bool,
    cublaslt_present: bool,
) -> Vec<&'static str> {
    let mut missing = Vec::new();
    if !cublas_present {
        missing.push("cublas");
    }
    if !cublaslt_present {
        missing.push("cublasLt");
    }
    missing
}

/// Check the runtime libraries the backend always handles before any version
/// query or handle creation. cudarc's dynamic loader panics on a missing
/// library; surface an actionable error instead so the CLI exits cleanly.
fn ensure_cuda_runtime_libraries_available() -> Result<(), BackendError> {
    let cublas_present = unsafe { cudarc::cublas::sys::is_culib_present() };
    let cublaslt_present = unsafe { cudarc::cublaslt::sys::is_culib_present() };
    let missing = missing_cuda_runtime_libraries(cublas_present, cublaslt_present);
    if missing.is_empty() {
        return Ok(());
    }
    Err(BackendError::Other(format!(
        "required CUDA runtime libraries not found: {}. The display driver alone ships nvcuda but not cublas/cublasLt; install the CUDA toolkit/runtime and add its bin directory to PATH, or preload the libraries with --cuda-lib-version <VER> / --cuda-lib-dir <DIR>",
        missing.join(", ")
    )))
}

#[cfg(test)]
mod tests {
    use super::missing_cuda_runtime_libraries;

    #[test]
    fn reports_missing_cuda_runtime_libraries() {
        assert!(missing_cuda_runtime_libraries(true, true).is_empty());
        assert_eq!(missing_cuda_runtime_libraries(false, true), vec!["cublas"]);
        assert_eq!(
            missing_cuda_runtime_libraries(true, false),
            vec!["cublasLt"]
        );
        assert_eq!(
            missing_cuda_runtime_libraries(false, false),
            vec!["cublas", "cublasLt"]
        );
    }
}

/// Paths of the loaded CUDA stack DLLs (driver / cublasLt / cublas / nvrtc —
/// any version suffix cudarc's candidate list happened to match). The DLL
/// search order decides which toolkit's files win over the driver-shipped
/// ones, and FP8/FP4 kernel availability is a property of those files.
#[cfg(windows)]
fn loaded_cuda_dll_paths() -> String {
    use std::collections::BTreeMap;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, Module32NextW, TH32CS_SNAPMODULE,
    };

    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, 0);
        if snapshot.is_null() || snapshot == usize::MAX as *mut core::ffi::c_void {
            return "(module snapshot failed)".to_string();
        }
        let mut entry: MODULEENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<MODULEENTRY32W>() as u32;
        if Module32FirstW(snapshot, &mut entry) == 0 {
            CloseHandle(snapshot);
            return "(module walk failed)".to_string();
        }
        let mut found: BTreeMap<&str, String> = BTreeMap::new();
        loop {
            let module = String::from_utf16_lossy(
                &entry.szModule[0..entry.szModule.iter().position(|c| *c == 0).unwrap_or(256)],
            )
            .to_ascii_lowercase();
            let key = if module.starts_with("nvcuda") {
                Some("driver")
            } else if module.starts_with("cublaslt") {
                Some("cublasLt")
            } else if module.starts_with("cublas") {
                Some("cublas")
            } else if module.starts_with("nvrtc") {
                Some("nvrtc")
            } else {
                None
            };
            if let Some(key) = key {
                let path = String::from_utf16_lossy(
                    &entry.szExePath
                        [0..entry.szExePath.iter().position(|c| *c == 0).unwrap_or(256)],
                );
                found.entry(key).or_insert(path);
            }
            if Module32NextW(snapshot, &mut entry) == 0 {
                break;
            }
        }
        CloseHandle(snapshot);
        ["driver", "cublasLt", "cublas", "nvrtc"]
            .iter()
            .filter_map(|k| found.get(*k).map(|p| format!("{k}={p}")))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

#[cfg(not(windows))]
fn loaded_cuda_dll_paths() -> String {
    "(module path enumeration is windows-only)".to_string()
}
