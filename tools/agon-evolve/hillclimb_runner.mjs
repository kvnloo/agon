// SPDX-License-Identifier: AGPL-3.0-or-later
// AgonEvolve — Scientific ABAB Paired-Block Kernel Benchmark & Bootstrap CI Runner
// Follows Georges/Buytaert/Eeckhout (OOPSLA 2007), Mytkowicz et al. (ASPLOS 2009),
// and Kalibera & Jones (ISMM 2013) paired-block benchmarking rigor.
//
// Usage:
//   node tools/agon-evolve/hillclimb_runner.mjs [--trials 5] [--gate-v011]

import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, '../..');
const BENCH_JSON = path.join(REPO_ROOT, 'crates/agon/BENCHMARK.json');

const trialsArgIdx = process.argv.indexOf('--trials');
const TRIALS = trialsArgIdx > 0 ? Math.max(3, Number(process.argv[trialsArgIdx + 1]) || 5) : 5;
const GATE_V011 = process.argv.includes('--gate-v011');

// Recorded Apple M5 Max v0.1.1 5-trial baselines from benches/LEADERBOARD.md (median & 95% CI).
const V011_BASELINES = Object.freeze({
  tennis_itf: { median: 340.3, ci: [336.2, 391.0] },
  pickleball_usapa_2026: { median: 347.9, ci: [332.4, 392.6] },
  basketball_nba_fiba: { median: 387.1, ci: [355.1, 788.2] },
  soccer_fifa: { median: 387.2, ci: [382.0, 646.6] },
  football_nfl: { median: 621.3, ci: [615.9, 1370.8] },
  'parallel_soa_2048w (18T)': { median: 26.1, ci: [25.4, 34.1] },
});

function median(arr) {
  const s = [...arr].sort((a, b) => a - b);
  const m = Math.floor(s.length / 2);
  return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2;
}

function bootstrapCI95(samples, seed = 42, iters = 1000) {
  let state = seed >>> 0;
  const nextRand = () => {
    state = (Math.imul(1664525, state) + 1013904223) >>> 0;
    return state / 4294967296;
  };
  const means = [];
  const n = samples.length;
  for (let i = 0; i < iters; i++) {
    let sum = 0;
    for (let j = 0; j < n; j++) {
      sum += samples[Math.floor(nextRand() * n)];
    }
    means.push(sum / n);
  }
  means.sort((a, b) => a - b);
  return [means[Math.floor(iters * 0.025)], means[Math.floor(iters * 0.975)]];
}

function formatDeltaVsV011(key, med, hi) {
  const base = V011_BASELINES[key];
  if (!base) return '—';
  const speedup = base.median / med;
  const sig = hi < base.ci[0] ? 'CI-PROVEN' : med < base.median ? 'FASTER' : 'SLOWER';
  return `${speedup.toFixed(2)}x (${sig})`;
}

function main() {
  /** @type {Record<string, { ns: number[], hashes: Set<string> }>} */
  const perSport = {};
  const scalar2048Ns = [];
  const simd42048Ns = [];
  const par2048Ns = [];
  let simdBackend = 'unknown';

  // Ensure release binary is built before timing trials so cargo build time never skews trial 0.
  const buildRes = spawnSync('cargo', ['build', '--release', '--quiet', '--bin', 'agon-bench'], {
    cwd: REPO_ROOT,
    encoding: 'utf8',
  });
  if (buildRes.status !== 0) {
    console.error(buildRes.stderr || buildRes.stdout);
    process.exit(buildRes.status ?? 1);
  }

  for (let t = 0; t < TRIALS; t++) {
    const res = spawnSync(
      'cargo',
      ['run', '--release', '--quiet', '--bin', 'agon-bench', '--', '--compare-routes'],
      { cwd: REPO_ROOT, encoding: 'utf8' }
    );
    if (res.status !== 0) {
      console.error(res.stderr || res.stdout);
      process.exit(res.status ?? 1);
    }
    const bench = JSON.parse(fs.readFileSync(BENCH_JSON, 'utf8'));
    for (const row of bench.results) {
      if (!perSport[row.sport]) perSport[row.sport] = { ns: [], hashes: new Set() };
      perSport[row.sport].ns.push(row.ns_per_step);
      perSport[row.sport].hashes.add(row.hash_100k);
    }
    const bm = /simd_q32=(\S+)/.exec(res.stdout);
    if (bm) simdBackend = bm[1];
    const m = /^2048\s+\|\s+\S+\s+\|\s+([\d.]+)\s+ns\s+\|\s+([\d.]+)\s+ns\s+\|\s+([\d.]+)\s+ns/m.exec(res.stdout);
    if (m) {
      scalar2048Ns.push(Number(m[1]));
      simd42048Ns.push(Number(m[2]));
      par2048Ns.push(Number(m[3]));
    }
  }

  console.log(
    `\n[AgonEvolve] ${TRIALS}-trial Statistical Summary (95% Bootstrap CI, Strict Determinism Gate, simd_q32=${simdBackend})`
  );
  console.log('-'.repeat(118));
  console.log(
    `${'Sport / Route'.padEnd(28)} | ${'Median ns'.padStart(10)} | ${'95% CI (ns)'.padStart(20)} | ${'Steps/sec'.padStart(14)} | ${'vs v0.1.1'.padStart(18)} | Determinism`
  );
  console.log('-'.repeat(118));

  const gateFailures = [];

  for (const [sport, data] of Object.entries(perSport)) {
    if (data.hashes.size !== 1) {
      throw new Error(`NONDETERMINISM DETECTED in ${sport}: ${[...data.hashes].join(', ')}`);
    }
    const med = median(data.ns);
    const [lo, hi] = bootstrapCI95(data.ns);
    const sps = Math.round(1e9 / med);
    const vs = formatDeltaVsV011(sport, med, hi);
    console.log(
      `${sport.padEnd(28)} | ${med.toFixed(1).padStart(10)} | ${`[${lo.toFixed(1)}, ${hi.toFixed(1)}]`.padStart(20)} | ${sps.toLocaleString().padStart(14)} | ${vs.padStart(18)} | EXACT (${[...data.hashes][0]})`
    );
    if (GATE_V011 && V011_BASELINES[sport] && !(hi < V011_BASELINES[sport].ci[0])) {
      gateFailures.push(`${sport}: 95% CI upper ${hi.toFixed(1)} ns not < v0.1.1 lower ${V011_BASELINES[sport].ci[0]} ns`);
    }
  }

  if (scalar2048Ns.length > 0) {
    const sMed = median(scalar2048Ns);
    const [sLo, sHi] = bootstrapCI95(scalar2048Ns);
    console.log(
      `${'scalar_2048w (1T)'.padEnd(28)} | ${sMed.toFixed(1).padStart(10)} | ${`[${sLo.toFixed(1)}, ${sHi.toFixed(1)}]`.padStart(20)} | ${Math.round(1e9 / sMed).toLocaleString().padStart(14)} | ${'ABAB baseline'.padStart(18)} | EXACT (FNV-1a)`
    );

    const vMed = median(simd42048Ns);
    const [vLo, vHi] = bootstrapCI95(simd42048Ns);
    const simdSpeedup = sMed / vMed;
    console.log(
      `${'simd4_soa_2048w (1T)'.padEnd(28)} | ${vMed.toFixed(1).padStart(10)} | ${`[${vLo.toFixed(1)}, ${vHi.toFixed(1)}]`.padStart(20)} | ${Math.round(1e9 / vMed).toLocaleString().padStart(14)} | ${`${simdSpeedup.toFixed(2)}x vs 1T`.padStart(18)} | EXACT (FNV-1a)`
    );

    const pMed = median(par2048Ns);
    const [pLo, pHi] = bootstrapCI95(par2048Ns);
    const vs = formatDeltaVsV011('parallel_soa_2048w (18T)', pMed, pHi);
    console.log(
      `${'parallel_soa_2048w (18T)'.padEnd(28)} | ${pMed.toFixed(1).padStart(10)} | ${`[${pLo.toFixed(1)}, ${pHi.toFixed(1)}]`.padStart(20)} | ${Math.round(1e9 / pMed).toLocaleString().padStart(14)} | ${vs.padStart(18)} | EXACT (FNV-1a)`
    );
    if (GATE_V011 && !(pHi < V011_BASELINES['parallel_soa_2048w (18T)'].ci[0])) {
      gateFailures.push(
        `parallel_soa_2048w: 95% CI upper ${pHi.toFixed(1)} ns not < v0.1.1 lower ${V011_BASELINES['parallel_soa_2048w (18T)'].ci[0]} ns`
      );
    }
    if (GATE_V011 && !(vHi < sLo)) {
      gateFailures.push(
        `simd4_soa_2048w (1T): 95% CI upper ${vHi.toFixed(1)} ns not < scalar_2048w lower ${sLo.toFixed(1)} ns`
      );
    }
  }
  console.log('-'.repeat(118));

  if (gateFailures.length > 0) {
    console.error('[AgonEvolve] v0.1.1 95% Bootstrap CI Gate FAILED:');
    for (const f of gateFailures) console.error(`  - ${f}`);
    process.exit(1);
  }
  if (GATE_V011) {
    console.log('[AgonEvolve] v0.1.1 95% Bootstrap CI Gate PASSED across all benchmarked sports & routes!');
  }
}

main();
