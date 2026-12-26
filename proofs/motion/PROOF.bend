import Base
import ./motion.bend as M
import ./LAWS.bend as L

def last_false(a: Bool, b: Bool, +c: Bool, h: {c == False{} : Bool}) -> {Bool.and(a, Bool.and(b, c)) == False{} : Bool}:
  match a b:
    case False{} _:
      {==}
    case True{} False{}:
      {==}
    case True{} True{}:
      h

def mid_false(a: Bool, +b: Bool, c: Bool, h: {b == False{} : Bool}) -> {Bool.and(a, Bool.and(b, c)) == False{} : Bool}:
  match a:
    case False{}:
      {==}
    case True{}:
      %Equal.sym(Bool, b, False{}, h) : {Bool.and(_, c) == False{} : Bool}
      {==}

def first_false(+a: Bool, b: Bool, h: {a == False{} : Bool}) -> {Bool.and(a, b) == False{} : Bool}:
  %Equal.sym(Bool, a, False{}, h) : {Bool.and(_, b) == False{} : Bool}
  {==}

def L.nobody_vanishes(l, from, to):
  {==}

def L.no_bad_pose(xs, l, to, prev, bad, ys, h):
  match xs:
    case Nil{}:
      mid_false(M.step_ok(l, prev, bad), M.pose_ok(l, bad), M.go(ys, l, to, bad), h)
    case Con{+x, +t}:
      last_false(M.step_ok(l, prev, x), M.pose_ok(l, x), M.go(List.append(&2, M.Frame, t, bad <> ys), l, to, x), L.no_bad_pose(t, l, to, x, bad, ys, h))

def L.no_bad_step(xs, l, to, prev, a, b, ys, h):
  match xs:
    case Nil{}:
      last_false(M.step_ok(l, prev, a), M.pose_ok(l, a), M.go(b <> ys, l, to, a), first_false(M.step_ok(l, a, b), Bool.and(M.pose_ok(l, b), M.go(ys, l, to, b)), h))
    case Con{+x, +t}:
      last_false(M.step_ok(l, prev, x), M.pose_ok(l, x), M.go(List.append(&2, M.Frame, t, a <> b <> ys), l, to, x), L.no_bad_step(t, l, to, x, a, b, ys, h))

def L.no_early_exit(xs, l, to, prev, last, h):
  match xs:
    case Nil{}:
      last_false(M.step_ok(l, prev, last), M.pose_ok(l, last), M.covers(l, to, last), h)
    case Con{+x, +t}:
      last_false(M.step_ok(l, prev, x), M.pose_ok(l, x), M.go(List.append(&2, M.Frame, t, last <> Nil{}), l, to, x), L.no_early_exit(t, l, to, x, last, h))
