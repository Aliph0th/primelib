use super::{bases, trial, Outcome, Pipeline, Step, Verdict};
use crate::arith::{ModRing, RingConfig};
use crate::progress::{self, Progress, Work};
use rayon::prelude::*;
use rug::Integer;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Strong test for a fixed n: n − 1 = 2^s · d, with d odd.
#[derive(Clone, Debug)]
pub struct MillerRabin {
    ring: ModRing,
    n_minus_1: Integer,
    d: Integer,
    s: u32,
}

impl MillerRabin {
    /// n is odd and greater than 3.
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

    pub fn reduction(&self) -> &crate::arith::Reduction {
        self.ring.reduction()
    }

    /// true — n is a strong probable prime to `base`.
    pub fn passes(&mut self, base: &Integer) -> bool {
        self.passes_with(base, &Work::none())
    }

    /// Work units of one base: exponent bits of a^d plus the s − 1 squarings.
    pub fn cost(&self) -> u64 {
        self.d.significant_bits() as u64 + u64::from(self.s)
    }

    /// [`MillerRabin::passes`] advancing `work` by exactly [`MillerRabin::cost`].
    pub fn passes_with(&mut self, base: &Integer, work: &Work) -> bool {
        let mut spent = 0u64;
        let result = self.strong_round(base, work, &mut spent);
        work.inc(self.cost().saturating_sub(spent));
        result
    }

    fn strong_round(&mut self, base: &Integer, work: &Work, spent: &mut u64) -> bool {
        let mut a = base.clone();
        self.ring.reduce(&mut a);
        if a <= 1 || a == self.n_minus_1 {
            return true;
        }
        let mut pending = 0u64;
        let mut x = self.ring.pow_with(&a, &self.d, &mut |k| {
            pending += k;
            if pending >= WORK_FLUSH {
                work.inc(pending);
                *spent += pending;
                pending = 0;
            }
        });
        work.inc(pending);
        *spent += pending;
        if x == 1 || x == self.n_minus_1 {
            return true;
        }
        for _ in 1..self.s {
            self.ring.sqr(&mut x);
            work.inc(1);
            *spent += 1;
            if x == self.n_minus_1 {
                return true;
            }
            if x == 1 {
                return false;
            }
        }
        false
    }

    /// Checks all bases (in parallel) and returns a witness of compositeness.
    pub fn find_witness(&self, bases: &[Integer], threads: usize) -> Option<Integer> {
        self.find_witness_with(bases, threads, &Work::none())
    }

    /// [`MillerRabin::find_witness`] with a work bar of `bases.len() · cost()` units.
    pub fn find_witness_with(&self, bases: &[Integer], threads: usize, work: &Work) -> Option<Integer> {
        let done = AtomicUsize::new(0);
        let total = bases.len();
        let report = |work: &Work| {
            let d = done.fetch_add(1, Ordering::Relaxed) + 1;
            work.set_message(format!("bases {d}/{total}"));
        };
        work.set_message(format!("bases 0/{total}"));
        if threads == 1 || bases.len() < 2 {
            let mut mr = self.clone();
            return bases
                .iter()
                .find(|b| {
                    let failed = !mr.passes_with(b, work);
                    report(work);
                    failed
                })
                .cloned();
        }
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .expect("thread pool");
        pool.install(|| {
            bases
                .par_iter()
                .map_init(
                    || self.clone(),
                    |mr, b| {
                        let failed = !mr.passes_with(b, work);
                        report(work);
                        failed.then(|| b.clone())
                    },
                )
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

/// Squarings accumulated before the shared counter is touched.
const WORK_FLUSH: u64 = 64;

/// Runs the Miller-Rabin test. `progress` draws a stage bar when `Some`.
pub fn check(n: &Integer, cfg: &MrConfig, progress: Option<&mut Progress>) -> Outcome {
    let mut p = Pipeline::new();
    p.stage("prechecks");
    p.stage("strong test");

    let progress = progress.as_deref();
    p.show_progress(progress, "Miller-Rabin");

    if let Some(v) = p.run_next(|| trial::prechecks_with(n, cfg.trial_limit, progress)) {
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
    p.note(format!("modular reduction: {}", mr.reduction()));
    if random_count > 0 {
        p.note(format!("random base seed: {}", cfg.seed));
    }
    let work = progress::work(progress, "squarings", list.len() as u64 * mr.cost());
    if let Some(v) = p.run_next(|| match mr.find_witness_with(&list, cfg.threads, &work) {
        Some(w) => Step::Stop(Verdict::NotPrime(format!(
            "base {w} is a witness of compositeness"
        ))),
        None => Step::Pass,
    }) {
        drop(work);
        return p.finish(v);
    }
    drop(work);

    let verdict = if proven {
        Verdict::Prime("n is below the bound where this base set is exhaustive".into())
    } else {
        Verdict::ProbablePrime(format!(
            "{} bases passed; the error probability over the random ones is at most 4^-{random_count}",
            list.len()
        ))
    };
    p.finish(verdict)
}
