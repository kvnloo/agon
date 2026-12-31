//! Zero-dependency native Rust UDP GGPO rollback peer for `agon-relay`.
//!
//! Speaks Agon GGPO Wire Protocol v1 (`AGN1`) over `std::net::UdpSocket`, negotiates
//! canonical `sim_hz` via the Go relay's `negotiate_match_sim_hz`, drives a real
//! Q32.32 `RollbackSession` (32-frame or 64-frame ring buffer) with GGPO prediction-horizon
//! flow control, and emits deterministic JSON metrics for end-to-end verification.

use std::env;
use std::io::ErrorKind;
use std::net::UdpSocket;
use std::time::{Duration, Instant};

use agon::{
    AcceleratorKind, AthleteInput, Fixed64, HIGH_RATE_ROLLBACK_WINDOW, HardwareProfile,
    MAX_ATHLETES, RollbackEvent, RollbackSession, ShotType, SimdTier, SportId, SurfaceKind,
    ULTRA_RATE_ROLLBACK_WINDOW, Vec3Fixed, WorldState, negotiate_match_sim_hz, step_world,
    world_state_hash,
};

const MAGIC: [u8; 4] = *b"AGN1";
const PROTO_VER: u8 = 1;
const HEADER_SIZE: usize = 12;

const MSG_JOIN_QUEUE: u8 = 0x01;
const MSG_QUEUE_ACK: u8 = 0x02;
const MSG_MATCH_START: u8 = 0x03;
const MSG_INPUT_BUNDLE: u8 = 0x04;
const MSG_SYNC_HASH: u8 = 0x05;
const MSG_DESYNC_ALERT: u8 = 0x06;
const MSG_LEAVE: u8 = 0x09;

const BTN_CHARGE: u8 = 1 << 0;
const BTN_STRIKE: u8 = 1 << 1;
const BTN_DIVE: u8 = 1 << 2;

const INPUT_BUNDLE_HDR_SIZE: usize = 38;
const INPUT_ENTRY_SIZE: usize = 44;
const MAX_INPUT_ENTRIES: usize = 64;

#[derive(Clone, Debug)]
struct Config {
    relay: String,
    sport: u8,
    surface: u8,
    athletes_per_team: u8,
    room: String,
    arch_id: u8,
    simd_tier: u8,
    accelerator: u8,
    unified_memory: bool,
    cores: u16,
    display_hz: u32,
    frames: u64,
    redundancy: usize,
    checkpoint_every: u64,
    tick_interval_us: u64,
    captain_only: bool,
    sabotage_ulp: i64,
    nonce: u64,
    verify_negotiate: bool,
    lockstep_oracle: bool,
    oracle_seed: u64,
    oracle_sim_hz: u32,
    oracle_launch: Option<[i64; 9]>,
}

impl Default for Config {
    fn default() -> Self {
        let hw = HardwareProfile::detect();
        Self {
            relay: String::new(),
            sport: SportId::TennisItf as u8,
            surface: 255,
            athletes_per_team: 1,
            room: String::new(),
            arch_id: hw.arch_id,
            simd_tier: hw.simd_tier as u8,
            accelerator: hw.accelerator as u8,
            unified_memory: hw.unified_memory,
            cores: hw.logical_cores,
            display_hz: 240,
            frames: 600,
            redundancy: 12,
            checkpoint_every: 60,
            tick_interval_us: 600,
            captain_only: false,
            sabotage_ulp: 0,
            nonce: 0,
            verify_negotiate: false,
            lockstep_oracle: false,
            oracle_seed: 1,
            oracle_sim_hz: 240,
            oracle_launch: None,
        }
    }
}

fn parse_args() -> Config {
    let mut cfg = Config::default();
    let args: Vec<String> = env::args().skip(1).collect();
    let mut i = 0usize;
    while i < args.len() {
        let k = args[i].as_str();
        let next = |idx: &mut usize| -> String {
            *idx += 1;
            args.get(*idx).cloned().unwrap_or_default()
        };
        match k {
            "--relay" => cfg.relay = next(&mut i),
            "--sport" => cfg.sport = next(&mut i).parse().unwrap_or(0),
            "--surface" => cfg.surface = next(&mut i).parse().unwrap_or(255),
            "--athletes-per-team" => cfg.athletes_per_team = next(&mut i).parse().unwrap_or(1),
            "--room" => cfg.room = next(&mut i),
            "--arch" => cfg.arch_id = next(&mut i).parse().unwrap_or(cfg.arch_id),
            "--simd" => cfg.simd_tier = next(&mut i).parse().unwrap_or(cfg.simd_tier),
            "--accel" => cfg.accelerator = next(&mut i).parse().unwrap_or(cfg.accelerator),
            "--unified" => cfg.unified_memory = next(&mut i) != "0",
            "--cores" => cfg.cores = next(&mut i).parse().unwrap_or(cfg.cores),
            "--display-hz" => cfg.display_hz = next(&mut i).parse().unwrap_or(240),
            "--frames" => cfg.frames = next(&mut i).parse().unwrap_or(600),
            "--redundancy" => cfg.redundancy = next(&mut i).parse().unwrap_or(12),
            "--checkpoint-every" => cfg.checkpoint_every = next(&mut i).parse().unwrap_or(60),
            "--tick-interval-us" => cfg.tick_interval_us = next(&mut i).parse().unwrap_or(600),
            "--captain-only" => cfg.captain_only = true,
            "--sabotage-ulp" => cfg.sabotage_ulp = next(&mut i).parse().unwrap_or(0),
            "--nonce" => cfg.nonce = next(&mut i).parse().unwrap_or(0),
            "--verify-negotiate" => cfg.verify_negotiate = true,
            "--lockstep-oracle" => cfg.lockstep_oracle = true,
            "--seed" => cfg.oracle_seed = next(&mut i).parse().unwrap_or(1),
            "--sim-hz" => cfg.oracle_sim_hz = next(&mut i).parse().unwrap_or(240),
            "--launch-raw" => {
                let raw_s = next(&mut i);
                let vals: Vec<i64> = raw_s
                    .split(',')
                    .filter_map(|s| s.trim().parse::<i64>().ok())
                    .collect();
                if vals.len() == 9 {
                    let mut arr = [0i64; 9];
                    arr.copy_from_slice(&vals);
                    cfg.oracle_launch = Some(arr);
                }
            }
            _ => {}
        }
        i += 1;
    }
    if cfg.nonce == 0 {
        cfg.nonce = (std::process::id() as u64)
            .wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ (cfg.display_hz as u64);
    }
    cfg
}

/// Deterministic, exact-dyadic synthetic athlete input schedule shared identically
/// between native Rust (`agon-relay-peer`) and Node/WASM (`crossplay_e2e.test.mjs`).
fn synthetic_input(frame: u64, athlete_idx: u8, per_team: u8, captain_only: bool) -> AthleteInput {
    let a = athlete_idx as u64;
    if captain_only && (athlete_idx % per_team) != 0 {
        return AthleteInput::default();
    }
    let phase = (frame / 9).wrapping_add(a * 17);
    let mx = match (phase + ((frame / 7) & 1)) % 4 {
        0 => 0.75,
        1 => -0.75,
        2 => 0.25,
        _ => 0.0,
    };
    let mz = match (phase / 2 + ((frame / 11) & 1)) % 4 {
        0 => 0.75,
        1 => -0.75,
        2 => 0.5,
        _ => 0.0,
    };
    let ax = if athlete_idx < per_team { 1.0 } else { -1.0 };
    let az = if (frame / 19) % 2 == 0 { 0.5 } else { -0.5 };
    let shot = ShotType::from_u8(((frame / 23 + a) % 7) as u8);
    let charge_held = (frame % 23) >= 10 && (frame % 23) <= 18;
    let strike_pressed = (frame % 23) == 19;
    let dive_pressed = (frame % 97) == ((a * 7) % 97);

    AthleteInput {
        move_x: Fixed64::from_f64(mx),
        move_z: Fixed64::from_f64(mz),
        aim_x: Fixed64::from_f64(ax),
        aim_z: Fixed64::from_f64(az),
        shot_type: shot,
        charge_held,
        strike_pressed,
        dive_pressed,
    }
}

fn simd_from_u8(v: u8) -> SimdTier {
    match v {
        1 => SimdTier::WasmSimd128,
        2 => SimdTier::ArmNeon,
        3 => SimdTier::ArmNeonDotProd,
        4 => SimdTier::X86Avx2Fma,
        5 => SimdTier::X86Avx512,
        _ => SimdTier::Scalar,
    }
}

fn accel_from_u8(v: u8) -> AcceleratorKind {
    match v {
        1 => AcceleratorKind::AppleMetal,
        2 => AcceleratorKind::VulkanCompute,
        3 => AcceleratorKind::NvidiaCuda,
        4 => AcceleratorKind::AmdRocm,
        5 => AcceleratorKind::WebGpu,
        _ => AcceleratorKind::None,
    }
}

fn put_header(buf: &mut [u8], msg_type: u8, seq: u32) {
    buf[0..4].copy_from_slice(&MAGIC);
    buf[4] = PROTO_VER;
    buf[5] = msg_type;
    buf[6..8].copy_from_slice(&0u16.to_le_bytes());
    buf[8..12].copy_from_slice(&seq.to_le_bytes());
}

fn encode_join_queue(cfg: &Config, seq: u32) -> [u8; 53] {
    let mut buf = [0u8; 53];
    put_header(&mut buf, MSG_JOIN_QUEUE, seq);
    buf[12] = cfg.sport;
    buf[13] = cfg.surface;
    buf[14] = cfg.athletes_per_team;
    buf[15] = cfg.arch_id;
    buf[16] = cfg.simd_tier;
    buf[17] = cfg.accelerator;
    buf[18] = if cfg.unified_memory { 1 } else { 0 };
    buf[19..21].copy_from_slice(&cfg.cores.to_le_bytes());
    buf[21..23].copy_from_slice(&64u16.to_le_bytes());
    buf[23..25].copy_from_slice(&32u16.to_le_bytes());
    buf[25..29].copy_from_slice(&cfg.display_hz.to_le_bytes());
    let rb = cfg.room.as_bytes();
    let copy_len = rb.len().min(16);
    buf[29..29 + copy_len].copy_from_slice(&rb[..copy_len]);
    buf[45..53].copy_from_slice(&cfg.nonce.to_le_bytes());
    buf
}

#[derive(Clone, Debug)]
struct MatchStartMsg {
    match_id: u64,
    session_token: u64,
    seed: u64,
    sport_id: u8,
    surface_id: u8,
    athletes_per_team: u8,
    peer_slot: u8,
    local_mask: u32,
    remote_mask: u32,
    negotiated_sim_hz: u32,
    peer_a_rec_hz: u32,
    peer_b_rec_hz: u32,
    rollback_window: u16,
    launch_raw: [i64; 9],
}

fn decode_match_start(buf: &[u8]) -> Option<MatchStartMsg> {
    if buf.len() != 136 || buf[0..4] != MAGIC || buf[4] != PROTO_VER || buf[5] != MSG_MATCH_START {
        return None;
    }
    let u64_at = |o: usize| -> Option<u64> { Some(u64::from_le_bytes(buf[o..o + 8].try_into().ok()?)) };
    let u32_at = |o: usize| -> Option<u32> { Some(u32::from_le_bytes(buf[o..o + 4].try_into().ok()?)) };
    let u16_at = |o: usize| -> Option<u16> { Some(u16::from_le_bytes(buf[o..o + 2].try_into().ok()?)) };
    let mut launch_raw = [0i64; 9];
    for (idx, slot) in launch_raw.iter_mut().enumerate() {
        *slot = u64_at(64 + idx * 8)? as i64;
    }
    Some(MatchStartMsg {
        match_id: u64_at(12)?,
        session_token: u64_at(20)?,
        seed: u64_at(28)?,
        sport_id: buf[36],
        surface_id: buf[37],
        athletes_per_team: buf[38],
        peer_slot: buf[39],
        local_mask: u32_at(40)?,
        remote_mask: u32_at(44)?,
        negotiated_sim_hz: u32_at(48)?,
        peer_a_rec_hz: u32_at(52)?,
        peer_b_rec_hz: u32_at(56)?,
        rollback_window: u16_at(60)?,
        launch_raw,
    })
}

fn encode_input_bundle(
    seq: u32,
    match_id: u64,
    token: u64,
    sender_slot: u8,
    ack_frame: u64,
    entries: &[(u64, u8, AthleteInput)],
) -> Vec<u8> {
    let count = entries.len().min(MAX_INPUT_ENTRIES);
    let mut buf = vec![0u8; INPUT_BUNDLE_HDR_SIZE + count * INPUT_ENTRY_SIZE];
    put_header(&mut buf, MSG_INPUT_BUNDLE, seq);
    buf[12..20].copy_from_slice(&match_id.to_le_bytes());
    buf[20..28].copy_from_slice(&token.to_le_bytes());
    buf[28] = sender_slot;
    buf[29] = count as u8;
    buf[30..38].copy_from_slice(&ack_frame.to_le_bytes());

    let mut off = INPUT_BUNDLE_HDR_SIZE;
    for &(frame, athlete_idx, inp) in entries.iter().take(count) {
        let mut btns = 0u8;
        if inp.charge_held {
            btns |= BTN_CHARGE;
        }
        if inp.strike_pressed {
            btns |= BTN_STRIKE;
        }
        if inp.dive_pressed {
            btns |= BTN_DIVE;
        }
        buf[off..off + 8].copy_from_slice(&frame.to_le_bytes());
        buf[off + 8] = athlete_idx;
        buf[off + 9] = inp.shot_type as u8;
        buf[off + 10] = btns;
        buf[off + 11] = 0;
        buf[off + 12..off + 20].copy_from_slice(&(inp.move_x.raw() as u64).to_le_bytes());
        buf[off + 20..off + 28].copy_from_slice(&(inp.move_z.raw() as u64).to_le_bytes());
        buf[off + 28..off + 36].copy_from_slice(&(inp.aim_x.raw() as u64).to_le_bytes());
        buf[off + 36..off + 44].copy_from_slice(&(inp.aim_z.raw() as u64).to_le_bytes());
        off += INPUT_ENTRY_SIZE;
    }
    buf
}

fn decode_input_bundle(buf: &[u8]) -> Option<(u64, u64, Vec<(u64, u8, AthleteInput)>)> {
    if buf.len() < INPUT_BUNDLE_HDR_SIZE
        || buf[0..4] != MAGIC
        || buf[4] != PROTO_VER
        || buf[5] != MSG_INPUT_BUNDLE
    {
        return None;
    }
    let match_id = u64::from_le_bytes(buf[12..20].try_into().ok()?);
    let count = buf[29] as usize;
    let ack_frame = u64::from_le_bytes(buf[30..38].try_into().ok()?);
    if count > MAX_INPUT_ENTRIES || buf.len() != INPUT_BUNDLE_HDR_SIZE + count * INPUT_ENTRY_SIZE {
        return None;
    }
    let mut entries = Vec::with_capacity(count);
    let mut off = INPUT_BUNDLE_HDR_SIZE;
    for _ in 0..count {
        let frame = u64::from_le_bytes(buf[off..off + 8].try_into().ok()?);
        let athlete_idx = buf[off + 8];
        let shot_type = ShotType::from_u8(buf[off + 9]);
        let btns = buf[off + 10];
        let mx = i64::from_le_bytes(buf[off + 12..off + 20].try_into().ok()?);
        let mz = i64::from_le_bytes(buf[off + 20..off + 28].try_into().ok()?);
        let ax = i64::from_le_bytes(buf[off + 28..off + 36].try_into().ok()?);
        let az = i64::from_le_bytes(buf[off + 36..off + 44].try_into().ok()?);
        entries.push((
            frame,
            athlete_idx,
            AthleteInput {
                move_x: Fixed64::from_raw(mx),
                move_z: Fixed64::from_raw(mz),
                aim_x: Fixed64::from_raw(ax),
                aim_z: Fixed64::from_raw(az),
                shot_type,
                charge_held: (btns & BTN_CHARGE) != 0,
                strike_pressed: (btns & BTN_STRIKE) != 0,
                dive_pressed: (btns & BTN_DIVE) != 0,
            },
        ));
        off += INPUT_ENTRY_SIZE;
    }
    Some((match_id, ack_frame, entries))
}

fn encode_sync_hash(
    seq: u32,
    match_id: u64,
    token: u64,
    slot: u8,
    confirmed_frame: u64,
    hash: u64,
) -> [u8; 48] {
    let mut buf = [0u8; 48];
    put_header(&mut buf, MSG_SYNC_HASH, seq);
    buf[12..20].copy_from_slice(&match_id.to_le_bytes());
    buf[20..28].copy_from_slice(&token.to_le_bytes());
    buf[28] = slot;
    buf[32..40].copy_from_slice(&confirmed_frame.to_le_bytes());
    buf[40..48].copy_from_slice(&hash.to_le_bytes());
    buf
}

fn decode_desync_alert(buf: &[u8]) -> Option<(u64, u64, u64, u64)> {
    if buf.len() != 44 || buf[0..4] != MAGIC || buf[4] != PROTO_VER || buf[5] != MSG_DESYNC_ALERT {
        return None;
    }
    let match_id = u64::from_le_bytes(buf[12..20].try_into().ok()?);
    let frame = u64::from_le_bytes(buf[20..28].try_into().ok()?);
    let h0 = u64::from_le_bytes(buf[28..36].try_into().ok()?);
    let h1 = u64::from_le_bytes(buf[36..44].try_into().ok()?);
    Some((match_id, frame, h0, h1))
}

fn encode_leave(seq: u32, match_id: u64, token: u64, reason: u8) -> [u8; 29] {
    let mut buf = [0u8; 29];
    put_header(&mut buf, MSG_LEAVE, seq);
    buf[12..20].copy_from_slice(&match_id.to_le_bytes());
    buf[20..28].copy_from_slice(&token.to_le_bytes());
    buf[28] = reason;
    buf
}

fn build_world(
    sport_id: u8,
    surface_id: u8,
    seed: u64,
    sim_hz: u32,
    athletes_per_team: u8,
    launch_raw: [i64; 9],
    sabotage_ulp: i64,
) -> Result<WorldState, agon::LaunchOutsideArena> {
    let sport = SportId::from_u8(sport_id).unwrap_or(SportId::TennisItf);
    let surface = SurfaceKind::from_u8(surface_id);
    let mut world = WorldState::with_team_roster(sport, surface, seed, sim_hz, athletes_per_team);
    world.launch_ball(
        Vec3Fixed::new(
            Fixed64::from_raw(launch_raw[0]),
            Fixed64::from_raw(launch_raw[1]),
            Fixed64::from_raw(launch_raw[2]),
        ),
        Vec3Fixed::new(
            Fixed64::from_raw(launch_raw[3]),
            Fixed64::from_raw(launch_raw[4]),
            Fixed64::from_raw(launch_raw[5]),
        ),
        Vec3Fixed::new(
            Fixed64::from_raw(launch_raw[6]),
            Fixed64::from_raw(launch_raw[7]),
            Fixed64::from_raw(launch_raw[8]),
        ),
    )?;
    if sabotage_ulp != 0 {
        world.ball.pos.x = Fixed64::from_raw(world.ball.pos.x.raw().wrapping_add(sabotage_ulp));
    }
    Ok(world)
}

fn run_verify_negotiate() {
    let cases: [(&str, u8, u8, u8, bool, u16, u32, u8, u8, u8, bool, u16, u32); 10] = [
        ("rig1000_vs_phone120", 2, 5, 3, false, 64, 1000, 1, 3, 2, true, 8, 120),
        ("phone120_vs_rig1000", 1, 3, 2, true, 8, 120, 2, 5, 3, false, 64, 1000),
        ("rig1000_vs_rig1000", 2, 5, 3, false, 64, 1000, 2, 5, 3, false, 64, 1000),
        ("studio240_vs_wasm240", 1, 3, 1, true, 18, 240, 3, 1, 5, false, 4, 240),
        ("studio1000_vs_tablet1000", 1, 3, 1, true, 18, 1000, 1, 2, 2, true, 4, 1000),
        ("rig6000_vs_studio6000", 2, 5, 3, false, 64, 6000, 1, 3, 1, true, 18, 6000),
        ("rig6000_vs_phone2000", 2, 5, 3, false, 64, 6000, 1, 3, 2, true, 8, 2000),
        ("low30hz_vs_60hz", 1, 2, 0, true, 4, 30, 1, 2, 0, true, 4, 60),
        ("u32max_overflow_guard", 2, 5, 3, false, 64, u32::MAX, 1, 3, 1, true, 16, u32::MAX),
        ("wasm120_vs_phone1440", 3, 1, 5, false, 8, 120, 1, 3, 2, true, 8, 1440),
    ];

    print!("[");
    for (idx, c) in cases.iter().enumerate() {
        let hw_a = HardwareProfile {
            arch_id: c.1,
            simd_tier: simd_from_u8(c.2),
            accelerator: accel_from_u8(c.3),
            unified_memory: c.4,
            logical_cores: c.5,
            cache_line_bytes: 64,
            preferred_soa_tile: 32,
        };
        let hw_b = HardwareProfile {
            arch_id: c.7,
            simd_tier: simd_from_u8(c.8),
            accelerator: accel_from_u8(c.9),
            unified_memory: c.10,
            logical_cores: c.11,
            cache_line_bytes: 64,
            preferred_soa_tile: 32,
        };
        let rec_a = hw_a.recommended_sim_hz(c.6);
        let rec_b = hw_b.recommended_sim_hz(c.12);
        let neg = negotiate_match_sim_hz(&hw_a, c.6, &hw_b, c.12);
        if idx > 0 {
            print!(",");
        }
        print!(
            "{{\"name\":\"{}\",\"peer_a\":{{\"hardware\":{{\"arch_id\":{},\"simd_tier\":{},\"accelerator\":{},\"unified_memory\":{},\"logical_cores\":{},\"cache_line_bytes\":64,\"preferred_soa_tile\":32}},\"display_hz\":{}}},\"peer_b\":{{\"hardware\":{{\"arch_id\":{},\"simd_tier\":{},\"accelerator\":{},\"unified_memory\":{},\"logical_cores\":{},\"cache_line_bytes\":64,\"preferred_soa_tile\":32}},\"display_hz\":{}}},\"rust_rec_a\":{},\"rust_rec_b\":{},\"rust_negotiated_sim_hz\":{}}}",
            c.0, c.1, c.2, c.3, c.4, c.5, c.6, c.7, c.8, c.9, c.10, c.11, c.12, rec_a, rec_b, neg
        );
    }
    println!("]");
}

fn run_lockstep_oracle(cfg: &Config) {
    let launch_raw = cfg.oracle_launch.unwrap_or([
        Fixed64::from_f64(-8.0).raw(),
        Fixed64::from_f64(2.25).raw(),
        Fixed64::from_f64(0.5).raw(),
        Fixed64::from_f64(24.0).raw(),
        Fixed64::from_f64(4.25).raw(),
        Fixed64::from_f64(-1.25).raw(),
        0,
        Fixed64::from_f64(12.0).raw(),
        Fixed64::from_f64(-180.0).raw(),
    ]);
    let Ok(mut world) = build_world(
        cfg.sport,
        cfg.surface,
        cfg.oracle_seed,
        cfg.oracle_sim_hz,
        cfg.athletes_per_team,
        launch_raw,
        0,
    ) else {
        eprintln!("ball launch position is outside the arena");
        std::process::exit(1);
    };
    let per_team = cfg.athletes_per_team;
    let active = (per_team as usize * 2).min(MAX_ATHLETES);
    for frame in 0..cfg.frames {
        let mut controls = [AthleteInput::default(); MAX_ATHLETES];
        for a in 0..active {
            controls[a] = synthetic_input(frame, a as u8, per_team, cfg.captain_only);
        }
        step_world(&mut world, &controls);
    }
    let final_hash = world_state_hash(&world);
    println!(
        "{{\"oracle_frames\":{},\"oracle_sim_hz\":{},\"oracle_hash\":\"0x{:016x}\"}}",
        cfg.frames, cfg.oracle_sim_hz, final_hash
    );
}

fn run_session<const WINDOW: usize>(
    sock: &UdpSocket,
    cfg: &Config,
    start: &MatchStartMsg,
    seq: &mut u32,
) {
    let Ok(world) = build_world(
        start.sport_id,
        start.surface_id,
        start.seed,
        start.negotiated_sim_hz,
        start.athletes_per_team,
        start.launch_raw,
        cfg.sabotage_ulp,
    ) else {
        eprintln!("ball launch position is outside the arena");
        std::process::exit(1);
    };
    let mut session = RollbackSession::<WINDOW>::new_boxed(world, start.local_mask);
    let per_team = start.athletes_per_team;
    let local_start = if start.peer_slot == 0 { 0 } else { per_team };

    let max_prediction = (WINDOW as u64).saturating_sub(6).max(4).min(48);
    let max_frames_per_bundle = (MAX_INPUT_ENTRIES / (per_team as usize).max(1))
        .clamp(1, cfg.redundancy.max(1));

    let mut local_history: Vec<Vec<(u8, AthleteInput)>> = Vec::with_capacity(cfg.frames as usize);
    let mut remote_ack_frame: u64 = 0;
    let mut last_sync_frame_sent: u64 = 0;
    let mut desync_alerts: Vec<(u64, u64, u64)> = Vec::new();
    let mut recv_buf = [0u8; 4096];

    let tick_dur = Duration::from_micros(cfg.tick_interval_us.max(50));
    let mut next_tick = Instant::now();
    let mut last_keepalive = Instant::now();
    let mut final_sync_sent = false;
    let mut final_sync_at: Option<Instant> = None;
    let deadline = Instant::now() + Duration::from_secs(30);

    let send_bundle = |sock: &UdpSocket,
                       seq: &mut u32,
                       history: &[Vec<(u8, AthleteInput)>],
                       remote_ack: u64,
                       confirmed_frame: u64| {
        if history.is_empty() {
            return;
        }
        let latest = (history.len() - 1) as u64;
        let redundancy_start = latest.saturating_sub(max_frames_per_bundle as u64 - 1);
        let start_f = remote_ack.min(redundancy_start).min(latest);
        let end_f = (start_f + max_frames_per_bundle as u64 - 1).min(latest);
        let mut entries = Vec::with_capacity(((end_f - start_f + 1) as usize) * (per_team as usize));
        for f in start_f..=end_f {
            for &(a_idx, inp) in &history[f as usize] {
                entries.push((f, a_idx, inp));
            }
        }
        *seq = seq.wrapping_add(1);
        let pkt = encode_input_bundle(
            *seq,
            start.match_id,
            start.session_token,
            start.peer_slot,
            confirmed_frame,
            &entries,
        );
        let _ = sock.send(&pkt);
    };

    loop {
        if Instant::now() > deadline {
            eprintln!(
                "agon-relay-peer timeout (slot={}, current={}, confirmed={}/{})",
                start.peer_slot,
                session.current_frame(),
                session.confirmed_frame(),
                cfg.frames
            );
            std::process::exit(2);
        }

        // 1. Drain all available inbound UDP packets without blocking.
        loop {
            match sock.recv(&mut recv_buf) {
                Ok(n) if n >= HEADER_SIZE => {
                    let pkt = &recv_buf[..n];
                    if pkt[0..4] != MAGIC || pkt[4] != PROTO_VER {
                        continue;
                    }
                    match pkt[5] {
                        MSG_INPUT_BUNDLE => {
                            if let Some((mid, peer_ack, entries)) = decode_input_bundle(pkt) {
                                if mid == start.match_id {
                                    if peer_ack > remote_ack_frame {
                                        remote_ack_frame = peer_ack;
                                    }
                                    for (f, a_idx, inp) in entries {
                                        let ev = session.receive_remote_input(f, a_idx, inp);
                                        if ev == RollbackEvent::OutOfWindow {
                                            eprintln!(
                                                "unexpected OutOfWindow slot={} f={} cur={} conf={}",
                                                start.peer_slot,
                                                f,
                                                session.current_frame(),
                                                session.confirmed_frame()
                                            );
                                        }
                                    }
                                }
                            }
                        }
                        MSG_DESYNC_ALERT => {
                            if let Some((mid, f, h0, h1)) = decode_desync_alert(pkt) {
                                if mid == start.match_id {
                                    desync_alerts.push((f, h0, h1));
                                }
                            }
                        }
                        _ => {}
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::TimedOut => {
                    break;
                }
                _ => break,
            }
        }

        // 2. Emit periodic confirmed-frame FNV-1a SyncHash checkpoints.
        let cf = session.confirmed_frame();
        if cfg.checkpoint_every > 0 {
            let next_cp = last_sync_frame_sent + cfg.checkpoint_every;
            if cf >= next_cp && next_cp <= cfg.frames {
                if let Some(h) = session.state_hash_at_frame(next_cp) {
                    *seq = seq.wrapping_add(1);
                    let pkt = encode_sync_hash(
                        *seq,
                        start.match_id,
                        start.session_token,
                        start.peer_slot,
                        next_cp,
                        h,
                    );
                    let _ = sock.send(&pkt);
                    last_sync_frame_sent = next_cp;
                }
            }
        }

        // 3. Advance local simulation respecting GGPO prediction-horizon flow control.
        let cur = session.current_frame();
        let lead = cur.saturating_sub(session.confirmed_frame());
        let now = Instant::now();
        if cur < cfg.frames && lead < max_prediction && now >= next_tick {
            let mut local_inputs = Vec::with_capacity(per_team as usize);
            for i in 0..per_team {
                let a_idx = local_start + i;
                local_inputs.push((
                    a_idx,
                    synthetic_input(cur, a_idx, per_team, cfg.captain_only),
                ));
            }
            session.advance_local(&local_inputs);
            local_history.push(local_inputs);
            send_bundle(
                sock,
                seq,
                &local_history,
                remote_ack_frame,
                session.confirmed_frame(),
            );
            last_keepalive = now;
            next_tick = now + tick_dur;
        } else if now.duration_since(last_keepalive) >= Duration::from_millis(3) {
            // Keepalive retransmission of unacknowledged tail prevents packet-loss deadlock.
            send_bundle(
                sock,
                seq,
                &local_history,
                remote_ack_frame,
                session.confirmed_frame(),
            );
            last_keepalive = now;
        }

        // 4. Termination: once all target frames are simulated & confirmed, send final SyncHash
        //    and give the relay a brief drain window to compare and emit any DesyncAlert.
        if session.current_frame() >= cfg.frames && session.confirmed_frame() >= cfg.frames {
            if !final_sync_sent {
                let (fin_f, fin_h) = session.confirmed_state_hash();
                *seq = seq.wrapping_add(1);
                let pkt = encode_sync_hash(
                    *seq,
                    start.match_id,
                    start.session_token,
                    start.peer_slot,
                    fin_f,
                    fin_h,
                );
                let _ = sock.send(&pkt);
                // Also re-send final input bundle so opponent confirms its tail even under 5% loss.
                send_bundle(
                    sock,
                    seq,
                    &local_history,
                    remote_ack_frame,
                    session.confirmed_frame(),
                );
                final_sync_sent = true;
                final_sync_at = Some(Instant::now());
            }
            let opponent_caught_up = remote_ack_frame >= cfg.frames;
            let drain_elapsed = final_sync_at
                .map(|t| t.elapsed() >= Duration::from_millis(if opponent_caught_up { 45 } else { 250 }))
                .unwrap_or(false);
            if drain_elapsed {
                break;
            }
        }

        std::thread::sleep(Duration::from_micros(250));
    }

    // Graceful leave notification.
    *seq = seq.wrapping_add(1);
    let leave = encode_leave(*seq, start.match_id, start.session_token, 0);
    let _ = sock.send(&leave);

    let (conf_frame, conf_hash) = session.confirmed_state_hash();
    let stats = session.stats();
    let launch_csv = start
        .launch_raw
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join(",");

    let alerts_json = desync_alerts
        .iter()
        .map(|(f, h0, h1)| {
            format!(
                "{{\"frame\":{},\"hash_peer_0\":\"0x{:016x}\",\"hash_peer_1\":\"0x{:016x}\"}}",
                f, h0, h1
            )
        })
        .collect::<Vec<_>>()
        .join(",");

    println!(
        "{{\"match_id\":{},\"seed\":{},\"peer_slot\":{},\"sport_id\":{},\"athletes_per_team\":{},\"local_mask\":{},\"remote_mask\":{},\"negotiated_sim_hz\":{},\"peer_a_rec_hz\":{},\"peer_b_rec_hz\":{},\"rollback_window\":{},\"current_frame\":{},\"confirmed_frame\":{},\"confirmed_hash\":\"0x{:016x}\",\"total_rollbacks\":{},\"total_resimulated_ticks\":{},\"max_rollback_depth\":{},\"predictions_matched\":{},\"mispredictions\":{},\"window_overflows\":{},\"launch_raw\":\"{}\",\"desync_alerts\":[{}]}}",
        start.match_id,
        start.seed,
        start.peer_slot,
        start.sport_id,
        start.athletes_per_team,
        start.local_mask,
        start.remote_mask,
        start.negotiated_sim_hz,
        start.peer_a_rec_hz,
        start.peer_b_rec_hz,
        start.rollback_window,
        stats.current_frame,
        conf_frame,
        conf_hash,
        stats.total_rollbacks,
        stats.total_resimulated_ticks,
        stats.max_rollback_depth,
        stats.predictions_matched,
        stats.mispredictions,
        stats.window_overflows,
        launch_csv,
        alerts_json
    );
}

fn main() {
    let cfg = parse_args();
    if cfg.verify_negotiate {
        run_verify_negotiate();
        return;
    }
    if cfg.lockstep_oracle {
        run_lockstep_oracle(&cfg);
        return;
    }
    if cfg.relay.is_empty() {
        eprintln!("usage: agon-relay-peer --relay 127.0.0.1:7777 [options]");
        std::process::exit(1);
    }

    let sock = UdpSocket::bind("127.0.0.1:0").expect("bind ephemeral UDP socket");
    sock.connect(&cfg.relay).expect("connect UDP relay");
    sock.set_read_timeout(Some(Duration::from_millis(20)))
        .expect("set read timeout");

    let mut seq = 0u32;
    let match_start: MatchStartMsg;
    let join_deadline = Instant::now() + Duration::from_secs(15);
    let mut last_join_sent = Instant::now() - Duration::from_secs(1);
    let mut recv_buf = [0u8; 4096];

    loop {
        if Instant::now() > join_deadline {
            eprintln!("agon-relay-peer timed out waiting for MatchStart");
            std::process::exit(2);
        }
        if last_join_sent.elapsed() >= Duration::from_millis(100) {
            seq = seq.wrapping_add(1);
            let join_pkt = encode_join_queue(&cfg, seq);
            let _ = sock.send(&join_pkt);
            last_join_sent = Instant::now();
        }
        match sock.recv(&mut recv_buf) {
            Ok(n) if n >= HEADER_SIZE => {
                if let Some(ms) = decode_match_start(&recv_buf[..n]) {
                    match_start = ms;
                    break;
                }
                if recv_buf[5] == MSG_QUEUE_ACK {
                    // Queued cleanly; keep waiting for peer.
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::TimedOut => {}
            Err(e) => {
                eprintln!("agon-relay-peer recv error during matchmaking: {e}");
                std::process::exit(2);
            }
            _ => {}
        }
    }

    sock.set_nonblocking(true).expect("set nonblocking");
    if match_start.rollback_window > HIGH_RATE_ROLLBACK_WINDOW as u16 {
        run_session::<ULTRA_RATE_ROLLBACK_WINDOW>(&sock, &cfg, &match_start, &mut seq);
    } else {
        run_session::<HIGH_RATE_ROLLBACK_WINDOW>(&sock, &cfg, &match_start, &mut seq);
    }
}
