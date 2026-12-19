#![allow(dead_code)]
extern crate self as larp_game;
extern crate self as larp_gpu;
mod overlay;
mod unified;
use std::{
    fs,
    sync::Mutex,
    time::{Duration, Instant},
};

static MOUSE: Mutex<Option<u8>> = Mutex::new(None);
static LAST: Mutex<Option<overlay::Panel>> = Mutex::new(None);
const UP: u32 = 1;
const DOWN: u32 = 2;
const LEFT: u32 = 4;
const RIGHT: u32 = 8;
const CONFIRM: u32 = 16;
const BACK: u32 = 32;
const PREV_PAGE: u32 = 64;
const NEXT_PAGE: u32 = 128;
const REPEAT_AFTER: Duration = Duration::from_millis(350);
const REPEAT_EVERY: Duration = Duration::from_millis(90);

#[derive(Clone, Copy)]
enum When {
    Now,
    Reset,
    Start(&'static str),
}

mod settings {
    pub struct Choice {
        pub text: &'static str,
    }
    pub struct Setting {
        pub key: &'static str,
        pub choices: &'static [Choice],
    }
}

struct OptionState {
    def: &'static settings::Setting,
    env: Option<&'static str>,
    wanted: Option<usize>,
}
impl OptionState {
    fn when(&self, _: bool) -> When {
        When::Now
    }
}
#[derive(Default)]
struct Menu {
    open: bool,
    unified: Option<unified::Menu>,
    repeat: Option<(u32, Instant)>,
}
struct State {
    menu: Menu,
    opts: Vec<OptionState>,
    live: bool,
}
fn close(s: &mut State) {
    unified::closed(s);
    s.menu.open = false;
}
fn change(s: &mut State, i: usize, to: Option<usize>) {
    s.opts[i].wanted = to;
}
fn press(s: &mut State, bits: u32) {
    assert!(unified::poll(s, bits, bits, &[]));
}
fn panel() -> overlay::Panel {
    LAST.lock().unwrap().clone().unwrap()
}

#[test]
fn game_session() {
    use settings::{Choice, Setting};
    assert!(unified::enabled());
    let _ = fs::remove_file("changes.tsv");
    fs::write(
        "menu.tsv",
        "\u{feff}sky\t画质\t天空\t0\t1\t默认\t低\t高\r\n\
        skip\t画质\t本核心不可用\t0\t0\t开\t关\r\n\
        mode\t画质\t模式\t0\t1\t开\t关\r\n\
        control.jump\t键位\t跳跃\t0\t1\t\r\n",
    )
    .unwrap();
    fs::write(
        "native.tsv",
        "sky\tsky\tdefault\t!\thigh\nmode\t-\ncontrol.jump\t@jump\n",
    )
    .unwrap();
    fs::write("descriptions.tsv", "sky\t测试说明\n").unwrap();
    let mut s = State {
        menu: Menu {
            open: true,
            ..Menu::default()
        },
        opts: vec![OptionState {
            def: &Setting {
                key: "sky",
                choices: &[Choice { text: "high" }],
            },
            wanted: None,
            env: None,
        }],
        live: true,
    };
    unified::show(&mut s);
    assert!(
        panel()
            .rows
            .iter()
            .flat_map(|r| &r.spans)
            .any(|v| v.text == "测试说明")
    );
    for (w, h) in [(640, 360), (960, 540), (1280, 720), (1920, 1080), (3840, 2160)] {
        let pic = overlay::render(&panel(), w, h);
        assert!(pic.width <= w && pic.height <= h);
        assert_eq!(pic.pixels.len(), (pic.width * pic.height) as usize);
        assert!(pic.pixels.iter().any(|p| p != &pic.pixels[0]));
    }
    press(&mut s, RIGHT);
    assert_eq!(panel().rows[2].spans[1].text, "高");
    let preview = panel();
    press(&mut s, NEXT_PAGE);
    press(&mut s, PREV_PAGE);
    assert_eq!(preview, panel());
    assert_eq!(s.opts[0].wanted, None);
    press(&mut s, BACK);
    assert!(s.menu.open);
    assert!(fs::read("changes.tsv").is_err());
    press(&mut s, LEFT);
    press(&mut s, CONFIRM);
    assert_eq!(s.opts[0].wanted, Some(0));
    press(&mut s, DOWN);
    press(&mut s, CONFIRM);
    assert_eq!(fs::read_to_string("changes.tsv").unwrap(), "sky\t2\n");
    press(&mut s, DOWN);
    press(&mut s, CONFIRM);
    assert!(
        panel()
            .rows
            .iter()
            .flat_map(|r| &r.spans)
            .any(|v| v.text.contains("重启游戏后生效"))
    );
    press(&mut s, DOWN);
    assert_eq!(panel().rows[6].spans[0].text, "跳跃");
    for key in [b'G', 46] {
        press(&mut s, CONFIRM);
        assert!(unified::poll(&mut s, 0, CONFIRM, &[13]));
        assert!(unified::poll(&mut s, 0, 0, &[16]));
        for reserved in (0x74..=0x79).chain([0xdb, 0xdd]) {
            assert!(unified::poll(&mut s, 0, 0, &[16, reserved]));
            assert_eq!(panel().rows[6].spans[1].text, "请按下新按键");
        }
        assert!(unified::poll(&mut s, 0, 0, &[16, key]));
    }
    press(&mut s, CONFIRM);
    press(&mut s, 0);
    press(&mut s, BACK);
    assert!(s.menu.open);
    assert_eq!(
        fs::read_to_string("changes.tsv").unwrap(),
        "sky\t2\nmode\t1\ncontrol.jump\tkey\tG\ncontrol.jump\tkey\t\n"
    );
    press(&mut s, CONFIRM);
    press(&mut s, 0);
    *MOUSE.lock().unwrap() = Some(5);
    press(&mut s, 0);
    assert_eq!(panel().rows[6].spans[1].text, "Mouse4");
    press(&mut s, UP);
    assert_eq!(panel().rows[4].spans[1].text, "关");
    press(&mut s, BACK);
    assert!(!s.menu.open);

    fs::copy("quick.tsv", "menu.tsv").unwrap();
    fs::copy("quick-help.tsv", "descriptions.tsv").unwrap();
    fs::copy("quick-native.tsv", "native.tsv").unwrap();
    s.menu.unified = None;
    s.menu.open = true;
    unified::show(&mut s);
    let records = fs::read_to_string("quick.tsv").unwrap();
    let items: Vec<_> = records.lines().map(|r| {
        let mut cols = r.split('\t').skip(1);
        (cols.next().unwrap(), cols.next().unwrap())
    }).collect();
    assert_eq!(items.len(), 28);
    let first = panel();
    let mut groups = Vec::new();
    for (i, &(group, label)) in items.iter().enumerate() {
        let view = panel();
        assert_eq!(view.rows[0].spans.len(), 1);
        assert_eq!(view.rows[0].spans[0].text, format!("游戏设置  ·  {} / 28", i + 1));
        assert!(!view.rows.iter().filter(|r| r.band == overlay::Band::Hints).flat_map(|r| &r.spans)
            .any(|s| s.text.contains("Tab") || s.text.contains("翻页") || s.text.contains("LB / RB")));
        let mut selected = Vec::new();
        let mut heading = "";
        let mut visible = 0;
        for (n, row) in view.rows.iter().enumerate() {
            match row.band {
                overlay::Band::Plain if row.spans.first().is_some_and(|v| v.tone == overlay::Tone::Value) => {
                    heading = &row.spans[0].text;
                    assert!(matches!(view.rows[n + 1].band, overlay::Band::Setting { .. }));
                }
                overlay::Band::Setting { selected: focus, .. } => {
                    assert!(!heading.is_empty());
                    visible += 1;
                    if focus { selected.push((heading, row.spans[0].text.as_str())); }
                }
                _ => {}
            }
        }
        assert_eq!(visible, 8);
        assert_eq!(selected, [(group, label)]);
        if groups.last().copied() != Some(group) || i == items.len() - 1 {
            if groups.last().copied() != Some(group) { groups.push(group); }
            for (w, h) in [(640, 360), (960, 540), (1280, 720), (1920, 1080), (3840, 2160)] {
                let pic = overlay::render(&view, w, h);
                assert!(pic.width <= w && pic.height <= h);
                assert!(pic.pixels.iter().any(|pixel| pixel != &pic.pixels[0]));
                if w == 1920 && let Some(dir) = std::env::var_os("VODKA_TEST_PICTURES") {
                    let name = format!("{}-{i}.ppm", std::env::var("LARP_OVERLAY_THEME").unwrap());
                    let mut data = format!("P6\n{} {}\n255\n", pic.width, pic.height).into_bytes();
                    data.extend_from_slice(pic.pixels.as_flattened());
                    fs::write(std::path::Path::new(&dir).join(name), data).unwrap();
                }
            }
        }
        if i + 1 == items.len() {
            assert_eq!(view.rows[2].spans[1].text, "Mouse1");
            assert_eq!(view.rows[3].spans[1].text, "Mouse2");
            let mut views = std::collections::HashSet::new();
            for button in 1..=5 {
                let mut example = panel();
                example.rows[2].spans[1].text = format!("Mouse{button}, G");
                assert!(views.insert(overlay::render(&example, 1280, 720).pixels));
            }
        }
        press(&mut s, DOWN);
    }
    assert_eq!(groups, ["显示", "画质", "镜头", "操作", "键位"]);
    assert_eq!(panel(), first);
    for (_, label) in items.iter().rev() {
        press(&mut s, UP);
        let view = panel();
        let focus = view.rows.iter().find(|r| matches!(r.band, overlay::Band::Setting { selected: true, .. })).unwrap();
        assert_eq!(&focus.spans[0].text, label);
    }
    assert_eq!(panel(), first);
}
