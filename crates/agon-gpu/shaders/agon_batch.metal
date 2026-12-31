// Agon Non-Authoritative GPU Batch Physics Kernel — Apple Metal (MSL)
// License: GNU AGPL-3.0-or-later (https://github.com/kvnloo/agon)
//
// Strictly gated behind the Agon Determinism Firewall: for massive parallel RL rollouts,
// Monte-Carlo shot-value search, and player-twin fitting ONLY. Never used for authoritative
// GGPO rollback hashing (which runs exclusively on Q32.32 fixed-point CPU/WASM).

#include <metal_stdlib>
using namespace metal;

constant float EPS = 1.0e-6f;
constant float SEP = 1.0e-6f;
constant float TAU = 6.283185307179586f;
constant uint MAX_SUB_IMPACTS = 4u;

constant uint FLAG_IN_FLIGHT = 1u << 0u;
constant uint FLAG_SCORED_POS_X = 1u << 1u;
constant uint FLAG_SCORED_NEG_X = 1u << 2u;
constant uint FLAG_SHOT_POINTS_SHIFT = 3u;
constant uint FLAG_SHOT_POINTS_MASK = 7u << 3u;
constant uint FLAG_HIT_NET = 1u << 6u;
constant uint FLAG_HIT_RIM_OR_BOARD = 1u << 7u;
constant uint FLAG_HIT_GOAL_POST = 1u << 8u;
constant uint FLAG_LAST_BOUNCE_IN_BOUNDS = 1u << 9u;

constant uint COL_NONE = 0u;
constant uint COL_GROUND = 1u;
constant uint COL_NET_MESH = 2u;
constant uint COL_NET_CORD = 3u;
constant uint COL_NET_POST = 4u;
constant uint COL_BACKBOARD = 5u;
constant uint COL_RIM = 6u;
constant uint COL_GOAL_POST = 7u;
constant uint COL_CROSSBAR = 8u;
constant uint COL_WALL_GLASS = 9u;
constant uint COL_WALL_MESH = 10u;

struct GpuSportParams {
    uint sport_id;
    uint aero_model;
    uint steps_per_dispatch;
    uint world_count;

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
    uint sim_hz;

    uint net_present;
    float net_center_height;
    float net_post_height;
    float net_post_half_span;

    float net_post_radius;
    float net_cor_mesh;
    float net_cor_cord;
    float net_cor_post;

    uint hoop_present;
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
    uint goal_present;
    uint goal_upright_above;

    float goal_line_x;
    float goal_half_width_z;
    float goal_crossbar_y;
    float goal_upright_top_y;

    float goal_post_radius;
    float goal_cor_post;
    uint enclosure_present;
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

struct GpuWorldState {
    float px;
    float py;
    float pz;
    uint tick;

    float vx;
    float vy;
    float vz;
    uint rng_seed_lo;

    float wx;
    float wy;
    float wz;
    uint rng_seed_hi;

    float ox;
    float oy;
    float oz;
    uint flags;

    float shot_ox;
    float shot_oz;
    uint bounce_count;
    uint in_bounds_bounces;

    uint net_crossings;
    uint passivity_violations;
    uint last_collision_kind;
    uint reserved;
};

struct BallDeriv {
    float3 dpos;
    float3 dvel;
    float3 domega;
    float3 dori;
};

struct ImpactHit {
    bool hit;
    float toi;
    uint kind;
    float3 normal;
    float cor;
    float mu;
    float3 pos;
};

inline float3 safe_norm(float3 v) {
    float n = length(v);
    return (n > 1.0e-12f) ? (v / n) : float3(0.0f);
}

inline float ball_ke(constant GpuSportParams& p, float3 vel, float3 omega) {
    float v_sq = dot(vel, vel);
    float w_sq = dot(omega, omega);
    float r = p.radius_m;
    return 0.5f * p.mass_kg * (v_sq + p.inertia_factor * r * r * w_sq);
}

inline BallDeriv eval_ball_deriv(
    constant GpuSportParams& p,
    float3 vel,
    float3 omega,
    float3 ori,
    uint tick,
    uint rng_seed_lo
) {
    float v_norm = length(vel);
    float3 accel = float3(0.0f, -p.gravity, 0.0f);
    float3 dori = float3(0.0f);

    if (v_norm > EPS) {
        float w_norm = length(omega);
        float drag_scalar = 0.0f;
        if (p.aero_model == 0u || p.aero_model == 1u) {
            drag_scalar = p.drag_k_base * v_norm;
        } else if (p.aero_model == 2u) {
            float re = v_norm * p.re_factor;
            float t = clamp((re - 130000.0f) * 1.0e-5f, 0.0f, 1.0f);
            float smooth = t * t * (3.0f - 2.0f * t);
            float cd = mix(p.cd_base, p.cd_broadside, smooth);
            drag_scalar = p.half_rho_area_inv_mass * cd * v_norm;
        } else if (p.aero_model == 3u) {
            float cos_a = min(fabs(dot(ori, vel)) / v_norm, 1.0f);
            float cos2 = cos_a * cos_a;
            float sin2 = 1.0f - cos2;
            drag_scalar = (p.drag_k_base * cos2 + p.drag_k_broadside * sin2) * v_norm;
        } else if (p.aero_model == 4u) {
            float3 v_hat = vel / v_norm;
            float align = clamp(dot(ori, v_hat), -1.0f, 1.0f);
            float misalign = clamp(1.0f - align, 0.0f, 1.0f);
            float drag_k = mix(p.drag_k_base, p.drag_k_broadside, misalign);
            drag_scalar = drag_k * v_norm;
        } else if (p.aero_model == 5u) {
            float s_t = (w_norm > EPS) ? clamp((p.radius_m * w_norm / v_norm) * 2.5f, 0.0f, 1.0f) : 0.0f;
            float cd = mix(p.cd_base, p.cd_broadside, s_t);
            drag_scalar = p.half_rho_area_inv_mass * cd * v_norm;
        } else {
            float re = v_norm * p.re_factor;
            float t = clamp((re - 45000.0f) * 2.0e-5f, 0.0f, 1.0f);
            float smooth = t * t * (3.0f - 2.0f * t);
            float cd_re = mix(p.cd_base, p.cd_broadside, smooth);
            float cd = (w_norm > EPS) ? (cd_re + 0.18f * min(p.radius_m * w_norm / v_norm, 0.5f)) : cd_re;
            drag_scalar = p.half_rho_area_inv_mass * cd * v_norm;
        }
        accel -= vel * drag_scalar;

        if (w_norm > EPS && p.aero_model != 4u) {
            float floor_s = (p.aero_model == 6u) ? 0.18f : p.magnus_spin_floor;
            float denom = p.radius_m * w_norm + floor_s * v_norm;
            float magnus_coeff = p.magnus_k_r * (v_norm / denom);
            float3 lift = cross(omega, vel);
            float upward_share = clamp(lift.y / (w_norm * v_norm), 0.0f, 1.0f);
            float lift_scale = 1.0f - (1.0f - p.backspin_cl_scale) * upward_share;
            accel += lift * (magnus_coeff * lift_scale);
            if (p.aero_model == 5u) {
                float3 v_hat = vel / v_norm;
                float o_dot_v = dot(ori, v_hat);
                float3 o_perp = ori - v_hat * o_dot_v;
                float spin_gate = w_norm / (w_norm + 60.0f);
                float ssw_amp = p.half_rho_area_inv_mass * 0.085f * v_norm * v_norm * (2.0f * o_dot_v * spin_gate);
                accel += o_perp * ssw_amp;
            }
        }

        if ((p.sport_id == 2u || p.sport_id == 7u) && w_norm < 12.0f && v_norm > 8.0f) {
            float3 v_hat = vel / v_norm;
            float phase_seed = float(rng_seed_lo ^ 0x7f4a7c15u) * 2.3283064365386963e-10f;
            float t_sec = float(tick) * p.dt;
            float freq = p.knuckle_freq_k * v_norm;
            float angle = TAU * freq * t_sec + phase_seed;
            float flutter_z = sin(angle);
            float flutter_y = cos(angle * 1.37f + 1.0f);
            float3 lat = safe_norm(float3(-v_hat.z, 0.0f, v_hat.x));
            float3 up = safe_norm(cross(v_hat, lat));
            float flutter_amp = p.half_rho_area_inv_mass * v_norm * v_norm * 0.18f;
            accel += lat * (flutter_z * flutter_amp) + up * (flutter_y * flutter_amp * 0.5f);
        }

        if (p.aero_model == 3u) {
            float3 v_hat = vel / v_norm;
            float axial_spin = fabs(dot(omega, ori));
            float stability = clamp(axial_spin / (axial_spin + 25.0f), 0.0f, 1.0f);
            float align_rate = 3.2f * stability;
            float precess_rate = 1.4f * (1.0f - 0.5f * stability);
            dori = (v_hat - ori) * align_rate + cross(ori, v_hat) * precess_rate;
        } else if (p.aero_model == 4u) {
            float3 v_hat = vel / v_norm;
            float align = clamp(dot(ori, v_hat), -1.0f, 1.0f);
            dori = (v_hat - ori) * 32.0f;
            if (align < -0.95f) {
                float3 perp = float3(v_hat.z, 0.0f, -v_hat.x);
                float3 kick_dir = (length(perp) > EPS) ? safe_norm(perp) : float3(1.0f, 0.0f, 0.0f);
                dori += kick_dir * 12.0f;
            }
        }
    }

    BallDeriv out;
    out.dpos = vel;
    out.dvel = accel;
    out.domega = omega * (-p.spin_decay_rate);
    out.dori = dori;
    return out;
}

inline void consider_hit(thread ImpactHit& best, ImpactHit cand) {
    if (cand.hit && (!best.hit || cand.toi < best.toi)) {
        best = cand;
    }
}

inline float ground_restitution_scale(constant GpuSportParams& p, float speed) {
    if (p.bounce_high_speed == 0.0f) return 1.0f;
    if (speed <= p.bounce_mid_speed) {
        float t = (speed - p.bounce_reference_speed) / (p.bounce_mid_speed - p.bounce_reference_speed);
        return 1.0f + (p.bounce_mid_cor_ratio - 1.0f) * clamp(t, 0.0f, 1.0f);
    }
    float t = (speed - p.bounce_mid_speed) / (p.bounce_high_speed - p.bounce_mid_speed);
    return p.bounce_mid_cor_ratio + (p.bounce_high_cor_ratio - p.bounce_mid_cor_ratio) * clamp(t, 0.0f, 1.0f);
}

inline ImpactHit swept_ground(constant GpuSportParams& p, float3 p0, float3 p1, float3 vel) {
    ImpactHit out;
    out.hit = false;
    float r = p.radius_m;
    if (p0.y >= r && p1.y < r) {
        float denom = p0.y - p1.y;
        float toi = (denom > 0.0f) ? clamp((p0.y - r) / denom, 0.0f, 1.0f) : 0.0f;
        float3 hit_p = mix(p0, p1, toi);
        out.hit = true;
        out.toi = toi;
        out.kind = COL_GROUND;
        out.normal = float3(0.0f, 1.0f, 0.0f);
        out.cor = p.surface_cor;
        out.mu = p.surface_mu;
        out.pos = float3(hit_p.x, r, hit_p.z);
        return out;
    }
    if (p0.y <= r + EPS && vel.y < -0.02f) {
        out.hit = true;
        out.toi = 0.0f;
        out.kind = COL_GROUND;
        out.normal = float3(0.0f, 1.0f, 0.0f);
        out.cor = p.surface_cor;
        out.mu = p.surface_mu;
        out.pos = float3(p0.x, r, p0.z);
    }
    return out;
}

inline bool swept_vertical_cyl_xz(
    float3 p0, float3 p1, float3 vel,
    float cx, float cz, float r_sum, float y_min, float y_max,
    thread float& out_toi, thread float& out_nx, thread float& out_nz
) {
    float ox = p0.x - cx;
    float oz = p0.z - cz;
    float dx = p1.x - p0.x;
    float dz = p1.z - p0.z;
    float a = dx * dx + dz * dz;
    float c = ox * ox + oz * oz - r_sum * r_sum;
    if (c <= 0.0f) {
        if (ox * vel.x + oz * vel.z < 0.0f && p0.y >= y_min && p0.y <= y_max) {
            float3 n = safe_norm(float3(ox, 0.0f, oz));
            out_toi = 0.0f;
            out_nx = n.x;
            out_nz = n.z;
            return true;
        }
        return false;
    }
    if (a <= 1.0e-12f) return false;
    float b_half = ox * dx + oz * dz;
    if (b_half >= 0.0f) return false;
    float disc = b_half * b_half - a * c;
    if (disc < 0.0f) return false;
    float toi = (-b_half - sqrt(disc)) / a;
    if (toi < 0.0f || toi > 1.0f) return false;
    float3 hit = mix(p0, p1, toi);
    if (hit.y < y_min || hit.y > y_max) return false;
    float3 n = safe_norm(float3(hit.x - cx, 0.0f, hit.z - cz));
    out_toi = toi;
    out_nx = n.x;
    out_nz = n.z;
    return true;
}

inline bool swept_horizontal_cyl_xy(
    float3 p0, float3 p1, float3 vel,
    float cx, float cy, float r_sum, float z_min, float z_max,
    thread float& out_toi, thread float& out_nx, thread float& out_ny
) {
    float ox = p0.x - cx;
    float oy = p0.y - cy;
    float dx = p1.x - p0.x;
    float dy = p1.y - p0.y;
    float a = dx * dx + dy * dy;
    float c = ox * ox + oy * oy - r_sum * r_sum;
    if (c <= 0.0f) {
        if (ox * vel.x + oy * vel.y < 0.0f && p0.z >= z_min && p0.z <= z_max) {
            float3 n = safe_norm(float3(ox, oy, 0.0f));
            out_toi = 0.0f;
            out_nx = n.x;
            out_ny = n.y;
            return true;
        }
        return false;
    }
    if (a <= 1.0e-12f) return false;
    float b_half = ox * dx + oy * dy;
    if (b_half >= 0.0f) return false;
    float disc = b_half * b_half - a * c;
    if (disc < 0.0f) return false;
    float toi = (-b_half - sqrt(disc)) / a;
    if (toi < 0.0f || toi > 1.0f) return false;
    float3 hit = mix(p0, p1, toi);
    if (hit.z < z_min || hit.z > z_max) return false;
    float3 n = safe_norm(float3(hit.x - cx, hit.y - cy, 0.0f));
    out_toi = toi;
    out_nx = n.x;
    out_ny = n.y;
    return true;
}

inline ImpactHit swept_net_plane(constant GpuSportParams& p, float3 p0, float3 p1, float3 vel) {
    ImpactHit out;
    out.hit = false;
    float r = p.radius_m;
    float dx = p1.x - p0.x;
    float toi = 0.0f;
    float nx = 0.0f;
    if (p0.x >= r && p1.x < r && dx < 0.0f) {
        toi = clamp((p0.x - r) / (-dx), 0.0f, 1.0f);
        nx = 1.0f;
    } else if (p0.x <= -r && p1.x > -r && dx > 0.0f) {
        toi = clamp((-r - p0.x) / dx, 0.0f, 1.0f);
        nx = -1.0f;
    } else if (fabs(p0.x) < r && ((p0.x >= 0.0f && vel.x < 0.0f) || (p0.x <= 0.0f && vel.x > 0.0f))) {
        toi = 0.0f;
        nx = (p0.x >= 0.0f) ? 1.0f : -1.0f;
    } else {
        return out;
    }

    float3 hit_pos = mix(p0, p1, toi);
    if (fabs(hit_pos.z) > p.net_post_half_span) return out;
    float ratio = min(fabs(hit_pos.z) / max(p.net_post_half_span, EPS), 1.0f);
    float h_net = p.net_center_height + (p.net_post_height - p.net_center_height) * ratio * ratio;
    if (hit_pos.y - r > h_net || hit_pos.y + r < p.net_bottom_height) return out;

    out.hit = true;
    out.toi = toi;
    out.pos = float3(nx * r, hit_pos.y, hit_pos.z);
    float cord_band = min(p.net_center_height * 0.08f, 0.055f);
    if (hit_pos.y >= h_net - cord_band) {
        out.kind = COL_NET_CORD;
        out.normal = safe_norm(float3(nx * 0.82f, 0.57f, 0.0f));
        out.cor = p.net_cor_cord;
        out.mu = 0.35f;
    } else {
        out.kind = COL_NET_MESH;
        out.normal = float3(nx, 0.0f, 0.0f);
        out.cor = p.net_cor_mesh;
        out.mu = 0.45f;
    }
    return out;
}

inline ImpactHit swept_net_posts(constant GpuSportParams& p, float3 p0, float3 p1, float3 vel) {
    ImpactHit best;
    best.hit = false;
    float r_sum = p.radius_m + p.net_post_radius;
    if ((p0.x > r_sum && p1.x > r_sum) || (p0.x < -r_sum && p1.x < -r_sum)) return best;
    float max_y = p.net_post_height + p.radius_m;
    for (int s = -1; s <= 1; s += 2) {
        float post_z = float(s) * p.net_post_half_span;
        float toi, nx, nz;
        if (swept_vertical_cyl_xz(p0, p1, vel, 0.0f, post_z, r_sum, 0.0f, max_y, toi, nx, nz)) {
            ImpactHit cand;
            cand.hit = true;
            cand.toi = toi;
            cand.kind = COL_NET_POST;
            cand.normal = float3(nx, 0.0f, nz);
            cand.cor = p.net_cor_post;
            cand.mu = 0.35f;
            cand.pos = mix(p0, p1, toi);
            consider_hit(best, cand);
        }
    }
    return best;
}

inline ImpactHit swept_backboards(constant GpuSportParams& p, float3 p0, float3 p1, float3 vel) {
    ImpactHit best;
    best.hit = false;
    float r = p.radius_m;
    float eff_r = r + 0.015f;
    for (int s = -1; s <= 1; s += 2) {
        float sign_f = float(s);
        float bx = sign_f * p.backboard_x;
        float d0 = sign_f * (bx - p0.x);
        float d1 = sign_f * (bx - p1.x);
        float toi = 0.0f;
        float normal_x = 0.0f;
        if (d0 >= eff_r && d1 < eff_r && (d0 - d1) > 0.0f) {
            toi = clamp((d0 - eff_r) / (d0 - d1), 0.0f, 1.0f);
            normal_x = -sign_f;
        } else if (d0 <= -eff_r && d1 > -eff_r && (d1 - d0) > 0.0f) {
            toi = clamp((-eff_r - d0) / (d1 - d0), 0.0f, 1.0f);
            normal_x = sign_f;
        } else if (fabs(d0) < eff_r && (vel.x * sign_f > 0.0f && d0 > 0.0f)) {
            toi = 0.0f;
            normal_x = -sign_f;
        } else {
            continue;
        }
        float3 hit_pos = mix(p0, p1, toi);
        if (hit_pos.y >= p.backboard_min_y - r && hit_pos.y <= p.backboard_max_y + r &&
            fabs(hit_pos.z) <= p.backboard_half_w + r) {
            ImpactHit cand;
            cand.hit = true;
            cand.toi = toi;
            cand.kind = COL_BACKBOARD;
            cand.normal = float3(normal_x, 0.0f, 0.0f);
            cand.cor = p.cor_backboard;
            cand.mu = 0.32f;
            cand.pos = hit_pos;
            consider_hit(best, cand);
        }
    }
    return best;
}

inline float rim_torus_sdf(float3 pos, float hx, float rim_y, float rim_r, float r_sum, thread float3& normal) {
    float dx = pos.x - hx;
    float dy = pos.y - rim_y;
    float dz = pos.z;
    float rho_xz = sqrt(dx * dx + dz * dz);
    float radial = rho_xz - rim_r;
    float dist = sqrt(radial * radial + dy * dy);
    if (rho_xz > EPS && dist > EPS) {
        float cx = hx + rim_r * (dx / rho_xz);
        float cz = rim_r * (dz / rho_xz);
        normal = float3(pos.x - cx, dy, pos.z - cz) / dist;
    } else {
        normal = float3(0.0f, 1.0f, 0.0f);
    }
    return dist - r_sum;
}

inline ImpactHit swept_rim_tori(constant GpuSportParams& p, float3 p0, float3 p1, float3 vel) {
    ImpactHit best;
    best.hit = false;
    float r_sum = p.radius_m + p.tube_radius;
    float max_reach = p.rim_radius + r_sum;
    float3 min_p = min(p0, p1);
    float3 max_p = max(p0, p1);
    if (max_p.y < p.rim_y - r_sum || min_p.y > p.rim_y + r_sum ||
        max_p.z < -max_reach || min_p.z > max_reach) {
        return best;
    }
    for (int s = -1; s <= 1; s += 2) {
        float hx = float(s) * p.hoop_x;
        if (max_p.x < hx - max_reach || min_p.x > hx + max_reach) continue;
        float3 n0;
        float sdf0 = rim_torus_sdf(p0, hx, p.rim_y, p.rim_radius, r_sum, n0);
        if (sdf0 <= 0.0f) {
            if (dot(n0, vel) < 0.0f) {
                ImpactHit cand;
                cand.hit = true;
                cand.toi = 0.0f;
                cand.kind = COL_RIM;
                cand.normal = n0;
                cand.cor = p.cor_rim;
                cand.mu = p.mu_rim;
                cand.pos = p0;
                consider_hit(best, cand);
            }
            continue;
        }
        float prev_t = 0.0f;
        for (int i = 1; i <= 12; ++i) {
            float cur_t = float(i) / 12.0f;
            float3 n_tmp;
            float sdf = rim_torus_sdf(mix(p0, p1, cur_t), hx, p.rim_y, p.rim_radius, r_sum, n_tmp);
            if (sdf <= 0.0f) {
                float lo = prev_t;
                float hi = cur_t;
                for (int b = 0; b < 16; ++b) {
                    float mid = 0.5f * (lo + hi);
                    float m_sdf = rim_torus_sdf(mix(p0, p1, mid), hx, p.rim_y, p.rim_radius, r_sum, n_tmp);
                    if (m_sdf > 0.0f) lo = mid; else hi = mid;
                }
                float3 hit_pos = mix(p0, p1, hi);
                float3 normal;
                rim_torus_sdf(hit_pos, hx, p.rim_y, p.rim_radius, r_sum, normal);
                ImpactHit cand;
                cand.hit = true;
                cand.toi = hi;
                cand.kind = COL_RIM;
                cand.normal = normal;
                cand.cor = p.cor_rim;
                cand.mu = p.mu_rim;
                cand.pos = hit_pos;
                consider_hit(best, cand);
                break;
            }
            prev_t = cur_t;
        }
    }
    return best;
}

inline ImpactHit swept_goal(constant GpuSportParams& p, float3 p0, float3 p1, float3 vel) {
    ImpactHit best;
    best.hit = false;
    float r_sum = p.radius_m + p.goal_post_radius;
    float min_abs_x = min(fabs(p0.x), fabs(p1.x));
    float max_abs_x = max(fabs(p0.x), fabs(p1.x));
    if (max_abs_x < p.goal_line_x - r_sum || min_abs_x > p.goal_line_x + r_sum) return best;

    float y_min = (p.goal_upright_above != 0u) ? p.goal_crossbar_y : 0.0f;
    float y_max = (p.goal_upright_above != 0u) ? (p.goal_upright_top_y + p.radius_m) : (p.goal_crossbar_y + p.radius_m);

    for (int xs = -1; xs <= 1; xs += 2) {
        float gx = float(xs) * p.goal_line_x;
        for (int zs = -1; zs <= 1; zs += 2) {
            float gz = float(zs) * p.goal_half_width_z;
            float toi, nx, nz;
            if (swept_vertical_cyl_xz(p0, p1, vel, gx, gz, r_sum, y_min, y_max, toi, nx, nz)) {
                ImpactHit cand;
                cand.hit = true;
                cand.toi = toi;
                cand.kind = COL_GOAL_POST;
                cand.normal = float3(nx, 0.0f, nz);
                cand.cor = p.goal_cor_post;
                cand.mu = 0.35f;
                cand.pos = mix(p0, p1, toi);
                consider_hit(best, cand);
            }
        }
        float toi, nx, ny;
        if (swept_horizontal_cyl_xy(
            p0, p1, vel, gx, p.goal_crossbar_y, r_sum,
            -p.goal_half_width_z - p.radius_m, p.goal_half_width_z + p.radius_m,
            toi, nx, ny
        )) {
            ImpactHit cand;
            cand.hit = true;
            cand.toi = toi;
            cand.kind = COL_CROSSBAR;
            cand.normal = float3(nx, ny, 0.0f);
            cand.cor = p.goal_cor_post;
            cand.mu = 0.35f;
            cand.pos = mix(p0, p1, toi);
            consider_hit(best, cand);
        }
    }
    return best;
}

inline ImpactHit swept_enclosure_walls(constant GpuSportParams& p, float3 p0, float3 p1, float3 vel) {
    ImpactHit best;
    best.hit = false;
    float r = p.radius_m;
    float back_x = p.half_length_x;
    float side_z = p.half_width_z;
    float back_glass_h = 3.0f;
    float back_wall_h = 4.0f;
    float side_glass_start_x = max(back_x - 4.0f, 0.0f);
    float side_glass_step_x = max(back_x - 2.0f, 0.0f);

    for (int s = -1; s <= 1; s += 2) {
        float sf = float(s);
        float wx = sf * back_x;
        float d0 = sf * (wx - p0.x);
        float d1 = sf * (wx - p1.x);
        float toi = -1.0f;
        if (d0 >= r && d1 < r && (d0 - d1) > 0.0f) {
            toi = clamp((d0 - r) / (d0 - d1), 0.0f, 1.0f);
        } else if (d0 <= r + EPS && d0 > -r && (vel.x * sf) > 0.0f) {
            toi = 0.0f;
        }
        if (toi >= 0.0f) {
            float3 hp = mix(p0, p1, toi);
            if (fabs(hp.z) <= side_z + r && hp.y <= back_wall_h + r) {
                bool is_glass = hp.y <= back_glass_h;
                ImpactHit cand;
                cand.hit = true;
                cand.toi = toi;
                cand.kind = is_glass ? COL_WALL_GLASS : COL_WALL_MESH;
                cand.normal = float3(-sf, 0.0f, 0.0f);
                cand.cor = is_glass ? p.wall_cor_glass : p.wall_cor_mesh;
                cand.mu = is_glass ? p.wall_mu_glass : p.wall_mu_mesh;
                cand.pos = float3(sf * (back_x - r), hp.y, hp.z);
                consider_hit(best, cand);
            }
        }
    }

    for (int s = -1; s <= 1; s += 2) {
        float sf = float(s);
        float wz = sf * side_z;
        float d0 = sf * (wz - p0.z);
        float d1 = sf * (wz - p1.z);
        float toi = -1.0f;
        if (d0 >= r && d1 < r && (d0 - d1) > 0.0f) {
            toi = clamp((d0 - r) / (d0 - d1), 0.0f, 1.0f);
        } else if (d0 <= r + EPS && d0 > -r && (vel.z * sf) > 0.0f) {
            toi = 0.0f;
        }
        if (toi >= 0.0f) {
            float3 hp = mix(p0, p1, toi);
            float ax = fabs(hp.x);
            float total_h = (ax >= side_glass_step_x) ? back_wall_h : back_glass_h;
            if (ax <= back_x + r && hp.y <= total_h + r) {
                float glass_h = (ax >= side_glass_step_x) ? 3.0f : ((ax >= side_glass_start_x) ? 2.0f : 0.0f);
                bool is_glass = hp.y <= glass_h;
                ImpactHit cand;
                cand.hit = true;
                cand.toi = toi;
                cand.kind = is_glass ? COL_WALL_GLASS : COL_WALL_MESH;
                cand.normal = float3(0.0f, 0.0f, -sf);
                cand.cor = is_glass ? p.wall_cor_glass : p.wall_cor_mesh;
                cand.mu = is_glass ? p.wall_mu_glass : p.wall_mu_mesh;
                cand.pos = float3(hp.x, hp.y, sf * (side_z - r));
                consider_hit(best, cand);
            }
        }
    }
    return best;
}

inline ImpactHit find_earliest_impact(constant GpuSportParams& p, float3 p0, float3 p1, float3 vel) {
    ImpactHit best = swept_ground(p, p0, p1, vel);
    if (p.net_present != 0u) {
        consider_hit(best, swept_net_posts(p, p0, p1, vel));
        consider_hit(best, swept_net_plane(p, p0, p1, vel));
    }
    if (p.enclosure_present != 0u) {
        consider_hit(best, swept_enclosure_walls(p, p0, p1, vel));
    }
    if (p.hoop_present != 0u) {
        consider_hit(best, swept_backboards(p, p0, p1, vel));
        consider_hit(best, swept_rim_tori(p, p0, p1, vel));
    }
    if (p.goal_present != 0u) {
        consider_hit(best, swept_goal(p, p0, p1, vel));
    }
    return best;
}

inline void apply_passive_bounce(
    constant GpuSportParams& p,
    ImpactHit impact,
    uint tick,
    uint rng_seed_lo,
    uint rng_seed_hi,
    float3 ori,
    thread float3& vel,
    thread float3& omega,
    thread uint& passivity_violations
) {
    float3 n = safe_norm(impact.normal);
    if (dot(n, n) <= 0.0f) n = float3(0.0f, 1.0f, 0.0f);
    float vn = dot(vel, n);
    if (vn >= 0.0f) return;

    float pre_ke = ball_ke(p, vel, omega);

    if (p.sport_id == 3u && impact.kind == COL_GROUND) {
        float pitch = ori.y;
        uint hi_mod = (rng_seed_hi & 0x7fffffffu) % 628u;
        uint lo_mod = ((tick * 37u) ^ rng_seed_lo) % 628u;
        uint phase_idx = (hi_mod * 400u + lo_mod) % 628u;
        float phase_angle = float(phase_idx) * 0.01f;
        float deflect_amp = 0.28f * (1.0f - fabs(pitch));
        float3 n_pert = safe_norm(float3(n.x + cos(phase_angle) * deflect_amp, n.y, n.z + sin(phase_angle) * deflect_amp));
        if (dot(vel, n_pert) < 0.0f) n = n_pert;
    }

    float vn_eff = dot(vel, n);
    bool ground = impact.kind == COL_GROUND;
    float cor = ground ? impact.cor * ground_restitution_scale(p, -vn_eff) : impact.cor;
    float tangential_cor = ground ? p.bounce_tangential_cor : 0.0f;
    float e = clamp(cor, 0.0f, 1.0f);
    float mu = max(impact.mu, 0.0f);
    float r = p.radius_m;
    float alpha = p.inertia_factor;

    float3 v_n_vec = n * vn_eff;
    float3 v_t_in = vel - v_n_vec;
    float3 v_n_out = n * (-e * vn_eff);

    float3 r_contact = n * (-r);
    float3 surf_spin = cross(omega, r_contact);
    float3 v_slip = v_t_in + (surf_spin - n * dot(surf_spin, n));
    float slip_norm = length(v_slip);

    float3 v_t_out = v_t_in;
    float3 w_out = omega;
    if (slip_norm > EPS) {
        float roll_gain = alpha / (1.0f + alpha);
        float max_roll_dv = slip_norm * roll_gain * (1.0f + tangential_cor);
        float coulomb_cap = mu * (1.0f + e) * (-vn_eff);
        float dv_mag = min(max_roll_dv, coulomb_cap);
        float3 dv_t = (v_slip / slip_norm) * (-dv_mag);
        float denom = alpha * r;
        float3 d_omega = (denom > EPS) ? (cross(n, dv_t) / (-denom)) : float3(0.0f);
        v_t_out = v_t_in + dv_t;
        w_out = omega + d_omega;
    }

    float3 w_n = n * dot(w_out, n);
    w_out -= w_n * 0.15f;

    vel = v_n_out + v_t_out;
    omega = w_out;

    float post_ke = ball_ke(p, vel, omega);
    if (post_ke > pre_ke && post_ke > EPS) {
        float sc = sqrt(pre_ke / post_ke);
        vel *= sc;
        omega *= sc;
    }
    float final_ke = ball_ke(p, vel, omega);
    if (final_ke > pre_ke * 1.0001f + 1.0e-5f) {
        passivity_violations += 1u;
    }
}

kernel void agon_batch_step(
    constant GpuSportParams& params [[buffer(0)]],
    device GpuWorldState* worlds [[buffer(1)]],
    uint gid [[thread_position_in_grid]]
) {
    if (gid >= params.world_count) return;

    GpuWorldState w = worlds[gid];
    float3 pos = float3(w.px, w.py, w.pz);
    float3 vel = float3(w.vx, w.vy, w.vz);
    float3 omega = float3(w.wx, w.wy, w.wz);
    float3 ori = float3(w.ox, w.oy, w.oz);
    uint tick = w.tick;
    uint seed_lo = w.rng_seed_lo;
    uint seed_hi = w.rng_seed_hi;
    uint flags = w.flags;
    float shot_ox = w.shot_ox;
    float shot_oz = w.shot_oz;
    uint bounce_count = w.bounce_count;
    uint in_bounds_bounces = w.in_bounds_bounces;
    uint net_crossings = w.net_crossings;
    uint passivity_violations = w.passivity_violations;
    uint last_col = w.last_collision_kind;

    bool is_prolate = (params.aero_model == 3u || params.aero_model == 4u);
    uint steps = params.steps_per_dispatch;

    for (uint step_i = 0u; step_i < steps; ++step_i) {
        float3 p0 = pos;

        // 1. 4th-order Runge-Kutta ball aerodynamics & spin integration
        BallDeriv k1 = eval_ball_deriv(params, vel, omega, ori, tick, seed_lo);

        float3 v2 = vel + k1.dvel * params.half_dt;
        float3 w2 = omega + k1.domega * params.half_dt;
        float3 o2 = is_prolate ? safe_norm(ori + k1.dori * params.half_dt) : ori;
        BallDeriv k2 = eval_ball_deriv(params, v2, w2, o2, tick, seed_lo);

        float3 v3 = vel + k2.dvel * params.half_dt;
        float3 w3 = omega + k2.domega * params.half_dt;
        float3 o3 = is_prolate ? safe_norm(ori + k2.dori * params.half_dt) : ori;
        BallDeriv k3 = eval_ball_deriv(params, v3, w3, o3, tick, seed_lo);

        float3 v4 = vel + k3.dvel * params.dt;
        float3 w4 = omega + k3.domega * params.dt;
        float3 o4 = is_prolate ? safe_norm(ori + k3.dori * params.dt) : ori;
        BallDeriv k4 = eval_ball_deriv(params, v4, w4, o4, tick, seed_lo);

        float3 dp = (k1.dpos + (k2.dpos + k3.dpos) * 2.0f + k4.dpos) * params.sixth_dt;
        float3 dv = (k1.dvel + (k2.dvel + k3.dvel) * 2.0f + k4.dvel) * params.sixth_dt;
        float3 dw = (k1.domega + (k2.domega + k3.domega) * 2.0f + k4.domega) * params.sixth_dt;

        vel += dv;
        omega += dw;
        if (is_prolate) {
            float3 d_ori = (k1.dori + (k2.dori + k3.dori) * 2.0f + k4.dori) * params.sixth_dt;
            float3 next_o = ori + d_ori;
            float n_o = length(next_o);
            if (n_o > EPS) ori = next_o / n_o;
        }

        // 2. Swept CCD / TOI resolution (up to 4 sub-impacts per tick)
        float3 cur_pos = p0;
        float3 rem_dp = dp;
        for (uint sub = 0u; sub < MAX_SUB_IMPACTS; ++sub) {
            float3 seg_end = cur_pos + rem_dp;
            ImpactHit impact = find_earliest_impact(params, cur_pos, seg_end, vel);
            if (!impact.hit) {
                pos = seg_end;
                break;
            }
            float3 contact_pos = impact.pos + impact.normal * SEP;
            apply_passive_bounce(params, impact, tick, seed_lo, seed_hi, ori, vel, omega, passivity_violations);

            last_col = impact.kind;
            if (impact.kind == COL_GROUND) {
                bounce_count += 1u;
                bool in_b = (fabs(contact_pos.x) <= params.half_length_x) && (fabs(contact_pos.z) <= params.half_width_z);
                if (in_b) {
                    in_bounds_bounces += 1u;
                    flags |= FLAG_LAST_BOUNCE_IN_BOUNDS;
                } else {
                    flags &= ~FLAG_LAST_BOUNCE_IN_BOUNDS;
                }
            } else if (impact.kind == COL_NET_MESH || impact.kind == COL_NET_CORD || impact.kind == COL_NET_POST) {
                flags |= FLAG_HIT_NET;
            } else if (impact.kind == COL_BACKBOARD || impact.kind == COL_RIM) {
                flags |= FLAG_HIT_RIM_OR_BOARD;
            } else if (impact.kind == COL_GOAL_POST || impact.kind == COL_CROSSBAR) {
                flags |= FLAG_HIT_GOAL_POST;
            }

            float rem_frac = max(1.0f - impact.toi, 0.0f);
            cur_pos = contact_pos;
            if (rem_frac <= EPS) {
                pos = cur_pos;
                break;
            }
            rem_dp = vel * (params.dt * rem_frac);
        }

        if (pos.y < params.radius_m) {
            pos.y = params.radius_m;
            if (vel.y < 0.0f) vel.y = 0.0f;
        }

        // 3. Net crossing sensor
        if (params.net_present != 0u) {
            if ((p0.x < 0.0f && pos.x >= 0.0f) || (p0.x > 0.0f && pos.x <= 0.0f)) {
                net_crossings += 1u;
            }
        }

        // 4. Scoring sensors (Basketball hoop & Soccer goal)
        if (params.hoop_present != 0u) {
            if (p0.y >= params.rim_y && pos.y < params.rim_y) {
                float denom = p0.y - pos.y;
                float t_c = (denom > 0.0f) ? clamp((p0.y - params.rim_y) / denom, 0.0f, 1.0f) : 0.0f;
                float3 cross_p = mix(p0, pos, t_c);
                float inner_r = params.rim_radius - params.tube_radius;
                for (int side = -1; side <= 1; side += 2) {
                    float hx = float(side) * params.hoop_x;
                    float dx_h = cross_p.x - hx;
                    float dz_h = cross_p.z;
                    if (dx_h * dx_h + dz_h * dz_h < inner_r * inner_r) {
                        flags &= ~(FLAG_SCORED_POS_X | FLAG_SCORED_NEG_X | FLAG_SHOT_POINTS_MASK);
                        flags |= (side > 0) ? FLAG_SCORED_POS_X : FLAG_SCORED_NEG_X;
                        float sx = shot_ox - hx;
                        float sz = shot_oz;
                        bool is_3pt = (sx * sx + sz * sz >= params.three_pt_radius * params.three_pt_radius) ||
                                      (fabs(sz) >= params.three_pt_corner_z);
                        uint pts = is_3pt ? 3u : 2u;
                        flags |= (pts << FLAG_SHOT_POINTS_SHIFT);
                        break;
                    }
                }
            }
        }
        if (params.goal_present != 0u && params.sport_id == 2u) {
            float thresh_x = params.goal_line_x + params.radius_m;
            if (fabs(pos.z) < params.goal_half_width_z - params.radius_m &&
                pos.y < params.goal_crossbar_y - params.radius_m) {
                if (p0.x <= thresh_x && pos.x > thresh_x) {
                    flags &= ~(FLAG_SCORED_POS_X | FLAG_SCORED_NEG_X | FLAG_SHOT_POINTS_MASK);
                    flags |= FLAG_SCORED_POS_X | (1u << FLAG_SHOT_POINTS_SHIFT);
                } else if (p0.x >= -thresh_x && pos.x < -thresh_x) {
                    flags &= ~(FLAG_SCORED_POS_X | FLAG_SCORED_NEG_X | FLAG_SHOT_POINTS_MASK);
                    flags |= FLAG_SCORED_NEG_X | (1u << FLAG_SHOT_POINTS_SHIFT);
                }
            }
        }

        // 5. Safety containment clamp
        if (pos.x > params.containment_x) {
            pos.x = params.containment_x;
            if (vel.x > 0.0f) vel.x = -vel.x * 0.5f;
        } else if (pos.x < -params.containment_x) {
            pos.x = -params.containment_x;
            if (vel.x < 0.0f) vel.x = -vel.x * 0.5f;
        }
        if (pos.z > params.containment_z) {
            pos.z = params.containment_z;
            if (vel.z > 0.0f) vel.z = -vel.z * 0.5f;
        } else if (pos.z < -params.containment_z) {
            pos.z = -params.containment_z;
            if (vel.z < 0.0f) vel.z = -vel.z * 0.5f;
        }
        if (pos.y > params.containment_y) {
            pos.y = params.containment_y;
            if (vel.y > 0.0f) vel.y = 0.0f;
        } else if (pos.y < params.radius_m) {
            pos.y = params.radius_m;
        }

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
