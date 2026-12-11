use super::{EngineError, EngineResult, ModEngine};
use crate::arith::{ModRing, RingConfig};
use rug::Integer;

/// The working engine: GMP through [`ModRing`] with all reduction modes
/// (shifts for 2^k − 1, `kb` for k·2^n ± 1, Barrett, plain division).
///
/// The loop works in place: `square_mut`, subtraction of a small constant,
/// then reduction without extra allocations — `ModRing` reuses its buffers.
pub struct GmpEngine {
    ring: ModRing,
    /// The modulus `ring` belongs to.
    n: Integer,
}

impl GmpEngine {
    pub fn new(n: &Integer, cfg: RingConfig) -> Self {
        Self {
            ring: ModRing::new(n, cfg),
            n: n.clone(),
        }
    }

    pub fn ring(&self) -> &ModRing {
        &self.ring
    }

    pub fn ring_mut(&mut self) -> &mut ModRing {
        &mut self.ring
    }

    /// `a = a² − c (mod n)`.
    fn square_minus(&mut self, a: &mut Integer, c: u32) {
        a.square_mut();
        if c != 0 {
            *a -= c;
        }
        self.ring.reduce(a);
    }

    /// `a = a·b (mod n)` — a single step used to raise to a small power
    /// before the batched loop starts.
    pub fn mul(&mut self, a: &mut Integer, b: &Integer) {
        *a *= b;
        self.ring.reduce(a);
    }

    /// `a = a² (mod n)`.
    pub fn sqr(&mut self, a: &mut Integer) {
        a.square_mut();
        self.ring.reduce(a);
    }
}

impl ModEngine for GmpEngine {
    type State = Integer;

    fn name(&self) -> &'static str {
        "gmp"
    }

    fn init(&mut self, x: &Integer) -> EngineResult<Self::State> {
        let mut a = x.clone();
        self.ring.reduce(&mut a);
        if a < 0 || a >= *self.modulus() {
            return Err(EngineError::Internal(
                "initial state outside the range [0, N)".into(),
            ));
        }
        Ok(a)
    }

    fn modulus(&self) -> &Integer {
        &self.n
    }

    fn square_sub(&mut self, a: &mut Self::State, c: u32) {
        self.square_minus(a, c);
    }

    fn mul_sub(&mut self, a: &mut Self::State, b: &Self::State, c: u32) {
        let prod = Integer::from(&*a * b);
        *a = prod;
        if c != 0 {
            *a -= c;
        }
        self.ring.reduce(a);
    }

    fn square_sub_many(&mut self, a: &mut Self::State, c: u32, count: u64) {
        for _ in 0..count {
            self.square_minus(a, c);
        }
    }

    fn to_integer(&mut self, a: &Self::State) -> Integer {
        a.clone()
    }

    fn is_zero(&mut self, a: &Self::State) -> bool {
        *a == 0
    }
}

impl std::fmt::Debug for GmpEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GmpEngine")
            .field("bits", &self.n.significant_bits())
            .field("reduction", &self.ring.reduction())
            .finish()
    }
}
