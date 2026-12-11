/// Primes up to `limit` inclusive (Eratosthenes sieve over odd numbers only).
pub fn small_primes(limit: u32) -> Vec<u32> {
    if limit < 2 {
        return Vec::new();
    }
    let limit = limit as usize;
    let mut composite = vec![false; limit / 2 + 1];
    let mut primes = vec![2u32];
    let mut i = 3usize;
    while i <= limit {
        if !composite[i / 2] {
            primes.push(i as u32);
            let mut j = i * i;
            while j <= limit {
                composite[j / 2] = true;
                j += 2 * i;
            }
        }
        i += 2;
    }
    primes
}
