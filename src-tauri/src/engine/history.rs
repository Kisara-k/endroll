//! The history of changes: who is acting, what the journal holds in words for the History view,
//! and undo, redo, conflict resolution and erasing. The journal decides what an undo writes; the
//! applier here hands each target to the side that owns it, without recording, under the time
//! record's lock. Lock order: time record, then settings.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use end_time::history::{
    Applier, ChangeId, ChangeRow, Conflict, Filter, Journal, Keep, Merge, Origin, RequestId,
    RequestRow, RequestState, Target,
};
use end_time::{Actor, Error, TARGET_KINDS, TimeApplier, TimeDb};
use serde::Serialize;
use serde_json::{Value, json};

use super::settings::{SETTING, owner_only, setting_name};
use super::{Data, Engine, Result};

pub const HISTORY_CHANGED: &str = "history-changed";

/// Versions looked up per call to name the project or value of a change; each look-up reads the
/// journal once, so a very long request shows the rest with their shorter text.
const LOOKUPS: usize = 100;

/// Who is acting through the engine, when it is not the person at the window.
#[derive(Clone)]
pub(super) struct Acting {
    pub actor: Actor,
    /// The journal request every change joins; its owner sets its state.
    pub request: Option<RequestId>,
}

thread_local! {
    static ACTING: RefCell<Option<Acting>> = const { RefCell::new(None) };
}

struct Restore(Option<Acting>);

impl Drop for Restore {
    fn drop(&mut self) {
        ACTING.with(|a| *a.borrow_mut() = self.0.take());
    }
}

pub(super) fn current_acting() -> Option<Acting> {
    ACTING.with(|a| a.borrow().clone())
}

/// The origin of what happens now.
pub(super) fn current_origin() -> Origin {
    current_acting().map_or(Origin::User, |a| a.actor.origin)
}

/// Changes a call made, to be announced once no lock is held.
pub(super) struct Noted {
    pub ids: Vec<ChangeId>,
    /// The sentence of the Undo notice; only for changes made in the viewer by the person.
    pub notice: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum WhoKind {
    You,
    Tray,
    AppAi,
    Agent,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Who {
    pub kind: WhoKind,
    /// The agent's name; empty otherwise.
    pub name: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct ChangeView {
    pub id: i64,
    pub request: Option<i64>,
    /// RFC 3339, UTC.
    pub at: String,
    pub who: Who,
    pub text: String,
    pub undone: bool,
    pub erased: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum HistoryItem {
    /// An action with several changes, or one that stopped or is still working.
    Request {
        id: i64,
        at: String,
        who: Who,
        text: String,
        /// `open`, `done` or `stopped`.
        state: &'static str,
        reason: Option<String>,
        changes: usize,
        undone: usize,
    },
    Change(ChangeView),
}

#[derive(Serialize, Debug)]
pub struct HistoryPage {
    /// Newest first.
    pub items: Vec<HistoryItem>,
    /// Older actions exist beyond the limit.
    pub more: bool,
}

/// One value that was edited again after the change being undone.
#[derive(Serialize, Debug)]
pub struct FieldView {
    pub name: String,
    /// Project and tag ids come as names.
    pub current: Value,
    pub wanted: Value,
}

#[derive(Serialize, Debug)]
pub struct ConflictView {
    /// Handed back to [`Engine::history_resolve`].
    pub conflict: Conflict,
    pub text: String,
    /// Where the two states differ; empty when one of them does not exist.
    pub fields: Vec<FieldView>,
}

#[derive(Serialize, Debug)]
pub struct UndoResult {
    pub undone: Vec<i64>,
    pub conflicts: Vec<ConflictView>,
}

#[derive(serde::Deserialize, Debug, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Current,
    Wanted,
}

/// The names the time record has now.
#[derive(Default)]
struct Names {
    projects: HashMap<i64, String>,
    tags: HashMap<i64, String>,
}

impl Names {
    fn read(db: &TimeDb) -> end_time::Result<Names> {
        Ok(Names {
            projects: db
                .projects(true)?
                .into_iter()
                .map(|p| (p.id, p.name))
                .collect(),
            tags: db.tags()?.into_iter().map(|t| (t.id, t.name)).collect(),
        })
    }
}

pub(super) fn history_error(e: end_time::history::Error) -> Error {
    Error::Invalid(e.to_string())
}

/// The text without the name its actor was written with.
fn strip_actor(text: &str, origin: Origin, undo: bool) -> (&str, Option<&str>) {
    match origin {
        Origin::Agent(_) if !undo => match text.split_once(": ") {
            Some((name, rest)) => (rest, Some(name)),
            None => (text, None),
        },
        _ => match text.strip_prefix("Tray: ") {
            Some(rest) => (rest, Some("tray")),
            None => (text, None),
        },
    }
}

/// How often the label says "Undo: ", and what is left.
fn undo_depth(mut label: &str) -> (usize, &str) {
    let mut depth = 0;
    while let Some(rest) = label.strip_prefix("Undo: ") {
        label = rest;
        depth += 1;
    }
    (depth, label)
}

fn who(origin: Origin, label: &str) -> Who {
    let (depth, label) = undo_depth(label);
    let (_, name) = strip_actor(label, origin, depth > 0);
    let (kind, name) = match origin {
        Origin::User if depth == 0 && name == Some("tray") => (WhoKind::Tray, ""),
        Origin::User => (WhoKind::You, ""),
        Origin::AppAi => (WhoKind::AppAi, ""),
        // Changes from before the origin held the name have it in their label only.
        Origin::Agent(agent) => (
            WhoKind::Agent,
            match agent.as_str() {
                "" => name.unwrap_or("An agent"),
                given => given,
            },
        ),
    };
    Who {
        kind,
        name: name.to_string(),
    }
}

/// A journal label as a plain sentence, with the project when it is known.
fn plain(label: &str, origin: Origin, project: Option<&str>) -> String {
    let (depth, rest) = undo_depth(label);
    let (rest, _) = strip_actor(rest, origin, depth > 0);
    let text = sentence(rest, project);
    match depth {
        0 => text,
        d if d % 2 == 1 => format!("Undid: {text}"),
        _ => format!("Redid: {text}"),
    }
}

fn sentence(label: &str, project: Option<&str>) -> String {
    let on = project.map(|p| format!(" on {p}")).unwrap_or_default();
    let entry = |verb: &str, rest: &str| match rest.strip_prefix(": ") {
        Some(description) => format!("{verb}{on}: {description}"),
        None => format!("{verb}{on}"),
    };
    for (from, to) in [
        ("Started timer", "Started the timer"),
        ("Stopped timer", "Stopped the timer"),
        ("Added entry", "Added an entry"),
        ("Changed entry", "Changed an entry"),
        ("Deleted entry", "Deleted an entry"),
    ] {
        if let Some(rest) = label.strip_prefix(from)
            && (rest.is_empty() || rest.starts_with(": "))
        {
            return entry(to, rest);
        }
    }
    for (from, to) in [
        ("Added project ", "Added the project "),
        ("Changed project ", "Changed the project "),
        ("Deleted project ", "Deleted the project "),
        ("Added tag ", "Added the tag "),
        ("Deleted tag ", "Deleted the tag "),
        ("Renamed tag ", "Renamed the tag "),
        ("Added rule for ", "Added a rule for "),
        ("Changed rule for ", "Changed a rule for "),
        ("Deleted rule for ", "Deleted a rule for "),
        ("Changed assignment of ", "Changed the assignment of "),
        ("Deleted assignment of ", "Deleted the assignment of "),
    ] {
        if let Some(rest) = label.strip_prefix(from) {
            return format!("{to}{rest}");
        }
    }
    match (label.strip_prefix("Assigned "), project) {
        (Some(app), Some(project)) => format!("Assigned {app} to {project}"),
        _ => label.to_string(),
    }
}

/// Turns journal rows into what the view shows, reading at most [`LOOKUPS`] versions.
struct Words<'a> {
    journal: &'a Journal,
    names: Names,
    lookups: usize,
}

impl<'a> Words<'a> {
    fn new(db: &'a TimeDb) -> end_time::Result<Words<'a>> {
        Ok(Words {
            journal: db.journal()?,
            names: Names::read(db)?,
            lookups: 0,
        })
    }

    /// What the target held after this change; for a deletion, before it.
    fn content(&mut self, row: &ChangeRow) -> Option<Value> {
        if self.lookups >= LOOKUPS {
            return None;
        }
        self.lookups += 1;
        let versions = self.journal.versions(&row.target).ok()?;
        let at = versions.iter().position(|v| v.change == row.id)?;
        let version = if row.deleted {
            versions.get(at + 1)
        } else {
            versions.get(at)
        };
        serde_json::from_str(version?.content.as_deref()?).ok()
    }

    fn text(&mut self, row: &ChangeRow) -> String {
        if row.erased {
            return "An erased change".to_string();
        }
        let kind = row.target.kind.as_str();
        if kind == SETTING {
            let value = self.content(row);
            let text = plain(&row.label, row.origin, None);
            return match value {
                Some(Value::Bool(on)) => format!("{text}: {}", if on { "on" } else { "off" }),
                Some(Value::Number(n)) => format!("{text} to {n}"),
                Some(Value::String(s)) if !s.is_empty() => {
                    format!("{text} to {}", s.replace('_', " "))
                }
                _ => text,
            };
        }
        let project = matches!(kind, "entry" | "assignment")
            .then(|| self.content(row))
            .flatten()
            .and_then(|v| v["project_id"].as_i64())
            .and_then(|id| self.names.projects.get(&id).cloned());
        plain(&row.label, row.origin, project.as_deref())
    }

    fn view(&mut self, row: &ChangeRow) -> ChangeView {
        ChangeView {
            id: row.id.0,
            request: row.request.map(|r| r.0),
            at: row.at.clone(),
            who: who(row.origin, &row.label),
            text: self.text(row),
            undone: row.undone_by.is_some(),
            erased: row.erased,
        }
    }

    /// A value of a conflict as a person reads it.
    fn named(&self, field: &str, value: &Value) -> Value {
        let name = |map: &HashMap<i64, String>, v: &Value| {
            v.as_i64()
                .map(|id| json!(map.get(&id).map_or("(deleted)", String::as_str)))
        };
        match (field, value) {
            ("project_id", v) => name(&self.names.projects, v).unwrap_or_else(|| v.clone()),
            ("tag_ids", Value::Array(ids)) => ids
                .iter()
                .filter_map(|v| name(&self.names.tags, v))
                .collect(),
            _ => value.clone(),
        }
    }

    fn conflict(&mut self, conflict: Conflict, row: Option<&ChangeRow>) -> ConflictView {
        let text = row.map(|r| self.text(r)).unwrap_or_default();
        let parse = |s: &Option<String>| s.as_deref().and_then(|s| serde_json::from_str(s).ok());
        let current: Option<Value> = parse(&conflict.current);
        let wanted: Option<Value> = parse(&conflict.wanted);
        let mut fields = Vec::new();
        if let (Some(current), Some(wanted)) = (current, wanted) {
            match (current.as_object(), wanted.as_object()) {
                (Some(now), Some(then)) => {
                    for (key, value) in now {
                        let other = then.get(key).unwrap_or(&Value::Null);
                        if value != other {
                            fields.push(FieldView {
                                name: key.clone(),
                                current: self.named(key, value),
                                wanted: self.named(key, other),
                            });
                        }
                    }
                }
                _ => fields.push(FieldView {
                    name: match conflict.target.kind.as_str() {
                        SETTING => setting_name(&conflict.target.id),
                        other => other.to_string(),
                    },
                    current,
                    wanted,
                }),
            }
        }
        ConflictView {
            conflict,
            text,
            fields,
        }
    }
}

/// Hands each target of an undo to the side that owns it.
struct EngineApplier<'a> {
    engine: &'a Engine,
    time: TimeApplier<'a>,
}

fn unknown(target: &Target) -> String {
    format!("This version of Endroll cannot undo a {}.", target.kind)
}

impl Applier for EngineApplier<'_> {
    fn current(&self, target: &Target) -> std::result::Result<Option<String>, String> {
        match target.kind.as_str() {
            SETTING => self.engine.setting_content(&target.id),
            "countdown" => self.engine.countdown_content(&target.id),
            k if TARGET_KINDS.contains(&k) => self.time.current(target),
            _ => Err(unknown(target)),
        }
    }

    fn apply(&self, target: &Target, content: Option<&str>) -> std::result::Result<(), String> {
        match target.kind.as_str() {
            SETTING => {
                if owner_only(&target.id) && current_origin() != Origin::User {
                    return Err("Only you can change that, in Endroll's window.".to_string());
                }
                self.engine.put_setting(&target.id, content)
            }
            "countdown" => self.engine.put_countdown(&target.id, content),
            k if TARGET_KINDS.contains(&k) => self.time.apply(target, content),
            _ => Err(unknown(target)),
        }
    }

    fn rename(&self, _from: &Target, _to: &Target) -> std::result::Result<(), String> {
        Err("These records are never moved.".to_string())
    }

    fn merge(&self, _target: &Target) -> Merge {
        Merge::Fields
    }
}

/// What the screen has to reload after a target of `kind` was written.
fn data_of(kind: &str) -> &'static [Data] {
    match kind {
        "entry" => &[Data::Entries, Data::Tags],
        "project" => &[
            Data::Projects,
            Data::Entries,
            Data::Rules,
            Data::Assignments,
            Data::Sessions,
            Data::Schedules,
            Data::Todos,
            Data::TimeGoals,
        ],
        "tag" => &[Data::Tags, Data::Entries],
        "rule" => &[Data::Rules],
        "assignment" => &[Data::Assignments],
        "countdown" => &[Data::Countdowns],
        "session" => &[Data::Sessions],
        "schedule" => &[Data::Schedules],
        "block_list" => &[Data::BlockLists],
        "todo" => &[Data::Todos, Data::Sessions],
        "time_goal" => &[Data::TimeGoals],
        _ => &[],
    }
}

fn rows_by_id(journal: &Journal) -> end_time::Result<HashMap<ChangeId, ChangeRow>> {
    Ok(journal
        .list(Filter::default())
        .map_err(history_error)?
        .into_iter()
        .map(|r| (r.id, r))
        .collect())
}

/// A request whose work has not ended keeps its changes until it has.
fn refuse_busy(journal: &Journal, requests: &HashSet<RequestId>) -> end_time::Result<()> {
    let busy = journal
        .requests(usize::MAX)
        .map_err(history_error)?
        .iter()
        .any(|r| r.state == RequestState::Open && requests.contains(&r.id));
    if busy {
        return Err(Error::Invalid(
            "That request is still working. Undo it when it has finished.".to_string(),
        ));
    }
    Ok(())
}

impl Engine {
    /// Run `f` with its changes made by `actor`, inside `request` when given: how the Assistant
    /// and the connection for agents call the engine's methods. `f` runs on this thread.
    pub fn acting<T>(
        &self,
        actor: Actor,
        request: Option<RequestId>,
        f: impl FnOnce(&Engine) -> T,
    ) -> T {
        let outer = ACTING.with(|a| a.borrow_mut().replace(Acting { actor, request }));
        let _restore = Restore(outer);
        f(self)
    }

    /// Run one call on the time record as whoever is acting, and note what it changed.
    pub(super) fn recorded<T>(
        &self,
        db: &TimeDb,
        f: impl FnOnce(&TimeDb) -> end_time::Result<T>,
    ) -> (end_time::Result<T>, Option<Noted>) {
        let acting = current_acting();
        let person = acting.is_none();
        db.set_actor(acting.as_ref().map(|a| a.actor.clone()).unwrap_or_default());
        let before = db.last_changes();
        let result = match acting.and_then(|a| a.request) {
            Some(id) => db.with_request(id, f),
            None => f(db),
        };
        let ids = db.last_changes();
        if ids.is_empty() || ids == before {
            return (result, None);
        }
        // Without a sentence the changes are still announced.
        let notice = person.then(|| notice(db, &ids).ok().flatten()).flatten();
        (result, Some(Noted { ids, notice }))
    }

    pub(super) fn history_noted(&self, noted: Option<Noted>) {
        if let Some(noted) = noted {
            let ids: Vec<i64> = noted.ids.iter().map(|c| c.0).collect();
            self.emit(
                HISTORY_CHANGED,
                json!({ "changes": ids, "notice": noted.notice }),
            );
        }
    }

    /// The newest actions, a request with several changes as one item.
    pub fn history(&self, limit: usize) -> Result<HistoryPage> {
        self.time(|db| {
            let mut words = Words::new(db)?;
            let mut requests: Vec<RequestRow> = words
                .journal
                .requests(limit.saturating_add(1))
                .map_err(history_error)?;
            let more = requests.len() > limit;
            requests.truncate(limit);
            // Loose changes older than the oldest request read wait for the next page.
            let floor = match requests.last() {
                Some(r) if more => r.at.clone(),
                _ => String::new(),
            };
            let mut grouped: HashMap<RequestId, Vec<ChangeRow>> = HashMap::new();
            let mut loose = Vec::new();
            for row in words
                .journal
                .list(Filter::default())
                .map_err(history_error)?
            {
                match row.request {
                    Some(id) => grouped.entry(id).or_default().push(row),
                    None if row.at >= floor => loose.push(row),
                    None => {}
                }
            }

            let mut items: Vec<(String, i64, HistoryItem)> = Vec::new();
            for r in requests {
                // A failed write leaves a request without changes.
                let Some(rows) = grouped.get(&r.id) else {
                    continue;
                };
                let (state, reason) = match r.state {
                    RequestState::Open => ("open", None),
                    RequestState::Done => ("done", None),
                    RequestState::Stopped(reason) => ("stopped", Some(reason)),
                };
                let newest = rows.first().map_or(0, |c| c.id.0);
                let item = if let ([row], "done") = (rows.as_slice(), state) {
                    HistoryItem::Change(words.view(row))
                } else {
                    // The request's text may quote what an erased change held.
                    let text = if rows.iter().any(|c| c.erased) {
                        format!("{} changes, some erased", rows.len())
                    } else {
                        plain(&r.text, r.origin, None)
                    };
                    HistoryItem::Request {
                        id: r.id.0,
                        at: r.at.clone(),
                        who: who(r.origin, &r.text),
                        text,
                        state,
                        reason,
                        changes: r.changes,
                        undone: r.undone,
                    }
                };
                items.push((r.at, newest, item));
            }
            for row in loose {
                let view = words.view(&row);
                items.push((row.at, row.id.0, HistoryItem::Change(view)));
            }
            items.sort_by(|a, b| (&b.0, b.1).cmp(&(&a.0, a.1)));
            Ok(HistoryPage {
                items: items.into_iter().map(|(_, _, item)| item).collect(),
                more,
            })
        })
    }

    /// The changes of one request, newest first.
    pub fn history_request(&self, id: i64) -> Result<Vec<ChangeView>> {
        self.time(|db| {
            let mut words = Words::new(db)?;
            let rows = words
                .journal
                .list(Filter {
                    request: Some(RequestId(id)),
                    ..Filter::default()
                })
                .map_err(history_error)?;
            Ok(rows.iter().map(|r| words.view(r)).collect())
        })
    }

    /// Undo these changes and what depends on them.
    pub fn history_undo(&self, ids: &[i64]) -> Result<UndoResult> {
        let ids: Vec<ChangeId> = ids.iter().map(|i| ChangeId(*i)).collect();
        self.undo_with(move |journal, origin, applier| {
            let rows = rows_by_id(journal)?;
            let requests = ids.iter().filter_map(|id| rows.get(id)?.request).collect();
            refuse_busy(journal, &requests)?;
            match ids.as_slice() {
                [one] => journal.undo_change(*one, origin, applier),
                many => journal.undo_some(many, origin, applier),
            }
            .map_err(history_error)
        })
    }

    /// Undo everything a request did that can still be undone.
    pub fn history_undo_request(&self, id: i64) -> Result<UndoResult> {
        let id = RequestId(id);
        self.undo_with(move |journal, origin, applier| {
            refuse_busy(journal, &HashSet::from([id]))?;
            let rows = journal
                .list(Filter {
                    request: Some(id),
                    ..Filter::default()
                })
                .map_err(history_error)?;
            // The library refuses a whole request with an erased change; the others still can.
            if rows.iter().any(|r| r.erased) {
                let left: Vec<ChangeId> = rows
                    .iter()
                    .filter(|r| !r.erased && r.undone_by.is_none())
                    .map(|r| r.id)
                    .collect();
                journal.undo_some(&left, origin, applier)
            } else {
                journal.undo_request(id, origin, applier)
            }
            .map_err(history_error)
        })
    }

    /// Bring back changes that were undone.
    pub fn history_redo(&self, ids: &[i64]) -> Result<UndoResult> {
        let ids: Vec<ChangeId> = ids.iter().map(|i| ChangeId(*i)).collect();
        self.undo_with(move |journal, origin, applier| {
            let rows = rows_by_id(journal)?;
            let undos: Vec<ChangeId> = ids
                .iter()
                .filter_map(|id| rows.get(id)?.undone_by)
                .collect();
            journal
                .undo_some(&undos, origin, applier)
                .map_err(history_error)
        })
    }

    fn undo_with(
        &self,
        run: impl FnOnce(
            &Journal,
            Origin,
            &dyn Applier,
        ) -> end_time::Result<end_time::history::UndoOutcome>,
    ) -> Result<UndoResult> {
        let origin = current_origin();
        let mut written = Vec::new();
        let mut touched: Vec<Data> = Vec::new();
        let mut settings = false;
        let result = self.time(|db| {
            let journal = db.journal()?;
            let newest = |limit| {
                journal
                    .list(Filter {
                        limit,
                        ..Filter::default()
                    })
                    .map_err(history_error)
            };
            let last = newest(Some(1))?.first().map_or(0, |r| r.id.0);
            let applier = EngineApplier {
                engine: self,
                time: TimeApplier::new(db),
            };
            let outcome = run(journal, origin, &applier);
            // Also after a refusal: what came before it was written.
            for row in newest(None)?.into_iter().take_while(|r| r.id.0 > last) {
                written.push(row.id.0);
                settings |= row.target.kind == SETTING;
                for data in data_of(&row.target.kind) {
                    if !touched.contains(data) {
                        touched.push(*data);
                    }
                }
            }
            let outcome = outcome?;
            let mut words = Words::new(db)?;
            let rows = rows_by_id(journal)?;
            Ok(UndoResult {
                undone: outcome.undone.iter().map(|c| c.0).collect(),
                conflicts: outcome
                    .conflicts
                    .into_iter()
                    .map(|c| {
                        let row = rows.get(&c.change);
                        words.conflict(c, row)
                    })
                    .collect(),
            })
        });
        self.announce(&written, settings, &touched);
        result
    }

    /// Settle a conflict an undo reported, keeping what is there now or the earlier value.
    pub fn history_resolve(&self, conflict: &Conflict, keep: Side) -> Result<()> {
        let origin = current_origin();
        self.time(|db| {
            let journal = db.journal()?;
            let applier = EngineApplier {
                engine: self,
                time: TimeApplier::new(db),
            };
            let keep = match keep {
                Side::Current => Keep::Current,
                Side::Wanted => Keep::Wanted,
            };
            journal
                .resolve(conflict, keep, origin, &applier)
                .map_err(history_error)
        })?;
        let kind = conflict.target.kind.as_str();
        self.announce(&[], kind == SETTING, data_of(kind));
        Ok(())
    }

    /// Remove what a change held, for good. Only the person, after confirming.
    pub fn history_erase(&self, id: i64, confirmed: bool) -> Result<()> {
        if current_origin() != Origin::User {
            return Err("Only you can erase history, in Endroll's window.".to_string());
        }
        if !confirmed {
            return Err("Erasing cannot be undone, so it needs your confirmation.".to_string());
        }
        self.time(|db| db.journal()?.erase(ChangeId(id)).map_err(history_error))?;
        self.announce(&[], false, &[]);
        Ok(())
    }

    /// Tell the screens what an undo, a settled conflict or an erasure wrote.
    fn announce(&self, ids: &[i64], settings: bool, data: &[Data]) {
        if !data.is_empty() {
            self.data_changed(data);
        }
        // The recorder reads these again.
        let focus = [
            Data::Sessions,
            Data::Schedules,
            Data::BlockLists,
            Data::Todos,
            Data::TimeGoals,
        ];
        if data.iter().any(|d| focus.contains(d)) {
            self.reload_recorder();
        }
        if settings {
            self.settings_restored();
        }
        self.emit(HISTORY_CHANGED, json!({ "changes": ids, "notice": null }));
    }
}

/// The sentence for the Undo notice of one call.
pub(super) fn notice(db: &TimeDb, ids: &[ChangeId]) -> end_time::Result<Option<String>> {
    let mut words = Words::new(db)?;
    let newest = ids.iter().map(|c| c.0).max().unwrap_or_default();
    let rows = words
        .journal
        .list(Filter {
            before: Some(ChangeId(newest + 1)),
            limit: Some(ids.len() + 16),
            ..Filter::default()
        })
        .map_err(history_error)?;
    // The last change of a write is the one that names it.
    let Some(row) = ids.last().and_then(|id| rows.iter().find(|r| r.id == *id)) else {
        return Ok(None);
    };
    let text = words.text(row);
    Ok(Some(match ids.len() {
        1 => text,
        n => format!("{text} ({n} changes)"),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::testutil::{TestEngine, engine};
    use crate::engine::{Caller, DATA_CHANGED};
    use end_time::{EntryPatch, NewTimer};

    fn page(t: &TestEngine) -> Vec<HistoryItem> {
        t.engine.history(100).unwrap().items
    }

    fn change(item: &HistoryItem) -> &ChangeView {
        match item {
            HistoryItem::Change(c) => c,
            other => panic!("not a single change: {other:?}"),
        }
    }

    /// A second connection to the same record, as the tray and the command line have.
    fn other(t: &TestEngine, origin: Origin, name: &str) -> TimeDb {
        let db = TimeDb::open(&t.dir.path().join("time.db")).unwrap();
        db.set_actor(Actor::new(origin, name));
        db
    }

    fn quality(t: &TestEngine) -> u8 {
        t.engine.settings().unwrap().quality
    }

    fn save_quality(t: &TestEngine, value: u8) {
        let mut settings = t.engine.settings().unwrap();
        settings.quality = value;
        t.engine.save_settings(settings).unwrap();
    }

    fn start(t: &TestEngine, description: &str) -> i64 {
        t.engine
            .timer_start(Caller::VIEWER, None, description.into(), vec![])
            .unwrap()
            .id
    }

    fn describe(t: &TestEngine, id: i64, text: &str) {
        let patch = EntryPatch {
            description: Some(text.into()),
            ..EntryPatch::default()
        };
        t.engine.entry_update(id, &patch).unwrap();
    }

    fn entries(t: &TestEngine) -> Vec<end_time::Entry> {
        t.engine.entries(0, i64::MAX, None).unwrap()
    }

    #[test]
    fn history_a_settings_change_is_recorded_undone_and_redone() {
        let t = engine();
        save_quality(&t, 55);
        save_quality(&t, 55);
        let items = page(&t);
        assert_eq!(items.len(), 1, "saving the same values records nothing");
        let first = change(&items[0]).clone();
        assert_eq!(first.text, "Changed image quality to 55");
        assert_eq!(first.who.kind, WhoKind::You);
        t.events.take();

        let result = t.engine.history_undo(&[first.id]).unwrap();
        assert!(result.conflicts.is_empty());
        assert_eq!(quality(&t), 80);
        let names: Vec<_> = t.events.take().into_iter().map(|e| e.0).collect();
        assert!(names.contains(&"settings-changed".to_string()), "{names:?}");
        assert!(names.contains(&HISTORY_CHANGED.to_string()), "{names:?}");
        let items = page(&t);
        assert_eq!(change(&items[0]).text, "Undid: Changed image quality to 80");
        assert!(change(&items[1]).undone);

        t.engine.history_redo(&[first.id]).unwrap();
        assert_eq!(quality(&t), 55);
        assert!(!change(page(&t).last().unwrap()).undone);
    }

    #[test]
    fn history_several_settings_are_one_request() {
        let t = engine();
        let mut settings = t.engine.settings().unwrap();
        settings.quality = 60;
        settings.sharp_text = true;
        t.engine.save_settings(settings).unwrap();
        let items = page(&t);
        let [
            HistoryItem::Request {
                id, text, changes, ..
            },
        ] = items.as_slice()
        else {
            panic!("{items:?}");
        };
        assert_eq!((text.as_str(), *changes), ("Changed 2 settings", 2));
        let mut texts: Vec<_> = t
            .engine
            .history_request(*id)
            .unwrap()
            .into_iter()
            .map(|c| c.text)
            .collect();
        texts.sort();
        assert_eq!(
            texts,
            ["Changed image quality to 60", "Changed sharp text: on"]
        );
        t.engine.history_undo_request(*id).unwrap();
        assert_eq!(quality(&t), 80);
        assert!(!t.engine.settings().unwrap().sharp_text);
    }

    #[test]
    fn history_only_the_window_changes_the_privacy_switches_and_access() {
        let t = engine();
        let agent = || Actor::agent("Helper");
        let mut settings = t.engine.settings().unwrap();
        settings.agent_window_titles = true;
        let refused = t
            .engine
            .acting(agent(), None, |e| e.save_settings(settings.clone()))
            .unwrap_err();
        assert_eq!(refused, "Only you can change that, in Endroll's window.");
        assert!(!t.engine.settings().unwrap().agent_window_titles);
        assert!(
            t.engine
                .acting(agent(), None, |e| e.set_agent_access(false))
                .is_err()
        );
        assert!(page(&t).is_empty());

        t.engine.save_settings(settings).unwrap();
        t.engine.set_agent_access(false).unwrap();
        let access = change(&page(&t)[0]).clone();
        assert_eq!(access.text, "Changed access for connected agents: off");
        let titles = change(&page(&t)[1]).id;
        for id in [access.id, titles] {
            let refused = t
                .engine
                .acting(agent(), None, |e| e.history_undo(&[id]))
                .unwrap_err();
            assert!(refused.contains("Only you"), "{refused}");
        }
        assert_eq!(t.engine.agent_access(), Ok(false));
        t.engine.history_undo(&[access.id, titles]).unwrap();
        assert_eq!(t.engine.agent_access(), Ok(true));
        assert!(!t.engine.settings().unwrap().agent_window_titles);

        // Other settings are the agent's to change, and recorded as its own.
        let mut settings = t.engine.settings().unwrap();
        settings.quality = 50;
        t.engine
            .acting(agent(), None, |e| e.save_settings(settings))
            .unwrap();
        let newest = change(&page(&t)[0]).clone();
        assert_eq!(newest.who.name, "Helper");
        assert_eq!(newest.text, "Changed image quality to 50");
    }

    #[test]
    fn history_names_who_did_what_and_undoes_other_programs_changes() {
        let t = engine();
        let hearthvale = t.engine.project_create("Hearthvale", None).unwrap();
        let tray = other(&t, Origin::User, "tray");
        let timer = NewTimer {
            start_ts: None,
            project_id: Some(hearthvale.id),
            description: String::new(),
            owner: end_time::USER.into(),
            created_by: "tray".into(),
            tags: vec![],
            ..Default::default()
        };
        tray.timer_start(&timer, 1_000).unwrap();
        tray.timer_stop(end_time::USER, 2_000).unwrap();
        let cli = other(&t, Actor::agent("claude").origin, "claude");
        cli.project_create("Scratch", None, 3_000).unwrap();

        let items = page(&t);
        let rows: Vec<_> = items.iter().map(change).collect();
        assert_eq!(rows[0].text, "Added the project Scratch");
        assert_eq!(
            rows[0].who,
            Who {
                kind: WhoKind::Agent,
                name: "claude".into()
            }
        );
        assert_eq!(rows[1].text, "Stopped the timer on Hearthvale");
        assert_eq!(rows[1].who.kind, WhoKind::Tray);
        assert_eq!(rows[2].text, "Started the timer on Hearthvale");
        assert_eq!(rows[3].who.kind, WhoKind::You);

        let (scratch, stop) = (rows[0].id, rows[1].id);
        t.events.take();
        t.engine.history_undo(&[scratch, stop]).unwrap();
        assert_eq!(t.engine.projects(true).unwrap().len(), 1);
        assert_eq!(t.engine.running().unwrap().len(), 1);
        let events = t.events.take();
        assert!(events.iter().any(|e| e.0 == DATA_CHANGED));
    }

    #[test]
    fn history_a_request_opens_undoes_and_redoes_whole() {
        let t = engine();
        let id = start(&t, "Draft");
        t.engine
            .entry_update(
                id,
                &EntryPatch {
                    tags: Some(vec!["blender".into()]),
                    ..EntryPatch::default()
                },
            )
            .unwrap();
        let tag = t.engine.tags().unwrap()[0].id;
        t.engine.tag_delete(tag).unwrap();
        let items = page(&t);
        let HistoryItem::Request {
            id: request, text, ..
        } = &items[0]
        else {
            panic!("{:?}", items[0]);
        };
        assert_eq!(text, "Deleted the tag blender");
        let changes = t.engine.history_request(*request).unwrap();
        assert!(changes.iter().any(|c| c.text == "Deleted the tag blender"));

        t.engine.history_undo_request(*request).unwrap();
        assert_eq!(entries(&t)[0].tags, ["blender"]);
        let undone: Vec<i64> = t
            .engine
            .history_request(*request)
            .unwrap()
            .iter()
            .filter(|c| c.undone)
            .map(|c| c.id)
            .collect();
        assert_eq!(undone.len(), changes.len());
        t.engine.history_redo(&undone).unwrap();
        assert!(t.engine.tags().unwrap().is_empty());
        assert!(entries(&t)[0].tags.is_empty());
    }

    #[test]
    fn history_a_later_edit_of_the_same_field_asks_which_to_keep() {
        let t = engine();
        let id = start(&t, "One");
        describe(&t, id, "Two");
        let edit = change(&page(&t)[0]).id;
        describe(&t, id, "Three");

        let result = t.engine.history_undo(&[edit]).unwrap();
        assert!(result.undone.is_empty());
        let [conflict] = result.conflicts.as_slice() else {
            panic!("{result:?}");
        };
        let [field] = conflict.fields.as_slice() else {
            panic!("{:?}", conflict.fields);
        };
        assert_eq!(field.name, "description");
        assert_eq!(
            (&field.current, &field.wanted),
            (&json!("Three"), &json!("One"))
        );
        assert_eq!(entries(&t)[0].description, "Three");

        t.engine
            .history_resolve(&conflict.conflict, Side::Wanted)
            .unwrap();
        assert_eq!(entries(&t)[0].description, "One");

        describe(&t, id, "Four");
        let last = change(&page(&t)[0]).id;
        describe(&t, id, "Five");
        let result = t.engine.history_undo(&[last]).unwrap();
        t.engine
            .history_resolve(&result.conflicts[0].conflict, Side::Current)
            .unwrap();
        assert_eq!(entries(&t)[0].description, "Five");
    }

    #[test]
    fn history_erasing_needs_a_yes_and_leaves_nothing_to_read_or_undo() {
        let t = engine();
        let id = start(&t, "secret plan");
        let entry = change(&page(&t)[0]).clone();
        assert!(entry.text.contains("secret plan"));
        let refused = t.engine.history_erase(entry.id, false).unwrap_err();
        assert!(refused.contains("cannot be undone"), "{refused}");
        let actor = Actor::new(Origin::AppAi, "Assistant");
        assert!(
            t.engine
                .acting(actor, None, |e| e.history_erase(entry.id, true))
                .is_err()
        );
        t.engine.history_erase(entry.id, true).unwrap();
        let erased = change(&page(&t)[0]).clone();
        assert!(erased.erased);
        assert_eq!(erased.text, "An erased change");
        assert!(t.engine.history_undo(&[entry.id]).is_err());
        assert_eq!(entries(&t)[0].id, id);
    }

    #[test]
    fn history_an_erased_change_does_not_block_the_rest_of_its_request() {
        let t = engine();
        let mut settings = t.engine.settings().unwrap();
        settings.quality = 60;
        settings.sharp_text = true;
        t.engine.save_settings(settings).unwrap();
        let HistoryItem::Request { id, .. } = page(&t)[0] else {
            panic!("a request");
        };
        let changes = t.engine.history_request(id).unwrap();
        let sharp = changes.iter().find(|c| c.text.contains("sharp")).unwrap();
        t.engine.history_erase(sharp.id, true).unwrap();
        t.engine.history_undo_request(id).unwrap();
        assert_eq!(quality(&t), 80);
        assert!(t.engine.settings().unwrap().sharp_text);
    }

    #[test]
    fn history_a_working_request_cannot_be_undone() {
        let t = engine();
        let actor = Actor::new(Origin::AppAi, "Assistant");
        let request = t
            .engine
            .time(|db| {
                db.journal()?
                    .begin_request(Origin::AppAi, "Add a project")
                    .map_err(history_error)
            })
            .unwrap();
        t.engine
            .acting(actor, Some(request), |e| e.project_create("Art", None))
            .unwrap();
        let change = t.engine.history_request(request.0).unwrap()[0].clone();
        assert_eq!(change.who.kind, WhoKind::AppAi);
        for refused in [
            t.engine.history_undo(&[change.id]).unwrap_err(),
            t.engine.history_undo_request(request.0).unwrap_err(),
        ] {
            assert!(refused.contains("still working"), "{refused}");
        }
        t.engine
            .time(|db| {
                db.journal()?
                    .set_request_state(request, RequestState::Done)
                    .map_err(history_error)
            })
            .unwrap();
        t.engine.history_undo_request(request.0).unwrap();
        assert!(t.engine.projects(true).unwrap().is_empty());
    }

    #[test]
    fn history_an_undo_of_something_still_in_use_is_refused_with_a_sentence() {
        let t = engine();
        let project = t.engine.project_create("Code", None).unwrap();
        let added = change(&page(&t)[0]).id;
        t.engine
            .timer_start(Caller::VIEWER, Some(project.id), String::new(), vec![])
            .unwrap();
        let refused = t.engine.history_undo(&[added]).unwrap_err();
        assert!(refused.contains("still used"), "{refused}");
        assert_eq!(t.engine.projects(true).unwrap().len(), 1);
    }

    #[test]
    fn history_only_changes_made_at_the_window_carry_a_notice() {
        let t = engine();
        let noted = |t: &TestEngine| -> Vec<Value> {
            t.events
                .take()
                .into_iter()
                .filter(|e| e.0 == HISTORY_CHANGED)
                .map(|e| e.1)
                .collect()
        };
        t.engine.project_create("Art", None).unwrap();
        let events = noted(&t);
        assert_eq!(events[0]["notice"], "Added the project Art");
        assert_eq!(events[0]["changes"].as_array().unwrap().len(), 1);
        assert!(t.engine.projects(true).is_ok());
        assert!(t.engine.timer_stop().unwrap().is_none());
        assert!(noted(&t).is_empty(), "reading announces nothing");
        let actor = Actor::agent("Helper");
        t.engine
            .acting(actor, None, |e| e.project_create("Sound", None))
            .unwrap();
        assert!(noted(&t)[0]["notice"].is_null());
    }

    #[test]
    fn history_labels_read_as_sentences() {
        let user = Origin::User;
        assert_eq!(
            plain("Tray: Stopped timer", user, Some("A")),
            "Stopped the timer on A"
        );
        assert_eq!(
            plain("claude: Deleted tag x", Actor::agent("claude").origin, None),
            "Deleted the tag x"
        );
        assert_eq!(
            plain("Undo: Tray: Added entry: notes", user, None),
            "Undid: Added an entry: notes"
        );
        assert_eq!(
            plain("Undo: Undo: Assigned code.exe", user, Some("A")),
            "Redid: Assigned code.exe to A"
        );
        assert_eq!(who(user, "Undo: Tray: Started timer").kind, WhoKind::You);
    }
}
