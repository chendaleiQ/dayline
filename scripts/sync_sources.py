"""Generate a review-only patch from a trusted scripts/upstream.py --json report.

No downloads, builds, imports of project code, or changes to the working tree.
Archive hashes become build-time checks in fetch.py. Supply independent pins via
--trusted pins.json, e.g. {"kovak":{"tag":"v1.4.0","sha256":{"kovak-win64.zip":"..."}}}.
Only missing digests may be supplied, never conflicting ones. For Bogdy pin the
combined ZIP and victory-amd.exe. Exit 2 means blocked components were omitted,
1 means invalid input, 0 means all components current or proposed.
"""
import argparse
import ast
import difflib
import json
from pathlib import Path
import re
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
from release_feed import REPOS

SOURCES = {key: url + '/releases' for key, url in REPOS.items()}
CORES = 'scripts/cores.py'
FETCH = 'scripts/fetch.py'
PLUGINS = 'scripts/plugins.py'
LARP = 'scripts/larpcity.py'
RUST = 'src-tauri/src/plugins.rs'
ENGINES = 'adapters/engines.json'
CREDITS = 'THIRD-PARTY.md'
VERSION = r'(\d+)\.(\d+)(?:\.(\d+))?(?:-(alpha|beta|rc)(?:\.?(\d+))?)?'


def require(condition, why):
    if not condition:
        raise ValueError(why)


def version(value):
    match = re.fullmatch(VERSION, value, re.ASCII)
    require(match, f'unsupported version {value!r}')
    a, b, c, stage, n = match.groups()
    return int(a), int(b), int(c or 0), ('alpha', 'beta', 'rc', None).index(stage), int(n or 0)


def checked_hex(value, size, label):
    require(isinstance(value, str) and re.fullmatch(f'[a-f0-9]{{{size}}}', value)
            and int(value, 16), f'missing or invalid {label}')
    return value


def load(path):
    def unique(pairs):
        obj = dict(pairs)
        require(len(obj) == len(pairs), 'duplicate JSON keys')
        return obj
    return json.loads(path.read_text(encoding='utf-8'), object_pairs_hook=unique)


def replace(files, path, old, new, count=1):
    require(files[path].count(old) == count, f'pin drift in {path}: {old!r}')
    files[path] = files[path].replace(old, new)


def capture(files, path, pattern):
    found = re.findall(pattern, files[path], re.M)
    require(len(found) == 1, f'pin drift in {path}: {pattern}')
    return found[0]


def revision(files, key, item):
    sha = checked_hex(item['commit'], 40, 'source revision')
    old = capture(files, CORES, rf"^    '{key}': \(.*?, '([a-f0-9]{{40}})'\),$")
    replace(files, CORES, old, sha)
    replace(files, CREDITS, old, sha)


def larp_names(v):
    base, sep, suffix = v.partition('-')
    return {variant: f'larp-v{base}{gpu}{sep}{suffix}-windows{gpu}-FULL.zip'
            for variant, gpu in [('nvidia', ''), ('amd', '-amd'), ('arc', '-arc')]}


def propose(files, key, item, trusted):
    require(item['source_url'] == SOURCES[key] and not item.get('error'), 'unexpected source or failed check')
    def engine_version(current, updated):
        engine = next(e for e in json.loads(files[ENGINES]) if e['id'] == key)
        require(version(updated) >= version(current), 'older engine version')
        marker = f'"id":"{key}","name":"{engine["name"]}","version":"'
        replace(files, ENGINES, marker + current + '"', marker + updated + '"')
        replace(files, 'README.md', f'| {engine["name"]} | {current} |', f'| {engine["name"]} | {updated} |')

    tag, pin = item['tag'], item['pinned']
    require(tag.startswith('v') and pin.startswith('v'), 'unexpected tag format')
    old, new = pin[1:], tag[1:]
    require(version(new) > version(old), 'same version or downgrade')
    if trusted:
        require(trusted['tag'] == tag and isinstance(trusted['sha256'], dict), 'trusted pin tag mismatch')
    assets = {a['name']: a for a in item['assets']}
    require(len(assets) == len(item['assets']), 'duplicate asset')
    prefix = SOURCES[key] + '/download/'
    before, after = prefix + pin + '/', prefix + tag + '/'

    def digest(name, reported):
        fixed = trusted.get('sha256', {}).get(name)
        if fixed is not None and reported is not None:
            require(fixed == reported, f'conflicting SHA-256 for {name}')
        return checked_hex(fixed if reported is None else reported, 64, f'SHA-256 for {name}')

    def archive(path, marker, name, variant=None):
        asset = assets.pop(name)
        if variant:
            require(asset['variant'] == variant, 'unexpected GPU variant')
        if key == 'bogdy':
            require(asset['url'] is None, 'expected a split ZIP')
            parts = asset['parts']
            require(len(parts) == 4, 'expected four Bogdy parts')
            for i, part in enumerate(parts, 1):
                expected = f'{name}.{i:03d}'
                digest(expected, part['sha256'])
                require(part['name'] == expected and part['url'] == after + expected, 'unexpected Bogdy part')
        else:
            require(asset['url'] == after + name, f'unexpected URL for {name}')
        start, previous = capture(files, path, '(' + re.escape(marker) + r"\s*)'([a-f0-9]{64})'")
        sha = digest(name, asset['sha256'])
        # Multiple archives may intentionally have the same digest.
        if name.startswith('garage-') and marker == f"'{name}':":
            require(previous == sha, 'same Garage version has a different digest')
        replace(files, path, start + repr(previous), start + repr(sha))

    def plugin_version(plugin, current, updated):
        marker = capture(files, RUST, rf'(id: "{plugin}"\.into\(\),\s*name: [^\n]+\s*version: ")')
        replace(files, RUST, marker + current + '"', marker + updated + '"')

    if key in ('vodka', 'larp', 'kovak'):
        revision(files, key, item)
    if key in ('vodka', 'larp', 'kovak', 'bogdy'):
        engine_version(old, new)
    if key == 'larp':
        replace(files, LARP, f"VERSION = '{old}'", f"VERSION = '{new}'")
        if '-' not in new:
            files['README.md'] = files['README.md'].replace(f'| LARP | {new} | 采用预发布版。', f'| LARP | {new} | ')
        for variant, name in larp_names(new).items():
            previous = larp_names(old)[variant]
            archive(LARP, f"'{variant}': ('{previous}',", name, variant)
            replace(files, LARP, previous, name)
    else:
        replace(files, FETCH, before, after)
    replace(files, CREDITS, SOURCES[key] + '/tag/' + pin + ')', SOURCES[key] + '/tag/' + tag + ')')
    if key == 'vodka':
        archive(CORES, "'vodka':", 'vodka-win64.zip')
    elif key == 'kovak':
        archive(CORES, "'kovak':", 'kovak-win64.zip')
    elif key == 'kerosene':
        for suffix in ('larp', 'victory-darner'):
            archive(PLUGINS, f"'Kerosene-{old}-{suffix}.zip':", f'Kerosene-{new}-{suffix}.zip')
        replace(files, PLUGINS, f'Kerosene-{old}-', f'Kerosene-{new}-', 3)
        plugin_version(key, old, new)
        replace(files, CREDITS, f'[Kerosene {old}]', f'[Kerosene {new}]')
    elif key == 'vicehook':
        archive(PLUGINS, f"'ViceHook-{old}-windows-x64.zip':", f'ViceHook-{new}-windows-x64.zip')
        replace(files, PLUGINS, f'ViceHook-{old}-', f'ViceHook-{new}-', 2)
        plugin_version('vicemenu', old, new)
        replace(files, CREDITS, f'[ViceHook {old}]', f'[ViceHook {new}]')
        garage = capture(files, PLUGINS, r"'garage-([0-9.]+)\.zip':")
        require(len(assets) == 1, 'expected Garage in the same release')
        filename = next(iter(assets))
        match = re.fullmatch(r'garage-([0-9.]+)\.zip', filename)
        require(match and version(match[1]) >= version(garage), 'missing or older Garage')
        archive(PLUGINS, f"'garage-{garage}.zip':", filename)
        replace(files, PLUGINS, f'garage-{garage}.zip', filename, 2)
        plugin_version('garage', garage, match[1])
        replace(files, CREDITS, f'Garage {garage}', f'Garage {match[1]}')
    elif key == 'bogdy':
        archive(PLUGINS, 'BOGDY:', f'victory-bogdy-{tag}-windows-x64-x86-64-v3.zip')
        replace(files, PLUGINS, f'victory-bogdy-{pin}-', f'victory-bogdy-{tag}-')
        plugin_version('bogdymenu', '随核心 ' + old, '随核心 ' + new)
        commit = checked_hex(item['commit'], 40 if len(item['commit']) == 40 else 8, 'Bogdy build commit')
        exe = digest('victory-amd.exe', item['exe_sha256'])
        previous = capture(files, PLUGINS, r"""^BOGDY_COMMIT = ['"]([a-f0-9]{8}|[a-f0-9]{40})['"]""")
        previous_exe = capture(files, PLUGINS, r"""^BOGDY_EXE_SHA256 = ['"]([a-f0-9]{64})['"]""")
        replace(files, PLUGINS, previous, commit)
        for path in (PLUGINS, 'scripts/catalog_bogdy.py', 'src-tauri/src/tests.rs'):
            replace(files, path, previous_exe, exe)
        replace(files, 'scripts/catalog_bogdy.py', f'Bogdy {pin}', f'Bogdy {tag}')
        files['scripts/catalog_bogdy.py'] = files['scripts/catalog_bogdy.py'].replace(
            'Checked against the release\'s settings table', 'Recheck against the release\'s settings table')
        files['README.md'] = files['README.md'].replace(
            f'公开源码标签与发行程序的 {previous} 提交不符', f'发行程序标注的提交为 {previous}')
        if previous in files['README.md']:
            replace(files, 'README.md', previous, commit)
    require(not assets, f'unexpected assets: {list(assets)}')


INPUTS = (CORES, FETCH, PLUGINS, LARP, RUST, ENGINES, CREDITS, 'README.md',
          'scripts/catalog_bogdy.py', 'src-tauri/src/tests.rs')


def generate(root, report, trusted):
    require(isinstance(report, dict) and report.get('schema') == 1, 'expected upstream schema 1')
    items = report.get('components')
    require(isinstance(items, dict) and not (items.keys() - SOURCES.keys()), 'unexpected component list')
    require(isinstance(trusted, dict) and not (trusted.keys() - SOURCES.keys()), 'invalid trusted pin file')
    original = {p: (root / p).read_text(encoding='utf-8') for p in INPUTS}
    files = original.copy()
    blocked = {}
    for key in SOURCES:
        try:
            item = items[key]
            if item['status'] == 'current' and not item.get('error'):
                continue
            require(item['status'] == 'update', f"status {item['status']!r}: {item.get('error')!r}")
            proposal = files.copy()
            propose(proposal, key, item, trusted.get(key, {}))
            files = proposal
        except (TypeError, AttributeError, StopIteration, KeyError, ValueError) as exc:
            blocked[key] = f'{type(exc).__name__}: {exc}'
    lines = []
    for path in sorted(files):
        if files[path] == original[path]:
            continue
        if path.endswith('.py'):
            ast.parse(files[path])
        elif path.endswith('.json'):
            json.loads(files[path])
        lines.extend(difflib.unified_diff(original[path].splitlines(True), files[path].splitlines(True),
                                          fromfile='a/' + path, tofile='b/' + path))
    return ''.join(lines), blocked


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--report', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--trusted', type=Path, help='independently verified per-tag SHA-256 pins')
    args = parser.parse_args()
    try:
        out = args.output
        require(out.suffix == '.patch' and not out.is_symlink(), 'output must be a .patch file')
        require(out.resolve() not in (p.resolve() for p in (args.report, args.trusted) if p), 'output aliases input')
        patch, blocked = generate(ROOT, load(args.report), load(args.trusted) if args.trusted else {})
        out.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=out.parent) as work:
            tmp = Path(work) / 'candidate.patch'
            tmp.write_bytes(patch.encode('utf-8'))
            tmp.replace(out)
        for key, error in blocked.items():
            print(f'BLOCKED {key}: {error}', file=sys.stderr)
        print(f'{out}: {len(patch.encode("utf-8"))} bytes, {len(blocked)} blocked')
        return 2 if blocked else 0
    except (OSError, ValueError, SyntaxError) as exc:
        print(f'Invalid input: {exc}', file=sys.stderr)
        return 1


if __name__ == '__main__':
    sys.exit(main())
