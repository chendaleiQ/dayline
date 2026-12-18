#!/bin/sh
# Run from a fresh checkout or an exclusively dedicated build directory.
set -eu
cd "$(dirname "$0")/.."
export PYTHONDONTWRITEBYTECODE=1
pnpm install --frozen-lockfile
python3 scripts/fetch.py
python3 scripts/cores.py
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
