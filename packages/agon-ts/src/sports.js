// Runtime adapters for the public JS preset shape. Physical values come from the TOML specs.
import { ENVIRONMENT, PHYSICAL_SPECS, RIGID_PLATE } from './sport-specs.generated.js';

export { PHYSICAL_SPECS };

// A linear stature model keeps stride and reach in proportion to body dimensions.
export function athleteStatureScale(athlete, heightM = athlete.reference_height_m) {
  if (!Number.isFinite(heightM) || heightM < 0.5 || heightM > 3) {
    throw new RangeError('Athlete height must be between 0.5 and 3 metres');
  }
  return heightM / athlete.reference_height_m;
}

export const GRAVITY = ENVIRONMENT.gravity_mps2;
export const AIR_DENSITY = ENVIRONMENT.air_density_kg_m3;
export const AIR_VISCOSITY = ENVIRONMENT.air_viscosity_pa_s;
export const FIXED_DT = 1 / ENVIRONMENT.sim_hz;

export const SPORT_TENNIS = PHYSICAL_SPECS.tennis_itf.sport.id;
export const SPORT_PICKLEBALL = PHYSICAL_SPECS.pickleball_usapa_2026.sport.id;
export const SPORT_SOCCER = PHYSICAL_SPECS.soccer_fifa.sport.id;
export const SPORT_FOOTBALL = PHYSICAL_SPECS.football_nfl.sport.id;
export const SPORT_BASKETBALL = PHYSICAL_SPECS.basketball_nba_fiba.sport.id;
export const SPORT_PADEL = PHYSICAL_SPECS.padel_fip.sport.id;

function surfacePreset(surface, referenceRestitution) {
  return {
    id: surface.js_id,
    label: surface.label,
    // Effective COR for the default ball, retained for callers displaying court presets.
    cor: Math.min(1, referenceRestitution * surface.restitution_scale),
    restitutionScale: surface.restitution_scale,
    mu: surface.mu,
    traction: surface.js_traction,
    slideFactor: surface.js_slide_factor,
  };
}

// Separate normal speed from tangential slip so the same curve handles oblique and vertical impacts.
export function groundRestitutionAt(spec, surface, normalSpeed) {
  const curve = spec.bounce;
  let scale = 1;
  if (curve) {
    const first = normalSpeed <= curve.mid_speed_mps;
    const low = first ? curve.reference_speed_mps : curve.mid_speed_mps;
    const high = first ? curve.mid_speed_mps : curve.high_speed_mps;
    const from = first ? 1 : curve.mid_cor_ratio;
    const to = first ? curve.mid_cor_ratio : curve.high_cor_ratio;
    const t = Math.min(1, Math.max(0, (normalSpeed - low) / (high - low)));
    scale = from + (to - from) * t;
  }
  return Math.min(1, Math.max(0, spec.ballRestitution * surface.restitutionScale * scale));
}

function sportPreset(physical, ball) {
  const { sport, arena, net, hoop, goal, js } = physical;
  const ballArea = Math.PI * ball.radius_m * ball.radius_m;
  const halfWidth = js.half_width ?? arena.singles_half_width_z;
  return {
    index: sport.id,
    id: js.id,
    name: js.name,
    tagline: js.tagline,
    ballMass: ball.mass_kg,
    ballRadius: ball.radius_m,
    ballArea,
    ballBroadsideArea: Math.PI * ball.semi_major_m * ball.radius_m,
    ballInertia: ball.inertia_factor,
    ballRestitution: ball.restitution,
    bounce: physical.bounce,
    athlete: physical.athlete,
    cd: ball.drag_cd,
    cdBroadside: ball.drag_cd_broadside,
    clMax: ball.cl_max,
    magnusScale: ball.magnus_cl_scale,
    backspinClScale: ball.backspin_cl_scale ?? 1,
    s0: ball.magnus_spin_floor ?? js.s0,
    spinDecay: ball.spin_decay_rate,
    knuckleSpinThreshold: ball.knuckleball_spin_threshold_rad_s,
    halfWidth,
    containmentX: arena.containment_z,
    containmentY: arena.containment_y,
    containmentZ: arena.containment_x,
    doublesHalfWidth: js.half_width ?? arena.half_width_z,
    halfLength: js.half_length ?? arena.half_length_x,
    serviceLineZ: js.service_line ?? (hoop ? hoop.three_pt_radius : arena.service_line_x),
    hasNet: net?.present ?? false,
    netCenterH: net?.center_height ?? 0,
    netPostH: net?.post_height ?? 0,
    netPostX: js.net_post_half_span ?? net?.post_half_span ?? 0,
    nvzDepth: net?.nvz_depth ?? 0,
    hasGoal: goal ? goal.present && !goal.is_upright_above_crossbar : false,
    goalHalfW: goal?.half_width_z,
    goalH: goal?.crossbar_y,
    goalZ: js.goal_z,
    hasHoop: hoop?.present ?? false,
    hoopY: hoop?.rim_y,
    hoopZ: js.hoop_z,
    rimRadius: hoop?.rim_radius,
    rimTubeR: hoop?.tube_radius,
    boardZ: js.board_z,
    boardHalfW: hoop?.backboard_half_w,
    boardMinY: hoop?.backboard_min_y,
    boardMaxY: hoop?.backboard_max_y,
    isProlate: ball.aero_model === 'FootballProlate',
    hasDragCrisis: ball.aero_model === 'SoccerDragCrisis',
    defaultSurface: physical.surfaces[sport.default_surface].js_id,
  };
}

export const SURFACE_PRESETS = {
  rigid_plate: surfacePreset(RIGID_PLATE, 1),
};
export const SPORT_SPECS = [];
export const SPORT_IDS = [];
export const OFFICIAL_DROP_TESTS = {};

for (const physical of Object.values(PHYSICAL_SPECS)) {
  if (!physical.js) continue;
  const { sport, balls, surfaces, drop_test: test } = physical;
  SPORT_SPECS[sport.id] = sportPreset(physical, balls.default);
  SPORT_IDS[sport.id] = physical.js.id;
  for (const surface of Object.values(surfaces)) {
    if (surface.js_id !== undefined) {
      SURFACE_PRESETS[surface.js_id] = surfacePreset(surface, balls.default.restitution);
    }
  }
  if (test) {
    OFFICIAL_DROP_TESTS[sport.id] = {
      ...test,
      surface: test.surface === 'rigid_plate' ? test.surface : surfaces[test.surface].js_id,
    };
  }
}

const pickleball = PHYSICAL_SPECS.pickleball_usapa_2026;
const indoorPickleball = sportPreset(pickleball, pickleball.balls.indoor);

export function sportPresetForBall(sportIndex, ballVariant) {
  if (sportIndex === SPORT_PICKLEBALL) {
    if (ballVariant === 'indoor') return indoorPickleball;
    if (ballVariant === 'outdoor' || ballVariant == null) return SPORT_SPECS[sportIndex];
  } else if (ballVariant == null) {
    return SPORT_SPECS[sportIndex];
  }
  throw new RangeError('Ball variant is not available for this sport');
}

export function netHeightAt(spec, x) {
  if (!spec.hasNet || spec.netPostX <= 0) return 0;
  const u = Math.min(1.0, Math.abs(x) / spec.netPostX);
  return spec.netCenterH + (spec.netPostH - spec.netCenterH) * u * u;
}
