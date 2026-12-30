//! The picture of one window.
//!
//! The window draws itself (`PrintWindow` with `PW_RENDERFULLCONTENT`), so what covers it is not in
//! the picture. Its own menus, dialogs and popups are separate windows: they are drawn the same way
//! and laid over it. The result is cut to the visible frame. The other way is a cut-out of the
//! screen, which is refused while a window of an excluded application lies over the area.
//!
//! Printing asks the program to draw, so it runs on a helper thread that is left behind when the
//! program does not answer. No Direct3D device is created (N3).

use std::collections::HashSet;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use end_core::storage::Source;
use end_core::{Settings, WindowMethod};
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, GetLastError, HWND, LPARAM, RECT, TRUE};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::Storage::Xps::PrintWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GA_ROOT, GA_ROOTOWNER, GUITHREADINFO, GW_OWNER, GWL_EXSTYLE, GetAncestor,
    GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetLayeredWindowAttributes, GetWindow,
    GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsHungAppWindow, IsIconic,
    IsWindow, IsWindowVisible, LWA_ALPHA, LWA_COLORKEY, SMTO_ABORTIFHUNG, SMTO_BLOCK,
    SendMessageTimeoutW, WM_NULL, WS_EX_LAYERED, WS_EX_TRANSPARENT,
};

use crate::capture::{Frame, dib, program_of, screen_rect};
use crate::sizing::frame_rect;

/// Not on Microsoft's `PrintWindow` page; Windows 8.1 and later have it.
const PW_RENDERFULLCONTENT: u32 = 2;
/// How long a program gets to draw itself.
const PRINT_LIMIT: Duration = Duration::from_millis(500);
/// How long it gets to answer an empty message before that.
const ANSWER_LIMIT_MS: u32 = 200;
const MENU_CLASS: &str = "#32768";
/// Windows of the shell: a picture of them says nothing about what the user works with.
const SHELL_CLASSES: [&str; 9] = [
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland",
    "XamlExplorerHostIslandWindow",
    "MultitaskingViewFrame",
    "ForegroundStaging",
];
const SHELL_PROGRAMS: [&str; 7] = [
    "searchhost.exe",
    "searchapp.exe",
    "startmenuexperiencehost.exe",
    "shellexperiencehost.exe",
    "shellhost.exe",
    "textinputhost.exe",
    "lockapp.exe",
];

/// One picture of a window and how it was made.
pub struct Picture {
    pub source: Source,
    pub frame: Frame,
}

/// The window a picture of the active window shows: the root owner of the foreground window, so a
/// dialog is laid over its main window. `None` for the desktop, the taskbar and other shell
/// windows, and when nothing is in front.
pub fn active_window() -> Option<isize> {
    // SAFETY: plain queries on handles that may be stale.
    unsafe {
        let front = GetForegroundWindow();
        if front.is_null() {
            return None;
        }
        let mut target = GetAncestor(front, GA_ROOTOWNER);
        // Some programs own their windows by an invisible one: stop at the last visible.
        if target.is_null() || !shows(target) {
            target = front;
            loop {
                let owner = GetWindow(target, GW_OWNER);
                if owner.is_null() || !shows(owner) {
                    break;
                }
                target = owner;
            }
        }
        let shell = SHELL_CLASSES.contains(&class_name(target).as_str())
            || SHELL_PROGRAMS.contains(&program_of(target).as_str());
        (!shell && shows(target)).then_some(target as isize)
    }
}

/// Visible, not minimized, not cloaked and not empty.
fn shows(hwnd: HWND) -> bool {
    // SAFETY: plain queries; the out-values have the sizes passed.
    unsafe {
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return false;
        }
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            (&mut cloaked as *mut u32).cast(),
            size_of::<u32>() as u32,
        );
        let mut rect: RECT = std::mem::zeroed();
        cloaked == 0 && GetWindowRect(hwnd, &mut rect) != 0 && !empty(&rect)
    }
}

/// The cheap checks before a program is asked to draw.
pub fn responsive(hwnd: isize) -> bool {
    let hwnd = hwnd as HWND;
    let mut result = 0usize;
    // SAFETY: `WM_NULL` carries nothing; the out-pointer is valid.
    unsafe {
        IsHungAppWindow(hwnd) == 0
            && (SendMessageTimeoutW(
                hwnd,
                WM_NULL,
                0,
                0,
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                ANSWER_LIMIT_MS,
                &mut result,
            ) != 0
                // A program running as administrator may not be asked.
                || GetLastError() == ERROR_ACCESS_DENIED)
    }
}

/// A window drawn by its program, the size of its window rectangle.
struct Printed {
    frame: Frame,
    outer: RECT,
}

fn print_window(hwnd: isize) -> Result<Printed, String> {
    let handle = hwnd as HWND;
    // SAFETY: valid out-pointer.
    let outer = unsafe {
        let mut rect: RECT = std::mem::zeroed();
        if GetWindowRect(handle, &mut rect) == 0 || empty(&rect) {
            return Err("the window is gone".into());
        }
        rect
    };
    let (w, h) = (outer.right - outer.left, outer.bottom - outer.top);
    if w > 16_383 || h > 16_383 {
        return Err("the window is too large".into());
    }
    let frame = dib(w, h, |mem, _| {
        // SAFETY: the context is alive for the call; a stale handle only makes it fail.
        match unsafe { PrintWindow(handle, mem, PW_RENDERFULLCONTENT) } {
            0 => Err("the window did not draw itself".into()),
            _ => Ok(()),
        }
    })?;
    Ok(Printed { frame, outer })
}

/// Windows whose print has not returned yet.
pub type Stuck = Arc<Mutex<HashSet<isize>>>;

fn lock(stuck: &Stuck) -> MutexGuard<'_, HashSet<isize>> {
    stuck.lock().unwrap_or_else(|e| e.into_inner())
}

/// Runs a call that may never return on a helper thread and waits only so long. A helper that
/// does not answer is left behind, never joined, a new one takes over, and its window is passed
/// over until the old call returns.
pub struct Helper<T: Send + 'static> {
    call: Arc<dyn Fn(isize) -> T + Send + Sync>,
    worker: Option<Sender<(isize, Sender<T>)>>,
    limit: Duration,
    stuck: Stuck,
}

impl<T: Send + 'static> Helper<T> {
    pub fn new(
        call: impl Fn(isize) -> T + Send + Sync + 'static,
        limit: Duration,
        stuck: Stuck,
    ) -> Self {
        Self {
            call: Arc::new(call),
            worker: None,
            limit,
            stuck,
        }
    }

    pub fn run(&mut self, window: isize) -> Result<T, String> {
        if lock(&self.stuck).contains(&window) {
            return Err("the window has not answered an earlier request".into());
        }
        if self.worker.is_none() {
            self.worker = Some(self.start()?);
        }
        let (reply, answer): (Sender<T>, Receiver<T>) = channel();
        let sent = self
            .worker
            .as_ref()
            .is_some_and(|w| w.send((window, reply)).is_ok());
        let result = if sent {
            answer.recv_timeout(self.limit)
        } else {
            Err(RecvTimeoutError::Disconnected)
        };
        match result {
            Ok(value) => Ok(value),
            Err(RecvTimeoutError::Disconnected) => {
                self.worker = None;
                Err("the drawing thread stopped".into())
            }
            Err(RecvTimeoutError::Timeout) => {
                self.worker = None;
                // Under the lock the helper removes windows with, so none stays for ever.
                let mut stuck = lock(&self.stuck);
                if let Ok(late) = answer.try_recv() {
                    return Ok(late);
                }
                stuck.insert(window);
                Err("the window did not answer in time".into())
            }
        }
    }

    fn start(&self) -> Result<Sender<(isize, Sender<T>)>, String> {
        let (tx, rx) = channel::<(isize, Sender<T>)>();
        let (call, stuck) = (self.call.clone(), self.stuck.clone());
        std::thread::Builder::new()
            .name("print".into())
            .spawn(move || {
                for (window, reply) in rx {
                    let value = call(window);
                    let mut stuck = lock(&stuck);
                    let _ = reply.send(value);
                    stuck.remove(&window);
                }
            })
            .map_err(|e| format!("no drawing thread: {e}"))?;
        Ok(tx)
    }
}

/// Makes pictures of windows.
pub struct Grabber {
    print: Helper<Result<Printed, String>>,
}

impl Default for Grabber {
    fn default() -> Self {
        // One set for all threads: a window that hangs costs one abandoned thread.
        static STUCK: OnceLock<Stuck> = OnceLock::new();
        let stuck = STUCK.get_or_init(Stuck::default).clone();
        Self {
            print: Helper::new(print_window, PRINT_LIMIT, stuck),
        }
    }
}

impl Grabber {
    /// The pictures of a window as `method` asks. `front`: it is the window in front, so the
    /// screen shows it. Empty when a window of an excluded application lies over it and only a
    /// cut-out would do.
    pub fn pictures(
        &mut self,
        hwnd: isize,
        method: WindowMethod,
        front: bool,
        settings: &Settings,
    ) -> Result<Vec<Picture>, String> {
        if !shows(hwnd as HWND) {
            return Err("the window is closed, hidden or minimized".into());
        }
        choose(
            method,
            front,
            || self.print(hwnd, settings),
            || cut_out(hwnd, settings),
        )
    }

    /// The window drawn by itself with its popups over it, cut to its visible frame.
    pub fn print(&mut self, hwnd: isize, settings: &Settings) -> Result<Frame, String> {
        if !responsive(hwnd) {
            return Err("the program is not responding".into());
        }
        let base = self.print.run(hwnd)??;
        let area = frame_rect(hwnd as HWND)?;
        let mut picture = crop(&base, &area).ok_or("the window has no visible area")?;
        if black(&picture) {
            return Err("the window draws only black".into());
        }
        for popup in popups(hwnd as HWND, &area, settings) {
            // One that does not draw is left out; the window's picture is still good.
            let Ok(Ok(printed)) = self.print.run(popup as isize) else {
                continue;
            };
            let Ok(visible) = frame_rect(popup) else {
                continue;
            };
            if let Some(over) = crop(&printed, &visible)
                && !black(&over)
            {
                lay_over(&mut picture, &area, &over, &visible, Blend::of(popup));
            }
        }
        Ok(picture)
    }
}

/// Which pictures to make. `print` and `cut` are tried only as needed; `cut` gives `None` when
/// an excluded application's window is in the way.
fn choose(
    method: WindowMethod,
    front: bool,
    print: impl FnOnce() -> Result<Frame, String>,
    cut: impl FnOnce() -> Result<Option<Frame>, String>,
) -> Result<Vec<Picture>, String> {
    let picture = |source, frame| Picture { source, frame };
    // The screen shows only the window in front; any other is drawn by itself.
    let printed = match method {
        WindowMethod::Screen if front => None,
        _ => Some(print()),
    };
    let wants_cut = front
        && match (method, &printed) {
            (WindowMethod::Window, Some(result)) => result.is_err(),
            _ => true,
        };
    let mut pictures = Vec::new();
    let mut failed = None;
    match printed {
        Some(Ok(frame)) => pictures.push(picture(Source::Window, frame)),
        Some(Err(e)) => failed = Some(e),
        None => {}
    }
    if wants_cut {
        match cut() {
            Ok(Some(frame)) => pictures.push(picture(Source::Screen, frame)),
            Ok(None) => failed = None,
            Err(e) => failed = Some(e),
        }
    }
    match failed {
        Some(e) if pictures.is_empty() => Err(e),
        _ => Ok(pictures),
    }
}

/// The window as the screen shows it. `None` when a window of an excluded application lies over
/// it, looked at before and after the copy.
pub fn cut_out(hwnd: isize, settings: &Settings) -> Result<Option<Frame>, String> {
    let handle = hwnd as HWND;
    let area = frame_rect(handle)?;
    if excluded_above(handle, &area, settings) {
        return Ok(None);
    }
    let frame = screen_rect(area)?;
    Ok((!excluded_above(handle, &area, settings)).then_some(frame))
}

fn excluded_above(target: HWND, area: &RECT, settings: &Settings) -> bool {
    if settings.excluded_apps.is_empty() {
        return false;
    }
    top_level()
        .into_iter()
        .take_while(|w| *w != target)
        .any(|w| {
            shows(w)
                && frame_rect(w).is_ok_and(|r| overlap(&r, area).is_some())
                && settings.is_excluded(&program_of(w))
        })
}

/// All top-level windows, front to back.
fn top_level() -> Vec<HWND> {
    unsafe extern "system" fn collect(hwnd: HWND, list: LPARAM) -> i32 {
        // SAFETY: `list` is the vector of the running enumeration.
        unsafe { (*(list as *mut Vec<HWND>)).push(hwnd) };
        TRUE
    }
    let mut all: Vec<HWND> = Vec::new();
    // SAFETY: the vector outlives the enumeration.
    unsafe {
        EnumWindows(Some(collect), &mut all as *mut Vec<HWND> as LPARAM);
    }
    all
}

/// Whether the window, or an owner of it, is the target.
fn leads_to(window: HWND, target: HWND) -> bool {
    // SAFETY: plain queries on handles that may be stale.
    let mut at = unsafe { GetAncestor(window, GA_ROOT) };
    // Owner chains are short; the limit guards against a handle used again meanwhile.
    for _ in 0..16 {
        if at.is_null() {
            return false;
        }
        if at == target {
            return true;
        }
        // SAFETY: as above.
        at = unsafe { GetWindow(at, GW_OWNER) };
    }
    false
}

/// An open menu that belongs to the target. Such a menu has no owner; its thread says whose it is.
fn menu_of(menu: HWND, target: HWND) -> bool {
    if class_name(menu) != MENU_CLASS {
        return false;
    }
    // SAFETY: a sized structure; plain queries.
    unsafe {
        let thread = GetWindowThreadProcessId(menu, std::ptr::null_mut());
        let mut info: GUITHREADINFO = std::mem::zeroed();
        info.cbSize = size_of::<GUITHREADINFO>() as u32;
        GetGUIThreadInfo(thread, &mut info) != 0
            && !info.hwndMenuOwner.is_null()
            && leads_to(info.hwndMenuOwner, target)
    }
}

/// What to lay over the target's picture, bottom first.
fn popups(target: HWND, area: &RECT, settings: &Settings) -> Vec<HWND> {
    let mut found: Vec<HWND> = top_level()
        .into_iter()
        .filter(|&w| {
            if w == target || !shows(w) {
                return false;
            }
            // SAFETY: plain query.
            let style = unsafe { GetWindowLongPtrW(w, GWL_EXSTYLE) } as u32;
            style & WS_EX_TRANSPARENT == 0
                && class_name(w) != "SysShadow"
                && (leads_to(w, target) || menu_of(w, target))
                && frame_rect(w).is_ok_and(|r| overlap(&r, area).is_some())
                && !(!settings.excluded_apps.is_empty() && settings.is_excluded(&program_of(w)))
        })
        .collect();
    found.reverse();
    found
}

/// How a layered window mixes with what is under it.
#[derive(Clone, Copy)]
struct Blend {
    alpha: u8,
    /// Pixels of this colour (blue, green, red) are holes.
    key: Option<[u8; 3]>,
}

impl Blend {
    const SOLID: Self = Self {
        alpha: 255,
        key: None,
    };

    fn of(hwnd: HWND) -> Self {
        let (mut key, mut alpha, mut flags) = (0u32, 0u8, 0u32);
        // SAFETY: plain query with valid out-pointers. It fails for windows that paint their own
        // transparency, which are then taken as they draw themselves.
        unsafe {
            if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_LAYERED == 0
                || GetLayeredWindowAttributes(hwnd, &mut key, &mut alpha, &mut flags) == 0
            {
                return Self::SOLID;
            }
        }
        Self {
            alpha: if flags & LWA_ALPHA != 0 { alpha } else { 255 },
            key: (flags & LWA_COLORKEY != 0).then_some([
                (key >> 16) as u8,
                (key >> 8) as u8,
                key as u8,
            ]),
        }
    }
}

fn empty(r: &RECT) -> bool {
    r.right <= r.left || r.bottom <= r.top
}

fn overlap(a: &RECT, b: &RECT) -> Option<RECT> {
    let r = RECT {
        left: a.left.max(b.left),
        top: a.top.max(b.top),
        right: a.right.min(b.right),
        bottom: a.bottom.min(b.bottom),
    };
    (!empty(&r)).then_some(r)
}

/// The part of the print that lies in `visible` (screen coordinates), at that size; what the
/// print does not cover stays black.
fn crop(printed: &Printed, visible: &RECT) -> Option<Frame> {
    if empty(visible) {
        return None;
    }
    let (width, height) = (
        (visible.right - visible.left) as u32,
        (visible.bottom - visible.top) as u32,
    );
    let mut out = Frame {
        width,
        height,
        bgrx: vec![0; width as usize * height as usize * 4],
    };
    lay_over(
        &mut out,
        visible,
        &printed.frame,
        &printed.outer,
        Blend::SOLID,
    );
    Some(out)
}

/// Draw `over`, which lies at `at` on the screen, onto `base`, which lies at `area`.
fn lay_over(base: &mut Frame, area: &RECT, over: &Frame, at: &RECT, blend: Blend) {
    let Some(mut part) = overlap(area, at) else {
        return;
    };
    // The frames may be smaller than their rectangles when a window changed meanwhile.
    part.right = part
        .right
        .min(at.left + over.width as i32)
        .min(area.left + base.width as i32);
    part.bottom = part
        .bottom
        .min(at.top + over.height as i32)
        .min(area.top + base.height as i32);
    if empty(&part) || blend.alpha == 0 {
        return;
    }
    let width = (part.right - part.left) as usize * 4;
    for y in part.top..part.bottom {
        let from =
            ((y - at.top) as usize * over.width as usize + (part.left - at.left) as usize) * 4;
        let to =
            ((y - area.top) as usize * base.width as usize + (part.left - area.left) as usize) * 4;
        let (src, dst) = (
            &over.bgrx[from..from + width],
            &mut base.bgrx[to..to + width],
        );
        if blend.alpha == 255 && blend.key.is_none() {
            dst.copy_from_slice(src);
            continue;
        }
        let alpha = u32::from(blend.alpha);
        for (d, s) in dst
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(src.as_chunks::<4>().0)
        {
            if blend.key == Some([s[0], s[1], s[2]]) {
                continue;
            }
            for i in 0..3 {
                d[i] = ((u32::from(s[i]) * alpha + u32::from(d[i]) * (255 - alpha)) / 255) as u8;
            }
        }
    }
}

/// One single black colour: what protected content and some games print.
fn black(frame: &Frame) -> bool {
    frame
        .bgrx
        .as_chunks::<4>()
        .0
        .iter()
        .all(|p| p[0] == 0 && p[1] == 0 && p[2] == 0)
}

fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: the buffer is sized as passed.
    let n = unsafe { GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Whether the window still exists.
pub fn exists(hwnd: isize) -> bool {
    // SAFETY: plain query.
    unsafe { IsWindow(hwnd as HWND) != 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn frame(width: u32, height: u32, fill: u8) -> Frame {
        Frame {
            width,
            height,
            bgrx: vec![fill; (width * height * 4) as usize],
        }
    }

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn pipeline_print_that_never_returns_is_abandoned_and_passed_over_until_it_does() {
        let (release, held) = channel::<()>();
        let held = Mutex::new(held);
        let stuck = Stuck::default();
        let mut helper = Helper::new(
            move |w| {
                if w == 1 {
                    let _ = held.lock().unwrap().recv();
                }
                w * 10
            },
            Duration::from_millis(50),
            stuck.clone(),
        );
        let started = Instant::now();
        assert!(helper.run(1).unwrap_err().contains("in time"));
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(helper.run(2), Ok(20), "a new helper takes over");
        // No second thread is spent on the same window.
        assert!(helper.run(1).unwrap_err().contains("earlier"));
        release.send(()).unwrap();
        while lock(&stuck).contains(&1) {
            std::thread::sleep(Duration::from_millis(5));
        }
        release.send(()).unwrap();
        assert_eq!(helper.run(1), Ok(10));
    }

    fn sources(
        method: WindowMethod,
        front: bool,
        print: Result<(), &str>,
        cut: Result<Option<()>, &str>,
    ) -> Result<Vec<Source>, String> {
        choose(
            method,
            front,
            || print.map(|()| frame(1, 1, 1)).map_err(String::from),
            || {
                cut.map(|c| c.map(|()| frame(1, 1, 2)))
                    .map_err(String::from)
            },
        )
        .map(|p| p.iter().map(|p| p.source).collect())
    }

    #[test]
    fn pipeline_method_decides_the_pictures_and_cuts_only_the_window_in_front() {
        use Source::{Screen, Window};
        use WindowMethod as M;
        let (ok, seen) = (Ok(()), Ok(Some(())));
        assert_eq!(sources(M::Window, true, ok, seen), Ok(vec![Window]));
        assert_eq!(sources(M::Screen, true, ok, seen), Ok(vec![Screen]));
        assert_eq!(sources(M::Both, true, ok, seen), Ok(vec![Window, Screen]));
        // A window that is not in front is drawn by itself, whatever the method.
        for method in [M::Window, M::Screen, M::Both] {
            assert_eq!(sources(method, false, ok, seen), Ok(vec![Window]));
            assert!(sources(method, false, Err("black"), seen).is_err());
        }
        // A print that fails: the cut-out, once.
        assert_eq!(
            sources(M::Window, true, Err("black"), seen),
            Ok(vec![Screen])
        );
        assert_eq!(sources(M::Both, true, Err("black"), seen), Ok(vec![Screen]));
        // An excluded window over it: nothing from the screen.
        assert_eq!(sources(M::Screen, true, ok, Ok(None)), Ok(vec![]));
        assert_eq!(sources(M::Window, true, Err("x"), Ok(None)), Ok(vec![]));
        assert_eq!(sources(M::Both, true, ok, Ok(None)), Ok(vec![Window]));
        assert!(sources(M::Screen, true, ok, Err("BitBlt")).is_err());
    }

    #[test]
    fn pipeline_popups_are_cut_to_the_window_and_mixed_by_their_alpha() {
        let area = rect(100, 100, 104, 102);
        let mut base = frame(4, 2, 100);
        // Sticks out to the left and the top; only two columns of one row remain.
        lay_over(
            &mut base,
            &area,
            &frame(4, 2, 200),
            &rect(98, 99, 102, 101),
            Blend::SOLID,
        );
        let row = |f: &Frame, y: usize| f.bgrx[y * 16..][..16].to_vec();
        assert_eq!(row(&base, 0), [[200u8; 8], [100u8; 8]].concat());
        assert_eq!(row(&base, 1), [100u8; 16]);

        let half = Blend {
            alpha: 51,
            key: None,
        };
        lay_over(&mut base, &area, &frame(4, 2, 0), &area, half);
        assert_eq!(base.bgrx[16], 80);
        let keyed = Blend {
            alpha: 255,
            key: Some([0, 0, 0]),
        };
        lay_over(&mut base, &area, &frame(4, 2, 0), &area, keyed);
        assert_eq!(base.bgrx[16], 80, "the key colour is a hole");

        assert!(black(&frame(3, 3, 0)));
        assert!(!black(&base));
        // The print is cut to the visible frame inside the window rectangle.
        let printed = Printed {
            frame: frame(10, 10, 7),
            outer: rect(0, 0, 10, 10),
        };
        let cut = crop(&printed, &rect(2, 0, 8, 7)).unwrap();
        assert_eq!((cut.width, cut.height), (6, 7));
        assert!(cut.bgrx.iter().all(|&b| b == 7));
    }
}
