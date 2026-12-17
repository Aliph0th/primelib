use super::{Step, Verdict};
use crate::arith::small_primes;
use crate::progress::{self, Progress};
use rug::Integer;

/// Screen: n < 2, small primes, parity, and trial division up to `limit`.
pub fn prechecks(n: &Integer, limit: u32) -> Step {
    prechecks_with(n, limit, None)
}

/// [`prechecks`] with a work bar counting the primes already tried.
pub fn prechecks_with(n: &Integer, limit: u32, progress: Option<&Progress>) -> Step {
    if *n < 2 {
        return Step::Stop(Verdict::NotPrime("numbers below 2 are not prime".into()));
    }
    if *n == 2 || *n == 3 {
        return Step::Stop(Verdict::Prime("small prime".into()));
    }
    if n.is_even() {
        return Step::Stop(Verdict::NotPrime("divisible by 2".into()));
    }
    if limit < 3 {
        return Step::Pass;
    }

    let primes = small_primes(limit);
    let work = progress::work(progress, "trial division", primes.len().saturating_sub(1) as u64);
    work.set_message(format!("primes up to {limit}"));
    let mut group: Vec<u32> = Vec::new();
    let mut product: u64 = 1;
    for &p in primes.iter().skip(1) {
        if product * p as u64 > u32::MAX as u64 {
            if let Some(v) = check_group(n, &group, product as u32) {
                return Step::Stop(v);
            }
            work.inc(group.len() as u64);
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
            "no divisors among the primes <= {limit}, and n < ({limit}+1)^2"
        )));
    }
    Step::Pass
}

/// One remainder n mod (p1·p2·…) instead of a separate pass over n per prime.
fn check_group(n: &Integer, group: &[u32], product: u32) -> Option<Verdict> {
    if group.is_empty() {
        return None;
    }
    let r = n.mod_u(product);
    for &p in group {
        if r.is_multiple_of(p) {
            return Some(if *n == p {
                Verdict::Prime("small prime".into())
            } else {
                Verdict::NotPrime(format!("divisible by {p}"))
            });
        }
    }
    None
}
