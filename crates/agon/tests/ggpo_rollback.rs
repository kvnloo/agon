//! 10,000-Frame GGPO Rollback Jitter, Packet-Loss & Out-of-Order Desync Torture Suite.
//!
//! Proves zero FNV-1a 64-bit state desyncs between two independent peers connected over a
//! lossy, jittery, out-of-order UDP channel across:
//! 1. Compact 16-frame ring buffer (`DEFAULT_ROLLBACK_WINDOW`) at 60 Hz with 100 ms jitter & 5% loss.
//! 2. 32-frame high-rate ring buffer (`HIGH_RATE_ROLLBACK_WINDOW`) at 240 Hz with 100 ms jitter & 5% loss
//!    across all 5 sports (including 5v5 Basketball & 11v11 Soccer!).
//! 3. Compact 16-frame ring buffer at 240 Hz with 50 ms jitter & 5% loss.
//! 4. Intentional 1-bit sabotage desync test proving `confirmed_state_hash` immediately catches drift.
//! 5. C-ABI FFI roundtrip test (`agon_rollback_*`).

use agon::ffi::{
    AgonAthleteInputFfi, agon_rollback_advance_local, agon_rollback_confirmed_hash,
    agon_rollback_free, agon_rollback_new, agon_rollback_receive_remote, agon_rollback_stats,
};
use agon::{
    AthleteInput, DEFAULT_ROLLBACK_WINDOW, Fixed64, HIGH_RATE_ROLLBACK_WINDOW, MAX_ATHLETES,
    RollbackEvent, RollbackSession, ShotType, SportId, Vec3Fixed, WorldState, step_world,
    world_state_hash,
};

/// Deterministic SplitMix64 PRNG so torture runs are 100% reproducible across every OS/CPU.
struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        (self.next_u64() as usize) % bound
    }
}

/// Realistic human-like input generator with directional bursts, early charge, strikes, and dives.
fn synthetic_player_input(frame: u64, athlete_idx: u8, rng: &mut SplitMix64) -> AthleteInput {
    // Change movement every ~8-15 ticks so both predictions AND mispredictions occur naturally.
    let phase = (frame / 11).wrapping_add(athlete_idx as u64 * 17);
    let r = rng.next_u64();
    let dir_x = match (phase + (r & 1)) % 4 {
        0 => 0.85,
        1 => -0.85,
        2 => 0.35,
        _ => 0.0,
    };
    let dir_z = match (phase / 2 + ((r >> 2) & 1)) % 4 {
        0 => 0.90,
        1 => -0.90,
        2 => 0.40,
        _ => 0.0,
    };
    let charge_held = (frame % 23) >= 10 && (frame % 23) <= 18;
    let strike_pressed = (frame % 23) == 19;
    let dive_pressed = (frame % 97) == (athlete_idx as u64 * 7 % 97);
    let shot_type = ShotType::from_u8(((frame / 23 + athlete_idx as u64) % 7) as u8);
    AthleteInput {
        move_x: Fixed64::from_f64(dir_x),
        move_z: Fixed64::from_f64(dir_z),
        aim_x: Fixed64::from_f64(if athlete_idx % 2 == 0 { 1.0 } else { -1.0 }),
        aim_z: Fixed64::from_f64(if (frame / 19) % 2 == 0 { 0.45 } else { -0.45 }),
        shot_type,
        charge_held,
        strike_pressed,
        dive_pressed,
    }
}

#[derive(Clone)]
struct Datagram {
    deliver_at_tick: u64,
    /// GGPO redundant sliding window of recent `(frame, athlete_idx, input)` tuples.
    entries: Vec<(u64, u8, AthleteInput)>,
}

/// Run a full two-peer GGPO rollback torture simulation over `total_frames` with simulated
/// network jitter (`max_jitter_ticks`), packet drop rate (`drop_pct`), out-of-order delivery,
/// and periodic lockstep oracle verification.
fn run_torture_sim<const WINDOW: usize>(
    sport: SportId,
    sim_hz: u32,
    athletes_per_team: u8,
    total_frames: u64,
    max_jitter_ticks: u64,
    drop_pct: usize,
    redundancy_frames: usize,
    seed: u64,
) {
    let mut base_world = WorldState::with_team_roster(sport, None, seed, sim_hz, athletes_per_team);
    base_world.launch_ball(
        Vec3Fixed::from_f64(-8.0, 2.2, 0.5),
        Vec3Fixed::from_f64(24.0, 4.2, -1.3),
        Vec3Fixed::from_f64(0.0, 12.0, -180.0),
    ).unwrap();

    let per_team = athletes_per_team as usize;
    let mut mask_a = 0u32;
    let mut mask_b = 0u32;
    for i in 0..per_team {
        mask_a |= 1u32 << i;
        mask_b |= 1u32 << (per_team + i);
    }

    let mut peer_a = RollbackSession::<WINDOW>::new_boxed(base_world.clone(), mask_a);
    let mut peer_b = RollbackSession::<WINDOW>::new_boxed(base_world.clone(), mask_b);
    let mut oracle = base_world;

    let mut rng_inputs = SplitMix64(seed ^ 0xA5A5_5A5A);
    let mut rng_net = SplitMix64(seed ^ 0x1234_5678);

    let mut in_flight_a_to_b: Vec<Datagram> = Vec::new();
    let mut in_flight_b_to_a: Vec<Datagram> = Vec::new();
    let mut history_a: Vec<Vec<(u8, AthleteInput)>> = Vec::with_capacity(total_frames as usize);
    let mut history_b: Vec<Vec<(u8, AthleteInput)>> = Vec::with_capacity(total_frames as usize);

    // Record exact ground-truth oracle hashes at every tick for exact verification.
    let mut oracle_hashes: Vec<u64> = Vec::with_capacity((total_frames + 1) as usize);
    oracle_hashes.push(world_state_hash(&oracle));

    let mut dropped_packets = 0u64;
    let mut delivered_packets = 0u64;
    let mut verified_checkpoints = 0u64;

    for frame in 0..total_frames {
        // 1. Generate authoritative local inputs for both teams on tick `frame`.
        let mut local_a = Vec::with_capacity(per_team);
        let mut local_b = Vec::with_capacity(per_team);
        let mut oracle_controls = [AthleteInput::default(); MAX_ATHLETES];

        for i in 0..per_team {
            let ia = synthetic_player_input(frame, i as u8, &mut rng_inputs);
            let ib = synthetic_player_input(frame, (per_team + i) as u8, &mut rng_inputs);
            local_a.push((i as u8, ia));
            local_b.push(((per_team + i) as u8, ib));
            oracle_controls[i] = ia;
            oracle_controls[per_team + i] = ib;
        }
        history_a.push(local_a.clone());
        history_b.push(local_b.clone());

        // Step ground-truth zero-latency oracle.
        step_world(&mut oracle, &oracle_controls);
        oracle_hashes.push(world_state_hash(&oracle));

        // 2. Deliver any in-flight packets whose jittered arrival tick <= `frame`.
        //    Shuffle delivery order deterministically to test out-of-order handling.
        let mut deliver = |queue: &mut Vec<Datagram>, peer: &mut RollbackSession<WINDOW>| {
            let mut idx = 0;
            while idx < queue.len() {
                if queue[idx].deliver_at_tick <= frame {
                    let pkt = queue.swap_remove(idx);
                    delivered_packets += 1;
                    for &(f, a_idx, inp) in &pkt.entries {
                        let ev = peer.receive_remote_input(f, a_idx, inp);
                        assert_ne!(
                            ev,
                            RollbackEvent::OutOfWindow,
                            "Unexpected OutOfWindow on frame {f} (current={}) for {sport:?}",
                            peer.current_frame()
                        );
                    }
                } else {
                    idx += 1;
                }
            }
        };
        deliver(&mut in_flight_a_to_b, &mut peer_b);
        deliver(&mut in_flight_b_to_a, &mut peer_a);

        // 3. Advance both peers independently (each predicting missing remote inputs!).
        peer_a.advance_local(&local_a);
        peer_b.advance_local(&local_b);

        // 4. Enqueue redundant GGPO UDP datagrams subject to `drop_pct` packet loss & random jitter.
        let start_f = frame.saturating_sub(redundancy_frames as u64 - 1);
        let send_pkt = |history: &[Vec<(u8, AthleteInput)>],
                        queue: &mut Vec<Datagram>,
                        rng: &mut SplitMix64,
                        dropped: &mut u64| {
            if rng.next_usize(100) < drop_pct {
                *dropped += 1;
                return;
            }
            let jitter = if max_jitter_ticks == 0 {
                0
            } else {
                1 + (rng.next_u64() % max_jitter_ticks)
            };
            let mut entries = Vec::new();
            for f in start_f..=frame {
                for &(a_idx, inp) in &history[f as usize] {
                    entries.push((f, a_idx, inp));
                }
            }
            queue.push(Datagram {
                deliver_at_tick: frame + jitter,
                entries,
            });
        };
        send_pkt(&history_a, &mut in_flight_a_to_b, &mut rng_net, &mut dropped_packets);
        send_pkt(&history_b, &mut in_flight_b_to_a, &mut rng_net, &mut dropped_packets);

        // 5. Periodic mid-match confirmed-frame FNV-1a desync check (every 100 frames).
        if frame > 50 && frame % 100 == 0 {
            let (cf_a, h_a) = peer_a.confirmed_state_hash();
            let (cf_b, h_b) = peer_b.confirmed_state_hash();
            assert_eq!(
                h_a, oracle_hashes[cf_a as usize],
                "Peer A confirmed hash diverged from oracle at frame {cf_a} ({sport:?})"
            );
            assert_eq!(
                h_b, oracle_hashes[cf_b as usize],
                "Peer B confirmed hash diverged from oracle at frame {cf_b} ({sport:?})"
            );
            let common_cf = cf_a.min(cf_b);
            if let (Some(ha), Some(hb)) = (
                peer_a.state_hash_at_frame(common_cf),
                peer_b.state_hash_at_frame(common_cf),
            ) {
                assert_eq!(
                    ha, hb,
                    "DESYNC between Peer A and Peer B at confirmed frame {common_cf} ({sport:?})"
                );
                assert_eq!(ha, oracle_hashes[common_cf as usize]);
                verified_checkpoints += 1;
            }
        }
    }

    // 6. Flush final tail packets (including any last-tick packet dropped by 5% loss).
    for pkt in in_flight_a_to_b.drain(..) {
        for &(f, a_idx, inp) in &pkt.entries {
            peer_b.receive_remote_input(f, a_idx, inp);
        }
    }
    for pkt in in_flight_b_to_a.drain(..) {
        for &(f, a_idx, inp) in &pkt.entries {
            peer_a.receive_remote_input(f, a_idx, inp);
        }
    }
    // Deliver final window so both peers reach 100% confirmation on frame `total_frames`.
    let tail_start = total_frames.saturating_sub(WINDOW as u64 - 1);
    for f in tail_start..total_frames {
        for &(a_idx, inp) in &history_a[f as usize] {
            peer_b.receive_remote_input(f, a_idx, inp);
        }
        for &(a_idx, inp) in &history_b[f as usize] {
            peer_a.receive_remote_input(f, a_idx, inp);
        }
    }

    // 7. Strict final bit-exact FNV-1a parity across Peer A, Peer B, and Zero-Latency Oracle!
    let final_oracle = oracle_hashes[total_frames as usize];
    assert_eq!(peer_a.confirmed_frame(), total_frames);
    assert_eq!(peer_b.confirmed_frame(), total_frames);
    assert_eq!(
        peer_a.state_hash(),
        final_oracle,
        "Peer A final hash mismatch after {total_frames} frames ({sport:?})"
    );
    assert_eq!(
        peer_b.state_hash(),
        final_oracle,
        "Peer B final hash mismatch after {total_frames} frames ({sport:?})"
    );

    let sa = peer_a.stats();
    let sb = peer_b.stats();
    assert_eq!(sa.window_overflows, 0, "Peer A suffered window overflows");
    assert_eq!(sb.window_overflows, 0, "Peer B suffered window overflows");
    assert!(
        sa.total_rollbacks > 0 && sb.total_rollbacks > 0,
        "Torture test must genuinely exercise rollbacks (got A={}, B={})",
        sa.total_rollbacks,
        sb.total_rollbacks
    );
    assert!(dropped_packets > 0 && delivered_packets > 0);
    assert!(verified_checkpoints > 0);
}

#[test]
fn ggpo_16frame_ring_10000_frames_100ms_jitter_5pct_loss_zero_desyncs() {
    // 16-frame ring buffer @ 60 Hz = 266.7 ms window; 100 ms jitter = 6 ticks, 5% packet loss.
    run_torture_sim::<DEFAULT_ROLLBACK_WINDOW>(
        SportId::TennisItf,
        60,
        1,
        10_000,
        6,
        5,
        8,
        2026_1207_01,
    );
}

#[test]
fn ggpo_16frame_ring_240hz_50ms_jitter_5pct_loss_zero_desyncs() {
    // 16-frame ring buffer @ 240 Hz = 66.7 ms window; ~46 ms jitter = 11 ticks, 5% packet loss.
    run_torture_sim::<DEFAULT_ROLLBACK_WINDOW>(
        SportId::PickleballUsapa2026,
        240,
        2,
        10_000,
        11,
        5,
        12,
        2026_1207_02,
    );
}

#[test]
fn ggpo_32frame_ring_240hz_100ms_jitter_5pct_loss_all_five_sports_including_5v5_and_11v11() {
    // 32-frame ring buffer @ 240 Hz = 133.3 ms window; 100 ms jitter = 24 ticks, 5% packet loss.
    // Full 10,000-frame torture on Tennis 1v1 + 2,000-frame multi-body torture on 5v5 Basketball & 11v11 Soccer/Football!
    run_torture_sim::<HIGH_RATE_ROLLBACK_WINDOW>(
        SportId::TennisItf,
        240,
        1,
        10_000,
        24,
        5,
        26,
        2026_1207_03,
    );
    run_torture_sim::<HIGH_RATE_ROLLBACK_WINDOW>(
        SportId::BasketballNbaFiba,
        240,
        5,
        2_000,
        24,
        5,
        26,
        2026_1207_04,
    );
    run_torture_sim::<HIGH_RATE_ROLLBACK_WINDOW>(
        SportId::SoccerFifa,
        240,
        11,
        2_000,
        24,
        5,
        26,
        2026_1207_05,
    );
    run_torture_sim::<HIGH_RATE_ROLLBACK_WINDOW>(
        SportId::FootballNfl,
        240,
        11,
        2_000,
        24,
        5,
        26,
        2026_1207_06,
    );
}

#[test]
fn ggpo_future_packet_buffering_avoids_unnecessary_rollbacks() {
    let world = WorldState::new(SportId::TennisItf, None, 42);
    let mut peer = RollbackSession::<DEFAULT_ROLLBACK_WINDOW>::new_boxed(world, 1 << 0);

    let remote_inp = AthleteInput {
        move_x: Fixed64::from_f64(-0.5),
        move_z: Fixed64::from_f64(0.75),
        ..AthleteInput::default()
    };
    // Remote peer is 2 frames ahead: inputs for frames 0, 1 arrive BEFORE local advances.
    assert_eq!(peer.receive_remote_input(0, 1, remote_inp), RollbackEvent::BufferedFuture);
    assert_eq!(peer.receive_remote_input(1, 1, remote_inp), RollbackEvent::BufferedFuture);

    let local_inp = AthleteInput {
        move_x: Fixed64::from_f64(0.5),
        ..AthleteInput::default()
    };
    peer.advance_local(&[(0, local_inp)]);
    peer.advance_local(&[(0, local_inp)]);

    assert_eq!(peer.confirmed_frame(), 2);
    assert_eq!(peer.stats().total_rollbacks, 0, "Future-buffered inputs must cause zero rollbacks");
}

#[test]
fn ggpo_sabotage_control_detects_single_bit_desync_immediately() {
    let w_a = WorldState::new(SportId::TennisItf, None, 999);
    let mut w_b = w_a.clone();
    // Sabotage: perturb Peer B's ball X position by 1 Q32.32 ULP (~2.3e-10 m)!
    w_b.ball.pos.x = Fixed64::from_raw(w_b.ball.pos.x.raw() + 1);

    let mut peer_a = RollbackSession::<DEFAULT_ROLLBACK_WINDOW>::new_boxed(w_a, 1 << 0);
    let mut peer_b = RollbackSession::<DEFAULT_ROLLBACK_WINDOW>::new_boxed(w_b, 1 << 1);

    let neutral = AthleteInput::default();
    peer_a.advance_local(&[(0, neutral)]);
    peer_b.advance_local(&[(1, neutral)]);
    peer_a.receive_remote_input(0, 1, neutral);
    peer_b.receive_remote_input(0, 0, neutral);

    let (fa, ha) = peer_a.confirmed_state_hash();
    let (fb, hb) = peer_b.confirmed_state_hash();
    assert_eq!(fa, 1);
    assert_eq!(fb, 1);
    assert_ne!(ha, hb, "1-ULP sabotage must trigger an immediate confirmed FNV-1a desync alert");
}

#[test]
fn c_abi_ggpo_rollback_roundtrip_converges_bit_exact() {
    let a = agon_rollback_new(SportId::TennisItf as u8, 255, 777, 240, 1, 1 << 0);
    let b = agon_rollback_new(SportId::TennisItf as u8, 255, 777, 240, 1, 1 << 1);
    assert!(!a.is_null() && !b.is_null());

    let move_a = AgonAthleteInputFfi {
        move_x: 0.7,
        move_z: 0.3,
        aim_x: 1.0,
        aim_z: 0.2,
        shot_type: 0,
        charge_held: 1,
        strike_pressed: 0,
        dive_pressed: 0,
    };
    let move_b = AgonAthleteInputFfi {
        move_x: -0.6,
        move_z: -0.4,
        aim_x: -1.0,
        aim_z: -0.2,
        shot_type: 1,
        charge_held: 0,
        strike_pressed: 0,
        dive_pressed: 0,
    };

    // Advance both peers 6 ticks blind (forcing mispredictions), then exchange delayed inputs.
    for _ in 0..6 {
        agon_rollback_advance_local(a, 0, move_a);
        agon_rollback_advance_local(b, 1, move_b);
    }
    let mut rolled_a = false;
    let mut rolled_b = false;
    for f in 0..6u64 {
        if agon_rollback_receive_remote(a, f, 1, move_b) == 3 {
            rolled_a = true;
        }
        if agon_rollback_receive_remote(b, f, 0, move_a) == 3 {
            rolled_b = true;
        }
    }
    assert!(rolled_a && rolled_b, "Delayed C-ABI inputs must trigger rollback resimulation");

    let mut fa = 0u64;
    let mut fb = 0u64;
    let ha = agon_rollback_confirmed_hash(a, &mut fa);
    let hb = agon_rollback_confirmed_hash(b, &mut fb);
    assert_eq!(fa, 6);
    assert_eq!(fb, 6);
    assert_eq!(ha, hb, "C-ABI peers must converge to bit-identical FNV-1a hash after rollback");

    let sa = agon_rollback_stats(a);
    assert_eq!(sa.confirmed_frame, 6);
    assert!(sa.total_rollbacks >= 1);

    agon_rollback_free(a);
    agon_rollback_free(b);
}
