from pathlib import Path
import shutil
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'scripts'))
sys.path.insert(0, str(ROOT / 'deploy'))
import dependencies
import package
import version
import sign


class ReleaseTests(unittest.TestCase):
    def test_distribution_includes_only_supported_components(self):
        self.assertEqual(set(package.CORES), {'vodka', 'larp', 'kovak', 'darner'})
        self.assertEqual(package.COMPONENTS['plugins'], {'kerosene', 'vicemenu', 'garage', 'chaos'})
        for path in package.PLUGINS:
            package.safe_name('plugins/' + path, False)
        for name in ('cores/retired/runtime.dll', 'plugins/retired/addon.asi',
                     'plugins/kerosene/other/ViceHook.dll', 'licenses/kerosene/other/LICENSE'):
            with self.assertRaises(ValueError):
                package.safe_name(name, False)
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / 'licenses').mkdir()
            (root / 'licenses/components.json').write_text('{"retired.zip":"stale"}')
            with self.assertRaisesRegex(ValueError, 'Stale plugin manifest'):
                package.inventory(root)

    def test_runtime_sources_for_three_cores(self):
        files = {path: source for source, _, path in dependencies.contents(Path('payload'), None)}
        self.assertEqual({path.parts[2] for path in files}, set(package.CORES) | {"common"})
        for name, pkg in (("fsr/amd_fidelityfx_loader_dx12.dll", dependencies.LARP),
                          ("xess/libxess.dll", dependencies.XESS)):
            self.assertEqual([path for path in files if path.as_posix().endswith(name)],
                             [Path("payload/cores/common") / name])
            self.assertEqual(files[Path("payload/cores/common") / name], pkg)
        for core, exe in package.CORES.items():
            folder = (Path('payload/cores') / core / exe).parent
            for dll in ('msvcp140.dll', 'vcruntime140.dll', 'vcruntime140_1.dll'):
                self.assertEqual(files[folder / dll], dependencies.LARP)
            if core == 'darner':
                self.assertNotIn(folder / 'SDL3.dll', files)
            elif core == 'larp':
                self.assertEqual(files[folder / 'sdl/SDL3.dll'], dependencies.LARP)
            else:
                self.assertEqual(files[folder / 'SDL3.dll'], dependencies.SDL)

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

    def test_probe_retries_only_an_older_origin(self):
        import probe
        from unittest.mock import patch
        from urllib.error import HTTPError
        tag = 'v0.1.2'
        release = {'tag': tag, 'size': 123}
        with patch.object(probe, 'assets', return_value=release):
            with patch.object(probe, 'read_index', return_value=[release]):
                self.assertEqual(probe.probe(tag), 'current')
            with patch.object(probe, 'read_index', return_value=[dict(release, tag='v0.1.1')]):
                self.assertEqual(probe.probe(tag), 'sync')
            for other in (dict(release, size=321), dict(release, tag='v0.1.3')):
                with patch.object(probe, 'read_index', return_value=[other]):
                    with self.assertRaises(ValueError):
                        probe.probe(tag)
            with patch.object(probe, 'read_index', side_effect=HTTPError('url', 404, 'missing', {}, None)):
                self.assertEqual(probe.probe('v0.1.1'), 'first')
                with self.assertRaises(HTTPError):
                    probe.probe(tag)
