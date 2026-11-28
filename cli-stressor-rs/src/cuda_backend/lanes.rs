//! Stream / cuBLAS-handle lane selection for the multi-stream stress paths.

use std::sync::Arc;

use cudarc::cublas::CudaBlas;
use cudarc::driver::CudaStream;

use cli_stressor_rs::StreamMode;

use super::backend::CudaBackend;

impl CudaBackend {
    /// Number of concurrent lanes for the given stream mode (the parser
    /// already clamps to 1..=8; the backend allocates one stream/handle/
    /// buffer set per lane up-front).
    pub(super) fn lane_count(stream_mode: StreamMode) -> usize {
        stream_mode.stream_count()
    }

    pub(super) fn stream_for_lane(&self, lane: usize) -> &Arc<CudaStream> {
        if lane == 0 {
            &self.stream
        } else {
            &self.aux_streams[lane - 1]
        }
    }

    pub(super) fn blas_for_lane(&self, lane: usize) -> &CudaBlas {
        if lane == 0 {
            &self.blas
        } else {
            &self.aux_blas[lane - 1]
        }
    }
}
