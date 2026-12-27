#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Build Linux packages locally. The first run downloads Cargo dependencies and
# the Rust-based Tauri CLI may take a while to compile.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if ! command -v cargo >/dev/null 2>&1; then
    printf 'cargo not found. Install Rust from https://rustup.rs first.\n' >&2
    exit 1
fi

if ! cargo tauri --version >/dev/null 2>&1; then
    printf 'Tauri CLI not found. Install it with:\n'
    printf '  cargo install tauri-cli --version 2.13.1 --locked\n'
    exit 1
fi

# The first release is the x86_64 .deb only. Override BUNDLES to try the other
# bundlers locally, e.g. BUNDLES=deb,rpm scripts/build-packages.sh
BUNDLES="${BUNDLES:-deb}"
cargo tauri build --bundles "$BUNDLES"

printf '\nArtifacts are under target/release/bundle/.\n'
printf 'Built bundle targets: %s\n' "$BUNDLES"
