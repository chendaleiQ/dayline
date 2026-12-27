"""Offline candidate checks. All writes and git apply operations use disposable copies."""
from hashlib import sha256
import io
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
import zipfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'scripts'))
import sync_sources as sync
import upstream


def digest(text):
    return sha256(text.encode()).hexdigest()


def garage_zip(files, compression=zipfile.ZIP_STORED):
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, 'w', compression=compression) as archive:
        for name, data in files:
            archive.writestr(name, data)
    return buf.getvalue()


def fixture(root):
    fetch = (root / sync.FETCH).read_text()
    items = {}
    for key, url in sync.SOURCES.items():
        item = items[key] = dict(status='update', source_url=url, tag='v90.3.1',
                                 commit=digest(key)[:40], assets=[], error=None)
        tag = item['tag']
        prefix = url + '/download/'
        if key == 'larp':
            item['pinned'] = 'v' + re.search(r"VERSION = '([^']+)'", (root / sync.LARP).read_text())[1]
        else:
            item['pinned'] = re.search(re.escape(prefix) + '(v[^/]+)/', fetch)[1]

        def asset(name):
            return dict(name=name, url=prefix + tag + '/' + name, sha256=digest(name))

        if key == 'larp':
            for variant, name in sync.larp_names(tag[1:]).items():
                item['assets'].append(dict(asset(name), variant=variant))
        elif key == 'darner':
            item['tag'] = 'v2099.01.02.03'
            tag = item['tag']
            item['assets'] = [asset('darner.exe')]
        elif key == 'kerosene':
            item['assets'] = [asset('Kerosene-90.3.1-larp.zip')]
        elif key == 'vicehook':
            item['assets'] = [asset('ViceHook-90.3.1-windows-x64.zip'), asset('garage-80.0.1.zip')]
        else:
            item['assets'] = [asset('kovak-win64.zip' if key == 'kovak' else 'vodka-win64.zip')]
    return {'schema': 1, 'components': items}


class TestSync(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        for name in (*sync.INPUTS, 'scripts/sync_sources.py', 'scripts/release_feed.py'):
            (self.root / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / name, self.root / name)
        self.report = fixture(self.root)
        self.items = self.report['components']

    def run_cli(self, expected, *args):
        (self.root / 'report.json').write_text(json.dumps(self.report))
        process = subprocess.run([sys.executable, '-B', 'scripts/sync_sources.py', '--report', 'report.json',
                                  '--output', 'build/update.patch', *args], cwd=self.root, capture_output=True, text=True)
        self.assertEqual(process.returncode, expected, process.stderr)
        return (self.root / 'build/update.patch').read_text()

    def test_proposals_apply_together_without_writing_real_pins(self):
        before = {name: (self.root / name).read_bytes() for name in sync.INPUTS}
        patch = self.run_cli(0)
        self.assertEqual(before, {name: (self.root / name).read_bytes() for name in sync.INPUTS})
        subprocess.run(['git', 'apply', 'build/update.patch'], cwd=self.root, check=True)
        for key in ('vodka', 'kovak', 'larp', 'darner'):
            self.assertIn(self.items[key]['commit'], (self.root / sync.CORES).read_text())
        for item in self.items.values():
            for asset in item['assets']:
                self.assertIn(asset['sha256'], patch)
        self.assertEqual((self.root / sync.PLUGINS).read_text().count('Kerosene-90.3.1-larp.zip'), 2)
        self.assertIn('garage-80.0.1.zip', (self.root / sync.PLUGINS).read_text())
        versions = {e['id']: e['version'] for e in json.loads((self.root / sync.ENGINES).read_text())}
        self.assertEqual(versions['vodka'], '90.3.1')
        self.assertEqual(versions['darner'], '2099.01.02.03')
        self.assertIn('| VODKA | 90.3.1 |', (self.root / 'README.md').read_text())
        self.assertIn('| Darner | 2099.01.02.03 |', (self.root / 'README.md').read_text())

    def repack(self, updated=None, original=None):
        item = self.items['vicehook']
        plugins = self.root / sync.PLUGINS
        name, locked = re.search(r"'(garage-[0-9.]+\.zip)': '([a-f0-9]{64})'", plugins.read_text()).groups()
        contents = original or [('scripts/garage/main.lua', b'function init() end'), ('scripts/garage/LICENSE', b'license')]
        old = garage_zip(contents)
        new = garage_zip(updated or reversed(contents), zipfile.ZIP_DEFLATED)
        pin, candidate = (sha256(data).hexdigest() for data in (old, new))
        plugins.write_text(plugins.read_text().replace(locked, pin))
        base = item['source_url'] + '/download/'
        item['assets'][1] = dict(name=name, url=base + item['tag'] + '/' + name, sha256=candidate)
        self.archives = self.root / 'evidence'
        self.old, self.new = [self.archives / (digest + '.zip') for digest in (pin, candidate)]
        return item, {name: pin}, old, new

    def test_garage_repack_download_and_offline_patch(self):
        item, locked, old, new = self.repack()
        self.assertNotIn('ViceHook-90.3.1-', self.run_cli(2))
        source = item['source_url']
        with patch.dict(upstream.LOCK, vicehook=(source, item['pinned'], locked)), \
                patch.object(upstream.urllib.request, 'build_opener') as opener:
            download = opener.return_value.open
            download.side_effect = [io.BytesIO(old), io.BytesIO(new)]
            upstream.garage_archives(item, self.archives)
            self.assertEqual([c.args[0] for c in download.call_args_list],
                             [f"{source}/download/{tag}/{item['assets'][1]['name']}"
                              for tag in (item['pinned'], item['tag'])])
        args = ('--garage-archives', self.archives)
        result = self.run_cli(0, *args)
        self.assertIn('ViceHook-90.3.1-', result)
        self.assertIn(self.new.stem, result)
        subprocess.run(['git', 'apply', '--check', 'build/update.patch'], cwd=self.root, check=True)
        for path, data in ((self.old, old), (self.new, new)):
            path.write_bytes(data + b'tampered')
            self.assertNotIn('ViceHook-90.3.1-', self.run_cli(2, *args))
            path.write_bytes(data)
        item['assets'][1]['sha256'] = None
        pins = {'vicehook': {'tag': item['tag'], 'sha256': {next(iter(locked)): self.new.stem}}}
        self.assertIn('vicehook', sync.generate(self.root, self.report, pins, self.archives)[1])

    def test_garage_allows_only_known_text_document_edits(self):
        runtime = [('scripts/garage/main.lua', b'function init() end'),
                   ('scripts/garage/manifest.ini', b'version=1'), ('scripts/garage/LICENSE', b'license')]
        docs = [('scripts/garage/README.md', b'install'), ('scripts/garage/CHANGELOG.md', b'history')]
        revised = [(name, body + b' 1.2.0') for name, body in docs]
        for allowed, updates in [
            (True, runtime + revised),
            (False, runtime + revised[:1]),
            (False, runtime + revised + [('scripts/garage/other.md', b'new')]),
            (False, runtime + [(docs[0][0], b'\0binary'), revised[1]]),
            (False, runtime + [(docs[0][0], b'\xff'), revised[1]]),
            *[(False, [(n, b'changed' if n == name else b) for n, b in runtime] + revised)
              for name, _ in runtime],
        ]:
            with self.subTest(updates=updates):
                item, _, old, new = self.repack(updates, runtime + docs)
                self.archives.mkdir(exist_ok=True)
                self.old.write_bytes(old)
                self.new.write_bytes(new)
                result, blocked = sync.generate(self.root, self.report, {}, self.archives)
                self.assertEqual('vicehook' not in blocked, allowed)
                self.assertEqual(item['assets'][0]['sha256'] in result, allowed)

    def test_garage_files_must_match_even_with_valid_digests(self):
        for change in [('scripts/garage/LICENSE', b'different'), ('scripts/garage/other', b'license')]:
            item, _, old, new = self.repack([('scripts/garage/main.lua', b'function init() end'), change])
            self.archives.mkdir(exist_ok=True)
            self.old.write_bytes(old)
            self.new.write_bytes(new)
            result, blocked = sync.generate(self.root, self.report, {}, self.archives)
            self.assertEqual(set(blocked), {'vicehook'})
            self.assertNotIn(item['assets'][0]['sha256'], result)

    def test_garage_rejects_unsafe_ambiguous_or_oversized_archives(self):
        main = ('scripts/garage/main.lua', b'body')
        link = zipfile.ZipInfo('scripts/garage/link')
        link.external_attr = 0o120777 << 16
        unsafe = ['../outside', '/absolute', 'scripts/garage/../escape', 'scripts/garage/main.lua:stream',
                  'scripts/garage/MAIN.LUA', 'scripts/garage/CON.txt', 'scripts/garage/file.',
                  'scripts/garage/a\\b', link]
        samples = [garage_zip([main, (name, b'x')]) for name in unsafe]
        samples.extend([
            garage_zip([main, ('scripts/garage/big', b'x' * sync.GARAGE_PAYLOAD_LIMIT)], zipfile.ZIP_DEFLATED),
            garage_zip([main, ('scripts/garage/big', b'x' * sync.GARAGE_ZIP_LIMIT)]),
            garage_zip([main] + [(f'scripts/garage/{i}', b'x') for i in range(128)]),
            garage_zip([main]).replace(b'body', b'corrupt', 1),
            b'not a zip',
        ])
        for data in samples:
            digest = sha256(data).hexdigest()
            (self.root / (digest + '.zip')).write_bytes(data)
            with self.subTest(digest=digest), self.assertRaises(ValueError):
                sync.garage_contents(self.root, digest)

    def test_garage_staging_rejects_other_origins_and_invalid_downloads(self):
        item, locked, old, new = self.repack()
        with patch.dict(upstream.LOCK, vicehook=(item['source_url'], item['pinned'], locked)), \
                patch.object(upstream.urllib.request, 'build_opener') as opener:
            candidate = item['assets'][1]
            original_url = candidate['url']
            candidate['url'] = 'https://example.org/' + candidate['name']
            with self.assertRaises(ValueError):
                upstream.garage_archives(item, self.archives)
            candidate['url'] = original_url
            upstream.garage_archives(dict(item, assets=[dict(candidate, sha256=self.old.stem)]), self.archives)
            opener.assert_not_called()
            for i, pair in enumerate([(new, new), (old, old), (old, b'x' * (sync.GARAGE_ZIP_LIMIT + 1))]):
                opener.return_value.open.side_effect = [io.BytesIO(data) for data in pair]
                with self.assertRaises(ValueError):
                    upstream.garage_archives(item, self.archives / str(i))
        for url in ('http://github.com/release', 'https://github.com.example.org/fake'):
            with self.assertRaises(ValueError):
                upstream.ReleaseRedirect().redirect_request(None, None, 302, '', {}, url)

    def test_new_source_cannot_downgrade_the_engine(self):
        self.items['vodka']['tag'] = 'v0.0.0'
        patch, blocked = sync.generate(self.root, self.report, {})
        self.assertEqual(set(blocked), {'vodka'})
        self.assertNotIn(self.items['vodka']['commit'], patch)

    def test_incomplete_sets_and_unverified_data_are_atomic(self):
        self.items['larp']['assets'].pop()
        self.items['kerosene']['assets'][0]['sha256'] = None
        self.items['vicehook']['assets'][1]['url'] = 'https://example.org/garage.zip'
        self.items['vodka']['commit'] = 'bad\ncode'
        patch = self.run_cli(2)
        self.assertIn('kovak', patch)
        self.assertNotIn('+++ b/scripts/plugins.py', patch)
        self.assertNotIn('+++ b/scripts/larpcity.py', patch)
        self.assertNotIn('+++ b/scripts/fonts.py', patch)
        self.assertNotIn('+    \'vodka\':', patch)

    def test_trusted_hash_only_fills_missing_value_for_same_tag(self):
        item = self.items['kovak']
        asset = item['assets'][0]
        asset['sha256'] = None
        pins = {'kovak': {'tag': item['tag'], 'sha256': {asset['name']: digest('verified')}}}
        self.assertIn('kovak', sync.generate(self.root, self.report, {})[1])
        patch, blocked = sync.generate(self.root, self.report, pins)
        self.assertFalse(blocked)
        self.assertIn(digest('verified'), patch)
        asset['sha256'] = digest('conflict')
        self.assertIn('kovak', sync.generate(self.root, self.report, pins)[1])
        asset['sha256'] = None
        pins['kovak']['tag'] = 'v0.1.0'
        self.assertIn('kovak', sync.generate(self.root, self.report, pins)[1])

    def test_current_offline_and_missing_components(self):
        for item in self.items.values():
            item['status'] = 'current'
        self.assertFalse(self.run_cli(0))
        self.items['vodka']['status'] = 'offline'
        self.items.pop('larp')
        self.assertFalse(self.run_cli(2))

    def test_local_format_drift_blocks_only_affected_component(self):
        path = self.root / sync.PLUGINS
        path.write_text(path.read_text().replace('Kerosene-', 'Renamed-'))
        _, blocked = sync.generate(self.root, self.report, {})
        self.assertEqual(list(blocked), ['kerosene'])

    def test_stale_or_ambiguous_sources_are_rejected(self):
        self.items['vodka']['pinned'] = digest('stale')[:40]
        self.items['kovak']['source_url'] += '.invalid'
        self.items['larp']['assets'][0]['variant'] = 'arc'
        self.items['darner']['assets'][0]['sha256'] = 'invalid'
        self.items['kerosene']['assets'] *= 2
        self.items['vicehook']['tag'] = "v90.3.1'\nprint('untrusted')"
        patch, blocked = sync.generate(self.root, self.report, {})
        self.assertFalse(patch)
        self.assertEqual(set(blocked), set(self.items))

    def test_invalid_json_and_wrong_schema_fail_closed(self):
        path = self.root / 'duplicate.json'
        path.write_text('{"schema": 1, "schema": 2}')
        with self.assertRaises(ValueError):
            sync.load(path)
        with self.assertRaises(ValueError):
            sync.generate(self.root, dict(self.report, schema=2), {})


if __name__ == '__main__':
    unittest.main()
