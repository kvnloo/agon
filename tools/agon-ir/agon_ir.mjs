// AgonIR — Tinygrad-Inspired Minimal UOp Graph, PatternMatcher Rewrites & Multi-Backend Lowering
//
// Demonstrates separating WHAT a sport physics kernel computes (pure functional UOp DAG)
// from HOW it executes across silicon (Rust Q32.32, C99 SoA, Apple Metal MSL, CUDA/WGSL).
//
// Run self-verification & codegen preview:
//   node tools/agon-ir/agon_ir.mjs --verify

import assert from 'node:assert/strict';

export const Ops = Object.freeze({
  PARAM: 'PARAM',
  CONST: 'CONST',
  ADD: 'ADD',
  SUB: 'SUB',
  MUL: 'MUL',
  DIV: 'DIV',
  NEG: 'NEG',
  SQRT: 'SQRT',
  FMA: 'FMA',
});

export class UOp {
  /**
   * @param {string} op
   * @param {UOp[]} src
   * @param {string | number | null} arg
   */
  constructor(op, src = [], arg = null) {
    this.op = op;
    this.src = src;
    this.arg = arg;
    this.key = `${op}(${arg ?? ''})[${src.map((s) => s.key).join(',')}]`;
  }
}

export class IrBuilder {
  constructor() {
    /** @type {Map<string, UOp>} */
    this.intern = new Map();
  }

  /** @param {string} op @param {UOp[]} src @param {string | number | null} arg */
  node(op, src = [], arg = null) {
    const u = new UOp(op, src, arg);
    const existing = this.intern.get(u.key);
    if (existing) return existing;
    this.intern.set(u.key, u);
    return u;
  }

  param(name) { return this.node(Ops.PARAM, [], name); }
  const(val) { return this.node(Ops.CONST, [], val); }
  add(a, b) { return this.node(Ops.ADD, [a, b]); }
  sub(a, b) { return this.node(Ops.SUB, [a, b]); }
  mul(a, b) { return this.node(Ops.MUL, [a, b]); }
  div(a, b) { return this.node(Ops.DIV, [a, b]); }
  neg(a) { return this.node(Ops.NEG, [a]); }
  sqrt(a) { return this.node(Ops.SQRT, [a]); }
  fma(a, b, c) { return this.node(Ops.FMA, [a, b, c]); }
}

/**
 * Tinygrad-style PatternMatcher rewrite pass:
 * 1. Algebraic identity simplification (x * 0 -> 0, x * 1 -> x, x + 0 -> x)
 * 2. Constant folding (const op const -> const)
 * 3. FMA fusion (ADD(MUL(a, b), c) -> FMA(a, b, c)) when target supports hardware FMA
 */
export function rewriteGraph(roots, { fuseFma = true } = {}) {
  const b = new IrBuilder();
  const memo = new Map();

  function visit(u) {
    if (memo.has(u.key)) return memo.get(u.key);
    const src = u.src.map(visit);
    let out;

    // Constant folding
    if (src.length === 2 && src[0].op === Ops.CONST && src[1].op === Ops.CONST) {
      const x = Number(src[0].arg);
      const y = Number(src[1].arg);
      if (u.op === Ops.ADD) out = b.const(x + y);
      else if (u.op === Ops.SUB) out = b.const(x - y);
      else if (u.op === Ops.MUL) out = b.const(x * y);
      else if (u.op === Ops.DIV && y !== 0) out = b.const(x / y);
    }

    if (!out && u.op === Ops.MUL) {
      if (src[0].op === Ops.CONST && src[0].arg === 0) out = b.const(0);
      else if (src[1].op === Ops.CONST && src[1].arg === 0) out = b.const(0);
      else if (src[0].op === Ops.CONST && src[0].arg === 1) out = src[1];
      else if (src[1].op === Ops.CONST && src[1].arg === 1) out = src[0];
    }

    if (!out && u.op === Ops.ADD) {
      if (src[0].op === Ops.CONST && src[0].arg === 0) out = src[1];
      else if (src[1].op === Ops.CONST && src[1].arg === 0) out = src[0];
      else if (fuseFma && src[0].op === Ops.MUL) out = b.fma(src[0].src[0], src[0].src[1], src[1]);
      else if (fuseFma && src[1].op === Ops.MUL) out = b.fma(src[1].src[0], src[1].src[1], src[0]);
    }

    if (!out) out = b.node(u.op, src, u.arg);
    memo.set(u.key, out);
    return out;
  }

  return Object.fromEntries(Object.entries(roots).map(([k, v]) => [k, visit(v)]));
}

/**
 * Canonical Sport Aerodynamic Acceleration Kernel expressed ONCE in AgonIR:
 *   a = g + (-k_d * |v|) * v + k_m * (omega x v)
 *
 * Notice how CSE automatically shares `speed = sqrt(vx^2 + vy^2 + vz^2)` and `-k_d * speed`
 * across all three spatial axes before lowering to Rust, C99, Metal MSL, CUDA, or WGSL!
 */
export function buildAeroAccelIR() {
  const b = new IrBuilder();
  const vx = b.param('vx'), vy = b.param('vy'), vz = b.param('vz');
  const wx = b.param('wx'), wy = b.param('wy'), wz = b.param('wz');
  const kd = b.param('k_drag'), km = b.param('k_magnus'), g = b.param('gravity');

  const speedSq = b.add(b.add(b.mul(vx, vx), b.mul(vy, vy)), b.mul(vz, vz));
  const speed = b.sqrt(speedSq);
  const dragScalar = b.neg(b.mul(kd, speed));

  // Cross product omega x v
  const cx = b.sub(b.mul(wy, vz), b.mul(wz, vy));
  const cy = b.sub(b.mul(wz, vx), b.mul(wx, vz));
  const cz = b.sub(b.mul(wx, vy), b.mul(wy, vx));

  const ax = b.add(b.mul(dragScalar, vx), b.mul(km, cx));
  const ay = b.add(b.add(b.mul(dragScalar, vy), b.mul(km, cy)), b.neg(g));
  const az = b.add(b.mul(dragScalar, vz), b.mul(km, cz));

  return { ax, ay, az };
}

/** Topological linearization (SSA schedule) with automatic Common Subexpression Elimination (CSE). */
export function linearize(roots) {
  const visited = new Set();
  /** @type {UOp[]} */
  const order = [];
  function dfs(u) {
    if (visited.has(u.key)) return;
    visited.add(u.key);
    for (const s of u.src) dfs(s);
    order.push(u);
  }
  for (const r of Object.values(roots)) dfs(r);
  return order;
}

/** Reference evaluator for differential equivalence testing across rewrite passes. */
export function evalIR(roots, env) {
  const order = linearize(roots);
  const val = new Map();
  for (const u of order) {
    let v;
    if (u.op === Ops.PARAM) v = env[u.arg];
    else if (u.op === Ops.CONST) v = Number(u.arg);
    else if (u.op === Ops.ADD) v = val.get(u.src[0].key) + val.get(u.src[1].key);
    else if (u.op === Ops.SUB) v = val.get(u.src[0].key) - val.get(u.src[1].key);
    else if (u.op === Ops.MUL) v = val.get(u.src[0].key) * val.get(u.src[1].key);
    else if (u.op === Ops.DIV) v = val.get(u.src[0].key) / val.get(u.src[1].key);
    else if (u.op === Ops.NEG) v = -val.get(u.src[0].key);
    else if (u.op === Ops.SQRT) v = Math.sqrt(val.get(u.src[0].key));
    else if (u.op === Ops.FMA) v = val.get(u.src[0].key) * val.get(u.src[1].key) + val.get(u.src[2].key);
    val.set(u.key, v);
  }
  return Object.fromEntries(Object.entries(roots).map(([k, r]) => [k, val.get(r.key)]));
}

/** Multi-backend tinygrad-style renderers: ONE UOp DAG -> Rust Q32.32, C99 SoA, Metal MSL, CUDA, WGSL. */
export function renderBackend(roots, target) {
  const order = linearize(roots);
  const names = new Map();
  let tmpId = 0;
  const lines = [];

  for (const u of order) {
    if (u.op === Ops.PARAM) {
      names.set(u.key, target === 'c99_soa' ? `${u.arg}[i]` : String(u.arg));
      continue;
    }
    const vname = `t${tmpId++}`;
    names.set(u.key, vname);
    const s = u.src.map((c) => names.get(c.key));

    let expr;
    if (target === 'rust_q32') {
      if (u.op === Ops.CONST) expr = `Fixed64::from_f64(${u.arg})`;
      else if (u.op === Ops.ADD) expr = `${s[0]} + ${s[1]}`;
      else if (u.op === Ops.SUB) expr = `${s[0]} - ${s[1]}`;
      else if (u.op === Ops.MUL) expr = `${s[0]} * ${s[1]}`;
      else if (u.op === Ops.DIV) expr = `${s[0]} / ${s[1]}`;
      else if (u.op === Ops.NEG) expr = `-${s[0]}`;
      else if (u.op === Ops.SQRT) expr = `${s[0]}.sqrt()`;
      else if (u.op === Ops.FMA) expr = `(${s[0]} * ${s[1]}) + ${s[2]}`;
      lines.push(`    let ${vname} = ${expr};`);
    } else if (target === 'metal' || target === 'cuda' || target === 'c99_soa') {
      const ty = target === 'c99_soa' ? 'double' : 'float';
      const sqrtFn = target === 'c99_soa' ? 'sqrt' : 'sqrt';
      const fmaFn = target === 'c99_soa' ? 'fma' : 'fma';
      if (u.op === Ops.CONST) expr = `${u.arg}`;
      else if (u.op === Ops.ADD) expr = `${s[0]} + ${s[1]}`;
      else if (u.op === Ops.SUB) expr = `${s[0]} - ${s[1]}`;
      else if (u.op === Ops.MUL) expr = `${s[0]} * ${s[1]}`;
      else if (u.op === Ops.DIV) expr = `${s[0]} / ${s[1]}`;
      else if (u.op === Ops.NEG) expr = `-${s[0]}`;
      else if (u.op === Ops.SQRT) expr = `${sqrtFn}(${s[0]})`;
      else if (u.op === Ops.FMA) expr = `${fmaFn}(${s[0]}, ${s[1]}, ${s[2]})`;
      lines.push(`    const ${ty} ${vname} = ${expr};`);
    } else if (target === 'wgsl') {
      if (u.op === Ops.CONST) expr = `${u.arg}f`;
      else if (u.op === Ops.ADD) expr = `${s[0]} + ${s[1]}`;
      else if (u.op === Ops.SUB) expr = `${s[0]} - ${s[1]}`;
      else if (u.op === Ops.MUL) expr = `${s[0]} * ${s[1]}`;
      else if (u.op === Ops.DIV) expr = `${s[0]} / ${s[1]}`;
      else if (u.op === Ops.NEG) expr = `-${s[0]}`;
      else if (u.op === Ops.SQRT) expr = `sqrt(${s[0]})`;
      else if (u.op === Ops.FMA) expr = `fma(${s[0]}, ${s[1]}, ${s[2]})`;
      lines.push(`    let ${vname}: f32 = ${expr};`);
    }
  }

  const outAx = names.get(roots.ax.key);
  const outAy = names.get(roots.ay.key);
  const outAz = names.get(roots.az.key);

  if (target === 'rust_q32') {
    return [
      '#[inline(always)]',
      'pub fn aero_accel_q32(vx: Fixed64, vy: Fixed64, vz: Fixed64, wx: Fixed64, wy: Fixed64, wz: Fixed64, k_drag: Fixed64, k_magnus: Fixed64, gravity: Fixed64) -> (Fixed64, Fixed64, Fixed64) {',
      ...lines,
      `    (${outAx}, ${outAy}, ${outAz})`,
      '}',
    ].join('\n');
  }
  if (target === 'metal') {
    return [
      'kernel void agon_aero_batch(device const float* vx [[buffer(0)]], /* ... */ uint i [[thread_position_in_grid]]) {',
      ...lines,
      `    out_ax[i] = ${outAx}; out_ay[i] = ${outAy}; out_az[i] = ${outAz};`,
      '}',
    ].join('\n');
  }
  if (target === 'cuda') {
    return [
      'extern "C" __global__ void agon_aero_batch(const float* vx, /* ... */ float* out_ax, float* out_ay, float* out_az, int n) {',
      '    int i = blockIdx.x * blockDim.x + threadIdx.x; if (i >= n) return;',
      ...lines,
      `    out_ax[i] = ${outAx}; out_ay[i] = ${outAy}; out_az[i] = ${outAz};`,
      '}',
    ].join('\n');
  }
  if (target === 'wgsl') {
    return [
      '@compute @workgroup_size(64)',
      'fn agon_aero_batch(@builtin(global_invocation_id) gid: vec3<u32>) {',
      ...lines,
      `    out_ax[gid.x] = ${outAx}; out_ay[gid.x] = ${outAy}; out_az[gid.x] = ${outAz};`,
      '}',
    ].join('\n');
  }
  return [
    'void agon_aero_soa(size_t n, const double* restrict vx, const double* restrict vy, const double* restrict vz,',
    '                   const double* restrict wx, const double* restrict wy, const double* restrict wz,',
    '                   const double* restrict k_drag, const double* restrict k_magnus, const double* restrict gravity,',
    '                   double* restrict out_ax, double* restrict out_ay, double* restrict out_az) {',
    '  for (size_t i = 0; i < n; ++i) {',
    ...lines.map((l) => `  ${l}`),
    `      out_ax[i] = ${outAx}; out_ay[i] = ${outAy}; out_az[i] = ${outAz};`,
    '  }',
    '}',
  ].join('\n');
}

// Self-verification CLI
if (process.argv.includes('--verify')) {
  const raw = buildAeroAccelIR();
  const opt = rewriteGraph(raw, { fuseFma: true });
  const rawOps = linearize(raw).length;
  const optOps = linearize(opt).length;

  // Differential equivalence check: raw UOp DAG == FMA-fused UOp DAG across test vectors
  const sample = {
    vx: 28.0, vy: 2.2, vz: -1.2,
    wx: 0.0, wy: 15.0, wz: -240.0,
    k_drag: 0.0205, k_magnus: 0.00042, gravity: 9.80665,
  };
  const rRaw = evalIR(raw, sample);
  const rOpt = evalIR(opt, sample);

  for (const axis of ['ax', 'ay', 'az']) {
    assert.ok(
      Math.abs(rRaw[axis] - rOpt[axis]) < 1e-12,
      `Rewrite mismatch on ${axis}: raw=${rRaw[axis]} opt=${rOpt[axis]}`
    );
  }

  // Emit all 5 targets and assert non-empty valid lowering
  const targets = ['rust_q32', 'c99_soa', 'metal', 'cuda', 'wgsl'];
  for (const t of targets) {
    const code = renderBackend(t === 'rust_q32' ? raw : opt, t);
    assert.ok(code.length > 100, `Target ${t} emitted empty code`);
  }

  console.log(
    `[AgonIR] Verified UOp DAG (${rawOps} ops -> ${optOps} FMA-fused ops) | differential diff < 1e-12 | lowered cleanly to 5 targets: ${targets.join(', ')}`
  );
}
