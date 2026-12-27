//! Other programs' windows, for blocks: which there are, whose they are, asking them to close and
//! minimizing them. The only place that touches them; nothing here ends a process.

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

/// The windows there are, front to back.
pub fn open_windows() -> Vec<AppWindow> {
    Vec::new()
}

/// `None` when it is no window of an application.
pub fn describe(_hwnd: isize) -> Option<AppWindow> {
    None
}

/// Post the close button's command. False when Windows refuses it.
pub fn close(_hwnd: isize) -> bool {
    false
}

/// Without waiting for the program. False when Windows refuses it.
pub fn minimize(_hwnd: isize) -> bool {
    false
}

pub fn closing(_hwnd: isize) -> Closing {
    Closing::Open
}

/// Bring it to the front, for "show me the question".
pub fn show(_hwnd: isize) {}
