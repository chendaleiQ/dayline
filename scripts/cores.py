"""Build compatibility engines from immutable source commits, with no upstream launcher."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import zipfile

import larpcity
import mingw
import fonts

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
sys.path.insert(0, str(ROOT / "adapters/menu"))
from adapters import banner, drain, hotkeys, prepare, prompts, replay, saves, warmup
from adapters.menu import inject
from adapters.renderer import apply as renderer

BUILD = ROOT / 'build'
OUTPUT = BUILD / 'payload' / 'cores'
DOWNLOADS = BUILD / 'downloads'
PINS = {
    'vodka': ('https://git.gtahub.st/github/git.vodka.build--skuza--vodka.git', '330ec3044bb28214297d22537148ecd81efd78fd'),
    'larp': (larpcity.REPO + '.git', '794fb7151d08cc192cee9cf484ca7f388ecf7731'),
    'kovak': ('https://github.com/Diegodevcpp/Kovak.git', '1a0ee995f6c6c422e924d8c2a3e40015ae6fa6c1'),
    'darner': ('https://git.gtahub.st/TrustNo1/Darner.git', '152ae6a23800b91e039241df7e32b7eddcfc1a79'),
}
ARCHIVES = {
    'vodka': '8661734d7297ecf32f295c882f81f193d0ed5b208aa2a840608133d46a92fb3c',
    'kovak': 'edab0eba82748708d43809d496384960b266c5275af329de1fa42c62f0a5c106',
    'darner': '6123c1d22903d987f9325cb4fb4a3a56f3a0195564e56394e9de61c49b67245c',
}
PREBUILT = {'darner'}
TARGET = 'x86_64-pc-windows-' + ('msvc' if os.name == 'nt' else 'gnu')


def source_repo(name):
    BUILD.mkdir(exist_ok=True)
    DOWNLOADS.mkdir(exist_ok=True)
    url, sha = PINS[name]
    default = {'vodka': BUILD / 'git-vodka', 'larp': ROOT.parent / 'vodka-dual/dist/larpcity/nvidia',
               'kovak': BUILD / 'kovak'}[name]
    source = Path(os.getenv(name.upper() + '_SOURCE', default))
    # A developer checkout may lag the candidate pin. Fetch into the build
    # cache only and never reset or fetch inside the developer's repositories.
    if not source.is_dir() or subprocess.run(
            ['git', '-C', str(source), 'cat-file', '-e', sha], stderr=subprocess.DEVNULL).returncode:
        source = BUILD / ('git-' + name)
        subprocess.run(['git', 'init', '-q', str(source)], check=True)
        if subprocess.run(['git', '-C', str(source), 'cat-file', '-e', sha], stderr=subprocess.DEVNULL).returncode:
            subprocess.run(['git', '-C', str(source), 'fetch', '--depth=1', '--no-tags', url, sha], check=True)
    return source


def checkout(name):
    source = source_repo(name)
    sha = PINS[name][1]
    tree = BUILD / (name + '-source')
    # Always start from the original files, never mutate the developer's checkout.
    with tempfile.TemporaryDirectory(dir=BUILD) as tmp:
        archive = Path(tmp) / 'source.zip'
        subprocess.run(['git', '-C', str(source), 'archive', '--format=zip', '-o', str(archive), sha], check=True)
        with zipfile.ZipFile(archive) as z:
            extracted = Path(tmp) / 'tree'
            z.extractall(extracted)
        if tree.exists():
            if tree.is_symlink() or (tree / '.git').exists():
                raise ValueError(f'Refusing to replace a checkout: {tree}')
            tree.rename(Path(tmp) / 'previous')
        extracted.rename(tree)
    return tree


def runtime(name):
    if name == 'larp':
        variants = [larpcity.runtime(larpcity.fetch(DOWNLOADS, n, sha), PINS[name][1])
                    for n, sha in larpcity.PACKAGES.values()]
        files = {k: v for k, v in variants[0].items() if k not in ('BUILD.txt', 'bin/larp.exe')}
        if not all(other[k] == v for other in variants[1:] for k, v in files.items()):
            raise ValueError('LarpCity sidecars no longer identical')
        return files
    archive = DOWNLOADS / (name + '-win64.zip')
    if larpcity.digest(archive) != ARCHIVES[name]:
        raise ValueError(f'Incorrect {name} runtime archive')
    with zipfile.ZipFile(archive) as z:
        return {f: z.read(f) for f in z.namelist() if not f.endswith('/') and
                (f.startswith(('shader-replace/', 'licenses/', 'D3D12/')) or f in ('LICENSE', 'CREDITS.md'))}


def patch(name, tree, files):
    if name == 'vodka':
        # Dayline owns the shared F9/F10 renderer and font assets. Apply it
        # only to this build's clean extraction of the official VODKA tag.
        subprocess.run(['git', 'apply', '--binary', '--directory=' + tree.relative_to(ROOT).as_posix(),
                        'adapters/renderer/vodka-ui.patch'], cwd=ROOT, check=True)
        assets = ROOT / 'adapters/renderer'
        ui = tree / 'crates/larp-gpu/src/overlay'
        with ui.with_suffix('.rs').open('a', encoding='utf-8') as output:
            output.write('\n' + (assets / 'panel.rs').read_text(encoding='utf-8'))
        for name_rs in ('dayline.rs', 'hud.rs', 'hud_rows.rs'):
            shutil.copyfile(assets / name_rs, ui / name_rs)
        fonts.extend(ui / 'chinese.bin')
    if name == 'larp':
        renderer.apply(tree)
        if not renderer.apply(tree, check=True):
            raise ValueError('Overlay installation failed')
        mods = tree / 'apps/larp/src/mods.rs'
        src = mods.read_text(encoding='utf-8')
        a = src.index('    if let Ok(exe) = std::env::current_exe()', src.index('pub fn load_mods()'))
        b = src.index('    let folders: Vec<Vec<PathBuf>>', a)
        mods.write_text(src[:a] + '''    if let Some(dir) = std::env::var_os("LARP_MODS_DIR") {
        dirs.push(PathBuf::from(dir));
    }
''' + src[b:], encoding='utf-8')
        # With an explicit Unified profile, removing or moving a bind must
        # also release implicit mouse buttons from the upstream defaults.
        mouse = tree / 'crates/larp-hle/src/modules/gameinput/mouse.rs'
        source = mouse.read_text(encoding='utf-8')
        source += """
fn unified_input() -> bool {
    static UNIFIED: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| std::env::var_os("UNIFIED_MENU_FILE").is_some());
    *UNIFIED
}
"""
        for old, new in [
            ('if mouse_claimed(vk) {', 'if unified_input() || mouse_claimed(vk) {'),
            ('then(vec![VK_RBUTTON], &[cfg.left_trigger_vk])', 'then(if unified_input() { vec![] } else { vec![VK_RBUTTON] }, &[cfg.left_trigger_vk])'),
            ('then(vec![VK_LBUTTON], &[cfg.right_trigger_vk])', 'then(if unified_input() { vec![] } else { vec![VK_LBUTTON] }, &[cfg.right_trigger_vk])'),
            ('else if !is_mouse_vk(vk) && !(flying', 'else if !unified_input() && !is_mouse_vk(vk) && !(flying'),
            ('if mb & MB_MIDDLE != 0 && !mouse_claimed(0x04)', 'if !unified_input() && mb & MB_MIDDLE != 0 && !mouse_claimed(0x04)'),
            ('if mb & MB_X1 != 0 && !mouse_claimed(0x05)', 'if !unified_input() && mb & MB_X1 != 0 && !mouse_claimed(0x05)'),
            ('if mb & MB_X2 != 0 && !mouse_claimed(0x06)', 'if !unified_input() && mb & MB_X2 != 0 && !mouse_claimed(0x06)'),
        ]:
            source = renderer.once(source, old, new)
        mouse.write_text(source, encoding='utf-8')
        shader = tree / 'crates/larp-shader/src/emit/mod.rs'
        text = renderer.once(shader.read_text(encoding='utf-8'),
                     'pub const WINDOWS_AMD_DEFAULTS: bool = false;',
                     'pub const WINDOWS_AMD_DEFAULTS: bool = option_env!("VODKA_BUILD_AMD").is_some();')
        shader.write_text(text, encoding='utf-8')
    # The release omits retired shader sources and all associated sidecars.
    if name != 'larp':
        retired = tree / ('engine/renderer' if name == 'kovak' else 'crates/larp-gpu') / 'src/retired_shaders.rs'
        shaders = tree / ('resources/shaders' if name == 'kovak' else 'shaders') / 'replace'
        for src in shaders.glob('*.hlsl'):
            if f'shader-replace/{src.stem}.dxil' not in files:
                if f'"{src.stem}"' not in retired.read_text():
                    raise ValueError(f'Unaccounted shader {src.name}')
                for companion in shaders.glob(src.stem + '.*'):
                    companion.unlink()
    prompts.apply(name, tree, source_repo('larp'), PINS['larp'][1])
    inject.inject(name, tree)
    inject.inject(name, tree, True)
    banner.apply(name, tree)
    prepare.apply(name, tree)
    replay.apply(name, tree)
    drain.apply(name, tree)
    warmup.apply(name, tree)
    saves.apply(name, tree)
    hotkeys.apply(name, tree)
    build = tree / ('runtime/build.rs' if name == 'kovak' else 'apps/larp/build.rs')
    src = build.read_text(encoding='utf-8')
    link = '''    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
        let file = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("agility.def");
        std::fs::write(&file, "EXPORTS\\nD3D12SDKVersion DATA\\nD3D12SDKPath DATA\\n").unwrap();
        println!("cargo:rustc-link-arg-bins={}", file.display());
        println!("cargo:rustc-link-arg-bins=-Wl,--delayload=d3d12.dll");
        println!("cargo:rustc-link-arg-bins=-Wl,--delayload=winmm.dll");
        println!("cargo:rustc-link-arg-bins=-ldelayimp");
        println!("cargo:rustc-link-arg-bins=-luuid");
        println!("cargo:rustc-link-arg-bins=-Wl,-Bstatic,-lc++,-lc++abi,-lunwind,-Bdynamic");
    }
'''
    src = renderer.once(src, 'fn main() {\n', 'fn main() {\n' + link)
    if name == 'larp':
        src = renderer.once(src, 'let uses_rt_counts = shader_sources', 'let uses_rt_counts = cfg!(feature = "diagnostics") && shader_sources')
    build.write_text(src, encoding='utf-8')
    for path, body in files.items():
        if 'shader-replace/' in path:
            dest = tree / 'target' / path.removeprefix('bin/')
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(body)


def compile_core(name, tree, amd=False):
    env = dict(os.environ, CARGO_PROFILE_RELEASE_DEBUG='0', CARGO_PROFILE_RELEASE_STRIP='symbols')
    env.pop('VODKA_BUILD_AMD', None)
    # Keep local checkout paths and user names out of release diagnostics.
    flags = env.get('CARGO_ENCODED_RUSTFLAGS')
    args = flags.split('\x1f') if flags else env.get('RUSTFLAGS', '').split()
    args.extend([f'--remap-path-prefix={Path.home()}=/builder', f'--remap-path-prefix={ROOT}=/dayline'])
    if TARGET.endswith('-gnu'):
        args.append(mingw.runtime_flag())
    env['CARGO_ENCODED_RUSTFLAGS'] = '\x1f'.join(args)
    env['LARP_COMMIT'] = PINS[name][1][:12] + '-dayline' + ('-amd' if amd else '')
    if name == 'vodka':
        # The interrupted-pipeline journal and the release binary must name
        # this build, rather than sharing the upstream's fallback "dev".
        version = json.loads((ROOT / 'package.json').read_bytes())['version']
        env['VODKA_BUILD_ID'] = f"dayline-{version}-{PINS[name][1][:12]}"
    if amd:
        env['VODKA_BUILD_AMD'] = '1'
    if TARGET.endswith('-gnu'):
        env.update(PATH=str(mingw.CROSS / 'bin') + os.pathsep + env['PATH'],
                   CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER='x86_64-w64-mingw32-gcc',
                   CC_x86_64_pc_windows_gnu='x86_64-w64-mingw32-gcc',
                   AR_x86_64_pc_windows_gnu='x86_64-w64-mingw32-ar',
                   CXX_x86_64_pc_windows_gnu='x86_64-w64-mingw32-g++',
                   CXXSTDLIB_x86_64_pc_windows_gnu='', CXXFLAGS_x86_64_pc_windows_gnu='-fms-extensions')
    target_dir = BUILD / (name + '-target')
    subprocess.run(['cargo', '+1.98.1', 'build', '--locked', '--release', '--target', TARGET,
                    '--target-dir', str(target_dir), '-p', 'kovak' if name == 'kovak' else 'larp'],
                   cwd=tree, check=True, env=env)
    exe = (target_dir / TARGET / 'release' / (name + '.exe')).read_bytes()
    if name == 'vodka' and f"VODKA-BUILD-ID:{env['VODKA_BUILD_ID']};".encode() not in exe:
        raise ValueError('Stale VODKA executable')
    if not exe.startswith(b'MZ') or not all(k in exe for k in (b'D3D12SDKVersion', b'D3D12SDKPath', b'UNIFIED_MENU_FILE',
                                                             b'prepare-shaders', b'dayline-pipelines', b'UNIFIED_SAVES_DIR',
                                                             b'UNIFIED_PSO_SEED', b'UNIFIED_PSO_MODS_DIR', b'DAYLINE_CACHE_WARN')):
        raise ValueError('Missing Unified F10, preparation commands or Agility exports')
    atlas = (fonts.OVERLAY / 'chinese.bin').read_bytes()
    if atlas not in exe or b'changes.tsv' not in exe:
        raise ValueError(f'{name} missing Unified menu journal or Chinese fallback font')
    return exe


def main(name):
    if name in PREBUILT:
        binary = DOWNLOADS / (name + '.exe')
        if larpcity.digest(binary) != ARCHIVES[name]:
            raise ValueError(f'Incorrect {name} prebuilt executable')
        raw = binary.read_bytes()
        pe = int.from_bytes(raw[60:64], 'little') if len(raw) >= 64 else -1
        if not raw.startswith(b'MZ') or raw[pe:pe + 6] != b'PE\0\0\x64\x86':
            raise ValueError(f'Not a Windows x64 binary: {binary}')
        files = {
            name + '.exe': raw,
            'LICENSE': (ROOT / 'LICENSE').read_bytes(),
            'SOURCE.txt': (
                f'Official prebuilt release staged by Dayline (GPL-3.0-or-later).\n'
                f'Source: {PINS[name][0]}\nRevision: {PINS[name][1]}\n'
            ).encode(),
        }
        for path, body in files.items():
            dest = OUTPUT / name / path
            if not dest.resolve().is_relative_to(OUTPUT.resolve()):
                raise ValueError(path)
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(body)
        print(name, len(files), 'files', hashlib.sha256(raw).hexdigest())
        return
    tree = checkout(name)
    files = runtime(name)
    patch(name, tree, files)
    exe = ('bin/' if name == 'larp' else '') + name + '.exe'
    # Upstream's source-directory guard embeds CARGO_MANIFEST_DIR literally.
    # Keep the guard intact while avoiding personal paths in local Mac builds.
    if name == 'vodka' and sys.platform == 'darwin':
        with tempfile.TemporaryDirectory(dir='/tmp', prefix='dayline-') as work:
            clean = shutil.copytree(tree, Path(work) / 'source')
            files[exe] = compile_core(name, clean)
    else:
        files[exe] = compile_core(name, tree)
    if name == 'larp':
        files['bin/larp-amd.exe'] = compile_core(name, tree, True)
        if files[exe] == files['bin/larp-amd.exe']:
            raise ValueError('AMD-specific translator defaults missing')
    files['SOURCE.txt'] = (f'Modified for Dayline. Build adapter: scripts/cores.py + adapters/menu + adapters/renderer + adapters/banner.py + adapters/prepare + adapters/replay.py + adapters/drain.py + adapters/warmup.py + adapters/saves.py + adapters/hotkeys.py.\n'
                           f'Source: {PINS[name][0]}\nRevision: {PINS[name][1]}\n').encode()
    if name == 'vodka':
        # The baked display face is part of Dayline's renderer.
        files['licenses/Archivo-OFL.txt'] = (ROOT / 'adapters/renderer/Archivo-OFL.txt').read_bytes()
        # These two folders are owned by this stage. Retire superseded
        # shaders and notices without affecting separately staged runtimes.
        for folder in ('shader-replace', 'licenses'):
            for old in (OUTPUT / name / folder).rglob('*'):
                if old.is_file() and old.relative_to(OUTPUT / name).as_posix() not in files:
                    if not old.resolve().is_relative_to(OUTPUT.resolve() / name / folder):
                        raise ValueError(f'Unexpected staged path: {old}')
                    old.unlink()
    for path, body in files.items():
        dest = OUTPUT / name / path
        if not dest.resolve().is_relative_to(OUTPUT.resolve()):
            raise ValueError(path)
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(body)
    print(name, len(files), 'files', hashlib.sha256(files[exe]).hexdigest())


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    parser.add_argument('engines', nargs='*', default=list(PINS))
    for engine in parser.parse_args().engines:
        main(engine)
