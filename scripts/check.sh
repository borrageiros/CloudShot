#!/usr/bin/env bash
# Definition of done: every change must pass this script before it is
# considered finished. CI runs the same checks.
#
#   scripts/check.sh           full check (includes cross-target lint)
#   scripts/check.sh --quick   skip cross-target lint
#
# Cross-target lint type-checks every release target whose std is installed
# (`rustup target add <triple>`); missing targets are skipped with a notice.
# C code compiled by dependencies' build scripts (ring) is not built for
# other targets: scripts/lint-cc.sh stands in for the C compiler there, as
# clippy never links. All Rust code is still checked for every target.
set -euo pipefail

cd "$(dirname "$0")/.."

QUICK=false
[[ "${1:-}" == "--quick" ]] && QUICK=true

RELEASE_TARGETS=(
    x86_64-pc-windows-msvc
    i686-pc-windows-msvc
    x86_64-unknown-linux-gnu
    i686-unknown-linux-gnu
    x86_64-apple-darwin
    aarch64-apple-darwin
)

step() { printf '\n==> %s\n' "$*"; }

step "rustfmt"
cargo fmt --all --check

step "clippy (host)"
cargo clippy --all-targets --locked -- -D warnings

step "tests"
cargo test --locked

step "docs"
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --document-private-items --locked --quiet

if ! $QUICK; then
    installed="$(rustup target list --installed)"
    host="$(rustc -vV | sed -n 's/^host: //p')"
    lint_cc="$PWD/scripts/lint-cc.sh"
    for t in "${RELEASE_TARGETS[@]}"; do
        if grep -qx "$t" <<<"$installed"; then
            step "clippy ($t)"
            if [[ "$t" == "$host" ]]; then
                cargo clippy --all-targets --locked --target "$t" -- -D warnings
            else
                v="${t//-/_}"
                env "CC_$v=$lint_cc" "AR_$v=$lint_cc" \
                    cargo clippy --all-targets --locked --target "$t" -- -D warnings
            fi
        else
            printf '\n--  skipping %s (rustup target add %s)\n' "$t" "$t"
        fi
    done
fi

printf '\nAll checks passed.\n'
