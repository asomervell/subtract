package main

import (
	"bytes"
	"encoding/json"
	"errors"
	"path/filepath"
	"regexp"
	"strings"

	"github.com/tailscale/tailcat"
	"tailscale.com/tailcfg"
	"tailscale.com/types/key"
)

var workspaceEndpoint = regexp.MustCompile(`^member-[a-f0-9]{32}\.acct-[a-f0-9]{32}\.svc\.cluster\.local:8080$`)
var dnsLabel = regexp.MustCompile(`^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$`)

type config struct {
	target    string
	identity  tailcat.PrivateKey
	allowlist map[key.NodePublic]struct{}
}

type generatedIdentity struct {
	Address   tailcat.Addr        `json:"address"`
	PublicKey key.NodePublic      `json:"public_key"`
	ServerKey *tailcat.PrivateKey `json:"server_key"`
}

func generateIdentity(relay string) (generatedIdentity, error) {
	if !validRelayHost(relay) {
		return generatedIdentity{}, errors.New("--region must be the TLS relay hostname")
	}
	identity := tailcat.NewPrivateKey()
	identity.Public.Region = []*tailcfg.DERPRegion{{
		RegionID:   1,
		RegionCode: "subtract",
		Nodes: []*tailcfg.DERPNode{{
			Name:     "subtract-relay",
			RegionID: 1,
			HostName: relay,
		}},
	}}
	return generatedIdentity{identity.Public.Addr(), identity.Private.Public(), identity}, nil
}

func loadConfig(directory, endpoint, relay string) (config, error) {
	if !workspaceEndpoint.MatchString(endpoint) {
		return config{}, errors.New("SUBTRACT_WORKSPACE_ENDPOINT must be an assigned Computer's cluster-local service on port 8080")
	}
	if !validRelayHost(relay) {
		return config{}, errors.New("SUBTRACT_RELAY_HOST must be the TLS relay hostname")
	}
	rawKey, err := readSecret(filepath.Join(directory, "server.private.json"))
	if err != nil {
		return config{}, errors.New("could not read gateway server key")
	}
	var identity tailcat.PrivateKey
	if err := json.Unmarshal(rawKey, &identity); err != nil || identity.Private.IsZero() ||
		identity.Public.ServerPublic.NodePublic != identity.Private.Public() ||
		identity.Public.ServerDiscoPublic.IsZero() || identity.Public.PresharedKey.IsZero() ||
		identity.Public.Hybrid || identity.Public.RegionID != 0 {
		return config{}, errors.New("invalid gateway server key")
	}
	regions := identity.Public.Region
	if len(regions) != 1 || !validRelayRegion(regions[0], relay) {
		return config{}, errors.New("gateway server key must use the configured TLS relay")
	}
	allowlist, err := readSecret(filepath.Join(directory, "allowlist"))
	if err != nil {
		return config{}, errors.New("could not read gateway allowlist")
	}
	allowed := make(map[key.NodePublic]struct{})
	for _, line := range bytes.Split(allowlist, []byte{'\n'}) {
		line = bytes.TrimSpace(line)
		if len(line) == 0 {
			continue
		}
		var device key.NodePublic
		if err := device.UnmarshalText(line); err != nil || device.IsZero() {
			return config{}, errors.New("invalid device public key in gateway allowlist")
		}
		allowed[device] = struct{}{}
	}
	return config{target: endpoint, identity: identity, allowlist: allowed}, nil
}

func validRelayRegion(region *tailcfg.DERPRegion, host string) bool {
	if region == nil || region.RegionID != 1 || len(region.Nodes) != 1 {
		return false
	}
	node := region.Nodes[0]
	return node != nil && node.RegionID == 1 && node.HostName == host && node.Name != "" &&
		!node.InsecureForTests && !node.STUNOnly &&
		node.CertName == "" && node.IPv4 == "" && node.IPv6 == "" && node.DERPPort == 0 && node.STUNPort == 0
}

func validRelayHost(host string) bool {
	labels := strings.Split(host, ".")
	if len(labels) < 2 || len(host) > 253 || !strings.ContainsAny(labels[len(labels)-1], "abcdefghijklmnopqrstuvwxyz") {
		return false
	}
	for _, label := range labels {
		if !dnsLabel.MatchString(label) {
			return false
		}
	}
	return true
}
