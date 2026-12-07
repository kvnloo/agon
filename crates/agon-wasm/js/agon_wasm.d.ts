// SPDX-License-Identifier: AGPL-3.0-or-later

export const SPORT_TENNIS_ITF: 0;
export const SPORT_PICKLEBALL_2026: 1;
export const SPORT_SOCCER_FIFA: 2;
export const SPORT_FOOTBALL_NFL: 3;
export const SPORT_BASKETBALL_NBA_FIBA: 4;
export const SPORT_PADEL_FIP: 5;
export const SPORT_TABLE_TENNIS_ITTF: 6;
export const SPORT_VOLLEYBALL_FIVB: 7;

export const SURFACE_DEFAULT: 255;
export const SURFACE_TENNIS_HARD: 0;
export const SURFACE_TENNIS_CLAY: 1;
export const SURFACE_TENNIS_GRASS: 2;
export const SURFACE_PADEL_TURF: 9;
export const SURFACE_TABLE_TENNIS_WOOD: 10;
export const SURFACE_VOLLEYBALL_HARDWOOD: 11;

export const ROLLBACK_EVENT_BUFFERED_FUTURE: 0;
export const ROLLBACK_EVENT_DUPLICATE: 1;
export const ROLLBACK_EVENT_PREDICTION_MATCHED: 2;
export const ROLLBACK_EVENT_ROLLED_BACK: 3;
export const ROLLBACK_EVENT_OUT_OF_WINDOW: 4;

export type Vec3 = [number, number, number];
export type Vec3Q32 = [bigint, bigint, bigint];

export interface WasmHardwareInfo {
  archId: number;
  simdTier: number;
  accelerator: number;
  preferredSoaTile: number;
  simd128Compiled: boolean;
}

export function hashToHex(value: bigint | number): string;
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
  readonly currentFrame: bigint;
  readonly confirmedFrame: bigint;
  readonly totalRollbacks: bigint;
  readonly maxDepth: number;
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
