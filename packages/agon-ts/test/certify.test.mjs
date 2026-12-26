import test from 'node:test'; import assert from 'node:assert/strict'; import { certify } from '../src/certify.js';
const body = (t, x, back = 0.05, y = 0) => { const p = new Float32Array(99), P = (i, a, b, c) => p.set([a + x, b + y, c], i * 3); [[23, -.1, .9, 0], [24, .1, .9, 0], [25, -.1, .5, -back], [26, .1, .5, -back]].forEach(q => P(...q)); for (const i of [27, 29, 31]) { P(i, -.1, 0, 0); P(i + 1, .1, 0, 0); } return { t, p }; };
const walk = Array.from({ length: 41 }, (_, i) => body(i / 20, i * .1)), law = frames => certify({ players: [{ name: 'x', frames }], play: [[0, 2]] })[0].why?.law, at20 = f => law(walk.with(20, f));
test('a person walking may ship', () => assert.equal(law(walk), undefined));
test('one bad frame stops the stretch, by the law it breaks', () => {
  assert.equal(at20(body(1, 2, -.2)), 'no_bad_pose'); assert.equal(at20(body(1, 2, .05, -.2)), 'no_bad_pose'); assert.equal(at20(body(1, 4)), 'no_bad_step');
  assert.equal(law(walk.filter((_, i) => i < 10 || i > 14)), 'nobody_vanishes'); assert.equal(law([]), 'nobody_vanishes'); assert.equal(law(walk.slice(0, 30)), 'no_early_exit');
});
