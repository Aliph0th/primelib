//! Тест Прота для чисел N = k·2^n + 1 (k нечётное, k < 2^n).
//!
//! Теорема Прота: если для какого-то a выполнено
//! a^((N−1)/2) ≡ −1 (mod N), то N простое.
//!
//! Показатель равен k·2^(n−1): сначала a^k скользящим окном, затем n − 1
//! возведений в квадрат пачками через [`ModEngine::square_sub_many`].

use super::lucas_lehmer::is_prime_u64;
use super::special::SpecialForm;
use super::{trial, Outcome, Pipeline, Stage, Verdict};
use crate::arith::jacobi;
use crate::engine::{resume_from, Driver, EngineResult, GmpEngine, ModEngine, RunConfig};
use rug::Integer;

/// Сколько оснований пробовать, прежде чем сдаться (по умолчанию).
pub const DEFAULT_MAX_BASES: usize = 50;

/// Имя вида для контрольных точек.
pub const FORM: &str = "proth";

#[derive(Clone, Debug)]
pub struct ProthConfig {
    pub run: RunConfig,
    /// Лимит попыток подобрать основание a.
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

/// Итог теста Прота.
#[derive(Clone, Debug)]
pub struct ProthReport {
    /// Найденное основание.
    pub base: u64,
}

/// Тест Прота. `form` — вид числа из [`super::special::detect_form`].
pub fn check(form: &SpecialForm, cfg: &ProthConfig) -> EngineResult<(Outcome, Option<ProthReport>)> {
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
            "k = {k} ≥ 2^{exp}: это вне области теоремы Прота, ответ будет не доказательством"
        ));
    }
    if n.is_perfect_square() {
        return Ok((pipe.finish(Verdict::NotPrime("N — полный квадрат".into())), None));
    }

    // Перебираем основания: если для a выполнено r ≡ 1, критерий
    // неинформативен, и берём следующее a (до --max-bases).
    let minus_one = Integer::from(&n - 1u32);
    let start = std::time::Instant::now();
    let mut used = Vec::new();
    let mut tried = 0usize;
    let mut a = 3u64;
    let mut final_value = None;
    while tried < cfg.max_bases {
        if !is_prime_u64(a) {
            a += 2;
            continue;
        }
        // a ≡ ±1 (mod N) и a ≥ N считаются тривиально и ничего не доказывают.
        if Integer::from(a) >= n || Integer::from(a) % &n == 1u32 || Integer::from(a + 1) == n {
            a += 2;
            continue;
        }
        match jacobi(a as i64, &n) {
            0 => {
                return Ok((
                    pipe.finish(Verdict::NotPrime(format!(
                        "символ Якоби ({a}/N) = 0, то есть N делится на {a}"
                    ))),
                    None,
                ))
            }
            -1 => {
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
    let millis = start.elapsed().as_secs_f64() * 1e3;
    pipe.push(Stage {
        name: format!(
            "критерий Прота: основания {}, показатель {k}·2^{}, движок {}",
            used.iter().map(u64::to_string).collect::<Vec<_>>().join(", "),
            exp.saturating_sub(1),
            cfg.run.engine.name()
        ),
        millis,
        result: match &final_value {
            Some((_, _, true)) => "возведение в степень, продолжено с контрольной точки".to_string(),
            Some(_) => "возведение в степень".to_string(),
            None => "все основания дали r ≡ 1".to_string(),
        },
    });
    if used.is_empty() {
        return Ok((
            pipe.finish(Verdict::ProbablePrime(format!(
                "ни одно из {0} проверенных простых оснований не дало (a/N) = −1 \
                 (N не полный квадрат), критерий Прота применить не удалось",
                cfg.max_bases
            ))),
            None,
        ));
    }
    pipe.note(format!("основания с (a/N) = −1: {used:?}"));

    let Some((base, value, _resumed)) = final_value else {
        return Ok((
            pipe.finish(Verdict::ProbablePrime(format!(
                "для всех испробованных оснований {used:?} выполнено r ≡ 1: \
                 критерий Прота не информативен (попыток: {})",
                cfg.max_bases
            ))),
            None,
        ));
    };

    let verdict = if value == minus_one && form.provable {
        Verdict::Prime(format!(
            "теорема Прота: {base}^((N−1)/2) ≡ −1 (mod N) при k < 2^{exp}"
        ))
    } else if value == minus_one {
        Verdict::ProbablePrime(format!(
            "критерий Эйлера для a = {base} выполнен, но k = {k} ≥ 2^{exp}: \
             теорема Прота здесь не применима, доказательства нет"
        ))
    } else if value == 1 {
        Verdict::ProbablePrime(format!("{base}^((N−1)/2) ≡ 1 (mod N): основание неинформативно"))
    } else {
        Verdict::NotPrime(format!(
            "{base}^((N−1)/2) ≢ −1 (mod N): критерий Прота нарушен, N составное"
        ))
    };
    let report = Some(ProthReport { base });
    Ok((pipe.finish(verdict), report))
}

/// N = k·2^n + 1.
pub fn modulus(form: &SpecialForm) -> Integer {
    Integer::from(&form.k << form.exponent) + 1u32
}

/// Вычисляет a^((N−1)/2) = (a^k)^(2^(n−1)) mod N.
/// Возвращает значение и признак продолжения с контрольной точки.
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
        eprintln!("предупреждение: {w}");
    }
    let mut engine = GmpEngine::new(n, run.ring());
    let mut value = engine.init(&Integer::from(base))?;
    let resumed = resume.point.is_some();
    if let Some(p) = &resume.point {
        value = engine.init(&p.state)?;
    }
    let mut done = resume.done();
    // Продолжение среди шагов a^k не поддерживается: такие шаги редки
    // (log₂ k), поэтому начинаем возведение в степень заново.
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
        format!("Прот, k = {k}, n = {exp}"),
        FORM,
        params,
        total,
        done + k_steps,
    );
    driver.advance(&mut value, 0, squares)?;
    Ok((driver.to_integer(&value), resumed))
}

/// `value = a^k mod N` скользящим окном над `engine`.
fn pow_k(engine: &mut GmpEngine, value: &mut Integer, k: &Integer) {
    if k.significant_bits() <= 1 {
        return;
    }
    // Таблица нечётных степеней: a, a³, a⁵, …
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
