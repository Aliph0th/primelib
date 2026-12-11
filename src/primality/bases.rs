use rug::rand::RandState;
use rug::Integer;

/// ψ12 and ψ13 (Sorenson, Webster 2015): the smallest strong pseudoprimes
/// to the first 12 and first 13 prime bases simultaneously.
const PSI_12: &str = "318665857834031151167461";
const PSI_13: &str = "3317044064679887385961981";

/// A base set for which Miller-Rabin is proven if n is below the bound.
pub fn deterministic(n: &Integer) -> Option<Vec<Integer>> {
    let count = if *n < parse(PSI_12) {
        12
    } else if *n < parse(PSI_13) {
        13
    } else {
        return None;
    };
    Some(first_primes(count))
}

pub fn first_primes(count: usize) -> Vec<Integer> {
    crate::arith::small_primes(count_bound(count))
        .into_iter()
        .take(count)
        .map(Integer::from)
        .collect()
}

/// Random bases from [2, n − 2].
pub fn random(n: &Integer, count: usize, seed: u64) -> Vec<Integer> {
    let mut rng = RandState::new();
    rng.seed(&Integer::from(seed));
    let range = Integer::from(n - 3u32);
    (0..count)
        .map(|_| Integer::from(range.random_below_ref(&mut rng)) + 2u32)
        .collect()
}

fn parse(s: &str) -> Integer {
    s.parse().expect("the constant is valid")
}

/// Upper bound on the k-th prime: k·(ln k + ln ln k) for k ≥ 6.
fn count_bound(count: usize) -> u32 {
    if count < 6 {
        return 13;
    }
    let k = count as f64;
    (k * (k.ln() + k.ln().ln())).ceil() as u32 + 1
}
