"""Publish a signed Dayline index and the newest release over pinned SSH."""
import argparse
import asyncio
import hashlib
import json
import mmap
import struct
import tempfile
from pathlib import Path
import re
import subprocess
from threading import Timer

from receive import FILES, INDEX_LIMIT, LANES, PARALLEL_MIN, copy_exact, matches, verify

PART_TIMEOUT = 5400
REPLY_TIMEOUT = 600  # The origin re-hashes retained archives before accepting new ones.


def require(condition, message):
    if not condition:
        raise ValueError(message)


def manifest(directory):
    with (directory / 'index.json').open('rb') as file:
        raw = file.read(INDEX_LIMIT + 1)
    head = verify(raw)[0]
    # Preserve signed payload bytes even when the outer JSON was pretty printed.
    index = json.dumps(json.loads(raw), ensure_ascii=False, separators=(',', ':')).encode() + b'\n'
    require(len(index) <= INDEX_LIMIT, 'Index too large')
    folder = directory / head['tag']
    require(not folder.is_symlink(), 'Invalid release directory')
    assets = {}
    for name, (size, digest) in FILES.items():
        path = folder / name
        require(matches(path, head[size], head[digest]), 'Missing or damaged asset: ' + str(path))
        assets[head['tag'] + '/' + name] = (path, head[size])
    return index, assets


async def send_parts(cmd, token, path, size):
    async def stream(child, lane):
        start, end = size * lane // LANES, size * (lane + 1) // LANES
        child.stdin.write(f'PART {token} {lane}\n'.encode())
        # Stream from independent file offsets. Never buffer the entire ZIP.
        with path.open('rb') as source:
            source.seek(start)
            while source.tell() < end:
                data = source.read(min(end - source.tell(), 256 * 1024))
                require(data, 'File truncated during upload')
                child.stdin.write(data)
                await child.stdin.drain()
        child.stdin.close()
        reply = await child.stdout.readline()
        return await child.wait() == 0 and reply == b'OK\n'

    async def send(lane):
        for _ in range(2):
            child = await asyncio.create_subprocess_exec(*cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
            try:
                if await asyncio.wait_for(stream(child, lane), PART_TIMEOUT):
                    return
            except (asyncio.TimeoutError, BrokenPipeError, ConnectionResetError):
                pass
            finally:
                if child.returncode is None:
                    child.kill()
                    await child.wait()
        raise ValueError(f'Origin did not accept lane {lane} of {path.name}')

    await asyncio.gather(*(send(lane) for lane in range(LANES)))


def blocks(file):
    # Seek a content boundary in the compressed stream. A resized file near
    # the beginning of a ZIP should not shift every subsequent block.
    with file.open('rb') as src, mmap.mmap(src.fileno(), 0, access=mmap.ACCESS_READ) as data:
        start = 0
        while start < len(data):
            limit = min(start + 524288, len(data))
            split = data.find(b'\xb1\xea', start + 8192, limit)
            end = split + 2 if split >= 0 else limit
            block = data[start:end]
            yield start, hashlib.sha256(block).digest(), block
            start = end


def make_delta(old, new, output):
    positions = {digest: pos for pos, digest, _ in blocks(old)}
    with output.open('wb') as patch:
        for _, digest, block in blocks(new):
            patch.write(struct.pack('>II', positions.get(digest, 0xffffffff), len(block)))
            if digest not in positions:
                patch.write(block)


def optimize(index, assets, tmp):
    rows = verify(index)
    deltas = {}
    if len(rows) < 2:
        return deltas
    for name in ['Dayline-Win64.zip', 'Dayline-Source.zip']:
        key = rows[0]['tag'] + '/' + name
        path, size = assets[key]
        previous = rows[1]
        old = path.parent.parent / previous['tag'] / name
        length, digest = FILES[name]
        if not matches(old, previous[length], previous[digest]):
            continue
        patch = tmp / name
        make_delta(old, path, patch)
        length = patch.stat().st_size
        if length < size:
            deltas[name] = length
            assets[key] = patch, length
            print('Reusing verified blocks:', name, size, '->', length, flush=True)
    return deltas


def upload(process, index, assets, cmd, deltas=None):
    header = b'DELTA ' + json.dumps(deltas).encode() + b'\n' if deltas else b'PARALLEL\n'
    process.stdin.write(header + index)
    process.stdin.flush()
    pending = assets.copy()
    while True:
        timer = Timer(REPLY_TIMEOUT, process.kill)
        timer.start()
        try:
            line = process.stdout.readline(256).decode('ascii')
        finally:
            timer.cancel()
        require(line.endswith('\n'), 'Interrupted upload request')
        request = line[:-1]
        if request == 'OK':
            return
        parallel = re.fullmatch(r'PARALLEL ([0-9a-f]{32}) (\S+)', request)
        if parallel:
            request = parallel[2]
        require(request in pending, 'Unexpected asset request')
        path, size = pending.pop(request)
        print('Uploading', request, flush=True)
        if parallel:
            require(size >= PARALLEL_MIN, 'Invalid parallel request')
            asyncio.run(send_parts(cmd, parallel[1], path, size))
            process.stdin.write(b'DONE\n')
        else:
            process.stdin.write(f'{size}\n'.encode())
            with path.open('rb') as file:
                copy_exact(file, process.stdin, size)
        process.stdin.flush()


def transfer(cmd, index, assets):
    with tempfile.TemporaryDirectory() as folder:
        assets = assets.copy()
        deltas = optimize(index, assets, Path(folder))
        send(cmd, index, assets, deltas)


def send(cmd, index, assets, deltas):
    with subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as process:
        try:
            upload(process, index, assets, cmd, deltas)
            process.stdin.close()
            require(process.wait(timeout=20) == 0, 'Origin rejected publication')
        except BaseException:
            process.kill()
            raise


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--dir', type=Path, required=True)
    parser.add_argument('--host', required=True)
    parser.add_argument('--identity', type=Path, required=True)
    parser.add_argument('--known-hosts', type=Path, required=True, help='SSH pin for dayline-origin')
    args = parser.parse_args()
    require(re.fullmatch(r'[a-zA-Z0-9.\-]+', args.host), 'Invalid origin host')
    cmd = ['ssh', '-T', '-F', '/dev/null', '-o', 'BatchMode=yes', '-o', 'StrictHostKeyChecking=yes',
           '-o', 'IdentitiesOnly=yes', '-o', 'ConnectTimeout=12', '-o', 'ServerAliveInterval=15',
           '-o', 'HostKeyAlias=dayline-origin', '-o', 'GlobalKnownHostsFile=/dev/null',
           '-o', f'UserKnownHostsFile="{args.known_hosts.resolve()}"',
           '-i', str(args.identity), 'dayline-publish@' + args.host]
    transfer(cmd, *manifest(args.dir))
    print('Published signed Dayline index')


if __name__ == '__main__':
    main()
