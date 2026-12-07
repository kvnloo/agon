import Base
import ./model.bend as M

# ============================================================================
# Agon — Formal Laws (Bend 2.0.40)
# 50 machine-checked laws across Shared Kernel + 8 Sports + Physics + Team Laws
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

# --- Community Sports Pack #1 Laws: Padel (FIP), Table Tennis (ITTF), Volleyball (FIVB) (A-06) (11) ---

law padel_direct_wall_before_bounce_faults_hitter:
  for +h: M.Team
  {M.step_padel_rally(M.PRallyLive{h, False{}}, M.POppGlassHit{}) == M.PRallyPoint{M.flip_team(h)} : M.PadelRallyState}

law padel_wall_after_ground_bounce_keeps_rally_live:
  for +h: M.Team
  {M.step_padel_rally(M.PRallyLive{h, True{}}, M.POppGlassHit{}) == M.PRallyLive{h, True{}} : M.PadelRallyState}

law padel_golden_point_deuce_wins_immediately:
  for +t: M.Team
  {M.step_padel_golden_point(M.PGameLive{M.Forty{}, M.Forty{}}, t) == M.PGameOver{t} : M.PadelGame}

law padel_game_over_absorbing:
  for w: M.Team
  for scorer: M.Team
  {M.step_padel_golden_point(M.PGameOver{w}, scorer) == M.PGameOver{w} : M.PadelGame}

law table_tennis_deuce_alternates_every_point:
  for +a: Nat
  for +b: Nat
  for +srv: M.Team
  for +sl: Nat
  {(
    M.step_table_tennis(M.TTState{M.TTLive{}, 10n+a, 10n+b, srv, sl}, M.TTPoint{M.A{}}),
    M.step_table_tennis(M.TTState{M.TTLive{}, 10n+a, 10n+b, srv, sl}, M.TTPoint{M.B{}})
  ) == (
    M.TTState{M.TTLive{}, 11n+a, 10n+b, M.flip_team(srv), 1n},
    M.TTState{M.TTLive{}, 10n+a, 11n+b, M.flip_team(srv), 1n}
  ) : M.TTState & M.TTState}

law table_tennis_service_let_preserves_state:
  for +sa: Nat
  for +sb: Nat
  for +srv: M.Team
  for +sl: Nat
  {M.step_table_tennis(M.TTState{M.TTLive{}, sa, sb, srv, sl}, M.TTServiceLet{}) == M.TTState{M.TTLive{}, sa, sb, srv, sl} : M.TTState}

law table_tennis_match_over_absorbing:
  for w: M.Team
  for +sa: Nat
  for +sb: Nat
  for +srv: M.Team
  for +sl: Nat
  for ev: M.TTEvent
  {M.step_table_tennis(M.TTState{M.TTOver{w}, sa, sb, srv, sl}, ev) == M.TTState{M.TTOver{w}, sa, sb, srv, sl} : M.TTState}

law volleyball_fourth_touch_faults_and_awards_opponent:
  for +sa: Nat
  for +sb: Nat
  for +srv: M.Team
  for +active: M.Team
  {M.step_volleyball(M.VBState{M.VBLive{}, sa, sb, srv, active, 3n}, M.VBTeamTouch{}) == M.vb_award_point(M.flip_team(active), sa, sb) : M.VBState}

law volleyball_block_preserves_zero_team_touches:
  for +sa: Nat
  for +sb: Nat
  for +srv: M.Team
  for +active: M.Team
  for touches: Nat
  {M.step_volleyball(M.VBState{M.VBLive{}, sa, sb, srv, active, touches}, M.VBBlockTouch{}) == M.VBState{M.VBLive{}, sa, sb, srv, active, 0n} : M.VBState}

law volleyball_net_crossing_flips_side_and_resets_touches:
  for +sa: Nat
  for +sb: Nat
  for +srv: M.Team
  for +active: M.Team
  for touches: Nat
  {M.step_volleyball(M.VBState{M.VBLive{}, sa, sb, srv, active, touches}, M.VBCrossNet{}) == M.VBState{M.VBLive{}, sa, sb, srv, M.flip_team(active), 0n} : M.VBState}

law volleyball_match_over_absorbing:
  for w: M.Team
  for +sa: Nat
  for +sb: Nat
  for +srv: M.Team
  for +active: M.Team
  for touches: Nat
  for ev: M.VBEvent
  {M.step_volleyball(M.VBState{M.VBOver{w}, sa, sb, srv, active, touches}, ev) == M.VBState{M.VBOver{w}, sa, sb, srv, active, touches} : M.VBState}

# --- Extended Multi-Sport Edge-Case Laws (5) ---

law table_tennis_pre_deuce_first_serve_keeps_server:
  for +sa: Nat
  for +sb: Nat
  for +srv: M.Team
  for h: {M.tt_deuce_active(1n+sa, sb) == False{} : Bool}
  {M.step_table_tennis(M.TTState{M.TTLive{}, sa, sb, srv, 2n}, M.TTPoint{M.A{}}) == M.TTState{M.TTLive{}, 1n+sa, sb, srv, 1n} : M.TTState}

law basketball_shot_clock_non_expired_decrements:
  for +poss: M.Team
  for +sc: Nat
  for +sec: Nat
  for sa: Nat
  for sb: Nat
  for h: {Nat.is_le(sc, sec) == False{} : Bool}
  {M.step_basketball(M.BasketballState{poss, sc, sa, sb}, M.TickClock{sec}) == M.BasketballState{poss, Nat.sub(sc, sec), sa, sb} : M.BasketballState}

law pickleball_nvz_opponent_step_in_preserves_volleyer_momentum:
  for +t: M.Team
  {M.step_pickle_nvz_momentum(M.MomentumPending{t}, M.NvzStepIn{M.flip_team(t)}) == M.NvzPlayContinues{M.MomentumPending{t}} : M.NvzMomentumResult}

law padel_own_mesh_hit_faults_hitter:
  for +h: M.Team
  for bounced_opp: Bool
  {M.step_padel_rally(M.PRallyLive{h, bounced_opp}, M.POwnMeshHit{}) == M.PRallyPoint{M.flip_team(h)} : M.PadelRallyState}

law volleyball_three_touches_stay_live:
  for +sa: Nat
  for +sb: Nat
  for +srv: M.Team
  for +active: M.Team
  {M.step_volleyball(M.step_volleyball(M.step_volleyball(M.VBState{M.VBLive{}, sa, sb, srv, active, 0n}, M.VBTeamTouch{}), M.VBTeamTouch{}), M.VBTeamTouch{}) == M.VBState{M.VBLive{}, sa, sb, srv, active, 3n} : M.VBState}

# --- Community Sports Pack #2 Laws: Badminton (BWF), Baseball (MLB), Golf (USGA) (A-09) (10) ---

law badminton_cap_30_wins_at_29_29:
  for +srv: M.Team
  {(
    M.step_badminton(M.BdmState{M.BdmLive{}, 29n, 29n, srv}, M.BdmPoint{M.A{}}),
    M.step_badminton(M.BdmState{M.BdmLive{}, 29n, 29n, srv}, M.BdmPoint{M.B{}})
  ) == (
    M.BdmState{M.BdmOver{M.A{}}, 30n, 29n, M.A{}},
    M.BdmState{M.BdmOver{M.B{}}, 29n, 30n, M.B{}}
  ) : M.BdmState & M.BdmState}

law badminton_deuce_20_20_stays_live_at_21_20:
  for +srv: M.Team
  {M.step_badminton(M.BdmState{M.BdmLive{}, 20n, 20n, srv}, M.BdmPoint{M.A{}}) == M.BdmState{M.BdmLive{}, 21n, 20n, M.A{}} : M.BdmState}

law badminton_service_let_preserves_state:
  for +sa: Nat
  for +sb: Nat
  for +srv: M.Team
  {M.step_badminton(M.BdmState{M.BdmLive{}, sa, sb, srv}, M.BdmServiceLet{}) == M.BdmState{M.BdmLive{}, sa, sb, srv} : M.BdmState}

law badminton_match_over_absorbing:
  for w: M.Team
  for +sa: Nat
  for +sb: Nat
  for +srv: M.Team
  for ev: M.BdmEvent
  {M.step_badminton(M.BdmState{M.BdmOver{w}, sa, sb, srv}, ev) == M.BdmState{M.BdmOver{w}, sa, sb, srv} : M.BdmState}

law baseball_two_strike_foul_never_strikes_out:
  for balls: Nat
  for outs: Nat
  for walks: Nat
  {M.step_baseball(M.BsbCount{balls, 2n, outs, walks}, M.BsbFoul{}) == M.BsbCount{balls, 2n, outs, walks} : M.BsbCount}

law baseball_third_strike_records_out_and_resets_count:
  for balls: Nat
  for outs: Nat
  for walks: Nat
  {M.step_baseball(M.BsbCount{balls, 2n, outs, walks}, M.BsbStrike{}) == M.BsbCount{0n, 0n, 1n+outs, walks} : M.BsbCount}

law baseball_four_balls_walks_and_resets_count:
  for strikes: Nat
  for outs: Nat
  for walks: Nat
  {M.step_baseball(M.BsbCount{3n, strikes, outs, walks}, M.BsbBall{}) == M.BsbCount{0n, 0n, outs, 1n+walks} : M.BsbCount}

law golf_match_play_dormie_win_clinches_immediately:
  for +lt: M.Team
  for +rem: Nat
  {M.step_golf_match(M.GolfMatchState{M.GolfLive{}, lt, rem, 1n+rem}, M.GolfHoleWon{lt}) == M.GolfMatchState{M.GolfOver{lt}, lt, 1n+rem, rem} : M.GolfMatchState}

law golf_penalty_increases_strokes_strictly:
  for +strokes: Nat
  for +extra: Nat
  {Nat.is_ge(M.golf_apply_penalty(strokes, 1n+extra), 1n+strokes) == True{} : Bool}

law golf_match_over_absorbing:
  for w: M.Team
  for +lt: M.Team
  for +lead: Nat
  for +rem: Nat
  for ev: M.GolfMatchEvent
  {M.step_golf_match(M.GolfMatchState{M.GolfOver{w}, lt, lead, rem}, ev) == M.GolfMatchState{M.GolfOver{w}, lt, lead, rem} : M.GolfMatchState}
