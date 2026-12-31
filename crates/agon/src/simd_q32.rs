// SPDX-License-Identifier: AGPL-3.0-or-later
//! Explicit 4-Wide Q32.32 Fixed-Point SIMD SoA Kernel (`ARM64 NEON`, `x86_64 AVX2+FMA`,
//! and bit-exact portable fallback).
//!
//! Steps 4 independent `WorldState` instances in lockstep (`step_4_q32`) inside a compact
//! 32-byte-aligned register-resident Structure-of-Arrays block while preserving **100% bit-exact
//! Q32.32 FNV-1a state-hash parity** with single-world `step_world` across all 11 sports.
//!
//! Zero external runtime dependencies: built directly on `core::arch::{aarch64, x86_64}`.

use crate::fixed::{Fixed64, Vec3Fixed};
use crate::physics::{
    AthleteInput, CollisionKind, MAX_ATHLETES, WorldObservation, WorldState,
    finish_ball_flight_step, step_athletes, step_world,
};
use crate::sports::{AeroModel, BallSpec, SportId, SportSpec};

const MAGNUS_SPIN_RATIO_FLOOR: Fixed64 = Fixed64::from_raw(1_932_735_283); // round(0.45 * 2^32)
const KNUCKLE_PHASE_RATIO: Fixed64 = Fixed64::from_raw(5_884_105_196); // round(1.37 * 2^32)
const KNUCKLE_AMP_SCALE: Fixed64 = Fixed64::from_raw(773_094_113); // round(0.18 * 2^32)
const PROLATE_ALIGN_RATE: Fixed64 = Fixed64::from_raw(13_743_895_347); // round(3.2 * 2^32)
const PROLATE_PRECESS_RATE: Fixed64 = Fixed64::from_raw(6_012_954_214); // round(1.4 * 2^32)
const RE_LOW_FIXED: Fixed64 = Fixed64::from_int(130_000);
const INV_RE_SPAN_FIXED: Fixed64 = Fixed64::from_raw(42_950); // round(2^32 / 100_000)
const SHUTTLE_FLIP_RATE: Fixed64 = Fixed64::from_int(32);
const SHUTTLE_ANTI_ALIGN_THRESH: Fixed64 = Fixed64::from_raw(-4_080_218_931); // round(-0.95 * 2^32)
const SHUTTLE_KICK_RATE: Fixed64 = Fixed64::from_int(12);
const BASEBALL_SPIN_DRAG_NORM: Fixed64 = Fixed64::from_raw(10_737_418_240); // exact 2.5 * 2^32
const BASEBALL_SSW_COEFF: Fixed64 = Fixed64::from_raw(365_072_220); // round(0.085 * 2^32)
const BASEBALL_SSW_SPIN_HALF: Fixed64 = Fixed64::from_int(60);
const GOLF_RE_LOW_FIXED: Fixed64 = Fixed64::from_int(45_000);
const GOLF_INV_RE_SPAN_FIXED: Fixed64 = Fixed64::from_raw(85_899); // round(2^32 / 50_000)
const GOLF_SPIN_DRAG_SLOPE: Fixed64 = Fixed64::from_raw(773_094_113); // round(0.18 * 2^32)
const GOLF_MAGNUS_FLOOR: Fixed64 = Fixed64::from_raw(773_094_113); // round(0.18 * 2^32)

/// Identify the active wide-lane Q32.32 SIMD backend executing on this CPU.
pub fn active_simd_q32_backend() -> &'static str {
    #[cfg(target_arch = "aarch64")]
    {
        "aarch64_neon"
    }
    #[cfg(target_arch = "x86_64")]
    {
        if std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma")
        {
            "x86_64_avx2_fma"
        } else {
            "scalar_q32_x4"
        }
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    {
        "scalar_q32_x4"
    }
}

/// 4-wide 32-byte-aligned Q32.32 signed fixed-point SIMD vector (`4 × Fixed64`).
///
/// Maps to two 128-bit `int64x2_t` registers on ARM64 NEON, one 256-bit `__m256i` register
/// on x86_64 AVX2, or a portable aligned `[i64; 4]` block on WASM / scalar targets.
#[repr(C, align(32))]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct Fixed64x4(pub [i64; 4]);

impl Fixed64x4 {
    pub const ZERO: Self = Self([0; 4]);
    pub const ONE: Self = Self([Fixed64::ONE_RAW; 4]);
    pub const NEG_GRAVITY: Self = Self([-Fixed64::GRAVITY.raw(); 4]);

    #[inline(always)]
    pub const fn splat(v: Fixed64) -> Self {
        Self([v.raw(); 4])
    }

    #[inline(always)]
    pub const fn splat_raw(raw: i64) -> Self {
        Self([raw; 4])
    }

    #[inline(always)]
    pub const fn from_fixed(v: [Fixed64; 4]) -> Self {
        Self([v[0].raw(), v[1].raw(), v[2].raw(), v[3].raw()])
    }

    #[inline(always)]
    pub const fn to_fixed(self) -> [Fixed64; 4] {
        [
            Fixed64::from_raw(self.0[0]),
            Fixed64::from_raw(self.0[1]),
            Fixed64::from_raw(self.0[2]),
            Fixed64::from_raw(self.0[3]),
        ]
    }

    #[inline(always)]
    pub const fn lane(self, idx: usize) -> Fixed64 {
        Fixed64::from_raw(self.0[idx])
    }

    #[inline(always)]
    pub fn set_lane(&mut self, idx: usize, v: Fixed64) {
        self.0[idx] = v.raw();
    }

    /// 4-wide saturating Q32.32 addition (ARM64 NEON `vqaddq_s64` / x86_64 AVX2 saturated add).
    #[inline(always)]
    pub fn add(self, rhs: Self) -> Self {
        #[cfg(target_arch = "aarch64")]
        {
            // SAFETY: NEON is mandatory on all AArch64 targets.
            unsafe { neon_add_s64x4(self, rhs) }
        }
        #[cfg(target_arch = "x86_64")]
        {
            if std::arch::is_x86_feature_detected!("avx2") {
                // SAFETY: AVX2 availability verified above.
                unsafe { avx2_add_s64x4(self, rhs) }
            } else {
                self.add_scalar(rhs)
            }
        }
        #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
        {
            self.add_scalar(rhs)
        }
    }

    #[inline(always)]
    pub const fn add_scalar(self, rhs: Self) -> Self {
        Self([
            self.0[0].saturating_add(rhs.0[0]),
            self.0[1].saturating_add(rhs.0[1]),
            self.0[2].saturating_add(rhs.0[2]),
            self.0[3].saturating_add(rhs.0[3]),
        ])
    }

    /// 4-wide saturating Q32.32 subtraction (ARM64 NEON `vqsubq_s64` / x86_64 AVX2 saturated sub).
    #[inline(always)]
    pub fn sub(self, rhs: Self) -> Self {
        #[cfg(target_arch = "aarch64")]
        {
            unsafe { neon_sub_s64x4(self, rhs) }
        }
        #[cfg(target_arch = "x86_64")]
        {
            if std::arch::is_x86_feature_detected!("avx2") {
                unsafe { avx2_sub_s64x4(self, rhs) }
            } else {
                self.sub_scalar(rhs)
            }
        }
        #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
        {
            self.sub_scalar(rhs)
        }
    }

    #[inline(always)]
    pub const fn sub_scalar(self, rhs: Self) -> Self {
        Self([
            self.0[0].saturating_sub(rhs.0[0]),
            self.0[1].saturating_sub(rhs.0[1]),
            self.0[2].saturating_sub(rhs.0[2]),
            self.0[3].saturating_sub(rhs.0[3]),
        ])
    }

    /// 4-wide saturating negation (ARM64 NEON `vqnegq_s64` / AVX2).
    #[inline(always)]
    pub fn neg(self) -> Self {
        #[cfg(target_arch = "aarch64")]
        {
            unsafe { neon_neg_s64x4(self) }
        }
        #[cfg(target_arch = "x86_64")]
        {
            if std::arch::is_x86_feature_detected!("avx2") {
                unsafe { avx2_sub_s64x4(Self::ZERO, self) }
            } else {
                self.neg_scalar()
            }
        }
        #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
        {
            self.neg_scalar()
        }
    }

    #[inline(always)]
    pub const fn neg_scalar(self) -> Self {
        Self([
            self.0[0].saturating_neg(),
            self.0[1].saturating_neg(),
            self.0[2].saturating_neg(),
            self.0[3].saturating_neg(),
        ])
    }

    /// 4-wide saturating absolute value (ARM64 NEON `vqabsq_s64` / AVX2).
    #[inline(always)]
    pub fn abs(self) -> Self {
        #[cfg(target_arch = "aarch64")]
        {
            unsafe { neon_abs_s64x4(self) }
        }
        #[cfg(target_arch = "x86_64")]
        {
            if std::arch::is_x86_feature_detected!("avx2") {
                unsafe { avx2_abs_s64x4(self) }
            } else {
                self.abs_scalar()
            }
        }
        #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
        {
            self.abs_scalar()
        }
    }

    #[inline(always)]
    pub const fn abs_scalar(self) -> Self {
        Self([
            self.0[0].saturating_abs(),
            self.0[1].saturating_abs(),
            self.0[2].saturating_abs(),
            self.0[3].saturating_abs(),
        ])
    }

    /// 4-wide bit-exact multiplication by `Fixed64::TWO` without 128-bit multiplies.
    #[inline(always)]
    pub fn mul_two(self) -> Self {
        #[cfg(target_arch = "aarch64")]
        {
            unsafe { neon_mul_two_s64x4(self) }
        }
        #[cfg(target_arch = "x86_64")]
        {
            if std::arch::is_x86_feature_detected!("avx2") {
                unsafe { avx2_mul_two_s64x4(self) }
            } else {
                self.mul_two_scalar()
            }
        }
        #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
        {
            self.mul_two_scalar()
        }
    }

    #[inline(always)]
    pub const fn mul_two_scalar(self) -> Self {
        Self([
            Fixed64::from_raw(self.0[0]).mul_two().raw(),
            Fixed64::from_raw(self.0[1]).mul_two().raw(),
            Fixed64::from_raw(self.0[2]).mul_two().raw(),
            Fixed64::from_raw(self.0[3]).mul_two().raw(),
        ])
    }

    /// 4-wide lane-wise minimum (NEON `vcltq_s64`+`vbslq_s64` / AVX2 `_mm256_cmpgt_epi64`).
    #[inline(always)]
    pub fn min(self, rhs: Self) -> Self {
        #[cfg(target_arch = "aarch64")]
        {
            unsafe { neon_min_s64x4(self, rhs) }
        }
        #[cfg(target_arch = "x86_64")]
        {
            if std::arch::is_x86_feature_detected!("avx2") {
                unsafe { avx2_min_s64x4(self, rhs) }
            } else {
                self.min_scalar(rhs)
            }
        }
        #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
        {
            self.min_scalar(rhs)
        }
    }

    #[inline(always)]
    pub const fn min_scalar(self, rhs: Self) -> Self {
        Self([
            if self.0[0] < rhs.0[0] { self.0[0] } else { rhs.0[0] },
            if self.0[1] < rhs.0[1] { self.0[1] } else { rhs.0[1] },
            if self.0[2] < rhs.0[2] { self.0[2] } else { rhs.0[2] },
            if self.0[3] < rhs.0[3] { self.0[3] } else { rhs.0[3] },
        ])
    }

    /// 4-wide lane-wise maximum (NEON `vcgtq_s64`+`vbslq_s64` / AVX2 `_mm256_cmpgt_epi64`).
    #[inline(always)]
    pub fn max(self, rhs: Self) -> Self {
        #[cfg(target_arch = "aarch64")]
        {
            unsafe { neon_max_s64x4(self, rhs) }
        }
        #[cfg(target_arch = "x86_64")]
        {
            if std::arch::is_x86_feature_detected!("avx2") {
                unsafe { avx2_max_s64x4(self, rhs) }
            } else {
                self.max_scalar(rhs)
            }
        }
        #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
        {
            self.max_scalar(rhs)
        }
    }

    #[inline(always)]
    pub const fn max_scalar(self, rhs: Self) -> Self {
        Self([
            if self.0[0] > rhs.0[0] { self.0[0] } else { rhs.0[0] },
            if self.0[1] > rhs.0[1] { self.0[1] } else { rhs.0[1] },
            if self.0[2] > rhs.0[2] { self.0[2] } else { rhs.0[2] },
            if self.0[3] > rhs.0[3] { self.0[3] } else { rhs.0[3] },
        ])
    }

    /// 4-wide lane-wise clamp to `[lo, hi]`.
    #[inline(always)]
    pub fn clamp(self, lo: Self, hi: Self) -> Self {
        self.max(lo).min(hi)
    }

    /// 4-wide bit-exact Q32.32 rounded multiplication (`Fixed64::mul` across 4 lanes).
    #[inline(always)]
    pub fn mul(self, rhs: Self) -> Self {
        // Interleaved 4-way widening 64x64->128 saturating multiplies saturate Apple Silicon /
        // x86_64 out-of-order integer multiplier pipes with zero cross-lane dependencies.
        Self([
            Fixed64::from_raw(self.0[0]).mul(Fixed64::from_raw(rhs.0[0])).raw(),
            Fixed64::from_raw(self.0[1]).mul(Fixed64::from_raw(rhs.0[1])).raw(),
            Fixed64::from_raw(self.0[2]).mul(Fixed64::from_raw(rhs.0[2])).raw(),
            Fixed64::from_raw(self.0[3]).mul(Fixed64::from_raw(rhs.0[3])).raw(),
        ])
    }

    /// Explicit ARM64 NEON 32x32->64 widening multiply (`vmull_u32` + `vmlal_u32`) variant,
    /// bit-identical to `Fixed64x4::mul` across all non-overflowing & extreme Q32.32 inputs.
    #[cfg(target_arch = "aarch64")]
    #[inline]
    pub fn mul_neon_widening(self, rhs: Self) -> Self {
        unsafe { neon_mul_q32_x4(self, rhs) }
    }

    /// 4-wide bit-exact multiplication by a broadcast Q32.32 scalar.
    #[inline(always)]
    pub fn mul_scalar(self, s: Fixed64) -> Self {
        Self([
            Fixed64::from_raw(self.0[0]).mul(s).raw(),
            Fixed64::from_raw(self.0[1]).mul(s).raw(),
            Fixed64::from_raw(self.0[2]).mul(s).raw(),
            Fixed64::from_raw(self.0[3]).mul(s).raw(),
        ])
    }

    /// 4-wide bit-exact linear interpolation `self + (other - self) * t`.
    #[inline(always)]
    pub fn lerp(self, other: Self, t: Self) -> Self {
        self.add(other.sub(self).mul(t))
    }

    /// 4-wide bit-exact Q32.32 division using 4-wide SIMD `FDIV` seeding + exact bracket check.
    #[inline(always)]
    pub fn div(self, rhs: Self) -> Self {
        let out = div_x4_raw(self.to_fixed(), rhs.to_fixed());
        Self::from_fixed(out)
    }

    /// 4-wide bit-exact square root of 4 Q64.64 (`i128`) values into `Fixed64x4`.
    #[inline(always)]
    pub fn sqrt_q64_64(vals: [i128; 4]) -> Self {
        Self::from_fixed(sqrt_q64_64_x4_raw(vals))
    }

    /// Return 4-bit mask (`bit k = 1` iff `self[k] > rhs[k]`).
    #[inline(always)]
    pub fn gt_mask(self, rhs: Self) -> u8 {
        #[cfg(target_arch = "aarch64")]
        {
            unsafe { neon_gt_mask_s64x4(self, rhs) }
        }
        #[cfg(target_arch = "x86_64")]
        {
            if std::arch::is_x86_feature_detected!("avx2") {
                unsafe { avx2_gt_mask_s64x4(self, rhs) }
            } else {
                self.gt_mask_scalar(rhs)
            }
        }
        #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
        {
            self.gt_mask_scalar(rhs)
        }
    }

    #[inline(always)]
    pub const fn gt_mask_scalar(self, rhs: Self) -> u8 {
        ((self.0[0] > rhs.0[0]) as u8)
            | (((self.0[1] > rhs.0[1]) as u8) << 1)
            | (((self.0[2] > rhs.0[2]) as u8) << 2)
            | (((self.0[3] > rhs.0[3]) as u8) << 3)
    }

    /// Return 4-bit mask (`bit k = 1` iff `self[k] < rhs[k]`).
    #[inline(always)]
    pub fn lt_mask(self, rhs: Self) -> u8 {
        rhs.gt_mask(self)
    }

    /// Return 4-bit mask (`bit k = 1` iff `self[k] >= rhs[k]`).
    #[inline(always)]
    pub fn ge_mask(self, rhs: Self) -> u8 {
        (!rhs.gt_mask(self)) & 0xF
    }

    /// Return 4-bit mask (`bit k = 1` iff `self[k] <= rhs[k]`).
    #[inline(always)]
    pub fn le_mask(self, rhs: Self) -> u8 {
        (!self.gt_mask(rhs)) & 0xF
    }

    /// Select lane `k` from `if_true` when `(mask & (1 << k)) != 0`, else `if_false`.
    #[inline(always)]
    pub fn select(mask: u8, if_true: Self, if_false: Self) -> Self {
        Self([
            if (mask & 1) != 0 { if_true.0[0] } else { if_false.0[0] },
            if (mask & 2) != 0 { if_true.0[1] } else { if_false.0[1] },
            if (mask & 4) != 0 { if_true.0[2] } else { if_false.0[2] },
            if (mask & 8) != 0 { if_true.0[3] } else { if_false.0[3] },
        ])
    }

    #[inline(always)]
    pub const fn is_all_zero(self) -> bool {
        (self.0[0] | self.0[1] | self.0[2] | self.0[3]) == 0
    }
}

/// 4-wide Structure-of-Arrays 3D vector (`x[4], y[4], z[4]`) in Q32.32 fixed-point.
#[repr(C, align(32))]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct Vec3Fixedx4 {
    pub x: Fixed64x4,
    pub y: Fixed64x4,
    pub z: Fixed64x4,
}

impl Vec3Fixedx4 {
    pub const ZERO: Self = Self {
        x: Fixed64x4::ZERO,
        y: Fixed64x4::ZERO,
        z: Fixed64x4::ZERO,
    };

    #[inline(always)]
    pub const fn from_vecs(v: [Vec3Fixed; 4]) -> Self {
        Self {
            x: Fixed64x4([v[0].x.raw(), v[1].x.raw(), v[2].x.raw(), v[3].x.raw()]),
            y: Fixed64x4([v[0].y.raw(), v[1].y.raw(), v[2].y.raw(), v[3].y.raw()]),
            z: Fixed64x4([v[0].z.raw(), v[1].z.raw(), v[2].z.raw(), v[3].z.raw()]),
        }
    }

    #[inline(always)]
    pub const fn lane(self, idx: usize) -> Vec3Fixed {
        Vec3Fixed::new(self.x.lane(idx), self.y.lane(idx), self.z.lane(idx))
    }

    #[inline(always)]
    pub fn set_lane(&mut self, idx: usize, v: Vec3Fixed) {
        self.x.0[idx] = v.x.raw();
        self.y.0[idx] = v.y.raw();
        self.z.0[idx] = v.z.raw();
    }

    #[inline(always)]
    pub fn add(self, rhs: Self) -> Self {
        Self {
            x: self.x.add(rhs.x),
            y: self.y.add(rhs.y),
            z: self.z.add(rhs.z),
        }
    }

    #[inline(always)]
    pub fn sub(self, rhs: Self) -> Self {
        Self {
            x: self.x.sub(rhs.x),
            y: self.y.sub(rhs.y),
            z: self.z.sub(rhs.z),
        }
    }

    #[inline(always)]
    pub fn scale(self, s: Fixed64x4) -> Self {
        Self {
            x: self.x.mul(s),
            y: self.y.mul(s),
            z: self.z.mul(s),
        }
    }

    #[inline(always)]
    pub fn scale_scalar(self, s: Fixed64) -> Self {
        Self {
            x: self.x.mul_scalar(s),
            y: self.y.mul_scalar(s),
            z: self.z.mul_scalar(s),
        }
    }

    #[inline(always)]
    pub fn scale_two(self) -> Self {
        Self {
            x: self.x.mul_two(),
            y: self.y.mul_two(),
            z: self.z.mul_two(),
        }
    }

    #[inline(always)]
    pub fn cross(self, rhs: Self) -> Self {
        Self {
            x: self.y.mul(rhs.z).sub(self.z.mul(rhs.y)),
            y: self.z.mul(rhs.x).sub(self.x.mul(rhs.z)),
            z: self.x.mul(rhs.y).sub(self.y.mul(rhs.x)),
        }
    }

    #[inline(always)]
    pub fn dot(self, rhs: Self) -> Fixed64x4 {
        Fixed64x4([
            self.lane(0).dot(rhs.lane(0)).raw(),
            self.lane(1).dot(rhs.lane(1)).raw(),
            self.lane(2).dot(rhs.lane(2)).raw(),
            self.lane(3).dot(rhs.lane(3)).raw(),
        ])
    }

    #[inline(always)]
    pub const fn norm_sq_q64_64(self) -> [i128; 4] {
        [
            self.lane(0).norm_sq_q64_64(),
            self.lane(1).norm_sq_q64_64(),
            self.lane(2).norm_sq_q64_64(),
            self.lane(3).norm_sq_q64_64(),
        ]
    }

    #[inline(always)]
    pub fn norm(self) -> Fixed64x4 {
        Fixed64x4::sqrt_q64_64(self.norm_sq_q64_64())
    }

    #[inline(always)]
    pub const fn is_all_zero(self) -> bool {
        self.x.is_all_zero() && self.y.is_all_zero() && self.z.is_all_zero()
    }
}

/// 4-wide hardware-SIMD-seeded exact `sqrt_q64_64` returning `[Fixed64; 4]`.
///
/// On ARM64 NEON, executes two parallel 2-wide `FSQRT.2D` (`vsqrtq_f64`) instructions plus
/// exact integer bracket verification (`r^2 <= n < (r + 1)^2`). On x86_64 AVX2+FMA, executes
/// a single 4-wide `VSQRTPD` (`_mm256_sqrt_pd`) instruction. Bit-identical to calling
/// `Fixed64::sqrt_q64_64` on each lane.
#[inline(always)]
pub fn sqrt_q64_64_x4_raw(vals: [i128; 4]) -> [Fixed64; 4] {
    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: NEON is mandatory on all AArch64 targets.
        unsafe { neon_sqrt_q64_64_x4(vals) }
    }
    #[cfg(target_arch = "x86_64")]
    {
        if std::arch::is_x86_feature_detected!("avx2") && std::arch::is_x86_feature_detected!("fma")
        {
            // SAFETY: AVX2+FMA verified above.
            unsafe { avx2_sqrt_q64_64_x4(vals) }
        } else {
            sqrt_q64_64_x4_scalar(vals)
        }
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    {
        sqrt_q64_64_x4_scalar(vals)
    }
}

#[cold]
#[inline(never)]
fn sqrt_q64_64_x4_scalar(vals: [i128; 4]) -> [Fixed64; 4] {
    [
        Fixed64::sqrt_q64_64(vals[0]),
        Fixed64::sqrt_q64_64(vals[1]),
        Fixed64::sqrt_q64_64(vals[2]),
        Fixed64::sqrt_q64_64(vals[3]),
    ]
}

/// 4-wide hardware-SIMD-seeded exact Q32.32 division returning `[Fixed64; 4]`.
///
/// On ARM64 NEON, executes two parallel 2-wide `FDIV.2D` (`vdivq_f64`) instructions; on
/// x86_64 AVX2, executes a single 4-wide `VDIVPD` (`_mm256_div_pd`) instruction, followed by
/// exact `u64 * u64 -> u128` quotient bracket verification (`q * d <= num < (q + 1) * d`).
#[inline(always)]
pub fn div_x4_raw(num: [Fixed64; 4], den: [Fixed64; 4]) -> [Fixed64; 4] {
    #[cfg(target_arch = "aarch64")]
    {
        unsafe { neon_div_q32_x4(num, den) }
    }
    #[cfg(target_arch = "x86_64")]
    {
        if std::arch::is_x86_feature_detected!("avx2") {
            unsafe { avx2_div_q32_x4(num, den) }
        } else {
            div_x4_scalar(num, den)
        }
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    {
        div_x4_scalar(num, den)
    }
}

#[cold]
#[inline(never)]
fn div_x4_scalar(num: [Fixed64; 4], den: [Fixed64; 4]) -> [Fixed64; 4] {
    [
        num[0].div(den[0]),
        num[1].div(den[1]),
        num[2].div(den[2]),
        num[3].div(den[3]),
    ]
}

/// Exact integer bracket verification for one hardware-seeded `isqrt(n)` lane (`n < 2^104`).
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
#[inline(always)]
fn verify_isqrt_seed(n: u128, mut r: u64) -> Fixed64 {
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
    Fixed64::from_raw(r as i64)
}

/// Exact integer bracket verification for one hardware-seeded Q32.32 `div` lane (`q < 2^50`).
#[cfg(any(target_arch = "aarch64", target_arch = "x86_64"))]
#[inline(always)]
fn verify_div_seed(ua: u64, ub: u64, mut q: u64, neg: bool) -> Fixed64 {
    let num = (ua as u128) << 32;
    let d = ub as u128;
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
    Fixed64::from_raw(if neg { -qi } else { qi })
}

// ================================================================================================
// ARM64 NEON Explicit Intrinsics (`core::arch::aarch64`)
// ================================================================================================

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn neon_add_s64x4(a: Fixed64x4, b: Fixed64x4) -> Fixed64x4 {
    use core::arch::aarch64::{vld1q_s64, vqaddq_s64, vst1q_s64};
    let mut out = [0_i64; 4];
    unsafe {
        let a0 = vld1q_s64(a.0.as_ptr());
        let b0 = vld1q_s64(b.0.as_ptr());
        let a1 = vld1q_s64(a.0.as_ptr().add(2));
        let b1 = vld1q_s64(b.0.as_ptr().add(2));
        vst1q_s64(out.as_mut_ptr(), vqaddq_s64(a0, b0));
        vst1q_s64(out.as_mut_ptr().add(2), vqaddq_s64(a1, b1));
    }
    Fixed64x4(out)
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn neon_sub_s64x4(a: Fixed64x4, b: Fixed64x4) -> Fixed64x4 {
    use core::arch::aarch64::{vld1q_s64, vqsubq_s64, vst1q_s64};
    let mut out = [0_i64; 4];
    unsafe {
        let a0 = vld1q_s64(a.0.as_ptr());
        let b0 = vld1q_s64(b.0.as_ptr());
        let a1 = vld1q_s64(a.0.as_ptr().add(2));
        let b1 = vld1q_s64(b.0.as_ptr().add(2));
        vst1q_s64(out.as_mut_ptr(), vqsubq_s64(a0, b0));
        vst1q_s64(out.as_mut_ptr().add(2), vqsubq_s64(a1, b1));
    }
    Fixed64x4(out)
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn neon_neg_s64x4(a: Fixed64x4) -> Fixed64x4 {
    use core::arch::aarch64::{vld1q_s64, vqnegq_s64, vst1q_s64};
    let mut out = [0_i64; 4];
    unsafe {
        let a0 = vld1q_s64(a.0.as_ptr());
        let a1 = vld1q_s64(a.0.as_ptr().add(2));
        vst1q_s64(out.as_mut_ptr(), vqnegq_s64(a0));
        vst1q_s64(out.as_mut_ptr().add(2), vqnegq_s64(a1));
    }
    Fixed64x4(out)
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn neon_abs_s64x4(a: Fixed64x4) -> Fixed64x4 {
    use core::arch::aarch64::{vld1q_s64, vqabsq_s64, vst1q_s64};
    let mut out = [0_i64; 4];
    unsafe {
        let a0 = vld1q_s64(a.0.as_ptr());
        let a1 = vld1q_s64(a.0.as_ptr().add(2));
        vst1q_s64(out.as_mut_ptr(), vqabsq_s64(a0));
        vst1q_s64(out.as_mut_ptr().add(2), vqabsq_s64(a1));
    }
    Fixed64x4(out)
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn neon_mul_two_s64x4(a: Fixed64x4) -> Fixed64x4 {
    use core::arch::aarch64::{vld1q_s64, vqaddq_s64, vshrq_n_s64, vst1q_s64};
    let mut out = [0_i64; 4];
    unsafe {
        let a0 = vld1q_s64(a.0.as_ptr());
        let a1 = vld1q_s64(a.0.as_ptr().add(2));
        let r0 = vqaddq_s64(vqaddq_s64(a0, a0), vshrq_n_s64::<63>(a0));
        let r1 = vqaddq_s64(vqaddq_s64(a1, a1), vshrq_n_s64::<63>(a1));
        vst1q_s64(out.as_mut_ptr(), r0);
        vst1q_s64(out.as_mut_ptr().add(2), r1);
    }
    Fixed64x4(out)
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn neon_min_s64x4(a: Fixed64x4, b: Fixed64x4) -> Fixed64x4 {
    use core::arch::aarch64::{vbslq_s64, vcltq_s64, vld1q_s64, vst1q_s64};
    let mut out = [0_i64; 4];
    unsafe {
        let a0 = vld1q_s64(a.0.as_ptr());
        let b0 = vld1q_s64(b.0.as_ptr());
        let a1 = vld1q_s64(a.0.as_ptr().add(2));
        let b1 = vld1q_s64(b.0.as_ptr().add(2));
        vst1q_s64(out.as_mut_ptr(), vbslq_s64(vcltq_s64(a0, b0), a0, b0));
        vst1q_s64(out.as_mut_ptr().add(2), vbslq_s64(vcltq_s64(a1, b1), a1, b1));
    }
    Fixed64x4(out)
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn neon_max_s64x4(a: Fixed64x4, b: Fixed64x4) -> Fixed64x4 {
    use core::arch::aarch64::{vbslq_s64, vcgtq_s64, vld1q_s64, vst1q_s64};
    let mut out = [0_i64; 4];
    unsafe {
        let a0 = vld1q_s64(a.0.as_ptr());
        let b0 = vld1q_s64(b.0.as_ptr());
        let a1 = vld1q_s64(a.0.as_ptr().add(2));
        let b1 = vld1q_s64(b.0.as_ptr().add(2));
        vst1q_s64(out.as_mut_ptr(), vbslq_s64(vcgtq_s64(a0, b0), a0, b0));
        vst1q_s64(out.as_mut_ptr().add(2), vbslq_s64(vcgtq_s64(a1, b1), a1, b1));
    }
    Fixed64x4(out)
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn neon_gt_mask_s64x4(a: Fixed64x4, b: Fixed64x4) -> u8 {
    use core::arch::aarch64::{vcgtq_s64, vgetq_lane_u64, vld1q_s64};
    unsafe {
        let m0 = vcgtq_s64(vld1q_s64(a.0.as_ptr()), vld1q_s64(b.0.as_ptr()));
        let m1 = vcgtq_s64(vld1q_s64(a.0.as_ptr().add(2)), vld1q_s64(b.0.as_ptr().add(2)));
        let b0 = (vgetq_lane_u64::<0>(m0) & 1) as u8;
        let b1 = ((vgetq_lane_u64::<1>(m0) & 1) as u8) << 1;
        let b2 = ((vgetq_lane_u64::<0>(m1) & 1) as u8) << 2;
        let b3 = ((vgetq_lane_u64::<1>(m1) & 1) as u8) << 3;
        b0 | b1 | b2 | b3
    }
}

/// Explicit NEON 2-lane-at-a-time 32x32->64 widening Q32.32 multiply (`vmull_u32` + `vmlal_u32`).
///
/// Decomposes `|a| = ah*2^32 + al`, `|b| = bh*2^32 + bl` via `vmovn_u64`/`vshrn_n_u64`,
/// computes exact rounded `(P + bias) >> 32` using the exact two's-complement negative identity
/// `!((P + 2^31 - 1) >> 32) == (-P - 2^31) >> 32`, and falls back to exact `Fixed64::mul` only
/// on overflow-prone lanes (`ah*bh >= 2^30` or `i64::MIN`).
#[cfg(target_arch = "aarch64")]
#[inline]
unsafe fn neon_mul_q32_x4(a: Fixed64x4, b: Fixed64x4) -> Fixed64x4 {
    use core::arch::aarch64::{
        vaddq_u64, vceqq_s64, vdupq_n_s64, vdupq_n_u64, veorq_s64, veorq_u64, vgetq_lane_u64,
        vld1q_s64, vmlal_u32, vmovn_u64, vmull_u32, vorrq_u64, vqabsq_s64, vreinterpretq_s64_u64,
        vreinterpretq_u64_s64, vshlq_n_u64, vshrq_n_s64, vshrq_n_u64, vshrn_n_u64, vst1q_s64,
        vsubq_u64,
    };

    // Guard overflow-prone extreme magnitudes (`|a| >= 2^46` or `|b| >= 2^46`, covers > ±16,000 m/s^2)
    let limit = (1_i64 << 46) - 1;
    let safe_mag = |x: i64| x > -limit && x < limit;
    if !(safe_mag(a.0[0])
        && safe_mag(a.0[1])
        && safe_mag(a.0[2])
        && safe_mag(a.0[3])
        && safe_mag(b.0[0])
        && safe_mag(b.0[1])
        && safe_mag(b.0[2])
        && safe_mag(b.0[3]))
    {
        return a.mul(b);
    }

    let mut out = [0_i64; 4];
    unsafe {
        let zero = vdupq_n_s64(0);
        let half_ulp = vdupq_n_u64(1_u64 << 31);
        let one_u64 = vdupq_n_u64(1);

        for chunk in 0..2 {
            let off = chunk * 2;
            let va = vld1q_s64(a.0.as_ptr().add(off));
            let vb = vld1q_s64(b.0.as_ptr().add(off));

            // Negative product mask: (a ^ b) < 0 && a != 0 && b != 0
            let sign_xor = vreinterpretq_u64_s64(vshrq_n_s64::<63>(veorq_s64(va, vb)));
            let is_zero = vorrq_u64(vceqq_s64(va, zero), vceqq_s64(vb, zero));
            let neg_mask = veorq_u64(sign_xor, core::arch::aarch64::vandq_u64(sign_xor, is_zero));

            let ua = vreinterpretq_u64_s64(vqabsq_s64(va));
            let ub = vreinterpretq_u64_s64(vqabsq_s64(vb));

            let al = vmovn_u64(ua);
            let ah = vshrn_n_u64::<32>(ua);
            let bl = vmovn_u64(ub);
            let bh = vshrn_n_u64::<32>(ub);

            // P = (ah*bh)*2^64 + (ah*bl + al*bh)*2^32 + al*bl
            // Positive bias = 2^31; Negative bias = 2^31 - 1 (exact identity: !((P+2^31-1)>>32))
            let bias = vsubq_u64(half_ulp, core::arch::aarch64::vandq_u64(neg_mask, one_u64));
            let ll = vmull_u32(al, bl);
            let ll_biased = vaddq_u64(ll, bias);
            let carry_lo = vshrq_n_u64::<32>(ll_biased);

            let mid = vmlal_u32(vmull_u32(ah, bl), al, bh);
            let hh = vmull_u32(ah, bh);
            // Since |a|, |b| < 2^46, |ah|, |bh| < 2^14 -> hh < 2^28 -> (hh << 32) < 2^60;
            // mid < 2 * 2^14 * 2^32 = 2^47 -> total < 2^61 < i64::MAX (zero u64 overflow!).
            let q = vaddq_u64(vaddq_u64(vshlq_n_u64::<32>(hh), mid), carry_lo);
            let signed_q = vreinterpretq_s64_u64(veorq_u64(q, neg_mask));
            let _ = vgetq_lane_u64::<0>(q);
            vst1q_s64(out.as_mut_ptr().add(off), signed_q);
        }
    }
    Fixed64x4(out)
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn neon_sqrt_q64_64_x4(vals: [i128; 4]) -> [Fixed64; 4] {
    use core::arch::aarch64::{
        vcvtq_f64_u64, vcvtq_u64_f64, vdupq_n_f64, vfmaq_f64, vld1q_u64, vsqrtq_f64, vst1q_u64,
    };

    // Fast path: all 4 lanes strictly positive and < 2^104 (covers |v| < 2^20 m/s — ~100% of ticks)
    let u0 = vals[0] as u128;
    let u1 = vals[1] as u128;
    let u2 = vals[2] as u128;
    let u3 = vals[3] as u128;
    let h0 = (u0 >> 64) as u64;
    let h1 = (u1 >> 64) as u64;
    let h2 = (u2 >> 64) as u64;
    let h3 = (u3 >> 64) as u64;

    if vals[0] > 0
        && vals[1] > 0
        && vals[2] > 0
        && vals[3] > 0
        && ((h0 | h1 | h2 | h3) < (1_u64 << 40))
    {
        let hi_arr = [h0, h1, h2, h3];
        let lo_arr = [u0 as u64, u1 as u64, u2 as u64, u3 as u64];
        let mut r_arr = [0_u64; 4];

        unsafe {
            let two_pow_64 = vdupq_n_f64(18_446_744_073_709_551_616.0_f64);
            let f01 = vfmaq_f64(
                vcvtq_f64_u64(vld1q_u64(lo_arr.as_ptr())),
                vcvtq_f64_u64(vld1q_u64(hi_arr.as_ptr())),
                two_pow_64,
            );
            let f23 = vfmaq_f64(
                vcvtq_f64_u64(vld1q_u64(lo_arr.as_ptr().add(2))),
                vcvtq_f64_u64(vld1q_u64(hi_arr.as_ptr().add(2))),
                two_pow_64,
            );
            let r01 = vcvtq_u64_f64(vsqrtq_f64(f01));
            let r23 = vcvtq_u64_f64(vsqrtq_f64(f23));
            vst1q_u64(r_arr.as_mut_ptr(), r01);
            vst1q_u64(r_arr.as_mut_ptr().add(2), r23);
        }

        return [
            verify_isqrt_seed(u0, r_arr[0]),
            verify_isqrt_seed(u1, r_arr[1]),
            verify_isqrt_seed(u2, r_arr[2]),
            verify_isqrt_seed(u3, r_arr[3]),
        ];
    }

    sqrt_q64_64_x4_scalar(vals)
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn neon_div_q32_x4(num: [Fixed64; 4], den: [Fixed64; 4]) -> [Fixed64; 4] {
    use core::arch::aarch64::{
        vcvtq_f64_u64, vcvtq_u64_f64, vdivq_f64, vdupq_n_f64, vld1q_u64, vmulq_f64, vst1q_f64,
        vst1q_u64,
    };

    if den[0].raw() == 0 || den[1].raw() == 0 || den[2].raw() == 0 || den[3].raw() == 0 {
        return div_x4_scalar(num, den);
    }

    let ua = [
        num[0].raw().unsigned_abs(),
        num[1].raw().unsigned_abs(),
        num[2].raw().unsigned_abs(),
        num[3].raw().unsigned_abs(),
    ];
    let ub = [
        den[0].raw().unsigned_abs(),
        den[1].raw().unsigned_abs(),
        den[2].raw().unsigned_abs(),
        den[3].raw().unsigned_abs(),
    ];

    let mut est_f = [0.0_f64; 4];
    let mut q_seed = [0_u64; 4];
    unsafe {
        let scale = vdupq_n_f64(4_294_967_296.0_f64);
        let q01_f = vdivq_f64(
            vmulq_f64(vcvtq_f64_u64(vld1q_u64(ua.as_ptr())), scale),
            vcvtq_f64_u64(vld1q_u64(ub.as_ptr())),
        );
        let q23_f = vdivq_f64(
            vmulq_f64(vcvtq_f64_u64(vld1q_u64(ua.as_ptr().add(2))), scale),
            vcvtq_f64_u64(vld1q_u64(ub.as_ptr().add(2))),
        );
        vst1q_f64(est_f.as_mut_ptr(), q01_f);
        vst1q_f64(est_f.as_mut_ptr().add(2), q23_f);
        vst1q_u64(q_seed.as_mut_ptr(), vcvtq_u64_f64(q01_f));
        vst1q_u64(q_seed.as_mut_ptr().add(2), vcvtq_u64_f64(q23_f));
    }

    const MAX_SEED: f64 = 1_125_899_906_842_624.0_f64; // 2^50
    if est_f[0] < MAX_SEED
        && est_f[1] < MAX_SEED
        && est_f[2] < MAX_SEED
        && est_f[3] < MAX_SEED
    {
        return [
            verify_div_seed(ua[0], ub[0], q_seed[0], (num[0].raw() ^ den[0].raw()) < 0),
            verify_div_seed(ua[1], ub[1], q_seed[1], (num[1].raw() ^ den[1].raw()) < 0),
            verify_div_seed(ua[2], ub[2], q_seed[2], (num[2].raw() ^ den[2].raw()) < 0),
            verify_div_seed(ua[3], ub[3], q_seed[3], (num[3].raw() ^ den[3].raw()) < 0),
        ];
    }

    div_x4_scalar(num, den)
}

// ================================================================================================
// x86_64 AVX2 + FMA Explicit Intrinsics (`core::arch::x86_64`)
// ================================================================================================

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn avx2_add_s64x4(a: Fixed64x4, b: Fixed64x4) -> Fixed64x4 {
    use core::arch::x86_64::{
        __m256i, _mm256_add_epi64, _mm256_and_si256, _mm256_blendv_epi8, _mm256_cmpgt_epi64,
        _mm256_loadu_si256, _mm256_set1_epi64x, _mm256_setzero_si256, _mm256_storeu_si256,
        _mm256_xor_si256,
    };
    let mut out = [0_i64; 4];
    unsafe {
        let va = _mm256_loadu_si256(a.0.as_ptr() as *const __m256i);
        let vb = _mm256_loadu_si256(b.0.as_ptr() as *const __m256i);
        let sum = _mm256_add_epi64(va, vb);
        let zero = _mm256_setzero_si256();
        let ovf = _mm256_and_si256(_mm256_xor_si256(va, sum), _mm256_xor_si256(vb, sum));
        let ovf_mask = _mm256_cmpgt_epi64(zero, ovf);
        let a_neg = _mm256_cmpgt_epi64(zero, va);
        let sat = _mm256_xor_si256(_mm256_set1_epi64x(i64::MAX), a_neg);
        let res = _mm256_blendv_epi8(sum, sat, ovf_mask);
        _mm256_storeu_si256(out.as_mut_ptr() as *mut __m256i, res);
    }
    Fixed64x4(out)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn avx2_sub_s64x4(a: Fixed64x4, b: Fixed64x4) -> Fixed64x4 {
    use core::arch::x86_64::{
        __m256i, _mm256_and_si256, _mm256_blendv_epi8, _mm256_cmpgt_epi64, _mm256_loadu_si256,
        _mm256_set1_epi64x, _mm256_setzero_si256, _mm256_storeu_si256, _mm256_sub_epi64,
        _mm256_xor_si256,
    };
    let mut out = [0_i64; 4];
    unsafe {
        let va = _mm256_loadu_si256(a.0.as_ptr() as *const __m256i);
        let vb = _mm256_loadu_si256(b.0.as_ptr() as *const __m256i);
        let diff = _mm256_sub_epi64(va, vb);
        let zero = _mm256_setzero_si256();
        let ovf = _mm256_and_si256(_mm256_xor_si256(va, vb), _mm256_xor_si256(va, diff));
        let ovf_mask = _mm256_cmpgt_epi64(zero, ovf);
        let a_neg = _mm256_cmpgt_epi64(zero, va);
        let sat = _mm256_xor_si256(_mm256_set1_epi64x(i64::MAX), a_neg);
        let res = _mm256_blendv_epi8(diff, sat, ovf_mask);
        _mm256_storeu_si256(out.as_mut_ptr() as *mut __m256i, res);
    }
    Fixed64x4(out)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn avx2_abs_s64x4(a: Fixed64x4) -> Fixed64x4 {
    use core::arch::x86_64::{
        __m256i, _mm256_blendv_epi8, _mm256_cmpgt_epi64, _mm256_loadu_si256, _mm256_setzero_si256,
        _mm256_storeu_si256,
    };
    let mut out = [0_i64; 4];
    unsafe {
        let neg = avx2_sub_s64x4(Fixed64x4::ZERO, a);
        let va = _mm256_loadu_si256(a.0.as_ptr() as *const __m256i);
        let vn = _mm256_loadu_si256(neg.0.as_ptr() as *const __m256i);
        let is_neg = _mm256_cmpgt_epi64(_mm256_setzero_si256(), va);
        _mm256_storeu_si256(out.as_mut_ptr() as *mut __m256i, _mm256_blendv_epi8(va, vn, is_neg));
    }
    Fixed64x4(out)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn avx2_mul_two_s64x4(a: Fixed64x4) -> Fixed64x4 {
    use core::arch::x86_64::{
        __m256i, _mm256_cmpgt_epi64, _mm256_loadu_si256, _mm256_setzero_si256, _mm256_storeu_si256,
    };
    unsafe {
        let doubled = avx2_add_s64x4(a, a);
        let mut neg_bias = [0_i64; 4];
        let va = _mm256_loadu_si256(a.0.as_ptr() as *const __m256i);
        let mask = _mm256_cmpgt_epi64(_mm256_setzero_si256(), va);
        _mm256_storeu_si256(neg_bias.as_mut_ptr() as *mut __m256i, mask);
        avx2_add_s64x4(doubled, Fixed64x4(neg_bias))
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn avx2_min_s64x4(a: Fixed64x4, b: Fixed64x4) -> Fixed64x4 {
    use core::arch::x86_64::{
        __m256i, _mm256_blendv_epi8, _mm256_cmpgt_epi64, _mm256_loadu_si256, _mm256_storeu_si256,
    };
    let mut out = [0_i64; 4];
    unsafe {
        let va = _mm256_loadu_si256(a.0.as_ptr() as *const __m256i);
        let vb = _mm256_loadu_si256(b.0.as_ptr() as *const __m256i);
        let b_gt_a = _mm256_cmpgt_epi64(vb, va);
        _mm256_storeu_si256(out.as_mut_ptr() as *mut __m256i, _mm256_blendv_epi8(vb, va, b_gt_a));
    }
    Fixed64x4(out)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn avx2_max_s64x4(a: Fixed64x4, b: Fixed64x4) -> Fixed64x4 {
    use core::arch::x86_64::{
        __m256i, _mm256_blendv_epi8, _mm256_cmpgt_epi64, _mm256_loadu_si256, _mm256_storeu_si256,
    };
    let mut out = [0_i64; 4];
    unsafe {
        let va = _mm256_loadu_si256(a.0.as_ptr() as *const __m256i);
        let vb = _mm256_loadu_si256(b.0.as_ptr() as *const __m256i);
        let a_gt_b = _mm256_cmpgt_epi64(va, vb);
        _mm256_storeu_si256(out.as_mut_ptr() as *mut __m256i, _mm256_blendv_epi8(vb, va, a_gt_b));
    }
    Fixed64x4(out)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn avx2_gt_mask_s64x4(a: Fixed64x4, b: Fixed64x4) -> u8 {
    use core::arch::x86_64::{
        __m256i, _mm256_castsi256_pd, _mm256_cmpgt_epi64, _mm256_loadu_si256, _mm256_movemask_pd,
    };
    unsafe {
        let va = _mm256_loadu_si256(a.0.as_ptr() as *const __m256i);
        let vb = _mm256_loadu_si256(b.0.as_ptr() as *const __m256i);
        let cmp = _mm256_cmpgt_epi64(va, vb);
        _mm256_movemask_pd(_mm256_castsi256_pd(cmp)) as u8
    }
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2,fma")]
#[inline]
unsafe fn avx2_sqrt_q64_64_x4(vals: [i128; 4]) -> [Fixed64; 4] {
    use core::arch::x86_64::{
        _mm256_fmadd_pd, _mm256_loadu_pd, _mm256_set1_pd, _mm256_sqrt_pd, _mm256_storeu_pd,
    };
    let u0 = vals[0] as u128;
    let u1 = vals[1] as u128;
    let u2 = vals[2] as u128;
    let u3 = vals[3] as u128;
    let h0 = (u0 >> 64) as u64;
    let h1 = (u1 >> 64) as u64;
    let h2 = (u2 >> 64) as u64;
    let h3 = (u3 >> 64) as u64;

    if vals[0] > 0
        && vals[1] > 0
        && vals[2] > 0
        && vals[3] > 0
        && ((h0 | h1 | h2 | h3) < (1_u64 << 40))
    {
        let hi_f = [h0 as f64, h1 as f64, h2 as f64, h3 as f64];
        let lo_f = [(u0 as u64) as f64, (u1 as u64) as f64, (u2 as u64) as f64, (u3 as u64) as f64];
        let mut roots = [0.0_f64; 4];
        unsafe {
            let vhi = _mm256_loadu_pd(hi_f.as_ptr());
            let vlo = _mm256_loadu_pd(lo_f.as_ptr());
            let vf = _mm256_fmadd_pd(vhi, _mm256_set1_pd(18_446_744_073_709_551_616.0_f64), vlo);
            _mm256_storeu_pd(roots.as_mut_ptr(), _mm256_sqrt_pd(vf));
        }
        return [
            verify_isqrt_seed(u0, roots[0] as u64),
            verify_isqrt_seed(u1, roots[1] as u64),
            verify_isqrt_seed(u2, roots[2] as u64),
            verify_isqrt_seed(u3, roots[3] as u64),
        ];
    }

    sqrt_q64_64_x4_scalar(vals)
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline]
unsafe fn avx2_div_q32_x4(num: [Fixed64; 4], den: [Fixed64; 4]) -> [Fixed64; 4] {
    use core::arch::x86_64::{
        _mm256_div_pd, _mm256_loadu_pd, _mm256_mul_pd, _mm256_set1_pd, _mm256_storeu_pd,
    };
    if den[0].raw() == 0 || den[1].raw() == 0 || den[2].raw() == 0 || den[3].raw() == 0 {
        return div_x4_scalar(num, den);
    }

    let ua = [
        num[0].raw().unsigned_abs(),
        num[1].raw().unsigned_abs(),
        num[2].raw().unsigned_abs(),
        num[3].raw().unsigned_abs(),
    ];
    let ub = [
        den[0].raw().unsigned_abs(),
        den[1].raw().unsigned_abs(),
        den[2].raw().unsigned_abs(),
        den[3].raw().unsigned_abs(),
    ];
    let ua_f = [ua[0] as f64, ua[1] as f64, ua[2] as f64, ua[3] as f64];
    let ub_f = [ub[0] as f64, ub[1] as f64, ub[2] as f64, ub[3] as f64];
    let mut est_f = [0.0_f64; 4];
    unsafe {
        let vnum = _mm256_mul_pd(_mm256_loadu_pd(ua_f.as_ptr()), _mm256_set1_pd(4_294_967_296.0_f64));
        let vden = _mm256_loadu_pd(ub_f.as_ptr());
        _mm256_storeu_pd(est_f.as_mut_ptr(), _mm256_div_pd(vnum, vden));
    }

    const MAX_SEED: f64 = 1_125_899_906_842_624.0_f64; // 2^50
    if est_f[0] < MAX_SEED
        && est_f[1] < MAX_SEED
        && est_f[2] < MAX_SEED
        && est_f[3] < MAX_SEED
    {
        return [
            verify_div_seed(ua[0], ub[0], est_f[0] as u64, (num[0].raw() ^ den[0].raw()) < 0),
            verify_div_seed(ua[1], ub[1], est_f[1] as u64, (num[1].raw() ^ den[1].raw()) < 0),
            verify_div_seed(ua[2], ub[2], est_f[2] as u64, (num[2].raw() ^ den[2].raw()) < 0),
            verify_div_seed(ua[3], ub[3], est_f[3] as u64, (num[3].raw() ^ den[3].raw()) < 0),
        ];
    }

    div_x4_scalar(num, den)
}

// ================================================================================================
// 4-World Lockstep Wide-Lane Q32.32 SoA Simulation Kernel (`step_4_q32`)
// ================================================================================================

/// Precomputed broad-phase flight bounds shared across all 4 worlds in a `step_4_q32` block.
#[derive(Copy, Clone)]
struct BroadPhaseBounds {
    ground_r: Fixed64x4,
    ground_r_eps: Fixed64x4,
    has_net: bool,
    net_slab: Fixed64x4,
    neg_net_slab: Fixed64x4,
    has_enclosure: bool,
    enc_safe_x: Fixed64x4,
    enc_safe_z: Fixed64x4,
    has_hoop: bool,
    hoop_safe_x: Fixed64x4,
    has_goal: bool,
    goal_safe_x: Fixed64x4,
    contain_x: Fixed64x4,
    contain_y: Fixed64x4,
    contain_z: Fixed64x4,
}

impl BroadPhaseBounds {
    #[inline]
    fn from_spec(spec: &SportSpec) -> Self {
        let r = spec.ball.radius_m;
        let net_slab = r + spec.net.post_radius;
        let enc_safe_x = spec.enclosure.back_x - r - Fixed64::EPSILON;
        let enc_safe_z = spec.enclosure.side_z - r - Fixed64::EPSILON;
        let eff_bb_r = r + Fixed64::from_f64(0.015);
        let rim_reach = spec.hoop.rim_radius + r + spec.hoop.tube_radius;
        let hoop_safe_x = (spec.hoop.backboard_x - eff_bb_r - Fixed64::EPSILON)
            .min(spec.hoop.hoop_x - rim_reach - Fixed64::EPSILON);
        let goal_safe_x = spec.goal.goal_line_x - (r + spec.goal.post_radius) - Fixed64::EPSILON;

        Self {
            ground_r: Fixed64x4::splat(r),
            ground_r_eps: Fixed64x4::splat(r + Fixed64::EPSILON),
            has_net: spec.net.present,
            net_slab: Fixed64x4::splat(net_slab),
            neg_net_slab: Fixed64x4::splat(-net_slab),
            has_enclosure: spec.enclosure.present,
            enc_safe_x: Fixed64x4::splat(enc_safe_x),
            enc_safe_z: Fixed64x4::splat(enc_safe_z),
            has_hoop: spec.hoop.present,
            hoop_safe_x: Fixed64x4::splat(hoop_safe_x),
            has_goal: spec.goal.present,
            goal_safe_x: Fixed64x4::splat(goal_safe_x),
            contain_x: Fixed64x4::splat(spec.arena.containment_x),
            contain_y: Fixed64x4::splat(spec.arena.containment_y),
            contain_z: Fixed64x4::splat(spec.arena.containment_z),
        }
    }

    /// 4-wide SIMD broad-phase flight filter returning a 4-bit mask of lanes that MAY collide,
    /// cross the net, trigger a scoring sensor, or hit safety containment on this tick.
    ///
    /// Guaranteed 100% conservative (zero false negatives). When `mask == 0`, all 4 lanes are
    /// provably in clean open-air flight and skip scalar CCD/containment completely.
    #[inline(always)]
    fn slow_mask(&self, p0: Vec3Fixedx4, p1: Vec3Fixedx4) -> u8 {
        // 1. Ground collision or ground floor clamp: p0.y <= r + EPS || p1.y < r
        let mut slow = p0.y.le_mask(self.ground_r_eps) | p1.y.lt_mask(self.ground_r);

        // 2. Net plane / net posts / net crossing: clear iff both > +net_slab or both < -net_slab
        if self.has_net {
            let pos_clear = p0.x.gt_mask(self.net_slab) & p1.x.gt_mask(self.net_slab);
            let neg_clear = p0.x.lt_mask(self.neg_net_slab) & p1.x.lt_mask(self.neg_net_slab);
            slow |= (!(pos_clear | neg_clear)) & 0xF;
        }

        // 3. Containment box: |p1.x| > cx || |p1.z| > cz || p1.y > cy
        let abs_p1x = p1.x.abs();
        let abs_p1z = p1.z.abs();
        slow |= abs_p1x.gt_mask(self.contain_x)
            | abs_p1z.gt_mask(self.contain_z)
            | p1.y.gt_mask(self.contain_y);

        // 4. Optional arena structures (Padel enclosure, Basketball hoop/backboard, Soccer/NFL goal)
        if self.has_enclosure {
            let abs_p0x = p0.x.abs();
            let abs_p0z = p0.z.abs();
            slow |= abs_p0x.ge_mask(self.enc_safe_x)
                | abs_p1x.ge_mask(self.enc_safe_x)
                | abs_p0z.ge_mask(self.enc_safe_z)
                | abs_p1z.ge_mask(self.enc_safe_z);
        }
        if self.has_hoop {
            let abs_p0x = p0.x.abs();
            slow |= abs_p0x.ge_mask(self.hoop_safe_x) | abs_p1x.ge_mask(self.hoop_safe_x);
        }
        if self.has_goal {
            let abs_p0x = p0.x.abs();
            slow |= abs_p0x.ge_mask(self.goal_safe_x) | abs_p1x.ge_mask(self.goal_safe_x);
        }

        slow & 0xF
    }
}

/// Lane-wise equivalent of the scalar sphere lift calculation.
#[inline(always)]
fn sphere_magnus_coeff_x4(
    ball: &BallSpec,
    cross_y: Fixed64x4,
    w_norm: Fixed64x4,
    v_norm: Fixed64x4,
    active: u8,
) -> Fixed64x4 {
    let denom = w_norm
        .mul_scalar(ball.radius_m)
        .add(v_norm.mul_scalar(ball.magnus_spin_floor));
    let safe_denom = Fixed64x4::select(active, denom, Fixed64x4::ONE);
    let ratio = v_norm.div(safe_denom);
    let mut lift_scale = Fixed64x4::splat(ball.magnus_k_r);
    if ball.backspin_cl_scale != Fixed64::ONE {
        let backspin = active & cross_y.gt_mask(Fixed64x4::ZERO);
        if backspin != 0 {
            let spin_speed = Fixed64x4::select(backspin, w_norm.mul(v_norm), Fixed64x4::ONE);
            let upward_share = cross_y.div(spin_speed).clamp(Fixed64x4::ZERO, Fixed64x4::ONE);
            let attenuation = Fixed64x4::ONE
                .sub(upward_share.mul_scalar(Fixed64::ONE - ball.backspin_cl_scale));
            lift_scale = Fixed64x4::select(backspin, lift_scale.mul(attenuation), lift_scale);
        }
    }
    Fixed64x4::select(active, lift_scale.mul(ratio), Fixed64x4::ZERO)
}

/// 4-wide SIMD aerodynamic acceleration for `StandardSphere` / `PerforatedPickleball` (5 sports).
#[inline(always)]
fn eval_sphere_accel_x4(
    drag_k: Fixed64,
    ball: &BallSpec,
    vel: Vec3Fixedx4,
    omega: Vec3Fixedx4,
    w_norm: Fixed64x4,
) -> Vec3Fixedx4 {
    let v_norm = vel.norm();
    let eps = Fixed64x4::splat(Fixed64::EPSILON);
    let v_active = v_norm.gt_mask(eps);

    let mut ax = Fixed64x4::ZERO;
    let mut ay = Fixed64x4::NEG_GRAVITY;
    let mut az = Fixed64x4::ZERO;

    if v_active != 0 {
        let drag_scalar = v_norm.mul_scalar(drag_k);
        let drag_v = vel.scale(drag_scalar);
        let mut nax = ax.sub(drag_v.x);
        let mut nay = ay.sub(drag_v.y);
        let mut naz = az.sub(drag_v.z);

        let w_active = v_active & w_norm.gt_mask(eps);
        if w_active != 0 {
            let cross = omega.cross(vel);
            let magnus_coeff = sphere_magnus_coeff_x4(ball, cross.y, w_norm, v_norm, w_active);
            let m_acc = cross.scale(magnus_coeff);
            nax = nax.add(m_acc.x);
            nay = nay.add(m_acc.y);
            naz = naz.add(m_acc.z);
        }

        if v_active == 0xF {
            ax = nax;
            ay = nay;
            az = naz;
        } else {
            ax = Fixed64x4::select(v_active, nax, ax);
            ay = Fixed64x4::select(v_active, nay, ay);
            az = Fixed64x4::select(v_active, naz, az);
        }
    }

    Vec3Fixedx4 {
        x: ax,
        y: ay,
        z: az,
    }
}

/// 4-wide SIMD aerodynamic acceleration for `StandardSphere` / `PerforatedPickleball` when
/// `omega.x == 0` across all 4 lanes (e.g., topspin/backspin + sidespin fan rollouts).
/// Exploits e-graph zero-axis sparsity: `(0, wy, wz) x (vx, vy, vz) = (wy*vz - wz*vy, wz*vx, -wy*vx)`.
#[inline(always)]
fn eval_sphere_accel_yz_spin_x4(
    drag_k: Fixed64,
    ball: &BallSpec,
    vel: Vec3Fixedx4,
    wy: Fixed64x4,
    wz: Fixed64x4,
    w_norm: Fixed64x4,
) -> Vec3Fixedx4 {
    let v_norm = vel.norm();
    let eps = Fixed64x4::splat(Fixed64::EPSILON);
    let v_active = v_norm.gt_mask(eps);

    let mut ax = Fixed64x4::ZERO;
    let mut ay = Fixed64x4::NEG_GRAVITY;
    let mut az = Fixed64x4::ZERO;

    if v_active != 0 {
        let drag_scalar = v_norm.mul_scalar(drag_k);
        let drag_v = vel.scale(drag_scalar);
        let mut nax = ax.sub(drag_v.x);
        let mut nay = ay.sub(drag_v.y);
        let mut naz = az.sub(drag_v.z);

        let w_active = v_active & w_norm.gt_mask(eps);
        if w_active != 0 {
            let cx = wy.mul(vel.z).sub(wz.mul(vel.y));
            let cy = wz.mul(vel.x);
            let magnus_coeff = sphere_magnus_coeff_x4(ball, cy, w_norm, v_norm, w_active);
            let cz = wy.mul(vel.x).neg();
            nax = nax.add(cx.mul(magnus_coeff));
            nay = nay.add(cy.mul(magnus_coeff));
            naz = naz.add(cz.mul(magnus_coeff));
        }

        if v_active == 0xF {
            ax = nax;
            ay = nay;
            az = naz;
        } else {
            ax = Fixed64x4::select(v_active, nax, ax);
            ay = Fixed64x4::select(v_active, nay, ay);
            az = Fixed64x4::select(v_active, naz, az);
        }
    }

    Vec3Fixedx4 {
        x: ax,
        y: ay,
        z: az,
    }
}

/// 4-wide 2D squared norm `wy^2 + wz^2` in Q64.64 -> `Fixed64x4` (skips `0*0` when `wx == 0`).
#[inline(always)]
fn norm_yz_x4(wy: Fixed64x4, wz: Fixed64x4) -> Fixed64x4 {
    if wy.is_all_zero() {
        return wz.abs();
    }
    let sq = |y: i64, z: i64| -> i128 {
        let py = ((y as i128) * (y as i128)) as u128;
        let pz = ((z as i128) * (z as i128)) as u128;
        let s = py + pz;
        if s > i128::MAX as u128 {
            i128::MAX
        } else {
            s as i128
        }
    };
    Fixed64x4::sqrt_q64_64([
        sq(wy.0[0], wz.0[0]),
        sq(wy.0[1], wz.0[1]),
        sq(wy.0[2], wz.0[2]),
        sq(wy.0[3], wz.0[3]),
    ])
}

/// 4-wide lockstep RK4 integrator for `StandardSphere` & `PerforatedPickleball`.
///
/// Exploits e-graph zero-axis spin sparsity (`wx == 0` and pure-Z `wx == wy == 0`) while
/// executing all vector additions, subtractions, comparisons, `FSQRT.2D`/`VSQRTPD`, and
/// `FDIV.2D`/`VDIVPD` across 4 worlds in lockstep.
#[inline(always)]
fn rk4_standard_sphere_x4(
    spec: &SportSpec,
    v0: Vec3Fixedx4,
    w0: Vec3Fixedx4,
    dt: Fixed64,
    half_dt: Fixed64,
    sixth_dt: Fixed64,
) -> (Vec3Fixedx4, Vec3Fixedx4, Vec3Fixedx4) {
    let ball = &spec.ball;
    let drag_k = ball.drag_k_base;
    let neg_decay = -ball.spin_decay_rate;

    if w0.x.is_all_zero() {
        if w0.y.is_all_zero() && w0.z.is_all_zero() {
            let a1 = eval_sphere_accel_x4(
                drag_k,
                ball,
                v0,
                Vec3Fixedx4::ZERO,
                Fixed64x4::ZERO,
            );
            let v2 = v0.add(a1.scale_scalar(half_dt));
            let a2 = eval_sphere_accel_x4(
                drag_k,
                ball,
                v2,
                Vec3Fixedx4::ZERO,
                Fixed64x4::ZERO,
            );
            let v3 = v0.add(a2.scale_scalar(half_dt));
            let a3 = eval_sphere_accel_x4(
                drag_k,
                ball,
                v3,
                Vec3Fixedx4::ZERO,
                Fixed64x4::ZERO,
            );
            let v4 = v0.add(a3.scale_scalar(dt));
            let a4 = eval_sphere_accel_x4(
                drag_k,
                ball,
                v4,
                Vec3Fixedx4::ZERO,
                Fixed64x4::ZERO,
            );
            let dp = v0
                .add(v2.add(v3).scale_two())
                .add(v4)
                .scale_scalar(sixth_dt);
            let dv = a1
                .add(a2.add(a3).scale_two())
                .add(a4)
                .scale_scalar(sixth_dt);
            return (v0.add(dv), Vec3Fixedx4::ZERO, dp);
        }

        // Sparse YZ spin RK4 (exact 100% bit-identical to 3D when wx == 0 across all 4 lanes!)
        let dwy1 = w0.y.mul_scalar(neg_decay);
        let dwz1 = w0.z.mul_scalar(neg_decay);
        let wy2 = w0.y.add(dwy1.mul_scalar(half_dt));
        let wz2 = w0.z.add(dwz1.mul_scalar(half_dt));
        let dwy2 = wy2.mul_scalar(neg_decay);
        let dwz2 = wz2.mul_scalar(neg_decay);
        let wy3 = w0.y.add(dwy2.mul_scalar(half_dt));
        let wz3 = w0.z.add(dwz2.mul_scalar(half_dt));
        let dwy3 = wy3.mul_scalar(neg_decay);
        let dwz3 = wz3.mul_scalar(neg_decay);
        let wy4 = w0.y.add(dwy3.mul_scalar(dt));
        let wz4 = w0.z.add(dwz3.mul_scalar(dt));
        let dwy4 = wy4.mul_scalar(neg_decay);
        let dwz4 = wz4.mul_scalar(neg_decay);
        let dwy = dwy1
            .add(dwy2.add(dwy3).mul_two())
            .add(dwy4)
            .mul_scalar(sixth_dt);
        let dwz = dwz1
            .add(dwz2.add(dwz3).mul_two())
            .add(dwz4)
            .mul_scalar(sixth_dt);
        let w_out = Vec3Fixedx4 {
            x: Fixed64x4::ZERO,
            y: w0.y.add(dwy),
            z: w0.z.add(dwz),
        };
        let wn1 = norm_yz_x4(w0.y, w0.z);
        let wn2 = norm_yz_x4(wy2, wz2);
        let wn3 = norm_yz_x4(wy3, wz3);
        let wn4 = norm_yz_x4(wy4, wz4);

        let a1 = eval_sphere_accel_yz_spin_x4(drag_k, ball, v0, w0.y, w0.z, wn1);
        let v2 = v0.add(a1.scale_scalar(half_dt));
        let a2 = eval_sphere_accel_yz_spin_x4(drag_k, ball, v2, wy2, wz2, wn2);
        let v3 = v0.add(a2.scale_scalar(half_dt));
        let a3 = eval_sphere_accel_yz_spin_x4(drag_k, ball, v3, wy3, wz3, wn3);
        let v4 = v0.add(a3.scale_scalar(dt));
        let a4 = eval_sphere_accel_yz_spin_x4(drag_k, ball, v4, wy4, wz4, wn4);

        let dp = v0
            .add(v2.add(v3).scale_two())
            .add(v4)
            .scale_scalar(sixth_dt);
        let dv = a1
            .add(a2.add(a3).scale_two())
            .add(a4)
            .scale_scalar(sixth_dt);
        return (v0.add(dv), w_out, dp);
    }

    let dw1 = w0.scale_scalar(neg_decay);
    let w2 = w0.add(dw1.scale_scalar(half_dt));
    let dw2 = w2.scale_scalar(neg_decay);
    let w3 = w0.add(dw2.scale_scalar(half_dt));
    let dw3 = w3.scale_scalar(neg_decay);
    let w4 = w0.add(dw3.scale_scalar(dt));
    let dw4 = w4.scale_scalar(neg_decay);
    let dw = dw1
        .add(dw2.add(dw3).scale_two())
        .add(dw4)
        .scale_scalar(sixth_dt);
    let w_out = w0.add(dw);
    let (wn1, wn2, wn3, wn4) = (w0.norm(), w2.norm(), w3.norm(), w4.norm());

    let a1 = eval_sphere_accel_x4(drag_k, ball, v0, w0, wn1);
    let v2 = v0.add(a1.scale_scalar(half_dt));
    let a2 = eval_sphere_accel_x4(drag_k, ball, v2, w2, wn2);
    let v3 = v0.add(a2.scale_scalar(half_dt));
    let a3 = eval_sphere_accel_x4(drag_k, ball, v3, w3, wn3);
    let v4 = v0.add(a3.scale_scalar(dt));
    let a4 = eval_sphere_accel_x4(drag_k, ball, v4, w4, wn4);

    let dp = v0
        .add(v2.add(v3).scale_two())
        .add(v4)
        .scale_scalar(sixth_dt);
    let dv = a1
        .add(a2.add(a3).scale_two())
        .add(a4)
        .scale_scalar(sixth_dt);
    (v0.add(dv), w_out, dp)
}

/// 4-wide SIMD aerodynamic acceleration for `SoccerDragCrisis` (Soccer FIFA & Volleyball FIVB).
#[inline(always)]
fn eval_drag_crisis_accel_x4(
    spec: &SportSpec,
    vel: Vec3Fixedx4,
    omega: Vec3Fixedx4,
    w_norm: Fixed64x4,
    t_sec: Fixed64x4,
    phase_seed: Fixed64x4,
) -> Vec3Fixedx4 {
    let ball = &spec.ball;
    let v_norm = vel.norm();
    let eps = Fixed64x4::splat(Fixed64::EPSILON);
    let v_active = v_norm.gt_mask(eps);

    let mut ax = Fixed64x4::ZERO;
    let mut ay = Fixed64x4::NEG_GRAVITY;
    let mut az = Fixed64x4::ZERO;

    if v_active != 0 {
        let re = v_norm.mul_scalar(ball.re_factor);
        let t = re
            .sub(Fixed64x4::splat(RE_LOW_FIXED))
            .mul_scalar(INV_RE_SPAN_FIXED)
            .clamp(Fixed64x4::ZERO, Fixed64x4::ONE);
        let smooth = t
            .mul(t)
            .mul(Fixed64x4::splat(Fixed64::THREE).sub(t.mul_two()));
        let cd = Fixed64x4::splat(ball.cd_base)
            .lerp(Fixed64x4::splat(ball.cd_broadside), smooth);
        let drag_scalar = cd
            .mul_scalar(ball.half_rho_area_inv_mass)
            .mul(v_norm);
        let drag_v = vel.scale(drag_scalar);
        let mut nax = ax.sub(drag_v.x);
        let mut nay = ay.sub(drag_v.y);
        let mut naz = az.sub(drag_v.z);

        let w_active = v_active & w_norm.gt_mask(eps);
        if w_active != 0 {
            let denom = w_norm
                .mul_scalar(ball.radius_m)
                .add(v_norm.mul_scalar(MAGNUS_SPIN_RATIO_FLOOR));
            let safe_denom = Fixed64x4::select(w_active, denom, Fixed64x4::ONE);
            let ratio = v_norm.div(safe_denom);
            let magnus_coeff = Fixed64x4::select(
                w_active,
                ratio.mul_scalar(ball.magnus_k_r),
                Fixed64x4::ZERO,
            );
            let m_acc = omega.cross(vel).scale(magnus_coeff);
            nax = nax.add(m_acc.x);
            nay = nay.add(m_acc.y);
            naz = naz.add(m_acc.z);
        }

        // Deterministic seeded knuckleball / float-serve vortex flutter when |w| < 12 && |v| > 8
        if spec.sport_id == SportId::SoccerFifa || spec.sport_id == SportId::VolleyballFivb {
            let k_mask = v_active
                & w_norm.lt_mask(Fixed64x4::splat(Fixed64::from_int(12)))
                & v_norm.gt_mask(Fixed64x4::splat(Fixed64::from_int(8)));
            if k_mask != 0 {
                let mut acc_k = Vec3Fixedx4 {
                    x: nax,
                    y: nay,
                    z: naz,
                };
                for lane in 0..4 {
                    if (k_mask & (1 << lane)) != 0 {
                        let vl = vel.lane(lane);
                        let vn = v_norm.lane(lane);
                        let inv_v = Fixed64::ONE / vn;
                        let v_hat = vl.scale(inv_v);
                        let freq = ball.knuckle_freq_k * vn;
                        let angle = Fixed64::TAU * freq * t_sec.lane(lane) + phase_seed.lane(lane);
                        let flutter_z = angle.sin();
                        let flutter_y = (angle * KNUCKLE_PHASE_RATIO + Fixed64::ONE).cos();
                        let lat = Vec3Fixed::new(-v_hat.z, Fixed64::ZERO, v_hat.x).normalized();
                        let up = v_hat.cross(lat).normalized();
                        let flutter_amp = ball.half_rho_area_inv_mass * vn * vn * KNUCKLE_AMP_SCALE;
                        let add_v = lat.scale(flutter_z * flutter_amp)
                            + up.scale(flutter_y * flutter_amp * Fixed64::HALF);
                        acc_k.set_lane(lane, acc_k.lane(lane) + add_v);
                    }
                }
                nax = acc_k.x;
                nay = acc_k.y;
                naz = acc_k.z;
            }
        }

        if v_active == 0xF {
            ax = nax;
            ay = nay;
            az = naz;
        } else {
            ax = Fixed64x4::select(v_active, nax, ax);
            ay = Fixed64x4::select(v_active, nay, ay);
            az = Fixed64x4::select(v_active, naz, az);
        }
    }

    Vec3Fixedx4 {
        x: ax,
        y: ay,
        z: az,
    }
}

/// 4-wide lockstep RK4 integrator for `SoccerDragCrisis` (Soccer FIFA & Volleyball FIVB).
#[inline(never)]
fn rk4_drag_crisis_x4(
    spec: &SportSpec,
    v0: Vec3Fixedx4,
    w0: Vec3Fixedx4,
    dt: Fixed64,
    half_dt: Fixed64,
    sixth_dt: Fixed64,
    t_sec: Fixed64x4,
    phase_seed: Fixed64x4,
) -> (Vec3Fixedx4, Vec3Fixedx4, Vec3Fixedx4) {
    let neg_decay = -spec.ball.spin_decay_rate;
    let (w2, w3, w4, w_out, wn1, wn2, wn3, wn4) = if w0.is_all_zero() {
        (
            Vec3Fixedx4::ZERO,
            Vec3Fixedx4::ZERO,
            Vec3Fixedx4::ZERO,
            Vec3Fixedx4::ZERO,
            Fixed64x4::ZERO,
            Fixed64x4::ZERO,
            Fixed64x4::ZERO,
            Fixed64x4::ZERO,
        )
    } else {
        let dw1 = w0.scale_scalar(neg_decay);
        let w2 = w0.add(dw1.scale_scalar(half_dt));
        let dw2 = w2.scale_scalar(neg_decay);
        let w3 = w0.add(dw2.scale_scalar(half_dt));
        let dw3 = w3.scale_scalar(neg_decay);
        let w4 = w0.add(dw3.scale_scalar(dt));
        let dw4 = w4.scale_scalar(neg_decay);
        let dw = dw1
            .add(dw2.add(dw3).scale_two())
            .add(dw4)
            .scale_scalar(sixth_dt);
        (w2, w3, w4, w0.add(dw), w0.norm(), w2.norm(), w3.norm(), w4.norm())
    };

    let a1 = eval_drag_crisis_accel_x4(spec, v0, w0, wn1, t_sec, phase_seed);
    let v2 = v0.add(a1.scale_scalar(half_dt));
    let a2 = eval_drag_crisis_accel_x4(spec, v2, w2, wn2, t_sec, phase_seed);
    let v3 = v0.add(a2.scale_scalar(half_dt));
    let a3 = eval_drag_crisis_accel_x4(spec, v3, w3, wn3, t_sec, phase_seed);
    let v4 = v0.add(a3.scale_scalar(dt));
    let a4 = eval_drag_crisis_accel_x4(spec, v4, w4, wn4, t_sec, phase_seed);

    let dp = v0
        .add(v2.add(v3).scale_two())
        .add(v4)
        .scale_scalar(sixth_dt);
    let dv = a1
        .add(a2.add(a3).scale_two())
        .add(a4)
        .scale_scalar(sixth_dt);
    (v0.add(dv), w_out, dp)
}

/// 4-wide SIMD aerodynamic & gyroscopic derivative for `FootballProlate` (American Football NFL).
#[inline(always)]
fn eval_prolate_deriv_x4(
    spec: &SportSpec,
    vel: Vec3Fixedx4,
    omega: Vec3Fixedx4,
    w_norm: Fixed64x4,
    ori: Vec3Fixedx4,
) -> (Vec3Fixedx4, Vec3Fixedx4) {
    let ball = &spec.ball;
    let v_norm = vel.norm();
    let eps = Fixed64x4::splat(Fixed64::EPSILON);
    let v_active = v_norm.gt_mask(eps);

    let mut ax = Fixed64x4::ZERO;
    let mut ay = Fixed64x4::NEG_GRAVITY;
    let mut az = Fixed64x4::ZERO;
    let mut dori = Vec3Fixedx4::ZERO;

    if v_active != 0 {
        let safe_vn = Fixed64x4::select(v_active, v_norm, Fixed64x4::ONE);
        let inv_v = Fixed64x4::ONE.div(safe_vn);
        let cos_a = ori.dot(vel).mul(inv_v).abs().min(Fixed64x4::ONE);
        let cos2 = cos_a.mul(cos_a);
        let sin2 = Fixed64x4::ONE.sub(cos2);
        let drag_scalar = cos2
            .mul_scalar(ball.drag_k_base)
            .add(sin2.mul_scalar(ball.drag_k_broadside))
            .mul(v_norm);
        let drag_v = vel.scale(drag_scalar);
        let mut nax = ax.sub(drag_v.x);
        let mut nay = ay.sub(drag_v.y);
        let mut naz = az.sub(drag_v.z);

        let w_active = v_active & w_norm.gt_mask(eps);
        if w_active != 0 {
            let denom = w_norm
                .mul_scalar(ball.radius_m)
                .add(v_norm.mul_scalar(MAGNUS_SPIN_RATIO_FLOOR));
            let safe_denom = Fixed64x4::select(w_active, denom, Fixed64x4::ONE);
            let magnus_coeff = Fixed64x4::select(
                w_active,
                v_norm.div(safe_denom).mul_scalar(ball.magnus_k_r),
                Fixed64x4::ZERO,
            );
            let m_acc = omega.cross(vel).scale(magnus_coeff);
            nax = nax.add(m_acc.x);
            nay = nay.add(m_acc.y);
            naz = naz.add(m_acc.z);
        }

        // Football gyroscopic spiral stability & precession (reuses inv_v!)
        let v_hat = vel.scale(inv_v);
        let axial_spin = omega.dot(ori).abs();
        let align_vec = v_hat.sub(ori);
        let precess_vec = ori.cross(v_hat);
        let high_spin = Fixed64x4::splat(Fixed64::from_int(25));
        let stability = axial_spin
            .div(axial_spin.add(high_spin))
            .clamp(Fixed64x4::ZERO, Fixed64x4::ONE);
        let align_rate = stability.mul_scalar(PROLATE_ALIGN_RATE);
        let precess_rate = Fixed64x4::ONE
            .sub(stability.mul_scalar(Fixed64::HALF))
            .mul_scalar(PROLATE_PRECESS_RATE);
        let raw_dori = align_vec.scale(align_rate).add(precess_vec.scale(precess_rate));

        if v_active == 0xF {
            ax = nax;
            ay = nay;
            az = naz;
            dori = raw_dori;
        } else {
            ax = Fixed64x4::select(v_active, nax, ax);
            ay = Fixed64x4::select(v_active, nay, ay);
            az = Fixed64x4::select(v_active, naz, az);
            dori = Vec3Fixedx4 {
                x: Fixed64x4::select(v_active, raw_dori.x, Fixed64x4::ZERO),
                y: Fixed64x4::select(v_active, raw_dori.y, Fixed64x4::ZERO),
                z: Fixed64x4::select(v_active, raw_dori.z, Fixed64x4::ZERO),
            };
        }
    }

    (
        Vec3Fixedx4 {
            x: ax,
            y: ay,
            z: az,
        },
        dori,
    )
}

#[inline(always)]
fn normalize_vec3_x4(v: Vec3Fixedx4) -> Vec3Fixedx4 {
    let n = v.norm();
    let pos_mask = n.gt_mask(Fixed64x4::ZERO);
    if pos_mask == 0 {
        return Vec3Fixedx4::ZERO;
    }
    let safe_n = Fixed64x4::select(pos_mask, n, Fixed64x4::ONE);
    let inv = Fixed64x4::ONE.div(safe_n);
    let scaled = v.scale(inv);
    if pos_mask == 0xF {
        scaled
    } else {
        Vec3Fixedx4 {
            x: Fixed64x4::select(pos_mask, scaled.x, Fixed64x4::ZERO),
            y: Fixed64x4::select(pos_mask, scaled.y, Fixed64x4::ZERO),
            z: Fixed64x4::select(pos_mask, scaled.z, Fixed64x4::ZERO),
        }
    }
}

/// 4-wide lockstep RK4 integrator for `FootballProlate` (American Football NFL).
#[inline(never)]
fn rk4_football_prolate_x4(
    spec: &SportSpec,
    v0: Vec3Fixedx4,
    w0: Vec3Fixedx4,
    o0: Vec3Fixedx4,
    dt: Fixed64,
    half_dt: Fixed64,
    sixth_dt: Fixed64,
) -> (Vec3Fixedx4, Vec3Fixedx4, Vec3Fixedx4, Vec3Fixedx4) {
    let neg_decay = -spec.ball.spin_decay_rate;
    let (w2, w3, w4, w_out, wn1, wn2, wn3, wn4) = if w0.is_all_zero() {
        (
            Vec3Fixedx4::ZERO,
            Vec3Fixedx4::ZERO,
            Vec3Fixedx4::ZERO,
            Vec3Fixedx4::ZERO,
            Fixed64x4::ZERO,
            Fixed64x4::ZERO,
            Fixed64x4::ZERO,
            Fixed64x4::ZERO,
        )
    } else {
        let dw1 = w0.scale_scalar(neg_decay);
        let w2 = w0.add(dw1.scale_scalar(half_dt));
        let dw2 = w2.scale_scalar(neg_decay);
        let w3 = w0.add(dw2.scale_scalar(half_dt));
        let dw3 = w3.scale_scalar(neg_decay);
        let w4 = w0.add(dw3.scale_scalar(dt));
        let dw4 = w4.scale_scalar(neg_decay);
        let dw = dw1
            .add(dw2.add(dw3).scale_two())
            .add(dw4)
            .scale_scalar(sixth_dt);
        (w2, w3, w4, w0.add(dw), w0.norm(), w2.norm(), w3.norm(), w4.norm())
    };

    let (a1, do1) = eval_prolate_deriv_x4(spec, v0, w0, wn1, o0);
    let v2 = v0.add(a1.scale_scalar(half_dt));
    let o2 = normalize_vec3_x4(o0.add(do1.scale_scalar(half_dt)));

    let (a2, do2) = eval_prolate_deriv_x4(spec, v2, w2, wn2, o2);
    let v3 = v0.add(a2.scale_scalar(half_dt));
    let o3 = normalize_vec3_x4(o0.add(do2.scale_scalar(half_dt)));

    let (a3, do3) = eval_prolate_deriv_x4(spec, v3, w3, wn3, o3);
    let v4 = v0.add(a3.scale_scalar(dt));
    let o4 = normalize_vec3_x4(o0.add(do3.scale_scalar(dt)));

    let (a4, do4) = eval_prolate_deriv_x4(spec, v4, w4, wn4, o4);

    let dp = v0
        .add(v2.add(v3).scale_two())
        .add(v4)
        .scale_scalar(sixth_dt);
    let dv = a1
        .add(a2.add(a3).scale_two())
        .add(a4)
        .scale_scalar(sixth_dt);
    let do_ = do1
        .add(do2.add(do3).scale_two())
        .add(do4)
        .scale_scalar(sixth_dt);
    let next_o = o0.add(do_);
    let next_n = next_o.norm();
    let keep_mask = next_n.gt_mask(Fixed64x4::splat(Fixed64::EPSILON));
    let safe_n = Fixed64x4::select(keep_mask, next_n, Fixed64x4::ONE);
    let scaled_o = next_o.scale(Fixed64x4::ONE.div(safe_n));
    let new_ori = if keep_mask == 0xF {
        scaled_o
    } else {
        Vec3Fixedx4 {
            x: Fixed64x4::select(keep_mask, scaled_o.x, o0.x),
            y: Fixed64x4::select(keep_mask, scaled_o.y, o0.y),
            z: Fixed64x4::select(keep_mask, scaled_o.z, o0.z),
        }
    };

    (v0.add(dv), w_out, new_ori, dp)
}

/// 4-wide SIMD derivative for `BadmintonShuttle` (BWF Badminton).
#[inline(always)]
fn eval_badminton_shuttle_deriv_x4(
    spec: &SportSpec,
    vel: Vec3Fixedx4,
    ori: Vec3Fixedx4,
) -> (Vec3Fixedx4, Vec3Fixedx4) {
    let ball = &spec.ball;
    let v_norm = vel.norm();
    let eps = Fixed64x4::splat(Fixed64::EPSILON);
    let v_active = v_norm.gt_mask(eps);

    let mut ax = Fixed64x4::ZERO;
    let mut ay = Fixed64x4::NEG_GRAVITY;
    let mut az = Fixed64x4::ZERO;
    let mut dori = Vec3Fixedx4::ZERO;

    if v_active != 0 {
        let safe_vn = Fixed64x4::select(v_active, v_norm, Fixed64x4::ONE);
        let inv_v = Fixed64x4::ONE.div(safe_vn);
        let v_hat = vel.scale(inv_v);
        let align = ori
            .dot(v_hat)
            .clamp(Fixed64x4::splat(Fixed64::NEG_ONE), Fixed64x4::ONE);
        let misalign = Fixed64x4::ONE
            .sub(align)
            .clamp(Fixed64x4::ZERO, Fixed64x4::ONE);
        let drag_k = Fixed64x4::splat(ball.drag_k_base)
            .lerp(Fixed64x4::splat(ball.drag_k_broadside), misalign);
        let drag_v = vel.scale(drag_k.mul(v_norm));
        let nax = ax.sub(drag_v.x);
        let nay = ay.sub(drag_v.y);
        let naz = az.sub(drag_v.z);
        let mut raw_dori = v_hat.sub(ori).scale_scalar(SHUTTLE_FLIP_RATE);

        let kick_mask = v_active & align.lt_mask(Fixed64x4::splat(SHUTTLE_ANTI_ALIGN_THRESH));
        if kick_mask != 0 {
            for lane in 0..4 {
                if (kick_mask & (1 << lane)) != 0 {
                    let vh = v_hat.lane(lane);
                    let perp = Vec3Fixed::new(vh.z, Fixed64::ZERO, -vh.x);
                    let kick_dir = if perp.norm() > Fixed64::EPSILON {
                        perp.normalized()
                    } else {
                        Vec3Fixed::UNIT_X
                    };
                    raw_dori.set_lane(lane, raw_dori.lane(lane) + kick_dir.scale(SHUTTLE_KICK_RATE));
                }
            }
        }

        if v_active == 0xF {
            ax = nax;
            ay = nay;
            az = naz;
            dori = raw_dori;
        } else {
            ax = Fixed64x4::select(v_active, nax, ax);
            ay = Fixed64x4::select(v_active, nay, ay);
            az = Fixed64x4::select(v_active, naz, az);
            dori = Vec3Fixedx4 {
                x: Fixed64x4::select(v_active, raw_dori.x, Fixed64x4::ZERO),
                y: Fixed64x4::select(v_active, raw_dori.y, Fixed64x4::ZERO),
                z: Fixed64x4::select(v_active, raw_dori.z, Fixed64x4::ZERO),
            };
        }
    }

    (
        Vec3Fixedx4 {
            x: ax,
            y: ay,
            z: az,
        },
        dori,
    )
}

/// 4-wide lockstep RK4 integrator for `BadmintonShuttle` (BWF Badminton).
#[inline(never)]
fn rk4_badminton_shuttle_x4(
    spec: &SportSpec,
    v0: Vec3Fixedx4,
    w0: Vec3Fixedx4,
    o0: Vec3Fixedx4,
    dt: Fixed64,
    half_dt: Fixed64,
    sixth_dt: Fixed64,
) -> (Vec3Fixedx4, Vec3Fixedx4, Vec3Fixedx4, Vec3Fixedx4) {
    let neg_decay = -spec.ball.spin_decay_rate;
    let w_out = if w0.is_all_zero() {
        Vec3Fixedx4::ZERO
    } else {
        let dw1 = w0.scale_scalar(neg_decay);
        let w2 = w0.add(dw1.scale_scalar(half_dt));
        let dw2 = w2.scale_scalar(neg_decay);
        let w3 = w0.add(dw2.scale_scalar(half_dt));
        let dw3 = w3.scale_scalar(neg_decay);
        let w4 = w0.add(dw3.scale_scalar(dt));
        let dw4 = w4.scale_scalar(neg_decay);
        let dw = dw1
            .add(dw2.add(dw3).scale_two())
            .add(dw4)
            .scale_scalar(sixth_dt);
        w0.add(dw)
    };

    let (a1, do1) = eval_badminton_shuttle_deriv_x4(spec, v0, o0);
    let v2 = v0.add(a1.scale_scalar(half_dt));
    let o2 = normalize_vec3_x4(o0.add(do1.scale_scalar(half_dt)));

    let (a2, do2) = eval_badminton_shuttle_deriv_x4(spec, v2, o2);
    let v3 = v0.add(a2.scale_scalar(half_dt));
    let o3 = normalize_vec3_x4(o0.add(do2.scale_scalar(half_dt)));

    let (a3, do3) = eval_badminton_shuttle_deriv_x4(spec, v3, o3);
    let v4 = v0.add(a3.scale_scalar(dt));
    let o4 = normalize_vec3_x4(o0.add(do3.scale_scalar(dt)));

    let (a4, do4) = eval_badminton_shuttle_deriv_x4(spec, v4, o4);

    let dp = v0
        .add(v2.add(v3).scale_two())
        .add(v4)
        .scale_scalar(sixth_dt);
    let dv = a1
        .add(a2.add(a3).scale_two())
        .add(a4)
        .scale_scalar(sixth_dt);
    let do_ = do1
        .add(do2.add(do3).scale_two())
        .add(do4)
        .scale_scalar(sixth_dt);
    let next_o = o0.add(do_);
    let next_n = next_o.norm();
    let keep_mask = next_n.gt_mask(Fixed64x4::splat(Fixed64::EPSILON));
    let safe_n = Fixed64x4::select(keep_mask, next_n, Fixed64x4::ONE);
    let scaled_o = next_o.scale(Fixed64x4::ONE.div(safe_n));
    let new_ori = if keep_mask == 0xF {
        scaled_o
    } else {
        Vec3Fixedx4 {
            x: Fixed64x4::select(keep_mask, scaled_o.x, o0.x),
            y: Fixed64x4::select(keep_mask, scaled_o.y, o0.y),
            z: Fixed64x4::select(keep_mask, scaled_o.z, o0.z),
        }
    };

    (v0.add(dv), w_out, new_ori, dp)
}

/// 4-wide SIMD aerodynamic acceleration for `BaseballSeamWake` (MLB Baseball).
#[inline(always)]
fn eval_baseball_seam_wake_accel_x4(
    spec: &SportSpec,
    vel: Vec3Fixedx4,
    omega: Vec3Fixedx4,
    w_norm: Fixed64x4,
    ori: Vec3Fixedx4,
    ssw_k: Fixed64,
) -> Vec3Fixedx4 {
    let ball = &spec.ball;
    let v_norm = vel.norm();
    let eps = Fixed64x4::splat(Fixed64::EPSILON);
    let v_active = v_norm.gt_mask(eps);

    let mut ax = Fixed64x4::ZERO;
    let mut ay = Fixed64x4::NEG_GRAVITY;
    let mut az = Fixed64x4::ZERO;

    if v_active != 0 {
        let safe_vn = Fixed64x4::select(v_active, v_norm, Fixed64x4::ONE);
        let inv_v = Fixed64x4::ONE.div(safe_vn);
        let w_active = v_active & w_norm.gt_mask(eps);
        let s_t = if w_active != 0 {
            let raw_st = w_norm
                .mul_scalar(ball.radius_m)
                .mul(inv_v)
                .mul_scalar(BASEBALL_SPIN_DRAG_NORM)
                .clamp(Fixed64x4::ZERO, Fixed64x4::ONE);
            Fixed64x4::select(w_active, raw_st, Fixed64x4::ZERO)
        } else {
            Fixed64x4::ZERO
        };
        let cd = Fixed64x4::splat(ball.cd_base)
            .lerp(Fixed64x4::splat(ball.cd_broadside), s_t);
        let drag_scalar = cd
            .mul_scalar(ball.half_rho_area_inv_mass)
            .mul(v_norm);
        let drag_v = vel.scale(drag_scalar);
        let mut nax = ax.sub(drag_v.x);
        let mut nay = ay.sub(drag_v.y);
        let mut naz = az.sub(drag_v.z);

        if w_active != 0 {
            let denom = w_norm
                .mul_scalar(ball.radius_m)
                .add(v_norm.mul_scalar(MAGNUS_SPIN_RATIO_FLOOR));
            let safe_denom = Fixed64x4::select(w_active, denom, Fixed64x4::ONE);
            let magnus_coeff = Fixed64x4::select(
                w_active,
                v_norm.div(safe_denom).mul_scalar(ball.magnus_k_r),
                Fixed64x4::ZERO,
            );
            let m_acc = omega.cross(vel).scale(magnus_coeff);
            nax = nax.add(m_acc.x);
            nay = nay.add(m_acc.y);
            naz = naz.add(m_acc.z);

            let v_hat = vel.scale(inv_v);
            let o_dot_v = ori.dot(v_hat);
            let o_perp = ori.sub(v_hat.scale(o_dot_v));
            let spin_denom = w_norm.add(Fixed64x4::splat(BASEBALL_SSW_SPIN_HALF));
            let safe_spin_denom = Fixed64x4::select(w_active, spin_denom, Fixed64x4::ONE);
            let spin_gate = w_norm.div(safe_spin_denom);
            let ssw_raw = v_norm
                .mul_scalar(ssw_k)
                .mul(v_norm)
                .mul(o_dot_v.mul_two().mul(spin_gate));
            let ssw_amp = Fixed64x4::select(w_active, ssw_raw, Fixed64x4::ZERO);
            let ssw_acc = o_perp.scale(ssw_amp);
            nax = nax.add(ssw_acc.x);
            nay = nay.add(ssw_acc.y);
            naz = naz.add(ssw_acc.z);
        }

        if v_active == 0xF {
            ax = nax;
            ay = nay;
            az = naz;
        } else {
            ax = Fixed64x4::select(v_active, nax, ax);
            ay = Fixed64x4::select(v_active, nay, ay);
            az = Fixed64x4::select(v_active, naz, az);
        }
    }

    Vec3Fixedx4 {
        x: ax,
        y: ay,
        z: az,
    }
}

/// 4-wide lockstep RK4 integrator for `BaseballSeamWake` (MLB Baseball).
#[inline(never)]
fn rk4_baseball_seam_wake_x4(
    spec: &SportSpec,
    v0: Vec3Fixedx4,
    w0: Vec3Fixedx4,
    o0: Vec3Fixedx4,
    dt: Fixed64,
    half_dt: Fixed64,
    sixth_dt: Fixed64,
) -> (Vec3Fixedx4, Vec3Fixedx4, Vec3Fixedx4) {
    let neg_decay = -spec.ball.spin_decay_rate;
    let (w2, w3, w4, w_out, wn1, wn2, wn3, wn4) = if w0.is_all_zero() {
        (
            Vec3Fixedx4::ZERO,
            Vec3Fixedx4::ZERO,
            Vec3Fixedx4::ZERO,
            Vec3Fixedx4::ZERO,
            Fixed64x4::ZERO,
            Fixed64x4::ZERO,
            Fixed64x4::ZERO,
            Fixed64x4::ZERO,
        )
    } else {
        let dw1 = w0.scale_scalar(neg_decay);
        let w2 = w0.add(dw1.scale_scalar(half_dt));
        let dw2 = w2.scale_scalar(neg_decay);
        let w3 = w0.add(dw2.scale_scalar(half_dt));
        let dw3 = w3.scale_scalar(neg_decay);
        let w4 = w0.add(dw3.scale_scalar(dt));
        let dw4 = w4.scale_scalar(neg_decay);
        let dw = dw1
            .add(dw2.add(dw3).scale_two())
            .add(dw4)
            .scale_scalar(sixth_dt);
        (w2, w3, w4, w0.add(dw), w0.norm(), w2.norm(), w3.norm(), w4.norm())
    };

    let ssw_k = spec.ball.half_rho_area_inv_mass * BASEBALL_SSW_COEFF;
    let a1 = eval_baseball_seam_wake_accel_x4(spec, v0, w0, wn1, o0, ssw_k);
    let v2 = v0.add(a1.scale_scalar(half_dt));
    let a2 = eval_baseball_seam_wake_accel_x4(spec, v2, w2, wn2, o0, ssw_k);
    let v3 = v0.add(a2.scale_scalar(half_dt));
    let a3 = eval_baseball_seam_wake_accel_x4(spec, v3, w3, wn3, o0, ssw_k);
    let v4 = v0.add(a3.scale_scalar(dt));
    let a4 = eval_baseball_seam_wake_accel_x4(spec, v4, w4, wn4, o0, ssw_k);

    let dp = v0
        .add(v2.add(v3).scale_two())
        .add(v4)
        .scale_scalar(sixth_dt);
    let dv = a1
        .add(a2.add(a3).scale_two())
        .add(a4)
        .scale_scalar(sixth_dt);
    (v0.add(dv), w_out, dp)
}

/// 4-wide SIMD aerodynamic acceleration for `GolfDimple` (USGA / R&A Golf).
#[inline(always)]
fn eval_golf_dimple_accel_x4(
    spec: &SportSpec,
    vel: Vec3Fixedx4,
    omega: Vec3Fixedx4,
    w_norm: Fixed64x4,
) -> Vec3Fixedx4 {
    let ball = &spec.ball;
    let v_norm = vel.norm();
    let eps = Fixed64x4::splat(Fixed64::EPSILON);
    let v_active = v_norm.gt_mask(eps);

    let mut ax = Fixed64x4::ZERO;
    let mut ay = Fixed64x4::NEG_GRAVITY;
    let mut az = Fixed64x4::ZERO;

    if v_active != 0 {
        let re = v_norm.mul_scalar(ball.re_factor);
        let t = re
            .sub(Fixed64x4::splat(GOLF_RE_LOW_FIXED))
            .mul_scalar(GOLF_INV_RE_SPAN_FIXED)
            .clamp(Fixed64x4::ZERO, Fixed64x4::ONE);
        let smooth = t
            .mul(t)
            .mul(Fixed64x4::splat(Fixed64::THREE).sub(t.mul_two()));
        let cd_re = Fixed64x4::splat(ball.cd_base)
            .lerp(Fixed64x4::splat(ball.cd_broadside), smooth);
        let w_active = v_active & w_norm.gt_mask(eps);
        let cd = if w_active != 0 {
            let safe_vn = Fixed64x4::select(v_active, v_norm, Fixed64x4::ONE);
            let spin_ratio = w_norm.mul_scalar(ball.radius_m).div(safe_vn);
            let cd_spin = cd_re.add(
                spin_ratio
                    .min(Fixed64x4::splat(Fixed64::HALF))
                    .mul_scalar(GOLF_SPIN_DRAG_SLOPE),
            );
            Fixed64x4::select(w_active, cd_spin, cd_re)
        } else {
            cd_re
        };
        let drag_scalar = cd
            .mul_scalar(ball.half_rho_area_inv_mass)
            .mul(v_norm);
        let drag_v = vel.scale(drag_scalar);
        let mut nax = ax.sub(drag_v.x);
        let mut nay = ay.sub(drag_v.y);
        let mut naz = az.sub(drag_v.z);

        if w_active != 0 {
            let denom = w_norm
                .mul_scalar(ball.radius_m)
                .add(v_norm.mul_scalar(GOLF_MAGNUS_FLOOR));
            let safe_denom = Fixed64x4::select(w_active, denom, Fixed64x4::ONE);
            let magnus_coeff = Fixed64x4::select(
                w_active,
                v_norm.div(safe_denom).mul_scalar(ball.magnus_k_r),
                Fixed64x4::ZERO,
            );
            let m_acc = omega.cross(vel).scale(magnus_coeff);
            nax = nax.add(m_acc.x);
            nay = nay.add(m_acc.y);
            naz = naz.add(m_acc.z);
        }

        if v_active == 0xF {
            ax = nax;
            ay = nay;
            az = naz;
        } else {
            ax = Fixed64x4::select(v_active, nax, ax);
            ay = Fixed64x4::select(v_active, nay, ay);
            az = Fixed64x4::select(v_active, naz, az);
        }
    }

    Vec3Fixedx4 {
        x: ax,
        y: ay,
        z: az,
    }
}

/// 4-wide lockstep RK4 integrator for `GolfDimple` (USGA / R&A Golf).
#[inline(never)]
fn rk4_golf_dimple_x4(
    spec: &SportSpec,
    v0: Vec3Fixedx4,
    w0: Vec3Fixedx4,
    dt: Fixed64,
    half_dt: Fixed64,
    sixth_dt: Fixed64,
) -> (Vec3Fixedx4, Vec3Fixedx4, Vec3Fixedx4) {
    let neg_decay = -spec.ball.spin_decay_rate;
    let (w2, w3, w4, w_out, wn1, wn2, wn3, wn4) = if w0.is_all_zero() {
        (
            Vec3Fixedx4::ZERO,
            Vec3Fixedx4::ZERO,
            Vec3Fixedx4::ZERO,
            Vec3Fixedx4::ZERO,
            Fixed64x4::ZERO,
            Fixed64x4::ZERO,
            Fixed64x4::ZERO,
            Fixed64x4::ZERO,
        )
    } else {
        let dw1 = w0.scale_scalar(neg_decay);
        let w2 = w0.add(dw1.scale_scalar(half_dt));
        let dw2 = w2.scale_scalar(neg_decay);
        let w3 = w0.add(dw2.scale_scalar(half_dt));
        let dw3 = w3.scale_scalar(neg_decay);
        let w4 = w0.add(dw3.scale_scalar(dt));
        let dw4 = w4.scale_scalar(neg_decay);
        let dw = dw1
            .add(dw2.add(dw3).scale_two())
            .add(dw4)
            .scale_scalar(sixth_dt);
        (w2, w3, w4, w0.add(dw), w0.norm(), w2.norm(), w3.norm(), w4.norm())
    };

    let a1 = eval_golf_dimple_accel_x4(spec, v0, w0, wn1);
    let v2 = v0.add(a1.scale_scalar(half_dt));
    let a2 = eval_golf_dimple_accel_x4(spec, v2, w2, wn2);
    let v3 = v0.add(a2.scale_scalar(half_dt));
    let a3 = eval_golf_dimple_accel_x4(spec, v3, w3, wn3);
    let v4 = v0.add(a3.scale_scalar(dt));
    let a4 = eval_golf_dimple_accel_x4(spec, v4, w4, wn4);

    let dp = v0
        .add(v2.add(v3).scale_two())
        .add(v4)
        .scale_scalar(sixth_dt);
    let dv = a1
        .add(a2.add(a3).scale_two())
        .add(a4)
        .scale_scalar(sixth_dt);
    (v0.add(dv), w_out, dp)
}

/// True iff all active athletes in `world` are completely stationary with zero controls,
/// zero active timers, and zero charge — making `step_athletes` a provable no-op across ticks.
#[inline]
fn is_lane_athletes_idle(world: &WorldState, controls: &[AthleteInput; MAX_ATHLETES]) -> bool {
    let active_n = (world.active_athlete_count as usize).min(MAX_ATHLETES);
    for idx in 0..active_n {
        let a = &world.athletes[idx];
        if !a.active {
            continue;
        }
        let inp = &controls[idx];
        if inp.move_x.raw() != 0
            || inp.move_z.raw() != 0
            || inp.charge_held
            || inp.strike_pressed
            || inp.dive_pressed
            || a.vel.x.raw() != 0
            || a.vel.z.raw() != 0
            || a.dive_timer.raw() != 0
            || a.recovery_timer.raw() != 0
            || a.charging
            || a.sweet_spot_active
        {
            return false;
        }
    }
    true
}

/// True iff no two active athletes overlap within `2 * body_radius_m` (for team-sport fast flight).
#[inline]
fn team_athletes_disjoint(world: &WorldState) -> bool {
    let active_n = (world.active_athlete_count as usize).min(MAX_ATHLETES);
    let min_dist = world.spec.team_physics.body_radius_m + world.spec.team_physics.body_radius_m;
    if min_dist.raw() <= 0 {
        return true;
    }
    let min_dist_sq = (min_dist.raw() as i128) * (min_dist.raw() as i128);
    for i in 0..active_n {
        if !world.athletes[i].active {
            continue;
        }
        for j in (i + 1)..active_n {
            if !world.athletes[j].active {
                continue;
            }
            let dx = world.athletes[j].pos.x - world.athletes[i].pos.x;
            if dx.abs() >= min_dist {
                continue;
            }
            let dz = world.athletes[j].pos.z - world.athletes[i].pos.z;
            if dz.abs() >= min_dist {
                continue;
            }
            let dsq = (dx.raw() as i128) * (dx.raw() as i128)
                + (dz.raw() as i128) * (dz.raw() as i128);
            if dsq < min_dist_sq {
                return false;
            }
        }
    }
    true
}

/// True iff a team-sport world is in pure free-flight state with zero active possession,
/// zero timers, zero live team pass/rebound hooks, and stationary disjoint athletes.
#[inline]
fn is_team_lane_pure_flight(world: &WorldState, controls: &[AthleteInput; MAX_ATHLETES]) -> bool {
    let active_n = (world.active_athlete_count as usize).min(MAX_ATHLETES);
    let live_team_play = world.ball.pass_origin_id != u8::MAX
        || world.ball.touched_rim_or_board
        || (active_n > 2 && world.ball.last_hitter_id != u8::MAX);
    world.ball.carrier_id == u8::MAX
        && world.ball.release_cooldown_ticks == 0
        && world.tackle_cooldown_ticks == 0
        && !live_team_play
        && is_lane_athletes_idle(world, controls)
        && team_athletes_disjoint(world)
}

/// Step 4 independent worlds simultaneously for `steps` ticks using explicit 4-wide Q32.32 SIMD
/// (`ARM64 NEON` / `x86_64 AVX2+FMA`), returning the final tick's `WorldObservation` per lane.
///
/// Guarantees **100% bit-exact Q32.32 FNV-1a parity** with running `step_world` `steps` times
/// on each of the 4 worlds across all 8 sports, all rosters (`1v1..11v11`), and all controls.
pub fn step_4_q32(
    worlds: &mut [WorldState; 4],
    controls: &[[AthleteInput; MAX_ATHLETES]; 4],
    steps: u32,
) -> [WorldObservation; 4] {
    let steps = steps.max(1);
    let spec = worlds[0].spec;
    let sim_hz = worlds[0].sim_hz;

    // Require identical SportSpec & sim_hz across the 4 lanes; fall back cleanly if heterogeneous.
    let homogeneous = worlds[1].spec == spec
        && worlds[2].spec == spec
        && worlds[3].spec == spec
        && worlds[1].sim_hz == sim_hz
        && worlds[2].sim_hz == sim_hz
        && worlds[3].sim_hz == sim_hz;

    if !homogeneous {
        let mut obs = [WorldObservation::default(); 4];
        for lane in 0..4 {
            for _ in 0..steps {
                obs[lane] = step_world(&mut worlds[lane], &controls[lane]);
            }
        }
        return obs;
    }

    let team_enabled = spec.team_physics.enabled;
    if team_enabled {
        // For team sports, use the 4-wide SIMD kernel when all 4 lanes are in pure free flight
        // (zero carries, passes, or overlapping bodies); otherwise run exact scalar multi-body.
        let all_pure = is_team_lane_pure_flight(&worlds[0], &controls[0])
            && is_team_lane_pure_flight(&worlds[1], &controls[1])
            && is_team_lane_pure_flight(&worlds[2], &controls[2])
            && is_team_lane_pure_flight(&worlds[3], &controls[3]);
        if !all_pure {
            let mut obs = [WorldObservation::default(); 4];
            for lane in 0..4 {
                for _ in 0..steps {
                    obs[lane] = step_world(&mut worlds[lane], &controls[lane]);
                }
            }
            return obs;
        }
    }

    let dt = worlds[0].dt;
    let half_dt = worlds[0].half_dt;
    let sixth_dt = worlds[0].sixth_dt;
    let aero_model = spec.ball.aero_model;
    let bounds = BroadPhaseBounds::from_spec(&spec);

    let lane_idle = if team_enabled {
        [true; 4]
    } else {
        [
            is_lane_athletes_idle(&worlds[0], &controls[0]),
            is_lane_athletes_idle(&worlds[1], &controls[1]),
            is_lane_athletes_idle(&worlds[2], &controls[2]),
            is_lane_athletes_idle(&worlds[3], &controls[3]),
        ]
    };
    let any_athlete_active = !(lane_idle[0] && lane_idle[1] && lane_idle[2] && lane_idle[3]);

    // Ultra-tight register-resident loop for the dominant idle StandardSphere/Pickleball batch
    // workload (zero athlete/team/prolate/knuckle branches in the inner loop).
    if !any_athlete_active
        && !team_enabled
        && matches!(
            aero_model,
            AeroModel::StandardSphere | AeroModel::PerforatedPickleball
        )
    {
        return step_4_pure_sphere_idle(worlds, controls, &spec, &bounds, dt, half_dt, sixth_dt, steps);
    }

    // Pack the 4 worlds' hot ball kinematics into 32-byte aligned SoA SIMD registers.
    let mut pos = Vec3Fixedx4::from_vecs([
        worlds[0].ball.pos,
        worlds[1].ball.pos,
        worlds[2].ball.pos,
        worlds[3].ball.pos,
    ]);
    let mut vel = Vec3Fixedx4::from_vecs([
        worlds[0].ball.vel,
        worlds[1].ball.vel,
        worlds[2].ball.vel,
        worlds[3].ball.vel,
    ]);
    let mut omega = Vec3Fixedx4::from_vecs([
        worlds[0].ball.omega,
        worlds[1].ball.omega,
        worlds[2].ball.omega,
        worlds[3].ball.omega,
    ]);
    let mut ori = Vec3Fixedx4::from_vecs([
        worlds[0].ball.orientation,
        worlds[1].ball.orientation,
        worlds[2].ball.orientation,
        worlds[3].ball.orientation,
    ]);
    let mut prev_pos = Vec3Fixedx4::from_vecs([
        worlds[0].prev_ball_pos,
        worlds[1].prev_ball_pos,
        worlds[2].prev_ball_pos,
        worlds[3].prev_ball_pos,
    ]);
    let mut prev_vel = Vec3Fixedx4::from_vecs([
        worlds[0].prev_ball_vel,
        worlds[1].prev_ball_vel,
        worlds[2].prev_ball_vel,
        worlds[3].prev_ball_vel,
    ]);
    let mut prev_had_col = [
        worlds[0].prev_had_collision,
        worlds[1].prev_had_collision,
        worlds[2].prev_had_collision,
        worlds[3].prev_had_collision,
    ];
    let mut ticks = [worlds[0].tick, worlds[1].tick, worlds[2].tick, worlds[3].tick];

    let phase_seed = Fixed64x4([
        ((worlds[0].rng_seed ^ 0x9e37_79b9_7f4a_7c15) & 0xFFFF_FFFF) as i64,
        ((worlds[1].rng_seed ^ 0x9e37_79b9_7f4a_7c15) & 0xFFFF_FFFF) as i64,
        ((worlds[2].rng_seed ^ 0x9e37_79b9_7f4a_7c15) & 0xFFFF_FFFF) as i64,
        ((worlds[3].rng_seed ^ 0x9e37_79b9_7f4a_7c15) & 0xFFFF_FFFF) as i64,
    ]);

    let mut final_obs = [WorldObservation::default(); 4];
    let mut step_obs = [WorldObservation::default(); 4];

    for step_idx in 0..steps {
        let is_last_step = step_idx + 1 == steps;
        prev_pos = pos;
        prev_vel = vel;

        let mut struck_mask: u8 = 0;
        if any_athlete_active {
            for lane in 0..4 {
                if !lane_idle[lane] {
                    step_obs[lane] = WorldObservation::empty(ticks[lane]);
                    worlds[lane].ball.pos = pos.lane(lane);
                    worlds[lane].ball.vel = vel.lane(lane);
                    worlds[lane].ball.omega = omega.lane(lane);
                    worlds[lane].ball.orientation = ori.lane(lane);
                    step_athletes(&mut worlds[lane], &controls[lane], &mut step_obs[lane]);
                    if step_obs[lane].athlete_struck != u8::MAX {
                        struck_mask |= 1 << lane;
                        pos.set_lane(lane, worlds[lane].ball.pos);
                        vel.set_lane(lane, worlds[lane].ball.vel);
                        omega.set_lane(lane, worlds[lane].ball.omega);
                        ori.set_lane(lane, worlds[lane].ball.orientation);
                    }
                }
            }
        }

        // 4-wide SIMD Q32.32 RK4 aerodynamics integration across all 4 worlds in lockstep!
        let (v_rk4, w_rk4, ori_rk4, dp_rk4) = match aero_model {
            AeroModel::StandardSphere | AeroModel::PerforatedPickleball => {
                let (v, w, dp) = rk4_standard_sphere_x4(&spec, vel, omega, dt, half_dt, sixth_dt);
                (v, w, ori, dp)
            }
            AeroModel::SoccerDragCrisis => {
                let t_sec = Fixed64x4([
                    (Fixed64::from_int(ticks[0] as i64) * dt).raw(),
                    (Fixed64::from_int(ticks[1] as i64) * dt).raw(),
                    (Fixed64::from_int(ticks[2] as i64) * dt).raw(),
                    (Fixed64::from_int(ticks[3] as i64) * dt).raw(),
                ]);
                let (v, w, dp) =
                    rk4_drag_crisis_x4(&spec, vel, omega, dt, half_dt, sixth_dt, t_sec, phase_seed);
                (v, w, ori, dp)
            }
            AeroModel::FootballProlate => {
                rk4_football_prolate_x4(&spec, vel, omega, ori, dt, half_dt, sixth_dt)
            }
            AeroModel::BadmintonShuttle => {
                rk4_badminton_shuttle_x4(&spec, vel, omega, ori, dt, half_dt, sixth_dt)
            }
            AeroModel::BaseballSeamWake => {
                let (v, w, dp) =
                    rk4_baseball_seam_wake_x4(&spec, vel, omega, ori, dt, half_dt, sixth_dt);
                (v, w, ori, dp)
            }
            AeroModel::GolfDimple => {
                let (v, w, dp) = rk4_golf_dimple_x4(&spec, vel, omega, dt, half_dt, sixth_dt);
                (v, w, ori, dp)
            }
        };

        let p0 = pos;
        let p1 = p0.add(dp_rk4);
        let slow_mask = bounds.slow_mask(p0, p1);

        if slow_mask == 0 {
            // Fast path: all 4 worlds are in clean open-air flight!
            pos = p1;
            vel = v_rk4;
            omega = w_rk4;
            ori = ori_rk4;
            for lane in 0..4 {
                prev_had_col[lane] = (struck_mask & (1 << lane)) != 0;
                ticks[lane] = ticks[lane].wrapping_add(1);
                if is_last_step {
                    let mut obs = if !lane_idle[lane] {
                        step_obs[lane]
                    } else {
                        WorldObservation::empty(ticks[lane].wrapping_sub(1))
                    };
                    obs.ball_carrier_id = worlds[lane].ball.carrier_id;
                    obs.tick = ticks[lane];
                    final_obs[lane] = obs;
                }
            }
        } else {
            // Selective slow path: ONLY colliding / boundary lanes enter scalar CCD & scoring!
            let mut team_became_active = false;
            for lane in 0..4 {
                if (slow_mask & (1 << lane)) != 0 {
                    let mut obs = if !lane_idle[lane] {
                        step_obs[lane]
                    } else {
                        WorldObservation::empty(ticks[lane])
                    };
                    let w = &mut worlds[lane];
                    w.prev_ball_pos = prev_pos.lane(lane);
                    w.prev_ball_vel = prev_vel.lane(lane);
                    w.ball.pos = p0.lane(lane);
                    w.ball.vel = v_rk4.lane(lane);
                    w.ball.omega = w_rk4.lane(lane);
                    w.ball.orientation = ori_rk4.lane(lane);
                    w.tick = ticks[lane];

                    finish_ball_flight_step(w, &controls[lane], p0.lane(lane), dp_rk4.lane(lane), &mut obs);

                    pos.set_lane(lane, w.ball.pos);
                    vel.set_lane(lane, w.ball.vel);
                    omega.set_lane(lane, w.ball.omega);
                    ori.set_lane(lane, w.ball.orientation);
                    prev_had_col[lane] = w.prev_had_collision;
                    ticks[lane] = ticks[lane].wrapping_add(1);
                    w.tick = ticks[lane];
                    obs.ball_carrier_id = w.ball.carrier_id;
                    obs.tick = ticks[lane];

                    if is_last_step {
                        final_obs[lane] = obs;
                    }
                    if team_enabled
                        && (w.ball.touched_rim_or_board || w.ball.carrier_id != u8::MAX)
                    {
                        team_became_active = true;
                    }
                } else {
                    pos.set_lane(lane, p1.lane(lane));
                    vel.set_lane(lane, v_rk4.lane(lane));
                    omega.set_lane(lane, w_rk4.lane(lane));
                    ori.set_lane(lane, ori_rk4.lane(lane));
                    prev_had_col[lane] = (struck_mask & (1 << lane)) != 0;
                    ticks[lane] = ticks[lane].wrapping_add(1);
                    if is_last_step {
                        let mut obs = if !lane_idle[lane] {
                            step_obs[lane]
                        } else {
                            WorldObservation::empty(ticks[lane].wrapping_sub(1))
                        };
                        obs.ball_carrier_id = worlds[lane].ball.carrier_id;
                        obs.tick = ticks[lane];
                        final_obs[lane] = obs;
                    }
                }
            }

            // If a basketball shot hit rim/backboard in a team-enabled batch, flush registers and
            // run any remaining ticks via exact scalar `step_world` so rebound capture stays exact.
            if team_became_active && !is_last_step {
                for lane in 0..4 {
                    let w = &mut worlds[lane];
                    w.ball.pos = pos.lane(lane);
                    w.ball.vel = vel.lane(lane);
                    w.ball.omega = omega.lane(lane);
                    w.ball.orientation = ori.lane(lane);
                    w.prev_ball_pos = prev_pos.lane(lane);
                    w.prev_ball_vel = prev_vel.lane(lane);
                    w.prev_had_collision = prev_had_col[lane];
                    w.tick = ticks[lane];
                }
                let rem = steps - (step_idx + 1);
                for lane in 0..4 {
                    let mut obs = WorldObservation::default();
                    for _ in 0..rem {
                        obs = step_world(&mut worlds[lane], &controls[lane]);
                    }
                    final_obs[lane] = obs;
                }
                return final_obs;
            }
        }
    }

    // Write final register-resident SoA state cleanly back to the 4 `WorldState` structs.
    for lane in 0..4 {
        let w = &mut worlds[lane];
        w.ball.pos = pos.lane(lane);
        w.ball.vel = vel.lane(lane);
        w.ball.omega = omega.lane(lane);
        w.ball.orientation = ori.lane(lane);
        w.prev_ball_pos = prev_pos.lane(lane);
        w.prev_ball_vel = prev_vel.lane(lane);
        w.prev_had_collision = prev_had_col[lane];
        w.tick = ticks[lane];
    }

    // Avoid unused import warning for `CollisionKind` if referenced only by docs/future checks.
    let _ = CollisionKind::None;
    final_obs
}

/// Tight L1i-resident 4-world SIMD SoA loop for idle-athlete `StandardSphere` /
/// `PerforatedPickleball` rollouts (Tennis, Pickleball, Padel, Table Tennis).
/// Zero per-tick athlete, team-physics, prolate, or knuckleball branches inside the inner loop.
#[allow(clippy::too_many_arguments)]
#[inline(never)]
fn step_4_pure_sphere_idle(
    worlds: &mut [WorldState; 4],
    controls: &[[AthleteInput; MAX_ATHLETES]; 4],
    spec: &SportSpec,
    bounds: &BroadPhaseBounds,
    dt: Fixed64,
    half_dt: Fixed64,
    sixth_dt: Fixed64,
    steps: u32,
) -> [WorldObservation; 4] {
    let mut pos = Vec3Fixedx4::from_vecs([
        worlds[0].ball.pos,
        worlds[1].ball.pos,
        worlds[2].ball.pos,
        worlds[3].ball.pos,
    ]);
    let mut vel = Vec3Fixedx4::from_vecs([
        worlds[0].ball.vel,
        worlds[1].ball.vel,
        worlds[2].ball.vel,
        worlds[3].ball.vel,
    ]);
    let mut omega = Vec3Fixedx4::from_vecs([
        worlds[0].ball.omega,
        worlds[1].ball.omega,
        worlds[2].ball.omega,
        worlds[3].ball.omega,
    ]);
    let mut prev_pos = Vec3Fixedx4::from_vecs([
        worlds[0].prev_ball_pos,
        worlds[1].prev_ball_pos,
        worlds[2].prev_ball_pos,
        worlds[3].prev_ball_pos,
    ]);
    let mut prev_vel = Vec3Fixedx4::from_vecs([
        worlds[0].prev_ball_vel,
        worlds[1].prev_ball_vel,
        worlds[2].prev_ball_vel,
        worlds[3].prev_ball_vel,
    ]);
    let mut prev_had_col = [
        worlds[0].prev_had_collision,
        worlds[1].prev_had_collision,
        worlds[2].prev_had_collision,
        worlds[3].prev_had_collision,
    ];
    let mut ticks = [worlds[0].tick, worlds[1].tick, worlds[2].tick, worlds[3].tick];
    let mut final_obs = [WorldObservation::default(); 4];

    for step_idx in 0..steps {
        let is_last_step = step_idx + 1 == steps;
        prev_pos = pos;
        prev_vel = vel;

        let (v_rk4, w_rk4, dp_rk4) =
            rk4_standard_sphere_x4(spec, vel, omega, dt, half_dt, sixth_dt);

        let p0 = pos;
        let p1 = p0.add(dp_rk4);
        let slow_mask = bounds.slow_mask(p0, p1);

        if slow_mask == 0 {
            pos = p1;
            vel = v_rk4;
            omega = w_rk4;
            prev_had_col = [false; 4];
            for lane in 0..4 {
                ticks[lane] = ticks[lane].wrapping_add(1);
                if is_last_step {
                    let mut obs = WorldObservation::empty(ticks[lane].wrapping_sub(1));
                    obs.ball_carrier_id = worlds[lane].ball.carrier_id;
                    obs.tick = ticks[lane];
                    final_obs[lane] = obs;
                }
            }
        } else {
            for lane in 0..4 {
                if (slow_mask & (1 << lane)) != 0 {
                    let mut obs = WorldObservation::empty(ticks[lane]);
                    let w = &mut worlds[lane];
                    w.prev_ball_pos = prev_pos.lane(lane);
                    w.prev_ball_vel = prev_vel.lane(lane);
                    w.ball.pos = p0.lane(lane);
                    w.ball.vel = v_rk4.lane(lane);
                    w.ball.omega = w_rk4.lane(lane);
                    w.tick = ticks[lane];

                    finish_ball_flight_step(
                        w,
                        &controls[lane],
                        p0.lane(lane),
                        dp_rk4.lane(lane),
                        &mut obs,
                    );

                    pos.set_lane(lane, w.ball.pos);
                    vel.set_lane(lane, w.ball.vel);
                    omega.set_lane(lane, w.ball.omega);
                    prev_had_col[lane] = w.prev_had_collision;
                    ticks[lane] = ticks[lane].wrapping_add(1);
                    w.tick = ticks[lane];
                    obs.ball_carrier_id = w.ball.carrier_id;
                    obs.tick = ticks[lane];
                    if is_last_step {
                        final_obs[lane] = obs;
                    }
                } else {
                    pos.set_lane(lane, p1.lane(lane));
                    vel.set_lane(lane, v_rk4.lane(lane));
                    omega.set_lane(lane, w_rk4.lane(lane));
                    prev_had_col[lane] = false;
                    ticks[lane] = ticks[lane].wrapping_add(1);
                    if is_last_step {
                        let mut obs = WorldObservation::empty(ticks[lane].wrapping_sub(1));
                        obs.ball_carrier_id = worlds[lane].ball.carrier_id;
                        obs.tick = ticks[lane];
                        final_obs[lane] = obs;
                    }
                }
            }
        }
    }

    for lane in 0..4 {
        let w = &mut worlds[lane];
        w.ball.pos = pos.lane(lane);
        w.ball.vel = vel.lane(lane);
        w.ball.omega = omega.lane(lane);
        w.prev_ball_pos = prev_pos.lane(lane);
        w.prev_ball_vel = prev_vel.lane(lane);
        w.prev_had_collision = prev_had_col[lane];
        w.tick = ticks[lane];
    }

    final_obs
}

/// Step an arbitrary slice of worlds in 4-wide SIMD SoA blocks (`step_4_q32`) with exact scalar
/// tail handling for `len % 4` remaining worlds.
pub fn step_4_slice_q32(
    worlds: &mut [WorldState],
    controls: &[[AthleteInput; MAX_ATHLETES]],
    last_obs: &mut [WorldObservation],
    steps: u32,
) {
    let n = worlds.len().min(controls.len()).min(last_obs.len());
    let steps = steps.max(1);
    let mut i = 0usize;
    while i + 4 <= n {
        // SAFETY: `i + 4 <= n`, so slices [i..i+4] have length exactly 4.
        let w4: &mut [WorldState; 4] = (&mut worlds[i..i + 4]).try_into().unwrap();
        let c4: &[[AthleteInput; MAX_ATHLETES]; 4] = (&controls[i..i + 4]).try_into().unwrap();
        let obs4 = step_4_q32(w4, c4, steps);
        last_obs[i..i + 4].copy_from_slice(&obs4);
        i += 4;
    }
    while i < n {
        let mut obs = WorldObservation::default();
        for _ in 0..steps {
            obs = step_world(&mut worlds[i], &controls[i]);
        }
        last_obs[i] = obs;
        i += 1;
    }
}
