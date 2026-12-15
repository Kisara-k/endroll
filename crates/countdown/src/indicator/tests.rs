use super::*;
use crate::settings::indicator::LineCap;
use crate::settings::indicator::{
    BackgroundShape, Content, Direction, IndicatorStyle, ProgressMode, ProgressStyle, TimeFormat,
    WarningKind,
};
use std::path::PathBuf;

fn fonts() -> Fonts {
    let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    let read = |f: &str| std::fs::read(PathBuf::from(&dir).join("Fonts").join(f)).ok();
    Fonts::from_bytes(read("segoeui.ttf"), read("segoeuib.ttf"))
}

fn input(visual: Visual, remaining_ms: i64) -> IndicatorInput {
    IndicatorInput {
        visual,
        remaining_ms,
        total_ms: 600_000,
        blink_on: true,
    }
}

fn running(frac: f32) -> IndicatorInput {
    input(Visual::Running, (600_000.0 * frac) as i64)
}

fn r(style: &IndicatorStyle, i: &IndicatorInput, size: u32) -> Vec<u8> {
    render(style, i, size, &fonts())
}

fn opaque_pixels(img: &[u8]) -> usize {
    img.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count()
}

#[test]
fn output_has_exact_size() {
    for size in [16u32, 20, 24, 32, 48] {
        let img = r(&IndicatorStyle::default(), &running(0.5), size);
        assert_eq!(img.len(), (size * size * 4) as usize);
        assert!(opaque_pixels(&img) > 0);
    }
}

#[test]
fn progress_changes_image() {
    let s = IndicatorStyle {
        content: Content::None,
        ..Default::default()
    };
    let full = r(&s, &running(1.0), 32);
    let half = r(&s, &running(0.5), 32);
    let low = r(&s, &running(0.2), 32);
    assert_ne!(full, half);
    assert_ne!(half, low);
}

#[test]
fn all_styles_and_contents_render_distinct_images() {
    let styles = [
        ProgressStyle::Ring,
        ProgressStyle::Pie,
        ProgressStyle::BarHorizontal,
        ProgressStyle::BarVertical,
        ProgressStyle::Fill,
    ];
    let mut seen = Vec::new();
    for st in styles {
        for size in [16, 32] {
            let s = IndicatorStyle {
                style: st,
                content: Content::None,
                ..Default::default()
            };
            let img = r(&s, &running(0.4), size);
            assert!(opaque_pixels(&img) > 20, "{st:?} {size}");
            if size == 32 {
                assert!(!seen.contains(&img), "{st:?} duplicates another style");
                seen.push(img);
            }
        }
    }
    let contents = [
        Content::None,
        Content::Time,
        Content::Percent,
        Content::Symbol,
        Content::Custom,
    ];
    let mut imgs = Vec::new();
    for c in contents {
        let s = IndicatorStyle {
            content: c,
            custom_text: "Go".into(),
            ..Default::default()
        };
        let img = r(&s, &running(0.4), 32);
        assert!(
            !imgs.contains(&img),
            "{c:?} duplicates another content mode"
        );
        imgs.push(img);
    }
}

#[test]
fn text_is_drawn_on_a_24px_icon() {
    if fonts().bold.is_none() {
        return;
    }
    let with_text = r(&IndicatorStyle::default(), &running(0.5), 24);
    let without = r(
        &IndicatorStyle {
            content: Content::None,
            ..Default::default()
        },
        &running(0.5),
        24,
    );
    let diff = with_text
        .iter()
        .zip(&without)
        .filter(|(a, b)| a != b)
        .count();
    assert!(diff > 30, "text should change many bytes, changed {diff}");
}

fn differs(a: &IndicatorStyle, b: &IndicatorStyle, i: &IndicatorInput) {
    assert_ne!(r(a, i, 32), r(b, i, 32), "{b:?}");
}

#[test]
fn every_option_changes_the_image() {
    let base = IndicatorStyle {
        content: Content::Time,
        ..Default::default()
    };
    let i = running(0.6);
    let m = |f: &dyn Fn(&mut IndicatorStyle)| {
        let mut s = base.clone();
        f(&mut s);
        s
    };
    differs(&base, &m(&|s| s.progress_color = [255, 0, 0, 255]), &i);
    differs(&base, &m(&|s| s.track_color = [0, 255, 0, 255]), &i);
    differs(&base, &m(&|s| s.background_color = [0, 0, 255, 255]), &i);
    differs(&base, &m(&|s| s.text_color = [255, 0, 255, 255]), &i);
    differs(&base, &m(&|s| s.thickness = 0.3), &i);
    differs(&base, &m(&|s| s.padding = 4.0), &i);
    differs(&base, &m(&|s| s.line_cap = LineCap::Round), &i);
    differs(&base, &m(&|s| s.start_angle = 90.0), &i);
    differs(
        &base,
        &m(&|s| s.direction = Direction::CounterClockwise),
        &i,
    );
    differs(&base, &m(&|s| s.progress_mode = ProgressMode::Elapsed), &i);
    differs(
        &base,
        &m(&|s| s.background_shape = BackgroundShape::RoundedSquare),
        &i,
    );
    differs(
        &base,
        &m(&|s| s.background_shape = BackgroundShape::None),
        &i,
    );
    if fonts().bold.is_some() {
        differs(&base, &m(&|s| s.text_auto_size = false), &i);
        differs(&base, &m(&|s| s.text_bold = false), &i);
        differs(&base, &m(&|s| s.time_format = TimeFormat::Clock), &i);
    }
    let rr = m(&|s| s.background_shape = BackgroundShape::RoundedSquare);
    differs(
        &rr,
        &m(&|s| {
            s.background_shape = BackgroundShape::RoundedSquare;
            s.corner_radius = 0.5
        }),
        &i,
    );
}

#[test]
fn state_colors_and_warning() {
    let s = IndicatorStyle {
        content: Content::None,
        ..Default::default()
    };
    let run = r(&s, &running(0.5), 32);
    let paused = r(&s, &input(Visual::Paused, 300_000), 32);
    let fin = r(&s, &input(Visual::Finished, 0), 32);
    let warn = r(&s, &running(0.05), 32);
    assert_ne!(run, paused);
    assert_ne!(run, fin);
    assert_eq!(progress_color(&s, &running(0.05)), s.warning_color);
    assert_eq!(progress_color(&s, &running(0.5)), s.progress_color);
    assert_eq!(
        progress_color(&s, &input(Visual::Paused, 1)),
        s.paused_color
    );
    assert_ne!(
        warn,
        r(
            &IndicatorStyle {
                warning_enabled: false,
                ..s.clone()
            },
            &running(0.05),
            32
        )
    );
    let minutes = IndicatorStyle {
        warning_kind: WarningKind::Minutes,
        warning_value: 2.0,
        ..s.clone()
    };
    assert_eq!(
        progress_color(&minutes, &input(Visual::Running, 90_000)),
        s.warning_color
    );
    assert_eq!(
        progress_color(&minutes, &input(Visual::Running, 150_000)),
        s.progress_color
    );
}

#[test]
fn finished_blinks() {
    let s = IndicatorStyle {
        content: Content::None,
        blink_finished: true,
        ..Default::default()
    };
    let on = r(
        &s,
        &IndicatorInput {
            blink_on: true,
            ..input(Visual::Finished, 0)
        },
        32,
    );
    let off = r(
        &s,
        &IndicatorInput {
            blink_on: false,
            ..input(Visual::Finished, 0)
        },
        32,
    );
    assert_ne!(on, off);
    let steady = IndicatorStyle {
        blink_finished: false,
        ..s
    };
    assert_eq!(
        r(
            &steady,
            &IndicatorInput {
                blink_on: true,
                ..input(Visual::Finished, 0)
            },
            32
        ),
        r(
            &steady,
            &IndicatorInput {
                blink_on: false,
                ..input(Visual::Finished, 0)
            },
            32
        )
    );
}

#[test]
fn background_reaches_the_icon_edge_with_default_padding() {
    // N3: with no padding the circle background touches the icon edge.
    let s = IndicatorStyle {
        content: Content::None,
        ..Default::default()
    };
    for size in [16u32, 24, 32] {
        let img = r(&s, &running(1.0), size);
        let mid = (size / 2) as usize;
        let edge = (mid * size as usize) * 4; // left-most pixel of a middle row
        assert!(
            img[edge + 3] > 200,
            "left edge pixel should be opaque at {size}px"
        );
    }
}

#[test]
fn progress_level_quantizes() {
    let s = IndicatorStyle::default();
    let a = progress_level(&s, &running(0.5), 16);
    let b = progress_level(&s, &running(0.5001), 16);
    assert_eq!(a, b);
    assert_ne!(
        progress_level(&s, &running(0.5), 16),
        progress_level(&s, &running(0.4), 16)
    );
    assert!(progress_steps(&s, 32) > progress_steps(&s, 16));
}

#[test]
fn missing_font_degrades_to_no_text() {
    let s = IndicatorStyle::default();
    let none = render(&s, &running(0.5), 32, &Fonts::default());
    let notext = render(
        &IndicatorStyle {
            content: Content::None,
            ..s
        },
        &running(0.5),
        32,
        &Fonts::default(),
    );
    assert_eq!(none, notext);
}

// ---- golden images -------------------------------------------------------------------------

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
}

fn write_png(path: &std::path::Path, rgba: &[u8], w: u32, h: u32) {
    let file = std::fs::File::create(path).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(rgba).unwrap();
}

fn read_png(path: &std::path::Path) -> Option<Vec<u8>> {
    let dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).ok()?));
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    Some(buf)
}

fn check_golden(name: &str, img: &[u8], size: u32) {
    let path = golden_dir().join(format!("{name}_{size}.png"));
    if std::env::var("UPDATE_GOLDEN").is_ok() {
        std::fs::create_dir_all(golden_dir()).unwrap();
        write_png(&path, img, size, size);
        return;
    }
    let expected = read_png(&path)
        .unwrap_or_else(|| panic!("missing golden {path:?}; run with UPDATE_GOLDEN=1"));
    assert!(
        expected == img,
        "golden mismatch for {name} at {size}px (UPDATE_GOLDEN=1 to accept)"
    );
}

fn golden_cases() -> Vec<(String, IndicatorStyle, IndicatorInput)> {
    let d = IndicatorStyle::default();
    let mut v = vec![
        ("ring_time".to_string(), d.clone(), running(0.62)),
        (
            "ring_paused".to_string(),
            d.clone(),
            input(Visual::Paused, 250_000),
        ),
        (
            "ring_finished".to_string(),
            d.clone(),
            input(Visual::Finished, 0),
        ),
        ("ring_warning".to_string(), d.clone(), running(0.06)),
        (
            "ring_percent".to_string(),
            IndicatorStyle {
                content: Content::Percent,
                ..d.clone()
            },
            running(0.62),
        ),
        (
            "ring_symbol".to_string(),
            IndicatorStyle {
                content: Content::Symbol,
                ..d.clone()
            },
            input(Visual::Idle, 600_000),
        ),
        (
            "pie_none".to_string(),
            IndicatorStyle {
                style: ProgressStyle::Pie,
                content: Content::None,
                ..d.clone()
            },
            running(0.35),
        ),
        (
            "barh_time".to_string(),
            IndicatorStyle {
                style: ProgressStyle::BarHorizontal,
                ..d.clone()
            },
            running(0.7),
        ),
        (
            "barv_time".to_string(),
            IndicatorStyle {
                style: ProgressStyle::BarVertical,
                ..d.clone()
            },
            running(0.7),
        ),
        (
            "fill_time".to_string(),
            IndicatorStyle {
                style: ProgressStyle::Fill,
                ..d.clone()
            },
            running(0.45),
        ),
    ];
    for (i, (_, t)) in IndicatorStyle::themes().into_iter().enumerate() {
        v.push((format!("theme{i}"), t, running(0.55)));
    }
    v
}

#[test]
fn golden_images() {
    let fonts = fonts();
    if fonts.bold.is_none() {
        eprintln!("Segoe UI not found; skipping golden images");
        return;
    }
    for (name, style, inp) in golden_cases() {
        for size in [16u32, 32] {
            check_golden(&name, &render(&style, &inp, size, &fonts), size);
        }
    }
}

/// Writes target/indicator-sheet.png: every golden case at 16/20/24/32 px, magnified, for review.
#[test]
fn contact_sheet() {
    let fonts = fonts();
    let cases = golden_cases();
    let (cell, zoom) = (72usize, 2usize);
    let sizes = [16u32, 20, 24, 32];
    let w = cell * sizes.len();
    let h = cell * cases.len();
    let mut sheet = vec![0x30u8; w * h * 4];
    for px in sheet.as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
    for (row, (_, style, inp)) in cases.iter().enumerate() {
        for (col, &size) in sizes.iter().enumerate() {
            let img = render(style, inp, size, &fonts);
            for y in 0..size as usize * zoom {
                for x in 0..size as usize * zoom {
                    let src = ((y / zoom) * size as usize + x / zoom) * 4;
                    let dst = ((row * cell + 4 + y) * w + col * cell + 4 + x) * 4;
                    let a = img[src + 3] as f32 / 255.0;
                    for c in 0..3 {
                        sheet[dst + c] =
                            (img[src + c] as f32 * a + sheet[dst + c] as f32 * (1.0 - a)) as u8;
                    }
                }
            }
        }
    }
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("indicator-sheet.png");
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    write_png(&out, &sheet, w as u32, h as u32);
}
