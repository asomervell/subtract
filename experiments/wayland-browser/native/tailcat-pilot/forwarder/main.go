package main

import (
	"bufio"
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net"
	"net/http"
	"os"
	"time"

	"github.com/tailscale/tailcat"
)

const (
	workspacePort = 8080
	dialTimeout   = 15 * time.Second
)

// The launcher sends credentials over stdin and holds that pipe open while
// the native app runs. No credential goes into argv, the environment, or logs.
func main() {
	if len(os.Args) == 2 && os.Args[1] == "--generate-device" {
		if err := json.NewEncoder(os.Stdout).Encode(newDevice()); err != nil {
			os.Exit(1)
		}
		return
	}
	if len(os.Args) != 1 {
		os.Exit(2)
	}
	input := bufio.NewScanner(os.Stdin)
	input.Buffer(make([]byte, 512), maxActivationBytes+512)
	if !input.Scan() {
		fmt.Println("invalid-key")
		return
	}
	activation, privateKey, failure := parseConnection(input.Bytes())
	if failure != "" {
		fmt.Println(failure)
		return
	}
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	go func() {
		_, _ = io.Copy(io.Discard, os.Stdin)
		cancel()
	}()
	client := tailcat.NewClient(activation.Address)
	client.Key = privateKey
	client.Logf = func(string, ...any) {}
	defer client.Close()
	if !healthy(ctx, client) {
		fmt.Println("unreachable")
		return
	}
	if os.Getenv("SUBTRACT_LATENCY_TRACE") == "1" {
		go traceConnection(ctx, client)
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

func traceConnection(ctx context.Context, client *tailcat.Client) {
	ticker := time.NewTicker(5 * time.Second)
	defer ticker.Stop()
	for ctx.Err() == nil {
		ping, cancel := context.WithTimeout(ctx, 3*time.Second)
		result, err := client.DiscoPing(ping)
		cancel()
		if err == nil {
			route := "regional-derp"
			if result.Endpoint != "" {
				route = "direct"
			}
			fmt.Fprintf(os.Stderr, "subtract_tailcat route=%s rtt_ms=%.2f\n", route, result.LatencySeconds*1e3)
		}
		select {
		case <-ctx.Done():
			return
		case <-ticker.C:
		}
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
