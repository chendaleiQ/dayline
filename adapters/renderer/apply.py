"""Install the VODKA renderer into the pinned LarpCity Rust sources before cargo build."""
from __future__ import annotations

import argparse
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1] / 'build' / 'vodka-source'
GPU = Path("crates/larp-gpu/src")
HLE = Path("crates/larp-hle/src")
UI = GPU / "overlay"
VODKA = UI / "vodka"


def section(source, start, end):
    a = source.index(start)
    return source[a:source.index(end, a)]


def once(source, old, new):
    if source.count(new) == 1:
        return source
    if source.count(old) != 1:
        raise ValueError(f"UI source changed, expected a single {old!r}")
    return source.replace(old, new, 1)


def files(root):
    if root == REPO or not (root / "crates/larp-core/src/i18n.rs").is_file():
        raise ValueError("Expected the LarpCity source directory")
    plan = {}

    def put(path, data):
        path = root / path
        if not path.resolve().is_relative_to(root):
            raise ValueError(f"Path escapes LarpCity tree: {path}")
        plan[path] = data if isinstance(data, bytes) else data.encode()

    def edit(path, *changes):
        src = (root / path).read_text(encoding="utf-8")
        for old, new in changes:
            src = once(src, old, new)
        put(path, src)

    # Reuse the same theme parser, fonts and control painter as the VODKA
    # core. LarpCity owns the data, translated strings, commands and uploads.
    original = (REPO / GPU / "overlay.rs").read_text(encoding="utf-8")
    theme = (section(original, "/// Logical grid shared", "pub(crate) fn accent_rgb")
             + section(original, "fn tone(t: Tone)", "/// The pointer's fractional"))
    theme = once(theme, "Band::Plain => look.row,", "Band::Plain | Band::Selected => look.row,")
    put(UI / "vodka.rs", (HERE / "renderer.rs").read_text(encoding="utf-8") + "\n" + theme)
    for name in ["archivo.bin", "chinese.bin", "NotoSansSC-OFL.txt", "native_font.rs"]:
        put(VODKA / name, (REPO / UI / name).read_bytes())

    # The VODKA fallback atlas only contains glyphs used by its own Chinese
    # strings. Include all LarpCity languages and dynamically generated text.
    font = (REPO / UI / "font.rs").read_text(encoding="utf-8")
    if "static EXTRA:" not in font:
        font = once(font, "    let (ch, index) = if matches!(face, Face::Logo) {",
                    (HERE / "unicode.rs").read_text(encoding="utf-8") +
                    "    let (ch, index) = if matches!(face, Face::Logo) {")
    put(VODKA / "font.rs", font)
    paint = (REPO / UI / "paint.rs").read_text(encoding="utf-8")
    paint = once(paint, "pixels: vec![p.bg;", "rgba: None,\n        pixels: vec![p.bg;")
    paint = once(paint, "            Band::Hints => {",
                 (HERE / "buttons.rs").read_text(encoding="utf-8") + "            Band::Hints => {")
    paint = once(paint, "edge(15), edge(40), mid", "edge(15), edge(spans.get(1).map_or(panel.columns, |tab| tab.column)), mid")
    paint = once(paint, "let r = edge(tab.column + 9);",
                 "let r = edge((tab.column + 12).min(panel.columns));")
    paint = once(paint, "let ink = tone(when.tone);",
                 "if when.text.is_empty() { y += rh; continue; }\n                    let ink = tone(when.tone);")
    put(VODKA / "paint.rs", paint)

    edit("crates/larp-gpu/Cargo.toml", (
        'windows = { workspace = true, features = [',
        'windows-core = "0.62.2"\nwindows = { workspace = true, features = [\n    "Win32_Graphics_DirectWrite",'))
    lock = (root / "Cargo.lock").read_text(encoding="utf-8")
    gpu = section(lock, 'name = "larp-gpu"', '\n[[package]]')
    put("Cargo.lock", lock.replace(gpu, once(gpu, ' "windows",', ' "windows",\n "windows-core",')))
    # A LARP_LANGUAGE override locks the in-game setting. Treat the launcher's
    # chosen language as a default, below the explicit LarpCity preferences.
    edit("crates/larp-core/src/i18n.rs", (
        "std::iter::once_with(system_languages).flatten();",
        'std::env::var("VODKA_OVERLAY_LANGUAGE").ok().into_iter()\n'
        '        .chain(std::iter::once_with(system_languages).flatten());'),
        ("_ => system_languages().into_iter().find_map(|t| find_index(&t)).unwrap_or(ENGLISH),",
         '_ => std::env::var("VODKA_OVERLAY_LANGUAGE").ok().and_then(|t| find_index(&t))\n'
         '            .or_else(|| system_languages().into_iter().find_map(|t| find_index(&t))).unwrap_or(ENGLISH),'))
    variants = section(original, "    /// A setting's name", "    /// A thin row with a line")
    edit(GPU / "overlay.rs",
         ("mod font;", "pub mod vodka;\nmod font;"),
         ("    Selected,\n", "    Selected,\n" + variants),
         ("Band::Plain | Band::Selected => look.row,",
          "Band::Plain | Band::Selected | Band::Setting { .. } | Band::Hints | Band::Progress | Band::Slider { .. } => look.row,"),
         ("Band::Plain | Band::Head => {}",
          "Band::Plain | Band::Head | Band::Setting { .. } | Band::Hints | Band::Progress | Band::Slider { .. } => {}"),
         ("let (picture, inset) = draw_place(place, panel, (width, height), corner_scale(height), system_font)?;",
          "let (picture, inset) = super::vodka::draw(place, panel, width, height, corner_scale(height), CORNER_INSET)\n"
          "                .or_else(|| draw_place(place, panel, (width, height), corner_scale(height), system_font))?;"))
    edit(GPU / "pipeline/make.rs",
         ("band: Band::Plain,\n                spans: vec![\n                    Span { column: 0, text: title.into()",
          "band: Band::Progress,\n                spans: vec![\n                    Span { column: 0, text: title.into()"),
         ("parts: vec![(filled, [120, 170, 255])]", "parts: vec![(filled, crate::overlay::vodka::palette().accent)]"))
    edit(UI / "perf.rs", ("    const GENERATED: [u8; 3] = [132, 204, 148];",
                          "    fn generated() -> [u8; 3] { super::super::vodka::palette().ok }"),
         ("Tone::Rgb(GENERATED)", "Tone::Rgb(generated())"))
    edit(UI / "painted/small.rs", (
        "    let k = scale(height) * panels::scale();",
        """    let k = scale(height) * panels::scale();
    // LarpCity's independent HUD backgrounds are dark, even on Paper.
    let palette = super::super::vodka::palette();
    let readable = |rgb: [u8; 3], fallback| {
        let [r, g, b] = rgb.map(u32::from);
        if 3 * r + 6 * g + b >= 1300 { rgb } else { fallback }
    };
    let fg = readable(palette.fg, O_WHITE);
    let label = readable(palette.fg_muted, O_LABEL);
    let accent = readable(palette.accent, O_CYAN);"""),
        ('(format!("{:.0}", s.fps), 600, O_WHITE)', '(format!("{:.0}", s.fps), 600, fg)'),
        ('("FPS".into(), 400, O_LABEL)', '("FPS".into(), 400, accent)'),
        ('("FG".into(), 400, O_LABEL)', '("FG".into(), 400, label)'),
        ('s.screen_fps), 600, O_CYAN', 's.screen_fps), 600, accent'),
        ('s.frame_ms), 600, O_WHITE', 's.frame_ms), 600, fg'),
        ('("ms".into(), 400, O_LABEL)', '("ms".into(), 400, label)'),
        ('("1%".into(), 400, O_LABEL)', '("1%".into(), 400, label)'),
        ('s.low1_fps), 600, O_WHITE', 's.low1_fps), 600, fg'))
    edit(UI / "painted/canvas.rs",
         ('Face::Plain => "Verdana"', 'Face::Plain => "Segoe UI"'),
         ('Face::Names => "Bahnschrift SemiBold Condensed"', 'Face::Names => "Segoe UI Semibold"'))
    return plan


def apply(root, check=False):
    plan = files(root.resolve())
    changed = {path: content for path, content in plan.items()
               if not path.is_file() or path.read_bytes() != content}
    for path in changed:
        print(path.relative_to(root.resolve()))
    if not check:
        for path, content in changed.items():
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(content)
    return not check or not changed
