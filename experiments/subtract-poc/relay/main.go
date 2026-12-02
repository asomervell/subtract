package main

import (
	"context"
	"encoding/json"
	"errors"
	"io"
	"log"
	"net/http"
	"os"
	"os/signal"
	"syscall"
	"time"

	"github.com/jackc/pgx/v5/pgxpool"
	"tailscale.com/tailcfg"
)

const (
	admissionAddress = "127.0.0.1:9765"
	lookupTimeout    = 2 * time.Second
	maxRequestBytes  = 1024
)

type lookupNode func(context.Context, string) (bool, error)

func admission(lookup lookupNode) http.Handler {
	mux := http.NewServeMux()
	mux.HandleFunc("POST /admit", func(w http.ResponseWriter, r *http.Request) {
		decoder := json.NewDecoder(http.MaxBytesReader(w, r.Body, maxRequestBytes))
		var request tailcfg.DERPAdmitClientRequest
		if err := decoder.Decode(&request); err != nil || request.NodePublic.IsZero() {
			http.Error(w, "invalid node key", http.StatusBadRequest)
			return
		}
		if err := decoder.Decode(new(any)); err != io.EOF {
			http.Error(w, "invalid request body", http.StatusBadRequest)
			return
		}

		ctx, cancel := context.WithTimeout(r.Context(), lookupTimeout)
		defer cancel()
		allowed, err := lookup(ctx, request.NodePublic.String())
		if err != nil {
			log.Print("relay admission lookup failed")
			http.Error(w, "admission unavailable", http.StatusServiceUnavailable)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(tailcfg.DERPAdmitClientResponse{Allow: allowed})
	})
	return mux
}

func poolConfig(databaseURL string) (*pgxpool.Config, error) {
	if databaseURL == "" {
		return nil, errors.New("DATABASE_URL is required")
	}
	config, err := pgxpool.ParseConfig(databaseURL)
	if err != nil {
		return nil, errors.New("DATABASE_URL could not be parsed")
	}
	tlsConfig := config.ConnConfig.TLSConfig
	if tlsConfig == nil || tlsConfig.InsecureSkipVerify || tlsConfig.ServerName == "" || len(config.ConnConfig.Fallbacks) != 0 {
		return nil, errors.New("DATABASE_URL must verify the database certificate and hostname with sslmode=verify-full")
	}
	config.MaxConns = 4
	config.ConnConfig.ConnectTimeout = lookupTimeout
	return config, nil
}

func main() {
	config, err := poolConfig(os.Getenv("DATABASE_URL"))
	if err != nil {
		log.Fatal(err)
	}
	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()
	pool, err := pgxpool.NewWithConfig(ctx, config)
	if err != nil {
		log.Fatal("could not initialize relay database pool")
	}
	defer pool.Close()

	srv := &http.Server{
		Addr: admissionAddress,
		Handler: admission(func(ctx context.Context, nodeKey string) (bool, error) {
			var exists bool
			err := pool.QueryRow(ctx,
				"SELECT EXISTS (SELECT 1 FROM public.active_relay_nodes WHERE node_key = $1)",
				nodeKey).Scan(&exists)
			return exists, err
		}),
		ReadHeaderTimeout: 2 * time.Second,
		ReadTimeout:       3 * time.Second,
		WriteTimeout:      4 * time.Second,
		IdleTimeout:       15 * time.Second,
		MaxHeaderBytes:    4096,
	}
	go func() {
		<-ctx.Done()
		shutdown, cancel := context.WithTimeout(context.Background(), 4*time.Second)
		defer cancel()
		if err := srv.Shutdown(shutdown); err != nil {
			_ = srv.Close()
		}
	}()
	if err := srv.ListenAndServe(); err != nil && !errors.Is(err, http.ErrServerClosed) {
		log.Fatal("could not serve loopback relay admission")
	}
}
