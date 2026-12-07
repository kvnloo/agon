import Base
import ./model.bend as M

# ============================================================================
# Agon — Formal Laws (Bend 2.0.40)
# 22 machine-checked laws across Shared Kernel + 5 Sports + Physics Bounds
# ============================================================================

# --- Shared Sport-Blind Lifecycle Laws (6) ---

law terminal_contest_absorbed:
  for w: M.Team
  for sa: Nat
  for sb: Nat
  for turn: M.Team
  for ev: M.ContestEvent
  {M.step_contest(M.Contest{M.Over{w}, sa, sb, turn}, ev) == M.Contest{M.Over{w}, sa, sb, turn} : M.Contest}

law over_has_one_winner:
  for +w: M.Team
  for sa: Nat
  for sb: Nat
  for turn: M.Team
  {M.contest_winner(M.Contest{M.Over{w}, sa, sb, turn}) == Some{w} : Maybe<&2, M.Team>}

law live_has_no_winner:
  for sa: Nat
  for sb: Nat
  for turn: M.Team
  {M.contest_winner(M.Contest{M.Live{}, sa, sb, turn}) == None{} : Maybe<&2, M.Team>}

law team_flip_involutive:
  for t: M.Team
  {M.flip_team(M.flip_team(t)) == t : M.Team}

law let_keeps_live_game:
  for sa: Nat
  for sb: Nat
  for turn: M.Team
  {M.contest_is_live(M.step_contest(M.Contest{M.Live{}, sa, sb, turn}, M.Let{})) == True{} : Bool}

law dead_keeps_live_game:
  for sa: Nat
  for sb: Nat
  for turn: M.Team
  {M.contest_is_live(M.step_contest(M.Contest{M.Live{}, sa, sb, turn}, M.Dead{})) == True{} : Bool}

# --- Pickleball 2026 Laws (USAPA 2026) (3) ---

law pickleball_side_out_receiving_keeps_score:
  for +sets_to_win: Nat
  for +sets_a: Nat
  for +sets_b: Nat
  for +score_a: Nat
  for +score_b: Nat
  for +serving_team: M.Team
  for server_id: M.PlayerId
  for slot: M.ServerSlot
  for +target: Nat
  for +margin: Nat
  {(
    M.pickle_score_a(M.step_pickle_rally(M.PickleState{M.PMatchLive{}, M.SideOut{}, sets_to_win, sets_a, sets_b, score_a, score_b, serving_team, server_id, slot, target, margin}, M.flip_team(serving_team))),
    M.pickle_score_b(M.step_pickle_rally(M.PickleState{M.PMatchLive{}, M.SideOut{}, sets_to_win, sets_a, sets_b, score_a, score_b, serving_team, server_id, slot, target, margin}, M.flip_team(serving_team)))
  ) == (score_a, score_b) : Nat & Nat}

law pickleball_match_over_absorbing:
  for +w: M.Team
  for +mode: M.ScoringMode
  for +sets_to_win: Nat
  for +sets_a: Nat
  for +sets_b: Nat
  for +score_a: Nat
  for +score_b: Nat
  for +serving_team: M.Team
  for +server_id: M.PlayerId
  for +slot: M.ServerSlot
  for +target: Nat
  for +margin: Nat
  for +winner: M.Team
  {M.step_pickle_rally(M.PickleState{M.PMatchOver{w}, mode, sets_to_win, sets_a, sets_b, score_a, score_b, serving_team, server_id, slot, target, margin}, winner) == M.PickleState{M.PMatchOver{w}, mode, sets_to_win, sets_a, sets_b, score_a, score_b, serving_team, server_id, slot, target, margin} : M.PickleState}

law pickleball_player_flip_involutive:
  for p: M.PlayerId
  {M.flip_player(M.flip_player(p)) == p : M.PlayerId}

# --- Tennis (ITF) Laws (2) ---

law tennis_game_over_absorbing:
  for w: M.Team
  for scorer: M.Team
  {M.step_tennis_point(M.TGameOver{w}, scorer) == M.TGameOver{w} : M.TennisGame}

law tennis_deuce_ad_return_to_deuce:
  for +t: M.Team
  {M.step_tennis_point(M.step_tennis_point(M.TGameLive{M.Forty{}, M.Forty{}}, t), M.flip_team(t)) == M.TGameLive{M.Forty{}, M.Forty{}} : M.TennisGame}

# --- Soccer Laws (2) ---

law soccer_fulltime_absorbing:
  for ga: Nat
  for gb: Nat
  for ev: M.SoccerEvent
  {M.step_soccer(M.SoccerState{M.FullTime{}, ga, gb}, ev) == M.SoccerState{M.FullTime{}, ga, gb} : M.SoccerState}

law soccer_goal_increments_exactly_one:
  for +ga: Nat
  for +gb: Nat
  {(
    M.step_soccer(M.SoccerState{M.FirstHalf{}, ga, gb}, M.Goal{M.A{}}),
    M.step_soccer(M.SoccerState{M.FirstHalf{}, ga, gb}, M.Goal{M.B{}})
  ) == (
    M.SoccerState{M.FirstHalf{}, 1n+ga, gb},
    M.SoccerState{M.FirstHalf{}, ga, 1n+gb}
  ) : M.SoccerState & M.SoccerState}

# --- American Football Laws (5) ---

law football_fourth_down_turnover_flips_possession:
  for +poss: M.Team
  for +to_go: Nat
  for +yards: Nat
  for sa: Nat
  for sb: Nat
  for h: {Nat.is_ge(yards, to_go) == False{} : Bool}
  {M.step_football_play(M.FootballDrive{poss, M.D4{}, to_go, sa, sb}, M.GainYards{yards}) == M.FootballDrive{M.flip_team(poss), M.D1{}, 10n, sa, sb} : M.FootballDrive}

law football_touchdown_adds_six:
  for down: M.Down
  for to_go: Nat
  for +sa: Nat
  for +sb: Nat
  {(
    M.step_football_play(M.FootballDrive{M.A{}, down, to_go, sa, sb}, M.Touchdown{}),
    M.step_football_play(M.FootballDrive{M.B{}, down, to_go, sa, sb}, M.Touchdown{})
  ) == (
    M.FootballDrive{M.B{}, M.D1{}, 10n, 6n+sa, sb},
    M.FootballDrive{M.A{}, M.D1{}, 10n, sa, 6n+sb}
  ) : M.FootballDrive & M.FootballDrive}

law football_first_down_resets_to_d1:
  for +poss: M.Team
  for down: M.Down
  for +to_go: Nat
  for +yards: Nat
  for sa: Nat
  for sb: Nat
  for h: {Nat.is_ge(yards, to_go) == True{} : Bool}
  {M.step_football_play(M.FootballDrive{poss, down, to_go, sa, sb}, M.GainYards{yards}) == M.FootballDrive{poss, M.D1{}, 10n, sa, sb} : M.FootballDrive}

law football_field_goal_adds_three:
  for down: M.Down
  for to_go: Nat
  for +sa: Nat
  for +sb: Nat
  {(
    M.step_football_play(M.FootballDrive{M.A{}, down, to_go, sa, sb}, M.FieldGoal{}),
    M.step_football_play(M.FootballDrive{M.B{}, down, to_go, sa, sb}, M.FieldGoal{})
  ) == (
    M.FootballDrive{M.B{}, M.D1{}, 10n, 3n+sa, sb},
    M.FootballDrive{M.A{}, M.D1{}, 10n, sa, 3n+sb}
  ) : M.FootballDrive & M.FootballDrive}

law football_safety_adds_two:
  for down: M.Down
  for to_go: Nat
  for +sa: Nat
  for +sb: Nat
  {(
    M.step_football_play(M.FootballDrive{M.A{}, down, to_go, sa, sb}, M.Safety{}),
    M.step_football_play(M.FootballDrive{M.B{}, down, to_go, sa, sb}, M.Safety{})
  ) == (
    M.FootballDrive{M.B{}, M.D1{}, 10n, sa, 2n+sb},
    M.FootballDrive{M.A{}, M.D1{}, 10n, 2n+sa, sb}
  ) : M.FootballDrive & M.FootballDrive}

# --- Basketball Laws (3) ---

law basketball_three_pointer_adds_three:
  for +sc: Nat
  for +sa: Nat
  for +sb: Nat
  {(
    M.step_basketball(M.BasketballState{M.A{}, sc, sa, sb}, M.MadeShot{M.Three{}}),
    M.step_basketball(M.BasketballState{M.B{}, sc, sa, sb}, M.MadeShot{M.Three{}})
  ) == (
    M.BasketballState{M.B{}, 24n, 3n+sa, sb},
    M.BasketballState{M.A{}, 24n, sa, 3n+sb}
  ) : M.BasketballState & M.BasketballState}

law basketball_shot_clock_zero_flips_possession:
  for +poss: M.Team
  for +sc: Nat
  for +sec: Nat
  for sa: Nat
  for sb: Nat
  for h: {Nat.is_le(sc, sec) == True{} : Bool}
  {M.step_basketball(M.BasketballState{poss, sc, sa, sb}, M.TickClock{sec}) == M.BasketballState{M.flip_team(poss), 24n, sa, sb} : M.BasketballState}

law basketball_possession_flip_involutive:
  for +poss: M.Team
  for +sc: Nat
  for sa: Nat
  for sb: Nat
  {M.step_basketball(M.step_basketball(M.BasketballState{poss, sc, sa, sb}, M.TickClock{sc}), M.TickClock{24n}) == M.BasketballState{poss, 24n, sa, sb} : M.BasketballState}

# --- Discrete Physics Bound Laws (2) ---

law physics_passive_bounce_non_amplifying:
  for +v_pre: Nat
  for +loss: Nat
  {M.passive_restitution_ok(v_pre, M.damped_bounce_vel(v_pre, loss)) == True{} : Bool}

law physics_bounce_sign_never_downward:
  for v: M.BounceSign
  {M.bounce_is_downward(M.bounce_sign(v)) == False{} : Bool}

law physics_net_clearance_requires_strict_above:
  for +net_h: Nat
  for +r: Nat
  {M.clears_net(net_h, 1n+r, net_h) == False{} : Bool}

# --- Tennis Serve-Box / Let & Pickleball NVZ Momentum Laws (A-02) (4) ---

law tennis_serve_let_preserves_fault_count:
  for +server: M.Team
  for +faults: Nat
  for live: Bool
  for pw: Maybe<&2, M.Team>
  {M.step_tennis_serve(M.TServeState{server, faults, live, pw}, M.TServeLet{}) == M.TServeState{server, faults, False{}, None{}} : M.TennisServeState}

law tennis_double_fault_awards_receiver_and_resets:
  for +server: M.Team
  for live: Bool
  for pw: Maybe<&2, M.Team>
  {M.step_tennis_serve(M.step_tennis_serve(M.TServeState{server, 0n, live, pw}, M.TServeFault{}), M.TServeFault{}) == M.TServeState{server, 0n, False{}, Some{M.flip_team(server)}} : M.TennisServeState}

law pickleball_nvz_momentum_carry_in_faults_volleyer:
  for +t: M.Team
  {M.step_pickle_nvz_momentum(M.MomentumPending{t}, M.NvzStepIn{t}) == M.NvzFaultAwarded{M.flip_team(t)} : M.NvzMomentumResult}

law pickleball_nvz_entry_without_volley_momentum_is_legal:
  for t: M.Team
  {M.step_pickle_nvz_momentum(M.MomentumClear{}, M.NvzStepIn{t}) == M.NvzPlayContinues{M.MomentumClear{}} : M.NvzMomentumResult}

# --- Team-Sport Multi-Body Physics & Rules Laws (A-04) (6) ---

law soccer_offside_own_half_never_offside:
  for ahead_ball: Bool
  for ahead_def: Bool
  {M.soccer_is_offside(False{}, ahead_ball, ahead_def) == False{} : Bool}

law soccer_offside_behind_ball_never_offside:
  for in_opp_half: Bool
  for ahead_def: Bool
  {M.soccer_is_offside(in_opp_half, False{}, ahead_def) == False{} : Bool}

law football_incomplete_fourth_down_flips_possession:
  for +poss: M.Team
  for +to_go: Nat
  for sa: Nat
  for sb: Nat
  {M.step_football_play(M.FootballDrive{poss, M.D4{}, to_go, sa, sb}, M.IncompletePass{}) == M.FootballDrive{M.flip_team(poss), M.D1{}, 10n, sa, sb} : M.FootballDrive}

law basketball_off_rebound_clock_at_least_14:
  for +poss: M.Team
  for +sc: Nat
  for sa: Nat
  for sb: Nat
  {Nat.is_ge(M.bball_shot_clock(M.step_basketball(M.BasketballState{poss, sc, sa, sb}, M.OffRebound{})), 14n) == True{} : Bool}

law basketball_def_rebound_flips_and_resets_24:
  for +poss: M.Team
  for +sc: Nat
  for sa: Nat
  for sb: Nat
  {M.step_basketball(M.BasketballState{poss, sc, sa, sb}, M.DefRebound{}) == M.BasketballState{M.flip_team(poss), 24n, sa, sb} : M.BasketballState}

law team_collision_separation_non_overlapping:
  for +dist: Nat
  for +min_dist: Nat
  {Nat.is_ge(M.separate_gap(dist, min_dist), min_dist) == True{} : Bool}
