//! Sport-blind 240 Hz RK4 deterministic physics kernel (`WorldKernel`).
//!
//! Integrates ball aerodynamics (drag, Reynolds drag crisis, perforated hole drag, orientation-dependent
//! prolate drag, 3D Magnus lift, deterministic knuckleball vortex flutter, and football gyroscopic spiral
//! precession), swept CCD/TOI collision detection (`t in [0, 1]`), passive energy-bounded bounces, and
//! early-charge / dive athlete locomotion mechanics in zero-allocation `Fixed64` arithmetic.

use crate::fixed::{Fixed64, Fnv1a64, Vec3Fixed};
use crate::sports::{AeroModel, SportId, SportSpec, SurfaceKind};

/// Default mobile-safe simulation rate: 240 Hz (`dt = 1/240 s`).
/// Use `WorldState::with_sim_hz` (e.g. 480, 1000, 2000, 4800, 10000 Hz) to scale with hardware.
pub const PHYSICS_HZ: u32 = crate::sports::generated::STANDARD_SIM_HZ;

/// Minimum supported simulation tick rate (preserves swept CCD & Magnus RK4 accuracy).
pub const MIN_SIM_HZ: u32 = 60;

/// Maximum supported simulation tick rate (`10 kHz`, `100 us` step, exact in Q32.32).
pub const MAX_SIM_HZ: u32 = 20_000;

/// Maximum fixed athletes per world (supports 1v1, 2v2, 5v5 Basketball, and 11v11 Soccer/Football without heap allocation).
pub const MAX_ATHLETES: usize = 22;

/// Maximum sequential swept CCD sub-impacts resolved inside a single 240 Hz tick.
const MAX_SUB_IMPACTS: usize = 4;

/// `dt = 1 / 240` s in Q32.32.
pub const DT_FIXED: Fixed64 = Fixed64::from_raw(crate::sports::generated::STANDARD_DT_Q32);

/// Half of `dt` in Q32.32.
const HALF_DT: Fixed64 = Fixed64::from_raw(crate::sports::generated::STANDARD_HALF_DT_Q32);

/// One-sixth of `dt` in Q32.32 for RK4 combination.
const SIXTH_DT: Fixed64 = Fixed64::from_raw(crate::sports::generated::STANDARD_SIXTH_DT_Q32);

/// Shot type grammar shared across all 5 sports.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Hash)]
pub enum ShotType {
    #[default]
    Topspin = 0,
    Slice = 1,
    Lob = 2,
    Flat = 3,
    Pass = 4,
    Shoot = 5,
    Kick = 6,
}

impl ShotType {
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Topspin,
            1 => Self::Slice,
            2 => Self::Lob,
            3 => Self::Flat,
            4 => Self::Pass,
            5 => Self::Shoot,
            6 => Self::Kick,
            _ => Self::Flat,
        }
    }
}

/// Collision surface classification emitted by `WorldKernel` for rule and audio systems.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Hash)]
pub enum CollisionKind {
    #[default]
    None = 0,
    Ground = 1,
    NetMesh = 2,
    NetCord = 3,
    NetPost = 4,
    Backboard = 5,
    Rim = 6,
    GoalPost = 7,
    Crossbar = 8,
    WallGlass = 9,
    WallMesh = 10,
}

/// Per-tick athlete control inputs (`#[repr(C)]`, zero allocation).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct AthleteInput {
    pub move_x: Fixed64,
    pub move_z: Fixed64,
    pub aim_x: Fixed64,
    pub aim_z: Fixed64,
    pub shot_type: ShotType,
    pub charge_held: bool,
    pub strike_pressed: bool,
    pub dive_pressed: bool,
}

/// Deterministic athlete locomotion & early-charge / dive state.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct AthleteState {
    pub id: u8,
    pub team: u8,
    pub active: bool,
    pub pos: Vec3Fixed,
    pub vel: Vec3Fixed,
    pub facing: Vec3Fixed,
    /// Early shot charge `[0, 1]`. Sweet spot is `[0.78, 0.95]`.
    pub charge: Fixed64,
    pub charging: bool,
    pub sweet_spot_active: bool,
    pub diving: bool,
    pub dive_timer: Fixed64,
    pub recovery_timer: Fixed64,
    pub stamina: Fixed64,
    /// Athlete height divided by the sport's nominal height.
    pub stature_scale: Fixed64,
}

impl Default for AthleteState {
    fn default() -> Self {
        Self {
            id: 0,
            team: 0,
            active: false,
            pos: Vec3Fixed::ZERO,
            vel: Vec3Fixed::ZERO,
            facing: Vec3Fixed::UNIT_X,
            charge: Fixed64::ZERO,
            charging: false,
            sweet_spot_active: false,
            diving: false,
            dive_timer: Fixed64::ZERO,
            recovery_timer: Fixed64::ZERO,
            stamina: Fixed64::ONE,
            stature_scale: Fixed64::ONE,
        }
    }
}

/// Deterministic ball dynamic state.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct BallState {
    pub pos: Vec3Fixed,
    pub vel: Vec3Fixed,
    /// Angular velocity `omega` in `rad/s`.
    pub omega: Vec3Fixed,
    /// Unit nose/symmetry axis (for prolate football gyroscopic stability; `(1,0,0)` otherwise).
    pub orientation: Vec3Fixed,
    /// Launch origin of the current shot (used for 2pt/3pt basketball classification).
    pub shot_origin: Vec3Fixed,
    pub last_hitter_id: u8,
    pub last_hitting_team: u8,
    pub in_flight: bool,
    /// Active ball carrier / dribbler athlete index (`u8::MAX` when ball is loose or in flight).
    pub carrier_id: u8,
    /// Athlete index who released the active pass/shot (`u8::MAX` if none).
    pub pass_origin_id: u8,
    /// Team index (`0` or `1`) that released the active pass/shot (`u8::MAX` if none).
    pub pass_origin_team: u8,
    /// True after ball hits rim or backboard on a live shot (cleared on score or rebound pickup).
    pub touched_rim_or_board: bool,
    /// True after a released ball touches the ground (distinguishes air catch vs incomplete pass).
    pub touched_ground_since_release: bool,
    /// Remaining ticks before `pass_origin_id` may re-acquire their own released ball.
    pub release_cooldown_ticks: u16,
}

impl Default for BallState {
    fn default() -> Self {
        Self {
            pos: Vec3Fixed::ZERO,
            vel: Vec3Fixed::ZERO,
            omega: Vec3Fixed::ZERO,
            orientation: Vec3Fixed::UNIT_X,
            shot_origin: Vec3Fixed::ZERO,
            last_hitter_id: u8::MAX,
            last_hitting_team: u8::MAX,
            in_flight: false,
            carrier_id: u8::MAX,
            pass_origin_id: u8::MAX,
            pass_origin_team: u8::MAX,
            touched_rim_or_board: false,
            touched_ground_since_release: false,
            release_cooldown_ticks: 0,
        }
    }
}

/// Continuous-time render pose evaluated at any fractional display scanout time `alpha in [0, 1]`.
/// Enables frameless rendering at any refresh rate (60 Hz, 120 Hz VRR, 540 Hz, 8K 1000 Hz, beam-racing).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct ContinuousBallPose {
    pub pos: Vec3Fixed,
    pub vel: Vec3Fixed,
    pub used_hermite: bool,
}

/// Authoritative deterministic simulation state (`< 4 KB`, GGPO rollback ready, up to 11v11).
/// Rate-agnostic: supports any hardware-negotiated `sim_hz` (`60..=20_000 Hz`) plus
/// continuous-time Cubic Hermite (`C¹`) render evaluation for frameless displays.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorldState {
    pub spec: SportSpec,
    pub sim_hz: u32,
    pub dt: Fixed64,
    pub half_dt: Fixed64,
    pub sixth_dt: Fixed64,
    pub tick: u64,
    pub rng_seed: u64,
    /// Fixed-timestep accumulator in fractional `1/sim_hz` tick units (Q32.32 ticks).
    pub tick_accum_q32: Fixed64,
    pub ball: BallState,
    /// Previous tick ball kinematics for frameless Cubic Hermite `C¹` continuous evaluation.
    pub prev_ball_pos: Vec3Fixed,
    pub prev_ball_vel: Vec3Fixed,
    pub prev_had_collision: bool,
    /// Active athlete count in `athletes[0..active_athlete_count]` (`2` for 1v1, `4` for 2v2,
    /// `10` for 5v5 Basketball, `22` for 11v11 Soccer/Football). Hot loops only touch `0..active_athlete_count`
    /// so 1v1/2v2 pays zero latency penalty for 11v11 capacity.
    pub active_athlete_count: u8,
    /// FIFA Law 11 moment-of-pass offside bitmask (`bit i == 1` iff athlete `i` was in an offside
    /// position at the exact instant their teammate released the pass).
    pub offside_snapshot_mask: u32,
    /// NFL line-of-scrimmage X coordinate `(m)` for forward-pass and tackle-spot yardage sensors.
    pub line_of_scrimmage_x: Fixed64,
    /// Shooting team (`0` or `1`, `u8::MAX` = none) for offensive vs defensive rebound classification.
    pub last_shooter_team: u8,
    /// Brief tackle/steal immunity ticks after fresh ball acquisition to prevent tick ping-pong.
    pub tackle_cooldown_ticks: u16,
    pub athletes: [AthleteState; MAX_ATHLETES],
}

/// Sport-blind physics observations emitted by `step_world` for `SportRuleProfile` consumption.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct WorldObservation {
    pub tick: u64,
    pub collision: CollisionKind,
    pub collision_pos: Vec3Fixed,
    pub bounced_ground: bool,
    pub(crate) ball_contacts: [(CollisionKind, Vec3Fixed); MAX_SUB_IMPACTS],
    pub left_arena: bool,
    pub bounce_in_bounds: bool,
    pub crossed_net: bool,
    /// `+1` if crossed from `-x` to `+x`, `-1` if `+x` to `-x`, `0` otherwise.
    pub crossed_net_dir: i8,
    pub hit_net_mesh: bool,
    pub hit_net_cord: bool,
    pub hit_net_post: bool,
    pub hit_wall_glass: bool,
    pub hit_wall_mesh: bool,
    pub hit_backboard: bool,
    pub hit_rim: bool,
    pub hit_goal_post: bool,
    /// `+1` if scored in `+x` goal/hoop/endzone, `-1` if `-x`, `0` otherwise.
    pub scored_side: i8,
    pub shot_points: u8,
    /// `u8::MAX` if no athlete struck the ball on this tick.
    pub athlete_struck: u8,
    pub sweet_spot_strike: bool,
    pub pre_bounce_ke: Fixed64,
    pub post_bounce_ke: Fixed64,
    // --- Team-sport multi-body telemetry (5v5 Basketball & 11v11 Soccer/Football) ---
    /// Current ball carrier athlete index at end of tick (`u8::MAX` if loose/in-flight).
    pub ball_carrier_id: u8,
    /// Number of pairwise athlete-athlete body contacts resolved on this tick.
    pub athlete_contacts: u8,
    /// Athlete index that released a pass on this tick (`u8::MAX` if none).
    pub pass_released_by: u8,
    /// Athlete index that caught/intercepted a pass on this tick (`u8::MAX` if none).
    pub pass_receiver_id: u8,
    pub pass_completed: bool,
    pub pass_intercepted: bool,
    pub pass_incomplete: bool,
    /// FIFA Law 11: true when a player flagged offside at moment of pass touches/receives it.
    pub offside_detected: bool,
    pub offside_athlete_id: u8,
    pub offside_team: u8,
    /// Tackle or steal contact resolved against the ball carrier on this tick.
    pub tackle_contact: bool,
    pub tackler_id: u8,
    pub tackled_id: u8,
    pub tackle_spot_x: Fixed64,
    /// Basketball post-rim/backboard rebound acquisition sensor.
    pub rebound_athlete_id: u8,
    pub rebound_offensive: bool,
    pub rebound_defensive: bool,
    /// Basketball screen (pick) contact sensor (`screen_legal == true` iff screener was stationary).
    pub screen_contact: bool,
    pub screen_legal: bool,
    pub screener_id: u8,
    pub screened_id: u8,
}

impl Default for WorldObservation {
    fn default() -> Self {
        Self::empty(0)
    }
}

impl WorldObservation {
    #[inline]
    pub const fn empty(tick: u64) -> Self {
        Self {
            tick,
            collision: CollisionKind::None,
            collision_pos: Vec3Fixed::ZERO,
            bounced_ground: false,
            ball_contacts: [(CollisionKind::None, Vec3Fixed::ZERO); MAX_SUB_IMPACTS],
            left_arena: false,
            bounce_in_bounds: false,
            crossed_net: false,
            crossed_net_dir: 0,
            hit_net_mesh: false,
            hit_net_cord: false,
            hit_net_post: false,
            hit_wall_glass: false,
            hit_wall_mesh: false,
            hit_backboard: false,
            hit_rim: false,
            hit_goal_post: false,
            scored_side: 0,
            shot_points: 0,
            athlete_struck: u8::MAX,
            sweet_spot_strike: false,
            pre_bounce_ke: Fixed64::ZERO,
            post_bounce_ke: Fixed64::ZERO,
            ball_carrier_id: u8::MAX,
            athlete_contacts: 0,
            pass_released_by: u8::MAX,
            pass_receiver_id: u8::MAX,
            pass_completed: false,
            pass_intercepted: false,
            pass_incomplete: false,
            offside_detected: false,
            offside_athlete_id: u8::MAX,
            offside_team: u8::MAX,
            tackle_contact: false,
            tackler_id: u8::MAX,
            tackled_id: u8::MAX,
            tackle_spot_x: Fixed64::ZERO,
            rebound_athlete_id: u8::MAX,
            rebound_offensive: false,
            rebound_defensive: false,
            screen_contact: false,
            screen_legal: false,
            screener_id: u8::MAX,
            screened_id: u8::MAX,
        }
    }
}

/// The requested launch position lies outside the simulation arena.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LaunchOutsideArena;

impl core::fmt::Display for LaunchOutsideArena {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("ball launch position is outside the arena")
    }
}

impl core::error::Error for LaunchOutsideArena {}

impl WorldState {
    /// Create a fresh authoritative `WorldState` at the default 240 Hz simulation rate.
    pub fn new(sport: SportId, surface: Option<SurfaceKind>, seed: u64) -> Self {
        Self::with_sim_hz(sport, surface, seed, PHYSICS_HZ)
    }

    /// Default regulation athletes per team for a sport
    /// (`1` singles, `2` Padel doubles, `5` NBA/FIBA, `6` FIVB Volleyball, `9` MLB Baseball, `11` FIFA/NFL).
    pub const fn regulation_athletes_per_team(sport: SportId) -> u8 {
        match sport {
            SportId::TennisItf
            | SportId::PickleballUsapa2026
            | SportId::TableTennisIttf
            | SportId::BadmintonBwf
            | SportId::GolfUsga => 1,
            SportId::PadelFip => 2,
            SportId::BasketballNbaFiba => 5,
            SportId::VolleyballFivb => 6,
            SportId::BaseballMlb => 9,
            SportId::SoccerFifa | SportId::FootballNfl => 11,
        }
    }

    /// Create a fresh authoritative `WorldState` at any hardware-negotiated simulation rate
    /// (`60..=20_000 Hz`, e.g., `240`, `480`, `1000`, `2000`, `4800`, `10000` Hz) with 1v1 roster.
    pub fn with_sim_hz(
        sport: SportId,
        surface: Option<SurfaceKind>,
        seed: u64,
        sim_hz: u32,
    ) -> Self {
        Self::with_team_roster(sport, surface, seed, sim_hz, 1)
    }

    /// Create a fresh authoritative `WorldState` with the sport's full regulation roster
    /// (`1v1` Tennis/Pickleball, `5v5` Basketball, `11v11` Soccer/Football).
    pub fn with_regulation_roster(
        sport: SportId,
        surface: Option<SurfaceKind>,
        seed: u64,
        sim_hz: u32,
    ) -> Self {
        Self::with_team_roster(
            sport,
            surface,
            seed,
            sim_hz,
            Self::regulation_athletes_per_team(sport),
        )
    }

    /// Create a fresh authoritative `WorldState` with `athletes_per_team` (`1..=11`) per side
    /// placed in authentic sport-specific formations (1v1, 2v2 doubles, 5v5 NBA/FIBA, 11v11 FIFA
    /// GK+4-3-3, 11v11 NFL Pro-Set Offense vs 4-3 Defense across the line of scrimmage).
    pub fn with_team_roster(
        sport: SportId,
        surface: Option<SurfaceKind>,
        seed: u64,
        sim_hz: u32,
        athletes_per_team: u8,
    ) -> Self {
        let hz = sim_hz.clamp(MIN_SIM_HZ, MAX_SIM_HZ);
        let (dt, half_dt, sixth_dt) = if hz == PHYSICS_HZ {
            (DT_FIXED, HALF_DT, SIXTH_DT)
        } else {
            (
                Fixed64::from_ratio(1, hz as i64),
                Fixed64::from_ratio(1, (hz as i64) * 2),
                Fixed64::from_ratio(1, (hz as i64) * 6),
            )
        };
        let spec = SportSpec::preset(sport, surface);
        let per_team = (athletes_per_team as usize).clamp(1, MAX_ATHLETES / 2);
        let active_athlete_count = (per_team * 2) as u8;
        let athletes = build_team_formation(&spec, per_team);

        let start_y = spec.ball.radius_m + Fixed64::ONE;
        let start_pos = Vec3Fixed::new(Fixed64::ZERO, start_y, Fixed64::ZERO);
        Self {
            spec,
            sim_hz: hz,
            dt,
            half_dt,
            sixth_dt,
            tick: 0,
            rng_seed: seed,
            tick_accum_q32: Fixed64::ZERO,
            ball: BallState {
                pos: start_pos,
                ..BallState::default()
            },
            prev_ball_pos: start_pos,
            prev_ball_vel: Vec3Fixed::ZERO,
            prev_had_collision: false,
            active_athlete_count,
            offside_snapshot_mask: 0,
            line_of_scrimmage_x: Fixed64::ZERO,
            last_shooter_team: u8::MAX,
            tackle_cooldown_ticks: 0,
            athletes,
        }
    }

    /// Launch from an arena position in meters. A center below ball radius is raised to floor
    /// contact. An out-of-arena position returns an error and leaves the world untouched.
    pub fn launch_ball(
        &mut self,
        pos: Vec3Fixed,
        vel: Vec3Fixed,
        omega: Vec3Fixed,
    ) -> Result<(), LaunchOutsideArena> {
        if !self.launch_position_in_arena(pos) {
            return Err(LaunchOutsideArena);
        }
        let pos = Vec3Fixed::new(pos.x, pos.y.max(self.spec.ball.radius_m), pos.z);
        self.ball.pos = pos;
        self.ball.vel = vel;
        self.ball.omega = omega;
        self.ball.shot_origin = pos;
        self.ball.carrier_id = u8::MAX;
        self.ball.pass_origin_id = u8::MAX;
        self.ball.pass_origin_team = u8::MAX;
        self.ball.touched_rim_or_board = false;
        self.ball.touched_ground_since_release = false;
        self.ball.release_cooldown_ticks = 0;
        self.offside_snapshot_mask = 0;
        self.last_shooter_team = u8::MAX;
        self.tackle_cooldown_ticks = 0;
        self.prev_ball_pos = pos;
        self.prev_ball_vel = vel;
        self.prev_had_collision = false;
        let v_norm = vel.norm();
        if v_norm > Fixed64::EPSILON {
            self.ball.orientation = vel.div_scalar(v_norm);
        } else {
            self.ball.orientation = Vec3Fixed::UNIT_X;
        }
        self.ball.in_flight = true;
        Ok(())
    }

    pub(crate) fn launch_position_in_arena(&self, pos: Vec3Fixed) -> bool {
        let arena = &self.spec.arena;
        pos.x.abs() <= arena.containment_x
            && pos.z.abs() <= arena.containment_z
            && pos.y >= Fixed64::ZERO
            && pos.y <= arena.containment_y
    }

    /// Explicitly set the ball/shuttle/seam orientation unit vector (`ball.orientation`),
    /// e.g. feathers-first Badminton turnover or tilted 2-seam Baseball Seam-Shifted Wake.
    pub fn set_ball_orientation(&mut self, ori: Vec3Fixed) {
        let n = ori.norm();
        if n > Fixed64::EPSILON {
            self.ball.orientation = ori.div_scalar(n);
        }
    }

    /// Assign clean ball possession (dribble/carry) to active athlete `athlete_idx`.
    /// Returns `true` if the athlete is active and now carries the ball.
    pub fn give_ball_possession(&mut self, athlete_idx: u8) -> bool {
        let idx = athlete_idx as usize;
        let active_n = (self.active_athlete_count as usize).min(MAX_ATHLETES);
        if idx >= active_n || !self.athletes[idx].active {
            return false;
        }
        let a = self.athletes[idx];
        let tp = self.spec.team_physics;
        let offset = if tp.enabled { tp.dribble_offset_m } else { Fixed64::HALF };
        let carry_y = if tp.enabled {
            tp.carry_height_m.max(self.spec.ball.radius_m)
        } else {
            self.spec.ball.radius_m + Fixed64::ONE
        };
        let face = if a.facing.norm_sq() > Fixed64::EPSILON {
            a.facing
        } else if a.team == 0 {
            Vec3Fixed::UNIT_X
        } else {
            Vec3Fixed::new(Fixed64::NEG_ONE, Fixed64::ZERO, Fixed64::ZERO)
        };
        let ball_pos = Vec3Fixed::new(
            a.pos.x + face.x * offset,
            carry_y,
            a.pos.z + face.z * offset,
        );
        self.ball.pos = ball_pos;
        self.ball.vel = a.vel;
        self.ball.omega = Vec3Fixed::ZERO;
        self.ball.orientation = face;
        self.ball.shot_origin = ball_pos;
        self.ball.carrier_id = a.id;
        self.ball.last_hitter_id = a.id;
        self.ball.last_hitting_team = a.team;
        self.ball.pass_origin_id = u8::MAX;
        self.ball.pass_origin_team = u8::MAX;
        self.ball.touched_rim_or_board = false;
        self.ball.touched_ground_since_release = false;
        self.ball.release_cooldown_ticks = 0;
        self.ball.in_flight = false;
        self.offside_snapshot_mask = 0;
        self.last_shooter_team = u8::MAX;
        self.tackle_cooldown_ticks = 0;
        self.prev_ball_pos = ball_pos;
        self.prev_ball_vel = a.vel;
        self.prev_had_collision = false;
        true
    }

    /// Deterministically place active athlete `athlete_idx` at `(pos, vel)` clamped to arena runoff.
    pub fn set_athlete_pose(&mut self, athlete_idx: u8, pos: Vec3Fixed, vel: Vec3Fixed) -> bool {
        let idx = athlete_idx as usize;
        let active_n = (self.active_athlete_count as usize).min(MAX_ATHLETES);
        if idx >= active_n || !self.athletes[idx].active {
            return false;
        }
        let runoff_x = self.spec.arena.half_length_x + self.spec.athlete.runoff_m;
        let runoff_z = self.spec.arena.half_width_z + self.spec.athlete.runoff_m;
        let a = &mut self.athletes[idx];
        a.pos = Vec3Fixed::new(
            pos.x.clamp(-runoff_x, runoff_x),
            Fixed64::ZERO,
            pos.z.clamp(-runoff_z, runoff_z),
        );
        a.vel = Vec3Fixed::new(vel.x, Fixed64::ZERO, vel.z);
        if a.vel.x != Fixed64::ZERO || a.vel.z != Fixed64::ZERO {
            a.facing = a.vel.normalized();
        }
        true
    }

    /// Set stature in metres for an active athlete. Nominal stature is used at spawn.
    /// The 0.5–3 m range bounds the linear stride and reach model.
    pub fn set_athlete_height(&mut self, athlete_idx: u8, height_m: Fixed64) -> bool {
        let idx = athlete_idx as usize;
        if idx >= (self.active_athlete_count as usize).min(MAX_ATHLETES)
            || !self.athletes[idx].active
            || height_m < Fixed64::HALF
            || height_m > Fixed64::from_int(3)
        {
            return false;
        }
        self.athletes[idx].stature_scale = height_m / self.spec.athlete.reference_height_m;
        true
    }

    /// Set the NFL line-of-scrimmage X coordinate `(m)` for forward-pass and tackle-spot yardage.
    #[inline]
    pub fn set_line_of_scrimmage_x(&mut self, x: Fixed64) {
        self.line_of_scrimmage_x = x.clamp(-self.spec.arena.endzone_line_x, self.spec.arena.endzone_line_x);
    }

    /// Release an explicit pass/shot from `passer_idx` along unit `aim` direction with SI `(speed, loft_vy, omega)`.
    /// Snapshots FIFA Law 11 `offside_snapshot_mask` at the exact instant of release for Soccer.
    pub fn release_pass(
        &mut self,
        passer_idx: u8,
        aim: Vec3Fixed,
        speed: Fixed64,
        loft_vy: Fixed64,
        omega: Vec3Fixed,
    ) -> bool {
        let idx = passer_idx as usize;
        let active_n = (self.active_athlete_count as usize).min(MAX_ATHLETES);
        if idx >= active_n || !self.athletes[idx].active {
            return false;
        }
        let a = self.athletes[idx];
        let dir = Vec3Fixed::new(aim.x, Fixed64::ZERO, aim.z).normalized();
        let dir = if dir.norm_sq() > Fixed64::EPSILON {
            dir
        } else if a.team == 0 {
            Vec3Fixed::UNIT_X
        } else {
            Vec3Fixed::new(Fixed64::NEG_ONE, Fixed64::ZERO, Fixed64::ZERO)
        };
        let tp = self.spec.team_physics;
        let offset = if tp.enabled { tp.dribble_offset_m } else { Fixed64::HALF };
        let release_y = if tp.enabled {
            tp.carry_height_m.max(self.spec.ball.radius_m)
        } else {
            self.spec.ball.radius_m + Fixed64::ONE
        };
        let release_pos = Vec3Fixed::new(
            a.pos.x + dir.x * offset,
            release_y,
            a.pos.z + dir.z * offset,
        );
        let release_vel = Vec3Fixed::new(dir.x * speed, loft_vy, dir.z * speed);

        if self.launch_ball(release_pos, release_vel, omega).is_err() {
            return false;
        }
        self.ball.last_hitter_id = a.id;
        self.ball.last_hitting_team = a.team;
        self.ball.pass_origin_id = a.id;
        self.ball.pass_origin_team = a.team;
        self.ball.release_cooldown_ticks = (self.sim_hz / 8).max(1) as u16;
        self.last_shooter_team = a.team;
        if tp.offside_enabled {
            self.offside_snapshot_mask = self.compute_soccer_offside_mask(a.team, a.id);
        }
        true
    }

    /// FIFA Law 11: X coordinate of the second-last defending opponent for `attacking_team`.
    /// Team 0 attacks `+x` (defenders are Team 1 near `+half_length_x`); Team 1 attacks `-x`.
    pub fn soccer_second_last_defender_x(&self, attacking_team: u8) -> Fixed64 {
        let atk = attacking_team & 1;
        let active_n = (self.active_athlete_count as usize).min(MAX_ATHLETES);
        let mut count = 0usize;
        if atk == 0 {
            let mut max1 = Fixed64::MIN;
            let mut max2 = Fixed64::MIN;
            for a in &self.athletes[..active_n] {
                if !a.active || (a.team & 1) == atk {
                    continue;
                }
                count += 1;
                if a.pos.x >= max1 {
                    max2 = max1;
                    max1 = a.pos.x;
                } else if a.pos.x > max2 {
                    max2 = a.pos.x;
                }
            }
            if count >= 2 {
                max2
            } else if count == 1 {
                max1
            } else {
                self.spec.arena.half_length_x
            }
        } else {
            let mut min1 = Fixed64::MAX;
            let mut min2 = Fixed64::MAX;
            for a in &self.athletes[..active_n] {
                if !a.active || (a.team & 1) == atk {
                    continue;
                }
                count += 1;
                if a.pos.x <= min1 {
                    min2 = min1;
                    min1 = a.pos.x;
                } else if a.pos.x < min2 {
                    min2 = a.pos.x;
                }
            }
            if count >= 2 {
                min2
            } else if count == 1 {
                min1
            } else {
                -self.spec.arena.half_length_x
            }
        }
    }

    /// FIFA Law 11 effective offside line X coordinate for `attacking_team`:
    /// `max(0, ball.x, second_last_defender_x)` for Team 0 (`+x`), mirrored for Team 1 (`-x`).
    pub fn soccer_offside_line_x(&self, attacking_team: u8) -> Fixed64 {
        let def2 = self.soccer_second_last_defender_x(attacking_team);
        if (attacking_team & 1) == 0 {
            Fixed64::ZERO.max(self.ball.pos.x).max(def2)
        } else {
            Fixed64::ZERO.min(self.ball.pos.x).min(def2)
        }
    }

    /// FIFA Law 11 exact offside position check for `athlete_idx` when `attacking_team` plays a pass.
    /// Returns `true` iff the athlete is an active teammate (`!= passer_id`) strictly:
    /// 1. In the opponents' half of the field (`x > 0` for Team 0; `x < 0` for Team 1),
    /// 2. Nearer the opponents' goal line than the ball, AND
    /// 3. Nearer the opponents' goal line than the second-last opponent (level is ONSIDE!).
    pub fn is_athlete_in_offside_position(
        &self,
        athlete_idx: usize,
        attacking_team: u8,
        passer_id: u8,
    ) -> bool {
        let active_n = (self.active_athlete_count as usize).min(MAX_ATHLETES);
        if athlete_idx >= active_n {
            return false;
        }
        let a = &self.athletes[athlete_idx];
        let atk = attacking_team & 1;
        if !a.active || (a.team & 1) != atk || a.id == passer_id {
            return false;
        }
        let line_x = self.soccer_offside_line_x(atk);
        if atk == 0 {
            a.pos.x > line_x
        } else {
            a.pos.x < line_x
        }
    }

    /// Compute the 22-bit FIFA Law 11 offside bitmask across all active teammates of `attacking_team`.
    pub fn compute_soccer_offside_mask(&self, attacking_team: u8, passer_id: u8) -> u32 {
        let active_n = (self.active_athlete_count as usize).min(MAX_ATHLETES);
        let atk = attacking_team & 1;
        let line_x = self.soccer_offside_line_x(atk);
        let mut mask = 0u32;
        for idx in 0..active_n {
            let a = &self.athletes[idx];
            if !a.active || (a.team & 1) != atk || a.id == passer_id {
                continue;
            }
            let offside = if atk == 0 {
                a.pos.x > line_x
            } else {
                a.pos.x < line_x
            };
            if offside {
                mask |= 1u32 << idx;
            }
        }
        mask
    }

    /// Frameless continuous-time evaluator for ANY display refresh rate (60 Hz, VRR, 1000 Hz, beam-racing).
    ///
    /// Uses Cubic Hermite `C¹` interpolation over `(prev_ball_pos, prev_ball_vel, ball.pos, ball.vel)`
    /// on smooth flight intervals (sub-0.1 mm accuracy even at 150 mph) and switches to crisp linear
    /// interpolation on collision ticks to avoid spline overshoot across sharp bounces.
    #[inline]
    pub fn evaluate_continuous(&self, alpha: Fixed64) -> ContinuousBallPose {
        let t = alpha.clamp(Fixed64::ZERO, Fixed64::ONE);
        if self.prev_had_collision {
            return ContinuousBallPose {
                pos: self.prev_ball_pos.lerp(self.ball.pos, t),
                vel: self.prev_ball_vel.lerp(self.ball.vel, t),
                used_hermite: false,
            };
        }

        let t2 = t * t;
        let t3 = t2 * t;
        let two = Fixed64::TWO;
        let three = Fixed64::from_int(3);

        // Cubic Hermite basis functions
        let h00 = two * t3 - three * t2 + Fixed64::ONE;
        let h10 = t3 - two * t2 + t;
        let h01 = -two * t3 + three * t2;
        let h11 = t3 - t2;

        let m0 = self.prev_ball_vel.scale(self.dt);
        let m1 = self.ball.vel.scale(self.dt);
        let pos = self.prev_ball_pos.scale(h00)
            + m0.scale(h10)
            + self.ball.pos.scale(h01)
            + m1.scale(h11);

        // First derivative of Cubic Hermite basis (divided by dt) gives continuous velocity
        let six = Fixed64::from_int(6);
        let dh00 = six * t2 - six * t;
        let dh10 = three * t2 - Fixed64::from_int(4) * t + Fixed64::ONE;
        let dh01 = -six * t2 + six * t;
        let dh11 = three * t2 - two * t;
        let inv_dt = Fixed64::from_int(self.sim_hz as i64);
        let vel = (self.prev_ball_pos.scale(dh00) + self.ball.pos.scale(dh01)).scale(inv_dt)
            + self.prev_ball_vel.scale(dh10)
            + self.ball.vel.scale(dh11);

        ContinuousBallPose {
            pos,
            vel,
            used_hermite: true,
        }
    }

    /// Compute total translational + rotational mechanical kinetic energy of the ball (in Joules).
    #[inline]
    pub fn ball_kinetic_energy(&self) -> Fixed64 {
        let m = self.spec.ball.mass_kg;
        let r = self.spec.ball.radius_m;
        let alpha = self.spec.ball.inertia_factor;
        let v_sq = self.ball.vel.norm_sq();
        let w_sq = self.ball.omega.norm_sq();
        let trans = Fixed64::HALF * m * v_sq;
        let rot = Fixed64::HALF * alpha * m * r * r * w_sq;
        trans + rot
    }

    /// USAPA 2026 §9.A foot-circle Non-Volley Zone ("Kitchen") collider.
    /// Returns `true` if athlete `athlete_idx` touches the NVZ interior or NVZ line (`|x| <= nvz_depth + foot_r`).
    #[inline]
    pub fn is_athlete_in_nvz(&self, athlete_idx: usize) -> bool {
        if self.spec.net.nvz_depth <= Fixed64::ZERO || athlete_idx >= (self.active_athlete_count as usize).min(MAX_ATHLETES) {
            return false;
        }
        let a = &self.athletes[athlete_idx];
        if !a.active {
            return false;
        }
        let foot_radius = Fixed64::from_f64(0.14);
        a.pos.x.abs() <= self.spec.net.nvz_depth + foot_radius
    }

    /// USAPA 2026 §9.B kinematic momentum stopping-distance predictor.
    /// Returns `true` if athlete `athlete_idx` is already touching the NVZ OR their forward
    /// velocity toward the net will carry them across the NVZ line under `surface.athlete_decel`.
    #[inline]
    pub fn athlete_nvz_momentum_projected_entry(&self, athlete_idx: usize) -> bool {
        if self.spec.net.nvz_depth <= Fixed64::ZERO || athlete_idx >= (self.active_athlete_count as usize).min(MAX_ATHLETES) {
            return false;
        }
        if self.is_athlete_in_nvz(athlete_idx) {
            return true;
        }
        let a = &self.athletes[athlete_idx];
        if !a.active {
            return false;
        }
        // Moving toward x = 0 net? (pos.x < 0 and vel.x > 0) OR (pos.x > 0 and vel.x < 0)
        let moving_toward_net = (a.pos.x < Fixed64::ZERO && a.vel.x > Fixed64::ZERO)
            || (a.pos.x > Fixed64::ZERO && a.vel.x < Fixed64::ZERO);
        if !moving_toward_net {
            return false;
        }
        let decel = self.spec.surface.athlete_decel.max(Fixed64::ONE);
        let vx_abs = a.vel.x.abs();
        let stop_dist = (vx_abs * vx_abs) / (Fixed64::TWO * decel);
        let projected_abs_x = (a.pos.x.abs() - stop_dist).max(Fixed64::ZERO);
        let foot_radius = Fixed64::from_f64(0.14);
        projected_abs_x <= self.spec.net.nvz_depth + foot_radius
    }
}

/// Compute bit-exact FNV-1a 64-bit hash over the entire quantized simulation state.
pub fn world_state_hash(world: &WorldState) -> u64 {
    let mut h = Fnv1a64::new();
    h.write_u8(world.spec.sport_id as u8);
    h.write_u8(world.spec.surface.kind as u8);
    h.write_u64(world.tick);
    h.write_u64(world.rng_seed);
    h.write_fixed(world.tick_accum_q32);

    // Ball state
    h.write_vec3(world.ball.pos);
    h.write_vec3(world.ball.vel);
    h.write_vec3(world.ball.omega);
    h.write_vec3(world.ball.orientation);
    h.write_vec3(world.ball.shot_origin);
    h.write_u8(world.ball.last_hitter_id);
    h.write_u8(world.ball.last_hitting_team);
    h.write_u8(world.ball.in_flight as u8);

    // Team-sport multi-body state (gated on `team_physics.enabled` so 1v1 racket sports pay 0 ns).
    if world.spec.team_physics.enabled {
        h.write_u8(world.ball.carrier_id);
        h.write_u8(world.ball.pass_origin_id);
        h.write_u8(world.ball.pass_origin_team);
        h.write_u8(world.ball.touched_rim_or_board as u8);
        h.write_u8(world.ball.touched_ground_since_release as u8);
        h.write_u16(world.ball.release_cooldown_ticks);
        h.write_u32(world.offside_snapshot_mask);
        h.write_fixed(world.line_of_scrimmage_x);
        h.write_u8(world.last_shooter_team);
        h.write_u16(world.tackle_cooldown_ticks);
    }

    // Active athletes only (0..active_athlete_count) so 1v1/2v2 pays zero hashing overhead.
    let active_n = (world.active_athlete_count as usize).min(MAX_ATHLETES);
    h.write_u8(active_n as u8);
    for a in &world.athletes[..active_n] {
        h.write_u8(a.id);
        h.write_u8(a.team);
        h.write_u8(a.active as u8);
        h.write_vec3(a.pos);
        h.write_vec3(a.vel);
        h.write_vec3(a.facing);
        h.write_fixed(a.charge);
        h.write_u8(a.charging as u8);
        h.write_u8(a.sweet_spot_active as u8);
        h.write_u8(a.diving as u8);
        h.write_fixed(a.dive_timer);
        h.write_fixed(a.recovery_timer);
        h.write_fixed(a.stamina);
        h.write_fixed(a.stature_scale);
    }

    h.finish()
}

/// Populate deterministic, strictly in-bounds team formations for `per_team` (`1..=11`) athletes/side.
fn build_team_formation(spec: &SportSpec, per_team: usize) -> [AthleteState; MAX_ATHLETES] {
    let mut athletes = [AthleteState::default(); MAX_ATHLETES];
    let face_right = Vec3Fixed::UNIT_X;
    let face_left = Vec3Fixed::new(Fixed64::NEG_ONE, Fixed64::ZERO, Fixed64::ZERO);

    let spawn = |athletes: &mut [AthleteState; MAX_ATHLETES],
                 idx: usize,
                 team: u8,
                 x: Fixed64,
                 z: Fixed64| {
        athletes[idx] = AthleteState {
            id: idx as u8,
            team,
            active: true,
            pos: Vec3Fixed::new(x, Fixed64::ZERO, z),
            facing: if team == 0 { face_right } else { face_left },
            ..AthleteState::default()
        };
    };

    if per_team == 1 {
        let x_offset = if spec.arena.half_length_x < Fixed64::from_int(4) {
            spec.arena.half_length_x * Fixed64::from_f64(0.85)
        } else {
            (spec.arena.half_length_x * Fixed64::from_f64(0.65)).max(Fixed64::from_int(3))
        };
        spawn(&mut athletes, 0, 0, -x_offset, Fixed64::ZERO);
        spawn(&mut athletes, 1, 1, x_offset, Fixed64::ZERO);
        return athletes;
    }

    match (spec.sport_id, per_team) {
        (SportId::TennisItf | SportId::PickleballUsapa2026, 2) => {
            let base_x = spec.arena.half_length_x * Fixed64::from_f64(0.88);
            let net_x = if spec.sport_id == SportId::PickleballUsapa2026 {
                // Net partner stands cleanly behind the 2.13 m Non-Volley Zone line.
                (spec.net.nvz_depth + Fixed64::from_f64(0.35)).min(base_x)
            } else {
                spec.arena.service_line_x * Fixed64::from_f64(0.65)
            };
            let z_off = spec.arena.half_width_z * Fixed64::from_f64(0.45);
            // Team 0: baseline server + net partner
            spawn(&mut athletes, 0, 0, -base_x, -z_off);
            spawn(&mut athletes, 1, 0, -net_x, z_off);
            // Team 1: mirrored receiver + net partner
            spawn(&mut athletes, 2, 1, base_x, z_off);
            spawn(&mut athletes, 3, 1, net_x, -z_off);
        }
        (SportId::PadelFip, 2) => {
            // Regulation FIP 2v2 Padel alignment (behind 6.95 m service line + net volleyer) inside 10m x 5m.
            spawn(&mut athletes, 0, 0, Fixed64::from_f64(-7.8), Fixed64::from_f64(-2.2));
            spawn(&mut athletes, 1, 0, Fixed64::from_f64(-3.2), Fixed64::from_f64(2.2));
            spawn(&mut athletes, 2, 1, Fixed64::from_f64(7.8), Fixed64::from_f64(2.2));
            spawn(&mut athletes, 3, 1, Fixed64::from_f64(3.2), Fixed64::from_f64(-2.2));
        }
        (SportId::BadmintonBwf, 2) => {
            // Regulation BWF 2v2 Badminton front-back doubles alignment inside 6.70m x 3.05m half-court.
            spawn(&mut athletes, 0, 0, Fixed64::from_f64(-4.6), Fixed64::from_f64(-1.1));
            spawn(&mut athletes, 1, 0, Fixed64::from_f64(-2.2), Fixed64::from_f64(1.1));
            spawn(&mut athletes, 2, 1, Fixed64::from_f64(4.6), Fixed64::from_f64(1.1));
            spawn(&mut athletes, 3, 1, Fixed64::from_f64(2.2), Fixed64::from_f64(-1.1));
        }
        (SportId::BaseballMlb, 9) => {
            // Regulation MLB 9-man defensive diamond alignment (P, C, 1B, 2B, 3B, SS, LF, CF, RF)
            // mirrored across the 61.0m x 50.0m arena for symmetric deterministic 9v9 matchups.
            const MLB_9: [(f64, f64); 9] = [
                (-18.44, 0.0),  // Pitcher (60 ft 6 in rubber)
                (-2.0, 0.0),    // Catcher (behind home plate)
                (-20.0, 18.0),  // 1B
                (-31.0, 9.0),   // 2B
                (-20.0, -18.0), // 3B
                (-31.0, -9.0),  // SS
                (-50.0, -28.0), // LF
                (-56.0, 0.0),   // CF
                (-50.0, 28.0),  // RF
            ];
            for (i, &(x, z)) in MLB_9.iter().enumerate() {
                spawn(&mut athletes, i, 0, Fixed64::from_f64(x), Fixed64::from_f64(z));
                spawn(&mut athletes, 9 + i, 1, Fixed64::from_f64(-x), Fixed64::from_f64(-z));
            }
        }
        (SportId::VolleyballFivb, 6) => {
            // Regulation FIVB 6v6 indoor rotation (3 front-row attackers/blockers + 3 back-row defenders)
            // cleanly inside 9.0 m x 4.5 m half-bounds and partitioned by the 3.0 m attack line.
            const VB_6: [(f64, f64); 6] = [
                (-6.2, 3.0),  // Pos 1: Right-back / server
                (-1.8, 3.0),  // Pos 2: Right-front (opposite)
                (-1.8, 0.0),  // Pos 3: Middle blocker
                (-1.8, -3.0), // Pos 4: Left-front (outside hitter)
                (-6.2, -3.0), // Pos 5: Left-back
                (-6.8, 0.0),  // Pos 6: Middle-back (libero)
            ];
            for (i, &(x, z)) in VB_6.iter().enumerate() {
                spawn(&mut athletes, i, 0, Fixed64::from_f64(x), Fixed64::from_f64(z));
                spawn(&mut athletes, 6 + i, 1, Fixed64::from_f64(-x), Fixed64::from_f64(-z));
            }
        }
        (SportId::BasketballNbaFiba, 5) => {
            // Full-court 5v5 NBA/FIBA alignment (PG, SG, SF, PF, C) inside 14.325m x 7.62m half-bounds.
            const NBA_5: [(f64, f64); 5] = [
                (-1.5, 0.0),   // PG (top of key / ball handler)
                (-3.8, -5.2),  // SG (left wing)
                (-3.8, 5.2),   // SF (right wing)
                (-7.2, -3.0),  // PF (high/low elbow)
                (-9.8, 1.8),   // C  (paint anchor)
            ];
            for (i, &(x, z)) in NBA_5.iter().enumerate() {
                spawn(&mut athletes, i, 0, Fixed64::from_f64(x), Fixed64::from_f64(z));
                spawn(&mut athletes, 5 + i, 1, Fixed64::from_f64(-x), Fixed64::from_f64(-z));
            }
        }
        (SportId::SoccerFifa, 11) => {
            // Regulation 11v11 FIFA GK + 4-3-3 kickoff shape inside 52.5m x 34.0m half-bounds.
            const FIFA_433: [(f64, f64); 11] = [
                (-49.0, 0.0),   // GK
                (-35.0, -22.0), // LB
                (-36.5, -8.5),  // LCB
                (-36.5, 8.5),   // RCB
                (-35.0, 22.0),  // RB
                (-24.0, 0.0),   // CDM
                (-18.0, -13.0), // LCM
                (-18.0, 13.0),  // RCM
                (-6.0, -21.0),  // LW
                (-2.5, 0.0),    // ST
                (-6.0, 21.0),   // RW
            ];
            for (i, &(x, z)) in FIFA_433.iter().enumerate() {
                spawn(&mut athletes, i, 0, Fixed64::from_f64(x), Fixed64::from_f64(z));
                spawn(&mut athletes, 11 + i, 1, Fixed64::from_f64(-x), Fixed64::from_f64(-z));
            }
        }
        (SportId::FootballNfl, 11) => {
            // Regulation 11v11 NFL Pro-Set Shotgun Offense (Team 0, x < 0) vs 4-3 Defense (Team 1, x > 0)
            // lined up cleanly across the x = 0 line of scrimmage inside 45.72m x 24.38m field bounds.
            const NFL_OFFENSE: [(f64, f64); 11] = [
                (-0.7, 0.0),    // C
                (-0.9, -1.4),   // LG
                (-0.9, 1.4),    // RG
                (-1.1, -2.8),   // LT
                (-1.1, 2.8),    // RT
                (-1.1, 4.4),    // TE
                (-4.8, 0.0),    // QB (shotgun)
                (-5.8, -2.0),   // RB
                (-1.0, -16.0),  // WR-L
                (-1.8, -9.0),   // WR-Slot
                (-1.0, 16.0),   // WR-R
            ];
            const NFL_DEFENSE: [(f64, f64); 11] = [
                (0.8, -1.3),    // DT-L
                (0.8, 1.3),     // DT-R
                (0.9, -3.5),    // DE-L
                (0.9, 3.5),     // DE-R
                (4.2, 0.0),     // MLB
                (4.0, -5.0),    // OLB-L
                (4.0, 5.0),     // OLB-R
                (4.5, -16.0),   // CB-L
                (4.5, 16.0),    // CB-R
                (9.5, 6.5),     // SS
                (13.5, -2.5),   // FS
            ];
            for (i, &(x, z)) in NFL_OFFENSE.iter().enumerate() {
                spawn(&mut athletes, i, 0, Fixed64::from_f64(x), Fixed64::from_f64(z));
            }
            for (i, &(x, z)) in NFL_DEFENSE.iter().enumerate() {
                spawn(&mut athletes, 11 + i, 1, Fixed64::from_f64(x), Fixed64::from_f64(z));
            }
        }
        _ => {
            // Deterministic multi-rank formation for any custom roster size (e.g., 3v3, 7v7).
            let ranks = if per_team <= 3 { 1 } else if per_team <= 6 { 2 } else { 3 };
            let cols = per_team.div_ceil(ranks);
            let x_min = spec.arena.half_length_x * Fixed64::from_f64(0.18);
            let x_max = spec.arena.half_length_x * Fixed64::from_f64(0.82);
            let z_span = spec.arena.half_width_z * Fixed64::from_f64(0.70);
            for i in 0..per_team {
                let rank = i / cols;
                let col = i % cols;
                let x_t = if ranks > 1 {
                    Fixed64::from_ratio(rank as i64, (ranks - 1) as i64)
                } else {
                    Fixed64::HALF
                };
                let z_t = if cols > 1 {
                    Fixed64::from_ratio(col as i64, (cols - 1) as i64) * Fixed64::TWO - Fixed64::ONE
                } else {
                    Fixed64::ZERO
                };
                let x = x_min + (x_max - x_min) * x_t;
                let z = z_span * z_t;
                spawn(&mut athletes, i, 0, -x, z);
                spawn(&mut athletes, per_team + i, 1, x, -z);
            }
        }
    }

    athletes
}

/// Advance `world` by exactly one simulation tick (`world.dt = 1 / world.sim_hz`),
/// returning sport-blind observations.
pub fn step_world(world: &mut WorldState, controls: &[AthleteInput; MAX_ATHLETES]) -> WorldObservation {
    let mut obs = WorldObservation::empty(world.tick);

    // Capture start-of-tick ball kinematics for frameless Cubic Hermite C¹ render evaluation.
    world.prev_ball_pos = world.ball.pos;
    world.prev_ball_vel = world.ball.vel;

    let team_enabled = world.spec.team_physics.enabled;
    if team_enabled {
        if world.ball.release_cooldown_ticks > 0 {
            world.ball.release_cooldown_ticks -= 1;
        }
        if world.tackle_cooldown_ticks > 0 {
            world.tackle_cooldown_ticks -= 1;
        }
    }

    // 1. Update athlete locomotion, early charge, dive lunge, and ball strikes/pass releases.
    step_athletes(world, controls, &mut obs);

    // 1b. Team-sport multi-body contact separation, basketball screens, and tackle/steal contacts.
    if team_enabled {
        let carrier_collided_opp = resolve_athlete_collisions_and_screens(world, &mut obs);
        resolve_tackle_and_steal_contacts(world, controls, carrier_collided_opp, &mut obs);
    }

    // 2. Ball integration: smooth dribble/carry pocket if possessed, freeze on NFL tackle dead ball,
    //    otherwise RK4 + swept CCD.
    if team_enabled && world.ball.carrier_id != u8::MAX {
        step_carried_ball(world);
    } else if team_enabled && obs.tackle_contact && world.spec.team_physics.forward_pass_enabled {
        // NFL tackle down-by-contact: play ends immediately with ball dead at tackle spot.
        world.prev_had_collision = true;
    } else {
        // Integrate ball aerodynamics & gravity via 4th-order Runge-Kutta over `world.dt`.
        let p0 = world.ball.pos;
        let (v_rk4, w_rk4, ori_rk4, dp_rk4) = rk4_integrate_ball(world);
        world.ball.vel = v_rk4;
        world.ball.omega = w_rk4;
        world.ball.orientation = ori_rk4;
        finish_ball_flight_step(world, controls, p0, dp_rk4, &mut obs);
    }

    obs.ball_carrier_id = world.ball.carrier_id;
    world.tick = world.tick.wrapping_add(1);
    obs.tick = world.tick;
    obs
}

/// Complete swept CCD, net crossing, scoring sensors, containment clamp, and team-sport
/// loose-ball capture after RK4 integration. Shared verbatim by `step_world` and wide-lane
/// SIMD `simd_q32::step_4_q32` for bit-exact collision/rule parity.
#[inline]
pub(crate) fn finish_ball_flight_step(
    world: &mut WorldState,
    controls: &[AthleteInput; MAX_ATHLETES],
    p0: Vec3Fixed,
    dp_rk4: Vec3Fixed,
    obs: &mut WorldObservation,
) {
    let team_enabled = world.spec.team_physics.enabled;

    // Fast airborne-flight bypass: when the trajectory segment p0 -> p1 is provably clear of
    // ground, net slab, enclosure walls, hoops, goals, and safety containment, commit p1 directly
    // without entering the multi-subimpact swept CCD loop (~95% of 240 Hz flight ticks).
    let seg_end = p0 + dp_rk4;
    let r = world.spec.ball.radius_m;
    let ground_clear = p0.y > r + Fixed64::EPSILON && seg_end.y >= r;
    let net_clear = if world.spec.net.present {
        let slab = r + world.spec.net.post_radius;
        (p0.x > slab && seg_end.x > slab) || (p0.x < -slab && seg_end.x < -slab)
    } else {
        true
    };
    let contain_clear = seg_end.x.abs() <= world.spec.arena.containment_x
        && seg_end.z.abs() <= world.spec.arena.containment_z
        && seg_end.y <= world.spec.arena.containment_y;
    let extra_clear = (!world.spec.enclosure.present
        || {
            let sx = world.spec.enclosure.back_x - r - Fixed64::EPSILON;
            let sz = world.spec.enclosure.side_z - r - Fixed64::EPSILON;
            p0.x.abs() < sx && seg_end.x.abs() < sx && p0.z.abs() < sz && seg_end.z.abs() < sz
        })
        && (!world.spec.hoop.present
            || {
                let eff_bb = r + Fixed64::from_raw(64_424_509); // round(0.015 * 2^32)
                let rim_reach = world.spec.hoop.rim_radius + r + world.spec.hoop.tube_radius;
                let hx = (world.spec.hoop.backboard_x - eff_bb - Fixed64::EPSILON)
                    .min(world.spec.hoop.hoop_x - rim_reach - Fixed64::EPSILON);
                p0.x.abs() < hx && seg_end.x.abs() < hx
            })
        && (!world.spec.goal.present
            || {
                let gx = world.spec.goal.goal_line_x
                    - (r + world.spec.goal.post_radius)
                    - Fixed64::EPSILON;
                p0.x.abs() < gx && seg_end.x.abs() < gx
            });

    if ground_clear && net_clear && contain_clear && extra_clear {
        world.ball.pos = seg_end;
        world.prev_had_collision = obs.athlete_struck != u8::MAX;
        if team_enabled {
            resolve_ball_capture_and_sensors(world, controls, obs);
        }
        return;
    }

    // 3. Swept CCD / TOI resolution over trajectory segment p0 -> p0 + dp_rk4.
    resolve_swept_ccd(world, p0, dp_rk4, obs);
    world.prev_had_collision = obs.collision != CollisionKind::None || obs.athlete_struck != u8::MAX;

    if team_enabled {
        if obs.hit_rim || obs.hit_backboard {
            world.ball.touched_rim_or_board = true;
        }
        if obs.bounced_ground {
            if world.spec.team_physics.forward_pass_enabled
                && world.ball.pass_origin_id != u8::MAX
                && !world.ball.touched_ground_since_release
            {
                // NFL Rule 8: Forward pass hitting the turf before reception is incomplete.
                obs.pass_incomplete = true;
                world.ball.pass_origin_id = u8::MAX;
                world.ball.pass_origin_team = u8::MAX;
            }
            world.ball.touched_ground_since_release = true;
        }
    }

    // 4. Net crossing check (when net collider is present and ball was not blocked).
    if world.spec.net.present {
        let p1_x = world.ball.pos.x;
        if p0.x < Fixed64::ZERO && p1_x >= Fixed64::ZERO {
            obs.crossed_net = true;
            obs.crossed_net_dir = 1;
        } else if p0.x > Fixed64::ZERO && p1_x <= Fixed64::ZERO {
            obs.crossed_net = true;
            obs.crossed_net_dir = -1;
        }
    }

    // 5. Scoring sensor checks (basketball hoop & soccer/football goal crossing).
    check_scoring_sensors(world, p0, obs);
    if team_enabled && obs.scored_side != 0 {
        world.ball.touched_rim_or_board = false;
        world.last_shooter_team = u8::MAX;
        world.offside_snapshot_mask = 0;
    }

    // 6. Safety containment clamp so extreme stress probes never overflow Fixed64.
    obs.left_arena = world.ball.pos.x.abs() > world.spec.arena.containment_x
        || world.ball.pos.z.abs() > world.spec.arena.containment_z
        || world.ball.pos.y > world.spec.arena.containment_y;
    clamp_containment(world);

    // 7. Team-sport loose-ball pickup, pass reception, interception, offside & rebound sensors.
    if team_enabled && obs.scored_side == 0 {
        resolve_ball_capture_and_sensors(world, controls, obs);
    }
}

/// Step `world` over an arbitrary elapsed `dt` using an exact `world.sim_hz` fixed-step accumulator.
///
/// Running `N` ticks of `1/sim_hz s` vs chunked frames produces bit-identical `world_state_hash` values.
pub fn step_world_accum(
    world: &mut WorldState,
    controls: &[AthleteInput; MAX_ATHLETES],
    dt_seconds: Fixed64,
    max_substeps: u32,
) -> WorldObservation {
    let mut ticks_delta = (dt_seconds * Fixed64::from_int(world.sim_hz as i64)).max(Fixed64::ZERO);
    // Snap exact fixed-rate frame deltas (1/240, 1/120, 1/60, 1/30 s) whose Q32.32 quantization
    // differs from an integer tick count by < 512 ULPs (~1.2e-7 ticks).
    let nearest_tick = (ticks_delta.raw() + (Fixed64::ONE_RAW >> 1)) >> Fixed64::FRAC_BITS;
    let nearest_raw = nearest_tick << Fixed64::FRAC_BITS;
    if (ticks_delta.raw() - nearest_raw).abs() <= 512 {
        ticks_delta = Fixed64::from_raw(nearest_raw);
    }
    world.tick_accum_q32 += ticks_delta;

    let mut last_obs = WorldObservation::empty(world.tick);

    let mut steps_run = 0u32;
    while world.tick_accum_q32 >= Fixed64::ONE && steps_run < max_substeps {
        world.tick_accum_q32 -= Fixed64::ONE;
        let obs = step_world(world, controls);
        merge_observations(&mut last_obs, obs);
        steps_run += 1;
    }
    last_obs
}

fn merge_observations(acc: &mut WorldObservation, step: WorldObservation) {
    acc.tick = step.tick;
    if step.collision != CollisionKind::None {
        acc.collision = step.collision;
        acc.collision_pos = step.collision_pos;
    }
    acc.left_arena |= step.left_arena;
    acc.bounced_ground |= step.bounced_ground;
    if step.bounced_ground {
        acc.bounce_in_bounds = step.bounce_in_bounds;
        acc.pre_bounce_ke = step.pre_bounce_ke;
        acc.post_bounce_ke = step.post_bounce_ke;
    }
    if step.crossed_net {
        acc.crossed_net = true;
        acc.crossed_net_dir = step.crossed_net_dir;
    }
    acc.hit_net_mesh |= step.hit_net_mesh;
    acc.hit_net_cord |= step.hit_net_cord;
    acc.hit_net_post |= step.hit_net_post;
    acc.hit_wall_glass |= step.hit_wall_glass;
    acc.hit_wall_mesh |= step.hit_wall_mesh;
    acc.hit_backboard |= step.hit_backboard;
    acc.hit_rim |= step.hit_rim;
    acc.hit_goal_post |= step.hit_goal_post;
    if step.scored_side != 0 {
        acc.scored_side = step.scored_side;
        acc.shot_points = step.shot_points;
    }
    if step.athlete_struck != u8::MAX {
        acc.athlete_struck = step.athlete_struck;
        acc.sweet_spot_strike |= step.sweet_spot_strike;
    }
    acc.ball_carrier_id = step.ball_carrier_id;
    acc.athlete_contacts = acc.athlete_contacts.saturating_add(step.athlete_contacts);
    if step.pass_released_by != u8::MAX {
        acc.pass_released_by = step.pass_released_by;
    }
    if step.pass_receiver_id != u8::MAX {
        acc.pass_receiver_id = step.pass_receiver_id;
    }
    acc.pass_completed |= step.pass_completed;
    acc.pass_intercepted |= step.pass_intercepted;
    acc.pass_incomplete |= step.pass_incomplete;
    if step.offside_detected {
        acc.offside_detected = true;
        acc.offside_athlete_id = step.offside_athlete_id;
        acc.offside_team = step.offside_team;
    }
    if step.tackle_contact {
        acc.tackle_contact = true;
        acc.tackler_id = step.tackler_id;
        acc.tackled_id = step.tackled_id;
        acc.tackle_spot_x = step.tackle_spot_x;
    }
    if step.rebound_athlete_id != u8::MAX {
        acc.rebound_athlete_id = step.rebound_athlete_id;
        acc.rebound_offensive |= step.rebound_offensive;
        acc.rebound_defensive |= step.rebound_defensive;
    }
    if step.screen_contact {
        acc.screen_contact = true;
        acc.screen_legal = step.screen_legal;
        acc.screener_id = step.screener_id;
        acc.screened_id = step.screened_id;
    }
}

/// Arcade-crisp athlete locomotion controller: tight momentum, early shot charge,
/// sweet-spot detection, dive lunge, post-dive recovery lock, and carrier pass/shot release.
pub(crate) fn step_athletes(
    world: &mut WorldState,
    controls: &[AthleteInput; MAX_ATHLETES],
    obs: &mut WorldObservation,
) {
    let surf = world.spec.surface;
    let arena = world.spec.arena;
    let tp = world.spec.team_physics;
    let limits = world.spec.athlete;
    let dt = world.dt;
    const SWEET_MIN: Fixed64 = Fixed64::from_raw(3_350_074_491); // 0.78
    const SWEET_MAX: Fixed64 = Fixed64::from_raw(4_080_218_931); // 0.95
    let sweet_min = SWEET_MIN;
    let sweet_max = SWEET_MAX;

    let active_n = (world.active_athlete_count as usize).min(MAX_ATHLETES);
    let mut pending_offside_snapshot: Option<(u8, u8)> = None;
    let runoff_x = arena.half_length_x + limits.runoff_m;
    let runoff_z = arena.half_width_z + limits.runoff_m;
    let dt_nonneg = dt.0 >= 0;

    for idx in 0..active_n {
        let a = &mut world.athletes[idx];
        if !a.active {
            continue;
        }
        let inp = controls[idx];
        let is_carrier = tp.enabled && world.ball.carrier_id == a.id;

        // Fast idle skip: zero input, zero motion, zero timers, not charging -> provable no-op.
        if inp.move_x.0 == 0
            && inp.move_z.0 == 0
            && !inp.charge_held
            && !inp.strike_pressed
            && !inp.dive_pressed
            && a.vel.x.0 == 0
            && a.vel.z.0 == 0
            && a.dive_timer.0 == 0
            && a.recovery_timer.0 == 0
            && !a.charging
            && !a.sweet_spot_active
        {
            continue;
        }

        // Update dive & recovery timers
        if a.dive_timer > Fixed64::ZERO {
            a.dive_timer = (a.dive_timer - dt).max(Fixed64::ZERO);
            if a.dive_timer == Fixed64::ZERO {
                a.diving = false;
            }
        }
        if a.recovery_timer > Fixed64::ZERO {
            a.recovery_timer = (a.recovery_timer - dt).max(Fixed64::ZERO);
        }

        let (move_dir, move_unit, has_move) =
            if inp.move_x == Fixed64::ZERO && inp.move_z == Fixed64::ZERO {
                (Vec3Fixed::ZERO, Vec3Fixed::ZERO, false)
            } else {
                let mx = inp.move_x;
                let mz = inp.move_z;
                let mv = Vec3Fixed::new(mx, Fixed64::ZERO, mz);
                let mag = if mz.0 == 0 && mx.0 != i64::MIN {
                    mx.abs()
                } else if mx.0 == 0 && mz.0 != i64::MIN {
                    mz.abs()
                } else {
                    let sq = ((mx.0 as i128) * (mx.0 as i128)) as u128
                        + ((mz.0 as i128) * (mz.0 as i128)) as u128;
                    Fixed64::sqrt_q64_64(if sq > i128::MAX as u128 {
                        i128::MAX
                    } else {
                        sq as i128
                    })
                };
                if mag > Fixed64::EPSILON {
                    let inv = mag.recip_exact();
                    let u = Vec3Fixed::new(mx.mul(inv), Fixed64::ZERO, mz.mul(inv));
                    (if mag > Fixed64::ONE { u } else { mv }, u, true)
                } else {
                    (mv, Vec3Fixed::ZERO, false)
                }
            };

        if a.recovery_timer > Fixed64::ZERO {
            // Slide deceleration during dive or tackle recovery
            if a.vel.x != Fixed64::ZERO || a.vel.z != Fixed64::ZERO {
                let v_mag = a.vel.norm();
                let drop = surf.athlete_decel * dt;
                if v_mag <= drop {
                    a.vel = Vec3Fixed::ZERO;
                } else {
                    a.vel = a.vel.scale((v_mag - drop) / v_mag);
                }
            }
        } else {
            let run_speed = surf.athlete_max_speed.min(limits.run_speed_mps) * a.stature_scale;
            let max_speed = if is_carrier { run_speed * tp.carrier_speed_scale } else { run_speed };
            let target_vx = if has_move { move_dir.x * max_speed } else { Fixed64::ZERO };
            let target_vz = if has_move { move_dir.z * max_speed } else { Fixed64::ZERO };
            let dx = target_vx - a.vel.x;
            let dz = target_vz - a.vel.z;
            if dx != Fixed64::ZERO || dz != Fixed64::ZERO {
                let diff = Vec3Fixed::new(dx, Fixed64::ZERO, dz);
                let diff_norm = diff.norm();
                let accel_budget = if has_move {
                    surf.athlete_accel * dt
                } else {
                    surf.athlete_decel * dt
                };
                if diff_norm <= accel_budget {
                    a.vel = Vec3Fixed::new(target_vx, Fixed64::ZERO, target_vz);
                } else if diff_norm > Fixed64::ZERO {
                    let s = accel_budget / diff_norm;
                    a.vel.x += dx * s;
                    a.vel.z += dz * s;
                }
            }
            if has_move {
                a.facing = move_unit;
            }
        }

        // Early charge accumulation
        if inp.charge_held && a.recovery_timer == Fixed64::ZERO {
            a.charging = true;
            a.charge = (a.charge + dt / limits.charge_time_s).min(Fixed64::ONE);
            a.sweet_spot_active = a.charge >= sweet_min && a.charge <= sweet_max;
        } else if !inp.strike_pressed {
            a.charging = false;
            a.sweet_spot_active = false;
        }

        let normal_reach = limits.reach_m * a.stature_scale;
        let dive_reach = limits.dive_reach_m * a.stature_scale;
        let within_contact_height = world.ball.pos.y <= limits.contact_height(a.stature_scale);

        // Fast-path: skip ball-distance norm() unless strike or dive was requested
        let mut dist_xz = Fixed64::MAX;
        if inp.dive_pressed || inp.strike_pressed {
            let to_ball = world.ball.pos - a.pos;
            dist_xz = Vec3Fixed::new(to_ball.x, Fixed64::ZERO, to_ball.z).norm();

            let should_dive = inp.dive_pressed
                || (!is_carrier
                    && inp.strike_pressed
                    && within_contact_height
                    && dist_xz > normal_reach
                    && dist_xz <= dive_reach
                    && a.recovery_timer == Fixed64::ZERO);

            if should_dive && limits.dive_time_s > Fixed64::ZERO
                && !a.diving && a.recovery_timer == Fixed64::ZERO
            {
                let dir = if dist_xz > Fixed64::EPSILON {
                    Vec3Fixed::new(to_ball.x, Fixed64::ZERO, to_ball.z).div_scalar(dist_xz)
                } else if has_move {
                    move_unit
                } else {
                    a.facing
                };
                a.vel = dir.scale(limits.dive_speed_mps * a.stature_scale);
                a.facing = dir;
                a.diving = true;
                a.dive_timer = limits.dive_time_s;
                a.recovery_timer = limits.recovery_time_s;
            }
        }

        // Integrate athlete position within arena runoff bounds (XZ-only locomotion)
        if a.vel.x != Fixed64::ZERO || a.vel.z != Fixed64::ZERO {
            if !(dt_nonneg
                && runoff_x.0 >= 0
                && ((a.pos.x == runoff_x && a.vel.x.0 > 0)
                    || (a.pos.x == -runoff_x && a.vel.x.0 < 0)))
            {
                a.pos.x = (a.pos.x + a.vel.x * dt).clamp(-runoff_x, runoff_x);
            }
            if !(dt_nonneg
                && runoff_z.0 >= 0
                && ((a.pos.z == runoff_z && a.vel.z.0 > 0)
                    || (a.pos.z == -runoff_z && a.vel.z.0 < 0)))
            {
                a.pos.z = (a.pos.z + a.vel.z * dt).clamp(-runoff_z, runoff_z);
            }
        }

        // Carrier pass / shot release (team sports when this athlete possesses the ball)
        if is_carrier && inp.strike_pressed && a.recovery_timer == Fixed64::ZERO {
            let sweet = a.charge >= sweet_min && a.charge <= sweet_max;
            let power_mult = Fixed64::ONE
                + a.charge * Fixed64::from_f64(0.22)
                + if sweet { Fixed64::from_f64(0.15) } else { Fixed64::ZERO };
            let target_dir_x = if a.team == 0 { Fixed64::ONE } else { Fixed64::NEG_ONE };
            let raw_aim = if inp.aim_x.abs() > Fixed64::EPSILON || inp.aim_z.abs() > Fixed64::EPSILON {
                Vec3Fixed::new(inp.aim_x, Fixed64::ZERO, inp.aim_z)
            } else if a.facing.norm_sq() > Fixed64::EPSILON {
                a.facing
            } else {
                Vec3Fixed::new(target_dir_x, Fixed64::ZERO, Fixed64::ZERO)
            };
            let aim = raw_aim.normalized();
            let release_pos = Vec3Fixed::new(
                a.pos.x + aim.x * tp.dribble_offset_m,
                tp.carry_height_m.max(world.spec.ball.radius_m),
                a.pos.z + aim.z * tp.dribble_offset_m,
            );

            let (new_vel, new_omega) = if inp.shot_type == ShotType::Pass {
                let speed = tp.pass_speed_mps * power_mult;
                let vel = Vec3Fixed::new(aim.x * speed, tp.pass_loft_mps, aim.z * speed);
                let omega = if tp.pass_axial_spin > Fixed64::ZERO {
                    vel.normalized().scale(tp.pass_axial_spin)
                } else {
                    Vec3Fixed::new(Fixed64::ZERO, Fixed64::ZERO, -aim.x * Fixed64::from_int(12))
                };
                obs.pass_released_by = a.id;
                (vel, omega)
            } else {
                let (base_speed, loft_vy, spin_y, spin_z_sign) = match inp.shot_type {
                    ShotType::Lob => (Fixed64::from_int(15), Fixed64::from_f64(11.5), Fixed64::ZERO, -target_dir_x * Fixed64::HALF),
                    ShotType::Shoot => (Fixed64::from_int(22), Fixed64::from_f64(7.2), Fixed64::ZERO, target_dir_x),
                    ShotType::Kick => (Fixed64::from_int(28), Fixed64::from_f64(5.2), Fixed64::from_int(18), Fixed64::ZERO),
                    _ => (Fixed64::from_int(24), Fixed64::from_f64(4.5), Fixed64::from_int(12), Fixed64::ZERO),
                };
                let speed = base_speed * power_mult;
                let vel = Vec3Fixed::new(aim.x * speed, loft_vy, aim.z * speed);
                let spin_mag = Fixed64::from_int(28) * power_mult;
                let omega = Vec3Fixed::new(Fixed64::ZERO, spin_y, spin_z_sign * spin_mag);
                (vel, omega)
            };

            world.ball.pos = release_pos;
            world.ball.vel = new_vel;
            world.ball.omega = new_omega;
            let v_norm = new_vel.norm();
            if v_norm > Fixed64::EPSILON {
                world.ball.orientation = new_vel.div_scalar(v_norm);
            }
            world.ball.shot_origin = release_pos;
            world.ball.carrier_id = u8::MAX;
            world.ball.last_hitter_id = a.id;
            world.ball.last_hitting_team = a.team;
            world.ball.pass_origin_id = a.id;
            world.ball.pass_origin_team = a.team;
            world.ball.touched_rim_or_board = false;
            world.ball.touched_ground_since_release = false;
            world.ball.release_cooldown_ticks = (world.sim_hz / 8).max(1) as u16;
            world.ball.in_flight = true;
            world.last_shooter_team = a.team;
            if tp.offside_enabled {
                pending_offside_snapshot = Some((a.team, a.id));
            }

            a.charge = Fixed64::ZERO;
            a.charging = false;
            a.sweet_spot_active = false;
            obs.athlete_struck = a.id;
            obs.sweet_spot_strike = sweet;
            continue;
        }

        // Free-ball strike contact execution (racket sports + loose ball strike in team sports)
        let ball_is_free = !tp.enabled || world.ball.carrier_id == u8::MAX;
        let reach_limit = if a.diving { dive_reach } else { normal_reach };
        if ball_is_free
            && within_contact_height
            && inp.strike_pressed
            && dist_xz <= reach_limit
            && (a.recovery_timer == Fixed64::ZERO || a.diving)
        {
            let sweet = a.charge >= sweet_min && a.charge <= sweet_max;
            let power_mult = Fixed64::ONE
                + a.charge * Fixed64::from_f64(0.22)
                + if sweet { Fixed64::from_f64(0.15) } else { Fixed64::ZERO };
            let target_dir_x = if a.team == 0 { Fixed64::ONE } else { Fixed64::NEG_ONE };
            let aim = Vec3Fixed::new(
                if inp.aim_x.abs() > Fixed64::EPSILON { inp.aim_x } else { target_dir_x },
                Fixed64::ZERO,
                inp.aim_z,
            )
            .normalized();

            let (base_speed, loft_vy, spin_y, spin_z_sign) = match inp.shot_type {
                ShotType::Topspin => (Fixed64::from_int(26), Fixed64::from_f64(4.8), Fixed64::ZERO, -target_dir_x),
                ShotType::Slice => (Fixed64::from_int(21), Fixed64::from_f64(3.2), Fixed64::ZERO, target_dir_x),
                ShotType::Lob => (Fixed64::from_int(15), Fixed64::from_f64(11.5), Fixed64::ZERO, -target_dir_x * Fixed64::HALF),
                ShotType::Flat | ShotType::Shoot | ShotType::Kick => {
                    (Fixed64::from_int(31), Fixed64::from_f64(3.6), Fixed64::from_int(18), Fixed64::ZERO)
                }
                ShotType::Pass => (Fixed64::from_int(16), Fixed64::from_f64(2.4), Fixed64::ZERO, Fixed64::ZERO),
            };

            let speed = base_speed * power_mult;
            let new_vel = Vec3Fixed::new(aim.x * speed, loft_vy, aim.z * speed);
            let spin_mag = Fixed64::from_int(180) * power_mult;
            let new_omega = Vec3Fixed::new(Fixed64::ZERO, spin_y, spin_z_sign * spin_mag);

            world.ball.vel = new_vel;
            world.ball.omega = new_omega;
            world.ball.shot_origin = world.ball.pos;
            world.ball.last_hitter_id = a.id;
            world.ball.last_hitting_team = a.team;
            world.ball.in_flight = true;
            if tp.enabled {
                world.ball.pass_origin_id = a.id;
                world.ball.pass_origin_team = a.team;
                world.ball.touched_rim_or_board = false;
                world.ball.touched_ground_since_release = false;
                world.ball.release_cooldown_ticks = (world.sim_hz / 8).max(1) as u16;
                world.last_shooter_team = a.team;
                if inp.shot_type == ShotType::Pass {
                    obs.pass_released_by = a.id;
                }
                if tp.offside_enabled {
                    pending_offside_snapshot = Some((a.team, a.id));
                }
            }

            a.charge = Fixed64::ZERO;
            a.charging = false;
            a.sweet_spot_active = false;
            obs.athlete_struck = a.id;
            obs.sweet_spot_strike = sweet;
        }
    }

    if let Some((team, passer_id)) = pending_offside_snapshot {
        world.offside_snapshot_mask = world.compute_soccer_offside_mask(team, passer_id);
    }
}

/// Deterministic 2-iteration XZ cylindrical athlete-athlete collision separation, passive inelastic
/// momentum exchange, and Basketball legal vs illegal moving screen sensor.
///
/// Returns the closest opposing athlete ID that physically collided with the active ball carrier
/// (`u8::MAX` if none) for Football/Soccer tackle contact resolution.
#[cold]
#[inline(never)]
fn resolve_athlete_collisions_and_screens(
    world: &mut WorldState,
    obs: &mut WorldObservation,
) -> u8 {
    let active_n = (world.active_athlete_count as usize).min(MAX_ATHLETES);
    if active_n < 2 {
        return u8::MAX;
    }
    let tp = world.spec.team_physics;
    let min_dist = tp.body_radius_m + tp.body_radius_m;
    if min_dist <= Fixed64::ZERO {
        return u8::MAX;
    }
    let min_dist_sq_q64 = (min_dist.0 as i128) * (min_dist.0 as i128);
    let e = tp.body_restitution.clamp(Fixed64::ZERO, Fixed64::ONE);
    let one_plus_e = Fixed64::ONE + e;
    let runoff_x = world.spec.arena.half_length_x + world.spec.athlete.runoff_m;
    let runoff_z = world.spec.arena.half_width_z + world.spec.athlete.runoff_m;
    let carrier_id = world.ball.carrier_id;
    let carrier_team = if (carrier_id as usize) < active_n && world.athletes[carrier_id as usize].active {
        Some(world.athletes[carrier_id as usize].team & 1)
    } else {
        None
    };

    let mut carrier_collided_opp = u8::MAX;
    let mut best_carrier_dist_sq = i128::MAX;
    let qtr = Fixed64::from_f64(0.25);
    let three_qtr = Fixed64::from_f64(0.75);

    for iter in 0..2 {
        for i in 0..active_n {
            if !world.athletes[i].active {
                continue;
            }
            for j in (i + 1)..active_n {
                if !world.athletes[j].active {
                    continue;
                }
                let pi = world.athletes[i].pos;
                let pj = world.athletes[j].pos;
                let dx = pj.x - pi.x;
                if dx.abs() >= min_dist {
                    continue;
                }
                let dz = pj.z - pi.z;
                if dz.abs() >= min_dist {
                    continue;
                }
                let dist_sq_q64 = (dx.0 as i128) * (dx.0 as i128) + (dz.0 as i128) * (dz.0 as i128);
                if dist_sq_q64 >= min_dist_sq_q64 {
                    continue;
                }

                let dist = Fixed64::sqrt_q64_64(dist_sq_q64);
                let (nx, nz) = if dist > Fixed64::EPSILON {
                    (dx / dist, dz / dist)
                } else if ((i + j) & 1) == 0 {
                    (Fixed64::ONE, Fixed64::ZERO)
                } else {
                    (Fixed64::ZERO, Fixed64::ONE)
                };

                let ai = world.athletes[i];
                let aj = world.athletes[j];
                let opposing = (ai.team & 1) != (aj.team & 1);

                // Default symmetric equal-mass separation & impulse shares.
                let mut share_i = Fixed64::HALF;
                let mut share_j = Fixed64::HALF;

                if iter == 0 {
                    obs.athlete_contacts = obs.athlete_contacts.saturating_add(1);

                    // Track closest opposing body collision with active ball carrier.
                    if opposing && carrier_id != u8::MAX {
                        if ai.id == carrier_id && dist_sq_q64 < best_carrier_dist_sq {
                            best_carrier_dist_sq = dist_sq_q64;
                            carrier_collided_opp = aj.id;
                        } else if aj.id == carrier_id && dist_sq_q64 < best_carrier_dist_sq {
                            best_carrier_dist_sq = dist_sq_q64;
                            carrier_collided_opp = ai.id;
                        }
                    }

                    // Basketball legal stationary screen vs illegal moving screen sensor.
                    if opposing && tp.screen_max_speed_mps > Fixed64::ZERO {
                        let vi_speed = ai.vel.norm();
                        let vj_speed = aj.vel.norm();
                        if let Some(off_t) = carrier_team {
                            // On-ball or off-ball screen by non-carrier offensive teammate against defender.
                            let i_is_off_screener = (ai.team & 1) == off_t && ai.id != carrier_id;
                            let j_is_off_screener = (aj.team & 1) == off_t && aj.id != carrier_id;
                            if i_is_off_screener {
                                let legal = vi_speed <= tp.screen_max_speed_mps;
                                obs.screen_contact = true;
                                obs.screen_legal = legal;
                                obs.screener_id = ai.id;
                                obs.screened_id = aj.id;
                                if legal {
                                    // Planted legal screener absorbs less displacement, rerouting defender!
                                    share_i = qtr;
                                    share_j = three_qtr;
                                }
                            } else if j_is_off_screener {
                                let legal = vj_speed <= tp.screen_max_speed_mps;
                                obs.screen_contact = true;
                                obs.screen_legal = legal;
                                obs.screener_id = aj.id;
                                obs.screened_id = ai.id;
                                if legal {
                                    share_i = three_qtr;
                                    share_j = qtr;
                                }
                            }
                        } else {
                            // Ball loose/in-flight: detect stationary off-ball screen against moving opponent.
                            let moving_thresh = tp.screen_max_speed_mps * Fixed64::TWO;
                            if vi_speed <= tp.screen_max_speed_mps && vj_speed > moving_thresh {
                                obs.screen_contact = true;
                                obs.screen_legal = true;
                                obs.screener_id = ai.id;
                                obs.screened_id = aj.id;
                                share_i = qtr;
                                share_j = three_qtr;
                            } else if vj_speed <= tp.screen_max_speed_mps && vi_speed > moving_thresh {
                                obs.screen_contact = true;
                                obs.screen_legal = true;
                                obs.screener_id = aj.id;
                                obs.screened_id = ai.id;
                                share_i = three_qtr;
                                share_j = qtr;
                            }
                        }
                    }
                }

                // 1. Positional separation so cylindrical bodies never overlap (`dist >= 2 * body_radius_m`).
                let pen = (min_dist - dist).max(Fixed64::ZERO);
                if pen > Fixed64::ZERO {
                    let push_x_i = nx * (pen * share_i);
                    let push_z_i = nz * (pen * share_i);
                    let push_x_j = nx * (pen * share_j);
                    let push_z_j = nz * (pen * share_j);
                    world.athletes[i].pos.x = (pi.x - push_x_i).clamp(-runoff_x, runoff_x);
                    world.athletes[i].pos.z = (pi.z - push_z_i).clamp(-runoff_z, runoff_z);
                    world.athletes[j].pos.x = (pj.x + push_x_j).clamp(-runoff_x, runoff_x);
                    world.athletes[j].pos.z = (pj.z + push_z_j).clamp(-runoff_z, runoff_z);
                }

                // 2. Passive damped normal velocity impulse (`0 <= e <= 1` guarantees KE_post <= KE_pre).
                let rvx = aj.vel.x - ai.vel.x;
                let rvz = aj.vel.z - ai.vel.z;
                let v_rel_n = rvx * nx + rvz * nz;
                if v_rel_n < Fixed64::ZERO {
                    // Since share_i + share_j == 1.0, j_imp = -(1 + e) * v_rel_n.
                    let j_imp = -one_plus_e * v_rel_n;
                    let dv_i = j_imp * share_i;
                    let dv_j = j_imp * share_j;
                    world.athletes[i].vel.x -= nx * dv_i;
                    world.athletes[i].vel.z -= nz * dv_i;
                    world.athletes[j].vel.x += nx * dv_j;
                    world.athletes[j].vel.z += nz * dv_j;
                }
            }
        }
    }

    carrier_collided_opp
}

/// Resolve deterministic opponent tackle / dispossession / steal contacts against the active ball carrier.
#[cold]
#[inline(never)]
fn resolve_tackle_and_steal_contacts(
    world: &mut WorldState,
    controls: &[AthleteInput; MAX_ATHLETES],
    carrier_collided_opp: u8,
    obs: &mut WorldObservation,
) {
    let active_n = (world.active_athlete_count as usize).min(MAX_ATHLETES);
    let carrier_id = world.ball.carrier_id;
    if carrier_id == u8::MAX || (carrier_id as usize) >= active_n || world.tackle_cooldown_ticks > 0 {
        return;
    }
    let carrier = world.athletes[carrier_id as usize];
    if !carrier.active {
        return;
    }

    let tp = world.spec.team_physics;
    let reach_sq_q64 = (tp.tackle_reach_m.0 as i128) * (tp.tackle_reach_m.0 as i128);
    let mut best_tackler: Option<usize> = None;
    let mut best_dist_sq: i128 = i128::MAX;

    if carrier_collided_opp != u8::MAX
        && (carrier_collided_opp as usize) < active_n
        && (tp.forward_pass_enabled || tp.offside_enabled)
    {
        let o = world.athletes[carrier_collided_opp as usize];
        if o.active
            && (o.team & 1) != (carrier.team & 1)
            && (o.recovery_timer == Fixed64::ZERO || o.diving)
        {
            best_tackler = Some(carrier_collided_opp as usize);
            best_dist_sq = 0;
        }
    }

    if best_tackler.is_none() {
        for idx in 0..active_n {
            let opp = world.athletes[idx];
            if !opp.active || (opp.team & 1) == (carrier.team & 1) {
                continue;
            }
            if opp.recovery_timer > Fixed64::ZERO && !opp.diving {
                continue;
            }
            let inp = controls[idx];
            let active_attempt = inp.dive_pressed || inp.strike_pressed || opp.diving;
            if !active_attempt {
                continue;
            }
            let dx = opp.pos.x - carrier.pos.x;
            let dz = opp.pos.z - carrier.pos.z;
            if dx.abs() > tp.tackle_reach_m || dz.abs() > tp.tackle_reach_m {
                continue;
            }
            let dist_sq_q64 = (dx.0 as i128) * (dx.0 as i128) + (dz.0 as i128) * (dz.0 as i128);
            if dist_sq_q64 > reach_sq_q64 {
                continue;
            }
            // In Basketball, clean steals require active reach in front of the carrier's dribble pocket.
            if tp.rebound_enabled {
                let to_opp_dot = dx * carrier.facing.x + dz * carrier.facing.z;
                if to_opp_dot < Fixed64::ZERO {
                    continue;
                }
            }
            if dist_sq_q64 < best_dist_sq {
                best_dist_sq = dist_sq_q64;
                best_tackler = Some(idx);
            }
        }
    }

    let Some(t_idx) = best_tackler else {
        return;
    };

    let tackler_id = world.athletes[t_idx].id;
    let tackler_team = world.athletes[t_idx].team;
    obs.tackle_contact = true;
    obs.tackler_id = tackler_id;
    obs.tackled_id = carrier.id;
    obs.tackle_spot_x = carrier.pos.x;

    if tp.forward_pass_enabled {
        // NFL Rule 7 §2: Ball carrier downed by contact -> play ends at exact spot, ball becomes dead.
        world.athletes[carrier_id as usize].vel = world.athletes[carrier_id as usize].vel.scale(Fixed64::from_f64(0.20));
        world.athletes[carrier_id as usize].recovery_timer = Fixed64::from_f64(0.55);
        world.athletes[t_idx].vel = world.athletes[t_idx].vel.scale(Fixed64::from_f64(0.35));
        world.athletes[t_idx].recovery_timer = Fixed64::from_f64(0.35);
        world.ball.carrier_id = u8::MAX;
        world.ball.in_flight = false;
        world.ball.vel = Vec3Fixed::ZERO;
        world.ball.omega = Vec3Fixed::ZERO;
        world.ball.pos = Vec3Fixed::new(carrier.pos.x, world.spec.ball.radius_m, carrier.pos.z);
        world.tackle_cooldown_ticks = (world.sim_hz / 4).max(1) as u16;
    } else {
        // Soccer standing/slide tackle or Basketball steal -> clean dispossession & turnover!
        world.athletes[carrier_id as usize].recovery_timer = Fixed64::from_f64(0.30);
        world.athletes[carrier_id as usize].vel = world.athletes[carrier_id as usize].vel.scale(Fixed64::HALF);
        world.ball.carrier_id = tackler_id;
        world.ball.last_hitter_id = tackler_id;
        world.ball.last_hitting_team = tackler_team;
        world.ball.pass_origin_id = u8::MAX;
        world.ball.pass_origin_team = u8::MAX;
        world.ball.touched_rim_or_board = false;
        world.ball.touched_ground_since_release = false;
        world.offside_snapshot_mask = 0;
        world.last_shooter_team = u8::MAX;
        world.tackle_cooldown_ticks = (world.sim_hz / 3).max(1) as u16;
    }
}

/// Update ball kinematics smoothly while possessed/dribbled by `world.ball.carrier_id`.
#[cold]
#[inline(never)]
fn step_carried_ball(world: &mut WorldState) {
    let active_n = (world.active_athlete_count as usize).min(MAX_ATHLETES);
    let cid = world.ball.carrier_id as usize;
    if cid >= active_n || !world.athletes[cid].active {
        world.ball.carrier_id = u8::MAX;
        return;
    }
    let a = world.athletes[cid];
    let tp = world.spec.team_physics;
    let r = world.spec.ball.radius_m;
    let face = if a.facing.norm_sq() > Fixed64::EPSILON {
        a.facing
    } else if a.team == 0 {
        Vec3Fixed::UNIT_X
    } else {
        Vec3Fixed::new(Fixed64::NEG_ONE, Fixed64::ZERO, Fixed64::ZERO)
    };

    let px = (a.pos.x + face.x * tp.dribble_offset_m)
        .clamp(-world.spec.arena.containment_x, world.spec.arena.containment_x);
    let pz = (a.pos.z + face.z * tp.dribble_offset_m)
        .clamp(-world.spec.arena.containment_z, world.spec.arena.containment_z);

    if tp.dribble_bounces {
        // Basketball live deterministic rhythmic bounce (`~1.8 Hz`) between floor `r` and `carry_height_m`.
        let t_sec = Fixed64::from_int(world.tick as i64) * world.dt;
        let phase = Fixed64::TAU * Fixed64::from_f64(1.8) * t_sec;
        let s = phase.sin();
        let bounce_span = (tp.carry_height_m - r).max(Fixed64::from_f64(0.25));
        let py = r + s.abs() * bounce_span;
        let vy_sign = if s >= Fixed64::ZERO { Fixed64::ONE } else { Fixed64::NEG_ONE };
        let vy = phase.cos() * vy_sign * bounce_span * Fixed64::TAU * Fixed64::from_f64(1.8);
        world.ball.pos = Vec3Fixed::new(px, py, pz);
        world.ball.vel = Vec3Fixed::new(a.vel.x, vy, a.vel.z);
        world.ball.omega = Vec3Fixed::new(Fixed64::ZERO, Fixed64::ZERO, -face.x * Fixed64::from_int(8));
        world.prev_had_collision = py <= r + Fixed64::from_f64(0.03);
    } else if tp.offside_enabled {
        // Soccer turf dribble: pure-rolling contact condition `omega = (vz/r, 0, -vx/r)`.
        world.ball.pos = Vec3Fixed::new(px, r, pz);
        world.ball.vel = Vec3Fixed::new(a.vel.x, Fixed64::ZERO, a.vel.z);
        if r > Fixed64::EPSILON {
            world.ball.omega = Vec3Fixed::new(a.vel.z / r, Fixed64::ZERO, -a.vel.x / r);
        } else {
            world.ball.omega = Vec3Fixed::ZERO;
        }
        world.prev_had_collision = false;
    } else {
        // Football tucked carry at chest height with nose aligned to carrier facing.
        world.ball.pos = Vec3Fixed::new(px, tp.carry_height_m.max(r), pz);
        world.ball.vel = a.vel;
        world.ball.omega = Vec3Fixed::ZERO;
        world.ball.orientation = face;
        world.prev_had_collision = false;
    }
    world.ball.in_flight = false;
}

/// Resolve loose-ball pickup, teammate pass reception, defensive interception,
/// FIFA Law 11 offside offense trigger, NFL Rule 8 in-bounds air catch, and NBA/FIBA rebounds.
fn resolve_ball_capture_and_sensors(
    world: &mut WorldState,
    controls: &[AthleteInput; MAX_ATHLETES],
    obs: &mut WorldObservation,
) {
    if world.ball.carrier_id != u8::MAX || obs.pass_incomplete {
        return;
    }
    let tp = world.spec.team_physics;
    let limits = world.spec.athlete;
    let active_n = (world.active_athlete_count as usize).min(MAX_ATHLETES);
    let live_team_play = world.ball.pass_origin_id != u8::MAX
        || world.ball.touched_rim_or_board
        || (active_n > 2 && world.ball.last_hitter_id != u8::MAX);

    let mut best_idx: Option<usize> = None;
    let mut best_dist_sq: i128 = i128::MAX;

    for idx in 0..active_n {
        let a = world.athletes[idx];
        if !a.active || (a.recovery_timer > Fixed64::ZERO && !a.diving) {
            continue;
        }
        if world.ball.release_cooldown_ticks > 0 && world.ball.pass_origin_id == a.id {
            continue;
        }
        let inp = controls[idx];
        let athlete_active_intent = inp.move_x != Fixed64::ZERO
            || inp.move_z != Fixed64::ZERO
            || inp.charge_held
            || inp.strike_pressed
            || inp.dive_pressed
            || a.vel.x != Fixed64::ZERO
            || a.vel.z != Fixed64::ZERO;
        if !live_team_play && !athlete_active_intent {
            continue;
        }

        let control_height = (tp.control_height_m * a.stature_scale)
            .min(limits.contact_height(a.stature_scale));
        if world.ball.pos.y > control_height {
            continue;
        }
        let reach = if a.diving { limits.dive_reach_m } else { tp.control_radius_m }
            * a.stature_scale;
        let dx = world.ball.pos.x - a.pos.x;
        if dx.abs() > reach {
            continue;
        }
        let dz = world.ball.pos.z - a.pos.z;
        if dz.abs() > reach {
            continue;
        }
        let dist_sq_q64 = (dx.0 as i128) * (dx.0 as i128) + (dz.0 as i128) * (dz.0 as i128);
        let reach_sq_q64 = (reach.0 as i128) * (reach.0 as i128);
        if dist_sq_q64 > reach_sq_q64 {
            continue;
        }
        if dist_sq_q64 < best_dist_sq {
            best_dist_sq = dist_sq_q64;
            best_idx = Some(idx);
        }
    }

    let Some(winner_idx) = best_idx else {
        return;
    };

    let winner = world.athletes[winner_idx];
    let prev_passer = world.ball.pass_origin_id;
    let prev_pass_team = world.ball.pass_origin_team;
    let hit_rim_or_board = world.ball.touched_rim_or_board;
    let touched_ground = world.ball.touched_ground_since_release;

    // 1. NFL Rule 8: Forward pass reception requires clean air catch AND receiver feet in bounds!
    if tp.forward_pass_enabled && prev_passer != u8::MAX {
        let feet_in_bounds = is_in_bounds(&world.spec, winner.pos);
        if touched_ground || !feet_in_bounds {
            obs.pass_incomplete = true;
            world.ball.pass_origin_id = u8::MAX;
            world.ball.pass_origin_team = u8::MAX;
            return;
        }
        if (winner.team & 1) == (prev_pass_team & 1) && winner.id != prev_passer {
            obs.pass_completed = true;
            obs.pass_receiver_id = winner.id;
        } else if (winner.team & 1) != (prev_pass_team & 1) {
            obs.pass_intercepted = true;
            obs.pass_receiver_id = winner.id;
        }
    }

    // 2. FIFA Law 11: Soccer offside offense triggers when an athlete flagged at moment-of-pass touches it!
    if tp.offside_enabled && prev_passer != u8::MAX {
        if (winner.team & 1) == (prev_pass_team & 1) && winner.id != prev_passer {
            if (world.offside_snapshot_mask & (1u32 << winner.id)) != 0 {
                obs.offside_detected = true;
                obs.offside_athlete_id = winner.id;
                obs.offside_team = winner.team & 1;
            } else {
                obs.pass_completed = true;
                obs.pass_receiver_id = winner.id;
            }
        } else if (winner.team & 1) != (prev_pass_team & 1) {
            obs.pass_intercepted = true;
            obs.pass_receiver_id = winner.id;
        }
    }

    // 3. Basketball pass handoff / interception & offensive vs defensive rebound sensor!
    if tp.rebound_enabled {
        if hit_rim_or_board && world.last_shooter_team != u8::MAX {
            obs.rebound_athlete_id = winner.id;
            if (winner.team & 1) == (world.last_shooter_team & 1) {
                obs.rebound_offensive = true;
            } else {
                obs.rebound_defensive = true;
            }
        } else if prev_passer != u8::MAX {
            if (winner.team & 1) == (prev_pass_team & 1) && winner.id != prev_passer {
                obs.pass_completed = true;
                obs.pass_receiver_id = winner.id;
            } else if (winner.team & 1) != (prev_pass_team & 1) {
                obs.pass_intercepted = true;
                obs.pass_receiver_id = winner.id;
            }
        }
    }

    // Transfer ball possession cleanly to `winner`.
    world.ball.carrier_id = winner.id;
    world.ball.in_flight = false;
    world.ball.last_hitter_id = winner.id;
    world.ball.last_hitting_team = winner.team;
    world.ball.pass_origin_id = u8::MAX;
    world.ball.pass_origin_team = u8::MAX;
    world.ball.touched_rim_or_board = false;
    world.ball.touched_ground_since_release = false;
    world.offside_snapshot_mask = 0;
    world.last_shooter_team = u8::MAX;
    world.tackle_cooldown_ticks = (world.sim_hz / 12).max(1) as u16;
}

const MAGNUS_SPIN_RATIO_FLOOR: Fixed64 = Fixed64::from_raw(1_932_735_283); // round(0.45 * 2^32)
const KNUCKLE_PHASE_RATIO: Fixed64 = Fixed64::from_raw(5_884_105_196); // round(1.37 * 2^32)
const KNUCKLE_AMP_SCALE: Fixed64 = Fixed64::from_raw(773_094_113); // round(0.18 * 2^32)
const PROLATE_ALIGN_RATE: Fixed64 = Fixed64::from_raw(13_743_895_347); // round(3.2 * 2^32)
const PROLATE_PRECESS_RATE: Fixed64 = Fixed64::from_raw(6_012_954_214); // round(1.4 * 2^32)
const RE_LOW_FIXED: Fixed64 = Fixed64::from_int(130_000);
const INV_RE_SPAN_FIXED: Fixed64 = Fixed64::from_raw(42_950); // round(2^32 / 100_000)
const SHUTTLE_ANTI_ALIGN_THRESH: Fixed64 = Fixed64::from_raw(-4_080_218_931); // round(-0.95 * 2^32)
const SHUTTLE_KICK_RATE: Fixed64 = Fixed64::from_int(12);
const BASEBALL_SPIN_DRAG_NORM: Fixed64 = Fixed64::from_raw(10_737_418_240); // exact 2.5 * 2^32
const BASEBALL_SSW_SPIN_HALF: Fixed64 = Fixed64::from_int(60);
const GOLF_RE_LOW_FIXED: Fixed64 = Fixed64::from_int(45_000);
const GOLF_INV_RE_SPAN_FIXED: Fixed64 = Fixed64::from_raw(85_899); // round(2^32 / 50_000)
const GOLF_MAGNUS_FLOOR: Fixed64 = Fixed64::from_raw(773_094_113); // round(0.18 * 2^32)

/// 4th-order Runge-Kutta ball integrator over `world.dt`, specialized by aerodynamic regime
/// so the hot standard-sphere path (Tennis, Pickleball, Basketball, Padel, Table Tennis)
/// stays ~2 KB in L1i with zero prolate/knuckleball/shuttle/SSW/dimple register spill.
#[inline]
fn rk4_integrate_ball(world: &WorldState) -> (Vec3Fixed, Vec3Fixed, Vec3Fixed, Vec3Fixed) {
    match world.spec.ball.aero_model {
        AeroModel::StandardSphere | AeroModel::PerforatedPickleball => rk4_standard_sphere(world),
        AeroModel::SoccerDragCrisis => rk4_drag_crisis(world),
        AeroModel::FootballProlate => rk4_football_prolate(world),
        AeroModel::BadmintonShuttle => rk4_badminton_shuttle(world),
        AeroModel::BaseballSeamWake => rk4_baseball_seam_wake(world),
        AeroModel::GolfDimple => rk4_golf_dimple(world),
    }
}

#[inline(always)]
fn sphere_lift_scale(
    ball: &crate::sports::BallSpec,
    cross_y: Fixed64,
    spin: Fixed64,
    speed: Fixed64,
) -> Fixed64 {
    if ball.backspin_cl_scale == Fixed64::ONE || cross_y <= Fixed64::ZERO {
        return ball.magnus_k_r;
    }
    // Blend continuously through pure sidespin. A near-vertical lift axis gets the full
    // backspin attenuation, while a nearly horizontal lift axis keeps its sidespin response.
    let upward_share = (cross_y / (spin * speed)).clamp(Fixed64::ZERO, Fixed64::ONE);
    ball.magnus_k_r * (Fixed64::ONE - (Fixed64::ONE - ball.backspin_cl_scale) * upward_share)
}

/// Fast-path RK4 stage for `StandardSphere` / `PerforatedPickleball` (5 of 8 sports).
/// Precomputes `w_norm` outside the velocity chain when possible and avoids all unused aero branches.
#[inline(always)]
fn eval_sphere_accel(
    drag_k_base: Fixed64,
    ball: &crate::sports::BallSpec,
    vel: Vec3Fixed,
    omega: Vec3Fixed,
    w_norm: Fixed64,
) -> Vec3Fixed {
    let v_norm = vel.norm();
    let mut accel = Vec3Fixed::new(Fixed64::ZERO, -Fixed64::GRAVITY, Fixed64::ZERO);
    if v_norm > Fixed64::EPSILON {
        let drag_scalar = drag_k_base * v_norm;
        accel = accel - vel.scale(drag_scalar);
        if w_norm > Fixed64::EPSILON {
            let denom = ball.radius_m * w_norm + ball.magnus_spin_floor * v_norm;
            let cross = omega.cross(vel);
            let magnus_coeff = sphere_lift_scale(ball, cross.y, w_norm, v_norm) * (v_norm / denom);
            accel = accel + cross.scale(magnus_coeff);
        }
    }
    accel
}

/// Specialized L1i-compact RK4 integrator for `StandardSphere` & `PerforatedPickleball`.
///
/// Exploits e-graph algebraic sparsity (100% bit-identical to general 3D RK4):
/// - Zero spin (`w0 == 0`): eliminates all spin RK4 & Magnus lift work.
/// - Pure-Z spin (`w0.x == 0 && w0.y == 0`, standard topspin/backspin in Tennis, Pickleball,
///   Basketball, Padel, Table Tennis): replaces 3D spin RK4 + 4 `isqrt`s + 6-mul cross products
///   with 1D `wz` RK4 + `|wz|` + 2-mul `(-wz*vy, wz*vx, 0)`, saving ~40 multiplies & 4 sqrts/tick.
/// - General 3D spin: computes `(w1..w4)` ahead of `v1..v4` and evaluates all 4 norms in one
///   4-wide NEON/AVX2 `sqrt_q64_64_x4_raw` call.
#[inline]
fn rk4_standard_sphere(world: &WorldState) -> (Vec3Fixed, Vec3Fixed, Vec3Fixed, Vec3Fixed) {
    let ball = &world.spec.ball;
    let v0 = world.ball.vel;
    let w0 = world.ball.omega;
    let o0 = world.ball.orientation;
    let dt = world.dt;
    let half_dt = world.half_dt;
    let sixth_dt = world.sixth_dt;
    let drag_k = ball.drag_k_base;
    let neg_decay = -ball.spin_decay_rate;

    if w0.x.0 == 0 && w0.y.0 == 0 {
        if w0.z.0 == 0 {
            let eval_drag = |vel: Vec3Fixed| -> Vec3Fixed {
                let v_norm = vel.norm();
                let mut accel = Vec3Fixed::new(Fixed64::ZERO, -Fixed64::GRAVITY, Fixed64::ZERO);
                if v_norm > Fixed64::EPSILON {
                    accel = accel - vel.scale(drag_k * v_norm);
                }
                accel
            };
            let a1 = eval_drag(v0);
            let v2 = v0 + a1.scale(half_dt);
            let a2 = eval_drag(v2);
            let v3 = v0 + a2.scale(half_dt);
            let a3 = eval_drag(v3);
            let v4 = v0 + a3.scale(dt);
            let a4 = eval_drag(v4);
            let dp = (v0 + (v2 + v3).scale_two() + v4).scale(sixth_dt);
            let dv = (a1 + (a2 + a3).scale_two() + a4).scale(sixth_dt);
            return (v0 + dv, Vec3Fixed::ZERO, o0, dp);
        }

        // Pure-Z spin (exact 1D spin RK4 + 2-mul Magnus cross product, 0 sqrts for |omega|!)
        let wz1 = w0.z;
        let dw1 = wz1 * neg_decay;
        let wz2 = wz1 + dw1 * half_dt;
        let dw2 = wz2 * neg_decay;
        let wz3 = wz1 + dw2 * half_dt;
        let dw3 = wz3 * neg_decay;
        let wz4 = wz1 + dw3 * dt;
        let dw4 = wz4 * neg_decay;
        let w_out_z = wz1 + (dw1 + (dw2 + dw3).mul_two() + dw4) * sixth_dt;

        #[inline(always)]
        fn eval_z_stage(
            drag_k: Fixed64,
            ball: &crate::sports::BallSpec,
            vel: Vec3Fixed,
            wz: Fixed64,
        ) -> Vec3Fixed {
            let v_norm = vel.norm();
            let mut ax = Fixed64::ZERO;
            let mut ay = -Fixed64::GRAVITY;
            let mut az = Fixed64::ZERO;
            if v_norm > Fixed64::EPSILON {
                let drag_scalar = drag_k * v_norm;
                ax -= vel.x * drag_scalar;
                ay -= vel.y * drag_scalar;
                az -= vel.z * drag_scalar;
                let w_norm = wz.abs();
                if w_norm > Fixed64::EPSILON {
                    let denom = ball.radius_m * w_norm + ball.magnus_spin_floor * v_norm;
                    let cross_y = wz * vel.x;
                    let magnus_coeff = sphere_lift_scale(ball, cross_y, w_norm, v_norm) * (v_norm / denom);
                    // (0, 0, wz) x (vx, vy, vz) = (-(wz * vy), wz * vx, 0) — bit-exact!
                    ax += (-(wz * vel.y)) * magnus_coeff;
                    ay += cross_y * magnus_coeff;
                }
            }
            Vec3Fixed::new(ax, ay, az)
        }

        let a1 = eval_z_stage(drag_k, ball, v0, wz1);
        let v2 = v0 + a1.scale(half_dt);
        let a2 = eval_z_stage(drag_k, ball, v2, wz2);
        let v3 = v0 + a2.scale(half_dt);
        let a3 = eval_z_stage(drag_k, ball, v3, wz3);
        let v4 = v0 + a3.scale(dt);
        let a4 = eval_z_stage(drag_k, ball, v4, wz4);
        let dp = (v0 + (v2 + v3).scale_two() + v4).scale(sixth_dt);
        let dv = (a1 + (a2 + a3).scale_two() + a4).scale(sixth_dt);
        return (
            v0 + dv,
            Vec3Fixed::new(Fixed64::ZERO, Fixed64::ZERO, w_out_z),
            o0,
            dp,
        );
    }

    // 2D XZ spin (wy == 0 — exact after flat-ground bounce in Tennis/Pickleball/Padel/TT/Basketball):
    // Eliminates wy RK4 + 2 of 6 cross-product multiplies per stage, 100% bit-exact.
    if w0.y.0 == 0 {
        let wx1 = w0.x;
        let wz1 = w0.z;
        let dwx1 = wx1 * neg_decay;
        let dwz1 = wz1 * neg_decay;
        let wx2 = wx1 + dwx1 * half_dt;
        let wz2 = wz1 + dwz1 * half_dt;
        let dwx2 = wx2 * neg_decay;
        let dwz2 = wz2 * neg_decay;
        let wx3 = wx1 + dwx2 * half_dt;
        let wz3 = wz1 + dwz2 * half_dt;
        let dwx3 = wx3 * neg_decay;
        let dwz3 = wz3 * neg_decay;
        let wx4 = wx1 + dwx3 * dt;
        let wz4 = wz1 + dwz3 * dt;
        let dwx4 = wx4 * neg_decay;
        let dwz4 = wz4 * neg_decay;
        let w_out_x = wx1 + (dwx1 + (dwx2 + dwx3).mul_two() + dwx4) * sixth_dt;
        let w_out_z = wz1 + (dwz1 + (dwz2 + dwz3).mul_two() + dwz4) * sixth_dt;

        let sq2 = |a: Fixed64, b: Fixed64| -> i128 {
            let p = ((a.0 as i128) * (a.0 as i128)) as u128
                + ((b.0 as i128) * (b.0 as i128)) as u128;
            if p > (i128::MAX as u128) {
                i128::MAX
            } else {
                p as i128
            }
        };
        let wn = crate::simd_q32::sqrt_q64_64_x4_raw([
            sq2(wx1, wz1),
            sq2(wx2, wz2),
            sq2(wx3, wz3),
            sq2(wx4, wz4),
        ]);

        #[inline(always)]
        fn eval_xz_stage(
            drag_k: Fixed64,
            ball: &crate::sports::BallSpec,
            vel: Vec3Fixed,
            wx: Fixed64,
            wz: Fixed64,
            w_norm: Fixed64,
        ) -> Vec3Fixed {
            let v_norm = vel.norm();
            let mut ax = Fixed64::ZERO;
            let mut ay = -Fixed64::GRAVITY;
            let mut az = Fixed64::ZERO;
            if v_norm > Fixed64::EPSILON {
                let drag_scalar = drag_k * v_norm;
                ax -= vel.x * drag_scalar;
                ay -= vel.y * drag_scalar;
                az -= vel.z * drag_scalar;
                if w_norm > Fixed64::EPSILON {
                    let denom = ball.radius_m * w_norm + ball.magnus_spin_floor * v_norm;
                    let cross_y = wz * vel.x - wx * vel.z;
                    let magnus_coeff = sphere_lift_scale(ball, cross_y, w_norm, v_norm) * (v_norm / denom);
                    // (wx, 0, wz) x (vx, vy, vz) = (-(wz*vy), wz*vx - wx*vz, wx*vy) — bit-exact!
                    ax += (-(wz * vel.y)) * magnus_coeff;
                    ay += cross_y * magnus_coeff;
                    az += (wx * vel.y) * magnus_coeff;
                }
            }
            Vec3Fixed::new(ax, ay, az)
        }

        let a1 = eval_xz_stage(drag_k, ball, v0, wx1, wz1, wn[0]);
        let v2 = v0 + a1.scale(half_dt);
        let a2 = eval_xz_stage(drag_k, ball, v2, wx2, wz2, wn[1]);
        let v3 = v0 + a2.scale(half_dt);
        let a3 = eval_xz_stage(drag_k, ball, v3, wx3, wz3, wn[2]);
        let v4 = v0 + a3.scale(dt);
        let a4 = eval_xz_stage(drag_k, ball, v4, wx4, wz4, wn[3]);
        let dp = (v0 + (v2 + v3).scale_two() + v4).scale(sixth_dt);
        let dv = (a1 + (a2 + a3).scale_two() + a4).scale(sixth_dt);
        return (
            v0 + dv,
            Vec3Fixed::new(w_out_x, Fixed64::ZERO, w_out_z),
            o0,
            dp,
        );
    }

    // General 3D spin: compute all 4 stages & norms upfront using 4-wide SIMD sqrt_q64_64_x4.
    let dw1 = w0.scale(neg_decay);
    let w2 = w0 + dw1.scale(half_dt);
    let dw2 = w2.scale(neg_decay);
    let w3 = w0 + dw2.scale(half_dt);
    let dw3 = w3.scale(neg_decay);
    let w4 = w0 + dw3.scale(dt);
    let dw4 = w4.scale(neg_decay);
    let dw = (dw1 + (dw2 + dw3).scale_two() + dw4).scale(sixth_dt);
    let wn = crate::simd_q32::sqrt_q64_64_x4_raw([
        w0.norm_sq_q64_64(),
        w2.norm_sq_q64_64(),
        w3.norm_sq_q64_64(),
        w4.norm_sq_q64_64(),
    ]);

    let a1 = eval_sphere_accel(drag_k, ball, v0, w0, wn[0]);
    let v2 = v0 + a1.scale(half_dt);
    let a2 = eval_sphere_accel(drag_k, ball, v2, w2, wn[1]);
    let v3 = v0 + a2.scale(half_dt);
    let a3 = eval_sphere_accel(drag_k, ball, v3, w3, wn[2]);
    let v4 = v0 + a3.scale(dt);
    let a4 = eval_sphere_accel(drag_k, ball, v4, w4, wn[3]);

    let dp = (v0 + (v2 + v3).scale_two() + v4).scale(sixth_dt);
    let dv = (a1 + (a2 + a3).scale_two() + a4).scale(sixth_dt);
    (v0 + dv, w0 + dw, o0, dp)
}

/// Specialized RK4 integrator for `SoccerDragCrisis` (Soccer FIFA & Volleyball FIVB).
/// Precomputes all 4 spin stages and evaluates their norms in one 4-wide SIMD `sqrt_q64_64_x4`.
#[inline(never)]
fn rk4_drag_crisis(world: &WorldState) -> (Vec3Fixed, Vec3Fixed, Vec3Fixed, Vec3Fixed) {
    let spec = &world.spec;
    let ball = &spec.ball;
    let v0 = world.ball.vel;
    let w0 = world.ball.omega;
    let o0 = world.ball.orientation;
    let dt = world.dt;
    let half_dt = world.half_dt;
    let sixth_dt = world.sixth_dt;
    let t_sec = Fixed64::from_int(world.tick as i64) * dt;
    let phase_seed = Fixed64::from_raw(((world.rng_seed ^ 0x9e37_79b9_7f4a_7c15) & 0xFFFF_FFFF) as i64);
    let neg_decay = -ball.spin_decay_rate;
    let knuckle_spin_threshold = if spec.sport_id == SportId::VolleyballFivb {
        crate::sports::generated::VOLLEYBALL_FIVB_KNUCKLEBALL_SPIN_THRESHOLD_RAD_S
    } else {
        crate::sports::generated::SOCCER_FIFA_KNUCKLEBALL_SPIN_THRESHOLD_RAD_S
    };

    let (w2, w3, w4, w_out, wn1, wn2, wn3, wn4) =
        if w0.x.0 == 0 && w0.y.0 == 0 && w0.z.0 == 0 {
            (
                Vec3Fixed::ZERO,
                Vec3Fixed::ZERO,
                Vec3Fixed::ZERO,
                Vec3Fixed::ZERO,
                Fixed64::ZERO,
                Fixed64::ZERO,
                Fixed64::ZERO,
                Fixed64::ZERO,
            )
        } else {
            let dw1 = w0.scale(neg_decay);
            let w2 = w0 + dw1.scale(half_dt);
            let dw2 = w2.scale(neg_decay);
            let w3 = w0 + dw2.scale(half_dt);
            let dw3 = w3.scale(neg_decay);
            let w4 = w0 + dw3.scale(dt);
            let dw4 = w4.scale(neg_decay);
            let dw = (dw1 + (dw2 + dw3).scale_two() + dw4).scale(sixth_dt);
            let wn = crate::simd_q32::sqrt_q64_64_x4_raw([
                w0.norm_sq_q64_64(),
                w2.norm_sq_q64_64(),
                w3.norm_sq_q64_64(),
                w4.norm_sq_q64_64(),
            ]);
            (w2, w3, w4, w0 + dw, wn[0], wn[1], wn[2], wn[3])
        };

    let eval_stage = |vel: Vec3Fixed, omega: Vec3Fixed, w_norm: Fixed64| -> Vec3Fixed {
        let v_norm = vel.norm();
        let mut accel = Vec3Fixed::new(Fixed64::ZERO, -Fixed64::GRAVITY, Fixed64::ZERO);
        if v_norm > Fixed64::EPSILON {
            let re = v_norm * ball.re_factor;
            let t = ((re - RE_LOW_FIXED) * INV_RE_SPAN_FIXED).clamp(Fixed64::ZERO, Fixed64::ONE);
            let smooth = t * t * (Fixed64::THREE - t.mul_two());
            let cd = ball.cd_base.lerp(ball.cd_broadside, smooth);
            let drag_scalar = ball.half_rho_area_inv_mass * cd * v_norm;
            accel = accel - vel.scale(drag_scalar);
            if w_norm > Fixed64::EPSILON {
                let denom = ball.radius_m * w_norm + MAGNUS_SPIN_RATIO_FLOOR * v_norm;
                let magnus_coeff = ball.magnus_k_r * (v_norm / denom);
                accel = accel + omega.cross(vel).scale(magnus_coeff);
            }
            if (spec.sport_id == SportId::SoccerFifa || spec.sport_id == SportId::VolleyballFivb)
                && w_norm < knuckle_spin_threshold
                && v_norm > Fixed64::from_int(8)
            {
                let inv_v = Fixed64::ONE / v_norm;
                let v_hat = vel.scale(inv_v);
                let freq = ball.knuckle_freq_k * v_norm;
                let angle = Fixed64::TAU * freq * t_sec + phase_seed;
                let flutter_z = angle.sin();
                let flutter_y = (angle * KNUCKLE_PHASE_RATIO + Fixed64::ONE).cos();
                let lat = Vec3Fixed::new(-v_hat.z, Fixed64::ZERO, v_hat.x).normalized();
                let up = v_hat.cross(lat).normalized();
                let flutter_amp = ball.half_rho_area_inv_mass * v_norm * v_norm * KNUCKLE_AMP_SCALE;
                accel = accel
                    + lat.scale(flutter_z * flutter_amp)
                    + up.scale(flutter_y * flutter_amp * Fixed64::HALF);
            }
        }
        accel
    };

    let a1 = eval_stage(v0, w0, wn1);
    let v2 = v0 + a1.scale(half_dt);
    let a2 = eval_stage(v2, w2, wn2);
    let v3 = v0 + a2.scale(half_dt);
    let a3 = eval_stage(v3, w3, wn3);
    let v4 = v0 + a3.scale(dt);
    let a4 = eval_stage(v4, w4, wn4);

    let dp = (v0 + (v2 + v3).scale_two() + v4).scale(sixth_dt);
    let dv = (a1 + (a2 + a3).scale_two() + a4).scale(sixth_dt);
    (v0 + dv, w_out, o0, dp)
}

/// Specialized RK4 integrator for `FootballProlate` (American Football NFL).
/// Precomputes all 4 spin stages and evaluates their norms in one 4-wide SIMD `sqrt_q64_64_x4`.
#[inline(never)]
fn rk4_football_prolate(world: &WorldState) -> (Vec3Fixed, Vec3Fixed, Vec3Fixed, Vec3Fixed) {
    let ball = &world.spec.ball;
    let v0 = world.ball.vel;
    let w0 = world.ball.omega;
    let o0 = world.ball.orientation;
    let dt = world.dt;
    let half_dt = world.half_dt;
    let sixth_dt = world.sixth_dt;
    let neg_decay = -ball.spin_decay_rate;

    let (w2, w3, w4, w_out, wn1, wn2, wn3, wn4) =
        if w0.x.0 == 0 && w0.y.0 == 0 && w0.z.0 == 0 {
            (
                Vec3Fixed::ZERO,
                Vec3Fixed::ZERO,
                Vec3Fixed::ZERO,
                Vec3Fixed::ZERO,
                Fixed64::ZERO,
                Fixed64::ZERO,
                Fixed64::ZERO,
                Fixed64::ZERO,
            )
        } else {
            let dw1 = w0.scale(neg_decay);
            let w2 = w0 + dw1.scale(half_dt);
            let dw2 = w2.scale(neg_decay);
            let w3 = w0 + dw2.scale(half_dt);
            let dw3 = w3.scale(neg_decay);
            let w4 = w0 + dw3.scale(dt);
            let dw4 = w4.scale(neg_decay);
            let dw = (dw1 + (dw2 + dw3).scale_two() + dw4).scale(sixth_dt);
            let wn = crate::simd_q32::sqrt_q64_64_x4_raw([
                w0.norm_sq_q64_64(),
                w2.norm_sq_q64_64(),
                w3.norm_sq_q64_64(),
                w4.norm_sq_q64_64(),
            ]);
            (w2, w3, w4, w0 + dw, wn[0], wn[1], wn[2], wn[3])
        };

    let eval_stage = |vel: Vec3Fixed, omega: Vec3Fixed, w_norm: Fixed64, ori: Vec3Fixed| -> (Vec3Fixed, Vec3Fixed) {
        let v_norm = vel.norm();
        let mut accel = Vec3Fixed::new(Fixed64::ZERO, -Fixed64::GRAVITY, Fixed64::ZERO);
        let mut dori = Vec3Fixed::ZERO;
        if v_norm > Fixed64::EPSILON {
            let inv_v = Fixed64::ONE / v_norm;
            let cos_a = (ori.dot(vel) * inv_v).abs().min(Fixed64::ONE);
            let cos2 = cos_a * cos_a;
            let sin2 = Fixed64::ONE - cos2;
            let drag_scalar = (ball.drag_k_base * cos2 + ball.drag_k_broadside * sin2) * v_norm;
            accel = accel - vel.scale(drag_scalar);
            if w_norm > Fixed64::EPSILON {
                let denom = ball.radius_m * w_norm + MAGNUS_SPIN_RATIO_FLOOR * v_norm;
                let magnus_coeff = ball.magnus_k_r * (v_norm / denom);
                accel = accel + omega.cross(vel).scale(magnus_coeff);
            }
            let v_hat = vel.scale(inv_v);
            let axial_spin = omega.dot(ori).abs();
            let align_vec = v_hat - ori;
            let precess_vec = ori.cross(v_hat);
            let high_spin = Fixed64::from_int(25);
            let stability = (axial_spin / (axial_spin + high_spin)).clamp(Fixed64::ZERO, Fixed64::ONE);
            let align_rate = PROLATE_ALIGN_RATE * stability;
            let precess_rate = PROLATE_PRECESS_RATE * (Fixed64::ONE - stability * Fixed64::HALF);
            dori = align_vec.scale(align_rate) + precess_vec.scale(precess_rate);
        }
        (accel, dori)
    };

    let (a1, do1) = eval_stage(v0, w0, wn1, o0);
    let v2 = v0 + a1.scale(half_dt);
    let o2 = (o0 + do1.scale(half_dt)).normalized();
    let (a2, do2) = eval_stage(v2, w2, wn2, o2);
    let v3 = v0 + a2.scale(half_dt);
    let o3 = (o0 + do2.scale(half_dt)).normalized();
    let (a3, do3) = eval_stage(v3, w3, wn3, o3);
    let v4 = v0 + a3.scale(dt);
    let o4 = (o0 + do3.scale(dt)).normalized();
    let (a4, do4) = eval_stage(v4, w4, wn4, o4);

    let dp = (v0 + (v2 + v3).scale_two() + v4).scale(sixth_dt);
    let dv = (a1 + (a2 + a3).scale_two() + a4).scale(sixth_dt);
    let do_ = (do1 + (do2 + do3).scale_two() + do4).scale(sixth_dt);
    let next = o0 + do_;
    let n = next.norm();
    let new_ori = if n > Fixed64::EPSILON {
        next.div_scalar(n)
    } else {
        o0
    };
    (v0 + dv, w_out, new_ori, dp)
}

/// Specialized RK4 integrator for `BadmintonShuttle` (BWF Badminton).
///
/// Captures Cohen et al. (2015) / Cooke (1999) high-drag shuttlecock flight ($v_T \approx 6.55$ m/s,
/// characteristic length $L \approx 4.38$ m) plus rapid weathercock flip stabilization (~31 ms)
/// and elevated broadside/feathers-first turnover drag when misaligned with velocity.
#[inline(never)]
fn rk4_badminton_shuttle(world: &WorldState) -> (Vec3Fixed, Vec3Fixed, Vec3Fixed, Vec3Fixed) {
    let ball = &world.spec.ball;
    let v0 = world.ball.vel;
    let w0 = world.ball.omega;
    let o0 = world.ball.orientation;
    let dt = world.dt;
    let half_dt = world.half_dt;
    let sixth_dt = world.sixth_dt;
    let neg_decay = -ball.spin_decay_rate;

    let w_out = if w0.x.0 == 0 && w0.y.0 == 0 && w0.z.0 == 0 {
        Vec3Fixed::ZERO
    } else {
        let dw1 = w0.scale(neg_decay);
        let w2 = w0 + dw1.scale(half_dt);
        let dw2 = w2.scale(neg_decay);
        let w3 = w0 + dw2.scale(half_dt);
        let dw3 = w3.scale(neg_decay);
        let w4 = w0 + dw3.scale(dt);
        let dw4 = w4.scale(neg_decay);
        let dw = (dw1 + (dw2 + dw3).scale_two() + dw4).scale(sixth_dt);
        w0 + dw
    };

    let eval_stage = |vel: Vec3Fixed, ori: Vec3Fixed| -> (Vec3Fixed, Vec3Fixed) {
        let v_norm = vel.norm();
        let mut accel = Vec3Fixed::new(Fixed64::ZERO, -Fixed64::GRAVITY, Fixed64::ZERO);
        let mut dori = Vec3Fixed::ZERO;
        if v_norm > Fixed64::EPSILON {
            let inv_v = Fixed64::ONE / v_norm;
            let v_hat = vel.scale(inv_v);
            let align = ori.dot(v_hat).clamp(Fixed64::NEG_ONE, Fixed64::ONE);
            let misalign = (Fixed64::ONE - align).clamp(Fixed64::ZERO, Fixed64::ONE);
            let drag_k = ball.drag_k_base.lerp(ball.drag_k_broadside, misalign);
            let drag_scalar = drag_k * v_norm;
            accel = accel - vel.scale(drag_scalar);
            dori = (v_hat - ori).scale(crate::sports::generated::BADMINTON_BWF_TURNOVER_FLIP_RATE_HZ);
            if align < SHUTTLE_ANTI_ALIGN_THRESH {
                let perp = Vec3Fixed::new(v_hat.z, Fixed64::ZERO, -v_hat.x);
                let kick_dir = if perp.norm() > Fixed64::EPSILON {
                    perp.normalized()
                } else {
                    Vec3Fixed::UNIT_X
                };
                dori = dori + kick_dir.scale(SHUTTLE_KICK_RATE);
            }
        }
        (accel, dori)
    };

    let (a1, do1) = eval_stage(v0, o0);
    let v2 = v0 + a1.scale(half_dt);
    let o2 = (o0 + do1.scale(half_dt)).normalized();
    let (a2, do2) = eval_stage(v2, o2);
    let v3 = v0 + a2.scale(half_dt);
    let o3 = (o0 + do2.scale(half_dt)).normalized();
    let (a3, do3) = eval_stage(v3, o3);
    let v4 = v0 + a3.scale(dt);
    let o4 = (o0 + do3.scale(dt)).normalized();
    let (a4, do4) = eval_stage(v4, o4);

    let dp = (v0 + (v2 + v3).scale_two() + v4).scale(sixth_dt);
    let dv = (a1 + (a2 + a3).scale_two() + a4).scale(sixth_dt);
    let do_ = (do1 + (do2 + do3).scale_two() + do4).scale(sixth_dt);
    let next = o0 + do_;
    let n = next.norm();
    let new_ori = if n > Fixed64::EPSILON {
        next.div_scalar(n)
    } else {
        o0
    };
    (v0 + dv, w_out, new_ori, dp)
}

/// Specialized RK4 integrator for `BaseballSeamWake` (MLB Baseball).
///
/// Captures Nathan (2008) spin-dependent 108-seam drag & Statcast Magnus lift alongside
/// Barton Smith (2020/2021) Seam-Shifted Wake (SSW) non-Magnus transverse deflection when
/// the ball's seam orientation pole (`orientation`) is tilted obliquely to velocity.
#[inline(never)]
fn rk4_baseball_seam_wake(world: &WorldState) -> (Vec3Fixed, Vec3Fixed, Vec3Fixed, Vec3Fixed) {
    let ball = &world.spec.ball;
    let v0 = world.ball.vel;
    let w0 = world.ball.omega;
    let o0 = world.ball.orientation;
    let dt = world.dt;
    let half_dt = world.half_dt;
    let sixth_dt = world.sixth_dt;
    let neg_decay = -ball.spin_decay_rate;

    let (w2, w3, w4, w_out, wn1, wn2, wn3, wn4) =
        if w0.x.0 == 0 && w0.y.0 == 0 && w0.z.0 == 0 {
            (
                Vec3Fixed::ZERO,
                Vec3Fixed::ZERO,
                Vec3Fixed::ZERO,
                Vec3Fixed::ZERO,
                Fixed64::ZERO,
                Fixed64::ZERO,
                Fixed64::ZERO,
                Fixed64::ZERO,
            )
        } else {
            let dw1 = w0.scale(neg_decay);
            let w2 = w0 + dw1.scale(half_dt);
            let dw2 = w2.scale(neg_decay);
            let w3 = w0 + dw2.scale(half_dt);
            let dw3 = w3.scale(neg_decay);
            let w4 = w0 + dw3.scale(dt);
            let dw4 = w4.scale(neg_decay);
            let dw = (dw1 + (dw2 + dw3).scale_two() + dw4).scale(sixth_dt);
            let wn = crate::simd_q32::sqrt_q64_64_x4_raw([
                w0.norm_sq_q64_64(),
                w2.norm_sq_q64_64(),
                w3.norm_sq_q64_64(),
                w4.norm_sq_q64_64(),
            ]);
            (w2, w3, w4, w0 + dw, wn[0], wn[1], wn[2], wn[3])
        };

    let ssw_k = ball.half_rho_area_inv_mass * crate::sports::generated::BASEBALL_MLB_SSW_COEFF;

    let eval_stage = |vel: Vec3Fixed, omega: Vec3Fixed, w_norm: Fixed64| -> Vec3Fixed {
        let v_norm = vel.norm();
        let mut accel = Vec3Fixed::new(Fixed64::ZERO, -Fixed64::GRAVITY, Fixed64::ZERO);
        if v_norm > Fixed64::EPSILON {
            let inv_v = Fixed64::ONE / v_norm;
            let s_t = if w_norm > Fixed64::EPSILON {
                ((ball.radius_m * w_norm) * inv_v * BASEBALL_SPIN_DRAG_NORM)
                    .clamp(Fixed64::ZERO, Fixed64::ONE)
            } else {
                Fixed64::ZERO
            };
            let cd = ball.cd_base.lerp(ball.cd_broadside, s_t);
            let drag_scalar = ball.half_rho_area_inv_mass * cd * v_norm;
            accel = accel - vel.scale(drag_scalar);
            if w_norm > Fixed64::EPSILON {
                let denom = ball.radius_m * w_norm + MAGNUS_SPIN_RATIO_FLOOR * v_norm;
                let magnus_coeff = ball.magnus_k_r * (v_norm / denom);
                accel = accel + omega.cross(vel).scale(magnus_coeff);

                // Seam-Shifted Wake transverse force peaking at 45 deg seam tilt (`2 (o . v_hat) o_perp`).
                let v_hat = vel.scale(inv_v);
                let o_dot_v = o0.dot(v_hat);
                let o_perp = o0 - v_hat.scale(o_dot_v);
                let spin_gate = w_norm / (w_norm + BASEBALL_SSW_SPIN_HALF);
                let ssw_amp = ((ssw_k * v_norm) * v_norm) * (o_dot_v.mul_two() * spin_gate);
                accel = accel + o_perp.scale(ssw_amp);
            }
        }
        accel
    };

    let a1 = eval_stage(v0, w0, wn1);
    let v2 = v0 + a1.scale(half_dt);
    let a2 = eval_stage(v2, w2, wn2);
    let v3 = v0 + a2.scale(half_dt);
    let a3 = eval_stage(v3, w3, wn3);
    let v4 = v0 + a3.scale(dt);
    let a4 = eval_stage(v4, w4, wn4);

    let dp = (v0 + (v2 + v3).scale_two() + v4).scale(sixth_dt);
    let dv = (a1 + (a2 + a3).scale_two() + a4).scale(sixth_dt);
    (v0 + dv, w_out, o0, dp)
}

/// Specialized RK4 integrator for `GolfDimple` (USGA / R&A Golf).
///
/// Captures Bearman & Harvey (1976) & Quintavalla (2002) dimple-tripped early turbulent
/// drag crisis ($Re \in [4.5 \times 10^4, 9.5 \times 10^4]$, $C_D: 0.48 \to 0.225$),
/// spin-induced drag growth, and high-backspin dimple Magnus lift (`floor = 0.18`).
#[inline(never)]
fn rk4_golf_dimple(world: &WorldState) -> (Vec3Fixed, Vec3Fixed, Vec3Fixed, Vec3Fixed) {
    let ball = &world.spec.ball;
    let v0 = world.ball.vel;
    let w0 = world.ball.omega;
    let o0 = world.ball.orientation;
    let dt = world.dt;
    let half_dt = world.half_dt;
    let sixth_dt = world.sixth_dt;
    let neg_decay = -ball.spin_decay_rate;

    let (w2, w3, w4, w_out, wn1, wn2, wn3, wn4) =
        if w0.x.0 == 0 && w0.y.0 == 0 && w0.z.0 == 0 {
            (
                Vec3Fixed::ZERO,
                Vec3Fixed::ZERO,
                Vec3Fixed::ZERO,
                Vec3Fixed::ZERO,
                Fixed64::ZERO,
                Fixed64::ZERO,
                Fixed64::ZERO,
                Fixed64::ZERO,
            )
        } else {
            let dw1 = w0.scale(neg_decay);
            let w2 = w0 + dw1.scale(half_dt);
            let dw2 = w2.scale(neg_decay);
            let w3 = w0 + dw2.scale(half_dt);
            let dw3 = w3.scale(neg_decay);
            let w4 = w0 + dw3.scale(dt);
            let dw4 = w4.scale(neg_decay);
            let dw = (dw1 + (dw2 + dw3).scale_two() + dw4).scale(sixth_dt);
            let wn = crate::simd_q32::sqrt_q64_64_x4_raw([
                w0.norm_sq_q64_64(),
                w2.norm_sq_q64_64(),
                w3.norm_sq_q64_64(),
                w4.norm_sq_q64_64(),
            ]);
            (w2, w3, w4, w0 + dw, wn[0], wn[1], wn[2], wn[3])
        };

    let eval_stage = |vel: Vec3Fixed, omega: Vec3Fixed, w_norm: Fixed64| -> Vec3Fixed {
        let v_norm = vel.norm();
        let mut accel = Vec3Fixed::new(Fixed64::ZERO, -Fixed64::GRAVITY, Fixed64::ZERO);
        if v_norm > Fixed64::EPSILON {
            let re = v_norm * ball.re_factor;
            let t = ((re - GOLF_RE_LOW_FIXED) * GOLF_INV_RE_SPAN_FIXED)
                .clamp(Fixed64::ZERO, Fixed64::ONE);
            let smooth = t * t * (Fixed64::THREE - t.mul_two());
            let cd_re = ball.cd_base.lerp(ball.cd_broadside, smooth);
            let cd = if w_norm > Fixed64::EPSILON {
                let spin_ratio = (ball.radius_m * w_norm) / v_norm;
                cd_re + crate::sports::generated::GOLF_USGA_SPIN_DRAG_SLOPE * spin_ratio.min(Fixed64::HALF)
            } else {
                cd_re
            };
            let drag_scalar = ball.half_rho_area_inv_mass * cd * v_norm;
            accel = accel - vel.scale(drag_scalar);
            if w_norm > Fixed64::EPSILON {
                let denom = ball.radius_m * w_norm + GOLF_MAGNUS_FLOOR * v_norm;
                let magnus_coeff = ball.magnus_k_r * (v_norm / denom);
                accel = accel + omega.cross(vel).scale(magnus_coeff);
            }
        }
        accel
    };

    let a1 = eval_stage(v0, w0, wn1);
    let v2 = v0 + a1.scale(half_dt);
    let a2 = eval_stage(v2, w2, wn2);
    let v3 = v0 + a2.scale(half_dt);
    let a3 = eval_stage(v3, w3, wn3);
    let v4 = v0 + a3.scale(dt);
    let a4 = eval_stage(v4, w4, wn4);

    let dp = (v0 + (v2 + v3).scale_two() + v4).scale(sixth_dt);
    let dv = (a1 + (a2 + a3).scale_two() + a4).scale(sixth_dt);
    (v0 + dv, w_out, o0, dp)
}

#[derive(Copy, Clone)]
struct ImpactHit {
    toi: Fixed64,
    kind: CollisionKind,
    normal: Vec3Fixed,
    cor: Fixed64,
    mu: Fixed64,
    pos: Vec3Fixed,
}

/// Resolve up to `MAX_SUB_IMPACTS` earliest swept TOI collisions across `[0, 1]`.
fn resolve_swept_ccd(
    world: &mut WorldState,
    start_pos: Vec3Fixed,
    total_dp: Vec3Fixed,
    obs: &mut WorldObservation,
) {
    let mut cur_pos = start_pos;
    let mut rem_dp = total_dp;

    for sub in 0..MAX_SUB_IMPACTS {
        let seg_end = cur_pos + rem_dp;
        let hit = find_earliest_impact(&world.spec, cur_pos, seg_end, world.ball.vel);
        let Some(impact) = hit else {
            world.ball.pos = seg_end;
            break;
        };

        // Advance to exact TOI and separate slightly along normal to prevent re-triggering.
        let sep = Fixed64::from_raw(4_295); // ~1e-6 m
        let contact_pos = impact.pos + impact.normal.scale(sep);

        let pre_ke = world.ball_kinetic_energy();
        apply_passive_bounce(world, impact);
        let post_ke = world.ball_kinetic_energy();

        obs.collision = impact.kind;
        obs.collision_pos = contact_pos;
        obs.ball_contacts[sub] = (impact.kind, contact_pos);
        match impact.kind {
            CollisionKind::Ground => {
                obs.bounced_ground = true;
                obs.bounce_in_bounds = is_in_bounds(&world.spec, contact_pos);
                obs.pre_bounce_ke = pre_ke;
                obs.post_bounce_ke = post_ke;
            }
            CollisionKind::NetMesh => obs.hit_net_mesh = true,
            CollisionKind::NetCord => obs.hit_net_cord = true,
            CollisionKind::NetPost => obs.hit_net_post = true,
            CollisionKind::WallGlass => obs.hit_wall_glass = true,
            CollisionKind::WallMesh => obs.hit_wall_mesh = true,
            CollisionKind::Backboard => obs.hit_backboard = true,
            CollisionKind::Rim => obs.hit_rim = true,
            CollisionKind::GoalPost | CollisionKind::Crossbar => obs.hit_goal_post = true,
            CollisionKind::None => {}
        }

        let rem_frac = (Fixed64::ONE - impact.toi).max(Fixed64::ZERO);
        cur_pos = contact_pos;
        if rem_frac <= Fixed64::EPSILON {
            world.ball.pos = cur_pos;
            break;
        }
        // Remaining displacement scales with post-bounce velocity over the remaining tick fraction.
        rem_dp = world.ball.vel.scale(world.dt * rem_frac);
    }

    // Final ground safety floor clamp
    let r = world.spec.ball.radius_m;
    if world.ball.pos.y < r {
        world.ball.pos.y = r;
        if world.ball.vel.y < Fixed64::ZERO {
            world.ball.vel.y = Fixed64::ZERO;
        }
    }
}

fn find_earliest_impact(
    spec: &SportSpec,
    p0: Vec3Fixed,
    p1: Vec3Fixed,
    vel: Vec3Fixed,
) -> Option<ImpactHit> {
    let mut best: Option<ImpactHit> = None;
    let consider = |candidate: Option<ImpactHit>, best: &mut Option<ImpactHit>| {
        if let Some(c) = candidate {
            let take = match *best {
                None => true,
                Some(b) => c.toi < b.toi,
            };
            if take {
                *best = Some(c);
            }
        }
    };

    consider(swept_ground(spec, p0, p1, vel), &mut best);

    if spec.net.present {
        consider(swept_net_posts(spec, p0, p1, vel), &mut best);
        consider(swept_net_plane(spec, p0, p1, vel), &mut best);
    }

    if spec.enclosure.present {
        consider(swept_enclosure_walls(spec, p0, p1, vel), &mut best);
    }

    if spec.hoop.present {
        consider(swept_backboards(spec, p0, p1, vel), &mut best);
        consider(swept_rim_tori(spec, p0, p1, vel), &mut best);
    }

    if spec.goal.present {
        consider(swept_goal_posts_and_crossbar(spec, p0, p1, vel), &mut best);
    }

    best
}

#[inline]
fn swept_ground(spec: &SportSpec, p0: Vec3Fixed, p1: Vec3Fixed, vel: Vec3Fixed) -> Option<ImpactHit> {
    let r = spec.ball.radius_m;
    if p0.y >= r && p1.y < r {
        let denom = p0.y - p1.y;
        let toi = if denom > Fixed64::ZERO {
            ((p0.y - r) / denom).clamp(Fixed64::ZERO, Fixed64::ONE)
        } else {
            Fixed64::ZERO
        };
        let pos = p0.lerp(p1, toi);
        return Some(ImpactHit {
            toi,
            kind: CollisionKind::Ground,
            normal: Vec3Fixed::UNIT_Y,
            cor: spec.ground_restitution(),
            mu: spec.surface.mu,
            pos: Vec3Fixed::new(pos.x, r, pos.z),
        });
    }
    if p0.y <= r + Fixed64::EPSILON && vel.y < -Fixed64::from_f64(0.02) {
        return Some(ImpactHit {
            toi: Fixed64::ZERO,
            kind: CollisionKind::Ground,
            normal: Vec3Fixed::UNIT_Y,
            cor: spec.ground_restitution(),
            mu: spec.surface.mu,
            pos: Vec3Fixed::new(p0.x, r, p0.z),
        });
    }
    None
}

fn swept_net_plane(spec: &SportSpec, p0: Vec3Fixed, p1: Vec3Fixed, vel: Vec3Fixed) -> Option<ImpactHit> {
    let r = spec.ball.radius_m;
    let net = spec.net;
    let dx = p1.x - p0.x;

    let (toi, nx) = if p0.x >= r && p1.x < r && dx < Fixed64::ZERO {
        (((p0.x - r) / (-dx)).clamp(Fixed64::ZERO, Fixed64::ONE), Fixed64::ONE)
    } else if p0.x <= -r && p1.x > -r && dx > Fixed64::ZERO {
        (((-r - p0.x) / dx).clamp(Fixed64::ZERO, Fixed64::ONE), Fixed64::NEG_ONE)
    } else if p0.x.abs() < r && ((p0.x >= Fixed64::ZERO && vel.x < Fixed64::ZERO) || (p0.x <= Fixed64::ZERO && vel.x > Fixed64::ZERO)) {
        let nx = if p0.x >= Fixed64::ZERO { Fixed64::ONE } else { Fixed64::NEG_ONE };
        (Fixed64::ZERO, nx)
    } else {
        return None;
    };

    let hit_pos = p0.lerp(p1, toi);
    if hit_pos.z.abs() > net.post_half_span {
        return None;
    }

    let h_net = net.height_at_z(hit_pos.z);
    if hit_pos.y - r > h_net || hit_pos.y + r < net.bottom_height {
        return None;
    }

    let cord_band = (net.center_height * Fixed64::from_f64(0.08)).min(Fixed64::from_f64(0.055));
    if hit_pos.y >= h_net - cord_band {
        // Top net cord deflects upward & dampens forward energy
        let normal = Vec3Fixed::new(nx * Fixed64::from_f64(0.82), Fixed64::from_f64(0.57), Fixed64::ZERO).normalized();
        Some(ImpactHit {
            toi,
            kind: CollisionKind::NetCord,
            normal,
            cor: net.cor_cord,
            mu: Fixed64::from_f64(0.35),
            pos: Vec3Fixed::new(nx * r, hit_pos.y, hit_pos.z),
        })
    } else {
        Some(ImpactHit {
            toi,
            kind: CollisionKind::NetMesh,
            normal: Vec3Fixed::new(nx, Fixed64::ZERO, Fixed64::ZERO),
            cor: net.cor_mesh,
            mu: Fixed64::from_f64(0.45),
            pos: Vec3Fixed::new(nx * r, hit_pos.y, hit_pos.z),
        })
    }
}

fn swept_net_posts(spec: &SportSpec, p0: Vec3Fixed, p1: Vec3Fixed, vel: Vec3Fixed) -> Option<ImpactHit> {
    let net = spec.net;
    let r_sum = spec.ball.radius_m + net.post_radius;
    // Broad-phase slab reject: skip both post cylinder solvers when segment is away from x=0
    if (p0.x > r_sum && p1.x > r_sum) || (p0.x < -r_sum && p1.x < -r_sum) {
        return None;
    }
    let max_y = net.post_height + spec.ball.radius_m;
    let mut best: Option<ImpactHit> = None;

    for sign in [Fixed64::NEG_ONE, Fixed64::ONE] {
        let post_z = sign * net.post_half_span;
        if let Some((toi, nx, nz)) = swept_vertical_cylinder_xz(
            p0,
            p1,
            vel,
            Fixed64::ZERO,
            post_z,
            r_sum,
            Fixed64::ZERO,
            max_y,
        ) {
            let pos = p0.lerp(p1, toi);
            let cand = ImpactHit {
                toi,
                kind: CollisionKind::NetPost,
                normal: Vec3Fixed::new(nx, Fixed64::ZERO, nz),
                cor: net.cor_post,
                mu: Fixed64::from_f64(0.35),
                pos,
            };
            if best.is_none_or(|b| cand.toi < b.toi) {
                best = Some(cand);
            }
        }
    }
    best
}

fn swept_enclosure_walls(
    spec: &SportSpec,
    p0: Vec3Fixed,
    p1: Vec3Fixed,
    vel: Vec3Fixed,
) -> Option<ImpactHit> {
    let enc = spec.enclosure;
    let r = spec.ball.radius_m;
    let mut best: Option<ImpactHit> = None;

    // 1. Back walls at x = +/-back_x (FIP Padel: 3m tempered glass + 1m top wire mesh)
    for sign in [Fixed64::NEG_ONE, Fixed64::ONE] {
        let wx = sign * enc.back_x;
        let d0 = sign * (wx - p0.x);
        let d1 = sign * (wx - p1.x);
        let toi = if d0 >= r && d1 < r && (d0 - d1) > Fixed64::ZERO {
            ((d0 - r) / (d0 - d1)).clamp(Fixed64::ZERO, Fixed64::ONE)
        } else if d0 <= r + Fixed64::EPSILON && d0 > -r && (vel.x * sign) > Fixed64::ZERO {
            Fixed64::ZERO
        } else {
            continue;
        };

        let hit_pos = p0.lerp(p1, toi);
        if hit_pos.z.abs() <= enc.side_z + r && hit_pos.y <= enc.back_wall_height + r {
            let is_glass = hit_pos.y <= enc.back_glass_height;
            let cand = ImpactHit {
                toi,
                kind: if is_glass {
                    CollisionKind::WallGlass
                } else {
                    CollisionKind::WallMesh
                },
                normal: Vec3Fixed::new(-sign, Fixed64::ZERO, Fixed64::ZERO),
                cor: if is_glass { enc.cor_glass } else { enc.cor_mesh },
                mu: if is_glass { enc.mu_glass } else { enc.mu_mesh },
                pos: Vec3Fixed::new(sign * (enc.back_x - r), hit_pos.y, hit_pos.z),
            };
            if best.is_none_or(|b| cand.toi < b.toi) {
                best = Some(cand);
            }
        }
    }

    // 2. Side walls at z = +/-side_z (FIP Padel: stepped 3m/2m glass near back walls, 3m wire mesh mid-court)
    for sign in [Fixed64::NEG_ONE, Fixed64::ONE] {
        let wz = sign * enc.side_z;
        let d0 = sign * (wz - p0.z);
        let d1 = sign * (wz - p1.z);
        let toi = if d0 >= r && d1 < r && (d0 - d1) > Fixed64::ZERO {
            ((d0 - r) / (d0 - d1)).clamp(Fixed64::ZERO, Fixed64::ONE)
        } else if d0 <= r + Fixed64::EPSILON && d0 > -r && (vel.z * sign) > Fixed64::ZERO {
            Fixed64::ZERO
        } else {
            continue;
        };

        let hit_pos = p0.lerp(p1, toi);
        let ax = hit_pos.x.abs();
        let total_h = if ax >= enc.side_glass_step_x {
            enc.back_wall_height
        } else {
            enc.side_mesh_height
        };
        if ax <= enc.back_x + r && hit_pos.y <= total_h + r {
            let glass_h = if ax >= enc.side_glass_step_x {
                enc.side_glass_high_h
            } else if ax >= enc.side_glass_start_x {
                enc.side_glass_low_h
            } else {
                Fixed64::ZERO
            };
            let is_glass = hit_pos.y <= glass_h;
            let cand = ImpactHit {
                toi,
                kind: if is_glass {
                    CollisionKind::WallGlass
                } else {
                    CollisionKind::WallMesh
                },
                normal: Vec3Fixed::new(Fixed64::ZERO, Fixed64::ZERO, -sign),
                cor: if is_glass { enc.cor_glass } else { enc.cor_mesh },
                mu: if is_glass { enc.mu_glass } else { enc.mu_mesh },
                pos: Vec3Fixed::new(hit_pos.x, hit_pos.y, sign * (enc.side_z - r)),
            };
            if best.is_none_or(|b| cand.toi < b.toi) {
                best = Some(cand);
            }
        }
    }

    best
}

fn swept_backboards(spec: &SportSpec, p0: Vec3Fixed, p1: Vec3Fixed, vel: Vec3Fixed) -> Option<ImpactHit> {
    let hoop = spec.hoop;
    let r = spec.ball.radius_m;
    let half_thick = Fixed64::from_f64(0.015);
    let eff_r = r + half_thick;
    let mut best: Option<ImpactHit> = None;

    for sign in [Fixed64::NEG_ONE, Fixed64::ONE] {
        let bx = sign * hoop.backboard_x;
        // Signed coordinate relative to backboard center along court-inward normal (-sign)
        let d0 = sign * (bx - p0.x);
        let d1 = sign * (bx - p1.x);

        let (toi, normal_x) = if d0 >= eff_r && d1 < eff_r && (d0 - d1) > Fixed64::ZERO {
            (((d0 - eff_r) / (d0 - d1)).clamp(Fixed64::ZERO, Fixed64::ONE), -sign)
        } else if d0 <= -eff_r && d1 > -eff_r && (d1 - d0) > Fixed64::ZERO {
            (((-eff_r - d0) / (d1 - d0)).clamp(Fixed64::ZERO, Fixed64::ONE), sign)
        } else if d0.abs() < eff_r && (vel.x * sign > Fixed64::ZERO && d0 > Fixed64::ZERO) {
            (Fixed64::ZERO, -sign)
        } else {
            continue;
        };

        let hit_pos = p0.lerp(p1, toi);
        if hit_pos.y >= hoop.backboard_min_y - r
            && hit_pos.y <= hoop.backboard_max_y + r
            && hit_pos.z.abs() <= hoop.backboard_half_w + r
        {
            let cand = ImpactHit {
                toi,
                kind: CollisionKind::Backboard,
                normal: Vec3Fixed::new(normal_x, Fixed64::ZERO, Fixed64::ZERO),
                cor: hoop.cor_backboard,
                mu: Fixed64::from_f64(0.32),
                pos: hit_pos,
            };
            if best.is_none_or(|b| cand.toi < b.toi) {
                best = Some(cand);
            }
        }
    }
    best
}

/// Swept sphere-vs-torus CCD using 12-segment bracketing + 16-step bisection.
fn swept_rim_tori(spec: &SportSpec, p0: Vec3Fixed, p1: Vec3Fixed, vel: Vec3Fixed) -> Option<ImpactHit> {
    let hoop = spec.hoop;
    let r_sum = spec.ball.radius_m + hoop.tube_radius;
    let max_reach = hoop.rim_radius + r_sum;
    let mut best: Option<ImpactHit> = None;

    for sign in [Fixed64::NEG_ONE, Fixed64::ONE] {
        let hx = sign * hoop.hoop_x;

        // Broad-phase AABB reject
        let min_x = p0.x.min(p1.x);
        let max_x = p0.x.max(p1.x);
        let min_y = p0.y.min(p1.y);
        let max_y = p0.y.max(p1.y);
        let min_z = p0.z.min(p1.z);
        let max_z = p0.z.max(p1.z);
        if max_x < hx - max_reach
            || min_x > hx + max_reach
            || max_y < hoop.rim_y - r_sum
            || min_y > hoop.rim_y + r_sum
            || max_z < -max_reach
            || min_z > max_reach
        {
            continue;
        }

        let eval_sdf_and_normal = |pos: Vec3Fixed| -> (Fixed64, Vec3Fixed) {
            let dx = pos.x - hx;
            let dy = pos.y - hoop.rim_y;
            let dz = pos.z;
            let rho_xz = Fixed64::sqrt_q64_64(
                (dx.0 as i128) * (dx.0 as i128) + (dz.0 as i128) * (dz.0 as i128),
            );
            let radial = rho_xz - hoop.rim_radius;
            let dist = Fixed64::sqrt_q64_64(
                (radial.0 as i128) * (radial.0 as i128) + (dy.0 as i128) * (dy.0 as i128),
            );
            let sdf = dist - r_sum;
            let normal = if rho_xz > Fixed64::EPSILON && dist > Fixed64::EPSILON {
                let cx = hx + hoop.rim_radius * (dx / rho_xz);
                let cz = hoop.rim_radius * (dz / rho_xz);
                Vec3Fixed::new(pos.x - cx, dy, pos.z - cz).div_scalar(dist)
            } else {
                Vec3Fixed::UNIT_Y
            };
            (sdf, normal)
        };

        let (sdf0, n0) = eval_sdf_and_normal(p0);
        if sdf0 <= Fixed64::ZERO {
            if n0.dot(vel) < Fixed64::ZERO {
                let cand = ImpactHit {
                    toi: Fixed64::ZERO,
                    kind: CollisionKind::Rim,
                    normal: n0,
                    cor: hoop.cor_rim,
                    mu: hoop.mu_rim,
                    pos: p0,
                };
                if best.is_none_or(|b| cand.toi < b.toi) {
                    best = Some(cand);
                }
            }
            continue;
        }

        const SAMPLES: i64 = 12;
        let mut prev_t = Fixed64::ZERO;
        for i in 1..=SAMPLES {
            let cur_t = Fixed64::from_ratio(i, SAMPLES);
            let pos = p0.lerp(p1, cur_t);
            let (sdf, _) = eval_sdf_and_normal(pos);
            if sdf <= Fixed64::ZERO {
                let mut lo = prev_t;
                let mut hi = cur_t;
                for _ in 0..16 {
                    let mid = (lo + hi) * Fixed64::HALF;
                    let (m_sdf, _) = eval_sdf_and_normal(p0.lerp(p1, mid));
                    if m_sdf > Fixed64::ZERO {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                let hit_pos = p0.lerp(p1, hi);
                let (_, normal) = eval_sdf_and_normal(hit_pos);
                let cand = ImpactHit {
                    toi: hi,
                    kind: CollisionKind::Rim,
                    normal,
                    cor: hoop.cor_rim,
                    mu: hoop.mu_rim,
                    pos: hit_pos,
                };
                if best.is_none_or(|b| cand.toi < b.toi) {
                    best = Some(cand);
                }
                break;
            }
            prev_t = cur_t;
        }
    }

    best
}

fn swept_goal_posts_and_crossbar(
    spec: &SportSpec,
    p0: Vec3Fixed,
    p1: Vec3Fixed,
    vel: Vec3Fixed,
) -> Option<ImpactHit> {
    let goal = spec.goal;
    let r_sum = spec.ball.radius_m + goal.post_radius;
    // Broad-phase slab reject: skip all 6 cylinder solvers when ball is away from either goal line
    let min_abs_x = p0.x.abs().min(p1.x.abs());
    let max_abs_x = p0.x.abs().max(p1.x.abs());
    if max_abs_x < goal.goal_line_x - r_sum || min_abs_x > goal.goal_line_x + r_sum {
        return None;
    }
    let mut best: Option<ImpactHit> = None;

    for x_sign in [Fixed64::NEG_ONE, Fixed64::ONE] {
        let gx = x_sign * goal.goal_line_x;

        // Vertical posts
        let (y_min, y_max) = if goal.is_upright_above_crossbar {
            (goal.crossbar_y, goal.upright_top_y + spec.ball.radius_m)
        } else {
            (Fixed64::ZERO, goal.crossbar_y + spec.ball.radius_m)
        };

        for z_sign in [Fixed64::NEG_ONE, Fixed64::ONE] {
            let gz = z_sign * goal.half_width_z;
            if let Some((toi, nx, nz)) =
                swept_vertical_cylinder_xz(p0, p1, vel, gx, gz, r_sum, y_min, y_max)
            {
                let cand = ImpactHit {
                    toi,
                    kind: CollisionKind::GoalPost,
                    normal: Vec3Fixed::new(nx, Fixed64::ZERO, nz),
                    cor: goal.cor_post,
                    mu: Fixed64::from_f64(0.35),
                    pos: p0.lerp(p1, toi),
                };
                if best.is_none_or(|b| cand.toi < b.toi) {
                    best = Some(cand);
                }
            }
        }

        // Horizontal crossbar at (gx, crossbar_y, z) for z in [-half_width_z, +half_width_z]
        if let Some((toi, nx, ny)) = swept_horizontal_cylinder_xy(
            p0,
            p1,
            vel,
            gx,
            goal.crossbar_y,
            r_sum,
            -goal.half_width_z - spec.ball.radius_m,
            goal.half_width_z + spec.ball.radius_m,
        ) {
            let cand = ImpactHit {
                toi,
                kind: CollisionKind::Crossbar,
                normal: Vec3Fixed::new(nx, ny, Fixed64::ZERO),
                cor: goal.cor_post,
                mu: Fixed64::from_f64(0.35),
                pos: p0.lerp(p1, toi),
            };
            if best.is_none_or(|b| cand.toi < b.toi) {
                best = Some(cand);
            }
        }
    }

    best
}

#[allow(clippy::too_many_arguments)]
fn swept_vertical_cylinder_xz(
    p0: Vec3Fixed,
    p1: Vec3Fixed,
    vel: Vec3Fixed,
    cx: Fixed64,
    cz: Fixed64,
    r_sum: Fixed64,
    y_min: Fixed64,
    y_max: Fixed64,
) -> Option<(Fixed64, Fixed64, Fixed64)> {
    let ox = p0.x - cx;
    let oz = p0.z - cz;
    let dx = p1.x - p0.x;
    let dz = p1.z - p0.z;

    let a_q64 = (dx.0 as i128) * (dx.0 as i128) + (dz.0 as i128) * (dz.0 as i128);
    let c_q64 = (ox.0 as i128) * (ox.0 as i128) + (oz.0 as i128) * (oz.0 as i128)
        - (r_sum.0 as i128) * (r_sum.0 as i128);

    if c_q64 <= 0 {
        let dot_v = (ox.0 as i128) * (vel.x.0 as i128) + (oz.0 as i128) * (vel.z.0 as i128);
        if dot_v < 0 && p0.y >= y_min && p0.y <= y_max {
            let n = Vec3Fixed::new(ox, Fixed64::ZERO, oz).normalized();
            return Some((Fixed64::ZERO, n.x, n.z));
        }
        return None;
    }

    if a_q64 == 0 {
        return None;
    }

    let b_half_q64 = (ox.0 as i128) * (dx.0 as i128) + (oz.0 as i128) * (dz.0 as i128);
    if b_half_q64 >= 0 {
        return None;
    }

    // Solve a*t^2 + 2*b_half*t + c = 0 -> t = (-b_half - sqrt(b_half^2 - a*c)) / a
    let b_half_f = Fixed64::from_raw(((b_half_q64) >> 32) as i64);
    let a_f = Fixed64::from_raw((a_q64 >> 32) as i64);
    let c_f = Fixed64::from_raw((c_q64 >> 32) as i64);
    let disc = b_half_f * b_half_f - a_f * c_f;
    if disc < Fixed64::ZERO || a_f <= Fixed64::ZERO {
        return None;
    }
    let toi = (-b_half_f - disc.sqrt()) / a_f;
    if toi < Fixed64::ZERO || toi > Fixed64::ONE {
        return None;
    }
    let hit = p0.lerp(p1, toi);
    if hit.y < y_min || hit.y > y_max {
        return None;
    }
    let n = Vec3Fixed::new(hit.x - cx, Fixed64::ZERO, hit.z - cz).normalized();
    Some((toi, n.x, n.z))
}

#[allow(clippy::too_many_arguments)]
fn swept_horizontal_cylinder_xy(
    p0: Vec3Fixed,
    p1: Vec3Fixed,
    vel: Vec3Fixed,
    cx: Fixed64,
    cy: Fixed64,
    r_sum: Fixed64,
    z_min: Fixed64,
    z_max: Fixed64,
) -> Option<(Fixed64, Fixed64, Fixed64)> {
    let ox = p0.x - cx;
    let oy = p0.y - cy;
    let dx = p1.x - p0.x;
    let dy = p1.y - p0.y;

    let a_q64 = (dx.0 as i128) * (dx.0 as i128) + (dy.0 as i128) * (dy.0 as i128);
    let c_q64 = (ox.0 as i128) * (ox.0 as i128) + (oy.0 as i128) * (oy.0 as i128)
        - (r_sum.0 as i128) * (r_sum.0 as i128);

    if c_q64 <= 0 {
        let dot_v = (ox.0 as i128) * (vel.x.0 as i128) + (oy.0 as i128) * (vel.y.0 as i128);
        if dot_v < 0 && p0.z >= z_min && p0.z <= z_max {
            let n = Vec3Fixed::new(ox, oy, Fixed64::ZERO).normalized();
            return Some((Fixed64::ZERO, n.x, n.y));
        }
        return None;
    }

    if a_q64 == 0 {
        return None;
    }

    let b_half_q64 = (ox.0 as i128) * (dx.0 as i128) + (oy.0 as i128) * (dy.0 as i128);
    if b_half_q64 >= 0 {
        return None;
    }

    let b_half_f = Fixed64::from_raw((b_half_q64 >> 32) as i64);
    let a_f = Fixed64::from_raw((a_q64 >> 32) as i64);
    let c_f = Fixed64::from_raw((c_q64 >> 32) as i64);
    let disc = b_half_f * b_half_f - a_f * c_f;
    if disc < Fixed64::ZERO || a_f <= Fixed64::ZERO {
        return None;
    }
    let toi = (-b_half_f - disc.sqrt()) / a_f;
    if toi < Fixed64::ZERO || toi > Fixed64::ONE {
        return None;
    }
    let hit = p0.lerp(p1, toi);
    if hit.z < z_min || hit.z > z_max {
        return None;
    }
    let n = Vec3Fixed::new(hit.x - cx, hit.y - cy, Fixed64::ZERO).normalized();
    Some((toi, n.x, n.y))
}

/// Passive energy-bounded bounce impulse model:
/// - Normal restitution `e in (0, 1]`
/// - Tangential Coulomb-capped slip impulse with optional restitution for gripping courts
/// - Rim backspin tangential gear-effect ("shooter's bounce")
/// - Deterministic oblong football bounce perturbation (clamped so `KE_after <= KE_before`)
fn apply_passive_bounce(world: &mut WorldState, impact: ImpactHit) {
    let mut n = if impact.normal.x.0 == 0
        && impact.normal.y.0 == Fixed64::ONE_RAW
        && impact.normal.z.0 == 0
    {
        impact.normal
    } else {
        impact.normal.normalized()
    };
    if n.norm_sq() == Fixed64::ZERO {
        n = Vec3Fixed::UNIT_Y;
    }

    let v_in = world.ball.vel;
    let vn = v_in.dot(n);
    if vn >= Fixed64::ZERO {
        return;
    }

    let pre_ke = world.ball_kinetic_energy();

    // Football oblong ground bounce: perturb effective normal based on deterministic nose pitch + phase.
    if world.spec.sport_id == SportId::FootballNfl && impact.kind == CollisionKind::Ground {
        let pitch = world.ball.orientation.dot(Vec3Fixed::UNIT_Y);
        let phase_angle = Fixed64::from_int((world.tick.wrapping_mul(37) ^ world.rng_seed) as i64 % 628)
            * Fixed64::from_f64(0.01);
        let deflect_amp = Fixed64::from_f64(0.28) * (Fixed64::ONE - pitch.abs());
        let pert_x = phase_angle.cos() * deflect_amp;
        let pert_z = phase_angle.sin() * deflect_amp;
        n = Vec3Fixed::new(n.x + pert_x, n.y, n.z + pert_z).normalized();
        // Re-check inward normal projection
        if v_in.dot(n) >= Fixed64::ZERO {
            n = impact.normal.normalized();
        }
    }

    let vn_eff = v_in.dot(n);
    let ground = impact.kind == CollisionKind::Ground;
    let e = if ground && world.spec.bounce.is_some() {
        world.spec.ground_restitution_at(-vn_eff)
    } else {
        impact.cor.clamp(Fixed64::ZERO, Fixed64::ONE)
    };
    let mu = impact.mu.max(Fixed64::ZERO);
    let r = world.spec.ball.radius_m;
    let alpha = world.spec.ball.inertia_factor;

    // Normal impulse update
    let v_n_vec = n.scale(vn_eff);
    let v_t_in = v_in - v_n_vec;
    let v_n_out = n.scale(-e * vn_eff);

    // Contact point tangential surface velocity: v_t + (omega x (-r * n))_t
    let r_contact = n.scale(-r);
    let surface_spin_vel = world.ball.omega.cross(r_contact);
    let v_slip = v_t_in + (surface_spin_vel - n.scale(surface_spin_vel.dot(n)));
    let slip_norm = v_slip.norm();

    let (v_t_out, mut w_out) = if slip_norm > Fixed64::EPSILON {
        // A gripping, compliant contact can reverse slip by a fraction of its incoming value.
        let tangential_cor = if ground {
            world.spec.bounce.map_or(Fixed64::ZERO, |curve| curve.tangential_cor)
        } else {
            Fixed64::ZERO
        };
        let roll_gain = alpha / (Fixed64::ONE + alpha);
        let max_roll_dv = slip_norm * roll_gain * (Fixed64::ONE + tangential_cor);
        let coulomb_cap = mu * (Fixed64::ONE + e) * (-vn_eff);
        let dv_mag = max_roll_dv.min(coulomb_cap);
        let dv_t = v_slip.div_scalar(slip_norm).scale(-dv_mag);

        // Torque impulse: d_omega = -(n x dv_t) / (alpha * r)
        let denom = alpha * r;
        let d_omega = if denom > Fixed64::EPSILON {
            n.cross(dv_t).div_scalar(-denom)
        } else {
            Vec3Fixed::ZERO
        };

        (v_t_in + dv_t, world.ball.omega + d_omega)
    } else {
        (v_t_in, world.ball.omega)
    };

    // Slight normal spin damping on impact (surface contact torque)
    let w_n = n.scale(w_out.dot(n));
    w_out = w_out - w_n.scale(Fixed64::from_f64(0.15));

    world.ball.vel = v_n_out + v_t_out;
    world.ball.omega = w_out;

    // Strict passivity invariant guard against Q32.32 rounding edge cases
    let post_ke = world.ball_kinetic_energy();
    if post_ke > pre_ke && post_ke > Fixed64::EPSILON {
        let scale = (pre_ke / post_ke).sqrt();
        world.ball.vel = world.ball.vel.scale(scale);
        world.ball.omega = world.ball.omega.scale(scale);
    }
}

#[inline]
fn is_in_bounds(spec: &SportSpec, pos: Vec3Fixed) -> bool {
    pos.x.abs() <= spec.arena.half_length_x && pos.z.abs() <= spec.arena.half_width_z
}

fn check_scoring_sensors(world: &WorldState, p0: Vec3Fixed, obs: &mut WorldObservation) {
    let p1 = world.ball.pos;

    if world.spec.hoop.present {
        let hoop = world.spec.hoop;
        if p0.y >= hoop.rim_y && p1.y < hoop.rim_y {
            let denom = p0.y - p1.y;
            let t = if denom > Fixed64::ZERO {
                ((p0.y - hoop.rim_y) / denom).clamp(Fixed64::ZERO, Fixed64::ONE)
            } else {
                Fixed64::ZERO
            };
            let cross_pos = p0.lerp(p1, t);
            let inner_r = hoop.rim_radius - hoop.tube_radius;
            for side in [-1_i8, 1_i8] {
                let hx = Fixed64::from_int(side as i64) * hoop.hoop_x;
                let dx = cross_pos.x - hx;
                let dz = cross_pos.z;
                let dist_sq = dx * dx + dz * dz;
                if dist_sq < inner_r * inner_r {
                    obs.scored_side = side;
                    // Classify 2pt vs 3pt from shot_origin
                    let sx = world.ball.shot_origin.x - hx;
                    let sz = world.ball.shot_origin.z;
                    let shot_dist_sq = sx * sx + sz * sz;
                    let is_3pt = shot_dist_sq >= hoop.three_pt_radius * hoop.three_pt_radius
                        || sz.abs() >= hoop.three_pt_corner_z;
                    obs.shot_points = if is_3pt { 3 } else { 2 };
                    return;
                }
            }
        }
    }

    if world.spec.goal.present && world.spec.sport_id == SportId::SoccerFifa {
        let goal = world.spec.goal;
        let threshold_x = goal.goal_line_x + world.spec.ball.radius_m;
        if p1.z.abs() < goal.half_width_z - world.spec.ball.radius_m
            && p1.y < goal.crossbar_y - world.spec.ball.radius_m
        {
            if p0.x <= threshold_x && p1.x > threshold_x {
                obs.scored_side = 1;
                obs.shot_points = 1;
            } else if p0.x >= -threshold_x && p1.x < -threshold_x {
                obs.scored_side = -1;
                obs.shot_points = 1;
            }
        }
    }
}

fn clamp_containment(world: &mut WorldState) {
    let a = world.spec.arena;
    let r = world.spec.ball.radius_m;
    if world.ball.pos.x > a.containment_x {
        world.ball.pos.x = a.containment_x;
        if world.ball.vel.x > Fixed64::ZERO {
            world.ball.vel.x = -world.ball.vel.x * Fixed64::HALF;
        }
    } else if world.ball.pos.x < -a.containment_x {
        world.ball.pos.x = -a.containment_x;
        if world.ball.vel.x < Fixed64::ZERO {
            world.ball.vel.x = -world.ball.vel.x * Fixed64::HALF;
        }
    }

    if world.ball.pos.z > a.containment_z {
        world.ball.pos.z = a.containment_z;
        if world.ball.vel.z > Fixed64::ZERO {
            world.ball.vel.z = -world.ball.vel.z * Fixed64::HALF;
        }
    } else if world.ball.pos.z < -a.containment_z {
        world.ball.pos.z = -a.containment_z;
        if world.ball.vel.z < Fixed64::ZERO {
            world.ball.vel.z = -world.ball.vel.z * Fixed64::HALF;
        }
    }

    if world.ball.pos.y > a.containment_y {
        world.ball.pos.y = a.containment_y;
        if world.ball.vel.y > Fixed64::ZERO {
            world.ball.vel.y = Fixed64::ZERO;
        }
    } else if world.ball.pos.y < r {
        world.ball.pos.y = r;
    }
}
