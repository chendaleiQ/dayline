"""Select verified offline components from upstream releases. Never run installers."""
from pathlib import Path
from hashlib import sha256
import json
import shutil
import zipfile

ROOT = Path(__file__).resolve().parents[1]
BUILD = ROOT / 'build'
OUT = BUILD / 'payload'
PLUGINS = OUT / 'plugins'
BOGDY = 'victory-bogdy-v2.6.0-windows-x64-x86-64-v3.zip'
BOGDY_COMMIT = '15b36804'
BOGDY_EXE_SHA256 = '8c6a7cb6ed12abf28eaeeb76273eddf9e7939765c4cc6cdb3addc8f69da16e4c'
HASHES = {
    BOGDY: '39dfd057279f78d2184d2d18f9f8643fd68af7bb7513c41a2aa6b3a80ac99b2a',
    'Kerosene-0.13.5-alpha-larp.zip': '4b45ec4afcd5e666e7fafe6f1897ec344801c5c8ebd1540f3af5f7274aa3d30e',
    'Kerosene-0.13.5-alpha-victory-darner.zip': '5bc842421413bbb2d50a7872b497d8502ec036a26a52e21552fd6ac478ddc7a3',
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
    with verified(BOGDY) as z:
        manifest = json.loads(z.read("build-info.json").decode("utf-8-sig"))
        if (manifest.get("commit") != BOGDY_COMMIT or manifest.get("profile") != "amd"
                or manifest.get("sha256", "").lower() != BOGDY_EXE_SHA256
                or sha256(z.read("victory-amd.exe")).hexdigest() != BOGDY_EXE_SHA256):
            raise ValueError("Bogdy engine metadata or binary does not match the pinned build")
        for name in z.namelist():
            if name.endswith('/'):
                continue
            if name.startswith('mods/'):
                if name.endswith(('/restore_point.ini', '/state.ini')):
                    continue
                put(PLUGINS / 'bogdymenu', name[5:], z.read(name))
            elif name.startswith(('fsr/', 'xess/', 'shader-replace/', 'shader-replace-amd/', 'licenses/', 'D3D12/')) or name in {
                    'build-info.json','LICENSE','NOTICE.md','SDL3-LICENSE.txt','SDL3.dll','victory-amd.exe'}:
                put(OUT / 'cores/bogdy', name, z.read(name))
    for package, folder in [('larp', 'larp'), ('victory-darner', 'victory')]:
        with verified(f'Kerosene-0.13.5-alpha-{package}.zip') as z:
            for name in z.namelist():
                if name.endswith('/'):
                    continue
                if name.startswith('mods/'):
                    put(PLUGINS / 'kerosene' / folder, name[5:], z.read(name))
                elif name.startswith('licenses/') or name == 'INSTALL.txt':
                    put(OUT / 'licenses/kerosene' / folder, name, z.read(name))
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
