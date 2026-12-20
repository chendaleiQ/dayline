"""Test the clean-runner layout without requiring a Windows compiler."""
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import mingw


class RuntimeTests(unittest.TestCase):
    def test_clean_and_reused_toolchain(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            cross = root / 'toolchain with spaces'
            builtins = cross / 'lib/clang/23/lib/windows/libclang_rt.builtins-x86_64.a'
            unwind = cross / 'x86_64-w64-mingw32/lib/libunwind.a'
            for path in (builtins, unwind):
                path.parent.mkdir(parents=True)
                path.write_bytes(b'archive')
            with patch.object(mingw, 'ROOT', root), patch.object(mingw, 'CROSS', cross), \
                    patch.object(mingw.subprocess, 'check_output', return_value=str(builtins) + '\n'):
                dest = root / 'build/mingw-runtime'
                self.assertEqual(mingw.runtime_flag(), '-Lnative=' + str(dest))
                self.assertTrue((dest / 'libgcc.a').samefile(builtins))
                self.assertTrue((dest / 'libgcc_eh.a').samefile(unwind))
                self.assertFalse((unwind.parent / 'libgcc_eh.a').exists())
                (dest / 'libgcc.a').unlink()
                (dest / 'libgcc.a').symlink_to(root / 'old-toolchain')
                mingw.runtime_flag()
                self.assertTrue((dest / 'libgcc.a').samefile(builtins))
                unwind.unlink()
                with self.assertRaisesRegex(FileNotFoundError, 'libgcc_eh.a'):
                    mingw.runtime_flag()
