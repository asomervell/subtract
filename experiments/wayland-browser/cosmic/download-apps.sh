#!/bin/sh
set -eu

# Versions come from the vendors' release feeds. Pin the artifacts for repeatable builds.
case "$1" in
    arm64)
        grok_arch=arm64
        grok_sha=37b1a0d6a2b4dadc0c0a85457fd9f1dbb61f73d08fa83613dc981fe15f46b761
        omp_arch=arm64
        omp_sha=3a4a9be722fcec4831627c53afa1fc69ab18cbe8f3a98b1f3a8b5122425ddec4
        ;;
    amd64)
        grok_arch=x64
        grok_sha=253f95993d4892ed3fe02a883dd45b130b7b0bdf51e852061d30970b10cd5046
        omp_arch=x64
        omp_sha=2f1c455f5c29d349608971fbb0f2b188e94868924fd447ef5107ac43209463f5
        ;;
    *) printf 'Unsupported workspace architecture %s\n' "$1" >&2; exit 1 ;;
esac

download() {
    curl -fsSL --retry 3 "$1" -o "$2"
    printf '%s  %s\n' "$3" "$2" | sha256sum -c -
}

grok_version=1.4.0
grok_build=8ef34a36b025f83373979ccacad03c8db4a01324
omp_version=v19.4.0
omp_source="https://raw.githubusercontent.com/can1357/oh-my-pi/$omp_version"

mkdir -p "$2"
cd "$2"
download "https://downloads.cursor.com/grokbot/stable/$grok_build/linux/$grok_arch/grok-bot_${grok_version}_$1.deb" \
    grok-bot.deb "$grok_sha"
download "https://github.com/can1357/oh-my-pi/releases/download/$omp_version/omp-linux-$omp_arch" \
    omp "$omp_sha"
download "$omp_source/packages/collab-web/public/favicon.svg" oh-my-pi.svg \
    9419975a0c24961341221c4cec18703db26a989fa037768f92cda74e3769fe05
curl -fsSL --retry 3 "$omp_source/LICENSE" -o oh-my-pi-license
chmod 755 omp
