//! Hardware capability fingerprinting, deterministic execution routing, and
//! non-authoritative thermal/frametime adaptive budgeting.
//!
//! Strictly enforces the **Determinism Firewall**:
//! - Authoritative match physics (`WorldState`) and rules (`RuleKernel`) ONLY route
//!   across bit-exact Q32.32 fixed-point backends (`ScalarQ32`, `CpuSoaSimd`, `CpuParallelSoa`).
//! - Non-authoritative workloads (RL rollouts, Monte-Carlo AI search, neural IK, visual LOD)
//!   may use GPU FP32 compute (`GpuComputeBatch`) and adaptive thermal budgets (`AdaptiveBudget`)
//!   without ever altering authoritative rollback hashes.

/// Detected CPU SIMD instruction set tier.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum SimdTier {
    Scalar = 0,
    WasmSimd128 = 1,
    ArmNeon = 2,
    ArmNeonDotProd = 3,
    X86Avx2Fma = 4,
    X86Avx512 = 5,
}

impl SimdTier {
    #[inline]
    pub const fn lane_width_i64(self) -> usize {
        match self {
            SimdTier::Scalar => 1,
            SimdTier::WasmSimd128 | SimdTier::ArmNeon | SimdTier::ArmNeonDotProd => 2,
            SimdTier::X86Avx2Fma => 4,
            SimdTier::X86Avx512 => 8,
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            SimdTier::Scalar => "scalar",
            SimdTier::WasmSimd128 => "wasm_simd128",
            SimdTier::ArmNeon => "arm64_neon",
            SimdTier::ArmNeonDotProd => "arm64_neon_dotprod",
            SimdTier::X86Avx2Fma => "x86_64_avx2_fma",
            SimdTier::X86Avx512 => "x86_64_avx512",
        }
    }
}

/// Target GPU/accelerator compute family (detected or supplied by host engine).
#[repr(u8)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum AcceleratorKind {
    None = 0,
    AppleMetal = 1,
    VulkanCompute = 2,
    NvidiaCuda = 3,
    AmdRocm = 4,
    WebGpu = 5,
}

impl AcceleratorKind {
    pub const fn slug(self) -> &'static str {
        match self {
            AcceleratorKind::None => "none",
            AcceleratorKind::AppleMetal => "apple_metal",
            AcceleratorKind::VulkanCompute => "vulkan_compute",
            AcceleratorKind::NvidiaCuda => "nvidia_cuda",
            AcceleratorKind::AmdRocm => "amd_rocm",
            AcceleratorKind::WebGpu => "webgpu",
        }
    }
}

/// Deterministic hardware capability fingerprint gathered at cold start (< 0.1 ms).
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct HardwareProfile {
    /// 0=unknown, 1=aarch64, 2=x86_64, 3=wasm32
    pub arch_id: u8,
    pub simd_tier: SimdTier,
    pub accelerator: AcceleratorKind,
    /// True on Apple Silicon / mobile SoCs where CPU & GPU share physical DRAM.
    pub unified_memory: bool,
    pub logical_cores: u16,
    pub cache_line_bytes: u16,
    /// Recommended Structure-of-Arrays (SoA) batch tile width for L1d cache residency.
    pub preferred_soa_tile: u16,
}

impl HardwareProfile {
    /// Probe the current host CPU architecture, SIMD ISA, core count, and memory topology.
    pub fn detect() -> Self {
        let logical_cores = std::thread::available_parallelism()
            .map(|n| n.get().min(u16::MAX as usize) as u16)
            .unwrap_or(1);

        #[cfg(target_arch = "aarch64")]
        let (arch_id, simd_tier, cache_line_bytes) = {
            let tier = if std::arch::is_aarch64_feature_detected!("dotprod") {
                SimdTier::ArmNeonDotProd
            } else if std::arch::is_aarch64_feature_detected!("neon") {
                SimdTier::ArmNeon
            } else {
                SimdTier::Scalar
            };
            // Apple Silicon uses 128-byte cache lines; generic ARM64 uses 64-byte lines.
            let line = if cfg!(target_vendor = "apple") { 128 } else { 64 };
            (1u8, tier, line)
        };

        #[cfg(target_arch = "x86_64")]
        let (arch_id, simd_tier, cache_line_bytes) = {
            let tier = if std::arch::is_x86_feature_detected!("avx512f") {
                SimdTier::X86Avx512
            } else if std::arch::is_x86_feature_detected!("avx2")
                && std::arch::is_x86_feature_detected!("fma")
            {
                SimdTier::X86Avx2Fma
            } else {
                SimdTier::Scalar
            };
            (2u8, tier, 64u16)
        };

        #[cfg(target_arch = "wasm32")]
        let (arch_id, simd_tier, cache_line_bytes) = {
            let tier = if cfg!(target_feature = "simd128") {
                SimdTier::WasmSimd128
            } else {
                SimdTier::Scalar
            };
            (3u8, tier, 64u16)
        };

        #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64", target_arch = "wasm32")))]
        let (arch_id, simd_tier, cache_line_bytes) = (0u8, SimdTier::Scalar, 64u16);

        let unified_memory =
            cfg!(target_vendor = "apple") || cfg!(target_os = "android") || cfg!(target_os = "ios");

        let accelerator = if cfg!(target_vendor = "apple") {
            AcceleratorKind::AppleMetal
        } else if cfg!(target_arch = "wasm32") {
            AcceleratorKind::WebGpu
        } else if cfg!(target_os = "android") || cfg!(target_os = "linux") {
            AcceleratorKind::VulkanCompute
        } else {
            AcceleratorKind::None
        };

        // Keep one SoA tile inside ~16-32 KB of L1d (each world's hot ball state is ~128 B).
        let preferred_soa_tile = match simd_tier {
            SimdTier::X86Avx512 => 64,
            SimdTier::X86Avx2Fma | SimdTier::ArmNeonDotProd | SimdTier::ArmNeon => 32,
            SimdTier::WasmSimd128 => 16,
            SimdTier::Scalar => 8,
        };

        Self {
            arch_id,
            simd_tier,
            accelerator,
            unified_memory,
            logical_cores,
            cache_line_bytes,
            preferred_soa_tile,
        }
    }

    pub const fn arch_slug(self) -> &'static str {
        match self.arch_id {
            1 => "aarch64",
            2 => "x86_64",
            3 => "wasm32",
            _ => "unknown",
        }
    }

    /// Recommend a hardware-scaled deterministic simulation rate (`240..=10_000 Hz`) for a given
    /// display refresh rate (e.g. `120 Hz` phone -> `240 Hz`, `240 Hz` desktop -> `480 Hz`,
    /// `1000 Hz` 8K display on high-core/datacenter silicon -> `2000 Hz`).
    ///
    /// Visual rendering remains 100% frameless at ANY display refresh rate via
    /// `WorldState::evaluate_continuous(alpha)` (Cubic Hermite `C¹` interpolation).
    pub const fn recommended_sim_hz(self, target_display_hz: u32) -> u32 {
        let disp = if target_display_hz < 60 { 60 } else { target_display_hz };
        // Prefer 2x oversampling of the display rate on fast silicon, floored at 240 Hz for
        // aerodynamic & swept-CCD accuracy, capped by CPU class.
        let desired = disp.saturating_mul(2);
        let floor = if desired < 240 { 240 } else { desired };
        let cap = if self.logical_cores >= 16 {
            10_000
        } else if self.logical_cores >= 8 {
            2_400
        } else {
            480
        };
        if floor > cap { cap } else { floor }
    }
}

/// Negotiate the highest mutually-sustainable canonical simulation rate for cross-play rollback.
///
/// Both peers simulate at the exact negotiated `sim_hz` (preserving bit-exact FNV-1a hashes),
/// while each peer's renderer evaluates `WorldState::evaluate_continuous(alpha)` framelessly
/// at its own native refresh rate (e.g. 120 Hz phone vs 8K 1000 Hz desktop).
pub const fn negotiate_match_sim_hz(
    hw_a: &HardwareProfile,
    display_a_hz: u32,
    hw_b: &HardwareProfile,
    display_b_hz: u32,
) -> u32 {
    let a = hw_a.recommended_sim_hz(display_a_hz);
    let b = hw_b.recommended_sim_hz(display_b_hz);
    let chosen = if a < b { a } else { b };
    if chosen < 240 { 240 } else { chosen }
}

/// Execution backend selected by the deterministic router.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ExecutionRoute {
    /// Single-world AoS Q32.32 kernel — lowest single-world latency, zero packing overhead.
    ScalarQ32 = 0,
    /// Single-thread Structure-of-Arrays Q32.32 kernel — cache-linear, bit-exact with ScalarQ32.
    CpuSoaSimd = 1,
    /// Multi-core partitioned SoA Q32.32 kernel — scales linearly across P-cores, bit-exact.
    CpuParallelSoa = 2,
    /// GPU compute batch (CubeCL / Slang / tinygrad-lowered Metal/Vulkan/CUDA) for massive non-authoritative rollouts.
    GpuComputeBatch = 3,
}

impl ExecutionRoute {
    pub const fn slug(self) -> &'static str {
        match self {
            ExecutionRoute::ScalarQ32 => "scalar_q32",
            ExecutionRoute::CpuSoaSimd => "cpu_soa_simd",
            ExecutionRoute::CpuParallelSoa => "cpu_parallel_soa",
            ExecutionRoute::GpuComputeBatch => "gpu_compute_batch",
        }
    }

    /// True if this route is mathematically guaranteed to match `ScalarQ32` FNV-1a state hashes bit-for-bit.
    pub const fn is_bit_exact_rollback_safe(self) -> bool {
        !matches!(self, ExecutionRoute::GpuComputeBatch)
    }
}

/// Workload intent fed into the deterministic route selector.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct WorkloadRequest {
    /// Number of independent sport worlds to step simultaneously (`1` for live match; `64..100_000` for RL/Monte-Carlo).
    pub world_count: u32,
    /// Steps per call (e.g., `2` for a 120 Hz display stepping 240 Hz physics; `240` for 1-second rollout).
    pub steps_per_call: u32,
    /// If true, the Determinism Firewall FORBIDS FP32 GPU offload and enforces bit-exact Q32.32.
    pub require_bit_exact_rollback: bool,
    /// Maximum frame budget in microseconds (e.g., `8333` for 120 Hz; `0` = throughput-oriented offline batch).
    pub frame_budget_us: u32,
}

/// Complete deterministic routing plan returned by `select_execution_plan`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct ExecutionPlan {
    pub route: ExecutionRoute,
    pub worker_threads: u16,
    pub tile_worlds: u16,
    pub bit_exact_guaranteed: bool,
}

/// Pure deterministic route selector: maps `(HardwareProfile, WorkloadRequest) -> ExecutionPlan`.
///
/// Guarantees the **Determinism Firewall**: whenever `req.require_bit_exact_rollback` is `true`,
/// the selected route is guaranteed to be bit-identical to `ScalarQ32` across every architecture.
pub fn select_execution_plan(hw: &HardwareProfile, req: &WorkloadRequest) -> ExecutionPlan {
    let worlds = req.world_count.max(1);
    let total_world_steps = (worlds as u64).saturating_mul(req.steps_per_call.max(1) as u64);

    // 1. Single live match: avoid any SoA packing or thread wake-up latency (~0.8-1.3 us).
    if worlds <= 2 {
        return ExecutionPlan {
            route: ExecutionRoute::ScalarQ32,
            worker_threads: 1,
            tile_worlds: 1,
            bit_exact_guaranteed: true,
        };
    }

    // 2. Massive non-authoritative RL / Monte-Carlo rollout on GPU-capable silicon.
    // Unified memory (Apple Silicon / mobile SoCs) has near-zero host->device copy tax, so
    // GPU offload wins earlier (~512+ worlds) than discrete PCIe GPUs (~2048+ worlds).
    let gpu_threshold_worlds = if hw.unified_memory { 512 } else { 2048 };
    if !req.require_bit_exact_rollback
        && hw.accelerator != AcceleratorKind::None
        && worlds >= gpu_threshold_worlds
        && total_world_steps >= 16_384
    {
        return ExecutionPlan {
            route: ExecutionRoute::GpuComputeBatch,
            worker_threads: 1,
            tile_worlds: 256,
            bit_exact_guaranteed: false,
        };
    }

    // 3. Multi-core CPU parallel SoA when total work exceeds thread-dispatch amortization (~4k world-steps).
    let max_threads = hw.logical_cores.max(1);
    if max_threads >= 2 && worlds >= 16 && total_world_steps >= 4_096 {
        let useful_threads = ((worlds / 8) as u16).clamp(2, max_threads);
        return ExecutionPlan {
            route: ExecutionRoute::CpuParallelSoa,
            worker_threads: useful_threads,
            tile_worlds: hw.preferred_soa_tile,
            bit_exact_guaranteed: true,
        };
    }

    // 4. Single-thread cache-linear SoA SIMD for small-to-medium batches (3..512 worlds).
    ExecutionPlan {
        route: ExecutionRoute::CpuSoaSimd,
        worker_threads: 1,
        tile_worlds: hw.preferred_soa_tile.min(worlds as u16),
        bit_exact_guaranteed: true,
    }
}

/// Live device telemetry sample fed to the on-device adaptive controller (non-authoritative side only).
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct RuntimeTelemetry {
    /// Observed 0.1%-low frametime in milliseconds (e.g., `8.1` ms on 120 Hz target).
    pub frametime_p999_ms: f32,
    /// Target frame budget in milliseconds (`8.333` for 120 Hz, `16.667` for 60 Hz).
    pub target_budget_ms: f32,
    /// Normalized thermal pressure in `[0.0, 1.0]` (`0.0` nominal, `>= 0.7` serious throttle).
    pub thermal_pressure: f32,
}

/// Non-authoritative adaptive quality & AI rollout budget chosen by `AdaptiveRuntimeRouter`.
///
/// NOTE: These knobs NEVER alter physics timestep (`240 Hz`), `Fixed64` math, or `RuleKernel`
/// outcomes — they only scale visual/AI auxiliary compute to protect 120 Hz 0.1% lows.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct AdaptiveBudget {
    /// Quality tier: `3` = Ultra, `2` = High, `1` = Balanced, `0` = Thermal-Safe.
    pub quality_tier: u8,
    /// Number of non-authoritative Monte-Carlo AI lookahead rollouts per decision.
    pub ai_rollout_worlds: u16,
    /// Render scale percentage (`65..=100`, paired with MetalFX / Snapdragon GSR / Vulkan subsampling).
    pub render_scale_pct: u8,
    /// Offload neural IK / motion-matching inference to NPU/ANE when GPU is saturated.
    pub offload_ai_to_npu: bool,
}

/// Hysteresis-guarded adaptive runtime controller (contextual step controller) that protects
/// 0.1%-low frametimes under mobile thermal drift without oscillation.
#[derive(Copy, Clone, Debug)]
pub struct AdaptiveRuntimeRouter {
    tier: u8,
    cooldown_windows: u8,
    stable_windows: u8,
}

impl Default for AdaptiveRuntimeRouter {
    fn default() -> Self {
        Self::new()
    }
}

impl AdaptiveRuntimeRouter {
    pub const fn new() -> Self {
        Self {
            tier: 3,
            cooldown_windows: 0,
            stable_windows: 0,
        }
    }

    pub fn update(&mut self, hw: &HardwareProfile, tel: RuntimeTelemetry) -> AdaptiveBudget {
        let budget = tel.target_budget_ms.max(1.0);
        let load_ratio = tel.frametime_p999_ms / budget;

        if self.cooldown_windows > 0 {
            self.cooldown_windows -= 1;
        }

        // Fast shed on thermal spike or impending 0.1%-low budget breach (> 92% of budget)
        if (tel.thermal_pressure >= 0.75 || load_ratio > 0.92) && self.tier > 0 {
            self.tier -= 1;
            self.stable_windows = 0;
            self.cooldown_windows = 3;
        } else if self.cooldown_windows == 0 && tel.thermal_pressure < 0.45 && load_ratio < 0.72 {
            // Slow recovery (requires 4 consecutive cool windows) to eliminate oscillation
            self.stable_windows = self.stable_windows.saturating_add(1);
            if self.stable_windows >= 4 && self.tier < 3 {
                self.tier += 1;
                self.stable_windows = 0;
                self.cooldown_windows = 4;
            }
        } else {
            self.stable_windows = 0;
        }

        let (ai_rollout_worlds, render_scale_pct) = match self.tier {
            3 => (128, 100),
            2 => (64, 90),
            1 => (32, 80),
            _ => (16, 70),
        };

        // On unified-memory mobile SoCs, offload neural IK/pose inference off the GPU when load > 75%
        let offload_ai_to_npu = hw.unified_memory && (load_ratio > 0.75 || self.tier <= 2);

        AdaptiveBudget {
            quality_tier: self.tier,
            ai_rollout_worlds,
            render_scale_pct,
            offload_ai_to_npu,
        }
    }
}
