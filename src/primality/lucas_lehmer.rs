//! Lucas-Lehmer test for Mersenne numbers N = 2^p − 1.
//!
//! Flow: trial division → primality of p → sieve of divisors of the form
//! q = 2·j·p + 1 → p − 2 steps of s = s² − 2 (mod N).
//!
//! The test is deterministic: the answer is `NotPrime` or `Prime`, never
//! "probable".

use super::{trial, Outcome, Pipeline, Stage, Step, Verdict};
use crate::engine::RunConfig;
use crate::engine::{constant_loop, resume_from, EngineResult, GmpEngine};
use crate::progress::Progress;
use rug::Integer;

/// Default bound on j in the Mersenne divisor sieve.
pub const DEFAULT_FACTOR_LIMIT: u64 = 100_000;

/// Checkpoint form name.
pub const FORM: &str = "lucas-lehmer";

#[derive(Clone, Debug)]
pub struct LlConfig {
    pub run: RunConfig,
    /// Bound on j in q = 2·j·p + 1.
    pub factor_limit: u64,
}

impl Default for LlConfig {
    fn default() -> Self {
        Self {
            run: RunConfig::default(),
            factor_limit: DEFAULT_FACTOR_LIMIT,
        }
    }
}

/// Lucas-Lehmer test: N = 2^p − 1 (p = 2 is allowed too).
///
/// `progress` draws a stage bar followed by the iteration bar of the main loop.
pub fn check(p: u64, cfg: &LlConfig, progress: Option<&mut Progress>) -> EngineResult<Outcome> {
    cfg.run.engine.ensure_available()?;
    validate_exponent(p)?;
    let n = modulus(p);
    let mut pipe = Pipeline::new();
    pipe.stage("trial division");
    pipe.stage(format!("primality of p = {p}"));
    pipe.stage("Mersenne trial divisors");

    let mut bar: Option<&mut Progress> = progress;
    if let Some(bar) = bar.as_mut() {
        // Prechecks and the sieve are cheap; the loop gets its own bar.
        bar.stages(format!("Lucas-Lehmer, p = {p}: prechecks"), 3);
    }

    if let Some(v) = pipe.run_next(|| trial::prechecks(&n, cfg.run.trial_limit)) {
        return Ok(pipe.finish(v));
    }

    let p_prime = p == 2 || is_prime_u64(p);
    if let Some(v) = pipe.run_next(|| {
        if p_prime {
            return Step::Pass;
        }
        let a = smallest_factor(p);
        Step::Stop(Verdict::NotPrime(format!(
            "p = {p} = {a}*{b} is composite and 2^{a} - 1 divides 2^{p} - 1, so N = 2^{p} - 1 is composite",
            b = p / a
        )))
    }) {
        if let Some(b) = bar.as_deref_mut() {
            if let Some(last) = pipe.stages().last() {
                b.finish_with(format!("{} - {}", last.name, last.result));
            }
        }
        return Ok(pipe.finish(v));
    }
    if p == 2 {
        if let Some(b) = bar.as_deref_mut() {
            b.finish_with("M_2 = 3 - prime");
        }
        return Ok(pipe.finish(Verdict::Prime("M_2 = 3: special case without a loop".into())));
    }

    if let Some(v) = pipe.run_next(|| mersenne_factor_stage(&n, p, cfg.factor_limit, bar.as_deref_mut())) {
        if let Some(b) = bar.as_deref_mut() {
            if let Some(last) = pipe.stages().last() {
                b.finish_with(format!("{} - {}", last.name, last.result));
            }
        }
        return Ok(pipe.finish(v));
    }
    if let Some(b) = bar.as_deref_mut() {
        b.clear();
    }

    let iterations = p - 2;
    let start = std::time::Instant::now();
    let (s, resumed) = lucas_lehmer_value(&n, p, iterations, &cfg.run)?;
    pipe.push(Stage {
        name: format!(
            "Lucas-Lehmer test, p = {p}, engine {}, s0 = 4",
            cfg.run.engine.name()
        ),
        millis: start.elapsed().as_secs_f64() * 1e3,
        result: format!(
            "{iterations} iterations of s = s^2 - 2{}",
            if resumed {
                ", resumed from a checkpoint"
            } else {
                ""
            }
        ),
    });
    Ok(pipe.finish(if s == 0 {
        Verdict::Prime(format!(
            "Lucas-Lehmer: after {iterations} iterations s = 0 (mod 2^{p} - 1), primality proved"
        ))
    } else {
        Verdict::NotPrime(format!(
            "Lucas-Lehmer: after {iterations} iterations s != 0 (mod 2^{p} - 1)"
        ))
    }))
}

/// N = 2^p − 1. Requires a validated `p` (see [`validate_exponent`]).
pub fn modulus(p: u64) -> Integer {
    Integer::from((Integer::from(1) << u32::try_from(p).expect("p <= 2^32")) - 1u32)
}

/// Checks the exponent: it must fit a shift and be at least 2.
pub fn validate_exponent(p: u64) -> EngineResult<()> {
    if p < 2 {
        return Err(crate::engine::EngineError::Invalid(format!(
            "exponent p = {p} must be at least 2"
        )));
    }
    if p >= u64::from(u32::MAX) {
        return Err(crate::engine::EngineError::Invalid(format!(
            "exponent p = {p} is too large: N would take more than 2^32 bits"
        )));
    }
    Ok(())
}

/// Test body: s0 = 4, then `iterations = p − 2` steps of s = s² − 2 in
/// batches. Returns the final s and whether it resumed from a checkpoint.
pub fn lucas_lehmer_value(
    n: &Integer,
    p: u64,
    iterations: u64,
    run: &RunConfig,
) -> EngineResult<(Integer, bool)> {
    let params = vec![("p".to_string(), p.to_string())];
    let resume = resume_from(run, FORM, &params, iterations);
    if let Some(w) = &resume.warning {
        eprintln!("warning: {w}");
    }
    let mut engine = GmpEngine::new(n, run.ring());
    let label = format!("Lucas-Lehmer, p = {p}");
    constant_loop(
        &mut engine,
        run,
        &label,
        FORM,
        params,
        &Integer::from(4),
        2,
        iterations,
        &resume,
    )
}

/// Searches a divisor q = 2·j·p + 1 with q ≡ ±1 (mod 8).
///
/// Divisibility is checked as 2^p = 1 (mod q) on u128 with fast
/// exponentiation: cheaper than dividing the whole long N.
pub fn mersenne_factor_stage(n: &Integer, p: u64, factor_limit: u64, bar: Option<&mut Progress>) -> Step {
    // q = N is not a proper divisor but the number itself (for example p = 3, q = 7).
    let n_u64 = n.to_u64();
    let mut bar = bar;
    let report_every = (factor_limit / 50).max(1);
    for j in 1..=factor_limit {
        if let Some(b) = bar.as_deref_mut() {
            if j % report_every == 0 {
                b.inc(1);
            }
        }
        let Some(q) = 2u64.checked_mul(j).and_then(|v| v.checked_mul(p)).map(|v| v + 1) else {
            break;
        };
        if !matches!(q % 8, 1 | 7) || !is_prime_u64(q) {
            continue;
        }
        if n_u64 == Some(q) {
            continue;
        }
        if pow_mod(2, p, q) == 1 && n.mod_u(q as u32) == 0 {
            return Step::Stop(Verdict::NotPrime(format!(
                "divisor q = 2*{j}*{p} + 1 = {q}: 2^{p} = 1 (mod q), so q divides 2^{p} - 1"
            )));
        }
    }
    Step::Pass
}

/// base^exp mod m on u128.
pub fn pow_mod(base: u64, exp: u64, m: u64) -> u64 {
    let m = m as u128;
    let mut r: u128 = 1;
    let mut b = base as u128 % m;
    let mut e = exp;
    while e > 0 {
        if e & 1 == 1 {
            r = r * b % m;
        }
        b = b * b % m;
        e >>= 1;
    }
    r as u64
}

/// Deterministic u64 primality: the first 12 prime bases are strictly
/// sufficient below 3·10^24.
pub fn is_prime_u64(v: u64) -> bool {
    const BASES: [u64; 12] = [2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37];
    if v < 2 {
        return false;
    }
    for q in BASES {
        if v == q {
            return true;
        }
        if v % q == 0 {
            return false;
        }
    }
    let d = v - 1;
    let s = d.trailing_zeros();
    let odd = d >> s;
    for a in BASES {
        let mut x = pow_mod(a, odd, v);
        if x == 1 || x == v - 1 {
            continue;
        }
        let mut passed = false;
        for _ in 1..s {
            x = (x as u128 * x as u128 % v as u128) as u64;
            if x == v - 1 {
                passed = true;
                break;
            }
            if x == 1 {
                return false;
            }
        }
        if !passed {
            return false;
        }
    }
    true
}

/// Smallest proper divisor of a u64 (for the message about a composite p).
fn smallest_factor(p: u64) -> u64 {
    if p % 2 == 0 {
        return 2;
    }
    let mut q = 3u64;
    while (q as u128) * (q as u128) <= p as u128 {
        if p % q == 0 {
            return q;
        }
        q += 2;
    }
    p
}
