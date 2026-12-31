//! Structure-of-Arrays (SoA) & Multi-Core Parallel Batch Simulation Kernel.
//!
//! Designed for high-throughput parallel sports rollouts (RL self-play, Monte-Carlo shot-value
//! evaluation, and player-twin policy training) while preserving **100% bit-exact Q32.32 FNV-1a
//! hash parity** with single-world `step_world`.
//!
//! Zero external runtime dependencies: uses Rust's `std::thread::scope` for zero-overhead
//! work-partitioned multi-core scaling and contiguous L1-friendly tile buffers.

use crate::fixed::{Fixed64, Fnv1a64, Vec3Fixed};
use crate::hardware::{ExecutionPlan, ExecutionRoute};
use crate::physics::{
    AthleteInput, LaunchOutsideArena, MAX_ATHLETES, WorldObservation, WorldState, step_world, world_state_hash,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::simd_q32::step_4_slice_q32;
use crate::sports::{SportId, SurfaceKind};

/// Contiguous Structure-of-Arrays (SoA) snapshot of ball kinematics across `N` worlds.
///
/// Laying out `px[]`, `py[]`, `pz[]`, `vx[]`, `vy[]`, `vz[]`, `wx[]`, `wy[]`, `wz[]` in
/// separate contiguous arrays enables zero-gather vector loads (NEON/AVX2/AVX-512) and direct
/// zero-copy DMA upload into Metal/Vulkan/CUDA/WebGPU compute buffers.
#[derive(Clone, Debug)]
pub struct BallSoaView {
    pub px: Vec<i64>,
    pub py: Vec<i64>,
    pub pz: Vec<i64>,
    pub vx: Vec<i64>,
    pub vy: Vec<i64>,
    pub vz: Vec<i64>,
    pub wx: Vec<i64>,
    pub wy: Vec<i64>,
    pub wz: Vec<i64>,
}

impl BallSoaView {
    pub fn with_len(n: usize) -> Self {
        Self {
            px: vec![0; n],
            py: vec![0; n],
            pz: vec![0; n],
            vx: vec![0; n],
            vy: vec![0; n],
            vz: vec![0; n],
            wx: vec![0; n],
            wy: vec![0; n],
            wz: vec![0; n],
        }
    }

    /// Pack a contiguous range `[lo..hi)` of worlds into matching SoA slices while hot in L1d.
    #[inline]
    pub fn pack_range_from(&mut self, worlds: &[WorldState], lo: usize, hi: usize) {
        for i in lo..hi {
            let w = &worlds[i];
            self.px[i] = w.ball.pos.x.raw();
            self.py[i] = w.ball.pos.y.raw();
            self.pz[i] = w.ball.pos.z.raw();
            self.vx[i] = w.ball.vel.x.raw();
            self.vy[i] = w.ball.vel.y.raw();
            self.vz[i] = w.ball.vel.z.raw();
            self.wx[i] = w.ball.omega.x.raw();
            self.wy[i] = w.ball.omega.y.raw();
            self.wz[i] = w.ball.omega.z.raw();
        }
    }

    /// Pack world ball kinematics into contiguous SoA arrays (cache-linear layout).
    pub fn pack_from(&mut self, worlds: &[WorldState]) {
        let n = worlds.len();
        if self.px.len() != n {
            *self = Self::with_len(n);
        }
        self.pack_range_from(worlds, 0, n);
    }

    /// Vectorizable linear kinetic-energy reduction across all `N` worlds (Q32.32 -> f64).
    /// Demonstrates contiguous SIMD-friendly SoA reads over `vx/vy/vz`.
    pub fn sum_translational_speed_sq_f64(&self) -> f64 {
        let inv = 1.0 / ((1u64 << 32) as f64);
        let inv2 = inv * inv;
        let mut acc = 0.0_f64;
        for i in 0..self.vx.len() {
            let vx = self.vx[i] as f64;
            let vy = self.vy[i] as f64;
            let vz = self.vz[i] as f64;
            acc += (vx * vx + vy * vy + vz * vz) * inv2;
        }
        acc
    }
}

/// Multi-world batch container supporting deterministic scalar, L1-tiled SoA, and
/// multi-core parallel stepping with bit-identical Q32.32 FNV-1a verification.
#[derive(Clone, Debug)]
pub struct WorldBatch {
    pub worlds: Vec<WorldState>,
    pub controls: Vec<[AthleteInput; MAX_ATHLETES]>,
    pub last_obs: Vec<WorldObservation>,
    pub soa: BallSoaView,
}

impl WorldBatch {
    /// Allocate `count` independent deterministic worlds with distinct sequential seeds (1v1 roster).
    pub fn new(
        sport: SportId,
        surface: Option<SurfaceKind>,
        count: usize,
        base_seed: u64,
    ) -> Self {
        Self::new_team(sport, surface, count, base_seed, 1)
    }

    /// Allocate `count` independent deterministic worlds with `athletes_per_team` (`1..=11`) per side.
    pub fn new_team(
        sport: SportId,
        surface: Option<SurfaceKind>,
        count: usize,
        base_seed: u64,
        athletes_per_team: u8,
    ) -> Self {
        let n = count.max(1);
        let mut worlds = Vec::with_capacity(n);
        for i in 0..n {
            worlds.push(WorldState::with_team_roster(
                sport,
                surface,
                base_seed.wrapping_add(i as u64),
                crate::physics::PHYSICS_HZ,
                athletes_per_team,
            ));
        }
        Self {
            worlds,
            controls: vec![[AthleteInput::default(); MAX_ATHLETES]; n],
            last_obs: vec![WorldObservation::default(); n],
            soa: BallSoaView::with_len(n),
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.worlds.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.worlds.is_empty()
    }

    /// Launch all worlds with deterministic per-lane launch variations (ideal for Monte-Carlo / RL).
    pub fn launch_fan(
        &mut self,
        base_pos: Vec3Fixed,
        base_vel: Vec3Fixed,
        base_omega: Vec3Fixed,
    ) -> Result<(), LaunchOutsideArena> {
        let step_x = Fixed64::from_f64(0.015);
        let step_vz = Fixed64::from_f64(0.03);
        let step_wy = Fixed64::from_f64(0.5);
        let offset = |i: usize| Fixed64::from_int((i as i64) % 31 - 15);
        let position = |k| Vec3Fixed::new(base_pos.x + step_x * k, base_pos.y, base_pos.z);
        // Validate every lane before changing any world.
        for (i, world) in self.worlds.iter().enumerate() {
            if !world.launch_position_in_arena(position(offset(i))) {
                return Err(LaunchOutsideArena);
            }
        }
        for (i, w) in self.worlds.iter_mut().enumerate() {
            let k = offset(i);
            let vel = Vec3Fixed::new(base_vel.x, base_vel.y, base_vel.z + step_vz * k);
            let omega = Vec3Fixed::new(base_omega.x, base_omega.y + step_wy * k, base_omega.z);
            w.launch_ball(position(k), vel, omega)?;
        }
        self.soa.pack_from(&self.worlds);
        Ok(())
    }

    /// Route 0: Straight single-threaded AoS stepping baseline.
    pub fn step_scalar(&mut self, steps: u32) {
        let steps = steps.max(1);
        for idx in 0..self.worlds.len() {
            let w = &mut self.worlds[idx];
            let ctrl = &self.controls[idx];
            let mut obs = WorldObservation::default();
            for _ in 0..steps {
                obs = step_world(w, ctrl);
            }
            self.last_obs[idx] = obs;
        }
    }

    /// Route 1: L1-cache-tiled 4-wide SIMD SoA stepping (`step_4_q32` ARM64 NEON / x86_64 AVX2)
    /// + L1-hot SoA packing (100% bit-exact with `step_scalar`).
    pub fn step_soa_tiled(&mut self, steps: u32, tile_worlds: usize) {
        let steps = steps.max(1);
        let tile = (tile_worlds.max(4) / 4).max(1) * 4;
        let n = self.worlds.len();
        if self.soa.px.len() != n {
            self.soa = BallSoaView::with_len(n);
        }
        let mut start = 0;
        while start < n {
            let end = (start + tile).min(n);
            #[cfg(not(target_arch = "wasm32"))]
            {
                // Step each L1-resident tile in 4-wide SIMD SoA blocks (`step_4_q32`) before moving
                // to the next tile, then immediately pack SoA arrays while `worlds[start..end]` is hot.
                step_4_slice_q32(
                    &mut self.worlds[start..end],
                    &self.controls[start..end],
                    &mut self.last_obs[start..end],
                    steps,
                );
            }
            #[cfg(target_arch = "wasm32")]
            {
                // Keep wasm32 bundle compact (~275 KB) while preserving exact tile-local stepping.
                for idx in start..end {
                    let w = &mut self.worlds[idx];
                    let ctrl = &self.controls[idx];
                    let mut obs = WorldObservation::default();
                    for _ in 0..steps {
                        obs = step_world(w, ctrl);
                    }
                    self.last_obs[idx] = obs;
                }
            }
            self.soa.pack_range_from(&self.worlds, start, end);
            start = end;
        }
    }

    /// Route 2: Multi-core dynamic tile-stealing parallel 4-wide SIMD SoA stepping using lock-free
    /// `AtomicUsize`, explicit ARM64 NEON / x86_64 AVX2 `step_4_q32`, and parallel L1-hot SoA
    /// packing — automatically load-balances heterogeneous P+E cores (Apple Silicon, Snapdragon
    /// big.LITTLE, Intel Hybrid) while preserving 100% bit-exact Q32.32 FNV-1a parity.
    pub fn step_parallel(&mut self, steps: u32, worker_threads: usize) {
        let steps = steps.max(1);
        let n = self.worlds.len();
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (worker_threads, n);
            self.step_soa_tiled(steps, 16);
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let threads = worker_threads.clamp(1, n);
            if threads <= 1 {
                self.step_soa_tiled(steps, 32);
                return;
            }

            if self.soa.px.len() != n {
                self.soa = BallSoaView::with_len(n);
            }

            // Split into 4-aligned L1-resident tiles (~6x more tiles than threads) so fast P-cores
            // steal extra 4-world SIMD tiles instead of stalling on slower E-cores.
            let tile_size = ((n / (threads * 6)).clamp(4, 32) / 4).max(1) * 4;
            let num_tiles = n.div_ceil(tile_size);
            let next_tile = std::sync::atomic::AtomicUsize::new(0);

            // Safe disjoint-slice handoff via raw base pointers (each tile [lo..hi) is claimed at most once).
            struct PtrSend<T>(*mut T);
            unsafe impl<T: Send> Send for PtrSend<T> {}
            unsafe impl<T: Send> Sync for PtrSend<T> {}

            struct SoaPtrs {
                px: *mut i64,
                py: *mut i64,
                pz: *mut i64,
                vx: *mut i64,
                vy: *mut i64,
                vz: *mut i64,
                wx: *mut i64,
                wy: *mut i64,
                wz: *mut i64,
            }
            unsafe impl Send for SoaPtrs {}
            unsafe impl Sync for SoaPtrs {}

            let worlds_ptr = PtrSend(self.worlds.as_mut_ptr());
            let obs_ptr = PtrSend(self.last_obs.as_mut_ptr());
            let soa_ptrs = SoaPtrs {
                px: self.soa.px.as_mut_ptr(),
                py: self.soa.py.as_mut_ptr(),
                pz: self.soa.pz.as_mut_ptr(),
                vx: self.soa.vx.as_mut_ptr(),
                vy: self.soa.vy.as_mut_ptr(),
                vz: self.soa.vz.as_mut_ptr(),
                wx: self.soa.wx.as_mut_ptr(),
                wy: self.soa.wy.as_mut_ptr(),
                wz: self.soa.wz.as_mut_ptr(),
            };
            let controls = &self.controls;
            let next_tile_ref = &next_tile;
            let worlds_ref = &worlds_ptr;
            let obs_ref = &obs_ptr;
            let soa_ref = &soa_ptrs;

            std::thread::scope(|scope| {
                for _ in 0..threads {
                    scope.spawn(move || {
                        loop {
                            let t =
                                next_tile_ref.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            if t >= num_tiles {
                                break;
                            }
                            let lo = t * tile_size;
                            let hi = (lo + tile_size).min(n);
                            let len = hi - lo;
                            // SAFETY: `t` is uniquely owned by this worker, so slices `[lo..hi)`
                            // never alias any other worker thread's range.
                            let w_slice = unsafe {
                                core::slice::from_raw_parts_mut(worlds_ref.0.add(lo), len)
                            };
                            let o_slice = unsafe {
                                core::slice::from_raw_parts_mut(obs_ref.0.add(lo), len)
                            };
                            step_4_slice_q32(w_slice, &controls[lo..hi], o_slice, steps);

                            // Pack SoA arrays in parallel while `w_slice` is still hot in L1d!
                            for (offset, w) in w_slice.iter().enumerate() {
                                let idx = lo + offset;
                                unsafe {
                                    *soa_ref.px.add(idx) = w.ball.pos.x.raw();
                                    *soa_ref.py.add(idx) = w.ball.pos.y.raw();
                                    *soa_ref.pz.add(idx) = w.ball.pos.z.raw();
                                    *soa_ref.vx.add(idx) = w.ball.vel.x.raw();
                                    *soa_ref.vy.add(idx) = w.ball.vel.y.raw();
                                    *soa_ref.vz.add(idx) = w.ball.vel.z.raw();
                                    *soa_ref.wx.add(idx) = w.ball.omega.x.raw();
                                    *soa_ref.wy.add(idx) = w.ball.omega.y.raw();
                                    *soa_ref.wz.add(idx) = w.ball.omega.z.raw();
                                }
                            }
                        }
                    });
                }
            });
        }
    }

    /// Execute the exact route selected by `select_execution_plan`.
    /// Falls back cleanly to `CpuParallelSoa` when GPU compute shader runtime is not attached.
    pub fn step_with_plan(&mut self, steps: u32, plan: &ExecutionPlan) {
        match plan.route {
            ExecutionRoute::ScalarQ32 => self.step_scalar(steps),
            ExecutionRoute::CpuSoaSimd => {
                self.step_soa_tiled(steps, (plan.tile_worlds as usize).max(1))
            }
            ExecutionRoute::CpuParallelSoa | ExecutionRoute::GpuComputeBatch => {
                self.step_parallel(steps, (plan.worker_threads as usize).max(1))
            }
        }
    }

    /// Return the combined deterministic FNV-1a 64-bit hash across every world in the batch.
    pub fn batch_state_hash(&self) -> u64 {
        let mut h = Fnv1a64::new();
        h.write_u64(self.worlds.len() as u64);
        for w in &self.worlds {
            h.write_u64(world_state_hash(w));
        }
        h.finish()
    }
}
