# syntax=docker/dockerfile:1
FROM rust:1.98-slim-bookworm AS browser
WORKDIR /src
RUN rustup target add wasm32-unknown-unknown
COPY client/Cargo.toml client/Cargo.lock ./client/
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    version="$(awk -F '"' '$1 == "name = " && $2 == "wasm-bindgen" { getline; print $2; exit }' client/Cargo.lock)" \
    && test -n "$version" \
    && cargo install wasm-bindgen-cli --version "=$version" --locked
COPY scene ./scene
COPY client/src ./client/src
COPY web ./web
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    cargo build --locked --release --target wasm32-unknown-unknown --manifest-path client/Cargo.toml \
    && wasm-bindgen --target web --out-dir web/pkg --out-name desktop \
        client/target/wasm32-unknown-unknown/release/subtract_wayland_browser.wasm

FROM rust:1.98-slim-bookworm AS linux
WORKDIR /src
RUN apt-get update \
    && apt-get install -y --no-install-recommends libpixman-1-dev libxkbcommon-dev pkg-config \
    && rm -rf /var/lib/apt/lists/*
COPY Cargo.toml Cargo.lock ./
COPY scene ./scene
COPY src ./src
COPY demo ./demo
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    cargo build --locked --release \
    && cargo build --locked --release --manifest-path demo/Cargo.toml

FROM debian:bookworm-slim AS prototype
RUN apt-get update \
    && apt-get install -y --no-install-recommends libpixman-1-0 libxkbcommon0 xkb-data \
    && rm -rf /var/lib/apt/lists/*
COPY --from=linux /src/target/release/wayland-browser /usr/local/bin/
COPY --from=linux /src/target/release/subtract-appearance /usr/local/bin/
COPY --from=linux /src/demo/target/release/wayland-demo /usr/local/bin/
COPY --from=browser /src/web /app/web
ENV WAYLAND_BROWSER_WEB=/app/web \
    WAYLAND_BROWSER_LISTEN=0.0.0.0:8080
USER 10001:10001
EXPOSE 8080
ENTRYPOINT ["wayland-browser"]

FROM prototype AS workspace
USER root
RUN apt-get update \
    && apt-get install -y --no-install-recommends curl foot \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --create-home --user-group --uid 10001 workspace \
    && install -d -o 10001 -g 10001 /workspace
ENV WAYLAND_BROWSER_WORKSPACE=1 \
    WAYLAND_BROWSER_SCENE_ONLY=1 \
    SUBTRACT_WORKSPACE_DIR=/workspace \
    SUBTRACT_EDITOR_FILE=/workspace/notes.md \
    LANG=C.UTF-8
WORKDIR /workspace
USER 10001:10001

FROM prototype AS default
