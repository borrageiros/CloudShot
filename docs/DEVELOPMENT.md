# Development

How to build, check and package CloudShot. For the rules every change
follows, read [CLAUDE.md](../CLAUDE.md), [ARCHITECTURE.md](ARCHITECTURE.md)
and [CONVENTIONS.md](CONVENTIONS.md).

## Targets

| OS | 64-bit | 32-bit | Portable | Installer |
|---|---|---|---|---|
| Windows | `x86_64-pc-windows-msvc` | `i686-pc-windows-msvc` | `.zip` (exe + Tesseract) | `.exe` (NSIS, per-user) |
| Linux | `x86_64-unknown-linux-gnu` | `i686-unknown-linux-gnu` | `.tar.gz` | `.deb`, `.AppImage` (64-bit only) |
| macOS | `x86_64-apple-darwin` (Intel), `aarch64-apple-darwin` (Apple Silicon) | — (macOS dropped 32-bit in 10.15) | `.zip` (`CloudShot.app` + Tesseract) | `.dmg` |

## Everyday commands

```sh
cargo run
scripts/check.sh          # everything CI checks: fmt, clippy, tests, docs, cross-target lint
scripts/check.sh --quick  # skip cross-target lint
```

Type-check another target without linking:

```sh
rustup target add i686-pc-windows-msvc
cargo clippy --target i686-pc-windows-msvc
```

After an intentional visual change to the renderer, regenerate the golden
images and review them:

```sh
UPDATE_GOLDEN=1 cargo test --test render_golden
```

## Distribution

Installers need [`cargo-packager`](https://github.com/crabnebula-dev/cargo-packager):

```sh
cargo install cargo-packager --locked
```

Linux / macOS:

```sh
scripts/dist.sh <target> [portable|installer|all]
scripts/dist.sh x86_64-unknown-linux-gnu all
scripts/dist.sh i686-unknown-linux-gnu portable     # needs gcc-multilib
scripts/dist.sh aarch64-apple-darwin all
```

Windows (PowerShell):

```powershell
scripts\dist.ps1 -Target x86_64-pc-windows-msvc -Kind all -Tesseract target\tesseract\x64-windows-static\tesseract
scripts\dist.ps1 -Target i686-pc-windows-msvc -Kind portable
```

OCR: Windows and macOS packages bundle Tesseract, built from source with
vcpkg (a few minutes the first time) together with the English and Spanish
models:

```sh
scripts/tesseract.sh arm64-osx-cloudshot        # macOS; then
CLOUDSHOT_TESSERACT=target/tesseract/arm64-osx-cloudshot/tesseract scripts/dist.sh aarch64-apple-darwin all
scripts\tesseract.ps1 -Triplet x64-windows-static   # Windows (PowerShell)
```

Linux packages depend on the distribution's `tesseract-ocr` instead.

Artefacts land in `dist/` as `CloudShot-<version>-<os>-<arch>[-portable].<ext>`.
Each OS builds its own installer formats; use CI to get all of them.

### CI / releases

- `.github/workflows/ci.yml`: `scripts/check.sh` plus lint, build and test on
  all 6 targets for every push and PR.
- `.github/workflows/release.yml`: on a `vX.Y.Z` tag, builds and packages
  every target and creates a draft release with the artefacts and
  `SHA256SUMS.txt`.
- `.github/workflows/pages.yml`: publishes `site/` to the `gh-pages` branch
  (GitHub Pages) when it changes on `main`, or when run by hand. The branch
  is replaced by exactly the files of `site/`.

## Notes

- **Windows DPI:** the manifest declares per-monitor DPI awareness v2. Without
  it Windows scales the app, and captures come out blurry or offset at
  scaling above 100 %.
- **macOS:** capturing the screen requires the *Screen Recording* permission.
  Distribution outside your machine needs signing and notarisation.
- **Windows SmartScreen** warns about unsigned executables.

## Licences

The bundled font Noto Sans is licensed under the SIL Open Font License; see
[assets/fonts/NotoSans-OFL.txt](../assets/fonts/NotoSans-OFL.txt).

## Documentation

| Document | Contents |
|---|---|
| [CLAUDE.md](../CLAUDE.md) | rules for AI agents (and a good summary for humans) |
| [ARCHITECTURE.md](ARCHITECTURE.md) | crate layout, layers, coordinate spaces, runtime model |
| [CONVENTIONS.md](CONVENTIONS.md) | mandatory coding conventions |
| [BEHAVIOUR.md](BEHAVIOUR.md) | behaviour specification: sizes, colours, texts, defaults, rules |
| [RELEASE.md](RELEASE.md) | release checklist, known limitations, verification status |

