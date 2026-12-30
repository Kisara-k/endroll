//! `endroll-video`: records one window as an MP4 until its standard input closes or the window does.
//!
//!   endroll-video record --hwnd N --out FILE.mp4 [--fps 30|60] [--high] [--cursor] [--sound PID]
//!                         [--only NAME]
//!   endroll-video finish FILE.partial.mp4      (a recording that was cut off)
//!
//! It writes lines of JSON (`end_core::recording::HelperLine`). A process of its own, because the
//! encoder takes a few hundred megabytes and runs inside graphics drivers: Endroll's recorder keeps
//! neither the memory nor the risk.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod capture;
mod encoder;
mod gpu;
mod pace;
mod size;
mod sound;

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use end_core::recording::{HelperLine, VideoQuality, final_path, partial_path};
use windows::Win32::Foundation::HWND;
use windows::Win32::Media::MediaFoundation::{MF_VERSION, MFSTARTUP_LITE, MFStartup};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::IsWindow;

use capture::Capture;
use encoder::{Encoder, Plan};
use gpu::{Converter, Gpu};
use pace::{Pace, SECOND};

/// Windows sends the first picture at once, also of a window that never changes.
const FIRST_PICTURE: Duration = Duration::from_secs(3);

struct Job {
    hwnd: isize,
    out: PathBuf,
    fps: u32,
    quality: VideoQuality,
    cursor: bool,
    sound: Option<u32>,
    /// Only the graphics chip whose name contains this, or "processor"; for the checks.
    only: Option<String>,
}

fn job(args: &[String]) -> Option<Job> {
    let value = |name: &str| {
        let at = args.iter().position(|a| a == name)?;
        args.get(at + 1)
    };
    let has = |name: &str| args.iter().any(|a| a == name);
    Some(Job {
        hwnd: value("--hwnd")?.parse().ok()?,
        out: value("--out")?.into(),
        fps: match value("--fps").map(String::as_str) {
            None | Some("30") => 30,
            Some("60") => 60,
            _ => return None,
        },
        quality: if has("--high") {
            VideoQuality::High
        } else {
            VideoQuality::Standard
        },
        cursor: has("--cursor"),
        sound: match value("--sound") {
            Some(pid) => Some(pid.parse().ok()?),
            None => None,
        },
        only: value("--only").cloned(),
    })
}

fn say(line: &HelperLine) {
    let mut out = std::io::stdout();
    let _ = writeln!(out, "{}", serde_json::to_string(line).unwrap_or_default());
    let _ = out.flush();
}

/// Now, on the clock of the frames and the sound.
fn now() -> i64 {
    let (mut count, mut per_second) = (0, 0);
    // SAFETY: valid out-pointers; both cannot fail on supported systems.
    unsafe {
        let _ = QueryPerformanceCounter(&mut count);
        let _ = QueryPerformanceFrequency(&mut per_second);
    }
    (i128::from(count) * i128::from(SECOND) / i128::from(per_second.max(1))) as i64
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // SAFETY: once, before anything else is done.
    let ready = unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_LITE)
    };
    let result = match (ready, args.first().map(String::as_str)) {
        // Windows N comes without it.
        (Err(e), _) => Err(format!("Windows' media features are missing: {e}")),
        (_, Some("record")) => job(&args)
            .ok_or_else(|| "wrong arguments".to_string())
            .and_then(|job| record(&job)),
        (_, Some("finish")) if args.len() == 2 => recover(Path::new(&args[1])),
        _ => Err("wrong arguments".into()),
    };
    match result {
        Ok(line) => say(&line),
        Err(message) => {
            say(&HelperLine::Failed { message });
            std::process::exit(1);
        }
    }
}

/// Make the ordinary file of a finished or cut off recording, and remove the other one.
fn complete(partial: &Path, out: &Path) -> Result<f64, String> {
    // Under another name until it is whole.
    let new = out.with_extension("new");
    match encoder::finish_file(partial, &new) {
        Ok(seconds) => {
            std::fs::rename(&new, out).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_file(partial);
            Ok(seconds)
        }
        Err(e) => {
            let _ = std::fs::remove_file(&new);
            Err(e.to_string())
        }
    }
}

fn recover(partial: &Path) -> Result<HelperLine, String> {
    let out = final_path(partial).ok_or("not an unfinished recording")?;
    let seconds = complete(partial, &out)?;
    Ok(HelperLine::Finished {
        seconds,
        frames: 0,
        left_out: 0,
        window_closed: false,
    })
}

struct Running {
    gpu: Gpu,
    capture: Capture,
    encoder: Encoder,
    first: i64,
    size: (u32, u32),
    name: String,
}

/// The first graphics chip that can do it all, else the processor.
fn start(job: &Job, partial: &Path, sound: bool) -> Result<Running, String> {
    let adapters = gpu::all();
    let ways = adapters
        .iter()
        .map(|a| (a, true))
        .chain(adapters.first().map(|a| (a, false)));
    let mut problem = "there is no graphics chip".to_string();
    for (adapter, hardware) in ways {
        let attempt = || -> Result<Running, String> {
            let text = |e: windows::core::Error| e.message();
            let gpu = Gpu::open(adapter).map_err(text)?;
            let name = if hardware {
                gpu.name.clone()
            } else {
                "processor".into()
            };
            if job.only.as_ref().is_some_and(|only| !name.contains(only)) {
                return Err(problem.clone());
            }
            let capture = Capture::start(&gpu, job.hwnd, job.fps, job.cursor).map_err(text)?;
            let (window, first) = capture
                .first(FIRST_PICTURE)
                .ok_or("the window gives no picture")?;
            let size = size::of_video(window.0, window.1);
            let encoder = Encoder::new(
                &gpu,
                partial,
                &Plan {
                    size,
                    fps: job.fps,
                    quality: job.quality,
                    sound,
                    hardware,
                },
            )?;
            Ok(Running {
                gpu,
                capture,
                encoder,
                first,
                size,
                name,
            })
        };
        match attempt() {
            Ok(running) => return Ok(running),
            Err(e) => problem = e,
        }
    }
    Err(problem)
}

fn record(job: &Job) -> Result<HelperLine, String> {
    let partial = partial_path(&job.out);
    if let Some(dir) = job.out.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("{} could not be made: {e}", dir.display()))?;
    }
    // The end of the input is the request to stop: it also comes when the recorder dies.
    let stop = Arc::new(AtomicBool::new(false));
    std::thread::spawn({
        let stop = stop.clone();
        move || {
            let _ = std::io::stdin().read(&mut [0u8; 1]);
            stop.store(true, Ordering::Relaxed);
        }
    });

    let mut note = None;
    let mut listener = job.sound.and_then(|pid| {
        sound::Listener::start(pid)
            .map_err(|e| note = Some(format!("Recorded without sound: {e}")))
            .ok()
    });
    let Running {
        gpu,
        capture,
        mut encoder,
        first,
        size,
        name,
    } = start(job, &partial, listener.is_some())?;
    // SAFETY: plain call; the computer does not go to sleep by itself in the middle.
    unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
    say(&HelperLine::Started {
        width: size.0,
        height: size.1,
        encoder: name,
        sound: listener.is_some(),
        note,
    });

    let mut converter = Converter::new(&gpu, size, job.fps).map_err(|e| e.message())?;
    let mut track = sound::Track::default();
    // Setting up took a moment: the video starts now, not with frames that repeat the first picture.
    let mut pace = Pace::new(job.fps, now().max(first));
    let mut made = 0;
    let mut closed = false;
    let mut step = |encoder: &mut Encoder, pace: &mut Pace, converter: &mut Converter| {
        for at in pace.due(now()) {
            let latest = capture.latest();
            if latest.made != made {
                converter.forget();
                made = latest.made;
            }
            let texture = latest.texture.as_ref().expect("there was a first picture");
            encoder.frame(at, |target, slice| {
                converter.convert(texture, latest.size, target, slice)
            })?;
        }
        Ok::<_, windows::core::Error>(())
    };
    let mut failed = None;
    while !stop.load(Ordering::Relaxed) {
        // SAFETY: plain query; Windows does not report every window that goes.
        closed = capture.closed() || !unsafe { IsWindow(Some(HWND(job.hwnd as _))) }.as_bool();
        if closed {
            break;
        }
        let done = step(&mut encoder, &mut pace, &mut converter).and_then(|()| {
            let Some(listener) = &listener else {
                return Ok(());
            };
            for (time, samples) in listener.pieces.try_iter() {
                for block in track.add(sound::samples_in(pace.place(time)), samples) {
                    encoder.sound(&block)?;
                }
            }
            match track.keep_up(sound::samples_in(pace.place(now()))) {
                Some(silence) => encoder.sound(&silence),
                None => Ok(()),
            }
        });
        if let Err(e) = done {
            // A full disk or a lost graphics chip: what is written is still good.
            failed = Some(e.message());
            break;
        }
        std::thread::sleep(Duration::from_nanos(pace.wait(now()) as u64 * 100));
    }

    if let Some(listener) = &mut listener {
        listener.stop();
        let mut rest = || -> windows::core::Result<()> {
            for (time, samples) in listener.pieces.try_iter() {
                for block in track.add(sound::samples_in(pace.place(time)), samples) {
                    encoder.sound(&block)?;
                }
            }
            match track.close(sound::samples_in(pace.length())) {
                Some(silence) => encoder.sound(&silence),
                None => Ok(()),
            }
        };
        if failed.is_none() {
            failed = rest().err().map(|e| e.message());
        }
    }
    let (frames, left_out) = (encoder.written, encoder.left_out);
    if let Err(e) = encoder.finish() {
        failed.get_or_insert(e.message());
    }
    let whole = complete(&partial, &job.out);
    match (failed, whole) {
        (None, Ok(seconds)) => Ok(HelperLine::Finished {
            seconds,
            frames,
            left_out,
            window_closed: closed,
        }),
        (Some(e), Ok(_)) => Err(format!(
            "The recording ended early, what was recorded is saved: {e}"
        )),
        // The file that was written while recording plays too.
        (_, Err(e)) => Err(format!(
            "The recording is only in {}: {e}",
            partial.display()
        )),
    }
}
