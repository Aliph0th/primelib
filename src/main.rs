mod cli;
mod report;

use anyhow::{bail, Context as _, Result};
use clap::Parser;
use cli::{
    BpswArgs, Cli, Command, CommonArgs, InputArgs, LlArgs, LlrArgs, MrArgs, ProthArgs, SpecialCmdArgs,
    SpecialFlags,
};
use primelib::engine::{CheckpointConfig, EngineKind, RunConfig};
use primelib::input::{parse_expression, read_number};
use primelib::primality::llr::{self, LlrConfig};
use primelib::primality::lucas::LucasKind;
use primelib::primality::lucas_lehmer::{self, LlConfig};
use primelib::primality::proth::{self, ProthConfig};
use primelib::primality::special::{self, FormKind};
use primelib::primality::{bpsw, miller_rabin, Outcome};
use rug::Integer;
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Итог одного прогона: вердикт, заголовок, вид и параметры для отчёта.
struct Report {
    n: Integer,
    source: String,
    title: String,
    engine: &'static str,
    form: Option<&'static str>,
    params: Vec<(String, String)>,
    outcome: Outcome,
}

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
    let started = Instant::now();
    let (opts, report) = match &cli.command {
        Command::Mr(a) => run_mr(a)?,
        Command::Bpsw(a) => run_bpsw(a)?,
        Command::LucasLehmer(a) => run_ll(a)?,
        Command::Proth(a) => run_proth(a)?,
        Command::Llr(a) => run_llr(a)?,
        Command::Special(a) => run_special(a)?,
    };
    let total = started.elapsed();

    report::print(
        &report::Context {
            n: &report.n,
            source: &report.source,
            title: &report.title,
            total,
            opts: &opts,
            engine: report.engine,
            form: report.form,
            params: &report.params,
        },
        &report.outcome,
    )?;
    Ok(report.outcome.verdict.is_prime_like())
}

// ---- существующие тесты ----------------------------------------------------

fn run_mr(a: &MrArgs) -> Result<(CommonArgs, Report)> {
    let (n, source) = read_input(&a.input)?;
    let seed = a.common.seed.unwrap_or_else(time_seed);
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
    let outcome = miller_rabin::check(&n, &cfg);
    Ok((
        common_copy(&a.common),
        Report {
            n,
            source,
            title: "Миллер–Рабин".to_string(),
            engine: "gmp",
            form: None,
            params: Vec::new(),
            outcome,
        },
    ))
}

fn run_bpsw(a: &BpswArgs) -> Result<(CommonArgs, Report)> {
    let (n, source) = read_input(&a.input)?;
    let seed = a.common.seed.unwrap_or_else(time_seed);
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
    let outcome = bpsw::check(&n, &cfg);
    Ok((
        common_copy(&a.common),
        Report {
            n,
            source,
            title: bpsw_title(a),
            engine: "gmp",
            form: None,
            params: Vec::new(),
            outcome,
        },
    ))
}

// ---- особые тесты ----------------------------------------------------------

fn run_ll(a: &LlArgs) -> Result<(CommonArgs, Report)> {
    let (p, n, source) = ll_exponent(a)?;
    let run = run_config(&a.special, &a.common)?;
    let cfg = LlConfig {
        run,
        factor_limit: a.factor_limit,
    };
    let outcome = lucas_lehmer::check(p, &cfg)
        .map_err(|e| anyhow::anyhow!("движок {}: {e}", a.special.engine.name()))?;
    Ok((
        common_copy(&a.common),
        Report {
            n,
            source,
            title: format!("Тест Люка–Лемера, p = {p}"),
            engine: a.special.engine.name(),
            form: Some("mersenne"),
            params: vec![("p".to_string(), p.to_string())],
            outcome,
        },
    ))
}

fn run_proth(a: &ProthArgs) -> Result<(CommonArgs, Report)> {
    let (n, source) = read_input(&a.input)?;
    let form = find_form(&n, FormKind::Proth)?;
    let run = run_config(&a.special, &a.common)?;
    let cfg = ProthConfig {
        run,
        max_bases: a.max_bases,
    };
    let (outcome, report) =
        proth::check(&form, &cfg).map_err(|e| anyhow::anyhow!("движок {}: {e}", a.special.engine.name()))?;
    let mut params = vec![
        ("k".to_string(), form.k.to_string()),
        ("n".to_string(), form.exponent.to_string()),
    ];
    if let Some(r) = report {
        params.push(("a".to_string(), r.base.to_string()));
    }
    Ok((
        common_copy(&a.common),
        Report {
            n,
            source,
            title: format!("Тест Прота, {}·2^{} + 1", form.k, form.exponent),
            engine: a.special.engine.name(),
            form: Some("proth"),
            params,
            outcome,
        },
    ))
}

fn run_llr(a: &LlrArgs) -> Result<(CommonArgs, Report)> {
    let (n, source) = read_input(&a.input)?;
    let form = find_form(&n, FormKind::Riesel)?;
    llr_report(n, source, form, &a.special, &a.common)
}

fn run_special(a: &SpecialCmdArgs) -> Result<(CommonArgs, Report)> {
    let (n, source) = read_input(&a.input)?;
    let forms = special::detect_form(&n);
    // Мерсенн — частный случай LLR, у него свой, более быстрый тест.
    if let Some(mersenne) = forms.iter().find(|f| f.kind == FormKind::Mersenne) {
        let p = mersenne.exponent as u64;
        let run = run_config(&a.special, &a.common)?;
        let cfg = LlConfig {
            run,
            factor_limit: a.factor_limit,
        };
        let outcome = lucas_lehmer::check(p, &cfg)
            .map_err(|e| anyhow::anyhow!("движок {}: {e}", a.special.engine.name()))?;
        return Ok((
            common_copy(&a.common),
            Report {
                n,
                source,
                title: format!("Тест Люка–Лемера, p = {p}"),
                engine: a.special.engine.name(),
                form: Some("mersenne"),
                params: vec![("p".to_string(), p.to_string())],
                outcome,
            },
        ));
    }
    if let Some(proth_form) = forms.iter().find(|f| f.kind == FormKind::Proth) {
        let run = run_config(&a.special, &a.common)?;
        let cfg = ProthConfig {
            run,
            max_bases: a.max_bases,
        };
        let (outcome, report) = proth::check(proth_form, &cfg)
            .map_err(|e| anyhow::anyhow!("движок {}: {e}", a.special.engine.name()))?;
        let mut params = vec![
            ("k".to_string(), proth_form.k.to_string()),
            ("n".to_string(), proth_form.exponent.to_string()),
        ];
        if let Some(r) = report {
            params.push(("a".to_string(), r.base.to_string()));
        }
        return Ok((
            common_copy(&a.common),
            Report {
                n,
                source,
                title: format!("Тест Прота, {}·2^{} + 1", proth_form.k, proth_form.exponent),
                engine: a.special.engine.name(),
                form: Some("proth"),
                params,
                outcome,
            },
        ));
    }
    if let Some(riesel) = forms.iter().find(|f| f.kind == FormKind::Riesel) {
        return llr_report(n, source, riesel.clone(), &a.special, &a.common);
    }
    // Вид не найден — это ошибка ввода, а не вердикт.
    bail!(
        "число не подходит ни под один особый тест: это не 2^p − 1, не k·2^n + 1 и не k·2^n − 1 \
         с нечётным k; используйте mr или bpsw"
    );
}

fn llr_report(
    n: Integer,
    source: String,
    form: special::SpecialForm,
    flags: &SpecialFlags,
    common: &CommonArgs,
) -> Result<(CommonArgs, Report)> {
    // k = 1 — это Мерсенн, для него есть отдельный, более быстрый тест.
    if form.k == 1 {
        let p = form.exponent as u64;
        let run = run_config(flags, common)?;
        let cfg = LlConfig {
            run,
            factor_limit: lucas_lehmer::DEFAULT_FACTOR_LIMIT,
        };
        let outcome = lucas_lehmer::check(p, &cfg)
            .map_err(|e| anyhow::anyhow!("движок {}: {e}", flags.engine.name()))?;
        return Ok((
            common_copy(common),
            Report {
                n,
                source,
                title: format!("Тест Люка–Лемера, p = {p}"),
                engine: flags.engine.name(),
                form: Some("mersenne"),
                params: vec![("p".to_string(), p.to_string())],
                outcome,
            },
        ));
    }
    let run = run_config(flags, common)?;
    let cfg = LlrConfig { run, fast_path: true };
    let (outcome, report) =
        llr::check(&form, &cfg).map_err(|e| anyhow::anyhow!("движок {}: {e}", flags.engine.name()))?;
    let mut params = vec![
        ("k".to_string(), form.k.to_string()),
        ("n".to_string(), form.exponent.to_string()),
    ];
    if let Some(r) = report {
        params.push(("P".to_string(), r.p.to_string()));
        params.push(("u0".to_string(), llr::shorten(&r.u0)));
        params.push((
            "start".to_string(),
            if r.fast_path {
                "P = 4"
            } else {
                "универсальный подбор"
            }
            .to_string(),
        ));
    }
    Ok((
        common_copy(common),
        Report {
            n,
            source,
            title: format!("Тест LLR, {}·2^{} − 1", form.k, form.exponent),
            engine: flags.engine.name(),
            form: Some("riesel"),
            params,
            outcome,
        },
    ))
}

// ---- вспомогательное -------------------------------------------------------

fn read_input(input: &InputArgs) -> Result<(Integer, String)> {
    read_number(input.number.as_deref(), input.file.as_deref())
}

/// Показатель p и число N для теста Люка–Лемера.
fn ll_exponent(a: &LlArgs) -> Result<(u64, Integer, String)> {
    if let Some(p) = a.exponent {
        lucas_lehmer::validate_exponent(p).map_err(|e| anyhow::anyhow!("{e}"))?;
        return Ok((p, lucas_lehmer::modulus(p), format!("--exponent {p}")));
    }
    match (a.number.as_deref(), a.file.as_deref()) {
        (Some(_), Some(_)) => bail!("укажите ровно один источник: --number, --file или --exponent"),
        (None, None) => bail!("укажите --exponent, --number или --file"),
        _ => {}
    }
    let (n, source) = read_number(a.number.as_deref(), a.file.as_deref())?;
    let p = mersenne_exponent(&n)?;
    Ok((p, n, source))
}

/// p из N = 2^p − 1; иначе понятная ошибка.
fn mersenne_exponent(n: &Integer) -> Result<u64> {
    let candidate = Integer::from(n + 1u32);
    if !candidate.is_power_of_two() {
        bail!("N + 1 не является степенью двойки: число не вида 2^p − 1");
    }
    Ok(candidate.significant_bits() as u64 - 1)
}

fn find_form(n: &Integer, kind: FormKind) -> Result<special::SpecialForm> {
    special::form_unchecked(n, kind).with_context(|| {
        format!(
            "число не вида {}",
            match kind {
                FormKind::Proth => "k·2^n + 1 с нечётным k",
                FormKind::Riesel => "k·2^n − 1 с нечётным k",
                FormKind::Mersenne => "2^p − 1",
            }
        )
    })
}

fn run_config(flags: &SpecialFlags, common: &CommonArgs) -> Result<RunConfig> {
    if common.threads > 0 {
        eprintln!(
            "предупреждение: -j/--threads не используется: итерации этих тестов \
             последовательные, потоков не будет"
        );
    }
    EngineKind::ensure_available(flags.engine)?;
    let checkpoint = flags
        .checkpoint
        .as_ref()
        .map(|path| CheckpointConfig::new(path, Duration::from_secs(flags.checkpoint_every)));
    Ok(RunConfig {
        engine: flags.engine,
        trial_limit: common.trial_limit,
        reduction: common.reduction,
        pow: common.powm,
        batch: flags.batch,
        progress: !flags.no_progress && !common.quiet && !common.json,
        checkpoint,
    })
}

fn ring_config(c: &CommonArgs) -> primelib::arith::RingConfig {
    primelib::arith::RingConfig {
        reduction: c.reduction,
        pow: c.powm,
    }
}

fn common_copy(c: &CommonArgs) -> CommonArgs {
    CommonArgs {
        trial_limit: c.trial_limit,
        reduction: c.reduction,
        powm: c.powm,
        threads: c.threads,
        seed: c.seed,
        json: c.json,
        quiet: c.quiet,
        show_number: c.show_number,
    }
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
