//! A window for trying blocks against, on a secondary monitor (without one, outside the
//! desktop) and without taking the keyboard.
//! `block_target <mode> [place]` prints `ready <hwnd>` and then what happens to it, a line each,
//! and ends by itself after 40 seconds.
//!
//! Modes: `closes`, `refuses`, `asks` (a question window of its own on close), `hides`,
//! `restores` (refuses, and comes back after being minimized), `hangs` (stops answering).
//! With BLOCK_TARGET_FRONT set it tells Windows' listeners that it came to the front, again after
//! it was restored, and prints the times. The keyboard stays where it is.

use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use end_recorder::win::{set_dpi_aware, wide};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, TRUE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    COLOR_WINDOW, EnumDisplayMonitors, GetMonitorInfoW, HBRUSH, HDC, HMONITOR, MONITORINFO,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Accessibility::NotifyWinEvent;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EVENT_SYSTEM_FOREGROUND,
    GetMessageW, MSG, PostQuitMessage, RegisterClassW, SIZE_MINIMIZED, SW_HIDE, SW_SHOWNOACTIVATE,
    SetTimer, ShowWindow, TranslateMessage, WM_CLOSE, WM_DESTROY, WM_SIZE, WM_TIMER, WNDCLASSW,
    WS_OVERLAPPEDWINDOW, WS_POPUP,
};

const END: usize = 1;
const COME_BACK: usize = 2;
const HANG: usize = 3;

/// Say that the window came to the front, when asked to.
fn front(hwnd: HWND) {
    if std::env::var_os("BLOCK_TARGET_FRONT").is_some() {
        println!("front {}", now_ms());
        // SAFETY: an event about a window of this process. 0, 0: the window itself.
        unsafe { NotifyWinEvent(EVENT_SYSTEM_FOREGROUND, hwnd, 0, 0) };
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

static MODE: OnceLock<String> = OnceLock::new();
static PLACE: OnceLock<(i32, i32)> = OnceLock::new();

unsafe extern "system" fn secondary(monitor: HMONITOR, _: HDC, _: *mut RECT, found: LPARAM) -> i32 {
    // SAFETY: `found` is the value of the running enumeration; `info` is sized.
    unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        // 1: MONITORINFOF_PRIMARY.
        if GetMonitorInfoW(monitor, &mut info) != 0 && info.dwFlags & 1 == 0 {
            *(found as *mut Option<(i32, i32)>) = Some((info.rcWork.left, info.rcWork.top));
        }
    }
    TRUE
}

unsafe fn create(title: &str, style: u32, offset: i32, owner: HWND) -> HWND {
    let (class, title) = (wide("EndrollBlockTarget"), wide(title));
    let &(x, y) = PLACE.get().expect("placed");
    // SAFETY: the class is registered; the strings are null-terminated.
    unsafe {
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            style,
            x + offset,
            y + offset,
            360,
            200,
            owner,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        hwnd
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let mode = MODE.get().map(String::as_str).unwrap_or_default();
    static QUESTION: OnceLock<usize> = OnceLock::new();
    // The question itself has no behaviour.
    if QUESTION.get() == Some(&(hwnd as usize)) {
        // SAFETY: the message is passed on as it came.
        return unsafe { DefWindowProcW(hwnd, msg, w, l) };
    }
    // SAFETY: plain calls on the window of this thread.
    unsafe {
        match msg {
            WM_CLOSE => {
                if std::env::var_os("BLOCK_TARGET_FRONT").is_some() {
                    println!("asked {}", now_ms());
                }
                println!("close-requested");
                match mode {
                    "refuses" | "restores" => {}
                    "hides" => {
                        ShowWindow(hwnd, SW_HIDE);
                        println!("hidden");
                    }
                    "asks" => {
                        if QUESTION.get().is_none() {
                            // As a modal dialog does, without taking the keyboard.
                            EnableWindow(hwnd, 0);
                            let question = create("Save changes?", WS_POPUP, 60, hwnd);
                            let _ = QUESTION.set(question as usize);
                            println!("question");
                        }
                    }
                    _ => {
                        DestroyWindow(hwnd);
                    }
                }
                0
            }
            WM_SIZE => {
                if w == SIZE_MINIMIZED as usize {
                    println!("minimized");
                    if mode == "restores" {
                        SetTimer(hwnd, COME_BACK, 500, None);
                    }
                }
                0
            }
            WM_TIMER => {
                match w {
                    COME_BACK => {
                        windows_sys::Win32::UI::WindowsAndMessaging::KillTimer(hwnd, COME_BACK);
                        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                        println!("restored");
                        front(hwnd);
                    }
                    HANG => {
                        println!("hanging");
                        std::thread::sleep(std::time::Duration::from_secs(20));
                        std::process::exit(0);
                    }
                    _ => std::process::exit(0),
                }
                0
            }
            WM_DESTROY => {
                println!("destroyed");
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

fn main() {
    set_dpi_aware();
    let mut args = std::env::args().skip(1);
    let mode = args.next().unwrap_or_else(|| "closes".into());
    let place: i32 = args.next().and_then(|p| p.parse().ok()).unwrap_or(0);
    let mut monitor: Option<(i32, i32)> = None;
    // SAFETY: the value outlives the enumeration; the class outlives its windows.
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(secondary),
            &mut monitor as *mut _ as LPARAM,
        );
        // Without a second monitor: outside the desktop, so never on the primary one.
        let (x, y) = monitor.unwrap_or((-3000, -3000));
        let _ = PLACE.set((x + 40 + place * 40, y + 40 + place * 40));
        let _ = MODE.set(mode.clone());
        let class = wide("EndrollBlockTarget");
        let mut info: WNDCLASSW = std::mem::zeroed();
        info.lpfnWndProc = Some(procedure);
        info.hInstance = GetModuleHandleW(null());
        info.lpszClassName = class.as_ptr();
        info.hbrBackground = (COLOR_WINDOW + 1) as HBRUSH;
        RegisterClassW(&info);
        let title = format!("Endroll block target ({mode})");
        let hwnd = create(&title, WS_OVERLAPPEDWINDOW, 0, null_mut());
        SetTimer(hwnd, END, 40_000, None);
        if mode == "hangs" {
            SetTimer(hwnd, HANG, 300, None);
        }
        println!("ready {}", hwnd as isize);
        front(hwnd);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
