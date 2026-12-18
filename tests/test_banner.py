"""Regression checks for the top banner, separate from the F10 menu."""
from pathlib import Path
import subprocess
import tempfile
import unittest

from adapters import banner
from scripts import fonts


class BannerTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.tree = Path(temp.name)

    def test_offline_font_covers_every_banner_character(self):
        asset = "crates/larp-gpu/src/overlay/chinese.bin"
        patch = Path(banner.__file__).parent / "renderer/vodka-ui.patch"
        subprocess.run(["git", "apply", f"--include={asset}", str(patch)], cwd=self.tree, check=True)
        atlas = self.tree / asset
        fonts.extend(atlas)
        glyphs = fonts.unpack(atlas.read_bytes())
        text = Path(banner.__file__).with_suffix(".rs").read_text(encoding="utf-8")
        self.assertEqual({c for c in text if ord(c) > 127 and not any(glyphs.get(c, b""))}, set())

    def test_kovak_routes_top_through_the_shared_painter(self):
        src = self.tree / "engine/renderer/src"
        (src / "overlay").mkdir(parents=True)
        (src / "pipeline").mkdir()
        overlay = src / "overlay.rs"
        renderer = src / "overlay/unified.rs"
        pipeline = src / "pipeline/make.rs"
        overlay.write_text("mod unified;\nlet (picture, inset) = if place == Place::Middle\n")
        renderer.write_text("pub(super) fn draw(panel: &Panel, width: u32, height: u32) -> Option<Picture> {\n}\n")
        pipeline.write_text('fn progress_panel(made: u64, of: u64) -> crate::overlay::Panel {\n"Compiling pipelines"\n}\n')
        for _ in range(2):
            banner.apply("kovak", self.tree)
        out = overlay.read_text()
        self.assertLess(out.index("if place == Place::Top"), out.index("super::unified::draw_top("))
        self.assertIn("else if place == Place::Middle", out)
        self.assertEqual(renderer.read_text(encoding="utf-8").count("fn pipeline_banner("), 1)
        self.assertNotIn("Compiling pipelines", pipeline.read_text())
        self.assertIn("crate::overlay::pipeline_banner(made, of,", pipeline.read_text())

    def test_larp_keeps_native_fill_cache_and_locale_fallback(self):
        src = self.tree / "crates/larp-gpu/src"
        (src / "overlay").mkdir(parents=True)
        (src / "pipeline").mkdir()
        (src / "overlay/vodka.rs").touch()
        pipeline = src / "pipeline/make.rs"
        pipeline.write_text("fn progress_panel(made: u64, of: u64, counts: CacheCounts, filled: u16) -> crate::overlay::Panel {\n"
                            '    let title = text("overlay.preparing_pipelines");\n}\n')
        banner.apply("larp", self.tree)
        out = pipeline.read_text()
        self.assertIn('Ok("zh-CN")', out)
        self.assertIn("made, of, filled, Some((counts.loaded, counts.skipped, counts.new))", out)
        self.assertIn('text("overlay.preparing_pipelines")', out)
