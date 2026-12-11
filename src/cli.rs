use clap::{Args, Parser, Subcommand};
use primelib::arith::{PowMethod, ReductionMode};
use primelib::engine::EngineKind;
use primelib::primality::lucas::{LucasKind, ParamMethod};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "primelib",
    version,
    about = "Primality testing: Miller-Rabin, Baillie-PSW, Lucas-Lehmer, Proth and LLR"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Miller-Rabin strong probable prime test
    #[command(visible_alias = "miller-rabin")]
    Mr(MrArgs),
    /// Baillie-PSW: Miller-Rabin to one base, then a Lucas test
    #[command(visible_alias = "baillie-psw")]
    Bpsw(BpswArgs),
    /// Lucas-Lehmer test for N = 2^p - 1
    #[command(visible_alias = "ll")]
    LucasLehmer(LlArgs),
    /// Proth test for N = k*2^n + 1
    Proth(ProthArgs),
    /// Lucas-Lehmer-Riesel test for N = k*2^n - 1
    Llr(LlrArgs),
    /// Detect the number's form and run the matching test
    Special(SpecialCmdArgs),
}

#[derive(Args)]
#[group(required = true, multiple = false)]
pub struct InputArgs {
    /// Number or expression: 1000003, 0xFF, 2^127-1, 3*2^1000+1
    #[arg(short = 'n', long, allow_hyphen_values = true)]
    pub number: Option<String>,
    /// File with a number or expression ("-" reads standard input)
    #[arg(short = 'f', long)]
    pub file: Option<PathBuf>,
}

#[derive(Args)]
pub struct CommonArgs {
    /// Trial division by primes up to this bound (0 disables it)
    #[arg(long, default_value_t = 10_000, value_parser = clap::value_parser!(u32).range(0..=100_000_000))]
    pub trial_limit: u32,
    /// How to reduce modulo n
    #[arg(long, value_enum, default_value_t = ReductionMode::Auto)]
    pub reduction: ReductionMode,
    /// Modular exponentiation implementation
    #[arg(long, value_enum, default_value_t = PowMethod::Window)]
    pub powm: PowMethod,
    /// Threads for parallel rounds (0 = one per core)
    #[arg(short = 'j', long, default_value_t = 0)]
    pub threads: usize,
    /// Seed for the random bases (default: taken from the clock)
    #[arg(long)]
    pub seed: Option<u64>,
    /// JSON report
    #[arg(long, conflicts_with = "quiet")]
    pub json: bool,
    /// Print only prime / probable_prime / not_prime
    #[arg(short, long)]
    pub quiet: bool,
    /// Print the number in full even when it is long
    #[arg(long)]
    pub show_number: bool,
    /// Do not draw the progress bar
    #[arg(long)]
    pub no_progress: bool,
}

/// Flags shared by the three "special" tests: engine, batching, checkpoints.
#[derive(Args)]
pub struct SpecialFlags {
    /// Modular arithmetic engine
    #[arg(long, value_enum, default_value_t = EngineKind::Gmp)]
    pub engine: EngineKind,
    /// Iterations per batch (progress and checkpoints are updated between batches)
    #[arg(
        long,
        default_value_t = primelib::engine::DEFAULT_BATCH,
        value_parser = clap::value_parser!(u64).range(1..)
    )]
    pub batch: u64,
    /// File to resume a long test from
    #[arg(long, value_name = "FILE")]
    pub checkpoint: Option<PathBuf>,
    /// Checkpoint write period in seconds (0 = after every batch)
    #[arg(long, default_value_t = 300, value_parser = clap::value_parser!(u64))]
    pub checkpoint_every: u64,
}

#[derive(Args)]
pub struct MrArgs {
    #[command(flatten)]
    pub input: InputArgs,
    #[command(flatten)]
    pub common: CommonArgs,
    /// Number of random bases (20 unless bases are given some other way)
    #[arg(short, long)]
    pub rounds: Option<usize>,
    /// Explicit bases, comma separated: --bases 2,3,5 (expressions allowed)
    #[arg(short, long, value_delimiter = ',')]
    pub bases: Vec<String>,
    /// Add the first K primes as bases
    #[arg(long, default_value_t = 0)]
    pub prime_bases: usize,
    /// Do not use the deterministic base set for n < 3.3e24
    #[arg(long)]
    pub no_deterministic: bool,
}

#[derive(Args)]
pub struct BpswArgs {
    #[command(flatten)]
    pub input: InputArgs,
    #[command(flatten)]
    pub common: CommonArgs,
    /// Kind of Lucas test
    #[arg(long, value_enum, default_value_t = LucasKind::Strong)]
    pub lucas: LucasKind,
    /// Parameter selection for the standard and strong tests
    #[arg(long, value_enum, default_value_t = ParamMethod::Selfridge)]
    pub params: ParamMethod,
    /// Extra checks: V_{n+1} = 2Q and Euler's criterion for Q
    #[arg(long)]
    pub strengthen: bool,
    /// Base of the Miller-Rabin stage
    #[arg(long, default_value = "2")]
    pub mr_base: String,
    /// Additional Miller-Rabin rounds with random bases at the end
    #[arg(long, default_value_t = 0)]
    pub extra_rounds: usize,
}

/// Lucas-Lehmer: the number is N = 2^p - 1, or just its exponent p.
#[derive(Args)]
pub struct LlArgs {
    /// Number or expression
    #[arg(short = 'n', long, allow_hyphen_values = true)]
    pub number: Option<String>,
    /// File with a number or expression ("-" reads standard input)
    #[arg(short = 'f', long)]
    pub file: Option<PathBuf>,
    /// Exponent p of N = 2^p - 1 (instead of -n/-f)
    #[arg(long, value_name = "P", conflicts_with_all = ["number", "file"])]
    pub exponent: Option<u64>,
    #[command(flatten)]
    pub common: CommonArgs,
    #[command(flatten)]
    pub special: SpecialFlags,
    /// How far to search divisors q = 2*j*p + 1 (0 disables the sieve)
    #[arg(long, default_value_t = primelib::primality::lucas_lehmer::DEFAULT_FACTOR_LIMIT)]
    pub factor_limit: u64,
}

#[derive(Args)]
pub struct ProthArgs {
    #[command(flatten)]
    pub input: InputArgs,
    #[command(flatten)]
    pub common: CommonArgs,
    #[command(flatten)]
    pub special: SpecialFlags,
    /// How many bases a to try before giving up
    #[arg(
        long,
        default_value_t = primelib::primality::proth::DEFAULT_MAX_BASES,
        value_parser = clap::value_parser!(usize)
    )]
    pub max_bases: usize,
}

#[derive(Args)]
pub struct LlrArgs {
    #[command(flatten)]
    pub input: InputArgs,
    #[command(flatten)]
    pub common: CommonArgs,
    #[command(flatten)]
    pub special: SpecialFlags,
}

#[derive(Args)]
pub struct SpecialCmdArgs {
    #[command(flatten)]
    pub input: InputArgs,
    #[command(flatten)]
    pub common: CommonArgs,
    #[command(flatten)]
    pub special: SpecialFlags,
    /// How many bases a to try before giving up (Proth only)
    #[arg(long, default_value_t = primelib::primality::proth::DEFAULT_MAX_BASES)]
    pub max_bases: usize,
    /// How far to search Mersenne divisors (Mersenne numbers only)
    #[arg(long, default_value_t = primelib::primality::lucas_lehmer::DEFAULT_FACTOR_LIMIT)]
    pub factor_limit: u64,
}
