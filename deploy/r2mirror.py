"""Replicate Dayline's verified, public release tree into an isolated R2 bucket."""
import base64
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import sys

# systemd runs Python in isolated mode. Only import from the installed,
# root-owned program directory, never the publisher's data directory.
sys.path.insert(0, str(Path(__file__).resolve().parent))
from receive import FILES, INDEX_LIMIT, ROOT, verify, version

BUCKET = 'dayline-releases'
DOMAIN = 'dayline.opentunnel.asia'
PREFIX = 'dayline-updates/'
INDEX = PREFIX + 'index.json'
TYPES = {'.zip': 'application/zip', '.exe': 'application/octet-stream', '.txt': 'text/plain'}
CACHE = 'public, max-age=31536000, immutable, no-transform'


def client(credentials):
    import boto3
    from botocore.config import Config
    account = credentials['account']
    if not re.fullmatch('[0-9a-f]{32}', account):
        raise ValueError('Invalid Cloudflare account ID')
    return boto3.client(
        's3', region_name='auto', endpoint_url=f'https://{account}.r2.cloudflarestorage.com',
        aws_access_key_id=credentials['access_id'], aws_secret_access_key=credentials['secret'],
        config=Config(signature_version='s3v4', s3={'addressing_style': 'path'},
                      request_checksum_calculation='when_required',
                      response_checksum_validation='when_required',
                      retries={'total_max_attempts': 4, 'mode': 'standard'},
                      connect_timeout=12, read_timeout=120))


def optional(operation, key):
    try:
        return operation(Bucket=BUCKET, Key=key)
    except Exception as error:
        # Never treat an authorization, rate limit or network error as absence.
        if getattr(error, 'response', {}).get('Error', {}).get('Code') not in {'404', 'NoSuchKey'}:
            raise
        return None


def remote_index(s3):
    response = optional(s3.get_object, INDEX)
    if response is None:
        return None, [], None
    with response['Body'] as stream:
        raw = stream.read(INDEX_LIMIT + 1)
    return raw, verify(raw), response['ETag']


def load_index(root):
    with (root / 'index.json').open('rb') as stream:
        return stream.read(INDEX_LIMIT + 1)


def check_history(rows, previous):
    if not previous:
        return
    if version(rows[0]) < version(previous[0]):
        raise ValueError('Refusing to downgrade R2')
    current = {row['tag']: row for row in rows}
    for old in previous:
        if version(old) >= version(rows[-1]) and current.get(old['tag']) != old:
            raise ValueError('Changed or missing signed version: ' + old['tag'])
    if rows[0]['tag'] == previous[0]['tag'] and rows != previous:
        raise ValueError('Refusing to rewrite release history')


def publish_asset(s3, root, row, name):
    length, digest = (row[k] for k in FILES[name])
    key = PREFIX + row['tag'] + '/' + name
    existing = optional(s3.head_object, key)
    if existing is not None:
        if (existing['ContentLength'] != length or
                existing['Metadata'].get('sha256') != digest):
            raise ValueError('Unexpected existing R2 asset: ' + key)
        return
    path = root / row['tag'] / name
    if path.parent.is_symlink() or not stat.S_ISREG(path.lstat().st_mode):
        raise ValueError('Invalid public asset')
    # Check and upload the very same open file. Content-MD5 is an additional
    # transport check on the PUT. Only the signed SHA-256 authorizes the file.
    with path.open('rb') as stream:
        sha = hashlib.sha256()
        md5 = hashlib.md5(usedforsecurity=False)
        while block := stream.read(1 << 20):
            sha.update(block)
            md5.update(block)
        if stream.tell() != length or sha.hexdigest() != digest:
            raise ValueError('Local asset differs from signed release: ' + key)
        stream.seek(0)
        print('Uploading', key, length, flush=True)
        result = s3.put_object(Bucket=BUCKET, Key=key, Body=stream, ContentLength=length,
                               ContentType=TYPES[path.suffix], CacheControl=CACHE,
                               ContentMD5=base64.b64encode(md5.digest()).decode('ascii'),
                               Metadata={'sha256': digest}, IfNoneMatch='*')
    if result['ETag'].strip('"') != md5.hexdigest():
        raise ValueError('R2 upload checksum mismatch: ' + key)
    check = s3.head_object(Bucket=BUCKET, Key=key)
    if (check['ContentLength'] != length or check['ETag'] != result['ETag']
            or check['Metadata'].get('sha256') != digest):
        raise ValueError('R2 asset verification failed: ' + key)


def sync(s3, root=ROOT):
    raw = load_index(root)
    rows = verify(raw)
    old_raw, previous, etag = remote_index(s3)
    check_history(rows, previous)
    for row in rows:
        for name in FILES:
            publish_asset(s3, root, row, name)
    if raw == old_raw:
        return
    if load_index(root) != raw:
        raise ValueError('A newer release arrived during synchronization')
    # R2 is strongly consistent. Only make the index visible after every
    # artifact (including rollback and source archives) is in place.
    condition = {'IfMatch': etag} if etag else {'IfNoneMatch': '*'}
    s3.put_object(Bucket=BUCKET, Key=INDEX, Body=raw, ContentType='application/json',
                  CacheControl='no-store, max-age=0, must-revalidate', **condition)
    if remote_index(s3)[0] != raw:
        raise ValueError('R2 index verification failed')
    print('Published', rows[0]['tag'], 'with', len(rows), 'signed releases', flush=True)
    # Delete only objects previously covered by a trusted signature, never
    # arbitrary keys or partial uploads for a newer version.
    for old in previous:
        if version(old) < version(rows[-1]):
            for name in FILES:
                s3.delete_object(Bucket=BUCKET, Key=PREFIX + old['tag'] + '/' + name)


if __name__ == '__main__':
    credentials = Path(os.environ['CREDENTIALS_DIRECTORY']) / 'dayline-r2'
    sync(client(json.loads(credentials.read_bytes())))
