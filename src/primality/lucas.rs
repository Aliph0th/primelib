use crate::arith::{gcd_small, jacobi, ModRing};
use clap::ValueEnum;
use rug::{Assign, Integer};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum LucasKind {
    /// U_{n+1} ≡ 0 (mod n)
    Standard,
    /// Сильный тест: U_d ≡ 0 или V_{d·2^r} ≡ 0
    Strong,
    /// Экстра-сильный тест с Q = 1 (параметры Бэйли)
    ExtraStrong,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum ParamMethod {
    /// Метод A Селфриджа: D = 5, −7, 9, −11, …; P = 1, Q = (1 − D)/4
    Selfridge,
    /// Метод A*: как Selfridge, но при Q = −1 берётся P = Q = 5
    SelfridgeStar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct LucasParams {
    pub p: i64,
    pub q: i64,
    pub d: i64,
}

pub enum ParamSearch {
    Found(LucasParams),
    /// НОД(n, значение) > 1 — найден делитель.
    Factor(u64),
    /// n — полный квадрат, подходящего D не существует.
    Square,
}

pub fn selfridge(n: &Integer, star: bool) -> ParamSearch {
    let mut d: i64 = 5;
    for attempt in 0.. {
        if attempt == 32 && n.is_perfect_square() {
            return ParamSearch::Square;
        }
        match jacobi(d, n) {
            -1 => break,
            0 if *n != d.unsigned_abs() => return ParamSearch::Factor(d.unsigned_abs()),
            _ => d = if d > 0 { -(d + 2) } else { -d + 2 },
        }
    }
    let (p, q) = if star && d == 5 { (5, 5) } else { (1, (1 - d) / 4) };
    finish(n, LucasParams { p, q, d })
}

/// Метод Бэйли для экстра-сильного теста: P = 3, 4, 5, …; Q = 1; D = P² − 4.
pub fn baillie(n: &Integer) -> ParamSearch {
    for p in 3i64.. {
        if p == 40 && n.is_perfect_square() {
            return ParamSearch::Square;
        }
        let d = p * p - 4;
        match jacobi(d, n) {
            -1 => return finish(n, LucasParams { p, q: 1, d }),
            0 => {
                let g = gcd_small(n, d as u64);
                if *n != g {
                    return ParamSearch::Factor(g);
                }
            }
            _ => {}
        }
    }
    unreachable!()
}

fn finish(n: &Integer, params: LucasParams) -> ParamSearch {
    let g = gcd_small(n, params.q.unsigned_abs());
    if g > 1 && *n != g {
        return ParamSearch::Factor(g);
    }
    ParamSearch::Found(params)
}

/// Цепочка Лукаса: возвращает (V_k, V_{k+1}, Q^k) mod n, k ≥ 1.
/// Удвоение: V_2k = V_k² − 2Q^k, V_{2k+1} = V_k·V_{k+1} − P·Q^k.
pub fn lucas_v(ring: &mut ModRing, lp: LucasParams, k: &Integer) -> (Integer, Integer, Integer) {
    let n = ring.modulus().clone();
    let (p, q) = (lp.p, lp.q);
    let unit_q = q == 1;

    let mut vk = residue(p, &n);
    let mut vk1 = residue(p * p - 2 * q, &n);
    let mut qk = residue(q, &n);
    let mut t = Integer::new();

    for i in (0..k.significant_bits() - 1).rev() {
        if k.get_bit(i) {
            vk *= &vk1;
            t.assign(&qk * p);
            vk -= &t;
            ring.reduce(&mut vk);

            vk1.square_mut();
            t.assign(&qk * (2 * q));
            vk1 -= &t;
            ring.reduce(&mut vk1);

            if !unit_q {
                qk.square_mut();
                qk *= q;
                ring.reduce(&mut qk);
            }
        } else {
            vk1 *= &vk;
            t.assign(&qk * p);
            vk1 -= &t;
            ring.reduce(&mut vk1);

            vk.square_mut();
            t.assign(&qk * 2u32);
            vk -= &t;
            ring.reduce(&mut vk);

            if !unit_q {
                ring.sqr(&mut qk);
            }
        }
    }
    (vk, vk1, qk)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LucasResult {
    Pass,
    Fail,
    /// Основной тест пройден, но не выполнено дополнительное условие.
    StrengthenFail(&'static str),
}

/// Тест Лукаса заданного вида; `strengthen` добавляет проверки
/// V_{n+1} ≡ 2Q и Q^{(n+1)/2} ≡ Q·(Q/n) (mod n).
pub fn test(ring: &mut ModRing, lp: LucasParams, kind: LucasKind, strengthen: bool) -> LucasResult {
    let n = ring.modulus().clone();
    let n_plus_1 = Integer::from(&n + 1u32);

    let (passed, v_n1, q_half) = match kind {
        LucasKind::Standard => {
            let (v, v_next, _) = lucas_v(ring, lp, &n_plus_1);
            let passed = u_is_zero(ring, lp, &v, &v_next);
            let q_half = (strengthen && lp.q != 1)
                .then(|| ring.pow(&residue(lp.q, &n), &Integer::from(&n_plus_1 >> 1)));
            (passed, v, q_half)
        }
        LucasKind::Strong | LucasKind::ExtraStrong => {
            let s = n_plus_1.find_one(0).expect("n + 1 > 0");
            let d = Integer::from(&n_plus_1 >> s);
            let (mut v, v_next, mut qk) = lucas_v(ring, lp, &d);
            let u_zero = u_is_zero(ring, lp, &v, &v_next);

            let zero_checks = if kind == LucasKind::Strong { s } else { s - 1 };
            let mut passed = if kind == LucasKind::Strong {
                u_zero || v == 0
            } else {
                (u_zero && (v == 2 || v == Integer::from(&n - 2u32))) || (zero_checks > 0 && v == 0)
            };
            if passed && !strengthen {
                return LucasResult::Pass;
            }

            let mut q_half = None;
            let mut t = Integer::new();
            for r in 1..=s {
                if r == s {
                    q_half = Some(qk.clone());
                }
                v.square_mut();
                t.assign(&qk * 2u32);
                v -= &t;
                ring.reduce(&mut v);
                if lp.q != 1 {
                    ring.sqr(&mut qk);
                }
                if r < zero_checks && v == 0 {
                    passed = true;
                    if !strengthen {
                        return LucasResult::Pass;
                    }
                }
            }
            (passed, v, q_half.filter(|_| lp.q != 1))
        }
    };

    if !passed {
        return LucasResult::Fail;
    }
    if !strengthen {
        return LucasResult::Pass;
    }
    if v_n1 != residue(2 * lp.q, &n) {
        return LucasResult::StrengthenFail("V_{n+1} ≢ 2Q (mod n)");
    }
    if let Some(qh) = q_half {
        let expected = residue(lp.q * jacobi(lp.q, &n) as i64, &n);
        if qh != expected {
            return LucasResult::StrengthenFail("Q^{(n+1)/2} ≢ Q·(Q/n) (mod n)");
        }
    }
    LucasResult::Pass
}

/// D·U_k = 2·V_{k+1} − P·V_k, а D обратимо, поэтому U_k ≡ 0 ⇔ 2V_{k+1} ≡ P·V_k.
fn u_is_zero(ring: &mut ModRing, lp: LucasParams, v: &Integer, v_next: &Integer) -> bool {
    let mut x = Integer::from(v_next * 2u32);
    x -= Integer::from(v * lp.p);
    ring.reduce(&mut x);
    x == 0
}

fn residue(x: i64, n: &Integer) -> Integer {
    let mut r = Integer::from(x);
    r %= n;
    if r < 0 {
        r += n;
    }
    r
}
