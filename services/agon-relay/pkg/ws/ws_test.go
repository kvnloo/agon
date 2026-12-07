// SPDX-License-Identifier: AGPL-3.0-or-later

package ws

import (
	"bytes"
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"
)

func TestComputeAcceptKeyRFC6455Vector(t *testing.T) {
	// Official RFC 6455 Section 1.3 handshake test vector.
	got := ComputeAcceptKey("dGhlIHNhbXBsZSBub25jZQ==")
	want := "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
	if got != want {
		t.Fatalf("ComputeAcceptKey = %q, want %q", got, want)
	}
}

func TestWebSocketRoundTripSmallMediumAndPing(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		c, err := Upgrade(w, r)
		if err != nil {
			return
		}
		defer c.Close()
		for {
			op, data, err := c.ReadMessage()
			if err != nil {
				return
			}
			if err := c.WriteFrame(op, data); err != nil {
				return
			}
		}
	}))
	defer srv.Close()

	wsURL := "ws" + strings.TrimPrefix(srv.URL, "http")
	client, err := Dial(wsURL, 2*time.Second)
	if err != nil {
		t.Fatalf("Dial failed: %v", err)
	}
	defer client.Close()

	// 1. Small binary frame (< 126 bytes).
	small := []byte("AGN1-hello-ggpo")
	if err := client.WriteBinary(small); err != nil {
		t.Fatalf("WriteBinary small: %v", err)
	}
	op, got, err := client.ReadMessage()
	if err != nil || op != OpBinary || !bytes.Equal(got, small) {
		t.Fatalf("small echo failed: op=%d err=%v got=%q", op, err, got)
	}

	// 2. Medium binary frame (16-bit extended length > 125 bytes).
	medium := bytes.Repeat([]byte{0xA5, 0x5A, 0x12, 0x34}, 512) // 2048 bytes
	if err := client.WriteBinary(medium); err != nil {
		t.Fatalf("WriteBinary medium: %v", err)
	}
	op, got, err = client.ReadMessage()
	if err != nil || op != OpBinary || !bytes.Equal(got, medium) {
		t.Fatalf("medium echo failed: op=%d err=%v len=%d", op, err, len(got))
	}

	// 3. Ping frame is transparently handled before next data frame.
	if err := client.WriteFrame(OpPing, []byte("keepalive")); err != nil {
		t.Fatalf("WriteFrame ping: %v", err)
	}
	next := []byte("post-ping-frame")
	if err := client.WriteBinary(next); err != nil {
		t.Fatalf("WriteBinary post-ping: %v", err)
	}
	op, got, err = client.ReadMessage()
	if err != nil || op != OpBinary || !bytes.Equal(got, next) {
		t.Fatalf("post-ping echo failed: op=%d err=%v", op, err)
	}
}
