"""Exercise offline writer deadlines and nonfatal warnings without a D3D device."""
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

from adapters import drain


class DrainTests(unittest.TestCase):
    def test_replay_writes_and_dropped_entries(self):
        for name in ('larp', 'vodka', 'kovak'):
            with self.subTest(name=name), tempfile.TemporaryDirectory() as tmp:
                path = Path(tmp) / ('engine/renderer/src' if name == 'kovak' else 'crates/larp-gpu/src')
                src = path / 'pipeline'
                src.mkdir(parents=True)
                make = src / 'make.rs'
                blobs = src / 'blobs.rs'
                make.write_text('''static DAYLINE_OFFLINE: AtomicBool = AtomicBool::new(false);
    super::save_pipeline_cache();
    println!("DAYLINE_DRAINED");
''')
                common = '''Some(Err(e)) => tracing::warn!(error = %e, "pipeline creations: the list for the next start is not saved"),
Some(Err(e)) => tracing::warn!(error = %e, "pipeline warm manifest: not saved"),
'''
                if name == 'larp':
                    writer = '''began.elapsed() < Duration::from_secs(2)
            keep_in(store, queue, cap, name, blob, replace);
            forget(pending, name, blob);
            if let Err(payload) = written {
'''
                else:
                    writer = '''pub(crate) fn end() {
    flush(Duration::from_secs(2));
}
fn flush(limit: Duration) {
    done.wait_timeout_while(held, limit, |_| {
''' if name == 'vodka' else '''done.wait_timeout_while(held, Duration::from_secs(2), |_| {
'''
                    writer += '''    if !sent {
        forget(name, &blob);
'''
                blobs.write_text(common + writer)
                for _ in range(2):
                    drain.apply(name, Path(tmp))
                code = make.read_text()
                self.assertEqual(code.count('DAYLINE_CACHE_WARN'), 1)
                self.assertLess(code.index('save_pipeline_cache()'), code.index('DAYLINE_CACHE_WARN'))
                self.assertLess(code.index('DAYLINE_CACHE_WARN'), code.index('DAYLINE_DRAINED'))
                body = blobs.read_text()
                self.assertEqual(body.count('dayline_writer_limit()'), 2)
                self.assertEqual(body.count('DAYLINE_SAVE_FAILED.store'), 4 if name == 'larp' else 3)
                self.assertIn('skipped_full()' if name == 'larp' else 'COUNTS.no_room', body)
                if shutil.which('rustc'):
                    self.check_report(path, body[body.index('static DAYLINE_SAVE_FAILED:'):])

    def check_report(self, path, helpers):
        # Explicit state transitions avoid timing assertions and GPU dependencies.
        source = '''use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::Duration;
mod make {
    use super::*;
    pub(super) static DAYLINE_OFFLINE: AtomicBool = AtomicBool::new(false);
}
mod blobs {
    use super::*;
    #[derive(Default)]
    struct Counts { queue: AtomicU64, write_failed: AtomicU64, blob_failed: AtomicU64, no_room: AtomicU64 }
    static COUNTS: std::sync::LazyLock<Counts> = std::sync::LazyLock::new(Counts::default);
    static DISK: AtomicBool = AtomicBool::new(true);
    fn entries_dir() -> Option<()> { DISK.load(Relaxed).then_some(()) }
    fn skipped_full() -> u64 { COUNTS.no_room.load(Relaxed) }
''' + helpers + '''
    pub fn check() {
        assert_eq!(dayline_writer_limit().as_secs(), 2);
        make::DAYLINE_OFFLINE.store(true, Relaxed);
        assert_eq!(dayline_writer_limit().as_secs(), 120);
        for field in [&COUNTS.queue, &COUNTS.write_failed, &COUNTS.blob_failed, &COUNTS.no_room] {
            assert!(!dayline_cache_incomplete());
            field.store(1, Relaxed);
            assert!(dayline_cache_incomplete());
            field.store(0, Relaxed);
        }
        DISK.store(false, Relaxed);
        assert!(dayline_cache_incomplete());
        DISK.store(true, Relaxed);
        assert!(!dayline_cache_incomplete());
        DAYLINE_SAVE_FAILED.store(true, Relaxed);
        assert!(dayline_cache_incomplete());
    }
}
fn main() { blobs::check(); println!("complete"); }
'''
        exe = path / 'check'
        subprocess.run(['rustc', '--edition', '2021', '-Adead_code', '-o', exe, '-'],
                       input=source, text=True, check=True)
        self.assertEqual(subprocess.check_output([exe], text=True).strip(), 'complete')
