//! Where the parts of a prompt go, in pixels of the monitor's DPI. Pure: text is measured by the
//! caller.

use super::{Look, PromptModel};

/// Sizes at 96 DPI.
const WIDTH: i32 = 420;
const PAD: i32 = 20;
const HEAD: i32 = 28;
const BUTTON_HEIGHT: i32 = 32;
const BUTTON_MIN: i32 = 84;
const GAP: i32 = 8;
const ROW_MIN: i32 = 30;
const MORE_HEIGHT: i32 = 24;
pub const CHECK: i32 = 16;

/// The text styles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Caption,
    Title,
    Body,
    Row,
    Button,
}

impl Role {
    pub const ALL: [Role; 5] = [
        Role::Caption,
        Role::Title,
        Role::Body,
        Role::Row,
        Role::Button,
    ];

    /// Height at 96 DPI, and whether it is semibold.
    pub fn font(self) -> (i32, bool) {
        match self {
            Role::Caption => (12, false),
            Role::Title => (17, true),
            Role::Body => (14, false),
            Role::Row => (13, false),
            Role::Button => (13, true),
        }
    }
}

pub trait Measure {
    /// Width and height of `text`; wrapped within `width`, or on one line without it.
    fn measure(&self, role: Role, text: &str, width: Option<i32>) -> (i32, i32);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Close,
    Row(usize),
    Button(usize),
}

#[derive(Debug, Default)]
pub struct Layout {
    pub dpi: u32,
    pub width: i32,
    pub height: i32,
    pub caption: Rect,
    pub title: Rect,
    pub close: Rect,
    pub lines: Vec<Rect>,
    /// The rows that fit: the whole row, its box and its text.
    pub rows: Vec<(Rect, Rect, Rect)>,
    /// "and 3 more" for the rows that do not fit.
    pub more: Option<(Rect, String)>,
    /// By the index of the button in the model.
    pub buttons: Vec<Rect>,
}

impl Layout {
    pub fn hit(&self, x: i32, y: i32) -> Option<Hit> {
        if self.close.contains(x, y) {
            return Some(Hit::Close);
        }
        if let Some(i) = self.buttons.iter().position(|b| b.contains(x, y)) {
            return Some(Hit::Button(i));
        }
        let row = self.rows.iter().position(|r| r.0.contains(x, y))?;
        Some(Hit::Row(row))
    }
}

pub fn scale(value: i32, dpi: u32) -> i32 {
    (value * dpi as i32 + 48) / 96
}

/// The text of a button, with the seconds it still waits.
pub fn button_text(text: &str, seconds_left: u32) -> String {
    if seconds_left == 0 {
        text.to_string()
    } else {
        format!("{text} ({seconds_left})")
    }
}

/// `max_height` is what the monitor leaves; rows that would not fit are counted instead.
pub fn layout(model: &PromptModel, dpi: u32, max_height: i32, text: &dyn Measure) -> Layout {
    let s = |v| scale(v, dpi);
    let (width, pad) = (s(WIDTH), s(PAD));
    let inner = width - 2 * pad;
    let mut l = Layout {
        dpi,
        width,
        ..Layout::default()
    };
    let head = s(HEAD);
    l.close = Rect {
        x: width - head - s(10),
        y: s(10),
        w: head,
        h: head,
    };
    l.caption = Rect {
        x: pad,
        y: l.close.y,
        w: l.close.x - pad,
        h: head,
    };
    let mut y = l.close.y + head + s(4);
    let h = text.measure(Role::Title, &model.title, Some(inner)).1;
    l.title = Rect {
        x: pad,
        y,
        w: inner,
        h,
    };
    y += h + s(2);
    for line in &model.lines {
        y += s(6);
        let h = text.measure(Role::Body, line, Some(inner)).1;
        l.lines.push(Rect {
            x: pad,
            y,
            w: inner,
            h,
        });
        y += h;
    }

    let (buttons, buttons_height) = buttons(model, dpi, inner, text);
    let tail = if model.buttons.is_empty() {
        s(PAD)
    } else {
        s(18) + buttons_height + s(16)
    };

    if !model.rows.is_empty() {
        y += s(12);
        let (check, gap) = (s(CHECK), s(10));
        let text_width = inner - check - gap;
        let two_lines = 2 * text.measure(Role::Row, "Ag", None).1;
        let heights: Vec<i32> = model
            .rows
            .iter()
            .map(|r| {
                let h = text.measure(Role::Row, &r.text, Some(text_width)).1;
                (h.min(two_lines) + s(10)).max(s(ROW_MIN))
            })
            .collect();
        let budget = max_height - y - tail;
        let fits = if heights.iter().sum::<i32>() <= budget {
            heights.len()
        } else {
            let mut used = s(MORE_HEIGHT);
            heights
                .iter()
                .take_while(|h| {
                    used += **h;
                    used <= budget
                })
                .count()
        };
        for h in heights.iter().take(fits).copied() {
            let text_height = h - s(10);
            let line = two_lines / 2;
            let row = Rect {
                x: pad - s(6),
                y,
                w: inner + s(12),
                h,
            };
            let text_rect = Rect {
                x: pad + check + gap,
                y: y + (h - text_height.min(two_lines)) / 2,
                w: text_width,
                h: text_height,
            };
            // The box sits beside the first line.
            let box_rect = Rect {
                x: pad,
                y: text_rect.y + (line - check) / 2,
                w: check,
                h: check,
            };
            l.rows.push((row, box_rect, text_rect));
            y += h;
        }
        let hidden = heights.len() - fits;
        if hidden > 0 {
            let rect = Rect {
                x: pad + check + gap,
                y,
                w: text_width,
                h: s(MORE_HEIGHT),
            };
            l.more = Some((rect, format!("and {hidden} more")));
            y += rect.h;
        }
    }

    let top = if model.buttons.is_empty() {
        y
    } else {
        y + s(18)
    };
    l.buttons = buttons
        .into_iter()
        .map(|r| Rect {
            x: r.x + pad,
            y: r.y + top,
            ..r
        })
        .collect();
    l.height = y + tail;
    l
}

/// The buttons relative to the content's left edge: the filled ones at the right with the main one
/// last, the quiet ones at the left, on a line of their own when they do not fit beside them.
fn buttons(model: &PromptModel, dpi: u32, inner: i32, text: &dyn Measure) -> (Vec<Rect>, i32) {
    let s = |v| scale(v, dpi);
    let (height, gap) = (s(BUTTON_HEIGHT), s(GAP));
    let widths: Vec<i32> = model
        .buttons
        .iter()
        .map(|b| {
            // Room for the countdown from the start, so that nothing moves while it runs.
            let label = button_text(&b.text, b.after_ms.div_ceil(1000));
            let w = text.measure(Role::Button, &label, None).0;
            match b.look {
                Look::Quiet => w + s(16),
                _ => (w + s(28)).max(s(BUTTON_MIN)),
            }
            .min(inner)
        })
        .collect();
    let quiet = |i: &usize| model.buttons[*i].look == Look::Quiet;
    let (quiet, mut filled): (Vec<usize>, Vec<usize>) = (0..widths.len()).partition(quiet);
    filled.sort_by_key(|&i| model.buttons[i].look == Look::Main);

    // Greedy lines of indexes.
    let wrap = |items: &[usize]| {
        let mut lines: Vec<(Vec<usize>, i32)> = Vec::new();
        for &i in items {
            match lines.last_mut() {
                Some((line, used)) if *used + gap + widths[i] <= inner => {
                    line.push(i);
                    *used += gap + widths[i];
                }
                _ => lines.push((vec![i], widths[i])),
            }
        }
        lines
    };
    let filled = wrap(&filled);
    let quiet = wrap(&quiet);
    let beside = match (&filled[..], &quiet[..]) {
        ([(_, f)], [(_, q)]) => f + gap + q <= inner,
        _ => false,
    };

    let mut rects = vec![Rect::default(); widths.len()];
    let mut y = 0;
    let mut place = |line: &[usize], mut x: i32, y: i32| {
        for &i in line {
            rects[i] = Rect {
                x,
                y,
                w: widths[i],
                h: height,
            };
            x += widths[i] + gap;
        }
    };
    for (line, used) in &filled {
        place(line, inner - used, y);
        y += height + gap;
    }
    if beside {
        y = 0;
    }
    for (line, _) in &quiet {
        // Its text, not its hover surface, lines up with the content.
        place(line, -s(8), y);
        y += height + gap;
    }
    let bottom = rects.iter().map(|r| r.y + r.h).max().unwrap_or(0);
    (rects, bottom)
}

#[cfg(test)]
mod tests {
    use super::super::{Button, Kind, Row};
    use super::*;

    /// Half the font's height per character, lines of 1.4 heights.
    struct Fake(u32);

    impl Measure for Fake {
        fn measure(&self, role: Role, text: &str, width: Option<i32>) -> (i32, i32) {
            let px = scale(role.font().0, self.0);
            let full = text.chars().count() as i32 * px / 2;
            let line = px * 7 / 5;
            match width {
                Some(w) => (full.min(w), line * ((full + w - 1) / w).max(1)),
                None => (full, line),
            }
        }
    }

    fn button(text: &str, look: Look) -> Button {
        Button {
            id: 1,
            text: text.into(),
            look,
            after_ms: 0,
        }
    }

    fn model(rows: usize, buttons: Vec<Button>) -> PromptModel {
        PromptModel {
            id: 1,
            kind: Kind::Break,
            title: "Time for a break".into(),
            lines: vec!["You worked for 50 minutes. ".repeat(6)],
            rows: (0..rows)
                .map(|i| Row {
                    id: i as i64,
                    text: format!("Goal number {i}"),
                    ticked: false,
                })
                .collect(),
            buttons,
        }
    }

    fn check(l: &Layout, max_height: i32) {
        assert!(l.height <= max_height, "{} > {max_height}", l.height);
        let all = l
            .lines
            .iter()
            .copied()
            .chain([l.title, l.close, l.caption])
            .chain(l.rows.iter().map(|r| r.0))
            .chain(l.more.as_ref().map(|m| m.0))
            .chain(l.buttons.iter().copied());
        for r in all {
            assert!(r.x >= 0 && r.x + r.w <= l.width, "{r:?}");
            assert!(r.y >= 0 && r.y + r.h <= l.height, "{r:?}");
        }
        for (i, a) in l.buttons.iter().enumerate() {
            for b in &l.buttons[i + 1..] {
                let apart = a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y;
                assert!(apart || b.y + b.h <= a.y, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn prompt_layout_holds_at_100_150_and_200_percent() {
        let buttons = vec![
            button("Okay", Look::Main),
            button("10 more minutes", Look::Plain),
            button("Skip this one", Look::Quiet),
        ];
        for (dpi, width) in [(96, 420), (144, 630), (192, 840)] {
            let max = scale(760, dpi);
            let l = layout(&model(3, buttons.clone()), dpi, max, &Fake(dpi));
            assert_eq!((l.width, l.rows.len(), l.more.is_none()), (width, 3, true));
            assert_eq!(l.buttons[0].h, scale(32, dpi));
            check(&l, max);
            // The main button is the rightmost, the quiet one at the left on the same line.
            assert_eq!(l.buttons[0].x + l.buttons[0].w, width - scale(20, dpi));
            assert!(l.buttons[2].x < l.buttons[1].x);
            assert_eq!(l.buttons[2].y, l.buttons[0].y);
        }
    }

    #[test]
    fn prompt_layout_counts_the_goals_that_do_not_fit() {
        for dpi in [96, 144, 192] {
            let max = scale(560, dpi);
            let l = layout(
                &model(20, vec![button("Okay", Look::Main)]),
                dpi,
                max,
                &Fake(dpi),
            );
            check(&l, max);
            let (_, more) = l.more.as_ref().unwrap();
            assert_eq!(*more, format!("and {} more", 20 - l.rows.len()));
            assert!(l.rows.len() >= 5);
            assert!(!more.contains('\u{2014}'));
            let all = layout(&model(20, Vec::new()), dpi, scale(1200, dpi), &Fake(dpi));
            assert_eq!(all.rows.len(), 20);
        }
    }

    #[test]
    fn prompt_layout_wraps_long_buttons_and_finds_what_is_under_the_pointer() {
        let buttons = vec![
            button("Allow this application for five minutes", Look::Plain),
            button("Allow it for the rest of the session", Look::Plain),
            button("Go back to work", Look::Main),
            button("Not now", Look::Quiet),
        ];
        let l = layout(&model(1, buttons), 96, 800, &Fake(96));
        check(&l, 800);
        assert!(l.buttons[1].y > l.buttons[0].y);
        for (i, b) in l.buttons.iter().enumerate() {
            assert_eq!(l.hit(b.x + 1, b.y + 1), Some(Hit::Button(i)));
        }
        assert_eq!(l.hit(l.close.x + 1, l.close.y + 1), Some(Hit::Close));
        assert_eq!(
            l.hit(l.rows[0].0.x + 1, l.rows[0].0.y + 1),
            Some(Hit::Row(0))
        );
        assert_eq!(l.hit(2, 2), None);
    }

    #[test]
    fn prompt_button_text_counts_down_and_keeps_its_width() {
        assert_eq!(button_text("Allow", 5), "Allow (5)");
        assert_eq!(button_text("Allow", 0), "Allow");
        let mut waits = button("Allow for five minutes", Look::Plain);
        waits.after_ms = 5_000;
        let with = layout(&model(0, vec![waits]), 96, 800, &Fake(96));
        let without = button("Allow for five minutes", Look::Plain);
        let without = layout(&model(0, vec![without]), 96, 800, &Fake(96));
        assert!(with.buttons[0].w > without.buttons[0].w);
    }
}
