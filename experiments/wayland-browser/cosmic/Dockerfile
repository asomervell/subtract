# syntax=docker/dockerfile:1
FROM wland AS browser
FROM smithay AS native-bridge

FROM python:3.13-slim-bookworm AS theme
WORKDIR /src
COPY palette.json ./
COPY assets/wallpapers ./assets/wallpapers
COPY scripts/build_configs.py scripts/build_branding.py scripts/build_icons.py ./scripts/
RUN python3 scripts/build_configs.py

FROM ubuntu:26.04@sha256:d66b366dac61b575bee2aef07e9c26e8070096fbe84a3d4d3eb0da069b5d76db AS base
ARG DEBIAN_FRONTEND=noninteractive
ARG COSMIC_EDIT_VERSION=1.12.0~1795556220~26.04~a741508
ARG COSMIC_FILES_VERSION=1.12.0~1795554510~26.04~f120c0c
ARG COSMIC_TERM_VERSION=1.12.0~1795559760~26.04~92b3fb5
RUN apt-get update -qq \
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
        "cosmic-edit=$COSMIC_EDIT_VERSION" "cosmic-files=$COSMIC_FILES_VERSION" \
        "cosmic-term=$COSMIC_TERM_VERSION" dbus-daemon fonts-dejavu-core fonts-inter \
        fonts-jetbrains-mono libegl-mesa0 libgl1-mesa-dri libgles2 \
    && apt-get purge -y gpg \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --create-home --user-group --shell /bin/bash --uid 10001 workspace \
    && install -d -o workspace -g workspace /workspace \
    && ! command -v Xwayland
COPY --from=theme /src/generated/cosmic /usr/share/subtract/cosmic
COPY --from=theme /src/generated/wallpapers /usr/share/backgrounds/subtract
COPY --from=theme /src/generated/icons /usr/share/icons
COPY --from=theme /src/generated/applications /usr/share/subtract/applications
COPY --chmod=755 experiments/wayland-browser/cosmic/session.sh /usr/local/bin/subtract-cosmic-session
COPY --chmod=755 experiments/wayland-browser/cosmic/start-components.sh /usr/local/bin/subtract-cosmic-components
COPY --chmod=755 experiments/wayland-browser/cosmic/health.sh /usr/local/bin/subtract-cosmic-health
ENV HOME=/home/workspace SUBTRACT_COSMIC_MODE=apps
USER 10001:10001
WORKDIR /workspace
EXPOSE 8080
HEALTHCHECK CMD ["/usr/local/bin/subtract-cosmic-health"]
ENTRYPOINT ["/usr/local/bin/subtract-cosmic-session"]

FROM base AS native
USER root
RUN apt-get update -qq \
    && apt-get install -y --no-install-recommends libpixman-1-0 libxkbcommon0 xkb-data \
    && rm -rf /var/lib/apt/lists/*
COPY --from=native-bridge /usr/local/bin/wayland-browser /usr/local/bin/
COPY --from=native-bridge /app/web /app/web
COPY --chmod=755 experiments/wayland-browser/cosmic/start-smithay-apps.sh /usr/local/bin/subtract-cosmic-from-smithay
ENV SUBTRACT_COSMIC_MODE=native \
    WAYLAND_BROWSER_LISTEN=0.0.0.0:8080 \
    WAYLAND_BROWSER_WEB=/app/web \
    WAYLAND_BROWSER_DEMO=/usr/local/bin/subtract-cosmic-from-smithay
USER 10001:10001

FROM base AS apps
COPY --from=browser /usr/local/bin/wlandr /usr/local/bin/
COPY --from=browser /app/web /app/web

FROM apps AS desktop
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
