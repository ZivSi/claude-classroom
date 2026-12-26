#!/usr/bin/env bash
# Builds the page of the plugin into dist/page/, or the folder that is given. Needs Rust with the target wasm32-unknown-unknown.
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:-dist/page}
target=${CARGO_TARGET_DIR:-target}
cargo build --locked -j "${JOBS:-2}" --profile web --target wasm32-unknown-unknown -p classroom-web
mkdir -p "$out"
cp plugin/page/* "$out/"
cp "$target/wasm32-unknown-unknown/web/classroom_web.wasm" "$out/room.wasm"
size=$(cat "$out"/index.html "$out"/room.* | wc -c)
echo "Page: $size bytes, $(cat "$out"/index.html "$out"/room.* | gzip -9 | wc -c) compressed"
# It has to stay light.
if [ "$size" -gt 1000000 ]; then echo "Too large" >&2; exit 1; fi
