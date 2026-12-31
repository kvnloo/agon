//! Zero-allocation deterministic Q32.32 fixed-point math and FNV-1a 64-bit state hashing.
//!
//! All simulation state in `sports-kernel` is stored in Q32.32 (`Fixed64`) or exact integers
//! so that ARM64 iOS, ARM64 Android, x86_64, and WASM targets produce bit-for-bit identical
//! physics trajectories and GGPO rollback hashes without libm or FMA divergence.

use core::ops::{Add, AddAssign, Div, DivAssign, Mul, MulAssign, Neg, Sub, SubAssign};

/// Signed Q32.32 fixed-point scalar (`1.0 == 1i64 << 32`).
#[repr(transparent)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct Fixed64(pub i64);

impl Fixed64 {
    pub const FRAC_BITS: u32 = 32;
    pub const ONE_RAW: i64 = 1_i64 << 32;

    pub const ZERO: Self = Self(0);
    pub const ONE: Self = Self(Self::ONE_RAW);
    pub const NEG_ONE: Self = Self(-Self::ONE_RAW);
    pub const HALF: Self = Self(Self::ONE_RAW >> 1);
    pub const TWO: Self = Self(Self::ONE_RAW << 1);
    pub const THREE: Self = Self(3_i64 << 32);
    pub const FOUR: Self = Self(4_i64 << 32);
    pub const SIX: Self = Self(6_i64 << 32);
    pub const MIN: Self = Self(i64::MIN);
    pub const MAX: Self = Self(i64::MAX);

    /// `pi` in Q32.32 (`round(3.14159265358979323846 * 2^32)`).
    pub const PI: Self = Self(13_493_037_705);
    /// `pi / 2` in Q32.32.
    pub const HALF_PI: Self = Self(6_746_518_852);
    /// `pi / 4` in Q32.32.
    pub const QUARTER_PI: Self = Self(3_373_259_426);
    /// `2 * pi` in Q32.32.
    pub const TAU: Self = Self(26_986_075_409);

    /// Small numerical floor (`~1e-6` in Q32.32).
    pub const EPSILON: Self = Self(4_295);

    /// Standard sea-level gravity `9.80665 m/s^2` in Q32.32.
    pub const GRAVITY: Self = Self(crate::sports::generated::STANDARD_GRAVITY_Q32);

    /// Construct from raw Q32.32 backing integer.
    #[inline(always)]
    pub const fn from_raw(raw: i64) -> Self {
        Self(raw)
    }

    /// Return raw Q32.32 backing integer.
    #[inline(always)]
    pub const fn raw(self) -> i64 {
        self.0
    }

    /// Construct from an integer value (saturating on extreme overflow).
    #[inline(always)]
    pub const fn from_int(v: i64) -> Self {
        Self(v.saturating_mul(Self::ONE_RAW))
    }

    /// Construct from rational `num / den` with 128-bit precision.
    #[inline(always)]
    pub const fn from_ratio(num: i64, den: i64) -> Self {
        if den == 0 {
            return Self::ZERO;
        }
        let scaled = ((num as i128) << Self::FRAC_BITS) / (den as i128);
        Self(clamp_i128_to_i64(scaled))
    }

    /// Quantize an `f64` into Q32.32 deterministically (guards NaN/Inf).
    #[inline(always)]
    pub fn from_f64(v: f64) -> Self {
        if !v.is_finite() {
            return Self::ZERO;
        }
        let scaled = v * 4_294_967_296.0_f64;
        if scaled >= (i64::MAX as f64) {
            Self::MAX
        } else if scaled <= (i64::MIN as f64) {
            Self::MIN
        } else {
            Self(scaled.round() as i64)
        }
    }

    /// Convert Q32.32 back to `f64` for presentation/FFI readback.
    #[inline(always)]
    pub const fn to_f64(self) -> f64 {
        (self.0 as f64) / 4_294_967_296.0_f64
    }

    /// Truncate toward zero to an integer `i64`.
    #[inline(always)]
    pub const fn to_int(self) -> i64 {
        self.0 / Self::ONE_RAW
    }

    /// Floor to integer `i64`.
    #[inline(always)]
    pub const fn floor_int(self) -> i64 {
        self.0 >> Self::FRAC_BITS
    }

    /// Saturating fixed-point addition (off-path cold saturation keeps `adds` 1-cycle on hot path).
    #[inline(always)]
    pub const fn add(self, rhs: Self) -> Self {
        let (res, ovf) = self.0.overflowing_add(rhs.0);
        if ovf {
            add_sub_sat_cold(res)
        } else {
            Self(res)
        }
    }

    /// Saturating fixed-point subtraction (off-path cold saturation keeps `subs` 1-cycle on hot path).
    #[inline(always)]
    pub const fn sub(self, rhs: Self) -> Self {
        let (res, ovf) = self.0.overflowing_sub(rhs.0);
        if ovf {
            add_sub_sat_cold(res)
        } else {
            Self(res)
        }
    }

    /// Fixed-point Q32.32 multiplication via rounded 128-bit intermediate.
    ///
    /// Bit-identical for all `2^128` pairs; uses single-instruction `i32` sign-extension check on
    /// `hi_sum` with cold out-of-line saturation so `extr` feeds dependent ops with zero `csel` latency.
    #[inline(always)]
    pub const fn mul(self, rhs: Self) -> Self {
        let prod = (self.0 as i128) * (rhs.0 as i128);
        let sign = prod >> 127; // 0 if prod >= 0, -1 if prod < 0
        let bias = (sign << Self::FRAC_BITS) | (1_i128 << 31);
        let rounded_sum = prod + bias;
        let hi_sum = (rounded_sum >> 64) as i64;
        if (hi_sum as i32 as i64) != hi_sum {
            return mul_sat_cold(hi_sum);
        }
        Self((rounded_sum >> Self::FRAC_BITS) as i64)
    }

    /// Fixed-point Q32.32 division via exact hardware-seeded integer quotient verification.
    ///
    /// Uses an `f64` reciprocal seed followed by exact `u64 * u64 -> u128` bracket verification
    /// (`q * d <= num < (q + 1) * d`) so the result is **bit-for-bit identical** to
    /// `((self.0 as i128) << 32) / (rhs.0 as i128)` on every architecture while eliminating
    /// software `__divti3` and `__fixunsdfti` libcalls on the hot path.
    #[inline(always)]
    pub fn div(self, rhs: Self) -> Self {
        if rhs.0 == 0 {
            return if self.0 > 0 {
                Self::MAX
            } else if self.0 < 0 {
                Self::MIN
            } else {
                Self::ZERO
            };
        }
        let neg = (self.0 ^ rhs.0) < 0;
        let ua = self.0.unsigned_abs();
        let ub = rhs.0.unsigned_abs();

        // Fast 64-bit hardware UDIV path when `ua < 2^32` (`|self| < 1.0`)
        if ua < (1_u64 << 32) {
            let q = (ua << 32) / ub;
            return Self(signed_clamp_u64(q, neg));
        }

        // Fast hardware FDIV-seeded path with exact 64-bit wrapping residual (zero umulh, zero loops!).
        // When ua, ub < 2^53, both f64 casts and * 2^32 are exact, so IEEE-754 monotonicity guarantees
        // q = floor(RN(ua*2^32 / ub)) is strictly in {q_exact, q_exact + 1} for est_f < 2^50.
        // Thus (ua*2^32 - q*ub) lies in [-ub, ub) with |rem| < 2^53 < 2^63, recoverable in 64 bits.
        if (ua | ub) < (1_u64 << 53) {
            let est_f = (ua as f64) * 4_294_967_296.0_f64 / (ub as f64);
            if est_f < 1_125_899_906_842_624.0_f64 {
                let q = est_f as u64;
                let rem = (ua << 32).wrapping_sub(q.wrapping_mul(ub)) as i64;
                if rem < 0 {
                    return div_dec_cold(q, neg);
                }
                let qi = q as i64;
                return Self(if neg { -qi } else { qi });
            }
        }

        div_u128_cold(self, rhs, ua, ub, neg)
    }

    /// Bit-exact Q32.32 reciprocal: identical to `Fixed64::ONE.div(self)` for all `2^64` inputs.
    ///
    /// Uses a single 64-bit hardware `UDIV` of `u64::MAX` plus `is_power_of_two()` carry (`2^64`
    /// divides `ub` iff `ub` is a power of two). Zero `u128`, zero `f64`, zero `MSUB`.
    #[inline(always)]
    pub const fn recip_exact(self) -> Self {
        let ub = self.0.unsigned_abs();
        if ub <= 2 {
            return if self.0 < 0 { Self::MIN } else { Self::MAX };
        }
        let q = (u64::MAX / ub) + (ub.is_power_of_two() as u64);
        let qi = q as i64;
        Self(if self.0 < 0 { -qi } else { qi })
    }

    /// Bit-exact Q32.32 multiplication by `Fixed64::TWO` without a 128-bit multiply.
    ///
    /// Matches `self.mul(Fixed64::TWO)` across all `2^64` values of `i64` (including the
    /// negative half-away-from-zero shift bias where `(-1 * 2.0) == -3` ULPs).
    #[inline(always)]
    pub const fn mul_two(self) -> Self {
        let doubled = self.0.saturating_add(self.0);
        let neg_bias = self.0 >> 63; // 0 if >= 0, -1 if < 0
        Self(doubled.saturating_add(neg_bias))
    }

    /// Const-compatible reference 128-bit Q32.32 division.
    #[inline(always)]
    pub const fn div_const(self, rhs: Self) -> Self {
        if rhs.0 == 0 {
            return if self.0 > 0 {
                Self::MAX
            } else if self.0 < 0 {
                Self::MIN
            } else {
                Self::ZERO
            };
        }
        let num = (self.0 as i128) << Self::FRAC_BITS;
        let q = num / (rhs.0 as i128);
        Self(clamp_i128_to_i64(q))
    }

    /// Multiply by an integer scalar without intermediate shift loss.
    #[inline(always)]
    pub const fn mul_int(self, k: i64) -> Self {
        Self(clamp_i128_to_i64((self.0 as i128) * (k as i128)))
    }

    /// Divide by an integer scalar (zero-safe).
    #[inline(always)]
    pub const fn div_int(self, k: i64) -> Self {
        if k == 0 {
            return Self::ZERO;
        }
        Self(self.0 / k)
    }

    /// Exact integer square root of a Q32.32 value (`<= 0` returns `0`).
    #[inline(always)]
    pub fn sqrt(self) -> Self {
        if self.0 <= 0 {
            return Self::ZERO;
        }
        let shifted = (self.0 as u128) << Self::FRAC_BITS;
        Self(fast_isqrt_u128(shifted) as i64)
    }

    /// Square root of a non-negative Q64.64 (`i128`) value into Q32.32 (`Fixed64`).
    ///
    /// Preserves full 32-bit fractional precision for squared norms of millimeter-scale vectors,
    /// using a hardware `FSQRT`/`SQRTSD` seed followed by exact integer bracket verification
    /// (`r^2 <= n < (r + 1)^2`) so results are **bit-for-bit identical** to `u128::isqrt()`.
    #[inline(always)]
    pub fn sqrt_q64_64(val_q64_64: i128) -> Self {
        let u = val_q64_64 as u128;
        if (u >> 100) == 0 {
            return Self(isqrt_lt100(u) as i64);
        }
        if val_q64_64 <= 0 {
            return Self::ZERO;
        }
        let root = fast_isqrt_u128(u);
        Self(root.min(i64::MAX as u64) as i64)
    }

    /// Absolute value (saturates `i64::MIN`).
    #[inline(always)]
    pub const fn abs(self) -> Self {
        Self(self.0.saturating_abs())
    }

    /// Negate (saturates `i64::MIN`).
    #[inline(always)]
    pub const fn neg(self) -> Self {
        Self(self.0.saturating_neg())
    }

    /// Clamp value to `[min_v, max_v]`.
    #[inline(always)]
    pub const fn clamp(self, min_v: Self, max_v: Self) -> Self {
        if self.0 < min_v.0 {
            min_v
        } else if self.0 > max_v.0 {
            max_v
        } else {
            self
        }
    }

    /// Minimum of two values.
    #[inline(always)]
    pub const fn min(self, rhs: Self) -> Self {
        if self.0 < rhs.0 { self } else { rhs }
    }

    /// Maximum of two values.
    #[inline(always)]
    pub const fn max(self, rhs: Self) -> Self {
        if self.0 > rhs.0 { self } else { rhs }
    }

    /// Linear interpolation `self + (other - self) * t`.
    #[inline(always)]
    pub const fn lerp(self, other: Self, t: Self) -> Self {
        self.add(other.sub(self).mul(t))
    }

    /// Deterministic fixed-point sine (`sin(self)` radians) using quadrant reduction + 10th-degree Taylor series on `[-pi/4, pi/4]`.
    #[inline]
    pub fn sin(self) -> Self {
        let (q, r) = self.reduce_quadrant();
        match q {
            0 => sin_core(r),
            1 => cos_core(r),
            2 => sin_core(r).neg(),
            _ => cos_core(r).neg(),
        }
    }

    /// Deterministic fixed-point cosine (`cos(self)` radians).
    #[inline]
    pub fn cos(self) -> Self {
        let (q, r) = self.reduce_quadrant();
        match q {
            0 => cos_core(r),
            1 => sin_core(r).neg(),
            2 => cos_core(r).neg(),
            _ => sin_core(r),
        }
    }

    /// Reduce radians to `(quadrant_0_to_3, signed_offset_in_neg_pi4_to_pos_pi4)`.
    /// Uses native 64-bit integer remainder/division (zero 128-bit `__divti3` libcalls).
    #[inline(always)]
    fn reduce_quadrant(self) -> (u8, Self) {
        let tau = Self::TAU.0;
        let half_pi = Self::HALF_PI.0;
        let quarter_pi = Self::QUARTER_PI.0;
        let mut x = self.0 % tau;
        if x < 0 {
            x += tau;
        }
        // Nearest quadrant: 0 <= x < TAU (~2.7e10), so x + QUARTER_PI fits cleanly in i64
        // and q_raw is strictly in 0..=4.
        let q_raw = (x + quarter_pi) / half_pi;
        let r = x - q_raw * half_pi;
        ((q_raw & 3) as u8, Self(r))
    }
}

/// Core sine series for `|x| <= pi/4`: `x - x^3/6 + x^5/120 - x^7/5040 + x^9/362880`.
#[inline]
fn sin_core(x: Fixed64) -> Fixed64 {
    let x2 = x.mul(x);
    let c9 = Fixed64::from_raw(11_836); // 1 / 362880
    let c7 = Fixed64::from_raw(-852_176); // -1 / 5040
    let c5 = Fixed64::from_raw(35_791_394); // 1 / 120
    let c3 = Fixed64::from_raw(-715_827_883); // -1 / 6
    let poly = c9.mul(x2).add(c7).mul(x2).add(c5).mul(x2).add(c3).mul(x2).add(Fixed64::ONE);
    x.mul(poly)
}

/// Core cosine series for `|x| <= pi/4`: `1 - x^2/2 + x^4/24 - x^6/720 + x^8/40320`.
#[inline]
fn cos_core(x: Fixed64) -> Fixed64 {
    let x2 = x.mul(x);
    let c8 = Fixed64::from_raw(106_522); // 1 / 40320
    let c6 = Fixed64::from_raw(-5_965_232); // -1 / 720
    let c4 = Fixed64::from_raw(178_956_971); // 1 / 24
    let c2 = Fixed64::from_raw(-2_147_483_648); // -1 / 2
    c8.mul(x2).add(c6).mul(x2).add(c4).mul(x2).add(c2).mul(x2).add(Fixed64::ONE)
}

#[cold]
#[inline(never)]
const fn add_sub_sat_cold(wrapped: i64) -> Fixed64 {
    Fixed64((wrapped >> 63) ^ i64::MIN)
}

#[cold]
#[inline(never)]
const fn mul_sat_cold(hi_sum: i64) -> Fixed64 {
    Fixed64(i64::MAX ^ (hi_sum >> 63))
}

#[cold]
#[inline(never)]
const fn div_dec_cold(q: u64, neg: bool) -> Fixed64 {
    let qi = (q - 1) as i64;
    Fixed64(if neg { -qi } else { qi })
}

#[cold]
#[inline(never)]
fn div_u128_cold(a: Fixed64, b: Fixed64, ua: u64, ub: u64, neg: bool) -> Fixed64 {
    let est_f = (ua as f64) * 4_294_967_296.0_f64 / (ub as f64);
    if est_f < 1_125_899_906_842_624.0_f64 {
        let num = (ua as u128) << 32;
        let d = ub as u128;
        let mut q = est_f as u64;
        let mut prod = (q as u128) * d;
        if prod > num {
            loop {
                q -= 1;
                prod -= d;
                if prod <= num {
                    break;
                }
            }
        } else {
            while num - prod >= d {
                q += 1;
                prod += d;
            }
        }
        let qi = q as i64;
        return Fixed64(if neg { -qi } else { qi });
    }
    a.div_const(b)
}

#[cold]
#[inline(never)]
fn isqrt_fix_cold(n: u128, r0: u64) -> u64 {
    let sq = (r0 as u128) * (r0 as u128);
    if sq > n { r0 - 1 } else { r0 + 1 }
}

/// Fast exact `floor(sqrt(n))` for `n < 2^100` using a single 64-bit wrapping residual check
/// (`lo - r^2` exact in `i64` since `|n - r^2| < 2^52`), zero `umulh`, zero inline loops.
#[inline(always)]
pub(crate) fn isqrt_lt100(n: u128) -> u64 {
    let lo = n as u64;
    let hi = (n >> 64) as u64;
    let nf = (hi as f64) * 18_446_744_073_709_551_616.0_f64 + (lo as f64);
    let r = nf.sqrt() as u64;
    let d = lo.wrapping_sub(r.wrapping_mul(r));
    if d > (r << 1) {
        return isqrt_fix_cold(n, r);
    }
    r
}

#[cold]
#[inline(never)]
fn isqrt_u128_cold(n: u128) -> u64 {
    n.isqrt() as u64
}

/// Hardware-seeded exact `floor(sqrt(n))` for `u128` returning exact `u64`.
///
/// For `n < 2^104` (covering vectors up to `|v| < 2^20 m/s` in Q64.64), converts `n` to `f64`
/// via two native `u64 -> f64` ops (zero `__floatuntidf` libcall), seeds with a single hardware
/// `FSQRT`/`SQRTSD` into `u64` (zero `__fixunsdfti` libcall), and enforces the unique bracket
/// `r^2 <= n < (r + 1)^2` using one widening `u64 * u64 -> u128` plus incremental `2r ± 1` steps —
/// guaranteeing bit-for-bit identity with `u128::isqrt()` across all CPUs.
#[inline(always)]
pub(crate) fn fast_isqrt_u128(n: u128) -> u64 {
    if n == 0 {
        return 0;
    }
    let hi = (n >> 64) as u64;
    if hi < (1_u64 << 40) {
        let lo = n as u64;
        let nf = (hi as f64) * 18_446_744_073_709_551_616.0_f64 + (lo as f64);
        let mut r = nf.sqrt() as u64;
        let mut sq = (r as u128) * (r as u128);
        if sq > n {
            loop {
                sq -= ((r as u128) << 1) - 1;
                r -= 1;
                if sq <= n {
                    break;
                }
            }
        } else {
            loop {
                let next_delta = ((r as u128) << 1) + 1;
                if n - sq >= next_delta {
                    sq += next_delta;
                    r += 1;
                } else {
                    break;
                }
            }
        }
        return r;
    }
    isqrt_u128_cold(n)
}

#[inline(always)]
const fn signed_clamp_u64(q: u64, neg: bool) -> i64 {
    if neg {
        if q >= (1_u64 << 63) {
            i64::MIN
        } else {
            -(q as i64)
        }
    } else if q > (i64::MAX as u64) {
        i64::MAX
    } else {
        q as i64
    }
}

#[inline(always)]
const fn clamp_i128_to_i64(v: i128) -> i64 {
    if v > (i64::MAX as i128) {
        i64::MAX
    } else if v < (i64::MIN as i128) {
        i64::MIN
    } else {
        v as i64
    }
}

impl Add for Fixed64 {
    type Output = Self;
    #[inline(always)]
    fn add(self, rhs: Self) -> Self {
        Fixed64::add(self, rhs)
    }
}

impl Sub for Fixed64 {
    type Output = Self;
    #[inline(always)]
    fn sub(self, rhs: Self) -> Self {
        Fixed64::sub(self, rhs)
    }
}

impl Mul for Fixed64 {
    type Output = Self;
    #[inline(always)]
    fn mul(self, rhs: Self) -> Self {
        Fixed64::mul(self, rhs)
    }
}

impl Div for Fixed64 {
    type Output = Self;
    #[inline(always)]
    fn div(self, rhs: Self) -> Self {
        Fixed64::div(self, rhs)
    }
}

impl Neg for Fixed64 {
    type Output = Self;
    #[inline(always)]
    fn neg(self) -> Self {
        Fixed64::neg(self)
    }
}

impl AddAssign for Fixed64 {
    #[inline(always)]
    fn add_assign(&mut self, rhs: Self) {
        *self = self.add(rhs);
    }
}

impl SubAssign for Fixed64 {
    #[inline(always)]
    fn sub_assign(&mut self, rhs: Self) {
        *self = self.sub(rhs);
    }
}

impl MulAssign for Fixed64 {
    #[inline(always)]
    fn mul_assign(&mut self, rhs: Self) {
        *self = self.mul(rhs);
    }
}

impl DivAssign for Fixed64 {
    #[inline(always)]
    fn div_assign(&mut self, rhs: Self) {
        *self = self.div(rhs);
    }
}

/// Deterministic 3D vector in Q32.32 fixed-point coordinates (`#[repr(C)]` FFI-ready).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Hash)]
pub struct Vec3Fixed {
    pub x: Fixed64,
    pub y: Fixed64,
    pub z: Fixed64,
}

impl Vec3Fixed {
    pub const ZERO: Self = Self {
        x: Fixed64::ZERO,
        y: Fixed64::ZERO,
        z: Fixed64::ZERO,
    };

    pub const UNIT_X: Self = Self {
        x: Fixed64::ONE,
        y: Fixed64::ZERO,
        z: Fixed64::ZERO,
    };

    pub const UNIT_Y: Self = Self {
        x: Fixed64::ZERO,
        y: Fixed64::ONE,
        z: Fixed64::ZERO,
    };

    pub const UNIT_Z: Self = Self {
        x: Fixed64::ZERO,
        y: Fixed64::ZERO,
        z: Fixed64::ONE,
    };

    #[inline(always)]
    pub const fn new(x: Fixed64, y: Fixed64, z: Fixed64) -> Self {
        Self { x, y, z }
    }

    #[inline(always)]
    pub fn from_f64(x: f64, y: f64, z: f64) -> Self {
        Self {
            x: Fixed64::from_f64(x),
            y: Fixed64::from_f64(y),
            z: Fixed64::from_f64(z),
        }
    }

    #[inline(always)]
    pub const fn to_f64_array(self) -> [f64; 3] {
        [self.x.to_f64(), self.y.to_f64(), self.z.to_f64()]
    }

    #[inline(always)]
    pub const fn add(self, rhs: Self) -> Self {
        Self {
            x: self.x.add(rhs.x),
            y: self.y.add(rhs.y),
            z: self.z.add(rhs.z),
        }
    }

    #[inline(always)]
    pub const fn sub(self, rhs: Self) -> Self {
        Self {
            x: self.x.sub(rhs.x),
            y: self.y.sub(rhs.y),
            z: self.z.sub(rhs.z),
        }
    }

    #[inline(always)]
    pub const fn scale(self, s: Fixed64) -> Self {
        Self {
            x: self.x.mul(s),
            y: self.y.mul(s),
            z: self.z.mul(s),
        }
    }

    #[inline(always)]
    pub fn div_scalar(self, s: Fixed64) -> Self {
        let inv = s.recip_exact();
        self.scale(inv)
    }

    /// Exact Q64.64 dot product (`i128`) before scaling, eliminating underflow on small vectors.
    #[inline(always)]
    pub const fn dot_q64_64(self, rhs: Self) -> i128 {
        let px = (self.x.0 as i128) * (rhs.x.0 as i128);
        let py = (self.y.0 as i128) * (rhs.y.0 as i128);
        let pz = (self.z.0 as i128) * (rhs.z.0 as i128);
        px.saturating_add(py).saturating_add(pz)
    }

    #[inline(always)]
    pub const fn dot(self, rhs: Self) -> Fixed64 {
        let sum = self.dot_q64_64(rhs);
        let rounded = if sum >= 0 {
            (sum + (1_i128 << 31)) >> 32
        } else {
            (sum - (1_i128 << 31)) >> 32
        };
        Fixed64(clamp_i128_to_i64(rounded))
    }

    #[inline(always)]
    pub const fn cross(self, rhs: Self) -> Self {
        Self {
            x: self.y.mul(rhs.z).sub(self.z.mul(rhs.y)),
            y: self.z.mul(rhs.x).sub(self.x.mul(rhs.z)),
            z: self.x.mul(rhs.y).sub(self.y.mul(rhs.x)),
        }
    }

    /// Squared Euclidean norm in Q64.64 (`i128`).
    /// Each squared term lies in `[0, 2^126]`, so `px + py <= 2^127` never overflows `u128`,
    /// saving a signed 128-bit saturation branch compared to general `dot_q64_64`.
    #[inline(always)]
    pub const fn norm_sq_q64_64(self) -> i128 {
        let px = ((self.x.0 as i128) * (self.x.0 as i128)) as u128;
        let py = ((self.y.0 as i128) * (self.y.0 as i128)) as u128;
        let pz = ((self.z.0 as i128) * (self.z.0 as i128)) as u128;
        let total = (px + py).saturating_add(pz);
        if total > (i128::MAX as u128) {
            i128::MAX
        } else {
            total as i128
        }
    }

    /// Bit-exact `self.scale(Fixed64::TWO)` without 128-bit multiplication.
    #[inline(always)]
    pub const fn scale_two(self) -> Self {
        Self {
            x: self.x.mul_two(),
            y: self.y.mul_two(),
            z: self.z.mul_two(),
        }
    }

    #[inline(always)]
    pub const fn norm_sq(self) -> Fixed64 {
        self.dot(self)
    }

    #[inline(always)]
    pub fn norm(self) -> Fixed64 {
        let px = ((self.x.0 as i128) * (self.x.0 as i128)) as u128;
        let py = ((self.y.0 as i128) * (self.y.0 as i128)) as u128;
        let pz = ((self.z.0 as i128) * (self.z.0 as i128)) as u128;
        let n = px + py + pz;
        if (n >> 100) == 0 {
            return Fixed64(isqrt_lt100(n) as i64);
        }
        Fixed64::sqrt_q64_64(self.norm_sq_q64_64())
    }

    #[inline(always)]
    pub fn distance(self, rhs: Self) -> Fixed64 {
        self.sub(rhs).norm()
    }

    #[inline(always)]
    pub fn normalized(self) -> Self {
        let n = self.norm();
        if n.0 <= 0 {
            return Self::ZERO;
        }
        self.div_scalar(n)
    }

    #[inline(always)]
    pub const fn lerp(self, other: Self, t: Fixed64) -> Self {
        Self {
            x: self.x.lerp(other.x, t),
            y: self.y.lerp(other.y, t),
            z: self.z.lerp(other.z, t),
        }
    }
}

impl Add for Vec3Fixed {
    type Output = Self;
    #[inline(always)]
    fn add(self, rhs: Self) -> Self {
        Vec3Fixed::add(self, rhs)
    }
}

impl Sub for Vec3Fixed {
    type Output = Self;
    #[inline(always)]
    fn sub(self, rhs: Self) -> Self {
        Vec3Fixed::sub(self, rhs)
    }
}

impl Neg for Vec3Fixed {
    type Output = Self;
    #[inline(always)]
    fn neg(self) -> Self {
        Self {
            x: -self.x,
            y: -self.y,
            z: -self.z,
        }
    }
}

/// Deterministic 64-bit FNV-1a streaming hasher for cross-architecture replay verification.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Fnv1a64 {
    state: u64,
}

impl Fnv1a64 {
    pub const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    pub const PRIME: u64 = 0x0100_0000_01b3;

    #[inline(always)]
    pub const fn new() -> Self {
        Self {
            state: Self::OFFSET_BASIS,
        }
    }

    #[inline(always)]
    pub const fn finish(self) -> u64 {
        self.state
    }

    #[inline(always)]
    pub fn write_u8(&mut self, b: u8) {
        self.state ^= b as u64;
        self.state = self.state.wrapping_mul(Self::PRIME);
    }

    #[inline(always)]
    pub fn write_bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u8(b);
        }
    }

    #[inline(always)]
    pub fn write_u16(&mut self, v: u16) {
        self.write_bytes(&v.to_le_bytes());
    }

    #[inline(always)]
    pub fn write_u32(&mut self, v: u32) {
        self.write_bytes(&v.to_le_bytes());
    }

    #[inline(always)]
    pub fn write_i32(&mut self, v: i32) {
        self.write_bytes(&v.to_le_bytes());
    }

    #[inline(always)]
    pub fn write_u64(&mut self, v: u64) {
        self.write_bytes(&v.to_le_bytes());
    }

    #[inline(always)]
    pub fn write_i64(&mut self, v: i64) {
        self.write_bytes(&v.to_le_bytes());
    }

    #[inline(always)]
    pub fn write_fixed(&mut self, v: Fixed64) {
        self.write_i64(v.0);
    }

    #[inline(always)]
    pub fn write_vec3(&mut self, v: Vec3Fixed) {
        self.write_fixed(v.x);
        self.write_fixed(v.y);
        self.write_fixed(v.z);
    }
}

impl Default for Fnv1a64 {
    fn default() -> Self {
        Self::new()
    }
}

/// Compute standalone FNV-1a 64-bit hash over a slice of `Fixed64` values.
#[inline]
pub fn state_hash(values: &[Fixed64]) -> u64 {
    let mut h = Fnv1a64::new();
    for &v in values {
        h.write_fixed(v);
    }
    h.finish()
}
