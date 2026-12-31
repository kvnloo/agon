//! Clean C-ABI FFI surface for Swift (iOS), Kotlin/JNI (Android), C/C++, C# (Unity), and Python hosts.

use crate::batch::WorldBatch;
use crate::fixed::{Fixed64, Vec3Fixed};
use crate::hardware::{
    ExecutionPlan, HardwareProfile, WorkloadRequest, negotiate_match_sim_hz,
    select_execution_plan,
};
use crate::physics::{
    AthleteInput, MAX_ATHLETES, ShotType, WorldObservation, WorldState, step_world,
    world_state_hash,
};
use crate::rollback::{HIGH_RATE_ROLLBACK_WINDOW, RollbackEvent, RollbackSession, RollbackStats};
use crate::rules::{
    CourtSide, FaultReason, Pickleball2026Config, Pickleball2026Event, Pickleball2026RuleProfile,
    Pickleball2026State, PickleballScoringMode, PlayerId, RuleKernel, TennisConfig, TennisEvent,
    TennisRuleProfile,
};
use crate::sports::{SportId, SurfaceKind};

/// Opaque FFI handle owning a deterministic `WorldState` and its latest tick observation.
pub struct AgonWorldHandle {
    world: WorldState,
    last_obs: WorldObservation,
}

/// Opaque FFI handle owning a multi-world `WorldBatch` (SoA + multi-core work-stealing).
pub struct AgonBatchHandle {
    batch: WorldBatch,
}

/// Opaque FFI handle owning a `RuleKernel<Pickleball2026RuleProfile>`.
pub struct AgonPickleballRuleHandle {
    kernel: RuleKernel<Pickleball2026RuleProfile>,
}

/// Opaque FFI handle owning a `RuleKernel<TennisRuleProfile>`.
pub struct AgonTennisRuleHandle {
    kernel: RuleKernel<TennisRuleProfile>,
}

/// Opaque FFI handle owning a 32-frame deterministic GGPO `RollbackSession`.
pub struct AgonRollbackHandle {
    session: Box<RollbackSession<HIGH_RATE_ROLLBACK_WINDOW>>,
}

/// C-ABI snapshot returned by `agon_rule_tennis_point`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct AgonTennisStateFfi {
    pub phase: u8,
    pub points_0: u8,
    pub points_1: u8,
    pub games_0: u8,
    pub games_1: u8,
    pub sets_0: u8,
    pub sets_1: u8,
    pub in_tiebreak: u8,
    pub server_team: u8,
    pub winner: u8,
    pub state_changed: u8,
    pub state_hash: u64,
}

/// C-ABI per-tick athlete control struct.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct AgonAthleteInputFfi {
    pub move_x: f64,
    pub move_z: f64,
    pub aim_x: f64,
    pub aim_z: f64,
    pub shot_type: u8,
    pub charge_held: u8,
    pub strike_pressed: u8,
    pub dive_pressed: u8,
}

/// C-ABI summary returned from `agon_world_step`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct AgonStepSummary {
    pub tick: u64,
    pub state_hash: u64,
    pub ball_pos: [f64; 3],
    pub ball_vel: [f64; 3],
    pub collision_kind: u8,
    pub bounced_ground: u8,
    pub bounce_in_bounds: u8,
    pub crossed_net: u8,
    pub scored_side: i8,
    pub shot_points: u8,
    pub athlete_struck: u8,
    pub sweet_spot_strike: u8,
}

/// C-ABI team-sport multi-body telemetry snapshot (5v5 Basketball & 11v11 Soccer/Football).
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct AgonTeamTelemetryFfi {
    pub ball_carrier_id: u8,
    pub athlete_contacts: u8,
    pub pass_released_by: u8,
    pub pass_receiver_id: u8,
    pub pass_completed: u8,
    pub pass_intercepted: u8,
    pub pass_incomplete: u8,
    pub offside_detected: u8,
    pub offside_athlete_id: u8,
    pub offside_team: u8,
    pub tackle_contact: u8,
    pub tackler_id: u8,
    pub tackled_id: u8,
    pub rebound_athlete_id: u8,
    pub rebound_offensive: u8,
    pub rebound_defensive: u8,
    pub screen_contact: u8,
    pub screen_legal: u8,
    pub screener_id: u8,
    pub screened_id: u8,
    pub _reserved: [u8; 4],
    pub tackle_spot_x: f64,
    pub offside_line_team0_x: f64,
    pub offside_line_team1_x: f64,
}

impl Default for AgonTeamTelemetryFfi {
    fn default() -> Self {
        Self {
            ball_carrier_id: u8::MAX,
            athlete_contacts: 0,
            pass_released_by: u8::MAX,
            pass_receiver_id: u8::MAX,
            pass_completed: 0,
            pass_intercepted: 0,
            pass_incomplete: 0,
            offside_detected: 0,
            offside_athlete_id: u8::MAX,
            offside_team: u8::MAX,
            tackle_contact: 0,
            tackler_id: u8::MAX,
            tackled_id: u8::MAX,
            rebound_athlete_id: u8::MAX,
            rebound_offensive: 0,
            rebound_defensive: 0,
            screen_contact: 0,
            screen_legal: 0,
            screener_id: u8::MAX,
            screened_id: u8::MAX,
            _reserved: [0; 4],
            tackle_spot_x: 0.0,
            offside_line_team0_x: 0.0,
            offside_line_team1_x: 0.0,
        }
    }
}

/// C-ABI event payload for `agon_rule_step_pickleball`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct AgonPickleballEventFfi {
    /// 0=StartMatch, 1=Serve, 2=PlayerHit, 3=BallCrossedNet, 4=BallBounced,
    /// 5=NetPostHit, 6=Fault, 7=ClaimWrongServer, 8=RallyLet, 9=DeadBall, 10=ContestResult,
    /// 11=NvzMomentumEntry, 12=NvzMomentumReestablished
    pub kind: u8,
    pub player_id: u8,
    pub team: u8,
    pub side: u8,
    pub in_nvz: u8,
    pub in_bounds: u8,
    pub fault_reason: u8,
    pub _reserved: u8,
    pub pos_x: f64,
    pub pos_z: f64,
}

/// C-ABI state snapshot returned by `agon_rule_step_pickleball`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct AgonPickleballStateFfi {
    pub phase: u8,
    pub score_0: u8,
    pub score_1: u8,
    pub games_0: u8,
    pub games_1: u8,
    pub serving_team: u8,
    pub server_number: u8,
    pub active_server: u8,
    pub expected_serve_side: u8,
    pub winner: u8,
    pub fault_triggered: u8,
    pub state_changed: u8,
    pub state_hash: u64,
}

fn summarize(world: &WorldState, obs: WorldObservation) -> AgonStepSummary {
    AgonStepSummary {
        tick: world.tick,
        state_hash: world_state_hash(world),
        ball_pos: world.ball.pos.to_f64_array(),
        ball_vel: world.ball.vel.to_f64_array(),
        collision_kind: obs.collision as u8,
        bounced_ground: obs.bounced_ground as u8,
        bounce_in_bounds: obs.bounce_in_bounds as u8,
        crossed_net: obs.crossed_net as u8,
        scored_side: obs.scored_side,
        shot_points: obs.shot_points,
        athlete_struck: obs.athlete_struck,
        sweet_spot_strike: obs.sweet_spot_strike as u8,
    }
}

/// Allocate a new `AgonWorldHandle` for `sport_id` (`0..=4`) and optional `surface_id` (`255` = default)
/// at the default 240 Hz rate.
#[unsafe(no_mangle)]
pub extern "C" fn agon_world_new(sport_id: u8, surface_id: u8, seed: u64) -> *mut AgonWorldHandle {
    agon_world_new_with_hz(sport_id, surface_id, seed, crate::physics::PHYSICS_HZ)
}

/// Allocate a new `AgonWorldHandle` at any hardware-negotiated simulation rate (`60..=20_000 Hz`).
#[unsafe(no_mangle)]
pub extern "C" fn agon_world_new_with_hz(
    sport_id: u8,
    surface_id: u8,
    seed: u64,
    sim_hz: u32,
) -> *mut AgonWorldHandle {
    agon_world_new_team(sport_id, surface_id, seed, sim_hz, 1)
}

/// Allocate a new `AgonWorldHandle` with `athletes_per_team` (`1..=11`) per side
/// (e.g. `1` for 1v1, `2` for 2v2 doubles, `5` for 5v5 Basketball, `11` for 11v11 Soccer/Football).
#[unsafe(no_mangle)]
pub extern "C" fn agon_world_new_team(
    sport_id: u8,
    surface_id: u8,
    seed: u64,
    sim_hz: u32,
    athletes_per_team: u8,
) -> *mut AgonWorldHandle {
    let sport = SportId::from_u8(sport_id).unwrap_or(SportId::TennisItf);
    let surface = SurfaceKind::from_u8(surface_id);
    let handle = Box::new(AgonWorldHandle {
        world: WorldState::with_team_roster(sport, surface, seed, sim_hz, athletes_per_team),
        last_obs: WorldObservation::default(),
    });
    Box::into_raw(handle)
}

/// Return the active athlete count (`2..=22`) in `handle`.
#[unsafe(no_mangle)]
pub extern "C" fn agon_world_active_athletes(handle: *const AgonWorldHandle) -> u8 {
    if handle.is_null() {
        return 0;
    }
    unsafe { (*handle).world.active_athlete_count }
}

/// Read athlete `athlete_idx` (`0..active_athletes`) position `[x, y, z]` in meters.
#[unsafe(no_mangle)]
pub extern "C" fn agon_world_athlete_pos(
    handle: *const AgonWorldHandle,
    athlete_idx: u8,
    out_xyz: *mut f64,
) {
    if handle.is_null() || out_xyz.is_null() {
        return;
    }
    let world = unsafe { &(*handle).world };
    let idx = athlete_idx as usize;
    if idx >= (world.active_athlete_count as usize).min(MAX_ATHLETES) {
        return;
    }
    let pos = world.athletes[idx].pos.to_f64_array();
    unsafe {
        *out_xyz.add(0) = pos[0];
        *out_xyz.add(1) = pos[1];
        *out_xyz.add(2) = pos[2];
    }
}

/// Evaluate the frameless Cubic Hermite `C¹` continuous ball pose at fractional scanout `alpha in [0, 1]`.
/// Enables smooth rendering at ANY display refresh rate (60 Hz, VRR, 1000 Hz, beam-racing).
#[unsafe(no_mangle)]
pub extern "C" fn agon_world_eval_continuous(
    handle: *const AgonWorldHandle,
    alpha: f64,
    out_pos_xyz: *mut f64,
    out_vel_xyz: *mut f64,
) {
    if handle.is_null() {
        return;
    }
    let pose = unsafe { (*handle).world.evaluate_continuous(Fixed64::from_f64(alpha)) };
    if !out_pos_xyz.is_null() {
        let p = pose.pos.to_f64_array();
        unsafe {
            *out_pos_xyz.add(0) = p[0];
            *out_pos_xyz.add(1) = p[1];
            *out_pos_xyz.add(2) = p[2];
        }
    }
    if !out_vel_xyz.is_null() {
        let v = pose.vel.to_f64_array();
        unsafe {
            *out_vel_xyz.add(0) = v[0];
            *out_vel_xyz.add(1) = v[1];
            *out_vel_xyz.add(2) = v[2];
        }
    }
}

/// Free a previously allocated `AgonWorldHandle`. Null-safe.
#[unsafe(no_mangle)]
pub extern "C" fn agon_world_free(handle: *mut AgonWorldHandle) {
    if !handle.is_null() {
        unsafe {
            drop(Box::from_raw(handle));
        }
    }
}

/// Reset an existing `AgonWorldHandle` in place with zero heap allocation.
#[unsafe(no_mangle)]
pub extern "C" fn agon_world_reset(
    handle: *mut AgonWorldHandle,
    sport_id: u8,
    surface_id: u8,
    seed: u64,
) {
    if handle.is_null() {
        return;
    }
    let sport = SportId::from_u8(sport_id).unwrap_or(SportId::TennisItf);
    let surface = SurfaceKind::from_u8(surface_id);
    unsafe {
        (*handle).world = WorldState::new(sport, surface, seed);
        (*handle).last_obs = WorldObservation::default();
    }
}

const NEUTRAL_CONTROLS: [AthleteInput; MAX_ATHLETES] = [AthleteInput {
    move_x: Fixed64::ZERO,
    move_z: Fixed64::ZERO,
    aim_x: Fixed64::ZERO,
    aim_z: Fixed64::ZERO,
    shot_type: ShotType::Topspin,
    charge_held: false,
    strike_pressed: false,
    dive_pressed: false,
}; MAX_ATHLETES];

/// Step the physics kernel forward by `steps` simulation ticks with neutral athlete inputs.
#[unsafe(no_mangle)]
pub extern "C" fn agon_world_step(handle: *mut AgonWorldHandle, steps: u32) -> AgonStepSummary {
    if handle.is_null() {
        return AgonStepSummary::default();
    }
    let h = unsafe { &mut *handle };
    let mut last_obs = WorldObservation::default();
    let count = steps.max(1);
    for _ in 0..count {
        last_obs = step_world(&mut h.world, &NEUTRAL_CONTROLS);
    }
    h.last_obs = last_obs;
    summarize(&h.world, last_obs)
}

/// Step the physics kernel forward by `steps` 240 Hz ticks with control input for `athlete_idx`.
#[unsafe(no_mangle)]
pub extern "C" fn agon_world_step_with_input(
    handle: *mut AgonWorldHandle,
    athlete_idx: u8,
    input: AgonAthleteInputFfi,
    steps: u32,
) -> AgonStepSummary {
    if handle.is_null() {
        return AgonStepSummary::default();
    }
    let h = unsafe { &mut *handle };
    let mut controls = [AthleteInput::default(); MAX_ATHLETES];
    let idx = (athlete_idx as usize).min(MAX_ATHLETES - 1);
    controls[idx] = input_from_ffi(input);
    let mut last_obs = WorldObservation::default();
    let count = steps.max(1);
    for _ in 0..count {
        last_obs = step_world(&mut h.world, &controls);
    }
    h.last_obs = last_obs;
    summarize(&h.world, last_obs)
}

/// Step the physics kernel forward by `steps` ticks with simultaneous control inputs for
/// `0..input_count` athletes (ideal for 5v5 Basketball & 11v11 Soccer/Football).
#[unsafe(no_mangle)]
pub extern "C" fn agon_world_step_all_inputs(
    handle: *mut AgonWorldHandle,
    inputs_ptr: *const AgonAthleteInputFfi,
    input_count: u8,
    steps: u32,
) -> AgonStepSummary {
    if handle.is_null() {
        return AgonStepSummary::default();
    }
    let h = unsafe { &mut *handle };
    let mut controls = [AthleteInput::default(); MAX_ATHLETES];
    if !inputs_ptr.is_null() {
        let n = (input_count as usize).min(MAX_ATHLETES);
        for (i, slot) in controls.iter_mut().enumerate().take(n) {
            let inp = unsafe { *inputs_ptr.add(i) };
            *slot = input_from_ffi(inp);
        }
    }
    let mut last_obs = WorldObservation::default();
    let count = steps.max(1);
    for _ in 0..count {
        last_obs = step_world(&mut h.world, &controls);
    }
    h.last_obs = last_obs;
    summarize(&h.world, last_obs)
}

/// Assign clean ball possession (dribble/carry) to active athlete `athlete_idx`. Returns `1` on success.
#[unsafe(no_mangle)]
pub extern "C" fn agon_world_give_possession(
    handle: *mut AgonWorldHandle,
    athlete_idx: u8,
) -> u8 {
    if handle.is_null() {
        return 0;
    }
    let h = unsafe { &mut *handle };
    h.world.give_ball_possession(athlete_idx) as u8
}

/// Return current ball carrier athlete index (`255` when loose or in flight).
#[unsafe(no_mangle)]
pub extern "C" fn agon_world_ball_carrier(handle: *const AgonWorldHandle) -> u8 {
    if handle.is_null() {
        return u8::MAX;
    }
    unsafe { (*handle).world.ball.carrier_id }
}

/// Deterministically set athlete `athlete_idx` XZ position `(px, pz)` and velocity `(vx, vz)` in SI units.
#[unsafe(no_mangle)]
pub extern "C" fn agon_world_set_athlete_pose(
    handle: *mut AgonWorldHandle,
    athlete_idx: u8,
    px: f64,
    pz: f64,
    vx: f64,
    vz: f64,
) -> u8 {
    if handle.is_null() {
        return 0;
    }
    let h = unsafe { &mut *handle };
    h.world.set_athlete_pose(
        athlete_idx,
        Vec3Fixed::from_f64(px, 0.0, pz),
        Vec3Fixed::from_f64(vx, 0.0, vz),
    ) as u8
}

/// Set NFL line-of-scrimmage X coordinate `(m)` for forward-pass and tackle-spot yardage.
#[unsafe(no_mangle)]
pub extern "C" fn agon_world_set_los_x(handle: *mut AgonWorldHandle, los_x: f64) {
    if handle.is_null() {
        return;
    }
    unsafe {
        (*handle).world.set_line_of_scrimmage_x(Fixed64::from_f64(los_x));
    }
}

/// Compute 22-bit FIFA Law 11 offside position mask for teammates of `attacking_team` (`0` or `1`).
#[unsafe(no_mangle)]
pub extern "C" fn agon_world_soccer_offside_mask(
    handle: *const AgonWorldHandle,
    attacking_team: u8,
    passer_id: u8,
) -> u32 {
    if handle.is_null() {
        return 0;
    }
    unsafe { (*handle).world.compute_soccer_offside_mask(attacking_team, passer_id) }
}

/// Read the latest team-sport multi-body telemetry snapshot (contacts, passes, offside, tackles, rebounds, screens).
#[unsafe(no_mangle)]
pub extern "C" fn agon_world_last_team_telemetry(
    handle: *const AgonWorldHandle,
) -> AgonTeamTelemetryFfi {
    if handle.is_null() {
        return AgonTeamTelemetryFfi::default();
    }
    let h = unsafe { &*handle };
    let obs = h.last_obs;
    AgonTeamTelemetryFfi {
        ball_carrier_id: h.world.ball.carrier_id,
        athlete_contacts: obs.athlete_contacts,
        pass_released_by: obs.pass_released_by,
        pass_receiver_id: obs.pass_receiver_id,
        pass_completed: obs.pass_completed as u8,
        pass_intercepted: obs.pass_intercepted as u8,
        pass_incomplete: obs.pass_incomplete as u8,
        offside_detected: obs.offside_detected as u8,
        offside_athlete_id: obs.offside_athlete_id,
        offside_team: obs.offside_team,
        tackle_contact: obs.tackle_contact as u8,
        tackler_id: obs.tackler_id,
        tackled_id: obs.tackled_id,
        rebound_athlete_id: obs.rebound_athlete_id,
        rebound_offensive: obs.rebound_offensive as u8,
        rebound_defensive: obs.rebound_defensive as u8,
        screen_contact: obs.screen_contact as u8,
        screen_legal: obs.screen_legal as u8,
        screener_id: obs.screener_id,
        screened_id: obs.screened_id,
        _reserved: [0; 4],
        tackle_spot_x: obs.tackle_spot_x.to_f64(),
        offside_line_team0_x: h.world.soccer_offside_line_x(0).to_f64(),
        offside_line_team1_x: h.world.soccer_offside_line_x(1).to_f64(),
    }
}

/// Launch the ball at an exact `(pos, vel, omega)` in SI meters / rad/s.
#[unsafe(no_mangle)]
pub extern "C" fn agon_world_launch_ball(
    handle: *mut AgonWorldHandle,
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
    let world = unsafe { &mut (*handle).world };
    world.launch_ball(
        Vec3Fixed::from_f64(px, py, pz),
        Vec3Fixed::from_f64(vx, vy, vz),
        Vec3Fixed::from_f64(wx, wy, wz),
    ).is_ok() as u8
}

/// Read ball position `[x, y, z]` in meters.
#[unsafe(no_mangle)]
pub extern "C" fn agon_world_ball_pos(handle: *const AgonWorldHandle, out_xyz: *mut f64) {
    if handle.is_null() || out_xyz.is_null() {
        return;
    }
    let pos = unsafe { (*handle).world.ball.pos.to_f64_array() };
    unsafe {
        *out_xyz.add(0) = pos[0];
        *out_xyz.add(1) = pos[1];
        *out_xyz.add(2) = pos[2];
    }
}

/// Read ball velocity `[vx, vy, vz]` in m/s.
#[unsafe(no_mangle)]
pub extern "C" fn agon_world_ball_vel(handle: *const AgonWorldHandle, out_xyz: *mut f64) {
    if handle.is_null() || out_xyz.is_null() {
        return;
    }
    let vel = unsafe { (*handle).world.ball.vel.to_f64_array() };
    unsafe {
        *out_xyz.add(0) = vel[0];
        *out_xyz.add(1) = vel[1];
        *out_xyz.add(2) = vel[2];
    }
}

/// Read ball angular spin `[wx, wy, wz]` in rad/s.
#[unsafe(no_mangle)]
pub extern "C" fn agon_world_ball_omega(handle: *const AgonWorldHandle, out_xyz: *mut f64) {
    if handle.is_null() || out_xyz.is_null() {
        return;
    }
    let w = unsafe { (*handle).world.ball.omega.to_f64_array() };
    unsafe {
        *out_xyz.add(0) = w[0];
        *out_xyz.add(1) = w[1];
        *out_xyz.add(2) = w[2];
    }
}

/// Return deterministic FNV-1a 64-bit state hash for GGPO rollback verification.
#[unsafe(no_mangle)]
pub extern "C" fn agon_world_state_hash(handle: *const AgonWorldHandle) -> u64 {
    if handle.is_null() {
        return 0;
    }
    unsafe { world_state_hash(&(*handle).world) }
}

/// Create a USAPA 2026 Pickleball rule kernel handle.
#[unsafe(no_mangle)]
pub extern "C" fn agon_rule_pickleball_new(
    rally_scoring: u8,
    doubles: u8,
    best_of: u8,
    target_points: u8,
) -> *mut AgonPickleballRuleHandle {
    let config = Pickleball2026Config {
        scoring_mode: if rally_scoring != 0 {
            PickleballScoringMode::Rally
        } else {
            PickleballScoringMode::SideOut
        },
        doubles: doubles != 0,
        target_points: target_points.max(1),
        win_by: 2,
        best_of_games: best_of.max(1),
    };
    let profile = Pickleball2026RuleProfile::new(config);
    Box::into_raw(Box::new(AgonPickleballRuleHandle {
        kernel: RuleKernel::new(profile),
    }))
}

/// Free a Pickleball rule kernel handle. Null-safe.
#[unsafe(no_mangle)]
pub extern "C" fn agon_rule_pickleball_free(handle: *mut AgonPickleballRuleHandle) {
    if !handle.is_null() {
        unsafe {
            drop(Box::from_raw(handle));
        }
    }
}

fn fault_from_u8(v: u8) -> FaultReason {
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
        16 => FaultReason::IllegalScreen,
        17 => FaultReason::IncompletePass,
        18 => FaultReason::DirectWallBeforeBounce,
        19 => FaultReason::WallMeshFault,
        20 => FaultReason::VolleyFault,
        21 => FaultReason::FourHits,
        22 => FaultReason::DoubleContact,
        26 => FaultReason::IllegalServeMotion,
        27 => FaultReason::ThirdBounce,
        _ => FaultReason::None,
    }
}

fn state_to_ffi(
    s: &Pickleball2026State,
    hash: u64,
    fault: Option<FaultReason>,
    state_changed: bool,
) -> AgonPickleballStateFfi {
    AgonPickleballStateFfi {
        phase: s.phase as u8,
        score_0: s.scores[0],
        score_1: s.scores[1],
        games_0: s.games_won[0],
        games_1: s.games_won[1],
        serving_team: s.serving_team,
        server_number: s.server_number,
        active_server: s.active_server.0,
        expected_serve_side: s.expected_serve_side as u8,
        winner: s.winner.unwrap_or(u8::MAX),
        fault_triggered: fault.unwrap_or(FaultReason::None) as u8,
        state_changed: state_changed as u8,
        state_hash: hash,
    }
}

/// Step the USAPA 2026 Pickleball rule kernel with one structured event.
#[unsafe(no_mangle)]
pub extern "C" fn agon_rule_step_pickleball(
    handle: *mut AgonPickleballRuleHandle,
    event: AgonPickleballEventFfi,
) -> AgonPickleballStateFfi {
    if handle.is_null() {
        return AgonPickleballStateFfi::default();
    }
    let kernel = unsafe { &mut (*handle).kernel };
    let side = if event.side == 0 {
        CourtSide::RightEven
    } else {
        CourtSide::LeftOdd
    };
    let ev = match event.kind {
        0 => Pickleball2026Event::StartMatch,
        1 => Pickleball2026Event::Serve {
            server: PlayerId(event.player_id),
            side,
        },
        2 => Pickleball2026Event::PlayerHit {
            player: PlayerId(event.player_id),
            team: event.team,
            in_nvz: event.in_nvz != 0,
        },
        3 => Pickleball2026Event::BallCrossedNet,
        4 => Pickleball2026Event::BallBounced {
            pos_x: Fixed64::from_f64(event.pos_x),
            pos_z: Fixed64::from_f64(event.pos_z),
            in_bounds: event.in_bounds != 0,
        },
        5 => Pickleball2026Event::NetPostHit {
            last_hitter: PlayerId(event.player_id),
            team: event.team,
        },
        6 => Pickleball2026Event::Fault {
            offending_team: event.team,
            reason: fault_from_u8(event.fault_reason),
        },
        7 => Pickleball2026Event::ClaimWrongServer {
            claimed_player: PlayerId(event.player_id),
            actual_side: side,
        },
        8 => Pickleball2026Event::RallyLet,
        9 => Pickleball2026Event::DeadBall,
        11 => Pickleball2026Event::NvzMomentumEntry { player: PlayerId(event.player_id), team: event.team },
        12 => Pickleball2026Event::NvzMomentumReestablished { player: PlayerId(event.player_id) },
        _ => Pickleball2026Event::ContestResult,
    };

    let res = kernel.step(&ev);
    let hash = kernel.state_hash();
    state_to_ffi(&res.state, hash, res.fault_triggered, res.state_changed)
}

/// Probe host CPU SIMD ISA, core count, cache line size, and unified memory topology.
#[unsafe(no_mangle)]
pub extern "C" fn agon_hardware_detect() -> HardwareProfile {
    HardwareProfile::detect()
}

/// Select the optimal deterministic execution route for a hardware profile and workload request.
#[unsafe(no_mangle)]
pub extern "C" fn agon_select_route(
    hw: HardwareProfile,
    req: WorkloadRequest,
) -> ExecutionPlan {
    select_execution_plan(&hw, &req)
}

/// Recommend a hardware-scaled simulation rate (`240..=10_000 Hz`) for `target_display_hz`.
#[unsafe(no_mangle)]
pub extern "C" fn agon_recommended_sim_hz(hw: HardwareProfile, target_display_hz: u32) -> u32 {
    hw.recommended_sim_hz(target_display_hz)
}

/// Negotiate the highest mutually-sustainable cross-play simulation rate between two peers.
#[unsafe(no_mangle)]
pub extern "C" fn agon_negotiate_match_sim_hz(
    hw_a: HardwareProfile,
    display_a_hz: u32,
    hw_b: HardwareProfile,
    display_b_hz: u32,
) -> u32 {
    negotiate_match_sim_hz(&hw_a, display_a_hz, &hw_b, display_b_hz)
}

/// Allocate a multi-world `AgonBatchHandle` for parallel RL / Monte-Carlo / twin training.
#[unsafe(no_mangle)]
pub extern "C" fn agon_batch_new(
    sport_id: u8,
    surface_id: u8,
    world_count: u32,
    base_seed: u64,
) -> *mut AgonBatchHandle {
    let sport = SportId::from_u8(sport_id).unwrap_or(SportId::TennisItf);
    let surface = SurfaceKind::from_u8(surface_id);
    let batch = WorldBatch::new(sport, surface, world_count.max(1) as usize, base_seed);
    Box::into_raw(Box::new(AgonBatchHandle { batch }))
}

/// Free a previously allocated `AgonBatchHandle`. Null-safe.
#[unsafe(no_mangle)]
pub extern "C" fn agon_batch_free(handle: *mut AgonBatchHandle) {
    if !handle.is_null() {
        unsafe {
            drop(Box::from_raw(handle));
        }
    }
}

/// Launch all worlds in `handle` with deterministic per-lane fan variations.
#[unsafe(no_mangle)]
pub extern "C" fn agon_batch_launch_fan(
    handle: *mut AgonBatchHandle,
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
    unsafe {
        (*handle).batch.launch_fan(
            Vec3Fixed::from_f64(px, py, pz),
            Vec3Fixed::from_f64(vx, vy, vz),
            Vec3Fixed::from_f64(wx, wy, wz),
        ).is_ok() as u8
    }
}

/// Step all worlds in `handle` by `steps` ticks using the hardware-selected bit-exact route.
/// Returns the combined deterministic FNV-1a 64-bit hash across all worlds.
#[unsafe(no_mangle)]
pub extern "C" fn agon_batch_step_auto(handle: *mut AgonBatchHandle, steps: u32) -> u64 {
    if handle.is_null() {
        return 0;
    }
    let batch = unsafe { &mut (*handle).batch };
    let hw = HardwareProfile::detect();
    let plan = select_execution_plan(
        &hw,
        &WorkloadRequest {
            world_count: batch.len() as u32,
            steps_per_call: steps.max(1),
            require_bit_exact_rollback: true,
            frame_budget_us: 0,
        },
    );
    batch.step_with_plan(steps.max(1), &plan);
    batch.batch_state_hash()
}

/// Read combined deterministic FNV-1a 64-bit hash of a multi-world batch.
#[unsafe(no_mangle)]
pub extern "C" fn agon_batch_state_hash(handle: *const AgonBatchHandle) -> u64 {
    if handle.is_null() {
        return 0;
    }
    unsafe { (*handle).batch.batch_state_hash() }
}

/// Create a Tennis ITF rule kernel handle (`best_of_sets`: 3 or 5; `final_set_tiebreak`: 0 or 1).
#[unsafe(no_mangle)]
pub extern "C" fn agon_rule_tennis_new(
    best_of_sets: u8,
    tiebreak_target: u8,
    final_set_tiebreak: u8,
) -> *mut AgonTennisRuleHandle {
    let profile = TennisRuleProfile::new(TennisConfig {
        best_of_sets: best_of_sets.max(1),
        tiebreak_target: tiebreak_target.max(1),
        final_set_tiebreak: final_set_tiebreak != 0,
    });
    let mut kernel = RuleKernel::new(profile);
    kernel.step(&TennisEvent::StartMatch);
    Box::into_raw(Box::new(AgonTennisRuleHandle { kernel }))
}

/// Free a Tennis rule kernel handle. Null-safe.
#[unsafe(no_mangle)]
pub extern "C" fn agon_rule_tennis_free(handle: *mut AgonTennisRuleHandle) {
    if !handle.is_null() {
        unsafe {
            drop(Box::from_raw(handle));
        }
    }
}

/// Award one Tennis point to `team` (`0` or `1`) and return the updated state snapshot.
#[unsafe(no_mangle)]
pub extern "C" fn agon_rule_tennis_point(
    handle: *mut AgonTennisRuleHandle,
    team: u8,
) -> AgonTennisStateFfi {
    if handle.is_null() {
        return AgonTennisStateFfi::default();
    }
    let kernel = unsafe { &mut (*handle).kernel };
    let res = kernel.step(&TennisEvent::PointWon { team: team & 1 });
    let s = &res.state;
    AgonTennisStateFfi {
        phase: s.phase as u8,
        points_0: s.points[0],
        points_1: s.points[1],
        games_0: s.games[0],
        games_1: s.games[1],
        sets_0: s.sets[0],
        sets_1: s.sets[1],
        in_tiebreak: s.in_tiebreak as u8,
        server_team: s.server,
        winner: s.winner.unwrap_or(u8::MAX),
        state_changed: res.state_changed as u8,
        state_hash: kernel.state_hash(),
    }
}

fn input_from_ffi(input: AgonAthleteInputFfi) -> AthleteInput {
    AthleteInput {
        move_x: Fixed64::from_f64(input.move_x),
        move_z: Fixed64::from_f64(input.move_z),
        aim_x: Fixed64::from_f64(input.aim_x),
        aim_z: Fixed64::from_f64(input.aim_z),
        shot_type: ShotType::from_u8(input.shot_type),
        charge_held: input.charge_held != 0,
        strike_pressed: input.strike_pressed != 0,
        dive_pressed: input.dive_pressed != 0,
    }
}

/// Create a deterministic 32-frame GGPO rollback session for any sport and roster size.
#[unsafe(no_mangle)]
pub extern "C" fn agon_rollback_new(
    sport_id: u8,
    surface_id: u8,
    seed: u64,
    sim_hz: u32,
    athletes_per_team: u8,
    local_mask: u32,
) -> *mut AgonRollbackHandle {
    let sport = SportId::from_u8(sport_id).unwrap_or(SportId::TennisItf);
    let surface = SurfaceKind::from_u8(surface_id);
    let world = WorldState::with_team_roster(sport, surface, seed, sim_hz, athletes_per_team);
    Box::into_raw(Box::new(AgonRollbackHandle {
        session: RollbackSession::<HIGH_RATE_ROLLBACK_WINDOW>::new_boxed(world, local_mask),
    }))
}

/// Free a GGPO rollback session handle. Null-safe.
#[unsafe(no_mangle)]
pub extern "C" fn agon_rollback_free(handle: *mut AgonRollbackHandle) {
    if !handle.is_null() {
        unsafe {
            drop(Box::from_raw(handle));
        }
    }
}

/// Advance the rollback session by one tick with local input for `local_athlete_idx`.
#[unsafe(no_mangle)]
pub extern "C" fn agon_rollback_advance_local(
    handle: *mut AgonRollbackHandle,
    local_athlete_idx: u8,
    input: AgonAthleteInputFfi,
) -> AgonStepSummary {
    if handle.is_null() {
        return AgonStepSummary::default();
    }
    let session = unsafe { &mut (*handle).session };
    let res = session.advance_local(&[(local_athlete_idx, input_from_ffi(input))]);
    summarize(session.world(), res.observation)
}

/// Deliver a confirmed remote athlete input for `frame`.
/// Returns: `0`=BufferedFuture, `1`=Duplicate, `2`=PredictionMatched, `3`=RolledBack, `4`=OutOfWindow.
#[unsafe(no_mangle)]
pub extern "C" fn agon_rollback_receive_remote(
    handle: *mut AgonRollbackHandle,
    frame: u64,
    athlete_idx: u8,
    input: AgonAthleteInputFfi,
) -> u8 {
    if handle.is_null() {
        return 4;
    }
    let session = unsafe { &mut (*handle).session };
    match session.receive_remote_input(frame, athlete_idx, input_from_ffi(input)) {
        RollbackEvent::BufferedFuture => 0,
        RollbackEvent::Duplicate => 1,
        RollbackEvent::PredictionMatched => 2,
        RollbackEvent::RolledBack { .. } => 3,
        RollbackEvent::OutOfWindow => 4,
    }
}

/// Return current rollback session telemetry (`current_frame`, `confirmed_frame`, rollback counts).
#[unsafe(no_mangle)]
pub extern "C" fn agon_rollback_stats(handle: *const AgonRollbackHandle) -> RollbackStats {
    if handle.is_null() {
        return RollbackStats::default();
    }
    unsafe { (*handle).session.stats() }
}

/// Read the confirmed-frame FNV-1a 64-bit hash (and optionally write `confirmed_frame` to `out_frame`).
#[unsafe(no_mangle)]
pub extern "C" fn agon_rollback_confirmed_hash(
    handle: *const AgonRollbackHandle,
    out_frame: *mut u64,
) -> u64 {
    if handle.is_null() {
        return 0;
    }
    let (frame, hash) = unsafe { (*handle).session.confirmed_state_hash() };
    if !out_frame.is_null() {
        unsafe {
            *out_frame = frame;
        }
    }
    hash
}
