//! Verdicts, report stages and the timed pipeline.

pub mod bases;
pub mod bpsw;
pub mod llr;
pub mod lucas;
pub mod lucas_lehmer;
pub mod miller_rabin;
pub mod proth;
pub mod special;
pub mod trial;

use crate::progress::{Progress, StageLine};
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
            Verdict::Prime(_) => "PRIME",
            Verdict::ProbablePrime(_) => "PROBABLE PRIME",
            Verdict::NotPrime(_) => "COMPOSITE",
        }
    }

    pub fn token(&self) -> &'static str {
        match self {
            Verdict::Prime(_) => "prime",
            Verdict::ProbablePrime(_) => "probable_prime",
            Verdict::NotPrime(_) => "not_prime",
        }
    }

    /// Short word used in stage results.
    pub fn short(&self) -> &'static str {
        match self {
            Verdict::Prime(_) => "prime",
            Verdict::ProbablePrime(_) => "probable prime",
            Verdict::NotPrime(_) => "composite",
        }
    }

    pub fn reason(&self) -> &str {
        match self {
            Verdict::Prime(r) | Verdict::ProbablePrime(r) | Verdict::NotPrime(r) => r,
        }
    }
}

/// Result of one stage: either continue or the answer is already known.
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

/// A sequence of stages with each one timed.
///
/// Stages are declared up front (`stage(name)`), then executed one by one
/// through `run_next`. Declaring them in advance lets the special tests
/// build a progress bar with the right number of segments.
#[derive(Default)]
pub struct Pipeline {
    plan: Vec<String>,
    next: usize,
    entered: bool,
    stages: Vec<Stage>,
    notes: Vec<String>,
    line: Option<StageLine>,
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

    /// Records a stage measured by the caller. If it was opened with
    /// [`Pipeline::enter_next`], this also closes it on the stage line.
    pub fn push(&mut self, stage: Stage) {
        if self.entered {
            self.entered = false;
            if let Some(line) = self.line.as_mut() {
                line.end(self.next, &stage.result, stage.millis);
            }
            self.next += 1;
        }
        self.stages.push(stage);
    }

    /// Shows the plan on a stage line. Call after all stages are declared.
    pub fn show_progress(&mut self, progress: Option<&Progress>, prefix: impl Into<String>) {
        self.line = progress.map(|p| p.stage_line(prefix, self.plan.len()));
    }

    /// Marks the next planned stage as running when its body is not a
    /// closure (long loops timed by the caller); close it with `push`.
    pub fn enter_next(&mut self) {
        let name = self.next_name();
        if let Some(line) = self.line.as_mut() {
            line.begin(self.next, &name);
        }
        self.entered = true;
    }

    /// Extra detail for the running stage on the stage line.
    pub fn detail(&mut self, text: &str) {
        if let Some(line) = self.line.as_mut() {
            line.detail(text);
        }
    }

    fn next_name(&self) -> String {
        self.plan
            .get(self.next)
            .cloned()
            .unwrap_or_else(|| "stage".to_string())
    }

    /// Declares a stage in the plan.
    pub fn stage(&mut self, name: impl Into<String>) {
        self.plan.push(name.into());
    }

    /// Names of all planned stages.
    pub fn plan(&self) -> &[String] {
        &self.plan
    }

    /// Runs the next planned stage, timing it.
    pub fn run_next(&mut self, f: impl FnOnce() -> Step) -> Option<Verdict> {
        let name = self.next_name();
        if let Some(line) = self.line.as_mut() {
            line.begin(self.next, &name);
        }
        let start = Instant::now();
        let step = f();
        let millis = start.elapsed().as_secs_f64() * 1e3;
        let (result, verdict) = match step {
            Step::Pass => ("passed".to_string(), None),
            Step::Stop(v) => (v.short().to_string(), Some(v)),
        };
        if let Some(line) = self.line.as_mut() {
            line.end(self.next, &result, millis);
        }
        self.next += 1;
        self.stages.push(Stage { name, millis, result });
        verdict
    }

    /// Runs a single named stage outside the plan (for the special tests'
    /// main body, whose label carries the engine name).
    pub fn run_named(&mut self, name: impl Into<String>, f: impl FnOnce() -> Step) -> Option<Verdict> {
        let start = Instant::now();
        let step = f();
        let millis = start.elapsed().as_secs_f64() * 1e3;
        let (result, verdict) = match step {
            Step::Pass => ("passed".to_string(), None),
            Step::Stop(v) => (v.short().to_string(), Some(v)),
        };
        self.stages.push(Stage {
            name: name.into(),
            millis,
            result,
        });
        verdict
    }

    pub fn finish(mut self, verdict: Verdict) -> Outcome {
        if let Some(line) = self.line.as_mut() {
            line.finish(verdict.short());
        }
        Outcome {
            verdict,
            stages: self.stages,
            notes: self.notes,
        }
    }
}
