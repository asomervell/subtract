package main

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"net/http"
	"net/http/httptest"
	"net/netip"
	"strings"
	"testing"

	"tailscale.com/tailcfg"
	"tailscale.com/types/key"
)

func TestAdmission(t *testing.T) {
	allowedKey := key.NewNode().Public()
	unknownKey := key.NewNode().Public()
	request := func(node key.NodePublic) []byte {
		t.Helper()
		data, err := json.Marshal(tailcfg.DERPAdmitClientRequest{
			NodePublic: node,
			Source:     netip.MustParseAddr("192.0.2.1"),
		})
		if err != nil {
			t.Fatal(err)
		}
		return data
	}
	goodBody := request(allowedKey)
	for _, tc := range []struct {
		name     string
		method   string
		body     []byte
		dbErr    error
		wantCode int
		wantCall bool
		allow    bool
	}{
		{"allow enrolled key", "POST", goodBody, nil, 200, true, true},
		{"reject unknown key", "POST", request(unknownKey), nil, 200, true, false},
		{"database error fails closed", "POST", goodBody, errors.New("database credential must not leak"), 503, true, false},
		{"missing key", "POST", []byte(`{}`), nil, 400, false, false},
		{"malformed key", "POST", []byte(`{"NodePublic":"bad"}`), nil, 400, false, false},
		{"trailing json", "POST", append(bytes.Clone(goodBody), []byte(`{}`)...), nil, 400, false, false},
		{"oversized body", "POST", append(bytes.Clone(goodBody), bytes.Repeat([]byte(" "), maxRequestBytes)...), nil, 400, false, false},
		{"unsupported method", "GET", goodBody, nil, 405, false, false},
	} {
		t.Run(tc.name, func(t *testing.T) {
			called := false
			handler := admission(func(ctx context.Context, nodeKey string) (bool, error) {
				called = true
				if _, ok := ctx.Deadline(); !ok {
					t.Error("admission database lookup has no deadline")
				}
				return nodeKey == allowedKey.String(), tc.dbErr
			})
			resp := httptest.NewRecorder()
			handler.ServeHTTP(resp, httptest.NewRequest(tc.method, "/admit", bytes.NewReader(tc.body)))
			if resp.Code != tc.wantCode || called != tc.wantCall {
				t.Fatalf("got response %d, database called %t, want %d, %t", resp.Code, called, tc.wantCode, tc.wantCall)
			}
			if tc.wantCode == http.StatusOK {
				var result tailcfg.DERPAdmitClientResponse
				if err := json.Unmarshal(resp.Body.Bytes(), &result); err != nil || result.Allow != tc.allow {
					t.Fatalf("unexpected DERP admission response %q", resp.Body.String())
				}
			}
			if strings.Contains(resp.Body.String(), "credential") {
				t.Fatal("database error leaked to caller")
			}
		})
	}
}

func TestDatabaseTLS(t *testing.T) {
	t.Setenv("PGSSLMODE", "")
	t.Setenv("PGSSLROOTCERT", "")
	for _, mode := range []string{"disable", "allow", "prefer", "require", "verify-ca", "verify-full"} {
		t.Run(mode, func(t *testing.T) {
			_, err := poolConfig("postgresql://relay:private@db.example.com/subtract?sslmode=" + mode)
			if mode == "verify-full" && err != nil {
				t.Fatal(err)
			}
			if mode != "verify-full" && err == nil {
				t.Fatal("accepted connection without hostname verification")
			}
		})
	}
	if _, err := poolConfig("invalid DSN with private credential"); err == nil || strings.Contains(err.Error(), "credential") {
		t.Fatal("invalid configuration must fail with a redacted error")
	}
}
