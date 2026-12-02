package main

import (
	"context"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"log"
	"net"
	"net/http"
	"os"
	"os/signal"
	"sync"
	"syscall"
	"time"

	"github.com/tailscale/tailcat"
	"tailscale.com/types/key"
)

const (
	secretDir   = "/etc/subtract-gateway"
	tunnelAddr  = ":8080"
	healthAddr  = "127.0.0.1:9081"
	healthPath  = "/healthz"
	dialTimeout = 5 * time.Second
)

func main() {
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()
	if err := run(ctx, os.Args[1:]); err != nil {
		log.Print(err)
		os.Exit(1)
	}
}

func run(ctx context.Context, args []string) error {
	if len(args) == 0 || len(args) == 1 && args[0] == "serve" {
		cfg, err := loadConfig(secretDir, os.Getenv("SUBTRACT_WORKSPACE_ENDPOINT"), os.Getenv("SUBTRACT_RELAY_HOST"))
		if err != nil {
			return err
		}
		return serve(ctx, cfg, healthAddr)
	}
	switch args[0] {
	case "keygen":
		flags := flag.NewFlagSet("keygen", flag.ContinueOnError)
		region := flags.String("region", "", "TLS DERP relay hostname")
		if err := flags.Parse(args[1:]); err != nil {
			return err
		}
		if flags.NArg() != 0 {
			return errors.New("keygen accepts only --region")
		}
		identity, err := generateIdentity(*region)
		if err != nil {
			return err
		}
		return json.NewEncoder(os.Stdout).Encode(identity)
	case "health":
		if len(args) != 1 {
			return errors.New("health takes no arguments")
		}
		client := &http.Client{Timeout: 3 * time.Second}
		if !healthy(ctx, client, healthAddr) {
			return errors.New("workspace gateway is unavailable")
		}
		return nil
	default:
		return errors.New("expected serve, keygen or health")
	}
}

func serve(ctx context.Context, cfg config, probeAddr string) error {
	ctx, cancel := context.WithCancel(ctx)
	defer cancel()
	server := &tailcat.Server{
		Key:          cfg.identity.Private,
		PresharedKey: cfg.identity.Public.PresharedKey,
		Region:       cfg.identity.Public.Region[0],
		AllowClient: func(peer key.NodePublic) bool {
			_, allowed := cfg.allowlist[peer]
			return allowed && ctx.Err() == nil
		},
		// The upstream debug log can contain connection metadata. Keep
		// this service's logs limited to its own state and failures.
		Logf: func(string, ...any) {},
	}
	listener, err := server.Listen(ctx, "tcp", tunnelAddr)
	if err != nil {
		return errors.New("could not listen on the Tailcat workspace port")
	}
	defer server.Close()
	defer listener.Close()

	if probeAddr != "" {
		probe, err := net.Listen("tcp4", probeAddr)
		if err != nil {
			return fmt.Errorf("could not open local readiness listener: %w", err)
		}
		defer probe.Close()
		client := &http.Client{
			Timeout:       2 * time.Second,
			Transport:     &http.Transport{DisableKeepAlives: true},
			CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse },
		}
		health := &http.Server{
			ReadHeaderTimeout: time.Second,
			WriteTimeout:      3 * time.Second,
			MaxHeaderBytes:    4096,
			Handler: http.HandlerFunc(func(w http.ResponseWriter, request *http.Request) {
				if request.Method != http.MethodGet || request.URL.Path != healthPath {
					http.NotFound(w, request)
					return
				}
				if !healthy(request.Context(), client, cfg.target) {
					http.Error(w, "workspace unavailable", http.StatusServiceUnavailable)
					return
				}
				w.WriteHeader(http.StatusNoContent)
			}),
		}
		go func() { _ = health.Serve(probe) }()
		defer health.Close()
	}

	context.AfterFunc(ctx, func() { _ = listener.Close() })
	var connections sync.WaitGroup
	for {
		connection, err := listener.Accept()
		if err != nil {
			stopping := ctx.Err() != nil
			cancel()
			connections.Wait()
			if stopping && errors.Is(err, net.ErrClosed) {
				return nil
			}
			return errors.New("Tailcat workspace listener stopped")
		}
		peer, identified := server.PeerKey(connection.RemoteAddr())
		if _, allowed := cfg.allowlist[peer]; !identified || !allowed || ctx.Err() != nil {
			connection.Close()
			continue
		}
		connections.Go(func() { forward(ctx, connection, cfg.target) })
	}
}

func healthy(ctx context.Context, client *http.Client, endpoint string) bool {
	request, err := http.NewRequestWithContext(ctx, http.MethodGet, "http://"+endpoint+healthPath, nil)
	if err != nil {
		return false
	}
	response, err := client.Do(request)
	if err != nil {
		return false
	}
	defer response.Body.Close()
	return response.StatusCode == http.StatusNoContent
}

func forward(ctx context.Context, incoming net.Conn, target string) {
	defer incoming.Close()
	backend, err := (&net.Dialer{Timeout: dialTimeout}).DialContext(ctx, "tcp", target)
	if err != nil {
		return
	}
	defer backend.Close()
	stop := context.AfterFunc(ctx, func() {
		backend.Close()
		incoming.Close()
	})
	defer stop()
	tailcat.ProxyConns(incoming, backend)
}

func readSecret(path string) ([]byte, error) {
	const limit = 64 << 10
	file, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	defer file.Close()
	data, err := io.ReadAll(io.LimitReader(file, limit+1))
	if len(data) > limit {
		return nil, errors.New("gateway secret exceeds its size limit")
	}
	return data, err
}
