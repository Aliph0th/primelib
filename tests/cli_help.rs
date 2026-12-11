//! Guards for `--help`: every flag must be described, the one-line summaries
//! must fit a narrow terminal, and the subcommands must keep their aliases.

use clap::{Command, CommandFactory};
use primelib::cli::args::Cli;
use primelib::cli::explain;

/// Width of the terminal used for the "help fits" checks: a longer summary would
/// be cut on Windows Terminal's default 120 columns and on an 80-column terminal.
const NARROW: usize = 100;

const COMMANDS: [&str; 6] = ["mr", "bpsw", "lucas-lehmer", "proth", "llr", "special"];

fn root() -> Command {
    Cli::command()
}

fn subcommand(name: &str) -> Command {
    let mut cmd = root()
        .find_subcommand(name)
        .unwrap_or_else(|| panic!("unknown subcommand `{name}`"))
        .clone();
    cmd.build();
    cmd
}

fn all_args(cmd: &Command) -> Vec<clap::Arg> {
    cmd.get_arguments()
        .filter(|a| a.get_id() != "help" && a.get_id() != "version")
        .cloned()
        .collect()
}

#[test]
fn every_subcommand_has_descriptions() {
    let names: Vec<String> = root()
        .get_subcommands()
        .filter(|c| c.get_name() != "help")
        .map(|c| c.get_name().to_string())
        .collect();
    assert_eq!(names, COMMANDS, "the set of test subcommands changed");

    for name in names {
        let cmd = subcommand(&name);
        assert!(cmd.get_about().is_some(), "`{name}` has no description line");
        let args = all_args(&cmd);
        assert!(args.len() > 5, "`{name}` exposes only {} flags", args.len());
        for arg in args {
            let id = arg.get_id().to_string();
            assert!(arg.get_help().is_some(), "`{name}`: flag `{id}` has no help text");
            assert!(
                arg.get_long_help().is_some(),
                "`{name}`: flag `{id}` has no long help text"
            );
        }
    }
}

#[test]
fn summaries_fit_a_narrow_terminal() {
    for name in COMMANDS {
        let cmd = subcommand(name);
        for arg in all_args(&cmd) {
            let id = arg.get_id().to_string();
            let summary = arg.get_help().map(|h| h.to_string()).unwrap_or_default();
            assert!(
                summary.chars().count() <= NARROW,
                "`{name} --{id}`: the one-line summary is {} characters, shorten it: {summary}",
                summary.chars().count()
            );
            assert!(
                summary.chars().all(|c| c.is_ascii()),
                "`{name} --{id}`: the one-line summary is not plain ASCII: {summary}"
            );
            assert!(
                !summary.ends_with('.'),
                "`{name} --{id}`: the one-line summary should not end with a period"
            );
        }
    }
}

#[test]
fn long_help_is_plain_text() {
    // The README rule applies to the console too: formulas are written in ASCII.
    for name in COMMANDS {
        let cmd = subcommand(name);
        for arg in all_args(&cmd) {
            let id = arg.get_id().to_string();
            let text = arg.get_long_help().map(|h| h.to_string()).unwrap_or_default();
            for bad in ["\\(", "\\cdot", "\\bmod", "\\equiv", "·", "±", "²", "−", "…"] {
                assert!(
                    !text.contains(bad),
                    "`{name} --{id}`: the long help uses `{bad}`; use plain text"
                );
            }
        }
    }
}

#[test]
fn enumerated_values_are_documented() {
    let cases = [
        ("mr", "reduction", 4),
        ("mr", "powm", 2),
        ("bpsw", "lucas", 3),
        ("bpsw", "params", 2),
        ("special", "engine", 3),
    ];
    for (name, flag, expected) in cases {
        let cmd = subcommand(name);
        let arg = cmd
            .get_arguments()
            .find(|a| a.get_long() == Some(flag))
            .unwrap_or_else(|| panic!("`{name}` has no --{flag}"));
        let values = arg.get_possible_values();
        assert_eq!(
            values.len(),
            expected,
            "`{name} --{flag}`: expected {expected} values, found {}",
            values.len()
        );
        for value in values {
            let text = value.get_help().map(|h| h.to_string()).unwrap_or_default();
            assert!(
                text.chars().count() >= 10,
                "`{name} --{flag} {}`: value has no description",
                value.get_name()
            );
            assert!(
                text.is_ascii(),
                "`{name} --{flag} {}`: value description is not plain ASCII",
                value.get_name()
            );
        }
    }
}

#[test]
fn aliases_are_kept() {
    for (canonical, alias) in [
        ("mr", "miller-rabin"),
        ("bpsw", "baillie-psw"),
        ("lucas-lehmer", "ll"),
    ] {
        let found = root()
            .find_subcommand(alias)
            .map(|c| c.get_name().to_string())
            .unwrap_or_default();
        assert_eq!(found, canonical, "alias `{alias}` must map to `{canonical}`");
    }
}

#[test]
fn help_pages_render_all_flags() {
    // `render_help` panics on clap misuse (duplicate ids, bad templates), and
    // the rendered page must mention every flag by name.
    for name in COMMANDS {
        for long in [false, true] {
            let mut cmd = subcommand(name);
            let page = if long {
                cmd.render_long_help().to_string()
            } else {
                cmd.render_help().to_string()
            };
            assert!(page.contains("Usage:"), "`{name}`: no usage line");
            assert!(page.contains("Options:"), "`{name}`: no options section");
            for arg in all_args(&cmd) {
                let flag = arg
                    .get_long()
                    .map(|l| format!("--{l}"))
                    .or_else(|| arg.get_short().map(|s| format!("-{s}")))
                    .expect("flag has a long or a short name");
                assert!(page.contains(&flag), "`{name}`: {flag} is missing from --help");
            }
        }
    }
}

#[test]
fn root_page_explains_exit_codes() {
    let mut cmd = root();
    let page = cmd.render_long_help().to_string();
    assert!(page.contains("EXIT CODES"));
    assert!(page.contains("EXAMPLES"));
    for name in COMMANDS {
        assert!(page.contains(name), "the root page does not list `{name}`");
    }
}

#[test]
fn explain_describes_a_single_flag() {
    let text = explain("llr", "--engine").expect("llr has --engine");
    assert!(text.starts_with("--engine <ENGINE>"), "unexpected header: {text}");
    assert!(text.contains("gwnum"), "the long text is missing: {text}");
    assert!(text.contains("default: gmp"), "the default is missing: {text}");
    assert!(
        text.contains("possible values"),
        "the value list is missing: {text}"
    );

    // Short names resolve through the long one they belong to.
    let short = explain("mr", "-b").expect("mr has -b");
    assert!(
        short.starts_with("-b, --bases <BASES>"),
        "unexpected header: {short}"
    );
    assert_eq!(explain("mr", "--bases").unwrap(), short);
    // Bare names work too.
    assert_eq!(explain("mr", "bases").unwrap(), short);

    assert!(explain("mr", "--nope").is_err());
    assert!(explain("nope", "--bases").is_err());
}
