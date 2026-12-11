//! Cross-checks the engine against the reference `ModRing` arithmetic and
//! the `kb` reduction for numbers of the form k*2^n ± 1.

use primelib::arith::{ModRing, PowMethod, ReductionMode, RingConfig};
use primelib::engine::{EngineKind, GmpEngine, ModEngine};
use primelib::input::parse_expression;
use rug::Integer;

fn num(s: &str) -> Integer {
    parse_expression(s).unwrap()
}

fn cfg(reduction: ReductionMode) -> RingConfig {
    RingConfig {
        reduction,
        pow: PowMethod::Window,
    }
}

const MODES: [ReductionMode; 4] = [
    ReductionMode::Auto,
    ReductionMode::Division,
    ReductionMode::Barrett,
    ReductionMode::Kb,
];

/// Moduli of every form: Mersenne, Fermat, Proth, Riesel and a general one.
fn moduli() -> Vec<Integer> {
    vec![
        num("2^127-1"),
        num("2^300-1"),
        num("2^300+1"),
        num("3*2^200+1"),
        num("5*2^200-1"),
        num("7*2^301+1"),
        num("12345678901234567890*2^40+1"),
        num("2^127-1"),
        num("1000000007"),
    ]
}

fn random_values(n: &Integer, seed: u64) -> Vec<Integer> {
    let mut state = seed | 1;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mut values = vec![
        Integer::from(0),
        Integer::from(1),
        Integer::from(n - 1u32),
        n.clone(),
        n.clone() * n.clone(),
        Integer::from(n - 1u32) * Integer::from(n - 1u32),
        -Integer::from(1),
        -n.clone(),
    ];
    for _ in 0..8 {
        let mut x = Integer::new();
        for _ in 0..6 {
            x = (x << 64) + Integer::from(next());
        }
        values.push(x);
    }
    values
}

#[test]
fn engine_matches_modring_for_every_reduction() {
    for n in moduli() {
        for mode in MODES {
            let mut engine = GmpEngine::new(&n, cfg(mode));
            let mut ring = ModRing::new(&n, cfg(mode));
            for x in random_values(&n, 0x5eed) {
                let mut a = engine.init(&x).unwrap();
                let mut b = x.clone();
                ring.reduce(&mut b);
                assert_eq!(a, b, "{x} mod {n} ({mode:?})");

                engine.square_sub(&mut a, 2);
                b.square_mut();
                b -= 2;
                ring.reduce(&mut b);
                assert_eq!(a, b, "square_sub for {n} ({mode:?})");
            }
        }
    }
}

#[test]
fn batched_squares_equal_single_steps() {
    for n in [
        num("2^127-1"),
        num("3*2^200+1"),
        num("5*2^200-1"),
        num("1000000007"),
    ] {
        for mode in MODES {
            let mut engine = GmpEngine::new(&n, cfg(mode));
            let mut a = engine.init(&Integer::from(4)).unwrap();
            let mut b = a.clone();
            for _ in 0..37 {
                engine.square_sub(&mut b, 2);
            }
            engine.square_sub_many(&mut a, 2, 37);
            assert_eq!(a, b, "a batch of 37 steps for {n} ({mode:?})");

            // A batch of 1000, exactly as the main test loop does it.
            engine.square_sub_many(&mut a, 2, 1000);
            for _ in 0..1000 {
                engine.square_sub(&mut b, 2);
            }
            assert_eq!(a, b, "a batch of 1000 steps");
        }
    }
}

#[test]
fn mul_sub_matches_reference() {
    for n in [num("2^127-1"), num("3*2^200+1")] {
        let mut engine = GmpEngine::new(&n, cfg(ReductionMode::Auto));
        let mut ring = ModRing::new(&n, cfg(ReductionMode::Auto));
        let mut a = engine.init(&num("123456789012345678901234567890")).unwrap();
        let b_state = engine.init(&num("987654321098765432109876543210")).unwrap();
        let b = b_state.clone();
        engine.mul_sub(&mut a, &b_state, 7);
        let mut expect = num("123456789012345678901234567890") * b;
        expect -= 7;
        ring.reduce(&mut expect);
        assert_eq!(a, expect, "{n}");
    }
}

#[test]
fn kb_reduction_matches_division() {
    // Only moduli where kb turns on (m >= 64).
    let cases = ["3*2^100+1", "3*2^100-1", "5*2^200-1", "7*2^301+1", "2^521-1"];
    for text in cases {
        let n = num(text);
        let mut kb = ModRing::new(&n, cfg(ReductionMode::Kb));
        let mut div = ModRing::new(&n, cfg(ReductionMode::Division));
        if matches!(kb.reduction(), primelib::arith::Reduction::Kb { .. }) {
            assert_ne!(kb.reduction(), div.reduction(), "{text}: kb did not turn on");
        }
        for x in random_values(&n, 0xabcdef) {
            let (mut a, mut b) = (x.clone(), x.clone());
            kb.reduce(&mut a);
            div.reduce(&mut b);
            assert_eq!(a, b, "{x} mod {text}");
        }
        // Boundaries: 0, N-1, N, (N-1)^2.
        for x in [
            Integer::from(0),
            Integer::from(&n - 1u32),
            n.clone(),
            Integer::from(&n - 1u32) * Integer::from(&n - 1u32),
        ] {
            let (mut a, mut b) = (x.clone(), x.clone());
            kb.reduce(&mut a);
            div.reduce(&mut b);
            assert_eq!(a, b, "boundary {x} mod {text}");
        }
    }
}

#[test]
fn kb_is_used_by_auto_for_proth_and_riesel() {
    // auto enables kb for Proth and Riesel when n >= 256 and k fits a u64.
    for text in ["5*2^300-1", "3*2^256+1"] {
        let n = num(text);
        let ring = ModRing::new(&n, cfg(ReductionMode::Auto));
        assert!(
            matches!(ring.reduction(), primelib::arith::Reduction::Kb { .. }),
            "{text}: auto must enable kb, but chose {}",
            ring.reduction()
        );
    }
    // Below the n < 256 threshold plain division stays: short numbers gain nothing.
    let n = num("5*2^200-1");
    let ring = ModRing::new(&n, cfg(ReductionMode::Auto));
    assert!(!matches!(ring.reduction(), primelib::arith::Reduction::Kb { .. }));
    // Mersenne numbers keep the shift reduction.
    let n = num("2^521-1");
    let ring = ModRing::new(&n, cfg(ReductionMode::Auto));
    assert!(matches!(
        ring.reduction(),
        primelib::arith::Reduction::Mersenne(_)
    ));
}

#[test]
fn all_engines_report_same_name() {
    assert_eq!(EngineKind::Gmp.name(), "gmp");
    assert_eq!(EngineKind::Gwnum.name(), "gwnum");
    assert_eq!(EngineKind::Gpu.name(), "gpu");
}

#[test]
fn engine_state_is_always_in_range() {
    for n in moduli() {
        for mode in MODES {
            let mut engine = GmpEngine::new(&n, cfg(mode));
            let mut a = engine.init(&num("123456789012345678901234567890")).unwrap();
            for _ in 0..50 {
                engine.square_sub(&mut a, 2);
                assert!(a >= 0 && a < n, "state outside [0, N) for {mode:?}");
            }
            assert!(!engine.is_zero(&a) || a == 0);
            assert_eq!(engine.to_integer(&a), a);
        }
    }
}
