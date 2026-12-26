import Base

# May this body be shown? Whole millimetres and milliseconds, no floats. Whoever builds a track is not trusted; this file is.
# Coordinates carry an offset so they are never negative. Arithmetic past 2^48 stops the program instead of wrapping.

type Pt is Data:
  Pt{x: Nat, y: Nat, z: Nat}

# w: a whole number no larger than the hip width, so the knee limit is only ever stricter than asked
type Frame is Data:
  Frame{t: Nat, hl: Pt, hr: Pt, kl: Pt, kr: Pt, al: Pt, ar: Pt, low: Nat, w: Nat}

# run: mm per ms | gap: longest wait between frames | floor: lowest foot height | bend: how far a knee may sit behind the leg
type Limits is Data:
  Limits{run: Nat, gap: Nat, floor: Nat, bend: Nat}

type Z is Data:
  Z{p: Nat, n: Nat}

def Z.diff(+a: Nat, +b: Nat) -> Z:
  Z{Nat.sub(a, b), Nat.sub(b, a)}

def Z.add(a: Z, b: Z) -> Z:
  match a b:
    case Z{p, n} Z{q, m}:
      Z{(p + q : Nat), (n + m : Nat)}

def Z.mul(a: Z, b: Z) -> Z:
  match a b:
    case Z{+p, +n} Z{+q, +m}:
      Z{(p * q + n * m : Nat), (p * m + n * q : Nat)}

# a - b <= r
def Z.within(a: Z, b: Z, r: Nat) -> Bool:
  match a b:
    case Z{p, n} Z{q, m}:
      Nat.is_le((p + m : Nat), (r + n + q : Nat))

def sq(+a: Nat) -> Nat:
  (a * a : Nat)

def apart(+a: Nat, +b: Nat) -> Nat:
  (Nat.sub(a, b) + Nat.sub(b, a) : Nat)

def dot2(+ax: Z, +az: Z, +bx: Z, +bz: Z) -> Z:
  Z.add(Z.mul(ax, bx), Z.mul(az, bz))

# left and right hip, knee, ankle: (K.L)(L.f) - (K.f)(L.L) <= bend * w * (L.L), where f points forward from the hips
def knee.go(+kx: Z, +ky: Z, +kz: Z, +lx: Z, +ly: Z, +lz: Z, +fx: Z, +fz: Z, +ll: Nat, +room: Nat) -> Bool:
  Z.within(Z.mul(Z.add(dot2(kx, kz, lx, lz), Z.mul(ky, ly)), dot2(lx, lz, fx, fz)), Z.mul(dot2(kx, kz, fx, fz), Z{ll, 0n}), (room * ll : Nat))

def knee_ok(l: Pt, r: Pt, h: Pt, k: Pt, a: Pt, room: Nat) -> Bool:
  match l r h k a:
    case Pt{+lx, ly, +lz} Pt{+rx, ry, +rz} Pt{+hx, +hy, +hz} Pt{+kx, +ky, +kz} Pt{+ax, +ay, +az}:
      knee.go(Z.diff(kx, hx), Z.diff(ky, hy), Z.diff(kz, hz), Z.diff(ax, hx), Z.diff(ay, hy), Z.diff(az, hz), Z.diff(rz, lz), Z.diff(lx, rx),
        (sq(apart(ax, hx)) + sq(apart(ay, hy)) + sq(apart(az, hz)) : Nat), room)

def width_ok(l: Pt, r: Pt, +w: Nat) -> Bool:
  match l r:
    case Pt{+lx, ly, +lz} Pt{+rx, ry, +rz}:
      Nat.is_le(sq(w), (sq(apart(lx, rx)) + sq(apart(lz, rz)) : Nat))

def pose_ok(l: Limits, f: Frame) -> Bool:
  match l f:
    case Limits{run, gap, floor, +bend} Frame{t, +hl, +hr, kl, kr, al, ar, low, +w}:
      Nat.is_le(floor, low) && width_ok(hl, hr, w) && knee_ok(hl, hr, hl, kl, al, (bend * w : Nat)) && knee_ok(hl, hr, hr, kr, ar, (bend * w : Nat))

# twice the hip centre is left + right, so the reach is doubled too
def reach_ok(al: Pt, ar: Pt, bl: Pt, br: Pt, +reach: Nat) -> Bool:
  match al ar bl br:
    case Pt{ax, _, az} Pt{cx, _, cz} Pt{bx, _, bz} Pt{dx, _, dz}:
      Nat.is_le((sq(apart((ax + cx : Nat), (bx + dx : Nat))) + sq(apart((az + cz : Nat), (bz + dz : Nat))) : Nat), sq((reach + reach : Nat)))

def step_ok(l: Limits, a: Frame, b: Frame) -> Bool:
  match l a b:
    case Limits{run, gap, _, _} Frame{+s, al, ar, _, _, _, _, _, _} Frame{+t, bl, br, _, _, _, _, _, _}:
      Nat.is_lt(s, t) && Nat.is_le(Nat.sub(t, s), gap) && reach_ok(al, ar, bl, br, (run * Nat.sub(t, s) : Nat))

def covers(l: Limits, to: Nat, f: Frame) -> Bool:
  match l f:
    case Limits{_, gap, _, _} Frame{t, _, _, _, _, _, _, _, _}:
      Nat.is_le(to, (t + gap : Nat))

def starts(l: Limits, from: Nat, f: Frame) -> Bool:
  match l f:
    case Limits{_, gap, _, _} Frame{t, _, _, _, _, _, _, _, _}:
      Nat.is_le(t, (from + gap : Nat))

def go(xs: List<&2, Frame>, +l: Limits, +to: Nat, +prev: Frame) -> Bool:
  match xs:
    case Nil{}:
      covers(l, to, prev)
    case Con{+h, t}:
      Bool.and(step_ok(l, prev, h), Bool.and(pose_ok(l, h), go(t, l, to, h)))

# the whole question: is this player there, whole and moving like a person from `from` to `to`?
def may_ship(xs: List<&2, Frame>, +l: Limits, from: Nat, +to: Nat) -> Bool:
  match xs:
    case Nil{}:
      False{}
    case Con{+h, t}:
      Bool.and(starts(l, from, h), Bool.and(pose_ok(l, h), go(t, l, to, h)))
