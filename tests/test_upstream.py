"""Offline tests: helpers never contact a real endpoint."""
import contextlib
import hashlib
import io
import json
from pathlib import Path
import sys
import unittest
from unittest.mock import patch
from urllib.error import HTTPError

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'scripts'))
import upstream as u
import release_feed as feed_api


class UpstreamTests(unittest.TestCase):
    def test_versions(self):
        self.assertEqual(feed_api.latest(['launcher-v9.0', 'engine-catalog', 'v1.3.1-arc-rc.4', 'v1.3.1-rc.3-test1',
                                   'v1.4-rc.2', 'v1.4-rc.10']), 'v1.4-rc.10')
        self.assertGreater(u.version('v1.4'), u.version('v1.4-rc.10'))
        self.assertGreater(u.version('v1.4.1-alpha'), u.version('v1.4'))
        with self.assertRaises(ValueError):
            feed_api.latest(['engine-catalog', 'launcher-v2.1.0'])

    def test_unavailable(self):
        with patch.object(feed_api.urllib.request, 'urlopen', side_effect=HTTPError('x', 403, 'blocked', {}, None)):
            self.assertEqual(u.inspect('vodka')['status'], 'unknown')
        with patch.object(feed_api.urllib.request, 'urlopen', side_effect=TimeoutError) as request, patch.object(feed_api.time, 'sleep'):
            self.assertEqual(u.inspect('vodka')['status'], 'offline')
            self.assertEqual(request.call_count, 3)

    def test_releases(self):
        rows = [dict(tag_name="v3.0", draft=True), dict(tag_name="v1.7-rc.3"), dict(tag_name="v1.6")]
        with patch.object(feed_api, 'get', return_value=json.dumps(rows).encode()):
            self.assertEqual(feed_api.release(u.LOCK['vodka'][0])[0], 'v1.7-rc.3')

    def test_auth_scoped_to_github(self):
        import os
        with patch.dict(os.environ, {'DAYLINE_GITHUB_TOKEN': 'test'}):
            for url, authorized in [('https://api.github.com/repos/abc/project', True),
                                    ('https://git.larpcity.xyz/api/v1/repos/test', False)]:
                with patch.object(feed_api.urllib.request, 'urlopen', side_effect=TimeoutError) as req, patch.object(feed_api.time, 'sleep'):
                    with self.assertRaises(feed_api.Offline):
                        feed_api.get(url)
                    request = req.call_args.args[0]
                    self.assertEqual('Authorization' in request.unredirected_hdrs, authorized)
                    self.assertNotIn('Authorization', request.headers)

    def test_larp_full_set(self):
        _, tag, locked = u.LOCK['larp']
        items = [{'name': name} for name in locked] + [{'name': 'larp-windows-UPDATE.zip'}]
        row = dict(tag_name=tag, assets=items, target_commitish=u.cores.PINS['larp'][1])
        sums = '\n'.join(f'{v}  {k}' for k, v in locked.items()).encode()
        with patch.object(u, 'release', return_value=(tag, row)), patch.object(u, 'get', return_value=sums):
            result = u.inspect('larp')
        self.assertEqual(result['status'], 'current', result)
        self.assertEqual([a['variant'] for a in result['assets']], ['nvidia', 'amd', 'arc'])
        items.pop(0)
        with patch.object(u, 'release', return_value=(tag, row)), patch.object(u, 'get', return_value=sums):
            self.assertEqual(u.inspect('larp')['status'], 'unknown')

    def test_bogdy_catalog(self):
        _, tag, locked = u.LOCK['bogdy']
        name, = locked
        parts = [dict(name=f'{name}.{n:03d}', sha256=str(n)*64) for n in range(1, 5)]
        releases = [{'tag_name': 'launcher-v9.0'}, {'tag_name': 'engine-catalog'},
                    {'tag_name': tag, 'assets': parts}]
        raw = json.dumps({'engines': [dict(tag=tag, zip_name=name, zip_sha256=locked[name], parts=parts)]}).encode()
        def check(digest, exe=u.plugins.BOGDY_EXE_SHA256):
            data = [raw, digest.encode(),
                    json.dumps(dict(commit=u.plugins.BOGDY_COMMIT, sha256=exe)).encode()]
            with patch.object(u, 'release', return_value=(tag, releases[-1])), patch.object(u, 'get', side_effect=data):
                return u.inspect('bogdy')
        digest = hashlib.sha256(raw).hexdigest()
        result = check(digest)
        self.assertEqual(result['status'], 'current', result)
        self.assertEqual(len(result['assets'][0]['parts']), 4)
        self.assertEqual(check('e'*64)['status'], 'unknown')
        self.assertEqual(check(digest, 'e'*64)['status'], 'unknown')
        parts.pop()
        self.assertEqual(check(digest)['status'], 'unknown')

    def test_github_releases(self):
        for key in ['vodka', 'vicehook', 'kerosene', 'kovak']:
            source, tag, locked = u.LOCK[key]
            row = {'assets': [dict(name=n, digest='sha256:' + v) for n, v in locked.items()]}
            commit = u.cores.PINS.get(key, ('', 'c'*40))[1]
            with patch.object(u, 'release', return_value=(tag, row)), patch.object(
                    u, 'get', return_value=json.dumps({'sha': commit}).encode()):
                result = u.inspect(key)
                self.assertEqual(result['status'], 'current', result)
                self.assertEqual({a['name'] for a in result['assets']}, set(locked))
                row['assets'][0]['digest'] = 'sha256:' + 'e'*64
                self.assertEqual(u.inspect(key)['status'], 'unknown')
            if key in ('vodka', 'kovak'):
                row['assets'] = [dict(name=n, digest='sha256:' + v) for n, v in locked.items()]
                with patch.object(u, 'release', return_value=(tag, row)), patch.object(
                        u, 'get', return_value=json.dumps({'sha': 'a'*40}).encode()):
                    self.assertEqual(u.inspect(key)['status'], 'unknown')

    def test_cli(self):
        for status, code in [('current', 0), ('update', 1), ('offline', 2), ('unknown', 2)]:
            out = io.StringIO()
            with patch.object(u, 'inspect', return_value={'status': status}), contextlib.redirect_stdout(out):
                self.assertEqual(u.main(['--json', '--check']), code)
            self.assertEqual(json.loads(out.getvalue())['components']['bogdy']['status'], status)


if __name__ == '__main__':
    unittest.main()
