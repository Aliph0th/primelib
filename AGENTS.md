# AGENTS.md

Guidance for coding agents working in this repository.

## What this project is

`primelib` is a small Rust CLI that tests arbitrarily large integers for primality.
All long-arithmetic primitives (multiply, square, `div_rem`, shifts) come from GMP through
the `rug` crate; every primality algorithm is implemented here.

Five tests are available:

| Command | Applies to | Result |
|---|---|---|
| `mr` | any odd `n` | probable prime; deterministic below 3.3·10^24 |
| `bpsw` | any odd `n` | probable prime; proof below 2^64 |
| `lucas-lehmer` / `ll` | `N = 2^p − 1` | deterministic proof |
| `proth` | `N = k·2^n + 1`, odd `k < 2^n` | deterministic proof (Proth's theorem) |
| `llr` | `N = k·2^n − 1`, odd `k < 2^n` | deterministic proof (Lucas–Lehmer–Riesel) |
| `special` | any | detects the form and dispatches to the right test |

## Hard rules

- **Do not use `rug`'s ready-made number theory**: no `is_probably_prime`, no `Integer::jacobi`,
  no `next_prime`, no `pow_mod` shortcuts. `--powm gmp` may use `mpz_powm` (pre-existing behavior);
  everything else is ours. Jacobi lives in `src/arith/jacobi.rs`.
- **Do not change existing `mr`/`bpsw` behavior.** `tests/known_numbers.rs` guards it.
- **User-facing output, error messages, `--help` **
  Identifiers, type names and this file are English. Keep the existing tone: plain, technical,
  no marketing.
- Formatting: `rustfmt` with `max_width = 110` (`cargo fmt` before finishing).
  Prefer small explicit functions over clever abstractions; the codebase uses plain loops
  and `Option`/`enum` control flow rather than trait objects.

## Build and test

Windows needs the GNU Rust toolchain plus MSYS2 (`diffutils m4 make mingw-w64-x86_64-gcc`);
the project path must not contain spaces. Linux/macOS need `gcc`, `make`, `m4`, `diffutils`.

```sh
cargo build --release     # first build compiles GMP; takes minutes
cargo test                # ~10–20 s, 29 tests
cargo test --test special_forms
cargo test --test engine_conformance
```

Manual smoke checks:

```sh
./target/release/primelib lucas-lehmer --exponent 127
./target/release/primelib proth -n "9*2^81+1"
./target/release/primelib llr -n "3*2^55-1"
./target/release/primelib special -n "2^4423-1"
./target/release/primelib llr -n "3*2^55-1" --json
```

Exit codes: `0` prime (or probable prime), `1` composite, `2` bad input or unavailable engine.

## Module map

```
src/main.rs            CLI dispatch, error → exit-code mapping, report assembly
src/cli.rs             clap definitions; one arg struct per subcommand
src/report.rs          text/JSON report (fields: test, form, engine, bits, number, params, …)
src/lib.rs             library root: arith, engine, input, primality
src/input/             number/expression parsing (`3*2^1000+1`, 0x…, 0b…, `-f -` = stdin)
src/arith/ring.rs      ModRing: reduction modes + sliding-window pow
src/arith/jacobi.rs    Jacobi symbol and gcd with a small number
src/arith/sieve.rs     Eratosthenes sieve
src/engine/mod.rs      ModEngine trait, EngineError, EngineKind, RunConfig, Driver,
                       Checkpoint/Resume, constant_loop
src/engine/gmp.rs      GmpEngine (the only working engine) over ModRing
src/engine/gwnum.rs    stub, feature `gwnum`
src/engine/gpu.rs      stub, feature `gpu`
src/primality/mod.rs   Verdict, Step, Stage, Pipeline (timed stages), Outcome
src/primality/trial.rs prechecks + grouped trial division
src/primality/lucas.rs Selfridge/Baillie params, V_k chain, three Lucas test kinds (BPSW)
src/primality/bpsw.rs  BPSW assembly
src/primality/miller_rabin.rs  strong test, parallel bases, `mr` command
src/primality/special.rs       detect_form / form_unchecked (Mersenne, Proth, Riesel)
src/primality/lucas_lehmer.rs  LL test + Mersenne divisor sieve
src/primality/proth.rs         Proth test
src/primality/llr.rs           LLR test, P selection, V_k ladder over ModEngine
tests/known_numbers.rs   existing MR/BPSW/Lucas regression suite
tests/special_forms.rs   the three special tests, form detection, checkpoints
tests/engine_conformance.rs  engine vs ModRing, kb reduction vs division
```

## The engine abstraction (important)

The three special tests are long runs of "square, subtract a small constant, reduce".
That inner step is what accelerators replace, so tests never hold `rug::Integer` in the loop.
They go through:

```rust
pub trait ModEngine {
    type State;
    fn init(&mut self, x: &Integer) -> EngineResult<Self::State>;
    fn square_sub(&mut self, a: &mut Self::State, c: u32);
    fn mul_sub(&mut self, a: &mut Self::State, b: &Self::State, c: u32);
    fn square_sub_many(&mut self, a: &mut Self::State, c: u32, count: u64); // batching is required
    fn to_integer(&mut self, a: &Self::State) -> Integer;
    fn is_zero(&mut self, a: &Self::State) -> bool;
}
```

- `square_sub_many` exists so a GPU engine can run a whole batch without returning data to the host.
  Test loops call it in `--batch` chunks (default 1000); between chunks the `Driver` prints progress
  (at most once per second, only if the run has more than 10 000 steps) and writes checkpoints.
- `EngineError` is typed (`Unavailable`, `OutOfMemory`, `Roundoff`, `NotSupported`, `Invalid`,
  `Internal`). Tests must propagate it instead of returning a verdict. A round-off error from a
  floating-point FFT means "retry with a larger FFT", never a guess.
- `--engine` never silently falls back: an unsupported engine exits with code 2.
- To add an engine: implement `ModEngine` in a new module, gate it behind a cargo feature, and
  return `EngineError::Unavailable` from `EngineKind::ensure_available` when the feature is off.
  Compare it against `GmpEngine` in `tests/engine_conformance.rs`.

## Algorithms and invariants

**Lucas–Lehmer** (`lucas_lehmer.rs`): `s₀ = 4`, `s ← s² − 2`, `p − 2` iterations; prime iff `s ≡ 0`.
`p` must be prime (composite `p` is rejected before the loop) and `p ≥ 2` (validated). Before the
loop, sieve divisors `q = 2jp + 1` with `q ≡ ±1 (mod 8)`, testing `2^p ≡ 1 (mod q)` on `u128`.
Skips `q == N`, otherwise `M_3 = 7` reports its own value as a divisor.

**Proth** (`proth.rs`): find `a` with `(a/N) = −1` (Jacobi), compute `r = a^((N−1)/2)`.
`r ≡ −1` and `k < 2^n` ⇒ `Prime`; `r ≢ ±1` ⇒ `NotPrime`; `r ≡ 1` ⇒ try the next `a`
(up to `--max-bases`), and only if all bases are uninformative ⇒ `ProbablePrime`.
Outside `k < 2^n` the same `r ≡ −1` is only Euler's criterion ⇒ `ProbablePrime`, say so in the reason.
`N` is checked for being a perfect square first, and bases `a ≥ N` or `a ≡ ±1 (mod N)` are skipped.

**LLR** (`llr.rs`): `u₀ = V_k(P, 1) mod N`, then `n − 2` steps `u ← u² − 2`; prime iff `u ≡ 0`.
Choose `P` (3, 4, 5, …) with `((P−2)/N) = +1` and `((P+2)/N) = −1`; a zero symbol with a proper gcd
means a factor. `k = 1` is Mersenne and must be dispatched to `lucas_lehmer`. The doubling ladder
`V_{2m} = V_m² − 2`, `V_{2m+1} = V_m·V_{m+1} − P` must only use `square_sub`/`mul_sub`, so any engine
can run it. Fast path `P = 4` is allowed only while `tests/special_forms.rs` proves it agrees with the
universal search. If no `P` is found within 1000 attempts, return an error — never a verdict.

**`detect_form`** (`special.rs`): returns only the *provable* domain (`k < 2^m`; for Mersenne `k = 1`
and `p = log2(N+1)`, taken from `N + 1`, not from `N`). Explicit `proth`/`llr` subcommands accept
non-provable inputs through `form_unchecked` and downgrade the answer to `ProbablePrime`.

**Reduction modes** (`arith/ring.rs`): `auto`/`division`/`barrett`/`kb`. `kb` is for `k·2^m ± 1`:
`x = hi·2^m + lo`, `hi = qk + r`, `x ≡ lo + r·2^m ∓ q` (minus for Proth, plus for Riesel); it is only
valid for `x < N²` and must fall back to division otherwise. `auto` enables it for Proth/Riesel when
the exponent `m ≥ 256` and `k` fits `u64`; Mersenne/Fermat keep shift reduction.

Edge cases already handled — do not regress them: `s² − 2` going negative for `s ∈ {0, 1}`
(`ModRing::reduce` normalizes), `q == N` in the Mersenne sieve, `n − 2` iterations for LLR requiring
`n > 2`, Mersenne `p` validated against shift overflow.

## CLI conventions

- Number source: exactly one of `-n/--number`, `-f/--file` (`-` = stdin); `ll` also accepts
  `--exponent <P>`.
- Shared flags: `--trial-limit`, `--reduction`, `--powm`, `--json`, `-q/--quiet`, `--show-number`.
- Special-test flags: `--engine`, `--batch`, `--no-progress`, `--checkpoint <FILE>`,
  `--checkpoint-every <S>` (default 300; `0` = after every batch), plus `--factor-limit` (LL only)
  and `--max-bases` (Proth only).
- `-j/--threads` is meaningless for the special tests (iterations are sequential): print a warning
  to stderr if it is set, never ignore it silently.
- `--json` includes `form`, `engine` and `params` (`p`, found `a`, `P`, shortened `u₀`) in addition to
  the fields shared with `mr`/`bpsw`.

## Testing workflow

When changing arithmetic or a test, add cases next to the existing ones and cross-check against an
independent oracle:

- `tests/special_forms.rs` compares Proth and LLR verdicts with `bpsw` on all small `k·2^n ± 1`
  (odd `k`, `n` up to 17), covers known Mersenne primes/composites, proof-domain downgrades,
  the `P = 4` fast path and checkpoint resume;
- `tests/engine_conformance.rs` compares every reduction mode against `ModRing`, batched vs single
  steps, and `kb` against `x % N` including boundaries `0, N−1, N, (N−1)²`.

Finish with `cargo fmt` and `cargo test`. A release build is only needed for performance numbers;
it recompiles GMP the first time and takes several minutes.
