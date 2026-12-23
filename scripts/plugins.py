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
    'ViceHook-0.31.0-windows-x64.zip': 'f28c4b142b94ff1127463a40ebeed7840bb9ad4f5985aed4bb51d05098b0f367',
    'garage-1.2.0.zip': '8c810c01901d716ac26b7254f3e61049bde9d92ab59d8747fe49d3fd74af710a',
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
    with verified('ViceHook-0.31.0-windows-x64.zip') as z:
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
