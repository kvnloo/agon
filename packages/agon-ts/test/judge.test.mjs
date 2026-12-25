// Each defect is planted in a clean walk; the judge must name it, and must stay silent on the clean one.
import test from 'node:test';
import assert from 'node:assert/strict';
import { judge, explain, SPORT_SOCCER } from '../src/index.js';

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
test('vanishing and coming back somewhere else is still a teleport', () => { const F = walk(); F.slice(60).forEach(f => shift(f, 0, 8)); F.splice(50, 20); assert.deepEqual(codes(run(F)), ['body_missing', 'teleport']); });
test('an edit in the video is not a teleport, but a jump elsewhere still is', () => { const F = walk(); F.slice(60).forEach(f => shift(f, 0, 8)); F.splice(50, 20); assert.deepEqual(codes(run(F, { cuts: [2] })), ['body_missing']); assert.deepEqual(codes(run(F, { cuts: [3] })), ['body_missing', 'teleport']); });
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
test('a sport without limits is refused, not passed', () => { assert.throws(() => judge({ players: [], sport: SPORT_SOCCER }), /No judge limits/); });
