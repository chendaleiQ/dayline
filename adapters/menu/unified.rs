//! GameInput and runtime settings bridge shared by all cores.
mod host;
mod model;
mod paint;

use super::{
    BACK, CONFIRM, DOWN, LEFT, NEXT_PAGE, PREV_PAGE, REPEAT_AFTER, REPEAT_EVERY, RIGHT, State, UP, When,
    overlay,
};
use model::{Action, Effect, Item};
use std::time::Instant;

pub(super) use model::Menu;

pub(super) fn enabled() -> bool {
    // Preserve standalone developer builds when no launcher session was supplied.
    static ACTIVE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ACTIVE.get_or_init(|| std::env::var_os("UNIFIED_MENU_FILE").is_some())
}

fn pick(def: &larp_game::settings::Setting, item: &Item, index: usize) -> Option<Option<usize>> {
    let raw = item.values.get(index)?;
    let value = if raw.eq_ignore_ascii_case("default") || raw.is_empty() {
        None
    } else {
        Some(
            def.choices
                .iter()
                .position(|c| c.text.eq_ignore_ascii_case(raw))?,
        )
    };
    host::valid(def, value).then_some(value)
}

pub(super) fn show(s: &mut State) {
    let menu = s.menu.unified.get_or_insert_with(|| {
        std::env::var_os("UNIFIED_MENU_FILE")
            .and_then(|p| Menu::load(std::path::Path::new(&p)).ok())
            .unwrap_or_default()
    });
    overlay::show(paint::panel(menu, |item, index| {
        let Some(opt) = s
            .opts
            .iter()
            .find(|opt| opt.def.key == item.native && opt.env.is_none())
        else {
            return Timing::Restart;
        };
        if pick(opt.def, item, index).is_none() {
            return Timing::Restart;
        }
        match opt.when(s.live) {
            When::Now => Timing::Live,
            When::Reset => Timing::Reset,
            When::Start(_) => Timing::Restart,
        }
    }));
}

pub(super) fn closed(s: &mut State) {
    if let Some(menu) = &mut s.menu.unified {
        menu.cancel();
        if menu.groups.is_empty() {
            s.menu.unified = None;
        }
    }
}

enum Timing {
    Live,
    Reset,
    Restart,
}

// The journal is the source of truth for the launcher. Write it before
// touching the running game. Runtime-only failures keep next launch valid.
fn apply(s: &mut State, menu: &mut Menu, index: usize) {
    if menu.append(&index.to_string()).is_err() {
        menu.note = "保存失败，请检查设置目录是否可写".into();
        return;
    }
    let item = menu.active();
    let result = (|| {
        let i = s
            .opts
            .iter()
            .position(|opt| opt.def.key == item.native && opt.env.is_none())?;
        let opt = &s.opts[i];
        let timing = opt.when(s.live);
        if matches!(timing, When::Start(_)) {
            return None;
        }
        let value = pick(opt.def, item, index)?;
        super::change(s, i, value);
        (s.opts[i].wanted == value).then_some(timing)
    })();
    menu.finish(
        index,
        None,
        match result {
            Some(When::Now) => "已保存，本次游戏生效",
            Some(When::Reset) => "已保存，画面重置后生效",
            _ => "已保存，重启游戏后生效",
        },
    );
}

fn capture(s: &mut State, menu: &mut Menu, held: u32, pressed: u32, keys: &[u8]) -> bool {
    let Some(listen) = menu.capture.as_mut() else {
        return false;
    };
    let cancel = pressed & BACK != 0 && (!keys.contains(&8) || keys.contains(&27));
    let waiting = listen.waiting;
    let key = listen.next(held & CONFIRM != 0, keys, host::mouse_button());
    if !cancel && key.is_none() {
        if waiting && !listen.waiting {
            host::listen(true);
        }
        return true;
    }
    host::listen(false);
    s.menu.repeat = None;
    menu.cancel();
    if let Some(vk) = key.filter(|&vk| vk != 27 && !cancel) {
        let key = (vk != 0x2e).then_some(host::normalize(vk));
        let text = key.map(model::vk_name).unwrap_or_default();
        if menu.append(&format!("key\t{text}")).is_err() {
            menu.note = "按键保存失败，请检查设置目录是否可写".into();
        } else {
            let live = menu.active().binding().is_some_and(|name| host::bind(name, key));
            let index = menu.active().current;
            menu.finish(
                index,
                Some(text),
                if live {
                    "按键已保存"
                } else {
                    "已保存，重启游戏后生效"
                },
            );
        }
    }
    true
}

/// Called after the core's F10 toggle and before any in-menu shortcut.
/// The original poll still owns input suppression, close and release handling.
pub(super) fn poll(s: &mut State, pressed: u32, held: u32, keys: &[u8]) -> bool {
    let Some(mut menu) = s.menu.unified.take() else {
        show(s);
        return true;
    };
    if capture(s, &mut menu, held, pressed, keys) {
        let redraw = menu.capture.is_none();
        s.menu.unified = Some(menu);
        if redraw {
            show(s);
        }
        return true;
    }
    let now = Instant::now();
    let mut bits = pressed;
    if bits & (BACK | CONFIRM | PREV_PAGE | NEXT_PAGE) != 0 {
        s.menu.repeat = None;
    } else if bits & (UP | DOWN) != 0 {
        let d = if bits & UP != 0 { UP } else { DOWN };
        s.menu.repeat = Some((d, now + REPEAT_AFTER));
    } else if let Some((d, when)) = s.menu.repeat {
        if held & d == 0 || bits & (LEFT | RIGHT) != 0 {
            s.menu.repeat = None;
        } else if now >= when {
            bits |= d;
            s.menu.repeat = Some((d, now + REPEAT_EVERY));
        }
    }
    let action = [
        (BACK, Action::Back),
        (CONFIRM, Action::Confirm),
        (PREV_PAGE, Action::Previous),
        (NEXT_PAGE, Action::Next),
        (UP, Action::Up),
        (DOWN, Action::Down),
        (LEFT, Action::Left),
        (RIGHT, Action::Right),
    ]
    .into_iter()
    .find(|(mask, _)| bits & mask != 0);
    if let Some((_, action)) = action {
        match menu.act(action) {
            Effect::Close => super::close(s),
            Effect::Choose(i) => apply(s, &mut menu, i),
            Effect::Bind => {
                host::listen(false);
                s.menu.repeat = None;
            }
            Effect::Redraw => {}
        }
        s.menu.unified = Some(menu);
        if s.menu.open {
            show(s);
        }
    } else {
        s.menu.unified = Some(menu);
    }
    true
}
