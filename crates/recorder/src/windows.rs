//! Other programs' windows, for blocks: which there are, whose they are, asking them to close and
//! minimizing them. The only place that touches them; nothing here ends a process.
//!
//! No call sends a message and waits for the answer, so a hung program holds nothing up, and a
//! window that is gone meanwhile makes a call return nothing or false.

use std::ptr::null_mut;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, HWND, LPARAM, MAX_PATH, TRUE};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, OpenProcess, OpenProcessToken,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, FindWindowExW, GW_OWNER, GWL_EXSTYLE, GetClassNameW,
    GetForegroundWindow, GetLastActivePopup, GetWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, PostMessageW,
    SC_CLOSE, SW_MINIMIZE, SW_RESTORE, SW_SHOWMINNOACTIVE, SetForegroundWindow, ShowWindowAsync,
    WM_SYSCOMMAND, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

use crate::win::wide;

/// A top-level window as the taskbar shows it, with the program it belongs to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppWindow {
    pub hwnd: isize,
    pub pid: u32,
    /// Executable name in lower case; of a Store application the program inside the frame.
    pub exe: String,
    pub name: String,
    /// When its process started, Unix milliseconds.
    pub started_ts: i64,
    /// Belongs to Windows itself (desktop, taskbar, Start, search, notifications, sign-in,
    /// permission prompts, Settings, Task Manager) or to Endroll: never touched.
    pub system: bool,
    /// Runs as administrator, so it cannot be asked or minimized.
    pub elevated: bool,
}

/// What became of a window that was asked to close.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closing {
    Gone,
    /// Not visible any more, but its program runs (hidden in the notification area).
    Hidden,
    /// It is disabled or shows a window of its own: it may be asking about unsaved work.
    Asking,
    Open,
}

/// Programs of Windows and of Endroll. File Explorer is told apart by its window class.
const SYSTEM_PROGRAMS: [&str; 17] = [
    "searchhost.exe",
    "searchapp.exe",
    "startmenuexperiencehost.exe",
    "shellexperiencehost.exe",
    "shellhost.exe",
    "textinputhost.exe",
    "lockapp.exe",
    "logonui.exe",
    "consent.exe",
    "credentialuibroker.exe",
    "systemsettings.exe",
    "taskmgr.exe",
    "applicationframehost.exe",
    "endroll.exe",
    "endroll-viewer.exe",
    "endroll-cli.exe",
    "endroll-browser.exe",
];
const STORE_FRAME: &str = "ApplicationFrameWindow";
const STORE_CONTENT: &str = "Windows.UI.Core.CoreWindow";

/// The windows there are, front to back.
pub fn open_windows() -> Vec<AppWindow> {
    let mut handles: Vec<HWND> = Vec::new();
    // SAFETY: the callback only pushes to the vector, which outlives the enumeration.
    unsafe {
        EnumWindows(Some(collect), &mut handles as *mut Vec<HWND> as LPARAM);
    }
    handles
        .into_iter()
        .filter_map(|h| describe(h as isize))
        .collect()
}

unsafe extern "system" fn collect(hwnd: HWND, list: LPARAM) -> i32 {
    // SAFETY: `list` is the vector of the running enumeration.
    unsafe { (*(list as *mut Vec<HWND>)).push(hwnd) };
    TRUE
}

/// `None` when it is no window of an application.
pub fn describe(hwnd: isize) -> Option<AppWindow> {
    let handle = hwnd as HWND;
    if !on_taskbar(handle) {
        return None;
    }
    let class = class_name(handle);
    let mut pid = window_pid(handle);
    let mut process = Process::read(pid)?;
    let store = class == STORE_FRAME && process.exe == "applicationframehost.exe";
    if store {
        pid = store_program(handle, pid)?;
        process = Process::read(pid)?;
    }
    let system = SYSTEM_PROGRAMS.contains(&process.exe.as_str())
        || end_core::block::always_allowed(&process.exe)
        || (process.exe == "explorer.exe" && class != "CabinetWClass");
    let name = file_description(&process.path)
        // Store programs often have none; their frame is titled with the application's name.
        .or_else(|| {
            let title = title(handle);
            let last = title.rsplit(" - ").next().unwrap_or_default().trim();
            (store && !last.is_empty()).then(|| last.to_string())
        })
        .unwrap_or_else(|| process.exe.trim_end_matches(".exe").to_string());
    Some(AppWindow {
        hwnd,
        pid,
        exe: process.exe,
        name,
        started_ts: process.started_ts,
        system,
        elevated: process.elevated,
    })
}

/// Post the close button's command. False when Windows refuses it.
pub fn close(hwnd: isize) -> bool {
    // SAFETY: posting passes no memory; a stale handle only makes it fail.
    unsafe { PostMessageW(hwnd as HWND, WM_SYSCOMMAND, SC_CLOSE as usize, 0) != 0 }
}

/// Without waiting for the program. False when Windows refuses it.
pub fn minimize(hwnd: isize) -> bool {
    let hwnd = hwnd as HWND;
    // SAFETY: plain calls on a handle that may be stale.
    unsafe {
        if IsWindow(hwnd) == 0 {
            return false;
        }
        // Minimizing a hidden window would put it back on the taskbar.
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return true;
        }
        // The one in front hands the keyboard on; any other must not take it.
        let how = if GetForegroundWindow() == hwnd {
            SW_MINIMIZE
        } else {
            SW_SHOWMINNOACTIVE
        };
        ShowWindowAsync(hwnd, how) != 0
    }
}

pub fn closing(hwnd: isize) -> Closing {
    let hwnd = hwnd as HWND;
    // SAFETY: plain queries on a handle that may be stale.
    unsafe {
        if IsWindow(hwnd) == 0 {
            return Closing::Gone;
        }
        // 1: cloaked by the program itself, not for being on another virtual desktop.
        if IsWindowVisible(hwnd) == 0 || cloaked(hwnd) & 1 != 0 {
            return Closing::Hidden;
        }
        if IsWindowEnabled(hwnd) == 0 || has_own_window(hwnd) {
            return Closing::Asking;
        }
        Closing::Open
    }
}

/// Bring it to the front, for "show me the question".
pub fn show(hwnd: isize) {
    let hwnd = hwnd as HWND;
    // SAFETY: plain calls on a handle that may be stale.
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindowAsync(hwnd, SW_RESTORE);
        }
        // Its question, when it has one.
        let popup = GetLastActivePopup(hwnd);
        SetForegroundWindow(if popup.is_null() { hwnd } else { popup });
    }
}

/// Whether the taskbar has a button for it.
fn on_taskbar(hwnd: HWND) -> bool {
    // SAFETY: plain queries on a handle that may be stale.
    unsafe {
        if IsWindowVisible(hwnd) == 0 {
            return false;
        }
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if style & WS_EX_TOOLWINDOW != 0 {
            return false;
        }
        if style & WS_EX_APPWINDOW == 0
            && (style & WS_EX_NOACTIVATE != 0 || !GetWindow(hwnd, GW_OWNER).is_null())
        {
            return false;
        }
        cloaked(hwnd) == 0
    }
}

fn cloaked(hwnd: HWND) -> u32 {
    let mut value = 0u32;
    // SAFETY: the out-value has the size passed. It stays 0 when the call fails.
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            (&mut value as *mut u32).cast(),
            size_of::<u32>() as u32,
        );
    }
    value
}

/// A visible window owned by this one, other than tool windows and empty helpers.
fn has_own_window(owner: HWND) -> bool {
    let mut all: Vec<HWND> = Vec::new();
    // SAFETY: as in `open_windows`; the queries take handles that may be stale, and `rect` is
    // a valid out-pointer.
    unsafe {
        EnumWindows(Some(collect), &mut all as *mut Vec<HWND> as LPARAM);
        all.into_iter().any(|w| {
            let mut rect = std::mem::zeroed();
            GetWindow(w, GW_OWNER) == owner
                && IsWindowVisible(w) != 0
                && GetWindowLongPtrW(w, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0
                && cloaked(w) == 0
                && GetWindowRect(w, &mut rect) != 0
                && rect.right > rect.left
                && rect.bottom > rect.top
        })
    }
}

fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: valid out-pointer; pid stays 0 for a stale handle.
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    pid
}

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: the buffer is sized as passed.
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Read from what Windows keeps of the caption; the program is not asked.
fn title(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    // SAFETY: the buffer is sized as passed.
    let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

struct Inner {
    frame_pid: u32,
    pid: u32,
}

unsafe extern "system" fn find_content(child: HWND, found: LPARAM) -> i32 {
    // SAFETY: `found` is the `Inner` of the running enumeration.
    let found = unsafe { &mut *(found as *mut Inner) };
    let pid = window_pid(child);
    if pid != found.frame_pid && class_name(child) == STORE_CONTENT {
        found.pid = pid;
        return 0;
    }
    TRUE
}

/// The process of a Store application inside its frame. While minimized its window is not a
/// child of the frame but a top-level one of the same title.
fn store_program(frame: HWND, frame_pid: u32) -> Option<u32> {
    let mut found = Inner { frame_pid, pid: 0 };
    // SAFETY: the structure outlives the enumeration; the strings are null-terminated.
    unsafe {
        EnumChildWindows(
            frame,
            Some(find_content),
            &mut found as *mut Inner as LPARAM,
        );
        let (class, title) = (wide(STORE_CONTENT), wide(&title(frame)));
        let mut after: HWND = null_mut();
        while found.pid == 0 && title.len() > 1 {
            after = FindWindowExW(null_mut(), after, class.as_ptr(), title.as_ptr());
            if after.is_null() {
                break;
            }
            let pid = window_pid(after);
            if pid != frame_pid {
                found.pid = pid;
            }
        }
    }
    (found.pid != 0).then_some(found.pid)
}

struct Process {
    path: String,
    exe: String,
    started_ts: i64,
    elevated: bool,
}

impl Process {
    fn read(pid: u32) -> Option<Self> {
        // SAFETY: buffers are sized as passed; the process handle is closed.
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return None;
            }
            let mut buf = [0u16; MAX_PATH as usize * 2];
            let mut len = buf.len() as u32;
            let named = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len) != 0;
            let mut times = [std::mem::zeroed::<FILETIME>(); 4];
            let [created, exit, kernel, user] = &mut times;
            let timed = GetProcessTimes(handle, created, exit, kernel, user) != 0;
            let ticks = u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime);
            static OURS: OnceLock<bool> = OnceLock::new();
            // Nothing is out of reach of an elevated recorder. A token that can not be opened
            // is an administrator's.
            let ours = *OURS.get_or_init(|| is_elevated(GetCurrentProcess()).unwrap_or(false));
            let elevated = !ours && is_elevated(handle).unwrap_or(true);
            CloseHandle(handle);
            if !named {
                return None;
            }
            let path = String::from_utf16_lossy(&buf[..len as usize]);
            let exe = path
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or_default()
                .to_lowercase();
            Some(Self {
                path,
                exe,
                // 100 ns since 1601 to milliseconds since 1970.
                started_ts: if timed {
                    (ticks / 10_000) as i64 - 11_644_473_600_000
                } else {
                    0
                },
                elevated,
            })
        }
    }
}

fn is_elevated(process: HANDLE) -> Option<bool> {
    // SAFETY: the out-structure has the size passed; the token handle is closed.
    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut info: TOKEN_ELEVATION = std::mem::zeroed();
        let mut size = 0;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&mut info as *mut TOKEN_ELEVATION).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        );
        CloseHandle(token);
        (ok != 0).then_some(info.TokenIsElevated != 0)
    }
}

/// The FileDescription of an executable's version resource, as `capture` reads it.
fn file_description(path: &str) -> Option<String> {
    let wpath = wide(path);
    // SAFETY: the version block is sized by the API; pointers returned by VerQueryValueW point
    // into that block and are read before it is dropped.
    unsafe {
        let size = GetFileVersionInfoSizeW(wpath.as_ptr(), null_mut());
        if size == 0 {
            return None;
        }
        let mut block = vec![0u8; size as usize];
        if GetFileVersionInfoW(wpath.as_ptr(), 0, size, block.as_mut_ptr().cast()) == 0 {
            return None;
        }
        let mut ptr: *mut core::ffi::c_void = null_mut();
        let mut len = 0u32;
        let query = wide(r"\VarFileInfo\Translation");
        if VerQueryValueW(block.as_ptr().cast(), query.as_ptr(), &mut ptr, &mut len) == 0 || len < 4
        {
            return None;
        }
        let pair = std::slice::from_raw_parts(ptr as *const u16, 2);
        let query = wide(&format!(
            r"\StringFileInfo\{:04x}{:04x}\FileDescription",
            pair[0], pair[1]
        ));
        if VerQueryValueW(block.as_ptr().cast(), query.as_ptr(), &mut ptr, &mut len) == 0
            || len == 0
            || ptr.is_null()
        {
            return None;
        }
        let text = std::slice::from_raw_parts(ptr as *const u16, len as usize);
        let s = String::from_utf16_lossy(text)
            .trim_end_matches('\0')
            .trim()
            .to_string();
        (!s.is_empty()).then_some(s)
    }
}

#[cfg(test)]
mod tests {
    use std::ptr::null;

    use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, MONITORINFO};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, SW_SHOWNOACTIVATE, ShowWindow, WS_POPUP,
    };

    use super::*;

    unsafe extern "system" fn secondary(
        monitor: windows_sys::Win32::Graphics::Gdi::HMONITOR,
        _: windows_sys::Win32::Graphics::Gdi::HDC,
        _: *mut windows_sys::Win32::Foundation::RECT,
        at: LPARAM,
    ) -> i32 {
        // SAFETY: `at` is the point of the running enumeration; `info` is sized.
        unsafe {
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(monitor, &mut info) != 0 && info.dwFlags & 1 == 0 {
                *(at as *mut (i32, i32)) = (info.rcWork.left, info.rcWork.top);
            }
        }
        TRUE
    }

    #[test]
    fn block_the_own_window_has_its_program_and_name() {
        // One pixel on a secondary monitor, else outside the desktop; no keyboard taken.
        let mut at = (-3000i32, -3000i32);
        let before = std::time::SystemTime::now();
        // SAFETY: the point outlives the enumeration; the window is destroyed by its thread.
        let (hwnd, seen) = unsafe {
            EnumDisplayMonitors(
                null_mut(),
                null(),
                Some(secondary),
                &mut at as *mut (i32, i32) as LPARAM,
            );
            let (class, text) = (wide("STATIC"), wide("Endroll test"));
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                text.as_ptr(),
                WS_POPUP,
                at.0,
                at.1,
                1,
                1,
                null_mut(),
                null_mut(),
                null_mut(),
                null(),
            );
            assert!(describe(hwnd as isize).is_none(), "not shown yet");
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let seen = describe(hwnd as isize);
            DestroyWindow(hwnd);
            (hwnd as isize, seen)
        };
        let seen = seen.expect("a window on the taskbar");
        let exe = std::env::current_exe().unwrap();
        let exe = exe.file_name().unwrap().to_string_lossy().to_lowercase();
        assert_eq!(seen.exe, exe);
        // From the version resource the build gives every program of this package.
        assert_eq!(seen.name, "Endroll Recorder");
        assert_eq!(seen.pid, std::process::id());
        assert!(!seen.system);
        let now = before
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        assert!((now - 600_000..=now).contains(&seen.started_ts));
        assert_eq!(closing(hwnd), Closing::Gone);
        assert!(!minimize(hwnd));
        assert!(describe(hwnd).is_none());
    }
}
