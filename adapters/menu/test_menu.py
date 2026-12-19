"""Exercise the real F10 state machine and CPU painter, without a running game."""
from pathlib import Path
import argparse
import json
import os
import shutil
import subprocess
import tempfile

from inject import HERE, inject
from kovak import VODKA, section


def test_menu(vodka=VODKA):
    with tempfile.TemporaryDirectory(prefix="vodka-menu-") as temp:
        root = Path(temp)
        # Inject twice into a disposable copy so modified paths and hook drift
        # fail the test and source trees under active compilation stay untouched.
        menu = Path("crates/larp-hle/src/settings/menu.rs")
        gpu = Path("crates/larp-gpu/src/overlay")
        for rel in (menu, gpu.with_suffix(".rs"), gpu.parent / "host.rs"):
            (root / rel).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(vodka / rel, root / rel)
        shutil.copytree(vodka / gpu, root / gpu)
        inject("vodka", root)
        inject("vodka", root, True)
        inject("vodka", root)

        # Use the same Rust code and glyph atlases as a build. The harness
        # emulates engine callbacks and checks the final RGB buffer sizes.
        source = (root / gpu.with_suffix(".rs")).read_text(encoding="utf-8")
        drawing = ("use std::sync::OnceLock;\nmod font;\nmod paint;\n"
                   + section(source, "pub fn text_columns", "/// A place a panel is drawn")
                   + section(source, "/// Logical grid shared", "pub(crate) fn accent_rgb")
                   + section(source, "fn tone(t: Tone)", "/// The pointer's fractional")
                   + section(source, "pub(crate) struct Picture", "/// How a back buffer"))
        shutil.copytree(root / gpu, root / "overlay")
        (root / "overlay.rs").write_text(drawing + """
pub(crate) fn show(panel: Panel) { *crate::LAST.lock().unwrap() = Some(panel); }
pub(crate) fn render(panel: &Panel, w: u32, h: u32) -> Picture {
    let look = menu_look(panel, w, h).unwrap();
    let pic = paint::raster(panel, look);
    // Compare the header up to the divider with all seven letters drawn
    // without clipping. A baked upstream logo or an ellipsis fails here.
    let left = look.px(look.margin);
    let divider = look.px(look.margin + 13 * CELL_W);
    let bottom = look.px(top(panel, &look) + TITLE_H);
    let mid = (look.px(top(panel, &look)) + bottom) / 2;
    let brand = (1..=look.px(30)).rev().map(|size| font::Font(font::Face::Body, size))
        .find(|f| left + f.width("DAYLINE") <= look.px(look.margin + 11 * CELL_W)).unwrap();
    let mut expected = Picture { width: divider, height: bottom,
        pixels: vec![palette().bg; (bottom * divider) as usize] };
    brand.draw(&mut expected, "DAYLINE", [left, divider, mid], font::Align::Left, palette().fg);
    for (row, reference) in pic.pixels.chunks_exact(pic.width as usize)
        .zip(expected.pixels.chunks_exact(divider as usize)) {
        assert!(&row[..divider as usize] == reference, "incorrect DAYLINE header at {w}x{h}");
    }
    pic
}
""", encoding="utf-8")
        base = root / menu.with_suffix("")
        shutil.copyfile(base / "unified.rs", root / "unified.rs")
        shutil.copytree(base / "unified", root / "unified")
        (root / "unified/host.rs").write_text("""
pub fn valid(_: &crate::settings::Setting, _: Option<usize>) -> bool { true }
pub fn mouse_button() -> Option<u8> { crate::MOUSE.lock().unwrap().take() }
pub fn listen(_: bool) {}
pub fn normalize(v: u8) -> u8 { v }
pub fn bind(name: &str, _: Option<u8>) -> bool { name == "jump" }
""", encoding="utf-8")
        shutil.copyfile(HERE / "harness.rs", root / "harness.rs")
        # Render every real label and all groups in both themes, in addition
        # to the synthetic fixture covering keyboard actions and live apply.
        catalog = {row["id"]: row for row in json.loads((HERE.parents[1] / "catalog.json").read_text())}
        pages = json.loads((HERE.parent / "quick-menu.json").read_text())
        keys = [key for page in pages for key in page["items"]]
        with (root / "quick-help.tsv").open("w", encoding="utf-8") as help_file, \
             (root / "quick-native.tsv").open("w", encoding="utf-8") as native_file:
            for key in keys:
                row = catalog[key]
                print(key, row["description"].replace("\n", " "), sep="\t", file=help_file)
                mapping = row["vodka"]
                if row["kind"] == "key":
                    print(key, "@" + mapping["key"], sep="\t", file=native_file)
                else:
                    print(key, "-", sep="\t", file=native_file)
        with (root / "quick.tsv").open("w", encoding="utf-8") as menu_file:
            for page in pages:
                for key in page["items"]:
                    row = catalog[key]
                    labels = [c["label"] for c in row["choices"]] or [row["default"]]
                    print(key, page["group"], row["label"], 0, 1, *labels, sep="\t", file=menu_file)
        exe = root / ("menu.exe" if os.name == "nt" else "menu")
        subprocess.run(["rustc", "--edition=2024", "--test", "harness.rs", "-o", exe], cwd=root, check=True)
        for theme in ("ember", "paper"):
            subprocess.run([exe], cwd=root, check=True, env=dict(os.environ, UNIFIED_MENU_FILE=str(root / "menu.tsv"),
                                                                 LARP_OVERLAY_THEME=theme))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--vodka", type=Path, default=VODKA)
    test_menu(parser.parse_args().vodka)
