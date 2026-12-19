//! GameInput and runtime settings bridge shared by all cores.
mod host;
mod model;
mod paint;

use super::{
    BACK, CONFIRM, DOWN, LEFT, REPEAT_AFTER, REPEAT_EVERY, RIGHT, State, UP, When,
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

// Use the core's live hook state and native choice table. Preserve the
// launcher's original indices, even when this device cannot offer a value.
fn prepare_item(s: &State, item: &mut Item) -> bool {
    if !item.available {
        return false;
    }
    if item.binding().is_some() {
        return true;
    }
    let mut accepted = 0;
    if item.native == "$control" {
        for value in &mut item.values {
            if value != "!" && host::control(&item.id, value, false) {
                accepted += 1;
            } else {
                *value = "!".into();
            }
        }
    } else {
        let Some(opt) = s.opts.iter().find(|opt| opt.def.key == item.native && opt.env.is_none()) else {
            return false;
        };
        item.reset = match opt.when(s.live) {
            When::Now => false,
            When::Reset => true,
            When::Start(_) => return false,
        };
        for i in 0..item.values.len() {
            if pick(opt.def, item, i).is_some() {
                accepted += 1;
            } else {
                item.values[i] = "!".into();
            }
        }
    }
    // A value from a different engine might not be available in this one.
    // Display the local default without overwriting the saved profile.
    if accepted < 2 {
        return false;
    }
    if item.values[item.current] == "!" {
        item.current = item.values.iter().position(|v| v != "!").unwrap_or(0);
    }
    true
}

pub(super) fn show(s: &mut State) {
    let mut menu = s.menu.unified.take().unwrap_or_else(|| {
        std::env::var_os("UNIFIED_MENU_FILE")
            .and_then(|p| Menu::load(std::path::Path::new(&p)).ok())
            .unwrap_or_default()
    });
    if menu.refresh {
        let focus = menu.items.get(menu.focus).map(|row| row.id.clone());
        menu.items.clone_from(&menu.original);
        menu.items.retain_mut(|row| prepare_item(s, row));
        menu.focus = menu.items.iter().position(|row| Some(&row.id) == focus.as_ref()).unwrap_or(0);
        menu.refresh = false;
    }
    overlay::show(paint::panel(&menu));
    s.menu.unified = Some(menu);
}

pub(super) fn closed(s: &mut State) {
    if let Some(menu) = &mut s.menu.unified {
        menu.cancel();
        menu.refresh = true;
        if menu.original.is_empty() {
            s.menu.unified = None;
        }
    }
}

// Check again before committing, in case the device was reset while F10
// was open. Journal first so an unwritable profile leaves the game alone.
fn apply(s: &mut State, menu: &mut Menu, index: usize) {
    let item = menu.active();
    let raw = &item.values[index];
    let control = item.native == "$control";
    let target = s.opts.iter().enumerate().find_map(|(i, opt)| {
        if control || opt.def.key != item.native || opt.env.is_some() || matches!(opt.when(s.live), When::Start(_)) {
            return None;
        }
        pick(opt.def, item, index).map(|value| (i, value))
    });
    if target.is_none() && !(control && host::control(&item.id, raw, false)) {
        menu.cancel();
        menu.refresh = true;
        menu.note = "当前核心不支持此项".into();
        return;
    }
    if menu.append(&index.to_string()).is_err() {
        menu.note = "保存失败，请检查设置目录是否可写".into();
        return;
    }
    let applied = if let Some((i, value)) = target {
        super::change(s, i, value);
        s.opts[i].wanted == value
    } else {
        host::control(&item.id, raw, true)
    };
    let note = if !applied {
        "已保存，本次游戏未生效"
    } else if item.reset {
        "已保存，画面重置后生效"
    } else {
        "已保存，本次游戏生效"
    };
    menu.finish(index, None, note);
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
                    "已保存，本次游戏未生效"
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
    if bits & (BACK | CONFIRM) != 0 {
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
        (UP, Action::Up),
        (DOWN, Action::Down),
        (LEFT, Action::Left),
        (RIGHT, Action::Right),
    ]
    .into_iter()
    .find(|(mask, _)| bits & mask != 0);
    if let Some((_, action)) = action {
        match menu.act(action) {
            Effect::Close => {
                menu.refresh = true;
                super::close(s);
            }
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
