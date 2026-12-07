// SPDX-License-Identifier: AGPL-3.0-or-later
/**
 * Interactive Browser Controller & HiDPI Canvas Renderer for the
 * Agon v0.2.0 8-Sport WebAssembly Trajectory Lab (`docs/lab/`).
 *
 * Zero external runtime dependencies — runs directly against `./agon_wasm.wasm`.
 */

import { COLLISION_NONE, loadAgonWasm } from './agon_wasm.mjs';
import {
  CANONICAL_BENCH_ORACLES,
  SIM_HZ_OPTIONS,
  SPORTS,
  getSportMeta,
  runCanonicalOracleSport,
  simulateTrajectory,
} from './presets.mjs';

const state = {
  wasm: null,
  sportId: 0,
  presetId: null,
  params: null,
  showGhost: true,
  result: null,
  playing: true,
  playbackSpeed: 0.25,
  playTime: 0,
  lastFrameMs: 0,
  codeLang: 'rust',
  oracleRunning: false,
};

const dom = {
  badgeWasm: document.getElementById('badge-wasm'),
  badgeSimd: document.getElementById('badge-simd'),
  badgeImports: document.getElementById('badge-imports'),
  sportBar: document.getElementById('sport-bar'),
  sportTitle: document.getElementById('sport-title'),
  sportBallMeta: document.getElementById('sport-ball-meta'),
  sportRuleset: document.getElementById('sport-ruleset'),
  sportAero: document.getElementById('sport-aero'),
  presetGrid: document.getElementById('preset-grid'),
  presetNote: document.getElementById('preset-note'),
  selectSurface: document.getElementById('select-surface'),
  selectHz: document.getElementById('select-hz'),
  inputSeed: document.getElementById('input-seed'),
  toggleGhost: document.getElementById('toggle-ghost'),
  ghostToggleLabel: document.getElementById('ghost-toggle-label'),
  legendGhostText: document.getElementById('legend-ghost-text'),
  kinematicsSliders: document.getElementById('kinematics-sliders'),
  spinSliders: document.getElementById('spin-sliders'),
  btnReset: document.getElementById('btn-reset'),
  kpiHash: document.getElementById('kpi-hash'),
  kpiQ32: document.getElementById('kpi-q32'),
  kpiApex: document.getElementById('kpi-apex'),
  kpiNet: document.getElementById('kpi-net'),
  kpiBounce: document.getElementById('kpi-bounce'),
  kpiBounceSub: document.getElementById('kpi-bounce-sub'),
  kpiAeroY: document.getElementById('kpi-aero-y'),
  kpiAeroZ: document.getElementById('kpi-aero-z'),
  kpiContacts: document.getElementById('kpi-contacts'),
  kpiContactsSub: document.getElementById('kpi-contacts-sub'),
  kpiPerf: document.getElementById('kpi-perf'),
  kpiPerfSub: document.getElementById('kpi-perf-sub'),
  btnCopyHash: document.getElementById('btn-copy-hash'),
  canvasSide: document.getElementById('canvas-side'),
  canvasTop: document.getElementById('canvas-top'),
  btnPlay: document.getElementById('btn-play'),
  btnReplay: document.getElementById('btn-replay'),
  selectPlaybackSpeed: document.getElementById('select-playback-speed'),
  scrubber: document.getElementById('scrubber'),
  scrubReadout: document.getElementById('scrub-readout'),
  btnRunOracle: document.getElementById('btn-run-oracle'),
  oracleSummary: document.getElementById('oracle-summary'),
  oracleTbody: document.getElementById('oracle-tbody'),
  codeSnippet: document.getElementById('code-snippet'),
  btnCopyCode: document.getElementById('btn-copy-code'),
};

function fmtSigned(v, digits = 3, unit = 'm') {
  const sign = v >= 0 ? '+' : '';
  return `${sign}${v.toFixed(digits)} ${unit}`;
}

function radToRpm(radPerSec) {
  return Math.round((radPerSec * 60) / (2 * Math.PI));
}

function buildSportBar() {
  dom.sportBar.innerHTML = '';
  for (let i = 0; i < SPORTS.length; i++) {
    const s = SPORTS[i];
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'sport-btn';
    btn.dataset.sportId = String(s.id);
    btn.innerHTML = `<span class="key-hint">${i + 1}</span><span>${s.name}</span>`;
    btn.addEventListener('click', () => selectSport(s.id));
    dom.sportBar.appendChild(btn);
  }
}

function buildHzSelect() {
  dom.selectHz.innerHTML = '';
  for (const hz of SIM_HZ_OPTIONS) {
    const opt = document.createElement('option');
    opt.value = String(hz);
    opt.textContent = `${hz} Hz`;
    dom.selectHz.appendChild(opt);
  }
}

function buildOracleTableInitial() {
  dom.oracleTbody.innerHTML = '';
  for (const entry of CANONICAL_BENCH_ORACLES) {
    const tr = document.createElement('tr');
    tr.id = `oracle-row-${entry.sportId}`;
    tr.innerHTML = `
      <td>${entry.name}</td>
      <td class="mono">${entry.expectedHash100k} <span style="color:#64748b">(ref)</span></td>
      <td class="mono">—</td>
      <td class="mono" style="color:#64748b">Pending</td>
    `;
    dom.oracleTbody.appendChild(tr);
  }
}

function createSliderControl(container, { key, label, min, max, step, value, format }) {
  const row = document.createElement('div');
  row.className = 'slider-row';

  const top = document.createElement('div');
  top.className = 'slider-top';
  const lbl = document.createElement('span');
  lbl.className = 's-label';
  lbl.textContent = label;
  const valSpan = document.createElement('span');
  valSpan.className = 's-val';
  valSpan.textContent = format(value);
  top.append(lbl, valSpan);

  const input = document.createElement('input');
  input.type = 'range';
  input.min = String(min);
  input.max = String(max);
  input.step = String(step);
  input.value = String(value);
  input.dataset.paramKey = key;

  input.addEventListener('input', () => {
    const nextVal = Number(input.value);
    state.params[key] = nextVal;
    valSpan.textContent = format(nextVal);
    recompute();
  });

  row.append(top, input);
  container.appendChild(row);
}

function renderSlidersForSport(sport) {
  const r = sport.ranges;
  const p = state.params;

  dom.kinematicsSliders.innerHTML = '';
  createSliderControl(dom.kinematicsSliders, {
    key: 'speed',
    label: 'Launch Speed',
    min: r.speed[0],
    max: r.speed[1],
    step: r.speed[2],
    value: p.speed,
    format: (v) => `${v.toFixed(1)} m/s (${(v * 2.23694).toFixed(0)} mph)`,
  });
  createSliderControl(dom.kinematicsSliders, {
    key: 'elevDeg',
    label: 'Elevation Angle',
    min: r.elevDeg[0],
    max: r.elevDeg[1],
    step: r.elevDeg[2],
    value: p.elevDeg,
    format: (v) => `${v.toFixed(1)}°`,
  });
  createSliderControl(dom.kinematicsSliders, {
    key: 'azimDeg',
    label: 'Azimuth Angle',
    min: r.azimDeg[0],
    max: r.azimDeg[1],
    step: r.azimDeg[2],
    value: p.azimDeg,
    format: (v) => `${v.toFixed(1)}°`,
  });
  createSliderControl(dom.kinematicsSliders, {
    key: 'startX',
    label: 'Release X',
    min: r.startX[0],
    max: r.startX[1],
    step: r.startX[2],
    value: p.startX,
    format: (v) => `${v.toFixed(2)} m`,
  });
  createSliderControl(dom.kinematicsSliders, {
    key: 'startY',
    label: 'Release Height Y',
    min: r.startY[0],
    max: r.startY[1],
    step: r.startY[2],
    value: p.startY,
    format: (v) => `${v.toFixed(2)} m`,
  });
  createSliderControl(dom.kinematicsSliders, {
    key: 'startZ',
    label: 'Release Lateral Z',
    min: r.startZ[0],
    max: r.startZ[1],
    step: r.startZ[2],
    value: p.startZ,
    format: (v) => `${v.toFixed(2)} m`,
  });
  createSliderControl(dom.kinematicsSliders, {
    key: 'duration',
    label: 'Window Duration',
    min: r.duration[0],
    max: r.duration[1],
    step: r.duration[2],
    value: p.duration,
    format: (v) => `${v.toFixed(2)} s`,
  });

  dom.spinSliders.innerHTML = '';
  createSliderControl(dom.spinSliders, {
    key: 'wz',
    label: 'Topspin (−) / Backspin (+)',
    min: r.wz[0],
    max: r.wz[1],
    step: r.wz[2],
    value: p.wz,
    format: (v) => `${v.toFixed(0)} rad/s (${radToRpm(v)} RPM)`,
  });
  createSliderControl(dom.spinSliders, {
    key: 'wy',
    label: 'Sidespin (ωy)',
    min: r.wy[0],
    max: r.wy[1],
    step: r.wy[2],
    value: p.wy,
    format: (v) => `${v.toFixed(0)} rad/s (${radToRpm(v)} RPM)`,
  });
  createSliderControl(dom.spinSliders, {
    key: 'wx',
    label: 'Axial Spiral (ωx)',
    min: r.wx[0],
    max: r.wx[1],
    step: r.wx[2],
    value: p.wx,
    format: (v) => `${v.toFixed(0)} rad/s (${radToRpm(v)} RPM)`,
  });
}

function selectSport(sportId, presetIndex = 0) {
  const sport = getSportMeta(sportId);
  state.sportId = sport.id;

  for (const btn of dom.sportBar.querySelectorAll('.sport-btn')) {
    btn.classList.toggle('active', Number(btn.dataset.sportId) === sport.id);
  }

  dom.sportTitle.textContent = sport.name;
  dom.sportBallMeta.textContent = `${sport.ballMassG} g · r ${(sport.ballRadiusM * 1000).toFixed(1)} mm`;
  dom.sportRuleset.textContent = sport.ruleset;
  dom.sportAero.textContent = sport.aeroLabel;

  dom.selectSurface.innerHTML = '';
  for (const surf of sport.surfaces) {
    const opt = document.createElement('option');
    opt.value = String(surf.id);
    opt.textContent = surf.label;
    dom.selectSurface.appendChild(opt);
  }

  dom.presetGrid.innerHTML = '';
  for (let i = 0; i < sport.presets.length; i++) {
    const preset = sport.presets[i];
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'preset-btn';
    btn.dataset.presetId = preset.id;
    btn.textContent = preset.label;
    btn.addEventListener('click', () => applyPreset(sport, preset));
    dom.presetGrid.appendChild(btn);
  }

  applyPreset(sport, sport.presets[presetIndex] || sport.presets[0]);
}

function applyPreset(sport, preset) {
  state.presetId = preset.id;
  state.params = {
    sportId: sport.id,
    surfaceId: preset.surfaceId,
    startX: preset.startX,
    startY: preset.startY,
    startZ: preset.startZ,
    speed: preset.speed,
    elevDeg: preset.elevDeg,
    azimDeg: preset.azimDeg,
    wx: preset.wx,
    wy: preset.wy,
    wz: preset.wz,
    duration: preset.duration,
    simHz: preset.simHz,
    seed: preset.seed,
    ghostMode: preset.ghostMode || 'zero',
  };

  for (const btn of dom.presetGrid.querySelectorAll('.preset-btn')) {
    btn.classList.toggle('active', btn.dataset.presetId === preset.id);
  }
  dom.presetNote.textContent = preset.note;
  dom.selectSurface.value = String(preset.surfaceId);
  dom.selectHz.value = String(preset.simHz);
  dom.inputSeed.value = String(preset.seed);

  renderSlidersForSport(sport);
  state.playTime = 0;
  recompute();
}

function recompute() {
  if (!state.wasm || !state.params) return;
  state.result = simulateTrajectory(state.wasm, state.params);
  updateTelemetry();
  updateCodeSnippet();
  drawAllCanvases();
}

function updateTelemetry() {
  const res = state.result;
  if (!res) return;
  const p = res.primary;
  const sport = getSportMeta(state.sportId);

  dom.ghostToggleLabel.textContent = `Show ${res.ghostLabel}`;
  dom.legendGhostText.textContent = res.ghostLabel;

  dom.kpiHash.textContent = p.finalHashHex;
  const [qx, qy, qz] = p.finalPosQ32;
  dom.kpiQ32.textContent = `Q32 pos: [${qx}, ${qy}, ${qz}]`;

  dom.kpiApex.textContent = `${p.apex.y.toFixed(2)} m @ t=${p.apex.t.toFixed(2)}s`;
  if (p.netClearanceY !== null) {
    const netH = sport.arena.net ? sport.arena.net.centerHeight : 0;
    const netStr =
      netH > 0
        ? `x=0: ${p.netClearanceY.toFixed(2)} m (${fmtSigned(p.netClearanceY - netH, 2, 'm')} vs net)`
        : `x=0 height: ${p.netClearanceY.toFixed(2)} m`;
    dom.kpiNet.textContent = netStr;
  } else {
    dom.kpiNet.textContent = 'x = 0 not crossed';
  }

  if (p.firstBounce) {
    const fb = p.firstBounce;
    dom.kpiBounce.textContent = `x=${fb.x.toFixed(2)} m, z=${fb.z.toFixed(2)} m`;
    dom.kpiBounceSub.textContent = `${fb.inBounds ? 'IN BOUNDS' : 'OUT'} · ${p.bounceCount} bounce${p.bounceCount === 1 ? '' : 's'} @ ${fb.t.toFixed(2)}s`;
  } else {
    dom.kpiBounce.textContent = 'Airborne / No Ground Hit';
    dom.kpiBounceSub.textContent = `Final x=${p.points[p.points.length - 1].x.toFixed(2)} m`;
  }

  const dyCm = res.aeroDelta.signedDeltaY * 100;
  const dzCm = res.aeroDelta.signedDeltaZ * 100;
  dom.kpiAeroY.textContent = `ΔY ${fmtSigned(dyCm, 1, 'cm')}`;
  dom.kpiAeroZ.textContent = `ΔZ ${fmtSigned(dzCm, 1, 'cm')} (airborne)`;

  const entries = Object.entries(p.collisionCounts);
  if (entries.length === 0) {
    dom.kpiContacts.textContent = '0 impacts';
    dom.kpiContactsSub.textContent = 'Clean flight window';
  } else {
    dom.kpiContacts.textContent = entries.map(([k, v]) => `${k} ×${v}`).join(' · ');
    dom.kpiContactsSub.textContent = `${p.events.length} swept CCD events`;
  }

  const nsPerStep = (p.elapsedMs * 1e6) / p.totalSteps;
  const mStepsPerSec = p.totalSteps / Math.max(0.001, p.elapsedMs) / 1000;
  dom.kpiPerf.textContent = `${p.elapsedMs.toFixed(2)} ms`;
  dom.kpiPerfSub.textContent = `${p.totalSteps} ticks @ ${state.params.simHz} Hz (${nsPerStep.toFixed(0)} ns · ${mStepsPerSec.toFixed(2)}M/s)`;
}

function updateCodeSnippet() {
  const res = state.result;
  if (!res) return;
  const sport = getSportMeta(state.sportId);
  const [px, py, pz] = res.launchPos.map((n) => n.toFixed(3));
  const [vx, vy, vz] = res.launchVel.map((n) => n.toFixed(3));
  const [wx, wy, wz] = res.launchOmega.map((n) => n.toFixed(2));
  const steps = res.primary.totalSteps;
  const hz = res.params.simHz;
  const seed = res.params.seed;
  const surfId = res.params.surfaceId;
  const hash = res.primary.finalHashHex;

  const rustSports = [
    'SportId::TennisItf',
    'SportId::PickleballUsapa2026',
    'SportId::SoccerFifa',
    'SportId::FootballNfl',
    'SportId::BasketballNbaFiba',
    'SportId::PadelFip',
    'SportId::TableTennisIttf',
    'SportId::VolleyballFivb',
    'SportId::BadmintonBwf',
    'SportId::BaseballMlb',
    'SportId::GolfUsga',
  ];
  const cSports = [
    'AGON_SPORT_TENNIS_ITF',
    'AGON_SPORT_PICKLEBALL_2026',
    'AGON_SPORT_SOCCER_FIFA',
    'AGON_SPORT_FOOTBALL_NFL',
    'AGON_SPORT_BASKETBALL_NBA_FIBA',
    'AGON_SPORT_PADEL_FIP',
    'AGON_SPORT_TABLE_TENNIS_ITTF',
    'AGON_SPORT_VOLLEYBALL_FIVB',
    'AGON_SPORT_BADMINTON_BWF',
    'AGON_SPORT_BASEBALL_MLB',
    'AGON_SPORT_GOLF_USGA',
  ];

  let code = '';
  if (state.codeLang === 'rust') {
    code = `use agon::{AthleteInput, MAX_ATHLETES, SportId, SurfaceKind, Vec3Fixed, WorldState, step_world, world_state_hash};

let mut w = WorldState::with_sim_hz(${rustSports[sport.id]}, SurfaceKind::from_u8(${surfId}), ${seed}, ${hz});
w.launch_ball(
    Vec3Fixed::from_f64(${px}, ${py}, ${pz}),
    Vec3Fixed::from_f64(${vx}, ${vy}, ${vz}),
    Vec3Fixed::from_f64(${wx}, ${wy}, ${wz}),
);
let neutral = [AthleteInput::default(); MAX_ATHLETES];
for _ in 0..${steps} { step_world(&mut w, &neutral); }
assert_eq!(format!("0x{:016x}", world_state_hash(&w)), "${hash}");`;
  } else if (state.codeLang === 'c') {
    code = `/* cc main.c -Icrates/agon/include -Ltarget/release -lagon -o demo */
#include <stdio.h>
#include "agon.h"

int main(void) {
    AgonWorldHandle* w = agon_world_new_with_hz(${cSports[sport.id]}, ${surfId}, ${seed}ULL, ${hz});
    agon_world_launch_ball(w, ${px}, ${py}, ${pz}, ${vx}, ${vy}, ${vz}, ${wx}, ${wy}, ${wz});
    AgonStepSummary s = agon_world_step(w, ${steps});
    printf("FNV-1a: 0x%016llx (expected ${hash})\\n", (unsigned long long)s.state_hash);
    agon_world_free(w);
    return 0;
}`;
  } else {
    code = `import { loadAgonWasm, hashToHex } from './agon_wasm.mjs';

const agon = await loadAgonWasm('./agon_wasm.wasm');
const world = agon.createWorld({ sportId: ${sport.id}, surfaceId: ${surfId}, seed: ${seed}n, simHz: ${hz} });
world.launchBall([${px}, ${py}, ${pz}], [${vx}, ${vy}, ${vz}], [${wx}, ${wy}, ${wz}]);
const hash = world.step(${steps});
console.log(hashToHex(hash)); // ${hash}
world.free();`;
  }
  dom.codeSnippet.textContent = code;
}

function sampleAtTime(points, t) {
  if (!points || points.length === 0) return null;
  if (t <= points[0].t) return points[0];
  const last = points[points.length - 1];
  if (t >= last.t) return last;

  let lo = 0;
  let hi = points.length - 1;
  while (lo + 1 < hi) {
    const mid = (lo + hi) >> 1;
    if (points[mid].t <= t) lo = mid;
    else hi = mid;
  }
  const a = points[lo];
  const b = points[hi];
  const dt = Math.max(1e-9, b.t - a.t);
  const u = Math.max(0, Math.min(1, (t - a.t) / dt));

  // Cubic Hermite C^1 interpolation between samples (matches Agon frameless Hermite evaluation)
  const u2 = u * u;
  const u3 = u2 * u;
  const h00 = 2 * u3 - 3 * u2 + 1;
  const h10 = u3 - 2 * u2 + u;
  const h01 = -2 * u3 + 3 * u2;
  const h11 = u3 - u2;
  const useLinear = b.collision !== COLLISION_NONE;

  const interp = (p0, v0, p1, v1) =>
    useLinear ? p0 + u * (p1 - p0) : h00 * p0 + h10 * dt * v0 + h01 * p1 + h11 * dt * v1;

  const vx = a.vx + u * (b.vx - a.vx);
  const vy = a.vy + u * (b.vy - a.vy);
  const vz = a.vz + u * (b.vz - a.vz);
  return {
    t,
    x: interp(a.x, a.vx, b.x, b.vx),
    y: Math.max(0, interp(a.y, a.vy, b.y, b.vy)),
    z: interp(a.z, a.vz, b.z, b.vz),
    vx,
    vy,
    vz,
    speed: Math.hypot(vx, vy, vz),
    wx: a.wx + u * (b.wx - a.wx),
    wy: a.wy + u * (b.wy - a.wy),
    wz: a.wz + u * (b.wz - a.wz),
  };
}

function setupHiDpiCanvas(canvas, cssHeight) {
  const dpr = Math.min(2, window.devicePixelRatio || 1);
  const rect = canvas.getBoundingClientRect();
  const width = Math.max(320, Math.round(rect.width || canvas.width));
  const height = cssHeight;
  if (canvas.width !== Math.round(width * dpr) || canvas.height !== Math.round(height * dpr)) {
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(height * dpr);
  }
  const ctx = canvas.getContext('2d');
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  return { ctx, width, height };
}

function niceStep(span) {
  const raw = span / 6;
  const mag = Math.pow(10, Math.floor(Math.log10(Math.max(1e-6, raw))));
  const norm = raw / mag;
  if (norm < 1.5) return 1 * mag;
  if (norm < 3.5) return 2 * mag;
  if (norm < 7.5) return 5 * mag;
  return 10 * mag;
}

function computeSideBounds(sport, res) {
  let { xMin, xMax, yMin, yMax } = sport.viewBox.side;
  for (const pt of res.primary.points) {
    if (pt.x < xMin + 0.5) xMin = Math.floor(pt.x - 1);
    if (pt.x > xMax - 0.5) xMax = Math.ceil(pt.x + 1);
    if (pt.y > yMax - 0.3) yMax = Math.ceil((pt.y + 0.6) * 2) / 2;
  }
  return { xMin, xMax, yMin, yMax };
}

function computeTopBounds(sport, res) {
  let { xMin, xMax, zMin, zMax } = sport.viewBox.top;
  for (const pt of res.primary.points) {
    if (pt.x < xMin + 0.5) xMin = Math.floor(pt.x - 1);
    if (pt.x > xMax - 0.5) xMax = Math.ceil(pt.x + 1);
    if (pt.z < zMin + 0.5) zMin = Math.floor(pt.z - 1);
    if (pt.z > zMax - 0.5) zMax = Math.ceil(pt.z + 1);
  }
  return { xMin, xMax, zMin, zMax };
}

function drawSideCanvas() {
  const res = state.result;
  if (!res) return;
  const sport = getSportMeta(state.sportId);
  const { ctx, width, height } = setupHiDpiCanvas(dom.canvasSide, 300);
  const pad = { l: 50, r: 22, t: 22, b: 34 };
  const pw = width - pad.l - pad.r;
  const ph = height - pad.t - pad.b;

  const bounds = computeSideBounds(sport, res);
  const sx = (x) => pad.l + ((x - bounds.xMin) / (bounds.xMax - bounds.xMin)) * pw;
  const sy = (y) => pad.t + ph - ((y - bounds.yMin) / (bounds.yMax - bounds.yMin)) * ph;

  ctx.fillStyle = '#060a11';
  ctx.fillRect(0, 0, width, height);

  // Metric grid
  const xStep = niceStep(bounds.xMax - bounds.xMin);
  const yStep = niceStep(bounds.yMax - bounds.yMin);
  ctx.strokeStyle = 'rgba(148, 163, 184, 0.11)';
  ctx.lineWidth = 1;
  ctx.font = '10px ui-monospace, SFMono-Regular, Menlo, monospace';
  ctx.fillStyle = '#64748b';

  const x0 = Math.ceil(bounds.xMin / xStep) * xStep;
  for (let x = x0; x <= bounds.xMax; x += xStep) {
    const px = sx(x);
    ctx.beginPath();
    ctx.moveTo(px, pad.t);
    ctx.lineTo(px, pad.t + ph);
    ctx.stroke();
    ctx.textAlign = 'center';
    ctx.fillText(`${x.toFixed(xStep < 1 ? 1 : 0)}m`, px, height - 10);
  }

  const y0 = Math.ceil(Math.max(0, bounds.yMin) / yStep) * yStep;
  for (let y = y0; y <= bounds.yMax; y += yStep) {
    const py = sy(y);
    ctx.beginPath();
    ctx.moveTo(pad.l, py);
    ctx.lineTo(pad.l + pw, py);
    ctx.stroke();
    ctx.textAlign = 'right';
    ctx.fillText(`${y.toFixed(yStep < 1 ? 2 : 1)}m`, pad.l - 7, py + 3);
  }

  // Ground plane + active court slab
  const groundY = sy(0);
  ctx.fillStyle = 'rgba(15, 23, 42, 0.85)';
  ctx.fillRect(pad.l, groundY, pw, pad.t + ph - groundY);

  const cLeft = Math.max(pad.l, sx(-sport.arena.halfLengthX));
  const cRight = Math.min(pad.l + pw, sx(sport.arena.halfLengthX));
  ctx.fillStyle = 'rgba(56, 189, 248, 0.25)';
  ctx.fillRect(cLeft, groundY - 2, Math.max(0, cRight - cLeft), 4);

  // NVZ highlight (Pickleball)
  if (sport.arena.nvzDepth) {
    const nvzL = sx(-sport.arena.nvzDepth);
    const nvzR = sx(sport.arena.nvzDepth);
    ctx.fillStyle = 'rgba(245, 158, 11, 0.35)';
    ctx.fillRect(nvzL, groundY - 3, nvzR - nvzL, 5);
  }

  // Net schematic (including suspended FIVB Volleyball bottom_height = 1.43 m)
  if (sport.arena.net) {
    const net = sport.arena.net;
    const nx = sx(0);
    const topY = sy(net.centerHeight);
    const botY = sy(net.bottomHeight || 0);
    ctx.strokeStyle = '#e2e8f0';
    ctx.lineWidth = 2.5;
    ctx.beginPath();
    ctx.moveTo(nx, botY);
    ctx.lineTo(nx, topY);
    ctx.stroke();

    ctx.fillStyle = '#e2e8f0';
    ctx.textAlign = 'left';
    ctx.fillText(
      net.bottomHeight > 0
        ? `Net ${net.bottomHeight.toFixed(2)}–${net.centerHeight.toFixed(2)}m`
        : `Net ${net.centerHeight.toFixed(2)}m`,
      nx + 6,
      topY + 4,
    );
  }

  // Padel FIP glass (0..3m) + wire mesh (3..4m) back walls
  if (sport.arena.enclosure) {
    const enc = sport.arena.enclosure;
    for (const sign of [-1, 1]) {
      const wx = sx(sign * enc.backX);
      ctx.strokeStyle = '#38bdf8';
      ctx.lineWidth = 3;
      ctx.beginPath();
      ctx.moveTo(wx, sy(0));
      ctx.lineTo(wx, sy(enc.backGlassHeight));
      ctx.stroke();

      ctx.strokeStyle = '#f59e0b';
      ctx.setLineDash([4, 3]);
      ctx.beginPath();
      ctx.moveTo(wx, sy(enc.backGlassHeight));
      ctx.lineTo(wx, sy(enc.backWallHeight));
      ctx.stroke();
      ctx.setLineDash([]);
    }
    ctx.fillStyle = '#38bdf8';
    ctx.textAlign = 'left';
    ctx.fillText('Glass 3m', sx(enc.backX) + 5, sy(1.5));
    ctx.fillStyle = '#f59e0b';
    ctx.fillText('Mesh 4m', sx(enc.backX) + 5, sy(3.6));
  }

  // Basketball hoop rim + glass backboard
  if (sport.arena.hoop) {
    const h = sport.arena.hoop;
    ctx.strokeStyle = '#cbd5e1';
    ctx.lineWidth = 3;
    ctx.beginPath();
    ctx.moveTo(sx(h.backboardX), sy(h.backboardMinY));
    ctx.lineTo(sx(h.backboardX), sy(h.backboardMaxY));
    ctx.stroke();

    ctx.strokeStyle = '#f97316';
    ctx.lineWidth = 3.5;
    ctx.beginPath();
    ctx.moveTo(sx(h.hoopX - h.rimRadius), sy(h.rimY));
    ctx.lineTo(sx(h.hoopX + h.rimRadius), sy(h.rimY));
    ctx.stroke();
    ctx.fillStyle = '#f97316';
    ctx.textAlign = 'right';
    ctx.fillText(`Rim ${h.rimY.toFixed(2)}m`, sx(h.hoopX - h.rimRadius) - 6, sy(h.rimY) + 4);
  }

  // Soccer / NFL goal crossbar & upright
  if (sport.arena.goal) {
    const g = sport.arena.goal;
    const gx = sx(g.goalLineX);
    ctx.strokeStyle = g.isUprightAbove ? '#facc15' : '#e2e8f0';
    ctx.lineWidth = 2.5;
    ctx.beginPath();
    ctx.moveTo(gx, sy(0));
    ctx.lineTo(gx, sy(g.uprightTopY));
    ctx.stroke();
    ctx.fillStyle = g.isUprightAbove ? '#facc15' : '#e2e8f0';
    ctx.beginPath();
    ctx.arc(gx, sy(g.crossbarY), 4, 0, Math.PI * 2);
    ctx.fill();
    ctx.textAlign = 'right';
    ctx.fillText(`Bar ${g.crossbarY.toFixed(2)}m`, gx - 6, sy(g.crossbarY) - 6);
  }

  // Ghost trajectory curve
  if (state.showGhost && res.ghost.points.length > 1) {
    ctx.save();
    ctx.strokeStyle = 'rgba(245, 158, 11, 0.72)';
    ctx.lineWidth = 1.8;
    ctx.setLineDash([6, 5]);
    ctx.beginPath();
    res.ghost.points.forEach((pt, idx) => {
      const px = sx(pt.x);
      const py = sy(pt.y);
      if (idx === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    });
    ctx.stroke();
    ctx.restore();
  }

  // Primary live trajectory curve
  if (res.primary.points.length > 1) {
    ctx.strokeStyle = '#38bdf8';
    ctx.lineWidth = 2.6;
    ctx.beginPath();
    res.primary.points.forEach((pt, idx) => {
      const px = sx(pt.x);
      const py = sy(pt.y);
      if (idx === 0) ctx.moveTo(px, py);
      else ctx.lineTo(px, py);
    });
    ctx.stroke();
  }

  // Impact markers
  for (const ev of res.primary.events) {
    const px = sx(ev.x);
    const py = sy(ev.y);
    ctx.fillStyle = '#fb7185';
    ctx.beginPath();
    ctx.arc(px, py, 4.5, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillStyle = '#fda4af';
    ctx.textAlign = 'center';
    ctx.fillText(ev.label, px, Math.max(pad.t + 10, py - 9));
  }

  // Apex marker
  const apx = sx(res.primary.apex.x);
  const apy = sy(res.primary.apex.y);
  ctx.strokeStyle = 'rgba(52, 211, 153, 0.7)';
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(apx - 6, apy);
  ctx.lineTo(apx + 6, apy);
  ctx.moveTo(apx, apy - 6);
  ctx.lineTo(apx, apy + 6);
  ctx.stroke();

  // Animated Hermite ball markers
  const cur = sampleAtTime(res.primary.points, state.playTime);
  if (state.showGhost) {
    const gCur = sampleAtTime(res.ghost.points, state.playTime);
    if (gCur) {
      ctx.fillStyle = 'rgba(245, 158, 11, 0.85)';
      ctx.beginPath();
      ctx.arc(sx(gCur.x), sy(gCur.y), 4.5, 0, Math.PI * 2);
      ctx.fill();
    }
  }
  if (cur) {
    const bx = sx(cur.x);
    const by = sy(cur.y);
    ctx.fillStyle = 'rgba(56, 189, 248, 0.25)';
    ctx.beginPath();
    ctx.arc(bx, by, 11, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillStyle = '#e0f6ff';
    ctx.strokeStyle = '#38bdf8';
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.arc(bx, by, 5.5, 0, Math.PI * 2);
    ctx.fill();
    ctx.stroke();
  }
}

function drawTopCanvas() {
  const res = state.result;
  if (!res) return;
  const sport = getSportMeta(state.sportId);
  const { ctx, width, height } = setupHiDpiCanvas(dom.canvasTop, 220);
  const pad = { l: 50, r: 22, t: 16, b: 30 };
  const pw = width - pad.l - pad.r;
  const ph = height - pad.t - pad.b;

  const bounds = computeTopBounds(sport, res);
  const sx = (x) => pad.l + ((x - bounds.xMin) / (bounds.xMax - bounds.xMin)) * pw;
  const sz = (z) => pad.t + ph * 0.5 + (z / (bounds.zMax - bounds.zMin)) * ph;

  ctx.fillStyle = '#060a11';
  ctx.fillRect(0, 0, width, height);

  // Court surface polygon
  const a = sport.arena;
  const xL = sx(-a.halfLengthX);
  const xR = sx(a.halfLengthX);
  const zT = sz(-a.halfWidthZ);
  const zB = sz(a.halfWidthZ);

  ctx.fillStyle = 'rgba(30, 58, 95, 0.28)';
  ctx.fillRect(xL, zT, xR - xL, zB - zT);
  ctx.strokeStyle = 'rgba(148, 163, 184, 0.45)';
  ctx.lineWidth = 1.4;
  ctx.strokeRect(xL, zT, xR - xL, zB - zT);

  // Centerline & service/attack/NVZ lines
  ctx.strokeStyle = 'rgba(148, 163, 184, 0.3)';
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.moveTo(sx(0), zT);
  ctx.lineTo(sx(0), zB);
  ctx.stroke();

  if (a.serviceLineX > 0) {
    for (const sign of [-1, 1]) {
      const lx = sx(sign * a.serviceLineX);
      ctx.beginPath();
      ctx.moveTo(lx, zT);
      ctx.lineTo(lx, zB);
      ctx.stroke();
    }
  }
  if (a.singlesHalfWidthZ && a.singlesHalfWidthZ < a.halfWidthZ) {
    for (const sign of [-1, 1]) {
      const lz = sz(sign * a.singlesHalfWidthZ);
      ctx.beginPath();
      ctx.moveTo(xL, lz);
      ctx.lineTo(xR, lz);
      ctx.stroke();
    }
  }
  if (a.nvzDepth) {
    ctx.fillStyle = 'rgba(245, 158, 11, 0.14)';
    ctx.fillRect(sx(-a.nvzDepth), zT, sx(a.nvzDepth) - sx(-a.nvzDepth), zB - zT);
  }
  if (a.enclosure) {
    ctx.strokeStyle = '#38bdf8';
    ctx.lineWidth = 2.2;
    ctx.strokeRect(sx(-a.enclosure.backX), sz(-a.enclosure.sideZ), sx(a.enclosure.backX) - sx(-a.enclosure.backX), sz(a.enclosure.sideZ) - sz(-a.enclosure.sideZ));
  }
  if (a.hoop) {
    const h = a.hoop;
    ctx.strokeStyle = '#f97316';
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.arc(sx(h.hoopX), sz(0), Math.max(4, sx(h.hoopX + h.rimRadius) - sx(h.hoopX)), 0, Math.PI * 2);
    ctx.stroke();
  }

  // Z-axis ticks
  ctx.font = '10px ui-monospace, SFMono-Regular, Menlo, monospace';
  ctx.fillStyle = '#64748b';
  ctx.textAlign = 'right';
  const zStep = niceStep(bounds.zMax - bounds.zMin);
  const zStart = Math.ceil(bounds.zMin / zStep) * zStep;
  for (let z = zStart; z <= bounds.zMax; z += zStep) {
    const py = sz(z);
    if (py >= pad.t + 6 && py <= pad.t + ph - 4) {
      ctx.fillText(`${z.toFixed(zStep < 1 ? 1 : 0)}m`, pad.l - 7, py + 3);
    }
  }

  // Ghost curve (X-Z)
  if (state.showGhost && res.ghost.points.length > 1) {
    ctx.save();
    ctx.strokeStyle = 'rgba(245, 158, 11, 0.72)';
    ctx.lineWidth = 1.7;
    ctx.setLineDash([6, 5]);
    ctx.beginPath();
    res.ghost.points.forEach((pt, idx) => {
      if (idx === 0) ctx.moveTo(sx(pt.x), sz(pt.z));
      else ctx.lineTo(sx(pt.x), sz(pt.z));
    });
    ctx.stroke();
    ctx.restore();
  }

  // Primary curve (X-Z)
  if (res.primary.points.length > 1) {
    ctx.strokeStyle = '#38bdf8';
    ctx.lineWidth = 2.4;
    ctx.beginPath();
    res.primary.points.forEach((pt, idx) => {
      if (idx === 0) ctx.moveTo(sx(pt.x), sz(pt.z));
      else ctx.lineTo(sx(pt.x), sz(pt.z));
    });
    ctx.stroke();
  }

  // Bounce / impact markers
  for (const ev of res.primary.events) {
    ctx.fillStyle = '#fb7185';
    ctx.beginPath();
    ctx.arc(sx(ev.x), sz(ev.z), 4, 0, Math.PI * 2);
    ctx.fill();
  }

  // Animated Hermite ball
  const cur = sampleAtTime(res.primary.points, state.playTime);
  if (cur) {
    ctx.fillStyle = '#e0f6ff';
    ctx.strokeStyle = '#38bdf8';
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.arc(sx(cur.x), sz(cur.z), 5, 0, Math.PI * 2);
    ctx.fill();
    ctx.stroke();
  }
}

function updatePlaybackReadout() {
  const res = state.result;
  if (!res) return;
  const duration = res.params.duration;
  const frac = Math.max(0, Math.min(1, state.playTime / Math.max(1e-6, duration)));
  dom.scrubber.value = String(Math.round(frac * 1000));
  const cur = sampleAtTime(res.primary.points, state.playTime);
  if (cur) {
    dom.scrubReadout.textContent =
      `t=${cur.t.toFixed(3)}s · (${cur.x.toFixed(2)}, ${cur.y.toFixed(2)}, ${cur.z.toFixed(2)}) m · ${cur.speed.toFixed(1)} m/s`;
  }
}

function drawAllCanvases() {
  drawSideCanvas();
  drawTopCanvas();
  updatePlaybackReadout();
}

function tickAnimation(nowMs) {
  if (state.lastFrameMs > 0 && state.playing && state.result) {
    const dtSec = Math.min(0.05, (nowMs - state.lastFrameMs) / 1000);
    const dur = state.result.params.duration;
    state.playTime += dtSec * state.playbackSpeed;
    if (state.playTime > dur) {
      state.playTime = state.playTime % dur;
    }
    drawAllCanvases();
  }
  state.lastFrameMs = nowMs;
  requestAnimationFrame(tickAnimation);
}

async function runOracleSuite() {
  if (!state.wasm || state.oracleRunning) return;
  state.oracleRunning = true;
  dom.btnRunOracle.disabled = true;
  dom.oracleSummary.classList.remove('pass');
  dom.oracleSummary.textContent = 'Running 800,000 Q32.32 steps in WebAssembly SIMD128…';

  let passed = 0;
  let totalMs = 0;

  for (const entry of CANONICAL_BENCH_ORACLES) {
    // Yield a frame so the browser paints incremental verification rows smoothly.
    await new Promise((r) => requestAnimationFrame(r));
    const result = runCanonicalOracleSport(state.wasm, entry, 100_000);
    totalMs += result.elapsedMs;
    if (result.matched) passed++;

    const tr = document.getElementById(`oracle-row-${entry.sportId}`);
    if (tr) {
      tr.innerHTML = `
        <td>${entry.name}</td>
        <td class="mono">${result.hashHex}</td>
        <td class="mono">${(result.stepsPerSec / 1e6).toFixed(2)}M/s (${result.nsPerStep.toFixed(0)} ns)</td>
        <td><span class="${result.matched ? 'pill-pass' : 'pill-fail'}">${result.matched ? 'BIT-EXACT' : 'MISMATCH'}</span></td>
      `;
    }
  }

  const totalRate = (800_000 / Math.max(0.001, totalMs) / 1000).toFixed(2);
  dom.oracleSummary.textContent = `${passed}/${CANONICAL_BENCH_ORACLES.length} BIT-EXACT vs Native Rust ARM64/x86_64 · 800,000 Q32.32 steps in ${totalMs.toFixed(1)} ms (${totalRate}M steps/s)`;
  if (passed === CANONICAL_BENCH_ORACLES.length) {
    dom.oracleSummary.classList.add('pass');
  }

  state.oracleRunning = false;
  dom.btnRunOracle.disabled = false;
}

function wireEvents() {
  dom.selectSurface.addEventListener('change', () => {
    state.params.surfaceId = Number(dom.selectSurface.value);
    recompute();
  });
  dom.selectHz.addEventListener('change', () => {
    state.params.simHz = Number(dom.selectHz.value);
    recompute();
  });
  dom.inputSeed.addEventListener('change', () => {
    state.params.seed = Math.max(0, Math.round(Number(dom.inputSeed.value) || 0));
    recompute();
  });
  dom.toggleGhost.addEventListener('change', () => {
    state.showGhost = dom.toggleGhost.checked;
    drawAllCanvases();
  });
  dom.btnReset.addEventListener('click', () => {
    const sport = getSportMeta(state.sportId);
    const preset = sport.presets.find((p) => p.id === state.presetId) || sport.presets[0];
    applyPreset(sport, preset);
  });
  dom.btnPlay.addEventListener('click', () => {
    state.playing = !state.playing;
    dom.btnPlay.textContent = state.playing ? 'Pause' : 'Play';
  });
  dom.btnReplay.addEventListener('click', () => {
    state.playTime = 0;
    state.playing = true;
    dom.btnPlay.textContent = 'Pause';
    drawAllCanvases();
  });
  dom.selectPlaybackSpeed.addEventListener('change', () => {
    state.playbackSpeed = Number(dom.selectPlaybackSpeed.value) || 0.25;
  });
  dom.scrubber.addEventListener('input', () => {
    if (!state.result) return;
    state.playing = false;
    dom.btnPlay.textContent = 'Play';
    state.playTime = (Number(dom.scrubber.value) / 1000) * state.result.params.duration;
    drawAllCanvases();
  });
  dom.btnRunOracle.addEventListener('click', runOracleSuite);

  for (const tab of document.querySelectorAll('.code-tabs .tab')) {
    tab.addEventListener('click', () => {
      state.codeLang = tab.dataset.lang;
      for (const t of document.querySelectorAll('.code-tabs .tab')) {
        t.classList.toggle('active', t === tab);
      }
      updateCodeSnippet();
    });
  }

  const copyText = async (text, btn) => {
    try {
      await navigator.clipboard.writeText(text);
      const prev = btn.textContent;
      btn.textContent = 'Copied';
      setTimeout(() => {
        btn.textContent = prev;
      }, 1200);
    } catch {
      // Clipboard API unavailable in restricted contexts
    }
  };

  dom.btnCopyHash.addEventListener('click', () => {
    if (state.result) copyText(state.result.primary.finalHashHex, dom.btnCopyHash);
  });
  dom.btnCopyCode.addEventListener('click', () => {
    copyText(dom.codeSnippet.textContent || '', dom.btnCopyCode);
  });

  window.addEventListener('keydown', (e) => {
    if (e.target && ['INPUT', 'SELECT', 'TEXTAREA'].includes(e.target.tagName)) return;
    if (e.key >= '1' && e.key <= '8') {
      selectSport(Number(e.key) - 1);
    } else if (e.code === 'Space') {
      e.preventDefault();
      dom.btnPlay.click();
    } else if (e.key === 'r' || e.key === 'R') {
      dom.btnReplay.click();
    }
  });

  window.addEventListener('resize', () => drawAllCanvases());
}

async function boot() {
  buildSportBar();
  buildHzSelect();
  buildOracleTableInitial();
  wireEvents();

  try {
    const wasm = await loadAgonWasm(new URL('./agon_wasm.wasm', import.meta.url));
    state.wasm = wasm;
    const hw = wasm.hardwareInfo();
    const importsCount = WebAssembly.Module.imports(wasm.module).length;
    const exportsCount = WebAssembly.Module.exports(wasm.module).length;
    const kb = (wasm.bytes.byteLength / 1024).toFixed(1);

    dom.badgeWasm.className = 'badge badge-ok';
    dom.badgeWasm.textContent = `WASM Ready · ${kb} KB · ${exportsCount} exports`;
    dom.badgeSimd.className = hw.simd128Compiled ? 'badge badge-ok' : 'badge badge-pending';
    dom.badgeSimd.textContent = `SIMD128: ${hw.simd128Compiled ? 'ACTIVE' : 'OFF'} (ABI v${wasm.abiVersion})`;
    dom.badgeImports.className = importsCount === 0 ? 'badge badge-ok' : 'badge badge-err';
    dom.badgeImports.textContent = `Imports: ${importsCount}`;

    selectSport(0, 0);
    requestAnimationFrame(tickAnimation);
  } catch (err) {
    dom.badgeWasm.className = 'badge badge-err';
    dom.badgeWasm.textContent = `WASM Load Failed: ${err.message}`;
    console.error(err);
  }
}

boot();
