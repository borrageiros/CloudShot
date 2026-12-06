#!/usr/bin/env bash
# Stand-in C compiler and archiver for the cross-target lint in check.sh.
#
# Some dependencies (ring, through russh) compile C and assembly in their
# build scripts. Linting another OS's target from this machine would need
# that OS's C headers (macOS SDK, MSVC), which cannot be installed here.
# `cargo clippy` never links, so the objects are not used: this script only
# creates the files the build script expects, and every line of Rust is
# still type-checked and linted for the target. Real builds (dist.sh, CI,
# native `cargo build`) use the real compiler.
#
# It understands the output arguments cc-rs passes: `-o FILE`, `-FoFILE`,
# `/FoFILE`, `/OUT:FILE`, and an archive name (`*.a`, `*.lib`) for `ar`.
set -euo pipefail

out=""
prev=""
for arg in "$@"; do
    case "$prev" in
        -o) out="$arg" ;;
    esac
    case "$arg" in
        -Fo?* | /Fo?*) out="${arg:3}" ;;
        /OUT:* | -out:*) out="${arg#*:}" ;;
        *.a | *.lib) [[ -z "$out" ]] && out="$arg" ;;
    esac
    prev="$arg"
done

if [[ -n "$out" ]]; then
    mkdir -p "$(dirname "$out")"
    : >"$out"
fi
