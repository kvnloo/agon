// SI Physical Constants & Arena Specifications for all 5 sports.
// Shared contract matching crates/sports-kernel/src/sports.rs.

export const GRAVITY = 9.80665;
export const AIR_DENSITY = 1.225;
export const AIR_VISCOSITY = 1.81e-5;
export const FIXED_DT = 1 / 240;

export const SPORT_TENNIS = 0;
export const SPORT_PICKLEBALL = 1;
export const SPORT_SOCCER = 2;
export const SPORT_FOOTBALL = 3;
export const SPORT_BASKETBALL = 4;

export const SPORT_IDS = [
  'tennis',
  'pickleball',
  'soccer',
  'football',
  'basketball',
];

export const SURFACE_PRESETS = {
  melbourne_hard: { id: 'melbourne_hard', label: 'Melbourne Hard', cor: 0.78, mu: 0.58, traction: 24.0, slideFactor: 0.14 },
  tokyo_night:    { id: 'tokyo_night',    label: 'Tokyo Night Hard', cor: 0.77, mu: 0.50, traction: 26.0, slideFactor: 0.10 },
  roland_clay:    { id: 'roland_clay',    label: 'Paris Terracotta Clay', cor: 0.82, mu: 0.78, traction: 14.5, slideFactor: 0.42 },
  wimbledon_grass:{ id: 'wimbledon_grass',label: 'London Grass', cor: 0.72, mu: 0.42, traction: 19.0, slideFactor: 0.24 },
  pb_outdoor:     { id: 'pb_outdoor',     label: 'Outdoor Acrylic', cor: 0.65, mu: 0.45, traction: 24.0, slideFactor: 0.12 },
  soccer_turf:    { id: 'soccer_turf',    label: 'Stadium Pitch', cor: 0.68, mu: 0.52, traction: 20.0, slideFactor: 0.22 },
  football_turf:  { id: 'football_turf',  label: 'Gridiron Turf', cor: 0.64, mu: 0.56, traction: 22.0, slideFactor: 0.18 },
  maple_hardwood: { id: 'maple_hardwood', label: 'Maple Hardwood', cor: 0.81, mu: 0.50, traction: 28.0, slideFactor: 0.08 },
};

export const SPORT_SPECS = [
  // 0: Tennis (ITF)
  {
    index: SPORT_TENNIS,
    id: 'tennis',
    name: 'Tennis (ITF)',
    tagline: 'ITF Grand Slam • 240Hz Magnus + Early-Charge & Dive',
    ballMass: 0.0577,
    ballRadius: 0.0335,
    ballArea: Math.PI * 0.0335 * 0.0335,
    cd: 0.55,
    clMax: 0.42,
    s0: 0.35,
    spinDecay: 0.18,
    halfWidth: 4.115,      // 8.23 m singles width
    doublesHalfWidth: 5.485,
    halfLength: 11.885,    // 23.77 m length
    serviceLineZ: 6.40,
    hasNet: true,
    netCenterH: 0.914,
    netPostH: 1.07,
    netPostX: 5.485,
    nvzDepth: 0,
    hasGoal: false,
    hasHoop: false,
    isProlate: false,
    hasDragCrisis: false,
    defaultSurface: 'melbourne_hard',
  },
  // 1: Pickleball (USAPA 2026)
  {
    index: SPORT_PICKLEBALL,
    id: 'pickleball',
    name: 'Pickleball 2026',
    tagline: 'USAPA 2026 Verified • Kitchen NVZ + Two-Bounce + Perforated Drag',
    ballMass: 0.026,
    ballRadius: 0.037,
    ballArea: Math.PI * 0.037 * 0.037,
    cd: 0.45,
    clMax: 0.18,
    s0: 0.42,
    spinDecay: 0.42,
    halfWidth: 3.048,      // 6.10 m (20 ft)
    doublesHalfWidth: 3.048,
    halfLength: 6.7056,    // 13.41 m (44 ft)
    serviceLineZ: 2.1336,  // 7 ft NVZ
    hasNet: true,
    netCenterH: 0.8636,    // 34 in
    netPostH: 0.9144,      // 36 in
    netPostX: 3.3528,      // 22 ft post span
    nvzDepth: 2.1336,
    hasGoal: false,
    hasHoop: false,
    isProlate: false,
    hasDragCrisis: false,
    defaultSurface: 'pb_outdoor',
  },
  // 2: Soccer (FIFA)
  {
    index: SPORT_SOCCER,
    id: 'soccer',
    name: 'Soccer Free-Kick',
    tagline: 'FIFA Pitch • Reynolds Drag Crisis + Banana Magnus + Knuckleball',
    ballMass: 0.430,
    ballRadius: 0.110,
    ballArea: Math.PI * 0.110 * 0.110,
    cd: 0.47,
    clMax: 0.36,
    s0: 0.30,
    spinDecay: 0.14,
    halfWidth: 18.0,       // focused attacking third half-width for crisp mobile framing
    doublesHalfWidth: 18.0,
    halfLength: 24.0,      // goal line at z = -24.0
    serviceLineZ: 16.5,
    hasNet: false,
    netCenterH: 0,
    netPostH: 0,
    netPostX: 0,
    nvzDepth: 0,
    hasGoal: true,
    goalHalfW: 3.66,       // 7.32 m official FIFA goal width
    goalH: 2.44,           // 2.44 m official FIFA crossbar height
    goalZ: -20.0,
    hasHoop: false,
    isProlate: false,
    hasDragCrisis: true,
    defaultSurface: 'soccer_turf',
  },
  // 3: American Football (NFL)
  {
    index: SPORT_FOOTBALL,
    id: 'football',
    name: 'Football Spiral',
    tagline: 'NFL Gridiron • Prolate Spheroid Gyroscopic Precession + 4-Down Kernel',
    ballMass: 0.415,
    ballRadius: 0.085,     // waist semi-axis b = 85 mm (nose a = 140 mm)
    ballArea: Math.PI * 0.085 * 0.085,
    cd: 0.14,              // nose-aligned spiral drag; blends up to 0.58 on wobble
    clMax: 0.12,
    s0: 0.50,
    spinDecay: 0.08,
    halfWidth: 24.38,      // 53.3 yd field width
    doublesHalfWidth: 24.38,
    halfLength: 45.72,     // 100 yd playing field
    serviceLineZ: 9.144,   // 10 yd first-down chain
    hasNet: false,
    netCenterH: 0,
    netPostH: 0,
    netPostX: 0,
    nvzDepth: 0,
    hasGoal: false,
    hasHoop: false,
    isProlate: true,
    hasDragCrisis: false,
    defaultSurface: 'football_turf',
  },
  // 4: Basketball (NBA / FIBA)
  {
    index: SPORT_BASKETBALL,
    id: 'basketball',
    name: 'Basketball Shootout',
    tagline: 'NBA Hardwood • Swept Rim Torus + Backspin Gear-Effect + 24s Clock',
    ballMass: 0.624,
    ballRadius: 0.1213,
    ballArea: Math.PI * 0.1213 * 0.1213,
    cd: 0.47,
    clMax: 0.22,
    s0: 0.40,
    spinDecay: 0.16,
    halfWidth: 7.62,       // 15.24 m (50 ft)
    doublesHalfWidth: 7.62,
    halfLength: 14.325,    // 28.65 m (94 ft)
    serviceLineZ: 7.24,    // 3-pt arc
    hasNet: false,
    netCenterH: 0,
    netPostH: 0,
    netPostX: 0,
    nvzDepth: 0,
    hasGoal: false,
    hasHoop: true,
    hoopY: 3.048,          // 10 ft regulation hoop
    hoopZ: -12.73,         // 1.575 m inside baseline
    rimRadius: 0.2286,     // 18 in diameter
    rimTubeR: 0.010,
    boardZ: -13.11,
    boardHalfW: 0.915,     // 1.83 m backboard
    boardMinY: 2.90,
    boardMaxY: 3.97,
    isProlate: false,
    hasDragCrisis: false,
    defaultSurface: 'maple_hardwood',
  },
];

export function netHeightAt(spec, x) {
  if (!spec.hasNet || spec.netPostX <= 0) return 0;
  const u = Math.min(1.0, Math.abs(x) / spec.netPostX);
  return spec.netCenterH + (spec.netPostH - spec.netCenterH) * u * u;
}
