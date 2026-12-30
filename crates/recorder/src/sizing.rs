//! The user's list of open windows and their sizes.

use end_core::ipc::WindowInfo;
use end_core::{Settings, Size};

/// The windows the taskbar shows, front to back, without those of Windows itself.
pub fn list(_settings: &Settings) -> Vec<WindowInfo> {
    Vec::new()
}

/// Give the window's visible frame this size, on a monitor where it fits. Returns the size it has
/// afterwards. Waits up to half a second for the program.
pub fn apply(_hwnd: isize, _size: Size) -> Result<Size, String> {
    Err("Not built yet.".into())
}

/// Put the window back to where it was before the first [`apply`].
pub fn restore(_hwnd: isize) -> Result<Size, String> {
    Err("Not built yet.".into())
}
