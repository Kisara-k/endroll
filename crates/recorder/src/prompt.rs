//! The one prompt window: small, centered, never takes the keyboard. Its content is data, so
//! texts and rules are tested without a window. It lives on the main thread.
//!
//! The rules and the queue are here; `layout` places the parts, `paint` draws them with GDI and
//! `window` is the thin Win32 shell.

mod layout;
mod paint;
mod window;

use std::cell::RefCell;
use std::rc::Rc;

use windows_sys::Win32::Foundation::HWND;

use layout::Hit;
pub use paint::{Image, render};
pub use window::Placement;

/// What a prompt is about; it says when it may appear.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The end of a session, a missed start, a break that is over, a pause through absence.
    Session,
    /// Blocks and limits: at once, over everything.
    Block,
    /// Waits for a pause in input or a change of window, for five minutes at most, and for the end
    /// of calls and full screen.
    Break,
    Checkin,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// What comes back in the answer.
    pub id: i64,
    pub text: String,
    pub ticked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub id: u32,
    pub text: String,
    pub look: Look,
    /// Works only after this many milliseconds; the button counts down.
    pub after_ms: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The first choice; one per prompt.
    Main,
    Plain,
    /// Less prominent, as text.
    Quiet,
}

/// One prompt. Every one also has a close button, which answers nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptModel {
    /// The caller's number. A prompt with the number of one that waits or shows replaces it.
    pub id: u64,
    pub kind: Kind,
    pub title: String,
    pub lines: Vec<String>,
    /// With tick boxes; what is ticked comes with the answer.
    pub rows: Vec<Row>,
    pub buttons: Vec<Button>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub prompt: u64,
    /// `None`: closed without an answer, or given up after waiting too long.
    pub button: Option<u32>,
    /// Ids of the ticked rows.
    pub ticked: Vec<i64>,
}

/// What other threads ask of the prompt window, through `Shared::prompt`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    Show(PromptModel),
    /// Take it back, shown or waiting.
    Close(u64),
    /// Input stopped for a moment, or another window came to the front: a waiting one may show.
    Quiet,
}

/// No click counts earlier than this after a prompt appears or changes.
const GUARD_MS: u64 = 500;
/// A break or check-in prompt that could not show for this long is given up.
const GIVE_UP_MS: u64 = 5 * 60_000;
/// Input stopped for this long is a pause.
const PAUSE_MS: u64 = 3_000;

/// When a waiting prompt may show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    Now,
    Later,
    /// It waited too long.
    Never,
}

/// Blocks cover everything else, sessions cover breaks and check-ins.
fn rank(kind: Kind) -> u8 {
    match kind {
        Kind::Block => 2,
        Kind::Session => 1,
        Kind::Break | Kind::Checkin => 0,
    }
}

/// `shown` is the prompt on screen, `idle_ms` the time since the last input. `busy` (a call or a
/// full-screen program) is asked only when the prompt could otherwise show.
pub fn prompt_offer(
    kind: Kind,
    shown: Option<Kind>,
    waited_ms: u64,
    idle_ms: u64,
    window_changed: bool,
    busy: impl FnOnce() -> bool,
) -> Offer {
    if rank(kind) > 0 {
        return match shown {
            Some(other) if rank(other) >= rank(kind) => Offer::Later,
            _ => Offer::Now,
        };
    }
    if waited_ms >= GIVE_UP_MS {
        Offer::Never
    } else if shown.is_some() || (idle_ms < PAUSE_MS && !window_changed) || busy() {
        Offer::Later
    } else {
        Offer::Now
    }
}

/// One prompt in the queue. Times are milliseconds of a monotonic clock.
#[derive(Clone, Debug)]
struct Entry {
    model: PromptModel,
    since: u64,
    /// Meaningful while shown: the guard and the button countdowns start here.
    shown_at: u64,
}

impl Entry {
    fn answer(&self, button: Option<u32>) -> Answer {
        Answer {
            prompt: self.model.id,
            button,
            ticked: self
                .model
                .rows
                .iter()
                .filter(|r| r.ticked)
                .map(|r| r.id)
                .collect(),
        }
    }

    /// Whole seconds until the button works; 0 when it does.
    fn seconds_left(&self, button: usize, now: u64) -> u32 {
        let after = u64::from(self.model.buttons[button].after_ms);
        after
            .saturating_sub(now.saturating_sub(self.shown_at))
            .div_ceil(1000) as u32
    }
}

/// What is shown and what waits. Never two at a time.
#[derive(Default)]
struct Queue {
    shown: Option<Entry>,
    waiting: Vec<Entry>,
}

impl Queue {
    /// A prompt with the number of one that is there replaces it.
    fn add(&mut self, model: PromptModel, now: u64) {
        if let Some(shown) = self.shown.as_mut().filter(|e| e.model.id == model.id) {
            if shown.model != model {
                shown.model = model;
                shown.shown_at = now;
            }
        } else if let Some(entry) = self.waiting.iter_mut().find(|e| e.model.id == model.id) {
            entry.model = model;
        } else {
            self.waiting.push(Entry {
                model,
                since: now,
                shown_at: now,
            });
        }
    }

    fn remove(&mut self, id: u64) {
        if self.shown.as_ref().is_some_and(|e| e.model.id == id) {
            self.shown = None;
        }
        self.waiting.retain(|e| e.model.id != id);
    }

    /// Give up what waited too long and show what may show now. Returns the given up ones.
    fn step(
        &mut self,
        now: u64,
        idle_ms: u64,
        window_changed: bool,
        busy: &dyn Fn() -> bool,
    ) -> Vec<Answer> {
        let mut given_up = Vec::new();
        let shown = self.shown.as_ref().map(|e| e.model.kind);
        let mut best: Option<(usize, u8)> = None;
        let mut i = 0;
        while i < self.waiting.len() {
            let entry = &self.waiting[i];
            let offer = prompt_offer(
                entry.model.kind,
                shown,
                now.saturating_sub(entry.since),
                idle_ms,
                window_changed,
                busy,
            );
            match offer {
                Offer::Never => {
                    given_up.push(self.waiting.remove(i).answer(None));
                    continue;
                }
                Offer::Now => {
                    let rank = rank(entry.model.kind);
                    if best.is_none_or(|(_, b)| rank > b) {
                        best = Some((i, rank));
                    }
                }
                Offer::Later => {}
            }
            i += 1;
        }
        if let Some((i, _)) = best {
            let mut next = self.waiting.remove(i);
            next.shown_at = now;
            if let Some(covered) = self.shown.replace(next) {
                self.waiting.insert(0, covered);
            }
        }
        given_up
    }

    /// Whether a click on `hit` counts now.
    fn accepts(&self, hit: Hit, now: u64) -> bool {
        let Some(entry) = &self.shown else {
            return false;
        };
        now.saturating_sub(entry.shown_at) >= GUARD_MS
            && match hit {
                Hit::Close => true,
                Hit::Row(i) => i < entry.model.rows.len(),
                Hit::Button(i) => i < entry.model.buttons.len() && entry.seconds_left(i, now) == 0,
            }
    }

    /// A click. A row is ticked or unticked; a button or the close button ends the prompt.
    fn click(&mut self, hit: Hit, now: u64) -> Option<Answer> {
        if !self.accepts(hit, now) {
            return None;
        }
        match hit {
            Hit::Row(i) => {
                let row = &mut self.shown.as_mut()?.model.rows[i];
                row.ticked = !row.ticked;
                None
            }
            Hit::Close => Some(self.shown.take()?.answer(None)),
            Hit::Button(i) => {
                let entry = self.shown.take()?;
                Some(entry.answer(Some(entry.model.buttons[i].id)))
            }
        }
    }

    /// The prompt the tray menu offers too: the shown one, else the first waiting one.
    fn current(&self) -> Option<&Entry> {
        self.shown.as_ref().or_else(|| self.waiting.first())
    }

    /// A button chosen in the tray menu. The wait of a button holds there too.
    fn choose(&mut self, prompt: u64, button: u32, now: u64) -> Option<Answer> {
        let entry = self.current().filter(|e| e.model.id == prompt)?;
        let i = entry.model.buttons.iter().position(|b| b.id == button)?;
        if self.shown.is_some() && entry.seconds_left(i, now) > 0 {
            return None;
        }
        let answer = entry.answer(Some(button));
        self.remove(prompt);
        Some(answer)
    }
}

/// The queue and the window. Made and used on the main thread only.
pub struct Prompts {
    shell: Rc<window::Shell>,
}

impl Prompts {
    /// `owner` is the recorder's hidden window, `answer` gets every answer.
    pub fn new(owner: HWND, answer: Box<dyn Fn(Answer)>) -> Self {
        Self {
            shell: Rc::new(window::Shell {
                owner,
                answer,
                state: RefCell::default(),
            }),
        }
    }

    pub fn handle(&mut self, ask: Ask) {
        let window_changed = matches!(ask, Ask::Quiet);
        {
            let mut state = self.shell.state.borrow_mut();
            let now = state.now();
            match ask {
                Ask::Show(model) => state.queue.add(model, now),
                Ask::Close(id) => state.queue.remove(id),
                Ask::Quiet => {}
            }
        }
        window::sync(&self.shell, window_changed);
    }

    /// The prompt whose choices the tray menu offers too, and which of its buttons work now.
    pub fn current(&self) -> Option<(PromptModel, Vec<bool>)> {
        let state = self.shell.state.borrow();
        let now = state.now();
        let shown = state.queue.shown.is_some();
        state.queue.current().map(|e| {
            let ready = (0..e.model.buttons.len())
                .map(|i| !shown || e.seconds_left(i, now) == 0)
                .collect();
            (e.model.clone(), ready)
        })
    }

    /// Answer the current prompt with one of its buttons, from the tray menu.
    pub fn choose(&mut self, prompt: u64, button: u32) {
        let answer = {
            let mut state = self.shell.state.borrow_mut();
            let now = state.now();
            state.queue.choose(prompt, button, now)
        };
        if let Some(answer) = answer {
            (self.shell.answer)(answer);
        }
        window::sync(&self.shell, false);
    }

    /// Show on a given monitor and in a given theme instead of following Windows.
    pub fn place(&mut self, placement: Placement) {
        self.shell.state.borrow_mut().placement = placement;
    }

    /// Where the window is, while a prompt shows.
    pub fn window_rect(&self) -> Option<(i32, i32, i32, i32)> {
        window::rect(&self.shell)
    }
}

impl Drop for Prompts {
    fn drop(&mut self) {
        window::destroy(&self.shell);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    pub(super) fn model(id: u64, kind: Kind) -> PromptModel {
        PromptModel {
            id,
            kind,
            title: "Title".into(),
            lines: vec!["Line".into()],
            rows: vec![
                Row {
                    id: 10,
                    text: "One".into(),
                    ticked: false,
                },
                Row {
                    id: 11,
                    text: "Two".into(),
                    ticked: true,
                },
            ],
            buttons: vec![
                Button {
                    id: 1,
                    text: "Go".into(),
                    look: Look::Main,
                    after_ms: 0,
                },
                Button {
                    id: 2,
                    text: "Allow".into(),
                    look: Look::Plain,
                    after_ms: 5_000,
                },
            ],
        }
    }

    fn shown(q: &Queue) -> Option<u64> {
        q.shown.as_ref().map(|e| e.model.id)
    }

    const CALM: &dyn Fn() -> bool = &|| false;

    #[test]
    fn prompt_blocks_and_sessions_show_at_once() {
        let never = || panic!("busy is not asked");
        for kind in [Kind::Block, Kind::Session] {
            assert_eq!(prompt_offer(kind, None, 0, 0, false, never), Offer::Now);
            assert_eq!(
                prompt_offer(kind, Some(Kind::Break), 0, 0, false, never),
                Offer::Now
            );
            assert_eq!(
                prompt_offer(kind, Some(Kind::Block), 0, 0, false, never),
                Offer::Later
            );
        }
        assert_eq!(
            prompt_offer(Kind::Block, Some(Kind::Session), 0, 0, false, never),
            Offer::Now
        );
    }

    #[test]
    fn prompt_breaks_wait_for_a_pause_and_are_given_up() {
        for kind in [Kind::Break, Kind::Checkin] {
            let calm = || false;
            let never = || panic!("busy is not asked while the user types");
            assert_eq!(prompt_offer(kind, None, 0, 100, false, never), Offer::Later);
            assert_eq!(
                prompt_offer(kind, None, 0, PAUSE_MS, false, calm),
                Offer::Now
            );
            assert_eq!(prompt_offer(kind, None, 0, 100, true, calm), Offer::Now);
            assert_eq!(
                prompt_offer(kind, None, 0, PAUSE_MS, false, || true),
                Offer::Later
            );
            assert_eq!(
                prompt_offer(kind, Some(Kind::Checkin), 0, PAUSE_MS, false, calm),
                Offer::Later
            );
            assert_eq!(
                prompt_offer(kind, None, GIVE_UP_MS, PAUSE_MS, false, calm),
                Offer::Never
            );
        }
    }

    #[test]
    fn prompt_queue_never_shows_two_and_orders_by_weight() {
        let mut q = Queue::default();
        q.add(model(1, Kind::Break), 0);
        assert!(q.step(0, PAUSE_MS, false, CALM).is_empty());
        assert_eq!(shown(&q), Some(1));
        // A session covers a break, a block covers a session; what was covered waits.
        q.add(model(2, Kind::Session), 10);
        q.step(10, 0, false, CALM);
        assert_eq!(shown(&q), Some(2));
        q.add(model(3, Kind::Block), 20);
        q.add(model(4, Kind::Session), 20);
        q.step(20, 0, false, CALM);
        assert_eq!(shown(&q), Some(3));
        q.remove(3);
        q.step(30, 0, false, CALM);
        assert_eq!(shown(&q), Some(2), "the older session first");
        q.remove(2);
        q.step(40, 0, false, CALM);
        assert_eq!(shown(&q), Some(4));
        q.remove(4);
        q.step(50, 0, false, CALM);
        assert_eq!(shown(&q), None, "the break waits for a pause again");
    }

    #[test]
    fn prompt_queue_gives_up_with_an_answer_without_a_button() {
        let mut q = Queue::default();
        q.add(model(1, Kind::Checkin), 0);
        assert!(q.step(1_000, 0, false, CALM).is_empty());
        let given_up = q.step(GIVE_UP_MS, 0, true, CALM);
        assert_eq!(
            given_up,
            [Answer {
                prompt: 1,
                button: None,
                ticked: vec![11]
            }]
        );
        assert!(q.shown.is_none() && q.waiting.is_empty());
    }

    #[test]
    fn prompt_busy_is_asked_only_when_a_waiting_one_could_show() {
        let asked = Cell::new(0);
        let busy = || {
            asked.set(asked.get() + 1);
            false
        };
        let mut q = Queue::default();
        q.add(model(1, Kind::Break), 0);
        q.step(1, 0, false, &busy);
        assert_eq!(asked.get(), 0);
        q.step(2, PAUSE_MS, false, &busy);
        assert_eq!(asked.get(), 1);
    }

    #[test]
    fn prompt_same_number_replaces_shown_or_waiting() {
        let mut q = Queue::default();
        q.add(model(1, Kind::Block), 0);
        q.step(0, 0, false, CALM);
        q.add(model(1, Kind::Block), 400);
        assert_eq!(q.shown.as_ref().unwrap().shown_at, 0, "nothing changed");
        let mut other = model(1, Kind::Block);
        other.title = "Another".into();
        q.add(other.clone(), 900);
        assert_eq!(q.shown.as_ref().unwrap().model, other);
        assert!(!q.accepts(Hit::Close, 1_000), "the guard starts again");
        q.add(model(2, Kind::Block), 0);
        q.add(other, 0);
        q.add(model(2, Kind::Block), 0);
        assert_eq!(q.waiting.len(), 1);
    }

    #[test]
    fn prompt_no_click_counts_in_the_first_half_second() {
        let mut q = Queue::default();
        q.add(model(1, Kind::Session), 0);
        q.step(0, 0, false, CALM);
        for hit in [Hit::Close, Hit::Row(0), Hit::Button(0)] {
            assert_eq!(q.click(hit, GUARD_MS - 1), None);
        }
        assert_eq!(shown(&q), Some(1));
        assert!(!q.shown.as_ref().unwrap().model.rows[0].ticked);
        assert_eq!(q.click(Hit::Row(0), GUARD_MS), None);
        assert_eq!(
            q.click(Hit::Button(0), GUARD_MS),
            Some(Answer {
                prompt: 1,
                button: Some(1),
                ticked: vec![10, 11]
            })
        );
        assert_eq!(shown(&q), None);
    }

    #[test]
    fn prompt_button_counts_down_before_it_works() {
        let mut q = Queue::default();
        q.add(model(1, Kind::Block), 1_000);
        q.step(1_000, 0, false, CALM);
        let left = |q: &Queue, now| q.shown.as_ref().unwrap().seconds_left(1, now);
        assert_eq!(left(&q, 1_000), 5);
        assert_eq!(left(&q, 2_000), 4);
        assert_eq!(left(&q, 5_999), 1);
        assert_eq!(left(&q, 6_000), 0);
        assert_eq!(q.click(Hit::Button(1), 5_999), None);
        assert_eq!(q.choose(1, 2, 5_999), None, "the menu waits too");
        assert_eq!(q.click(Hit::Button(1), 6_000).unwrap().button, Some(2));
    }

    #[test]
    fn prompt_close_answers_nothing_and_the_menu_answers_the_current_one() {
        let mut q = Queue::default();
        q.add(model(1, Kind::Session), 0);
        q.step(0, 0, false, CALM);
        assert_eq!(q.click(Hit::Close, 600).unwrap().button, None);
        q.add(model(2, Kind::Break), 700);
        assert_eq!(q.current().unwrap().model.id, 2, "waiting ones too");
        assert_eq!(q.choose(9, 1, 700), None);
        assert_eq!(q.choose(2, 1, 700).unwrap().button, Some(1));
        assert!(q.current().is_none());
    }
}
