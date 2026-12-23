//! End-to-end smoke test of the real recorder with injected input.
//!
//!     cargo build -p end-recorder
//!     cargo run -p end-recorder --example input_smoke
//!
//! It starts the recorder executable from the same target directory with a private home
//! directory, opens a small topmost test window, injects clicks, a drag, wheel scrolling,
//! typing and keys into that window with `SendInput`, and checks the archive entries that
//! result. Injected input passes through the same low-level hooks as hardware input. It takes
//! over the mouse and keyboard focus for about 20 seconds; keys are only sent while the test
//! window is in front.

use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use end_core::ipc::{self, Request, Response, Status};
use end_core::{Archive, Settings, Shot};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, GetMonitorInfoW,
    InvalidateRect, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow, PAINTSTRUCT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP, MOUSEEVENTF_LEFTDOWN,
    MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
    GetForegroundWindow, GetWindowRect, KillTimer, MSG, PM_REMOVE, PeekMessageW, RegisterClassW,
    SW_SHOW, SetCursorPos, SetForegroundWindow, SetTimer, ShowWindow, TranslateMessage, WM_CHAR,
    WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEWHEEL, WM_PAINT, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSW,
    WS_EX_TOPMOST, WS_OVERLAPPEDWINDOW,
};

const TITLE_A: &str = "AA smoke window A";
const TITLE_B: &str = "AA smoke window B";
const VK_SHIFT: u16 = 0x10;
const VK_CONTROL: u16 = 0x11;
const VK_MENU: u16 = 0x12;
const VK_RETURN: u16 = 0x0D;

/// Every input the window sees changes its colour, like an application reacting to input.
static REACTIONS: AtomicU32 = AtomicU32::new(0);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        match msg {
            // Enter is handled like an application that needs a moment to render the result
            // (send a message, load a page). The recorder's capture of the typed text races
            // that repaint; see docs/ARCHITECTURE.md.
            WM_KEYDOWN if wparam == VK_RETURN as usize => {
                let delay = std::env::var("ENDROLL_SMOKE_ENTER_DELAY_MS")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(30);
                SetTimer(hwnd, 1, delay, None);
                0
            }
            WM_TIMER => {
                KillTimer(hwnd, 1);
                REACTIONS.fetch_add(1, Ordering::Relaxed);
                InvalidateRect(hwnd, null(), 1);
                0
            }
            WM_LBUTTONUP | WM_KEYDOWN | WM_SYSKEYDOWN | WM_CHAR | WM_MOUSEWHEEL => {
                REACTIONS.fetch_add(1, Ordering::Relaxed);
                InvalidateRect(hwnd, null(), 1);
                0
            }
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(hwnd, &mut ps);
                let n = REACTIONS.load(Ordering::Relaxed);
                let color = (n.wrapping_mul(2_654_435_761) >> 8) & 0x00FF_FFFF;
                let brush = CreateSolidBrush(color);
                FillRect(dc, &ps.rcPaint, brush);
                DeleteObject(brush);
                EndPaint(hwnd, &ps);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

fn pump(ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        loop {
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if Instant::now() >= end {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn create_window(title: &str, x: i32) -> HWND {
    unsafe {
        let instance = GetModuleHandleW(null());
        let class_name = wide("AASmokeWindow");
        let class = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance,
            lpszClassName: class_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST,
            class_name.as_ptr(),
            wide(title).as_ptr(),
            WS_OVERLAPPEDWINDOW,
            x,
            120,
            700,
            500,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        ShowWindow(hwnd, SW_SHOW);
        hwnd
    }
}

fn key(vk: u16, up: bool) {
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) };
}

fn tap(vk: u16) {
    key(vk, false);
    key(vk, true);
}

fn mouse(flags: u32, dx: i32, dy: i32, data: i32) {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data as u32,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) };
}

/// Bring a window to the front. An injected Alt press lifts the foreground lock.
fn focus(hwnd: HWND) -> bool {
    for _ in 0..10 {
        unsafe {
            if GetForegroundWindow() == hwnd {
                return true;
            }
            tap(VK_MENU);
            SetForegroundWindow(hwnd);
        }
        pump(150);
    }
    unsafe { GetForegroundWindow() == hwnd }
}

fn center_cursor(hwnd: HWND) {
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(hwnd, &mut r);
        SetCursorPos((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    }
}

fn status() -> Option<Status> {
    match ipc::send(Request::Status) {
        Ok(Response::Ok { status }) => Some(status),
        _ => None,
    }
}

struct Checks {
    failed: u32,
}

impl Checks {
    fn check(&mut self, name: &str, ok: bool, detail: impl std::fmt::Display) {
        println!("{} {name}: {detail}", if ok { "PASS" } else { "FAIL" });
        if !ok {
            self.failed += 1;
        }
    }
}

fn shots(dir: &Path) -> Vec<Shot> {
    let archive = Archive::open(dir).expect("archive");
    let mut all = Vec::new();
    for day in archive.days().unwrap().iter().rev() {
        all.extend(archive.shots_for_day(day.day).unwrap());
    }
    all
}

/// Triggers of the entries added since `from`, in order.
fn new_triggers(dir: &Path, from: usize) -> Vec<String> {
    shots(dir)[from..]
        .iter()
        .map(|s| s.trigger.clone())
        .collect()
}

fn main() {
    end_recorder::win::set_dpi_aware();
    let exe = std::env::current_exe().unwrap();
    let recorder: PathBuf = exe
        .parent()
        .and_then(Path::parent)
        .unwrap()
        .join(end_core::paths::RECORDER_EXE);
    assert!(
        recorder.is_file(),
        "build the recorder first: {}",
        recorder.display()
    );

    // A private home: own settings, archive, pipe and mutex.
    let home = std::env::temp_dir().join(format!("ch-smoke-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    // SAFETY: single-threaded at this point.
    unsafe { std::env::set_var(end_core::paths::HOME_ENV, &home) };
    let settings = Settings {
        click_delay_ms: 150,
        key_delay_ms: 150,
        window_delay_ms: 200,
        typing_pause_ms: 600,
        scroll_interval_ms: 500,
        scroll_settle_ms: 300,
        periodic_interval_s: 0,
        quality: 60,
        ..Settings::default()
    };
    settings.save().unwrap();
    let archive_dir = settings.archive_path();

    let mut child = std::process::Command::new(&recorder)
        .arg("--background")
        .spawn()
        .expect("start recorder");
    let mut c = Checks { failed: 0 };
    let started = (0..50).any(|_| {
        std::thread::sleep(Duration::from_millis(100));
        status().is_some()
    });
    c.check("recorder answers on the control pipe", started, "");
    if !started {
        let _ = child.kill();
        std::process::exit(1);
    }
    c.check(
        "screenshots are off at the start, time tracking is not",
        status().is_some_and(|s| s.screenshots_paused && !s.tracking_paused),
        "",
    );
    let _ = ipc::send(Request::ResumeScreenshots);

    let mut saved = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut saved) };
    let a = create_window(TITLE_A, 120);
    if !focus(a) {
        println!("FAIL could not bring the test window to the front; nothing was injected");
        let _ = ipc::send(Request::Exit);
        std::process::exit(1);
    }
    center_cursor(a);
    pump(1500); // start-up and window captures settle
    let mut seen = shots(&archive_dir).len();
    c.check(
        "start-up produced a capture of the test window",
        shots(&archive_dir).iter().any(|s| s.title == TITLE_A),
        format!("{seen} entries"),
    );

    // Plain pointer movement: nothing.
    for _ in 0..20 {
        mouse(MOUSEEVENTF_MOVE, 2, 0, 0);
        pump(10);
    }
    pump(700);
    let t = new_triggers(&archive_dir, seen);
    c.check(
        "pointer movement alone captures nothing",
        t.is_empty(),
        format!("{t:?}"),
    );

    // Click.
    center_cursor(a);
    mouse(MOUSEEVENTF_LEFTDOWN, 0, 0, 0);
    pump(40);
    mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0);
    pump(900);
    let t = new_triggers(&archive_dir, seen);
    c.check("click", t == ["click"], format!("{t:?}"));
    seen += t.len();

    // Drag.
    mouse(MOUSEEVENTF_LEFTDOWN, 0, 0, 0);
    for _ in 0..12 {
        mouse(MOUSEEVENTF_MOVE, 6, 3, 0);
        pump(15);
    }
    mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0);
    pump(900);
    let t = new_triggers(&archive_dir, seen);
    c.check("drag", t == ["drag"], format!("{t:?}"));
    seen += t.len();

    // Continuous scrolling for about 1.6 s: throttled captures plus the final position.
    center_cursor(a);
    let scroll_start = Instant::now();
    for _ in 0..32 {
        mouse(MOUSEEVENTF_WHEEL, 0, 0, -120);
        pump(50);
    }
    let scroll_time = scroll_start.elapsed().as_millis() as usize;
    pump(1200);
    let t = new_triggers(&archive_dir, seen);
    let mid = t.iter().filter(|x| *x == "scroll").count();
    c.check(
        "scrolling is throttled to one capture per 500 ms",
        mid >= 2 && mid <= scroll_time / 500 + 1,
        format!("{t:?} in {scroll_time} ms"),
    );
    c.check(
        "final scroll position is captured",
        t.last().map(String::as_str) == Some("scroll_end"),
        "",
    );
    seen += t.len();

    // Typing, then a pause.
    assert!(focus(a), "test window lost the foreground");
    for _ in 0..6 {
        tap(0x41);
        pump(80);
    }
    pump(1500);
    let t = new_triggers(&archive_dir, seen);
    c.check(
        "typing is captured once after the pause",
        t == ["typing_pause"],
        format!("{t:?}"),
    );
    seen += t.len();

    // Typing followed immediately by Enter: before and after.
    assert!(focus(a));
    for _ in 0..3 {
        tap(0x42);
        pump(80);
    }
    tap(VK_RETURN);
    pump(1200);
    let t = new_triggers(&archive_dir, seen);
    c.check(
        "typing is captured before Enter, and the result after",
        t == ["typing_pause", "action_key"],
        format!("{t:?}"),
    );
    seen += t.len();

    // A modifier on its own: nothing.
    tap(VK_SHIFT);
    tap(VK_CONTROL);
    pump(900);
    let t = new_triggers(&archive_dir, seen);
    c.check(
        "modifier-only input captures nothing",
        t.is_empty(),
        format!("{t:?}"),
    );

    // A shortcut.
    assert!(focus(a));
    key(VK_CONTROL, false);
    tap(0x4A);
    key(VK_CONTROL, true);
    pump(900);
    let t = new_triggers(&archive_dir, seen);
    c.check("shortcut", t == ["shortcut"], format!("{t:?}"));
    seen += t.len();

    // Foreground change.
    let b = create_window(TITLE_B, 900);
    let focused = focus(b);
    pump(1200);
    let new: Vec<Shot> = shots(&archive_dir)[seen..].to_vec();
    c.check(
        "foreground change is captured with the new window's title",
        focused && new.last().is_some_and(|s| s.title == TITLE_B),
        format!(
            "{:?}",
            new.iter()
                .map(|s| (&s.trigger, &s.title))
                .collect::<Vec<_>>()
        ),
    );
    seen += new.len();

    // Pause: input is ignored. Resume: one capture.
    let _ = ipc::send(Request::Pause);
    center_cursor(b);
    mouse(MOUSEEVENTF_LEFTDOWN, 0, 0, 0);
    mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0);
    pump(900);
    let t = new_triggers(&archive_dir, seen);
    c.check(
        "nothing is captured while paused",
        t.is_empty() && status().is_some_and(|s| s.paused),
        format!("{t:?}"),
    );
    let _ = ipc::send(Request::Resume);
    pump(1000);
    let t = new_triggers(&archive_dir, seen);
    c.check("resume captures once", t == ["resume"], format!("{t:?}"));

    // Stored images: native monitor resolution, a real WebP file, application metadata.
    let all = shots(&archive_dir);
    let (mw, mh) = unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromWindow(a, MONITOR_DEFAULTTOPRIMARY), &mut info);
        (
            (info.rcMonitor.right - info.rcMonitor.left) as u32,
            (info.rcMonitor.bottom - info.rcMonitor.top) as u32,
        )
    };
    let click = all.iter().find(|s| s.trigger == "click").cloned();
    if let Some(s) = &click {
        let file = std::fs::read(archive_dir.join(&s.path)).unwrap_or_default();
        c.check(
            "image is a WebP file at native monitor resolution",
            file.len() as u64 == s.bytes
                && file.get(8..12) == Some(b"WEBP".as_slice())
                && (s.width, s.height) == (mw, mh),
            format!(
                "{}x{} (monitor {mw}x{mh}), {} KB",
                s.width,
                s.height,
                s.bytes / 1024
            ),
        );
        c.check(
            "entry names the application and window",
            s.title == TITLE_A && s.app.starts_with("input_smoke"),
            format!("{} / {} / {}", s.app, s.app_name, s.title),
        );
    } else {
        c.check("a click entry exists to inspect", false, "");
    }

    // Counters and exit.
    if let Some(st) = status() {
        let k = &st.counters;
        c.check(
            "status counters saw the input",
            k.clicks >= 2 && k.drags >= 1 && k.wheel >= 32 && k.typing_keys >= 9,
            format!(
                "clicks {} drags {} wheel {} typing {} action {} shortcuts {} windows {} | captured {} stored {} duplicates {} dropped {} errors {}",
                k.clicks, k.drags, k.wheel, k.typing_keys, k.action_keys, k.shortcuts,
                k.window_changes, k.captured, k.stored, k.duplicates, k.dropped, k.errors
            ),
        );
        c.check("no capture or store errors", k.errors == 0, k.errors);
    }
    unsafe {
        DestroyWindow(a);
        DestroyWindow(b);
        SetCursorPos(saved.x, saved.y);
    }
    let _ = ipc::send(Request::Exit);
    let exited = (0..50).any(|_| {
        std::thread::sleep(Duration::from_millis(100));
        matches!(child.try_wait(), Ok(Some(_)))
    });
    c.check("exit command ends the recorder", exited, "");
    c.check("control pipe is gone after exit", status().is_none(), "");
    if !exited {
        let _ = child.kill();
    }

    println!("archive kept for inspection: {}", archive_dir.display());
    if c.failed > 0 {
        println!("{} check(s) failed", c.failed);
        std::process::exit(1);
    }
    println!("all checks passed");
}
