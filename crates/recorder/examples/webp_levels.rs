//! Size, time and likeness of one window's picture at every WebP quality and level tried, with sharp
//! text off and on. Prints CSV lines without a heading; keeps no picture.
//! Run by `scripts/webp-levels/measure.mjs`:
//!   cargo run --release -p end-recorder --example webp_levels -- <window handle> <name> [runs]
use std::time::Instant;

use end_core::Settings;
use end_recorder::{encode, win, window_capture::Grabber};

const BLOCK: usize = 8;

fn brightness(bgrx: &[u8]) -> Vec<f64> {
    let weigh =
        |p: &[u8; 4]| 0.114 * f64::from(p[0]) + 0.587 * f64::from(p[1]) + 0.299 * f64::from(p[2]);
    bgrx.as_chunks::<4>().0.iter().map(weigh).collect()
}

/// Mean structural similarity over blocks of 8 x 8, every 4 pixels; 1 is identical.
fn ssim(a: &[f64], b: &[f64], width: usize) -> f64 {
    const C1: f64 = 6.5025;
    const C2: f64 = 58.5225;
    let height = a.len() / width;
    let (mut sum, mut count) = (0.0, 0.0);
    for y in (0..=height - BLOCK).step_by(4) {
        for x in (0..=width - BLOCK).step_by(4) {
            let (mut ma, mut mb, mut aa, mut bb, mut ab) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for row in y..y + BLOCK {
                for at in row * width + x..row * width + x + BLOCK {
                    let (p, q) = (a[at], b[at]);
                    ma += p;
                    mb += q;
                    aa += p * p;
                    bb += q * q;
                    ab += p * q;
                }
            }
            let n = (BLOCK * BLOCK) as f64;
            let (ma, mb) = (ma / n, mb / n);
            let (va, vb, cov) = (aa / n - ma * ma, bb / n - mb * mb, ab / n - ma * mb);
            sum += ((2.0 * ma * mb + C1) * (2.0 * cov + C2))
                / ((ma * ma + mb * mb + C1) * (va + vb + C2));
            count += 1.0;
        }
    }
    sum / count
}

/// Peak signal to noise ratio over the three colours, in decibels.
fn psnr(a: &[u8], b: &[u8]) -> f64 {
    let square = |x: u8, y: u8| f64::from(x.abs_diff(y)).powi(2);
    let error: f64 = a
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0)
        .map(|(p, q)| (0..3).map(|i| square(p[i], q[i])).sum::<f64>())
        .sum();
    10.0 * (255.0f64.powi(2) / (error / (a.len() / 4 * 3) as f64)).log10()
}

fn decode(image: &[u8], len: usize) -> Vec<u8> {
    let (mut w, mut h) = (0, 0);
    // SAFETY: the buffer is as long as said; the result is copied at the size libwebp reports and
    // freed.
    unsafe {
        let p = libwebp_sys::WebPDecodeBGRA(image.as_ptr(), image.len(), &mut w, &mut h);
        assert!(!p.is_null() && w as usize * h as usize * 4 == len);
        let pixels = std::slice::from_raw_parts(p, len).to_vec();
        libwebp_sys::WebPFree(p.cast());
        pixels
    }
}

fn main() {
    win::set_dpi_aware();
    let mut args = std::env::args().skip(1);
    let hwnd: isize = args
        .next()
        .and_then(|a| a.parse().ok())
        .expect("a window handle");
    let name = args.next().expect("a name");
    let runs: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(3);
    let f = Grabber::default()
        .print(hwnd, &Settings::default())
        .expect("a picture");
    let original = brightness(&f.bgrx);
    for quality in [50, 65, 80, 90, 95, 100] {
        for level in [0, 2, 4, 6] {
            for sharp in [false, true] {
                let mut times = Vec::new();
                let mut image = Vec::new();
                for _ in 0..runs {
                    let start = Instant::now();
                    image =
                        encode::encode_webp_with(&f.bgrx, f.width, f.height, quality, level, sharp)
                            .expect("an image");
                    times.push(start.elapsed().as_secs_f64() * 1e3);
                }
                times.sort_by(f64::total_cmp);
                let saved = decode(&image, f.bgrx.len());
                println!(
                    "{name},{}x{},{quality},{level},{},{:.0},{},{:.1},{:.4}",
                    f.width,
                    f.height,
                    if sharp { "on" } else { "off" },
                    times[runs / 2],
                    image.len() / 1024,
                    psnr(&f.bgrx, &saved),
                    ssim(&original, &brightness(&saved), f.width as usize),
                );
            }
        }
    }
}
