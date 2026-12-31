import test from 'node:test';
import assert from 'node:assert/strict';
import {
  SportWorldKernel,
  SPORT_TENNIS,
  SPORT_PICKLEBALL,
  SPORT_SOCCER,
  SPORT_FOOTBALL,
  SPORT_BASKETBALL,
  A_X, A_Z, A_VX, A_CHARGE,
  B_X, B_Y, B_Z, B_VX, B_VY, B_VZ, B_WX, B_WY, B_WZ,
  OBS_NET_STOP, OBS_NET_CORD, OBS_NET_POST, OBS_BOUNCE, OBS_GOAL, OBS_SWISH,
  FIXED_DT, OBS_RACKET_STRIKE,
  PHYSICAL_SPECS,
  createRuleState,
  transitionRule,
  TennisItfProfile,
  Pickleball2026Profile,
  SoccerFifaProfile,
  FootballNflProfile,
  BasketballNbaProfile,
  ALL_RULE_PROFILES,
} from '../src/index.js';

test('Zero NaN/Inf across 25,000 steps across all 5 sports', () => {
  for (let s = 0; s < 5; s++) {
    const w = new SportWorldKernel(s);
    w.launchBall(0.2, 1.8, 5.0, 2.5, 4.5, -24.0, -140.0, 25.0, 48.0);
    for (let i = 0; i < 5000; i++) {
      w.step(FIXED_DT);
      for (let j = 0; j < 12; j++) {
        assert.ok(Number.isFinite(w.ball[j]), `sport ${s} tick ${i} field ${j} not finite`);
      }
      assert.ok(w.ball[B_Y] >= w.spec.ballRadius - 0.01, `sport ${s} ground penetration at tick ${i}`);
    }
  }
});

test('Zero net tunneling at 70 m/s tennis serve speed (Swept CCD)', () => {
  const w = new SportWorldKernel(SPORT_TENNIS);
  // Launch directly into middle of net at 70 m/s (156 mph!)
  w.launchBall(0.0, 0.50, 2.0, 0.0, 0.0, -70.0, 0.0, 0.0, 0.0);
  let sawNetStop = false;
  for (let i = 0; i < 60; i++) {
    w.step(FIXED_DT);
    const n = w.drainObservations();
    for (let k = 0; k < n; k++) {
      if (w.obsCode[k] === OBS_NET_STOP || w.obsCode[k] === OBS_NET_CORD) sawNetStop = true;
    }
  }
  assert.ok(sawNetStop, '70 m/s ball must be caught by swept net CCD without tunneling');
  assert.ok(w.ball[B_Z] > 0, `Ball tunneled through net! z=${w.ball[B_Z]}`);
});

test('Net-post strike explicitly emits OBS_NET_POST (USAPA 2026 §11.L)', () => {
  const w = new SportWorldKernel(SPORT_PICKLEBALL);
  w.launchBall(w.spec.netPostX, 0.65, 1.5, 0.0, 0.0, -22.0, 0.0, 0.0, 0.0);
  let sawPost = false;
  for (let i = 0; i < 60; i++) {
    w.step(FIXED_DT);
    const n = w.drainObservations();
    for (let k = 0; k < n; k++) {
      if (w.obsCode[k] === OBS_NET_POST) sawPost = true;
    }
  }
  assert.ok(sawPost, 'Net post hit must emit OBS_NET_POST');
});

test('Passive ground bounce obeys energy conservation (E_after <= E_before)', () => {
  for (let s = 0; s < 5; s++) {
    const w = new SportWorldKernel(s);
    const r = w.spec.ballRadius;
    const Icoeff = s === SPORT_TENNIS || s === SPORT_PICKLEBALL ? 0.6667 : 0.4;
    w.launchBall(0, 1.5, 2.0, 14.0, -9.0, -18.0, 220.0, 30.0, 45.0);
    let prevE = Infinity;
    let bounced = false;
    for (let i = 0; i < 300; i++) {
      const eNow =
        0.5 * (w.ball[B_VX] ** 2 + w.ball[B_VY] ** 2 + w.ball[B_VZ] ** 2) +
        0.5 * Icoeff * r * r * (w.ball[B_WX] ** 2 + w.ball[B_WY] ** 2 + w.ball[B_WZ] ** 2);
      w.step(FIXED_DT);
      const n = w.drainObservations();
      for (let k = 0; k < n; k++) {
        if (w.obsCode[k] === OBS_BOUNCE) {
          const ePost =
            0.5 * (w.ball[B_VX] ** 2 + w.ball[B_VY] ** 2 + w.ball[B_VZ] ** 2) +
            0.5 * Icoeff * r * r * (w.ball[B_WX] ** 2 + w.ball[B_WY] ** 2 + w.ball[B_WZ] ** 2);
          assert.ok(ePost <= eNow + 0.15, `sport ${s} gained energy on passive bounce: ${ePost} > ${eNow}`);
          bounced = true;
        }
      }
      prevE = eNow;
    }
    assert.ok(bounced, `sport ${s} never bounced in test`);
  }
});

test('Deterministic replay produces identical FNV-1a stateHash', () => {
  const w1 = new SportWorldKernel(SPORT_TENNIS);
  const w2 = new SportWorldKernel(SPORT_TENNIS);
  w1.launchBall(0.4, 2.1, -9.0, -1.8, 3.2, 22.5, 185.0, -20.0, 0.0);
  w2.launchBall(0.4, 2.1, -9.0, -1.8, 3.2, 22.5, 185.0, -20.0, 0.0);
  for (let i = 0; i < 480; i++) {
    w1.step(FIXED_DT);
    w2.step(FIXED_DT);
  }
  assert.equal(w1.stateHash(), w2.stateHash());
});

test('World stepping uses sport-specific charge and stature-scaled contact limits', () => {
  const tennis = PHYSICAL_SPECS.tennis_itf.athlete;
  const pickleball = PHYSICAL_SPECS.pickleball_usapa_2026.athlete;
  for (const [sport, limits] of [[SPORT_TENNIS, tennis], [SPORT_PICKLEBALL, pickleball]]) {
    const w = new SportWorldKernel(sport);
    w.setInput(0, 0, true, 0, false, 0);
    for (let i = 0; i < 12; i++) w.step(FIXED_DT);
    assert.ok(Math.abs(w.athletes[A_CHARGE] - 12 * FIXED_DT / limits.charge_time_s) < 1e-12);
  }

  function strike(sport, height, distance, contactY) {
    const w = new SportWorldKernel(sport);
    if (height !== undefined) w.setAthleteHeight(0, height);
    w.launchBall(w.athletes[A_X] + distance, contactY, w.athletes[A_Z], 0, 0, 0, 0, 0, 0);
    w.setInput(0, 0, false, 0, true, 0);
    w.step(FIXED_DT);
    const count = w.drainObservations();
    return { hit: w.obsCode.subarray(0, count).includes(OBS_RACKET_STRIKE), vx: w.athletes[A_VX] };
  }

  const short = tennis.reference_height_m * 0.8;
  const tall = tennis.reference_height_m * 1.2;
  assert.equal(strike(SPORT_TENNIS, short, 2.7, 1).hit, false);
  assert.equal(strike(SPORT_PICKLEBALL, undefined, 2.7, 1).hit, false);
  const lunge = strike(SPORT_TENNIS, tall, 2.7, 1);
  assert.equal(lunge.hit, true);
  assert.ok(Math.abs(lunge.vx - tennis.dive_speed_mps * 1.2) < 1e-12);
  assert.equal(strike(SPORT_TENNIS, short, 0.1, 3.2).hit, false);
  assert.equal(strike(SPORT_TENNIS, tall, 0.1, 3.2).hit, true);
});

test('Basketball clean arc swishes hoop and emits OBS_SWISH', () => {
  const w = new SportWorldKernel(SPORT_BASKETBALL);
  w.setInput(0, 0, true, 0, true, 0);
  w.athletes[5] = 0.84; // sweet spot charge
  w.step(FIXED_DT);
  let swished = false;
  for (let i = 0; i < 450; i++) {
    w.step(FIXED_DT);
    const n = w.drainObservations();
    for (let k = 0; k < n; k++) {
      if (w.obsCode[k] === OBS_SWISH) swished = true;
    }
  }
  assert.ok(swished, 'Sweet-spot basketball 3pt jumper must swish hoop cleanly');
});

test('Soccer free-kick curves into goal and emits OBS_GOAL', () => {
  const w = new SportWorldKernel(SPORT_SOCCER);
  w.launchBall(0, 0.12, 1.0, 0.6, 5.4, -26.0, 12.0, -35.0, 0);
  let scored = false;
  for (let i = 0; i < 360; i++) {
    w.step(FIXED_DT);
    const n = w.drainObservations();
    for (let k = 0; k < n; k++) {
      if (w.obsCode[k] === OBS_GOAL) scored = true;
    }
  }
  assert.ok(scored, 'Curved free-kick aimed at goal mouth must emit OBS_GOAL');
});

test('Magnus effect: topspin dips strictly lower than flat and slice floats strictly higher', () => {
  const runShot = (wx) => {
    const w = new SportWorldKernel(SPORT_TENNIS);
    w.launchBall(0, 1.5, 10.0, 0, 2.5, -24.0, wx, 0, 0);
    for (let i = 0; i < 120; i++) w.step(FIXED_DT);
    return w.ball[B_Y];
  };
  const yTopspin = runShot(-300.0);
  const yFlat = runShot(0.0);
  const ySlice = runShot(300.0);
  assert.ok(yTopspin < yFlat - 0.15, `Topspin (${yTopspin}) must dip well below flat (${yFlat})`);
  assert.ok(ySlice > yFlat + 0.15, `Slice (${ySlice}) must float well above flat (${yFlat})`);
});

test('All 5 RuleProfiles obey terminal absorption & sport-specific laws', () => {
  // 1. Pickleball USAPA 2026: bestOf=3 completes match at 2 games & tracks explicit PlayerId
  let st = createRuleState(Pickleball2026Profile, { bestOf: 3, target: 11, margin: 2, rallyScoring: false });
  st = transitionRule(Pickleball2026Profile, st, { type: 'start' }).state;
  // Side-out receiving keeps score!
  const before = [...st.sport.score];
  st = transitionRule(Pickleball2026Profile, st, { type: 'contest', winner: 1 }).state;
  assert.deepEqual(st.sport.score, before, 'Side-out receiver must NOT score');
  // Win 2 full games for team 1 (now serving)
  for (let i = 0; i < 30; i++) {
    st = transitionRule(Pickleball2026Profile, st, { type: 'contest', winner: 1 }).state;
    if (st.phase === 'terminal') break;
    if (st.sport.servingTeam !== 1) {
      // Force side-out back to team 1
      st = transitionRule(Pickleball2026Profile, st, { type: 'contest', winner: 1 }).state;
      st = transitionRule(Pickleball2026Profile, st, { type: 'contest', winner: 1 }).state;
    }
  }
  assert.equal(st.phase, 'terminal');
  assert.equal(st.sport.winner, 1);
  assert.equal(st.sport.gamesWon[1], 2);
  // Terminal absorption!
  const frozen = JSON.stringify(st);
  const after = transitionRule(Pickleball2026Profile, st, { type: 'contest', winner: 0 }).state;
  assert.equal(JSON.stringify(after), frozen);

  // 2. Tennis ITF Deuce -> Ad -> Deuce symmetry
  let ts = createRuleState(TennisItfProfile, { bestOfSets: 3 });
  ts = transitionRule(TennisItfProfile, ts, { type: 'start' }).state;
  for (let i = 0; i < 3; i++) {
    ts = transitionRule(TennisItfProfile, ts, { type: 'contest', winner: 0 }).state;
    ts = transitionRule(TennisItfProfile, ts, { type: 'contest', winner: 1 }).state;
  }
  assert.deepEqual(ts.sport.pts, [3, 3]); // Deuce
  ts = transitionRule(TennisItfProfile, ts, { type: 'contest', winner: 0 }).state;
  assert.deepEqual(ts.sport.pts, [4, 3]); // AD P0
  ts = transitionRule(TennisItfProfile, ts, { type: 'contest', winner: 1 }).state;
  assert.deepEqual(ts.sport.pts, [3, 3]); // Back to Deuce!

  // 3. Football 4th-down turnover flips possession & keeps down in 1..4
  let fs = createRuleState(FootballNflProfile, {});
  fs = transitionRule(FootballNflProfile, fs, { type: 'start' }).state;
  for (let i = 0; i < 4; i++) {
    fs = transitionRule(FootballNflProfile, fs, { type: 'contest', kind: 'play', yards: 2 }).state;
    assert.ok(fs.sport.down >= 1 && fs.sport.down <= 4);
  }
  assert.equal(fs.sport.possession, 1, '4th-down failure must flip possession');
  assert.equal(fs.sport.down, 1);

  // 4. Basketball shot-clock expiry flips possession & resets clock to 24
  let bs = createRuleState(BasketballNbaProfile, {});
  bs = transitionRule(BasketballNbaProfile, bs, { type: 'start' }).state;
  bs = transitionRule(BasketballNbaProfile, bs, { type: 'contest', kind: 'clock_tick', seconds: 24 }).state;
  assert.equal(bs.sport.possession, 1);
  assert.equal(bs.sport.shotClock, 24);
  bs = transitionRule(BasketballNbaProfile, bs, { type: 'contest', kind: 'shot_made', points: 3 }).state;
  assert.equal(bs.sport.score[1], 3);

  // 5. Soccer full-time absorption
  let ss = createRuleState(SoccerFifaProfile, { maxShots: 2 });
  ss = transitionRule(SoccerFifaProfile, ss, { type: 'start' }).state;
  ss = transitionRule(SoccerFifaProfile, ss, { type: 'contest', kind: 'goal', team: 0 }).state;
  ss = transitionRule(SoccerFifaProfile, ss, { type: 'contest', kind: 'miss', team: 0 }).state;
  assert.equal(ss.phase, 'terminal');
  const ssFrozen = JSON.stringify(ss);
  ss = transitionRule(SoccerFifaProfile, ss, { type: 'contest', kind: 'goal', team: 1 }).state;
  assert.equal(JSON.stringify(ss), ssFrozen);
  assert.equal(ALL_RULE_PROFILES.length, 5);
});

test('50-year historical equipment physics: 1978 Wood Donnay vs 2004 Babolat AeroPro + 1975 advantage final set', () => {
  const strikeWith = (racketId) => {
    const w = new SportWorldKernel(SPORT_TENNIS);
    w.setRacket(racketId);
    w.athletes[0] = 0; w.athletes[1] = 10.2;
    w.launchBall(0.4, 1.05, 9.6, 0, -1.0, 12.0, 0, 0, 0);
    w.athletes[5] = 0.87; // center sweet spot
    w.setInput(0, 0, true, 0, true, 0.2);
    w.step(FIXED_DT);
    return { speed: w.lastShotSpeedMps, spin: Math.abs(w.ball[B_WX]) };
  };
  const wood = strikeWith('donnay_borg_pro');
  const aero = strikeWith('babolat_aeropro_pure_aero');
  assert.ok(aero.speed > wood.speed * 1.15, `Modern Aero (${aero.speed}) must produce significantly higher pace than 1978 Wood (${wood.speed})`);
  assert.ok(aero.spin > wood.spin * 1.40, `Modern Aero (${aero.spin}) must produce significantly higher topspin RPM than 1978 Wood (${wood.spin})`);

  // Historical Era Rules: 1975 Wood Era has NO deciding-set tiebreak at 6-6 (plays on to 7-6, 8-6!)
  let oldEra = createRuleState(TennisItfProfile, { era: 'wood_1975', bestOfSets: 3 });
  oldEra = transitionRule(TennisItfProfile, oldEra, { type: 'start' }).state;
  oldEra.sport.sets = [1, 1];
  oldEra.sport.games = [6, 5];
  oldEra.sport.pts = [0, 3]; // 0-40, opponent wins game to reach 6-6 in deciding set!
  oldEra = transitionRule(TennisItfProfile, oldEra, { type: 'contest', winner: 1 }).state;
  assert.deepEqual(oldEra.sport.games, [6, 6]);
  assert.equal(oldEra.sport.inTiebreak, false, '1975 Wood Era deciding set at 6-6 must play advantage (no tiebreak)');

  // 2026 Modern Era triggers 10-point deciding-set super tiebreak at 6-6!
  let modEra = createRuleState(TennisItfProfile, { era: 'modern_2017', bestOfSets: 3 });
  modEra = transitionRule(TennisItfProfile, modEra, { type: 'start' }).state;
  modEra.sport.sets = [1, 1];
  modEra.sport.games = [6, 5];
  modEra.sport.pts = [0, 3];
  modEra = transitionRule(TennisItfProfile, modEra, { type: 'contest', winner: 1 }).state;
  assert.equal(modEra.sport.inTiebreak, true, '2026 Modern Era deciding set at 6-6 must trigger 10-pt super tiebreak');
});
