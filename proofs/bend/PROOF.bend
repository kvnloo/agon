import Base
import ./model.bend as M
import ./LAWS.bend as L

# ============================================================================
# Helper Lemmas for Nat Inequalities (Structural Induction)
# ============================================================================

def nat_le_refl(+n: Nat) -> {Nat.is_le(n, n) == True{} : Bool}:
  match n:
    case 0n:
      {==}
    case 1n+p:
      nat_le_refl(p)

def bool_disc(b: Bool) -> Type:
  match b:
    case False{}:
      Unit
    case True{}:
      Empty

def bool_false_ne_true(h: {False{} == True{} : Bool}) -> Empty:
  %h : bool_disc(_)
  Unit{}

def nat_le_step_impossible(ap: Nat, h: {False{} == True{} : Bool}) -> {Nat.is_le(1n+ap, 1n) == True{} : Bool}:
  Empty.absurd({Nat.is_le(1n+ap, 1n) == True{} : Bool}, bool_false_ne_true(h))

def nat_le_step(+a: Nat, +b: Nat, h: {Nat.is_le(a, b) == True{} : Bool}) -> {Nat.is_le(a, 1n+b) == True{} : Bool}:
  match a b:
    case 0n _:
      {==}
    case 1n+ap 0n:
      nat_le_step_impossible(ap, h)
    case 1n+ap 1n+bp:
      nat_le_step(ap, bp, h)

def nat_sub_le(+a: Nat, +b: Nat) -> {Nat.is_le(Nat.sub(a, b), a) == True{} : Bool}:
  match a b:
    case 0n _:
      {==}
    case 1n+ap 0n:
      nat_le_refl(ap)
    case 1n+ap 1n+bp:
      nat_le_step(Nat.sub(ap, bp), ap, nat_sub_le(ap, bp))

# ============================================================================
# Proofs of All 50 Formal Laws in LAWS.bend
# ============================================================================

# --- Shared Sport-Blind Lifecycle ---

def L.terminal_contest_absorbed(w, sa, sb, turn, ev):
  {==}

def L.over_has_one_winner(w, sa, sb, turn):
  {==}

def L.live_has_no_winner(sa, sb, turn):
  {==}

def L.team_flip_involutive(t):
  match t:
    case M.A{}:
      {==}
    case M.B{}:
      {==}

def L.let_keeps_live_game(sa, sb, turn):
  {==}

def L.dead_keeps_live_game(sa, sb, turn):
  {==}

# --- Pickleball 2026 (USAPA 2026) ---

def L.pickleball_side_out_receiving_keeps_score(
  sets_to_win, sets_a, sets_b, score_a, score_b,
  serving_team, server_id, slot, target, margin
):
  match serving_team slot:
    case M.A{} M.FirstServer{}:
      {==}
    case M.A{} M.SecondServer{}:
      {==}
    case M.B{} M.FirstServer{}:
      {==}
    case M.B{} M.SecondServer{}:
      {==}

def L.pickleball_match_over_absorbing(
  w, mode, sets_to_win, sets_a, sets_b, score_a, score_b,
  serving_team, server_id, slot, target, margin, winner
):
  {==}

def L.pickleball_player_flip_involutive(p):
  match p:
    case M.P1{}:
      {==}
    case M.P2{}:
      {==}

# --- Tennis (ITF) ---

def L.tennis_game_over_absorbing(w, scorer):
  {==}

def L.tennis_deuce_ad_return_to_deuce(t):
  match t:
    case M.A{}:
      {==}
    case M.B{}:
      {==}

# --- Soccer ---

def L.soccer_fulltime_absorbing(ga, gb, ev):
  {==}

def L.soccer_goal_increments_exactly_one(ga, gb):
  {==}

# --- American Football ---

def L.football_fourth_down_turnover_flips_possession(poss, to_go, yards, sa, sb, h):
  %Equal.sym(Bool, Nat.is_ge(yards, to_go), False{}, h) : {M.football_gain_step(_, poss, M.D4{}, to_go, yards, sa, sb) == M.FootballDrive{M.flip_team(poss), M.D1{}, 10n, sa, sb} : M.FootballDrive}
  {==}

def L.football_touchdown_adds_six(down, to_go, sa, sb):
  {==}

def L.football_first_down_resets_to_d1(poss, down, to_go, yards, sa, sb, h):
  %Equal.sym(Bool, Nat.is_ge(yards, to_go), True{}, h) : {M.football_gain_step(_, poss, down, to_go, yards, sa, sb) == M.FootballDrive{poss, M.D1{}, 10n, sa, sb} : M.FootballDrive}
  {==}

def L.football_field_goal_adds_three(down, to_go, sa, sb):
  {==}

def L.football_safety_adds_two(down, to_go, sa, sb):
  {==}

# --- Basketball ---

def L.basketball_three_pointer_adds_three(sc, sa, sb):
  {==}

def L.basketball_shot_clock_zero_flips_possession(poss, sc, sec, sa, sb, h):
  %Equal.sym(Bool, Nat.is_le(sc, sec), True{}, h) : {M.bball_clock_step(_, poss, Nat.sub(sc, sec), sa, sb) == M.BasketballState{M.flip_team(poss), 24n, sa, sb} : M.BasketballState}
  {==}

def L.basketball_possession_flip_involutive(poss, sc, sa, sb):
  match poss:
    case M.A{}:
      %Equal.sym(Bool, Nat.is_le(sc, sc), True{}, nat_le_refl(sc)) : {M.step_basketball(M.bball_clock_step(_, M.A{}, Nat.sub(sc, sc), sa, sb), M.TickClock{24n}) == M.BasketballState{M.A{}, 24n, sa, sb} : M.BasketballState}
      {==}
    case M.B{}:
      %Equal.sym(Bool, Nat.is_le(sc, sc), True{}, nat_le_refl(sc)) : {M.step_basketball(M.bball_clock_step(_, M.B{}, Nat.sub(sc, sc), sa, sb), M.TickClock{24n}) == M.BasketballState{M.B{}, 24n, sa, sb} : M.BasketballState}
      {==}

# --- Discrete Physics Bounds ---

def L.physics_passive_bounce_non_amplifying(v_pre, loss):
  nat_sub_le(v_pre, loss)

def L.physics_bounce_sign_never_downward(v):
  match v:
    case M.Downward{}:
      {==}
    case M.Upward{}:
      {==}
    case M.ZeroVel{}:
      {==}

def nat_ge_add_succ_false(+n: Nat, +r: Nat) -> {Nat.is_ge(n, Nat.add(n, 1n+r)) == False{} : Bool}:
  match n:
    case 0n:
      {==}
    case 1n+np:
      nat_ge_add_succ_false(np, r)

def L.physics_net_clearance_requires_strict_above(net_h, r):
  nat_ge_add_succ_false(net_h, r)

# --- Tennis Serve-Box / Let & Pickleball NVZ Momentum (A-02) ---

def L.tennis_serve_let_preserves_fault_count(server, faults, live, pw):
  {==}

def L.tennis_double_fault_awards_receiver_and_resets(server, live, pw):
  {==}

def L.pickleball_nvz_momentum_carry_in_faults_volleyer(t):
  match t:
    case M.A{}:
      {==}
    case M.B{}:
      {==}

def L.pickleball_nvz_entry_without_volley_momentum_is_legal(t):
  {==}

# --- Team-Sport Multi-Body Physics & Rules Proofs (A-04) ---

def nat_ge_refl(+n: Nat) -> {Nat.is_ge(n, n) == True{} : Bool}:
  match n:
    case 0n:
      {==}
    case 1n+p:
      nat_ge_refl(p)

def nat_max_ge_right(+a: Nat, +b: Nat) -> {Nat.is_ge(M.nat_max(a, b), b) == True{} : Bool}:
  match a b:
    case 0n y:
      nat_ge_refl(y)
    case 1n+ap 0n:
      {==}
    case 1n+ap 1n+bp:
      nat_max_ge_right(ap, bp)

def L.soccer_offside_own_half_never_offside(ahead_ball, ahead_def):
  {==}

def L.soccer_offside_behind_ball_never_offside(in_opp_half, ahead_def):
  match in_opp_half:
    case False{}:
      {==}
    case True{}:
      {==}

def L.football_incomplete_fourth_down_flips_possession(poss, to_go, sa, sb):
  {==}

def L.basketball_off_rebound_clock_at_least_14(poss, sc, sa, sb):
  nat_max_ge_right(sc, 14n)

def L.basketball_def_rebound_flips_and_resets_24(poss, sc, sa, sb):
  {==}

def L.team_collision_separation_non_overlapping(dist, min_dist):
  nat_max_ge_right(dist, min_dist)

# --- Community Sports Pack #1 Proofs (A-06) ---

def L.padel_direct_wall_before_bounce_faults_hitter(h):
  {==}

def L.padel_wall_after_ground_bounce_keeps_rally_live(h):
  {==}

def L.padel_golden_point_deuce_wins_immediately(t):
  match t:
    case M.A{}:
      {==}
    case M.B{}:
      {==}

def L.padel_game_over_absorbing(w, scorer):
  {==}

def L.table_tennis_deuce_alternates_every_point(a, b, srv, sl):
  match a b:
    case 0n 0n:
      {==}
    case 0n 1n+_:
      {==}
    case 1n+_ 0n:
      {==}
    case 1n+_ 1n+_:
      {==}

def L.table_tennis_service_let_preserves_state(sa, sb, srv, sl):
  {==}

def L.table_tennis_match_over_absorbing(w, sa, sb, srv, sl, ev):
  {==}

def L.volleyball_fourth_touch_faults_and_awards_opponent(sa, sb, srv, active):
  {==}

def L.volleyball_block_preserves_zero_team_touches(sa, sb, srv, active, touches):
  {==}

def L.volleyball_net_crossing_flips_side_and_resets_touches(sa, sb, srv, active, touches):
  {==}

def L.volleyball_match_over_absorbing(w, sa, sb, srv, active, touches, ev):
  {==}

# --- Extended Multi-Sport Edge-Case Proofs (5) ---

def tt_pre_deuce_pack(+d: Bool, +sa: Nat, +sb: Nat, +srv: M.Team) -> M.TTState:
  M.TTState{M.TTLive{}, 1n+sa, sb, M.tt_next_server(d, srv, 2n), M.tt_next_serves_left(d, 2n)}

def L.table_tennis_pre_deuce_first_serve_keeps_server(sa, sb, srv, h):
  %Equal.sym(Bool, M.tt_deuce_active(1n+sa, sb), False{}, h) : {tt_pre_deuce_pack(_, sa, sb, srv) == M.TTState{M.TTLive{}, 1n+sa, sb, srv, 1n} : M.TTState}
  {==}

def L.basketball_shot_clock_non_expired_decrements(poss, sc, sec, sa, sb, h):
  %Equal.sym(Bool, Nat.is_le(sc, sec), False{}, h) : {M.bball_clock_step(_, poss, Nat.sub(sc, sec), sa, sb) == M.BasketballState{poss, Nat.sub(sc, sec), sa, sb} : M.BasketballState}
  {==}

def L.pickleball_nvz_opponent_step_in_preserves_volleyer_momentum(t):
  match t:
    case M.A{}:
      {==}
    case M.B{}:
      {==}

def L.padel_own_mesh_hit_faults_hitter(h, bounced_opp):
  {==}

def L.volleyball_three_touches_stay_live(sa, sb, srv, active):
  {==}

# --- Community Sports Pack #2 Proofs (A-09) ---

def L.badminton_cap_30_wins_at_29_29(srv):
  {==}

def L.badminton_deuce_20_20_stays_live_at_21_20(srv):
  {==}

def L.badminton_service_let_preserves_state(sa, sb, srv):
  {==}

def L.badminton_match_over_absorbing(w, sa, sb, srv, ev):
  {==}

def L.baseball_two_strike_foul_never_strikes_out(balls, outs, walks):
  {==}

def L.baseball_third_strike_records_out_and_resets_count(balls, outs, walks):
  {==}

def L.baseball_four_balls_walks_and_resets_count(strikes, outs, walks):
  {==}

def L.golf_match_play_dormie_win_clinches_immediately(lt, rem):
  match lt:
    case M.A{}:
      %Equal.sym(Bool, Nat.is_ge(rem, rem), True{}, nat_ge_refl(rem)) : {M.golf_clinch_check(_, M.A{}, 1n+rem, rem) == M.GolfMatchState{M.GolfOver{M.A{}}, M.A{}, 1n+rem, rem} : M.GolfMatchState}
      {==}
    case M.B{}:
      %Equal.sym(Bool, Nat.is_ge(rem, rem), True{}, nat_ge_refl(rem)) : {M.golf_clinch_check(_, M.B{}, 1n+rem, rem) == M.GolfMatchState{M.GolfOver{M.B{}}, M.B{}, 1n+rem, rem} : M.GolfMatchState}
      {==}

def golf_pen_lemma(+strokes: Nat, +extra: Nat) -> {Nat.is_ge(Nat.add(strokes, 1n+extra), 1n+strokes) == True{} : Bool}:
  match strokes:
    case 0n:
      match extra:
        case 0n:
          {==}
        case 1n+_:
          {==}
    case 1n+p:
      golf_pen_lemma(p, extra)

def L.golf_penalty_increases_strokes_strictly(strokes, extra):
  golf_pen_lemma(strokes, extra)

def L.golf_match_over_absorbing(w, lt, lead, rem, ev):
  {==}
