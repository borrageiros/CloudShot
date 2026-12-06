#!/usr/bin/env bash
# Builds the Tesseract bundled with CloudShot (macOS; Linux for local tests).
#
#   scripts/tesseract.sh <vcpkg-triplet>
#
# Triplets: arm64-osx-cloudshot, x64-osx-cloudshot (packaging/tesseract/
# triplets), x64-linux (tests only: Linux packages use the system Tesseract).
# Windows: scripts/tesseract.ps1.
#
# Output: target/tesseract/<triplet>/tesseract/
#   tesseract            the executable (dependencies linked statically)
#   tessdata/            fast models (eng, spa)
#   tessdata_best/       best models (eng, spa)
#   LICENSES/            licences of Tesseract, its libraries and the models
#
# vcpkg is cloned into target/vcpkg at the commit pinned in
# packaging/tesseract/vcpkg.json; VCPKG_DEFAULT_BINARY_CACHE caches builds.
set -euo pipefail

TRIPLET="${1:-}"
if [[ -z "$TRIPLET" ]]; then
    sed -n '2,17p' "$0" | sed 's/^# \{0,1\}//'
    exit 1
fi

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SPEC="$ROOT/packaging/tesseract"
VCPKG="$ROOT/target/vcpkg"
OUT="$ROOT/target/tesseract/$TRIPLET/tesseract"
INSTALLED="$ROOT/target/tesseract/$TRIPLET/installed"
COMMIT="$(sed -n 's/.*"builtin-baseline": "\([0-9a-f]*\)".*/\1/p' "$SPEC/vcpkg.json")"

if [[ ! -d "$VCPKG/.git" ]]; then
    git clone --quiet https://github.com/microsoft/vcpkg.git "$VCPKG"
fi
if [[ "$(git -C "$VCPKG" rev-parse HEAD)" != "$COMMIT" ]]; then
    git -C "$VCPKG" fetch --quiet origin "$COMMIT"
    git -C "$VCPKG" checkout --quiet "$COMMIT"
    rm -f "$VCPKG/vcpkg"
fi
[[ -x "$VCPKG/vcpkg" ]] || "$VCPKG/bootstrap-vcpkg.sh" -disableMetrics

echo "==> Building Tesseract ($TRIPLET)"
if ! "$VCPKG/vcpkg" install \
    --x-manifest-root="$SPEC" \
    --x-install-root="$INSTALLED" \
    --overlay-triplets="$SPEC/triplets" \
    --triplet="$TRIPLET" \
    --clean-after-build; then
    # The build logs stay on the runner otherwise: show the failing ones.
    for log in "$VCPKG"/buildtrees/*/*"$TRIPLET"*-{err,out}.log; do
        [[ -s "$log" ]] || continue
        echo "::group::$log"
        tail -n 80 "$log"
        echo "::endgroup::"
    done
    exit 1
fi

rm -rf "$OUT"
mkdir -p "$OUT/LICENSES"
cp "$INSTALLED/$TRIPLET/tools/tesseract/tesseract" "$OUT/"
strip "$OUT/tesseract" 2>/dev/null || true
for copyright in "$INSTALLED/$TRIPLET"/share/*/copyright; do
    port="$(basename "$(dirname "$copyright")")"
    # vcpkg's own CMake helpers are build tools, not shipped.
    [[ "$port" == vcpkg-* ]] && continue
    cp "$copyright" "$OUT/LICENSES/$port.txt"
done

echo "==> Downloading models"
grep -v '^#' "$SPEC/models.txt" | while read -r folder lang repo commit sha; do
    [[ -z "$folder" ]] && continue
    mkdir -p "$OUT/$folder"
    file="$OUT/$folder/$lang.traineddata"
    curl -sSfL -o "$file" "https://raw.githubusercontent.com/tesseract-ocr/$repo/$commit/$lang.traineddata"
    actual="$( (sha256sum "$file" 2>/dev/null || shasum -a 256 "$file") | cut -d' ' -f1)"
    if [[ "$actual" != "$sha" ]]; then
        echo "Checksum mismatch for $repo/$lang: $actual" >&2
        exit 1
    fi
    if [[ ! -f "$OUT/LICENSES/$repo.txt" ]]; then
        curl -sSfL -o "$OUT/LICENSES/$repo.txt" "https://raw.githubusercontent.com/tesseract-ocr/$repo/$commit/LICENSE"
    fi
done

"$OUT/tesseract" --version | head -n1
echo "==> Done: target/tesseract/$TRIPLET/tesseract"
