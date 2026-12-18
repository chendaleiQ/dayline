//! Foreground-only F10 for the unmodified AMD build. No code, memory access,
//! or graphics API changes in the game. The focused popup receives the usual
//! Windows messages, while the launcher polls the same journal as other cores.
use crate::panel::Panel;
use anyhow::{Context, Result, ensure};
use std::{
    cell::{Cell, RefCell},
    io,
    path::Path,
    ptr::{null, null_mut},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Input::XboxController::*, WindowsAndMessaging::*},
    },
    core::w,
};

const TOGGLE: u32 = WM_APP + 72;
const F10: u32 = 0x79;
const CLASS: *const u16 = w!("Dayline.QuickSettings");

pub struct Companion {
    done: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}
impl Companion {
    pub fn open(pid: u32, path: &Path, light: bool) -> Result<Self> {
        let panel = Panel::new(path, light)?;
        let done = Arc::new(AtomicBool::new(false));
        let stop = done.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("dayline-f10".into())
            .spawn(move || {
                // The thread owns the window, shortcut, painter and all GDI state.
                match Window::create(pid, panel) {
                    Ok(mut window) => {
                        if tx.send(Ok(())).is_ok() {
                            window.run(&stop);
                        }
                    }
                    Err(err) => {
                        let _ = tx.send(Err(err));
                    }
                }
            })?;
        let handle = Self {
            done,
            worker: Some(worker),
        };
        rx.recv_timeout(std::time::Duration::from_secs(2))
            .context("F10 窗口启动超时")??;
        Ok(handle)
    }
}
impl Drop for Companion {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            // Never block the launcher on an unresponsive game/graphics driver.
            if worker.is_finished() {
                let _ = worker.join();
            }
        }
    }
}

thread_local! {
    static TARGET: Cell<(u32,HWND)> = const {Cell::new((0,null_mut()))};
    static PRESSED: Cell<bool> = const {Cell::new(false)};
    static IMAGE: RefCell<Option<Frame>> = const {RefCell::new(None)};
}
struct Frame {
    w: i32,
    h: i32,
    pixels: Vec<[u8; 4]>,
}

fn belongs(hwnd: HWND, pid: u32) -> bool {
    let mut owner = 0;
    if hwnd.is_null() {
        return false;
    }
    unsafe {
        GetWindowThreadProcessId(hwnd, &mut owner);
    }
    owner == pid && pid != 0
}

// Bogdy polls the physical F10 state instead of handling WM_HOTKEY. Consume
// exactly this shortcut before the poll, only for this session in foreground.
// The shortcut is detached on app switch. All other keys pass through untouched.
unsafe extern "system" fn shortcut(code: i32, msg: usize, event: isize) -> isize {
    unsafe {
        if code == HC_ACTION as i32
            && event != 0
            && (*(event as *const KBDLLHOOKSTRUCT)).vkCode == F10
        {
            let (pid, popup) = TARGET.get();
            let active = GetForegroundWindow();
            if !popup.is_null() && (active == popup || belongs(active, pid)) {
                match msg as u32 {
                    WM_KEYUP | WM_SYSKEYUP => {
                        PRESSED.set(false);
                        return 1;
                    }
                    WM_KEYDOWN | WM_SYSKEYDOWN => {
                        if PRESSED.replace(true) || PostMessageW(popup, TOGGLE, 0, 0) != 0 {
                            return 1;
                        }
                        PRESSED.set(false);
                    }
                    _ => {}
                }
            }
        }
        CallNextHookEx(null_mut(), code, msg, event)
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: usize, l: isize) -> isize {
    unsafe {
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut ps);
                IMAGE.with_borrow(|slot| {
                    if let Some(frame) = slot {
                        let mut info = BITMAPINFO::default();
                        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                        info.bmiHeader.biWidth = frame.w;
                        info.bmiHeader.biHeight = -frame.h;
                        info.bmiHeader.biPlanes = 1;
                        info.bmiHeader.biBitCount = 32;
                        info.bmiHeader.biCompression = BI_RGB;
                        StretchDIBits(
                            dc,
                            0,
                            0,
                            frame.w,
                            frame.h,
                            0,
                            0,
                            frame.w,
                            frame.h,
                            frame.pixels.as_ptr().cast(),
                            &info,
                            DIB_RGB_COLORS,
                            SRCCOPY,
                        );
                    }
                });
                EndPaint(hwnd, &ps);
                0
            }
            WM_ERASEBKGND => 1,
            WM_CLOSE | WM_KILLFOCUS => {
                ShowWindow(hwnd, SW_HIDE);
                0
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

struct Window {
    pid: u32,
    popup: HWND,
    game: HWND,
    hook: HHOOK,
    panel: Panel,
    pad: u16,
    bounds: (i32, i32, i32, i32),
}
impl Window {
    fn create(pid: u32, panel: Panel) -> Result<Self> {
        unsafe {
            let instance = GetModuleHandleW(null());
            let class = WNDCLASSW {
                hInstance: instance,
                lpfnWndProc: Some(procedure),
                lpszClassName: CLASS,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(io::Error::last_os_error().into());
            }
            let popup = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                CLASS,
                w!("Dayline · 游戏设置"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            ensure!(
                !popup.is_null(),
                "无法创建菜单窗口，{}",
                io::Error::last_os_error()
            );
            let window = Self {
                pid,
                popup,
                game: null_mut(),
                hook: null_mut(),
                panel,
                pad: 0,
                bounds: (0, 0, 0, 0),
            };
            ensure!(SetTimer(popup, 1, 40, None) != 0, "无法启动菜单");
            TARGET.set((pid, popup));
            Ok(window)
        }
    }
    fn run(&mut self, done: &AtomicBool) {
        let mut msg = MSG::default();
        while !done.load(Ordering::Acquire)
            && unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0
        {
            if msg.hwnd == self.popup {
                match msg.message {
                    WM_TIMER => {
                        self.tick();
                        continue;
                    }
                    TOGGLE => {
                        self.toggle();
                        continue;
                    }
                    WM_KEYDOWN | WM_SYSKEYDOWN
                        if unsafe { GetForegroundWindow() } == self.popup =>
                    {
                        let repeat = msg.lParam & (1 << 30) != 0;
                        let key = msg.wParam as u8;
                        if key == 0x73 && msg.message == WM_SYSKEYDOWN {
                            self.hide();
                        } else if !repeat || (!self.panel.binding() && matches!(key, 0x25..=0x28)) {
                            self.input(key);
                        }
                        continue;
                    }
                    WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
                        if self.panel.binding() =>
                    {
                        self.input(match msg.message {
                            WM_LBUTTONDOWN => 1,
                            WM_RBUTTONDOWN => 2,
                            WM_MBUTTONDOWN => 4,
                            _ if (msg.wParam >> 16) as u16 == XBUTTON1 => 5,
                            _ => 6,
                        });
                        continue;
                    }
                    _ => {}
                }
            }
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    fn tick(&mut self) {
        let active = unsafe { GetForegroundWindow() };
        let focused = active == self.popup || belongs(active, self.pid);
        if !focused {
            self.detach();
            if unsafe { IsWindowVisible(self.popup) } != 0 {
                unsafe {
                    ShowWindow(self.popup, SW_HIDE);
                }
            }
            return;
        }
        if self.hook.is_null() {
            self.hook = unsafe {
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(shortcut), GetModuleHandleW(null()), 0)
            };
        }
        if active != self.popup {
            return;
        }
        if !belongs(self.game, self.pid) || unsafe { IsIconic(self.game) } != 0 {
            self.hide();
            return;
        }
        if self.rect() != Some(self.bounds) {
            self.draw();
        }
        let mut state = XINPUT_STATE::default();
        if unsafe { XInputGetState(0, &mut state) } != 0 {
            self.pad = 0;
            return;
        }
        let mut buttons = state.Gamepad.wButtons;
        if state.Gamepad.sThumbLY > 18000 {
            buttons |= XINPUT_GAMEPAD_DPAD_UP;
        }
        if state.Gamepad.sThumbLY < -18000 {
            buttons |= XINPUT_GAMEPAD_DPAD_DOWN;
        }
        let pressed = buttons & !self.pad;
        self.pad = buttons;
        if self.panel.binding() {
            if pressed & XINPUT_GAMEPAD_B != 0 {
                self.input(27);
            }
            return;
        }
        for (mask, vk) in [
            (XINPUT_GAMEPAD_B, 27),
            (XINPUT_GAMEPAD_A, 13),
            (XINPUT_GAMEPAD_DPAD_UP, 38),
            (XINPUT_GAMEPAD_DPAD_DOWN, 40),
            (XINPUT_GAMEPAD_DPAD_LEFT, 37),
            (XINPUT_GAMEPAD_DPAD_RIGHT, 39),
            (XINPUT_GAMEPAD_LEFT_SHOULDER, 33),
            (XINPUT_GAMEPAD_RIGHT_SHOULDER, 34),
        ] {
            if pressed & mask != 0 {
                self.input(vk);
                break;
            }
        }
    }
    fn input(&mut self, vk: u8) {
        if self.panel.key(vk) {
            self.hide();
        } else {
            self.draw();
        }
    }
    fn toggle(&mut self) {
        let fg = unsafe { GetForegroundWindow() };
        if fg == self.popup {
            self.hide();
            return;
        }
        if !belongs(fg, self.pid) {
            return;
        }
        self.game = fg;
        self.panel.cancel();
        self.pad = u16::MAX;
        if self.draw() {
            unsafe {
                ShowWindow(self.popup, SW_SHOW);
                SetForegroundWindow(self.popup);
            }
        }
    }
    fn hide(&mut self) {
        self.panel.cancel();
        unsafe {
            if GetForegroundWindow() == self.popup && belongs(self.game, self.pid) {
                SetForegroundWindow(self.game);
            }
            ShowWindow(self.popup, SW_HIDE);
        }
    }
    fn detach(&mut self) {
        if !self.hook.is_null() {
            unsafe {
                UnhookWindowsHookEx(self.hook);
            }
            self.hook = null_mut();
            PRESSED.set(false);
        }
    }
    fn rect(&self) -> Option<(i32, i32, i32, i32)> {
        let mut origin = POINT::default();
        let mut rect = RECT::default();
        unsafe {
            if GetClientRect(self.game, &mut rect) == 0
                || ClientToScreen(self.game, &mut origin) == 0
            {
                return None;
            }
        }
        (rect.right > 0 && rect.bottom > 0).then_some((origin.x, origin.y, rect.right, rect.bottom))
    }
    fn draw(&mut self) -> bool {
        let Some((x, y, width, height)) = self.rect() else {
            return false;
        };
        let Some(pic) = self.panel.image(width as u32, height as u32) else {
            return false;
        };
        self.bounds = (x, y, width, height);
        let (w, h) = (pic.width as i32, pic.height as i32);
        let pixels = pic
            .pixels
            .into_iter()
            .map(|[r, g, b]| [b, g, r, 0])
            .collect();
        IMAGE.set(Some(Frame { w, h, pixels }));
        unsafe {
            SetWindowPos(
                self.popup,
                HWND_TOPMOST,
                x + (width - w) / 2,
                y + (height - h) / 2,
                w,
                h,
                SWP_NOACTIVATE,
            );
            InvalidateRect(self.popup, null(), 0);
        }
        true
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        TARGET.set((0, null_mut()));
        self.detach();
        unsafe {
            KillTimer(self.popup, 1);
            DestroyWindow(self.popup);
        }
    }
}
