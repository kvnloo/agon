//! **agon-gpu** — Non-authoritative GPU batch physics compute engine for the Agon multi-sport kernel.
//!
//! Targets **Apple Metal** (zero-copy `MTLResourceStorageModeShared`, runtime MSL compiler via
//! `Metal.framework` without offline `xcrun metal`), **Vulkan Compute** (dynamic `libvulkan` +
//! pre-compiled SPIR-V 1.0), **NVIDIA CUDA** (dynamic `libnvrtc` + `libcuda` runtime PTX JIT),
//! and **WebGPU WGSL**, with **zero external Rust crate dependencies**.
//!
//! # Determinism Firewall
//!
//! Every GPU dispatch requires a [`RolloutAuthorization`] token constructed from a
//! [`agon::WorkloadRequest`] with `require_bit_exact_rollback: false`. Authoritative match
//! stepping and GGPO rollback hashing MUST remain strictly on Q32.32 fixed-point CPU/WASM
//! (`crates/agon` / `crates/agon-wasm`).

pub mod backend_cpu_fp32;
pub mod backend_cuda;
pub mod backend_metal;
pub mod backend_vulkan;
pub mod firewall;
pub mod shaders;
pub mod types;

use core::fmt;

use agon::{HardwareProfile, LaunchOutsideArena, PHYSICS_HZ, SportId, SportSpec, SurfaceKind, Vec3Fixed, WorldBatch, WorldState};

pub use firewall::{FirewallViolation, RolloutAuthorization};
pub use shaders::{
    AGON_BATCH_CUDA, AGON_BATCH_GLSL, AGON_BATCH_MSL, AGON_BATCH_SPIRV_BYTES, AGON_BATCH_WGSL,
    SPIRV_MAGIC, SpirvHeader, spirv_words, validate_spirv,
};
pub use types::{
    FLAG_HIT_GOAL_POST, FLAG_HIT_NET, FLAG_HIT_RIM_OR_BOARD, FLAG_IN_FLIGHT,
    FLAG_LAST_BOUNCE_IN_BOUNDS, FLAG_SCORED_NEG_X, FLAG_SCORED_POS_X, FLAG_SHOT_POINTS_MASK,
    FLAG_SHOT_POINTS_SHIFT, GpuDispatchTiming, GpuSportParams, GpuWorldState,
};

use backend_cpu_fp32::step_batch_cpu_fp32;
use backend_cuda::CudaBackend;
use backend_metal::{MetalBackend, MetalSharedBuffer};
use backend_vulkan::VulkanBackend;

/// Active compute backend executing non-authoritative FP32 physics batches.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum GpuBackendKind {
    AppleMetal,
    NvidiaCuda,
    VulkanCompute,
    CpuFp32Reference,
}

impl GpuBackendKind {
    pub const fn slug(self) -> &'static str {
        match self {
            Self::AppleMetal => "apple_metal",
            Self::NvidiaCuda => "nvidia_cuda",
            Self::VulkanCompute => "vulkan_compute",
            Self::CpuFp32Reference => "cpu_fp32_reference",
        }
    }

    pub const fn is_hardware_gpu(self) -> bool {
        !matches!(self, Self::CpuFp32Reference)
    }
}

/// Errors produced by `agon-gpu` initialization, firewall enforcement, or kernel dispatch.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum GpuError {
    Firewall(FirewallViolation),
    BackendUnavailable(String),
    Execution(String),
}

impl fmt::Display for GpuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Firewall(v) => write!(f, "{v}"),
            Self::BackendUnavailable(s) => write!(f, "GPU backend unavailable: {s}"),
            Self::Execution(s) => write!(f, "GPU execution error: {s}"),
        }
    }
}

impl std::error::Error for GpuError {}

impl From<FirewallViolation> for GpuError {
    fn from(value: FirewallViolation) -> Self {
        Self::Firewall(value)
    }
}

#[allow(dead_code)]
enum BackendImpl {
    Metal(MetalBackend),
    Cuda(CudaBackend),
    Vulkan(VulkanBackend),
    CpuFp32,
}

/// Compiled GPU compute runtime for non-authoritative multi-world sports rollouts.
pub struct GpuBatchEngine {
    backend: BackendImpl,
    device_name: String,
    hardware_profile: HardwareProfile,
}

impl GpuBatchEngine {
    /// Initialize the fastest hardware GPU backend available (`AppleMetal` -> `NvidiaCuda` -> `VulkanCompute`).
    /// Returns `Err(GpuError::BackendUnavailable)` on headless hosts with no GPU adapter.
    pub fn try_new_hardware() -> Result<Self, GpuError> {
        let hw = HardwareProfile::detect();
        let mut errors = Vec::new();

        #[cfg(target_vendor = "apple")]
        match MetalBackend::try_init() {
            Ok(m) => {
                let name = m.device_name().to_string();
                return Ok(Self {
                    backend: BackendImpl::Metal(m),
                    device_name: name,
                    hardware_profile: hw,
                });
            }
            Err(e) => errors.push(format!("metal: {e}")),
        }

        #[cfg(target_os = "linux")]
        match CudaBackend::try_init() {
            Ok(c) => {
                let name = c.device_name().to_string();
                return Ok(Self {
                    backend: BackendImpl::Cuda(c),
                    device_name: name,
                    hardware_profile: hw,
                });
            }
            Err(e) => errors.push(format!("cuda: {e}")),
        }

        match VulkanBackend::try_init() {
            Ok(v) => {
                let name = v.device_name().to_string();
                return Ok(Self {
                    backend: BackendImpl::Vulkan(v),
                    device_name: name,
                    hardware_profile: hw,
                });
            }
            Err(e) => errors.push(format!("vulkan: {e}")),
        }

        Err(GpuError::BackendUnavailable(errors.join(" | ")))
    }

    /// Initialize the best hardware GPU backend, falling back cleanly to `CpuFp32Reference` on
    /// headless CI nodes without a GPU driver. Check [`Self::is_hardware_gpu`] to distinguish!
    pub fn new_auto() -> Self {
        match Self::try_new_hardware() {
            Ok(engine) => engine,
            Err(_) => Self::new_cpu_fp32_reference(),
        }
    }

    /// Explicitly construct the exact CPU FP32 reference backend (for differential shader tests).
    pub fn new_cpu_fp32_reference() -> Self {
        Self {
            backend: BackendImpl::CpuFp32,
            device_name: "CPU FP32 Shader Reference".to_string(),
            hardware_profile: HardwareProfile::detect(),
        }
    }

    #[inline]
    pub fn backend_kind(&self) -> GpuBackendKind {
        match self.backend {
            BackendImpl::Metal(_) => GpuBackendKind::AppleMetal,
            BackendImpl::Cuda(_) => GpuBackendKind::NvidiaCuda,
            BackendImpl::Vulkan(_) => GpuBackendKind::VulkanCompute,
            BackendImpl::CpuFp32 => GpuBackendKind::CpuFp32Reference,
        }
    }

    #[inline]
    pub fn is_hardware_gpu(&self) -> bool {
        self.backend_kind().is_hardware_gpu()
    }

    #[inline]
    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    #[inline]
    pub fn hardware_profile(&self) -> &HardwareProfile {
        &self.hardware_profile
    }

    /// Return Apple Metal SIMD/threadgroup metadata when running on Metal.
    pub fn metal_limits(&self) -> Option<(usize, usize)> {
        match &self.backend {
            BackendImpl::Metal(m) => Some((m.max_threads_per_threadgroup(), m.simd_width())),
            _ => None,
        }
    }

    /// Execute one firewall-authorized non-authoritative batch dispatch on `states`.
    pub fn step_batch(
        &self,
        auth: RolloutAuthorization,
        params: &GpuSportParams,
        states: &mut [GpuWorldState],
    ) -> Result<GpuDispatchTiming, GpuError> {
        let _ = auth; // Proof witness that Determinism Firewall passed.
        let n = (params.world_count as usize).min(states.len());
        if n == 0 || params.steps_per_dispatch == 0 {
            return Ok(GpuDispatchTiming::default());
        }
        match &self.backend {
            BackendImpl::Metal(m) => m
                .step_batch(params, &mut states[..n])
                .map_err(GpuError::Execution),
            BackendImpl::Cuda(c) => c
                .step_batch(params, &mut states[..n])
                .map_err(GpuError::Execution),
            BackendImpl::Vulkan(v) => v
                .step_batch(params, &mut states[..n])
                .map_err(GpuError::Execution),
            BackendImpl::CpuFp32 => Ok(step_batch_cpu_fp32(params, &mut states[..n])),
        }
    }

    /// Allocate a persistent GPU-resident rollout session (zero-copy `MTLResourceStorageModeShared`
    /// on Apple Silicon so repeated RL `step()` calls avoid buffer allocation and memcpy tax).
    pub fn create_session(
        &self,
        auth: RolloutAuthorization,
        sport: SportId,
        surface: Option<SurfaceKind>,
        sim_hz: u32,
        world_count: usize,
        base_seed: u64,
    ) -> Result<GpuBatchSession<'_>, GpuError> {
        let n = world_count.max(1);
        let spec = SportSpec::preset(sport, surface);
        let storage = match &self.backend {
            BackendImpl::Metal(m) => {
                let mut buf = m.alloc_shared_buffer(n).map_err(GpuError::Execution)?;
                init_world_states(buf.as_mut_slice(), &spec, base_seed);
                SessionStorage::MetalShared(buf)
            }
            _ => {
                let mut vec = vec![GpuWorldState::default(); n];
                init_world_states(&mut vec, &spec, base_seed);
                SessionStorage::HostVec(vec)
            }
        };
        Ok(GpuBatchSession {
            engine: self,
            auth,
            spec,
            sim_hz: sim_hz.clamp(agon::MIN_SIM_HZ, agon::MAX_SIM_HZ),
            storage,
        })
    }
}

fn init_world_states(slice: &mut [GpuWorldState], spec: &SportSpec, base_seed: u64) {
    let r = spec.ball.radius_m.to_f64() as f32;
    for (i, w) in slice.iter_mut().enumerate() {
        let seed = base_seed.wrapping_add(i as u64);
        *w = GpuWorldState {
            px: 0.0,
            py: r,
            pz: 0.0,
            tick: 0,
            vx: 0.0,
            vy: 0.0,
            vz: 0.0,
            rng_seed_lo: (seed & 0xFFFF_FFFF) as u32,
            wx: 0.0,
            wy: 0.0,
            wz: 0.0,
            rng_seed_hi: ((seed >> 32) & 0xFFFF_FFFF) as u32,
            ox: 1.0,
            oy: 0.0,
            oz: 0.0,
            flags: 0,
            shot_ox: 0.0,
            shot_oz: 0.0,
            bounce_count: 0,
            in_bounds_bounces: 0,
            net_crossings: 0,
            passivity_violations: 0,
            last_collision_kind: 0,
            reserved: 0,
        };
    }
}

enum SessionStorage {
    MetalShared(MetalSharedBuffer),
    HostVec(Vec<GpuWorldState>),
}

/// Persistent GPU-resident rollout buffer bound to an active [`GpuBatchEngine`] and
/// [`RolloutAuthorization`].
pub struct GpuBatchSession<'e> {
    engine: &'e GpuBatchEngine,
    auth: RolloutAuthorization,
    spec: SportSpec,
    sim_hz: u32,
    storage: SessionStorage,
}

impl<'e> GpuBatchSession<'e> {
    /// Non-authoritative FP32 GPU sessions are never safe for GGPO rollback hashing.
    pub const BIT_EXACT_ROLLBACK_SAFE: bool = false;

    #[inline]
    pub fn len(&self) -> usize {
        match &self.storage {
            SessionStorage::MetalShared(b) => b.len(),
            SessionStorage::HostVec(v) => v.len(),
        }
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    #[inline]
    pub fn authorization(&self) -> RolloutAuthorization {
        self.auth
    }

    #[inline]
    pub fn states(&self) -> &[GpuWorldState] {
        match &self.storage {
            SessionStorage::MetalShared(b) => b.as_slice(),
            SessionStorage::HostVec(v) => v.as_slice(),
        }
    }

    #[inline]
    pub fn states_mut(&mut self) -> &mut [GpuWorldState] {
        match &mut self.storage {
            SessionStorage::MetalShared(b) => b.as_mut_slice(),
            SessionStorage::HostVec(v) => v.as_mut_slice(),
        }
    }

    /// Pack an authoritative Q32.32 [`WorldBatch`] into this GPU session (snapshot upload).
    pub fn upload_from_world_batch(&mut self, batch: &WorldBatch) {
        let n = self.len().min(batch.worlds.len());
        let dst = self.states_mut();
        for i in 0..n {
            dst[i] = GpuWorldState::from_world_state(&batch.worlds[i]);
        }
    }

    /// Launch all worlds with the exact same deterministic per-lane fan variations as
    /// [`WorldBatch::launch_fan`], directly in unified/host memory.
    pub fn launch_fan(
        &mut self,
        base_pos: Vec3Fixed,
        base_vel: Vec3Fixed,
        base_omega: Vec3Fixed,
    ) -> Result<(), LaunchOutsideArena> {
        let spec = self.spec;
        let min_y = spec.ball.radius_m.to_f64() as f32;
        let cx = spec.arena.containment_x.to_f64() as f32;
        let cy = spec.arena.containment_y.to_f64() as f32;
        let cz = spec.arena.containment_z.to_f64() as f32;

        let bx = base_pos.x.to_f64() as f32;
        let by = base_pos.y.to_f64() as f32;
        let bz = base_pos.z.to_f64() as f32;
        let bvx = base_vel.x.to_f64() as f32;
        let bvy = base_vel.y.to_f64() as f32;
        let bvz = base_vel.z.to_f64() as f32;
        let bwx = base_omega.x.to_f64() as f32;
        let bwy = base_omega.y.to_f64() as f32;
        let bwz = base_omega.z.to_f64() as f32;

        let lane_offset = |i: usize| ((i as i64) % 31 - 15) as f32;
        if by < 0.0 || by > cy || bz.abs() > cz
            || (0..self.len()).any(|i| (bx + 0.015 * lane_offset(i)).abs() > cx)
        {
            return Err(LaunchOutsideArena);
        }
        for (i, w) in self.states_mut().iter_mut().enumerate() {
            let k = lane_offset(i);
            let px = bx + 0.015 * k;
            let py = by.max(min_y);
            let pz = bz;
            let vx = bvx;
            let vy = bvy;
            let vz = bvz + 0.03 * k;
            let wx = bwx;
            let wy = bwy + 0.5 * k;
            let wz = bwz;
            let vn = (vx * vx + vy * vy + vz * vz).sqrt();
            let (ox, oy, oz) = if vn > 1.0e-6 {
                (vx / vn, vy / vn, vz / vn)
            } else {
                (1.0, 0.0, 0.0)
            };
            w.px = px;
            w.py = py;
            w.pz = pz;
            w.tick = 0;
            w.vx = vx;
            w.vy = vy;
            w.vz = vz;
            w.wx = wx;
            w.wy = wy;
            w.wz = wz;
            w.ox = ox;
            w.oy = oy;
            w.oz = oz;
            w.flags = FLAG_IN_FLIGHT;
            w.shot_ox = px;
            w.shot_oz = pz;
            w.bounce_count = 0;
            w.in_bounds_bounces = 0;
            w.net_crossings = 0;
            w.passivity_violations = 0;
            w.last_collision_kind = 0;
        }
        Ok(())
    }

    /// Step all worlds in this persistent GPU buffer by `steps` ticks (`1 / sim_hz` each).
    pub fn step(&mut self, steps: u32) -> Result<GpuDispatchTiming, GpuError> {
        let n = self.len();
        let params = GpuSportParams::from_spec(&self.spec, self.sim_hz, n as u32, steps.max(1));
        match (&self.engine.backend, &mut self.storage) {
            (BackendImpl::Metal(m), SessionStorage::MetalShared(buf)) => {
                m.dispatch_buffer(&params, buf).map_err(GpuError::Execution)
            }
            (_, SessionStorage::HostVec(vec)) => {
                self.engine.step_batch(self.auth, &params, vec.as_mut_slice())
            }
            _ => Err(GpuError::Execution("mismatched backend/session storage".to_string())),
        }
    }
}

/// Empirical accuracy summary comparing GPU FP32 rollout states against the Q32.32 `agon` oracle.
#[derive(Clone, Debug, Default)]
pub struct OracleAccuracyReport {
    pub worlds: usize,
    pub max_pos_err_mm: f64,
    pub mean_pos_err_mm: f64,
    pub p99_pos_err_mm: f64,
    pub max_vel_err_mps: f64,
    pub max_omega_err_rads: f64,
    pub passivity_violations: u64,
    pub non_finite_count: usize,
}

/// Measure bounded trajectory error of GPU FP32 `gpu_states` vs canonical Q32.32 `oracle_worlds`.
pub fn compare_against_q32_oracle(
    gpu_states: &[GpuWorldState],
    oracle_worlds: &[WorldState],
) -> OracleAccuracyReport {
    let n = gpu_states.len().min(oracle_worlds.len());
    if n == 0 {
        return OracleAccuracyReport::default();
    }

    let mut pos_errs_mm = Vec::with_capacity(n);
    let mut sum_pos_mm = 0.0_f64;
    let mut max_pos_mm = 0.0_f64;
    let mut max_vel = 0.0_f64;
    let mut max_omega = 0.0_f64;
    let mut passivity_violations = 0u64;
    let mut non_finite_count = 0usize;

    for i in 0..n {
        let g = &gpu_states[i];
        let o = &oracle_worlds[i];
        if !g.is_finite() {
            non_finite_count += 1;
        }
        passivity_violations = passivity_violations.saturating_add(g.passivity_violations as u64);

        let dx = (g.px as f64) - o.ball.pos.x.to_f64();
        let dy = (g.py as f64) - o.ball.pos.y.to_f64();
        let dz = (g.pz as f64) - o.ball.pos.z.to_f64();
        let pos_mm = (dx * dx + dy * dy + dz * dz).sqrt() * 1_000.0;
        pos_errs_mm.push(pos_mm);
        sum_pos_mm += pos_mm;
        if pos_mm > max_pos_mm {
            max_pos_mm = pos_mm;
        }

        let dvx = (g.vx as f64) - o.ball.vel.x.to_f64();
        let dvy = (g.vy as f64) - o.ball.vel.y.to_f64();
        let dvz = (g.vz as f64) - o.ball.vel.z.to_f64();
        let vel_err = (dvx * dvx + dvy * dvy + dvz * dvz).sqrt();
        if vel_err > max_vel {
            max_vel = vel_err;
        }

        let dwx = (g.wx as f64) - o.ball.omega.x.to_f64();
        let dwy = (g.wy as f64) - o.ball.omega.y.to_f64();
        let dwz = (g.wz as f64) - o.ball.omega.z.to_f64();
        let w_err = (dwx * dwx + dwy * dwy + dwz * dwz).sqrt();
        if w_err > max_omega {
            max_omega = w_err;
        }
    }

    pos_errs_mm.sort_by(|a, b| a.total_cmp(b));
    let p99_idx = ((n as f64) * 0.99).floor().min((n - 1) as f64) as usize;

    OracleAccuracyReport {
        worlds: n,
        max_pos_err_mm: max_pos_mm,
        mean_pos_err_mm: sum_pos_mm / (n as f64),
        p99_pos_err_mm: pos_errs_mm[p99_idx],
        max_vel_err_mps: max_vel,
        max_omega_err_rads: max_omega,
        passivity_violations,
        non_finite_count,
    }
}

/// Canonical launch preset per sport (matching `agon-bench` for apples-to-apples CPU vs GPU metrics).
pub fn canonical_launch_for_sport(sport: SportId) -> (Vec3Fixed, Vec3Fixed, Vec3Fixed) {
    match sport {
        SportId::TennisItf => (
            Vec3Fixed::from_f64(-10.5, 2.5, 1.0),
            Vec3Fixed::from_f64(28.0, 2.2, -1.2),
            Vec3Fixed::from_f64(0.0, 0.0, -240.0),
        ),
        SportId::PickleballUsapa2026 => (
            Vec3Fixed::from_f64(-5.8, 1.1, 0.5),
            Vec3Fixed::from_f64(16.0, 4.5, -0.6),
            Vec3Fixed::from_f64(0.0, 0.0, -70.0),
        ),
        SportId::SoccerFifa => (
            Vec3Fixed::from_f64(-22.0, 0.25, -4.0),
            Vec3Fixed::from_f64(28.0, 7.5, 3.2),
            Vec3Fixed::from_f64(0.0, 32.0, 0.0),
        ),
        SportId::FootballNfl => (
            Vec3Fixed::from_f64(-30.0, 1.8, 0.0),
            Vec3Fixed::from_f64(24.0, 14.0, 1.5),
            Vec3Fixed::from_f64(45.0, 0.0, 0.0),
        ),
        SportId::BasketballNbaFiba => (
            Vec3Fixed::from_f64(4.5, 2.2, 0.2),
            Vec3Fixed::from_f64(6.4, 7.2, -0.1),
            Vec3Fixed::from_f64(0.0, 0.0, 24.0),
        ),
        SportId::PadelFip => (
            Vec3Fixed::from_f64(-7.5, 1.4, -1.2),
            Vec3Fixed::from_f64(22.0, 2.8, 1.5),
            Vec3Fixed::from_f64(0.0, 0.0, -160.0),
        ),
        SportId::TableTennisIttf => (
            Vec3Fixed::from_f64(-1.25, 0.28, 0.1),
            Vec3Fixed::from_f64(14.0, 1.8, -0.5),
            Vec3Fixed::from_f64(0.0, 0.0, -520.0),
        ),
        SportId::VolleyballFivb => (
            Vec3Fixed::from_f64(-8.2, 2.6, 0.4),
            Vec3Fixed::from_f64(15.5, 5.2, -0.3),
            Vec3Fixed::from_f64(0.0, 1.5, 0.0),
        ),
        SportId::BadmintonBwf => (
            Vec3Fixed::from_f64(-5.8, 2.6, 0.2),
            Vec3Fixed::from_f64(55.0, 28.0, -0.8),
            Vec3Fixed::from_f64(35.0, 0.0, 0.0),
        ),
        SportId::BaseballMlb => (
            Vec3Fixed::from_f64(-18.44, 1.85, 0.0),
            Vec3Fixed::from_f64(42.5, -1.2, 0.4),
            Vec3Fixed::from_f64(0.0, 40.0, 240.0),
        ),
        SportId::GolfUsga => (
            Vec3Fixed::from_f64(-180.0, 0.05, 0.0),
            Vec3Fixed::from_f64(73.3, 14.1, 0.0),
            Vec3Fixed::from_f64(0.0, 0.0, 281.3),
        ),
    }
}

/// Convenience default simulation rate re-export (`240 Hz`).
pub const DEFAULT_GPU_SIM_HZ: u32 = PHYSICS_HZ;
