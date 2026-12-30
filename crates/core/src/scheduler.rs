//! The capture scheduler: turns input and window events into capture times.
//!
//! A pure state machine over a millisecond clock supplied by the caller, so it can be tested
//! without Windows. The caller feeds events with [`Scheduler::on_event`], sleeps until
//! [`Scheduler::next_deadline`] and then calls [`Scheduler::poll`].
//!
//! Three slots hold at most one pending capture each:
//!
//! * discrete: clicks, drags, action keys, shortcuts, per-key requests, foreground changes;
//! * typing: grouped typing in the typing-pause keyboard mode;
//! * scroll: a scrolling session.
//!
//! A slot wants to fire `delay` after the latest event that touched it (debounce) but never
//! later than `cap` after it was armed or last fired, so a continuous stream still produces
//! captures. A discrete input arriving while typing is pending captures immediately: the
//! screen still shows the typed text, which the click or Enter may be about to remove.

use serde::{Deserialize, Serialize};

use crate::settings::{KeyboardMode, Settings};

/// Periodic captures stop after this long without any input.
pub const PERIODIC_IDLE_CUTOFF_MS: u64 = 5 * 60 * 1000;

/// What caused a stored screenshot.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    Click,
    Drag,
    /// During continuous scrolling.
    Scroll,
    /// Final position after scrolling stopped.
    ScrollEnd,
    /// Typing stopped.
    TypingPause,
    /// Typing still continuing (maximum interval reached).
    Typing,
    /// Per-key mode.
    Key,
    ActionKey,
    Shortcut,
    /// Foreground window changed.
    Window,
    /// No input, user present.
    Periodic,
    /// Recording continued after pause, lock or sleep.
    Resume,
    /// Asked for by the user (tray, viewer).
    Manual,
    /// A watched window changed.
    Watch,
}

impl Trigger {
    pub fn as_str(self) -> &'static str {
        match self {
            Trigger::Click => "click",
            Trigger::Drag => "drag",
            Trigger::Scroll => "scroll",
            Trigger::ScrollEnd => "scroll_end",
            Trigger::TypingPause => "typing_pause",
            Trigger::Typing => "typing",
            Trigger::Key => "key",
            Trigger::ActionKey => "action_key",
            Trigger::Shortcut => "shortcut",
            Trigger::Window => "window",
            Trigger::Periodic => "periodic",
            Trigger::Resume => "resume",
            Trigger::Manual => "manual",
            Trigger::Watch => "watch",
        }
    }

    /// Triggers caused directly by the user rank above their consequences when requests merge.
    fn is_input(self) -> bool {
        !matches!(self, Trigger::Window | Trigger::Resume | Trigger::Periodic)
    }
}

/// An already classified event. Carries no key codes or coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Click,
    Drag,
    Scroll,
    /// A letter, digit, punctuation, Space, Backspace or Delete without Ctrl, Alt or Win.
    TypingKey,
    /// Enter, Tab, Escape, arrows, paging, function keys and similar.
    ActionKey,
    /// A non-modifier key pressed with Ctrl, Alt or Win.
    Shortcut,
    Foreground,
    Resume,
    /// A mouse button went down: nothing to capture yet, but pending typing is captured now,
    /// before the click can change the screen.
    PointerDown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SchedConfig {
    pub keyboard_mode: KeyboardMode,
    pub typing_pause: u64,
    pub typing_max_interval: u64,
    pub click_delay: u64,
    pub key_delay: u64,
    pub window_delay: u64,
    pub scroll_interval: u64,
    pub scroll_settle: u64,
    pub max_coalesce: u64,
    /// 0 disables periodic captures.
    pub periodic_interval: u64,
}

impl From<&Settings> for SchedConfig {
    fn from(s: &Settings) -> Self {
        Self {
            keyboard_mode: s.keyboard_mode,
            typing_pause: s.typing_pause_ms as u64,
            typing_max_interval: s.typing_max_interval_ms as u64,
            click_delay: s.click_delay_ms as u64,
            key_delay: s.key_delay_ms as u64,
            window_delay: s.window_delay_ms as u64,
            scroll_interval: s.scroll_interval_ms as u64,
            scroll_settle: s.scroll_settle_ms as u64,
            max_coalesce: s.max_coalesce_ms as u64,
            periodic_interval: s.periodic_interval_s as u64 * 1000,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Slot {
    /// When the slot was armed or last fired by its cap.
    first: u64,
    /// When the slot wants to fire: latest event plus its delay.
    want: u64,
    /// Longest wait after `first`.
    cap: u64,
    on_want: Trigger,
    on_cap: Trigger,
}

impl Slot {
    fn due(&self) -> u64 {
        self.want.min(self.first + self.cap)
    }
}

/// Fire a due slot. Returns the trigger and whether the slot stays armed.
fn fire(slot: &mut Option<Slot>, now: u64) -> Option<Trigger> {
    let s = slot.as_mut()?;
    if s.due() > now {
        return None;
    }
    if s.want <= now {
        let t = s.on_want;
        *slot = None;
        Some(t)
    } else {
        s.first = now;
        Some(s.on_cap)
    }
}

#[derive(Debug)]
pub struct Scheduler {
    cfg: SchedConfig,
    discrete: Option<Slot>,
    typing: Option<Slot>,
    scroll: Option<Slot>,
    last_input: Option<u64>,
    last_capture: u64,
}

impl Scheduler {
    pub fn new(cfg: SchedConfig) -> Self {
        Self {
            cfg,
            discrete: None,
            typing: None,
            scroll: None,
            last_input: None,
            last_capture: 0,
        }
    }

    /// Apply new settings. Pending captures keep the timing they were armed with.
    pub fn set_config(&mut self, cfg: SchedConfig) {
        self.cfg = cfg;
        if cfg.keyboard_mode != KeyboardMode::TypingPause {
            self.typing = None;
        }
    }

    /// Forget everything pending (pause, lock, sleep). Periodic captures count from `now`
    /// and wait for the next input.
    pub fn clear(&mut self, now: u64) {
        self.discrete = None;
        self.typing = None;
        self.scroll = None;
        self.last_input = None;
        self.last_capture = now;
    }

    /// Feed one event. Returns a trigger when a capture must be taken right now.
    pub fn on_event(&mut self, ev: Event, now: u64) -> Option<Trigger> {
        if !matches!(ev, Event::Foreground) {
            // Resume counts as presence: the user just unlocked or un-paused.
            self.last_input = Some(now);
        }
        match ev {
            Event::PointerDown => {
                let flush = self.typing.take().map(|_| Trigger::TypingPause);
                if flush.is_some() {
                    self.last_capture = now;
                }
                flush
            }
            Event::Click => self.discrete_input(Trigger::Click, self.cfg.click_delay, now),
            Event::Drag => self.discrete_input(Trigger::Drag, self.cfg.click_delay, now),
            Event::ActionKey => self.discrete_input(Trigger::ActionKey, self.cfg.key_delay, now),
            Event::Shortcut => self.discrete_input(Trigger::Shortcut, self.cfg.key_delay, now),
            Event::Foreground => {
                self.request(Trigger::Window, self.cfg.window_delay, now);
                None
            }
            Event::Resume => {
                self.request(Trigger::Resume, self.cfg.window_delay, now);
                None
            }
            Event::Scroll => {
                let want = now + self.cfg.scroll_settle;
                match &mut self.scroll {
                    Some(s) => s.want = want,
                    None => {
                        self.scroll = Some(Slot {
                            first: now,
                            want,
                            cap: self.cfg.scroll_interval,
                            on_want: Trigger::ScrollEnd,
                            on_cap: Trigger::Scroll,
                        })
                    }
                }
                None
            }
            Event::TypingKey => {
                match self.cfg.keyboard_mode {
                    KeyboardMode::TypingPause => {
                        let want = now + self.cfg.typing_pause;
                        match &mut self.typing {
                            Some(s) => s.want = want,
                            None => {
                                self.typing = Some(Slot {
                                    first: now,
                                    want,
                                    cap: self.cfg.typing_max_interval,
                                    on_want: Trigger::TypingPause,
                                    on_cap: Trigger::Typing,
                                })
                            }
                        }
                    }
                    KeyboardMode::EveryKey => self.request(Trigger::Key, self.cfg.key_delay, now),
                    KeyboardMode::ActionKeys => {}
                }
                None
            }
        }
    }

    /// A click, drag, action key or shortcut: capture pending typing first, then request.
    fn discrete_input(&mut self, trigger: Trigger, delay: u64, now: u64) -> Option<Trigger> {
        let flush = self.typing.take().map(|_| Trigger::TypingPause);
        if flush.is_some() {
            self.last_capture = now;
        }
        self.request(trigger, delay, now);
        flush
    }

    fn request(&mut self, trigger: Trigger, delay: u64, now: u64) {
        let want = now + delay;
        match &mut self.discrete {
            Some(s) => {
                s.want = s.want.max(want);
                s.cap = s.cap.max(delay);
                if trigger.is_input() || !s.on_want.is_input() {
                    s.on_want = trigger;
                    s.on_cap = trigger;
                }
            }
            None => {
                self.discrete = Some(Slot {
                    first: now,
                    want,
                    cap: self.cfg.max_coalesce.max(delay),
                    on_want: trigger,
                    on_cap: trigger,
                })
            }
        }
    }

    fn periodic_due(&self) -> Option<u64> {
        if self.cfg.periodic_interval == 0 {
            return None;
        }
        let last_input = self.last_input?;
        let due = self.last_capture + self.cfg.periodic_interval;
        (due <= last_input + PERIODIC_IDLE_CUTOFF_MS).then_some(due)
    }

    /// The next time [`poll`](Self::poll) has something to do, or `None` to wait for events.
    pub fn next_deadline(&self) -> Option<u64> {
        [
            self.discrete.map(|s| s.due()),
            self.typing.map(|s| s.due()),
            self.scroll.map(|s| s.due()),
            self.periodic_due(),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Returns the trigger of a capture due at `now`. Slots due together share one capture.
    pub fn poll(&mut self, now: u64) -> Option<Trigger> {
        let mut fired = fire(&mut self.discrete, now);
        for slot in [&mut self.typing, &mut self.scroll] {
            let t = fire(slot, now);
            fired = fired.or(t);
        }
        if fired.is_none() && self.periodic_due().is_some_and(|due| due <= now) {
            fired = Some(Trigger::Periodic);
        }
        if fired.is_some() {
            self.last_capture = now;
        }
        fired
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Event::*;

    fn cfg() -> SchedConfig {
        SchedConfig {
            periodic_interval: 0,
            ..SchedConfig::from(&Settings::default())
        }
    }

    /// Replay events and fire every deadline at its exact time, until `until`.
    fn run(cfg: SchedConfig, events: &[(u64, Event)], until: u64) -> Vec<(u64, Trigger)> {
        let mut s = Scheduler::new(cfg);
        let mut out = Vec::new();
        let drain = |s: &mut Scheduler, limit: u64, out: &mut Vec<(u64, Trigger)>| {
            while let Some(d) = s.next_deadline().filter(|d| *d <= limit) {
                match s.poll(d) {
                    Some(t) => out.push((d, t)),
                    None => panic!("deadline {d} without a capture"),
                }
            }
        };
        for &(t, ev) in events {
            drain(&mut s, t.saturating_sub(1), &mut out);
            if let Some(tr) = s.on_event(ev, t) {
                out.push((t, tr));
            }
        }
        drain(&mut s, until, &mut out);
        out
    }

    fn every(step: u64, from: u64, to: u64, ev: Event) -> Vec<(u64, Event)> {
        (from..=to)
            .step_by(step as usize)
            .map(|t| (t, ev))
            .collect()
    }

    #[test]
    fn click_is_captured_after_its_delay() {
        assert_eq!(
            run(cfg(), &[(1000, Click)], 10_000),
            vec![(1400, Trigger::Click)]
        );
    }

    #[test]
    fn nothing_is_scheduled_without_events() {
        let s = Scheduler::new(cfg());
        assert_eq!(s.next_deadline(), None);
    }

    #[test]
    fn double_click_gives_one_capture_after_the_second_click() {
        assert_eq!(
            run(cfg(), &[(0, Click), (200, Click)], 10_000),
            vec![(600, Trigger::Click)]
        );
    }

    #[test]
    fn drag_is_captured_after_release() {
        assert_eq!(
            run(cfg(), &[(500, Drag)], 10_000),
            vec![(900, Trigger::Drag)]
        );
    }

    #[test]
    fn a_stream_of_clicks_still_captures_about_once_per_coalesce_window() {
        let out = run(cfg(), &every(100, 0, 3000, Click), 10_000);
        let times: Vec<u64> = out.iter().map(|c| c.0).collect();
        assert_eq!(times, vec![1000, 2000, 3000, 3400]);
    }

    #[test]
    fn foreground_change_after_a_click_merges_and_keeps_the_click_label() {
        assert_eq!(
            run(cfg(), &[(0, Click), (80, Foreground)], 10_000),
            vec![(680, Trigger::Click)]
        );
    }

    #[test]
    fn foreground_change_alone_is_a_window_capture() {
        assert_eq!(
            run(cfg(), &[(0, Foreground)], 10_000),
            vec![(600, Trigger::Window)]
        );
    }

    #[test]
    fn scrolling_is_throttled_and_the_final_position_is_captured() {
        let out = run(cfg(), &every(50, 0, 2000, Scroll), 10_000);
        assert_eq!(
            out,
            vec![
                (500, Trigger::Scroll),
                (1000, Trigger::Scroll),
                (1500, Trigger::Scroll),
                (2000, Trigger::Scroll),
                (2400, Trigger::ScrollEnd),
            ]
        );
    }

    #[test]
    fn a_single_wheel_notch_is_captured_once() {
        assert_eq!(
            run(cfg(), &[(0, Scroll)], 10_000),
            vec![(400, Trigger::ScrollEnd)]
        );
    }

    #[test]
    fn typing_is_grouped_and_captured_when_it_pauses() {
        let out = run(cfg(), &every(100, 0, 1000, TypingKey), 60_000);
        assert_eq!(out, vec![(2500, Trigger::TypingPause)]);
    }

    #[test]
    fn long_typing_is_captured_at_the_maximum_interval() {
        let out = run(cfg(), &every(200, 0, 45_000, TypingKey), 120_000);
        assert_eq!(
            out,
            vec![
                (20_000, Trigger::Typing),
                (40_000, Trigger::Typing),
                (46_500, Trigger::TypingPause),
            ]
        );
    }

    #[test]
    fn a_click_captures_pending_typing_before_it_can_disappear() {
        let out = run(
            cfg(),
            &[(0, TypingKey), (300, TypingKey), (600, Click)],
            60_000,
        );
        assert_eq!(
            out,
            vec![(600, Trigger::TypingPause), (1000, Trigger::Click)]
        );
    }

    #[test]
    fn button_down_already_flushes_typing() {
        let out = run(
            cfg(),
            &[(0, TypingKey), (500, PointerDown), (580, Click)],
            60_000,
        );
        assert_eq!(
            out,
            vec![(500, Trigger::TypingPause), (980, Trigger::Click)]
        );
        assert_eq!(run(cfg(), &[(0, PointerDown)], 60_000), vec![]);
    }

    #[test]
    fn enter_after_typing_captures_before_and_after() {
        let out = run(cfg(), &[(0, TypingKey), (100, ActionKey)], 60_000);
        assert_eq!(
            out,
            vec![(100, Trigger::TypingPause), (500, Trigger::ActionKey)]
        );
    }

    #[test]
    fn scrolling_does_not_flush_typing() {
        let out = run(cfg(), &[(0, TypingKey), (100, Scroll)], 60_000);
        assert_eq!(
            out,
            vec![(500, Trigger::ScrollEnd), (1500, Trigger::TypingPause)]
        );
    }

    #[test]
    fn every_key_mode_requests_per_key_and_coalesces() {
        let c = SchedConfig {
            keyboard_mode: KeyboardMode::EveryKey,
            ..cfg()
        };
        assert_eq!(run(c, &[(0, TypingKey)], 10_000), vec![(400, Trigger::Key)]);
        let out = run(c, &every(100, 0, 2000, TypingKey), 10_000);
        let times: Vec<u64> = out.iter().map(|c| c.0).collect();
        assert_eq!(times, vec![1000, 2000, 2400]);
    }

    #[test]
    fn action_key_mode_ignores_typing_but_not_action_keys() {
        let c = SchedConfig {
            keyboard_mode: KeyboardMode::ActionKeys,
            ..cfg()
        };
        let mut events = every(100, 0, 1000, TypingKey);
        events.push((1200, ActionKey));
        events.push((3000, Shortcut));
        assert_eq!(
            run(c, &events, 60_000),
            vec![(1600, Trigger::ActionKey), (3400, Trigger::Shortcut)]
        );
    }

    #[test]
    fn a_delay_longer_than_the_coalesce_window_fires_once() {
        let c = SchedConfig {
            click_delay: 3000,
            ..cfg()
        };
        assert_eq!(run(c, &[(0, Click)], 60_000), vec![(3000, Trigger::Click)]);
    }

    #[test]
    fn periodic_captures_run_while_present_and_stop_when_idle() {
        let c = SchedConfig {
            periodic_interval: 60_000,
            ..cfg()
        };
        let out = run(c, &[(0, Click)], 3_600_000);
        let periodic: Vec<u64> = out
            .iter()
            .filter(|c| c.1 == Trigger::Periodic)
            .map(|c| c.0)
            .collect();
        // Click capture at 400, then one per minute until five minutes after the last input.
        assert_eq!(out[0], (400, Trigger::Click));
        assert_eq!(periodic, vec![60_400, 120_400, 180_400, 240_400]);
    }

    #[test]
    fn periodic_needs_an_input_first_and_clear_stops_everything() {
        let c = SchedConfig {
            periodic_interval: 60_000,
            ..cfg()
        };
        let mut s = Scheduler::new(c);
        assert_eq!(s.next_deadline(), None);
        s.on_event(Click, 10);
        s.on_event(TypingKey, 20);
        s.on_event(Scroll, 30);
        assert!(s.next_deadline().is_some());
        s.clear(40);
        assert_eq!(s.next_deadline(), None);
        assert_eq!(s.poll(1_000_000), None);
    }

    #[test]
    fn resume_requests_one_capture() {
        assert_eq!(
            run(cfg(), &[(0, Resume)], 10_000),
            vec![(600, Trigger::Resume)]
        );
    }
}
