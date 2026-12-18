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
