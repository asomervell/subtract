package main

import (
	"encoding/base64"
	"encoding/json"
	"testing"

	"github.com/tailscale/tailcat"
	"tailscale.com/types/key"
)

func TestActivationRequiresMatchingDevice(t *testing.T) {
	recipient := newDevice()
	server := tailcat.ConnInfo{
		ServerPublic: tailcat.NodePublic{NodePublic: key.NewNode().Public()},
		PresharedKey: tailcat.NewPresharedKey(),
		RegionID:     1,
	}
	grant := activation{
		Address:         server.Addr(),
		ClientPublicKey: recipient.PublicKey,
		Workspace:       "member-0123456789abcdef0123456789abcdef",
	}
	tests := []struct {
		name       string
		device     key.NodePrivate
		workspace  string
		token      string
		wantStatus string
	}{
		{"recipient", recipient.PrivateKey, grant.Workspace, "swp2_", ""},
		{"other device", newDevice().PrivateKey, grant.Workspace, "swp2_", "wrong-device"},
		{"previous credential format", recipient.PrivateKey, grant.Workspace, "swp1_", "invalid-key"},
		{"personal workspace name", recipient.PrivateKey, "andrew", "swp2_", "invalid-key"},
		{"missing device", key.NodePrivate{}, grant.Workspace, "swp2_", "invalid-key"},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			candidate := grant
			candidate.Workspace = tt.workspace
			code := tt.token + base64.RawURLEncoding.EncodeToString(mustJSON(t, candidate))
			args := connectionRequest{Activation: code, DevicePrivateKey: tt.device}
			got, private, status := parseConnection(mustJSON(t, args))
			if status != tt.wantStatus {
				t.Errorf("parse status = %q, want %q", status, tt.wantStatus)
			}
			if status != "" && (!private.IsZero() || got.Address != "") {
				t.Fatal("failed validation returned credentials")
			}
			if status == "" && (got != candidate || !private.Equal(recipient.PrivateKey)) {
				t.Fatal("activation or recipient key changed while parsing")
			}
		})
	}
}

func mustJSON(t *testing.T, value any) []byte {
	t.Helper()
	data, err := json.Marshal(value)
	if err != nil {
		t.Fatal(err)
	}
	return data
}
