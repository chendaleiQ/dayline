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
    'Kerosene-0.13.5-alpha-larp.zip': '4b45ec4afcd5e666e7fafe6f1897ec344801c5c8ebd1540f3af5f7274aa3d30e',
    'ViceHook-0.15.0-windows-x64.zip': '5f35da6a9e4788bd4fc4a3ece8a729143221390f12138390295e70a8fda650ca',
    'garage-1.2.0.zip': 'd23a69edf2e460a46daad6747d070ca496aafa3b9ebc56cb5c4c4b66dabea7cb',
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
    with verified('Kerosene-0.13.5-alpha-larp.zip') as z:
        for name in z.namelist():
            if name.endswith('/'):
                continue
            if name.startswith('mods/'):
                put(PLUGINS / 'kerosene/larp', name[5:], z.read(name))
            elif name.startswith('licenses/') or name == 'INSTALL.txt':
                put(OUT / 'licenses/kerosene/larp', name, z.read(name))
    with verified('ViceHook-0.15.0-windows-x64.zip') as z:
        for name in ['ViceMenu.asi','ViceHook.dll']:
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
