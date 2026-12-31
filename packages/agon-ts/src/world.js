// Zero-Allocation 240 Hz Deterministic Multi-Sport WorldKernel.
// Zero-GC Hot-loop contract:
//   - ZERO `new`, ZERO object/array literals, ZERO closures, ZERO template literals inside step().
//   - Every scratch vector, observation event, and ball-trail point lives in preallocated typed arrays.
//   - Analytic swept CCD (TOI t in [0, 1]) prevents tunneling through ground, parabolic net, rim torus,
//     backboard, and soccer goalposts even at 70+ m/s serve speeds.

import { RACKET_PRESETS } from './equipment.js';
import {
  AIR_DENSITY,
  AIR_VISCOSITY,
  athleteStatureScale,
  FIXED_DT,
  GRAVITY,
  SPORT_BASKETBALL,
  SPORT_FOOTBALL,
  SPORT_PADEL,
  SPORT_PICKLEBALL,
  SPORT_SOCCER,
  sportPresetForBall,
  SPORT_TENNIS,
  SURFACE_PRESETS,
  groundRestitutionAt,
} from './sports.js';

// Observation codes written into preallocated ring buffer (zero GC!)
export const OBS_NONE = 0;
export const OBS_BOUNCE = 1;
export const OBS_NET_STOP = 2;
export const OBS_NET_CORD = 3;
export const OBS_NET_POST = 4;
export const OBS_STROKE = 5;
export const OBS_SWEET_SPOT = 6;
export const OBS_DIVE = 7;
export const OBS_RIM_HIT = 8;
export const OBS_BACKBOARD = 9;
export const OBS_SWISH = 10;
export const OBS_GOAL = 11;
export const OBS_CROSSBAR = 12;
export const OBS_TOUCHDOWN = 13;
export const OBS_OUT_OF_BOUNDS = 14;
export const OBS_DOUBLE_BOUNCE = 15;
export const OBS_RACKET_STRIKE = 16;
export const OBS_LEFT_ARENA = 17;
export const OBS_RACKET_GROUND = 18;

// Stroke types for racquet & multi-sport triggers
export const STROKE_TOPSPIN = 0;
export const STROKE_FLAT = 1;
export const STROKE_SLICE = 2;
export const STROKE_LOB = 3;

// Ball state indices in Float64Array(16)
export const B_X = 0;
export const B_Y = 1;
export const B_Z = 2;
export const B_VX = 3;
export const B_VY = 4;
export const B_VZ = 5;
export const B_WX = 6;   // topspin(+) / backspin(-) around X
export const B_WY = 7;   // sidespin around Y
export const B_WZ = 8;   // spiral / rifle spin around Z
export const B_NX = 9;   // prolate nose unit dir X
export const B_NY = 10;  // prolate nose unit dir Y
export const B_NZ = 11;  // prolate nose unit dir Z
export const B_PREV_X = 12;
export const B_PREV_Y = 13;
export const B_PREV_Z = 14;
export const B_ACTIVE = 15;

// Athlete state stride (16 floats per athlete, 2 athletes: 0 = player near +Z, 1 = AI far -Z)
export const A_STRIDE = 16;
export const A_X = 0;
export const A_Z = 1;
export const A_VX = 2;
export const A_VZ = 3;
export const A_FACING = 4;
export const A_CHARGE = 5;      // 0..1 early press charge
export const A_CHARGING = 6;    // 0 or 1
export const A_STROKE_TYPE = 7; // 0..3
export const A_SWING_T = 8;     // >0 swing animation timer
export const A_DIVE_T = 9;      // >0 dive recovery timer
export const A_DIVE_DX = 10;
export const A_DIVE_DZ = 11;
export const A_PREV_X = 12;
export const A_PREV_Z = 13;
export const A_SWING_SIDE = 14; // +1 forehand, -1 backhand
export const A_HIT_COOLDOWN = 15;

// Player input buffer stride (8 floats)
export const IN_MX = 0;
export const IN_MZ = 1;
export const IN_CHARGE_HOLD = 2;
export const IN_STROKE_TYPE = 3;
export const IN_RELEASE_PULSE = 4;
export const IN_AIM_X = 5;

const TRAIL_CAP = 72;
const OBS_CAP = 64;

export class SportWorldKernel {
  /**
   * @param {number} [sportIndex]
   * @param {string | null} [surfaceId]
   * @param {'outdoor' | 'indoor' | null} [ballVariant] Pickleball equipment selection
   */
  constructor(sportIndex = SPORT_TENNIS, surfaceId = null, ballVariant = null) {
    // Equipped historical racket physics (zero-alloc scalars copied on setRacket)
    this.racketId = 'babolat_aeropro_pure_aero';
    this.racketPowerMult = 1.05;
    this.racketSpinMult = 1.15;
    this.racketSweetHalfW = 0.110;
    this.racketManeuver = 0.93;

    // Preallocated contiguous state buffers
    this.ball = new Float64Array(16);
    this.athletes = new Float64Array(A_STRIDE * 2);
    this.input = new Float64Array(8);

    // RK4 scratch buffers (32 floats, zero alloc)
    this._s = new Float64Array(36);

    // Ball trail circular buffer: [x, y, z, spinMag] * TRAIL_CAP
    this.trail = new Float32Array(TRAIL_CAP * 4);
    this.trailHead = 0;
    this.trailCount = 0;
    this.trailCap = TRAIL_CAP;

    // Observation event ring: [code, x, y, z, value]
    this.obsCode = new Int32Array(OBS_CAP);
    this.obsData = new Float64Array(OBS_CAP * 4);
    this.obsCount = 0;

    // Scalar simulation state
    this.tick = 0;
    this.simTime = 0;
    this.hitStopTimer = 0;
    this.cameraShake = 0;
    this.netRipple = 0;
    this.netRippleX = 0;
    this.lastHitter = 0; // 0 = player, 1 = opponent
    this.bounceCountSinceHit = 0;
    this.rallyHits = 0;
    this.rallyActive = 0;
    this.servingSide = 0;
    this.lastShotSweetSpot = 0;
    this.lastShotSpeedMps = 0;
    this.ballLeftArena = false;
    this.ballHoopEnteredTop = 0;
    this.pointResolved = 0;
    this.pointWinner = -1; // 0 = player, 1 = opponent
    this.rngState = 0x9e3779b9;
    this.aiReactionBias = 0;
    this.shotSeed = 1;
    this.externalOpponentAi = false;

    // Predicted landing spot (diegetic court bounce ring)
    this.predLandX = 0;
    this.predLandZ = 0;
    this.predLandValid = 0;
    this.predLandTime = 0;

    this.adaptiveReceiverMask = 0;
    this.statureScale = new Float64Array(2);
    this.resetArena(sportIndex, surfaceId, ballVariant);
  }

  setSurface(surfaceId) {
    const s = SURFACE_PRESETS[surfaceId];
    if (s) this.surface = s;
  }

  /** @param {'outdoor' | 'indoor'} ballVariant Pickleball equipment selection */
  setBallVariant(ballVariant) {
    this.spec = sportPresetForBall(this.sportIndex, ballVariant);
  }

  /** Set the height in metres of the player (0) or opponent (1). Arena resets restore nominal stature. */
  setAthleteHeight(who, heightM) {
    if (who !== 0 && who !== 1) throw new RangeError('Unknown athlete');
    this.statureScale[who] = athleteStatureScale(this.spec.athlete, heightM);
  }

  /** Configure the two players represented by this singles world. */
  setAdaptivePlayers(players = []) {
    this.adaptiveReceiverMask = Number(players.includes('T0_P1'))
      | (Number(players.includes('T1_P1')) << 1);
  }

  /** @param {string} racketId */
  setRacket(racketId) {
    const r = RACKET_PRESETS[racketId];
    if (!r) return;
    this.racketId = r.id;
    this.racketPowerMult = r.powerMult;
    this.racketSpinMult = r.spinMult;
    this.racketSweetHalfW = r.sweetSpotHalfWidth;
    this.racketManeuver = r.maneuverability;
  }

  /**
   * @param {number} [sportIndex]
   * @param {string | null} [surfaceId]
   * @param {'outdoor' | 'indoor' | null} [ballVariant]
   */
  resetArena(sportIndex = this.sportIndex, surfaceId = null, ballVariant = null) {
    const defaultVariant = sportIndex === SPORT_PICKLEBALL && surfaceId === 'pb_indoor' ? 'indoor' : null;
    const spec = sportPresetForBall(sportIndex, ballVariant ?? defaultVariant);
    this.sportIndex = sportIndex;
    this.spec = spec;
    this.surface = SURFACE_PRESETS[surfaceId || spec.defaultSurface];
    // Equipped historical racket physics (zero-alloc scalars copied on setRacket)
    this.racketId = 'babolat_aeropro_pure_aero';
    this.racketPowerMult = 1.05;
    this.racketSpinMult = 1.15;
    this.racketSweetHalfW = 0.110;
    this.racketManeuver = 0.93;

    this.ball.fill(0);
    this.athletes.fill(0);
    this.statureScale.fill(1);
    this.trail.fill(0);
    this.trailHead = 0;
    this.trailCount = 0;
    this.obsCount = 0;
    this.hitStopTimer = 0;
    this.cameraShake = 0;
    this.netRipple = 0;
    this.bounceCountSinceHit = 0;
    this.rallyHits = 0;
    this.rallyActive = 1;
    this.pointResolved = 0;
    this.pointWinner = -1;
    this.ballHoopEnteredTop = 0;
    this.lastShotSweetSpot = 0;
    this.lastShotSpeedMps = 0;
    this.predLandValid = 0;

    const a = this.athletes;
    if (sportIndex === SPORT_PADEL) {
      a[A_Z] = this.spec.halfLength - 1.0;
      a[A_STRIDE + A_Z] = -a[A_Z];
      this.launchBall(0, 2.0, -a[A_Z], 0, 2.8, 14, 0, 0, 0);
    } else if (sportIndex === SPORT_TENNIS) {
      // Player at near baseline (+Z), AI opponent at far baseline (-Z)
      a[A_X] = 0.4;
      a[A_Z] = 10.6;
      a[A_PREV_X] = 0.4;
      a[A_PREV_Z] = 10.6;
      a[A_FACING] = Math.PI;

      a[A_STRIDE + A_X] = -0.5;
      a[A_STRIDE + A_Z] = -10.8;
      a[A_STRIDE + A_PREV_X] = -0.5;
      a[A_STRIDE + A_PREV_Z] = -10.8;
      a[A_STRIDE + A_FACING] = 0;

      // Launch live opening feed toward player so rally is immediately alive!
      this.launchBall(0.0, 2.15, -10.2, 0.9, 2.8, 17.5, 95.0, 12.0, 0.0);
      this.lastHitter = 1;
    } else if (sportIndex === SPORT_PICKLEBALL) {
      a[A_X] = 0.3;
      a[A_Z] = 6.2;
      a[A_PREV_X] = 0.3;
      a[A_PREV_Z] = 6.2;
      a[A_FACING] = Math.PI;

      a[A_STRIDE + A_X] = -0.3;
      a[A_STRIDE + A_Z] = -6.2;
      a[A_STRIDE + A_PREV_X] = -0.3;
      a[A_STRIDE + A_PREV_Z] = -6.2;
      a[A_STRIDE + A_FACING] = 0;

      this.launchBall(0.0, 1.35, -5.9, 0.6, 3.3, 10.8, 45.0, 6.0, 0.0);
      this.lastHitter = 1;
    } else if (sportIndex === SPORT_SOCCER) {
      // Free-kick setup 20m from FIFA goal mouth at z = -20.0
      a[A_X] = 1.1;
      a[A_Z] = 2.4;
      a[A_PREV_X] = 1.1;
      a[A_PREV_Z] = 2.4;
      a[A_FACING] = Math.PI;

      // Goalkeeper on goal line
      a[A_STRIDE + A_X] = -1.2;
      a[A_STRIDE + A_Z] = -19.2;
      a[A_STRIDE + A_PREV_X] = -1.2;
      a[A_STRIDE + A_PREV_Z] = -19.2;
      a[A_STRIDE + A_FACING] = 0;

      this.launchBall(0.0, 0.11, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
      this.ball[B_ACTIVE] = 1;
      this.lastHitter = 0;
    } else if (sportIndex === SPORT_FOOTBALL) {
      // Quarterback at +12m throwing downfield toward receiver at -24m
      a[A_X] = 0.0;
      a[A_Z] = 12.0;
      a[A_PREV_X] = 0.0;
      a[A_PREV_Z] = 12.0;
      a[A_FACING] = Math.PI;

      a[A_STRIDE + A_X] = 5.0;
      a[A_STRIDE + A_Z] = -16.0;
      a[A_STRIDE + A_PREV_X] = 5.0;
      a[A_STRIDE + A_PREV_Z] = -16.0;
      a[A_STRIDE + A_FACING] = 0;

      this.launchBall(0.35, 1.85, 11.6, 0.0, 0.0, 0.0, 0.0, 0.0, 52.0);
      this.ball[B_NX] = 0;
      this.ball[B_NY] = 0.4;
      this.ball[B_NZ] = -0.9165;
      this.lastHitter = 0;
    } else if (sportIndex === SPORT_BASKETBALL) {
      // Shooter at top of 3pt arc (z = -12.73 + 7.24 = -5.49) facing hoop at z = -12.73
      a[A_X] = 0.0;
      a[A_Z] = -5.3;
      a[A_PREV_X] = 0.0;
      a[A_PREV_Z] = -5.3;
      a[A_FACING] = Math.PI;

      a[A_STRIDE + A_X] = 1.6;
      a[A_STRIDE + A_Z] = -8.4;
      a[A_STRIDE + A_PREV_X] = 1.6;
      a[A_STRIDE + A_PREV_Z] = -8.4;
      a[A_STRIDE + A_FACING] = 0;

      this.launchBall(0.0, 2.25, -5.5, 0.0, 0.0, 0.0, -18.0, 0.0, 0.0);
      this.lastHitter = 0;
    }

    this._updatePredictedLanding();
  }

  launchBall(x, y, z, vx, vy, vz, wx, wy, wz) {
    const spec = this.spec;
    if (!(Math.abs(x) <= spec.containmentX && Math.abs(z) <= spec.containmentZ
        && y >= 0 && y <= spec.containmentY)) {
      throw new RangeError('Ball launch position is outside the arena');
    }
    const b = this.ball;
    b[B_X] = x;
    b[B_Y] = y;
    b[B_Z] = z;
    b[B_PREV_X] = x;
    b[B_PREV_Y] = y;
    b[B_PREV_Z] = z;
    b[B_VX] = vx;
    b[B_VY] = vy;
    b[B_VZ] = vz;
    b[B_WX] = wx;
    b[B_WY] = wy;
    b[B_WZ] = wz;
    const spd = Math.sqrt(vx * vx + vy * vy + vz * vz);
    if (spd > 1e-4) {
      b[B_NX] = vx / spd;
      b[B_NY] = vy / spd;
      b[B_NZ] = vz / spd;
    } else {
      b[B_NX] = 0;
      b[B_NY] = 0;
      b[B_NZ] = -1;
    }
    b[B_ACTIVE] = 1;
    this.bounceCountSinceHit = 0;
    this.ballLeftArena = false;
    this.ballHoopEnteredTop = 0;
    this.shotSeed = (this.shotSeed + 1) | 0;
    this.lastShotSpeedMps = spd;
    this.trailHead = 0;
    this.trailCount = 0;
    this._updatePredictedLanding();
  }

  setInput(mx, mz, chargeHold, strokeType, releasePulse, aimX) {
    const inp = this.input;
    inp[IN_MX] = mx;
    inp[IN_MZ] = mz;
    inp[IN_CHARGE_HOLD] = chargeHold ? 1 : 0;
    inp[IN_STROKE_TYPE] = strokeType | 0;
    if (releasePulse) inp[IN_RELEASE_PULSE] = 1;
    inp[IN_AIM_X] = aimX;
  }

  drainObservations() {
    const n = this.obsCount;
    this.obsCount = 0;
    return n;
  }

  _emitObs(code, x, y, z, val) {
    if (this.obsCount >= OBS_CAP) return;
    const idx = this.obsCount;
    this.obsCode[idx] = code;
    const base = idx * 4;
    this.obsData[base] = x;
    this.obsData[base + 1] = y;
    this.obsData[base + 2] = z;
    this.obsData[base + 3] = val;
    this.obsCount = idx + 1;
  }

  // Deterministic Xorshift32 (zero allocation)
  _nextRand01() {
    let x = this.rngState | 0;
    x ^= x << 13;
    x ^= x >>> 17;
    x ^= x << 5;
    this.rngState = x;
    return ((x >>> 0) & 0x7fffffff) / 0x80000000;
  }

  // Compute aerodynamic + gravity acceleration into this._s[outOff..outOff+2]
  _computeAccel(vx, vy, vz, wx, wy, wz, nx, ny, nz, outOff) {
    const spec = this.spec;
    const s = this._s;
    const speedSq = vx * vx + vy * vy + vz * vz;
    const speed = Math.sqrt(speedSq);
    let ax = 0;
    let ay = -GRAVITY;
    let az = 0;

    if (speed > 1e-5) {
      let cd = spec.cd;
      let area = spec.ballArea;

      // Soccer Reynolds Drag Crisis (smooth transition around Re = 1.8e5)
      if (spec.hasDragCrisis) {
        const re = (AIR_DENSITY * speed * (spec.ballRadius * 2.0)) / AIR_VISCOSITY;
        const t = 1.0 / (1.0 + Math.exp((re - 180000.0) / 18000.0));
        cd = spec.cdBroadside + (spec.cd - spec.cdBroadside) * t;
      }

      // American Football Prolate Spheroid orientation-dependent drag
      if (spec.isProlate) {
        const invSpd = 1.0 / speed;
        const dot = Math.max(-1.0, Math.min(1.0, (nx * vx + ny * vy + nz * vz) * invSpd));
        const sin2 = 1.0 - dot * dot;
        cd = spec.cd + (spec.cdBroadside - spec.cd) * sin2;
        area = spec.ballArea * (dot * dot) + spec.ballBroadsideArea * sin2;
      }

      // Quadratic aerodynamic drag
      const dragMag = (0.5 * AIR_DENSITY * cd * area * speed) / spec.ballMass;
      ax -= dragMag * vx;
      ay -= dragMag * vy;
      az -= dragMag * vz;

      // 3D Magnus lift force: F_M = 0.5 * rho * C_L * A * v^2 * normalize(w x v)
      const cx = wy * vz - wz * vy;
      const cy = wz * vx - wx * vz;
      const cz = wx * vy - wy * vx;
      const cMag = Math.sqrt(cx * cx + cy * cy + cz * cz);
      if (cMag > 1e-6) {
        const wMag = Math.sqrt(wx * wx + wy * wy + wz * wz);
        const spinRatio = (spec.ballRadius * wMag) / speed;
        const upwardShare = spec.backspinClScale < 1 && cy > 0
          ? Math.min(1, cy / (wMag * speed))
          : 0;
        const liftScale = 1 - (1 - spec.backspinClScale) * upwardShare;
        const cl = (spec.clMax * spec.magnusScale * liftScale * spinRatio) / (spinRatio + spec.s0);
        // Pickleball's sphere model also accounts for the spin axis projection.
        const crossScale = spec.index === SPORT_PICKLEBALL ? wMag * speed : cMag;
        const magnusFactor = (0.5 * AIR_DENSITY * cl * area * speedSq) / (spec.ballMass * crossScale);
        ax += cx * magnusFactor;
        ay += cy * magnusFactor;
        az += cz * magnusFactor;
      }

      // Soccer deterministic knuckleball vortex flutter when spin < 12 rad/s & speed > 16 m/s
      if (spec.hasDragCrisis) {
        const wMag = Math.sqrt(wx * wx + wy * wy + wz * wz);
        if (wMag < spec.knuckleSpinThreshold && speed > 16.0) {
          const flutterGain = (1.0 - wMag / spec.knuckleSpinThreshold) * 6.8;
          const phase = this.simTime * 11.5 + this.shotSeed * 1.618;
          const lat = Math.sin(phase) * 0.65 + Math.cos(phase * 1.73) * 0.35;
          const invH = 1.0 / Math.max(1e-4, Math.sqrt(vx * vx + vz * vz));
          // Perpendicular horizontal vector (-vz, vx)
          ax += (-vz * invH) * lat * flutterGain;
          az += (vx * invH) * lat * flutterGain;
        }
      }
    }

    s[outOff] = ax;
    s[outOff + 1] = ay;
    s[outOff + 2] = az;
  }

  // Pure zero-allocation 240 Hz fixed step
  step(dt = FIXED_DT) {
    this.tick = (this.tick + 1) | 0;
    this.simTime += dt;

    // Decay camera shake & net ripple smoothly even during hit-stop
    if (this.cameraShake > 0) {
      this.cameraShake = Math.max(0, this.cameraShake - dt * 5.2);
    }
    if (this.netRipple > 0) {
      this.netRipple = Math.max(0, this.netRipple - dt * 3.8);
    }

    // Competitive-shooter / arcade-crisp hit-stop freeze frame (65ms impact punch)
    if (this.hitStopTimer > 0) {
      this.hitStopTimer = Math.max(0, this.hitStopTimer - dt);
      return;
    }

    // 1. Update player & AI athletes
    this._stepAthletes(dt);

    // 2. Integrate ball via RK4 with swept CCD
    const b = this.ball;
    if (b[B_ACTIVE] > 0.5) {
      this._stepBallRK4(dt);
    }

    // 3. Record trail point every 2 ticks (120 Hz smooth ribbon)
    if ((this.tick & 1) === 0 && b[B_ACTIVE] > 0.5) {
      const idx = this.trailHead * 4;
      const wMag = Math.sqrt(b[B_WX] * b[B_WX] + b[B_WY] * b[B_WY] + b[B_WZ] * b[B_WZ]);
      this.trail[idx] = b[B_X];
      this.trail[idx + 1] = b[B_Y];
      this.trail[idx + 2] = b[B_Z];
      this.trail[idx + 3] = wMag;
      this.trailHead = (this.trailHead + 1) % TRAIL_CAP;
      if (this.trailCount < TRAIL_CAP) this.trailCount++;
    }
  }

  _stepBallRK4(dt) {
    const b = this.ball;
    const s = this._s;
    const spec = this.spec;

    const x0 = b[B_X];
    const y0 = b[B_Y];
    const z0 = b[B_Z];
    const vx0 = b[B_VX];
    const vy0 = b[B_VY];
    const vz0 = b[B_VZ];
    const wx = b[B_WX];
    const wy = b[B_WY];
    const wz = b[B_WZ];
    const nx = b[B_NX];
    const ny = b[B_NY];
    const nz = b[B_NZ];

    b[B_PREV_X] = x0;
    b[B_PREV_Y] = y0;
    b[B_PREV_Z] = z0;

    // Stationary rest optimization (soccer/football/basketball pre-launch)
    const speedSq = vx0 * vx0 + vy0 * vy0 + vz0 * vz0;
    if (y0 <= spec.ballRadius + 1e-4 && speedSq < 1e-4) {
      b[B_Y] = spec.ballRadius;
      b[B_VX] = 0;
      b[B_VY] = 0;
      b[B_VZ] = 0;
      return;
    }

    const halfDt = dt * 0.5;

    // k1
    this._computeAccel(vx0, vy0, vz0, wx, wy, wz, nx, ny, nz, 0);
    const k1vx = s[0];
    const k1vy = s[1];
    const k1vz = s[2];

    // k2
    const vx1 = vx0 + k1vx * halfDt;
    const vy1 = vy0 + k1vy * halfDt;
    const vz1 = vz0 + k1vz * halfDt;
    this._computeAccel(vx1, vy1, vz1, wx, wy, wz, nx, ny, nz, 3);
    const k2vx = s[3];
    const k2vy = s[4];
    const k2vz = s[5];

    // k3
    const vx2 = vx0 + k2vx * halfDt;
    const vy2 = vy0 + k2vy * halfDt;
    const vz2 = vz0 + k2vz * halfDt;
    this._computeAccel(vx2, vy2, vz2, wx, wy, wz, nx, ny, nz, 6);
    const k3vx = s[6];
    const k3vy = s[7];
    const k3vz = s[8];

    // k4
    const vx3 = vx0 + k3vx * dt;
    const vy3 = vy0 + k3vy * dt;
    const vz3 = vz0 + k3vz * dt;
    this._computeAccel(vx3, vy3, vz3, wx, wy, wz, nx, ny, nz, 9);
    const k4vx = s[9];
    const k4vy = s[10];
    const k4vz = s[11];

    const x1 = x0 + (dt / 6.0) * (vx0 + 2.0 * vx1 + 2.0 * vx2 + vx3);
    const y1 = y0 + (dt / 6.0) * (vy0 + 2.0 * vy1 + 2.0 * vy2 + vy3);
    const z1 = z0 + (dt / 6.0) * (vz0 + 2.0 * vz1 + 2.0 * vz2 + vz3);
    const vxn = vx0 + (dt / 6.0) * (k1vx + 2.0 * k2vx + 2.0 * k3vx + k4vx);
    const vyn = vy0 + (dt / 6.0) * (k1vy + 2.0 * k2vy + 2.0 * k3vy + k4vy);
    const vzn = vz0 + (dt / 6.0) * (k1vz + 2.0 * k2vz + 2.0 * k3vz + k4vz);

    b[B_X] = x1;
    b[B_Y] = y1;
    b[B_Z] = z1;
    b[B_VX] = vxn;
    b[B_VY] = vyn;
    b[B_VZ] = vzn;

    // Spin decay
    const decay = Math.exp(-spec.spinDecay * dt);
    b[B_WX] = wx * decay;
    b[B_WY] = wy * decay;
    b[B_WZ] = wz * decay;

    // Prolate spheroid gyroscopic spiral precession tracking flight velocity tangent
    if (spec.isProlate) {
      const spd = Math.sqrt(vxn * vxn + vyn * vyn + vzn * vzn);
      if (spd > 1.0) {
        const spiralSpin = Math.abs(b[B_WZ]);
        const alignRate = Math.min(1.0, (0.35 + spiralSpin * 0.09) * dt);
        const tx = vxn / spd;
        const ty = vyn / spd;
        const tz = vzn / spd;
        let nnx = nx + (tx - nx) * alignRate;
        let nny = ny + (ty - ny) * alignRate;
        let nnz = nz + (tz - nz) * alignRate;
        const nLen = Math.sqrt(nnx * nnx + nny * nny + nnz * nnz) || 1.0;
        b[B_NX] = nnx / nLen;
        b[B_NY] = nny / nLen;
        b[B_NZ] = nnz / nLen;
      }
    }

    // Swept CCD collisions (order: Net / Goal / Hoop -> Ground)
    if (spec.hasNet) {
      this._resolveNetCCD(x0, y0, z0, x1, y1, z1);
    }
    if (spec.hasGoal) {
      this._resolveSoccerGoalCCD(x0, y0, z0, x1, y1, z1);
    }
    if (spec.hasHoop) {
      this._resolveBasketballHoopCCD(x0, y0, z0, x1, y1, z1);
    }
    this._resolveGroundCCD(x0, y0, z0, dt);
    if (!this.ballLeftArena && (Math.abs(b[B_X]) > spec.containmentX
        || Math.abs(b[B_Z]) > spec.containmentZ || b[B_Y] > spec.containmentY)) {
      this.ballLeftArena = true;
      this._emitObs(OBS_LEFT_ARENA, b[B_X], b[B_Y], b[B_Z], 0);
    }
  }

  _resolveNetCCD(x0, y0, z0, x1, y1, z1) {
    // Crossing z = 0 plane?
    if ((z0 > 0 && z1 <= 0) || (z0 < 0 && z1 >= 0)) {
      const denom = z0 - z1;
      if (Math.abs(denom) < 1e-9) return;
      const t = z0 / denom;
      if (t < 0 || t > 1) return;

      const hx = x0 + (x1 - x0) * t;
      const hy = y0 + (y1 - y0) * t;
      const spec = this.spec;
      const b = this.ball;
      const r = spec.ballRadius;

      // Check net posts explicitly (separates legal Around-The-Post from net-post fault)
      const postDist = Math.abs(Math.abs(hx) - spec.netPostX);
      if (postDist <= r + 0.055 && hy <= spec.netPostH + r) {
        b[B_X] = hx;
        b[B_Y] = hy;
        b[B_Z] = z0 > 0 ? r : -r;
        b[B_VX] = -b[B_VX] * 0.45 + (hx >= 0 ? 1.5 : -1.5);
        b[B_VZ] = -b[B_VZ] * 0.45;
        this.netRipple = 1.0;
        this.netRippleX = hx;
        this._emitObs(OBS_NET_POST, hx, hy, 0, Math.abs(b[B_VZ]));
        return;
      }

      if (Math.abs(hx) <= spec.netPostX) {
        const u = Math.min(1.0, Math.abs(hx) / spec.netPostX);
        const netH = spec.netCenterH + (spec.netPostH - spec.netCenterH) * u * u;
        if (hy - r < netH) {
          this.netRipple = 1.0;
          this.netRippleX = hx;
          if (hy >= netH - 0.055) {
            // Net cord tape clip! Pop upward and damp forward speed
            b[B_Y] = netH + r + 0.01;
            b[B_VZ] = b[B_VZ] * 0.56;
            b[B_VY] = Math.abs(b[B_VY]) * 0.35 + 2.4;
            b[B_WX] = b[B_WX] * 0.4;
            this._emitObs(OBS_NET_CORD, hx, netH, 0, Math.abs(b[B_VZ]));
          } else {
            // Solid net stop: absorb into braided mesh
            b[B_X] = hx;
            b[B_Y] = hy;
            b[B_Z] = z0 > 0 ? r + 0.02 : -(r + 0.02);
            b[B_VX] = b[B_VX] * 0.2;
            b[B_VY] = b[B_VY] * 0.2;
            b[B_VZ] = -b[B_VZ] * 0.14;
            this._emitObs(OBS_NET_STOP, hx, hy, 0, Math.abs(b[B_VZ]));
          }
          this._updatePredictedLanding();
        }
      }
    }
  }

  _resolveSoccerGoalCCD(x0, y0, z0, x1, y1, z1) {
    const spec = this.spec;
    const b = this.ball;
    const gz = spec.goalZ;
    const r = spec.ballRadius;

    if (z0 >= gz && z1 < gz) {
      const t = (z0 - gz) / Math.max(1e-9, z0 - z1);
      const hx = x0 + (x1 - x0) * t;
      const hy = y0 + (y1 - y0) * t;

      // Post or crossbar check (post radius 0.06 m)
      const hitLeftPost = Math.abs(hx + spec.goalHalfW) < r + 0.06 && hy < spec.goalH + r + 0.06;
      const hitRightPost = Math.abs(hx - spec.goalHalfW) < r + 0.06 && hy < spec.goalH + r + 0.06;
      const hitCrossbar = Math.abs(hx) <= spec.goalHalfW + r + 0.06 && Math.abs(hy - spec.goalH) < r + 0.06;

      if (hitLeftPost || hitRightPost || hitCrossbar) {
        b[B_Z] = gz + r + 0.02;
        b[B_VZ] = Math.abs(b[B_VZ]) * 0.72;
        b[B_VY] = hitCrossbar ? Math.abs(b[B_VY]) * 0.5 + 2.8 : b[B_VY] * 0.75;
        b[B_VX] = b[B_VX] * 0.8 + (hitLeftPost ? 2.5 : hitRightPost ? -2.5 : 0);
        this.cameraShake = 0.55;
        this._emitObs(OBS_CROSSBAR, hx, hy, gz, Math.abs(b[B_VZ]));
      } else if (Math.abs(hx) < spec.goalHalfW - r && hy < spec.goalH - r && this.pointResolved === 0) {
        this.pointResolved = 1;
        this.pointWinner = 0;
        this.cameraShake = 0.7;
        this._emitObs(OBS_GOAL, hx, hy, gz, Math.sqrt(b[B_VX] * b[B_VX] + b[B_VZ] * b[B_VZ]));
      }
    }
    // Back of goal net damper
    if (b[B_Z] < gz - 2.2 && Math.abs(b[B_X]) < spec.goalHalfW + 0.3 && b[B_Y] < spec.goalH + 0.2) {
      b[B_Z] = gz - 2.2;
      b[B_VZ] = Math.abs(b[B_VZ]) * 0.12;
      b[B_VX] *= 0.35;
      b[B_VY] *= 0.35;
    }
  }

  _resolveBasketballHoopCCD(x0, y0, z0, x1, y1, z1) {
    const spec = this.spec;
    const b = this.ball;
    const r = spec.ballRadius;

    // 1. Tempered Glass Backboard swept plane collision at z = boardZ
    if (z0 >= spec.boardZ + r && z1 < spec.boardZ + r) {
      const t = (z0 - (spec.boardZ + r)) / Math.max(1e-9, z0 - z1);
      const hx = x0 + (x1 - x0) * t;
      const hy = y0 + (y1 - y0) * t;
      if (Math.abs(hx) <= spec.boardHalfW && hy >= spec.boardMinY && hy <= spec.boardMaxY) {
        b[B_Z] = spec.boardZ + r + 0.002;
        b[B_VZ] = Math.abs(b[B_VZ]) * 0.78;
        b[B_VY] = b[B_VY] * 0.86 + b[B_WX] * r * 0.14;
        b[B_VX] = b[B_VX] * 0.88;
        b[B_WX] *= 0.65;
        this._emitObs(OBS_BACKBOARD, hx, hy, spec.boardZ, Math.abs(b[B_VZ]));
      }
    }

    // 2. Swept Rim Torus Collision (steel ring at y = hoopY, z = hoopZ, radius R = rimRadius)
    const dx = b[B_X];
    const dz = b[B_Z] - spec.hoopZ;
    const radXZ = Math.sqrt(dx * dx + dz * dz);
    const dy = b[B_Y] - spec.hoopY;

    // Track clean entry from above the hoop cylinder
    if (y0 >= spec.hoopY && b[B_Y] < spec.hoopY && radXZ < spec.rimRadius - r * 0.25 && b[B_VY] < 0) {
      if (this.pointResolved === 0) {
        this.pointResolved = 1;
        this.pointWinner = 0;
        b[B_VX] *= 0.45;
        b[B_VZ] *= 0.45;
        this.cameraShake = 0.45;
        this._emitObs(OBS_SWISH, b[B_X], spec.hoopY, b[B_Z], Math.abs(b[B_VY]));
      }
      return;
    }

    // Closest point on rim ring circle
    if (radXZ > 1e-4) {
      const ringX = (dx / radXZ) * spec.rimRadius;
      const ringZ = spec.hoopZ + (dz / radXZ) * spec.rimRadius;
      const rx = b[B_X] - ringX;
      const ry = dy;
      const rz = b[B_Z] - ringZ;
      const dist = Math.sqrt(rx * rx + ry * ry + rz * rz);
      const minDist = r + spec.rimTubeR;
      if (dist < minDist && dist > 1e-6) {
        const nx = rx / dist;
        const ny = ry / dist;
        const nz = rz / dist;
        // Push out of steel tube
        b[B_X] = ringX + nx * (minDist + 0.001);
        b[B_Y] = spec.hoopY + ny * (minDist + 0.001);
        b[B_Z] = ringZ + nz * (minDist + 0.001);

        const vn = b[B_VX] * nx + b[B_VY] * ny + b[B_VZ] * nz;
        if (vn < 0) {
          const corRim = 0.76;
          b[B_VX] -= (1 + corRim) * vn * nx;
          b[B_VY] -= (1 + corRim) * vn * ny;
          b[B_VZ] -= (1 + corRim) * vn * nz;
          // Backspin "Shooter's Bounce" gear-effect pulls softly toward cylinder center
          if (b[B_WX] > 4.0) {
            const gear = Math.min(1.8, Math.abs(b[B_WX]) * r * 0.35);
            b[B_VX] -= (dx / radXZ) * gear * 0.4;
            b[B_VZ] -= (dz / radXZ) * gear * 0.4;
            b[B_VY] += gear * 0.25;
            b[B_WX] *= 0.55;
          }
          this.cameraShake = 0.25;
          this._emitObs(OBS_RIM_HIT, ringX, spec.hoopY, ringZ, Math.abs(vn));
        }
      }
    }
  }

  _resolveGroundCCD(x0, y0, z0, dt) {
    const b = this.ball;
    const spec = this.spec;
    const r = spec.ballRadius;

    if (b[B_Y] <= r && b[B_VY] < 0) {
      // Analytic TOI fraction
      const denom = y0 - b[B_Y];
      const t = denom > 1e-9 ? Math.max(0, Math.min(1, (y0 - r) / denom)) : 0;
      const hx = x0 + (b[B_X] - x0) * t;
      const hz = z0 + (b[B_Z] - z0) * t;

      const vnIn = Math.abs(b[B_VY]);
      const cor = groundRestitutionAt(spec, this.surface, vnIn);
      const mu = this.surface.mu;

      // Pre-bounce total kinetic energy (translational + hollow/solid sphere rotational)
      const Icoeff = spec.ballInertia;
      const eBefore =
        0.5 * (b[B_VX] * b[B_VX] + b[B_VY] * b[B_VY] + b[B_VZ] * b[B_VZ]) +
        0.5 * Icoeff * r * r * (b[B_WX] * b[B_WX] + b[B_WY] * b[B_WY] + b[B_WZ] * b[B_WZ]);

      // 1. Normal rebound strictly damped by COR
      let vyOut = vnIn * cor;
      if (vyOut < 0.38) vyOut = 0;

      // 2. Tangential contact slip & Coulomb-clamped spin friction
      // Contact velocity of ball bottom relative to floor: v_slip = v_t + w x (0, -r, 0)
      // w x (0, -r, 0) = (wz * r, 0, -wx * r)
      const slipX = b[B_VX] + b[B_WZ] * r;
      const slipZ = b[B_VZ] - b[B_WX] * r;
      const slipMag = Math.sqrt(slipX * slipX + slipZ * slipZ);

      let vxOut = b[B_VX];
      let vzOut = b[B_VZ];
      let wxOut = b[B_WX];
      let wzOut = b[B_WZ];

      if (slipMag > 1e-5) {
        const maxImpulse = mu * (1.0 + cor) * vnIn;
        const gripImpulse = (slipMag / (1.0 + 1.0 / Icoeff)) * (1 + (spec.bounce?.tangential_cor ?? 0));
        const j = Math.min(maxImpulse, gripImpulse);
        const dirX = slipX / slipMag;
        const dirZ = slipZ / slipMag;

        vxOut -= j * dirX;
        vzOut -= j * dirZ;
        // Torque reaction updates spin cleanly
        wxOut += (j * dirZ) / (Icoeff * r);
        wzOut -= (j * dirX) / (Icoeff * r);
      }

      // Prolate American football chaotic oblong bounce perturbation (energy-clamped!)
      if (spec.isProlate && vnIn > 1.2) {
        const tilt = b[B_NY];
        const kick = Math.sin(this.simTime * 19.0 + tilt * 6.0) * 0.25 * vnIn;
        vxOut += kick * 0.7;
        vzOut += kick * 0.5;
      }

      // Passive Energy-Conservation Clamp (Layer 3 invariant: E_after <= E_before strictly!)
      const wyOut = b[B_WY] * 0.78;
      const eAfter =
        0.5 * (vxOut * vxOut + vyOut * vyOut + vzOut * vzOut) +
        0.5 * Icoeff * r * r * (wxOut * wxOut + wyOut * wyOut + wzOut * wzOut);
      if (eAfter > eBefore && eAfter > 1e-9) {
        const scale = Math.sqrt(eBefore / eAfter);
        vxOut *= scale;
        vyOut *= scale;
        vzOut *= scale;
        wxOut *= scale;
        wzOut *= scale;
      }

      b[B_X] = hx + vxOut * (1 - t) * dt;
      b[B_Y] = r + vyOut * (1 - t) * dt;
      b[B_Z] = hz + vzOut * (1 - t) * dt;
      b[B_VX] = vxOut;
      b[B_VY] = vyOut;
      b[B_VZ] = vzOut;
      b[B_WX] = wxOut;
      b[B_WY] = wyOut;
      b[B_WZ] = wzOut;

      if (vnIn > 0.5) {
        this.bounceCountSinceHit++;
        this._emitObs(OBS_BOUNCE, hx, r, hz, vnIn);

        // Court line / double-bounce adjudication for racquet sports
        if (spec.hasNet) {
          const inWidth = Math.abs(hx) <= spec.halfWidth + r;
          const inLength = Math.abs(hz) <= spec.halfLength + r;
          const onExpectedSide = this.lastHitter === 0 ? hz < 0 : hz > 0;
          const receiverCanTakeTwo = spec.index === SPORT_PICKLEBALL
            && (this.adaptiveReceiverMask & (1 << (1 - this.lastHitter))) !== 0;

          if (this.bounceCountSinceHit === 1 && (!inWidth || !inLength || !onExpectedSide)) {
            if (this.pointResolved === 0) {
              this.pointResolved = 1;
              this.pointWinner = this.lastHitter === 0 ? 1 : 0;
              this._emitObs(OBS_OUT_OF_BOUNDS, hx, r, hz, this.lastHitter);
            }
          } else if (this.bounceCountSinceHit >= (receiverCanTakeTwo ? 3 : 2) && this.pointResolved === 0) {
            this.pointResolved = 1;
            this.pointWinner = this.lastHitter;
            // Racket rule profiles adjudicate from the ordinary ground observation.
            if (!receiverCanTakeTwo) this._emitObs(OBS_DOUBLE_BOUNCE, hx, r, hz, this.lastHitter);
          }
        } else if (spec.index === SPORT_FOOTBALL && hz < -36.57 && Math.abs(hx) < spec.halfWidth && this.pointResolved === 0) {
          this.pointResolved = 1;
          this.pointWinner = 0;
          this._emitObs(OBS_TOUCHDOWN, hx, r, hz, 6);
        }

        this._updatePredictedLanding();
      } else if (spec.index === SPORT_TENNIS || spec.index === SPORT_PICKLEBALL) {
        this._emitObs(OBS_RACKET_GROUND, hx, r, hz, vnIn);
      }
    }
  }

  _stepAthletes(dt) {
    const a = this.athletes;
    const inp = this.input;
    const spec = this.spec;
    const b = this.ball;

    // --- Athlete 0: Human Player (near +Z) ---
    a[A_PREV_X] = a[A_X];
    a[A_PREV_Z] = a[A_Z];
    if (a[A_SWING_T] > 0) a[A_SWING_T] = Math.max(0, a[A_SWING_T] - dt);
    if (a[A_HIT_COOLDOWN] > 0) a[A_HIT_COOLDOWN] = Math.max(0, a[A_HIT_COOLDOWN] - dt);

    const isRacquet = spec.hasNet;
    const limits = spec.athlete;
    const playerScale = this.statureScale[0];
    const opponentScale = this.statureScale[1];
    const maxSpeed = limits.run_speed_mps * playerScale;
    const contactHeight = limits.reference_height_m + limits.overhead_extension_m + limits.jump_height_m;
    const traction = this.surface.traction;

    if (a[A_DIVE_T] > 0) {
      // Committed dive lunge deceleration & ground recovery
      a[A_DIVE_T] = Math.max(0, a[A_DIVE_T] - dt);
      const drag = Math.exp(-5.5 * dt);
      a[A_VX] *= drag;
      a[A_VZ] *= drag;
    } else {
      const mx = inp[IN_MX];
      const mz = inp[IN_MZ];
      const mLen = Math.sqrt(mx * mx + mz * mz);
      const nx = mLen > 1e-4 ? mx / Math.max(1.0, mLen) : 0;
      const nz = mLen > 1e-4 ? mz / Math.max(1.0, mLen) : 0;

      // Movement commitment during early charge (0.65x speed while coiled)
      const chargeScale = a[A_CHARGING] > 0.5 ? 0.65 : 1.0;
      const tvx = nx * maxSpeed * chargeScale;
      const tvz = nz * maxSpeed * chargeScale;

      const accelRate = mLen > 0.05 ? traction * 1.15 : traction;
      const dvx = tvx - a[A_VX];
      const dvz = tvz - a[A_VZ];
      const dvLen = Math.sqrt(dvx * dvx + dvz * dvz);
      const maxDv = accelRate * dt;
      if (dvLen > maxDv) {
        a[A_VX] += (dvx / dvLen) * maxDv;
        a[A_VZ] += (dvz / dvLen) * maxDv;
      } else {
        a[A_VX] = tvx;
        a[A_VZ] = tvz;
      }
    }

    a[A_X] += a[A_VX] * dt;
    a[A_Z] += a[A_VZ] * dt;

    // Keep player inside playable stadium bounds
    const maxX = spec.doublesHalfWidth + limits.runoff_m;
    const minZ = isRacquet ? 0.55 : -spec.halfLength;
    const maxZ = spec.halfLength + limits.runoff_m;
    if (a[A_X] < -maxX) a[A_X] = -maxX;
    if (a[A_X] > maxX) a[A_X] = maxX;
    if (a[A_Z] < minZ) a[A_Z] = minZ;
    if (a[A_Z] > maxZ) a[A_Z] = maxZ;

    // Early-Press Charge Timing window
    if (inp[IN_CHARGE_HOLD] > 0.5 && a[A_DIVE_T] <= 0) {
      a[A_CHARGING] = 1;
      a[A_STROKE_TYPE] = inp[IN_STROKE_TYPE];
      a[A_CHARGE] = Math.min(1.0, a[A_CHARGE] + dt / limits.charge_time_s);
    }

    // Attempt Player Strike (on release pulse OR when ball enters contact zone while charging!)
    const dxB = b[B_X] - a[A_X];
    const dzB = b[B_Z] - a[A_Z];
    const distXZ = Math.sqrt(dxB * dxB + dzB * dzB);
    const releaseNow = inp[IN_RELEASE_PULSE] > 0.5;
    if (releaseNow) inp[IN_RELEASE_PULSE] = 0;

    if (isRacquet) {
      const ballApproachingPlayer = b[B_VZ] > -1.0 && b[B_Z] > 0.3 && b[B_Y] <= contactHeight * playerScale;
      const canHitNow = a[A_HIT_COOLDOWN] <= 0 && a[A_DIVE_T] <= 0 && this.pointResolved === 0;
      const reach = limits.reach_m * playerScale;
      const diveReach = limits.dive_time_s > 0 ? limits.dive_reach_m * playerScale : reach;
      const autoContactWhileCharged = a[A_CHARGING] > 0.5 && a[A_CHARGE] >= 0.16 && distXZ <= reach && ballApproachingPlayer;
      const manualStrike = releaseNow && distXZ <= diveReach && ballApproachingPlayer;

      if (canHitNow && (autoContactWhileCharged || manualStrike)) {
        const isDive = distXZ > reach;
        this._executeRacquetStroke(0, a[A_STROKE_TYPE] | 0, a[A_CHARGE], inp[IN_AIM_X], isDive, dxB, dzB);
        a[A_CHARGING] = 0;
        a[A_CHARGE] = 0;
      } else if (releaseNow) {
        a[A_CHARGING] = 0;
        a[A_CHARGE] = 0;
        a[A_SWING_T] = 0.24;
      }
    } else if (releaseNow) {
      // Launch sport-specific action (Soccer free-kick, Football spiral pass, Basketball jumper!)
      this._executeActionShot(a[A_STROKE_TYPE] | 0, Math.max(0.25, a[A_CHARGE]), inp[IN_AIM_X]);
      a[A_CHARGING] = 0;
      a[A_CHARGE] = 0;
      a[A_SWING_T] = 0.32;
    }

    // --- Athlete 1: Smart AI Opponent (far -Z) ---
    const o = A_STRIDE;
    a[o + A_PREV_X] = a[o + A_X];
    a[o + A_PREV_Z] = a[o + A_Z];
    if (a[o + A_SWING_T] > 0) a[o + A_SWING_T] = Math.max(0, a[o + A_SWING_T] - dt);
    if (a[o + A_HIT_COOLDOWN] > 0) a[o + A_HIT_COOLDOWN] = Math.max(0, a[o + A_HIT_COOLDOWN] - dt);
    if (a[o + A_DIVE_T] > 0) a[o + A_DIVE_T] = Math.max(0, a[o + A_DIVE_T] - dt);

    if (isRacquet && !this.externalOpponentAi) {
      const homeZ = spec.index === SPORT_PADEL ? -spec.halfLength + 1.0
        : spec.index === SPORT_TENNIS ? -10.8 : -6.1;
      const targetX = b[B_VZ] < -0.5 && this.predLandValid > 0.5 && this.predLandZ < 0 ? this.predLandX * 0.94 : b[B_X] * 0.45;
      const targetZ = b[B_VZ] < -0.5 && this.predLandValid > 0.5 && this.predLandZ < 0
        ? Math.max(-spec.halfLength - 1.6, Math.min(-1.2, this.predLandZ - 1.1))
        : homeZ;

      const odx = targetX - a[o + A_X];
      const odz = targetZ - a[o + A_Z];
      const odist = Math.sqrt(odx * odx + odz * odz);
      const aiMax = limits.run_speed_mps * opponentScale;
      if (odist > 0.08 && a[o + A_DIVE_T] <= 0) {
        const sp = Math.min(aiMax, odist * 4.5);
        a[o + A_VX] = (odx / odist) * sp;
        a[o + A_VZ] = (odz / odist) * sp;
      } else {
        a[o + A_VX] *= 0.88;
        a[o + A_VZ] *= 0.88;
      }
      a[o + A_X] += a[o + A_VX] * dt;
      a[o + A_Z] += a[o + A_VZ] * dt;

      // AI hits back cleanly when ball reaches opponent's strike zone
      const bdx = b[B_X] - a[o + A_X];
      const bdz = b[B_Z] - a[o + A_Z];
      const bDist = Math.sqrt(bdx * bdx + bdz * bdz);
      if (
        this.pointResolved === 0 &&
        a[o + A_HIT_COOLDOWN] <= 0 &&
        this.lastHitter === 0 &&
        b[B_Z] < -0.5 &&
        b[B_Y] <= contactHeight * opponentScale &&
        bDist <= limits.reach_m * opponentScale
      ) {
        const aim = (this._nextRand01() * 2.0 - 1.0) * 0.78;
        const shotType = this._nextRand01() > 0.78 ? STROKE_SLICE : STROKE_TOPSPIN;
        const charge = 0.62 + this._nextRand01() * 0.28;
        this._executeRacquetStroke(1, shotType, charge, aim, false, bdx, bdz);
      }
    } else if (spec.index === SPORT_SOCCER) {
      // Goalkeeper tracks incoming soccer shot horizontally
      const gkTarget = Math.max(-spec.goalHalfW + 0.4, Math.min(spec.goalHalfW - 0.4, b[B_X] * 0.85));
      const diff = gkTarget - a[o + A_X];
      const aiMax = limits.run_speed_mps * opponentScale;
      a[o + A_VX] = Math.max(-aiMax, Math.min(aiMax, diff * 4.2));
      a[o + A_X] += a[o + A_VX] * dt;
    }
  }

  _executeRacquetStroke(who, strokeType, charge, aimX, isDive, dxB, dzB) {
    const a = this.athletes;
    const o = who * A_STRIDE;
    const b = this.ball;
    const spec = this.spec;
    const isTennis = spec.index === SPORT_TENNIS;

    // Sweet-spot timing width scales physically with real frame head size (65 sq in wood vs 100 sq in modern)
    const sweetLo = isTennis && who === 0 ? Math.max(0.70, 0.87 - this.racketSweetHalfW) : 0.76;
    const sweetHi = isTennis && who === 0 ? Math.min(0.98, 0.87 + this.racketSweetHalfW) : 0.97;
    const sweetSpot = !isDive && charge >= sweetLo && charge <= sweetHi ? 1 : 0;
    this.lastShotSweetSpot = sweetSpot;

    // Direction: player (0) hits toward -Z; AI (1) hits toward +Z
    const dirZ = who === 0 ? -1.0 : 1.0;
    const targetX = Math.max(-1.0, Math.min(1.0, aimX)) * (spec.halfWidth * (isDive ? 0.55 : 0.88));
    const targetZ = dirZ * (isTennis
      ? (strokeType === STROKE_LOB ? 10.6 : strokeType === STROKE_SLICE ? 7.2 : 9.4 + charge * 1.4)
      : (strokeType === STROKE_LOB ? 5.9 : strokeType === STROKE_SLICE ? 2.8 : 5.2 + charge * 0.9));

    const spanX = targetX - b[B_X];
    const spanZ = targetZ - b[B_Z];
    const dist = Math.sqrt(spanX * spanX + spanZ * spanZ);

    // Real racket power & spin multipliers (Wood 1978 vs Pro Staff 85 vs Babolat Aero / Yonex EZONE)
    const pwr = isTennis && who === 0 ? this.racketPowerMult : 1.0;
    const spn = isTennis && who === 0 ? this.racketSpinMult : 1.0;
    let flightT = isTennis
      ? (strokeType === STROKE_LOB ? 1.55 : strokeType === STROKE_FLAT ? 0.62 : strokeType === STROKE_SLICE ? 0.95 : 0.76)
      : (strokeType === STROKE_LOB ? 1.32 : strokeType === STROKE_SLICE ? 0.86 : 0.64);
    flightT *= (1.0 - charge * 0.18) / pwr;
    if (sweetSpot) flightT *= 0.90;
    if (isDive) flightT *= 1.32;

    // Compensate vertical launch speed for gravity + Magnus topspin dip / slice lift
    // Right-handed spin sign: for motion in dirZ, topspin has wx = +dirZ * omega (downward Magnus cy = -wx*vz < 0)
    let wx = 0;
    let wy = aimX * (isTennis ? 42.0 * spn : 16.0);
    if (strokeType === STROKE_TOPSPIN) {
      wx = dirZ * (isTennis ? (180 + charge * 190) * spn : (60 + charge * 55)); // heavy forward topspin dip
    } else if (strokeType === STROKE_SLICE) {
      wx = dirZ * -(isTennis ? (135 + charge * 110) * spn : (45 + charge * 35)); // floating backspin slice
    } else if (strokeType === STROKE_FLAT) {
      wx = dirZ * (isTennis ? 65 * spn : 22);
    } else {
      wx = dirZ * (isTennis ? 110 * spn : 30);
    }

    const dragComp = isTennis ? 1.15 : 1.18;
    const vx = (spanX / flightT) * dragComp;
    const vz = (spanZ / flightT) * dragComp;
    // Analytic parabolic vertical velocity ensuring clean net clearance + Magnus dip margin
    const magnusLiftAdjust = strokeType === STROKE_TOPSPIN ? 1.45 : strokeType === STROKE_SLICE ? -0.95 : 0.35;
    const vy = (0.04 - b[B_Y] + 0.5 * (GRAVITY + magnusLiftAdjust) * flightT * flightT) / flightT;

    this.launchBall(b[B_X], Math.max(0.32, b[B_Y]), b[B_Z], vx, vy, vz, wx, wy, 0);
    this.lastHitter = who;
    this._emitObs(OBS_RACKET_STRIKE, a[o + A_X], 0, a[o + A_Z], who);
    this.rallyHits++;

    a[o + A_SWING_T] = isDive ? 0.55 : 0.30;
    a[o + A_HIT_COOLDOWN] = 0.24;
    a[o + A_SWING_SIDE] = dxB >= 0 ? 1 : -1;

    if (isDive) {
      a[o + A_DIVE_T] = spec.athlete.recovery_time_s;
      const diveSpeed = spec.athlete.dive_speed_mps * this.statureScale[who];
      const inv = 1.0 / Math.max(0.1, Math.sqrt(dxB * dxB + dzB * dzB));
      a[o + A_VX] = dxB * inv * diveSpeed;
      a[o + A_VZ] = dzB * inv * diveSpeed;
      a[o + A_DIVE_DX] = dxB * inv;
      a[o + A_DIVE_DZ] = dzB * inv;
      this.cameraShake = 0.42;
      this._emitObs(OBS_DIVE, a[o + A_X], 0.4, a[o + A_Z], this.lastShotSpeedMps);
    } else if (sweetSpot && who === 0) {
      // Signature 65 ms hit-stop + directional s^2 shake on Sweet-Spot impact
      this.hitStopTimer = 0.065;
      this.cameraShake = 0.62;
      this._emitObs(OBS_SWEET_SPOT, b[B_X], b[B_Y], b[B_Z], this.lastShotSpeedMps);
    } else {
      this.cameraShake = who === 0 ? 0.22 : 0.12;
      this._emitObs(OBS_STROKE, b[B_X], b[B_Y], b[B_Z], this.lastShotSpeedMps);
    }
  }

  _executeActionShot(strokeType, charge, aimX) {
    const spec = this.spec;
    this.pointResolved = 0;
    this.pointWinner = -1;

    if (spec.index === SPORT_SOCCER) {
      // Stroke 0 = Banana Free-Kick (heavy sidespin Magnus), Stroke 1 = Knuckleball (0 spin!), Stroke 2 = Driven Dipping Topspin
      const power = 21.0 + charge * 11.5;
      const targetX = aimX * 3.4;
      let wy = 0;
      let wx = 0;
      if (strokeType === STROKE_TOPSPIN) {
        wy = aimX >= 0 ? -52.0 : 52.0; // massive Roberto Carlos bend!
        wx = 18.0;
      } else if (strokeType === STROKE_FLAT) {
        wy = 1.2; // < 12 rad/s triggers deterministic Knuckleball flutter!
        wx = 0.8;
      } else {
        wx = 44.0;
        wy = aimX * -18.0;
      }
      const vy = 6.2 + charge * 3.4;
      const vx = targetX * 0.95 - (wy * 0.065);
      const vz = -power;
      this.launchBall(0.0, 0.12, 1.0, vx, vy, vz, wx, wy, 0.0);
      this.hitStopTimer = charge > 0.78 ? 0.055 : 0.025;
      this.cameraShake = 0.55;
      this._emitObs(charge > 0.78 ? OBS_SWEET_SPOT : OBS_STROKE, 0, 0.12, 1.0, power);
    } else if (spec.index === SPORT_FOOTBALL) {
      // Prolate Spheroid QB Spiral Throw downfield (tight gyroscopic spin wz = 55 rad/s)
      const speed = 20.5 + charge * 9.5;
      const elev = strokeType === STROKE_LOB ? 0.68 : strokeType === STROKE_FLAT ? 0.36 : 0.52;
      const vx = aimX * 9.5;
      const vy = Math.sin(elev) * speed;
      const vz = -Math.cos(elev) * speed;
      const spiralSpin = strokeType === STROKE_SLICE ? 12.0 : 58.0; // slice = wobbly pass demo vs tight spiral!
      this.launchBall(0.35, 1.92, 11.5, vx, vy, vz, 0.0, 0.0, spiralSpin);
      this.hitStopTimer = charge > 0.78 ? 0.050 : 0.02;
      this.cameraShake = 0.45;
      this._emitObs(charge > 0.78 ? OBS_SWEET_SPOT : OBS_STROKE, 0.35, 1.92, 11.5, speed);
    } else if (spec.index === SPORT_BASKETBALL) {
      // Calibrated 3-point jumper aimed at hoop (0, 3.048, -12.73) with backspin gear-effect!
      // Sweet spot charge (~0.84) hits dead-center swish; under/over tests rim shooter's bounce!
      const err = (charge - 0.84) * 1.35;
      const sx = this.athletes[A_X];
      const sz = this.athletes[A_Z];
      const targetX = aimX * 0.55;
      const targetZ = spec.hoopZ + err * 0.65;
      const flightT = strokeType === STROKE_LOB ? 1.28 : 1.06;
      const vx = ((targetX - sx) / flightT) * 1.11;
      const vz = ((targetZ - sz) / flightT) * 1.11;
      const vy = ((spec.hoopY - 2.35 + 0.5 * GRAVITY * flightT * flightT) / flightT) * 1.08;
      const backspin = strokeType === STROKE_FLAT ? 4.0 : 20.0; // +X backspin for -Z shot (upward float + shooter's bounce)
      this.launchBall(sx, 2.35, sz, vx, vy, vz, backspin, 0.0, 0.0);
      this.hitStopTimer = Math.abs(charge - 0.84) < 0.09 ? 0.045 : 0.015;
      this.cameraShake = 0.30;
      this._emitObs(Math.abs(charge - 0.84) < 0.09 ? OBS_SWEET_SPOT : OBS_STROKE, sx, 2.35, sz, Math.sqrt(vx * vx + vy * vy + vz * vz));
    }
  }

  // Zero-alloc ballistic landing predictor (for diegetic court target ring)
  _updatePredictedLanding() {
    const b = this.ball;
    const r = this.spec.ballRadius;
    const y0 = b[B_Y] - r;
    const vy = b[B_VY];
    if (y0 < 0 || (vy <= 0 && y0 < 0.02)) {
      this.predLandX = b[B_X];
      this.predLandZ = b[B_Z];
      this.predLandTime = 0;
      this.predLandValid = 1;
      return;
    }
    const disc = vy * vy + 2.0 * GRAVITY * y0;
    const t = (vy + Math.sqrt(Math.max(0, disc))) / GRAVITY;
    const dragFactor = Math.exp(-0.18 * t);
    this.predLandX = b[B_X] + b[B_VX] * t * dragFactor;
    this.predLandZ = b[B_Z] + b[B_VZ] * t * dragFactor;
    this.predLandTime = t;
    this.predLandValid = 1;
  }

  // Deterministic FNV-1a 64-bit hash over quantized fixed-point world state (GGPO rollback parity!)
  stateHash() {
    let h = 0xcbf29ce484222325n;
    const prime = 0x100000001b3n;
    const mask = 0xffffffffffffffffn;
    const b = this.ball;
    for (let i = 0; i < 9; i++) {
      // Quantize to 1e-4 precision (matching fixed-point grid)
      const q = BigInt(Math.round(b[i] * 10000)) & mask;
      h ^= q;
      h = (h * prime) & mask;
    }
    const a = this.athletes;
    for (let i = 0; i < 4; i++) {
      const q = BigInt(Math.round(a[i] * 10000)) & mask;
      h ^= q;
      h = (h * prime) & mask;
    }
    for (const scale of this.statureScale) {
      h ^= BigInt(Math.round(scale * 10000));
      h = (h * prime) & mask;
    }
    return h;
  }
}
