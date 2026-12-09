use rug::Integer;

/// Символ Якоби (a/n) для малого `a` и нечётного n > 0.
pub fn jacobi(a: i64, n: &Integer) -> i32 {
    debug_assert!(n.is_odd() && *n > 0);
    let mut sign = 1;
    if a < 0 && n.mod_u(4) == 3 {
        sign = -sign;
    }
    let mut a = a.unsigned_abs();
    if a == 0 {
        return if *n == 1 { 1 } else { 0 };
    }
    let twos = a.trailing_zeros();
    a >>= twos;
    if twos % 2 == 1 && matches!(n.mod_u(8), 3 | 5) {
        sign = -sign;
    }
    if a == 1 {
        return sign;
    }
    if a % 4 == 3 && n.mod_u(4) == 3 {
        sign = -sign;
    }
    let r = Integer::from(n % a).to_u64_wrapping();
    sign * jacobi_u64(r, a)
}

fn jacobi_u64(mut a: u64, mut n: u64) -> i32 {
    let mut t = 1;
    a %= n;
    while a != 0 {
        let twos = a.trailing_zeros();
        a >>= twos;
        if twos % 2 == 1 && matches!(n % 8, 3 | 5) {
            t = -t;
        }
        std::mem::swap(&mut a, &mut n);
        if a % 4 == 3 && n % 4 == 3 {
            t = -t;
        }
        a %= n;
    }
    if n == 1 {
        t
    } else {
        0
    }
}

/// НОД(n, v) для малого v.
pub fn gcd_small(n: &Integer, v: u64) -> u64 {
    if v == 0 {
        return 0;
    }
    let mut a = Integer::from(n % v).to_u64_wrapping();
    let mut b = v;
    while a != 0 {
        let r = b % a;
        b = a;
        a = r;
    }
    b
}
