"""Use the launcher's panel painter for the in-game pipeline banner."""
from pathlib import Path

from adapters.renderer.apply import once, section


def apply(name: str, tree: Path):
    if name == "vodka":
        return  # VODKA already supplies the reference banner and stage labels.
    root, painter = {
        "kovak": ("engine/renderer/src", "unified"),
        "larp": ("crates/larp-gpu/src", "vodka"),
    }[name]
    src = tree / root
    renderer = src / "overlay" / f"{painter}.rs"
    pipeline = src / "pipeline/make.rs"
    ui = renderer.read_text(encoding="utf-8")
    make = pipeline.read_text(encoding="utf-8")
    banner = Path(__file__).with_suffix(".rs").read_text(encoding="utf-8")
    if banner not in ui:
        ui += "\n" + banner

    if name == "larp":
        # Preserve LARP's other locales and its shader-weighted fill value.
        start = "fn progress_panel(made: u64, of: u64, counts: CacheCounts, filled: u16) -> crate::overlay::Panel {"
        make = once(make, start, start + """
    if std::env::var("VODKA_OVERLAY_LANGUAGE").as_deref() == Ok("zh-CN") {
        return crate::overlay::vodka::pipeline_banner(
            made, of, filled, Some((counts.loaded, counts.skipped, counts.new)),
        );
    }""")
    else:
        start = "fn progress_panel(made: u64, of: u64) -> crate::overlay::Panel {"
        old = section(make, start, "\n}")
        new = start + """
    let filled = (u128::from(made) * u128::from(u16::MAX)).checked_div(u128::from(of)).unwrap_or_default();
    crate::overlay::pipeline_banner(made, of, filled as u16, None)"""
        if old != new and '"Compiling pipelines"' not in old:
            raise ValueError("Kovak pipeline banner changed")
        make = once(make, old, new)
        # The F10 painter normally sees Place::Middle only. Route Top through
        # it too, retaining the core's own DPI and back-buffer scaling.
        overlay = src / "overlay.rs"
        out = overlay.read_text(encoding="utf-8")
        out = once(out, "mod unified;", "mod unified;\npub(crate) use unified::pipeline_banner;")
        out = once(out, "let (picture, inset) = if place == Place::Middle", """let (picture, inset) = if place == Place::Top {
                let (dpi, client_height) = crate::host::shown_dpi().unwrap_or((96, height));
                let scale = scale_for(dpi, client_height, height, 100);
                super::unified::draw_top(&panel, width, height, scale, CORNER_INSET)?
            } else if place == Place::Middle""")
        draw = "pub(super) fn draw(panel: &Panel, width: u32, height: u32) -> Option<Picture> {"
        ui = once(ui, draw, """pub(super) fn draw_top(
    panel: &Panel, width: u32, height: u32, scale: f32, inset: u32,
) -> Option<(Picture, u32)> {
    let mut look = Look::corner(scale);
    let (w, h) = size(panel, &look);
    look.scale = scale.min(width as f32 / (w + 2 * inset) as f32)
        .min(height as f32 / (h + 2 * inset) as f32);
    if look.scale < 0.25 { return None; }
    Some((paint::raster(panel, look), look.px(inset)))
}

""" + draw)
        overlay.write_text(out, encoding="utf-8")
    renderer.write_text(ui, encoding="utf-8")
    pipeline.write_text(make, encoding="utf-8")
