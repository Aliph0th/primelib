use crate::cli::CommonArgs;
use anyhow::Result;
use primelib::primality::Outcome;
use rug::Integer;
use serde::Serialize;
use std::collections::BTreeMap;
use std::time::Duration;

const PREVIEW_DIGITS: usize = 100;
const EXACT_DIGITS_MAX_BITS: u32 = 1 << 16;

pub struct Context<'a> {
    pub n: &'a Integer,
    pub source: &'a str,
    pub title: &'a str,
    pub total: Duration,
    pub opts: &'a CommonArgs,
    /// Name of the arithmetic engine.
    pub engine: &'a str,
    /// Number form (`mersenne`, `proth`, `riesel`) for the special tests.
    pub form: Option<&'a str>,
    /// Test parameters: p, the found a, P and u0, and so on.
    pub params: &'a [(String, String)],
}

#[derive(Serialize)]
struct JsonReport<'a> {
    test: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    form: Option<&'a str>,
    engine: &'a str,
    bits: u32,
    number: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    params: BTreeMap<&'a str, &'a str>,
    #[serde(flatten)]
    outcome: &'a Outcome,
    total_ms: f64,
}

pub fn print(ctx: &Context, outcome: &Outcome) -> Result<()> {
    if ctx.opts.quiet {
        println!("{}", outcome.verdict.token());
        return Ok(());
    }
    let bits = ctx.n.significant_bits();
    let digits = (bits <= EXACT_DIGITS_MAX_BITS || ctx.opts.show_number).then(|| ctx.n.to_string());

    if ctx.opts.json {
        let report = JsonReport {
            test: ctx.title,
            form: ctx.form,
            engine: ctx.engine,
            bits,
            number: digits.filter(|d| d.len() <= PREVIEW_DIGITS || ctx.opts.show_number),
            params: ctx.params.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect(),
            outcome,
            total_ms: ctx.total.as_secs_f64() * 1e3,
        };
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }

    println!("Input:   {}", shorten(ctx.source.trim(), 80));
    match &digits {
        Some(d) if d.len() <= PREVIEW_DIGITS || ctx.opts.show_number => println!("Number:  {d}"),
        Some(d) => println!("Number:  {}...{}", &d[..20], &d[d.len() - 20..]),
        None => {}
    }
    match &digits {
        Some(d) => println!("Size:    {bits} bits, {} decimal digits", d.len()),
        None => println!(
            "Size:    {bits} bits, about {} decimal digits",
            approx_digits(bits)
        ),
    }
    if let Some(form) = ctx.form {
        println!("Form:    {form}");
    }
    println!("Test:    {}", ctx.title);
    println!("Engine:  {}", ctx.engine);
    for (k, v) in ctx.params {
        println!("         {k} = {v}");
    }
    for note in &outcome.notes {
        println!("         {note}");
    }
    println!("Stages:");
    for s in &outcome.stages {
        println!("  {:>12}  {} - {}", fmt_ms(s.millis), s.name, s.result);
    }
    println!();
    println!(
        "Result:  {} ({})",
        outcome.verdict.label(),
        outcome.verdict.reason()
    );
    println!("Time:    {}", fmt_ms(ctx.total.as_secs_f64() * 1e3));
    Ok(())
}

fn approx_digits(bits: u32) -> u64 {
    (bits as f64 * std::f64::consts::LOG10_2).floor() as u64 + 1
}

fn shorten(s: &str, max: usize) -> String {
    let flat: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let head: String = flat.chars().take(max / 2).collect();
    let tail: String = flat
        .chars()
        .rev()
        .take(max / 2)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    format!("{head}...{tail}")
}

pub fn fmt_ms(ms: f64) -> String {
    if ms < 1.0 {
        format!("{:.2} us", ms * 1e3)
    } else if ms < 1e3 {
        format!("{ms:.2} ms")
    } else if ms < 60e3 {
        format!("{:.2} s", ms / 1e3)
    } else {
        format!("{:.2} min", ms / 60e3)
    }
}
