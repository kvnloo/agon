// Agon Non-Authoritative GPU Batch Physics Kernel — WebGPU (WGSL)
// License: GNU AGPL-3.0-or-later (https://github.com/kvnloo/agon)
//
// Strictly gated behind the Agon Determinism Firewall: for non-authoritative RL rollouts,
// Monte-Carlo shot-value search, and player-twin fitting ONLY.

const EPS: f32 = 1.0e-6;
const SEP: f32 = 1.0e-6;
const TAU: f32 = 6.283185307179586;
const MAX_SUB_IMPACTS: u32 = 4u;

const FLAG_SCORED_POS_X: u32 = 1u << 1u;
const FLAG_SCORED_NEG_X: u32 = 1u << 2u;
const FLAG_SHOT_POINTS_SHIFT: u32 = 3u;
const FLAG_SHOT_POINTS_MASK: u32 = 7u << 3u;
const FLAG_HIT_NET: u32 = 1u << 6u;
const FLAG_HIT_RIM_OR_BOARD: u32 = 1u << 7u;
const FLAG_HIT_GOAL_POST: u32 = 1u << 8u;
const FLAG_LAST_BOUNCE_IN_BOUNDS: u32 = 1u << 9u;

const COL_GROUND: u32 = 1u;
const COL_NET_MESH: u32 = 2u;
const COL_NET_CORD: u32 = 3u;
const COL_NET_POST: u32 = 4u;
const COL_BACKBOARD: u32 = 5u;
const COL_RIM: u32 = 6u;
const COL_GOAL_POST: u32 = 7u;
const COL_CROSSBAR: u32 = 8u;
const COL_WALL_GLASS: u32 = 9u;
const COL_WALL_MESH: u32 = 10u;

struct GpuSportParams {
    sport_id: u32,
    aero_model: u32,
    steps_per_dispatch: u32,
    world_count: u32,

    dt: f32,
    half_dt: f32,
    sixth_dt: f32,
    gravity: f32,

    mass_kg: f32,
    radius_m: f32,
    inertia_factor: f32,
    cd_base: f32,

    cd_broadside: f32,
    spin_decay_rate: f32,
    re_factor: f32,
    half_rho_area_inv_mass: f32,

    drag_k_base: f32,
    drag_k_broadside: f32,
    magnus_k_r: f32,
    knuckle_freq_k: f32,

    surface_cor: f32,
    surface_mu: f32,
    half_length_x: f32,
    half_width_z: f32,

    containment_x: f32,
    containment_y: f32,
    containment_z: f32,
    sim_hz: u32,

    net_present: u32,
    net_center_height: f32,
    net_post_height: f32,
    net_post_half_span: f32,

    net_post_radius: f32,
    net_cor_mesh: f32,
    net_cor_cord: f32,
    net_cor_post: f32,

    hoop_present: u32,
    hoop_x: f32,
    rim_y: f32,
    rim_radius: f32,

    tube_radius: f32,
    backboard_x: f32,
    backboard_half_w: f32,
    backboard_min_y: f32,

    backboard_max_y: f32,
    cor_rim: f32,
    cor_backboard: f32,
    mu_rim: f32,

    three_pt_radius: f32,
    three_pt_corner_z: f32,
    goal_present: u32,
    goal_upright_above: u32,

    goal_line_x: f32,
    goal_half_width_z: f32,
    goal_crossbar_y: f32,
    goal_upright_top_y: f32,

    goal_post_radius: f32,
    goal_cor_post: f32,
    enclosure_present: u32,
    net_bottom_height: f32,

    wall_cor_glass: f32,
    wall_mu_glass: f32,
    wall_cor_mesh: f32,
    wall_mu_mesh: f32,
    magnus_spin_floor: f32,
    backspin_cl_scale: f32,
    bounce_reference_speed: f32,
    bounce_mid_speed: f32,
    bounce_high_speed: f32,
    bounce_mid_cor_ratio: f32,
    bounce_high_cor_ratio: f32,
    bounce_tangential_cor: f32,
};

struct GpuWorldState {
    px: f32,
    py: f32,
    pz: f32,
    tick: u32,

    vx: f32,
    vy: f32,
    vz: f32,
    rng_seed_lo: u32,

    wx: f32,
    wy: f32,
    wz: f32,
    rng_seed_hi: u32,

    ox: f32,
    oy: f32,
    oz: f32,
    flags: u32,

    shot_ox: f32,
    shot_oz: f32,
    bounce_count: u32,
    in_bounds_bounces: u32,

    net_crossings: u32,
    passivity_violations: u32,
    last_collision_kind: u32,
    reserved: u32,
};

@group(0) @binding(0) var<uniform> params: GpuSportParams;
@group(0) @binding(1) var<storage, read_write> worlds: array<GpuWorldState>;

struct BallDeriv {
    dpos: vec3<f32>,
    dvel: vec3<f32>,
    domega: vec3<f32>,
    dori: vec3<f32>,
};

struct ImpactHit {
    hit: bool,
    toi: f32,
    kind: u32,
    normal: vec3<f32>,
    cor: f32,
    mu: f32,
    pos: vec3<f32>,
};

fn safe_norm(v: vec3<f32>) -> vec3<f32> {
    let n = length(v);
    if (n > 1.0e-12) { return v / n; }
    return vec3<f32>(0.0);
}

fn ball_ke(vel: vec3<f32>, omega: vec3<f32>) -> f32 {
    let r = params.radius_m;
    return 0.5 * params.mass_kg * (dot(vel, vel) + params.inertia_factor * r * r * dot(omega, omega));
}

fn eval_ball_deriv(vel: vec3<f32>, omega: vec3<f32>, ori: vec3<f32>, tick: u32, seed_lo: u32) -> BallDeriv {
    let v_norm = length(vel);
    var accel = vec3<f32>(0.0, -params.gravity, 0.0);
    var dori = vec3<f32>(0.0);

    if (v_norm > EPS) {
        let w_norm = length(omega);
        var drag_scalar: f32 = 0.0;
        if (params.aero_model == 0u || params.aero_model == 1u) {
            drag_scalar = params.drag_k_base * v_norm;
        } else if (params.aero_model == 2u) {
            let re = v_norm * params.re_factor;
            let t = clamp((re - 130000.0) * 1.0e-5, 0.0, 1.0);
            let sm = t * t * (3.0 - 2.0 * t);
            let cd = mix(params.cd_base, params.cd_broadside, sm);
            drag_scalar = params.half_rho_area_inv_mass * cd * v_norm;
        } else if (params.aero_model == 3u) {
            let cos_a = min(abs(dot(ori, vel)) / v_norm, 1.0);
            let cos2 = cos_a * cos_a;
            drag_scalar = (params.drag_k_base * cos2 + params.drag_k_broadside * (1.0 - cos2)) * v_norm;
        } else if (params.aero_model == 4u) {
            let v_hat = vel / v_norm;
            let align = clamp(dot(ori, v_hat), -1.0, 1.0);
            let misalign = clamp(1.0 - align, 0.0, 1.0);
            let drag_k = mix(params.drag_k_base, params.drag_k_broadside, misalign);
            drag_scalar = drag_k * v_norm;
        } else if (params.aero_model == 5u) {
            let s_t = select(0.0, clamp((params.radius_m * w_norm / v_norm) * 2.5, 0.0, 1.0), w_norm > EPS);
            let cd = mix(params.cd_base, params.cd_broadside, s_t);
            drag_scalar = params.half_rho_area_inv_mass * cd * v_norm;
        } else {
            let re = v_norm * params.re_factor;
            let t = clamp((re - 45000.0) * 2.0e-5, 0.0, 1.0);
            let sm = t * t * (3.0 - 2.0 * t);
            let cd_re = mix(params.cd_base, params.cd_broadside, sm);
            let cd = select(cd_re, cd_re + 0.18 * min(params.radius_m * w_norm / v_norm, 0.5), w_norm > EPS);
            drag_scalar = params.half_rho_area_inv_mass * cd * v_norm;
        }
        accel = accel - vel * drag_scalar;

        if (w_norm > EPS && params.aero_model != 4u) {
            let floor_s = select(params.magnus_spin_floor, 0.18, params.aero_model == 6u);
            let denom = params.radius_m * w_norm + floor_s * v_norm;
            let lift = cross(omega, vel);
            let upward_share = clamp(lift.y / (w_norm * v_norm), 0.0, 1.0);
            let lift_scale = 1.0 - (1.0 - params.backspin_cl_scale) * upward_share;
            accel = accel + lift * (params.magnus_k_r * (v_norm / denom) * lift_scale);
            if (params.aero_model == 5u) {
                let v_hat = vel / v_norm;
                let o_dot_v = dot(ori, v_hat);
                let o_perp = ori - v_hat * o_dot_v;
                let spin_gate = w_norm / (w_norm + 60.0);
                let ssw_amp = params.half_rho_area_inv_mass * 0.085 * v_norm * v_norm * (2.0 * o_dot_v * spin_gate);
                accel = accel + o_perp * ssw_amp;
            }
        }

        if ((params.sport_id == 2u || params.sport_id == 7u) && w_norm < 12.0 && v_norm > 8.0) {
            let v_hat = vel / v_norm;
            let phase_seed = f32(seed_lo ^ 0x7f4a7c15u) * 2.3283064365386963e-10;
            let t_sec = f32(tick) * params.dt;
            let angle = TAU * (params.knuckle_freq_k * v_norm) * t_sec + phase_seed;
            let lat = safe_norm(vec3<f32>(-v_hat.z, 0.0, v_hat.x));
            let up = safe_norm(cross(v_hat, lat));
            let amp = params.half_rho_area_inv_mass * v_norm * v_norm * 0.18;
            accel = accel + lat * (sin(angle) * amp) + up * (cos(angle * 1.37 + 1.0) * amp * 0.5);
        }

        if (params.aero_model == 3u) {
            let v_hat = vel / v_norm;
            let axial = abs(dot(omega, ori));
            let stab = clamp(axial / (axial + 25.0), 0.0, 1.0);
            dori = (v_hat - ori) * (3.2 * stab) + cross(ori, v_hat) * (1.4 * (1.0 - 0.5 * stab));
        } else if (params.aero_model == 4u) {
            let v_hat = vel / v_norm;
            let align = clamp(dot(ori, v_hat), -1.0, 1.0);
            dori = (v_hat - ori) * 32.0;
            if (align < -0.95) {
                let perp = vec3<f32>(v_hat.z, 0.0, -v_hat.x);
                let kick_dir = select(vec3<f32>(1.0, 0.0, 0.0), safe_norm(perp), length(perp) > EPS);
                dori = dori + kick_dir * 12.0;
            }
        }
    }

    return BallDeriv(vel, accel, omega * (-params.spin_decay_rate), dori);
}

fn ground_restitution_scale(speed: f32) -> f32 {
    if (params.bounce_high_speed == 0.0) { return 1.0; }
    if (speed <= params.bounce_mid_speed) {
        let t = (speed - params.bounce_reference_speed) / (params.bounce_mid_speed - params.bounce_reference_speed);
        return mix(1.0, params.bounce_mid_cor_ratio, clamp(t, 0.0, 1.0));
    }
    let t = (speed - params.bounce_mid_speed) / (params.bounce_high_speed - params.bounce_mid_speed);
    return mix(params.bounce_mid_cor_ratio, params.bounce_high_cor_ratio, clamp(t, 0.0, 1.0));
}

fn swept_ground(p0: vec3<f32>, p1: vec3<f32>, vel: vec3<f32>) -> ImpactHit {
    let r = params.radius_m;
    if (p0.y >= r && p1.y < r) {
        let denom = p0.y - p1.y;
        let toi = select(0.0, clamp((p0.y - r) / denom, 0.0, 1.0), denom > 0.0);
        let hp = mix(p0, p1, toi);
        return ImpactHit(true, toi, COL_GROUND, vec3<f32>(0.0, 1.0, 0.0), params.surface_cor, params.surface_mu, vec3<f32>(hp.x, r, hp.z));
    }
    if (p0.y <= r + EPS && vel.y < -0.02) {
        return ImpactHit(true, 0.0, COL_GROUND, vec3<f32>(0.0, 1.0, 0.0), params.surface_cor, params.surface_mu, vec3<f32>(p0.x, r, p0.z));
    }
    return ImpactHit(false, 2.0, 0u, vec3<f32>(0.0), 0.0, 0.0, vec3<f32>(0.0));
}

fn swept_net_plane(p0: vec3<f32>, p1: vec3<f32>, vel: vec3<f32>) -> ImpactHit {
    let none = ImpactHit(false, 2.0, 0u, vec3<f32>(0.0), 0.0, 0.0, vec3<f32>(0.0));
    let r = params.radius_m;
    let dx = p1.x - p0.x;
    var toi: f32 = -1.0;
    var nx: f32 = 0.0;
    if (p0.x >= r && p1.x < r && dx < 0.0) {
        toi = clamp((p0.x - r) / (-dx), 0.0, 1.0); nx = 1.0;
    } else if (p0.x <= -r && p1.x > -r && dx > 0.0) {
        toi = clamp((-r - p0.x) / dx, 0.0, 1.0); nx = -1.0;
    } else if (abs(p0.x) < r && ((p0.x >= 0.0 && vel.x < 0.0) || (p0.x <= 0.0 && vel.x > 0.0))) {
        toi = 0.0; nx = select(-1.0, 1.0, p0.x >= 0.0);
    } else {
        return none;
    }
    let hp = mix(p0, p1, toi);
    if (abs(hp.z) > params.net_post_half_span) { return none; }
    let ratio = min(abs(hp.z) / max(params.net_post_half_span, EPS), 1.0);
    let h_net = params.net_center_height + (params.net_post_height - params.net_center_height) * ratio * ratio;
    if (hp.y - r > h_net || hp.y + r < params.net_bottom_height) { return none; }
    let cord_band = min(params.net_center_height * 0.08, 0.055);
    if (hp.y >= h_net - cord_band) {
        return ImpactHit(true, toi, COL_NET_CORD, safe_norm(vec3<f32>(nx * 0.82, 0.57, 0.0)), params.net_cor_cord, 0.35, vec3<f32>(nx * r, hp.y, hp.z));
    }
    return ImpactHit(true, toi, COL_NET_MESH, vec3<f32>(nx, 0.0, 0.0), params.net_cor_mesh, 0.45, vec3<f32>(nx * r, hp.y, hp.z));
}

fn rim_sdf(pos: vec3<f32>, hx: f32, rim_y: f32, rim_r: f32, r_sum: f32) -> vec4<f32> {
    let dx = pos.x - hx;
    let dy = pos.y - rim_y;
    let dz = pos.z;
    let rho = sqrt(dx * dx + dz * dz);
    let rad = rho - rim_r;
    let dist = sqrt(rad * rad + dy * dy);
    var n = vec3<f32>(0.0, 1.0, 0.0);
    if (rho > EPS && dist > EPS) {
        let cx = hx + rim_r * (dx / rho);
        let cz = rim_r * (dz / rho);
        n = vec3<f32>(pos.x - cx, dy, pos.z - cz) / dist;
    }
    return vec4<f32>(n, dist - r_sum);
}

fn swept_vertical_cyl_xz(
    p0: vec3<f32>, p1: vec3<f32>, vel: vec3<f32>,
    cx: f32, cz: f32, r_sum: f32, y_min: f32, y_max: f32,
) -> vec4<f32> {
    let ox = p0.x - cx;
    let oz = p0.z - cz;
    let dx = p1.x - p0.x;
    let dz = p1.z - p0.z;
    let a = dx * dx + dz * dz;
    let c = ox * ox + oz * oz - r_sum * r_sum;
    if (c <= 0.0) {
        if (ox * vel.x + oz * vel.z < 0.0 && p0.y >= y_min && p0.y <= y_max) {
            let n = safe_norm(vec3<f32>(ox, 0.0, oz));
            return vec4<f32>(0.0, n.x, 0.0, n.z);
        }
        return vec4<f32>(-1.0, 0.0, 0.0, 0.0);
    }
    if (a <= 1.0e-12) { return vec4<f32>(-1.0, 0.0, 0.0, 0.0); }
    let bh = ox * dx + oz * dz;
    if (bh >= 0.0) { return vec4<f32>(-1.0, 0.0, 0.0, 0.0); }
    let disc = bh * bh - a * c;
    if (disc < 0.0) { return vec4<f32>(-1.0, 0.0, 0.0, 0.0); }
    let toi = (-bh - sqrt(disc)) / a;
    if (toi < 0.0 || toi > 1.0) { return vec4<f32>(-1.0, 0.0, 0.0, 0.0); }
    let hit = mix(p0, p1, toi);
    if (hit.y < y_min || hit.y > y_max) { return vec4<f32>(-1.0, 0.0, 0.0, 0.0); }
    let n = safe_norm(vec3<f32>(hit.x - cx, 0.0, hit.z - cz));
    return vec4<f32>(toi, n.x, 0.0, n.z);
}

fn swept_horizontal_cyl_xy(
    p0: vec3<f32>, p1: vec3<f32>, vel: vec3<f32>,
    cx: f32, cy: f32, r_sum: f32, z_min: f32, z_max: f32,
) -> vec4<f32> {
    let ox = p0.x - cx;
    let oy = p0.y - cy;
    let dx = p1.x - p0.x;
    let dy = p1.y - p0.y;
    let a = dx * dx + dy * dy;
    let c = ox * ox + oy * oy - r_sum * r_sum;
    if (c <= 0.0) {
        if (ox * vel.x + oy * vel.y < 0.0 && p0.z >= z_min && p0.z <= z_max) {
            let n = safe_norm(vec3<f32>(ox, oy, 0.0));
            return vec4<f32>(0.0, n.x, n.y, 0.0);
        }
        return vec4<f32>(-1.0, 0.0, 0.0, 0.0);
    }
    if (a <= 1.0e-12) { return vec4<f32>(-1.0, 0.0, 0.0, 0.0); }
    let bh = ox * dx + oy * dy;
    if (bh >= 0.0) { return vec4<f32>(-1.0, 0.0, 0.0, 0.0); }
    let disc = bh * bh - a * c;
    if (disc < 0.0) { return vec4<f32>(-1.0, 0.0, 0.0, 0.0); }
    let toi = (-bh - sqrt(disc)) / a;
    if (toi < 0.0 || toi > 1.0) { return vec4<f32>(-1.0, 0.0, 0.0, 0.0); }
    let hit = mix(p0, p1, toi);
    if (hit.z < z_min || hit.z > z_max) { return vec4<f32>(-1.0, 0.0, 0.0, 0.0); }
    let n = safe_norm(vec3<f32>(hit.x - cx, hit.y - cy, 0.0));
    return vec4<f32>(toi, n.x, n.y, 0.0);
}

fn find_earliest_impact(p0: vec3<f32>, p1: vec3<f32>, vel: vec3<f32>) -> ImpactHit {
    var best = swept_ground(p0, p1, vel);
    if (params.net_present != 0u) {
        let r_sum = params.radius_m + params.net_post_radius;
        if (!((p0.x > r_sum && p1.x > r_sum) || (p0.x < -r_sum && p1.x < -r_sum))) {
            let max_y = params.net_post_height + params.radius_m;
            for (var s: i32 = -1; s <= 1; s = s + 2) {
                let res = swept_vertical_cyl_xz(p0, p1, vel, 0.0, f32(s) * params.net_post_half_span, r_sum, 0.0, max_y);
                if (res.x >= 0.0) {
                    let cand = ImpactHit(true, res.x, COL_NET_POST, vec3<f32>(res.y, 0.0, res.w), params.net_cor_post, 0.35, mix(p0, p1, res.x));
                    if (!best.hit || cand.toi < best.toi) { best = cand; }
                }
            }
        }
        let np = swept_net_plane(p0, p1, vel);
        if (np.hit && (!best.hit || np.toi < best.toi)) { best = np; }
    }
    if (params.enclosure_present != 0u) {
        let r = params.radius_m;
        let back_x = params.half_length_x;
        let side_z = params.half_width_z;
        let back_glass_h = 3.0;
        let back_wall_h = 4.0;
        let side_glass_start_x = max(back_x - 4.0, 0.0);
        let side_glass_step_x = max(back_x - 2.0, 0.0);
        for (var s: i32 = -1; s <= 1; s = s + 2) {
            let sf = f32(s);
            let wx = sf * back_x;
            let d0 = sf * (wx - p0.x);
            let d1 = sf * (wx - p1.x);
            var toi: f32 = -1.0;
            if (d0 >= r && d1 < r && (d0 - d1) > 0.0) { toi = clamp((d0 - r) / (d0 - d1), 0.0, 1.0); }
            else if (d0 <= r + EPS && d0 > -r && (vel.x * sf) > 0.0) { toi = 0.0; }
            if (toi >= 0.0) {
                let hp = mix(p0, p1, toi);
                if (abs(hp.z) <= side_z + r && hp.y <= back_wall_h + r) {
                    let is_glass = hp.y <= back_glass_h;
                    let cand = ImpactHit(
                        true, toi, select(COL_WALL_MESH, COL_WALL_GLASS, is_glass),
                        vec3<f32>(-sf, 0.0, 0.0),
                        select(params.wall_cor_mesh, params.wall_cor_glass, is_glass),
                        select(params.wall_mu_mesh, params.wall_mu_glass, is_glass),
                        vec3<f32>(sf * (back_x - r), hp.y, hp.z),
                    );
                    if (!best.hit || cand.toi < best.toi) { best = cand; }
                }
            }
        }
        for (var s: i32 = -1; s <= 1; s = s + 2) {
            let sf = f32(s);
            let wz = sf * side_z;
            let d0 = sf * (wz - p0.z);
            let d1 = sf * (wz - p1.z);
            var toi: f32 = -1.0;
            if (d0 >= r && d1 < r && (d0 - d1) > 0.0) { toi = clamp((d0 - r) / (d0 - d1), 0.0, 1.0); }
            else if (d0 <= r + EPS && d0 > -r && (vel.z * sf) > 0.0) { toi = 0.0; }
            if (toi >= 0.0) {
                let hp = mix(p0, p1, toi);
                let ax = abs(hp.x);
                let total_h = select(back_glass_h, back_wall_h, ax >= side_glass_step_x);
                if (ax <= back_x + r && hp.y <= total_h + r) {
                    var glass_h: f32 = 0.0;
                    if (ax >= side_glass_step_x) { glass_h = 3.0; }
                    else if (ax >= side_glass_start_x) { glass_h = 2.0; }
                    let is_glass = hp.y <= glass_h;
                    let cand = ImpactHit(
                        true, toi, select(COL_WALL_MESH, COL_WALL_GLASS, is_glass),
                        vec3<f32>(0.0, 0.0, -sf),
                        select(params.wall_cor_mesh, params.wall_cor_glass, is_glass),
                        select(params.wall_mu_mesh, params.wall_mu_glass, is_glass),
                        vec3<f32>(hp.x, hp.y, sf * (side_z - r)),
                    );
                    if (!best.hit || cand.toi < best.toi) { best = cand; }
                }
            }
        }
    }
    if (params.hoop_present != 0u) {
        let r = params.radius_m;
        let eff_r = r + 0.015;
        for (var s: i32 = -1; s <= 1; s = s + 2) {
            let sf = f32(s);
            let bx = sf * params.backboard_x;
            let d0 = sf * (bx - p0.x);
            let d1 = sf * (bx - p1.x);
            var toi: f32 = -1.0;
            var nx: f32 = 0.0;
            if (d0 >= eff_r && d1 < eff_r && (d0 - d1) > 0.0) { toi = clamp((d0 - eff_r) / (d0 - d1), 0.0, 1.0); nx = -sf; }
            else if (d0 <= -eff_r && d1 > -eff_r && (d1 - d0) > 0.0) { toi = clamp((-eff_r - d0) / (d1 - d0), 0.0, 1.0); nx = sf; }
            else if (abs(d0) < eff_r && (vel.x * sf > 0.0 && d0 > 0.0)) { toi = 0.0; nx = -sf; }
            if (toi >= 0.0) {
                let hp = mix(p0, p1, toi);
                if (hp.y >= params.backboard_min_y - r && hp.y <= params.backboard_max_y + r && abs(hp.z) <= params.backboard_half_w + r) {
                    let cand = ImpactHit(true, toi, COL_BACKBOARD, vec3<f32>(nx, 0.0, 0.0), params.cor_backboard, 0.32, hp);
                    if (!best.hit || cand.toi < best.toi) { best = cand; }
                }
            }
        }
        let r_sum = r + params.tube_radius;
        let max_reach = params.rim_radius + r_sum;
        let min_p = min(p0, p1);
        let max_p = max(p0, p1);
        if (!(max_p.y < params.rim_y - r_sum || min_p.y > params.rim_y + r_sum || max_p.z < -max_reach || min_p.z > max_reach)) {
            for (var s: i32 = -1; s <= 1; s = s + 2) {
                let hx = f32(s) * params.hoop_x;
                if (max_p.x < hx - max_reach || min_p.x > hx + max_reach) { continue; }
                let r0 = rim_sdf(p0, hx, params.rim_y, params.rim_radius, r_sum);
                if (r0.w <= 0.0) {
                    if (dot(r0.xyz, vel) < 0.0) {
                        let cand = ImpactHit(true, 0.0, COL_RIM, r0.xyz, params.cor_rim, params.mu_rim, p0);
                        if (!best.hit || cand.toi < best.toi) { best = cand; }
                    }
                    continue;
                }
                var prev_t: f32 = 0.0;
                for (var i: i32 = 1; i <= 12; i = i + 1) {
                    let cur_t = f32(i) / 12.0;
                    if (rim_sdf(mix(p0, p1, cur_t), hx, params.rim_y, params.rim_radius, r_sum).w <= 0.0) {
                        var lo = prev_t;
                        var hi = cur_t;
                        for (var b: i32 = 0; b < 16; b = b + 1) {
                            let mid = 0.5 * (lo + hi);
                            if (rim_sdf(mix(p0, p1, mid), hx, params.rim_y, params.rim_radius, r_sum).w > 0.0) { lo = mid; } else { hi = mid; }
                        }
                        let hp = mix(p0, p1, hi);
                        let rf = rim_sdf(hp, hx, params.rim_y, params.rim_radius, r_sum);
                        let cand = ImpactHit(true, hi, COL_RIM, rf.xyz, params.cor_rim, params.mu_rim, hp);
                        if (!best.hit || cand.toi < best.toi) { best = cand; }
                        break;
                    }
                    prev_t = cur_t;
                }
            }
        }
    }
    if (params.goal_present != 0u) {
        let r_sum = params.radius_m + params.goal_post_radius;
        let min_ax = min(abs(p0.x), abs(p1.x));
        let max_ax = max(abs(p0.x), abs(p1.x));
        if (!(max_ax < params.goal_line_x - r_sum || min_ax > params.goal_line_x + r_sum)) {
            let y_min = select(0.0, params.goal_crossbar_y, params.goal_upright_above != 0u);
            let y_max = select(params.goal_crossbar_y + params.radius_m, params.goal_upright_top_y + params.radius_m, params.goal_upright_above != 0u);
            for (var xs: i32 = -1; xs <= 1; xs = xs + 2) {
                let gx = f32(xs) * params.goal_line_x;
                for (var zs: i32 = -1; zs <= 1; zs = zs + 2) {
                    let res = swept_vertical_cyl_xz(p0, p1, vel, gx, f32(zs) * params.goal_half_width_z, r_sum, y_min, y_max);
                    if (res.x >= 0.0) {
                        let cand = ImpactHit(true, res.x, COL_GOAL_POST, vec3<f32>(res.y, 0.0, res.w), params.goal_cor_post, 0.35, mix(p0, p1, res.x));
                        if (!best.hit || cand.toi < best.toi) { best = cand; }
                    }
                }
                let cb = swept_horizontal_cyl_xy(p0, p1, vel, gx, params.goal_crossbar_y, r_sum, -params.goal_half_width_z - params.radius_m, params.goal_half_width_z + params.radius_m);
                if (cb.x >= 0.0) {
                    let cand = ImpactHit(true, cb.x, COL_CROSSBAR, vec3<f32>(cb.y, cb.z, 0.0), params.goal_cor_post, 0.35, mix(p0, p1, cb.x));
                    if (!best.hit || cand.toi < best.toi) { best = cand; }
                }
            }
        }
    }
    return best;
}

@compute @workgroup_size(64)
fn agon_batch_step(@builtin(global_invocation_id) gid: vec3<u32>) {
    let idx = gid.x;
    if (idx >= params.world_count) { return; }

    var w = worlds[idx];
    var pos = vec3<f32>(w.px, w.py, w.pz);
    var vel = vec3<f32>(w.vx, w.vy, w.vz);
    var omega = vec3<f32>(w.wx, w.wy, w.wz);
    var ori = vec3<f32>(w.ox, w.oy, w.oz);
    var tick = w.tick;
    let seed_lo = w.rng_seed_lo;
    let seed_hi = w.rng_seed_hi;
    var flags = w.flags;
    let shot_ox = w.shot_ox;
    let shot_oz = w.shot_oz;
    var bounce_count = w.bounce_count;
    var in_bounds_bounces = w.in_bounds_bounces;
    var net_crossings = w.net_crossings;
    var passivity_violations = w.passivity_violations;
    var last_col = w.last_collision_kind;

    let is_prolate = (params.aero_model == 3u || params.aero_model == 4u);
    for (var step_i: u32 = 0u; step_i < params.steps_per_dispatch; step_i = step_i + 1u) {
        let p0 = pos;
        let k1 = eval_ball_deriv(vel, omega, ori, tick, seed_lo);
        let o2 = select(ori, safe_norm(ori + k1.dori * params.half_dt), is_prolate);
        let k2 = eval_ball_deriv(vel + k1.dvel * params.half_dt, omega + k1.domega * params.half_dt, o2, tick, seed_lo);
        let o3 = select(ori, safe_norm(ori + k2.dori * params.half_dt), is_prolate);
        let k3 = eval_ball_deriv(vel + k2.dvel * params.half_dt, omega + k2.domega * params.half_dt, o3, tick, seed_lo);
        let o4 = select(ori, safe_norm(ori + k3.dori * params.dt), is_prolate);
        let k4 = eval_ball_deriv(vel + k3.dvel * params.dt, omega + k3.domega * params.dt, o4, tick, seed_lo);

        let dp = (k1.dpos + (k2.dpos + k3.dpos) * 2.0 + k4.dpos) * params.sixth_dt;
        vel = vel + (k1.dvel + (k2.dvel + k3.dvel) * 2.0 + k4.dvel) * params.sixth_dt;
        omega = omega + (k1.domega + (k2.domega + k3.domega) * 2.0 + k4.domega) * params.sixth_dt;
        if (is_prolate) {
            let next_o = ori + (k1.dori + (k2.dori + k3.dori) * 2.0 + k4.dori) * params.sixth_dt;
            let n_o = length(next_o);
            if (n_o > EPS) { ori = next_o / n_o; }
        }

        var cur_pos = p0;
        var rem_dp = dp;
        for (var sub: u32 = 0u; sub < MAX_SUB_IMPACTS; sub = sub + 1u) {
            let seg_end = cur_pos + rem_dp;
            let imp = find_earliest_impact(cur_pos, seg_end, vel);
            if (!imp.hit) { pos = seg_end; break; }
            let contact_pos = imp.pos + imp.normal * SEP;
            var n = safe_norm(imp.normal);
            if (dot(n, n) <= 0.0) { n = vec3<f32>(0.0, 1.0, 0.0); }
            if (dot(vel, n) < 0.0) {
                let pre_ke = ball_ke(vel, omega);
                if (params.sport_id == 3u && imp.kind == COL_GROUND) {
                    let hi_m = (seed_hi & 0x7fffffffu) % 628u;
                    let lo_m = ((tick * 37u) ^ seed_lo) % 628u;
                    let ang = f32((hi_m * 400u + lo_m) % 628u) * 0.01;
                    let amp = 0.28 * (1.0 - abs(ori.y));
                    let np = safe_norm(vec3<f32>(n.x + cos(ang) * amp, n.y, n.z + sin(ang) * amp));
                    if (dot(vel, np) < 0.0) { n = np; }
                }
                let vn_eff = dot(vel, n);
                var cor = imp.cor;
                var tangential_cor = 0.0;
                if (imp.kind == COL_GROUND) {
                    cor = cor * ground_restitution_scale(-vn_eff);
                    tangential_cor = params.bounce_tangential_cor;
                }
                let e = clamp(cor, 0.0, 1.0);
                let mu = max(imp.mu, 0.0);
                let v_t_in = vel - n * vn_eff;
                let v_n_out = n * (-e * vn_eff);
                let surf_spin = cross(omega, n * (-params.radius_m));
                let v_slip = v_t_in + (surf_spin - n * dot(surf_spin, n));
                let slip_norm = length(v_slip);
                var v_t_out = v_t_in;
                var w_out = omega;
                if (slip_norm > EPS) {
                    let alpha = params.inertia_factor;
                    let dv_mag = min(slip_norm * (alpha / (1.0 + alpha)) * (1.0 + tangential_cor), mu * (1.0 + e) * (-vn_eff));
                    let dv_t = (v_slip / slip_norm) * (-dv_mag);
                    let denom = alpha * params.radius_m;
                    let d_w = select(vec3<f32>(0.0), cross(n, dv_t) / (-denom), denom > EPS);
                    v_t_out = v_t_in + dv_t;
                    w_out = omega + d_w;
                }
                w_out = w_out - n * (dot(w_out, n) * 0.15);
                vel = v_n_out + v_t_out;
                omega = w_out;
                let post_ke = ball_ke(vel, omega);
                if (post_ke > pre_ke && post_ke > EPS) {
                    let sc = sqrt(pre_ke / post_ke);
                    vel = vel * sc; omega = omega * sc;
                }
                if (ball_ke(vel, omega) > pre_ke * 1.0001 + 1.0e-5) { passivity_violations = passivity_violations + 1u; }
            }
            last_col = imp.kind;
            if (imp.kind == COL_GROUND) {
                bounce_count = bounce_count + 1u;
                if (abs(contact_pos.x) <= params.half_length_x && abs(contact_pos.z) <= params.half_width_z) {
                    in_bounds_bounces = in_bounds_bounces + 1u; flags = flags | FLAG_LAST_BOUNCE_IN_BOUNDS;
                } else {
                    flags = flags & (~FLAG_LAST_BOUNCE_IN_BOUNDS);
                }
            } else if (imp.kind == COL_NET_MESH || imp.kind == COL_NET_CORD || imp.kind == COL_NET_POST) {
                flags = flags | FLAG_HIT_NET;
            } else if (imp.kind == COL_BACKBOARD || imp.kind == COL_RIM) {
                flags = flags | FLAG_HIT_RIM_OR_BOARD;
            } else if (imp.kind == COL_GOAL_POST || imp.kind == COL_CROSSBAR) {
                flags = flags | FLAG_HIT_GOAL_POST;
            }
            let rem_frac = max(1.0 - imp.toi, 0.0);
            cur_pos = contact_pos;
            if (rem_frac <= EPS) { pos = cur_pos; break; }
            rem_dp = vel * (params.dt * rem_frac);
        }

        if (pos.y < params.radius_m) { pos.y = params.radius_m; if (vel.y < 0.0) { vel.y = 0.0; } }
        if (params.net_present != 0u && ((p0.x < 0.0 && pos.x >= 0.0) || (p0.x > 0.0 && pos.x <= 0.0))) { net_crossings = net_crossings + 1u; }
        if (params.hoop_present != 0u && p0.y >= params.rim_y && pos.y < params.rim_y) {
            let denom = p0.y - pos.y;
            let t_c = select(0.0, clamp((p0.y - params.rim_y) / denom, 0.0, 1.0), denom > 0.0);
            let cp = mix(p0, pos, t_c);
            let inner_r = params.rim_radius - params.tube_radius;
            for (var side: i32 = -1; side <= 1; side = side + 2) {
                let hx = f32(side) * params.hoop_x;
                let dxh = cp.x - hx;
                if (dxh * dxh + cp.z * cp.z < inner_r * inner_r) {
                    flags = flags & (~(FLAG_SCORED_POS_X | FLAG_SCORED_NEG_X | FLAG_SHOT_POINTS_MASK));
                    flags = flags | select(FLAG_SCORED_NEG_X, FLAG_SCORED_POS_X, side > 0);
                    let sx = shot_ox - hx;
                    let pts = select(2u, 3u, (sx * sx + shot_oz * shot_oz >= params.three_pt_radius * params.three_pt_radius) || (abs(shot_oz) >= params.three_pt_corner_z));
                    flags = flags | (pts << FLAG_SHOT_POINTS_SHIFT);
                    break;
                }
            }
        }
        if (params.goal_present != 0u && params.sport_id == 2u) {
            let tx = params.goal_line_x + params.radius_m;
            if (abs(pos.z) < params.goal_half_width_z - params.radius_m && pos.y < params.goal_crossbar_y - params.radius_m) {
                if (p0.x <= tx && pos.x > tx) { flags = (flags & (~(FLAG_SCORED_POS_X | FLAG_SCORED_NEG_X | FLAG_SHOT_POINTS_MASK))) | FLAG_SCORED_POS_X | (1u << FLAG_SHOT_POINTS_SHIFT); }
                else if (p0.x >= -tx && pos.x < -tx) { flags = (flags & (~(FLAG_SCORED_POS_X | FLAG_SCORED_NEG_X | FLAG_SHOT_POINTS_MASK))) | FLAG_SCORED_NEG_X | (1u << FLAG_SHOT_POINTS_SHIFT); }
            }
        }

        if (pos.x > params.containment_x) { pos.x = params.containment_x; if (vel.x > 0.0) { vel.x = -vel.x * 0.5; } }
        else if (pos.x < -params.containment_x) { pos.x = -params.containment_x; if (vel.x < 0.0) { vel.x = -vel.x * 0.5; } }
        if (pos.z > params.containment_z) { pos.z = params.containment_z; if (vel.z > 0.0) { vel.z = -vel.z * 0.5; } }
        else if (pos.z < -params.containment_z) { pos.z = -params.containment_z; if (vel.z < 0.0) { vel.z = -vel.z * 0.5; } }
        if (pos.y > params.containment_y) { pos.y = params.containment_y; if (vel.y > 0.0) { vel.y = 0.0; } }
        else if (pos.y < params.radius_m) { pos.y = params.radius_m; }

        tick = tick + 1u;
    }

    w.px = pos.x; w.py = pos.y; w.pz = pos.z; w.tick = tick;
    w.vx = vel.x; w.vy = vel.y; w.vz = vel.z;
    w.wx = omega.x; w.wy = omega.y; w.wz = omega.z;
    w.ox = ori.x; w.oy = ori.y; w.oz = ori.z; w.flags = flags;
    w.bounce_count = bounce_count;
    w.in_bounds_bounces = in_bounds_bounces;
    w.net_crossings = net_crossings;
    w.passivity_violations = passivity_violations;
    w.last_collision_kind = last_col;
    worlds[idx] = w;
}
