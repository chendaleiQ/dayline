"""Offline tests: helpers never contact a real endpoint."""
import contextlib
import io
import json
from pathlib import Path
import sys
import unittest
from unittest.mock import MagicMock, patch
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
        self.assertGreater(u.version('v2026.12.26.02'), u.version('v2026.12.26.01'))
        self.assertEqual(feed_api.latest(['v2026.12.25.01', 'v2026.12.26.01']), 'v2026.12.26.01')
        with self.assertRaises(ValueError):
            feed_api.latest(['engine-catalog', 'launcher-v2.1.0'])

    def test_unavailable(self):
        with patch.object(feed_api.urllib.request, 'urlopen', side_effect=HTTPError('x', 403, 'blocked', {}, None)):
            self.assertEqual(u.inspect('vodka')['status'], 'unknown')
        with patch.object(feed_api.urllib.request, 'urlopen', side_effect=TimeoutError) as request, patch.object(feed_api.time, 'sleep'):
            self.assertEqual(u.inspect('vodka')['status'], 'offline')
            self.assertEqual(request.call_count, 3)

    def test_retry_truncated_release_metadata(self):
        url = 'https://git.gtahub.st/api/v1/repos/github/git.vodka.build--skuza--vodka/releases'
        def reply(body, headers):
            response = MagicMock(url=url, headers=headers)
            response.__enter__.return_value = response
            response.read.return_value = body
            return response
        replies = [reply(b'[]', {'Content-Length': '120'}), reply(b'[{"tag":', {}), reply(b'[]', {})]
        with patch.object(feed_api.urllib.request, 'urlopen', side_effect=replies) as request, patch.object(feed_api.time, 'sleep'):
            self.assertEqual(feed_api.get(url), b'[]')
            self.assertEqual(request.call_count, 3)

    def test_releases(self):
        rows = [dict(tag_name="v3.0", draft=True), dict(tag_name="v1.7-rc.3"), dict(tag_name="v1.6")]
        with patch.object(feed_api, 'get', return_value=json.dumps(rows).encode()):
            self.assertEqual(feed_api.release(u.LOCK['vodka'][0])[0], 'v1.7-rc.3')

    def test_auth_scoped_to_github(self):
        import os
        with patch.dict(os.environ, {'DAYLINE_GITHUB_TOKEN': 'test'}):
            for url, authorized in [('https://api.github.com/repos/abc/project', True),
                                    ('https://git.gtahub.st/api/v1/repos/github/git.vodka.build--skuza--vodka', False),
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

    def test_larp_replacements_follow_manifest_and_heap_pairs(self):
        def shaders(key):
            return [p + h + key + '.pixel.dxil' for p in ('', 'fast/', 'intel/', 'nvidia-od/', 'rt-counts/')
                    for h in ('', 'heap-2097152/')]

        def check(names, entries):
            manifest = '\n'.join(['# larp-shader-replace-manifest-v1', *names]).encode()
            u.larpcity.check_shaders(manifest, {u.larpcity.SHADER_ROOT + n: b'dxil' for n in entries})

        group = shaders('f' * 16)
        extra = shaders('a' * 16)
        check(group, group)
        check(group + extra, extra + group)
        for names, files in [(group, group[:-1]), (group + group, group),
                             (group[:-1], group[:-1]), (group, group + extra),
                             (group[2:], group[2:]), ([], [])]:
            with self.assertRaises(ValueError):
                check(names, files)

    def test_watch_list_and_single_kerosene_variant(self):
        self.assertEqual(set(u.LOCK), {'vodka', 'larp', 'kovak', 'darner', 'kerosene', 'vicehook'})
        _, tag, locked = u.LOCK['kerosene']
        self.assertEqual(list(locked), [f'Kerosene-{tag[1:]}-larp.zip'])
        rows = [dict(name=n, digest='sha256:' + v) for n, v in locked.items()]
        rows.append(dict(name=f'Kerosene-{tag[1:]}-other.zip'))
        with patch.object(u, 'release', return_value=(tag, dict(assets=rows))):
            self.assertEqual(u.inspect('kerosene')['status'], 'current')
            rows.pop(0)
            self.assertEqual(u.inspect('kerosene')['status'], 'unknown')

    def test_vodka_forge_resolves_tag_and_checksums(self):
        source, pin, locked = u.LOCK['vodka']
        self.assertEqual(source, 'https://git.gtahub.st/github/git.vodka.build--skuza--vodka/releases')
        self.assertEqual(u.cores.PINS['vodka'][0], feed_api.REPOS['vodka'] + '.git')
        name = 'vodka-win64.zip'
        checksums = (locked[name] + '  ' + name + '\r\n').encode()
        commit = u.cores.PINS['vodka'][1]

        def inspect(tag=pin, sums=checksums, revision=commit, names=(name, 'SHA256SUMS.txt')):
            row = dict(assets=[dict(name=n) for n in names], target_commitish='main')
            paths = {f'{source}/download/{tag}/SHA256SUMS.txt': sums,
                     f'https://git.gtahub.st/api/v1/repos/github/git.vodka.build--skuza--vodka/tags/{tag}':
                         json.dumps({'commit': {'sha': revision}}).encode()}
            with patch.object(u, 'release', return_value=(tag, row)), patch.object(u, 'get', side_effect=paths.__getitem__):
                return u.inspect('vodka')

        self.assertEqual(inspect()['status'], 'current')
        new = inspect(tag='v90.1.0-rc.2', revision='b' * 40)
        self.assertEqual(new['status'], 'update')
        self.assertEqual(new['commit'], 'b' * 40)
        self.assertEqual(new['assets'][0]['url'], f'{source}/download/v90.1.0-rc.2/{name}')
        for args in (dict(sums=checksums * 2), dict(sums=b''), dict(revision='main'),
                     dict(sums=b'0' * 64 + b'  vodka-win64.zip\n'), dict(revision='a' * 40),
                     dict(names=(name,)), dict(names=('SHA256SUMS.txt',))):
            self.assertEqual(inspect(**args)['status'], 'unknown')

    def test_darner_forge_resolves_tag_and_body_checksum(self):
        source, pin, locked = u.LOCK['darner']
        self.assertEqual(source, 'https://git.gtahub.st/TrustNo1/Darner/releases')
        self.assertEqual(u.cores.PINS['darner'][0], feed_api.REPOS['darner'] + '.git')
        name = 'darner.exe'
        body = f'Notes\n\nsha256 of darner.exe: {locked[name]}\n'
        commit = u.cores.PINS['darner'][1]

        def inspect(tag=pin, text=body, revision=commit, names=(name,)):
            row = dict(assets=[dict(name=n) for n in names], target_commitish='main', body=text)
            api = f'https://git.gtahub.st/api/v1/repos/TrustNo1/Darner/tags/{tag}'
            with patch.object(u, 'release', return_value=(tag, row)), \
                    patch.object(u, 'get', return_value=json.dumps({'commit': {'sha': revision}}).encode()) as get_mock:
                res = u.inspect('darner')
                if get_mock.called:
                    self.assertEqual(get_mock.call_args.args[0], api)
                return res

        self.assertEqual(inspect()['status'], 'current')
        new = inspect(tag='v2026.12.27.01', text='sha256 of darner.exe: ' + 'b' * 64, revision='b' * 40)
        self.assertEqual(new['status'], 'update')
        self.assertEqual(new['commit'], 'b' * 40)
        self.assertEqual(new['assets'][0]['url'], f'{source}/download/v2026.12.27.01/{name}')
        for args in (dict(text=''), dict(text=body * 2), dict(revision='main'),
                     dict(text='sha256 of darner.exe: ' + '0' * 64), dict(revision='a' * 40),
                     dict(names=())):
            self.assertEqual(inspect(**args)['status'], 'unknown')

    def test_github_releases(self):
        for key in ['vicehook', 'kerosene', 'kovak']:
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
            if key == 'kovak':
                row['assets'] = [dict(name=n, digest='sha256:' + v) for n, v in locked.items()]
                with patch.object(u, 'release', return_value=(tag, row)), patch.object(
                        u, 'get', return_value=json.dumps({'sha': 'a'*40}).encode()):
                    self.assertEqual(u.inspect(key)['status'], 'unknown')

    def test_cli(self):
        for status, code in [('current', 0), ('update', 1), ('offline', 2), ('unknown', 2)]:
            out = io.StringIO()
            with patch.object(u, 'inspect', return_value={'status': status}), contextlib.redirect_stdout(out):
                self.assertEqual(u.main(['--json', '--check']), code)
            components = json.loads(out.getvalue())['components']
            self.assertEqual({k: v['status'] for k, v in components.items()}, dict.fromkeys(u.LOCK, status))


if __name__ == '__main__':
    unittest.main()
