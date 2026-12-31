// SPDX-License-Identifier: AGPL-3.0-or-later
/**
 * Zero-dependency ESM loader & typed wrapper for `agon_wasm.wasm`
 * (`wasm32-unknown-unknown` + SIMD128).
 *
 * Works natively in both Node.js (>= 20) and browsers with zero external runtime
 * dependencies and zero per-tick GC allocations on the hot stepping path.
 */

export const SPORT_TENNIS_ITF = 0;
export const SPORT_PICKLEBALL_2026 = 1;
export const SPORT_SOCCER_FIFA = 2;
export const SPORT_FOOTBALL_NFL = 3;
export const SPORT_BASKETBALL_NBA_FIBA = 4;
export const SPORT_PADEL_FIP = 5;
export const SPORT_TABLE_TENNIS_ITTF = 6;
export const SPORT_VOLLEYBALL_FIVB = 7;
export const SPORT_BADMINTON_BWF = 8;
export const SPORT_BASEBALL_MLB = 9;
export const SPORT_GOLF_USGA = 10;

export const SURFACE_DEFAULT = 255;
export const SURFACE_TENNIS_HARD = 0;
export const SURFACE_TENNIS_CLAY = 1;
export const SURFACE_TENNIS_GRASS = 2;
export const SURFACE_PICKLEBALL_OUTDOOR = 3;
export const SURFACE_PICKLEBALL_INDOOR = 4;
export const SURFACE_SOCCER_TURF = 5;
export const SURFACE_SOCCER_WET_TURF = 6;
export const SURFACE_FOOTBALL_TURF = 7;
export const SURFACE_BASKETBALL_HARDWOOD = 8;
export const SURFACE_PADEL_TURF = 9;
export const SURFACE_TABLE_TENNIS_WOOD = 10;
export const SURFACE_VOLLEYBALL_HARDWOOD = 11;
export const SURFACE_BADMINTON_SYNTHETIC = 12;
export const SURFACE_BASEBALL_GRASS_DIRT = 13;
export const SURFACE_GOLF_FAIRWAY_GREEN = 14;

export const COLLISION_NONE = 0;
export const COLLISION_GROUND = 1;
export const COLLISION_NET_MESH = 2;
export const COLLISION_NET_CORD = 3;
export const COLLISION_NET_POST = 4;
export const COLLISION_BACKBOARD = 5;
export const COLLISION_RIM = 6;
export const COLLISION_GOAL_POST = 7;
export const COLLISION_CROSSBAR = 8;
export const COLLISION_WALL_GLASS = 9;
export const COLLISION_WALL_MESH = 10;

export const ROLLBACK_EVENT_BUFFERED_FUTURE = 0;
export const ROLLBACK_EVENT_DUPLICATE = 1;
export const ROLLBACK_EVENT_PREDICTION_MATCHED = 2;
export const ROLLBACK_EVENT_ROLLED_BACK = 3;
export const ROLLBACK_EVENT_OUT_OF_WINDOW = 4;

export const MASK_U64 = 0xffff_ffff_ffff_ffffn;

/** Convert a signed/unsigned WASM i64 BigInt into canonical unsigned 64-bit hex (`0x...`). */
export function hashToHex(value) {
  const u = BigInt.asUintN(64, BigInt(value));
  return `0x${u.toString(16).padStart(16, '0')}`;
}

/** Decode bit-packed observation flags from `WasmStepOut.flags` / `WasmRollbackOut.obs_flags`. */
export function decodeObsFlags(flags) {
  const f = BigInt.asUintN(64, BigInt(flags));
  const rawScored = Number((f >> 16n) & 0xffn);
  return {
    collision: Number(f & 0xffn),
    bouncedGround: ((f >> 8n) & 1n) !== 0n,
    bounceInBounds: ((f >> 9n) & 1n) !== 0n,
    crossedNet: ((f >> 10n) & 1n) !== 0n,
    scoredSide: rawScored > 127 ? rawScored - 256 : rawScored,
    shotPoints: Number((f >> 24n) & 0xffn),
    athleteStruck: Number((f >> 32n) & 0xffn),
    sweetSpotStrike: ((f >> 40n) & 1n) !== 0n,
  };
}

/**
 * Load and instantiate `agon_wasm.wasm` from bytes, a `URL`, or a filesystem path (Node.js).
 * @param {Uint8Array | ArrayBuffer | URL | string} source
 * @returns {Promise<AgonWasmModule>}
 */
export async function loadAgonWasm(source) {
  let bytes;
  if (source instanceof Uint8Array) {
    bytes = source;
  } else if (source instanceof ArrayBuffer) {
    bytes = new Uint8Array(source);
  } else if (typeof source === 'string' || source instanceof URL) {
    if (typeof process !== 'undefined' && process.versions?.node) {
      const fs = await import('node:fs/promises');
      bytes = await fs.readFile(source);
    } else {
      const resp = await fetch(source);
      if (!resp.ok) {
        throw new Error(`Failed to fetch agon_wasm.wasm: ${resp.status} ${resp.statusText}`);
      }
      bytes = new Uint8Array(await resp.arrayBuffer());
    }
  } else {
    throw new TypeError('loadAgonWasm expects Uint8Array, ArrayBuffer, URL, or file path');
  }

  const module = await WebAssembly.compile(bytes);
  const instance = await WebAssembly.instantiate(module, {});
  return new AgonWasmModule(module, instance, bytes);
}

/**
 * Top-level handle wrapping an instantiated `agon_wasm.wasm` module.
 */
export class AgonWasmModule {
  constructor(module, instance, bytes) {
    this.module = module;
    this.instance = instance;
    this.bytes = bytes;
    this.exports = instance.exports;
    this.memory = instance.exports.memory;
  }

  get abiVersion() {
    return this.exports.agon_wasm_abi_version() >>> 0;
  }

  get simd128Enabled() {
    return this.exports.agon_wasm_simd128_enabled() === 1;
  }

  hardwareInfo() {
    return {
      archId: this.exports.agon_wasm_hardware_arch_id() >>> 0,
      simdTier: this.exports.agon_wasm_hardware_simd_tier() >>> 0,
      accelerator: this.exports.agon_wasm_hardware_accelerator() >>> 0,
      preferredSoaTile: this.exports.agon_wasm_hardware_preferred_soa_tile() >>> 0,
      simd128Compiled: this.simd128Enabled,
    };
  }

  createWorld({
    sportId = SPORT_TENNIS_ITF,
    surfaceId = SURFACE_DEFAULT,
    seed = 1n,
    simHz = 240,
    athletesPerTeam = 1,
  } = {}) {
    return new AgonWasmWorld(this, sportId, surfaceId, BigInt(seed), simHz, athletesPerTeam);
  }

  createBatch({
    sportId = SPORT_TENNIS_ITF,
    surfaceId = SURFACE_DEFAULT,
    worldCount = 64,
    baseSeed = 1n,
    athletesPerTeam = 1,
  } = {}) {
    return new AgonWasmBatch(this, sportId, surfaceId, worldCount, BigInt(baseSeed), athletesPerTeam);
  }

  createRollback({
    sportId = SPORT_TENNIS_ITF,
    surfaceId = SURFACE_DEFAULT,
    seed = 1n,
    simHz = 240,
    athletesPerTeam = 1,
    localMask = 1,
    launchPos = [0, 1, 0],
    launchVel = [0, 0, 0],
    launchOmega = [0, 0, 0],
  } = {}) {
    return new AgonWasmRollback(
      this,
      sportId,
      surfaceId,
      BigInt(seed),
      simHz,
      athletesPerTeam,
      localMask,
      launchPos,
      launchVel,
      launchOmega,
      false,
    );
  }

  createRollbackRaw({
    sportId = SPORT_TENNIS_ITF,
    surfaceId = SURFACE_DEFAULT,
    seed = 1n,
    simHz = 240,
    athletesPerTeam = 1,
    localMask = 1,
    launchPosQ32 = [0n, 1n << 32n, 0n],
    launchVelQ32 = [0n, 0n, 0n],
    launchOmegaQ32 = [0n, 0n, 0n],
  } = {}) {
    return new AgonWasmRollback(
      this,
      sportId,
      surfaceId,
      BigInt(seed),
      simHz,
      athletesPerTeam,
      localMask,
      launchPosQ32,
      launchVelQ32,
      launchOmegaQ32,
      true,
    );
  }

  createTennisRules({ bestOfSets = 3, tiebreakTarget = 7, finalSetTiebreak = true } = {}) {
    return new AgonWasmTennisRules(this, bestOfSets, tiebreakTarget, finalSetTiebreak);
  }

  createPickleballRules({ rallyScoring = false, doubles = true, bestOf = 3, targetPoints = 11 } = {}) {
    return new AgonWasmPickleballRules(this, rallyScoring, doubles, bestOf, targetPoints);
  }
}

/**
 * Single deterministic sports world backed by `agon_wasm.wasm`.
 * Maintains persistent views over linear memory (refreshed only if `memory.buffer` grows)
 * so stepping performs zero GC allocations.
 */
export class AgonWasmWorld {
  constructor(wasm, sportId, surfaceId, seed, simHz, athletesPerTeam) {
    this._wasm = wasm;
    this._ex = wasm.exports;
    this._ptr = this._ex.agon_wasm_world_new(
      sportId >>> 0,
      surfaceId >>> 0,
      BigInt.asUintN(64, seed),
      simHz >>> 0,
      athletesPerTeam >>> 0,
    );
    this._outPtr = this._ex.agon_wasm_world_out_ptr(this._ptr) >>> 0;
    this._buf = null;
    this._f64 = null;
    this._u64 = null;
    this._i64 = null;
    this._refreshViews();
  }

  _refreshViews() {
    const buf = this._wasm.memory.buffer;
    if (this._buf !== buf) {
      this._buf = buf;
      // WasmStepOut is 27 x 8-byte aligned slots (216 bytes)
      this._f64 = new Float64Array(buf, this._outPtr, 27);
      this._u64 = new BigUint64Array(buf, this._outPtr, 27);
      this._i64 = new BigInt64Array(buf, this._outPtr, 27);
    }
  }

  reset({ sportId = 0, surfaceId = 255, seed = 1n, simHz = 240, athletesPerTeam = 1 } = {}) {
    return BigInt.asUintN(
      64,
      this._ex.agon_wasm_world_reset(
        this._ptr,
        sportId >>> 0,
        surfaceId >>> 0,
        BigInt.asUintN(64, BigInt(seed)),
        simHz >>> 0,
        athletesPerTeam >>> 0,
      ),
    );
  }

  launchBall(pos, vel, omega) {
    const hash = BigInt.asUintN(
      64,
      this._ex.agon_wasm_world_launch_ball(
        this._ptr,
        pos[0],
        pos[1],
        pos[2],
        vel[0],
        vel[1],
        vel[2],
        omega[0],
        omega[1],
        omega[2],
      ),
    );
    if (hash === 0n) throw new RangeError('Ball launch position is outside the arena');
    return hash;
  }

  setOrientation(ori) {
    return BigInt.asUintN(
      64,
      this._ex.agon_wasm_world_set_orientation(this._ptr, ori[0], ori[1], ori[2]),
    );
  }

  launchBallRawQ32(posQ32, velQ32, omegaQ32) {
    const hash = BigInt.asUintN(
      64,
      this._ex.agon_wasm_world_launch_ball_raw(
        this._ptr,
        BigInt.asIntN(64, posQ32[0]),
        BigInt.asIntN(64, posQ32[1]),
        BigInt.asIntN(64, posQ32[2]),
        BigInt.asIntN(64, velQ32[0]),
        BigInt.asIntN(64, velQ32[1]),
        BigInt.asIntN(64, velQ32[2]),
        BigInt.asIntN(64, omegaQ32[0]),
        BigInt.asIntN(64, omegaQ32[1]),
        BigInt.asIntN(64, omegaQ32[2]),
      ),
    );
    if (hash === 0n) throw new RangeError('Ball launch position is outside the arena');
    return hash;
  }

  setInput(
    athleteIdx,
    moveX,
    moveZ,
    aimX = 0,
    aimZ = 0,
    shotType = 0,
    chargeHeld = false,
    strikePressed = false,
    divePressed = false,
  ) {
    this._ex.agon_wasm_world_set_input(
      this._ptr,
      athleteIdx >>> 0,
      moveX,
      moveZ,
      aimX,
      aimZ,
      shotType >>> 0,
      chargeHeld ? 1 : 0,
      strikePressed ? 1 : 0,
      divePressed ? 1 : 0,
    );
  }

  clearInputs() {
    this._ex.agon_wasm_world_clear_inputs(this._ptr);
  }

  /** Zero-GC step: returns unsigned 64-bit FNV-1a BigInt hash directly. */
  step(steps = 1) {
    return BigInt.asUintN(64, this._ex.agon_wasm_world_step(this._ptr, steps >>> 0));
  }

  stateHash() {
    return BigInt.asUintN(64, this._ex.agon_wasm_world_state_hash(this._ptr));
  }

  stateHashHex() {
    return hashToHex(this.stateHash());
  }

  get tick() {
    return BigInt.asUintN(64, this._ex.agon_wasm_world_tick(this._ptr));
  }

  get activeAthletes() {
    return this._ex.agon_wasm_world_active_athletes(this._ptr) >>> 0;
  }

  readBallPos() {
    this._refreshViews();
    return [this._f64[2], this._f64[3], this._f64[4]];
  }

  /** Zero-GC variant: writes `[x, y, z]` into a caller-owned array/TypedArray. */
  readBallPosInto(dst) {
    this._refreshViews();
    dst[0] = this._f64[2];
    dst[1] = this._f64[3];
    dst[2] = this._f64[4];
    return dst;
  }

  readBallVel() {
    this._refreshViews();
    return [this._f64[5], this._f64[6], this._f64[7]];
  }

  /** Zero-GC variant: writes `[vx, vy, vz]` into a caller-owned array/TypedArray. */
  readBallVelInto(dst) {
    this._refreshViews();
    dst[0] = this._f64[5];
    dst[1] = this._f64[6];
    dst[2] = this._f64[7];
    return dst;
  }

  readBallOmega() {
    this._refreshViews();
    return [this._f64[8], this._f64[9], this._f64[10]];
  }

  /** Zero-GC variant: writes `[wx, wy, wz]` into a caller-owned array/TypedArray. */
  readBallOmegaInto(dst) {
    this._refreshViews();
    dst[0] = this._f64[8];
    dst[1] = this._f64[9];
    dst[2] = this._f64[10];
    return dst;
  }

  /** Raw bit-packed 64-bit observation flags from the most recent step (`WasmStepOut.flags`). */
  readObsFlags() {
    this._refreshViews();
    return this._u64[20];
  }

  readBallPosQ32() {
    this._refreshViews();
    return [this._i64[21], this._i64[22], this._i64[23]];
  }

  readBallVelQ32() {
    this._refreshViews();
    return [this._i64[24], this._i64[25], this._i64[26]];
  }

  readAthletePos(athleteIdx) {
    const ok = this._ex.agon_wasm_world_read_athlete_pos(this._ptr, athleteIdx >>> 0);
    if (!ok) {
      throw new RangeError(`athleteIdx ${athleteIdx} out of bounds`);
    }
    this._refreshViews();
    return [this._f64[17], this._f64[18], this._f64[19]];
  }

  evalContinuous(alpha) {
    this._ex.agon_wasm_world_eval_continuous(this._ptr, alpha);
    this._refreshViews();
    return {
      pos: [this._f64[11], this._f64[12], this._f64[13]],
      vel: [this._f64[14], this._f64[15], this._f64[16]],
    };
  }

  /** Zero-GC variant: writes Cubic Hermite pose directly into caller-owned `[x, y, z]` buffers. */
  evalContinuousInto(alpha, dstPos, dstVel = null) {
    this._ex.agon_wasm_world_eval_continuous(this._ptr, alpha);
    this._refreshViews();
    dstPos[0] = this._f64[11];
    dstPos[1] = this._f64[12];
    dstPos[2] = this._f64[13];
    if (dstVel) {
      dstVel[0] = this._f64[14];
      dstVel[1] = this._f64[15];
      dstVel[2] = this._f64[16];
    }
  }

  givePossession(athleteIdx) {
    return this._ex.agon_wasm_world_give_possession(this._ptr, athleteIdx >>> 0) === 1;
  }

  get ballCarrier() {
    return this._ex.agon_wasm_world_ball_carrier(this._ptr) >>> 0;
  }

  setAthletePose(athleteIdx, px, pz, vx = 0, vz = 0) {
    return (
      this._ex.agon_wasm_world_set_athlete_pose(this._ptr, athleteIdx >>> 0, px, pz, vx, vz) === 1
    );
  }

  soccerOffsideMask(attackingTeam, passerId) {
    return (
      this._ex.agon_wasm_world_soccer_offside_mask(
        this._ptr,
        attackingTeam >>> 0,
        passerId >>> 0,
      ) >>> 0
    );
  }

  lastTeamFlags() {
    return BigInt.asUintN(64, this._ex.agon_wasm_world_last_team_flags(this._ptr));
  }

  free() {
    if (this._ptr) {
      this._ex.agon_wasm_world_free(this._ptr);
      this._ptr = 0;
    }
  }
}

export class AgonWasmBatch {
  constructor(wasm, sportId, surfaceId, worldCount, baseSeed, athletesPerTeam) {
    this._ex = wasm.exports;
    this._ptr = this._ex.agon_wasm_batch_new(
      sportId >>> 0,
      surfaceId >>> 0,
      worldCount >>> 0,
      BigInt.asUintN(64, baseSeed),
      athletesPerTeam >>> 0,
    );
  }

  get len() {
    return this._ex.agon_wasm_batch_len(this._ptr) >>> 0;
  }

  launchFan(pos, vel, omega) {
    const launched = this._ex.agon_wasm_batch_launch_fan(
      this._ptr,
      pos[0],
      pos[1],
      pos[2],
      vel[0],
      vel[1],
      vel[2],
      omega[0],
      omega[1],
      omega[2],
    );
    if (!launched) throw new RangeError('Ball launch position is outside the arena');
  }

  step(steps = 1) {
    return BigInt.asUintN(64, this._ex.agon_wasm_batch_step(this._ptr, steps >>> 0));
  }

  stateHash() {
    return BigInt.asUintN(64, this._ex.agon_wasm_batch_state_hash(this._ptr));
  }

  worldHash(worldIdx) {
    return BigInt.asUintN(64, this._ex.agon_wasm_batch_world_hash(this._ptr, worldIdx >>> 0));
  }

  soaDigestI64() {
    return BigInt.asUintN(64, this._ex.agon_wasm_batch_soa_digest_i64(this._ptr));
  }

  sumSpeedSq() {
    return this._ex.agon_wasm_batch_sum_speed_sq(this._ptr);
  }

  free() {
    if (this._ptr) {
      this._ex.agon_wasm_batch_free(this._ptr);
      this._ptr = 0;
    }
  }
}

export const ROLLBACK_ATHLETE_STRIDE_F64 = 10;

export class AgonWasmRollback {
  constructor(
    wasm,
    sportId,
    surfaceId,
    seed,
    simHz,
    athletesPerTeam,
    localMask,
    launchPos,
    launchVel,
    launchOmega,
    rawQ32 = false,
  ) {
    this._wasm = wasm;
    this._ex = wasm.exports;
    if (rawQ32) {
      this._ptr = this._ex.agon_wasm_rollback_new_raw(
        sportId >>> 0,
        surfaceId >>> 0,
        BigInt.asUintN(64, seed),
        simHz >>> 0,
        athletesPerTeam >>> 0,
        localMask >>> 0,
        BigInt.asIntN(64, BigInt(launchPos[0])),
        BigInt.asIntN(64, BigInt(launchPos[1])),
        BigInt.asIntN(64, BigInt(launchPos[2])),
        BigInt.asIntN(64, BigInt(launchVel[0])),
        BigInt.asIntN(64, BigInt(launchVel[1])),
        BigInt.asIntN(64, BigInt(launchVel[2])),
        BigInt.asIntN(64, BigInt(launchOmega[0])),
        BigInt.asIntN(64, BigInt(launchOmega[1])),
        BigInt.asIntN(64, BigInt(launchOmega[2])),
      );
    } else {
      this._ptr = this._ex.agon_wasm_rollback_new(
        sportId >>> 0,
        surfaceId >>> 0,
        BigInt.asUintN(64, seed),
        simHz >>> 0,
        athletesPerTeam >>> 0,
        localMask >>> 0,
        launchPos[0],
        launchPos[1],
        launchPos[2],
        launchVel[0],
        launchVel[1],
        launchVel[2],
        launchOmega[0],
        launchOmega[1],
        launchOmega[2],
      );
    }
    if (!this._ptr) throw new RangeError('Ball launch position is outside the arena');
    this._outPtr = this._ex.agon_wasm_rollback_out_ptr(this._ptr) >>> 0;
    this._buf = null;
    this._f64 = null;
    this._u64 = null;
    this._u32 = null;
    this._refreshViews();
  }

  _refreshViews() {
    const buf = this._wasm.memory.buffer;
    if (this._buf !== buf) {
      this._buf = buf;
      // WasmRollbackOut is 251 x 8-byte slots (2,008 bytes)
      this._f64 = new Float64Array(buf, this._outPtr, 251);
      this._u64 = new BigUint64Array(buf, this._outPtr, 251);
      this._u32 = new Uint32Array(buf, this._outPtr, 502);
    }
  }

  advanceLocal(
    athleteIdx,
    moveX,
    moveZ,
    aimX = 0,
    aimZ = 0,
    shotType = 0,
    chargeHeld = false,
    strikePressed = false,
    divePressed = false,
  ) {
    return BigInt.asUintN(
      64,
      this._ex.agon_wasm_rollback_advance_local(
        this._ptr,
        athleteIdx >>> 0,
        moveX,
        moveZ,
        aimX,
        aimZ,
        shotType >>> 0,
        chargeHeld ? 1 : 0,
        strikePressed ? 1 : 0,
        divePressed ? 1 : 0,
      ),
    );
  }

  advanceLocalRaw(
    athleteIdx,
    moveXQ32,
    moveZQ32,
    aimXQ32 = 0n,
    aimZQ32 = 0n,
    shotType = 0,
    chargeHeld = false,
    strikePressed = false,
    divePressed = false,
  ) {
    return BigInt.asUintN(
      64,
      this._ex.agon_wasm_rollback_advance_local_raw(
        this._ptr,
        athleteIdx >>> 0,
        BigInt.asIntN(64, BigInt(moveXQ32)),
        BigInt.asIntN(64, BigInt(moveZQ32)),
        BigInt.asIntN(64, BigInt(aimXQ32)),
        BigInt.asIntN(64, BigInt(aimZQ32)),
        shotType >>> 0,
        chargeHeld ? 1 : 0,
        strikePressed ? 1 : 0,
        divePressed ? 1 : 0,
      ),
    );
  }

  receiveRemote(
    frame,
    athleteIdx,
    moveX,
    moveZ,
    aimX = 0,
    aimZ = 0,
    shotType = 0,
    chargeHeld = false,
    strikePressed = false,
    divePressed = false,
  ) {
    return (
      this._ex.agon_wasm_rollback_receive_remote(
        this._ptr,
        BigInt.asUintN(64, BigInt(frame)),
        athleteIdx >>> 0,
        moveX,
        moveZ,
        aimX,
        aimZ,
        shotType >>> 0,
        chargeHeld ? 1 : 0,
        strikePressed ? 1 : 0,
        divePressed ? 1 : 0,
      ) >>> 0
    );
  }

  receiveRemoteRaw(
    frame,
    athleteIdx,
    moveXQ32,
    moveZQ32,
    aimXQ32 = 0n,
    aimZQ32 = 0n,
    shotType = 0,
    chargeHeld = false,
    strikePressed = false,
    divePressed = false,
  ) {
    return (
      this._ex.agon_wasm_rollback_receive_remote_raw(
        this._ptr,
        BigInt.asUintN(64, BigInt(frame)),
        athleteIdx >>> 0,
        BigInt.asIntN(64, BigInt(moveXQ32)),
        BigInt.asIntN(64, BigInt(moveZQ32)),
        BigInt.asIntN(64, BigInt(aimXQ32)),
        BigInt.asIntN(64, BigInt(aimZQ32)),
        shotType >>> 0,
        chargeHeld ? 1 : 0,
        strikePressed ? 1 : 0,
        divePressed ? 1 : 0,
      ) >>> 0
    );
  }

  /** Synchronize authoritative rollback world into the zero-GC linear-memory snapshot buffer. */
  syncOut() {
    const active = this._ex.agon_wasm_rollback_sync_out(this._ptr) >>> 0;
    this._refreshViews();
    return active;
  }

  /** Evaluate Cubic Hermite C^1 pose directly into caller-owned `[x, y, z]` buffers. */
  evalContinuousInto(alpha, dstPos, dstVel = null) {
    const usedHermite = this._ex.agon_wasm_rollback_eval_continuous(this._ptr, alpha) === 1;
    this._refreshViews();
    dstPos[0] = this._f64[21];
    dstPos[1] = this._f64[22];
    dstPos[2] = this._f64[23];
    if (dstVel) {
      dstVel[0] = this._f64[24];
      dstVel[1] = this._f64[25];
      dstVel[2] = this._f64[26];
    }
    return usedHermite;
  }

  /** Persistent Float64Array view over `WasmRollbackOut` (call `syncOut()` before reading). */
  get outF64() {
    this._refreshViews();
    return this._f64;
  }

  /** Persistent BigUint64Array view over `WasmRollbackOut` (call `syncOut()` before reading). */
  get outU64() {
    this._refreshViews();
    return this._u64;
  }

  /** Persistent Uint32Array view over `WasmRollbackOut` (call `syncOut()` before reading). */
  get outU32() {
    this._refreshViews();
    return this._u32;
  }

  get windowSize() {
    return this._ex.agon_wasm_rollback_window_size(this._ptr) >>> 0;
  }

  get currentFrame() {
    return BigInt.asUintN(64, this._ex.agon_wasm_rollback_current_frame(this._ptr));
  }

  get confirmedFrame() {
    return BigInt.asUintN(64, this._ex.agon_wasm_rollback_confirmed_frame(this._ptr));
  }

  confirmedHash() {
    return BigInt.asUintN(64, this._ex.agon_wasm_rollback_confirmed_hash(this._ptr));
  }

  stateHash() {
    return BigInt.asUintN(64, this._ex.agon_wasm_rollback_state_hash(this._ptr));
  }

  hashAtFrame(frame) {
    return BigInt.asUintN(
      64,
      this._ex.agon_wasm_rollback_hash_at_frame(this._ptr, BigInt.asUintN(64, BigInt(frame))),
    );
  }

  get totalRollbacks() {
    return BigInt.asUintN(64, this._ex.agon_wasm_rollback_total_rollbacks(this._ptr));
  }

  get maxDepth() {
    return this._ex.agon_wasm_rollback_max_depth(this._ptr) >>> 0;
  }

  free() {
    if (this._ptr) {
      this._ex.agon_wasm_rollback_free(this._ptr);
      this._ptr = 0;
    }
  }
}

export class AgonWasmTennisRules {
  constructor(wasm, bestOfSets, tiebreakTarget, finalSetTiebreak) {
    this._ex = wasm.exports;
    this._ptr = this._ex.agon_wasm_rule_tennis_new(
      bestOfSets >>> 0,
      tiebreakTarget >>> 0,
      finalSetTiebreak ? 1 : 0,
    );
  }

  pointWon(team) {
    return BigInt.asUintN(64, this._ex.agon_wasm_rule_tennis_point(this._ptr, team >>> 0));
  }

  serveLanding(posX, posZ, touchedNetCord = false, footFault = false) {
    return BigInt.asUintN(
      64,
      this._ex.agon_wasm_rule_tennis_serve_landing(
        this._ptr,
        posX,
        posZ,
        touchedNetCord ? 1 : 0,
        footFault ? 1 : 0,
      ),
    );
  }

  stateHash() {
    return BigInt.asUintN(64, this._ex.agon_wasm_rule_tennis_state_hash(this._ptr));
  }

  free() {
    if (this._ptr) {
      this._ex.agon_wasm_rule_tennis_free(this._ptr);
      this._ptr = 0;
    }
  }
}

export class AgonWasmPickleballRules {
  constructor(wasm, rallyScoring, doubles, bestOf, targetPoints) {
    this._ex = wasm.exports;
    this._ptr = this._ex.agon_wasm_rule_pickleball_new(
      rallyScoring ? 1 : 0,
      doubles ? 1 : 0,
      bestOf >>> 0,
      targetPoints >>> 0,
    );
  }

  step({
    kind,
    playerId = 0,
    team = 0,
    side = 0,
    inNvz = false,
    inBounds = true,
    faultReason = 0,
    posX = 0,
    posZ = 0,
  }) {
    return BigInt.asUintN(
      64,
      this._ex.agon_wasm_rule_pickleball_step(
        this._ptr,
        kind >>> 0,
        playerId >>> 0,
        team >>> 0,
        side >>> 0,
        inNvz ? 1 : 0,
        inBounds ? 1 : 0,
        faultReason >>> 0,
        posX,
        posZ,
      ),
    );
  }

  stateHash() {
    return BigInt.asUintN(64, this._ex.agon_wasm_rule_pickleball_state_hash(this._ptr));
  }

  free() {
    if (this._ptr) {
      this._ex.agon_wasm_rule_pickleball_free(this._ptr);
      this._ptr = 0;
    }
  }
}
