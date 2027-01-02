#!/usr/bin/env bash
# Builds the page of the plugin into dist/page/, or the folder that is given. Needs Rust with the target wasm32-unknown-unknown.
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:-dist/page}
target=${CARGO_TARGET_DIR:-target}
cargo build --locked -j "${JOBS:-2}" --profile web --target wasm32-unknown-unknown -p classroom-web
# One mistake in it, and the page stays empty. No test in Rust sees that.
if command -v node >/dev/null; then sed '/^ *\/\/ /d' plugin/page/room.js | node --check -; else echo "Without node, nobody checks room.js" >&2; fi
mkdir -p "$out"
rm -f "$out"/*.gz
cp plugin/page/* "$out/"
# Comments and the space before a line are for us, not for the browser.
sed -E '/^ *\/\/ /d; /^\/\*\*.*\*\/$/d; /^\/\*\*/,/\*\/$/d; s/^ +//; /^$/d' plugin/page/room.js > "$out/room.js"
tr '\n' ' ' < plugin/page/room.css | sed -E 's/\/\*[^*]*\*\///g; s/ +/ /g; s/ *([{};]) */\1/g; s/([a-z]): +/\1:/g; s/, /,/g; s/ > />/g; s/;}/}/g' > "$out/room.css"
if command -v node >/dev/null; then node --check "$out/room.js"; fi
cp "$target/wasm32-unknown-unknown/web/classroom_web.wasm" "$out/room.wasm"
size=$(cat "$out"/index.html "$out"/font.woff2 "$out"/room.* | wc -c)
# The helper has only these in it, and sends them as they are. No names or times, so the same page is always the same file.
for file in "$out"/index.html "$out"/font.woff2 "$out"/room.{css,js,wasm}; do gzip -9nc "$file" > "$file.gz"; done
echo "Page: $size bytes, $(cat "$out"/*.gz | wc -c) compressed"
# It has to stay light.
if [ "$size" -gt 1220000 ]; then echo "Too large" >&2; exit 1; fi
