#!/bin/sh
# Run from a fresh checkout or an exclusively dedicated build directory.
set -eu
cd "$(dirname "$0")/.."
export PYTHONDONTWRITEBYTECODE=1
python3 scripts/mingw.py --check
pnpm install --frozen-lockfile
python3 scripts/fetch.py
for core in vodka larp kovak; do
    python3 scripts/cores.py "$core"
    title=larp-game
    if [ "$core" = kovak ]; then title=kovak-game; fi
    (cd "build/$core-source" && CARGO_PROFILE_TEST_DEBUG=0 cargo +1.98.1 test --locked \
        -p "$title" --lib --target-dir "../$core-target" 'prompts::')
    if [ "${GITHUB_ACTIONS:-}" = true ]; then rm -rf "build/$core-target"; fi
done
python3 scripts/cores.py darner
python3 scripts/catalog.py
python3 scripts/dependencies.py --local-dir build/local-runtimes
python3 scripts/plugins.py
sh scripts/chaos.sh
pnpm test
pnpm run build
python3 adapters/menu/test_menu.py
(cd src-tauri && cargo +1.98.1 test --locked -- --include-ignored)
sh scripts/windows.sh build --locked
sh scripts/stage.sh
python3 scripts/dependencies.py --check --local-dir build/local-runtimes
python3 scripts/package.py
(cd src-tauri && DAYLINE_VERIFY_PORTABLE=1 cargo +1.98.1 test --locked real_portable_zip -- --ignored)
