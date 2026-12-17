use super::lucas::{self, LucasKind, LucasResult, ParamMethod, ParamSearch};
use super::miller_rabin::MillerRabin;
use super::{bases, trial, Outcome, Pipeline, Step, Verdict};
use crate::arith::{ModRing, RingConfig};
use crate::progress::{self, Progress};
use rug::Integer;

#[derive(Clone, Debug)]
pub struct BpswConfig {
    pub mr_base: Integer,
    pub lucas: LucasKind,
    pub params: ParamMethod,
    pub strengthen: bool,
    pub extra_rounds: usize,
    pub seed: u64,
    pub threads: usize,
    pub trial_limit: u32,
    pub ring: RingConfig,
}

/// Below 2^64 there are no BPSW counterexamples (exhaustive search by
/// Feitsma/Gilchrist).
const VERIFIED_BITS: u32 = 64;

/// Runs BPSW. `progress` draws a stage bar when `Some`.
pub fn check(n: &Integer, cfg: &BpswConfig, progress: Option<&mut Progress>) -> Outcome {
    let mut p = Pipeline::new();
    p.stage("prechecks");
    p.stage(format!("Miller-Rabin, base {}", cfg.mr_base));
    p.stage("perfect square check");
    p.stage("Lucas parameters");
    p.stage(format!(
        "Lucas test: {}{}",
        kind_name(cfg.lucas),
        if cfg.strengthen { " + extra checks" } else { "" }
    ));
    if cfg.extra_rounds > 0 {
        p.stage(format!("Miller-Rabin, {} random bases", cfg.extra_rounds));
    }

    let progress = progress.as_deref();
    p.show_progress(progress, "BPSW");

    if let Some(v) = p.run_next(|| trial::prechecks_with(n, cfg.trial_limit, progress)) {
        return p.finish(v);
    }

    let mut ring = ModRing::new(n, cfg.ring);
    p.note(format!("modular reduction: {}", ring.reduction()));
    let mut mr = MillerRabin::new(ring.clone());

    let base = &cfg.mr_base;
    if let Some(v) = p.run_next(|| {
        let work = progress::work(progress, "squarings", mr.cost());
        if mr.passes_with(base, &work) {
            Step::Pass
        } else {
            Step::Stop(Verdict::NotPrime(format!(
                "base {base} is a witness of compositeness"
            )))
        }
    }) {
        return p.finish(v);
    }

    if let Some(v) = p.run_next(|| {
        if n.is_perfect_square() {
            Step::Stop(Verdict::NotPrime("n is a perfect square".into()))
        } else {
            Step::Pass
        }
    }) {
        return p.finish(v);
    }

    let mut chosen = None;
    if let Some(v) = p.run_next(|| {
        let search = match cfg.lucas {
            LucasKind::ExtraStrong => lucas::baillie(n),
            _ => lucas::selfridge(n, cfg.params == ParamMethod::SelfridgeStar),
        };
        match search {
            ParamSearch::Found(lp) => {
                chosen = Some(lp);
                Step::Pass
            }
            ParamSearch::Factor(g) => Step::Stop(Verdict::NotPrime(format!("gcd(n, {g}) > 1"))),
            ParamSearch::Square => Step::Stop(Verdict::NotPrime("n is a perfect square".into())),
        }
    }) {
        return p.finish(v);
    }
    let params = chosen.expect("parameter search either found parameters or stopped");
    p.note(format!(
        "Lucas parameters: P = {}, Q = {}, D = {}",
        params.p, params.q, params.d
    ));

    if let Some(v) = p.run_next(|| {
        let work = progress::work(progress, "Lucas chain", lucas::cost(n));
        match lucas::test_with(&mut ring, params, cfg.lucas, cfg.strengthen, &work) {
            LucasResult::Pass => Step::Pass,
            LucasResult::Fail => Step::Stop(Verdict::NotPrime("Lucas test failed".into())),
            LucasResult::StrengthenFail(why) => {
                Step::Stop(Verdict::NotPrime(format!("not satisfied: {why}")))
            }
        }
    }) {
        return p.finish(v);
    }

    if cfg.extra_rounds > 0 {
        let extra = bases::random(n, cfg.extra_rounds, cfg.seed);
        p.note(format!("random base seed: {}", cfg.seed));
        let work = progress::work(progress, "squarings", extra.len() as u64 * mr.cost());
        if let Some(v) = p.run_next(|| match mr.find_witness_with(&extra, cfg.threads, &work) {
            Some(w) => Step::Stop(Verdict::NotPrime(format!(
                "base {w} is a witness of compositeness"
            ))),
            None => Step::Pass,
        }) {
            return p.finish(v);
        }
    }

    let verdict = if n.significant_bits() <= VERIFIED_BITS {
        Verdict::Prime("BPSW is verified exhaustively for n < 2^64".into())
    } else {
        Verdict::ProbablePrime("BPSW passed; no counterexamples are known".into())
    };
    p.finish(verdict)
}

pub fn kind_name(kind: LucasKind) -> &'static str {
    match kind {
        LucasKind::Standard => "standard",
        LucasKind::Strong => "strong",
        LucasKind::ExtraStrong => "extra-strong",
    }
}
