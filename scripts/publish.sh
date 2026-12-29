#!/usr/bin/env bash
# Builds the setup for T3 Code into dist/. Needs, on Linux: Rust with x86_64-pc-windows-gnu and wasm32-unknown-unknown, mingw-w64 and nsis.
# APP=1 also builds the app with its own window and the reporters for Mac and Linux, which are not supported any more. Those need cargo-zigbuild with zig.
set -euo pipefail
cd "$(dirname "$0")/.."
# Only what this script makes: other files in dist/ stay.
rm -rf dist/windows dist/reporter-linux-x64 dist/reporter-osx-arm64 dist/ClaudeClassroom-Setup.exe dist/ClaudeClassroom-for-T3Code-Setup.exe dist/LICENSES.txt
mkdir -p dist/windows
version=$(sed -n '/workspace.package/,/^$/s/^version = "\(.*\)"/\1/p' Cargo.toml)
target=${CARGO_TARGET_DIR:-target}
win=x86_64-pc-windows-gnu
if [ -n "${APP-}" ]; then cargo build --locked --release --target $win -p claude-classroom; fi
# The page of the plugin, which goes into every reporter. Without it, the build stops.
scripts/page.sh dist/page
export CLASSROOM_PAGE="$PWD/dist/page"
# failures.txt names it, so that a traceback is read beside the right code.
CLASSROOM_BUILD=$(git rev-parse --short HEAD 2>/dev/null || echo unknown); export CLASSROOM_BUILD
# The app draws, so it is built for speed. The reporter is built for size: it starts with every hook and does little.
export CARGO_PROFILE_RELEASE_OPT_LEVEL=s
cargo build --locked --release --target $win -p claude-reporter
cp "$target/$win/release/claude-reporter.exe" dist/windows/
python3 scripts/licenses.py > dist/LICENSES.txt
makensis -V2 -DVERSION="$version" -DFILES="$PWD/dist/windows" -DOUT="$PWD/dist/ClaudeClassroom-for-T3Code-Setup.exe" \
  -DICON="$PWD/installer/app.ico" -DSIDE="$PWD/installer/side.bmp" -DLICENSES="$PWD/dist/LICENSES.txt" installer/plugin.nsi
echo "Setup for T3 Code: $(stat -c %s dist/ClaudeClassroom-for-T3Code-Setup.exe) bytes"
if [ -z "${APP-}" ]; then exit 0; fi

cp "$target/$win/release/ClaudeClassroom.exe" dist/windows/
makensis -V2 -DVERSION="$version" -DFILES="$PWD/dist/windows" -DOUT="$PWD/dist/ClaudeClassroom-Setup.exe" \
  -DICON="$PWD/installer/app.ico" -DSIDE="$PWD/installer/side.bmp" -DLICENSES="$PWD/dist/LICENSES.txt" installer/classroom.nsi
for rid in ${REPORTERS-linux-x64 osx-arm64}; do
  mkdir -p "dist/reporter-$rid"
  case $rid in
    linux-x64) t=x86_64-unknown-linux-musl; cargo build --locked --release --target $t -p claude-reporter ;;
    osx-arm64) t=aarch64-apple-darwin; cargo zigbuild --locked --release --target $t -p claude-reporter ;;
  esac
  cp "$target/$t/release/claude-reporter" "dist/reporter-$rid/"
done
# The user's limit: all of it together stays below 10 MB.
total=$(du -cb dist/ClaudeClassroom-Setup.exe dist/windows/* | tail -1 | cut -f1)
echo "Setup: $(stat -c %s dist/ClaudeClassroom-Setup.exe), installed: $(du -cb dist/windows/* | tail -1 | cut -f1) bytes"
if [ "$total" -gt 10000000 ]; then echo "Too large" >&2; exit 1; fi
