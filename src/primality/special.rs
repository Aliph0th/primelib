use rug::Integer;
use serde::Serialize;

/// Вид числа, для которого есть свой тест: N = k·2^m ± 1 (k нечётное).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FormKind {
    /// N = 2^p − 1: тест Люка–Лемера
    Mersenne,
    /// N = k·2^n + 1 в «доказуемой» области k < 2^n: тест Прота
    Proth,
    /// N = k·2^n − 1 в «доказуемой» области k < 2^n, n > 2: LLR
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

/// Подходящий вид числа вместе с его разложением.
///
/// Поле `provable` = k < 2^m: только в этой области тесты Прота и LLR
/// дают строгое доказательство. Вне её те же вычисления дают лишь
/// критерий Эйлера по основанию a.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpecialForm {
    pub kind: FormKind,
    /// k (для Мерсенна — 1)
    pub k: Integer,
    /// Показатель степени двойки: p для Мерсенна, m для Прота/Ризеля.
    pub exponent: u32,
    /// 1 — N = k·2^m + 1, −1 — N = k·2^m − 1.
    pub sign: i8,
    pub provable: bool,
}

impl SpecialForm {
    pub fn exponent_value(&self) -> u64 {
        self.exponent as u64
    }

    /// k в виде u64, если помещается.
    pub fn k_u64(&self) -> Option<u64> {
        self.k.to_u64()
    }

    /// Краткая запись вида: `mersenne p=127`, `proth k=3 n=100`, …
    pub fn describe(&self) -> String {
        let mut s = match self.kind {
            FormKind::Mersenne => format!("mersenne p={}", self.exponent),
            FormKind::Proth => format!("proth k={} n={}", self.k, self.exponent),
            FormKind::Riesel => format!("riesel k={} n={}", self.k, self.exponent),
        };
        if !self.provable {
            s.push_str(" (k ≥ 2^n, только критерий Эйлера)");
        }
        s
    }
}

/// Все подходящие виды числа.
///
/// - Мерсенн: n + 1 — степень двойки.
/// - Прот: n − 1 = k·2^m с нечётным k и k < 2^m.
/// - Ризель: n + 1 = k·2^m с нечётным k и k < 2^m (при k = 1 это Мерсенн).
///
/// Область k ≥ 2^m не возвращается: там теоремы Прота и LLR не дают
/// доказательства, и число не считается «особым». Явные подкоманды
/// `proth` и `llr` такие числа всё же принимают и честно возвращают
/// `ProbablePrime`, если критерий Эйлера выполнен.
///
/// У отрицательного n или у n < 3 видов нет.
pub fn detect_form(n: &Integer) -> Vec<SpecialForm> {
    let mut forms = Vec::new();
    if *n < 3 || n.is_even() {
        return forms;
    }

    if Integer::from(n + 1u32).is_power_of_two() {
        forms.push(SpecialForm {
            kind: FormKind::Mersenne,
            k: Integer::from(1),
            // N + 1 = 2^p, поэтому p = log2(N + 1).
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
        // k = 1 уже покрыт тестом Люка–Лемера.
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

/// Вид числа для явной подкоманды: разложение проверяется, но область
/// k < 2^m не требуется — ответ тогда будет вероятностным.
pub fn form_unchecked(n: &Integer, kind: FormKind) -> Option<SpecialForm> {
    if *n < 3 || n.is_even() {
        return None;
    }
    let sign = if kind == FormKind::Proth { 1 } else { -1 };
    let v = if sign == 1 {
        Integer::from(n - 1u32)
    } else {
        Integer::from(n + 1u32)
    };
    let (k, m) = split_odd_power(&v)?;
    if kind == FormKind::Mersenne {
        return None;
    }
    Some(SpecialForm {
        kind,
        provable: fits_provable(&k, m),
        k,
        exponent: m as u32,
        sign,
    })
}

/// v = k·2^m, k нечётное.
fn split_odd_power(v: &Integer) -> Option<(Integer, u64)> {
    let m = v.find_one(0)? as u64;
    let mut t = v.clone();
    t >>= m as u32;
    Some((t, m))
}

/// Условие «доказуемой» области k < 2^m.
fn fits_provable(k: &Integer, m: u64) -> bool {
    k.significant_bits() as u64 <= m
}
