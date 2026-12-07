// SPDX-License-Identifier: AGPL-3.0-or-later
// AgonIR — Minimal UOp DAG, Equality-Saturation E-Graph Optimizer & 6-Target Multi-Backend Lowering
//
// Separates WHAT a sport physics kernel computes (pure functional UOp DAG) from HOW it executes
// across silicon (Rust Q32.32 scalar, Rust Q32.32x4 NEON/AVX2 SoA, C99 SoA, Metal MSL, CUDA, WGSL).
//
// Run self-verification & e-graph saturation check:
//   node tools/agon-ir/agon_ir.mjs --verify

import assert from 'node:assert/strict';

export const Ops = Object.freeze({
  PARAM: 'PARAM',
  CONST: 'CONST',
  ADD: 'ADD',
  SUB: 'SUB',
  MUL: 'MUL',
  MUL_TWO: 'MUL_TWO',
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
  mulTwo(a) { return this.node(Ops.MUL_TWO, [a]); }
  div(a, b) { return this.node(Ops.DIV, [a, b]); }
  neg(a) { return this.node(Ops.NEG, [a]); }
  sqrt(a) { return this.node(Ops.SQRT, [a]); }
  fma(a, b, c) { return this.node(Ops.FMA, [a, b, c]); }
}

// ============================================================================
// Equality-Saturation E-Graph (egg-style union-find + hashcons + cost extract)
// ============================================================================

export const COST_MODELS = Object.freeze({
  /** Bit-exact Q32.32 4-wide NEON/AVX2 cost model (forbids FP FMA fusion). */
  q32_simd4: Object.freeze({
    [Ops.PARAM]: 0,
    [Ops.CONST]: 0,
    [Ops.ADD]: 1,      // NEON sqadd.2d / AVX2 sat-add
    [Ops.SUB]: 1,      // NEON sqsub.2d / AVX2 sat-sub
    [Ops.NEG]: 1,      // NEON sqneg.2d
    [Ops.MUL_TWO]: 2,  // NEON 2x sqadd + sshr (zero 128-bit multiply)
    [Ops.MUL]: 6,      // 64x64->128 rounded Q32.32 multiply
    [Ops.SQRT]: 12,    // 4-wide fsqrt.2d/vsqrtpd + bracket check
    [Ops.DIV]: 16,     // 4-wide fdiv.2d/vdivpd + bracket check
    [Ops.FMA]: 1e9,    // Forbidden under bit-exact Q32.32 Determinism Firewall
  }),
  /** Non-authoritative FP32 GPU/FMA cost model (Metal, CUDA, WGSL, C99). */
  fp32_fma: Object.freeze({
    [Ops.PARAM]: 0,
    [Ops.CONST]: 0,
    [Ops.ADD]: 1,
    [Ops.SUB]: 1,
    [Ops.NEG]: 1,
    [Ops.MUL_TWO]: 1,
    [Ops.MUL]: 1,
    [Ops.FMA]: 1,
    [Ops.SQRT]: 4,
    [Ops.DIV]: 5,
  }),
});

export class EGraph {
  constructor() {
    /** @type {number[]} */
    this.parent = [];
    /** @type {Map<number, { op: string, args: number[], arg: string | number | null }[]>} */
    this.classes = new Map();
    /** @type {Map<string, number>} */
    this.hashcons = new Map();
  }

  /** @param {number} id */
  find(id) {
    let root = id;
    while (this.parent[root] !== root) root = this.parent[root];
    let cur = id;
    while (this.parent[cur] !== root) {
      const next = this.parent[cur];
      this.parent[cur] = root;
      cur = next;
    }
    return root;
  }

  /** @param {string} op @param {number[]} args @param {string | number | null} arg */
  _key(op, args, arg) {
    return `${op}(${arg ?? ''})[${args.join(',')}]`;
  }

  /** @param {string} op @param {number[]} args @param {string | number | null} arg */
  addNode(op, args = [], arg = null) {
    const canonArgs = args.map((id) => this.find(id));
    const key = this._key(op, canonArgs, arg);
    const existing = this.hashcons.get(key);
    if (existing !== undefined) return this.find(existing);

    const id = this.parent.length;
    this.parent.push(id);
    this.classes.set(id, [{ op, args: canonArgs, arg }]);
    this.hashcons.set(key, id);
    return id;
  }

  /** @param {number} a @param {number} b */
  union(a, b) {
    const ra = this.find(a);
    const rb = this.find(b);
    if (ra === rb) return false;
    const [keep, drop] = ra < rb ? [ra, rb] : [rb, ra];
    this.parent[drop] = keep;
    const keepNodes = this.classes.get(keep) ?? [];
    const dropNodes = this.classes.get(drop) ?? [];
    for (const n of dropNodes) keepNodes.push(n);
    this.classes.set(keep, keepNodes);
    this.classes.delete(drop);
    return true;
  }

  rebuild() {
    this.hashcons.clear();
    let changed = true;
    while (changed) {
      changed = false;
      /** @type {[number, number][]} */
      const merges = [];
      for (const [cid, nodes] of this.classes.entries()) {
        const root = this.find(cid);
        const dedup = new Map();
        for (const n of nodes) {
          const canonArgs = n.args.map((a) => this.find(a));
          const key = this._key(n.op, canonArgs, n.arg);
          const prev = this.hashcons.get(key);
          if (prev !== undefined && this.find(prev) !== root) {
            merges.push([root, this.find(prev)]);
          } else {
            this.hashcons.set(key, root);
          }
          dedup.set(key, { op: n.op, args: canonArgs, arg: n.arg });
        }
        this.classes.set(root, [...dedup.values()]);
      }
      for (const [a, b] of merges) {
        if (this.union(a, b)) changed = true;
      }
    }
  }

  /** @param {UOp} u @param {Map<string, number>} memo */
  addUOp(u, memo = new Map()) {
    if (memo.has(u.key)) return this.find(memo.get(u.key));
    const args = u.src.map((c) => this.addUOp(c, memo));
    const id = this.addNode(u.op, args, u.arg);
    memo.set(u.key, id);
    return id;
  }

  /** @param {number} cid @returns {number | null} */
  constValue(cid) {
    const nodes = this.classes.get(this.find(cid)) ?? [];
    for (const n of nodes) {
      if (n.op === Ops.CONST) return Number(n.arg);
    }
    return null;
  }

  /**
   * Run equality saturation over algebraic, division-cancellation, zero-sparsity,
   * Q32.32 strength-reduction, and FMA rewrite rules until fixed point.
   */
  saturate({ allowFma = false, maxIters = 12 } = {}) {
    let iters = 0;
    for (let iter = 0; iter < maxIters; iter++) {
      iters = iter + 1;
      const beforeClasses = this.classes.size;
      const beforeNodes = this.hashcons.size;
      /** @type {[number, number][]} */
      const pendingUnions = [];

      const snapshot = [...this.classes.entries()].map(([cid, nodes]) => [cid, [...nodes]]);
      for (const [cid, nodes] of snapshot) {
        for (const n of nodes) {
          const a = n.args;
          if (n.op === Ops.ADD) {
            const c0 = this.constValue(a[0]);
            const c1 = this.constValue(a[1]);
            if (c0 !== null && c1 !== null) pendingUnions.push([cid, this.addNode(Ops.CONST, [], c0 + c1)]);
            if (c0 === 0) pendingUnions.push([cid, a[1]]);
            if (c1 === 0) pendingUnions.push([cid, a[0]]);
            // Commutativity
            pendingUnions.push([cid, this.addNode(Ops.ADD, [a[1], a[0]])]);
            // FMA fusion: ADD(MUL(x, y), z) -> FMA(x, y, z)
            if (allowFma) {
              for (const left of this.classes.get(this.find(a[0])) ?? []) {
                if (left.op === Ops.MUL) {
                  pendingUnions.push([cid, this.addNode(Ops.FMA, [left.args[0], left.args[1], a[1]])]);
                }
              }
            }
          } else if (n.op === Ops.SUB) {
            const c0 = this.constValue(a[0]);
            const c1 = this.constValue(a[1]);
            if (c0 !== null && c1 !== null) pendingUnions.push([cid, this.addNode(Ops.CONST, [], c0 - c1)]);
            if (c1 === 0) pendingUnions.push([cid, a[0]]);
            if (c0 === 0) pendingUnions.push([cid, this.addNode(Ops.NEG, [a[1]])]);
            if (this.find(a[0]) === this.find(a[1])) pendingUnions.push([cid, this.addNode(Ops.CONST, [], 0)]);
          } else if (n.op === Ops.NEG) {
            const c0 = this.constValue(a[0]);
            if (c0 !== null) pendingUnions.push([cid, this.addNode(Ops.CONST, [], -c0)]);
            for (const inner of this.classes.get(this.find(a[0])) ?? []) {
              if (inner.op === Ops.NEG) pendingUnions.push([cid, inner.args[0]]);
            }
          } else if (n.op === Ops.MUL) {
            const c0 = this.constValue(a[0]);
            const c1 = this.constValue(a[1]);
            if (c0 !== null && c1 !== null) pendingUnions.push([cid, this.addNode(Ops.CONST, [], c0 * c1)]);
            if (c0 === 0 || c1 === 0) pendingUnions.push([cid, this.addNode(Ops.CONST, [], 0)]);
            if (c0 === 1) pendingUnions.push([cid, a[1]]);
            if (c1 === 1) pendingUnions.push([cid, a[0]]);
            // Exact Q32.32 strength reduction: x * 2 -> MUL_TWO(x)
            if (c0 === 2) pendingUnions.push([cid, this.addNode(Ops.MUL_TWO, [a[1]])]);
            if (c1 === 2) pendingUnions.push([cid, this.addNode(Ops.MUL_TWO, [a[0]])]);
            // Commutativity
            pendingUnions.push([cid, this.addNode(Ops.MUL, [a[1], a[0]])]);
            // Algebraic normalization cancellation: (x / y) * y -> x
            for (const left of this.classes.get(this.find(a[0])) ?? []) {
              if (left.op === Ops.DIV && this.find(left.args[1]) === this.find(a[1])) {
                pendingUnions.push([cid, left.args[0]]);
              }
            }
          } else if (n.op === Ops.DIV) {
            const c0 = this.constValue(a[0]);
            const c1 = this.constValue(a[1]);
            if (c0 !== null && c1 !== null && c1 !== 0) {
              pendingUnions.push([cid, this.addNode(Ops.CONST, [], c0 / c1)]);
            }
            if (c0 === 0 && c1 !== 0) pendingUnions.push([cid, this.addNode(Ops.CONST, [], 0)]);
            if (c1 === 1) pendingUnions.push([cid, a[0]]);
          } else if (n.op === Ops.SQRT) {
            const c0 = this.constValue(a[0]);
            if (c0 !== null && c0 >= 0) pendingUnions.push([cid, this.addNode(Ops.CONST, [], Math.sqrt(c0))]);
          }
        }
      }

      for (const [x, y] of pendingUnions) this.union(x, y);
      this.rebuild();
      if (this.classes.size === beforeClasses && this.hashcons.size === beforeNodes) {
        break;
      }
    }
    return iters;
  }

  /**
   * Extract minimum-cost DAG roots under `costModel` (`q32_simd4` or `fp32_fma`).
   * @param {Record<string, number>} rootIds
   * @param {Record<string, number>} costModel
   */
  extract(rootIds, costModel = COST_MODELS.q32_simd4) {
    /** @type {Map<number, { cost: number, node: { op: string, args: number[], arg: string | number | null } }>} */
    const best = new Map();
    let changed = true;
    while (changed) {
      changed = false;
      for (const [cid, nodes] of this.classes.entries()) {
        for (const n of nodes) {
          let total = costModel[n.op] ?? 10;
          let ready = true;
          for (const a of n.args) {
            const entry = best.get(this.find(a));
            if (!entry) {
              ready = false;
              break;
            }
            total += entry.cost;
          }
          if (!ready) continue;
          const prev = best.get(cid);
          if (!prev || total < prev.cost) {
            best.set(cid, { cost: total, node: n });
            changed = true;
          }
        }
      }
    }

    const b = new IrBuilder();
    /** @type {Map<number, UOp>} */
    const built = new Map();
    const buildClass = (cid) => {
      const root = this.find(cid);
      if (built.has(root)) return built.get(root);
      const chosen = best.get(root);
      if (!chosen) throw new Error(`EGraph extraction failed for e-class ${root}`);
      const src = chosen.node.args.map((a) => buildClass(a));
      const uop = b.node(chosen.node.op, src, chosen.node.arg);
      built.set(root, uop);
      return uop;
    };

    const roots = Object.fromEntries(
      Object.entries(rootIds).map(([k, cid]) => [k, buildClass(cid)])
    );
    const totalCost = Object.values(rootIds).reduce(
      (acc, cid) => acc + (best.get(this.find(cid))?.cost ?? 0),
      0
    );
    return { roots, totalCost };
  }
}

/**
 * Equality-saturation optimization pass over UOp roots:
 * Builds an EGraph, saturates algebraic + cancellation + sparsity + strength-reduction + FMA rules,
 * and extracts the minimum-cost DAG for the requested target model.
 */
export function rewriteGraph(roots, { fuseFma = true, targetModel } = {}) {
  const modelName = targetModel ?? (fuseFma ? 'fp32_fma' : 'q32_simd4');
  const costModel = COST_MODELS[modelName] ?? COST_MODELS.fp32_fma;
  const eg = new EGraph();
  const memo = new Map();
  const rootIds = Object.fromEntries(
    Object.entries(roots).map(([k, v]) => [k, eg.addUOp(v, memo)])
  );
  eg.saturate({ allowFma: modelName === 'fp32_fma' });
  return eg.extract(rootIds, costModel).roots;
}

/**
 * Canonical Sport Aerodynamic Acceleration Kernel expressed ONCE in AgonIR:
 *   a = g + (-k_d * |v|) * v + k_m * (omega x v)
 *
 * Options:
 * - `zeroSpinX` / `zeroSpinY`: specialize sparse spin axes (e.g. pure topspin/backspin)
 * - `uncancelledDrag`: construct naive `-(k_d * |v|^2) * (v / |v|)` so EGraph proves division cancellation
 */
export function buildAeroAccelIR({ zeroSpinX = false, zeroSpinY = false, uncancelledDrag = false } = {}) {
  const b = new IrBuilder();
  const vx = b.param('vx'), vy = b.param('vy'), vz = b.param('vz');
  const wx = zeroSpinX ? b.const(0) : b.param('wx');
  const wy = zeroSpinY ? b.const(0) : b.param('wy');
  const wz = b.param('wz');
  const kd = b.param('k_drag'), km = b.param('k_magnus'), g = b.param('gravity');

  const speedSq = b.add(b.add(b.mul(vx, vx), b.mul(vy, vy)), b.mul(vz, vz));
  const speed = b.sqrt(speedSq);
  const dragScalar = b.neg(b.mul(kd, speed));

  const dragX = uncancelledDrag
    ? b.mul(dragScalar, b.mul(b.div(vx, speed), speed))
    : b.mul(dragScalar, vx);
  const dragY = uncancelledDrag
    ? b.mul(dragScalar, b.mul(b.div(vy, speed), speed))
    : b.mul(dragScalar, vy);
  const dragZ = uncancelledDrag
    ? b.mul(dragScalar, b.mul(b.div(vz, speed), speed))
    : b.mul(dragScalar, vz);

  // Cross product omega x v
  const cx = b.sub(b.mul(wy, vz), b.mul(wz, vy));
  const cy = b.sub(b.mul(wz, vx), b.mul(wx, vz));
  const cz = b.sub(b.mul(wx, vy), b.mul(wy, vx));

  const ax = b.add(dragX, b.mul(km, cx));
  const ay = b.add(b.add(dragY, b.mul(km, cy)), b.neg(g));
  const az = b.add(dragZ, b.mul(km, cz));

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

/** Reference evaluator for differential equivalence testing across e-graph rewrite passes. */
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
    else if (u.op === Ops.MUL_TWO) v = val.get(u.src[0].key) * 2.0;
    else if (u.op === Ops.DIV) v = val.get(u.src[0].key) / val.get(u.src[1].key);
    else if (u.op === Ops.NEG) v = -val.get(u.src[0].key);
    else if (u.op === Ops.SQRT) v = Math.sqrt(val.get(u.src[0].key));
    else if (u.op === Ops.FMA) v = val.get(u.src[0].key) * val.get(u.src[1].key) + val.get(u.src[2].key);
    val.set(u.key, v);
  }
  return Object.fromEntries(Object.entries(roots).map(([k, r]) => [k, val.get(r.key)]));
}

/**
 * Multi-backend renderers: ONE UOp DAG -> Rust Q32.32 scalar, Rust Q32.32x4 NEON/AVX2 SoA,
 * C99 SoA, Metal MSL, CUDA, WGSL.
 */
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
      else if (u.op === Ops.MUL_TWO) expr = `${s[0]}.mul_two()`;
      else if (u.op === Ops.DIV) expr = `${s[0]} / ${s[1]}`;
      else if (u.op === Ops.NEG) expr = `-${s[0]}`;
      else if (u.op === Ops.SQRT) expr = `${s[0]}.sqrt()`;
      else if (u.op === Ops.FMA) expr = `(${s[0]} * ${s[1]}) + ${s[2]}`;
      lines.push(`    let ${vname} = ${expr};`);
    } else if (target === 'rust_q32_x4') {
      if (u.op === Ops.CONST) expr = `Fixed64x4::splat(Fixed64::from_f64(${u.arg}))`;
      else if (u.op === Ops.ADD) expr = `${s[0]}.add(${s[1]})`;
      else if (u.op === Ops.SUB) expr = `${s[0]}.sub(${s[1]})`;
      else if (u.op === Ops.MUL) expr = `${s[0]}.mul(${s[1]})`;
      else if (u.op === Ops.MUL_TWO) expr = `${s[0]}.mul_two()`;
      else if (u.op === Ops.DIV) expr = `${s[0]}.div(${s[1]})`;
      else if (u.op === Ops.NEG) expr = `${s[0]}.neg()`;
      else if (u.op === Ops.SQRT) expr = `Fixed64x4::from_fixed([${s[0]}.lane(0).sqrt(), ${s[0]}.lane(1).sqrt(), ${s[0]}.lane(2).sqrt(), ${s[0]}.lane(3).sqrt()])`;
      else if (u.op === Ops.FMA) expr = `${s[0]}.mul(${s[1]}).add(${s[2]})`;
      lines.push(`    let ${vname} = ${expr};`);
    } else if (target === 'metal' || target === 'cuda' || target === 'c99_soa') {
      const ty = target === 'c99_soa' ? 'double' : 'float';
      if (u.op === Ops.CONST) expr = `${u.arg}`;
      else if (u.op === Ops.ADD) expr = `${s[0]} + ${s[1]}`;
      else if (u.op === Ops.SUB) expr = `${s[0]} - ${s[1]}`;
      else if (u.op === Ops.MUL) expr = `${s[0]} * ${s[1]}`;
      else if (u.op === Ops.MUL_TWO) expr = `(${s[0]} + ${s[0]})`;
      else if (u.op === Ops.DIV) expr = `${s[0]} / ${s[1]}`;
      else if (u.op === Ops.NEG) expr = `-${s[0]}`;
      else if (u.op === Ops.SQRT) expr = `sqrt(${s[0]})`;
      else if (u.op === Ops.FMA) expr = `fma(${s[0]}, ${s[1]}, ${s[2]})`;
      lines.push(`    const ${ty} ${vname} = ${expr};`);
    } else if (target === 'wgsl') {
      if (u.op === Ops.CONST) expr = `${u.arg}f`;
      else if (u.op === Ops.ADD) expr = `${s[0]} + ${s[1]}`;
      else if (u.op === Ops.SUB) expr = `${s[0]} - ${s[1]}`;
      else if (u.op === Ops.MUL) expr = `${s[0]} * ${s[1]}`;
      else if (u.op === Ops.MUL_TWO) expr = `(${s[0]} + ${s[0]})`;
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
  if (target === 'rust_q32_x4') {
    return [
      '#[inline(always)]',
      'pub fn aero_accel_q32_x4(vx: Fixed64x4, vy: Fixed64x4, vz: Fixed64x4, wx: Fixed64x4, wy: Fixed64x4, wz: Fixed64x4, k_drag: Fixed64x4, k_magnus: Fixed64x4, gravity: Fixed64x4) -> (Fixed64x4, Fixed64x4, Fixed64x4) {',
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
  const sample = {
    vx: 28.0, vy: 2.2, vz: -1.2,
    wx: 0.0, wy: 15.0, wz: -240.0,
    k_drag: 0.0205, k_magnus: 0.00042, gravity: 9.80665,
  };

  // 1. General 3D aero DAG -> E-Graph saturation for both FMA (GPU) and bit-exact Q32x4 (NEON/AVX2)
  const raw = buildAeroAccelIR();
  const optFma = rewriteGraph(raw, { targetModel: 'fp32_fma' });
  const optQ32 = rewriteGraph(raw, { targetModel: 'q32_simd4' });
  const rawOps = linearize(raw).length;
  const fmaOps = linearize(optFma).length;

  const rRaw = evalIR(raw, sample);
  const rFma = evalIR(optFma, sample);
  const rQ32 = evalIR(optQ32, sample);
  for (const axis of ['ax', 'ay', 'az']) {
    assert.ok(Math.abs(rRaw[axis] - rFma[axis]) < 1e-12, `FMA rewrite mismatch on ${axis}`);
    assert.ok(Math.abs(rRaw[axis] - rQ32[axis]) < 1e-12, `Q32x4 rewrite mismatch on ${axis}`);
  }
  assert.ok(
    !linearize(optQ32).some((u) => u.op === Ops.FMA),
    'Q32.32 Determinism Firewall must forbid FMA fusion in q32_simd4 extraction!'
  );

  // 2. Division-cancellation proof: (v / |v|) * |v| -> v eliminates all 3 DIV nodes
  const uncancelled = buildAeroAccelIR({ uncancelledDrag: true });
  const cancelled = rewriteGraph(uncancelled, { targetModel: 'q32_simd4' });
  const divBefore = linearize(uncancelled).filter((u) => u.op === Ops.DIV).length;
  const divAfter = linearize(cancelled).filter((u) => u.op === Ops.DIV).length;
  assert.equal(divBefore, 3);
  assert.equal(divAfter, 0, 'E-Graph must cancel all 3 unit-vector divisions!');

  // 3. Sparse pure-Z topspin proof (wx=0, wy=0): eliminates 4 cross-product MULs & 3 SUBs
  const sparseRaw = buildAeroAccelIR({ zeroSpinX: true, zeroSpinY: true });
  const sparseOpt = rewriteGraph(sparseRaw, { targetModel: 'q32_simd4' });
  const sparseSample = { ...sample, wx: 0.0, wy: 0.0 };
  const rSparseRaw = evalIR(sparseRaw, sparseSample);
  const rSparseOpt = evalIR(sparseOpt, sparseSample);
  for (const axis of ['ax', 'ay', 'az']) {
    assert.ok(Math.abs(rSparseRaw[axis] - rSparseOpt[axis]) < 1e-12, `Sparse Z rewrite mismatch on ${axis}`);
  }
  assert.ok(
    linearize(sparseOpt).length < linearize(sparseRaw).length - 5,
    'E-Graph must eliminate dead zero-axis spin cross-product ops!'
  );

  // 4. Q32.32 strength reduction proof: (a + b) * 2 -> MUL_TWO(a + b)
  const b = new IrBuilder();
  const rk4Term = { out: b.mul(b.add(b.param('k2'), b.param('k3')), b.const(2)) };
  const rk4Opt = rewriteGraph(rk4Term, { targetModel: 'q32_simd4' });
  assert.equal(rk4Opt.out.op, Ops.MUL_TWO, 'E-Graph must strength-reduce * 2 to MUL_TWO for NEON/AVX2!');
  assert.equal(evalIR(rk4Opt, { k2: 3.5, k3: -1.25 }).out, 4.5);

  // 5. Lower cleanly to all 6 backends (including rust_q32_x4 NEON/AVX2 SoA)
  const targets = ['rust_q32', 'rust_q32_x4', 'c99_soa', 'metal', 'cuda', 'wgsl'];
  for (const t of targets) {
    const graph = (t === 'rust_q32' || t === 'rust_q32_x4') ? optQ32 : optFma;
    const code = renderBackend(graph, t);
    assert.ok(code.length > 100, `Target ${t} emitted empty code`);
  }

  console.log(
    `[AgonIR] E-Graph verified (${rawOps} ops -> ${fmaOps} FMA / ${linearize(sparseOpt).length} sparse-Z ops | 3/3 DIV cancelled | *2->MUL_TWO) | diff < 1e-12 | lowered cleanly to 6 targets: ${targets.join(', ')}`
  );
}
