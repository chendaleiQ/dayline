use super::super::mnk;
pub(super) use mnk::{set_capturing_rebind as listen, take_rebind_mouse_vk as mouse_button};

pub(super) fn normalize(key: u8) -> u8 {
    key
}

pub(super) fn bind(name: &str, key: Option<u8>) -> bool {
    mnk::CONTROLS.iter().any(|c| c.key.eq_ignore_ascii_case(name)) && mnk::set_binding(name, key).is_ok()
}

pub(super) fn valid(def: &larp_game::settings::Setting, value: Option<usize>) -> bool {
    !def.at_launch() && !def.ini_only() && !super::super::hidden(def, super::super::index(value))
}

// Sensitivity is the stick-emulation setting in bindings.ini. The native
// camera's AimSensitivity uses radians per count and a different scale.
pub(super) fn control(id: &str, raw: &str, apply: bool) -> bool {
    match id {
        "sensitivity" => {
            let value = match raw {
                "default" => 0.135,
                _ => match raw.parse::<f32>() {
                    Ok(v) if (0.02..=0.50).contains(&v) => v,
                    _ => return false,
                },
            };
            mnk::enabled() && (!apply || mnk::set_stick_sensitivity(value).is_ok())
        }
        "invert_y" => {
            let on = match raw {
                "default" | "0" => false,
                "1" => true,
                _ => return false,
            };
            mnk::enabled() && (!apply || mnk::set_invert_y(on).is_ok())
        }
        _ => false,
    }
}
