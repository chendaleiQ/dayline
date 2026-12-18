#!/bin/sh
# Run as root on the origin with the release SSH public key and TLS site path.
set -eu
key=$1
site=$2
test -f "$site"
ssh-keygen -lf "$key" | grep -q ED25519
test "$(wc -l < "$key")" -eq 1
grep -Eq '^ssh-ed25519 [A-Za-z0-9+/=]+( .*)?$' "$key"
cd "$(dirname "$0")"
if ! id dayline-publish >/dev/null 2>&1; then
    useradd --system --home-dir /var/lib/dayline-publish --no-create-home --shell /bin/sh dayline-publish
fi
test "$(getent passwd dayline-publish | cut -d: -f6)" = /var/lib/dayline-publish
install -d -o root -g root -m 755 /var/lib/dayline-publish /var/lib/dayline-publish/.ssh /usr/local/lib/dayline-publish
install -d -o dayline-publish -g dayline-publish -m 755 /srv/dayline-updates
install -m 644 index.pub receive.py /usr/local/lib/dayline-publish/
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
printf 'restrict,command="/usr/bin/python3 -I -B /usr/local/lib/dayline-publish/receive.py" %s\n' "$(cat "$key")" > "$tmp/key"
install -m 644 "$tmp/key" /var/lib/dayline-publish/.ssh/authorized_keys
cp -p "$site" "$tmp/site"
snippet=/etc/nginx/snippets/dayline-updates.conf
if test -f "$snippet"; then cp -p "$snippet" "$tmp/previous"; fi
install -m 644 nginx.conf "$snippet"
if ! grep -qF "include $snippet;" "$site"; then
    # Insert inside the single HTTPS server without changing existing locations.
    test "$(grep -Ec '^[[:space:]]*listen 443 ssl' "$site")" -eq 1
    awk -v item="    include $snippet;" '{print} /^[[:space:]]*listen 443 ssl/{print item}' "$site" > "$tmp/updated"
    cat "$tmp/updated" > "$site"
fi
if ! nginx -t || ! systemctl reload nginx; then
    cp -p "$tmp/site" "$site"
    if test -f "$tmp/previous"; then cp -p "$tmp/previous" "$snippet"; else rm -f "$snippet"; fi
    exit 1
fi
