//! History: a change journal with undo.
//! Contract: `docs/INTERFACES.md` section 3. Public items here are frozen; bodies are the history worker's.
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use crate::AgentName;

mod merge;
mod store;
mod undo;

#[cfg(test)]
mod tests;

use store::{Db, Insert, Lineage};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("That change is not in the history.")]
    NotFound,
    #[error("That change was erased for good.")]
    Erased,
    #[error("{0}")]
    Apply(String),
    #[error("{0}")]
    Store(String),
}

impl Error {
    pub fn kind(&self) -> &'static str {
        match self {
            Error::NotFound => "not_found",
            Error::Erased => "erased",
            Error::Apply(_) => "apply",
            Error::Store(_) => "store",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RequestId(pub i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ChangeId(pub i64);

/// Stored and sent as `user`, `app_ai`, `agent:<name>` or `agent`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "String", from = "String")]
pub enum Origin {
    #[default]
    User,
    AppAi,
    /// Another program acting for the user.
    Agent(AgentName),
}

impl From<Origin> for String {
    fn from(origin: Origin) -> Self {
        match origin {
            Origin::User => "user".into(),
            Origin::AppAi => "app_ai".into(),
            Origin::Agent(name) => name.into(),
        }
    }
}

impl From<String> for Origin {
    fn from(text: String) -> Self {
        match AgentName::from_origin(&text) {
            Some(name) => Origin::Agent(name),
            None if text == "app_ai" => Origin::AppAi,
            None => Origin::User,
        }
    }
}

/// What changed, for example `("note", "Ideas/Spacing.md")` or `("setting", "vault_parent")`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Target {
    pub kind: String,
    pub id: String,
}

impl Target {
    pub fn new(kind: impl Into<String>, id: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            id: id.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NewChange {
    pub request: Option<RequestId>,
    pub origin: Origin,
    pub target: Target,
    /// `None` means the target did not exist before (after): a creation (deletion).
    pub before: Option<String>,
    pub after: Option<String>,
    pub label: String,
    /// Undoing that change also undoes this one (a link depends on the note it points to).
    pub depends_on: Option<ChangeId>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state", content = "reason")]
pub enum RequestState {
    Open,
    Done,
    Stopped(String),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filter {
    pub request: Option<RequestId>,
    pub target: Option<Target>,
    /// Only changes older than this id (paging, newest first).
    pub before: Option<ChangeId>,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChangeRow {
    pub id: ChangeId,
    pub request: Option<RequestId>,
    /// RFC 3339, UTC.
    pub at: String,
    pub origin: Origin,
    pub target: Target,
    pub label: String,
    pub created: bool,
    pub deleted: bool,
    /// Set when this change is a move: the earlier id of the target.
    pub moved_from: Option<String>,
    pub undoes: Option<ChangeId>,
    pub undone_by: Option<ChangeId>,
    pub depends_on: Option<ChangeId>,
    pub erased: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RequestRow {
    pub id: RequestId,
    pub at: String,
    pub origin: Origin,
    pub text: String,
    pub state: RequestState,
    pub changes: usize,
    pub undone: usize,
}

/// One earlier state of a target.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Version {
    pub change: ChangeId,
    pub at: String,
    pub origin: Origin,
    pub label: String,
    /// The content after that change; `None` when the target did not exist or the text was erased.
    pub content: Option<String>,
    pub erased: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Merge {
    /// Text merged line by line.
    Lines,
    /// A JSON object merged key by key.
    Fields,
    /// As `Fields`, and a top-level list of objects with a text `id` each is merged item by item
    /// (a board of cards, for example).
    Items,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    Current,
    Wanted,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Conflict {
    pub change: ChangeId,
    pub target: Target,
    pub current: Option<String>,
    pub wanted: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UndoOutcome {
    /// The request that groups what this undo did, so it can be undone whole.
    pub request: RequestId,
    pub undone: Vec<ChangeId>,
    pub conflicts: Vec<Conflict>,
}

/// The app's side of undo: read and write a target. It never records.
pub trait Applier {
    fn current(&self, target: &Target) -> std::result::Result<Option<String>, String>;
    /// `None` removes the target.
    fn apply(&self, target: &Target, content: Option<&str>) -> std::result::Result<(), String>;
    fn rename(&self, from: &Target, to: &Target) -> std::result::Result<(), String>;
    fn merge(&self, _target: &Target) -> Merge {
        Merge::Lines
    }
}

/// `Send + Sync`; its lock is never held while it calls the `Applier`.
pub struct Journal {
    db: Mutex<Connection>,
    containers: Vec<(String, char)>,
}

impl Journal {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| {
                Error::Store(format!("The history folder could not be created: {e}"))
            })?;
        }
        let conn = Connection::open(path).db()?;
        store::open(&conn)?;
        Ok(Self {
            db: Mutex::new(conn),
            containers: Vec::new(),
        })
    }

    /// Says that items of `kind` contain other items whose ids begin with the container's id
    /// followed by `separator` (a folder and the notes in it). Moving a container then carries
    /// the history of everything inside it.
    pub fn with_container(mut self, kind: &str, separator: char) -> Self {
        self.containers.push((kind.to_string(), separator));
        self
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        // Every write is one statement or a transaction, so a poisoned lock holds no half state.
        self.db.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn begin_request(&self, origin: Origin, text: &str) -> Result<RequestId> {
        let conn = self.lock();
        conn.execute(
            &format!(
                "INSERT INTO requests (at, origin, text, state) VALUES ({}, ?1, ?2, 'open')",
                store::NOW
            ),
            params![String::from(origin), text],
        )
        .db()?;
        Ok(RequestId(conn.last_insert_rowid()))
    }

    pub fn set_request_state(&self, id: RequestId, state: RequestState) -> Result<()> {
        let (name, reason) = match state {
            RequestState::Open => ("open", None),
            RequestState::Done => ("done", None),
            RequestState::Stopped(reason) => ("stopped", Some(reason)),
        };
        let changed = self
            .lock()
            .execute(
                "UPDATE requests SET state = ?2, reason = ?3 WHERE id = ?1",
                params![id.0, name, reason],
            )
            .db()?;
        if changed == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    /// Call before writing; `retract` if the write then fails.
    pub fn record(&self, change: NewChange) -> Result<ChangeId> {
        Ok(self.record_many(vec![change])?.remove(0))
    }

    /// Records several changes in one step: all of them or none. For bulk work such as an
    /// import, where one small write per row would hold other programs up.
    pub fn record_many(&self, changes: Vec<NewChange>) -> Result<Vec<ChangeId>> {
        let mut conn = self.lock();
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .db()?;
        let mut ids = Vec::with_capacity(changes.len());
        for change in &changes {
            ids.push(ChangeId(record_in(&tx, change)?));
        }
        tx.commit().db()?;
        Ok(ids)
    }

    /// Follows a setting the app renamed, so that older changes of it can still be undone: as the
    /// target of a change, and as a key in the JSON texts of targets of that kind. Safe to repeat.
    pub fn rename_setting(&self, kind: &str, from: &str, to: &str) -> Result<()> {
        let conn = self.lock();
        conn.execute(
            "UPDATE changes SET target = ?3 WHERE kind = ?1 AND target = ?2",
            params![kind, from, to],
        )
        .db()?;
        conn.execute(
            "UPDATE changes SET before = replace(before, ?2, ?3), after = replace(after, ?2, ?3), \
             prev_after = replace(prev_after, ?2, ?3) WHERE kind = ?1 AND \
             instr(coalesce(before, '') || coalesce(after, '') || coalesce(prev_after, ''), ?2) > 0",
            params![kind, format!("\"{from}\":"), format!("\"{to}\":")],
        )
        .db()?;
        Ok(())
    }

    /// The texts of a change: what was there before and after. Both are `None` once erased.
    pub fn texts(&self, id: ChangeId) -> Result<(Option<String>, Option<String>)> {
        let conn = self.lock();
        store::get(&conn, id.0)?;
        conn.query_row(
            "SELECT before, after FROM changes WHERE id = ?1",
            params![id.0],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .db()
    }

    /// Removes a change whose write failed. After an autosave it takes back only that last save.
    pub fn retract(&self, id: ChangeId) -> Result<()> {
        let conn = self.lock();
        store::get(&conn, id.0)?;
        conn.execute(
            "UPDATE changes SET \
             retracted = CASE WHEN extended THEN 0 ELSE 1 END, \
             before = CASE WHEN extended THEN before END, \
             after = CASE WHEN extended THEN prev_after END, \
             prev_after = NULL, extended = 0 \
             WHERE id = ?1 AND retracted = 0",
            [id.0],
        )
        .db()?;
        Ok(())
    }

    pub fn record_move(
        &self,
        request: Option<RequestId>,
        origin: Origin,
        from: &Target,
        to: &Target,
        label: &str,
    ) -> Result<ChangeId> {
        if from.kind != to.kind {
            return Err(Error::Store(
                "A move cannot change the kind of an item.".into(),
            ));
        }
        let conn = self.lock();
        check_request(&conn, request)?;
        store::insert(
            &conn,
            Insert {
                request: request.map(|r| r.0),
                origin,
                kind: &to.kind,
                target: &to.id,
                before: None,
                after: None,
                label,
                moved_from: Some(&from.id),
                undoes: None,
                depends_on: None,
                continues: false,
            },
        )
        .map(ChangeId)
    }

    /// Newest first. Filtering by target follows moves, and `ChangeRow.target` is the present id
    /// (for a move row, its own destination).
    pub fn list(&self, filter: Filter) -> Result<Vec<ChangeRow>> {
        let conn = self.lock();
        let rows = store::select(
            &conn,
            "retracted = 0 AND (?1 IS NULL OR request = ?1) AND (?2 IS NULL OR id < ?2) \
             AND (?3 IS NULL OR kind = ?3)",
            params![
                filter.request.map(|r| r.0),
                filter.before.map(|c| c.0),
                filter.target.as_ref().map(|t| &t.kind),
            ],
        )?;
        let lineage = Lineage::load(&conn, &self.containers)?;
        Ok(rows
            .into_iter()
            .rev()
            .filter_map(|row| {
                let name = lineage.current_id(&row);
                let wanted = filter.target.as_ref().is_none_or(|t| t.id == name);
                wanted.then(|| row.into_row(name))
            })
            .take(filter.limit.unwrap_or(usize::MAX))
            .collect())
    }

    /// Newest first. An undo that changed nothing is left out.
    pub fn requests(&self, limit: usize) -> Result<Vec<RequestRow>> {
        let conn = self.lock();
        let mut stmt = conn
            .prepare(
                "SELECT r.id, r.at, r.origin, r.text, r.state, r.reason, COUNT(c.id), \
                 COUNT(c.undone_by) FROM requests r \
                 LEFT JOIN changes c ON c.request = r.id AND c.retracted = 0 \
                 GROUP BY r.id HAVING r.is_undo = 0 OR COUNT(c.id) > 0 \
                 ORDER BY r.id DESC LIMIT ?1",
            )
            .db()?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let rows = stmt
            .query_map([limit], |r| {
                let state = match r.get::<_, String>(4)?.as_str() {
                    "open" => RequestState::Open,
                    "stopped" => {
                        RequestState::Stopped(r.get::<_, Option<String>>(5)?.unwrap_or_default())
                    }
                    _ => RequestState::Done,
                };
                Ok(RequestRow {
                    id: RequestId(r.get(0)?),
                    at: r.get(1)?,
                    origin: r.get::<_, String>(2)?.into(),
                    text: r.get(3)?,
                    state,
                    changes: r.get::<_, i64>(6)? as usize,
                    undone: r.get::<_, i64>(7)? as usize,
                })
            })
            .db()?;
        rows.collect::<rusqlite::Result<_>>().db()
    }

    /// Newest first, including what the target held under earlier ids.
    pub fn versions(&self, target: &Target) -> Result<Vec<Version>> {
        let conn = self.lock();
        let rows = store::select(&conn, "retracted = 0 AND kind = ?1", [&target.kind])?;
        let lineage = Lineage::load(&conn, &self.containers)?;
        let mut out = Vec::new();
        // A move leaves the content as it was.
        let mut held: (Option<String>, bool) = (None, false);
        for row in rows {
            if lineage.current_id(&row) != target.id {
                continue;
            }
            if row.moved_from.is_none() {
                let after = store::texts(&conn, row.id)?.1;
                let erased = row.erased && !row.deleted && after.is_none();
                held = (after, erased);
            }
            out.push(Version {
                change: ChangeId(row.id),
                at: row.at,
                origin: row.origin,
                label: row.label,
                content: held.0.clone(),
                erased: held.1,
            });
        }
        out.reverse();
        Ok(out)
    }

    pub fn undo_change(
        &self,
        id: ChangeId,
        origin: Origin,
        a: &dyn Applier,
    ) -> Result<UndoOutcome> {
        self.undo(undo::Scope::Changes(&[id]), origin, a)
    }

    pub fn undo_request(
        &self,
        id: RequestId,
        origin: Origin,
        a: &dyn Applier,
    ) -> Result<UndoOutcome> {
        self.undo(undo::Scope::Request(id), origin, a)
    }

    pub fn undo_some(
        &self,
        ids: &[ChangeId],
        origin: Origin,
        a: &dyn Applier,
    ) -> Result<UndoOutcome> {
        self.undo(undo::Scope::Changes(ids), origin, a)
    }

    pub fn restore(
        &self,
        target: &Target,
        to: ChangeId,
        origin: Origin,
        a: &dyn Applier,
    ) -> Result<UndoOutcome> {
        self.restore_to(target, to, origin, a)
    }

    pub fn resolve(
        &self,
        conflict: &Conflict,
        keep: Keep,
        origin: Origin,
        a: &dyn Applier,
    ) -> Result<()> {
        self.settle(conflict, keep, origin, a)
    }

    /// Removes the change's texts for good, here and wherever the same target holds them again.
    pub fn erase(&self, id: ChangeId) -> Result<()> {
        let mut conn = self.lock();
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .db()?;
        let row = store::get(&tx, id.0)?;
        let lineage = Lineage::load(&tx, &self.containers)?;
        let name = lineage.current_id(&row);
        let all_texts = |id: i64| -> Result<[Option<String>; 3]> {
            tx.query_row(
                "SELECT before, after, prev_after FROM changes WHERE id = ?1",
                [id],
                |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?]),
            )
            .db()
        };
        let gone: Vec<String> = all_texts(id.0)?
            .into_iter()
            .flatten()
            .filter(|t| !t.is_empty())
            .collect();
        for other in store::select(&tx, "kind = ?1", [&row.kind])? {
            if other.id == id.0 || lineage.current_id(&other) != name {
                continue;
            }
            let mut texts = all_texts(other.id)?;
            let mut hit = false;
            for text in &mut texts {
                if text.as_ref().is_some_and(|t| gone.contains(t)) {
                    *text = None;
                    hit = true;
                }
            }
            if hit {
                let [before, after, prev] = texts;
                tx.execute(
                    "UPDATE changes SET before = ?2, after = ?3, prev_after = ?4, erased = 1 \
                     WHERE id = ?1",
                    params![other.id, before, after, prev],
                )
                .db()?;
            }
        }
        tx.execute(
            "UPDATE changes SET before = NULL, after = NULL, prev_after = NULL, extended = 0, \
             erased = 1 WHERE id = ?1",
            [id.0],
        )
        .db()?;
        tx.commit().db()?;
        // Rebuilds the file from what is left, so no page keeps an earlier copy.
        conn.execute_batch("VACUUM").db()
    }
}

fn check_request(conn: &Connection, request: Option<RequestId>) -> Result<()> {
    if let Some(id) = request {
        conn.query_row("SELECT 1 FROM requests WHERE id = ?1", [id.0], |_| Ok(()))
            .optional()
            .db()?
            .ok_or(Error::NotFound)?;
    }
    Ok(())
}

/// The row an autosave extends instead of adding one.
fn autosave_row(conn: &Connection, change: &NewChange) -> Result<Option<i64>> {
    if change.origin != Origin::User
        || change.request.is_some()
        || change.depends_on.is_some()
        || change.after.is_none()
    {
        return Ok(None);
    }
    // The newest row about this name, including a move away from it. The last test keeps an edit
    // made outside the app out of the row, so that undo cannot take it back.
    conn.query_row(
        "SELECT id FROM (SELECT * FROM changes WHERE retracted = 0 AND kind = ?1 \
         AND (target = ?2 OR moved_from = ?2) ORDER BY id DESC LIMIT 1) \
         WHERE origin = 'user' AND request IS NULL AND depends_on IS NULL AND undoes IS NULL \
         AND undone_by IS NULL AND moved_from IS NULL AND erased = 0 AND deleted = 0 \
         AND julianday('now') - julianday(at) < 10.0 / 1440 AND after IS ?3",
        params![change.target.kind, change.target.id, change.before],
        |r| r.get(0),
    )
    .optional()
    .db()
}

fn record_in(tx: &rusqlite::Transaction<'_>, change: &NewChange) -> Result<i64> {
    check_request(tx, change.request)?;
    if let Some(on) = change.depends_on {
        store::get(tx, on.0)?;
    }
    match autosave_row(tx, change)? {
        Some(id) => {
            tx.execute(
                "UPDATE changes SET prev_after = after, after = ?2, extended = 1 WHERE id = ?1",
                params![id, change.after],
            )
            .db()?;
            Ok(id)
        }
        None => store::insert(
            tx,
            Insert {
                request: change.request.map(|r| r.0),
                origin: change.origin,
                kind: &change.target.kind,
                target: &change.target.id,
                before: change.before.as_deref(),
                after: change.after.as_deref(),
                label: &change.label,
                moved_from: None,
                undoes: None,
                depends_on: change.depends_on.map(|c| c.0),
                continues: false,
            },
        ),
    }
}
