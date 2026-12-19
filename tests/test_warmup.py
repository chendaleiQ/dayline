"""Cache identity and read-only cross-core history, without a GPU or game."""
from pathlib import Path
import os
import shutil
import subprocess
import tempfile
import unittest

from adapters import warmup


class WarmupTests(unittest.TestCase):
    def test_only_readers_can_borrow_the_raw_history(self):
        for name in ('vodka', 'larp', 'kovak'):
            with self.subTest(name=name), tempfile.TemporaryDirectory() as work:
                root = Path(work)
                gpu = 'engine/renderer' if name == 'kovak' else 'crates/larp-gpu'
                pipeline = root / gpu / 'src/pipeline'
                pipeline.mkdir(parents=True)
                created = pipeline / 'created.rs'
                make = pipeline / 'make.rs'
                manifest = pipeline / 'manifest.rs'
                manifest.write_text('env: blob_env(std::env::vars_os()),')
                created.write_text('''b"VICPSOS1" b"VICPSHD1" "created-pipelines.bin" "created-shaders.bin"
fn save() { let dir = super::blobs::dir()?; }
pub(crate) fn quads() -> HashSet<String> {
    super::blobs::dir().unwrap()
}
let Some(dir) = super::blobs::dir() else { return HashMap::new() };
let Some(dir) = super::blobs::dir() else { return Vec::new() };
''')
                make.write_text('''super::blobs::dir().map(|dir| super::created::read_listed(dir));
                super::created::seed(read);''')
                for _ in range(2):
                    warmup.apply(name, root)
                self.assertIn('fn save() { let dir = super::blobs::dir()?; }', created.read_text())
                self.assertEqual(created.read_text().count('make::dayline_history()'), 1 if name == 'larp' else 3)
                if name == 'larp':
                    self.assertIn('if DAYLINE_SEED.get().is_none()', make.read_text())
                    self.assertIn('dayline_history().map(', make.read_text())
                self.assertEqual(manifest.read_text().count('fn dayline_manifest_env()'), 1)
                created.write_text(created.read_text().replace('VICPSOS1', 'VICPSOS2'))
                with self.assertRaises(ValueError):
                    warmup.apply(name, root)

    @unittest.skipUnless(shutil.which('rustc'), 'Rust required for manifest projection')
    def test_manifest_uses_live_profile_only_in_offline_command(self):
        template = Path(warmup.__file__).with_name('manifest.rs').read_text()
        with tempfile.TemporaryDirectory() as work:
            for prefix in ('LARP_', 'KOVAK_'):
                source = Path(work) / 'profile.rs'
                binary = Path(work) / 'profile'
                body = '''
mod make {
    pub static DAYLINE_OFFLINE: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);
}
mod manifest {
    use std::ffi::OsString;
    MANIFEST
    pub fn check(offline: bool) {
        let all: std::collections::HashMap<_, _> = dayline_manifest_env().collect();
        let get = |s: &str| all.get(std::ffi::OsStr::new(s)).and_then(|v| v.to_str());
        assert_eq!(get("CORE_CACHE_DIR"), Some("target"));
        assert_eq!(get("CORE_SHADER_REPLACE"), Some("shaders"));
        assert_eq!(get("CORE_MODS_DIR"), offline.then_some("用户/active"));
        assert_eq!(get("CORE_NO_MODS"), (!offline || get("UNIFIED_PSO_MODS") == Some("off")).then_some("1"));
        assert_eq!(get("CORE_TRAINER"), (offline && get("UNIFIED_PSO_MODS") == Some("kr")).then_some("1"));
    }
}
fn main() {
    manifest::check(false);
    make::DAYLINE_OFFLINE.store(true, std::sync::atomic::Ordering::Relaxed);
    manifest::check(true);
}
'''
                source.write_text(body.replace('    MANIFEST', template).replace('CORE_', prefix))
                subprocess.run(['rustc', '--edition=2024', source, '-o', binary], check=True)
                env = {k: v for k, v in os.environ.items() if not k.upper().startswith(prefix)}
                for mode in ('kr', 'on', 'off'):
                    subprocess.run([binary], check=True, env={**env, 'UNIFIED_PSO_MODS_DIR': '用户/active',
                        'UNIFIED_PSO_MODS': mode, prefix+'CACHE_DIR': 'target',
                        prefix+'SHADER_REPLACE': 'shaders', prefix+'NO_MODS': '1'})
