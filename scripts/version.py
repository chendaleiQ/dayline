"""Keep the Windows installer, app metadata and Rust executable on a single version."""
import argparse
import json
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parents[1]


def current(root=ROOT, bump=False):
    old = json.loads((root / 'package.json').read_text())['version']
    if not re.fullmatch(r'(?:0|[1-9][0-9]{0,4})(?:\.(?:0|[1-9][0-9]{0,4})){2}', old):
        raise ValueError('Invalid Dayline version')
    parts = list(map(int, old.split('.')))
    parts[-1] += int(bump)
    if max(parts) > 65535:
        raise ValueError('Version exceeds Windows limits')
    new = '.'.join(map(str, parts))
    targets = {'package.json': '"version": "{}"', 'src-tauri/tauri.conf.json': '"version": "{}"',
               'README.md': '# Dayline {}\n', 'src-tauri/Cargo.toml': 'name = "dayline"\nversion = "{}"',
               'src-tauri/Cargo.lock': 'name = "dayline"\nversion = "{}"'}
    updates = {}
    for name, pattern in targets.items():
        path = root / name
        data = path.read_text(encoding='utf-8')
        if data.count(pattern.format(old)) != 1:
            raise ValueError('Version drift: ' + name)
        data = data.replace(pattern.format(old), pattern.format(new))
        if name == 'README.md':
            source = '/dayline-updates/v{}/Dayline-Source.zip'
            if source.format(old) not in data:
                raise ValueError('Version drift in source URL')
            data = data.replace(source.format(old), source.format(new))
        updates[path] = data
    if bump:
        for path, data in updates.items():
            path.write_text(data, encoding='utf-8')
    return 'v' + new


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('--bump', action='store_true')
    print(current(bump=parser.parse_args().bump))
