//! The drawing: smooth shapes computed here, text by GDI, into one bitmap.

use std::ptr::null_mut;

use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DIB_RGB_COLORS,
    DT_CALCRECT, DT_CENTER, DT_EDITCONTROL, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE,
    DT_VCENTER, DT_WORDBREAK, DeleteDC, DeleteObject, DrawTextW, FW_NORMAL, FW_SEMIBOLD, GdiFlush,
    HBITMAP, HDC, HFONT, OUT_DEFAULT_PRECIS, SRCCOPY, SelectObject, SetBkMode, SetTextColor,
    TRANSPARENT,
};

use super::layout::{Hit, Layout, Measure, Rect, Role, button_text, layout, scale};
use super::{Look, PromptModel};
use crate::win::wide;

/// Red, green, blue and opacity.
type Color = [u8; 4];

const fn rgb(hex: u32) -> Color {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8, 255]
}

const fn alpha(hex: u32, a: u8) -> Color {
    [(hex >> 16) as u8, (hex >> 8) as u8, hex as u8, a]
}

/// The colors of the application's first look (theme-kit.json: green, round), as the dialogs of
/// the viewer have them. The recorder has no stylesheet: the user's appearance does not reach it.
struct Theme {
    surface: Color,
    edge: Color,
    text: Color,
    text_2: Color,
    text_3: Color,
    accent: Color,
    accent_hover: Color,
    on_accent: Color,
    raised: Color,
    raised_hover: Color,
    pressed: Color,
    field: Color,
    field_edge: Color,
}

const DARK: Theme = Theme {
    surface: rgb(0x192420),
    edge: alpha(0xc6e7d9, 31),
    text: rgb(0xe6efeb),
    text_2: rgb(0xa3b6ae),
    text_3: rgb(0x869b92),
    accent: rgb(0x5fd3a8),
    accent_hover: rgb(0x70e4b8),
    on_accent: rgb(0x000000),
    raised: alpha(0xc6e7d9, 20),
    raised_hover: alpha(0xc6e7d9, 34),
    pressed: alpha(0xc6e7d9, 48),
    field: alpha(0x050b08, 140),
    field_edge: alpha(0xc6e7d9, 102),
};

const LIGHT: Theme = Theme {
    surface: rgb(0xf7fefb),
    edge: alpha(0x18342a, 42),
    text: rgb(0x16221e),
    text_2: rgb(0x40524b),
    text_3: rgb(0x53655e),
    accent: rgb(0x1f8560),
    accent_hover: rgb(0x007652),
    on_accent: rgb(0xffffff),
    raised: alpha(0x254137, 18),
    raised_hover: alpha(0x254137, 30),
    pressed: alpha(0x254137, 44),
    field: alpha(0xfffffd, 204),
    field_edge: alpha(0x18342a, 140),
};

/// The five fonts at one DPI, selected into a memory DC that also measures.
pub struct Fonts {
    pub dpi: u32,
    dc: HDC,
    fonts: [HFONT; 5],
}

impl Fonts {
    pub fn new(dpi: u32) -> Self {
        let face = wide("Segoe UI Variable Text");
        // SAFETY: a memory DC and fonts that live as long as this value.
        unsafe {
            let fonts = Role::ALL.map(|role| {
                let (px, semibold) = role.font();
                CreateFontW(
                    -scale(px, dpi),
                    0,
                    0,
                    0,
                    if semibold { FW_SEMIBOLD } else { FW_NORMAL } as i32,
                    0,
                    0,
                    0,
                    u32::from(DEFAULT_CHARSET),
                    u32::from(OUT_DEFAULT_PRECIS),
                    u32::from(CLIP_DEFAULT_PRECIS),
                    u32::from(CLEARTYPE_QUALITY),
                    0,
                    face.as_ptr(),
                )
            });
            Self {
                dpi,
                dc: CreateCompatibleDC(null_mut()),
                fonts,
            }
        }
    }

    fn font(&self, role: Role) -> HFONT {
        self.fonts[role as usize]
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        // SAFETY: objects this value created.
        unsafe {
            DeleteDC(self.dc);
            for font in self.fonts {
                DeleteObject(font);
            }
        }
    }
}

/// Wrapped text also breaks inside a word that is wider than its line.
const WRAP: u32 = DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX;

impl Measure for Fonts {
    fn measure(&self, role: Role, text: &str, width: Option<i32>) -> (i32, i32) {
        let text: Vec<u16> = text.encode_utf16().collect();
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: width.unwrap_or(0),
            bottom: 0,
        };
        let flags = match width {
            Some(_) => WRAP,
            None => DT_SINGLELINE | DT_NOPREFIX,
        };
        // SAFETY: the length is given and the rectangle is ours; nothing is drawn.
        unsafe {
            SelectObject(self.dc, self.font(role));
            DrawTextW(
                self.dc,
                text.as_ptr(),
                text.len() as i32,
                &mut rect,
                flags | DT_CALCRECT,
            );
        }
        (rect.right, rect.bottom)
    }
}

/// A top-down 32-bit bitmap with its DC.
struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    bits: *mut u8,
    w: i32,
    h: i32,
}

impl Canvas {
    fn new(w: i32, h: i32) -> Option<Self> {
        // SAFETY: an all-zero BITMAPINFO is valid; the fields that matter are set.
        unsafe {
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
            let dc = CreateCompatibleDC(null_mut());
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() {
                DeleteDC(dc);
                return None;
            }
            SelectObject(dc, bitmap);
            Some(Self {
                dc,
                bitmap,
                bits: bits.cast(),
                w,
                h,
            })
        }
    }

    fn pixels(&mut self) -> &mut [u8] {
        // SAFETY: the section has w * h * 4 bytes; GdiFlush ends pending GDI drawing first.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, (self.w * self.h * 4) as usize)
        }
    }

    /// Blend `color` over every pixel by how much of it the shape covers; `distance` is the signed
    /// distance of a pixel center to the shape's edge, negative inside.
    fn blend(&mut self, bounds: [f32; 4], color: Color, distance: impl Fn(f32, f32) -> f32) {
        let (w, h) = (self.w, self.h);
        let x0 = (bounds[0].floor() as i32 - 1).max(0);
        let y0 = (bounds[1].floor() as i32 - 1).max(0);
        let x1 = (bounds[2].ceil() as i32 + 1).min(w);
        let y1 = (bounds[3].ceil() as i32 + 1).min(h);
        let pixels = self.pixels();
        for y in y0..y1 {
            for x in x0..x1 {
                let cover = (0.5 - distance(x as f32 + 0.5, y as f32 + 0.5)).clamp(0.0, 1.0);
                let a = cover * f32::from(color[3]) / 255.0;
                if a <= 0.0 {
                    continue;
                }
                let i = ((y * w + x) * 4) as usize;
                for (offset, channel) in [(0, 2), (1, 1), (2, 0)] {
                    let under = f32::from(pixels[i + offset]);
                    let over = f32::from(color[channel]);
                    pixels[i + offset] = (under + (over - under) * a).round() as u8;
                }
                pixels[i + 3] = 255;
            }
        }
    }

    /// A rounded rectangle, filled, or outlined with `stroke` pixels inside its edge.
    fn round(&mut self, r: Rect, radius: i32, color: Color, stroke: Option<f32>) {
        let (hw, hh) = (r.w as f32 / 2.0, r.h as f32 / 2.0);
        let (cx, cy) = (r.x as f32 + hw, r.y as f32 + hh);
        let radius = (radius as f32).min(hw).min(hh);
        let bounds = [
            r.x as f32,
            r.y as f32,
            (r.x + r.w) as f32,
            (r.y + r.h) as f32,
        ];
        self.blend(bounds, color, |x, y| {
            let qx = (x - cx).abs() - hw + radius;
            let qy = (y - cy).abs() - hh + radius;
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
            match stroke {
                Some(width) => (d + width / 2.0).abs() - width / 2.0,
                None => d,
            }
        });
    }

    /// A line with round ends.
    fn line(&mut self, from: (f32, f32), to: (f32, f32), width: f32, color: Color) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let length = (dx * dx + dy * dy).max(f32::EPSILON);
        let bounds = [
            from.0.min(to.0) - width,
            from.1.min(to.1) - width,
            from.0.max(to.0) + width,
            from.1.max(to.1) + width,
        ];
        self.blend(bounds, color, |x, y| {
            let t = (((x - from.0) * dx + (y - from.1) * dy) / length).clamp(0.0, 1.0);
            (x - from.0 - t * dx).hypot(y - from.1 - t * dy) - width / 2.0
        });
    }

    fn text(&mut self, fonts: &Fonts, role: Role, text: &str, r: Rect, color: Color, flags: u32) {
        let text: Vec<u16> = text.encode_utf16().collect();
        let mut rect = RECT {
            left: r.x,
            top: r.y,
            right: r.x + r.w,
            bottom: r.y + r.h,
        };
        // SAFETY: our DC and font; the length is given and the rectangle is ours.
        unsafe {
            SelectObject(self.dc, fonts.font(role));
            SetBkMode(self.dc, TRANSPARENT as _);
            SetTextColor(
                self.dc,
                u32::from(color[0]) | u32::from(color[1]) << 8 | u32::from(color[2]) << 16,
            );
            DrawTextW(
                self.dc,
                text.as_ptr(),
                text.len() as i32,
                &mut rect,
                flags | DT_NOPREFIX,
            );
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: objects this value created; the DC goes first and releases the bitmap.
        unsafe {
            DeleteDC(self.dc);
            DeleteObject(self.bitmap);
        }
    }
}

/// What changes while a prompt shows.
#[derive(Default)]
pub struct State<'a> {
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    /// Seconds each button still waits.
    pub waits: &'a [u32],
}

/// Corner radius of a window in Windows 11.
const WINDOW_RADIUS: i32 = 8;

fn draw(c: &mut Canvas, model: &PromptModel, l: &Layout, fonts: &Fonts, state: &State, dark: bool) {
    let t = if dark { &DARK } else { &LIGHT };
    let s = |v| scale(v, l.dpi);
    let line_width = s(1).max(1) as f32;
    let all = Rect {
        x: 0,
        y: 0,
        w: l.width,
        h: l.height,
    };
    c.round(all, 0, t.surface, None);
    c.round(all, s(WINDOW_RADIUS), t.edge, Some(line_width));

    // The application's mark: a dot in front of its name.
    let dot = Rect {
        x: l.caption.x,
        y: l.caption.y + (l.caption.h - s(8)) / 2,
        w: s(8),
        h: s(8),
    };
    c.round(dot, s(4), t.accent, None);
    let name = Rect {
        x: l.caption.x + s(16),
        ..l.caption
    };
    c.text(
        fonts,
        Role::Caption,
        "Endroll",
        name,
        t.text_3,
        DT_SINGLELINE | DT_VCENTER,
    );

    if state.hover == Some(Hit::Close) {
        let fill = if state.pressed == state.hover {
            t.pressed
        } else {
            t.raised_hover
        };
        c.round(l.close, s(8), fill, None);
    }
    let (cx, cy) = (
        l.close.x as f32 + l.close.w as f32 / 2.0,
        l.close.y as f32 + l.close.h as f32 / 2.0,
    );
    let arm = s(10) as f32 / 2.0;
    let cross = if state.hover == Some(Hit::Close) {
        t.text
    } else {
        t.text_2
    };
    let thin = 1.3 * l.dpi as f32 / 96.0;
    c.line((cx - arm, cy - arm), (cx + arm, cy + arm), thin, cross);
    c.line((cx - arm, cy + arm), (cx + arm, cy - arm), thin, cross);

    c.text(fonts, Role::Title, &model.title, l.title, t.text, WRAP);
    for (text, rect) in model.lines.iter().zip(&l.lines) {
        c.text(fonts, Role::Body, text, *rect, t.text_2, WRAP);
    }

    for (i, ((row, check, text), content)) in l.rows.iter().zip(&model.rows).enumerate() {
        if state.hover == Some(Hit::Row(i)) {
            c.round(*row, s(8), t.raised, None);
        }
        if content.ticked {
            c.round(*check, s(4), t.accent, None);
            let p = |x: f32, y: f32| {
                (
                    check.x as f32 + check.w as f32 * x,
                    check.y as f32 + check.h as f32 * y,
                )
            };
            let width = 2.0 * l.dpi as f32 / 96.0;
            c.line(p(0.24, 0.52), p(0.42, 0.70), width, t.on_accent);
            c.line(p(0.42, 0.70), p(0.77, 0.33), width, t.on_accent);
        } else {
            c.round(*check, s(4), t.field, None);
            c.round(*check, s(4), t.field_edge, Some(line_width));
        }
        let color = if content.ticked { t.text_2 } else { t.text };
        c.text(
            fonts,
            Role::Row,
            &content.text,
            *text,
            color,
            WRAP | DT_END_ELLIPSIS,
        );
    }
    if let Some((rect, more)) = &l.more {
        c.text(
            fonts,
            Role::Row,
            more,
            *rect,
            t.text_3,
            DT_SINGLELINE | DT_VCENTER,
        );
    }

    for (i, (button, rect)) in model.buttons.iter().zip(&l.buttons).enumerate() {
        let wait = state.waits.get(i).copied().unwrap_or(0);
        let over = wait == 0 && state.hover == Some(Hit::Button(i));
        let down = over && state.pressed == state.hover;
        let (mut fill, mut color) = match button.look {
            Look::Main if down => (Some(t.accent), t.on_accent),
            Look::Main if over => (Some(t.accent_hover), t.on_accent),
            Look::Main => (Some(t.accent), t.on_accent),
            Look::Plain if down => (Some(t.pressed), t.text),
            Look::Plain if over => (Some(t.raised_hover), t.text),
            Look::Plain => (Some(t.raised), t.text),
            Look::Quiet if down => (Some(t.pressed), t.text),
            Look::Quiet if over => (Some(t.raised_hover), t.text),
            Look::Quiet => (None, t.text_2),
        };
        if wait > 0 {
            // Disabled: toward the surface.
            fill = fill.map(|f| [f[0], f[1], f[2], f[3] / 2]);
            color = t.text_3;
        }
        if let Some(fill) = fill {
            c.round(*rect, s(10), fill, None);
        }
        c.text(
            fonts,
            Role::Button,
            &button_text(&button.text, wait),
            *rect,
            color,
            DT_SINGLELINE | DT_CENTER | DT_VCENTER | DT_END_ELLIPSIS,
        );
    }
}

/// Draw the whole prompt into a window's DC at once.
pub fn blit(dc: HDC, model: &PromptModel, l: &Layout, fonts: &Fonts, state: &State, dark: bool) {
    let Some(mut canvas) = Canvas::new(l.width, l.height) else {
        return;
    };
    draw(&mut canvas, model, l, fonts, state, dark);
    // SAFETY: both DCs are valid and the source has this size.
    unsafe { BitBlt(dc, 0, 0, l.width, l.height, canvas.dc, 0, 0, SRCCOPY) };
}

/// A prompt as pixels: rows from the top, blue, green, red, unused.
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

/// The prompt as it first appears, drawn without a window (examples and tests).
pub fn render(model: &PromptModel, dpi: u32, dark: bool, max_height: i32) -> Option<Image> {
    let fonts = Fonts::new(dpi);
    let l = layout(model, dpi, max_height, &fonts);
    let mut canvas = Canvas::new(l.width, l.height)?;
    let waits: Vec<u32> = model
        .buttons
        .iter()
        .map(|b| b.after_ms.div_ceil(1000))
        .collect();
    let state = State {
        waits: &waits,
        ..State::default()
    };
    draw(&mut canvas, model, &l, &fonts, &state, dark);
    Some(Image {
        width: l.width as u32,
        height: l.height as u32,
        bgra: canvas.pixels().to_vec(),
    })
}
