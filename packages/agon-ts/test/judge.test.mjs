// Each defect is planted in a clean walk; the judge must name it, and must stay silent on the clean one.
import test from 'node:test';
import assert from 'node:assert/strict';
import { judge, explain, PHYSICAL_SPECS } from '../src/index.js';

const flight = (f, t) => [0, 1, 2].map(i => f.q[i] + f.q[i + 3] * t - (i === 1 ? 4.905 * t * t : 0)); // the caller owns the ball model; a vacuum is enough here
const near = (a, [b, digits]) => assert.ok(Math.abs(a - b) < 0.5 * 10 ** -digits, `${a} is not ${b}`);

function body(x, z, t) { // facing the net from the near end, knees slightly bent forward, arms swinging gently
  const p = new Float32Array(99), put = (i, a, b, c) => p.set([x + a, b, z + c], i * 3), s = Math.sin(t * 6) * 0.05; put(0, 0, 1.7, -0.1);
  for (const [k, d] of [[0, -1], [1, 1]]) { put(7 + k, d * 0.08, 1.7, 0); put(11 + k, d * 0.2, 1.45, 0); put(13 + k, d * 0.25, 1.17, s); put(15 + k, d * 0.25, 1.1, s - 0.24); put(23 + k, d * 0.1, 0.95, 0); put(25 + k, d * 0.12, 0.5, -0.08); put(27 + k, d * 0.12, 0.08, 0); put(29 + k, d * 0.12, 0.02, 0.05); put(31 + k, d * 0.12, 0.02, -0.15); }
  return p;
}
const walk = (n = 120, z = 10) => Array.from({ length: n }, (_, i) => ({ t: i / 30, p: body(i / 30, z, i / 30) }));
const run = (frames, extra = {}) => judge({ players: [{ name: 'A', frames }], play: [[0, 119 / 30]], ball: false, flights: [], flight, ...extra });
const codes = r => Object.keys(r.by).sort(), shift = (f, i, d) => { for (let q = 0; q < 33; q++) f.p[q * 3 + i] += d; };

test('a clean walk has no findings', () => { const r = run(walk()); assert.deepEqual(r.findings, []); assert.equal(r.score, 1); });
test('teleporting player', () => { const F = walk(); F.slice(60).forEach(f => shift(f, 0, 3)); const r = run(F); assert.deepEqual(codes(r), ['teleport']); near(r.findings[0].t0, [59 / 30, 2]); });
test('vanishing and coming back somewhere else is still a teleport', () => { const F = walk(); F.slice(60).forEach(f => shift(f, 0, 6)); F.splice(50, 20); assert.deepEqual(codes(run(F)), ['body_missing', 'teleport']); });
test('an edit in the video is not a teleport, but a jump elsewhere still is', () => { const F = walk(); F.slice(60).forEach(f => shift(f, 0, 6)); F.splice(50, 20); assert.deepEqual(codes(run(F, { cuts: [2] })), ['body_missing']); assert.deepEqual(codes(run(F, { cuts: [3] })), ['body_missing', 'teleport']); });
test('knee bent backwards', () => { const F = walk(); for (let i = 40; i < 50; i++) F[i].p[25 * 3 + 2] += 0.2; const r = run(F, { limits: { bone: 1, leg: 99 } }); assert.deepEqual(codes(r), ['joint_backwards']); assert.equal(r.findings[0].part, 'left knee'); });
test('stretched forearm and snapping wrist', () => { const F = walk(); F[70].p[16 * 3 + 1] += 0.9; assert.deepEqual(codes(run(F)), ['bone_length', 'limb_speed']); });
test('frozen body', () => { const F = walk(); for (let i = 41; i < 71; i++) F[i].p = F[40].p.slice(); F.slice(71).forEach(f => shift(f, 0, -1)); assert.deepEqual(codes(run(F)), ['frozen']); });
test('two names on one man', () => { const r = judge({ players: [{ name: 'A', frames: walk() }, { name: 'B', frames: walk() }], play: [[0, 119 / 30]], ball: false, flights: [], flight }); assert.deepEqual(codes(r), ['twin']); });
test('hiding a bad body costs more than one bad moment', () => { const bad = walk(); bad.slice(60).forEach(f => shift(f, 0, 3)); assert.ok(run([]).score < run(bad).score); });

const F1 = { t0: 0, t1: 0.5, q: [0, 1, 10, 0, 4, -25] }, end = flight(F1, 0.5), F2 = { t0: 0.5, t1: 1, q: [...end, 0, 4, -10] };
const ball = (flights, play) => judge({ players: [], play, flights, flight });
test('a joined ball path passes', () => { assert.deepEqual(ball([F1, F2], [[0, 1]]).findings, []); });
test('ball disappears', () => { const r = ball([F1], [[0, 2]]); assert.deepEqual(codes(r), ['ball_missing']); near(r.by.ball_missing.seconds, [1.5, 1]); });
test('ball jumps', () => { assert.deepEqual(codes(ball([F1, { ...F2, q: [end[0] + 2, ...F2.q.slice(1)] }], [[0, 1]])), ['ball_teleport']); });
test('ball through the net', () => { assert.deepEqual(codes(ball([{ t0: 0, t1: 0.2, q: [0, 0.5, 2, 0, 0.5, -25] }], [[0, 0.2]])), ['ball_through_net']); });
test('findings read as plain sentences with a time', () => { const F = walk(); F.slice(60).forEach(f => shift(f, 0, 3)); assert.match(explain(run(F))[0], /^1\.97-2\.00 s: A \(hips\) moves faster than a person can/); });
test('an unknown sport is refused', () => {
  assert.throws(() => judge({ players: [], sport: 11 }), /Unknown sport 11/);
});

const physical = Object.values(PHYSICAL_SPECS);
assert.equal(physical.length, 11);

function observe(report, code, part, { who, t0, t1, value, limit }) {
  const found = report.findings.find(f => f.code === code && f.part === part);
  assert.ok(found, `Missing ${code} (${part}) in ${JSON.stringify(report.findings)}`);
  assert.deepEqual(
    { who: found.who, t0: found.t0, t1: found.t1, value: found.value, limit: found.limit },
    { who, t0, t1, value, limit },
  );
}

for (const spec of physical) {
  const { sport, athlete, arena, judge: limits } = spec;
  const z = Math.min(1, arena.half_length_x / 2);
  const shot = { t0: 0, t1: 1, q: [0, 1, z, 0.4, 4.905, 0] };

  function reconstruct(frames = walk(31, z), flights = [shot], heightM) {
    return judge({ players: [{ name: 'A', frames, heightM }], flights, flight, play: [[0, 1]], sport: sport.id });
  }

  test(`${sport.slug} Judge accepts the clean reconstruction`, () => {
    assert.deepEqual(reconstruct().findings, []);
    assert.equal(reconstruct().score, 1);
  });

  test(`${sport.slug} Judge diagnoses a teleport using the sport's movement limit`, () => {
    const frames = walk(31, z);
    frames.slice(15).forEach(f => shift(f, 0, 1));
    const report = reconstruct(frames);
    assert.deepEqual(codes(report), ['teleport']);
    observe(report, 'teleport', 'hips', {
      who: 'A', t0: 0.467, t1: 0.5, value: 31, limit: athlete.dive_speed_mps,
    });
  });

  test(`${sport.slug} Judge diagnoses backward knees and changing bone lengths`, () => {
    const backwards = walk(31, z);
    backwards[15].p[25 * 3 + 2] += 0.2;
    observe(reconstruct(backwards), 'joint_backwards', 'left knee', {
      who: 'A', t0: 0.5, t1: 0.5, value: 0.12, limit: 0.08,
    });

    const stretch = walk(31, z);
    const p = stretch[15].p;
    for (let axis = 0; axis < 3; axis++) p[16 * 3 + axis] = 2 * p[16 * 3 + axis] - p[14 * 3 + axis];
    observe(reconstruct(stretch), 'bone_length', 'right forearm', {
      who: 'A', t0: 0.5, t1: 0.5, value: 1, limit: 0.12,
    });
  });

  test(`${sport.slug} Judge diagnoses lost balls and impossible ball speed and height`, () => {
    observe(reconstruct(undefined, [{ ...shot, t1: 0.5 }]), 'ball_missing', 'hole 0.5', {
      who: 'ball', t0: 0.5, t1: 1, value: 0.5, limit: 0.25,
    });

    const vx = limits.ball_speed_mps + 1;
    observe(reconstruct(undefined, [{ ...shot, t1: 0.01, q: [0, 1, z, vx, 0, 0] }]),
      'ball_speed', 'launch', {
        who: 'ball', t0: 0, t1: 0.01, value: vx, limit: limits.ball_speed_mps,
      });

    const y = arena.containment_y + 1;
    observe(reconstruct(undefined, [{ ...shot, q: [0, y, z, 0, 4.905, 0] }]),
      'ball_bounds', 'height', {
        who: 'ball', t0: 0, t1: 1, value: Math.round((y + 4.905 / 4) * 1000) / 1000,
        limit: arena.containment_y,
      });
  });

  test(`${sport.slug} Judge uses court axes and scales movement with stature`, () => {
    const frames = walk(31, z);
    const last = frames.at(-1);
    const maxZ = arena.half_length_x + athlete.runoff_m;
    shift(last, 2, maxZ - z + 1);
    observe(reconstruct(frames), 'athlete_bounds', 'z', {
      who: 'A', t0: 1, t1: 1, value: Math.round((maxZ + 1) * 1000) / 1000,
      limit: Math.round(maxZ * 1000) / 1000,
    });

    const stride = walk(31, z);
    const speed = athlete.dive_speed_mps;
    stride.slice(15).forEach(f => shift(f, 0, (speed - 1) / 30));
    const short = reconstruct(stride, undefined, athlete.reference_height_m * 0.8);
    observe(short, 'teleport', 'hips', {
      who: 'A', t0: 0.467, t1: 0.5, value: speed, limit: Math.round(speed * 800) / 1000,
    });
    assert.deepEqual(reconstruct(stride, undefined, athlete.reference_height_m * 1.2).findings, []);
  });
}
