#!/bin/sh
set -eu

export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y --no-install-recommends gpg
install -d -m 755 /etc/apt/keyrings
key=/etc/apt/keyrings/packages.mozilla.org.asc
curl -fsSL --retry 3 https://packages.mozilla.org/apt/repo-signing-key.gpg -o "$key"
gnupg_dir=$(mktemp -d)
trap 'rm -r "$gnupg_dir"' EXIT
fingerprint=$(gpg --batch --homedir "$gnupg_dir" --show-keys --with-colons "$key" | awk -F: '
    $1 == "pub" { primary = 1; next }
    $1 == "fpr" && primary { print $10; primary = 0 }
')
test "$fingerprint" = 35BAA0B33E9EB396F59CA838C0BA5CE6DC6315A3

cat > /etc/apt/sources.list.d/mozilla.sources <<'EOF'
Types: deb
URIs: https://packages.mozilla.org/apt
Suites: mozilla
Components: main
Signed-By: /etc/apt/keyrings/packages.mozilla.org.asc
EOF

cat > /etc/apt/preferences.d/mozilla <<'EOF'
Package: firefox-esr
Pin: origin packages.mozilla.org
Pin-Priority: 700

Package: *
Pin: origin packages.mozilla.org
Pin-Priority: -1
EOF

apt-get update -qq
# Register only the opt-in Subtract launcher, including when APT upgrades the package.
printf '%s\n' 'path-exclude=/usr/share/applications/firefox-esr.desktop' \
    'path-exclude=/usr/bin/firefox' > /etc/dpkg/dpkg.cfg.d/subtract-firefox
apt-get install -y --no-install-recommends firefox-esr
update-alternatives --remove x-www-browser /usr/bin/firefox-esr
update-alternatives --remove gnome-www-browser /usr/bin/firefox-esr
apt-get purge -y gpg
rm -rf /var/lib/apt/lists/*
