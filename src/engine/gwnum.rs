//! Stub of the gwnum engine (feature `gwnum`, off by default).
//!
//! # What belongs here
//!
//! [gwnum](https://www.mersenneforum.org/gwnum/) is George Woltman's library,
//! on which Prime95 and LLR are built. It does its arithmetic in a
//! floating-point FFT written in assembly (SSE2/AVX/AVX-512) and knows a
//! modulus of the form `k·2^n ± 1` from the inside: carry, convolution and
//! reduction modulo such a modulus happen in one pass, without dividing long
//! numbers.
//!
//! How to wire it up:
//!
//! 1. **Build.** gwnum ships as C sources (`gwnum/`, `pfgw/`, `linux64/` and
//!    so on) and is built with GCC/make. For this project that means the
//!    engine is only available under the same GNU toolchain that GMP needs
//!    (`stable-x86_64-pc-windows-gnu` plus MSYS2 on Windows, gcc on Linux).
//!    The build goes into `build.rs` behind the `gwnum` feature: it compiles
//!    `gwnum.c`, `gwnum-avx.c`, `mulmod.c` and so on, and links them into the
//!    crate. No new required dependency is needed: `build.rs` can invoke the
//!    compiler directly through `std::process::Command`.
//! 2. **FFI bindings.** `extern "C"` to the required subset of the API:
//!    - `gwnum_alloc`, `gwnum_free`, `gwnum_init`: allocation and init;
//!    - `gi_initset` with an FFT model configured for `k·2^n + 1` /
//!      `k·2^n - 1`;
//!    - `gi_square`, `gi_mulsub`, `gi_subsq`: square and subtract a constant;
//!    - `gi_copy`, `gi_set_ui`, `gi_isdone`: comparison with zero;
//!    - `gi_set_bits`, `gi_get_bits`: loading and extracting the state.
//! 3. **FFT model.** The FFT size (the number of bands in the `gi_d`
//!    structure) is chosen from n and k. When the data exceed what the FFT can
//!    digest, gwnum raises `GWNUM_FFT_TOO_SMALL` — exactly the case where
//!    `ModEngine` must return [`crate::engine::EngineError::Roundoff`] rather
//!    than produce a verdict.
//! 4. **Differences from GMP.** gwnum computes modulo the modulus its
//!    structure was initialized with; that modulus fixes the constants `k`,
//!    `n` and the sign. So [`crate::engine::ModEngine::init`] must copy the
//!    modulus from the state into gwnum, and `square_sub_many` calls
//!    `gi_subsq` `count` times in a row without extracting the state.
//!    `to_integer` is only needed for checkpoints and the final comparison
//!    with zero.
//!
//! The engine is not implemented: every call panics. `--engine gwnum` built
//! without the feature prints a clear error.

use super::{EngineError, ModEngine};
use rug::Integer;

/// Public facade: only the `--engine gwnum` flag and this documentation.
#[derive(Clone, Copy, Debug, Default)]
pub struct GwnumEngine;

impl GwnumEngine {
    pub fn new() -> Self {
        Self
    }
}

impl ModEngine for GwnumEngine {
    type State = Integer;

    fn name(&self) -> &'static str {
        "gwnum"
    }

    fn init(&mut self, _x: &Integer) -> Result<Self::State, EngineError> {
        unimplemented!("gwnum: FFI bindings and the C build - see the module documentation")
    }

    fn modulus(&self) -> &Integer {
        unimplemented!("gwnum: the modulus lives inside the gwnum structure")
    }

    fn square_sub(&mut self, _a: &mut Self::State, _c: u32) {
        unimplemented!("gwnum: gi_subsq")
    }

    fn mul_sub(&mut self, _a: &mut Self::State, _b: &Self::State, _c: u32) {
        unimplemented!("gwnum: gi_mulsub")
    }

    fn square_sub_many(&mut self, _a: &mut Self::State, _c: u32, _count: u64) {
        unimplemented!("gwnum: count calls of gi_subsq without extracting the state")
    }

    fn to_integer(&mut self, _a: &Self::State) -> Integer {
        unimplemented!("gwnum: gi_get_bits")
    }

    fn is_zero(&mut self, _a: &Self::State) -> bool {
        unimplemented!("gwnum: gi_isdone")
    }
}
