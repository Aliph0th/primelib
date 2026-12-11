//! Command-line surface: the clap definitions (`args`) and the report printer.
//!
//! The whole command tree lives in the library rather than in the binary, so that
//! `tests/cli_help.rs` can walk it and check that every flag is documented.
//! `main` only parses `Cli` and runs the selected test.

pub mod args;
pub mod report;

pub use args::{Cli, Command};
pub use report::{print, Context};

use clap::CommandFactory;

/// Long description of one flag: `primelib <command> --explain <flag>`.
///
/// clap only renders a whole page, so "tell me about this one flag" needs this
/// lookup. The flag is accepted as `--flag`, `-f` or bare `flag`; a short name
/// is resolved through the long one it belongs to.
pub fn explain(command: &str, flag: &str) -> Result<String, String> {
    let mut root = Cli::command();
    let sub = root
        .find_subcommand_mut(command)
        .ok_or_else(|| format!("unknown command `{command}`"))?;
    let wanted = flag.trim_start_matches('-');
    let matcher: fn(&String, &clap::Arg) -> bool = if wanted.chars().count() == 1 {
        |w, a| a.get_short().map(|s| s.to_string()).as_deref() == Some(w.as_str())
    } else {
        |w, a| a.get_long() == Some(w.as_str())
    };
    let arg = sub
        .get_arguments()
        .find(|a| matcher(&wanted.to_string(), a))
        .ok_or_else(|| format!("`{command}` has no flag `{flag}`"))?;

    let names = match (arg.get_short(), arg.get_long()) {
        (Some(s), Some(l)) => format!("-{s}, --{l}"),
        (None, Some(l)) => format!("--{l}"),
        (Some(s), None) => format!("-{s}"),
        (None, None) => arg.get_id().to_string(),
    };
    let mut out = String::new();
    if let Some(values) = arg.get_value_names().map(|v| v.join(", ")) {
        out.push_str(&format!("{names} <{values}>\n"));
    } else {
        out.push_str(&format!("{names}\n"));
    }
    // Long text first: it is the paragraph the user asked for.
    let text = arg.get_long_help().or_else(|| arg.get_help());
    if let Some(text) = text {
        out.push('\n');
        out.push_str(&format!("{}\n", text.to_string().trim_end()));
    }
    let mut details = Vec::new();
    if let Some(default) = arg.get_default_values().first() {
        details.push(format!("default: {}", default.to_string_lossy()));
    }
    let possible: Vec<String> = arg
        .get_possible_values()
        .iter()
        .map(|v| v.get_name().to_string())
        .collect();
    if !possible.is_empty() {
        details.push(format!("possible values: {}", possible.join(", ")));
    }
    if !details.is_empty() {
        out.push('\n');
        out.push_str(&format!("({})\n", details.join("; ")));
    }
    Ok(out)
}
