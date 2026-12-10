//! Small Win32 helpers shared by the recorder modules.

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, PROCESS_POWER_THROTTLING_CURRENT_VERSION, SetThreadInformation,
    SetThreadPriority, THREAD_POWER_THROTTLING_EXECUTION_SPEED, THREAD_POWER_THROTTLING_STATE,
    THREAD_PRIORITY_HIGHEST, ThreadPowerThrottling,
};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};

/// Null-terminated UTF-16.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Without this, a scaled display reports virtualized sizes and captures would be upscaled
/// instead of native resolution. Must run before any window or DC is created.
pub fn set_dpi_aware() {
    // SAFETY: plain call; failure (already set by a manifest) is harmless.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

fn set_thread_throttling(efficiency: bool) {
    let state = THREAD_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: if efficiency {
            THREAD_POWER_THROTTLING_EXECUTION_SPEED
        } else {
            0
        },
    };
    // SAFETY: the structure matches the information class and outlives the call.
    unsafe {
        SetThreadInformation(
            GetCurrentThread(),
            ThreadPowerThrottling,
            (&state as *const THREAD_POWER_THROTTLING_STATE).cast(),
            size_of::<THREAD_POWER_THROTTLING_STATE>() as u32,
        );
    }
}

/// For the hook thread: Windows drops low-level hooks whose callbacks answer late, so this
/// thread must never be throttled or starved.
pub fn make_thread_responsive() {
    set_thread_throttling(false);
    // SAFETY: pseudo handle of the current thread.
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
}

/// For the encoder thread: run on efficiency cores at low clock speed when the system wants.
pub fn make_thread_efficient() {
    set_thread_throttling(true);
}

pub fn is_null(h: HANDLE) -> bool {
    h.is_null()
}
