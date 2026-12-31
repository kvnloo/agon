// Agon judge: says whether a reconstructed session could have happened. No video, no DOM, no rendering.
// Input is what a replay would play: metres, x across, y up, z along the court (net at 0), 33 MediaPipe joints per body.
// Output is a list of findings with the time, the measured value and the limit it broke, so a person or an optimiser can act on it.
import { PHYSICAL_SPECS, SPORT_TENNIS, athleteStatureScale, netHeightAt } from './sports.js';

// Timing and anatomy tolerances shared across sports. Physical envelopes come from the specs.
const TOLERANCE = { bone: 0.12, bend: 0.08, hole: 1.5, blink: 0.4, freeze: 0.5, twin: 0.3, sink: 0.08, seam: 0.35, ballGap: 0.25 };
const PHYSICAL_BY_ID = Object.fromEntries(Object.values(PHYSICAL_SPECS).map(spec => [spec.sport.id, spec]));
export const JUDGE_LIMITS = Object.fromEntries(Object.values(PHYSICAL_SPECS).map(({ sport, athlete, arena, judge }) => [sport.id, {
  ...TOLERANCE,
  run: athlete.dive_speed_mps,
  wrist: athlete.wrist_speed_mps,
  elbow: athlete.elbow_speed_mps,
  leg: athlete.leg_speed_mps,
  reach: athlete.dive_reach_m,
  jump: athlete.jump_height_m,
  playerX: arena.half_width_z + athlete.runoff_m,
  playerZ: arena.half_length_x + athlete.runoff_m,
  ball: judge.ball_speed_mps,
  ballX: arena.containment_z,
  ballZ: arena.containment_x,
  ballY: arena.containment_y,
}]));
// Cost of one finding. Missing time is charged by the second, but deleting a body that flickers can still lower the cost: cap missing seconds too.
export const JUDGE_COST = { teleport: 5, twin: 3, limb_speed: 1, bone_length: 2, joint_backwards: 2, frozen: 1, underground: 1, blink: 1, body_missing: 2, ball_missing: 1, ball_teleport: 3, ball_speed: 3, ball_through_net: 3, ball_underground: 2, ball_invalid: 3, ball_bounds: 3, athlete_bounds: 2, athlete_jump: 2 };
const PER_SECOND = new Set(['body_missing', 'ball_missing', 'frozen', 'twin']);

const BONES = [[11, 13, 'left upper arm'], [13, 15, 'left forearm'], [12, 14, 'right upper arm'], [14, 16, 'right forearm'], [23, 25, 'left thigh'], [25, 27, 'left shin'], [24, 26, 'right thigh'], [26, 28, 'right shin']];
const FAST = [[15, 'wrist', 'left wrist'], [16, 'wrist', 'right wrist'], [13, 'elbow', 'left elbow'], [14, 'elbow', 'right elbow'], [25, 'leg', 'left knee'], [26, 'leg', 'right knee'], [27, 'leg', 'left ankle'], [28, 'leg', 'right ankle']];
const KNEES = [[23, 25, 27, 'left knee'], [24, 26, 28, 'right knee']];
const at = (p, i) => [p[i * 3], p[i * 3 + 1], p[i * 3 + 2]], sub = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]], len = a => Math.hypot(a[0], a[1], a[2]), dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const dist = (p, i, j) => len(sub(at(p, i), at(p, j))), hips = p => [(p[69] + p[72]) / 2, (p[70] + p[73]) / 2, (p[71] + p[74]) / 2];
const median = v => v.length ? [...v].sort((a, b) => a - b)[v.length >> 1] : NaN, r2 = v => Math.round(v * 100) / 100;
const inside = (spans, a, b = a) => spans.reduce((s, [p, q]) => s + Math.max(0, Math.min(b, q) - Math.max(a, p)), 0);
const holds = (spans, t) => spans.some(([a, b]) => t >= a && t <= b);

/** How far the knee sits behind the hip-ankle line, in metres. Above zero means the leg bends the wrong way. */
export function kneeBehind(p, h, k, a) {
  const r = sub(at(p, 24), at(p, 23)), n = Math.hypot(r[0], r[2]); if (n < 0.05) return 0;
  const fwd = [r[2] / n, 0, -r[0] / n], A = at(p, h), L = sub(at(p, a), A), u = dot(sub(at(p, k), A), L) / (dot(L, L) || 1); // up x right = forward
  return -dot(sub(at(p, k), [A[0] + L[0] * u, A[1] + L[1] * u, A[2] + L[2] * u]), fwd);
}

/**
 * s = { players: [{ name, heightM?, frames: [{ t, p }] }], flights: [{ t0, t1, q }], flight(f, dt) -> [x, y, z], play: [[t0, t1]], sport }
 * play = the spans in which everyone and the ball should be visible. Speed and anatomy are checked everywhere.
 * cuts = times where the video itself was edited. Nothing moved between the two sides, so speed is not measured across one; missing time still counts.
 * ball: false when the session never tracked a ball at all, which is reported once and not scored as if it had vanished.
 */
export function judge(s) {
  const sport = s.sport ?? SPORT_TENNIS;
  if (!Object.hasOwn(PHYSICAL_BY_ID, sport)) throw new RangeError(`Unknown sport ${sport}`);
  const spec = PHYSICAL_BY_ID[sport], L = { ...JUDGE_LIMITS[sport], ...s.limits };
  const play = s.play || [], split = (a, b) => (s.cuts || []).some(c => c > a && c <= b);
  const found = [], open = new Map();
  const net = spec.net;
  const netShape = net?.present ? {
    hasNet: true, netPostX: net.post_half_span, netCenterH: net.center_height, netPostH: net.post_height,
  } : null;
  // consecutive bad frames of one kind on one body part are one finding, carrying the worst value
  const add = (code, who, part, t0, t1, value, limit) => {
    const key = `${code}|${who}|${part}`, last = open.get(key), worse = (a, b) => Math.abs(a - limit) > Math.abs(b - limit);
    if (last && t0 - last.t1 <= 0.2) { last.t1 = Math.max(last.t1, t1); last.frames++; if (worse(value, last.value)) last.value = value; return; }
    const f = { code, who, part, t0, t1, value, limit, frames: 1 }; open.set(key, f); found.push(f);
  };
  const playSeconds = play.reduce((n, [a, b]) => n + b - a, 0);
  s.players.forEach(({ name, heightM, frames: F }) => {
    const stature = athleteStatureScale(spec.athlete, heightM);
    const movement = { ...L };
    for (const key of ['run', 'wrist', 'elbow', 'leg', 'bend', 'jump']) {
      // Explicit caller overrides are absolute limits, as in earlier Judge reports.
      if (!Object.hasOwn(s.limits ?? {}, key)) movement[key] *= stature;
    }
    if (!F.length) { play.forEach(([a, b]) => add('body_missing', name, 'body', a, b, b - a, L.hole)); return; }
    const own = BONES.map(([a, b]) => median(F.filter((_, i) => i % 5 === 0).map(f => dist(f.p, a, b))));
    let still = F[0].t;
    F.forEach((f, i) => {
      const p = f.p, H = hips(p);
      if (Math.abs(H[0]) > L.playerX) add('athlete_bounds', name, 'x', f.t, f.t, Math.abs(H[0]), L.playerX);
      if (Math.abs(H[2]) > L.playerZ) add('athlete_bounds', name, 'z', f.t, f.t, Math.abs(H[2]), L.playerZ);
      let low = Infinity; for (const j of [27, 28, 29, 30, 31, 32]) low = Math.min(low, p[j * 3 + 1]);
      const maxFootHeight = movement.jump + L.sink;
      if (low > maxFootHeight) add('athlete_jump', name, 'feet', f.t, f.t, low, maxFootHeight);
      if (low < -L.sink) add('underground', name, 'feet', f.t, f.t, low, -L.sink);
      BONES.forEach(([a, b, part], k) => { const d = Math.abs(dist(p, a, b) / own[k] - 1); if (d > L.bone) add('bone_length', name, part, f.t, f.t, d, L.bone); });
      for (const [h, k, a, part] of KNEES) { const d = kneeBehind(p, h, k, a); if (d > movement.bend) add('joint_backwards', name, part, f.t, f.t, d, movement.bend); }
      if (!i) return;
      const o = F[i - 1], dt = f.t - o.t; if (!(dt > 0)) return; if (split(o.t, f.t)) { if (o.t - still > L.freeze) add('frozen', name, 'body', still, o.t, o.t - still, L.freeze); still = f.t; return; }
      const G = hips(o.p), go = Math.hypot(H[0] - G[0], H[2] - G[2]) / dt;
      // the same speed limit applies across a hole: vanishing here and returning over there is still a teleport
      if (go > movement.run) add('teleport', name, dt > 0.2 ? 'across a gap' : 'hips', o.t, f.t, go, movement.run);
      if (dt <= 0.2) for (const [j, kind, part] of FAST) { const v = len(sub(sub(at(p, j), H), sub(at(o.p, j), G))) / dt; if (v > movement[kind]) add('limb_speed', name, part, o.t, f.t, v, movement[kind]); }
      if (dt > 0.2 || FAST.some(([j]) => len(sub(at(p, j), at(o.p, j))) > 0.0015)) { if (o.t - still > L.freeze) add('frozen', name, 'body', still, o.t, o.t - still, L.freeze); still = f.t; }
    });
    const end = F[F.length - 1].t; if (end - still > L.freeze) add('frozen', name, 'body', still, end, end - still, L.freeze);
    // holes inside play, and bodies that flash up for a moment
    const runs = []; let a = 0; for (let i = 1; i <= F.length; i++) if (i === F.length || F[i].t - F[i - 1].t > 0.12) { runs.push([F[a].t, F[i - 1].t]); a = i; }
    for (const [p, q] of play) { let t = p; for (const [x, y] of [...runs.filter(r => r[1] > p && r[0] < q), [q, q]]) { if (x - t > 0.12) add('body_missing', name, `hole ${r2(t)}`, t, Math.min(x, q), Math.min(x, q) - t, 0.12); t = Math.max(t, y); } }
    for (const [x, y] of runs) if (y - x < L.blink && holds(play, x)) add('blink', name, 'body', x, y, y - x, L.blink);
  });
  // two names standing in one man
  for (let a = 0; a < s.players.length; a++) for (let b = a + 1; b < s.players.length; b++) {
    const A = s.players[a], B = s.players[b]; let j = 0;
    for (const f of A.frames) { while (j < B.frames.length && B.frames[j].t < f.t - 0.002) j++; const g = B.frames[j]; if (!g) break; if (g.t - f.t > 0.02) continue; const H = hips(f.p), G = hips(g.p), d = Math.hypot(H[0] - G[0], H[2] - G[2]); if (d < L.twin) add('twin', `${A.name} and ${B.name}`, 'body', f.t, f.t, d, L.twin); }
  }
  const fl = [...(s.flights || [])].sort((a, b) => a.t0 - b.t0), tracked = s.ball !== false, notes = [];
  if (!tracked) notes.push('ball never tracked');
  else {
    fl.forEach((f, i) => {
      const d = f.t1 - f.t0;
      if (!Number.isFinite(d) || d < 0 || !f.q || f.q.length < 6 || !f.q.slice(0, 6).every(Number.isFinite)) {
        add('ball_invalid', 'ball', 'launch', f.t0, f.t0, 1, 0);
        return;
      }
      const v = Math.hypot(...f.q.slice(3, 6));
      if (v > L.ball) add('ball_speed', 'ball', 'launch', f.t0, f.t1, v, L.ball);
      let previous = null, previousTime = 0;
      for (let i = 0; i <= Math.ceil(d * 120); i++) {
        const u = Math.min(i / 120, d), t = f.t0 + u;
        const p = s.flight(f, u);
        if (!p || p.length < 3 || !Number.isFinite(p[0]) || !Number.isFinite(p[1]) || !Number.isFinite(p[2])) {
          add('ball_invalid', 'ball', 'path', t, t, 1, 0);
          previous = null;
          continue;
        }
        if (Math.abs(p[0]) > L.ballX) add('ball_bounds', 'ball', 'x', t, t, Math.abs(p[0]), L.ballX);
        if (p[1] > L.ballY) add('ball_bounds', 'ball', 'height', t, t, p[1], L.ballY);
        if (Math.abs(p[2]) > L.ballZ) add('ball_bounds', 'ball', 'z', t, t, Math.abs(p[2]), L.ballZ);
        if (p[1] < -L.sink) add('ball_underground', 'ball', 'path', t, t, p[1], -L.sink);
        if (previous) {
          const dt = u - previousTime;
          if (dt > 0 && v <= L.ball && !split(f.t0 + previousTime, t)) {
            const speed = len(sub(p, previous)) / dt;
            if (speed > L.ball + 1e-6) add('ball_speed', 'ball', 'path', f.t0 + previousTime, t, speed, L.ball);
          }
          if (netShape && previous[2] !== 0 && previous[2] * p[2] <= 0
              && !split(f.t0 + previousTime, t)) {
            const k = previous[2] / (previous[2] - p[2]);
            const x = previous[0] + (p[0] - previous[0]) * k;
            const y = previous[1] + (p[1] - previous[1]) * k;
            const h = netHeightAt(netShape, x) - 0.06;
            if (Math.abs(x) < netShape.netPostX && y >= net.bottom_height && y < h) {
              const crossing = f.t0 + previousTime + dt * k;
              add('ball_through_net', 'ball', 'net', crossing, crossing, y, h);
            }
          }
        }
        // Keep scalar coordinates even when the flight callback reuses a scratch array.
        previous = [p[0], p[1], p[2]];
        previousTime = u;
      }
      const n = fl[i + 1];
      if (!previous || !n?.q || n.q.length < 3 || !n.q.slice(0, 3).every(Number.isFinite) || split(f.t1, n.t0)) return;
      const gap = n.t0 - f.t1, away = len(sub(n.q.slice(0, 3), previous));
      if (gap < 0.05 ? away > L.seam : away / gap > L.ball) add('ball_teleport', 'ball', gap < 0.05 ? 'seam' : 'across a gap', f.t1, n.t0, away, gap < 0.05 ? L.seam : L.ball * gap);
    });
    for (const [p, q] of play) { let t = p; for (const [x, y] of [...fl.filter(f => f.t1 > p && f.t0 < q).map(f => [f.t0, f.t1]), [q, q]]) { if (x - t > L.ballGap) add('ball_missing', 'ball', `hole ${r2(t)}`, t, x, x - t, L.ballGap); t = Math.max(t, y); } }
  }
  const by = {}; let cost = 0;
  for (const f of found) { f.seconds = r2(f.t1 - f.t0); const c = JUDGE_COST[f.code] * (PER_SECOND.has(f.code) ? Math.max(0.1, f.t1 - f.t0) : 1); cost += c; const b = by[f.code] ||= { count: 0, seconds: 0 }; b.count++; b.seconds = r2(b.seconds + f.t1 - f.t0); f.cost = r2(c); for (const k of ['t0', 't1', 'value', 'limit']) f[k] = Math.round(f[k] * 1000) / 1000; }
  const tEnd = Math.max(0, ...s.players.map(p => p.frames.length ? p.frames[p.frames.length - 1].t - p.frames[0].t : 0)), base = playSeconds || tEnd || 1;
  return { schema: 'agon-judge/1', sport: spec.js?.id ?? spec.sport.slug, score: Math.exp(-cost / base), cost: r2(cost), playSeconds: r2(playSeconds), by, notes, findings: found.sort((a, b) => b.cost - a.cost || a.t0 - b.t0) };
}

const SAY = { teleport: 'moves faster than a person can', twin: 'stand in the same spot', limb_speed: 'moves faster than a real swing', bone_length: 'changes length', joint_backwards: 'bends the wrong way', frozen: 'stops dead', underground: 'go through the court', blink: 'flashes up and disappears', body_missing: 'is missing during play', ball_missing: 'is missing during play', ball_teleport: 'jumps', ball_speed: 'is faster than any shot', ball_through_net: 'passes through the net', ball_underground: 'goes through the court',
  ball_invalid: 'has invalid trajectory data', ball_bounds: 'leaves the arena envelope',
  athlete_bounds: 'leaves the playable area', athlete_jump: 'gets too high above the ground' };
/** The worst findings in plain words: what an optimiser reads as feedback, and what a person reads as a bug list. */
export const explain = (report, n = 12) => report.findings.slice(0, n).map(f => `${f.t0.toFixed(2)}-${f.t1.toFixed(2)} s: ${f.who} ${/^(hole|body|launch|path|seam|net)/.test(f.part) ? '' : `(${f.part}) `}${SAY[f.code]} [${f.code} ${r2(f.value)}, limit ${r2(f.limit)}]`);
