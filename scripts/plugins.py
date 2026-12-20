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
    'Kerosene-0.14.1-alpha-larp.zip': 'cdd5b6b7faf4a0910d88f38998e672f046ccd4d1078aecd63ff1d76476922c6d',
    'ViceHook-0.28.1-windows-x64.zip': '1f680106b9502a3d7cdaec89749875ab07e2cb22f9b08ca73a4272abf6870834',
    'garage-1.2.0.zip': '5b7accf67e029cd8069ba15e6444c0a34029ba3c9f03ab6a87643ec2bbf81d34',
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
    with verified('Kerosene-0.14.1-alpha-larp.zip') as z:
        for name in z.namelist():
            if name.endswith('/'):
                continue
            if name.startswith('mods/'):
                put(PLUGINS / 'kerosene/larp', name[5:], z.read(name))
            elif name.startswith('licenses/') or name == 'INSTALL.txt':
                put(OUT / 'licenses/kerosene/larp', name, z.read(name))
    with verified('ViceHook-0.28.1-windows-x64.zip') as z:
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
