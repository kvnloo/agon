import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  A_X, A_Z, Pickleball2026Profile, Pickleball2027Profile, SPORT_PICKLEBALL, SPORT_TENNIS,
  SportWorldKernel, TennisItfProfile, createRuleState, racketObservations, stepRacketRules, transitionRule,
} from '../src/index.js';

const start = { type: 'start' };
const strike = (team, footX, footZ, player = 'T' + team + '_P1') =>
  ({ type: 'observation', kind: 'strike', team, player, footX, footZ });
const ground = (x, z) => ({ type: 'observation', kind: 'ground', x, z });

function replay(profile, config, log) {
  let state = createRuleState(profile, config);
  const effects = [];
  for (const event of log) {
    const result = transitionRule(profile, state, event);
    assert.equal(result.ok, true);
    state = result.state;
    effects.push(...result.effects);
  }
  return { sport: state.sport, effects };
}

function flight(world, team, x, z, y, vx, vy, vz) {
  world.launchBall(z, y, -x, vz, vy, -vx, 0, 0, 0);
  world.pointResolved = 1; // Isolate the flight from scripted opponents.
  const log = [strike(team, x, z)];
  let bounces = 0;
  for (let i = 0; i < 4000 && bounces < 2; i++) {
    world.step(1 / 1000);
    for (const event of racketObservations(world)) {
      if (event.kind !== 'feet') log.push(event);
      if (event.kind === 'ground') bounces++;
    }
    world.drainObservations();
  }
  assert.equal(bounces, 2);
  return log;
}

test('A simulated racket contact records the striking athlete and their feet', () => {
  const world = new SportWorldKernel(SPORT_TENNIS);
  world.athletes[A_X] = 1;
  world.athletes[A_Z] = 12.2;
  world.launchBall(1, 1, 12.1, 0, 0, 0, 0, 0, 0);
  world.setInput(0, 0, false, 0, true, 0);
  world.step(1 / 1000);
  const contact = [...racketObservations(world)].find(event => event.kind === 'strike');
  assert.ok(contact);
  assert.equal(contact.player, 'T0_P1');
  assert.ok(Math.abs(contact.footX + 12.2) < 0.00001);
  assert.equal(contact.footZ, 1);
});

test('Tennis simulation observations decide 24 points, six games and a set', () => {
  const world = new SportWorldKernel(SPORT_TENNIS);
  const log = [start];
  for (let game = 0; game < 6; game++) {
    for (let point = 0; point < 4; point++) {
      const side = point % 2 === 0 ? 1 : -1;
      if (game % 2 === 0) {
        log.push(...flight(world, 0, -12.2, side, 2.8, 25, 0, -4 * side));
      } else {
        for (let attempt = 0; attempt < 2; attempt++) {
          log.push(...flight(world, 1, 12.2, -side, 2.8, -5, 0, 0));
        }
      }
    }
  }
  const { sport, effects } = replay(TennisItfProfile, { bestOfSets: 1 }, log);
  assert.equal(effects.filter(e => e.kind === 'game_won').length, 6);
  assert.deepEqual(sport.sets, [1, 0]);
  assert.equal(sport.winner, 0);
});

test('Pickleball simulation observations decide an eleven-point game', () => {
  const world = new SportWorldKernel(SPORT_PICKLEBALL);
  const log = [start];
  for (let point = 0; point < 11; point++) {
    const side = point % 2 === 0 ? 1 : -1;
    log.push(...flight(world, 0, -7, side, 0.85, 15, 3.9, -3 * side));
  }
  const { sport, effects } = replay(Pickleball2026Profile, { isDoubles: false, bestOf: 1 }, log);
  assert.deepEqual(effects.filter(e => e.kind === 'rally_won').map(e => e.winner), Array(11).fill(0));
  assert.deepEqual(sport.score, [11, 0]);
  assert.deepEqual(sport.gamesWon, [1, 0]);
  assert.equal(sport.winner, 0);
});

test('Pickleball serve rejects the kitchen line, short and wrong-box landings', () => {
  for (const [x, z, legal] of [
    [4, -1, true], [2.1, -1, false], [2.1336, -1, false],
    [4, 1, false], [4, 0, false], [6.7056, -1, false], [4, -3.048, false], [-4, -1, false],
  ]) {
    const { effects } = replay(Pickleball2026Profile, {}, [
      start, strike(0, -7, 1), { ...ground(x, z), inBounds: !legal },
    ]);
    assert.equal(effects.some(e => e.fault === 'service_box'), !legal, String([x, z]));
  }
});

test('Kitchen momentum can reverse a provisional rally result through observations or events', () => {
  const rally = [
    start, strike(0, -7, 1), ground(4, -1), strike(1, 4, -1), ground(-4, 1),
    strike(0, -4, 1), strike(1, 2.4, 0), ground(-4, 1), ground(-4.5, 1),
  ];
  const feet = { type: 'observation', kind: 'feet', player: 'T1_P1', team: 1, x: 2.1336, z: 0 };
  const entry = { type: 'nvz_momentum_entry', player: 'T1_P1', team: 1 };
  const reset = { type: 'nvz_momentum_reestablished', player: 'T1_P1' };
  assert.deepEqual(replay(Pickleball2026Profile, {}, rally).sport.score, [0, 0]);
  for (const event of [feet, entry]) {
    const { sport, effects } = replay(Pickleball2026Profile, {}, [...rally, event]);
    assert.deepEqual(sport.score, [1, 0]);
    assert.equal(effects.at(-1).fault, 'nvz_momentum_fault');
  }
  const { sport, effects } = replay(Pickleball2026Profile, {}, [...rally, reset, entry]);
  assert.equal(sport.servingTeam, 1);
  assert.equal(effects.at(-1).fault, 'double_bounce');
});

test('The same claim log gives different outcomes under 2026 and 2027 editions', () => {
  const log = [start, strike(0, -7, 1), ground(4, -1)];
  const claim = { type: 'claim_wrong_player', role: 'receiver', claimingTeam: 1,
    observedPlayer: 'T1_P2', observedSide: 0, late: false };
  const config = { rallyScoring: true };
  const old = replay(Pickleball2026Profile, config, [...log, claim]);
  const modern = replay(Pickleball2027Profile, config, [...log, claim]);
  assert.equal(Pickleball2026Profile.provenance.effectiveFrom, '2026-01-01');
  assert.equal(Pickleball2027Profile.provenance.effectiveFrom, '2027-01-01');
  assert.deepEqual(old.sport.score, [0, 1]);
  assert.deepEqual(modern.sport.score, [0, 0]);
  assert.equal(modern.sport.serverPlayerId, 'T0_P1');
  assert.equal(modern.sport.rallyReplays, 1);
  assert.deepEqual(modern.effects, [{ kind: 'rally_replay' }]);

  const complete = [...log, claim, strike(0, -7, 1), ground(4, -1), ground(5, -1)];
  const shortGame = { ...config, target: 1, margin: 1, bestOf: 1 };
  assert.equal(replay(Pickleball2026Profile, shortGame, complete).sport.winner, 1);
  assert.equal(replay(Pickleball2027Profile, shortGame, complete).sport.winner, 0);

  for (const invalid of [{ ...claim, late: true }, { ...claim, observedPlayer: 'T1_P1' }]) {
    const result = replay(Pickleball2027Profile, config, [...log, invalid]);
    assert.deepEqual(result.sport.score, [1, 0]);
    assert.equal(result.effects.at(-1).fault, 'wrong_server_or_receiver');
  }
  const no2026Fault = replay(Pickleball2026Profile, config, [...log, { ...claim, observedPlayer: 'T1_P1' }]);
  assert.deepEqual(no2026Fault.sport.score, [0, 0]);
});

test('Out-of-arena launches fail before mutating a pickleball world', () => {
  const world = new SportWorldKernel(SPORT_PICKLEBALL);
  const before = world.stateHash();
  for (const pos of [[0, 2, 30], [30, 2, 0], [0, -1, 0], [0, 30, 0], [0, 2, NaN]]) {
    assert.throws(() => world.launchBall(...pos, 1, 0, 0, 0, 0, 0), RangeError);
    assert.equal(world.stateHash(), before);
  }
});

test('Pickleball 2027 checks volley and drop serve motion', () => {
  const volley = (arc, ball, head) => ({
    type: 'volley', paddleVerticalVelocity: arc, ballHeight: ball, waistHeight: 1,
    paddleHeadHeight: head, wristHeight: 0.8,
  });
  const drop = (naturalRelease, bouncesBeforeContact) => ({
    type: 'drop', naturalRelease, bouncesBeforeContact,
    paddleVerticalVelocity: -1, ballHeight: 1.2, waistHeight: 1, paddleHeadHeight: 1, wristHeight: 0.8,
  });
  for (const [serveMotion, legal] of [
    [volley(1, 0.9, 0.75), true], [volley(0, 0.9, 0.75), false],
    [volley(-1, 0.9, 0.75), false], [volley(1, 1.0, 0.75), false], [volley(1, 0.9, 0.85), false],
    [drop(true, 1), true], [drop(false, 1), false], [drop(true, 0), false], [drop(true, 2), true],
    [drop(false, 2), false], [drop(true, 1.5), false], [drop(true, Infinity), false],
  ]) {
    const log = [start, { ...strike(0, -7.1, 1), serveMotion }];
    if (legal) log.push(ground(4, -1));
    const { sport, effects } = replay(Pickleball2027Profile, {}, log);
    assert.equal(effects.some(e => e.fault === 'illegal_serve_motion'), !legal);
    if (legal) assert.equal(sport.shot.bounces, 1);
  }
});

test('Pickleball adaptive receiver may return the second bounce or fault on the third', () => {
  const config = { isDoubles: false, adaptivePlayers: ['T1_P1'] };
  const serve = [start, strike(0, -7.1, 1)];
  const first = ground(4, -1);
  const outside = ground(7.5, -4.5);
  const replay2027 = (cfg, ...log) => replay(Pickleball2027Profile, cfg, [...serve, ...log]);
  assert.equal(replay2027(config, first, outside).sport.shot.bounces, 2);
  assert.equal(replay2027(config, first, outside, ground(-2, 4.5)).effects.at(-1).fault, 'third_bounce');
  const returned = replay2027(config, first, outside, strike(1, 7.5, -4.5));
  assert.equal(returned.sport.shot.bounces, 0);
  assert.equal(returned.sport.shot.team, 1);
  assert.equal(replay2027(config, first, outside, strike(1, 7.5, -4.5), ground(-4, 4.5))
    .effects.at(-1).fault, 'out_of_bounds');
  assert.equal(replay2027({ isDoubles: false }, first, outside).effects.at(-1).fault, 'double_bounce');
  assert.equal(replay2027(config, outside).effects.at(-1).fault, 'service_box');
  assert.equal(replay2027(config, strike(1, 4, -1)).effects.at(-1).fault, 'two_bounce_violation');
});

test('The coupled world and rule kernel leave an adaptive receiver a second bounce', () => {
  const profile = Pickleball2027Profile;
  const config = { isDoubles: false, adaptivePlayers: ['T1_P1'] };
  const world = new SportWorldKernel(SPORT_PICKLEBALL);
  let state = transitionRule(profile, createRuleState(profile, config), start).state;
  state = transitionRule(profile, state, strike(0, -7.1, 1)).state;
  world.lastHitter = 0;
  world.launchBall(-2.7, world.spec.ballRadius + 0.001, -2.5, -1, -5, 0, 0, 0, 0);
  const effects = [];
  let bounces = 0;
  for (let tick = 0; tick < 2000 && bounces < 3; tick++) {
    const result = stepRacketRules(profile, state, world, 1 / 1000);
    state = result.state;
    effects.push(...result.effects);
    if (world.bounceCountSinceHit !== bounces) {
      bounces = world.bounceCountSinceHit;
      assert.equal(world.pointResolved, bounces === 3 ? 1 : 0);
    }
  }
  assert.equal(bounces, 3);
  assert.equal(effects.at(-1).fault, 'third_bounce');
});
