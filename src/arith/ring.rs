use clap::ValueEnum;
use rug::ops::SubFrom;
use rug::{Assign, Integer};
use serde::Serialize;

/// Numbers below this size are reduced by plain division: shifts barely help.
const SPECIAL_FORM_MIN_BITS: u32 = 256;
/// Exponent threshold at which k·2^n ± 1 reduction is enabled in `auto` mode.
const KB_MIN_EXPONENT: u32 = 256;
/// Number of kb reduction passes allowed before falling back to division.
const KB_MAX_PASSES: u32 = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReductionMode {
    /// 2^k +- 1 by shifts, k*2^n +- 1 by kb reduction, everything else by division
    Auto,
    /// Barrett reduction: two multiplications by a precomputed floor(4^k / n)
    Barrett,
    /// Always take the remainder by division (mpz_tdiv_r)
    Division,
    /// For n = k*2^m +- 1: divide the high half by k and use shifts
    Kb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PowMethod {
    /// Own sliding-window exponentiation on top of ModRing
    Window,
    /// GMP's mpz_powm (Montgomery reduction inside)
    Gmp,
}

#[derive(Clone, Copy, Debug)]
pub struct RingConfig {
    pub reduction: ReductionMode,
    pub pow: PowMethod,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reduction {
    Division,
    /// mu = floor(2^(2k) / n), k is the bit length of n
    Barrett {
        k: u32,
        mu: Integer,
    },
    /// n = 2^k - 1
    Mersenne(u32),
    /// n = 2^k + 1
    Fermat(u32),
    /// n = k·2^m ± 1 with odd k that fits in a u64.
    ///
    /// For x < n² write x = hi·2^m + lo and hi = q·k + r. Then
    /// hi·2^m = q·(k·2^m) + r·2^m = r·2^m ∓ q (mod n), so the result is about
    /// half as long as x. The pass repeats while x >= 2n; after that one or
    /// two subtractions of n are enough.
    Kb {
        k: u64,
        m: u32,
        /// n = k·2^m - 1
        minus_one: bool,
    },
}

impl std::fmt::Display for Reduction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Reduction::Division => write!(f, "plain division"),
            Reduction::Barrett { .. } => write!(f, "Barrett reduction"),
            Reduction::Mersenne(k) => write!(f, "shifts for 2^{k} - 1"),
            Reduction::Fermat(k) => write!(f, "shifts for 2^{k} + 1"),
            Reduction::Kb { k, m, minus_one } => write!(
                f,
                "k·2^n ± 1 reduction for {k}·2^{m} {} 1",
                if *minus_one { '−' } else { '+' }
            ),
        }
    }
}

/// Arithmetic modulo n: multiplication, squaring, reduction and exponentiation.
#[derive(Clone, Debug)]
pub struct ModRing {
    n: Integer,
    reduction: Reduction,
    pow_method: PowMethod,
    tmp: Integer,
}

impl ModRing {
    pub fn new(n: &Integer, cfg: RingConfig) -> Self {
        let reduction = match cfg.reduction {
            ReductionMode::Division => Reduction::Division,
            ReductionMode::Barrett => barrett(n),
            ReductionMode::Kb => detect_kb(n).unwrap_or(Reduction::Division),
            ReductionMode::Auto => detect_special_form(n).unwrap_or(Reduction::Division),
        };
        Self {
            n: n.clone(),
            reduction,
            pow_method: cfg.pow,
            tmp: Integer::new(),
        }
    }

    pub fn modulus(&self) -> &Integer {
        &self.n
    }

    pub fn reduction(&self) -> &Reduction {
        &self.reduction
    }

    /// Reduces x (of either sign) into the range [0, n).
    pub fn reduce(&mut self, x: &mut Integer) {
        match self.reduction {
            Reduction::Division => self.reduce_division(x),
            Reduction::Barrett { k, .. } => self.reduce_barrett(x, k),
            Reduction::Mersenne(k) => self.reduce_mersenne(x, k),
            Reduction::Fermat(k) => self.reduce_fermat(x, k),
            Reduction::Kb { k, m, minus_one } => self.reduce_kb(x, k, m, minus_one),
        }
    }

    fn reduce_division(&self, x: &mut Integer) {
        *x %= &self.n;
        if *x < 0 {
            *x += &self.n;
        }
    }

    /// q = floor(x / n) as ((x >> (k−1))·mu) >> (k+1) is off by at most 2.
    fn reduce_barrett(&mut self, x: &mut Integer, k: u32) {
        let negative = *x < 0;
        if negative {
            x.abs_mut();
        }
        if x.significant_bits() > 2 * k {
            self.reduce_division(x);
        } else if *x >= self.n {
            let Reduction::Barrett { mu, .. } = &self.reduction else {
                unreachable!()
            };
            self.tmp.assign(&*x >> (k - 1));
            self.tmp *= mu;
            self.tmp >>= k + 1;
            self.tmp *= &self.n;
            *x -= &self.tmp;
            while *x >= self.n {
                *x -= &self.n;
            }
        }
        if negative && *x != 0 {
            x.sub_from(&self.n);
        }
    }

    pub fn mul(&mut self, a: &mut Integer, b: &Integer) {
        *a *= b;
        self.reduce(a);
    }

    pub fn sqr(&mut self, a: &mut Integer) {
        a.square_mut();
        self.reduce(a);
    }

    pub fn pow(&mut self, base: &Integer, exp: &Integer) -> Integer {
        self.pow_with(base, exp, &mut |_| {})
    }

    /// [`ModRing::pow`] reporting progress: `tick(k)` after every k processed
    /// exponent bits (one call at the end for `--powm gmp`).
    pub fn pow_with(&mut self, base: &Integer, exp: &Integer, tick: &mut dyn FnMut(u64)) -> Integer {
        match self.pow_method {
            PowMethod::Gmp => {
                let mut b = base.clone();
                self.reduce(&mut b);
                let r = Integer::from(b.pow_mod_ref(exp, &self.n).expect("exp >= 0"));
                tick(exp.significant_bits() as u64);
                r
            }
            PowMethod::Window => self.pow_window(base, exp, tick),
        }
    }

    /// Reduces x with the kb method. If `KB_MAX_PASSES` passes do not
    /// converge into [0, n), fall back to plain division.
    fn reduce_kb(&mut self, x: &mut Integer, k: u64, m: u32, minus_one: bool) {
        let negative = *x < 0;
        if negative {
            x.abs_mut();
        }
        if !self.shrink_kb(x, k, m, minus_one) {
            self.reduce_division(x);
        } else if negative && *x != 0 {
            x.sub_from(&self.n);
        }
    }

    /// Main kb reduction loop for non-negative x.
    /// Returns false if it did not converge (the caller then falls back to
    /// plain division).
    fn shrink_kb(&mut self, x: &mut Integer, k: u64, m: u32, minus_one: bool) -> bool {
        // The formula is derived for x < n²; division is cheaper above that.
        if x.significant_bits() > 2 * self.n.significant_bits() {
            return false;
        }
        let two_n = Integer::from(&self.n * 2u32);
        for _ in 0..KB_MAX_PASSES {
            if *x < two_n {
                while *x >= self.n {
                    *x -= &self.n;
                }
                return true;
            }
            // x = hi·2^m + lo; divide hi by k: hi = q·k + r.
            self.tmp.assign(&*x >> m);
            x.keep_bits_mut(m);
            let r = kb_mod_u64(&mut self.tmp, k);
            let q = std::mem::take(&mut self.tmp);
            // x = lo + r·2^m ∓ q (mod n): minus for Proth, plus for Riesel.
            self.tmp.assign(&*x + (Integer::from(r) << m));
            if minus_one {
                self.tmp += &q;
            } else {
                self.tmp -= &q;
            }
            // q <= n, so a single addition of n brings the value back to
            // non-negative territory.
            if self.tmp < 0 {
                self.tmp += &self.n;
            }
            std::mem::swap(x, &mut self.tmp);
            self.tmp = q;
        }
        false
    }

    /// 2^k = 1: x = hi·2^k + lo = hi + lo (mod n).
    fn reduce_mersenne(&mut self, x: &mut Integer, k: u32) {
        let negative = *x < 0;
        if negative {
            x.abs_mut();
        }
        while x.significant_bits() > k {
            self.tmp.assign(&*x >> k);
            x.keep_bits_mut(k);
            *x += &self.tmp;
        }
        if *x == self.n {
            *x = Integer::ZERO;
        }
        if negative && *x != 0 {
            x.sub_from(&self.n);
        }
    }

    /// 2^k = −1: x = hi·2^k + lo = lo − hi (mod n). The sign is tracked separately.
    fn reduce_fermat(&mut self, x: &mut Integer, k: u32) {
        let mut negative = *x < 0;
        if negative {
            x.abs_mut();
        }
        while x.significant_bits() > k {
            self.tmp.assign(&*x >> k);
            x.keep_bits_mut(k);
            *x -= &self.tmp;
            if *x < 0 {
                x.abs_mut();
                negative = !negative;
            }
        }
        if negative && *x != 0 {
            x.sub_from(&self.n);
        }
    }

    /// Left-to-right sliding-window exponentiation.
    fn pow_window(&mut self, base: &Integer, exp: &Integer, tick: &mut dyn FnMut(u64)) -> Integer {
        let bits = exp.significant_bits();
        if bits == 0 {
            return Integer::from(1);
        }
        let mut b = base.clone();
        self.reduce(&mut b);

        let w = window_size(bits);
        let mut b2 = b.clone();
        self.sqr(&mut b2);
        let mut table = Vec::with_capacity(1 << (w - 1));
        table.push(b);
        for i in 1..(1usize << (w - 1)) {
            let mut t = table[i - 1].clone();
            self.mul(&mut t, &b2);
            table.push(t);
        }

        let mut acc: Option<Integer> = None;
        let mut i = bits as i64 - 1;
        while i >= 0 {
            if !exp.get_bit(i as u32) {
                if let Some(a) = acc.as_mut() {
                    self.sqr(a);
                }
                tick(1);
                i -= 1;
                continue;
            }
            let mut j = (i - w as i64 + 1).max(0);
            while !exp.get_bit(j as u32) {
                j += 1;
            }
            let mut digit = 0usize;
            for t in (j..=i).rev() {
                digit = (digit << 1) | exp.get_bit(t as u32) as usize;
            }
            match acc.as_mut() {
                Some(a) => {
                    for _ in j..=i {
                        self.sqr(a);
                    }
                    self.mul(a, &table[digit >> 1]);
                }
                None => acc = Some(table[digit >> 1].clone()),
            }
            tick((i - j + 1) as u64);
            i = j - 1;
        }
        acc.unwrap_or_else(|| Integer::from(1))
    }
}

/// Divides `hi` by the single word k; the quotient stays in `hi`.
fn kb_mod_u64(hi: &mut Integer, k: u64) -> u64 {
    let kk = Integer::from(k);
    let (q, r) = hi.clone().div_rem(kk);
    *hi = q;
    r.to_u64_wrapping()
}

fn window_size(bits: u32) -> u32 {
    match bits {
        0..=8 => 1,
        9..=24 => 2,
        25..=80 => 3,
        81..=240 => 4,
        241..=672 => 5,
        _ => 6,
    }
}

fn detect_special_form(n: &Integer) -> Option<Reduction> {
    let bits = n.significant_bits();
    if bits < SPECIAL_FORM_MIN_BITS {
        return None;
    }
    if Integer::from(n + 1u32).is_power_of_two() {
        return Some(Reduction::Mersenne(bits));
    }
    if Integer::from(n - 1u32).is_power_of_two() {
        return Some(Reduction::Fermat(bits - 1));
    }
    // For k·2^m ± 1 the exponent m matters, not the bit length of N.
    match detect_kb(n) {
        Some(kb @ Reduction::Kb { m, .. }) if m >= KB_MIN_EXPONENT => Some(kb),
        _ => None,
    }
}

/// n = k·2^m ± 1 with odd k that fits in a u64 and m >= 64.
fn detect_kb(n: &Integer) -> Option<Reduction> {
    if *n < 3 || n.is_even() {
        return None;
    }
    for minus_one in [false, true] {
        let mut t = if minus_one {
            Integer::from(n + 1u32)
        } else {
            Integer::from(n - 1u32)
        };
        let m = t.find_one(0)?;
        if m < 64 {
            continue;
        }
        t >>= m;
        let k = t.to_u64()?;
        if k % 2 == 1 {
            return Some(Reduction::Kb { k, m, minus_one });
        }
    }
    None
}

fn barrett(n: &Integer) -> Reduction {
    let k = n.significant_bits();
    let mu = Integer::from(Integer::u_pow_u(2, 2 * k)) / n;
    Reduction::Barrett { k, mu }
}
