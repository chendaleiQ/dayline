//! One layout for all engines. No engine-specific page names or options.
use super::{Item, Menu, Timing};
use larp_gpu::overlay::{Band, Panel, Row, Span, Tone};

const COLUMNS: u16 = 84;
const VISIBLE: usize = 7;
const TABS: usize = 5;

fn span(column: u16, text: impl Into<String>, tone: Tone) -> Span {
    Span {
        column,
        text: text.into(),
        tone,
    }
}

fn line(band: Band, spans: Vec<Span>) -> Row {
    Row { band, spans }
}

fn footer(hints: &[(&str, &str)]) -> Row {
    line(
        Band::Hints,
        hints
            .iter()
            .flat_map(|&(k, v)| [span(0, k, Tone::Heading), span(0, v, Tone::Dim)])
            .collect(),
    )
}

fn window(at: usize, len: usize, count: usize) -> usize {
    at.saturating_sub(count / 2).min(len.saturating_sub(count))
}

fn description(text: &str) -> Vec<String> {
    // Count wide characters as two cells. A few wide Latin letters still
    // fit inside the 984px text area at the renderer's 16px body size.
    let mut lines = vec![String::new()];
    let mut columns = 0;
    for ch in text.chars() {
        let width = if ch.is_ascii() && !matches!(ch, 'M' | 'W' | '@' | '%') {
            1
        } else {
            2
        };
        if columns + width > 92 {
            lines.push(String::new());
            columns = 0;
        }
        lines.last_mut().unwrap().push(ch);
        columns += width;
    }
    lines.resize(3, String::new());
    lines
}

pub(super) fn panel(menu: &Menu, timing: impl Fn(&Item, usize) -> Timing) -> Panel {
    let mut title = vec![span(1, "游戏设置", Tone::Heading)];
    let first = window(menu.page, menu.groups.len(), TABS);
    for (i, group) in menu.groups.iter().enumerate().skip(first).take(TABS) {
        title.push(span(
            27 + (i - first) as u16 * 11,
            &group.name,
            if i == menu.page { Tone::Value } else { Tone::Dim },
        ));
    }
    let mut rows = vec![line(Band::Title, title)];
    let Some(group) = menu.groups.get(menu.page) else {
        rows.push(line(
            Band::Plain,
            vec![span(1, "无法读取菜单，请从启动器重新启动游戏", Tone::Later)],
        ));
        rows.push(footer(&[("F10 / Esc", "关闭")]));
        return Panel {
            columns: COLUMNS,
            rows,
        };
    };
    let info = format!(
        "{}  ·  第 {} / {} 页",
        group.name,
        menu.page + 1,
        menu.groups.len()
    );
    rows.push(line(
        Band::Plain,
        vec![
            span(1, info, Tone::Dim),
            span(
                69,
                format!("{} / {}", group.focus + 1, group.items.len()),
                Tone::Dim,
            ),
        ],
    ));
    rows.push(line(Band::Rule, vec![]));
    let start = window(group.focus, group.items.len(), VISIBLE);
    for n in start..start + VISIBLE {
        let Some(item) = group.items.get(n) else {
            rows.push(line(
                Band::Setting {
                    selected: false,
                    editing: false,
                    toggle: None,
                },
                vec![],
            ));
            continue;
        };
        let selected = n == group.focus;
        let listening = selected && menu.capture.is_some();
        let editing = selected && (listening || menu.preview.is_some());
        let index = if selected {
            menu.preview.unwrap_or(item.current)
        } else {
            item.current
        };
        let (status, tone) = if !item.available {
            ("暂不支持", Tone::Fixed)
        } else if listening {
            ("等待输入", Tone::Now)
        } else if item.binding().is_some() {
            ("改键", Tone::Now)
        } else {
            match timing(item, index) {
                Timing::Restart => ("重启生效", Tone::Later),
                Timing::Live => ("立即生效", Tone::Now),
                Timing::Reset => ("画面重置", Tone::Now),
            }
        };
        let value = if listening {
            "请按下新按键"
        } else if item.labels[index].is_empty() {
            "未绑定"
        } else {
            &item.labels[index]
        };
        let toggle = if item.available && item.labels.len() == 2 {
            match value {
                "开启" | "开" | "启用" => Some(true),
                "关闭" | "关" | "禁用" => Some(false),
                _ => None,
            }
        } else {
            None
        };
        rows.push(line(
            Band::Setting {
                selected,
                editing,
                toggle,
            },
            vec![
                span(2, &item.label, Tone::Text),
                span(36, value, if item.available { Tone::Value } else { Tone::Fixed }),
                span(69, status, tone),
            ],
        ));
    }
    rows.push(line(Band::Rule, vec![]));
    let active = menu.active();
    for part in description(&active.description) {
        rows.push(line(Band::Plain, vec![span(1, part, Tone::Text)]));
    }
    let note = if !menu.note.is_empty() {
        &menu.note
    } else if menu.capture.is_some() {
        "可按键盘按键或鼠标按钮"
    } else if !active.available {
        "当前核心不支持此项，切换核心后可用"
    } else if menu.preview.is_some() {
        "正在预览，确认后保存"
    } else {
        ""
    };
    rows.push(line(Band::Plain, vec![span(1, note, Tone::Later)]));
    rows.push(if menu.capture.is_some() {
        footer(&[("Del", "清除绑定"), ("B / Esc", "取消"), ("F10", "关闭")])
    } else {
        let confirm = if menu.preview.is_some() {
            "保存"
        } else if active.binding().is_some() {
            "改键"
        } else {
            "选择"
        };
        footer(&[
            ("↑ ↓", "移动"),
            ("← →", "预览"),
            ("A / Enter", confirm),
            ("LB / RB / Tab", "翻页"),
            (
                "B / Esc",
                if menu.preview.is_some() {
                    "取消"
                } else {
                    "返回"
                },
            ),
            ("F10", "关闭"),
        ])
    });
    Panel {
        columns: COLUMNS,
        rows,
    }
}
