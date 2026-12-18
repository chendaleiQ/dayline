from pathlib import Path
import shutil
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'scripts'))
sys.path.insert(0, str(ROOT / 'deploy'))
import version
import sign


class ReleaseTests(unittest.TestCase):
    def test_all_visible_versions_advance_together(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / 'src-tauri').mkdir()
            for name in ('package.json', 'README.md', 'src-tauri/Cargo.lock',
                         'src-tauri/Cargo.toml', 'src-tauri/tauri.conf.json'):
                shutil.copyfile(ROOT / name, root / name)
            current = version.current(root)
            new = version.current(root, True)
            self.assertNotEqual(current, new)
            self.assertEqual(version.current(root), new)
            self.assertIn(f'/{new}/Dayline-Source.zip', (root / 'README.md').read_text())
            prior = (root / 'package.json').read_bytes()
            (root / 'src-tauri/Cargo.lock').write_text('invalid')
            with self.assertRaises(ValueError):
                version.current(root, True)
            self.assertEqual((root / 'package.json').read_bytes(), prior)

    def test_public_inventory(self):
        with tempfile.TemporaryDirectory() as temp:
            release = Path(temp) / 'v0.1.1'
            release.mkdir()
            for name in sign.FILES:
                (release / name).write_text(name)
            (release / sign.SUMS).write_bytes(sign.checksums(release))
            row = sign.entry(release)
            self.assertEqual(row['tag'], release.name)
            extra = release / 'Dayline-NVIDIA-Local.zip'
            extra.write_text('private')
            with self.assertRaises(ValueError):
                sign.entry(release)
            extra.unlink()
            (release / 'Dayline-Win64.zip').write_bytes(b'corrupt')
            with self.assertRaises(ValueError):
                sign.entry(release)
            with self.assertRaises(ValueError):
                sign.sign(dict(row, tag='v0.1.0'), [row], None)
            with self.assertRaises(ValueError):
                sign.sign(dict(row, size=1), [row], None)
