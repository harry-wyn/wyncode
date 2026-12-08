#!/usr/bin/env bash
# Build the CLI and link it as `wyncode` and `wyn` on PATH. Full LTO is off because it is too slow on a laptop.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root/codex-rs"
CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_DEBUG=0 \
    cargo build --release -p codex-cli --bin wyncode
mkdir -p "$HOME/.local/bin"
ln -sf "$root/codex-rs/target/release/wyncode" "$HOME/.local/bin/wyncode"
ln -sf "$root/codex-rs/target/release/wyncode" "$HOME/.local/bin/wyn"
"$HOME/.local/bin/wyncode" --version
