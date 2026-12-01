# Contributing to Subtract

Issues and pull requests are welcome at
[asomervell/subtract](https://github.com/asomervell/subtract).

Describe the behavior you want to change and keep patches focused. For desktop
changes, include the operating system, architecture, COSMIC version, display
scale, and screenshots or steps that reproduce the issue.

## Development checks

```sh
python3 -m unittest discover -s tests
make build
```

On Linux, use `make deb` to build the main package. The native settings app and
dock applets need the dependencies listed in `.github/workflows/release.yml`.
See [README.md](README.md) for setup and [docs/remote-desktop.md](docs/remote-desktop.md)
for remote desktop work.

## Contribution licensing

Unless you explicitly state otherwise, original contributions intentionally
submitted for inclusion are under Apache-2.0, as described in section 5 of
[LICENSE](LICENSE). Only submit material you have the right to contribute.
No separate contributor license agreement is required.

Changes to upstream-derived files and patches retain the applicable upstream
license: MPL-2.0 for libcosmic, GPL-3.0-only for cosmic-applets, and ISC for
NeatVNC. Preserve existing notices, identify upstream sources and revisions,
and update [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) when adding or
changing third-party material.
