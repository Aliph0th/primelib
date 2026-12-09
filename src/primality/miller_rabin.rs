use super::{bases, trial, Outcome, Pipeline, Step, Verdict};
use crate::arith::{ModRing, RingConfig};
use rayon::prelude::*;
use rug::Integer;

/// Сильный тест для фиксированного n: n − 1 = 2^s · d, d нечётно.
#[derive(Clone, Debug)]
pub struct MillerRabin {
    ring: ModRing,
    n_minus_1: Integer,
    d: Integer,
    s: u32,
}

impl MillerRabin {
    /// n нечётно и больше 3.
    pub fn new(ring: ModRing) -> Self {
        let n_minus_1 = Integer::from(ring.modulus() - 1u32);
        let s = n_minus_1.find_one(0).expect("n > 1");
        let d = Integer::from(&n_minus_1 >> s);
        Self {
            ring,
            n_minus_1,
            d,
            s,
        }
    }

    /// true — n сильное вероятно простое по основанию `base`.
    pub fn passes(&mut self, base: &Integer) -> bool {
        let mut a = base.clone();
        self.ring.reduce(&mut a);
        if a <= 1 || a == self.n_minus_1 {
            return true;
        }
        let mut x = self.ring.pow(&a, &self.d);
        if x == 1 || x == self.n_minus_1 {
            return true;
        }
        for _ in 1..self.s {
            self.ring.sqr(&mut x);
            if x == self.n_minus_1 {
                return true;
            }
            if x == 1 {
                return false;
            }
        }
        false
    }

    /// Проверяет все основания (параллельно), возвращает свидетеля составности.
    pub fn find_witness(&self, bases: &[Integer], threads: usize) -> Option<Integer> {
        if threads == 1 || bases.len() < 2 {
            let mut mr = self.clone();
            return bases.iter().find(|b| !mr.passes(b)).cloned();
        }
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .expect("пул потоков");
        pool.install(|| {
            bases
                .par_iter()
                .map_init(|| self.clone(), |mr, b| (!mr.passes(b)).then(|| b.clone()))
                .find_any(Option::is_some)
                .flatten()
        })
    }
}

#[derive(Clone, Debug)]
pub struct MrConfig {
    pub explicit_bases: Vec<Integer>,
    pub prime_bases: usize,
    pub rounds: Option<usize>,
    pub auto_deterministic: bool,
    pub seed: u64,
    pub threads: usize,
    pub trial_limit: u32,
    pub ring: RingConfig,
}

pub const DEFAULT_ROUNDS: usize = 20;

pub fn check(n: &Integer, cfg: &MrConfig) -> Outcome {
    let mut p = Pipeline::new();
    if let Some(v) = p.run("предварительные проверки", || {
        trial::prechecks(n, cfg.trial_limit)
    }) {
        return p.finish(v);
    }

    let user_choice = !cfg.explicit_bases.is_empty() || cfg.prime_bases > 0 || cfg.rounds.is_some();
    let deterministic = (!user_choice && cfg.auto_deterministic)
        .then(|| bases::deterministic(n))
        .flatten();
    let proven = deterministic.is_some();

    let (list, random_count) = match deterministic {
        Some(list) => (list, 0),
        None => {
            let mut list = cfg.explicit_bases.clone();
            list.extend(bases::first_primes(cfg.prime_bases));
            let random_count = cfg
                .rounds
                .unwrap_or(if list.is_empty() { DEFAULT_ROUNDS } else { 0 });
            list.extend(bases::random(n, random_count, cfg.seed));
            (list, random_count)
        }
    };

    let mr = MillerRabin::new(ModRing::new(n, cfg.ring));
    p.note(format!("сокращение по модулю: {}", mr.ring.reduction()));
    if random_count > 0 {
        p.note(format!("seed случайных оснований: {}", cfg.seed));
    }

    let name = if proven {
        format!("Миллер–Рабин, детерминированный набор, оснований: {}", list.len())
    } else {
        format!(
            "Миллер–Рабин, оснований: {} (из них случайных: {random_count})",
            list.len()
        )
    };
    if let Some(v) = p.run(name, || match mr.find_witness(&list, cfg.threads) {
        Some(w) => Step::Stop(Verdict::NotPrime(format!(
            "основание {w} — свидетель составности"
        ))),
        None => Step::Pass,
    }) {
        return p.finish(v);
    }

    let verdict = if proven {
        Verdict::Prime("n меньше границы, для которой набор оснований проверен полностью".into())
    } else {
        Verdict::ProbablePrime(format!(
            "оснований пройдено: {}; вероятность ошибки по случайным ≤ 4^−{random_count}",
            list.len()
        ))
    };
    p.finish(verdict)
}
