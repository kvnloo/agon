// Zero-GC Hot-Loop Contract Test
// Enforces that SportWorldKernel.step() and all physics helpers NEVER allocate objects,
// arrays, closures, or strings on the 240 Hz hot path.

import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
import {
  SportWorldKernel,
  FIXED_DT,
  FixedStepLoop,
  FrametimeRingBuffer,
} from '../src/index.js';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const worldSrc = fs.readFileSync(path.join(__dirname, '../src/world.js'), 'utf8');

test('Static hot-loop audit: zero allocations inside step() and physics helpers', () => {
  const start = worldSrc.indexOf('step(dt = FIXED_DT)');
  const end = worldSrc.indexOf('stateHash()');
  assert.ok(start > 0 && end > start, 'Could not locate hot-loop span in world.js');
  const hotCode = worldSrc.slice(start, end);

  const banned = [
    { name: 'new keyword', re: /\bnew\s+[A-Z]/ },
    { name: 'array HOF (.map/.filter/.reduce/.forEach)', re: /\.(map|filter|reduce|forEach|slice|splice|concat)\s*\(/ },
    { name: 'template literal', re: /`/ },
    { name: 'object literal return', re: /return\s*\{/ },
    { name: 'array literal allocation', re: /=\s*\[[^\]]*\]/ },
    { name: 'arrow closure inside hot loop', re: /=>/ },
  ];

  for (const rule of banned) {
    const m = hotCode.match(rule.re);
    assert.equal(m, null, `Hot-loop violation (${rule.name}): matched "${m?.[0]}"`);
  }
});

test('Runtime 240 Hz FixedStepLoop + FrametimeRingBuffer zero-stall benchmark (24,000 steps)', () => {
  const ring = new FrametimeRingBuffer({ capacity: 4096, budgetMs: 1000 / 120 });
  const loop = new FixedStepLoop({ stepHz: 240, maxSubsteps: 8, ring });
  const world = new SportWorldKernel(0);
  const stepFn = (dt) => world.step(dt);

  for (let i = 0; i < 4000; i++) world.step(FIXED_DT);

  const t0 = performance.now();
  for (let f = 0; f < 12000; f++) {
    loop.update(1000 / 120, stepFn);
    world.drainObservations();
  }
  const elapsedMs = performance.now() - t0;
  const nsPerStep = (elapsedMs * 1e6) / 24000;
  console.log(`  [agon-ts hot-loop] 24,000 240Hz steps in ${elapsedMs.toFixed(2)} ms (${nsPerStep.toFixed(0)} ns/step)`);
  assert.ok(elapsedMs < 250, `Hot loop too slow: ${elapsedMs.toFixed(2)} ms for 24k steps`);
});
