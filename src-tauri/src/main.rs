#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]
#[cfg(windows)]
mod desktop;
mod engine;
mod files;
mod mirror;
mod model;
mod plugins;
mod session;
#[cfg(test)]
mod tests;

#[cfg(windows)]
fn main() {
    if let Err(e) = desktop::start() {
        use windows::{
            Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW},
            core::{HSTRING, w},
        };
        unsafe {
            let _ = MessageBoxW(
                None,
                &HSTRING::from(format!("{e:#}")),
                w!("VODKA Unified"),
                MB_ICONERROR,
            );
        }
    }
}
#[cfg(not(windows))]
fn main() {
    eprintln!("VODKA Unified requires Windows x64.")
}
