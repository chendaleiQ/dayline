"""Archive only the shipped program's source and its pinned open-source build inputs."""
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import zipfile

import cores
import version

ROOT = Path(__file__).resolve().parents[1]
BUILD = ROOT / 'build'
PROJECT = ['LICENSE', 'README.md', 'THIRD-PARTY.md', 'BUILD.md', 'package.json', 'pnpm-lock.yaml',
           'index.html', 'tsconfig.json', 'adapters', 'catalog.json', 'src', 'src-tauri', 'scripts',
           'deploy/index.pub', 'tests/ui.test.mjs', 'tests/catalog.test.mjs',
           'tests/titlebar.test.mjs', 'tests/keycaps.test.mjs']


def inputs():
    defaults = {'vodka': BUILD / 'git-vodka', 'kovak': BUILD / 'kovak',
                'larp': ROOT.parent / 'vodka-dual/dist/larpcity/nvidia',
                'darner': BUILD / 'git-darner',
                'kerosene': ROOT.parent / 'Kerosene'}
    rev = re.search(r'^rev=([a-f0-9]{40})$', (ROOT / 'scripts/chaos.sh').read_text(), re.M)[1]
    sources = dict(cores.PINS, kerosene=('https://github.com/chendaleiQ/Kerosene.git', rev))
    for name, (url, sha) in sources.items():
        source = defaults[name]
        def available():
            return source.is_dir() and subprocess.run(['git', '-C', source, 'cat-file', '-e', sha],
                                                       stderr=subprocess.DEVNULL).returncode == 0
        if not available():
            source = BUILD / ('git-' + name)
            if not available():
                subprocess.run(['git', 'init', '-q', source], check=True)
                subprocess.run(['git', '-C', source, 'fetch', '-q', '--no-tags', '--depth=1', url, sha], check=True)
        subset = ['LICENSE', 'include', 'sdk/vicehook', 'examples/chaos-addon'] if name == 'kerosene' else []
        yield name, source, sha, subset


def make(dest):
    if dest.name != 'Dayline-Source.zip' or dest.parent.name != version.current():
        raise ValueError('Wrong source archive name or version')
    dest.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
        archive = Path(tmp) / dest.name
        subprocess.run(['git', 'archive', '-o', archive, '--prefix=dayline/', 'HEAD', '--', *PROJECT],
                       cwd=ROOT, check=True)
        with zipfile.ZipFile(archive, 'a') as bundle:
            for name, source, sha, subset in inputs():
                path = Path(tmp) / (name + '-' + sha + '.zip')
                subprocess.run(['git', '-C', source, 'archive', '-o', path, sha, '--', *subset], check=True)
                bundle.write(path, 'upstreams/' + path.name)
        with zipfile.ZipFile(archive) as bundle:
            required = {'dayline/deploy/index.pub', 'dayline/src-tauri/src/update/mod.rs', 'dayline/scripts/cores.py'}
            if not required.issubset(bundle.namelist()) or bundle.testzip():
                raise ValueError('Incomplete sources')
        archive.replace(dest)


if __name__ == '__main__':
    make(Path(sys.argv[1]))
