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
    'Kerosene-0.14.0-alpha-larp.zip': '96670568da388bc843266c3d0da31a5c756065734b75f6f12d9f8e829375ec5a',
    'ViceHook-0.26.0-windows-x64.zip': '3cb4ab758b494c12e9eb09c6002edb555dbf83e3779ef2229239fcb7bcc0cd18',
    'garage-1.2.0.zip': '26aa38adbe8481121f05450a643d282769836577b05a6d88a06880f6ccc5b7b4',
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
    with verified('Kerosene-0.14.0-alpha-larp.zip') as z:
        for name in z.namelist():
            if name.endswith('/'):
                continue
            if name.startswith('mods/'):
                put(PLUGINS / 'kerosene/larp', name[5:], z.read(name))
            elif name.startswith('licenses/') or name == 'INSTALL.txt':
                put(OUT / 'licenses/kerosene/larp', name, z.read(name))
    with verified('ViceHook-0.26.0-windows-x64.zip') as z:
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
