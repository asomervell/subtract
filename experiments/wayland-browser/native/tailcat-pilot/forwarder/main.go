package main

import (
	"bufio"
	"context"
	"encoding/base64"
	"encoding/json"
	"fmt"
	"io"
	"net"
	"net/http"
	"os"
	"strings"
	"time"

	"github.com/tailscale/tailcat"
	"tailscale.com/types/key"
)

const (
	workspacePort = 8080
	dialTimeout   = 15 * time.Second
	maxKeyBytes   = 4096
)

type invitation struct {
	Address   tailcat.Addr    `json:"address"`
	ClientKey key.NodePrivate `json:"client_key"`
}

func parseInvitation(line string) (invitation, bool) {
	var invite invitation
	encoded, ok := strings.CutPrefix(line, "swp1_")
	if !ok || len(encoded) > maxKeyBytes {
		return invite, false
	}
	decoded, err := base64.RawURLEncoding.Strict().DecodeString(encoded)
	if err != nil || json.Unmarshal(decoded, &invite) != nil || invite.ClientKey.IsZero() {
		return invite, false
	}
	info, err := tailcat.ParseAddr(invite.Address)
	return invite, err == nil && !info.ServerPublic.IsZero() && !info.PresharedKey.IsZero()
}

// The launcher sends the invite over stdin and holds that pipe open while
// the native app runs. No credential goes into argv, the environment, or logs.
func main() {
	input := bufio.NewScanner(os.Stdin)
	input.Buffer(make([]byte, 512), maxKeyBytes+16)
	if !input.Scan() {
		fmt.Println("invalid-key")
		return
	}
	invite, ok := parseInvitation(input.Text())
	if !ok {
		fmt.Println("invalid-key")
		return
	}
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	go func() {
		_, _ = io.Copy(io.Discard, os.Stdin)
		cancel()
	}()
	client := tailcat.NewClient(invite.Address)
	client.Key = invite.ClientKey
	client.Logf = func(string, ...any) {}
	defer client.Close()
	if !healthy(ctx, client) {
		fmt.Println("unreachable")
		return
	}
	listener, err := net.ListenTCP("tcp4", &net.TCPAddr{IP: net.IPv4(127, 0, 0, 1)})
	if err != nil {
		fmt.Println("unreachable")
		return
	}
	defer listener.Close()
	go func() {
		<-ctx.Done()
		_ = listener.Close()
	}()
	fmt.Println(listener.Addr().(*net.TCPAddr).Port)
	for {
		local, err := listener.AcceptTCP()
		if err != nil {
			return
		}
		go forward(ctx, client, local)
	}
}

func healthy(ctx context.Context, client *tailcat.Client) bool {
	transport := &http.Transport{
		DisableKeepAlives: true,
		DialContext: func(ctx context.Context, _, _ string) (net.Conn, error) {
			return client.DialTCPPort(ctx, workspacePort)
		},
	}
	httpClient := &http.Client{
		Transport: transport,
		Timeout:   dialTimeout,
		CheckRedirect: func(*http.Request, []*http.Request) error {
			return http.ErrUseLastResponse
		},
	}
	request, err := http.NewRequestWithContext(ctx, http.MethodGet, "http://127.0.0.1:8080/healthz", nil)
	if err != nil {
		return false
	}
	response, err := httpClient.Do(request)
	if err != nil {
		return false
	}
	defer response.Body.Close()
	return response.StatusCode == http.StatusNoContent
}

func forward(ctx context.Context, client *tailcat.Client, local net.Conn) {
	defer local.Close()
	dial, cancel := context.WithTimeout(ctx, dialTimeout)
	remote, err := client.DialTCPPort(dial, workspacePort)
	cancel()
	if err != nil {
		return
	}
	tailcat.ProxyConns(local, remote)
}
