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
