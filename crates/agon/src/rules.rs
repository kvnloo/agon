//! Sport-blind `RuleKernel` protocol and complete, panic-free `RuleProfile` implementations
//! for all 11 sports (Tennis ITF, Pickleball USAPA 2026 with explicit player identity,
//! Soccer FIFA, American Football NFL, Basketball NBA/FIBA, Padel FIP, Table Tennis ITTF,
//! Volleyball FIVB, Badminton BWF, Baseball MLB, and Golf USGA / R&A).

use core::fmt::Debug;

use crate::fixed::{Fixed64, Fnv1a64};
use crate::sports::{SportId, SportSpec};

mod racket;
use racket::unchanged;
pub use racket::{PickleballClaim, PickleballEdition, PickleballRole, PickleballServeMotion, RacketObservation, racket_observations};
use crate::sports::generated::{TENNIS_BALL_RADIUS, TENNIS_SERVICE_LINE_X, TENNIS_SINGLES_HALF_WIDTH_Z};

/// Explicit player identity (`0..=3`, `u8::MAX` = none). Never derived from score parity.
#[repr(transparent)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct PlayerId(pub u8);

impl PlayerId {
    pub const NONE: Self = Self(u8::MAX);
}

/// Lateral court side for explicit service area tracking.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Hash)]
pub enum CourtSide {
    #[default]
    RightEven = 0,
    LeftOdd = 1,
}

/// Sport-blind lifecycle phase driven by `RuleKernel`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Hash)]
pub enum RulePhase {
    #[default]
    Idle = 0,
    Live = 1,
    Terminal = 2,
}

/// Provenance metadata citing the official rulebook edition encoded by a `RuleProfile`.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct RuleProvenance {
    pub sport: SportId,
    pub ruleset_id: &'static str,
    pub authority: &'static str,
    pub edition: &'static str,
    /// ISO 8601 edition start date, when known.
    pub effective_from: Option<&'static str>,
}

/// Structured fault taxonomy across racket/ball sports.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Hash)]
pub enum FaultReason {
    #[default]
    None = 0,
    OutOfBounds = 1,
    NetMesh = 2,
    NetPost = 3,
    OwnEndBounce = 4,
    TwoBounceViolation = 5,
    NvzVolley = 6,
    ConsecutiveTeamHit = 7,
    DoubleBounce = 8,
    WrongServerOrReceiver = 9,
    ServeFootOrLineFault = 10,
    Offside = 11,
    ShotClockViolation = 12,
    TurnoverOnDowns = 13,
    NvzMomentumFault = 14,
    DoubleFault = 15,
    IllegalScreen = 16,
    IncompletePass = 17,
    DirectWallBeforeBounce = 18,
    WallMeshFault = 19,
    VolleyFault = 20,
    FourHits = 21,
    DoubleContact = 22,
    ServiceBoxFault = 23,
    Strikeout = 24,
    PenaltyStroke = 25,
    IllegalServeMotion = 26,
    ThirdBounce = 27,
}

/// Outcome returned by every pure `RuleProfile::transition`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuleResult<S> {
    pub state: S,
    pub phase: RulePhase,
    pub winner: Option<u8>,
    pub point_awarded_to: Option<u8>,
    pub fault_triggered: Option<FaultReason>,
    pub state_changed: bool,
}

/// Sport-blind rule profile protocol. `RuleKernel` never inspects concrete sport internals.
pub trait RuleProfile {
    type State: Clone + Debug + Eq;
    type Event: Clone + Debug;

    fn sport_id(&self) -> SportId;
    fn provenance(&self) -> RuleProvenance;
    fn initial_state(&self) -> Self::State;
    fn phase(&self, state: &Self::State) -> RulePhase;
    fn winner(&self, state: &Self::State) -> Option<u8>;
    fn transition(&self, state: &Self::State, event: &Self::Event) -> RuleResult<Self::State>;
    fn state_hash(&self, state: &Self::State) -> u64;
}

/// Sport-blind lifecycle driver enforcing `Terminal` absorption invariants over any `RuleProfile`.
#[derive(Clone, Debug)]
pub struct RuleKernel<P: RuleProfile> {
    pub profile: P,
    pub state: P::State,
}

impl<P: RuleProfile> RuleKernel<P> {
    pub fn new(profile: P) -> Self {
        let state = profile.initial_state();
        Self { profile, state }
    }

    pub fn phase(&self) -> RulePhase {
        self.profile.phase(&self.state)
    }

    pub fn winner(&self) -> Option<u8> {
        self.profile.winner(&self.state)
    }

    pub fn state_hash(&self) -> u64 {
        self.profile.state_hash(&self.state)
    }

    /// Purely step the rule kernel. In `RulePhase::Terminal`, all events are absorbed cleanly.
    pub fn step(&mut self, event: &P::Event) -> RuleResult<P::State> {
        if self.profile.phase(&self.state) == RulePhase::Terminal {
            return RuleResult {
                state: self.state.clone(),
                phase: RulePhase::Terminal,
                winner: self.profile.winner(&self.state),
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            };
        }
        let res = self.profile.transition(&self.state, event);
        self.state = res.state.clone();
        res
    }
}

// ============================================================================
// 1. TENNIS (ITF) RULE PROFILE
// ============================================================================

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct TennisConfig {
    pub best_of_sets: u8,
    pub tiebreak_target: u8,
    pub final_set_tiebreak: bool,
}

impl Default for TennisConfig {
    fn default() -> Self {
        Self {
            best_of_sets: 3,
            tiebreak_target: 7,
            final_set_tiebreak: true,
        }
    }
}

/// Physical classification of an ITF Tennis serve bounce relative to the diagonal service box.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum TennisServeOutcome {
    ValidInBox = 0,
    ServiceLet = 1,
    FaultOutOfBox = 2,
    FaultFoot = 3,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TennisState {
    pub phase: RulePhase,
    pub points: [u8; 2],
    pub games: [u8; 2],
    pub sets: [u8; 2],
    pub server: u8,
    pub serve_faults: u8,
    pub expected_serve_side: CourtSide,
    pub serve_in_play: bool,
    pub serve_let_count: u8,
    pub last_hitting_team: Option<u8>,
    pub bounced_since_hit: bool,
    pub serve_touched_net: bool,
    pub in_tiebreak: bool,
    pub winner: Option<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TennisEvent {
    StartMatch,
    Observation(RacketObservation),
    PointWon { team: u8 },
    /// Physical serve bounce evaluated against the diagonal ITF service box (`6.40m x 4.115m`).
    ServeLanding {
        pos_x: Fixed64,
        pos_z: Fixed64,
        touched_net_cord: bool,
        foot_fault: bool,
    },
    ServeFault,
    ServeLet,
    ContestResult,
}

#[derive(Clone, Debug, Default)]
pub struct TennisRuleProfile {
    pub config: TennisConfig,
}

impl TennisRuleProfile {
    pub fn new(config: TennisConfig) -> Self {
        Self { config }
    }

    /// Format standard ITF point label (`"0"`, `"15"`, `"30"`, `"40"`, `"AD"`).
    pub fn format_point_label(state: &TennisState, team: usize) -> u8 {
        if state.in_tiebreak {
            return state.points[team];
        }
        match state.points[team] {
            0 => 0,
            1 => 15,
            2 => 30,
            3 => 40,
            _ => 45, // Advantage sentinel
        }
    }

    /// Expected ITF diagonal serve court side (`RightEven` = deuce, `LeftOdd` = ad) from point parity.
    #[inline]
    pub const fn expected_serve_side_for_points(points: [u8; 2]) -> CourtSide {
        if (points[0].wrapping_add(points[1])) % 2 == 0 {
            CourtSide::RightEven
        } else {
            CourtSide::LeftOdd
        }
    }

    /// Classify a Tennis serve bounce `(pos_x, pos_z)` against the exact diagonal ITF service box
    /// (`x in [0, 6.40m]`, `z in [0, 4.115m]` with ball-radius line tolerance `0.0335m`; lines are IN).
    pub fn classify_serve_landing(
        server_team: u8,
        serve_side: CourtSide,
        pos_x: Fixed64,
        pos_z: Fixed64,
        touched_net_cord: bool,
        foot_fault: bool,
    ) -> TennisServeOutcome {
        if foot_fault {
            return TennisServeOutcome::FaultFoot;
        }
        let service_line = TENNIS_SERVICE_LINE_X;
        let singles_half_w = TENNIS_SINGLES_HALF_WIDTH_Z;
        let r_tol = TENNIS_BALL_RADIUS;

        let in_box = if (server_team & 1) == 0 {
            // Team 0 serves from -x into +x half.
            let x_ok = pos_x >= Fixed64::ZERO && pos_x <= service_line + r_tol;
            let z_ok = match serve_side {
                // Deuce (Team 0 right = +z) serves diagonally into receiver's deuce box (-z).
                CourtSide::RightEven => pos_z >= -(singles_half_w + r_tol) && pos_z <= r_tol,
                // Ad (Team 0 left = -z) serves diagonally into receiver's ad box (+z).
                CourtSide::LeftOdd => pos_z >= -r_tol && pos_z <= singles_half_w + r_tol,
            };
            x_ok && z_ok
        } else {
            // Team 1 serves from +x into -x half.
            let x_ok = pos_x <= Fixed64::ZERO && pos_x >= -(service_line + r_tol);
            let z_ok = match serve_side {
                // Deuce (Team 1 right = -z) serves diagonally into Team 0's deuce box (+z).
                CourtSide::RightEven => pos_z >= -r_tol && pos_z <= singles_half_w + r_tol,
                // Ad (Team 1 left = +z) serves diagonally into Team 0's ad box (-z).
                CourtSide::LeftOdd => pos_z >= -(singles_half_w + r_tol) && pos_z <= r_tol,
            };
            x_ok && z_ok
        };

        if in_box {
            if touched_net_cord {
                TennisServeOutcome::ServiceLet
            } else {
                TennisServeOutcome::ValidInBox
            }
        } else {
            TennisServeOutcome::FaultOutOfBox
        }
    }

    fn award_point(&self, mut next: TennisState, winner_team: u8) -> RuleResult<TennisState> {
        let w = (winner_team & 1) as usize;
        let l = 1 - w;
        next.serve_faults = 0;
        next.serve_in_play = false;
        next.serve_let_count = 0;
        Self::reset_shot(&mut next);

        if next.in_tiebreak {
            next.points[w] = next.points[w].saturating_add(1);
            let total_tb_pts = next.points[0].saturating_add(next.points[1]);
            // Tiebreak serve switches after point 1, then every 2 points
            if total_tb_pts % 2 == 1 {
                next.server = 1 - next.server;
            }
            let target = self.config.tiebreak_target;
            if next.points[w] >= target && next.points[w].saturating_sub(next.points[l]) >= 2 {
                if total_tb_pts.div_ceil(2) % 2 == 0 {
                    next.server = 1 - next.server;
                }
                next.games[w] = next.games[w].saturating_add(1);
                next.points = [0, 0];
                next.in_tiebreak = false;
                next.expected_serve_side = CourtSide::RightEven;
                return self.award_set_check(next, w);
            }
        } else {
            // Standard 0/15/30/40/Deuce/Ad state machine
            if next.points[w] == 3 && next.points[l] == 4 {
                // Opponent had Advantage -> back to 40-40 (Deuce)
                next.points[l] = 3;
            } else {
                next.points[w] = next.points[w].saturating_add(1);
                if next.points[w] >= 4 && next.points[w].saturating_sub(next.points[l]) >= 2 {
                    next.games[w] = next.games[w].saturating_add(1);
                    next.points = [0, 0];
                    next.server = 1 - next.server;
                    next.expected_serve_side = CourtSide::RightEven;
                    return self.award_set_check(next, w);
                }
            }
        }

        next.expected_serve_side = Self::expected_serve_side_for_points(next.points);

        RuleResult {
            phase: next.phase,
            winner: next.winner,
            point_awarded_to: Some(w as u8),
            fault_triggered: None,
            state_changed: true,
            state: next,
        }
    }

    fn award_set_check(&self, mut next: TennisState, w: usize) -> RuleResult<TennisState> {
        let l = 1 - w;
        let won_by_tiebreak = next.games[w] == 7 && next.games[l] == 6;
        let won_normal = next.games[w] >= 6 && next.games[w].saturating_sub(next.games[l]) >= 2;
        if won_by_tiebreak || won_normal {
            next.sets[w] = next.sets[w].saturating_add(1);
            next.games = [0, 0];
            let sets_needed = (self.config.best_of_sets.max(1) / 2) + 1;
            if next.sets[w] >= sets_needed {
                next.phase = RulePhase::Terminal;
                next.winner = Some(w as u8);
            }
        } else if next.games[0] == 6 && next.games[1] == 6 {
            let is_final_set = (next.sets[0] + next.sets[1] + 1) >= self.config.best_of_sets;
            if !is_final_set || self.config.final_set_tiebreak {
                next.in_tiebreak = true;
            }
        }

        RuleResult {
            phase: next.phase,
            winner: next.winner,
            point_awarded_to: Some(w as u8),
            fault_triggered: None,
            state_changed: true,
            state: next,
        }
    }
}

impl RuleProfile for TennisRuleProfile {
    type State = TennisState;
    type Event = TennisEvent;

    fn sport_id(&self) -> SportId {
        SportId::TennisItf
    }

    fn provenance(&self) -> RuleProvenance {
        RuleProvenance {
            sport: SportId::TennisItf,
            ruleset_id: "itf_tennis_2026",
            authority: "International Tennis Federation",
            edition: "2026 Rules of Tennis",
            effective_from: Some("2026-01-01"),
        }
    }

    fn initial_state(&self) -> Self::State {
        TennisState {
            phase: RulePhase::Idle,
            points: [0, 0],
            games: [0, 0],
            sets: [0, 0],
            server: 0,
            serve_faults: 0,
            expected_serve_side: CourtSide::RightEven,
            serve_in_play: false,
            serve_let_count: 0,
            last_hitting_team: None,
            bounced_since_hit: false,
            serve_touched_net: false,
            in_tiebreak: false,
            winner: None,
        }
    }

    fn phase(&self, state: &Self::State) -> RulePhase {
        state.phase
    }

    fn winner(&self, state: &Self::State) -> Option<u8> {
        state.winner
    }

    fn transition(&self, state: &Self::State, event: &Self::Event) -> RuleResult<Self::State> {
        if state.phase == RulePhase::Terminal {
            return RuleResult {
                state: state.clone(),
                phase: RulePhase::Terminal,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            };
        }

        let mut next = state.clone();
        match event {
            TennisEvent::StartMatch => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                    RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: true,
                        state: next,
                    }
                } else {
                    RuleResult {
                        state: next,
                        phase: state.phase,
                        winner: state.winner,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: false,
                    }
                }
            }
            TennisEvent::Observation(observation) => self.observe(next, *observation),
            TennisEvent::PointWon { team } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                self.award_point(next, *team)
            }
            TennisEvent::ServeLanding {
                pos_x,
                pos_z,
                touched_net_cord,
                foot_fault,
            } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                Self::reset_shot(&mut next);
                match Self::classify_serve_landing(
                    next.server,
                    next.expected_serve_side,
                    *pos_x,
                    *pos_z,
                    *touched_net_cord,
                    *foot_fault,
                ) {
                    TennisServeOutcome::ValidInBox => {
                        next.serve_in_play = true;
                        next.last_hitting_team = Some(next.server);
                        next.bounced_since_hit = true;
                        next.serve_faults = 0;
                        next.serve_let_count = 0;
                        RuleResult {
                            phase: next.phase,
                            winner: None,
                            point_awarded_to: None,
                            fault_triggered: None,
                            state_changed: true,
                            state: next,
                        }
                    }
                    TennisServeOutcome::ServiceLet => {
                        // ITF Rule 22: Service let replays the exact same serve (serve_faults unchanged).
                        next.serve_in_play = false;
                        next.serve_let_count = next.serve_let_count.saturating_add(1);
                        RuleResult {
                            phase: next.phase,
                            winner: None,
                            point_awarded_to: None,
                            fault_triggered: None,
                            state_changed: true,
                            state: next,
                        }
                    }
                    TennisServeOutcome::FaultOutOfBox | TennisServeOutcome::FaultFoot => {
                        next.serve_in_play = false;
                        next.serve_faults = next.serve_faults.saturating_add(1);
                        if next.serve_faults >= 2 {
                            let receiver = 1 - (next.server & 1);
                            let mut res = self.award_point(next, receiver);
                            res.fault_triggered = Some(FaultReason::DoubleFault);
                            res
                        } else {
                            RuleResult {
                                phase: next.phase,
                                winner: None,
                                point_awarded_to: None,
                                fault_triggered: Some(FaultReason::ServeFootOrLineFault),
                                state_changed: true,
                                state: next,
                            }
                        }
                    }
                }
            }
            TennisEvent::ServeFault => {
                Self::reset_shot(&mut next);
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                next.serve_in_play = false;
                next.serve_faults = next.serve_faults.saturating_add(1);
                if next.serve_faults >= 2 {
                    let receiver = 1 - (next.server & 1);
                    let mut res = self.award_point(next, receiver);
                    res.fault_triggered = Some(FaultReason::DoubleFault);
                    res
                } else {
                    RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: Some(FaultReason::ServeFootOrLineFault),
                        state_changed: true,
                        state: next,
                    }
                }
            }
            TennisEvent::ServeLet => {
                Self::reset_shot(&mut next);
                next.serve_in_play = false;
                next.serve_let_count = next.serve_let_count.saturating_add(1);
                RuleResult {
                    state: next,
                    phase: state.phase,
                    winner: state.winner,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                }
            }
            TennisEvent::ContestResult => RuleResult {
                state: next,
                phase: state.phase,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            },
        }
    }

    fn state_hash(&self, state: &Self::State) -> u64 {
        let mut h = Fnv1a64::new();
        h.write_u8(state.phase as u8);
        h.write_u8(state.points[0]);
        h.write_u8(state.points[1]);
        h.write_u8(state.games[0]);
        h.write_u8(state.games[1]);
        h.write_u8(state.sets[0]);
        h.write_u8(state.sets[1]);
        h.write_u8(state.server);
        h.write_u8(state.serve_faults);
        h.write_u8(state.expected_serve_side as u8);
        h.write_u8(state.serve_in_play as u8);
        h.write_u8(state.serve_let_count);
        h.write_u8(state.last_hitting_team.unwrap_or(u8::MAX));
        h.write_u8(state.bounced_since_hit as u8);
        h.write_u8(state.serve_touched_net as u8);
        h.write_u8(state.in_tiebreak as u8);
        h.write_u8(state.winner.unwrap_or(u8::MAX));
        h.finish()
    }
}

// ============================================================================
// 2. PICKLEBALL USAPA 2026 RULE PROFILE (EXPLICIT PLAYER IDENTITY & FULL OFFICIAL RULES)
// ============================================================================

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Hash)]
pub enum PickleballScoringMode {
    #[default]
    SideOut = 0,
    Rally = 1,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct Pickleball2026Config {
    pub scoring_mode: PickleballScoringMode,
    pub doubles: bool,
    pub target_points: u8,
    pub win_by: u8,
    pub best_of_games: u8,
}

impl Default for Pickleball2026Config {
    fn default() -> Self {
        Self {
            scoring_mode: PickleballScoringMode::SideOut,
            doubles: true,
            target_points: 11,
            win_by: 2,
            best_of_games: 3,
        }
    }
}

/// Complete USAPA 2026 Pickleball state with explicit `PlayerId` tracking (closing `RULE-101-01..10`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Pickleball2026State {
    pub phase: RulePhase,
    pub scores: [u8; 2],
    pub games_won: [u8; 2],
    pub serving_team: u8,
    /// `1` or `2` in side-out doubles; always `1` in singles OR rally doubles (`RULE-101-03`).
    pub server_number: u8,
    /// Explicit server identity (`RULE-101-01`) — NEVER derived from `score % 2`.
    pub active_server: PlayerId,
    /// Explicit `[right_even_player, left_odd_player]` per team (`RULE-101-01`).
    pub team_positions: [[PlayerId; 2]; 2],
    /// Designated starting-right-court player per team (for positional court-side validation).
    pub starting_right_player: [PlayerId; 2],
    pub expected_serve_side: CourtSide,
    pub rally_shot_count: u16,
    pub rally_replays: u32,
    pub serve_side: CourtSide,
    pub bounces_since_last_hit: u8,
    pub two_bounce_satisfied: bool,
    pub last_hitter: PlayerId,
    pub last_hitting_team: Option<u8>,
    pub net_crossed_since_hit: bool,
    /// USAPA 2026 §9.B: player who just executed a legal out-of-NVZ volley whose momentum has not
    /// yet come to rest outside the Non-Volley Zone (`PlayerId::NONE` when clear).
    pub nvz_momentum_player: PlayerId,
    pub nvz_momentum_team: Option<u8>,
    nvz_pending_players: u8,
    pending_rally_fault: Option<(u8, FaultReason)>,
    pub winner: Option<u8>,
}

impl Pickleball2026State {
    pub fn has_nvz_momentum(&self, player: PlayerId) -> bool {
        player.0 < 4 && self.nvz_pending_players & (1 << player.0) != 0
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Pickleball2026Event {
    StartMatch,
    Observation(RacketObservation),
    ClaimWrongPlayer(PickleballClaim),
    /// Explicit serve attempt verifying `RULE-101-01` & `RULE-101-02`.
    Serve {
        server: PlayerId,
        side: CourtSide,
    },
    /// Player strike verifying consecutive-hit (`RULE-101-08/09`), two-bounce, & NVZ kitchen volley.
    PlayerHit {
        player: PlayerId,
        team: u8,
        in_nvz: bool,
    },
    BallCrossedNet,
    /// Ball ground bounce verifying own-end return fault (`RULE-101-05`) & double bounce.
    BallBounced {
        pos_x: Fixed64,
        pos_z: Fixed64,
        in_bounds: bool,
    },
    /// Physical net-post collision (`RULE-101-06` & `RULE-101-07`) — strictly collision-evidenced.
    NetPostHit {
        last_hitter: PlayerId,
        team: u8,
    },
    /// Explicit fault by `offending_team` (e.g., ball into net mesh or out-of-bounds).
    Fault {
        offending_team: u8,
        reason: FaultReason,
    },
    /// Wrong-server / wrong-receiver claim (`RULE-101-02`).
    ClaimWrongServer {
        claimed_player: PlayerId,
        actual_side: CourtSide,
    },
    /// USAPA 2026 §9.B: athlete entered/touched the Non-Volley Zone (or NVZ line), including after the ball dies.
    /// Faults ONLY if that player has pending post-volley momentum.
    NvzMomentumEntry {
        player: PlayerId,
        team: u8,
    },
    /// USAPA 2026 §9.B: athlete re-established full balance outside the NVZ, clearing volley momentum.
    NvzMomentumReestablished {
        player: PlayerId,
    },
    RallyLet,
    DeadBall,
    ContestResult,
}

#[derive(Clone, Debug, Default)]
pub struct Pickleball2026RuleProfile {
    pub config: Pickleball2026Config,
    pub edition: PickleballEdition,
    /// Rule 25 allowance, one bit per PlayerId (0–3).
    adaptive_players: u8,
}

impl Pickleball2026RuleProfile {
    pub fn new(config: Pickleball2026Config) -> Self {
        Self::with_edition(config, PickleballEdition::Usapa2026)
    }

    pub fn with_edition(config: Pickleball2026Config, edition: PickleballEdition) -> Self {
        Self { config, edition, adaptive_players: 0 }
    }

    /// Enable the two-bounce allowance for eligible wheelchair or adaptive standing players.
    pub fn with_adaptive_players(mut self, players: &[PlayerId]) -> Self {
        self.adaptive_players = 0;
        for player in players {
            if self.player_team(*player).is_some() && (self.config.doubles || player.0 % 2 == 0) {
                self.adaptive_players |= 1 << player.0;
            }
        }
        self
    }

    fn reset_rally_tracking(next: &mut Pickleball2026State) {
        next.rally_shot_count = 0;
        next.bounces_since_last_hit = 0;
        next.two_bounce_satisfied = false;
        next.last_hitter = PlayerId::NONE;
        next.last_hitting_team = None;
        next.net_crossed_since_hit = false;
        next.nvz_momentum_player = PlayerId::NONE;
        next.nvz_momentum_team = None;
        next.nvz_pending_players = 0;
        next.pending_rally_fault = None;
    }

    fn player_team(&self, p: PlayerId) -> Option<u8> {
        match p.0 {
            0 | 1 => Some(0),
            2 | 3 => Some(1),
            _ => None,
        }
    }

    fn swap_team_positions(state: &mut Pickleball2026State, team: usize) {
        state.team_positions[team].swap(0, 1);
    }

    /// Resolve a rally where `faulting_team` committed a fault (so `1 - faulting_team` won the rally).
    fn resolve_rally_fault(
        &self,
        mut next: Pickleball2026State,
        faulting_team: u8,
        reason: FaultReason,
    ) -> RuleResult<Pickleball2026State> {
        if next.nvz_pending_players != 0
            && !matches!(reason, FaultReason::NvzMomentumFault | FaultReason::WrongServerOrReceiver)
        {
            if next.pending_rally_fault.is_some() {
                return racket::unchanged(next);
            }
            next.pending_rally_fault = Some((faulting_team, reason));
            return RuleResult {
                phase: next.phase,
                winner: next.winner,
                state: next,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: true,
            };
        }
        let fault_t = (faulting_team & 1) as usize;
        let rally_winner = 1 - fault_t;
        let serving_t = (next.serving_team & 1) as usize;
        let mut point_awarded_to = None;

        match self.config.scoring_mode {
            PickleballScoringMode::SideOut => {
                if rally_winner == serving_t {
                    next.scores[serving_t] = next.scores[serving_t].saturating_add(1);
                    point_awarded_to = Some(serving_t as u8);
                    if self.config.doubles {
                        Self::swap_team_positions(&mut next, serving_t);
                        next.expected_serve_side = if next.expected_serve_side == CourtSide::RightEven {
                            CourtSide::LeftOdd
                        } else {
                            CourtSide::RightEven
                        };
                    }
                } else if self.config.doubles && next.server_number == 1 {
                    // Advance from server 1 to partner (server 2)
                    next.server_number = 2;
                    let partner_side_idx = if next.expected_serve_side == CourtSide::RightEven {
                        1
                    } else {
                        0
                    };
                    next.expected_serve_side = if next.expected_serve_side == CourtSide::RightEven {
                        CourtSide::LeftOdd
                    } else {
                        CourtSide::RightEven
                    };
                    next.active_server = next.team_positions[serving_t][partner_side_idx];
                } else {
                    // Side-out to receiving team
                    let new_serving = 1 - serving_t;
                    next.serving_team = new_serving as u8;
                    next.server_number = 1;
                    next.expected_serve_side = CourtSide::RightEven;
                    next.active_server = next.team_positions[new_serving][0];
                }
            }
            PickleballScoringMode::Rally => {
                // USAPA 2026 Rally Scoring: every rally awards a point; single-server entitlement (`RULE-101-03`).
                next.scores[rally_winner] = next.scores[rally_winner].saturating_add(1);
                point_awarded_to = Some(rally_winner as u8);
                next.server_number = 1;
                if rally_winner == serving_t {
                    if self.config.doubles {
                        Self::swap_team_positions(&mut next, serving_t);
                        next.expected_serve_side = if next.expected_serve_side == CourtSide::RightEven {
                            CourtSide::LeftOdd
                        } else {
                            CourtSide::RightEven
                        };
                    }
                } else {
                    // Side-out on rally win by receiver: new serving team serves from right-even (or parity court)
                    next.serving_team = rally_winner as u8;
                    next.expected_serve_side = CourtSide::RightEven;
                    next.active_server = next.team_positions[rally_winner][0];
                }
            }
        }

        if !self.config.doubles {
            next.expected_serve_side = if next.scores[next.serving_team as usize] % 2 == 0 {
                CourtSide::RightEven
            } else {
                CourtSide::LeftOdd
            };
        }
        Self::reset_rally_tracking(&mut next);

        // Check game & bestOf match completion (`RULE-101-04`)
        let target = self.config.target_points.max(1);
        let win_by = self.config.win_by.max(1);
        if let Some(awarded) = point_awarded_to {
            let w = awarded as usize;
            let l = 1 - w;
            if next.scores[w] >= target && next.scores[w].saturating_sub(next.scores[l]) >= win_by {
                next.games_won[w] = next.games_won[w].saturating_add(1);
                let games_needed = (self.config.best_of_games.max(1) / 2) + 1;
                if next.games_won[w] >= games_needed {
                    next.phase = RulePhase::Terminal;
                    next.winner = Some(w as u8);
                } else {
                    // Start next game in match
                    next.scores = [0, 0];
                    next.serving_team = 1 - (w as u8);
                    next.server_number = if self.config.doubles
                        && self.config.scoring_mode == PickleballScoringMode::SideOut
                    {
                        2
                    } else {
                        1
                    };
                    next.expected_serve_side = CourtSide::RightEven;
                    next.team_positions = [[PlayerId(0), PlayerId(1)], [PlayerId(2), PlayerId(3)]];
                    next.active_server = next.team_positions[next.serving_team as usize][0];
                }
            }
        }

        RuleResult {
            phase: next.phase,
            winner: next.winner,
            point_awarded_to,
            fault_triggered: if reason == FaultReason::None {
                None
            } else {
                Some(reason)
            },
            state_changed: true,
            state: next,
        }
    }
}

impl RuleProfile for Pickleball2026RuleProfile {
    type State = Pickleball2026State;
    type Event = Pickleball2026Event;

    fn sport_id(&self) -> SportId {
        SportId::PickleballUsapa2026
    }

    fn provenance(&self) -> RuleProvenance {
        RuleProvenance {
            sport: SportId::PickleballUsapa2026,
            ruleset_id: self.edition.ruleset_id(),
            authority: "USA Pickleball",
            edition: self.edition.title(),
            effective_from: Some(self.edition.effective_from()),
        }
    }

    fn initial_state(&self) -> Self::State {
        let initial_server_num =
            if self.config.doubles && self.config.scoring_mode == PickleballScoringMode::SideOut {
                2
            } else {
                1
            };
        Pickleball2026State {
            phase: RulePhase::Idle,
            scores: [0, 0],
            games_won: [0, 0],
            serving_team: 0,
            server_number: initial_server_num,
            active_server: PlayerId(0),
            team_positions: [[PlayerId(0), PlayerId(1)], [PlayerId(2), PlayerId(3)]],
            starting_right_player: [PlayerId(0), PlayerId(2)],
            expected_serve_side: CourtSide::RightEven,
            rally_shot_count: 0,
            rally_replays: 0,
            serve_side: CourtSide::RightEven,
            bounces_since_last_hit: 0,
            two_bounce_satisfied: false,
            last_hitter: PlayerId::NONE,
            last_hitting_team: None,
            net_crossed_since_hit: false,
            nvz_momentum_player: PlayerId::NONE,
            nvz_momentum_team: None,
            nvz_pending_players: 0,
            pending_rally_fault: None,
            winner: None,
        }
    }

    fn phase(&self, state: &Self::State) -> RulePhase {
        state.phase
    }

    fn winner(&self, state: &Self::State) -> Option<u8> {
        state.winner
    }

    fn transition(&self, state: &Self::State, event: &Self::Event) -> RuleResult<Self::State> {
        // RULE-101-10: Terminal state absorbs all further events cleanly
        if state.phase == RulePhase::Terminal {
            return RuleResult {
                state: state.clone(),
                phase: RulePhase::Terminal,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            };
        }

        let mut next = state.clone();
        if next.pending_rally_fault.is_some()
            && matches!(event, Pickleball2026Event::Serve { .. }
                | Pickleball2026Event::PlayerHit { .. } | Pickleball2026Event::BallBounced { .. })
        {
            return racket::unchanged(next);
        }
        match event {
            Pickleball2026Event::StartMatch => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                    RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: true,
                        state: next,
                    }
                } else {
                    RuleResult {
                        state: next,
                        phase: state.phase,
                        winner: state.winner,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: false,
                    }
                }
            }
            Pickleball2026Event::Observation(observation) => self.observe(next, *observation),
            Pickleball2026Event::ClaimWrongPlayer(claim) => self.resolve_claim(next, *claim),
            Pickleball2026Event::Serve { server, side } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                // RULE-101-01 & RULE-101-02: Validate explicit server identity & court side
                if self.player_team(*server) != Some(next.serving_team)
                    || (self.edition == PickleballEdition::Usapa2026
                        && (*server != next.active_server || *side != next.expected_serve_side))
                {
                    let serving_team = next.serving_team;
                    return self.resolve_rally_fault(
                        next,
                        serving_team,
                        FaultReason::WrongServerOrReceiver,
                    );
                }
                next.rally_shot_count = 0;
                next.bounces_since_last_hit = 0;
                next.two_bounce_satisfied = false;
                next.serve_side = *side;
                next.last_hitter = *server;
                next.last_hitting_team = Some(next.serving_team);
                next.net_crossed_since_hit = false;
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            Pickleball2026Event::PlayerHit {
                player,
                team,
                in_nvz,
            } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let t = *team & 1;
                if self.player_team(*player) != Some(t) {
                    return racket::unchanged(next);
                }

                // RULE-101-08 & RULE-101-09: Consecutive hit by same player OR partner is a fault!
                if next.last_hitting_team == Some(t) {
                    return self.resolve_rally_fault(next, t, FaultReason::ConsecutiveTeamHit);
                }

                // First stroke if serve wasn't explicitly called
                if next.last_hitting_team.is_none() {
                    if self.edition == PickleballEdition::Usapa2026 && *player != next.active_server {
                        let serving_team = next.serving_team;
                        return self.resolve_rally_fault(
                            next,
                            serving_team,
                            FaultReason::WrongServerOrReceiver,
                        );
                    }
                    next.rally_shot_count = 0;
                    next.serve_side = next.expected_serve_side;
                } else {
                    // Must obey two-bounce rule on return of serve (shot 1) and 3rd shot (shot 2)
                    let is_volley = next.bounces_since_last_hit == 0;
                    if next.bounces_since_last_hit == 2 && self.adaptive_players & (1 << player.0) == 0 {
                        return self.resolve_rally_fault(next, t, FaultReason::DoubleBounce);
                    }
                    if !next.two_bounce_satisfied && is_volley {
                        return self.resolve_rally_fault(next, t, FaultReason::TwoBounceViolation);
                    }
                    // NVZ ("Kitchen") volley fault after two-bounce rule is satisfied
                    if *in_nvz && is_volley {
                        return self.resolve_rally_fault(next, t, FaultReason::NvzVolley);
                    }
                    // USAPA 2026 §9.B: legal out-of-NVZ volley arms momentum carry-in tracking!
                    if is_volley {
                        next.nvz_pending_players |= 1 << player.0;
                        next.nvz_momentum_player = *player;
                        next.nvz_momentum_team = Some(t);
                    }
                    next.rally_shot_count = next.rally_shot_count.saturating_add(1);
                    if next.rally_shot_count >= 2 {
                        next.two_bounce_satisfied = true;
                    }
                }

                next.last_hitter = *player;
                next.last_hitting_team = Some(t);
                next.bounces_since_last_hit = 0;
                next.net_crossed_since_hit = false;
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            Pickleball2026Event::BallCrossedNet => {
                next.net_crossed_since_hit = true;
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            Pickleball2026Event::BallBounced {
                pos_x,
                pos_z,
                in_bounds,
            } => {
                let Some(hitter_team) = next.last_hitting_team else {
                    return unchanged(next);
                };
                let first_bounce = next.bounces_since_last_hit == 0;
                if first_bounce && next.rally_shot_count == 0 {
                    if !Self::serve_lands_in_box(hitter_team, next.serve_side, *pos_x, *pos_z) {
                        return self.resolve_rally_fault(next, hitter_team, FaultReason::ServiceBoxFault);
                    }
                } else if first_bounce && !*in_bounds {
                    return self.resolve_rally_fault(next, hitter_team, FaultReason::OutOfBounds);
                }
                let receiver_team = 1 - hitter_team;

                // RULE-101-05: Ball bouncing on hitter's OWN end (e.g. own-end first return) faults immediately!
                // Team 0 stands on x < 0; Team 1 stands on x > 0.
                let bounced_on_team0_side = *pos_x < Fixed64::ZERO;
                let bounced_on_hitter_side =
                    (hitter_team == 0 && bounced_on_team0_side) || (hitter_team == 1 && !bounced_on_team0_side);

                if first_bounce && bounced_on_hitter_side {
                    return self.resolve_rally_fault(next, hitter_team, FaultReason::OwnEndBounce);
                }

                next.bounces_since_last_hit = next.bounces_since_last_hit.saturating_add(1);
                let receiver_can_take_two = self.adaptive_players & (0b11 << (2 * receiver_team)) != 0;
                let fault = match next.bounces_since_last_hit {
                    2 if !receiver_can_take_two => Some(FaultReason::DoubleBounce),
                    3 => Some(FaultReason::ThirdBounce),
                    _ => None,
                };
                if let Some(reason) = fault {
                    return self.resolve_rally_fault(next, receiver_team, reason);
                }

                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            Pickleball2026Event::NetPostHit { last_hitter, team } => {
                // RULE-101-06 & RULE-101-07: Explicit collision-evidenced net-post fault attribution
                let offending = self.player_team(*last_hitter).unwrap_or(*team & 1);
                self.resolve_rally_fault(next, offending, FaultReason::NetPost)
            }
            Pickleball2026Event::Fault {
                offending_team,
                reason,
            } => self.resolve_rally_fault(next, *offending_team, *reason),
            Pickleball2026Event::ClaimWrongServer {
                claimed_player,
                actual_side,
            } => {
                self.resolve_claim(next, PickleballClaim {
                    claiming_team: 1 - state.serving_team,
                    role: PickleballRole::Server,
                    observed_player: *claimed_player,
                    observed_side: *actual_side,
                    late: false,
                })
            }
            Pickleball2026Event::NvzMomentumEntry { player, team } => {
                // USAPA 2026 §9.B / §9.C: momentum carrying the volleyer into the NVZ faults immediately.
                if self.player_team(*player) == Some(*team) && next.has_nvz_momentum(*player) {
                    self.resolve_rally_fault(next, *team, FaultReason::NvzMomentumFault)
                } else {
                    RuleResult {
                        state: next,
                        phase: state.phase,
                        winner: state.winner,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: false,
                    }
                }
            }
            Pickleball2026Event::NvzMomentumReestablished { player } => {
                if next.has_nvz_momentum(*player) {
                    next.nvz_pending_players &= !(1 << player.0);
                    if next.nvz_momentum_player == *player {
                        next.nvz_momentum_player = if next.nvz_pending_players == 0 {
                            PlayerId::NONE
                        } else {
                            PlayerId(next.nvz_pending_players.trailing_zeros() as u8)
                        };
                        next.nvz_momentum_team = self.player_team(next.nvz_momentum_player);
                    }
                    if next.nvz_pending_players == 0 {
                        if let Some((team, fault)) = next.pending_rally_fault.take() {
                            return self.resolve_rally_fault(next, team, fault);
                        }
                    }
                    RuleResult {
                        state: next,
                        phase: state.phase,
                        winner: state.winner,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: true,
                    }
                } else {
                    RuleResult {
                        state: next,
                        phase: state.phase,
                        winner: state.winner,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: false,
                    }
                }
            }
            Pickleball2026Event::RallyLet | Pickleball2026Event::DeadBall => {
                Self::reset_rally_tracking(&mut next);
                RuleResult {
                    phase: next.phase,
                    winner: next.winner,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            Pickleball2026Event::ContestResult => RuleResult {
                state: next,
                phase: state.phase,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            },
        }
    }

    fn state_hash(&self, state: &Self::State) -> u64 {
        let mut h = Fnv1a64::new();
        h.write_u8(state.phase as u8);
        h.write_u8(state.scores[0]);
        h.write_u8(state.scores[1]);
        h.write_u8(state.games_won[0]);
        h.write_u8(state.games_won[1]);
        h.write_u8(state.serving_team);
        h.write_u8(state.server_number);
        h.write_u8(state.active_server.0);
        h.write_u8(state.team_positions[0][0].0);
        h.write_u8(state.team_positions[0][1].0);
        h.write_u8(state.team_positions[1][0].0);
        h.write_u8(state.team_positions[1][1].0);
        h.write_u8(state.expected_serve_side as u8);
        h.write_u8(self.edition as u8);
        if self.adaptive_players != 0 {
            h.write_u8(self.adaptive_players);
        }
        h.write_u16(state.rally_shot_count);
        h.write_u64(u64::from(state.rally_replays));
        h.write_u8(state.serve_side as u8);
        h.write_u8(state.nvz_pending_players);
        let (team, reason) = state.pending_rally_fault.unwrap_or((u8::MAX, FaultReason::None));
        h.write_u8(team);
        h.write_u8(reason as u8);
        h.write_u8(state.nvz_momentum_player.0);
        h.write_u8(state.nvz_momentum_team.unwrap_or(u8::MAX));
        h.write_u8(state.bounces_since_last_hit);
        h.write_u8(state.two_bounce_satisfied as u8);
        h.write_u8(state.last_hitter.0);
        h.write_u8(state.last_hitting_team.unwrap_or(u8::MAX));
        h.write_u8(state.net_crossed_since_hit as u8);
        h.write_u8(state.winner.unwrap_or(u8::MAX));
        h.finish()
    }
}

// ============================================================================
// 3. SOCCER (FIFA) RULE PROFILE
// ============================================================================

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct SoccerConfig {
    pub half_duration_ms: u32,
}

impl Default for SoccerConfig {
    fn default() -> Self {
        Self {
            half_duration_ms: 45 * 60 * 1000,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SoccerState {
    pub phase: RulePhase,
    pub scores: [u8; 2],
    pub half: u8,
    pub clock_ms: u32,
    pub possession_team: u8,
    pub winner: Option<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SoccerEvent {
    StartMatch,
    GoalScored { scoring_team: u8 },
    Offside { offending_team: u8 },
    OutOfPlay { restart_team: u8 },
    TickClock { dt_ms: u32 },
    ContestResult,
}

#[derive(Clone, Debug, Default)]
pub struct SoccerRuleProfile {
    pub config: SoccerConfig,
}

impl SoccerRuleProfile {
    pub fn new(config: SoccerConfig) -> Self {
        Self { config }
    }
}

impl RuleProfile for SoccerRuleProfile {
    type State = SoccerState;
    type Event = SoccerEvent;

    fn sport_id(&self) -> SportId {
        SportId::SoccerFifa
    }

    fn provenance(&self) -> RuleProvenance {
        RuleProvenance {
            sport: SportId::SoccerFifa,
            ruleset_id: "fifa_laws_2026",
            authority: "IFAB / FIFA",
            edition: "Laws of the Game 2026",
            effective_from: None,
        }
    }

    fn initial_state(&self) -> Self::State {
        SoccerState {
            phase: RulePhase::Idle,
            scores: [0, 0],
            half: 1,
            clock_ms: 0,
            possession_team: 0,
            winner: None,
        }
    }

    fn phase(&self, state: &Self::State) -> RulePhase {
        state.phase
    }

    fn winner(&self, state: &Self::State) -> Option<u8> {
        state.winner
    }

    fn transition(&self, state: &Self::State, event: &Self::Event) -> RuleResult<Self::State> {
        if state.phase == RulePhase::Terminal {
            return RuleResult {
                state: state.clone(),
                phase: RulePhase::Terminal,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            };
        }

        let mut next = state.clone();
        match event {
            SoccerEvent::StartMatch => {
                next.phase = RulePhase::Live;
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            SoccerEvent::GoalScored { scoring_team } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let t = (*scoring_team & 1) as usize;
                next.scores[t] = next.scores[t].saturating_add(1);
                next.possession_team = 1 - (t as u8);
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: Some(t as u8),
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            SoccerEvent::Offside { offending_team } => {
                next.possession_team = 1 - (*offending_team & 1);
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: Some(FaultReason::Offside),
                    state_changed: true,
                    state: next,
                }
            }
            SoccerEvent::OutOfPlay { restart_team } => {
                next.possession_team = *restart_team & 1;
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: Some(FaultReason::OutOfBounds),
                    state_changed: true,
                    state: next,
                }
            }
            SoccerEvent::TickClock { dt_ms } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                next.clock_ms = next.clock_ms.saturating_add(*dt_ms);
                let half_ms = self.config.half_duration_ms.max(1);
                if next.half == 1 && next.clock_ms >= half_ms {
                    next.half = 2;
                    next.possession_team = 1;
                }
                let full_time = half_ms.saturating_mul(2);
                if next.clock_ms >= full_time {
                    next.clock_ms = full_time;
                    next.phase = RulePhase::Terminal;
                    next.winner = if next.scores[0] > next.scores[1] {
                        Some(0)
                    } else if next.scores[1] > next.scores[0] {
                        Some(1)
                    } else {
                        None
                    };
                }
                RuleResult {
                    phase: next.phase,
                    winner: next.winner,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            SoccerEvent::ContestResult => RuleResult {
                state: next,
                phase: state.phase,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            },
        }
    }

    fn state_hash(&self, state: &Self::State) -> u64 {
        let mut h = Fnv1a64::new();
        h.write_u8(state.phase as u8);
        h.write_u8(state.scores[0]);
        h.write_u8(state.scores[1]);
        h.write_u8(state.half);
        h.write_u32(state.clock_ms);
        h.write_u8(state.possession_team);
        h.write_u8(state.winner.unwrap_or(u8::MAX));
        h.finish()
    }
}

// ============================================================================
// 4. AMERICAN FOOTBALL (NFL) RULE PROFILE
// ============================================================================

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct FootballConfig {
    pub quarter_duration_ms: u32,
}

impl Default for FootballConfig {
    fn default() -> Self {
        Self {
            quarter_duration_ms: 15 * 60 * 1000,
        }
    }
}

/// NFL 4-down & 10-yard line-to-gain state (`los_tenths_yd in [-500..=500]`, 0 = 50-yard line).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FootballState {
    pub phase: RulePhase,
    pub scores: [u16; 2],
    pub possession: u8,
    pub down: u8,
    /// Line of scrimmage in tenths of a yard (`-500` = Team 0 own goal line, `+500` = Team 0 opponent goal line).
    pub los_tenths_yd: i32,
    pub line_to_gain_tenths_yd: i32,
    pub awaiting_pat: bool,
    pub quarter: u8,
    pub quarter_clock_ms: u32,
    pub winner: Option<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FootballEvent {
    StartGame,
    PlayEnd {
        yards_gained_x10: i32,
        turnover_fumble_or_int: bool,
    },
    IncompletePass,
    FieldGoalAttempt {
        made: bool,
    },
    PatAttempt {
        points: u8,
        made: bool,
    },
    Touchback,
    TickClock {
        dt_ms: u32,
    },
    ContestResult,
}

#[derive(Clone, Debug, Default)]
pub struct FootballRuleProfile {
    pub config: FootballConfig,
}

impl FootballRuleProfile {
    pub fn new(config: FootballConfig) -> Self {
        Self { config }
    }

    fn dir(team: u8) -> i32 {
        if (team & 1) == 0 {
            1
        } else {
            -1
        }
    }

    fn compute_line_to_gain(possession: u8, los: i32) -> i32 {
        let d = Self::dir(possession);
        (los + d * 100).clamp(-500, 500)
    }

    /// Convert a signed SI meter delta `(to_x - from_x)` along `possession`'s attacking direction
    /// into exact NFL tenths of a yard (`1 yd = 0.9144 m`).
    pub fn yards_tenths_from_x_delta(possession: u8, from_x: Fixed64, to_x: Fixed64) -> i32 {
        let d = Fixed64::from_int(Self::dir(possession) as i64);
        let meters_gained = (to_x - from_x) * d;
        // 10 tenths-of-yard / 0.9144 m = 10.936132983377078 tenths-of-yard per meter.
        let tenths = meters_gained * Fixed64::from_f64(10.936_132_983_377_078);
        let half = Fixed64::HALF;
        let rounded = if tenths >= Fixed64::ZERO {
            (tenths + half).floor_int()
        } else {
            -(((-tenths) + half).floor_int())
        };
        rounded.clamp(-1200, 1200) as i32
    }

    fn kickoff_reset(next: &mut FootballState, receiving_team: u8) {
        let rec = receiving_team & 1;
        next.possession = rec;
        next.down = 1;
        next.awaiting_pat = false;
        // Touchback at own 25-yard line (-250 for Team 0, +250 for Team 1)
        next.los_tenths_yd = -Self::dir(rec) * 250;
        next.line_to_gain_tenths_yd = Self::compute_line_to_gain(rec, next.los_tenths_yd);
    }
}

impl RuleProfile for FootballRuleProfile {
    type State = FootballState;
    type Event = FootballEvent;

    fn sport_id(&self) -> SportId {
        SportId::FootballNfl
    }

    fn provenance(&self) -> RuleProvenance {
        RuleProvenance {
            sport: SportId::FootballNfl,
            ruleset_id: "nfl_2026",
            authority: "National Football League",
            edition: "2026 Official Playing Rules",
            effective_from: None,
        }
    }

    fn initial_state(&self) -> Self::State {
        let mut s = FootballState {
            phase: RulePhase::Idle,
            scores: [0, 0],
            possession: 0,
            down: 1,
            los_tenths_yd: -250,
            line_to_gain_tenths_yd: -150,
            awaiting_pat: false,
            quarter: 1,
            quarter_clock_ms: self.config.quarter_duration_ms,
            winner: None,
        };
        Self::kickoff_reset(&mut s, 0);
        s
    }

    fn phase(&self, state: &Self::State) -> RulePhase {
        state.phase
    }

    fn winner(&self, state: &Self::State) -> Option<u8> {
        state.winner
    }

    fn transition(&self, state: &Self::State, event: &Self::Event) -> RuleResult<Self::State> {
        if state.phase == RulePhase::Terminal {
            return RuleResult {
                state: state.clone(),
                phase: RulePhase::Terminal,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            };
        }

        let mut next = state.clone();
        match event {
            FootballEvent::StartGame => {
                next.phase = RulePhase::Live;
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            FootballEvent::PlayEnd {
                yards_gained_x10,
                turnover_fumble_or_int,
            } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let off = (next.possession & 1) as usize;
                let def = 1 - off;
                let d = Self::dir(next.possession);
                let new_los = next.los_tenths_yd.saturating_add(d * *yards_gained_x10);

                // Check Touchdown (offense crosses opponent goal line)
                if (d == 1 && new_los >= 500) || (d == -1 && new_los <= -500) {
                    next.scores[off] = next.scores[off].saturating_add(6);
                    next.los_tenths_yd = d * 480;
                    next.awaiting_pat = true;
                    return RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: Some(off as u8),
                        fault_triggered: None,
                        state_changed: true,
                        state: next,
                    };
                }

                // Check Safety (offense downed in own end zone)
                if (d == 1 && new_los <= -500) || (d == -1 && new_los >= 500) {
                    next.scores[def] = next.scores[def].saturating_add(2);
                    Self::kickoff_reset(&mut next, def as u8);
                    return RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: Some(def as u8),
                        fault_triggered: None,
                        state_changed: true,
                        state: next,
                    };
                }

                next.los_tenths_yd = new_los;

                if *turnover_fumble_or_int {
                    next.possession = def as u8;
                    next.down = 1;
                    next.line_to_gain_tenths_yd = Self::compute_line_to_gain(next.possession, new_los);
                    return RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: true,
                        state: next,
                    };
                }

                // Check First Down reached
                let first_down = if d == 1 {
                    new_los >= next.line_to_gain_tenths_yd
                } else {
                    new_los <= next.line_to_gain_tenths_yd
                };

                if first_down {
                    next.down = 1;
                    next.line_to_gain_tenths_yd = Self::compute_line_to_gain(next.possession, new_los);
                    RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: true,
                        state: next,
                    }
                } else if next.down < 4 {
                    next.down += 1;
                    RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: true,
                        state: next,
                    }
                } else {
                    // 4th down failed -> Turnover on downs!
                    next.possession = def as u8;
                    next.down = 1;
                    next.line_to_gain_tenths_yd = Self::compute_line_to_gain(next.possession, new_los);
                    RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: Some(FaultReason::TurnoverOnDowns),
                        state_changed: true,
                        state: next,
                    }
                }
            }
            FootballEvent::IncompletePass => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let def = 1 - ((next.possession & 1) as usize);
                if next.down < 4 {
                    next.down += 1;
                    RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: Some(FaultReason::IncompletePass),
                        state_changed: true,
                        state: next,
                    }
                } else {
                    next.possession = def as u8;
                    next.down = 1;
                    next.line_to_gain_tenths_yd =
                        Self::compute_line_to_gain(next.possession, next.los_tenths_yd);
                    RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: Some(FaultReason::TurnoverOnDowns),
                        state_changed: true,
                        state: next,
                    }
                }
            }
            FootballEvent::FieldGoalAttempt { made } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let off = (next.possession & 1) as usize;
                let def = 1 - off;
                if *made {
                    next.scores[off] = next.scores[off].saturating_add(3);
                    Self::kickoff_reset(&mut next, def as u8);
                    RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: Some(off as u8),
                        fault_triggered: None,
                        state_changed: true,
                        state: next,
                    }
                } else {
                    next.possession = def as u8;
                    next.down = 1;
                    next.line_to_gain_tenths_yd =
                        Self::compute_line_to_gain(next.possession, next.los_tenths_yd);
                    RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: Some(FaultReason::TurnoverOnDowns),
                        state_changed: true,
                        state: next,
                    }
                }
            }
            FootballEvent::PatAttempt { points, made } => {
                let off = (next.possession & 1) as usize;
                let def = 1 - off;
                let pts = if *made { (*points).min(2) as u16 } else { 0 };
                if pts > 0 {
                    next.scores[off] = next.scores[off].saturating_add(pts);
                }
                Self::kickoff_reset(&mut next, def as u8);
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: if pts > 0 { Some(off as u8) } else { None },
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            FootballEvent::Touchback => {
                let pos = next.possession;
                Self::kickoff_reset(&mut next, pos);
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            FootballEvent::TickClock { dt_ms } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                if next.quarter_clock_ms > *dt_ms {
                    next.quarter_clock_ms -= *dt_ms;
                } else if next.quarter < 4 {
                    next.quarter += 1;
                    next.quarter_clock_ms = self.config.quarter_duration_ms;
                } else {
                    next.quarter_clock_ms = 0;
                    if next.scores[0] != next.scores[1] {
                        next.phase = RulePhase::Terminal;
                        next.winner = Some(if next.scores[0] > next.scores[1] { 0 } else { 1 });
                    } else {
                        // Enter overtime period
                        next.quarter = next.quarter.saturating_add(1);
                        next.quarter_clock_ms = self.config.quarter_duration_ms;
                    }
                }
                RuleResult {
                    phase: next.phase,
                    winner: next.winner,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            FootballEvent::ContestResult => RuleResult {
                state: next,
                phase: state.phase,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            },
        }
    }

    fn state_hash(&self, state: &Self::State) -> u64 {
        let mut h = Fnv1a64::new();
        h.write_u8(state.phase as u8);
        h.write_u16(state.scores[0]);
        h.write_u16(state.scores[1]);
        h.write_u8(state.possession);
        h.write_u8(state.down);
        h.write_i32(state.los_tenths_yd);
        h.write_i32(state.line_to_gain_tenths_yd);
        h.write_u8(state.awaiting_pat as u8);
        h.write_u8(state.quarter);
        h.write_u32(state.quarter_clock_ms);
        h.write_u8(state.winner.unwrap_or(u8::MAX));
        h.finish()
    }
}

// ============================================================================
// 5. BASKETBALL (NBA / FIBA) RULE PROFILE
// ============================================================================

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct BasketballConfig {
    pub quarter_duration_ms: u32,
    pub shot_clock_ms: u32,
}

impl Default for BasketballConfig {
    fn default() -> Self {
        Self {
            quarter_duration_ms: 12 * 60 * 1000,
            shot_clock_ms: 24_000,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BasketballState {
    pub phase: RulePhase,
    pub scores: [u16; 2],
    pub possession: u8,
    pub shot_clock_ms: u32,
    pub quarter: u8,
    pub quarter_clock_ms: u32,
    pub winner: Option<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BasketballEvent {
    StartGame,
    BasketScored { scoring_team: u8, points: u8 },
    OffensiveRebound,
    DefensiveRebound,
    IllegalScreen,
    Turnover,
    TickClock { dt_ms: u32 },
    ContestResult,
}

#[derive(Clone, Debug, Default)]
pub struct BasketballRuleProfile {
    pub config: BasketballConfig,
}

impl BasketballRuleProfile {
    pub fn new(config: BasketballConfig) -> Self {
        Self { config }
    }
}

impl RuleProfile for BasketballRuleProfile {
    type State = BasketballState;
    type Event = BasketballEvent;

    fn sport_id(&self) -> SportId {
        SportId::BasketballNbaFiba
    }

    fn provenance(&self) -> RuleProvenance {
        RuleProvenance {
            sport: SportId::BasketballNbaFiba,
            ruleset_id: "nba_fiba_2026",
            authority: "NBA / FIBA",
            edition: "2026 Official Basketball Rules",
            effective_from: None,
        }
    }

    fn initial_state(&self) -> Self::State {
        BasketballState {
            phase: RulePhase::Idle,
            scores: [0, 0],
            possession: 0,
            shot_clock_ms: self.config.shot_clock_ms,
            quarter: 1,
            quarter_clock_ms: self.config.quarter_duration_ms,
            winner: None,
        }
    }

    fn phase(&self, state: &Self::State) -> RulePhase {
        state.phase
    }

    fn winner(&self, state: &Self::State) -> Option<u8> {
        state.winner
    }

    fn transition(&self, state: &Self::State, event: &Self::Event) -> RuleResult<Self::State> {
        if state.phase == RulePhase::Terminal {
            return RuleResult {
                state: state.clone(),
                phase: RulePhase::Terminal,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            };
        }

        let mut next = state.clone();
        match event {
            BasketballEvent::StartGame => {
                next.phase = RulePhase::Live;
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            BasketballEvent::BasketScored {
                scoring_team,
                points,
            } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let t = (*scoring_team & 1) as usize;
                let pts = (*points).clamp(1, 3) as u16;
                next.scores[t] = next.scores[t].saturating_add(pts);
                next.possession = 1 - (t as u8);
                next.shot_clock_ms = self.config.shot_clock_ms;
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: Some(t as u8),
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            BasketballEvent::OffensiveRebound => {
                next.shot_clock_ms = next.shot_clock_ms.max(14_000).min(self.config.shot_clock_ms);
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            BasketballEvent::DefensiveRebound => {
                next.possession = 1 - (next.possession & 1);
                next.shot_clock_ms = self.config.shot_clock_ms;
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            BasketballEvent::IllegalScreen => {
                next.possession = 1 - (next.possession & 1);
                next.shot_clock_ms = self.config.shot_clock_ms;
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: Some(FaultReason::IllegalScreen),
                    state_changed: true,
                    state: next,
                }
            }
            BasketballEvent::Turnover => {
                next.possession = 1 - (next.possession & 1);
                next.shot_clock_ms = self.config.shot_clock_ms;
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            BasketballEvent::TickClock { dt_ms } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let mut fault = None;
                if next.shot_clock_ms > *dt_ms {
                    next.shot_clock_ms -= *dt_ms;
                } else {
                    // 24-second shot clock violation flips possession and resets clock
                    next.possession = 1 - (next.possession & 1);
                    next.shot_clock_ms = self.config.shot_clock_ms;
                    fault = Some(FaultReason::ShotClockViolation);
                }

                if next.quarter_clock_ms > *dt_ms {
                    next.quarter_clock_ms -= *dt_ms;
                } else if next.quarter < 4 {
                    next.quarter += 1;
                    next.quarter_clock_ms = self.config.quarter_duration_ms;
                    next.shot_clock_ms = self.config.shot_clock_ms;
                } else {
                    next.quarter_clock_ms = 0;
                    if next.scores[0] != next.scores[1] {
                        next.phase = RulePhase::Terminal;
                        next.winner = Some(if next.scores[0] > next.scores[1] { 0 } else { 1 });
                    } else {
                        next.quarter = next.quarter.saturating_add(1);
                        next.quarter_clock_ms = 5 * 60 * 1000;
                        next.shot_clock_ms = self.config.shot_clock_ms;
                    }
                }
                RuleResult {
                    phase: next.phase,
                    winner: next.winner,
                    point_awarded_to: None,
                    fault_triggered: fault,
                    state_changed: true,
                    state: next,
                }
            }
            BasketballEvent::ContestResult => RuleResult {
                state: next,
                phase: state.phase,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            },
        }
    }

    fn state_hash(&self, state: &Self::State) -> u64 {
        let mut h = Fnv1a64::new();
        h.write_u8(state.phase as u8);
        h.write_u16(state.scores[0]);
        h.write_u16(state.scores[1]);
        h.write_u8(state.possession);
        h.write_u32(state.shot_clock_ms);
        h.write_u8(state.quarter);
        h.write_u32(state.quarter_clock_ms);
        h.write_u8(state.winner.unwrap_or(u8::MAX));
        h.finish()
    }
}

// ============================================================================
// 6. PADEL (FIP) RULE PROFILE — GLASS WALLS, WIRE MESH & GOLDEN POINT
// ============================================================================

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct PadelConfig {
    pub best_of_sets: u8,
    pub tiebreak_target: u8,
    /// FIP "Punto de Oro" (Golden Point): at 40-40 Deuce, next point wins the game immediately.
    pub golden_point: bool,
}

impl Default for PadelConfig {
    fn default() -> Self {
        Self {
            best_of_sets: 3,
            tiebreak_target: 7,
            golden_point: true,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PadelState {
    pub phase: RulePhase,
    pub points: [u8; 2],
    pub games: [u8; 2],
    pub sets: [u8; 2],
    pub server_team: u8,
    pub serve_faults: u8,
    pub expected_serve_side: CourtSide,
    pub serve_in_play: bool,
    pub serve_let_count: u8,
    pub in_tiebreak: bool,
    pub last_hitting_team: Option<u8>,
    pub bounced_on_receiver_court: bool,
    pub bounces_on_current_side: u8,
    pub hit_glass_since_hit: bool,
    pub hit_mesh_since_hit: bool,
    pub winner: Option<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PadelEvent {
    StartMatch,
    /// FIP Rule 6 underhand serve evaluation: diagonal box + glass OK vs wire-mesh serve fault.
    ServeAttempt {
        in_service_box: bool,
        hit_wire_mesh_after_bounce: bool,
        touched_net_cord: bool,
        waist_or_foot_fault: bool,
    },
    PlayerHit {
        team: u8,
    },
    BallCrossedNet,
    BallBounced {
        on_team_side: u8,
        in_bounds: bool,
    },
    /// FIP Rules 12 & 13: wall contact (`wall_is_glass == true` for tempered glass, `false` for wire mesh).
    WallHit {
        wall_is_glass: bool,
        on_team_side: u8,
    },
    PointWon {
        team: u8,
    },
    Fault {
        offending_team: u8,
        reason: FaultReason,
    },
    ContestResult,
}

#[derive(Clone, Debug, Default)]
pub struct PadelRuleProfile {
    pub config: PadelConfig,
}

impl PadelRuleProfile {
    pub fn new(config: PadelConfig) -> Self {
        Self { config }
    }

    fn reset_rally_tracking(next: &mut PadelState) {
        next.serve_faults = 0;
        next.serve_in_play = false;
        next.serve_let_count = 0;
        next.last_hitting_team = None;
        next.bounced_on_receiver_court = false;
        next.bounces_on_current_side = 0;
        next.hit_glass_since_hit = false;
        next.hit_mesh_since_hit = false;
    }

    fn award_point(
        &self,
        mut next: PadelState,
        winner_team: u8,
        fault: Option<FaultReason>,
    ) -> RuleResult<PadelState> {
        let w = (winner_team & 1) as usize;
        let l = 1 - w;
        Self::reset_rally_tracking(&mut next);

        if next.in_tiebreak {
            next.points[w] = next.points[w].saturating_add(1);
            let total_tb = next.points[0].saturating_add(next.points[1]);
            if total_tb % 2 == 1 {
                next.server_team = 1 - next.server_team;
            }
            let target = self.config.tiebreak_target.max(1);
            if next.points[w] >= target && next.points[w].saturating_sub(next.points[l]) >= 2 {
                next.games[w] = next.games[w].saturating_add(1);
                next.points = [0, 0];
                next.in_tiebreak = false;
                next.expected_serve_side = CourtSide::RightEven;
                return self.award_set_check(next, w, fault);
            }
        } else if self.config.golden_point && next.points[w] == 3 && next.points[l] == 3 {
            // FIP Punto de Oro: single deciding point at 40-40 wins the game immediately!
            next.games[w] = next.games[w].saturating_add(1);
            next.points = [0, 0];
            next.server_team = 1 - next.server_team;
            next.expected_serve_side = CourtSide::RightEven;
            return self.award_set_check(next, w, fault);
        } else if next.points[w] == 3 && next.points[l] == 4 {
            next.points[l] = 3;
        } else {
            next.points[w] = next.points[w].saturating_add(1);
            if next.points[w] >= 4 && next.points[w].saturating_sub(next.points[l]) >= 2 {
                next.games[w] = next.games[w].saturating_add(1);
                next.points = [0, 0];
                next.server_team = 1 - next.server_team;
                next.expected_serve_side = CourtSide::RightEven;
                return self.award_set_check(next, w, fault);
            }
        }

        next.expected_serve_side = TennisRuleProfile::expected_serve_side_for_points(next.points);
        RuleResult {
            phase: next.phase,
            winner: next.winner,
            point_awarded_to: Some(w as u8),
            fault_triggered: fault,
            state_changed: true,
            state: next,
        }
    }

    fn award_set_check(
        &self,
        mut next: PadelState,
        w: usize,
        fault: Option<FaultReason>,
    ) -> RuleResult<PadelState> {
        let l = 1 - w;
        let won_by_tb = next.games[w] == 7 && next.games[l] == 6;
        let won_normal = next.games[w] >= 6 && next.games[w].saturating_sub(next.games[l]) >= 2;
        if won_by_tb || won_normal {
            next.sets[w] = next.sets[w].saturating_add(1);
            next.games = [0, 0];
            let sets_needed = (self.config.best_of_sets.max(1) / 2) + 1;
            if next.sets[w] >= sets_needed {
                next.phase = RulePhase::Terminal;
                next.winner = Some(w as u8);
            }
        } else if next.games[0] == 6 && next.games[1] == 6 {
            next.in_tiebreak = true;
        }

        RuleResult {
            phase: next.phase,
            winner: next.winner,
            point_awarded_to: Some(w as u8),
            fault_triggered: fault,
            state_changed: true,
            state: next,
        }
    }
}

impl RuleProfile for PadelRuleProfile {
    type State = PadelState;
    type Event = PadelEvent;

    fn sport_id(&self) -> SportId {
        SportId::PadelFip
    }

    fn provenance(&self) -> RuleProvenance {
        RuleProvenance {
            sport: SportId::PadelFip,
            ruleset_id: "fip_padel_2026",
            authority: "International Padel Federation (FIP)",
            edition: "2026 Official Rules of Padel",
            effective_from: None,
        }
    }

    fn initial_state(&self) -> Self::State {
        PadelState {
            phase: RulePhase::Idle,
            points: [0, 0],
            games: [0, 0],
            sets: [0, 0],
            server_team: 0,
            serve_faults: 0,
            expected_serve_side: CourtSide::RightEven,
            serve_in_play: false,
            serve_let_count: 0,
            in_tiebreak: false,
            last_hitting_team: None,
            bounced_on_receiver_court: false,
            bounces_on_current_side: 0,
            hit_glass_since_hit: false,
            hit_mesh_since_hit: false,
            winner: None,
        }
    }

    fn phase(&self, state: &Self::State) -> RulePhase {
        state.phase
    }

    fn winner(&self, state: &Self::State) -> Option<u8> {
        state.winner
    }

    fn transition(&self, state: &Self::State, event: &Self::Event) -> RuleResult<Self::State> {
        if state.phase == RulePhase::Terminal {
            return RuleResult {
                state: state.clone(),
                phase: RulePhase::Terminal,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            };
        }

        let mut next = state.clone();
        match event {
            PadelEvent::StartMatch => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                    RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: true,
                        state: next,
                    }
                } else {
                    RuleResult {
                        state: next,
                        phase: state.phase,
                        winner: state.winner,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: false,
                    }
                }
            }
            PadelEvent::ServeAttempt {
                in_service_box,
                hit_wire_mesh_after_bounce,
                touched_net_cord,
                waist_or_foot_fault,
            } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let fault_reason = if *waist_or_foot_fault || !*in_service_box {
                    Some(FaultReason::ServeFootOrLineFault)
                } else if *hit_wire_mesh_after_bounce {
                    // FIP Rule 6: serve bouncing in box then hitting wire mesh is a FAULT!
                    Some(FaultReason::WallMeshFault)
                } else {
                    None
                };

                if let Some(reason) = fault_reason {
                    next.serve_in_play = false;
                    next.serve_faults = next.serve_faults.saturating_add(1);
                    if next.serve_faults >= 2 {
                        let receiver = 1 - (next.server_team & 1);
                        self.award_point(next, receiver, Some(FaultReason::DoubleFault))
                    } else {
                        RuleResult {
                            phase: next.phase,
                            winner: None,
                            point_awarded_to: None,
                            fault_triggered: Some(reason),
                            state_changed: true,
                            state: next,
                        }
                    }
                } else if *touched_net_cord {
                    next.serve_in_play = false;
                    next.serve_let_count = next.serve_let_count.saturating_add(1);
                    RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: true,
                        state: next,
                    }
                } else {
                    next.serve_in_play = true;
                    next.serve_faults = 0;
                    next.serve_let_count = 0;
                    next.last_hitting_team = Some(next.server_team & 1);
                    next.bounced_on_receiver_court = true;
                    next.bounces_on_current_side = 1;
                    next.hit_glass_since_hit = false;
                    next.hit_mesh_since_hit = false;
                    RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: true,
                        state: next,
                    }
                }
            }
            PadelEvent::PlayerHit { team } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let t = *team & 1;
                if next.last_hitting_team == Some(t) {
                    return self.award_point(next, 1 - t, Some(FaultReason::ConsecutiveTeamHit));
                }
                next.serve_in_play = true;
                next.last_hitting_team = Some(t);
                next.bounced_on_receiver_court = false;
                next.bounces_on_current_side = 0;
                next.hit_glass_since_hit = false;
                next.hit_mesh_since_hit = false;
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            PadelEvent::BallCrossedNet => {
                next.bounces_on_current_side = 0;
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            PadelEvent::BallBounced {
                on_team_side,
                in_bounds,
            } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let side = *on_team_side & 1;
                let hitter = next.last_hitting_team.unwrap_or(next.server_team & 1);
                if !*in_bounds {
                    return self.award_point(next, 1 - hitter, Some(FaultReason::OutOfBounds));
                }
                if side == hitter && !next.bounced_on_receiver_court {
                    return self.award_point(next, 1 - hitter, Some(FaultReason::OwnEndBounce));
                }
                next.bounces_on_current_side = next.bounces_on_current_side.saturating_add(1);
                if next.bounces_on_current_side == 1 {
                    next.bounced_on_receiver_court = true;
                    RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: true,
                        state: next,
                    }
                } else {
                    // 2nd bounce on receiver's side -> point to hitting team!
                    self.award_point(next, hitter, Some(FaultReason::DoubleBounce))
                }
            }
            PadelEvent::WallHit {
                wall_is_glass,
                on_team_side,
            } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let side = *on_team_side & 1;
                let hitter = next.last_hitting_team.unwrap_or(next.server_team & 1);
                if side == hitter && !next.bounced_on_receiver_court {
                    if *wall_is_glass {
                        // FIP Rule 12: hitting off OWN glass wall back over the net is LEGAL!
                        next.hit_glass_since_hit = true;
                        RuleResult {
                            phase: next.phase,
                            winner: None,
                            point_awarded_to: None,
                            fault_triggered: None,
                            state_changed: true,
                            state: next,
                        }
                    } else {
                        // Own wire mesh is ALWAYS a fault!
                        self.award_point(next, 1 - hitter, Some(FaultReason::WallMeshFault))
                    }
                } else if !next.bounced_on_receiver_court {
                    // Direct hit into opponent's glass or mesh BEFORE bouncing -> OUT / FAULT!
                    self.award_point(
                        next,
                        1 - hitter,
                        Some(FaultReason::DirectWallBeforeBounce),
                    )
                } else {
                    // Post-bounce contact on opponent's glass or wire mesh -> LEGAL LIVE PLAY!
                    if *wall_is_glass {
                        next.hit_glass_since_hit = true;
                    } else {
                        next.hit_mesh_since_hit = true;
                    }
                    RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: true,
                        state: next,
                    }
                }
            }
            PadelEvent::PointWon { team } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                self.award_point(next, *team, None)
            }
            PadelEvent::Fault {
                offending_team,
                reason,
            } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                self.award_point(next, 1 - (*offending_team & 1), Some(*reason))
            }
            PadelEvent::ContestResult => RuleResult {
                state: next,
                phase: state.phase,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            },
        }
    }

    fn state_hash(&self, state: &Self::State) -> u64 {
        let mut h = Fnv1a64::new();
        h.write_u8(state.phase as u8);
        h.write_u8(state.points[0]);
        h.write_u8(state.points[1]);
        h.write_u8(state.games[0]);
        h.write_u8(state.games[1]);
        h.write_u8(state.sets[0]);
        h.write_u8(state.sets[1]);
        h.write_u8(state.server_team);
        h.write_u8(state.serve_faults);
        h.write_u8(state.expected_serve_side as u8);
        h.write_u8(state.serve_in_play as u8);
        h.write_u8(state.serve_let_count);
        h.write_u8(state.in_tiebreak as u8);
        h.write_u8(state.last_hitting_team.unwrap_or(u8::MAX));
        h.write_u8(state.bounced_on_receiver_court as u8);
        h.write_u8(state.bounces_on_current_side);
        h.write_u8(state.hit_glass_since_hit as u8);
        h.write_u8(state.hit_mesh_since_hit as u8);
        h.write_u8(state.winner.unwrap_or(u8::MAX));
        h.finish()
    }
}

// ============================================================================
// 7. TABLE TENNIS (ITTF) RULE PROFILE — 11-PT, 2-SERVE/1-DEUCE, NO-VOLLEY
// ============================================================================

#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq, Hash)]
pub enum TableTennisServePhase {
    #[default]
    WaitingServe = 0,
    BouncedOwnHalf = 1,
    InRally = 2,
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct TableTennisConfig {
    pub target_points: u8,
    pub win_by: u8,
    pub best_of_games: u8,
    pub serves_per_turn: u8,
}

impl Default for TableTennisConfig {
    fn default() -> Self {
        Self {
            target_points: 11,
            win_by: 2,
            best_of_games: 5,
            serves_per_turn: 2,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TableTennisState {
    pub phase: RulePhase,
    pub scores: [u8; 2],
    pub games_won: [u8; 2],
    pub serving_team: u8,
    pub game_starting_server: u8,
    pub serve_phase: TableTennisServePhase,
    pub last_hitting_team: Option<u8>,
    pub bounced_on_receiver_half: bool,
    pub let_count: u16,
    pub winner: Option<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TableTennisEvent {
    StartMatch,
    ServeStruck {
        server_team: u8,
    },
    BallCrossedNet {
        touched_net_cord: bool,
    },
    BallBounced {
        on_team_side: u8,
        in_bounds: bool,
    },
    PlayerHit {
        team: u8,
    },
    PointWon {
        team: u8,
    },
    Fault {
        offending_team: u8,
        reason: FaultReason,
    },
    ContestResult,
}

#[derive(Clone, Debug, Default)]
pub struct TableTennisRuleProfile {
    pub config: TableTennisConfig,
}

impl TableTennisRuleProfile {
    pub fn new(config: TableTennisConfig) -> Self {
        Self { config }
    }

    /// ITTF Law 2.13.3–2.13.4: server switches every `serves_per_turn` (2) points normally,
    /// and every single point once both players reach `target_points - 1` (10-10 deuce).
    #[inline]
    pub fn expected_server(&self, game_starting_server: u8, scores: [u8; 2]) -> u8 {
        let target = self.config.target_points.max(2);
        let deuce_thresh = target - 1;
        let total = (scores[0] as u16) + (scores[1] as u16);
        let start = game_starting_server & 1;
        if scores[0] >= deuce_thresh && scores[1] >= deuce_thresh {
            let deuce_base = (deuce_thresh as u16) * 2;
            let turns_before = deuce_base / (self.config.serves_per_turn.max(1) as u16);
            let deuce_pts = total.saturating_sub(deuce_base);
            start ^ (((turns_before + deuce_pts) & 1) as u8)
        } else {
            let turns = total / (self.config.serves_per_turn.max(1) as u16);
            start ^ ((turns & 1) as u8)
        }
    }

    fn reset_rally(next: &mut TableTennisState) {
        next.serve_phase = TableTennisServePhase::WaitingServe;
        next.last_hitting_team = None;
        next.bounced_on_receiver_half = false;
    }

    fn award_point(
        &self,
        mut next: TableTennisState,
        winner_team: u8,
        fault: Option<FaultReason>,
    ) -> RuleResult<TableTennisState> {
        let w = (winner_team & 1) as usize;
        let l = 1 - w;
        next.scores[w] = next.scores[w].saturating_add(1);
        Self::reset_rally(&mut next);

        let target = self.config.target_points.max(1);
        let win_by = self.config.win_by.max(1);
        if next.scores[w] >= target && next.scores[w].saturating_sub(next.scores[l]) >= win_by {
            next.games_won[w] = next.games_won[w].saturating_add(1);
            next.scores = [0, 0];
            next.game_starting_server = 1 - (next.game_starting_server & 1);
            next.serving_team = next.game_starting_server;
            let games_needed = (self.config.best_of_games.max(1) / 2) + 1;
            if next.games_won[w] >= games_needed {
                next.phase = RulePhase::Terminal;
                next.winner = Some(w as u8);
            }
        } else {
            next.serving_team = self.expected_server(next.game_starting_server, next.scores);
        }

        RuleResult {
            phase: next.phase,
            winner: next.winner,
            point_awarded_to: Some(w as u8),
            fault_triggered: fault,
            state_changed: true,
            state: next,
        }
    }
}

impl RuleProfile for TableTennisRuleProfile {
    type State = TableTennisState;
    type Event = TableTennisEvent;

    fn sport_id(&self) -> SportId {
        SportId::TableTennisIttf
    }

    fn provenance(&self) -> RuleProvenance {
        RuleProvenance {
            sport: SportId::TableTennisIttf,
            ruleset_id: "ittf_table_tennis_2026",
            authority: "International Table Tennis Federation (ITTF)",
            edition: "2026 Laws of Table Tennis",
            effective_from: None,
        }
    }

    fn initial_state(&self) -> Self::State {
        TableTennisState {
            phase: RulePhase::Idle,
            scores: [0, 0],
            games_won: [0, 0],
            serving_team: 0,
            game_starting_server: 0,
            serve_phase: TableTennisServePhase::WaitingServe,
            last_hitting_team: None,
            bounced_on_receiver_half: false,
            let_count: 0,
            winner: None,
        }
    }

    fn phase(&self, state: &Self::State) -> RulePhase {
        state.phase
    }

    fn winner(&self, state: &Self::State) -> Option<u8> {
        state.winner
    }

    fn transition(&self, state: &Self::State, event: &Self::Event) -> RuleResult<Self::State> {
        if state.phase == RulePhase::Terminal {
            return RuleResult {
                state: state.clone(),
                phase: RulePhase::Terminal,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            };
        }

        let mut next = state.clone();
        match event {
            TableTennisEvent::StartMatch => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                    RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: true,
                        state: next,
                    }
                } else {
                    RuleResult {
                        state: next,
                        phase: state.phase,
                        winner: state.winner,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: false,
                    }
                }
            }
            TableTennisEvent::ServeStruck { server_team } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let srv = *server_team & 1;
                if srv != (next.serving_team & 1) {
                    return self.award_point(
                        next,
                        1 - srv,
                        Some(FaultReason::WrongServerOrReceiver),
                    );
                }
                next.serve_phase = TableTennisServePhase::WaitingServe;
                next.last_hitting_team = Some(srv);
                next.bounced_on_receiver_half = false;
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            TableTennisEvent::BallCrossedNet { touched_net_cord } => {
                if *touched_net_cord && next.serve_phase == TableTennisServePhase::BouncedOwnHalf {
                    // ITTF Law 2.9.1.1: Service Let replays serve with score & server strictly unchanged!
                    next.let_count = next.let_count.saturating_add(1);
                    Self::reset_rally(&mut next);
                    return RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: true,
                        state: next,
                    };
                }
                RuleResult {
                    state: next,
                    phase: state.phase,
                    winner: state.winner,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: false,
                }
            }
            TableTennisEvent::BallBounced {
                on_team_side,
                in_bounds,
            } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let side = *on_team_side & 1;
                let hitter = next.last_hitting_team.unwrap_or(next.serving_team & 1);
                if !*in_bounds {
                    return self.award_point(next, 1 - hitter, Some(FaultReason::OutOfBounds));
                }
                match next.serve_phase {
                    TableTennisServePhase::WaitingServe => {
                        // ITTF Law 2.6.3: Serve MUST first touch server's own court!
                        if side == hitter {
                            next.serve_phase = TableTennisServePhase::BouncedOwnHalf;
                            RuleResult {
                                phase: next.phase,
                                winner: None,
                                point_awarded_to: None,
                                fault_triggered: None,
                                state_changed: true,
                                state: next,
                            }
                        } else {
                            self.award_point(
                                next,
                                1 - hitter,
                                Some(FaultReason::ServeFootOrLineFault),
                            )
                        }
                    }
                    TableTennisServePhase::BouncedOwnHalf => {
                        // After own-half bounce, serve must bounce on receiver's half to enter rally!
                        if side != hitter {
                            next.serve_phase = TableTennisServePhase::InRally;
                            next.bounced_on_receiver_half = true;
                            RuleResult {
                                phase: next.phase,
                                winner: None,
                                point_awarded_to: None,
                                fault_triggered: None,
                                state_changed: true,
                                state: next,
                            }
                        } else {
                            self.award_point(next, 1 - hitter, Some(FaultReason::DoubleBounce))
                        }
                    }
                    TableTennisServePhase::InRally => {
                        if side == hitter {
                            self.award_point(next, 1 - hitter, Some(FaultReason::OwnEndBounce))
                        } else if next.bounced_on_receiver_half {
                            // 2nd bounce on receiver's side -> point to hitter!
                            self.award_point(next, hitter, Some(FaultReason::DoubleBounce))
                        } else {
                            next.bounced_on_receiver_half = true;
                            RuleResult {
                                phase: next.phase,
                                winner: None,
                                point_awarded_to: None,
                                fault_triggered: None,
                                state_changed: true,
                                state: next,
                            }
                        }
                    }
                }
            }
            TableTennisEvent::PlayerHit { team } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let t = *team & 1;
                if next.last_hitting_team == Some(t) {
                    return self.award_point(next, 1 - t, Some(FaultReason::ConsecutiveTeamHit));
                }
                // ITTF Law 2.7: Volleying before the ball bounces on your half of the table is a FAULT!
                if !next.bounced_on_receiver_half {
                    return self.award_point(next, 1 - t, Some(FaultReason::VolleyFault));
                }
                next.serve_phase = TableTennisServePhase::InRally;
                next.last_hitting_team = Some(t);
                next.bounced_on_receiver_half = false;
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            TableTennisEvent::PointWon { team } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                self.award_point(next, *team, None)
            }
            TableTennisEvent::Fault {
                offending_team,
                reason,
            } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                self.award_point(next, 1 - (*offending_team & 1), Some(*reason))
            }
            TableTennisEvent::ContestResult => RuleResult {
                state: next,
                phase: state.phase,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            },
        }
    }

    fn state_hash(&self, state: &Self::State) -> u64 {
        let mut h = Fnv1a64::new();
        h.write_u8(state.phase as u8);
        h.write_u8(state.scores[0]);
        h.write_u8(state.scores[1]);
        h.write_u8(state.games_won[0]);
        h.write_u8(state.games_won[1]);
        h.write_u8(state.serving_team);
        h.write_u8(state.game_starting_server);
        h.write_u8(state.serve_phase as u8);
        h.write_u8(state.last_hitting_team.unwrap_or(u8::MAX));
        h.write_u8(state.bounced_on_receiver_half as u8);
        h.write_u16(state.let_count);
        h.write_u8(state.winner.unwrap_or(u8::MAX));
        h.finish()
    }
}

// ============================================================================
// 8. VOLLEYBALL (FIVB) RULE PROFILE — 3-TOUCH, BLOCK EXEMPTION, 25/15 RALLY
// ============================================================================

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct VolleyballConfig {
    pub best_of_sets: u8,
    pub set_target_points: u8,
    pub deciding_set_target_points: u8,
    pub win_by: u8,
    pub max_team_touches: u8,
}

impl Default for VolleyballConfig {
    fn default() -> Self {
        Self {
            best_of_sets: 5,
            set_target_points: 25,
            deciding_set_target_points: 15,
            win_by: 2,
            max_team_touches: 3,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VolleyballState {
    pub phase: RulePhase,
    pub scores: [u8; 2],
    pub sets_won: [u8; 2],
    pub serving_team: u8,
    /// FIVB clockwise 6-position rotation index (`0..6`) per team.
    pub rotation: [u8; 2],
    /// Side (`0` or `1`) currently possessing / playing the ball during the rally.
    pub active_side: u8,
    /// Legal non-block team contacts on the current possession (`0..=3`).
    pub team_touches: u8,
    pub last_toucher: PlayerId,
    /// FIVB Rule 14.4.1 & 14.4.2: block touch does not count toward 3 hits AND blocker may hit next.
    pub last_touch_was_block: bool,
    pub winner: Option<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum VolleyballEvent {
    StartMatch,
    Serve {
        team: u8,
    },
    /// FIVB Rule 14.4.1: Block contact does NOT count as one of the team's 3 hits.
    BlockTouch {
        player: PlayerId,
        team: u8,
    },
    /// Standard team contact (pass/dig, set, attack): max 3 touches & no consecutive double-contact.
    TeamTouch {
        player: PlayerId,
        team: u8,
    },
    BallCrossedNet {
        to_team: u8,
    },
    BallLanded {
        on_team_side: u8,
        in_bounds: bool,
    },
    Fault {
        offending_team: u8,
        reason: FaultReason,
    },
    PointWon {
        team: u8,
    },
    ContestResult,
}

#[derive(Clone, Debug, Default)]
pub struct VolleyballRuleProfile {
    pub config: VolleyballConfig,
}

impl VolleyballRuleProfile {
    pub fn new(config: VolleyballConfig) -> Self {
        Self { config }
    }

    #[inline]
    pub fn current_set_target(&self, sets_won: [u8; 2]) -> u8 {
        let best_of = self.config.best_of_sets.max(1);
        let sets_played = sets_won[0].saturating_add(sets_won[1]);
        if best_of > 1 && sets_played.saturating_add(1) >= best_of {
            self.config.deciding_set_target_points.max(1)
        } else {
            self.config.set_target_points.max(1)
        }
    }

    fn reset_rally_touches(next: &mut VolleyballState) {
        next.team_touches = 0;
        next.last_toucher = PlayerId::NONE;
        next.last_touch_was_block = false;
        next.active_side = next.serving_team;
    }

    fn award_rally_point(
        &self,
        mut next: VolleyballState,
        winner_team: u8,
        fault: Option<FaultReason>,
    ) -> RuleResult<VolleyballState> {
        let w = (winner_team & 1) as usize;
        let l = 1 - w;
        next.scores[w] = next.scores[w].saturating_add(1);

        // FIVB Rule 7.6.2: Side-out rotates the new serving team clockwise by 1 position (mod 6).
        if (next.serving_team & 1) != (w as u8) {
            next.serving_team = w as u8;
            next.rotation[w] = (next.rotation[w] + 1) % 6;
        }
        Self::reset_rally_touches(&mut next);

        let target = self.current_set_target(next.sets_won);
        let win_by = self.config.win_by.max(1);
        if next.scores[w] >= target && next.scores[w].saturating_sub(next.scores[l]) >= win_by {
            next.sets_won[w] = next.sets_won[w].saturating_add(1);
            next.scores = [0, 0];
            let sets_needed = (self.config.best_of_sets.max(1) / 2) + 1;
            if next.sets_won[w] >= sets_needed {
                next.phase = RulePhase::Terminal;
                next.winner = Some(w as u8);
            }
        }

        RuleResult {
            phase: next.phase,
            winner: next.winner,
            point_awarded_to: Some(w as u8),
            fault_triggered: fault,
            state_changed: true,
            state: next,
        }
    }
}

impl RuleProfile for VolleyballRuleProfile {
    type State = VolleyballState;
    type Event = VolleyballEvent;

    fn sport_id(&self) -> SportId {
        SportId::VolleyballFivb
    }

    fn provenance(&self) -> RuleProvenance {
        RuleProvenance {
            sport: SportId::VolleyballFivb,
            ruleset_id: "fivb_volleyball_2026",
            authority: "Federation Internationale de Volleyball (FIVB)",
            edition: "2025-2028 Official Volleyball Rules",
            effective_from: None,
        }
    }

    fn initial_state(&self) -> Self::State {
        VolleyballState {
            phase: RulePhase::Idle,
            scores: [0, 0],
            sets_won: [0, 0],
            serving_team: 0,
            rotation: [0, 0],
            active_side: 0,
            team_touches: 0,
            last_toucher: PlayerId::NONE,
            last_touch_was_block: false,
            winner: None,
        }
    }

    fn phase(&self, state: &Self::State) -> RulePhase {
        state.phase
    }

    fn winner(&self, state: &Self::State) -> Option<u8> {
        state.winner
    }

    fn transition(&self, state: &Self::State, event: &Self::Event) -> RuleResult<Self::State> {
        if state.phase == RulePhase::Terminal {
            return RuleResult {
                state: state.clone(),
                phase: RulePhase::Terminal,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            };
        }

        let mut next = state.clone();
        match event {
            VolleyballEvent::StartMatch => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                    RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: true,
                        state: next,
                    }
                } else {
                    RuleResult {
                        state: next,
                        phase: state.phase,
                        winner: state.winner,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: false,
                    }
                }
            }
            VolleyballEvent::Serve { team } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let t = *team & 1;
                if t != (next.serving_team & 1) {
                    return self.award_rally_point(
                        next,
                        1 - t,
                        Some(FaultReason::WrongServerOrReceiver),
                    );
                }
                next.active_side = 1 - t;
                next.team_touches = 0;
                next.last_toucher = PlayerId::NONE;
                next.last_touch_was_block = false;
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            VolleyballEvent::BlockTouch { player, team } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                // FIVB Rule 14.4.1 & 14.4.2: block does NOT count toward 3 team touches!
                let t = *team & 1;
                next.active_side = t;
                next.team_touches = 0;
                next.last_toucher = *player;
                next.last_touch_was_block = true;
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            VolleyballEvent::TeamTouch { player, team } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let t = *team & 1;
                if t != next.active_side {
                    // Fresh possession on receiving side -> touch #1
                    next.active_side = t;
                    next.team_touches = 1;
                    next.last_toucher = *player;
                    next.last_touch_was_block = false;
                    return RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: true,
                        state: next,
                    };
                }

                // FIVB Rule 9.3.4: Same player touching ball twice consecutively is a fault
                // EXCEPT immediately after their own block touch (Rule 14.4.2)!
                if *player != PlayerId::NONE
                    && *player == next.last_toucher
                    && !next.last_touch_was_block
                {
                    return self.award_rally_point(next, 1 - t, Some(FaultReason::DoubleContact));
                }

                let next_touches = next.team_touches.saturating_add(1);
                if next_touches > self.config.max_team_touches.max(1) {
                    // FIVB Rule 9.1: Four Hits fault!
                    return self.award_rally_point(next, 1 - t, Some(FaultReason::FourHits));
                }

                next.team_touches = next_touches;
                next.last_toucher = *player;
                next.last_touch_was_block = false;
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            VolleyballEvent::BallCrossedNet { to_team } => {
                next.active_side = *to_team & 1;
                next.team_touches = 0;
                next.last_toucher = PlayerId::NONE;
                next.last_touch_was_block = false;
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            VolleyballEvent::BallLanded {
                on_team_side,
                in_bounds,
            } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let side = *on_team_side & 1;
                if *in_bounds {
                    self.award_rally_point(next, 1 - side, None)
                } else {
                    // Ball landed out: last touching side loses the rally
                    let out_winner = 1 - next.active_side;
                    self.award_rally_point(next, out_winner, Some(FaultReason::OutOfBounds))
                }
            }
            VolleyballEvent::Fault {
                offending_team,
                reason,
            } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                self.award_rally_point(next, 1 - (*offending_team & 1), Some(*reason))
            }
            VolleyballEvent::PointWon { team } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                self.award_rally_point(next, *team, None)
            }
            VolleyballEvent::ContestResult => RuleResult {
                state: next,
                phase: state.phase,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            },
        }
    }

    fn state_hash(&self, state: &Self::State) -> u64 {
        let mut h = Fnv1a64::new();
        h.write_u8(state.phase as u8);
        h.write_u8(state.scores[0]);
        h.write_u8(state.scores[1]);
        h.write_u8(state.sets_won[0]);
        h.write_u8(state.sets_won[1]);
        h.write_u8(state.serving_team);
        h.write_u8(state.rotation[0]);
        h.write_u8(state.rotation[1]);
        h.write_u8(state.active_side);
        h.write_u8(state.team_touches);
        h.write_u8(state.last_toucher.0);
        h.write_u8(state.last_touch_was_block as u8);
        h.write_u8(state.winner.unwrap_or(u8::MAX));
        h.finish()
    }
}

// ============================================================================
// 9. Badminton (BWF — 21-pt Win-by-2, Hard 30-pt Cap, Even/Odd Service Court)
// ============================================================================

/// Configuration for `BadmintonRuleProfile` (BWF Laws of Badminton, 2026).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct BadmintonConfig {
    pub best_of: u8,
    pub points_to_win: u8,
    pub win_by: u8,
    pub cap_points: u8,
}

impl Default for BadmintonConfig {
    fn default() -> Self {
        Self {
            best_of: 3,
            points_to_win: 21,
            win_by: 2,
            cap_points: 30,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BadmintonState {
    pub phase: RulePhase,
    pub scores: [u8; 2],
    pub games_won: [u8; 2],
    pub serving_team: u8,
    /// BWF Law 10/11: server stands in RightEven court on even score, LeftOdd on odd score.
    pub service_court: CourtSide,
    pub active_side: u8,
    pub winner: Option<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BadmintonEvent {
    StartMatch,
    Serve {
        side: u8,
        from_court: CourtSide,
        in_service_box: bool,
    },
    ShuttleReturned {
        team: u8,
    },
    ShuttleLanded {
        on_team_side: u8,
        in_bounds: bool,
    },
    ServiceLet,
    Fault {
        offending_team: u8,
        reason: FaultReason,
    },
    PointWon {
        team: u8,
    },
    ContestResult,
}

#[derive(Clone, Debug)]
pub struct BadmintonRuleProfile {
    pub config: BadmintonConfig,
}

impl Default for BadmintonRuleProfile {
    fn default() -> Self {
        Self {
            config: BadmintonConfig::default(),
        }
    }
}

impl BadmintonRuleProfile {
    pub fn new(config: BadmintonConfig) -> Self {
        Self { config }
    }

    fn games_to_win(&self) -> u8 {
        (self.config.best_of / 2).max(1) + 1
    }

    #[inline]
    fn court_for_score(score: u8) -> CourtSide {
        if score & 1 == 0 {
            CourtSide::RightEven
        } else {
            CourtSide::LeftOdd
        }
    }

    fn award_rally_point(
        &self,
        mut next: BadmintonState,
        winner: u8,
        fault: Option<FaultReason>,
    ) -> RuleResult<BadmintonState> {
        let w = (winner & 1) as usize;
        let l = 1 - w;
        next.scores[w] = next.scores[w].saturating_add(1);
        next.serving_team = w as u8;
        next.service_court = Self::court_for_score(next.scores[w]);
        next.active_side = l as u8;

        let target = self.config.points_to_win.max(1);
        let cap = self.config.cap_points.max(target);
        let my = next.scores[w];
        let opp = next.scores[l];
        let game_won =
            my >= cap || (my >= target && my.saturating_sub(opp) >= self.config.win_by.max(1));

        if game_won {
            next.games_won[w] = next.games_won[w].saturating_add(1);
            next.scores = [0, 0];
            next.serving_team = w as u8;
            next.service_court = CourtSide::RightEven;
            if next.games_won[w] >= self.games_to_win() {
                next.phase = RulePhase::Terminal;
                next.winner = Some(w as u8);
            }
        }

        RuleResult {
            phase: next.phase,
            winner: next.winner,
            point_awarded_to: Some(w as u8),
            fault_triggered: fault,
            state_changed: true,
            state: next,
        }
    }
}

impl RuleProfile for BadmintonRuleProfile {
    type State = BadmintonState;
    type Event = BadmintonEvent;

    fn sport_id(&self) -> SportId {
        SportId::BadmintonBwf
    }

    fn provenance(&self) -> RuleProvenance {
        RuleProvenance {
            sport: SportId::BadmintonBwf,
            ruleset_id: "bwf_badminton_2026",
            authority: "Badminton World Federation (BWF)",
            edition: "Laws of Badminton (2026)",
            effective_from: None,
        }
    }

    fn initial_state(&self) -> Self::State {
        BadmintonState {
            phase: RulePhase::Idle,
            scores: [0, 0],
            games_won: [0, 0],
            serving_team: 0,
            service_court: CourtSide::RightEven,
            active_side: 0,
            winner: None,
        }
    }

    fn phase(&self, state: &Self::State) -> RulePhase {
        state.phase
    }

    fn winner(&self, state: &Self::State) -> Option<u8> {
        state.winner
    }

    fn transition(&self, state: &Self::State, event: &Self::Event) -> RuleResult<Self::State> {
        if state.phase == RulePhase::Terminal {
            return RuleResult {
                state: state.clone(),
                phase: RulePhase::Terminal,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            };
        }

        let mut next = state.clone();
        match event {
            BadmintonEvent::StartMatch => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                    RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: true,
                        state: next,
                    }
                } else {
                    RuleResult {
                        state: next,
                        phase: state.phase,
                        winner: state.winner,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: false,
                    }
                }
            }
            BadmintonEvent::Serve {
                side,
                from_court,
                in_service_box,
            } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let t = *side & 1;
                if t != (next.serving_team & 1) {
                    return self.award_rally_point(
                        next,
                        1 - t,
                        Some(FaultReason::WrongServerOrReceiver),
                    );
                }
                let expected_court = Self::court_for_score(next.scores[t as usize]);
                if *from_court != expected_court || !*in_service_box {
                    return self.award_rally_point(
                        next,
                        1 - t,
                        Some(FaultReason::ServiceBoxFault),
                    );
                }
                next.service_court = expected_court;
                next.active_side = 1 - t;
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            BadmintonEvent::ShuttleReturned { team } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                next.active_side = 1 - (*team & 1);
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            BadmintonEvent::ShuttleLanded {
                on_team_side,
                in_bounds,
            } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let side = *on_team_side & 1;
                if *in_bounds {
                    self.award_rally_point(next, 1 - side, None)
                } else {
                    // Shuttle landed out: hitting side (1 - active_side) loses the rally.
                    let receiver = next.active_side;
                    self.award_rally_point(next, receiver, Some(FaultReason::OutOfBounds))
                }
            }
            BadmintonEvent::ServiceLet => RuleResult {
                state: next,
                phase: state.phase,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            },
            BadmintonEvent::Fault {
                offending_team,
                reason,
            } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                self.award_rally_point(next, 1 - (*offending_team & 1), Some(*reason))
            }
            BadmintonEvent::PointWon { team } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                self.award_rally_point(next, *team, None)
            }
            BadmintonEvent::ContestResult => RuleResult {
                state: next,
                phase: state.phase,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            },
        }
    }

    fn state_hash(&self, state: &Self::State) -> u64 {
        let mut h = Fnv1a64::new();
        h.write_u8(state.phase as u8);
        h.write_u8(state.scores[0]);
        h.write_u8(state.scores[1]);
        h.write_u8(state.games_won[0]);
        h.write_u8(state.games_won[1]);
        h.write_u8(state.serving_team);
        h.write_u8(state.service_court as u8);
        h.write_u8(state.active_side);
        h.write_u8(state.winner.unwrap_or(u8::MAX));
        h.finish()
    }
}

// ============================================================================
// 10. Baseball (MLB — Count, 2-Strike Foul Protection, Walks, Outs, Walk-Off)
// ============================================================================

/// Configuration for `BaseballRuleProfile` (MLB Official Baseball Rules, 2026).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct BaseballConfig {
    pub regulation_innings: u8,
    pub max_outs_per_half: u8,
    pub strikes_for_out: u8,
    pub balls_for_walk: u8,
}

impl Default for BaseballConfig {
    fn default() -> Self {
        Self {
            regulation_innings: 9,
            max_outs_per_half: 3,
            strikes_for_out: 3,
            balls_for_walk: 4,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BaseballState {
    pub phase: RulePhase,
    pub inning: u8,
    /// `false` = Top (Away / Team 0 batting), `true` = Bottom (Home / Team 1 batting).
    pub is_bottom: bool,
    pub outs: u8,
    pub balls: u8,
    pub strikes: u8,
    /// Base occupancy `[1st, 2nd, 3rd]`.
    pub bases: [bool; 3],
    /// Cumulative runs `[away, home]`.
    pub runs: [u16; 2],
    pub winner: Option<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BaseballEvent {
    StartMatch,
    Ball,
    CalledOrSwingingStrike,
    FoulBall,
    Hit { bases_gained: u8 },
    BallInPlayOut,
    ContestResult,
}

#[derive(Clone, Debug)]
pub struct BaseballRuleProfile {
    pub config: BaseballConfig,
}

impl Default for BaseballRuleProfile {
    fn default() -> Self {
        Self {
            config: BaseballConfig::default(),
        }
    }
}

impl BaseballRuleProfile {
    pub fn new(config: BaseballConfig) -> Self {
        Self { config }
    }

    fn check_walkoff(&self, next: &mut BaseballState) {
        let reg = self.config.regulation_innings.max(1);
        if next.is_bottom && next.inning >= reg && next.runs[1] > next.runs[0] {
            next.phase = RulePhase::Terminal;
            next.winner = Some(1);
        }
    }

    fn record_out(
        &self,
        mut next: BaseballState,
        fault: Option<FaultReason>,
    ) -> RuleResult<BaseballState> {
        let max_outs = self.config.max_outs_per_half.max(1);
        let reg = self.config.regulation_innings.max(1);
        next.balls = 0;
        next.strikes = 0;
        next.outs = next.outs.saturating_add(1);
        if next.outs >= max_outs {
            next.outs = 0;
            next.bases = [false; 3];
            if !next.is_bottom {
                if next.inning >= reg && next.runs[1] > next.runs[0] {
                    next.phase = RulePhase::Terminal;
                    next.winner = Some(1);
                } else {
                    next.is_bottom = true;
                }
            } else if next.inning >= reg && next.runs[0] != next.runs[1] {
                next.phase = RulePhase::Terminal;
                next.winner = Some(if next.runs[0] > next.runs[1] { 0 } else { 1 });
            } else {
                next.inning = next.inning.saturating_add(1);
                next.is_bottom = false;
            }
        }
        RuleResult {
            phase: next.phase,
            winner: next.winner,
            point_awarded_to: None,
            fault_triggered: fault,
            state_changed: true,
            state: next,
        }
    }
}

impl RuleProfile for BaseballRuleProfile {
    type State = BaseballState;
    type Event = BaseballEvent;

    fn sport_id(&self) -> SportId {
        SportId::BaseballMlb
    }

    fn provenance(&self) -> RuleProvenance {
        RuleProvenance {
            sport: SportId::BaseballMlb,
            ruleset_id: "mlb_baseball_2026",
            authority: "Major League Baseball (MLB)",
            edition: "Official Baseball Rules (2026)",
            effective_from: None,
        }
    }

    fn initial_state(&self) -> Self::State {
        BaseballState {
            phase: RulePhase::Idle,
            inning: 1,
            is_bottom: false,
            outs: 0,
            balls: 0,
            strikes: 0,
            bases: [false; 3],
            runs: [0, 0],
            winner: None,
        }
    }

    fn phase(&self, state: &Self::State) -> RulePhase {
        state.phase
    }

    fn winner(&self, state: &Self::State) -> Option<u8> {
        state.winner
    }

    fn transition(&self, state: &Self::State, event: &Self::Event) -> RuleResult<Self::State> {
        if state.phase == RulePhase::Terminal {
            return RuleResult {
                state: state.clone(),
                phase: RulePhase::Terminal,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            };
        }

        let mut next = state.clone();
        match event {
            BaseballEvent::StartMatch => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                    RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: true,
                        state: next,
                    }
                } else {
                    RuleResult {
                        state: next,
                        phase: state.phase,
                        winner: state.winner,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: false,
                    }
                }
            }
            BaseballEvent::Ball => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let walk_balls = self.config.balls_for_walk.max(1);
                let team = usize::from(next.is_bottom);
                let mut scored = false;
                if next.balls.saturating_add(1) >= walk_balls {
                    next.balls = 0;
                    next.strikes = 0;
                    // Force occupied consecutive bases (Rule 5.05(b)(1))
                    if next.bases[0] {
                        if next.bases[1] {
                            if next.bases[2] {
                                next.runs[team] = next.runs[team].saturating_add(1);
                                scored = true;
                            }
                            next.bases[2] = true;
                        }
                        next.bases[1] = true;
                    }
                    next.bases[0] = true;
                    self.check_walkoff(&mut next);
                } else {
                    next.balls = next.balls.saturating_add(1);
                }
                RuleResult {
                    phase: next.phase,
                    winner: next.winner,
                    point_awarded_to: if scored { Some(team as u8) } else { None },
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            BaseballEvent::CalledOrSwingingStrike => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let strikeout_n = self.config.strikes_for_out.max(1);
                if next.strikes.saturating_add(1) >= strikeout_n {
                    self.record_out(next, Some(FaultReason::Strikeout))
                } else {
                    next.strikes = next.strikes.saturating_add(1);
                    RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: true,
                        state: next,
                    }
                }
            }
            BaseballEvent::FoulBall => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                // MLB Rule 5.09(a): standard foul ball with 2 strikes never strikes out batter.
                let max_foul_strike = self.config.strikes_for_out.saturating_sub(1);
                let changed = if next.strikes < max_foul_strike {
                    next.strikes = next.strikes.saturating_add(1);
                    true
                } else {
                    state.phase == RulePhase::Idle
                };
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: changed,
                    state: next,
                }
            }
            BaseballEvent::Hit { bases_gained } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let advance = (*bases_gained).clamp(1, 4) as usize;
                let team = usize::from(next.is_bottom);
                let mut runs_added: u16 = 0;
                let mut new_bases = [false; 3];
                for base_idx in (0..3).rev() {
                    if next.bases[base_idx] {
                        let dest = base_idx + advance;
                        if dest >= 3 {
                            runs_added = runs_added.saturating_add(1);
                        } else {
                            new_bases[dest] = true;
                        }
                    }
                }
                if advance >= 4 {
                    runs_added = runs_added.saturating_add(1);
                } else {
                    new_bases[advance - 1] = true;
                }
                next.bases = new_bases;
                next.balls = 0;
                next.strikes = 0;
                next.runs[team] = next.runs[team].saturating_add(runs_added);
                self.check_walkoff(&mut next);
                RuleResult {
                    phase: next.phase,
                    winner: next.winner,
                    point_awarded_to: if runs_added > 0 { Some(team as u8) } else { None },
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            BaseballEvent::BallInPlayOut => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                self.record_out(next, None)
            }
            BaseballEvent::ContestResult => RuleResult {
                state: next,
                phase: state.phase,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            },
        }
    }

    fn state_hash(&self, state: &Self::State) -> u64 {
        let mut h = Fnv1a64::new();
        h.write_u8(state.phase as u8);
        h.write_u8(state.inning);
        h.write_u8(state.is_bottom as u8);
        h.write_u8(state.outs);
        h.write_u8(state.balls);
        h.write_u8(state.strikes);
        h.write_u8(state.bases[0] as u8);
        h.write_u8(state.bases[1] as u8);
        h.write_u8(state.bases[2] as u8);
        h.write_u64(state.runs[0] as u64);
        h.write_u64(state.runs[1] as u64);
        h.write_u8(state.winner.unwrap_or(u8::MAX));
        h.finish()
    }
}

// ============================================================================
// 11. Golf (USGA & R&A — Match Play Dormie/Early Clinch & Stroke Play)
// ============================================================================

#[repr(u8)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub enum GolfScoringMode {
    MatchPlay = 0,
    StrokePlay = 1,
}

/// Configuration for `GolfRuleProfile` (USGA & R&A Rules of Golf, 2023-2026).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct GolfConfig {
    pub mode: GolfScoringMode,
    pub total_holes: u8,
    pub allow_halve: bool,
}

impl Default for GolfConfig {
    fn default() -> Self {
        Self {
            mode: GolfScoringMode::MatchPlay,
            total_holes: 18,
            allow_halve: false,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GolfState {
    pub phase: RulePhase,
    pub hole: u8,
    pub hole_strokes: [u8; 2],
    pub holed_out: [bool; 2],
    pub total_strokes: [u16; 2],
    pub holes_won: [u8; 2],
    /// Positive = Player 0 up, Negative = Player 1 up, Zero = All Square.
    pub match_diff: i8,
    pub winner: Option<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GolfEvent {
    StartMatch,
    Stroke { player: u8 },
    Penalty { player: u8, strokes: u8 },
    HoleOut { player: u8 },
    ConcedeHole { conceding_player: u8 },
    ContestResult,
}

#[derive(Clone, Debug)]
pub struct GolfRuleProfile {
    pub config: GolfConfig,
}

impl Default for GolfRuleProfile {
    fn default() -> Self {
        Self {
            config: GolfConfig::default(),
        }
    }
}

impl GolfRuleProfile {
    pub fn new(config: GolfConfig) -> Self {
        Self { config }
    }

    fn finalize_hole(
        &self,
        mut next: GolfState,
        hole_winner: Option<u8>,
    ) -> RuleResult<GolfState> {
        let total_holes = self.config.total_holes.max(1);
        next.total_strokes[0] = next.total_strokes[0].saturating_add(next.hole_strokes[0] as u16);
        next.total_strokes[1] = next.total_strokes[1].saturating_add(next.hole_strokes[1] as u16);

        if let Some(w) = hole_winner {
            let wi = (w & 1) as usize;
            next.holes_won[wi] = next.holes_won[wi].saturating_add(1);
            next.match_diff = if wi == 0 {
                next.match_diff.saturating_add(1)
            } else {
                next.match_diff.saturating_sub(1)
            };
        }

        next.hole_strokes = [0, 0];
        next.holed_out = [false, false];

        match self.config.mode {
            GolfScoringMode::MatchPlay => {
                let remaining = total_holes.saturating_sub(next.hole);
                let lead = next.match_diff.unsigned_abs();
                if lead > remaining {
                    // USGA Rule 3.2a(3): early clinch (e.g., 3 & 2) once lead exceeds holes remaining!
                    next.phase = RulePhase::Terminal;
                    next.winner = Some(if next.match_diff > 0 { 0 } else { 1 });
                } else if next.hole >= total_holes {
                    if next.match_diff != 0 {
                        next.phase = RulePhase::Terminal;
                        next.winner = Some(if next.match_diff > 0 { 0 } else { 1 });
                    } else if self.config.allow_halve {
                        next.phase = RulePhase::Terminal;
                        next.winner = None;
                    } else {
                        next.hole = next.hole.saturating_add(1);
                    }
                } else {
                    next.hole = next.hole.saturating_add(1);
                }
            }
            GolfScoringMode::StrokePlay => {
                if next.hole >= total_holes {
                    if next.total_strokes[0] != next.total_strokes[1] {
                        next.phase = RulePhase::Terminal;
                        next.winner = Some(if next.total_strokes[0] < next.total_strokes[1] {
                            0
                        } else {
                            1
                        });
                    } else if self.config.allow_halve {
                        next.phase = RulePhase::Terminal;
                        next.winner = None;
                    } else {
                        next.hole = next.hole.saturating_add(1);
                    }
                } else {
                    next.hole = next.hole.saturating_add(1);
                }
            }
        }

        RuleResult {
            phase: next.phase,
            winner: next.winner,
            point_awarded_to: hole_winner,
            fault_triggered: None,
            state_changed: true,
            state: next,
        }
    }
}

impl RuleProfile for GolfRuleProfile {
    type State = GolfState;
    type Event = GolfEvent;

    fn sport_id(&self) -> SportId {
        SportId::GolfUsga
    }

    fn provenance(&self) -> RuleProvenance {
        RuleProvenance {
            sport: SportId::GolfUsga,
            ruleset_id: "usga_ra_golf_2026",
            authority: "USGA & The R&A",
            edition: "Rules of Golf (2023-2026)",
            effective_from: None,
        }
    }

    fn initial_state(&self) -> Self::State {
        GolfState {
            phase: RulePhase::Idle,
            hole: 1,
            hole_strokes: [0, 0],
            holed_out: [false, false],
            total_strokes: [0, 0],
            holes_won: [0, 0],
            match_diff: 0,
            winner: None,
        }
    }

    fn phase(&self, state: &Self::State) -> RulePhase {
        state.phase
    }

    fn winner(&self, state: &Self::State) -> Option<u8> {
        state.winner
    }

    fn transition(&self, state: &Self::State, event: &Self::Event) -> RuleResult<Self::State> {
        if state.phase == RulePhase::Terminal {
            return RuleResult {
                state: state.clone(),
                phase: RulePhase::Terminal,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            };
        }

        let mut next = state.clone();
        match event {
            GolfEvent::StartMatch => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                    RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: true,
                        state: next,
                    }
                } else {
                    RuleResult {
                        state: next,
                        phase: state.phase,
                        winner: state.winner,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: false,
                    }
                }
            }
            GolfEvent::Stroke { player } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let p = (*player & 1) as usize;
                if next.holed_out[p] {
                    return RuleResult {
                        state: next,
                        phase: state.phase,
                        winner: state.winner,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: false,
                    };
                }
                next.hole_strokes[p] = next.hole_strokes[p].saturating_add(1);
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: None,
                    state_changed: true,
                    state: next,
                }
            }
            GolfEvent::Penalty { player, strokes } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let p = (*player & 1) as usize;
                let pen = (*strokes).clamp(1, 2);
                next.hole_strokes[p] = next.hole_strokes[p].saturating_add(pen);
                RuleResult {
                    phase: next.phase,
                    winner: None,
                    point_awarded_to: None,
                    fault_triggered: Some(FaultReason::PenaltyStroke),
                    state_changed: true,
                    state: next,
                }
            }
            GolfEvent::HoleOut { player } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                let p = (*player & 1) as usize;
                if next.hole_strokes[p] == 0 {
                    next.hole_strokes[p] = 1;
                }
                next.holed_out[p] = true;
                if next.holed_out[0] && next.holed_out[1] {
                    let hole_winner = if next.hole_strokes[0] < next.hole_strokes[1] {
                        Some(0)
                    } else if next.hole_strokes[1] < next.hole_strokes[0] {
                        Some(1)
                    } else {
                        None
                    };
                    self.finalize_hole(next, hole_winner)
                } else {
                    RuleResult {
                        phase: next.phase,
                        winner: None,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: true,
                        state: next,
                    }
                }
            }
            GolfEvent::ConcedeHole { conceding_player } => {
                if next.phase == RulePhase::Idle {
                    next.phase = RulePhase::Live;
                }
                if self.config.mode != GolfScoringMode::MatchPlay {
                    return RuleResult {
                        state: next,
                        phase: state.phase,
                        winner: state.winner,
                        point_awarded_to: None,
                        fault_triggered: None,
                        state_changed: false,
                    };
                }
                let w = 1 - (*conceding_player & 1);
                self.finalize_hole(next, Some(w))
            }
            GolfEvent::ContestResult => RuleResult {
                state: next,
                phase: state.phase,
                winner: state.winner,
                point_awarded_to: None,
                fault_triggered: None,
                state_changed: false,
            },
        }
    }

    fn state_hash(&self, state: &Self::State) -> u64 {
        let mut h = Fnv1a64::new();
        h.write_u8(state.phase as u8);
        h.write_u8(state.hole);
        h.write_u8(state.hole_strokes[0]);
        h.write_u8(state.hole_strokes[1]);
        h.write_u8(state.holed_out[0] as u8);
        h.write_u8(state.holed_out[1] as u8);
        h.write_u64(state.total_strokes[0] as u64);
        h.write_u64(state.total_strokes[1] as u64);
        h.write_u8(state.holes_won[0]);
        h.write_u8(state.holes_won[1]);
        h.write_u8(state.match_diff as u8);
        h.write_u8(state.winner.unwrap_or(u8::MAX));
        h.finish()
    }
}
