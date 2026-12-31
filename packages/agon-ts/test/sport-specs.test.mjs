import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

import {
  B_VY, B_Y, OFFICIAL_DROP_TESTS, OBS_BOUNCE, SPORT_BASKETBALL, SPORT_PADEL,
  SPORT_PICKLEBALL, SPORT_SPECS, SPORT_TENNIS, SportWorldKernel,
} from '../src/index.js';

const cases = [
  [SPORT_TENNIS, 'melbourne_hard'],
  [SPORT_PADEL, 'padel_turf'],
  [SPORT_PICKLEBALL, 'pb_outdoor', 'outdoor'],
  [SPORT_PICKLEBALL, 'pb_indoor', 'indoor'],
  [SPORT_BASKETBALL, 'maple_hardwood'],
];

function dropHeight(sport, surface, variant) {
  const world = new SportWorldKernel(sport, surface, variant);
  const protocol = OFFICIAL_DROP_TESTS[sport];
  const radius = world.spec.ballRadius;
  const releaseOffset = protocol.release_to_top ? -radius : radius;
  const reboundOffset = protocol.rebound_to_top ? radius : -radius;
  world.launchBall(0, protocol.release_height_m + releaseOffset, -0.8, 0, 0, 0, 0, 0, 0);
  let bounced = false;
  let apex = 0;
  for (let tick = 0; tick < 4000; tick++) {
    world.step(1 / 1000);
    for (let i = 0, count = world.drainObservations(); i < count; i++) {
      if (world.obsCode[i] === OBS_BOUNCE) {
        assert.ok(!bounced, 'ball touched twice before measuring its first apex');
        bounced = true;
      }
    }
    if (bounced) {
      apex = Math.max(apex, world.ball[B_Y] + reboundOffset);
      if (world.ball[B_VY] < 0) return apex;
    }
  }
  assert.fail('No first-bounce apex');
}

test('Governing-body ball drops and playing-surface rebounds pass', (t) => {
  for (const [sport, court, variant] of cases) {
    const protocol = OFFICIAL_DROP_TESTS[sport];
    const official = dropHeight(sport, protocol.surface, variant);
    const playing = dropHeight(sport, court, variant);
    const unit = protocol.units === 'in' ? 0.0254 : 1;
    t.diagnostic(court + ': official ' + (official / unit).toFixed(6) +
      ', court ' + (playing / unit).toFixed(6) + ' ' + protocol.units);
    for (const [surface, height] of [[protocol.surface, official], [court, playing]]) {
      assert.ok(
        height >= protocol.rebound_min_m && height <= protocol.rebound_max_m,
        surface + ' ' + (variant ?? '') + ': ' + height + ' m outside the official band',
      );
    }
  }
});

test('Pickleball equipment and court are selected independently', () => {
  const world = new SportWorldKernel(SPORT_PICKLEBALL, 'pb_indoor', 'outdoor');
  assert.equal(world.spec.cd, 0.33);
  assert.equal(world.surface.id, 'pb_indoor');
  world.setSurface('rigid_plate');
  assert.equal(world.spec.cd, 0.33);
  world.setBallVariant('indoor');
  assert.equal(world.spec.cd, 0.45);
  assert.equal(world.surface.id, 'rigid_plate');
  assert.equal(new SportWorldKernel(SPORT_PICKLEBALL, 'pb_indoor').spec.cd, 0.45);
});

test('TOML sport specs match both generated engines', (t) => {
  const script = fileURLToPath(new URL('../../../tools/sync_sport_specs.py', import.meta.url));
  t.diagnostic(execFileSync('python3', [script, '--check'], { encoding: 'utf8' }).trim());
});

test('Generated presets replay deterministically', (t) => {
  for (const spec of SPORT_SPECS) {
    const surfaces = spec.index === SPORT_PICKLEBALL ? ['pb_outdoor', 'pb_indoor'] : [null];
    for (const surface of surfaces) {
      const simulate = () => {
        const world = new SportWorldKernel(spec.index, surface);
        world.launchBall(0, 2, 0.8, 0.25, -0.5, 3, -18, 0, 0);
        for (let i = 0; i < 240; i++) world.step();
        return world.stateHash();
      };
      const hash = simulate();
      assert.equal(hash, simulate());
      t.diagnostic(spec.id + ' ' + surface + ' ' + hash.toString(16));
    }
  }
});
