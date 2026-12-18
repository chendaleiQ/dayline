#!/bin/sh
# Install on the Tencent origin. The encrypted systemd credential can be
# provisioned later. Neither the signing key nor a GitHub token is required.
set -eu
cd "$(dirname "$0")"
python3 -I -c 'import boto3,botocore; from botocore.config import Config; Config(request_checksum_calculation="when_required")'
cmp index.pub /usr/local/lib/dayline-publish/index.pub
install -d -m 0755 /usr/local/lib/dayline-r2
install -m 0644 index.pub receive.py r2mirror.py r2setup.py /usr/local/lib/dayline-r2/
install -m 0644 dayline-r2.service dayline-r2.path dayline-r2.timer /etc/systemd/system/
systemd-analyze verify /etc/systemd/system/dayline-r2.service /etc/systemd/system/dayline-r2.path /etc/systemd/system/dayline-r2.timer
systemctl daemon-reload
systemctl enable --now dayline-r2.path dayline-r2.timer
if test -s /etc/credstore.encrypted/dayline-r2; then
    systemctl start --no-block dayline-r2.service
fi
