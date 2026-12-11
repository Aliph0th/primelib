//! Checks of the progress reporter: mode selection and counter bookkeeping.

use primelib::progress::{Mode, Progress};

#[test]
fn terminal_detection_follows_the_environment() {
    // A Windows Terminal / ConPTY session: a live bar.
    assert_eq!(Mode::from_env(|k| k == "WT_SESSION"), Mode::Terminal);
    // A plain Windows console with a session name.
    assert_eq!(Mode::from_env(|k| k == "SESSIONNAME"), Mode::Terminal);
    // A MinTTY / xterm-like terminal.
    assert_eq!(Mode::from_env(|k| k == "TERM"), Mode::Terminal);
    // Redirected output: no hints, plain log lines.
    assert_eq!(Mode::from_env(|_| false), Mode::Log);
    // CI and NO_COLOR always take the log path, even inside a terminal.
    assert_eq!(Mode::from_env(|k| k == "WT_SESSION" || k == "CI"), Mode::Log);
    assert_eq!(Mode::from_env(|k| k == "TERM" || k == "NO_COLOR"), Mode::Log);
}

#[test]
fn terminal_mode_uses_a_live_bar() {
    let mut bar = Progress::new(Mode::Terminal);
    bar.iterations("test", 100);
    assert!(bar.is_live());
    assert_eq!(bar.length(), 100);
    assert_eq!(bar.position(), 0);
    bar.inc(40);
    assert_eq!(bar.position(), 40);
    bar.set_position(95);
    assert_eq!(bar.position(), 95);
    bar.set_message("step");
    bar.set_prefix("renamed");
    bar.finish_with("done");
}

#[test]
fn stage_bar_counts_segments() {
    let mut bar = Progress::new(Mode::Terminal);
    bar.stages("BPSW", 5);
    assert!(bar.is_live());
    assert_eq!(bar.length(), 5);
    bar.set_position(3);
    assert_eq!(bar.position(), 3);
    bar.finish_with("Lucas test - passed");
}

#[test]
fn redirected_mode_counts_without_a_live_bar() {
    let mut bar = Progress::new(Mode::Log);
    bar.iterations("test", 5000);
    assert!(!bar.is_live());
    bar.inc(2);
    assert_eq!(bar.position(), 2);
    assert_eq!(bar.length(), 5000);
    bar.finish_with("done");
}

#[test]
fn enabled_bars_are_optional() {
    assert!(Progress::if_enabled(false).is_none());
    assert!(Progress::if_enabled(true).is_some());
}
