"""Select verified offline components from upstream releases. Never run installers."""
from pathlib import Path
from hashlib import sha256
import json
import zipfile

ROOT = Path(__file__).resolve().parents[1]
BUILD = ROOT / 'build'
OUT = BUILD / 'payload'
PLUGINS = OUT / 'plugins'
HASHES = {
    'Kerosene-0.14.5-alpha-larp.zip': '499cdbd3e5a0d3d32eba5689a3531c4bdc996dbf641d42320f0de3c4d23463ea',
    'ViceHook-0.35.0-windows-x64.zip': '0af7a78e013e787a2da5bc1a30c0bae83143ce22ef85f88f5a1d4d7f3673f6e3',
    'garage-1.2.0.zip': 'ac6290539d5906b1dd992d3d2e4abb6922af2ad177c833e7b2d3d201e4c2b80c',
}


def verified(name):
    file = BUILD / 'downloads' / name
    if sha256(file.read_bytes()).hexdigest() != HASHES[name]:
        raise ValueError('SHA-256 mismatch: ' + name)
    return zipfile.ZipFile(file)


def put(root, path, data):
    dest = root / path
    if not dest.resolve().is_relative_to(root.resolve()):
        raise ValueError('Invalid package path')
    dest.parent.mkdir(exist_ok=True, parents=True)
    dest.write_bytes(data)


def stage():
    with verified('Kerosene-0.14.5-alpha-larp.zip') as z:
        for name in z.namelist():
            if name.endswith('/'):
                continue
            if name.startswith('mods/'):
                put(PLUGINS / 'kerosene/larp', name[5:], z.read(name))
            elif name.startswith('licenses/') or name == 'INSTALL.txt':
                put(OUT / 'licenses/kerosene/larp', name, z.read(name))
    with verified('ViceHook-0.35.0-windows-x64.zip') as z:
        for name in ['ViceMenu.asi', 'ViceHook.dll', 'ViceLua.asi']:
            put(PLUGINS / 'vicemenu', name, z.read('bin/' + name))
        for name in ['LICENSE', 'NOTICE.md','docs/VICEMENU.md','docs/COMPAT.md']:
            put(OUT / 'licenses/vicehook', name, z.read(name))
    with verified('garage-1.2.0.zip') as z:
        for name in z.namelist():
            if name.startswith('scripts/garage/') and not name.endswith('/'):
                put(PLUGINS / 'garage', name, z.read(name))
    put(OUT / 'licenses', 'components.json', json.dumps(HASHES,indent=2).encode())


if __name__ == '__main__':
    stage()
