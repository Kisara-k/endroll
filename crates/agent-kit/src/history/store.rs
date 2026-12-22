//! The SQLite side: schema, rows, and which name an old change's target has now.
use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{ChangeId, ChangeRow, Error, Origin, RequestId, Result, Target};

pub(super) const NOW: &str = "strftime('%Y-%m-%dT%H:%M:%fZ','now')";

const SCHEMA: &str = "
PRAGMA journal_mode=TRUNCATE;
PRAGMA secure_delete=ON;
CREATE TABLE IF NOT EXISTS requests (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at TEXT NOT NULL,
    origin TEXT NOT NULL,
    text TEXT NOT NULL,
    state TEXT NOT NULL,
    reason TEXT,
    is_undo INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS changes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    request INTEGER,
    at TEXT NOT NULL,
    origin TEXT NOT NULL,
    kind TEXT NOT NULL,
    target TEXT NOT NULL,
    before TEXT,
    after TEXT,
    label TEXT NOT NULL,
    created INTEGER NOT NULL DEFAULT 0,
    deleted INTEGER NOT NULL DEFAULT 0,
    moved_from TEXT,
    undoes INTEGER,
    undone_by INTEGER,
    depends_on INTEGER,
    erased INTEGER NOT NULL DEFAULT 0,
    retracted INTEGER NOT NULL DEFAULT 0,
    -- A creation that brings the same item back, not a new one under an old name.
    continues INTEGER NOT NULL DEFAULT 0,
    -- The content before the last autosave extension, for `retract`.
    prev_after TEXT,
    extended INTEGER NOT NULL DEFAULT 0,
    -- The undo request that reported a conflict, so `resolve` records into it.
    pending INTEGER
);
CREATE INDEX IF NOT EXISTS changes_target ON changes (kind, target);
CREATE INDEX IF NOT EXISTS changes_request ON changes (request);
CREATE INDEX IF NOT EXISTS changes_depends ON changes (depends_on);
";

const COLUMNS: &str = "id, request, at, origin, kind, target, label, created, deleted, moved_from, \
                       undoes, undone_by, depends_on, erased, retracted, pending";

pub(super) trait Db<T> {
    fn db(self) -> Result<T>;
}

impl<T> Db<T> for rusqlite::Result<T> {
    fn db(self) -> Result<T> {
        self.map_err(|e| {
            Error::Store(format!(
                "The change history could not be read or saved: {e}"
            ))
        })
    }
}

pub(super) fn open(conn: &Connection) -> Result<()> {
    conn.busy_timeout(std::time::Duration::from_secs(5)).db()?;
    conn.execute_batch(SCHEMA).db()
}

pub(super) fn origin_name(origin: Origin) -> &'static str {
    match origin {
        Origin::User => "user",
        Origin::AppAi => "app_ai",
        Origin::Franziska => "franziska",
        Origin::Agent => "agent",
    }
}

pub(super) fn origin_of(name: &str) -> Origin {
    match name {
        "app_ai" => Origin::AppAi,
        "franziska" => Origin::Franziska,
        "agent" => Origin::Agent,
        _ => Origin::User,
    }
}

/// A change without its texts.
#[derive(Debug, Clone)]
pub(super) struct Meta {
    pub id: i64,
    pub request: Option<i64>,
    pub at: String,
    pub origin: Origin,
    pub kind: String,
    pub target: String,
    pub label: String,
    pub created: bool,
    pub deleted: bool,
    pub moved_from: Option<String>,
    pub undoes: Option<i64>,
    pub undone_by: Option<i64>,
    pub depends_on: Option<i64>,
    pub erased: bool,
    pub retracted: bool,
    pub pending: Option<i64>,
}

impl Meta {
    fn read(row: &Row) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            request: row.get(1)?,
            at: row.get(2)?,
            origin: origin_of(&row.get::<_, String>(3)?),
            kind: row.get(4)?,
            target: row.get(5)?,
            label: row.get(6)?,
            created: row.get(7)?,
            deleted: row.get(8)?,
            moved_from: row.get(9)?,
            undoes: row.get(10)?,
            undone_by: row.get(11)?,
            depends_on: row.get(12)?,
            erased: row.get(13)?,
            retracted: row.get(14)?,
            pending: row.get(15)?,
        })
    }

    /// A move keeps the destination it had; other changes show the target's present id.
    pub fn into_row(self, present: String) -> ChangeRow {
        let id = match self.moved_from {
            Some(_) => self.target,
            None => present,
        };
        ChangeRow {
            id: ChangeId(self.id),
            request: self.request.map(RequestId),
            at: self.at,
            origin: self.origin,
            target: Target::new(self.kind, id),
            label: self.label,
            created: self.created,
            deleted: self.deleted,
            moved_from: self.moved_from,
            undoes: self.undoes.map(ChangeId),
            undone_by: self.undone_by.map(ChangeId),
            depends_on: self.depends_on.map(ChangeId),
            erased: self.erased,
        }
    }
}

pub(super) fn find(conn: &Connection, id: i64) -> Result<Option<Meta>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM changes WHERE id = ?1"),
        [id],
        Meta::read,
    )
    .optional()
    .db()
}

pub(super) fn get(conn: &Connection, id: i64) -> Result<Meta> {
    find(conn, id)?.ok_or(Error::NotFound)
}

/// Rows matching a condition, oldest first.
pub(super) fn select(
    conn: &Connection,
    condition: &str,
    args: impl rusqlite::Params,
) -> Result<Vec<Meta>> {
    let sql = format!("SELECT {COLUMNS} FROM changes WHERE {condition} ORDER BY id");
    let mut stmt = conn.prepare(&sql).db()?;
    let rows = stmt.query_map(args, Meta::read).db()?;
    rows.collect::<rusqlite::Result<_>>().db()
}

pub(super) fn texts(conn: &Connection, id: i64) -> Result<(Option<String>, Option<String>)> {
    conn.query_row(
        "SELECT before, after FROM changes WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .db()
}

/// A change about to be stored.
pub(super) struct Insert<'a> {
    pub request: Option<i64>,
    pub origin: Origin,
    pub kind: &'a str,
    pub target: &'a str,
    pub before: Option<&'a str>,
    pub after: Option<&'a str>,
    pub label: &'a str,
    pub moved_from: Option<&'a str>,
    pub undoes: Option<i64>,
    pub depends_on: Option<i64>,
    pub continues: bool,
}

pub(super) fn insert(conn: &Connection, c: Insert) -> Result<i64> {
    let moved = c.moved_from.is_some();
    conn.execute(
        &format!(
            "INSERT INTO changes (request, at, origin, kind, target, before, after, label, created, \
             deleted, moved_from, undoes, depends_on, continues) \
             VALUES (?1, {NOW}, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)"
        ),
        params![
            c.request,
            origin_name(c.origin),
            c.kind,
            c.target,
            c.before,
            c.after,
            c.label,
            !moved && c.before.is_none() && c.after.is_some(),
            !moved && c.before.is_some() && c.after.is_none(),
            c.moved_from,
            c.undoes,
            c.depends_on,
            c.continues,
        ],
    )
    .db()?;
    Ok(conn.last_insert_rowid())
}

/// Moves and fresh creations: what decides the present name of an older change's target.
pub(super) struct Lineage {
    moves: Vec<(i64, String, String, Option<String>)>,
    containers: Vec<(String, char)>,
}

impl Lineage {
    pub fn load(conn: &Connection, containers: &[(String, char)]) -> Result<Self> {
        let mut stmt = conn
            .prepare(
                "SELECT id, kind, target, moved_from FROM changes WHERE retracted = 0 AND \
                 (moved_from IS NOT NULL OR (created = 1 AND continues = 0 AND undoes IS NULL)) \
                 ORDER BY id",
            )
            .db()?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .db()?;
        let moves = rows.collect::<rusqlite::Result<_>>().db()?;
        Ok(Self {
            moves,
            containers: containers.to_vec(),
        })
    }

    /// Follows every later move. Undoing a move is itself a move, so undone ones cancel out.
    /// It stops where another item takes the name. A move of a container kind also moves
    /// every item of another kind whose id lies inside it.
    pub fn current_id(&self, meta: &Meta) -> String {
        let mut name = meta.target.clone();
        let later = self.moves.partition_point(|e| e.0 <= meta.id);
        for (_, kind, target, from) in &self.moves[later..] {
            if *kind != meta.kind {
                // A moved container (a folder) carries what is inside it.
                let sep = self.containers.iter().find(|c| c.0 == *kind).map(|c| c.1);
                if let (Some(sep), Some(from)) = (sep, from) {
                    let inside = name
                        .strip_prefix(from.as_str())
                        .filter(|rest| rest.starts_with(sep));
                    if let Some(rest) = inside {
                        name = format!("{target}{rest}");
                    }
                }
                continue;
            }
            if from.as_deref() == Some(name.as_str()) {
                name = target.clone();
            } else if *target == name {
                break;
            }
        }
        name
    }
}
