//! Swappable modular arithmetic engine.
//!
//! The Lucas-Lehmer, Proth and LLR tests are long sequences of identical
//! steps "square, subtract a small constant, reduce modulo N". That step is
//! what specialized engines speed up (gwnum over FFI, GPU), so the tests
//! never keep [`rug::Integer`] inside the loop: they go through the
//! [`ModEngine`] trait, and `--engine` picks the implementation.
//!
//! Only one engine works today: [`GmpEngine`] on top of
//! [`crate::arith::ModRing`] with all of its reduction modes. The `gwnum`
//! and `gpu` modules are stubs behind cargo features that are off by default.
//!
//! [`ModEngine::square_sub_many`] exists as a batched call because a GPU
//! engine must run many iterations without returning data to the host after
//! each one; host/device traffic is the bottleneck.

mod gmp;
#[cfg(feature = "gpu")]
pub mod gpu;
#[cfg(feature = "gwnum")]
pub mod gwnum;

pub use gmp::GmpEngine;

use crate::arith::{PowMethod, ReductionMode, RingConfig};
use crate::progress::Progress;
use rug::Integer;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Typed engine error. Tests do not swallow such errors: they propagate them
/// and produce no verdict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineError {
    /// Could not allocate memory for the state.
    OutOfMemory(String),
    /// The engine or the device is unavailable.
    Unavailable(String),
    /// The round-off bound was exceeded: a larger FFT is needed.
    Roundoff(String),
    /// The engine is not implemented, not built, or does not support the operation.
    NotSupported(String),
    /// Invalid test parameters (for example, an exponent out of range).
    Invalid(String),
    /// The engine failed to converge or reached an inconsistent state.
    Internal(String),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EngineError::OutOfMemory(m) => write!(f, "out of memory: {m}"),
            EngineError::Unavailable(m) => write!(f, "engine unavailable: {m}"),
            EngineError::Roundoff(m) => write!(f, "round-off error exceeded: {m}; a larger FFT is needed"),
            EngineError::NotSupported(m) => write!(f, "engine does not support the operation: {m}"),
            EngineError::Invalid(m) => write!(f, "invalid parameters: {m}"),
            EngineError::Internal(m) => write!(f, "internal engine error: {m}"),
        }
    }
}

impl std::error::Error for EngineError {}

pub type EngineResult<T> = Result<T, EngineError>;

/// Modular arithmetic modulo N for long sequences of steps.
pub trait ModEngine {
    /// State modulo N in `[0, N)`. For a GPU this may be a device buffer.
    type State;

    fn name(&self) -> &'static str;

    /// Initial state `x mod N`.
    fn init(&mut self, x: &Integer) -> EngineResult<Self::State>;

    /// The modulus N.
    fn modulus(&self) -> &Integer;

    /// `a = a·a − c (mod N)`, `c` is a small non-negative constant.
    fn square_sub(&mut self, a: &mut Self::State, c: u32);

    /// `a = a·b − c (mod N)`.
    fn mul_sub(&mut self, a: &mut Self::State, b: &Self::State, c: u32);

    /// `count` consecutive [`ModEngine::square_sub`] steps.
    fn square_sub_many(&mut self, a: &mut Self::State, c: u32, count: u64) {
        for _ in 0..count {
            self.square_sub(a, c);
        }
    }

    /// Extracts the state (for comparisons and checkpoints).
    fn to_integer(&mut self, a: &Self::State) -> Integer;

    fn is_zero(&mut self, a: &Self::State) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, clap::ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum EngineKind {
    /// GMP through ModRing (the only implemented engine).
    Gmp,
    /// gwnum: floating-point FFT (stub, feature `gwnum`).
    Gwnum,
    /// GPU: the state stays on the device for a whole batch (stub, feature `gpu`).
    Gpu,
}

impl EngineKind {
    pub fn name(self) -> &'static str {
        match self {
            EngineKind::Gmp => "gmp",
            EngineKind::Gwnum => "gwnum",
            EngineKind::Gpu => "gpu",
        }
    }

    /// Checks `--engine`: the selected engine must be built and available.
    /// A different engine is never substituted silently.
    pub fn ensure_available(self) -> EngineResult<()> {
        match self {
            EngineKind::Gmp => Ok(()),
            EngineKind::Gwnum => Err(if cfg!(feature = "gwnum") {
                EngineError::Unavailable(
                    "the gwnum engine is built, but the FFI bindings to the C library are not \
                     implemented yet (src/engine/gwnum.rs)"
                        .into(),
                )
            } else {
                EngineError::Unavailable(
                    "the gwnum engine is not built: rebuild with --features gwnum \
                     (GNU toolchain and the gwnum C library)"
                        .into(),
                )
            }),
            EngineKind::Gpu => Err(if cfg!(feature = "gpu") {
                EngineError::Unavailable(
                    "the gpu engine is built, but the device kernel is not implemented yet \
                     (src/engine/gpu.rs)"
                        .into(),
                )
            } else {
                EngineError::Unavailable("the gpu engine is not built: rebuild with --features gpu".into())
            }),
        }
    }
}

impl fmt::Display for EngineKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Default number of iterations per batch.
pub const DEFAULT_BATCH: u64 = 1000;
/// Progress is refreshed at most this often.
pub const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);
/// Runs shorter than this do not show a progress bar.
pub const PROGRESS_MIN_STEPS: u64 = 10_000;

/// Command-line flags translated into the run model.
#[derive(Clone, Debug)]
pub struct RunConfig {
    pub engine: EngineKind,
    /// Trial division up to this bound (0 disables it).
    pub trial_limit: u32,
    pub reduction: ReductionMode,
    pub pow: PowMethod,
    /// Iterations per batch.
    pub batch: u64,
    /// Show progress.
    pub progress: bool,
    pub checkpoint: Option<CheckpointConfig>,
}

impl Default for RunConfig {
    fn default() -> Self {
        Self {
            engine: EngineKind::Gmp,
            trial_limit: 0,
            reduction: ReductionMode::Auto,
            pow: PowMethod::Window,
            batch: DEFAULT_BATCH,
            progress: false,
            checkpoint: None,
        }
    }
}

impl RunConfig {
    pub fn ring(&self) -> RingConfig {
        RingConfig {
            reduction: self.reduction,
            pow: self.pow,
        }
    }
}

/// Checkpoint file and its write period.
#[derive(Clone, Debug)]
pub struct CheckpointConfig {
    pub path: PathBuf,
    pub every: Duration,
}

impl CheckpointConfig {
    pub fn new(path: impl AsRef<Path>, every: Duration) -> Self {
        Self {
            path: path.as_ref().to_path_buf(),
            every,
        }
    }
}

/// Checkpoint file contents (plain text, not JSON):
///
/// ```text
/// primelib-checkpoint 1
/// form lucas-lehmer
/// params p=127
/// iteration 42
/// total 125
/// state 7714790161143...
/// checksum 3f1a...
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkpoint {
    pub form: String,
    pub params: Vec<(String, String)>,
    pub iteration: u64,
    pub total: u64,
    pub state: Integer,
    pub checksum: String,
}

const CHECKPOINT_HEADER: &str = "primelib-checkpoint 1";

impl Checkpoint {
    /// Checksum: FNV-1a over every field except the checksum itself.
    pub fn checksum_of(
        form: &str,
        params: &[(String, String)],
        iteration: u64,
        total: u64,
        state: &Integer,
    ) -> String {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut eat = |s: &str| {
            for b in s.as_bytes() {
                h ^= *b as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
            h ^= 0xff;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        };
        eat(form);
        for (k, v) in params {
            eat(k);
            eat(v);
        }
        eat(&iteration.to_string());
        eat(&total.to_string());
        eat(&state.to_string());
        format!("{h:016x}")
    }

    pub fn new(
        form: impl Into<String>,
        params: Vec<(String, String)>,
        iteration: u64,
        total: u64,
        state: Integer,
    ) -> Self {
        let form = form.into();
        let checksum = Self::checksum_of(&form, &params, iteration, total, &state);
        Self {
            form,
            params,
            iteration,
            total,
            state,
            checksum,
        }
    }

    pub fn render(&self) -> String {
        let params = self
            .params
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(" ");
        format!(
            "{CHECKPOINT_HEADER}\nform {}\nparams {params}\niteration {}\ntotal {}\nstate {}\nchecksum {}\n",
            self.form, self.iteration, self.total, self.state, self.checksum
        )
    }

    /// Parses the file and verifies the checksum.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut lines = text.lines();
        if lines.next() != Some(CHECKPOINT_HEADER) {
            return Err("unknown file format".into());
        }
        let mut form = None;
        let mut params = Vec::new();
        let mut iteration = None;
        let mut total = None;
        let mut state = None;
        let mut checksum = None;
        for line in lines.map(str::trim).filter(|l| !l.is_empty()) {
            let Some((key, value)) = line.split_once(' ') else {
                return Err(format!("line without a value: \"{line}\""));
            };
            match key {
                "form" => form = Some(value.to_string()),
                "params" => {
                    for item in value.split_whitespace() {
                        let Some((k, v)) = item.split_once('=') else {
                            return Err(format!("parameter without '=': \"{item}\""));
                        };
                        params.push((k.to_string(), v.to_string()));
                    }
                }
                "iteration" => iteration = Some(value.parse::<u64>().map_err(|e| e.to_string())?),
                "total" => total = Some(value.parse::<u64>().map_err(|e| e.to_string())?),
                "state" => state = Some(Integer::from_str_radix(value, 10).map_err(|e| e.to_string())?),
                "checksum" => checksum = Some(value.to_string()),
                other => return Err(format!("unknown field \"{other}\"")),
            }
        }
        let (form, iteration, total, state, checksum) = match (form, iteration, total, state, checksum) {
            (Some(f), Some(i), Some(t), Some(s), Some(c)) => (f, i, t, s, c),
            _ => return Err("the file is missing required fields".into()),
        };
        let expect = Self::checksum_of(&form, &params, iteration, total, &state);
        if expect != checksum {
            return Err(format!("checksum mismatch: {checksum} != {expect}"));
        }
        Ok(Self {
            form,
            params,
            iteration,
            total,
            state,
            checksum,
        })
    }

    /// Atomic write: a temporary file first, then a rename.
    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, self.render())?;
        std::fs::rename(&tmp, path)
    }

    /// Reads the file if it exists.
    pub fn load(path: &Path) -> Option<Result<Self, String>> {
        let text = std::fs::read_to_string(path).ok()?;
        Some(Self::parse(&text))
    }
}

/// Result of looking for a checkpoint to resume from.
#[derive(Debug, Default)]
pub struct Resume {
    pub point: Option<Checkpoint>,
    /// Why the checkpoint was rejected (printed as a warning).
    pub warning: Option<String>,
}

impl Resume {
    /// Iterations already done (0 means starting from scratch).
    pub fn done(&self) -> u64 {
        self.point.as_ref().map(|p| p.iteration).unwrap_or(0)
    }
}

/// Finds a checkpoint suitable for resuming this test.
/// A missing file is an ordinary first run, not an error.
pub fn resume_from(run: &RunConfig, form: &str, params: &[(String, String)], total: u64) -> Resume {
    let Some(cp) = &run.checkpoint else {
        return Resume::default();
    };
    if !cp.path.exists() {
        return Resume::default();
    }
    let text = match std::fs::read_to_string(&cp.path) {
        Ok(t) => t,
        Err(e) => {
            return Resume {
                point: None,
                warning: Some(format!(
                    "cannot read {}: {e}; the test will start over",
                    cp.path.display()
                )),
            }
        }
    };
    let point = match Checkpoint::parse(&text) {
        Ok(p) => p,
        Err(e) => {
            return Resume {
                point: None,
                warning: Some(format!(
                    "{} is unusable: {e}; the test will start over",
                    cp.path.display()
                )),
            }
        }
    };
    let mismatch = if point.form != form || sorted(&point.params) != sorted(params) {
        Some("belongs to different parameters")
    } else if point.total != total || point.iteration >= total {
        Some("was made for a different cycle length")
    } else {
        None
    };
    match mismatch {
        Some(why) => Resume {
            point: None,
            warning: Some(format!(
                "checkpoint {} {why}; the test will start over",
                cp.path.display()
            )),
        },
        None => Resume {
            point: Some(point),
            warning: None,
        },
    }
}

fn sorted(params: &[(String, String)]) -> Vec<(String, String)> {
    let mut v = params.to_vec();
    v.sort();
    v
}

/// Drives the main loop: updates the progress bar and writes checkpoints
/// between batches.
pub struct Driver<'a> {
    engine: &'a mut dyn ModEngine<State = Integer>,
    run: &'a RunConfig,
    form: String,
    params: Vec<(String, String)>,
    total: u64,
    done: u64,
    last_write: Instant,
    progress: Option<Progress>,
}

impl<'a> Driver<'a> {
    pub fn new(
        engine: &'a mut dyn ModEngine<State = Integer>,
        run: &'a RunConfig,
        label: impl Into<String>,
        form: &str,
        params: Vec<(String, String)>,
        total: u64,
        done: u64,
    ) -> Self {
        let now = Instant::now();
        // A bar is only worth showing for long runs.
        let mut progress = if total >= PROGRESS_MIN_STEPS {
            Progress::if_enabled(run.progress)
        } else {
            None
        };
        if let Some(p) = progress.as_mut() {
            p.iterations(label, total);
            p.set_position(done);
        }
        Self {
            engine,
            run,
            form: form.to_string(),
            params,
            total,
            done,
            last_write: now,
            progress,
        }
    }

    pub fn done(&self) -> u64 {
        self.done
    }

    pub fn total(&self) -> u64 {
        self.total
    }

    /// How many steps are left.
    pub fn left(&self) -> u64 {
        self.total.saturating_sub(self.done)
    }

    /// Runs at most `count` steps of `a = a² − c`, in batches.
    pub fn advance(&mut self, a: &mut Integer, c: u32, count: u64) -> EngineResult<()> {
        let mut left = count.min(self.left());
        while left > 0 {
            let take = self.run.batch.min(left);
            self.engine.square_sub_many(a, c, take);
            self.done += take;
            left -= take;
            self.after_batch(a)?;
        }
        Ok(())
    }

    /// Completes progress once the whole loop is done.
    pub fn finish(&mut self) {
        if let Some(p) = self.progress.as_mut() {
            let message = match (self.form.as_str(), self.total) {
                ("lucas-lehmer", n) => format!("{n} iterations of s = s^2 - 2"),
                ("llr", n) => format!("{n} steps of u = u^2 - 2"),
                _ => format!("{} steps done", self.total),
            };
            p.finish_with(message);
        }
    }

    /// Extracts the engine state.
    pub fn to_integer(&mut self, a: &Integer) -> Integer {
        self.engine.to_integer(a)
    }

    fn after_batch(&mut self, a: &Integer) -> EngineResult<()> {
        if let Some(p) = self.progress.as_mut() {
            p.set_position(self.done);
        }
        if let Some(cp) = &self.run.checkpoint {
            if self.last_write.elapsed() >= cp.every {
                self.write_checkpoint(a)?;
            }
        }
        Ok(())
    }

    /// Writes a checkpoint right now.
    pub fn write_checkpoint(&mut self, a: &Integer) -> EngineResult<()> {
        let Some(cp) = &self.run.checkpoint else {
            return Ok(());
        };
        let point = Checkpoint::new(
            self.form.clone(),
            self.params.clone(),
            self.done,
            self.total,
            a.clone(),
        );
        point
            .write(&cp.path)
            .map_err(|e| EngineError::Internal(format!("cannot write {}: {e}", cp.path.display())))?;
        self.last_write = Instant::now();
        Ok(())
    }
}

impl Drop for Driver<'_> {
    fn drop(&mut self) {
        // Cover early returns: never leave a half-drawn bar behind.
        if let Some(p) = self.progress.as_mut() {
            if p.position() < p.length() {
                p.clear();
            }
        }
    }
}

/// Full test cycle with a constant subtraction: start, then `steps` steps of
/// `S = S² − c`. Returns the final value and whether it resumed.
pub fn constant_loop(
    engine: &mut GmpEngine,
    run: &RunConfig,
    label: &str,
    form: &str,
    params: Vec<(String, String)>,
    start: &Integer,
    c: u32,
    steps: u64,
    resume: &Resume,
) -> EngineResult<(Integer, bool)> {
    let mut s = engine.init(start)?;
    let resumed = resume.point.is_some();
    if let Some(point) = &resume.point {
        s = engine.init(&point.state)?;
    }
    let mut driver = Driver::new(engine, run, label, form, params, steps, resume.done());
    driver.advance(&mut s, c, steps - resume.done())?;
    let value = driver.to_integer(&s);
    driver.finish();
    Ok((value, resumed))
}
