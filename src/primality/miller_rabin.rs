use super::{bases, trial, Outcome, Pipeline, Step, Verdict};
use crate::arith::{ModRing, RingConfig};
use crate::progress::Progress;
use rayon::prelude::*;
use rug::Integer;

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

    /// Checks all bases (in parallel) and returns a witness of compositeness.
    pub fn find_witness(&self, bases: &[Integer], threads: usize) -> Option<Integer> {
        if threads == 1 || bases.len() < 2 {
            let mut mr = self.clone();
            return bases.iter().find(|b| !mr.passes(b)).cloned();
        }
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .expect("thread pool");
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

/// Runs the Miller-Rabin test. `progress` draws a stage bar when `Some`.
pub fn check(n: &Integer, cfg: &MrConfig, progress: Option<&mut Progress>) -> Outcome {
    let mut p = Pipeline::new();
    p.stage("prechecks");
    p.stage("strong test");

    let mut bar = progress;
    if let Some(bar) = bar.as_mut() {
        bar.stages("Miller-Rabin", 2);
    }

    if let Some(v) = p.run_next(|| trial::prechecks(n, cfg.trial_limit)) {
        if let Some(bar) = bar.as_mut() {
            bar.finish_with("prechecks - composite");
        }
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
    if let Some(bar) = bar.as_mut() {
        bar.set_prefix(format!("Miller-Rabin, {} bases", list.len()));
    }

    let label = if proven {
        format!("Miller-Rabin, deterministic set of {} bases", list.len())
    } else {
        format!(
            "Miller-Rabin, {} bases (of which {random_count} random)",
            list.len()
        )
    };
    if let Some(v) = p.run_next(|| match mr.find_witness(&list, cfg.threads) {
        Some(w) => Step::Stop(Verdict::NotPrime(format!(
            "base {w} is a witness of compositeness"
        ))),
        None => Step::Pass,
    }) {
        if let Some(bar) = bar.as_mut() {
            bar.finish_with("strong test - composite");
        }
        return p.finish(v);
    }
    if let Some(bar) = bar.as_mut() {
        bar.set_prefix(label);
        bar.finish_with("strong test - passed");
    }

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
