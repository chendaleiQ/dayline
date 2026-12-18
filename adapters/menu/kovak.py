"""Add the shared Panel operations and DirectWrite to Kovak's RGB presenter."""
from pathlib import Path

VODKA = Path(__file__).resolve().parents[2] / "build" / "vodka-source"


def section(text, start, end):
    i = text.index(start)
    return text[i:text.index(end, i)]


def install(source, gpu, patch, vodka=VODKA):
    src = vodka / "crates/larp-gpu/src"
    original = (src / "overlay.rs").read_text(encoding="utf-8")
    ui = gpu / "overlay/unified"
    plan = {}
    for name in ("archivo.bin", "chinese.bin", "NotoSansSC-OFL.txt", "native_font.rs", "font.rs"):
        plan[ui / name] = (src / "overlay" / name).read_bytes()
    paint = (src / "overlay/paint.rs").read_text(encoding="utf-8")
    plan[ui / "paint.rs"] = patch(paint, "Band::Plain =>", "Band::Selected | Band::Plain =>").encode()
    theme = (section(original, "pub fn text_columns", "/// The colour of a span")
             + section(original, "/// Logical grid shared", "pub(crate) fn accent_rgb")
             + section(original, "fn tone(t: Tone)", "/// The pointer's fractional"))
    theme = patch(theme, "Band::Plain => look.row,", "Band::Plain | Band::Selected => look.row,")
    bridge = """mod font;
mod paint;
use super::{Band, Panel, Picture, Tone};
use std::sync::OnceLock;

pub(super) fn draw(panel: &Panel, width: u32, height: u32) -> Option<Picture> {
    Some(paint::raster(panel, menu_look(panel, width, height)?))
}

"""
    plan[ui.with_suffix(".rs")] = (bridge + theme).encode()

    def edit(path, *changes):
        text = path.read_text(encoding="utf-8")
        for old, new in changes:
            text = patch(text, old, new)
        plan[path] = text.encode()

    variants = section(original, "    /// A setting's name", "    /// A menu row with an inline track")
    # Keep other presenters and their sizing intact. Only the shared F10 pages
    # contain Hints, including the error page for missing session files.
    old = """            let look = look_of(&panel)?;
            let picture = raster(&panel, look);
            let inset = if place == Place::Middle { 0 } else { look.px(CORNER_INSET) };"""
    new = """            let (picture, inset) = if place == Place::Middle
                && panel.rows.iter().any(|r| matches!(r.band, super::Band::Hints))
            {
                (super::unified::draw(&panel, width, height)?, 0)
            } else {
                let look = look_of(&panel)?;
                (raster(&panel, look), if place == Place::Middle { 0 } else { look.px(CORNER_INSET) })
            };"""
    extra = "Band::Setting { .. } | Band::Progress | Band::Hints | "
    edit(gpu / "overlay.rs",
         ("mod font;", "mod unified;\nmod font;"),
         ("    Selected,\n", "    Selected,\n" + variants),
         ("Band::Plain | Band::Selected | Band::Slider", extra + "Band::Plain | Band::Selected | Band::Slider"),
         ("Band::Plain | Band::Head | Band::Slider", extra + "Band::Plain | Band::Head | Band::Slider"),
         (old, new))
    edit(gpu.parent / "Cargo.toml",
         ('windows = { workspace = true, features = [',
          'windows-core.workspace = true\nwindows = { workspace = true, features = [\n    "Win32_Graphics_DirectWrite",'),
         ('windows-sys = { workspace = true, features = [',
          'windows-sys = { workspace = true, features = ["Win32_Graphics_Gdi", '))
    manifest = source / "Cargo.lock"
    lock = manifest.read_text(encoding="utf-8")
    package = section(lock, 'name = "kovak-gpu"', '\n[[package]]')
    plan[manifest] = lock.replace(package, patch(package, ' "windows",', ' "windows",\n "windows-core",')).encode()
    return plan
