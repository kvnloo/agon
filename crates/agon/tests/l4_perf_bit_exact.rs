// SPDX-License-Identifier: AGPL-3.0-or-later
//! Exhaustive bit-exactness property tests for Q32.32 hot-path arithmetic & fast paths:
//! `Fixed64::add`, `Fixed64::sub`, `Fixed64::mul`, `Fixed64::div`, `Fixed64::recip_exact`,
//! `Fixed64::sqrt_q64_64`, and `Vec3Fixed::norm`.

use agon::{Fixed64, Vec3Fixed};

const ONE_RAW: i64 = 1_i64 << 32;

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn log_i64(&mut self) -> i64 {
        let shift = (self.next_u64() % 64) as u32;
        let mag = self.next_u64() >> shift;
        if self.next_u64() & 1 == 0 {
            mag as i64
        } else {
            mag.wrapping_neg() as i64
        }
    }

    fn log_u128(&mut self) -> u128 {
        let hi = self.next_u64() as u128;
        let lo = self.next_u64() as u128;
        let shift = (self.next_u64() % 128) as u32;
        ((hi << 64) | lo) >> shift
    }
}

fn clamp_i64(v: i128) -> i64 {
    v.clamp(i64::MIN as i128, i64::MAX as i128) as i64
}

fn ref_div(a: i64, b: i64) -> i64 {
    if b == 0 {
        return if a > 0 {
            i64::MAX
        } else if a < 0 {
            i64::MIN
        } else {
            0
        };
    }
    clamp_i64(((a as i128) << 32) / (b as i128))
}

fn ref_mul(a: i64, b: i64) -> i64 {
    let p = (a as i128) * (b as i128);
    let r = if p >= 0 {
        (p + (1_i128 << 31)) >> 32
    } else {
        (p - (1_i128 << 31)) >> 32
    };
    clamp_i64(r)
}

fn ref_sqrt(v: i128) -> i64 {
    if v <= 0 {
        0
    } else {
        (v as u128).isqrt().min(i64::MAX as u128) as i64
    }
}

fn edges() -> Vec<i64> {
    let mut e = vec![
        0,
        1,
        2,
        3,
        4,
        (1_i64 << 32) + 1,
        (1_i64 << 32) - 1,
        1_i64 << 32,
        i64::MAX,
        i64::MAX - 1,
        i64::MIN,
        i64::MIN + 1,
    ];
    for v in [1_i64, 2, 3, 4, (1_i64 << 32) + 1, (1_i64 << 32) - 1, 1_i64 << 32] {
        e.push(-v);
    }
    e
}

fn check_recip(x: i64) {
    let got = Fixed64(x).recip_exact().0;
    assert_eq!(got, Fixed64::ONE.div(Fixed64(x)).0, "div x={x}");
    assert_eq!(got, Fixed64::ONE.div_const(Fixed64(x)).0, "div_const x={x}");
    assert_eq!(got, ref_div(ONE_RAW, x), "ref x={x}");
}

fn check_div(a: i64, b: i64) {
    let got = Fixed64(a).div(Fixed64(b)).0;
    assert_eq!(got, Fixed64(a).div_const(Fixed64(b)).0, "div_const a={a} b={b}");
    assert_eq!(got, ref_div(a, b), "ref a={a} b={b}");
}

fn check_mul(a: i64, b: i64) {
    assert_eq!(Fixed64(a).mul(Fixed64(b)).0, ref_mul(a, b), "a={a} b={b}");
}

fn check_sqrt(v: i128) {
    assert_eq!(Fixed64::sqrt_q64_64(v).0, ref_sqrt(v), "v={v}");
}

#[test]
fn add_sub_cold_saturation_matches_saturating_primitives() {
    let e = edges();
    for &a in &e {
        for &b in &e {
            assert_eq!(Fixed64(a).add(Fixed64(b)).0, a.saturating_add(b), "add a={a} b={b}");
            assert_eq!(Fixed64(a).sub(Fixed64(b)).0, a.saturating_sub(b), "sub a={a} b={b}");
        }
    }
    let mut rng = SplitMix64(0xADD5_0B00_CAFE_0001);
    for _ in 0..1_000_000 {
        let a = rng.log_i64();
        let b = rng.log_i64();
        assert_eq!(Fixed64(a).add(Fixed64(b)).0, a.saturating_add(b));
        assert_eq!(Fixed64(a).sub(Fixed64(b)).0, a.saturating_sub(b));
    }
}

#[test]
fn recip_exact_matches_div_div_const_and_i128_reference() {
    assert_eq!(Fixed64(0).recip_exact().0, i64::MAX);
    assert_eq!(Fixed64(1).recip_exact().0, i64::MAX);
    assert_eq!(Fixed64(2).recip_exact().0, i64::MAX);
    assert_eq!(Fixed64(-1).recip_exact().0, i64::MIN);
    assert_eq!(Fixed64(-2).recip_exact().0, i64::MIN);

    for x in edges() {
        check_recip(x);
    }
    for k in 0..64_u32 {
        for d in -2_i128..=2 {
            let v = (1_i128 << k) + d;
            for s in [v, -v] {
                if let Ok(x) = i64::try_from(s) {
                    check_recip(x);
                }
            }
        }
    }
    for x in -(1_i64 << 17)..=(1_i64 << 17) {
        check_recip(x);
    }
    let mut rng = SplitMix64(0xA11C_E5ED_0000_0001);
    for _ in 0..1_000_000 {
        check_recip(rng.log_i64());
    }
}

#[test]
fn div_matches_div_const_including_wrapping_residual_and_fallback() {
    let mut rng = SplitMix64(0xD1B5_4A32_D192_ED03);

    for _ in 0..1_000_000 {
        let a = rng.log_i64();
        let b = rng.log_i64();
        check_div(a, b);
    }

    // Seed-overshoot cases where RN(ua*2^32 / ub) == q_exact + 1 (exercises div_dec_cold!)
    let ub = (1_i64 << 32) + 1;
    for _ in 0..300_000 {
        let j = 1 + (rng.next_u64() % ((1_u64 << 18) - 1)) as i64;
        let s = 1 + (rng.next_u64() % 1024) as i64;
        let ua = j * ub + s;
        let expected = j * (1_i64 << 32) + s - 1;
        assert_eq!(Fixed64(ua).div(Fixed64(ub)).0, expected, "j={j} s={s}");
        assert_eq!(Fixed64(-ua).div(Fixed64(ub)).0, -expected, "neg j={j} s={s}");
        check_div(ua, ub);
        check_div(ua, -ub);
    }

    // Near-integer quotients k*ub - 1, k*ub, k*ub + 1 with ub = c << 32
    for _ in 0..200_000 {
        let c = 1 + (rng.next_u64() % (1_u64 << 20)) as i64;
        let t = (rng.next_u64() % (1_u64 << 30)) as i64;
        let ub2 = c << 32;
        for d in -1_i64..=1 {
            let ua = (c * t + d).max(1);
            check_div(ua, ub2);
            check_div(-ua, ub2);
            check_div(ua, -ub2);
        }
    }

    // >= 2^53 fallback
    for _ in 0..50_000 {
        let a = (1_i64 << 53) + (rng.next_u64() % (1_u64 << 40)) as i64;
        let b = rng.log_i64();
        check_div(a, b);
        check_div(-a, b);
        check_div(b, a);
    }
    check_div(i64::MIN, 1);
    check_div(i64::MIN, -1);
    check_div(i64::MAX, 3);
    check_div(1, 0);
    check_div(-1, 0);
    check_div(0, 0);
}

#[test]
fn mul_matches_i128_reference_at_overflow_and_rounding_boundaries() {
    let e = edges();
    for &a in &e {
        for &b in &e {
            check_mul(a, b);
        }
    }
    for &a in &e {
        if a == 0 {
            continue;
        }
        for t in [1_i128 << 95, -(1_i128 << 95)] {
            let b0 = t / (a as i128);
            for d in -2_i128..=2 {
                if let Ok(b) = i64::try_from(b0 + d) {
                    check_mul(a, b);
                    check_mul(b, a);
                }
            }
        }
    }
    let bs = [
        ONE_RAW,
        -ONE_RAW,
        1_i64 << 31,
        (1_i64 << 31) + 1,
        (1_i64 << 31) - 1,
        -(1_i64 << 31),
        -((1_i64 << 31) + 1),
        -((1_i64 << 31) - 1),
    ];
    for a in -8_i64..=8 {
        for &b in &bs {
            check_mul(a, b);
            check_mul(b, a);
        }
    }
    let mut rng = SplitMix64(0x0DDB_1A5E_5BAD_5EED);
    for _ in 0..1_000_000 {
        let a = rng.log_i64();
        let b = rng.log_i64();
        check_mul(a, b);
    }
}

#[test]
fn sqrt_q64_64_and_vec3_norm_match_u128_isqrt_across_all_tiers() {
    for v in [-5_i128, i128::MIN, 0, 1, 2, 3, 4, 5, 8, 9, 15, 16, 17, i128::MAX] {
        check_sqrt(v);
    }
    // r^2 - 1, r^2, r^2 + 1 for all powers of 2 (covers isqrt_lt100 + isqrt_fix_cold + >= 2^100)
    for k in 0..64_u32 {
        for d in -2_i128..=2 {
            let r = (1_i128 << k) + d;
            if r <= 0 {
                continue;
            }
            let sq = r * r;
            for e in -1_i128..=1 {
                check_sqrt(sq + e);
            }
        }
    }
    // Explicit 2^100 and 2^104 tier boundaries
    for base in [1_i128 << 100, (1_i128 << 100) - 1, 1_i128 << 104, (1_i128 << 104) - 1] {
        for e in -2_i128..=2 {
            check_sqrt(base + e);
        }
    }
    let mut rng = SplitMix64(0x5EED_5EED_0123_4567);
    for _ in 0..1_000_000 {
        let v = (rng.log_u128() >> 1) as i128;
        check_sqrt(v);
    }

    // Vec3Fixed::norm fast path (< 2^100) and overflow saturation (>= 2^100, including i64::MIN)
    let extreme_vecs = [
        Vec3Fixed::ZERO,
        Vec3Fixed::UNIT_Y,
        Vec3Fixed::new(Fixed64(i64::MIN), Fixed64(i64::MIN), Fixed64(i64::MIN)),
        Vec3Fixed::new(Fixed64(i64::MAX), Fixed64(i64::MAX), Fixed64(i64::MAX)),
        Vec3Fixed::new(Fixed64(1_i64 << 49), Fixed64(1_i64 << 49), Fixed64(1_i64 << 49)),
        Vec3Fixed::new(Fixed64((1_i64 << 50) - 1), Fixed64(0), Fixed64(0)),
        Vec3Fixed::new(Fixed64(1_i64 << 50), Fixed64(0), Fixed64(0)),
    ];
    for v in extreme_vecs {
        assert_eq!(v.norm().0, ref_sqrt(v.norm_sq_q64_64()), "vec={v:?}");
    }
    for _ in 0..200_000 {
        let v = Vec3Fixed::new(
            Fixed64(rng.log_i64()),
            Fixed64(rng.log_i64()),
            Fixed64(rng.log_i64()),
        );
        assert_eq!(v.norm().0, ref_sqrt(v.norm_sq_q64_64()));
    }
}
