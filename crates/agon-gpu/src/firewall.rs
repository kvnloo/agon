//! Strict Determinism Firewall guarding non-authoritative FP32 GPU batch execution.
//!
//! Agon separates two fundamentally different compute regimes:
//! 1. **Authoritative Match & Rollback Simulation** (`require_bit_exact_rollback == true`):
//!    MUST execute exclusively on bit-exact Q32.32 fixed-point backends (`ScalarQ32`, `CpuSoaSimd`,
//!    `CpuParallelSoa`, or `agon-wasm` SIMD128). FP32 GPU compute is strictly forbidden because
//!    transcendentals, FMA contraction, and subnormal handling vary across GPU vendors.
//! 2. **Non-Authoritative Massively Parallel Rollouts** (`require_bit_exact_rollback == false`):
//!    RL self-play, player-twin parameter search, and Monte-Carlo shot-value evaluation may execute
//!    on FP32 GPU compute (Apple Metal, Vulkan SPIR-V, NVIDIA CUDA, WebGPU) with bounded trajectory
//!    accuracy against the Q32.32 oracle.
//!
//! This module makes violating the Determinism Firewall impossible to bypass accidentally:
//! every GPU dispatch requires a [`RolloutAuthorization`] token constructed exclusively from a
//! non-authoritative [`WorkloadRequest`].

use core::fmt;

use agon::{
    ExecutionPlan, ExecutionRoute, HardwareProfile, WorkloadRequest, select_execution_plan,
};

/// Explicit error returned when a caller attempts to violate the Determinism Firewall.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FirewallViolation {
    /// Caller set `require_bit_exact_rollback: true` while attempting FP32 GPU compute.
    RollbackRequiresBitExactQ32 {
        recommended_route: ExecutionRoute,
        world_count: u32,
        steps_per_call: u32,
    },
    /// Zero worlds or zero steps requested.
    EmptyWorkload,
}

impl fmt::Display for FirewallViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FirewallViolation::RollbackRequiresBitExactQ32 {
                recommended_route,
                world_count,
                steps_per_call,
            } => write!(
                f,
                "Determinism Firewall BLOCKED FP32 GPU offload: require_bit_exact_rollback=true \
                 (worlds={}, steps={}). Use bit-exact Q32.32 route `{}` instead.",
                world_count,
                steps_per_call,
                recommended_route.slug()
            ),
            FirewallViolation::EmptyWorkload => {
                write!(f, "GPU rollout workload must specify world_count >= 1 and steps_per_call >= 1")
            }
        }
    }
}

impl std::error::Error for FirewallViolation {}

/// Unforgeable proof witness certifying that a workload passed the Agon Determinism Firewall
/// and is explicitly marked non-authoritative (`require_bit_exact_rollback == false`).
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct RolloutAuthorization {
    world_count: u32,
    steps_per_call: u32,
    router_plan: ExecutionPlan,
}

impl RolloutAuthorization {
    /// Non-authoritative FP32 GPU batches are NEVER safe for GGPO rollback hashing.
    pub const BIT_EXACT_ROLLBACK_SAFE: bool = false;

    /// Validate `req` against the Agon Determinism Firewall for host profile `hw`.
    ///
    /// Rejects any request with `require_bit_exact_rollback == true` and returns the
    /// bit-exact CPU route recommended by [`select_execution_plan`].
    pub fn authorize(
        hw: &HardwareProfile,
        req: &WorkloadRequest,
    ) -> Result<Self, FirewallViolation> {
        if req.world_count == 0 || req.steps_per_call == 0 {
            return Err(FirewallViolation::EmptyWorkload);
        }

        let plan = select_execution_plan(hw, req);

        if req.require_bit_exact_rollback {
            return Err(FirewallViolation::RollbackRequiresBitExactQ32 {
                recommended_route: plan.route,
                world_count: req.world_count,
                steps_per_call: req.steps_per_call,
            });
        }

        Ok(Self {
            world_count: req.world_count,
            steps_per_call: req.steps_per_call,
            router_plan: plan,
        })
    }

    /// Convenience helper for explicitly constructing a non-authoritative RL / Monte-Carlo token.
    pub fn non_authoritative_rl(
        hw: &HardwareProfile,
        world_count: u32,
        steps_per_call: u32,
    ) -> Result<Self, FirewallViolation> {
        let req = WorkloadRequest {
            world_count,
            steps_per_call,
            require_bit_exact_rollback: false,
            frame_budget_us: 0,
        };
        Self::authorize(hw, &req)
    }

    #[inline]
    pub const fn world_count(&self) -> u32 {
        self.world_count
    }

    #[inline]
    pub const fn steps_per_call(&self) -> u32 {
        self.steps_per_call
    }

    /// The execution plan emitted by `agon::select_execution_plan` for this hardware & workload.
    #[inline]
    pub const fn router_plan(&self) -> ExecutionPlan {
        self.router_plan
    }

    /// True if `agon::select_execution_plan` also recommends `GpuComputeBatch` for this batch size.
    #[inline]
    pub const fn router_prefers_gpu(&self) -> bool {
        matches!(self.router_plan.route, ExecutionRoute::GpuComputeBatch)
    }
}
