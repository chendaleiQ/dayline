#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
tools="${LLVM_MINGW:-$PWD/../vodka-dual/dist/larpcity/cross}/bin"
kr="${KEROSENE_SOURCE:-$PWD/../Kerosene}"
rev=2fb1ef09278750566e2e7bf2823b3fd85e072bb1
mkdir -p build/payload/plugins/chaos
if [ ! -d "$kr" ]; then
    kr="$PWD/build/git-kerosene"
    git init -q "$kr"
    git -C "$kr" fetch --depth=1 --no-tags https://github.com/chendaleiQ/Kerosene.git "$rev"
fi
stage=$(mktemp -d "$PWD/build/chaos-source.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
git -C "$kr" archive -o "$stage/source.tar" "$rev" LICENSE include sdk/vicehook examples/chaos-addon
tar -xf "$stage/source.tar" -C "$stage"
kr=$stage
"$tools/x86_64-w64-mingw32-dlltool" -d "$kr/sdk/vicehook/ViceHook.def" -l build/libViceHook.a
"$tools/x86_64-w64-mingw32-g++" -O2 -std=c++17 -shared -static -fms-extensions -D_CRT_SECURE_NO_WARNINGS -I"$kr/include" -I"$kr/sdk/vicehook/inc" "$kr/examples/chaos-addon/chaos_addon.cpp" build/libViceHook.a -luser32 -o build/payload/plugins/chaos/ChaosAddon.asi
mkdir -p build/payload/licenses/chaos
cp "$kr/LICENSE" build/payload/licenses/chaos/LICENSE
cp "$kr/sdk/vicehook/LICENSE" build/payload/licenses/chaos/ViceHook-LICENSE
cp "$kr/sdk/vicehook/NOTICE.md" build/payload/licenses/chaos/ViceHook-NOTICE.md
