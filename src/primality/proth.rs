//! Proth test for numbers N = k·2^n + 1 (odd k, k < 2^n).
//!
//! Proth's theorem: if a^((N−1)/2) ≡ −1 (mod N) for some a, then N is prime.
//!
//! The exponent is k·2^(n−1): first a^k by sliding window, then n − 1
//! squarings in batches through [`ModEngine::square_sub_many`].

use super::lucas_lehmer::is_prime_u64;
use super::special::SpecialForm;
use super::{trial, Outcome, Pipeline, Stage, Step, Verdict};
use crate::arith::jacobi;
use crate::engine::{resume_from, Driver, EngineResult, GmpEngine, ModEngine, RunConfig};
use crate::progress::Progress;
use rug::Integer;

/// How many bases to try before giving up (default).
pub const DEFAULT_MAX_BASES: usize = 50;

/// Checkpoint form name.
pub const FORM: &str = "proth";

#[derive(Clone, Debug)]
pub struct ProthConfig {
    pub run: RunConfig,
    /// Limit on the number of bases a.
    pub max_bases: usize,
}

impl Default for ProthConfig {
    fn default() -> Self {
        Self {
            run: RunConfig::default(),
            max_bases: DEFAULT_MAX_BASES,
        }
    }
}

/// Proth test result.
#[derive(Clone, Debug)]
pub struct ProthReport {
    /// The base that was found.
    pub base: u64,
}

/// Proth test. `form` comes from [`super::special::detect_form`].
pub fn check(
    form: &SpecialForm,
    cfg: &ProthConfig,
    progress: Option<&mut Progress>,
) -> EngineResult<(Outcome, Option<ProthReport>)> {
    cfg.run.engine.ensure_available()?;
    let n = modulus(form);
    let (k, exp) = (form.k.clone(), form.exponent as u64);
    let mut pipe = Pipeline::new();
    pipe.stage("trial division");
    pipe.stage("perfect square check");
    pipe.stage(format!(
        "Proth criterion, exponent {k}*2^{}",
        exp.saturating_sub(1)
    ));

    let mut bar: Option<&mut Progress> = progress;
    if let Some(bar) = bar.as_mut() {
        bar.stages(format!("Proth, {k}*2^{exp} + 1"), 3);
    }

    if let Some(v) = pipe.run_next(|| trial::prechecks(&n, cfg.run.trial_limit)) {
        return Ok((pipe.finish(v), None));
    }
    if !form.provable {
        pipe.note(format!(
            "k = {k} >= 2^{exp}: this is outside Proth's theorem, so the answer will not be a proof"
        ));
    }
    let square = n.is_perfect_square();
    if let Some(v) = pipe.run_next(|| {
        if square {
            Step::Stop(Verdict::NotPrime("N is a perfect square".into()))
        } else {
            Step::Pass
        }
    }) {
        return Ok((pipe.finish(v), None));
    }

    let minus_one = Integer::from(&n - 1u32);
    let start = std::time::Instant::now();
    let mut used = Vec::new();
    let mut tried = 0usize;
    let mut a = 3u64;
    let mut final_value = None;

    // Bases are tried in turn: if r ≡ 1 the criterion is uninformative, so
    // the next a is taken (up to --max-bases).
    while tried < cfg.max_bases {
        if !is_prime_u64(a) {
            a += 2;
            continue;
        }
        // a ≡ ±1 (mod N) and a >= N are trivial and prove nothing.
        if Integer::from(a) >= n || Integer::from(a) % &n == 1u32 || Integer::from(a + 1) == n {
            a += 2;
            continue;
        }
        match jacobi(a as i64, &n) {
            0 => {
                return Ok((
                    pipe.finish(Verdict::NotPrime(format!(
                        "Jacobi symbol ({a}/N) = 0, so N is divisible by {a}"
                    ))),
                    None,
                ))
            }
            -1 => {
                if let Some(b) = bar.as_deref_mut() {
                    b.set_message(format!("computing base a = {a}"));
                }
                let (value, resumed) = compute(&n, &k, exp, a, &cfg.run)?;
                used.push(a);
                if value != 1 {
                    final_value = Some((a, value, resumed));
                    break;
                }
            }
            _ => {}
        }
        tried += 1;
        a += 2;
    }
    pipe.push(Stage {
        name: format!(
            "Proth criterion: bases {}, exponent {k}*2^{}, engine {}",
            used.iter().map(u64::to_string).collect::<Vec<_>>().join(", "),
            exp.saturating_sub(1),
            cfg.run.engine.name()
        ),
        millis: start.elapsed().as_secs_f64() * 1e3,
        result: match &final_value {
            Some((_, _, true)) => "exponentiation, resumed from a checkpoint".to_string(),
            Some(_) => "exponentiation".to_string(),
            None => "every base gave r = 1".to_string(),
        },
    });

    if used.is_empty() {
        return Ok((
            pipe.finish(Verdict::ProbablePrime(format!(
                "none of the {} tested prime bases gave (a/N) = -1 (N is not a perfect square), \
                 so Proth's criterion could not be applied",
                cfg.max_bases
            ))),
            None,
        ));
    }
    pipe.note(format!("bases with (a/N) = -1: {used:?}"));

    let Some((base, value, _resumed)) = final_value else {
        return Ok((
            pipe.finish(Verdict::ProbablePrime(format!(
                "every tested base {used:?} gave r = 1, so Proth's criterion is uninformative \
                 (attempts: {})",
                cfg.max_bases
            ))),
            None,
        ));
    };

    let verdict = if value == minus_one && form.provable {
        Verdict::Prime(format!(
            "Proth's theorem: {base}^((N−1)/2) = -1 (mod N) with k < 2^{exp}"
        ))
    } else if value == minus_one {
        Verdict::ProbablePrime(format!(
            "Euler's criterion holds for a = {base}, but k = {k} >= 2^{exp}: Proth's theorem does \
             not apply here, so this is not a proof"
        ))
    } else if value == 1 {
        Verdict::ProbablePrime(format!("{base}^((N−1)/2) = 1 (mod N): the base is uninformative"))
    } else {
        Verdict::NotPrime(format!(
            "{base}^((N−1)/2) != -1 (mod N): Proth's criterion fails, so N is composite"
        ))
    };
    Ok((pipe.finish(verdict), Some(ProthReport { base })))
}

/// N = k·2^n + 1.
pub fn modulus(form: &SpecialForm) -> Integer {
    Integer::from(&form.k << form.exponent) + 1u32
}

/// Computes a^((N−1)/2) = (a^k)^(2^(n−1)) mod N.
/// Returns the value and whether it resumed from a checkpoint.
pub fn compute(
    n: &Integer,
    k: &Integer,
    exp: u64,
    base: u64,
    run: &RunConfig,
) -> EngineResult<(Integer, bool)> {
    let squares = exp.saturating_sub(1);
    let k_steps = k.significant_bits() as u64;
    let total = k_steps + squares;
    let params = vec![
        ("k".to_string(), k.to_string()),
        ("n".to_string(), exp.to_string()),
        ("a".to_string(), base.to_string()),
    ];
    let resume = resume_from(run, FORM, &params, total);
    if let Some(w) = &resume.warning {
        eprintln!("warning: {w}");
    }
    let mut engine = GmpEngine::new(n, run.ring());
    let mut value = engine.init(&Integer::from(base))?;
    let resumed = resume.point.is_some();
    if let Some(p) = &resume.point {
        value = engine.init(&p.state)?;
    }
    let mut done = resume.done();
    // Resuming in the middle of a^k is not supported: those steps are few
    // (log2 k), so the exponentiation starts over.
    if done < k_steps {
        value = engine.init(&Integer::from(base))?;
        done = 0;
    }

    if done == 0 {
        pow_k(&mut engine, &mut value, k);
    }
    let mut driver = Driver::new(
        &mut engine,
        run,
        format!("Proth, k = {k}, n = {exp}"),
        FORM,
        params,
        total,
        done + k_steps,
    );
    driver.advance(&mut value, 0, squares)?;
    driver.finish();
    Ok((driver.to_integer(&value), resumed))
}

/// `value = a^k mod N` by sliding window over `engine`.
fn pow_k(engine: &mut GmpEngine, value: &mut Integer, k: &Integer) {
    if k.significant_bits() <= 1 {
        return;
    }
    // Table of odd powers: a, a³, a⁵, …
    let mut a2 = value.clone();
    engine.sqr(&mut a2);
    let mut table = vec![value.clone()];
    for i in 1..(1usize << (WINDOW - 1)) {
        let mut t = table[i - 1].clone();
        engine.mul(&mut t, &a2);
        table.push(t);
    }
    let bits = k.significant_bits() as i64;
    let mut i = bits - 1;
    let mut acc = false;
    while i >= 0 {
        if !k.get_bit(i as u32) {
            if acc {
                engine.sqr(value);
            }
            i -= 1;
            continue;
        }
        let mut j = (i - WINDOW as i64 + 1).max(0);
        while !k.get_bit(j as u32) {
            j += 1;
        }
        let mut digit = 0usize;
        for t in (j..=i).rev() {
            digit = (digit << 1) | k.get_bit(t as u32) as usize;
        }
        if !acc {
            *value = table[digit >> 1].clone();
            acc = true;
        } else {
            for _ in j..=i {
                engine.sqr(value);
            }
            let t = table[digit >> 1].clone();
            engine.mul(value, &t);
        }
        i = j - 1;
    }
}

const WINDOW: usize = 3;
