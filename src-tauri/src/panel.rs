//! The stock AMD engine and compiled engines use the same layout, navigation
//! and journal. This host only advertises live updates for the bindings file.
use crate::overlay;
use std::{io, path::Path};

#[rustfmt::skip]
#[path = "../../adapters/menu/model.rs"]
#[allow(dead_code)]
mod state;
#[rustfmt::skip]
#[path = "../../adapters/menu/paint.rs"]
mod paint;
use state::{Action, Effect, Item, Menu};

#[allow(dead_code)]
enum Timing {
    Live,
    Reset,
    Restart,
}

pub struct Panel {
    menu: Menu,
    light: bool,
}
impl Panel {
    pub fn new(path: &Path, light: bool) -> io::Result<Self> {
        let menu = Menu::load(path)?;
        Ok(Self { menu, light })
    }
    pub fn image(&self, width: u32, height: u32) -> Option<overlay::Picture> {
        let rows = paint::panel(&self.menu, |item, _| {
            if is_control(&item.id) {
                Timing::Live
            } else {
                Timing::Restart
            }
        });
        overlay::render(&rows, width, height, self.light)
    }
    pub fn cancel(&mut self) {
        self.menu.cancel();
    }
    pub fn binding(&self) -> bool {
        self.menu.capture.is_some()
    }
    /// Called only by the focused panel window. Returns true to dismiss.
    pub fn key(&mut self, vk: u8) -> bool {
        if vk == 0x79 {
            return true;
        }
        if self.binding() {
            match vk {
                27 => self.cancel(),
                0 | 0x0e | 0x0f | 0xff => {}
                vk => {
                    let name = if vk == 46 {
                        String::new()
                    } else {
                        state::vk_name(vk)
                    };
                    let edit = format!("key\t{name}");
                    let label = if name.is_empty() {
                        "未绑定".into()
                    } else {
                        name
                    };
                    self.commit(&edit, self.menu.active().current, Some(label));
                }
            }
            return false;
        }
        let action = match vk {
            0x25 => Action::Left,
            0x27 => Action::Right,
            0x26 => Action::Up,
            0x28 => Action::Down,
            0x21 => Action::Previous,
            0x22 | 9 => Action::Next,
            13 => Action::Confirm,
            8 | 27 => Action::Back,
            _ => return false,
        };
        match self.menu.act(action) {
            Effect::Close => return true,
            Effect::Choose(index) => self.commit(&index.to_string(), index, None),
            Effect::Bind | Effect::Redraw => {}
        }
        false
    }
    fn commit(&mut self, edit: &str, index: usize, label: Option<String>) {
        if self.menu.append(edit).is_err() {
            self.menu.cancel();
            self.menu.note = "保存失败，请检查设置目录是否可写".into();
            return;
        }
        let note = if label.is_some() {
            "按键已保存"
        } else if is_control(&self.menu.active().id) {
            "已保存，本次游戏生效"
        } else {
            "已保存，重启游戏后生效"
        };
        self.menu.finish(index, label, note);
    }
}

fn is_control(id: &str) -> bool {
    crate::model::catalog()
        .iter()
        .find(|r| r.id == id)
        .and_then(|r| r.maps.get("bogdy"))
        .is_some_and(|m| m.file == "controls")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{self, Config};
    #[test]
    fn bogdy_draws_all_five_pages_and_emits_real_edits() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut config = Config::default();
        let path = model::menu(dir.path(), "bogdy", config.values())?;
        let mut dark = None;
        for light in [false, true] {
            let mut panel = Panel::new(&path, light)?;
            let bg = panel.image(1920, 1080).unwrap().pixels[0];
            if let Some(c) = dark {
                assert_ne!(c, bg);
            }
            dark = Some(bg);
            for page in 0..5 {
                assert_eq!(panel.menu.page, page);
                for (w, h) in [
                    (640, 360),
                    (960, 540),
                    (1280, 720),
                    (1920, 1080),
                    (3840, 2160),
                ] {
                    let p = panel.image(w, h).unwrap();
                    assert!(p.width <= w && p.height <= h);
                    assert!(p.pixels.iter().any(|&px| px != p.pixels[0]));
                    if w == 1920
                        && let Some(out) = std::env::var_os("DAYLINE_TEST_PICTURES")
                    {
                        let mut data = format!("P6\n{} {}\n255\n", p.width, p.height).into_bytes();
                        data.extend_from_slice(p.pixels.as_flattened());
                        let mode = if light { "paper" } else { "ember" };
                        std::fs::write(
                            Path::new(&out).join(format!("bogdy-{mode}-{page}.ppm")),
                            data,
                        )?;
                    }
                }
                panel.key(9);
            }
            assert_eq!(panel.menu.page, 0);
        }
        let mut panel = Panel::new(&path, false)?;
        panel.key(0x27);
        assert!(!panel.key(27)); // cancel preview
        assert_eq!(std::fs::metadata(dir.path().join("changes.tsv"))?.len(), 0);
        panel.key(0x27);
        panel.key(13);
        assert!(panel.menu.note.contains("重启"));
        panel.key(0x21);
        panel.key(13);
        assert!(panel.binding());
        panel.key(5);
        assert!(panel.key(27));
        for line in std::fs::read_to_string(dir.path().join("changes.tsv"))?.lines() {
            model::apply_record(&mut config, "bogdy", line)?;
        }
        assert!(config.values().contains_key("resolution"));
        assert_eq!(config.values()["control.sprint"], "Mouse4");
        Ok(())
    }
}
