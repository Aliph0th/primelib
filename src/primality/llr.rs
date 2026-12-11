//! Тест Люка–Лемера–Ризеля (LLR) для чисел N = k·2^n − 1
//! (k нечётное, k < 2^n, n > 2).
//!
//! Алгоритм: старт u₀ = V_k(P, 1) mod N, затем n − 2 шагов
//! u = u² − 2 (mod N). N простое тогда и только тогда, когда u ≡ 0.
//! При k = 1 вызывается тест Люка–Лемера.
//!
//! Стартовое значение — последовательность Люка с Q = 1. Лестница удвоений
//! работает с парой (V_m, V_{m+1}), состоит из шагов
//! [`ModEngine::square_sub`] и [`ModEngine::mul_sub`] и годится для любого
//! движка.

use super::special::SpecialForm;
use super::{trial, Outcome, Pipeline, Stage, Step, Verdict};
use crate::arith::{gcd_small, jacobi};
use crate::engine::{resume_from, Driver, EngineError, EngineResult, GmpEngine, ModEngine, RunConfig};
use rug::Integer;

/// Сколько значений P перебирать в универсальном подборе.
pub const MAX_P_ATTEMPTS: u64 = 1000;

/// Имя вида для контрольных точек.
pub const FORM: &str = "llr";

#[derive(Clone, Debug)]
pub struct LlrConfig {
    pub run: RunConfig,
    /// Разрешить быстрый путь P = 4 (он проверен в тестах на совпадение
    /// с универсальным подбором).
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

/// Итог LLR для отчёта.
#[derive(Clone, Debug)]
pub struct LlrReport {
    /// Параметр P последовательности Лукаса.
    pub p: u64,
    /// Стартовое значение u₀ = V_k(P, 1) mod N.
    pub u0: Integer,
    /// Использован быстрый путь P = 4.
    pub fast_path: bool,
    /// Продолжено с контрольной точки.
    pub resumed: bool,
}

/// Тест LLR. `form` — вид числа из [`super::special::detect_form`].
pub fn check(form: &SpecialForm, cfg: &LlrConfig) -> EngineResult<(Outcome, Option<LlrReport>)> {
    cfg.run.engine.ensure_available()?;
    let n = modulus(form);
    let (k, exp) = (form.k.clone(), form.exponent as u64);
    let mut pipe = Pipeline::new();

    if let Some(v) = pipe.run("пробное деление", || {
        trial::prechecks(&n, cfg.run.trial_limit)
    }) {
        return Ok((pipe.finish(v), None));
    }
    if !form.provable {
        pipe.note(format!(
            "k = {k} ≥ 2^{exp}: это вне области теоремы LLR, ответ будет не доказательством"
        ));
    }
    if exp < 3 {
        return Err(EngineError::Invalid(format!(
            "тест LLR требует n > 2, а здесь n = {exp}"
        )));
    }
    if n.is_perfect_square() {
        return Ok((pipe.finish(Verdict::NotPrime("N — полный квадрат".into())), None));
    }

    let mut picked = None;
    if let Some(v) = pipe.run(
        "выбор стартового значения u₀ = V_k(P, 1)",
        || match pick_start(&n, &k, cfg.fast_path) {
            StartChoice::Found { p, fast } => {
                picked = Some((p, fast));
                Step::Pass
            }
            StartChoice::Factor(g) => Step::Stop(Verdict::NotPrime(format!(
                "НОД(N, {g}) = {g} > 1 при подборе P: N составное"
            ))),
            StartChoice::NotFound(_) => Step::Pass,
        },
    ) {
        return Ok((pipe.finish(v), None));
    }
    let Some((p, fast)) = picked else {
        return Err(EngineError::Invalid(format!(
            "не удалось подобрать стартовое значение: среди первых {} значений P нет пары \
             с ((P−2)/N) = +1 и ((P+2)/N) = −1",
            MAX_P_ATTEMPTS
        )));
    };

    let u0 = ladder_value(&n, &k, p)?;
    pipe.note(format!(
        "старт LLR: P = {p}{}, u₀ = V_{k}(P, 1) = {}",
        if fast { " (быстрый путь)" } else { "" },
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
        eprintln!("предупреждение: {w}");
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
    let value = driver.to_integer(&u);
    let millis = started.elapsed().as_secs_f64() * 1e3;
    pipe.push(Stage {
        name: format!(
            "тест LLR: n − 2 = {iterations} шагов u = u² − 2, движок {}",
            cfg.run.engine.name()
        ),
        millis,
        result: format!(
            "u₀ = V_{k}({p}, 1){}",
            if resume.point.is_some() {
                ", продолжено с контрольной точки"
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
            "тест LLR: после {} шагов u ≡ 0 (mod N), простота доказана",
            iterations
        ))
    } else {
        Verdict::NotPrime(format!("тест LLR: после {} шагов u ≢ 0 (mod N)", iterations))
    };
    Ok((pipe.finish(verdict), Some(report)))
}

/// N = k·2^n − 1.
pub fn modulus(form: &SpecialForm) -> Integer {
    Integer::from(&form.k << form.exponent) - 1u32
}

/// Краткая запись длинного числа: первые и последние 8 цифр.
pub fn shorten(x: &Integer) -> String {
    let s = x.to_string();
    if s.len() <= 24 {
        s
    } else {
        format!("{}…{}", &s[..8], &s[s.len() - 8..])
    }
}

/// Выбор стартового значения.
pub enum StartChoice {
    Found {
        p: u64,
        fast: bool,
    },
    /// НОД(N, P² − 4) > 1 — найден делитель.
    Factor(u64),
    NotFound(u64),
}

/// Универсальный подбор P: ((P−2)/N) = +1 и ((P+2)/N) = −1, P = 3, 4, 5, …
///
/// Быстрый путь P = 4 (k не кратно 3): нужны (2/N) = +1 и (6/N) = −1.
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

/// u₀ = V_k(P, 1) mod N.
pub fn ladder_value(n: &Integer, k: &Integer, p: u64) -> EngineResult<Integer> {
    let mut engine = GmpEngine::new(n, RunConfig::default().ring());
    ladder(&mut engine, k, p as u32)
}

/// Лестница удвоений V_k(P, 1): пара (V_m, V_{m+1}),
/// V_{2m} = V_m² − 2, V_{2m+1} = V_m·V_{m+1} − P.
///
/// Функция обобщена над [`ModEngine`]: используются только `square_sub`
/// и `mul_sub`, поэтому её может исполнить любой движок, включая GPU.
pub fn ladder(engine: &mut dyn ModEngine<State = Integer>, k: &Integer, p: u32) -> EngineResult<Integer> {
    let bits = k.significant_bits() as i64;
    if bits == 0 {
        return Ok(engine.init(&Integer::from(2))?);
    }
    let mut vk = engine.init(&Integer::from(p))?;
    let mut vk1 = engine.init(&Integer::from(Integer::from(p) * p - 2u32))?;
    for i in (0..bits - 1).rev() {
        if k.get_bit(i as u32) {
            // (V_{2m+1}, V_{2m+2}): сначала считаем V_{2m+2} от старого V_{m+1},
            // затем V_{2m+1} = V_m·V_{m+1} − P.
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
