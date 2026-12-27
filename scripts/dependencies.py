"""Stage verified Windows x64 runtime files after scripts/cores.py.

The default output is the distributable cores tree. App-local Visual C++ files
are the same as in the pinned LarpCity FULL release. A publisher must hold
the corresponding Microsoft redistribution rights. NVIDIA components are
opt-in, for local use only, outside the distribution tree.

    python scripts/dependencies.py
    python scripts/dependencies.py --check
    python scripts/dependencies.py --local-dir build/local-runtimes
"""
from __future__ import annotations

import argparse
import hashlib
import os
from pathlib import Path
import subprocess
import tempfile
import zipfile

if __package__:
    from . import larpcity
else:
    import larpcity

BUILD = Path(__file__).resolve().parents[1] / "build"
LARP, LARP_PIN = larpcity.PACKAGES["nvidia"]
SDL = "SDL3-3.4.20-win32-x64.zip"
XESS = "XeSS_SDK_3.0.2.zip"
# Pin complete archives, including redistribution notices. Never trust a
# checksum downloaded together with its binary or extract arbitrary members.
ARCHIVES = {
    LARP: (f"{larpcity.DOWNLOAD}/{LARP}", LARP_PIN),
    SDL: (f"https://github.com/libsdl-org/SDL/releases/download/release-3.4.20/{SDL}",
          "368bed8b24e44ad9ea372990814f2343fcfb9e468abb7f8f4a3bc146c7304752"),
    XESS: (f"https://github.com/intel/xess/releases/download/v3.0.2/{XESS}",
           "88b8a373f30e33f3558a77a93e634f11b8132fc3047ea1a8edeead32b8471990"),
}
# All three x64 cores export D3D12SDKVersion 620 and resolve D3D12/ from
# the executable. FSR 2.4.0 and Streamline 2.14.16 import the VC++ runtime.
SHARED = (
    "D3D12/D3D12Core.dll", "D3D12/d3d12SDKLayers.dll", "D3D12/LICENSE-Microsoft-Agility-SDK.txt",
    "msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll",
)
# All built-in cores accept an explicit path. Bundle identical large SDKs
# once. Agility and the CRT must still live beside each executable.
FSR = (
    "fsr/amd_fidelityfx_loader_dx12.dll", "fsr/amd_fidelityfx_upscaler_dx12.dll",
    "fsr/amd_fidelityfx_framegeneration_dx12.dll", "fsr/LICENSE-AMD-FSR-SDK.md",
    "fsr/THIRD-PARTY-NOTICE-AMD-FSR-SDK.md",
)
# LarpCity leaves SDL 3.4.22 opt-in, preserving native DualSense features.
LARP_SDL = ("sdl/SDL3.dll", "sdl/README-SDL3.txt", "sdl/LICENSE-SDL.txt")
LOCAL = (
    "dlss/nvngx_dlss.dll", "dlss/nvngx_dlssd.dll", "dlss/nvngx_dlssg.dll",
    "dlss/LICENSE-NVIDIA-RTX-SDKs.txt", "streamline/sl.interposer.dll", "streamline/sl.common.dll",
    "streamline/sl.dlss_g.dll", "streamline/sl.pcl.dll", "streamline/sl.reflex.dll",
    "streamline/LICENSE-NVIDIA-Reflex-SDK.txt", "streamline/LICENSE-NVIDIA-RTX-SDKs.txt",
    "streamline/LICENSE-Streamline-MIT.txt", "streamline/README-Streamline.txt",
)


def archive(downloads, name, check):
    url, pin = ARCHIVES[name]
    path = downloads / name
    if not path.exists() and not check:
        downloads.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=downloads) as temp:
            part = Path(temp) / name
            # A release asset may be interrupted after tens of MB. Resume a
            # partial transfer, but never publish it until the full pin matches.
            for attempt in range(3):
                result = subprocess.run([
                    "curl.exe" if os.name == "nt" else "curl", "--disable", "--fail", "--silent",
                    "--show-error", "--location", "--proto", "=https", "--connect-timeout", "30",
                    "--max-time", "900", "--retry", "2", "--continue-at", "-", "--output", part, url,
                ])
                if result.returncode == 0:
                    break
                if attempt == 2:
                    result.check_returncode()
                if result.returncode == 33:
                    part.unlink(missing_ok=True)
            if larpcity.digest(part) != pin:
                raise ValueError(f"Downloaded archive SHA-256 mismatch: {name}")
            part.replace(path)
    if not path.is_file() or larpcity.digest(path) != pin:
        raise ValueError(f"Missing or invalid runtime archive: {path}")
    return zipfile.ZipFile(path)


def contents(payload, local):
    cores = payload / "cores"
    for core in ("vodka", "larp/bin", "kovak"):
        dest = cores / core
        for name in SHARED:
            yield LARP, "Larp/bin/" + name, dest / name
        if core == "larp/bin":
            for name in LARP_SDL:
                yield LARP, "Larp/bin/" + name, dest / name
            continue
        yield SDL, "SDL3.dll", dest / "SDL3.dll"
        yield SDL, "LICENSE.txt", dest / "sdl3-license.txt"
    for name in ("msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"):
        yield LARP, "Larp/bin/" + name, cores / "darner" / name
    shared = cores / "common"
    for name in FSR:
        yield LARP, "Larp/bin/" + name, shared / name
    for name in ("libxess.dll", "libxess_fg.dll", "libxell.dll"):
        yield XESS, "bin/" + name, shared / "xess" / name
    for name in ("LICENSE.txt", "third-party-programs.txt"):
        yield XESS, name, shared / "xess" / name
    if local is not None:
        for name in LOCAL:
            yield LARP, "Larp/bin/" + name, local / name
        # VODKA and Kovak look here first. LarpCity also supports the model
        # in DLSS_PATH, so retain the original package layout as well.
        yield LARP, "Larp/bin/dlss/nvngx_dlssg.dll", local / "streamline/nvngx_dlssg.dll"


def install(payload=BUILD / "payload", local=None, check=False, downloads=BUILD / "downloads"):
    payload = Path(payload).resolve()
    if local is not None:
        local = Path(local).resolve()
        if local.is_relative_to(payload) or payload.is_relative_to(local):
            raise ValueError("Local NVIDIA runtimes must stay separate from the distribution")
    tasks = list(contents(payload, local))
    for name in ARCHIVES:
        with archive(Path(downloads), name, check) as source:
            for package, member, dest in tasks:
                if package != name:
                    continue
                root = payload if dest.is_relative_to(payload) else local
                if not dest.resolve().is_relative_to(root):
                    raise ValueError(f"Unexpected link in runtime path: {dest}")
                data = source.read(member)
                if dest.suffix.lower() == ".dll":
                    pe = int.from_bytes(data[60:64], "little")
                    if not data.startswith(b"MZ") or data[pe:pe+6] != b"PE\0\0\x64\x86":
                        raise ValueError(f"Not Windows x64: {member}")
                wanted = hashlib.sha256(data).hexdigest()
                if dest.is_file() and larpcity.digest(dest) == wanted:
                    continue
                if check:
                    raise ValueError(f"Missing or invalid runtime file: {dest}")
                dest.parent.mkdir(parents=True, exist_ok=True)
                with tempfile.TemporaryDirectory(dir=dest.parent) as temp:
                    part = Path(temp) / "runtime"
                    part.write_bytes(data)
                    if larpcity.digest(part) != wanted:
                        raise OSError(f"Write verification failed: {dest}")
                    part.replace(dest)
    print(f"Verified {len(tasks)} runtime files in {payload}" + (f" and {local}" if local else ""))


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--payload", type=Path, default=BUILD / "payload")
    cli.add_argument("--local-dir", type=Path, help="Optional private DLSS and Streamline runtime directory")
    cli.add_argument("--check", action="store_true", help="Offline verification only")
    args = cli.parse_args()
    install(args.payload, args.local_dir, args.check)
