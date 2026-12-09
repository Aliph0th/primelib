mod expr;

pub use expr::{parse_expression, ExprError};

use anyhow::{bail, Context, Result};
use rug::Integer;
use std::io::Read;
use std::path::Path;

/// Читает число из строки-выражения или файла (`-` — стандартный ввод).
pub fn read_number(number: Option<&str>, file: Option<&Path>) -> Result<(Integer, String)> {
    let source = match (number, file) {
        (Some(s), None) => s.to_string(),
        (None, Some(path)) => normalize_file(&read_file(path)?),
        _ => bail!("укажите ровно один источник: --number или --file"),
    };
    let value = parse_expression(&source).map_err(|e| anyhow::anyhow!("некорректное выражение, {e}"))?;
    if value < 0 {
        bail!("число должно быть неотрицательным");
    }
    Ok((value, source))
}

fn read_file(path: &Path) -> Result<String> {
    if path.as_os_str() == "-" {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).context("чтение stdin")?;
        return Ok(s);
    }
    std::fs::read_to_string(path).with_context(|| format!("не удалось прочитать {}", path.display()))
}

/// Убирает строки-комментарии `#`; если остались только цифры и пробелы — склеивает их.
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
