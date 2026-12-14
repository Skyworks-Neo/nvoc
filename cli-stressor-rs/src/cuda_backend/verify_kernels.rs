//! Ride-on-load verification engine: NVRTC kernels that inspect the buffers
//! the stress paths themselves are hammering, plus the injection self-test
//! gate that proves the detection pipeline works before the run starts.
//!
//! Semantics verified one-hand against NVIDIA's bundled `gpu_stressor.exe`
//! (checker runs on the workload's own A/B/C, histogram reduced on the
//! workload stream, compact struct D2H) and HYDRA's `HydraGpuStress.exe`
//! (per-window pattern write + verify cycles, per-window error block,
//! injection gate at idx 0xADBA / bit 22 with every other window clean).

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use cudarc::driver::{
    CudaContext, CudaFunction, CudaModule, CudaSlice, CudaStream, CudaView, CudaViewMut, DevicePtr,
    DeviceRepr, LaunchConfig, PushKernelArg, ValidAsZeroBits,
};
use cudarc::nvrtc::{CompileOptions, compile_ptx_with_opts};

use cli_stressor_rs::{
    BackendError, DetectorStats, DeviceInfo, GemmStats, SampleStats, SelfTestCheck, SelfTestReport,
    VerifyReport,
};

use super::int_alu::nvrtc_arch_for;
use super::kernels::load_kernel;

/// Block cap for the grid-stride stats kernel.
const STATS_GRID_CAP: u32 = 4096;
/// Self-test scratch size in u32 words (4 MiB, far above the 0xADBA index).
const SAMPLE_SCRATCH_WORDS: usize = 1 << 20;
/// Resident pattern block: filled once, re-read per tick. Sized at build
/// time from the L2-derived working set ([`cli_stressor_rs::resident_words_for_l2`]);
/// historical default 64 MiB when the L2 size is unknown.
const DEFAULT_RESIDENT_WORDS: usize = 64 << 18; // 64 MiB / 4
/// Hard clamp for the L2-derived resident size (1 MiB .. 256 MiB in words).
const RESIDENT_MIN_WORDS: usize = 1 << 18; // 1 MiB / 4
const RESIDENT_MAX_WORDS: usize = 256 << 18; // 256 MiB / 4
const RESIDENT_SEED: u64 = 0x5EED_0001;
/// Address-walk slab minimum useful size (windows below this are pointless).
const SLAB_MIN_BYTES: usize = 64 << 20; // 64 MiB

const VERIFY_SRC: &str = r#"
// ---- report structs (host-mirrored in src/verify.rs; keep in sync) ----
struct VerifyReport {
    unsigned int magic;
    unsigned int total_errors;
    unsigned int idx_min;      // init 0xFFFFFFFF
    unsigned int idx_max;
    unsigned int first_exp;
    unsigned int first_act;
    unsigned int first_lock;   // init 0xFFFFFFFF
    unsigned int bit_hist[32];
    unsigned long long checked;
    unsigned int done;
};
struct GemmStats {
    unsigned int nonfinite;
    unsigned int zero;
    float abs_sum;
    unsigned int done;
};
struct SampleStats {
    unsigned int checked;
    unsigned int mismatch;
    unsigned int nonfinite;
    unsigned int max_abs_diff_bits;
    unsigned int first_bad;    // init 0xFFFFFFFF
    unsigned int done;
};

__device__ unsigned int vhash32(unsigned long long x) {
    x ^= x >> 30; x *= 0xBF58476D1CE4E5B9ULL;
    x ^= x >> 27; x *= 0x94D049BB133111EBULL;
    x ^= x >> 31;
    return (unsigned int)(x >> 32);
}
__device__ unsigned int vexpected(unsigned long long i, unsigned long long seed) {
    return vhash32(seed ^ (0x9E3779B97F4A7C15ULL * (i + 1)));
}

// Manual half->float (no fp16 headers under NVRTC defaults).
__device__ float v_h2f(unsigned short h) {
    unsigned int sign = (unsigned int)(h & 0x8000u) << 16;
    unsigned int exp = (h >> 10) & 0x1Fu;
    unsigned int man = h & 0x03FFu;
    unsigned int bits;
    if (exp == 0u) {
        if (man == 0u) {
            bits = sign;
        } else {
            int e = -1;
            unsigned int m = man;
            do { m <<= 1; e++; } while (!(m & 0x400u));
            m &= 0x3FFu;
            bits = sign | (((127u - 15u) - (unsigned int)e) << 23) | (m << 13);
        }
    } else if (exp == 31u) {
        bits = sign | 0x7F800000u | (man << 13);
    } else {
        bits = sign | ((exp - 15u + 127u) << 23) | (man << 13);
    }
    return __uint_as_float(bits);
}
// type_code: 0=f32, 1=f64, 2=f16, 3=bf16, 8=i32 (INT4/INT8-Lt GEMM outputs)
__device__ float v_load(const void* p, unsigned long long i, unsigned int tc) {
    if (tc == 1u) return (float)((const double*)p)[i];
    if (tc == 2u) return v_h2f(((const unsigned short*)p)[i]);
    if (tc == 3u) return __uint_as_float(((unsigned int)((const unsigned short*)p)[i]) << 16);
    if (tc == 8u) return (float)((const int*)p)[i];
    return ((const float*)p)[i];
}
__device__ int v_isfinite(float v) {
    // NaN fails v==v; Inf exceeds the max finite magnitude.
    return (v == v) && (v <= 3.4028234663852886e38f) && (v >= -3.4028234663852886e38f);
}

// ---- cublasLt operand decodes (host mirrors in src/lib.rs; keep in lockstep) ----
// E4M3FN (CUDA_R_8F_E4M3): bias 7, denorm man*2^-9, max ±448, NaN at 0x7F/0xFF.
__device__ float v_fp8e4m3(unsigned char b) {
    unsigned int sign = ((unsigned int)(b & 0x80u)) << 24;
    unsigned int exp = (unsigned int)(b >> 3) & 0xFu;
    unsigned int man = (unsigned int)b & 0x7u;
    if (exp == 0u) {
        if (man == 0u) return __uint_as_float(sign);
        // denormal: man * 2^-9 (2^-9 = 0.001953125)
        float v = (float)man * 0.001953125f;
        return (b & 0x80u) ? -v : v;
    }
    if (exp == 15u && man == 7u) return __uint_as_float(0x7FC00000u); // NaN
    // normal: (1 + man/8) * 2^(exp-7) -> mantissa man/8 = man*2^-3
    unsigned int fbits = sign | ((exp - 7u + 127u) << 23) | (man << 20);
    return __uint_as_float(fbits);
}
// E5M2 (CUDA_R_8F_E5M2): bias 15, denorm man*2^-16, max ±57344. Unlike E4M3,
// exp field 15 is an ordinary exponent — Inf/NaN live in field 31 (0x7C..).
__device__ float v_fp8e5m2(unsigned char b) {
    unsigned int sign = ((unsigned int)(b & 0x80u)) << 24;
    unsigned int exp = (unsigned int)(b >> 2) & 0x1Fu;
    unsigned int man = (unsigned int)b & 0x3u;
    if (exp == 0u) {
        if (man == 0u) return __uint_as_float(sign);
        float v = (float)man * 1.52587890625e-5f; // man * 2^-16
        return (b & 0x80u) ? -v : v;
    }
    if (exp == 31u) {
        if (man == 0u) return __uint_as_float(sign | 0x7F800000u); // Inf
        return __uint_as_float(0x7FC00000u); // NaN
    }
    // normal: (1 + man/4) * 2^(exp-15) -> mantissa man/4 = man*2^-2
    unsigned int fbits = sign | ((exp - 15u + 127u) << 23) | (man << 21);
    return __uint_as_float(fbits);
}
// E2M1 nibble (CUDA_R_4F_E2M1): ±{0, 0.5, 1, 1.5, 2, 3, 4, 6}.
__device__ float v_fp4e2m1(unsigned int nib) {
    float mags[8] = {0.0f, 0.5f, 1.0f, 1.5f, 2.0f, 3.0f, 4.0f, 6.0f};
    float v = mags[nib & 0x7u];
    return (nib & 0x8u) ? -v : v;
}
// A/B operand load for the cublasLt GEMM stress paths.
//   0..3 = legacy float types (f32/f64/f16/bf16), 8 = (unused here) i32
//   4    = FP8 E4M3FN byte
//   9    = FP8 E5M2 byte
//   5    = FP4 packed (low nibble first) + 16-element E4M3 block scales (NVFP4)
//   6    = FP4 packed + 32-element UE8M0 block scales (MXFP4)
//   7    = INT4 packed signed nibbles
// `lin` is the element's linear index in the uploaded row-major buffer (byte
// index = lin>>1 for packed types); `k`/`col` locate the block scale
// (scales[k / block][col], row-major [kblocks][cols] — the layout the
// quantizer in src/lib.rs writes; a mismatching layout fails the compare).
__device__ float v_ab_load(const void* p, unsigned long long lin, unsigned int k,
                           unsigned int col, unsigned int code,
                           const void* scale, unsigned int scale_cols) {
    if (code == 4u) return v_fp8e4m3(((const unsigned char*)p)[lin]);
    if (code == 9u) return v_fp8e5m2(((const unsigned char*)p)[lin]);
    if (code == 5u || code == 6u) {
        unsigned char byte = ((const unsigned char*)p)[lin >> 1];
        unsigned int nib = (lin & 1u) ? (byte >> 4u) : (byte & 0xFu);
        unsigned int block = (code == 5u) ? 16u : 32u;
        // Block-scale factors live in the tiled 128-row x 4-kblock layout
        // (CUDA docs 3.1.4.4.2): 512-byte tiles cover 128 rows x 4 k-blocks,
        // with a 32-row x 16B interleave inside the tile. scale_cols holds
        // the full K extent in elements.
        unsigned int kb = k / block;
        unsigned long long tiles_k =
            ((unsigned long long)scale_cols + 4u * block - 1u) / (4u * block);
        unsigned long long off = ((unsigned long long)(col / 128u) * tiles_k + (kb / 4u)) * 512u
            + (col % 32u) * 16u + ((col / 32u) % 4u) * 4u + (kb % 4u);
        unsigned char s = ((const unsigned char*)scale)[off];
        float sf = (code == 5u) ? v_fp8e4m3(s) : ldexpf(1.0f, (int)s - 127);
        return v_fp4e2m1(nib) * sf;
    }
    if (code == 7u) {
        unsigned char byte = ((const unsigned char*)p)[lin >> 1];
        int nib = (lin & 1u) ? (int)(byte >> 4) : (int)(byte & 0xFu);
        if (nib & 0x8) nib -= 16;
        return (float)nib;
    }
    return v_load(p, lin, code);
}

extern "C" __global__ void verify_pattern_fill(
    unsigned int* buf, unsigned long long n, unsigned long long seed,
    unsigned int mode)
{
    unsigned long long idx = (unsigned long long)blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= n) return;
    // TM5-style phase rotation: different patterns exercise different write-
    // disturb directions (all observed SDC so far are 1->0, so the all-ones
    // phase is the strongest single stimulus; zeros/cycle catch 0->1).
    unsigned int v;
    switch (mode) {
        case 1u: v = 0xFFFFFFFFu; break;
        case 2u: v = 0x00000000u; break;
        case 3u: v = (idx & 1u) ? 0xAAAAAAAAu : 0x55555555u; break;
        default: v = vexpected(idx, seed); break;
    }
    buf[idx] = v;
}

extern "C" __global__ void verify_compare(
    const unsigned int* buf, unsigned long long n, unsigned long long seed,
    unsigned int mode, VerifyReport* report)
{
    unsigned long long idx = (unsigned long long)blockIdx.x * blockDim.x + threadIdx.x;
    if (idx >= n) return;
    if (threadIdx.x == 0) atomicAdd(&report->done, 1u);
    unsigned int act = buf[idx];
    unsigned int exp;
    switch (mode) {
        case 1u: exp = 0xFFFFFFFFu; break;
        case 2u: exp = 0x00000000u; break;
        case 3u: exp = (idx & 1u) ? 0xAAAAAAAAu : 0x55555555u; break;
        default: exp = vexpected(idx, seed); break;
    }
    if (act != exp) {
        unsigned int x = act ^ exp;
        atomicAdd(&report->total_errors, 1u);
        atomicMin(&report->idx_min, (unsigned int)idx);
        atomicMax(&report->idx_max, (unsigned int)idx);
        unsigned int prev = atomicCAS(&report->first_lock, 0xFFFFFFFFu, 0u);
        if (prev == 0xFFFFFFFFu) {
            report->first_exp = exp;
            report->first_act = act;
        }
        unsigned int bit = __popc(x ^ (x - 1u)) - 1u;  // lowest set bit position
        atomicAdd(&report->bit_hist[bit], 1u);
    }
}

extern "C" __global__ void verify_inject_error(
    unsigned int* buf, unsigned int idx, unsigned int mask)
{
    buf[idx] ^= mask;
}

// Block-reduced scan of a GEMM output buffer: non-finite / exact-zero counts
// and an |C| sum, one atomic per block per counter.
extern "C" __global__ void gemm_stats_reduce(
    const void* c, unsigned long long n, unsigned int tc, GemmStats* out)
{
    __shared__ unsigned int s_nonfinite;
    __shared__ unsigned int s_zero;
    __shared__ float s_sum;
    if (threadIdx.x == 0) { s_nonfinite = 0u; s_zero = 0u; s_sum = 0.0f; }
    __syncthreads();
    unsigned long long stride = (unsigned long long)gridDim.x * blockDim.x;
    unsigned int nf = 0u, z = 0u;
    float s = 0.0f;
    for (unsigned long long idx = (unsigned long long)blockIdx.x * blockDim.x + threadIdx.x;
         idx < n; idx += stride) {
        float v = v_load(c, idx, tc);
        if (!v_isfinite(v)) {
            nf++;
        } else {
            if (v == 0.0f) z++;
            float a = v >= 0.0f ? v : -v;
            s += a;
        }
    }
    if (nf) atomicAdd(&s_nonfinite, nf);
    if (z) atomicAdd(&s_zero, z);
    atomicAdd(&s_sum, s);
    __syncthreads();
    if (threadIdx.x == 0) {
        if (s_nonfinite) atomicAdd(&out->nonfinite, s_nonfinite);
        if (s_zero) atomicAdd(&out->zero, s_zero);
        atomicAdd(&out->abs_sum, s_sum);
        atomicAdd(&out->done, 1u);
    }
}

// One thread per sampled output element: recompute the dot product from the
// same A/B the GEMM consumed (double accumulator) and compare against C.
//
// SEMANTICS: cudarc passes the cuBLAS column-major call through verbatim, so
// for row-major inputs the device C is (B*A) in row-major terms:
//   C[i][j] = sum_k op_ta(A)[k][j] * op_tb(B)[i][k]
// where op_ta(N)=identity / op(T)=transpose, etc. The naive loop below uses
// exactly that identity (A/B roles swapped relative to a textbook A*B).
extern "C" __global__ void gemm_sample_check(
    const void* a, const void* b, const void* c,
    unsigned int size, unsigned int ta, unsigned int tb, unsigned int tc,
    unsigned int a_code, unsigned int b_code, const void* scale_a, const void* scale_b,
    unsigned int scale_cols,
    const unsigned int* samples, unsigned int m,
    float atol, float rtol, SampleStats* out)
{
    unsigned int k = blockIdx.x * blockDim.x + threadIdx.x;
    unsigned int mm = 0u, nf = 0u, ck = 0u;
    if (k < m) {
        ck = 1u;
        unsigned int i = samples[2u * k];
        unsigned int j = samples[2u * k + 1u];
        // Accumulator precision must match the device math: for fp64 outputs
        // (tc==1) a float resum injects ~1e-4 absolute error (K-term rounding),
        // which exceeds the fp64 tolerance band, so we accumulate in double and
        // read the doubles verbatim. For fp32/fp16/bf16 float accumulation
        // keeps the checker cheap on consumer GPUs (fp64 runs at 1/32 rate)
        // while staying orders of magnitude below their tolerances.
        double dacc = 0.0;
        float facc = 0.0f;
        for (unsigned int kk = 0u; kk < size; ++kk) {
            unsigned int ai = ta ? (j * size + kk) : (kk * size + j);
            unsigned int bi = tb ? (kk * size + i) : (i * size + kk);
            if (tc == 1u) {
                dacc += ((const double*)a)[ai] * ((const double*)b)[bi];
            } else {
                // A's non-K coordinate is j, B's is i, in both transpose
                // orientations (see the index identity above). A and B carry
                // separate type codes: the mixed FP8 fallback stress layout
                // (E5M2 x E4M3) needs per-operand decoding.
                facc += v_ab_load(a, ai, kk, j, a_code, scale_a, scale_cols)
                      * v_ab_load(b, bi, kk, i, b_code, scale_b, scale_cols);
            }
        }
        float cv = v_load(c, (unsigned long long)i * size + j, tc);
        float refv = (tc == 1u) ? (float)dacc : facc;
        if (!v_isfinite(cv) || !v_isfinite(refv)) {
            nf = 1u;
        } else {
            float diff = refv - cv;
            if (diff < 0.0f) diff = -diff;
            float arefv = refv >= 0.0f ? refv : -refv;
            if (diff > atol + rtol * arefv) {
                mm = 1u;
                // Non-negative floats order like their int bit pattern.
                atomicMax((int*)&out->max_abs_diff_bits, __float_as_int(diff));
                atomicCAS(&out->first_bad, 0xFFFFFFFFu, k);
            }
        }
    }
    if (mm) atomicAdd(&out->mismatch, mm);
    if (nf) atomicAdd(&out->nonfinite, nf);
    if (ck) atomicAdd(&out->checked, ck);
    if (threadIdx.x == 0) atomicAdd(&out->done, 1u);
}

// Full-coverage recompute: one thread per output element (n^2 threads,
// K-loop each) using the same B*A index identity as gemm_sample_check.
// Costs roughly one extra GEMM at naive-kernel efficiency, so restrict to
// small (L2-resident) sizes where it closes the sampling blind spot.
extern "C" __global__ void gemm_full_check(
    const void* a, const void* b, const void* c,
    unsigned int size, unsigned int ta, unsigned int tb, unsigned int tc,
    unsigned int a_code, unsigned int b_code, const void* scale_a, const void* scale_b,
    unsigned int scale_cols,
    float atol, float rtol, SampleStats* out)
{
    unsigned long gid = (unsigned long)blockIdx.x * blockDim.x + threadIdx.x;
    unsigned long total = (unsigned long)size * size;
    if (gid >= total) return;
    if (threadIdx.x == 0) atomicAdd(&out->done, 1u);
    unsigned int i = (unsigned int)(gid / size);
    unsigned int j = (unsigned int)(gid % size);
    // Accumulator precision matches the device math (fp64 -> double), same
    // rationale as gemm_sample_check.
    double dacc = 0.0;
    float facc = 0.0f;
    for (unsigned int kk = 0u; kk < size; ++kk) {
        unsigned int ai = ta ? (j * size + kk) : (kk * size + j);
        unsigned int bi = tb ? (kk * size + i) : (i * size + kk);
        if (tc == 1u) {
            dacc += ((const double*)a)[ai] * ((const double*)b)[bi];
        } else {
            facc += v_ab_load(a, ai, kk, j, a_code, scale_a, scale_cols)
                  * v_ab_load(b, bi, kk, i, b_code, scale_b, scale_cols);
        }
    }
    float cv = v_load(c, gid, tc);
    float refv = (tc == 1u) ? (float)dacc : facc;
    if (!v_isfinite(cv) || !v_isfinite(refv)) {
        atomicAdd(&out->nonfinite, 1u);
        return;
    }
    float diff = refv - cv;
    if (diff < 0.0f) diff = -diff;
    float aref = refv >= 0.0f ? refv : -refv;
    if (diff > atol + rtol * aref) {
        atomicAdd(&out->mismatch, 1u);
        atomicMax((int*)&out->max_abs_diff_bits, __float_as_int(diff));
        atomicCAS(&out->first_bad, 0xFFFFFFFFu, (unsigned int)gid);
    }
}

// Gather sampled IntAlu ingredients + outputs so the host can recompute the
// chain reference without keeping a device copy of the input vector.
extern "C" __global__ void intalu_gather(
    const int* in, const int* out, unsigned int n,
    const unsigned int* samples, unsigned int m, unsigned int* gathered)
{
    unsigned int k = blockIdx.x * blockDim.x + threadIdx.x;
    if (k >= m) return;
    unsigned int idx = samples[k];
    unsigned int bidx = ((idx ^ 1u) < n) ? (idx ^ 1u) : 0u;
    gathered[3u * k] = (unsigned int)in[idx];
    gathered[3u * k + 1u] = (unsigned int)in[bidx];
    gathered[3u * k + 2u] = (unsigned int)out[idx];
}
"#;

/// Per-lane deterministic pattern seed (varies within one op across lanes).
pub(super) fn lane_seed(seed: u64, lane: usize) -> u64 {
    seed ^ (lane as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

// SAFETY: the device-copy marker impls for VerifyReport/GemmStats/SampleStats
// live in the defining module (`cli_stressor_rs::verify`) so they count
// as local under the crate's `extern crate self` alias.

/// Structured first-fault record from a resident-tick check (host-side only;
/// the kernel keeps writing the aggregate VerifyReport).
#[derive(Debug, Clone)]
pub(super) struct TickFault {
    pub total_errors: u64,
    pub idx_min: u64,
    pub idx_max: u64,
    pub first_expected: u32,
    pub first_actual: u32,
    pub unix_ms: u64,
}

pub struct VerifyEngine {
    _module: Arc<CudaModule>,
    fill_fn: CudaFunction,
    compare_fn: CudaFunction,
    inject_fn: CudaFunction,
    stats_fn: CudaFunction,
    sample_fn: CudaFunction,
    full_fn: CudaFunction,
    gather_fn: CudaFunction,
    /// Default stream, used by the self-test.
    stream: Arc<CudaStream>,
    /// One report slot per lane for the pattern-compare checks.
    reports: RefCell<Vec<CudaSlice<VerifyReport>>>,
    stats: RefCell<CudaSlice<GemmStats>>,
    sample_stats: RefCell<CudaSlice<SampleStats>>,
    /// Self-test scratch (2^20 words = 4 MiB, > the 0xADBA injection index).
    scratch: CudaSlice<u32>,
    /// Resident pattern block: filled once, re-read at each tick — faults it
    /// reports are retention/disturbance flips under the live workload.
    resident: CudaSlice<u32>,
    /// Word length of `resident` (runtime-sized from the L2 working set).
    resident_words: usize,
    last_tick: RefCell<Option<std::time::Instant>>,
    /// Resident-tick accounting (verdict / run summary).
    tick_count: Cell<u64>,
    tick_bytes: Cell<u64>,
    /// First fault observed by the resident tick, in structured form (the
    /// host drains it into an SdcEvent with telemetry attached).
    last_tick_fault: RefCell<Option<TickFault>>,
    /// Address-walk slab: one large allocation covering a configurable share
    /// of VRAM. Memset/memcpy windows slide across it so the pattern sweeps
    /// different physical pages every op (UE5 camera-turn stimulus).
    slab: RefCell<Option<CudaSlice<u32>>>,
    /// Slab walk state: word offset of the next window.
    slab_cursor: Cell<usize>,
    /// Actual slab size in bytes (0 = slab disabled).
    slab_bytes: Cell<usize>,
    /// Cumulative detector counters, drained by the dispatch loop.
    drained: RefCell<DetectorStats>,
    /// First hard failure observed by any detector (sticky until drained).
    failure: RefCell<Option<String>>,
    self_test: RefCell<Option<SelfTestReport>>,
}

impl VerifyEngine {
    pub fn build(
        ctx: &Arc<CudaContext>,
        info: &DeviceInfo,
        lane_count: usize,
        slab_pct: u32,
        resident_words: usize,
    ) -> Result<Self, BackendError> {
        let arch = nvrtc_arch_for(info);
        let arch_static: &'static str = Box::leak(arch.into_boxed_str());
        let opts = CompileOptions {
            arch: Some(arch_static),
            ..Default::default()
        };
        let ptx = compile_ptx_with_opts(VERIFY_SRC, opts)
            .map_err(|err| BackendError::Other(err.to_string()))?;
        let (module, fill_fn) = load_kernel(ctx, ptx, "verify_pattern_fill")?;
        let lookup = |name: &str| -> Result<CudaFunction, BackendError> {
            module
                .load_function(name)
                .map_err(|err| BackendError::Other(err.to_string()))
        };
        let compare_fn = lookup("verify_compare")?;
        let inject_fn = lookup("verify_inject_error")?;
        let stats_fn = lookup("gemm_stats_reduce")?;
        let sample_fn = lookup("gemm_sample_check")?;
        let full_fn = lookup("gemm_full_check")?;
        let gather_fn = lookup("intalu_gather")?;

        let stream = ctx.default_stream();
        let mut reports = Vec::with_capacity(lane_count);
        for _ in 0..lane_count {
            reports.push(
                stream
                    .alloc_zeros::<VerifyReport>(1)
                    .map_err(|err| BackendError::Other(err.to_string()))?,
            );
        }
        let stats = stream
            .alloc_zeros::<GemmStats>(1)
            .map_err(|err| BackendError::Other(err.to_string()))?;
        let sample_stats = stream
            .alloc_zeros::<SampleStats>(1)
            .map_err(|err| BackendError::Other(err.to_string()))?;
        let scratch = stream
            .alloc_zeros::<u32>(SAMPLE_SCRATCH_WORDS)
            .map_err(|err| BackendError::Other(err.to_string()))?;
        // 0 = caller has no L2 information either; fall back to the
        // historical 64 MiB block.
        let resident_words = if resident_words == 0 {
            DEFAULT_RESIDENT_WORDS
        } else {
            resident_words
        }
        .clamp(RESIDENT_MIN_WORDS, RESIDENT_MAX_WORDS)
        .max(1);
        let resident = stream
            .alloc_zeros::<u32>(resident_words)
            .map_err(|err| BackendError::Other(err.to_string()))?;
        // Fill once; ticks only re-read (retention/disturbance semantics).
        {
            let seed = RESIDENT_SEED;
            let mode = 0u32;
            let cfg = LaunchConfig::for_num_elems(resident_words as u32);
            unsafe {
                stream
                    .launch_builder(&fill_fn)
                    .arg(&resident)
                    .arg(&(resident_words as u64))
                    .arg(&seed)
                    .arg(&mode)
                    .launch(cfg)
                    .map_err(|err| BackendError::Other(err.to_string()))?;
            }
            stream
                .synchronize()
                .map_err(|err| BackendError::Other(err.to_string()))?;
        }

        // Address-walk slab: DISABLED at build; --verify-slab calls
        // enable_slab_walk() after backend construction (lazy allocation).
        let slab_bytes = if slab_pct > 0 {
            Self::compute_slab_bytes(ctx, slab_pct, resident_words)
        } else {
            0
        };
        let slab = if slab_bytes >= SLAB_MIN_BYTES {
            Self::alloc_slab(&stream, slab_bytes)
        } else {
            None
        };

        let slab_actual = slab.as_ref().map(|slab| slab.len() * 4).unwrap_or(0);
        Ok(Self {
            _module: module,
            fill_fn,
            compare_fn,
            inject_fn,
            stats_fn,
            sample_fn,
            full_fn,
            gather_fn,
            stream,
            reports: RefCell::new(reports),
            stats: RefCell::new(stats),
            sample_stats: RefCell::new(sample_stats),
            scratch,
            resident,
            resident_words,
            slab: RefCell::new(slab),
            slab_cursor: Cell::new(0),
            slab_bytes: Cell::new(slab_actual),
            last_tick: RefCell::new(None),
            tick_count: Cell::new(0),
            tick_bytes: Cell::new(0),
            last_tick_fault: RefCell::new(None),
            drained: RefCell::new(DetectorStats::default()),
            failure: RefCell::new(None),
            self_test: RefCell::new(None),
        })
    }

    // ---- pattern-compare primitives (all async launches; caller syncs) ----

    fn reset_report(&self, stream: &Arc<CudaStream>, lane: usize) -> Result<(), BackendError> {
        let mut reports = self.reports.borrow_mut();
        let report = &mut reports[lane];
        stream
            .memcpy_htod(&[VerifyReport::init()], report)
            .map_err(|err| BackendError::Other(err.to_string()))
    }

    fn launch_fill(
        &self,
        stream: &Arc<CudaStream>,
        buf: &CudaSlice<u32>,
        seed: u64,
    ) -> Result<u32, BackendError> {
        let n = buf.len() as u64;
        let cfg = LaunchConfig::for_num_elems(n as u32);
        let mode = 0u32;
        unsafe {
            stream
                .launch_builder(&self.fill_fn)
                .arg(buf)
                .arg(&n)
                .arg(&seed)
                .arg(&mode)
                .launch(cfg)
                .map_err(|err| BackendError::Other(err.to_string()))?;
        }
        Ok(cfg.grid_dim.0)
    }

    fn launch_compare(
        &self,
        stream: &Arc<CudaStream>,
        buf: &CudaSlice<u32>,
        seed: u64,
        lane: usize,
    ) -> Result<u32, BackendError> {
        let n = buf.len() as u64;
        let cfg = LaunchConfig::for_num_elems(n as u32);
        let mut reports = self.reports.borrow_mut();
        let report = &mut reports[lane];
        let mode = 0u32;
        unsafe {
            stream
                .launch_builder(&self.compare_fn)
                .arg(buf)
                .arg(&n)
                .arg(&seed)
                .arg(&mode)
                .arg(&mut *report)
                .launch(cfg)
                .map_err(|err| BackendError::Other(err.to_string()))?;
        }
        Ok(cfg.grid_dim.0)
    }

    fn read_report(
        &self,
        stream: &Arc<CudaStream>,
        lane: usize,
    ) -> Result<VerifyReport, BackendError> {
        let reports = self.reports.borrow();
        let host: Vec<VerifyReport> = stream
            .clone_dtoh(&reports[lane])
            .map_err(|err| BackendError::Other(err.to_string()))?;
        Ok(host[0])
    }

    fn absorb_pattern(&self, report: &VerifyReport, n_words: u64, expected_done: u32, label: &str) {
        {
            let mut drained = self.drained.borrow_mut();
            drained.ops_checked += 1;
            drained.elements_checked += n_words;
            for (dst, src) in drained.bit_hist.iter_mut().zip(report.bit_hist.iter()) {
                *dst = dst.wrapping_add(*src);
            }
            if report.total_errors > 0 {
                drained.fault_events += 1;
            }
        }
        let drained_borrow = self.drained.borrow();
        let done_mismatch = report.done != expected_done;
        drop(drained_borrow);
        if done_mismatch {
            self.set_failure(format!(
                "{label}: report completion counter mismatch (done={}, expected={})",
                report.done, expected_done
            ));
            return;
        }
        if report.total_errors > 0 {
            let bits: Vec<String> = report
                .bit_hist
                .iter()
                .enumerate()
                .filter(|&(_, count)| *count > 0)
                .map(|(bit, count)| format!("bit{bit}={count}"))
                .collect();
            self.set_failure(format!(
                "{label}: {} wrong words (idx {}..{}, exp=0x{:08X} act=0x{:08X}, bits: {})",
                report.total_errors,
                report.idx_min,
                report.idx_max,
                report.first_exp,
                report.first_act,
                if bits.is_empty() {
                    "none".into()
                } else {
                    bits.join(",")
                }
            ));
        }
    }

    fn set_failure(&self, msg: String) {
        // Deliberately does NOT touch `drained` here: callers (absorb_pattern)
        // may hold that RefCell borrowed. drain() merges failure into
        // first_error instead.
        let mut failure = self.failure.borrow_mut();
        if failure.is_none() {
            *failure = Some(msg);
        }
    }

    // ---- GEMM checks (stats scan + sampled dot-product cross-check) ----

    /// Raw device pointers for the optional FP4 block-scale buffers (null
    /// when unused), with the stream-ordering guards held for the call.
    fn scale_pointers(
        &self,
        stream: &Arc<CudaStream>,
        scale_a: Option<&CudaSlice<u8>>,
        scale_b: Option<&CudaSlice<u8>>,
    ) -> (u64, u64) {
        let guard_a = scale_a.map(|s| s.device_ptr(stream));
        let guard_b = scale_b.map(|s| s.device_ptr(stream));
        let ptr_a = guard_a.as_ref().map_or(0u64, |(p, _)| *p);
        let ptr_b = guard_b.as_ref().map_or(0u64, |(p, _)| *p);
        (ptr_a, ptr_b)
    }

    /// Run both GEMM checks on one lane's buffers. `tc` (C output type):
    /// 0=f32, 1=f64, 2=f16, 3=bf16, 8=i32. `a_code`/`b_code` (operand types):
    /// the same codes plus 4=fp8-e4m3, 5=fp4+VEC16_E4M3 scales (NVFP4),
    /// 6=fp4+VEC32_UE8M0 scales (MXFP4), 7=int4, 9=fp8-e5m2 — per operand,
    /// for the mixed FP8 layout (E5M2 x E4M3). `samples_host` holds 2·m
    /// little-endian (i, j) index pairs. Scale pointers are None for the
    /// non-block-scaled types.
    #[allow(clippy::too_many_arguments)]
    pub fn gemm_check<AB: DeviceRepr + ValidAsZeroBits, CT: DeviceRepr + ValidAsZeroBits>(
        &self,
        stream: &Arc<CudaStream>,
        a: &CudaSlice<AB>,
        b: &CudaSlice<AB>,
        c: &CudaSlice<CT>,
        size: usize,
        ta: bool,
        tb: bool,
        tc: u32,
        a_code: u32,
        b_code: u32,
        scale_a: Option<&CudaSlice<u8>>,
        scale_b: Option<&CudaSlice<u8>>,
        scale_cols: u32,
        samples_host: &[u32],
        atol: f32,
        rtol: f32,
    ) -> Result<(), BackendError> {
        let n = (size * size) as u64;
        let (scale_a_ptr, scale_b_ptr) = self.scale_pointers(stream, scale_a, scale_b);

        // Stats pass (grid-stride, block-reduced).
        {
            let mut stats = self.stats.borrow_mut();
            stream
                .memcpy_htod(&[GemmStats::init()], &mut *stats)
                .map_err(|err| BackendError::Other(err.to_string()))?;
        }
        let mut scfg = LaunchConfig::for_num_elems(n as u32);
        if scfg.grid_dim.0 > STATS_GRID_CAP {
            scfg.grid_dim.0 = STATS_GRID_CAP;
        }
        unsafe {
            let mut stats = self.stats.borrow_mut();
            stream
                .launch_builder(&self.stats_fn)
                .arg(c)
                .arg(&n)
                .arg(&tc)
                .arg(&mut *stats)
                .launch(scfg)
                .map_err(|err| BackendError::Other(err.to_string()))?;
        }
        stream
            .synchronize()
            .map_err(|err| BackendError::Other(err.to_string()))?;
        let stats = stream
            .clone_dtoh(&*self.stats.borrow())
            .map_err(|err| BackendError::Other(err.to_string()))?[0];

        {
            let mut drained = self.drained.borrow_mut();
            drained.ops_checked += 1;
            drained.elements_checked += n;
            drained.nonfinite += stats.nonfinite as u64;
        }
        if stats.done != scfg.grid_dim.0 {
            self.set_failure(format!(
                "gemm stats: completion counter mismatch (done={}, expected={})",
                stats.done, scfg.grid_dim.0
            ));
        }
        if stats.nonfinite > 0 {
            self.set_failure(format!(
                "gemm output scan: {}/{} non-finite values (abs_sum={:.4e}, zero={})",
                stats.nonfinite, n, stats.abs_sum, stats.zero
            ));
        }

        // Sampled cross-check pass.
        if samples_host.is_empty() {
            return Ok(());
        }
        let m = samples_host.len() / 2;
        let samples_dev = stream
            .clone_htod(samples_host)
            .map_err(|err| BackendError::Other(err.to_string()))?;
        {
            let mut sample_stats = self.sample_stats.borrow_mut();
            stream
                .memcpy_htod(&[SampleStats::init()], &mut *sample_stats)
                .map_err(|err| BackendError::Other(err.to_string()))?;
        }
        let scfg2 = LaunchConfig::for_num_elems(m as u32);
        let ta_u = ta as u32;
        let tb_u = tb as u32;
        let size_u = size as u32;
        let m_u = m as u32;
        unsafe {
            let mut sample_stats = self.sample_stats.borrow_mut();
            stream
                .launch_builder(&self.sample_fn)
                .arg(a)
                .arg(b)
                .arg(c)
                .arg(&size_u)
                .arg(&ta_u)
                .arg(&tb_u)
                .arg(&tc)
                .arg(&a_code)
                .arg(&b_code)
                .arg(&scale_a_ptr)
                .arg(&scale_b_ptr)
                .arg(&scale_cols)
                .arg(&samples_dev)
                .arg(&m_u)
                .arg(&atol)
                .arg(&rtol)
                .arg(&mut *sample_stats)
                .launch(scfg2)
                .map_err(|err| BackendError::Other(err.to_string()))?;
        }
        stream
            .synchronize()
            .map_err(|err| BackendError::Other(err.to_string()))?;
        let sample = stream
            .clone_dtoh(&*self.sample_stats.borrow())
            .map_err(|err| BackendError::Other(err.to_string()))?[0];

        {
            let mut drained = self.drained.borrow_mut();
            drained.elements_checked += sample.checked as u64;
            drained.mismatches += sample.mismatch as u64;
            drained.nonfinite += sample.nonfinite as u64;
        }
        if sample.done != scfg2.grid_dim.0 {
            self.set_failure(format!(
                "gemm sample check: completion counter mismatch (done={}, expected={})",
                sample.done, scfg2.grid_dim.0
            ));
        }
        if sample.nonfinite > 0 {
            self.set_failure(format!(
                "gemm sample check: {} sampled outputs non-finite",
                sample.nonfinite
            ));
        }
        if sample.mismatch > 0 {
            self.set_failure(format!(
                "gemm sample check: {}/{} sampled outputs exceed tolerance (first_bad={}, max_abs_diff={:.4e}, atol={:.2e}, rtol={:.2e})",
                sample.mismatch,
                sample.checked,
                if sample.first_bad == u32::MAX { 0 } else { sample.first_bad },
                sample.max_abs_diff(),
                atol,
                rtol
            ));
        }
        Ok(())
    }

    /// Full-coverage cross-check: recompute EVERY output element with a naive
    /// kernel (same index identity as the gemm) and compare. 100% coverage of
    /// the checked output; costs ~one extra GEMM at naive-kernel efficiency,
    /// so restrict to small (L2-resident) sizes. Includes the non-finite scan
    /// (the sampled path's stats pass is not needed here). Type codes as in
    /// [`Self::gemm_check`].
    #[allow(clippy::too_many_arguments)]
    pub fn gemm_full_check<AB: DeviceRepr + ValidAsZeroBits, CT: DeviceRepr + ValidAsZeroBits>(
        &self,
        stream: &Arc<CudaStream>,
        a: &CudaSlice<AB>,
        b: &CudaSlice<AB>,
        c: &CudaSlice<CT>,
        size: usize,
        ta: bool,
        tb: bool,
        tc: u32,
        a_code: u32,
        b_code: u32,
        scale_a: Option<&CudaSlice<u8>>,
        scale_b: Option<&CudaSlice<u8>>,
        scale_cols: u32,
        atol: f32,
        rtol: f32,
    ) -> Result<(), BackendError> {
        let n = (size * size) as u64;
        let (scale_a_ptr, scale_b_ptr) = self.scale_pointers(stream, scale_a, scale_b);
        {
            let mut sample_stats = self.sample_stats.borrow_mut();
            stream
                .memcpy_htod(&[SampleStats::init()], &mut *sample_stats)
                .map_err(|err| BackendError::Other(err.to_string()))?;
        }
        const FULL_LOCAL: u64 = 256;
        let blocks = n.div_ceil(FULL_LOCAL) as u32;
        let cfg = LaunchConfig {
            grid_dim: (blocks, 1, 1),
            block_dim: (FULL_LOCAL as u32, 1, 1),
            shared_mem_bytes: 0,
        };
        let ta_u = ta as u32;
        let tb_u = tb as u32;
        let size_u = size as u32;
        unsafe {
            let mut stats = self.sample_stats.borrow_mut();
            stream
                .launch_builder(&self.full_fn)
                .arg(a)
                .arg(b)
                .arg(c)
                .arg(&size_u)
                .arg(&ta_u)
                .arg(&tb_u)
                .arg(&tc)
                .arg(&a_code)
                .arg(&b_code)
                .arg(&scale_a_ptr)
                .arg(&scale_b_ptr)
                .arg(&scale_cols)
                .arg(&atol)
                .arg(&rtol)
                .arg(&mut *stats)
                .launch(cfg)
                .map_err(|err| BackendError::Other(err.to_string()))?;
        }
        stream
            .synchronize()
            .map_err(|err| BackendError::Other(err.to_string()))?;
        let sample = stream
            .clone_dtoh(&*self.sample_stats.borrow())
            .map_err(|err| BackendError::Other(err.to_string()))?[0];

        self.drained.borrow_mut().ops_checked += 1;
        self.drained.borrow_mut().elements_checked += n;
        self.drained.borrow_mut().nonfinite += sample.nonfinite as u64;
        if sample.done != blocks {
            self.set_failure(format!(
                "gemm full check: completion counter mismatch (done={}, expected={blocks})",
                sample.done
            ));
        }
        if sample.nonfinite > 0 {
            self.set_failure(format!(
                "gemm full check: {}/{} outputs non-finite",
                sample.nonfinite, n
            ));
        }
        if sample.mismatch > 0 {
            self.set_failure(format!(
                "gemm full check: {}/{} outputs exceed tolerance (first_bad={}, max_abs_diff={:.4e}, atol={:.2e}, rtol={:.2e})",
                sample.mismatch,
                n,
                if sample.first_bad == u32::MAX { 0 } else { sample.first_bad },
                sample.max_abs_diff(),
                atol,
                rtol
            ));
        }
        Ok(())
    }

    /// Gather sampled IntAlu (input_a, input_b, output) triples.
    pub(super) fn intalu_gather(
        &self,
        stream: &Arc<CudaStream>,
        input: &CudaSlice<i32>,
        output: &CudaSlice<i32>,
        samples_host: &[u32],
    ) -> Result<Vec<u32>, BackendError> {
        if samples_host.is_empty() {
            return Ok(Vec::new());
        }
        let m = samples_host.len() as u32;
        let samples_dev = stream
            .clone_htod(samples_host)
            .map_err(|err| BackendError::Other(err.to_string()))?;
        let mut gathered = stream
            .alloc_zeros::<u32>(3 * samples_host.len())
            .map_err(|err| BackendError::Other(err.to_string()))?;
        let cfg = LaunchConfig::for_num_elems(m);
        let n = input.len() as u32;
        unsafe {
            stream
                .launch_builder(&self.gather_fn)
                .arg(input)
                .arg(output)
                .arg(&n)
                .arg(&samples_dev)
                .arg(&m)
                .arg(&mut gathered)
                .launch(cfg)
                .map_err(|err| BackendError::Other(err.to_string()))?;
        }
        stream
            .synchronize()
            .map_err(|err| BackendError::Other(err.to_string()))?;
        let host: Vec<u32> = stream
            .clone_dtoh(&gathered)
            .map_err(|err| BackendError::Other(err.to_string()))?;
        Ok(host)
    }

    /// Record IntAlu sampled-compare outcomes (host-side reference compare).
    pub(super) fn absorb_intalu(&self, checked: u64, mismatches: u64, detail: Option<String>) {
        {
            let mut drained = self.drained.borrow_mut();
            drained.ops_checked += 1;
            drained.elements_checked += checked;
            drained.mismatches += mismatches;
        }
        if let Some(msg) = detail {
            self.set_failure(msg);
        }
    }

    /// Diagnostics-only: run just the sampled cross-check and return stats.
    /// Type codes as in [`Self::gemm_check`].
    #[allow(clippy::too_many_arguments)]
    pub fn debug_sample_check<
        AB: DeviceRepr + ValidAsZeroBits,
        CT: DeviceRepr + ValidAsZeroBits,
    >(
        &self,
        stream: &Arc<CudaStream>,
        a: &CudaSlice<AB>,
        b: &CudaSlice<AB>,
        c: &CudaSlice<CT>,
        size: usize,
        ta: bool,
        tb: bool,
        tc: u32,
        a_code: u32,
        b_code: u32,
        scale_a: Option<&CudaSlice<u8>>,
        scale_b: Option<&CudaSlice<u8>>,
        scale_cols: u32,
        samples_host: &[u32],
        atol: f32,
        rtol: f32,
    ) -> Result<SampleStats, BackendError> {
        let m = samples_host.len() / 2;
        let samples_dev = stream
            .clone_htod(samples_host)
            .map_err(|err| BackendError::Other(err.to_string()))?;
        let (scale_a_ptr, scale_b_ptr) = self.scale_pointers(stream, scale_a, scale_b);
        stream
            .memcpy_htod(&[SampleStats::init()], &mut *self.sample_stats.borrow_mut())
            .map_err(|err| BackendError::Other(err.to_string()))?;
        let scfg = LaunchConfig::for_num_elems(m as u32);
        let (ta_u, tb_u, size_u, m_u) = (ta as u32, tb as u32, size as u32, m as u32);
        unsafe {
            let mut sample_stats = self.sample_stats.borrow_mut();
            stream
                .launch_builder(&self.sample_fn)
                .arg(a)
                .arg(b)
                .arg(c)
                .arg(&size_u)
                .arg(&ta_u)
                .arg(&tb_u)
                .arg(&tc)
                .arg(&a_code)
                .arg(&b_code)
                .arg(&scale_a_ptr)
                .arg(&scale_b_ptr)
                .arg(&scale_cols)
                .arg(&samples_dev)
                .arg(&m_u)
                .arg(&atol)
                .arg(&rtol)
                .arg(&mut *sample_stats)
                .launch(scfg)
                .map_err(|err| BackendError::Other(err.to_string()))?;
        }
        stream
            .synchronize()
            .map_err(|err| BackendError::Other(err.to_string()))?;
        let sample = stream
            .clone_dtoh(&*self.sample_stats.borrow())
            .map_err(|err| BackendError::Other(err.to_string()))?[0];
        Ok(sample)
    }

    /// HYDRA-style injection self-test: prove the detection pipeline catches
    /// exactly one known injected error and nothing else.
    pub fn run_self_test(&self) {
        let stream = self.stream.clone();
        let mut checks = Vec::new();
        let seed: u64 = 0xADBA;

        // Gate 1: clean pattern reports zero errors.
        let clean = (|| -> Result<(VerifyReport, u32), BackendError> {
            self.reset_report(&stream, 0)?;
            self.launch_fill(&stream, &self.scratch, seed)?; // mode=0 hash
            let cmp_done = self.launch_compare(&stream, &self.scratch, seed, 0)?;
            stream
                .synchronize()
                .map_err(|err| BackendError::Other(err.to_string()))?;
            let report = self.read_report(&stream, 0)?;
            Ok((report, cmp_done))
        })();
        checks.push(match clean {
            Ok((report, cmp_done)) => {
                let passed = report.total_errors == 0 && report.done == cmp_done;
                SelfTestCheck {
                    name: "pattern_clean".into(),
                    passed,
                    detail: format!(
                        "total_errors={}, done={} (expected {cmp_done})",
                        report.total_errors, report.done
                    ),
                }
            }
            Err(err) => SelfTestCheck {
                name: "pattern_clean".into(),
                passed: false,
                detail: format!("kernel error: {err}"),
            },
        });

        // Gate 2: single injected error at 0xADBA / bit 22 is caught exactly.
        let injected = (|| -> Result<VerifyReport, BackendError> {
            self.reset_report(&stream, 0)?;
            // Re-fill so the gate does not depend on gate 1's outcome.
            self.launch_fill(&stream, &self.scratch, seed)?; // mode=0 hash
            stream
                .synchronize()
                .map_err(|err| BackendError::Other(err.to_string()))?;
            let idx = VerifyReport::SELF_TEST_IDX;
            let mask = 1u32 << VerifyReport::SELF_TEST_BIT;
            {
                let one = LaunchConfig {
                    grid_dim: (1, 1, 1),
                    block_dim: (1, 1, 1),
                    shared_mem_bytes: 0,
                };
                unsafe {
                    // Shared-ref arg push on our own scratch-write kernel: the
                    // driver only needs the device address.
                    stream
                        .launch_builder(&self.inject_fn)
                        .arg(&self.scratch)
                        .arg(&idx)
                        .arg(&mask)
                        .launch(one)
                        .map_err(|err| BackendError::Other(err.to_string()))?;
                }
            }
            let cmp_done = self.launch_compare(&stream, &self.scratch, seed, 0)?;
            stream
                .synchronize()
                .map_err(|err| BackendError::Other(err.to_string()))?;
            let report = self.read_report(&stream, 0)?;
            // Restore the scratch to the clean pattern for later reuse.
            self.launch_fill(&stream, &self.scratch, seed)?; // mode=0 hash
            stream
                .synchronize()
                .map_err(|err| BackendError::Other(err.to_string()))?;
            let _ = cmp_done;
            Ok(report)
        })();
        checks.push(match injected {
            Ok(report) => {
                let want_idx = VerifyReport::SELF_TEST_IDX;
                let want_bit = VerifyReport::SELF_TEST_BIT;
                let bit_hist_clean = report
                    .bit_hist
                    .iter()
                    .enumerate()
                    .all(|(bit, &count)| {
                        count == if bit as u32 == want_bit { 1 } else { 0 }
                    });
                let passed = report.total_errors == 1
                    && report.idx_min == want_idx
                    && report.idx_max == want_idx
                    && (report.first_exp ^ report.first_act) == (1u32 << want_bit)
                    && bit_hist_clean;
                SelfTestCheck {
                    name: "injection_capture".into(),
                    passed,
                    detail: format!(
                        "total_errors={}, idx={}..{} (want {}..{}), xor=0x{:08X} (want 0x{:08X}), bit_hist[{}]={}",
                        report.total_errors,
                        report.idx_min,
                        report.idx_max,
                        want_idx,
                        want_idx,
                        report.first_exp ^ report.first_act,
                        1u32 << want_bit,
                        want_bit,
                        report.bit_hist[want_bit as usize]
                    ),
                }
            }
            Err(err) => SelfTestCheck {
                name: "injection_capture".into(),
                passed: false,
                detail: format!("kernel error: {err}"),
            },
        });

        let report = SelfTestReport {
            passed: checks.iter().all(|check| check.passed),
            checks,
        };
        *self.self_test.borrow_mut() = Some(report);
    }

    pub(super) fn take_self_test(&self) -> Option<SelfTestReport> {
        self.self_test.borrow().clone()
    }

    // ---- public-in-crate accessors for the stress paths ----

    pub(super) fn failure(&self) -> Option<String> {
        self.failure.borrow().clone()
    }

    /// Resident-block tick: compare-only check at most once per interval.
    /// A fault refills the block so the next tick measures a fresh event.
    pub(super) fn tick(&self, stream: &Arc<CudaStream>, interval_s: f64) {
        if interval_s <= 0.0 {
            return;
        }
        let due = {
            let mut last = self.last_tick.borrow_mut();
            match *last {
                None => {
                    *last = Some(std::time::Instant::now());
                    false // first tick: baseline was just filled at build
                }
                Some(t) => t.elapsed().as_secs_f64() >= interval_s,
            }
        };
        if !due {
            return;
        }
        let result = self.run_resident_check(stream);
        if let Err(err) = result {
            self.set_failure(format!("resident verify: {err}"));
            return;
        }
        let report = result.expect("checked");
        let ticks = self.tick_count.get() + 1;
        self.tick_count.set(ticks);
        self.tick_bytes
            .set(self.tick_bytes.get() + self.resident_words as u64 * 4);
        if ticks == 1 {
            println!(
                "[VERIFY] resident check #1: {} MiB compared (L2-derived block)",
                self.resident_words * 4 / 1024 / 1024
            );
        }
        {
            let mut last = self.last_tick.borrow_mut();
            *last = Some(std::time::Instant::now());
        }
        if report.total_errors > 0 {
            // Structured fault record for the SDC event stream (drained by
            // the dispatch loop, enriched with telemetry host-side).
            *self.last_tick_fault.borrow_mut() = Some(TickFault {
                total_errors: report.total_errors as u64,
                idx_min: report.idx_min as u64,
                idx_max: report.idx_max as u64,
                first_expected: report.first_exp,
                first_actual: report.first_act,
                unix_ms: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0),
            });
            // Refill so the next tick counts only NEW flips.
            let mode = 0u32;
            let cfg = LaunchConfig::for_num_elems(self.resident_words as u32);
            unsafe {
                let _ = stream
                    .launch_builder(&self.fill_fn)
                    .arg(&self.resident)
                    .arg(&(self.resident_words as u64))
                    .arg(&RESIDENT_SEED)
                    .arg(&mode)
                    .launch(cfg);
            }
            let _ = stream.synchronize();
        }
    }

    fn run_resident_check(&self, stream: &Arc<CudaStream>) -> Result<VerifyReport, BackendError> {
        self.reset_report(stream, 0)?;
        let done = self.launch_compare(stream, &self.resident, RESIDENT_SEED, 0)?;
        stream
            .synchronize()
            .map_err(|err| BackendError::Other(err.to_string()))?;
        let report = self.read_report(stream, 0)?;
        self.absorb_pattern(&report, self.resident_words as u64, done, "resident verify");
        Ok(report)
    }

    /// Word length of the resident pattern block.
    pub(super) fn resident_words(&self) -> usize {
        self.resident_words
    }

    /// Drain the pending resident-tick fault record, if any.
    pub(super) fn take_tick_fault(&self) -> Option<TickFault> {
        self.last_tick_fault.borrow_mut().take()
    }

    /// (tick count, total bytes compared) across the run.
    pub(super) fn tick_stats(&self) -> (u64, u64) {
        (self.tick_count.get(), self.tick_bytes.get())
    }

    /// Slab budget: pct% of total VRAM (capped at 2 GiB) minus what the
    /// engine already holds. On 8 GB cards a 4 GB slab starves WDDM/driver
    /// reserves — the cap is mandatory.
    fn compute_slab_bytes(ctx: &Arc<CudaContext>, pct: u32, resident_words: usize) -> usize {
        const SLAB_MAX_BYTES: usize = 2 << 30;
        if pct == 0 {
            return 0;
        }
        let total = ctx.total_mem().unwrap_or(0);
        let held = (resident_words + SAMPLE_SCRATCH_WORDS) * 4;
        ((total / 100) * pct as usize)
            .saturating_sub(held)
            .min(total.saturating_sub(held))
            .min(SLAB_MAX_BYTES)
    }

    /// Allocate the walk slab. Left UNFILLED: memset/memcpy write it via
    /// their own fill/memset before every compare. Failure degrades to a
    /// warning: the walk is an amplifier, not a requirement.
    fn alloc_slab(stream: &Arc<CudaStream>, slab_bytes: usize) -> Option<CudaSlice<u32>> {
        match stream.alloc_zeros::<u32>(slab_bytes / 4) {
            Ok(slab) => Some(slab),
            Err(err) => {
                println!(
                    "Warning: address-walk slab allocation failed ({});                     pattern sweeps stay on dedicated buffers",
                    err
                );
                None
            }
        }
    }

    /// Enable the address-walk slab after construction (lazy allocation, so
    /// `--verify-slab` stays opt-in and default runs keep VRAM headroom).
    pub fn enable_slab_walk(&self, ctx: &Arc<CudaContext>, stream: &Arc<CudaStream>, pct: u32) {
        if self.slab_bytes.get() > 0 {
            return;
        }
        let slab_bytes = Self::compute_slab_bytes(ctx, pct, self.resident_words);
        if slab_bytes < SLAB_MIN_BYTES {
            return;
        }
        if let Some(slab) = Self::alloc_slab(stream, slab_bytes) {
            let actual = slab.len() * 4;
            *self.slab.borrow_mut() = Some(slab);
            self.slab_bytes.set(actual);
        }
    }

    /// Take the next window from the address-walk slab, advancing the
    /// cursor. Returns `None` when the slab is disabled/exhausted for this
    /// window size. Windows are 4 MiB-aligned so every walk lands on
    /// different DRAM row/bank neighborhoods.
    pub(super) fn take_slab_window(&self, words_needed: usize) -> Option<(usize, usize)> {
        let slab = self.slab.borrow();
        let slab = slab.as_ref()?;
        if self.slab_bytes.get() == 0 {
            return None;
        }
        let total_words = slab.len();
        if words_needed == 0 || words_needed > total_words {
            return None;
        }
        const ALIGN_WORDS: usize = 1 << 20; // 4 MiB / 4 word-grid
        let max_off = total_words - words_needed;
        let mut cursor = self.slab_cursor.get();
        if cursor > max_off {
            cursor = 0; // wrap
        }
        // Align down to the row-grid.
        let off = (cursor / ALIGN_WORDS) * ALIGN_WORDS;
        let clamped = off.min(max_off);
        // Advance past this window to the NEXT aligned slot: windows handed to
        // concurrent lanes must never overlap (two streams writing the same
        // pages race each other's compares).
        self.slab_cursor
            .set((clamped + words_needed).next_multiple_of(ALIGN_WORDS));
        Some((clamped, words_needed))
    }

    /// Run `f` with a view of the slab window (call right after
    /// take_slab_window). The RefCell guard lives for the closure.
    pub(super) fn with_slab_window<R>(
        &self,
        offset: usize,
        words: usize,
        f: impl FnOnce(CudaView<'_, u32>) -> R,
    ) -> R {
        let guard = self.slab.borrow();
        let slab = guard.as_ref().expect("slab active");
        f(slab.slice(offset..offset + words))
    }
    /// Mutable variant for write passes (memset_zeros / fill_mode).
    pub(super) fn with_slab_window_mut<R>(
        &self,
        offset: usize,
        words: usize,
        f: impl FnOnce(&mut CudaViewMut<'_, u32>) -> R,
    ) -> R {
        let mut guard = self.slab.borrow_mut();
        let slab = guard.as_mut().expect("slab active");
        f(&mut slab.slice_mut(offset..offset + words))
    }

    /// Whether the slab is active (for the dispatch-loop coverage report).
    pub(super) fn slab_active(&self) -> bool {
        self.slab_bytes.get() > 0 && self.slab.borrow().is_some()
    }

    pub(super) fn drain(&self) -> DetectorStats {
        let mut drained_old = self.drained.replace(DetectorStats::default());
        {
            let failure = self.failure.borrow();
            if drained_old.first_error.is_none() {
                drained_old.first_error = failure.clone();
            }
        }
        *self.failure.borrow_mut() = None;
        drained_old
    }

    /// Async pattern fill (no sync; caller orders and syncs).
    pub(super) fn fill(
        &self,
        stream: &Arc<CudaStream>,
        buf: &CudaSlice<u32>,
        seed: u64,
    ) -> Result<(), BackendError> {
        self.launch_fill(stream, buf, seed).map(|_| ())
    }

    /// Async compare into the lane report; returns the expected `done` delta.
    pub(super) fn compare(
        &self,
        stream: &Arc<CudaStream>,
        buf: &CudaSlice<u32>,
        seed: u64,
        lane: usize,
    ) -> Result<u32, BackendError> {
        self.launch_compare(stream, buf, seed, lane)
    }

    /// Pattern-rotating fill (TM5-style phases): 0=hash(seed), 1=all-ones,
    /// 2=zeros, 3=checkerboard. Works on slices and views alike.
    pub(super) fn fill_mode(
        &self,
        stream: &Arc<CudaStream>,
        dst: cudarc::driver::sys::CUdeviceptr,
        n_words: u64,
        seed: u64,
        mode: u32,
    ) -> Result<(), BackendError> {
        let cfg = LaunchConfig::for_num_elems(n_words as u32);
        let mode_v = mode;
        unsafe {
            stream
                .launch_builder(&self.fill_fn)
                .arg(&dst)
                .arg(&n_words)
                .arg(&seed)
                .arg(&mode_v)
                .launch(cfg)
                .map_err(|err| BackendError::Other(err.to_string()))?;
        }
        Ok(())
    }

    /// Pattern-rotating compare; returns the expected `done` delta.
    pub(super) fn compare_mode(
        &self,
        stream: &Arc<CudaStream>,
        src: cudarc::driver::sys::CUdeviceptr,
        n_words: u64,
        seed: u64,
        mode: u32,
        lane: usize,
    ) -> Result<u32, BackendError> {
        let cfg = LaunchConfig::for_num_elems(n_words as u32);
        let mode_v = mode;
        let mut reports = self.reports.borrow_mut();
        let report = &mut reports[lane];
        unsafe {
            stream
                .launch_builder(&self.compare_fn)
                .arg(&src)
                .arg(&n_words)
                .arg(&seed)
                .arg(&mode_v)
                .arg(&mut *report)
                .launch(cfg)
                .map_err(|err| BackendError::Other(err.to_string()))?;
        }
        Ok(cfg.grid_dim.0)
    }

    pub(super) fn reset_lane_report(
        &mut self,
        stream: &Arc<CudaStream>,
        lane: usize,
    ) -> Result<(), BackendError> {
        self.reset_report(stream, lane)
    }

    pub(super) fn lane_report(
        &self,
        stream: &Arc<CudaStream>,
        lane: usize,
    ) -> Result<VerifyReport, BackendError> {
        self.read_report(stream, lane)
    }

    pub(super) fn absorb(
        &self,
        report: &VerifyReport,
        n_words: u64,
        expected_done: u32,
        label: &str,
    ) {
        self.absorb_pattern(report, n_words, expected_done, label);
    }
}
