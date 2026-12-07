// SPDX-License-Identifier: AGPL-3.0-or-later

export const SPORT_TENNIS_ITF: 0;
export const SPORT_PICKLEBALL_2026: 1;
export const SPORT_SOCCER_FIFA: 2;
export const SPORT_FOOTBALL_NFL: 3;
export const SPORT_BASKETBALL_NBA_FIBA: 4;
export const SPORT_PADEL_FIP: 5;
export const SPORT_TABLE_TENNIS_ITTF: 6;
export const SPORT_VOLLEYBALL_FIVB: 7;
export const SPORT_BADMINTON_BWF: 8;
export const SPORT_BASEBALL_MLB: 9;
export const SPORT_GOLF_USGA: 10;

export const SURFACE_DEFAULT: 255;
export const SURFACE_TENNIS_HARD: 0;
export const SURFACE_TENNIS_CLAY: 1;
export const SURFACE_TENNIS_GRASS: 2;
export const SURFACE_PICKLEBALL_OUTDOOR: 3;
export const SURFACE_PICKLEBALL_INDOOR: 4;
export const SURFACE_SOCCER_TURF: 5;
export const SURFACE_SOCCER_WET_TURF: 6;
export const SURFACE_FOOTBALL_TURF: 7;
export const SURFACE_BASKETBALL_HARDWOOD: 8;
export const SURFACE_PADEL_TURF: 9;
export const SURFACE_TABLE_TENNIS_WOOD: 10;
export const SURFACE_VOLLEYBALL_HARDWOOD: 11;
export const SURFACE_BADMINTON_SYNTHETIC: 12;
export const SURFACE_BASEBALL_GRASS_DIRT: 13;
export const SURFACE_GOLF_FAIRWAY_GREEN: 14;

export const COLLISION_NONE: 0;
export const COLLISION_GROUND: 1;
export const COLLISION_NET_MESH: 2;
export const COLLISION_NET_CORD: 3;
export const COLLISION_NET_POST: 4;
export const COLLISION_BACKBOARD: 5;
export const COLLISION_RIM: 6;
export const COLLISION_GOAL_POST: 7;
export const COLLISION_CROSSBAR: 8;
export const COLLISION_WALL_GLASS: 9;
export const COLLISION_WALL_MESH: 10;

export const ROLLBACK_EVENT_BUFFERED_FUTURE: 0;
export const ROLLBACK_EVENT_DUPLICATE: 1;
export const ROLLBACK_EVENT_PREDICTION_MATCHED: 2;
export const ROLLBACK_EVENT_ROLLED_BACK: 3;
export const ROLLBACK_EVENT_OUT_OF_WINDOW: 4;
export const ROLLBACK_ATHLETE_STRIDE_F64: 10;
export const MASK_U64: bigint;

export type Vec3 = [number, number, number];
export type Vec3Q32 = [bigint, bigint, bigint];

export interface DecodedObsFlags {
  collision: number;
  bouncedGround: boolean;
  bounceInBounds: boolean;
  crossedNet: boolean;
  scoredSide: number;
  shotPoints: number;
  athleteStruck: number;
  sweetSpotStrike: boolean;
}

export interface WasmHardwareInfo {
  archId: number;
  simdTier: number;
  accelerator: number;
  preferredSoaTile: number;
  simd128Compiled: boolean;
}

export function hashToHex(value: bigint | number): string;
export function decodeObsFlags(flags: bigint | number): DecodedObsFlags;
export function loadAgonWasm(
  source: Uint8Array | ArrayBuffer | URL | string,
): Promise<AgonWasmModule>;

export class AgonWasmModule {
  readonly module: WebAssembly.Module;
  readonly instance: WebAssembly.Instance;
  readonly bytes: Uint8Array;
  readonly memory: WebAssembly.Memory;
  readonly abiVersion: number;
  readonly simd128Enabled: boolean;
  hardwareInfo(): WasmHardwareInfo;
  createWorld(opts?: {
    sportId?: number;
    surfaceId?: number;
    seed?: bigint | number;
    simHz?: number;
    athletesPerTeam?: number;
  }): AgonWasmWorld;
  createBatch(opts?: {
    sportId?: number;
    surfaceId?: number;
    worldCount?: number;
    baseSeed?: bigint | number;
    athletesPerTeam?: number;
  }): AgonWasmBatch;
  createRollback(opts?: {
    sportId?: number;
    surfaceId?: number;
    seed?: bigint | number;
    simHz?: number;
    athletesPerTeam?: number;
    localMask?: number;
    launchPos?: Vec3;
    launchVel?: Vec3;
    launchOmega?: Vec3;
  }): AgonWasmRollback;
  createRollbackRaw(opts?: {
    sportId?: number;
    surfaceId?: number;
    seed?: bigint | number;
    simHz?: number;
    athletesPerTeam?: number;
    localMask?: number;
    launchPosQ32?: Vec3Q32;
    launchVelQ32?: Vec3Q32;
    launchOmegaQ32?: Vec3Q32;
  }): AgonWasmRollback;
  createTennisRules(opts?: {
    bestOfSets?: number;
    tiebreakTarget?: number;
    finalSetTiebreak?: boolean;
  }): AgonWasmTennisRules;
  createPickleballRules(opts?: {
    rallyScoring?: boolean;
    doubles?: boolean;
    bestOf?: number;
    targetPoints?: number;
  }): AgonWasmPickleballRules;
}

export class AgonWasmWorld {
  readonly tick: bigint;
  readonly activeAthletes: number;
  reset(opts?: {
    sportId?: number;
    surfaceId?: number;
    seed?: bigint | number;
    simHz?: number;
    athletesPerTeam?: number;
  }): bigint;
  launchBall(pos: Vec3, vel: Vec3, omega: Vec3): bigint;
  setOrientation(ori: Vec3): bigint;
  launchBallRawQ32(posQ32: Vec3Q32, velQ32: Vec3Q32, omegaQ32: Vec3Q32): bigint;
  setInput(
    athleteIdx: number,
    moveX: number,
    moveZ: number,
    aimX?: number,
    aimZ?: number,
    shotType?: number,
    chargeHeld?: boolean,
    strikePressed?: boolean,
    divePressed?: boolean,
  ): void;
  clearInputs(): void;
  step(steps?: number): bigint;
  stateHash(): bigint;
  stateHashHex(): string;
  readBallPos(): Vec3;
  readBallPosInto<T extends number[] | Float64Array>(dst: T): T;
  readBallVel(): Vec3;
  readBallVelInto<T extends number[] | Float64Array>(dst: T): T;
  readBallOmega(): Vec3;
  readBallOmegaInto<T extends number[] | Float64Array>(dst: T): T;
  readObsFlags(): bigint;
  readBallPosQ32(): Vec3Q32;
  readBallVelQ32(): Vec3Q32;
  readAthletePos(athleteIdx: number): Vec3;
  evalContinuous(alpha: number): { pos: Vec3; vel: Vec3 };
  evalContinuousInto(
    alpha: number,
    dstPos: number[] | Float64Array,
    dstVel?: number[] | Float64Array | null,
  ): void;
  givePossession(athleteIdx: number): boolean;
  readonly ballCarrier: number;
  setAthletePose(athleteIdx: number, px: number, pz: number, vx?: number, vz?: number): boolean;
  soccerOffsideMask(attackingTeam: number, passerId: number): number;
  lastTeamFlags(): bigint;
  free(): void;
}

export class AgonWasmBatch {
  readonly len: number;
  launchFan(pos: Vec3, vel: Vec3, omega: Vec3): void;
  step(steps?: number): bigint;
  stateHash(): bigint;
  worldHash(worldIdx: number): bigint;
  soaDigestI64(): bigint;
  sumSpeedSq(): number;
  free(): void;
}

export class AgonWasmRollback {
  readonly windowSize: number;
  readonly currentFrame: bigint;
  readonly confirmedFrame: bigint;
  readonly totalRollbacks: bigint;
  readonly maxDepth: number;
  readonly outF64: Float64Array;
  readonly outU64: BigUint64Array;
  readonly outU32: Uint32Array;
  advanceLocal(
    athleteIdx: number,
    moveX: number,
    moveZ: number,
    aimX?: number,
    aimZ?: number,
    shotType?: number,
    chargeHeld?: boolean,
    strikePressed?: boolean,
    divePressed?: boolean,
  ): bigint;
  advanceLocalRaw(
    athleteIdx: number,
    moveXQ32: bigint | number,
    moveZQ32: bigint | number,
    aimXQ32?: bigint | number,
    aimZQ32?: bigint | number,
    shotType?: number,
    chargeHeld?: boolean,
    strikePressed?: boolean,
    divePressed?: boolean,
  ): bigint;
  receiveRemote(
    frame: bigint | number,
    athleteIdx: number,
    moveX: number,
    moveZ: number,
    aimX?: number,
    aimZ?: number,
    shotType?: number,
    chargeHeld?: boolean,
    strikePressed?: boolean,
    divePressed?: boolean,
  ): number;
  receiveRemoteRaw(
    frame: bigint | number,
    athleteIdx: number,
    moveXQ32: bigint | number,
    moveZQ32: bigint | number,
    aimXQ32?: bigint | number,
    aimZQ32?: bigint | number,
    shotType?: number,
    chargeHeld?: boolean,
    strikePressed?: boolean,
    divePressed?: boolean,
  ): number;
  syncOut(): number;
  evalContinuousInto(
    alpha: number,
    dstPos: number[] | Float64Array,
    dstVel?: number[] | Float64Array | null,
  ): boolean;
  confirmedHash(): bigint;
  stateHash(): bigint;
  hashAtFrame(frame: bigint | number): bigint;
  free(): void;
}

export class AgonWasmTennisRules {
  pointWon(team: number): bigint;
  serveLanding(posX: number, posZ: number, touchedNetCord?: boolean, footFault?: boolean): bigint;
  stateHash(): bigint;
  free(): void;
}

export class AgonWasmPickleballRules {
  step(ev: {
    kind: number;
    playerId?: number;
    team?: number;
    side?: number;
    inNvz?: boolean;
    inBounds?: boolean;
    faultReason?: number;
    posX?: number;
    posZ?: number;
  }): bigint;
  stateHash(): bigint;
  free(): void;
}
