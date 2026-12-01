# syntax=docker/dockerfile:1
FROM debian:bookworm-slim AS wland-assets
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl patch \
    && rm -rf /var/lib/apt/lists/*
ARG TARGETARCH
WORKDIR /assets
COPY wland/premultiplied-shm-alpha.patch ./
# Both artifacts come from wland commit 002383796c74597894915157484431dd4afdf1f0.
RUN set -eu; \
    case "$TARGETARCH" in \
        arm64) arch=arm64; relay_sha=72d7b5d68fdf1d36424e62cab7b478d90e5937715dcbce25dbaf9b58cb9ccb4c ;; \
        amd64) arch=x64; relay_sha=6e4a225d530ea4ae60c5a99914239dfdf6ecc3a478b14d49afe55fd674b7966d ;; \
        *) printf '%s\n' "Unsupported wland architecture: $TARGETARCH" >&2; exit 1 ;; \
    esac; \
    release=https://github.com/pithings/wland/releases/download/v0.1.0-261125-0023837; \
    curl -fsSL --retry 3 "$release/wlandr-linux-$arch.tar.gz" -o relay.tar.gz; \
    printf '%s  %s\n' "$relay_sha" relay.tar.gz | sha256sum -c -; \
    tar -xzf relay.tar.gz wlandr; \
    curl -fsSL --retry 3 "$release/wland.tgz" -o wland.tgz; \
    printf '%s  %s\n' a95a2be4ab6b79e758554ffc07b63dd32884b86b6a9d9fdfca289e3309840cc0 wland.tgz | sha256sum -c -; \
    tar -xzf wland.tgz; \
    patch --batch --fuzz=0 -p1 -d package/dist < premultiplied-shm-alpha.patch; \
    mkdir web; \
    cp package/LICENSE web/; \
    for module in client clipboard dnd engine input link-stream link-ws present remote-core view wm; do \
        cp "package/dist/$module.mjs" web/; \
    done; \
    cp package/dist/wland.wasm web/

FROM rust:1.98-slim-bookworm AS editor
WORKDIR /src
COPY scene ./scene
COPY demo ./demo
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    cargo build --locked --release --manifest-path demo/Cargo.toml

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends curl foot \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --gid 10001 workspace \
    && useradd --create-home --gid workspace --uid 10001 workspace \
    && install -d -o workspace -g workspace /workspace
COPY --from=wland-assets /assets/wlandr /usr/local/bin/
COPY --from=wland-assets /assets/web /app/web/vendor/wland/
COPY --from=editor /src/demo/target/release/wayland-demo /usr/local/bin/
COPY web/desktop.css /app/web/desktop.css
COPY wland/index.html wland/shell.css wland/icons.svg wland/*.js /app/web/
COPY --chmod=755 wland/session.sh /usr/local/bin/subtract-wland-session
ENV LANG=C.UTF-8 \
    SUBTRACT_EDITOR_FILE=/workspace/notes.md
WORKDIR /workspace
USER workspace
EXPOSE 8080
HEALTHCHECK --interval=5s --timeout=3s --start-period=10s \
    CMD curl --noproxy "*" --fail --silent --max-time 2 --output /dev/null http://127.0.0.1:8080/
ENTRYPOINT ["subtract-wland-session"]
