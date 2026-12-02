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

// Set at build time for a client distributed by a dedicated deployment.
var requiredRelay string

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
	if requiredRelay != "" && !matchesRelay(info, requiredRelay) {
		return activation{}, key.NodePrivate{}, "invalid-key"
	}
	return grant, request.DevicePrivateKey, ""
}

func matchesRelay(info tailcat.ConnInfo, host string) bool {
	if info.Hybrid || info.RegionID != 0 || len(info.Region) != 1 {
		return false
	}
	region := info.Region[0]
	if region == nil || len(region.Nodes) != 1 || region.Nodes[0] == nil {
		return false
	}
	node := region.Nodes[0]
	return node.HostName == host && !node.InsecureForTests && !node.STUNOnly &&
		node.CertName == "" && node.IPv4 == "" && node.IPv6 == "" && node.DERPPort == 0 && node.STUNPort == 0
}

func decodeObject(data []byte, target any) bool {
	decoder := json.NewDecoder(bytes.NewReader(data))
	decoder.DisallowUnknownFields()
	if err := decoder.Decode(target); err != nil {
		return false
	}
	return decoder.Decode(new(any)) == io.EOF
}
