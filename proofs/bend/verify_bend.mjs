import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, '../..');

const LOCK_PATH = path.join(__dirname, 'toolchain.lock');
const LAWS_PATH = path.join(__dirname, 'LAWS.bend');
const PROOF_PATH = path.join(__dirname, 'PROOF.bend');
const MODEL_PATH = path.join(__dirname, 'model.bend');
const PARITY_PATH = path.join(__dirname, 'parity.bend');
const PARITY_EXPECTED_PATH = path.join(__dirname, 'parity_expected.txt');
const RECEIPT_PATH = path.join(__dirname, 'verification_receipt.json');

function sha256File(filePath) {
  const buf = fs.readFileSync(filePath);
  return createHash('sha256').update(buf).digest('hex');
}

function resolveBendBin(lock) {
  const localBin = path.resolve(REPO_ROOT, lock.binaryPath);
  if (fs.existsSync(localBin)) return { bin: localBin, display: lock.binaryPath };
  const envBin = process.env.BEND_BIN;
  if (envBin && fs.existsSync(envBin)) return { bin: envBin, display: '<BEND_BIN>' };
  return null;
}

function runBend(bendBin, args) {
  const started = performance.now();
  const res = spawnSync(bendBin, args, {
    env: { ...process.env, BEND_NO_TELEMETRY: '1' },
    encoding: 'utf8',
    maxBuffer: 10 * 1024 * 1024,
  });
  const elapsedMs = Math.round((performance.now() - started) * 100) / 100;
  return {
    status: res.status ?? -1,
    stdout: res.stdout ?? '',
    stderr: res.stderr ?? '',
    combined: `${res.stdout ?? ''}${res.stderr ?? ''}`,
    elapsedMs,
  };
}

function parseLaws(lawsSource) {
  const names = [];
  for (const line of lawsSource.split('\n')) {
    const m = /^law\s+([A-Za-z0-9_.]+)\s*:/.exec(line.trim());
    if (m) names.push(m[1]);
  }
  return names;
}

function runSabotageControl({ bendBin, name, description, target, replacement, expectedFailedLaw }) {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), `agon-bend-sabotage-${name}-`));
  try {
    fs.copyFileSync(LAWS_PATH, path.join(tmpDir, 'LAWS.bend'));
    fs.copyFileSync(PROOF_PATH, path.join(tmpDir, 'PROOF.bend'));
    const origModel = fs.readFileSync(MODEL_PATH, 'utf8');
    if (!origModel.includes(target)) {
      throw new Error(`Sabotage "${name}": target snippet not found in model.bend`);
    }
    const sabotagedModel = origModel.replace(target, replacement);
    fs.writeFileSync(path.join(tmpDir, 'model.bend'), sabotagedModel, 'utf8');

    const checkRes = runBend(bendBin, [path.join(tmpDir, 'PROOF.bend'), '--check-only']);
    const rejected = checkRes.status !== 0 && checkRes.combined.includes('SOME PROOFS FAIL');
    if (!rejected) {
      throw new Error(
        `Sabotage "${name}" was NOT rejected by Bend! status=${checkRes.status}\n${checkRes.combined}`
      );
    }
    if (expectedFailedLaw && !checkRes.combined.includes(expectedFailedLaw)) {
      throw new Error(
        `Sabotage "${name}" failed, but did not report expected law "${expectedFailedLaw}". Output:\n${checkRes.combined}`
      );
    }
    return {
      name,
      description,
      expectedFailedLaw,
      rejected: true,
      exitCode: checkRes.status,
      elapsedMs: checkRes.elapsedMs,
      outputSnippet: checkRes.combined.trim().split('\n').slice(0, 12).join('\n'),
    };
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
}

function main() {
  const lock = JSON.parse(fs.readFileSync(LOCK_PATH, 'utf8'));
  const resolved = resolveBendBin(lock);
  if (!resolved) {
    console.error(
      `Bend ${lock.version} not found at ${lock.binaryPath}. Install it with:\n  bash scripts/install-bend.sh`
    );
    process.exit(1);
  }
  const { bin: bendBin, display: bendDisplay } = resolved;
  const actualSha = sha256File(bendBin);

  const versionRes = runBend(bendBin, ['version']);
  if (versionRes.status !== 0 || !versionRes.combined.includes(lock.version)) {
    throw new Error(`Bend version check failed (expected ${lock.version}): ${versionRes.combined}`);
  }

  const laws = parseLaws(fs.readFileSync(LAWS_PATH, 'utf8'));
  if (laws.length < 16) {
    throw new Error(`Expected >= 16 formal laws in LAWS.bend, found ${laws.length}`);
  }

  // (a) Check PROOF.bend --check-only
  const proofRes = runBend(bendBin, [PROOF_PATH, '--check-only']);
  if (proofRes.status !== 0 || !proofRes.combined.includes('ALL PROOFS CHECK')) {
    throw new Error(`PROOF.bend failed check-only (exit ${proofRes.status}):\n${proofRes.combined}`);
  }

  // (b) Run parity.bend and compare against parity_expected.txt
  const parityRes = runBend(bendBin, [PARITY_PATH]);
  if (parityRes.status !== 0) {
    throw new Error(`parity.bend failed (exit ${parityRes.status}):\n${parityRes.combined}`);
  }
  const expectedParity = fs.readFileSync(PARITY_EXPECTED_PATH, 'utf8');
  if (parityRes.stdout !== expectedParity) {
    throw new Error(
      `parity.bend output mismatch!\n--- Expected ---\n${expectedParity}\n--- Actual ---\n${parityRes.stdout}`
    );
  }

  // (c) Intentional Sabotage Negative Controls (15)
  const sabotages = [
    runSabotageControl({
      bendBin,
      name: 'pickleball-sideout-receiver-scores',
      description: 'Pickleball side-out erroneously gives receiving team +1 point on FirstServer loss',
      target:
        'PickleState{PMatchLive{}, SideOut{}, sets_to_win, sets_a, sets_b, score_a, score_b, serving_team, flip_player(server_id), SecondServer{}, target, margin}',
      replacement:
        'PickleState{PMatchLive{}, SideOut{}, sets_to_win, sets_a, sets_b, 1n+score_a, score_b, serving_team, flip_player(server_id), SecondServer{}, target, margin}',
      expectedFailedLaw: 'L.pickleball_side_out_receiving_keeps_score',
    }),
    runSabotageControl({
      bendBin,
      name: 'football-4th-down-no-turnover',
      description: 'Football 4th-down short of line-to-gain fails to flip possession',
      target:
        '        case D3{}:\n          FootballDrive{poss, D4{}, Nat.sub(to_go, yards), sa, sb}\n        case D4{}:\n          FootballDrive{flip_team(poss), D1{}, 10n, sa, sb}',
      replacement:
        '        case D3{}:\n          FootballDrive{poss, D4{}, Nat.sub(to_go, yards), sa, sb}\n        case D4{}:\n          FootballDrive{poss, D1{}, 10n, sa, sb}',
      expectedFailedLaw: 'L.football_fourth_down_turnover_flips_possession',
    }),
    runSabotageControl({
      bendBin,
      name: 'tennis-let-counts-as-fault',
      description: 'Tennis service let erroneously increments serve_faults instead of replaying same serve',
      target: 'TServeState{server, faults, False{}, None{}}',
      replacement: 'TServeState{server, 1n+faults, False{}, None{}}',
      expectedFailedLaw: 'L.tennis_serve_let_preserves_fault_count',
    }),
    runSabotageControl({
      bendBin,
      name: 'pickleball-nvz-momentum-ignored',
      description: 'Pickleball NVZ momentum carry-in erroneously lets volleyer continue rally without fault',
      target: 'NvzFaultAwarded{flip_team(volleyer)}',
      replacement: 'NvzPlayContinues{MomentumClear{}}',
      expectedFailedLaw: 'L.pickleball_nvz_momentum_carry_in_faults_volleyer',
    }),
    runSabotageControl({
      bendBin,
      name: 'soccer-offside-ignores-own-half',
      description: 'FIFA Law 11 offside check erroneously flags an attacker standing in their own half',
      target: 'def soccer_is_offside(in_opp_half: Bool, ahead_of_ball: Bool, ahead_of_second_last_def: Bool) -> Bool:\n  match in_opp_half:\n    case False{}:\n      False{}',
      replacement: 'def soccer_is_offside(in_opp_half: Bool, ahead_of_ball: Bool, ahead_of_second_last_def: Bool) -> Bool:\n  match in_opp_half:\n    case False{}:\n      True{}',
      expectedFailedLaw: 'L.soccer_offside_own_half_never_offside',
    }),
    runSabotageControl({
      bendBin,
      name: 'basketball-def-rebound-keeps-possession',
      description: 'Basketball defensive rebound erroneously fails to flip possession to the rebounding defense',
      target: 'case DefRebound{}:\n          BasketballState{flip_team(poss), 24n, sa, sb}',
      replacement: 'case DefRebound{}:\n          BasketballState{poss, 24n, sa, sb}',
      expectedFailedLaw: 'L.basketball_def_rebound_flips_and_resets_24',
    }),
    runSabotageControl({
      bendBin,
      name: 'padel-direct-wall-before-bounce-ignored',
      description: 'Padel direct opponent glass hit before ground bounce erroneously keeps rally live instead of faulting hitter',
      target: '    case POppGlassHit{}:\n      match bounced_opp:\n        case False{}:\n          PRallyPoint{flip_team(hitter)}',
      replacement: '    case POppGlassHit{}:\n      match bounced_opp:\n        case False{}:\n          PRallyLive{hitter, False{}}',
      expectedFailedLaw: 'L.padel_direct_wall_before_bounce_faults_hitter',
    }),
    runSabotageControl({
      bendBin,
      name: 'table-tennis-deuce-fails-server-flip',
      description: 'Table Tennis at 10-10 deuce erroneously keeps the same server instead of alternating every point',
      target: 'def tt_next_server(in_deuce: Bool, srv: Team, serves_left: Nat) -> Team:\n  match in_deuce:\n    case True{}:\n      flip_team(srv)',
      replacement: 'def tt_next_server(in_deuce: Bool, srv: Team, serves_left: Nat) -> Team:\n  match in_deuce:\n    case True{}:\n      srv',
      expectedFailedLaw: 'L.table_tennis_deuce_alternates_every_point',
    }),
    runSabotageControl({
      bendBin,
      name: 'volleyball-allow-fourth-touch',
      description: 'Volleyball 4th consecutive team touch erroneously continues rally at 4 touches instead of awarding FourHits fault',
      target: '    case 3n+_:\n      vb_award_point(flip_team(active), sa, sb)',
      replacement: '    case 3n+_:\n      VBState{VBLive{}, sa, sb, srv, active, 4n}',
      expectedFailedLaw: 'L.volleyball_fourth_touch_faults_and_awards_opponent',
    }),
    runSabotageControl({
      bendBin,
      name: 'basketball-non-expired-clock-ignores-remaining',
      description: 'Basketball shot clock that has not expired erroneously resets to 24 instead of decrementing by elapsed seconds',
      target: '    case False{}:\n      BasketballState{poss, rem, sa, sb}',
      replacement: '    case False{}:\n      BasketballState{poss, 24n, sa, sb}',
      expectedFailedLaw: 'L.basketball_shot_clock_non_expired_decrements',
    }),
    runSabotageControl({
      bendBin,
      name: 'padel-own-mesh-hit-keeps-hitter',
      description: 'Padel own mesh hit erroneously awards the point to the hitter instead of faulting the hitter',
      target: '    case POwnMeshHit{}:\n      PRallyPoint{flip_team(hitter)}',
      replacement: '    case POwnMeshHit{}:\n      PRallyPoint{hitter}',
      expectedFailedLaw: 'L.padel_own_mesh_hit_faults_hitter',
    }),
    runSabotageControl({
      bendBin,
      name: 'volleyball-third-touch-stalls-count',
      description: 'Volleyball third consecutive team touch erroneously leaves the touch count at 2 instead of advancing to 3',
      target: '    case 2n:\n      VBState{VBLive{}, sa, sb, srv, active, 3n}',
      replacement: '    case 2n:\n      VBState{VBLive{}, sa, sb, srv, active, 2n}',
      expectedFailedLaw: 'L.volleyball_three_touches_stay_live',
    }),
    runSabotageControl({
      bendBin,
      name: 'badminton-cap-30-fails-to-win',
      description: 'Badminton BWF Law 7.5 30-point sudden-death cap erroneously disabled so 30-29 fails to win game',
      target: '  Bool.or(\n    Nat.is_ge(my, 30n),',
      replacement: '  Bool.or(\n    False{},',
      expectedFailedLaw: 'L.badminton_cap_30_wins_at_29_29',
    }),
    runSabotageControl({
      bendBin,
      name: 'baseball-two-strike-foul-strikes-out',
      description: 'Baseball MLB Rule 5.09(a) two-strike foul ball erroneously records a strikeout instead of holding at 2 strikes',
      target: 'def bsb_step_foul(balls: Nat, strikes: Nat, outs: Nat, walks: Nat) -> BsbCount:\n  match strikes:\n    case 0n:\n      BsbCount{balls, 1n, outs, walks}\n    case 1n:\n      BsbCount{balls, 2n, outs, walks}\n    case 2n+_:\n      BsbCount{balls, 2n, outs, walks}',
      replacement: 'def bsb_step_foul(balls: Nat, strikes: Nat, outs: Nat, walks: Nat) -> BsbCount:\n  match strikes:\n    case 0n:\n      BsbCount{balls, 1n, outs, walks}\n    case 1n:\n      BsbCount{balls, 2n, outs, walks}\n    case 2n+_:\n      BsbCount{0n, 0n, 1n+outs, walks}',
      expectedFailedLaw: 'L.baseball_two_strike_foul_never_strikes_out',
    }),
    runSabotageControl({
      bendBin,
      name: 'golf-clinch-ignored-keeps-live',
      description: 'Golf USGA Rule 3.2a(3) early match-play clinch erroneously stays Live when lead exceeds remaining holes',
      target: 'def golf_clinch_check(clinched: Bool, +leader: Team, lead: Nat, rem: Nat) -> GolfMatchState:\n  match clinched:\n    case True{}:\n      GolfMatchState{GolfOver{leader}, leader, lead, rem}',
      replacement: 'def golf_clinch_check(clinched: Bool, +leader: Team, lead: Nat, rem: Nat) -> GolfMatchState:\n  match clinched:\n    case True{}:\n      GolfMatchState{GolfLive{}, leader, lead, rem}',
      expectedFailedLaw: 'L.golf_match_play_dormie_win_clinches_immediately',
    }),
  ];

  const receipt = {
    tool: 'bend',
    version: lock.version,
    releaseTag: lock.releaseTag,
    binaryPath: bendDisplay,
    binarySha256: actualSha,
    lawCount: laws.length,
    laws,
    proofCheck: {
      command: `${bendDisplay} proofs/bend/PROOF.bend --check-only`,
      status: 'ALL PROOFS CHECK',
      exitCode: proofRes.status,
      elapsedMs: proofRes.elapsedMs,
      output: proofRes.combined.trim(),
    },
    parityCheck: {
      command: `${bendDisplay} proofs/bend/parity.bend`,
      matchedExpected: true,
      lineCount: expectedParity.trim().split('\n').length,
      exitCode: parityRes.status,
      elapsedMs: parityRes.elapsedMs,
    },
    sabotageControls: sabotages,
  };

  if (process.argv.includes('--write-receipt')) {
    fs.writeFileSync(RECEIPT_PATH, `${JSON.stringify(receipt, null, 2)}\n`, 'utf8');
  }

  console.log(`[BEND ${lock.version}] Verified ${laws.length} formal laws -> ALL PROOFS CHECK (${proofRes.elapsedMs} ms)`);
  console.log(`[BEND ${lock.version}] Parity batch matched ${receipt.parityCheck.lineCount} lines (${parityRes.elapsedMs} ms)`);
  for (const s of sabotages) {
    console.log(`[BEND ${lock.version}] Sabotage rejected (${s.name} -> ${s.expectedFailedLaw}, ${s.elapsedMs} ms)`);
  }
}

main();
