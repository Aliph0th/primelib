use crate::arith::{PowMethod, ReductionMode};
use crate::engine::EngineKind;
use crate::primality::lucas::{LucasKind, ParamMethod};
use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

// Every flag carries a one-line summary in its doc comment (shown in `--help`)
// and a longer paragraph in `long_help` (shown in `--help` when it fits and in
// `--help <flag>`). Keep both: the summary must stay short enough for an 80-100
// column terminal, the paragraph explains the default and the edge cases.

const NUMBER_HELP: &str = "\
A number or an expression: 1000003, 0xFF, 0b1011, 2^127-1, 3*2^1000+1, (6)^(2^7)+1.
Operators: + - * / (integer division) ^ ** (power). Underscores are allowed
inside numbers. Exactly one of -n/--number and -f/--file is required.";

const FILE_HELP: &str = "\
A file with a number or an expression (\"-\" reads standard input). Blank lines
and lines starting with '#' are ignored; a file that contains only digits is
read as one number split across lines, so a saved decimal test candidate works
as is. Exactly one of -n/--number and -f/--file is required.";

const TRIAL_LIMIT_HELP: &str = "\
Trial division by all primes up to this bound (default 10000, maximum 100000000).
It runs before the real test: a factor found here ends the run at once, and if n
turns out to be smaller than (limit+1)^2 the answer is a proof of primality.
0 disables trial division.";

const REDUCTION_HELP: &str = "\
How x^2 mod n is reduced (default auto): division takes the remainder directly,
barrett uses two multiplications by a precomputed floor(4^k / n), and kb divides
the high half by k for n = k*2^m +- 1. auto picks by the shape of n: shifts for
2^p-1 and 2^p+1, kb for k*2^n +- 1 with n >= 256 and k below 2^64, division
otherwise. The tests print the selected mode; every mode was cross-checked
against plain division in tests/engine_conformance.rs.";

const POWM_HELP: &str = "\
How a^e mod n is computed (default window): window is a sliding-window
exponentiation on top of the project's own ModRing, gmp calls mpz_powm. Both
give the same answer; gmp is usually faster on a huge exponent. Used by mr,
bpsw and by the Proth criterion.";

const THREADS_HELP: &str = "\
Number of threads for independent Miller-Rabin rounds: random bases in mr and
the optional --extra-rounds in bpsw (default 0 = one thread per CPU core). Only
those rounds run in parallel. The sequential tests (lucas-lehmer, proth, llr,
special) ignore this flag and print a warning when it is set.";

const SEED_HELP: &str = "\
Seed for the random bases (default: derived from the clock and printed in the
report as \"random base seed\"). Pass a fixed seed to make a run with random
bases reproducible; it does not matter when no random base is used.";

const JSON_HELP: &str = "\
Print the report as JSON on stdout instead of text: test, form, engine, bits,
number, params, verdict, stages, notes and total_ms. Progress output is
disabled, because stdout must stay a single JSON document. Conflicts with -q.";

const QUIET_HELP: &str = "\
Print exactly one word on stdout and nothing else: prime, probable_prime or
not_prime. Errors still go to stderr and the exit code is unchanged. Progress is
disabled. Conflicts with --json.";

const SHOW_NUMBER_HELP: &str = "\
Print the number in full. By default it is cut to its first and last 20 digits
unless it has at most 65536 bits, and in --json it is left out above 100 digits.";

const NO_PROGRESS_HELP: &str = "\
Disable progress output: no bar on a terminal, no progress lines when stderr is
redirected. The final report is not affected. Progress is also off in --json and
-q, and is never drawn for runs shorter than 1000 steps.";

const ENGINE_HELP: &str = "\
Modular arithmetic engine (default gmp). gmp is the GMP engine built on ModRing
and is the only one implemented; gwnum and gpu are stubs behind the cargo
features of the same name. There is no silent fallback: if the selected engine
is not built or not available, the run stops with exit code 2.";

const BATCH_HELP: &str = "\
Iterations per batch (default 1000): each batch runs through
ModEngine::square_sub_many and returns to the driver, which then refreshes the
progress bar and decides whether to write a checkpoint. A smaller batch gives
finer progress and more frequent checkpoints at a slight cost in speed.";

const CHECKPOINT_HELP: &str = "\
Write the test state to this file and resume from it: \"--checkpoint state.txt\"
saves the current iteration every --checkpoint-every seconds and after the last
batch, and running the same command again with the same flag continues from the
saved iteration instead of starting over. The file is written atomically
(temporary file, then rename); it stores the test form, its parameters
(p and N, k and n, the Proth base a), the iteration count and the state together
with an FNV checksum. A file left by another test, another number or damaged is
ignored with a warning on stderr and the run starts from the beginning. Without
this flag nothing is written or read. Ctrl+C stops the process immediately; at
most one checkpoint period of work is lost.";

const CHECKPOINT_EVERY_HELP: &str = "\
Seconds between checkpoint writes (default 300; 0 = after every batch). Writes
also happen when the loop ends, so the final state is always on disk. The timer
only limits how much work an interrupted run can lose. Ignored without
--checkpoint.";

const MAX_BASES_HELP: &str = "\
How many prime bases a to try (default 50). The bases are taken in increasing
order (3, 5, 7, ...) and only those with Jacobi (a/N) = -1 are evaluated; a base
that yields r = 1 is uninformative, so the next one is tried. Bases with
a >= N or a = +-1 (mod N) are skipped.";

const FACTOR_LIMIT_HELP: &str = "\
How far to look for a divisor of N = 2^p - 1 before the main loop (default
100000, 0 disables the sieve). Any divisor of a Mersenne number has the form
q = 2*j*p + 1 with q = +-1 (mod 8), so the candidates q = 2*j*p + 1 for
j <= factor_limit are checked with a single small reduction of 2^p mod q. A hit
proves N composite immediately.";

const EXPONENT_HELP: &str = "\
The exponent p of N = 2^p - 1, instead of giving the number itself. \"--exponent
127\" and \"-n 2^127-1\" are the same run; the short form skips building a huge
decimal string just to take its logarithm. Conflicts with -n and -f.";

const ROUNDS_HELP: &str = "\
Number of random bases (default 20 when no base is given in any other way).
Explicit --bases, --prime-bases or the deterministic set for n below
3.3*10^24 take precedence.";

const BASES_HELP: &str = "\
Explicit bases, comma separated and each one an expression: --bases 2,3,5 or
--bases 2^64-59. They are checked before any random base is added.";

const PRIME_BASES_HELP: &str = "\
Add the first K primes (2, 3, 5, ...) as bases (default 0). Useful as a cheap
sanity check on top of random ones.";

const NO_DETERMINISTIC_HELP: &str = "\
Do not use the deterministic base set. Below 3.3*10^24 there are fixed bases
(12 or 13 primes) for which Miller-Rabin is exhaustive, so mr normally returns
a proof there; this flag forces the probabilistic behavior instead. It has no
effect when --bases, --prime-bases or --rounds are given, since those already
override the automatic choice.";

const LUCAS_HELP: &str = "\
Kind of Lucas test (default strong, the classical BPSW choice): standard checks
U_{n+1} = 0, strong checks U_d = 0 or V_{d*2^r} = 0, and extra-strong uses
Baillie parameters P = Q = 5 with one more condition on V.";

const PARAMS_HELP: &str = "\
How the Lucas parameters are chosen for the standard and strong tests (default
selfridge, method A: D = 5, -7, 9, -11, ... with P = 1). selfridge-star is
method A*: the same sequence, but when D gives Q = -1 it takes P = Q = 5
instead. extra-strong ignores this flag.";

const STRENGTHEN_HELP: &str = "\
Add two more checks after a passed Lucas test: V_{n+1} = 2Q and Euler's
criterion for Q. They cannot make a prime look composite, but a failure proves
compositeness.";

const MR_BASE_HELP: &str = "\
Base of the Miller-Rabin stage that starts BPSW (default 2, the base used by
Baillie-PSW itself). An expression is allowed.";

const EXTRA_ROUNDS_HELP: &str = "\
Additional Miller-Rabin rounds with random bases after BPSW passes (default 0).
Each round lowers the error probability by 4x, the seed is printed and -j/--threads
applies, but the answer is still labeled probable prime.";

#[derive(Parser)]
#[command(
    name = "primelib",
    version,
    about = "Primality testing: Miller-Rabin, Baillie-PSW, Lucas-Lehmer, Proth and LLR",
    after_help = "\
EXIT CODES
    0   prime or probable prime
    1   composite
    2   bad input, or the selected engine is not available

NUMBERS
    -n accepts expressions with + - * / ^ ** and parentheses, plus 0x and 0b
    literals: -n \"3*2^1000+1\", -n \"2^127-1\", -n 0xFF. -f reads the same
    from a file, and \"-f -\" reads standard input.

EXAMPLES
    primelib mr -n \"2^127-1\"
    primelib bpsw -f candidate.txt --extra-rounds 10
    primelib lucas-lehmer --exponent 23209
    primelib proth -n \"9*2^81+1\"
    primelib llr -n \"3*2^55-1\" --json
    primelib special -n \"2^4423-1\" --checkpoint ll.txt

    Run \"primelib help <command>\" for the flags of one test, or
    \"primelib <command> --help --explain <flag>\" for one flag's long text."
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
    /// Print the long description of one flag of the given command and exit
    #[arg(long, value_name = "FLAG", global = true, hide = true)]
    pub explain: Option<String>,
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
    #[arg(short = 'n', long, allow_hyphen_values = true, long_help = NUMBER_HELP)]
    pub number: Option<String>,
    /// File with a number or expression ("-" reads standard input)
    #[arg(short = 'f', long, long_help = FILE_HELP)]
    pub file: Option<PathBuf>,
}

/// Flags shared by every test.
#[derive(Args)]
pub struct CommonArgs {
    /// Trial division by primes up to this bound (0 disables it)
    #[arg(
        long,
        default_value_t = 10_000,
        value_parser = clap::value_parser!(u32).range(0..=100_000_000),
        long_help = TRIAL_LIMIT_HELP
    )]
    pub trial_limit: u32,
    /// How to reduce modulo n
    #[arg(
        long,
        value_enum,
        default_value_t = ReductionMode::Auto,
        long_help = REDUCTION_HELP
    )]
    pub reduction: ReductionMode,
    /// Modular exponentiation implementation
    #[arg(
        long,
        value_enum,
        default_value_t = PowMethod::Window,
        long_help = POWM_HELP
    )]
    pub powm: PowMethod,
    /// Threads for parallel rounds (0 = one per core)
    #[arg(short = 'j', long, default_value_t = 0, long_help = THREADS_HELP)]
    pub threads: usize,
    /// Seed for the random bases (default: taken from the clock)
    #[arg(long, long_help = SEED_HELP)]
    pub seed: Option<u64>,
    /// JSON report
    #[arg(long, conflicts_with = "quiet", long_help = JSON_HELP)]
    pub json: bool,
    /// Print only prime / probable_prime / not_prime
    #[arg(short, long, long_help = QUIET_HELP)]
    pub quiet: bool,
    /// Print the number in full even when it is long
    #[arg(long, long_help = SHOW_NUMBER_HELP)]
    pub show_number: bool,
    /// Do not draw the progress bar
    #[arg(long, long_help = NO_PROGRESS_HELP)]
    pub no_progress: bool,
}

/// Flags shared by the three "special" tests: engine, batching, checkpoints.
#[derive(Args)]
pub struct SpecialFlags {
    /// Modular arithmetic engine
    #[arg(
        long,
        value_enum,
        default_value_t = EngineKind::Gmp,
        long_help = ENGINE_HELP
    )]
    pub engine: EngineKind,
    /// Iterations per batch (progress and checkpoints are updated between batches)
    #[arg(
        long,
        default_value_t = crate::engine::DEFAULT_BATCH,
        value_parser = clap::value_parser!(u64).range(1..),
        long_help = BATCH_HELP
    )]
    pub batch: u64,
    /// File to resume a long test from
    #[arg(long, value_name = "FILE", long_help = CHECKPOINT_HELP)]
    pub checkpoint: Option<PathBuf>,
    /// Checkpoint write period in seconds (0 = after every batch)
    #[arg(
        long,
        default_value_t = 300,
        value_parser = clap::value_parser!(u64),
        long_help = CHECKPOINT_EVERY_HELP
    )]
    pub checkpoint_every: u64,
}

#[derive(Args)]
pub struct MrArgs {
    #[command(flatten)]
    pub input: InputArgs,
    #[command(flatten)]
    pub common: CommonArgs,
    /// Number of random bases (20 unless bases are given some other way)
    #[arg(short, long, long_help = ROUNDS_HELP)]
    pub rounds: Option<usize>,
    /// Explicit bases, comma separated: --bases 2,3,5 (expressions allowed)
    #[arg(short, long, value_delimiter = ',', long_help = BASES_HELP)]
    pub bases: Vec<String>,
    /// Add the first K primes as bases
    #[arg(long, default_value_t = 0, long_help = PRIME_BASES_HELP)]
    pub prime_bases: usize,
    /// Do not use the deterministic base set for n < 3.3e24
    #[arg(long, long_help = NO_DETERMINISTIC_HELP)]
    pub no_deterministic: bool,
}

#[derive(Args)]
pub struct BpswArgs {
    #[command(flatten)]
    pub input: InputArgs,
    #[command(flatten)]
    pub common: CommonArgs,
    /// Kind of Lucas test
    #[arg(
        long,
        value_enum,
        default_value_t = LucasKind::Strong,
        long_help = LUCAS_HELP
    )]
    pub lucas: LucasKind,
    /// Parameter selection for the standard and strong tests
    #[arg(
        long,
        value_enum,
        default_value_t = ParamMethod::Selfridge,
        long_help = PARAMS_HELP
    )]
    pub params: ParamMethod,
    /// Extra checks: V_{n+1} = 2Q and Euler's criterion for Q
    #[arg(long, long_help = STRENGTHEN_HELP)]
    pub strengthen: bool,
    /// Base of the Miller-Rabin stage
    #[arg(long, default_value = "2", long_help = MR_BASE_HELP)]
    pub mr_base: String,
    /// Additional Miller-Rabin rounds with random bases at the end
    #[arg(long, default_value_t = 0, long_help = EXTRA_ROUNDS_HELP)]
    pub extra_rounds: usize,
}

/// Lucas-Lehmer: the number is N = 2^p - 1, or just its exponent p.
#[derive(Args)]
pub struct LlArgs {
    /// Number or expression
    #[arg(short = 'n', long, allow_hyphen_values = true, long_help = NUMBER_HELP)]
    pub number: Option<String>,
    /// File with a number or expression ("-" reads standard input)
    #[arg(short = 'f', long, long_help = FILE_HELP)]
    pub file: Option<PathBuf>,
    /// Exponent p of N = 2^p - 1 (instead of -n/-f)
    #[arg(
        long,
        value_name = "P",
        conflicts_with_all = ["number", "file"],
        long_help = EXPONENT_HELP
    )]
    pub exponent: Option<u64>,
    #[command(flatten)]
    pub common: CommonArgs,
    #[command(flatten)]
    pub special: SpecialFlags,
    /// How far to search divisors q = 2*j*p + 1 (0 disables the sieve)
    #[arg(
        long,
        default_value_t = crate::primality::lucas_lehmer::DEFAULT_FACTOR_LIMIT,
        long_help = FACTOR_LIMIT_HELP
    )]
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
        default_value_t = crate::primality::proth::DEFAULT_MAX_BASES,
        value_parser = clap::value_parser!(usize),
        long_help = MAX_BASES_HELP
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
    #[arg(
        long,
        default_value_t = crate::primality::proth::DEFAULT_MAX_BASES,
        long_help = MAX_BASES_HELP
    )]
    pub max_bases: usize,
    /// How far to search Mersenne divisors (Mersenne numbers only)
    #[arg(
        long,
        default_value_t = crate::primality::lucas_lehmer::DEFAULT_FACTOR_LIMIT,
        long_help = FACTOR_LIMIT_HELP
    )]
    pub factor_limit: u64,
}
