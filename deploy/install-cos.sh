#!/bin/sh
# Install reviewed files as root on the same host as the signed HTTPS mirror.
set -eu
cd "$(dirname "$0")"
/usr/bin/python3 -I -B -c 'import boto3; from botocore.config import Config; Config(request_checksum_calculation="when_required")'
cmp index.pub /usr/local/lib/dayline-publish/index.pub
install -d -m 0755 /usr/local/lib/dayline-cos
install -m 0644 cos_sync.py receive.py index.pub /usr/local/lib/dayline-cos/
install -m 0644 dayline-cos.service dayline-cos.path dayline-cos.timer /etc/systemd/system/
systemd-analyze verify /etc/systemd/system/dayline-cos.service /etc/systemd/system/dayline-cos.path /etc/systemd/system/dayline-cos.timer
systemctl daemon-reload
systemctl enable --now dayline-cos.path dayline-cos.timer
if test -s /etc/credstore.encrypted/dayline-cos; then
    systemctl start --no-block dayline-cos.service
else
    echo 'Waiting for encrypted dayline-cos credential. No upload attempted.'
fi
