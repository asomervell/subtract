package main

import (
	"bytes"
	"encoding/base64"
	"encoding/json"
	"io"
	"regexp"
	"strings"

	"github.com/tailscale/tailcat"
	"tailscale.com/types/key"
)

const maxActivationBytes = 4101 // Includes the swp2_ prefix.

var teamWorkspace = regexp.MustCompile(`^member-[0-9a-f]{32}$`)

type device struct {
	PrivateKey key.NodePrivate `json:"private_key"`
	PublicKey  key.NodePublic  `json:"public_key"`
}

func newDevice() device {
	private := key.NewNode()
	return device{PrivateKey: private, PublicKey: private.Public()}
}

type connectionRequest struct {
	Activation       string          `json:"activation"`
	DevicePrivateKey key.NodePrivate `json:"device_private_key"`
}

type activation struct {
	Address         tailcat.Addr   `json:"address"`
	ClientPublicKey key.NodePublic `json:"client_public_key"`
	Workspace       string         `json:"workspace"`
}

func parseConnection(data []byte) (activation, key.NodePrivate, string) {
	var request connectionRequest
	var grant activation
	if !decodeObject(data, &request) || request.DevicePrivateKey.IsZero() {
		return activation{}, key.NodePrivate{}, "invalid-key"
	}
	encoded, ok := strings.CutPrefix(request.Activation, "swp2_")
	if !ok || len(request.Activation) > maxActivationBytes {
		return activation{}, key.NodePrivate{}, "invalid-key"
	}
	decoded, err := base64.RawURLEncoding.Strict().DecodeString(encoded)
	if err != nil || !decodeObject(decoded, &grant) || grant.ClientPublicKey.IsZero() ||
		!teamWorkspace.MatchString(grant.Workspace) {
		return activation{}, key.NodePrivate{}, "invalid-key"
	}
	if request.DevicePrivateKey.Public() != grant.ClientPublicKey {
		return activation{}, key.NodePrivate{}, "wrong-device"
	}
	info, err := tailcat.ParseAddr(grant.Address)
	if err != nil || info.ServerPublic.IsZero() || info.PresharedKey.IsZero() {
		return activation{}, key.NodePrivate{}, "invalid-key"
	}
	return grant, request.DevicePrivateKey, ""
}

func decodeObject(data []byte, target any) bool {
	decoder := json.NewDecoder(bytes.NewReader(data))
	decoder.DisallowUnknownFields()
	if err := decoder.Decode(target); err != nil {
		return false
	}
	return decoder.Decode(new(any)) == io.EOF
}
