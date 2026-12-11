mod expr;

pub use expr::{parse_expression, ExprError};

use anyhow::{bail, Context, Result};
use rug::Integer;
use std::io::Read;
use std::path::Path;

/// Reads a number from an expression string or from a file (`-` = stdin).
pub fn read_number(number: Option<&str>, file: Option<&Path>) -> Result<(Integer, String)> {
    let source = match (number, file) {
        (Some(s), None) => s.to_string(),
        (None, Some(path)) => normalize_file(&read_file(path)?),
        _ => bail!("give exactly one source: --number or --file"),
    };
    let value = parse_expression(&source).map_err(|e| anyhow::anyhow!("invalid expression, {e}"))?;
    if value < 0 {
        bail!("the number must be non-negative");
    }
    Ok((value, source))
}

fn read_file(path: &Path) -> Result<String> {
    if path.as_os_str() == "-" {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).context("reading stdin")?;
        return Ok(s);
    }
    std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))
}

/// Drops `#` comment lines; if only digits and whitespace remain, joins them
/// into one number.
fn normalize_file(text: &str) -> String {
    let body: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    let joined = body.join("\n");
    if joined.chars().all(|c| c.is_ascii_digit() || c.is_whitespace()) {
        joined.chars().filter(|c| !c.is_whitespace()).collect()
    } else {
        joined
    }
}
