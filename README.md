# primelib

A command-line tool in Rust for primality testing of arbitrarily large integers. Five tests are supported:

- **Miller-Rabin** (`mr`): random or explicitly given bases, a deterministic mode for smaller numbers.
- **Baillie-PSW** (`bpsw`): Miller-Rabin to one base, then a Lucas test of one of three kinds.
- **Lucas-Lehmer** (`lucas-lehmer`, `ll`): for Mersenne numbers N = 2^p - 1. A deterministic test.
- **Proth** (`proth`): for N = k\*2^n + 1 with odd k < 2^n. A deterministic test.
- **Lucas-Lehmer-Riesel** (`llr`): for N = k\*2^n - 1 with odd k < 2^n. A deterministic test.

Plus the `special` subcommand, which detects the form of the number and runs the matching test.

Long arithmetic comes from GMP through the [rug](https://crates.io/crates/rug) crate: multiplication, squaring, division with remainder, shifts. The tests themselves are written in this project and never call ready-made primality functions (`is_probably_prime`, `jacobi` and the like). Implemented here:

- splitting n-1 and n+1 into a power of two and an odd part;
- Miller-Rabin rounds;
- Lucas parameter selection and the Lucas sequences themselves;
- the Jacobi symbol;
- sliding-window modular exponentiation;
- fast modular reduction for numbers of the form 2^k +/- 1 and k\*2^n +/- 1;
- Barrett reduction;
- the Lucas-Lehmer, Proth and LLR tests;
- a swappable modular arithmetic engine (the `ModEngine` trait);
- progress bars and resumable checkpoints for long tests;
- trial division and a sieve.

---

## Contents

1. [Building on Windows](#building-on-windows)
2. [Building on Linux and macOS](#building-on-linux-and-macos)
3. [Quick start](#quick-start)
4. [Help and flag reference](#help-and-flag-reference)
5. [Specifying the number](#specifying-the-number)
6. [Common flags](#common-flags)
7. [The mr command](#the-mr-command)
8. [The bpsw command](#the-bpsw-command)
9. [Special tests: ll, proth, llr, special](#special-tests)
10.   [Output and exit codes](#output-and-exit-codes)
11.   [How it works](#how-it-works)
12.   [Tests](#tests)

---

## Building on Windows

GMP is a C library. The `gmp-mpfr-sys` crate, on which rug is built, compiles it from source the first time the project is built. On Windows this needs the **GNU toolchain of Rust** (the Rust variant that uses GCC instead of Microsoft's compiler) and **MSYS2** (an environment with the Unix tools `make`, `m4` and a Windows GCC compiler). The regular `msvc` toolchain is not supported by that crate (see the [gmp-mpfr-sys documentation](https://docs.rs/gmp-mpfr-sys/latest/gmp_mpfr_sys/)).

1. Install Rust through [rustup](https://rustup.rs) and add the GNU toolchain:
   ```
   rustup toolchain install stable-x86_64-pc-windows-gnu
   ```
2. Install [MSYS2](https://www.msys2.org). From the Start menu open the **MSYS2 MinGW x64** terminal and run:
   ```
   pacman -S pacman-mirrors
   pacman -S diffutils m4 make mingw-w64-x86_64-gcc
   ```
3. In the same terminal make `cargo` visible and go to the project directory. **The path must not contain spaces**, otherwise the GMP build fails.
   ```
   export PATH="$PATH:/c/Users/$USERNAME/.cargo/bin"
   cd /d/primes/primelib
   rustup override set stable-x86_64-pc-windows-gnu
   cargo build --release
   ```
4. The binary is `target\release\primelib.exe`. It can be started from any terminal: PowerShell, cmd, Windows Terminal.

The first build takes several minutes: GMP is compiled and runs its own tests. The result is cached in `%LOCALAPPDATA%\gmp-mpfr-sys`, so later builds are fast.

Windows notes:

- **cmd.exe**: `^` is the escape character there. Quote the expression (`-n "2^127-1"`) or write powers as `**`: `-n 2**127-1`. In PowerShell quotes are enough.
- **Old cmd and non-ASCII output**: if characters render incorrectly, run `chcp 65001`. In Windows Terminal and PowerShell everything works out of the box.

## Building on Linux and macOS

Linux: `gcc`, `make`, `m4`, `diffutils` are required. macOS: `xcode-select --install`. Then:

```
cargo build --release
./target/release/primelib --help
```

---

## Quick start

```
primelib lucas-lehmer --exponent 127
primelib bpsw -n "2^127-1"
primelib mr   -n 1000000007
primelib mr   -n "2^4423-1" --rounds 30 -j 8
primelib bpsw -f number.txt --lucas extra-strong --strengthen
primelib proth -n "9*2^81+1"
primelib llr   -n "3*2^55-1" --checkpoint llr.ckpt
primelib special -n "2^4423-1"
```

Example output:

```
Input:   2^21701-1
Number:  44867916611904333479...57410828353511882751
Size:    21701 bits, 6533 decimal digits
Test:    BPSW (strong Lucas test, Selfridge parameters)
Engine:  gmp
         modular reduction: shifts for 2^21701 - 1
         Lucas parameters: P = 1, Q = 2, D = -7
Stages:
      841.60 us  prechecks - passed
      187.72 ms  Miller-Rabin, base 2 - passed
        0.80 us  perfect square check - passed
      714.85 ms  Lucas test: strong + extra checks - passed

Result:  PROBABLE PRIME (BPSW passed; no counterexamples are known)
Time:    903.46 ms
```

Flag reference: `primelib --help`, `primelib mr --help`, `primelib bpsw --help`.

---

## Help and flag reference

Every flag has two levels of help, and both are always present:

- a **one-line summary** in the list printed by `primelib <command> -h`,
  short enough to fit a 100-column terminal;
- a **paragraph** with the default, the edge cases and what happens when the flag is
  combined with others, printed by `primelib <command> --help` (and, when the terminal
  is wide enough that the summary fits, `-h` shows the summary only). One flag at a
  time is available from `--explain`, and it needs no number:

```
$ primelib llr --explain --engine
--engine <ENGINE>

Modular arithmetic engine (default gmp). gmp is the GMP engine built on ModRing
and is the only one implemented; gwnum and gpu are stubs behind the cargo
features of the same name. There is no silent fallback: if the selected engine
is not built or not available, the run stops with exit code 2.

(default: gmp; possible values: gmp, gwnum, gpu)
```

`--explain` accepts `--flag`, `-f` or a bare `flag`, and also the `--explain=--flag`
form.

The value lists (`--reduction`, `--powm`, `--lucas`, `--params`, `--engine`) are
documented variant by variant, so `primelib mr --help` explains what `kb`, `auto`
or `window` actually do. The page of a test ends with the exit codes and a few
runnable examples.

| Page                                  | What it lists                                                  |
| ------------------------------------- | -------------------------------------------------------------- |
| `primelib --help`                     | the six test commands, exit codes, expression syntax, examples |
| `primelib <command> -h`               | every flag of that test with a one-line summary                |
| `primelib <command> --help`           | the same flags with full paragraphs and the possible values    |
| `primelib <command> --explain <flag>` | the long description of one flag                               |

Which flag belongs to which command:

| Flag                                                                 | `mr` | `bpsw` | `ll`  | `proth` | `llr` | `special` |
| -------------------------------------------------------------------- | ---- | ------ | ----- | ------- | ----- | --------- |
| `-n`, `-f`                                                           | yes  | yes    | yes   | yes     | yes   | yes       |
| `--exponent`                                                         | -    | -      | yes   | -       | -     | -         |
| `--trial-limit`, `--reduction`, `--powm`                             | yes  | yes    | yes   | yes     | yes   | yes       |
| `-j/--threads` (warning on the sequential tests)                     | yes  | yes    | warns | warns   | warns | warns     |
| `--seed`, `--json`, `-q`, `--show-number`, `--no-progress`           | yes  | yes    | yes   | yes     | yes   | yes       |
| `-r/--rounds`, `-b/--bases`, `--prime-bases`, `--no-deterministic`   | yes  | -      | -     | -       | -     | -         |
| `--lucas`, `--params`, `--strengthen`, `--mr-base`, `--extra-rounds` | -    | yes    | -     | -       | -     | -         |
| `--engine`, `--batch`, `--checkpoint`, `--checkpoint-every`          | -    | -      | yes   | yes     | yes   | yes       |
| `--factor-limit`                                                     | -    | -      | yes   | -       | -     | yes       |
| `--max-bases`                                                        | -    | -      | -     | yes     | -     | yes       |

---

## Specifying the number

Exactly one source flag is used:

| Flag                  | What it does                                                         |
| --------------------- | -------------------------------------------------------------------- |
| `-n, --number <EXPR>` | the number or an expression on the command line                      |
| `-f, --file <PATH>`   | read a number or expression from a file; `-f -` reads standard input |

**Expression format**

| Syntax                                | Example                       | Meaning                          |
| ------------------------------------- | ----------------------------- | -------------------------------- |
| decimal                               | `1000000007`, `1_000_000_007` | `_` may be used for readability  |
| hexadecimal                           | `0xFFFF_FFFF`                 |                                  |
| binary                                | `0b1011`                      |                                  |
| power                                 | `2^127`, `2**127`             | right-associative: `2^3^2 = 2^9` |
| multiplication, addition, subtraction | `3*2^1000+1`                  | normal operator precedence       |
| parentheses, unary minus              | `(2^64-1)*(2^32+1)`           |                                  |

**File format**

- Lines starting with `#` are comments.
- If the file contains only digits and whitespace, they are joined into one number. That is how a long number split over several lines can be stored.
- Otherwise the contents are parsed as an expression.

```
# M_44497
2^44497-1
```

The number must be non-negative. The size of a power result is limited to 2^33 bits (about 1 GB of memory).

---

## Common flags

These flags exist for every subcommand unless noted otherwise.

| Flag                 | Default        | Description                                                                                                                                                                                                                                                                   |
| -------------------- | -------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--trial-limit <N>`  | `10000`        | Trial division by every prime up to `N`. `0` disables it. If there are no divisors and n < (N+1)^2, primality is proved immediately. Maximum 10^8.                                                                                                                            |
| `--reduction <MODE>` | `auto`         | How to reduce modulo n. `auto`: shifts for 2^k-1 and 2^k+1 (from 256 bits), the `kb` reduction for k*2^n +/- 1 when n >= 256, division otherwise. `division`: always GMP division. `barrett`: Barrett reduction. `kb`: the k*2^n +/- 1 reduction (only when k fits in a u64). |
| `--powm <METHOD>`    | `window`       | Modular exponentiation in Miller-Rabin. `window`: our own sliding-window code, works with any `--reduction` mode. `gmp`: the `mpz_powm` function of GMP.                                                                                                                      |
| `-j, --threads <N>`  | `0`            | Threads for parallel Miller-Rabin bases (`mr`, and `bpsw --extra-rounds`). `0` means one thread per core. The special tests (`ll`, `proth`, `llr`, `special`) are sequential and print a warning if this flag is set.                                                         |
| `--seed <N>`         | from the clock | Seed for the random bases. Makes a run reproducible. The value used is printed in the report.                                                                                                                                                                                 |
| `--json`             | -              | Report as JSON.                                                                                                                                                                                                                                                               |
| `-q, --quiet`        | -              | Print a single word: `prime`, `probable_prime` or `not_prime`.                                                                                                                                                                                                                |
| `--show-number`      | -              | Print the number in full. Long numbers are shortened to the first and last 20 digits by default.                                                                                                                                                                              |
| `--no-progress`      | -              | Do not draw progress.                                                                                                                                                                                                                                                         |

---

## The `mr` command

```
primelib mr -n <EXPR> [flags]
```

| Flag                 | Default                               | Description                                                                    |
| -------------------- | ------------------------------------- | ------------------------------------------------------------------------------ |
| `-r, --rounds <K>`   | `20` if bases are not given otherwise | Number of random bases from [2, n-2].                                          |
| `-b, --bases <LIST>` | -                                     | Explicit bases, comma separated: `--bases 2,3,5,7`. Each may be an expression. |
| `--prime-bases <K>`  | `0`                                   | Add the first `K` primes (2, 3, 5, ...) as bases.                              |
| `--no-deterministic` | -                                     | Do not use the deterministic set for small n (see below).                      |

**How bases are chosen**

1. If none of `--rounds`, `--bases`, `--prime-bases` is given and n < 3.3\*10^24, the deterministic set is used. The answer is then strict: PRIME or COMPOSITE.
2. Otherwise the bases are checked in this order: explicit ones, then the suggested primes, then random ones. There are as many random bases as `--rounds` says. If the flag is not given and there are no other bases, there are 20.

Examples:

```
primelib mr -n 3215031751 --bases 2,3,5,7 --trial-limit 0   # probable_prime: 3215031751 = 151*751*28351 fools these 4 bases
primelib mr -n 3215031751                                    # composite: divisible by 151 (trial division)
primelib mr -n "2^9941-1" --rounds 40 -j 8 --seed 42
```

## The `bpsw` command

```
primelib bpsw -n <EXPR> [flags]
```

| Flag                 | Default     | Description                                                                                                                                          |
| -------------------- | ----------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--lucas <KIND>`     | `strong`    | Kind of Lucas test: `standard`, `strong`, `extra-strong` (see "How it works").                                                                       |
| `--params <METHOD>`  | `selfridge` | Selection of P, Q for `standard` and `strong`: `selfridge` or `selfridge-star`. For `extra-strong` the parameters always come from Baillie's method. |
| `--strengthen`       | -           | Two extra cheap checks after the Lucas test: V\_{n+1} = 2Q and Euler's criterion for Q.                                                              |
| `--mr-base <B>`      | `2`         | Miller-Rabin base of the first stage.                                                                                                                |
| `--extra-rounds <K>` | `0`         | `K` more Miller-Rabin rounds with random bases at the end.                                                                                           |

The classic 1980 BPSW is `--lucas strong --params selfridge`, i.e. the defaults. A variant close to the 2021 recommendations of Baillie, Fiori and Wagstaff is `--params selfridge-star --strengthen`.

---

## Special tests

These commands work on numbers of a special form and give a **strict proof** of primality instead of a probabilistic answer. They all consist of a long sequence of identical steps (square, subtract a small constant, reduce), so they share a flag set and a swappable arithmetic engine.

### `lucas-lehmer` (`ll`): Mersenne numbers

```
primelib lucas-lehmer --exponent 127
primelib lucas-lehmer -n "2^127-1"
primelib ll -f mersenne.txt --checkpoint m127.ckpt
```

The number is given either as N = 2^p - 1 through `-n`/`-f`, or directly as the exponent: `--exponent 127`.

| Flag                 | Default  | Description                                                               |
| -------------------- | -------- | ------------------------------------------------------------------------- |
| `--exponent <P>`     | -        | The exponent p; an alternative to `-n`/`-f`.                              |
| `--factor-limit <J>` | `100000` | Bound on j when searching divisors q = 2*j*p + 1. `0` disables the sieve. |

### `proth`: Proth numbers

```
primelib proth -n "9*2^81+1"
```

| Flag              | Default | Description                                           |
| ----------------- | ------- | ----------------------------------------------------- |
| `--max-bases <K>` | `50`    | How many bases a to try when a^((N-1)/2) = 1 (mod N). |

### `llr`: Riesel numbers

```
primelib llr -n "3*2^55-1"
```

For k = 1 (N = 2^n - 1) the command switches to the Lucas-Lehmer test, which is simpler and faster. The other flags are shared by the three tests, see below.

### `special`: detect the form and run a test

```
primelib special -n "2^4423-1"
primelib special -f candidate.txt
```

`special` decomposes the number and picks a test:

- N + 1 is a power of two: Lucas-Lehmer;
- N - 1 = k\*2^m with odd k and k < 2^m: Proth;
- N + 1 = k\*2^m with odd k and k < 2^m: LLR.

If no form is found, a clear error is printed and the exit code is `2`. Outside the range k < 2^m the `proth` and `llr` subcommands still work, but answer `probable_prime` instead of `prime`.

### Flags of the special tests

| Flag                     | Default | Description                                                                                                                                                                                                                           |
| ------------------------ | ------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--engine <NAME>`        | `gmp`   | Arithmetic engine: `gmp`, `gwnum`, `gpu`. Only `gmp` works today; the others are stubs behind cargo features (see [Swappable engines](#swappable-engines)). If the engine is not built, an error is printed and the exit code is `2`. |
| `--batch <N>`            | `1000`  | Iterations per batch; progress and checkpoints are updated between batches.                                                                                                                                                           |
| `--checkpoint <FILE>`    | -       | Checkpoint file. If it exists and the parameters match, the test continues from the saved point.                                                                                                                                      |
| `--checkpoint-every <S>` | `300`   | Checkpoint write period in seconds. `0` writes after every batch (handy for tests).                                                                                                                                                   |

The remaining common flags (`--trial-limit`, `--reduction`, `--json`, `-q`, `--show-number`, `--powm`) work exactly as for `mr` and `bpsw`. `-j/--threads` is not used: the iterations are sequential, so setting it prints a warning.

### Progress

Every test reports progress on stderr. On a terminal the display has two levels:

- the stage line: which step of the test is running, as `stage i/N`, with a spinner and the elapsed time;
- the work bars under it: how far the current step has got.

```
⠙ Miller-Rabin | stage 2/2: strong test [00:00:41]
  squarings [=========>                  ] 2214912/6643340  33% ETA 00:01:22 bases 6/20
```

```
⠹ Proth, 30903*2^332190 + 1 | stage 3/3: Proth criterion - base a = 5 [00:00:12]
⠹ Proth, k = 30903, n = 332190 [====>               ] 6015/332204  1% 00:00:12 ETA 00:10:51
```

What each test shows:

| Test            | Stages                                                                                     | Work inside a stage                                                                         |
|-----------------|--------------------------------------------------------------------------------------------|---------------------------------------------------------------------------------------------|
| `mr`            | prechecks (trial division), strong test                                                   | prechecks: primes tested; strong test: squarings over all bases and `bases done/total` |
| `bpsw`          | prechecks, Miller-Rabin base 2, perfect square, Lucas parameters, Lucas test, extra rounds (if any) | squarings of the base-2 test, steps of the Lucas chain, squarings of the extra rounds       |
| `proth`         | trial division, perfect square, Proth criterion (with the current base a)                  | iteration bar of the main loop                                                              |
| `llr`           | trial division, perfect square, start value, main loop                                     | iteration bar of the main loop                                                              |
| `ll`            | trial division, primality of p, Mersenne divisors, main loop                               | divisors q = 2jp + 1 checked, then the iteration bar of the main loop                       |

A squaring is the basic step of all these tests: one multiplication of a number of the size of N by itself modulo N. The Miller-Rabin round for one base takes about log2(N) of them, so the squarings bar moves smoothly even when one base takes minutes.

All lines share one display, so they never duplicate or overwrite each other, and they redraw several times a second even between updates. When a run takes less than a second, everything is erased at the end; otherwise the stage line is left with the final result. Progress is suppressed by `--no-progress`, `-q` and `--json`.

When stderr is redirected (a log file, a pipe), live redrawing is impossible, so long runs print plain lines instead: stage changes, the work counters at most once a second, and a final summary:

```
LLR, k = 5, n = 30000: 29000/29998 (96.7%), elapsed 1s, ETA 0s
LLR, k = 5, n = 30000: 29998 steps of u = u^2 - 2 (29998/29998, 1s)
```

### Checkpoints

A checkpoint is a plain text file with a checksum; it is written atomically (temporary file, then rename):

```
primelib-checkpoint 1
form lucas-lehmer
params p=23209
iteration 7680
total 23207
state 1234...5678
checksum 3f1a9c02d4b8e771
```

---

## Output and exit codes

There are three answers:

| Answer         | `--quiet` token  | When                                                                                                                                                                                 |
| -------------- | ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| PRIME          | `prime`          | Primality is proved: a small prime; trial division reached the square root; the deterministic base set; BPSW for n < 2^64; the Lucas-Lehmer, Proth and LLR tests inside their range. |
| PROBABLE PRIME | `probable_prime` | All tests passed, but there is no strict proof.                                                                                                                                      |
| COMPOSITE      | `not_prime`      | A divisor or a witness of compositeness was found. 0 and 1 land here too.                                                                                                            |

Exit codes: `0` prime or probable prime, `1` composite, `2` invalid input or engine error. Useful in scripts:

```
primelib bpsw -q -f candidate.txt && echo "candidate passed"
```

`--json` prints an object with the fields `test`, `form` (the number form, special tests only), `engine`, `bits`, `number` (when the number is short or `--show-number` is given), `params` (test parameters: p, the base a that was found, P and u0), `verdict {kind, reason}`, `stages [{name, millis, result}]`, `notes` and `total_ms`.

The text report of the special tests has `Form:` and `Engine:` lines and the test parameters, for example:

```
Form:    riesel
Test:    LLR test, 5*2^214 - 1
Engine:  gmp
         k = 5
         n = 214
         P = 4
         u0 = 12345678...87654321
```

---

## How it works

### Trial division

First n is checked for divisibility by every prime up to `--trial-limit`. The prime list comes from a sieve of Eratosthenes.

Dividing a huge n by every prime separately is expensive: every division is a pass over the whole number. So the primes are grouped so that their product m = p1*p2*... fits in 32 bits. One remainder r = n mod m is computed per group, and then r mod p_i is checked on ordinary 32-bit numbers. For example the first group 3*5*7*...*23 = 111546435 replaces eight passes over the number with one.

### Miller-Rabin

This checks a consequence of Fermat's little theorem. For odd n write n - 1 = 2^s \* d with d odd. If n is prime, then for any base a the sequence

```
a^d, a^(2d), a^(4d), ..., a^(2^(s-1) d)   (mod n)
```

either starts with 1, or reaches n - 1 (that is, -1) somewhere. The reason is that modulo a prime the equation x^2 = 1 has only two roots: +1 and -1. If the condition fails, a is called a **witness of compositeness**: it is a strict proof that n is composite.

A composite n passes the test for no more than a quarter of all bases. So k random bases are wrong with probability at most 4^-k. In practice the error is far smaller.

**Deterministic set.** The smallest composite that passes the test for all of the first 12 prime bases (2...37) is psi12 = 318665857834031151167461. For the first 13 primes (2...41) it is psi13 = 3317044064679887385961981 (Sorenson, Webster, 2015). Hence for n < psi12, including every 64-bit number, 12 bases give a strict answer, and for n < psi13, 13 bases do.

**Parallelism.** Rounds with different bases are independent, so they are spread over threads with the rayon library. As soon as one thread finds a witness, the others stop.

### Lucas sequences

These are the analogue of powers a^k, but for numbers alpha^k where alpha is a root of the quadratic x^2 - P\*x + Q = 0. Let alpha and beta be the roots and D = P^2 - 4Q the discriminant. Then

```
U_k = (alpha^k - beta^k) / (alpha - beta),    V_k = alpha^k + beta^k.
```

Both sequences are integers. If n is prime and the Jacobi symbol (D/n) = -1, then U\_{n+1} = 0 (mod n). This is the analogue of Fermat's theorem, but for n+1 instead of n-1.

**The Jacobi symbol** (D/n) is +1, -1 or 0. For prime n it tells whether D is a square modulo n. A value of -1 means "not a square", and then the roots alpha and beta live not in the residues modulo n but in their quadratic extension. The symbol is computed without factoring, through quadratic reciprocity, roughly like Euclid's algorithm (`src/arith/jacobi.rs`).

**How V_k is computed.** The program computes only V, by a doubling ladder, top down over the bits of k:

```
V_{2k} = V_k^2 - 2 Q^k,     V_{2k+1} = V_k V_{k+1} - P Q^k.
```

U is not computed because of the identity

```
D * U_k = 2 V_{k+1} - P V_k.
```

D is invertible modulo n since (D/n) = -1, so U*k = 0 is equivalent to 2 V*{k+1} = P V_k. Each bit costs two multiplications of large numbers, plus one more when Q != 1 (Q^k has to be carried along).

**Three kinds of test.** Let n + 1 = 2^s \* d with d odd.

| `--lucas`      | Condition for "passed"                                                      |
| -------------- | --------------------------------------------------------------------------- |
| `standard`     | U\_{n+1} = 0                                                                |
| `strong`       | U*d = 0, or V*{d\*2^r} = 0 for some 0 <= r < s                              |
| `extra-strong` | Q = 1 and (U*d = 0 and V_d = +/-2), or V*{d\*2^r} = 0 for some 0 <= r < s-1 |

The strong test is built like Miller-Rabin, but for n+1. The extra-strong one is stricter and faster, because with Q = 1 there is no Q^k to carry.

**Parameter selection.**

- `selfridge` (Selfridge's method A): try D = 5, -7, 9, -11, ... until (D/n) = -1; then P = 1, Q = (1 - D)/4.
- `selfridge-star` (method A\*): the same, but if Q = -1 take P = Q = 5. Baillie, Fiori and Wagstaff recommend this: with Q = -1 the `--strengthen` check is lost.
- `extra-strong` (Baillie's method): Q = 1, P = 3, 4, 5, ..., D = P^2 - 4.

If (D/n) = 0 then D and n share a divisor, so n is composite. If n is a perfect square, no suitable D exists at all, hence the separate square check before the Lucas test.

**`--strengthen`.** For prime n two more conditions hold:

- V\_{n+1} = 2Q (mod n);
- Q^((n+1)/2) = Q \* (Q/n) (mod n), Euler's criterion for Q.

Both values come almost for free: it is one extra doubling at the end of the strong test chain.

### Baillie-PSW

The scheme is: trial division -> Miller-Rabin to base 2 -> perfect square check -> strong Lucas test. The idea is that Miller-Rabin pseudoprimes and Lucas pseudoprimes are structured differently, and nobody has managed to fool both at once. For every n < 2^64 this has been checked by exhaustive search, so there the BPSW answer is strict. For larger n no counterexamples are known, but it is not proven that there are none either. Hence the answer is PROBABLE PRIME.

### Lucas-Lehmer test

For Mersenne numbers N = 2^p - 1 there is a deterministic test. Let s0 = 4 and s\_{i+1} = s_i^2 - 2. Then

```
N = 2^p - 1 is prime  <=>  s_{p-2} = 0 (mod N).
```

The primality of p is checked before the loop starts (with a deterministic Miller-Rabin for u64): if p = a\*b, then 2^a - 1 divides 2^p - 1, so a composite p immediately makes N composite. The case p = 2 (M2 = 3) is handled separately.

Before the loop there is a divisor sieve. Any prime divisor q of 2^p - 1 has the form q = 2*j*p + 1 with q = +/-1 (mod 8). The values of j are tried up to `--factor-limit`, each q is checked with a small primality test, and divisibility is checked as 2^p = 1 (mod q) on 128-bit numbers, without dividing the long N. A divisor found this way gives a strict COMPOSITE long before the loop would end.

The subtraction of 2 must not go negative: s^2 - 2 < 0 only for s in {0, 1}, and the reduction returns N - 2 and N - 1.

### Proth test

For N = k\*2^n + 1 with odd k < 2^n, Proth's theorem states:

```
if a^((N-1)/2) = -1 (mod N) for some a, then N is prime.
```

The converse does not hold, but for prime N a suitable a is found quickly among 3, 5, 7, ...: it has to have Jacobi symbol (a/N) = -1. If (a/N) = 0, then a divides N and the answer is COMPOSITE at once.

The exponent is k\*2^(n-1): first a^k is computed by sliding window, then n-1 squarings run in batches. If the result is r = -1, primality is proved. If r is neither 1 nor -1, Euler's criterion is violated and N is composite. If r = 1, the base is uninformative, and the next a is taken (up to `--max-bases`).

Outside the range k < 2^n a value r = -1 gives only Euler's criterion, so the answer is downgraded to PROBABLE PRIME, and the reason says so explicitly.

### LLR test

For N = k\*2^n - 1 with odd k < 2^n, an analogue of the Lucas-Lehmer test works. A start value u0 = V_k(P, 1) mod N is chosen, where V is the Lucas sequence with Q = 1. Then u = u^2 - 2 is repeated n - 2 times, and

```
N is prime  <=>  u_{n-2} = 0 (mod N).
```

The start value is chosen by P: it requires ((P-2)/N) = +1 and ((P+2)/N) = -1. Then (D/N) = -1 for D = P^2 - 4, which is exactly the applicability condition of the theorem. If the symbol is zero for some P, then N and P +/- 2 share a divisor: COMPOSITE.

V*k(P, 1) is computed by a doubling ladder over the bits of k, with the pair (V_m, V*{m+1}):

```
V_{2m} = V_m^2 - 2,     V_{2m+1} = V_m V_{m+1} - P.
```

Each bit costs two multiplications. The ladder is written on top of the engine (`square_sub` and `mul_sub`), so it can be sped up by swapping the engine without changing the algorithm. When k is not divisible by 3, P = 4 usually works; this fast path is enabled only after tests confirm that its answer matches the universal search on every test number.

If k = 1, the Lucas-Lehmer test is called: it starts from the constant 4 and does not spend time searching for P.

### Swappable engines

All three special tests are a long ribbon of identical steps: square, subtract a constant, reduce. That step is what specialized libraries speed up (gwnum with a floating-point FFT, a GPU), so the tests never keep `rug::Integer` in the loop; they work through the `ModEngine` trait (`src/engine/mod.rs`):

```rust
pub trait ModEngine {
    type State;
    fn init(&mut self, x: &Integer) -> Result<Self::State, EngineError>;
    fn square_sub(&mut self, a: &mut Self::State, c: u32);
    fn mul_sub(&mut self, a: &mut Self::State, b: &Self::State, c: u32);
    fn square_sub_many(&mut self, a: &mut Self::State, c: u32, count: u64);
    fn to_integer(&mut self, a: &Self::State) -> Integer;
    fn is_zero(&mut self, a: &Self::State) -> bool;
}
```

The key method is the batched `square_sub_many`: a GPU engine must run many iterations without returning the state to the CPU after each one, because host/device transfer is the bottleneck. The main loop calls it in batches of `--batch` (1000 by default), and between batches it updates progress and writes checkpoints.

Only one engine exists today: `GmpEngine` on top of `ModRing` with all reduction modes. Engine errors are typed (`EngineError`): out of memory, device unavailable, round-off error exceeded (for a floating-point FFT). The test propagates such an error instead of producing a verdict. The modules `src/engine/gwnum.rs` and `src/engine/gpu.rs` are stubs behind the cargo features `gwnum` and `gpu` (off by default), with a detailed description of what they should contain; without these features the project builds as before.

### Modular arithmetic

All work modulo n goes through `ModRing` (`src/arith/ring.rs`). It can multiply, square, reduce and raise to a power.

**Shifts for 2^k - 1 and 2^k + 1** (`--reduction auto`). This is the same idea that gwnum and Prime95 are built on, but without their FFT. Since 2^k = 1 (mod 2^k - 1), for x = hi \* 2^k + lo:

```
x = hi + lo  (mod 2^k - 1).
```

For 2^k + 1 it is x = lo - hi. Division is replaced by a shift and an addition. On Mersenne numbers this makes the test about 3 times faster.

**Reduction for k\*2^n +/- 1** (`--reduction kb`, and `auto` for Proth and Riesel when n >= 256). Let x < N^2 and x = hi*2^n + lo. Divide hi by k with remainder: hi = q*k + r, one division of a long number by a single word. Then

```
hi*2^n = q*(k*2^n) + r*2^n = r*2^n -/+ q  (mod N),
```

because k\*2^n = -1 for Proth and = +1 for Riesel. That gives

```
x = lo + r*2^n -/+ q  (mod N).
```

The value immediately becomes about twice as short; the pass repeats until it is below 2N, after which one or two subtractions of N are enough. If it does not converge within a few passes (for example when x >= N^2), the reduction falls back to ordinary division. Mersenne numbers keep the shift reduction; that is the case k = 1.

**Division** (`division`): the remainder computed by GMP. For large numbers GMP divides through multiplication using an approximate inverse.

**Barrett** (`barrett`). The value mu = floor(2^(2k)/n) is computed once. Then the quotient is approximated as q = ((x >> (k-1)) * mu) >> (k+1), and the remainder is x - q*n with at most two corrections. In the measurements this ran level with GMP division, so it is not the default.

**Sliding window** (`--powm window`). The odd powers a, a^3, ..., a^(2^w - 1) are precomputed. Then the exponent is scanned in windows of up to w bits (w up to 6 depending on the exponent length). That is about log2(e) squarings and about log2(e)/(w+1) multiplications instead of log2(e)/2 for plain binary exponentiation.

**`--powm gmp`** is the `mpz_powm` function. Internally it uses **Montgomery reduction**: numbers are represented so that the remainder is taken by shifting instead of dividing. On general numbers it is about 1.4 times faster than our window with division. On numbers of the form 2^k +/- 1 it is slower, because it does not know about their special form.

---

**Limitations.** GMP multiplies large numbers through an integer-modulus FFT: exact, but a slower transform than gwnum's. gwnum uses a floating-point FFT written in assembly with "built-in" reduction modulo k\*2^n +/- c. So on numbers with millions of digits gwnum/Prime95 will be several times faster. Only the shift reduction idea is borrowed here.

---

## Tests

```
cargo test
```

What is checked:

- Every number up to 100000: the answers of `mr` and of all 12 `bpsw` variants match the sieve.
- Strong pseudoprimes to base 2 (2047, 3277, 4033, ...) are rejected by the Lucas stage.
- Known Lucas pseudoprimes pass the matching kind of test. This checks that the test follows its definition exactly. BPSW still rejects them:
   - standard: 323, 377, 1159, ...;
   - strong: 5459, 5777, 10877, ...;
   - extra-strong: 989, 3239, 5777, ....
- Arnault's 397-digit number (a strong pseudoprime to every prime base below 307) passes Miller-Rabin with 60 prime bases, but BPSW rejects it.
- Prime and composite numbers of the form 2^k +/- 1 are checked under every combination of `--reduction` and `--powm`.
- The shift reduction matches the ordinary remainder, negative numbers included.
- Expression parsing.
- Number form detection: Mersenne, Proth, Riesel; the range k >= 2^m is rejected, and k = 1 for Riesel is treated as Mersenne.
- Lucas-Lehmer: known Mersenne primes (3, 7, 31, 127, 521, ...) give PRIME, composite exponents and M_523, M_1277 give COMPOSITE.
- The Mersenne divisor sieve finds q = 47 for M_23 and does not mistake q = 7 for a divisor of M_3 = 7.
- The Proth and LLR tests are checked against an independent BPSW on all small numbers k\*2^n +/- 1 (odd k, n up to 17).
- The P = 4 fast path of LLR gives the same answer as the universal search on every test number.
- Proth outside k < 2^n returns PROBABLE PRIME, not PRIME.
- `GmpEngine` matches `ModRing` under all four reduction modes, including batches of 1000 steps.
- The `kb` reduction matches the ordinary remainder on random values and on the boundaries 0, N-1, N, (N-1)^2, and `auto` enables it only for Proth and Riesel when n >= 256.
- A checkpoint is written and read, corruption is caught by the checksum, and resuming from the middle gives the same verdict.
- Selecting an unavailable engine returns a typed error instead of silently using `gmp`.
- Progress mode selection and counter bookkeeping.

## Licenses

The project code is distributed under the DBAD license. GMP and rug are distributed under LGPL-3.0+. If you distribute a built executable, note that GMP is linked into it statically.
