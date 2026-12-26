import Base
import ./motion.bend as M

# However long the recording and wherever the fault sits, one bad moment stops the whole release.

# a player who is never there cannot ship
law nobody_vanishes:
  for l: M.Limits
  for from: Nat
  for to: Nat
  {M.may_ship(Nil{}, l, from, to) == False{} : Bool}

# a backward knee or a foot through the court, anywhere
law no_bad_pose:
  for xs: List<&2, M.Frame>
  for +l: M.Limits
  for +to: Nat
  for +prev: M.Frame
  for +bad: M.Frame
  for +ys: List<&2, M.Frame>
  for h: {M.pose_ok(l, bad) == False{} : Bool}
  {M.go(List.append(&2, M.Frame, xs, bad <> ys), l, to, prev) == False{} : Bool}

# a teleport, a gap or time running backwards, between any two neighbours
law no_bad_step:
  for xs: List<&2, M.Frame>
  for +l: M.Limits
  for +to: Nat
  for +prev: M.Frame
  for +a: M.Frame
  for +b: M.Frame
  for +ys: List<&2, M.Frame>
  for h: {M.step_ok(l, a, b) == False{} : Bool}
  {M.go(List.append(&2, M.Frame, xs, a <> b <> ys), l, to, prev) == False{} : Bool}

# leaving before the rally is over
law no_early_exit:
  for xs: List<&2, M.Frame>
  for +l: M.Limits
  for +to: Nat
  for +prev: M.Frame
  for +last: M.Frame
  for h: {M.covers(l, to, last) == False{} : Bool}
  {M.go(List.append(&2, M.Frame, xs, last <> Nil{}), l, to, prev) == False{} : Bool}
