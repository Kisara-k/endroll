//! Whether something keeps the user there without input: the display is kept on, or the microphone
//! is in use. Asked once at the idle time and then once a minute, never while the user is away.
//! Everything here only reads.

use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{ERROR_SUCCESS, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows_sys::Win32::System::Power::{CallNtPowerInformation, SystemExecutionState};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_QWORD, RegCloseKey, RegEnumKeyExW, RegGetValueW,
    RegOpenKeyExW,
};
use windows_sys::Win32::System::SystemInformation::GetTickCount;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows_sys::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect, WS_CAPTION,
};

/// `ES_DISPLAY_REQUIRED` in the system's execution state.
const DISPLAY_REQUIRED: u32 = 2;
/// Where Windows keeps who used the microphone and when.
const MICROPHONE: &str =
    r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone";

/// The two questions, answered by Windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Presence {
    pub display_kept_on: bool,
    pub microphone: bool,
}

impl Presence {
    pub fn there(self) -> bool {
        self.display_kept_on || self.microphone
    }
}

pub fn read() -> Presence {
    Presence {
        display_kept_on: display_kept_on(),
        microphone: microphone_in_use(),
    }
}

/// The last input of any kind, also pointer movement, as Unix milliseconds.
pub fn last_input_ts() -> i64 {
    let now = end_core::now_ms();
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: a valid structure with its size set.
    unsafe {
        if GetLastInputInfo(&mut info) == 0 {
            return now;
        }
        now - ago_ms(GetTickCount(), info.dwTime)
    }
}

/// Both are 32-bit tick counts, which start again after 49.7 days.
fn ago_ms(now_tick: u32, then_tick: u32) -> i64 {
    let ago = now_tick.wrapping_sub(then_tick);
    // An input between the two calls would read as 49 days ago.
    if ago > u32::MAX / 2 { 0 } else { ago.into() }
}

/// A full-screen program is in front, or the microphone is in use: break and check-in prompts
/// stay away.
pub fn is_busy() -> bool {
    full_screen() || microphone_in_use()
}

fn display_kept_on() -> bool {
    let mut state = 0u32;
    // SAFETY: the output buffer is the u32 this information level asks for.
    let status = unsafe {
        CallNtPowerInformation(
            SystemExecutionState,
            null(),
            0,
            (&raw mut state).cast(),
            size_of::<u32>() as u32,
        )
    };
    status == 0 && state & DISPLAY_REQUIRED != 0
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Packaged applications have a key each; the others are under `NonPackaged`.
fn microphone_in_use() -> bool {
    in_use_below(MICROPHONE, None) || in_use_below(MICROPHONE, Some("NonPackaged"))
}

/// A subkey of `path` (or of its subkey `group`) has a use that has not stopped.
fn in_use_below(path: &str, group: Option<&str>) -> bool {
    let path = match group {
        Some(group) => wide(&format!(r"{path}\{group}")),
        None => wide(path),
    };
    let mut key: HKEY = null_mut();
    // SAFETY: the key is closed below; names are terminated and buffers sized as passed.
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_READ, &mut key) != ERROR_SUCCESS {
            return false;
        }
        let mut found = false;
        let mut name = [0u16; 512];
        let mut index = 0;
        while !found {
            let mut len = name.len() as u32;
            let status = RegEnumKeyExW(
                key,
                index,
                name.as_mut_ptr(),
                &mut len,
                null(),
                null_mut(),
                null_mut(),
                null_mut(),
            );
            if status != ERROR_SUCCESS {
                break;
            }
            index += 1;
            let value = |value: &str| -> Option<u64> {
                let value = wide(value);
                let mut data = 0u64;
                let mut size = size_of::<u64>() as u32;
                (RegGetValueW(
                    key,
                    name.as_ptr(),
                    value.as_ptr(),
                    RRF_RT_REG_QWORD,
                    null_mut(),
                    (&raw mut data).cast(),
                    &mut size,
                ) == ERROR_SUCCESS)
                    .then_some(data)
            };
            found = value("LastUsedTimeStop") == Some(0)
                && value("LastUsedTimeStart").is_some_and(|t| t != 0);
        }
        RegCloseKey(key);
        found
    }
}

/// Windows says so, or the window in front covers its monitor without a title bar (a video in a
/// browser is not always reported).
fn full_screen() -> bool {
    // SAFETY: plain queries with valid out-pointers; a window that has gone fails them.
    unsafe {
        let mut state = 0;
        if SHQueryUserNotificationState(&mut state) >= 0
            && [
                QUNS_BUSY,
                QUNS_RUNNING_D3D_FULL_SCREEN,
                QUNS_PRESENTATION_MODE,
            ]
            .contains(&state)
        {
            return true;
        }
        let window = GetForegroundWindow();
        if window.is_null() || GetWindowLongW(window, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION {
            return false;
        }
        // The desktop covers its monitor too.
        let mut class = [0u16; 32];
        let n = GetClassNameW(window, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
        if matches!(
            String::from_utf16_lossy(&class[..n]).as_str(),
            "Progman" | "WorkerW"
        ) {
            return false;
        }
        let mut rect: RECT = std::mem::zeroed();
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        if GetWindowRect(window, &mut rect) == 0
            || GetMonitorInfoW(
                MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST),
                &mut info,
            ) == 0
        {
            return false;
        }
        let screen = info.rcMonitor;
        rect.left <= screen.left
            && rect.top <= screen.top
            && rect.right >= screen.right
            && rect.bottom >= screen.bottom
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presence_input_age_survives_the_tick_count_starting_again() {
        assert_eq!(ago_ms(5_000, 2_000), 3_000);
        assert_eq!(ago_ms(1_000, u32::MAX - 999), 2_000);
        assert_eq!(ago_ms(1_000, 1_001), 0);
    }
}
