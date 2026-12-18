"""Create a signed Tencent index from verified, immutable private release assets."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
from urllib.request import Request, urlopen

import receive
from receive import FILES, KEEP, verify, version

BASE = 'https://codex-reset.opentunnel.asia/dayline-updates'
SUMS = 'SHA256SUMS.txt'


def sha(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def checksums(directory):
    return ''.join(f'{sha(directory / name)}  {name}\n' for name in FILES if name != SUMS).encode()


def entry(directory):
    row = {'tag': directory.name}
    version(row)
    if {p.name for p in directory.iterdir()} != set(FILES):
        raise ValueError('Unexpected public release inventory')
    for name, (size, digest) in FILES.items():
        path = directory / name
        if path.is_symlink() or not path.is_file():
            raise ValueError('Non-regular release asset')
        row[size] = path.stat().st_size
        row[digest] = sha(path)
    if (directory / SUMS).read_bytes() != checksums(directory):
        raise ValueError('Invalid public checksums')
    return row


def sign(row, old, key):
    if old and version(row) <= version(old[0]):
        if row != old[0]:
            raise ValueError('Refusing to downgrade or replace a published version')
        rows = old
    else:
        rows = [row, *old[:KEEP - 1]]
    payload = json.dumps({'schema': 1, 'product': 'dayline', 'releases': rows}, separators=(',', ':'))
    with tempfile.TemporaryDirectory() as tmp:
        data = Path(tmp) / 'payload'
        data.write_text(payload, encoding='utf-8')
        sig = subprocess.check_output(['openssl', 'pkeyutl', '-sign', '-rawin', '-inkey', key, '-in', data])
    result = json.dumps({'payload': payload, 'signature': sig.hex()}, separators=(',', ':')).encode() + b'\n'
    if verify(result) != rows:
        raise ValueError('Signature verification failed')
    return result


def read_index():
    request = Request(BASE + '/index.json', headers={'User-Agent': 'Dayline-Release/1.0',
                                                    'Cache-Control': 'no-cache'})
    with urlopen(request, timeout=25) as response:
        if response.geturl() != BASE + '/index.json':
            raise ValueError('Unexpected update origin')
        return verify(response.read(receive.INDEX_LIMIT + 1))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('directory', type=Path)
    p.add_argument('--key', type=Path)
    p.add_argument('--first', action='store_true', help='Only for the initial v0.1.1')
    p.add_argument('--checksums', action='store_true')
    p.add_argument('--check', action='store_true')
    args = p.parse_args()
    directory = args.directory
    if args.checksums:
        (directory / SUMS).write_bytes(checksums(directory))
    row = entry(directory)
    if args.check:
        if read_index()[0] != row:
            raise ValueError('Tencent index and local release differ')
        print('Verified signed public release', row['tag'])
    if args.key:
        if args.first and row['tag'] != 'v0.1.1':
            raise ValueError('Initial release already exists')
        old = [] if args.first else read_index()
        data = sign(row, old, args.key)
        (directory.parent / 'index.json').write_bytes(data)
        print('Signed', row['tag'])


if __name__ == '__main__':
    main()
