//! Exact CPU FP32 reference implementation mirroring the GPU compute shaders (`agon_batch.metal`,
//! `agon_batch.comp`, `agon_batch.cu`, `agon_batch.wgsl`).
//!
//! Used for:
//! 1. Differential GPU-vs-CPU-FP32 shader verification on real hardware GPUs (Apple M5 Max Metal,
//!    Vulkan, CUDA), proving shader implementation fidelity to `< 1e-4 m`.
//! 2. Headless CI validation of FP32-vs-Q32.32 trajectory error bounds and Determinism Firewall
//!    contracts when no hardware GPU adapter is attached (explicitly reporting `is_hardware_gpu() == false`).

use std::time::Instant;

use crate::types::{
    FLAG_HIT_GOAL_POST, FLAG_HIT_NET, FLAG_HIT_RIM_OR_BOARD, FLAG_LAST_BOUNCE_IN_BOUNDS,
    FLAG_SCORED_NEG_X, FLAG_SCORED_POS_X, FLAG_SHOT_POINTS_MASK, FLAG_SHOT_POINTS_SHIFT,
    GpuDispatchTiming, GpuSportParams, GpuWorldState,
};

const EPS: f32 = 1.0e-6;
const SEP: f32 = 1.0e-6;
const TAU: f32 = core::f32::consts::TAU;
const MAX_SUB_IMPACTS: usize = 4;

const COL_GROUND: u32 = 1;
const COL_NET_MESH: u32 = 2;
const COL_NET_CORD: u32 = 3;
const COL_NET_POST: u32 = 4;
const COL_BACKBOARD: u32 = 5;
const COL_RIM: u32 = 6;
const COL_GOAL_POST: u32 = 7;
const COL_CROSSBAR: u32 = 8;
const COL_WALL_GLASS: u32 = 9;
const COL_WALL_MESH: u32 = 10;

#[derive(Copy, Clone, Default)]
struct V3 {
    x: f32,
    y: f32,
    z: f32,
}

impl V3 {
    #[inline(always)]
    const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    #[inline(always)]
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
    #[inline(always)]
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
    #[inline(always)]
    fn mul(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }
    #[inline(always)]
    fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    #[inline(always)]
    fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
    #[inline(always)]
    fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    #[inline(always)]
    fn lerp(self, o: Self, t: f32) -> Self {
        Self::new(
            self.x + (o.x - self.x) * t,
            self.y + (o.y - self.y) * t,
            self.z + (o.z - self.z) * t,
        )
    }
    #[inline(always)]
    fn safe_norm(self) -> Self {
        let n = self.len();
        if n > 1.0e-12 {
            self.mul(1.0 / n)
        } else {
            Self::default()
        }
    }
}

#[derive(Copy, Clone)]
struct BallDeriv {
    dpos: V3,
    dvel: V3,
    domega: V3,
    dori: V3,
}

#[derive(Copy, Clone)]
struct ImpactHit {
    toi: f32,
    kind: u32,
    normal: V3,
    cor: f32,
    mu: f32,
    pos: V3,
}

#[inline(always)]
fn ball_ke(p: &GpuSportParams, vel: V3, omega: V3) -> f32 {
    let r = p.radius_m;
    0.5 * p.mass_kg * (vel.dot(vel) + p.inertia_factor * r * r * omega.dot(omega))
}

#[inline]
fn eval_ball_deriv(
    p: &GpuSportParams,
    vel: V3,
    omega: V3,
    ori: V3,
    tick: u32,
    seed_lo: u32,
) -> BallDeriv {
    let v_norm = vel.len();
    let mut accel = V3::new(0.0, -p.gravity, 0.0);
    let mut dori = V3::default();

    if v_norm > EPS {
        let w_norm = omega.len();
        let drag_scalar = if p.aero_model == 0 || p.aero_model == 1 {
            p.drag_k_base * v_norm
        } else if p.aero_model == 2 {
            let re = v_norm * p.re_factor;
            let t = ((re - 130_000.0) * 1.0e-5).clamp(0.0, 1.0);
            let sm = t * t * (3.0 - 2.0 * t);
            let cd = p.cd_base + (p.cd_broadside - p.cd_base) * sm;
            p.half_rho_area_inv_mass * cd * v_norm
        } else if p.aero_model == 3 {
            let cos_a = (ori.dot(vel).abs() / v_norm).min(1.0);
            let cos2 = cos_a * cos_a;
            (p.drag_k_base * cos2 + p.drag_k_broadside * (1.0 - cos2)) * v_norm
        } else if p.aero_model == 4 {
            let v_hat = vel.mul(1.0 / v_norm);
            let align = ori.dot(v_hat).clamp(-1.0, 1.0);
            let misalign = (1.0 - align).clamp(0.0, 1.0);
            let drag_k = p.drag_k_base + (p.drag_k_broadside - p.drag_k_base) * misalign;
            drag_k * v_norm
        } else if p.aero_model == 5 {
            let s_t = if w_norm > EPS {
                ((p.radius_m * w_norm / v_norm) * 2.5).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let cd = p.cd_base + (p.cd_broadside - p.cd_base) * s_t;
            p.half_rho_area_inv_mass * cd * v_norm
        } else {
            // AeroModel::GolfDimple (6)
            let re = v_norm * p.re_factor;
            let t = ((re - 45_000.0) * 2.0e-5).clamp(0.0, 1.0);
            let sm = t * t * (3.0 - 2.0 * t);
            let cd_re = p.cd_base + (p.cd_broadside - p.cd_base) * sm;
            let cd = if w_norm > EPS {
                cd_re + 0.18 * (p.radius_m * w_norm / v_norm).min(0.5)
            } else {
                cd_re
            };
            p.half_rho_area_inv_mass * cd * v_norm
        };
        accel = accel.sub(vel.mul(drag_scalar));

        if w_norm > EPS && p.aero_model != 4 {
            let floor = if p.aero_model == 6 { 0.18 } else { p.magnus_spin_floor };
            let denom = p.radius_m * w_norm + floor * v_norm;
            let lift = omega.cross(vel);
            let upward_share = (lift.y / (w_norm * v_norm)).clamp(0.0, 1.0);
            let lift_scale = 1.0 - (1.0 - p.backspin_cl_scale) * upward_share;
            accel = accel.add(lift.mul(p.magnus_k_r * (v_norm / denom) * lift_scale));
            if p.aero_model == 5 {
                let v_hat = vel.mul(1.0 / v_norm);
                let o_dot_v = ori.dot(v_hat);
                let o_perp = ori.sub(v_hat.mul(o_dot_v));
                let spin_gate = w_norm / (w_norm + 60.0);
                let ssw_amp = p.half_rho_area_inv_mass * 0.085 * v_norm * v_norm * (2.0 * o_dot_v * spin_gate);
                accel = accel.add(o_perp.mul(ssw_amp));
            }
        }

        if (p.sport_id == 2 || p.sport_id == 7) && w_norm < 12.0 && v_norm > 8.0 {
            let v_hat = vel.mul(1.0 / v_norm);
            let phase_seed = ((seed_lo ^ 0x7f4a_7c15) as f32) * 2.328_306_4e-10;
            let t_sec = (tick as f32) * p.dt;
            let angle = TAU * (p.knuckle_freq_k * v_norm) * t_sec + phase_seed;
            let lat = V3::new(-v_hat.z, 0.0, v_hat.x).safe_norm();
            let up = v_hat.cross(lat).safe_norm();
            let amp = p.half_rho_area_inv_mass * v_norm * v_norm * 0.18;
            accel = accel
                .add(lat.mul(angle.sin() * amp))
                .add(up.mul((angle * 1.37 + 1.0).cos() * amp * 0.5));
        }

        if p.aero_model == 3 {
            let v_hat = vel.mul(1.0 / v_norm);
            let axial = omega.dot(ori).abs();
            let stab = (axial / (axial + 25.0)).clamp(0.0, 1.0);
            dori = v_hat
                .sub(ori)
                .mul(3.2 * stab)
                .add(ori.cross(v_hat).mul(1.4 * (1.0 - 0.5 * stab)));
        } else if p.aero_model == 4 {
            let v_hat = vel.mul(1.0 / v_norm);
            let align = ori.dot(v_hat).clamp(-1.0, 1.0);
            dori = v_hat.sub(ori).mul(32.0);
            if align < -0.95 {
                let perp = V3::new(v_hat.z, 0.0, -v_hat.x);
                let kick_dir = if perp.len() > EPS {
                    perp.safe_norm()
                } else {
                    V3::new(1.0, 0.0, 0.0)
                };
                dori = dori.add(kick_dir.mul(12.0));
            }
        }
    }

    BallDeriv {
        dpos: vel,
        dvel: accel,
        domega: omega.mul(-p.spin_decay_rate),
        dori,
    }
}

#[inline]
fn consider(best: &mut Option<ImpactHit>, cand: Option<ImpactHit>) {
    if let Some(c) = cand {
        if best.is_none_or(|b| c.toi < b.toi) {
            *best = Some(c);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn swept_vcyl(
    p0: V3,
    p1: V3,
    vel: V3,
    cx: f32,
    cz: f32,
    r_sum: f32,
    y_min: f32,
    y_max: f32,
) -> Option<(f32, f32, f32)> {
    let ox = p0.x - cx;
    let oz = p0.z - cz;
    let dx = p1.x - p0.x;
    let dz = p1.z - p0.z;
    let a = dx * dx + dz * dz;
    let c = ox * ox + oz * oz - r_sum * r_sum;
    if c <= 0.0 {
        if ox * vel.x + oz * vel.z < 0.0 && p0.y >= y_min && p0.y <= y_max {
            let n = V3::new(ox, 0.0, oz).safe_norm();
            return Some((0.0, n.x, n.z));
        }
        return None;
    }
    if a <= 1.0e-12 {
        return None;
    }
    let bh = ox * dx + oz * dz;
    if bh >= 0.0 {
        return None;
    }
    let disc = bh * bh - a * c;
    if disc < 0.0 {
        return None;
    }
    let toi = (-bh - disc.sqrt()) / a;
    if !(0.0..=1.0).contains(&toi) {
        return None;
    }
    let hit = p0.lerp(p1, toi);
    if hit.y < y_min || hit.y > y_max {
        return None;
    }
    let n = V3::new(hit.x - cx, 0.0, hit.z - cz).safe_norm();
    Some((toi, n.x, n.z))
}

#[allow(clippy::too_many_arguments)]
fn swept_hcyl(
    p0: V3,
    p1: V3,
    vel: V3,
    cx: f32,
    cy: f32,
    r_sum: f32,
    z_min: f32,
    z_max: f32,
) -> Option<(f32, f32, f32)> {
    let ox = p0.x - cx;
    let oy = p0.y - cy;
    let dx = p1.x - p0.x;
    let dy = p1.y - p0.y;
    let a = dx * dx + dy * dy;
    let c = ox * ox + oy * oy - r_sum * r_sum;
    if c <= 0.0 {
        if ox * vel.x + oy * vel.y < 0.0 && p0.z >= z_min && p0.z <= z_max {
            let n = V3::new(ox, oy, 0.0).safe_norm();
            return Some((0.0, n.x, n.y));
        }
        return None;
    }
    if a <= 1.0e-12 {
        return None;
    }
    let bh = ox * dx + oy * dy;
    if bh >= 0.0 {
        return None;
    }
    let disc = bh * bh - a * c;
    if disc < 0.0 {
        return None;
    }
    let toi = (-bh - disc.sqrt()) / a;
    if !(0.0..=1.0).contains(&toi) {
        return None;
    }
    let hit = p0.lerp(p1, toi);
    if hit.z < z_min || hit.z > z_max {
        return None;
    }
    let n = V3::new(hit.x - cx, hit.y - cy, 0.0).safe_norm();
    Some((toi, n.x, n.y))
}

fn rim_sdf(pos: V3, hx: f32, rim_y: f32, rim_r: f32, r_sum: f32) -> (f32, V3) {
    let dx = pos.x - hx;
    let dy = pos.y - rim_y;
    let dz = pos.z;
    let rho = (dx * dx + dz * dz).sqrt();
    let rad = rho - rim_r;
    let dist = (rad * rad + dy * dy).sqrt();
    let n = if rho > EPS && dist > EPS {
        let cx = hx + rim_r * (dx / rho);
        let cz = rim_r * (dz / rho);
        V3::new(pos.x - cx, dy, pos.z - cz).mul(1.0 / dist)
    } else {
        V3::new(0.0, 1.0, 0.0)
    };
    (dist - r_sum, n)
}

fn ground_restitution_scale(p: &GpuSportParams, speed: f32) -> f32 {
    if p.bounce_high_speed == 0.0 {
        return 1.0;
    }
    let (low, high, from, to) = if speed <= p.bounce_mid_speed {
        (p.bounce_reference_speed, p.bounce_mid_speed, 1.0, p.bounce_mid_cor_ratio)
    } else {
        (p.bounce_mid_speed, p.bounce_high_speed, p.bounce_mid_cor_ratio, p.bounce_high_cor_ratio)
    };
    from + (to - from) * ((speed - low) / (high - low)).clamp(0.0, 1.0)
}

fn find_earliest_impact(p: &GpuSportParams, p0: V3, p1: V3, vel: V3) -> Option<ImpactHit> {
    let mut best: Option<ImpactHit> = None;
    let r = p.radius_m;

    // Ground
    if p0.y >= r && p1.y < r {
        let denom = p0.y - p1.y;
        let toi = if denom > 0.0 {
            ((p0.y - r) / denom).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let hp = p0.lerp(p1, toi);
        consider(
            &mut best,
            Some(ImpactHit {
                toi,
                kind: COL_GROUND,
                normal: V3::new(0.0, 1.0, 0.0),
                cor: p.surface_cor,
                mu: p.surface_mu,
                pos: V3::new(hp.x, r, hp.z),
            }),
        );
    } else if p0.y <= r + EPS && vel.y < -0.02 {
        consider(
            &mut best,
            Some(ImpactHit {
                toi: 0.0,
                kind: COL_GROUND,
                normal: V3::new(0.0, 1.0, 0.0),
                cor: p.surface_cor,
                mu: p.surface_mu,
                pos: V3::new(p0.x, r, p0.z),
            }),
        );
    }

    // Net
    if p.net_present != 0 {
        let r_sum = r + p.net_post_radius;
        if !((p0.x > r_sum && p1.x > r_sum) || (p0.x < -r_sum && p1.x < -r_sum)) {
            for s in [-1.0_f32, 1.0] {
                if let Some((toi, nx, nz)) = swept_vcyl(
                    p0,
                    p1,
                    vel,
                    0.0,
                    s * p.net_post_half_span,
                    r_sum,
                    0.0,
                    p.net_post_height + r,
                ) {
                    consider(
                        &mut best,
                        Some(ImpactHit {
                            toi,
                            kind: COL_NET_POST,
                            normal: V3::new(nx, 0.0, nz),
                            cor: p.net_cor_post,
                            mu: 0.35,
                            pos: p0.lerp(p1, toi),
                        }),
                    );
                }
            }
        }
        let dx = p1.x - p0.x;
        let maybe_plane = if p0.x >= r && p1.x < r && dx < 0.0 {
            Some((((p0.x - r) / (-dx)).clamp(0.0, 1.0), 1.0_f32))
        } else if p0.x <= -r && p1.x > -r && dx > 0.0 {
            Some((((-r - p0.x) / dx).clamp(0.0, 1.0), -1.0_f32))
        } else if p0.x.abs() < r
            && ((p0.x >= 0.0 && vel.x < 0.0) || (p0.x <= 0.0 && vel.x > 0.0))
        {
            Some((0.0, if p0.x >= 0.0 { 1.0 } else { -1.0 }))
        } else {
            None
        };
        if let Some((toi, nx)) = maybe_plane {
            let hp = p0.lerp(p1, toi);
            if hp.z.abs() <= p.net_post_half_span {
                let ratio = (hp.z.abs() / p.net_post_half_span.max(EPS)).min(1.0);
                let h_net = p.net_center_height
                    + (p.net_post_height - p.net_center_height) * ratio * ratio;
                if hp.y - r <= h_net && hp.y + r >= p.net_bottom_height {
                    let cord_band = (p.net_center_height * 0.08).min(0.055);
                    let cand = if hp.y >= h_net - cord_band {
                        ImpactHit {
                            toi,
                            kind: COL_NET_CORD,
                            normal: V3::new(nx * 0.82, 0.57, 0.0).safe_norm(),
                            cor: p.net_cor_cord,
                            mu: 0.35,
                            pos: V3::new(nx * r, hp.y, hp.z),
                        }
                    } else {
                        ImpactHit {
                            toi,
                            kind: COL_NET_MESH,
                            normal: V3::new(nx, 0.0, 0.0),
                            cor: p.net_cor_mesh,
                            mu: 0.45,
                            pos: V3::new(nx * r, hp.y, hp.z),
                        }
                    };
                    consider(&mut best, Some(cand));
                }
            }
        }
    }

    // Walled enclosure (FIP Padel tempered glass + welded wire mesh)
    if p.enclosure_present != 0 {
        let back_x = p.half_length_x;
        let side_z = p.half_width_z;
        let back_glass_h = 3.0_f32;
        let back_wall_h = 4.0_f32;
        let side_glass_start_x = (back_x - 4.0).max(0.0);
        let side_glass_step_x = (back_x - 2.0).max(0.0);
        for sf in [-1.0_f32, 1.0] {
            let wx = sf * back_x;
            let d0 = sf * (wx - p0.x);
            let d1 = sf * (wx - p1.x);
            let maybe_toi = if d0 >= r && d1 < r && (d0 - d1) > 0.0 {
                Some(((d0 - r) / (d0 - d1)).clamp(0.0, 1.0))
            } else if d0 <= r + EPS && d0 > -r && (vel.x * sf) > 0.0 {
                Some(0.0)
            } else {
                None
            };
            if let Some(toi) = maybe_toi {
                let hp = p0.lerp(p1, toi);
                if hp.z.abs() <= side_z + r && hp.y <= back_wall_h + r {
                    let is_glass = hp.y <= back_glass_h;
                    consider(
                        &mut best,
                        Some(ImpactHit {
                            toi,
                            kind: if is_glass { COL_WALL_GLASS } else { COL_WALL_MESH },
                            normal: V3::new(-sf, 0.0, 0.0),
                            cor: if is_glass { p.wall_cor_glass } else { p.wall_cor_mesh },
                            mu: if is_glass { p.wall_mu_glass } else { p.wall_mu_mesh },
                            pos: V3::new(sf * (back_x - r), hp.y, hp.z),
                        }),
                    );
                }
            }
        }
        for sf in [-1.0_f32, 1.0] {
            let wz = sf * side_z;
            let d0 = sf * (wz - p0.z);
            let d1 = sf * (wz - p1.z);
            let maybe_toi = if d0 >= r && d1 < r && (d0 - d1) > 0.0 {
                Some(((d0 - r) / (d0 - d1)).clamp(0.0, 1.0))
            } else if d0 <= r + EPS && d0 > -r && (vel.z * sf) > 0.0 {
                Some(0.0)
            } else {
                None
            };
            if let Some(toi) = maybe_toi {
                let hp = p0.lerp(p1, toi);
                let ax = hp.x.abs();
                let total_h = if ax >= side_glass_step_x { back_wall_h } else { back_glass_h };
                if ax <= back_x + r && hp.y <= total_h + r {
                    let glass_h = if ax >= side_glass_step_x {
                        3.0
                    } else if ax >= side_glass_start_x {
                        2.0
                    } else {
                        0.0
                    };
                    let is_glass = hp.y <= glass_h;
                    consider(
                        &mut best,
                        Some(ImpactHit {
                            toi,
                            kind: if is_glass { COL_WALL_GLASS } else { COL_WALL_MESH },
                            normal: V3::new(0.0, 0.0, -sf),
                            cor: if is_glass { p.wall_cor_glass } else { p.wall_cor_mesh },
                            mu: if is_glass { p.wall_mu_glass } else { p.wall_mu_mesh },
                            pos: V3::new(hp.x, hp.y, sf * (side_z - r)),
                        }),
                    );
                }
            }
        }
    }

    // Hoop
    if p.hoop_present != 0 {
        let eff_r = r + 0.015;
        for sf in [-1.0_f32, 1.0] {
            let bx = sf * p.backboard_x;
            let d0 = sf * (bx - p0.x);
            let d1 = sf * (bx - p1.x);
            let maybe = if d0 >= eff_r && d1 < eff_r && (d0 - d1) > 0.0 {
                Some((((d0 - eff_r) / (d0 - d1)).clamp(0.0, 1.0), -sf))
            } else if d0 <= -eff_r && d1 > -eff_r && (d1 - d0) > 0.0 {
                Some((((-eff_r - d0) / (d1 - d0)).clamp(0.0, 1.0), sf))
            } else if d0.abs() < eff_r && (vel.x * sf > 0.0 && d0 > 0.0) {
                Some((0.0, -sf))
            } else {
                None
            };
            if let Some((toi, nx)) = maybe {
                let hp = p0.lerp(p1, toi);
                if hp.y >= p.backboard_min_y - r
                    && hp.y <= p.backboard_max_y + r
                    && hp.z.abs() <= p.backboard_half_w + r
                {
                    consider(
                        &mut best,
                        Some(ImpactHit {
                            toi,
                            kind: COL_BACKBOARD,
                            normal: V3::new(nx, 0.0, 0.0),
                            cor: p.cor_backboard,
                            mu: 0.32,
                            pos: hp,
                        }),
                    );
                }
            }
        }
        let r_sum = r + p.tube_radius;
        let max_reach = p.rim_radius + r_sum;
        let min_y = p0.y.min(p1.y);
        let max_y = p0.y.max(p1.y);
        let min_z = p0.z.min(p1.z);
        let max_z = p0.z.max(p1.z);
        if !(max_y < p.rim_y - r_sum
            || min_y > p.rim_y + r_sum
            || max_z < -max_reach
            || min_z > max_reach)
        {
            let min_x = p0.x.min(p1.x);
            let max_x = p0.x.max(p1.x);
            for sf in [-1.0_f32, 1.0] {
                let hx = sf * p.hoop_x;
                if max_x < hx - max_reach || min_x > hx + max_reach {
                    continue;
                }
                let (sdf0, n0) = rim_sdf(p0, hx, p.rim_y, p.rim_radius, r_sum);
                if sdf0 <= 0.0 {
                    if n0.dot(vel) < 0.0 {
                        consider(
                            &mut best,
                            Some(ImpactHit {
                                toi: 0.0,
                                kind: COL_RIM,
                                normal: n0,
                                cor: p.cor_rim,
                                mu: p.mu_rim,
                                pos: p0,
                            }),
                        );
                    }
                    continue;
                }
                let mut prev_t = 0.0_f32;
                for i in 1..=12 {
                    let cur_t = (i as f32) / 12.0;
                    if rim_sdf(p0.lerp(p1, cur_t), hx, p.rim_y, p.rim_radius, r_sum).0 <= 0.0 {
                        let mut lo = prev_t;
                        let mut hi = cur_t;
                        for _ in 0..16 {
                            let mid = 0.5 * (lo + hi);
                            if rim_sdf(p0.lerp(p1, mid), hx, p.rim_y, p.rim_radius, r_sum).0 > 0.0 {
                                lo = mid;
                            } else {
                                hi = mid;
                            }
                        }
                        let hp = p0.lerp(p1, hi);
                        let (_, normal) = rim_sdf(hp, hx, p.rim_y, p.rim_radius, r_sum);
                        consider(
                            &mut best,
                            Some(ImpactHit {
                                toi: hi,
                                kind: COL_RIM,
                                normal,
                                cor: p.cor_rim,
                                mu: p.mu_rim,
                                pos: hp,
                            }),
                        );
                        break;
                    }
                    prev_t = cur_t;
                }
            }
        }
    }

    // Goal
    if p.goal_present != 0 {
        let r_sum = r + p.goal_post_radius;
        let min_ax = p0.x.abs().min(p1.x.abs());
        let max_ax = p0.x.abs().max(p1.x.abs());
        if !(max_ax < p.goal_line_x - r_sum || min_ax > p.goal_line_x + r_sum) {
            let y_min = if p.goal_upright_above != 0 {
                p.goal_crossbar_y
            } else {
                0.0
            };
            let y_max = if p.goal_upright_above != 0 {
                p.goal_upright_top_y + r
            } else {
                p.goal_crossbar_y + r
            };
            for xs in [-1.0_f32, 1.0] {
                let gx = xs * p.goal_line_x;
                for zs in [-1.0_f32, 1.0] {
                    if let Some((toi, nx, nz)) = swept_vcyl(
                        p0,
                        p1,
                        vel,
                        gx,
                        zs * p.goal_half_width_z,
                        r_sum,
                        y_min,
                        y_max,
                    ) {
                        consider(
                            &mut best,
                            Some(ImpactHit {
                                toi,
                                kind: COL_GOAL_POST,
                                normal: V3::new(nx, 0.0, nz),
                                cor: p.goal_cor_post,
                                mu: 0.35,
                                pos: p0.lerp(p1, toi),
                            }),
                        );
                    }
                }
                if let Some((toi, nx, ny)) = swept_hcyl(
                    p0,
                    p1,
                    vel,
                    gx,
                    p.goal_crossbar_y,
                    r_sum,
                    -p.goal_half_width_z - r,
                    p.goal_half_width_z + r,
                ) {
                    consider(
                        &mut best,
                        Some(ImpactHit {
                            toi,
                            kind: COL_CROSSBAR,
                            normal: V3::new(nx, ny, 0.0),
                            cor: p.goal_cor_post,
                            mu: 0.35,
                            pos: p0.lerp(p1, toi),
                        }),
                    );
                }
            }
        }
    }

    best
}

/// Step a single `GpuWorldState` using the exact CPU FP32 shader reference math.
pub fn step_world_cpu_fp32(p: &GpuSportParams, w: &mut GpuWorldState) {
    let mut pos = V3::new(w.px, w.py, w.pz);
    let mut vel = V3::new(w.vx, w.vy, w.vz);
    let mut omega = V3::new(w.wx, w.wy, w.wz);
    let mut ori = V3::new(w.ox, w.oy, w.oz);
    let mut tick = w.tick;
    let seed_lo = w.rng_seed_lo;
    let seed_hi = w.rng_seed_hi;
    let mut flags = w.flags;
    let shot_ox = w.shot_ox;
    let shot_oz = w.shot_oz;
    let mut bounce_count = w.bounce_count;
    let mut in_bounds_bounces = w.in_bounds_bounces;
    let mut net_crossings = w.net_crossings;
    let mut passivity_violations = w.passivity_violations;
    let mut last_col = w.last_collision_kind;

    let is_prolate = p.aero_model == 3 || p.aero_model == 4;
    for _ in 0..p.steps_per_dispatch {
        let p0 = pos;
        let k1 = eval_ball_deriv(p, vel, omega, ori, tick, seed_lo);
        let o2 = if is_prolate {
            ori.add(k1.dori.mul(p.half_dt)).safe_norm()
        } else {
            ori
        };
        let k2 = eval_ball_deriv(
            p,
            vel.add(k1.dvel.mul(p.half_dt)),
            omega.add(k1.domega.mul(p.half_dt)),
            o2,
            tick,
            seed_lo,
        );
        let o3 = if is_prolate {
            ori.add(k2.dori.mul(p.half_dt)).safe_norm()
        } else {
            ori
        };
        let k3 = eval_ball_deriv(
            p,
            vel.add(k2.dvel.mul(p.half_dt)),
            omega.add(k2.domega.mul(p.half_dt)),
            o3,
            tick,
            seed_lo,
        );
        let o4 = if is_prolate {
            ori.add(k3.dori.mul(p.dt)).safe_norm()
        } else {
            ori
        };
        let k4 = eval_ball_deriv(
            p,
            vel.add(k3.dvel.mul(p.dt)),
            omega.add(k3.domega.mul(p.dt)),
            o4,
            tick,
            seed_lo,
        );

        let dp = k1
            .dpos
            .add(k2.dpos.add(k3.dpos).mul(2.0))
            .add(k4.dpos)
            .mul(p.sixth_dt);
        vel = vel.add(
            k1.dvel
                .add(k2.dvel.add(k3.dvel).mul(2.0))
                .add(k4.dvel)
                .mul(p.sixth_dt),
        );
        omega = omega.add(
            k1.domega
                .add(k2.domega.add(k3.domega).mul(2.0))
                .add(k4.domega)
                .mul(p.sixth_dt),
        );
        if is_prolate {
            let next_o = ori.add(
                k1.dori
                    .add(k2.dori.add(k3.dori).mul(2.0))
                    .add(k4.dori)
                    .mul(p.sixth_dt),
            );
            let n_o = next_o.len();
            if n_o > EPS {
                ori = next_o.mul(1.0 / n_o);
            }
        }

        let mut cur_pos = p0;
        let mut rem_dp = dp;
        for _ in 0..MAX_SUB_IMPACTS {
            let seg_end = cur_pos.add(rem_dp);
            let Some(imp) = find_earliest_impact(p, cur_pos, seg_end, vel) else {
                pos = seg_end;
                break;
            };
            let contact_pos = imp.pos.add(imp.normal.mul(SEP));
            let mut n = imp.normal.safe_norm();
            if n.dot(n) <= 0.0 {
                n = V3::new(0.0, 1.0, 0.0);
            }
            if vel.dot(n) < 0.0 {
                let pre_ke = ball_ke(p, vel, omega);
                if p.sport_id == 3 && imp.kind == COL_GROUND {
                    let hi_m = (seed_hi & 0x7fff_ffff) % 628;
                    let lo_m = (tick.wrapping_mul(37) ^ seed_lo) % 628;
                    let ang = (((hi_m * 400 + lo_m) % 628) as f32) * 0.01;
                    let amp = 0.28 * (1.0 - ori.y.abs());
                    let np = V3::new(n.x + ang.cos() * amp, n.y, n.z + ang.sin() * amp).safe_norm();
                    if vel.dot(np) < 0.0 {
                        n = np;
                    }
                }
                let vn_eff = vel.dot(n);
                let (cor, tangential_cor) = if imp.kind == COL_GROUND {
                    (imp.cor * ground_restitution_scale(p, -vn_eff), p.bounce_tangential_cor)
                } else {
                    (imp.cor, 0.0)
                };
                let e = cor.clamp(0.0, 1.0);
                let mu = imp.mu.max(0.0);
                let v_t_in = vel.sub(n.mul(vn_eff));
                let v_n_out = n.mul(-e * vn_eff);
                let surf_spin = omega.cross(n.mul(-p.radius_m));
                let v_slip = v_t_in.add(surf_spin.sub(n.mul(surf_spin.dot(n))));
                let slip_norm = v_slip.len();
                let (v_t_out, mut w_out) = if slip_norm > EPS {
                    let alpha = p.inertia_factor;
                    let dv_mag =
                        (slip_norm * (alpha / (1.0 + alpha)) * (1.0 + tangential_cor))
                            .min(mu * (1.0 + e) * (-vn_eff));
                    let dv_t = v_slip.mul(-dv_mag / slip_norm);
                    let denom = alpha * p.radius_m;
                    let d_w = if denom > EPS {
                        n.cross(dv_t).mul(-1.0 / denom)
                    } else {
                        V3::default()
                    };
                    (v_t_in.add(dv_t), omega.add(d_w))
                } else {
                    (v_t_in, omega)
                };
                w_out = w_out.sub(n.mul(w_out.dot(n) * 0.15));
                vel = v_n_out.add(v_t_out);
                omega = w_out;
                let post_ke = ball_ke(p, vel, omega);
                if post_ke > pre_ke && post_ke > EPS {
                    let sc = (pre_ke / post_ke).sqrt();
                    vel = vel.mul(sc);
                    omega = omega.mul(sc);
                }
                if ball_ke(p, vel, omega) > pre_ke * 1.0001 + 1.0e-5 {
                    passivity_violations = passivity_violations.saturating_add(1);
                }
            }

            last_col = imp.kind;
            if imp.kind == COL_GROUND {
                bounce_count = bounce_count.saturating_add(1);
                if contact_pos.x.abs() <= p.half_length_x && contact_pos.z.abs() <= p.half_width_z {
                    in_bounds_bounces = in_bounds_bounces.saturating_add(1);
                    flags |= FLAG_LAST_BOUNCE_IN_BOUNDS;
                } else {
                    flags &= !FLAG_LAST_BOUNCE_IN_BOUNDS;
                }
            } else if matches!(imp.kind, COL_NET_MESH | COL_NET_CORD | COL_NET_POST) {
                flags |= FLAG_HIT_NET;
            } else if matches!(imp.kind, COL_BACKBOARD | COL_RIM) {
                flags |= FLAG_HIT_RIM_OR_BOARD;
            } else if matches!(imp.kind, COL_GOAL_POST | COL_CROSSBAR) {
                flags |= FLAG_HIT_GOAL_POST;
            }

            let rem_frac = (1.0 - imp.toi).max(0.0);
            cur_pos = contact_pos;
            if rem_frac <= EPS {
                pos = cur_pos;
                break;
            }
            rem_dp = vel.mul(p.dt * rem_frac);
        }

        if pos.y < p.radius_m {
            pos.y = p.radius_m;
            if vel.y < 0.0 {
                vel.y = 0.0;
            }
        }

        if p.net_present != 0 && ((p0.x < 0.0 && pos.x >= 0.0) || (p0.x > 0.0 && pos.x <= 0.0)) {
            net_crossings = net_crossings.saturating_add(1);
        }

        if p.hoop_present != 0 && p0.y >= p.rim_y && pos.y < p.rim_y {
            let denom = p0.y - pos.y;
            let t_c = if denom > 0.0 {
                ((p0.y - p.rim_y) / denom).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let cp = p0.lerp(pos, t_c);
            let inner_r = p.rim_radius - p.tube_radius;
            for side in [-1_i32, 1] {
                let hx = (side as f32) * p.hoop_x;
                let dxh = cp.x - hx;
                if dxh * dxh + cp.z * cp.z < inner_r * inner_r {
                    flags &= !(FLAG_SCORED_POS_X | FLAG_SCORED_NEG_X | FLAG_SHOT_POINTS_MASK);
                    flags |= if side > 0 {
                        FLAG_SCORED_POS_X
                    } else {
                        FLAG_SCORED_NEG_X
                    };
                    let sx = shot_ox - hx;
                    let is_3pt = (sx * sx + shot_oz * shot_oz
                        >= p.three_pt_radius * p.three_pt_radius)
                        || (shot_oz.abs() >= p.three_pt_corner_z);
                    let pts = if is_3pt { 3u32 } else { 2u32 };
                    flags |= pts << FLAG_SHOT_POINTS_SHIFT;
                    break;
                }
            }
        }
        if p.goal_present != 0 && p.sport_id == 2 {
            let tx = p.goal_line_x + p.radius_m;
            if pos.z.abs() < p.goal_half_width_z - p.radius_m
                && pos.y < p.goal_crossbar_y - p.radius_m
            {
                if p0.x <= tx && pos.x > tx {
                    flags = (flags
                        & !(FLAG_SCORED_POS_X | FLAG_SCORED_NEG_X | FLAG_SHOT_POINTS_MASK))
                        | FLAG_SCORED_POS_X
                        | (1u32 << FLAG_SHOT_POINTS_SHIFT);
                } else if p0.x >= -tx && pos.x < -tx {
                    flags = (flags
                        & !(FLAG_SCORED_POS_X | FLAG_SCORED_NEG_X | FLAG_SHOT_POINTS_MASK))
                        | FLAG_SCORED_NEG_X
                        | (1u32 << FLAG_SHOT_POINTS_SHIFT);
                }
            }
        }

        if pos.x > p.containment_x {
            pos.x = p.containment_x;
            if vel.x > 0.0 {
                vel.x *= -0.5;
            }
        } else if pos.x < -p.containment_x {
            pos.x = -p.containment_x;
            if vel.x < 0.0 {
                vel.x *= -0.5;
            }
        }
        if pos.z > p.containment_z {
            pos.z = p.containment_z;
            if vel.z > 0.0 {
                vel.z *= -0.5;
            }
        } else if pos.z < -p.containment_z {
            pos.z = -p.containment_z;
            if vel.z < 0.0 {
                vel.z *= -0.5;
            }
        }
        if pos.y > p.containment_y {
            pos.y = p.containment_y;
            if vel.y > 0.0 {
                vel.y = 0.0;
            }
        } else if pos.y < p.radius_m {
            pos.y = p.radius_m;
        }

        tick = tick.wrapping_add(1);
    }

    w.px = pos.x;
    w.py = pos.y;
    w.pz = pos.z;
    w.tick = tick;
    w.vx = vel.x;
    w.vy = vel.y;
    w.vz = vel.z;
    w.wx = omega.x;
    w.wy = omega.y;
    w.wz = omega.z;
    w.ox = ori.x;
    w.oy = ori.y;
    w.oz = ori.z;
    w.flags = flags;
    w.bounce_count = bounce_count;
    w.in_bounds_bounces = in_bounds_bounces;
    w.net_crossings = net_crossings;
    w.passivity_violations = passivity_violations;
    w.last_collision_kind = last_col;
}

/// Step a slice of worlds on the CPU FP32 reference engine (parallelized across cores for large batches).
pub fn step_batch_cpu_fp32(
    params: &GpuSportParams,
    states: &mut [GpuWorldState],
) -> GpuDispatchTiming {
    let n = (params.world_count as usize).min(states.len());
    let t0 = Instant::now();
    let threads = std::thread::available_parallelism()
        .map(|v| v.get())
        .unwrap_or(1);
    if threads <= 1 || n < 256 {
        for s in &mut states[..n] {
            step_world_cpu_fp32(params, s);
        }
    } else {
        let chunk = n.div_ceil(threads);
        std::thread::scope(|scope| {
            for slice in states[..n].chunks_mut(chunk) {
                scope.spawn(move || {
                    for s in slice {
                        step_world_cpu_fp32(params, s);
                    }
                });
            }
        });
    }
    GpuDispatchTiming {
        worlds: n as u32,
        steps_per_world: params.steps_per_dispatch,
        wall_seconds: t0.elapsed().as_secs_f64(),
        gpu_kernel_seconds: None,
    }
}
