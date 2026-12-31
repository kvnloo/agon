//! Coordinates shared by the tennis and pickleball rules. In replay logs, orient the court
//! so team 0 defends negative X. For a recording with teams on opposite ends, rotate X and Z.

use super::*;
use crate::physics::{CollisionKind, WorldObservation, WorldState};

const FOOT_RADIUS: Fixed64 = Fixed64::from_raw(601_295_421); // 0.14 m foot collider

/// Observed serve mechanics under USA Pickleball Rules 7.C–7.D.
/// Distances and velocities use SI units. The top of the paddle head may be level with the wrist.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PickleballServeMotion {
    Volley {
        paddle_vertical_velocity: Fixed64,
        ball_height: Fixed64,
        waist_height: Fixed64,
        paddle_head_height: Fixed64,
        wrist_height: Fixed64,
    },
    Drop {
        /// True when the ball was released naturally, without upward or downward propulsion.
        natural_release: bool,
        /// This profile uses the project’s single-bounce constraint. Rule 7.D.3 permits more.
        bounces_before_contact: u8,
    },
}

impl PickleballServeMotion {
    pub fn is_legal(self) -> bool {
        match self {
            Self::Volley {
                paddle_vertical_velocity, ball_height, waist_height, paddle_head_height, wrist_height,
            } => paddle_vertical_velocity > Fixed64::ZERO
                && ball_height < waist_height
                && paddle_head_height <= wrist_height,
            Self::Drop { natural_release, bounces_before_contact } => {
                natural_release && bounces_before_contact == 1
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RacketObservation {
    Strike {
        player: PlayerId,
        team: u8,
        foot_x: Fixed64,
        foot_z: Fixed64,
    },
    /// First-strike evidence including the observed service motion. Ordinary Strike remains
    /// available for replay feeds that only report contact and foot position.
    PickleballServeStrike {
        player: PlayerId,
        team: u8,
        foot_x: Fixed64,
        foot_z: Fixed64,
        motion: PickleballServeMotion,
    },
    Ground {
        x: Fixed64,
        z: Fixed64,
    },
    NetTouch,
    NetPost,
    LeftArena,
    Feet {
        player: PlayerId,
        team: u8,
        x: Fixed64,
        z: Fixed64,
        stationary: bool,
    },
}

/// Capture scoring inputs from one `step_world` tick, in simulation order, before advancing
/// the world again. A merged observation from `step_world_accum` can lose intervening contacts.
pub fn racket_observations<'a>(
    world: &'a WorldState,
    obs: &WorldObservation,
) -> impl Iterator<Item = RacketObservation> + use<'a> {
    let strike = world
        .athletes
        .get(usize::from(obs.athlete_struck))
        .filter(|a| a.active);
    let feet = world
        .athletes
        .iter()
        .take(usize::from(world.active_athlete_count))
        .filter(|a| a.active && world.spec.net.nvz_depth > Fixed64::ZERO)
        .map(|a| RacketObservation::Feet {
            player: racket_player_id(a.id, a.team, world.active_athlete_count / 2),
            team: a.team,
            x: a.pos.x,
            z: a.pos.z,
            stationary: a.vel.x == Fixed64::ZERO && a.vel.z == Fixed64::ZERO,
        });
    let contacts = obs
        .ball_contacts
        .into_iter()
        .filter_map(|(kind, pos)| match kind {
            CollisionKind::Ground => Some(RacketObservation::Ground { x: pos.x, z: pos.z }),
            CollisionKind::NetCord | CollisionKind::NetMesh => Some(RacketObservation::NetTouch),
            CollisionKind::NetPost => Some(RacketObservation::NetPost),
            _ => None,
        });
    strike
        .map(|a| RacketObservation::Strike {
            player: racket_player_id(a.id, a.team, world.active_athlete_count / 2),
            team: a.team,
            foot_x: a.pos.x,
            foot_z: a.pos.z,
        })
        .into_iter()
        .chain(feet)
        .chain(contacts)
        .chain(obs.left_arena.then_some(RacketObservation::LeftArena))
}

fn racket_player_id(index: u8, team: u8, per_team: u8) -> PlayerId {
    PlayerId(index - team * per_team + 2 * team)
}

fn facing(team: u8, coordinate: Fixed64) -> Fixed64 {
    if team == 0 { coordinate } else { -coordinate }
}

fn side_from_feet(team: u8, z: Fixed64) -> CourtSide {
    if facing(team, z) >= Fixed64::ZERO {
        CourtSide::RightEven
    } else {
        CourtSide::LeftOdd
    }
}

fn serve_foot_fault(
    spec: &SportSpec,
    team: u8,
    side: CourtSide,
    half_width: Fixed64,
    x: Fixed64,
    z: Fixed64,
) -> bool {
    -facing(team, x) - FOOT_RADIUS <= spec.arena.half_length_x
        || z.abs() + FOOT_RADIUS > half_width
        || z.abs() < FOOT_RADIUS
        || side_from_feet(team, z) != side
}

pub(super) fn unchanged<S>(state: S) -> RuleResult<S>
where
    S: RacketState,
{
    outcome(state, false, None)
}

fn outcome<S: RacketState>(
    state: S,
    state_changed: bool,
    fault: Option<FaultReason>,
) -> RuleResult<S> {
    RuleResult {
        phase: state.phase(),
        winner: state.winner(),
        state,
        state_changed,
        point_awarded_to: None,
        fault_triggered: fault,
    }
}

pub(super) trait RacketState {
    fn phase(&self) -> RulePhase;
    fn winner(&self) -> Option<u8>;
}

impl RacketState for TennisState {
    fn phase(&self) -> RulePhase {
        self.phase
    }
    fn winner(&self) -> Option<u8> {
        self.winner
    }
}

impl RacketState for Pickleball2026State {
    fn phase(&self) -> RulePhase {
        self.phase
    }
    fn winner(&self) -> Option<u8> {
        self.winner
    }
}

impl TennisRuleProfile {
    pub(super) fn reset_shot(state: &mut TennisState) {
        state.last_hitting_team = None;
        state.bounced_since_hit = false;
        state.serve_touched_net = false;
    }

    fn rally_fault(
        &self,
        state: TennisState,
        team: u8,
        reason: FaultReason,
    ) -> RuleResult<TennisState> {
        let mut result = self.award_point(state, 1 - team);
        result.fault_triggered = Some(reason);
        result
    }

    pub(super) fn observe(
        &self,
        mut next: TennisState,
        obs: RacketObservation,
    ) -> RuleResult<TennisState> {
        if let RacketObservation::Strike {
            team,
            foot_x,
            foot_z,
            ..
        } = obs
        {
            if team > 1 || (next.phase == RulePhase::Idle && team != next.server) {
                return unchanged(next);
            }
            if next.last_hitting_team.is_none() {
                if team != next.server {
                    return unchanged(next);
                }
                let spec = SportSpec::preset(SportId::TennisItf, None);
                if serve_foot_fault(
                    &spec,
                    team,
                    next.expected_serve_side,
                    TENNIS_SINGLES_HALF_WIDTH_Z,
                    foot_x,
                    foot_z,
                ) {
                    return self.transition(&next, &TennisEvent::ServeFault);
                }
                next.phase = RulePhase::Live;
            } else if next.last_hitting_team == Some(team) {
                return self.rally_fault(next, team, FaultReason::ConsecutiveTeamHit);
            } else if !next.serve_in_play {
                if next.serve_touched_net {
                    return self.transition(&next, &TennisEvent::ServeLet);
                }
                return self.rally_fault(next, team, FaultReason::VolleyFault);
            }
            next.last_hitting_team = Some(team);
            next.bounced_since_hit = false;
            return outcome(next, true, None);
        }

        let Some(hitter) = next.last_hitting_team else {
            return unchanged(next);
        };
        match obs {
            RacketObservation::NetTouch if !next.serve_in_play => {
                next.serve_touched_net = true;
                outcome(next, true, None)
            }
            RacketObservation::Ground { x, z } if !next.serve_in_play => self.transition(
                &next,
                &TennisEvent::ServeLanding {
                    pos_x: x,
                    pos_z: z,
                    touched_net_cord: next.serve_touched_net,
                    foot_fault: false,
                },
            ),
            RacketObservation::Ground { .. } if next.bounced_since_hit => {
                self.rally_fault(next, 1 - hitter, FaultReason::DoubleBounce)
            }
            RacketObservation::Ground { x, z } => {
                let spec = SportSpec::preset(SportId::TennisItf, None);
                if facing(hitter, x) <= Fixed64::ZERO {
                    self.rally_fault(next, hitter, FaultReason::OwnEndBounce)
                } else if x.abs() > spec.arena.half_length_x + TENNIS_BALL_RADIUS
                    || z.abs() > TENNIS_SINGLES_HALF_WIDTH_Z + TENNIS_BALL_RADIUS
                {
                    self.rally_fault(next, hitter, FaultReason::OutOfBounds)
                } else {
                    next.bounced_since_hit = true;
                    outcome(next, true, None)
                }
            }
            RacketObservation::NetPost | RacketObservation::LeftArena => {
                if !next.serve_in_play {
                    return self.transition(&next, &TennisEvent::ServeFault);
                }
                let team = if next.bounced_since_hit {
                    1 - hitter
                } else {
                    hitter
                };
                let reason = if obs == RacketObservation::NetPost {
                    FaultReason::NetPost
                } else {
                    FaultReason::OutOfBounds
                };
                self.rally_fault(next, team, reason)
            }
            _ => unchanged(next),
        }
    }
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PickleballEdition {
    #[default]
    Usapa2026 = 26,
    Usapa2027 = 27,
}

impl PickleballEdition {
    pub const fn effective_from(self) -> &'static str {
        match self {
            Self::Usapa2026 => "2026-01-01",
            Self::Usapa2027 => "2027-01-01",
        }
    }

    pub(super) const fn ruleset_id(self) -> &'static str {
        match self {
            Self::Usapa2026 => "usapa_2026_full",
            Self::Usapa2027 => "usapa_2027_5c1",
        }
    }

    pub(super) const fn title(self) -> &'static str {
        match self {
            Self::Usapa2026 => "2026 Official Rulebook (Sections 4, 7, 9, 11, 12)",
            Self::Usapa2027 => "2027 Official Rulebook (Rule 5.C.1)",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PickleballRole {
    Server,
    Receiver,
}

/// The participant/court assignment challenged and timing of the claim, as recorded by the
/// official. The rule profile compares the observed assignment to the expected one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PickleballClaim {
    pub claiming_team: u8,
    pub role: PickleballRole,
    pub observed_player: PlayerId,
    pub observed_side: CourtSide,
    pub late: bool,
}

impl Pickleball2026RuleProfile {
    pub(super) fn serve_lands_in_box(team: u8, side: CourtSide, x: Fixed64, z: Fixed64) -> bool {
        let spec = SportSpec::preset(SportId::PickleballUsapa2026, None);
        let depth = facing(team, x);
        let lateral = facing(team, z);
        depth > spec.net.nvz_depth
            && depth < spec.arena.half_length_x
            && lateral.abs() < spec.arena.half_width_z
            && match side {
                CourtSide::RightEven => lateral < Fixed64::ZERO,
                CourtSide::LeftOdd => lateral > Fixed64::ZERO,
            }
    }

    pub(super) fn resolve_claim(
        &self,
        mut next: Pickleball2026State,
        claim: PickleballClaim,
    ) -> RuleResult<Pickleball2026State> {
        if claim.claiming_team > 1 || next.phase != RulePhase::Live {
            return unchanged(next);
        }
        let side = next.expected_serve_side;
        let receiver_team = 1 - next.serving_team;
        let expected_player = match claim.role {
            PickleballRole::Server => next.active_server,
            PickleballRole::Receiver => {
                next.team_positions[receiver_team as usize][if self.config.doubles {
                    side as usize
                } else {
                    0
                }]
            }
        };
        let correct = claim.observed_player != expected_player || claim.observed_side != side;
        if self.edition == PickleballEdition::Usapa2026 {
            if correct {
                let serving_team = next.serving_team;
                return self.resolve_rally_fault(
                    next,
                    serving_team,
                    FaultReason::WrongServerOrReceiver,
                );
            }
            return unchanged(next);
        }
        if !correct || claim.late {
            self.resolve_rally_fault(
                next,
                claim.claiming_team,
                FaultReason::WrongServerOrReceiver,
            )
        } else {
            Self::reset_rally_tracking(&mut next);
            next.rally_replays = next.rally_replays.saturating_add(1);
            outcome(next, true, None)
        }
    }

    pub(super) fn observe(
        &self,
        next: Pickleball2026State,
        obs: RacketObservation,
    ) -> RuleResult<Pickleball2026State> {
        if next.pending_rally_fault.is_some() && !matches!(obs, RacketObservation::Feet { .. }) {
            return unchanged(next);
        }
        if let RacketObservation::Feet { player, .. } = obs {
            if !next.has_nvz_momentum(player) {
                return unchanged(next);
            }
        }
        let spec = SportSpec::preset(SportId::PickleballUsapa2026, None);
        let in_nvz = |x: Fixed64, z: Fixed64| {
            x.abs() <= spec.net.nvz_depth + FOOT_RADIUS
                && z.abs() <= spec.arena.half_width_z + FOOT_RADIUS
        };
        let event = match obs {
            RacketObservation::Strike {
                player,
                team,
                foot_x,
                foot_z,
            } | RacketObservation::PickleballServeStrike {
                player, team, foot_x, foot_z, ..
            } => {
                if self.player_team(player) != Some(team) {
                    return unchanged(next);
                }
                if next.last_hitting_team.is_none() {
                    if team != next.serving_team {
                        return unchanged(next);
                    }
                    if let RacketObservation::PickleballServeStrike { motion, .. } = obs {
                        if !motion.is_legal() {
                            return self.resolve_rally_fault(next, team, FaultReason::IllegalServeMotion);
                        }
                    }
                    let side = side_from_feet(team, foot_z);
                    if serve_foot_fault(&spec, team, side, spec.arena.half_width_z, foot_x, foot_z)
                    {
                        return self.resolve_rally_fault(
                            next,
                            team,
                            FaultReason::ServeFootOrLineFault,
                        );
                    }
                    Pickleball2026Event::Serve {
                        server: player,
                        side,
                    }
                } else {
                    if matches!(obs, RacketObservation::PickleballServeStrike { .. }) {
                        return unchanged(next);
                    }
                    Pickleball2026Event::PlayerHit {
                        player,
                        team,
                        in_nvz: in_nvz(foot_x, foot_z),
                    }
                }
            }
            RacketObservation::Feet {
                player,
                team,
                x,
                z,
                stationary,
            } => {
                if in_nvz(x, z) {
                    Pickleball2026Event::NvzMomentumEntry { player, team }
                } else if stationary {
                    Pickleball2026Event::NvzMomentumReestablished { player }
                } else {
                    return unchanged(next);
                }
            }
            RacketObservation::Ground { x, z } => Pickleball2026Event::BallBounced {
                pos_x: x,
                pos_z: z,
                in_bounds: x.abs() <= spec.arena.half_length_x + spec.ball.radius_m
                    && z.abs() <= spec.arena.half_width_z + spec.ball.radius_m,
            },
            RacketObservation::NetPost | RacketObservation::LeftArena => {
                let Some(hitter) = next.last_hitting_team else {
                    return unchanged(next);
                };
                let team = if next.bounces_since_last_hit > 0 {
                    1 - hitter
                } else {
                    hitter
                };
                let reason = if obs == RacketObservation::NetPost {
                    FaultReason::NetPost
                } else {
                    FaultReason::OutOfBounds
                };
                return self.resolve_rally_fault(next, team, reason);
            }
            RacketObservation::NetTouch => return unchanged(next),
        };
        self.transition(&next, &event)
    }
}
