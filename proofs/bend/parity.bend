import Base
import ./model.bend as M

def show_team(t: M.Team) -> String:
  match t:
    case M.A{}: "A"
    case M.B{}: "B"

def show_player(p: M.PlayerId) -> String:
  match p:
    case M.P1{}: "P1"
    case M.P2{}: "P2"

def show_bool(b: Bool) -> String:
  match b:
    case True{}: "true"
    case False{}: "false"

def show_pickle_phase(phase: M.PickleMatchPhase) -> String:
  match phase:
    case M.PMatchLive{}: "Live"
    case M.PMatchOver{w}: "Over(" ++ show_team(w) ++ ")"

def show_slot(slot: M.ServerSlot) -> String:
  match slot:
    case M.FirstServer{}: "S1"
    case M.SecondServer{}: "S2"

def show_pickle(label: String, st: M.PickleState) -> String:
  match st:
    case M.PickleState{phase, mode, sets_to_win, sets_a, sets_b, sa, sb, srv, pid, slot, target, margin}:
      label ++ ": phase=" ++ show_pickle_phase(phase) ++ " sets=" ++ Nat.show(sets_a) ++ "-" ++ Nat.show(sets_b) ++
        " pts=" ++ Nat.show(sa) ++ "-" ++ Nat.show(sb) ++
        " srv=" ++ show_team(srv) ++ "." ++ show_player(pid) ++ "/" ++ show_slot(slot)

def show_pts(p: M.TennisPts) -> String:
  match p:
    case M.Love{}: "0"
    case M.Fifteen{}: "15"
    case M.Thirty{}: "30"
    case M.Forty{}: "40"
    case M.Ad{}: "Ad"

def show_tennis(label: String, g: M.TennisGame) -> String:
  match g:
    case M.TGameOver{w}:
      label ++ ": Over(" ++ show_team(w) ++ ")"
    case M.TGameLive{pa, pb}:
      label ++ ": " ++ show_pts(pa) ++ "-" ++ show_pts(pb)

def show_half(half: M.SoccerHalf) -> String:
  match half:
    case M.FirstHalf{}: "1H"
    case M.SecondHalf{}: "2H"
    case M.FullTime{}: "FT"

def show_soccer(label: String, s: M.SoccerState) -> String:
  match s:
    case M.SoccerState{half, ga, gb}:
      label ++ ": " ++ show_half(half) ++ " " ++ Nat.show(ga) ++ "-" ++ Nat.show(gb)

def show_down(down: M.Down) -> String:
  match down:
    case M.D1{}: "1st"
    case M.D2{}: "2nd"
    case M.D3{}: "3rd"
    case M.D4{}: "4th"

def show_football(label: String, f: M.FootballDrive) -> String:
  match f:
    case M.FootballDrive{poss, down, to_go, sa, sb}:
      label ++ ": poss=" ++ show_team(poss) ++ " " ++ show_down(down) ++ "&" ++ Nat.show(to_go) ++
        " score=" ++ Nat.show(sa) ++ "-" ++ Nat.show(sb)

def show_bball(label: String, b: M.BasketballState) -> String:
  match b:
    case M.BasketballState{poss, sc, sa, sb}:
      label ++ ": poss=" ++ show_team(poss) ++ " sc=" ++ Nat.show(sc) ++
        " score=" ++ Nat.show(sa) ++ "-" ++ Nat.show(sb)

def show_padel_rally(label: String, r: M.PadelRallyState) -> String:
  match r:
    case M.PRallyLive{h, b}:
      label ++ ": Live hitter=" ++ show_team(h) ++ " bounced=" ++ show_bool(b)
    case M.PRallyPoint{w}:
      label ++ ": Point(" ++ show_team(w) ++ ")"

def show_padel_game(label: String, g: M.PadelGame) -> String:
  match g:
    case M.PGameOver{w}:
      label ++ ": Over(" ++ show_team(w) ++ ")"
    case M.PGameLive{pa, pb}:
      label ++ ": " ++ show_pts(pa) ++ "-" ++ show_pts(pb)

def show_tt(label: String, t: M.TTState) -> String:
  match t:
    case M.TTState{phase, sa, sb, srv, sl}:
      match phase:
        case M.TTLive{}:
          label ++ ": Live " ++ Nat.show(sa) ++ "-" ++ Nat.show(sb) ++ " srv=" ++ show_team(srv) ++ "/" ++ Nat.show(sl)
        case M.TTOver{w}:
          label ++ ": Over(" ++ show_team(w) ++ ")"

def show_vb(label: String, v: M.VBState) -> String:
  match v:
    case M.VBState{phase, sa, sb, srv, act, touches}:
      match phase:
        case M.VBLive{}:
          label ++ ": Live " ++ Nat.show(sa) ++ "-" ++ Nat.show(sb) ++ " srv=" ++ show_team(srv) ++ " act=" ++ show_team(act) ++ " t=" ++ Nat.show(touches)
        case M.VBOver{w}:
          label ++ ": Over(" ++ show_team(w) ++ ")"

def show_bdm(label: String, b: M.BdmState) -> String:
  match b:
    case M.BdmState{phase, sa, sb, srv}:
      match phase:
        case M.BdmLive{}:
          label ++ ": Live " ++ Nat.show(sa) ++ "-" ++ Nat.show(sb) ++ " srv=" ++ show_team(srv)
        case M.BdmOver{w}:
          label ++ ": Over(" ++ show_team(w) ++ ") " ++ Nat.show(sa) ++ "-" ++ Nat.show(sb)

def show_bsb(label: String, c: M.BsbCount) -> String:
  match c:
    case M.BsbCount{b, s, o, w}:
      label ++ ": " ++ Nat.show(b) ++ "-" ++ Nat.show(s) ++ " outs=" ++ Nat.show(o) ++ " bb=" ++ Nat.show(w)

def show_golf(label: String, g: M.GolfMatchState) -> String:
  match g:
    case M.GolfMatchState{phase, lt, lead, rem}:
      match phase:
        case M.GolfLive{}:
          label ++ ": Live " ++ show_team(lt) ++ " +" ++ Nat.show(lead) ++ " rem=" ++ Nat.show(rem)
        case M.GolfOver{w}:
          label ++ ": Over(" ++ show_team(w) ++ ") +" ++ Nat.show(lead) ++ " & " ++ Nat.show(rem)

def main() -> IO(Unit):
  do IO<Unit>:
    # 1. Pickleball 2026 side-out + player rotation + bestOf=3 set/match completion
    +p0 : M.PickleState = M.PickleState{M.PMatchLive{}, M.SideOut{}, 2n, 0n, 0n, 10n, 9n, M.A{}, M.P1{}, M.FirstServer{}, 11n, 2n}
    +p1 : M.PickleState = M.step_pickle_rally(p0, M.B{})
    +p2 : M.PickleState = M.step_pickle_rally(p1, M.B{})
    +p3 : M.PickleState = M.step_pickle_rally(p2, M.B{})
    +p4 : M.PickleState = M.step_pickle_rally(p3, M.A{})
    +p5 : M.PickleState = M.step_pickle_rally(p4, M.A{})
    +p6 : M.PickleState = M.step_pickle_rally(p5, M.A{})
    +p7 : M.PickleState = M.step_pickle_rally(p6, M.A{})
    +pr0 : M.PickleState = M.PickleState{M.PMatchLive{}, M.Rally{}, 1n, 0n, 0n, 10n, 10n, M.A{}, M.P1{}, M.FirstServer{}, 11n, 2n}
    +pr1 : M.PickleState = M.step_pickle_rally(pr0, M.B{})
    +pr2 : M.PickleState = M.step_pickle_rally(pr1, M.B{})

    # 2. Tennis (ITF) deuce/ad cycle
    +t0 : M.TennisGame = M.TGameLive{M.Thirty{}, M.Forty{}}
    +t1 : M.TennisGame = M.step_tennis_point(t0, M.A{})
    +t2 : M.TennisGame = M.step_tennis_point(t1, M.A{})
    +t3 : M.TennisGame = M.step_tennis_point(t2, M.B{})
    +t4 : M.TennisGame = M.step_tennis_point(t3, M.B{})
    +t5 : M.TennisGame = M.step_tennis_point(t4, M.B{})
    +t6 : M.TennisGame = M.step_tennis_point(t5, M.A{})

    # 3. Soccer halves + FullTime absorption
    +s0 : M.SoccerState = M.SoccerState{M.FirstHalf{}, 0n, 0n}
    +s1 : M.SoccerState = M.step_soccer(s0, M.Goal{M.A{}})
    +s2 : M.SoccerState = M.step_soccer(s1, M.AdvanceHalf{})
    +s3 : M.SoccerState = M.step_soccer(s2, M.Goal{M.B{}})
    +s4 : M.SoccerState = M.step_soccer(s3, M.AdvanceHalf{})
    +s5 : M.SoccerState = M.step_soccer(s4, M.Goal{M.A{}})

    # 4. American Football downs + turnover + TD/FG/Safety
    +f0 : M.FootballDrive = M.FootballDrive{M.A{}, M.D1{}, 10n, 0n, 0n}
    +f1 : M.FootballDrive = M.step_football_play(f0, M.GainYards{4n})
    +f2 : M.FootballDrive = M.step_football_play(f1, M.GainYards{3n})
    +f3 : M.FootballDrive = M.step_football_play(f2, M.GainYards{2n})
    +f4 : M.FootballDrive = M.step_football_play(f3, M.GainYards{0n})
    +f5 : M.FootballDrive = M.step_football_play(f4, M.Touchdown{})
    +f6 : M.FootballDrive = M.step_football_play(f5, M.FieldGoal{})
    +f7 : M.FootballDrive = M.step_football_play(f6, M.Safety{})

    # 5. Basketball 2pt/3pt/FT + 24s shot clock violation
    +b0 : M.BasketballState = M.BasketballState{M.A{}, 24n, 0n, 0n}
    +b1 : M.BasketballState = M.step_basketball(b0, M.MadeShot{M.Three{}})
    +b2 : M.BasketballState = M.step_basketball(b1, M.TickClock{10n})
    +b3 : M.BasketballState = M.step_basketball(b2, M.TickClock{14n})
    +b4 : M.BasketballState = M.step_basketball(b3, M.MadeShot{M.Two{}})
    +b5 : M.BasketballState = M.step_basketball(b4, M.MadeShot{M.FreeThrow{}})

    # 6. Physics Discrete Bounds
    ph1 : Bool = M.passive_restitution_ok(42n, M.damped_bounce_vel(42n, 9n))
    ph2 : Bool = M.clears_net(100n, 4n, 92n)
    ph3 : Bool = M.clears_net(92n, 4n, 92n)

    # 7. Community Sports Pack #1 (Padel FIP, Table Tennis ITTF, Volleyball FIVB)
    +pd1 : M.PadelRallyState = M.step_padel_rally(M.PRallyLive{M.A{}, False{}}, M.POppGlassHit{})
    +pd2 : M.PadelRallyState = M.step_padel_rally(M.step_padel_rally(M.PRallyLive{M.A{}, False{}}, M.POppGroundBounce{}), M.POppGlassHit{})
    +pdg : M.PadelGame = M.step_padel_golden_point(M.PGameLive{M.Forty{}, M.Forty{}}, M.B{})
    +tt0 : M.TTState = M.TTState{M.TTLive{}, 10n, 10n, M.A{}, 1n}
    +tt1 : M.TTState = M.step_table_tennis(tt0, M.TTPoint{M.A{}})
    +tt2 : M.TTState = M.step_table_tennis(tt1, M.TTServiceLet{})
    +vb0 : M.VBState = M.VBState{M.VBLive{}, 24n, 23n, M.A{}, M.B{}, 0n}
    +vb1 : M.VBState = M.step_volleyball(vb0, M.VBBlockTouch{})
    +vb2 : M.VBState = M.step_volleyball(M.step_volleyball(M.step_volleyball(vb1, M.VBTeamTouch{}), M.VBTeamTouch{}), M.VBTeamTouch{})
    +vb3 : M.VBState = M.step_volleyball(vb2, M.VBTeamTouch{})

    # 8. Community Sports Pack #2 (Badminton BWF, Baseball MLB, Golf USGA)
    +bdm1 : M.BdmState = M.step_badminton(M.BdmState{M.BdmLive{}, 20n, 20n, M.A{}}, M.BdmPoint{M.A{}})
    +bdm2 : M.BdmState = M.step_badminton(M.BdmState{M.BdmLive{}, 29n, 29n, M.A{}}, M.BdmPoint{M.B{}})
    +bsb1 : M.BsbCount = M.step_baseball(M.BsbCount{3n, 2n, 1n, 0n}, M.BsbFoul{})
    +bsb2 : M.BsbCount = M.step_baseball(bsb1, M.BsbStrike{})
    +bsb3 : M.BsbCount = M.step_baseball(M.BsbCount{3n, 1n, 0n, 0n}, M.BsbBall{})
    +glf1 : M.GolfMatchState = M.step_golf_match(M.GolfMatchState{M.GolfLive{}, M.A{}, 2n, 3n}, M.GolfHoleWon{M.A{}})
    +glf2 : M.GolfMatchState = M.step_golf_match(glf1, M.GolfHoleWon{M.B{}})

    IO.print(show_pickle("PB1", p1))
    IO.print(show_pickle("PB2", p2))
    IO.print(show_pickle("PB6", p6))
    IO.print(show_pickle("PB7", p7))
    IO.print(show_pickle("PBR2", pr2))
    IO.print(show_tennis("TN1", t1))
    IO.print(show_tennis("TN2", t2))
    IO.print(show_tennis("TN3", t3))
    IO.print(show_tennis("TN6", t6))
    IO.print(show_soccer("SC1", s1))
    IO.print(show_soccer("SC5", s5))
    IO.print(show_football("FB3", f3))
    IO.print(show_football("FB4", f4))
    IO.print(show_football("FB5", f5))
    IO.print(show_football("FB7", f7))
    IO.print(show_bball("BB1", b1))
    IO.print(show_bball("BB2", b2))
    IO.print(show_bball("BB3", b3))
    IO.print(show_bball("BB5", b5))
    IO.print("PHY: bounce_ok=" ++ show_bool(ph1) ++ " net_clear=" ++ show_bool(ph2) ++ " net_clip=" ++ show_bool(ph3))
    IO.print(show_padel_rally("PD1", pd1))
    IO.print(show_padel_rally("PD2", pd2))
    IO.print(show_padel_game("PDG", pdg))
    IO.print(show_tt("TT1", tt1))
    IO.print(show_tt("TT2", tt2))
    IO.print(show_vb("VB1", vb1))
    IO.print(show_vb("VB2", vb2))
    IO.print(show_vb("VB3", vb3))
    IO.print(show_bdm("BDM1", bdm1))
    IO.print(show_bdm("BDM2", bdm2))
    IO.print(show_bsb("BSB1", bsb1))
    IO.print(show_bsb("BSB2", bsb2))
    IO.print(show_bsb("BSB3", bsb3))
    IO.print(show_golf("GLF1", glf1))
    IO.print(show_golf("GLF2", glf2))
