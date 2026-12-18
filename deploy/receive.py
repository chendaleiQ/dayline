"""Forced SSH command for Dayline. Only a verified index may request upload bytes."""
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import re
import secrets
import shutil
import struct
import subprocess
import sys
import tempfile

ROOT = Path('/srv/dayline-updates')
PUBLIC_KEY = Path(__file__).with_name('index.pub')
TAG = re.compile(r'v(0|[1-9][0-9]{0,4})\.(0|[1-9][0-9]{0,4})\.(0|[1-9][0-9]{0,4})')
FILES = {'Dayline-Win64.zip': ('size', 'sha256'),
         'Dayline-Setup.exe': ('setup_size', 'setup_sha256'),
         'SHA256SUMS.txt': ('sums_size', 'sums_sha256'),
         'Dayline-Source.zip': ('source_size', 'source_sha256')}
KEEP = 10
LANES = 8
INDEX_LIMIT = 2 << 20
FILE_LIMIT = 2 << 30
PARALLEL_MIN = 1 << 20


def check(condition):
    if not condition:
        raise ValueError('Invalid Dayline update stream')


def version(entry):
    match = TAG.fullmatch(entry['tag'])
    check(match)
    parts = tuple(map(int, match.groups()))
    check(max(parts) <= 65535)
    return parts


def verify(line):
    check(len(line) <= INDEX_LIMIT)
    envelope = json.loads(line.decode('utf-8'))
    check(set(envelope) == {'payload', 'signature'})
    payload = envelope['payload'].encode('utf-8')
    check(re.fullmatch('[0-9a-f]{128}', envelope['signature']))
    key = PUBLIC_KEY.read_text(encoding='ascii').strip()
    check(re.fullmatch('[0-9a-fA-F]{64}', key))
    # RFC 8410 SubjectPublicKeyInfo for a raw 32-byte Ed25519 public key.
    with tempfile.TemporaryDirectory() as directory:
        pub, sig, data = (Path(directory) / name for name in ('pub', 'sig', 'data'))
        pub.write_bytes(bytes.fromhex('302a300506032b6570032100' + key))
        sig.write_bytes(bytes.fromhex(envelope['signature']))
        data.write_bytes(payload)
        result = subprocess.run(['openssl', 'pkeyutl', '-verify', '-rawin', '-pubin',
                                 '-keyform', 'DER', '-inkey', pub, '-sigfile', sig, '-in', data],
                                stdout=subprocess.DEVNULL, timeout=10)
        check(result.returncode == 0)
    doc = json.loads(payload)
    check(type(doc['schema']) is int and doc['schema'] == 1 and doc['product'] == 'dayline')
    entries = doc['releases']
    check(isinstance(entries, list) and 0 < len(entries) <= KEEP)
    previous = (65536, 0, 0)
    for entry in entries:
        current = version(entry)
        check(current < previous)
        previous = current
        for name, (size, digest_key) in FILES.items():
            limit = 65536 if name == 'SHA256SUMS.txt' else FILE_LIMIT
            check(type(entry[size]) is int and 0 < entry[size] <= limit)
            check(re.fullmatch('[0-9a-f]{64}', entry[digest_key]))
    return entries


def matches(path, size, expected):
    check(not path.is_symlink())
    if not path.is_file() or path.stat().st_size != size:
        return False
    sha = hashlib.sha256()
    with path.open('rb') as source:
        while block := source.read(1 << 20):
            sha.update(block)
    return sha.hexdigest() == expected


@contextmanager
def atomic_file(path):
    with tempfile.TemporaryDirectory(dir=path.parent, prefix='.upload-') as work:
        staged = Path(work) / 'data'
        with staged.open('wb') as tmp:
            yield tmp
            tmp.flush()
            os.fsync(tmp.fileno())
        staged.chmod(0o644)
        staged.replace(path)


def copy_exact(source, output, length, sha=None):
    while length:
        block = source.read(min(length, 256 * 1024))
        check(block)
        if sha is not None:
            sha.update(block)
        output.write(block)
        length -= len(block)


def restore_blocks(patch, base, output, size, sha):
    # References are limited to a single verified file of the previous
    # release. Never accept a path from the sender or read from the output.
    with base.open('rb') as old:
        base_size = os.fstat(old.fileno()).st_size
        while size:
            header = patch.read(8)
            check(len(header) == 8)
            offset, length = struct.unpack('>II', header)
            check(0 < length <= min(size, 524288) and (length >= 8192 or length == size))
            if offset == 0xffffffff:
                copy_exact(patch, output, length, sha)
            else:
                check(offset + length <= base_size)
                old.seek(offset)
                copy_exact(old, output, length, sha)
            size -= length
        check(not patch.read(1))


def part_size(size, lane):
    return size * (lane + 1) // LANES - size * lane // LANES


def receive_part(root, stream, out, header):
    match = re.fullmatch(rb'PART ([0-9a-f]{32}) ([0-7])\n', header)
    check(match)
    lane = int(match[2])
    work = root / ('.parts-' + match[1].decode('ascii'))
    check(not work.is_symlink() and work.is_dir())
    size = int((work / 'size').read_text())
    check(PARALLEL_MIN <= size <= FILE_LIMIT)
    # A short retry must not replace an earlier, complete part.
    with atomic_file(work / str(lane)) as tmp:
        copy_exact(stream, tmp, part_size(size, lane))
        check(not stream.read(1))
    print('OK', file=out, flush=True)


def receive_parallel(root, stream, out, relative, size, tmp, sha):
    token = secrets.token_hex(16)
    work = root / ('.parts-' + token)
    work.mkdir(mode=0o700)
    try:
        (work / 'size').write_text(str(size))
        print(f'PARALLEL {token} {relative}', file=out, flush=True)
        check(stream.readline(16) == b'DONE\n')
        for lane in range(LANES):
            with (work / str(lane)).open('rb') as part:
                copy_exact(part, tmp, part_size(size, lane), sha)
    finally:
        shutil.rmtree(work)


def previous_tags(entries, paths):
    # Either signed copy can recover the other after corruption or a crash
    # between renames. Both copies, when valid, constrain the next publication.
    previous = []
    for path in paths:
        check(not path.is_symlink())
        if path.exists():
            try:
                with path.open('rb') as file:
                    previous.append(verify(file.read(INDEX_LIMIT + 1)))
            except (ValueError, TypeError, KeyError, AttributeError):
                pass
    if any(path.exists() for path in paths):
        check(previous)
    tags = set()
    for current in previous:
        check(version(entries[0]) >= version(current[0]))
        # Never silently drop rollback versions or rewrite a signed asset.
        offset = 0 if entries[0]['tag'] == current[0]['tag'] else 1
        retained = current[:KEEP - offset]
        check(len(entries) == offset + len(retained))
        for new, old in zip(entries[offset:], retained):
            check(new['tag'] == old['tag'])
            check(all(new[key] == old[key] for pair in FILES.values() for key in pair))
        tags.update(r['tag'] for r in current)
    return tags


def sync(root, stream, out, *, line=None, parallel=False, deltas=None):
    if line is None:
        line = stream.readline(INDEX_LIMIT + 1)
    check(line.endswith(b'\n'))
    entries = verify(line)
    deltas = {} if deltas is None else deltas
    check(isinstance(deltas, dict) and set(deltas) <= {'Dayline-Win64.zip', 'Dayline-Source.zip'})
    for name, length in deltas.items():
        check(len(entries) >= 2 and type(length) is int and 0 < length < entries[0][FILES[name][0]])
    indexes = (root / '.verified', root / 'index.json')
    old = previous_tags(entries, indexes)
    # Older versions are on the origin only. Check them before accepting a
    # large upload so a broken archive cannot produce a broken public index.
    for entry in reversed(entries):
        folder = root / entry['tag']
        check(not folder.is_symlink())
        if entry is entries[0]:
            folder.mkdir(mode=0o755, exist_ok=True)
        for name, (size_key, hash_key) in FILES.items():
            path = folder / name
            size = entry[size_key]
            if matches(path, size, entry[hash_key]):
                continue
            if entry is not entries[0]:
                raise ValueError('Missing or damaged rollback asset: ' + str(path))
            relative = entry['tag'] + '/' + name
            sha = hashlib.sha256()
            length = deltas.get(name, size)
            with atomic_file(path) as tmp, tempfile.TemporaryFile(dir=root) as patch:
                target, digest = (patch, None) if name in deltas else (tmp, sha)
                if parallel and length >= PARALLEL_MIN:
                    receive_parallel(root, stream, out, relative, length, target, digest)
                else:
                    print(relative, file=out, flush=True)
                    check(stream.readline(16) == f'{length}\n'.encode())
                    copy_exact(stream, target, length, digest)
                if name in deltas:
                    patch.seek(0)
                    restore_blocks(patch, root / entries[1]['tag'] / name, tmp, size, sha)
                check(sha.hexdigest() == entry[hash_key])
    for path in indexes:
        with atomic_file(path) as tmp:
            tmp.write(line)
    # Only retire formerly signed tags. Leave unrelated directories intact.
    for tag in old.difference(r['tag'] for r in entries):
        folder = root / tag
        if folder.is_symlink() or not folder.is_dir():
            continue
        for name in FILES:
            path = folder / name
            if not path.is_symlink() and path.is_file():
                path.unlink()
        if not any(folder.iterdir()):
            folder.rmdir()
    print('OK', file=out, flush=True)


def handle(root, stream, out):
    import fcntl
    header = stream.readline(INDEX_LIMIT + 1)
    if header.startswith(b'PART '):
        return receive_part(root, stream, out, header)
    deltas = json.loads(header[6:]) if header.startswith(b'DELTA ') else None
    parallel = header == b'PARALLEL\n' or deltas is not None
    with (root / '.lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        sync(root, stream, out, line=None if parallel else header, parallel=parallel, deltas=deltas)


if __name__ == '__main__':
    os.umask(0o022)
    handle(ROOT, sys.stdin.buffer, sys.stdout)
