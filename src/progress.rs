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

use indicatif::{ProgressBar, ProgressDrawTarget, ProgressStyle};
use std::time::{Duration, Instant};

/// Runs shorter than this do not report progress at all.
const MIN_LEN: u64 = 1000;
/// How often a redirected run prints a plain progress line.
const LOG_INTERVAL: Duration = Duration::from_secs(1);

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
                let bar = ProgressBar::with_draw_target(Some(len), ProgressDrawTarget::stderr());
                bar.set_style(style_for(segments));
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
