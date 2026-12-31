//! Cross-API `#[repr(C)]` POD buffer structures shared identically across Rust,
//! Apple Metal (MSL), Vulkan Compute (GLSL `std430` / SPIR-V), NVIDIA CUDA, and WebGPU (WGSL).
//!
//! Every field is an explicit 4-byte scalar (`f32` or `u32`) with total sizes rounded to exact
//! 16-byte multiples (`GpuSportParams = 288 B`, `GpuWorldState = 96 B`) to eliminate
//! `vec3`/`float3` padding discrepancies between GPU shader compilers.

use core::mem::{align_of, size_of};

use agon::{Fixed64, SportId, SportSpec, SurfaceKind, WorldState};

/// Bit flags stored in [`GpuWorldState::flags`].
pub const FLAG_IN_FLIGHT: u32 = 1 << 0;
pub const FLAG_SCORED_POS_X: u32 = 1 << 1;
pub const FLAG_SCORED_NEG_X: u32 = 1 << 2;
pub const FLAG_SHOT_POINTS_SHIFT: u32 = 3;
pub const FLAG_SHOT_POINTS_MASK: u32 = 0b111 << FLAG_SHOT_POINTS_SHIFT;
pub const FLAG_HIT_NET: u32 = 1 << 6;
pub const FLAG_HIT_RIM_OR_BOARD: u32 = 1 << 7;
pub const FLAG_HIT_GOAL_POST: u32 = 1 << 8;
pub const FLAG_LAST_BOUNCE_IN_BOUNDS: u32 = 1 << 9;

/// Uniform sport physical specification uploaded once per GPU dispatch (`288` bytes, 16-byte aligned).
#[repr(C, align(16))]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct GpuSportParams {
    pub sport_id: u32,
    pub aero_model: u32,
    pub steps_per_dispatch: u32,
    pub world_count: u32,

    pub dt: f32,
    pub half_dt: f32,
    pub sixth_dt: f32,
    pub gravity: f32,

    pub mass_kg: f32,
    pub radius_m: f32,
    pub inertia_factor: f32,
    pub cd_base: f32,

    pub cd_broadside: f32,
    pub spin_decay_rate: f32,
    pub re_factor: f32,
    pub half_rho_area_inv_mass: f32,

    pub drag_k_base: f32,
    pub drag_k_broadside: f32,
    pub magnus_k_r: f32,
    pub knuckle_freq_k: f32,

    pub surface_cor: f32,
    pub surface_mu: f32,
    pub half_length_x: f32,
    pub half_width_z: f32,

    pub containment_x: f32,
    pub containment_y: f32,
    pub containment_z: f32,
    pub sim_hz: u32,

    pub net_present: u32,
    pub net_center_height: f32,
    pub net_post_height: f32,
    pub net_post_half_span: f32,

    pub net_post_radius: f32,
    pub net_cor_mesh: f32,
    pub net_cor_cord: f32,
    pub net_cor_post: f32,

    pub hoop_present: u32,
    pub hoop_x: f32,
    pub rim_y: f32,
    pub rim_radius: f32,

    pub tube_radius: f32,
    pub backboard_x: f32,
    pub backboard_half_w: f32,
    pub backboard_min_y: f32,

    pub backboard_max_y: f32,
    pub cor_rim: f32,
    pub cor_backboard: f32,
    pub mu_rim: f32,

    pub three_pt_radius: f32,
    pub three_pt_corner_z: f32,
    pub goal_present: u32,
    pub goal_upright_above: u32,

    pub goal_line_x: f32,
    pub goal_half_width_z: f32,
    pub goal_crossbar_y: f32,
    pub goal_upright_top_y: f32,

    pub goal_post_radius: f32,
    pub goal_cor_post: f32,
    pub enclosure_present: u32,
    pub net_bottom_height: f32,

    pub wall_cor_glass: f32,
    pub wall_mu_glass: f32,
    pub wall_cor_mesh: f32,
    pub wall_mu_mesh: f32,

    pub magnus_spin_floor: f32,
    pub backspin_cl_scale: f32,
    pub bounce_reference_speed: f32,
    pub bounce_mid_speed: f32,
    pub bounce_high_speed: f32,
    pub bounce_mid_cor_ratio: f32,
    pub bounce_high_cor_ratio: f32,
    pub bounce_tangential_cor: f32,
}

impl GpuSportParams {
    /// Convert a canonical Q32.32 `SportSpec` and simulation clock into a `GpuSportParams` uniform block.
    pub fn from_spec(
        spec: &SportSpec,
        sim_hz: u32,
        world_count: u32,
        steps_per_dispatch: u32,
    ) -> Self {
        let hz = sim_hz.clamp(agon::MIN_SIM_HZ, agon::MAX_SIM_HZ);
        let dt_q = Fixed64::from_ratio(1, hz as i64);
        let half_dt_q = Fixed64::from_ratio(1, (hz as i64) * 2);
        let sixth_dt_q = Fixed64::from_ratio(1, (hz as i64) * 6);
        Self {
            sport_id: spec.sport_id as u32,
            aero_model: spec.ball.aero_model as u32,
            steps_per_dispatch,
            world_count,

            dt: dt_q.to_f64() as f32,
            half_dt: half_dt_q.to_f64() as f32,
            sixth_dt: sixth_dt_q.to_f64() as f32,
            gravity: Fixed64::GRAVITY.to_f64() as f32,

            mass_kg: spec.ball.mass_kg.to_f64() as f32,
            radius_m: spec.ball.radius_m.to_f64() as f32,
            inertia_factor: spec.ball.inertia_factor.to_f64() as f32,
            cd_base: spec.ball.cd_base.to_f64() as f32,

            cd_broadside: spec.ball.cd_broadside.to_f64() as f32,
            spin_decay_rate: spec.ball.spin_decay_rate.to_f64() as f32,
            re_factor: spec.ball.re_factor.to_f64() as f32,
            half_rho_area_inv_mass: spec.ball.half_rho_area_inv_mass.to_f64() as f32,

            drag_k_base: spec.ball.drag_k_base.to_f64() as f32,
            drag_k_broadside: spec.ball.drag_k_broadside.to_f64() as f32,
            magnus_k_r: spec.ball.magnus_k_r.to_f64() as f32,
            knuckle_freq_k: spec.ball.knuckle_freq_k.to_f64() as f32,

            surface_cor: if spec.bounce.is_some() {
                (spec.ball.restitution * spec.surface.restitution_scale).to_f64() as f32
            } else {
                spec.ground_restitution().to_f64() as f32
            },
            surface_mu: spec.surface.mu.to_f64() as f32,
            half_length_x: spec.arena.half_length_x.to_f64() as f32,
            half_width_z: spec.arena.half_width_z.to_f64() as f32,

            containment_x: spec.arena.containment_x.to_f64() as f32,
            containment_y: spec.arena.containment_y.to_f64() as f32,
            containment_z: spec.arena.containment_z.to_f64() as f32,
            sim_hz: hz,

            net_present: u32::from(spec.net.present),
            net_center_height: spec.net.center_height.to_f64() as f32,
            net_post_height: spec.net.post_height.to_f64() as f32,
            net_post_half_span: spec.net.post_half_span.to_f64() as f32,

            net_post_radius: spec.net.post_radius.to_f64() as f32,
            net_cor_mesh: spec.net.cor_mesh.to_f64() as f32,
            net_cor_cord: spec.net.cor_cord.to_f64() as f32,
            net_cor_post: spec.net.cor_post.to_f64() as f32,

            hoop_present: u32::from(spec.hoop.present),
            hoop_x: spec.hoop.hoop_x.to_f64() as f32,
            rim_y: spec.hoop.rim_y.to_f64() as f32,
            rim_radius: spec.hoop.rim_radius.to_f64() as f32,

            tube_radius: spec.hoop.tube_radius.to_f64() as f32,
            backboard_x: spec.hoop.backboard_x.to_f64() as f32,
            backboard_half_w: spec.hoop.backboard_half_w.to_f64() as f32,
            backboard_min_y: spec.hoop.backboard_min_y.to_f64() as f32,

            backboard_max_y: spec.hoop.backboard_max_y.to_f64() as f32,
            cor_rim: spec.hoop.cor_rim.to_f64() as f32,
            cor_backboard: spec.hoop.cor_backboard.to_f64() as f32,
            mu_rim: spec.hoop.mu_rim.to_f64() as f32,

            three_pt_radius: spec.hoop.three_pt_radius.to_f64() as f32,
            three_pt_corner_z: spec.hoop.three_pt_corner_z.to_f64() as f32,
            goal_present: u32::from(spec.goal.present),
            goal_upright_above: u32::from(spec.goal.is_upright_above_crossbar),

            goal_line_x: spec.goal.goal_line_x.to_f64() as f32,
            goal_half_width_z: spec.goal.half_width_z.to_f64() as f32,
            goal_crossbar_y: spec.goal.crossbar_y.to_f64() as f32,
            goal_upright_top_y: spec.goal.upright_top_y.to_f64() as f32,

            goal_post_radius: spec.goal.post_radius.to_f64() as f32,
            goal_cor_post: spec.goal.cor_post.to_f64() as f32,
            enclosure_present: u32::from(spec.enclosure.present),
            net_bottom_height: spec.net.bottom_height.to_f64() as f32,

            wall_cor_glass: spec.enclosure.cor_glass.to_f64() as f32,
            wall_mu_glass: spec.enclosure.mu_glass.to_f64() as f32,
            wall_cor_mesh: spec.enclosure.cor_mesh.to_f64() as f32,
            wall_mu_mesh: spec.enclosure.mu_mesh.to_f64() as f32,

            magnus_spin_floor: spec.ball.magnus_spin_floor.to_f64() as f32,
            backspin_cl_scale: spec.ball.backspin_cl_scale.to_f64() as f32,
            bounce_reference_speed: spec.bounce.map_or(0.0, |curve| curve.reference_speed_mps.to_f64() as f32),
            bounce_mid_speed: spec.bounce.map_or(0.0, |curve| curve.mid_speed_mps.to_f64() as f32),
            bounce_high_speed: spec.bounce.map_or(0.0, |curve| curve.high_speed_mps.to_f64() as f32),
            bounce_mid_cor_ratio: spec.bounce.map_or(0.0, |curve| curve.mid_cor_ratio.to_f64() as f32),
            bounce_high_cor_ratio: spec.bounce.map_or(0.0, |curve| curve.high_cor_ratio.to_f64() as f32),
            bounce_tangential_cor: spec.bounce.map_or(0.0, |curve| curve.tangential_cor.to_f64() as f32),
        }
    }

    pub fn from_sport(
        sport: SportId,
        surface: Option<SurfaceKind>,
        sim_hz: u32,
        world_count: u32,
        steps_per_dispatch: u32,
    ) -> Self {
        let spec = SportSpec::preset(sport, surface);
        Self::from_spec(&spec, sim_hz, world_count, steps_per_dispatch)
    }
}

/// Per-world non-authoritative GPU state (`96` bytes = `6 × 16 B`, 16-byte aligned).
///
/// Explicitly **not** rollback-hash-compatible with authoritative Q32.32 [`WorldState`].
#[repr(C, align(16))]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct GpuWorldState {
    pub px: f32,
    pub py: f32,
    pub pz: f32,
    pub tick: u32,

    pub vx: f32,
    pub vy: f32,
    pub vz: f32,
    pub rng_seed_lo: u32,

    pub wx: f32,
    pub wy: f32,
    pub wz: f32,
    pub rng_seed_hi: u32,

    pub ox: f32,
    pub oy: f32,
    pub oz: f32,
    pub flags: u32,

    pub shot_ox: f32,
    pub shot_oz: f32,
    pub bounce_count: u32,
    pub in_bounds_bounces: u32,

    pub net_crossings: u32,
    pub passivity_violations: u32,
    pub last_collision_kind: u32,
    pub reserved: u32,
}

impl GpuWorldState {
    /// Non-authoritative FP32 GPU states must never be treated as bit-exact rollback snapshots.
    pub const BIT_EXACT_ROLLBACK_SAFE: bool = false;

    /// Pack an authoritative Q32.32 [`WorldState`] into a non-authoritative FP32 GPU slot.
    pub fn from_world_state(w: &WorldState) -> Self {
        Self {
            px: w.ball.pos.x.to_f64() as f32,
            py: w.ball.pos.y.to_f64() as f32,
            pz: w.ball.pos.z.to_f64() as f32,
            tick: w.tick as u32,

            vx: w.ball.vel.x.to_f64() as f32,
            vy: w.ball.vel.y.to_f64() as f32,
            vz: w.ball.vel.z.to_f64() as f32,
            rng_seed_lo: (w.rng_seed & 0xFFFF_FFFF) as u32,

            wx: w.ball.omega.x.to_f64() as f32,
            wy: w.ball.omega.y.to_f64() as f32,
            wz: w.ball.omega.z.to_f64() as f32,
            rng_seed_hi: ((w.rng_seed >> 32) & 0xFFFF_FFFF) as u32,

            ox: w.ball.orientation.x.to_f64() as f32,
            oy: w.ball.orientation.y.to_f64() as f32,
            oz: w.ball.orientation.z.to_f64() as f32,
            flags: if w.ball.in_flight { FLAG_IN_FLIGHT } else { 0 },

            shot_ox: w.ball.shot_origin.x.to_f64() as f32,
            shot_oz: w.ball.shot_origin.z.to_f64() as f32,
            bounce_count: 0,
            in_bounds_bounces: 0,

            net_crossings: 0,
            passivity_violations: 0,
            last_collision_kind: 0,
            reserved: 0,
        }
    }

    #[inline]
    pub const fn pos(&self) -> [f32; 3] {
        [self.px, self.py, self.pz]
    }

    #[inline]
    pub const fn vel(&self) -> [f32; 3] {
        [self.vx, self.vy, self.vz]
    }

    #[inline]
    pub const fn omega(&self) -> [f32; 3] {
        [self.wx, self.wy, self.wz]
    }

    #[inline]
    pub const fn scored_side(&self) -> i8 {
        if (self.flags & FLAG_SCORED_POS_X) != 0 {
            1
        } else if (self.flags & FLAG_SCORED_NEG_X) != 0 {
            -1
        } else {
            0
        }
    }

    #[inline]
    pub const fn shot_points(&self) -> u8 {
        ((self.flags & FLAG_SHOT_POINTS_MASK) >> FLAG_SHOT_POINTS_SHIFT) as u8
    }

    #[inline]
    pub const fn hit_net(&self) -> bool {
        (self.flags & FLAG_HIT_NET) != 0
    }

    #[inline]
    pub const fn hit_rim_or_board(&self) -> bool {
        (self.flags & FLAG_HIT_RIM_OR_BOARD) != 0
    }

    #[inline]
    pub const fn hit_goal_post(&self) -> bool {
        (self.flags & FLAG_HIT_GOAL_POST) != 0
    }

    #[inline]
    pub fn is_finite(&self) -> bool {
        self.px.is_finite()
            && self.py.is_finite()
            && self.pz.is_finite()
            && self.vx.is_finite()
            && self.vy.is_finite()
            && self.vz.is_finite()
            && self.wx.is_finite()
            && self.wy.is_finite()
            && self.wz.is_finite()
            && self.ox.is_finite()
            && self.oy.is_finite()
            && self.oz.is_finite()
    }
}

/// Hardware & host-wall-clock timing telemetry from one GPU batch dispatch.
#[derive(Copy, Clone, Debug, Default)]
pub struct GpuDispatchTiming {
    pub worlds: u32,
    pub steps_per_world: u32,
    /// Total end-to-end host wall-clock time (command encode + submit + sync + readback) in seconds.
    pub wall_seconds: f64,
    /// Hardware GPU kernel execution time in seconds when reported by the backend (e.g. Metal `GPUEndTime - GPUStartTime`).
    pub gpu_kernel_seconds: Option<f64>,
}

impl GpuDispatchTiming {
    #[inline]
    pub fn total_world_steps(&self) -> u64 {
        (self.worlds as u64).saturating_mul(self.steps_per_world as u64)
    }

    /// End-to-end wall-clock throughput in world-steps per second.
    #[inline]
    pub fn wall_steps_per_sec(&self) -> f64 {
        if self.wall_seconds > 0.0 {
            (self.total_world_steps() as f64) / self.wall_seconds
        } else {
            0.0
        }
    }

    /// Pure hardware GPU kernel throughput in world-steps per second (if hardware timestamps exist).
    #[inline]
    pub fn gpu_kernel_steps_per_sec(&self) -> Option<f64> {
        self.gpu_kernel_seconds
            .filter(|&s| s > 0.0)
            .map(|s| (self.total_world_steps() as f64) / s)
    }
}

// Compile-time ABI layout guarantees shared across Rust, MSL, GLSL std430, CUDA, and WGSL.
const _: () = {
    assert!(size_of::<GpuSportParams>() == 288);
    assert!(align_of::<GpuSportParams>() == 16);
    assert!(size_of::<GpuWorldState>() == 96);
    assert!(align_of::<GpuWorldState>() == 16);
};
