"""Use one Dayline F9 layout while retaining each core's own samples."""

from pathlib import Path

from .renderer.apply import once, section

RENDERER = Path(__file__).parent / "renderer"


def _session():
    return '''
    fn zh() -> bool {
        static DAYLINE: std::sync::LazyLock<bool> =
            std::sync::LazyLock::new(|| std::env::var_os("UNIFIED_MENU_FILE").is_some());
        *DAYLINE
    }

'''


def _kovak_chord(keys):
    # Match VODKA's same-pad rule. Keep chord edges and release suppression
    # in the existing settings poll, exactly as for keyboard F10.
    poll = 'fn menu_input(pad: PadState, mut keys: Vec<KeyState>)'
    keys = once(keys, poll, '''fn dayline_menu_chord(pads: &[Option<PadState>; PADS], hid: Option<PadState>) -> bool {
    pads.iter().chain([&hid]).flatten().any(|pad| pad.buttons & (VIEW | MENU) == (VIEW | MENU))
}

fn menu_input(pad: PadState, mut keys: Vec<KeyState>, chord: bool)''')
    active = '    let anything = !keys.is_empty() || pad.pressed();'
    keys = once(keys, active, '''    if chord {
        held |= menu::TOGGLE;
    }
''' + active)
    return once(keys, '        let (pad, keys) = menu_input(host_pad, perf_key(keys));',
                '''        let chord = host_pad.buttons & (VIEW | MENU) == (VIEW | MENU)
            && dayline_menu_chord(&pads, hid_ps_pad);
        let (pad, keys) = menu_input(host_pad, perf_key(keys), chord);''')


def _kovak(perf, ref):
    # Both forks sample the same figures. Share the reference's column
    # measurements and rows, but leave Kovak's Frame Warp state machine and
    # its sampler, worker and presentation counters in place.
    begin = '    fn right(text: impl Into<String>, tone: Tone)'
    end = '    /// Formats 1–2 compact Reflex'
    rows = ref + '\n' + (RENDERER / 'kovak_panel.rs').read_text(encoding='utf-8')
    if 'advisor' in rows:
        raise ValueError('Kovak has no VODKA advisor')
    if 'use super::super::unified::text_columns;' in perf:
        return perf
    old = section(perf, begin, end)
    return once(perf, old, '    use super::super::unified::text_columns;\n' + _session() + rows)


def _kovak_painter(code):
    # Cover both the background sampler's upload and inline rendering.
    anchor = '    pub(super) fn prepare_corner(panel: &Panel, output: Output) -> Option<Prepared> {'
    code = once(code, anchor, '''    fn dayline_corner(panel: &Panel, output: Output) -> Option<(Picture, u32)> {
        let (dpi, client_height) = crate::host::shown_dpi().unwrap_or((96, output.height));
        let scale = scale_for(dpi, client_height, output.height, output.panel_percent.unwrap_or(100));
        super::unified::draw_top(panel, output.width, output.height, scale, CORNER_INSET)
    }

''' + anchor)
    code = once(code, '''        let look = corner_look(panel, output)?;
        let picture = raster(panel, look);
        prepare(host, &picture, format, texel(format)?, look.px(CORNER_INSET))''',
                '''        let (picture, inset) = dayline_corner(panel, output)?;
        prepare(host, &picture, format, texel(format)?, inset)''')
    return once(code, 'let (picture, inset) = if place == Place::Top {',
                '''let (picture, inset) = if place == Place::Corner {
                dayline_corner(&panel, output)?
            } else if place == Place::Top {''')


def _larp(perf, ref):
    # Do not run the independent strip painter alongside the full sampler.
    # Recheck under its lock so a concurrent F9 press cannot reopen a panel.
    perf = once(perf, '        if size == Size::Small {', '        if size == Size::Small && !zh() {')
    perf = once(perf, '        if Size::of(t) != Size::Medium {', '''        let current = Size::of(t);
        if current == Size::Off || (current == Size::Small && !zh()) {''')
    perf = once(perf, 'let panel = s.panel().fit(s.columns);',
                'let panel = s.panel(current).fit(s.columns);')
    perf = once(perf, '        fn panel(&self) -> Panel {', '        fn panel(&self, current: Size) -> Panel {')
    perf = once(perf, '            for &ms in self.times.iter().rev() {',
                '            for &ms in self.minute.iter().rev() {')
    head = '            let mut rows = vec![Row { band: Band::Head, spans: head }];'
    perf = once(perf, head, head + '''
            if current == Size::Small {
                use super::super::panels::{Part, shows};
                if shows(Part::SmallDetail) {
                    let low = super::frame_lows(self.minute.iter().copied());
                    rows.push(match low {
                        Some([one, _, _]) => line("1% low", rate_and_time(one), Tone::Value),
                        None => line("1% low", "-", Tone::Dim),
                    });
                } else {
                    rows[0].spans.retain(|s| !s.text.ends_with(" ms"));
                }
                return Panel { columns: COLUMNS, rows };
            }''')

    # Keep the native physical RAM/commit and VRAM-budget breakdown. Only
    # Dayline supplies the shared Chinese names; standalone keeps its locale.
    names = section(ref, '    fn chinese_label(', '    // Keep the upstream Frame Warp')
    pools = section(ref, '    fn pool_name(', '    /// A row of a label')
    sharpen = '            Pool::Sharpen => "锐化",'
    pools = once(pools, sharpen, sharpen + '\n            Pool::Stabilise => "画面稳定",')
    progress = ref[ref.index('    fn pipeline_progress('):]
    helpers = _session() + names + pools + progress + '''
    fn text_columns(value: &str) -> u16 {
        larp_core::i18n::display_width(value).min(usize::from(u16::MAX)) as u16
    }

    fn dayline_label(key: &str) -> &str {
        if !zh() { return larp_core::i18n::text(key); }
        match key {
            "perf.1pct_low" => chinese_label("1% low"),
            "perf.01pct_low" => chinese_label("0.1% low"),
            "perf.longest" => chinese_label("longest"),
            "perf.shared" => chinese_label("shared"),
            "perf.pipelines" => chinese_label("pipelines"),
            "perf.heaps_free" => chinese_label("heaps' free space"),
            "perf.unnamed_vram" => chinese_label("named by no pool"),
            "perf.smaller_pools" => chinese_label("the smaller ones"),
            "perf.vram_target" => "显存目标",
            "perf.budget_left" => "剩余显存预算",
            _ => larp_core::i18n::text(key),
        }
    }

'''
    perf = perf.replace('larp_core::i18n::text("perf.', 'dayline_label("perf.')
    perf = once(perf, 'rows.push(line(larp_core::i18n::text(key), "-", Tone::Dim));',
                'rows.push(line(dayline_label(key), "-", Tone::Dim));')
    line = '    fn line(label: &str, value: impl Into<String>, tone: Tone) -> Row {'
    perf = once(perf, '    /// A row of a label at the left', helpers + '    /// A row of a label at the left')
    perf = once(perf, line, line + '''
        let label = match label {
            "RAM" if zh() => "系统内存",
            "Commit" if zh() => "已提交",
            _ if zh() => chinese_label(label),
            _ => label,
        };''')
    perf = once(perf, '(p.name(), bytes, colour(p))', '(pool_name(p), bytes, colour(p))')
    perf = once(perf, 'format!("{busy}  {copied:.0} MB/frame"),',
                'if zh() { format!("{busy}  {copied:.0} MB/帧") } else { format!("{busy}  {copied:.0} MB/frame") },')
    return once(perf, '            if waiting > 0 {\n                let queued =',
                '''            if waiting > 0 && zh() {
                rows.push(pipeline_progress(making, waiting));
            } else if waiting > 0 {
                let queued =''')


def _larp_painter(code):
    code = once(code, '            let mut look = Look::corner(corner);',
                '''            let corner = if place == Place::Corner { corner * super::panels::scale() } else { corner };
            let mut look = Look::corner(corner);''')
    return code


def apply(name, tree):
    if name not in ('vodka', 'larp', 'kovak'):
        raise ValueError(name)
    gpu = tree / ('engine/renderer/src' if name == 'kovak' else 'crates/larp-gpu/src')
    hle = tree / ('engine/services/src' if name == 'kovak' else 'crates/larp-hle/src')
    inputs = hle / 'modules/gameinput.rs'
    perf = gpu / 'overlay/perf.rs'
    source = perf.read_text(encoding='utf-8')
    keys = inputs.read_text(encoding='utf-8')
    if name == 'vodka':
        # VODKA 0.9 makes all three keys configurable. Pin them at the
        # setters, before the advisor and mouse bindings see their values.
        if ('static PERF_KEY: AtomicU8 = AtomicU8::new(0x78);' not in keys
                or 'keys.retain(|k| k.virtual_key != key);' not in keys):
            raise ValueError('Unexpected VODKA performance key handling')
        for action, vk in [('perf', '0x78'), ('menu', '0x79'), ('first_person', '0x76')]:
            setter = f'pub(crate) fn set_{action}_key(vk: u8) {{'
            keys = once(keys, setter, setter + f'\n    let vk = if *DAYLINE_KEYS {{ {vk} }} else {{ vk }};')
        anchor = 'static PERF_KEY: AtomicU8 = AtomicU8::new(0x78);'
        keys = once(keys, anchor, anchor + """
static DAYLINE_KEYS: std::sync::LazyLock<bool> =
    std::sync::LazyLock::new(|| std::env::var_os("UNIFIED_MENU_FILE").is_some());""")
        # Leave the edge tracker and key removal active while F10 is open.
        # Skip the whole settings callback, including its write and repaint.
        edge = 'if keys.len() != before && !was_held {'
        keys = once(keys, edge, 'if keys.len() != before && !was_held && !(*DAYLINE_KEYS && mnk::menu_open()) {')
    elif 'const F9: u8 = 0x78;' not in keys or 'keys.retain(|k| k.virtual_key != F9);' not in keys:
        raise ValueError('Core must consume the F9 key')
    if 'match n % 3 {' not in source or '_ => Size::Off,' not in source:
        raise ValueError('Unexpected F9 cycle')
    if name == 'vodka':
        keys = once(keys, '    (pad, alert_key(keys), menu_block)',
                    '    (pad, if *DAYLINE_KEYS { keys } else { alert_key(keys) }, menu_block)')
        advise = gpu / 'overlay/advisor_zh.rs'
        text = once(advise.read_text(encoding='utf-8'), '按 F11 隐藏  |  在 F10 → HDR/特效 → 性能提醒 中关闭',
                    '可在启动器中关闭性能提醒')
        inputs.write_text(keys, encoding='utf-8')
        advise.write_text(text, encoding='utf-8')
        return
    # LARP and Kovak latch the key before calling toggle().
    toggle = 'pub fn toggle() {'
    visible = 'epoch.load(Ordering::Acquire) != 0' if name == 'larp' else 'shown.load(Ordering::Acquire)'
    source = once(source, toggle, toggle + f"""
    if super::SLOTS[super::Place::Middle as usize].{visible} {{
        return;
    }}""")
    ref = (RENDERER / 'hud_rows.rs').read_text(encoding='utf-8')
    if name == 'kovak':
        painter = gpu / 'overlay.rs'
        code = _kovak_painter(painter.read_text(encoding='utf-8'))
        output = _kovak(source, ref)
        inputs.write_text(_kovak_chord(keys), encoding='utf-8')
    else:
        painter = gpu / 'overlay/vodka.rs'
        code = _larp_painter(painter.read_text(encoding='utf-8'))
        output = _larp(source, ref)
        mouse = hle / 'modules/gameinput/mouse.rs'
        button = 'wparam == 0x7A /* VK_F11 */'
        mouse.write_text(once(mouse.read_text(encoding='utf-8'), button, button + ' && !unified_input()'),
                         encoding='utf-8')
    perf.write_text(output, encoding='utf-8')
    painter.write_text(code, encoding='utf-8')
