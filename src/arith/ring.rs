use clap::ValueEnum;
use rug::ops::SubFrom;
use rug::{Assign, Integer};
use serde::Serialize;

/// Числа меньше этого размера сокращаем обычным делением: выигрыш от сдвигов незаметен.
const SPECIAL_FORM_MIN_BITS: u32 = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReductionMode {
    /// 2^k ± 1 — сдвигами, остальные — делением
    Auto,
    /// Редукция Барретта: два умножения на заранее найденное ⌊4^k / n⌋
    Barrett,
    /// Всегда брать остаток делением (mpz_tdiv_r)
    Division,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum PowMethod {
    /// Собственное возведение в степень скользящим окном поверх ModRing
    Window,
    /// mpz_powm из GMP (внутри — редукция Монтгомери)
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
    /// μ = ⌊2^(2k) / n⌋, k — число бит n
    Barrett {
        k: u32,
        mu: Integer,
    },
    /// n = 2^k − 1
    Mersenne(u32),
    /// n = 2^k + 1
    Fermat(u32),
}

impl std::fmt::Display for Reduction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Reduction::Division => write!(f, "остаток от деления"),
            Reduction::Barrett { .. } => write!(f, "редукция Барретта"),
            Reduction::Mersenne(k) => write!(f, "сдвиги для 2^{k} − 1"),
            Reduction::Fermat(k) => write!(f, "сдвиги для 2^{k} + 1"),
        }
    }
}

/// Арифметика по модулю n: умножение, квадрат, сокращение и степень.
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

    /// Приводит x (любого знака) к диапазону [0, n).
    pub fn reduce(&mut self, x: &mut Integer) {
        match self.reduction {
            Reduction::Division => self.reduce_division(x),
            Reduction::Barrett { k, .. } => self.reduce_barrett(x, k),
            Reduction::Mersenne(k) => self.reduce_mersenne(x, k),
            Reduction::Fermat(k) => self.reduce_fermat(x, k),
        }
    }

    fn reduce_division(&self, x: &mut Integer) {
        *x %= &self.n;
        if *x < 0 {
            *x += &self.n;
        }
    }

    /// q ≈ ⌊x / n⌋ = ((x >> (k−1))·μ) >> (k+1) ошибается не более чем на 2.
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
        match self.pow_method {
            PowMethod::Gmp => {
                let mut b = base.clone();
                self.reduce(&mut b);
                Integer::from(b.pow_mod_ref(exp, &self.n).expect("exp >= 0"))
            }
            PowMethod::Window => self.pow_window(base, exp),
        }
    }

    /// 2^k ≡ 1: x = hi·2^k + lo ≡ hi + lo.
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

    /// 2^k ≡ −1: x = hi·2^k + lo ≡ lo − hi. Знак храним отдельно.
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

    /// Возведение в степень слева направо скользящим окном.
    fn pow_window(&mut self, base: &Integer, exp: &Integer) -> Integer {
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
            i = j - 1;
        }
        acc.unwrap_or_else(|| Integer::from(1))
    }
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
    None
}

fn barrett(n: &Integer) -> Reduction {
    let k = n.significant_bits();
    let mu = Integer::from(Integer::u_pow_u(2, 2 * k)) / n;
    Reduction::Barrett { k, mu }
}
