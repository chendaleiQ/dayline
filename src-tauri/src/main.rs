#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]
#[cfg(windows)]
mod desktop;
mod engine;
mod files;
mod history;
mod model;
mod plugins;
mod precompile;
mod saves;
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
