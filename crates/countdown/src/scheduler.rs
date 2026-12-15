//! Decides when the app must wake up next. Pure: no timers are armed here.
//!
//! The app sleeps until the earliest of: a timer finishing, the visible tray indicator changing
//! (label text or progress step), the finished-state blink, and (only while the window is open)
//! a one-second refresh. With nothing running there is no wakeup at all.

use crate::indicator::{self, IndicatorInput, Visual};
use crate::settings::IndicatorStyle;
use crate::timer::{Engine, TimerState};

/// Progress updates never come faster than this (spec N4: at most 4 per second).
pub const MIN_PROGRESS_INTERVAL_MS: u64 = 250;
pub const BLINK_INTERVAL_MS: u64 = 500;
pub const UI_TICK_MS: u64 = 1000;
/// Largest distance to look ahead when searching for a change (hour labels change hourly).
const LOOKAHEAD_MS: i64 = 3_700_000;

/// Milliseconds until the rendered indicator (label or visible progress step) next changes, for a
/// timer that is counting down (or up, in overtime). `None` if nothing changes before it ends.
pub fn next_icon_change_ms(
    style: &IndicatorStyle,
    input: &IndicatorInput,
    size: u32,
) -> Option<u64> {
    if !matches!(input.visual, Visual::Running | Visual::Finished) {
        return None;
    }
    let x = input.remaining_ms;
    // Quantize progress so steps are at most 4 per second.
    let steps = indicator::progress_steps(style, size)
        .min((input.total_ms / MIN_PROGRESS_INTERVAL_MS).max(1) as u32);
    let key = |remaining: i64| {
        let i = IndicatorInput {
            remaining_ms: remaining,
            ..*input
        };
        let frac = indicator::drawn_fraction(style, &i);
        (
            indicator::label(style, &i, size),
            (frac * steps as f32).floor() as u32,
        )
    };
    let here = key(x);
    let limit = if x > 0 {
        x.min(LOOKAHEAD_MS)
    } else {
        LOOKAHEAD_MS
    };
    if key(x - limit) == here {
        return None;
    }
    // Smallest d in 1..=limit with key(x - d) != here (the key only ever moves away from `here`).
    let (mut lo, mut hi) = (1i64, limit);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if key(x - mid) != here {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    Some(lo as u64)
}

pub struct WakeInputs<'a> {
    pub engine: &'a Engine,
    pub now_mono: u64,
    pub style: &'a IndicatorStyle,
    pub icon_size: u32,
    /// Indicator input for the timer shown in the tray (if any).
    pub active: Option<IndicatorInput>,
    /// Finished indicator currently blinking.
    pub blinking: bool,
    pub window_visible: bool,
}

/// Delay in ms until the next required wakeup, if any.
pub fn next_wakeup_ms(w: &WakeInputs) -> Option<u64> {
    let mut best: Option<u64> = None;
    let mut consider = |d: u64| best = Some(best.map_or(d, |b| b.min(d)));
    if let Some(deadline) = w.engine.next_deadline() {
        consider(deadline.saturating_sub(w.now_mono));
    }
    if let Some(input) = &w.active {
        let counting = match w.engine.active().map(|t| t.state) {
            Some(TimerState::Running { .. }) => true,
            Some(TimerState::Finished { .. }) => w.engine.active().is_some_and(|t| t.spec.overtime),
            _ => false,
        };
        if counting && let Some(d) = next_icon_change_ms(w.style, input, w.icon_size) {
            consider(d);
        }
    }
    if w.blinking {
        consider(BLINK_INTERVAL_MS);
    }
    if w.window_visible && (w.engine.any_running() || w.blinking) {
        consider(UI_TICK_MS);
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::indicator::{Content, ProgressStyle, TimeFormat};
    use crate::timer::{Clock, ManualClock, TimerCommand};

    fn input(ms: i64, total: u64) -> IndicatorInput {
        IndicatorInput {
            visual: Visual::Running,
            remaining_ms: ms,
            total_ms: total,
            blink_on: true,
        }
    }

    #[test]
    fn minute_label_changes_on_minute_boundary() {
        let s = IndicatorStyle {
            style: ProgressStyle::BarHorizontal,
            ..Default::default()
        };
        // Progress steps are fine-grained so the label boundary may not be next; check label-only.
        let s = IndicatorStyle {
            content: Content::Time,
            ..s
        };
        let d = next_icon_change_ms(&s, &input(25 * 60_000, 25 * 60_000), 16).unwrap();
        assert!((1..=60_000).contains(&d));
        // Just after the first boundary the label flips from "25" to "24" exactly at 24:00.
        let at = next_icon_change_ms(
            &IndicatorStyle {
                content: Content::Time,
                ..s.clone()
            },
            &input(24 * 60_000 + 500, 25 * 60_000),
            16,
        )
        .unwrap();
        assert!(at <= 500 + 1, "label flips at 24:00, got {at}");
    }

    #[test]
    fn last_minute_updates_every_second() {
        let s = IndicatorStyle {
            content: Content::Time,
            ..Default::default()
        };
        let d = next_icon_change_ms(&s, &input(30_500, 600_000), 16).unwrap();
        assert!(
            d <= 500 + 1,
            "expected the 30 s label to flip within 500 ms, got {d}"
        );
    }

    #[test]
    fn progress_steps_never_faster_than_four_per_second() {
        let s = IndicatorStyle {
            content: Content::None,
            ..Default::default()
        };
        // A 10 s timer would need >100 steps at 32 px; they are capped at 4/s.
        let d = next_icon_change_ms(&s, &input(5_000, 10_000), 32).unwrap();
        assert!(d >= 1);
        let mut t = 5_000i64;
        let mut changes = 0;
        while t > 0 {
            let d = next_icon_change_ms(&s, &input(t, 10_000), 32);
            match d {
                Some(d) => {
                    t -= d as i64;
                    changes += 1;
                }
                None => break,
            }
        }
        assert!(changes <= 5 * 4 + 1, "changes in 5 s: {changes}");
    }

    #[test]
    fn hour_label_boundaries() {
        let s = IndicatorStyle {
            content: Content::Time,
            time_format: TimeFormat::Compact,
            ..Default::default()
        };
        let d = next_icon_change_ms(&s, &input(5 * 3_600_000, 5 * 3_600_000), 16).unwrap();
        assert!(d <= 3_600_000 + 1);
    }

    #[test]
    fn idle_and_paused_never_wake() {
        let s = IndicatorStyle::default();
        for v in [Visual::Idle, Visual::Paused] {
            assert_eq!(
                next_icon_change_ms(
                    &s,
                    &IndicatorInput {
                        visual: v,
                        ..input(1000, 2000)
                    },
                    16
                ),
                None
            );
        }
    }

    #[test]
    fn engine_without_running_timers_has_no_wakeup() {
        let clock = ManualClock::new(0, 0);
        let mut e = Engine::new(&clock);
        let id = e.add("a", 60_000);
        let style = IndicatorStyle::default();
        let wake = |e: &Engine, window_visible: bool, active: Option<IndicatorInput>| {
            next_wakeup_ms(&WakeInputs {
                engine: e,
                now_mono: clock.mono_ms(),
                style: &style,
                icon_size: 16,
                active,
                blinking: false,
                window_visible,
            })
        };
        assert_eq!(wake(&e, false, None), None);
        assert_eq!(
            wake(&e, true, None),
            None,
            "window open but nothing running"
        );
        e.command(id, TimerCommand::Start, clock.mono_ms());
        let active = Some(input(60_000, 60_000));
        let d = wake(&e, false, active).unwrap();
        assert!(d <= 60_000);
        let with_ui = wake(&e, true, active).unwrap();
        assert!(with_ui <= 1000);
    }

    #[test]
    fn finish_deadline_is_exact() {
        let clock = ManualClock::new(100, 0);
        let mut e = Engine::new(&clock);
        let id = e.add("a", 5_000);
        e.command(id, TimerCommand::Start, clock.mono_ms());
        clock.advance(1_234);
        let style = IndicatorStyle {
            content: Content::None,
            ..Default::default()
        };
        let wake = next_wakeup_ms(&WakeInputs {
            engine: &e,
            now_mono: clock.mono_ms(),
            style: &style,
            icon_size: 16,
            active: None,
            blinking: false,
            window_visible: false,
        });
        assert_eq!(wake, Some(5_000 - 1_234));
    }
}
