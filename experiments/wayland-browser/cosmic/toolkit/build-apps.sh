#!/bin/sh
set -eu

archive=/var/cache/subtract-toolkit/source
build=$(mktemp -d)
trap 'rm -r "$build"' EXIT
export CARGO_TARGET_DIR=/var/cache/subtract-toolkit/target
mkdir -p "$archive" /out

for specification in "$@"; do
    package=${specification%%=*}
    version=${specification#*=}
    printf 'Building %s from signed System76 source %s\n' "$package" "$version"
    (
        cd "$archive"
        apt-get source --download-only "$specification"
    )
    source_dir=$build/$package
    descriptor=$archive/${package}_${version}.dsc
    gpgv --keyring /usr/share/keyrings/pop-os-archive.gpg "$descriptor"
    dpkg-source -x "$descriptor" "$source_dir"
    cd "$source_dir"
    just vendor-extract
    header=$(find vendor -path '*/libcosmic*/src/widget/header_bar.rs' -type f)
    test -f "$header"
    crate=${header%/src/widget/header_bar.rs}
    patch --directory "$crate" --strip=1 --fuzz=0 < /usr/local/share/subtract/header-inset.patch

    # Cargo validates every vendored source file. Update the patched files'
    # checksums without changing the package identity or dependency lockfile.
    python3 - "$crate" <<'PY'
import hashlib
import json
from pathlib import Path
import sys

crate = Path(sys.argv[1])
checksum = crate / '.cargo-checksum.json'
metadata = json.loads(checksum.read_text())
for path in ('src/widget/header_bar.rs', 'src/app/cosmic.rs'):
    if path not in metadata['files']:
        raise SystemExit(f'{path} is missing from the vendored crate checksum')
    metadata['files'][path] = hashlib.sha256((crate / path).read_bytes()).hexdigest()
checksum.write_text(json.dumps(metadata, separators=(',', ':')) + '\n')
PY

    cargo build --frozen --offline --release --bin "$package"
    install -s -m 755 "$CARGO_TARGET_DIR/release/$package" "/out/$package"
    cd /
    rm -r "$source_dir"
done
