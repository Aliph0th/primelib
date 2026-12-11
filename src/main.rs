// CLI dispatch. The command tree and the report printer live in the library
// crate (`primelib::cli`); this binary parses the arguments, runs the test and
// maps the outcome to an exit code.
use anyhow::{bail, Context as _, Result};
use clap::Parser;
use primelib::cli::args::{
    BpswArgs, Cli, Command, CommonArgs, InputArgs, LlArgs, LlrArgs, MrArgs, ProthArgs, SpecialCmdArgs,
    SpecialFlags,
};
use primelib::cli::report;
use primelib::engine::{CheckpointConfig, EngineError, EngineKind, RunConfig};
use primelib::input::{parse_expression, read_number};
use primelib::primality::llr::{self, LlrConfig};
use primelib::primality::lucas::LucasKind;
use primelib::primality::lucas_lehmer::{self, LlConfig};
use primelib::primality::proth::{self, ProthConfig};
use primelib::primality::special::{self, FormKind};
use primelib::primality::{bpsw, miller_rabin, Outcome};
use primelib::progress::Progress;
use rug::Integer;
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Result of one run: verdict, header and parameters for the report.
struct RunReport {
    n: Integer,
    source: String,
    title: String,
    engine: &'static str,
    form: Option<&'static str>,
    params: Vec<(String, String)>,
    outcome: Outcome,
}

fn main() -> ExitCode {
    // `--explain <flag>` prints one flag's long description and stops. It is
    // handled before clap parses, because the input group is required and
    // `--explain` must work without a number, and because the flag to explain is
    // usually written as `--flag` itself.
    let args: Vec<String> = std::env::args().collect();
    if let Some(flag) = explain_request(&args) {
        let command = args.get(1).cloned().unwrap_or_default();
        return match primelib::cli::explain(&command, &flag) {
            Ok(text) => {
                print!("{text}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::from(2)
            }
        };
    }
    match run(Cli::parse()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(2)
        }
    }
}

/// Reads the flag to explain: `--explain=<flag>` or `--explain <flag>`, where
/// the flag itself is accepted as `--flag`, `-f` or `flag`.
fn explain_request(args: &[String]) -> Option<String> {
    let at = args
        .iter()
        .position(|a| a == "--explain" || a.starts_with("--explain="))?;
    let head = &args[at];
    if let Some(value) = head.strip_prefix("--explain=") {
        return Some(value.to_string());
    }
    args.get(at + 1).cloned()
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

// ---- existing tests --------------------------------------------------------

fn run_mr(a: &MrArgs) -> Result<(CommonArgs, RunReport)> {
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
    let mut bar = bar_for(&a.common, true);
    let outcome = miller_rabin::check(&n, &cfg, bar.as_mut());
    Ok((
        common_copy(&a.common),
        RunReport {
            n,
            source,
            title: "Miller-Rabin".to_string(),
            engine: "gmp",
            form: None,
            params: Vec::new(),
            outcome,
        },
    ))
}

fn run_bpsw(a: &BpswArgs) -> Result<(CommonArgs, RunReport)> {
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
    let mut bar = bar_for(&a.common, true);
    let outcome = bpsw::check(&n, &cfg, bar.as_mut());
    Ok((
        common_copy(&a.common),
        RunReport {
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

// ---- special tests ---------------------------------------------------------

fn run_ll(a: &LlArgs) -> Result<(CommonArgs, RunReport)> {
    let (p, n, source) = ll_exponent(a)?;
    let run = run_config(&a.special, &a.common)?;
    let cfg = LlConfig {
        run,
        factor_limit: a.factor_limit,
    };
    let mut bar = bar_for_special(&a.special, &a.common);
    let outcome =
        lucas_lehmer::check(p, &cfg, bar.as_mut()).map_err(|e| engine_error(a.special.engine, e))?;
    Ok((
        common_copy(&a.common),
        RunReport {
            n,
            source,
            title: format!("Lucas-Lehmer test, p = {p}"),
            engine: a.special.engine.name(),
            form: Some("mersenne"),
            params: vec![("p".to_string(), p.to_string())],
            outcome,
        },
    ))
}

fn run_proth(a: &ProthArgs) -> Result<(CommonArgs, RunReport)> {
    let (n, source) = read_input(&a.input)?;
    let form = find_form(&n, FormKind::Proth)?;
    let run = run_config(&a.special, &a.common)?;
    let cfg = ProthConfig {
        run,
        max_bases: a.max_bases,
    };
    let mut bar = bar_for_special(&a.special, &a.common);
    let (outcome, extra) =
        proth::check(&form, &cfg, bar.as_mut()).map_err(|e| engine_error(a.special.engine, e))?;
    let mut params = base_params(&form);
    if let Some(r) = extra {
        params.push(("a".to_string(), r.base.to_string()));
    }
    Ok((
        common_copy(&a.common),
        RunReport {
            n,
            source,
            title: proth_title(&form),
            engine: a.special.engine.name(),
            form: Some("proth"),
            params,
            outcome,
        },
    ))
}

fn run_llr(a: &LlrArgs) -> Result<(CommonArgs, RunReport)> {
    let (n, source) = read_input(&a.input)?;
    let form = find_form(&n, FormKind::Riesel)?;
    llr_report(n, source, form, &a.special, &a.common)
}

fn run_special(a: &SpecialCmdArgs) -> Result<(CommonArgs, RunReport)> {
    let (n, source) = read_input(&a.input)?;
    let forms = special::detect_form(&n);
    // Mersenne is a special case of LLR with a faster, simpler test.
    if let Some(mersenne) = forms.iter().find(|f| f.kind == FormKind::Mersenne) {
        let p = mersenne.exponent as u64;
        let run = run_config(&a.special, &a.common)?;
        let cfg = LlConfig {
            run,
            factor_limit: a.factor_limit,
        };
        let mut bar = bar_for_special(&a.special, &a.common);
        let outcome =
            lucas_lehmer::check(p, &cfg, bar.as_mut()).map_err(|e| engine_error(a.special.engine, e))?;
        return Ok((
            common_copy(&a.common),
            RunReport {
                n,
                source,
                title: format!("Lucas-Lehmer test, p = {p}"),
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
        let mut bar = bar_for_special(&a.special, &a.common);
        let (outcome, extra) =
            proth::check(proth_form, &cfg, bar.as_mut()).map_err(|e| engine_error(a.special.engine, e))?;
        let mut params = base_params(proth_form);
        if let Some(r) = extra {
            params.push(("a".to_string(), r.base.to_string()));
        }
        return Ok((
            common_copy(&a.common),
            RunReport {
                n,
                source,
                title: proth_title(proth_form),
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
    // No form found is an input error, not a verdict.
    bail!(
        "the number fits none of the special tests: it is not 2^p - 1, not k*2^n + 1 and not \
         k*2^n - 1 with odd k; use mr or bpsw"
    );
}

fn llr_report(
    n: Integer,
    source: String,
    form: special::SpecialForm,
    flags: &SpecialFlags,
    common: &CommonArgs,
) -> Result<(CommonArgs, RunReport)> {
    // k = 1 is Mersenne: use the dedicated, faster test.
    if form.k == 1 {
        let p = form.exponent as u64;
        let run = run_config(flags, common)?;
        let cfg = LlConfig {
            run,
            factor_limit: lucas_lehmer::DEFAULT_FACTOR_LIMIT,
        };
        let mut bar = bar_for_special(flags, common);
        let outcome =
            lucas_lehmer::check(p, &cfg, bar.as_mut()).map_err(|e| engine_error(flags.engine, e))?;
        return Ok((
            common_copy(common),
            RunReport {
                n,
                source,
                title: format!("Lucas-Lehmer test, p = {p}"),
                engine: flags.engine.name(),
                form: Some("mersenne"),
                params: vec![("p".to_string(), p.to_string())],
                outcome,
            },
        ));
    }
    let run = run_config(flags, common)?;
    let cfg = LlrConfig { run, fast_path: true };
    let mut bar = bar_for_special(flags, common);
    let (outcome, extra) =
        llr::check(&form, &cfg, bar.as_mut()).map_err(|e| engine_error(flags.engine, e))?;
    let mut params = base_params(&form);
    if let Some(r) = extra {
        params.push(("P".to_string(), r.p.to_string()));
        params.push(("u0".to_string(), llr::shorten(&r.u0)));
        params.push((
            "start".to_string(),
            if r.fast_path { "P = 4" } else { "universal search" }.to_string(),
        ));
    }
    Ok((
        common_copy(common),
        RunReport {
            n,
            source,
            title: format!("LLR test, {}*2^{} - 1", form.k, form.exponent),
            engine: flags.engine.name(),
            form: Some("riesel"),
            params,
            outcome,
        },
    ))
}

// ---- helpers ---------------------------------------------------------------

/// A bar for the step-by-step stages of Miller-Rabin and BPSW.
fn bar_for(common: &CommonArgs, enabled: bool) -> Option<Progress> {
    Progress::if_enabled(enabled && !common.no_progress && !common.quiet && !common.json)
}

fn bar_for_special(flags: &SpecialFlags, common: &CommonArgs) -> Option<Progress> {
    let _ = flags;
    bar_for(common, true)
}

fn engine_error(kind: EngineKind, e: EngineError) -> anyhow::Error {
    anyhow::anyhow!("engine {}: {e}", kind.name())
}

fn base_params(form: &special::SpecialForm) -> Vec<(String, String)> {
    vec![
        ("k".to_string(), form.k.to_string()),
        ("n".to_string(), form.exponent.to_string()),
    ]
}

fn proth_title(form: &special::SpecialForm) -> String {
    format!("Proth test, {}*2^{} + 1", form.k, form.exponent)
}

fn read_input(input: &InputArgs) -> Result<(Integer, String)> {
    read_number(input.number.as_deref(), input.file.as_deref())
}

/// Exponent p and the number N for the Lucas-Lehmer test.
fn ll_exponent(a: &LlArgs) -> Result<(u64, Integer, String)> {
    if let Some(p) = a.exponent {
        lucas_lehmer::validate_exponent(p).map_err(|e| anyhow::anyhow!("{e}"))?;
        return Ok((p, lucas_lehmer::modulus(p), format!("--exponent {p}")));
    }
    match (a.number.as_deref(), a.file.as_deref()) {
        (Some(_), Some(_)) => bail!("give exactly one source: --number, --file or --exponent"),
        (None, None) => bail!("give --exponent, --number or --file"),
        _ => {}
    }
    let (n, source) = read_number(a.number.as_deref(), a.file.as_deref())?;
    let p = mersenne_exponent(&n)?;
    Ok((p, n, source))
}

/// p for N = 2^p - 1; otherwise a clear error.
fn mersenne_exponent(n: &Integer) -> Result<u64> {
    let candidate = Integer::from(n + 1u32);
    if !candidate.is_power_of_two() {
        bail!("N + 1 is not a power of two: the number is not of the form 2^p - 1");
    }
    Ok(candidate.significant_bits() as u64 - 1)
}

fn find_form(n: &Integer, kind: FormKind) -> Result<special::SpecialForm> {
    special::form_unchecked(n, kind).with_context(|| {
        format!(
            "the number is not of the form {}",
            match kind {
                FormKind::Proth => "k*2^n + 1 with odd k",
                FormKind::Riesel => "k*2^n - 1 with odd k",
                FormKind::Mersenne => "2^p - 1",
            }
        )
    })
}

fn run_config(flags: &SpecialFlags, common: &CommonArgs) -> Result<RunConfig> {
    if common.threads > 0 {
        eprintln!("warning: -j/--threads is ignored: the iterations of these tests are sequential");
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
        progress: !common.no_progress && !common.quiet && !common.json,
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
        no_progress: c.no_progress,
    }
}

fn bpsw_title(a: &BpswArgs) -> String {
    let params = match a.lucas {
        LucasKind::ExtraStrong => "Baillie parameters",
        _ => match a.params {
            primelib::primality::lucas::ParamMethod::Selfridge => "Selfridge parameters",
            primelib::primality::lucas::ParamMethod::SelfridgeStar => "Selfridge A* parameters",
        },
    };
    format!("BPSW ({} Lucas test, {params})", bpsw::kind_name(a.lucas))
}

fn parse_base(s: &str) -> Result<Integer> {
    let b = parse_expression(s).map_err(|e| anyhow::anyhow!("base \"{s}\": {e}"))?;
    if b < 2 {
        bail!("base \"{s}\" must be at least 2");
    }
    Ok(b)
}

fn time_seed() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}
