"""Public release metadata shared by the server timer and candidate validation."""
import http.client
import json
import os
import re
import time
import urllib.error
import urllib.request

REPOS = {
    'vodka': 'https://git.gtahub.st/github/git.vodka.build--skuza--vodka',
    'larp': 'https://git.larpcity.xyz/larpcity/larp',
    'kovak': 'https://github.com/Diegodevcpp/Kovak',
    'darner': 'https://git.gtahub.st/TrustNo1/Darner',
    'kerosene': 'https://github.com/ACDevkit/Kerosene',
    'vicehook': 'https://github.com/0x000NULL/vicehook',
}

class Offline(Exception):
    pass


def get(url):
    """Only fixed HTTPS metadata endpoints. Never download a candidate archive."""
    req = urllib.request.Request(url, headers={'User-Agent': 'Dayline/0.1 upstream-check'})
    # A CI read token is optional. Never forward it on redirects or to Gitea.
    if url.startswith('https://api.github.com/repos/') and os.getenv('DAYLINE_GITHUB_TOKEN'):
        req.add_unredirected_header('Authorization', 'Bearer ' + os.environ['DAYLINE_GITHUB_TOKEN'])
    for attempt in range(3):
        try:
            with urllib.request.urlopen(req, timeout=12) as response:
                if not response.url.startswith('https://'):
                    raise ValueError('Insecure redirect')
                data = response.read(4_194_305)
                if len(data) > 4_194_304:
                    raise ValueError('Oversized metadata')
                length = response.headers.get('Content-Length')
                if length is not None and len(data) != int(length):
                    raise Offline('Incomplete metadata response')
                # A proxy can also truncate a response with no Content-Length.
                if '/repos/' in url:
                    json.loads(data)
                return data
        except urllib.error.HTTPError as exc:
            if exc.code not in (408, 429, 500, 502, 503, 504) or attempt == 2:
                raise
        except (OSError, http.client.IncompleteRead, json.JSONDecodeError, UnicodeDecodeError, Offline) as exc:
            if attempt == 2:
                raise Offline(str(exc)) from exc
        time.sleep(0.5 * 2**attempt)


VERSION = re.compile(r'v(\d+)\.(\d+)(?:\.(\d+))?(?:\.(\d+))?(?:-(alpha|beta|rc)(?:\.?(\d+))?)?', re.ASCII)


def version(tag):
    m = VERSION.fullmatch(tag)
    if not m:
        raise ValueError(f'Unexpected version {tag}')
    return (*map(int, m.groups('0')[:4]), ('alpha', 'beta', 'rc', None).index(m[5]), int(m[6] or 0))


def latest(tags):
    # Older LarpCity releases used independent GPU tags. Only the shared tag
    # identifies the Windows set we build from.
    return max((tag for tag in tags if VERSION.fullmatch(tag)), key=version)


def release(source):
    host, path = source.removesuffix('/releases')[8:].split('/', 1)
    api = 'https://api.github.com/repos' if host == 'github.com' else f'https://{host}/api/v1/repos'
    rows = json.loads(get(f'{api}/{path}/releases?per_page=12&limit=12'))
    published = {row['tag_name']: row for row in rows if not row.get('draft')}
    tag = latest(published)
    return tag, published[tag]
