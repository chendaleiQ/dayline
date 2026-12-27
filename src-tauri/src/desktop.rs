use crate::{
    engine::{self, Host},
    files,
    model::Config,
    plugins,
    session::{Bootstrap, Session, Status},
    update,
};
use anyhow::{Context, Result};
use std::{
    path::PathBuf,
    process::Command,
    sync::{Arc, Mutex},
    time::Duration,
};
use tauri::{Manager, State};
type Handle = Arc<Mutex<Session>>;
type App<'a> = State<'a, Handle>;
type Reply<T> = std::result::Result<T, String>;

fn run<T>(app: App<'_>, action: impl FnOnce(&mut Session) -> Result<T>) -> Reply<T> {
    let mut session = app.lock().map_err(|_| "运行状态不可用".to_owned())?;
    action(&mut session).map_err(|e| format!("{e:#}"))
}
#[tauri::command]
fn bootstrap(app: App<'_>) -> Reply<Bootstrap> {
    run(app, |s| s.bootstrap())
}
#[tauri::command]
fn save_config(app: App<'_>, config: Config) -> Reply<()> {
    run(app, |s| s.save(config))
}
#[tauri::command]
fn status(app: App<'_>) -> Reply<Status> {
    run(app, |s| Ok(s.status()))
}
#[tauri::command]
fn validate_game(path: PathBuf) -> Reply<()> {
    engine::validate_game(&path).map_err(|e| e.to_string())
}
#[tauri::command]
fn start_precompile(app: App<'_>, all: bool) -> Reply<Status> {
    run(app, |s| s.start_precompile(all))
}
#[tauri::command]
fn cancel_precompile(app: App<'_>) -> Reply<Status> {
    run(app, Session::cancel_precompile)
}
#[tauri::command]
fn play(app: App<'_>, config: Config) -> Reply<()> {
    run(app, |s| s.play(config))
}
#[tauri::command]
fn stop(app: App<'_>, force: bool) -> Reply<bool> {
    run(app, |s| s.stop(force))
}
#[tauri::command]
fn import_core(app: App<'_>, path: PathBuf) -> Reply<()> {
    run(app, |s| {
        s.idle()?;
        s.host.import(&path)
    })
}
#[tauri::command]
fn choose_saves(app: App<'_>, id: String) -> Reply<Bootstrap> {
    run(app, |s| {
        s.idle()?;
        crate::saves::source(&s.host, &s.host.core(&s.config)?, &id, true)?;
        s.bootstrap()
    })
}
#[tauri::command]
fn open_save_source(app: App<'_>, id: String) -> Reply<()> {
    run(app, |s| {
        s.idle()?;
        let dir = crate::saves::source(&s.host, &s.host.core(&s.config)?, &id, false)?;
        Command::new("explorer.exe").arg(dir).spawn()?;
        Ok(())
    })
}
#[tauri::command]
fn import_plugin(app: App<'_>, path: PathBuf) -> Reply<()> {
    run(app, |s| {
        s.idle()?;
        plugins::import(&s.host.home, &path)
    })
}
#[tauri::command]
fn import_saves(app: App<'_>, path: PathBuf) -> Reply<()> {
    run(app, |s| {
        s.idle()?;
        let data = crate::saves::ready(&s.host, &s.host.core(&s.config)?)?;
        let _guard = crate::saves::lock(&data)?;
        files::import_saves(&path, &data)
    })
}
#[tauri::command]
fn backup(app: App<'_>) -> Reply<PathBuf> {
    run(app, |s| {
        s.idle()?;
        let data = crate::saves::ready(&s.host, &s.host.core(&s.config)?)?;
        let _guard = crate::saves::lock(&data)?;
        files::backup(&data, &s.path("backups")?)
    })
}
#[tauri::command]
fn open_folder(app: App<'_>, kind: String) -> Reply<()> {
    run(app, |s| {
        Command::new("explorer.exe").arg(s.path(&kind)?).spawn()?;
        Ok(())
    })
}

#[tauri::command]
async fn check_update(app: App<'_>) -> Reply<update::Info> {
    let home = run(app, |s| Ok(s.host.home.clone()))?;
    tauri::async_runtime::spawn_blocking(move || update::check(&home))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("{e:#}"))
}
#[tauri::command]
fn set_auto_update(app: App<'_>, enabled: bool) -> Reply<()> {
    run(app, |s| {
        anyhow::ensure!(!s.updating && !s.downloading, "更新中");
        update::set_automatic(&s.host.home, enabled)
    })
}

static TRANSFER: update::Transfer = update::Transfer::new();

#[tauri::command]
fn update_progress(id: u32) -> Option<update::Progress> {
    TRANSFER.status(id)
}

#[tauri::command]
fn cancel_update(id: u32) -> bool {
    TRANSFER.cancel(id)
}

#[tauri::command]
async fn apply_update(app: App<'_>, handle: tauri::AppHandle, tag: String, id: u32) -> Reply<bool> {
    let shared = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<bool> {
        let session = || shared.lock().map_err(|_| anyhow::anyhow!("运行状态不可用"));
        let root = {
            let mut s = session()?;
            s.idle()?;
            TRANSFER.begin(id)?;
            s.downloading = true;
            s.host.root.clone()
        };
        let result = update::download(&root, &tag, &TRANSFER);
        {
            let mut s = session()?;
            s.downloading = false;
            if TRANSFER.finish() {
                return Ok(false);
            }
            let work = result?;
            s.idle()?;
            update::handoff(&s.host.home, work, &tag)?;
            s.updating = true;
        }
        handle.exit(0);
        Ok(true)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("{e:#}"))
}

fn is_amd() -> bool {
    use windows::{Win32::Graphics::Dxgi::*, core::Interface};
    // Use the same ordering as the runtime, skipping software adapters.
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return false;
        };
        let high = factory.cast::<IDXGIFactory6>().ok();
        for i in 0..24 {
            let adapter = match &high {
                Some(f) => f.EnumAdapterByGpuPreference::<IDXGIAdapter1>(
                    i,
                    DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
                ),
                None => factory.EnumAdapters1(i),
            };
            let Ok(adapter) = adapter else { break };
            if let Ok(desc) = adapter.GetDesc1()
                && desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0
                && matches!(desc.VendorId, 0x1002 | 0x10de | 0x8086)
            {
                return desc.VendorId == 0x1002;
            }
        }
        false
    }
}

pub fn start() -> Result<()> {
    let root = std::env::current_exe()?
        .parent()
        .context("无法定位启动器")?
        .to_owned();
    let home = PathBuf::from(std::env::var_os("LOCALAPPDATA").context("无法定位本地应用数据")?)
        .join("Dayline");
    let host = Host::new(root, home, is_amd())?;
    let data = Arc::new(Mutex::new(Session::new(host)?));
    let agent = Arc::downgrade(&data);
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .manage(data)
        .setup(move |_| {
            std::thread::spawn(move || {
                while let Some(shared) = agent.upgrade() {
                    if let Ok(mut session) = shared.lock()
                        && let Err(e) = session.poll()
                    {
                        session.record_error(format!("无法同步运行状态，{e:#}"));
                    }
                    std::thread::sleep(Duration::from_millis(350));
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event
                && window.state::<Handle>().lock().is_ok_and(|session| {
                    session.running() || session.compiling() || session.downloading
                })
            {
                api.prevent_close();
                let _ = window.minimize();
            }
        })
        .invoke_handler(tauri::generate_handler![
            bootstrap,
            check_update,
            set_auto_update,
            apply_update,
            update_progress,
            cancel_update,
            save_config,
            validate_game,
            start_precompile,
            cancel_precompile,
            play,
            stop,
            status,
            open_folder,
            import_core,
            choose_saves,
            open_save_source,
            import_plugin,
            backup,
            import_saves
        ])
        .run(tauri::generate_context!())?;
    Ok(())
}

// Let the engine flush saves, settings and remove its crash marker before exit.
pub fn close_game(pid: u32) -> Result<()> {
    use windows::{
        Win32::{
            Foundation::{HWND, LPARAM, WPARAM},
            UI::WindowsAndMessaging::{
                EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE,
            },
        },
        core::BOOL,
    };
    unsafe extern "system" fn request(hwnd: HWND, arg: LPARAM) -> BOOL {
        let mut owner = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut owner));
            if owner == arg.0 as u32 && IsWindowVisible(hwnd).as_bool() {
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
        BOOL(1)
    }
    unsafe {
        EnumWindows(Some(request), LPARAM(pid as isize))?;
    }
    Ok(())
}

// Track Darner's spawned native game process after the outer launcher exits.
pub fn find_process(exe: &std::path::Path) -> Option<u32> {
    use windows::{
        Win32::{
            Foundation::{CloseHandle, HWND, LPARAM},
            System::Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
            UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId},
        },
        core::{BOOL, PWSTR},
    };
    struct Search {
        target: String,
        found: Option<u32>,
    }
    fn normalize(path: &std::path::Path) -> String {
        let raw = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        raw.to_string_lossy()
            .strip_prefix(r"\\?\")
            .unwrap_or(&raw.to_string_lossy())
            .to_ascii_lowercase()
    }
    unsafe extern "system" fn inspect(hwnd: HWND, arg: LPARAM) -> BOOL {
        let state = unsafe { &mut *(arg.0 as *mut Search) };
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if pid == 0 {
            return BOOL(1);
        }
        let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
        else {
            return BOOL(1);
        };
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        let matched = unsafe {
            QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
            .is_ok()
        } && {
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            normalize(std::path::Path::new(&path)) == state.target
        };
        let _ = unsafe { CloseHandle(handle) };
        if matched {
            state.found = Some(pid);
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut search = Search {
        target: normalize(exe),
        found: None,
    };
    let _ = unsafe { EnumWindows(Some(inspect), LPARAM(&raw mut search as isize)) };
    search.found
}

pub fn process_alive(pid: u32) -> bool {
    use windows::Win32::{
        Foundation::{CloseHandle, STILL_ACTIVE},
        System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
    else {
        return false;
    };
    let mut code = 0u32;
    let alive =
        unsafe { GetExitCodeProcess(handle, &mut code) }.is_ok() && code == STILL_ACTIVE.0 as u32;
    let _ = unsafe { CloseHandle(handle) };
    alive
}

pub fn kill_process(pid: u32) -> Result<()> {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess},
    };
    let handle = unsafe { OpenProcess(PROCESS_TERMINATE, false, pid) }?;
    let res = unsafe { TerminateProcess(handle, 1) };
    let _ = unsafe { CloseHandle(handle) };
    res?;
    Ok(())
}
