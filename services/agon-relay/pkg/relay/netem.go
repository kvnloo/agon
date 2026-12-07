// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Optional deterministic network impairment (jitter, out-of-order delay, and
// packet loss) for live localhost GGPO rollback torture testing.
//
// Disabled by default (zero overhead when DropPct == 0 && MaxJitterMs == 0).

package relay

import (
	"sync"
	"time"
)

// FaultProfile configures optional relay-side packet drop and latency jitter.
type FaultProfile struct {
	DropPct     int    // 0..100 probability of dropping a forwarded InputBundle
	MaxJitterMs int    // 0..500 maximum artificial delay in milliseconds (creates out-of-order arrivals)
	Seed        uint64 // Deterministic SplitMix64 seed (defaults to 0xA6012026 if 0)
}

func (f FaultProfile) Enabled() bool {
	return f.DropPct > 0 || f.MaxJitterMs > 0
}

// netemEngine provides deterministic thread-safe SplitMix64 drop/jitter decisions.
type netemEngine struct {
	profile FaultProfile
	mu      sync.Mutex
	state   uint64
}

func newNetemEngine(p FaultProfile) *netemEngine {
	seed := p.Seed
	if seed == 0 {
		seed = 0xA601_2026_1207
	}
	return &netemEngine{
		profile: p,
		state:   seed,
	}
}

func (n *netemEngine) nextUint64() uint64 {
	n.mu.Lock()
	n.state += 0x9e3779b97f4a7c15
	z := n.state
	n.mu.Unlock()
	z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9
	z = (z ^ (z >> 27)) * 0x94d049bb133111eb
	return z ^ (z >> 31)
}

// Decide returns `(drop, delay)` for one forwarded InputBundle.
func (n *netemEngine) Decide() (bool, time.Duration) {
	if !n.profile.Enabled() {
		return false, 0
	}
	r := n.nextUint64()
	if n.profile.DropPct > 0 && int(r%100) < n.profile.DropPct {
		return true, 0
	}
	if n.profile.MaxJitterMs <= 0 {
		return false, 0
	}
	// Uniform microsecond delay in [1ms, MaxJitterMs] to naturally induce reordering.
	maxUs := uint64(n.profile.MaxJitterMs) * 1000
	delayUs := 1000 + (n.nextUint64() % maxUs)
	return false, time.Duration(delayUs) * time.Microsecond
}
