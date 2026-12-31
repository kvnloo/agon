//! Strongly typed sport presets, physical SI constants, surface parameters, and arena colliders
//! for all 11 sports executing on the unified `WorldKernel`.
//!
//! References:
//! - **Tennis (`TennisItf`)**: ITF Rules of Tennis (Court: 23.77m x 8.23m singles / 10.97m doubles;
//!   Net: 0.914m center / 1.07m posts; Ball: 56.0-59.4g, 65.4-68.6mm diameter; Brody, Cross & Lindsey).
//! - **Pickleball (`PickleballUsapa2026`)**: USA Pickleball Official Rulebook 2026 (Court: 13.41m x 6.10m;
//!   NVZ: 2.13m / 7ft; Net: 0.864m center / 0.914m posts; Ball: 26g, 74mm, 26-40 holes).
//! - **Soccer (`SoccerFifa`)**: FIFA Laws of the Game Law 1 & Law 2 (Pitch: 105m x 68m; Goal: 7.32m x 2.44m,
//!   120mm posts; Ball: 430g, r=110mm; Reynolds drag crisis Re_crit ~ 1.8e5, Mehta 1985 / Goff 2013).
//! - **American Football (`FootballNfl`)**: NFL Official Playing Rules Rule 1 & 2 (Field: 109.73m x 48.76m
//!   including two 10yd end zones; Uprights: 5.64m wide, crossbar 3.048m; Prolate spheroid a=0.140m,
//!   b=0.085m, m=0.415kg; Rae 2003 / Watts & Moore).
//! - **Basketball (`BasketballNbaFiba`)**: NBA/FIBA Official Rules (Court: 28.65m x 15.24m; Rim: y=3.048m,
//!   R=0.2286m, tube r=0.010m; Backboard: 1.83m x 1.07m; Ball: 624g, r=121.3mm; Brancazio 1981).
//! - **Padel (`PadelFip`)**: FIP Official Rules of Padel (Court: 20m x 10m enclosed by 3m tempered glass
//!   & 3m/4m welded wire mesh; Net: 0.88m center / 0.92m posts; Ball: 57.5g, r=32.7mm, 135-145cm rebound).
//! - **Table Tennis (`TableTennisIttf`)**: ITTF Laws of Table Tennis (Table: 2.74m x 1.525m, 23cm rebound
//!   from 30cm drop; Net: 15.25cm height + 15.25cm overhang; 40+ ABS Ball: 2.7g, r=20mm; Cross 2011).
//! - **Volleyball (`VolleyballFivb`)**: FIVB Official Volleyball Rules (Court: 18m x 9m, 3m attack line;
//!   Net: 2.43m top / 1.43m bottom band; Ball: 270g, r=105mm; Reynolds float-serve crisis, Wei et al. 1988).
//! - **Badminton (`BadmintonBwf`)**: BWF Laws of Badminton (Court: 13.40m x 6.10m doubles / 5.18m singles;
//!   Net: 1.524m center / 1.55m posts / 0.764m bottom band; Shuttle: 5.0g, r=32mm; Cohen et al. 2015 / Cooke 1999).
//! - **Baseball (`BaseballMlb`)**: MLB Official Baseball Rules (Diamond: 27.432m bases, 18.44m rubber;
//!   Ball: 145.5g, r=36.9mm, 108 seams; Nathan 2008 spin drag/Magnus & Barton Smith 2020/2021 Seam-Shifted Wake).
//! - **Golf (`GolfUsga`)**: USGA & R&A Rules of Golf (Ball: 45.93g, r=21.335mm; Cup: 107.95mm;
//!   Dimple early boundary-layer drag crisis Re_crit ~ 6e4 & backspin lift, Bearman & Harvey 1976 / Quintavalla 2002).

use crate::fixed::Fixed64;

pub(crate) mod generated;
pub use generated::{AIR_DENSITY_KG_M3, AIR_VISCOSITY_PA_S};

/// Supported sports over the sport-blind `WorldKernel`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum SportId {
    TennisItf = 0,
    PickleballUsapa2026 = 1,
    SoccerFifa = 2,
    FootballNfl = 3,
    BasketballNbaFiba = 4,
    PadelFip = 5,
    TableTennisIttf = 6,
    VolleyballFivb = 7,
    BadmintonBwf = 8,
    BaseballMlb = 9,
    GolfUsga = 10,
}

impl SportId {
    pub const ALL: [SportId; 11] = [
        SportId::TennisItf,
        SportId::PickleballUsapa2026,
        SportId::SoccerFifa,
        SportId::FootballNfl,
        SportId::BasketballNbaFiba,
        SportId::PadelFip,
        SportId::TableTennisIttf,
        SportId::VolleyballFivb,
        SportId::BadmintonBwf,
        SportId::BaseballMlb,
        SportId::GolfUsga,
    ];

    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::TennisItf),
            1 => Some(Self::PickleballUsapa2026),
            2 => Some(Self::SoccerFifa),
            3 => Some(Self::FootballNfl),
            4 => Some(Self::BasketballNbaFiba),
            5 => Some(Self::PadelFip),
            6 => Some(Self::TableTennisIttf),
            7 => Some(Self::VolleyballFivb),
            8 => Some(Self::BadmintonBwf),
            9 => Some(Self::BaseballMlb),
            10 => Some(Self::GolfUsga),
            _ => None,
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::TennisItf => "tennis_itf",
            Self::PickleballUsapa2026 => "pickleball_usapa_2026",
            Self::SoccerFifa => "soccer_fifa",
            Self::FootballNfl => "football_nfl",
            Self::BasketballNbaFiba => "basketball_nba_fiba",
            Self::PadelFip => "padel_fip",
            Self::TableTennisIttf => "table_tennis_ittf",
            Self::VolleyballFivb => "volleyball_fivb",
            Self::BadmintonBwf => "badminton_bwf",
            Self::BaseballMlb => "baseball_mlb",
            Self::GolfUsga => "golf_usga",
        }
    }
}

/// Playing surface presets with distinct normal restitution modifiers, tangential friction (`mu`),
/// and athlete traction dynamics.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum SurfaceKind {
    TennisHard = 0,
    TennisClay = 1,
    TennisGrass = 2,
    PickleballOutdoor = 3,
    PickleballIndoor = 4,
    SoccerTurf = 5,
    SoccerWetTurf = 6,
    FootballTurf = 7,
    BasketballHardwood = 8,
    PadelTurf = 9,
    TableTennisWood = 10,
    VolleyballHardwood = 11,
    BadmintonSynthetic = 12,
    BaseballGrassDirt = 13,
    GolfFairwayGreen = 14,
    RigidPlate = 15,
}

impl SurfaceKind {
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::TennisHard),
            1 => Some(Self::TennisClay),
            2 => Some(Self::TennisGrass),
            3 => Some(Self::PickleballOutdoor),
            4 => Some(Self::PickleballIndoor),
            5 => Some(Self::SoccerTurf),
            6 => Some(Self::SoccerWetTurf),
            7 => Some(Self::FootballTurf),
            8 => Some(Self::BasketballHardwood),
            9 => Some(Self::PadelTurf),
            10 => Some(Self::TableTennisWood),
            11 => Some(Self::VolleyballHardwood),
            12 => Some(Self::BadmintonSynthetic),
            13 => Some(Self::BaseballGrassDirt),
            14 => Some(Self::GolfFairwayGreen),
            15 => Some(Self::RigidPlate),
            _ => None,
        }
    }
}

/// Aerodynamic force regime selector for `WorldKernel`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum AeroModel {
    StandardSphere = 0,
    PerforatedPickleball = 1,
    SoccerDragCrisis = 2,
    FootballProlate = 3,
    BadmintonShuttle = 4,
    BaseballSeamWake = 5,
    GolfDimple = 6,
}

/// Physical surface interaction and locomotion constants.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct SurfaceSpec {
    pub kind: SurfaceKind,
    /// Multiplier on the ball's reference restitution. The lab fixture uses 1.
    pub restitution_scale: Fixed64,
    /// Coulomb sliding friction coefficient `mu > 0`.
    pub mu: Fixed64,
    /// Athlete max run speed `(m/s)`.
    pub athlete_max_speed: Fixed64,
    /// Athlete burst acceleration `(m/s^2)`.
    pub athlete_accel: Fixed64,
    /// Athlete braking / slide deceleration `(m/s^2)`.
    pub athlete_decel: Fixed64,
}

/// Ball aerodynamic and inertial properties.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct BallSpec {
    /// Normal restitution on the governing-body reference surface.
    pub restitution: Fixed64,
    pub mass_kg: Fixed64,
    /// Effective spherical collision radius `(m)` (or minor semi-axis `b` for prolate spheroid).
    pub radius_m: Fixed64,
    /// Major semi-axis `(m)` (`== radius_m` for spheres, `0.140m` for football).
    pub semi_major_m: Fixed64,
    /// Minor semi-axis `(m)` (`== radius_m` for spheres, `0.085m` for football).
    pub semi_minor_m: Fixed64,
    /// Frontal cross-sectional area `pi * r^2` `(m^2)`.
    pub area_m2: Fixed64,
    /// Broadside projected area `pi * a * b` `(m^2)` for prolate spheroid tumble.
    pub broadside_area_m2: Fixed64,
    /// Dimensionless rotational inertia factor `alpha = I / (m * r^2)`.
    pub inertia_factor: Fixed64,
    /// Base drag coefficient `C_D` (or nose-on spiral `C_D` for football).
    pub cd_base: Fixed64,
    /// Broadside drag coefficient `C_D` (for football tumble).
    pub cd_broadside: Fixed64,
    /// Maximum Magnus lift coefficient `C_{L,max}`.
    pub cl_max: Fixed64,
    /// Spin-to-lift scaling factor.
    pub magnus_scale: Fixed64,
    /// Scale applied to Magnus forces with an upward vertical component.
    pub backspin_cl_scale: Fixed64,
    pub magnus_spin_floor: Fixed64,
    /// Aerodynamic spin decay factor `(1/s)`.
    pub spin_decay_rate: Fixed64,
    /// Precomputed `rho * D / mu_air` so `Re = v * re_factor` without small floats.
    pub re_factor: Fixed64,
    /// Precomputed `1 / mass_kg` `(1/kg)` to eliminate per-RK4-stage divisions.
    pub inv_mass: Fixed64,
    /// Precomputed `0.5 * rho * area_m2 / mass_kg` `(1/m)`.
    pub half_rho_area_inv_mass: Fixed64,
    /// Precomputed `0.5 * rho * cd_base * area_m2 / mass_kg` `(1/m)` for zero-div drag.
    pub drag_k_base: Fixed64,
    /// Precomputed `0.5 * rho * cd_broadside * broadside_area_m2 / mass_kg` `(1/m)` for prolate drag.
    pub drag_k_broadside: Fixed64,
    /// Precomputed `0.5 * rho * area_m2 * cl_max * magnus_scale * radius_m / mass_kg` for algebraic Magnus.
    pub magnus_k_r: Fixed64,
    /// Precomputed `0.21 / (2 * radius_m)` for zero-div knuckleball Strouhal frequency.
    pub knuckle_freq_k: Fixed64,
    pub aero_model: AeroModel,
}

impl BallSpec {
    #[allow(clippy::too_many_arguments)]
    fn build(
        mass_kg: f64,
        radius_m: f64,
        semi_major_m: f64,
        inertia_factor: f64,
        cd_base: f64,
        cd_broadside: f64,
        cl_max: f64,
        magnus_scale: f64,
        spin_decay_rate: f64,
        restitution: f64,
        broadside_area_scale: Option<f64>,
        aero_model: AeroModel,
    ) -> Self {
        let area_m2 = core::f64::consts::PI * radius_m * radius_m;
        let broadside_area_m2 = match broadside_area_scale {
            Some(scale) => area_m2 * scale,
            None => core::f64::consts::PI * semi_major_m * radius_m,
        };
        let inv_m = 1.0 / mass_kg;
        let half_rho = 0.5 * AIR_DENSITY_KG_M3;
        let half_rho_area_inv_m = half_rho * area_m2 * inv_m;
        Self {
            restitution: Fixed64::from_f64(restitution),
            mass_kg: Fixed64::from_f64(mass_kg),
            radius_m: Fixed64::from_f64(radius_m),
            semi_major_m: Fixed64::from_f64(semi_major_m),
            semi_minor_m: Fixed64::from_f64(radius_m),
            area_m2: Fixed64::from_f64(area_m2),
            broadside_area_m2: Fixed64::from_f64(broadside_area_m2),
            inertia_factor: Fixed64::from_f64(inertia_factor),
            cd_base: Fixed64::from_f64(cd_base),
            cd_broadside: Fixed64::from_f64(cd_broadside),
            cl_max: Fixed64::from_f64(cl_max),
            magnus_scale: Fixed64::from_f64(magnus_scale),
            backspin_cl_scale: Fixed64::ONE,
            magnus_spin_floor: Fixed64::from_f64(0.45),
            spin_decay_rate: Fixed64::from_f64(spin_decay_rate),
            re_factor: Fixed64::from_f64(AIR_DENSITY_KG_M3 * (2.0 * radius_m) / AIR_VISCOSITY_PA_S),
            inv_mass: Fixed64::from_f64(inv_m),
            half_rho_area_inv_mass: Fixed64::from_f64(half_rho_area_inv_m),
            drag_k_base: Fixed64::from_f64(half_rho_area_inv_m * cd_base),
            drag_k_broadside: Fixed64::from_f64(half_rho * broadside_area_m2 * cd_broadside * inv_m),
            magnus_k_r: Fixed64::from_f64(half_rho_area_inv_m * cl_max * magnus_scale * radius_m),
            knuckle_freq_k: Fixed64::from_f64(0.21 / (2.0 * radius_m)),
            aero_model,
        }
    }

    fn with_lift_asymmetry(mut self, backspin_scale: Fixed64, spin_floor: Fixed64) -> Self {
        self.backspin_cl_scale = backspin_scale;
        self.magnus_spin_floor = spin_floor;
        self
    }
}

/// Court / field geometry bounds (origin `(0, 0, 0)` at center of play).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ArenaBounds {
    pub half_length_x: Fixed64,
    pub half_width_z: Fixed64,
    pub singles_half_width_z: Fixed64,
    pub service_line_x: Fixed64,
    pub endzone_line_x: Fixed64,
    /// Outer safety containment box half-extent `(m)` so out-of-bounds balls remain finite & bounded.
    pub containment_x: Fixed64,
    pub containment_z: Fixed64,
    pub containment_y: Fixed64,
}

/// Parabolic-sag net + net-post collider specification (Tennis, Pickleball, Padel, Table Tennis, Volleyball).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct NetColliderSpec {
    pub present: bool,
    pub center_height: Fixed64,
    pub post_height: Fixed64,
    /// Bottom edge of suspended net mesh (`0` for floor-anchored nets, `1.43m` for FIVB Volleyball).
    pub bottom_height: Fixed64,
    pub post_half_span: Fixed64,
    pub post_radius: Fixed64,
    pub cor_mesh: Fixed64,
    pub cor_cord: Fixed64,
    pub cor_post: Fixed64,
    pub nvz_depth: Fixed64,
}

/// Walled court enclosure collider specification (FIP Padel tempered glass walls + welded wire mesh).
///
/// Sport-blind enclosure parameterized by back/side wall extents, stepped glass heights, and
/// independent glass vs metallic mesh restitution & friction coefficients.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct EnclosureSpec {
    pub present: bool,
    /// Back walls at `x = +/-back_x` (`10.0m` for FIP Padel).
    pub back_x: Fixed64,
    /// Side walls at `z = +/-side_z` (`5.0m` for FIP Padel).
    pub side_z: Fixed64,
    /// Total height of back wall & back side-wall corner (`4.0m`: `3m` glass + `1m` mesh).
    pub back_wall_height: Fixed64,
    /// Height of tempered glass on back walls (`3.0m`).
    pub back_glass_height: Fixed64,
    /// Side glass begins at `|x| >= side_glass_start_x` (`6.0m`, i.e., 4m from back wall).
    pub side_glass_start_x: Fixed64,
    /// Side glass steps up from `side_glass_low_h` to `side_glass_high_h` at `|x| >= side_glass_step_x` (`8.0m`).
    pub side_glass_step_x: Fixed64,
    pub side_glass_high_h: Fixed64,
    pub side_glass_low_h: Fixed64,
    /// Total height of side mesh panels along mid-court (`3.0m`).
    pub side_mesh_height: Fixed64,
    pub cor_glass: Fixed64,
    pub mu_glass: Fixed64,
    pub cor_mesh: Fixed64,
    pub mu_mesh: Fixed64,
}

/// Basketball hoop rim torus + tempered glass backboard collider specification.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct HoopSpec {
    pub present: bool,
    pub hoop_x: Fixed64,
    pub rim_y: Fixed64,
    pub rim_radius: Fixed64,
    pub tube_radius: Fixed64,
    pub backboard_x: Fixed64,
    pub backboard_half_w: Fixed64,
    pub backboard_min_y: Fixed64,
    pub backboard_max_y: Fixed64,
    pub cor_rim: Fixed64,
    pub cor_backboard: Fixed64,
    pub mu_rim: Fixed64,
    pub three_pt_radius: Fixed64,
    pub three_pt_corner_z: Fixed64,
}

/// Soccer goalposts/crossbar or NFL field-goal upright specification.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct GoalSpec {
    pub present: bool,
    pub is_upright_above_crossbar: bool,
    pub goal_line_x: Fixed64,
    pub half_width_z: Fixed64,
    pub crossbar_y: Fixed64,
    pub upright_top_y: Fixed64,
    pub post_radius: Fixed64,
    pub cor_post: Fixed64,
}

/// Sport-blind multi-body team physics specification (athlete-athlete contact separation,
/// ball possession/dribbling, passing/catching, tackling, offside, rebounds, and screens).
///
/// Disabled (`enabled: false`) for 1v1/2v2 net-divided racket sports (`TennisItf`, `PickleballUsapa2026`)
/// so single-player & parallel SoA stepping pay zero hot-loop overhead.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct TeamPhysicsSpec {
    pub enabled: bool,
    /// Cylindrical athlete body collision radius on XZ plane `(m)`.
    pub body_radius_m: Fixed64,
    /// Passive athlete-athlete normal restitution `[0, 1]`.
    pub body_restitution: Fixed64,
    /// Horizontal XZ ball control / catch / trap capture radius `(m)`.
    pub control_radius_m: Fixed64,
    /// Maximum ball height `y` for catching, trapping, or rebounding `(m)`.
    pub control_height_m: Fixed64,
    /// Forward pocket offset ahead of `athlete.facing` while dribbling/carrying `(m)`.
    pub dribble_offset_m: Fixed64,
    /// Nominal carry / release height above turf or floor `(m)`.
    pub carry_height_m: Fixed64,
    /// True if carrier bounces the ball harmonically during dribble (Basketball).
    pub dribble_bounces: bool,
    /// Carrier speed multiplier relative to off-ball sprint speed `(0, 1]`.
    pub carrier_speed_scale: Fixed64,
    /// Base pass release horizontal speed `(m/s)`.
    pub pass_speed_mps: Fixed64,
    /// Base pass release vertical loft velocity `(m/s)`.
    pub pass_loft_mps: Fixed64,
    /// Axial spiral spin magnitude on pass release `(rad/s)` (prolate Football spiral).
    pub pass_axial_spin: Fixed64,
    /// Opponent tackle / steal contact reach `(m)`.
    pub tackle_reach_m: Fixed64,
    /// Maximum screener horizontal speed `(m/s)` for a legal stationary screen (`0` = disabled).
    pub screen_max_speed_mps: Fixed64,
    /// FIFA Law 11 moment-of-pass offside sensor enabled.
    pub offside_enabled: bool,
    /// NBA/FIBA post-rim/backboard offensive vs defensive rebound sensor enabled.
    pub rebound_enabled: bool,
    /// NFL forward pass completion/incomplete/interception & tackle down-by-contact enabled.
    pub forward_pass_enabled: bool,
}

/// Relative normal COR curve, anchored to the calibrated drop coefficient.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct BounceSpec {
    pub reference_speed_mps: Fixed64,
    pub mid_speed_mps: Fixed64,
    pub high_speed_mps: Fixed64,
    pub mid_cor_ratio: Fixed64,
    pub high_cor_ratio: Fixed64,
    /// Contact-point tangential restitution when the ball grips the court.
    pub tangential_cor: Fixed64,
}

impl BounceSpec {
    fn normal_scale(self, normal_speed: Fixed64) -> Fixed64 {
        let (low, high, from, to) = if normal_speed <= self.mid_speed_mps {
            (self.reference_speed_mps, self.mid_speed_mps, Fixed64::ONE, self.mid_cor_ratio)
        } else {
            (self.mid_speed_mps, self.high_speed_mps, self.mid_cor_ratio, self.high_cor_ratio)
        };
        from.lerp(to, ((normal_speed - low) / (high - low)).clamp(Fixed64::ZERO, Fixed64::ONE))
    }
}

/// Lumped impact parameters at the center of an implement's face.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ContactSpec {
    pub effective_mass_kg: Fixed64,
    pub restitution: Fixed64,
    pub friction: Fixed64,
    pub dwell_s: Fixed64,
    pub tangential_response_s: Fixed64,
}

/// Movement envelope for an athlete of the sport's reference stature, in SI units.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct AthleteSpec {
    pub reference_height_m: Fixed64,
    pub run_speed_mps: Fixed64,
    pub dive_speed_mps: Fixed64,
    pub reach_m: Fixed64,
    pub dive_reach_m: Fixed64,
    pub overhead_extension_m: Fixed64,
    pub jump_height_m: Fixed64,
    pub charge_time_s: Fixed64,
    pub dive_time_s: Fixed64,
    pub recovery_time_s: Fixed64,
    pub runoff_m: Fixed64,
    pub wrist_speed_mps: Fixed64,
    pub elbow_speed_mps: Fixed64,
    pub leg_speed_mps: Fixed64,
}

impl AthleteSpec {
    /// Standing stature plus overhead extension and maximum jump rise.
    pub fn contact_height(&self, stature_scale: Fixed64) -> Fixed64 {
        (self.reference_height_m + self.overhead_extension_m + self.jump_height_m) * stature_scale
    }
}

/// Complete physical specification passed to the sport-blind `WorldKernel`.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct SportSpec {
    pub sport_id: SportId,
    pub surface: SurfaceSpec,
    pub athlete: AthleteSpec,
    pub ball: BallSpec,
    pub bounce: Option<BounceSpec>,
    pub contact: Option<ContactSpec>,
    pub arena: ArenaBounds,
    pub net: NetColliderSpec,
    pub enclosure: EnclosureSpec,
    pub hoop: HoopSpec,
    pub goal: GoalSpec,
    pub team_physics: TeamPhysicsSpec,
}

/// Equipment selection independent of the court.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum PickleballBall {
    Outdoor,
    Indoor,
}

/// Vertical, unspun drop protocol. Heights are in metres irrespective of report units.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct OfficialDropTest {
    pub release_height_m: f64,
    pub rebound_min_m: f64,
    pub rebound_max_m: f64,
    pub release_to_top: bool,
    pub rebound_to_top: bool,
    pub surface: SurfaceKind,
    pub units: &'static str,
}

impl SportSpec {
    /// Effective floor coefficient after applying the court modifier to the selected ball.
    #[inline]
    pub fn ground_restitution(&self) -> Fixed64 {
        (self.ball.restitution * self.surface.restitution_scale)
            .clamp(Fixed64::ZERO, Fixed64::ONE)
    }

    /// Floor COR at the inward normal speed, after applying the court modifier.
    pub fn ground_restitution_at(&self, normal_speed: Fixed64) -> Fixed64 {
        let scale = self.bounce.map_or(Fixed64::ONE, |curve| curve.normal_scale(normal_speed));
        (self.ball.restitution * self.surface.restitution_scale * scale)
            .clamp(Fixed64::ZERO, Fixed64::ONE)
    }
}

impl NetColliderSpec {
    pub const fn none() -> Self {
        Self {
            present: false,
            center_height: Fixed64::ZERO,
            post_height: Fixed64::ZERO,
            bottom_height: Fixed64::ZERO,
            post_half_span: Fixed64::ZERO,
            post_radius: Fixed64::ZERO,
            cor_mesh: Fixed64::ZERO,
            cor_cord: Fixed64::ZERO,
            cor_post: Fixed64::ZERO,
            nvz_depth: Fixed64::ZERO,
        }
    }

    /// Parabolic sag net height at lateral coordinate `z`.
    #[inline]
    pub fn height_at_z(&self, z: Fixed64) -> Fixed64 {
        if !self.present || self.post_half_span.0 <= 0 {
            return Fixed64::ZERO;
        }
        let ratio = (z.abs() / self.post_half_span).min(Fixed64::ONE);
        let ratio_sq = ratio * ratio;
        self.center_height + (self.post_height - self.center_height) * ratio_sq
    }
}

impl EnclosureSpec {
    pub const fn none() -> Self {
        Self {
            present: false,
            back_x: Fixed64::ZERO,
            side_z: Fixed64::ZERO,
            back_wall_height: Fixed64::ZERO,
            back_glass_height: Fixed64::ZERO,
            side_glass_start_x: Fixed64::ZERO,
            side_glass_step_x: Fixed64::ZERO,
            side_glass_high_h: Fixed64::ZERO,
            side_glass_low_h: Fixed64::ZERO,
            side_mesh_height: Fixed64::ZERO,
            cor_glass: Fixed64::ZERO,
            mu_glass: Fixed64::ZERO,
            cor_mesh: Fixed64::ZERO,
            mu_mesh: Fixed64::ZERO,
        }
    }
}

impl HoopSpec {
    pub const fn none() -> Self {
        Self {
            present: false,
            hoop_x: Fixed64::ZERO,
            rim_y: Fixed64::ZERO,
            rim_radius: Fixed64::ZERO,
            tube_radius: Fixed64::ZERO,
            backboard_x: Fixed64::ZERO,
            backboard_half_w: Fixed64::ZERO,
            backboard_min_y: Fixed64::ZERO,
            backboard_max_y: Fixed64::ZERO,
            cor_rim: Fixed64::ZERO,
            cor_backboard: Fixed64::ZERO,
            mu_rim: Fixed64::ZERO,
            three_pt_radius: Fixed64::ZERO,
            three_pt_corner_z: Fixed64::ZERO,
        }
    }
}

impl GoalSpec {
    pub const fn none() -> Self {
        Self {
            present: false,
            is_upright_above_crossbar: false,
            goal_line_x: Fixed64::ZERO,
            half_width_z: Fixed64::ZERO,
            crossbar_y: Fixed64::ZERO,
            upright_top_y: Fixed64::ZERO,
            post_radius: Fixed64::ZERO,
            cor_post: Fixed64::ZERO,
        }
    }
}

impl TeamPhysicsSpec {
    pub const fn none() -> Self {
        Self {
            enabled: false,
            body_radius_m: Fixed64::ZERO,
            body_restitution: Fixed64::ZERO,
            control_radius_m: Fixed64::ZERO,
            control_height_m: Fixed64::ZERO,
            dribble_offset_m: Fixed64::ZERO,
            carry_height_m: Fixed64::ZERO,
            dribble_bounces: false,
            carrier_speed_scale: Fixed64::ONE,
            pass_speed_mps: Fixed64::ZERO,
            pass_loft_mps: Fixed64::ZERO,
            pass_axial_spin: Fixed64::ZERO,
            tackle_reach_m: Fixed64::ZERO,
            screen_max_speed_mps: Fixed64::ZERO,
            offside_enabled: false,
            rebound_enabled: false,
            forward_pass_enabled: false,
        }
    }
}
