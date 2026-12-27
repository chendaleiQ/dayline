"""Generate a review-only patch from a trusted scripts/upstream.py --json report.

No downloads, builds, imports of project code, or changes to the working tree.
Archive hashes become build-time checks in fetch.py. Supply independent pins via
--trusted pins.json, e.g. {"kovak":{"tag":"v1.4.0","sha256":{"kovak-win64.zip":"..."}}}.
Only missing digests may be supplied, never conflicting ones. Exit 2 means blocked components were omitted,
1 means invalid input, 0 means all components current or proposed.
"""
import argparse
import ast
import difflib
import hashlib
import io
import json
from pathlib import Path
import re
import stat
import sys
import tempfile
import zipfile
import zlib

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
GARAGE_ZIP_LIMIT = 1024 * 1024
GARAGE_PAYLOAD_LIMIT = 4 * GARAGE_ZIP_LIMIT
VERSION = r'(\d+)\.(\d+)(?:\.(\d+))?(?:\.(\d+))?(?:-(alpha|beta|rc)(?:\.?(\d+))?)?'


def require(condition, why):
    if not condition:
        raise ValueError(why)


def version(value):
    match = re.fullmatch(VERSION, value, re.ASCII)
    require(match, f'unsupported version {value!r}')
    a, b, c, d, stage, n = match.groups()
    return int(a), int(b), int(c or 0), int(d or 0), ('alpha', 'beta', 'rc', None).index(stage), int(n or 0)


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


def garage_contents(directory, digest):
    """Read only digest-bound archives. Never extract or run a candidate."""
    require(directory is not None, 'same Garage version has a different digest without archive evidence')
    path = directory / (checked_hex(digest, 64, 'Garage digest') + '.zip')
    require(path.is_file() and not path.is_symlink(), 'missing Garage archive evidence')
    try:
        with path.open('rb') as stream:
            data = stream.read(GARAGE_ZIP_LIMIT + 1)
        require(len(data) <= GARAGE_ZIP_LIMIT and hashlib.sha256(data).hexdigest() == digest,
                'oversized or unverified Garage archive')
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            require(0 < len(archive.infolist()) <= 128, 'unexpected Garage entry count')
            result, seen, total = {}, set(), 0
            for entry in archive.infolist():
                name = entry.filename
                folder = entry.is_dir()
                parts = name.removesuffix('/').split('/')
                # Restrict the exception to ordinary, unambiguous Windows paths
                # in the known Garage tree, including optional directory records.
                require(name == entry.orig_filename and
                        (name == 'scripts/' or name.startswith('scripts/garage/')) and
                        all(re.fullmatch(r'[A-Za-z0-9_][A-Za-z0-9_.-]*', part)
                            and not part.endswith('.')
                            and not re.fullmatch(r'CON|PRN|AUX|NUL|COM[0-9]|LPT[0-9]',
                                                 part.split('.')[0], re.I) for part in parts),
                        'unsafe Garage path')
                key = name.rstrip('/').lower()
                require(key not in seen, 'duplicate Garage path')
                seen.add(key)
                mode = stat.S_IFMT(entry.external_attr >> 16)
                require(mode in (0, stat.S_IFDIR if folder else stat.S_IFREG)
                        and not (entry.external_attr & 0x400) and not (entry.flag_bits & 1)
                        and entry.compress_type in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED),
                        'unsupported Garage entry')
                total += entry.file_size
                require(total <= GARAGE_PAYLOAD_LIMIT and (not folder or not entry.file_size),
                        'oversized Garage payload')
                result[name] = archive.read(entry)
            require(result.get('scripts/garage/main.lua'), 'missing Garage entry point')
            # ViceHook also republishes Garage for documentation corrections.
            # Ignore only the text of these two existing files. A rename,
            # addition, binary payload, license or runtime change still blocks.
            for name in ('scripts/garage/README.md', 'scripts/garage/CHANGELOG.md'):
                if name in result:
                    text = result[name].decode('utf-8-sig')
                    require(text.strip() and all(c in '\r\n\t' or ord(c) >= 32 for c in text),
                            'invalid Garage documentation')
                    result[name] = b''
            return result
    except (OSError, EOFError, RuntimeError, zipfile.BadZipFile, zlib.error) as exc:
        raise ValueError('unreadable Garage archive') from exc


def propose(files, key, item, trusted, garage_archives=None):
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
        require(asset['url'] == after + name, f'unexpected URL for {name}')
        start, previous = capture(files, path, '(' + re.escape(marker) + r"\s*)'([a-f0-9]{64})'")
        sha = digest(name, asset['sha256'])
        # Multiple archives may intentionally have the same digest.
        if key == 'vicehook' and name.startswith('garage-') and marker == f"'{name}':" and previous != sha:
            require(asset['sha256'] == sha, 'missing official Garage release digest')
            require(garage_contents(garage_archives, previous) == garage_contents(garage_archives, sha),
                    'same Garage version has different files')
        replace(files, path, start + repr(previous), start + repr(sha))

    def plugin_version(plugin, current, updated):
        marker = capture(files, RUST, rf'(id: "{plugin}"\.into\(\),\s*name: [^\n]+\s*version: ")')
        replace(files, RUST, marker + current + '"', marker + updated + '"')

    if key in ('vodka', 'larp', 'kovak', 'darner'):
        revision(files, key, item)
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
    elif key == 'darner':
        archive(CORES, "'darner':", 'darner.exe')
    elif key == 'kerosene':
        archive(PLUGINS, f"'Kerosene-{old}-larp.zip':", f'Kerosene-{new}-larp.zip')
        replace(files, PLUGINS, f'Kerosene-{old}-', f'Kerosene-{new}-', 2)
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
        require(match[1] == garage or version(match[1]) > version(garage), 'ambiguous Garage version')
        archive(PLUGINS, f"'garage-{garage}.zip':", filename)
        replace(files, PLUGINS, f'garage-{garage}.zip', filename, 2)
        plugin_version('garage', garage, match[1])
        replace(files, CREDITS, f'Garage {garage}', f'Garage {match[1]}')
    require(not assets, f'unexpected assets: {list(assets)}')


INPUTS = (CORES, FETCH, PLUGINS, LARP, RUST, ENGINES, CREDITS, 'README.md')


def generate(root, report, trusted, garage_archives=None):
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
            propose(proposal, key, item, trusted.get(key, {}), garage_archives)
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
    parser.add_argument('--garage-archives', type=Path, help='offline directory of digest-named Garage ZIPs')
    parser.add_argument('--trusted', type=Path, help='independently verified per-tag SHA-256 pins')
    args = parser.parse_args()
    try:
        out = args.output
        require(out.suffix == '.patch' and not out.is_symlink(), 'output must be a .patch file')
        require(out.resolve() not in (p.resolve() for p in (args.report, args.trusted) if p), 'output aliases input')
        patch, blocked = generate(ROOT, load(args.report), load(args.trusted) if args.trusted else {},
                                  args.garage_archives)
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
