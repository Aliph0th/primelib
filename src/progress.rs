//! Progress for every test.
//!
//! The special tests report their iteration loop through the engine
//! [`Driver`](crate::engine::Driver); Miller-Rabin and BPSW report whole
//! stages. Progress is drawn on stderr in two ways:
//!
//! - on a terminal, a live `indicatif` bar that updates in place;
//! - when stderr is redirected, no live bar (redirected output cannot be
//!   redrawn), but long runs print a plain progress line at most once a
//!   second and always finish with a one-line summary.
//!
//! Progress is never drawn in `--json` or `--quiet` mode, and
//! `--no-progress` turns it off.

use indicatif::{MultiProgress, ProgressBar, ProgressDrawTarget, ProgressStyle};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Runs shorter than this do not report progress at all.
const MIN_LEN: u64 = 1000;
/// How often a redirected run prints a plain progress line.
const LOG_INTERVAL: Duration = Duration::from_secs(1);

/// Live bars redraw on their own this often, so a long step never looks frozen.
const STEADY_TICK: Duration = Duration::from_millis(120);
/// Stage lines of runs faster than this are removed instead of left on screen.
const KEEP_AFTER: Duration = Duration::from_secs(1);

const STAGE_TEMPLATE: &str = "{spinner:.cyan} {prefix:.bold} | {msg} [{elapsed_precise}]";
const STAGE_DONE_TEMPLATE: &str = "  {prefix:.bold} | {msg} [{elapsed_precise}]";
const WORK_TEMPLATE: &str =
    "    {prefix} [{bar:34.cyan/blue}] {percent:>3}% {human_pos}/{human_len} {msg} ETA {eta_precise}";

const TICK_CHARS: &str = "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏ ";

const TEMPLATE: &str = "{spinner} {prefix} [{bar:34.cyan/black}] {pos}/{len} {percent:>3}% {elapsed_precise} ETA {eta_precise} {msg}";
const STAGES_TEMPLATE: &str =
    "{spinner} {prefix} [{bar:34.cyan/black}] {pos}/{len} {elapsed_precise} ETA {eta_precise} {msg}";

fn style_for(segments: bool) -> ProgressStyle {
    let template = if segments { STAGES_TEMPLATE } else { TEMPLATE };
    ProgressStyle::with_template(template)
        .expect("progress templates are valid")
        .progress_chars("=>-")
        .tick_chars(TICK_CHARS)
}

/// How progress is reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Interactive terminal: a live bar updating in place.
    Terminal,
    /// Redirected stderr: plain progress lines in the log.
    Log,
}

impl Mode {
    /// Chooses automatically from the environment.
    pub fn auto() -> Self {
        Mode::from_env(|k| std::env::var_os(k).is_some())
    }

    /// Same as [`Mode::auto`], with the environment injected for testing.
    pub fn from_env(has: impl Fn(&str) -> bool) -> Self {
        const TERMINAL_HINTS: [&str; 6] = [
            "WT_SESSION",
            "TERM_PROGRAM",
            "TERM",
            "ConEmuANSI",
            "CMDER_ROOT",
            "SESSIONNAME",
        ];
        if has("CI") || has("NO_COLOR") {
            return Mode::Log;
        }
        if TERMINAL_HINTS.iter().any(|k| has(k)) {
            Mode::Terminal
        } else {
            Mode::Log
        }
    }
}

/// Progress reporter for one run.
pub struct Progress {
    mode: Mode,
    bar: Option<ProgressBar>,
    segments: bool,
    prefix: String,
    msg: String,
    pos: u64,
    len: u64,
    started: Instant,
    last_line: Instant,
    summary_shown: bool,
}

impl Progress {
    /// A reporter for the given mode.
    pub fn new(mode: Mode) -> Self {
        let now = Instant::now();
        Self {
            mode,
            bar: None,
            segments: false,
            prefix: String::new(),
            msg: String::new(),
            pos: 0,
            len: 0,
            started: now,
            last_line: now,
            summary_shown: false,
        }
    }

    /// Creates the reporter unless progress is disabled.
    pub fn if_enabled(enabled: bool) -> Option<Self> {
        enabled.then(|| Progress::new(Mode::auto()))
    }

    /// Starts an iteration bar (a count with a percentage).
    pub fn iterations(&mut self, prefix: impl Into<String>, len: u64) {
        self.start(prefix, len, false);
    }

    /// Starts a stage bar with `segments` steps.
    pub fn stages(&mut self, prefix: impl Into<String>, segments: u64) {
        self.start(prefix, segments.max(1), true);
    }

    fn start(&mut self, prefix: impl Into<String>, len: u64, segments: bool) {
        self.prefix = prefix.into();
        self.msg.clear();
        self.segments = segments;
        self.pos = 0;
        self.len = len;
        self.started = Instant::now();
        self.last_line = self.started;
        self.summary_shown = false;
        self.bar = match self.mode {
            Mode::Terminal => {
                let bar = live_bar(len, style_for(segments));
                bar.set_prefix(self.prefix.clone());
                Some(bar)
            }
            Mode::Log => None,
        };
    }

    /// Current position, 0..=length.
    pub fn position(&self) -> u64 {
        self.pos
    }

    /// Total number of steps.
    pub fn length(&self) -> u64 {
        self.len
    }

    /// Whether a live bar is being drawn.
    pub fn is_live(&self) -> bool {
        self.bar.is_some()
    }

    /// Sets the counter.
    pub fn set_position(&mut self, pos: u64) {
        self.pos = pos;
        match self.bar.as_ref() {
            Some(bar) => bar.set_position(pos),
            None => self.log_line_if_due(),
        }
    }

    /// Advances by `delta` steps.
    pub fn inc(&mut self, delta: u64) {
        self.set_position(self.pos + delta);
    }

    /// Updates the leading label.
    pub fn set_prefix(&mut self, prefix: impl Into<String>) {
        self.prefix = prefix.into();
        if let Some(bar) = self.bar.as_ref() {
            bar.set_prefix(self.prefix.clone());
        }
    }

    /// Sets a short status note (the next stage, the current base, …).
    pub fn set_message(&mut self, msg: impl Into<String>) {
        self.msg = msg.into();
        if let Some(bar) = self.bar.as_ref() {
            bar.set_message(self.msg.clone());
        }
    }

    /// Prints a plain progress line for redirected output, at most once a second.
    fn log_line_if_due(&mut self) {
        if self.len < MIN_LEN || self.last_line.elapsed() < LOG_INTERVAL {
            return;
        }
        self.last_line = Instant::now();
        eprintln!(
            "{}: {}/{} ({:.1}%), elapsed {}, ETA {}{}",
            self.prefix,
            self.pos,
            self.len,
            ratio(self.pos, self.len) * 100.0,
            secs(self.started.elapsed().as_secs_f64()),
            secs(eta(self.pos, self.len, self.started.elapsed().as_secs_f64())),
            if self.msg.is_empty() {
                String::new()
            } else {
                format!(", {}", self.msg)
            }
        );
    }

    /// Finishes progress. A long run always leaves one summary line.
    pub fn finish_with(&mut self, msg: impl Into<String>) {
        let msg = msg.into();
        if self.summary_shown {
            return;
        }
        self.summary_shown = true;
        let long = self.len >= MIN_LEN;
        match self.bar.take() {
            Some(bar) => {
                if long {
                    bar.finish_with_message(msg);
                } else {
                    bar.finish_and_clear();
                }
            }
            None => {
                if long {
                    eprintln!(
                        "{}: {} ({}/{}, {})",
                        self.prefix,
                        msg,
                        self.pos,
                        self.len,
                        secs(self.started.elapsed().as_secs_f64())
                    );
                }
            }
        }
    }

    /// Removes progress without a final line.
    pub fn clear(&mut self) {
        if let Some(bar) = self.bar.take() {
            bar.finish_and_clear();
        }
        self.summary_shown = true;
    }
}

impl Progress {
    /// The reporting mode.
    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// A stage line for a pipeline of `total` stages.
    pub fn stage_line(&self, prefix: impl Into<String>, total: usize) -> StageLine {
        StageLine::new(self.mode, prefix.into(), total)
    }

    /// A work bar for the current stage, `len` units long.
    pub fn work(&self, label: impl Into<String>, len: u64) -> Work {
        Work::new(self.mode, label.into(), len)
    }
}

/// `progress.work(label, len)`, or a no-op handle when progress is off.
pub fn work(progress: Option<&Progress>, label: impl Into<String>, len: u64) -> Work {
    progress.map_or_else(Work::none, |p| p.work(label, len))
}

/// All live bars share one `MultiProgress`, so a stage line and the bars
/// of the stage below it are drawn as a stack instead of fighting for a line.
fn multi() -> &'static MultiProgress {
    static MULTI: OnceLock<MultiProgress> = OnceLock::new();
    MULTI.get_or_init(|| MultiProgress::with_draw_target(ProgressDrawTarget::stderr()))
}

fn live_bar(len: u64, style: ProgressStyle) -> ProgressBar {
    let bar = multi().add(ProgressBar::new(len));
    bar.set_style(style);
    bar.enable_steady_tick(STEADY_TICK);
    bar
}

fn template(t: &str) -> ProgressStyle {
    ProgressStyle::with_template(t)
        .expect("progress templates are valid")
        .progress_chars("=>-")
        .tick_chars(TICK_CHARS)
}

/// The top line of a run: which stage is running now, plus a live timer.
///
/// On a terminal it is a spinner line that keeps ticking during long stages.
/// In log mode it prints a line when a stage starts after the first second
/// of the run, when a stage took at least a second, and a final summary.
pub struct StageLine {
    mode: Mode,
    bar: Option<ProgressBar>,
    prefix: String,
    total: usize,
    current: String,
    started: Instant,
    finished: bool,
}

impl StageLine {
    fn new(mode: Mode, prefix: String, total: usize) -> Self {
        let bar = (mode == Mode::Terminal).then(|| {
            let bar = live_bar(total as u64, template(STAGE_TEMPLATE));
            bar.set_prefix(prefix.clone());
            bar.set_message(format!("{total} stages planned"));
            bar
        });
        Self {
            mode,
            bar,
            prefix,
            total,
            current: String::new(),
            started: Instant::now(),
            finished: false,
        }
    }

    /// Stage `index` (0-based) is starting.
    pub fn begin(&mut self, index: usize, name: &str) {
        self.current = format!("stage {}/{}: {name}", index + 1, self.total.max(index + 1));
        match &self.bar {
            Some(bar) => {
                bar.set_position(index as u64);
                bar.set_message(self.current.clone());
            }
            None if self.started.elapsed() >= LOG_INTERVAL => eprintln!("{}: {}", self.prefix, self.current),
            None => {}
        }
    }

    /// Extra detail for the running stage (current base, attempt, …).
    pub fn detail(&mut self, text: &str) {
        match &self.bar {
            Some(bar) => bar.set_message(format!("{} - {text}", self.current)),
            None if self.started.elapsed() >= LOG_INTERVAL => {
                eprintln!("{}: {} - {text}", self.prefix, self.current)
            }
            None => {}
        }
    }

    /// Stage `index` is over.
    pub fn end(&mut self, index: usize, result: &str, millis: f64) {
        match &self.bar {
            Some(bar) => bar.set_position(index as u64 + 1),
            None if millis >= 1e3 => eprintln!(
                "{}: {} - {result} ({})",
                self.prefix,
                self.current,
                secs(millis / 1e3)
            ),
            None => {}
        }
    }

    /// The run is over; fast runs leave nothing behind.
    pub fn finish(&mut self, result: &str) {
        if self.finished {
            return;
        }
        self.finished = true;
        let long = self.started.elapsed() >= KEEP_AFTER;
        match self.bar.take() {
            Some(bar) if long => {
                bar.set_style(template(STAGE_DONE_TEMPLATE));
                bar.finish_with_message(format!("done: {result} (last {})", self.current));
            }
            Some(bar) => bar.finish_and_clear(),
            None if long && self.mode == Mode::Log => eprintln!(
                "{}: done: {result} ({})",
                self.prefix,
                secs(self.started.elapsed().as_secs_f64())
            ),
            None => {}
        }
    }
}

impl Drop for StageLine {
    fn drop(&mut self) {
        // Error paths never leave a spinning line behind.
        if let Some(bar) = self.bar.take() {
            bar.finish_and_clear();
        }
    }
}

/// Progress of the work inside one stage.
///
/// Cheap to clone and safe to share between threads (parallel Miller-Rabin
/// bases all advance the same bar). A disabled handle ([`Work::none`]) does
/// nothing. The bar disappears when the last clone is dropped.
#[derive(Clone, Default)]
pub struct Work {
    inner: Option<Arc<WorkInner>>,
}

struct WorkInner {
    bar: Option<ProgressBar>,
    label: String,
    len: u64,
    pos: AtomicU64,
    started: Instant,
    log: Mutex<(Instant, String)>,
}

impl Work {
    pub fn none() -> Self {
        Self::default()
    }

    fn new(mode: Mode, label: String, len: u64) -> Self {
        let bar = (mode == Mode::Terminal).then(|| {
            let bar = live_bar(len, template(WORK_TEMPLATE));
            bar.set_prefix(label.clone());
            bar
        });
        let now = Instant::now();
        Self {
            inner: Some(Arc::new(WorkInner {
                bar,
                label,
                len,
                pos: AtomicU64::new(0),
                started: now,
                log: Mutex::new((now, String::new())),
            })),
        }
    }

    pub fn is_active(&self) -> bool {
        self.inner.is_some()
    }

    pub fn position(&self) -> u64 {
        self.inner.as_ref().map_or(0, |w| w.pos.load(Ordering::Relaxed))
    }

    pub fn inc(&self, delta: u64) {
        let Some(w) = &self.inner else { return };
        let pos = w.pos.fetch_add(delta, Ordering::Relaxed) + delta;
        match &w.bar {
            Some(bar) => bar.inc(delta),
            None => w.log_if_due(pos),
        }
    }

    pub fn set_message(&self, msg: impl Into<String>) {
        let Some(w) = &self.inner else { return };
        let msg = msg.into();
        match &w.bar {
            Some(bar) => bar.set_message(msg),
            None => {
                if let Ok(mut log) = w.log.lock() {
                    log.1 = msg;
                }
            }
        }
    }
}

impl WorkInner {
    fn log_if_due(&self, pos: u64) {
        let Ok(mut log) = self.log.try_lock() else { return };
        if log.0.elapsed() < LOG_INTERVAL {
            return;
        }
        log.0 = Instant::now();
        let elapsed = self.started.elapsed().as_secs_f64();
        eprintln!(
            "  {}: {pos}/{} ({:.1}%), elapsed {}, ETA {}{}",
            self.label,
            self.len,
            ratio(pos, self.len) * 100.0,
            secs(elapsed),
            secs(eta(pos, self.len, elapsed)),
            if log.1.is_empty() {
                String::new()
            } else {
                format!(", {}", log.1)
            }
        );
    }
}

impl Drop for WorkInner {
    fn drop(&mut self) {
        if let Some(bar) = self.bar.take() {
            bar.finish_and_clear();
        }
    }
}

fn ratio(pos: u64, len: u64) -> f64 {
    if len == 0 {
        1.0
    } else {
        pos as f64 / len as f64
    }
}

fn eta(pos: u64, len: u64, elapsed: f64) -> f64 {
    let done = ratio(pos, len);
    if pos == 0 || done >= 1.0 {
        0.0
    } else {
        elapsed * (1.0 - done) / done
    }
}

fn secs(s: f64) -> String {
    if s < 90.0 {
        format!("{s:.0}s")
    } else if s < 5400.0 {
        format!("{:.1}min", s / 60.0)
    } else {
        format!("{:.2}h", s / 3600.0)
    }
}
