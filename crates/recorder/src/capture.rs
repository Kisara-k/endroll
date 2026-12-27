//! Screen capture with GDI and metadata of the foreground window.
//!
//! GDI is used on purpose: captures are sparse single frames, BitBlt needs no Direct3D device
//! (so nothing here can involve the dedicated GPU) and holds no resources between captures,
//! and monitor geometry is read fresh every time, so display changes need no handling.

use std::collections::HashMap;
use std::ptr::null_mut;

use end_core::CaptureScope;
use windows_sys::Win32::Foundation::{CloseHandle, HWND, MAX_PATH, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, GetMonitorInfoW,
    MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromWindow, ReleaseDC, SRCCOPY, SelectObject,
};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetSystemMetrics, GetWindowTextW, GetWindowThreadProcessId,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

/// One captured screen: top-down BGRX, 4 bytes per pixel.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub bgrx: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Foreground {
    /// Executable file name, lower case; empty when unknown.
    pub app: String,
    pub app_name: String,
    pub title: String,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn capture_rect(scope: CaptureScope, hwnd: HWND) -> RECT {
    // SAFETY: plain Win32 queries with valid out-pointers.
    unsafe {
        if scope == CaptureScope::ActiveMonitor {
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(monitor, &mut info) != 0 {
                return info.rcMonitor;
            }
        }
        let (x, y) = (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
        );
        RECT {
            left: x,
            top: y,
            right: x + GetSystemMetrics(SM_CXVIRTUALSCREEN),
            bottom: y + GetSystemMetrics(SM_CYVIRTUALSCREEN),
        }
    }
}

/// Capture the monitor showing the foreground window, or the whole virtual desktop.
/// The process must be per-monitor DPI aware for the result to be in physical pixels.
pub fn grab(scope: CaptureScope) -> Result<Frame, String> {
    // SAFETY: every GDI object created here is released before returning; the DIB section
    // memory is only read while the bitmap is alive.
    unsafe {
        let rect = capture_rect(scope, GetForegroundWindow());
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        if w <= 0 || h <= 0 {
            return Err("no display".into());
        }
        let screen = GetDC(null_mut());
        if screen.is_null() {
            return Err("GetDC failed".into());
        }
        let mem = CreateCompatibleDC(screen);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut bits: *mut core::ffi::c_void = null_mut();
        let bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let result = if mem.is_null() || bitmap.is_null() || bits.is_null() {
            Err("could not create the capture bitmap".to_string())
        } else {
            let old = SelectObject(mem, bitmap);
            let ok = BitBlt(mem, 0, 0, w, h, screen, rect.left, rect.top, SRCCOPY);
            GdiFlush();
            let frame = if ok != 0 {
                let len = w as usize * h as usize * 4;
                Ok(Frame {
                    width: w as u32,
                    height: h as u32,
                    bgrx: std::slice::from_raw_parts(bits as *const u8, len).to_vec(),
                })
            } else {
                // Typical while the secure desktop (lock screen, UAC) is shown.
                Err("BitBlt failed".to_string())
            };
            SelectObject(mem, old);
            frame
        };
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        if !mem.is_null() {
            DeleteDC(mem);
        }
        ReleaseDC(null_mut(), screen);
        result
    }
}

/// Looks up the foreground window; caches application display names per executable.
#[derive(Default)]
pub struct ForegroundReader {
    names: HashMap<String, String>,
}

impl ForegroundReader {
    pub fn read(&mut self) -> Foreground {
        // SAFETY: buffers are sized as passed; the process handle is closed.
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return Foreground::default();
            }
            let mut buf = [0u16; 512];
            let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
            let title = String::from_utf16_lossy(&buf[..n]);

            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            let mut path = String::new();
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if !process.is_null() {
                let mut pbuf = [0u16; MAX_PATH as usize * 2];
                let mut len = pbuf.len() as u32;
                if QueryFullProcessImageNameW(process, 0, pbuf.as_mut_ptr(), &mut len) != 0 {
                    path = String::from_utf16_lossy(&pbuf[..len as usize]);
                }
                CloseHandle(process);
            }
            let app = path
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or_default()
                .to_lowercase();
            let app_name = if path.is_empty() {
                String::new()
            } else {
                if self.names.len() > 500 {
                    self.names.clear();
                }
                self.names
                    .entry(path.clone())
                    .or_insert_with(|| {
                        file_description(&path)
                            .unwrap_or_else(|| app.trim_end_matches(".exe").to_string())
                    })
                    .clone()
            };
            Foreground {
                app,
                app_name,
                title,
            }
        }
    }
}

/// The FileDescription of an executable's version resource ("Google Chrome", "Notepad").
pub(crate) fn file_description(path: &str) -> Option<String> {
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
