"""Fetch pinned build inputs. This code is never run by the player or updater."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile

import cores
import dependencies
import larpcity
import plugins

CACHE = cores.DOWNLOADS
SOURCES = {
    "vodka-win64.zip": "https://git.gtahub.st/github/git.vodka.build--skuza--vodka/releases/download/v0.9.2/",
    "kovak-win64.zip": "https://github.com/Diegodevcpp/Kovak/releases/download/v1.3.0/",
    "darner.exe": "https://git.gtahub.st/TrustNo1/Darner/releases/download/v2026.12.26.01/",
}
for name in plugins.HASHES:
    if name.startswith("Kerosene-"):
        SOURCES[name] = "https://github.com/ACDevkit/Kerosene/releases/download/v0.14.5-alpha/"
    else:
        SOURCES[name] = "https://github.com/0x000NULL/vicehook/releases/download/v0.35.0/"


def download(url, path):
    subprocess.run(["curl.exe" if os.name == "nt" else "curl", "--disable", "--fail", "--location",
                    "--proto", "=https", "--retry", "3", "--connect-timeout", "30", "--max-time", "900",
                    "--silent", "--show-error", "--output", path, url], check=True)


def fetch(name, prefix, expected, check):
    path = CACHE / name
    # Upstream reuses vodka-win64.zip and kovak-win64.zip across releases.
    # Replace a stale cache only after the candidate matches its reviewed pin.
    if not check and (not path.exists() or larpcity.digest(path) != expected):
        with tempfile.TemporaryDirectory(dir=CACHE) as work:
            temp = Path(work) / name
            download(prefix + name, temp)
            if larpcity.digest(temp) != expected:
                raise ValueError(f"Invalid download: {name}")
            temp.replace(path)
    if not path.is_file() or larpcity.digest(path) != expected:
        raise ValueError(f"Missing or invalid file: {path}")
    print("Verified", name)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--check", action="store_true", help="Use the offline cache only")
    args = cli.parse_args()
    CACHE.mkdir(parents=True, exist_ok=True)
    for name, prefix in SOURCES.items():
        pin = plugins.HASHES[name] if name in plugins.HASHES else cores.ARCHIVES[name.split("-")[0].split(".")[0]]
        fetch(name, prefix, pin, args.check)
    for name, pin in larpcity.PACKAGES.values():
        fetch(name, larpcity.DOWNLOAD + "/", pin, args.check)
    for name, (url, pin) in dependencies.ARCHIVES.items():
        if name != dependencies.LARP:
            fetch(name, url.removesuffix(name), pin, args.check)
