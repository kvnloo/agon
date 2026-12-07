// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Agon Cross-Play Hardware Negotiation (`negotiate_match_sim_hz`).
//
// Keeps exact mathematical parity with `crates/agon/src/hardware.rs`:
//   - HardwareProfile::recommended_sim_hz(display_hz)
//   - negotiate_match_sim_hz(hw_a, display_a_hz, hw_b, display_b_hz)
//
// Both peers simulate at the highest mutually-sustainable canonical `sim_hz`
// (preserving 100% bit-exact Q32.32 FNV-1a rollback hashes across heterogeneous
// CPUs, ISAs, and displays) while each client still renders framelessly at its
// native display rate via Cubic Hermite C¹ interpolation.

package protocol

import "math"

// SportId enumerates all 11 Agon sports (matching `crates/agon/src/sports.rs`).
const (
	SportTennisITF         uint8 = 0
	SportPickleball2026    uint8 = 1
	SportSoccerFIFA        uint8 = 2
	SportFootballNFL       uint8 = 3
	SportBasketballNBAFIBA uint8 = 4
	SportPadelFIP          uint8 = 5
	SportTableTennisITTF   uint8 = 6
	SportVolleyballFIVB    uint8 = 7
	SportBadmintonBWF      uint8 = 8
	SportBaseballMLB       uint8 = 9
	SportGolfUSGA          uint8 = 10
	SportCount             uint8 = 11
)

// SurfaceDefault selects the canonical default surface for the chosen sport.
const SurfaceDefault uint8 = 255

// Canonical simulation clock bounds (matching `crates/agon/src/hardware.rs`).
const (
	MinCanonicalSimHz uint32 = 240
	MaxCanonicalSimHz uint32 = 10_000
	MinDisplayHz      uint32 = 60
)

// ArchID constants matching `crates/agon/src/hardware.rs`.
const (
	ArchUnknown uint8 = 0
	ArchAArch64 uint8 = 1
	ArchX86_64  uint8 = 2
	ArchWasm32  uint8 = 3
)

// SimdTier constants matching `crates/agon/src/hardware.rs`.
const (
	SimdScalar         uint8 = 0
	SimdWasmSimd128    uint8 = 1
	SimdArmNeon        uint8 = 2
	SimdArmNeonDotProd uint8 = 3
	SimdX86Avx2Fma     uint8 = 4
	SimdX86Avx512      uint8 = 5
)

// AcceleratorKind constants matching `crates/agon/src/hardware.rs`.
const (
	AccelNone          uint8 = 0
	AccelAppleMetal    uint8 = 1
	AccelVulkanCompute uint8 = 2
	AccelNvidiaCuda    uint8 = 3
	AccelAmdRocm       uint8 = 4
	AccelWebGPU        uint8 = 5
)

// HardwareProfile mirrors `AgonHardwareProfile` (`crates/agon/include/agon.h`).
type HardwareProfile struct {
	ArchID           uint8  `json:"arch_id"`
	SimdTier         uint8  `json:"simd_tier"`
	Accelerator      uint8  `json:"accelerator"`
	UnifiedMemory    bool   `json:"unified_memory"`
	LogicalCores     uint16 `json:"logical_cores"`
	CacheLineBytes   uint16 `json:"cache_line_bytes"`
	PreferredSoaTile uint16 `json:"preferred_soa_tile"`
}

// PeerCapability bundles a peer's HardwareProfile and display refresh rate.
type PeerCapability struct {
	Hardware  HardwareProfile `json:"hardware"`
	DisplayHz uint32          `json:"display_hz"`
}

// RecommendedSimHz matches `HardwareProfile::recommended_sim_hz` in
// `crates/agon/src/hardware.rs` bit-for-bit, including saturating uint32 math.
func (hw HardwareProfile) RecommendedSimHz(targetDisplayHz uint32) uint32 {
	disp := targetDisplayHz
	if disp < MinDisplayHz {
		disp = MinDisplayHz
	}
	var desired uint32
	if disp > math.MaxUint32/2 {
		desired = math.MaxUint32
	} else {
		desired = disp * 2
	}
	floor := desired
	if floor < MinCanonicalSimHz {
		floor = MinCanonicalSimHz
	}

	var capHz uint32
	switch {
	case hw.LogicalCores >= 16:
		capHz = MaxCanonicalSimHz
	case hw.LogicalCores >= 8:
		capHz = 2_400
	default:
		capHz = 480
	}

	if floor > capHz {
		return capHz
	}
	return floor
}

// NegotiateMatchSimHz matches `negotiate_match_sim_hz` in
// `crates/agon/src/hardware.rs` bit-for-bit.
func NegotiateMatchSimHz(
	hwA HardwareProfile,
	displayA uint32,
	hwB HardwareProfile,
	displayB uint32,
) uint32 {
	a := hwA.RecommendedSimHz(displayA)
	b := hwB.RecommendedSimHz(displayB)
	chosen := a
	if b < chosen {
		chosen = b
	}
	if chosen < MinCanonicalSimHz {
		return MinCanonicalSimHz
	}
	return chosen
}

// NegotiateMultiPeerSimHz generalizes NegotiateMatchSimHz across N >= 1 peers,
// selecting the highest simulation rate mutually sustainable by every peer.
func NegotiateMultiPeerSimHz(peers []PeerCapability) uint32 {
	if len(peers) == 0 {
		return MinCanonicalSimHz
	}
	chosen := peers[0].Hardware.RecommendedSimHz(peers[0].DisplayHz)
	for i := 1; i < len(peers); i++ {
		hz := peers[i].Hardware.RecommendedSimHz(peers[i].DisplayHz)
		if hz < chosen {
			chosen = hz
		}
	}
	if chosen < MinCanonicalSimHz {
		return MinCanonicalSimHz
	}
	return chosen
}

// RecommendedRollbackWindow picks a deterministic GGPO ring-buffer window
// matching Agon's `DEFAULT_ROLLBACK_WINDOW` (16), `HIGH_RATE_ROLLBACK_WINDOW`
// (32), and `ULTRA_RATE_ROLLBACK_WINDOW` (64).
func RecommendedRollbackWindow(simHz uint32) uint16 {
	switch {
	case simHz <= 60:
		return 16
	case simHz <= 480:
		return 32
	default:
		return 64
	}
}

// SportName returns the canonical Agon sport slug for telemetry and logs.
func SportName(sportID uint8) string {
	switch sportID {
	case SportTennisITF:
		return "tennis_itf"
	case SportPickleball2026:
		return "pickleball_usapa_2026"
	case SportSoccerFIFA:
		return "soccer_fifa"
	case SportFootballNFL:
		return "football_nfl"
	case SportBasketballNBAFIBA:
		return "basketball_nba_fiba"
	case SportPadelFIP:
		return "padel_fip"
	case SportTableTennisITTF:
		return "table_tennis_ittf"
	case SportVolleyballFIVB:
		return "volleyball_fivb"
	case SportBadmintonBWF:
		return "badminton_bwf"
	case SportBaseballMLB:
		return "baseball_mlb"
	case SportGolfUSGA:
		return "golf_usga"
	default:
		return "unknown"
	}
}

// TeamMasks computes bitmasks `(maskTeam0, maskTeam1)` for `athletesPerTeam` in `1..=11`.
func TeamMasks(athletesPerTeam uint8) (uint32, uint32) {
	p := athletesPerTeam
	if p < 1 {
		p = 1
	}
	if p > 11 {
		p = 11
	}
	team0 := (uint32(1) << p) - 1
	team1 := team0 << p
	return team0, team1
}
