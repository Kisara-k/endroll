//! What happens to applications a session or a limit keeps away. Pure: windows and answers in,
//! commands out. The focus thread reads windows with `crate::windows` and carries commands out.
//!
//! There is one prompt at a time: [`Command::AskOpen`] and [`Command::AskClose`] replace the one
//! before, and a question still unanswered is given again when the newer one is done.

use std::collections::{BTreeMap, HashMap};

use end_core::block::{Policy, Verdict};
use end_core::focus::BlockAction;

use crate::windows::{AppWindow, Closing};

/// "Has it closed?" is one look after this long.
const CHECK_MS: i64 = 5_000;
/// An application with a question open is left alone this long.
const ASKING_MS: i64 = 60_000;
/// Minimized this often, then the user is asked.
const TRIES: u8 = 3;
/// "Came to the front" and "restored" of one return count once.
const SAME_RETURN_MS: i64 = 500;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Ask the window to close, as its close button does.
    Close(isize),
    Minimize(isize),
    /// Look at the window again at this time and tell [`Blocker::checked`].
    Check {
        window: isize,
        at: i64,
    },
    /// Names of applications already open: okay to close?
    AskOpen(Vec<AppWindow>),
    /// This one did not close or keeps coming back. `waiting`: it may be asking about unsaved work.
    AskClose {
        app: AppWindow,
        waiting: bool,
    },
    /// The prompt about this application (or the open ones) is no longer needed.
    Withdraw,
    /// Something was kept away, for the record: `Blocked` or `Kept` with the executable name.
    Blocked(AppWindow),
    Kept(AppWindow),
}

/// The user's answer about applications by executable name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Close(Vec<String>),
    /// Leave it open, minimized.
    Keep(Vec<String>),
}

/// What has been done about one window.
#[derive(Debug)]
struct Seen {
    app: AppWindow,
    /// When the close request left, until the window has been looked at.
    closing: Option<i64>,
    /// It was asked to close, or the user was asked about it because it can not be.
    asked: bool,
    recorded: bool,
    tries: u8,
    last_try: i64,
}

#[derive(Debug, Default)]
pub struct Blocker {
    /// Programs started after this were opened during the block.
    since: i64,
    windows: BTreeMap<isize, Seen>,
    /// The user's answers, with their time: they hold for processes running then.
    kept: HashMap<String, i64>,
    closable: HashMap<String, i64>,
    /// Unanswered: open applications, and windows to close by hand with `waiting`.
    ask_open: Vec<AppWindow>,
    ask_close: Vec<(isize, bool)>,
}

fn answered_for(answers: &HashMap<String, i64>, app: &AppWindow) -> bool {
    answers
        .get(&app.exe)
        .is_some_and(|&ts| app.started_ts <= ts)
}

impl Blocker {
    /// A block became active, or its list changed, at `now`: `open` are the windows there are.
    /// `kept` are executable names the user has answered about before (after a restart).
    pub fn begin(
        &mut self,
        policy: &Policy,
        open: &[AppWindow],
        kept: &[String],
        now: i64,
    ) -> Vec<Command> {
        self.begin_with(&|exe| policy.app(exe, now), open, kept, now)
    }

    fn begin_with(
        &mut self,
        verdict: &dyn Fn(&str) -> Verdict,
        open: &[AppWindow],
        kept: &[String],
        now: i64,
    ) -> Vec<Command> {
        self.since = now;
        for exe in kept {
            self.kept.entry(exe.clone()).or_insert(now);
        }
        // What is allowed now is no longer waited for.
        for seen in self.windows.values_mut() {
            if verdict(&seen.app.exe) == Verdict::Allowed {
                seen.closing = None;
            }
        }
        // Questions about what is allowed now or gone.
        let still = |w: &AppWindow| {
            verdict(&w.exe) != Verdict::Allowed && open.iter().any(|o| o.hwnd == w.hwnd)
        };
        let before = (self.ask_open.len(), self.ask_close.len());
        self.ask_open
            .retain(|a| verdict(&a.exe) != Verdict::Allowed && open.iter().any(|o| o.exe == a.exe));
        let windows = &self.windows;
        self.ask_close
            .retain(|(hwnd, _)| windows.get(hwnd).is_some_and(|s| still(&s.app)));
        let dropped = before != (self.ask_open.len(), self.ask_close.len());

        let mut out = Vec::new();
        let asked = self.ask_open.len();
        for window in open {
            let action = match verdict(&window.exe) {
                Verdict::Allowed => continue,
                Verdict::Listed(Some(item)) => item.action,
                Verdict::Listed(None) | Verdict::Limited => BlockAction::Close,
            };
            self.act(window, action, now, false, &mut out);
        }
        if self.ask_open.len() > asked {
            out.push(Command::AskOpen(self.ask_open.clone()));
        } else if dropped {
            out.push(self.prompt().unwrap_or(Command::Withdraw));
        }
        out
    }

    /// The block is lifted: forget everything, touch nothing more.
    pub fn end(&mut self) -> Vec<Command> {
        let prompted = self.prompt().is_some();
        *self = Self::default();
        if prompted {
            vec![Command::Withdraw]
        } else {
            Vec::new()
        }
    }

    /// A window came to the front or was restored. `action` is the list item's (close for limits
    /// and allow lists).
    pub fn window(
        &mut self,
        policy: &Policy,
        window: &AppWindow,
        action: BlockAction,
        now: i64,
    ) -> Vec<Command> {
        self.window_with(policy.app(&window.exe, now), window, action, now)
    }

    fn window_with(
        &mut self,
        verdict: Verdict,
        window: &AppWindow,
        action: BlockAction,
        now: i64,
    ) -> Vec<Command> {
        let mut out = Vec::new();
        if verdict == Verdict::Allowed {
            for seen in self.windows.values_mut() {
                if seen.app.exe == window.exe {
                    seen.closing = None;
                }
            }
            if self.unask(&window.exe, None) {
                out.push(self.prompt().unwrap_or(Command::Withdraw));
            }
            return out;
        }
        let asked = self.ask_open.len();
        self.act(window, action, now, true, &mut out);
        if self.ask_open.len() > asked {
            out.push(Command::AskOpen(self.ask_open.clone()));
        }
        out
    }

    /// The look asked for with [`Command::Check`].
    pub fn checked(&mut self, window: isize, state: Closing, now: i64) -> Vec<Command> {
        let mut out = Vec::new();
        let Some(seen) = self.windows.get_mut(&window) else {
            return out;
        };
        match state {
            Closing::Gone | Closing::Hidden => {
                seen.closing = None;
                let exe = seen.app.exe.clone();
                // A hidden one is remembered: it is not asked to close again.
                if state == Closing::Gone {
                    self.windows.remove(&window);
                }
                if self.unask(&exe, Some(window)) {
                    out.push(self.prompt().unwrap_or(Command::Withdraw));
                }
            }
            Closing::Asking => {
                let Some(since) = seen.closing else {
                    return out;
                };
                if now - since < ASKING_MS {
                    out.push(Command::Check {
                        window,
                        at: since + ASKING_MS,
                    });
                } else {
                    seen.closing = None;
                    self.ask(window, true, &mut out);
                }
            }
            Closing::Open => {
                if seen.closing.take().is_some() {
                    (seen.tries, seen.last_try) = (1, now);
                    out.push(Command::Minimize(window));
                    self.ask(window, false, &mut out);
                }
            }
        }
        out
    }

    pub fn answered(&mut self, reply: &Reply, now: i64) -> Vec<Command> {
        let (Reply::Close(names) | Reply::Keep(names)) = reply;
        let close = matches!(reply, Reply::Close(_));
        for exe in names {
            let (yes, no) = if close {
                (&mut self.closable, &mut self.kept)
            } else {
                (&mut self.kept, &mut self.closable)
            };
            yes.insert(exe.clone(), now);
            no.remove(exe);
        }
        self.ask_open.retain(|a| !names.contains(&a.exe));
        // A window with its own question open is not sent a second close request.
        let mut waiting = Vec::new();
        let windows = &self.windows;
        self.ask_close.retain(|&(hwnd, w)| {
            let named = windows
                .get(&hwnd)
                .is_some_and(|s| names.contains(&s.app.exe));
            if named && w {
                waiting.push(hwnd);
            }
            !named
        });

        let mut out = Vec::new();
        let mut kept = Vec::new();
        let mut cannot = Vec::new();
        for (&hwnd, seen) in &mut self.windows {
            if !names.contains(&seen.app.exe) {
                continue;
            }
            if !close {
                seen.closing = None;
                (seen.tries, seen.last_try) = (0, now);
                if !seen.app.elevated {
                    out.push(Command::Minimize(hwnd));
                }
                if !kept.iter().any(|a: &AppWindow| a.exe == seen.app.exe) {
                    kept.push(seen.app.clone());
                }
            } else if seen.app.elevated {
                cannot.push(hwnd);
            } else if !waiting.contains(&hwnd) && seen.closing.is_none() {
                (seen.closing, seen.asked) = (Some(now), true);
                out.push(Command::Close(hwnd));
                out.push(Command::Check {
                    window: hwnd,
                    at: now + CHECK_MS,
                });
                if !std::mem::replace(&mut seen.recorded, true) {
                    out.push(Command::Blocked(seen.app.clone()));
                }
            }
        }
        out.extend(kept.into_iter().map(Command::Kept));
        for hwnd in cannot {
            self.ask(hwnd, false, &mut out);
        }
        if !out.iter().any(|c| matches!(c, Command::AskClose { .. })) {
            out.extend(self.prompt());
        }
        out
    }

    /// Something not allowed is there. `front`: it came forward, which counts as a return.
    fn act(
        &mut self,
        window: &AppWindow,
        action: BlockAction,
        now: i64,
        front: bool,
        out: &mut Vec<Command>,
    ) {
        if window.system || window.exe.is_empty() {
            return;
        }
        let hwnd = window.hwnd;
        // Windows gives handles of closed windows to new ones.
        if self
            .windows
            .get(&hwnd)
            .is_some_and(|s| s.app.pid != window.pid)
        {
            self.windows.remove(&hwnd);
        }
        let seen = self.windows.entry(hwnd).or_insert_with(|| Seen {
            app: window.clone(),
            closing: None,
            asked: false,
            recorded: false,
            tries: 0,
            last_try: 0,
        });
        seen.app = window.clone();
        // Left alone while it closes or asks about unsaved work.
        if seen.closing.is_some() || self.ask_close.contains(&(hwnd, true)) {
            return;
        }
        let kept = answered_for(&self.kept, window);
        let old = window.started_ts <= self.since;
        if window.elevated {
            if !(kept || std::mem::replace(&mut seen.asked, true)) {
                if !std::mem::replace(&mut seen.recorded, true) {
                    out.push(Command::Blocked(window.clone()));
                }
                self.ask(hwnd, false, out);
            }
            return;
        }
        if kept {
            self.put_away(hwnd, now, front, out);
        } else if action == BlockAction::Minimize {
            let first = !std::mem::replace(&mut seen.recorded, true);
            self.put_away(hwnd, now, front, out);
            if first {
                out.push(Command::Blocked(window.clone()));
            }
        } else if old && !answered_for(&self.closable, window) {
            if !self.ask_open.iter().any(|a| a.exe == window.exe) {
                self.ask_open.push(window.clone());
            }
            self.put_away(hwnd, now, front, out);
        } else if !seen.asked {
            (seen.closing, seen.asked) = (Some(now), true);
            out.push(Command::Close(hwnd));
            out.push(Command::Check {
                window: hwnd,
                at: now + CHECK_MS,
            });
            if !std::mem::replace(&mut seen.recorded, true) {
                out.push(Command::Blocked(window.clone()));
            }
        } else {
            self.put_away(hwnd, now, front, out);
        }
    }

    /// Minimize, at most [`TRIES`] returns; then ask, unless a question about it is up.
    fn put_away(&mut self, hwnd: isize, now: i64, front: bool, out: &mut Vec<Command>) {
        let asked = self.ask_close.iter().any(|&(w, _)| w == hwnd);
        let Some(seen) = self.windows.get_mut(&hwnd) else {
            return;
        };
        if !front || (seen.tries > 0 && now - seen.last_try < SAME_RETURN_MS) {
            out.push(Command::Minimize(hwnd));
        } else if seen.tries < TRIES {
            seen.tries += 1;
            seen.last_try = now;
            out.push(Command::Minimize(hwnd));
        } else if !(asked || self.ask_open.iter().any(|a| a.exe == seen.app.exe)) {
            self.ask(hwnd, false, out);
        }
    }

    fn ask(&mut self, hwnd: isize, waiting: bool, out: &mut Vec<Command>) {
        let Some(seen) = self.windows.get(&hwnd) else {
            return;
        };
        self.ask_close.retain(|&(w, _)| w != hwnd);
        self.ask_close.push((hwnd, waiting));
        out.push(Command::AskClose {
            app: seen.app.clone(),
            waiting,
        });
    }

    /// Drop the questions about a window, or without one about the whole application. True when
    /// there was one.
    fn unask(&mut self, exe: &str, window: Option<isize>) -> bool {
        let before = self.ask_open.len() + self.ask_close.len();
        let windows = &self.windows;
        self.ask_close.retain(|&(hwnd, _)| match window {
            Some(gone) => hwnd != gone,
            None => windows.get(&hwnd).is_none_or(|s| s.app.exe != exe),
        });
        // The open question is about the application: another window of it keeps it.
        if window.is_none_or(|gone| !windows.iter().any(|(&h, s)| h != gone && s.app.exe == exe)) {
            self.ask_open.retain(|a| a.exe != exe);
        }
        before != self.ask_open.len() + self.ask_close.len()
    }

    /// The newest question still unanswered.
    fn prompt(&self) -> Option<Command> {
        if let Some(&(hwnd, waiting)) = self.ask_close.last() {
            let app = self.windows.get(&hwnd)?.app.clone();
            Some(Command::AskClose { app, waiting })
        } else if self.ask_open.is_empty() {
            None
        } else {
            Some(Command::AskOpen(self.ask_open.clone()))
        }
    }
}

#[cfg(test)]
mod tests {
    use end_core::focus::{BlockItem, ItemKind};

    use super::Command::{AskClose, AskOpen, Blocked, Check, Close, Kept, Minimize, Withdraw};
    use super::*;

    /// Block time of all tests.
    const T: i64 = 1_000_000;

    fn app(hwnd: isize, exe: &str, started_ts: i64) -> AppWindow {
        AppWindow {
            hwnd,
            pid: hwnd as u32 + 100,
            exe: exe.into(),
            name: exe.trim_end_matches(".exe").into(),
            started_ts,
            ..AppWindow::default()
        }
    }

    /// Everything but `ok.exe` is listed; `min.exe` with "minimize".
    fn verdict(exe: &str) -> Verdict {
        match exe {
            "ok.exe" => Verdict::Allowed,
            "min.exe" => Verdict::Listed(Some(BlockItem {
                kind: ItemKind::App,
                pattern: exe.into(),
                action: BlockAction::Minimize,
            })),
            _ => Verdict::Listed(None),
        }
    }

    fn started(open: &[AppWindow]) -> (Blocker, Vec<Command>) {
        let mut b = Blocker::default();
        let out = b.begin_with(&verdict, open, &[], T);
        (b, out)
    }

    fn front(b: &mut Blocker, w: &AppWindow, now: i64) -> Vec<Command> {
        let action = if w.exe == "min.exe" {
            BlockAction::Minimize
        } else {
            BlockAction::Close
        };
        b.window_with(verdict(&w.exe), w, action, now)
    }

    fn ask(w: &AppWindow, waiting: bool) -> Command {
        AskClose {
            app: w.clone(),
            waiting,
        }
    }

    fn closes(w: &AppWindow, now: i64) -> Vec<Command> {
        let check = Check {
            window: w.hwnd,
            at: now + CHECK_MS,
        };
        vec![Close(w.hwnd), check, Blocked(w.clone())]
    }

    #[test]
    fn block_a_program_opened_during_the_block_is_closed_once() {
        let (mut b, _) = started(&[]);
        let w = app(1, "game.exe", T + 1);
        assert_eq!(front(&mut b, &w, T + 100), closes(&w, T + 100));
        // Left alone until it has been looked at.
        assert!(front(&mut b, &w, T + 200).is_empty());
        assert!(b.checked(1, Closing::Gone, T + 5_100).is_empty());
    }

    #[test]
    fn block_one_that_stays_open_is_minimized_and_the_user_asked() {
        let (mut b, _) = started(&[]);
        let w = app(1, "game.exe", T + 1);
        front(&mut b, &w, T);
        assert_eq!(
            b.checked(1, Closing::Open, T + 5_000),
            vec![Minimize(1), ask(&w, false)]
        );
        // Never asked to close again; three times minimized in all while the question is up.
        assert_eq!(front(&mut b, &w, T + 10_000), vec![Minimize(1)]);
        assert_eq!(front(&mut b, &w, T + 11_000), vec![Minimize(1)]);
        assert_eq!(front(&mut b, &w, T + 12_000), vec![]);
        assert_eq!(b.checked(1, Closing::Gone, T + 13_000), vec![Withdraw]);
    }

    #[test]
    fn block_stops_after_three_tries() {
        let (mut b, _) = started(&[]);
        let w = app(1, "min.exe", T + 1);
        assert_eq!(
            front(&mut b, &w, T + 1_000),
            vec![Minimize(1), Blocked(w.clone())]
        );
        // "Restored" right after "came to the front" is the same return.
        assert_eq!(front(&mut b, &w, T + 1_100), vec![Minimize(1)]);
        assert_eq!(front(&mut b, &w, T + 2_000), vec![Minimize(1)]);
        assert_eq!(front(&mut b, &w, T + 3_000), vec![Minimize(1)]);
        assert_eq!(front(&mut b, &w, T + 4_000), vec![ask(&w, false)]);
        assert_eq!(front(&mut b, &w, T + 5_000), vec![]);
        let keep = Reply::Keep(vec!["min.exe".into()]);
        assert_eq!(
            b.answered(&keep, T + 6_000),
            vec![Minimize(1), Kept(w.clone())]
        );
        assert_eq!(front(&mut b, &w, T + 7_000), vec![Minimize(1)]);
    }

    #[test]
    fn block_an_unsaved_question_is_left_alone_for_a_minute() {
        let (mut b, _) = started(&[]);
        let w = app(1, "editor.exe", T + 1);
        front(&mut b, &w, T);
        let again = Check {
            window: 1,
            at: T + 60_000,
        };
        assert_eq!(b.checked(1, Closing::Asking, T + 5_000), vec![again]);
        assert!(front(&mut b, &w, T + 30_000).is_empty());
        assert_eq!(
            b.checked(1, Closing::Asking, T + 60_000),
            vec![ask(&w, true)]
        );
        assert!(front(&mut b, &w, T + 70_000).is_empty());
        // No second close request on top of its question.
        let yes = Reply::Close(vec!["editor.exe".into()]);
        assert!(b.answered(&yes, T + 71_000).is_empty());
    }

    #[test]
    fn block_open_applications_are_asked_about_once() {
        let a = app(1, "chat.exe", T - 10);
        let a2 = app(2, "chat.exe", T - 10);
        let g = app(3, "game.exe", T - 10);
        let (mut b, out) = started(&[a.clone(), a2.clone(), g.clone()]);
        assert_eq!(
            out,
            vec![
                Minimize(1),
                Minimize(2),
                Minimize(3),
                AskOpen(vec![a.clone(), g.clone()])
            ]
        );
        assert_eq!(front(&mut b, &a, T + 1_000), vec![Minimize(1)]);
        // A later one without a window at the start is asked about too, not closed.
        let late = app(4, "tray.exe", T - 10);
        assert_eq!(
            front(&mut b, &late, T + 2_000),
            vec![Minimize(4), AskOpen(vec![a.clone(), g.clone(), late])]
        );
        // A list change asks nothing twice.
        let out = b.begin_with(&verdict, &[a, a2, g], &[], T + 3_000);
        assert!(!out.iter().any(|c| matches!(c, Close(_))));
        assert_eq!(out.iter().filter(|c| matches!(c, AskOpen(_))).count(), 1);
        assert_eq!(out.last(), b.prompt().as_ref());
    }

    #[test]
    fn block_yes_closes_the_open_ones_and_keep_leaves_them_minimized() {
        let a = app(1, "chat.exe", T - 10);
        let g = app(2, "game.exe", T - 10);
        let (mut b, _) = started(&[a.clone(), g.clone()]);
        let out = b.answered(&Reply::Close(vec!["chat.exe".into()]), T + 1_000);
        let mut want = closes(&a, T + 1_000);
        want.push(AskOpen(vec![g.clone()]));
        assert_eq!(out, want);
        let out = b.answered(&Reply::Keep(vec!["game.exe".into()]), T + 2_000);
        assert_eq!(out, vec![Minimize(2), Kept(g.clone())]);
        assert_eq!(front(&mut b, &g, T + 3_000), vec![Minimize(2)]);
        // Started again, it is one opened during the block.
        let again = app(3, "game.exe", T + 4_000);
        assert_eq!(front(&mut b, &again, T + 4_100), closes(&again, T + 4_100));
    }

    #[test]
    fn block_after_a_restart_kept_ones_are_only_minimized() {
        let mut b = Blocker::default();
        let w = app(1, "chat.exe", T - 10);
        let out = b.begin_with(&verdict, &[w], &["chat.exe".into()], T);
        assert_eq!(out, vec![Minimize(1)]);
    }

    #[test]
    fn block_never_acts_on_allowed_or_windows_windows() {
        let ok = app(1, "ok.exe", T - 10);
        let mut shell = app(2, "explorer.exe", T - 10);
        shell.system = true;
        let (mut b, out) = started(&[ok.clone(), shell.clone()]);
        assert!(out.is_empty());
        assert!(front(&mut b, &ok, T + 1_000).is_empty());
        assert!(front(&mut b, &shell, T + 1_000).is_empty());
        shell.started_ts = T + 1;
        assert!(front(&mut b, &shell, T + 2_000).is_empty());
    }

    #[test]
    fn block_an_elevated_window_is_only_asked_about() {
        let mut w = app(1, "admin.exe", T + 1);
        w.elevated = true;
        let (mut b, _) = started(&[]);
        assert_eq!(
            front(&mut b, &w, T + 100),
            vec![Blocked(w.clone()), ask(&w, false)]
        );
        assert!(front(&mut b, &w, T + 1_000).is_empty());
        let out = b.answered(&Reply::Close(vec!["admin.exe".into()]), T + 2_000);
        assert_eq!(out, vec![ask(&w, false)]);
    }

    #[test]
    fn block_allowing_and_ending_withdraw_the_prompt_and_forget() {
        let w = app(1, "chat.exe", T - 10);
        let (mut b, _) = started(std::slice::from_ref(&w));
        let out = b.window_with(Verdict::Allowed, &w, BlockAction::Close, T + 1_000);
        assert_eq!(out, vec![Withdraw]);
        let (mut b, _) = started(std::slice::from_ref(&w));
        assert_eq!(b.end(), vec![Withdraw]);
        assert!(b.end().is_empty());
        assert!(b.checked(1, Closing::Open, T + 2_000).is_empty());
    }

    #[test]
    fn block_a_hidden_one_that_returns_is_minimized() {
        let (mut b, _) = started(&[]);
        let w = app(1, "chat.exe", T + 1);
        front(&mut b, &w, T);
        assert!(b.checked(1, Closing::Hidden, T + 5_000).is_empty());
        assert_eq!(front(&mut b, &w, T + 9_000), vec![Minimize(1)]);
    }
}
