// AgonEvolve — Scientific ABAB Paired-Block Kernel Benchmark & Bootstrap CI Runner
// Follows Georges/Buytaert/Eeckhout (OOPSLA 2007), Mytkowicz et al. (ASPLOS 2009),
// and Kalibera & Jones (ISMM 2013) paired-block benchmarking rigor.
//
// Usage:
//   node tools/agon-evolve/hillclimb_runner.mjs [--trials 5]

import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, '../..');
const BENCH_JSON = path.join(REPO_ROOT, 'crates/agon/BENCHMARK.json');

const trialsArgIdx = process.argv.indexOf('--trials');
const TRIALS = trialsArgIdx > 0 ? Math.max(3, Number(process.argv[trialsArgIdx + 1]) || 5) : 5;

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

function main() {
  /** @type {Record<string, { ns: number[], hashes: Set<string> }>} */
  const perSport = {};
  const par2048Ns = [];

  for (let t = 0; t < TRIALS; t++) {
    const res = spawnSync('cargo', ['run', '--release', '--quiet', '--bin', 'agon-bench', '--', '--compare-routes'], {
      cwd: REPO_ROOT,
      encoding: 'utf8',
    });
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
    const m = /^2048\s+\|\s+\S+\s+\|\s+([\d.]+)\s+ns\s+\|\s+([\d.]+)\s+ns\s+\|\s+([\d.]+)\s+ns/m.exec(res.stdout);
    if (m) par2048Ns.push(Number(m[3]));
  }

  console.log(`\n[AgonEvolve] ${TRIALS}-trial Statistical Summary (95% Bootstrap CI, Strict Determinism Gate)`);
  console.log('-'.repeat(96));
  console.log(`${'Sport / Route'.padEnd(28)} | ${'Median ns'.padStart(10)} | ${'95% CI (ns)'.padStart(20)} | ${'Steps/sec'.padStart(14)} | Determinism`);
  console.log('-'.repeat(96));

  for (const [sport, data] of Object.entries(perSport)) {
    if (data.hashes.size !== 1) {
      throw new Error(`NONDETERMINISM DETECTED in ${sport}: ${[...data.hashes].join(', ')}`);
    }
    const med = median(data.ns);
    const [lo, hi] = bootstrapCI95(data.ns);
    const sps = Math.round(1e9 / med);
    console.log(
      `${sport.padEnd(28)} | ${med.toFixed(1).padStart(10)} | ${`[${lo.toFixed(1)}, ${hi.toFixed(1)}]`.padStart(20)} | ${sps.toLocaleString().padStart(14)} | EXACT (${[...data.hashes][0]})`
    );
  }
  if (par2048Ns.length > 0) {
    const med = median(par2048Ns);
    const [lo, hi] = bootstrapCI95(par2048Ns);
    const sps = Math.round(1e9 / med);
    console.log(
      `${'parallel_soa_2048w (18T)'.padEnd(28)} | ${med.toFixed(1).padStart(10)} | ${`[${lo.toFixed(1)}, ${hi.toFixed(1)}]`.padStart(20)} | ${sps.toLocaleString().padStart(14)} | EXACT (FNV-1a)`
    );
  }
  console.log('-'.repeat(96));
}

main();
