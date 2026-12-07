//! Deterministic GGPO-style Rollback Ring Buffer (`RollbackSession`).
//!
//! Designed for zero-allocation online cross-play over jittery/lossy UDP and WebSocket links:
//! - Fixed-capacity ring buffer (`DEFAULT_ROLLBACK_WINDOW = 16`, or `32`/`64` for 240–1000 Hz)
//!   storing exact `WorldState` snapshots and per-frame `[AthleteInput; MAX_ATHLETES]`.
//! - Standard GGPO input prediction (repeat last confirmed input per remote athlete) plus
//!   future-frame buffering for out-of-order / early-arriving remote packets.
//! - Bit-exact rollback & deterministic resimulation on any misprediction, with O(1)
//!   confirmed-frame FNV-1a 64-bit desync detection (`confirmed_state_hash`).
//! - Zero heap allocations after session construction.

use crate::physics::{
    AthleteInput, MAX_ATHLETES, WorldObservation, WorldState, step_world, world_state_hash,
};

/// Default compact rollback window: 16 frames (`266 ms` at 60 Hz, `66.7 ms` at 240 Hz).
pub const DEFAULT_ROLLBACK_WINDOW: usize = 16;

/// High-rate rollback window: 32 frames (`133.3 ms` at 240 Hz, ideal for 100 ms internet jitter).
pub const HIGH_RATE_ROLLBACK_WINDOW: usize = 32;

/// Ultra-rate rollback window: 64 frames (`32 ms` at 2,000 Hz, `133 ms` at 480 Hz).
pub const ULTRA_RATE_ROLLBACK_WINDOW: usize = 64;

/// Outcome of delivering a single confirmed remote athlete input to `RollbackSession`.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum RollbackEvent {
    /// Input arrived ahead of `current_frame` and was buffered for immediate use when reached.
    BufferedFuture,
    /// Duplicate already-confirmed identical input; ignored safely.
    Duplicate,
    /// Remote input matched our predicted input; no rollback required.
    PredictionMatched,
    /// Remote input disagreed with prediction; restored `to_frame` and resimulated to `from_frame`.
    RolledBack {
        from_frame: u64,
        to_frame: u64,
        resimulated_ticks: u32,
    },
    /// Packet arrived older than the rollback ring window (or invalid athlete index).
    OutOfWindow,
}

/// Telemetry counters for network diagnostics, jitter tuning, and automated torture tests.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct RollbackStats {
    pub current_frame: u64,
    pub confirmed_frame: u64,
    pub total_ticks_advanced: u64,
    pub total_rollbacks: u64,
    pub total_resimulated_ticks: u64,
    pub max_rollback_depth: u32,
    pub predictions_matched: u64,
    pub mispredictions: u64,
    pub stale_packets_ignored: u64,
    pub window_overflows: u64,
}

/// Output of advancing the local simulation by one frame.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct RollbackStepResult {
    pub frame: u64,
    pub confirmed_frame: u64,
    pub state_hash: u64,
    pub observation: WorldObservation,
}

#[derive(Clone, Debug)]
struct FrameSlot {
    valid: bool,
    frame: u64,
    snapshot: WorldState,
    snapshot_hash: u64,
    inputs: [AthleteInput; MAX_ATHLETES],
    confirmed_mask: u32,
}

#[derive(Clone, Debug)]
struct FutureInputSlot {
    valid: bool,
    frame: u64,
    inputs: [AthleteInput; MAX_ATHLETES],
    confirmed_mask: u32,
}

impl FutureInputSlot {
    fn empty() -> Self {
        Self {
            valid: false,
            frame: 0,
            inputs: [AthleteInput::default(); MAX_ATHLETES],
            confirmed_mask: 0,
        }
    }
}

/// Zero-allocation deterministic GGPO rollback session over a fixed `WINDOW`-frame ring buffer.
///
/// Works for 1v1, 2v2, 5v5 Basketball, and 11v11 Soccer/Football (`MAX_ATHLETES = 22`).
#[derive(Clone, Debug)]
pub struct RollbackSession<const WINDOW: usize = DEFAULT_ROLLBACK_WINDOW> {
    world: WorldState,
    current_frame: u64,
    confirmed_frame: u64,
    active_count: usize,
    active_mask: u32,
    local_mask: u32,
    ring: [FrameSlot; WINDOW],
    future: [FutureInputSlot; WINDOW],
    last_confirmed_inputs: [AthleteInput; MAX_ATHLETES],
    last_confirmed_frame_by_athlete: [i64; MAX_ATHLETES],
    stats: RollbackStats,
}

impl<const WINDOW: usize> RollbackSession<WINDOW> {
    /// Construct a new rollback session directly on the heap (`Box`) to keep stack frames tiny.
    ///
    /// `local_mask` specifies which athlete indices (`0..world.active_athlete_count`) are owned
    /// locally (e.g. `1 << 0` for P1 in 1v1, `0x001F` for Team 0 in 5v5, `0x07FF` for Team 0 in 11v11).
    pub fn new_boxed(world: WorldState, local_mask: u32) -> Box<Self> {
        assert!(WINDOW >= 2, "Rollback window must be at least 2 frames");
        let active_count = (world.active_athlete_count as usize).clamp(1, MAX_ATHLETES);
        let active_mask = mask_for_count(active_count);
        let start_frame = world.tick;
        let start_hash = world_state_hash(&world);

        let ring = core::array::from_fn(|_| FrameSlot {
            valid: false,
            frame: 0,
            snapshot: world.clone(),
            snapshot_hash: start_hash,
            inputs: [AthleteInput::default(); MAX_ATHLETES],
            confirmed_mask: 0,
        });
        let future = core::array::from_fn(|_| FutureInputSlot::empty());

        Box::new(Self {
            world,
            current_frame: start_frame,
            confirmed_frame: start_frame,
            active_count,
            active_mask,
            local_mask: local_mask & active_mask,
            ring,
            future,
            last_confirmed_inputs: [AthleteInput::default(); MAX_ATHLETES],
            last_confirmed_frame_by_athlete: [-1; MAX_ATHLETES],
            stats: RollbackStats {
                current_frame: start_frame,
                confirmed_frame: start_frame,
                ..RollbackStats::default()
            },
        })
    }

    /// Construct a rollback session by value (prefer [`Self::new_boxed`] for large `WINDOW`).
    pub fn new(world: WorldState, local_mask: u32) -> Self {
        *Self::new_boxed(world, local_mask)
    }

    #[inline]
    pub fn world(&self) -> &WorldState {
        &self.world
    }

    #[inline]
    pub fn current_frame(&self) -> u64 {
        self.current_frame
    }

    #[inline]
    pub fn confirmed_frame(&self) -> u64 {
        self.confirmed_frame
    }

    #[inline]
    pub fn state_hash(&self) -> u64 {
        world_state_hash(&self.world)
    }

    #[inline]
    pub fn stats(&self) -> RollbackStats {
        let mut s = self.stats;
        s.current_frame = self.current_frame;
        s.confirmed_frame = self.confirmed_frame;
        s
    }

    /// Return `(confirmed_frame, fnv1a_hash)` for O(1) peer-to-peer desync detection.
    ///
    /// Every peer that has confirmed all inputs up to frame `F` is mathematically guaranteed
    /// to compute the exact same 64-bit hash at frame `F`.
    pub fn confirmed_state_hash(&self) -> (u64, u64) {
        if self.confirmed_frame >= self.current_frame {
            return (self.current_frame, world_state_hash(&self.world));
        }
        let slot = &self.ring[(self.confirmed_frame as usize) % WINDOW];
        if slot.valid && slot.frame == self.confirmed_frame {
            (self.confirmed_frame, slot.snapshot_hash)
        } else {
            (self.current_frame, world_state_hash(&self.world))
        }
    }

    /// Return the exact deterministic state hash for any frame `f` still inside the ring window
    /// (or `current_frame`). Ideal for periodic desync verification checkpoints.
    pub fn state_hash_at_frame(&self, frame: u64) -> Option<u64> {
        if frame == self.current_frame {
            return Some(world_state_hash(&self.world));
        }
        if frame > self.current_frame {
            return None;
        }
        let slot = &self.ring[(frame as usize) % WINDOW];
        if slot.valid && slot.frame == frame {
            Some(slot.snapshot_hash)
        } else {
            None
        }
    }

    /// Advance the simulation by one tick with local athlete inputs, predicting any unconfirmed
    /// remote athletes by repeating their latest confirmed input. Zero heap allocations.
    pub fn advance_local(&mut self, local_inputs: &[(u8, AthleteInput)]) -> RollbackStepResult {
        let f = self.current_frame;
        let idx_slot = (f as usize) % WINDOW;

        // 1. Capture exact pre-step snapshot in the ring buffer (reusing existing struct memory).
        let snap_hash = world_state_hash(&self.world);
        {
            let slot = &mut self.ring[idx_slot];
            slot.valid = true;
            slot.frame = f;
            slot.snapshot.clone_from(&self.world);
            slot.snapshot_hash = snap_hash;
            slot.inputs = self.last_confirmed_inputs;
            slot.confirmed_mask = 0;

            // 2. Apply any already-buffered confirmed remote inputs for tick `f`.
            let fut = &mut self.future[idx_slot];
            if fut.valid && fut.frame == f {
                for a_idx in 0..self.active_count {
                    let bit = 1u32 << a_idx;
                    if (fut.confirmed_mask & bit) != 0 {
                        slot.inputs[a_idx] = fut.inputs[a_idx];
                        slot.confirmed_mask |= bit;
                        if (f as i64) >= self.last_confirmed_frame_by_athlete[a_idx] {
                            self.last_confirmed_inputs[a_idx] = fut.inputs[a_idx];
                            self.last_confirmed_frame_by_athlete[a_idx] = f as i64;
                        }
                    }
                }
                fut.valid = false;
                fut.confirmed_mask = 0;
            }

            // 3. Default locally-owned athletes to neutral, then apply authoritative `local_inputs`.
            for a_idx in 0..self.active_count {
                let bit = 1u32 << a_idx;
                if (self.local_mask & bit) != 0 {
                    slot.inputs[a_idx] = AthleteInput::default();
                    slot.confirmed_mask |= bit;
                }
            }
            for &(athlete_idx, inp) in local_inputs {
                let a = athlete_idx as usize;
                if a < self.active_count {
                    let bit = 1u32 << a;
                    slot.inputs[a] = inp;
                    slot.confirmed_mask |= bit;
                    if (f as i64) >= self.last_confirmed_frame_by_athlete[a] {
                        self.last_confirmed_inputs[a] = inp;
                        self.last_confirmed_frame_by_athlete[a] = f as i64;
                    }
                }
            }
        }

        // 4. Step the authoritative Q32.32 physics kernel forward one tick.
        let obs = step_world(&mut self.world, &self.ring[idx_slot].inputs);
        self.current_frame += 1;
        self.stats.total_ticks_advanced += 1;
        self.advance_confirmed_cursor();

        RollbackStepResult {
            frame: self.current_frame,
            confirmed_frame: self.confirmed_frame,
            state_hash: world_state_hash(&self.world),
            observation: obs,
        }
    }

    /// Deliver one confirmed remote athlete input for simulation tick `frame`.
    ///
    /// If `frame < current_frame` and the received input differs from the predicted input that
    /// was simulated, immediately restores the ring-buffer snapshot at `frame`, propagates the
    /// updated prediction across unconfirmed subsequent frames, and resimulates deterministically
    /// back to `current_frame`.
    pub fn receive_remote_input(
        &mut self,
        frame: u64,
        athlete_idx: u8,
        input: AthleteInput,
    ) -> RollbackEvent {
        let a = athlete_idx as usize;
        if a >= self.active_count {
            self.stats.stale_packets_ignored += 1;
            return RollbackEvent::OutOfWindow;
        }
        let bit = 1u32 << a;

        // Future packet (remote peer is ahead of local clock): buffer cleanly without rollback.
        if frame >= self.current_frame {
            if frame >= self.current_frame + (WINDOW as u64) {
                self.stats.stale_packets_ignored += 1;
                return RollbackEvent::OutOfWindow;
            }
            let fut = &mut self.future[(frame as usize) % WINDOW];
            if !fut.valid || fut.frame != frame {
                fut.valid = true;
                fut.frame = frame;
                fut.confirmed_mask = 0;
            }
            fut.inputs[a] = input;
            fut.confirmed_mask |= bit;
            return RollbackEvent::BufferedFuture;
        }

        // Redundant re-delivery of an already-confirmed frame (normal for sliding-window GGPO UDP).
        if frame < self.confirmed_frame {
            self.stats.stale_packets_ignored += 1;
            return RollbackEvent::Duplicate;
        }

        // Unconfirmed past packet: verify it still resides inside the ring buffer window.
        let oldest_kept = self.current_frame.saturating_sub(WINDOW as u64);
        if frame < oldest_kept {
            self.stats.window_overflows += 1;
            return RollbackEvent::OutOfWindow;
        }

        // Update latest confirmed input baseline for future prediction.
        if (frame as i64) >= self.last_confirmed_frame_by_athlete[a] {
            self.last_confirmed_inputs[a] = input;
            self.last_confirmed_frame_by_athlete[a] = frame as i64;
        }

        let slot_idx = (frame as usize) % WINDOW;
        let slot = &mut self.ring[slot_idx];
        if !slot.valid || slot.frame != frame {
            self.stats.window_overflows += 1;
            return RollbackEvent::OutOfWindow;
        }

        if (slot.confirmed_mask & bit) != 0 {
            if slot.inputs[a] == input {
                self.stats.stale_packets_ignored += 1;
                return RollbackEvent::Duplicate;
            }
        }

        let matched = slot.inputs[a] == input;
        slot.confirmed_mask |= bit;

        if matched {
            self.stats.predictions_matched += 1;
            self.advance_confirmed_cursor();
            return RollbackEvent::PredictionMatched;
        }

        // Misprediction detected: patch tick `frame` and re-predict subsequent unconfirmed ticks.
        slot.inputs[a] = input;
        for k in (frame + 1)..self.current_frame {
            let s = &mut self.ring[(k as usize) % WINDOW];
            if !s.valid || s.frame != k || (s.confirmed_mask & bit) != 0 {
                break;
            }
            s.inputs[a] = input;
        }

        // Restore exact pre-step snapshot at `frame` and resimulate cleanly up to `current_frame`.
        let depth = (self.current_frame - frame) as u32;
        self.world.clone_from(&self.ring[slot_idx].snapshot);
        for k in frame..self.current_frame {
            let k_idx = (k as usize) % WINDOW;
            if k > frame {
                let h = world_state_hash(&self.world);
                let s = &mut self.ring[k_idx];
                s.snapshot.clone_from(&self.world);
                s.snapshot_hash = h;
            }
            step_world(&mut self.world, &self.ring[k_idx].inputs);
        }

        self.stats.mispredictions += 1;
        self.stats.total_rollbacks += 1;
        self.stats.total_resimulated_ticks += depth as u64;
        if depth > self.stats.max_rollback_depth {
            self.stats.max_rollback_depth = depth;
        }
        self.advance_confirmed_cursor();

        RollbackEvent::RolledBack {
            from_frame: self.current_frame,
            to_frame: frame,
            resimulated_ticks: depth,
        }
    }

    /// Advance `confirmed_frame` across every contiguous frame whose active athletes are all confirmed.
    fn advance_confirmed_cursor(&mut self) {
        while self.confirmed_frame < self.current_frame {
            let oldest_kept = self.current_frame.saturating_sub(WINDOW as u64);
            if self.confirmed_frame < oldest_kept {
                self.confirmed_frame = oldest_kept;
                continue;
            }
            let slot = &self.ring[(self.confirmed_frame as usize) % WINDOW];
            if slot.valid
                && slot.frame == self.confirmed_frame
                && (slot.confirmed_mask & self.active_mask) == self.active_mask
            {
                self.confirmed_frame += 1;
            } else {
                break;
            }
        }
    }
}

#[inline]
const fn mask_for_count(count: usize) -> u32 {
    if count >= 32 {
        u32::MAX
    } else {
        (1u32 << count) - 1
    }
}
