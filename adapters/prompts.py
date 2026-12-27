"""Share LarpCity's vector keycaps with Kovak, and complete keyboard labels across
all three source-built engines.

Read two files from the pinned Git object for Kovak, even if LarpCity has not
been built yet. VODKA 0.9.2+ ships its own vector prompts module. Never
substitute another engine's input routing, movie detection or device switching.
Fail on upstream layout changes instead of silently losing icons.
"""
from pathlib import Path
import subprocess


def replace(text, old, new):
    if text.count(old) != 1:
        raise ValueError(f"Prompt adapter needs review: expected one {old!r}")
    return text.replace(old, new, 1)


def section(text, start, end):
    if text.count(start) != 1 or text.count(end) != 1:
        raise ValueError(f"Prompt adapter needs review: {start} .. {end}")
    return text[text.index(start):text.index(end, text.index(start))]


# The legacy engines leave out mouse-look axes. LarpCity explicitly declares
# an empty axis. Complete only the on-foot table, never the driving subset.
AXES = """    use PadControl as C;
    let mut keys = keys;
    for axis in [C::RightStickUp, C::RightStickDown, C::RightStickLeft, C::RightStickRight] {
        if !keys.iter().any(|(control, _)| *control == axis) {
            keys.push((axis, Vec::new()));
        }
    }
    BOUND_KEYS.set(keys).is_ok()"""

KEYPAD = """        0x60..=0x69 => [
            "Num0", "Num1", "Num2", "Num3", "Num4", "Num5", "Num6", "Num7", "Num8", "Num9",
        ][usize::from(virtual_key - 0x60)],
"""

EXTRA_KEYS = r"""        0x6A => "Num*",
        0x6B => "Num+",
        0x6D => "Num-",
        0x6E => "Num.",
        0x6F => "Num/",
        0xBA => ";",
        0xBB => "=",
        0xBC => ",",
        0xBD => "-",
        0xBE => ".",
        0xBF => "/",
        0xC0 => "`",
        0xDB => "[",
        0xDC | 0xE2 => "\\",
        0xDD => "]",
        0xDE => "'",
"""

TEST = """
    #[test]
    fn dayline_keyboard_labels_cover_keypad_and_punctuation() {
        for key in (0x60..=0x6f).filter(|k| *k != 0x6c)
            .chain(0xba..=0xc0).chain(0xdb..=0xde).chain([0xe2]) {
            assert!(key_label(key).is_some(), "{key:#x}");
        }
        assert_eq!(key_label(0x60), Some("Num0"));
        assert_eq!(key_label(0x69), Some("Num9"));
        assert_eq!(key_label(0xbd), Some("-"));
    }
"""


def port(text, source):
    # Use the same GFx coordinate system and control numbers in every core.
    markers = ("const ICONS:", "const CELL_TWIPS:")
    if section(text, *markers) != section(source, *markers):
        raise ValueError("Control numbering changed")
    text = replace(text, "mod playstation;", "mod mouse_icons;\nmod playstation;")
    text = replace(text, "    BOUND_KEYS.set(keys).is_ok()", AXES)
    end = "/// The key cap: a rounded square"
    text = replace(text, section(text, "fn input_labels(", end),
                   section(source, "#[cfg(test)]\nfn input_labels(", end))
    # LarpCity draws Space as a vector glyph, independent of the font.
    cap_doc = "/// `movie` with each known icon drawn as a key cap"
    text = replace(text, cap_doc, section(source, "fn space_symbol()", cap_doc) + cap_doc)
    markers = ("pub(crate) fn key_caps(", "/// The start of the class name of each icon")
    text = replace(text, section(text, *markers), section(source, *markers))
    # Bring across the matching upstream rendering tests. Keep the old
    # engine's driving and literal-key tests on the very same rendering path.
    markers = ("    fn bound_keys_name_each_control_by_its_first_key_with_a_label()", "    fn line(x: i32, y: i32)")
    text = replace(text, section(text, *markers), section(source, *markers))
    text = replace(text, "draw_key_caps, labels_for};", "key_caps_with_bound};")
    for keys, glyph in (("normal", "&square"), ("bindings", "glyph")):
        text = replace(text, f"draw_key_caps(&own, {glyph}, &|c| labels_for(Some(&{keys}), c))",
                      f"key_caps_with_bound(&own, Some(&{keys}), {glyph})")
    first = "    #[test]\n    fn all_five_mouse_buttons_render_as_pink_vector_icons"
    tests = source[source.index(first):source.rindex("\n}")]
    if "fn multi_control_with_unbound_member_keeps_original_picture" not in tests:
        raise ValueError("Incomplete LarpCity prompt tests")
    return replace(text, "mod tests {", "mod tests {\n" + tests + "\n")


def apply(name: str, tree: Path, repo: Path, revision: str):
    game = tree / ("engine/title/src" if name == "kovak" else "crates/larp-game/src")
    path = game / "prompts.rs"
    text = path.read_text(encoding="utf-8")
    if name == "kovak":
        def upstream(file):
            return subprocess.check_output(
                ["git", "-C", str(repo), "show", f"{revision}:crates/larp-game/src/{file}"],
                encoding="utf-8").replace("larp_formats::", "kovak_formats::")
        text = port(text, upstream("prompts.rs"))
        if "draw_key_caps(" in text:
            raise ValueError(f"{name} still calls the replaced keycap renderer")
        (game / "prompts/mouse_icons.rs").write_text(upstream("prompts/mouse_icons.rs"), encoding="utf-8")
        hook = game / "prompts/hook.rs"
        original = """super::draw_key_caps(original, &glyph, &|controls| {
            super::labels_for(Some(bound), controls)
        }).ok()"""
        hook.write_text(replace(hook.read_text(encoding="utf-8"), original,
                                "super::key_caps_with_bound(original, Some(bound), &glyph).ok()"), encoding="utf-8")
    if name == "vodka":
        # Upstream 0.9.2 only pulls `tracing` under cfg(windows), breaking host Linux unit tests.
        text = replace(text,
                       '    if !renames.is_empty() {\n        let kept: Vec<String>',
                       '    #[cfg(windows)]\n    if !renames.is_empty() {\n        let kept: Vec<String>')
    key = '        0x70 => "F1",'
    text = replace(text, key, (KEYPAD if name == "larp" else "") + EXTRA_KEYS + key)
    text = replace(text, "mod tests {", "mod tests {\n" + TEST)
    path.write_text(text, encoding="utf-8")
