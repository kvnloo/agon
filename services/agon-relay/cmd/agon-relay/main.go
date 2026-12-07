// SPDX-License-Identifier: AGPL-3.0-or-later
//
// agon-relay: Lightweight Go GGPO UDP + WebSocket cross-play relay & matchmaker.

package main

import (
	"context"
	"encoding/json"
	"flag"
	"fmt"
	"os"
	"os/signal"
	"syscall"

	"github.com/kvnloo/agon/services/agon-relay/pkg/relay"
)

func main() {
	udpAddr := flag.String("udp-addr", ":7777", "UDP listen address (use 127.0.0.1:0 for ephemeral)")
	httpAddr := flag.String("http-addr", ":8080", "HTTP/WebSocket listen address (use 127.0.0.1:0 for ephemeral)")
	inputDelay := flag.Uint("input-delay", 0, "Optional default input delay frames (0 = pure GGPO rollback)")
	fixedSeed := flag.Uint64("fixed-seed", 0, "Optional deterministic match world seed (0 = cryptographic random)")
	netemDrop := flag.Int("netem-drop-pct", 0, "Optional deterministic packet drop percentage (0..100) for torture tests")
	netemJitter := flag.Int("netem-jitter-ms", 0, "Optional deterministic max jitter in milliseconds for torture tests")
	netemSeed := flag.Uint64("netem-seed", 0, "Optional deterministic SplitMix64 seed for netem fault injection")
	printReadyJSON := flag.Bool("print-ready-json", false, "Print single-line JSON readiness announcement to stdout")
	flag.Parse()

	srv := relay.NewServer(relay.Config{
		UDPAddr:          *udpAddr,
		HTTPAddr:         *httpAddr,
		InputDelayFrames: uint16(*inputDelay),
		FixedMatchSeed:   *fixedSeed,
		Fault: relay.FaultProfile{
			DropPct:     *netemDrop,
			MaxJitterMs: *netemJitter,
			Seed:        *netemSeed,
		},
	})

	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()

	if err := srv.Start(ctx); err != nil {
		fmt.Fprintf(os.Stderr, "error: %v\n", err)
		os.Exit(1)
	}

	if *printReadyJSON {
		enc, _ := json.Marshal(map[string]any{
			"ready":     true,
			"udp_addr":  srv.UDPAddr(),
			"http_addr": srv.HTTPAddr(),
			"ws_url":    srv.WSURL(),
		})
		fmt.Println(string(enc))
	} else {
		fmt.Fprintf(os.Stderr, "agon-relay listening: udp=%s http=%s ws=%s\n", srv.UDPAddr(), srv.HTTPAddr(), srv.WSURL())
	}

	<-ctx.Done()
	_ = srv.Close()
}
