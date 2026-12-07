// SPDX-License-Identifier: AGPL-3.0-or-later
//! WebAssembly SIMD128 (`v128`) accelerated Structure-of-Arrays (SoA) reducers with
//! bit-exact scalar fallbacks for native targets and non-SIMD builds.
//!
//! All integer reductions use strictly associative & commutative operations (`wrapping_add`
//! and bitwise XOR over `u64` lanes) so 2-wide `i64x2` SIMD128 execution produces the exact
//! same 64-bit digest as scalar execution across ARM64, x86_64, and wasm32.

use agon::{BallSoaView, Fnv1a64};

/// Returns `true` when compiled for `wasm32` with the `+simd128` target feature active.
#[inline(always)]
pub const fn is_wasm_simd128_compiled() -> bool {
    cfg!(all(target_arch = "wasm32", target_feature = "simd128"))
}

/// Bit-exact `(wrapping_sum, bitwise_xor)` reduction across an `i64` slice.
///
/// On `wasm32` with `+simd128`, processes 2 `i64` lanes per iteration via `v128_load`,
/// `i64x2_add`, and `v128_xor`. Mathematically identical to `reduce_sum_xor_scalar` for all
/// inputs and lengths.
#[inline]
pub fn reduce_sum_xor_i64(slice: &[i64]) -> (u64, u64) {
    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    {
        reduce_sum_xor_i64_wasm_simd128(slice)
    }
    #[cfg(not(all(target_arch = "wasm32", target_feature = "simd128")))]
    {
        reduce_sum_xor_i64_scalar(slice)
    }
}

/// Reference scalar `(wrapping_sum, bitwise_xor)` reduction over `i64` lanes.
#[inline]
pub fn reduce_sum_xor_i64_scalar(slice: &[i64]) -> (u64, u64) {
    let mut sum = 0_u64;
    let mut xor = 0_u64;
    for &v in slice {
        let u = v as u64;
        sum = sum.wrapping_add(u);
        xor ^= u;
    }
    (sum, xor)
}

#[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
#[inline]
fn reduce_sum_xor_i64_wasm_simd128(slice: &[i64]) -> (u64, u64) {
    use core::arch::wasm32::{
        i64x2_add, i64x2_extract_lane, i64x2_splat, v128, v128_load, v128_xor,
    };

    let len = slice.len();
    let pairs = len / 2;
    let ptr = slice.as_ptr();

    let mut vsum: v128 = i64x2_splat(0);
    let mut vxor: v128 = i64x2_splat(0);

    let mut i = 0usize;
    while i < pairs {
        // SAFETY: `i < len / 2`, so `2 * i + 1 < len`; `v128_load` supports unaligned wasm32 loads.
        let chunk = unsafe { v128_load(ptr.add(i * 2) as *const v128) };
        vsum = i64x2_add(vsum, chunk);
        vxor = v128_xor(vxor, chunk);
        i += 1;
    }

    let mut sum =
        (i64x2_extract_lane::<0>(vsum) as u64).wrapping_add(i64x2_extract_lane::<1>(vsum) as u64);
    let mut xor = (i64x2_extract_lane::<0>(vxor) as u64) ^ (i64x2_extract_lane::<1>(vxor) as u64);

    if (len & 1) != 0 {
        let tail = slice[len - 1] as u64;
        sum = sum.wrapping_add(tail);
        xor ^= tail;
    }

    (sum, xor)
}

/// Compute a bit-exact 64-bit FNV-1a kinematics digest over all 9 contiguous SoA ball arrays
/// (`px, py, pz, vx, vy, vz, wx, wy, wz`), accelerated by 2-wide WASM SIMD128 `i64x2` lanes.
pub fn soa_kinematics_digest_i64(soa: &BallSoaView) -> u64 {
    let mut h = Fnv1a64::new();
    h.write_u64(soa.px.len() as u64);
    let arrays: [&[i64]; 9] = [
        &soa.px, &soa.py, &soa.pz, &soa.vx, &soa.vy, &soa.vz, &soa.wx, &soa.wy, &soa.wz,
    ];
    for arr in arrays {
        let (sum, xor) = reduce_sum_xor_i64(arr);
        h.write_u64(sum);
        h.write_u64(xor);
    }
    h.finish()
}

/// Compute total translational speed squared (`sum_i ||v_i||^2` in `(m/s)^2`) across all `N`
/// worlds in a `BallSoaView`, using explicit 2-wide `f64x2` SIMD128 arithmetic on `wasm32`.
pub fn soa_sum_translational_speed_sq_f64(soa: &BallSoaView) -> f64 {
    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    {
        use core::arch::wasm32::{f64x2, f64x2_add, f64x2_extract_lane, f64x2_mul, f64x2_splat};

        let n = soa.vx.len().min(soa.vy.len()).min(soa.vz.len());
        let inv = 1.0_f64 / ((1_u64 << 32) as f64);
        let inv2_v = f64x2_splat(inv * inv);
        let mut acc_v = f64x2_splat(0.0);

        let mut i = 0usize;
        while i + 1 < n {
            let vx = f64x2(soa.vx[i] as f64, soa.vx[i + 1] as f64);
            let vy = f64x2(soa.vy[i] as f64, soa.vy[i + 1] as f64);
            let vz = f64x2(soa.vz[i] as f64, soa.vz[i + 1] as f64);
            let sq = f64x2_add(
                f64x2_add(f64x2_mul(vx, vx), f64x2_mul(vy, vy)),
                f64x2_mul(vz, vz),
            );
            acc_v = f64x2_add(acc_v, f64x2_mul(sq, inv2_v));
            i += 2;
        }

        let mut acc = f64x2_extract_lane::<0>(acc_v) + f64x2_extract_lane::<1>(acc_v);
        if i < n {
            let vx = soa.vx[i] as f64;
            let vy = soa.vy[i] as f64;
            let vz = soa.vz[i] as f64;
            acc += (vx * vx + vy * vy + vz * vz) * (inv * inv);
        }
        acc
    }
    #[cfg(not(all(target_arch = "wasm32", target_feature = "simd128")))]
    {
        soa.sum_translational_speed_sq_f64()
    }
}
