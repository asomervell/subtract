FROM golang:1.27.4-bookworm AS build
WORKDIR /src
COPY go.mod go.sum ./
RUN go mod download
COPY main.go ./
RUN CGO_ENABLED=0 go build -mod=readonly -trimpath -o /out/relay-admission . \
    && CGO_ENABLED=0 go build -mod=readonly -trimpath -o /out/derper tailscale.com/cmd/derper

FROM debian:bookworm-slim
COPY --from=build /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
COPY --from=build /out/relay-admission /out/derper /usr/local/bin/
COPY entrypoint.sh /usr/local/bin/relay-entrypoint
EXPOSE 443/tcp 3478/udp
VOLUME /var/lib/derper
ENTRYPOINT ["/usr/bin/bash", "/usr/local/bin/relay-entrypoint"]
