"""Supply missing F10 labels on Windows installations without CJK fonts."""
import argparse
import importlib.util
import json
from pathlib import Path
import struct
import zlib

ROOT = Path(__file__).resolve().parents[1]
OVERLAY = ROOT / "build/vodka-source/crates/larp-gpu/src/overlay"
EXTRA = ROOT / "adapters/menu/extra-glyphs.zlib"
MASK = 36 * 36


def required():
    pages = json.loads((ROOT / "adapters/quick-menu.json").read_text(encoding="utf-8"))
    keys = {key for page in pages for key in page["items"]}
    catalog = json.loads((ROOT / "catalog.json").read_text(encoding="utf-8"))
    labels = [row for row in catalog if row["id"] in keys]
    text = str(labels) + str(pages)
    for source in EXTRA.parent.glob("*.rs"):
        if source.name != "harness.rs":
            text += source.read_text(encoding="utf-8")
    return {c for c in text if ord(c) > 127}


def unpack(data):
    count, rem = divmod(len(data), MASK + 4)
    if rem or not count:
        raise ValueError("Invalid atlas")
    codes = struct.unpack_from(f"<{count}I", data)
    masks = data[4 * count:]
    return {chr(code): masks[i*MASK:(i+1)*MASK] for i, code in enumerate(codes)}


def extend(path):
    old = path.read_bytes()
    all_glyphs = unpack(old)
    all_glyphs.update(unpack(zlib.decompress(EXTRA.read_bytes())))
    missing = required() - all_glyphs.keys()
    if missing:
        raise ValueError("Missing fallback glyphs: " + "".join(sorted(missing)))
    chars = sorted(all_glyphs)
    data = struct.pack(f"<{len(chars)}I", *map(ord, chars)) + b"".join(all_glyphs[c] for c in chars)
    if old != data:
        path.write_bytes(data)


def bake(font, original):
    # Reuse the upstream font format, SIL OFL font pin and rasterizer.
    spec = importlib.util.spec_from_file_location("bake_chinese", OVERLAY / "bake_chinese.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    output = ROOT / "build/extra-glyphs.bin"
    module.OUT = output
    module.bake(font, sorted(required() - unpack(original).keys()))
    EXTRA.write_bytes(zlib.compress(output.read_bytes(), level=9))


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--font", type=Path, help="Regenerate the extra atlas from the pinned Noto Sans SC")
    args = cli.parse_args()
    path = OVERLAY / "chinese.bin"
    if args.font:
        import subprocess
        import os
        repo = Path(os.getenv("VODKA_SOURCE", ROOT.parent / "vodka"))
        if not repo.exists():
            repo = ROOT / "build/git-vodka"
        source = subprocess.check_output(["git", "-C", repo, "show",
            "126d8a15405d5e2e6d494ff5c95e31ff110cba0b:crates/larp-gpu/src/overlay/chinese.bin"])
        bake(args.font, source)
    extend(path)
