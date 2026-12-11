//! Тест Люка–Лемера для чисел Мерсенна N = 2^p − 1.
//!
//! Схема: пробное деление → проверка p на простоту → просеивание делителей
//! вида q = 2·j·p + 1 → p − 2 шагов s = s² − 2 (mod N).
//!
//! Тест детерминированный: ответ `NotPrime` или `Prime`, без «вероятно».

use super::{trial, Outcome, Pipeline, Stage, Step, Verdict};
use crate::engine::RunConfig;
use crate::engine::{constant_loop, resume_from, EngineResult, GmpEngine};
use rug::Integer;

/// Предел перебора j в просеивании делителей Мерсенна (по умолчанию).
pub const DEFAULT_FACTOR_LIMIT: u64 = 100_000;

/// Имя вида для контрольных точек.
pub const FORM: &str = "lucas-lehmer";

#[derive(Clone, Debug)]
pub struct LlConfig {
    pub run: RunConfig,
    /// Предел перебора j для q = 2·j·p + 1.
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

/// Тест Люка–Лемера: N = 2^p − 1 (p = 2 тоже допустим).
pub fn check(p: u64, cfg: &LlConfig) -> EngineResult<Outcome> {
    cfg.run.engine.ensure_available()?;
    validate_exponent(p)?;
    let n = modulus(p);
    let mut pipe = Pipeline::new();

    if let Some(v) = pipe.run("пробное деление", || {
        trial::prechecks(&n, cfg.run.trial_limit)
    }) {
        return Ok(pipe.finish(v));
    }

    let p_prime = p == 2 || is_prime_u64(p);
    if let Some(v) = pipe.run(format!("простота p = {p}"), || {
        if p_prime {
            return Step::Pass;
        }
        let a = smallest_factor(p);
        Step::Stop(Verdict::NotPrime(format!(
            "p = {p} = {a}·{b} составное, а 2^{a} − 1 | 2^{p} − 1, значит N = 2^{p} − 1 составное",
            b = p / a
        )))
    }) {
        return Ok(pipe.finish(v));
    }
    if p == 2 {
        return Ok(pipe.finish(Verdict::Prime("M_2 = 3: частный случай без цикла".into())));
    }

    if let Some(v) = pipe.run("пробные делители Мерсенна", || {
        mersenne_factor_stage(&n, p, cfg.factor_limit)
    }) {
        return Ok(pipe.finish(v));
    }

    let iterations = p - 2;
    let start = std::time::Instant::now();
    let (s, resumed) = lucas_lehmer_value(&n, p, iterations, &cfg.run)?;
    let millis = start.elapsed().as_secs_f64() * 1e3;
    pipe.push(Stage {
        name: format!(
            "тест Люка–Лемера, p = {p}, движок {}, s₀ = 4",
            cfg.run.engine.name()
        ),
        millis,
        result: format!(
            "{} итераций s = s² − 2{}",
            iterations,
            if resumed {
                ", продолжено с контрольной точки"
            } else {
                ""
            }
        ),
    });
    Ok(pipe.finish(if s == 0 {
        Verdict::Prime(format!(
            "тест Люка–Лемера: после {} итераций s ≡ 0 (mod 2^{p} − 1), простота доказана",
            iterations
        ))
    } else {
        Verdict::NotPrime(format!(
            "тест Люка–Лемера: после {} итераций остаток s ≢ 0 (mod 2^{p} − 1)",
            iterations
        ))
    }))
}

/// N = 2^p − 1. Требует заранее проверенного `p` (см. [`validate_exponent`]).
pub fn modulus(p: u64) -> Integer {
    Integer::from((Integer::from(1) << u32::try_from(p).expect("p ≤ 2^32")) - 1u32)
}

/// Проверка показателя: он должен помещаться в сдвиг и быть не меньше 2.
pub fn validate_exponent(p: u64) -> EngineResult<()> {
    if p < 2 {
        return Err(crate::engine::EngineError::Invalid(format!(
            "показатель p = {p} должен быть не меньше 2"
        )));
    }
    if p >= u64::from(u32::MAX) {
        return Err(crate::engine::EngineError::Invalid(format!(
            "показатель p = {p} слишком велик: N занял бы больше 2^32 бит"
        )));
    }
    Ok(())
}

/// Тело теста: s₀ = 4, затем `iterations = p − 2` шагов s = s² − 2
/// пачками. Возвращает последнее s и признак продолжения с контрольной
/// точки.
pub fn lucas_lehmer_value(
    n: &Integer,
    p: u64,
    iterations: u64,
    run: &RunConfig,
) -> EngineResult<(Integer, bool)> {
    let params = vec![("p".to_string(), p.to_string())];
    let resume = resume_from(run, FORM, &params, iterations);
    if let Some(w) = &resume.warning {
        eprintln!("предупреждение: {w}");
    }
    let mut engine = GmpEngine::new(n, run.ring());
    let label = format!("Люка–Лемер, p = {p}");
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

/// Подбор делителя q = 2·j·p + 1, q ≡ ±1 (mod 8).
///
/// Делимость проверяется как 2^p ≡ 1 (mod q) на u128 с быстрым
/// возведением в степень: это дешевле, чем делить всё длинное N.
pub fn mersenne_factor_stage(n: &Integer, p: u64, factor_limit: u64) -> Step {
    // q = N — не собственный делитель, а само число (например, p = 3, q = 7).
    let n_u64 = n.to_u64();
    for j in 1..=factor_limit {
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
            debug_assert_eq!(n.mod_u(q as u32), 0, "2^p ≡ 1 (mod q) при q | 2^p − 1");
            return Step::Stop(Verdict::NotPrime(format!(
                "делитель q = 2·{j}·{p} + 1 = {q}: 2^{p} ≡ 1 (mod q), значит q | 2^{p} − 1"
            )));
        }
    }
    Step::Pass
}

/// base^exp mod m на u128.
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

/// Детерминированная проверка простоты u64: 12 первых простых оснований
/// строго достаточны для всех чисел меньше 3·10^24.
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

/// Наименьший собственный делитель u64 (для сообщения о составном p).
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
