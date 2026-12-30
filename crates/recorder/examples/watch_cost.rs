//! What one look at a watched window costs, part by part (M11): time and processor time of this
//! process, and the size of the stored image. Writes and keeps nothing.
//!   cargo run --release -p end-recorder --example watch_cost -- <window handle> [looks]
use std::time::{Duration, Instant};

use end_core::Settings;
use end_recorder::ledger::Signature;
use end_recorder::{encode, window_capture::Grabber, windows};

fn main() {
    // SAFETY: called once, before any window or screen is looked at.
    unsafe {
        use windows_sys::Win32::UI::HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
        };
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let mut args = std::env::args().skip(1);
    let hwnd: isize = args
        .next()
        .and_then(|a| a.parse().ok())
        .expect("a window handle");
    let looks: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(30);
    let settings = Settings::default();
    let mut grabber = Grabber::default();
    let mut parts: [Vec<Duration>; 4] = Default::default();
    let (mut bytes, mut size) = (0, (0, 0));
    for _ in 0..looks {
        let t = Instant::now();
        windows::open_windows();
        parts[0].push(t.elapsed());
        let t = Instant::now();
        let frame = grabber.print(hwnd, &settings).expect("a picture");
        parts[1].push(t.elapsed());
        let t = Instant::now();
        std::hint::black_box(Signature::of(&frame, true).hash());
        parts[2].push(t.elapsed());
        let t = Instant::now();
        let image = encode::encode_webp(
            &frame.bgrx,
            frame.width,
            frame.height,
            settings.quality,
            settings.sharp_text,
        )
        .expect("an image");
        encode::encode_thumbnail(&frame.bgrx, frame.width, frame.height).expect("a thumbnail");
        parts[3].push(t.elapsed());
        bytes = image.len();
        size = (frame.width, frame.height);
    }
    print!("{}x{}", size.0, size.1);
    for (name, times) in ["list", "draw", "compare", "encode"].iter().zip(&mut parts) {
        times.sort();
        print!(
            " | {name} {:.1} ms (90%: {:.1})",
            times[looks / 2].as_secs_f64() * 1e3,
            times[looks * 9 / 10].as_secs_f64() * 1e3
        );
    }
    println!(" | {} KB", bytes / 1024);
}
