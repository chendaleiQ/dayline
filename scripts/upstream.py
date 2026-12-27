"""Read-only upstream metadata check. --check exits 1 on updates, 2 if inconclusive."""
import argparse
import concurrent.futures
import hashlib
import json
from pathlib import Path
import re
import sys
import urllib.parse
import urllib.request

sys.path.insert(0, str(Path(__file__).resolve().parent))
from fetch import SOURCES, cores, larpcity, plugins

from release_feed import REPOS, get, release, version, Offline
from sync_sources import GARAGE_ZIP_LIMIT

LOCK = {'larp': (larpcity.REPO + '/releases', 'v' + larpcity.VERSION, dict(larpcity.PACKAGES.values()))}
for key, prefix in [('vodka', 'vodka-'), ('kovak', 'kovak-'), ('darner', 'darner.'),
                    ('kerosene', 'Kerosene-'), ('vicehook', ('ViceHook-', 'garage-'))]:
    assets = {n: plugins.HASHES[n] if n in plugins.HASHES else cores.ARCHIVES[n.split('-')[0].split('.')[0]]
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
    if not re.fullmatch(r'[a-zA-Z0-9._-]+\.(?:zip|exe)', name):
        raise ValueError(f'Invalid archive name {name}')
    return dict(name=name, url=f'{base}/{name}', sha256=sha(digest), **extra)


def github(result, key):
    source = result['source_url']
    tag, row = release(source)
    result['tag'] = tag
    base = f'{source}/download/{tag}'
    entries = {a['name']: a.get('digest') for a in row['assets']}
    if len(entries) != len(row['assets']):
        raise ValueError('Duplicate release asset')
    names = {'kovak': ['kovak-win64.zip'],
             'kerosene': [f'Kerosene-{tag[1:]}-larp.zip'],
             'vicehook': [f'ViceHook-{tag[1:]}-windows-x64.zip']}[key]
    if key == 'vicehook':
        garage, = [name for name in entries if re.fullmatch(r'garage-\d+\.\d+\.\d+\.zip', name)]
        names.append(garage)
    for name in names:
        digest = entries[name] or ''
        if not digest.startswith('sha256:'):
            raise ValueError(f'Missing release digest for {name}')
        result['assets'].append(asset(base, name, digest[7:]))
    if key == 'kovak':
        # The release target can be a branch or an annotated tag. Resolve
        # the exact Git object used by the corresponding source build.
        repo = REPOS[key].split('github.com/')[1]
        commit = json.loads(get(f'https://api.github.com/repos/{repo}/commits/{tag}'))['sha']
        if not re.fullmatch('[0-9a-f]{40}', commit):
            raise ValueError('Invalid release commit')
        result['commit'] = commit


def gitea(result, key):
    """Resolve Gitea tags to peeled commits and verify the publisher's checksum list."""
    source = result['source_url']
    tag, row = release(source)
    result['tag'] = tag
    base = f'{source}/download/{tag}'
    names = [item['name'] for item in row['assets']]
    if len(names) != len(set(names)):
        raise ValueError('Duplicate release asset')
    if key == 'darner':
        if 'darner.exe' not in names:
            raise ValueError('Incomplete Darner Windows release')
        matches = re.findall(r'(?im)^\s*sha256\s+of\s+darner\.exe:\s*([a-fA-F0-9]{64})\s*$', row.get('body') or '')
        if len(matches) != 1:
            raise ValueError('Missing or duplicate Darner release checksum')
        result['assets'].append(asset(base, 'darner.exe', matches[0]))
    else:
        if key == 'vodka' and not {'vodka-win64.zip', 'SHA256SUMS.txt'} <= set(names):
            raise ValueError('Incomplete VODKA Windows release')
        sums = get(base + '/SHA256SUMS.txt').decode('utf-8-sig')
        digests = {}
        for line in sums.splitlines():
            if not line.strip():
                continue
            entry = re.fullmatch(r'([a-fA-F0-9]{64})[ \t]+\*?(\S+)', line.strip())
            if not entry or entry[2] in digests:
                raise ValueError('Invalid or duplicate release checksum')
            digests[entry[2]] = entry[1]
        if key == 'vodka':
            name = 'vodka-win64.zip'
            result['assets'].append(asset(base, name, digests[name]))
        else:
            for variant in ('nvidia', 'amd', 'arc'):
                suffix = '' if variant == 'nvidia' else '-' + variant
                name, = [n for n in names if n.endswith(f'-windows{suffix}-FULL.zip')]
                result['assets'].append(asset(base, name, digests[name], variant=variant))
    commit = row.get('target_commitish', '')
    if key in ('vodka', 'darner') or not re.fullmatch('[0-9a-f]{40}', commit):
        repo = urllib.parse.urlsplit(REPOS[key])
        api = f'https://{repo.netloc}/api/v1/repos{repo.path}/tags/{tag}'
        commit = json.loads(get(api))['commit']['sha']
    if not re.fullmatch('[0-9a-f]{40}', commit):
        raise ValueError('Invalid release commit')
    result['commit'] = commit


def inspect(key):
    url, pinned, locked = LOCK[key]
    result = dict(source_url=url, pinned=pinned, tag=None, commit=None, assets=[], error=None)
    try:
        if key in ('larp', 'vodka', 'darner'):
            gitea(result, key)
        else:
            github(result, key)
        candidate = result['tag'] or result['commit']
        if version(candidate) < version(pinned):
            raise ValueError('Upstream metadata is older than lock')
        if candidate == pinned and locked != {a['name']: a['sha256'] for a in result['assets']}:
            raise ValueError('Published assets differ from lock for the same tag')
        if key in ('vodka', 'larp', 'kovak', 'darner') and candidate == pinned and result['commit'] != cores.PINS[key][1]:
            raise ValueError('Source commit differs from lock for the same tag')
        result['status'] = 'current' if pinned == candidate else 'update'
    except Exception as exc:
        result.update(status='offline' if isinstance(exc, Offline) else 'unknown',
                      error=f'{type(exc).__name__}: {exc}')
    return result


class ReleaseRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        target = urllib.parse.urlsplit(newurl)
        if target.scheme != 'https' or target.netloc not in (
                'github.com', 'release-assets.githubusercontent.com', 'objects.githubusercontent.com'):
            raise ValueError('Unexpected Garage release redirect')
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def garage_archives(report, directory):
    """Fetch evidence only for a new ViceHook tag reusing a Garage version."""
    source, pin, locked = LOCK['vicehook']
    tag = report['tag']
    if report['source_url'] != source or report['pinned'] != pin or version(tag) <= version(pin):
        raise ValueError('Unexpected ViceHook release for Garage comparison')
    garage, = [entry for entry in report['assets'] if entry['name'].startswith('garage-')]
    name, candidate = garage['name'], sha(garage['sha256'])
    if name not in locked or candidate == locked[name]:
        return
    if garage['url'] != f'{source}/download/{tag}/{name}':
        raise ValueError('Unexpected Garage URL')
    # No API credentials and no shared build cache. Never overwrite player or
    # build files, even when a release is truncated or a digest has changed.
    opener = urllib.request.build_opener(ReleaseRedirect())
    directory.mkdir(parents=True, exist_ok=True)
    for release_tag, expected in [(pin, sha(locked[name])), (tag, candidate)]:
        url = f'{source}/download/{release_tag}/{name}'
        with opener.open(url, timeout=20) as response:
            data = response.read(GARAGE_ZIP_LIMIT + 1)
        if len(data) > GARAGE_ZIP_LIMIT or hashlib.sha256(data).hexdigest() != expected:
            raise ValueError(f'Invalid Garage download for {release_tag}')
        with (directory / (expected + '.zip')).open('xb') as output:
            output.write(data)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--json', nargs='?', const='-', metavar='PATH', help='JSON output (default stdout)')
    parser.add_argument('--check', action='store_true')
    parser.add_argument('--garage-archives', type=Path, help='stage Garage repack evidence in a fresh directory')
    args = parser.parse_args(argv)
    with concurrent.futures.ThreadPoolExecutor(max_workers=len(LOCK)) as pool:
        reports = dict(zip(LOCK, pool.map(inspect, LOCK)))
    if args.garage_archives and reports['vicehook']['status'] == 'update':
        try:
            garage_archives(reports['vicehook'], args.garage_archives)
        except Exception as exc:
            reports['vicehook'].update(status='unknown', error=f'Garage comparison: {type(exc).__name__}: {exc}')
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
    statuses = {r['status'] for r in reports.values()}
    if args.check and 'update' in statuses:
        return 1
    return 2 if args.check and statuses & {'offline', 'unknown'} else 0


if __name__ == '__main__':
    sys.exit(main())
