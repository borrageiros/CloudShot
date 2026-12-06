#!/usr/bin/env bash
# Builds and packages CloudShot for Linux and macOS.
#
#   scripts/dist.sh <target-triple> [portable|installer|all]
#
# Examples:
#   scripts/dist.sh x86_64-unknown-linux-gnu all
#   scripts/dist.sh i686-unknown-linux-gnu portable
#   scripts/dist.sh aarch64-apple-darwin installer
#
# Output in dist/:
#   portable   -> Linux: .tar.gz with the binary  · macOS: .zip with CloudShot.app
#   installer  -> Linux: .deb (+ .AppImage on x86_64) · macOS: .dmg
#
# macOS: set CLOUDSHOT_TESSERACT to the folder made by scripts/tesseract.sh to
# bundle the OCR engine in CloudShot.app/Contents/Resources/tesseract. Linux
# packages use the system Tesseract (a .deb dependency).
#
# Installers require cargo-packager:  cargo install cargo-packager --locked
# (For Windows use scripts/dist.ps1)
set -euo pipefail

TARGET="${1:-}"
KIND="${2:-all}"

if [[ -z "$TARGET" ]]; then
    sed -n '2,20p' "$0" | sed 's/^# \{0,1\}//'
    exit 1
fi

case "$KIND" in portable | installer | all) ;; *)
    echo "Unknown kind: $KIND (use portable, installer or all)" >&2
    exit 1
    ;;
esac

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

NAME="cloudshot"
PRODUCT="CloudShot"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)"

case "$TARGET" in
    *-linux-*) OS="linux" ;;
    *-apple-darwin) OS="macos" ;;
    *)
        echo "Unsupported target for this script: $TARGET (Windows? use scripts/dist.ps1)" >&2
        exit 1
        ;;
esac

case "$TARGET" in
    x86_64-*) ARCH="x64" ;;
    i686-* | i586-*) ARCH="x86" ;;
    aarch64-*) ARCH="arm64" ;;
    *) ARCH="${TARGET%%-*}" ;;
esac

DIST="$ROOT/dist"
BIN_DIR="${CARGO_TARGET_DIR:-$ROOT/target}/$TARGET/release"
STAGE="$ROOT/target/dist-stage/$TARGET"
BASENAME="$PRODUCT-$VERSION-$OS-$ARCH"

mkdir -p "$DIST"
rm -rf "$STAGE"
mkdir -p "$STAGE"

echo "==> Building $NAME $VERSION for $TARGET"
rustup target add "$TARGET" >/dev/null
cargo build --release --locked --target "$TARGET"

# Runs cargo-packager with the given formats.
package() {
    local formats="$1"
    if ! cargo packager --version >/dev/null 2>&1; then
        echo "cargo-packager is missing: cargo install cargo-packager --locked" >&2
        exit 1
    fi
    echo "==> Packaging ($formats)"
    cargo packager --release --target "$TARGET" --formats "$formats" --out-dir "$STAGE/pkg"
}

# Copies one artefact to dist/ with a uniform name.
collect() {
    local pattern="$1" suffix="$2"
    local file
    file="$(find "$STAGE/pkg" -maxdepth 2 -name "$pattern" | head -n1)"
    if [[ -z "$file" ]]; then
        echo "No $pattern found in $STAGE/pkg" >&2
        exit 1
    fi
    cp "$file" "$DIST/$BASENAME$suffix"
    echo "    -> dist/$BASENAME$suffix"
}

# cargo-packager writes only `Depends:`; zenity (error message boxes) is
# useful but not required, so it is added as `Recommends:`.
recommend_zenity() {
    local deb="$1" dir="$STAGE/deb-edit"
    rm -rf "$dir"
    dpkg-deb -R "$deb" "$dir"
    grep -q '^Recommends:' "$dir/DEBIAN/control" ||
        sed -i '/^Depends:/a Recommends: zenity' "$dir/DEBIAN/control"
    dpkg-deb --root-owner-group -b "$dir" "$deb" >/dev/null
}

# Puts the pinned AppImage tools (packaging/linux/appimage-tools.txt) where
# cargo-packager looks for them, so it does not download moving
# "continuous" builds. Mode 0755: AppRun is copied into the AppImage, and
# the 0764 cargo-packager gives it would stop other users from running it.
appimage_tools() {
    local dir="${XDG_CACHE_HOME:-$HOME/.cache}/.cargo-packager/AppImage"
    mkdir -p "$dir"
    grep -v '^#' "$ROOT/packaging/linux/appimage-tools.txt" | while read -r file sha url; do
        [[ -z "$file" ]] && continue
        if [[ "$(sha256sum "$dir/$file" 2>/dev/null | cut -d' ' -f1)" != "$sha" ]]; then
            curl -sSfL -o "$dir/$file" "$url"
            if [[ "$(sha256sum "$dir/$file" | cut -d' ' -f1)" != "$sha" ]]; then
                echo "Checksum mismatch for $url" >&2
                rm -f "$dir/$file"
                exit 1
            fi
        fi
        chmod 0755 "$dir/$file"
    done
}

if [[ "$OS" == "linux" ]]; then
    if [[ "$KIND" == "portable" || "$KIND" == "all" ]]; then
        echo "==> Portable"
        PORT="$STAGE/$BASENAME"
        mkdir -p "$PORT"
        cp "$BIN_DIR/$NAME" "$PORT/"
        cp assets/icons/icon.png "$PORT/$NAME.png"
        cp README.md LICENSE "$PORT/"
        tar -C "$STAGE" -czf "$DIST/$BASENAME-portable.tar.gz" "$BASENAME"
        echo "    -> dist/$BASENAME-portable.tar.gz"
    fi
    if [[ "$KIND" == "installer" || "$KIND" == "all" ]]; then
        # AppImage only on x86_64/arm64: AppImage tooling has no reliable
        # i386 binaries.
        if [[ "$ARCH" == "x86" ]]; then
            package deb
        else
            # linuxdeploy starts its AppImage plugin as an AppImage too; without
            # FUSE (containers, CI runners) that fails with exit code 127
            # unless AppImages extract themselves instead of mounting.
            export APPIMAGE_EXTRACT_AND_RUN=1
            [[ "$ARCH" == "x64" ]] && appimage_tools
            package deb,appimage
            collect "*.AppImage" ".AppImage"
        fi
        collect "*.deb" ".deb"
        recommend_zenity "$DIST/$BASENAME.deb"
    fi
else
    # macOS: cargo-packager builds CloudShot.app; Tesseract is added to it
    # afterwards, so the .dmg is made here rather than by cargo-packager.
    package app
    APP="$(find "$STAGE/pkg" -maxdepth 2 -name "$PRODUCT.app" -type d | head -n1)"
    if [[ -n "${CLOUDSHOT_TESSERACT:-}" ]]; then
        [[ -x "$CLOUDSHOT_TESSERACT/tesseract" ]] || {
            echo "No tesseract executable in $CLOUDSHOT_TESSERACT" >&2
            exit 1
        }
        echo "==> Bundling Tesseract"
        rm -rf "$APP/Contents/Resources/tesseract"
        cp -R "$CLOUDSHOT_TESSERACT" "$APP/Contents/Resources/tesseract"
    else
        echo "warning: CLOUDSHOT_TESSERACT not set: the app has no OCR engine" >&2
    fi
    cp LICENSE "$APP/Contents/Resources/LICENSE"
    # Ad-hoc signature (no Developer ID yet): Apple Silicon refuses to run
    # unsigned code, and the bundle changed after cargo-packager signed it.
    if [[ -x "$APP/Contents/Resources/tesseract/tesseract" ]]; then
        codesign --force --sign - "$APP/Contents/Resources/tesseract/tesseract"
    fi
    codesign --force --deep --sign - "$APP"
    if [[ "$KIND" == "portable" || "$KIND" == "all" ]]; then
        ditto -c -k --keepParent "$APP" "$DIST/$BASENAME-portable.zip"
        echo "    -> dist/$BASENAME-portable.zip"
    fi
    if [[ "$KIND" == "installer" || "$KIND" == "all" ]]; then
        DMG_ROOT="$STAGE/dmg"
        rm -rf "$DMG_ROOT"
        mkdir -p "$DMG_ROOT"
        cp -R "$APP" "$DMG_ROOT/"
        ln -s /Applications "$DMG_ROOT/Applications"
        hdiutil create -quiet -volname "$PRODUCT" -srcfolder "$DMG_ROOT" -ov -format UDZO "$DIST/$BASENAME.dmg"
        echo "    -> dist/$BASENAME.dmg"
    fi
fi

echo "==> Done"
