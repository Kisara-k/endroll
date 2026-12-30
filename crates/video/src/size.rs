//! The size of the video and the place of the window's picture in it.

/// The limit of H.264 encoders of graphics chips (Intel's width; also the largest of level 5.1 and up).
const MAX: (u32, u32) = (4096, 2304);
/// Encoders refuse very small pictures.
const MIN: (u32, u32) = (256, 144);

/// The size of the video for a window: its own, made even, and smaller only where the encoder needs it.
pub fn of_video(width: u32, height: u32) -> (u32, u32) {
    // A standing picture may be as tall as a lying one is wide.
    let max = if height > width { (MAX.1, MAX.0) } else { MAX };
    let scale = (f64::from(max.0) / f64::from(width))
        .min(f64::from(max.1) / f64::from(height))
        .min(1.0);
    let even = |v: u32| ((f64::from(v) * scale) as u32) & !1;
    (even(width).max(MIN.0), even(height).max(MIN.1))
}

/// Left, top, right, bottom of a picture of `inner` in `outer`: as large as it fits, never
/// larger than it is, in the middle. A single line too many is cut, not squeezed.
/// After `compute_dest_rect` of displayrecorder (see NOTICE.md).
pub fn place(outer: (u32, u32), inner: (u32, u32)) -> [i32; 4] {
    let scale = (f64::from(outer.0) / f64::from(inner.0))
        .min(f64::from(outer.1) / f64::from(inner.1))
        .min(1.0);
    let part = |o: u32, i: u32| {
        let size = ((f64::from(i) * scale).round() as i32).min(o as i32);
        let at = (o as i32 - size) / 2;
        (at, at + size)
    };
    let ((left, right), (top, bottom)) = (part(outer.0, inner.0), part(outer.1, inner.1));
    [left, top, right, bottom]
}

/// What to take of the window's picture: all of it, but without the odd last line when that makes it
/// exactly the video's size.
pub fn cut(outer: (u32, u32), inner: (u32, u32)) -> (u32, u32) {
    let one = |o: u32, i: u32| if i == o + 1 { o } else { i };
    let c = (one(outer.0, inner.0), one(outer.1, inner.1));
    if c == outer { c } else { inner }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_even_and_within_what_encoders_take() {
        assert_eq!(of_video(1920, 1080), (1920, 1080));
        assert_eq!(of_video(1597, 827), (1596, 826));
        assert_eq!(of_video(5120, 1440), (4096, 1152));
        assert_eq!(of_video(1080, 1920), (1080, 1920));
        assert_eq!(of_video(120, 40), (256, 144));
    }

    #[test]
    fn a_window_of_another_size_is_shown_whole_in_the_middle() {
        assert_eq!(place((1920, 1080), (1920, 1080)), [0, 0, 1920, 1080]);
        assert_eq!(place((1920, 1080), (960, 540)), [480, 270, 1440, 810]);
        assert_eq!(place((1920, 1080), (3840, 1080)), [0, 270, 1920, 810]);
        assert_eq!(cut((1596, 826), (1597, 827)), (1596, 826));
        assert_eq!(cut((1596, 826), (1597, 900)), (1597, 900));
    }
}
