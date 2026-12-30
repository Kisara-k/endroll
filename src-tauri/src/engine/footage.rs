//! Windows for screenshots and videos, and screenshots as footage: keep and export.

use std::path::{Path, PathBuf};

use end_core::Size;
use end_core::ipc::{CaptureTarget, Request, Response, WindowInfo};
use end_core::recording;
use serde::{Deserialize, Serialize};

use super::{Data, Engine, Result};
use chrono::{DateTime, Local, TimeZone};

const NOT_RUNNING: &str = "The recorder is not running. Start recording first.";

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    Png,
    /// The stored files as they are.
    Webp,
}

#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct Exported {
    pub files: u64,
    /// Entries whose image could not be read.
    pub missing: u64,
    pub folder: String,
}

/// A finished video of a window.
#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct Video {
    /// File name in the folder of the videos: the time, then the application.
    pub name: String,
    pub bytes: u64,
}

/// The newest first; their names start with the time.
fn videos_in(folder: &Path) -> Vec<Video> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut all: Vec<Video> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let video = name.ends_with(".mp4") && !name.ends_with(recording::PARTIAL);
            video.then_some(())?;
            Some(Video {
                name,
                bytes: e.metadata().ok()?.len(),
            })
        })
        .collect();
    all.sort_by(|a, b| b.name.cmp(&a.name));
    all
}

impl Engine {
    fn ask_for_windows(&self, request: Request) -> Result<Response> {
        match (self.inner.pipe)(request) {
            Ok(Response::Error { message }) if message == "unknown request" => {
                Err("The running recorder is older than this window. Exit it in the tray and start it again.".into())
            }
            Ok(Response::Error { message }) => Err(message),
            Ok(reply) => Ok(reply),
            Err(e) if end_core::ipc::is_not_running(&e) => Err(NOT_RUNNING.into()),
            Err(e) => Err(format!("The recorder did not answer: {e}")),
        }
    }

    pub fn windows(&self) -> Result<Vec<WindowInfo>> {
        match self.ask_for_windows(Request::Windows)? {
            Response::Windows { windows } => Ok(windows),
            _ => Err("The recorder gave an unexpected answer.".into()),
        }
    }

    fn sized(&self, request: Request) -> Result<Size> {
        match self.ask_for_windows(request)? {
            Response::Sized { width, height } => Ok(Size { width, height }),
            _ => Err("The recorder gave an unexpected answer.".into()),
        }
    }

    pub fn size_window(&self, hwnd: i64, size: Size) -> Result<Size> {
        self.sized(Request::SizeWindow {
            hwnd,
            width: size.width,
            height: size.height,
        })
    }

    pub fn restore_window(&self, hwnd: i64) -> Result<Size> {
        self.sized(Request::RestoreWindow { hwnd })
    }

    pub fn capture_now(&self, target: CaptureTarget) -> Result<()> {
        self.ask_for_windows(Request::Capture { target })
            .map(|_| ())
    }

    pub fn start_video(&self, hwnd: i64) -> Result<()> {
        self.ask_for_windows(Request::StartVideo { hwnd })
            .map(|_| ())
    }

    pub fn stop_video(&self, hwnd: i64) -> Result<()> {
        self.ask_for_windows(Request::StopVideo { hwnd: Some(hwnd) })
            .map(|_| ())
    }

    pub fn videos(&self) -> Result<Vec<Video>> {
        Ok(videos_in(&recording::folder(
            &self.settings()?.archive_path(),
        )))
    }

    /// Play a video in the user's player, or show it in its folder.
    pub fn open_video(&self, name: &str, folder: bool) -> Result<()> {
        use std::os::windows::process::CommandExt;
        let dir = recording::folder(&self.settings()?.archive_path());
        // Only what the list offers: the page cannot open other files.
        if !videos_in(&dir).iter().any(|v| v.name == name) {
            return Err("That video is not there any more.".into());
        }
        let path = dir.join(name);
        let select = if folder { "/select," } else { "" };
        std::process::Command::new("explorer")
            .raw_arg(format!("{select}\"{}\"", path.display()))
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    pub fn keep_shots(&self, ids: &[i64], kept: bool) -> Result<u64> {
        let n = self.with_archive(|a| a.set_kept(ids, kept))?;
        self.data_changed(&[Data::Screenshots]);
        Ok(n)
    }

    /// Write the screenshots into a new folder inside `folder`, numbered in time order, with a table.
    pub fn export_shots(
        &self,
        ids: &[i64],
        folder: &Path,
        format: ExportFormat,
    ) -> Result<Exported> {
        // The archive is read under its lock, the files outside it.
        let mut shots = self.with_archive(|a| {
            let mut shots = Vec::with_capacity(ids.len());
            for id in ids {
                shots.extend(a.get(*id)?.map(|s| (a.abs(&s.path), s)));
            }
            Ok(shots)
        })?;
        if shots.is_empty() {
            return Err("There is nothing to export.".into());
        }
        shots.sort_by_key(|(_, s)| (s.ts, s.id));
        let target = new_folder(folder)?;
        let failed = |e: std::io::Error| format!("{} could not be written: {e}", target.display());

        let first = shots[0].1.ts;
        let mut table =
            String::from("file,time,seconds,application,title,width,height,shows,window\r\n");
        let (mut files, mut missing) = (0u64, ids.len() as u64 - shots.len() as u64);
        for (path, shot) in &shots {
            let Some(image) = std::fs::read(path).ok().and_then(|bytes| match format {
                ExportFormat::Webp => Some(bytes),
                ExportFormat::Png => to_png(&bytes),
            }) else {
                missing += 1;
                continue;
            };
            let time = local(shot.ts);
            // Only the number differs and it comes last: video editors read that as an image sequence.
            let name = format!(
                "endroll_{:05}.{}",
                files + 1,
                match format {
                    ExportFormat::Png => "png",
                    ExportFormat::Webp => "webp",
                }
            );
            std::fs::write(target.join(&name), image).map_err(failed)?;
            files += 1;
            table.push_str(&format!(
                "{name},{},{:.3},{},{},{},{},{},{}\r\n",
                time.format("%Y-%m-%d %H:%M:%S%.3f"),
                (shot.ts - first) as f64 / 1000.0,
                quoted(if shot.app_name.is_empty() {
                    &shot.app
                } else {
                    &shot.app_name
                }),
                quoted(&shot.title),
                shot.width,
                shot.height,
                shot.source,
                shot.window,
            ));
        }
        // With its mark, so that a spreadsheet reads it as UTF-8.
        std::fs::write(target.join("screenshots.csv"), format!("\u{feff}{table}"))
            .map_err(failed)?;
        Ok(Exported {
            files,
            missing,
            folder: target.to_string_lossy().into_owned(),
        })
    }
}

fn local(ts: i64) -> DateTime<Local> {
    Local
        .timestamp_millis_opt(ts)
        .earliest()
        .unwrap_or_else(Local::now)
}

/// A folder that was not there before, so an export never mixes with another or overwrites one.
fn new_folder(parent: &Path) -> Result<PathBuf> {
    let failed = |e: std::io::Error| format!("{} could not be written: {e}", parent.display());
    std::fs::create_dir_all(parent).map_err(failed)?;
    let name = format!("Endroll {}", Local::now().format("%Y-%m-%d %H-%M-%S"));
    for n in 1.. {
        let path = parent.join(if n == 1 {
            name.clone()
        } else {
            format!("{name} ({n})")
        });
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(failed(e)),
        }
    }
    unreachable!("some number is free")
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
}

/// `None` for a damaged file.
fn to_png(webp: &[u8]) -> Option<Vec<u8>> {
    let (mut width, mut height) = (0, 0);
    // SAFETY: the decoder reads `webp` within its length; its buffer holds width x height x 3 bytes
    // and is copied before it is freed.
    let rgb = unsafe {
        let data = libwebp_sys::WebPDecodeRGB(webp.as_ptr(), webp.len(), &mut width, &mut height);
        if data.is_null() {
            return None;
        }
        let copy = std::slice::from_raw_parts(data, width as usize * height as usize * 3).to_vec();
        libwebp_sys::WebPFree(data.cast());
        copy
    };
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&rgb).ok()?;
    writer.finish().ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use end_core::storage::{NewShot, Source, image_rel_path, write_atomic};

    use super::*;
    use crate::engine::testutil::engine;

    const T0: i64 = 1_781_524_800_000;

    /// A 3 x 2 picture of one color.
    fn webp() -> Vec<u8> {
        let rgb = [200u8, 30, 40].repeat(6);
        let mut out = std::ptr::null_mut();
        // SAFETY: the pixels match the size and stride; the result is copied, then freed.
        unsafe {
            let n = libwebp_sys::WebPEncodeRGB(rgb.as_ptr(), 3, 2, 9, 90.0, &mut out);
            let copy = std::slice::from_raw_parts(out, n).to_vec();
            libwebp_sys::WebPFree(out.cast());
            copy
        }
    }

    fn add(engine: &Engine, ts: i64, title: &str, image: &[u8]) -> i64 {
        engine
            .with_archive(|a| {
                let path = image_rel_path(ts);
                write_atomic(&a.abs(&path), image).unwrap();
                a.insert(&NewShot {
                    ts,
                    trigger: "watch",
                    app: "a.exe",
                    app_name: "A",
                    title,
                    path: &path,
                    width: 3,
                    height: 2,
                    bytes: image.len() as u64,
                    thumb: b"t",
                    source: Source::Window,
                    window: 7,
                })
            })
            .unwrap()
    }

    #[test]
    fn videos_are_listed_newest_first_without_unfinished_ones() {
        let dir = tempfile::tempdir().unwrap();
        assert!(videos_in(&dir.path().join("none")).is_empty());
        for name in [
            "2026-12-29 10-00-00 A.mp4",
            "2026-12-30 09-00-00 B.mp4",
            "2026-12-30 10-00-00 C.partial.mp4",
            "notes.txt",
        ] {
            std::fs::write(dir.path().join(name), b"123").unwrap();
        }
        let all = videos_in(dir.path());
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].name, "2026-12-30 09-00-00 B.mp4");
        assert_eq!(all[0].bytes, 3);
        let t = engine();
        assert!(t.engine.open_video("..\\settings.json", false).is_err());
    }

    #[test]
    fn export_writes_numbered_images_in_time_order_and_a_table() {
        let t = engine();
        let later = add(&t.engine, T0 + 2_500, "say \"hi\", twice", &webp());
        let first = add(&t.engine, T0, "first", &webp());
        let broken = add(&t.engine, T0 + 1_000, "broken", b"no image");
        let out = t.dir.path().join("out");
        let ids = [later, broken, first, 999];
        let done = t
            .engine
            .export_shots(&ids, &out, ExportFormat::Png)
            .unwrap();
        assert_eq!((done.files, done.missing), (2, 2));

        let folder = Path::new(&done.folder);
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names.len(), 3);
        assert_eq!(names[..2], ["endroll_00001.png", "endroll_00002.png"]);
        let decoder = png::Decoder::new(std::io::Cursor::new(
            std::fs::read(folder.join(&names[0])).unwrap(),
        ));
        let info = decoder.read_info().unwrap();
        assert_eq!((info.info().width, info.info().height), (3, 2));

        let table = std::fs::read_to_string(folder.join("screenshots.csv")).unwrap();
        let rows: Vec<&str> = table.lines().collect();
        assert_eq!(rows.len(), 3);
        assert!(
            rows[1].starts_with(&names[0])
                && rows[1].contains(",0.000,\"A\",\"first\",3,2,window,7")
        );
        assert!(rows[2].contains(",2.500,\"A\",\"say \"\"hi\"\", twice\","));

        // Again: another folder, with the stored files as they are.
        let again = t
            .engine
            .export_shots(&[first], &out, ExportFormat::Webp)
            .unwrap();
        assert_ne!(again.folder, done.folder);
        assert!(
            t.engine
                .export_shots(&[999], &out, ExportFormat::Png)
                .is_err()
        );
    }

    #[test]
    fn export_of_kept_screenshots_changes_nothing_in_the_archive() {
        let t = engine();
        let id = add(&t.engine, T0, "x", &webp());
        assert_eq!(t.engine.keep_shots(&[id, 999], true).unwrap(), 1);
        let day = t.engine.list_days().unwrap()[0].day;
        assert!(t.engine.list_shots(day).unwrap()[0].kept);
        assert!(
            t.events
                .take()
                .iter()
                .any(|(name, _)| name == "data-changed")
        );
    }

    #[test]
    fn window_requests_without_a_recorder_say_so() {
        let t = engine();
        assert!(t.engine.windows().unwrap_err().contains("not running"));
        assert!(t.engine.capture_now(CaptureTarget::Monitor).is_err());
    }
}
