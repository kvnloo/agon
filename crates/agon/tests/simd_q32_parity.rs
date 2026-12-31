// SPDX-License-Identifier: AGPL-3.0-or-later
//! Exhaustive bit-exact differential verification for explicit wide-lane Q32.32 SIMD
//! (`ARM64 NEON`, `x86_64 AVX2+FMA`, and scalar fallback) across all 8 sports.

use agon::{
    AthleteInput, Fixed64, Fixed64x4, MAX_ATHLETES, ShotType, SportId, Vec3Fixed, Vec3Fixedx4,
    WorldBatch, WorldObservation, WorldState, active_simd_q32_backend, div_x4_raw,
    sqrt_q64_64_x4_raw, step_4_q32, step_4_slice_q32, step_world, world_state_hash,
};

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_range(&mut self, lo: f64, hi: f64) -> f64 {
        let u = (self.next_u64() >> 11) as f64 / ((1_u64 << 53) as f64);
        lo + u * (hi - lo)
    }
}

fn launch_for_sport(sport: SportId, lane: usize) -> (Vec3Fixed, Vec3Fixed, Vec3Fixed) {
    let f = (lane as f64) - 1.5;
    match sport {
        SportId::TennisItf => (
            Vec3Fixed::from_f64(-10.5 + 0.4 * f, 2.4 + 0.1 * f, 0.8 * f),
            Vec3Fixed::from_f64(27.0 + f, 2.2 + 0.2 * f, -1.0 + 0.4 * f),
            Vec3Fixed::from_f64(0.0, 4.0 * f, -240.0 + 15.0 * f),
        ),
        SportId::PickleballUsapa2026 => (
            Vec3Fixed::from_f64(-5.8 + 0.2 * f, 1.1, 0.4 * f),
            Vec3Fixed::from_f64(16.0 + 0.5 * f, 4.5, -0.5 + 0.3 * f),
            Vec3Fixed::from_f64(0.0, 2.0 * f, -70.0),
        ),
        SportId::SoccerFifa => (
            Vec3Fixed::from_f64(-22.0 + f, 0.4, -3.0 + f),
            Vec3Fixed::from_f64(26.0 + f, 7.5, 2.8 + 0.5 * f),
            // Mix spinning curl lanes and low-spin knuckleball lanes in the same 4-wide block!
            if lane % 2 == 0 {
                Vec3Fixed::from_f64(0.0, 32.0, 0.0)
            } else {
                Vec3Fixed::from_f64(0.0, 1.5, 0.5)
            },
        ),
        SportId::FootballNfl => (
            Vec3Fixed::from_f64(-30.0 + f, 1.8, 0.5 * f),
            Vec3Fixed::from_f64(24.0 + 0.8 * f, 14.0 + 0.5 * f, 1.2 * f),
            Vec3Fixed::from_f64(45.0 + 3.0 * f, 2.0 * f, 0.0),
        ),
        SportId::BasketballNbaFiba => (
            Vec3Fixed::from_f64(4.5 + 0.3 * f, 2.2, 0.2 * f),
            Vec3Fixed::from_f64(6.4 + 0.2 * f, 7.2 + 0.1 * f, -0.1 * f),
            Vec3Fixed::from_f64(0.0, 0.0, 24.0 + 2.0 * f),
        ),
        SportId::PadelFip => (
            Vec3Fixed::from_f64(7.2 + 0.2 * f, 1.5, 1.8 + 0.4 * f),
            Vec3Fixed::from_f64(18.0 + f, 2.4, 8.0 + 0.6 * f),
            Vec3Fixed::from_f64(0.0, 0.0, -140.0 + 10.0 * f),
        ),
        SportId::TableTennisIttf => (
            Vec3Fixed::from_f64(-1.2 + 0.05 * f, 0.28, 0.1 * f),
            Vec3Fixed::from_f64(14.0 + 0.5 * f, 1.8, -0.4 + 0.2 * f),
            Vec3Fixed::from_f64(0.0, 0.0, -520.0 + 30.0 * f),
        ),
        SportId::VolleyballFivb => (
            Vec3Fixed::from_f64(-8.0 + 0.3 * f, 2.6, 0.4 * f),
            Vec3Fixed::from_f64(15.5 + 0.4 * f, 5.2, -0.3 * f),
            // Mix float-serve drag-crisis lanes and jump-topspin lanes!
            if lane % 2 == 0 {
                Vec3Fixed::from_f64(0.0, 1.2, 0.0)
            } else {
                Vec3Fixed::from_f64(0.0, 0.0, -45.0)
            },
        ),
        SportId::BadmintonBwf => (
            Vec3Fixed::from_f64(-5.8 + 0.2 * f, 2.5, 0.2 * f),
            Vec3Fixed::from_f64(52.0 + 4.0 * f, 22.0 + 2.0 * f, -0.5 * f),
            Vec3Fixed::from_f64(30.0 + 5.0 * f, 0.0, 0.0),
        ),
        SportId::BaseballMlb => (
            Vec3Fixed::from_f64(-18.44 + 0.2 * f, 1.85, 0.1 * f),
            Vec3Fixed::from_f64(41.0 + 1.2 * f, -1.0 + 0.3 * f, 0.4 * f),
            if lane % 2 == 0 {
                Vec3Fixed::from_f64(0.0, 35.0, 240.0)
            } else {
                Vec3Fixed::from_f64(80.0, -60.0, 180.0)
            },
        ),
        SportId::GolfUsga => (
            Vec3Fixed::from_f64(-180.0 + 2.0 * f, 0.05, 0.5 * f),
            Vec3Fixed::from_f64(72.0 + 1.5 * f, 13.5 + 0.8 * f, 0.2 * f),
            if lane % 2 == 0 {
                Vec3Fixed::from_f64(0.0, 0.0, 281.3 + 15.0 * f)
            } else {
                Vec3Fixed::from_f64(0.0, 40.0, 620.0)
            },
        ),
    }
}

#[test]
fn fixed64x4_simd_ops_bit_exact_across_50k_random_and_extreme_boundaries() {
    let backend = active_simd_q32_backend();
    assert!(!backend.is_empty());

    // 1. Exhaustive extreme boundary matrix (0, ±1 ULP, ±1.0, i64::MIN, i64::MAX, half-range)
    let edges: [i64; 14] = [
        0,
        1,
        -1,
        2,
        -2,
        Fixed64::ONE_RAW,
        -Fixed64::ONE_RAW,
        1_i64 << 31,
        -(1_i64 << 31),
        i64::MAX / 2,
        i64::MIN / 2,
        i64::MAX - 1,
        i64::MAX,
        i64::MIN,
    ];

    for (idx, &a0) in edges.iter().enumerate() {
        let a = Fixed64x4([
            a0,
            edges[(idx + 1) % edges.len()],
            edges[(idx + 3) % edges.len()],
            edges[(idx + 7) % edges.len()],
        ]);
        for (jdx, &b0) in edges.iter().enumerate() {
            let b = Fixed64x4([
                b0,
                edges[(jdx + 2) % edges.len()],
                edges[(jdx + 5) % edges.len()],
                edges[(jdx + 9) % edges.len()],
            ]);

            let add = a.add(b);
            let sub = a.sub(b);
            let neg = a.neg();
            let abs = a.abs();
            let mul2 = a.mul_two();
            let mul = a.mul(b);
            let min = a.min(b);
            let max = a.max(b);
            let div = a.div(b);
            let gt = a.gt_mask(b);
            let lt = a.lt_mask(b);
            let ge = a.ge_mask(b);
            let le = a.le_mask(b);

            #[cfg(target_arch = "aarch64")]
            let mul_neon = a.mul_neon_widening(b);

            for lane in 0..4 {
                let fa = a.lane(lane);
                let fb = b.lane(lane);
                assert_eq!(add.lane(lane), fa + fb, "add mismatch on {fa:?}, {fb:?}");
                assert_eq!(sub.lane(lane), fa - fb, "sub mismatch on {fa:?}, {fb:?}");
                assert_eq!(neg.lane(lane), -fa, "neg mismatch on {fa:?}");
                assert_eq!(abs.lane(lane), fa.abs(), "abs mismatch on {fa:?}");
                assert_eq!(
                    mul2.lane(lane),
                    fa.mul(Fixed64::TWO),
                    "mul_two mismatch on {fa:?}"
                );
                assert_eq!(mul.lane(lane), fa * fb, "mul mismatch on {fa:?}, {fb:?}");
                #[cfg(target_arch = "aarch64")]
                assert_eq!(
                    mul_neon.lane(lane),
                    fa * fb,
                    "mul_neon_widening mismatch on {fa:?}, {fb:?}"
                );
                assert_eq!(min.lane(lane), fa.min(fb));
                assert_eq!(max.lane(lane), fa.max(fb));
                assert_eq!(div.lane(lane), fa.div(fb), "div mismatch on {fa:?} / {fb:?}");
                assert_eq!((gt & (1 << lane)) != 0, fa > fb);
                assert_eq!((lt & (1 << lane)) != 0, fa < fb);
                assert_eq!((ge & (1 << lane)) != 0, fa >= fb);
                assert_eq!((le & (1 << lane)) != 0, fa <= fb);
            }
        }
    }

    // 2. 12,500 4-wide randomized trials = 50,000 scalar lanes across full physical domain
    let mut rng = SplitMix64(0xA60_51BD_2026_0007);
    for _ in 0..12_500 {
        let mut a_arr = [Fixed64::ZERO; 4];
        let mut b_arr = [Fixed64::ZERO; 4];
        let mut sq_arr = [0_i128; 4];
        for lane in 0..4 {
            let fa = Fixed64::from_f64(rng.next_range(-10_000.0, 10_000.0));
            let fb = Fixed64::from_f64(rng.next_range(-500.0, 500.0));
            a_arr[lane] = fa;
            b_arr[lane] = fb;
            sq_arr[lane] = (fa.raw() as i128) * (fa.raw() as i128)
                + (fb.raw() as i128) * (fb.raw() as i128);
        }
        let va = Fixed64x4::from_fixed(a_arr);
        let vb = Fixed64x4::from_fixed(b_arr);

        let vadd = va.add(vb);
        let vsub = va.sub(vb);
        let vmul = va.mul(vb);
        let vmul2 = va.mul_two();
        let vdiv = div_x4_raw(a_arr, b_arr);
        let vsqrt = sqrt_q64_64_x4_raw(sq_arr);
        #[cfg(target_arch = "aarch64")]
        let vmul_neon = va.mul_neon_widening(vb);

        for lane in 0..4 {
            assert_eq!(vadd.lane(lane), a_arr[lane] + b_arr[lane]);
            assert_eq!(vsub.lane(lane), a_arr[lane] - b_arr[lane]);
            assert_eq!(vmul.lane(lane), a_arr[lane] * b_arr[lane]);
            assert_eq!(vmul2.lane(lane), a_arr[lane] * Fixed64::TWO);
            #[cfg(target_arch = "aarch64")]
            assert_eq!(vmul_neon.lane(lane), a_arr[lane] * b_arr[lane]);
            assert_eq!(vdiv[lane], a_arr[lane].div_const(b_arr[lane]));
            assert_eq!(vsqrt[lane], Fixed64::sqrt_q64_64(sq_arr[lane]));
        }

        // Vec3Fixedx4 cross product + norm parity
        let v1 = Vec3Fixedx4 {
            x: va,
            y: vb,
            z: va.sub(vb),
        };
        let v2 = Vec3Fixedx4 {
            x: vb,
            y: va.neg(),
            z: va.add(vb),
        };
        let vcross = v1.cross(v2);
        let vnorm = v1.norm();
        for lane in 0..4 {
            assert_eq!(vcross.lane(lane), v1.lane(lane).cross(v2.lane(lane)));
            assert_eq!(vnorm.lane(lane), v1.lane(lane).norm());
        }
    }
}

#[test]
fn step_4_q32_bit_exact_parity_across_all_8_sports_active_controls_and_rates() {
    // 1. All 8 sports, 360 ticks (1.5 s @ 240 Hz), covering bounces, net, walls, rim, goals, drag crisis
    for &sport in &SportId::ALL {
        let mut scalar_w = [
            WorldState::new(sport, None, 0x1001),
            WorldState::new(sport, None, 0x1002),
            WorldState::new(sport, None, 0x1003),
            WorldState::new(sport, None, 0x1004),
        ];
        for lane in 0..4 {
            let (p, v, w) = launch_for_sport(sport, lane);
            scalar_w[lane].launch_ball(p, v, w).unwrap();
        }
        let mut simd_w = scalar_w.clone();
        let idle_ctrl = [[AthleteInput::default(); MAX_ATHLETES]; 4];

        let simd_obs = step_4_q32(&mut simd_w, &idle_ctrl, 360);
        let mut scalar_obs = [WorldObservation::default(); 4];
        for lane in 0..4 {
            for _ in 0..360 {
                scalar_obs[lane] = step_world(&mut scalar_w[lane], &idle_ctrl[lane]);
            }
            assert_eq!(
                world_state_hash(&simd_w[lane]),
                world_state_hash(&scalar_w[lane]),
                "FNV-1a hash diverged on {:?} lane {}",
                sport,
                lane
            );
            assert_eq!(simd_w[lane], scalar_w[lane], "WorldState diverged on {:?}", sport);
            assert_eq!(
                simd_obs[lane], scalar_obs[lane],
                "WorldObservation diverged on {:?}",
                sport
            );
        }

        // 2. Mixed active + idle athlete controls (move, charge, strike, dive)
        let mut active_ctrl = [[AthleteInput::default(); MAX_ATHLETES]; 4];
        active_ctrl[0][0].move_x = Fixed64::from_f64(0.65);
        active_ctrl[0][0].move_z = Fixed64::from_f64(-0.35);
        active_ctrl[0][0].charge_held = true;
        active_ctrl[1][1].move_x = Fixed64::from_f64(-0.45);
        active_ctrl[1][1].strike_pressed = true;
        active_ctrl[1][1].shot_type = ShotType::Topspin;
        active_ctrl[2][0].dive_pressed = true;
        // Lane 3 stays completely idle to test mixed active/idle lane handling!

        let simd_obs_act = step_4_q32(&mut simd_w, &active_ctrl, 120);
        for lane in 0..4 {
            let mut obs = WorldObservation::default();
            for _ in 0..120 {
                obs = step_world(&mut scalar_w[lane], &active_ctrl[lane]);
            }
            assert_eq!(
                world_state_hash(&simd_w[lane]),
                world_state_hash(&scalar_w[lane]),
                "Active-control FNV-1a mismatch on {:?} lane {}",
                sport,
                lane
            );
            assert_eq!(simd_obs_act[lane], obs);
        }
    }

    // 3. Multi-rate clock parity (60, 240, 480, 1000, 2000 Hz) + heterogeneous fallback
    for &hz in &[60_u32, 240, 480, 1000, 2000] {
        let mut s_w = [
            WorldState::with_sim_hz(SportId::TennisItf, None, 1, hz),
            WorldState::with_sim_hz(SportId::TennisItf, None, 2, hz),
            WorldState::with_sim_hz(SportId::TennisItf, None, 3, hz),
            WorldState::with_sim_hz(SportId::TennisItf, None, 4, hz),
        ];
        for lane in 0..4 {
            let (p, v, w) = launch_for_sport(SportId::TennisItf, lane);
            s_w[lane].launch_ball(p, v, w).unwrap();
        }
        let mut v_w = s_w.clone();
        let ctrl = [[AthleteInput::default(); MAX_ATHLETES]; 4];
        step_4_q32(&mut v_w, &ctrl, 180);
        for lane in 0..4 {
            for _ in 0..180 {
                step_world(&mut s_w[lane], &ctrl[lane]);
            }
            assert_eq!(world_state_hash(&v_w[lane]), world_state_hash(&s_w[lane]));
        }
    }

    // Heterogeneous 4-lane block (4 different sports & clocks in one array)
    let mut het_s = [
        WorldState::with_sim_hz(SportId::TennisItf, None, 10, 240),
        WorldState::with_sim_hz(SportId::PadelFip, None, 20, 480),
        WorldState::with_sim_hz(SportId::SoccerFifa, None, 30, 240),
        WorldState::with_sim_hz(SportId::FootballNfl, None, 40, 1000),
    ];
    for lane in 0..4 {
        let sp = het_s[lane].spec.sport_id;
        let (p, v, w) = launch_for_sport(sp, lane);
        het_s[lane].launch_ball(p, v, w).unwrap();
    }
    let mut het_v = het_s.clone();
    let ctrl = [[AthleteInput::default(); MAX_ATHLETES]; 4];
    step_4_q32(&mut het_v, &ctrl, 90);
    for lane in 0..4 {
        for _ in 0..90 {
            step_world(&mut het_s[lane], &ctrl[lane]);
        }
        assert_eq!(world_state_hash(&het_v[lane]), world_state_hash(&het_s[lane]));
    }
}

#[test]
fn team_rosters_odd_batch_sizes_and_1ulp_sabotage_control() {
    // 1. 5v5 Basketball & 11v11 Soccer/Football team batches with live carries & passes
    for &(sport, per_team) in &[
        (SportId::BasketballNbaFiba, 5_u8),
        (SportId::SoccerFifa, 11_u8),
        (SportId::FootballNfl, 11_u8),
    ] {
        let mut s_w = [
            WorldState::with_team_roster(sport, None, 1, 240, per_team),
            WorldState::with_team_roster(sport, None, 2, 240, per_team),
            WorldState::with_team_roster(sport, None, 3, 240, per_team),
            WorldState::with_team_roster(sport, None, 4, 240, per_team),
        ];
        s_w[0].give_ball_possession(0);
        s_w[1].release_pass(
            0,
            Vec3Fixed::UNIT_X,
            Fixed64::from_int(18),
            Fixed64::from_f64(3.0),
            Vec3Fixed::ZERO,
        );
        let (p, v, w) = launch_for_sport(sport, 2);
        s_w[2].launch_ball(p, v, w).unwrap();
        let (p3, v3, w3) = launch_for_sport(sport, 3);
        s_w[3].launch_ball(p3, v3, w3).unwrap();

        let mut v_w = s_w.clone();
        let ctrl = [[AthleteInput::default(); MAX_ATHLETES]; 4];
        step_4_q32(&mut v_w, &ctrl, 120);
        for lane in 0..4 {
            for _ in 0..120 {
                step_world(&mut s_w[lane], &ctrl[lane]);
            }
            assert_eq!(
                world_state_hash(&v_w[lane]),
                world_state_hash(&s_w[lane]),
                "Team batch mismatch on {:?} lane {}",
                sport,
                lane
            );
        }
    }

    // 2. Non-multiple-of-4 batch lengths (1, 2, 3, 4, 5, 7, 13, 33, 64) across all routes
    for &count in &[1_usize, 2, 3, 4, 5, 7, 13, 33, 64] {
        let mut b_scalar = WorldBatch::new(SportId::TennisItf, None, count, 0xCAFE_0000);
        b_scalar.launch_fan(
            Vec3Fixed::from_f64(-10.5, 2.5, 1.0),
            Vec3Fixed::from_f64(28.0, 2.2, -1.2),
            Vec3Fixed::from_f64(0.0, 0.0, -240.0),
        ).unwrap();
        let mut b_tiled = b_scalar.clone();
        let mut b_par = b_scalar.clone();
        let mut b_slice = b_scalar.clone();

        b_scalar.step_scalar(90);
        b_tiled.step_soa_tiled(90, 16);
        b_par.step_parallel(90, 4);
        step_4_slice_q32(
            &mut b_slice.worlds,
            &b_slice.controls,
            &mut b_slice.last_obs,
            90,
        );

        let hs = b_scalar.batch_state_hash();
        assert_eq!(hs, b_tiled.batch_state_hash(), "Tiled mismatch for count={count}");
        assert_eq!(hs, b_par.batch_state_hash(), "Parallel mismatch for count={count}");
        assert_eq!(hs, b_slice.batch_state_hash(), "Slice mismatch for count={count}");

        // Verify SoA packing matches world states across every world in parallel & tiled routes
        for i in 0..count {
            assert_eq!(b_par.soa.px[i], b_scalar.worlds[i].ball.pos.x.raw());
            assert_eq!(b_par.soa.vy[i], b_scalar.worlds[i].ball.vel.y.raw());
            assert_eq!(b_par.soa.wz[i], b_scalar.worlds[i].ball.omega.z.raw());
            assert_eq!(b_tiled.soa.px[i], b_scalar.worlds[i].ball.pos.x.raw());
        }
    }

    // 3. Negative sabotage control: 1-ULP (2^-32 m) perturbation MUST diverge FNV-1a batch hash!
    let mut clean = WorldBatch::new(SportId::TennisItf, None, 8, 0x5AB0_7A6E);
    clean.launch_fan(
        Vec3Fixed::from_f64(-10.5, 2.5, 1.0),
        Vec3Fixed::from_f64(28.0, 2.2, -1.2),
        Vec3Fixed::from_f64(0.0, 0.0, -240.0),
    ).unwrap();
    let mut sabotaged = clean.clone();
    sabotaged.worlds[3].ball.pos.x =
        Fixed64::from_raw(sabotaged.worlds[3].ball.pos.x.raw().wrapping_add(1));

    clean.step_soa_tiled(60, 8);
    sabotaged.step_soa_tiled(60, 8);
    assert_ne!(
        clean.batch_state_hash(),
        sabotaged.batch_state_hash(),
        "1-ULP sabotage control MUST trigger an FNV-1a batch hash divergence!"
    );
}
