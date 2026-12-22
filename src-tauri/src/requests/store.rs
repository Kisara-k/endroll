//! The queue's file, `state.db` beside `time.db`, written by the viewer program only. A request is
//! one row holding its JSON, with the columns the queue is searched by. Every change goes through
//! `update`, so two writers never lose each other's.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use rusqlite::{Connection, OptionalExtension, params};

use super::{Request, Review, State};
use crate::engine::Result;

pub struct Store {
    db: Mutex<Connection>,
}

fn broken(e: impl std::fmt::Display) -> String {
    format!("The saved requests could not be used: {e}")
}

pub fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn read(data: &str) -> Result<Request> {
    serde_json::from_str(data).map_err(broken)
}

fn missing() -> String {
    "That request no longer exists.".to_string()
}

impl Store {
    pub fn open(path: &Path) -> Result<Store> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(broken)?;
        }
        let db = Connection::open(path).map_err(broken)?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS requests (id INTEGER PRIMARY KEY AUTOINCREMENT, \
             state TEXT NOT NULL, queued INTEGER NOT NULL, data TEXT NOT NULL); \
             CREATE TABLE IF NOT EXISTS reviews (request INTEGER PRIMARY KEY, data TEXT NOT NULL);",
        )
        .map_err(broken)?;
        Ok(Store { db: Mutex::new(db) })
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Saves a new request and gives it its id.
    pub fn insert(&self, mut request: Request) -> Result<Request> {
        let mut db = self.lock();
        let tx = db.transaction().map_err(broken)?;
        tx.execute(
            "INSERT INTO requests (state, queued, data) VALUES (?1, \
             (SELECT COALESCE(MAX(queued), 0) + 1 FROM requests), '')",
            params![request.state.name()],
        )
        .map_err(broken)?;
        request.id = tx.last_insert_rowid();
        let data = serde_json::to_string(&request).map_err(broken)?;
        tx.execute(
            "UPDATE requests SET data = ?2 WHERE id = ?1",
            params![request.id, data],
        )
        .map_err(broken)?;
        tx.commit().map_err(broken)?;
        Ok(request)
    }

    pub fn get(&self, id: i64) -> Result<Request> {
        let data: Option<String> = self
            .lock()
            .query_row("SELECT data FROM requests WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()
            .map_err(broken)?;
        read(&data.ok_or_else(missing)?)
    }

    /// Changes one request. Nothing is saved when `change` fails. A request that becomes waiting
    /// joins the end of the line.
    pub fn update<T>(
        &self,
        id: i64,
        change: impl FnOnce(&mut Request) -> Result<T>,
    ) -> Result<(Request, T)> {
        let db = self.lock();
        let data: Option<String> = db
            .query_row("SELECT data FROM requests WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()
            .map_err(broken)?;
        let mut request = read(&data.ok_or_else(missing)?)?;
        let before = request.state;
        let out = change(&mut request)?;
        request.updated = now();
        let data = serde_json::to_string(&request).map_err(broken)?;
        let rejoins = request.state == State::Waiting && before != State::Waiting;
        db.execute(
            "UPDATE requests SET state = ?2, data = ?3, queued = CASE WHEN ?4 THEN \
             (SELECT COALESCE(MAX(queued), 0) + 1 FROM requests) ELSE queued END WHERE id = ?1",
            params![id, request.state.name(), data, rejoins],
        )
        .map_err(broken)?;
        Ok((request, out))
    }

    fn many(&self, sql: &str, params: impl rusqlite::Params) -> Result<Vec<Request>> {
        let db = self.lock();
        let mut statement = db.prepare(sql).map_err(broken)?;
        let rows = statement
            .query_map(params, |r| r.get::<_, String>(0))
            .map_err(broken)?;
        rows.map(|data| read(&data.map_err(broken)?)).collect()
    }

    /// Newest first.
    pub fn list(&self, limit: usize) -> Result<Vec<Request>> {
        self.many(
            "SELECT data FROM requests ORDER BY id DESC LIMIT ?1",
            params![i64::try_from(limit).unwrap_or(i64::MAX)],
        )
    }

    pub fn in_state(&self, state: State) -> Result<Vec<Request>> {
        self.many(
            "SELECT data FROM requests WHERE state = ?1 ORDER BY queued",
            params![state.name()],
        )
    }

    /// The request that has waited longest.
    pub fn next_waiting(&self) -> Result<Option<i64>> {
        self.lock()
            .query_row(
                "SELECT id FROM requests WHERE state = 'waiting' ORDER BY queued LIMIT 1",
                [],
                |r| r.get(0),
            )
            .optional()
            .map_err(broken)
    }

    pub fn save_review(&self, id: i64, review: &Review) -> Result<()> {
        let data = serde_json::to_string(review).map_err(broken)?;
        self.lock()
            .execute(
                "INSERT OR REPLACE INTO reviews (request, data) VALUES (?1, ?2)",
                params![id, data],
            )
            .map_err(broken)?;
        Ok(())
    }

    pub fn review(&self, id: i64) -> Result<Option<Review>> {
        let data: Option<String> = self
            .lock()
            .query_row("SELECT data FROM reviews WHERE request = ?1", [id], |r| {
                r.get(0)
            })
            .optional()
            .map_err(broken)?;
        data.map(|d| serde_json::from_str(&d).map_err(broken))
            .transpose()
    }
}
