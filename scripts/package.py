"""Build and verify the Windows release.

Run python3 scripts/package.py after staging build/payload and build/local-runtimes.
Run python3 scripts/package.py --verify to recheck existing output against both trees.
Override tool locations with MAKENSIS, NSISDIR and SEVENZIP if needed.
"""
from __future__ import annotations

import argparse
from hashlib import sha256
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import stat
import subprocess
import tempfile
import zipfile

if __package__:
    from . import plugins
else:
    import plugins

ROOT = Path(__file__).resolve().parents[1]
TOOLS = ROOT.parent / "vodka-dual/dist/larpcity"
BUILD = ROOT / "build"
VERSION = json.loads((ROOT / "package.json").read_text())["version"]
PORTABLE = "Dayline-Win64.zip"
SETUP = "Dayline-Setup.exe"
PRIVATE = "Dayline-NVIDIA-Local.zip"
SUMS = "SHA256SUMS.txt"
OUTPUTS = (PORTABLE, SETUP, PRIVATE)
ROOT_FILES = {"dayline.exe", "WebView2Loader.dll", "LICENSE", "README.md", "THIRD-PARTY.md"}
CORES = {
    "vodka": "vodka.exe", "kovak": "kovak.exe",
    "larp": "bin/larp.exe", "darner": "darner.exe",
}
PREBUILT_CORES = {"darner"}
PLUGINS = (
    "kerosene/larp/Kerosene.asi", "kerosene/larp/ViceHook.dll",
    "vicemenu/ViceMenu.asi", "vicemenu/ViceHook.dll", "vicemenu/ViceLua.asi",
    "chaos/ChaosAddon.asi",
    "garage/scripts/garage/manifest.ini", "garage/scripts/garage/main.lua",
)
COMPONENTS = {
    "cores": set(CORES) | {"common"},
    "plugins": {path.split("/")[0] for path in PLUGINS},
    "licenses": {"kerosene", "vicehook", "chaos", "NotoSansSC-OFL.txt", "components.json"},
}
LOCAL_FILES = {
    "dlss/nvngx_dlss.dll", "dlss/nvngx_dlssd.dll", "dlss/nvngx_dlssg.dll",
    "dlss/LICENSE-NVIDIA-RTX-SDKs.txt", "streamline/LICENSE-NVIDIA-Reflex-SDK.txt",
    "streamline/LICENSE-NVIDIA-RTX-SDKs.txt", "streamline/LICENSE-Streamline-MIT.txt",
    "streamline/sl.common.dll", "streamline/sl.interposer.dll", "streamline/sl.dlss_g.dll",
    "streamline/sl.pcl.dll", "streamline/sl.reflex.dll", "streamline/nvngx_dlssg.dll",
}
# Only the shipped helper plugins of this MUI2 installer may be outside the payload.
NSIS_FILES = {"Uninstall.exe", "$PLUGINSDIR/nsDialogs.dll", "$PLUGINSDIR/System.dll",
              "$PLUGINSDIR/modern-wizard.bmp"}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(stream):
    h = sha256()
    for chunk in iter(lambda: stream.read(1024 * 1024), b""):
        h.update(chunk)
    return h.hexdigest()


def file_hash(path):
    with path.open("rb") as stream:
        return digest(stream)


def regular(path):
    info = path.lstat()
    require(not stat.S_ISLNK(info.st_mode) and not getattr(info, "st_file_attributes", 0) & 0x400
            and (stat.S_ISDIR(info.st_mode) or stat.S_ISREG(info.st_mode)),
            f"Link or special file is not allowed: {path}")
    return info


def safe_name(name, local):
    path = PurePosixPath(name)
    lower = path.name.lower()
    parts = [part.lower() for part in path.parts]
    require(len(name) <= 155 and all(
        re.fullmatch(r"[\w .+()@-]+", part) and not part.startswith(".") and not part.endswith((" ", "."))
        and not re.fullmatch(r"(con|prn|aux|nul|com[1-9]|lpt[1-9])(\..*)?", part, re.I)
        for part in path.parts), f"Unsafe Windows/NSIS path: {name}")
    forbidden = {"data", "userdata", "user-data", "saves", "savedata", "savegames", "profiles",
                 "backups", "cache", "caches", "logs", "crashes", "dumps", "sessions", "active",
                 "plugin-data", "7952987a", "game", "mods", "runtimes", "webview2", "ebwebview"}
    require(not forbidden.intersection(parts), f"Private or game directory: {name}")
    if local:
        require(parts[0] in {"dlss", "streamline"}, f"Unexpected local runtime: {name}")
    else:
        require(parts[0] in COMPONENTS or name in ROOT_FILES, f"Unexpected distribution file: {name}")
        if len(parts) > 1:
            require(path.parts[1] in COMPONENTS[parts[0]], f"Unexpected distribution component: {name}")
        if len(parts) > 2 and parts[1] == "kerosene":
            require(parts[2] == "larp", f"Unexpected Kerosene variant: {name}")
        require(not {"dlss", "streamline"}.intersection(parts)
                and not lower.startswith(("nvngx_", "sl.")), f"Private runtime in public payload: {name}")


def safe_file(name, local):
    path = PurePosixPath(name)
    ext = path.suffix.lower()
    lower = path.name.lower()
    if local:
        require(ext in {".dll", ".txt", ".md"}, f"Unexpected local asset: {name}")
    elif ext == ".ini":
        require((name.startswith("plugins/") and path.parent.name in {"themes", "locales"})
                or name == "plugins/garage/scripts/garage/manifest.ini", f"User INI: {name}")
    elif ext == ".json":
        require(name == "licenses/components.json"
                or (name.startswith("plugins/") and name.endswith("/themes/keys.json")),
                f"Private JSON: {name}")
    elif ext == ".exe":
        require(name in {"dayline.exe", "cores/larp/bin/larp-amd.exe"}
                or name in {f"cores/{core}/{exe}" for core, exe in CORES.items()},
                f"Unexpected executable: {name}")
    else:
        require(ext in {".txt", ".md", ".asi", ".dll", ".png", ".lua", ".bat", ".sh", ".dxil",
                        ".views", ".interface", ".tsrvs", ".tuavs", ".srvs", ".cbvs"}
                or lower in {"license", "vicehook-license"}, f"Unapproved file type: {name}")
    require(not re.match(r"(?:restore_point|state|config|settings|bindings|controls|save(?:game)?\d*|"
                         r"account|cookie[s]?|token|password|secret|history|log[s]?|profile)(?:[_.-]|$)", lower),
            f"Private state file: {name}")


def x64(path):
    with path.open("rb") as f:
        header = f.read(64)
        require(len(header) == 64 and header[:2] == b"MZ", f"Not a Windows program: {path}")
        f.seek(int.from_bytes(header[60:64], "little"))
        require(f.read(6) == b"PE\0\0\x64\x86", f"Expected x64 Windows binary: {path}")


def inventory(root, local=False):
    require(stat.S_ISDIR(regular(root).st_mode), f"Missing source folder: {root}")
    files, seen = {}, set()
    for path in sorted(root.rglob("*")):
        info = regular(path)
        name = path.relative_to(root).as_posix()
        safe_name(name, local)
        require(name.casefold() not in seen, f"Windows path collision: {name}")
        seen.add(name.casefold())
        if stat.S_ISDIR(info.st_mode):
            continue
        safe_file(name, local)
        require(info.st_size > 0, f"Empty payload file: {name}")
        if path.suffix.lower() in {".exe", ".dll", ".asi"}:
            x64(path)
        if name == "licenses/components.json":
            require(json.loads(path.read_bytes()) == plugins.HASHES, "Stale plugin manifest")
        files[name] = file_hash(path)
    needed = LOCAL_FILES.copy() if local else ROOT_FILES.copy()
    if not local:
        needed.update(("cores/larp/bin/larp-amd.exe", "licenses/components.json"))
        needed.update("plugins/" + p for p in PLUGINS)
        needed.update("licenses/chaos/" + p for p in ("LICENSE", "ViceHook-LICENSE", "ViceHook-NOTICE.md"))
        shared = {"cores/common/" + f for f in (
            "fsr/amd_fidelityfx_loader_dx12.dll", "fsr/amd_fidelityfx_upscaler_dx12.dll",
            "fsr/amd_fidelityfx_framegeneration_dx12.dll", "fsr/LICENSE-AMD-FSR-SDK.md",
            "fsr/THIRD-PARTY-NOTICE-AMD-FSR-SDK.md", "xess/libxess.dll", "xess/libxess_fg.dll",
            "xess/libxell.dll", "xess/LICENSE.txt", "xess/third-party-programs.txt")}
        require({s for s in files if s.startswith("cores/common/")} == shared, "Invalid shared graphics runtimes")
        for core, exe in CORES.items():
            binary = PurePosixPath("cores", core, exe)
            needed.add(str(binary))
            for item in ("msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"):
                needed.add(str(binary.parent / item))
            for group in ("fsr", "xess"):
                require(not any(s.startswith(str(binary.parent / group) + "/") for s in files),
                        f"Duplicate {group} runtime beside {core}")
            if core in PREBUILT_CORES:
                needed.add(str(binary.parent / "SOURCE.txt"))
                needed.add(str(binary.parent / "LICENSE"))
                continue
            for item in ("D3D12/D3D12Core.dll", "sdl/SDL3.dll" if core == "larp" else "SDL3.dll"):
                needed.add(str(binary.parent / item))
            prefix = str(binary.parent / "shader-replace") + "/"
            require(any(s.startswith(prefix) and s.endswith(".dxil") for s in files),
                    f"No compiled shaders: {prefix}")
    require(needed.issubset(files), f"Missing release files: {sorted(needed.difference(files))}")
    return files


def write_zip(dest, root, files, prefix=""):
    with zipfile.ZipFile(dest, "x", zipfile.ZIP_DEFLATED, compresslevel=6) as archive:
        for name in files:
            archive.write(root / name, prefix + name)


def verify_zip(path, files, prefix=""):
    with zipfile.ZipFile(path) as archive:
        require(sorted(archive.namelist()) == sorted(prefix + key for key in files),
                f"Missing, extra or duplicate ZIP members: {path}")
        for name, expected in files.items():
            # Reading through EOF also performs zipfile's CRC-32 check.
            with archive.open(prefix + name) as entry:
                require(digest(entry) == expected, f"ZIP mismatch: {name}")


def tool(variable, local, commands):
    path = os.environ.get(variable) or next((str(p) for p in local if p.is_file()), None)
    path = path or next((shutil.which(c) for c in commands if shutil.which(c)), None)
    require(path and Path(path).is_file(), f"Missing offline tool, set {variable}")
    return Path(path).resolve()


def make_setup(dest, root, files, work):
    nsis = tool("MAKENSIS", [TOOLS / "makensis/3.13/bin/makensis"], ("makensis",))
    env = os.environ.copy()
    nsisdir = nsis.parent.parent / "share/nsis"
    if nsisdir.is_dir():
        env.setdefault("NSISDIR", str(nsisdir))
    dirs = sorted({d for key in files for d in PurePosixPath(key).parents},
                  key=lambda d: (len(d.parts), d.as_posix()))
    install, remove = [], []
    guards, cleanup = [], []
    for folder in dirs:
        target = "\\".join(("$INSTDIR", *folder.parts))
        guards.append(f'!insertmacro CheckTree "{target}"')
        cleanup.append(f'RMDir "{target}"')
        install.append(f'SetOutPath "{target}"')
        for key in files:
            member = PurePosixPath(key)
            if member.parent == folder:
                install.append(f'File "/oname={member.name}" "{root / key}"')
                remove.append(f'Delete "{target}\\{member.name}"')
    defines = dict(OUTPUT=dest, VERSION=VERSION, ICON=ROOT / "src-tauri/icons/icon.ico",
                   SIZE_KB=(sum((root / key).stat().st_size for key in files) + 1023) // 1024)
    for key, lines in (("GUARDS", guards), ("INSTALL_FILES", install),
                       ("REMOVE_FILES", remove), ("REMOVE_DIRS", reversed(cleanup))):
        include = work / (key + ".nsh")
        include.write_text("\n".join(lines) + "\n", encoding="utf-8-sig")
        defines[key] = include
    flag = "/" if os.name == "nt" else "-"
    subprocess.run([nsis, flag + "V2", flag + "INPUTCHARSET", "UTF8",
                    *(f"{flag}D{k}={v}" for k, v in defines.items()), ROOT / "scripts/installer.nsi"],
                   env=env, check=True)


def verify_setup(path, files, work):
    seven = tool("SEVENZIP", sorted((TOOLS / "sevenzip").glob("*/libexec/7zz"), reverse=True),
                 ("7zz", "7z"))
    out = work / "unpacked"
    subprocess.run([seven, "x", "-y", "-bso0", "-bsp0", f"-o{out}", path], check=True)
    found = {p.relative_to(out).as_posix(): p for p in out.rglob("*") if stat.S_ISREG(regular(p).st_mode)}
    expected = set(files) | NSIS_FILES
    require(set(found) == expected, f"NSIS inventory mismatch: {sorted(set(found) ^ expected)[:20]}")
    for name, wanted in files.items():
        require(file_hash(found[name]) == wanted, f"NSIS mismatch: {name}")
    require(found["Uninstall.exe"].stat().st_size > 0, "Missing NSIS uninstaller")


def checksums(folder):
    return "".join(f"{file_hash(folder / name)}  {name}\n" for name in OUTPUTS).encode("ascii")


def package(verify=False):
    payload, local, release = (BUILD / d for d in ("payload", "local-runtimes", "release"))
    files, extras = inventory(payload), inventory(local, True)
    require(not set(files.values()).intersection(h for k, h in extras.items() if k.endswith(".dll")),
            "Private NVIDIA library found in main package")
    if not verify:
        release.mkdir(parents=True, exist_ok=True)
    require(stat.S_ISDIR(regular(release).st_mode), f"Invalid release folder: {release}")
    with tempfile.TemporaryDirectory(dir=BUILD, prefix="package-") as temp:
        work = Path(temp)
        output = release if verify else work
        if verify:
            for name in (*OUTPUTS, SUMS):
                require(stat.S_ISREG(regular(release / name).st_mode), f"Invalid output file: {name}")
            require((release / SUMS).read_bytes() == checksums(release), "Release checksum mismatch")
        else:
            write_zip(work / PORTABLE, payload, files)
            write_zip(work / PRIVATE, local, extras, "runtimes/")
            make_setup(work / SETUP, payload, files, work)
        verify_zip(output / PORTABLE, files)
        verify_zip(output / PRIVATE, extras, "runtimes/")
        verify_setup(output / SETUP, files, work)
        if not verify:
            (work / SUMS).write_bytes(checksums(work))
            for name in (*OUTPUTS, SUMS):
                (work / name).replace(release / name)
    print(f"Verified {len(files)} public files and {len(extras)} separate local runtime files.")
    print((release / SUMS).read_text(encoding="ascii"), end="")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--verify", "--check", action="store_true", help="Only verify existing release files")
    package(cli.parse_args().verify)
