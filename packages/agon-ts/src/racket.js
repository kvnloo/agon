import { PHYSICAL_SPECS, SPORT_PICKLEBALL, SPORT_TENNIS } from './sports.js';
import {
  A_STRIDE, A_VX, A_VZ, A_X, A_Z, OBS_BOUNCE, OBS_LEFT_ARENA,
  OBS_NET_CORD, OBS_NET_POST, OBS_NET_STOP, OBS_RACKET_GROUND, OBS_RACKET_STRIKE,
} from './world.js';

const CONTACT_KIND = {
  [OBS_BOUNCE]: 'ground',
  [OBS_RACKET_GROUND]: 'ground',
  [OBS_NET_CORD]: 'net_touch',
  [OBS_NET_STOP]: 'net_touch',
  [OBS_NET_POST]: 'net_post',
  [OBS_LEFT_ARENA]: 'left_arena',
};

const tennis = PHYSICAL_SPECS.tennis_itf;
const pickleball = PHYSICAL_SPECS.pickleball_usapa_2026;
const FOOT_RADIUS = 0.14;
const playerId = team => `T${team}_P1`;
const facing = (team, coordinate) => team === 0 ? coordinate : -coordinate;
const footSide = (team, z) => facing(team, z) >= 0 ? 0 : 1;

function* pickleballFeet(world) {
  if (world.spec.index !== SPORT_PICKLEBALL) return;
  const a = world.athletes;
  for (let team = 0; team < 2; team++) {
    const offset = team * A_STRIDE;
    yield {
      type: 'observation', kind: 'feet', player: playerId(team), team,
      x: -a[offset + A_Z], z: a[offset + A_X],
      stationary: Math.abs(a[offset + A_VZ]) < 0.0001 && Math.abs(a[offset + A_VX]) < 0.0001,
    };
  }
}

/**
 * Read one physics tick before draining the observation queue or advancing the world again.
 * Replay coordinates orient the court so team 0 defends negative X, as in the Rust rules.
 */
export function* racketObservations(world) {
  if (world.spec.index !== SPORT_TENNIS && world.spec.index !== SPORT_PICKLEBALL) return;
  let feetEmitted = false;
  for (let i = 0; i < world.obsCount; i++) {
    const code = world.obsCode[i];
    const x = -world.obsData[i * 4 + 2];
    const z = world.obsData[i * 4];
    if (code === OBS_RACKET_STRIKE) {
      const team = world.obsData[i * 4 + 3];
      yield { type: 'observation', kind: 'strike', team, player: playerId(team), footX: x, footZ: z };
      continue;
    }
    const kind = CONTACT_KIND[code];
    if (!kind) continue;
    if (!feetEmitted) {
      yield* pickleballFeet(world);
      feetEmitted = true;
    }
    yield { type: 'observation', kind, x, z };
  }
  if (!feetEmitted) yield* pickleballFeet(world);
}

function footFault(arena, width, team, side, x, z) {
  return -facing(team, x) - FOOT_RADIUS <= arena.half_length_x
    || Math.abs(z) + FOOT_RADIUS > width || Math.abs(z) < FOOT_RADIUS || footSide(team, z) !== side;
}

function settle(profile, s, winner, fault) {
  if (s.momentum && Object.keys(s.momentum).length > 0
      && fault !== 'nvz_momentum_fault' && fault !== 'wrong_server_or_receiver') {
    return stateOnly(s.pendingRally ? s : { ...s, pendingRally: { winner, fault } });
  }
  return profile.applyContest(s, { type: 'physical_point', winner, fault });
}
const stateOnly = sport => ({ sport, effects: [] });

function tennisServeFault(profile, s, fault) {
  if (s.serveFaults >= 1) return settle(profile, s, 1 - s.serving, 'double_fault');
  return {
    sport: { ...s, shot: null, serveFaults: 1 },
    effects: [{ kind: 'serve_fault', fault }],
  };
}

export function observeTennis(profile, s, e) {
  const { arena, balls } = tennis;
  const shot = s.shot;
  const serveSide = (s.pts[0] + s.pts[1]) % 2;
  const radius = balls.default.radius_m;
  if (e.kind === 'strike') {
    if (!shot) {
      if (e.team !== s.serving) return stateOnly(s);
      if (footFault(arena, arena.singles_half_width_z, e.team, serveSide, e.footX, e.footZ)) {
        return tennisServeFault(profile, s, 'serve_foot_or_line');
      }
    } else if (shot.team === e.team) {
      return settle(profile, s, 1 - e.team, 'consecutive_team_hit');
    } else if (shot.serve) {
      return shot.touchedNet
        ? { sport: { ...s, shot: null }, effects: [{ kind: 'let' }] }
        : settle(profile, s, shot.team, 'volley_fault');
    }
    return stateOnly({ ...s, shot: { team: e.team, serve: !shot, bounced: false, touchedNet: false } });
  }
  if (!shot) return stateOnly(s);

  if (e.kind === 'net_touch' && shot.serve) {
    return stateOnly({ ...s, shot: { ...shot, touchedNet: true } });
  }
  if (e.kind === 'net_post' || e.kind === 'left_arena') {
    const fault = e.kind === 'net_post' ? 'net_post' : 'out_of_bounds';
    if (shot.serve) return tennisServeFault(profile, s, fault);
    return settle(profile, s, shot.bounced ? shot.team : 1 - shot.team, fault);
  }
  if (e.kind !== 'ground') return stateOnly(s);
  if (shot.serve) {
    const depth = facing(shot.team, e.x);
    const lateral = facing(shot.team, e.z) * (serveSide === 0 ? -1 : 1);
    if (!(depth >= 0 && depth <= arena.service_line_x + radius
        && lateral >= -radius && lateral <= arena.singles_half_width_z + radius)) {
      return tennisServeFault(profile, s, 'service_box');
    }
    if (shot.touchedNet) return { sport: { ...s, shot: null }, effects: [{ kind: 'let' }] };
  } else if (shot.bounced) {
    return settle(profile, s, shot.team, 'double_bounce');
  } else if (facing(shot.team, e.x) <= 0) {
    return settle(profile, s, 1 - shot.team, 'own_end_bounce');
  } else if (Math.abs(e.x) > arena.half_length_x + radius
      || Math.abs(e.z) > arena.singles_half_width_z + radius) {
    return settle(profile, s, 1 - shot.team, 'out_of_bounds');
  }
  return stateOnly({ ...s, serveFaults: 0, shot: { ...shot, serve: false, bounced: true } });
}

export const resetPickleballRally = Object.freeze({
  shot: null,
  returns: 0,
  momentum: null,
  pendingRally: null,
  lastHitterPlayerId: null,
});

function expectedServeSide(s) {
  if (!s.config.isDoubles) return s.score[s.servingTeam] % 2;
  return s.serverPlayerId === s.rightCourtPlayer[s.servingTeam] ? 0 : 1;
}

function isInKitchen(x, z) {
  return Math.abs(x) <= pickleball.net.nvz_depth + FOOT_RADIUS
    && Math.abs(z) <= pickleball.arena.half_width_z + FOOT_RADIUS;
}

/** USA Pickleball 7.C–7.D. Heights are measured at contact in metres. */
export function isLegalPickleballServe(motion) {
  if (motion?.type === 'drop') {
    // Rule 7.D.3 allows any number of bounces after the first.
    return motion.naturalRelease === true && Number.isInteger(motion.bouncesBeforeContact)
      && motion.bouncesBeforeContact >= 1;
  }
  return motion?.type === 'volley'
    && [motion.paddleVerticalVelocity, motion.ballHeight, motion.waistHeight,
      motion.paddleHeadHeight, motion.wristHeight].every(Number.isFinite)
    && motion.paddleVerticalVelocity > 0 && motion.ballHeight < motion.waistHeight
    && motion.paddleHeadHeight <= motion.wristHeight;
}

function canTakeTwo(s, player) {
  return s.config.adaptivePlayers?.includes(player) ?? false;
}

export function observePickleball(profile, s, e) {
  const shot = s.shot;
  const { arena, net, balls } = pickleball;
  if (s.pendingRally && e.kind !== 'feet' && e.type === 'observation') return stateOnly(s);
  if (e.kind === 'strike') {
    if ((e.team !== 0 && e.team !== 1) || !e.player?.startsWith(`T${e.team}_`)) return stateOnly(s);
    if (!shot) {
      if (e.team !== s.servingTeam) return stateOnly(s);
      if (e.serveMotion !== undefined && !isLegalPickleballServe(e.serveMotion)) {
        return settle(profile, s, 1 - e.team, 'illegal_serve_motion');
      }
      const side = footSide(e.team, e.footZ);
      if (footFault(arena, arena.half_width_z, e.team, side, e.footX, e.footZ)) {
        return settle(profile, s, 1 - e.team, 'serve_foot_or_line');
      }
      if (profile.provenance.edition === 2026
          && (e.player !== s.serverPlayerId || side !== expectedServeSide(s))) {
        return settle(profile, s, 1 - e.team, 'wrong_server_or_receiver');
      }
      return stateOnly({
        ...s,
        shot: { team: e.team, bounced: false, bounces: 0, side },
        lastHitterPlayerId: e.player,
      });
    }

    if (e.serveMotion !== undefined) return stateOnly(s);
    if (e.team === shot.team) return settle(profile, s, 1 - e.team, 'consecutive_team_hit');
    const bounces = shot.bounces ?? Number(shot.bounced);
    if (bounces === 2 && !canTakeTwo(s, e.player)) {
      return settle(profile, s, 1 - e.team, 'double_bounce');
    }
    const volley = bounces === 0;
    if (volley && s.returns < 2) return settle(profile, s, 1 - e.team, 'two_bounce_violation');
    if (volley && isInKitchen(e.footX, e.footZ)) return settle(profile, s, 1 - e.team, 'nvz_volley');
    return stateOnly({
      ...s,
      shot: { team: e.team, bounced: false, bounces: 0 },
      returns: s.returns + 1,
      momentum: volley ? { ...s.momentum, [e.player]: e.team } : s.momentum,
      lastHitterPlayerId: e.player,
    });
  }

  if (e.kind === 'feet' || e.type === 'nvz_momentum_entry' || e.type === 'nvz_momentum_reestablished') {
    const team = s.momentum?.[e.player];
    if (team === undefined) return stateOnly(s);
    if (e.type !== 'nvz_momentum_reestablished') {
      if (team !== e.team) return stateOnly(s);
      if (e.type === 'nvz_momentum_entry' || isInKitchen(e.x, e.z)) {
        return settle(profile, s, 1 - team, 'nvz_momentum_fault');
      }
      if (!e.stationary) return stateOnly(s);
    }
    const momentum = { ...s.momentum };
    delete momentum[e.player];
    const next = { ...s, momentum };
    const pending = s.pendingRally;
    return pending && Object.keys(momentum).length === 0
      ? settle(profile, next, pending.winner, pending.fault)
      : stateOnly(next);
  }

  if (!shot) return stateOnly(s);
  if (e.kind === 'net_post' || e.kind === 'left_arena') {
    return settle(profile, s, (shot.bounces ?? Number(shot.bounced)) > 0 ? shot.team : 1 - shot.team,
      e.kind === 'net_post' ? 'net_post' : 'out_of_bounds');
  }
  if (e.kind !== 'ground') return stateOnly(s);
  const bounces = shot.bounces ?? Number(shot.bounced);
  if (bounces === 2) return settle(profile, s, shot.team, 'third_bounce');
  if (bounces === 1) {
    const receiver = `T${1 - shot.team}_`;
    if (!canTakeTwo(s, receiver + 'P1') && !canTakeTwo(s, receiver + 'P2')) {
      return settle(profile, s, shot.team, 'double_bounce');
    }
    return stateOnly({ ...s, shot: { ...shot, bounces: 2 } });
  }
  if (s.returns === 0) {
    const depth = facing(shot.team, e.x);
    const lateral = facing(shot.team, e.z) * (shot.side === 0 ? -1 : 1);
    if (!(depth > net.nvz_depth && depth < arena.half_length_x
        && lateral > 0 && lateral < arena.half_width_z)) {
      return settle(profile, s, 1 - shot.team, 'service_box');
    }
  } else if (Math.abs(e.x) > arena.half_length_x + balls.default.radius_m
      || Math.abs(e.z) > arena.half_width_z + balls.default.radius_m) {
    return settle(profile, s, 1 - shot.team, 'out_of_bounds');
  } else if (facing(shot.team, e.x) <= 0) {
    return settle(profile, s, 1 - shot.team, 'own_end_bounce');
  }
  return stateOnly({ ...s, shot: { ...shot, bounced: true, bounces: 1 } });
}

export function pickleballClaim(profile, s, e) {
  if ((e.claimingTeam !== 0 && e.claimingTeam !== 1)
      || (e.role !== 'server' && e.role !== 'receiver')) return stateOnly(s);
  const side = expectedServeSide(s);
  const receivingTeam = 1 - s.servingTeam;
  const receiver = (s.config.isDoubles && side === 1 ? s.leftCourtPlayer : s.rightCourtPlayer)[receivingTeam];
  const expected = e.role === 'server' ? s.serverPlayerId : receiver;
  const correct = e.observedPlayer !== expected || e.observedSide !== side;

  if (profile.provenance.edition === 2026) {
    return correct ? settle(profile, s, receivingTeam, 'wrong_server_or_receiver') : stateOnly(s);
  }
  if (e.late || !correct) return settle(profile, s, 1 - e.claimingTeam, 'wrong_server_or_receiver');
  return {
    sport: { ...s, ...resetPickleballRally, rallyReplays: s.rallyReplays + 1 },
    effects: [{ kind: 'rally_replay' }],
  };
}
