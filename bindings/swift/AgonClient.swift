// Native iOS / macOS Swift wrapper for Agon (`agon.h` + `libagon.a` via Swift bridging header).
// Pair with `CAMetalDisplayLink` (120 Hz ProMotion) and `agon_world_eval_continuous` for frameless motion.

import Foundation

public final class AgonWorldClient {
    private var handle: OpaquePointer?
    public let simHz: UInt32
    private var accumulator: Double = 0.0

    public init(sportId: UInt8 = 0, surfaceId: UInt8 = 255, seed: UInt64 = 1, displayHz: UInt32 = 120) {
        let hw = agon_hardware_detect()
        self.simHz = agon_recommended_sim_hz(hw, displayHz)
        self.handle = agon_world_new_with_hz(sportId, surfaceId, seed, self.simHz)
    }

    deinit {
        if let h = handle {
            agon_world_free(h)
        }
    }

    public func stepFrameless(frameDt: Double) -> (pos: (Double, Double, Double), vel: (Double, Double, Double), hash: UInt64) {
        guard let h = handle else { return ((0, 0, 0), (0, 0, 0), 0) }
        let dt = 1.0 / Double(simHz)
        accumulator += min(max(frameDt, 0.0), 0.1)
        var steps: UInt32 = 0
        while accumulator >= dt && steps < 16 {
            _ = agon_world_step(h, 1)
            accumulator -= dt
            steps += 1
        }
        var p = [Double](repeating: 0, count: 3)
        var v = [Double](repeating: 0, count: 3)
        agon_world_eval_continuous(h, accumulator / dt, &p, &v)
        return ((p[0], p[1], p[2]), (v[0], v[1], v[2]), agon_world_state_hash(h))
    }
}
