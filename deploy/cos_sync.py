"""Publish only the verified Dayline release history to the fixed Shanghai COS prefix."""
import fcntl
import hashlib
import io
import json
import os
from pathlib import Path
import sys
from urllib.error import HTTPError
from urllib.request import HTTPRedirectHandler, Request, build_opener

# The systemd unit runs Python in isolated mode from a root-owned installation.
sys.path.insert(0, str(Path(__file__).resolve().parent))
import receive

REGION = 'ap-shanghai'
BUCKET = 'main-1300270325'
PREFIX = 'dayline-updates/'
HOST = BUCKET + '.cos.' + REGION + '.myqcloud.com'
BASE = 'https://' + HOST + '/' + PREFIX
INDEX = 'index.json'


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


def connect():
    # Use the server's S3 SDK. Never forward cloud credentials to clients or CI.
    import boto3
    from botocore.config import Config

    path = Path(os.environ['CREDENTIALS_DIRECTORY']) / 'dayline-cos'
    credentials = json.loads(path.read_bytes())
    if not all(credentials.get(key) for key in ('secretId', 'secretKey')):
        raise ValueError('Missing Dayline COS credential')
    config = Config(signature_version='s3v4', s3={'addressing_style': 'virtual'},
                    request_checksum_calculation='when_required', connect_timeout=10,
                    read_timeout=180, retries={'mode': 'standard', 'total_max_attempts': 3})
    client = boto3.client('s3', endpoint_url=f'https://cos.{REGION}.myqcloud.com',
                          region_name=REGION, config=config,
                          aws_access_key_id=credentials['secretId'],
                          aws_secret_access_key=credentials['secretKey'])

    def guard(request, **kwargs):
        if not request.url.startswith(BASE):
            raise ValueError('Unexpected COS upload destination')

    def immutable(request, **kwargs):
        if not request.url.endswith('/' + INDEX):
            request.headers['x-cos-forbid-overwrite'] = 'true'

    client.meta.events.register('before-send.s3.PutObject', guard)
    client.meta.events.register('before-sign.s3.PutObject', immutable)
    return client


class Mirror:
    def __init__(self, client):
        self.client = client
        self.opener = build_opener(NoRedirect())

    def public(self, name, method='GET'):
        request = Request(BASE + name, method=method, headers={'Cache-Control': 'no-cache'})
        try:
            return self.opener.open(request, timeout=90)
        except HTTPError as error:
            if error.code != 404:
                raise
            error.close()
            return None

    def read_index(self):
        response = self.public(INDEX)
        if response is None:
            return None
        with response:
            return response.read(receive.INDEX_LIMIT + 1)

    def put(self, name, stream, size, digest):
        index = name == INDEX
        self.client.put_object(
            Bucket=BUCKET, Key=PREFIX + name, Body=stream, ContentLength=size,
            ACL='public-read', Metadata={'sha256': digest},
            ContentType='application/json' if index else 'application/octet-stream',
            CacheControl='no-store' if index else 'public, max-age=31536000, immutable')

    def ensure(self, root, row, name, *, published):
        length, sha = receive.FILES[name]
        size, digest = row[length], row[sha]
        key = row['tag'] + '/' + name
        head = self.public(key, 'HEAD')
        if head is not None:
            with head:
                if head.headers.get('Content-Length') != str(size):
                    raise ValueError('Conflicting COS object size: ' + key)
                remote = head.headers.get('x-cos-meta-sha256') or head.headers.get('x-amz-meta-sha256')
                if published and remote == digest:
                    return
                if remote and remote != digest:
                    raise ValueError('Conflicting COS object digest: ' + key)
        else:
            path = root / key
            if path.parent.is_symlink() or not receive.matches(path, size, digest):
                raise ValueError('Missing or corrupt signed release file: ' + key)
            print('Uploading', key, size, flush=True)
            with path.open('rb') as source:
                self.put(key, source, size, digest)
        # Verify actual anonymous downloads, including objects without our metadata.
        response = self.public(key)
        if response is None:
            raise ValueError('COS object not public: ' + key)
        with response:
            if (response.headers.get('Content-Length') != str(size)
                    or hashlib.file_digest(response, 'sha256').hexdigest() != digest):
                raise ValueError('COS download verification failed: ' + key)


def sync(root, mirror):
    index = root / INDEX
    if index.is_symlink() or index.stat().st_size > receive.INDEX_LIMIT:
        raise ValueError('Invalid source index')
    raw = index.read_bytes()
    rows = receive.verify(raw)
    previous = mirror.read_index()
    by_tag = {}
    if previous is not None:
        published = receive.verify(previous)
        if receive.version(published[0]) > receive.version(rows[0]):
            raise ValueError('Refusing to downgrade COS')
        by_tag = {r['tag']: r for r in published}
        if any(row['tag'] in by_tag and row != by_tag[row['tag']] for row in rows):
            raise ValueError('Refusing to rewrite an existing COS version')
    for row in rows:
        for name in receive.FILES:
            mirror.ensure(root, row, name, published=row['tag'] in by_tag)
    # Do not hold the SSH publisher's exclusive lock during large transfers.
    with (root / '.lock').open('rb') as lock:
        fcntl.flock(lock, fcntl.LOCK_SH)
        if index.read_bytes() != raw or mirror.read_index() != previous:
            raise ValueError('Release changed during COS upload, retry required')
        if raw != previous:
            mirror.put(INDEX, io.BytesIO(raw), len(raw), hashlib.sha256(raw).hexdigest())
            if mirror.read_index() != raw:
                raise ValueError('COS index verification failed')
    print('Verified COS', rows[0]['tag'], len(rows), 'signed releases', flush=True)


if __name__ == '__main__':
    sync(receive.ROOT, Mirror(connect()))
