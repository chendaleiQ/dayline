#!/bin/bash
# No upstream build step runs in this isolated publishing job.
set -euo pipefail
cd "$(dirname "$0")/.."
export PYTHONDONTWRITEBYTECODE=1
tag=$(python3 scripts/version.py)
root="$RUNNER_TEMP/public"
keys=$(mktemp -d "$RUNNER_TEMP/keys.XXXXXXXX")
trap 'rm -rf "$keys"' EXIT
umask 077
printf '%s\n' "$DAYLINE_SIGNING_KEY" > "$keys/sign.pem"
printf '%s\n' "$DAYLINE_SSH_KEY" > "$keys/upload"
printf '%s\n' "$DAYLINE_KNOWN_HOSTS" > "$keys/known_hosts"
unset DAYLINE_SIGNING_KEY DAYLINE_SSH_KEY DAYLINE_KNOWN_HOSTS
base=https://codex-reset.opentunnel.asia/dayline-updates
mkdir -p "$root/$tag"
gh release download "$tag" --dir "$root/$tag" -p 'Dayline-Win64.zip' -p 'Dayline-Setup.exe' -p 'Dayline-Source.zip' -p 'SHA256SUMS.txt'
python3 deploy/probe.py "$root/$tag"
args=()
if [ "${MODE:-}" = first ]; then args+=(--first); fi
python3 deploy/sign.py "$root/$tag" --key "$keys/sign.pem" "${args[@]}"
# Reuse same-name verified bytes from the previous private release. A
# missing historical copy in GitHub falls back to a complete transfer.
previous=$(python3 -c 'import sys;sys.path.insert(0,"deploy");import receive;from pathlib import Path;r=receive.verify(Path(sys.argv[1]).read_bytes());print(r[1]["tag"] if len(r)>1 else "")' "$root/index.json")
if [ -n "$previous" ]; then
    gh release download "$previous" --dir "$root/$previous" -p Dayline-Win64.zip -p Dayline-Source.zip ||
        echo "Prior archives unavailable, using full transfer"
fi
unset GH_TOKEN
for attempt in 1 2 3; do
    if python3 deploy/publish.py --dir "$root" --identity "$keys/upload" --known-hosts "$keys/known_hosts" --host "$DAYLINE_HOST"; then
        break
    fi
    test "$attempt" -lt 3
    sleep $((attempt * 10))
done
python3 deploy/sign.py "$root/$tag" --check
for name in Dayline-Setup.exe Dayline-Win64.zip Dayline-Source.zip SHA256SUMS.txt; do
    curl -fsSI --proto '=https' --max-time 30 --retry 3 "$base/$tag/$name" >/dev/null
done
