"""Expose LLVM-MinGW's x64 runtimes under the archive names rustc requests."""
from pathlib import Path
import os
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
CROSS = Path(os.getenv('LLVM_MINGW', ROOT.parent / 'vodka-dual/dist/larpcity/cross')).resolve()
LINKER = CROSS / 'bin/x86_64-w64-mingw32-gcc'


def runtime_flag():
    # Rust's windows-gnu target names libgcc and libgcc_eh explicitly, even
    # when its linker driver is clang. Keep the toolchain itself read-only.
    builtins = subprocess.check_output([LINKER, '--print-libgcc-file-name'], text=True).strip()
    archives = {'libgcc.a': Path(builtins), 'libgcc_eh.a': CROSS / 'x86_64-w64-mingw32/lib/libunwind.a'}
    target = ROOT / 'build/mingw-runtime'
    target.mkdir(parents=True, exist_ok=True)
    for name, archive in archives.items():
        if not archive.is_absolute() or not archive.is_file() or not archive.stat().st_size:
            raise FileNotFoundError(f'Missing LLVM-MinGW runtime for {name}: {archive}')
        link = target / name
        if not link.is_symlink() or link.readlink() != archive:
            with tempfile.TemporaryDirectory(dir=target) as work:
                tmp = Path(work) / name
                tmp.symlink_to(archive)
                tmp.replace(link)
    return '-Lnative=' + str(target)


if __name__ == '__main__':
    flag = runtime_flag()
    if sys.argv[1:] == ['--check']:
        with tempfile.TemporaryDirectory(dir=ROOT / 'build') as tmp:
            subprocess.run(['rustc', '+1.98.1', '--target', 'x86_64-pc-windows-gnu',
                            '-C', f'linker={LINKER}', flag, '-o', Path(tmp) / 'probe.exe', '-'],
                           input=b'fn main() { println!("Dayline"); }', check=True)
        print('Verified Rust Windows x64 linking with LLVM-MinGW')
    else:
        print(flag)
