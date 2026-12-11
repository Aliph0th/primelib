pub mod bases;
pub mod bpsw;
pub mod llr;
pub mod lucas;
pub mod lucas_lehmer;
pub mod miller_rabin;
pub mod proth;
pub mod special;
pub mod trial;

use serde::Serialize;
use std::time::Instant;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "reason", rename_all = "snake_case")]
pub enum Verdict {
    Prime(String),
    ProbablePrime(String),
    NotPrime(String),
}

impl Verdict {
    pub fn is_prime_like(&self) -> bool {
        !matches!(self, Verdict::NotPrime(_))
    }

    pub fn label(&self) -> &'static str {
        match self {
            Verdict::Prime(_) => "ПРОСТОЕ",
            Verdict::ProbablePrime(_) => "ВЕРОЯТНО ПРОСТОЕ",
            Verdict::NotPrime(_) => "НЕ ПРОСТОЕ",
        }
    }

    pub fn token(&self) -> &'static str {
        match self {
            Verdict::Prime(_) => "prime",
            Verdict::ProbablePrime(_) => "probable_prime",
            Verdict::NotPrime(_) => "not_prime",
        }
    }

    pub fn reason(&self) -> &str {
        match self {
            Verdict::Prime(r) | Verdict::ProbablePrime(r) | Verdict::NotPrime(r) => r,
        }
    }
}

/// Результат одного этапа: либо продолжаем, либо ответ уже известен.
pub enum Step {
    Pass,
    Stop(Verdict),
}

#[derive(Clone, Debug, Serialize)]
pub struct Stage {
    pub name: String,
    pub millis: f64,
    pub result: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Outcome {
    pub verdict: Verdict,
    pub stages: Vec<Stage>,
    pub notes: Vec<String>,
}

/// Последовательность этапов с замером времени каждого.
#[derive(Default)]
pub struct Pipeline {
    stages: Vec<Stage>,
    notes: Vec<String>,
}

impl Pipeline {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn note(&mut self, text: impl Into<String>) {
        self.notes.push(text.into());
    }

    pub fn stages(&self) -> &[Stage] {
        &self.stages
    }

    pub fn push(&mut self, stage: Stage) {
        self.stages.push(stage);
    }

    pub fn run(&mut self, name: impl Into<String>, f: impl FnOnce() -> Step) -> Option<Verdict> {
        let start = Instant::now();
        let step = f();
        let millis = start.elapsed().as_secs_f64() * 1e3;
        let (result, verdict) = match step {
            Step::Pass => ("пройден".to_string(), None),
            Step::Stop(v) => (v.label().to_lowercase(), Some(v)),
        };
        self.stages.push(Stage {
            name: name.into(),
            millis,
            result,
        });
        verdict
    }

    pub fn finish(self, verdict: Verdict) -> Outcome {
        Outcome {
            verdict,
            stages: self.stages,
            notes: self.notes,
        }
    }
}
