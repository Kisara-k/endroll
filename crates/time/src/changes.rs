//! The journal below the time record: every change to entries, projects, tags, rules and
//! assignments is recorded in `history.db` beside `time.db`, whichever program makes it, and
//! [`TimeApplier`] puts recorded states back.
//!
//! A program names who it is once ([`TimeDb::set_actor`]). Every write method records each row it
//! changes, with the row before and after, inside its own transaction and before the commit: a
//! change that cannot be recorded is not made. Activity periods are not recorded.
//!
//! Recorded targets are those of [`TARGET_KINDS`],
//! each with its row id and a JSON object of its fields; `None` means it did not exist. An entry
//! holds `tag_ids`, not tag names, and not `updated_ts`, which would make every later edit look
//! like a conflict.
//!
//! Countdown definitions join the same journal as `countdown` targets
//! ([`TimeDb::countdown_change`]). The recorder owns the countdowns, so [`TimeApplier`] does not
//! put them back; the viewer does, over the control pipe.
//!
//! Every change belongs to a request: the one of the surrounding [`TimeDb::in_request`] or
//! [`TimeDb::with_request`], else one of its own. The journal joins repeated edits of the user
//! that have no request into one row, which would let one undo take back several actions.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::fmt::Display;

use agent_kit::AgentName;
use agent_kit::history::{
    Applier, ChangeId, Journal, Merge, NewChange, Origin, RequestId, RequestState, Target,
};
use end_core::ipc::{CountdownAction, CountdownView};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::USER;
use crate::db::TimeDb;
use crate::error::{Error, Result, invalid};

/// The kinds of target this crate records and [`TimeApplier`] can put back.
pub const TARGET_KINDS: [&str; 10] = [
    "entry",
    "project",
    "tag",
    "rule",
    "assignment",
    "session",
    "schedule",
    "block_list",
    "todo",
    "time_goal",
];

/// Who makes the changes through a [`TimeDb`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Actor {
    pub origin: Origin,
    /// The program or agent. It leads the label of an agent's changes, and
    /// `tray` marks the user's changes made from the tray.
    pub name: String,
}

impl Actor {
    pub fn new(origin: Origin, name: impl Into<String>) -> Self {
        Self {
            origin,
            name: name.into(),
        }
    }

    /// An agent, by the name it gave.
    pub fn agent(name: &str) -> Self {
        let name = AgentName::new(name);
        Self::new(Origin::Agent(name), name.to_string())
    }

    /// How this actor is written in the `source` of rules and assignments.
    fn source(&self) -> &'static str {
        match self.origin {
            Origin::User => "user",
            Origin::AppAi => "app_ai",
            Origin::Agent(_) => "agent",
        }
    }

    fn label(&self, what: &str) -> String {
        let name = self.name.trim();
        match self.origin {
            Origin::Agent(_) if !name.is_empty() => format!("{name}: {what}"),
            Origin::User if name == "tray" => format!("Tray: {what}"),
            _ => what.to_string(),
        }
    }
}

impl Default for Actor {
    fn default() -> Self {
        Self::new(Origin::User, "viewer")
    }
}

/// The request that changes join.
#[derive(Debug, Clone)]
enum Scope {
    /// [`TimeDb::in_request`]: begun with the first change, so that a scope without one leaves
    /// no empty request.
    Own { text: String, id: Option<RequestId> },
    /// [`TimeDb::with_request`].
    Given(RequestId),
}

/// The journal state of one [`TimeDb`].
#[derive(Default)]
pub(crate) struct Recording {
    actor: RefCell<Actor>,
    scope: RefCell<Option<Scope>>,
    last: RefCell<Vec<ChangeId>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    Entry,
    Project,
    Tag,
    Rule,
    Assignment,
    /// Finished focus sessions with their goals and events; a running one counts as absent.
    Session,
    Schedule,
    /// With its items.
    BlockList,
    /// A deleted one counts as absent.
    Todo,
    TimeGoal,
}

impl Kind {
    fn name(self) -> &'static str {
        TARGET_KINDS[self as usize]
    }

    fn of(name: &str) -> Option<Self> {
        [
            Self::Entry,
            Self::Project,
            Self::Tag,
            Self::Rule,
            Self::Assignment,
            Self::Session,
            Self::Schedule,
            Self::BlockList,
            Self::Todo,
            Self::TimeGoal,
        ]
        .into_iter()
        .find(|k| k.name() == name)
    }
}

/// What one write touches. A write names each row before changing it ([`Changes::touch`]) or
/// right after creating it ([`Changes::created`]); what the row holds afterwards is read before
/// the commit. Rows that depend on a row are named before that row is deleted, so that undo,
/// which goes newest first, brings the parent back first.
#[derive(Default)]
pub(crate) struct Changes {
    rows: Vec<(Kind, i64, Option<String>)>,
    seen: HashSet<(Kind, i64)>,
    title: Option<String>,
}

impl Changes {
    pub(crate) fn touch(&mut self, conn: &Connection, kind: Kind, id: i64) -> Result<()> {
        if !self.seen.contains(&(kind, id)) {
            let before = snapshot(conn, kind, id)?;
            self.seen.insert((kind, id));
            self.rows.push((kind, id, before));
        }
        Ok(())
    }

    pub(crate) fn created(&mut self, kind: Kind, id: i64) {
        if self.seen.insert((kind, id)) {
            self.rows.push((kind, id, None));
        }
    }

    /// The text of the request this write makes, when the last change does not say it.
    pub(crate) fn title(&mut self, text: impl Into<String>) {
        self.title = Some(text.into());
    }

    /// The changes to record. New projects and tags come first, since other rows of the same
    /// write point at them.
    fn finish(self, conn: &Connection) -> Result<(Vec<Pending>, Option<String>)> {
        let mut parents = Vec::new();
        let mut rest = Vec::new();
        for (kind, id, before) in self.rows {
            let after = snapshot(conn, kind, id)?;
            if before == after {
                continue;
            }
            let new_parent = before.is_none() && matches!(kind, Kind::Project | Kind::Tag);
            let what = describe(kind, before.as_deref(), after.as_deref());
            let pending = Pending {
                target: Target::new(kind.name(), id.to_string()),
                before,
                after,
                what,
            };
            if new_parent {
                parents.push(pending);
            } else {
                rest.push(pending);
            }
        }
        parents.append(&mut rest);
        Ok((parents, self.title))
    }
}

struct Pending {
    target: Target,
    before: Option<String>,
    after: Option<String>,
    what: String,
}

/// A short sentence about one change.
fn describe(kind: Kind, before: Option<&str>, after: Option<&str>) -> String {
    let parse = |s: Option<&str>| s.and_then(|s| serde_json::from_str::<Value>(s).ok());
    let (before, after) = (parse(before), parse(after));
    let verb = match (&before, &after) {
        (None, _) => "Added",
        (_, None) => "Deleted",
        _ => "Changed",
    };
    let now = after.as_ref().or(before.as_ref());
    let field = |v: Option<&Value>, key: &str| {
        v.and_then(|v| v[key].as_str())
            .unwrap_or_default()
            .to_string()
    };
    match kind {
        Kind::Entry => {
            let verb = match (&before, &after) {
                (None, Some(a)) if a["end_ts"].is_null() => "Started timer",
                (Some(b), Some(a)) if b["end_ts"].is_null() && !a["end_ts"].is_null() => {
                    "Stopped timer"
                }
                _ => {
                    return match field(now, "description") {
                        d if d.is_empty() => format!("{verb} entry"),
                        d => format!("{verb} entry: {d}"),
                    };
                }
            };
            match field(now, "description") {
                d if d.is_empty() => verb.to_string(),
                d => format!("{verb}: {d}"),
            }
        }
        Kind::Project => format!("{verb} project {}", field(now, "name")),
        Kind::Tag => match (&before, &after) {
            (Some(_), Some(_)) => format!(
                "Renamed tag {} to {}",
                field(before.as_ref(), "name"),
                field(after.as_ref(), "name")
            ),
            _ => format!("{verb} tag {}", field(now, "name")),
        },
        Kind::Rule => format!("{verb} rule for \"{}\"", field(now, "pattern")),
        Kind::Assignment => match verb {
            "Added" => format!("Assigned {}", field(now, "app")),
            _ => format!("{verb} assignment of {}", field(now, "app")),
        },
        Kind::Session => match field(now, "intention") {
            i if i.is_empty() => format!("{verb} a focus session"),
            i => format!("{verb} the focus session: {i}"),
        },
        Kind::Schedule => match field(now, "name") {
            n if n.is_empty() => format!("{verb} a planned session"),
            n => format!("{verb} the planned session {n}"),
        },
        Kind::BlockList => format!("{verb} the list {}", field(now, "name")),
        Kind::Todo => {
            let done = |v: &Option<Value>| v.as_ref().is_some_and(|v| !v["done_ts"].is_null());
            let verb = match (verb, done(&before), done(&after)) {
                ("Changed", false, true) => "Ticked",
                ("Changed", true, false) => "Reopened",
                _ => verb,
            };
            format!("{verb} the to-do {}", field(now, "title"))
        }
        Kind::TimeGoal => format!("{verb} a time goal"),
    }
}

/// A journal failure as this crate's error; the message is meant for a person.
fn journal_error(e: agent_kit::history::Error) -> Error {
    Error::Invalid(e.to_string())
}

/// Takes back what was recorded for a write that did not happen.
fn retract(journal: &Journal, ids: &[ChangeId]) {
    for id in ids.iter().rev() {
        // Undoing a row that stayed behind would change nothing, so a failure is left as it is.
        let _ = journal.retract(*id);
    }
}

/// Puts the outer scope back when a scope ends, also by a panic.
struct Restore<'a>(&'a RefCell<Option<Scope>>, Option<Scope>);

impl Drop for Restore<'_> {
    fn drop(&mut self) {
        *self.0.borrow_mut() = self.1.take();
    }
}

impl TimeDb {
    /// Say who makes the changes from here on. A program calls this once after opening; one that
    /// acts for several (the viewer for the user, its AI and a connected agent) calls it before each.
    /// Without it the changes are the user's, made in the viewer.
    pub fn set_actor(&self, actor: Actor) {
        *self.recording.actor.borrow_mut() = actor;
    }

    /// The current actor as the `source` of a rule or an assignment: `user`, `app_ai`
    /// or `agent`.
    pub fn source(&self) -> &'static str {
        self.recording.actor.borrow().source()
    }

    /// The name of the agent that makes the changes; `None` for the user.
    pub(crate) fn agent_name(&self) -> Option<String> {
        let actor = self.recording.actor.borrow();
        matches!(actor.origin, Origin::Agent(_)).then(|| actor.name.clone())
    }

    /// The journal of this time record, for listing and undo. Opened on first use, so that a
    /// damaged `history.db` stops changes but neither reading nor the recording of activity.
    pub fn journal(&self) -> Result<&Journal> {
        if let Some(journal) = self.journal.get() {
            return Ok(journal);
        }
        let journal = Journal::open(&self.journal_path).map_err(journal_error)?;
        // What the setting `agent_access` was called before.
        journal
            .rename_setting("setting", "franziska_access", "agent_access")
            .map_err(journal_error)?;
        Ok(self.journal.get_or_init(|| journal))
    }

    /// The changes recorded by the last write, or by the last request scope as a whole.
    pub fn last_changes(&self) -> Vec<ChangeId> {
        self.recording.last.borrow().clone()
    }

    /// Run `f` with all its changes in one request with this text, led by the actor's name.
    /// Inside another scope the changes join that one.
    pub fn in_request<T, E: Display>(
        &self,
        text: &str,
        f: impl FnOnce(&TimeDb) -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E> {
        if self.recording.scope.borrow().is_some() {
            return f(self);
        }
        let text = self.recording.actor.borrow().label(text);
        self.recording.last.borrow_mut().clear();
        let restore = Restore(&self.recording.scope, None);
        *self.recording.scope.borrow_mut() = Some(Scope::Own { text, id: None });
        let out = f(self);
        let begun = match &*self.recording.scope.borrow() {
            Some(Scope::Own { id, .. }) => *id,
            _ => None,
        };
        drop(restore);
        if let Some(id) = begun {
            self.end_request(id, out.as_ref().err().map(ToString::to_string));
        }
        out
    }

    /// Run `f` with all its changes in the request `id`, which the caller began in
    /// [`TimeDb::journal`] and whose state the caller sets.
    pub fn with_request<T>(&self, id: RequestId, f: impl FnOnce(&TimeDb) -> T) -> T {
        self.recording.last.borrow_mut().clear();
        let outer = self.recording.scope.borrow_mut().replace(Scope::Given(id));
        let _restore = Restore(&self.recording.scope, outer);
        f(self)
    }

    /// The changes are made by now, so a failure to mark the request must not fail the call.
    fn end_request(&self, id: RequestId, failed: Option<String>) {
        let state = failed.map_or(RequestState::Done, RequestState::Stopped);
        if let Ok(journal) = self.journal() {
            let _ = journal.set_request_state(id, state);
        }
    }

    /// Run `f` in a `BEGIN IMMEDIATE` transaction and record what it changed before committing.
    /// Nothing is changed when `f` or the recording fails; the records are taken back when the
    /// commit fails.
    pub(crate) fn journaled<T>(
        &self,
        f: impl FnOnce(&Connection, &mut Changes) -> Result<T>,
    ) -> Result<T> {
        let scoped = self.recording.scope.borrow().is_some();
        if !scoped {
            self.recording.last.borrow_mut().clear();
        }
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        let mut changes = Changes::default();
        let out = f(&tx, &mut changes)?;
        let (pending, title) = changes.finish(&tx)?;
        if pending.is_empty() {
            tx.commit()?;
            return Ok(out);
        }
        let (request, own, ids) = self.record(pending, title)?;
        if let Err(e) = tx.commit().map_err(Error::from) {
            retract(self.journal()?, &ids);
            if own {
                self.end_request(request, Some(e.to_string()));
            }
            return Err(e);
        }
        if own {
            self.end_request(request, None);
        }
        self.recording.last.borrow_mut().extend(ids);
        Ok(out)
    }

    /// Write `pending`, which is not empty, to the journal in one step, all of it or nothing, so
    /// that a bulk write does not hold the database while it is noted row by row. The changes go
    /// into the request of the surrounding scope, or into one of their own (then `true`), which
    /// the caller ends.
    fn record(
        &self,
        pending: Vec<Pending>,
        title: Option<String>,
    ) -> Result<(RequestId, bool, Vec<ChangeId>)> {
        let journal = self.journal()?;
        let actor = self.recording.actor.borrow().clone();
        let scope = self.recording.scope.borrow().clone();
        let begin = |text: &str| {
            journal
                .begin_request(actor.origin, text)
                .map_err(journal_error)
        };
        let (request, own) = match scope {
            Some(Scope::Given(id)) | Some(Scope::Own { id: Some(id), .. }) => (id, false),
            Some(Scope::Own { text, id: None }) => {
                let id = begin(&text)?;
                *self.recording.scope.borrow_mut() = Some(Scope::Own { text, id: Some(id) });
                (id, false)
            }
            None => {
                let what = pending.last().map_or("", |p| p.what.as_str());
                let text = actor.label(title.as_deref().unwrap_or(what));
                (begin(&text)?, true)
            }
        };

        let changes = pending
            .into_iter()
            .map(|change| NewChange {
                request: Some(request),
                origin: actor.origin,
                label: actor.label(&change.what),
                target: change.target,
                before: change.before,
                after: change.after,
                depends_on: None,
            })
            .collect();
        match journal.record_many(changes) {
            Ok(ids) => Ok((request, own, ids)),
            Err(e) => {
                let e = journal_error(e);
                if own {
                    self.end_request(request, Some(e.to_string()));
                }
                Err(e)
            }
        }
    }
}

// ----- countdown definitions --------------------------------------------------------------------

/// What the journal holds of a countdown. Whether it runs, how much is left and which one the
/// tray shows are not part of it.
#[derive(Serialize)]
struct CountdownRow<'a> {
    name: &'a str,
    duration_ms: u64,
    repeat: bool,
    overtime: bool,
}

/// The change that gives the countdown `id` the definition of `view` again.
fn countdown_update(view: &CountdownView) -> CountdownAction {
    CountdownAction::Update {
        id: view.id,
        name: view.name.clone(),
        duration_ms: view.duration_ms,
        repeat: view.repeat,
        overtime: view.overtime,
    }
}

impl TimeDb {
    /// What the journal holds of a countdown, as the text it is recorded and compared as.
    pub fn countdown_content(view: &CountdownView) -> Result<String> {
        let row = CountdownRow {
            name: &view.name,
            duration_ms: view.duration_ms,
            repeat: view.repeat,
            overtime: view.overtime,
        };
        Ok(json(Some(row))?.unwrap_or_default())
    }

    /// Record that the definition of the countdown `id` went from `before` to `after` (`None`:
    /// it did not exist), made by the current actor in the current request. `None` is returned,
    /// and nothing recorded, when the two are the same definition.
    pub fn countdown_record(
        &self,
        id: u64,
        before: Option<&CountdownView>,
        after: Option<&CountdownView>,
    ) -> Result<Option<ChangeId>> {
        if self.recording.scope.borrow().is_none() {
            self.recording.last.borrow_mut().clear();
        }
        let content = |view: Option<&CountdownView>| view.map(Self::countdown_content).transpose();
        let (old, new) = (content(before)?, content(after)?);
        if old == new {
            return Ok(None);
        }
        let verb = match (&old, &new) {
            (None, _) => "Added",
            (_, None) => "Removed",
            _ => "Changed",
        };
        let name = after.or(before).map_or("", |v| v.name.as_str());
        let name = if name.is_empty() { "Timer" } else { name };
        let pending = Pending {
            target: Target::new("countdown", id.to_string()),
            before: old,
            after: new,
            what: format!("{verb} the countdown {name}"),
        };
        let (request, own, ids) = self.record(vec![pending], None)?;
        if own {
            self.end_request(request, None);
        }
        self.recording.last.borrow_mut().extend(ids.iter().copied());
        Ok(ids.first().copied())
    }

    /// Make a countdown change and record what it does to the definitions. `run` hands a change
    /// to the recorder and returns the countdowns afterwards; `before` is the countdown an
    /// update or removal names, as it is now. Starting, pausing and choosing the shown one are
    /// handed on unrecorded. A change that cannot be recorded is not kept.
    pub fn countdown_change<E: From<Error>>(
        &self,
        action: &CountdownAction,
        before: Option<&CountdownView>,
        mut run: impl FnMut(&CountdownAction) -> std::result::Result<Vec<CountdownView>, E>,
    ) -> std::result::Result<Vec<CountdownView>, E> {
        match (action, before) {
            (CountdownAction::Add { .. }, _) => {
                // A journal that cannot be opened refuses the change before it is made.
                self.journal()?;
                let list = run(action)?;
                // The new countdown has the highest id.
                if let Some(added) = list.iter().max_by_key(|c| c.id)
                    && let Err(e) = self.countdown_record(added.id, None, Some(added))
                {
                    let _ = run(&CountdownAction::Remove { id: added.id });
                    return Err(e.into());
                }
                Ok(list)
            }
            (CountdownAction::Update { id, .. }, Some(before)) => {
                self.journal()?;
                let list = run(action)?;
                if let Some(after) = list.iter().find(|c| c.id == *id)
                    && let Err(e) = self.countdown_record(*id, Some(before), Some(after))
                {
                    let _ = run(&countdown_update(before));
                    return Err(e.into());
                }
                Ok(list)
            }
            (CountdownAction::Remove { id }, Some(before)) => {
                // Recorded first: a removed countdown could not be brought back under its id.
                let recorded = self.countdown_record(*id, Some(before), None)?;
                let out = run(action);
                if out.is_err()
                    && let Some(change) = recorded
                {
                    retract(self.journal()?, &[change]);
                    self.recording.last.borrow_mut().retain(|c| *c != change);
                }
                out
            }
            _ => run(action),
        }
    }
}

// ----- rows as JSON ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
struct EntryRow {
    id: i64,
    start_ts: i64,
    end_ts: Option<i64>,
    project_id: Option<i64>,
    description: String,
    owner: String,
    created_by: String,
    created_ts: i64,
    tag_ids: Vec<i64>,
    #[serde(default)]
    session_id: Option<i64>,
    #[serde(default)]
    todo_id: Option<i64>,
}

#[derive(Serialize, Deserialize)]
struct ProjectRow {
    id: i64,
    name: String,
    color: String,
    archived: bool,
    created_ts: i64,
    #[serde(default)]
    why: String,
    #[serde(default)]
    is_break: bool,
}

#[derive(Serialize, Deserialize)]
struct TagRow {
    id: i64,
    name: String,
}

#[derive(Serialize, Deserialize)]
struct RuleRow {
    id: i64,
    project_id: i64,
    field: String,
    pattern: String,
    priority: i64,
    enabled: bool,
    from_ts: Option<i64>,
    source: String,
}

#[derive(Serialize, Deserialize)]
struct AssignmentRow {
    id: i64,
    start_ts: i64,
    end_ts: i64,
    app: String,
    title: Option<String>,
    project_id: i64,
    source: String,
    created_ts: i64,
    #[serde(default)]
    site: Option<String>,
}

/// Keys in order, as the journal's field merge writes them.
fn json<T: Serialize>(row: Option<T>) -> Result<Option<String>> {
    let Some(row) = row else { return Ok(None) };
    let sorted = serde_json::to_value(row)
        .and_then(serde_json::from_value::<BTreeMap<String, Value>>)
        .and_then(|map| serde_json::to_string(&map));
    match sorted {
        Ok(text) => Ok(Some(text)),
        Err(e) => invalid(format!("a change could not be written down: {e}")),
    }
}

/// What the journal holds of the row, or `None` when there is no such row.
fn snapshot(conn: &Connection, kind: Kind, id: i64) -> Result<Option<String>> {
    match kind {
        Kind::Entry => {
            let row = conn
                .prepare_cached(
                    "SELECT start_ts, end_ts, project_id, description, owner, created_by,
                            created_ts, session_id, todo_id
                     FROM entries WHERE id = ?1",
                )?
                .query_row(params![id], |r| {
                    Ok(EntryRow {
                        id,
                        start_ts: r.get(0)?,
                        end_ts: r.get(1)?,
                        project_id: r.get(2)?,
                        description: r.get(3)?,
                        owner: r.get(4)?,
                        created_by: r.get(5)?,
                        created_ts: r.get(6)?,
                        tag_ids: Vec::new(),
                        session_id: r.get(7)?,
                        todo_id: r.get(8)?,
                    })
                })
                .optional()?;
            let Some(mut row) = row else { return Ok(None) };
            row.tag_ids = conn
                .prepare_cached(
                    "SELECT tag_id FROM entry_tags WHERE entry_id = ?1 ORDER BY tag_id",
                )?
                .query_map(params![id], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            json(Some(row))
        }
        Kind::Project => json(
            conn.prepare_cached(
                "SELECT name, color, archived, created_ts, why, is_break
                 FROM projects WHERE id = ?1",
            )?
            .query_row(params![id], |r| {
                Ok(ProjectRow {
                    id,
                    name: r.get(0)?,
                    color: r.get(1)?,
                    archived: r.get(2)?,
                    created_ts: r.get(3)?,
                    why: r.get(4)?,
                    is_break: r.get(5)?,
                })
            })
            .optional()?,
        ),
        Kind::Tag => json(
            conn.prepare_cached("SELECT name FROM tags WHERE id = ?1")?
                .query_row(params![id], |r| {
                    Ok(TagRow {
                        id,
                        name: r.get(0)?,
                    })
                })
                .optional()?,
        ),
        Kind::Rule => json(
            conn.prepare_cached(
                "SELECT project_id, field, pattern, priority, enabled, from_ts, source
                 FROM rules WHERE id = ?1",
            )?
            .query_row(params![id], |r| {
                Ok(RuleRow {
                    id,
                    project_id: r.get(0)?,
                    field: r.get(1)?,
                    pattern: r.get(2)?,
                    priority: r.get(3)?,
                    enabled: r.get(4)?,
                    from_ts: r.get(5)?,
                    source: r.get(6)?,
                })
            })
            .optional()?,
        ),
        Kind::Assignment => json(
            conn.prepare_cached(
                "SELECT start_ts, end_ts, app, title, project_id, source, created_ts, site
                 FROM assignments WHERE id = ?1",
            )?
            .query_row(params![id], |r| {
                Ok(AssignmentRow {
                    id,
                    start_ts: r.get(0)?,
                    end_ts: r.get(1)?,
                    app: r.get(2)?,
                    title: r.get(3)?,
                    project_id: r.get(4)?,
                    source: r.get(5)?,
                    created_ts: r.get(6)?,
                    site: r.get(7)?,
                })
            })
            .optional()?,
        ),
        _ => match rows::snapshot(conn, kind, id) {
            Some(row) => json(row?),
            None => Ok(None),
        },
    }
}

// ----- putting rows back ------------------------------------------------------------------------

/// The time record's side of undo: reads and writes the targets of [`TARGET_KINDS`] without
/// recording. The history calls it: `db.journal()?.undo_request(id, origin, &TimeApplier::new(&db))`.
///
/// It refuses, with a sentence, what would break the record or change rows nobody asked about:
/// removing a project or tag that is still used, a name or a running timer that is taken, a
/// project that is gone. An undo stops at the first refusal.
pub struct TimeApplier<'a>(&'a TimeDb);

impl<'a> TimeApplier<'a> {
    pub fn new(db: &'a TimeDb) -> Self {
        Self(db)
    }
}

fn key(target: &Target) -> std::result::Result<(Kind, i64), String> {
    match (Kind::of(&target.kind), target.id.parse()) {
        (Some(kind), Ok(id)) => Ok((kind, id)),
        _ => Err(format!(
            "The time record holds no {} \"{}\".",
            target.kind, target.id
        )),
    }
}

impl Applier for TimeApplier<'_> {
    fn current(&self, target: &Target) -> std::result::Result<Option<String>, String> {
        let (kind, id) = key(target)?;
        snapshot(&self.0.conn, kind, id).map_err(|e| e.to_string())
    }

    fn apply(&self, target: &Target, content: Option<&str>) -> std::result::Result<(), String> {
        let (kind, id) = key(target)?;
        self.0
            .write(|c| match content {
                Some(content) => put(c, kind, id, content),
                None => remove(c, kind, id),
            })
            .map_err(|e| e.to_string())
    }

    fn rename(&self, _from: &Target, _to: &Target) -> std::result::Result<(), String> {
        Err("Records of the time record are never moved.".to_string())
    }

    fn merge(&self, _target: &Target) -> Merge {
        Merge::Fields
    }
}

fn exists(conn: &Connection, sql: &str, args: impl rusqlite::Params) -> Result<bool> {
    let found: bool = conn.query_row(&format!("SELECT EXISTS ({sql})"), args, |r| r.get(0))?;
    Ok(found)
}

fn remove(conn: &Connection, kind: Kind, id: i64) -> Result<()> {
    if rows::remove(conn, kind, id)? {
        return Ok(());
    }
    // Removing these would change or delete the rows that point at them, without a record.
    let (table, users) = match kind {
        Kind::Entry => ("entries", None),
        Kind::Project => (
            "projects",
            Some((
                "SELECT 1 FROM entries WHERE project_id = ?1
                 UNION ALL SELECT 1 FROM rules WHERE project_id = ?1
                 UNION ALL SELECT 1 FROM assignments WHERE project_id = ?1
                 UNION ALL SELECT 1 FROM focus_sessions WHERE project_id = ?1
                 UNION ALL SELECT 1 FROM focus_schedules WHERE project_id = ?1
                 UNION ALL SELECT 1 FROM todos WHERE project_id = ?1 AND deleted_ts IS NULL
                 UNION ALL SELECT 1 FROM time_goals
                    WHERE field = 'project' AND value = CAST(?1 AS TEXT)",
                "the project is still used by entries, rules, assignments, sessions, to-dos or \
                 time goals",
            )),
        ),
        Kind::Tag => (
            "tags",
            Some((
                "SELECT 1 FROM entry_tags WHERE tag_id = ?1",
                "the tag is still on entries",
            )),
        ),
        Kind::Rule => ("rules", None),
        Kind::Assignment => ("assignments", None),
        _ => return Ok(()),
    };
    if let Some((sql, why)) = users
        && exists(conn, sql, params![id])?
    {
        return invalid(format!("That cannot be removed: {why}."));
    }
    conn.execute(&format!("DELETE FROM {table} WHERE id = ?1"), params![id])?;
    Ok(())
}

fn row<T: DeserializeOwned>(content: &str) -> Result<T> {
    match serde_json::from_str(content) {
        Ok(row) => Ok(row),
        Err(e) => invalid(format!("The recorded state could not be read: {e}")),
    }
}

fn project_must_be_there(conn: &Connection, id: i64) -> Result<()> {
    if !exists(conn, "SELECT 1 FROM projects WHERE id = ?1", params![id])? {
        return invalid("The project it belongs to no longer exists.");
    }
    Ok(())
}

fn put(conn: &Connection, kind: Kind, id: i64, content: &str) -> Result<()> {
    if rows::put(conn, kind, id, content)? {
        return Ok(());
    }
    match kind {
        Kind::Entry => put_entry(conn, id, row(content)?),
        Kind::Project => {
            let p: ProjectRow = row(content)?;
            let name_key = p.name.to_lowercase();
            if exists(
                conn,
                "SELECT 1 FROM projects WHERE name_key = ?1 AND id <> ?2",
                params![name_key, id],
            )? {
                return invalid(format!("Another project is named '{}' now.", p.name));
            }
            conn.execute(
                "INSERT INTO projects (id, name, name_key, color, archived, created_ts, why,
                                       is_break)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT (id) DO UPDATE SET name = ?2, name_key = ?3, color = ?4,
                     archived = ?5, created_ts = ?6, why = ?7, is_break = ?8",
                params![
                    id,
                    p.name,
                    name_key,
                    p.color,
                    p.archived,
                    p.created_ts,
                    p.why,
                    p.is_break
                ],
            )?;
            Ok(())
        }
        Kind::Tag => {
            let t: TagRow = row(content)?;
            let name_key = t.name.to_lowercase();
            if exists(
                conn,
                "SELECT 1 FROM tags WHERE name_key = ?1 AND id <> ?2",
                params![name_key, id],
            )? {
                return invalid(format!("Another tag is named '{}' now.", t.name));
            }
            conn.execute(
                "INSERT INTO tags (id, name, name_key) VALUES (?1, ?2, ?3)
                 ON CONFLICT (id) DO UPDATE SET name = ?2, name_key = ?3",
                params![id, t.name, name_key],
            )?;
            Ok(())
        }
        Kind::Rule => {
            let r: RuleRow = row(content)?;
            project_must_be_there(conn, r.project_id)?;
            conn.execute(
                "INSERT INTO rules
                     (id, project_id, field, pattern, priority, enabled, from_ts, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT (id) DO UPDATE SET project_id = ?2, field = ?3, pattern = ?4,
                     priority = ?5, enabled = ?6, from_ts = ?7, source = ?8",
                params![
                    id,
                    r.project_id,
                    r.field,
                    r.pattern,
                    r.priority,
                    r.enabled,
                    r.from_ts,
                    r.source
                ],
            )?;
            Ok(())
        }
        Kind::Assignment => {
            let a: AssignmentRow = row(content)?;
            project_must_be_there(conn, a.project_id)?;
            conn.execute(
                "INSERT INTO assignments
                     (id, start_ts, end_ts, app, title, project_id, source, created_ts, site)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT (id) DO UPDATE SET start_ts = ?2, end_ts = ?3, app = ?4,
                     title = ?5, project_id = ?6, source = ?7, created_ts = ?8,
                     site = ?9",
                params![
                    id,
                    a.start_ts,
                    a.end_ts,
                    a.app,
                    a.title,
                    a.project_id,
                    a.source,
                    a.created_ts,
                    a.site
                ],
            )?;
            Ok(())
        }
        _ => Ok(()),
    }
}

/// An entry that was deleted comes back even when its project or a tag is gone by now, without
/// it; a change to an entry that exists is refused instead, so that it is not half done.
fn put_entry(conn: &Connection, id: i64, mut e: EntryRow) -> Result<()> {
    let there = exists(conn, "SELECT 1 FROM entries WHERE id = ?1", params![id])?;
    if let Some(project) = e.project_id {
        if there {
            project_must_be_there(conn, project)?;
        } else if project_must_be_there(conn, project).is_err() {
            e.project_id = None;
        }
    }
    if let Some(session) = e.session_id
        && !exists(
            conn,
            "SELECT 1 FROM focus_sessions WHERE id = ?1",
            params![session],
        )?
    {
        // The session was deleted since; the time stays.
        e.session_id = None;
    }
    if e.end_ts.is_some_and(|end| end < e.start_ts) {
        return invalid("The entry would end before it starts.");
    }
    if e.end_ts.is_none()
        && exists(
            conn,
            "SELECT 1 FROM entries WHERE owner = ?1 AND end_ts IS NULL AND id <> ?2",
            params![e.owner, id],
        )?
    {
        let whose = match e.owner.as_str() {
            USER => "Another timer of yours".to_string(),
            agent => format!("Another timer of {agent}"),
        };
        return invalid(format!("{whose} is running now."));
    }
    conn.execute(
        "INSERT INTO entries (id, start_ts, end_ts, project_id, description, owner, created_by,
                              created_ts, updated_ts, session_id, todo_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT (id) DO UPDATE SET start_ts = ?2, end_ts = ?3, project_id = ?4,
             description = ?5, owner = ?6, created_by = ?7, created_ts = ?8, updated_ts = ?9,
             session_id = ?10, todo_id = ?11",
        params![
            id,
            e.start_ts,
            e.end_ts,
            e.project_id,
            e.description,
            e.owner,
            e.created_by,
            e.created_ts,
            end_core::now_ms(),
            e.session_id,
            e.todo_id
        ],
    )?;
    conn.execute("DELETE FROM entry_tags WHERE entry_id = ?1", params![id])?;
    for tag in e.tag_ids {
        let added = conn.execute(
            "INSERT INTO entry_tags (entry_id, tag_id) SELECT ?1, id FROM tags WHERE id = ?2",
            params![id, tag],
        )?;
        if added == 0 && there {
            return invalid("A tag of the entry no longer exists.");
        }
    }
    Ok(())
}

mod rows;
pub(crate) use rows::next_number;

#[cfg(test)]
mod tests;
