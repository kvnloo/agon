import Base

# ============================================================================
# Agon — Formal Transition Models (Bend 2.0.40)
# Covers:
#   0. Sport-Blind Lifecycle Kernel
#   1. Pickleball 2026 (Side-Out + Rally + explicit PlayerId + bestOf sets)
#   2. Tennis (ITF) (0/15/30/40/Deuce/Ad)
#   3. Soccer (FirstHalf / SecondHalf / FullTime)
#   4. American Football (4 Downs, 1st Down Reset, Turnover on Downs, TD/FG/Safety)
#   5. Basketball (2pt/3pt/FT, 24s Shot Clock Violation)
#   6. Discrete Physics Bounds (Passive Bounce Non-Amplification & Net Clearance)
# ============================================================================

# --- 0. Shared Sport-Blind Lifecycle Kernel ---

type Team is Data:
  A{}
  B{}

def flip_team(t: Team) -> Team:
  match t:
    case A{}:
      B{}
    case B{}:
      A{}

def team_eq(x: Team, y: Team) -> Bool:
  match x y:
    case A{} A{}:
      True{}
    case B{} B{}:
      True{}
    case _ _:
      False{}

type Phase is Data:
  Live{}
  Over{winner: Team}

type Contest is Data:
  Contest{phase: Phase, score_a: Nat, score_b: Nat, turn: Team}

type ContestEvent is Data:
  PointFor{team: Team}
  Let{}
  Dead{}

def contest_winner(c: Contest) -> Maybe<&2, Team>:
  match c:
    case Contest{phase, score_a, score_b, turn}:
      match phase:
        case Live{}:
          None{}
        case Over{w}:
          Some{w}

def contest_is_live(c: Contest) -> Bool:
  match c:
    case Contest{phase, score_a, score_b, turn}:
      match phase:
        case Live{}:
          True{}
        case Over{w}:
          False{}

def step_contest(c: Contest, ev: ContestEvent) -> Contest:
  match c:
    case Contest{phase, score_a, score_b, turn}:
      match phase:
        case Over{w}:
          Contest{Over{w}, score_a, score_b, turn}
        case Live{}:
          match ev:
            case Let{}:
              Contest{Live{}, score_a, score_b, turn}
            case Dead{}:
              Contest{Live{}, score_a, score_b, turn}
            case PointFor{t}:
              match t:
                case A{}:
                  Contest{Live{}, 1n+score_a, score_b, turn}
                case B{}:
                  Contest{Live{}, score_a, 1n+score_b, turn}

# --- 1. Pickleball 2026 (USAPA 2026: explicit PlayerId + Rally + bestOf) ---

type PlayerId is Data:
  P1{}
  P2{}

def flip_player(p: PlayerId) -> PlayerId:
  match p:
    case P1{}:
      P2{}
    case P2{}:
      P1{}

type ScoringMode is Data:
  SideOut{}
  Rally{}

type ServerSlot is Data:
  FirstServer{}
  SecondServer{}

type PickleMatchPhase is Data:
  PMatchLive{}
  PMatchOver{winner: Team}

type PickleState is Data:
  PickleState{
    phase: PickleMatchPhase,
    mode: ScoringMode,
    sets_to_win: Nat,
    sets_a: Nat,
    sets_b: Nat,
    score_a: Nat,
    score_b: Nat,
    serving_team: Team,
    server_id: PlayerId,
    slot: ServerSlot,
    target: Nat,
    margin: Nat
  }

type PickleFault is Data:
  RallyFault{offender: Team}
  NetPostOut{offender: Team}
  OwnEndReturnFault{offender: Team}
  ConsecutivePartnerHit{offender: Team}

def pickle_fault_winner(f: PickleFault) -> Team:
  match f:
    case RallyFault{offender}:
      flip_team(offender)
    case NetPostOut{offender}:
      flip_team(offender)
    case OwnEndReturnFault{offender}:
      flip_team(offender)
    case ConsecutivePartnerHit{offender}:
      flip_team(offender)

def pickle_set_won(+my_score: Nat, +opp_score: Nat, target: Nat, margin: Nat) -> Bool:
  Bool.and(Nat.is_ge(my_score, target), Nat.is_ge(Nat.sub(my_score, opp_score), margin))

def pickle_finish_or_continue_a(
  won_set: Bool,
  won_match: Bool,
  mode: ScoringMode,
  sets_to_win: Nat,
  sets_a: Nat,
  sets_b: Nat,
  new_sa: Nat,
  new_sb: Nat,
  serving_team: Team,
  server_id: PlayerId,
  slot: ServerSlot,
  target: Nat,
  margin: Nat
) -> PickleState:
  match won_set:
    case True{}:
      match won_match:
        case True{}:
          PickleState{PMatchOver{A{}}, mode, sets_to_win, 1n+sets_a, sets_b, 0n, 0n, serving_team, server_id, slot, target, margin}
        case False{}:
          PickleState{PMatchLive{}, mode, sets_to_win, 1n+sets_a, sets_b, 0n, 0n, B{}, P1{}, FirstServer{}, target, margin}
    case False{}:
      PickleState{PMatchLive{}, mode, sets_to_win, sets_a, sets_b, new_sa, new_sb, serving_team, server_id, slot, target, margin}

def pickle_finish_or_continue_b(
  won_set: Bool,
  won_match: Bool,
  mode: ScoringMode,
  sets_to_win: Nat,
  sets_a: Nat,
  sets_b: Nat,
  new_sa: Nat,
  new_sb: Nat,
  serving_team: Team,
  server_id: PlayerId,
  slot: ServerSlot,
  target: Nat,
  margin: Nat
) -> PickleState:
  match won_set:
    case True{}:
      match won_match:
        case True{}:
          PickleState{PMatchOver{B{}}, mode, sets_to_win, sets_a, 1n+sets_b, 0n, 0n, serving_team, server_id, slot, target, margin}
        case False{}:
          PickleState{PMatchLive{}, mode, sets_to_win, sets_a, 1n+sets_b, 0n, 0n, A{}, P1{}, FirstServer{}, target, margin}
    case False{}:
      PickleState{PMatchLive{}, mode, sets_to_win, sets_a, sets_b, new_sa, new_sb, serving_team, server_id, slot, target, margin}

def pickle_apply_set_or_score(
  scorer: Team,
  mode: ScoringMode,
  +sets_to_win: Nat,
  +sets_a: Nat,
  +sets_b: Nat,
  +new_sa: Nat,
  +new_sb: Nat,
  serving_team: Team,
  server_id: PlayerId,
  slot: ServerSlot,
  +target: Nat,
  +margin: Nat
) -> PickleState:
  match scorer:
    case A{}:
      pickle_finish_or_continue_a(
        pickle_set_won(new_sa, new_sb, target, margin),
        Nat.is_ge(1n+sets_a, sets_to_win),
        mode, sets_to_win, sets_a, sets_b, new_sa, new_sb,
        serving_team, server_id, slot, target, margin
      )
    case B{}:
      pickle_finish_or_continue_b(
        pickle_set_won(new_sb, new_sa, target, margin),
        Nat.is_ge(1n+sets_b, sets_to_win),
        mode, sets_to_win, sets_a, sets_b, new_sa, new_sb,
        serving_team, server_id, slot, target, margin
      )

def pickle_sideout_branch(
  serving_won: Bool,
  +winner: Team,
  slot: ServerSlot,
  +sets_to_win: Nat,
  +sets_a: Nat,
  +sets_b: Nat,
  +score_a: Nat,
  +score_b: Nat,
  +serving_team: Team,
  server_id: PlayerId,
  +target: Nat,
  +margin: Nat
) -> PickleState:
  match serving_won:
    case True{}:
      match winner:
        case A{}:
          pickle_apply_set_or_score(A{}, SideOut{}, sets_to_win, sets_a, sets_b, 1n+score_a, score_b, serving_team, server_id, slot, target, margin)
        case B{}:
          pickle_apply_set_or_score(B{}, SideOut{}, sets_to_win, sets_a, sets_b, score_a, 1n+score_b, serving_team, server_id, slot, target, margin)
    case False{}:
      match slot:
        case FirstServer{}:
          PickleState{PMatchLive{}, SideOut{}, sets_to_win, sets_a, sets_b, score_a, score_b, serving_team, flip_player(server_id), SecondServer{}, target, margin}
        case SecondServer{}:
          PickleState{PMatchLive{}, SideOut{}, sets_to_win, sets_a, sets_b, score_a, score_b, flip_team(serving_team), P1{}, FirstServer{}, target, margin}

def step_pickle_rally(+st: PickleState, +winner: Team) -> PickleState:
  match st:
    case PickleState{phase, mode, sets_to_win, sets_a, sets_b, score_a, score_b, serving_team, server_id, slot, target, margin}:
      match phase:
        case PMatchOver{w}:
          PickleState{PMatchOver{w}, mode, sets_to_win, sets_a, sets_b, score_a, score_b, serving_team, server_id, slot, target, margin}
        case PMatchLive{}:
          match mode:
            case SideOut{}:
              pickle_sideout_branch(
                team_eq(winner, serving_team),
                winner, slot,
                sets_to_win, sets_a, sets_b, score_a, score_b,
                serving_team, server_id, target, margin
              )
            case Rally{}:
              match winner:
                case A{}:
                  pickle_apply_set_or_score(A{}, Rally{}, sets_to_win, sets_a, sets_b, 1n+score_a, score_b, A{}, server_id, FirstServer{}, target, margin)
                case B{}:
                  pickle_apply_set_or_score(B{}, Rally{}, sets_to_win, sets_a, sets_b, score_a, 1n+score_b, B{}, server_id, FirstServer{}, target, margin)

def pickle_score_a(st: PickleState) -> Nat:
  match st:
    case PickleState{phase, mode, sets_to_win, sets_a, sets_b, score_a, score_b, serving_team, server_id, slot, target, margin}:
      score_a

def pickle_score_b(st: PickleState) -> Nat:
  match st:
    case PickleState{phase, mode, sets_to_win, sets_a, sets_b, score_a, score_b, serving_team, server_id, slot, target, margin}:
      score_b

# --- 2. Tennis (ITF) ---

type TennisPts is Data:
  Love{}
  Fifteen{}
  Thirty{}
  Forty{}
  Ad{}

type TennisGame is Data:
  TGameLive{pts_a: TennisPts, pts_b: TennisPts}
  TGameOver{winner: Team}

def step_tennis_live_b(pb: TennisPts, pa: TennisPts) -> TennisGame:
  match pb:
    case Love{}:
      TGameLive{pa, Fifteen{}}
    case Fifteen{}:
      TGameLive{pa, Thirty{}}
    case Thirty{}:
      TGameLive{pa, Forty{}}
    case Forty{}:
      match pa:
        case Forty{}:
          TGameLive{Forty{}, Ad{}}
        case Ad{}:
          TGameLive{Forty{}, Forty{}}
        case Love{}:
          TGameOver{B{}}
        case Fifteen{}:
          TGameOver{B{}}
        case Thirty{}:
          TGameOver{B{}}
    case Ad{}:
      TGameOver{B{}}

def step_tennis_live(scorer: Team, pa: TennisPts, pb: TennisPts) -> TennisGame:
  match scorer:
    case A{}:
      match pa:
        case Love{}:
          TGameLive{Fifteen{}, pb}
        case Fifteen{}:
          TGameLive{Thirty{}, pb}
        case Thirty{}:
          TGameLive{Forty{}, pb}
        case Forty{}:
          match pb:
            case Forty{}:
              TGameLive{Ad{}, Forty{}}
            case Ad{}:
              TGameLive{Forty{}, Forty{}}
            case Love{}:
              TGameOver{A{}}
            case Fifteen{}:
              TGameOver{A{}}
            case Thirty{}:
              TGameOver{A{}}
        case Ad{}:
          TGameOver{A{}}
    case B{}:
      step_tennis_live_b(pb, pa)

def step_tennis_point(g: TennisGame, scorer: Team) -> TennisGame:
  match g:
    case TGameOver{w}:
      TGameOver{w}
    case TGameLive{pa, pb}:
      step_tennis_live(scorer, pa, pb)

# --- 3. Soccer ---

type SoccerHalf is Data:
  FirstHalf{}
  SecondHalf{}
  FullTime{}

type SoccerState is Data:
  SoccerState{half: SoccerHalf, goals_a: Nat, goals_b: Nat}

type SoccerEvent is Data:
  Goal{team: Team}
  AdvanceHalf{}

def step_soccer(s: SoccerState, ev: SoccerEvent) -> SoccerState:
  match s:
    case SoccerState{half, goals_a, goals_b}:
      match half:
        case FullTime{}:
          SoccerState{FullTime{}, goals_a, goals_b}
        case FirstHalf{}:
          match ev:
            case Goal{t}:
              match t:
                case A{}:
                  SoccerState{FirstHalf{}, 1n+goals_a, goals_b}
                case B{}:
                  SoccerState{FirstHalf{}, goals_a, 1n+goals_b}
            case AdvanceHalf{}:
              SoccerState{SecondHalf{}, goals_a, goals_b}
        case SecondHalf{}:
          match ev:
            case Goal{t}:
              match t:
                case A{}:
                  SoccerState{SecondHalf{}, 1n+goals_a, goals_b}
                case B{}:
                  SoccerState{SecondHalf{}, goals_a, 1n+goals_b}
            case AdvanceHalf{}:
              SoccerState{FullTime{}, goals_a, goals_b}

# --- 4. American Football ---

type Down is Data:
  D1{}
  D2{}
  D3{}
  D4{}

type FootballDrive is Data:
  FootballDrive{possession: Team, down: Down, to_go: Nat, score_a: Nat, score_b: Nat}

type FootballPlay is Data:
  GainYards{yards: Nat}
  IncompletePass{}
  Touchdown{}
  FieldGoal{}
  Safety{}

def football_incomplete_step(+poss: Team, d: Down, to_go: Nat, sa: Nat, sb: Nat) -> FootballDrive:
  match d:
    case D1{}:
      FootballDrive{poss, D2{}, to_go, sa, sb}
    case D2{}:
      FootballDrive{poss, D3{}, to_go, sa, sb}
    case D3{}:
      FootballDrive{poss, D4{}, to_go, sa, sb}
    case D4{}:
      FootballDrive{flip_team(poss), D1{}, 10n, sa, sb}

def football_gain_step(first_down: Bool, +poss: Team, d: Down, +to_go: Nat, +yards: Nat, sa: Nat, sb: Nat) -> FootballDrive:
  match first_down:
    case True{}:
      FootballDrive{poss, D1{}, 10n, sa, sb}
    case False{}:
      match d:
        case D1{}:
          FootballDrive{poss, D2{}, Nat.sub(to_go, yards), sa, sb}
        case D2{}:
          FootballDrive{poss, D3{}, Nat.sub(to_go, yards), sa, sb}
        case D3{}:
          FootballDrive{poss, D4{}, Nat.sub(to_go, yards), sa, sb}
        case D4{}:
          FootballDrive{flip_team(poss), D1{}, 10n, sa, sb}

def football_score_play(play: FootballPlay, +poss: Team, sa: Nat, sb: Nat) -> FootballDrive:
  match play poss:
    case Touchdown{} A{}:
      FootballDrive{B{}, D1{}, 10n, 6n+sa, sb}
    case Touchdown{} B{}:
      FootballDrive{A{}, D1{}, 10n, sa, 6n+sb}
    case FieldGoal{} A{}:
      FootballDrive{B{}, D1{}, 10n, 3n+sa, sb}
    case FieldGoal{} B{}:
      FootballDrive{A{}, D1{}, 10n, sa, 3n+sb}
    case Safety{} A{}:
      FootballDrive{B{}, D1{}, 10n, sa, 2n+sb}
    case Safety{} B{}:
      FootballDrive{A{}, D1{}, 10n, 2n+sa, sb}
    case GainYards{y} _:
      FootballDrive{poss, D1{}, 10n, sa, sb}
    case IncompletePass{} _:
      FootballDrive{poss, D1{}, 10n, sa, sb}

def step_football_play(st: FootballDrive, play: FootballPlay) -> FootballDrive:
  match st:
    case FootballDrive{+poss, down, +to_go, sa, sb}:
      match play:
        case GainYards{+yards}:
          football_gain_step(Nat.is_ge(yards, to_go), poss, down, to_go, yards, sa, sb)
        case IncompletePass{}:
          football_incomplete_step(poss, down, to_go, sa, sb)
        case Touchdown{}:
          football_score_play(Touchdown{}, poss, sa, sb)
        case FieldGoal{}:
          football_score_play(FieldGoal{}, poss, sa, sb)
        case Safety{}:
          football_score_play(Safety{}, poss, sa, sb)

# --- 5. Basketball ---

type ShotVal is Data:
  Two{}
  Three{}
  FreeThrow{}

def shot_points(v: ShotVal) -> Nat:
  match v:
    case Two{}:
      2n
    case Three{}:
      3n
    case FreeThrow{}:
      1n

type BasketballState is Data:
  BasketballState{possession: Team, shot_clock: Nat, score_a: Nat, score_b: Nat}

type BasketballEvent is Data:
  MadeShot{val: ShotVal}
  TickClock{sec: Nat}
  OffRebound{}
  DefRebound{}
  IllegalScreen{}

def nat_max(+a: Nat, +b: Nat) -> Nat:
  match a b:
    case 0n y:
      y
    case 1n+ap 0n:
      1n+ap
    case 1n+ap 1n+bp:
      1n+nat_max(ap, bp)

def bball_shot_clock(st: BasketballState) -> Nat:
  match st:
    case BasketballState{poss, sc, sa, sb}:
      sc

def bball_clock_step(expired: Bool, poss: Team, rem: Nat, sa: Nat, sb: Nat) -> BasketballState:
  match expired:
    case True{}:
      BasketballState{flip_team(poss), 24n, sa, sb}
    case False{}:
      BasketballState{poss, rem, sa, sb}

def bball_score_shot(v: ShotVal, poss: Team, sa: Nat, sb: Nat) -> BasketballState:
  match v poss:
    case Two{} A{}:
      BasketballState{B{}, 24n, 2n+sa, sb}
    case Three{} A{}:
      BasketballState{B{}, 24n, 3n+sa, sb}
    case FreeThrow{} A{}:
      BasketballState{B{}, 24n, 1n+sa, sb}
    case Two{} B{}:
      BasketballState{A{}, 24n, sa, 2n+sb}
    case Three{} B{}:
      BasketballState{A{}, 24n, sa, 3n+sb}
    case FreeThrow{} B{}:
      BasketballState{A{}, 24n, sa, 1n+sb}

def step_basketball(st: BasketballState, ev: BasketballEvent) -> BasketballState:
  match st:
    case BasketballState{poss, +sc, sa, sb}:
      match ev:
        case MadeShot{v}:
          bball_score_shot(v, poss, sa, sb)
        case TickClock{+sec}:
          bball_clock_step(Nat.is_le(sc, sec), poss, Nat.sub(sc, sec), sa, sb)
        case OffRebound{}:
          BasketballState{poss, nat_max(sc, 14n), sa, sb}
        case DefRebound{}:
          BasketballState{flip_team(poss), 24n, sa, sb}
        case IllegalScreen{}:
          BasketballState{flip_team(poss), 24n, sa, sb}

# --- 6. Discrete Physics Bound Model ---

type BounceSign is Data:
  Downward{}
  Upward{}
  ZeroVel{}

def bounce_sign(v: BounceSign) -> BounceSign:
  match v:
    case Downward{}:
      Upward{}
    case Upward{}:
      Upward{}
    case ZeroVel{}:
      ZeroVel{}

def bounce_is_downward(v: BounceSign) -> Bool:
  match v:
    case Downward{}:
      True{}
    case Upward{}:
      False{}
    case ZeroVel{}:
      False{}

def damped_bounce_vel(v_pre: Nat, loss: Nat) -> Nat:
  Nat.sub(v_pre, loss)

def passive_restitution_ok(v_pre: Nat, v_post: Nat) -> Bool:
  Nat.is_le(v_post, v_pre)

def clears_net(ball_y: Nat, ball_radius: Nat, net_h: Nat) -> Bool:
  Nat.is_ge(ball_y, Nat.add(net_h, ball_radius))

# --- 7. Tennis Serve-Box & 1st/2nd Serve / Let + Pickleball NVZ Momentum (A-02) ---

type TennisServeState is Data:
  TServeState{server: Team, faults: Nat, rally_live: Bool, point_winner: Maybe<&2, Team>}

type TennisServeEvent is Data:
  TServeValid{}
  TServeLet{}
  TServeFault{}

def tennis_serve_fault_step(+server: Team, faults: Nat) -> TennisServeState:
  match faults:
    case 0n:
      TServeState{server, 1n, False{}, None{}}
    case 1n+_:
      # Double fault awards point to receiver and resets serve_faults to 0.
      TServeState{server, 0n, False{}, Some{flip_team(server)}}

def step_tennis_serve(st: TennisServeState, ev: TennisServeEvent) -> TennisServeState:
  match st:
    case TServeState{+server, faults, rally_live, pw}:
      match ev:
        case TServeValid{}:
          TServeState{server, 0n, True{}, None{}}
        case TServeLet{}:
          # ITF Rule 22: Service let replays exact same serve; fault count unchanged, no point awarded.
          TServeState{server, faults, False{}, None{}}
        case TServeFault{}:
          tennis_serve_fault_step(server, faults)

type NvzMomentum is Data:
  MomentumClear{}
  MomentumPending{volleyer: Team}

type NvzMomentumResult is Data:
  NvzPlayContinues{mom: NvzMomentum}
  NvzFaultAwarded{rally_winner: Team}

type NvzEvent is Data:
  NvzStepIn{actor: Team}
  NvzReestablishBalance{}

def nvz_step_in_check(same_team: Bool, volleyer: Team) -> NvzMomentumResult:
  match same_team:
    case True{}:
      NvzFaultAwarded{flip_team(volleyer)}
    case False{}:
      NvzPlayContinues{MomentumPending{volleyer}}

def step_pickle_nvz_momentum(mom: NvzMomentum, ev: NvzEvent) -> NvzMomentumResult:
  match mom:
    case MomentumClear{}:
      match ev:
        case NvzStepIn{actor}:
          NvzPlayContinues{MomentumClear{}}
        case NvzReestablishBalance{}:
          NvzPlayContinues{MomentumClear{}}
    case MomentumPending{+volleyer}:
      match ev:
        case NvzStepIn{+actor}:
          nvz_step_in_check(team_eq(actor, volleyer), volleyer)
        case NvzReestablishBalance{}:
          NvzPlayContinues{MomentumClear{}}

# --- 8. Team-Sport Multi-Body Physics & Rules (A-04) ---

def soccer_is_offside(in_opp_half: Bool, ahead_of_ball: Bool, ahead_of_second_last_def: Bool) -> Bool:
  match in_opp_half:
    case False{}:
      False{}
    case True{}:
      match ahead_of_ball:
        case False{}:
          False{}
        case True{}:
          ahead_of_second_last_def

def separate_gap(+dist: Nat, +min_dist: Nat) -> Nat:
  nat_max(dist, min_dist)

# --- 9. Community Sports Pack #1: Padel (FIP), Table Tennis (ITTF), Volleyball (FIVB) (A-06) ---

# 9a. Padel (FIP — Glass Walls, Wire Mesh & Golden Point)

type PadelRallyState is Data:
  PRallyLive{hitter: Team, bounced_opp: Bool}
  PRallyPoint{winner: Team}

type PadelRallyEvent is Data:
  POppGroundBounce{}
  POppGlassHit{}
  POppMeshHit{}
  POwnGlassBoast{}
  POwnMeshHit{}

def padel_rally_live(ev: PadelRallyEvent, +hitter: Team, bounced_opp: Bool) -> PadelRallyState:
  match ev:
    case POppGroundBounce{}:
      match bounced_opp:
        case False{}:
          PRallyLive{hitter, True{}}
        case True{}:
          PRallyPoint{hitter}
    case POppGlassHit{}:
      match bounced_opp:
        case False{}:
          PRallyPoint{flip_team(hitter)}
        case True{}:
          PRallyLive{hitter, True{}}
    case POppMeshHit{}:
      match bounced_opp:
        case False{}:
          PRallyPoint{flip_team(hitter)}
        case True{}:
          PRallyLive{hitter, True{}}
    case POwnGlassBoast{}:
      PRallyLive{hitter, bounced_opp}
    case POwnMeshHit{}:
      PRallyPoint{flip_team(hitter)}

def step_padel_rally(st: PadelRallyState, ev: PadelRallyEvent) -> PadelRallyState:
  match st:
    case PRallyPoint{w}:
      PRallyPoint{w}
    case PRallyLive{hitter, bounced_opp}:
      padel_rally_live(ev, hitter, bounced_opp)

type PadelGame is Data:
  PGameLive{pts_a: TennisPts, pts_b: TennisPts}
  PGameOver{winner: Team}

def padel_gp_live_b(pb: TennisPts, pa: TennisPts) -> PadelGame:
  match pb:
    case Love{}:
      PGameLive{pa, Fifteen{}}
    case Fifteen{}:
      PGameLive{pa, Thirty{}}
    case Thirty{}:
      PGameLive{pa, Forty{}}
    case Forty{}:
      PGameOver{B{}}
    case Ad{}:
      PGameOver{B{}}

def padel_gp_live(scorer: Team, pa: TennisPts, pb: TennisPts) -> PadelGame:
  match scorer:
    case A{}:
      match pa:
        case Love{}:
          PGameLive{Fifteen{}, pb}
        case Fifteen{}:
          PGameLive{Thirty{}, pb}
        case Thirty{}:
          PGameLive{Forty{}, pb}
        case Forty{}:
          PGameOver{A{}}
        case Ad{}:
          PGameOver{A{}}
    case B{}:
      padel_gp_live_b(pb, pa)

def step_padel_golden_point(g: PadelGame, scorer: Team) -> PadelGame:
  match g:
    case PGameOver{w}:
      PGameOver{w}
    case PGameLive{pa, pb}:
      padel_gp_live(scorer, pa, pb)

# 9b. Table Tennis (ITTF — 11-pt, 2-Serve / 1-Serve Deuce, Service Let)

type TTPhase is Data:
  TTLive{}
  TTOver{winner: Team}

type TTState is Data:
  TTState{phase: TTPhase, score_a: Nat, score_b: Nat, server: Team, serves_left: Nat}

type TTEvent is Data:
  TTPoint{winner: Team}
  TTServiceLet{}

def tt_deuce_active(+sa: Nat, +sb: Nat) -> Bool:
  Bool.and(Nat.is_ge(sa, 10n), Nat.is_ge(sb, 10n))

def tt_next_server(in_deuce: Bool, srv: Team, serves_left: Nat) -> Team:
  match in_deuce:
    case True{}:
      flip_team(srv)
    case False{}:
      match serves_left:
        case 0n:
          flip_team(srv)
        case 1n:
          flip_team(srv)
        case 2n+_:
          srv

def tt_next_serves_left(in_deuce: Bool, serves_left: Nat) -> Nat:
  match in_deuce:
    case True{}:
      1n
    case False{}:
      match serves_left:
        case 0n:
          2n
        case 1n:
          2n
        case 2n+_:
          1n

def tt_apply_point(winner: Team, +sa: Nat, +sb: Nat, +srv: Team, +serves_left: Nat) -> TTState:
  match winner:
    case A{}:
      TTState{TTLive{}, 1n+sa, sb, tt_next_server(tt_deuce_active(1n+sa, sb), srv, serves_left), tt_next_serves_left(tt_deuce_active(1n+sa, sb), serves_left)}
    case B{}:
      TTState{TTLive{}, sa, 1n+sb, tt_next_server(tt_deuce_active(sa, 1n+sb), srv, serves_left), tt_next_serves_left(tt_deuce_active(sa, 1n+sb), serves_left)}

def step_table_tennis(st: TTState, ev: TTEvent) -> TTState:
  match st:
    case TTState{phase, +sa, +sb, +srv, +serves_left}:
      match phase:
        case TTOver{w}:
          TTState{TTOver{w}, sa, sb, srv, serves_left}
        case TTLive{}:
          match ev:
            case TTServiceLet{}:
              TTState{TTLive{}, sa, sb, srv, serves_left}
            case TTPoint{w}:
              tt_apply_point(w, sa, sb, srv, serves_left)

# 9c. Volleyball (FIVB — 3-Touch Limit, Block Exemption, Net Crossing)

type VBPhase is Data:
  VBLive{}
  VBOver{winner: Team}

type VBState is Data:
  VBState{phase: VBPhase, score_a: Nat, score_b: Nat, serving: Team, active_side: Team, touches: Nat}

type VBEvent is Data:
  VBTeamTouch{}
  VBBlockTouch{}
  VBCrossNet{}
  VBRallyWon{winner: Team}

def vb_award_point(w: Team, sa: Nat, sb: Nat) -> VBState:
  match w:
    case A{}:
      VBState{VBLive{}, 1n+sa, sb, A{}, A{}, 0n}
    case B{}:
      VBState{VBLive{}, sa, 1n+sb, B{}, B{}, 0n}

def vb_step_touch(touches: Nat, +sa: Nat, +sb: Nat, +srv: Team, +active: Team) -> VBState:
  match touches:
    case 0n:
      VBState{VBLive{}, sa, sb, srv, active, 1n}
    case 1n:
      VBState{VBLive{}, sa, sb, srv, active, 2n}
    case 2n:
      VBState{VBLive{}, sa, sb, srv, active, 3n}
    case 3n+_:
      vb_award_point(flip_team(active), sa, sb)

def step_volleyball(st: VBState, ev: VBEvent) -> VBState:
  match st:
    case VBState{phase, +sa, +sb, +srv, +active, touches}:
      match phase:
        case VBOver{w}:
          VBState{VBOver{w}, sa, sb, srv, active, touches}
        case VBLive{}:
          match ev:
            case VBTeamTouch{}:
              vb_step_touch(touches, sa, sb, srv, active)
            case VBBlockTouch{}:
              VBState{VBLive{}, sa, sb, srv, active, 0n}
            case VBCrossNet{}:
              VBState{VBLive{}, sa, sb, srv, flip_team(active), 0n}
            case VBRallyWon{w}:
              vb_award_point(w, sa, sb)

# --- 10. Community Sports Pack #2: Badminton (BWF), Baseball (MLB), Golf (USGA) (A-09) ---

# 10a. Badminton (BWF — 21-pt Win-by-2, Hard 30-pt Cap, Service Let)

type BdmPhase is Data:
  BdmLive{}
  BdmOver{winner: Team}

type BdmState is Data:
  BdmState{phase: BdmPhase, score_a: Nat, score_b: Nat, server: Team}

type BdmEvent is Data:
  BdmPoint{winner: Team}
  BdmServiceLet{}

def bdm_game_won(+my: Nat, +opp: Nat) -> Bool:
  Bool.or(
    Nat.is_ge(my, 30n),
    Bool.and(Nat.is_ge(my, 21n), Nat.is_ge(Nat.sub(my, opp), 2n))
  )

def bdm_finish(won: Bool, +w: Team, +sa: Nat, +sb: Nat) -> BdmState:
  match won:
    case True{}:
      BdmState{BdmOver{w}, sa, sb, w}
    case False{}:
      BdmState{BdmLive{}, sa, sb, w}

def bdm_apply_point(w: Team, +sa: Nat, +sb: Nat) -> BdmState:
  match w:
    case A{}:
      bdm_finish(bdm_game_won(1n+sa, sb), A{}, 1n+sa, sb)
    case B{}:
      bdm_finish(bdm_game_won(1n+sb, sa), B{}, sa, 1n+sb)

def step_badminton(st: BdmState, ev: BdmEvent) -> BdmState:
  match st:
    case BdmState{phase, +sa, +sb, +srv}:
      match phase:
        case BdmOver{w}:
          BdmState{BdmOver{w}, sa, sb, srv}
        case BdmLive{}:
          match ev:
            case BdmServiceLet{}:
              BdmState{BdmLive{}, sa, sb, srv}
            case BdmPoint{w}:
              bdm_apply_point(w, sa, sb)

# 10b. Baseball (MLB — 3-Strike Strikeout, 2-Strike Foul Protection, 4-Ball Walk)

type BsbCount is Data:
  BsbCount{balls: Nat, strikes: Nat, outs: Nat, walks: Nat}

type BsbEvent is Data:
  BsbBall{}
  BsbStrike{}
  BsbFoul{}

def bsb_step_ball(balls: Nat, strikes: Nat, outs: Nat, walks: Nat) -> BsbCount:
  match balls:
    case 0n:
      BsbCount{1n, strikes, outs, walks}
    case 1n:
      BsbCount{2n, strikes, outs, walks}
    case 2n:
      BsbCount{3n, strikes, outs, walks}
    case 3n+_:
      BsbCount{0n, 0n, outs, 1n+walks}

def bsb_step_strike(balls: Nat, strikes: Nat, outs: Nat, walks: Nat) -> BsbCount:
  match strikes:
    case 0n:
      BsbCount{balls, 1n, outs, walks}
    case 1n:
      BsbCount{balls, 2n, outs, walks}
    case 2n+_:
      BsbCount{0n, 0n, 1n+outs, walks}

def bsb_step_foul(balls: Nat, strikes: Nat, outs: Nat, walks: Nat) -> BsbCount:
  match strikes:
    case 0n:
      BsbCount{balls, 1n, outs, walks}
    case 1n:
      BsbCount{balls, 2n, outs, walks}
    case 2n+_:
      BsbCount{balls, 2n, outs, walks}

def step_baseball(st: BsbCount, ev: BsbEvent) -> BsbCount:
  match st:
    case BsbCount{balls, strikes, outs, walks}:
      match ev:
        case BsbBall{}:
          bsb_step_ball(balls, strikes, outs, walks)
        case BsbStrike{}:
          bsb_step_strike(balls, strikes, outs, walks)
        case BsbFoul{}:
          bsb_step_foul(balls, strikes, outs, walks)

# 10c. Golf (USGA & R&A — Match Play Early Clinch & Penalty Monotonicity)

type GolfPhase is Data:
  GolfLive{}
  GolfOver{winner: Team}

type GolfMatchState is Data:
  GolfMatchState{phase: GolfPhase, lead_team: Team, lead_holes: Nat, holes_rem: Nat}

type GolfMatchEvent is Data:
  GolfHoleWon{winner: Team}
  GolfHoleHalved{}

def golf_clinch_check(clinched: Bool, +leader: Team, lead: Nat, rem: Nat) -> GolfMatchState:
  match clinched:
    case True{}:
      GolfMatchState{GolfOver{leader}, leader, lead, rem}
    case False{}:
      GolfMatchState{GolfLive{}, leader, lead, rem}

def golf_step_opponent_win(+w: Team, +lt: Team, +lead: Nat, +rem: Nat) -> GolfMatchState:
  match lead:
    case 0n:
      golf_clinch_check(Nat.is_ge(1n, 1n+rem), w, 1n, rem)
    case 1n+lp:
      golf_clinch_check(Nat.is_ge(lp, 1n+rem), lt, lp, rem)

def golf_step_win(same_team: Bool, +w: Team, +lt: Team, +lead: Nat, +rem: Nat) -> GolfMatchState:
  match same_team:
    case True{}:
      golf_clinch_check(Nat.is_ge(1n+lead, 1n+rem), lt, 1n+lead, rem)
    case False{}:
      golf_step_opponent_win(w, lt, lead, rem)

def golf_step_live(ev: GolfMatchEvent, +lt: Team, +lead: Nat, +rem: Nat) -> GolfMatchState:
  match ev:
    case GolfHoleHalved{}:
      golf_clinch_check(Nat.is_ge(lead, 1n+rem), lt, lead, rem)
    case GolfHoleWon{+w}:
      golf_step_win(team_eq(w, lt), w, lt, lead, rem)

def nat_pred(n: Nat) -> Nat:
  match n:
    case 0n:
      0n
    case 1n+p:
      p

def step_golf_match(st: GolfMatchState, ev: GolfMatchEvent) -> GolfMatchState:
  match st:
    case GolfMatchState{phase, +lt, +lead, +rem}:
      match phase:
        case GolfOver{w}:
          GolfMatchState{GolfOver{w}, lt, lead, rem}
        case GolfLive{}:
          golf_step_live(ev, lt, lead, nat_pred(rem))

def golf_apply_penalty(+strokes: Nat, +pen: Nat) -> Nat:
  Nat.add(strokes, pen)
