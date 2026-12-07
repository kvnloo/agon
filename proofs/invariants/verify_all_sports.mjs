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
// 8. Padel (FIP) Machine (Glass/Mesh Enclosure, Golden Point & Advantage)
// ============================================================================

function makePadelMachine({ breakDirectWallFault = false } = {}) {
  const awardPoint = (s, scorer, wallFault) => {
    const scoreGame = (gameWinner) => {
      const ngA = gameWinner === 'A' ? s.gamesA + 1 : s.gamesA;
      const ngB = gameWinner === 'B' ? s.gamesB + 1 : s.gamesB;
      const over = ngA >= 2 || ngB >= 2;
      return {
        ...s,
        phase: over ? 'Over' : 'Live',
        winner: over ? gameWinner : null,
        gamesA: ngA,
        gamesB: ngB,
        ptsA: 0,
        ptsB: 0,
        hitter: flipTeam(s.hitter),
        bouncedOpp: false,
        lastWallFault: wallFault,
        lastWallLive: false,
      };
    };

    const advancePts = (pa, pb) => {
      if (pa === 0) return { pts: 15, won: false };
      if (pa === 15) return { pts: 30, won: false };
      if (pa === 30) return { pts: 40, won: false };
      if (pa === 40) {
        if (pb === 40) {
          if (s.mode === 'GoldenPoint') {
            return { pts: 0, won: true };
          }
          return { pts: 'Ad', won: false };
        }
        if (pb === 'Ad') return { pts: 'DeuceFromAd', won: false };
        return { pts: 0, won: true };
      }
      return { pts: 0, won: true };
    };

    if (scorer === 'A') {
      const res = advancePts(s.ptsA, s.ptsB);
      if (res.won) return scoreGame('A');
      if (res.pts === 'DeuceFromAd') {
        return {
          ...s,
          ptsA: 40,
          ptsB: 40,
          hitter: flipTeam(s.hitter),
          bouncedOpp: false,
          lastWallFault: wallFault,
          lastWallLive: false,
        };
      }
      return {
        ...s,
        ptsA: res.pts,
        hitter: flipTeam(s.hitter),
        bouncedOpp: false,
        lastWallFault: wallFault,
        lastWallLive: false,
      };
    } else {
      const res = advancePts(s.ptsB, s.ptsA);
      if (res.won) return scoreGame('B');
      if (res.pts === 'DeuceFromAd') {
        return {
          ...s,
          ptsA: 40,
          ptsB: 40,
          hitter: flipTeam(s.hitter),
          bouncedOpp: false,
          lastWallFault: wallFault,
          lastWallLive: false,
        };
      }
      return {
        ...s,
        ptsB: res.pts,
        hitter: flipTeam(s.hitter),
        bouncedOpp: false,
        lastWallFault: wallFault,
        lastWallLive: false,
      };
    }
  };

  return {
    name: 'PadelFIP',
    initialStates: [
      {
        mode: 'GoldenPoint',
        phase: 'Live',
        winner: null,
        gamesA: 0,
        gamesB: 0,
        ptsA: 0,
        ptsB: 0,
        hitter: 'A',
        bouncedOpp: false,
        lastWallFault: false,
        lastWallLive: false,
      },
      {
        mode: 'Advantage',
        phase: 'Live',
        winner: null,
        gamesA: 0,
        gamesB: 0,
        ptsA: 0,
        ptsB: 0,
        hitter: 'A',
        bouncedOpp: false,
        lastWallFault: false,
        lastWallLive: false,
      },
    ],
    actions: [
      { type: 'BounceOpp' },
      { type: 'HitWallGlass' },
      { type: 'HitWallMesh' },
      { type: 'ReturnStrike' },
      { type: 'ScorePoint', scorer: 'A' },
      { type: 'ScorePoint', scorer: 'B' },
    ],
    encode: (s) =>
      `${s.mode}|${s.phase}|${s.winner}|G${s.gamesA}-${s.gamesB}|P${s.ptsA}-${s.ptsB}|${s.hitter}|B${s.bouncedOpp ? 1 : 0}|W${s.lastWallFault ? 1 : 0}${s.lastWallLive ? 1 : 0}`,
    step: (s, act) => {
      if (s.phase === 'Over') return { ...s };
      if (act.type === 'BounceOpp') {
        return { ...s, bouncedOpp: true, lastWallFault: false, lastWallLive: false };
      }
      if (act.type === 'HitWallGlass' || act.type === 'HitWallMesh') {
        if (!s.bouncedOpp) {
          if (breakDirectWallFault) {
            // Sabotage: direct wall hit before bounce erroneously stays live!
            return { ...s, lastWallFault: false, lastWallLive: true };
          }
          return awardPoint(s, flipTeam(s.hitter), true);
        }
        return { ...s, lastWallFault: false, lastWallLive: true };
      }
      if (act.type === 'ReturnStrike') {
        return {
          ...s,
          hitter: flipTeam(s.hitter),
          bouncedOpp: false,
          lastWallFault: false,
          lastWallLive: false,
        };
      }
      if (act.type === 'ScorePoint') {
        return awardPoint(s, act.scorer, false);
      }
      return { ...s };
    },
  };
}

const padelInvariants = [
  {
    name: 'padel_direct_wall_always_faults',
    description: 'FIP Rule 13: hitting opponent glass or wire mesh directly before ground bounce always faults to opponent',
    kind: 'transition',
    check: (prev, act, next) => {
      if (
        prev.phase !== 'Live' ||
        (act.type !== 'HitWallGlass' && act.type !== 'HitWallMesh') ||
        prev.bouncedOpp
      ) {
        return true;
      }
      const scoreChanged =
        next.ptsA !== prev.ptsA ||
        next.ptsB !== prev.ptsB ||
        next.gamesA !== prev.gamesA ||
        next.gamesB !== prev.gamesB;
      return next.lastWallFault && !next.lastWallLive && scoreChanged;
    },
  },
  {
    name: 'padel_post_bounce_wall_stays_live',
    description: 'FIP Rule 12: glass or mesh rebound after ground bounce in opponent court stays live without scoring',
    kind: 'transition',
    check: (prev, act, next) => {
      if (
        prev.phase !== 'Live' ||
        (act.type !== 'HitWallGlass' && act.type !== 'HitWallMesh') ||
        !prev.bouncedOpp
      ) {
        return true;
      }
      return (
        !next.lastWallFault &&
        next.lastWallLive &&
        next.ptsA === prev.ptsA &&
        next.ptsB === prev.ptsB &&
        next.gamesA === prev.gamesA &&
        next.gamesB === prev.gamesB
      );
    },
  },
  {
    name: 'padel_golden_point_and_terminal_absorption',
    description: 'FIP Golden Point (Punto de Oro) never enters Advantage and Over strictly absorbs all transitions',
    kind: 'transition',
    check: (prev, _act, next) => {
      if (prev.mode === 'GoldenPoint' && (next.ptsA === 'Ad' || next.ptsB === 'Ad')) {
        return false;
      }
      if (prev.phase === 'Over') {
        return (
          next.phase === 'Over' &&
          next.winner === prev.winner &&
          next.gamesA === prev.gamesA &&
          next.gamesB === prev.gamesB &&
          next.ptsA === prev.ptsA &&
          next.ptsB === prev.ptsB
        );
      }
      return true;
    },
  },
];

// ============================================================================
// 9. Table Tennis (ITTF) Machine (11-pt Win-by-2, 2-Serve / 1-Deuce, Service Let)
// ============================================================================

function makeTableTennisMachine({ breakDeuceServerFlip = false } = {}) {
  const computeServer = (startServer, a, b) => {
    const total = a + b;
    if (a >= 10 && b >= 10) {
      const swaps = breakDeuceServerFlip ? Math.floor(total / 2) : total;
      return swaps % 2 === 1 ? flipTeam(startServer) : startServer;
    }
    return Math.floor(total / 2) % 2 === 1 ? flipTeam(startServer) : startServer;
  };

  return {
    name: 'TableTennisITTF',
    initialStates: [
      {
        phase: 'Live',
        winner: null,
        gamesToWin: 2,
        gamesA: 0,
        gamesB: 0,
        ptsA: 0,
        ptsB: 0,
        lastWinPts: 0,
        lastLosePts: 0,
        gameStartServer: 'A',
        server: 'A',
      },
    ],
    actions: [
      { type: 'Point', scorer: 'A' },
      { type: 'Point', scorer: 'B' },
      { type: 'ServiceLet' },
    ],
    inBounds: (s) => s.ptsA <= 13 && s.ptsB <= 13,
    encode: (s) =>
      `${s.phase}|${s.winner}|G${s.gamesA}-${s.gamesB}|P${s.ptsA}-${s.ptsB}|L${s.lastWinPts}-${s.lastLosePts}|${s.gameStartServer}:${s.server}`,
    step: (s, act) => {
      if (s.phase === 'Over') return { ...s };
      if (act.type === 'ServiceLet') return { ...s };
      const nA = act.scorer === 'A' ? s.ptsA + 1 : s.ptsA;
      const nB = act.scorer === 'B' ? s.ptsB + 1 : s.ptsB;
      const myP = act.scorer === 'A' ? nA : nB;
      const oppP = act.scorer === 'A' ? nB : nA;
      if (myP >= 11 && myP - oppP >= 2) {
        const ngA = act.scorer === 'A' ? s.gamesA + 1 : s.gamesA;
        const ngB = act.scorer === 'B' ? s.gamesB + 1 : s.gamesB;
        const over = (act.scorer === 'A' ? ngA : ngB) >= s.gamesToWin;
        const nextStart = flipTeam(s.gameStartServer);
        return {
          ...s,
          phase: over ? 'Over' : 'Live',
          winner: over ? act.scorer : null,
          gamesA: ngA,
          gamesB: ngB,
          ptsA: 0,
          ptsB: 0,
          lastWinPts: myP,
          lastLosePts: oppP,
          gameStartServer: nextStart,
          server: nextStart,
        };
      }
      return {
        ...s,
        ptsA: nA,
        ptsB: nB,
        server: computeServer(s.gameStartServer, nA, nB),
      };
    },
  };
}

const tableTennisInvariants = [
  {
    name: 'table_tennis_game_win_requires_11_and_margin_2',
    description: 'ITTF Law 2.11: completed game always satisfies winner >= 11 && winner - loser >= 2; Over requires majority of games',
    kind: 'state',
    check: (s) => {
      if (s.lastWinPts > 0 && (s.lastWinPts < 11 || s.lastWinPts - s.lastLosePts < 2)) {
        return false;
      }
      if (s.phase === 'Over') {
        const winG = s.winner === 'A' ? s.gamesA : s.gamesB;
        const loseG = s.winner === 'A' ? s.gamesB : s.gamesA;
        return winG === s.gamesToWin && loseG < s.gamesToWin;
      }
      return true;
    },
  },
  {
    name: 'table_tennis_server_rotation_two_normal_one_deuce',
    description: 'ITTF Law 2.13.3: server rotates every 2 points below 10-10 and every 1 point at/after 10-10 deuce; ServiceLet preserves score & server',
    kind: 'transition',
    check: (prev, act, next) => {
      if (prev.phase !== 'Live') return true;
      if (act.type === 'ServiceLet') {
        return (
          next.ptsA === prev.ptsA &&
          next.ptsB === prev.ptsB &&
          next.server === prev.server &&
          next.gamesA === prev.gamesA &&
          next.gamesB === prev.gamesB
        );
      }
      if (next.gamesA !== prev.gamesA || next.gamesB !== prev.gamesB) {
        return next.gameStartServer === flipTeam(prev.gameStartServer) && next.server === next.gameStartServer;
      }
      const total = next.ptsA + next.ptsB;
      const expected =
        next.ptsA >= 10 && next.ptsB >= 10
          ? total % 2 === 1
            ? flipTeam(next.gameStartServer)
            : next.gameStartServer
          : Math.floor(total / 2) % 2 === 1
            ? flipTeam(next.gameStartServer)
            : next.gameStartServer;
      return next.server === expected;
    },
  },
  {
    name: 'table_tennis_terminal_absorption',
    description: 'Once Table Tennis match reaches Over, further points and lets are absorbing no-ops',
    kind: 'transition',
    check: (prev, _act, next) =>
      prev.phase !== 'Over' ||
      (next.phase === 'Over' &&
        next.winner === prev.winner &&
        next.gamesA === prev.gamesA &&
        next.gamesB === prev.gamesB &&
        next.ptsA === prev.ptsA &&
        next.ptsB === prev.ptsB),
  },
];

// ============================================================================
// 10. Volleyball (FIVB) Machine (3-Touch Limit, Block Exemption, 25/15 Sets, Rotation)
// ============================================================================

function makeVolleyballMachine({ allowFourthTouch = false } = {}) {
  const setTarget = (setsA, setsB) => (setsA === 2 && setsB === 2 ? 15 : 25);
  const setBase = (setsA, setsB) => (setsA === 2 && setsB === 2 ? 12 : 22);

  const awardRally = (s, winnerTeam, faultReason) => {
    const nA = winnerTeam === 'A' ? s.ptsA + 1 : s.ptsA;
    const nB = winnerTeam === 'B' ? s.ptsB + 1 : s.ptsB;
    const sideOutToA = s.servingTeam === 'B' && winnerTeam === 'A';
    const nextRotA = sideOutToA ? (s.rotA + 1) % 6 : s.rotA;
    const target = setTarget(s.setsA, s.setsB);
    const myP = winnerTeam === 'A' ? nA : nB;
    const oppP = winnerTeam === 'A' ? nB : nA;
    if (myP >= target && myP - oppP >= 2) {
      const nSetsA = winnerTeam === 'A' ? s.setsA + 1 : s.setsA;
      const nSetsB = winnerTeam === 'B' ? s.setsB + 1 : s.setsB;
      const over = nSetsA >= 3 || nSetsB >= 3;
      const nextStart = over ? 0 : setBase(nSetsA, nSetsB);
      return {
        ...s,
        phase: over ? 'Over' : 'Live',
        winner: over ? winnerTeam : null,
        setsA: nSetsA,
        setsB: nSetsB,
        ptsA: nextStart,
        ptsB: nextStart,
        lastWinPts: myP,
        lastLosePts: oppP,
        lastSetWasDeciding: s.setsA === 2 && s.setsB === 2,
        servingTeam: winnerTeam,
        rotA: nextRotA,
        activeSide: flipTeam(winnerTeam),
        touches: 0,
        lastWasBlock: false,
        lastFault: faultReason,
      };
    }
    return {
      ...s,
      ptsA: nA,
      ptsB: nB,
      servingTeam: winnerTeam,
      rotA: nextRotA,
      activeSide: flipTeam(winnerTeam),
      touches: 0,
      lastWasBlock: false,
      lastFault: faultReason,
    };
  };

  return {
    name: 'VolleyballFIVB',
    initialStates: [
      {
        phase: 'Live',
        winner: null,
        setsA: 0,
        setsB: 0,
        ptsA: 22,
        ptsB: 22,
        lastWinPts: 0,
        lastLosePts: 0,
        lastSetWasDeciding: false,
        servingTeam: 'A',
        rotA: 0,
        activeSide: 'B',
        touches: 0,
        lastWasBlock: false,
        lastFault: 'None',
      },
    ],
    actions: [
      { type: 'TeamTouch' },
      { type: 'BlockTouch' },
      { type: 'CrossNet' },
      { type: 'BallDownIn' },
    ],
    inBounds: (s) => {
      const cap = setTarget(s.setsA, s.setsB) + 2;
      return s.ptsA <= cap && s.ptsB <= cap && s.touches <= 5;
    },
    encode: (s) =>
      `${s.phase}|${s.winner}|S${s.setsA}-${s.setsB}|P${s.ptsA}-${s.ptsB}|L${s.lastWinPts}-${s.lastLosePts}:${s.lastSetWasDeciding ? 1 : 0}|${s.servingTeam}:R${s.rotA}|${s.activeSide}:T${s.touches}:B${s.lastWasBlock ? 1 : 0}|${s.lastFault}`,
    step: (s, act) => {
      if (s.phase === 'Over') return { ...s };
      if (act.type === 'BlockTouch') {
        // FIVB Rule 14.4.1 & 14.4.2: block does NOT count toward team touches!
        return {
          ...s,
          touches: 0,
          lastWasBlock: true,
          lastFault: 'None',
        };
      }
      if (act.type === 'TeamTouch') {
        const nextTouches = s.touches + 1;
        if (nextTouches > 3) {
          if (allowFourthTouch) {
            // Sabotage: permits illegal 4th hit!
            return { ...s, touches: nextTouches, lastWasBlock: false, lastFault: 'None' };
          }
          return awardRally(s, flipTeam(s.activeSide), 'FourHits');
        }
        return {
          ...s,
          touches: nextTouches,
          lastWasBlock: false,
          lastFault: 'None',
        };
      }
      if (act.type === 'CrossNet') {
        return {
          ...s,
          activeSide: flipTeam(s.activeSide),
          touches: 0,
          lastWasBlock: false,
          lastFault: 'None',
        };
      }
      if (act.type === 'BallDownIn') {
        // Ball lands in-bounds on activeSide's court -> opponent wins rally
        return awardRally(s, flipTeam(s.activeSide), 'None');
      }
      return { ...s };
    },
  };
}

const volleyballInvariants = [
  {
    name: 'volleyball_touches_never_exceed_three',
    description: 'FIVB Rule 9.1: team touch count strictly stays in [0, 3]; a 4th touch triggers FourHits fault',
    kind: 'state',
    check: (s) => s.touches >= 0 && s.touches <= 3,
  },
  {
    name: 'volleyball_block_exempt_from_three_touches',
    description: 'FIVB Rule 14.4.1: BlockTouch leaves team touch count at 0 and allows 3 subsequent team touches',
    kind: 'transition',
    check: (prev, act, next) => {
      if (prev.phase !== 'Live' || act.type !== 'BlockTouch') return true;
      return (
        next.touches === 0 &&
        next.lastWasBlock === true &&
        next.ptsA === prev.ptsA &&
        next.ptsB === prev.ptsB
      );
    },
  },
  {
    name: 'volleyball_set_targets_25_and_deciding_15_plus_rotation',
    description: 'FIVB Rules 6.2 & 7.6.2: regular sets require >=25 by 2, deciding 5th set requires >=15 by 2, and side-out rotates clockwise mod 6',
    kind: 'state',
    check: (s) => {
      if (s.rotA < 0 || s.rotA > 5) return false;
      if (s.lastWinPts > 0) {
        const expectedTarget = s.lastSetWasDeciding ? 15 : 25;
        if (s.lastWinPts < expectedTarget || s.lastWinPts - s.lastLosePts < 2) {
          return false;
        }
      }
      if (s.phase === 'Over') {
        const winSets = s.winner === 'A' ? s.setsA : s.setsB;
        const loseSets = s.winner === 'A' ? s.setsB : s.setsA;
        return winSets === 3 && loseSets < 3;
      }
      return true;
    },
  },
  {
    name: 'volleyball_terminal_absorption',
    description: 'Once Volleyball match reaches Over (3 sets won), all further events are absorbing no-ops',
    kind: 'transition',
    check: (prev, _act, next) =>
      prev.phase !== 'Over' ||
      (next.phase === 'Over' &&
        next.winner === prev.winner &&
        next.setsA === prev.setsA &&
        next.setsB === prev.setsB &&
        next.ptsA === prev.ptsA &&
        next.ptsB === prev.ptsB),
  },
];

// ============================================================================
// 11. Badminton (BWF — 21-pt Win-by-2, Hard 30-pt Cap, Even/Odd Service Court)
// ============================================================================

function makeBadmintonMachine({ breakCap30 = false } = {}) {
  const courtForScore = (score) => (score % 2 === 0 ? 'R' : 'L');
  return {
    name: 'BadmintonBWF',
    initialStates: [
      {
        phase: 'Live',
        winner: null,
        gamesToWin: 2,
        gamesA: 0,
        gamesB: 0,
        ptsA: 19,
        ptsB: 19,
        server: 'A',
        serviceCourt: courtForScore(19),
        lastWinPts: 0,
        lastLosePts: 0,
      },
      {
        phase: 'Live',
        winner: null,
        gamesToWin: 2,
        gamesA: 0,
        gamesB: 0,
        ptsA: 28,
        ptsB: 28,
        server: 'A',
        serviceCourt: courtForScore(28),
        lastWinPts: 0,
        lastLosePts: 0,
      },
    ],
    actions: [
      { type: 'Point', scorer: 'A' },
      { type: 'Point', scorer: 'B' },
      { type: 'ServiceLet' },
    ],
    inBounds: (s) => s.ptsA <= 31 && s.ptsB <= 31,
    encode: (s) =>
      `${s.phase}|${s.winner}|G${s.gamesA}-${s.gamesB}|P${s.ptsA}-${s.ptsB}|${s.server}:${s.serviceCourt}|L${s.lastWinPts}-${s.lastLosePts}`,
    step: (s, act) => {
      if (s.phase === 'Over') return { ...s };
      if (act.type === 'ServiceLet') return { ...s };
      const nA = act.scorer === 'A' ? s.ptsA + 1 : s.ptsA;
      const nB = act.scorer === 'B' ? s.ptsB + 1 : s.ptsB;
      const my = act.scorer === 'A' ? nA : nB;
      const opp = act.scorer === 'A' ? nB : nA;
      const capHit = !breakCap30 && my >= 30;
      const normalWin = my >= 21 && my - opp >= 2;
      if (capHit || normalWin) {
        const ngA = act.scorer === 'A' ? s.gamesA + 1 : s.gamesA;
        const ngB = act.scorer === 'B' ? s.gamesB + 1 : s.gamesB;
        const over = (act.scorer === 'A' ? ngA : ngB) >= s.gamesToWin;
        const restartPts = over ? 0 : 19;
        return {
          ...s,
          phase: over ? 'Over' : 'Live',
          winner: over ? act.scorer : null,
          gamesA: ngA,
          gamesB: ngB,
          ptsA: restartPts,
          ptsB: restartPts,
          server: act.scorer,
          serviceCourt: courtForScore(restartPts),
          lastWinPts: my,
          lastLosePts: opp,
        };
      }
      return {
        ...s,
        ptsA: nA,
        ptsB: nB,
        server: act.scorer,
        serviceCourt: courtForScore(my),
      };
    },
  };
}

const badmintonInvariants = [
  {
    name: 'badminton_cap_30_and_win_by_two_bounds',
    description: 'BWF Law 7.5: live scores never exceed 29 (30-29 immediately ends game), and completed games satisfy either 30-29 cap or >=21 by 2',
    kind: 'state',
    check: (s) => {
      if (s.phase === 'Live' && (s.ptsA >= 30 || s.ptsB >= 30)) {
        return false;
      }
      if (s.lastWinPts > 0) {
        const capOk = s.lastWinPts === 30 && s.lastLosePts === 29;
        const normOk = s.lastWinPts >= 21 && s.lastWinPts <= 30 && s.lastWinPts - s.lastLosePts >= 2;
        if (!capOk && !normOk) return false;
      }
      if (s.phase === 'Over') {
        const winG = s.winner === 'A' ? s.gamesA : s.gamesB;
        const loseG = s.winner === 'A' ? s.gamesB : s.gamesA;
        return winG === s.gamesToWin && loseG < s.gamesToWin;
      }
      return true;
    },
  },
  {
    name: 'badminton_service_court_parity_matches_server_score',
    description: 'BWF Law 10/11: server always serves from Right on even score and Left on odd score; ServiceLet preserves state',
    kind: 'transition',
    check: (prev, act, next) => {
      if (prev.phase !== 'Live') return true;
      if (act.type === 'ServiceLet') {
        return (
          next.ptsA === prev.ptsA &&
          next.ptsB === prev.ptsB &&
          next.server === prev.server &&
          next.serviceCourt === prev.serviceCourt
        );
      }
      if (next.phase === 'Over') return true;
      const srvScore = next.server === 'A' ? next.ptsA : next.ptsB;
      return next.serviceCourt === (srvScore % 2 === 0 ? 'R' : 'L');
    },
  },
  {
    name: 'badminton_terminal_absorption',
    description: 'Once Badminton match reaches Over, all further points and lets are absorbing no-ops',
    kind: 'transition',
    check: (prev, _act, next) =>
      prev.phase !== 'Over' ||
      (next.phase === 'Over' &&
        next.winner === prev.winner &&
        next.gamesA === prev.gamesA &&
        next.gamesB === prev.gamesB &&
        next.ptsA === prev.ptsA &&
        next.ptsB === prev.ptsB),
  },
];

// ============================================================================
// 12. Baseball (MLB — Count, 2-Strike Foul Protection, Walk, 3-Out Half-Inning, Walk-Off)
// ============================================================================

function makeBaseballMachine({ foulStrikesOut = false } = {}) {
  const regInnings = 2; // Compact 2-inning regulation exploring full top/bottom/extra/walk-off transitions
  const recordOut = (s) => {
    const nextOuts = s.outs + 1;
    if (nextOuts < 3) {
      return { ...s, balls: 0, strikes: 0, outs: nextOuts };
    }
    if (!s.isBottom) {
      if (s.inning >= regInnings && s.runsHome > s.runsAway) {
        return { ...s, phase: 'Over', winner: 'Home', balls: 0, strikes: 0, outs: 0, runners: 0 };
      }
      return { ...s, isBottom: true, balls: 0, strikes: 0, outs: 0, runners: 0 };
    }
    if (s.inning >= regInnings && s.runsAway !== s.runsHome) {
      return {
        ...s,
        phase: 'Over',
        winner: s.runsAway > s.runsHome ? 'Away' : 'Home',
        balls: 0,
        strikes: 0,
        outs: 0,
        runners: 0,
      };
    }
    return { ...s, inning: s.inning + 1, isBottom: false, balls: 0, strikes: 0, outs: 0, runners: 0 };
  };

  return {
    name: 'BaseballMLB',
    initialStates: [
      {
        phase: 'Live',
        winner: null,
        inning: 1,
        isBottom: false,
        outs: 0,
        balls: 0,
        strikes: 0,
        runners: 0,
        runsAway: 0,
        runsHome: 0,
      },
    ],
    actions: [
      { type: 'Ball' },
      { type: 'Strike' },
      { type: 'Foul' },
      { type: 'SoloHR' },
    ],
    inBounds: (s) => s.inning <= 3 && s.runsAway <= 3 && s.runsHome <= 3,
    encode: (s) =>
      `${s.phase}|${s.winner}|I${s.inning}${s.isBottom ? 'B' : 'T'}|O${s.outs}|C${s.balls}-${s.strikes}|R${s.runners}|S${s.runsAway}-${s.runsHome}`,
    step: (s, act) => {
      if (s.phase === 'Over') return { ...s };
      if (act.type === 'Foul') {
        if (s.strikes < 2) return { ...s, strikes: s.strikes + 1 };
        if (foulStrikesOut) return recordOut(s);
        return { ...s };
      }
      if (act.type === 'Strike') {
        if (s.strikes + 1 >= 3) return recordOut(s);
        return { ...s, strikes: s.strikes + 1 };
      }
      if (act.type === 'Ball') {
        if (s.balls + 1 < 4) return { ...s, balls: s.balls + 1 };
        // Walk: bases loaded forces a run
        if (s.runners >= 3) {
          const nAway = s.isBottom ? s.runsAway : s.runsAway + 1;
          const nHome = s.isBottom ? s.runsHome + 1 : s.runsHome;
          const walkoff = s.isBottom && s.inning >= regInnings && nHome > nAway;
          return {
            ...s,
            phase: walkoff ? 'Over' : 'Live',
            winner: walkoff ? 'Home' : null,
            balls: 0,
            strikes: 0,
            runners: 3,
            runsAway: nAway,
            runsHome: nHome,
          };
        }
        return { ...s, balls: 0, strikes: 0, runners: s.runners + 1 };
      }
      if (act.type === 'SoloHR') {
        const nAway = s.isBottom ? s.runsAway : s.runsAway + 1;
        const nHome = s.isBottom ? s.runsHome + 1 : s.runsHome;
        const walkoff = s.isBottom && s.inning >= regInnings && nHome > nAway;
        return {
          ...s,
          phase: walkoff ? 'Over' : 'Live',
          winner: walkoff ? 'Home' : null,
          balls: 0,
          strikes: 0,
          runners: 0,
          runsAway: nAway,
          runsHome: nHome,
        };
      }
      return { ...s };
    },
  };
}

const baseballInvariants = [
  {
    name: 'baseball_two_strike_foul_never_strikes_out',
    description: 'MLB Rule 5.09(a): standard foul ball at 2 strikes never records an out or resets the count',
    kind: 'transition',
    check: (prev, act, next) => {
      if (prev.phase !== 'Live' || act.type !== 'Foul' || prev.strikes !== 2) return true;
      return (
        next.strikes === 2 &&
        next.balls === prev.balls &&
        next.outs === prev.outs &&
        next.inning === prev.inning &&
        next.isBottom === prev.isBottom
      );
    },
  },
  {
    name: 'baseball_count_and_out_bounds_plus_walkoff_winner',
    description: 'MLB Rules 5.05 & 7.01: balls in 0..3, strikes in 0..2, outs in 0..2, and Over winner strictly leads in runs',
    kind: 'state',
    check: (s) => {
      if (s.balls > 3 || s.strikes > 2 || s.outs > 2) return false;
      if (s.phase === 'Over') {
        if (s.winner === 'Away') return s.runsAway > s.runsHome && s.inning >= 2;
        if (s.winner === 'Home') return s.runsHome > s.runsAway && s.inning >= 2;
        return false;
      }
      return true;
    },
  },
  {
    name: 'baseball_terminal_absorption',
    description: 'Once Baseball game reaches Over (regulation end or walk-off), all further events are absorbing no-ops',
    kind: 'transition',
    check: (prev, _act, next) =>
      prev.phase !== 'Over' ||
      (next.phase === 'Over' &&
        next.winner === prev.winner &&
        next.runsAway === prev.runsAway &&
        next.runsHome === prev.runsHome &&
        next.inning === prev.inning),
  },
];

// ============================================================================
// 13. Golf (USGA & R&A — Match Play Dormie/Early Clinch, Penalty Monotonicity)
// ============================================================================

function makeGolfMachine({ ignoreEarlyClinch = false } = {}) {
  const totalHoles = 6; // Compact 6-hole match play exploring all dormie, early clinch, and playoff paths
  return {
    name: 'GolfUSGA',
    initialStates: [
      {
        phase: 'Live',
        winner: null,
        hole: 1,
        diff: 0, // positive = A up, negative = B up
        penaltiesApplied: 0,
      },
    ],
    actions: [
      { type: 'HoleWin', winner: 'A' },
      { type: 'HoleWin', winner: 'B' },
      { type: 'HoleHalve' },
      { type: 'PenaltyCheck', strokes: 1 },
    ],
    inBounds: (s) => s.hole <= totalHoles + 2 && s.penaltiesApplied <= 2,
    encode: (s) => `${s.phase}|${s.winner}|H${s.hole}|D${s.diff}|P${s.penaltiesApplied}`,
    step: (s, act) => {
      if (s.phase === 'Over') return { ...s };
      if (act.type === 'PenaltyCheck') {
        return { ...s, penaltiesApplied: s.penaltiesApplied + act.strokes };
      }
      const nextDiff =
        act.type === 'HoleWin' ? s.diff + (act.winner === 'A' ? 1 : -1) : s.diff;
      const remaining = Math.max(0, totalHoles - s.hole);
      const lead = Math.abs(nextDiff);
      if (!ignoreEarlyClinch && lead > remaining) {
        return {
          ...s,
          phase: 'Over',
          winner: nextDiff > 0 ? 'A' : 'B',
          diff: nextDiff,
        };
      }
      if (s.hole >= totalHoles && nextDiff !== 0) {
        return {
          ...s,
          phase: 'Over',
          winner: nextDiff > 0 ? 'A' : 'B',
          diff: nextDiff,
        };
      }
      return { ...s, hole: s.hole + 1, diff: nextDiff };
    },
  };
}

const golfInvariants = [
  {
    name: 'golf_match_play_early_clinch_never_plays_dead_holes',
    description: 'USGA Rule 3.2a(3): a Live match never has |lead| > holes remaining (e.g., 3 & 2 ends immediately)',
    kind: 'state',
    check: (s) => {
      if (s.phase === 'Live') {
        const remaining = Math.max(0, 6 - (s.hole - 1));
        if (Math.abs(s.diff) > remaining) return false;
      }
      if (s.phase === 'Over') {
        return (s.winner === 'A' && s.diff > 0) || (s.winner === 'B' && s.diff < 0);
      }
      return true;
    },
  },
  {
    name: 'golf_penalty_strictly_monotonic',
    description: 'USGA Rules 14.7/17/18: penalty strokes strictly increase player stroke count',
    kind: 'transition',
    check: (prev, act, next) =>
      prev.phase !== 'Live' ||
      act.type !== 'PenaltyCheck' ||
      next.penaltiesApplied > prev.penaltiesApplied,
  },
  {
    name: 'golf_terminal_absorption',
    description: 'Once Golf Match Play clinches or finishes, all further events are absorbing no-ops',
    kind: 'transition',
    check: (prev, _act, next) =>
      prev.phase !== 'Over' ||
      (next.phase === 'Over' &&
        next.winner === prev.winner &&
        next.diff === prev.diff &&
        next.hole === prev.hole),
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
    { machine: makePadelMachine(), invariants: padelInvariants },
    { machine: makeTableTennisMachine(), invariants: tableTennisInvariants },
    { machine: makeVolleyballMachine(), invariants: volleyballInvariants },
    { machine: makeBadmintonMachine(), invariants: badmintonInvariants },
    { machine: makeBaseballMachine(), invariants: baseballInvariants },
    { machine: makeGolfMachine(), invariants: golfInvariants },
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

  // 13 Intentional Sabotage Negative Controls (all 11 sports + multi-body team laws)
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
    {
      sport: 'PadelFIP',
      name: 'padel-direct-wall-no-fault',
      description: 'Padel FIP direct wall hit before ground bounce erroneously stays live without faulting',
      machine: makePadelMachine({ breakDirectWallFault: true }),
      invariant: padelInvariants[0],
    },
    {
      sport: 'TableTennisITTF',
      name: 'table-tennis-deuce-no-flip',
      description: 'Table Tennis ITTF 10-10 deuce erroneously keeps 2-serve rotation instead of flipping every point',
      machine: makeTableTennisMachine({ breakDeuceServerFlip: true }),
      invariant: tableTennisInvariants[1],
    },
    {
      sport: 'VolleyballFIVB',
      name: 'volleyball-allow-fourth-touch',
      description: 'Volleyball FIVB erroneously permits a 4th consecutive team touch without calling FourHits',
      machine: makeVolleyballMachine({ allowFourthTouch: true }),
      invariant: volleyballInvariants[0],
    },
    {
      sport: 'BadmintonBWF',
      name: 'badminton-ignore-30-point-cap',
      description: 'Badminton BWF Law 7.5 30-point sudden-death cap erroneously dropped, allowing 30-29 Live state',
      machine: makeBadmintonMachine({ breakCap30: true }),
      invariant: badmintonInvariants[0],
    },
    {
      sport: 'BaseballMLB',
      name: 'baseball-two-strike-foul-strikes-out',
      description: 'Baseball MLB Rule 5.09(a) two-strike foul ball erroneously triggers a 3rd strikeout',
      machine: makeBaseballMachine({ foulStrikesOut: true }),
      invariant: baseballInvariants[0],
    },
    {
      sport: 'GolfUSGA',
      name: 'golf-ignore-early-match-clinch',
      description: 'Golf USGA Rule 3.2a(3) erroneously plays dead holes when lead exceeds holes remaining',
      machine: makeGolfMachine({ ignoreEarlyClinch: true }),
      invariant: golfInvariants[0],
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
