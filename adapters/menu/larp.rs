use super::super::mouse;
pub(super) use mouse::{set_capturing_rebind as listen, take_rebind_mouse_vk as mouse_button};

pub(super) fn normalize(key: u8) -> u8 {
    match key {
        0xa0 | 0xa1 => 16,
        0xa2 | 0xa3 => 17,
        0xa4 | 0xa5 => 18,
        _ => key,
    }
}

pub(super) fn bind(name: &str, key: Option<u8>) -> bool {
    match key {
        Some(vk) => mouse::rebind_control(name, vk).is_ok(),
        None => mouse::clear_control(name).is_ok(),
    }
}

pub(super) fn valid(_: &larp_game::settings::Setting, _: Option<usize>) -> bool {
    true
}

// These live outside larp_game::settings::SETTINGS. The launcher journal
// persists the choice, including a reset to the core's startup defaults.
pub(super) fn control(id: &str, raw: &str, apply: bool) -> bool {
    match id {
        "first_person" => {
            if !matches!(raw, "default" | "off" | "on") {
                return false;
            }
            !apply || crate::firstperson::on() == (raw == "on") || crate::firstperson::toggle_current()
        }
        "sensitivity" => {
            let value = match raw {
                "default" => 1.0,
                _ => match raw.parse::<f32>() {
                    Ok(v) if (mouse::MIN_SENS..=mouse::MAX_SENS).contains(&v) => v,
                    _ => return false,
                },
            };
            mouse::live_enabled() && (!apply || mouse::set_sensitivity(value).is_ok())
        }
        "invert_y" => match raw {
            "default" | "0" | "1" => {
                mouse::live_enabled() && (!apply || mouse::set_invert_y(raw == "1").is_ok())
            }
            _ => false,
        },
        "display_mode" => match raw {
            "default" | "windowed" | "borderless" => {
                !apply || larp_gpu::set_borderless(raw == "borderless")
            }
            _ => false,
        },
        _ => false,
    }
}
