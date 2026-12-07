// SPDX-License-Identifier: AGPL-3.0-or-later

package protocol

import (
	"math"
	"testing"
)

func TestNegotiateMatchSimHzParityWithRustKernel(t *testing.T) {
	rig2036 := HardwareProfile{
		ArchID:           ArchX86_64,
		SimdTier:         SimdX86Avx512,
		Accelerator:      AccelNvidiaCuda,
		UnifiedMemory:    false,
		LogicalCores:     64,
		CacheLineBytes:   64,
		PreferredSoaTile: 64,
	}
	studioM5 := HardwareProfile{
		ArchID:           ArchAArch64,
		SimdTier:         SimdArmNeonDotProd,
		Accelerator:      AccelAppleMetal,
		UnifiedMemory:    true,
		LogicalCores:     18,
		CacheLineBytes:   128,
		PreferredSoaTile: 32,
	}
	phone2026 := HardwareProfile{
		ArchID:           ArchAArch64,
		SimdTier:         SimdArmNeonDotProd,
		Accelerator:      AccelVulkanCompute,
		UnifiedMemory:    true,
		LogicalCores:     8,
		CacheLineBytes:   64,
		PreferredSoaTile: 32,
	}
	lowPowerTablet := HardwareProfile{
		ArchID:           ArchAArch64,
		SimdTier:         SimdArmNeon,
		Accelerator:      AccelVulkanCompute,
		UnifiedMemory:    true,
		LogicalCores:     4,
		CacheLineBytes:   64,
		PreferredSoaTile: 16,
	}
	wasmBrowser := HardwareProfile{
		ArchID:           ArchWasm32,
		SimdTier:         SimdWasmSimd128,
		Accelerator:      AccelWebGPU,
		UnifiedMemory:    false,
		LogicalCores:     4,
		CacheLineBytes:   64,
		PreferredSoaTile: 16,
	}

	// Single-device recommendations matching crates/agon/tests/frameless_clock.rs.
	singleCases := []struct {
		name string
		hw   HardwareProfile
		disp uint32
		want uint32
	}{
		{"2036_8k_1000hz_rig", rig2036, 1000, 2000},
		{"2036_8k_6000hz_cap_10khz", rig2036, 6000, 10000},
		{"studio_m5_240hz", studioM5, 240, 480},
		{"studio_m5_1000hz", studioM5, 1000, 2000},
		{"phone_120hz", phone2026, 120, 240},
		{"phone_60hz_floored_240", phone2026, 60, 240},
		{"phone_30hz_floored_240", phone2026, 30, 240},
		{"phone_1440hz_capped_2400", phone2026, 1440, 2400},
		{"tablet_4core_1000hz_capped_480", lowPowerTablet, 1000, 480},
		{"wasm_browser_120hz", wasmBrowser, 120, 240},
		{"wasm_browser_240hz", wasmBrowser, 240, 480},
		{"overflow_u32_max_saturates_to_cap", rig2036, math.MaxUint32, 10000},
	}
	for _, tc := range singleCases {
		t.Run(tc.name, func(t *testing.T) {
			if got := tc.hw.RecommendedSimHz(tc.disp); got != tc.want {
				t.Fatalf("RecommendedSimHz(%d) = %d, want %d", tc.disp, got, tc.want)
			}
		})
	}

	// Cross-play pair negotiations.
	pairCases := []struct {
		name  string
		hwA   HardwareProfile
		dispA uint32
		hwB   HardwareProfile
		dispB uint32
		want  uint32
	}{
		{"rig1000_vs_phone120", rig2036, 1000, phone2026, 120, 240},
		{"phone120_vs_rig1000_symmetric", phone2026, 120, rig2036, 1000, 240},
		{"rig1000_vs_rig1000", rig2036, 1000, rig2036, 1000, 2000},
		{"studio240_vs_wasm240", studioM5, 240, wasmBrowser, 240, 480},
		{"studio1000_vs_tablet1000", studioM5, 1000, lowPowerTablet, 1000, 480},
		{"rig6000_vs_studio6000", rig2036, 6000, studioM5, 6000, 10000},
		{"rig6000_vs_phone2000", rig2036, 6000, phone2026, 2000, 2400},
	}
	for _, tc := range pairCases {
		t.Run(tc.name, func(t *testing.T) {
			got := NegotiateMatchSimHz(tc.hwA, tc.dispA, tc.hwB, tc.dispB)
			if got != tc.want {
				t.Fatalf("NegotiateMatchSimHz = %d, want %d", got, tc.want)
			}
		})
	}

	// Multi-peer generalization (e.g. 2v2 doubles with mixed devices).
	multi := NegotiateMultiPeerSimHz([]PeerCapability{
		{Hardware: rig2036, DisplayHz: 1000},
		{Hardware: studioM5, DisplayHz: 240},
		{Hardware: phone2026, DisplayHz: 240},
		{Hardware: wasmBrowser, DisplayHz: 120},
	})
	if multi != 240 {
		t.Fatalf("NegotiateMultiPeerSimHz = %d, want 240", multi)
	}
}

func TestTeamMasksAndRollbackWindow(t *testing.T) {
	m0, m1 := TeamMasks(1)
	if m0 != 0x1 || m1 != 0x2 {
		t.Fatalf("1v1 masks = (%#x, %#x), want (0x1, 0x2)", m0, m1)
	}
	m0, m1 = TeamMasks(5)
	if m0 != 0x1F || m1 != 0x3E0 {
		t.Fatalf("5v5 masks = (%#x, %#x), want (0x1f, 0x3e0)", m0, m1)
	}
	m0, m1 = TeamMasks(11)
	if m0 != 0x7FF || m1 != 0x3FF800 {
		t.Fatalf("11v11 masks = (%#x, %#x), want (0x7ff, 0x3ff800)", m0, m1)
	}
	if RecommendedRollbackWindow(60) != 16 ||
		RecommendedRollbackWindow(240) != 32 ||
		RecommendedRollbackWindow(480) != 32 ||
		RecommendedRollbackWindow(2000) != 64 {
		t.Fatalf("unexpected rollback window tiers")
	}
}
