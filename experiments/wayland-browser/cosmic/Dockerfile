# syntax=docker/dockerfile:1
FROM wland AS browser
FROM smithay AS native-bridge
FROM rust:1.98-slim-bookworm AS toolkit-rust

FROM python:3.13-slim-bookworm AS theme
WORKDIR /src
COPY palette.json ./
COPY assets/wallpapers ./assets/wallpapers
COPY scripts/build_configs.py scripts/build_branding.py scripts/build_icons.py ./scripts/
RUN python3 scripts/build_configs.py \
    && mkdir -p /workspace-assets/icons/light /workspace-assets/icons/dark /workspace-assets/wallpapers \
    && for application in CosmicEdit CosmicFiles CosmicTerm; do \
        cp -L "generated/icons/Subtract-Glass-Light/scalable/apps/com.system76.$application.svg" /workspace-assets/icons/light/; \
        cp -L "generated/icons/Subtract-Glass-Dark/scalable/apps/com.system76.$application.svg" /workspace-assets/icons/dark/; \
    done \
    && cp generated/wallpapers/foggy-light.jpg generated/wallpapers/foggy-dark.jpg /workspace-assets/wallpapers/

FROM ubuntu:26.04@sha256:d66b366dac61b575bee2aef07e9c26e8070096fbe84a3d4d3eb0da069b5d76db AS workspace-downloads
ARG TARGETARCH
RUN apt-get update -qq && apt-get install -y --no-install-recommends ca-certificates curl
COPY --chmod=755 experiments/wayland-browser/cosmic/download-apps.sh /usr/local/bin/subtract-download-apps
RUN /usr/local/bin/subtract-download-apps "$TARGETARCH" /artifacts

FROM ubuntu:26.04@sha256:d66b366dac61b575bee2aef07e9c26e8070096fbe84a3d4d3eb0da069b5d76db AS base
ARG DEBIAN_FRONTEND=noninteractive
ARG COSMIC_EDIT_VERSION=1.12.0~1795556220~26.04~a741508
ARG COSMIC_FILES_VERSION=1.12.0~1795554510~26.04~f120c0c
ARG COSMIC_TERM_VERSION=1.12.0~1795559760~26.04~92b3fb5
RUN --mount=type=bind,from=workspace-downloads,source=/artifacts/grok-bot.deb,target=/tmp/grok-bot.deb,readonly \
    apt-get update -qq \
    && apt-get install -y --no-install-recommends ca-certificates curl gpg \
    && curl -fsSL 'https://keyserver.ubuntu.com/pks/lookup?op=get&search=0x204DD8AEC33A7AFF' -o /tmp/system76-key \
    && fingerprints="$(gpg --show-keys --with-colons /tmp/system76-key | awk -F: '$1 == "pub" { primary = 1; next }; $1 == "fpr" && primary { print $10; primary = 0 }')" \
    && test "$fingerprints" = 63C46DF0140D738961429F4E204DD8AEC33A7AFF \
    && gpg --dearmor -o /usr/share/keyrings/pop-os-archive.gpg /tmp/system76-key \
    && rm /tmp/system76-key \
    && printf 'Types: deb\nURIs: https://apt.pop-os.org/release\nSuites: resolute\nComponents: main\nSigned-By: /usr/share/keyrings/pop-os-archive.gpg\n' > /etc/apt/sources.list.d/system76.sources \
    && printf 'Package: cosmic-* libcosmic* xdg-desktop-portal-cosmic pop-fonts pop-icon-theme pop-sound-theme\nPin: release o=pop-os-release\nPin-Priority: 600\n\nPackage: *\nPin: release o=pop-os-release\nPin-Priority: 100\n' > /etc/apt/preferences.d/system76-cosmic \
    && apt-get update -qq \
    && apt-get install -y --no-install-recommends \
        "cosmic-edit=$COSMIC_EDIT_VERSION" "cosmic-files=$COSMIC_FILES_VERSION" cosmic-icons \
        "cosmic-term=$COSMIC_TERM_VERSION" /tmp/grok-bot.deb dbus-daemon foot fonts-dejavu-core \
        fonts-inter fonts-jetbrains-mono git gsettings-desktop-schemas libegl-mesa0 \
        libgl1-mesa-dri libgles2 libglib2.0-bin nginx-light xdg-desktop-portal xdg-desktop-portal-gtk \
    && apt-get purge -y gpg \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --create-home --user-group --shell /bin/bash --uid 10001 workspace \
    && install -d -o workspace -g workspace /workspace \
    && ln -s /workspace/.config/omp /home/workspace/.omp \
    && sed -i 's|^Exec=grok-bot |Exec=/usr/local/bin/subtract-grok-bot |' /usr/share/applications/grok-bot.desktop \
    && install -D -m 644 /usr/share/icons/hicolor/128x128/apps/grok-bot.png /app/web/workspace-assets/icons/grok-bot.png \
    && ! command -v Xorg \
    && ! command -v Xwayland
COPY --from=theme /src/generated/cosmic /usr/share/subtract/cosmic
COPY --from=theme /src/generated/wallpapers /usr/share/backgrounds/subtract
COPY --from=theme /src/generated/icons /usr/share/icons
COPY --from=theme /src/generated/applications /usr/share/subtract/applications
COPY --from=theme /workspace-assets /app/web/workspace-assets
COPY --from=workspace-downloads /artifacts/omp /usr/local/bin/omp
COPY --from=workspace-downloads /artifacts/oh-my-pi.svg /app/web/workspace-assets/icons/oh-my-pi.svg
COPY --from=workspace-downloads /artifacts/oh-my-pi.svg /usr/share/icons/hicolor/scalable/apps/com.subtractos.OhMyPi.svg
COPY --from=workspace-downloads /artifacts/oh-my-pi-license /usr/share/doc/oh-my-pi/copyright
COPY --from=native-bridge /usr/local/bin/subtract-appearance /usr/local/bin/
COPY experiments/wayland-browser/cosmic/appearance-proxy.conf /etc/subtract/appearance-proxy.conf
COPY experiments/wayland-browser/cosmic/cosmic-portals.conf /etc/xdg/xdg-desktop-portal/cosmic-portals.conf
COPY experiments/wayland-browser/cosmic/com.subtractos.OhMyPi.desktop /usr/share/applications/
# The app bundle above pins the Grok build whose non-client controls were measured.
COPY experiments/wayland-browser/cosmic/window-controls.json /app/web/workspace-assets/window-controls.json
COPY experiments/wayland-browser/cosmic/integrated-headers.json /app/web/workspace-assets/integrated-headers.json
COPY --chmod=755 experiments/wayland-browser/cosmic/session.sh /usr/local/bin/subtract-cosmic-session
COPY --chmod=755 experiments/wayland-browser/cosmic/update-window-translucency.sh /usr/local/bin/subtract-update-window-translucency
COPY --chmod=755 experiments/wayland-browser/cosmic/start-components.sh /usr/local/bin/subtract-cosmic-components
COPY --chmod=755 experiments/wayland-browser/cosmic/health.sh /usr/local/bin/subtract-cosmic-health
COPY --chmod=755 experiments/wayland-browser/cosmic/start-grok-bot.sh /usr/local/bin/subtract-grok-bot
COPY --chmod=755 experiments/wayland-browser/cosmic/start-oh-my-pi.sh /usr/local/bin/subtract-oh-my-pi
ENV HOME=/home/workspace SUBTRACT_COSMIC_MODE=apps
USER 10001:10001
WORKDIR /workspace
EXPOSE 8080
HEALTHCHECK CMD ["/usr/local/bin/subtract-cosmic-health"]
ENTRYPOINT ["/usr/local/bin/subtract-cosmic-session"]

FROM base AS workspace-toolkit
USER root
ENV CARGO_HOME=/usr/local/cargo RUSTUP_HOME=/usr/local/rustup
ENV PATH=/usr/local/cargo/bin:$PATH
COPY --from=toolkit-rust /usr/local/cargo/bin /usr/local/cargo/bin
COPY --from=toolkit-rust /usr/local/rustup /usr/local/rustup
RUN sed -i 's/^Types: deb$/Types: deb deb-src/' /etc/apt/sources.list.d/system76.sources \
    && apt-get update -qq \
    && apt-get install -y --no-install-recommends \
        build-essential dpkg-dev just libclang-dev libglib2.0-dev libxkbcommon-dev \
        patch pkg-config python3 \
    && rustc --version
COPY experiments/wayland-browser/cosmic/toolkit/header-inset.patch /usr/local/share/subtract/header-inset.patch
COPY --chmod=755 experiments/wayland-browser/cosmic/toolkit/build-apps.sh /usr/local/bin/subtract-build-cosmic-apps
RUN --mount=type=cache,target=/var/cache/subtract-toolkit,sharing=locked \
    /usr/local/bin/subtract-build-cosmic-apps \
        "cosmic-term=$COSMIC_TERM_VERSION" "cosmic-edit=$COSMIC_EDIT_VERSION" "cosmic-files=$COSMIC_FILES_VERSION"

FROM base AS workspace-browser
USER root
RUN --mount=type=bind,source=experiments/wayland-browser/cosmic/install-firefox.sh,target=/tmp/install-firefox.sh,readonly \
    /bin/sh /tmp/install-firefox.sh \
    && install -D -m 644 /usr/share/icons/hicolor/128x128/apps/firefox-esr.png /app/web/workspace-assets/icons/firefox-esr.png
COPY --chmod=755 experiments/wayland-browser/cosmic/start-firefox.sh /usr/local/bin/subtract-firefox
COPY experiments/wayland-browser/cosmic/com.subtractos.Firefox.desktop /usr/share/applications/
COPY experiments/wayland-browser/cosmic/browser-mimeapps.list /usr/local/share/subtract/browser-defaults/mimeapps.list
USER 10001:10001

FROM workspace-browser AS native
USER root
RUN apt-get update -qq \
    && apt-get install -y --no-install-recommends libpixman-1-0 libxkbcommon0 xkb-data \
    && rm -rf /var/lib/apt/lists/*
COPY --from=native-bridge /usr/local/bin/wayland-browser /usr/local/bin/
COPY --from=native-bridge /app/web /app/web
COPY --from=workspace-toolkit /out/ /usr/bin/
COPY --chmod=755 experiments/wayland-browser/cosmic/start-smithay-apps.sh /usr/local/bin/subtract-cosmic-from-smithay
ENV SUBTRACT_COSMIC_MODE=native \
    SUBTRACT_RASTER_SCALE=2 \
    SUBTRACT_FILE_TRANSFER=1 \
    WAYLAND_BROWSER_LISTEN=0.0.0.0:8080 \
    WAYLAND_BROWSER_WEB=/app/web \
    WAYLAND_BROWSER_DEMO=/usr/local/bin/subtract-cosmic-from-smithay
USER 10001:10001

FROM base AS wland-runtime
COPY --from=browser /usr/local/bin/wlandr /usr/local/bin/
COPY --from=browser /app/web /app/web

FROM workspace-browser AS apps
COPY --from=browser /usr/local/bin/wlandr /usr/local/bin/
COPY --from=browser /app/web /app/web
COPY --from=workspace-toolkit /out/ /usr/bin/

FROM wland-runtime AS desktop
USER root
ARG COSMIC_SESSION_VERSION=1.12.0~1795553902~26.04~3eaaa04
ARG COSMIC_COMP_VERSION=0.1~1795208846~26.04~0681eaf
COPY --chmod=755 remote/configure-theme.py /usr/local/libexec/subtract-disable-remote-blur
# The upstream compositor declares an XWayland dependency. Retain package
# metadata for dpkg while omitting the program from the runtime filesystem.
RUN printf 'path-exclude=/usr/bin/Xwayland\n' > /etc/dpkg/dpkg.cfg.d/subtract-wayland-only \
    && apt-get update -qq \
    && apt-get install -y --no-install-recommends \
        "cosmic-session=$COSMIC_SESSION_VERSION" "cosmic-comp=$COSMIC_COMP_VERSION" python3 \
    && rm -rf /var/lib/apt/lists/* \
    && test ! -e /usr/bin/Xwayland
ENV SUBTRACT_COSMIC_MODE=desktop
USER 10001:10001
