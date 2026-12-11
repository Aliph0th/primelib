//! Stub of the GPU engine (feature `gpu`, off by default).
//!
//! # What belongs here
//!
//! A GPU can multiply many numbers through integer or floating-point NTT/FFT.
//! That fits Lucas-Lehmer, Proth and LLR perfectly: they are long sequences
//! of identical steps "square, subtract a constant, reduce", and the cost per
//! step is dominated by host/device traffic rather than by the arithmetic.
//!
//! The key requirement: **the state stays on the device for the whole
//! batch**. Host/device transfer is the main bottleneck, so `square_sub_many`
//! must run the whole batch in a device kernel and return without extracting
//! the state.
//!
//! How to wire it up:
//!
//! 1. **Pick an API.** WGSL compute shaders (WebGPU), CUDA (FFI to `cudart`),
//!    OpenCL or Vulkan compute. The project has no dependency on any of them,
//!    so the `gpu` feature must pull the crate itself (an optional dependency),
//!    keeping the required build unchanged.
//! 2. **Representation.** `N = k·2^n ± 1` is split into words of base
//!    `B = 2^w`. The state is a buffer in device memory. `init` uploads the
//!    initial value, `to_integer` downloads it.
//! 3. **Batch kernel.** One kernel launch runs `count` steps of
//!    `a := a² - c (mod N)` with full reduction on the device. For
//!    floating-point FFTs the round-off is bounded from above: it grows with
//!    log2(N) and with the number of convolution terms. When the bound exceeds
//!    the limit the step is declared unreliable and the engine returns
//!    [`crate::engine::EngineError::Roundoff`]: the test propagates it and
//!    produces no verdict (for example by rolling the checkpoint back and
//!    asking for a larger FFT).
//! 4. **Errors.** No device or not enough device memory means
//!    [`crate::engine::EngineError::Unavailable`] and
//!    [`crate::engine::EngineError::OutOfMemory`]. A batch that failed midway
//!    must never quietly produce a verdict.
//! 5. **Cross-check.** `tests/engine_conformance.rs` already compares any
//!    engine with GMP on general numbers; a new engine plugs in there and gets
//!    a result consistency check for free.
//!
//! The engine is not implemented: every call panics. `--engine gpu` built
//! without the feature prints a clear error.

use super::{EngineError, ModEngine};
use rug::Integer;

/// Public facade: only the `--engine gpu` flag and this documentation.
#[derive(Clone, Copy, Debug, Default)]
pub struct GpuEngine;

impl GpuEngine {
    pub fn new() -> Self {
        Self
    }
}

impl ModEngine for GpuEngine {
    /// A device buffer: only the identifier lives on the CPU.
    type State = Integer;

    fn name(&self) -> &'static str {
        "gpu"
    }

    fn init(&mut self, _x: &Integer) -> Result<Self::State, EngineError> {
        unimplemented!("gpu: upload the initial value into device memory")
    }

    fn modulus(&self) -> &Integer {
        unimplemented!("gpu: the modulus lives in device memory")
    }

    fn square_sub(&mut self, _a: &mut Self::State, _c: u32) {
        unimplemented!("gpu: a single step in a device kernel")
    }

    fn mul_sub(&mut self, _a: &mut Self::State, _b: &Self::State, _c: u32) {
        unimplemented!("gpu: multiplication on the device")
    }

    fn square_sub_many(&mut self, _a: &mut Self::State, _c: u32, _count: u64) {
        unimplemented!("gpu: the whole batch on the device, without transferring the state")
    }

    fn to_integer(&mut self, _a: &Self::State) -> Integer {
        unimplemented!("gpu: download the state from the device")
    }

    fn is_zero(&mut self, _a: &Self::State) -> bool {
        unimplemented!("gpu: compare in the kernel or download a single word")
    }
}
