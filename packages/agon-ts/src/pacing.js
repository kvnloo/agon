// Zero-allocation fixed-timestep accumulator and frametime ring buffer.
// Self-contained zero-dependency pacing helpers for 120 Hz / 240 Hz loops.

export class FrametimeRingBuffer {
  /**
   * @param {{ capacity?: number, budgetMs?: number }} [opts]
   */
  constructor(opts = {}) {
    this.capacity = opts.capacity || 4096;
    this.budgetMs = opts.budgetMs || 1000 / 120;
    this.samples = new Float64Array(this.capacity);
    this.index = 0;
    this.count = 0;
  }

  /** @param {number} dtMs */
  push(dtMs) {
    this.samples[this.index] = dtMs;
    this.index = (this.index + 1) % this.capacity;
    if (this.count < this.capacity) this.count++;
  }

  reset() {
    this.index = 0;
    this.count = 0;
  }
}

export class FixedStepLoop {
  /**
   * @param {{ stepHz?: number, maxSubsteps?: number, ring?: FrametimeRingBuffer | null }} [opts]
   */
  constructor(opts = {}) {
    this.stepHz = opts.stepHz || 240;
    this.dtSec = 1 / this.stepHz;
    this.dtMs = 1000 / this.stepHz;
    this.maxSubsteps = opts.maxSubsteps || 8;
    this.ring = opts.ring || null;
    this.accumulatorMs = 0;
    this.alpha = 0;
  }

  /**
   * Advance the deterministic accumulator with zero heap allocations.
   * @param {number} frameDtMs
   * @param {(dtSec: number) => void} stepFn
   * @returns {number} substeps executed
   */
  update(frameDtMs, stepFn) {
    const clampedMs = frameDtMs > 100 ? 100 : frameDtMs < 0 ? 0 : frameDtMs;
    if (this.ring) this.ring.push(clampedMs);
    this.accumulatorMs += clampedMs;
    let steps = 0;
    while (this.accumulatorMs >= this.dtMs && steps < this.maxSubsteps) {
      stepFn(this.dtSec);
      this.accumulatorMs -= this.dtMs;
      steps++;
    }
    if (this.accumulatorMs > this.dtMs * this.maxSubsteps) {
      this.accumulatorMs = 0;
    }
    this.alpha = this.accumulatorMs / this.dtMs;
    return steps;
  }
}
