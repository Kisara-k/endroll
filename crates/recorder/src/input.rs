//! The hook thread: low-level mouse and keyboard hooks and the foreground-window event hook.
//!
//! Windows calls the low-level hook procedures on this thread before the input reaches any
//! application, and silently removes hooks that answer slowly. The callbacks therefore only
//! classify, count and send a message to the capture thread and one to the tracker thread;
//! no I/O, no locks. The hooks stay installed for the life of the thread, whatever is paused:
//! the two receiving threads ignore what they do not want.
//!
//! Privacy: the keyboard callback reduces the virtual-key code to a [`KeyClass`] on the spot
//! and never stores or forwards the code.

use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, OnceLock};

use end_core::Event;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND,
    GetMessageW, HHOOK, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, PeekMessageW,
    PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_XBUTTONDOWN, WM_XBUTTONUP,
};

use crate::focus::FocusMsg;
use crate::keys::{KeyClass, classify};
use crate::log::log;
use crate::shared::{Msg, Shared, TrackMsg, bump};

const WM_REINSTALL: u32 = WM_APP + 1;
/// Pointer travel (physical pixels, either axis) that turns a click into a drag.
const DRAG_THRESHOLD: i32 = 8;

struct Ctx {
    tx: Sender<Msg>,
    /// The tracker's channel: it gets the bare fact of input and of a window change.
    track_tx: Sender<TrackMsg>,
    focus_tx: Option<Sender<FocusMsg>>,
    shared: Arc<Shared>,
}

static CTX: OnceLock<Ctx> = OnceLock::new();
// Drag tracking for the left button. Only touched on the hook thread; atomics for `static`.
static LEFT_DOWN: AtomicBool = AtomicBool::new(false);
static DRAGGED: AtomicBool = AtomicBool::new(false);
static DOWN_X: AtomicI32 = AtomicI32::new(0);
static DOWN_Y: AtomicI32 = AtomicI32::new(0);

fn emit(event: Event) {
    if let Some(ctx) = CTX.get() {
        bump(&ctx.shared.hook_events);
        let _ = ctx.tx.send(Msg::Input(event));
        // Sent directly, so tracking does not depend on the capture thread. Also while tracking
        // is paused: a resume asks whether the user is there. Also with tracking turned off
        // while the away prompt is on: the tracker looks for time away.
        if ctx.shared.input_wanted() {
            let _ = ctx.track_tx.send(TrackMsg::Input);
        }
        if ctx.shared.focus_input_wanted()
            && let Some(tx) = &ctx.focus_tx
        {
            let _ = tx.send(FocusMsg::Input);
        }
    }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let message = wparam as u32;
        match message {
            WM_MOUSEMOVE => {
                // Ordinary movement is ignored; only a held left button is followed.
                if LEFT_DOWN.load(Ordering::Relaxed) && !DRAGGED.load(Ordering::Relaxed) {
                    // SAFETY: for WH_MOUSE_LL, lparam points to an MSLLHOOKSTRUCT.
                    let pt = unsafe { (*(lparam as *const MSLLHOOKSTRUCT)).pt };
                    if (pt.x - DOWN_X.load(Ordering::Relaxed)).abs() > DRAG_THRESHOLD
                        || (pt.y - DOWN_Y.load(Ordering::Relaxed)).abs() > DRAG_THRESHOLD
                    {
                        DRAGGED.store(true, Ordering::Relaxed);
                    }
                }
            }
            WM_LBUTTONDOWN => {
                // SAFETY: as above.
                let pt = unsafe { (*(lparam as *const MSLLHOOKSTRUCT)).pt };
                DOWN_X.store(pt.x, Ordering::Relaxed);
                DOWN_Y.store(pt.y, Ordering::Relaxed);
                DRAGGED.store(false, Ordering::Relaxed);
                LEFT_DOWN.store(true, Ordering::Relaxed);
                emit(Event::PointerDown);
            }
            WM_LBUTTONUP => {
                LEFT_DOWN.store(false, Ordering::Relaxed);
                if let Some(ctx) = CTX.get() {
                    if DRAGGED.swap(false, Ordering::Relaxed) {
                        bump(&ctx.shared.counters.drags);
                        emit(Event::Drag);
                    } else {
                        bump(&ctx.shared.counters.clicks);
                        emit(Event::Click);
                    }
                }
            }
            WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => emit(Event::PointerDown),
            WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP => {
                if let Some(ctx) = CTX.get() {
                    bump(&ctx.shared.counters.clicks);
                }
                emit(Event::Click);
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                if let Some(ctx) = CTX.get() {
                    bump(&ctx.shared.counters.wheel);
                }
                emit(Event::Scroll);
            }
            _ => {}
        }
    }
    // SAFETY: forwarding the unchanged arguments, as the hook contract requires.
    unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
        // SAFETY: for WH_KEYBOARD_LL, lparam points to a KBDLLHOOKSTRUCT. The key code is
        // classified here and goes no further.
        let class = unsafe {
            let vk = (*(lparam as *const KBDLLHOOKSTRUCT)).vkCode;
            let down = |key: u16| GetAsyncKeyState(key as i32) < 0;
            classify(
                vk,
                down(VK_CONTROL),
                down(VK_MENU),
                down(VK_LWIN) || down(VK_RWIN),
            )
        };
        if let (Some(event), Some(ctx)) = (class.event(), CTX.get()) {
            let c = &ctx.shared.counters;
            bump(match class {
                KeyClass::Typing => &c.typing_keys,
                KeyClass::Action => &c.action_keys,
                _ => &c.shortcuts,
            });
            emit(event);
        }
    }
    // SAFETY: forwarding the unchanged arguments.
    unsafe { CallNextHookEx(null_mut(), code, wparam, lparam) }
}

unsafe extern "system" fn foreground_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if let Some(ctx) = CTX.get() {
        if ctx.shared.windows_wanted()
            && let Some(tx) = &ctx.focus_tx
        {
            let _ = tx.send(FocusMsg::Window(hwnd as isize));
        }
        if event != EVENT_SYSTEM_FOREGROUND {
            return;
        }
        bump(&ctx.shared.counters.window_changes);
        // Not counted as a hook event: it does not prove the low-level hooks are alive.
        let _ = ctx.tx.send(Msg::Input(Event::Foreground));
        // With websites kept away, a browser without the extension is noticed also without tracking.
        if ctx.shared.track_setting() || !ctx.shared.site_policy().is_free() {
            let _ = ctx.track_tx.send(TrackMsg::Foreground);
        }
    }
}

struct Hooks {
    mouse: HHOOK,
    keyboard: HHOOK,
}

impl Hooks {
    fn install() -> Self {
        // SAFETY: the procedures are valid for the life of the process; low-level hooks need
        // a module handle but no DLL.
        unsafe {
            let module = GetModuleHandleW(null_mut());
            let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), module, 0);
            let keyboard = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), module, 0);
            if mouse.is_null() || keyboard.is_null() {
                log("installing the input hooks failed");
            }
            Hooks { mouse, keyboard }
        }
    }

    fn remove(&mut self) {
        // SAFETY: handles came from SetWindowsHookExW; null handles are skipped.
        unsafe {
            for hook in [&mut self.mouse, &mut self.keyboard] {
                if !hook.is_null() {
                    UnhookWindowsHookEx(*hook);
                    *hook = null_mut();
                }
            }
        }
    }
}

/// Ask the hook thread to remove and re-install the low-level hooks. Cheap and harmless;
/// used after unlock, wake and display changes, and when the hooks look dead.
pub fn request_hook_reinstall(shared: &Shared) {
    let thread = shared.hook_thread.load(Ordering::Relaxed);
    if thread != 0 {
        // SAFETY: posting a thread message has no memory preconditions.
        unsafe {
            PostThreadMessageW(thread, WM_REINSTALL, 0, 0);
        }
    }
}

/// Ask the hook thread to end its message loop.
pub fn request_stop(shared: &Shared) {
    let thread = shared.hook_thread.load(Ordering::Relaxed);
    if thread != 0 {
        // SAFETY: as above.
        unsafe {
            PostThreadMessageW(thread, WM_QUIT, 0, 0);
        }
    }
}

/// Body of the hook thread. Returns when [`request_stop`] is called.
pub fn run(shared: Arc<Shared>) {
    crate::win::make_thread_responsive();
    let _ = CTX.set(Ctx {
        tx: shared.sender(),
        track_tx: shared.track_sender(),
        focus_tx: shared.focus_sender(),
        shared: shared.clone(),
    });
    // SAFETY: standard message loop; the hooks are removed before the thread ends.
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        // Create the message queue before publishing the thread id.
        PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
        shared
            .hook_thread
            .store(GetCurrentThreadId(), Ordering::Relaxed);

        let mut hooks = Hooks::install();
        let restored = SetWinEventHook(
            EVENT_SYSTEM_MINIMIZEEND,
            EVENT_SYSTEM_MINIMIZEEND,
            null_mut(),
            Some(foreground_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let foreground = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            null_mut(),
            Some(foreground_proc),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.hwnd.is_null() && msg.message == WM_REINSTALL {
                hooks.remove();
                hooks = Hooks::install();
                LEFT_DOWN.store(false, Ordering::Relaxed);
            } else {
                DispatchMessageW(&msg);
            }
        }
        hooks.remove();
        if !foreground.is_null() {
            UnhookWinEvent(foreground);
            UnhookWinEvent(restored);
        }
    }
}
