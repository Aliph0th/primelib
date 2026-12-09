mod cli;
mod report;

use anyhow::{bail, Result};
use clap::Parser;
use cli::{BpswArgs, Cli, Command, CommonArgs, MrArgs};
use primelib::arith::RingConfig;
use primelib::input::{parse_expression, read_number};
use primelib::primality::{bpsw, lucas::LucasKind, miller_rabin, Outcome};
use rug::Integer;
use std::process::ExitCode;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("ошибка: {e:#}");
            ExitCode::from(2)
        }
    }
}

fn run(cli: Cli) -> Result<bool> {
    let common = match &cli.command {
        Command::Mr(a) => &a.common,
        Command::Bpsw(a) => &a.common,
    };
    let (n, source) = read_number(common.input.number.as_deref(), common.input.file.as_deref())?;
    let seed = common.seed.unwrap_or_else(time_seed);

    let start = Instant::now();
    let (title, outcome) = match &cli.command {
        Command::Mr(a) => ("Миллер–Рабин".to_string(), run_mr(&n, a, seed)?),
        Command::Bpsw(a) => (bpsw_title(a), run_bpsw(&n, a, seed)?),
    };
    let total = start.elapsed();

    report::print(
        &report::Context {
            n: &n,
            source: &source,
            title: &title,
            total,
            opts: common,
        },
        &outcome,
    )?;
    Ok(outcome.verdict.is_prime_like())
}

fn run_mr(n: &Integer, a: &MrArgs, seed: u64) -> Result<Outcome> {
    let explicit_bases = a
        .bases
        .iter()
        .map(|b| parse_base(b))
        .collect::<Result<Vec<_>>>()?;
    let cfg = miller_rabin::MrConfig {
        explicit_bases,
        prime_bases: a.prime_bases,
        rounds: a.rounds,
        auto_deterministic: !a.no_deterministic,
        seed,
        threads: a.common.threads,
        trial_limit: a.common.trial_limit,
        ring: ring_config(&a.common),
    };
    Ok(miller_rabin::check(n, &cfg))
}

fn run_bpsw(n: &Integer, a: &BpswArgs, seed: u64) -> Result<Outcome> {
    let cfg = bpsw::BpswConfig {
        mr_base: parse_base(&a.mr_base)?,
        lucas: a.lucas,
        params: a.params,
        strengthen: a.strengthen,
        extra_rounds: a.extra_rounds,
        seed,
        threads: a.common.threads,
        trial_limit: a.common.trial_limit,
        ring: ring_config(&a.common),
    };
    Ok(bpsw::check(n, &cfg))
}

fn bpsw_title(a: &BpswArgs) -> String {
    let params = match a.lucas {
        LucasKind::ExtraStrong => "параметры Бэйли",
        _ => match a.params {
            primelib::primality::lucas::ParamMethod::Selfridge => "параметры Селфриджа",
            primelib::primality::lucas::ParamMethod::SelfridgeStar => "параметры Селфриджа A*",
        },
    };
    format!("BPSW ({} тест Лукаса, {params})", bpsw::kind_name(a.lucas))
}

fn ring_config(c: &CommonArgs) -> RingConfig {
    RingConfig {
        reduction: c.reduction,
        pow: c.powm,
    }
}

fn parse_base(s: &str) -> Result<Integer> {
    let b = parse_expression(s).map_err(|e| anyhow::anyhow!("основание «{s}»: {e}"))?;
    if b < 2 {
        bail!("основание «{s}» должно быть ≥ 2");
    }
    Ok(b)
}

fn time_seed() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}
