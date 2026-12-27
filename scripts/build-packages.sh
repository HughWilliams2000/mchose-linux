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

# Keep local build paths (and with them the local user name) out of the
# shipped binary: without this, panic locations embed $CARGO_HOME, $RUSTUP_HOME
# and $PWD.
CARGO_HOME_DIR="${CARGO_HOME:-$HOME/.cargo}"
RUSTUP_HOME_DIR="${RUSTUP_HOME:-$HOME/.rustup}"
export RUSTFLAGS="${RUSTFLAGS:+${RUSTFLAGS} }--remap-path-prefix=${CARGO_HOME_DIR}=/cargo --remap-path-prefix=${RUSTUP_HOME_DIR}=/rustup --remap-path-prefix=${ROOT}=/src"

# The first release is the x86_64 .deb only. Override BUNDLES to try the other
# bundlers locally, e.g. BUNDLES=deb,rpm scripts/build-packages.sh
BUNDLES="${BUNDLES:-deb}"
cargo tauri build --bundles "$BUNDLES"

printf '\nArtifacts are under target/release/bundle/.\n'
printf 'Built bundle targets: %s\n' "$BUNDLES"
