// Agon Non-Authoritative GPU Batch Physics Kernel — NVIDIA CUDA C++ (NVRTC / NVCC)
// License: GNU AGPL-3.0-or-later (https://github.com/kvnloo/agon)
//
// Strictly gated behind the Agon Determinism Firewall: for massive parallel RL rollouts,
// Monte-Carlo shot-value search, and player-twin fitting ONLY.

#include <stdint.h>
#include <math.h>

static constexpr float EPS = 1.0e-6f;
static constexpr float SEP = 1.0e-6f;
static constexpr float TAU = 6.283185307179586f;
static constexpr uint32_t MAX_SUB_IMPACTS = 4u;

static constexpr uint32_t FLAG_SCORED_POS_X = 1u << 1u;
static constexpr uint32_t FLAG_SCORED_NEG_X = 1u << 2u;
static constexpr uint32_t FLAG_SHOT_POINTS_SHIFT = 3u;
static constexpr uint32_t FLAG_SHOT_POINTS_MASK = 7u << 3u;
static constexpr uint32_t FLAG_HIT_NET = 1u << 6u;
static constexpr uint32_t FLAG_HIT_RIM_OR_BOARD = 1u << 7u;
static constexpr uint32_t FLAG_HIT_GOAL_POST = 1u << 8u;
static constexpr uint32_t FLAG_LAST_BOUNCE_IN_BOUNDS = 1u << 9u;

static constexpr uint32_t COL_GROUND = 1u;
static constexpr uint32_t COL_NET_MESH = 2u;
static constexpr uint32_t COL_NET_CORD = 3u;
static constexpr uint32_t COL_NET_POST = 4u;
static constexpr uint32_t COL_BACKBOARD = 5u;
static constexpr uint32_t COL_RIM = 6u;
static constexpr uint32_t COL_GOAL_POST = 7u;
static constexpr uint32_t COL_CROSSBAR = 8u;
static constexpr uint32_t COL_WALL_GLASS = 9u;
static constexpr uint32_t COL_WALL_MESH = 10u;

struct alignas(16) GpuSportParams {
    uint32_t sport_id;
    uint32_t aero_model;
    uint32_t steps_per_dispatch;
    uint32_t world_count;

    float dt;
    float half_dt;
    float sixth_dt;
    float gravity;

    float mass_kg;
    float radius_m;
    float inertia_factor;
    float cd_base;

    float cd_broadside;
    float spin_decay_rate;
    float re_factor;
    float half_rho_area_inv_mass;

    float drag_k_base;
    float drag_k_broadside;
    float magnus_k_r;
    float knuckle_freq_k;

    float surface_cor;
    float surface_mu;
    float half_length_x;
    float half_width_z;

    float containment_x;
    float containment_y;
    float containment_z;
    uint32_t sim_hz;

    uint32_t net_present;
    float net_center_height;
    float net_post_height;
    float net_post_half_span;

    float net_post_radius;
    float net_cor_mesh;
    float net_cor_cord;
    float net_cor_post;

    uint32_t hoop_present;
    float hoop_x;
    float rim_y;
    float rim_radius;

    float tube_radius;
    float backboard_x;
    float backboard_half_w;
    float backboard_min_y;

    float backboard_max_y;
    float cor_rim;
    float cor_backboard;
    float mu_rim;

    float three_pt_radius;
    float three_pt_corner_z;
    uint32_t goal_present;
    uint32_t goal_upright_above;

    float goal_line_x;
    float goal_half_width_z;
    float goal_crossbar_y;
    float goal_upright_top_y;

    float goal_post_radius;
    float goal_cor_post;
    uint32_t enclosure_present;
    float net_bottom_height;

    float wall_cor_glass;
    float wall_mu_glass;
    float wall_cor_mesh;
    float wall_mu_mesh;
    float magnus_spin_floor;
    float backspin_cl_scale;
    float bounce_reference_speed;
    float bounce_mid_speed;
    float bounce_high_speed;
    float bounce_mid_cor_ratio;
    float bounce_high_cor_ratio;
    float bounce_tangential_cor;
};

struct alignas(16) GpuWorldState {
    float px, py, pz;
    uint32_t tick;

    float vx, vy, vz;
    uint32_t rng_seed_lo;

    float wx, wy, wz;
    uint32_t rng_seed_hi;

    float ox, oy, oz;
    uint32_t flags;

    float shot_ox, shot_oz;
    uint32_t bounce_count;
    uint32_t in_bounds_bounces;

    uint32_t net_crossings;
    uint32_t passivity_violations;
    uint32_t last_collision_kind;
    uint32_t reserved;
};

struct v3 {
    float x, y, z;
};

__device__ __forceinline__ v3 mk3(float x, float y, float z) { return {x, y, z}; }
__device__ __forceinline__ v3 add3(v3 a, v3 b) { return {a.x + b.x, a.y + b.y, a.z + b.z}; }
__device__ __forceinline__ v3 sub3(v3 a, v3 b) { return {a.x - b.x, a.y - b.y, a.z - b.z}; }
__device__ __forceinline__ v3 mul3(v3 a, float s) { return {a.x * s, a.y * s, a.z * s}; }
__device__ __forceinline__ float dot3(v3 a, v3 b) { return a.x * b.x + a.y * b.y + a.z * b.z; }
__device__ __forceinline__ float len3(v3 a) { return sqrtf(dot3(a, a)); }
__device__ __forceinline__ v3 cross3(v3 a, v3 b) {
    return {a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x};
}
__device__ __forceinline__ v3 lerp3(v3 a, v3 b, float t) {
    return {a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t, a.z + (b.z - a.z) * t};
}
__device__ __forceinline__ float clampf(float x, float lo, float hi) {
    return fminf(fmaxf(x, lo), hi);
}
__device__ __forceinline__ v3 safe_norm(v3 v) {
    float n = len3(v);
    return (n > 1.0e-12f) ? mul3(v, 1.0f / n) : mk3(0.0f, 0.0f, 0.0f);
}

struct BallDeriv {
    v3 dpos, dvel, domega, dori;
};

struct ImpactHit {
    bool hit;
    float toi;
    uint32_t kind;
    v3 normal;
    float cor;
    float mu;
    v3 pos;
};

__device__ __forceinline__ float ball_ke(const GpuSportParams& p, v3 vel, v3 omega) {
    float r = p.radius_m;
    return 0.5f * p.mass_kg * (dot3(vel, vel) + p.inertia_factor * r * r * dot3(omega, omega));
}

__device__ __forceinline__ BallDeriv eval_ball_deriv(
    const GpuSportParams& p, v3 vel, v3 omega, v3 ori, uint32_t tick, uint32_t seed_lo
) {
    float v_norm = len3(vel);
    v3 accel = mk3(0.0f, -p.gravity, 0.0f);
    v3 dori = mk3(0.0f, 0.0f, 0.0f);

    if (v_norm > EPS) {
        float w_norm = len3(omega);
        float drag_scalar = 0.0f;
        if (p.aero_model == 0u || p.aero_model == 1u) {
            drag_scalar = p.drag_k_base * v_norm;
        } else if (p.aero_model == 2u) {
            float re = v_norm * p.re_factor;
            float t = clampf((re - 130000.0f) * 1.0e-5f, 0.0f, 1.0f);
            float sm = t * t * (3.0f - 2.0f * t);
            float cd = p.cd_base + (p.cd_broadside - p.cd_base) * sm;
            drag_scalar = p.half_rho_area_inv_mass * cd * v_norm;
        } else if (p.aero_model == 3u) {
            float cos_a = fminf(fabsf(dot3(ori, vel)) / v_norm, 1.0f);
            float cos2 = cos_a * cos_a;
            drag_scalar = (p.drag_k_base * cos2 + p.drag_k_broadside * (1.0f - cos2)) * v_norm;
        } else if (p.aero_model == 4u) {
            v3 v_hat = mul3(vel, 1.0f / v_norm);
            float align = clampf(dot3(ori, v_hat), -1.0f, 1.0f);
            float misalign = clampf(1.0f - align, 0.0f, 1.0f);
            float drag_k = p.drag_k_base + (p.drag_k_broadside - p.drag_k_base) * misalign;
            drag_scalar = drag_k * v_norm;
        } else if (p.aero_model == 5u) {
            float s_t = (w_norm > EPS) ? clampf((p.radius_m * w_norm / v_norm) * 2.5f, 0.0f, 1.0f) : 0.0f;
            float cd = p.cd_base + (p.cd_broadside - p.cd_base) * s_t;
            drag_scalar = p.half_rho_area_inv_mass * cd * v_norm;
        } else {
            float re = v_norm * p.re_factor;
            float t = clampf((re - 45000.0f) * 2.0e-5f, 0.0f, 1.0f);
            float sm = t * t * (3.0f - 2.0f * t);
            float cd_re = p.cd_base + (p.cd_broadside - p.cd_base) * sm;
            float cd = (w_norm > EPS) ? (cd_re + 0.18f * fminf(p.radius_m * w_norm / v_norm, 0.5f)) : cd_re;
            drag_scalar = p.half_rho_area_inv_mass * cd * v_norm;
        }
        accel = sub3(accel, mul3(vel, drag_scalar));

        if (w_norm > EPS && p.aero_model != 4u) {
            float floor_s = (p.aero_model == 6u) ? 0.18f : p.magnus_spin_floor;
            float denom = p.radius_m * w_norm + floor_s * v_norm;
            v3 lift = cross3(omega, vel);
            float upward_share = clampf(lift.y / (w_norm * v_norm), 0.0f, 1.0f);
            float lift_scale = 1.0f - (1.0f - p.backspin_cl_scale) * upward_share;
            accel = add3(accel, mul3(lift, p.magnus_k_r * (v_norm / denom) * lift_scale));
            if (p.aero_model == 5u) {
                v3 v_hat = mul3(vel, 1.0f / v_norm);
                float o_dot_v = dot3(ori, v_hat);
                v3 o_perp = sub3(ori, mul3(v_hat, o_dot_v));
                float spin_gate = w_norm / (w_norm + 60.0f);
                float ssw_amp = p.half_rho_area_inv_mass * 0.085f * v_norm * v_norm * (2.0f * o_dot_v * spin_gate);
                accel = add3(accel, mul3(o_perp, ssw_amp));
            }
        }

        if ((p.sport_id == 2u || p.sport_id == 7u) && w_norm < 12.0f && v_norm > 8.0f) {
            v3 v_hat = mul3(vel, 1.0f / v_norm);
            float phase_seed = static_cast<float>(seed_lo ^ 0x7f4a7c15u) * 2.3283064365386963e-10f;
            float t_sec = static_cast<float>(tick) * p.dt;
            float angle = TAU * (p.knuckle_freq_k * v_norm) * t_sec + phase_seed;
            v3 lat = safe_norm(mk3(-v_hat.z, 0.0f, v_hat.x));
            v3 up = safe_norm(cross3(v_hat, lat));
            float amp = p.half_rho_area_inv_mass * v_norm * v_norm * 0.18f;
            accel = add3(accel, add3(mul3(lat, sinf(angle) * amp), mul3(up, cosf(angle * 1.37f + 1.0f) * amp * 0.5f)));
        }

        if (p.aero_model == 3u) {
            v3 v_hat = mul3(vel, 1.0f / v_norm);
            float axial = fabsf(dot3(omega, ori));
            float stab = clampf(axial / (axial + 25.0f), 0.0f, 1.0f);
            dori = add3(mul3(sub3(v_hat, ori), 3.2f * stab), mul3(cross3(ori, v_hat), 1.4f * (1.0f - 0.5f * stab)));
        } else if (p.aero_model == 4u) {
            v3 v_hat = mul3(vel, 1.0f / v_norm);
            float align = clampf(dot3(ori, v_hat), -1.0f, 1.0f);
            dori = mul3(sub3(v_hat, ori), 32.0f);
            if (align < -0.95f) {
                v3 perp = mk3(v_hat.z, 0.0f, -v_hat.x);
                v3 kick_dir = (len3(perp) > EPS) ? safe_norm(perp) : mk3(1.0f, 0.0f, 0.0f);
                dori = add3(dori, mul3(kick_dir, 12.0f));
            }
        }
    }

    return {vel, accel, mul3(omega, -p.spin_decay_rate), dori};
}

__device__ __forceinline__ void consider_hit(ImpactHit& best, ImpactHit cand) {
    if (cand.hit && (!best.hit || cand.toi < best.toi)) best = cand;
}

__device__ __forceinline__ float ground_restitution_scale(const GpuSportParams& p, float speed) {
    if (p.bounce_high_speed == 0.0f) return 1.0f;
    if (speed <= p.bounce_mid_speed) {
        float t = (speed - p.bounce_reference_speed) / (p.bounce_mid_speed - p.bounce_reference_speed);
        return 1.0f + (p.bounce_mid_cor_ratio - 1.0f) * clampf(t, 0.0f, 1.0f);
    }
    float t = (speed - p.bounce_mid_speed) / (p.bounce_high_speed - p.bounce_mid_speed);
    return p.bounce_mid_cor_ratio + (p.bounce_high_cor_ratio - p.bounce_mid_cor_ratio) * clampf(t, 0.0f, 1.0f);
}

__device__ __forceinline__ ImpactHit swept_ground(const GpuSportParams& p, v3 p0, v3 p1, v3 vel) {
    ImpactHit o{};
    float r = p.radius_m;
    if (p0.y >= r && p1.y < r) {
        float denom = p0.y - p1.y;
        float toi = (denom > 0.0f) ? clampf((p0.y - r) / denom, 0.0f, 1.0f) : 0.0f;
        v3 hp = lerp3(p0, p1, toi);
        o = {true, toi, COL_GROUND, mk3(0.0f, 1.0f, 0.0f), p.surface_cor, p.surface_mu, mk3(hp.x, r, hp.z)};
        return o;
    }
    if (p0.y <= r + EPS && vel.y < -0.02f) {
        o = {true, 0.0f, COL_GROUND, mk3(0.0f, 1.0f, 0.0f), p.surface_cor, p.surface_mu, mk3(p0.x, r, p0.z)};
    }
    return o;
}

__device__ __forceinline__ bool swept_vcyl(
    v3 p0, v3 p1, v3 vel, float cx, float cz, float r_sum, float y_min, float y_max,
    float& out_toi, float& out_nx, float& out_nz
) {
    float ox = p0.x - cx, oz = p0.z - cz;
    float dx = p1.x - p0.x, dz = p1.z - p0.z;
    float a = dx * dx + dz * dz;
    float c = ox * ox + oz * oz - r_sum * r_sum;
    if (c <= 0.0f) {
        if (ox * vel.x + oz * vel.z < 0.0f && p0.y >= y_min && p0.y <= y_max) {
            v3 n = safe_norm(mk3(ox, 0.0f, oz));
            out_toi = 0.0f; out_nx = n.x; out_nz = n.z;
            return true;
        }
        return false;
    }
    if (a <= 1.0e-12f) return false;
    float bh = ox * dx + oz * dz;
    if (bh >= 0.0f) return false;
    float disc = bh * bh - a * c;
    if (disc < 0.0f) return false;
    float toi = (-bh - sqrtf(disc)) / a;
    if (toi < 0.0f || toi > 1.0f) return false;
    v3 hit = lerp3(p0, p1, toi);
    if (hit.y < y_min || hit.y > y_max) return false;
    v3 n = safe_norm(mk3(hit.x - cx, 0.0f, hit.z - cz));
    out_toi = toi; out_nx = n.x; out_nz = n.z;
    return true;
}

__device__ __forceinline__ bool swept_hcyl(
    v3 p0, v3 p1, v3 vel, float cx, float cy, float r_sum, float z_min, float z_max,
    float& out_toi, float& out_nx, float& out_ny
) {
    float ox = p0.x - cx, oy = p0.y - cy;
    float dx = p1.x - p0.x, dy = p1.y - p0.y;
    float a = dx * dx + dy * dy;
    float c = ox * ox + oy * oy - r_sum * r_sum;
    if (c <= 0.0f) {
        if (ox * vel.x + oy * vel.y < 0.0f && p0.z >= z_min && p0.z <= z_max) {
            v3 n = safe_norm(mk3(ox, oy, 0.0f));
            out_toi = 0.0f; out_nx = n.x; out_ny = n.y;
            return true;
        }
        return false;
    }
    if (a <= 1.0e-12f) return false;
    float bh = ox * dx + oy * dy;
    if (bh >= 0.0f) return false;
    float disc = bh * bh - a * c;
    if (disc < 0.0f) return false;
    float toi = (-bh - sqrtf(disc)) / a;
    if (toi < 0.0f || toi > 1.0f) return false;
    v3 hit = lerp3(p0, p1, toi);
    if (hit.z < z_min || hit.z > z_max) return false;
    v3 n = safe_norm(mk3(hit.x - cx, hit.y - cy, 0.0f));
    out_toi = toi; out_nx = n.x; out_ny = n.y;
    return true;
}

__device__ __forceinline__ float rim_sdf(v3 pos, float hx, float rim_y, float rim_r, float r_sum, v3& normal) {
    float dx = pos.x - hx, dy = pos.y - rim_y, dz = pos.z;
    float rho = sqrtf(dx * dx + dz * dz);
    float rad = rho - rim_r;
    float dist = sqrtf(rad * rad + dy * dy);
    if (rho > EPS && dist > EPS) {
        float cx = hx + rim_r * (dx / rho);
        float cz = rim_r * (dz / rho);
        normal = mul3(mk3(pos.x - cx, dy, pos.z - cz), 1.0f / dist);
    } else {
        normal = mk3(0.0f, 1.0f, 0.0f);
    }
    return dist - r_sum;
}

__device__ __forceinline__ ImpactHit find_earliest_impact(const GpuSportParams& p, v3 p0, v3 p1, v3 vel) {
    ImpactHit best = swept_ground(p, p0, p1, vel);
    float r = p.radius_m;

    if (p.net_present != 0u) {
        float r_sum = r + p.net_post_radius;
        if (!((p0.x > r_sum && p1.x > r_sum) || (p0.x < -r_sum && p1.x < -r_sum))) {
            for (int s = -1; s <= 1; s += 2) {
                float toi, nx, nz;
                if (swept_vcyl(p0, p1, vel, 0.0f, float(s) * p.net_post_half_span, r_sum, 0.0f, p.net_post_height + r, toi, nx, nz)) {
                    consider_hit(best, {true, toi, COL_NET_POST, mk3(nx, 0.0f, nz), p.net_cor_post, 0.35f, lerp3(p0, p1, toi)});
                }
            }
        }
        float dx = p1.x - p0.x;
        float toi = -1.0f, nx = 0.0f;
        if (p0.x >= r && p1.x < r && dx < 0.0f) { toi = clampf((p0.x - r) / (-dx), 0.0f, 1.0f); nx = 1.0f; }
        else if (p0.x <= -r && p1.x > -r && dx > 0.0f) { toi = clampf((-r - p0.x) / dx, 0.0f, 1.0f); nx = -1.0f; }
        else if (fabsf(p0.x) < r && ((p0.x >= 0.0f && vel.x < 0.0f) || (p0.x <= 0.0f && vel.x > 0.0f))) { toi = 0.0f; nx = (p0.x >= 0.0f) ? 1.0f : -1.0f; }
        if (toi >= 0.0f) {
            v3 hp = lerp3(p0, p1, toi);
            if (fabsf(hp.z) <= p.net_post_half_span) {
                float ratio = fminf(fabsf(hp.z) / fmaxf(p.net_post_half_span, EPS), 1.0f);
                float h_net = p.net_center_height + (p.net_post_height - p.net_center_height) * ratio * ratio;
                if (hp.y - r <= h_net && hp.y + r >= p.net_bottom_height) {
                    float cord_band = fminf(p.net_center_height * 0.08f, 0.055f);
                    if (hp.y >= h_net - cord_band) {
                        consider_hit(best, {true, toi, COL_NET_CORD, safe_norm(mk3(nx * 0.82f, 0.57f, 0.0f)), p.net_cor_cord, 0.35f, mk3(nx * r, hp.y, hp.z)});
                    } else {
                        consider_hit(best, {true, toi, COL_NET_MESH, mk3(nx, 0.0f, 0.0f), p.net_cor_mesh, 0.45f, mk3(nx * r, hp.y, hp.z)});
                    }
                }
            }
        }
    }

    if (p.enclosure_present != 0u) {
        float back_x = p.half_length_x;
        float side_z = p.half_width_z;
        float back_glass_h = 3.0f;
        float back_wall_h = 4.0f;
        float side_glass_start_x = fmaxf(back_x - 4.0f, 0.0f);
        float side_glass_step_x = fmaxf(back_x - 2.0f, 0.0f);
        for (int s = -1; s <= 1; s += 2) {
            float sf = float(s);
            float wx = sf * back_x;
            float d0 = sf * (wx - p0.x), d1 = sf * (wx - p1.x);
            float toi = -1.0f;
            if (d0 >= r && d1 < r && (d0 - d1) > 0.0f) toi = clampf((d0 - r) / (d0 - d1), 0.0f, 1.0f);
            else if (d0 <= r + EPS && d0 > -r && (vel.x * sf) > 0.0f) toi = 0.0f;
            if (toi >= 0.0f) {
                v3 hp = lerp3(p0, p1, toi);
                if (fabsf(hp.z) <= side_z + r && hp.y <= back_wall_h + r) {
                    bool is_glass = hp.y <= back_glass_h;
                    consider_hit(best, {
                        true, toi, is_glass ? COL_WALL_GLASS : COL_WALL_MESH,
                        mk3(-sf, 0.0f, 0.0f),
                        is_glass ? p.wall_cor_glass : p.wall_cor_mesh,
                        is_glass ? p.wall_mu_glass : p.wall_mu_mesh,
                        mk3(sf * (back_x - r), hp.y, hp.z)
                    });
                }
            }
        }
        for (int s = -1; s <= 1; s += 2) {
            float sf = float(s);
            float wz = sf * side_z;
            float d0 = sf * (wz - p0.z), d1 = sf * (wz - p1.z);
            float toi = -1.0f;
            if (d0 >= r && d1 < r && (d0 - d1) > 0.0f) toi = clampf((d0 - r) / (d0 - d1), 0.0f, 1.0f);
            else if (d0 <= r + EPS && d0 > -r && (vel.z * sf) > 0.0f) toi = 0.0f;
            if (toi >= 0.0f) {
                v3 hp = lerp3(p0, p1, toi);
                float ax = fabsf(hp.x);
                float total_h = (ax >= side_glass_step_x) ? back_wall_h : back_glass_h;
                if (ax <= back_x + r && hp.y <= total_h + r) {
                    float glass_h = (ax >= side_glass_step_x) ? 3.0f : ((ax >= side_glass_start_x) ? 2.0f : 0.0f);
                    bool is_glass = hp.y <= glass_h;
                    consider_hit(best, {
                        true, toi, is_glass ? COL_WALL_GLASS : COL_WALL_MESH,
                        mk3(0.0f, 0.0f, -sf),
                        is_glass ? p.wall_cor_glass : p.wall_cor_mesh,
                        is_glass ? p.wall_mu_glass : p.wall_mu_mesh,
                        mk3(hp.x, hp.y, sf * (side_z - r))
                    });
                }
            }
        }
    }

    if (p.hoop_present != 0u) {
        float eff_r = r + 0.015f;
        for (int s = -1; s <= 1; s += 2) {
            float sf = float(s);
            float bx = sf * p.backboard_x;
            float d0 = sf * (bx - p0.x), d1 = sf * (bx - p1.x);
            float toi = -1.0f, nx = 0.0f;
            if (d0 >= eff_r && d1 < eff_r && (d0 - d1) > 0.0f) { toi = clampf((d0 - eff_r) / (d0 - d1), 0.0f, 1.0f); nx = -sf; }
            else if (d0 <= -eff_r && d1 > -eff_r && (d1 - d0) > 0.0f) { toi = clampf((-eff_r - d0) / (d1 - d0), 0.0f, 1.0f); nx = sf; }
            else if (fabsf(d0) < eff_r && (vel.x * sf > 0.0f && d0 > 0.0f)) { toi = 0.0f; nx = -sf; }
            if (toi >= 0.0f) {
                v3 hp = lerp3(p0, p1, toi);
                if (hp.y >= p.backboard_min_y - r && hp.y <= p.backboard_max_y + r && fabsf(hp.z) <= p.backboard_half_w + r) {
                    consider_hit(best, {true, toi, COL_BACKBOARD, mk3(nx, 0.0f, 0.0f), p.cor_backboard, 0.32f, hp});
                }
            }
        }
        float r_sum = r + p.tube_radius;
        float max_reach = p.rim_radius + r_sum;
        float min_y = fminf(p0.y, p1.y), max_y = fmaxf(p0.y, p1.y);
        float min_z = fminf(p0.z, p1.z), max_z = fmaxf(p0.z, p1.z);
        if (!(max_y < p.rim_y - r_sum || min_y > p.rim_y + r_sum || max_z < -max_reach || min_z > max_reach)) {
            float min_x = fminf(p0.x, p1.x), max_x = fmaxf(p0.x, p1.x);
            for (int s = -1; s <= 1; s += 2) {
                float hx = float(s) * p.hoop_x;
                if (max_x < hx - max_reach || min_x > hx + max_reach) continue;
                v3 n0;
                if (rim_sdf(p0, hx, p.rim_y, p.rim_radius, r_sum, n0) <= 0.0f) {
                    if (dot3(n0, vel) < 0.0f) consider_hit(best, {true, 0.0f, COL_RIM, n0, p.cor_rim, p.mu_rim, p0});
                    continue;
                }
                float prev_t = 0.0f;
                for (int i = 1; i <= 12; ++i) {
                    float cur_t = float(i) / 12.0f;
                    v3 tmp_n;
                    if (rim_sdf(lerp3(p0, p1, cur_t), hx, p.rim_y, p.rim_radius, r_sum, tmp_n) <= 0.0f) {
                        float lo = prev_t, hi = cur_t;
                        for (int b = 0; b < 16; ++b) {
                            float mid = 0.5f * (lo + hi);
                            if (rim_sdf(lerp3(p0, p1, mid), hx, p.rim_y, p.rim_radius, r_sum, tmp_n) > 0.0f) lo = mid; else hi = mid;
                        }
                        v3 hp = lerp3(p0, p1, hi);
                        v3 normal;
                        rim_sdf(hp, hx, p.rim_y, p.rim_radius, r_sum, normal);
                        consider_hit(best, {true, hi, COL_RIM, normal, p.cor_rim, p.mu_rim, hp});
                        break;
                    }
                    prev_t = cur_t;
                }
            }
        }
    }

    if (p.goal_present != 0u) {
        float r_sum = r + p.goal_post_radius;
        float min_ax = fminf(fabsf(p0.x), fabsf(p1.x));
        float max_ax = fmaxf(fabsf(p0.x), fabsf(p1.x));
        if (!(max_ax < p.goal_line_x - r_sum || min_ax > p.goal_line_x + r_sum)) {
            float y_min = (p.goal_upright_above != 0u) ? p.goal_crossbar_y : 0.0f;
            float y_max = (p.goal_upright_above != 0u) ? (p.goal_upright_top_y + r) : (p.goal_crossbar_y + r);
            for (int xs = -1; xs <= 1; xs += 2) {
                float gx = float(xs) * p.goal_line_x;
                for (int zs = -1; zs <= 1; zs += 2) {
                    float toi, nx, nz;
                    if (swept_vcyl(p0, p1, vel, gx, float(zs) * p.goal_half_width_z, r_sum, y_min, y_max, toi, nx, nz)) {
                        consider_hit(best, {true, toi, COL_GOAL_POST, mk3(nx, 0.0f, nz), p.goal_cor_post, 0.35f, lerp3(p0, p1, toi)});
                    }
                }
                float toi, nx, ny;
                if (swept_hcyl(p0, p1, vel, gx, p.goal_crossbar_y, r_sum, -p.goal_half_width_z - r, p.goal_half_width_z + r, toi, nx, ny)) {
                    consider_hit(best, {true, toi, COL_CROSSBAR, mk3(nx, ny, 0.0f), p.goal_cor_post, 0.35f, lerp3(p0, p1, toi)});
                }
            }
        }
    }

    return best;
}

extern "C" __global__ void agon_batch_step(const GpuSportParams* __restrict__ params_ptr, GpuWorldState* __restrict__ worlds) {
    const GpuSportParams p = *params_ptr;
    const uint32_t gid = blockIdx.x * blockDim.x + threadIdx.x;
    if (gid >= p.world_count) return;

    GpuWorldState w = worlds[gid];
    v3 pos = mk3(w.px, w.py, w.pz);
    v3 vel = mk3(w.vx, w.vy, w.vz);
    v3 omega = mk3(w.wx, w.wy, w.wz);
    v3 ori = mk3(w.ox, w.oy, w.oz);
    uint32_t tick = w.tick;
    uint32_t seed_lo = w.rng_seed_lo;
    uint32_t seed_hi = w.rng_seed_hi;
    uint32_t flags = w.flags;
    float shot_ox = w.shot_ox;
    float shot_oz = w.shot_oz;
    uint32_t bounce_count = w.bounce_count;
    uint32_t in_bounds_bounces = w.in_bounds_bounces;
    uint32_t net_crossings = w.net_crossings;
    uint32_t passivity_violations = w.passivity_violations;
    uint32_t last_col = w.last_collision_kind;

    const bool is_prolate = (p.aero_model == 3u || p.aero_model == 4u);
    for (uint32_t step_i = 0u; step_i < p.steps_per_dispatch; ++step_i) {
        v3 p0 = pos;
        BallDeriv k1 = eval_ball_deriv(p, vel, omega, ori, tick, seed_lo);
        v3 o2 = is_prolate ? safe_norm(add3(ori, mul3(k1.dori, p.half_dt))) : ori;
        BallDeriv k2 = eval_ball_deriv(p, add3(vel, mul3(k1.dvel, p.half_dt)), add3(omega, mul3(k1.domega, p.half_dt)), o2, tick, seed_lo);
        v3 o3 = is_prolate ? safe_norm(add3(ori, mul3(k2.dori, p.half_dt))) : ori;
        BallDeriv k3 = eval_ball_deriv(p, add3(vel, mul3(k2.dvel, p.half_dt)), add3(omega, mul3(k2.domega, p.half_dt)), o3, tick, seed_lo);
        v3 o4 = is_prolate ? safe_norm(add3(ori, mul3(k3.dori, p.dt))) : ori;
        BallDeriv k4 = eval_ball_deriv(p, add3(vel, mul3(k3.dvel, p.dt)), add3(omega, mul3(k3.domega, p.dt)), o4, tick, seed_lo);

        v3 dp = mul3(add3(add3(k1.dpos, mul3(add3(k2.dpos, k3.dpos), 2.0f)), k4.dpos), p.sixth_dt);
        v3 dv = mul3(add3(add3(k1.dvel, mul3(add3(k2.dvel, k3.dvel), 2.0f)), k4.dvel), p.sixth_dt);
        v3 dw = mul3(add3(add3(k1.domega, mul3(add3(k2.domega, k3.domega), 2.0f)), k4.domega), p.sixth_dt);
        vel = add3(vel, dv);
        omega = add3(omega, dw);
        if (is_prolate) {
            v3 dori = mul3(add3(add3(k1.dori, mul3(add3(k2.dori, k3.dori), 2.0f)), k4.dori), p.sixth_dt);
            v3 next_o = add3(ori, dori);
            float n_o = len3(next_o);
            if (n_o > EPS) ori = mul3(next_o, 1.0f / n_o);
        }

        v3 cur_pos = p0, rem_dp = dp;
        for (uint32_t sub = 0u; sub < MAX_SUB_IMPACTS; ++sub) {
            v3 seg_end = add3(cur_pos, rem_dp);
            ImpactHit imp = find_earliest_impact(p, cur_pos, seg_end, vel);
            if (!imp.hit) { pos = seg_end; break; }

            v3 contact_pos = add3(imp.pos, mul3(imp.normal, SEP));
            v3 n = safe_norm(imp.normal);
            if (dot3(n, n) <= 0.0f) n = mk3(0.0f, 1.0f, 0.0f);
            if (dot3(vel, n) < 0.0f) {
                float pre_ke = ball_ke(p, vel, omega);
                if (p.sport_id == 3u && imp.kind == COL_GROUND) {
                    uint32_t hi_m = (seed_hi & 0x7fffffffu) % 628u;
                    uint32_t lo_m = ((tick * 37u) ^ seed_lo) % 628u;
                    float ang = float((hi_m * 400u + lo_m) % 628u) * 0.01f;
                    float amp = 0.28f * (1.0f - fabsf(ori.y));
                    v3 np = safe_norm(mk3(n.x + cosf(ang) * amp, n.y, n.z + sinf(ang) * amp));
                    if (dot3(vel, np) < 0.0f) n = np;
                }
                float vn_eff = dot3(vel, n);
                bool ground = imp.kind == COL_GROUND;
                float cor = ground ? imp.cor * ground_restitution_scale(p, -vn_eff) : imp.cor;
                float tangential_cor = ground ? p.bounce_tangential_cor : 0.0f;
                float e = clampf(cor, 0.0f, 1.0f);
                float mu = fmaxf(imp.mu, 0.0f);
                v3 v_t_in = sub3(vel, mul3(n, vn_eff));
                v3 v_n_out = mul3(n, -e * vn_eff);
                v3 surf_spin = cross3(omega, mul3(n, -p.radius_m));
                v3 v_slip = add3(v_t_in, sub3(surf_spin, mul3(n, dot3(surf_spin, n))));
                float slip_norm = len3(v_slip);
                v3 v_t_out = v_t_in, w_out = omega;
                if (slip_norm > EPS) {
                    float alpha = p.inertia_factor;
                    float dv_mag = fminf(slip_norm * (alpha / (1.0f + alpha)) * (1.0f + tangential_cor), mu * (1.0f + e) * (-vn_eff));
                    v3 dv_t = mul3(v_slip, -dv_mag / slip_norm);
                    float denom = alpha * p.radius_m;
                    v3 d_w = (denom > EPS) ? mul3(cross3(n, dv_t), -1.0f / denom) : mk3(0.0f, 0.0f, 0.0f);
                    v_t_out = add3(v_t_in, dv_t);
                    w_out = add3(omega, d_w);
                }
                w_out = sub3(w_out, mul3(n, dot3(w_out, n) * 0.15f));
                vel = add3(v_n_out, v_t_out);
                omega = w_out;
                float post_ke = ball_ke(p, vel, omega);
                if (post_ke > pre_ke && post_ke > EPS) {
                    float sc = sqrtf(pre_ke / post_ke);
                    vel = mul3(vel, sc); omega = mul3(omega, sc);
                }
                if (ball_ke(p, vel, omega) > pre_ke * 1.0001f + 1.0e-5f) passivity_violations += 1u;
            }

            last_col = imp.kind;
            if (imp.kind == COL_GROUND) {
                bounce_count += 1u;
                if (fabsf(contact_pos.x) <= p.half_length_x && fabsf(contact_pos.z) <= p.half_width_z) {
                    in_bounds_bounces += 1u; flags |= FLAG_LAST_BOUNCE_IN_BOUNDS;
                } else {
                    flags &= ~FLAG_LAST_BOUNCE_IN_BOUNDS;
                }
            } else if (imp.kind == COL_NET_MESH || imp.kind == COL_NET_CORD || imp.kind == COL_NET_POST) {
                flags |= FLAG_HIT_NET;
            } else if (imp.kind == COL_BACKBOARD || imp.kind == COL_RIM) {
                flags |= FLAG_HIT_RIM_OR_BOARD;
            } else if (imp.kind == COL_GOAL_POST || imp.kind == COL_CROSSBAR) {
                flags |= FLAG_HIT_GOAL_POST;
            }

            float rem_frac = fmaxf(1.0f - imp.toi, 0.0f);
            cur_pos = contact_pos;
            if (rem_frac <= EPS) { pos = cur_pos; break; }
            rem_dp = mul3(vel, p.dt * rem_frac);
        }

        if (pos.y < p.radius_m) { pos.y = p.radius_m; if (vel.y < 0.0f) vel.y = 0.0f; }
        if (p.net_present != 0u && ((p0.x < 0.0f && pos.x >= 0.0f) || (p0.x > 0.0f && pos.x <= 0.0f))) net_crossings += 1u;

        if (p.hoop_present != 0u && p0.y >= p.rim_y && pos.y < p.rim_y) {
            float denom = p0.y - pos.y;
            float t_c = (denom > 0.0f) ? clampf((p0.y - p.rim_y) / denom, 0.0f, 1.0f) : 0.0f;
            v3 cp = lerp3(p0, pos, t_c);
            float inner_r = p.rim_radius - p.tube_radius;
            for (int side = -1; side <= 1; side += 2) {
                float hx = float(side) * p.hoop_x;
                float dxh = cp.x - hx;
                if (dxh * dxh + cp.z * cp.z < inner_r * inner_r) {
                    flags &= ~(FLAG_SCORED_POS_X | FLAG_SCORED_NEG_X | FLAG_SHOT_POINTS_MASK);
                    flags |= (side > 0) ? FLAG_SCORED_POS_X : FLAG_SCORED_NEG_X;
                    float sx = shot_ox - hx;
                    uint32_t pts = ((sx * sx + shot_oz * shot_oz >= p.three_pt_radius * p.three_pt_radius) || (fabsf(shot_oz) >= p.three_pt_corner_z)) ? 3u : 2u;
                    flags |= (pts << FLAG_SHOT_POINTS_SHIFT);
                    break;
                }
            }
        }
        if (p.goal_present != 0u && p.sport_id == 2u) {
            float tx = p.goal_line_x + p.radius_m;
            if (fabsf(pos.z) < p.goal_half_width_z - p.radius_m && pos.y < p.goal_crossbar_y - p.radius_m) {
                if (p0.x <= tx && pos.x > tx) { flags &= ~(FLAG_SCORED_POS_X | FLAG_SCORED_NEG_X | FLAG_SHOT_POINTS_MASK); flags |= FLAG_SCORED_POS_X | (1u << FLAG_SHOT_POINTS_SHIFT); }
                else if (p0.x >= -tx && pos.x < -tx) { flags &= ~(FLAG_SCORED_POS_X | FLAG_SCORED_NEG_X | FLAG_SHOT_POINTS_MASK); flags |= FLAG_SCORED_NEG_X | (1u << FLAG_SHOT_POINTS_SHIFT); }
            }
        }

        if (pos.x > p.containment_x) { pos.x = p.containment_x; if (vel.x > 0.0f) vel.x *= -0.5f; }
        else if (pos.x < -p.containment_x) { pos.x = -p.containment_x; if (vel.x < 0.0f) vel.x *= -0.5f; }
        if (pos.z > p.containment_z) { pos.z = p.containment_z; if (vel.z > 0.0f) vel.z *= -0.5f; }
        else if (pos.z < -p.containment_z) { pos.z = -p.containment_z; if (vel.z < 0.0f) vel.z *= -0.5f; }
        if (pos.y > p.containment_y) { pos.y = p.containment_y; if (vel.y > 0.0f) vel.y = 0.0f; }
        else if (pos.y < p.radius_m) { pos.y = p.radius_m; }

        tick += 1u;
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
    worlds[gid] = w;
}
