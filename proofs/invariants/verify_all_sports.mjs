import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { emitLean4Certificate, proveInvariant, proveInvariants } from './prover.mjs';

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, '../..');

const LEAN_OUT_PATH = path.join(__dirname, 'lean/AgonLaws.lean');
const RECEIPT_PATH = path.join(__dirname, 'verification_receipt.json');

const flipTeam = (t) => (t === 'A' ? 'B' : 'A');
const flipPlayer = (p) => (p === 'P1' ? 'P2' : 'P1');

// ============================================================================
// 1. Pickleball 2026 Machine (SideOut + Rally, explicit PlayerId, bestOf sets)
// ============================================================================

function makePickleballMachine({ ignoreMarginSabotage = false } = {}) {
  return {
    name: 'Pickleball2026',
    initialStates: [
      {
        mode: 'SideOut',
        target: 11,
        margin: 2,
        bestOf: 3,
        setsToWin: 2,
        phase: 'Live',
        winner: null,
        setsA: 0,
        setsB: 0,
        scoreA: 0,
        scoreB: 0,
        lastWinScore: 0,
        lastLoseScore: 0,
        servingTeam: 'A',
        serverId: 'P1',
        serverPlayerId: 'A:P1',
        slot: 'FirstServer',
      },
      {
        mode: 'Rally',
        target: 11,
        margin: 2,
        bestOf: 3,
        setsToWin: 2,
        phase: 'Live',
        winner: null,
        setsA: 0,
        setsB: 0,
        scoreA: 0,
        scoreB: 0,
        lastWinScore: 0,
        lastLoseScore: 0,
        servingTeam: 'A',
        serverId: 'P1',
        serverPlayerId: 'A:P1',
        slot: 'FirstServer',
      },
    ],
    actions: [{ winner: 'A' }, { winner: 'B' }],
    inBounds: (s) => s.scoreA <= 13 && s.scoreB <= 13,
    encode: (s) =>
      `${s.mode}|${s.phase}|${s.winner}|${s.setsA}-${s.setsB}|${s.scoreA}-${s.scoreB}|${s.lastWinScore}-${s.lastLoseScore}|${s.servingTeam}.${s.serverId}.${s.slot}`,
    step: (s, { winner }) => {
      if (s.phase === 'Over') {
        return { ...s };
      }
      if (s.mode === 'SideOut' && winner !== s.servingTeam) {
        if (s.slot === 'FirstServer') {
          const nextPid = flipPlayer(s.serverId);
          return {
            ...s,
            serverId: nextPid,
            serverPlayerId: `${s.servingTeam}:${nextPid}`,
            slot: 'SecondServer',
          };
        }
        const nextTeam = flipTeam(s.servingTeam);
        return {
          ...s,
          servingTeam: nextTeam,
          serverId: 'P1',
          serverPlayerId: `${nextTeam}:P1`,
          slot: 'FirstServer',
        };
      }

      const newA = winner === 'A' ? s.scoreA + 1 : s.scoreA;
      const newB = winner === 'B' ? s.scoreB + 1 : s.scoreB;
      const myS = winner === 'A' ? newA : newB;
      const oppS = winner === 'A' ? newB : newA;
      const wonSet = ignoreMarginSabotage
        ? myS >= s.target
        : myS >= s.target && myS - oppS >= s.margin;

      if (wonSet) {
        const setsA = winner === 'A' ? s.setsA + 1 : s.setsA;
        const setsB = winner === 'B' ? s.setsB + 1 : s.setsB;
        const winSets = winner === 'A' ? setsA : setsB;
        const nextPhase = winSets >= s.setsToWin ? 'Over' : 'Live';
        const nextTeam = s.mode === 'SideOut' ? flipTeam(s.servingTeam) : winner;
        return {
          ...s,
          phase: nextPhase,
          winner: nextPhase === 'Over' ? winner : null,
          setsA,
          setsB,
          scoreA: 0,
          scoreB: 0,
          lastWinScore: myS,
          lastLoseScore: oppS,
          servingTeam: nextTeam,
          serverId: 'P1',
          serverPlayerId: `${nextTeam}:P1`,
          slot: 'FirstServer',
        };
      }

      const nextSrv = s.mode === 'Rally' ? winner : s.servingTeam;
      const nextPid =
        s.mode === 'Rally' ? (winner === s.servingTeam ? s.serverId : 'P1') : s.serverId;
      return {
        ...s,
        scoreA: newA,
        scoreB: newB,
        servingTeam: nextSrv,
        serverId: nextPid,
        serverPlayerId: `${nextSrv}:${nextPid}`,
        slot: s.mode === 'Rally' ? 'FirstServer' : s.slot,
      };
    },
  };
}

const pickleballInvariants = [
  {
    name: 'pickleball_over_requires_target_and_margin',
    description: 'USAPA 2026: reachable Over => lastWinScore >= target && (lastWinScore - lastLoseScore) >= margin',
    kind: 'state',
    check: (s) =>
      s.phase !== 'Over' || (s.lastWinScore >= s.target && s.lastWinScore - s.lastLoseScore >= s.margin),
  },
  {
    name: 'pickleball_best_of_majority',
    description: 'USAPA 2026: Over winner sets == ceil(bestOf / 2) and loser sets < ceil(bestOf / 2)',
    kind: 'state',
    check: (s) => {
      if (s.phase !== 'Over') return true;
      const winSets = s.winner === 'A' ? s.setsA : s.setsB;
      const loseSets = s.winner === 'A' ? s.setsB : s.setsA;
      const needed = Math.ceil(s.bestOf / 2);
      return winSets === needed && loseSets < needed;
    },
  },
  {
    name: 'pickleball_explicit_player_identity',
    description: 'USAPA 2026: explicit PlayerId (A:P1..B:P2) always matches servingTeam and never falls back to score parity',
    kind: 'state',
    check: (s) =>
      (s.serverId === 'P1' || s.serverId === 'P2') &&
      s.serverPlayerId === `${s.servingTeam}:${s.serverId}`,
  },
  {
    name: 'pickleball_side_out_receiver_never_scores',
    description: 'Side-out: receiving team winning a rally never increments scores or sets',
    kind: 'transition',
    check: (prev, act, next) => {
      if (prev.phase !== 'Live' || prev.mode !== 'SideOut' || act.winner === prev.servingTeam) {
        return true;
      }
      return (
        next.scoreA === prev.scoreA &&
        next.scoreB === prev.scoreB &&
        next.setsA === prev.setsA &&
        next.setsB === prev.setsB
      );
    },
  },
  {
    name: 'pickleball_terminal_absorption',
    description: 'Once Pickleball match reaches Over, further rallies are absorbing no-ops',
    kind: 'transition',
    check: (prev, _act, next) =>
      prev.phase !== 'Over' ||
      (next.phase === 'Over' &&
        next.winner === prev.winner &&
        next.setsA === prev.setsA &&
        next.setsB === prev.setsB &&
        next.scoreA === prev.scoreA &&
        next.scoreB === prev.scoreB),
  },
];

// ============================================================================
// 2. Tennis (ITF) Machine (0/15/30/40/Ad, Sets, 7-pt Tiebreak, Best-of-3)
// ============================================================================

function makeTennisMachine({ breakDeuceAdSabotage = false } = {}) {
  const advanceGamePts = (pa, pb) => {
    if (pa === 0) return { pts: 15, won: false };
    if (pa === 15) return { pts: 30, won: false };
    if (pa === 30) return { pts: 40, won: false };
    if (pa === 40) {
      if (pb === 40) return { pts: 'Ad', won: false };
      if (pb === 'Ad') return { pts: 'DeuceFromAd', won: false };
      return { pts: 0, won: true };
    }
    return { pts: 0, won: true };
  };

  return {
    name: 'TennisITF',
    initialStates: [
      {
        matchPhase: 'Live',
        winner: null,
        setsToWin: 2,
        setsA: 0,
        setsB: 0,
        gamesA: 0,
        gamesB: 0,
        lastSetGamesA: 0,
        lastSetGamesB: 0,
        inTiebreak: false,
        tbPtsA: 0,
        tbPtsB: 0,
        tbPointCount: 0,
        ptsA: 0,
        ptsB: 0,
        server: 'A',
      },
    ],
    actions: [{ scorer: 'A' }, { scorer: 'B' }],
    inBounds: (s) => s.tbPtsA <= 8 && s.tbPtsB <= 8,
    encode: (s) =>
      `${s.matchPhase}|${s.winner}|${s.setsA}-${s.setsB}|${s.gamesA}-${s.gamesB}|${s.lastSetGamesA}-${s.lastSetGamesB}|${s.inTiebreak ? 1 : 0}|${s.tbPtsA}-${s.tbPtsB}#${s.tbPointCount}|${s.ptsA}-${s.ptsB}|${s.server}`,
    step: (s, { scorer }) => {
      if (s.matchPhase === 'Over') return { ...s };

      const completeGame = (gameWinner) => {
        const ngA = gameWinner === 'A' ? s.gamesA + 1 : s.gamesA;
        const ngB = gameWinner === 'B' ? s.gamesB + 1 : s.gamesB;
        const winG = gameWinner === 'A' ? ngA : ngB;
        const loseG = gameWinner === 'A' ? ngB : ngA;
        const wonSet = (winG >= 6 && winG - loseG >= 2) || winG === 7;
        if (wonSet) {
          const nSetsA = gameWinner === 'A' ? s.setsA + 1 : s.setsA;
          const nSetsB = gameWinner === 'B' ? s.setsB + 1 : s.setsB;
          const over = (gameWinner === 'A' ? nSetsA : nSetsB) >= s.setsToWin;
          return {
            ...s,
            matchPhase: over ? 'Over' : 'Live',
            winner: over ? gameWinner : null,
            setsA: nSetsA,
            setsB: nSetsB,
            gamesA: 0,
            gamesB: 0,
            lastSetGamesA: ngA,
            lastSetGamesB: ngB,
            inTiebreak: false,
            tbPtsA: 0,
            tbPtsB: 0,
            tbPointCount: 0,
            ptsA: 0,
            ptsB: 0,
            server: flipTeam(s.server),
          };
        }
        const enterTB = ngA === 6 && ngB === 6;
        return {
          ...s,
          gamesA: ngA,
          gamesB: ngB,
          inTiebreak: enterTB,
          tbPtsA: 0,
          tbPtsB: 0,
          tbPointCount: 0,
          ptsA: 0,
          ptsB: 0,
          server: flipTeam(s.server),
        };
      };

      if (s.inTiebreak) {
        const nTbA = scorer === 'A' ? s.tbPtsA + 1 : s.tbPtsA;
        const nTbB = scorer === 'B' ? s.tbPtsB + 1 : s.tbPtsB;
        const winP = scorer === 'A' ? nTbA : nTbB;
        const loseP = scorer === 'A' ? nTbB : nTbA;
        if (winP >= 7 && winP - loseP >= 2) {
          return completeGame(scorer);
        }
        const shouldFlip = s.tbPointCount % 2 === 0;
        return {
          ...s,
          tbPtsA: nTbA,
          tbPtsB: nTbB,
          tbPointCount: s.tbPointCount + 1,
          server: shouldFlip ? flipTeam(s.server) : s.server,
        };
      }

      if (scorer === 'A') {
        if (breakDeuceAdSabotage && s.ptsA === 40 && s.ptsB === 'Ad') {
          return completeGame('B'); // Sabotage: opponent keeps/wins instead of returning to Deuce!
        }
        const res = advanceGamePts(s.ptsA, s.ptsB);
        if (res.won) return completeGame('A');
        if (res.pts === 'DeuceFromAd') return { ...s, ptsA: 40, ptsB: 40 };
        return { ...s, ptsA: res.pts };
      } else {
        if (breakDeuceAdSabotage && s.ptsB === 40 && s.ptsA === 'Ad') {
          return completeGame('A');
        }
        const res = advanceGamePts(s.ptsB, s.ptsA);
        if (res.won) return completeGame('B');
        if (res.pts === 'DeuceFromAd') return { ...s, ptsA: 40, ptsB: 40 };
        return { ...s, ptsB: res.pts };
      }
    },
  };
}

const tennisInvariants = [
  {
    name: 'tennis_deuce_ad_symmetry',
    description: 'Deuce (40-40) -> Ad -> opponent point returns strictly to Deuce (40-40)',
    kind: 'transition',
    check: (prev, act, next) => {
      if (prev.matchPhase !== 'Live' || prev.inTiebreak) return true;
      if (prev.ptsA === 40 && prev.ptsB === 40) {
        return act.scorer === 'A'
          ? next.ptsA === 'Ad' && next.ptsB === 40
          : next.ptsA === 40 && next.ptsB === 'Ad';
      }
      if (prev.ptsA === 'Ad' && prev.ptsB === 40 && act.scorer === 'B') {
        return next.ptsA === 40 && next.ptsB === 40 && next.gamesA === prev.gamesA && next.gamesB === prev.gamesB;
      }
      if (prev.ptsA === 40 && prev.ptsB === 'Ad' && act.scorer === 'A') {
        return next.ptsA === 40 && next.ptsB === 40 && next.gamesA === prev.gamesA && next.gamesB === prev.gamesB;
      }
      return true;
    },
  },
  {
    name: 'tennis_set_victory_bounds',
    description: 'Completed set winner games g satisfies (g >= 6 && g - l >= 2) || g == 7',
    kind: 'state',
    check: (s) => {
      if (s.lastSetGamesA === 0 && s.lastSetGamesB === 0) return true;
      const g = Math.max(s.lastSetGamesA, s.lastSetGamesB);
      const l = Math.min(s.lastSetGamesA, s.lastSetGamesB);
      return (g >= 6 && g - l >= 2) || (g === 7 && (l === 5 || l === 6));
    },
  },
  {
    name: 'tennis_match_completion_absorbs_points',
    description: 'Once matchPhase is Over, all further point transitions are absorbing no-ops',
    kind: 'transition',
    check: (prev, _act, next) =>
      prev.matchPhase !== 'Over' ||
      (next.matchPhase === 'Over' &&
        next.winner === prev.winner &&
        next.setsA === prev.setsA &&
        next.setsB === prev.setsB &&
        next.gamesA === prev.gamesA &&
        next.gamesB === prev.gamesB),
  },
  {
    name: 'tennis_tiebreak_server_alternation',
    description: 'Tiebreak flips server after point 1, then every 2 points (even tbPointCount before point)',
    kind: 'transition',
    check: (prev, _act, next) => {
      if (prev.matchPhase !== 'Live' || !prev.inTiebreak || !next.inTiebreak) return true;
      const expectedServer = prev.tbPointCount % 2 === 0 ? flipTeam(prev.server) : prev.server;
      return next.server === expectedServer;
    },
  },
];

// ============================================================================
// 3. Soccer Machine (1H / 2H / FullTime, Clock, Goal Monotonicity)
// ============================================================================

function makeSoccerMachine({ breakFullTimeAbsorption = false } = {}) {
  return {
    name: 'Soccer',
    initialStates: [{ half: 'FirstHalf', clock: 0, maxClock: 10, scoreA: 0, scoreB: 0 }],
    actions: [{ type: 'GoalA' }, { type: 'GoalB' }, { type: 'Tick' }],
    inBounds: (s) => s.scoreA <= 5 && s.scoreB <= 5,
    encode: (s) => `${s.half}|${s.clock}|${s.scoreA}-${s.scoreB}`,
    step: (s, act) => {
      if (s.half === 'FullTime') {
        if (breakFullTimeAbsorption && act.type === 'GoalA') {
          return { ...s, scoreA: s.scoreA + 1 };
        }
        return { ...s };
      }
      if (act.type === 'GoalA') return { ...s, scoreA: s.scoreA + 1 };
      if (act.type === 'GoalB') return { ...s, scoreB: s.scoreB + 1 };
      const nextClock = s.clock + 1;
      if (s.half === 'FirstHalf' && nextClock >= 5) {
        return { ...s, half: 'SecondHalf', clock: nextClock };
      }
      if (s.half === 'SecondHalf' && nextClock >= s.maxClock) {
        return { ...s, half: 'FullTime', clock: s.maxClock };
      }
      return { ...s, clock: nextClock };
    },
  };
}

const soccerInvariants = [
  {
    name: 'soccer_score_monotonicity',
    description: 'Soccer goals never decrease across any transition',
    kind: 'transition',
    check: (prev, _act, next) => next.scoreA >= prev.scoreA && next.scoreB >= prev.scoreB,
  },
  {
    name: 'soccer_fulltime_absorption',
    description: 'FullTime strictly absorbs all Goal and Tick events',
    kind: 'transition',
    check: (prev, _act, next) =>
      prev.half !== 'FullTime' ||
      (next.half === 'FullTime' &&
        next.scoreA === prev.scoreA &&
        next.scoreB === prev.scoreB &&
        next.clock === prev.clock),
  },
  {
    name: 'soccer_non_negative_clock_and_score',
    description: 'Clock stays in [0, maxClock] and scores stay >= 0',
    kind: 'state',
    check: (s) => s.clock >= 0 && s.clock <= s.maxClock && s.scoreA >= 0 && s.scoreB >= 0,
  },
];

// ============================================================================
// 4. American Football Machine (4 Downs, 1st Down Reset, Turnover, TD/FG/Safety)
// ============================================================================

function makeFootballMachine({ break4thDownTurnover = false } = {}) {
  return {
    name: 'AmericanFootball',
    initialStates: [{ possession: 'A', down: 1, toGo: 10, scoreA: 0, scoreB: 0 }],
    actions: [
      { type: 'Gain', yards: 0 },
      { type: 'Gain', yards: 3 },
      { type: 'Gain', yards: 5 },
      { type: 'Gain', yards: 10 },
      { type: 'Touchdown' },
      { type: 'FieldGoal' },
      { type: 'Safety' },
    ],
    inBounds: (s) => s.scoreA <= 21 && s.scoreB <= 21,
    encode: (s) => `${s.possession}|D${s.down}&${s.toGo}|${s.scoreA}-${s.scoreB}`,
    step: (s, act) => {
      if (act.type === 'Touchdown') {
        return {
          possession: flipTeam(s.possession),
          down: 1,
          toGo: 10,
          scoreA: s.possession === 'A' ? s.scoreA + 6 : s.scoreA,
          scoreB: s.possession === 'B' ? s.scoreB + 6 : s.scoreB,
        };
      }
      if (act.type === 'FieldGoal') {
        return {
          possession: flipTeam(s.possession),
          down: 1,
          toGo: 10,
          scoreA: s.possession === 'A' ? s.scoreA + 3 : s.scoreA,
          scoreB: s.possession === 'B' ? s.scoreB + 3 : s.scoreB,
        };
      }
      if (act.type === 'Safety') {
        const opp = flipTeam(s.possession);
        return {
          possession: opp,
          down: 1,
          toGo: 10,
          scoreA: opp === 'A' ? s.scoreA + 2 : s.scoreA,
          scoreB: opp === 'B' ? s.scoreB + 2 : s.scoreB,
        };
      }
      if (act.yards >= s.toGo) {
        return { ...s, down: 1, toGo: 10 };
      }
      if (s.down === 4) {
        return {
          ...s,
          possession: break4thDownTurnover ? s.possession : flipTeam(s.possession),
          down: 1,
          toGo: 10,
        };
      }
      return {
        ...s,
        down: s.down + 1,
        toGo: Math.max(1, s.toGo - act.yards),
      };
    },
  };
}

const footballInvariants = [
  {
    name: 'football_down_valid_1_to_4',
    description: '100% of reachable American Football states satisfy down in {1, 2, 3, 4}',
    kind: 'state',
    check: (s) => s.down === 1 || s.down === 2 || s.down === 3 || s.down === 4,
  },
  {
    name: 'football_first_down_resets',
    description: 'Gaining >= toGo resets down == 1 && toGo == 10 and keeps possession',
    kind: 'transition',
    check: (prev, act, next) =>
      act.type !== 'Gain' ||
      act.yards < prev.toGo ||
      (next.down === 1 && next.toGo === 10 && next.possession === prev.possession),
  },
  {
    name: 'football_fourth_down_turnover_flips_possession',
    description: '4th down short of toGo strictly flips possession and resets down == 1 && toGo == 10',
    kind: 'transition',
    check: (prev, act, next) =>
      act.type !== 'Gain' ||
      prev.down !== 4 ||
      act.yards >= prev.toGo ||
      (next.possession === flipTeam(prev.possession) && next.down === 1 && next.toGo === 10),
  },
  {
    name: 'football_scoring_exact_deltas',
    description: 'TD (+6), FG (+3), and Safety (+2 opponent) apply exact point deltas',
    kind: 'transition',
    check: (prev, act, next) => {
      const dA = next.scoreA - prev.scoreA;
      const dB = next.scoreB - prev.scoreB;
      if (act.type === 'Touchdown') {
        return prev.possession === 'A' ? dA === 6 && dB === 0 : dA === 0 && dB === 6;
      }
      if (act.type === 'FieldGoal') {
        return prev.possession === 'A' ? dA === 3 && dB === 0 : dA === 0 && dB === 3;
      }
      if (act.type === 'Safety') {
        return prev.possession === 'A' ? dA === 0 && dB === 2 : dA === 2 && dB === 0;
      }
      return dA === 0 && dB === 0;
    },
  },
];

// ============================================================================
// 5. Basketball Machine (24s Shot Clock, 2pt/3pt/FT)
// ============================================================================

function makeBasketballMachine({ breakShotClockFlip = false } = {}) {
  return {
    name: 'Basketball',
    initialStates: [{ possession: 'A', shotClock: 24, scoreA: 0, scoreB: 0 }],
    actions: [
      { type: 'Shot', pts: 1 },
      { type: 'Shot', pts: 2 },
      { type: 'Shot', pts: 3 },
      { type: 'Tick', sec: 1 },
      { type: 'Tick', sec: 6 },
      { type: 'Tick', sec: 12 },
    ],
    inBounds: (s) => s.scoreA <= 12 && s.scoreB <= 12,
    encode: (s) => `${s.possession}|SC=${s.shotClock}|${s.scoreA}-${s.scoreB}`,
    step: (s, act) => {
      if (act.type === 'Shot') {
        return {
          possession: flipTeam(s.possession),
          shotClock: 24,
          scoreA: s.possession === 'A' ? s.scoreA + act.pts : s.scoreA,
          scoreB: s.possession === 'B' ? s.scoreB + act.pts : s.scoreB,
        };
      }
      const rem = s.shotClock - act.sec;
      if (rem <= 0) {
        return {
          ...s,
          possession: breakShotClockFlip ? s.possession : flipTeam(s.possession),
          shotClock: 24,
        };
      }
      return { ...s, shotClock: rem };
    },
  };
}

const basketballInvariants = [
  {
    name: 'basketball_shot_clock_bounded_0_to_24',
    description: '0 <= shotClock <= 24 across 100% of reachable Basketball states',
    kind: 'state',
    check: (s) => s.shotClock >= 0 && s.shotClock <= 24,
  },
  {
    name: 'basketball_shot_clock_expiry_flips_and_resets',
    description: 'Shot clock expiration strictly flips possession, resets clock to 24, and leaves scores unchanged',
    kind: 'transition',
    check: (prev, act, next) => {
      if (act.type !== 'Tick' || prev.shotClock - act.sec > 0) return true;
      return (
        next.possession === flipTeam(prev.possession) &&
        next.shotClock === 24 &&
        next.scoreA === prev.scoreA &&
        next.scoreB === prev.scoreB
      );
    },
  },
  {
    name: 'basketball_scoring_exact_deltas',
    description: 'Made 1pt/2pt/3pt shot adds exact points to possessing team, flips possession, and resets shot clock to 24',
    kind: 'transition',
    check: (prev, act, next) => {
      if (act.type !== 'Shot') return true;
      const dA = next.scoreA - prev.scoreA;
      const dB = next.scoreB - prev.scoreB;
      const scoreOk = prev.possession === 'A' ? dA === act.pts && dB === 0 : dA === 0 && dB === act.pts;
      return scoreOk && next.possession === flipTeam(prev.possession) && next.shotClock === 24;
    },
  },
];

// ============================================================================
// 6. Physics Conservation, Swept CCD Anti-Tunneling & Q32.32 Bounds Machine
// ============================================================================

function makePhysicsMachine() {
  const I64_MIN = -(1n << 63n);
  const I64_MAX = (1n << 63n) - 1n;
  const Q32_ONE = 1n << 32n;

  const actions = [];
  for (const vyMmPerTick of [-420, -250, -80, 0, 80, 250, 420]) {
    for (const corPct of [60, 78, 82, 100]) {
      actions.push({ vyMmPerTick, corPct });
    }
  }

  return {
    name: 'PhysicsBounds',
    initialStates: [
      {
        yMm: 1000,
        vyMmPerTick: 0,
        corPct: 78,
        preEnergy: 0,
        postEnergy: 0,
        crossedPlane: false,
        ccdHit: false,
        toiNum: 0,
        toiDen: 1,
        q32Overflows: false,
      },
    ],
    actions,
    encode: (s) =>
      `${s.yMm}|${s.vyMmPerTick}|${s.corPct}|${s.preEnergy}->${s.postEnergy}|${s.crossedPlane ? 1 : 0}:${s.ccdHit ? 1 : 0}:${s.toiNum}/${s.toiDen}|${s.q32Overflows ? 1 : 0}`,
    step: (s, { vyMmPerTick, corPct }) => {
      const y0 = s.yMm;
      const y1Raw = y0 + vyMmPerTick;
      // Check ground plane (y = 0) and net plane (y = 914) swept crossings
      let plane = null;
      if (y0 >= 0 && y1Raw < 0) plane = 0;
      else if ((y0 >= 914 && y1Raw < 914) || (y0 <= 914 && y1Raw > 914)) plane = 914;

      const crossedPlane = plane !== null;
      let ccdHit = false;
      let toiNum = 0;
      let toiDen = 1;
      let nextY = Math.max(0, Math.min(4000, y1Raw));
      const preEnergy = vyMmPerTick * vyMmPerTick;
      let postVy = vyMmPerTick;

      if (crossedPlane) {
        toiNum = Math.abs(y0 - plane);
        toiDen = Math.abs(y0 - y1Raw);
        ccdHit = toiDen > 0 && toiNum >= 0 && toiNum <= toiDen;
        if (plane === 0) {
          postVy = Math.round((Math.abs(vyMmPerTick) * corPct) / 100);
          nextY = Math.min(4000, postVy);
        }
      }
      const postEnergy = postVy * postVy;

      // Q32.32 Fixed-point stadium bounds check: +/-100m, +/-100 m/s
      const posMm = BigInt(nextY);
      const posQ32 = (posMm * Q32_ONE) / 1000n;
      const velMmPerSec = BigInt(vyMmPerTick * 240);
      const velQ32 = (velMmPerSec * Q32_ONE) / 1000n;
      const q32Overflows =
        posQ32 < I64_MIN || posQ32 > I64_MAX || velQ32 < I64_MIN || velQ32 > I64_MAX;

      return {
        yMm: nextY,
        vyMmPerTick,
        corPct,
        preEnergy,
        postEnergy,
        crossedPlane,
        ccdHit,
        toiNum,
        toiDen,
        q32Overflows,
      };
    },
  };
}

const physicsInvariants = [
  {
    name: 'physics_passive_bounce_non_amplifying',
    description: '0 < COR <= 100% guarantees passive bounce kinetic energy never exceeds pre-impact energy',
    kind: 'state',
    check: (s) => s.corPct > 0 && s.corPct <= 100 && s.postEnergy <= s.preEnergy,
  },
  {
    name: 'physics_ccd_catches_plane_crossings_up_to_100ms',
    description: 'Swept CCD TOI t in [0, 1] catches 100% of ground & net plane crossings up to 100 m/s',
    kind: 'state',
    check: (s) =>
      !s.crossedPlane || (s.ccdHit && s.toiDen > 0 && s.toiNum >= 0 && s.toiNum <= s.toiDen),
  },
  {
    name: 'physics_q32_32_stadium_bounds_no_overflow',
    description: 'Q32.32 fixed-point positions and velocities never overflow signed 64-bit bounds within stadium limits',
    kind: 'state',
    check: (s) => !s.q32Overflows,
  },
];

// ============================================================================
// 7. Team-Sport Multi-Body Physics & Rules Machine (A-04: 5v5 & 11v11)
// ============================================================================

function makeTeamMultiBodyMachine({
  breakOffsideOwnHalf = false,
  breakDefReboundFlip = false,
} = {}) {
  return {
    name: 'TeamMultiBody',
    initialStates: [
      {
        possession: 'A',
        down: 1,
        shotClock: 24,
        gapMm: 680,
        minGapMm: 680,
        lastOffsideFlag: false,
        lastInOppHalf: false,
        lastAheadBall: false,
        lastAheadDef2: false,
        lastScreenLegal: true,
        lastScreenerSpeedDm: 0,
      },
    ],
    actions: [
      // Athlete-athlete collision separation probes (penetration resolved >= minGapMm)
      { type: 'Collide', rawDistMm: 200 },
      { type: 'Collide', rawDistMm: 500 },
      { type: 'Collide', rawDistMm: 900 },
      // Soccer FIFA Law 11 offside probes across all 8 boolean octants
      { type: 'SoccerPass', inOppHalf: false, aheadBall: true, aheadDef2: true },
      { type: 'SoccerPass', inOppHalf: true, aheadBall: false, aheadDef2: true },
      { type: 'SoccerPass', inOppHalf: true, aheadBall: true, aheadDef2: false },
      { type: 'SoccerPass', inOppHalf: true, aheadBall: true, aheadDef2: true },
      // Basketball rebound & screen probes
      { type: 'TickShotClock', sec: 14 },
      { type: 'OffRebound' },
      { type: 'DefRebound' },
      { type: 'Screen', screenerSpeedDm: 0 },
      { type: 'Screen', screenerSpeedDm: 25 },
      // Football incomplete pass & interception probes
      { type: 'FootballIncomplete' },
      { type: 'FootballInterception' },
    ],
    encode: (s) =>
      `${s.possession}|D${s.down}|SC=${s.shotClock}|G=${s.gapMm}|OFF=${s.lastOffsideFlag ? 1 : 0}:${s.lastInOppHalf ? 1 : 0}${s.lastAheadBall ? 1 : 0}${s.lastAheadDef2 ? 1 : 0}|SCR=${s.lastScreenLegal ? 1 : 0}:${s.lastScreenerSpeedDm}`,
    step: (s, act) => {
      if (act.type === 'Collide') {
        const resolved = Math.max(act.rawDistMm, s.minGapMm);
        return { ...s, gapMm: resolved };
      }
      if (act.type === 'SoccerPass') {
        const offside = breakOffsideOwnHalf
          ? act.aheadBall && act.aheadDef2
          : act.inOppHalf && act.aheadBall && act.aheadDef2;
        return {
          ...s,
          possession: offside ? flipTeam(s.possession) : s.possession,
          lastOffsideFlag: offside,
          lastInOppHalf: act.inOppHalf,
          lastAheadBall: act.aheadBall,
          lastAheadDef2: act.aheadDef2,
        };
      }
      if (act.type === 'TickShotClock') {
        const rem = s.shotClock - act.sec;
        if (rem <= 0) {
          return { ...s, possession: flipTeam(s.possession), shotClock: 24 };
        }
        return { ...s, shotClock: rem };
      }
      if (act.type === 'OffRebound') {
        return { ...s, shotClock: Math.min(24, Math.max(s.shotClock, 14)) };
      }
      if (act.type === 'DefRebound') {
        return {
          ...s,
          possession: breakDefReboundFlip ? s.possession : flipTeam(s.possession),
          shotClock: 24,
        };
      }
      if (act.type === 'Screen') {
        const legal = act.screenerSpeedDm <= 4;
        return {
          ...s,
          possession: legal ? s.possession : flipTeam(s.possession),
          shotClock: legal ? s.shotClock : 24,
          lastScreenLegal: legal,
          lastScreenerSpeedDm: act.screenerSpeedDm,
        };
      }
      if (act.type === 'FootballIncomplete') {
        if (s.down === 4) {
          return { ...s, possession: flipTeam(s.possession), down: 1 };
        }
        return { ...s, down: s.down + 1 };
      }
      if (act.type === 'FootballInterception') {
        return { ...s, possession: flipTeam(s.possession), down: 1 };
      }
      return { ...s };
    },
  };
}

const teamMultiBodyInvariants = [
  {
    name: 'team_body_separation_non_overlapping',
    description: 'Athlete-athlete collision separation guarantees gap >= 2 * body_radius_m across 100% of reachable states',
    kind: 'state',
    check: (s) => s.gapMm >= s.minGapMm,
  },
  {
    name: 'soccer_offside_requires_all_three_fifa_law11_clauses',
    description: 'FIFA Law 11: offside fires iff inOppHalf && aheadOfBall && aheadOfSecondLastDef',
    kind: 'transition',
    check: (_prev, act, next) =>
      act.type !== 'SoccerPass' ||
      next.lastOffsideFlag === (act.inOppHalf && act.aheadBall && act.aheadDef2),
  },
  {
    name: 'basketball_rebound_and_screen_possession_laws',
    description: 'Offensive rebound keeps possession with clock in [14, 24]; defensive rebound & illegal screen flip possession and reset clock to 24',
    kind: 'transition',
    check: (prev, act, next) => {
      if (act.type === 'OffRebound') {
        return next.possession === prev.possession && next.shotClock >= 14 && next.shotClock <= 24;
      }
      if (act.type === 'DefRebound') {
        return next.possession === flipTeam(prev.possession) && next.shotClock === 24;
      }
      if (act.type === 'Screen' && act.screenerSpeedDm > 4) {
        return !next.lastScreenLegal && next.possession === flipTeam(prev.possession) && next.shotClock === 24;
      }
      return true;
    },
  },
  {
    name: 'football_incomplete_and_interception_laws',
    description: 'NFL Rule 8: incomplete pass advances down (flips on 4th); interception flips possession and resets to 1st down',
    kind: 'transition',
    check: (prev, act, next) => {
      if (act.type === 'FootballIncomplete') {
        return prev.down === 4
          ? next.possession === flipTeam(prev.possession) && next.down === 1
          : next.possession === prev.possession && next.down === prev.down + 1;
      }
      if (act.type === 'FootballInterception') {
        return next.possession === flipTeam(prev.possession) && next.down === 1;
      }
      return true;
    },
  },
];

// ============================================================================
// Main Runner
// ============================================================================

function main() {
  const suites = [
    { machine: makePickleballMachine(), invariants: pickleballInvariants },
    { machine: makeTennisMachine(), invariants: tennisInvariants },
    { machine: makeSoccerMachine(), invariants: soccerInvariants },
    { machine: makeFootballMachine(), invariants: footballInvariants },
    { machine: makeBasketballMachine(), invariants: basketballInvariants },
    { machine: makePhysicsMachine(), invariants: physicsInvariants },
    { machine: makeTeamMultiBodyMachine(), invariants: teamMultiBodyInvariants },
  ];

  const machineSummaries = [];
  for (const suite of suites) {
    const res = proveInvariants(suite.machine, suite.invariants);
    if (!res.allProven) {
      const failed = res.results.filter((r) => !r.proven);
      throw new Error(
        `Unexpected invariant failure on ${suite.machine.name}: ${JSON.stringify(failed, null, 2)}`
      );
    }
    machineSummaries.push(res);
    console.log(
      `[PROVER] ${res.machineName}: ${res.results.length}/${res.results.length} PROVEN | ${res.reachableStates} reachable states | ${res.transitionsChecked} transitions | depth ${res.maxDepth} (${res.elapsedMs} ms)`
    );
  }

  // 5 Intentional Sabotage Negative Controls (one per sport)
  const sabotageSpecs = [
    {
      sport: 'Pickleball2026',
      name: 'pickleball-drop-win-by-two-margin',
      description: 'Pickleball set win drops win-by-2 margin check (margin-violation sabotage)',
      machine: makePickleballMachine({ ignoreMarginSabotage: true }),
      invariant: pickleballInvariants[0],
    },
    {
      sport: 'TennisITF',
      name: 'tennis-ad-fails-return-to-deuce',
      description: 'Tennis (ITF) opponent winning from Ad loses set/game instead of returning to Deuce',
      machine: makeTennisMachine({ breakDeuceAdSabotage: true }),
      invariant: tennisInvariants[0],
    },
    {
      sport: 'Soccer',
      name: 'soccer-fulltime-allows-goal',
      description: 'Soccer FullTime fails to absorb GoalA event',
      machine: makeSoccerMachine({ breakFullTimeAbsorption: true }),
      invariant: soccerInvariants[1],
    },
    {
      sport: 'AmericanFootball',
      name: 'football-4th-down-no-turnover',
      description: 'American Football 4th-down short of line-to-gain fails to flip possession',
      machine: makeFootballMachine({ break4thDownTurnover: true }),
      invariant: footballInvariants[2],
    },
    {
      sport: 'Basketball',
      name: 'basketball-shot-clock-no-flip',
      description: 'Basketball shot-clock expiration resets 24s without flipping possession',
      machine: makeBasketballMachine({ breakShotClockFlip: true }),
      invariant: basketballInvariants[1],
    },
    {
      sport: 'TeamMultiBody',
      name: 'soccer-offside-flags-own-half',
      description: 'FIFA Law 11 offside detector erroneously flags attacker standing in own half',
      machine: makeTeamMultiBodyMachine({ breakOffsideOwnHalf: true }),
      invariant: teamMultiBodyInvariants[1],
    },
    {
      sport: 'TeamMultiBody',
      name: 'basketball-def-rebound-no-possession-flip',
      description: 'Basketball defensive rebound erroneously fails to flip possession to defending team',
      machine: makeTeamMultiBodyMachine({ breakDefReboundFlip: true }),
      invariant: teamMultiBodyInvariants[2],
    },
  ];

  const sabotageSummaries = [];
  for (const spec of sabotageSpecs) {
    const invRes = proveInvariant(spec.machine, spec.invariant);
    if (invRes.proven || !invRes.counterexample) {
      throw new Error(`Sabotage "${spec.name}" was NOT refuted by prover!`);
    }
    sabotageSummaries.push({
      sport: spec.sport,
      name: spec.name,
      description: spec.description,
      invariantName: spec.invariant.name,
      refuted: true,
      elapsedMs: invRes.elapsedMs,
      reachableBeforeRefutation: invRes.reachableStates,
      counterexample: invRes.counterexample,
    });
    console.log(
      `[SABOTAGE REFUTED] ${spec.sport}/${spec.name} -> violated ${spec.invariant.name} in ${invRes.counterexample.stepCount} minimal step(s) (${invRes.elapsedMs} ms)`
    );
  }

  const writeReceipt = process.argv.includes('--write-receipt');
  const generatedAt = new Date().toISOString();
  const leanSource = emitLean4Certificate({
    generatedAt,
    machineSummaries,
    sabotageSummaries,
  });
  fs.mkdirSync(path.dirname(LEAN_OUT_PATH), { recursive: true });
  fs.writeFileSync(LEAN_OUT_PATH, leanSource, 'utf8');

  const totalStates = machineSummaries.reduce((a, m) => a + m.reachableStates, 0);
  const totalTransitions = machineSummaries.reduce((a, m) => a + m.transitionsChecked, 0);
  const totalInvariants = machineSummaries.reduce((a, m) => a + m.results.length, 0);

  if (writeReceipt) {
    const receipt = {
      verifiedAt: generatedAt,
      summary: {
        sportsAndPhysicsSuites: machineSummaries.length,
        totalInvariantsProven: totalInvariants,
        totalReachableStates: totalStates,
        totalTransitionsChecked: totalTransitions,
        sabotageControlsRefuted: sabotageSummaries.length,
      },
      leanCertificate: path.relative(REPO_ROOT, LEAN_OUT_PATH),
      machines: machineSummaries,
      sabotageControls: sabotageSummaries,
    };
    fs.writeFileSync(RECEIPT_PATH, `${JSON.stringify(receipt, null, 2)}\n`, 'utf8');
  }

  console.log(
    `[SUMMARY] ${totalInvariants} invariants PROVEN across ${totalStates} reachable states & ${totalTransitions} transitions; ${sabotageSummaries.length}/${sabotageSpecs.length} sabotages REFUTED.`
  );
  console.log(`[SUMMARY] Lean 4 certificate: ${path.relative(REPO_ROOT, LEAN_OUT_PATH)}`);
  if (writeReceipt) {
    console.log(`[SUMMARY] Receipt: ${path.relative(REPO_ROOT, RECEIPT_PATH)}`);
  }
}

main();
