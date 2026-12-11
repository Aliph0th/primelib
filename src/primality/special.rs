use rug::Integer;
use serde::Serialize;

/// A number form that has its own test: N = k·2^m ± 1 with odd k.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FormKind {
    /// N = 2^p − 1: Lucas-Lehmer test
    Mersenne,
    /// N = k·2^n + 1 in the provable range k < 2^n: Proth test
    Proth,
    /// N = k·2^n − 1 in the provable range k < 2^n, n > 2: LLR test
    Riesel,
}

impl FormKind {
    pub fn name(self) -> &'static str {
        match self {
            FormKind::Mersenne => "mersenne",
            FormKind::Proth => "proth",
            FormKind::Riesel => "riesel",
        }
    }
}

/// A matching number form together with its decomposition.
///
/// `provable` is k < 2^m: only in that range do the Proth and LLR theorems
/// give a proof. Outside it the same computation yields only Euler's
/// criterion to base a.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecialForm {
    pub kind: FormKind,
    /// k (1 for Mersenne)
    pub k: Integer,
    /// Power of two: p for Mersenne, m for Proth/Riesel.
    pub exponent: u32,
    /// 1 for N = k·2^m + 1, −1 for N = k·2^m − 1.
    pub sign: i8,
    pub provable: bool,
}

impl SpecialForm {
    pub fn exponent_value(&self) -> u64 {
        self.exponent as u64
    }

    /// k as a u64, if it fits.
    pub fn k_u64(&self) -> Option<u64> {
        self.k.to_u64()
    }

    /// Short form description: `mersenne p=127`, `proth k=3 n=100`, …
    pub fn describe(&self) -> String {
        let mut s = match self.kind {
            FormKind::Mersenne => format!("mersenne p={}", self.exponent),
            FormKind::Proth => format!("proth k={} n={}", self.k, self.exponent),
            FormKind::Riesel => format!("riesel k={} n={}", self.k, self.exponent),
        };
        if !self.provable {
            s.push_str(" (k >= 2^n, Euler's criterion only)");
        }
        s
    }
}

/// All matching forms of the number.
///
/// - Mersenne: n + 1 is a power of two.
/// - Proth: n − 1 = k·2^m with odd k and k < 2^m.
/// - Riesel: n + 1 = k·2^m with odd k and k < 2^m (k = 1 is Mersenne).
///
/// The range k >= 2^m is not returned: the Proth and LLR theorems give no
/// proof there, so the number is not treated as "special". The explicit
/// `proth` and `llr` subcommands still accept such numbers and honestly
/// return `ProbablePrime` when Euler's criterion holds.
///
/// A negative n or n < 3 has no form.
pub fn detect_form(n: &Integer) -> Vec<SpecialForm> {
    let mut forms = Vec::new();
    if *n < 3 || n.is_even() {
        return forms;
    }

    if Integer::from(n + 1u32).is_power_of_two() {
        forms.push(SpecialForm {
            kind: FormKind::Mersenne,
            k: Integer::from(1),
            // N + 1 = 2^p, so p = log2(N + 1).
            exponent: Integer::from(n + 1u32).significant_bits() - 1,
            sign: -1,
            provable: true,
        });
    }
    if let Some((k, m)) = split_odd_power(&Integer::from(n - 1u32)) {
        if fits_provable(&k, m) {
            forms.push(SpecialForm {
                kind: FormKind::Proth,
                provable: true,
                k,
                exponent: m as u32,
                sign: 1,
            });
        }
    }
    if let Some((k, m)) = split_odd_power(&Integer::from(n + 1u32)) {
        // k = 1 is already covered by the Lucas-Lehmer test.
        if k != 1 && fits_provable(&k, m) {
            forms.push(SpecialForm {
                kind: FormKind::Riesel,
                provable: true,
                k,
                exponent: m as u32,
                sign: -1,
            });
        }
    }
    forms
}

/// A form for an explicit subcommand: the decomposition is checked, but the
/// k < 2^m range is not required — the answer then becomes probabilistic.
pub fn form_unchecked(n: &Integer, kind: FormKind) -> Option<SpecialForm> {
    if *n < 3 || n.is_even() || kind == FormKind::Mersenne {
        return None;
    }
    let sign = if kind == FormKind::Proth { 1 } else { -1 };
    let v = if sign == 1 {
        Integer::from(n - 1u32)
    } else {
        Integer::from(n + 1u32)
    };
    let (k, m) = split_odd_power(&v)?;
    Some(SpecialForm {
        kind,
        provable: fits_provable(&k, m),
        k,
        exponent: m as u32,
        sign,
    })
}

/// v = k·2^m with odd k.
fn split_odd_power(v: &Integer) -> Option<(Integer, u64)> {
    let m = v.find_one(0)? as u64;
    let mut t = v.clone();
    t >>= m as u32;
    Some((t, m))
}

/// The provable-range condition k < 2^m.
fn fits_provable(k: &Integer, m: u64) -> bool {
    k.significant_bits() as u64 <= m
}
