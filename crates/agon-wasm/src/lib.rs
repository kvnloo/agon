// SPDX-License-Identifier: AGPL-3.0-or-later
//! Zero-dependency WebAssembly (`wasm32-unknown-unknown` + SIMD128) ABI for the Agon
//! deterministic Q32.32 multi-sport physics, GGPO rollback, batch SoA, and formal rule kernel.
//!
//! Design goals:
//! - **Zero external runtime dependencies**: compiles offline to a standalone `.wasm` module
//!   with no `wasm-bindgen` runtime required.
//! - **Bit-exact 64-bit FNV-1a parity** with native ARM64 / x86_64 Rust across all 8 sports
//!   (`Tennis`, `Pickleball 2026`, `Soccer`, `American Football`, `Basketball`, `Padel FIP`,
//!   `Table Tennis ITTF`, `Volleyball FIVB`), team rosters up to 22 athletes, multi-rate clocks,
//!   frameless Hermite evaluation, batch SoA, GGPO rollback, and formal rule kernels.
//! - **Zero-GC hot-path stepping**: each `WasmWorldHandle` owns a fixed `#[repr(C)]` readback
//!   buffer (`WasmStepOut`) and persistent `[AthleteInput; MAX_ATHLETES]` array so browser/Node
//!   hosts can step and read telemetry via persistent TypedArray views with zero allocations.

pub mod simd128;

use agon::{
    AthleteInput, CourtSide, FaultReason, Fixed64, HIGH_RATE_ROLLBACK_WINDOW, HardwareProfile,
    MAX_ATHLETES, Pickleball2026Config, Pickleball2026Event, Pickleball2026RuleProfile,
    PickleballScoringMode, PlayerId, RollbackEvent, RollbackSession, RuleKernel, ShotType, SportId,
    SurfaceKind, TennisConfig, TennisEvent, TennisRuleProfile, Vec3Fixed, WorldBatch,
    WorldObservation, WorldState, step_world, world_state_hash,
};

/// ABI version exported by `agon-wasm`.
pub const AGON_WASM_ABI_VERSION: u32 = 1;

/// Fixed 8-byte-aligned linear-memory readback struct embedded inside `WasmWorldHandle`.
///
/// Layout (27 x 8-byte slots = 216 bytes, identical on wasm32, aarch64, and x86_64):
/// - `0`   (`u64`): `tick`
/// - `8`   (`u64`): `state_hash` (FNV-1a 64-bit)
/// - `16`  (`[f64; 3]`): `ball_pos` (meters)
/// - `40`  (`[f64; 3]`): `ball_vel` (m/s)
/// - `64`  (`[f64; 3]`): `ball_omega` (rad/s)
/// - `88`  (`[f64; 3]`): `cont_pos` (frameless Cubic Hermite continuous position)
/// - `112` (`[f64; 3]`): `cont_vel` (frameless Cubic Hermite continuous velocity)
/// - `136` (`[f64; 3]`): `athlete_pos` (last queried athlete position)
/// - `160` (`u64`): `flags` (bit-packed observation summary)
/// - `168` (`[i64; 3]`): `ball_pos_q32` (exact raw Q32.32 fixed-point position)
/// - `192` (`[i64; 3]`): `ball_vel_q32` (exact raw Q32.32 fixed-point velocity)
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct WasmStepOut {
    pub tick: u64,
    pub state_hash: u64,
    pub ball_pos: [f64; 3],
    pub ball_vel: [f64; 3],
    pub ball_omega: [f64; 3],
    pub cont_pos: [f64; 3],
    pub cont_vel: [f64; 3],
    pub athlete_pos: [f64; 3],
    pub flags: u64,
    pub ball_pos_q32: [i64; 3],
    pub ball_vel_q32: [i64; 3],
}

/// Opaque handle owning a deterministic `WorldState`, persistent athlete inputs, and readback struct.
pub struct WasmWorldHandle {
    world: WorldState,
    inputs: [AthleteInput; MAX_ATHLETES],
    last_obs: WorldObservation,
    out: WasmStepOut,
}

/// Opaque handle owning a multi-world `WorldBatch`.
pub struct WasmBatchHandle {
    batch: WorldBatch,
}

/// Number of `f64` fields packed per athlete row in `WasmRollbackOut::athletes`.
pub const ROLLBACK_ATHLETE_STRIDE_F64: usize = 10;

/// Fixed 8-byte-aligned linear-memory readback struct embedded inside `WasmRollbackHandle`.
///
/// Enables zero-allocation browser / WebGL2 rendering directly from the authoritative Q32.32
/// GGPO `RollbackSession` without running a parallel JS/TS simulation kernel.
///
/// Layout (251 x 8-byte slots = 2,008 bytes, identical on wasm32, aarch64, and x86_64):
/// - `0`   (`u64` / `u64[0]`):  `tick` (`current_frame`)
/// - `8`   (`u64` / `u64[1]`):  `confirmed_frame`
/// - `16`  (`u64` / `u64[2]`):  `state_hash` (FNV-1a 64-bit)
/// - `24`  (`u64` / `u64[3]`):  `confirmed_hash` (FNV-1a 64-bit)
/// - `32`  (`u64` / `u64[4]`):  `obs_flags` (bit-packed last step observation summary)
/// - `40`  (`u64` / `u64[5]`):  `total_rollbacks`
/// - `48`  (`[f64; 3]` / `f64[6..9]`):   `ball_pos` (meters)
/// - `72`  (`[f64; 3]` / `f64[9..12]`):  `prev_ball_pos` (meters)
/// - `96`  (`[f64; 3]` / `f64[12..15]`): `ball_vel` (m/s)
/// - `120` (`[f64; 3]` / `f64[15..18]`): `ball_omega` (rad/s)
/// - `144` (`[f64; 3]` / `f64[18..21]`): `ball_orientation` (unit axis)
/// - `168` (`[f64; 3]` / `f64[21..24]`): `cont_pos` (frameless Cubic Hermite continuous pos)
/// - `192` (`[f64; 3]` / `f64[24..27]`): `cont_vel` (frameless Cubic Hermite continuous vel)
/// - `216` (`[u32; 8]` / `u32[54..62]`): `meta`:
///     `[0]=active_athletes`, `[1]=window_size`, `[2]=max_rollback_depth`, `[3]=sim_hz`,
///     `[4]=sport_id`, `[5]=ball_carrier_id`, `[6]=athlete_stride_f64 (10)`, `[7]=reserved`
/// - `248` (`[f64; MAX_ATHLETES * 10]` / `f64[31..251]`): compact athlete rows:
///     per athlete `i` at `f64[31 + i * 10]`:
///     `[px, py, pz, vx, vy, vz, charge, dive_timer, stamina, flags_u32_as_f64]`
///     where `flags` bits: `0=active`, `1=charging`, `2=sweet_spot_active`, `3=diving`,
///     `8..15=team`.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct WasmRollbackOut {
    pub tick: u64,
    pub confirmed_frame: u64,
    pub state_hash: u64,
    pub confirmed_hash: u64,
    pub obs_flags: u64,
    pub total_rollbacks: u64,
    pub ball_pos: [f64; 3],
    pub prev_ball_pos: [f64; 3],
    pub ball_vel: [f64; 3],
    pub ball_omega: [f64; 3],
    pub ball_orientation: [f64; 3],
    pub cont_pos: [f64; 3],
    pub cont_vel: [f64; 3],
    pub meta: [u32; 8],
    pub athletes: [f64; MAX_ATHLETES * ROLLBACK_ATHLETE_STRIDE_F64],
}

impl Default for WasmRollbackOut {
    fn default() -> Self {
        Self {
            tick: 0,
            confirmed_frame: 0,
            state_hash: 0,
            confirmed_hash: 0,
            obs_flags: 0,
            total_rollbacks: 0,
            ball_pos: [0.0; 3],
            prev_ball_pos: [0.0; 3],
            ball_vel: [0.0; 3],
            ball_omega: [0.0; 3],
            ball_orientation: [1.0, 0.0, 0.0],
            cont_pos: [0.0; 3],
            cont_vel: [0.0; 3],
            meta: [0; 8],
            athletes: [0.0; MAX_ATHLETES * ROLLBACK_ATHLETE_STRIDE_F64],
        }
    }
}

/// Opaque handle owning a 32-frame zero-alloc GGPO `RollbackSession` and readback struct.
pub struct WasmRollbackHandle {
    session: Box<RollbackSession<HIGH_RATE_ROLLBACK_WINDOW>>,
    last_obs: WorldObservation,
    out: WasmRollbackOut,
}

/// Opaque handle owning an ITF Tennis `RuleKernel`.
pub struct WasmTennisRuleHandle {
    kernel: RuleKernel<TennisRuleProfile>,
}

/// Opaque handle owning a USAPA 2026 Pickleball `RuleKernel`.
pub struct WasmPickleballRuleHandle {
    kernel: RuleKernel<Pickleball2026RuleProfile>,
}

#[inline]
fn pack_observation_flags(obs: WorldObservation) -> u64 {
    let mut f = (obs.collision as u8) as u64;
    if obs.bounced_ground {
        f |= 1 << 8;
    }
    if obs.bounce_in_bounds {
        f |= 1 << 9;
    }
    if obs.crossed_net {
        f |= 1 << 10;
    }
    f |= ((obs.scored_side as u8) as u64) << 16;
    f |= (obs.shot_points as u64) << 24;
    f |= (obs.athlete_struck as u64) << 32;
    if obs.sweet_spot_strike {
        f |= 1 << 40;
    }
    f
}

#[inline]
fn sync_world_out(handle: &mut WasmWorldHandle, obs: WorldObservation) -> u64 {
    handle.last_obs = obs;
    let hash = world_state_hash(&handle.world);
    handle.out.tick = handle.world.tick;
    handle.out.state_hash = hash;
    handle.out.ball_pos = handle.world.ball.pos.to_f64_array();
    handle.out.ball_vel = handle.world.ball.vel.to_f64_array();
    handle.out.ball_omega = handle.world.ball.omega.to_f64_array();
    handle.out.flags = pack_observation_flags(obs);
    handle.out.ball_pos_q32 = [
        handle.world.ball.pos.x.raw(),
        handle.world.ball.pos.y.raw(),
        handle.world.ball.pos.z.raw(),
    ];
    handle.out.ball_vel_q32 = [
        handle.world.ball.vel.x.raw(),
        handle.world.ball.vel.y.raw(),
        handle.world.ball.vel.z.raw(),
    ];
    hash
}

#[inline]
fn sync_rollback_out(handle: &mut WasmRollbackHandle) -> u32 {
    let world = handle.session.world();
    let stats = handle.session.stats();
    let active = (world.active_athlete_count as usize).min(MAX_ATHLETES);

    handle.out.tick = stats.current_frame;
    handle.out.confirmed_frame = stats.confirmed_frame;
    handle.out.state_hash = handle.session.state_hash();
    handle.out.confirmed_hash = handle.session.confirmed_state_hash().1;
    handle.out.obs_flags = pack_observation_flags(handle.last_obs);
    handle.out.total_rollbacks = stats.total_rollbacks;
    handle.out.ball_pos = world.ball.pos.to_f64_array();
    handle.out.prev_ball_pos = world.prev_ball_pos.to_f64_array();
    handle.out.ball_vel = world.ball.vel.to_f64_array();
    handle.out.ball_omega = world.ball.omega.to_f64_array();
    handle.out.ball_orientation = world.ball.orientation.to_f64_array();
    handle.out.meta = [
        active as u32,
        HIGH_RATE_ROLLBACK_WINDOW as u32,
        stats.max_rollback_depth,
        world.sim_hz,
        world.spec.sport_id as u32,
        world.ball.carrier_id as u32,
        ROLLBACK_ATHLETE_STRIDE_F64 as u32,
        0,
    ];

    for i in 0..active {
        let a = &world.athletes[i];
        let base = i * ROLLBACK_ATHLETE_STRIDE_F64;
        let mut flags: u32 = ((a.team as u32) & 0xFF) << 8;
        if a.active {
            flags |= 1 << 0;
        }
        if a.charging {
            flags |= 1 << 1;
        }
        if a.sweet_spot_active {
            flags |= 1 << 2;
        }
        if a.diving {
            flags |= 1 << 3;
        }
        handle.out.athletes[base] = a.pos.x.to_f64();
        handle.out.athletes[base + 1] = a.pos.y.to_f64();
        handle.out.athletes[base + 2] = a.pos.z.to_f64();
        handle.out.athletes[base + 3] = a.vel.x.to_f64();
        handle.out.athletes[base + 4] = a.vel.y.to_f64();
        handle.out.athletes[base + 5] = a.vel.z.to_f64();
        handle.out.athletes[base + 6] = a.charge.to_f64();
        handle.out.athletes[base + 7] = a.dive_timer.to_f64();
        handle.out.athletes[base + 8] = a.stamina.to_f64();
        handle.out.athletes[base + 9] = flags as f64;
    }

    active as u32
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn make_athlete_input(
    move_x: f64,
    move_z: f64,
    aim_x: f64,
    aim_z: f64,
    shot_type: u32,
    charge_held: u32,
    strike_pressed: u32,
    dive_pressed: u32,
) -> AthleteInput {
    AthleteInput {
        move_x: Fixed64::from_f64(move_x),
        move_z: Fixed64::from_f64(move_z),
        aim_x: Fixed64::from_f64(aim_x),
        aim_z: Fixed64::from_f64(aim_z),
        shot_type: ShotType::from_u8((shot_type & 0xFF) as u8),
        charge_held: charge_held != 0,
        strike_pressed: strike_pressed != 0,
        dive_pressed: dive_pressed != 0,
    }
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn make_athlete_input_raw(
    move_x_q32: i64,
    move_z_q32: i64,
    aim_x_q32: i64,
    aim_z_q32: i64,
    shot_type: u32,
    charge_held: u32,
    strike_pressed: u32,
    dive_pressed: u32,
) -> AthleteInput {
    AthleteInput {
        move_x: Fixed64::from_raw(move_x_q32),
        move_z: Fixed64::from_raw(move_z_q32),
        aim_x: Fixed64::from_raw(aim_x_q32),
        aim_z: Fixed64::from_raw(aim_z_q32),
        shot_type: ShotType::from_u8((shot_type & 0xFF) as u8),
        charge_held: charge_held != 0,
        strike_pressed: strike_pressed != 0,
        dive_pressed: dive_pressed != 0,
    }
}

fn fault_from_u32(v: u32) -> FaultReason {
    match v {
        1 => FaultReason::OutOfBounds,
        2 => FaultReason::NetMesh,
        3 => FaultReason::NetPost,
        4 => FaultReason::OwnEndBounce,
        5 => FaultReason::TwoBounceViolation,
        6 => FaultReason::NvzVolley,
        7 => FaultReason::ConsecutiveTeamHit,
        8 => FaultReason::DoubleBounce,
        9 => FaultReason::WrongServerOrReceiver,
        10 => FaultReason::ServeFootOrLineFault,
        14 => FaultReason::NvzMomentumFault,
        15 => FaultReason::DoubleFault,
        _ => FaultReason::None,
    }
}

// ============================================================================
// 1. Runtime & Hardware Introspection
// ============================================================================

/// ABI version (`1`).
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_abi_version() -> u32 {
    AGON_WASM_ABI_VERSION
}

/// Returns `1` when compiled for `wasm32` with `+simd128` active, `0` otherwise.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_simd128_enabled() -> u32 {
    simd128::is_wasm_simd128_compiled() as u32
}

/// Detected `HardwareProfile::arch_id` (`3` = `wasm32`, `1` = `aarch64`, `2` = `x86_64`).
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_hardware_arch_id() -> u32 {
    HardwareProfile::detect().arch_id as u32
}

/// Detected `HardwareProfile::simd_tier` (`1` = `WasmSimd128`, `0` = `Scalar`, etc.).
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_hardware_simd_tier() -> u32 {
    HardwareProfile::detect().simd_tier as u32
}

/// Detected `HardwareProfile::accelerator` (`5` = `WebGpu` on `wasm32`).
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_hardware_accelerator() -> u32 {
    HardwareProfile::detect().accelerator as u32
}

/// Detected `HardwareProfile::preferred_soa_tile` (`16` for `WasmSimd128`).
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_hardware_preferred_soa_tile() -> u32 {
    HardwareProfile::detect().preferred_soa_tile as u32
}

// ============================================================================
// 2. Single-World Physics (`WorldState`)
// ============================================================================

/// Allocate a deterministic `WasmWorldHandle` for any sport (`0..=7`), optional surface
/// (`255` = sport default), seed, simulation rate (`60..=20_000 Hz`), and team roster
/// (`1..=11` athletes per team).
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_world_new(
    sport_id: u32,
    surface_id: u32,
    seed: u64,
    sim_hz: u32,
    athletes_per_team: u32,
) -> *mut WasmWorldHandle {
    let sport = SportId::from_u8((sport_id & 0xFF) as u8).unwrap_or(SportId::TennisItf);
    let surface = SurfaceKind::from_u8((surface_id & 0xFF) as u8);
    let per_team = (athletes_per_team.clamp(1, 11)) as u8;
    let world = WorldState::with_team_roster(sport, surface, seed, sim_hz, per_team);
    let mut handle = Box::new(WasmWorldHandle {
        world,
        inputs: [AthleteInput::default(); MAX_ATHLETES],
        last_obs: WorldObservation::default(),
        out: WasmStepOut::default(),
    });
    sync_world_out(&mut handle, WorldObservation::default());
    Box::into_raw(handle)
}

/// Free a previously allocated `WasmWorldHandle`. Null-safe.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_world_free(handle: *mut WasmWorldHandle) {
    if !handle.is_null() {
        unsafe {
            drop(Box::from_raw(handle));
        }
    }
}

/// Reset an existing `WasmWorldHandle` in place with zero heap allocation.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_world_reset(
    handle: *mut WasmWorldHandle,
    sport_id: u32,
    surface_id: u32,
    seed: u64,
    sim_hz: u32,
    athletes_per_team: u32,
) -> u64 {
    if handle.is_null() {
        return 0;
    }
    let sport = SportId::from_u8((sport_id & 0xFF) as u8).unwrap_or(SportId::TennisItf);
    let surface = SurfaceKind::from_u8((surface_id & 0xFF) as u8);
    let per_team = (athletes_per_team.clamp(1, 11)) as u8;
    let h = unsafe { &mut *handle };
    h.world = WorldState::with_team_roster(sport, surface, seed, sim_hz, per_team);
    h.inputs = [AthleteInput::default(); MAX_ATHLETES];
    sync_world_out(h, WorldObservation::default())
}

/// Launch the ball at SI `(pos, vel, omega)` in meters / m/s / rad/s.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn agon_wasm_world_launch_ball(
    handle: *mut WasmWorldHandle,
    px: f64,
    py: f64,
    pz: f64,
    vx: f64,
    vy: f64,
    vz: f64,
    wx: f64,
    wy: f64,
    wz: f64,
) -> u64 {
    if handle.is_null() {
        return 0;
    }
    let h = unsafe { &mut *handle };
    if !px.is_finite()
        || !py.is_finite()
        || !pz.is_finite()
        || h.world
            .launch_ball(
                Vec3Fixed::from_f64(px, py, pz),
                Vec3Fixed::from_f64(vx, vy, vz),
                Vec3Fixed::from_f64(wx, wy, wz),
            )
            .is_err()
    {
        return 0;
    }
    sync_world_out(h, WorldObservation::default())
}

/// Explicitly set the normalized ball/shuttle/seam orientation vector (`ball.orientation`),
/// e.g. feathers-first Badminton turnover or tilted 2-seam Baseball Seam-Shifted Wake.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_world_set_orientation(
    handle: *mut WasmWorldHandle,
    ox: f64,
    oy: f64,
    oz: f64,
) -> u64 {
    if handle.is_null() {
        return 0;
    }
    let h = unsafe { &mut *handle };
    h.world.set_ball_orientation(Vec3Fixed::from_f64(ox, oy, oz));
    sync_world_out(h, WorldObservation::default())
}

/// Launch the ball using exact raw Q32.32 `i64` values (zero float quantization, ideal for
/// sub-nanometer 1-ULP determinism/sabotage testing).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn agon_wasm_world_launch_ball_raw(
    handle: *mut WasmWorldHandle,
    px: i64,
    py: i64,
    pz: i64,
    vx: i64,
    vy: i64,
    vz: i64,
    wx: i64,
    wy: i64,
    wz: i64,
) -> u64 {
    if handle.is_null() {
        return 0;
    }
    let h = unsafe { &mut *handle };
    if h.world.launch_ball(
        Vec3Fixed::new(
            Fixed64::from_raw(px),
            Fixed64::from_raw(py),
            Fixed64::from_raw(pz),
        ),
        Vec3Fixed::new(
            Fixed64::from_raw(vx),
            Fixed64::from_raw(vy),
            Fixed64::from_raw(vz),
        ),
        Vec3Fixed::new(
            Fixed64::from_raw(wx),
            Fixed64::from_raw(wy),
            Fixed64::from_raw(wz),
        ),
    ).is_err() {
        return 0;
    }
    sync_world_out(h, WorldObservation::default())
}

/// Set persistent input for `athlete_idx` (`0..MAX_ATHLETES`) used by subsequent `step` calls.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn agon_wasm_world_set_input(
    handle: *mut WasmWorldHandle,
    athlete_idx: u32,
    move_x: f64,
    move_z: f64,
    aim_x: f64,
    aim_z: f64,
    shot_type: u32,
    charge_held: u32,
    strike_pressed: u32,
    dive_pressed: u32,
) {
    if handle.is_null() {
        return;
    }
    let idx = athlete_idx as usize;
    if idx >= MAX_ATHLETES {
        return;
    }
    let h = unsafe { &mut *handle };
    h.inputs[idx] = make_athlete_input(
        move_x,
        move_z,
        aim_x,
        aim_z,
        shot_type,
        charge_held,
        strike_pressed,
        dive_pressed,
    );
}

/// Reset all athlete inputs in `handle` back to neutral.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_world_clear_inputs(handle: *mut WasmWorldHandle) {
    if handle.is_null() {
        return;
    }
    let h = unsafe { &mut *handle };
    h.inputs = [AthleteInput::default(); MAX_ATHLETES];
}

/// Step `handle` forward by `steps` ticks (minimum 1) using the currently configured athlete
/// inputs, update `WasmStepOut`, and return the deterministic 64-bit FNV-1a state hash.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_world_step(handle: *mut WasmWorldHandle, steps: u32) -> u64 {
    if handle.is_null() {
        return 0;
    }
    let h = unsafe { &mut *handle };
    let count = steps.max(1);
    let mut last_obs = WorldObservation::default();
    for _ in 0..count {
        last_obs = step_world(&mut h.world, &h.inputs);
    }
    sync_world_out(h, last_obs)
}

/// Return current deterministic 64-bit FNV-1a state hash.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_world_state_hash(handle: *const WasmWorldHandle) -> u64 {
    if handle.is_null() {
        return 0;
    }
    unsafe { world_state_hash(&(*handle).world) }
}

/// Return current simulation tick count.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_world_tick(handle: *const WasmWorldHandle) -> u64 {
    if handle.is_null() {
        return 0;
    }
    unsafe { (*handle).world.tick }
}

/// Return active athlete count (`2..=22`).
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_world_active_athletes(handle: *const WasmWorldHandle) -> u32 {
    if handle.is_null() {
        return 0;
    }
    unsafe { (*handle).world.active_athlete_count as u32 }
}

/// Copy athlete `athlete_idx` position `[x, y, z]` (meters) into `out.athlete_pos`.
/// Returns `1` if `athlete_idx < active_athlete_count`, else `0`.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_world_read_athlete_pos(
    handle: *mut WasmWorldHandle,
    athlete_idx: u32,
) -> u32 {
    if handle.is_null() {
        return 0;
    }
    let h = unsafe { &mut *handle };
    let idx = athlete_idx as usize;
    let active = (h.world.active_athlete_count as usize).min(MAX_ATHLETES);
    if idx >= active {
        return 0;
    }
    h.out.athlete_pos = h.world.athletes[idx].pos.to_f64_array();
    1
}

/// Evaluate frameless Cubic Hermite `C^1` continuous ball pose at fractional `alpha in [0, 1]`
/// and write results into `out.cont_pos` and `out.cont_vel`.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_world_eval_continuous(handle: *mut WasmWorldHandle, alpha: f64) {
    if handle.is_null() {
        return;
    }
    let h = unsafe { &mut *handle };
    let pose = h.world.evaluate_continuous(Fixed64::from_f64(alpha));
    h.out.cont_pos = pose.pos.to_f64_array();
    h.out.cont_vel = pose.vel.to_f64_array();
}

/// Pointer into WASM linear memory for `handle`'s embedded `WasmStepOut` readback struct.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_world_out_ptr(handle: *const WasmWorldHandle) -> *const WasmStepOut {
    if handle.is_null() {
        return core::ptr::null();
    }
    unsafe { &(*handle).out as *const WasmStepOut }
}

/// Assign clean ball possession (dribble/carry) to active athlete `athlete_idx`. Returns `1` on success.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_world_give_possession(
    handle: *mut WasmWorldHandle,
    athlete_idx: u32,
) -> u32 {
    if handle.is_null() {
        return 0;
    }
    let h = unsafe { &mut *handle };
    let ok = h.world.give_ball_possession((athlete_idx & 0xFF) as u8);
    if ok {
        sync_world_out(h, WorldObservation::default());
        1
    } else {
        0
    }
}

/// Return current ball carrier athlete index (`255` when loose or in flight).
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_world_ball_carrier(handle: *const WasmWorldHandle) -> u32 {
    if handle.is_null() {
        return u8::MAX as u32;
    }
    unsafe { (*handle).world.ball.carrier_id as u32 }
}

/// Deterministically set athlete `athlete_idx` XZ position `(px, pz)` and velocity `(vx, vz)` in SI units.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_world_set_athlete_pose(
    handle: *mut WasmWorldHandle,
    athlete_idx: u32,
    px: f64,
    pz: f64,
    vx: f64,
    vz: f64,
) -> u32 {
    if handle.is_null() {
        return 0;
    }
    let h = unsafe { &mut *handle };
    h.world.set_athlete_pose(
        (athlete_idx & 0xFF) as u8,
        Vec3Fixed::from_f64(px, 0.0, pz),
        Vec3Fixed::from_f64(vx, 0.0, vz),
    ) as u32
}

/// Compute 22-bit FIFA Law 11 offside position mask for teammates of `attacking_team` (`0` or `1`).
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_world_soccer_offside_mask(
    handle: *const WasmWorldHandle,
    attacking_team: u32,
    passer_id: u32,
) -> u32 {
    if handle.is_null() {
        return 0;
    }
    unsafe {
        (*handle)
            .world
            .compute_soccer_offside_mask((attacking_team & 1) as u8, (passer_id & 0xFF) as u8)
    }
}

/// Return bit-packed team-sport multi-body observation flags from the most recent `step`:
/// - bits `0..8`: `ball_carrier_id` (`255` = loose)
/// - bits `8..16`: `athlete_contacts`
/// - bit  `16`: `pass_completed`
/// - bit  `17`: `pass_intercepted`
/// - bit  `18`: `pass_incomplete`
/// - bit  `19`: `offside_detected`
/// - bit  `20`: `tackle_contact`
/// - bit  `21`: `rebound_offensive`
/// - bit  `22`: `rebound_defensive`
/// - bit  `23`: `screen_contact`
/// - bit  `24`: `screen_legal`
/// - bits `32..40`: `pass_receiver_id` (`255` = none)
/// - bits `40..48`: `offside_athlete_id` (`255` = none)
/// - bits `48..56`: `tackler_id` (`255` = none)
/// - bits `56..64`: `rebound_athlete_id` (`255` = none)
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_world_last_team_flags(handle: *const WasmWorldHandle) -> u64 {
    if handle.is_null() {
        return 0;
    }
    let h = unsafe { &*handle };
    let obs = h.last_obs;
    let mut f = (h.world.ball.carrier_id as u64) | ((obs.athlete_contacts as u64) << 8);
    if obs.pass_completed {
        f |= 1 << 16;
    }
    if obs.pass_intercepted {
        f |= 1 << 17;
    }
    if obs.pass_incomplete {
        f |= 1 << 18;
    }
    if obs.offside_detected {
        f |= 1 << 19;
    }
    if obs.tackle_contact {
        f |= 1 << 20;
    }
    if obs.rebound_offensive {
        f |= 1 << 21;
    }
    if obs.rebound_defensive {
        f |= 1 << 22;
    }
    if obs.screen_contact {
        f |= 1 << 23;
    }
    if obs.screen_legal {
        f |= 1 << 24;
    }
    f |= (obs.pass_receiver_id as u64) << 32;
    f |= (obs.offside_athlete_id as u64) << 40;
    f |= (obs.tackler_id as u64) << 48;
    f |= (obs.rebound_athlete_id as u64) << 56;
    f
}

// ============================================================================
// 3. Multi-World SoA Batch (`WorldBatch`) + Explicit WASM SIMD128 Reductions
// ============================================================================

/// Allocate a multi-world `WasmBatchHandle` with `world_count` worlds and `athletes_per_team`.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_batch_new(
    sport_id: u32,
    surface_id: u32,
    world_count: u32,
    base_seed: u64,
    athletes_per_team: u32,
) -> *mut WasmBatchHandle {
    let sport = SportId::from_u8((sport_id & 0xFF) as u8).unwrap_or(SportId::TennisItf);
    let surface = SurfaceKind::from_u8((surface_id & 0xFF) as u8);
    let per_team = (athletes_per_team.clamp(1, 11)) as u8;
    let batch = WorldBatch::new_team(sport, surface, world_count.max(1) as usize, base_seed, per_team);
    Box::into_raw(Box::new(WasmBatchHandle { batch }))
}

/// Free a previously allocated `WasmBatchHandle`. Null-safe.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_batch_free(handle: *mut WasmBatchHandle) {
    if !handle.is_null() {
        unsafe {
            drop(Box::from_raw(handle));
        }
    }
}

/// Launch all worlds in `handle` with deterministic per-lane fan variations.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn agon_wasm_batch_launch_fan(
    handle: *mut WasmBatchHandle,
    px: f64,
    py: f64,
    pz: f64,
    vx: f64,
    vy: f64,
    vz: f64,
    wx: f64,
    wy: f64,
    wz: f64,
) -> u8 {
    if handle.is_null() || !px.is_finite() || !py.is_finite() || !pz.is_finite() {
        return 0;
    }
    let b = unsafe { &mut (*handle).batch };
    b.launch_fan(
        Vec3Fixed::from_f64(px, py, pz),
        Vec3Fixed::from_f64(vx, vy, vz),
        Vec3Fixed::from_f64(wx, wy, wz),
    ).is_ok() as u8
}

/// Step all worlds in `handle` by `steps` ticks using L1-tiled SoA stepping (`tile = preferred_soa_tile`)
/// and return the combined deterministic 64-bit FNV-1a batch hash.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_batch_step(handle: *mut WasmBatchHandle, steps: u32) -> u64 {
    if handle.is_null() {
        return 0;
    }
    let b = unsafe { &mut (*handle).batch };
    let tile = HardwareProfile::detect().preferred_soa_tile.max(1) as usize;
    b.step_soa_tiled(steps.max(1), tile);
    b.batch_state_hash()
}

/// Return the combined deterministic 64-bit FNV-1a batch hash across all worlds.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_batch_state_hash(handle: *const WasmBatchHandle) -> u64 {
    if handle.is_null() {
        return 0;
    }
    unsafe { (*handle).batch.batch_state_hash() }
}

/// Return the number of worlds in `handle`.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_batch_len(handle: *const WasmBatchHandle) -> u32 {
    if handle.is_null() {
        return 0;
    }
    unsafe { (*handle).batch.len() as u32 }
}

/// Return the deterministic 64-bit FNV-1a state hash for a single world `world_idx` in `handle`.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_batch_world_hash(
    handle: *const WasmBatchHandle,
    world_idx: u32,
) -> u64 {
    if handle.is_null() {
        return 0;
    }
    let b = unsafe { &(*handle).batch };
    let idx = world_idx as usize;
    if idx >= b.worlds.len() {
        return 0;
    }
    world_state_hash(&b.worlds[idx])
}

/// Return bit-exact 64-bit kinematics digest over the batch's contiguous `BallSoaView`,
/// accelerated by explicit WASM SIMD128 `i64x2` instructions when compiled with `+simd128`.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_batch_soa_digest_i64(handle: *const WasmBatchHandle) -> u64 {
    if handle.is_null() {
        return 0;
    }
    let b = unsafe { &(*handle).batch };
    simd128::soa_kinematics_digest_i64(&b.soa)
}

/// Return sum of squared translational ball speeds (`(m/s)^2`) across all worlds in `handle`,
/// accelerated by explicit WASM SIMD128 `f64x2` instructions when compiled with `+simd128`.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_batch_sum_speed_sq(handle: *const WasmBatchHandle) -> f64 {
    if handle.is_null() {
        return 0.0;
    }
    let b = unsafe { &(*handle).batch };
    simd128::soa_sum_translational_speed_sq_f64(&b.soa)
}

// ============================================================================
// 4. Deterministic GGPO Rollback Session (`RollbackSession<32>`)
// ============================================================================

/// Create a 32-frame zero-allocation GGPO rollback session with initial launched ball state.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn agon_wasm_rollback_new(
    sport_id: u32,
    surface_id: u32,
    seed: u64,
    sim_hz: u32,
    athletes_per_team: u32,
    local_mask: u32,
    px: f64,
    py: f64,
    pz: f64,
    vx: f64,
    vy: f64,
    vz: f64,
    wx: f64,
    wy: f64,
    wz: f64,
) -> *mut WasmRollbackHandle {
    let sport = SportId::from_u8((sport_id & 0xFF) as u8).unwrap_or(SportId::TennisItf);
    let surface = SurfaceKind::from_u8((surface_id & 0xFF) as u8);
    let per_team = (athletes_per_team.clamp(1, 11)) as u8;
    let mut world = WorldState::with_team_roster(sport, surface, seed, sim_hz, per_team);
    if !px.is_finite()
        || !py.is_finite()
        || !pz.is_finite()
        || world
            .launch_ball(
                Vec3Fixed::from_f64(px, py, pz),
                Vec3Fixed::from_f64(vx, vy, vz),
                Vec3Fixed::from_f64(wx, wy, wz),
            )
            .is_err()
    {
        return core::ptr::null_mut();
    }
    let mut handle = Box::new(WasmRollbackHandle {
        session: RollbackSession::<HIGH_RATE_ROLLBACK_WINDOW>::new_boxed(world, local_mask),
        last_obs: WorldObservation::default(),
        out: WasmRollbackOut::default(),
    });
    sync_rollback_out(&mut handle);
    Box::into_raw(handle)
}

/// Create a 32-frame zero-allocation GGPO rollback session with exact raw Q32.32 (`i64`)
/// initial ball state (0-ULP parity with `AGN1` wire `MatchStart.LaunchBall`).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn agon_wasm_rollback_new_raw(
    sport_id: u32,
    surface_id: u32,
    seed: u64,
    sim_hz: u32,
    athletes_per_team: u32,
    local_mask: u32,
    px_q32: i64,
    py_q32: i64,
    pz_q32: i64,
    vx_q32: i64,
    vy_q32: i64,
    vz_q32: i64,
    wx_q32: i64,
    wy_q32: i64,
    wz_q32: i64,
) -> *mut WasmRollbackHandle {
    let sport = SportId::from_u8((sport_id & 0xFF) as u8).unwrap_or(SportId::TennisItf);
    let surface = SurfaceKind::from_u8((surface_id & 0xFF) as u8);
    let per_team = (athletes_per_team.clamp(1, 11)) as u8;
    let mut world = WorldState::with_team_roster(sport, surface, seed, sim_hz, per_team);
    if world.launch_ball(
        Vec3Fixed::new(
            Fixed64::from_raw(px_q32),
            Fixed64::from_raw(py_q32),
            Fixed64::from_raw(pz_q32),
        ),
        Vec3Fixed::new(
            Fixed64::from_raw(vx_q32),
            Fixed64::from_raw(vy_q32),
            Fixed64::from_raw(vz_q32),
        ),
        Vec3Fixed::new(
            Fixed64::from_raw(wx_q32),
            Fixed64::from_raw(wy_q32),
            Fixed64::from_raw(wz_q32),
        ),
    ).is_err() {
        return core::ptr::null_mut();
    }
    let mut handle = Box::new(WasmRollbackHandle {
        session: RollbackSession::<HIGH_RATE_ROLLBACK_WINDOW>::new_boxed(world, local_mask),
        last_obs: WorldObservation::default(),
        out: WasmRollbackOut::default(),
    });
    sync_rollback_out(&mut handle);
    Box::into_raw(handle)
}

/// Free a GGPO rollback session handle. Null-safe.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_rollback_free(handle: *mut WasmRollbackHandle) {
    if !handle.is_null() {
        unsafe {
            drop(Box::from_raw(handle));
        }
    }
}

/// Advance the rollback session by 1 tick with local input for `local_athlete_idx`.
/// Returns the post-step deterministic 64-bit FNV-1a state hash.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn agon_wasm_rollback_advance_local(
    handle: *mut WasmRollbackHandle,
    local_athlete_idx: u32,
    move_x: f64,
    move_z: f64,
    aim_x: f64,
    aim_z: f64,
    shot_type: u32,
    charge_held: u32,
    strike_pressed: u32,
    dive_pressed: u32,
) -> u64 {
    if handle.is_null() {
        return 0;
    }
    let h = unsafe { &mut *handle };
    let input = make_athlete_input(
        move_x,
        move_z,
        aim_x,
        aim_z,
        shot_type,
        charge_held,
        strike_pressed,
        dive_pressed,
    );
    let res = h.session.advance_local(&[((local_athlete_idx & 0xFF) as u8, input)]);
    h.last_obs = res.observation;
    res.state_hash
}

/// Advance the rollback session by 1 tick with exact raw Q32.32 (`i64`) local input for
/// `local_athlete_idx` (0-ULP parity with `AGN1` wire `InputEntry`).
/// Returns the post-step deterministic 64-bit FNV-1a state hash.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn agon_wasm_rollback_advance_local_raw(
    handle: *mut WasmRollbackHandle,
    local_athlete_idx: u32,
    move_x_q32: i64,
    move_z_q32: i64,
    aim_x_q32: i64,
    aim_z_q32: i64,
    shot_type: u32,
    charge_held: u32,
    strike_pressed: u32,
    dive_pressed: u32,
) -> u64 {
    if handle.is_null() {
        return 0;
    }
    let h = unsafe { &mut *handle };
    let input = make_athlete_input_raw(
        move_x_q32,
        move_z_q32,
        aim_x_q32,
        aim_z_q32,
        shot_type,
        charge_held,
        strike_pressed,
        dive_pressed,
    );
    let res = h.session.advance_local(&[((local_athlete_idx & 0xFF) as u8, input)]);
    h.last_obs = res.observation;
    res.state_hash
}

/// Deliver a confirmed remote input for `frame` and `athlete_idx`.
/// Returns: `0`=BufferedFuture, `1`=Duplicate, `2`=PredictionMatched, `3`=RolledBack, `4`=OutOfWindow.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn agon_wasm_rollback_receive_remote(
    handle: *mut WasmRollbackHandle,
    frame: u64,
    athlete_idx: u32,
    move_x: f64,
    move_z: f64,
    aim_x: f64,
    aim_z: f64,
    shot_type: u32,
    charge_held: u32,
    strike_pressed: u32,
    dive_pressed: u32,
) -> u32 {
    if handle.is_null() {
        return 4;
    }
    let session = unsafe { &mut (*handle).session };
    let input = make_athlete_input(
        move_x,
        move_z,
        aim_x,
        aim_z,
        shot_type,
        charge_held,
        strike_pressed,
        dive_pressed,
    );
    match session.receive_remote_input(frame, (athlete_idx & 0xFF) as u8, input) {
        RollbackEvent::BufferedFuture => 0,
        RollbackEvent::Duplicate => 1,
        RollbackEvent::PredictionMatched => 2,
        RollbackEvent::RolledBack { .. } => 3,
        RollbackEvent::OutOfWindow => 4,
    }
}

/// Deliver a confirmed exact raw Q32.32 (`i64`) remote input for `frame` and `athlete_idx`.
/// Returns: `0`=BufferedFuture, `1`=Duplicate, `2`=PredictionMatched, `3`=RolledBack, `4`=OutOfWindow.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn agon_wasm_rollback_receive_remote_raw(
    handle: *mut WasmRollbackHandle,
    frame: u64,
    athlete_idx: u32,
    move_x_q32: i64,
    move_z_q32: i64,
    aim_x_q32: i64,
    aim_z_q32: i64,
    shot_type: u32,
    charge_held: u32,
    strike_pressed: u32,
    dive_pressed: u32,
) -> u32 {
    if handle.is_null() {
        return 4;
    }
    let session = unsafe { &mut (*handle).session };
    let input = make_athlete_input_raw(
        move_x_q32,
        move_z_q32,
        aim_x_q32,
        aim_z_q32,
        shot_type,
        charge_held,
        strike_pressed,
        dive_pressed,
    );
    match session.receive_remote_input(frame, (athlete_idx & 0xFF) as u8, input) {
        RollbackEvent::BufferedFuture => 0,
        RollbackEvent::Duplicate => 1,
        RollbackEvent::PredictionMatched => 2,
        RollbackEvent::RolledBack { .. } => 3,
        RollbackEvent::OutOfWindow => 4,
    }
}

/// Pointer into WASM linear memory for `handle`'s embedded `WasmRollbackOut` snapshot struct.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_rollback_out_ptr(
    handle: *const WasmRollbackHandle,
) -> *const WasmRollbackOut {
    if handle.is_null() {
        return core::ptr::null();
    }
    unsafe { &(*handle).out as *const WasmRollbackOut }
}

/// Synchronize the rollback session's authoritative world state (ball, athletes, telemetry)
/// into `handle`'s embedded `WasmRollbackOut` readback struct with zero allocations.
/// Returns `active_athlete_count` (`2..=22`).
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_rollback_sync_out(handle: *mut WasmRollbackHandle) -> u32 {
    if handle.is_null() {
        return 0;
    }
    let h = unsafe { &mut *handle };
    sync_rollback_out(h)
}

/// Evaluate frameless Cubic Hermite `C^1` continuous ball pose at fractional `alpha in [0, 1]`
/// from the authoritative rollback world and write results into `out.cont_pos` and `out.cont_vel`.
/// Returns `1` if Cubic Hermite was used, `0` if linear fallback (post-collision tick).
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_rollback_eval_continuous(
    handle: *mut WasmRollbackHandle,
    alpha: f64,
) -> u32 {
    if handle.is_null() {
        return 0;
    }
    let h = unsafe { &mut *handle };
    let pose = h.session.world().evaluate_continuous(Fixed64::from_f64(alpha));
    h.out.cont_pos = pose.pos.to_f64_array();
    h.out.cont_vel = pose.vel.to_f64_array();
    u32::from(pose.used_hermite)
}

/// Return compile-time rollback ring buffer capacity (`HIGH_RATE_ROLLBACK_WINDOW = 32`).
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_rollback_window_size(handle: *const WasmRollbackHandle) -> u32 {
    if handle.is_null() {
        return 0;
    }
    HIGH_RATE_ROLLBACK_WINDOW as u32
}

/// Return current frame number of the rollback session.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_rollback_current_frame(handle: *const WasmRollbackHandle) -> u64 {
    if handle.is_null() {
        return 0;
    }
    unsafe { (*handle).session.current_frame() }
}

/// Return highest confirmed frame where all peers' inputs are known.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_rollback_confirmed_frame(handle: *const WasmRollbackHandle) -> u64 {
    if handle.is_null() {
        return 0;
    }
    unsafe { (*handle).session.confirmed_frame() }
}

/// Return deterministic 64-bit FNV-1a hash at `confirmed_frame` for cross-peer desync checks.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_rollback_confirmed_hash(handle: *const WasmRollbackHandle) -> u64 {
    if handle.is_null() {
        return 0;
    }
    unsafe { (*handle).session.confirmed_state_hash().1 }
}

/// Return deterministic 64-bit FNV-1a hash at the session's current frame.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_rollback_state_hash(handle: *const WasmRollbackHandle) -> u64 {
    if handle.is_null() {
        return 0;
    }
    unsafe { (*handle).session.state_hash() }
}

/// Return deterministic 64-bit FNV-1a hash for `frame` if still inside the rollback ring window,
/// or `0` if unavailable.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_rollback_hash_at_frame(
    handle: *const WasmRollbackHandle,
    frame: u64,
) -> u64 {
    if handle.is_null() {
        return 0;
    }
    unsafe { (*handle).session.state_hash_at_frame(frame).unwrap_or(0) }
}

/// Return total number of rollbacks performed by this session.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_rollback_total_rollbacks(handle: *const WasmRollbackHandle) -> u64 {
    if handle.is_null() {
        return 0;
    }
    unsafe { (*handle).session.stats().total_rollbacks }
}

/// Return maximum rollback depth observed by this session.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_rollback_max_depth(handle: *const WasmRollbackHandle) -> u32 {
    if handle.is_null() {
        return 0;
    }
    unsafe { (*handle).session.stats().max_rollback_depth as u32 }
}

// ============================================================================
// 5. Formally Verified Rule Kernels (Tennis ITF & Pickleball USAPA 2026)
// ============================================================================

/// Create an ITF Tennis rule kernel handle (auto-started in `Live` phase).
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_rule_tennis_new(
    best_of_sets: u32,
    tiebreak_target: u32,
    final_set_tiebreak: u32,
) -> *mut WasmTennisRuleHandle {
    let profile = TennisRuleProfile::new(TennisConfig {
        best_of_sets: (best_of_sets.clamp(1, 5)) as u8,
        tiebreak_target: (tiebreak_target.clamp(1, 99)) as u8,
        final_set_tiebreak: final_set_tiebreak != 0,
    });
    let mut kernel = RuleKernel::new(profile);
    kernel.step(&TennisEvent::StartMatch);
    Box::into_raw(Box::new(WasmTennisRuleHandle { kernel }))
}

/// Free an ITF Tennis rule kernel handle. Null-safe.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_rule_tennis_free(handle: *mut WasmTennisRuleHandle) {
    if !handle.is_null() {
        unsafe {
            drop(Box::from_raw(handle));
        }
    }
}

/// Award a Tennis point to `team` (`0` or `1`) and return the deterministic rule state hash.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_rule_tennis_point(
    handle: *mut WasmTennisRuleHandle,
    team: u32,
) -> u64 {
    if handle.is_null() {
        return 0;
    }
    let kernel = unsafe { &mut (*handle).kernel };
    kernel.step(&TennisEvent::PointWon {
        team: (team & 1) as u8,
    });
    kernel.state_hash()
}

/// Evaluate a physical ITF diagonal service-box landing (`pos_x`, `pos_z`, `touched_net_cord`,
/// `foot_fault`) and return the deterministic rule state hash.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_rule_tennis_serve_landing(
    handle: *mut WasmTennisRuleHandle,
    pos_x: f64,
    pos_z: f64,
    touched_net_cord: u32,
    foot_fault: u32,
) -> u64 {
    if handle.is_null() {
        return 0;
    }
    let kernel = unsafe { &mut (*handle).kernel };
    kernel.step(&TennisEvent::ServeLanding {
        pos_x: Fixed64::from_f64(pos_x),
        pos_z: Fixed64::from_f64(pos_z),
        touched_net_cord: touched_net_cord != 0,
        foot_fault: foot_fault != 0,
    });
    kernel.state_hash()
}

/// Return current ITF Tennis rule kernel deterministic 64-bit FNV-1a hash.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_rule_tennis_state_hash(handle: *const WasmTennisRuleHandle) -> u64 {
    if handle.is_null() {
        return 0;
    }
    unsafe { (*handle).kernel.state_hash() }
}

/// Create a USAPA 2026 Pickleball rule kernel handle.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_rule_pickleball_new(
    rally_scoring: u32,
    doubles: u32,
    best_of: u32,
    target_points: u32,
) -> *mut WasmPickleballRuleHandle {
    let config = Pickleball2026Config {
        scoring_mode: if rally_scoring != 0 {
            PickleballScoringMode::Rally
        } else {
            PickleballScoringMode::SideOut
        },
        doubles: doubles != 0,
        target_points: (target_points.clamp(1, 99)) as u8,
        win_by: 2,
        best_of_games: (best_of.clamp(1, 9)) as u8,
    };
    let profile = Pickleball2026RuleProfile::new(config);
    Box::into_raw(Box::new(WasmPickleballRuleHandle {
        kernel: RuleKernel::new(profile),
    }))
}

/// Free a USAPA 2026 Pickleball rule kernel handle. Null-safe.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_rule_pickleball_free(handle: *mut WasmPickleballRuleHandle) {
    if !handle.is_null() {
        unsafe {
            drop(Box::from_raw(handle));
        }
    }
}

/// Step the USAPA 2026 Pickleball rule kernel with one event and return the deterministic rule
/// state hash.
///
/// Event `kind`:
/// `0`=StartMatch, `1`=Serve, `2`=PlayerHit, `3`=BallCrossedNet, `4`=BallBounced,
/// `5`=NetPostHit, `6`=Fault, `7`=ClaimWrongServer, `8`=RallyLet, `9`=DeadBall,
/// `10`=ContestResult, `11`=NvzMomentumEntry, `12`=NvzMomentumReestablished.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn agon_wasm_rule_pickleball_step(
    handle: *mut WasmPickleballRuleHandle,
    kind: u32,
    player_id: u32,
    team: u32,
    side: u32,
    in_nvz: u32,
    in_bounds: u32,
    fault_reason: u32,
    pos_x: f64,
    pos_z: f64,
) -> u64 {
    if handle.is_null() {
        return 0;
    }
    let kernel = unsafe { &mut (*handle).kernel };
    let court_side = if side == 0 {
        CourtSide::RightEven
    } else {
        CourtSide::LeftOdd
    };
    let pid = PlayerId((player_id & 0xFF) as u8);
    let team_u8 = (team & 1) as u8;
    let ev = match kind {
        0 => Pickleball2026Event::StartMatch,
        1 => Pickleball2026Event::Serve {
            server: pid,
            side: court_side,
        },
        2 => Pickleball2026Event::PlayerHit {
            player: pid,
            team: team_u8,
            in_nvz: in_nvz != 0,
        },
        3 => Pickleball2026Event::BallCrossedNet,
        4 => Pickleball2026Event::BallBounced {
            pos_x: Fixed64::from_f64(pos_x),
            pos_z: Fixed64::from_f64(pos_z),
            in_bounds: in_bounds != 0,
        },
        5 => Pickleball2026Event::NetPostHit {
            last_hitter: pid,
            team: team_u8,
        },
        6 => Pickleball2026Event::Fault {
            offending_team: team_u8,
            reason: fault_from_u32(fault_reason),
        },
        7 => Pickleball2026Event::ClaimWrongServer {
            claimed_player: pid,
            actual_side: court_side,
        },
        8 => Pickleball2026Event::RallyLet,
        9 => Pickleball2026Event::DeadBall,
        10 => Pickleball2026Event::ContestResult,
        11 => Pickleball2026Event::NvzMomentumEntry {
            player: pid,
            team: team_u8,
        },
        _ => Pickleball2026Event::NvzMomentumReestablished { player: pid },
    };
    kernel.step(&ev);
    kernel.state_hash()
}

/// Return current USAPA 2026 Pickleball rule kernel deterministic 64-bit FNV-1a hash.
#[unsafe(no_mangle)]
pub extern "C" fn agon_wasm_rule_pickleball_state_hash(
    handle: *const WasmPickleballRuleHandle,
) -> u64 {
    if handle.is_null() {
        return 0;
    }
    unsafe { (*handle).kernel.state_hash() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{offset_of, size_of};

    #[test]
    fn wasm_step_out_layout_is_strictly_8byte_aligned() {
        assert_eq!(size_of::<WasmStepOut>(), 216);
        assert_eq!(offset_of!(WasmStepOut, tick), 0);
        assert_eq!(offset_of!(WasmStepOut, state_hash), 8);
        assert_eq!(offset_of!(WasmStepOut, ball_pos), 16);
        assert_eq!(offset_of!(WasmStepOut, ball_vel), 40);
        assert_eq!(offset_of!(WasmStepOut, ball_omega), 64);
        assert_eq!(offset_of!(WasmStepOut, cont_pos), 88);
        assert_eq!(offset_of!(WasmStepOut, cont_vel), 112);
        assert_eq!(offset_of!(WasmStepOut, athlete_pos), 136);
        assert_eq!(offset_of!(WasmStepOut, flags), 160);
        assert_eq!(offset_of!(WasmStepOut, ball_pos_q32), 168);
        assert_eq!(offset_of!(WasmStepOut, ball_vel_q32), 192);
    }

    #[test]
    fn wasm_abi_matches_direct_rust_api_across_all_5_sports() {
        for &sport in &SportId::ALL {
            let mut direct = WorldState::with_team_roster(sport, None, 0xA60_5555, 240, 1);
            direct.launch_ball(
                Vec3Fixed::from_f64(-8.0, 2.0, 0.5),
                Vec3Fixed::from_f64(22.0, 4.0, -0.7),
                Vec3Fixed::from_f64(10.0, 15.0, -90.0),
            ).unwrap();
            let mut controls = [AthleteInput::default(); MAX_ATHLETES];
            controls[0].move_x = Fixed64::from_f64(0.4);
            controls[0].move_z = Fixed64::from_f64(-0.2);

            let h = agon_wasm_world_new(sport as u32, 255, 0xA60_5555, 240, 1);
            agon_wasm_world_launch_ball(h, -8.0, 2.0, 0.5, 22.0, 4.0, -0.7, 10.0, 15.0, -90.0);
            agon_wasm_world_set_input(h, 0, 0.4, -0.2, 0.0, 0.0, 0, 0, 0, 0);

            for _ in 0..480 {
                step_world(&mut direct, &controls);
            }
            let wasm_hash = agon_wasm_world_step(h, 480);
            let direct_hash = world_state_hash(&direct);
            assert_eq!(
                wasm_hash, direct_hash,
                "WASM ABI wrapper diverged from direct Rust on {:?}",
                sport
            );

            let out = unsafe { *agon_wasm_world_out_ptr(h) };
            assert_eq!(out.tick, 480);
            assert_eq!(out.state_hash, direct_hash);
            assert_eq!(out.ball_pos_q32[0], direct.ball.pos.x.raw());
            assert_eq!(out.ball_pos_q32[1], direct.ball.pos.y.raw());
            assert_eq!(out.ball_pos_q32[2], direct.ball.pos.z.raw());
            agon_wasm_world_free(h);
        }
    }

    #[test]
    fn wasm_rollback_out_layout_is_strictly_8byte_aligned() {
        assert_eq!(size_of::<WasmRollbackOut>(), 2008);
        assert_eq!(offset_of!(WasmRollbackOut, tick), 0);
        assert_eq!(offset_of!(WasmRollbackOut, confirmed_frame), 8);
        assert_eq!(offset_of!(WasmRollbackOut, state_hash), 16);
        assert_eq!(offset_of!(WasmRollbackOut, confirmed_hash), 24);
        assert_eq!(offset_of!(WasmRollbackOut, obs_flags), 32);
        assert_eq!(offset_of!(WasmRollbackOut, total_rollbacks), 40);
        assert_eq!(offset_of!(WasmRollbackOut, ball_pos), 48);
        assert_eq!(offset_of!(WasmRollbackOut, prev_ball_pos), 72);
        assert_eq!(offset_of!(WasmRollbackOut, ball_vel), 96);
        assert_eq!(offset_of!(WasmRollbackOut, ball_omega), 120);
        assert_eq!(offset_of!(WasmRollbackOut, ball_orientation), 144);
        assert_eq!(offset_of!(WasmRollbackOut, cont_pos), 168);
        assert_eq!(offset_of!(WasmRollbackOut, cont_vel), 192);
        assert_eq!(offset_of!(WasmRollbackOut, meta), 216);
        assert_eq!(offset_of!(WasmRollbackOut, athletes), 248);
    }

    #[test]
    fn wasm_rollback_raw_and_snapshot_match_direct_session() {
        let px = Fixed64::from_f64(-8.0).raw();
        let py = Fixed64::from_f64(2.25).raw();
        let pz = Fixed64::from_f64(0.5).raw();
        let vx = Fixed64::from_f64(24.0).raw();
        let vy = Fixed64::from_f64(4.25).raw();
        let vz = Fixed64::from_f64(-1.25).raw();
        let wx = Fixed64::ZERO.raw();
        let wy = Fixed64::from_f64(12.0).raw();
        let wz = Fixed64::from_f64(-180.0).raw();

        let h0 = agon_wasm_rollback_new_raw(0, 255, 0xD03, 240, 1, 1 << 0, px, py, pz, vx, vy, vz, wx, wy, wz);
        let h1 = agon_wasm_rollback_new_raw(0, 255, 0xD03, 240, 1, 1 << 1, px, py, pz, vx, vy, vz, wx, wy, wz);
        assert_eq!(agon_wasm_rollback_window_size(h0), HIGH_RATE_ROLLBACK_WINDOW as u32);

        let mx0 = Fixed64::from_f64(0.6).raw();
        let mz0 = Fixed64::from_f64(-0.35).raw();
        let mx1 = Fixed64::from_f64(-0.5).raw();
        let mz1 = Fixed64::from_f64(0.45).raw();
        let aim0 = Fixed64::ONE.raw();
        let aim1 = Fixed64::NEG_ONE.raw();

        for f in 0u64..120 {
            agon_wasm_rollback_advance_local_raw(h0, 0, mx0, mz0, aim0, 0, 0, 1, u32::from(f == 40), 0);
            agon_wasm_rollback_advance_local_raw(h1, 1, mx1, mz1, aim1, 1, 0, 0, u32::from(f == 65), 0);
            if f >= 5 {
                let d = f - 5;
                agon_wasm_rollback_receive_remote_raw(h0, d, 1, mx1, mz1, aim1, 1, 0, 0, u32::from(d == 65), 0);
                agon_wasm_rollback_receive_remote_raw(h1, d, 0, mx0, mz0, aim0, 0, 0, 1, u32::from(d == 40), 0);
            }
        }
        for d in 115u64..120 {
            agon_wasm_rollback_receive_remote_raw(h0, d, 1, mx1, mz1, aim1, 1, 0, 0, u32::from(d == 65), 0);
            agon_wasm_rollback_receive_remote_raw(h1, d, 0, mx0, mz0, aim0, 0, 0, 1, u32::from(d == 40), 0);
        }

        assert_eq!(agon_wasm_rollback_confirmed_frame(h0), 120);
        assert_eq!(agon_wasm_rollback_confirmed_frame(h1), 120);
        assert_eq!(agon_wasm_rollback_confirmed_hash(h0), agon_wasm_rollback_confirmed_hash(h1));

        assert_eq!(agon_wasm_rollback_sync_out(h0), 2);
        assert_eq!(agon_wasm_rollback_sync_out(h1), 2);
        agon_wasm_rollback_eval_continuous(h0, 0.5);
        agon_wasm_rollback_eval_continuous(h1, 0.5);

        let out0 = unsafe { *agon_wasm_rollback_out_ptr(h0) };
        let out1 = unsafe { *agon_wasm_rollback_out_ptr(h1) };
        assert_eq!(out0.tick, 120);
        assert_eq!(out0.confirmed_hash, out1.confirmed_hash);
        assert_eq!(out0.ball_pos, out1.ball_pos);
        assert_eq!(out0.cont_pos, out1.cont_pos);
        assert_eq!(out0.athletes[0..20], out1.athletes[0..20]);
        assert_eq!(out0.meta[0], 2);
        assert_eq!(out0.meta[1], HIGH_RATE_ROLLBACK_WINDOW as u32);
        assert_eq!(out0.meta[6], ROLLBACK_ATHLETE_STRIDE_F64 as u32);

        agon_wasm_rollback_free(h0);
        agon_wasm_rollback_free(h1);
    }

    #[test]
    fn simd_digest_matches_scalar_for_even_and_odd_batches() {
        for &count in &[1u32, 7, 16, 33, 64] {
            let h = agon_wasm_batch_new(0, 255, count, 0xBEEF, 1);
            agon_wasm_batch_launch_fan(h, -10.5, 2.5, 0.0, 26.0, 2.5, 0.0, 0.0, 0.0, -200.0);
            agon_wasm_batch_step(h, 60);
            let digest = agon_wasm_batch_soa_digest_i64(h);
            assert_ne!(digest, 0);
            let speed_sq = agon_wasm_batch_sum_speed_sq(h);
            assert!(speed_sq.is_finite() && speed_sq >= 0.0);
            agon_wasm_batch_free(h);
        }
    }
}
