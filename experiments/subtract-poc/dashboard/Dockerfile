# syntax=docker/dockerfile:1

FROM rust:1.99.1-slim-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
ADD --checksum=sha256:9ba000312920fc8033d9d59b9b6ba8b18fbed8dc989fb6bdfeab3e8df9c67a7f \
    https://truststore.pki.rds.amazonaws.com/us-west-1/us-west-1-bundle.pem /etc/subtract-poc/rds-ca.pem
RUN chmod 0444 /etc/subtract-poc/rds-ca.pem
RUN --mount=type=bind,source=.,target=/build-context \
    for archive in Subtract-Team-Pilot.zip Subtract-Pilot-Preview-Apple-Silicon.zip; do \
        if [ -f "/build-context/$archive" ]; then \
            install -Dm0444 "/build-context/$archive" "/opt/subtract-download/$archive"; \
        fi; \
    done
COPY --from=build /src/target/release/subtract-dashboard /usr/local/bin/subtract-dashboard
ENV APP_ENV=production SERVER_HOST=0.0.0.0 SERVER_PORT=8080
USER 65532:65532
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/subtract-dashboard"]
CMD ["serve"]
