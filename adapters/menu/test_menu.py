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


def menu_tables(root, core, pages, catalog):
    # Mirror model::menu for the default profile. Preserve the launcher indices,
    # including unsupported choices, in both the label and native tables.
    with ((root / "quick.tsv").open("w", encoding="utf-8") as menu,
          (root / "quick-help.tsv").open("w", encoding="utf-8") as help_file,
          (root / "quick-native.tsv").open("w", encoding="utf-8") as native):
        for page in pages:
            for key in page["items"]:
                row = catalog[key]
                mapping = row[core]
                current = row["default"]
                print(key, row["description"].replace("\n", " "), sep="\t", file=help_file)
                if row["kind"] == "key":
                    value = current.split(",")[0].strip() if mapping.get("single") else current
                    labels, index = [value or "未绑定"], 0
                    name = "@" + mapping["key"]
                    raw = []
                else:
                    labels = [c["label"] for c in row["choices"]]
                    choices = [c["value"] for c in row["choices"]]
                    index = choices.index(current)
                    if mapping["file"] == "settings":
                        name = mapping["key"]
                    elif key in ("sensitivity", "invert_y", "display_mode", "first_person"):
                        name = "$control"
                    else:
                        name = "-"
                    values = mapping.get("values")
                    raw = [v if v == "default" or values is None else values.get(v, "!") for v in choices]
                print(key, name, *raw, sep="\t", file=native)
                print(key, page["group"], row["label"], index, int(name != "-"), *labels, sep="\t", file=menu)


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
        shutil.copytree(vodka / menu.with_suffix(""), root / menu.with_suffix(""))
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
        drawing += (HERE / "compositor_test.rs").read_text(encoding="utf-8")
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
pub fn bind(name: &str, _: Option<u8>) -> bool { matches!(name, "jump" | "X") }
pub fn control(id: &str, raw: &str, apply: bool) -> bool {
    let valid = match id {
        "sensitivity" => raw == "default" || raw.parse::<f32>().is_ok_and(|v| v > 0.0),
        "invert_y" => matches!(raw, "default" | "0" | "1"),
        "first_person" => env!("DAYLINE_CORE") == "larp" && matches!(raw, "default" | "off" | "on"),
        "display_mode" => env!("DAYLINE_CORE") == "larp" && matches!(raw, "default" | "windowed" | "borderless"),
        _ => false,
    };
    if valid && apply {
        *crate::CONTROL.lock().unwrap() = Some((id.to_owned(), raw.to_owned()));
    }
    valid
}
""", encoding="utf-8")
        shutil.copyfile(HERE / "harness.rs", root / "harness.rs")
        # Compile the pinned setting definitions themselves. The mocks above
        # stand in for device callbacks, never for choice text or timing.
        catalog = {row["id"]: row for row in json.loads((HERE.parents[1] / "catalog.json").read_text(encoding="utf-8"))}
        pages = json.loads((HERE.parent / "quick-menu.json").read_text(encoding="utf-8"))
        exe = root / ("menu.exe" if os.name == "nt" else "menu")
        for core, settings in {
            "vodka": vodka / "crates/larp-game/src/settings.rs",
            "larp": VODKA.parent / "larp-source/crates/larp-game/src/settings.rs",
            "kovak": VODKA.parent / "kovak-source/engine/title/src/settings.rs",
        }.items():
            menu_tables(root, core, pages, catalog)
            # Build as a library so the upstream's unrelated cfg(test) modules
            # (including locale checks requiring larp_core) stay out of this harness.
            subprocess.run(["rustc", "--edition=2024", "--crate-type=rlib", settings.resolve(),
                            "-o", "libsettings.rlib"], cwd=root, check=True)
            subprocess.run(["rustc", "--edition=2024", "--test", "harness.rs",
                            "--extern", "settings=libsettings.rlib", "-o", exe], cwd=root,
                           env=dict(os.environ, DAYLINE_CORE=core), check=True)
            for theme in ("ember", "paper"):
                subprocess.run([exe], cwd=root, check=True,
                               env=dict(os.environ, UNIFIED_MENU_FILE=str(root / "menu.tsv"), LARP_OVERLAY_THEME=theme))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--vodka", type=Path, default=VODKA)
    test_menu(parser.parse_args().vodka)
