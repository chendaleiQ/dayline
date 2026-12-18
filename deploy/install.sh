#!/bin/sh
# Run as root from the root of a reviewed tree or a limited deployment bundle.
set -eu
cd "$(dirname "$0")/.."
test -s /etc/credstore.encrypted/dayline-git
install -d -m 0755 /usr/local/lib/dayline-watch
install -m 0644 deploy/watch.py deploy/known_hosts scripts/release_feed.py /usr/local/lib/dayline-watch/
install -m 0644 deploy/dayline-watch.service deploy/dayline-watch.timer /etc/systemd/system/
systemd-analyze verify /etc/systemd/system/dayline-watch.service /etc/systemd/system/dayline-watch.timer
systemctl daemon-reload
systemctl enable --now dayline-watch.timer
systemctl start dayline-watch.service
systemctl list-timers --all --no-pager dayline-watch.timer
