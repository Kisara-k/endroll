//! Pure tray-indicator renderer. `render` draws an anti-aliased RGBA image at an exact pixel size.
//! No Windows API: fonts are passed in.

mod text;

pub use ab_glyph::FontArc;
use text::Area;
pub use text::{drawn_fraction, label, time_label};

use crate::settings::indicator::{
    BackgroundShape, Content, Direction, IndicatorStyle, LineCap as Cap, ProgressStyle, Rgba,
    WarningKind,
};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Mask, Paint, Path, PathBuilder, Pixmap, Rect, Stroke,
    Transform,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visual {
    Idle,
    Running,
    Paused,
    Finished,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IndicatorInput {
    pub visual: Visual,
    /// Negative for overtime.
    pub remaining_ms: i64,
    pub total_ms: u64,
    /// Finished state only: whether the "on" half of the blink is shown.
    pub blink_on: bool,
}

#[derive(Clone, Default)]
pub struct Fonts {
    pub regular: Option<FontArc>,
    pub bold: Option<FontArc>,
}

impl Fonts {
    pub fn from_bytes(regular: Option<Vec<u8>>, bold: Option<Vec<u8>>) -> Self {
        Self {
            regular: regular.and_then(|b| FontArc::try_from_vec(b).ok()),
            bold: bold.and_then(|b| FontArc::try_from_vec(b).ok()),
        }
    }

    fn pick(&self, bold: bool) -> Option<&FontArc> {
        if bold {
            self.bold.as_ref().or(self.regular.as_ref())
        } else {
            self.regular.as_ref().or(self.bold.as_ref())
        }
    }
}

fn color(c: Rgba) -> Color {
    Color::from_rgba8(c[0], c[1], c[2], c[3])
}

fn paint(c: Rgba) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(color(c));
    p.anti_alias = true;
    p
}

/// Color of the progress part for the current state.
pub fn progress_color(style: &IndicatorStyle, input: &IndicatorInput) -> Rgba {
    match input.visual {
        Visual::Paused => style.paused_color,
        Visual::Finished => style.finished_color,
        Visual::Idle => style.progress_color,
        Visual::Running => {
            let rem = text::remaining_fraction(input);
            let warn = style.warning_enabled
                && match style.warning_kind {
                    WarningKind::Percent => rem * 100.0 <= style.warning_value,
                    WarningKind::Minutes => {
                        input.remaining_ms as f32 <= style.warning_value * 60_000.0
                    }
                };
            if warn {
                style.warning_color
            } else {
                style.progress_color
            }
        }
    }
}

/// Number of distinct progress levels visible at this size (used to skip identical icons).
pub fn progress_steps(style: &IndicatorStyle, size: u32) -> u32 {
    let s = size as f32;
    let px = match style.style {
        ProgressStyle::Ring | ProgressStyle::Pie => std::f32::consts::PI * s,
        ProgressStyle::BarHorizontal | ProgressStyle::BarVertical | ProgressStyle::Fill => s,
    };
    ((px * 2.0).round() as u32).clamp(16, 400)
}

/// Quantized progress level; the image only changes when this or the label changes.
pub fn progress_level(style: &IndicatorStyle, input: &IndicatorInput, size: u32) -> u32 {
    (text::drawn_fraction(style, input) * progress_steps(style, size) as f32).floor() as u32
}

fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    if r < 0.01 {
        return PathBuilder::from_rect(Rect::from_xywh(x, y, w, h)?).into();
    }
    let k = 0.552_284_8 * r;
    let (x2, y2) = (x + w, y + h);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x2 - r, y);
    pb.cubic_to(x2 - r + k, y, x2, y + r - k, x2, y + r);
    pb.line_to(x2, y2 - r);
    pb.cubic_to(x2, y2 - r + k, x2 - r + k, y2, x2 - r, y2);
    pb.line_to(x + r, y2);
    pb.cubic_to(x + r - k, y2, x, y2 - r + k, x, y2 - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

/// Points on a circle, angle in degrees clockwise from 12 o'clock.
fn on_circle(cx: f32, cy: f32, r: f32, deg: f32) -> (f32, f32) {
    let a = deg.to_radians();
    (cx + r * a.sin(), cy - r * a.cos())
}

/// Polyline along an arc starting at `start` degrees covering `sweep` degrees (signed).
fn arc_points(cx: f32, cy: f32, r: f32, start: f32, sweep: f32) -> Vec<(f32, f32)> {
    let n = ((sweep.abs() / 3.0).ceil() as usize).max(2);
    (0..=n)
        .map(|i| on_circle(cx, cy, r, start + sweep * i as f32 / n as f32))
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn fill_rect(
    pm: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    c: Rgba,
    mask: Option<&Mask>,
) {
    if w <= 0.01 || h <= 0.01 || c[3] == 0 {
        return;
    }
    if let Some(p) = rounded_rect(x, y, w, h, radius) {
        pm.fill_path(
            &p,
            &paint(c),
            FillRule::Winding,
            Transform::identity(),
            mask,
        );
    }
}

fn symbol(pm: &mut Pixmap, visual: Visual, cx: f32, cy: f32, side: f32, c: Rgba) {
    let p = paint(c);
    let half = side / 2.0;
    match visual {
        Visual::Idle | Visual::Running => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - half * 0.7, cy - half);
            pb.line_to(cx + half, cy);
            pb.line_to(cx - half * 0.7, cy + half);
            pb.close();
            if let Some(path) = pb.finish() {
                pm.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);
            }
        }
        Visual::Paused => {
            let bw = (side * 0.3).max(1.0);
            fill_rect(pm, cx - half * 0.85, cy - half, bw, side, 0.0, c, None);
            fill_rect(pm, cx + half * 0.85 - bw, cy - half, bw, side, 0.0, c, None);
        }
        Visual::Finished => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - half, cy + half * 0.05);
            pb.line_to(cx - half * 0.25, cy + half * 0.7);
            pb.line_to(cx + half, cy - half * 0.6);
            if let Some(path) = pb.finish() {
                let stroke = Stroke {
                    width: (side * 0.22).max(1.2),
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Stroke::default()
                };
                pm.stroke_path(&path, &p, &stroke, Transform::identity(), None);
            }
        }
    }
}

/// Render the indicator as straight-alpha RGBA, `size` x `size` pixels.
pub fn render(style: &IndicatorStyle, input: &IndicatorInput, size: u32, fonts: &Fonts) -> Vec<u8> {
    let size = size.clamp(8, 512);
    let mut pm = Pixmap::new(size, size).expect("valid pixmap size");
    let s = size as f32;
    let pad = style.padding * s / 32.0;
    let (cx, cy) = (s / 2.0, s / 2.0);

    let hidden = input.visual == Visual::Finished && style.blink_finished && !input.blink_on;
    let frac = if hidden {
        0.0
    } else {
        text::drawn_fraction(style, input)
    };
    let pcolor = progress_color(style, input);
    let label = text::label(style, input, size);
    let font = fonts.pick(style.text_bold);
    let has_text = (label.is_some() && font.is_some()) || style.content == Content::Symbol;

    // Background.
    let bg_path = match style.background_shape {
        BackgroundShape::None => None,
        BackgroundShape::Circle => PathBuilder::from_circle(cx, cy, s / 2.0),
        BackgroundShape::RoundedSquare => rounded_rect(0.0, 0.0, s, s, style.corner_radius * s),
    };
    if let Some(p) = &bg_path
        && style.style != ProgressStyle::Fill
    {
        pm.fill_path(
            p,
            &paint(style.background_color),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }

    let snap_half = |v: f32| ((v * 2.0).round() / 2.0).max(1.0);
    let area: Area = match style.style {
        ProgressStyle::Ring => {
            let t = snap_half(style.thickness * s);
            let r = (s / 2.0 - pad - t / 2.0).max(1.0);
            let stroke = Stroke {
                width: t,
                line_cap: if style.line_cap == Cap::Round {
                    LineCap::Round
                } else {
                    LineCap::Butt
                },
                line_join: LineJoin::Round,
                ..Stroke::default()
            };
            if let Some(track) = PathBuilder::from_circle(cx, cy, r) {
                let tstroke = Stroke {
                    line_cap: LineCap::Butt,
                    ..stroke.clone()
                };
                pm.stroke_path(
                    &track,
                    &paint(style.track_color),
                    &tstroke,
                    Transform::identity(),
                    None,
                );
            }
            if frac >= 0.999 {
                if let Some(full) = PathBuilder::from_circle(cx, cy, r) {
                    let fs = Stroke {
                        line_cap: LineCap::Butt,
                        ..stroke
                    };
                    pm.stroke_path(&full, &paint(pcolor), &fs, Transform::identity(), None);
                }
            } else if frac > 0.002 {
                let sign = if style.direction == Direction::Clockwise {
                    1.0
                } else {
                    -1.0
                };
                let pts = arc_points(cx, cy, r, style.start_angle, sign * frac * 360.0);
                let mut pb = PathBuilder::new();
                pb.move_to(pts[0].0, pts[0].1);
                for p in &pts[1..] {
                    pb.line_to(p.0, p.1);
                }
                if let Some(path) = pb.finish() {
                    pm.stroke_path(&path, &paint(pcolor), &stroke, Transform::identity(), None);
                }
            }
            Area::Circle {
                cx,
                cy,
                r: r - t / 2.0,
            }
        }
        ProgressStyle::Pie => {
            let r = (s / 2.0 - pad).max(1.0);
            if let Some(track) = PathBuilder::from_circle(cx, cy, r) {
                pm.fill_path(
                    &track,
                    &paint(style.track_color),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
            if frac >= 0.999 {
                if let Some(full) = PathBuilder::from_circle(cx, cy, r) {
                    pm.fill_path(
                        &full,
                        &paint(pcolor),
                        FillRule::Winding,
                        Transform::identity(),
                        None,
                    );
                }
            } else if frac > 0.002 {
                let sign = if style.direction == Direction::Clockwise {
                    1.0
                } else {
                    -1.0
                };
                let pts = arc_points(cx, cy, r, style.start_angle, sign * frac * 360.0);
                let mut pb = PathBuilder::new();
                pb.move_to(cx, cy);
                for p in &pts {
                    pb.line_to(p.0, p.1);
                }
                pb.close();
                if let Some(path) = pb.finish() {
                    pm.fill_path(
                        &path,
                        &paint(pcolor),
                        FillRule::Winding,
                        Transform::identity(),
                        None,
                    );
                }
            }
            Area::Circle {
                cx,
                cy,
                r: r * 0.95,
            }
        }
        ProgressStyle::BarHorizontal => {
            let (x0, x1) = (pad.round(), (s - pad).round());
            let w = x1 - x0;
            let h = (style.thickness * s).round().max(1.0);
            let gap = (s * 0.06).round().max(1.0);
            let y = if has_text {
                (s - pad.round() - h).max(0.0)
            } else {
                ((s - h) / 2.0).round()
            };
            let radius = if style.line_cap == Cap::Round {
                h / 2.0
            } else {
                0.0
            };
            fill_rect(&mut pm, x0, y, w, h, radius, style.track_color, None);
            let fw = (w * frac).clamp(0.0, w);
            let fx = if style.direction == Direction::Clockwise {
                x0
            } else {
                x0 + w - fw
            };
            fill_rect(&mut pm, fx, y, fw, h, radius.min(fw / 2.0), pcolor, None);
            Area::Rect {
                x: x0,
                y: pad,
                w,
                h: (y - gap - pad).max(1.0),
            }
        }
        ProgressStyle::BarVertical => {
            let (y0, y1) = (pad.round(), (s - pad).round());
            let h = y1 - y0;
            let w = (style.thickness * s).round().max(1.0);
            let gap = (s * 0.06).round().max(1.0);
            let x = if has_text {
                (s - pad.round() - w).max(0.0)
            } else {
                ((s - w) / 2.0).round()
            };
            let radius = if style.line_cap == Cap::Round {
                w / 2.0
            } else {
                0.0
            };
            fill_rect(&mut pm, x, y0, w, h, radius, style.track_color, None);
            let fh = (h * frac).clamp(0.0, h);
            let fy = if style.direction == Direction::Clockwise {
                y0 + h - fh
            } else {
                y0
            };
            fill_rect(&mut pm, x, fy, w, fh, radius.min(fh / 2.0), pcolor, None);
            Area::Rect {
                x: pad,
                y: pad,
                w: (x - gap - pad).max(1.0),
                h,
            }
        }
        ProgressStyle::Fill => {
            let shape = bg_path
                .clone()
                .or_else(|| Rect::from_xywh(0.0, 0.0, s, s).map(PathBuilder::from_rect));
            if let Some(shape) = shape {
                pm.fill_path(
                    &shape,
                    &paint(style.track_color),
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
                let mut mask = Mask::new(size, size).expect("mask");
                mask.fill_path(&shape, FillRule::Winding, true, Transform::identity());
                let fh = s * frac;
                let fy = if style.direction == Direction::Clockwise {
                    s - fh
                } else {
                    0.0
                };
                fill_rect(&mut pm, 0.0, fy, s, fh, 0.0, pcolor, Some(&mask));
            }
            match style.background_shape {
                BackgroundShape::Circle => Area::Circle {
                    cx,
                    cy,
                    r: s / 2.0 - pad,
                },
                _ => Area::Rect {
                    x: pad,
                    y: pad,
                    w: s - 2.0 * pad,
                    h: s - 2.0 * pad,
                },
            }
        }
    };

    // Content.
    if style.content == Content::Symbol {
        let (acx, acy, side) = match &area {
            Area::Circle { cx, cy, r } => (*cx, *cy, r * 0.95),
            Area::Rect { x, y, w, h } => (x + w / 2.0, y + h / 2.0, w.min(*h) * 0.8),
        };
        symbol(
            &mut pm,
            input.visual,
            acx,
            acy,
            side.max(2.0),
            style.text_color,
        );
    } else if let (Some(text), Some(font)) = (&label, font) {
        text::draw_text(&mut pm, font, text, &area, style, style.text_color);
    }

    // Premultiplied -> straight alpha.
    let mut out = pm.take();
    for px in out.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        if a != 0 && a != 255 {
            for c in &mut px[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests;
