"""Build the embedded Windows LarpCity runtime from verified upstream FULL archives."""
from __future__ import annotations

import hashlib
import os
from pathlib import Path
import re
import subprocess
import tempfile
import zipfile

DIST = Path(__file__).resolve().parents[1] / 'build' / 'downloads'
VERSION = '1.4-rc.2'
REPO = 'https://git.larpcity.xyz/larpcity/larp'
DOWNLOAD = f'{REPO}/releases/download/v{VERSION}'
# SHA256SUMS.txt from the tagged release. Never trust checksums fetched at build time.
PACKAGES = {
    'nvidia': ('larp-v1.4-rc.2-windows-FULL.zip',
               'b266771fcb105b33cb9ba7991fe73557fb79d28e9d4ce97e528fdff8c3800e37'),
    'amd': ('larp-v1.4-amd-rc.2-windows-amd-FULL.zip',
            '3d5e12e815942e8edc0cfa50e3d06659b2183716614f5dcc9f4027f0a7a693e3'),
    'arc': ('larp-v1.4-arc-rc.2-windows-arc-FULL.zip',
            'ffaec706610240b86dc30b062075db09a5fbdd2e3352b44339708c25ee971c2f'),
}
# Direct launch and optional SDL input. VODKA manages graphics add-ons.
REQUIRED = {
    'BUILD.txt', 'LICENSE.txt', 'THIRD-PARTY.txt', 'bin/larp.exe',
    'bin/msvcp140.dll', 'bin/vcruntime140.dll', 'bin/vcruntime140_1.dll',
    'bin/D3D12/D3D12Core.dll', 'bin/D3D12/d3d12SDKLayers.dll',
    'bin/D3D12/LICENSE-Microsoft-Agility-SDK.txt',
    'bin/sdl/SDL3.dll', 'bin/sdl/LICENSE-SDL.txt', 'bin/sdl/README-SDL3.txt',
}
SHADER = re.compile(
    r'bin/shader-replace/(?:(?:nvidia-od|intel|rt-counts)/)?(?:heap-2097152/)?'
    r'[a-f0-9]{16}\.(?:pixel|compute)\.(?:dxil|views|interface)'
)


def digest(path):
    sha = hashlib.sha256()
    with path.open('rb') as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b''):
            sha.update(chunk)
    return sha.hexdigest()


def fetch(directory, name, expected):
    path = directory / name
    if path.exists():
        if digest(path) != expected:
            raise ValueError(f'Cached LarpCity SHA-256 mismatch: {name}')
        return path
    with tempfile.TemporaryDirectory(dir=directory) as tmp:
        part = Path(tmp) / name
        subprocess.run([
            'curl.exe' if os.name == 'nt' else 'curl', '--disable', '--fail', '--location',
            '--silent', '--show-error', '--proto', '=https', '--retry', '3',
            '--connect-timeout', '30', '--max-time', '900', '--output', part, f'{DOWNLOAD}/{name}',
        ], check=True)
        if digest(part) != expected:
            raise ValueError(f'Downloaded LarpCity SHA-256 mismatch: {name}')
        part.replace(path)
    return path


def runtime(path, archive_hash):
    files = {}
    with zipfile.ZipFile(path) as source:
        for entry in source.infolist():
            if not entry.filename.startswith('Larp/'):
                continue
            name = entry.filename[len('Larp/'):]
            if name not in REQUIRED and not SHADER.fullmatch(name):
                continue
            if name in files or not entry.file_size:
                raise ValueError(f'Duplicate or empty LarpCity file: {name}')
            files[name] = source.read(entry)
    missing = REQUIRED - files.keys()
    if missing:
        raise ValueError(f'Missing LarpCity files: {sorted(missing)}')
    if len(files) - len(REQUIRED) != 310:
        raise ValueError('Expected all 310 LarpCity shader files')
    build = files['BUILD.txt'].decode('utf-8')
    exe_hash = hashlib.sha256(files['bin/larp.exe']).hexdigest().upper()
    if f'larp.exe SHA-256: {exe_hash}' not in build:
        raise ValueError('LarpCity executable disagrees with BUILD.txt')
    commit = re.search(r'^Commit: ([a-f0-9]{40})\r?$', build, re.MULTILINE)
    if not commit:
        raise ValueError('Missing LarpCity source revision in BUILD.txt')
    return files
