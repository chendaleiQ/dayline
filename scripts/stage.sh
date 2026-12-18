#!/bin/sh
# Assemble only the Unified launcher, never an upstream IDE/launcher or game data.
set -eu
cd "$(dirname "$0")/.."
bin=src-tauri/target/x86_64-pc-windows-gnu/release
mkdir -p build/payload/licenses
cp "$bin/vodka-unified.exe" "$bin/WebView2Loader.dll" LICENSE README.md THIRD-PARTY.md build/payload/
cp build/vodka-source/crates/larp-gpu/src/overlay/NotoSansSC-OFL.txt build/payload/licenses/
