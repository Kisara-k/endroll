//! Every kind of prompt, in light and dark, as pictures.
//!
//!     cargo run -p end-recorder --example prompt_show -- <directory> [--windows]
//!
//! Each prompt is drawn without a window at the DPI of every monitor (and at 96 and 192). With
//! `--windows` it is also shown as the real window on a monitor that is not the primary one and
//! copied from the screen; with only one monitor no window is opened. Ends by itself within a
//! minute.

use std::path::Path;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use end_recorder::prompt::{Ask, Button, Kind, Look, Placement, PromptModel, Prompts, Row, render};
use windows_sys::Win32::Foundation::{LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleBitmap,
    CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors, GetDC,
    GetDIBits, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, ReleaseDC, SRCCOPY, SelectObject,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MONITORINFOF_PRIMARY, MSG, PM_REMOVE, PeekMessageW,
};

fn button(id: u32, text: &str, look: Look) -> Button {
    Button {
        id,
        text: text.into(),
        look,
        after_ms: 0,
    }
}

fn rows(texts: &[&str], done: usize) -> Vec<Row> {
    texts
        .iter()
        .enumerate()
        .map(|(i, text)| Row {
            id: i as i64,
            text: (*text).into(),
            ticked: i < done,
        })
        .collect()
}

fn prompts() -> Vec<(&'static str, PromptModel)> {
    let prompt = |id, kind, title: &str, lines: &[&str], rows, buttons| PromptModel {
        id,
        kind,
        title: title.into(),
        lines: lines.iter().map(|l| (*l).to_string()).collect(),
        rows,
        buttons,
    };
    let goals = [
        "Draft the introduction",
        "Check the figures in section two",
        "Send the draft to Anna",
    ];
    let many: Vec<String> = (1..=20)
        .map(|i| format!("Review chapter {i} and note what is missing"))
        .collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let mut allow = button(2, "Allow for 5 minutes", Look::Plain);
    allow.after_ms = 5_000;
    vec![
        (
            "session_end",
            prompt(
                1,
                Kind::Session,
                "Session complete",
                &["50 minutes on Thesis. 1 of 3 goals done."],
                rows(&goals, 1),
                vec![
                    button(1, "Continue", Look::Main),
                    button(2, "Take a break", Look::Plain),
                ],
            ),
        ),
        (
            "missed",
            prompt(
                2,
                Kind::Session,
                "Planned session missed",
                &["Morning writing was planned for 09:00. Start it now?"],
                Vec::new(),
                vec![button(1, "Start now", Look::Main)],
            ),
        ),
        (
            "block",
            prompt(
                3,
                Kind::Block,
                "Discord is kept away",
                &["You are working on: the introduction of the thesis."],
                Vec::new(),
                vec![
                    button(1, "Back to work", Look::Main),
                    allow,
                    button(3, "Allow for this session", Look::Quiet),
                ],
            ),
        ),
        (
            "break",
            prompt(
                4,
                Kind::Break,
                "Time for a break",
                &["You have worked for 50 minutes."],
                rows(&goals, 1),
                vec![
                    button(1, "Okay", Look::Main),
                    button(2, "10 more minutes", Look::Plain),
                    button(3, "Skip this break", Look::Quiet),
                ],
            ),
        ),
        (
            "checkin",
            prompt(
                5,
                Kind::Checkin,
                "Still on track?",
                &["Intention: finish the introduction."],
                rows(&goals, 0),
                vec![
                    button(1, "On track", Look::Main),
                    button(2, "Sidetracked", Look::Plain),
                    button(3, "Not now", Look::Quiet),
                ],
            ),
        ),
        (
            "long",
            prompt(
                6,
                Kind::Session,
                "A very long planned session name that does not fit on one line at all",
                &[
                    "The intention is written out in full here, with everything the user wanted to get \
                     done today, so that it has to wrap over several lines of the window.",
                    "Anunbrokenwordthatismuchlongerthanthewindowiswideandthereforehastobebrokensomewhere.",
                ],
                rows(
                    &[
                        "A goal that is so long that it takes two lines and is then cut off with an \
                         ellipsis, because nobody writes a whole paragraph as a goal and reads it",
                        "Short one",
                    ],
                    1,
                ),
                vec![
                    button(1, "Keep the time I was away", Look::Main),
                    button(2, "Discard the time I was away", Look::Plain),
                    button(3, "Decide later in Endroll", Look::Quiet),
                ],
            ),
        ),
        (
            "twenty_goals",
            prompt(
                7,
                Kind::Checkin,
                "Still on track?",
                &["Twenty goals."],
                rows(&many, 2),
                vec![button(1, "On track", Look::Main)],
            ),
        ),
    ]
}

struct Monitor {
    work: RECT,
    primary: bool,
    dpi: u32,
}

fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> i32 {
        // SAFETY: `list` is the vector below; the structures have the stated size.
        unsafe {
            let list = &mut *(list as *mut Vec<Monitor>);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = size_of::<MONITORINFO>() as u32;
            GetMonitorInfoW(m, &mut info);
            let (mut dpi, mut unused) = (96, 96);
            GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused);
            list.push(Monitor {
                work: info.rcWork,
                primary: info.dwFlags & MONITORINFOF_PRIMARY != 0,
                dpi,
            });
        }
        1
    }
    let mut list: Vec<Monitor> = Vec::new();
    // SAFETY: the callback runs during the call only.
    unsafe {
        EnumDisplayMonitors(null_mut(), null(), Some(each), &raw mut list as LPARAM);
    }
    list
}

/// A PNG without compression, from rows of blue, green, red, unused.
fn save_png(path: &Path, width: u32, height: u32, bgra: &[u8]) -> std::io::Result<()> {
    fn crc(bytes: &[u8]) -> u32 {
        !bytes.iter().fold(!0u32, |mut c, &b| {
            c ^= u32::from(b);
            for _ in 0..8 {
                c = (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg());
            }
            c
        })
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        let sum = crc(&body);
        out.extend(body);
        out.extend(sum.to_be_bytes());
    }
    let mut raw = Vec::new();
    for row in bgra.chunks(width as usize * 4) {
        raw.push(0);
        for p in row.chunks(4) {
            raw.extend([p[2], p[1], p[0]]);
        }
    }
    let mut zlib = vec![0x78, 0x01];
    let blocks = raw.chunks(0xFFFF);
    let last = blocks.len() - 1;
    for (i, block) in blocks.enumerate() {
        zlib.push(u8::from(i == last));
        let len = block.len() as u16;
        zlib.extend(len.to_le_bytes());
        zlib.extend((!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), &x| {
        let a = (a + u32::from(x)) % 65521;
        (a, (b + a) % 65521)
    });
    zlib.extend((b << 16 | a).to_be_bytes());
    let mut header = Vec::new();
    header.extend(width.to_be_bytes());
    header.extend(height.to_be_bytes());
    header.extend([8, 2, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &zlib);
    chunk(&mut out, b"IEND", &[]);
    std::fs::write(path, out)
}

/// What the screen shows in `r`.
fn grab((x, y, w, h): (i32, i32, i32, i32)) -> Vec<u8> {
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    // SAFETY: the bitmap has the size the buffer is made for.
    unsafe {
        let screen = GetDC(null_mut());
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let before = SelectObject(dc, bitmap);
        BitBlt(dc, 0, 0, w, h, screen, x, y, SRCCOPY | CAPTUREBLT);
        SelectObject(dc, before);
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        GetDIBits(
            dc,
            bitmap,
            0,
            h as u32,
            pixels.as_mut_ptr().cast(),
            &mut info,
            DIB_RGB_COLORS,
        );
        DeleteObject(bitmap);
        DeleteDC(dc);
        ReleaseDC(null_mut(), screen);
    }
    pixels
}

fn pump(time: Duration) {
    let until = Instant::now() + time;
    while Instant::now() < until {
        // SAFETY: the message loop of this thread.
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn main() {
    end_recorder::win::set_dpi_aware();
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(55));
        std::process::exit(2);
    });
    let mut args = std::env::args().skip(1);
    let dir = std::path::PathBuf::from(args.next().expect("give a directory for the pictures"));
    let windows = args.any(|a| a == "--windows");
    std::fs::create_dir_all(&dir).expect("the directory");
    let monitors = monitors();
    let mut dpis: Vec<u32> = monitors.iter().map(|m| m.dpi).chain([96, 192]).collect();
    dpis.sort_unstable();
    dpis.dedup();

    for (name, model) in prompts() {
        for dark in [true, false] {
            let theme = if dark { "dark" } else { "light" };
            for &dpi in &dpis {
                // The room a 1280 x 720 screen has, at this DPI's scale of 720.
                let max_height = 680 * dpi as i32 / 96;
                let image = render(&model, dpi, dark, max_height).expect("a bitmap");
                let path = dir.join(format!("{name}_{theme}_{dpi}.png"));
                save_png(&path, image.width, image.height, &image.bgra).expect("the picture");
            }
        }
    }
    println!("drawn at {dpis:?} DPI into {}", dir.display());

    if !windows {
        return;
    }
    let Some(monitor) = monitors.iter().find(|m| !m.primary) else {
        println!("only one monitor: no window is opened");
        return;
    };
    let point = (monitor.work.left + 10, monitor.work.top + 10);
    for (name, model) in prompts() {
        for dark in [true, false] {
            let theme = if dark { "dark" } else { "light" };
            let mut shown = Prompts::new(null_mut(), Box::new(|_| {}));
            shown.place(Placement {
                monitor: Some(point),
                dark: Some(dark),
                hidden: false,
            });
            shown.handle(Ask::Show(model.clone()));
            // A break or check-in waits for a window change.
            shown.handle(Ask::Quiet);
            pump(Duration::from_millis(900));
            let Some(rect) = shown.window_rect() else {
                println!("{name}: not shown (busy)");
                continue;
            };
            let path = dir.join(format!("{name}_{theme}_screen.png"));
            save_png(&path, rect.2 as u32, rect.3 as u32, &grab(rect)).expect("the picture");
        }
    }
    println!("shown on the second monitor at {} DPI", monitor.dpi);
}
