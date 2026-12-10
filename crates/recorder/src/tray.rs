//! The main thread: a hidden window that owns the tray icon and receives session, power and
//! shutdown notifications.

use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering;
use std::sync::{Arc, OnceLock};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::{
    POWERBROADCAST_SETTING, RegisterPowerSettingNotification, RegisterSuspendResumeNotification,
};
use windows_sys::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows_sys::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, HICON, ICONINFO,
    MB_ICONWARNING, MB_OK, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG, MessageBoxW,
    PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PBT_APMSUSPEND, PBT_POWERSETTINGCHANGE,
    PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow,
    SetMenuDefaultItem, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
    TranslateMessage, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_DISPLAYCHANGE,
    WM_ENDSESSION, WM_LBUTTONUP, WM_NULL, WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_RBUTTONUP,
    WM_WTSSESSION_CHANGE, WNDCLASSW, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
};

use crate::log::log;
use crate::shared::{SUSPEND_ASLEEP, SUSPEND_DISPLAY_OFF, SUSPEND_LOCKED, Shared};
use crate::win::wide;

const WM_TRAY: u32 = WM_APP + 10;
const WM_REFRESH: u32 = WM_APP + 11;
const TRAY_ID: u32 = 1;
const CMD_OPEN: usize = 1;
const CMD_TOGGLE: usize = 2;
const CMD_EXIT: usize = 3;
const DEVICE_NOTIFY_WINDOW_HANDLE: u32 = 0;

struct Tray {
    shared: Arc<Shared>,
    taskbar_created: u32,
    icon_recording: HICON,
    icon_paused: HICON,
}

// Written once before the message loop starts, read only on the main thread afterwards.
struct TrayCell(Tray);
unsafe impl Sync for TrayCell {}
unsafe impl Send for TrayCell {}
static TRAY: OnceLock<TrayCell> = OnceLock::new();

/// Start the viewer executable that sits beside the recorder. The viewer is single-instance:
/// a second start only focuses the open window.
pub fn open_viewer() -> Result<(), String> {
    let exe = ch_core::paths::sibling_exe(ch_core::paths::VIEWER_EXE).ok_or_else(|| {
        format!(
            "{} was not found beside the recorder.",
            ch_core::paths::VIEWER_EXE
        )
    })?;
    std::process::Command::new(exe)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("The viewer could not be started: {e}"))
}

fn open_viewer_or_tell(hwnd: HWND) {
    if let Err(message) = open_viewer() {
        log(&message);
        let (text, title) = (wide(&message), wide("Chronicle"));
        // SAFETY: valid null-terminated strings.
        unsafe {
            MessageBoxW(hwnd, text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONWARNING);
        }
    }
}

/// Draw the tray icon: a ring with a red dot while recording, with pause bars otherwise.
fn draw_icon(size: usize, recording: bool) -> Vec<u8> {
    const SS: usize = 4; // supersampling per axis
    let mut px = vec![0u8; size * size * 4];
    let center = size as f32 / 2.0;
    let unit = size as f32;
    for y in 0..size {
        for x in 0..size {
            let (mut r, mut g, mut b, mut a) = (0f32, 0f32, 0f32, 0f32);
            for sy in 0..SS {
                for sx in 0..SS {
                    let fx = x as f32 + (sx as f32 + 0.5) / SS as f32 - center;
                    let fy = y as f32 + (sy as f32 + 0.5) / SS as f32 - center;
                    let d = (fx * fx + fy * fy).sqrt() / unit;
                    let color = if (0.36..=0.47).contains(&d) {
                        Some((176.0, 182.0, 190.0))
                    } else if recording && d <= 0.24 {
                        Some((229.0, 72.0, 77.0))
                    } else if !recording
                        && fy.abs() / unit <= 0.2
                        && (0.06..=0.16).contains(&(fx.abs() / unit))
                    {
                        Some((176.0, 182.0, 190.0))
                    } else {
                        None
                    };
                    if let Some((cr, cg, cb)) = color {
                        r += cr;
                        g += cg;
                        b += cb;
                        a += 1.0;
                    }
                }
            }
            if a > 0.0 {
                let i = (y * size + x) * 4;
                px[i] = (b / a) as u8;
                px[i + 1] = (g / a) as u8;
                px[i + 2] = (r / a) as u8;
                px[i + 3] = (a / (SS * SS) as f32 * 255.0) as u8;
            }
        }
    }
    px
}

fn make_icon(recording: bool) -> HICON {
    const SIZE: usize = 32;
    let pixels = draw_icon(SIZE, recording);
    let mask = [0u8; SIZE * SIZE / 8];
    // SAFETY: bitmaps are created from buffers of the stated size and deleted after the icon
    // has copied them.
    unsafe {
        let color = CreateBitmap(SIZE as i32, SIZE as i32, 1, 32, pixels.as_ptr().cast());
        let mono = CreateBitmap(SIZE as i32, SIZE as i32, 1, 1, mask.as_ptr().cast());
        let info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mono,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info);
        DeleteObject(color);
        DeleteObject(mono);
        icon
    }
}

/// The state in words, for the tooltip and the first menu line. When only one of screenshots
/// and time tracking is paused, it says which.
fn state_text(screenshots_paused: bool, tracking_paused: bool, suspended: u32) -> &'static str {
    if screenshots_paused && tracking_paused {
        "Chronicle: paused"
    } else if suspended & SUSPEND_LOCKED != 0 {
        "Chronicle: waiting (locked)"
    } else if suspended != 0 {
        "Chronicle: waiting (display off)"
    } else if screenshots_paused {
        "Chronicle: tracking time, screenshots paused"
    } else if tracking_paused {
        "Chronicle: taking screenshots, time tracking paused"
    } else {
        "Chronicle: recording"
    }
}

fn tooltip(shared: &Shared) -> &'static str {
    state_text(
        shared.is_screenshots_paused(),
        shared.is_tracking_paused(),
        shared.suspended(),
    )
}

/// Pause and Resume in the tray act on screenshots and time tracking together: Resume is
/// offered as soon as either is paused.
fn anything_paused(shared: &Shared) -> bool {
    shared.is_screenshots_paused() || shared.is_tracking_paused()
}

fn notify(hwnd: HWND, action: u32) {
    let Some(TrayCell(tray)) = TRAY.get() else {
        return;
    };
    // SAFETY: the structure is fully initialised and sized; the tooltip fits its buffer.
    unsafe {
        let mut data: NOTIFYICONDATAW = std::mem::zeroed();
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = hwnd;
        data.uID = TRAY_ID;
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = WM_TRAY;
        data.hIcon = if tray.shared.is_recording() {
            tray.icon_recording
        } else {
            tray.icon_paused
        };
        for (dst, src) in data.szTip.iter_mut().zip(wide(tooltip(&tray.shared))) {
            *dst = src;
        }
        Shell_NotifyIconW(action, &data);
    }
}

fn show_menu(hwnd: HWND, shared: &Shared) {
    // SAFETY: the menu is created, shown and destroyed here; strings outlive the calls.
    unsafe {
        let menu = CreatePopupMenu();
        let open = wide("Open viewer");
        let paused = anything_paused(shared);
        let toggle = wide(if paused {
            "Resume recording"
        } else {
            "Pause recording"
        });
        let exit = wide("Exit");
        let state = wide(&tooltip(shared).replace("Chronicle: ", "Status: "));
        AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, state.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, CMD_OPEN, open.as_ptr());
        AppendMenuW(menu, MF_STRING, CMD_TOGGLE, toggle.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        AppendMenuW(menu, MF_STRING, CMD_EXIT, exit.as_ptr());
        SetMenuDefaultItem(menu, CMD_OPEN as u32, 0);
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        // Required so the menu closes when the user clicks elsewhere.
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            hwnd,
            null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        match cmd as usize {
            CMD_OPEN => open_viewer_or_tell(hwnd),
            CMD_TOGGLE => shared.set_paused(!paused),
            CMD_EXIT => {
                DestroyWindow(hwnd);
            }
            _ => {}
        }
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let Some(TrayCell(tray)) = TRAY.get() else {
        // SAFETY: forwarding unchanged arguments.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    let shared = &tray.shared;
    match msg {
        WM_TRAY => {
            match lparam as u32 {
                WM_LBUTTONUP => open_viewer_or_tell(hwnd),
                WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd, shared),
                _ => {}
            }
            0
        }
        WM_REFRESH => {
            notify(hwnd, NIM_MODIFY);
            0
        }
        WM_WTSSESSION_CHANGE => {
            match wparam as u32 {
                WTS_SESSION_LOCK => shared.set_suspended(SUSPEND_LOCKED, true),
                WTS_SESSION_UNLOCK => {
                    shared.set_suspended(SUSPEND_LOCKED, false);
                    crate::input::request_hook_reinstall(shared);
                }
                _ => {}
            }
            0
        }
        WM_POWERBROADCAST => {
            match wparam as u32 {
                PBT_APMSUSPEND => shared.set_suspended(SUSPEND_ASLEEP, true),
                PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => {
                    shared.set_suspended(SUSPEND_ASLEEP, false);
                    crate::input::request_hook_reinstall(shared);
                }
                PBT_POWERSETTINGCHANGE => {
                    // SAFETY: for this event lparam points to a POWERBROADCAST_SETTING.
                    let setting = unsafe { &*(lparam as *const POWERBROADCAST_SETTING) };
                    let g = &setting.PowerSetting;
                    let d = &GUID_CONSOLE_DISPLAY_STATE;
                    let same = g.data1 == d.data1
                        && g.data2 == d.data2
                        && g.data3 == d.data3
                        && g.data4 == d.data4;
                    if same && setting.DataLength >= 1 {
                        // 0 = off, 1 = on, 2 = dimmed.
                        let off = setting.Data[0] == 0;
                        shared.set_suspended(SUSPEND_DISPLAY_OFF, off);
                        if !off {
                            crate::input::request_hook_reinstall(shared);
                        }
                    }
                }
                _ => {}
            }
            1
        }
        WM_DISPLAYCHANGE => {
            crate::input::request_hook_reinstall(shared);
            0
        }
        WM_QUERYENDSESSION => 1,
        WM_ENDSESSION => {
            if wparam != 0 {
                // SAFETY: destroying our own window ends the message loop and the recorder.
                unsafe { DestroyWindow(hwnd) };
            }
            0
        }
        WM_CLOSE => {
            // SAFETY: as above.
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_DESTROY => {
            notify(hwnd, NIM_DELETE);
            // SAFETY: unregistering what `run` registered; ends the message loop.
            unsafe {
                WTSUnRegisterSessionNotification(hwnd);
                PostQuitMessage(0);
            }
            0
        }
        _ if msg == tray.taskbar_created && msg != 0 => {
            // Explorer restarted: the icon is gone and must be added again.
            notify(hwnd, NIM_ADD);
            0
        }
        // SAFETY: forwarding unchanged arguments.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Ask the main thread to exit (from the control pipe).
pub fn request_exit(shared: &Shared) {
    let hwnd = shared.main_hwnd.load(Ordering::Relaxed);
    if hwnd != 0 {
        // SAFETY: posting to a window handle.
        unsafe {
            PostMessageW(hwnd as HWND, WM_CLOSE, 0, 0);
        }
    }
}

/// Create the tray window and run the main message loop until Exit.
pub fn run(shared: Arc<Shared>) {
    // SAFETY: standard window class, window and message loop; icons live in TRAY for the
    // whole run and are destroyed at the end.
    unsafe {
        let instance = GetModuleHandleW(null());
        let class_name = wide("ChronicleRecorder");
        let class = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance,
            lpszClassName: class_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&class);
        let _ = TRAY.set(TrayCell(Tray {
            shared: shared.clone(),
            taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            icon_recording: make_icon(true),
            icon_paused: make_icon(false),
        }));
        // A top-level window that is never shown: unlike a message-only window it receives
        // broadcasts (TaskbarCreated, display and session changes).
        let title = wide("Chronicle Recorder");
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            log("could not create the tray window");
            return;
        }
        shared.main_hwnd.store(hwnd as isize, Ordering::Relaxed);
        let listener_hwnd = hwnd as isize;
        shared.set_listener(Box::new(move || {
            PostMessageW(listener_hwnd as HWND, WM_REFRESH, 0, 0);
        }));
        WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        RegisterSuspendResumeNotification(hwnd, DEVICE_NOTIFY_WINDOW_HANDLE);
        RegisterPowerSettingNotification(
            hwnd,
            &GUID_CONSOLE_DISPLAY_STATE,
            DEVICE_NOTIFY_WINDOW_HANDLE,
        );
        notify(hwnd, NIM_ADD);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        shared.main_hwnd.store(0, Ordering::Relaxed);
        if let Some(TrayCell(tray)) = TRAY.get() {
            DestroyIcon(tray.icon_recording);
            DestroyIcon(tray.icon_paused);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_text_says_what_is_paused_when_only_one_is() {
        assert_eq!(state_text(false, false, 0), "Chronicle: recording");
        assert_eq!(state_text(true, true, 0), "Chronicle: paused");
        assert_eq!(
            state_text(true, false, 0),
            "Chronicle: tracking time, screenshots paused"
        );
        assert_eq!(
            state_text(false, true, 0),
            "Chronicle: taking screenshots, time tracking paused"
        );
        // Locked or asleep nothing runs, whatever is paused; a full pause still says so.
        assert_eq!(
            state_text(true, false, SUSPEND_LOCKED),
            "Chronicle: waiting (locked)"
        );
        assert_eq!(
            state_text(false, false, SUSPEND_ASLEEP),
            "Chronicle: waiting (display off)"
        );
        assert_eq!(state_text(true, true, SUSPEND_LOCKED), "Chronicle: paused");
    }

    #[test]
    fn tray_text_fits_the_tooltip_and_has_no_long_dash() {
        for (s, t) in [(false, false), (true, false), (false, true), (true, true)] {
            for suspended in [0, SUSPEND_LOCKED, SUSPEND_DISPLAY_OFF] {
                let text = state_text(s, t, suspended);
                // NOTIFYICONDATAW.szTip holds 128 UTF-16 units including the terminator.
                assert!(text.encode_utf16().count() < 128);
                assert!(!text.contains('\u{2014}'));
            }
        }
    }

    #[test]
    fn tray_toggle_resumes_both_as_soon_as_either_is_paused() {
        let (shared, _rx, _track) = crate::shared::testutil::shared(ch_core::Settings::default());
        assert!(!anything_paused(&shared));
        shared.set_tracking_paused(true);
        assert!(anything_paused(&shared));
        shared.set_paused(!anything_paused(&shared));
        assert!(!shared.is_screenshots_paused() && !shared.is_tracking_paused());
        shared.set_paused(!anything_paused(&shared));
        assert!(shared.is_paused());
    }
}
