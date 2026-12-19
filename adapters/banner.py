"""Use the launcher's panel painter for the in-game pipeline banner."""
from pathlib import Path

from adapters.renderer.apply import once, section


def batch_counts(make: str, vodka: bool) -> str:
    # Use the same reset point as the queue counter. The blobs counters are
    # process-wide, so a second batch must not repeat the first one's totals.
    start = "        let mut batch_from = FINISHED.load(Ordering::Relaxed);"
    reset = "                    batch_from = FINISHED.load(Ordering::Relaxed);"
    sample = "            let waiting = WAITING.load(Ordering::Relaxed);"
    if vodka:
        initial = "(baseline.loads, baseline.passes, baseline.makes)"
        read = """let totals = ProgressCounts::sample();
            let cache_totals = (totals.loads, totals.passes, totals.makes);"""
        make = once(make, "window.tick(ProgressCounts::sample(), waiting,", "window.tick(totals, waiting,")
    else:
        initial = "(0u64, 0u64, 0u64)"
        read = """let cache_totals = (
                super::blobs::LOADED.load(Ordering::Relaxed),
                super::blobs::PASSED_OVER.load(Ordering::Relaxed),
                super::blobs::MADE.load(Ordering::Relaxed),
            );"""
    make = once(make, start, start + f"\n        let mut cache_from = {initial};")
    make = once(make, reset, reset + "\n                    cache_from = cache_totals;")
    return once(make, sample, sample + f"""
            {read}
            let cache = (
                cache_totals.0.saturating_sub(cache_from.0),
                cache_totals.1.saturating_sub(cache_from.1),
                cache_totals.2.saturating_sub(cache_from.2),
            );""")


def apply(name: str, tree: Path):
    banner = Path(__file__).with_suffix(".rs").read_text(encoding="utf-8")
    if name == "vodka":
        # Keep native shader activity, memory pressure and non-Chinese text.
        src = tree / "crates/larp-gpu/src"
        overlay = src / "overlay.rs"
        ui = overlay.read_text(encoding="utf-8")
        rows = banner[:banner.index("// Keep the core")]
        pipeline = src / "pipeline/make.rs"
        make = batch_counts(pipeline.read_text(encoding="utf-8"), vodka=True)
        make = once(make, 'if zh { "渲染管线" } else { "Pipelines" }',
                    'if zh { "队列进度" } else { "Pipelines" }')
        make = once(make, "let state = (text, made, of, pressure);",
                    "let state = (text, made, of, pressure, cache);")
        make = once(make, "crate::overlay::show_at_top(progress_panel(text, made, of, pressure));",
                    """let mut panel = progress_panel(text, made, of, pressure);
                if text.meter && of != 0 && crate::overlay::simplified_chinese() {
                    crate::overlay::pipeline_cache_rows(&mut panel, cache);
                }
                crate::overlay::show_at_top(panel);""")
        if rows not in ui:
            overlay.write_text(ui + "\n" + rows, encoding="utf-8")
        pipeline.write_text(make, encoding="utf-8")
        return
    root, painter = {
        "kovak": ("engine/renderer/src", "unified"),
        "larp": ("crates/larp-gpu/src", "vodka"),
    }[name]
    src = tree / root
    renderer = src / "overlay" / f"{painter}.rs"
    pipeline = src / "pipeline/make.rs"
    ui = renderer.read_text(encoding="utf-8")
    make = pipeline.read_text(encoding="utf-8")
    if banner not in ui:
        ui += "\n" + banner

    if name == "larp":
        # Suppress only presentation, not the startup hold or worker completion.
        gate = "if (hold || of >= SHOWN_FROM) && shown != Some((made, of, counts, filled)) {"
        make = once(make, gate, 'static HIDE: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| '
                    'std::env::var("UNIFIED_HIDE_PIPELINE_BANNER").as_deref() == Ok("1"));\n            '
                    + gate.replace('if (hold', 'if !*HIDE && (hold'))
        # Preserve LARP's other locales and its shader-weighted fill value.
        start = "fn progress_panel(made: u64, of: u64, counts: CacheCounts, filled: u16) -> crate::overlay::Panel {"
        make = once(make, start, start + """
    if std::env::var("VODKA_OVERLAY_LANGUAGE").as_deref() == Ok("zh-CN") {
        return crate::overlay::vodka::pipeline_banner(
            made, of, filled, (counts.loaded, counts.skipped, counts.new),
        );
    }""")
    else:
        make = batch_counts(make, vodka=False)
        make = once(make, "let mut shown: Option<(u64, u64)> = None;", "let mut shown = None;")
        make = once(make, """if visible && shown != Some((made, of)) {
                shown = Some((made, of));
                crate::overlay::show_at_top(progress_panel(made, of));""",
                    """if visible && shown != Some((made, of, cache)) {
                shown = Some((made, of, cache));
                crate::overlay::show_at_top(progress_panel(made, of, cache));""")
        start = "fn progress_panel(made: u64, of: u64"
        old = section(make, start, "\n}")
        new = start + """, cache: (u64, u64, u64)) -> crate::overlay::Panel {
    let filled = (u128::from(made) * u128::from(u16::MAX)).checked_div(u128::from(of)).unwrap_or_default();
    crate::overlay::pipeline_banner(made, of, filled as u16, cache)"""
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
