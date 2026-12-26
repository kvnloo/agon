// Asks the proven kernel (Agon proofs/motion, exported by Bend) whether each player may be shown in each stretch of play.
// This file only converts units and splits time. Every yes or no comes from motion.mjs.
import M from './motion.mjs';
export const LAWS = { $: 'Limits', run: 9, gap: 120, floor: 920, bend: 80 }; // mm per ms, ms, mm (the court is at 1000), mm
const mm = v => Math.round(v * 1000), pt = (p, i) => ({ $: 'Pt', x: mm(p[i * 3]) + 100000, y: mm(p[i * 3 + 1]) + 1000, z: mm(p[i * 3 + 2]) + 100000 });
export function frame({ t, p }) {
  const [hl, hr, kl, kr, al, ar] = [23, 24, 25, 26, 27, 28].map(i => pt(p, i)), low = Math.max(0, Math.min(...[27, 28, 29, 30, 31, 32].map(i => pt(p, i).y)));
  return { $: 'Frame', t: mm(t), hl, hr, kl, kr, al, ar, low, w: Math.floor(Math.hypot(hl.x - hr.x, hl.z - hr.z)) };
}
/** s as in judge(). -> one row per player and unbroken stretch: { who, t0, t1, ok, why } */
export function certify(s, laws = LAWS) {
  const spans = s.play.flatMap(([a, b]) => { const c = [a, ...(s.cuts || []).filter(x => x > a && x < b), b]; return c.slice(1).map((q, i) => [c[i], q]); });
  return s.players.flatMap(({ name, frames }) => { const F = frames.map(frame); let i = 0;
    return spans.map(([a, b]) => {
      while (i < F.length && F[i].t < mm(a)) i++; let j = i; while (j < F.length && F[j].t <= mm(b)) j++;
      const run = F.slice(i, j), ok = M.may_ship(run.reduceRight((tail, head) => ({ $: 'Con', head, tail }), { $: 'Nil' }), laws, mm(a), mm(b));
      return { who: name, t0: a, t1: b, ok, why: ok ? null : why(run, laws, mm(a), mm(b)) };
    }); });
}
// the first broken law, for the person or solver that has to fix it
function why(F, L, a, b) {
  if (!F.length || !M.starts(L, a, F[0])) return { law: 'nobody_vanishes', t: a / 1000 };
  for (let i = 0; i < F.length; i++) { const t = F[i].t / 1000;
    if (i && !M.step_ok(L, F[i - 1], F[i])) return { law: F[i].t - F[i - 1].t > L.gap ? 'nobody_vanishes' : 'no_bad_step', t };
    if (!M.pose_ok(L, F[i])) return { law: 'no_bad_pose', t }; }
  return { law: 'no_early_exit', t: F.at(-1).t / 1000 };
}
