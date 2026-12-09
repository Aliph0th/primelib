use super::lucas::{self, LucasKind, LucasResult, ParamMethod, ParamSearch};
use super::miller_rabin::MillerRabin;
use super::{bases, trial, Outcome, Pipeline, Step, Verdict};
use crate::arith::{ModRing, RingConfig};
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

/// Ниже 2^64 контрпримеров к BPSW нет (полный перебор Feitsma/Gilchrist).
const VERIFIED_BITS: u32 = 64;

pub fn check(n: &Integer, cfg: &BpswConfig) -> Outcome {
    let mut p = Pipeline::new();
    if let Some(v) = p.run("предварительные проверки", || {
        trial::prechecks(n, cfg.trial_limit)
    }) {
        return p.finish(v);
    }

    let mut ring = ModRing::new(n, cfg.ring);
    p.note(format!("сокращение по модулю: {}", ring.reduction()));
    let mut mr = MillerRabin::new(ring.clone());

    let base = &cfg.mr_base;
    if let Some(v) = p.run(
        format!("Миллер–Рабин, основание {base}"),
        || {
            if mr.passes(base) {
                Step::Pass
            } else {
                Step::Stop(Verdict::NotPrime(format!(
                    "основание {base} — свидетель составности"
                )))
            }
        },
    ) {
        return p.finish(v);
    }

    if let Some(v) = p.run("проверка на полный квадрат", || {
        if n.is_perfect_square() {
            Step::Stop(Verdict::NotPrime("n — полный квадрат".into()))
        } else {
            Step::Pass
        }
    }) {
        return p.finish(v);
    }

    let search = match cfg.lucas {
        LucasKind::ExtraStrong => lucas::baillie(n),
        _ => lucas::selfridge(n, cfg.params == ParamMethod::SelfridgeStar),
    };
    let params = match search {
        ParamSearch::Found(lp) => lp,
        ParamSearch::Factor(g) => return p.finish(Verdict::NotPrime(format!("НОД(n, {g}) > 1"))),
        ParamSearch::Square => return p.finish(Verdict::NotPrime("n — полный квадрат".into())),
    };
    p.note(format!(
        "параметры Лукаса: P = {}, Q = {}, D = {}",
        params.p, params.q, params.d
    ));

    let name = format!(
        "тест Лукаса: {}{}",
        kind_name(cfg.lucas),
        if cfg.strengthen {
            " + доп. проверки"
        } else {
            ""
        }
    );
    if let Some(v) = p.run(name, || {
        match lucas::test(&mut ring, params, cfg.lucas, cfg.strengthen) {
            LucasResult::Pass => Step::Pass,
            LucasResult::Fail => Step::Stop(Verdict::NotPrime("тест Лукаса не пройден".into())),
            LucasResult::StrengthenFail(why) => Step::Stop(Verdict::NotPrime(format!("не выполнено: {why}"))),
        }
    }) {
        return p.finish(v);
    }

    if cfg.extra_rounds > 0 {
        let extra = bases::random(n, cfg.extra_rounds, cfg.seed);
        p.note(format!("seed случайных оснований: {}", cfg.seed));
        if let Some(v) = p.run(
            format!("Миллер–Рабин, случайных оснований: {}", extra.len()),
            || match mr.find_witness(&extra, cfg.threads) {
                Some(w) => Step::Stop(Verdict::NotPrime(format!(
                    "основание {w} — свидетель составности"
                ))),
                None => Step::Pass,
            },
        ) {
            return p.finish(v);
        }
    }

    let verdict = if n.significant_bits() <= VERIFIED_BITS {
        Verdict::Prime("BPSW полностью проверен для n < 2^64".into())
    } else {
        Verdict::ProbablePrime("пройден BPSW; известных контрпримеров нет".into())
    };
    p.finish(verdict)
}

pub fn kind_name(kind: LucasKind) -> &'static str {
    match kind {
        LucasKind::Standard => "обычный",
        LucasKind::Strong => "сильный",
        LucasKind::ExtraStrong => "экстра-сильный",
    }
}
