FROM ubuntu:26.04
ENV DEBIAN_FRONTEND=noninteractive
COPY pop-os-archive.gpg /usr/share/keyrings/pop-os-archive.gpg
RUN printf '%s\n' 'Types: deb' 'URIs: http://apt.pop-os.org/release' 'Suites: resolute' 'Components: main' 'Signed-By: /usr/share/keyrings/pop-os-archive.gpg' > /etc/apt/sources.list.d/cosmic.sources \
 && printf '%s\n' 'Package: *' 'Pin: release o=pop-os-release' 'Pin-Priority: 100' '' 'Package: cosmic-* libcosmic* xdg-desktop-portal-cosmic pop-fonts pop-icon-theme pop-sound-theme' 'Pin: release o=pop-os-release' 'Pin-Priority: 600' > /etc/apt/preferences.d/cosmic \
 && apt-get update -qq \
 && apt-get install -y --no-install-recommends cosmic-session sway dbus python3 python3-gi gir1.2-gtk-3.0 libgl1-mesa-dri libegl1 libgles2 mesa-utils cosmic-randr procps util-linux tini ffmpeg ca-certificates \
 && rm -rf /var/lib/apt/lists/*
RUN getent passwd ubuntu >/dev/null || useradd -m -u 1000 -s /bin/bash ubuntu
COPY wayvnc.deb /tmp/wayvnc.deb
RUN apt-get update -qq && apt-get install -y --no-install-recommends /tmp/wayvnc.deb cosmic-term \
 && rm -rf /var/lib/apt/lists/* /tmp/wayvnc.deb
COPY remote/ /usr/share/subtract/remote/
COPY subtract-remote /usr/bin/subtract-remote
COPY benchmark_remote_render.py /opt/subtract/benchmark_remote_render.py
COPY entrypoint.sh /opt/subtract/entrypoint.sh
COPY probe_egl.py managed-probe.py /opt/subtract/
# A container has a private D-Bus session, without a systemd user manager.
RUN sed -i 's|/usr/bin/start-cosmic --in-login-shell|/usr/bin/cosmic-session|' /usr/share/subtract/remote/desktop.sh \
 && chmod +x /usr/share/subtract/remote/*.sh /usr/share/subtract/remote/*.py /opt/subtract/entrypoint.sh
ENV NVIDIA_DRIVER_CAPABILITIES=compute,utility,graphics,video,display
ENTRYPOINT ["/usr/bin/tini", "--", "/opt/subtract/entrypoint.sh"]
