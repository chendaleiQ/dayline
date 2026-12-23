"""Dayline's F9 and garage key adapters, independent of the game files."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

from adapters import hotkeys
from scripts import fonts


class HotkeyTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)

    def test_f11_passes_through_the_vodka_advisor_in_dayline(self):
        tree = self.root / 'vodka-source'
        gpu = tree / 'crates/larp-gpu/src/overlay'
        inputs = tree / 'crates/larp-hle/src/modules/gameinput.rs'
        inputs.parent.mkdir(parents=True)
        gpu.mkdir(parents=True)
        (gpu / 'perf.rs').write_text('''// match n % 3 { _ => Size::Off, }
''')
        advisor = gpu / 'advisor_zh.rs'
        advisor.write_text('按 F11 隐藏  |  在 F10 → HDR/特效 → 性能提醒 中关闭')
        inputs.write_text('''use std::sync::atomic::AtomicU8;
static PERF_KEY: AtomicU8 = AtomicU8::new(0x78);
pub(crate) fn set_perf_key(vk: u8) {
    PERF_KEY.store(vk, Ordering::Relaxed);
}
static MENU_KEY: AtomicU8 = AtomicU8::new(0x79);
static FIRST_PERSON_KEY: AtomicU8 = AtomicU8::new(0x76);
pub(crate) fn set_menu_key(vk: u8) {
    MENU_KEY.store(vk, Ordering::Relaxed);
}
pub(crate) fn set_first_person_key(vk: u8) {
    FIRST_PERSON_KEY.store(vk, Ordering::Relaxed);
}
mod mnk {
    pub fn menu_open() -> bool { super::OPEN.load(super::Ordering::Relaxed) }
}
struct Key { virtual_key: u8 }
fn filter(mut keys: Vec<Key>) -> Vec<Key> {
    let key = PERF_KEY.load(Ordering::Relaxed);
    let before = keys.len();
    keys.retain(|k| k.virtual_key != key);
    let was_held = HELD.swap(keys.len() != before, Ordering::Relaxed);
    if keys.len() != before && !was_held {
        PRESSES.fetch_add(1, Ordering::Relaxed);
    }
    keys
}
fn alert_key(_: u8) -> u8 { 0 }
fn route(pad: u8, keys: u8, menu_block: u32) -> (u8, u8, u32) {
    (pad, alert_key(keys), menu_block)
}
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
static OPEN: AtomicBool = AtomicBool::new(true);
static HELD: AtomicBool = AtomicBool::new(false);
static PRESSES: AtomicU32 = AtomicU32::new(0);
fn main() {
    let unified = *DAYLINE_KEYS;
    set_menu_key(0x73);
    set_first_person_key(0);
    set_perf_key(0x7B);
    assert_eq!(MENU_KEY.load(Ordering::Relaxed), if unified { 0x79 } else { 0x73 });
    assert_eq!(FIRST_PERSON_KEY.load(Ordering::Relaxed), if unified { 0x76 } else { 0 });
    let press = || filter(vec![Key { virtual_key: if unified { 0x78 } else { 0x7B } }]);
    assert!(press().is_empty());
    OPEN.store(false, Ordering::Relaxed);
    assert!(press().is_empty());
    assert_eq!(PRESSES.load(Ordering::Relaxed), if unified { 0 } else { 1 });
    filter(vec![]);
    let keys = filter(vec![Key { virtual_key: 0x78 }, Key { virtual_key: 0x7B }]);
    assert_eq!(keys.len(), 1);
    assert_eq!(PRESSES.load(Ordering::Relaxed), if unified { 1 } else { 2 });
    println!("{} {:?}", keys[0].virtual_key, route(5, 122, 42));
}
''')
        for _ in range(2):
            hotkeys.apply('vodka', tree)
        self.assertNotIn('F11', advisor.read_text())
        self.assertEqual(inputs.read_text().count('UNIFIED_MENU_FILE'), 1)
        if shutil.which('rustc'):
            exe = self.root / 'route'
            subprocess.run(['rustc', '--edition', '2021', '-o', exe, inputs], check=True)
            env = os.environ.copy()
            env.pop('UNIFIED_MENU_FILE', None)
            self.assertEqual(subprocess.check_output([exe], env=env, text=True).strip(), '120 (5, 0, 42)')
            env['UNIFIED_MENU_FILE'] = 'menu.tsv'
            self.assertEqual(subprocess.check_output([exe], env=env, text=True).strip(), '123 (5, 122, 42)')

    @unittest.skipUnless(shutil.which('rustc'), 'Rust harness needs rustc')
    def test_kovak_button_pair_must_belong_to_one_routed_pad(self):
        code = hotkeys._kovak_chord('''
const PADS: usize = 2;
const MENU: u32 = 1;
const VIEW: u32 = 2;
#[derive(Clone, Copy)]
struct PadState { buttons: u32 }
impl PadState { fn pressed(self) -> bool { self.buttons != 0 } }
mod menu { pub const TOGGLE: u32 = 1; }
type KeyState = u8;
fn perf_key(keys: Vec<u8>) -> Vec<u8> { keys }
fn menu_input(pad: PadState, mut keys: Vec<KeyState>) -> (u32, bool) {
    let mut held = 0;
    let anything = !keys.is_empty() || pad.pressed();
    (held, anything)
}
fn route(buttons: u32, pads: [Option<PadState>; PADS], hid_ps_pad: Option<PadState>) -> u32 {
        let host_pad = PadState { buttons };
        let keys = Vec::new();
        let (pad, keys) = menu_input(host_pad, perf_key(keys));
        assert!(keys);
        pad
}
fn main() {
    let button = |buttons| Some(PadState { buttons });
    let both = VIEW | MENU;
    assert_eq!(route(both, [button(VIEW), button(MENU)], None), 0);
    assert_eq!(route(both, [button(VIEW), None], button(MENU)), 0);
    assert_eq!(route(VIEW, [None, None], button(both)), 0);
    assert_eq!(route(both, [None, button(both)], None), menu::TOGGLE);
    assert_eq!(route(both, [None, None], button(both)), menu::TOGGLE);
    println!("complete");
}
''')
        exe = self.root / 'chord'
        subprocess.run(['rustc', '--edition', '2021', '-Aunused_mut', '-o', exe, '-'],
                       input=code, text=True, check=True)
        self.assertEqual(subprocess.check_output([exe], text=True).strip(), 'complete')

    def test_hud_glyphs_in_fallback_atlas(self):
        asset = 'crates/larp-gpu/src/overlay/chinese.bin'
        patch = Path(hotkeys.__file__).parent / 'renderer/vodka-ui.patch'
        subprocess.run(['git', 'apply', f'--include={asset}', patch], cwd=self.root, check=True)
        atlas = self.root / asset
        fonts.extend(atlas)
        glyphs = fonts.unpack(atlas.read_bytes())
        text = Path(hotkeys.__file__).read_text()
        labels = {c for c in text if '\u4e00' <= c <= '\u9fff'}
        self.assertIn('存', labels)
        self.assertEqual({c for c in labels if not any(glyphs.get(c, b''))}, set())

    def test_pinned_sources_when_extracted(self):
        # Build/ is not in version control. Work only on temporary copies,
        # before or after the build has installed the adapter.
        root = Path(hotkeys.__file__).resolve().parents[1] / 'build'
        if not all((root / f'{name}-source').is_dir() for name in ('vodka', 'larp', 'kovak')):
            self.skipTest('Run scripts/cores.py to extract pinned engine sources')
        for name in ('vodka', 'larp', 'kovak'):
            tree = self.root / f'{name}-source'
            gpu = 'engine/renderer/src' if name == 'kovak' else 'crates/larp-gpu/src'
            hle = 'engine/services/src' if name == 'kovak' else 'crates/larp-hle/src'
            paths = [f'{gpu}/overlay/perf.rs', f'{hle}/modules/gameinput.rs']
            paths += {'vodka': [f'{gpu}/overlay/advisor_zh.rs'],
                      'kovak': [f'{gpu}/overlay.rs'],
                      'larp': [f'{gpu}/overlay/vodka.rs', f'{hle}/modules/gameinput/mouse.rs']}[name]
            for path in paths:
                (tree / path).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(root / tree.name / path, tree / path)
            hotkeys.apply(name, tree)
            snapshot = [(tree / path).read_bytes() for path in paths]
            hotkeys.apply(name, tree)
            self.assertEqual(snapshot, [(tree / path).read_bytes() for path in paths])
            perf, keys, painter = [s.decode() for s in snapshot[:3]]
            if name == 'vodka':
                for key in ('0x76', '0x78', '0x79'):
                    self.assertIn('if *DAYLINE_KEYS { ' + key + ' }', keys)
                self.assertIn('keys.retain(|k| k.virtual_key != key);', keys)
                self.assertIn('!(*DAYLINE_KEYS && mnk::menu_open())', keys)
                self.assertIn('perf_key(keys, crate::settings::cycle_overlay)', keys)
                perf += (root / tree.name / gpu / 'overlay/hud.rs').read_text()
                perf += (root / tree.name / gpu / 'overlay/hud_rows.rs').read_text()
            else:
                self.assertIn('(0x76, menu::FIRST_PERSON)', keys)
                self.assertIn('(0x79, menu::TOGGLE)', keys)
                self.assertIn('keys.retain(|k| k.virtual_key != F9);', keys)
                visible = 'epoch.load(Ordering::Acquire) != 0' if name == 'larp' else 'shown.load(Ordering::Acquire)'
                self.assertIn(f'super::SLOTS[super::Place::Middle as usize].{visible}', perf)
            small, full = ('Small', 'Medium') if name == 'larp' else ('Simple', 'Full')
            for token in [f'1 => Size::{small}', f'2 => Size::{full}', '_ => Size::Off',
                          '1% 低帧', '最慢帧', '渲染管线', '准备中', 'Band::Bars(bars)']:
                self.assertIn(token, perf)
            if name == 'larp':
                self.assertIn('Pool::Stabilise => "画面稳定"', perf)
                self.assertIn('s.panel(current).fit(s.columns)', perf)
                self.assertIn('corner * super::panels::scale()', painter)
                self.assertIn('VK_F11 */ && !unified_input()', snapshot[3].decode())
            if name == 'kovak':
                self.assertIn('dayline_menu_chord(&pads, hid_ps_pad)', keys)
                self.assertIn('menu_input(host_pad, perf_key(keys), chord)', keys)
                self.assertNotIn('super::super::advisor', perf)
                self.assertIn('dayline_corner(panel, output)?', painter)
                self.assertIn('dayline_corner(&panel, output)?', painter)
                self.assertIn('super::unified::draw_top(panel', painter)
