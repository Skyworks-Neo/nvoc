//! Integer ALU stress path — a custom NVRTC kernel that drives the integer
//! multiply-accumulate (and, on Pascal+, INT8 DP4A dot) units.
//!
//! Unlike the FP precisions, INT16/INT32 have no cuBLAS GEMM compute path, so
//! this kernel is the integer-stress mechanism for those widths. INT8 is also
//! usable here as a pure-ALU fallback (the faster INT8 path is the cuBLAS GEMM
//! in [`super::gemm`]).
//!
//! ## Generation compatibility
//! The kernel source is single, guarded by `__CUDA_ARCH__`: the DP4A
//! `__dp4a` intrinsic (INT8 4-way dot → INT32) is emitted only on SM ≥ 6.1
//! (Pascal GP100/GP10x); older/odd targets take the scalar int32 MAD path. The
//! PTX is compiled for a virtual `compute_<maj><min>` arch (capped at
//! `compute_90`) and the driver JIT-compiles it to the real GPU's SASS at module
//! load, so one build covers Pascal → Blackwell.

use std::sync::Arc;
use std::time::Instant;

use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

use cudarc::driver::{CudaContext, CudaFunction, CudaModule, LaunchConfig, PushKernelArg};
use cudarc::nvrtc::{CompileOptions, compile_ptx_with_opts};

use cli_stressor_rs::{
    BackendError, DeviceInfo, IntAluMode, KernelType, PrecisionKind, PrecisionSpec, StreamMode,
    VerifyConfig, estimate_kernel_work_flops, fill_random_i32, intalu_ref_element_terms,
};

use super::backend::CudaBackend;
use super::kernels::load_kernel;

const INTALU_SRC_TEMPLATE: &str = r#"
// Heavy, data-dependent integer MAD chain; DP4A_TERMS selects how many INT8
// dot terms are folded into the accumulator afterwards: 0 = pure MAD
// (`--intalu-mode mad`, identical on every generation), 1 = the classic
// `__dp4a(a, b, 0)` (default `both`), 4 = the operand-swap pattern
// (`--intalu-mode dp4a`, hammering the INT8 dot units on Pascal+; targets
// without the intrinsic auto-degrade to the MAD chain via the arch guard).
// `mode` selects the nominal operand width (8 / 16 / 32); the 8/16 modes add
// extra narrowing (sign-extend / xor) work to stress the smaller ALU paths.
extern "C" __global__ void int_alu_stress(
    const int* __restrict__ in, unsigned int n, unsigned int mode, int* __restrict__ out)
{
    unsigned int idx = blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= n) return;
    int a = in[idx];
    int b = in[(idx ^ 1u) < n ? (idx ^ 1u) : 0u];
    int acc = a;
    #pragma unroll 8
    for (int i = 0; i < 32; ++i) {
        acc = acc * b + a;                  // int32 multiply-accumulate
        b = b * 1664525 + 1013904223;       // LCG keeps the chain data-dependent
    }
#if __CUDA_ARCH__ >= 610
    acc ^= __dp4a(a, b, 0);
    acc ^= __dp4a(b, a, 0);
    acc ^= __dp4a(a, a, 0);
    acc ^= __dp4a(b, b, 0);
#endif
    if (mode == 16u) {
        acc = (int)(short)acc ^ (int)(short)(acc >> 16);
    } else if (mode == 8u) {
        acc = (int)(signed char)acc
            ^ (int)(signed char)(acc >> 8)
            ^ (int)(signed char)(acc >> 16)
            ^ (int)(signed char)(acc >> 24);
    }
    out[idx] = acc;
}
"#;

/// DP4A term counts the NVRTC variants compile in (mirrors
/// [`cli_stressor_rs::intalu_ref_element_terms`]).
pub(super) const INTALU_TERMS_BOTH: u32 = 1;
pub(super) const INTALU_TERMS_MAD: u32 = 0;
pub(super) const INTALU_TERMS_DP4A: u32 = 4;

fn intalu_src(terms: u32) -> String {
    INTALU_SRC_TEMPLATE.replace(
        "    acc ^= __dp4a(a, b, 0);
    acc ^= __dp4a(b, a, 0);
    acc ^= __dp4a(a, a, 0);
    acc ^= __dp4a(b, b, 0);",
        match terms {
            4 => {
                "    acc ^= __dp4a(a, b, 0);
    acc ^= __dp4a(b, a, 0);
    acc ^= __dp4a(a, a, 0);
    acc ^= __dp4a(b, b, 0);"
            }
            1 => "    acc ^= __dp4a(a, b, 0);",
            _ => "",
        },
    )
}

/// Pick the NVRTC virtual-arch target for the device's compute capability.
///
/// Capped at `compute_86` under the cuda11 feature: the CUDA 11.4 NVRTC
/// knows no newer arch (and 470-era drivers support no newer GPU). Capped at
/// `compute_90` otherwise: the CUDA 12.9 NVRTC bundled with cudarc's
/// `cuda-12090` feature may not yet recognize `compute_100` (Blackwell).
/// Targeting the cap still works on newer GPUs because the driver
/// JIT-compiles the PTX down to the real architecture, and the
/// `__CUDA_ARCH__ >= 610` guard in the kernel re-selects the DP4A path at JIT
/// time.
pub(super) fn nvrtc_arch_for(info: &DeviceInfo) -> String {
    let (maj, min) = info.compute_capability.unwrap_or((7, 5));
    #[cfg(feature = "cuda11")]
    let cap = (8, 6);
    #[cfg(not(feature = "cuda11"))]
    let cap = (9, 0);
    let (tmaj, tmin) = if (maj, min) > cap { cap } else { (maj, min) };
    format!("compute_{}{}", tmaj, tmin)
}

pub(super) fn build_intalu_kernel(
    ctx: &Arc<CudaContext>,
    info: &DeviceInfo,
    terms: u32,
) -> Result<(Arc<CudaModule>, CudaFunction), BackendError> {
    let arch = nvrtc_arch_for(info);
    // `CompileOptions::arch` requires a `&'static str`. The string lives for the
    // process lifetime; this builder runs once per backend, so leaking is fine.
    let arch_static: &'static str = Box::leak(arch.into_boxed_str());
    let opts = CompileOptions {
        arch: Some(arch_static),
        ..Default::default()
    };
    let ptx = compile_ptx_with_opts(intalu_src(terms), opts)
        .map_err(|err| BackendError::Other(err.to_string()))?;
    load_kernel(ctx, ptx, "int_alu_stress")
}

impl CudaBackend {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn run_intalu_path(
        &self,
        spec: &PrecisionSpec,
        size: usize,
        warmup_iters: u32,
        burst_iters: u32,
        seed: u64,
        stream_mode: StreamMode,
        verify: VerifyConfig,
    ) -> Result<f64, BackendError> {
        let func = self
            .intalu_fn
            .as_ref()
            .ok_or_else(|| BackendError::Other("INT ALU kernel unavailable".to_string()))?;
        let n = (size * size) as u32;
        let lane_count = Self::lane_count(stream_mode);
        let mode: u32 = match spec.kind {
            PrecisionKind::INT8 => 8,
            PrecisionKind::INT16 => 16,
            PrecisionKind::INT32 => 32,
            _ => {
                return Err(BackendError::Other(format!(
                    "INTALU supports only INT8/INT16/INT32, got {}",
                    spec.name
                )));
            }
        };

        let mut xs = Vec::with_capacity(lane_count);
        let mut outs = Vec::with_capacity(lane_count);
        if self.gpu_generate_enabled() {
            let kernels = self
                .gpu_fill
                .as_ref()
                .ok_or_else(|| BackendError::Other("gpu fill kernels unavailable".into()))?;
            let total = n as u64;
            for lane in 0..lane_count {
                let stream = self.stream_for_lane(lane);
                // i32 data regardless of mode; the kernel narrows internally
                // for the 8/16-bit stress variants.
                let x = stream
                    .alloc_zeros::<i32>(n as usize)
                    .map_err(|err| BackendError::Other(err.to_string()))?;
                unsafe {
                    stream
                        .launch_builder(&kernels.i32_fn)
                        .arg(&x)
                        .arg(&total)
                        .arg(&(seed.wrapping_add(lane as u64)))
                        .launch(LaunchConfig::for_num_elems(n.max(1)))
                        .map_err(|err| BackendError::Other(err.to_string()))?;
                }
                xs.push(x);
                outs.push(
                    stream
                        .alloc_zeros::<i32>(n as usize)
                        .map_err(|err| BackendError::Other(err.to_string()))?,
                );
            }
        } else {
            // Page-locked (write-combined) staging for full-bandwidth H2D;
            // write-only fill, so WC's slow reads never trigger. One fill
            // shared by all lanes.
            let mut pinned = unsafe { self._ctx.alloc_pinned::<i32>(n as usize) }
                .map_err(|err| BackendError::Other(err.to_string()))?;
            fill_random_i32(
                pinned
                    .as_mut_slice()
                    .map_err(|err| BackendError::Other(err.to_string()))?,
                seed,
            );
            for lane in 0..lane_count {
                let stream = self.stream_for_lane(lane);
                xs.push(
                    stream
                        .clone_htod(&pinned)
                        .map_err(|err| BackendError::Other(err.to_string()))?,
                );
                outs.push(
                    stream
                        .alloc_zeros::<i32>(n as usize)
                        .map_err(|err| BackendError::Other(err.to_string()))?,
                );
            }
        }
        let cfg = LaunchConfig::for_num_elems(n.max(1));
        let hw_dp4a = matches!(
            self.info.compute_capability,
            Some((major, minor)) if major > 6 || (major == 6 && minor >= 1)
        );

        // Mode -> (kernel, DP4A-term count for the reference) pairs. `mixed`
        // alternates the MAD-only and DP4A-heavy kernels per burst iteration
        // into separate output buffers, so every buffer stays reference-
        // checkable against its own variant.
        let mut variant_fns: Vec<&CudaFunction> = Vec::new();
        let mut variant_terms: Vec<u32> = Vec::new();
        match self.intalu_mode {
            IntAluMode::Both => variant_fns.push(func),
            IntAluMode::Mad => variant_fns.push(self.intalu_mad_fn.as_ref().unwrap_or(func)),
            IntAluMode::Dp4a => {
                variant_fns.push(self.intalu_dp4a_fn.as_ref().unwrap_or(func));
            }
            IntAluMode::Mixed => {
                variant_fns.push(self.intalu_mad_fn.as_ref().unwrap_or(func));
                variant_fns.push(self.intalu_dp4a_fn.as_ref().unwrap_or(func));
            }
        }
        match self.intalu_mode {
            IntAluMode::Both => variant_terms.push(INTALU_TERMS_BOTH),
            IntAluMode::Mad => variant_terms.push(INTALU_TERMS_MAD),
            IntAluMode::Dp4a => {
                variant_terms.push(if hw_dp4a {
                    INTALU_TERMS_DP4A
                } else {
                    INTALU_TERMS_MAD
                });
            }
            IntAluMode::Mixed => {
                variant_terms.push(INTALU_TERMS_MAD);
                variant_terms.push(if hw_dp4a {
                    INTALU_TERMS_DP4A
                } else {
                    INTALU_TERMS_MAD
                });
            }
        }
        // One output buffer set per variant (`variant_outs[0]` reuses `outs`).
        let mut variant_outs: Vec<Vec<cudarc::driver::CudaSlice<i32>>> = vec![outs];
        for _ in 1..variant_fns.len() {
            let mut extra = Vec::with_capacity(lane_count);
            for lane in 0..lane_count {
                extra.push(
                    self.stream_for_lane(lane)
                        .alloc_zeros::<i32>(n as usize)
                        .map_err(|err| BackendError::Other(err.to_string()))?,
                );
            }
            variant_outs.push(extra);
        }

        for _ in 0..warmup_iters {
            for (vi, vfn) in variant_fns.iter().enumerate() {
                for lane in 0..lane_count {
                    let stream = self.stream_for_lane(lane);
                    unsafe {
                        stream
                            .launch_builder(vfn)
                            .arg(&xs[lane])
                            .arg(&n)
                            .arg(&mode)
                            .arg(&mut variant_outs[vi][lane])
                            .launch(cfg)
                            .map_err(|err| BackendError::Other(err.to_string()))?;
                    }
                }
            }
        }
        for lane in 0..lane_count {
            self.stream_for_lane(lane)
                .synchronize()
                .map_err(|err| BackendError::Other(err.to_string()))?;
        }

        let mut lane_events = if lane_count > 1 {
            Some(self.lane_events_start(lane_count)?)
        } else {
            None
        };
        let op_start = Instant::now();
        for _ in 0..burst_iters {
            for (vi, vfn) in variant_fns.iter().enumerate() {
                for lane in 0..lane_count {
                    let stream = self.stream_for_lane(lane);
                    unsafe {
                        stream
                            .launch_builder(vfn)
                            .arg(&xs[lane])
                            .arg(&n)
                            .arg(&mode)
                            .arg(&mut variant_outs[vi][lane])
                            .launch(cfg)
                            .map_err(|err| BackendError::Other(err.to_string()))?;
                    }
                }
            }
        }
        for lane in 0..lane_count {
            self.stream_for_lane(lane)
                .synchronize()
                .map_err(|err| BackendError::Other(err.to_string()))?;
        }
        if let Some(pairs) = lane_events.as_mut()
            && let Some(report) = self.lane_events_finish(
                pairs,
                estimate_kernel_work_flops(KernelType::IntAlu, size, burst_iters) as f64,
                spec.name,
            )?
        {
            self.set_lane_report(report);
        }

        // Ride-on-load check: gather sampled (input_a, input_b, output)
        // triples per variant buffer and recompute against that variant's
        // reference — bit-exact oracle with no device golden copy.
        if let Some(engine) = &self.verify
            && verify.enabled
            && verify.intalu_samples > 0
        {
            let m = (verify.intalu_samples as usize).min(n as usize);
            let mut rng = StdRng::seed_from_u64(seed ^ 0xA11C_E5E5);
            let samples: Vec<u32> = (0..m).map(|_| rng.random::<u32>() % n).collect();
            let mut mismatches = 0u64;
            let mut checked = 0u64;
            let mut first_detail: Option<String> = None;
            for (vi, terms) in variant_terms.iter().enumerate() {
                for lane in 0..lane_count {
                    let gathered = engine.intalu_gather(
                        self.stream_for_lane(lane),
                        &xs[lane],
                        &variant_outs[vi][lane],
                        &samples,
                    )?;
                    for (k, triple) in gathered.as_chunks::<3>().0.iter().enumerate() {
                        let (a, b, out) = (triple[0] as i32, triple[1] as i32, triple[2] as i32);
                        let expected = intalu_ref_element_terms(a, b, mode, *terms);
                        checked += 1;
                        if out != expected {
                            mismatches += 1;
                            if first_detail.is_none() {
                                first_detail = Some(format!(
                                    "intalu reference: sampled output mismatch (variant {vi}, lane {}, sample {}, in_a=0x{:08X}, in_b=0x{:08X}): exp=0x{:08X} act=0x{:08X}, mode={mode}, dp4a_terms={terms}",
                                    lane, k, a, b, expected, out
                                ));
                            }
                        }
                    }
                }
            }
            engine.absorb_intalu(checked, mismatches, first_detail);
        }
        Ok(op_start.elapsed().as_secs_f64())
    }
}
