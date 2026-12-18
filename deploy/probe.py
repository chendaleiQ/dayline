"""Compare the signed origin with the private release. Never bless an unknown tag."""
import json
from pathlib import Path
import subprocess
import sys
from urllib.error import HTTPError

from receive import FILES, version
from sign import read_index


def assets(tag):
    release = json.loads(subprocess.check_output(
        ['gh', 'api', 'repos/chendaleiQ/dayline/releases/tags/' + tag]))
    if release['tag_name'] != tag or release['draft'] or release['prerelease']:
        raise ValueError('Version has not passed Windows validation')
    by_name = {a['name']: a for a in release['assets']}
    if len(by_name) != len(release['assets']) or set(by_name) != set(FILES):
        raise ValueError('Incomplete or unexpected release inventory')
    row = {'tag': tag}
    for name, (size, digest) in FILES.items():
        item = by_name[name]
        if not item['digest'].startswith('sha256:') or item['state'] != 'uploaded':
            raise ValueError('No verified asset digest')
        row[size] = item['size']
        row[digest] = item['digest'][7:]
    return row


def probe(tag):
    expected = assets(tag)
    try:
        current = read_index()[0]
    except HTTPError as exc:
        if exc.code == 404 and tag == 'v0.1.1':
            return 'first'
        raise
    if version(current) < version(expected):
        return 'sync'
    if current != expected:
        raise ValueError('Origin is newer or checksums disagree for the same release')
    return 'current'


if __name__ == '__main__':
    tag = 'v' + json.loads(Path('package.json').read_bytes())['version']
    if len(sys.argv) > 1:
        from sign import entry
        if entry(Path(sys.argv[1])) != assets(tag):
            raise ValueError('Downloaded bytes differ from the private GitHub release')
    else:
        print(probe(tag))
