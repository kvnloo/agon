import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

import {
  B_VY, B_VZ, B_Y, OBS_BOUNCE, PHYSICAL_SPECS, SPORT_PICKLEBALL, SPORT_TENNIS,
  SportWorldKernel, contactPaddle, contactRacket,
} from '../src/index.js';

test('Tennis bounces lose more energy at match speed and grip oblique spin', () => {
  for (const surface of ['rigid_plate', 'melbourne_hard', 'roland_clay', 'wimbledon_grass']) {
    const bounce = (speed, forward = 0, spin = 0) => {
      const world = new SportWorldKernel(SPORT_TENNIS, surface);
      world.pointResolved = 1;
      world.launchBall(0, world.spec.ballRadius + 0.001, 5, 0, -speed, -forward, spin, 0, 0);
      world.step(1 / 1000);
      const count = world.drainObservations();
      const i = world.obsCode.subarray(0, count).indexOf(OBS_BOUNCE);
      assert.ok(i >= 0, surface);
      const vy = world.ball[B_VY];
      return { normalEnergyRatio: (vy / world.obsData[i * 4 + 3]) ** 2,
        forward: -world.ball[B_VZ], vy };
    };
    assert.ok(Math.max(bounce(20).normalEnergyRatio, bounce(25).normalEnergyRatio) <
      Math.min(bounce(5).normalEnergyRatio, bounce(7).normalEnergyRatio), surface);
    if (surface === 'rigid_plate') continue;
    const top = bounce(8, 12, -200);
    const back = bounce(8, 12, 200);
    assert.ok(top.forward > back.forward && back.forward > 0, surface);
    assert.ok(top.vy / top.forward < back.vy / back.forward, surface);
  }
});

test('Pickleball topspin dips and backspin rises less than symmetric lift', () => {
  for (const variant of ['outdoor', 'indoor']) {
    for (const direction of [-1, 1]) {
      const flight = (spin, backspinScale, magnusScale) => {
        const world = new SportWorldKernel(SPORT_PICKLEBALL, null, variant);
        world.pointResolved = 1;
        world.spec = { ...world.spec, magnusScale,
          backspinClScale: backspinScale ?? world.spec.backspinClScale };
        world.launchBall(0, 2.5, 4 * direction, 0, 1, -13 * direction, spin * direction, 0, 0);
        for (let step = 0; step < 200; step++) world.step(1 / 1000);
        return { height: world.ball[B_Y], vy: world.ball[B_VY] };
      };
      const top = flight(-130, null, 1);
      const symmetricTop = flight(-130, 1, 0.65);
      const back = flight(130, null, 1);
      const symmetricBack = flight(130, 1, 0.65);
      const noLift = flight(130, 1, 0);
      for (const axis of ['height', 'vy']) {
        assert.ok(top[axis] < symmetricTop[axis], variant);
        assert.ok(noLift[axis] < back[axis] && back[axis] < symmetricBack[axis], variant);
      }
    }
  }
});

test('Centered implement impact conserves momentum and dissipates energy', () => {
  const velocity = [-10, 0, 0];
  const swing = [20, 8, 0];
  const spin = [0, 0, 0];
  const normal = [2, 0, 0];
  const transfers = [];
  for (const [sport, contact, forward] of [
    [PHYSICAL_SPECS.tennis_itf, contactRacket, 31.85],
    [PHYSICAL_SPECS.pickleball_usapa_2026, contactPaddle, 31.25],
  ]) {
    const ball = sport.balls.default;
    const face = sport.contact;
    const result = contact(ball, velocity, spin, swing, normal);
    assert.deepEqual(contact(ball, velocity, spin, swing, normal), result);
    assert.equal(contact(ball, swing, spin, velocity, normal), null);
    assert.equal(contact(ball, velocity, spin, swing, [0, 0, 0]), null);
    for (let i = 0; i < 3; i++) {
      const before = ball.mass_kg * velocity[i] + face.effective_mass_kg * swing[i];
      const after = ball.mass_kg * result.velocity[i] + face.effective_mass_kg * result.faceVelocity[i];
      assert.ok(Math.abs(before - after) < 1e-12);
    }
    const inertia = ball.mass_kg * ball.inertia_factor * ball.radius_m ** 2;
    const energy = (v, w, f) => (Math.hypot(...v) ** 2 * ball.mass_kg + Math.hypot(...w) ** 2 * inertia +
      Math.hypot(...f) ** 2 * face.effective_mass_kg) / 2;
    assert.ok(energy(result.velocity, result.spin, result.faceVelocity) < energy(velocity, spin, swing));
    assert.ok(Math.abs(result.velocity[0] - result.faceVelocity[0] - 30 * face.restitution) < 1e-12);
    assert.ok(Math.abs(result.velocity[0] - forward) < 1e-12);
    assert.ok(result.velocity[1] > 0);
    transfers.push(Math.hypot(...result.spin));
  }
  assert.ok(transfers[0] > transfers[1] && transfers[1] > 0);
});

test('Implement impacts match the shared runtime fixture', () => {
  const url = new URL('../../../crates/agon/tests/fixtures/implement-contact.csv', import.meta.url);
  const rows = readFileSync(url, 'utf8').trim().split('\n').filter(line => !line.startsWith('#'));
  for (const row of rows) {
    const [sport, ...columns] = row.split(',');
    const values = columns.map(Number);
    const tennis = sport === 'tennis';
    const spec = tennis ? PHYSICAL_SPECS.tennis_itf : PHYSICAL_SPECS.pickleball_usapa_2026;
    const contact = tennis ? contactRacket : contactPaddle;
    const vector = start => values.slice(start, start + 3);
    const { velocity, spin, faceVelocity } =
      contact(spec.balls.default, vector(0), vector(3), vector(6), vector(9));
    const rounded = [...velocity, ...spin, ...faceVelocity].map(v => Math.round(v * 10000));
    assert.deepEqual(rounded, values.slice(12), row);
  }
});
