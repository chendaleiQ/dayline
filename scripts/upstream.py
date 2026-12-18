"""Read-only upstream metadata check. --check exits 1 on updates, 2 if inconclusive."""
import argparse
import concurrent.futures
import hashlib
import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from fetch import SOURCES, cores, larpcity, plugins

from release_feed import REPOS, get, release, version, Offline

LOCK = {'larp': (larpcity.REPO + '/releases', 'v' + larpcity.VERSION, dict(larpcity.PACKAGES.values()))}
for key, prefix in [('vodka', 'vodka-'), ('kovak', 'kovak-'), ('bogdy', 'victory-'),
                    ('kerosene', 'Kerosene-'), ('vicehook', ('ViceHook-', 'garage-'))]:
    assets = {n: plugins.HASHES[n] if n in plugins.HASHES else cores.ARCHIVES[n.split('-')[0]]
              for n in SOURCES if n.startswith(prefix)}
    url, tag = SOURCES[next(iter(assets))].rstrip('/').rsplit('/', 1)
    LOCK[key] = (url.removesuffix('/download'), tag, assets)
if {key: row[0] for key, row in LOCK.items()} != {key: url + '/releases' for key, url in REPOS.items()}:
    raise ValueError('Build locks and public release endpoints disagree')


def sha(value):
    if not re.fullmatch('[0-9a-fA-F]{64}', value):
        raise ValueError('Missing or invalid SHA-256')
    return value.lower()


def asset(base, name, digest, **extra):
    if not re.fullmatch(r'[a-zA-Z0-9._-]+\.zip(?:\.\d{3})?', name):
        raise ValueError(f'Invalid archive name {name}')
    return dict(name=name, url=f'{base}/{name}' if base else None, sha256=sha(digest), **extra)


def github(result, key):
    source = result['source_url']
    tag, row = release(source)
    result['tag'] = tag
    base = f'{source}/download/{tag}'
    entries = {a['name']: a.get('digest') for a in row['assets']}
    names = {'vodka': ['vodka-win64.zip'], 'kovak': ['kovak-win64.zip'],
             'kerosene': [f'Kerosene-{tag[1:]}-{flavor}.zip' for flavor in ('larp', 'victory-darner')],
             'vicehook': [f'ViceHook-{tag[1:]}-windows-x64.zip']}[key]
    if key == 'vicehook':
        garage, = [name for name in entries if re.fullmatch(r'garage-\d+\.\d+\.\d+\.zip', name)]
        names.append(garage)
    for name in names:
        digest = entries[name] or ''
        if not digest.startswith('sha256:'):
            raise ValueError(f'Missing release digest for {name}')
        result['assets'].append(asset(base, name, digest[7:]))
    if key in ('vodka', 'kovak'):
        # The release target can be a branch or an annotated tag. Resolve
        # the exact Git object used by the corresponding source build.
        repo = REPOS[key].split('github.com/')[1]
        commit = json.loads(get(f'https://api.github.com/repos/{repo}/commits/{tag}'))['sha']
        if not re.fullmatch('[0-9a-f]{40}', commit):
            raise ValueError('Invalid release commit')
        result['commit'] = commit


def larp(result):
    source = result['source_url']
    tag, row = release(source)
    result['tag'] = tag
    base = f'{source}/download/{tag}'
    sums = get(base + '/SHA256SUMS.txt').decode()
    digests = {name: digest for digest, name in re.findall(r'(?m)^([a-fA-F0-9]{64})[ \t]+\*?(\S+)', sums)}
    for variant in ('nvidia', 'amd', 'arc'):
        suffix = '' if variant == 'nvidia' else '-' + variant
        name, = [a['name'] for a in row['assets'] if a['name'].endswith(f'-windows{suffix}-FULL.zip')]
        result['assets'].append(asset(base, name, digests[name], variant=variant))
    commit = row.get('target_commitish', '')
    if not re.fullmatch('[0-9a-f]{40}', commit):
        api = source.replace('/larpcity/larp/releases', '/api/v1/repos/larpcity/larp/tags/')
        commit = json.loads(get(api + tag))['commit']['sha']
    if not re.fullmatch('[0-9a-f]{40}', commit):
        raise ValueError('Invalid LarpCity commit')
    result['commit'] = commit


def bogdy(result):
    source = result['source_url']
    tag, row = release(source)
    result['tag'] = tag
    base = f'{source}/download/{tag}'
    catalog = source + '/download/engine-catalog/catalog.json'
    raw = get(catalog)
    if hashlib.sha256(raw).hexdigest() != sha(get(catalog + '.sha256').decode().strip().split()[0]):
        raise ValueError('Engine catalog SHA-256 mismatch')
    engine, = [e for e in json.loads(raw)['engines'] if e['tag'] == tag]
    files = {a['name'] for a in row['assets']}
    name = engine['zip_name']
    parts = [asset(base, p['name'], p['sha256']) for p in engine['parts']]
    if [p['name'] for p in parts] != [f'{name}.{i:03d}' for i in range(1, 5)] or any(
            p['name'] not in files for p in parts):
        raise ValueError('Expected all four Bogdy ZIP parts')
    result['assets'] = [asset(None, name, engine['zip_sha256'], parts=parts)]
    info = json.loads(get(base + '/build-info.json'))
    if not re.fullmatch('[0-9a-f]{8,40}', info['commit']):
        raise ValueError('Invalid Bogdy build commit')
    result.update(commit=info['commit'], exe_sha256=sha(info['sha256']))


def inspect(key):
    url, pinned, locked = LOCK[key]
    result = dict(source_url=url, pinned=pinned, tag=None, commit=None, assets=[], error=None)
    try:
        if key in ('vodka', 'kerosene', 'kovak', 'vicehook'):
            github(result, key)
        else:
            {'larp': larp, 'bogdy': bogdy}[key](result)
        candidate = result['tag'] or result['commit']
        if version(candidate) < version(pinned):
            raise ValueError('Upstream metadata is older than lock')
        if candidate == pinned and locked != {a['name']: a['sha256'] for a in result['assets']}:
            raise ValueError('Published assets differ from lock for the same tag')
        if key in ('vodka', 'larp', 'kovak') and candidate == pinned and result['commit'] != cores.PINS[key][1]:
            raise ValueError('Source commit differs from lock for the same tag')
        if key == 'bogdy' and candidate == pinned and (
                result['commit'] != plugins.BOGDY_COMMIT or result['exe_sha256'] != plugins.BOGDY_EXE_SHA256):
            raise ValueError('Bogdy build differs from lock for the same tag')
        result['status'] = 'current' if pinned == candidate else 'update'
    except Exception as exc:
        result.update(status='offline' if isinstance(exc, Offline) else 'unknown',
                      error=f'{type(exc).__name__}: {exc}')
    return result


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--json', nargs='?', const='-', metavar='PATH', help='JSON output (default stdout)')
    parser.add_argument('--check', action='store_true')
    args = parser.parse_args(argv)
    with concurrent.futures.ThreadPoolExecutor(max_workers=7) as pool:
        reports = dict(zip(LOCK, pool.map(inspect, LOCK)))
    if args.json:
        output = json.dumps(dict(schema=1, components=reports), indent=2, ensure_ascii=False)
        if args.json == '-':
            print(output)
        else:
            Path(args.json).write_text(output + '\n', encoding='utf-8')
    else:
        labels = {'current': '当前', 'update': '有更新', 'offline': '离线', 'unknown': '未知'}
        for key, report in reports.items():
            print(key, labels[report['status']], report['tag'] or '', report['commit'] or '',
                  report['error'] or '', report['source_url'])
            for item in report['assets']:
                print(' ', item['name'], item['sha256'], item['url'] or '')
                for part in item.get('parts', []):
                    print('   ', part['url'], part['sha256'])
    statuses = {r['status'] for r in reports.values()}
    if args.check and 'update' in statuses:
        return 1
    return 2 if args.check and statuses & {'offline', 'unknown'} else 0


if __name__ == '__main__':
    sys.exit(main())
