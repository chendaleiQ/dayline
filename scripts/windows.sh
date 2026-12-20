#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
toolchain="${LLVM_MINGW:-$PWD/../vodka-dual/dist/larpcity/cross}"
export PATH="$toolchain/bin:$PATH"
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER=x86_64-w64-mingw32-gcc
export CC_x86_64_pc_windows_gnu=x86_64-w64-mingw32-gcc
export AR_x86_64_pc_windows_gnu=x86_64-w64-mingw32-ar
export CXX_x86_64_pc_windows_gnu=x86_64-w64-mingw32-g++
export CXXSTDLIB_x86_64_pc_windows_gnu=""
export CXXFLAGS_x86_64_pc_windows_gnu='-fms-extensions'
export WINDRES=x86_64-w64-mingw32-windres
separator=$(printf '\037')
flags="${CARGO_ENCODED_RUSTFLAGS:-$(printf '%s' "${RUSTFLAGS:-}" | tr ' ' '\037')}"
runtime=$(python3 -B scripts/mingw.py)
export CARGO_ENCODED_RUSTFLAGS="${flags:+$flags$separator}--remap-path-prefix=$HOME=/builder${separator}--remap-path-prefix=$PWD=/dayline${separator}$runtime"
cd src-tauri
cargo +1.98.1 "$@" --target x86_64-pc-windows-gnu --release
