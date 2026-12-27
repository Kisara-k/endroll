//! Tries `end_recorder::windows` against programs it starts itself and prints a table. It ends
//! by itself in under a minute and closes what it opened.
//!
//!     cargo build -p end-recorder --examples
//!     cargo run -p end-recorder --example block_trial            # the test windows
//!     cargo run -p end-recorder --example block_trial -- apps    # also Notepad and Calculator
//!
//! Notepad and Calculator are tried only when none is running, so that no window of the user's
//! can be touched. Calculator takes the keyboard for a moment when it starts.

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{Receiver, channel};
use std::thread::sleep;
use std::time::{Duration, Instant};

use end_recorder::win::{set_dpi_aware, wide};
use end_recorder::windows::{self, AppWindow};
use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, TRUE};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows_sys::Win32::System::Threading::{
    CreateProcessW, OpenProcess, PROCESS_INFORMATION, PROCESS_TERMINATE, STARTF_USESHOWWINDOW,
    STARTUPINFOW, TerminateProcess,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, IsIconic, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, SWP_ASYNCWINDOWPOS,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, ShowWindowAsync,
};

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn minimized(hwnd: isize) -> bool {
    // SAFETY: a plain query.
    unsafe { IsIconic(hwnd as HWND) != 0 }
}

fn foreground() -> isize {
    // SAFETY: a plain query.
    unsafe { GetForegroundWindow() as isize }
}

fn pause(ms: u64) {
    sleep(Duration::from_millis(ms));
}

fn row(cells: &[&str]) {
    println!("| {} |", cells.join(" | "));
}

/// Call and say what it answered and how long it took.
fn timed(call: fn(isize) -> bool, hwnd: isize) -> String {
    let at = Instant::now();
    let ok = call(hwnd);
    format!("{ok} {:.1} ms", at.elapsed().as_secs_f64() * 1000.0)
}

fn drain(lines: &Receiver<String>) -> String {
    lines.try_iter().collect::<Vec<_>>().join(", ")
}

fn target(mode: &str, place: usize) {
    let exe = std::env::current_exe()
        .expect("own path")
        .with_file_name("block_target.exe");
    let started = now_ms();
    let mut child = match Command::new(&exe)
        .args([mode, &place.to_string()])
        .stdout(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(e) => return println!("cannot start {}: {e}", exe.display()),
    };
    let out = child.stdout.take().expect("piped");
    let (tx, lines) = channel();
    std::thread::spawn(move || {
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let hwnd: isize = lines
        .recv_timeout(Duration::from_secs(5))
        .ok()
        .and_then(|l| l.strip_prefix("ready ").and_then(|h| h.parse().ok()))
        .unwrap_or(0);
    pause(600);

    let seen = windows::describe(hwnd);
    let identity = seen.as_ref().map_or("not described".into(), |w| {
        let right = w.exe == "block_target.exe"
            && w.pid == child.id()
            && (started - 100..=now_ms()).contains(&w.started_ts)
            && !w.system
            && !w.elevated
            && windows::open_windows().iter().any(|o| o.hwnd == hwnd);
        format!("{} \"{}\"", if right { "ok" } else { "WRONG" }, w.name)
    });
    let close = timed(windows::close, hwnd);
    pause(800);
    let after_close = format!("{:?}", windows::closing(hwnd));
    // A second request while it asks, to see what a disabled window does with it.
    let mut seen_lines = drain(&lines);
    if mode == "asks" {
        windows::close(hwnd);
        pause(500);
        seen_lines = format!("{seen_lines}; second close: {}", drain(&lines));
    }
    let minimize = timed(windows::minimize, hwnd);
    pause(300);
    let at_once = minimized(hwnd);
    pause(900);
    let later = minimized(hwnd);
    let state = format!("{:?}", windows::closing(hwnd));
    let _ = child.kill();
    let _ = child.wait();
    pause(100);
    let gone = format!("{:?}", windows::closing(hwnd));
    row(&[
        mode,
        &identity,
        &close,
        &after_close,
        &minimize,
        &format!("{at_once} / {later}, {state}"),
        &gone,
        &format!("{seen_lines}; {}", drain(&lines)),
    ]);
}

fn running(image: &str) -> bool {
    Command::new("tasklist")
        .args(["/NH", "/FI", &format!("IMAGENAME eq {image}")])
        .output()
        // When in doubt, it is.
        .map_or(true, |o| {
            String::from_utf8_lossy(&o.stdout)
                .to_lowercase()
                .contains(&image.to_lowercase())
        })
}

/// Start it minimized and without the keyboard, as far as the program takes that over.
fn start(command: &str) -> bool {
    let mut line = wide(command);
    // SAFETY: the command line is writable and null-terminated, the structures are sized, and
    // the returned handles are closed.
    unsafe {
        let mut startup: STARTUPINFOW = std::mem::zeroed();
        startup.cb = size_of::<STARTUPINFOW>() as u32;
        startup.dwFlags = STARTF_USESHOWWINDOW;
        startup.wShowWindow = SW_SHOWMINNOACTIVE as u16;
        let mut process: PROCESS_INFORMATION = std::mem::zeroed();
        let ok = CreateProcessW(
            null(),
            line.as_mut_ptr(),
            null(),
            null(),
            0,
            0,
            null(),
            null(),
            &startup,
            &mut process,
        ) != 0;
        if ok {
            CloseHandle(process.hThread);
            CloseHandle(process.hProcess);
        }
        ok
    }
}

unsafe extern "system" fn secondary(monitor: HMONITOR, _: HDC, _: *mut RECT, found: LPARAM) -> i32 {
    // SAFETY: `found` is the value of the running enumeration; `info` is sized.
    unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        // 1: MONITORINFOF_PRIMARY.
        if GetMonitorInfoW(monitor, &mut info) != 0 && info.dwFlags & 1 == 0 {
            *(found as *mut Option<(i32, i32)>) = Some((info.rcWork.left, info.rcWork.top));
        }
    }
    TRUE
}

fn end_process(pid: u32) {
    // SAFETY: a process this trial started; the handle is closed.
    unsafe {
        let process = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if !process.is_null() {
            TerminateProcess(process, 1);
            CloseHandle(process);
        }
    }
}

/// A real application: started here, moved to the secondary monitor, minimized and closed.
fn application(label: &str, image: &str, command: &str, at: (i32, i32)) {
    if running(image) {
        return row(&[label, "skipped: one is running already", "", "", "", ""]);
    }
    if !start(command) {
        return row(&[label, "could not be started", "", "", "", ""]);
    }
    let image_lower = image.to_lowercase();
    let began = Instant::now();
    let found: Option<AppWindow> = loop {
        let window = windows::open_windows()
            .into_iter()
            .find(|w| w.exe == image_lower);
        if window.is_some() || began.elapsed() > Duration::from_secs(8) {
            break window;
        }
        pause(50);
    };
    let Some(w) = found else {
        return row(&[label, "no window seen within 8 s", "", "", "", ""]);
    };
    let to_secondary = || {
        // SAFETY: the window of the program started above; neither call waits for it.
        unsafe {
            ShowWindowAsync(w.hwnd as HWND, SW_SHOWNOACTIVATE);
            SetWindowPos(
                w.hwnd as HWND,
                null_mut(),
                at.0 + 80,
                at.1 + 80,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
            );
        }
    };
    to_secondary();
    pause(1500);
    let identity = format!(
        "{} \"{}\" system={} elevated={}",
        w.exe, w.name, w.system, w.elevated
    );
    let minimize = timed(windows::minimize, w.hwnd);
    pause(1500);
    let minimized_state = match windows::describe(w.hwnd) {
        Some(again) => format!(
            "iconic={} described as {} \"{}\", {:?}",
            minimized(w.hwnd),
            again.exe,
            again.name,
            windows::closing(w.hwnd)
        ),
        None => format!("iconic={} NOT described", minimized(w.hwnd)),
    };
    to_secondary();
    pause(1000);
    let close = timed(windows::close, w.hwnd);
    let asked = Instant::now();
    let mut state = windows::closing(w.hwnd);
    while state == windows::Closing::Open && asked.elapsed() < Duration::from_secs(5) {
        pause(100);
        state = windows::closing(w.hwnd);
    }
    let result = format!("{state:?} after {} ms", asked.elapsed().as_millis());
    pause(500);
    // By process id, and only what was started here: the image was not running before.
    if running(image) && state != windows::Closing::Asking {
        end_process(w.pid);
    }
    row(&[
        label,
        &identity,
        &minimize,
        &minimized_state,
        &close,
        &result,
    ]);
}

fn main() {
    set_dpi_aware();
    let apps = std::env::args().any(|a| a == "apps");
    let mut monitor: Option<(i32, i32)> = None;
    // SAFETY: the value outlives the enumeration.
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(secondary),
            &mut monitor as *mut _ as LPARAM,
        );
    }
    let front = foreground();
    row(&[
        "target",
        "identity",
        "close()",
        "after close",
        "minimize()",
        "minimized after 0.3 s / 1.2 s, closing()",
        "after kill",
        "what the target saw",
    ]);
    row(&["---"; 8]);
    for (place, mode) in ["closes", "refuses", "asks", "hides", "restores", "hangs"]
        .into_iter()
        .enumerate()
    {
        target(mode, place);
    }
    println!("\nforeground window unchanged: {}", foreground() == front);
    if !apps {
        return;
    }
    // Their windows open where Windows puts them, so only with somewhere else to move them to.
    let Some(at) = monitor else {
        return println!("no secondary monitor: applications not tried");
    };
    println!();
    row(&[
        "application",
        "identity",
        "minimize()",
        "while minimized",
        "close()",
        "closing()",
    ]);
    row(&["---"; 6]);
    let empty = std::env::temp_dir().join("endroll-block-trial.txt");
    if std::fs::write(&empty, "").is_ok() {
        let command = format!("notepad.exe \"{}\"", empty.display());
        application("Notepad", "Notepad.exe", &command, at);
    }
    application("Calculator", "CalculatorApp.exe", "calc.exe", at);
}
