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
    if [ -f /build-context/Subtract-Team-Pilot.zip ]; then \
        install -Dm0444 /build-context/Subtract-Team-Pilot.zip /opt/subtract-download/Subtract-Team-Pilot.zip; \
    fi
COPY --from=build /src/target/release/subtract-dashboard /usr/local/bin/subtract-dashboard
ENV APP_ENV=production SERVER_HOST=0.0.0.0 SERVER_PORT=8080
USER 65532:65532
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/subtract-dashboard"]
CMD ["serve"]
