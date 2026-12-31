export { isLegalPickleballServe } from './racket.js';
import { observeTennis, observePickleball, pickleballClaim, racketObservations, resetPickleballRally } from './racket.js';
export { racketObservations } from './racket.js';

// Sport-Blind RuleKernel + All 5 Pluggable SportRuleProfiles.
// Agon — Sport-Blind Formal Rule Kernel + Pluggable 5-Sport RuleProfiles
// Pure, deterministic, zero-mutation state transitions across
// Tennis (ITF), Pickleball (USAPA 2026), Soccer (FIFA), American Football (NFL), and Basketball (NBA/FIBA).

export function createRuleState(profile, config) {
  return {
    version: 2,
    phase: 'idle', // 'idle' | 'live' | 'terminal'
    sport: profile.createState(config),
  };
}

export function transitionRule(profile, state, event) {
  if (event.type === 'start') {
    if (state.phase !== 'idle') {
      return { ok: false, invalid: 'lifecycle_requires_idle', state };
    }
    return { ok: true, state: { version: 2, phase: 'live', sport: state.sport }, effects: [] };
  }
  if (event.type === 'reset') {
    const nextSport = profile.createState(state.sport.config);
    return { ok: true, state: { version: 2, phase: 'live', sport: nextSport }, effects: [{ kind: 'reset' }] };
  }
  if (state.phase === 'idle') {
    return { ok: false, invalid: 'contest_requires_started', state };
  }
  // Universal Law #1: terminal state strictly absorbs all contests!
  if (state.phase === 'terminal' || profile.isTerminal(state.sport)) {
    return { ok: true, state, effects: [] };
  }
  if (event.type === 'let' || event.type === 'dead') {
    if (!profile.clearRally) return { ok: true, state, effects: [{ kind: event.type }] };
    return {
      ok: true,
      state: { ...state, sport: profile.clearRally(state.sport) },
      effects: [{ kind: event.type }],
    };
  }
  const applied = profile.applyContest(state.sport, event);
  return {
    ok: true,
    state: {
      version: 2,
      phase: profile.isTerminal(applied.sport) ? 'terminal' : 'live',
      sport: applied.sport,
    },
    effects: applied.effects,
  };
}

/**
 * Step the physics world once and feed its observations into a tennis or pickleball profile.
 * Drains the world's event queue. Use racketObservations with transitionRule to record a log.
 */
export function stepRacketRules(profile, state, world, dt) {
  if (profile.provenance?.sport === 'pickleball') {
    world.setAdaptivePlayers(state.sport.config.adaptivePlayers);
  }
  world.step(dt);
  const effects = [];
  for (const observation of racketObservations(world)) {
    const result = transitionRule(profile, state, observation);
    state = result.state;
    effects.push(...(result.effects ?? []));
  }
  world.drainObservations();
  return { state, effects };
}

// ============================================================================
// 1. Tennis (ITF: 0/15/30/40/Deuce/Ad, 7-pt Tiebreak @ 6-6, Best-of-3 / Era Rules)
// ============================================================================
const TENNIS_LABELS = ['0', '15', '30', '40', 'AD'];

export const TennisItfProfile = {
  id: 'tennis_itf',
  version: '2026.1',
  provenance: { sport: 'tennis', ruleset: 'ITF Rules of Tennis 2026', edition: 2026, effectiveFrom: '2026-01-01' },

  createState(config = {}) {
    const bestOfSets = config.bestOfSets ?? 3;
    const era = config.era ?? 'modern_2017';
    // Historical Grand Slam final-set rules: 1975-2016 advantage final set (no tiebreak at 6-6);
    // 2022+ modern unified 10-point deciding-set super tiebreak!
    const finalSetTiebreak = config.finalSetTiebreak ?? (era === 'modern_2017');
    const finalSetTiebreakTarget = config.finalSetTiebreakTarget ?? (era === 'modern_2017' ? 10 : 7);
    return {
      config: {
        era,
        bestOfSets,
        tiebreakTarget: config.tiebreakTarget ?? 7,
        finalSetTiebreak,
        finalSetTiebreakTarget,
      },
      pts: [0, 0],
      games: [0, 0],
      sets: [0, 0],
      inTiebreak: false,
      serving: 0,
      serveFaults: 0,
      shot: null,
      winner: null,
    };
  },

  isTerminal(s) {
    return s.winner !== null;
  },

  clearRally(s) {
    return { ...s, shot: null };
  },

  applyContest(s, event) {
    if (s.winner !== null) return { sport: s, effects: [] };
    if (event.type === 'observation') return observeTennis(this, s, event);
    const w = event.winner === 1 ? 1 : 0;
    const l = 1 - w;
    const next = {
      config: s.config,
      pts: [s.pts[0], s.pts[1]],
      games: [s.games[0], s.games[1]],
      sets: [s.sets[0], s.sets[1]],
      inTiebreak: s.inTiebreak,
      serving: s.serving,
      serveFaults: 0,
      shot: null,
      winner: s.winner,
    };
    const effects = [];
    if (event.type === 'physical_point') {
      effects.push({ kind: 'point_won', winner: w, fault: event.fault });
    }
    const setsToWin = Math.ceil(s.config.bestOfSets / 2);

    if (next.inTiebreak) {
      next.pts[w]++;
      const totalTb = next.pts[0] + next.pts[1];
      if (totalTb % 2 === 1) next.serving = 1 - next.serving;
      const isDecidingSet = next.sets[0] === setsToWin - 1 && next.sets[1] === setsToWin - 1;
      const tbTarget = isDecidingSet && s.config.finalSetTiebreak
        ? s.config.finalSetTiebreakTarget
        : s.config.tiebreakTarget;
      if (next.pts[w] >= tbTarget && next.pts[w] - next.pts[l] >= 2) {
        if (Math.ceil(totalTb / 2) % 2 === 0) next.serving = 1 - next.serving;
        next.games[w]++;
        next.sets[w]++;
        next.pts = [0, 0];
        next.games = [0, 0];
        next.inTiebreak = false;
        effects.push({ kind: 'set_won', winner: w });
        if (next.sets[w] >= setsToWin) {
          next.winner = w;
          effects.push({ kind: 'match_won', winner: w });
        }
      }
      return { sport: next, effects };
    }

    // Standard game (0, 15, 30, 40, Deuce, AD)
    if (next.pts[w] === 3 && next.pts[l] === 4) {
      // Opponent had AD -> back to Deuce (3-3)
      next.pts[l] = 3;
      effects.push({ kind: 'deuce' });
    } else if (next.pts[w] === 4 || (next.pts[w] === 3 && next.pts[l] < 3)) {
      // Game won!
      next.games[w]++;
      next.pts = [0, 0];
      next.serving = 1 - next.serving;
      effects.push({ kind: 'game_won', winner: w });

      const isDecidingSet = next.sets[0] === setsToWin - 1 && next.sets[1] === setsToWin - 1;
      const allowTiebreakHere = !isDecidingSet || s.config.finalSetTiebreak;

      if (next.games[0] === 6 && next.games[1] === 6 && allowTiebreakHere) {
        next.inTiebreak = true;
        effects.push({ kind: 'tiebreak_start' });
      } else if (next.games[w] >= 6 && next.games[w] - next.games[l] >= 2) {
        next.sets[w]++;
        next.games = [0, 0];
        effects.push({ kind: 'set_won', winner: w });
        if (next.sets[w] >= setsToWin) {
          next.winner = w;
          effects.push({ kind: 'match_won', winner: w });
        }
      }
    } else {
      next.pts[w]++;
    }
    return { sport: next, effects };
  },

  formatHud(s) {
    if (s.winner !== null) return `MATCH: ${s.winner === 0 ? 'YOU' : 'CPU'} (${s.sets[0]}-${s.sets[1]})`;
    const p0 = s.inTiebreak ? String(s.pts[0]) : (s.pts[0] === 3 && s.pts[1] === 3 ? 'DEUCE' : TENNIS_LABELS[s.pts[0]]);
    const p1 = s.inTiebreak ? String(s.pts[1]) : (s.pts[0] === 3 && s.pts[1] === 3 ? 'DEUCE' : TENNIS_LABELS[s.pts[1]]);
    return `SETS ${s.sets[0]}-${s.sets[1]} | GAMES ${s.games[0]}-${s.games[1]} | ${p0} - ${p1}`;
  },
};

// ============================================================================
// 2. Pickleball (USAPA 2026 — Explicit PlayerId, Side-Out & Rally, ATP/Net-Post, Best-of-N)
// ============================================================================
export const Pickleball2026Profile = {
  id: 'pickleball_usapa_2026',
  version: '2026.2',
  provenance: { sport: 'pickleball', ruleset: 'USAPA 2026 Official Rulebook', edition: 2026, effectiveFrom: '2026-01-01' },

  createState(config = {}) {
    return {
      config: {
        isDoubles: config.isDoubles ?? true,
        rallyScoring: config.rallyScoring ?? false,
        adaptivePlayers: (config.adaptivePlayers ?? []).filter(player =>
          player === 'T0_P1' || player === 'T1_P1'
          || (config.isDoubles !== false && (player === 'T0_P2' || player === 'T1_P2'))),
        target: config.target ?? 11,
        margin: config.margin ?? 2,
        bestOf: config.bestOf ?? 3, // RULE-101-04 FIXED: bestOf actually decides match completion!
      },
      score: [0, 0],
      gamesWon: [0, 0],
      servingTeam: 0,
      serverNumber: (config.isDoubles ?? true) && !config.rallyScoring ? 2 : 1, // RULE-101-03 FIXED: rally doubles has no 2-server rotation
      firstServiceSequence: !config.rallyScoring,
      // RULE-101-01 FIXED: explicit PlayerId ownership (not team-score parity!)
      serverPlayerId: 'T0_P1',
      rightCourtPlayer: ['T0_P1', 'T1_P1'],
      leftCourtPlayer: ['T0_P2', 'T1_P2'],
      ...resetPickleballRally,
      rallyReplays: 0,
      winner: null,
    };
  },

  isTerminal(s) {
    return s.winner !== null;
  },

  clearRally(s) {
    return { ...s, ...resetPickleballRally };
  },

  applyContest(s, event) {
    if (s.winner !== null) return { sport: s, effects: [] };
    if (event.type === 'observation' || event.type === 'nvz_momentum_entry'
        || event.type === 'nvz_momentum_reestablished') return observePickleball(this, s, event);
    if (event.type === 'claim_wrong_player') return pickleballClaim(this, s, event);
    const next = {
      config: s.config,
      score: [s.score[0], s.score[1]],
      gamesWon: [s.gamesWon[0], s.gamesWon[1]],
      servingTeam: s.servingTeam,
      serverNumber: s.serverNumber,
      firstServiceSequence: s.firstServiceSequence,
      serverPlayerId: s.serverPlayerId,
      rightCourtPlayer: [s.rightCourtPlayer[0], s.rightCourtPlayer[1]],
      leftCourtPlayer: [s.leftCourtPlayer[0], s.leftCourtPlayer[1]],
      ...resetPickleballRally,
      lastHitterPlayerId: event.hitterPlayerId ?? null,
      rallyReplays: s.rallyReplays,
      winner: s.winner,
    };
    const effects = [];

    // RULE-101-06 & 07 & 05 & 09: explicit fault attribution
    let rallyWinner = event.winner === 1 ? 1 : 0;
    if (event.type === 'physical_point') {
      effects.push({ kind: 'rally_won', winner: rallyWinner, fault: event.fault });
    }
    if (event.type !== 'physical_point' && (event.fault === 'net_post'
        || event.fault === 'own_end_first_return' || event.fault === 'consecutive_partner_hit')) {
      rallyWinner = 1 - (event.faultTeam === 1 ? 1 : 0);
      effects.push({ kind: 'attributed_fault', fault: event.fault, winner: rallyWinner });
    }

    const cfg = s.config;
    const servingWon = rallyWinner === next.servingTeam;

    if (cfg.rallyScoring) {
      // USAPA 2026 provisional rally scoring: every rally scores 1; side-out swaps single server
      next.score[rallyWinner]++;
      if (!servingWon) {
        next.servingTeam = rallyWinner;
        next.serverNumber = 1;
        next.serverPlayerId = next.rightCourtPlayer[rallyWinner];
      } else if (cfg.isDoubles) {
        const t = next.servingTeam;
        const previousRight = next.rightCourtPlayer[t];
        next.rightCourtPlayer[t] = next.leftCourtPlayer[t];
        next.leftCourtPlayer[t] = previousRight;
      }
    } else if (servingWon) {
      // Side-out scoring: serving team earns 1 point and swaps sides explicitly
      next.score[next.servingTeam]++;
      if (cfg.isDoubles) {
        const t = next.servingTeam;
        const previousRight = next.rightCourtPlayer[t];
        next.rightCourtPlayer[t] = next.leftCourtPlayer[t];
        next.leftCourtPlayer[t] = previousRight;
      }
    } else {
      // Serving team lost rally: NO score added (Bend Law `side_out_receiving_keeps_score`!)
      if (!cfg.isDoubles || next.firstServiceSequence || next.serverNumber === 2) {
        next.servingTeam = 1 - next.servingTeam;
        next.serverNumber = 1;
        next.firstServiceSequence = false;
        next.serverPlayerId = next.rightCourtPlayer[next.servingTeam];
      } else {
        next.serverNumber = 2;
        const t = next.servingTeam;
        next.serverPlayerId = next.serverPlayerId === next.rightCourtPlayer[t]
          ? next.leftCourtPlayer[t]
          : next.rightCourtPlayer[t];
      }
    }

    // Check game win -> bestOf match completion (RULE-101-04!)
    const w = next.score[0] >= next.score[1] ? 0 : 1;
    const l = 1 - w;
    if (next.score[w] >= cfg.target && next.score[w] - next.score[l] >= cfg.margin) {
      next.gamesWon[w]++;
      effects.push({ kind: 'game_won', winner: w });
      const gamesNeeded = Math.floor(Math.max(1, cfg.bestOf) / 2) + 1;
      if (next.gamesWon[w] >= gamesNeeded) {
        next.winner = w;
        effects.push({ kind: 'match_won', winner: w });
      } else {
        next.score = [0, 0];
        next.servingTeam = 1 - w;
        next.serverNumber = cfg.isDoubles && !cfg.rallyScoring ? 2 : 1;
        next.firstServiceSequence = !cfg.rallyScoring;
        next.rightCourtPlayer = ['T0_P1', 'T1_P1'];
        next.leftCourtPlayer = ['T0_P2', 'T1_P2'];
        next.serverPlayerId = next.rightCourtPlayer[next.servingTeam];
      }
    }
    return { sport: next, effects };
  },

  formatHud(s) {
    const call = s.config.rallyScoring
      ? `${s.score[0]}-${s.score[1]}`
      : `${s.score[s.servingTeam]}-${s.score[1 - s.servingTeam]}-${s.serverNumber}`;
    return `GAMES ${s.gamesWon[0]}-${s.gamesWon[1]} | CALL ${call} (${s.serverPlayerId})`;
  },
};

/** 2026 rules with the wrong-participant claim change in 2027 Rule 5.C.1. */
export const Pickleball2027Profile = {
  ...Pickleball2026Profile,
  id: 'pickleball_usapa_2027',
  version: '2027.1',
  provenance: {
    sport: 'pickleball',
    ruleset: 'USA Pickleball Official Rulebook (Rule 5.C.1)',
    edition: 2027,
    effectiveFrom: '2027-01-01',
  },
};

// ============================================================================
// 3. Soccer (FIFA)
// ============================================================================
export const SoccerFifaProfile = {
  id: 'soccer_fifa',
  version: '2026.1',
  provenance: { sport: 'soccer', ruleset: 'IFAB / FIFA Laws of the Game 2026' },

  createState(config = {}) {
    return {
      config: { maxShots: config.maxShots ?? 10 },
      goals: [0, 0],
      shotsTaken: 0,
      half: 1, // 1, 2, 3 (FullTime)
      winner: null,
    };
  },

  isTerminal(s) {
    return s.half === 3;
  },

  applyContest(s, event) {
    if (s.half === 3) return { sport: s, effects: [] };
    const next = {
      config: s.config,
      goals: [s.goals[0], s.goals[1]],
      shotsTaken: s.shotsTaken + (event.kind === 'goal' || event.kind === 'miss' ? 1 : 0),
      half: s.half,
      winner: s.winner,
    };
    const effects = [];
    if (event.kind === 'goal') {
      const team = event.team === 1 ? 1 : 0;
      next.goals[team]++;
      effects.push({ kind: 'goal', team });
    } else if (event.kind === 'whistle_half') {
      next.half = next.half < 3 ? next.half + 1 : 3;
    }
    if (next.shotsTaken >= s.config.maxShots) {
      next.half = 3;
      next.winner = next.goals[0] > next.goals[1] ? 0 : next.goals[1] > next.goals[0] ? 1 : -1;
    }
    return { sport: next, effects };
  },

  formatHud(s) {
    return `GOALS ${s.goals[0]} - ${s.goals[1]} | SHOTS ${s.shotsTaken}/${s.config.maxShots}`;
  },
};

// ============================================================================
// 4. American Football (NFL 4-Down & 10-Yard Chain)
// ============================================================================
export const FootballNflProfile = {
  id: 'football_nfl',
  version: '2026.1',
  provenance: { sport: 'football', ruleset: 'NFL Official Playing Rules 2026' },

  createState(config = {}) {
    return {
      config: { targetScore: config.targetScore ?? 21 },
      score: [0, 0],
      possession: 0,
      down: 1,         // strictly in {1, 2, 3, 4}
      yardsToGo: 10,
      yardLine: 25,    // 0 = own goal line, 100 = opponent end zone
      winner: null,
    };
  },

  isTerminal(s) {
    return s.winner !== null;
  },

  applyContest(s, event) {
    if (s.winner !== null) return { sport: s, effects: [] };
    const next = {
      config: s.config,
      score: [s.score[0], s.score[1]],
      possession: s.possession,
      down: s.down,
      yardsToGo: s.yardsToGo,
      yardLine: s.yardLine,
      winner: s.winner,
    };
    const effects = [];
    const off = next.possession;
    const def = 1 - off;

    if (event.kind === 'touchdown') {
      next.score[off] += 6;
      next.possession = def;
      next.down = 1;
      next.yardsToGo = 10;
      next.yardLine = 25;
      effects.push({ kind: 'touchdown', team: off, pts: 6 });
    } else if (event.kind === 'field_goal') {
      next.score[off] += 3;
      next.possession = def;
      next.down = 1;
      next.yardsToGo = 10;
      next.yardLine = 25;
      effects.push({ kind: 'field_goal', team: off, pts: 3 });
    } else if (event.kind === 'safety') {
      next.score[def] += 2;
      next.possession = def;
      next.down = 1;
      next.yardsToGo = 10;
      next.yardLine = 35;
      effects.push({ kind: 'safety', team: def, pts: 2 });
    } else {
      const gained = event.yards | 0;
      next.yardLine = Math.max(0, Math.min(100, next.yardLine + gained));
      if (next.yardLine >= 100) {
        next.score[off] += 6;
        next.possession = def;
        next.down = 1;
        next.yardsToGo = 10;
        next.yardLine = 25;
        effects.push({ kind: 'touchdown', team: off, pts: 6 });
      } else if (gained >= next.yardsToGo) {
        next.down = 1;
        next.yardsToGo = Math.min(10, 100 - next.yardLine);
        effects.push({ kind: 'first_down' });
      } else if (next.down >= 4) {
        // Turnover on downs!
        next.possession = def;
        next.down = 1;
        next.yardsToGo = 10;
        next.yardLine = 100 - next.yardLine;
        effects.push({ kind: 'turnover_on_downs', newPossession: def });
      } else {
        next.down++;
        next.yardsToGo -= gained;
      }
    }

    if (next.score[0] >= s.config.targetScore) next.winner = 0;
    else if (next.score[1] >= s.config.targetScore) next.winner = 1;
    return { sport: next, effects };
  },

  formatHud(s) {
    return `SCORE ${s.score[0]}-${s.score[1]} | ${s.down}&${s.yardsToGo} @ YD ${s.yardLine}`;
  },
};

// ============================================================================
// 5. Basketball (NBA / FIBA 2pt/3pt/FT + 24s Shot Clock)
// ============================================================================
export const BasketballNbaProfile = {
  id: 'basketball_nba',
  version: '2026.1',
  provenance: { sport: 'basketball', ruleset: 'NBA / FIBA Official Rules 2026' },

  createState(config = {}) {
    return {
      config: { targetScore: config.targetScore ?? 21 },
      score: [0, 0],
      possession: 0,
      shotClock: 24, // invariant: strictly 0 <= shotClock <= 24
      makes: 0,
      attempts: 0,
      winner: null,
    };
  },

  isTerminal(s) {
    return s.winner !== null;
  },

  applyContest(s, event) {
    if (s.winner !== null) return { sport: s, effects: [] };
    const next = {
      config: s.config,
      score: [s.score[0], s.score[1]],
      possession: s.possession,
      shotClock: s.shotClock,
      makes: s.makes,
      attempts: s.attempts,
      winner: s.winner,
    };
    const effects = [];

    if (event.kind === 'shot_made') {
      const pts = event.points === 3 ? 3 : event.points === 1 ? 1 : 2;
      next.score[next.possession] += pts;
      next.makes++;
      next.attempts++;
      next.shotClock = 24;
      effects.push({ kind: 'basket', team: next.possession, pts });
    } else if (event.kind === 'shot_miss') {
      next.attempts++;
      next.shotClock = 24;
    } else if (event.kind === 'clock_tick') {
      const dec = Math.max(0, event.seconds | 0);
      if (dec >= next.shotClock) {
        next.possession = 1 - next.possession;
        next.shotClock = 24;
        effects.push({ kind: 'shot_clock_violation', newPossession: next.possession });
      } else {
        next.shotClock -= dec;
      }
    }

    if (next.score[0] >= s.config.targetScore) next.winner = 0;
    else if (next.score[1] >= s.config.targetScore) next.winner = 1;
    return { sport: next, effects };
  },

  formatHud(s) {
    return `PTS ${s.score[0]} | ${s.makes}/${s.attempts} FG | CLOCK ${s.shotClock}s`;
  },
};

export const ALL_RULE_PROFILES = [
  TennisItfProfile,
  Pickleball2026Profile,
  SoccerFifaProfile,
  FootballNflProfile,
  BasketballNbaProfile,
];
