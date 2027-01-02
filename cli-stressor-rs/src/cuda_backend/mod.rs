//! CUDA backend for the stress tester.
//!
//! This module root only re-exports the public API; the implementation is split
//! by workload across the `cuda_backend/` folder:
//!
//! - [`backend`]: `CudaBackend` struct, constructor, and the `Backend` trait
//!   impl (the dispatcher that fans out to the workload modules).
//! - [`lanes`]: multi-stream lane selection (`stream_for_lane` / `blas_for_lane`).
//! - [`gemm`]: cuBLAS GEMM stress path (FP precisions).
//! - [`gemm_lt`]: cublasLt GEMM lane (heuristic enumeration + algo
//!   reporting/pinning) for FP16/BF16/FP8/FP4/INT8/INT4.
//! - [`mem_ops`]: memcpy / memset / sgeam (transpose & elementwise) / reduction.
//! - [`atomic`]: atomic-operation stress kernel (custom NVRTC).
//! - [`gpu_fill`]: opt-in device-side stress-buffer generation (NVRTC).
//! - [`kernels`]: shared NVRTC module-loading helpers.
//! - [`device`]: device enumeration and selection (UUID / PCI / sorted index).

mod atomic;
mod backend;
mod device;
mod gemm;
pub(crate) mod gemm_lt;
mod gpu_fill;
mod int_alu;
mod kernels;
mod lanes;
pub mod lib_provision;
mod mem_ops;
mod verify_kernels;

// `CudaMatrix` / `CudaOutput` are the `Backend::Matrix` / `Backend::Output`
// associated types; re-exported as part of the backend's public surface even
// though nothing in this crate names them directly.
#[cfg(feature = "vulkan")]
#[allow(unused_imports)]
pub use backend::CudaDeviceIdentity;
#[allow(unused_imports)]
pub use backend::{CudaBackend, CudaMatrix, CudaOutput};

pub use device::{
    enumerate_cuda_devices, resolve_device_index_by_pci_bus, resolve_device_index_by_sorted_index,
    resolve_device_index_by_uuid,
};
