use super::{Step, Verdict};
use crate::arith::small_primes;
use rug::Integer;

/// Отсев: n < 2, малые простые, чётность и пробное деление до `limit`.
pub fn prechecks(n: &Integer, limit: u32) -> Step {
    if *n < 2 {
        return Step::Stop(Verdict::NotPrime("числа меньше 2 не простые".into()));
    }
    if *n == 2 || *n == 3 {
        return Step::Stop(Verdict::Prime("малое простое число".into()));
    }
    if n.is_even() {
        return Step::Stop(Verdict::NotPrime("делится на 2".into()));
    }
    if limit < 3 {
        return Step::Pass;
    }

    let primes = small_primes(limit);
    let mut group: Vec<u32> = Vec::new();
    let mut product: u64 = 1;
    for &p in primes.iter().skip(1) {
        if product * p as u64 > u32::MAX as u64 {
            if let Some(v) = check_group(n, &group, product as u32) {
                return Step::Stop(v);
            }
            group.clear();
            product = 1;
        }
        group.push(p);
        product *= p as u64;
    }
    if let Some(v) = check_group(n, &group, product as u32) {
        return Step::Stop(v);
    }

    let bound = Integer::from(limit as u64 + 1).square();
    if *n < bound {
        return Step::Stop(Verdict::Prime(format!(
            "нет делителей среди простых ≤ {limit}, а n < ({limit}+1)²"
        )));
    }
    Step::Pass
}

/// Один остаток n mod (p1·p2·…) вместо отдельного прохода по n для каждого p.
fn check_group(n: &Integer, group: &[u32], product: u32) -> Option<Verdict> {
    if group.is_empty() {
        return None;
    }
    let r = n.mod_u(product);
    for &p in group {
        if r.is_multiple_of(p) {
            return Some(if *n == p {
                Verdict::Prime("малое простое число".into())
            } else {
                Verdict::NotPrime(format!("делится на {p}"))
            });
        }
    }
    None
}
