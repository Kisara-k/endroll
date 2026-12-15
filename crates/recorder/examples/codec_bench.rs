//! Codec comparison on the current screen: encode time and size for WebP settings and for
//! JPEG 4:4:4. Run with a representative window in front:
//!
//!     cargo run --release -p end-recorder --example codec_bench
//!
//! The result that fixed the choice is recorded in docs/history.

use std::time::Instant;

use end_core::CaptureScope;
use end_recorder::{capture, encode, win};

fn time<T>(runs: u32, mut f: impl FnMut() -> T) -> (f64, T) {
    let mut best = f64::MAX;
    let mut out = None;
    for _ in 0..runs {
        let t = Instant::now();
        out = Some(f());
        best = best.min(t.elapsed().as_secs_f64() * 1000.0);
    }
    (best, out.unwrap())
}

fn main() {
    win::set_dpi_aware();
    let (ms, frame) = time(5, || capture::grab(CaptureScope::ActiveMonitor).unwrap());
    println!(
        "capture {}x{}: {ms:.1} ms (best of 5)",
        frame.width, frame.height
    );
    let (ms, hash) = time(5, || xxhash_rust::xxh3::xxh3_64(&frame.bgrx));
    println!("xxh3 hash: {ms:.2} ms ({hash:016x})");
    let (ms, thumb) = time(3, || {
        encode::encode_thumbnail(&frame.bgrx, frame.width, frame.height).unwrap()
    });
    println!("thumbnail: {ms:.1} ms, {} KB", thumb.len() / 1024);

    println!("\n{:<34}{:>10}{:>10}", "codec", "ms", "KB");
    for (quality, method, sharp) in [
        (75, 2, true),
        (80, 0, true),
        (80, 1, true),
        (80, 2, true),
        (80, 2, false),
        (80, 4, true),
        (90, 2, true),
    ] {
        let (ms, data) = time(3, || {
            encode::encode_webp_with(
                &frame.bgrx,
                frame.width,
                frame.height,
                quality,
                method,
                sharp,
            )
            .unwrap()
        });
        let label = format!(
            "webp q{quality} m{method}{}",
            if sharp { " sharp-yuv" } else { "" }
        );
        println!("{label:<34}{ms:>10.1}{:>10}", data.len() / 1024);
    }

    // JPEG wants RGB.
    let rgb: Vec<u8> = frame
        .bgrx
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[2], p[1], p[0]])
        .collect();
    for (quality, sampling, name) in [
        (80, jpeg_encoder::SamplingFactor::R_4_4_4, "4:4:4"),
        (90, jpeg_encoder::SamplingFactor::R_4_4_4, "4:4:4"),
        (80, jpeg_encoder::SamplingFactor::R_4_2_0, "4:2:0"),
    ] {
        let (ms, data) = time(3, || {
            let mut out = Vec::new();
            let mut enc = jpeg_encoder::Encoder::new(&mut out, quality);
            enc.set_sampling_factor(sampling);
            enc.encode(
                &rgb,
                frame.width as u16,
                frame.height as u16,
                jpeg_encoder::ColorType::Rgb,
            )
            .unwrap();
            out
        });
        let label = format!("jpeg q{quality} {name}");
        println!("{label:<34}{ms:>10.1}{:>10}", data.len() / 1024);
    }
}
