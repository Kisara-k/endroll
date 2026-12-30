//! Tries `end_recorder::window_capture` on windows it opens itself and prints pass or fail lines
//! (AC51). It opens them on a secondary monitor without taking the keyboard, saves no picture,
//! and ends by itself in under a minute.
//!
//!     cargo run -p end-recorder --example window_trial

use std::ptr::{null, null_mut};
use std::sync::mpsc::{Sender, channel};
use std::thread::{JoinHandle, sleep};
use std::time::{Duration, Instant};

use end_core::{Settings, WindowMethod};
use end_recorder::capture::Frame;
use end_recorder::win::{set_dpi_aware, wide};
use end_recorder::window_capture::{Grabber, cut_out};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, TRUE, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, EnumDisplayMonitors, FillRect,
    GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, PAINTSTRUCT, TextOutW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GWLP_USERDATA, GetClientRect, GetMessageW, GetWindowLongPtrW, LWA_ALPHA,
    MF_STRING, MSG, PostMessageW, PostQuitMessage, RegisterClassW, SW_SHOWNOACTIVATE,
    SetLayeredWindowAttributes, SetWindowLongPtrW, ShowWindow, TPM_NOANIMATION, TPM_RETURNCMD,
    TrackPopupMenu, TranslateMessage, WM_APP, WM_CANCELMODE, WM_CLOSE, WM_DESTROY, WM_PAINT,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_OVERLAPPEDWINDOW, WS_POPUP,
};

const CLASS: &str = "EndrollWindowTrial";
const OPEN_MENU: u32 = WM_APP + 1;
const OPEN_POPUP: u32 = WM_APP + 2;
const CLOSE_POPUP: u32 = WM_APP + 3;

unsafe extern "system" fn secondary(m: HMONITOR, _: HDC, _: *mut RECT, at: LPARAM) -> i32 {
    // SAFETY: `at` is the option of the running enumeration; `info` is sized.
    unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        // Flag 1 is the primary monitor: nothing opens there.
        if GetMonitorInfoW(m, &mut info) != 0 && info.dwFlags & 1 == 0 {
            *(at as *mut Option<RECT>) = Some(info.rcWork);
        }
    }
    TRUE
}

/// Stripes and text, so that a wrong or shifted picture differs in many pixels.
unsafe fn paint(hwnd: HWND) {
    // SAFETY: called for WM_PAINT of this window; every object made is deleted.
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(hwnd, &mut ps);
        let mut client: RECT = std::mem::zeroed();
        GetClientRect(hwnd, &mut client);
        let base = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as u32;
        for i in 0..8 {
            let stripe = RECT {
                left: client.right * i / 8,
                right: client.right * (i + 1) / 8,
                ..client
            };
            let brush = CreateSolidBrush(base.wrapping_add(i as u32 * 0x0014_1008) & 0x00ff_ffff);
            FillRect(dc, &stripe, brush);
            DeleteObject(brush);
        }
        let text = wide("Endroll window trial 0123456789");
        for line in 0..10 {
            TextOutW(dc, 12, 12 + line * 28, text.as_ptr(), text.len() as i32 - 1);
        }
        EndPaint(hwnd, &ps);
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    static mut POPUP: HWND = null_mut();
    // SAFETY: plain calls for the window of this thread; only one window opens popups, so the
    // static is touched by one thread.
    unsafe {
        match msg {
            WM_PAINT => paint(hwnd),
            OPEN_MENU => {
                let menu = CreatePopupMenu();
                for (id, label) in ["Trial entry one", "Trial entry two", "Trial entry three"]
                    .iter()
                    .enumerate()
                {
                    AppendMenuW(menu, MF_STRING, id + 1, wide(label).as_ptr());
                }
                // Returns when the menu is closed; the window keeps answering meanwhile.
                TrackPopupMenu(
                    menu,
                    TPM_NOANIMATION | TPM_RETURNCMD,
                    w as i32,
                    l as i32,
                    0,
                    hwnd,
                    null(),
                );
                DestroyMenu(menu);
            }
            OPEN_POPUP => {
                POPUP = create(
                    WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
                    WS_POPUP,
                    [w as i32, l as i32, 220, 130],
                    hwnd,
                    0x0020_c0f0,
                );
                SetLayeredWindowAttributes(POPUP, 0, 160, LWA_ALPHA);
                ShowWindow(POPUP, SW_SHOWNOACTIVATE);
            }
            CLOSE_POPUP => {
                DestroyWindow(POPUP);
            }
            WM_CLOSE => {
                DestroyWindow(hwnd);
                PostQuitMessage(0);
            }
            WM_DESTROY => {}
            _ => return DefWindowProcW(hwnd, msg, w, l),
        }
    }
    0
}

unsafe fn create(ex: u32, style: u32, at: [i32; 4], owner: HWND, color: u32) -> HWND {
    let (class, title) = (wide(CLASS), wide("Endroll window trial"));
    // SAFETY: the strings are null-terminated; the class is registered before.
    unsafe {
        let hwnd = CreateWindowExW(
            ex,
            class.as_ptr(),
            title.as_ptr(),
            style,
            at[0],
            at[1],
            at[2],
            at[3],
            owner,
            null_mut(),
            null_mut(),
            null(),
        );
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, color as isize);
        hwnd
    }
}

struct TestWindow {
    hwnd: isize,
    thread: JoinHandle<()>,
    /// For a window that does not answer: ends the wait.
    release: Option<Sender<()>>,
}

impl TestWindow {
    /// A window on top that takes no keyboard. One that `hangs` never handles a message until
    /// it is closed.
    fn open(at: [i32; 4], color: u32, hangs: bool) -> Self {
        let (made, hwnd) = channel();
        let (release, held) = channel::<()>();
        let thread = std::thread::spawn(move || {
            // SAFETY: the window belongs to this thread, which also destroys it.
            unsafe {
                let window = create(
                    WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                    WS_OVERLAPPEDWINDOW,
                    at,
                    null_mut(),
                    color,
                );
                ShowWindow(window, SW_SHOWNOACTIVATE);
                let _ = made.send(window as isize);
                if hangs {
                    let _ = held.recv();
                    DestroyWindow(window);
                    return;
                }
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        });
        Self {
            hwnd: hwnd.recv().expect("a test window"),
            thread,
            release: hangs.then_some(release),
        }
    }

    fn post(&self, msg: u32, w: usize, l: isize) {
        // SAFETY: posting passes no memory.
        unsafe { PostMessageW(self.hwnd as HWND, msg, w, l) };
        sleep(Duration::from_millis(500));
    }

    fn close(self) {
        match self.release {
            Some(release) => drop(release),
            None => self.post(WM_CLOSE, 0, 0),
        }
        let _ = self.thread.join();
    }
}

fn frame_of(hwnd: isize) -> RECT {
    // SAFETY: the out-value has the size passed.
    unsafe {
        let mut rect: RECT = std::mem::zeroed();
        DwmGetWindowAttribute(
            hwnd as HWND,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&mut rect as *mut RECT).cast(),
            size_of::<RECT>() as u32,
        );
        rect
    }
}

/// Share of pixels that differ noticeably, in percent.
fn differs(a: &Frame, b: &Frame) -> f64 {
    if (a.width, a.height) != (b.width, b.height) {
        return 100.0;
    }
    let pixels = a.bgrx.as_chunks::<4>().0;
    let apart = pixels
        .iter()
        .zip(b.bgrx.as_chunks::<4>().0)
        .filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 16))
        .count();
    apart as f64 * 100.0 / pixels.len() as f64
}

struct Report {
    failed: u32,
}

impl Report {
    fn check(&mut self, name: &str, ok: bool, detail: String) {
        println!("{} {name} ({detail})", if ok { "pass" } else { "FAIL" });
        self.failed += u32::from(!ok);
    }
}

/// Pictures of the window by itself and as the screen shows it.
fn both(grabber: &mut Grabber, hwnd: isize, settings: &Settings) -> Result<(Frame, Frame), String> {
    let printed = grabber.print(hwnd, settings)?;
    let shown = cut_out(hwnd, settings)?.ok_or("the cut-out was refused")?;
    Ok((printed, shown))
}

fn run(work: RECT, report: &mut Report) -> Result<(), String> {
    let settings = Settings::default();
    let mut grabber = Grabber::default();
    let (x, y) = (work.left + 40, work.top + 40);
    let main = TestWindow::open([x, y, 640, 460], 0x00f0_d0a0, false);
    sleep(Duration::from_millis(700));

    let (plain, shown) = both(&mut grabber, main.hwnd, &settings)?;
    let share = differs(&plain, &shown);
    report.check(
        "an uncovered window equals the screen",
        share < 2.0,
        format!("{share:.2} % differ"),
    );
    // Duplicates are told by the exact bytes (R12).
    let again = grabber.print(main.hwnd, &settings)?;
    report.check(
        "an unchanged window gives the same picture again",
        again.bgrx == plain.bgrx,
        format!("{:.2} % differ", differs(&again, &plain)),
    );
    let frame = frame_of(main.hwnd);
    let size = (
        (frame.right - frame.left) as u32,
        (frame.bottom - frame.top) as u32,
    );
    report.check(
        "the picture has the size of the visible frame",
        (plain.width, plain.height) == size,
        format!(
            "{}x{}, frame {}x{}",
            plain.width, plain.height, size.0, size.1
        ),
    );

    let cover = TestWindow::open([x + 200, y + 100, 640, 460], 0x0030_6020, false);
    sleep(Duration::from_millis(700));
    let (printed, shown) = both(&mut grabber, main.hwnd, &settings)?;
    let (whole, hidden) = (differs(&printed, &plain), differs(&shown, &plain));
    report.check(
        "a covered window comes out whole",
        whole < 1.0 && hidden > 10.0,
        format!("print {whole:.2} %, screen {hidden:.2} % differ"),
    );
    let own = std::env::current_exe()
        .ok()
        .and_then(|p| Some(p.file_name()?.to_string_lossy().to_lowercase()))
        .ok_or("no own name")?;
    let excluding = Settings {
        excluded_apps: vec![own],
        ..Settings::default()
    };
    report.check(
        "no cut-out under an excluded application's window",
        cut_out(main.hwnd, &excluding)?.is_none(),
        "refused".into(),
    );
    cover.close();

    // Lower right of the window, where the menu stays inside it.
    main.post(OPEN_MENU, (x + 260) as usize, (y + 180) as isize);
    let (printed, shown) = both(&mut grabber, main.hwnd, &settings)?;
    main.post(WM_CANCELMODE, 0, 0);
    let (there, missing) = (differs(&printed, &shown), differs(&printed, &plain));
    report.check(
        "an open menu is in the picture",
        there < 2.0 && missing > 1.0,
        format!("screen {there:.2} %, without menu {missing:.2} % differ"),
    );

    main.post(OPEN_POPUP, (x + 320) as usize, (y + 220) as isize);
    let (printed, shown) = both(&mut grabber, main.hwnd, &settings)?;
    main.post(CLOSE_POPUP, 0, 0);
    let (there, missing) = (differs(&printed, &shown), differs(&printed, &plain));
    report.check(
        "a layered popup is in the picture",
        there < 2.0 && missing > 1.0,
        format!("screen {there:.2} %, without popup {missing:.2} % differ"),
    );

    let hung = TestWindow::open([x + 700, y, 320, 240], 0x0000_00c0, true);
    let at = Instant::now();
    let refused = grabber
        .pictures(hung.hwnd, WindowMethod::Window, false, &settings)
        .is_err();
    let waited = at.elapsed();
    report.check(
        "a hung window is given up within a second",
        refused && waited < Duration::from_secs(1),
        format!("{} ms", waited.as_millis()),
    );
    let at = Instant::now();
    let next = grabber.print(main.hwnd, &settings);
    let waited = at.elapsed();
    report.check(
        "and does not block the next picture",
        next.is_ok() && waited < Duration::from_secs(1),
        format!("{} ms", waited.as_millis()),
    );
    hung.close();
    main.close();
    Ok(())
}

fn main() {
    set_dpi_aware();
    let mut work: Option<RECT> = None;
    // SAFETY: the option outlives the enumeration.
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(secondary),
            &mut work as *mut Option<RECT> as LPARAM,
        );
    }
    let Some(work) = work else {
        println!("skipped: there is no secondary monitor to open test windows on");
        return;
    };
    std::thread::spawn(|| {
        sleep(Duration::from_secs(45));
        println!("FAIL the trial did not end in time");
        std::process::exit(2);
    });
    let class = wide(CLASS);
    // SAFETY: the class name outlives the registration; the procedure has the right shape.
    unsafe {
        let mut info: WNDCLASSW = std::mem::zeroed();
        info.lpfnWndProc = Some(procedure);
        info.lpszClassName = class.as_ptr();
        RegisterClassW(&info);
    }
    let mut report = Report { failed: 0 };
    if let Err(e) = run(work, &mut report) {
        report.check("the trial runs", false, e);
    }
    if report.failed > 0 {
        std::process::exit(1);
    }
}
