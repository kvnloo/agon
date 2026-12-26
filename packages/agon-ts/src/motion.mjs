function word_to_u32(w) {
  let x = 0;
  for (let i = 0; w.$ === "WCon"; i++) {
    x |= Number(w.head) << i;
    w = w.tail;
  }
  return x >>> 0;
}

function u32_to_word(x) {
  let w = {$: "WNil"};
  for (let i = 31; i >= 0; i--) {
    w = {$: "WCon", head: ((x >>> i) & 1) === 1, tail: w};
  }
  return w;
}

function cmp_new(a, b) {
  return {$: a < b ? "LT" : a === b ? "EQ" : "GT"};
}

function tup_new(a, b) {
  return {$: "Tuple", fst: a, snd: b};
}

function nat_divmod(a, b) {
  return tup_new(b && Math.trunc(a / b), b ? a % b : a);
}

function nat_chk(n) {
  if (n > 281474976710655) {
    throw "bend: a Nat past the largest immediate 2^48-1";
  }
  return n;
}

function nat_in(n) {
  if (!Number.isInteger(n) || n < 0 || n > 2 ** 53) {
    throw "bend: expected a Nat host number: an integer from 0 to 2^53";
  }
  return n;
}

function f32_show(x) {
  let s = "nan";
  for (let p = 1; x === x && p <= 9 && f32_round(s) !== x; p += 1) {
    s = String(Number(x.toExponential(p - 1)));
  }
  return (Object.is(x, -0) ? "-0" : s).replace("Infinity", "inf");
}

function f32_bits(x) {
  return new Uint32Array(new Float32Array([x]).buffer)[0];
}

function f32_from_bits(u) {
  return new Float32Array(new Uint32Array([u]).buffer)[0];
}

function f32_read(s) {
  const re = /^[\t\n\v\f\r ]*[+-]?((\d+(?:\.\d*)?|\.\d+)(e[+-]?\d+)?|inf(inity)?|nan)$/i;
  return re.test(s) ? {$: "Some", value: f32_round(
    s.replace(/inf\w*/i, "Infinity"))} : {$: "None"};
}

const f32_round = function f32_round(s) {
  const d = Number(s);
  const a = Math.abs(d);
  const f = Math.fround(a);
  const g = 2 * a - Math.min(f, 2 ** 128);
  if (g === f || Math.fround(g) !== g || g === Infinity) {
    return Math.sign(d) * f;
  }
  let k = 0;
  while (a * 2 ** k % 1 !== 0) {
    k += 1;
  }
  const [, i, r, e] = /(\d*)\.?(\d*)(?:e([+-]?\d+))?$/i.exec(s);
  const n = Number(e ?? 0) - r.length;
  const x = BigInt(i + r) * 2n ** BigInt(k) * 10n ** BigInt(Math.max(n, 0));
  const y = BigInt(a * 2 ** k) * 10n ** BigInt(Math.max(-n, 0));
  return Math.sign(d) * (x === y || x > y !== g > f ? f : g);
};

const char_new = function char_new(c) {
  return c < 55296 || c >= 57344 && c <= 1114111 ? String.fromCodePoint(c) : String.fromCharCode(56320, c >>> 22, c >>> 11 & 2047, c & 2047);
};

function char_len(s, at = 0) {
  return s[at] === "\uDC00" ? 4 : s.codePointAt(at) > 0xFFFF ? 2 : 1;
}

function char_code(s) {
  return s.length < 4 ? s.codePointAt(0)
    : (s.charCodeAt(1) << 22 | s.charCodeAt(2) << 11 | s.charCodeAt(3)) >>> 0;
}

function string_contains(s, p) {
  // A match starts at a Char, not inside a packed U32 code.
  for (let at = 0; at <= s.length; at += char_len(s, at)) {
    if (s.startsWith(p, at)) {
      return true;
    }
  }
  return false;
}

function str_out(s) {
  return s.replace(/\uDC00[^]{3}/gu, "\uFFFD");
}

function str_in(s) {
  return s.replace(/\p{Cs}/gu, "\uFFFD");
}

// Array
// =====

function array_new(d, v, lgs) {
  if (d > 31 - lgs) {
    throw "bend: an array past the deepest block class 31 (depth + log2 words per cell)";
  }
  return Array(2 ** d).fill(v);
}

function array_node(a, b) {
  if (a.length !== b.length) {
    throw "bend: runtime fail-stop";
  }
  return a.concat(b);
}

function array_rmw(a, i, f) {
  const old = a[i %= a.length];
  a[i] = f(old);
  return tup_new(a, old);
}

// Run
// ===

function run_tail(f, x) {
  return {$: "$JMP", f: f.j?.f === f ? f.j : f, x};
}

function run_clo(j) {
  const f = (x) => run_loop(j(x));
  f.j = j;
  j.f = f;
  return f;
}

function run_loop(r) {
  while (r !== null && typeof r === "object" && r.$ === "$JMP") {
    r = r.f(r.x);
  }
  return r;
}

function run_lib(f, n) {
  return (...a) => a.length < n ? run_lib((...b) => f(...a, ...b), n - a.length)
    : run_loop(f(...a));
}

// Effect
// ======

const $0eff = Object.create(null);
const io_file_append = new Set();

function io_eff(k, run) {
  if (arguments.length > 2) {
    throw new Error("bend: " + k + " takes no need: an effect that waits parks itself");
  }
  if (k in $0eff) {
    throw new Error("bend: two effects register " + k);
  }
  $0eff[k] = run;
}
// Program
// =======

function $Z_diff(_a_0, _b_0) {
  return {$: "Z", "p": (_a_0 < _b_0 ? 0 : _a_0 - _b_0), "n": (_b_0 < _a_0 ? 0 : _b_0 - _a_0)};
}

function $Z_add(_a_0, _b_0) {
  const _p_0 = _a_0["p"];
  const _n_0 = _a_0["n"];
  const _q_0 = _b_0["p"];
  const _m_0 = _b_0["n"];
  return {$: "Z", "p": nat_chk(_p_0 + _q_0), "n": nat_chk(_n_0 + _m_0)};
}

function $Z_mul(_a_0, _b_0) {
  const _p_0 = _a_0["p"];
  const _n_0 = _a_0["n"];
  const _q_0 = _b_0["p"];
  const _m_0 = _b_0["n"];
  const _x_0 = nat_chk(_p_0 * _q_0);
  const _x_1 = nat_chk(_n_0 * _m_0);
  const _x_2 = nat_chk(_p_0 * _m_0);
  const _x_3 = nat_chk(_n_0 * _q_0);
  return {$: "Z", "p": nat_chk(_x_0 + _x_1), "n": nat_chk(_x_2 + _x_3)};
}

function $Z_within(_a_0, _b_0, _r_0) {
  const _p_0 = _a_0["p"];
  const _n_0 = _a_0["n"];
  const _q_0 = _b_0["p"];
  const _m_0 = _b_0["n"];
  const _x_0 = nat_chk(_r_0 + _n_0);
  return $Nat_is_le(nat_chk(_p_0 + _m_0), nat_chk(_x_0 + _q_0));
}

function $sq(_a_0) {
  return nat_chk(_a_0 * _a_0);
}

function $apart(_a_0, _b_0) {
  const _x_0 = (_a_0 < _b_0 ? 0 : _a_0 - _b_0);
  const _x_1 = (_b_0 < _a_0 ? 0 : _b_0 - _a_0);
  return nat_chk(_x_0 + _x_1);
}

function $dot2(_ax_0, _az_0, _bx_0, _bz_0) {
  return $Z_add($$Z_mul(_ax_0, _bx_0), $$Z_mul(_az_0, _bz_0));
}

function $knee_go(_kx_0, _ky_0, _kz_0, _lx_0, _ly_0, _lz_0, _fx_0, _fz_0, _ll_0, _room_0) {
  return $Z_within($$Z_mul($$Z_add($$dot2(_kx_0, _kz_0, _lx_0, _lz_0), $$Z_mul(_ky_0, _ly_0)), $$dot2(_lx_0, _lz_0, _fx_0, _fz_0)), $$Z_mul($$dot2(_kx_0, _kz_0, _fx_0, _fz_0), {$: "Z", "p": _ll_0, "n": 0}), nat_chk(_room_0 * _ll_0));
}

function $knee_ok(_l_0, _r_0, _h_0, _k_0, _a_0, _room_0) {
  const _lx_0 = _l_0["x"];
  const _lz_0 = _l_0["z"];
  const _rx_0 = _r_0["x"];
  const _rz_0 = _r_0["z"];
  const _hx_0 = _h_0["x"];
  const _hy_0 = _h_0["y"];
  const _hz_0 = _h_0["z"];
  const _kx_0 = _k_0["x"];
  const _ky_0 = _k_0["y"];
  const _kz_0 = _k_0["z"];
  const _ax_0 = _a_0["x"];
  const _ay_0 = _a_0["y"];
  const _az_0 = _a_0["z"];
  const _x_0 = $$sq($$apart(_ax_0, _hx_0));
  const _x_1 = $$sq($$apart(_ay_0, _hy_0));
  const _x_2 = nat_chk(_x_0 + _x_1);
  const _x_3 = $$sq($$apart(_az_0, _hz_0));
  return $knee_go($$Z_diff(_kx_0, _hx_0), $$Z_diff(_ky_0, _hy_0), $$Z_diff(_kz_0, _hz_0), $$Z_diff(_ax_0, _hx_0), $$Z_diff(_ay_0, _hy_0), $$Z_diff(_az_0, _hz_0), $$Z_diff(_rz_0, _lz_0), $$Z_diff(_lx_0, _rx_0), nat_chk(_x_2 + _x_3), _room_0);
}

function $width_ok(_l_0, _r_0, _w_0) {
  const _lx_0 = _l_0["x"];
  const _lz_0 = _l_0["z"];
  const _rx_0 = _r_0["x"];
  const _rz_0 = _r_0["z"];
  const _x_0 = $$sq($$apart(_lx_0, _rx_0));
  const _x_1 = $$sq($$apart(_lz_0, _rz_0));
  return $Nat_is_le($$sq(_w_0), nat_chk(_x_0 + _x_1));
}

function $pose_ok(_l_0, _f_0) {
  const _floor_0 = _l_0["floor"];
  const _bend_0 = _l_0["bend"];
  const _hl_0 = _f_0["hl"];
  const _hr_0 = _f_0["hr"];
  const _kl_0 = _f_0["kl"];
  const _kr_0 = _f_0["kr"];
  const _al_0 = _f_0["al"];
  const _ar_0 = _f_0["ar"];
  const _low_0 = _f_0["low"];
  const _w_0 = _f_0["w"];
  return $Bool_and($$Bool_and($$Bool_and($$Nat_is_le(_floor_0, _low_0), $$width_ok(_hl_0, _hr_0, _w_0)), $$knee_ok(_hl_0, _hr_0, _hl_0, _kl_0, _al_0, nat_chk(_bend_0 * _w_0))), $$knee_ok(_hl_0, _hr_0, _hr_0, _kr_0, _ar_0, nat_chk(_bend_0 * _w_0)));
}

function $reach_ok(_al_0, _ar_0, _bl_0, _br_0, _reach_0) {
  const _ax_0 = _al_0["x"];
  const _az_0 = _al_0["z"];
  const _cx_0 = _ar_0["x"];
  const _cz_0 = _ar_0["z"];
  const _bx_0 = _bl_0["x"];
  const _bz_0 = _bl_0["z"];
  const _dx_0 = _br_0["x"];
  const _dz_0 = _br_0["z"];
  const _x_0 = $$sq($$apart(nat_chk(_ax_0 + _cx_0), nat_chk(_bx_0 + _dx_0)));
  const _x_1 = $$sq($$apart(nat_chk(_az_0 + _cz_0), nat_chk(_bz_0 + _dz_0)));
  return $Nat_is_le(nat_chk(_x_0 + _x_1), $$sq(nat_chk(_reach_0 + _reach_0)));
}

function $step_ok(_l_0, _a_0, _b_0) {
  const _run_0 = _l_0["run"];
  const _gap_0 = _l_0["gap"];
  const _s_0 = _a_0["t"];
  const _al_0 = _a_0["hl"];
  const _ar_0 = _a_0["hr"];
  const _t_0 = _b_0["t"];
  const _bl_0 = _b_0["hl"];
  const _br_0 = _b_0["hr"];
  const _x_0 = (_t_0 < _s_0 ? 0 : _t_0 - _s_0);
  return $Bool_and($$Bool_and((_s_0 < _t_0), $$Nat_is_le((_t_0 < _s_0 ? 0 : _t_0 - _s_0), _gap_0)), $$reach_ok(_al_0, _ar_0, _bl_0, _br_0, nat_chk(_run_0 * _x_0)));
}

function $covers(_l_0, _to_0, _f_0) {
  const _gap_0 = _l_0["gap"];
  const _t_0 = _f_0["t"];
  return $Nat_is_le(_to_0, nat_chk(_t_0 + _gap_0));
}

function $starts(_l_0, _from_0, _f_0) {
  const _gap_0 = _l_0["gap"];
  const _t_0 = _f_0["t"];
  return $Nat_is_le(_t_0, nat_chk(_from_0 + _gap_0));
}

function $go(_xs_0, _l_0, _to_0, _prev_0) {
  if (_xs_0.$ === "Nil") {
    return $covers(_l_0, _to_0, _prev_0);
  } else {
    const _h_0 = _xs_0["head"];
    const _t_0 = _xs_0["tail"];
    return $Bool_and($$step_ok(_l_0, _prev_0, _h_0), $$Bool_and($$pose_ok(_l_0, _h_0), $$go(_t_0, _l_0, _to_0, _h_0)));
  }
}

function $may_ship(_xs_0, _l_0, _from_0, _to_0) {
  if (_xs_0.$ === "Nil") {
    return false;
  } else {
    const _h_0 = _xs_0["head"];
    const _t_0 = _xs_0["tail"];
    return $Bool_and($$starts(_l_0, _from_0, _h_0), $$Bool_and($$pose_ok(_l_0, _h_0), $$go(_t_0, _l_0, _to_0, _h_0)));
  }
}

function $Nat_is_le(_a_0, _b_0) {
  return $Cmp_is_le(cmp_new(_a_0, _b_0));
}

function $Bool_and(_a_0, _b_0) {
  if (!_a_0) {
    return false;
  } else {
    return _b_0;
  }
}

function $Cmp_is_le(_c_0) {
  if (_c_0.$ === "GT") {
    return false;
  } else {
    return true;
  }
}

const $$Z_mul = $Z_mul;
const $$dot2 = $dot2;
const $$Z_add = $Z_add;
const $$Z_diff = $Z_diff;
const $$apart = $apart;
const $$sq = $sq;
const $$Nat_is_le = $Nat_is_le;
const $$width_ok = $width_ok;
const $$Bool_and = $Bool_and;
const $$knee_ok = $knee_ok;
const $$reach_ok = $reach_ok;
const $$step_ok = $step_ok;
const $$pose_ok = $pose_ok;
const $$go = $go;
const $$starts = $starts;export default {
  "Z.diff": run_lib((a0,a1) => run_loop($Z_diff(nat_in(a0),nat_in(a1))), 2),
  "Z.add": run_lib((a0,a1) => run_loop($Z_add(a0,a1)), 2),
  "Z.mul": run_lib((a0,a1) => run_loop($Z_mul(a0,a1)), 2),
  "Z.within": run_lib((a0,a1,a2) => run_loop($Z_within(a0,a1,nat_in(a2))), 3),
  "sq": run_lib((a0) => run_loop($sq(nat_in(a0))), 1),
  "apart": run_lib((a0,a1) => run_loop($apart(nat_in(a0),nat_in(a1))), 2),
  "dot2": run_lib((a0,a1,a2,a3) => run_loop($dot2(a0,a1,a2,a3)), 4),
  "knee.go": run_lib((a0,a1,a2,a3,a4,a5,a6,a7,a8,a9) => run_loop($knee_go(a0,a1,a2,a3,a4,a5,a6,a7,nat_in(a8),nat_in(a9))), 10),
  "knee_ok": run_lib((a0,a1,a2,a3,a4,a5) => run_loop($knee_ok(a0,a1,a2,a3,a4,nat_in(a5))), 6),
  "width_ok": run_lib((a0,a1,a2) => run_loop($width_ok(a0,a1,nat_in(a2))), 3),
  "pose_ok": run_lib((a0,a1) => run_loop($pose_ok(a0,a1)), 2),
  "reach_ok": run_lib((a0,a1,a2,a3,a4) => run_loop($reach_ok(a0,a1,a2,a3,nat_in(a4))), 5),
  "step_ok": run_lib((a0,a1,a2) => run_loop($step_ok(a0,a1,a2)), 3),
  "covers": run_lib((a0,a1,a2) => run_loop($covers(a0,nat_in(a1),a2)), 3),
  "starts": run_lib((a0,a1,a2) => run_loop($starts(a0,nat_in(a1),a2)), 3),
  "go": run_lib((a0,a1,a2,a3) => run_loop($go(a0,a1,nat_in(a2),a3)), 4),
  "may_ship": run_lib((a0,a1,a2,a3) => run_loop($may_ship(a0,a1,nat_in(a2),nat_in(a3))), 4),
};
