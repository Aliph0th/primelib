//! Checks of the three special tests: form detection, Lucas-Lehmer, Proth
//! and LLR tests, checkpoints and engine refusals.

use primelib::arith::{ModRing, PowMethod, ReductionMode, RingConfig};
use primelib::engine::{Checkpoint, EngineError, EngineKind, GmpEngine, ModEngine, RunConfig};
use primelib::input::parse_expression;
use primelib::primality::bpsw::{self, BpswConfig};
use primelib::primality::llr::{self, LlrConfig};
use primelib::primality::lucas_lehmer::{self, LlConfig};
use primelib::primality::proth::{self, ProthConfig};
use primelib::primality::special::{self, detect_form, FormKind, SpecialForm};
use primelib::primality::trial;
use rug::Integer;

const RING: RingConfig = RingConfig {
    reduction: ReductionMode::Auto,
    pow: PowMethod::Window,
};

fn num(s: &str) -> Integer {
    parse_expression(s).unwrap()
}

fn ll_cfg() -> LlConfig {
    LlConfig {
        run: RunConfig {
            trial_limit: 0,
            ..RunConfig::default()
        },
        factor_limit: 100_000,
    }
}

fn proth_cfg() -> ProthConfig {
    ProthConfig {
        run: RunConfig {
            trial_limit: 0,
            ..RunConfig::default()
        },
        max_bases: 50,
    }
}

fn llr_cfg() -> LlrConfig {
    LlrConfig {
        run: RunConfig {
            trial_limit: 0,
            ..RunConfig::default()
        },
        fast_path: true,
    }
}

/// A form of k*2^n ± 1, as found by `detect_form` (or accepted unchecked).
fn form_of(k: u64, n: u32, plus: bool) -> SpecialForm {
    let kind = if plus { FormKind::Proth } else { FormKind::Riesel };
    let value = form_value(k, n, plus);
    // Outside k < 2^n the explicit subcommand still works.
    detect_form(&value)
        .into_iter()
        .find(|f| f.kind == kind)
        .or_else(|| special::form_unchecked(&value, kind))
        .unwrap_or_else(|| panic!("no form {kind:?} for {k}*2^{n}"))
}

/// The number k*2^n ± 1.
fn form_value(k: u64, n: u32, plus: bool) -> Integer {
    let mut v = Integer::from(k) << n;
    if plus {
        v += 1u32;
    } else {
        v -= 1u32;
    }
    v
}

/// Oracle: an independent BPSW run on the same number.
fn bpsw_says_prime(n: &Integer) -> bool {
    bpsw::check(
        n,
        &BpswConfig {
            mr_base: Integer::from(2),
            lucas: primelib::primality::lucas::LucasKind::Strong,
            params: primelib::primality::lucas::ParamMethod::Selfridge,
            strengthen: false,
            extra_rounds: 0,
            seed: 1,
            threads: 1,
            trial_limit: 0,
            ring: RING,
        },
        None,
    )
    .verdict
    .is_prime_like()
}

#[test]
fn detects_special_forms() {
    // Mersenne.
    for p in [2u32, 3, 31, 127] {
        let n = (Integer::from(1) << p) - 1u32;
        let forms = detect_form(&n);
        let m = forms
            .iter()
            .find(|f| f.kind == FormKind::Mersenne)
            .unwrap_or_else(|| panic!("M_{p}"));
        assert_eq!(m.exponent, p);
        assert_eq!(m.k, 1);
        assert!(m.provable);
    }

    // Proth and Riesel.
    let f = form_of(3, 100, true);
    assert_eq!(f.k, 3);
    assert_eq!(f.exponent, 100);
    assert!(f.provable);
    assert_eq!(f.sign, 1);

    let f = form_of(5, 200, false);
    assert_eq!(f.k, 5);
    assert_eq!(f.exponent, 200);
    assert!(f.provable);
    assert_eq!(f.sign, -1);

    // k >= 2^n is outside the theorem, so no "special" form is returned.
    assert!(detect_form(&form_value(9, 3, true)).is_empty());
    assert!(detect_form(&form_value(9, 3, false)).is_empty());
    // But the explicit subcommand accepts it (marked as not provable).
    let f = special::form_unchecked(&form_value(9, 3, true), FormKind::Proth).unwrap();
    assert!(!f.provable);
    assert_eq!(f.k, 9);

    // k = 1 for Riesel is Mersenne and is not returned as a separate form.
    let n = (Integer::from(1) << 61) - 1u32;
    let forms = detect_form(&n);
    assert!(forms.iter().all(|f| f.kind != FormKind::Riesel));

    // An ordinary number fits nothing.
    assert!(detect_form(&Integer::from(1000003)).is_empty());
    // Neither do even and small numbers.
    assert!(detect_form(&Integer::from(2)).is_empty());
    assert!(detect_form(&Integer::from(1)).is_empty());
}

#[test]
fn lucas_lehmer_known_mersenne_primes() {
    for p in [2u64, 3, 5, 7, 13, 17, 19, 31, 61, 89, 107, 127, 521] {
        let out = lucas_lehmer::check(p, &ll_cfg(), None).unwrap();
        assert!(
            out.verdict.is_prime_like(),
            "M_{p} must be prime: {:?}",
            out.verdict
        );
    }
}

#[test]
fn lucas_lehmer_known_composites() {
    // Composite exponents: N is composite for sure.
    for p in [11u64, 23, 29, 37, 41, 43, 47, 53, 59, 67] {
        let out = lucas_lehmer::check(p, &ll_cfg(), None).unwrap();
        assert!(!out.verdict.is_prime_like(), "M_{p}: {:?}", out.verdict);
    }
    // Prime p that do not give Mersenne primes: M_523, M_1277.
    for p in [523u64, 1277] {
        let out = lucas_lehmer::check(p, &ll_cfg(), None).unwrap();
        assert!(!out.verdict.is_prime_like(), "M_{p}: {:?}", out.verdict);
    }
}

#[test]
fn mersenne_sieve_finds_divisor() {
    // 2^23 - 1 = 47 * 178481, and 47 = 2*1*23 + 1 has the right form.
    let n = lucas_lehmer::modulus(23);
    let step = lucas_lehmer::mersenne_factor_stage(&n, 23, 100_000, None);
    assert!(!matches!(step, primelib::primality::Step::Pass));

    // q = 2*j*p + 1 can equal N itself (p = 3, q = 7): that is not a divisor.
    let n = lucas_lehmer::modulus(3);
    assert!(matches!(
        lucas_lehmer::mersenne_factor_stage(&n, 3, 100_000, None),
        primelib::primality::Step::Pass
    ));
}

#[test]
fn proth_matches_bpsw_on_small_forms() {
    for n in 2u32..18 {
        let mut k = 1u64;
        while k < (1u64 << n).min(400) {
            if k % 2 == 1 {
                let f = form_of(k, n, true);
                let value = Integer::from(&f.k << f.exponent) + 1u32;
                let (out, _) = proth::check(&f, &proth_cfg(), None).unwrap();
                assert_eq!(
                    out.verdict.is_prime_like(),
                    bpsw_says_prime(&value),
                    "Proth {k}*2^{n} + 1 = {value}: {:?}",
                    out.verdict
                );
            }
            k += 2;
        }
    }
}

#[test]
fn proth_reports_proof_only_in_its_domain() {
    // 9*2^3 + 1 = 73 is prime, but k = 9 >= 2^3: Euler's criterion only.
    let f = form_of(9, 3, true);
    let (out, _) = proth::check(&f, &proth_cfg(), None).unwrap();
    assert_eq!(out.verdict.token(), "probable_prime", "{:?}", out.verdict);

    // 5*2^3 + 1 = 41 is prime and inside the theorem's range: proved.
    let f = form_of(5, 3, true);
    let (out, _) = proth::check(&f, &proth_cfg(), None).unwrap();
    assert_eq!(out.verdict.token(), "prime", "{:?}", out.verdict);
}

#[test]
fn proth_rejects_composites() {
    // 3*2^4 + 1 = 49 = 7^2; 7*2^8 + 1 = 1793 = 11*163; 15*2^8 + 1 = 3841 = 23*167.
    for (k, n) in [(3u64, 4u32), (7, 8), (15, 8)] {
        let f = form_of(k, n, true);
        let (out, _) = proth::check(&f, &proth_cfg(), None).unwrap();
        assert!(!out.verdict.is_prime_like(), "{k}*2^{n} + 1: {:?}", out.verdict);
    }
}

#[test]
fn llr_matches_bpsw_on_small_forms() {
    for n in 3u32..18 {
        let mut k = 1u64;
        while k < (1u64 << n).min(400) {
            if k % 2 == 1 && k != 1 {
                let f = form_of(k, n, false);
                let value = Integer::from(&f.k << f.exponent) - 1u32;
                let (out, _) = llr::check(&f, &llr_cfg(), None).unwrap();
                assert_eq!(
                    out.verdict.is_prime_like(),
                    bpsw_says_prime(&value),
                    "LLR {k}*2^{n} - 1 = {value}: {:?}",
                    out.verdict
                );
            }
            k += 2;
        }
    }
}

#[test]
fn llr_known_primes_and_composites() {
    // Riesel primes.
    for (k, n) in [(3u64, 3u32), (3, 4), (5, 4), (7, 4), (3, 6)] {
        let f = form_of(k, n, false);
        let value = Integer::from(&f.k << f.exponent) - 1u32;
        let (out, _) = llr::check(&f, &llr_cfg(), None).unwrap();
        assert_eq!(
            out.verdict.is_prime_like(),
            bpsw_says_prime(&value),
            "{k}*2^{n} - 1: {:?}",
            out.verdict
        );
    }
    // 3*2^20 - 1 = 13 * 241979 is composite.
    let f = form_of(3, 20, false);
    let (out, _) = llr::check(&f, &llr_cfg(), None).unwrap();
    assert!(!out.verdict.is_prime_like());
}

#[test]
fn llr_fast_path_matches_universal() {
    for n in 3u32..24 {
        for k in (3u64..40).step_by(2) {
            let f = form_of(k, n, false);
            let slow = llr::check(
                &f,
                &LlrConfig {
                    run: llr_cfg().run,
                    fast_path: false,
                },
                None,
            )
            .unwrap()
            .0;
            let fast = llr::check(&f, &llr_cfg(), None).unwrap().0;
            assert_eq!(
                slow.verdict.token(),
                fast.verdict.token(),
                "{k}*2^{n} - 1: the P = 4 fast path disagrees with the universal search"
            );
        }
    }
}

#[test]
fn engine_selection_is_explicit() {
    assert!(EngineKind::Gmp.ensure_available().is_ok());
    for kind in [EngineKind::Gwnum, EngineKind::Gpu] {
        match kind.ensure_available() {
            Err(EngineError::Unavailable(msg)) => {
                assert!(msg.contains(kind.name()), "{msg}");
            }
            other => panic!("{kind:?} must fail, but returned {other:?}"),
        }
    }
}

#[test]
fn checkpoint_roundtrip_and_resume() {
    let dir = std::env::temp_dir().join(format!("primelib-cp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("m127.cp");

    // A genuine checkpoint: the state after 60 steps of the test.
    let n = lucas_lehmer::modulus(127);
    let mut engine = GmpEngine::new(&n, RING);
    let mut s = engine.init(&Integer::from(4)).unwrap();
    engine.square_sub_many(&mut s, 2, 60);
    let point = Checkpoint::new(
        "lucas-lehmer",
        vec![("p".to_string(), "127".to_string())],
        60,
        125,
        s,
    );
    point.write(&path).unwrap();
    let back = Checkpoint::load(&path).unwrap().expect("the file can be read");
    assert_eq!(back, point);

    // Corruption is caught by the checksum.
    let text = point.render().replace("iteration 60", "iteration 61");
    assert!(Checkpoint::parse(&text).is_err());

    // Resuming gives the same verdict as a full run.
    let full = lucas_lehmer::check(127, &ll_cfg(), None).unwrap();
    let cfg = LlConfig {
        run: RunConfig {
            trial_limit: 0,
            checkpoint: Some(primelib::engine::CheckpointConfig::new(
                &path,
                std::time::Duration::from_secs(3600),
            )),
            ..RunConfig::default()
        },
        factor_limit: 0,
    };
    let resumed = lucas_lehmer::check(127, &cfg, None).unwrap();
    assert_eq!(
        full.verdict.token(),
        resumed.verdict.token(),
        "resume from a checkpoint"
    );
    assert!(
        resumed
            .stages
            .iter()
            .any(|s| s.result.contains("resumed from a checkpoint")),
        "the report must mention the resume: {:?}",
        resumed.stages
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn modulus_helpers_agree_with_definition() {
    for k in [3u64, 5, 7] {
        for n in [3u32, 10, 64] {
            let f = form_of(k, n, true);
            assert_eq!(proth::modulus(&f), (Integer::from(k) << n) + 1u32);
            let f = form_of(k, n, false);
            assert_eq!(llr::modulus(&f), (Integer::from(k) << n) - 1u32);
        }
    }
    assert_eq!(lucas_lehmer::modulus(31), num("2^31-1"));
}

#[test]
fn square_sub_handles_nonpositive_start() {
    // s in {0, 1} makes s^2 - 2 negative; the reduction must return
    // N - 2 and N - 1 instead of a negative number.
    let n = num("2^127-1");
    let mut engine = GmpEngine::new(&n, RING);
    let zero = engine.init(&Integer::from(0)).unwrap();
    let mut a = zero.clone();
    engine.square_sub(&mut a, 2);
    assert_eq!(a, Integer::from(&n - 2u32));

    let one = engine.init(&Integer::from(1)).unwrap();
    let mut b = one;
    engine.square_sub(&mut b, 2);
    assert_eq!(b, Integer::from(&n - 1u32));

    // Plain reduction still agrees with division.
    let mut ring = ModRing::new(&n, RING);
    let mut expect = Integer::from(-2);
    ring.reduce(&mut expect);
    assert_eq!(Integer::from(&n - 2u32), expect);
}

#[test]
fn preliminary_trial_stage_works() {
    // Trial division finds a divisor of N = 2^11 - 1 = 2047 = 23*89.
    let n = lucas_lehmer::modulus(11);
    assert!(!matches!(
        trial::prechecks(&n, 10_000),
        primelib::primality::Step::Pass
    ));
}
