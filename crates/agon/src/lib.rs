//! **Agon** — Deterministic, zero-allocation 240 Hz multi-sport physics & formally verified rule kernel.
//!
//! Strictly separates sport-blind `WorldState` physics ([`physics`]) from pluggable
//! [`RuleProfile`] scoring and rules ([`rules`]), unified across:
//! - Tennis (ITF — Hard, Clay, Grass)
//! - Pickleball (USAPA 2026 — Side-Out & Rally, explicit player identity, ATP/net-post)
//! - Soccer (FIFA — Reynolds drag crisis, Magnus curve, deterministic knuckleball)
//! - American Football (NFL — prolate spheroid gyroscopic spiral stability, 4-down rules)
//! - Basketball (NBA/FIBA — rim torus backspin gear-effect, 24s shot clock)
//! - Padel (FIP — tempered glass walls + welded wire mesh enclosure, Golden Point)
//! - Table Tennis (ITTF — 40+ ABS ultra-high-spin Magnus, 11-pt / 2-serve / 1-deuce)
//! - Volleyball (FIVB — float-serve Reynolds drag crisis, suspended net, 3-touch & block exemption)
//! - Badminton (BWF — shuttlecock turnover drag & flip stabilization, 21/30 cap, even/odd service court)
//! - Baseball (MLB — 108-seam spin drag, Statcast Magnus & Seam-Shifted Wake, count/foul/walk-off rules)
//! - Golf (USGA & R&A — dimple early drag crisis & backspin lift, Match Play dormie/clinch & Stroke Play)
//!
//! Zero external runtime dependencies. Deterministic Q32.32 fixed-point (`Fixed64`) arithmetic
//! with FNV-1a 64-bit state hashing for bit-identical GGPO rollback networking and RL simulation.

pub mod batch;
pub mod contact;
#[cfg(feature = "c-abi")]
pub mod ffi;
pub mod fixed;
pub mod hardware;
pub mod physics;
pub mod rollback;
pub mod rules;
pub mod simd_q32;
pub mod sports;

pub use batch::{BallSoaView, WorldBatch};
pub use contact::{ImplementContact, contact_implement, contact_paddle, contact_racket};
pub use fixed::{Fixed64, Fnv1a64, Vec3Fixed, state_hash};
pub use hardware::{
    AcceleratorKind, AdaptiveBudget, AdaptiveRuntimeRouter, ExecutionPlan, ExecutionRoute,
    HardwareProfile, RuntimeTelemetry, SimdTier, WorkloadRequest, negotiate_match_sim_hz,
    select_execution_plan,
};
pub use physics::{
    AthleteInput, AthleteState, BallState, CollisionKind, ContinuousBallPose, DT_FIXED, LaunchOutsideArena,
    MAX_ATHLETES, MAX_SIM_HZ, MIN_SIM_HZ, PHYSICS_HZ, ShotType, WorldObservation, WorldState,
    step_world, step_world_accum, world_state_hash,
};
pub use rollback::{
    DEFAULT_ROLLBACK_WINDOW, HIGH_RATE_ROLLBACK_WINDOW, RollbackEvent, RollbackSession,
    RollbackStats, RollbackStepResult, ULTRA_RATE_ROLLBACK_WINDOW,
};
pub use rules::{
    BadmintonConfig, BadmintonEvent, BadmintonRuleProfile, BadmintonState, BaseballConfig,
    BaseballEvent, BaseballRuleProfile, BaseballState, BasketballConfig, BasketballEvent,
    BasketballRuleProfile, BasketballState, CourtSide, FaultReason, FootballConfig, FootballEvent,
    FootballRuleProfile, FootballState, GolfConfig, GolfEvent, GolfRuleProfile, GolfScoringMode,
    GolfState, PadelConfig, PadelEvent, PadelRuleProfile, PadelState, Pickleball2026Config,
    Pickleball2026Event, Pickleball2026RuleProfile, Pickleball2026State, PickleballClaim, PickleballEdition, PickleballRole, PickleballScoringMode, PickleballServeMotion,
    PlayerId, RacketObservation, RuleKernel, RulePhase, RuleProfile, RuleProvenance, RuleResult, SoccerConfig,
    SoccerEvent, SoccerRuleProfile, SoccerState, TableTennisConfig, TableTennisEvent,
    TableTennisRuleProfile, TableTennisServePhase, TableTennisState, TennisConfig, TennisEvent,
    TennisRuleProfile, TennisServeOutcome, TennisState, VolleyballConfig, VolleyballEvent,
    VolleyballRuleProfile, VolleyballState, racket_observations,
};
pub use simd_q32::{
    Fixed64x4, Vec3Fixedx4, active_simd_q32_backend, div_x4_raw, sqrt_q64_64_x4_raw, step_4_q32,
    step_4_slice_q32,
};
pub use sports::{
    AeroModel, ArenaBounds, AthleteSpec, BallSpec, BounceSpec, ContactSpec, EnclosureSpec, GoalSpec, HoopSpec, NetColliderSpec, OfficialDropTest,
    PickleballBall, SportId,
    SportSpec, SurfaceKind, SurfaceSpec, TeamPhysicsSpec,
};
