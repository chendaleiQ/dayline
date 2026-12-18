#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]
#[cfg(windows)]
mod desktop;
mod engine;
mod files;
mod mirror;
mod model;
#[cfg(any(windows, feature = "panel-test"))]
extern crate self as larp_gpu;
#[cfg(any(windows, feature = "panel-test"))]
#[rustfmt::skip]
#[path = "../../build/dayline-panel/mod.rs"]
mod overlay;
#[cfg(windows)]
mod bogdy_window;
#[cfg(any(windows, feature = "panel-test"))]
mod panel;
mod plugins;
mod session;
#[cfg(test)]
mod tests;
mod update;

#[cfg(windows)]
fn main() {
    if let Err(e) = update::entry() {
        use windows::{
            Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW},
            core::{HSTRING, w},
        };
        unsafe {
            let _ = MessageBoxW(
                None,
                &HSTRING::from(format!("{e:#}")),
                w!("Dayline"),
                MB_ICONERROR,
            );
        }
    }
}
#[cfg(not(windows))]
fn main() {
    eprintln!("Dayline requires Windows x64.")
}
