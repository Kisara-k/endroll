//! Color math: OKLab/OKLCH <-> sRGB, gamut mapping, compositing, WCAG 2 contrast, deltaE OK.
//! Formulas and their sources are listed in `python/theme_kit/color.py`.

/// sRGB, gamma-encoded, 0..1.
pub type Rgb = [f64; 3];

/// An 8-bit sRGB color with optional alpha (0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: f64,
}

pub const BLACK: Rgba = Rgba::opaque(0, 0, 0);
pub const WHITE: Rgba = Rgba::opaque(255, 255, 255);

impl Rgba {
    pub const fn opaque(r: u8, g: u8, b: u8) -> Rgba {
        Rgba { r, g, b, a: 1.0 }
    }

    pub fn with_alpha(self, a: f64) -> Rgba {
        Rgba { a, ..self }
    }

    pub fn rgb(self) -> Rgb {
        [self.r, self.g, self.b].map(|c| f64::from(c) / 255.0)
    }

    pub fn hex(self) -> String {
        let base = format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b);
        if self.a >= 1.0 { base } else { format!("{base}{:02x}", (self.a * 255.0).round_ties_even() as u8) }
    }
}

/// `#rrggbb` or `#rrggbbaa`; None for anything else.
pub fn parse_hex(value: &str) -> Option<Rgba> {
    let v = value.trim().trim_start_matches('#');
    if !matches!(v.len(), 6 | 8) || !v.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&v[i..i + 2], 16).ok();
    let a = if v.len() == 8 { f64::from(byte(6)?) / 255.0 } else { 1.0 };
    Some(Rgba { r: byte(0)?, g: byte(2)?, b: byte(4)?, a })
}

pub fn to_8bit(rgb: Rgb) -> Rgba {
    // `as u8` clamps to 0..=255
    let [r, g, b] = rgb.map(|c| (c * 255.0).round_ties_even() as u8);
    Rgba::opaque(r, g, b)
}

// sRGB transfer
pub fn to_linear(c: f64) -> f64 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

pub fn from_linear(c: f64) -> f64 {
    if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

// OKLab
#[allow(clippy::excessive_precision)]
pub fn srgb_to_oklab(rgb: Rgb) -> [f64; 3] {
    let [r, g, b] = rgb.map(to_linear);
    let [l, m, s] = [
        0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b,
        0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b,
        0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b,
    ]
    .map(|x| x.abs().powf(1.0 / 3.0).copysign(x));
    [
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
    ]
}

pub fn oklab_to_linear([l, a, b]: [f64; 3]) -> Rgb {
    let l_ = (l + 0.3963377774 * a + 0.2158037573 * b).powf(3.0);
    let m_ = (l - 0.1055613458 * a - 0.0638541728 * b).powf(3.0);
    let s_ = (l - 0.0894841775 * a - 1.2914855480 * b).powf(3.0);
    [
        4.0767416621 * l_ - 3.3077115913 * m_ + 0.2309699292 * s_,
        -1.2684380046 * l_ + 2.6097574011 * m_ - 0.3413193965 * s_,
        -0.0041960863 * l_ - 0.7034186147 * m_ + 1.7076147010 * s_,
    ]
}

pub fn oklab_to_srgb(lab: [f64; 3]) -> Rgb {
    oklab_to_linear(lab).map(|c| if c >= 0.0 { from_linear(c) } else { -from_linear(-c) })
}

pub fn srgb_to_oklch(rgb: Rgb) -> [f64; 3] {
    let [l, a, b] = srgb_to_oklab(rgb);
    let c = a.hypot(b);
    let h = if c > 1e-6 { b.atan2(a).to_degrees().rem_euclid(360.0) } else { 0.0 };
    [l, c, h]
}

pub fn oklch_to_oklab([l, c, h]: [f64; 3]) -> [f64; 3] {
    let h = h.to_radians();
    [l, c * h.cos(), c * h.sin()]
}

fn in_gamut(rgb: Rgb) -> bool {
    const EPS: f64 = 1e-6;
    rgb.iter().all(|c| (-EPS..=1.0 + EPS).contains(c))
}

/// OKLCH to 8-bit sRGB, reducing chroma at constant L and h until in gamut.
pub fn oklch_to_rgb(l: f64, c: f64, h: f64) -> Rgba {
    let l = l.clamp(0.0, 1.0);
    let at = |c: f64| oklab_to_srgb(oklch_to_oklab([l, c, h]));
    let mut rgb = at(c);
    if !in_gamut(rgb) {
        let (mut lo, mut hi) = (0.0, c);
        for _ in 0..24 {
            let mid = (lo + hi) / 2.0;
            if in_gamut(at(mid)) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        rgb = at(lo);
    }
    to_8bit(rgb.map(|x| x.clamp(0.0, 1.0)))
}

pub fn oklch_of(color: Rgba) -> [f64; 3] {
    srgb_to_oklch(color.rgb())
}

// Compositing and contrast
/// Source-over composite of `fg` (with alpha) on an opaque `bg`, in gamma-encoded sRGB as browsers do.
pub fn over(fg: Rgba, bg: Rgba) -> Rgba {
    let (f, b, a) = (fg.rgb(), bg.rgb(), fg.a);
    to_8bit(std::array::from_fn(|i| f[i] * a + b[i] * (1.0 - a)))
}

pub fn luminance(color: Rgba) -> f64 {
    let [r, g, b] = color.rgb().map(to_linear);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

pub fn contrast(a: Rgba, b: Rgba) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

pub fn delta_e_ok(a: Rgba, b: Rgba) -> f64 {
    let (a, b) = (srgb_to_oklab(a.rgb()), srgb_to_oklab(b.rgb()));
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}
