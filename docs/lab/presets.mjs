// SPDX-License-Identifier: AGPL-3.0-or-later
/**
 * 8-Sport SI Arena Geometry, Empirical Presets & Pure Simulation Harness
 * for the Agon Zero-Dependency WebAssembly Trajectory Lab (`docs/lab/`).
 *
 * Shared verbatim by both the interactive browser UI (`lab.mjs`) and the
 * automated CI verification suite (`verify_lab.test.mjs`).
 */

import {
  COLLISION_BACKBOARD,
  COLLISION_CROSSBAR,
  COLLISION_GOAL_POST,
  COLLISION_GROUND,
  COLLISION_NET_CORD,
  COLLISION_NET_MESH,
  COLLISION_NET_POST,
  COLLISION_NONE,
  COLLISION_RIM,
  COLLISION_WALL_GLASS,
  COLLISION_WALL_MESH,
  SPORT_BADMINTON_BWF,
  SPORT_BASEBALL_MLB,
  SPORT_BASKETBALL_NBA_FIBA,
  SPORT_FOOTBALL_NFL,
  SPORT_GOLF_USGA,
  SPORT_PADEL_FIP,
  SPORT_PICKLEBALL_2026,
  SPORT_SOCCER_FIFA,
  SPORT_TABLE_TENNIS_ITTF,
  SPORT_TENNIS_ITF,
  SPORT_VOLLEYBALL_FIVB,
  SURFACE_BADMINTON_SYNTHETIC,
  SURFACE_BASEBALL_GRASS_DIRT,
  SURFACE_BASKETBALL_HARDWOOD,
  SURFACE_DEFAULT,
  SURFACE_FOOTBALL_TURF,
  SURFACE_GOLF_FAIRWAY_GREEN,
  SURFACE_PADEL_TURF,
  SURFACE_PICKLEBALL_INDOOR,
  SURFACE_PICKLEBALL_OUTDOOR,
  SURFACE_SOCCER_TURF,
  SURFACE_SOCCER_WET_TURF,
  SURFACE_TABLE_TENNIS_WOOD,
  SURFACE_TENNIS_CLAY,
  SURFACE_TENNIS_GRASS,
  SURFACE_TENNIS_HARD,
  SURFACE_VOLLEYBALL_HARDWOOD,
  decodeObsFlags,
  hashToHex,
} from './agon_wasm.mjs';

export const COLLISION_LABELS = {
  [COLLISION_NONE]: 'None',
  [COLLISION_GROUND]: 'Ground',
  [COLLISION_NET_MESH]: 'Net Mesh',
  [COLLISION_NET_CORD]: 'Net Cord',
  [COLLISION_NET_POST]: 'Net Post',
  [COLLISION_BACKBOARD]: 'Backboard',
  [COLLISION_RIM]: 'Rim Torus',
  [COLLISION_GOAL_POST]: 'Goal Post',
  [COLLISION_CROSSBAR]: 'Crossbar',
  [COLLISION_WALL_GLASS]: 'Tempered Glass',
  [COLLISION_WALL_MESH]: 'Wire Mesh',
};

export const SIM_HZ_OPTIONS = [240, 480, 1000, 2000];

/**
 * Official 8-sport canonical 100,000-step native Rust FNV-1a determinism oracles
 * (identical to `crates/agon/src/bin/agon-bench.rs` and `crates/agon/BENCHMARK.json`).
 */
export const CANONICAL_BENCH_ORACLES = [
  {
    sportId: SPORT_TENNIS_ITF,
    slug: 'tennis_itf',
    name: 'Tennis (ITF)',
    pos: [-10.5, 2.5, 1.0],
    vel: [28.0, 2.2, -1.2],
    omega: [0.0, 0.0, -240.0],
    expectedHash100k: '0x321761abbcf7d082',
  },
  {
    sportId: SPORT_PICKLEBALL_2026,
    slug: 'pickleball_usapa_2026',
    name: 'Pickleball (USAPA 2026)',
    pos: [-5.8, 1.1, 0.5],
    vel: [16.0, 4.5, -0.6],
    omega: [0.0, 0.0, -70.0],
    expectedHash100k: '0x41c1ef0ca67ef164',
  },
  {
    sportId: SPORT_SOCCER_FIFA,
    slug: 'soccer_fifa',
    name: 'Soccer (FIFA)',
    pos: [-22.0, 0.25, -4.0],
    vel: [28.0, 7.5, 3.2],
    omega: [0.0, 32.0, 0.0],
    expectedHash100k: '0xc64bcea383bdac4e',
  },
  {
    sportId: SPORT_FOOTBALL_NFL,
    slug: 'football_nfl',
    name: 'American Football (NFL)',
    pos: [-30.0, 1.8, 0.0],
    vel: [24.0, 14.0, 1.5],
    omega: [45.0, 0.0, 0.0],
    expectedHash100k: '0xd501438eca1b9d44',
  },
  {
    sportId: SPORT_BASKETBALL_NBA_FIBA,
    slug: 'basketball_nba_fiba',
    name: 'Basketball (NBA / FIBA)',
    pos: [4.5, 2.2, 0.2],
    vel: [6.4, 7.2, -0.1],
    omega: [0.0, 0.0, 24.0],
    expectedHash100k: '0xe72a27696098444a',
  },
  {
    sportId: SPORT_PADEL_FIP,
    slug: 'padel_fip',
    name: 'Padel (FIP 2026)',
    pos: [-7.5, 1.4, -1.2],
    vel: [22.0, 2.8, 1.5],
    omega: [0.0, 0.0, -160.0],
    expectedHash100k: '0xc7ff71f9d0826cd3',
  },
  {
    sportId: SPORT_TABLE_TENNIS_ITTF,
    slug: 'table_tennis_ittf',
    name: 'Table Tennis (ITTF 2026)',
    pos: [-1.25, 0.28, 0.1],
    vel: [14.0, 1.8, -0.5],
    omega: [0.0, 0.0, -520.0],
    expectedHash100k: '0x73790a87ee6bdcf1',
  },
  {
    sportId: SPORT_VOLLEYBALL_FIVB,
    slug: 'volleyball_fivb',
    name: 'Volleyball (FIVB 2025–2028)',
    pos: [-8.2, 2.6, 0.4],
    vel: [15.5, 5.2, -0.3],
    omega: [0.0, 1.5, 0.0],
    expectedHash100k: '0x26e4c421d0f4ad41',
  },
  {
    sportId: SPORT_BADMINTON_BWF,
    slug: 'badminton_bwf',
    name: 'Badminton (BWF 2026)',
    pos: [-5.8, 2.6, 0.2],
    vel: [55.0, 28.0, -0.8],
    omega: [35.0, 0.0, 0.0],
    expectedHash100k: '0x5fd4b8324f6fb818',
  },
  {
    sportId: SPORT_BASEBALL_MLB,
    slug: 'baseball_mlb',
    name: 'Baseball (MLB 2026)',
    pos: [-18.44, 1.85, 0.0],
    vel: [42.5, -1.2, 0.4],
    omega: [0.0, 40.0, 240.0],
    expectedHash100k: '0x579e1ae1e9f312ec',
  },
  {
    sportId: SPORT_GOLF_USGA,
    slug: 'golf_usga',
    name: 'Golf (USGA & R&A)',
    pos: [-180.0, 0.05, 0.0],
    vel: [73.3, 14.1, 0.0],
    omega: [0.0, 0.0, 281.3],
    expectedHash100k: '0xda49a63ce11ba189',
  },
];

export const SPORTS = [
  {
    id: SPORT_TENNIS_ITF,
    slug: 'tennis_itf',
    name: 'Tennis',
    ruleset: 'ITF Rules (Hard / Clay / Grass)',
    aeroLabel: 'StandardSphere · 3D Magnus + Coulomb Friction',
    ballMassG: 57.7,
    ballRadiusM: 0.0335,
    surfaces: [
      { id: SURFACE_TENNIS_HARD, label: 'Hard Court (COR 0.75, μ 0.58)', cor: 0.75, mu: 0.58 },
      { id: SURFACE_TENNIS_CLAY, label: 'Red Clay (COR 0.78, μ 0.74)', cor: 0.78, mu: 0.74 },
      { id: SURFACE_TENNIS_GRASS, label: 'Wimbledon Grass (COR 0.68, μ 0.42)', cor: 0.68, mu: 0.42 },
    ],
    arena: {
      halfLengthX: 11.885,
      halfWidthZ: 5.485,
      singlesHalfWidthZ: 4.115,
      serviceLineX: 6.4,
      net: { centerHeight: 0.914, postHeight: 1.07, bottomHeight: 0, postHalfSpan: 6.399 },
    },
    viewBox: {
      side: { xMin: -14, xMax: 15, yMin: -0.3, yMax: 6.5 },
      top: { xMin: -14, xMax: 15, zMin: -7.5, zMax: 7.5 },
    },
    ranges: {
      startX: [-13.5, 6.0, 0.1],
      startY: [0.2, 3.6, 0.05],
      startZ: [-5.2, 5.2, 0.1],
      speed: [5, 72, 0.5],
      elevDeg: [-15, 55, 0.5],
      azimDeg: [-30, 30, 0.5],
      wx: [-200, 200, 5],
      wy: [-250, 250, 5],
      wz: [-400, 400, 5],
      duration: [0.5, 3.5, 0.1],
    },
    presets: [
      {
        id: 'clay_topspin',
        label: 'Clay Heavy Topspin',
        note: '2,670 RPM topspin (-280 rad/s) dips steeply over the 0.914 m net and kicks high off clay.',
        surfaceId: SURFACE_TENNIS_CLAY,
        startX: -11.0,
        startY: 1.4,
        startZ: 0.0,
        speed: 26.15,
        elevDeg: 6.15,
        azimDeg: 0.0,
        wx: 0,
        wy: 0,
        wz: -280,
        duration: 1.9,
        simHz: 240,
        seed: 202,
      },
      {
        id: 'flat_ace',
        label: '150 mph Flat Ace',
        note: '67 m/s serve clearing the 0.914 m net into the deuce service box (x <= 6.40 m) on hard court.',
        surfaceId: SURFACE_TENNIS_HARD,
        startX: -11.8,
        startY: 2.75,
        startZ: 1.2,
        speed: 67.0,
        elevDeg: -6.7,
        azimDeg: -6.5,
        wx: 0,
        wy: 0,
        wz: -45,
        duration: 1.1,
        simHz: 1000,
        seed: 101,
      },
      {
        id: 'grass_slice',
        label: 'Grass Backspin Slice',
        note: '+260 rad/s backspin floats above the zero-spin ghost and skids low on Wimbledon grass.',
        surfaceId: SURFACE_TENNIS_GRASS,
        startX: -11.0,
        startY: 1.4,
        startZ: 0.0,
        speed: 23.0,
        elevDeg: 5.5,
        azimDeg: 0.0,
        wx: 0,
        wy: 0,
        wz: 260,
        duration: 2.0,
        simHz: 240,
        seed: 203,
      },
    ],
  },
  {
    id: SPORT_PICKLEBALL_2026,
    slug: 'pickleball_usapa_2026',
    name: 'Pickleball',
    ruleset: 'USAPA 2026 (7 ft NVZ Kitchen)',
    aeroLabel: 'PerforatedPickleball · 26 g Hole-Drag Decay',
    ballMassG: 26.0,
    ballRadiusM: 0.037,
    surfaces: [
      { id: SURFACE_PICKLEBALL_OUTDOOR, label: 'Outdoor Acrylic (40-hole)', cor: 0.63, mu: 0.45 },
      { id: SURFACE_PICKLEBALL_INDOOR, label: 'Indoor Hardwood (26-hole)', cor: 0.67, mu: 0.38 },
    ],
    arena: {
      halfLengthX: 6.705,
      halfWidthZ: 3.05,
      singlesHalfWidthZ: 3.05,
      serviceLineX: 2.13,
      nvzDepth: 2.13,
      net: { centerHeight: 0.864, postHeight: 0.914, bottomHeight: 0, postHalfSpan: 3.353 },
    },
    viewBox: {
      side: { xMin: -8.0, xMax: 8.5, yMin: -0.2, yMax: 4.5 },
      top: { xMin: -8.0, xMax: 8.5, zMin: -4.2, zMax: 4.2 },
    },
    ranges: {
      startX: [-7.5, 4.0, 0.1],
      startY: [0.2, 2.8, 0.05],
      startZ: [-3.2, 3.2, 0.1],
      speed: [3, 35, 0.5],
      elevDeg: [-10, 60, 0.5],
      azimDeg: [-30, 30, 0.5],
      wx: [-150, 150, 5],
      wy: [-150, 150, 5],
      wz: [-220, 220, 5],
      duration: [0.5, 3.0, 0.1],
    },
    presets: [
      {
        id: 'third_shot_drop',
        label: 'Third-Shot Kitchen Drop',
        note: 'High-drag perforated ball softens over the 0.864 m net and lands inside the 2.13 m NVZ.',
        surfaceId: SURFACE_PICKLEBALL_OUTDOOR,
        startX: -6.5,
        startY: 0.9,
        startZ: 0.4,
        speed: 10.6,
        elevDeg: 29.0,
        azimDeg: -3.0,
        wx: 0,
        wy: 0,
        wz: -50,
        duration: 1.8,
        simHz: 240,
        seed: 301,
      },
      {
        id: 'passing_drive',
        label: 'Topspin Passing Drive',
        note: 'Fast baseline drive with perforated-ball drag deceleration and topspin dip.',
        surfaceId: SURFACE_PICKLEBALL_OUTDOOR,
        startX: -6.4,
        startY: 1.05,
        startZ: -0.8,
        speed: 21.5,
        elevDeg: 6.8,
        azimDeg: 4.5,
        wx: 0,
        wy: 0,
        wz: -115,
        duration: 1.4,
        simHz: 240,
        seed: 302,
      },
      {
        id: 'defensive_lob',
        label: 'Topspin Offensive Lob',
        note: 'Steep lob over kitchen defenders dropping before the 6.705 m baseline.',
        surfaceId: SURFACE_PICKLEBALL_INDOOR,
        startX: -2.4,
        startY: 0.85,
        startZ: 0.0,
        speed: 10.8,
        elevDeg: 48.0,
        azimDeg: 0.0,
        wx: 0,
        wy: 0,
        wz: -75,
        duration: 2.3,
        simHz: 240,
        seed: 303,
      },
    ],
  },
  {
    id: SPORT_SOCCER_FIFA,
    slug: 'soccer_fifa',
    name: 'Soccer',
    ruleset: 'FIFA Laws (105 × 68 m Pitch)',
    aeroLabel: 'SoccerDragCrisis · Re_crit Drop + Vortex Flutter',
    ballMassG: 430.0,
    ballRadiusM: 0.11,
    surfaces: [
      { id: SURFACE_SOCCER_TURF, label: 'Dry Pitch Turf', cor: 0.62, mu: 0.55 },
      { id: SURFACE_SOCCER_WET_TURF, label: 'Wet Pitch Turf (Skid)', cor: 0.60, mu: 0.34 },
    ],
    arena: {
      halfLengthX: 52.5,
      halfWidthZ: 34.0,
      singlesHalfWidthZ: 34.0,
      serviceLineX: 36.0,
      goal: { goalLineX: 52.5, halfWidthZ: 3.66, crossbarY: 2.44, uprightTopY: 2.44, isUprightAbove: false },
    },
    viewBox: {
      side: { xMin: -30, xMax: 56, yMin: -0.5, yMax: 12.0 },
      top: { xMin: -30, xMax: 56, zMin: -18, zMax: 18 },
    },
    ranges: {
      startX: [-45, 40, 0.5],
      startY: [0.12, 3.0, 0.05],
      startZ: [-25, 25, 0.5],
      speed: [8, 42, 0.5],
      elevDeg: [-5, 45, 0.5],
      azimDeg: [-35, 35, 0.5],
      wx: [-60, 60, 2],
      wy: [-80, 80, 2],
      wz: [-80, 80, 2],
      duration: [0.6, 4.0, 0.1],
    },
    presets: [
      {
        id: 'banana_free_kick',
        label: 'Banana Free Kick (Magnus)',
        note: '28 m/s strike with 48 rad/s sidespin bends >2 m around the wall (Goff & Carré regime).',
        surfaceId: SURFACE_SOCCER_TURF,
        startX: -24.0,
        startY: 0.25,
        startZ: 0.0,
        speed: 28.6,
        elevDeg: 11.7,
        azimDeg: 0.0,
        wx: 0,
        wy: 48,
        wz: 0,
        duration: 2.1,
        simHz: 240,
        seed: 303,
      },
      {
        id: 'knuckleball',
        label: 'Drag-Crisis Knuckleball',
        note: 'Near-zero spin (1.5 rad/s) in the supercritical Re band triggers deterministic vortex flutter.',
        surfaceId: SURFACE_SOCCER_TURF,
        startX: -24.0,
        startY: 0.35,
        startZ: 0.0,
        speed: 29.4,
        elevDeg: 9.8,
        azimDeg: 0.0,
        wx: 0,
        wy: 1.5,
        wz: 0,
        duration: 1.9,
        simHz: 240,
        seed: 304,
        ghostMode: 'stabilized',
      },
      {
        id: 'crossbar_strike',
        label: '25 m Driven Top-Corner',
        note: 'Curled dipping strike targeting the 2.44 m × 7.32 m FIFA goalmouth.',
        surfaceId: SURFACE_SOCCER_WET_TURF,
        startX: 25.0,
        startY: 0.25,
        startZ: -3.0,
        speed: 30.0,
        elevDeg: 9.5,
        azimDeg: 5.5,
        wx: 0,
        wy: -34,
        wz: -28,
        duration: 1.8,
        simHz: 240,
        seed: 305,
      },
    ],
  },
  {
    id: SPORT_FOOTBALL_NFL,
    slug: 'football_nfl',
    name: 'Football',
    ruleset: 'NFL Rules (120 yd × 53.3 yd)',
    aeroLabel: 'FootballProlate · Gyroscopic Spiral vs Tumble',
    ballMassG: 415.0,
    ballRadiusM: 0.085,
    surfaces: [
      { id: SURFACE_FOOTBALL_TURF, label: 'FieldTurf Pro (Oblong Bounce)', cor: 0.56, mu: 0.62 },
    ],
    arena: {
      halfLengthX: 54.865,
      halfWidthZ: 24.38,
      singlesHalfWidthZ: 24.38,
      serviceLineX: 45.72,
      endzoneLineX: 45.72,
      goal: { goalLineX: 54.865, halfWidthZ: 2.82, crossbarY: 3.048, uprightTopY: 10.67, isUprightAbove: true },
    },
    viewBox: {
      side: { xMin: -45, xMax: 60, yMin: -0.5, yMax: 24.0 },
      top: { xMin: -45, xMax: 60, zMin: -26, zMax: 26 },
    },
    ranges: {
      startX: [-48, 35, 0.5],
      startY: [0.15, 3.0, 0.05],
      startZ: [-20, 20, 0.5],
      speed: [10, 38, 0.5],
      elevDeg: [0, 65, 0.5],
      azimDeg: [-35, 35, 0.5],
      wx: [-90, 90, 2],
      wy: [-60, 60, 2],
      wz: [-70, 70, 2],
      duration: [1.0, 5.0, 0.1],
    },
    presets: [
      {
        id: 'tight_spiral',
        label: '60-Yard Tight Spiral',
        note: '592 RPM axial spiral (62 rad/s) stabilizes nose-on alignment (Cd 0.14 vs broadside 0.58).',
        surfaceId: SURFACE_FOOTBALL_TURF,
        startX: -35.0,
        startY: 2.0,
        startZ: 0.0,
        speed: 30.0,
        elevDeg: 25.7,
        azimDeg: 0.0,
        wx: 62,
        wy: 0,
        wz: 0,
        duration: 3.3,
        simHz: 240,
        seed: 404,
      },
      {
        id: 'field_goal_55',
        label: '55-Yard Field Goal',
        note: 'End-over-end kick from x = 4.5 m sailing over the 3.048 m NFL crossbar at x = 54.87 m.',
        surfaceId: SURFACE_FOOTBALL_TURF,
        startX: 4.5,
        startY: 0.2,
        startZ: 0.0,
        speed: 28.5,
        elevDeg: 37.5,
        azimDeg: 0.0,
        wx: 0,
        wy: 0,
        wz: 42,
        duration: 3.6,
        simHz: 240,
        seed: 405,
      },
      {
        id: 'hang_time_punt',
        label: '4.0 s Hang-Time Punt',
        note: 'High 48° launch spiral punt showing prolate deceleration and oblong turf rebound.',
        surfaceId: SURFACE_FOOTBALL_TURF,
        startX: -40.0,
        startY: 1.1,
        startZ: 0.0,
        speed: 27.5,
        elevDeg: 48.0,
        azimDeg: 0.0,
        wx: 52,
        wy: 0,
        wz: 0,
        duration: 4.4,
        simHz: 240,
        seed: 406,
      },
    ],
  },
  {
    id: SPORT_BASKETBALL_NBA_FIBA,
    slug: 'basketball_nba_fiba',
    name: 'Basketball',
    ruleset: 'NBA / FIBA (3.048 m Rim + Glass)',
    aeroLabel: 'StandardSphere · Rim Torus Backspin Gear-Effect',
    ballMassG: 624.0,
    ballRadiusM: 0.1213,
    surfaces: [
      { id: SURFACE_BASKETBALL_HARDWOOD, label: 'Maple Hardwood (COR 0.81)', cor: 0.81, mu: 0.50 },
    ],
    arena: {
      halfLengthX: 14.325,
      halfWidthZ: 7.62,
      singlesHalfWidthZ: 7.62,
      serviceLineX: 7.0,
      hoop: {
        hoopX: 12.75,
        rimY: 3.048,
        rimRadius: 0.2286,
        backboardX: 13.106,
        backboardHalfW: 0.915,
        backboardMinY: 2.9,
        backboardMaxY: 3.97,
        threePtRadius: 7.24,
      },
    },
    viewBox: {
      side: { xMin: 2.0, xMax: 15.0, yMin: -0.2, yMax: 6.5 },
      top: { xMin: 2.0, xMax: 15.0, zMin: -8.2, zMax: 8.2 },
    },
    ranges: {
      startX: [-12.0, 12.6, 0.05],
      startY: [0.5, 4.0, 0.05],
      startZ: [-7.0, 7.0, 0.1],
      speed: [2.0, 18.0, 0.1],
      elevDeg: [-65, 72, 0.5],
      azimDeg: [-45, 45, 0.5],
      wx: [-60, 60, 2],
      wy: [-60, 60, 2],
      wz: [-65, 65, 2],
      duration: [0.6, 3.0, 0.1],
    },
    presets: [
      {
        id: 'nba_three_pointer',
        label: 'NBA 3-Point Arc (7.24 m)',
        note: '51° arc with +22 rad/s shooter backspin arriving cleanly through the 3.048 m rim.',
        surfaceId: SURFACE_BASKETBALL_HARDWOOD,
        startX: 5.51,
        startY: 2.25,
        startZ: 0.0,
        speed: 8.95,
        elevDeg: 51.0,
        azimDeg: 0.0,
        wx: 0,
        wy: 0,
        wz: 22,
        duration: 2.4,
        simHz: 240,
        seed: 501,
      },
      {
        id: 'rim_gear_backspin',
        label: 'Rim Backspin Gear-Effect',
        note: 'Direct rim-torus contact (+42 rad/s backspin) softens exit energy vs zero-spin (Okubo & Hubbard).',
        surfaceId: SURFACE_BASKETBALL_HARDWOOD,
        startX: 12.4,
        startY: 3.3,
        startZ: 0.0,
        speed: 4.134,
        elevDeg: -57.85,
        azimDeg: 0.0,
        wx: 0,
        wy: 0,
        wz: 42,
        duration: 1.6,
        simHz: 240,
        seed: 505,
      },
      {
        id: 'free_throw',
        label: 'Soft-Touch Free Throw',
        note: '4.6 m free-throw line arc with 49° entry angle and gentle backspin.',
        surfaceId: SURFACE_BASKETBALL_HARDWOOD,
        startX: 8.15,
        startY: 2.15,
        startZ: 0.0,
        speed: 7.45,
        elevDeg: 51.5,
        azimDeg: 0.0,
        wx: 0,
        wy: 0,
        wz: 24,
        duration: 2.1,
        simHz: 240,
        seed: 502,
      },
    ],
  },
  {
    id: SPORT_PADEL_FIP,
    slug: 'padel_fip',
    name: 'Padel',
    ruleset: 'FIP 2026 (20 × 10 m Glass & Mesh)',
    aeroLabel: 'StandardSphere · Stepped 3 m Glass (0.84) + 4 m Mesh (0.52)',
    ballMassG: 57.5,
    ballRadiusM: 0.0327,
    surfaces: [
      { id: SURFACE_PADEL_TURF, label: 'FIP Mondo Turf (2.54 m -> 1.40 m)', cor: 0.77, mu: 0.56 },
    ],
    arena: {
      halfLengthX: 10.0,
      halfWidthZ: 5.0,
      singlesHalfWidthZ: 5.0,
      serviceLineX: 6.95,
      net: { centerHeight: 0.88, postHeight: 0.92, bottomHeight: 0, postHalfSpan: 5.0 },
      enclosure: {
        backX: 10.0,
        sideZ: 5.0,
        backWallHeight: 4.0,
        backGlassHeight: 3.0,
        sideGlassStartX: 6.0,
        sideGlassStepX: 8.0,
        sideGlassHighH: 3.0,
        sideGlassLowH: 2.0,
        sideMeshHeight: 3.0,
      },
    },
    viewBox: {
      side: { xMin: -11.5, xMax: 13.5, yMin: -0.3, yMax: 6.0 },
      top: { xMin: -11.5, xMax: 13.5, zMin: -6.5, zMax: 6.5 },
    },
    ranges: {
      startX: [-9.6, 8.5, 0.1],
      startY: [0.2, 4.6, 0.05],
      startZ: [-4.6, 4.6, 0.1],
      speed: [4, 38, 0.5],
      elevDeg: [-25, 55, 0.5],
      azimDeg: [-40, 40, 0.5],
      wx: [-150, 150, 5],
      wy: [-200, 200, 5],
      wz: [-260, 260, 5],
      duration: [0.5, 3.0, 0.1],
    },
    presets: [
      {
        id: 'back_glass_boast',
        label: 'Back-Glass Rebound (COR 0.84)',
        note: 'Clears the 0.88 m net, bounces on FIP turf, and rebounds crisply off the 3 m tempered glass.',
        surfaceId: SURFACE_PADEL_TURF,
        startX: -6.5,
        startY: 1.4,
        startZ: -1.0,
        speed: 20.5,
        elevDeg: 8.5,
        azimDeg: 5.0,
        wx: 0,
        wy: 0,
        wz: -140,
        duration: 2.0,
        simHz: 240,
        seed: 601,
      },
      {
        id: 'upper_mesh_damped',
        label: 'Upper Wire-Mesh Hit (COR 0.52)',
        note: 'Impacts the 3–4 m welded wire mesh panel above the glass: sharply damped horizontal rebound.',
        surfaceId: SURFACE_PADEL_TURF,
        startX: 5.5,
        startY: 3.45,
        startZ: 0.0,
        speed: 22.0,
        elevDeg: 2.0,
        azimDeg: 0.0,
        wx: 0,
        wy: 0,
        wz: -40,
        duration: 1.5,
        simHz: 240,
        seed: 602,
      },
      {
        id: 'por4_smash',
        label: '"Por 4" Over-Wall Smash',
        note: 'High smash clears the 4.0 m back wall cleanly (x > 10.0 m) without glass or mesh contact.',
        surfaceId: SURFACE_PADEL_TURF,
        startX: 7.0,
        startY: 4.3,
        startZ: 0.0,
        speed: 18.17,
        elevDeg: 7.9,
        azimDeg: 0.0,
        wx: 0,
        wy: 0,
        wz: -120,
        duration: 1.1,
        simHz: 240,
        seed: 603,
      },
    ],
  },
  {
    id: SPORT_TABLE_TENNIS_ITTF,
    slug: 'table_tennis_ittf',
    name: 'Table Tennis',
    ruleset: 'ITTF 2026 (2.74 × 1.525 m, 2.7 g ABS)',
    aeroLabel: 'StandardSphere · Ultra-High Spin/Mass (>3× Magnus)',
    ballMassG: 2.7,
    ballRadiusM: 0.02,
    surfaces: [
      { id: SURFACE_TABLE_TENNIS_WOOD, label: 'ITTF Championship Table (COR 0.91)', cor: 0.91, mu: 0.25 },
    ],
    arena: {
      halfLengthX: 1.37,
      halfWidthZ: 0.7625,
      singlesHalfWidthZ: 0.7625,
      serviceLineX: 0,
      net: { centerHeight: 0.1525, postHeight: 0.1525, bottomHeight: 0, postHalfSpan: 0.915 },
    },
    viewBox: {
      side: { xMin: -1.7, xMax: 2.2, yMin: -0.08, yMax: 0.95 },
      top: { xMin: -1.7, xMax: 2.2, zMin: -1.05, zMax: 1.05 },
    },
    ranges: {
      startX: [-1.5, 0.8, 0.02],
      startY: [0.04, 0.75, 0.01],
      startZ: [-0.85, 0.85, 0.02],
      speed: [2.0, 28.0, 0.2],
      elevDeg: [-15, 45, 0.5],
      azimDeg: [-30, 30, 0.5],
      wx: [-400, 400, 10],
      wy: [-700, 700, 10],
      wz: [-900, 900, 10],
      duration: [0.25, 1.5, 0.05],
    },
    presets: [
      {
        id: 'topspin_loop',
        label: '6,680 RPM Topspin Loop',
        note: '-700 rad/s topspin dives cleanly onto the far table (x <= 1.37 m) while flat sails long.',
        surfaceId: SURFACE_TABLE_TENNIS_WOOD,
        startX: -1.25,
        startY: 0.22,
        startZ: 0.0,
        speed: 18.04,
        elevDeg: 3.97,
        azimDeg: 0.0,
        wx: 0,
        wy: 0,
        wz: -700,
        duration: 0.65,
        simHz: 240,
        seed: 702,
      },
      {
        id: 'backspin_chop',
        label: 'Heavy Backspin Chop',
        note: '+480 rad/s backspin generates strong upward Magnus lift relative to the zero-spin ghost.',
        surfaceId: SURFACE_TABLE_TENNIS_WOOD,
        startX: -1.25,
        startY: 0.24,
        startZ: 0.0,
        speed: 6.2,
        elevDeg: 6.0,
        azimDeg: 0.0,
        wx: 0,
        wy: 0,
        wz: 480,
        duration: 0.85,
        simHz: 240,
        seed: 703,
      },
      {
        id: 'sidespin_pendulum',
        label: 'Sidespin Pendulum Curve',
        note: '420 rad/s sidespin bends sharply across the 1.525 m ITTF table width.',
        surfaceId: SURFACE_TABLE_TENNIS_WOOD,
        startX: -1.25,
        startY: 0.24,
        startZ: -0.3,
        speed: 9.2,
        elevDeg: 5.5,
        azimDeg: 4.0,
        wx: 0,
        wy: 420,
        wz: -180,
        duration: 0.75,
        simHz: 240,
        seed: 704,
      },
    ],
  },
  {
    id: SPORT_VOLLEYBALL_FIVB,
    slug: 'volleyball_fivb',
    name: 'Volleyball',
    ruleset: 'FIVB 2025–2028 (Suspended 1.43–2.43 m Net)',
    aeroLabel: 'SoccerDragCrisis · Float-Serve Vortex Break + Jump Dive',
    ballMassG: 270.0,
    ballRadiusM: 0.105,
    surfaces: [
      { id: SURFACE_VOLLEYBALL_HARDWOOD, label: 'FIVB Indoor Teraflex / Hardwood', cor: 0.76, mu: 0.48 },
    ],
    arena: {
      halfLengthX: 9.0,
      halfWidthZ: 4.5,
      singlesHalfWidthZ: 4.5,
      serviceLineX: 3.0,
      net: { centerHeight: 2.43, postHeight: 2.43, bottomHeight: 1.43, postHalfSpan: 4.5 },
    },
    viewBox: {
      side: { xMin: -10.5, xMax: 11.0, yMin: -0.3, yMax: 6.2 },
      top: { xMin: -10.5, xMax: 11.0, zMin: -5.8, zMax: 5.8 },
    },
    ranges: {
      startX: [-9.8, 6.0, 0.1],
      startY: [0.4, 4.2, 0.05],
      startZ: [-4.5, 4.5, 0.1],
      speed: [5, 34, 0.5],
      elevDeg: [-25, 55, 0.5],
      azimDeg: [-30, 30, 0.5],
      wx: [-80, 80, 2],
      wy: [-80, 80, 2],
      wz: [-120, 120, 2],
      duration: [0.5, 2.8, 0.1],
    },
    presets: [
      {
        id: 'float_serve',
        label: 'Drag-Crisis Float Serve',
        note: 'Zero-spin 16.4 m/s serve clears the 2.43 m net and breaks laterally via vortex shedding while spin-stabilized wake stays straight.',
        surfaceId: SURFACE_VOLLEYBALL_HARDWOOD,
        startX: -8.8,
        startY: 2.7,
        startZ: 0.0,
        speed: 16.4,
        elevDeg: 15.5,
        azimDeg: 0.0,
        wx: 0,
        wy: 0,
        wz: 0,
        duration: 1.5,
        simHz: 240,
        seed: 801,
        ghostMode: 'stabilized',
      },
      {
        id: 'jump_topspin',
        label: 'Jump Topspin Serve (Dive)',
        note: '25 m/s jump serve with -65 rad/s topspin dives sharply after clearing the 2.43 m tape.',
        surfaceId: SURFACE_VOLLEYBALL_HARDWOOD,
        startX: -8.5,
        startY: 3.2,
        startZ: 0.0,
        speed: 25.04,
        elevDeg: 3.43,
        azimDeg: 0.0,
        wx: 0,
        wy: 0,
        wz: -65,
        duration: 1.1,
        simHz: 240,
        seed: 802,
      },
      {
        id: 'under_net_pass',
        label: 'Open-Under Net Clearance',
        note: 'Ball traveling below y = 1.43 m passes cleanly underneath the suspended FIVB net band.',
        surfaceId: SURFACE_VOLLEYBALL_HARDWOOD,
        startX: -5.0,
        startY: 1.15,
        startZ: 0.0,
        speed: 12.0,
        elevDeg: 1.5,
        azimDeg: 0.0,
        wx: 0,
        wy: 0,
        wz: 0,
        duration: 1.1,
        simHz: 240,
        seed: 803,
      },
    ],
  },
  {
    id: SPORT_BADMINTON_BWF,
    slug: 'badminton_bwf',
    name: 'Badminton',
    ruleset: 'BWF Laws of Badminton (21-pt / 30-pt Cap)',
    aeroLabel: 'BadmintonShuttle · Turnover Drag & Tartaglia Drop (v_T ≈ 6.55 m/s)',
    ballMassG: 5.0,
    ballRadiusM: 0.032,
    surfaces: [
      { id: SURFACE_BADMINTON_SYNTHETIC, label: 'BWF Grade-1 Synthetic Mat (COR 0.28)', cor: 0.28, mu: 0.62 },
    ],
    arena: {
      halfLengthX: 6.7,
      halfWidthZ: 3.05,
      singlesHalfWidthZ: 2.59,
      serviceLineX: 1.98,
      net: { centerHeight: 1.524, postHeight: 1.55, bottomHeight: 0.764, postHalfSpan: 3.05 },
    },
    viewBox: {
      side: { xMin: -7.5, xMax: 7.5, yMin: -0.2, yMax: 7.2 },
      top: { xMin: -7.5, xMax: 7.5, zMin: -4.0, zMax: 4.0 },
    },
    ranges: {
      startX: [-6.7, 4.0, 0.1],
      startY: [0.4, 3.5, 0.05],
      startZ: [-3.0, 3.0, 0.1],
      speed: [10, 95, 1],
      elevDeg: [-25, 65, 1],
      azimDeg: [-30, 30, 0.5],
      wx: [-60, 60, 2],
      wy: [-60, 60, 2],
      wz: [-60, 60, 2],
      duration: [0.4, 3.2, 0.1],
    },
    presets: [
      {
        id: 'tartaglia_clear',
        label: 'Tartaglia High Clear',
        note: '55 m/s @ 40° clear climbs steeply, stalls via extreme exponential drag (L ≈ 4.38 m), and drops nearly vertically near v_T ≈ 6.55 m/s.',
        surfaceId: SURFACE_BADMINTON_SYNTHETIC,
        startX: -6.0,
        startY: 1.5,
        startZ: 0.0,
        speed: 55.0,
        elevDeg: 40.0,
        azimDeg: 0.0,
        wx: 30,
        wy: 0,
        wz: 0,
        duration: 2.6,
        simHz: 240,
        seed: 901,
      },
      {
        id: 'jump_smash',
        label: '80 m/s Jump Smash',
        note: '288 km/h smash clears the 1.524 m BWF net and sheds >65% of its speed before reaching the opponent baseline.',
        surfaceId: SURFACE_BADMINTON_SYNTHETIC,
        startX: -2.0,
        startY: 2.8,
        startZ: 0.0,
        speed: 80.0,
        elevDeg: -6.0,
        azimDeg: 0.0,
        wx: 40,
        wy: 0,
        wz: 0,
        duration: 0.9,
        simHz: 240,
        seed: 902,
      },
      {
        id: 'feathers_turnover',
        label: 'Feathers-First Turnover',
        note: 'Shuttlecock launched misaligned flips nose-first in ~31 ms (Cohen et al. 2015) while paying extra turnover drag vs nose-first ghost.',
        surfaceId: SURFACE_BADMINTON_SYNTHETIC,
        startX: -5.0,
        startY: 2.0,
        startZ: 0.0,
        speed: 46.1,
        elevDeg: 12.5,
        azimDeg: 0.0,
        wx: 0,
        wy: 0,
        wz: 0,
        orientation: [-0.98, 0.2, 0.0],
        ghostMode: 'neutral_ori',
        duration: 1.5,
        simHz: 240,
        seed: 903,
      },
    ],
  },
  {
    id: SPORT_BASEBALL_MLB,
    slug: 'baseball_mlb',
    name: 'Baseball',
    ruleset: 'MLB Official Baseball Rules (108-Seam)',
    aeroLabel: 'BaseballSeamWake · Spin Drag + Statcast Magnus + Seam-Shifted Wake',
    ballMassG: 145.5,
    ballRadiusM: 0.0369,
    surfaces: [
      { id: SURFACE_BASEBALL_GRASS_DIRT, label: 'MLB Natural Grass & Infield Clay', cor: 0.54, mu: 0.56 },
    ],
    arena: {
      halfLengthX: 61.0,
      halfWidthZ: 50.0,
      singlesHalfWidthZ: 50.0,
      serviceLineX: 18.44,
    },
    viewBox: {
      side: { xMin: -20.0, xMax: 138.0, yMin: -0.5, yMax: 38.0 },
      top: { xMin: -20.0, xMax: 138.0, zMin: -30.0, zMax: 30.0 },
    },
    ranges: {
      startX: [-20.0, 20.0, 0.5],
      startY: [0.5, 3.0, 0.05],
      startZ: [-2.0, 2.0, 0.1],
      speed: [25, 55, 0.5],
      elevDeg: [-10, 45, 0.5],
      azimDeg: [-30, 30, 0.5],
      wx: [-200, 200, 5],
      wy: [-300, 300, 5],
      wz: [-300, 300, 5],
      duration: [0.4, 6.0, 0.1],
    },
    presets: [
      {
        id: 'four_seam_fastball',
        label: '95 mph 4-Seam Fastball (IVB)',
        note: '2,400 rpm (251.3 rad/s) backspin generates ~17 in Statcast induced vertical break over 16.76 m vs zero-spin drop.',
        surfaceId: SURFACE_BASEBALL_GRASS_DIRT,
        startX: -16.76,
        startY: 1.85,
        startZ: 0.0,
        speed: 42.48,
        elevDeg: -1.35,
        azimDeg: 0.0,
        wx: 0,
        wy: 0,
        wz: 251.3,
        duration: 0.55,
        simHz: 240,
        seed: 910,
      },
      {
        id: 'ssw_sinker',
        label: 'Seam-Shifted Wake 2-Seam Sinker',
        note: '45° tilted seam pole creates Barton Smith SSW downward separation (~6–8 in extra non-Magnus drop vs identical-spin neutral ghost).',
        surfaceId: SURFACE_BASEBALL_GRASS_DIRT,
        startX: -16.76,
        startY: 1.85,
        startZ: 0.0,
        speed: 42.48,
        elevDeg: -1.35,
        azimDeg: 0.0,
        wx: 0,
        wy: 0,
        wz: 220.0,
        orientation: [0.7071, -0.7071, 0.0],
        ghostMode: 'neutral_ori',
        duration: 0.55,
        simHz: 240,
        seed: 911,
      },
      {
        id: 'statcast_barrel_hr',
        label: '110 mph Statcast Barrel HR',
        note: '49.17 m/s @ 28° with 2,000 rpm backspin clears 122 m (400+ ft) center field via spin-sustained Magnus lift.',
        surfaceId: SURFACE_BASEBALL_GRASS_DIRT,
        startX: 0.0,
        startY: 1.0,
        startZ: 0.0,
        speed: 49.17,
        elevDeg: 28.0,
        azimDeg: 0.0,
        wx: 0,
        wy: 0,
        wz: 209.4,
        duration: 5.8,
        simHz: 240,
        seed: 912,
      },
    ],
  },
  {
    id: SPORT_GOLF_USGA,
    slug: 'golf_usga',
    name: 'Golf',
    ruleset: 'USGA & R&A Rules of Golf (Match & Stroke Play)',
    aeroLabel: 'GolfDimple · Early Re ≈ 6e4 Boundary-Layer Trip + High-Backspin Lift',
    ballMassG: 45.93,
    ballRadiusM: 0.021335,
    surfaces: [
      { id: SURFACE_GOLF_FAIRWAY_GREEN, label: 'USGA Mowed Fairway / Bentgrass Green', cor: 0.62, mu: 0.58 },
    ],
    arena: {
      halfLengthX: 200.0,
      halfWidthZ: 30.0,
      singlesHalfWidthZ: 30.0,
      serviceLineX: 100.0,
    },
    viewBox: {
      side: { xMin: -190.0, xMax: 120.0, yMin: -1.0, yMax: 48.0 },
      top: { xMin: -190.0, xMax: 120.0, zMin: -36.0, zMax: 36.0 },
    },
    ranges: {
      startX: [-190.0, 0.0, 5.0],
      startY: [0.05, 1.0, 0.05],
      startZ: [-20.0, 20.0, 1.0],
      speed: [20, 88, 0.5],
      elevDeg: [4, 45, 0.5],
      azimDeg: [-20, 20, 0.5],
      wx: [-150, 150, 5],
      wy: [-200, 200, 5],
      wz: [0, 1000, 10],
      duration: [2.0, 8.0, 0.2],
    },
    presets: [
      {
        id: 'pga_driver',
        label: 'PGA Tour Driver (167 mph)',
        note: '74.7 m/s @ 10.9°, 2,686 rpm: dimple drag crisis (C_D → 0.225) + concave-up backspin lift carry ~251 m (275 yd) vs zero-spin ghost.',
        surfaceId: SURFACE_GOLF_FAIRWAY_GREEN,
        startX: -180.0,
        startY: 0.05,
        startZ: 0.0,
        speed: 74.7,
        elevDeg: 10.9,
        azimDeg: 0.0,
        wx: 0,
        wy: 0,
        wz: 281.3,
        duration: 7.2,
        simHz: 240,
        seed: 920,
      },
      {
        id: 'seven_iron',
        label: 'PGA Tour 7-Iron (7,100 rpm)',
        note: '53.6 m/s @ 16.3°, 7,097 rpm: climbs >25 m and lands steeply (>45°) at ~157 m (172 yd) to hold tournament greens.',
        surfaceId: SURFACE_GOLF_FAIRWAY_GREEN,
        startX: -180.0,
        startY: 0.05,
        startZ: 0.0,
        speed: 53.6,
        elevDeg: 16.3,
        azimDeg: 0.0,
        wx: 0,
        wy: 0,
        wz: 743.2,
        duration: 6.4,
        simHz: 240,
        seed: 921,
      },
      {
        id: 'power_draw',
        label: 'Shaped Power Draw (Tilted Axis)',
        note: '72 m/s drive with tilted spin axis (ω_y = 65 rad/s, ω_z = 260 rad/s) bends right-to-left around dogleg fairways.',
        surfaceId: SURFACE_GOLF_FAIRWAY_GREEN,
        startX: -180.0,
        startY: 0.05,
        startZ: 0.0,
        speed: 72.0,
        elevDeg: 11.5,
        azimDeg: 4.0,
        wx: 0,
        wy: 65.0,
        wz: 260.0,
        duration: 7.0,
        simHz: 240,
        seed: 922,
      },
    ],
  },
];

export function getSportMeta(sportId) {
  return SPORTS.find((s) => s.id === sportId) || SPORTS[0];
}

/** Convert UI launch sliders (`speed`, `elevDeg`, `azimDeg`) into Cartesian `[vx, vy, vz]` (m/s). */
export function launchVelocityFromAngles(speed, elevDeg, azimDeg) {
  const elev = (elevDeg * Math.PI) / 180;
  const azim = (azimDeg * Math.PI) / 180;
  const horiz = speed * Math.cos(elev);
  return [horiz * Math.cos(azim), speed * Math.sin(elev), horiz * Math.sin(azim)];
}

/**
 * Run a deterministic trajectory through the live `agon_wasm.wasm` SIMD128 kernel,
 * plus a paired aerodynamic comparison ghost (zero-spin by default, or spin-stabilized
 * wake `[0, 0, -15]` when the primary shot is a near-zero-spin float/knuckleball).
 */
export function simulateTrajectory(wasm, params) {
  const sportId = params.sportId ?? SPORT_TENNIS_ITF;
  const surfaceId = params.surfaceId ?? SURFACE_DEFAULT;
  const simHz = Math.max(60, Math.min(20000, Math.round(params.simHz ?? 240)));
  const duration = Math.max(0.1, Math.min(8.5, Number(params.duration ?? 1.8)));
  const seed = BigInt(params.seed ?? 42);
  const totalSteps = Math.max(1, Math.round(duration * simHz));
  const dt = 1 / simHz;

  const launchPos = [Number(params.startX), Number(params.startY), Number(params.startZ)];
  const launchVel = launchVelocityFromAngles(
    Number(params.speed),
    Number(params.elevDeg),
    Number(params.azimDeg),
  );
  const launchOmega = [Number(params.wx), Number(params.wy), Number(params.wz)];
  const launchOrientation = Array.isArray(params.orientation) && params.orientation.length === 3
    ? params.orientation.map(Number)
    : null;

  const spinMag = Math.hypot(launchOmega[0], launchOmega[1], launchOmega[2]);
  const isNeutralOriGhost = params.ghostMode === 'neutral_ori' && launchOrientation !== null;
  const isStabilizedGhost = !isNeutralOriGhost && (params.ghostMode === 'stabilized' || spinMag < 2.0);
  const ghostOmega = isNeutralOriGhost ? launchOmega : isStabilizedGhost ? [0, 0, -15] : [0, 0, 0];
  const ghostLabel = isNeutralOriGhost
    ? 'Neutral-Orientation Ghost (ori ∥ v)'
    : isStabilizedGhost
      ? 'Spin-Stabilized Wake (0, 0, -15 rad/s)'
      : 'Zero-Spin Ghost (ω = 0)';

  const runSingle = (omegaVec, oriVec, collectFull) => {
    const world = wasm.createWorld({ sportId, surfaceId, seed, simHz, athletesPerTeam: 1 });
    world.launchBall(launchPos, launchVel, omegaVec);
    if (oriVec) {
      world.setOrientation(oriVec);
    }
    const points = [];
    const events = [];
    const posBuf = new Float64Array(3);
    const velBuf = new Float64Array(3);
    const omegaBuf = new Float64Array(3);

    let apexY = launchPos[1];
    let apexX = launchPos[0];
    let apexT = 0;
    let firstBounce = null;
    let firstCollisionTick = totalSteps;
    let bounceCount = 0;
    let netClearanceY = null;
    let prevX = launchPos[0];
    let prevY = launchPos[1];
    const collisionCounts = {};

    points.push({
      tick: 0,
      t: 0,
      x: launchPos[0],
      y: launchPos[1],
      z: launchPos[2],
      vx: launchVel[0],
      vy: launchVel[1],
      vz: launchVel[2],
      speed: Math.hypot(launchVel[0], launchVel[1], launchVel[2]),
      wx: omegaVec[0],
      wy: omegaVec[1],
      wz: omegaVec[2],
      collision: COLLISION_NONE,
    });

    const t0 = typeof performance !== 'undefined' ? performance.now() : Date.now();
    // Sample decimation keeps canvas rendering crisp even at 2,000 Hz while recording every event tick.
    const stride = totalSteps > 720 ? Math.ceil(totalSteps / 720) : 1;

    for (let step = 1; step <= totalSteps; step++) {
      world.step(1);
      world.readBallPosInto(posBuf);
      world.readBallVelInto(velBuf);
      const flags = decodeObsFlags(world.readObsFlags());
      const x = posBuf[0];
      const y = posBuf[1];
      const z = posBuf[2];
      const vx = velBuf[0];
      const vy = velBuf[1];
      const vz = velBuf[2];
      const t = step * dt;

      if (y > apexY) {
        apexY = y;
        apexX = x;
        apexT = t;
      }

      if (netClearanceY === null && ((prevX < 0 && x >= 0) || (prevX > 0 && x <= 0))) {
        const frac = x !== prevX ? (0 - prevX) / (x - prevX) : 0;
        netClearanceY = prevY + frac * (y - prevY);
      }

      const hasEvent = flags.collision !== COLLISION_NONE || flags.bouncedGround;
      if (hasEvent && step < firstCollisionTick) {
        firstCollisionTick = step;
      }
      if (flags.collision !== COLLISION_NONE) {
        const label = COLLISION_LABELS[flags.collision] || `Collision(${flags.collision})`;
        collisionCounts[label] = (collisionCounts[label] || 0) + 1;
        if (collectFull) {
          events.push({
            tick: step,
            t,
            x,
            y,
            z,
            collision: flags.collision,
            label,
            inBounds: flags.bounceInBounds,
          });
        }
      }
      if (flags.bouncedGround) {
        bounceCount++;
        if (!firstBounce) {
          firstBounce = { tick: step, t, x, y, z, inBounds: flags.bounceInBounds };
        }
      }

      if (hasEvent || step % stride === 0 || step === totalSteps) {
        if (collectFull) {
          world.readBallOmegaInto(omegaBuf);
        }
        points.push({
          tick: step,
          t,
          x,
          y,
          z,
          vx,
          vy,
          vz,
          speed: Math.hypot(vx, vy, vz),
          wx: collectFull ? omegaBuf[0] : 0,
          wy: collectFull ? omegaBuf[1] : 0,
          wz: collectFull ? omegaBuf[2] : 0,
          collision: flags.collision,
        });
      }

      prevX = x;
      prevY = y;
    }

    const elapsedMs = (typeof performance !== 'undefined' ? performance.now() : Date.now()) - t0;
    const finalHash = world.stateHash();
    const finalHashHex = hashToHex(finalHash);
    const finalPosQ32 = world.readBallPosQ32();
    const finalVelQ32 = world.readBallVelQ32();
    const hermiteMid = world.evalContinuous(0.5);
    world.free();

    return {
      points,
      events,
      collisionCounts,
      apex: { x: apexX, y: apexY, t: apexT },
      firstBounce,
      firstCollisionTick,
      bounceCount,
      netClearanceY,
      finalHash,
      finalHashHex,
      finalPosQ32,
      finalVelQ32,
      hermiteMid,
      elapsedMs,
      totalSteps,
    };
  };

  const primary = runSingle(launchOmega, launchOrientation, true);
  const ghost = runSingle(ghostOmega, null, false);

  // Measure maximum airborne vertical & lateral aerodynamic separation strictly before
  // either trajectory experiences its first collision (ground/net/wall/rim), matching exact ticks.
  const freeFlightCutoff = Math.max(
    1,
    Math.min(primary.firstCollisionTick, ghost.firstCollisionTick) - 1,
  );
  let maxDeltaY = 0;
  let signedDeltaY = 0;
  let maxDeltaZ = 0;
  let signedDeltaZ = 0;
  let gi = 0;
  for (let pi = 0; pi < primary.points.length; pi++) {
    const p = primary.points[pi];
    if (p.tick > freeFlightCutoff) break;
    while (gi + 1 < ghost.points.length && ghost.points[gi].tick < p.tick) {
      gi++;
    }
    const g = ghost.points[gi];
    if (!g || g.tick !== p.tick) continue;
    const dy = p.y - g.y;
    const dz = p.z - g.z;
    if (Math.abs(dy) > maxDeltaY) {
      maxDeltaY = Math.abs(dy);
      signedDeltaY = dy;
    }
    if (Math.abs(dz) > maxDeltaZ) {
      maxDeltaZ = Math.abs(dz);
      signedDeltaZ = dz;
    }
  }

  return {
    params: { ...params, sportId, surfaceId, simHz, duration, seed: Number(seed) },
    launchPos,
    launchVel,
    launchOmega,
    ghostOmega,
    ghostLabel,
    primary,
    ghost,
    aeroDelta: {
      signedDeltaY,
      maxDeltaY,
      signedDeltaZ,
      maxDeltaZ,
    },
  };
}

/**
 * Execute one canonical 100,000-step `agon-bench` determinism oracle inside `agon_wasm.wasm`
 * and compare its 64-bit FNV-1a state hash against the compiled native Rust reference hash.
 */
export function runCanonicalOracleSport(wasm, oracleEntry, steps = 100_000) {
  const world = wasm.createWorld({
    sportId: oracleEntry.sportId,
    surfaceId: SURFACE_DEFAULT,
    seed: 0x0a60_2026n,
    simHz: 240,
    athletesPerTeam: 1,
  });
  world.launchBall(oracleEntry.pos, oracleEntry.vel, oracleEntry.omega);
  world.setInput(0, 0.45, -0.25, 0, 0, 0, false, false, false);
  world.setInput(1, -0.35, 0.0, 0, 0, 0, false, false, false);

  const t0 = typeof performance !== 'undefined' ? performance.now() : Date.now();
  let remaining = steps;
  while (remaining > 0) {
    const chunk = remaining >= 600 ? 600 : remaining;
    world.step(chunk);
    remaining -= chunk;
    if (chunk === 600) {
      world.launchBall(oracleEntry.pos, oracleEntry.vel, oracleEntry.omega);
    }
  }
  const elapsedMs = Math.max(0.001, (typeof performance !== 'undefined' ? performance.now() : Date.now()) - t0);
  const hashHex = world.stateHashHex();
  world.free();

  return {
    sportId: oracleEntry.sportId,
    slug: oracleEntry.slug,
    name: oracleEntry.name,
    steps,
    elapsedMs,
    nsPerStep: (elapsedMs * 1e6) / steps,
    stepsPerSec: steps / (elapsedMs / 1000),
    hashHex,
    expectedHash100k: oracleEntry.expectedHash100k,
    matched: steps === 100_000 ? hashHex === oracleEntry.expectedHash100k : true,
  };
}
