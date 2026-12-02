package main

import (
	"context"
	"encoding/json"
	"errors"
	"io"
	"net"
	"net/http/httptest"
	"os"
	"path/filepath"
	"testing"
	"time"

	"github.com/tailscale/tailcat"
	"tailscale.com/derp/derpserver"
	"tailscale.com/net/stun/stuntest"
	"tailscale.com/tailcfg"
	"tailscale.com/types/key"
	"tailscale.com/types/nettype"
)

const (
	relayHostname = "relay.poc.subtractos.com"
	serviceTarget = "member-0123456789abcdef0123456789abcdef.acct-0123456789abcdef0123456789abcdef.svc.cluster.local:8080"
)

func TestIdentityAndFailClosedConfiguration(t *testing.T) {
	t.Parallel()
	dir := t.TempDir()
	minted, err := generateIdentity(relayHostname)
	if err != nil {
		t.Fatal(err)
	}
	clientInfo, err := tailcat.ParseAddr(minted.Address)
	if err != nil || clientInfo.ServerPublic.NodePublic != minted.PublicKey ||
		clientInfo.PresharedKey.IsZero() || clientInfo.Region[0].Nodes[0].HostName != relayHostname {
		t.Fatal("activation address does not identify the configured gateway and relay")
	}
	keyJSON, err := json.Marshal(minted.ServerKey)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "server.private.json"), keyJSON, 0600); err != nil {
		t.Fatal(err)
	}
	if _, err := loadConfig(dir, serviceTarget, relayHostname); err == nil {
		t.Fatal("missing allowlist was accepted")
	}

	allowlist := filepath.Join(dir, "allowlist")
	if err := os.WriteFile(allowlist, nil, 0600); err != nil {
		t.Fatal(err)
	}
	cfg, err := loadConfig(dir, serviceTarget, relayHostname)
	if err != nil || len(cfg.allowlist) != 0 {
		t.Fatal("an empty allowlist must deny all devices")
	}
	allowed := key.NewNode().Public()
	if err := os.WriteFile(allowlist, []byte(allowed.String()+"\n"), 0600); err != nil {
		t.Fatal(err)
	}
	cfg, err = loadConfig(dir, serviceTarget, relayHostname)
	if _, ok := cfg.allowlist[allowed]; err != nil || !ok || len(cfg.allowlist) != 1 {
		t.Fatal("the mounted device grant was not loaded")
	}

	for _, target := range []string{"169.254.169.254:8080", "kubernetes.default.svc.cluster.local:8080", serviceTarget + ":8080"} {
		if _, err := loadConfig(dir, target, relayHostname); err == nil {
			t.Errorf("unapproved target admitted: %s", target)
		}
	}
	if _, err := loadConfig(dir, serviceTarget, "other.example.com"); err == nil {
		t.Error("mismatched relay was admitted")
	}
	if err := os.WriteFile(allowlist, []byte("*"), 0600); err != nil {
		t.Fatal(err)
	}
	if _, err := loadConfig(dir, serviceTarget, relayHostname); err == nil {
		t.Error("wildcard device access was admitted")
	}
}

func TestGatewayReplacementRevokesAnOpenTunnel(t *testing.T) {
	ctx, cancel := context.WithTimeout(context.Background(), 20*time.Second)
	defer cancel()

	identity := tailcat.NewPrivateKey()
	identity.Public.Region = []*tailcfg.DERPRegion{relayForTest(t)}
	addr := identity.Public.Addr()
	oldDevice, newDevice := key.NewNode(), key.NewNode()
	target, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer target.Close()
	backendClosed := make(chan struct{}, 2)
	go func() {
		for {
			connection, err := target.Accept()
			if err != nil {
				return
			}
			go func() {
				defer connection.Close()
				_, _ = io.Copy(connection, connection)
				backendClosed <- struct{}{}
			}()
		}
	}()
	run := func(device key.NodePrivate) (context.CancelFunc, <-chan error) {
		t.Helper()
		active, shutdown := context.WithCancel(ctx)
		stopped := make(chan error, 1)
		cfg := config{
			target:    target.Addr().String(),
			identity:  *identity,
			allowlist: map[key.NodePublic]struct{}{device.Public(): {}},
		}
		go func() { stopped <- serve(active, cfg, "") }()
		t.Cleanup(shutdown)
		return shutdown, stopped
	}
	dial := func(allowed context.Context, device key.NodePrivate) (net.Conn, error) {
		t.Helper()
		client := tailcat.NewClient(addr)
		client.Key = device
		client.Logf = func(string, ...any) {}
		t.Cleanup(func() { client.Close() })
		return client.DialTCPPort(allowed, 8080)
	}

	shutdown, stopped := run(oldDevice)
	connection, err := dial(ctx, oldDevice)
	if err != nil {
		t.Fatal(err)
	}
	defer connection.Close()
	assertEcho(t, connection)
	shutdown()
	select {
	case err := <-stopped:
		if err != nil {
			t.Fatal(err)
		}
	case <-ctx.Done():
		t.Fatal("old gateway did not stop")
	}
	select {
	case <-backendClosed:
	case <-ctx.Done():
		t.Fatal("the previous device's upstream session stayed open")
	}
	if err := connection.SetReadDeadline(time.Now().Add(3 * time.Second)); err != nil {
		t.Fatal(err)
	}
	var buf [1]byte
	if _, err := connection.Read(buf[:]); !errors.Is(err, io.EOF) {
		t.Fatalf("the previous device's open tunnel did not receive EOF: %v", err)
	}

	shutdown, stopped = run(newDevice)
	next, err := dial(ctx, newDevice)
	if err != nil {
		t.Fatal(err)
	}
	defer next.Close()
	assertEcho(t, next)
	revoked, cancelRevoked := context.WithTimeout(ctx, time.Second)
	defer cancelRevoked()
	if bad, err := dial(revoked, oldDevice); err == nil {
		bad.Close()
		t.Fatal("the revoked device opened a new tunnel")
	}
	shutdown()
	select {
	case err := <-stopped:
		if err != nil {
			t.Fatal(err)
		}
	case <-ctx.Done():
		t.Fatal("replacement gateway did not stop")
	}
}

func assertEcho(t *testing.T, connection net.Conn) {
	t.Helper()
	if err := connection.SetDeadline(time.Now().Add(3 * time.Second)); err != nil {
		t.Fatal(err)
	}
	if _, err := io.WriteString(connection, "subtract"); err != nil {
		t.Fatal(err)
	}
	got := make([]byte, len("subtract"))
	if _, err := io.ReadFull(connection, got); err != nil || string(got) != "subtract" {
		t.Fatalf("unexpected tunneled data: %q (%v)", got, err)
	}
}

func relayForTest(t *testing.T) *tailcfg.DERPRegion {
	t.Helper()
	relay := derpserver.New(key.NewNode(), func(string, ...any) {})
	t.Cleanup(func() { relay.Close() })
	httpRelay := httptest.NewTLSServer(derpserver.Handler(relay))
	t.Cleanup(httpRelay.Close)
	stun, closeSTUN := stuntest.ServeWithPacketListener(t, nettype.Std{})
	t.Cleanup(closeSTUN)
	return &tailcfg.DERPRegion{
		RegionID:   1,
		RegionCode: "loopback",
		Nodes: []*tailcfg.DERPNode{{
			Name:             "loopback",
			RegionID:         1,
			HostName:         "127.0.0.1",
			IPv4:             "127.0.0.1",
			IPv6:             "none",
			DERPPort:         httpRelay.Listener.Addr().(*net.TCPAddr).Port,
			STUNPort:         stun.Port,
			InsecureForTests: true,
		}},
	}
}
