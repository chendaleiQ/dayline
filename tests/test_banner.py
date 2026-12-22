"""Regression checks for the top banner, separate from the F10 menu."""
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

from adapters import banner
from scripts import fonts


QUEUE = """        let mut batch_from = FINISHED.load(Ordering::Relaxed);
            let waiting = WAITING.load(Ordering::Relaxed);
                    batch_from = FINISHED.load(Ordering::Relaxed);
"""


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
        # VODKA renders memory pressure in addition to the shared cache rows.
        panel = patch.read_text(encoding="utf-8").split("+fn dayline_panel(", 1)[1].split("\ndiff --git ", 1)[0]
        self.assertIn("正在回收缓存", panel)
        self.assertIn("{slots}/{ceiling}", panel)
        text += panel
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
        pipeline.write_text(QUEUE + """        let mut shown: Option<(u64, u64)> = None;
            if visible && shown != Some((made, of)) {
                shown = Some((made, of));
                crate::overlay::show_at_top(progress_panel(made, of));
            }
fn progress_panel(made: u64, of: u64) -> crate::overlay::Panel {
"Compiling pipelines"
}
""")
        for _ in range(2):
            banner.apply("kovak", self.tree)
        out = overlay.read_text()
        self.assertLess(out.index("if place == Place::Top"), out.index("super::unified::draw_top("))
        self.assertIn("else if place == Place::Middle", out)
        self.assertEqual(renderer.read_text(encoding="utf-8").count("fn pipeline_banner("), 1)
        self.assertNotIn("Compiling pipelines", pipeline.read_text())
        make = pipeline.read_text()
        self.assertIn("crate::overlay::pipeline_banner(made, of, filled as u16, cache)", make)
        self.assertIn("shown != Some((made, of, cache))", make)
        self.assertIn("cache_from = cache_totals;", make)
        for counter in ("LOADED", "PASSED_OVER", "MADE"):
            self.assertEqual(make.count(f"super::blobs::{counter}.load("), 1)

    def test_vodka_preserves_stage_and_pressure_and_resets_counts_per_batch(self):
        src = self.tree / "crates/larp-gpu/src"
        (src / "pipeline").mkdir(parents=True)
        overlay = src / "overlay.rs"
        overlay.touch()
        pipeline = src / "pipeline/make.rs"
        pipeline.write_text(QUEUE + """            let counts = ProgressCounts::sample();
            let text = window.tick(counts, waiting, of, listing);
            let state = (text, made, of, pressure);
                crate::overlay::show_at_top(dayline_panel(text, made, of, pressure));
if zh { "渲染管线" } else { "Pipelines" }
""", encoding="utf-8")
        for _ in range(2):
            banner.apply("vodka", self.tree)
        make = pipeline.read_text(encoding="utf-8")
        self.assertEqual(make.count("ProgressCounts::sample()"), 1)
        self.assertIn("window.tick(counts, waiting, of, listing)", make)
        self.assertIn("dayline_panel(text, made, of, pressure)", make)
        self.assertIn("(baseline.loads, baseline.passes, baseline.makes)", make)
        self.assertIn("(counts.loads, counts.passes, counts.makes)", make)
        self.assertIn("cache_from = cache_totals;", make)
        self.assertIn("text.meter && of != 0 && crate::overlay::simplified_chinese()", make)
        self.assertIn("pipeline_cache_rows(&mut panel, cache)", make)
        self.assertEqual(overlay.read_text(encoding="utf-8").count("fn pipeline_cache_rows("), 1)
        self.assertIn('if zh { "队列进度" } else { "Pipelines" }', make)

    def test_larp_keeps_native_fill_cache_and_locale_fallback(self):
        src = self.tree / "crates/larp-gpu/src"
        (src / "overlay").mkdir(parents=True)
        (src / "pipeline").mkdir()
        (src / "overlay/vodka.rs").touch()
        pipeline = src / "pipeline/make.rs"
        pipeline.write_text("if (hold || of >= SHOWN_FROM) && shown != Some((made, of, counts, filled)) {\n"
                            "fn progress_panel(made: u64, of: u64, counts: CacheCounts, filled: u16) -> crate::overlay::Panel {\n"
                            '    let title = text("overlay.preparing_pipelines");\n}\n')
        banner.apply("larp", self.tree)
        out = pipeline.read_text()
        self.assertIn("if !*HIDE && (hold", out)
        self.assertIn('Ok("zh-CN")', out)
        self.assertIn("made, of, filled, (counts.loaded, counts.skipped, counts.new)", out)
        self.assertIn('text("overlay.preparing_pipelines")', out)

    @unittest.skipUnless(shutil.which("rustc"), "Rust toolchain required for panel rendering")
    def test_real_banner_displays_queue_separately_from_blob_counts(self):
        # Exercise the actual renderer without starting a D3D device.
        source = self.tree / "banner_test.rs"
        runner = self.tree / "banner_test"
        source.write_text("""
#![allow(dead_code)]
mod overlay {
    pub enum Tone { Text, Value }
    pub enum Band { Plain, Progress, Meter { parts: Vec<(u16, u8)>, mark: Option<u8>, thick: u8 } }
    pub struct Span { pub column: u16, pub text: String, pub tone: Tone }
    pub struct Row { pub band: Band, pub spans: Vec<Span> }
    pub struct Panel { pub columns: u16, pub rows: Vec<Row> }
    pub mod ui {
        use super::{Band, Panel, Tone};
        struct Palette { accent: u8 }
        fn palette() -> Palette { Palette { accent: 1 } }
        fn text_columns(s: &str) -> u16 { s.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum() }
""" + Path(banner.__file__).with_suffix(".rs").read_text(encoding="utf-8") + """
    }
}
fn main() {
    use overlay::{Band, ui::pipeline_banner};
    let empty = pipeline_banner(0, 0, 0, (0, 0, 0));
    assert_eq!(empty.rows.len(), 1);
    let warm = pipeline_banner(99, 100, 12345, (12, 87, 0));
    assert_eq!(warm.rows[0].spans[0].text, "正在准备渲染管线…");
    assert_eq!(warm.rows[1].spans[0].text, "队列进度");
    assert_eq!(warm.rows[1].spans[1].text, "99 / 100");
    assert!(matches!(&warm.rows[2].band, Band::Meter { parts, .. } if parts[0].0 == 12345));
    assert_eq!(warm.rows[3].spans[0].text, "复用 99  新建 0");
    assert_eq!(warm.rows[4].spans[0].text, "复用明细  加载 12  跳过 87");
    let mixed = pipeline_banner(100, 100, u16::MAX, (12, 83, 5));
    assert_eq!(mixed.rows[3].spans[0].text, "复用 95  新建 5");
}
""", encoding="utf-8")
        subprocess.run(["rustc", "--edition=2021", source, "-o", runner], check=True)
        subprocess.run([runner], check=True)
