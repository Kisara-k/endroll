//! What happens to applications a session or a limit keeps away. Pure: windows and answers in,
//! commands out. The focus thread reads windows with `crate::windows` and carries commands out.

use end_core::block::Policy;
use end_core::focus::BlockAction;

use crate::windows::{AppWindow, Closing};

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

#[derive(Debug, Default)]
pub struct Blocker {}

impl Blocker {
    /// A block became active, or its list changed, at `now`: `open` are the windows there are.
    /// `kept` are executable names the user has answered about before (after a restart).
    pub fn begin(
        &mut self,
        _policy: &Policy,
        _open: &[AppWindow],
        _kept: &[String],
        _now: i64,
    ) -> Vec<Command> {
        Vec::new()
    }

    /// The block is lifted: forget everything, touch nothing more.
    pub fn end(&mut self) -> Vec<Command> {
        Vec::new()
    }

    /// A window came to the front or was restored. `action` is the list item's (close for limits
    /// and allow lists).
    pub fn window(
        &mut self,
        _policy: &Policy,
        _window: &AppWindow,
        _action: BlockAction,
        _now: i64,
    ) -> Vec<Command> {
        Vec::new()
    }

    /// The look asked for with [`Command::Check`].
    pub fn checked(&mut self, _window: isize, _state: Closing, _now: i64) -> Vec<Command> {
        Vec::new()
    }

    pub fn answered(&mut self, _reply: &Reply, _now: i64) -> Vec<Command> {
        Vec::new()
    }
}
