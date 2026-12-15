//! Text and label formatting for the tray indicator.

use crate::settings::indicator::{Content, IndicatorStyle, ProgressMode, TimeFormat};

use super::{IndicatorInput, Visual};
use ab_glyph::{Font, FontArc, PxScale, ScaleFont, point};
use tiny_skia::Pixmap;

/// Seconds in a remaining-time value, rounded up so "1" means "up to one minute left".
fn ceil_secs(ms: i64) -> i64 {
    (ms.abs() + 999) / 1000
}

/// Format remaining time. Negative values (overtime) get a leading minus.
pub fn time_label(ms: i64, format: TimeFormat) -> String {
    let secs = ceil_secs(ms);
    let sign = if ms < 0 { "-" } else { "" };
    match format {
        TimeFormat::Compact => {
            if secs >= 6000 {
                format!("{sign}{}h", (secs + 3599) / 3600)
            } else if secs >= 60 {
                format!("{sign}{}", (secs + 59) / 60)
            } else {
                format!("{sign}{secs}")
            }
        }
        TimeFormat::Clock => {
            if secs >= 3600 {
                let mut h = secs / 3600;
                let mut m = (secs % 3600 + 59) / 60;
                if m == 60 {
                    h += 1;
                    m = 0;
                }
                format!("{sign}{h}:{m:02}")
            } else {
                format!("{sign}{}:{:02}", secs / 60, secs % 60)
            }
        }
    }
}

/// Remaining fraction 0..=1.
pub(super) fn remaining_fraction(input: &IndicatorInput) -> f32 {
    if input.total_ms == 0 {
        return 0.0;
    }
    (input.remaining_ms.max(0) as f64 / input.total_ms as f64).clamp(0.0, 1.0) as f32
}

/// The fraction of the indicator that is filled, taking progress mode and state into account.
pub fn drawn_fraction(style: &IndicatorStyle, input: &IndicatorInput) -> f32 {
    let rem = remaining_fraction(input);
    match (input.visual, style.progress_mode) {
        (Visual::Finished, _) => 1.0,
        (_, ProgressMode::Remaining) => rem,
        (_, ProgressMode::Elapsed) => 1.0 - rem,
    }
}

/// The text to draw inside the indicator, if any (symbols are drawn as shapes, not text).
pub fn label(style: &IndicatorStyle, input: &IndicatorInput, size: u32) -> Option<String> {
    match style.content {
        Content::None | Content::Symbol => None,
        Content::Time => {
            let ms = if input.visual == Visual::Finished && input.remaining_ms > 0 {
                0
            } else {
                input.remaining_ms
            };
            Some(time_label(ms, style.time_format))
        }
        Content::Percent => {
            let rem = remaining_fraction(input);
            let shown = match style.progress_mode {
                ProgressMode::Remaining => rem,
                ProgressMode::Elapsed => 1.0 - rem,
            };
            let pct = (shown * 100.0).round() as i32;
            Some(if size >= 28 {
                format!("{pct}%")
            } else {
                pct.to_string()
            })
        }
        Content::Custom => {
            if style.custom_text.is_empty() {
                None
            } else {
                Some(style.custom_text.clone())
            }
        }
    }
}

pub enum Area {
    /// Text must fit inside a circle of this radius around the center.
    Circle { cx: f32, cy: f32, r: f32 },
    /// Text must fit inside this rectangle.
    Rect { x: f32, y: f32, w: f32, h: f32 },
}

impl Area {
    fn center(&self) -> (f32, f32) {
        match *self {
            Area::Circle { cx, cy, .. } => (cx, cy),
            Area::Rect { x, y, w, h } => (x + w / 2.0, y + h / 2.0),
        }
    }

    fn fits(&self, w: f32, h: f32) -> bool {
        match *self {
            Area::Circle { r, .. } => (w / 2.0).hypot(h / 2.0) <= r,
            Area::Rect { w: aw, h: ah, .. } => w <= aw && h <= ah,
        }
    }

    pub fn max_height(&self) -> f32 {
        match *self {
            Area::Circle { r, .. } => r * 2.0,
            Area::Rect { h, .. } => h,
        }
    }
}

struct Layout {
    px: f32,
    glyphs: Vec<(ab_glyph::GlyphId, f32)>,
    /// Ink bounds relative to pen origin and baseline: min x, min y, max x, max y.
    bounds: [f32; 4],
}

fn layout(font: &FontArc, text: &str, px: f32) -> Option<Layout> {
    let scale = PxScale::from(px);
    let scaled = font.as_scaled(scale);
    let mut pen = 0.0f32;
    let mut glyphs = Vec::new();
    let mut bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for c in text.chars() {
        let id = scaled.glyph_id(c);
        // Whole-pixel pen positions keep stems of small digits crisp.
        let x = pen.round();
        let glyph = id.with_scale_and_position(scale, point(x, 0.0));
        if let Some(og) = font.outline_glyph(glyph) {
            let b = og.px_bounds();
            bounds[0] = bounds[0].min(b.min.x);
            bounds[1] = bounds[1].min(b.min.y);
            bounds[2] = bounds[2].max(b.max.x);
            bounds[3] = bounds[3].max(b.max.y);
        }
        glyphs.push((id, x));
        pen += scaled.h_advance(id);
    }
    if bounds[0] > bounds[2] {
        return None;
    }
    Some(Layout { px, glyphs, bounds })
}

/// Draw `text` centered in `area`. Auto-fit picks the largest size that fits (in half-pixel steps).
pub fn draw_text(
    pm: &mut Pixmap,
    font: &FontArc,
    text: &str,
    area: &Area,
    style: &IndicatorStyle,
    color: [u8; 4],
) {
    let size = pm.height() as f32;
    let lay = if style.text_auto_size {
        let mut px = (area.max_height() * 1.3).min(size * 1.2).max(4.0);
        loop {
            match layout(font, text, px) {
                Some(l) => {
                    let w = l.bounds[2] - l.bounds[0];
                    let h = l.bounds[3] - l.bounds[1];
                    if area.fits(w, h) || px <= 4.0 {
                        break Some(l);
                    }
                }
                None => break None,
            }
            px -= 0.5;
        }
    } else {
        layout(font, text, (style.text_scale * size * 1.4).max(4.0))
    };
    let Some(lay) = lay else { return };
    let (cx, cy) = area.center();
    // Snap the ink box to whole pixels.
    let dx = (cx - (lay.bounds[0] + lay.bounds[2]) / 2.0).round();
    let dy = (cy - (lay.bounds[1] + lay.bounds[3]) / 2.0).round();
    let scale = PxScale::from(lay.px);
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let data = pm.data_mut();
    for (id, x) in &lay.glyphs {
        let glyph = id.with_scale_and_position(scale, point(x + dx, dy));
        let Some(og) = font.outline_glyph(glyph) else {
            continue;
        };
        let b = og.px_bounds();
        let (bx, by) = (b.min.x as i32, b.min.y as i32);
        og.draw(|gx, gy, cov| {
            let (px, py) = (bx + gx as i32, by + gy as i32);
            if px < 0 || py < 0 || px >= w || py >= h {
                return;
            }
            let sa = cov.clamp(0.0, 1.0) * (color[3] as f32 / 255.0);
            if sa <= 0.0 {
                return;
            }
            let i = ((py * w + px) * 4) as usize;
            for c in 0..3 {
                let src = color[c] as f32 * sa;
                data[i + c] = (src + data[i + c] as f32 * (1.0 - sa)).round().min(255.0) as u8;
            }
            data[i + 3] = (sa * 255.0 + data[i + 3] as f32 * (1.0 - sa))
                .round()
                .min(255.0) as u8;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_labels() {
        use TimeFormat::Compact as C;
        assert_eq!(time_label(25 * 60_000, C), "25");
        assert_eq!(time_label(24 * 60_000 + 1, C), "25");
        assert_eq!(time_label(60_000, C), "1");
        assert_eq!(time_label(59_999, C), "1");
        assert_eq!(time_label(59_000, C), "59");
        assert_eq!(time_label(1, C), "1");
        assert_eq!(time_label(0, C), "0");
        assert_eq!(time_label(99 * 60_000, C), "99");
        assert_eq!(time_label(100 * 60_000, C), "2h");
        assert_eq!(time_label(-5_000, C), "-5");
    }

    #[test]
    fn clock_labels() {
        use TimeFormat::Clock as C;
        assert_eq!(time_label(61_000, C), "1:01");
        assert_eq!(time_label(3_600_000, C), "1:00");
        assert_eq!(time_label(3_600_000 + 61_000, C), "1:02");
        assert_eq!(time_label(0, C), "0:00");
    }
}
