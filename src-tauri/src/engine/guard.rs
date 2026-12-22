//! What a request of the Assistant needs from the time record below the everyday operations: the
//! guard over destructive work (R49) and the journal request its changes join.
//!
//! The guard is here and not in the prompt, so no model can talk its way past it. A deletion is
//! free when the user's own words named what goes, or while the request has deleted at most
//! [`DELETE_LIMIT`] things they did not name. Beyond that the whole call waits for a yes and
//! nothing in it is deleted. Erasing history, deleting screenshots and lowering a retention limit
//! are destructive too; the Assistant has no tool for any of them.

use end_time::history::{Origin, RequestId, RequestState};
use end_time::{Entry, Error};
use serde::{Deserialize, Serialize};

use super::{Caller, Engine, Result};

/// How many entries, projects, tags, rules or assignments one request may delete without the user
/// having named them.
pub const DELETE_LIMIT: usize = 5;

impl Caller {
    /// Endroll's own AI.
    pub const ASSISTANT: Caller = Caller {
        created_by: "assistant",
        source: "app_ai",
    };
}

/// One thing a call would delete.
#[derive(Debug, Clone, PartialEq)]
pub struct Target {
    /// `entry/3`, the same form the journal uses.
    pub key: String,
    /// What a person calls it.
    pub label: String,
    /// The user's own words name it.
    pub named: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    Allow,
    /// The user has to say yes first.
    Ask,
    /// The user said no once: nothing more they did not name is deleted.
    Declined,
}

/// What the request has deleted without being named, and what the user allowed.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Guard {
    pub touched: Vec<String>,
    pub approved: Vec<String>,
    pub declined: bool,
}

impl Guard {
    fn unfree<'a>(&'a self, targets: &'a [Target]) -> impl Iterator<Item = &'a Target> {
        targets.iter().filter(|t| {
            !t.named && !self.approved.contains(&t.key) && !self.touched.contains(&t.key)
        })
    }

    pub fn check(&self, targets: &[Target]) -> Verdict {
        match self.unfree(targets).count() {
            0 => Verdict::Allow,
            _ if self.declined => Verdict::Declined,
            n if self.touched.len() + n > DELETE_LIMIT => Verdict::Ask,
            _ => Verdict::Allow,
        }
    }

    /// Count what was deleted without being named.
    pub fn deleted(&mut self, targets: &[Target]) {
        let fresh: Vec<String> = self.unfree(targets).map(|t| t.key.clone()).collect();
        self.touched.extend(fresh);
    }

    pub fn approve(&mut self, targets: &[Target]) {
        self.approved.extend(targets.iter().map(|t| t.key.clone()));
    }
}

/// True when `name` stands as words of its own in what the user wrote.
pub fn mentions(words: &str, name: &str) -> bool {
    let (words, name) = (words.to_lowercase(), name.trim().to_lowercase());
    if name.is_empty() {
        return false;
    }
    words.match_indices(&name).any(|(at, _)| {
        let before = words[..at].chars().next_back();
        let after = words[at + name.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

fn journal_error(e: end_time::history::Error) -> Error {
    Error::Invalid(e.to_string())
}

impl Engine {
    /// One entry by id.
    pub fn entry(&self, id: i64) -> Result<Option<Entry>> {
        self.time(|db| db.entry(id))
    }

    /// Begin the journal request the changes of one request of the Assistant join.
    pub fn journal_begin(&self, text: &str) -> Result<i64> {
        self.time(|db| {
            db.journal()?
                .begin_request(Origin::AppAi, text)
                .map(|id| id.0)
                .map_err(journal_error)
        })
    }

    /// An open journal request cannot be undone, so it is open only while work is running.
    pub fn journal_state(&self, id: i64, state: RequestState) -> Result<()> {
        self.time(|db| {
            db.journal()?
                .set_request_state(RequestId(id), state)
                .map_err(journal_error)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn targets(from: usize, to: usize, named: bool) -> Vec<Target> {
        (from..to)
            .map(|i| Target {
                key: format!("entry/{i}"),
                label: String::new(),
                named,
            })
            .collect()
    }

    #[test]
    fn assistant_guard_asks_only_past_five_unnamed_deletions() {
        let mut guard = Guard::default();
        assert_eq!(guard.check(&targets(0, 5, false)), Verdict::Allow);
        assert_eq!(guard.check(&targets(0, 6, false)), Verdict::Ask);
        assert_eq!(guard.check(&targets(0, 60, true)), Verdict::Allow);
        guard.deleted(&targets(0, 5, false));
        assert_eq!(guard.check(&targets(5, 6, false)), Verdict::Ask);
        guard.approve(&targets(5, 6, false));
        assert_eq!(guard.check(&targets(5, 6, false)), Verdict::Allow);
        guard.declined = true;
        assert_eq!(guard.check(&targets(9, 10, false)), Verdict::Declined);
        assert_eq!(guard.check(&targets(9, 10, true)), Verdict::Allow);
    }

    #[test]
    fn assistant_guard_names_are_whole_words() {
        assert!(mentions("Delete the Blender project", "blender"));
        assert!(!mentions("Delete the Blenders", "blender"));
        assert!(!mentions("Delete it", ""));
    }
}
