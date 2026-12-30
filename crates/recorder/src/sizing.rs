//! The user's list of open windows and their sizes.
//!
//! A size here is that of the visible frame, which is also the size of the window's picture. Windows
//! itself counts in invisible borders, so every size is translated and the result is measured.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use end_core::ipc::WindowInfo;
use end_core::{Settings, Size};
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT, TRUE};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromWindow,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, GetWindowRect, IsHungAppWindow, IsIconic, IsWindow, IsZoomed,
    SW_SHOWMINIMIZED, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, SWP_ASYNCWINDOWPOS,
    SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER, SetWindowPlacement, SetWindowPos,
    ShowWindowAsync, WINDOWPLACEMENT, WPF_ASYNCWINDOWPLACEMENT,
};

use crate::video::Videos;
use crate::windows::{self, AppWindow};

/// How long a program gets to take on a size.
const PATIENCE: Duration = Duration::from_millis(500);
const LOOK_EVERY: Duration = Duration::from_millis(20);

/// Where a window was before its first new size, with the process it belonged to: Windows uses
/// handles again.
struct Before {
    pid: u32,
    placement: WINDOWPLACEMENT,
}
// SAFETY: plain numbers.
unsafe impl Send for Before {}

fn before() -> std::sync::MutexGuard<'static, HashMap<isize, Before>> {
    static MAP: OnceLock<Mutex<HashMap<isize, Before>>> = OnceLock::new();
    MAP.get_or_init(Mutex::default).lock().unwrap()
}

/// The windows the taskbar shows, front to back, without those of Windows itself and Endroll.
pub fn list(settings: &Settings, videos: &Videos) -> Vec<WindowInfo> {
    let open = windows::open_windows();
    before().retain(|hwnd, b| open.iter().any(|w| w.hwnd == *hwnd && w.pid == b.pid));
    open.into_iter()
        .filter(|w| !w.system)
        .map(|w| {
            let title = windows::title(w.hwnd as HWND);
            let size = shown_size(w.hwnd as HWND);
            WindowInfo {
                hwnd: w.hwnd as i64,
                width: size.width,
                height: size.height,
                // SAFETY: plain query on a handle that may be stale.
                minimized: unsafe { IsIconic(w.hwnd as HWND) } != 0,
                elevated: w.elevated,
                excluded: settings.is_excluded(&w.exe),
                watched: settings.watch_rule(&w.exe, &title).is_some(),
                restorable: before().contains_key(&w.hwnd),
                video: videos.of(w.hwnd as i64),
                app: w.exe,
                app_name: w.name,
                title,
            }
        })
        .collect()
}

/// Give the window's visible frame this size, on a monitor where it fits. Returns the size it has
/// afterwards. Waits up to about a second for the program.
pub fn apply(hwnd: isize, size: Size) -> Result<Size, String> {
    let window = usable(hwnd)?;
    let handle = hwnd as HWND;
    let monitor = monitor_for(handle, size)?;
    remember(&window);
    // SAFETY: plain calls on a handle that may be stale.
    unsafe {
        if IsIconic(handle) != 0 || IsZoomed(handle) != 0 {
            ShowWindowAsync(handle, SW_SHOWNOACTIVATE);
            wait_until(|| IsIconic(handle) == 0 && IsZoomed(handle) == 0);
        }
    }
    // The second round corrects borders that changed with the scale of another monitor.
    for _ in 0..2 {
        let (outer, frame) = (outer_rect(handle)?, frame_rect(handle)?);
        if size_of_rect(&frame) == size && inside(&frame, &monitor) {
            break;
        }
        let x = place(frame.left, size.width, monitor.left, monitor.right);
        let y = place(frame.top, size.height, monitor.top, monitor.bottom);
        // SAFETY: as above; nothing waits for the other program.
        let sent = unsafe {
            SetWindowPos(
                handle,
                std::ptr::null_mut(),
                x - (frame.left - outer.left),
                y - (frame.top - outer.top),
                size.width as i32 + (frame.left - outer.left) + (outer.right - frame.right),
                size.height as i32 + (frame.top - outer.top) + (outer.bottom - frame.bottom),
                SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            )
        };
        if sent == 0 {
            return Err("Windows did not allow changing this window.".into());
        }
        wait_until(|| frame_rect(handle).is_ok_and(|f| size_of_rect(&f) == size));
    }
    frame_rect(handle).map(|f| size_of_rect(&f))
}

/// Put the window back to where it was before the first [`apply`].
pub fn restore(hwnd: isize) -> Result<Size, String> {
    let window = usable(hwnd)?;
    let known = before().remove(&hwnd).filter(|b| b.pid == window.pid);
    let mut placement = known
        .ok_or("There is no earlier size to go back to.")?
        .placement;
    placement.flags |= WPF_ASYNCWINDOWPLACEMENT;
    // The same states without taking the keyboard.
    placement.showCmd = match placement.showCmd as i32 {
        SW_SHOWMINIMIZED => SW_SHOWMINNOACTIVE,
        SW_SHOWNORMAL => SW_SHOWNOACTIVATE,
        other => other,
    } as u32;
    let handle = hwnd as HWND;
    let was = frame_rect(handle)?;
    // SAFETY: a complete structure; the handle may be stale, which only makes the call fail.
    if unsafe { SetWindowPlacement(handle, &placement) } == 0 {
        return Err("Windows did not allow changing this window.".into());
    }
    wait_until(|| frame_rect(handle).is_ok_and(|f| !same(&f, &was)));
    frame_rect(handle).map(|f| size_of_rect(&f))
}

fn usable(hwnd: isize) -> Result<AppWindow, String> {
    let window = windows::describe(hwnd)
        .filter(|w| !w.system)
        .ok_or("That window is not open any more.")?;
    if window.elevated {
        return Err(format!(
            "{} runs as administrator, so its window cannot be changed.",
            window.name
        ));
    }
    // SAFETY: plain query.
    if unsafe { IsHungAppWindow(hwnd as HWND) } != 0 {
        return Err(format!("{} is not responding.", window.name));
    }
    Ok(window)
}

fn remember(window: &AppWindow) {
    let mut map = before();
    if map.get(&window.hwnd).is_some_and(|b| b.pid == window.pid) {
        return;
    }
    // SAFETY: a sized structure; plain query.
    unsafe {
        let mut placement: WINDOWPLACEMENT = std::mem::zeroed();
        placement.length = size_of::<WINDOWPLACEMENT>() as u32;
        if GetWindowPlacement(window.hwnd as HWND, &mut placement) != 0 {
            map.insert(
                window.hwnd,
                Before {
                    pid: window.pid,
                    placement,
                },
            );
        }
    }
}

/// The part of a monitor that is free for windows: the window's own if the size fits there, else the
/// first where it does.
fn monitor_for(hwnd: HWND, size: Size) -> Result<RECT, String> {
    // SAFETY: plain query; any handle gives a monitor.
    let own = work_area(unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) });
    let areas = own.into_iter().chain(work_areas());
    let mut largest = Size {
        width: 0,
        height: 0,
    };
    for area in areas {
        let has = size_of_rect(&area);
        if has.width >= size.width && has.height >= size.height {
            return Ok(area);
        }
        if u64::from(has.width) * u64::from(has.height)
            > u64::from(largest.width) * u64::from(largest.height)
        {
            largest = has;
        }
    }
    Err(format!(
        "{} x {} does not fit on a monitor. The largest free area is {} x {}.",
        size.width, size.height, largest.width, largest.height
    ))
}

fn work_areas() -> Vec<RECT> {
    unsafe extern "system" fn collect(m: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> i32 {
        // SAFETY: `list` is the vector of the running enumeration.
        unsafe { (*(list as *mut Vec<HMONITOR>)).push(m) };
        TRUE
    }
    let mut monitors: Vec<HMONITOR> = Vec::new();
    // SAFETY: the vector outlives the enumeration.
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(collect),
            &mut monitors as *mut Vec<HMONITOR> as LPARAM,
        );
    }
    monitors.into_iter().filter_map(work_area).collect()
}

fn work_area(monitor: HMONITOR) -> Option<RECT> {
    // SAFETY: a sized structure; plain query.
    unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        (GetMonitorInfoW(monitor, &mut info) != 0).then_some(info.rcWork)
    }
}

/// The start of a stretch of `length` near `wanted` that lies between `from` and `to`.
fn place(wanted: i32, length: u32, from: i32, to: i32) -> i32 {
    wanted.min(to - length as i32).max(from)
}

fn size_of_rect(r: &RECT) -> Size {
    Size {
        width: (r.right - r.left).max(0) as u32,
        height: (r.bottom - r.top).max(0) as u32,
    }
}

fn inside(r: &RECT, area: &RECT) -> bool {
    r.left >= area.left && r.top >= area.top && r.right <= area.right && r.bottom <= area.bottom
}

fn same(a: &RECT, b: &RECT) -> bool {
    (a.left, a.top, a.right, a.bottom) == (b.left, b.top, b.right, b.bottom)
}

/// The size of the picture; while minimized, the size the window comes back to, borders included.
fn shown_size(hwnd: HWND) -> Size {
    // SAFETY: a sized structure; plain queries on a handle that may be stale.
    unsafe {
        if IsIconic(hwnd) != 0 {
            let mut placement: WINDOWPLACEMENT = std::mem::zeroed();
            placement.length = size_of::<WINDOWPLACEMENT>() as u32;
            GetWindowPlacement(hwnd, &mut placement);
            return size_of_rect(&placement.rcNormalPosition);
        }
    }
    frame_rect(hwnd).map(|f| size_of_rect(&f)).unwrap_or(Size {
        width: 0,
        height: 0,
    })
}

fn outer_rect(hwnd: HWND) -> Result<RECT, String> {
    // SAFETY: valid out-pointer.
    unsafe {
        let mut rect: RECT = std::mem::zeroed();
        if IsWindow(hwnd) == 0 || GetWindowRect(hwnd, &mut rect) == 0 {
            return Err("That window is not open any more.".into());
        }
        Ok(rect)
    }
}

/// What the user sees of the window, in pixels.
pub(crate) fn frame_rect(hwnd: HWND) -> Result<RECT, String> {
    // SAFETY: the out-value has the size passed.
    unsafe {
        let mut rect: RECT = std::mem::zeroed();
        let read = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&mut rect as *mut RECT).cast(),
            size_of::<RECT>() as u32,
        );
        if read == 0 {
            Ok(rect)
        } else {
            outer_rect(hwnd)
        }
    }
}

fn wait_until(done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() && start.elapsed() < PATIENCE {
        std::thread::sleep(LOOK_EVERY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizing_places_a_window_inside_the_free_area() {
        assert_eq!(place(100, 500, 0, 1000), 100, "stays where it fits");
        assert_eq!(place(800, 500, 0, 1000), 500, "moves in from the right");
        assert_eq!(place(-2200, 500, -2160, 0), -2160, "and from the left");
    }

    #[test]
    fn sizing_a_window_that_is_gone_says_so() {
        let size = Size {
            width: 800,
            height: 600,
        };
        assert!(apply(1, size).unwrap_err().contains("not open"));
        assert!(restore(1).unwrap_err().contains("not open"));
    }

    #[test]
    fn sizing_names_the_largest_area_when_nothing_fits() {
        let size = Size {
            width: 16_000,
            height: 16_000,
        };
        let message = monitor_for(std::ptr::null_mut(), size).err().unwrap();
        assert!(message.contains("does not fit"), "{message}");
    }
}
