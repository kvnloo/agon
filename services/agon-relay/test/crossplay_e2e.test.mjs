// SPDX-License-Identifier: AGPL-3.0-or-later
//
// End-to-End 2-Client Localhost Cross-Play GGPO Rollback Integration Suite.
//
// Spawns the real Go `agon-relay` binary over ephemeral localhost UDP + HTTP/WS
// sockets and drives REAL Q32.32 physics rollback sessions:
//   - Native Rust UDP peer (`agon-relay-peer`, Q32.32 RollbackSession<32/64>)
//   - WebAssembly SIMD128 WebSocket peer (`crates/agon-wasm`, AgonWasmRollback)
//
// Proves:
//   1. Exact Rust <-> Go parity on `negotiate_match_sim_hz` across 10 hardware pairs.
//   2. Cross-transport & cross-ISA rollback (Native ARM64/x86_64 UDP <-> WASM SIMD128 WS,
//      1000 Hz rig vs 120 Hz phone -> negotiates 240 Hz) under 5% loss & 10 ms jitter:
//      0 FNV-1a desyncs + exact lockstep oracle parity.
//   3. Ultra-rate 2,000 Hz negotiation (two 1000 Hz 64-core rigs over UDP <-> UDP,
//      64-frame ring buffer) under 5% loss & 10 ms jitter: 0 FNV-1a desyncs.
//   4. Multi-sport team cross-play: 5v5 Basketball (480 Hz UDP <-> UDP) and
//      2v2 Padel (480 Hz UDP <-> WebSocket) with 0 FNV-1a desyncs.
//   5. Live 1-ULP sabotage negative control caught immediately by Go relay Desync Auditor.

import test from 'node:test';
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import readline from 'node:readline';
import { fileURLToPath } from 'node:url';

import { loadAgonWasm, AgonWasmRollback } from '../../../crates/agon-wasm/js/agon_wasm.mjs';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const RELAY_DIR = path.resolve(__dirname, '..');
const REPO_ROOT = path.resolve(RELAY_DIR, '../..');
const TARGET_DIR = process.env.CARGO_TARGET_DIR || path.join(REPO_ROOT, 'target');
const PEER_BIN = path.join(TARGET_DIR, 'release/agon-relay-peer');
const WASM_PATH = path.join(TARGET_DIR, 'wasm32-unknown-unknown/release/agon_wasm.wasm');

const MAGIC = [0x41, 0x47, 0x4e, 0x31]; // "AGN1"
const PROTO_VER = 1;
const MSG_JOIN_QUEUE = 0x01;
const MSG_MATCH_START = 0x03;
const MSG_INPUT_BUNDLE = 0x04;
const MSG_SYNC_HASH = 0x05;
const MSG_DESYNC_ALERT = 0x06;
const MSG_LEAVE = 0x09;

const BTN_CHARGE = 1 << 0;
const BTN_STRIKE = 1 << 1;
const BTN_DIVE = 1 << 2;

const INPUT_BUNDLE_HDR = 38;
const INPUT_ENTRY_SIZE = 44;
const MAX_INPUT_ENTRIES = 64;
const SCALE_Q32 = 4294967296.0;

let tmpDir = '';
let relayBin = '';
let wasmMod = null;

function toHex64(v) {
  return `0x${BigInt.asUintN(64, BigInt(v)).toString(16).padStart(16, '0')}`;
}

function fixedFromF64(v) {
  return BigInt(Math.round(v * SCALE_Q32));
}

function f64FromFixed(raw) {
  return Number(raw) / SCALE_Q32;
}

/**
 * Exact mirror of `synthetic_input()` in `crates/agon/src/bin/agon-relay-peer.rs`.
 */
function syntheticInput(frame, athleteIdx, perTeam, captainOnly) {
  const f = BigInt(frame);
  const a = BigInt(athleteIdx);
  if (captainOnly && athleteIdx % perTeam !== 0) {
    return {
      moveX: 0,
      moveZ: 0,
      aimX: 0,
      aimZ: 0,
      shotType: 0,
      chargeHeld: false,
      strikePressed: false,
      divePressed: false,
    };
  }
  const phase = f / 9n + a * 17n;
  const mxSel = Number((phase + ((f / 7n) & 1n)) % 4n);
  const moveX = mxSel === 0 ? 0.75 : mxSel === 1 ? -0.75 : mxSel === 2 ? 0.25 : 0.0;
  const mzSel = Number((phase / 2n + ((f / 11n) & 1n)) % 4n);
  const moveZ = mzSel === 0 ? 0.75 : mzSel === 1 ? -0.75 : mzSel === 2 ? 0.5 : 0.0;
  const aimX = athleteIdx < perTeam ? 1.0 : -1.0;
  const aimZ = (f / 19n) % 2n === 0n ? 0.5 : -0.5;
  const shotType = Number((f / 23n + a) % 7n);
  const mod23 = Number(f % 23n);
  const chargeHeld = mod23 >= 10 && mod23 <= 18;
  const strikePressed = mod23 === 19;
  const divePressed = f % 97n === (a * 7n) % 97n;
  return { moveX, moveZ, aimX, aimZ, shotType, chargeHeld, strikePressed, divePressed };
}

function writeHeader(dv, msgType, seq) {
  dv.setUint8(0, MAGIC[0]);
  dv.setUint8(1, MAGIC[1]);
  dv.setUint8(2, MAGIC[2]);
  dv.setUint8(3, MAGIC[3]);
  dv.setUint8(4, PROTO_VER);
  dv.setUint8(5, msgType);
  dv.setUint16(6, 0, true);
  dv.setUint32(8, seq >>> 0, true);
}

function encodeJoinQueue({
  seq,
  sportId,
  surfaceId,
  athletesPerTeam,
  hw,
  displayHz,
  roomCode,
  nonce,
}) {
  const buf = new ArrayBuffer(53);
  const u8 = new Uint8Array(buf);
  const dv = new DataView(buf);
  writeHeader(dv, MSG_JOIN_QUEUE, seq);
  dv.setUint8(12, sportId);
  dv.setUint8(13, surfaceId);
  dv.setUint8(14, athletesPerTeam);
  dv.setUint8(15, hw.arch_id);
  dv.setUint8(16, hw.simd_tier);
  dv.setUint8(17, hw.accelerator);
  dv.setUint8(18, hw.unified_memory ? 1 : 0);
  dv.setUint16(19, hw.logical_cores, true);
  dv.setUint16(21, hw.cache_line_bytes ?? 64, true);
  dv.setUint16(23, hw.preferred_soa_tile ?? 16, true);
  dv.setUint32(25, displayHz >>> 0, true);
  const encodedRoom = new TextEncoder().encode(roomCode || '');
  u8.set(encodedRoom.subarray(0, 16), 29);
  dv.setBigUint64(45, BigInt.asUintN(64, BigInt(nonce)), true);
  return u8;
}

function decodeMatchStart(u8) {
  if (u8.byteLength !== 136) return null;
  const dv = new DataView(u8.buffer, u8.byteOffset, u8.byteLength);
  if (dv.getUint8(5) !== MSG_MATCH_START) return null;
  const launchRaw = [];
  for (let i = 0; i < 9; i++) {
    launchRaw.push(dv.getBigInt64(64 + i * 8, true));
  }
  return {
    matchId: dv.getBigUint64(12, true),
    sessionToken: dv.getBigUint64(20, true),
    seed: dv.getBigUint64(28, true),
    sportId: dv.getUint8(36),
    surfaceId: dv.getUint8(37),
    athletesPerTeam: dv.getUint8(38),
    peerSlot: dv.getUint8(39),
    localMask: dv.getUint32(40, true),
    remoteMask: dv.getUint32(44, true),
    negotiatedSimHz: dv.getUint32(48, true),
    peerARecHz: dv.getUint32(52, true),
    peerBRecHz: dv.getUint32(56, true),
    rollbackWindow: dv.getUint16(60, true),
    inputDelayFrames: dv.getUint16(62, true),
    launchRaw,
  };
}

function encodeInputBundle(seq, matchId, token, senderSlot, ackFrame, entries) {
  const count = Math.min(entries.length, MAX_INPUT_ENTRIES);
  const buf = new ArrayBuffer(INPUT_BUNDLE_HDR + count * INPUT_ENTRY_SIZE);
  const dv = new DataView(buf);
  writeHeader(dv, MSG_INPUT_BUNDLE, seq);
  dv.setBigUint64(12, matchId, true);
  dv.setBigUint64(20, token, true);
  dv.setUint8(28, senderSlot);
  dv.setUint8(29, count);
  dv.setBigUint64(30, BigInt(ackFrame), true);

  let off = INPUT_BUNDLE_HDR;
  for (let i = 0; i < count; i++) {
    const e = entries[i];
    let btns = 0;
    if (e.inp.chargeHeld) btns |= BTN_CHARGE;
    if (e.inp.strikePressed) btns |= BTN_STRIKE;
    if (e.inp.divePressed) btns |= BTN_DIVE;
    dv.setBigUint64(off, BigInt(e.frame), true);
    dv.setUint8(off + 8, e.athleteIdx);
    dv.setUint8(off + 9, e.inp.shotType);
    dv.setUint8(off + 10, btns);
    dv.setUint8(off + 11, 0);
    dv.setBigInt64(off + 12, fixedFromF64(e.inp.moveX), true);
    dv.setBigInt64(off + 20, fixedFromF64(e.inp.moveZ), true);
    dv.setBigInt64(off + 28, fixedFromF64(e.inp.aimX), true);
    dv.setBigInt64(off + 36, fixedFromF64(e.inp.aimZ), true);
    off += INPUT_ENTRY_SIZE;
  }
  return new Uint8Array(buf);
}

function decodeInputBundle(u8) {
  if (u8.byteLength < INPUT_BUNDLE_HDR) return null;
  const dv = new DataView(u8.buffer, u8.byteOffset, u8.byteLength);
  if (dv.getUint8(5) !== MSG_INPUT_BUNDLE) return null;
  const matchId = dv.getBigUint64(12, true);
  const count = dv.getUint8(29);
  const ackFrame = dv.getBigUint64(30, true);
  if (u8.byteLength !== INPUT_BUNDLE_HDR + count * INPUT_ENTRY_SIZE) return null;
  const entries = [];
  let off = INPUT_BUNDLE_HDR;
  for (let i = 0; i < count; i++) {
    const btns = dv.getUint8(off + 10);
    entries.push({
      frame: dv.getBigUint64(off, true),
      athleteIdx: dv.getUint8(off + 8),
      shotType: dv.getUint8(off + 9),
      chargeHeld: (btns & BTN_CHARGE) !== 0,
      strikePressed: (btns & BTN_STRIKE) !== 0,
      divePressed: (btns & BTN_DIVE) !== 0,
      moveX: f64FromFixed(dv.getBigInt64(off + 12, true)),
      moveZ: f64FromFixed(dv.getBigInt64(off + 20, true)),
      aimX: f64FromFixed(dv.getBigInt64(off + 28, true)),
      aimZ: f64FromFixed(dv.getBigInt64(off + 36, true)),
    });
    off += INPUT_ENTRY_SIZE;
  }
  return { matchId, ackFrame, entries };
}

function encodeSyncHash(seq, matchId, token, slot, confirmedFrame, stateHash) {
  const buf = new ArrayBuffer(48);
  const dv = new DataView(buf);
  writeHeader(dv, MSG_SYNC_HASH, seq);
  dv.setBigUint64(12, matchId, true);
  dv.setBigUint64(20, token, true);
  dv.setUint8(28, slot);
  dv.setBigUint64(32, BigInt(confirmedFrame), true);
  dv.setBigUint64(40, BigInt.asUintN(64, stateHash), true);
  return new Uint8Array(buf);
}

function decodeDesyncAlert(u8) {
  if (u8.byteLength !== 44) return null;
  const dv = new DataView(u8.buffer, u8.byteOffset, u8.byteLength);
  if (dv.getUint8(5) !== MSG_DESYNC_ALERT) return null;
  return {
    matchId: dv.getBigUint64(12, true),
    frame: Number(dv.getBigUint64(20, true)),
    hashPeer0: toHex64(dv.getBigUint64(28, true)),
    hashPeer1: toHex64(dv.getBigUint64(36, true)),
  };
}

function encodeLeave(seq, matchId, token, reason = 0) {
  const buf = new ArrayBuffer(29);
  const dv = new DataView(buf);
  writeHeader(dv, MSG_LEAVE, seq);
  dv.setBigUint64(12, matchId, true);
  dv.setBigUint64(20, token, true);
  dv.setUint8(28, reason);
  return new Uint8Array(buf);
}

/**
 * Spawn the live Go `agon-relay` process on ephemeral localhost ports.
 */
async function startGoRelay({ dropPct = 0, jitterMs = 0, netemSeed = 20261207, fixedSeed = 0 } = {}) {
  const args = [
    '-udp-addr', '127.0.0.1:0',
    '-http-addr', '127.0.0.1:0',
    '-netem-drop-pct', String(dropPct),
    '-netem-jitter-ms', String(jitterMs),
    '-netem-seed', String(netemSeed),
    '-print-ready-json',
  ];
  if (fixedSeed) {
    args.push('-fixed-seed', String(fixedSeed));
  }

  const proc = spawn(relayBin, args, { stdio: ['ignore', 'pipe', 'pipe'] });
  const rl = readline.createInterface({ input: proc.stdout });
  let stderr = '';
  proc.stderr.on('data', (d) => { stderr += d.toString(); });

  const ready = await new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(`agon-relay startup timeout; stderr=${stderr}`)), 5000);
    rl.once('line', (line) => {
      clearTimeout(timer);
      try {
        resolve(JSON.parse(line));
      } catch (e) {
        reject(new Error(`invalid ready JSON: ${line} (${e})`));
      }
    });
    proc.once('exit', (code) => {
      clearTimeout(timer);
      reject(new Error(`agon-relay exited early (${code}): ${stderr}`));
    });
  });

  return {
    proc,
    udpAddr: ready.udp_addr,
    httpAddr: ready.http_addr,
    wsUrl: ready.ws_url,
    httpBase: `http://${ready.http_addr}`,
    async stop() {
      rl.close();
      if (proc.exitCode === null) {
        proc.kill('SIGTERM');
        await new Promise((res) => {
          const t = setTimeout(() => { proc.kill('SIGKILL'); res(); }, 2000);
          proc.once('exit', () => { clearTimeout(t); res(); });
        });
      }
    },
  };
}

/**
 * Spawn one native Rust UDP GGPO rollback peer (`agon-relay-peer`).
 */
function spawnNativeUdpPeer({
  relayAddr,
  sport,
  surface = 255,
  athletesPerTeam = 1,
  room,
  cores = 18,
  displayHz = 240,
  frames = 600,
  redundancy = 12,
  checkpointEvery = 60,
  tickIntervalUs = 600,
  captainOnly = false,
  sabotageUlp = 0,
  nonce,
}) {
  const args = [
    '--relay', relayAddr,
    '--sport', String(sport),
    '--surface', String(surface),
    '--athletes-per-team', String(athletesPerTeam),
    '--room', room,
    '--cores', String(cores),
    '--display-hz', String(displayHz),
    '--frames', String(frames),
    '--redundancy', String(redundancy),
    '--checkpoint-every', String(checkpointEvery),
    '--tick-interval-us', String(tickIntervalUs),
    '--sabotage-ulp', String(sabotageUlp),
    '--nonce', String(nonce),
  ];
  if (captainOnly) args.push('--captain-only');

  return new Promise((resolve, reject) => {
    const child = spawn(PEER_BIN, args, { stdio: ['ignore', 'pipe', 'pipe'] });
    let stdout = '';
    let stderr = '';
    child.stdout.on('data', (d) => { stdout += d.toString(); });
    child.stderr.on('data', (d) => { stderr += d.toString(); });
    child.once('exit', (code) => {
      if (code !== 0) {
        reject(new Error(`agon-relay-peer exited ${code}: stderr=${stderr} stdout=${stdout}`));
        return;
      }
      try {
        resolve(JSON.parse(stdout.trim()));
      } catch (e) {
        reject(new Error(`invalid peer JSON: ${stdout} (${e})`));
      }
    });
  });
}

/**
 * Run a real WASM SIMD128 (`AgonWasmRollback`) peer connected over RFC 6455 WebSocket.
 */
async function runWasmWebSocketPeer({
  wsUrl,
  sport,
  surface = 255,
  athletesPerTeam = 1,
  room,
  cores = 8,
  displayHz = 120,
  frames = 600,
  redundancy = 12,
  checkpointEvery = 60,
  tickIntervalMs = 1,
  sabotageUlp = 0,
  nonce,
}) {
  const ws = new WebSocket(wsUrl);
  ws.binaryType = 'arraybuffer';

  const inbox = [];
  ws.addEventListener('message', (ev) => {
    inbox.push(new Uint8Array(ev.data));
  });

  await new Promise((resolve, reject) => {
    const t = setTimeout(() => reject(new Error('WebSocket open timeout')), 5000);
    ws.addEventListener('open', () => { clearTimeout(t); resolve(); }, { once: true });
    ws.addEventListener('error', (e) => { clearTimeout(t); reject(e); }, { once: true });
  });

  let seq = 1;
  ws.send(encodeJoinQueue({
    seq: seq++,
    sportId: sport,
    surfaceId: surface,
    athletesPerTeam,
    hw: {
      arch_id: 3, // wasm32
      simd_tier: 1, // WasmSimd128
      accelerator: 5, // WebGpu
      unified_memory: false,
      logical_cores: cores,
    },
    displayHz,
    roomCode: room,
    nonce,
  }));

  // Wait for MatchStart from relay.
  let start = null;
  const joinDeadline = Date.now() + 10_000;
  while (!start) {
    if (Date.now() > joinDeadline) throw new Error('WASM WS peer timed out waiting for MatchStart');
    while (inbox.length > 0) {
      const msg = inbox.shift();
      const decoded = decodeMatchStart(msg);
      if (decoded) {
        start = decoded;
        break;
      }
    }
    if (!start) await new Promise((r) => setTimeout(r, 2));
  }

  const pos = [
    f64FromFixed(start.launchRaw[0] + BigInt(sabotageUlp)),
    f64FromFixed(start.launchRaw[1]),
    f64FromFixed(start.launchRaw[2]),
  ];
  const vel = [
    f64FromFixed(start.launchRaw[3]),
    f64FromFixed(start.launchRaw[4]),
    f64FromFixed(start.launchRaw[5]),
  ];
  const omega = [
    f64FromFixed(start.launchRaw[6]),
    f64FromFixed(start.launchRaw[7]),
    f64FromFixed(start.launchRaw[8]),
  ];

  const session = new AgonWasmRollback(
    wasmMod,
    start.sportId,
    start.surfaceId,
    start.seed,
    start.negotiatedSimHz,
    start.athletesPerTeam,
    start.localMask,
    pos,
    vel,
    omega,
  );

  const perTeam = start.athletesPerTeam;
  const localStart = start.peerSlot === 0 ? 0 : perTeam;
  const maxPrediction = 24;
  const maxFramesPerBundle = Math.max(1, Math.min(redundancy, Math.floor(MAX_INPUT_ENTRIES / perTeam)));
  const localHistory = [];
  let remoteAckFrame = 0n;
  let lastSyncSent = 0;
  let windowOverflows = 0;
  const desyncAlerts = [];

  const sendBundle = () => {
    if (localHistory.length === 0) return;
    const latest = localHistory.length - 1;
    const redStart = Math.max(0, latest - maxFramesPerBundle + 1);
    const startF = Math.min(Number(remoteAckFrame), redStart, latest);
    const endF = Math.min(latest, startF + maxFramesPerBundle - 1);
    const entries = [];
    for (let f = startF; f <= endF; f++) {
      for (const item of localHistory[f]) {
        entries.push({ frame: f, athleteIdx: item.athleteIdx, inp: item.inp });
      }
    }
    ws.send(encodeInputBundle(
      seq++,
      start.matchId,
      start.sessionToken,
      start.peerSlot,
      session.confirmedFrame,
      entries,
    ));
  };

  let lastKeepalive = Date.now();
  let lastTickAt = 0;
  let finalSyncSentAt = 0;
  const deadline = Date.now() + 30_000;

  try {
    while (true) {
      if (Date.now() > deadline) {
        throw new Error(
          `WASM WS peer timeout (cur=${session.currentFrame}, conf=${session.confirmedFrame}/${frames})`,
        );
      }

      // 1. Drain inbound WebSocket binary frames.
      while (inbox.length > 0) {
        const pkt = inbox.shift();
        if (pkt.byteLength < 12) continue;
        const msgType = pkt[5];
        if (msgType === MSG_INPUT_BUNDLE) {
          const b = decodeInputBundle(pkt);
          if (b && b.matchId === start.matchId) {
            if (b.ackFrame > remoteAckFrame) remoteAckFrame = b.ackFrame;
            for (const e of b.entries) {
              const ev = session.receiveRemote(
                e.frame,
                e.athleteIdx,
                e.moveX,
                e.moveZ,
                e.aimX,
                e.aimZ,
                e.shotType,
                e.chargeHeld,
                e.strikePressed,
                e.divePressed,
              );
              if (ev === 4) windowOverflows++;
            }
          }
        } else if (msgType === MSG_DESYNC_ALERT) {
          const alert = decodeDesyncAlert(pkt);
          if (alert && alert.matchId === start.matchId) {
            desyncAlerts.push(alert);
          }
        }
      }

      // 2. Emit periodic confirmed-frame FNV-1a SyncHash checkpoints.
      const cf = Number(session.confirmedFrame);
      if (checkpointEvery > 0) {
        const nextCp = lastSyncSent + checkpointEvery;
        if (cf >= nextCp && nextCp <= frames) {
          const h = session.hashAtFrame(nextCp);
          ws.send(encodeSyncHash(seq++, start.matchId, start.sessionToken, start.peerSlot, nextCp, h));
          lastSyncSent = nextCp;
        }
      }

      // 3. Advance local WASM simulation with GGPO prediction-horizon flow control.
      const cur = Number(session.currentFrame);
      const lead = cur - Number(session.confirmedFrame);
      const now = Date.now();
      if (cur < frames && lead < maxPrediction && now - lastTickAt >= tickIntervalMs) {
        const captainIdx = localStart;
        const capInp = syntheticInput(cur, captainIdx, perTeam, true);
        session.advanceLocal(
          captainIdx,
          capInp.moveX,
          capInp.moveZ,
          capInp.aimX,
          capInp.aimZ,
          capInp.shotType,
          capInp.chargeHeld,
          capInp.strikePressed,
          capInp.divePressed,
        );
        const frameInputs = [];
        for (let i = 0; i < perTeam; i++) {
          const aIdx = localStart + i;
          frameInputs.push({
            athleteIdx: aIdx,
            inp: syntheticInput(cur, aIdx, perTeam, true),
          });
        }
        localHistory.push(frameInputs);
        sendBundle();
        lastKeepalive = now;
        lastTickAt = now;
      } else if (now - lastKeepalive >= 4) {
        sendBundle();
        lastKeepalive = now;
      }

      // 4. Completion drain.
      if (Number(session.currentFrame) >= frames && Number(session.confirmedFrame) >= frames) {
        if (!finalSyncSentAt) {
          const finFrame = Number(session.confirmedFrame);
          const finHash = session.confirmedHash();
          ws.send(encodeSyncHash(seq++, start.matchId, start.sessionToken, start.peerSlot, finFrame, finHash));
          sendBundle();
          finalSyncSentAt = Date.now();
        }
        const opponentCaughtUp = Number(remoteAckFrame) >= frames;
        if (Date.now() - finalSyncSentAt >= (opponentCaughtUp ? 45 : 250)) {
          break;
        }
      }

      await new Promise((r) => setTimeout(r, 1));
    }

    ws.send(encodeLeave(seq++, start.matchId, start.sessionToken, 0));

    return {
      match_id: Number(start.matchId),
      seed: start.seed.toString(),
      peer_slot: start.peerSlot,
      sport_id: start.sportId,
      athletes_per_team: start.athletesPerTeam,
      negotiated_sim_hz: start.negotiatedSimHz,
      peer_a_rec_hz: start.peerARecHz,
      peer_b_rec_hz: start.peerBRecHz,
      rollback_window: start.rollbackWindow,
      current_frame: Number(session.currentFrame),
      confirmed_frame: Number(session.confirmedFrame),
      confirmed_hash: toHex64(session.confirmedHash()),
      total_rollbacks: Number(session.totalRollbacks),
      max_rollback_depth: session.maxDepth,
      window_overflows: windowOverflows,
      launch_raw: start.launchRaw.map((v) => v.toString()).join(','),
      desync_alerts: desyncAlerts,
    };
  } finally {
    session.free();
    ws.close();
  }
}

/**
 * Compute exact zero-latency single-process Q32.32 ground-truth oracle hash.
 */
function runLockstepOracle({ sport, surface = 255, seed, simHz, athletesPerTeam, frames, launchRaw, captainOnly }) {
  const args = [
    '--lockstep-oracle',
    '--sport', String(sport),
    '--surface', String(surface),
    '--seed', String(seed),
    '--sim-hz', String(simHz),
    '--athletes-per-team', String(athletesPerTeam),
    '--frames', String(frames),
    '--launch-raw', launchRaw,
  ];
  if (captainOnly) args.push('--captain-only');
  const res = spawnSync(PEER_BIN, args, { encoding: 'utf8' });
  assert.equal(res.status, 0, `oracle failed: ${res.stderr}`);
  return JSON.parse(res.stdout.trim());
}

test.before(async () => {
  tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'agon-relay-e2e-'));
  relayBin = path.join(tmpDir, 'agon-relay');
  const buildGo = spawnSync('go', ['build', '-o', relayBin, './cmd/agon-relay'], {
    cwd: RELAY_DIR,
    encoding: 'utf8',
  });
  assert.equal(buildGo.status, 0, `go build failed: ${buildGo.stderr}`);

  if (!fs.existsSync(PEER_BIN)) {
    const buildRust = spawnSync('cargo', ['build', '--release', '-p', 'agon', '--bin', 'agon-relay-peer'], {
      cwd: REPO_ROOT,
      encoding: 'utf8',
    });
    assert.equal(buildRust.status, 0, `cargo build agon-relay-peer failed: ${buildRust.stderr}`);
  }
  if (!fs.existsSync(WASM_PATH)) {
    const buildWasm = spawnSync('bash', ['crates/agon-wasm/scripts/build.sh'], {
      cwd: REPO_ROOT,
      encoding: 'utf8',
    });
    assert.equal(buildWasm.status, 0, `agon-wasm build failed: ${buildWasm.stderr}`);
  }
  wasmMod = await loadAgonWasm(WASM_PATH);
});

test.after(() => {
  if (tmpDir) {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});

test('1. Cross-language parity: Go relay /v1/negotiate matches Rust agon::negotiate_match_sim_hz across 10 hardware pairs', async () => {
  const relay = await startGoRelay();
  try {
    const rustOut = spawnSync(PEER_BIN, ['--verify-negotiate'], { encoding: 'utf8' });
    assert.equal(rustOut.status, 0, rustOut.stderr);
    const cases = JSON.parse(rustOut.stdout.trim());
    assert.equal(cases.length, 10);

    for (const tc of cases) {
      const resp = await fetch(`${relay.httpBase}/v1/negotiate`, {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ peer_a: tc.peer_a, peer_b: tc.peer_b }),
      });
      assert.equal(resp.status, 200);
      const goRes = await resp.json();
      assert.equal(goRes.peer_a_recommended_hz, tc.rust_rec_a, `${tc.name} rec_a mismatch`);
      assert.equal(goRes.peer_b_recommended_hz, tc.rust_rec_b, `${tc.name} rec_b mismatch`);
      assert.equal(goRes.negotiated_sim_hz, tc.rust_negotiated_sim_hz, `${tc.name} negotiated_sim_hz mismatch`);
    }
  } finally {
    await relay.stop();
  }
});

test('2. Cross-play UDP <-> WebSocket rollback: Native Rust 1000Hz Rig vs WASM SIMD128 120Hz Phone -> negotiates 240Hz (5% loss, 10ms jitter, 0 desyncs)', async () => {
  const relay = await startGoRelay({ dropPct: 5, jitterMs: 10, netemSeed: 2026120701, fixedSeed: 424242 });
  try {
    const [peerA, peerB] = await Promise.all([
      spawnNativeUdpPeer({
        relayAddr: relay.udpAddr,
        sport: 0, // Tennis ITF
        room: 'XPLAY-240',
        cores: 64,
        displayHz: 1000, // recommends 2000 Hz
        frames: 600,
        redundancy: 14,
        checkpointEvery: 60,
        tickIntervalUs: 1300,
        captainOnly: true,
        nonce: 1001,
      }),
      runWasmWebSocketPeer({
        wsUrl: relay.wsUrl,
        sport: 0,
        room: 'XPLAY-240',
        cores: 8,
        displayHz: 120, // recommends 240 Hz
        frames: 600,
        redundancy: 14,
        checkpointEvery: 60,
        tickIntervalMs: 1,
        nonce: 1002,
      }),
    ]);

    assert.equal(peerA.negotiated_sim_hz, 240);
    assert.equal(peerB.negotiated_sim_hz, 240);
    assert.equal(peerA.rollback_window, 32);
    assert.equal(peerB.rollback_window, 32);
    assert.equal(peerA.confirmed_frame, 600);
    assert.equal(peerB.confirmed_frame, 600);
    assert.equal(peerA.window_overflows, 0);
    assert.equal(peerB.window_overflows, 0);
    assert.ok(peerA.total_rollbacks > 0, `expected Native UDP rollbacks > 0, got ${peerA.total_rollbacks}`);
    assert.ok(peerB.total_rollbacks > 0, `expected WASM WS rollbacks > 0, got ${peerB.total_rollbacks}`);
    assert.equal(peerA.desync_alerts.length, 0);
    assert.equal(peerB.desync_alerts.length, 0);

    const oracle = runLockstepOracle({
      sport: 0,
      seed: peerA.seed,
      simHz: 240,
      athletesPerTeam: 1,
      frames: 600,
      launchRaw: peerA.launch_raw,
      captainOnly: true,
    });
    assert.equal(peerA.confirmed_hash, oracle.oracle_hash, 'Native UDP peer diverged from lockstep oracle');
    assert.equal(peerB.confirmed_hash, oracle.oracle_hash, 'WASM WS peer diverged from lockstep oracle');

    const health = await (await fetch(`${relay.httpBase}/healthz`)).json();
    assert.ok(health.dropped_bundles > 0, 'netem must genuinely drop packets');
    assert.ok(health.verified_checkpoints >= 5, `expected >= 5 verified checkpoints, got ${health.verified_checkpoints}`);
    assert.equal(health.desyncs, 0, 'relay desync auditor must report 0 desyncs');
    console.log(
      `  [UDP<->WS 240Hz] Native(rollbacks=${peerA.total_rollbacks}, depth=${peerA.max_rollback_depth}) <-> ` +
      `WASM(rollbacks=${peerB.total_rollbacks}, depth=${peerB.max_rollback_depth}) | ` +
      `dropped=${health.dropped_bundles} checkpoints=${health.verified_checkpoints} desyncs=0 hash=${peerA.confirmed_hash}`,
    );
  } finally {
    await relay.stop();
  }
});

test('3. Ultra-rate 2,000 Hz negotiation: Two 1000Hz 64-core Native UDP Peers -> negotiates 2000Hz (64-frame ring, 5% loss, 8ms jitter, 0 desyncs)', async () => {
  const relay = await startGoRelay({ dropPct: 5, jitterMs: 8, netemSeed: 2026120702, fixedSeed: 900900 });
  try {
    const [peerA, peerB] = await Promise.all([
      spawnNativeUdpPeer({
        relayAddr: relay.udpAddr,
        sport: 0,
        room: 'ULTRA-2000',
        cores: 64,
        displayHz: 1000,
        frames: 800,
        redundancy: 18,
        checkpointEvery: 80,
        tickIntervalUs: 500,
        nonce: 2001,
      }),
      spawnNativeUdpPeer({
        relayAddr: relay.udpAddr,
        sport: 0,
        room: 'ULTRA-2000',
        cores: 64,
        displayHz: 1000,
        frames: 800,
        redundancy: 18,
        checkpointEvery: 80,
        tickIntervalUs: 500,
        nonce: 2002,
      }),
    ]);

    assert.equal(peerA.negotiated_sim_hz, 2000);
    assert.equal(peerB.negotiated_sim_hz, 2000);
    assert.equal(peerA.rollback_window, 64);
    assert.equal(peerB.rollback_window, 64);
    assert.equal(peerA.confirmed_frame, 800);
    assert.equal(peerB.confirmed_frame, 800);
    assert.equal(peerA.window_overflows, 0);
    assert.equal(peerB.window_overflows, 0);
    assert.ok(peerA.total_rollbacks > 0 && peerB.total_rollbacks > 0);

    const oracle = runLockstepOracle({
      sport: 0,
      seed: peerA.seed,
      simHz: 2000,
      athletesPerTeam: 1,
      frames: 800,
      launchRaw: peerA.launch_raw,
      captainOnly: false,
    });
    assert.equal(peerA.confirmed_hash, oracle.oracle_hash);
    assert.equal(peerB.confirmed_hash, oracle.oracle_hash);

    const health = await (await fetch(`${relay.httpBase}/healthz`)).json();
    assert.ok(health.verified_checkpoints >= 5);
    assert.equal(health.desyncs, 0);
    console.log(
      `  [UDP<->UDP 2000Hz] PeerA(rollbacks=${peerA.total_rollbacks}) <-> PeerB(rollbacks=${peerB.total_rollbacks}) | ` +
      `checkpoints=${health.verified_checkpoints} desyncs=0 hash=${peerA.confirmed_hash}`,
    );
  } finally {
    await relay.stop();
  }
});

test('4. Multi-sport team & transport matrix: 5v5 Basketball (UDP<->UDP), 2v2 Padel (UDP<->WS) & Table Tennis (WS<->WS) with 0 desyncs', async () => {
  const relay = await startGoRelay({ dropPct: 5, jitterMs: 8, netemSeed: 2026120703, fixedSeed: 555555 });
  try {
    // 4A. 5v5 Basketball (sport=4, athletesPerTeam=5) over UDP <-> UDP @ 480 Hz.
    const [bballA, bballB] = await Promise.all([
      spawnNativeUdpPeer({
        relayAddr: relay.udpAddr,
        sport: 4,
        athletesPerTeam: 5,
        room: 'NBA-5V5',
        cores: 18,
        displayHz: 240,
        frames: 400,
        redundancy: 12,
        checkpointEvery: 50,
        tickIntervalUs: 700,
        nonce: 3001,
      }),
      spawnNativeUdpPeer({
        relayAddr: relay.udpAddr,
        sport: 4,
        athletesPerTeam: 5,
        room: 'NBA-5V5',
        cores: 8,
        displayHz: 240,
        frames: 400,
        redundancy: 12,
        checkpointEvery: 50,
        tickIntervalUs: 700,
        nonce: 3002,
      }),
    ]);
    assert.equal(bballA.negotiated_sim_hz, 480);
    assert.equal(bballB.negotiated_sim_hz, 480);
    assert.equal(bballA.athletes_per_team, 5);
    assert.ok(bballA.total_rollbacks > 0 && bballB.total_rollbacks > 0);
    const bballOracle = runLockstepOracle({
      sport: 4,
      seed: bballA.seed,
      simHz: 480,
      athletesPerTeam: 5,
      frames: 400,
      launchRaw: bballA.launch_raw,
      captainOnly: false,
    });
    assert.equal(bballA.confirmed_hash, bballOracle.oracle_hash);
    assert.equal(bballB.confirmed_hash, bballOracle.oracle_hash);

    // 4B. 2v2 Padel (sport=5, athletesPerTeam=2) over Native UDP <-> WASM WebSocket @ 480 Hz.
    const [padelA, padelB] = await Promise.all([
      spawnNativeUdpPeer({
        relayAddr: relay.udpAddr,
        sport: 5,
        athletesPerTeam: 2,
        room: 'PADEL-2V2',
        cores: 18,
        displayHz: 240,
        frames: 400,
        redundancy: 12,
        checkpointEvery: 50,
        tickIntervalUs: 1300,
        captainOnly: true,
        nonce: 4001,
      }),
      runWasmWebSocketPeer({
        wsUrl: relay.wsUrl,
        sport: 5,
        athletesPerTeam: 2,
        room: 'PADEL-2V2',
        cores: 4,
        displayHz: 240, // 4 cores caps at 480 Hz!
        frames: 400,
        redundancy: 12,
        checkpointEvery: 50,
        tickIntervalMs: 1,
        nonce: 4002,
      }),
    ]);
    assert.equal(padelA.negotiated_sim_hz, 480);
    assert.equal(padelB.negotiated_sim_hz, 480);
    assert.ok(padelA.total_rollbacks > 0 && padelB.total_rollbacks > 0);
    const padelOracle = runLockstepOracle({
      sport: 5,
      seed: padelA.seed,
      simHz: 480,
      athletesPerTeam: 2,
      frames: 400,
      launchRaw: padelA.launch_raw,
      captainOnly: true,
    });
    assert.equal(padelA.confirmed_hash, padelOracle.oracle_hash);
    assert.equal(padelB.confirmed_hash, padelOracle.oracle_hash);

    // 4C. 1v1 Table Tennis ITTF (sport=6) over WASM WebSocket <-> WASM WebSocket @ 240 Hz.
    const [ttA, ttB] = await Promise.all([
      runWasmWebSocketPeer({
        wsUrl: relay.wsUrl,
        sport: 6,
        athletesPerTeam: 1,
        room: 'ITTF-WS-WS',
        cores: 8,
        displayHz: 144, // recommends 288 Hz
        frames: 400,
        redundancy: 12,
        checkpointEvery: 50,
        tickIntervalMs: 1,
        nonce: 4501,
      }),
      runWasmWebSocketPeer({
        wsUrl: relay.wsUrl,
        sport: 6,
        athletesPerTeam: 1,
        room: 'ITTF-WS-WS',
        cores: 4,
        displayHz: 120, // recommends 240 Hz -> negotiated 240 Hz
        frames: 400,
        redundancy: 12,
        checkpointEvery: 50,
        tickIntervalMs: 1,
        nonce: 4502,
      }),
    ]);
    assert.equal(ttA.negotiated_sim_hz, 240);
    assert.equal(ttB.negotiated_sim_hz, 240);
    assert.ok(ttA.total_rollbacks > 0 && ttB.total_rollbacks > 0);
    const ttOracle = runLockstepOracle({
      sport: 6,
      seed: ttA.seed,
      simHz: 240,
      athletesPerTeam: 1,
      frames: 400,
      launchRaw: ttA.launch_raw,
      captainOnly: true,
    });
    assert.equal(ttA.confirmed_hash, ttOracle.oracle_hash);
    assert.equal(ttB.confirmed_hash, ttOracle.oracle_hash);

    const matchesResp = await (await fetch(`${relay.httpBase}/v1/matches`)).json();
    assert.equal(matchesResp.matches.length, 3);
    for (const m of matchesResp.matches) {
      assert.equal(m.desync_count, 0);
      assert.ok(m.verified_checkpoints >= 4);
    }
    console.log(
      `  [Team & Transport Matrix] 5v5 Basketball(UDP<->UDP 480Hz ${bballA.confirmed_hash}), ` +
      `2v2 Padel(UDP<->WS 480Hz ${padelA.confirmed_hash}), ` +
      `1v1 TableTennis(WS<->WS 240Hz ${ttA.confirmed_hash}): 0 DESYNCS`,
    );
  } finally {
    await relay.stop();
  }
});

test('5. Sabotage negative control: 1-ULP (2^-32 m) drift triggers live Go relay MsgDesyncAlert on both peers', async () => {
  const relay = await startGoRelay({ dropPct: 0, jitterMs: 4, netemSeed: 99, fixedSeed: 777777 });
  try {
    const [peerA, peerB] = await Promise.all([
      spawnNativeUdpPeer({
        relayAddr: relay.udpAddr,
        sport: 0,
        room: 'SABOTAGE-1ULP',
        cores: 18,
        displayHz: 240,
        frames: 180,
        redundancy: 8,
        checkpointEvery: 40,
        tickIntervalUs: 700,
        captainOnly: true,
        sabotageUlp: 0,
        nonce: 5001,
      }),
      runWasmWebSocketPeer({
        wsUrl: relay.wsUrl,
        sport: 0,
        room: 'SABOTAGE-1ULP',
        cores: 8,
        displayHz: 120,
        frames: 180,
        redundancy: 8,
        checkpointEvery: 40,
        tickIntervalMs: 1,
        sabotageUlp: 1, // Intentional 1-ULP (2.3e-10 m) ball.pos.x sabotage!
        nonce: 5002,
      }),
    ]);

    assert.notEqual(peerA.confirmed_hash, peerB.confirmed_hash, 'sabotaged peer must diverge');
    assert.ok(peerA.desync_alerts.length > 0, 'Native UDP peer must receive live MsgDesyncAlert');
    assert.ok(peerB.desync_alerts.length > 0, 'WASM WS peer must receive live MsgDesyncAlert');

    const health = await (await fetch(`${relay.httpBase}/healthz`)).json();
    assert.ok(health.desyncs >= 1, `relay Desync Auditor must detect >= 1 desync, got ${health.desyncs}`);
    console.log(
      `  [Sabotage Control] 1-ULP drift caught live at frame ${peerA.desync_alerts[0].frame}: ` +
      `peer0=${peerA.desync_alerts[0].hash_peer_0} != peer1=${peerA.desync_alerts[0].hash_peer_1} (relay desyncs=${health.desyncs})`,
    );
  } finally {
    await relay.stop();
  }
});
