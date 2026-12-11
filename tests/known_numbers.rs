use primelib::arith::{small_primes, ModRing, PowMethod, ReductionMode, RingConfig};
use primelib::input::parse_expression;
use primelib::primality::bpsw::{self, BpswConfig};
use primelib::primality::lucas::{self, LucasKind, LucasResult, ParamMethod, ParamSearch};
use primelib::primality::miller_rabin::{self, MillerRabin, MrConfig};
use rug::Integer;

const RING: RingConfig = RingConfig {
    reduction: ReductionMode::Auto,
    pow: PowMethod::Window,
};

fn num(s: &str) -> Integer {
    parse_expression(s).unwrap()
}

fn bpsw_cfg(lucas: LucasKind, params: ParamMethod, strengthen: bool) -> BpswConfig {
    BpswConfig {
        mr_base: Integer::from(2),
        lucas,
        params,
        strengthen,
        extra_rounds: 0,
        seed: 1,
        threads: 1,
        trial_limit: 0,
        ring: RING,
    }
}

fn mr_cfg() -> MrConfig {
    MrConfig {
        explicit_bases: vec![],
        prime_bases: 0,
        rounds: None,
        auto_deterministic: true,
        seed: 7,
        threads: 1,
        trial_limit: 0,
        ring: RING,
    }
}

fn all_bpsw_configs() -> Vec<BpswConfig> {
    let mut v = Vec::new();
    for kind in [LucasKind::Standard, LucasKind::Strong, LucasKind::ExtraStrong] {
        for params in [ParamMethod::Selfridge, ParamMethod::SelfridgeStar] {
            for s in [false, true] {
                v.push(bpsw_cfg(kind, params, s));
            }
        }
    }
    v
}

#[test]
fn agrees_with_sieve_below_100k() {
    let primes = small_primes(100_000);
    let mut is_prime = vec![false; 100_001];
    primes.iter().for_each(|&p| is_prime[p as usize] = true);
    let cfgs = all_bpsw_configs();
    for k in 0..=100_000u32 {
        let n = Integer::from(k);
        assert_eq!(
            miller_rabin::check(&n, &mr_cfg(), None).verdict.is_prime_like(),
            is_prime[k as usize],
            "MR {k}"
        );
        for cfg in &cfgs {
            assert_eq!(
                bpsw::check(&n, cfg, None).verdict.is_prime_like(),
                is_prime[k as usize],
                "BPSW {k} {:?}",
                cfg.lucas
            );
        }
    }
}

#[test]
fn strong_pseudoprimes_base_2_rejected_by_lucas_stage() {
    for k in [2047u32, 3277, 4033, 4681, 8321, 15841, 29341, 42799, 49141, 52633] {
        let mut mr = MillerRabin::new(ModRing::new(&Integer::from(k), RING));
        assert!(mr.passes(&Integer::from(2)), "{k} should be spsp(2)");
        for cfg in all_bpsw_configs() {
            assert!(
                !bpsw::check(&Integer::from(k), &cfg, None).verdict.is_prime_like(),
                "{k}"
            );
        }
    }
}

fn lucas_passes(n: u32, kind: LucasKind) -> bool {
    let n = Integer::from(n);
    let lp = match if kind == LucasKind::ExtraStrong {
        lucas::baillie(&n)
    } else {
        lucas::selfridge(&n, false)
    } {
        ParamSearch::Found(lp) => lp,
        _ => return false,
    };
    lucas::test(&mut ModRing::new(&n, RING), lp, kind, false) == LucasResult::Pass
}

#[test]
fn lucas_pseudoprimes_pass_lucas_but_fail_bpsw() {
    let cases = [
        (
            LucasKind::Standard,
            &[323u32, 377, 1159, 1829, 3827, 5459, 5777, 9071][..],
        ),
        (
            LucasKind::Strong,
            &[5459, 5777, 10877, 16109, 18971, 22499, 24569, 25199][..],
        ),
        (
            LucasKind::ExtraStrong,
            &[989, 3239, 5777, 10877, 27971, 29681, 30739, 31631][..],
        ),
    ];
    for (kind, list) in cases {
        for &k in list {
            assert!(lucas_passes(k, kind), "{k} is a Lucas pseudoprime ({kind:?})");
            assert!(!bpsw::check(
                &Integer::from(k),
                &bpsw_cfg(kind, ParamMethod::Selfridge, false),
                None
            )
            .verdict
            .is_prime_like());
        }
    }
}

#[test]
fn mersenne_and_fermat_forms() {
    let primes = ["2^521-1", "2^607-1", "2^1279-1", "2^2203-1", "2^16+1"];
    let composites = ["2^523-1", "2^1277-1", "2^512+1", "2^1024+1", "2^2048+1"];
    for reduction in [
        ReductionMode::Auto,
        ReductionMode::Barrett,
        ReductionMode::Division,
    ] {
        for pow in [PowMethod::Window, PowMethod::Gmp] {
            let ring = RingConfig { reduction, pow };
            for kind in [LucasKind::Strong, LucasKind::ExtraStrong] {
                let cfg = BpswConfig {
                    ring,
                    ..bpsw_cfg(kind, ParamMethod::Selfridge, true)
                };
                for p in primes {
                    assert!(bpsw::check(&num(p), &cfg, None).verdict.is_prime_like(), "{p}");
                }
                for c in composites {
                    assert!(!bpsw::check(&num(c), &cfg, None).verdict.is_prime_like(), "{c}");
                }
            }
        }
    }
}

#[test]
fn arnault_number_fools_prime_bases_but_not_bpsw() {
    // Arnault's 397-digit number: strong pseudoprime to every prime base below 307.
    let n = num("2887148238050771212671429597130393991977609459279722700926516024197432303799152733116328983144639225941977803110929349655578418949441740933805615113979999421542416933972905423711002751042080134966731755152859226962916775325475044445856101949404200039904432116776619949629539250452698719329070373564032273701278453899126120309244841494728976885406024976768122077071687938121709811322297802059565867");
    let cfg = MrConfig {
        prime_bases: 60,
        ..mr_cfg()
    };
    assert!(miller_rabin::check(&n, &cfg, None).verdict.is_prime_like());
    assert!(!bpsw::check(
        &n,
        &bpsw_cfg(LucasKind::Strong, ParamMethod::Selfridge, false),
        None
    )
    .verdict
    .is_prime_like());
}

#[test]
fn special_reduction_matches_generic() {
    for e in ["2^300-1", "2^300+1", "2^1001-1", "2^1001+1"] {
        let n = num(e);
        let mut special = ModRing::new(&n, RING);
        let mut generic = ModRing::new(
            &n,
            RingConfig {
                reduction: ReductionMode::Division,
                pow: PowMethod::Gmp,
            },
        );
        assert_ne!(special.reduction(), generic.reduction());
        for x in ["3^1000", "-(7^777)", "2^600", "-(2^299)", "0", "1", e] {
            let (mut a, mut b) = (num(x), num(x));
            special.reduce(&mut a);
            generic.reduce(&mut b);
            assert_eq!(a, b, "{x} mod {e}");
        }
        let (b, x) = (num("123456789"), num("2^700+12345"));
        assert_eq!(special.pow(&b, &x), generic.pow(&b, &x));
    }
}

#[test]
fn expressions() {
    assert_eq!(num("2^10 - 1"), 1023);
    assert_eq!(num("3*2**4+1"), 49);
    assert_eq!(num("2^3^2"), 512);
    assert_eq!(num("0xff_ff + 0b11"), 65538);
    assert_eq!(num("(1+2)*(3+4)"), 21);
    assert!(parse_expression("2^").is_err());
    assert!(parse_expression("12 34").is_err());
}
