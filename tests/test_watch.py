import contextlib
import io
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'deploy'))
import watch


class WatchTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.file = self.root / 'last.json'
        self.items = {k: dict(tag='v1.0', digest='a') for k in watch.REPOS}
        self.enterContext(contextlib.redirect_stdout(io.StringIO()))
        self.enterContext(contextlib.redirect_stderr(io.StringIO()))

    def test_watch_only_active_components_and_variant(self):
        self.assertEqual(set(self.items), {'vodka', 'larp', 'kovak', 'darner', 'kerosene', 'vicehook'})
        self.file.write_text(json.dumps({'releases': {'retired': {'tag': 'v1.0'}}}))
        with patch.object(watch, 'inspect', side_effect=self.items.__getitem__), patch.object(
                watch, 'dispatch', return_value='abcdef'):
            self.assertEqual(watch.run(self.file, '2026-12-18'), 0)
        self.assertEqual(json.loads(self.file.read_text())['releases'], self.items)

        assets = [{'name': 'Kerosene-1.2.3-larp.zip', 'size': 1}]
        with patch.object(watch, 'release', return_value=('v1.2.3', {'assets': assets})):
            base = watch.inspect('kerosene')
            assets.append({'name': 'Kerosene-1.2.3-other.zip', 'size': 2})
            self.assertEqual(watch.inspect('kerosene'), base)
            assets[0]['size'] += 1
            self.assertNotEqual(watch.inspect('kerosene'), base)

    def test_once_per_change_and_daily(self):
        with patch.object(watch, 'inspect', side_effect=self.items.__getitem__), patch.object(
                watch, 'dispatch', return_value='abcdef') as send:
            for _ in range(2):
                self.assertEqual(watch.run(self.file, '2026-12-18'), 0)
            self.assertEqual(send.call_count, 1)
            self.items['larp']['digest'] = 'updated'
            watch.run(self.file, '2026-12-18')
            watch.run(self.file, '2026-12-19')
            self.assertEqual(send.call_count, 3)
            del self.items['larp']
            self.assertEqual(watch.run(self.file, '2026-12-19'), 1)
            self.assertEqual(send.call_count, 3)
            self.assertEqual(json.loads(self.file.read_text())['releases']['larp']['digest'], 'updated')

    def test_retry_partial_signal_once_when_unchanged_feed_recovers(self):
        with patch.object(watch, 'inspect', side_effect=self.items.__getitem__), patch.object(
                watch, 'dispatch', return_value='abcdef') as send:
            day = '2026-12-23'
            watch.run(self.file, day)
            missing = self.items.pop('vodka')
            self.items['larp']['tag'] = 'v1.4-rc.3'
            self.assertEqual(watch.run(self.file, day), 1)
            self.assertEqual(watch.run(self.file, day), 1)
            self.assertEqual(send.call_count, 2)
            self.items['vodka'] = missing
            self.assertEqual(watch.run(self.file, day), 0)
            self.assertEqual(watch.run(self.file, day), 0)
            self.assertEqual(send.call_count, 3)

    def test_failed_signal_does_not_advance_state(self):
        with patch.object(watch, 'inspect', side_effect=self.items.__getitem__), patch.object(
                watch, 'dispatch', side_effect=RuntimeError):
            with self.assertRaises(RuntimeError):
                watch.run(self.file, '2026-12-18')
            self.assertFalse(self.file.exists())

    def test_only_automation_branch_advances(self):
        def git(*args):
            return subprocess.check_output(['git', *args], cwd=self.root, text=True).strip()
        git('init', '-q', '-b', 'main')
        git('-c', 'user.name=Test', '-c', 'user.email=t@example.org', 'commit', '-qm', 'base', '--allow-empty')
        base = git('rev-parse', 'main')
        with patch.object(watch, 'REMOTE', self.root.as_uri()), patch.dict(
                watch.os.environ, {'CREDENTIALS_DIRECTORY': str(self.root)}):
            first = watch.dispatch()
            second = watch.dispatch()
        self.assertEqual(git('rev-parse', 'main'), base)
        self.assertEqual(git('rev-parse', watch.BRANCH), second)
        self.assertEqual(git('rev-parse', second + '^1'), first)
        self.assertEqual(git('rev-parse', second + '^{tree}'), git('rev-parse', 'main^{tree}'))
