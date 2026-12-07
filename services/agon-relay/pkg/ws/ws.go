// SPDX-License-Identifier: AGPL-3.0-or-later
//
// Zero-dependency RFC 6455 WebSocket server upgrade, client dialer, and
// frame codec for Agon cross-play (browsers / WASM / Node.js <-> Go relay).

package ws

import (
	"bufio"
	"crypto/rand"
	"crypto/sha1"
	"encoding/base64"
	"encoding/binary"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/url"
	"strings"
	"sync"
	"time"
)

const rfc6455GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"

// WebSocket opcodes (RFC 6455 §5.2).
const (
	OpContinuation byte = 0x0
	OpText         byte = 0x1
	OpBinary       byte = 0x2
	OpClose        byte = 0x8
	OpPing         byte = 0x9
	OpPong         byte = 0xA
)

const DefaultMaxFrameBytes = 64 * 1024

var (
	ErrNotUpgrade    = errors.New("ws: missing websocket upgrade headers")
	ErrBadHandshake  = errors.New("ws: invalid handshake response")
	ErrFrameTooLarge = errors.New("ws: frame exceeds maximum payload size")
	ErrProtocol      = errors.New("ws: RFC 6455 protocol violation")
	ErrClosed        = errors.New("ws: connection closed")
)

// ComputeAcceptKey computes the RFC 6455 §1.3 Sec-WebSocket-Accept header value.
func ComputeAcceptKey(clientKey string) string {
	h := sha1.New()
	_, _ = io.WriteString(h, strings.TrimSpace(clientKey))
	_, _ = io.WriteString(h, rfc6455GUID)
	return base64.StdEncoding.EncodeToString(h.Sum(nil))
}

// Conn represents an upgraded RFC 6455 WebSocket connection.
// Writes are serialized internally so concurrent relay goroutines can safely call WriteBinary.
type Conn struct {
	netConn       net.Conn
	br            *bufio.Reader
	isClient      bool
	maxFrameBytes int
	writeMu       sync.Mutex
	closed        bool
}

// Upgrade hijacks an HTTP request and completes the RFC 6455 server handshake.
func Upgrade(w http.ResponseWriter, r *http.Request) (*Conn, error) {
	if r.Method != http.MethodGet {
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
		return nil, ErrNotUpgrade
	}
	if !headerContainsToken(r.Header.Get("Connection"), "upgrade") ||
		!strings.EqualFold(strings.TrimSpace(r.Header.Get("Upgrade")), "websocket") ||
		strings.TrimSpace(r.Header.Get("Sec-WebSocket-Version")) != "13" {
		http.Error(w, "upgrade required", http.StatusUpgradeRequired)
		return nil, ErrNotUpgrade
	}
	key := strings.TrimSpace(r.Header.Get("Sec-WebSocket-Key"))
	if key == "" {
		http.Error(w, "missing Sec-WebSocket-Key", http.StatusBadRequest)
		return nil, ErrNotUpgrade
	}

	hijacker, ok := w.(http.Hijacker)
	if !ok {
		http.Error(w, "hijacking unsupported", http.StatusInternalServerError)
		return nil, errors.New("ws: response writer does not support hijacking")
	}
	netConn, rw, err := hijacker.Hijack()
	if err != nil {
		return nil, err
	}
	if tcpConn, ok := netConn.(*net.TCPConn); ok {
		_ = tcpConn.SetNoDelay(true)
	}

	accept := ComputeAcceptKey(key)
	resp := "HTTP/1.1 101 Switching Protocols\r\n" +
		"Upgrade: websocket\r\n" +
		"Connection: Upgrade\r\n" +
		"Sec-WebSocket-Accept: " + accept + "\r\n\r\n"
	if _, err := rw.WriteString(resp); err != nil {
		_ = netConn.Close()
		return nil, err
	}
	if err := rw.Flush(); err != nil {
		_ = netConn.Close()
		return nil, err
	}

	return &Conn{
		netConn:       netConn,
		br:            rw.Reader,
		isClient:      false,
		maxFrameBytes: DefaultMaxFrameBytes,
	}, nil
}

// Dial opens a client RFC 6455 WebSocket connection to a `ws://host:port/path` URL.
func Dial(rawURL string, timeout time.Duration) (*Conn, error) {
	u, err := url.Parse(rawURL)
	if err != nil {
		return nil, err
	}
	if u.Scheme != "ws" {
		return nil, fmt.Errorf("ws: unsupported scheme %q (expected ws)", u.Scheme)
	}
	host := u.Host
	if !strings.Contains(host, ":") {
		host += ":80"
	}
	path := u.RequestURI()
	if path == "" {
		path = "/"
	}

	netConn, err := net.DialTimeout("tcp", host, timeout)
	if err != nil {
		return nil, err
	}

	var nonce [16]byte
	if _, err := rand.Read(nonce[:]); err != nil {
		_ = netConn.Close()
		return nil, err
	}
	clientKey := base64.StdEncoding.EncodeToString(nonce[:])

	req := fmt.Sprintf(
		"GET %s HTTP/1.1\r\nHost: %s\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: %s\r\nSec-WebSocket-Version: 13\r\n\r\n",
		path, u.Host, clientKey,
	)
	if timeout > 0 {
		_ = netConn.SetDeadline(time.Now().Add(timeout))
	}
	if _, err := io.WriteString(netConn, req); err != nil {
		_ = netConn.Close()
		return nil, err
	}

	br := bufio.NewReader(netConn)
	resp, err := http.ReadResponse(br, &http.Request{Method: http.MethodGet})
	if err != nil {
		_ = netConn.Close()
		return nil, err
	}
	_ = resp.Body.Close()
	if timeout > 0 {
		_ = netConn.SetDeadline(time.Time{})
	}
	if resp.StatusCode != http.StatusSwitchingProtocols {
		_ = netConn.Close()
		return nil, fmt.Errorf("%w: status %d", ErrBadHandshake, resp.StatusCode)
	}
	expectedAccept := ComputeAcceptKey(clientKey)
	if strings.TrimSpace(resp.Header.Get("Sec-WebSocket-Accept")) != expectedAccept {
		_ = netConn.Close()
		return nil, fmt.Errorf("%w: Sec-WebSocket-Accept mismatch", ErrBadHandshake)
	}

	return &Conn{
		netConn:       netConn,
		br:            br,
		isClient:      true,
		maxFrameBytes: DefaultMaxFrameBytes,
	}, nil
}

// RemoteAddr returns the underlying peer network address.
func (c *Conn) RemoteAddr() net.Addr {
	return c.netConn.RemoteAddr()
}

// SetReadDeadline sets the read deadline on the underlying socket.
func (c *Conn) SetReadDeadline(t time.Time) error {
	return c.netConn.SetReadDeadline(t)
}

// SetWriteDeadline sets the write deadline on the underlying socket.
func (c *Conn) SetWriteDeadline(t time.Time) error {
	return c.netConn.SetWriteDeadline(t)
}

// ReadMessage reads the next complete data message (OpBinary or OpText),
// transparently replying to Ping frames and returning ErrClosed on Close.
func (c *Conn) ReadMessage() (byte, []byte, error) {
	var msgOp byte
	var assembled []byte

	for {
		fin, op, payload, err := c.readFrame()
		if err != nil {
			return 0, nil, err
		}

		switch op {
		case OpPing:
			_ = c.WriteFrame(OpPong, payload)
			continue
		case OpPong:
			continue
		case OpClose:
			_ = c.WriteFrame(OpClose, nil)
			return OpClose, payload, ErrClosed
		case OpBinary, OpText:
			if msgOp != 0 {
				return 0, nil, ErrProtocol
			}
			msgOp = op
			if fin {
				return msgOp, payload, nil
			}
			assembled = append(assembled, payload...)
		case OpContinuation:
			if msgOp == 0 {
				return 0, nil, ErrProtocol
			}
			if len(assembled)+len(payload) > c.maxFrameBytes {
				return 0, nil, ErrFrameTooLarge
			}
			assembled = append(assembled, payload...)
			if fin {
				return msgOp, assembled, nil
			}
		default:
			return 0, nil, ErrProtocol
		}
	}
}

func (c *Conn) readFrame() (bool, byte, []byte, error) {
	var hdr [2]byte
	if _, err := io.ReadFull(c.br, hdr[:]); err != nil {
		return false, 0, nil, err
	}
	fin := (hdr[0] & 0x80) != 0
	rsv := hdr[0] & 0x70
	if rsv != 0 {
		return false, 0, nil, ErrProtocol
	}
	op := hdr[0] & 0x0F
	masked := (hdr[1] & 0x80) != 0
	// RFC 6455 §5.1: client->server frames MUST be masked; server->client frames MUST NOT be masked.
	if !c.isClient && !masked {
		return false, 0, nil, ErrProtocol
	}
	if c.isClient && masked {
		return false, 0, nil, ErrProtocol
	}

	payloadLen := uint64(hdr[1] & 0x7F)
	switch payloadLen {
	case 126:
		var ext [2]byte
		if _, err := io.ReadFull(c.br, ext[:]); err != nil {
			return false, 0, nil, err
		}
		payloadLen = uint64(binary.BigEndian.Uint16(ext[:]))
	case 127:
		var ext [8]byte
		if _, err := io.ReadFull(c.br, ext[:]); err != nil {
			return false, 0, nil, err
		}
		payloadLen = binary.BigEndian.Uint64(ext[:])
		if (payloadLen & (1 << 63)) != 0 {
			return false, 0, nil, ErrProtocol
		}
	}
	if payloadLen > uint64(c.maxFrameBytes) {
		return false, 0, nil, ErrFrameTooLarge
	}

	var maskKey [4]byte
	if masked {
		if _, err := io.ReadFull(c.br, maskKey[:]); err != nil {
			return false, 0, nil, err
		}
	}

	payload := make([]byte, int(payloadLen))
	if payloadLen > 0 {
		if _, err := io.ReadFull(c.br, payload); err != nil {
			return false, 0, nil, err
		}
		if masked {
			for i := range payload {
				payload[i] ^= maskKey[i&3]
			}
		}
	}
	return fin, op, payload, nil
}

// WriteBinary sends one complete binary WebSocket frame.
func (c *Conn) WriteBinary(payload []byte) error {
	return c.WriteFrame(OpBinary, payload)
}

// WriteFrame writes a single complete RFC 6455 frame (client frames are masked).
func (c *Conn) WriteFrame(opcode byte, payload []byte) error {
	c.writeMu.Lock()
	defer c.writeMu.Unlock()
	if c.closed {
		return ErrClosed
	}

	n := len(payload)
	var hdr [14]byte
	hdr[0] = 0x80 | (opcode & 0x0F)
	off := 2
	maskBit := byte(0)
	if c.isClient {
		maskBit = 0x80
	}
	switch {
	case n < 126:
		hdr[1] = maskBit | byte(n)
	case n <= 65535:
		hdr[1] = maskBit | 126
		binary.BigEndian.PutUint16(hdr[2:4], uint16(n))
		off = 4
	default:
		hdr[1] = maskBit | 127
		binary.BigEndian.PutUint64(hdr[2:10], uint64(n))
		off = 10
	}

	var maskKey [4]byte
	if c.isClient {
		if _, err := rand.Read(maskKey[:]); err != nil {
			return err
		}
		copy(hdr[off:off+4], maskKey[:])
		off += 4
	}

	frame := make([]byte, off+n)
	copy(frame[:off], hdr[:off])
	copy(frame[off:], payload)
	if c.isClient {
		for i := 0; i < n; i++ {
			frame[off+i] ^= maskKey[i&3]
		}
	}

	_, err := c.netConn.Write(frame)
	return err
}

// Close sends a WebSocket close frame (best effort) and closes the underlying TCP socket.
func (c *Conn) Close() error {
	c.writeMu.Lock()
	if c.closed {
		c.writeMu.Unlock()
		return nil
	}
	c.closed = true
	c.writeMu.Unlock()
	return c.netConn.Close()
}

func headerContainsToken(headerVal, token string) bool {
	for _, part := range strings.Split(headerVal, ",") {
		if strings.EqualFold(strings.TrimSpace(part), token) {
			return true
		}
	}
	return false
}
