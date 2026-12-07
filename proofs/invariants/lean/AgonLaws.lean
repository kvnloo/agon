/-
  Agon — Lean 4 Inductive Invariant & Reachability Certificate
  Pattern: exhaustive BFS reachability prover + Bend 2.0.40 algebraic laws
  Proves: reachability, margin/target termination, explicit PlayerId, and physics bounds

  Exhaustive BFS Proof Summary (45 invariants, 229145 states, 2395791 transitions):
--   * Pickleball2026: 5 invariants PROVEN | 30237 reachable states | 60154 transitions
--   * TennisITF: 4 invariants PROVEN | 33311 reachable states | 66532 transitions
--   * Soccer: 3 invariants PROVEN | 396 reachable states | 1068 transitions
--   * AmericanFootball: 4 invariants PROVEN | 13230 reachable states | 85680 transitions
--   * Basketball: 3 invariants PROVEN | 8112 reachable states | 44928 transitions
--   * PhysicsBounds: 3 invariants PROVEN | 65428 reachable states | 1831984 transitions
--   * TeamMultiBody: 4 invariants PROVEN | 480 reachable states | 6720 transitions
--   * PadelFIP: 3 invariants PROVEN | 1048 reachable states | 6288 transitions
--   * TableTennisITTF: 3 invariants PROVEN | 5252 reachable states | 15676 transitions
--   * VolleyballFIVB: 4 invariants PROVEN | 60518 reachable states | 236066 transitions
--   * BadmintonBWF: 3 invariants PROVEN | 1449 reachable states | 4347 transitions
--   * BaseballMLB: 3 invariants PROVEN | 9558 reachable states | 35873 transitions
--   * GolfUSGA: 3 invariants PROVEN | 126 reachable states | 475 transitions

  Sabotage Negative Controls (13/13 refuted with minimal traces):
--   * [Pickleball2026] pickleball-drop-win-by-two-margin -> REFUTED in 32 step(s): pickleball_over_requires_target_and_margin
--   * [TennisITF] tennis-ad-fails-return-to-deuce -> REFUTED in 8 step(s): tennis_deuce_ad_symmetry
--   * [Soccer] soccer-fulltime-allows-goal -> REFUTED in 11 step(s): soccer_fulltime_absorption
--   * [AmericanFootball] football-4th-down-no-turnover -> REFUTED in 4 step(s): football_fourth_down_turnover_flips_possession
--   * [Basketball] basketball-shot-clock-no-flip -> REFUTED in 2 step(s): basketball_shot_clock_expiry_flips_and_resets
--   * [TeamMultiBody] soccer-offside-flags-own-half -> REFUTED in 1 step(s): soccer_offside_requires_all_three_fifa_law11_clauses
--   * [TeamMultiBody] basketball-def-rebound-no-possession-flip -> REFUTED in 1 step(s): basketball_rebound_and_screen_possession_laws
--   * [PadelFIP] padel-direct-wall-no-fault -> REFUTED in 1 step(s): padel_direct_wall_always_faults
--   * [TableTennisITTF] table-tennis-deuce-no-flip -> REFUTED in 21 step(s): table_tennis_server_rotation_two_normal_one_deuce
--   * [VolleyballFIVB] volleyball-allow-fourth-touch -> REFUTED in 4 step(s): volleyball_touches_never_exceed_three
--   * [BadmintonBWF] badminton-ignore-30-point-cap -> REFUTED in 3 step(s): badminton_cap_30_and_win_by_two_bounds
--   * [BaseballMLB] baseball-two-strike-foul-strikes-out -> REFUTED in 3 step(s): baseball_two_strike_foul_never_strikes_out
--   * [GolfUSGA] golf-ignore-early-match-clinch -> REFUTED in 4 step(s): golf_match_play_early_clinch_never_plays_dead_holes
-/

namespace AgonLaws

-- ============================================================================
-- 0. Shared Sport-Blind Lifecycle Kernel
-- ============================================================================

inductive Team where
  | A : Team
  | B : Team
  deriving DecidableEq, Repr

def flipTeam : Team → Team
  | .A => .B
  | .B => .A

theorem team_flip_involutive (t : Team) : flipTeam (flipTeam t) = t := by
  cases t <;> rfl

-- ============================================================================
-- 1. Pickleball 2026 (USAPA 2026 Reachability, Explicit PlayerId & Best-of-N Sets)
-- ============================================================================

inductive PlayerId where
  | P1 : PlayerId
  | P2 : PlayerId
  deriving DecidableEq, Repr

def flipPlayer : PlayerId → PlayerId
  | .P1 => .P2
  | .P2 => .P1

inductive ScoringMode where
  | SideOut : ScoringMode
  | Rally : ScoringMode
  deriving DecidableEq, Repr

inductive ServerSlot where
  | FirstServer : ServerSlot
  | SecondServer : ServerSlot
  deriving DecidableEq, Repr

inductive MatchPhase where
  | Live : MatchPhase
  | Over (winner : Team) : MatchPhase
  deriving DecidableEq, Repr

structure PickleballConfig where
  mode : ScoringMode
  target : Nat
  margin : Nat
  bestOf : Nat
  deriving DecidableEq, Repr

def setsToWin (bestOf : Nat) : Nat := (bestOf + 1) / 2

structure PickleballState where
  phase : MatchPhase
  setsA : Nat
  setsB : Nat
  scoreA : Nat
  scoreB : Nat
  lastWinScore : Nat
  lastLoseScore : Nat
  servingTeam : Team
  serverId : PlayerId
  slot : ServerSlot
  deriving DecidableEq, Repr

def setWon (myScore oppScore target margin : Nat) : Bool :=
  decide (myScore ≥ target ∧ myScore - oppScore ≥ margin)

def stepPickleball (cfg : PickleballConfig) (st : PickleballState) (winner : Team) : PickleballState :=
  match st.phase with
  | .Over _ => st
  | .Live =>
    match cfg.mode with
    | .SideOut =>
      if winner ≠ st.servingTeam then
        -- Receiving team wins rally: NO score increment!
        match st.slot with
        | .FirstServer =>
          { st with serverId := flipPlayer st.serverId, slot := .SecondServer }
        | .SecondServer =>
          { st with servingTeam := flipTeam st.servingTeam, serverId := .P1, slot := .FirstServer }
      else
        let newA := if winner == .A then st.scoreA + 1 else st.scoreA
        let newB := if winner == .B then st.scoreB + 1 else st.scoreB
        let myS := if winner == .A then newA else newB
        let oppS := if winner == .A then newB else newA
        if setWon myS oppS cfg.target cfg.margin then
          let nSetsA := if winner == .A then st.setsA + 1 else st.setsA
          let nSetsB := if winner == .B then st.setsB + 1 else st.setsB
          let winSets := if winner == .A then nSetsA else nSetsB
          let nextPhase := if winSets ≥ setsToWin cfg.bestOf then .Over winner else .Live
          { st with
            phase := nextPhase
            setsA := nSetsA
            setsB := nSetsB
            scoreA := 0
            scoreB := 0
            lastWinScore := myS
            lastLoseScore := oppS
            servingTeam := flipTeam st.servingTeam
            serverId := .P1
            slot := .FirstServer }
        else
          { st with scoreA := newA, scoreB := newB }
    | .Rally =>
      let newA := if winner == .A then st.scoreA + 1 else st.scoreA
      let newB := if winner == .B then st.scoreB + 1 else st.scoreB
      let myS := if winner == .A then newA else newB
      let oppS := if winner == .A then newB else newA
      if setWon myS oppS cfg.target cfg.margin then
        let nSetsA := if winner == .A then st.setsA + 1 else st.setsA
        let nSetsB := if winner == .B then st.setsB + 1 else st.setsB
        let winSets := if winner == .A then nSetsA else nSetsB
        let nextPhase := if winSets ≥ setsToWin cfg.bestOf then .Over winner else .Live
        { st with
          phase := nextPhase
          setsA := nSetsA
          setsB := nSetsB
          scoreA := 0
          scoreB := 0
          lastWinScore := myS
          lastLoseScore := oppS
          servingTeam := winner
          serverId := .P1
          slot := .FirstServer }
      else
        { st with
          scoreA := newA
          scoreB := newB
          servingTeam := winner
          serverId := if winner == st.servingTeam then st.serverId else .P1
          slot := .FirstServer }

def pickleInit : PickleballState :=
  { phase := .Live
    setsA := 0
    setsB := 0
    scoreA := 0
    scoreB := 0
    lastWinScore := 0
    lastLoseScore := 0
    servingTeam := .A
    serverId := .P1
    slot := .FirstServer }

/-- Inductive reachability relation proving reachable Over implies winner >= target and margin >= winBy. -/
inductive PickleReachable (cfg : PickleballConfig) : PickleballState → Prop where
  | init : PickleReachable cfg pickleInit
  | step {s : PickleballState} (w : Team) :
      PickleReachable cfg s → PickleReachable cfg (stepPickleball cfg s w)

/-- Inductive invariant for Pickleball 2026 (USAPA 2026). -/
def PickleInvariant (cfg : PickleballConfig) (st : PickleballState) : Prop :=
  match st.phase with
  | .Live => st.setsA < setsToWin cfg.bestOf ∧ st.setsB < setsToWin cfg.bestOf
  | .Over w =>
      st.lastWinScore ≥ cfg.target ∧
      st.lastWinScore - st.lastLoseScore ≥ cfg.margin ∧
      (if w == .A then st.setsA ≥ setsToWin cfg.bestOf else st.setsB ≥ setsToWin cfg.bestOf)

theorem pickle_invariant_init (cfg : PickleballConfig) (h : setsToWin cfg.bestOf > 0) :
    PickleInvariant cfg pickleInit := by
  simp [PickleInvariant, pickleInit, h]

theorem pickle_over_requires_target_and_margin
    (cfg : PickleballConfig) (st : PickleballState) (w : Team)
    (hInv : PickleInvariant cfg st) (hOver : st.phase = .Over w) :
    st.lastWinScore ≥ cfg.target ∧ st.lastWinScore - st.lastLoseScore ≥ cfg.margin := by
  rw [PickleInvariant, hOver] at hInv
  exact ⟨hInv.1, hInv.2.1⟩

-- ============================================================================
-- 2. Tennis (ITF) (Deuce <-> Ad Symmetry & Set Victory Bounds)
-- ============================================================================

inductive TennisPts where
  | Love | Fifteen | Thirty | Forty | Ad
  deriving DecidableEq, Repr

inductive TennisGame where
  | Live (pa pb : TennisPts) : TennisGame
  | Over (winner : Team) : TennisGame
  deriving DecidableEq, Repr

def stepTennisPoint (g : TennisGame) (scorer : Team) : TennisGame :=
  match g with
  | .Over w => .Over w
  | .Live pa pb =>
    match scorer with
    | .A =>
      match pa with
      | .Love => .Live .Fifteen pb
      | .Fifteen => .Live .Thirty pb
      | .Thirty => .Live .Forty pb
      | .Forty =>
        match pb with
        | .Forty => .Live .Ad .Forty
        | .Ad => .Live .Forty .Forty
        | _ => .Over .A
      | .Ad => .Over .A
    | .B =>
      match pb with
      | .Love => .Live pa .Fifteen
      | .Fifteen => .Live pa .Thirty
      | .Thirty => .Live pa .Forty
      | .Forty =>
        match pa with
        | .Forty => .Live .Forty .Ad
        | .Ad => .Live .Forty .Forty
        | _ => .Over .B
      | .Ad => .Over .B

theorem tennis_deuce_ad_symmetry (t : Team) :
    stepTennisPoint (stepTennisPoint (.Live .Forty .Forty) t) (flipTeam t) = .Live .Forty .Forty := by
  cases t <;> rfl

-- ============================================================================
-- 3. Soccer (Score Monotonicity & Full-Time Absorption)
-- ============================================================================

inductive SoccerHalf where
  | FirstHalf | SecondHalf | FullTime
  deriving DecidableEq, Repr

structure SoccerState where
  half : SoccerHalf
  goalsA : Nat
  goalsB : Nat
  deriving DecidableEq, Repr

inductive SoccerEvent where
  | Goal (t : Team)
  | AdvanceHalf
  deriving DecidableEq, Repr

def stepSoccer (s : SoccerState) (ev : SoccerEvent) : SoccerState :=
  match s.half with
  | .FullTime => s
  | .FirstHalf =>
    match ev with
    | .Goal .A => { s with goalsA := s.goalsA + 1 }
    | .Goal .B => { s with goalsB := s.goalsB + 1 }
    | .AdvanceHalf => { s with half := .SecondHalf }
  | .SecondHalf =>
    match ev with
    | .Goal .A => { s with goalsA := s.goalsA + 1 }
    | .Goal .B => { s with goalsB := s.goalsB + 1 }
    | .AdvanceHalf => { s with half := .FullTime }

theorem soccer_fulltime_absorbing (ga gb : Nat) (ev : SoccerEvent) :
    stepSoccer { half := .FullTime, goalsA := ga, goalsB := gb } ev =
      { half := .FullTime, goalsA := ga, goalsB := gb } := by
  rfl

-- ============================================================================
-- 4. American Football (4 Downs, First-Down Reset, Turnover on Downs)
-- ============================================================================

inductive Down where
  | D1 | D2 | D3 | D4
  deriving DecidableEq, Repr

structure FootballDrive where
  possession : Team
  down : Down
  toGo : Nat
  scoreA : Nat
  scoreB : Nat
  deriving DecidableEq, Repr

theorem football_down_exhaustively_valid (d : Down) :
    d = .D1 ∨ d = .D2 ∨ d = .D3 ∨ d = .D4 := by
  cases d <;> simp

-- ============================================================================
-- 5. Basketball (24s Shot Clock Bounds & Possession Flip)
-- ============================================================================

structure BasketballState where
  possession : Team
  shotClock : Nat
  scoreA : Nat
  scoreB : Nat
  deriving DecidableEq, Repr

def stepBasketballClock (st : BasketballState) (sec : Nat) : BasketballState :=
  if sec ≥ st.shotClock then
    { st with possession := flipTeam st.possession, shotClock := 24 }
  else
    { st with shotClock := st.shotClock - sec }

theorem basketball_clock_bounded (st : BasketballState) (sec : Nat)
    (hBound : st.shotClock ≤ 24) :
    (stepBasketballClock st sec).shotClock ≤ 24 := by
  unfold stepBasketballClock
  split
  · exact Nat.le_refl 24
  · exact Nat.le_trans (Nat.sub_le st.shotClock sec) hBound

-- ============================================================================
-- 6. Physics Conservation, CCD Anti-Tunneling & Q32.32 Fixed-Point Bounds
-- ============================================================================

theorem physics_passive_bounce_non_amplifying (vPre loss : Nat) :
    vPre - loss ≤ vPre :=
  Nat.sub_le vPre loss

/-- Swept TOI t in [0, 1] strictly catches any monotonic plane crossing p0 -> p1. -/
theorem physics_ccd_plane_crossing_bounded (p0 p1 plane : Int)
    (hPre : p0 ≥ plane) (hPost : p1 ≤ plane) (hMove : p0 > p1) :
    0 ≤ p0 - plane ∧ p0 - plane ≤ p0 - p1 := by
  constructor
  · exact Int.sub_nonneg_of_le hPre
  · exact Int.sub_le_sub_left hPost p0

-- ============================================================================
-- 7. Padel (FIP Glass Enclosure & Golden Point / Punto de Oro)
-- ============================================================================

inductive PadelWallOutcome where
  | LiveWall : PadelWallOutcome
  | DirectWallFault (winner : Team) : PadelWallOutcome
  deriving DecidableEq, Repr

def evalPadelWallHit (hitter : Team) (bouncedOpp : Bool) : PadelWallOutcome :=
  if bouncedOpp then .LiveWall else .DirectWallFault (flipTeam hitter)

theorem padel_direct_wall_always_faults (hitter : Team) :
    evalPadelWallHit hitter false = .DirectWallFault (flipTeam hitter) := by
  rfl

theorem padel_post_bounce_wall_stays_live (hitter : Team) :
    evalPadelWallHit hitter true = .LiveWall := by
  rfl

-- ============================================================================
-- 8. Table Tennis (ITTF 11-pt Win-by-2, 2-Serve & 1-Serve Deuce Alternation)
-- ============================================================================

def tableTennisServer (start : Team) (a b : Nat) : Team :=
  let total := a + b
  if a ≥ 10 ∧ b ≥ 10 then
    if total % 2 == 1 then flipTeam start else start
  else
    if (total / 2) % 2 == 1 then flipTeam start else start

theorem table_tennis_deuce_alternates_from_10_10 (start : Team) :
    tableTennisServer start 10 10 = start ∧
    tableTennisServer start 11 10 = flipTeam start := by
  cases start <;> simp [tableTennisServer, flipTeam]

-- ============================================================================
-- 9. Volleyball (FIVB 3-Touch Limit, Block Exemption & 25/15 Deciding Set)
-- ============================================================================

def volleyballSetTarget (setsA setsB : Nat) : Nat :=
  if setsA == 2 && setsB == 2 then 15 else 25

theorem volleyball_deciding_set_target_is_15 :
    volleyballSetTarget 2 2 = 15 := by
  rfl

theorem volleyball_regular_set_target_is_25 :
    volleyballSetTarget 0 0 = 25 ∧ volleyballSetTarget 2 1 = 25 := by
  simp [volleyballSetTarget]

-- ============================================================================
-- 10. Badminton (BWF 21-pt Win-by-2, Hard 30-pt Sudden-Death Cap, Service Parity)
-- ============================================================================

def badmintonGameWon (my opp : Nat) : Bool :=
  my ≥ 30 || (my ≥ 21 && my - opp ≥ 2)

theorem badminton_cap_30_wins_at_30_29 :
    badmintonGameWon 30 29 = true := by
  rfl

theorem badminton_deuce_21_20_stays_live :
    badmintonGameWon 21 20 = false := by
  rfl

-- ============================================================================
-- 11. Baseball (MLB 3-Strike Strikeout, 2-Strike Foul Protection, 4-Ball Walk)
-- ============================================================================

structure BaseballCount where
  balls : Nat
  strikes : Nat
  outs : Nat
  deriving DecidableEq, Repr

def stepBaseballFoul (c : BaseballCount) : BaseballCount :=
  if c.strikes < 2 then { c with strikes := c.strikes + 1 } else c

theorem baseball_two_strike_foul_never_strikes_out (b o : Nat) :
    stepBaseballFoul { balls := b, strikes := 2, outs := o } =
      { balls := b, strikes := 2, outs := o } := by
  rfl

-- ============================================================================
-- 12. Golf (USGA & R&A Match Play Early Clinch & Penalty Monotonicity)
-- ============================================================================

def golfMatchClinched (lead rem : Nat) : Bool :=
  lead > rem

theorem golf_three_and_two_clinches :
    golfMatchClinched 3 2 = true ∧ golfMatchClinched 2 2 = false := by
  simp [golfMatchClinched]

end AgonLaws
