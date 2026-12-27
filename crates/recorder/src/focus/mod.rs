//! The focus thread: owns the session, starts planned ones, and carries blocks, breaks,
//! check-ins and limits out. The decisions are in pure modules with a given time; this one holds
//! the channel, the database connection and the commands.

pub mod blocker;
pub mod breaks;
pub mod checkins;
mod effects;
pub mod machine;
mod planned;
mod texts;
mod thread;

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::time::Duration;

use end_core::browser::FromBrowser;
use end_core::focus::{FocusAction, FocusStatus};
use end_core::paths;

use crate::prompt::Answer;
use crate::shared::Shared;

/// Messages to the focus thread.
#[derive(Debug)]
pub enum FocusMsg {
    /// A change asked for over the pipe or by the tray.
    Call(Call),
    /// The user answered a prompt.
    Answer(Answer),
    /// A window came to the front or was restored; sent only while [`Shared::windows_wanted`].
    Window(isize),
    /// The user did something; sent only while [`Shared::focus_input_wanted`].
    Input,
    /// The tracker opened a period, with the start it recorded.
    Activity(Activity),
    /// The tracker closed the open period at this time: nobody there, or tracking paused.
    ActivityEnded(i64),
    /// The user is back after being away since the first time, as the tracker saw it.
    Back {
        from_ts: i64,
        to_ts: i64,
    },
    /// Lock, sleep and display off; `Resumed` when none of them holds any more.
    Suspended(i64),
    Resumed(i64),
    /// The clock was set (`WM_TIMECHANGE`).
    ClockChanged,
    /// Settings, schedules, lists or time goals changed.
    Reload,
    /// A browser's extension connected or went, by executable name.
    BrowserConnected(String),
    BrowserGone(String),
    /// From the extension; `Tab` and `Blurred` go to the tracker instead.
    Browser(FromBrowser),
    /// A known browser is in front, websites are listed, and its extension does not cover the
    /// window.
    Uncovered(String),
    Shutdown,
}

/// A period of activity as it begins.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Activity {
    pub ts: i64,
    pub app: String,
    pub app_name: String,
    pub title: String,
    pub site: String,
    pub passive: bool,
}

/// A change with its one claim: either the focus thread begins it or the caller gives up on it.
#[derive(Debug)]
pub struct Call {
    pub session: Option<i64>,
    /// The agent that asks; `None` is the user.
    pub by: Option<String>,
    pub change: FocusAction,
    pub claim: Arc<Claim>,
    pub reply: SyncSender<Result<(), String>>,
}

/// Taken once.
#[derive(Debug, Default)]
pub struct Claim(AtomicU8);

impl Claim {
    /// True for the first caller only.
    pub fn take(&self) -> bool {
        self.0
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
}

/// A caller waits this long for its change to begin.
const BEGIN_WITHIN: Duration = Duration::from_millis(700);
const BUSY: &str = "Endroll is busy at the moment. Nothing was changed; try again.";

/// Hand a change to the focus thread and wait for the result. One that has not begun after
/// [`BEGIN_WITHIN`] never happens; one that has is waited for.
pub fn call(
    shared: &Shared,
    session: Option<i64>,
    by: Option<String>,
    change: FocusAction,
) -> Result<(), String> {
    let claim = Arc::new(Claim::default());
    let (reply, answer) = sync_channel(1);
    let sent = shared.send_focus(FocusMsg::Call(Call {
        session,
        by,
        change,
        claim: claim.clone(),
        reply,
    }));
    let gone = || Err("Focus sessions are not available in this recorder.".to_string());
    if !sent {
        return gone();
    }
    match answer.recv_timeout(BEGIN_WITHIN) {
        Ok(result) => result,
        Err(RecvTimeoutError::Timeout) if claim.take() => Err(BUSY.to_string()),
        Err(RecvTimeoutError::Timeout) => answer.recv().unwrap_or_else(|_| gone()),
        Err(RecvTimeoutError::Disconnected) => gone(),
    }
}

/// The thread, until `Shutdown` or the channel closes.
pub fn run(rx: Receiver<FocusMsg>, shared: Arc<Shared>) {
    let mut focus = thread::Focus::new(
        effects::DbRecord::new(paths::time_db_path()),
        effects::System(shared),
        planned::Planner::default(),
        midnight_after,
    );
    focus.start();
    focus.serve(rx);
}

/// The first local midnight after `ts`.
fn midnight_after(ts: i64) -> i64 {
    end_time::local_day_range(end_core::storage::day_of(ts)).1
}

/// The status with the session's times as of `now`.
pub fn at(mut status: FocusStatus, now: i64) -> FocusStatus {
    if let Some(c) = &mut status.current {
        c.left_ms = c.session.left_at(now);
        c.focused_ms = c.session.focused_at(now);
    }
    status
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;

    #[test]
    fn focus_a_change_answered_with_busy_is_never_carried_out() {
        let (shared, _rx, _track_rx) =
            crate::shared::testutil::shared(end_core::Settings::default());
        let (tx, rx) = channel();
        shared.install_focus(tx);
        let answer = call(&shared, None, None, FocusAction::Pause);
        assert_eq!(answer, Err(BUSY.to_string()));
        let Ok(FocusMsg::Call(late)) = rx.recv() else {
            panic!("the change was not sent");
        };
        assert!(!late.claim.take());
    }

    #[test]
    fn focus_a_change_that_has_begun_is_waited_for() {
        let (shared, _rx, _track_rx) =
            crate::shared::testutil::shared(end_core::Settings::default());
        let (tx, rx) = channel();
        shared.install_focus(tx);
        let worker = std::thread::spawn(move || {
            let Ok(FocusMsg::Call(call)) = rx.recv() else {
                panic!("the change was not sent");
            };
            assert!(call.claim.take());
            std::thread::sleep(BEGIN_WITHIN * 2);
            let _ = call.reply.send(Ok(()));
        });
        assert_eq!(call(&shared, None, None, FocusAction::Pause), Ok(()));
        worker.join().unwrap();
    }
}
