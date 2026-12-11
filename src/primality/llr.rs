//! Lucas-Lehmer-Riesel (LLR) test for numbers N = k·2^n − 1
//! (odd k, k < 2^n, n > 2).
//!
//! Algorithm: start u0 = V_k(P, 1) mod N, then n − 2 steps of
//! u = u² − 2 (mod N). N is prime if and only if u ≡ 0.
//! For k = 1 the Lucas-Lehmer test is used instead.
//!
//! The start value is a Lucas sequence with Q = 1. The doubling ladder
//! works on the pair (V_m, V_{m+1}), consists only of
//! [`ModEngine::square_sub`] and [`ModEngine::mul_sub`] steps, and therefore
//! runs on any engine.

use super::special::SpecialForm;
use super::{trial, Outcome, Pipeline, Stage, Step, Verdict};
use crate::arith::{gcd_small, jacobi};
use crate::engine::{resume_from, Driver, EngineError, EngineResult, GmpEngine, ModEngine, RunConfig};
use crate::progress::Progress;
use rug::Integer;

/// How many values of P to try in the universal search.
pub const MAX_P_ATTEMPTS: u64 = 1000;

/// Checkpoint form name.
pub const FORM: &str = "llr";

#[derive(Clone, Debug)]
pub struct LlrConfig {
    pub run: RunConfig,
    /// Allow the P = 4 fast path (proven to agree with the universal search
    /// in the tests).
    pub fast_path: bool,
}

impl Default for LlrConfig {
    fn default() -> Self {
        Self {
            run: RunConfig::default(),
            fast_path: true,
        }
    }
}

/// LLR result for the report.
#[derive(Clone, Debug)]
pub struct LlrReport {
    /// Lucas sequence parameter P.
    pub p: u64,
    /// Start value u0 = V_k(P, 1) mod N.
    pub u0: Integer,
    /// The P = 4 fast path was used.
    pub fast_path: bool,
    /// Resumed from a checkpoint.
    pub resumed: bool,
}

/// LLR test. `form` comes from [`super::special::detect_form`].
pub fn check(
    form: &SpecialForm,
    cfg: &LlrConfig,
    progress: Option<&mut Progress>,
) -> EngineResult<(Outcome, Option<LlrReport>)> {
    cfg.run.engine.ensure_available()?;
    let n = modulus(form);
    let (k, exp) = (form.k.clone(), form.exponent as u64);
    let mut pipe = Pipeline::new();
    pipe.stage("trial division");
    pipe.stage("perfect square check");
    pipe.stage("start value u0 = V_k(P, 1)");

    let mut bar: Option<&mut Progress> = progress;
    if let Some(bar) = bar.as_mut() {
        bar.stages(format!("LLR, {k}*2^{exp} - 1: prechecks"), 3);
    }

    if let Some(v) = pipe.run_next(|| trial::prechecks(&n, cfg.run.trial_limit)) {
        return Ok((pipe.finish(v), None));
    }
    if !form.provable {
        pipe.note(format!(
            "k = {k} >= 2^{exp}: this is outside the LLR theorem, so the answer will not be a proof"
        ));
    }
    if exp < 3 {
        return Err(EngineError::Invalid(format!(
            "the LLR test requires n > 2, but n = {exp}"
        )));
    }
    let square = n.is_perfect_square();
    let mut picked = None;
    if let Some(v) = pipe.run_next(|| {
        if square {
            return Step::Stop(Verdict::NotPrime("N is a perfect square".into()));
        }
        match pick_start(&n, &k, cfg.fast_path) {
            StartChoice::Found { p, fast } => {
                picked = Some((p, fast));
                Step::Pass
            }
            StartChoice::Factor(g) => Step::Stop(Verdict::NotPrime(format!(
                "gcd(N, {g}) = {g} > 1 while selecting P: N is composite"
            ))),
            StartChoice::NotFound(_) => Step::Pass,
        }
    }) {
        return Ok((pipe.finish(v), None));
    }
    let Some((p, fast)) = picked else {
        return Err(EngineError::Invalid(format!(
            "cannot select a start value: among the first {} values of P there is no pair with \
             ((P−2)/N) = +1 and ((P+2)/N) = -1",
            MAX_P_ATTEMPTS
        )));
    };

    let u0 = ladder_value(&n, &k, p)?;
    pipe.note(format!(
        "LLR start: P = {p}{}, u0 = V_{k}(P, 1) = {}",
        if fast { " (fast path)" } else { "" },
        shorten(&u0)
    ));

    let iterations = exp - 2;
    let params = vec![
        ("k".to_string(), k.to_string()),
        ("n".to_string(), exp.to_string()),
        ("p".to_string(), p.to_string()),
    ];
    let resume = resume_from(&cfg.run, FORM, &params, iterations);
    if let Some(w) = &resume.warning {
        eprintln!("warning: {w}");
    }
    if let Some(b) = bar.as_deref_mut() {
        b.clear();
    }
    let started = std::time::Instant::now();
    let mut engine = GmpEngine::new(&n, cfg.run.ring());
    let mut u = engine.init(&u0)?;
    if let Some(point) = &resume.point {
        u = engine.init(&point.state)?;
    }
    let mut driver = Driver::new(
        &mut engine,
        &cfg.run,
        format!("LLR, k = {k}, n = {exp}"),
        FORM,
        params,
        iterations,
        resume.done(),
    );
    driver.advance(&mut u, 2, iterations - resume.done())?;
    driver.finish();
    let value = driver.to_integer(&u);
    pipe.push(Stage {
        name: format!(
            "LLR test: n − 2 = {iterations} steps of u = u^2 - 2, engine {}",
            cfg.run.engine.name()
        ),
        millis: started.elapsed().as_secs_f64() * 1e3,
        result: format!(
            "u0 = V_{k}({p}, 1){}",
            if resume.point.is_some() {
                ", resumed from a checkpoint"
            } else {
                ""
            }
        ),
    });

    let report = LlrReport {
        p,
        u0,
        fast_path: fast,
        resumed: resume.point.is_some(),
    };
    let verdict = if value == 0 {
        Verdict::Prime(format!(
            "LLR: after {iterations} steps u = 0 (mod N), primality proved"
        ))
    } else {
        Verdict::NotPrime(format!("LLR: after {iterations} steps u != 0 (mod N)"))
    };
    Ok((pipe.finish(verdict), Some(report)))
}

/// N = k·2^n − 1.
pub fn modulus(form: &SpecialForm) -> Integer {
    Integer::from(&form.k << form.exponent) - 1u32
}

/// Short form of a long number: the first and last 8 digits.
pub fn shorten(x: &Integer) -> String {
    let s = x.to_string();
    if s.len() <= 24 {
        s
    } else {
        format!("{}...{}", &s[..8], &s[s.len() - 8..])
    }
}

/// Start value choice.
pub enum StartChoice {
    Found {
        p: u64,
        fast: bool,
    },
    /// gcd(N, P² − 4) > 1 — a factor was found.
    Factor(u64),
    NotFound(u64),
}

/// Universal search for P: ((P−2)/N) = +1 and ((P+2)/N) = −1, P = 3, 4, 5, …
///
/// Fast path P = 4 (k not divisible by 3): requires (2/N) = +1 and (6/N) = −1.
pub fn pick_start(n: &Integer, k: &Integer, fast_path: bool) -> StartChoice {
    if fast_path && k.mod_u(3) != 0 && jacobi(2, n) == 1 && jacobi(6, n) == -1 {
        return StartChoice::Found { p: 4, fast: true };
    }
    let mut p = 3u64;
    let end = 3 + MAX_P_ATTEMPTS;
    while p < end {
        let minus = jacobi(p as i64 - 2, n);
        let plus = jacobi(p as i64 + 2, n);
        if minus == 0 {
            let g = gcd_small(n, p - 2);
            if g > 1 && *n != g {
                return StartChoice::Factor(g);
            }
        }
        if plus == 0 {
            let g = gcd_small(n, p + 2);
            if g > 1 && *n != g {
                return StartChoice::Factor(g);
            }
        }
        if minus == 1 && plus == -1 {
            return StartChoice::Found { p, fast: false };
        }
        p += 1;
    }
    StartChoice::NotFound(p - 3)
}

/// u0 = V_k(P, 1) mod N.
pub fn ladder_value(n: &Integer, k: &Integer, p: u64) -> EngineResult<Integer> {
    let mut engine = GmpEngine::new(n, RunConfig::default().ring());
    ladder(&mut engine, k, p as u32)
}

/// Doubling ladder for V_k(P, 1): the pair (V_m, V_{m+1}),
/// V_{2m} = V_m² − 2, V_{2m+1} = V_m·V_{m+1} − P.
///
/// Generic over [`ModEngine`]: only `square_sub` and `mul_sub` are used, so
/// any engine, including a GPU one, can run it.
pub fn ladder(engine: &mut dyn ModEngine<State = Integer>, k: &Integer, p: u32) -> EngineResult<Integer> {
    let bits = k.significant_bits() as i64;
    if bits == 0 {
        return Ok(engine.init(&Integer::from(2))?);
    }
    let mut vk = engine.init(&Integer::from(p))?;
    let mut vk1 = engine.init(&Integer::from(Integer::from(p) * p - 2u32))?;
    for i in (0..bits - 1).rev() {
        if k.get_bit(i as u32) {
            // (V_{2m+1}, V_{2m+2}): compute V_{2m+2} from the old V_{m+1},
            // then V_{2m+1} = V_m·V_{m+1} − P.
            let mut doubled = vk1.clone();
            engine.square_sub(&mut doubled, 2);
            engine.mul_sub(&mut vk, &vk1, p);
            vk1 = doubled;
        } else {
            // (V_{2m}, V_{2m+1}): V_{2m} = V_m² − 2, V_{2m+1} = V_m·V_{m+1} − P.
            let mut doubled = vk.clone();
            engine.square_sub(&mut doubled, 2);
            engine.mul_sub(&mut vk1, &vk, p);
            vk = doubled;
        }
    }
    Ok(vk)
}
