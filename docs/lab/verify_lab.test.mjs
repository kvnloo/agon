// SPDX-License-Identifier: AGPL-3.0-or-later
/**
 * Zero-dependency automated verification suite for the Agon v0.2.0
 * Interactive 8-Sport WebAssembly Trajectory Lab (`docs/lab/`).
 *
 * Run via:
 *   node --test docs/lab/verify_lab.test.mjs
 */

import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { loadAgonWasm } from './agon_wasm.mjs';
import {
  CANONICAL_BENCH_ORACLES,
  SIM_HZ_OPTIONS,
  SPORTS,
  runCanonicalOracleSport,
  simulateTrajectory,
} from './presets.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, '../..');
const LAB_WASM_PATH = path.join(__dirname, 'agon_wasm.wasm');
const LAB_JS_PATH = path.join(__dirname, 'agon_wasm.mjs');
const SRC_JS_PATH = path.join(REPO_ROOT, 'crates/agon-wasm/js/agon_wasm.mjs');
const TARGET_DIR = process.env.CARGO_TARGET_DIR || path.join(REPO_ROOT, 'target');
const BUILT_WASM_PATH = path.join(TARGET_DIR, 'wasm32-unknown-unknown/release/agon_wasm.wasm');

const labWasm = await loadAgonWasm(LAB_WASM_PATH);

test('1. Lab bundle hygiene: zero external runtime deps, zero local paths, synced wrapper & SIMD128 binary', async () => {
  const requiredFiles = [
    'index.html',
    'lab.css',
    'lab.mjs',
    'presets.mjs',
    'agon_wasm.mjs',
    'agon_wasm.wasm',
  ];
  for (const name of requiredFiles) {
    assert.ok(fs.existsSync(path.join(__dirname, name)), `Missing docs/lab/${name}`);
  }

  // Zero external script/stylesheet CDN dependencies or local path leaks
  for (const name of ['index.html', 'lab.css', 'lab.mjs', 'presets.mjs']) {
    const src = fs.readFileSync(path.join(__dirname, name), 'utf8');
    assert.equal(
      /(?:<script[^>]+src=["']https?:|<link[^>]+href=["']https?:|@import\s+url\(["']?https?:)/i.test(src),
      false,
      `docs/lab/${name} must not load external CDN scripts or stylesheets`,
    );
    assert.equal(
      /(\/Users\/|\/home\/|\/mnt\/)/.test(src),
      false,
      `docs/lab/${name} must not contain absolute local paths`,
    );
  }

  // Wrapper JS synced verbatim with crates/agon-wasm/js/agon_wasm.mjs
  const labJs = fs.readFileSync(LAB_JS_PATH, 'utf8');
  const srcJs = fs.readFileSync(SRC_JS_PATH, 'utf8');
  assert.equal(
    labJs,
    srcJs,
    'docs/lab/agon_wasm.mjs is out of sync with crates/agon-wasm/js/agon_wasm.mjs (run build.sh --sync-lab)',
  );

  // WASM binary integrity: 0 imports, SIMD128 enabled, zero embedded local paths
  assert.equal(WebAssembly.Module.imports(labWasm.module).length, 0, 'agon_wasm.wasm must have 0 imports');
  assert.equal(labWasm.simd128Enabled, true, 'docs/lab/agon_wasm.wasm must be compiled with +simd128');
  const rawLatin1 = Buffer.from(labWasm.bytes).toString('latin1');
  assert.equal(
    /\/(Users|home)\/[A-Za-z0-9._-]+\//.test(rawLatin1),
    false,
    'docs/lab/agon_wasm.wasm must not embed host local filesystem paths',
  );

  // If freshly built target WASM exists (always true in verify.sh), verify exact export + hash parity
  if (fs.existsSync(BUILT_WASM_PATH)) {
    const builtWasm = await loadAgonWasm(BUILT_WASM_PATH);
    assert.equal(labWasm.abiVersion, builtWasm.abiVersion, 'ABI version mismatch between docs/lab and built wasm');
    const labExports = WebAssembly.Module.exports(labWasm.module).map((e) => e.name).sort();
    const builtExports = WebAssembly.Module.exports(builtWasm.module).map((e) => e.name).sort();
    assert.deepEqual(
      labExports,
      builtExports,
      'Export table mismatch between docs/lab/agon_wasm.wasm and freshly built wasm (run build.sh --sync-lab)',
    );
    for (const sport of SPORTS) {
      const p = sport.presets[0];
      const rLab = simulateTrajectory(labWasm, { ...p, sportId: sport.id });
      const rBuilt = simulateTrajectory(builtWasm, { ...p, sportId: sport.id });
      assert.equal(
        rLab.primary.finalHashHex,
        rBuilt.primary.finalHashHex,
        `docs/lab/agon_wasm.wasm diverged from built wasm on ${sport.slug} (run build.sh --sync-lab)`,
      );
    }
  }
});

test('2. All 11 sports × 3 empirical presets (33 trajectories) are deterministic, finite, and physically valid', () => {
  assert.equal(SPORTS.length, 11, 'Expected all 11 Agon sports');
  const byKey = new Map();

  for (const sport of SPORTS) {
    assert.equal(sport.presets.length, 3, `Expected 3 presets for ${sport.slug}`);
    for (const preset of sport.presets) {
      const resA = simulateTrajectory(labWasm, { ...preset, sportId: sport.id });
      const resB = simulateTrajectory(labWasm, { ...preset, sportId: sport.id });
      assert.equal(
        resA.primary.finalHashHex,
        resB.primary.finalHashHex,
        `Non-deterministic hash on ${sport.slug}/${preset.id}`,
      );
      assert.match(resA.primary.finalHashHex, /^0x[0-9a-f]{16}$/);
      assert.ok(resA.primary.points.length >= 20);
      for (const pt of resA.primary.points) {
        assert.ok(
          Number.isFinite(pt.x) && Number.isFinite(pt.y) && Number.isFinite(pt.z) && Number.isFinite(pt.speed),
          `Non-finite sample on ${sport.slug}/${preset.id}`,
        );
      }
      assert.ok(
        resA.primary.hermiteMid.pos.every(Number.isFinite) &&
          resA.primary.hermiteMid.vel.every(Number.isFinite),
        `Non-finite Hermite continuous pose on ${sport.slug}/${preset.id}`,
      );
      byKey.set(`${sport.slug}/${preset.id}`, resA);
    }
  }

  // Sport-specific physical regime checks
  const clayTop = byKey.get('tennis_itf/clay_topspin');
  assert.ok(clayTop.aeroDelta.signedDeltaY < -0.1, `Tennis topspin must dip below ghost (${clayTop.aeroDelta.signedDeltaY})`);
  assert.ok(clayTop.primary.firstBounce?.inBounds, 'Tennis clay topspin must bounce in bounds');

  const grassSlice = byKey.get('tennis_itf/grass_slice');
  assert.ok(grassSlice.aeroDelta.signedDeltaY > 0.1, `Tennis grass slice must float above ghost (${grassSlice.aeroDelta.signedDeltaY})`);

  const pbDrop = byKey.get('pickleball_usapa_2026/third_shot_drop');
  assert.ok(pbDrop.primary.netClearanceY > 0.864, 'Pickleball drop must clear 0.864 m net');
  assert.ok(
    pbDrop.primary.firstBounce && pbDrop.primary.firstBounce.x > 0 && pbDrop.primary.firstBounce.x <= 2.13,
    `Pickleball 3rd-shot drop must land inside 2.13 m NVZ (got x=${pbDrop.primary.firstBounce?.x})`,
  );

  const banana = byKey.get('soccer_fifa/banana_free_kick');
  assert.ok(Math.abs(banana.aeroDelta.signedDeltaZ) > 0.75, `Soccer banana free kick must curve >0.75 m (${banana.aeroDelta.signedDeltaZ})`);

  const knuckle = byKey.get('soccer_fifa/knuckleball');
  assert.ok(Math.abs(knuckle.aeroDelta.signedDeltaZ) > 0.02, `Soccer knuckleball must flutter >0.02 m (${knuckle.aeroDelta.signedDeltaZ})`);

  const rimGear = byKey.get('basketball_nba_fiba/rim_gear_backspin');
  assert.ok((rimGear.primary.collisionCounts['Rim Torus'] || 0) >= 1, 'Basketball rim preset must impact Rim Torus');

  const padelGlass = byKey.get('padel_fip/back_glass_boast');
  assert.ok((padelGlass.primary.collisionCounts['Tempered Glass'] || 0) >= 1, 'Padel glass preset must hit Tempered Glass');

  const padelMesh = byKey.get('padel_fip/upper_mesh_damped');
  assert.ok((padelMesh.primary.collisionCounts['Wire Mesh'] || 0) >= 1, 'Padel mesh preset must hit Wire Mesh');

  const padelPor4 = byKey.get('padel_fip/por4_smash');
  const por4Last = padelPor4.primary.points[padelPor4.primary.points.length - 1];
  assert.equal(padelPor4.primary.collisionCounts['Tempered Glass'] || 0, 0, 'Por-4 smash must clear glass');
  assert.equal(padelPor4.primary.collisionCounts['Wire Mesh'] || 0, 0, 'Por-4 smash must clear mesh');
  assert.ok(por4Last.x > 10.0, `Por-4 smash must exit past x=10 m (got ${por4Last.x})`);

  const ttLoop = byKey.get('table_tennis_ittf/topspin_loop');
  assert.ok(
    ttLoop.primary.firstBounce && ttLoop.primary.firstBounce.x > 0 && ttLoop.primary.firstBounce.x <= 1.37,
    `Table tennis topspin loop must land on far half x <= 1.37 m (got ${ttLoop.primary.firstBounce?.x})`,
  );
  assert.ok(
    ttLoop.ghost.firstBounce && ttLoop.ghost.firstBounce.x > 1.37,
    `Table tennis zero-spin ghost must sail past x > 1.37 m (got ${ttLoop.ghost.firstBounce?.x})`,
  );

  const ttChop = byKey.get('table_tennis_ittf/backspin_chop');
  assert.ok(
    ttChop.aeroDelta.signedDeltaY > 0.02,
    `Table tennis backspin chop must exhibit positive airborne Magnus lift (got ${ttChop.aeroDelta.signedDeltaY})`,
  );

  const vbFloat = byKey.get('volleyball_fivb/float_serve');
  assert.ok(vbFloat.primary.netClearanceY > 2.43, 'Volleyball float serve must clear 2.43 m net');
  assert.ok(vbFloat.primary.firstBounce?.inBounds, 'Volleyball float serve must land in bounds');
  assert.ok(Math.abs(vbFloat.aeroDelta.signedDeltaZ) > 0.02, `Volleyball float serve must break >20 mm (${vbFloat.aeroDelta.signedDeltaZ})`);

  const vbJump = byKey.get('volleyball_fivb/jump_topspin');
  assert.ok(vbJump.primary.netClearanceY > 2.43, 'Volleyball jump serve must clear 2.43 m net');
  assert.ok(vbJump.aeroDelta.signedDeltaY < -0.1, 'Volleyball jump topspin must dive below zero-spin ghost');

  const vbUnder = byKey.get('volleyball_fivb/under_net_pass');
  assert.ok(vbUnder.primary.netClearanceY < 1.43, 'Volleyball under-net pass must pass beneath 1.43 m bottom edge');
  assert.equal(vbUnder.primary.collisionCounts['Net Mesh'] || 0, 0, 'Under-net pass must not collide with suspended net');

  const bdmClear = byKey.get('badminton_bwf/tartaglia_clear');
  assert.ok(bdmClear.primary.netClearanceY > 1.524, 'Badminton clear must clear 1.524 m BWF net');
  assert.ok(bdmClear.primary.firstBounce, 'Badminton clear must land within duration');
  const bdmAscent = bdmClear.primary.apex.x - bdmClear.launchPos[0];
  const bdmDescent = bdmClear.primary.firstBounce.x - bdmClear.primary.apex.x;
  assert.ok(bdmAscent > bdmDescent + 1.0, `Badminton clear must show Tartaglia asymmetry (${bdmAscent} vs ${bdmDescent})`);

  const bsbSsw = byKey.get('baseball_mlb/ssw_sinker');
  assert.ok(bsbSsw.aeroDelta.signedDeltaY < -0.08, `Baseball SSW 2-seam sinker must drop >80 mm below neutral-orientation ghost (${bsbSsw.aeroDelta.signedDeltaY})`);

  const bsbHr = byKey.get('baseball_mlb/statcast_barrel_hr');
  assert.ok(bsbHr.primary.firstBounce && bsbHr.primary.firstBounce.x > 115.0, `Baseball barrel HR must carry >115 m (got ${bsbHr.primary.firstBounce?.x})`);

  const golfDrv = byKey.get('golf_usga/pga_driver');
  const drvCarry = golfDrv.primary.firstBounce ? golfDrv.primary.firstBounce.x - golfDrv.launchPos[0] : 0;
  const ghostCarry = golfDrv.ghost.firstBounce ? golfDrv.ghost.firstBounce.x - golfDrv.launchPos[0] : 0;
  assert.ok(drvCarry > 230.0 && drvCarry < 278.0, `Golf PGA driver carry (${drvCarry.toFixed(1)} m) must be in [230, 278] m`);
  assert.ok(drvCarry > ghostCarry + 45.0, `Golf backspin drive (${drvCarry.toFixed(1)} m) must outcarry zero-spin (${ghostCarry.toFixed(1)} m) by >45 m`);
});

test('3. All 11 canonical 100,000-step native Rust determinism oracles match BIT-EXACT in docs/lab/agon_wasm.wasm', () => {
  assert.equal(CANONICAL_BENCH_ORACLES.length, 11);
  for (const entry of CANONICAL_BENCH_ORACLES) {
    const res = runCanonicalOracleSport(labWasm, entry, 100_000);
    assert.equal(
      res.hashHex,
      entry.expectedHash100k,
      `100k oracle mismatch for ${entry.slug}: got ${res.hashHex}, expected ${entry.expectedHash100k}`,
    );
    assert.equal(res.matched, true);
  }
});

test('4. Multi-rate clock (240/480/1000/2000 Hz) & sensitivity negative control', () => {
  const basePreset = SPORTS[0].presets[0];
  const seenHashes = new Set();
  for (const simHz of SIM_HZ_OPTIONS) {
    const res = simulateTrajectory(labWasm, { ...basePreset, sportId: 0, simHz, duration: 0.5 });
    assert.equal(res.primary.totalSteps, Math.round(0.5 * simHz));
    assert.match(res.primary.finalHashHex, /^0x[0-9a-f]{16}$/);
    seenHashes.add(res.primary.finalHashHex);
  }
  assert.ok(seenHashes.size === SIM_HZ_OPTIONS.length, 'Distinct simHz rates must produce distinct state hashes');

  // Negative control: perturbing spin by 1 rad/s must change the 64-bit FNV-1a hash
  const a = simulateTrajectory(labWasm, { ...basePreset, sportId: 0, duration: 0.5 });
  const b = simulateTrajectory(labWasm, { ...basePreset, sportId: 0, wz: basePreset.wz + 1, duration: 0.5 });
  assert.notEqual(a.primary.finalHashHex, b.primary.finalHashHex, '1 rad/s spin perturbation must change FNV-1a hash');
});
