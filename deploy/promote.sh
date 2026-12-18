#!/bin/bash
# Called only in a fresh trusted checkout, after the separate Windows job.
set -euo pipefail
export PYTHONDONTWRITEBYTECODE=1
test "$(git rev-parse HEAD)" = "$GITHUB_SHA"
test "$(git ls-remote origin refs/heads/main | cut -f1)" = "$GITHUB_SHA"
git apply --check build/prepared.patch
git apply build/prepared.patch
python3 - <<'PY'
import json
from pathlib import Path
root = Path("build/candidate")
expected = {"Dayline-Win64.zip", "Dayline-Setup.exe", "catalog.json"}
if set(p.name for p in root.iterdir()) != expected or any(not p.is_file() or p.is_symlink() for p in root.iterdir()):
    raise ValueError("Unexpected release inventory")
catalog = (root / "catalog.json").read_bytes()
if len(catalog) > 4_194_304 or not isinstance(json.loads(catalog), list):
    raise ValueError("Invalid settings catalogue")
Path("catalog.json").write_bytes(catalog)
PY
tag=$(python3 scripts/version.py)
test "$tag" = "$EXPECTED_TAG"
git diff --check
git config user.name 'github-actions[bot]'
git config user.email '41898282+github-actions[bot]@users.noreply.github.com'
git commit -am "chore(发布): 同步已验证的上游并发布 Dayline $tag"
dir="build/public/$tag"
mkdir -p "$dir"
mv build/candidate/Dayline-Win64.zip build/candidate/Dayline-Setup.exe "$dir/"
python3 scripts/source.py "$dir/Dayline-Source.zip"
python3 deploy/sign.py "$dir" --checksums
# Upload the release as a draft first. A stale main or competing tag fails the
# atomic push, leaving the signed Tencent index untouched.
gh release create "$tag" --target "$GITHUB_SHA" --draft --title "Dayline $tag" \
    --notes '自动同步上游，已通过构建、安装、覆盖升级和用户文件保留检查。' "$dir"/*
git tag "$tag"
git push --atomic origin HEAD:refs/heads/main "refs/tags/$tag"
gh release edit "$tag" --draft=false --latest --target "$(git rev-parse HEAD)"
