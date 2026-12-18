"""Attach one F10 menu to a supported core before compiling it."""
from __future__ import annotations
import argparse
from pathlib import Path

HERE = Path(__file__).resolve().parent


def patch(text, old, replacement):
    if text.count(replacement) == 1:
        return text
    if text.count(old) != 1:
        raise ValueError(f"Unexpected engine version, no unique hook: {old}")
    return text.replace(old, replacement, 1)


def inject(engine, source, check=False, vodka=None):
    if engine not in {"larp", "vodka", "kovak"}:
        raise ValueError(f"Unknown engine {engine}")
    source = Path(source).resolve()
    plan = {}
    if engine == "kovak":
        if __package__:
            from . import kovak
        else:
            import kovak
        gpu = source / "engine/renderer/src"
        hle = source / "engine/services/src"
        plan.update(kovak.install(source, gpu, patch, vodka or kovak.VODKA))
        renderer = gpu / "overlay/unified"
    else:
        gpu = source / "crates/larp-gpu/src"
        hle = source / "crates/larp-hle/src"
        renderer = gpu / ("overlay/vodka" if engine == "larp" else "overlay")

    def read(path):
        return plan[path].decode() if path in plan else path.read_text(encoding="utf-8")
    menu = hle / "settings/menu.rs"
    shared = menu.with_suffix("") / "unified"
    overlay = read(gpu / "overlay.rs")
    if "Setting { selected: bool" not in overlay or "Hints," not in overlay:
        raise ValueError("First install the LarpCity overlay compatibility layer")
    host = "larp" if engine == "larp" else "vodka"
    for name in ("model", "paint", "unified", host):
        dest = shared.with_suffix(".rs") if name == "unified" else shared / ("host.rs" if name == host else name + ".rs")
        text = (HERE / (name + ".rs")).read_text(encoding="utf-8")
        if engine == "kovak":
            text = text.replace("larp_game::", "kovak_game::").replace("larp_gpu::", "kovak_gpu::")
        plan[dest] = text.encode()

    text = menu.read_text(encoding="utf-8")
    marker = "#[derive(Default)]\npub(super) struct Menu {"
    text = patch(text, marker, "mod unified;\n\n" + marker + "\n    unified: Option<unified::Menu>,")
    show = "fn show(s: &mut State) {"
    text = patch(text, show, show + "\n    if unified::enabled() { return unified::show(s); }")
    close = "fn close(s: &mut State) {" if engine != "vodka" else "fn close_with(s: &mut State, sources: u32) {"
    text = patch(text, close, close + "\n    unified::closed(s);")
    poll = """    if s.menu.open && unified::enabled() {
        return unified::poll(s, pressed, held, raw_vks);
    }
"""
    if engine == "larp":
        text = patch(text, "if s.menu.prompt_due && !s.menu.open {",
                     "if s.menu.prompt_due && !s.menu.open && !unified::enabled() {")
        text = patch(text, "if pressed & FIRST_PERSON != 0",
                     "if !(s.menu.open && unified::enabled()) && pressed & FIRST_PERSON != 0")
        hook = "    if !s.menu.open {\n        let snapshot ="
    elif engine == "kovak":
        text = patch(text, "if pressed & FIRST_PERSON != 0",
                     "if !(s.menu.open && unified::enabled()) && pressed & FIRST_PERSON != 0")
        hook = "    if !s.menu.open {\n        if s.menu.swallow"
    else:
        hook = "    // While listening for a rebind, capture"
    text = patch(text, hook, poll + hook)
    plan[menu] = text.encode()

    # Keep the game's own caption and performance counters. The VODKA
    # fork still calls itself "larp" in the upstream caption.
    caption = gpu / "host.rs"
    original, engine_name = {
        "vodka": ("larp", "VODKA"),
        "larp": ("LarpCity {}", "LarpCity {}"),
        "kovak": ("kovak", "Kovak"),
    }[engine]
    plan[caption] = patch(read(caption), 'format!(" | ' + original + ' {fps:',
                          'format!(" | DAYLINE [' + engine_name + '] {fps:').encode()

    # Shared panel geometry and full Unicode coverage for catalogue labels.
    if engine != "larp":  # LarpCity's renderer already calls fit().
        path = renderer.with_suffix(".rs")
        tail = "        candidate.px(w) <= width && candidate.px(h) <= height\n"
        plan[path] = patch(read(path), tail + "    })\n",
                           tail + (HERE / "fit.rs").read_text(encoding="utf-8")).encode()
    paint = renderer / "paint.rs"
    text = read(paint)
    # Face::Logo is a single pre-baked VODKA bitmap regardless of the
    # supplied string. Measure real letters and leave two cells of padding.
    text = patch(text, 'Font(Logo, px(30)).draw(&mut pic, "VODKA", [left, edge(13), mid], Left, p.fg);',
                 '''let mut brand = Font(Body, px(30));
                while brand.1 > 1 && brand.width("DAYLINE") > edge(11) - left {
                    brand.1 -= 1;
                }
                brand.draw(&mut pic, "DAYLINE", [left, edge(11), mid], Left, p.fg);''')
    text = patch(text, "let r = edge(tab.column + 9);", "let r = edge((tab.column + 12).min(panel.columns));")
    text = patch(text, "edge(15), edge(40), mid", "edge(15), edge(spans.get(1).map_or(panel.columns, |tab| tab.column)), mid")
    draw = """body.draw(
                            &mut pic,
                            &value.text,
                            [l + px(12), r - px(12), mid],
                            Left,
                            fg,
                        );"""
    text = patch(text, draw, """if value.text.split(',').any(|token| mouse_key(token).is_some()) {
                            binding_value(&mut pic, look, &value.text,
                                [l + px(12), r - px(12), mid], fg, bg);
                        } else {
                            """ + draw + """
                        }""")
    text = patch(text, "type Rgb = [u8; 3];",
                 "type Rgb = [u8; 3];\n" + (HERE / "mouse.rs").read_text(encoding="utf-8"))
    plan[paint] = text.encode()
    font = renderer / "font.rs"
    text = read(font)
    if "static EXTRA:" not in text:
        hook = "    let (ch, index) = if matches!(face, Face::Logo) {"
        text = patch(text, hook, (HERE / "unicode.rs").read_text(encoding="utf-8") + hook)
        plan[font] = text.encode()

    changed = []
    for path, contents in plan.items():
        if not path.resolve().is_relative_to(source):
            raise ValueError("Unexpected source symlink")
        if not path.exists() or path.read_bytes() != contents:
            changed.append(path)
    if check and changed:
        raise ValueError(f"Missing or modified F10 files: {changed}")
    for path in changed:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(plan[path])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("engine", choices=["vodka", "larp", "kovak"])
    parser.add_argument("source", type=Path)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--vodka", type=Path, help="VODKA source tree for Kovak drawing primitives")
    args = parser.parse_args()
    inject(args.engine, args.source, args.check, args.vodka)
