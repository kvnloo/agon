//! Strongly typed sport presets, physical SI constants, surface parameters, and arena colliders
//! for all 5 flagship sports executing on the unified `WorldKernel`.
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

use crate::fixed::Fixed64;

/// Standard sea-level air density `rho = 1.225 kg/m^3`.
pub const AIR_DENSITY_KG_M3: f64 = 1.225;

/// Dynamic viscosity of air at 20 C `mu = 1.81e-5 Pa*s`.
pub const AIR_VISCOSITY_PA_S: f64 = 1.81e-5;

/// Supported sports over the sport-blind `WorldKernel`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum SportId {
    TennisItf = 0,
    PickleballUsapa2026 = 1,
    SoccerFifa = 2,
    FootballNfl = 3,
    BasketballNbaFiba = 4,
}

impl SportId {
    pub const ALL: [SportId; 5] = [
        SportId::TennisItf,
        SportId::PickleballUsapa2026,
        SportId::SoccerFifa,
        SportId::FootballNfl,
        SportId::BasketballNbaFiba,
    ];

    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::TennisItf),
            1 => Some(Self::PickleballUsapa2026),
            2 => Some(Self::SoccerFifa),
            3 => Some(Self::FootballNfl),
            4 => Some(Self::BasketballNbaFiba),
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
        }
    }
}

/// Playing surface presets with distinct normal restitution (`cor`), tangential friction (`mu`),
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
}

/// Physical surface interaction and locomotion constants.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct SurfaceSpec {
    pub kind: SurfaceKind,
    /// Normal coefficient of restitution `(0, 1]`.
    pub cor: Fixed64,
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
    /// Aerodynamic spin decay factor `(1/s)`.
    pub spin_decay_rate: Fixed64,
    /// Precomputed `rho * D / mu_air` so `Re = v * re_factor` without small floats.
    pub re_factor: Fixed64,
    pub aero_model: AeroModel,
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

/// Parabolic-sag net + net-post collider specification (Tennis & Pickleball).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct NetColliderSpec {
    pub present: bool,
    pub center_height: Fixed64,
    pub post_height: Fixed64,
    pub post_half_span: Fixed64,
    pub post_radius: Fixed64,
    pub cor_mesh: Fixed64,
    pub cor_cord: Fixed64,
    pub cor_post: Fixed64,
    pub nvz_depth: Fixed64,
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

/// Complete physical specification passed to the sport-blind `WorldKernel`.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct SportSpec {
    pub sport_id: SportId,
    pub surface: SurfaceSpec,
    pub ball: BallSpec,
    pub arena: ArenaBounds,
    pub net: NetColliderSpec,
    pub hoop: HoopSpec,
    pub goal: GoalSpec,
}

impl SurfaceSpec {
    pub fn preset(kind: SurfaceKind) -> Self {
        match kind {
            SurfaceKind::TennisHard => Self {
                kind,
                cor: Fixed64::from_f64(0.78),
                mu: Fixed64::from_f64(0.58),
                athlete_max_speed: Fixed64::from_f64(7.8),
                athlete_accel: Fixed64::from_f64(16.0),
                athlete_decel: Fixed64::from_f64(22.0),
            },
            SurfaceKind::TennisClay => Self {
                kind,
                cor: Fixed64::from_f64(0.82),
                mu: Fixed64::from_f64(0.78),
                athlete_max_speed: Fixed64::from_f64(7.4),
                athlete_accel: Fixed64::from_f64(14.0),
                athlete_decel: Fixed64::from_f64(15.0),
            },
            SurfaceKind::TennisGrass => Self {
                kind,
                cor: Fixed64::from_f64(0.72),
                mu: Fixed64::from_f64(0.42),
                athlete_max_speed: Fixed64::from_f64(8.0),
                athlete_accel: Fixed64::from_f64(15.5),
                athlete_decel: Fixed64::from_f64(19.0),
            },
            SurfaceKind::PickleballOutdoor => Self {
                kind,
                cor: Fixed64::from_f64(0.65),
                mu: Fixed64::from_f64(0.45),
                athlete_max_speed: Fixed64::from_f64(6.8),
                athlete_accel: Fixed64::from_f64(16.0),
                athlete_decel: Fixed64::from_f64(24.0),
            },
            SurfaceKind::PickleballIndoor => Self {
                kind,
                cor: Fixed64::from_f64(0.60),
                mu: Fixed64::from_f64(0.38),
                athlete_max_speed: Fixed64::from_f64(6.9),
                athlete_accel: Fixed64::from_f64(16.5),
                athlete_decel: Fixed64::from_f64(24.0),
            },
            SurfaceKind::SoccerTurf => Self {
                kind,
                cor: Fixed64::from_f64(0.68),
                mu: Fixed64::from_f64(0.52),
                athlete_max_speed: Fixed64::from_f64(9.4),
                athlete_accel: Fixed64::from_f64(12.5),
                athlete_decel: Fixed64::from_f64(18.0),
            },
            SurfaceKind::SoccerWetTurf => Self {
                kind,
                cor: Fixed64::from_f64(0.70),
                mu: Fixed64::from_f64(0.34),
                athlete_max_speed: Fixed64::from_f64(9.2),
                athlete_accel: Fixed64::from_f64(11.5),
                athlete_decel: Fixed64::from_f64(14.5),
            },
            SurfaceKind::FootballTurf => Self {
                kind,
                cor: Fixed64::from_f64(0.64),
                mu: Fixed64::from_f64(0.60),
                athlete_max_speed: Fixed64::from_f64(9.8),
                athlete_accel: Fixed64::from_f64(14.0),
                athlete_decel: Fixed64::from_f64(20.0),
            },
            SurfaceKind::BasketballHardwood => Self {
                kind,
                cor: Fixed64::from_f64(0.81),
                mu: Fixed64::from_f64(0.50),
                athlete_max_speed: Fixed64::from_f64(8.6),
                athlete_accel: Fixed64::from_f64(16.5),
                athlete_decel: Fixed64::from_f64(25.0),
            },
        }
    }
}

impl SportSpec {
    /// Construct a full physical specification for `sport`, optionally overriding the default surface.
    pub fn preset(sport: SportId, surface_override: Option<SurfaceKind>) -> Self {
        match sport {
            SportId::TennisItf => {
                let surface_kind = surface_override.unwrap_or(SurfaceKind::TennisHard);
                let r = 0.0335_f64;
                let area = core::f64::consts::PI * r * r;
                Self {
                    sport_id: sport,
                    surface: SurfaceSpec::preset(surface_kind),
                    ball: BallSpec {
                        mass_kg: Fixed64::from_f64(0.0577),
                        radius_m: Fixed64::from_f64(r),
                        semi_major_m: Fixed64::from_f64(r),
                        semi_minor_m: Fixed64::from_f64(r),
                        area_m2: Fixed64::from_f64(area),
                        broadside_area_m2: Fixed64::from_f64(area),
                        inertia_factor: Fixed64::from_f64(0.6666667),
                        cd_base: Fixed64::from_f64(0.55),
                        cd_broadside: Fixed64::from_f64(0.55),
                        cl_max: Fixed64::from_f64(0.45),
                        magnus_scale: Fixed64::from_f64(1.0),
                        spin_decay_rate: Fixed64::from_f64(0.18),
                        re_factor: Fixed64::from_f64(AIR_DENSITY_KG_M3 * (2.0 * r) / AIR_VISCOSITY_PA_S),
                        aero_model: AeroModel::StandardSphere,
                    },
                    arena: ArenaBounds {
                        half_length_x: Fixed64::from_f64(11.885),
                        half_width_z: Fixed64::from_f64(5.485),
                        singles_half_width_z: Fixed64::from_f64(4.115),
                        service_line_x: Fixed64::from_f64(6.40),
                        endzone_line_x: Fixed64::from_f64(11.885),
                        containment_x: Fixed64::from_f64(32.0),
                        containment_z: Fixed64::from_f64(18.0),
                        containment_y: Fixed64::from_f64(35.0),
                    },
                    net: NetColliderSpec {
                        present: true,
                        center_height: Fixed64::from_f64(0.914),
                        post_height: Fixed64::from_f64(1.070),
                        post_half_span: Fixed64::from_f64(6.399),
                        post_radius: Fixed64::from_f64(0.045),
                        cor_mesh: Fixed64::from_f64(0.16),
                        cor_cord: Fixed64::from_f64(0.45),
                        cor_post: Fixed64::from_f64(0.65),
                        nvz_depth: Fixed64::ZERO,
                    },
                    hoop: HoopSpec::none(),
                    goal: GoalSpec::none(),
                }
            }
            SportId::PickleballUsapa2026 => {
                let surface_kind = surface_override.unwrap_or(SurfaceKind::PickleballOutdoor);
                let r = 0.037_f64;
                let area = core::f64::consts::PI * r * r;
                Self {
                    sport_id: sport,
                    surface: SurfaceSpec::preset(surface_kind),
                    ball: BallSpec {
                        mass_kg: Fixed64::from_f64(0.026),
                        radius_m: Fixed64::from_f64(r),
                        semi_major_m: Fixed64::from_f64(r),
                        semi_minor_m: Fixed64::from_f64(r),
                        area_m2: Fixed64::from_f64(area),
                        broadside_area_m2: Fixed64::from_f64(area),
                        inertia_factor: Fixed64::from_f64(0.6666667),
                        cd_base: Fixed64::from_f64(0.45),
                        cd_broadside: Fixed64::from_f64(0.45),
                        cl_max: Fixed64::from_f64(0.22),
                        magnus_scale: Fixed64::from_f64(0.35),
                        spin_decay_rate: Fixed64::from_f64(0.32),
                        re_factor: Fixed64::from_f64(AIR_DENSITY_KG_M3 * (2.0 * r) / AIR_VISCOSITY_PA_S),
                        aero_model: AeroModel::PerforatedPickleball,
                    },
                    arena: ArenaBounds {
                        half_length_x: Fixed64::from_f64(6.705),
                        half_width_z: Fixed64::from_f64(3.05),
                        singles_half_width_z: Fixed64::from_f64(3.05),
                        service_line_x: Fixed64::from_f64(2.13),
                        endzone_line_x: Fixed64::from_f64(6.705),
                        containment_x: Fixed64::from_f64(20.0),
                        containment_z: Fixed64::from_f64(12.0),
                        containment_y: Fixed64::from_f64(25.0),
                    },
                    net: NetColliderSpec {
                        present: true,
                        center_height: Fixed64::from_f64(0.864),
                        post_height: Fixed64::from_f64(0.914),
                        post_half_span: Fixed64::from_f64(3.353),
                        post_radius: Fixed64::from_f64(0.040),
                        cor_mesh: Fixed64::from_f64(0.14),
                        cor_cord: Fixed64::from_f64(0.42),
                        cor_post: Fixed64::from_f64(0.62),
                        nvz_depth: Fixed64::from_f64(2.13),
                    },
                    hoop: HoopSpec::none(),
                    goal: GoalSpec::none(),
                }
            }
            SportId::SoccerFifa => {
                let surface_kind = surface_override.unwrap_or(SurfaceKind::SoccerTurf);
                let r = 0.110_f64;
                let area = core::f64::consts::PI * r * r;
                Self {
                    sport_id: sport,
                    surface: SurfaceSpec::preset(surface_kind),
                    ball: BallSpec {
                        mass_kg: Fixed64::from_f64(0.430),
                        radius_m: Fixed64::from_f64(r),
                        semi_major_m: Fixed64::from_f64(r),
                        semi_minor_m: Fixed64::from_f64(r),
                        area_m2: Fixed64::from_f64(area),
                        broadside_area_m2: Fixed64::from_f64(area),
                        inertia_factor: Fixed64::from_f64(0.6666667),
                        cd_base: Fixed64::from_f64(0.47),
                        cd_broadside: Fixed64::from_f64(0.21),
                        cl_max: Fixed64::from_f64(0.40),
                        magnus_scale: Fixed64::from_f64(1.0),
                        spin_decay_rate: Fixed64::from_f64(0.12),
                        re_factor: Fixed64::from_f64(AIR_DENSITY_KG_M3 * (2.0 * r) / AIR_VISCOSITY_PA_S),
                        aero_model: AeroModel::SoccerDragCrisis,
                    },
                    arena: ArenaBounds {
                        half_length_x: Fixed64::from_f64(52.5),
                        half_width_z: Fixed64::from_f64(34.0),
                        singles_half_width_z: Fixed64::from_f64(34.0),
                        service_line_x: Fixed64::from_f64(36.0),
                        endzone_line_x: Fixed64::from_f64(52.5),
                        containment_x: Fixed64::from_f64(75.0),
                        containment_z: Fixed64::from_f64(50.0),
                        containment_y: Fixed64::from_f64(60.0),
                    },
                    net: NetColliderSpec::none(),
                    hoop: HoopSpec::none(),
                    goal: GoalSpec {
                        present: true,
                        is_upright_above_crossbar: false,
                        goal_line_x: Fixed64::from_f64(52.5),
                        half_width_z: Fixed64::from_f64(3.66),
                        crossbar_y: Fixed64::from_f64(2.44),
                        upright_top_y: Fixed64::from_f64(2.44),
                        post_radius: Fixed64::from_f64(0.060),
                        cor_post: Fixed64::from_f64(0.76),
                    },
                }
            }
            SportId::FootballNfl => {
                let surface_kind = surface_override.unwrap_or(SurfaceKind::FootballTurf);
                let a = 0.140_f64;
                let b = 0.085_f64;
                let nose_area = core::f64::consts::PI * b * b;
                let broad_area = core::f64::consts::PI * a * b;
                Self {
                    sport_id: sport,
                    surface: SurfaceSpec::preset(surface_kind),
                    ball: BallSpec {
                        mass_kg: Fixed64::from_f64(0.415),
                        radius_m: Fixed64::from_f64(b),
                        semi_major_m: Fixed64::from_f64(a),
                        semi_minor_m: Fixed64::from_f64(b),
                        area_m2: Fixed64::from_f64(nose_area),
                        broadside_area_m2: Fixed64::from_f64(broad_area),
                        inertia_factor: Fixed64::from_f64(0.42),
                        cd_base: Fixed64::from_f64(0.14),
                        cd_broadside: Fixed64::from_f64(0.58),
                        cl_max: Fixed64::from_f64(0.20),
                        magnus_scale: Fixed64::from_f64(0.45),
                        spin_decay_rate: Fixed64::from_f64(0.08),
                        re_factor: Fixed64::from_f64(AIR_DENSITY_KG_M3 * (2.0 * b) / AIR_VISCOSITY_PA_S),
                        aero_model: AeroModel::FootballProlate,
                    },
                    arena: ArenaBounds {
                        half_length_x: Fixed64::from_f64(54.865),
                        half_width_z: Fixed64::from_f64(24.38),
                        singles_half_width_z: Fixed64::from_f64(24.38),
                        service_line_x: Fixed64::from_f64(45.72),
                        endzone_line_x: Fixed64::from_f64(45.72),
                        containment_x: Fixed64::from_f64(75.0),
                        containment_z: Fixed64::from_f64(40.0),
                        containment_y: Fixed64::from_f64(60.0),
                    },
                    net: NetColliderSpec::none(),
                    hoop: HoopSpec::none(),
                    goal: GoalSpec {
                        present: true,
                        is_upright_above_crossbar: true,
                        goal_line_x: Fixed64::from_f64(54.865),
                        half_width_z: Fixed64::from_f64(2.82),
                        crossbar_y: Fixed64::from_f64(3.048),
                        upright_top_y: Fixed64::from_f64(10.67),
                        post_radius: Fixed64::from_f64(0.055),
                        cor_post: Fixed64::from_f64(0.72),
                    },
                }
            }
            SportId::BasketballNbaFiba => {
                let surface_kind = surface_override.unwrap_or(SurfaceKind::BasketballHardwood);
                let r = 0.1213_f64;
                let area = core::f64::consts::PI * r * r;
                Self {
                    sport_id: sport,
                    surface: SurfaceSpec::preset(surface_kind),
                    ball: BallSpec {
                        mass_kg: Fixed64::from_f64(0.624),
                        radius_m: Fixed64::from_f64(r),
                        semi_major_m: Fixed64::from_f64(r),
                        semi_minor_m: Fixed64::from_f64(r),
                        area_m2: Fixed64::from_f64(area),
                        broadside_area_m2: Fixed64::from_f64(area),
                        inertia_factor: Fixed64::from_f64(0.6666667),
                        cd_base: Fixed64::from_f64(0.47),
                        cd_broadside: Fixed64::from_f64(0.47),
                        cl_max: Fixed64::from_f64(0.28),
                        magnus_scale: Fixed64::from_f64(0.65),
                        spin_decay_rate: Fixed64::from_f64(0.14),
                        re_factor: Fixed64::from_f64(AIR_DENSITY_KG_M3 * (2.0 * r) / AIR_VISCOSITY_PA_S),
                        aero_model: AeroModel::StandardSphere,
                    },
                    arena: ArenaBounds {
                        half_length_x: Fixed64::from_f64(14.325),
                        half_width_z: Fixed64::from_f64(7.62),
                        singles_half_width_z: Fixed64::from_f64(7.62),
                        service_line_x: Fixed64::from_f64(7.0),
                        endzone_line_x: Fixed64::from_f64(14.325),
                        containment_x: Fixed64::from_f64(24.0),
                        containment_z: Fixed64::from_f64(14.0),
                        containment_y: Fixed64::from_f64(25.0),
                    },
                    net: NetColliderSpec::none(),
                    hoop: HoopSpec {
                        present: true,
                        hoop_x: Fixed64::from_f64(12.75),
                        rim_y: Fixed64::from_f64(3.048),
                        rim_radius: Fixed64::from_f64(0.2286),
                        tube_radius: Fixed64::from_f64(0.010),
                        backboard_x: Fixed64::from_f64(13.106),
                        backboard_half_w: Fixed64::from_f64(0.915),
                        backboard_min_y: Fixed64::from_f64(2.90),
                        backboard_max_y: Fixed64::from_f64(3.97),
                        cor_rim: Fixed64::from_f64(0.76),
                        cor_backboard: Fixed64::from_f64(0.78),
                        mu_rim: Fixed64::from_f64(0.48),
                        three_pt_radius: Fixed64::from_f64(7.24),
                        three_pt_corner_z: Fixed64::from_f64(6.71),
                    },
                    goal: GoalSpec::none(),
                }
            }
        }
    }
}

impl NetColliderSpec {
    pub const fn none() -> Self {
        Self {
            present: false,
            center_height: Fixed64::ZERO,
            post_height: Fixed64::ZERO,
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
