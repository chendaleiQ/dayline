"""One-time Cloudflare setup. Read a scoped API token from stdin, never argv."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from urllib.error import HTTPError
from urllib.request import Request, HTTPRedirectHandler, build_opener

sys.path.insert(0, str(Path(__file__).resolve().parent))
from r2mirror import BUCKET, DOMAIN, client

ZONE = 'opentunnel.asia'
CREDENTIAL = Path('/etc/credstore.encrypted/dayline-r2')


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def api_request(token):
    opener = build_opener(NoRedirect())

    def api(path, data=None, allow_missing=False):
        req = Request('https://api.cloudflare.com/client/v4/' + path,
                      data=json.dumps(data).encode() if data is not None else None,
                      headers={'Content-Type': 'application/json', 'Authorization': 'Bearer ' + token})
        try:
            with opener.open(req, timeout=30) as response:
                doc = json.load(response)
        except HTTPError as error:
            if allow_missing and error.code == 404:
                return None
            try:
                codes = [str(int(e['code'])) for e in json.load(error)['errors']]
            except (ValueError, TypeError, KeyError):
                codes = []
            raise RuntimeError(f"Cloudflare HTTP {error.code} ({', '.join(codes)}), {path}") from None
        if not doc['success']:
            raise RuntimeError('Cloudflare request failed: ' + path)
        return doc['result']
    return api


def setup(token):
    api = api_request(token)
    info = api('user/tokens/verify')
    if info['status'] != 'active' or not re.fullmatch('[a-f0-9]{32}', info['id']):
        raise RuntimeError('A valid Cloudflare user API token is required')
    zones = [zone for zone in api('zones?name=' + ZONE)
             if zone['name'] == ZONE and zone['status'] == 'active']
    if len(zones) != 1:
        raise RuntimeError('Expected one active Cloudflare zone: ' + ZONE)
    zone = zones[0]
    account = zone['account']['id']
    credentials = dict(account=account, access_id=info['id'],
                       secret=hashlib.sha256(token.encode('ascii')).hexdigest())
    endpoint = f'accounts/{account}/r2/buckets'
    bucket_path = endpoint + '/' + BUCKET
    existing = api(bucket_path, allow_missing=True)
    created = existing is None
    if created:
        api(endpoint, {'name': BUCKET, 'locationHint': 'apac', 'storageClass': 'Standard'})
        print('Created', BUCKET)
    domains = api(bucket_path + '/domains/custom')['domains']
    current = next((d for d in domains if d['domain'] == DOMAIN), None)
    # Refuse to expose existing private files, adopt another domain or
    # take over a disabled binding. Only this bucket is ever synchronized.
    s3 = client(credentials)
    contents = s3.list_objects_v2(Bucket=BUCKET, MaxKeys=1)
    if current is None:
        if domains or contents.get('Contents'):
            raise RuntimeError('Bucket already in use. Refusing to expose existing data.')
        api(bucket_path + '/domains/custom', {'domain': DOMAIN, 'zoneId': zone['id'], 'enabled': True})
        print('Requested public domain', DOMAIN)
    elif not current['enabled'] or len(domains) != 1:
        raise RuntimeError('Unexpected R2 domain configuration')
    return credentials


def save(credentials):
    CREDENTIAL.parent.mkdir(exist_ok=True, mode=0o700)
    with tempfile.TemporaryDirectory(dir=CREDENTIAL.parent) as work:
        target = Path(work) / 'encrypted'
        subprocess.run(['systemd-creds', 'encrypt', '--name=dayline-r2', '-', target],
                       input=json.dumps(credentials).encode('ascii'), check=True)
        target.chmod(0o600)
        target.replace(CREDENTIAL)
    subprocess.run(['systemctl', 'start', '--no-block', 'dayline-r2.service'], check=True)


if __name__ == '__main__':
    if os.geteuid() != 0 or sys.stdin.isatty():
        raise SystemExit('Run as root, with a token on stdin')
    secret = sys.stdin.read(4096).strip()
    if not re.fullmatch(r'[A-Za-z0-9_-]{20,512}', secret):
        raise SystemExit('Invalid token format')
    save(setup(secret))
    print('R2 synchronization requested')
