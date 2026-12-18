"""Offline candidate checks. All writes and git apply operations use disposable copies."""
from hashlib import sha256
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'scripts'))
import sync_sources as sync


def digest(text):
    return sha256(text.encode()).hexdigest()


def fixture(root):
    fetch = (root / sync.FETCH).read_text()
    cores = (root / sync.CORES).read_text()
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
        elif key == 'bogdy':
            name = f'victory-bogdy-{tag}-windows-x64-x86-64-v3.zip'
            item['assets'] = [dict(asset(name), url=None, parts=[asset(f'{name}.{i:03d}') for i in range(1, 5)])]
            item.update(commit='55aa55aa', exe_sha256=digest('bogdy exe'))
        elif key == 'kerosene':
            item['assets'] = [asset(f'Kerosene-90.3.1-{s}.zip') for s in ('larp', 'victory-darner')]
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

    def run_cli(self, expected):
        (self.root / 'report.json').write_text(json.dumps(self.report))
        process = subprocess.run([sys.executable, '-B', 'scripts/sync_sources.py', '--report', 'report.json',
                                  '--output', 'build/update.patch'], cwd=self.root, capture_output=True, text=True)
        self.assertEqual(process.returncode, expected, process.stderr)
        return (self.root / 'build/update.patch').read_text()

    def test_proposals_apply_together_without_writing_real_pins(self):
        before = {name: (self.root / name).read_bytes() for name in sync.INPUTS}
        patch = self.run_cli(0)
        self.assertEqual(before, {name: (self.root / name).read_bytes() for name in sync.INPUTS})
        subprocess.run(['git', 'apply', 'build/update.patch'], cwd=self.root, check=True)
        for key in ('vodka', 'kovak', 'larp'):
            self.assertIn(self.items[key]['commit'], (self.root / sync.CORES).read_text())
        for item in self.items.values():
            for asset in item['assets']:
                self.assertIn(asset['sha256'], patch)
        for name in (sync.PLUGINS, 'scripts/catalog_bogdy.py', 'src-tauri/src/tests.rs'):
            self.assertIn(digest('bogdy exe'), (self.root / name).read_text())
        self.assertIn('garage-80.0.1.zip', (self.root / sync.PLUGINS).read_text())
        versions = {e['id']: e['version'] for e in json.loads((self.root / sync.ENGINES).read_text())}
        self.assertEqual(versions['vodka'], '90.3.1')
        self.assertIn('| VODKA | 90.3.1 |', (self.root / 'README.md').read_text())

    def test_new_source_cannot_downgrade_the_engine(self):
        self.items['vodka']['tag'] = 'v0.0.0'
        patch, blocked = sync.generate(self.root, self.report, {})
        self.assertEqual(set(blocked), {'vodka'})
        self.assertNotIn(self.items['vodka']['commit'], patch)

    def test_incomplete_sets_and_unverified_data_are_atomic(self):
        self.items['larp']['assets'].pop()
        self.items['kerosene']['assets'][1]['sha256'] = None
        self.items['vicehook']['assets'][1]['url'] = 'https://example.org/garage.zip'
        self.items['bogdy']['assets'][0]['parts'].pop()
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
        self.items['kerosene']['assets'] *= 2
        self.items['vicehook']['tag'] = "v90.3.1'\nprint('untrusted')"
        self.items['bogdy']['exe_sha256'] = None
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
