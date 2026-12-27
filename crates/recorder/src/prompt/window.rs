//! The Win32 shell of the prompt: one popup that is never activated, so that it cannot take the
//! keyboard. It is made at the first prompt and hidden between prompts.

use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::time::Instant;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, GetMonitorInfoW, InvalidateRect, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
    MonitorFromPoint, MonitorFromWindow, PAINTSTRUCT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetForegroundWindow,
    GetWindowLongPtrW, GetWindowRect, HWND_TOPMOST, IDC_ARROW, IDC_HAND, IsWindowVisible,
    KillTimer, LoadCursorW, MA_NOACTIVATE, RegisterClassW, SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    SetCursor, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_DPICHANGED,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR,
    WM_SETTINGCHANGE, WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};

use super::layout::{Hit, Layout, layout, scale};
use super::paint::{self, Fonts};
use super::{Answer, Kind, Queue};
use crate::win::wide;

const WM_MOUSELEAVE: u32 = 0x02A3;
const TIMER: usize = 1;
/// While a button counts down.
const COUNT_MS: u32 = 250;
/// While a break or check-in waits: look for a pause in input.
const WAIT_MS: u32 = 2_000;

/// Overrides for examples and tests; the default follows Windows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Placement {
    /// A point of the monitor to show on, instead of the one with the window in front.
    pub monitor: Option<(i32, i32)>,
    pub dark: Option<bool>,
    /// Keep the window invisible.
    pub hidden: bool,
}

pub struct Shell {
    pub owner: HWND,
    pub answer: Box<dyn Fn(Answer)>,
    /// Never borrowed across a call that can send window messages.
    pub state: RefCell<State>,
}

pub struct State {
    pub queue: Queue,
    pub placement: Placement,
    started: Instant,
    hwnd: HWND,
    view: Option<View>,
    hover: Option<Hit>,
    pressed: Option<Hit>,
}

/// What is on screen for the shown prompt.
struct View {
    id: u64,
    layout: Layout,
    fonts: Rc<Fonts>,
    dark: bool,
    work: RECT,
}

impl Default for State {
    fn default() -> Self {
        Self {
            queue: Queue::default(),
            placement: Placement::default(),
            started: Instant::now(),
            hwnd: null_mut(),
            view: None,
            hover: None,
            pressed: None,
        }
    }
}

impl State {
    /// Milliseconds of the monotonic clock the queue uses.
    pub fn now(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    fn waits(&self) -> Vec<u32> {
        let now = self.now();
        self.queue.shown.as_ref().map_or_else(Vec::new, |e| {
            (0..e.model.buttons.len())
                .map(|i| e.seconds_left(i, now))
                .collect()
        })
    }
}

/// Whether Windows' apps are dark.
fn system_dark() -> bool {
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let value = wide("AppsUseLightTheme");
    let mut light = 1u32;
    let mut size = 4u32;
    // SAFETY: a DWORD value into a DWORD of the stated size.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut light).cast(),
            &mut size,
        )
    };
    read == 0 && light == 0
}

/// DPI and work area of the monitor to show on.
fn monitor(point: Option<(i32, i32)>) -> (u32, RECT) {
    // SAFETY: plain queries into structures of the stated size.
    unsafe {
        let monitor = match point {
            Some((x, y)) => MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTOPRIMARY),
            None => MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY),
        };
        let (mut dpi, mut unused) = (0, 0);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(monitor, &mut info);
        (if dpi == 0 { 96 } else { dpi }, info.rcWork)
    }
}

fn create(shell: &Rc<Shell>) -> HWND {
    // SAFETY: standard window class and popup; the class is registered again without effect.
    // The pointer stored in the window stays valid: `Prompts` holds the Rc and destroys the
    // window before it lets go.
    unsafe {
        let instance = GetModuleHandleW(null());
        let class_name = wide("EndrollPrompt");
        let class = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance,
            lpszClassName: class_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&class);
        let title = wide("Endroll");
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            shell.owner,
            null_mut(),
            instance,
            null(),
        );
        if !hwnd.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Rc::as_ptr(shell) as isize);
            let round = DWMWCP_ROUND;
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                (&raw const round).cast(),
                size_of_val(&round) as u32,
            );
            // The edge is drawn with the content (DWMWA_COLOR_NONE).
            let none = 0xFFFF_FFFEu32;
            DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR as u32, (&raw const none).cast(), 4);
        }
        hwnd
    }
}

/// Bring queue, window and timer in line. `window_changed` is true after `Ask::Quiet`.
pub fn sync(shell: &Rc<Shell>, window_changed: bool) {
    if shell.state.borrow().hwnd.is_null() {
        if shell.state.borrow().queue.current().is_none() {
            return;
        }
        let hwnd = create(shell);
        if hwnd.is_null() {
            crate::log::log("could not create the prompt window");
            return;
        }
        shell.state.borrow_mut().hwnd = hwnd;
    }
    let (given_up, hwnd, place, timer, hidden) = {
        let state = &mut *shell.state.borrow_mut();
        let now = state.now();
        let idle = (end_core::now_ms() - crate::presence::last_input_ts()).max(0) as u64;
        let given_up = state
            .queue
            .step(now, idle, window_changed, &crate::presence::is_busy);
        let place = arrange(state);
        let counting = state.waits().iter().any(|&w| w > 0);
        let waiting = state
            .queue
            .waiting
            .iter()
            .any(|e| matches!(e.model.kind, Kind::Break | Kind::Checkin));
        let timer = if counting {
            Some(COUNT_MS)
        } else {
            waiting.then_some(WAIT_MS)
        };
        (given_up, state.hwnd, place, timer, state.placement.hidden)
    };
    // SAFETY: calls on our own window, with no borrow held.
    unsafe {
        match timer {
            Some(ms) => {
                SetTimer(hwnd, TIMER, ms, None);
            }
            None => {
                KillTimer(hwnd, TIMER);
            }
        }
        match place {
            Some((x, y, w, h)) => {
                let show = if hidden { 0 } else { SWP_SHOWWINDOW };
                SetWindowPos(hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE | show);
                InvalidateRect(hwnd, null(), 0);
            }
            None => {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
    for answer in given_up {
        (shell.answer)(answer);
    }
}

/// Lay the shown prompt out, centered on its monitor; the monitor is chosen when it appears.
fn arrange(state: &mut State) -> Option<(i32, i32, i32, i32)> {
    let Some(entry) = &state.queue.shown else {
        state.view = None;
        state.hover = None;
        state.pressed = None;
        return None;
    };
    let dark = state.placement.dark.unwrap_or_else(system_dark);
    let previous = state.view.take().filter(|v| v.id == entry.model.id);
    if previous.is_none() {
        state.hover = None;
        state.pressed = None;
    }
    let (fonts, work) = match previous {
        Some(view) => (view.fonts, view.work),
        None => {
            let (dpi, work) = monitor(state.placement.monitor);
            (Rc::new(Fonts::new(dpi)), work)
        }
    };
    let margin = scale(16, fonts.dpi);
    let layout = layout(
        &entry.model,
        fonts.dpi,
        work.bottom - work.top - 2 * margin,
        fonts.as_ref(),
    );
    let (w, h) = (layout.width, layout.height);
    let x = work.left + (work.right - work.left - w) / 2;
    let y = work.top + (work.bottom - work.top - h) / 2;
    state.view = Some(View {
        id: entry.model.id,
        layout,
        fonts,
        dark,
        work,
    });
    Some((x, y, w, h))
}

pub fn rect(shell: &Shell) -> Option<(i32, i32, i32, i32)> {
    let hwnd = shell.state.borrow().hwnd;
    // SAFETY: a query of our own window into our rectangle.
    unsafe {
        if hwnd.is_null() || IsWindowVisible(hwnd) == 0 {
            return None;
        }
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(hwnd, &mut r);
        Some((r.left, r.top, r.right - r.left, r.bottom - r.top))
    }
}

pub fn destroy(shell: &Shell) {
    let hwnd = std::mem::replace(&mut shell.state.borrow_mut().hwnd, null_mut());
    if !hwnd.is_null() {
        // SAFETY: our own window; unhooked from the state first.
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            DestroyWindow(hwnd);
        }
    }
}

fn point(lparam: LPARAM) -> (i32, i32) {
    (
        i32::from(lparam as u16 as i16),
        i32::from((lparam >> 16) as u16 as i16),
    )
}

/// Set what the pointer is over, and repaint when that changed.
fn hover(shell: &Shell, hwnd: HWND, at: Option<(i32, i32)>) {
    let changed = {
        let mut state = shell.state.borrow_mut();
        let hit = at.and_then(|(x, y)| state.view.as_ref()?.layout.hit(x, y));
        let changed = hit != state.hover;
        state.hover = hit;
        changed
    };
    if changed {
        // SAFETY: our own window.
        unsafe { InvalidateRect(hwnd, null(), 0) };
    }
}

fn paint(shell: &Shell, hwnd: HWND) {
    // SAFETY: the paint structure is filled by BeginPaint and handed back.
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let dc = BeginPaint(hwnd, &mut ps);
        if let Ok(state) = shell.state.try_borrow()
            && let (Some(view), Some(entry)) = (&state.view, &state.queue.shown)
        {
            let waits = state.waits();
            let drawn = paint::State {
                hover: state.hover,
                pressed: state.pressed,
                waits: &waits,
            };
            paint::blit(
                dc,
                &entry.model,
                &view.layout,
                &view.fonts,
                &drawn,
                view.dark,
            );
        }
        EndPaint(hwnd, &ps);
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: the value is zero or the pointer `create` stored, valid while the window has it.
    let shell = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const Shell;
    if shell.is_null() {
        // SAFETY: forwarding unchanged arguments.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: an extra count for the length of this message, taken from a live Rc.
    let shell = unsafe {
        Rc::increment_strong_count(shell);
        Rc::from_raw(shell)
    };
    match msg {
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_PAINT => {
            paint(&shell, hwnd);
            0
        }
        WM_MOUSEMOVE => {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            // SAFETY: a structure of the stated size for our own window.
            unsafe { TrackMouseEvent(&mut track) };
            hover(&shell, hwnd, Some(point(lparam)));
            0
        }
        WM_MOUSELEAVE => {
            hover(&shell, hwnd, None);
            0
        }
        WM_SETCURSOR => {
            let hand = {
                let state = shell.state.borrow();
                state
                    .hover
                    .is_some_and(|hit| state.queue.accepts(hit, state.now()))
            };
            // SAFETY: a system cursor.
            unsafe {
                SetCursor(LoadCursorW(
                    null_mut(),
                    if hand { IDC_HAND } else { IDC_ARROW },
                ));
            }
            1
        }
        WM_LBUTTONDOWN => {
            let (x, y) = point(lparam);
            {
                let mut state = shell.state.borrow_mut();
                let hit = state.view.as_ref().and_then(|v| v.layout.hit(x, y));
                // A press that began too early never counts.
                let now = state.now();
                state.pressed = hit.filter(|&h| state.queue.accepts(h, now));
                state.hover = hit;
            }
            // SAFETY: our own window.
            unsafe { InvalidateRect(hwnd, null(), 0) };
            0
        }
        WM_LBUTTONUP => {
            let (x, y) = point(lparam);
            let answer = {
                let mut state = shell.state.borrow_mut();
                let hit = state.view.as_ref().and_then(|v| v.layout.hit(x, y));
                let pressed = state.pressed.take();
                let now = state.now();
                hit.filter(|h| pressed == Some(*h))
                    .and_then(|h| state.queue.click(h, now))
            };
            if let Some(answer) = answer {
                (shell.answer)(answer);
            }
            sync(&shell, false);
            0
        }
        WM_TIMER => {
            sync(&shell, false);
            0
        }
        WM_SETTINGCHANGE | WM_DPICHANGED => {
            // Light or dark, or another scale: laid out again from the start.
            let changed = {
                let mut state = shell.state.borrow_mut();
                let dark = state.placement.dark.unwrap_or_else(system_dark);
                let changed = state.view.as_ref().is_some_and(|v| {
                    v.dark != dark || monitor(state.placement.monitor).0 != v.fonts.dpi
                });
                if changed {
                    state.view = None;
                }
                changed
            };
            if changed {
                sync(&shell, false);
            }
            0
        }
        // SAFETY: forwarding unchanged arguments.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;

    use super::super::tests::model;
    use super::super::{Ask, Prompts};
    use super::*;

    /// The real window, never made visible: clicks reach the queue through it.
    #[test]
    fn prompt_window_answers_clicks_and_is_not_shown_or_activated() {
        let answers = Rc::new(RefCell::new(Vec::new()));
        let got = answers.clone();
        let mut prompts = Prompts::new(null_mut(), Box::new(move |a| got.borrow_mut().push(a)));
        prompts.place(Placement {
            hidden: true,
            ..Placement::default()
        });
        prompts.handle(Ask::Show(model(7, Kind::Session)));
        let (hwnd, button, row) = {
            let state = prompts.shell.state.borrow();
            let view = state.view.as_ref().unwrap();
            (state.hwnd, view.layout.buttons[0], view.layout.rows[0].0)
        };
        assert_eq!(prompts.window_rect(), None);
        let click = |x: i32, y: i32| {
            let at = ((y as u32) << 16 | x as u32) as LPARAM;
            // SAFETY: messages to the window of this thread.
            unsafe {
                SendMessageW(hwnd, WM_LBUTTONDOWN, 0, at);
                SendMessageW(hwnd, WM_LBUTTONUP, 0, at);
            }
        };
        click(button.x + 2, button.y + 2);
        assert!(answers.borrow().is_empty(), "too early");
        std::thread::sleep(std::time::Duration::from_millis(600));
        // SAFETY: as above.
        let activate = unsafe { SendMessageW(hwnd, WM_MOUSEACTIVATE, 0, 0) };
        assert_eq!(activate, MA_NOACTIVATE as LRESULT);
        click(row.x + 2, row.y + 2);
        click(button.x + 2, button.y + 2);
        assert_eq!(
            *answers.borrow(),
            [Answer {
                prompt: 7,
                button: Some(1),
                ticked: vec![10, 11]
            }]
        );
        assert!(prompts.current().is_none());
    }
}
