"""Build the Dayline companion panel out of the same painter as the in-engine F10."""
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'adapters/menu'))
from kovak import VODKA, section

OUT = ROOT / "build/dayline-panel"
GPU = VODKA / "crates/larp-gpu/src/overlay"


def put(file, data):
    if not file.exists() or file.read_bytes() != data:
        file.write_bytes(data)


def generate():
    OUT.mkdir(parents=True, exist_ok=True)
    source = GPU.with_suffix(".rs").read_text(encoding="utf-8")
    for name in ["font.rs", "native_font.rs", "archivo.bin", "chinese.bin", "paint.rs"]:
        put(OUT / name, (GPU / name).read_bytes())
    # Only the software painter, without any D3D device, engine, or menu input.
    # Each game gets its own panel thread, so a second session can change theme.
    drawing = ("#![allow(dead_code)]\nmod font;\nmod paint;\n"
        + section(source, "pub fn text_columns", "/// A place a panel is drawn")
        + section(source, "/// Logical grid shared", "pub fn palette()")
        + """pub fn palette() -> &'static OverlayPalette {
    if LIGHT.get() { &OverlayPalette::PAPER } else { &OverlayPalette::EMBER }
}
thread_local! {static LIGHT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };}
"""
        + section(source, "fn tone(t: Tone)", "/// The pointer's fractional")
        + section(source, "pub(crate) struct Picture", "/// How a back buffer")
        + """pub(crate) fn render(panel: &Panel, w: u32, h: u32, light: bool) -> Option<Picture> {
    LIGHT.set(light);
    Some(paint::raster(panel, menu_look(panel, w, h)?))
}
""")
    put(OUT / "mod.rs", drawing.encode())


if __name__ == "__main__":
    generate()
