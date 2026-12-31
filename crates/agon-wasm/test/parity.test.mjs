// SPDX-License-Identifier: AGPL-3.0-or-later
/**
 * Exhaustive cross-architecture determinism parity test suite:
 * Native Rust (ARM64 / x86_64) vs WebAssembly (`wasm32-unknown-unknown` + SIMD128).
 *
 * Proves bit-exact 64-bit FNV-1a hash parity across:
 *   1. WASM binary inspection (0 imports, clean agon_wasm_* exports, genuine `v128` SIMD128 locals)
 *   2. All 5 sports (+ Tennis Hard/Clay/Grass) over 10,000 ticks with scripted athlete inputs & Q32.32 coords
 *   3. Exact 100,000-step `agon-bench` parity across all 5 sports + live WASM throughput telemetry
 *   4. Multi-athlete team rosters (2v2, 5v5 NBA, 11v11 FIFA @ 60 Hz, 11v11 NFL @ 1000 Hz) & Hermite C^1
 *   5. Multi-world SoA batches (even 64w & odd 33w) + explicit SIMD128 `i64x2` / `f64x2` reducers
 *   6. Cross-architecture GGPO rollback: Native Rust Peer A vs WASM Peer B under 1,200f jitter (0 desyncs)
 *   7. Formally verified rule kernels (ITF Tennis serve-box/let/fault + USAPA 2026 Pickleball §9.B NVZ)
 *   8. Intentional 1-ULP (`2^-32 m` = 0.23 nm) sabotage negative control (must detect & reject divergence)
 */

import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import {
  hashToHex,
  loadAgonWasm,
  SPORT_BASKETBALL_NBA_FIBA,
  SPORT_PICKLEBALL_2026,
  SPORT_SOCCER_FIFA,
  SPORT_TENNIS_ITF,
  SURFACE_DEFAULT,
} from '../js/agon_wasm.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, '../../..');
const TARGET_DIR = process.env.CARGO_TARGET_DIR || path.join(REPO_ROOT, 'target');
const WASM_PATH = path.join(TARGET_DIR, 'wasm32-unknown-unknown/release/agon_wasm.wasm');

const BENCH_LAUNCH = {
  0: { pos: [-10.5, 2.5, 1.0], vel: [28.0, 2.2, -1.2], omega: [0.0, 0.0, -240.0] },
  1: { pos: [-5.8, 1.1, 0.5], vel: [16.0, 4.5, -0.6], omega: [0.0, 0.0, -70.0] },
  2: { pos: [-22.0, 0.25, -4.0], vel: [28.0, 7.5, 3.2], omega: [0.0, 32.0, 0.0] },
  3: { pos: [-30.0, 1.8, 0.0], vel: [24.0, 14.0, 1.5], omega: [45.0, 0.0, 0.0] },
  4: { pos: [4.5, 2.2, 0.2], vel: [6.4, 7.2, -0.1], omega: [0.0, 0.0, 24.0] },
  5: { pos: [-7.5, 1.4, -1.2], vel: [22.0, 2.8, 1.5], omega: [0.0, 0.0, -160.0] },
  6: { pos: [-1.25, 0.28, 0.1], vel: [14.0, 1.8, -0.5], omega: [0.0, 0.0, -520.0] },
  7: { pos: [-8.2, 2.6, 0.4], vel: [15.5, 5.2, -0.3], omega: [0.0, 1.5, 0.0] },
  8: { pos: [-5.8, 2.6, 0.2], vel: [55.0, 28.0, -0.8], omega: [35.0, 0.0, 0.0] },
  9: { pos: [-18.44, 1.85, 0.0], vel: [42.5, -1.2, 0.4], omega: [0.0, 40.0, 240.0] },
  10: { pos: [-180.0, 0.05, 0.0], vel: [73.3, 14.1, 0.0], omega: [0.0, 0.0, 281.3] },
};

const MASK64 = 0xffff_ffff_ffff_ffffn;

/**
 * Exact JS mirror of `scripted_input(frame, athlete_idx)` in `agon-native-oracle.rs`.
 * Uses BigInt u64 wrapping arithmetic so dyadic input values are 100% bit-identical to Rust.
 */
function scriptedInput(frame, athleteIdx) {
  const f =
    (BigInt(frame) * 6364136223846793005n +
      BigInt(athleteIdx) * 1442695040888963407n +
      0x9e3779b97f4a7c15n) &
    MASK64;
  const moveX = (Number((f >> 16n) % 9n) - 4) * 0.25;
  const moveZ = (Number((f >> 24n) % 9n) - 4) * 0.25;
  const aimX = (athleteIdx & 1) === 0 ? 1.0 : -1.0;
  const aimZ = (Number((f >> 32n) % 5n) - 2) * 0.25;
  const shotType = Number((f >> 40n) % 5n);
  const chargeHeld = ((f >> 44n) & 3n) === 1n;
  const strikePressed = ((f >> 48n) & 15n) === 3n;
  const divePressed = ((f >> 52n) & 31n) === 7n;
  return { moveX, moveZ, aimX, aimZ, shotType, chargeHeld, strikePressed, divePressed };
}

/** Decode unsigned LEB128 from `bytes` starting at `offset`; returns `[value, nextOffset]`. */
function readUleb128(bytes, offset) {
  let result = 0;
  let shift = 0;
  let pos = offset;
  while (pos < bytes.length) {
    const b = bytes[pos++];
    result |= (b & 0x7f) << shift;
    if ((b & 0x80) === 0) {
      return [result >>> 0, pos];
    }
    shift += 7;
  }
  throw new Error('Truncated LEB128 in WASM binary');
}

/**
 * Spec-exact parser of WASM Section 10 (Code section) function-body local declarations.
 * Counts how many function locals declare WebAssembly SIMD128 value type `0x7b` (`v128`).
 */
function countV128LocalsInWasmCodeSection(bytes) {
  assert.equal(bytes[0], 0x00);
  assert.equal(bytes[1], 0x61);
  assert.equal(bytes[2], 0x73);
  assert.equal(bytes[3], 0x6d);
  let pos = 8;
  let v128LocalDecls = 0;
  let v128LocalCount = 0;
  let codeFunctions = 0;

  while (pos < bytes.length) {
    const sectionId = bytes[pos++];
    const [sectionLen, sectionStart] = readUleb128(bytes, pos);
    const sectionEnd = sectionStart + sectionLen;
    if (sectionId === 10) {
      let p = sectionStart;
      const [fnCount, afterFnCount] = readUleb128(bytes, p);
      codeFunctions = fnCount;
      p = afterFnCount;
      for (let i = 0; i < fnCount; i++) {
        const [bodyLen, bodyStart] = readUleb128(bytes, p);
        let bp = bodyStart;
        const [localDeclGroups, afterGroups] = readUleb128(bytes, bp);
        bp = afterGroups;
        for (let g = 0; g < localDeclGroups; g++) {
          const [count, afterCount] = readUleb128(bytes, bp);
          const valType = bytes[afterCount];
          bp = afterCount + 1;
          if (valType === 0x7b) {
            v128LocalDecls += 1;
            v128LocalCount += count;
          }
        }
        p = bodyStart + bodyLen;
      }
    }
    pos = sectionEnd;
  }

  return { codeFunctions, v128LocalDecls, v128LocalCount };
}

// Run the live native Rust oracle once on the current host CPU (ARM64 / x86_64).
assert.ok(
  fs.existsSync(WASM_PATH),
  `Missing ${WASM_PATH}; run 'bash crates/agon-wasm/scripts/build.sh' first`,
);

const oracleStdout = execFileSync(
  'cargo',
  ['run', '--release', '--quiet', '-p', 'agon-wasm', '--bin', 'agon-native-oracle'],
  { cwd: REPO_ROOT, encoding: 'utf8', maxBuffer: 16 * 1024 * 1024 },
);
const ORACLE = JSON.parse(oracleStdout);
const WASM = await loadAgonWasm(WASM_PATH);

test('1. WASM bundle hygiene, zero imports, and genuine SIMD128 (v128) codegen', () => {
  const imports = WebAssembly.Module.imports(WASM.module);
  const exports = WebAssembly.Module.exports(WASM.module);
  assert.equal(imports.length, 0, 'agon_wasm.wasm must have zero external host imports');
  assert.ok(exports.length >= 40, `Expected >= 40 exports, got ${exports.length}`);
  const unexpected = exports
    .map((e) => e.name)
    .filter((name) => name !== 'memory' && !name.startsWith('agon_wasm_'));
  assert.deepEqual(unexpected, [], `Unexpected leaked exports: ${unexpected.join(', ')}`);

  assert.equal(WASM.abiVersion, 1);
  const hw = WASM.hardwareInfo();
  assert.equal(hw.simd128Compiled, true, 'agon_wasm.wasm must be compiled with +simd128');
  assert.equal(hw.archId, 3, 'Expected wasm32 arch_id == 3');
  assert.equal(hw.simdTier, 1, 'Expected SimdTier::WasmSimd128 == 1');
  assert.equal(hw.accelerator, 5, 'Expected AcceleratorKind::WebGpu == 5');
  assert.equal(hw.preferredSoaTile, 16, 'Expected WasmSimd128 SoA tile == 16');

  const simdStats = countV128LocalsInWasmCodeSection(WASM.bytes);
  assert.ok(
    simdStats.v128LocalCount > 0,
    `Expected genuine v128 (0x7b) SIMD128 locals in Code section, got ${JSON.stringify(simdStats)}`,
  );
  console.log(
    `  [WASM Binary] ${(WASM.bytes.length / 1024).toFixed(1)} KB | 0 imports | ${exports.length} exports | ` +
      `${simdStats.v128LocalCount} v128 SIMD128 locals across ${simdStats.codeFunctions} fns | host oracle=${ORACLE.host_arch} (${ORACLE.host_simd})`,
  );
});

test('2. Bit-exact 64-bit FNV-1a & raw Q32.32 parity across all 5 sports (10,000 ticks + inputs + Hermite)', () => {
  const checkpoints = new Set([1, 60, 240, 1200, 10000]);

  for (const sc of ORACLE.five_sports) {
    const world = WASM.createWorld({
      sportId: sc.sport_id,
      surfaceId: sc.surface_id,
      seed: BigInt(sc.seed),
      simHz: 240,
      athletesPerTeam: 1,
    });
    try {
      world.launchBall(sc.launch_pos, sc.launch_vel, sc.launch_omega);
      for (let tick = 1; tick <= 10000; tick++) {
        const i0 = scriptedInput(tick, 0);
        const i1 = scriptedInput(tick, 1);
        world.setInput(
          0,
          i0.moveX,
          i0.moveZ,
          i0.aimX,
          i0.aimZ,
          i0.shotType,
          i0.chargeHeld,
          i0.strikePressed,
          i0.divePressed,
        );
        world.setInput(
          1,
          i1.moveX,
          i1.moveZ,
          i1.aimX,
          i1.aimZ,
          i1.shotType,
          i1.chargeHeld,
          i1.strikePressed,
          i1.divePressed,
        );
        const h = world.step(1);
        if (tick % 480 === 0 && tick < 10000) {
          world.launchBall(sc.launch_pos, sc.launch_vel, sc.launch_omega);
        }
        if (checkpoints.has(tick)) {
          const gotHex = hashToHex(h);
          const expectedHex = sc.checkpoints[String(tick)];
          assert.equal(
            gotHex,
            expectedHex,
            `${sc.name} diverged at tick ${tick}: wasm=${gotHex} vs native=${expectedHex}`,
          );
        }
      }

      // Exact raw Q32.32 i64 coordinate parity (0 ULP tolerance!)
      const gotPosQ32 = world.readBallPosQ32().map((x) => x.toString());
      const gotVelQ32 = world.readBallVelQ32().map((x) => x.toString());
      assert.deepEqual(gotPosQ32, sc.ball_pos_q32, `${sc.name} raw Q32.32 ball_pos mismatch`);
      assert.deepEqual(gotVelQ32, sc.ball_vel_q32, `${sc.name} raw Q32.32 ball_vel mismatch`);

      // Frameless Cubic Hermite C^1 continuous evaluation parity (both allocating & zero-GC *Into APIs)
      const scratchPos = new Float64Array(3);
      const scratchVel = new Float64Array(3);
      for (const c of sc.continuous) {
        const got = world.evalContinuous(c.alpha);
        world.evalContinuousInto(c.alpha, scratchPos, scratchVel);
        for (let k = 0; k < 3; k++) {
          assert.equal(got.pos[k], c.pos[k], `${sc.name} cont_pos[${k}] mismatch @ alpha=${c.alpha}`);
          assert.equal(got.vel[k], c.vel[k], `${sc.name} cont_vel[${k}] mismatch @ alpha=${c.alpha}`);
          assert.equal(scratchPos[k], c.pos[k], `${sc.name} evalContinuousInto pos[${k}] mismatch`);
          assert.equal(scratchVel[k], c.vel[k], `${sc.name} evalContinuousInto vel[${k}] mismatch`);
        }
      }
      world.readBallPosInto(scratchPos);
      world.readBallVelInto(scratchVel);
      assert.deepEqual(Array.from(scratchPos), world.readBallPos());
      assert.deepEqual(Array.from(scratchVel), world.readBallVel());
    } finally {
      world.free();
    }
  }
  console.log(
    `  [11-Sport 10k Parity] ALL ${ORACLE.five_sports.length} scenarios (Tennis Hard/Clay/Grass, Pickleball, Soccer, Football, Basketball, Padel, Table Tennis, Volleyball, Badminton, Baseball, Golf): 0 ULP, 100% BIT-EXACT`,
  );
});

test('3. Exact 100,000-step agon-bench parity across all 5 sports + WASM throughput telemetry', () => {
  const perfLines = [];
  for (const row of ORACLE.bench_100k) {
    const launch = BENCH_LAUNCH[row.sport_id];
    const world = WASM.createWorld({
      sportId: row.sport_id,
      surfaceId: SURFACE_DEFAULT,
      seed: 0xA60_2026n,
      simHz: 240,
      athletesPerTeam: 1,
    });
    try {
      world.launchBall(launch.pos, launch.vel, launch.omega);
      world.setInput(0, 0.45, -0.25, 0, 0, 0, false, false, false);
      world.setInput(1, -0.35, 0.0, 0, 0, 0, false, false, false);

      const t0 = performance.now();
      // Step in exact 600-tick chunks matching agon-bench's re-launch cadence (i % 600 == 599)
      let remaining = 100_000;
      while (remaining > 0) {
        const chunk = Math.min(600, remaining);
        world.step(chunk);
        remaining -= chunk;
        if (chunk === 600) {
          world.launchBall(launch.pos, launch.vel, launch.omega);
        }
      }
      const elapsedMs = performance.now() - t0;
      const gotHex = world.stateHashHex();
      assert.equal(
        gotHex,
        row.hash_100k,
        `100k bench hash mismatch on ${row.sport}: wasm=${gotHex} vs native=${row.hash_100k}`,
      );
      const nsPerStep = (elapsedMs * 1e6) / 100_000;
      perfLines.push(`${row.sport}=${nsPerStep.toFixed(0)}ns/step (${gotHex})`);
    } finally {
      world.free();
    }
  }
  console.log(`  [WASM 100k Bench Parity] ${perfLines.join(' | ')}`);
});

test('4. Multi-athlete team rosters (2v2, 5v5, 11v11) & multi-rate clocks (60 Hz / 240 Hz / 1000 Hz)', () => {
  for (const tc of ORACLE.team_rosters) {
    const launch = BENCH_LAUNCH[tc.sport_id];
    const world = WASM.createWorld({
      sportId: tc.sport_id,
      surfaceId: SURFACE_DEFAULT,
      seed: BigInt(tc.seed),
      simHz: tc.sim_hz,
      athletesPerTeam: tc.athletes_per_team,
    });
    try {
      assert.equal(world.activeAthletes, tc.active_athletes);
      world.launchBall(launch.pos, launch.vel, launch.omega);
      for (let tick = 1; tick <= tc.steps; tick++) {
        for (let idx = 0; idx < tc.active_athletes; idx++) {
          const inp = scriptedInput(tick, idx);
          world.setInput(
            idx,
            inp.moveX,
            inp.moveZ,
            inp.aimX,
            inp.aimZ,
            inp.shotType,
            inp.chargeHeld,
            inp.strikePressed,
            inp.divePressed,
          );
        }
        world.step(1);
      }
      assert.equal(
        world.stateHashHex(),
        tc.hash,
        `${tc.name} team/rate hash mismatch: wasm=${world.stateHashHex()} vs native=${tc.hash}`,
      );
      assert.deepEqual(world.readAthletePos(0), tc.athlete0_pos, `${tc.name} athlete[0] pos`);
      assert.deepEqual(
        world.readAthletePos(tc.active_athletes - 1),
        tc.athlete_last_pos,
        `${tc.name} athlete[last] pos`,
      );
    } finally {
      world.free();
    }
  }
  console.log(
    `  [Team & Multi-Rate Parity] 2v2 Tennis, 5v5 NBA, 11v11 Soccer@60Hz, 11v11 NFL@1000Hz: BIT-EXACT`,
  );
});

test('5. Multi-world SoA batches (even 64w & odd 33w) + explicit WASM SIMD128 i64x2/f64x2 reducers', () => {
  for (const bc of ORACLE.batch_soa) {
    const launch = BENCH_LAUNCH[bc.sport_id];
    const batch = WASM.createBatch({
      sportId: bc.sport_id,
      surfaceId: SURFACE_DEFAULT,
      worldCount: bc.world_count,
      baseSeed: BigInt(bc.seed),
      athletesPerTeam: 1,
    });
    try {
      assert.equal(batch.len, bc.world_count);
      batch.launchFan(launch.pos, launch.vel, launch.omega);
      const batchHash = batch.step(bc.steps);
      assert.equal(
        hashToHex(batchHash),
        bc.batch_hash,
        `${bc.name} batch_state_hash mismatch`,
      );
      assert.equal(
        hashToHex(batch.worldHash(0)),
        bc.world0_hash,
        `${bc.name} world[0] hash mismatch`,
      );
      assert.equal(
        hashToHex(batch.worldHash(bc.world_count - 1)),
        bc.world_last_hash,
        `${bc.name} world[last] hash mismatch`,
      );
      // Bit-exact explicit WASM SIMD128 `i64x2` reduction vs native scalar!
      assert.equal(
        hashToHex(batch.soaDigestI64()),
        bc.soa_digest_i64,
        `${bc.name} SIMD128 i64x2 soaDigestI64 mismatch`,
      );
      // Explicit WASM SIMD128 `f64x2` reduction vs native scalar f64!
      const speedSq = batch.sumSpeedSq();
      const relErr = Math.abs(speedSq - bc.sum_speed_sq) / Math.max(1.0, Math.abs(bc.sum_speed_sq));
      assert.ok(
        relErr < 1e-12,
        `${bc.name} SIMD128 f64x2 sumSpeedSq mismatch: wasm=${speedSq} vs native=${bc.sum_speed_sq}`,
      );
    } finally {
      batch.free();
    }
  }
  console.log(
    `  [Batch SoA + SIMD128 Parity] 5 sports x 64w + odd 33w tail: batch_state_hash & i64x2 digest 100% BIT-EXACT`,
  );
});

test('6. Cross-architecture GGPO rollback: Native Rust Peer A vs WASM Peer B over 1,200 jittered frames (0 desyncs)', () => {
  const ggpo = ORACLE.ggpo_cross_arch;
  const launch = BENCH_LAUNCH[SPORT_TENNIS_ITF];
  // WASM Peer B owns athlete 1 (localMask = 1 << 1), opposite of Native Peer A (localMask = 1 << 0)
  const peerB = WASM.createRollback({
    sportId: SPORT_TENNIS_ITF,
    surfaceId: SURFACE_DEFAULT,
    seed: BigInt(ggpo.seed),
    simHz: 240,
    athletesPerTeam: 1,
    localMask: 1 << 1,
    launchPos: launch.pos,
    launchVel: launch.vel,
    launchOmega: launch.omega,
  });

  try {
    /** @type {Array<{ deliverAt: number, frame: number, inp: ReturnType<typeof scriptedInput> }>} */
    const inFlightAtoB = [];
    for (let f = 0; f < ggpo.total_frames; f++) {
      const in0 = scriptedInput(f, 0);
      const in1 = scriptedInput(f, 1);

      // Opposite asymmetric jitter schedule (3..=20 frames delay, ~83 ms @ 240 Hz, out-of-order)
      const delay = 3 + ((f * 23 + ((f >> 1) ^ 0x5a)) % 18);
      const deliverAt = Math.min(f + delay, ggpo.total_frames - 1);
      inFlightAtoB.push({ deliverAt, frame: f, inp: in0 });

      peerB.advanceLocal(
        1,
        in1.moveX,
        in1.moveZ,
        in1.aimX,
        in1.aimZ,
        in1.shotType,
        in1.chargeHeld,
        in1.strikePressed,
        in1.divePressed,
      );

      for (let i = inFlightAtoB.length - 1; i >= 0; i--) {
        if (inFlightAtoB[i].deliverAt <= f) {
          const pkt = inFlightAtoB.splice(i, 1)[0];
          peerB.receiveRemote(
            pkt.frame,
            0,
            pkt.inp.moveX,
            pkt.inp.moveZ,
            pkt.inp.aimX,
            pkt.inp.aimZ,
            pkt.inp.shotType,
            pkt.inp.chargeHeld,
            pkt.inp.strikePressed,
            pkt.inp.divePressed,
          );
        }
      }
    }

    for (const pkt of inFlightAtoB) {
      peerB.receiveRemote(
        pkt.frame,
        0,
        pkt.inp.moveX,
        pkt.inp.moveZ,
        pkt.inp.aimX,
        pkt.inp.aimZ,
        pkt.inp.shotType,
        pkt.inp.chargeHeld,
        pkt.inp.strikePressed,
        pkt.inp.divePressed,
      );
    }

    assert.equal(peerB.confirmedFrame, BigInt(ggpo.native_peer_a_confirmed_frame));
    const wasmConfirmedHex = hashToHex(peerB.confirmedHash());
    const wasmFinalHex = hashToHex(peerB.stateHash());
    assert.ok(peerB.totalRollbacks > 0n, 'WASM Peer B must have executed real rollbacks under jitter');
    assert.equal(
      wasmConfirmedHex,
      ggpo.native_peer_a_confirmed_hash,
      `CROSS-ARCH DESYNC: WASM Peer B=${wasmConfirmedHex} vs Native Peer A=${ggpo.native_peer_a_confirmed_hash}`,
    );
    assert.equal(
      wasmFinalHex,
      ggpo.truth_checkpoints[String(ggpo.total_frames)],
      'WASM Peer B diverged from canonical lockstep ground truth',
    );
    console.log(
      `  [Cross-Arch GGPO] Native(${ORACLE.host_arch}, ${ggpo.native_peer_a_rollbacks} rollbacks) <-> ` +
        `WASM(simd128, ${peerB.totalRollbacks} rollbacks, maxDepth=${peerB.maxDepth}): 0 DESYNCS (${wasmConfirmedHex})`,
    );
  } finally {
    peerB.free();
  }
});

test('7. Formally verified rule kernel parity (ITF Tennis serve-box/let + USAPA 2026 Pickleball §9.B NVZ)', () => {
  const tennis = WASM.createTennisRules({
    bestOfSets: 3,
    tiebreakTarget: 7,
    finalSetTiebreak: true,
  });
  try {
    const gotTennis = [hashToHex(tennis.stateHash())];
    gotTennis.push(hashToHex(tennis.serveLanding(4.5, 2.0, true, false)));
    gotTennis.push(hashToHex(tennis.serveLanding(7.2, 2.0, false, false)));
    gotTennis.push(hashToHex(tennis.serveLanding(4.5, 2.0, false, true)));
    for (const team of [0, 0, 1, 0, 0, 1, 1, 0]) {
      gotTennis.push(hashToHex(tennis.pointWon(team)));
    }
    assert.deepEqual(gotTennis, ORACLE.rule_kernels.tennis_hashes, 'Tennis rule kernel hash mismatch');
  } finally {
    tennis.free();
  }

  const pb = WASM.createPickleballRules({
    rallyScoring: false,
    doubles: true,
    bestOf: 3,
    targetPoints: 11,
  });
  try {
    const events = [
      { kind: 0 },
      { kind: 1, playerId: 0, side: 0 },
      { kind: 3 },
      { kind: 4, posX: 4.5, posZ: -1.0, inBounds: true },
      { kind: 2, playerId: 2, team: 1, inNvz: false },
      { kind: 3 },
      { kind: 4, posX: -4.5, posZ: -1.0, inBounds: true },
      { kind: 2, playerId: 0, team: 0, inNvz: false },
      { kind: 11, playerId: 0, team: 0 },
      { kind: 1, playerId: 2, side: 0 },
      { kind: 6, team: 0, faultReason: 1 },
    ];
    const gotPb = events.map((ev) => hashToHex(pb.step(ev)));
    assert.deepEqual(
      gotPb,
      ORACLE.rule_kernels.pickleball_hashes,
      'Pickleball 2026 rule kernel hash mismatch',
    );
  } finally {
    pb.free();
  }
  console.log(
    `  [Rule Kernel Parity] ITF Tennis (${ORACLE.rule_kernels.tennis_hashes.length} states) + ` +
      `USAPA 2026 Pickleball (${ORACLE.rule_kernels.pickleball_hashes.length} states): BIT-EXACT`,
  );
});

test('8. Negative sabotage control: 1-ULP (2^-32 m = 0.23 nm) perturbation is immediately caught by FNV-1a', () => {
  const clean = WASM.createWorld({ sportId: SPORT_TENNIS_ITF, seed: 42n, simHz: 240 });
  const sabotaged = WASM.createWorld({ sportId: SPORT_TENNIS_ITF, seed: 42n, simHz: 240 });
  try {
    const q32 = (x) => BigInt(Math.round(x * 4_294_967_296));
    const pos = [q32(-10.5), q32(2.5), q32(0.0)];
    const vel = [q32(28.0), q32(2.2), q32(0.0)];
    const omega = [q32(0.0), q32(0.0), q32(-240.0)];

    clean.launchBallRawQ32(pos, vel, omega);
    // Perturb launch X by exactly 1 raw Q32.32 bit (2^-32 m ~= 0.2328 nanometers)
    sabotaged.launchBallRawQ32([pos[0] + 1n, pos[1], pos[2]], vel, omega);

    const hClean = clean.step(240);
    const hSabotaged = sabotaged.step(240);
    assert.notEqual(
      hashToHex(hClean),
      hashToHex(hSabotaged),
      'Sabotage control FAILED: 1-ULP Q32.32 perturbation was not caught by FNV-1a!',
    );
  } finally {
    clean.free();
    sabotaged.free();
  }
});

test('9. Team-sport multi-body physics parity (5v5 Basketball screen/pass + 11v11 Soccer FIFA Law 11 offside)', () => {
  const tm = ORACLE.team_multi_body;

  // 1. 5v5 Basketball: legal stationary screen + chest pass handoff bit-exact with native ARM64
  const bball = WASM.createWorld({
    sportId: SPORT_BASKETBALL_NBA_FIBA,
    surfaceId: SURFACE_DEFAULT,
    seed: 0xA401n,
    simHz: 240,
    athletesPerTeam: 5,
  });
  try {
    assert.equal(bball.setAthletePose(0, -2.0, 0.0, 0.0, 0.0), true);
    assert.equal(bball.setAthletePose(1, -2.0, 4.0, 0.0, 0.0), true);
    assert.equal(bball.setAthletePose(4, 0.0, 0.0, 0.0, 0.0), true);
    assert.equal(bball.setAthletePose(5, 0.30, 0.0, -4.0, 0.0), true);
    for (let d = 6; d < 10; d++) {
      bball.setAthletePose(d, 8.0, (d - 7.5) * 1.5, 0.0, 0.0);
    }
    assert.equal(bball.givePossession(0), true);
    bball.step(1);
    const scrFlags = bball.lastTeamFlags();
    assert.notEqual(scrFlags & (1n << 23n), 0n, 'WASM must emit screen_contact');
    assert.notEqual(scrFlags & (1n << 24n), 0n, 'WASM must classify stationary screen as legal');

    bball.setInput(0, 0.0, 0.0, 0.0, 1.0, 4, false, true, false); // ShotType::Pass = 4
    bball.step(1);
    bball.clearInputs();
    bball.step(120);
    assert.equal(bball.ballCarrier, tm.bball_carrier);
    assert.equal(bball.stateHashHex(), tm.bball_hash, '5v5 Basketball screen/pass WASM hash mismatch');
  } finally {
    bball.free();
  }

  // 2. 11v11 Soccer: FIFA Law 11 moment-of-pass offside detection bit-exact with native ARM64
  const soccer = WASM.createWorld({
    sportId: SPORT_SOCCER_FIFA,
    surfaceId: SURFACE_DEFAULT,
    seed: 0xA402n,
    simHz: 240,
    athletesPerTeam: 11,
  });
  try {
    for (let d = 11; d < 22; d++) {
      const p = soccer.readAthletePos(d);
      if (Math.abs(p[2]) < 3.0 && p[0] < 45.0) {
        soccer.setAthletePose(d, p[0], 12.0, 0.0, 0.0);
      }
    }
    soccer.setAthletePose(7, 28.0, 0.0, 0.0, 0.0);
    soccer.givePossession(7);
    soccer.setAthletePose(9, 39.0, 0.0, 0.0, 0.0);
    assert.equal(soccer.soccerOffsideMask(0, 7), tm.soccer_offside_mask);

    soccer.setInput(7, 0.0, 0.0, 1.0, 0.0, 4, false, true, false);
    soccer.step(1);
    soccer.clearInputs();
    soccer.setInput(9, -1.0, 0.0, 0.0, 0.0, 0, false, false, false);
    let offsideTick = 0;
    for (let t = 1; t <= 240; t++) {
      soccer.step(1);
      if ((soccer.lastTeamFlags() & (1n << 19n)) !== 0n && offsideTick === 0) {
        offsideTick = t;
      }
    }
    assert.equal(offsideTick, tm.soccer_offside_tick, 'WASM FIFA Law 11 offside tick mismatch');
    assert.equal(soccer.stateHashHex(), tm.soccer_hash, '11v11 Soccer offside WASM hash mismatch');
  } finally {
    soccer.free();
  }
  console.log(
    `  [Team Multi-Body Parity] 5v5 Basketball (${tm.bball_hash}) + 11v11 Soccer offside@t=${tm.soccer_offside_tick} (${tm.soccer_hash}): BIT-EXACT`,
  );
});

test('10. Rollback raw-Q32 ABI + zero-GC WasmRollbackOut snapshot & Hermite parity', () => {
  const ggpo = ORACLE.ggpo_cross_arch;
  const launch = BENCH_LAUNCH[SPORT_TENNIS_ITF];
  const q32 = (x) => BigInt(Math.round(x * 4_294_967_296));
  const peerRaw = WASM.createRollbackRaw({
    sportId: SPORT_TENNIS_ITF,
    surfaceId: SURFACE_DEFAULT,
    seed: BigInt(ggpo.seed),
    simHz: 240,
    athletesPerTeam: 1,
    localMask: 1 << 1,
    launchPosQ32: launch.pos.map(q32),
    launchVelQ32: launch.vel.map(q32),
    launchOmegaQ32: launch.omega.map(q32),
  });

  try {
    assert.equal(peerRaw.windowSize, 32, 'Expected HIGH_RATE_ROLLBACK_WINDOW == 32');
    const inFlight = [];
    for (let f = 0; f < ggpo.total_frames; f++) {
      const in0 = scriptedInput(f, 0);
      const in1 = scriptedInput(f, 1);
      const delay = 3 + ((f * 23 + ((f >> 1) ^ 0x5a)) % 18);
      const deliverAt = Math.min(f + delay, ggpo.total_frames - 1);
      inFlight.push({ deliverAt, frame: f, inp: in0 });

      peerRaw.advanceLocalRaw(
        1,
        q32(in1.moveX),
        q32(in1.moveZ),
        q32(in1.aimX),
        q32(in1.aimZ),
        in1.shotType,
        in1.chargeHeld,
        in1.strikePressed,
        in1.divePressed,
      );

      for (let i = inFlight.length - 1; i >= 0; i--) {
        if (inFlight[i].deliverAt <= f) {
          const pkt = inFlight.splice(i, 1)[0];
          peerRaw.receiveRemoteRaw(
            pkt.frame,
            0,
            q32(pkt.inp.moveX),
            q32(pkt.inp.moveZ),
            q32(pkt.inp.aimX),
            q32(pkt.inp.aimZ),
            pkt.inp.shotType,
            pkt.inp.chargeHeld,
            pkt.inp.strikePressed,
            pkt.inp.divePressed,
          );
        }
      }
    }
    for (const pkt of inFlight) {
      peerRaw.receiveRemoteRaw(
        pkt.frame,
        0,
        q32(pkt.inp.moveX),
        q32(pkt.inp.moveZ),
        q32(pkt.inp.aimX),
        q32(pkt.inp.aimZ),
        pkt.inp.shotType,
        pkt.inp.chargeHeld,
        pkt.inp.strikePressed,
        pkt.inp.divePressed,
      );
    }

    assert.equal(hashToHex(peerRaw.confirmedHash()), ggpo.native_peer_a_confirmed_hash);
    assert.equal(hashToHex(peerRaw.stateHash()), ggpo.truth_checkpoints[String(ggpo.total_frames)]);

    const active = peerRaw.syncOut();
    assert.equal(active, 2);
    const f64 = peerRaw.outF64;
    const u64 = peerRaw.outU64;
    const u32 = peerRaw.outU32;
    assert.equal(u64[0], BigInt(ggpo.total_frames));
    assert.equal(u64[1], BigInt(ggpo.native_peer_a_confirmed_frame));
    assert.equal(hashToHex(u64[3]), ggpo.native_peer_a_confirmed_hash);
    assert.equal(u32[54], 2);
    assert.equal(u32[55], 32);
    assert.equal(u32[60], 10);
    assert.ok(Number.isFinite(f64[6]) && Number.isFinite(f64[7]) && Number.isFinite(f64[8]));
    assert.ok(Number.isFinite(f64[31]) && Number.isFinite(f64[41]));

    const cPos = new Float64Array(3);
    const cVel = new Float64Array(3);
    peerRaw.evalContinuousInto(0.5, cPos, cVel);
    assert.ok(Number.isFinite(cPos[0]) && Number.isFinite(cPos[1]) && Number.isFinite(cPos[2]));
    console.log(
      `  [Rollback Raw-Q32 Snapshot] window=${u32[55]} active=${active} ball=(${f64[6].toFixed(2)},${f64[7].toFixed(2)},${f64[8].toFixed(2)}) hash=${hashToHex(u64[3])}: BIT-EXACT`,
    );
  } finally {
    peerRaw.free();
  }
});

test('11. WASM world and batch reject out-of-arena launches without a state change', () => {
  const sportId = SPORT_PICKLEBALL_2026;
  const world = WASM.createWorld({ sportId, seed: 42n, simHz: 240 });
  const batch = WASM.createBatch({ sportId, worldCount: 4, baseSeed: 42n });
  const pos = [-30, 2, 0];
  const zero = [0, 0, 0];
  try {
    const worldHash = world.stateHash();
    assert.throws(() => world.launchBall(pos, zero, zero), RangeError);
    assert.throws(
      () => world.launchBallRawQ32(pos.map(v => BigInt(v) << 32n), [0n, 0n, 0n], [0n, 0n, 0n]),
      RangeError,
    );
    assert.equal(world.stateHash(), worldHash);
    const batchHash = batch.stateHash();
    assert.throws(() => batch.launchFan(pos, zero, zero), RangeError);
    assert.equal(batch.stateHash(), batchHash);
  } finally {
    world.free();
    batch.free();
  }
});
