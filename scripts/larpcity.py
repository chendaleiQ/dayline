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
VERSION = '1.4-rc.4'
REPO = 'https://git.larpcity.xyz/larpcity/larp'
DOWNLOAD = f'{REPO}/releases/download/v{VERSION}'
# SHA256SUMS.txt from the tagged release. Never trust checksums fetched at build time.
PACKAGES = {
    'nvidia': ('larp-v1.4-rc.4-windows-FULL.zip',
               '34a541105d3d4e64e0f3a985d177e7f60e84756dbde621935600a4b111ce1334'),
    'amd': ('larp-v1.4-amd-rc.4-windows-amd-FULL.zip',
            'f52b57daa607193d4c4e669b162c396ae706e2d8f5329f5eadc3cf7ea13cd31e'),
    'arc': ('larp-v1.4-arc-rc.4-windows-arc-FULL.zip',
            '3df1c10d2e597c4e9d30d78263d4cbcae6b52cf836aaf44198e414a7bb0c4eba'),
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
    r'bin/shader-replace/(?:(?:fast|nvidia-od|intel|rt-counts)/)?(?:heap-2097152/)?'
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


SHADER_ROOT = 'bin/shader-replace/'
MANIFEST = SHADER_ROOT + '.build-state/generated-manifest'


def check_shaders(manifest, files):
    # The verified FULL archive lists the exact set for this release. A new
    # replacement shader need not force a manual change to a hardcoded count.
    lines = manifest.decode('utf-8').splitlines()
    if len(lines) < 2 or lines[0] != '# larp-shader-replace-manifest-v1':
        raise ValueError('Invalid LarpCity shader manifest')
    expected = set(lines[1:])
    actual = {name.removeprefix(SHADER_ROOT) for name in files if name.startswith(SHADER_ROOT)}
    if len(expected) != len(lines) - 1 or expected != actual:
        raise ValueError('LarpCity shader files disagree with manifest')
    def binaries(folder):
        return {n[len(folder):] for n in actual if n.startswith(folder)
                and '/' not in n[len(folder):] and n.endswith('.dxil')}

    for prefix in ('', 'fast/', 'intel/', 'nvidia-od/', 'rt-counts/'):
        group = binaries(prefix)
        if not group or group != binaries(prefix + 'heap-2097152/') or not group <= actual:
            raise ValueError(f'Incomplete LarpCity shader variants: {prefix}')
    if any(n.rsplit('.', 1)[0] + '.dxil' not in actual for n in actual):
        raise ValueError('LarpCity shader metadata has no binary')


def runtime(path, expected_commit):
    files = {}
    with zipfile.ZipFile(path) as source:
        for entry in source.infolist():
            if not entry.filename.startswith('Larp/'):
                continue
            name = entry.filename[len('Larp/'):]
            if name not in REQUIRED and name != MANIFEST and not SHADER.fullmatch(name):
                if (name.startswith(SHADER_ROOT) and not entry.is_dir()
                        and name != SHADER_ROOT + '.build-state/publish.lock'):
                    raise ValueError(f'Unexpected LarpCity shader file: {name}')
                continue
            if name in files or not entry.file_size:
                raise ValueError(f'Duplicate or empty LarpCity file: {name}')
            files[name] = source.read(entry)
    missing = REQUIRED - files.keys()
    if missing:
        raise ValueError(f'Missing LarpCity files: {sorted(missing)}')
    check_shaders(files.pop(MANIFEST, b''), files)
    build = files['BUILD.txt'].decode('utf-8')
    exe_hash = hashlib.sha256(files['bin/larp.exe']).hexdigest().upper()
    if f'larp.exe SHA-256: {exe_hash}' not in build:
        raise ValueError('LarpCity executable disagrees with BUILD.txt')
    commit = re.search(r'^Commit: ([a-f0-9]{40})\r?$', build, re.MULTILINE)
    if not commit or commit[1] != expected_commit:
        raise ValueError('LarpCity source revision disagrees with BUILD.txt')
    return files
