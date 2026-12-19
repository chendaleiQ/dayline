#!/bin/sh
# Read-only in the checkout. Only metadata and a reviewable diff go to build/.
set -eu
cd "$(dirname "$0")/.."
export PYTHONDONTWRITEBYTECODE=1
mkdir -p build
fresh=$(mktemp -d "$PWD/build/refresh.XXXXXXXX")
trap 'rm -rf "$fresh"' EXIT
status=0
python3 scripts/upstream.py --json "$fresh/report.json" --garage-archives "$fresh/garage" --check || status=$?
test -s "$fresh/report.json"
mv "$fresh/report.json" build/upstream.json
if [ "$status" -gt 2 ]; then exit "$status"; fi
blocked=0
python3 scripts/sync_sources.py --report build/upstream.json --garage-archives "$fresh/garage" --output build/update.patch || blocked=$?
if [ "$blocked" -eq 1 ]; then exit 1; fi
if [ -s build/update.patch ]; then git apply --check build/update.patch; fi
python3 - <<'PY'
import json
import os
from pathlib import Path
from scripts.release_feed import REPOS
report = json.loads(Path("build/upstream.json").read_text())
if report["schema"] != 1 or set(report["components"]) != set(REPOS):
    raise SystemExit("Incomplete metadata")
labels = {"current": "当前", "update": "有更新", "offline": "离线", "unknown": "未核实"}
lines = ["| 组件 | 已固定 | 检测到 | 状态 |", "| --- | --- | --- | --- |"]
failed = False
for key, row in report["components"].items():
    current = row["pinned"]
    new = row.get("tag") or row.get("commit") or "—"
    state = row["status"]
    failed |= state in {"offline", "unknown"}
    lines.append(f"| {key} | {current[:18]} | {new[:18]} | {labels[state]} |")
    if row["error"]:
        print(key, row["error"])
summary = "\n".join(lines) + "\n"
print(summary, end="")
if os.getenv("GITHUB_STEP_SUMMARY"):
    with open(os.environ["GITHUB_STEP_SUMMARY"],"a",encoding="utf-8") as out:
        out.write(summary)
if failed:
    raise SystemExit(2)
PY
if [ "$blocked" -ne 0 ]; then exit "$blocked"; fi
if [ "$status" -eq 1 ] && [ ! -s build/update.patch ]; then exit 2; fi
if [ "$status" -eq 2 ]; then exit 2; fi
