//! The main thread: a hidden window that owns the tray icon and receives session, power and
//! shutdown notifications.
//!
//! One icon. While a focus session runs or is paused it is the session's indicator, else while
//! the shown countdown is running, paused or finished that countdown's, else the recording or
//! paused icon. The same window runs the timer (one `SetTimer`, armed only while something will
//! change), the countdown shortcut and the balloon notifications, and hosts the prompt window.
//! Nothing that can block runs while the host lock is held.

mod focus;

use std::cell::RefCell;

use std::ptr::{null, null_mut};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use end_core::Settings;
use end_core::countdown::indicator::{self, Fonts};
use end_core::countdown::settings::{ClickAction, Hotkey, Preset};
use end_core::countdown::timer::TimerCommand;
use end_core::focus::{FocusStatus, Session};
use end_core::ipc::{Away, CountdownAction, CountdownPhase, CountdownView};
use end_core::recording::Recording;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, SYSTEMTIME, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Power::{
    POWERBROADCAST_SETTING, RegisterPowerSettingNotification, RegisterSuspendResumeNotification,
};
use windows_sys::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, UnregisterHotKey, VK_F9, VK_F10,
    VK_SPACE,
};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_NOSOUND, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowW, GetCursorPos, GetMessageW, HICON,
    HMENU, ICONINFO, KillTimer, MB_ICONWARNING, MB_OK, MF_CHECKED, MF_GRAYED, MF_POPUP,
    MF_SEPARATOR, MF_STRING, MSG, MessageBoxW, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND,
    PBT_APMSUSPEND, PBT_POWERSETTINGCHANGE, PostMessageW, PostQuitMessage, RegisterClassW,
    RegisterWindowMessageW, SM_CXSMICON, SetForegroundWindow, SetMenuDefaultItem, SetTimer,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP,
    WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_DISPLAYCHANGE, WM_ENDSESSION, WM_HOTKEY, WM_LBUTTONUP,
    WM_MBUTTONUP, WM_MOUSEMOVE, WM_NULL, WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_RBUTTONUP,
    WM_TIMECHANGE, WM_TIMER, WM_WTSSESSION_CHANGE, WNDCLASSW, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
};

use crate::countdown::{Announcement, Shown, clock_text, display_name, duration_text, status_text};
use crate::focus::FocusMsg;
use crate::log::log;
use crate::prompt::{Placement, Prompts};
use crate::shared::{SUSPEND_ASLEEP, SUSPEND_DISPLAY_OFF, SUSPEND_LOCKED, Shared};
use crate::timer::TimerInfo;
use crate::win::wide;

const WM_TRAY: u32 = WM_APP + 10;
const WM_REFRESH: u32 = WM_APP + 11;
const TRAY_ID: u32 = 1;
/// The one timer of the window: the next wake-up of the countdown host, armed one-shot.
const TIMER_WAKE: usize = 1;
/// Global shortcut ids: the shown countdown, and the user's time-entry timer.
const HOTKEY_COUNTDOWN: i32 = 1;
const HOTKEY_TIMER: i32 = 2;
const DEVICE_NOTIFY_WINDOW_HANDLE: u32 = 0;
/// `NOTIFYICONDATAW.szTip` holds 128 UTF-16 units including the terminator.
const TIP_UNITS: usize = 127;
/// Hovering the icon refreshes the tooltip, at most this often.
const HOVER_REFRESH: Duration = Duration::from_millis(400);
/// Minutes added by the "Add time" submenu.
const ADD_TIME_MS: [u64; 3] = [60_000, 300_000, 600_000];

/// What the notification area shows.
#[derive(Clone, Debug, PartialEq, Eq)]
enum IconKind {
    Recording,
    Paused,
    /// The indicator of the session or the shown countdown: straight-alpha RGBA, `size` x `size`.
    Countdown {
        size: u32,
        pixels: Vec<u8>,
    },
}

/// Main-thread state. Never held across a Win32 call: the notification area and the menu can
/// run window messages, which come back here.
#[derive(Default)]
struct TrayState {
    /// The icon exists in the notification area (false until added, and after Explorer died).
    present: bool,
    kind: Option<IconKind>,
    tip: String,
    /// The handle behind `IconKind::Countdown`, destroyed when replaced.
    countdown_icon: Option<isize>,
    hotkeys: Vec<(i32, Hotkey)>,
    last_hover: Option<Instant>,
    /// The planned start the user was told about: schedule and day.
    told: Option<(i64, u32)>,
}

struct Tray {
    shared: Arc<Shared>,
    taskbar_created: u32,
    icon_recording: HICON,
    icon_paused: HICON,
    fonts: Fonts,
    state: Mutex<TrayState>,
    /// The prompt window, made once the tray window exists. Main thread only.
    prompts: RefCell<Option<Prompts>>,
}

impl Tray {
    fn state(&self) -> MutexGuard<'_, TrayState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

// Written once before the message loop starts, used only on the main thread afterwards.
struct TrayCell(Tray);
unsafe impl Sync for TrayCell {}
unsafe impl Send for TrayCell {}
static TRAY: OnceLock<TrayCell> = OnceLock::new();

/// Start the viewer executable that sits beside the recorder. The viewer is single-instance:
/// a second start only focuses the open window.
pub fn open_viewer() -> Result<(), String> {
    let exe = end_core::paths::sibling_exe(end_core::paths::VIEWER_EXE).ok_or_else(|| {
        format!(
            "{} was not found beside the recorder.",
            end_core::paths::VIEWER_EXE
        )
    })?;
    std::process::Command::new(exe)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("The viewer could not be started: {e}"))
}

fn open_viewer_or_tell(hwnd: HWND) {
    if let Err(message) = open_viewer() {
        log(&message);
        let (text, title) = (wide(&message), wide("Endroll"));
        // SAFETY: valid null-terminated strings.
        unsafe {
            MessageBoxW(hwnd, text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONWARNING);
        }
    }
}

// ----- icons ----------------------------------------------------------------------------------

/// The colors of the application's mark (`public/icon.svg`), as red, green, blue: the tile at its
/// top left and bottom right, the clapperboard, and its dot while recording, in the accent color the
/// app starts with. The recorder has no stylesheet: a change of the accent does not reach the dot.
const MARK_TILE: [(f32, f32, f32); 2] = [(47.0, 75.0, 64.0), (21.0, 27.0, 24.0)];
const MARK_BOARD: (f32, f32, f32) = (168.0, 236.0, 210.0);
const MARK_RECORDING: (f32, f32, f32) = (95.0, 211.0, 168.0);

/// How far a point is from the edge of a rounded rectangle around `center`; negative inside.
fn from_rounded_rect(point: (f32, f32), center: (f32, f32), half: (f32, f32), radius: f32) -> f32 {
    let x = (point.0 - center.0).abs() - half.0 + radius;
    let y = (point.1 - center.1).abs() - half.1 + radius;
    x.max(0.0).hypot(y.max(0.0)) + x.max(y).min(0.0) - radius
}

/// The color of the tray icon at a point, measured in icon sizes from its center. The clapperboard
/// is larger on its tile than in the application's icon, and its bar is filled, so that it reads
/// at 16 pixels.
fn mark_color(x: f32, y: f32, recording: bool) -> Option<(f32, f32, f32)> {
    let point = (x, y);
    if from_rounded_rect(point, (0.0, 0.0), (0.5, 0.5), 0.2) > 0.0 {
        return None;
    }
    let center = 0.15;
    let sign = if recording {
        x.hypot(y - center) <= 0.13
    } else {
        (y - center).abs() <= 0.11 && (0.04..=0.11).contains(&x.abs())
    };
    if sign {
        return Some(if recording {
            MARK_RECORDING
        } else {
            MARK_BOARD
        });
    }
    let board = from_rounded_rect(point, (0.0, center), (0.38, 0.24), 0.08);
    // The bar is hinged at the board's top left corner and stands open. Along and across it:
    let (sin, cos) = 0.25f32.sin_cos();
    let (dx, dy) = (x + 0.38, y + 0.09);
    let (along, across) = (dx * cos - dy * sin, dx * sin + dy * cos);
    let bar = from_rounded_rect((along, across), (0.38, -0.085), (0.38, 0.075), 0.04) <= 0.0;
    let gap = (along + across * 0.6 - 0.18).rem_euclid(0.28) < 0.06;
    if (-0.07..=0.0).contains(&board) || (bar && !gap) {
        return Some(MARK_BOARD);
    }
    let [from, to] = MARK_TILE;
    let down = (x + y + 1.0) / 2.0;
    let mix = |a: f32, b: f32| a + (b - a) * down;
    Some((mix(from.0, to.0), mix(from.1, to.1), mix(from.2, to.2)))
}

/// Draw the tray icon: a clapperboard with a dot while recording, with pause bars otherwise.
fn draw_icon(size: usize, recording: bool) -> Vec<u8> {
    const SS: usize = 4; // supersampling per axis
    let mut px = vec![0u8; size * size * 4];
    let place = |pixel: usize, sub: usize| {
        (pixel as f32 + (sub as f32 + 0.5) / SS as f32) / size as f32 - 0.5
    };
    for y in 0..size {
        for x in 0..size {
            let (mut r, mut g, mut b, mut a) = (0f32, 0f32, 0f32, 0f32);
            for sy in 0..SS {
                for sx in 0..SS {
                    if let Some((cr, cg, cb)) = mark_color(place(x, sx), place(y, sy), recording) {
                        r += cr;
                        g += cg;
                        b += cb;
                        a += 1.0;
                    }
                }
            }
            if a > 0.0 {
                let i = (y * size + x) * 4;
                px[i] = (b / a) as u8;
                px[i + 1] = (g / a) as u8;
                px[i + 2] = (r / a) as u8;
                px[i + 3] = (a / (SS * SS) as f32 * 255.0) as u8;
            }
        }
    }
    px
}

/// An icon from BGRA pixels, `size` x `size`.
fn icon_from_bgra(pixels: &[u8], size: usize) -> HICON {
    debug_assert_eq!(pixels.len(), size * size * 4);
    // One bit per pixel, each row filled up to two bytes.
    let mask = vec![0u8; size.div_ceil(16) * 2 * size];
    // SAFETY: bitmaps are created from buffers of the stated size and deleted after the icon
    // has copied them.
    unsafe {
        let color = CreateBitmap(size as i32, size as i32, 1, 32, pixels.as_ptr().cast());
        let mono = CreateBitmap(size as i32, size as i32, 1, 1, mask.as_ptr().cast());
        let info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mono,
            hbmColor: color,
        };
        let icon = CreateIconIndirect(&info);
        DeleteObject(color);
        DeleteObject(mono);
        icon
    }
}

fn make_icon(recording: bool) -> HICON {
    let size = small_icon_size() as usize;
    icon_from_bgra(&draw_icon(size, recording), size)
}

/// Straight-alpha RGBA (what the indicator renderer returns) to the premultiplied BGRA of an
/// icon's color bitmap.
fn rgba_to_premultiplied_bgra(rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len());
    for px in rgba.as_chunks::<4>().0 {
        let a = u32::from(px[3]);
        let premul = |c: u8| ((u32::from(c) * a + 127) / 255) as u8;
        out.extend_from_slice(&[premul(px[2]), premul(px[1]), premul(px[0]), px[3]]);
    }
    out
}

/// The size of a notification-area icon for the DPI of the taskbar.
fn small_icon_size() -> u32 {
    // SAFETY: plain Win32 queries with valid arguments.
    unsafe {
        let taskbar = FindWindowW(wide("Shell_TrayWnd").as_ptr(), null());
        let dpi = if taskbar.is_null() {
            0
        } else {
            GetDpiForWindow(taskbar)
        };
        let dpi = if dpi == 0 { GetDpiForSystem() } else { dpi };
        let size = GetSystemMetricsForDpi(SM_CXSMICON, dpi);
        if size >= 8 { size as u32 } else { 16 }
    }
}

// ----- text -----------------------------------------------------------------------------------

/// The state in words, for the tooltip and the first menu line. When only one of screenshots
/// and time tracking runs, it says which.
fn state_text(screenshots_paused: bool, tracking_paused: bool, suspended: u32) -> &'static str {
    if screenshots_paused && tracking_paused {
        "Endroll: paused"
    } else if suspended & SUSPEND_LOCKED != 0 {
        "Endroll: waiting (locked)"
    } else if suspended != 0 {
        "Endroll: waiting (display off)"
    } else if screenshots_paused {
        "Endroll: tracking time, screenshots off"
    } else if tracking_paused {
        "Endroll: taking screenshots, time tracking paused"
    } else {
        "Endroll: recording"
    }
}

fn state_line(shared: &Shared) -> String {
    let state = state_text(
        shared.is_screenshots_paused(),
        shared.is_tracking_paused(),
        shared.suspended(),
    );
    match shared.videos.list().len() {
        0 => state.into(),
        1 => format!("{state}, recording a video"),
        n => format!("{state}, recording {n} videos"),
    }
}

/// The countdown part of the tooltip and the status line.
fn countdown_text(shown: Option<&Shown>) -> String {
    shown.map_or_else(|| "No countdowns".to_string(), status_text)
}

/// At most `max` UTF-16 units, cut between characters.
fn fit_units(text: &str, max: usize) -> String {
    let mut out = String::new();
    let mut units = 0;
    for c in text.chars() {
        units += c.len_utf16();
        if units > max {
            break;
        }
        out.push(c);
    }
    out
}

/// Tooltip: the recording state, then the shown countdown on a second line.
fn tooltip_text(state: &str, shown: Option<&Shown>) -> String {
    fit_units(&format!("{state}\n{}", countdown_text(shown)), TIP_UNITS)
}

/// The session that runs or is paused.
fn active(status: &FocusStatus) -> Option<&Session> {
    let session = &status.current.as_ref()?.session;
    session.status.is_active().then_some(session)
}

/// Tooltip with a session: the recording state, the session, then the countdown, whose name gives
/// way so that its time stays readable.
fn session_tooltip(state: &str, session: &str, shown: Option<&Shown>) -> String {
    let head = format!("{state}\n{session}");
    let Some(shown) = shown else {
        return fit_units(&head, TIP_UNITS);
    };
    let mut shown = shown.clone();
    loop {
        let tip = format!("{head}\n{}", status_text(&shown));
        if tip.encode_utf16().count() <= TIP_UNITS || shown.name.pop().is_none() {
            return fit_units(&tip, TIP_UNITS);
        }
    }
}

/// First line of the menu: the same two facts on one line.
fn menu_status_line(state: &str, shown: Option<&Shown>) -> String {
    format!(
        "{}  |  {}",
        state.replace("Endroll: ", "Status: "),
        countdown_text(shown)
    )
}

/// Copy `text` into a fixed UTF-16 buffer, cut so a terminator fits.
fn fill_units(dst: &mut [u16], text: &str) {
    let mut n = 0;
    for unit in text.encode_utf16().take(dst.len().saturating_sub(1)) {
        dst[n] = unit;
        n += 1;
    }
    if let Some(end) = dst.get_mut(n) {
        *end = 0;
    }
}

/// Title and text of the balloon for countdowns that finished.
fn announcement_text(announcements: &[Announcement]) -> (String, String) {
    let one = |a: &Announcement| format!("{} ({})", a.name, duration_text(a.duration_ms));
    let body = match announcements {
        [] => String::new(),
        [a] if a.while_closed => format!("{} finished while Endroll was not running.", one(a)),
        [a] => format!("{} is done.", one(a)),
        many => {
            let list: Vec<String> = many.iter().map(one).collect();
            format!("{} timers are done: {}.", many.len(), list.join(", "))
        }
    };
    ("Timer finished".to_string(), fit_units(&body, 255))
}

/// A length of time for the away balloon: "7 min", "1 h 05 min".
fn away_duration_text(ms: i64) -> String {
    let minutes = ((ms.max(0) + 30_000) / 60_000).max(1);
    if minutes < 60 {
        format!("{minutes} min")
    } else if minutes % 60 == 0 {
        format!("{} h", minutes / 60)
    } else {
        format!("{} h {:02} min", minutes / 60, minutes % 60)
    }
}

fn away_text(away: &Away) -> (String, String) {
    (
        "Time away".to_string(),
        format!(
            "You were away for {} while the timer ran. Open Endroll to keep or discard that time.",
            away_duration_text(away.to_ts - away.from_ts)
        ),
    )
}

/// The minute of the local day at `ts`, counted from the local time of `now`.
fn local_minute(ts: i64, now: i64) -> u32 {
    // SAFETY: the structure is filled by the call.
    let time = unsafe {
        let mut time: SYSTEMTIME = std::mem::zeroed();
        GetLocalTime(&mut time);
        time
    };
    let seconds = u32::from(time.wHour) * 3600 + u32::from(time.wMinute) * 60;
    let of_day =
        i64::from(seconds + u32::from(time.wSecond)) * 1000 + i64::from(time.wMilliseconds);
    // Rounded: the two clocks are read a moment apart.
    ((of_day + ts - now + 500).rem_euclid(86_400_000) / 60_000) as u32
}

// ----- menu -----------------------------------------------------------------------------------

/// What a menu item does. Countdown commands act on the countdown that was shown when the menu
/// was opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuAction {
    Open,
    ToggleRecording,
    ToggleScreenshots,
    /// One screenshot of the monitor in use, now.
    CaptureScreen,
    /// Finish the videos being recorded.
    StopVideos,
    Exit,
    Countdown(TimerCommand),
    Preset(usize),
    Show(u64),
    /// Start or stop the user's time-entry timer.
    TimerToggle,
    /// Continue the n-th recent entry offered when the menu was opened.
    Continue(usize),
    /// About focus sessions and the current prompt.
    Focus(focus::Choice),
}

const CONTINUE_BASE: usize = 100;
const SHOW_BASE: usize = 1 << 20;
const PRESET_BASE: usize = 1000;
const ADD_BASE: usize = 20;

impl MenuAction {
    /// The command id of the menu item (never 0, which means "nothing chosen").
    fn id(self) -> usize {
        match self {
            MenuAction::Open => 1,
            MenuAction::ToggleRecording => 2,
            MenuAction::Exit => 3,
            MenuAction::TimerToggle => 4,
            MenuAction::ToggleScreenshots => 5,
            MenuAction::CaptureScreen => 6,
            MenuAction::StopVideos => 7,
            MenuAction::Continue(i) => CONTINUE_BASE + i,
            MenuAction::Focus(choice) => choice.id(),
            MenuAction::Countdown(TimerCommand::Start) => 10,
            MenuAction::Countdown(TimerCommand::Pause) => 11,
            MenuAction::Countdown(TimerCommand::Resume) => 12,
            MenuAction::Countdown(TimerCommand::Restart) => 13,
            MenuAction::Countdown(TimerCommand::Stop) => 14,
            MenuAction::Countdown(TimerCommand::Reset) => 15,
            MenuAction::Countdown(TimerCommand::AddTime(ms)) => {
                ADD_BASE
                    + ADD_TIME_MS
                        .iter()
                        .position(|m| *m == ms)
                        .expect("only the listed amounts are offered")
            }
            MenuAction::Preset(i) => PRESET_BASE + i,
            MenuAction::Show(id) => SHOW_BASE + id as usize,
        }
    }

    fn from_id(id: usize) -> Option<Self> {
        Some(match id {
            1 => MenuAction::Open,
            2 => MenuAction::ToggleRecording,
            3 => MenuAction::Exit,
            4 => MenuAction::TimerToggle,
            5 => MenuAction::ToggleScreenshots,
            6 => MenuAction::CaptureScreen,
            7 => MenuAction::StopVideos,
            i if (CONTINUE_BASE..CONTINUE_BASE + crate::timer::RECENT_LIMIT).contains(&i) => {
                MenuAction::Continue(i - CONTINUE_BASE)
            }
            10 => MenuAction::Countdown(TimerCommand::Start),
            11 => MenuAction::Countdown(TimerCommand::Pause),
            12 => MenuAction::Countdown(TimerCommand::Resume),
            13 => MenuAction::Countdown(TimerCommand::Restart),
            14 => MenuAction::Countdown(TimerCommand::Stop),
            15 => MenuAction::Countdown(TimerCommand::Reset),
            i if (ADD_BASE..ADD_BASE + ADD_TIME_MS.len()).contains(&i) => {
                MenuAction::Countdown(TimerCommand::AddTime(ADD_TIME_MS[i - ADD_BASE]))
            }
            i if (PRESET_BASE..SHOW_BASE).contains(&i) => MenuAction::Preset(i - PRESET_BASE),
            i if i >= SHOW_BASE => MenuAction::Show((i - SHOW_BASE) as u64),
            i => MenuAction::Focus(focus::Choice::from_id(i)?),
        })
    }
}

/// The menu as data, so its content can be tested without a window.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Item {
    /// A grayed line of text.
    Info(String),
    Separator,
    Action {
        label: String,
        action: MenuAction,
        checked: bool,
    },
    Submenu {
        label: String,
        enabled: bool,
        items: Vec<Item>,
    },
}

impl Item {
    fn action(label: impl Into<String>, action: MenuAction) -> Item {
        Item::Action {
            label: label.into(),
            action,
            checked: false,
        }
    }
}

/// An ampersand in a name would underline the next letter.
fn menu_escape(text: &str) -> String {
    text.replace('&', "&&")
}

struct MenuInput<'a> {
    state: &'a str,
    shown: Option<&'a Shown>,
    views: &'a [CountdownView],
    presets: &'a [Preset],
    /// Time tracking is paused: the toggle offers Resume.
    paused: bool,
    /// Screenshots are turned on.
    screenshots: bool,
    /// Videos being recorded.
    videos: &'a [Recording],
    /// The user's time-entry timer; `None` when the time record could not be read.
    timer: Option<&'a TimerInfo>,
    now_ts: i64,
}

fn menu_model(input: &MenuInput) -> Vec<Item> {
    let mut m = vec![
        Item::Info(menu_status_line(input.state, input.shown)),
        Item::Separator,
    ];
    match input.videos {
        [] => {}
        [one] => {
            let name = menu_escape(&fit_units(&one.app_name, 48));
            m.push(Item::action(
                format!("Stop recording {name}"),
                MenuAction::StopVideos,
            ));
            m.push(Item::Separator);
        }
        more => {
            m.push(Item::action(
                format!("Stop recording {} windows", more.len()),
                MenuAction::StopVideos,
            ));
            m.push(Item::Separator);
        }
    }
    if let Some(shown) = input.shown {
        let command = |label: &str, command| Item::action(label, MenuAction::Countdown(command));
        match shown.phase {
            CountdownPhase::Idle => m.push(command("Start", TimerCommand::Start)),
            CountdownPhase::Running => m.push(command("Pause", TimerCommand::Pause)),
            CountdownPhase::Paused => m.push(command("Resume", TimerCommand::Resume)),
            CountdownPhase::Finished => {
                m.push(command("Restart", TimerCommand::Restart));
                m.push(command("Dismiss", TimerCommand::Stop));
            }
        }
        if !matches!(shown.phase, CountdownPhase::Idle | CountdownPhase::Finished) {
            m.push(command("Reset", TimerCommand::Reset));
            m.push(command("Stop", TimerCommand::Stop));
        }
        if shown.phase != CountdownPhase::Idle {
            m.push(Item::Submenu {
                label: "Add time".into(),
                enabled: true,
                items: ADD_TIME_MS
                    .iter()
                    .map(|ms| {
                        let minutes = ms / 60_000;
                        Item::action(
                            format!("+{minutes} minute{}", if minutes == 1 { "" } else { "s" }),
                            MenuAction::Countdown(TimerCommand::AddTime(*ms)),
                        )
                    })
                    .collect(),
            });
        }
        m.push(Item::Separator);
    }
    m.push(Item::Submenu {
        label: "Quick start".into(),
        enabled: !input.presets.is_empty(),
        items: input
            .presets
            .iter()
            .enumerate()
            .map(|(i, p)| {
                Item::action(
                    format!(
                        "{} ({})",
                        menu_escape(&p.name),
                        duration_text(p.duration_ms)
                    ),
                    MenuAction::Preset(i),
                )
            })
            .collect(),
    });
    if input.views.len() > 1 {
        m.push(Item::Submenu {
            label: "Show in tray".into(),
            enabled: true,
            items: input
                .views
                .iter()
                .filter(|v| (v.id as usize) < SHOW_BASE)
                .map(|v| Item::Action {
                    // A tab puts the time in the menu's right-aligned column.
                    label: format!(
                        "{}\t{}",
                        menu_escape(&display_name(&v.name)),
                        clock_text(v.remaining_ms)
                    ),
                    action: MenuAction::Show(v.id),
                    checked: v.shown,
                })
                .collect(),
        });
    }
    if let Some(timer) = input.timer {
        m.push(Item::Separator);
        match &timer.running {
            Some(running) => {
                m.push(Item::Info(format!(
                    "Tracking: {}\t{}",
                    menu_escape(&fit_units(&running.label, 48)),
                    crate::timer::elapsed_text(input.now_ts - running.start_ts)
                )));
                m.push(Item::action("Stop timer", MenuAction::TimerToggle));
            }
            None => {
                m.push(Item::Info("Tracking: no timer running".into()));
                m.push(Item::action("Start timer", MenuAction::TimerToggle));
            }
        }
        m.push(Item::Submenu {
            label: "Continue".into(),
            enabled: !timer.recent.is_empty(),
            items: timer
                .recent
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    Item::action(
                        menu_escape(&fit_units(&r.label, 60)),
                        MenuAction::Continue(i),
                    )
                })
                .collect(),
        });
    }
    m.push(Item::Separator);
    m.push(Item::action("Open viewer", MenuAction::Open));
    m.push(Item::action(
        if input.paused {
            "Resume recording"
        } else {
            "Pause recording"
        },
        MenuAction::ToggleRecording,
    ));
    m.push(Item::Action {
        label: "Take screenshots".into(),
        action: MenuAction::ToggleScreenshots,
        checked: input.screenshots,
    });
    m.push(Item::action(
        "Capture full screen now",
        MenuAction::CaptureScreen,
    ));
    m.push(Item::Separator);
    m.push(Item::action("Exit", MenuAction::Exit));
    m
}

/// Create the Win32 menu for the items. The caller destroys it (which destroys submenus).
///
/// # Safety
/// Plain menu calls; the strings only need to live for each call.
unsafe fn realize(items: &[Item]) -> HMENU {
    // SAFETY: see above.
    unsafe {
        let menu = CreatePopupMenu();
        for item in items {
            match item {
                Item::Info(text) => {
                    AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, wide(text).as_ptr());
                }
                Item::Separator => {
                    AppendMenuW(menu, MF_SEPARATOR, 0, null());
                }
                Item::Action {
                    label,
                    action,
                    checked,
                } => {
                    let flags = MF_STRING | if *checked { MF_CHECKED } else { 0 };
                    AppendMenuW(menu, flags, action.id(), wide(label).as_ptr());
                }
                Item::Submenu {
                    label,
                    enabled,
                    items,
                } => {
                    let sub = realize(items);
                    let flags = MF_POPUP | if *enabled { 0 } else { MF_GRAYED };
                    AppendMenuW(menu, flags, sub as usize, wide(label).as_ptr());
                }
            }
        }
        menu
    }
}

fn show_menu(hwnd: HWND, tray: &Tray) {
    let shared = &tray.shared;
    let settings = shared.settings();
    let (shown, views) = {
        let host = shared.host();
        (host.shown(), host.views())
    };
    // Screenshots being off is the normal state, so time tracking alone decides what is offered.
    let paused = shared.is_tracking_paused();
    let screenshots = !shared.is_screenshots_paused();
    // The time record is read for this one menu; a failure only leaves the timer lines out.
    let db = crate::timer::open().map_err(|e| log(&e)).ok();
    let timer = db
        .as_ref()
        .and_then(|db| crate::timer::info(db).map_err(|e| log(&e.to_string())).ok());
    let now = end_core::now_ms();
    let status = shared.focus_status();
    let last = db.as_ref().and_then(|db| {
        db.session_last_settings()
            .map_err(|e| log(&e.to_string()))
            .ok()
            .flatten()
    });
    let prompt = tray
        .prompts
        .borrow()
        .as_ref()
        .and_then(|prompts| prompts.current());
    let mut model = menu_model(&MenuInput {
        state: &state_line(shared),
        videos: &shared.videos.list(),
        shown: shown.as_ref(),
        views: &views,
        presets: &settings.countdown.presets,
        paused,
        screenshots,
        timer: timer.as_ref(),
        now_ts: now,
    });
    let sessions = focus::menu(&focus::MenuInput {
        status: &status,
        last: last.as_ref(),
        prompt: prompt.as_ref(),
        now,
        today: end_core::storage::day_of(now),
        next_minute: status
            .next
            .as_ref()
            .map_or(0, |next| local_minute(next.start_ts, now)),
    });
    // Below the status line and its separator.
    model.splice(2..2, sessions);
    // SAFETY: the menu is created, shown and destroyed here; strings outlive the calls.
    let chosen = unsafe {
        let menu = realize(&model);
        SetMenuDefaultItem(menu, MenuAction::Open.id() as u32, 0);
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        // Required so the menu closes when the user clicks elsewhere.
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            0,
            hwnd,
            null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        cmd
    };
    let Some(action) = usize::try_from(chosen).ok().and_then(MenuAction::from_id) else {
        return;
    };
    match action {
        MenuAction::Open => open_viewer_or_tell(hwnd),
        MenuAction::ToggleRecording => shared.set_paused(!paused),
        MenuAction::ToggleScreenshots => shared.set_screenshots_paused(screenshots),
        MenuAction::CaptureScreen => shared.send(crate::shared::Msg::Capture(
            end_core::ipc::CaptureTarget::AllMonitors,
        )),
        MenuAction::StopVideos => {
            shared.videos.stop(|_| true);
            shared.notify();
        }
        MenuAction::Exit => {
            // SAFETY: destroying our own window ends the message loop and the recorder.
            unsafe { DestroyWindow(hwnd) };
        }
        MenuAction::Focus(focus::Choice::Answer(i)) => {
            if let Some((model, _)) = &prompt
                && let Some(button) = model.buttons.get(i)
                && let Ok(mut prompts) = tray.prompts.try_borrow_mut()
                && let Some(prompts) = prompts.as_mut()
            {
                prompts.choose(model.id, button.id);
            }
        }
        MenuAction::Focus(choice) => {
            change_session(hwnd, tray, choice, &status, last.as_ref());
        }
        MenuAction::Countdown(command) => {
            if let Some(shown) = shown {
                change(
                    hwnd,
                    tray,
                    &CountdownAction::Command {
                        id: shown.id,
                        command,
                    },
                );
            }
        }
        MenuAction::Show(id) => change(hwnd, tray, &CountdownAction::Show { id }),
        MenuAction::TimerToggle => {
            if let Some(db) = &db {
                timer_done(hwnd, crate::timer::toggle(db, end_core::now_ms()), false);
            }
        }
        MenuAction::Continue(i) => {
            if let (Some(db), Some(recent)) = (&db, timer.as_ref().and_then(|t| t.recent.get(i))) {
                let result = crate::timer::continue_entry(db, recent.id, end_core::now_ms());
                timer_done(hwnd, result, false);
            }
        }
        MenuAction::Preset(i) => {
            if let Some(preset) = settings.countdown.presets.get(i) {
                let added = shared.host().quick_start(&preset.name, preset.duration_ms);
                saved_and_refreshed(hwnd, tray);
                // Recorded once the countdown timer is armed: the record may have to wait.
                if let Some(added) = added
                    && let Err(message) = shared.record_added_countdown(&added, crate::timer::open)
                {
                    log(&message);
                    balloon(hwnd, "Endroll", &fit_units(&message, 255), true);
                    refresh(hwnd, tray);
                }
            }
        }
    }
}

// ----- the time-entry timer -------------------------------------------------------------------

/// After a timer action: a failure is always shown; a success only when the user cannot see
/// what happened (the shortcut, which has no menu to look at afterwards).
fn timer_done(hwnd: HWND, result: end_time::Result<String>, announce: bool) {
    match result {
        Ok(text) if announce => {
            balloon(hwnd, "Endroll", &text, true);
        }
        Ok(_) => {}
        Err(e) => {
            log(&e.to_string());
            balloon(hwnd, "Endroll", &fit_units(&e.to_string(), 255), true);
        }
    }
}

fn toggle_timer(hwnd: HWND) {
    match crate::timer::open() {
        Ok(db) => timer_done(hwnd, crate::timer::toggle(&db, end_core::now_ms()), true),
        Err(message) => {
            log(&message);
            balloon(hwnd, "Endroll", &fit_units(&message, 255), true);
        }
    }
}

// ----- countdown changes ----------------------------------------------------------------------

/// Apply one countdown change made at the tray, then save and redraw.
fn change(hwnd: HWND, tray: &Tray, action: &CountdownAction) {
    let result = tray.shared.host().apply(action);
    if let Err(message) = result {
        log(&message);
    }
    saved_and_refreshed(hwnd, tray);
}

fn change_session(
    hwnd: HWND,
    tray: &Tray,
    choice: focus::Choice,
    status: &FocusStatus,
    last: Option<&focus::Last>,
) {
    if let Some((session, change)) = focus::change(choice, status, last)
        && let Err(message) = crate::focus::call(&tray.shared, session, None, change)
    {
        log(&message);
        balloon(hwnd, "Endroll", &fit_units(&message, 255), true);
    }
}

/// A click pauses or goes on with what the icon shows: the session, else the countdown.
fn toggle_icon(hwnd: HWND, tray: &Tray) {
    let status = tray.shared.focus_status();
    match focus::toggle(&status) {
        Some(choice) => change_session(hwnd, tray, choice, &status, None),
        None => toggle_shown(hwnd, tray),
    }
}

fn toggle_shown(hwnd: HWND, tray: &Tray) {
    let result = tray.shared.host().toggle_shown();
    if let Err(message) = result {
        log(&message);
    }
    saved_and_refreshed(hwnd, tray);
}

/// The host was changed on this thread: write the file (the lock is already released), then
/// bring the icon and the timer up to date.
fn saved_and_refreshed(hwnd: HWND, tray: &Tray) {
    tray.shared.save_countdowns();
    refresh(hwnd, tray);
}

// ----- the notification area ------------------------------------------------------------------

fn notify_data(hwnd: HWND) -> NOTIFYICONDATAW {
    // SAFETY: an all-zero NOTIFYICONDATAW is valid; the size is set next.
    let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = hwnd;
    data.uID = TRAY_ID;
    data
}

/// What the icon and tooltip should be now.
fn desired_icon(tray: &Tray, settings: &Settings) -> (IconKind, String) {
    let shared = &tray.shared;
    let style = &settings.countdown.indicator;
    let (shown, input) = {
        let host = shared.host();
        (host.shown(), host.indicator_input(style.blink_finished))
    };
    let status = shared.focus_status();
    let session = active(&status);
    let now = end_core::now_ms();
    let tip = match session {
        Some(session) => session_tooltip(
            &state_line(shared),
            &focus::session_text(session, now),
            shown.as_ref(),
        ),
        None => tooltip_text(&state_line(shared), shown.as_ref()),
    };
    if let Some(session) = session {
        let size = small_icon_size();
        let (style, input) = focus::indicator(style, session, now);
        let pixels = indicator::render(&style, &input, size, &tray.fonts);
        return (IconKind::Countdown { size, pixels }, tip);
    }
    let kind = match (&shown, input) {
        (Some(shown), Some(input)) if shown.phase != CountdownPhase::Idle => {
            let size = small_icon_size();
            IconKind::Countdown {
                size,
                pixels: indicator::render(style, &input, size, &tray.fonts),
            }
        }
        _ if shared.is_recording() || !shared.videos.list().is_empty() => IconKind::Recording,
        _ => IconKind::Paused,
    };
    (kind, tip)
}

/// Add the icon (`add`) or bring it up to date. Nothing is sent when neither the pixels nor
/// the tooltip changed (N8).
fn sync_icon(hwnd: HWND, tray: &Tray, settings: &Settings, add: bool) {
    let (kind, tip) = desired_icon(tray, settings);
    let (icon_changed, tip_changed) = {
        let st = tray.state();
        if !add && !st.present {
            return;
        }
        (st.kind.as_ref() != Some(&kind), st.tip != tip)
    };
    if !add && !icon_changed && !tip_changed {
        return;
    }
    let new_countdown_icon = match &kind {
        IconKind::Countdown { size, pixels } if icon_changed || add => Some(icon_from_bgra(
            &rgba_to_premultiplied_bgra(pixels),
            *size as usize,
        )),
        _ => None,
    };
    let mut data = notify_data(hwnd);
    data.uFlags = NIF_TIP;
    fill_units(&mut data.szTip, &tip);
    if add || icon_changed {
        data.uFlags |= NIF_ICON;
        data.hIcon = match (&kind, new_countdown_icon) {
            (IconKind::Countdown { .. }, Some(icon)) => icon,
            (IconKind::Recording, _) => tray.icon_recording,
            _ => tray.icon_paused,
        };
    }
    if add {
        data.uFlags |= NIF_MESSAGE;
        data.uCallbackMessage = WM_TRAY;
    }
    // SAFETY: the structure is fully initialised and sized; the tooltip fits its buffer.
    let ok = unsafe { Shell_NotifyIconW(if add { NIM_ADD } else { NIM_MODIFY }, &data) } != 0;
    let replaced = {
        let mut st = tray.state();
        if add {
            st.present = ok;
        }
        if ok {
            st.kind = Some(kind);
            st.tip = tip;
        }
        // The shell has copied the icon; the handle that was shown before is no longer needed.
        if ok && (icon_changed || add) {
            std::mem::replace(
                &mut st.countdown_icon,
                new_countdown_icon.map(|i| i as isize),
            )
        } else {
            None
        }
    };
    if let Some(old) = replaced {
        // SAFETY: a handle this module created and replaced.
        unsafe { DestroyIcon(old as HICON) };
    } else if !ok && let Some(unused) = new_countdown_icon {
        // SAFETY: as above; the shell did not take it.
        unsafe { DestroyIcon(unused) };
    }
}

/// Show a balloon through the tray icon. Returns whether the shell accepted it.
fn balloon(hwnd: HWND, title: &str, text: &str, silent: bool) -> bool {
    let mut data = notify_data(hwnd);
    data.uFlags = NIF_INFO;
    fill_units(&mut data.szInfoTitle, title);
    fill_units(&mut data.szInfo, text);
    data.dwInfoFlags = NIIF_INFO | if silent { NIIF_NOSOUND } else { 0 };
    // SAFETY: the structure is fully initialised and sized; the texts fit their buffers.
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) != 0 }
}

/// Tell the user about countdowns that finished and about time away, once the icon exists.
fn flush_notices(hwnd: HWND, tray: &Tray, settings: &Settings) {
    if !tray.state().present {
        // They wait: the icon is added again after TaskbarCreated.
        return;
    }
    let shared = &tray.shared;
    let announcements = shared.host().take_announcements();
    if !announcements.is_empty() && settings.countdown.notifications {
        let (title, text) = announcement_text(&announcements);
        balloon(hwnd, &title, &text, !settings.countdown.sound);
    }
    if settings.away_prompt
        && let Some(away) = shared.take_away_notice()
    {
        let (title, text) = away_text(&away);
        balloon(hwnd, &title, &text, true);
    }
    for notice in shared.videos.take_notices() {
        balloon(hwnd, notice.title, &fit_units(&notice.text, 255), true);
    }
    let status = shared.focus_status();
    let told = tray.state().told;
    if let Some(next) = &status.next
        && let focus::Notice::Tell(text) = focus::notice(
            Some(next),
            settings.focus_notice_min,
            end_core::now_ms(),
            told,
        )
        && balloon(hwnd, "Focus session soon", &fit_units(&text, 255), false)
    {
        tray.state().told = Some((next.schedule_id, next.day));
    }
}

fn arm_timer(hwnd: HWND, tray: &Tray, settings: &Settings, asleep: bool, hidden: bool) {
    let delay = if asleep {
        None
    } else {
        let status = tray.shared.focus_status();
        let session = active(&status);
        let style = &settings.countdown.indicator;
        let size = small_icon_size();
        let now = end_core::now_ms();
        // Behind a session's icon only the countdowns' ends matter.
        let countdown = tray
            .shared
            .host()
            .next_wake_ms(style, size, hidden || session.is_some());
        let icon = session
            .filter(|_| !hidden)
            .and_then(|s| focus::icon_wake_ms(style, s, now, size));
        let told = tray.state().told;
        let notice = match focus::notice(status.next.as_ref(), settings.focus_notice_min, now, told)
        {
            focus::Notice::In(ms) => Some(ms),
            _ => None,
        };
        [countdown, icon, notice].into_iter().flatten().min()
    };
    // SAFETY: plain timer calls on our own window.
    unsafe {
        match delay {
            Some(ms) => {
                SetTimer(hwnd, TIMER_WAKE, ms.clamp(10, i32::MAX as u64) as u32, None);
            }
            None => {
                KillTimer(hwnd, TIMER_WAKE);
            }
        }
    }
}

/// Hand the prompt window what was asked of it.
fn take_asks(tray: &Tray) {
    // Busy means this is a message of the prompt's own call: the outer one goes on.
    if let Ok(mut prompts) = tray.prompts.try_borrow_mut()
        && let Some(prompts) = prompts.as_mut()
    {
        for ask in tray.shared.take_asks() {
            prompts.handle(ask);
        }
    }
}

/// Bring everything up to date: tick the countdowns, redraw the icon, notify, and arm the
/// next wake-up. Called on every refresh message, timer, hotkey and time change.
fn refresh(hwnd: HWND, tray: &Tray) {
    let shared = &tray.shared;
    let settings = shared.settings();
    let suspended = shared.suspended();
    // While the machine sleeps nothing ticks: the monotonic clock may not have counted the
    // sleep, and the resume handler resynchronizes before the first tick.
    let asleep = suspended & SUSPEND_ASLEEP != 0;
    // Locked or display off: nobody sees the icon, so it is not redrawn.
    let hidden = suspended & (SUSPEND_LOCKED | SUSPEND_DISPLAY_OFF | SUSPEND_ASLEEP) != 0;
    sync_hotkeys(hwnd, tray, &settings);
    if !asleep {
        let finished = !shared.host().tick().is_empty();
        if finished {
            shared.save_countdowns();
        }
    }
    if !hidden {
        sync_icon(hwnd, tray, &settings, false);
    }
    flush_notices(hwnd, tray, &settings);
    take_asks(tray);
    arm_timer(hwnd, tray, &settings, asleep, hidden);
}

// ----- shortcuts ------------------------------------------------------------------------------

/// Modifiers and virtual key of a shortcut, without `MOD_NOREPEAT`.
fn hotkey_keys(hotkey: Hotkey) -> Option<(u32, u32)> {
    let ctrl_alt = MOD_CONTROL | MOD_ALT;
    let ctrl_shift = MOD_CONTROL | MOD_SHIFT;
    Some(match hotkey {
        Hotkey::Off => return None,
        Hotkey::CtrlAltSpace => (ctrl_alt, u32::from(VK_SPACE)),
        Hotkey::CtrlAltT => (ctrl_alt, u32::from(b'T')),
        Hotkey::CtrlShiftF9 => (ctrl_shift, u32::from(VK_F9)),
        Hotkey::CtrlAltS => (ctrl_alt, u32::from(b'S')),
        Hotkey::CtrlShiftF10 => (ctrl_shift, u32::from(VK_F10)),
    })
}

/// The shortcuts the settings ask for, by id.
fn wanted_hotkeys(settings: &Settings) -> Vec<(i32, Hotkey)> {
    vec![
        (HOTKEY_COUNTDOWN, settings.countdown.hotkey),
        (HOTKEY_TIMER, settings.timer_hotkey),
    ]
}

/// Register the shortcuts the settings ask for and release the ones they no longer ask for.
fn sync_hotkeys(hwnd: HWND, tray: &Tray, settings: &Settings) {
    let wanted = wanted_hotkeys(settings);
    let previous = {
        let mut st = tray.state();
        if st.hotkeys == wanted {
            return;
        }
        std::mem::replace(&mut st.hotkeys, wanted.clone())
    };
    // SAFETY: registering and releasing shortcuts of our own window.
    unsafe {
        for (id, _) in previous {
            UnregisterHotKey(hwnd, id);
        }
        for (id, hotkey) in wanted {
            if let Some((modifiers, key)) = hotkey_keys(hotkey)
                && RegisterHotKey(hwnd, id, modifiers | MOD_NOREPEAT, key) == 0
            {
                log(&format!(
                    "the shortcut {hotkey:?} could not be registered; another program may use it"
                ));
            }
        }
    }
}

fn release_hotkeys(hwnd: HWND, tray: &Tray) {
    let held = std::mem::take(&mut tray.state().hotkeys);
    for (id, _) in held {
        // SAFETY: releasing shortcuts of our own window.
        unsafe { UnregisterHotKey(hwnd, id) };
    }
}

// ----- the window -----------------------------------------------------------------------------

fn click(hwnd: HWND, tray: &Tray, action: ClickAction) {
    match action {
        ClickAction::OpenWindow => open_viewer_or_tell(hwnd),
        ClickAction::ToggleStartPause => toggle_icon(hwnd, tray),
        ClickAction::ShowMenu => show_menu(hwnd, tray),
        ClickAction::None => {}
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let Some(TrayCell(tray)) = TRAY.get() else {
        // SAFETY: forwarding unchanged arguments.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    let shared = &tray.shared;
    match msg {
        WM_TRAY => {
            match lparam as u32 {
                WM_LBUTTONUP => click(hwnd, tray, shared.settings().countdown.left_click),
                WM_MBUTTONUP => toggle_icon(hwnd, tray),
                WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd, tray),
                WM_MOUSEMOVE => {
                    // The tooltip shows the time left as of the last redraw; hovering brings
                    // it up to date without any timer running.
                    let due = {
                        let mut st = tray.state();
                        let due = st.last_hover.is_none_or(|t| t.elapsed() >= HOVER_REFRESH);
                        if due {
                            st.last_hover = Some(Instant::now());
                        }
                        due
                    };
                    if due {
                        refresh(hwnd, tray);
                    }
                }
                _ => {}
            }
            0
        }
        WM_REFRESH => {
            refresh(hwnd, tray);
            0
        }
        WM_TIMER if wparam == TIMER_WAKE => {
            // One-shot: re-armed by the refresh when something still needs a wake-up.
            // SAFETY: killing our own timer.
            unsafe { KillTimer(hwnd, TIMER_WAKE) };
            refresh(hwnd, tray);
            0
        }
        WM_HOTKEY => {
            match wparam as i32 {
                HOTKEY_COUNTDOWN => toggle_shown(hwnd, tray),
                HOTKEY_TIMER => toggle_timer(hwnd),
                _ => {}
            }
            0
        }
        WM_TIMECHANGE => {
            shared.send_focus(FocusMsg::ClockChanged);
            // The wall clock was set: the saved end times are wall-clock times, so write them
            // again, and look whether a countdown has ended.
            shared.save_countdowns();
            refresh(hwnd, tray);
            0
        }
        WM_WTSSESSION_CHANGE => {
            match wparam as u32 {
                WTS_SESSION_LOCK => shared.set_suspended(SUSPEND_LOCKED, true),
                WTS_SESSION_UNLOCK => {
                    shared.set_suspended(SUSPEND_LOCKED, false);
                    crate::input::request_hook_reinstall(shared);
                }
                _ => {}
            }
            0
        }
        WM_POWERBROADCAST => {
            match wparam as u32 {
                PBT_APMSUSPEND => shared.set_suspended(SUSPEND_ASLEEP, true),
                PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => {
                    // Before the flag is cleared, so the first tick sees corrected deadlines.
                    shared.host().resume();
                    shared.set_suspended(SUSPEND_ASLEEP, false);
                    crate::input::request_hook_reinstall(shared);
                }
                PBT_POWERSETTINGCHANGE => {
                    // SAFETY: for this event lparam points to a POWERBROADCAST_SETTING.
                    let setting = unsafe { &*(lparam as *const POWERBROADCAST_SETTING) };
                    let g = &setting.PowerSetting;
                    let d = &GUID_CONSOLE_DISPLAY_STATE;
                    let same = g.data1 == d.data1
                        && g.data2 == d.data2
                        && g.data3 == d.data3
                        && g.data4 == d.data4;
                    if same && setting.DataLength >= 1 {
                        // 0 = off, 1 = on, 2 = dimmed.
                        let off = setting.Data[0] == 0;
                        shared.set_suspended(SUSPEND_DISPLAY_OFF, off);
                        if !off {
                            crate::input::request_hook_reinstall(shared);
                        }
                    }
                }
                _ => {}
            }
            1
        }
        WM_DISPLAYCHANGE => {
            crate::input::request_hook_reinstall(shared);
            // The icon size may have changed with the DPI.
            refresh(hwnd, tray);
            0
        }
        WM_QUERYENDSESSION => 1,
        WM_ENDSESSION => {
            if wparam != 0 {
                // SAFETY: destroying our own window ends the message loop and the recorder.
                unsafe { DestroyWindow(hwnd) };
            }
            0
        }
        WM_CLOSE => {
            // SAFETY: as above.
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_DESTROY => {
            release_hotkeys(hwnd, tray);
            if let Ok(mut prompts) = tray.prompts.try_borrow_mut() {
                prompts.take();
            }
            // SAFETY: removing our own icon and timer, unregistering what `run` registered;
            // ends the message loop.
            unsafe {
                KillTimer(hwnd, TIMER_WAKE);
                Shell_NotifyIconW(NIM_DELETE, &notify_data(hwnd));
                WTSUnRegisterSessionNotification(hwnd);
                PostQuitMessage(0);
            }
            0
        }
        _ if msg == tray.taskbar_created && msg != 0 => {
            // Explorer restarted: the icon is gone and must be added again; notices that were
            // waiting for it are shown after that.
            sync_icon(hwnd, tray, &shared.settings(), true);
            refresh(hwnd, tray);
            0
        }
        // SAFETY: forwarding unchanged arguments.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Ask the main thread to exit (from the control pipe).
pub fn request_exit(shared: &Shared) {
    let hwnd = shared.main_hwnd.load(Ordering::Relaxed);
    if hwnd != 0 {
        // SAFETY: posting to a window handle.
        unsafe {
            PostMessageW(hwnd as HWND, WM_CLOSE, 0, 0);
        }
    }
}

/// Create the tray window and run the main message loop until Exit.
pub fn run(shared: Arc<Shared>) {
    // SAFETY: standard window class, window and message loop; icons live in TRAY for the
    // whole run and are destroyed at the end.
    unsafe {
        let instance = GetModuleHandleW(null());
        let class_name = wide("EndrollRecorder");
        let class = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance,
            lpszClassName: class_name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&class);
        let _ = TRAY.set(TrayCell(Tray {
            shared: shared.clone(),
            taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            icon_recording: make_icon(true),
            icon_paused: make_icon(false),
            fonts: end_core::countdown::fonts::load(),
            state: Mutex::new(TrayState::default()),
            prompts: RefCell::new(None),
        }));
        // A top-level window that is never shown: unlike a message-only window it receives
        // broadcasts (TaskbarCreated, display and session changes).
        let title = wide("Endroll Recorder");
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            log("could not create the tray window");
            return;
        }
        shared.main_hwnd.store(hwnd as isize, Ordering::Relaxed);
        let listener_hwnd = hwnd as isize;
        shared.set_listener(Box::new(move || {
            PostMessageW(listener_hwnd as HWND, WM_REFRESH, 0, 0);
        }));
        WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        RegisterSuspendResumeNotification(hwnd, DEVICE_NOTIFY_WINDOW_HANDLE);
        RegisterPowerSettingNotification(
            hwnd,
            &GUID_CONSOLE_DISPLAY_STATE,
            DEVICE_NOTIFY_WINDOW_HANDLE,
        );
        if let Some(TrayCell(tray)) = TRAY.get() {
            let answers = shared.clone();
            let mut prompts = Prompts::new(
                hwnd,
                Box::new(move |answer| {
                    answers.send_focus(FocusMsg::Answer(answer));
                }),
            );
            // For the check scripts: prompts work as ever but nothing appears on the screen.
            if std::env::var_os("ENDROLL_OFFSCREEN").is_some() {
                prompts.place(Placement {
                    hidden: true,
                    ..Placement::default()
                });
            }
            *tray.prompts.borrow_mut() = Some(prompts);
            sync_icon(hwnd, tray, &shared.settings(), true);
            // Registers the shortcut, announces what ended while the recorder was off and arms
            // the timer.
            refresh(hwnd, tray);
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        shared.main_hwnd.store(0, Ordering::Relaxed);
        if let Some(TrayCell(tray)) = TRAY.get() {
            DestroyIcon(tray.icon_recording);
            DestroyIcon(tray.icon_paused);
            if let Some(icon) = tray.state().countdown_icon.take() {
                DestroyIcon(icon as HICON);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use end_core::countdown::timer::TimerCommand;

    #[test]
    fn tray_text_says_what_is_paused_when_only_one_is() {
        assert_eq!(state_text(false, false, 0), "Endroll: recording");
        assert_eq!(state_text(true, true, 0), "Endroll: paused");
        assert_eq!(
            state_text(true, false, 0),
            "Endroll: tracking time, screenshots off"
        );
        assert_eq!(
            state_text(false, true, 0),
            "Endroll: taking screenshots, time tracking paused"
        );
        // Locked or asleep nothing runs, whatever is paused; a full pause still says so.
        assert_eq!(
            state_text(true, false, SUSPEND_LOCKED),
            "Endroll: waiting (locked)"
        );
        assert_eq!(
            state_text(false, false, SUSPEND_ASLEEP),
            "Endroll: waiting (display off)"
        );
        assert_eq!(state_text(true, true, SUSPEND_LOCKED), "Endroll: paused");
    }

    fn shown(name: &str, phase: CountdownPhase, remaining_ms: i64) -> Shown {
        Shown {
            id: 1,
            name: name.into(),
            phase,
            remaining_ms,
            duration_ms: 25 * 60_000,
            overtime: false,
        }
    }

    #[test]
    fn tray_text_fits_the_tooltip_and_has_no_long_dash() {
        // The longest name, in characters that need two UTF-16 units, with the longest time.
        let names = ["x".repeat(40), "W".repeat(40), "\u{1F345}".repeat(40)];
        let phases = [
            CountdownPhase::Idle,
            CountdownPhase::Running,
            CountdownPhase::Paused,
            CountdownPhase::Finished,
        ];
        for (s, t) in [(false, false), (true, false), (false, true), (true, true)] {
            for suspended in [0, SUSPEND_LOCKED, SUSPEND_DISPLAY_OFF] {
                let state = state_text(s, t, suspended);
                assert!(state.encode_utf16().count() < 128);
                assert!(!state.contains('\u{2014}'));
                let mut texts = vec![tooltip_text(state, None), menu_status_line(state, None)];
                for name in &names {
                    for phase in phases {
                        let sh = shown(name, phase, 359_999_000);
                        texts.push(tooltip_text(state, Some(&sh)));
                        texts.push(menu_status_line(state, Some(&sh)));
                        let over = Shown {
                            overtime: true,
                            ..shown(name, phase, -359_999_000)
                        };
                        texts.push(tooltip_text(state, Some(&over)));
                    }
                }
                for text in texts {
                    // NOTIFYICONDATAW.szTip holds 128 UTF-16 units including the terminator;
                    // only the tooltip is limited, but none may carry the long dash.
                    assert!(!text.contains('\u{2014}'), "{text}");
                }
                for name in &names {
                    for phase in phases {
                        let tip = tooltip_text(state, Some(&shown(name, phase, 359_999_000)));
                        assert!(tip.encode_utf16().count() <= TIP_UNITS, "{tip}");
                    }
                }
            }
        }
    }

    #[test]
    fn tray_tooltip_always_says_both_the_recording_state_and_the_countdown() {
        let tip = tooltip_text(
            "Endroll: recording",
            Some(&shown("Focus", CountdownPhase::Running, 754_000)),
        );
        assert_eq!(tip, "Endroll: recording\nFocus: 12:34 left");
        assert_eq!(
            tooltip_text("Endroll: paused", None),
            "Endroll: paused\nNo countdowns"
        );
        let line = menu_status_line(
            "Endroll: recording",
            Some(&shown("Focus", CountdownPhase::Paused, 60_000)),
        );
        assert_eq!(line, "Status: recording  |  Focus: paused, 1:00 left");
    }

    #[test]
    fn tray_tooltip_names_the_session_and_the_countdown() {
        let session = "Session: 24:00 left";
        let countdown = shown("Focus", CountdownPhase::Running, 754_000);
        assert_eq!(
            session_tooltip("Endroll: recording", session, Some(&countdown)),
            "Endroll: recording\nSession: 24:00 left\nFocus: 12:34 left"
        );
        assert_eq!(
            session_tooltip("Endroll: recording", session, None),
            "Endroll: recording\nSession: 24:00 left"
        );
        // The longest of each: the time of the countdown still shows.
        let state = state_text(false, true, 0);
        let long = shown(&"\u{1F345}".repeat(40), CountdownPhase::Paused, 359_999_000);
        let tip = session_tooltip(state, "Session: paused, 10:00:00 left", Some(&long));
        assert!(tip.encode_utf16().count() <= TIP_UNITS, "{tip}");
        assert!(tip.ends_with("left"), "{tip}");
        assert!(!tip.contains('\u{2014}'));
    }

    #[test]
    fn tray_icon_shows_only_a_session_that_runs_or_is_paused() {
        use end_core::focus::{CurrentSession, SessionStatus};
        let mut session = focus::tests::session(Some(60_000), 0);
        let status = |session: Session| FocusStatus {
            current: Some(CurrentSession {
                left_ms: None,
                focused_ms: 0,
                session,
                project: None,
                list: None,
                break_due_ts: None,
            }),
            ..FocusStatus::default()
        };
        assert!(active(&status(session.clone())).is_some());
        session.status = SessionStatus::Paused;
        assert!(active(&status(session.clone())).is_some());
        session.status = SessionStatus::Completed;
        assert!(active(&status(session)).is_none());
        assert!(active(&FocusStatus::default()).is_none());
    }

    #[test]
    fn tray_cuts_text_between_characters() {
        assert_eq!(fit_units("abc", 2), "ab");
        // A surrogate pair is never split.
        assert_eq!(fit_units("a\u{1F345}", 2), "a");
        let mut buffer = [7u16; 4];
        fill_units(&mut buffer, "abcdef");
        assert_eq!(buffer, [97, 98, 99, 0]);
        fill_units(&mut buffer, "a");
        assert_eq!(&buffer[..2], &[97, 0]);
    }

    #[test]
    fn tray_icon_conversion_premultiplies_and_swaps_to_bgra() {
        // Opaque, half transparent, fully transparent.
        let rgba = [200, 100, 50, 255, 200, 100, 50, 128, 200, 100, 50, 0];
        let bgra = rgba_to_premultiplied_bgra(&rgba);
        assert_eq!(&bgra[0..4], &[50, 100, 200, 255]);
        assert_eq!(&bgra[4..8], &[25, 50, 100, 128]);
        assert_eq!(&bgra[8..12], &[0, 0, 0, 0]);
        assert_eq!(rgba_to_premultiplied_bgra(&[]), Vec::<u8>::new());
        // No channel ever exceeds the alpha.
        for a in 0..=255u8 {
            let out = rgba_to_premultiplied_bgra(&[255, 255, 255, a]);
            assert_eq!(out, vec![a, a, a, a]);
        }
    }

    #[test]
    fn tray_rendered_indicator_converts_to_the_size_the_icon_needs() {
        use end_core::countdown::indicator::{IndicatorInput, Visual};
        use end_core::countdown::settings::IndicatorStyle;
        let input = IndicatorInput {
            visual: Visual::Running,
            remaining_ms: 60_000,
            total_ms: 120_000,
            blink_on: true,
        };
        for size in [16u32, 20, 24, 32] {
            let rgba =
                indicator::render(&IndicatorStyle::default(), &input, size, &Fonts::default());
            assert_eq!(rgba.len(), (size * size * 4) as usize);
            let bgra = rgba_to_premultiplied_bgra(&rgba);
            assert_eq!(bgra.len(), rgba.len());
            assert!(
                rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0),
                "something is drawn"
            );
        }
    }

    #[test]
    fn tray_menu_actions_survive_the_round_trip_through_a_command_id() {
        let mut actions = vec![
            MenuAction::Open,
            MenuAction::ToggleRecording,
            MenuAction::Exit,
            MenuAction::Preset(0),
            MenuAction::Preset(19),
            MenuAction::Show(1),
            MenuAction::Show(4_000),
        ];
        for command in [
            TimerCommand::Start,
            TimerCommand::Pause,
            TimerCommand::Resume,
            TimerCommand::Restart,
            TimerCommand::Stop,
            TimerCommand::Reset,
        ] {
            actions.push(MenuAction::Countdown(command));
        }
        for ms in ADD_TIME_MS {
            actions.push(MenuAction::Countdown(TimerCommand::AddTime(ms)));
        }
        let mut ids = Vec::new();
        for action in actions {
            let id = action.id();
            assert_ne!(id, 0);
            assert_eq!(MenuAction::from_id(id), Some(action));
            ids.push(id);
        }
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 7 + 6 + ADD_TIME_MS.len(), "ids are unique");
        assert_eq!(MenuAction::from_id(0), None);
    }

    fn view(id: u64, name: &str, shown: bool) -> CountdownView {
        CountdownView {
            id,
            name: name.into(),
            duration_ms: 60_000,
            repeat: false,
            overtime: false,
            phase: CountdownPhase::Idle,
            remaining_ms: 60_000,
            ends_ts: None,
            shown,
        }
    }

    fn labels(items: &[Item]) -> Vec<String> {
        items
            .iter()
            .map(|i| match i {
                Item::Info(t) => format!("info:{t}"),
                Item::Separator => "-".into(),
                Item::Action { label, checked, .. } => {
                    format!("{}{label}", if *checked { "x " } else { "" })
                }
                Item::Submenu { label, .. } => format!("{label} >"),
            })
            .collect()
    }

    fn model(shown: Option<&Shown>, views: &[CountdownView], paused: bool) -> Vec<Item> {
        let presets = vec![
            Preset {
                name: "Focus".into(),
                duration_ms: 25 * 60_000,
            },
            Preset {
                name: "R&D".into(),
                duration_ms: 90_000,
            },
        ];
        menu_model(&MenuInput {
            state: "Endroll: recording",
            shown,
            views,
            presets: &presets,
            paused,
            screenshots: false,
            videos: &[],
            timer: None,
            now_ts: 0,
        })
    }

    #[test]
    fn tray_menu_shows_the_timer_and_offers_recent_entries_to_continue() {
        let timer = TimerInfo {
            running: Some(crate::timer::Running {
                label: "Endroll: R&D".into(),
                start_ts: 0,
            }),
            recent: vec![crate::timer::Recent {
                id: 9,
                label: "Reading".into(),
            }],
        };
        let menu = menu_model(&MenuInput {
            state: "Endroll: recording",
            shown: None,
            views: &[],
            presets: &[],
            paused: false,
            screenshots: false,
            videos: &[],
            timer: Some(&timer),
            now_ts: 2_520_000,
        });
        assert!(menu.contains(&Item::Info("Tracking: Endroll: R&&D\t0:42".into())));
        assert!(menu.contains(&Item::action("Stop timer", MenuAction::TimerToggle)));
        assert!(menu.iter().any(|i| matches!(i, Item::Submenu { label, enabled: true, items }
            if label == "Continue" && items == &vec![Item::action("Reading", MenuAction::Continue(0))])));

        let idle = TimerInfo::default();
        let menu = menu_model(&MenuInput {
            state: "Endroll: recording",
            shown: None,
            views: &[],
            presets: &[],
            paused: false,
            screenshots: false,
            videos: &[],
            timer: Some(&idle),
            now_ts: 0,
        });
        assert!(menu.contains(&Item::action("Start timer", MenuAction::TimerToggle)));
        for action in [MenuAction::TimerToggle, MenuAction::Continue(3)] {
            assert_eq!(MenuAction::from_id(action.id()), Some(action));
        }
    }

    #[test]
    fn tray_menu_offers_what_fits_the_state_of_the_shown_countdown() {
        let idle = shown("Focus", CountdownPhase::Idle, 1_500_000);
        let m = labels(&model(Some(&idle), &[view(1, "Focus", true)], false));
        assert_eq!(
            m,
            vec![
                "info:Status: recording  |  Focus: ready (25:00)",
                "-",
                "Start",
                "-",
                "Quick start >",
                "-",
                "Open viewer",
                "Pause recording",
                "Take screenshots",
                "Capture full screen now",
                "-",
                "Exit"
            ]
        );

        let running = shown("Focus", CountdownPhase::Running, 1_000_000);
        let m = labels(&model(Some(&running), &[], true));
        assert_eq!(&m[2..6], ["Pause", "Reset", "Stop", "Add time >"]);
        assert!(m.contains(&"Resume recording".to_string()));

        let paused = shown("Focus", CountdownPhase::Paused, 1_000_000);
        assert_eq!(labels(&model(Some(&paused), &[], false))[2], "Resume");

        let finished = shown("Focus", CountdownPhase::Finished, 0);
        let m = labels(&model(Some(&finished), &[], false));
        assert_eq!(&m[2..5], ["Restart", "Dismiss", "Add time >"]);
        assert!(!m.contains(&"Reset".to_string()) && !m.contains(&"Stop".to_string()));

        let none = labels(&model(None, &[], false));
        assert_eq!(none[0], "info:Status: recording  |  No countdowns");
        assert_eq!(none[2], "Quick start >");
    }

    #[test]
    fn tray_menu_submenus_hold_the_presets_the_times_and_the_choice() {
        let running = shown("Focus", CountdownPhase::Running, 1_000_000);
        let views = [view(1, "Focus", false), view(2, "Tea & milk", true)];
        let items = model(Some(&running), &views, false);
        let sub = |name: &str| {
            items
                .iter()
                .find_map(|i| match i {
                    Item::Submenu { label, items, .. } if label == name => Some(items.clone()),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("no submenu {name}"))
        };
        assert_eq!(
            labels(&sub("Add time")),
            ["+1 minute", "+5 minutes", "+10 minutes"]
        );
        assert_eq!(
            labels(&sub("Quick start")),
            ["Focus (25:00)", "R&&D (1:30)"]
        );
        assert_eq!(
            labels(&sub("Show in tray")),
            ["Focus\t1:00", "x Tea && milk\t1:00"]
        );
        // One countdown: nothing to choose.
        let one = model(Some(&running), &views[..1], false);
        assert!(!labels(&one).contains(&"Show in tray >".to_string()));
        // No presets: the submenu is there but grayed.
        let none = menu_model(&MenuInput {
            state: "Endroll: recording",
            shown: None,
            views: &[],
            presets: &[],
            paused: false,
            screenshots: false,
            videos: &[],
            timer: None,
            now_ts: 0,
        });
        assert!(none.iter().any(
            |i| matches!(i, Item::Submenu { label, enabled: false, .. } if label == "Quick start")
        ));
    }

    #[test]
    fn tray_menu_text_has_no_long_dash() {
        let finished = shown("Focus", CountdownPhase::Finished, 0);
        let items = model(
            Some(&finished),
            &[view(1, "a", true), view(2, "b", false)],
            true,
        );
        for line in labels(&items) {
            assert!(!line.contains('\u{2014}'), "{line}");
        }
    }

    #[test]
    fn tray_notice_texts_name_the_countdown_and_its_duration() {
        let a = |name: &str, ms, closed| Announcement {
            id: 1,
            name: name.into(),
            duration_ms: ms,
            while_closed: closed,
        };
        assert_eq!(
            announcement_text(&[a("Focus", 1_500_000, false)]),
            ("Timer finished".into(), "Focus (25:00) is done.".into())
        );
        assert_eq!(
            announcement_text(&[a("Tea", 180_000, true)]).1,
            "Tea (3:00) finished while Endroll was not running."
        );
        let many = announcement_text(&[a("A", 60_000, false), a("B", 120_000, false)]).1;
        assert_eq!(many, "2 timers are done: A (1:00), B (2:00).");
        let long = announcement_text(&vec![a(&"n".repeat(40), 60_000, false); 20]).1;
        assert!(long.encode_utf16().count() <= 255);
    }

    #[test]
    fn tray_away_notice_says_how_long_in_plain_words() {
        let away = |ms: i64| Away {
            entry_id: 1,
            from_ts: 1_000,
            to_ts: 1_000 + ms,
        };
        let text = |ms: i64| away_text(&away(ms)).1;
        assert_eq!(
            text(7 * 60_000),
            "You were away for 7 min while the timer ran. Open Endroll to keep or discard that time."
        );
        assert!(text(60 * 60_000).contains("away for 1 h while"));
        assert!(text(65 * 60_000).contains("away for 1 h 05 min while"));
        assert!(text(1_000).contains("away for 1 min while"));
        assert!(!text(5 * 60_000).contains('\u{2014}'));
    }

    #[test]
    fn tray_shortcuts_come_from_a_fixed_list_and_off_registers_nothing() {
        assert_eq!(hotkey_keys(Hotkey::Off), None);
        for hotkey in [
            Hotkey::CtrlAltSpace,
            Hotkey::CtrlAltT,
            Hotkey::CtrlShiftF9,
            Hotkey::CtrlAltS,
            Hotkey::CtrlShiftF10,
        ] {
            let (modifiers, key) = hotkey_keys(hotkey).unwrap();
            assert_ne!(modifiers, 0, "{hotkey:?} needs a modifier");
            assert_eq!(modifiers & MOD_NOREPEAT, 0, "added at registration");
            assert_ne!(key, 0);
        }
        let mut settings = Settings::default();
        assert_eq!(
            wanted_hotkeys(&settings),
            vec![(HOTKEY_COUNTDOWN, Hotkey::Off), (HOTKEY_TIMER, Hotkey::Off)]
        );
        settings.countdown.hotkey = Hotkey::CtrlAltT;
        settings.timer_hotkey = Hotkey::CtrlAltS;
        assert_eq!(
            wanted_hotkeys(&settings),
            vec![
                (HOTKEY_COUNTDOWN, Hotkey::CtrlAltT),
                (HOTKEY_TIMER, Hotkey::CtrlAltS)
            ]
        );
    }

    #[test]
    fn tray_menu_ticks_take_screenshots_only_while_they_are_on() {
        for screenshots in [false, true] {
            let menu = menu_model(&MenuInput {
                state: "Endroll: recording",
                shown: None,
                views: &[],
                presets: &[],
                paused: false,
                screenshots,
                videos: &[],
                timer: None,
                now_ts: 0,
            });
            assert!(menu.contains(&Item::Action {
                label: "Take screenshots".into(),
                action: MenuAction::ToggleScreenshots,
                checked: screenshots,
            }));
        }
        let action = MenuAction::ToggleScreenshots;
        assert_eq!(MenuAction::from_id(action.id()), Some(action));
    }

    #[test]
    fn tray_menu_offers_to_stop_a_video_first() {
        let video = |name: &str| Recording {
            hwnd: 1,
            app: "a.exe".into(),
            app_name: name.into(),
            started_ts: 0,
            stopping: false,
        };
        let first = |videos: &[Recording]| {
            labels(&menu_model(&MenuInput {
                state: "Endroll: recording",
                shown: None,
                views: &[],
                presets: &[],
                paused: false,
                screenshots: false,
                videos,
                timer: None,
                now_ts: 0,
            }))
            .remove(2)
        };
        assert_eq!(first(&[video("R&D")]), "Stop recording R&&D");
        assert_eq!(first(&[video("A"), video("B")]), "Stop recording 2 windows");
        assert_eq!(first(&[]), "Quick start >");
        let action = MenuAction::StopVideos;
        assert_eq!(MenuAction::from_id(action.id()), Some(action));
    }
}
