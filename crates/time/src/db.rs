//! Opening the time database: connection settings, the schema and its versioned upgrade.

use std::cell::OnceCell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agent_kit::history::Journal;
use rusqlite::{Connection, ErrorCode, Transaction, TransactionBehavior};

use crate::changes::Recording;
use crate::error::{Error, Result, invalid};

/// Schema version this build reads and writes (`PRAGMA user_version`).
pub const SCHEMA_VERSION: i64 = MIGRATIONS.len() as i64;

/// How long a connection waits for another process's write to finish.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// One step per schema version: step `n` (counted from 0) takes a database from version `n` to
/// `n + 1`. Steps are only ever appended; a released step is never edited.
const MIGRATIONS: &[&str] = &[
    // Version 1.
    // `name_key` is the lower-cased name: uniqueness ignoring case for every script, which
    // SQLite's NOCASE (ASCII only) would not give.
    // AUTOINCREMENT keeps the ids of deleted rows from being handed out again.
    "CREATE TABLE spans (
        id INTEGER PRIMARY KEY,
        start_ts INTEGER NOT NULL,
        end_ts INTEGER NOT NULL,
        app TEXT NOT NULL,
        app_name TEXT NOT NULL,
        title TEXT NOT NULL
    );
    CREATE INDEX spans_start ON spans(start_ts);
    CREATE INDEX spans_end ON spans(end_ts);
    CREATE TABLE projects (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL,
        name_key TEXT NOT NULL UNIQUE,
        color TEXT NOT NULL,
        archived INTEGER NOT NULL DEFAULT 0,
        created_ts INTEGER NOT NULL
    );
    CREATE TABLE entries (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        start_ts INTEGER NOT NULL,
        end_ts INTEGER,
        project_id INTEGER REFERENCES projects(id) ON DELETE SET NULL,
        description TEXT NOT NULL DEFAULT '',
        owner TEXT NOT NULL CHECK (length(owner) > 0),
        created_by TEXT NOT NULL CHECK (length(created_by) > 0),
        created_ts INTEGER NOT NULL,
        updated_ts INTEGER NOT NULL,
        CHECK (end_ts IS NULL OR end_ts >= start_ts)
    );
    CREATE UNIQUE INDEX entries_one_running ON entries(owner) WHERE end_ts IS NULL;
    CREATE INDEX entries_start ON entries(start_ts);
    CREATE INDEX entries_project ON entries(project_id);
    CREATE TABLE rules (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        field TEXT NOT NULL CHECK (field IN ('app', 'title')),
        pattern TEXT NOT NULL CHECK (length(pattern) > 0),
        priority INTEGER NOT NULL DEFAULT 0,
        enabled INTEGER NOT NULL DEFAULT 1
    );
    CREATE INDEX rules_project ON rules(project_id);",
    // Version 2: tags on entries. `name_key` is the lower-cased name, as for projects. A tag is
    // created by use and stays until it is deleted; deleting a tag or an entry removes the links.
    "CREATE TABLE tags (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL,
        name_key TEXT NOT NULL UNIQUE
    );
    CREATE TABLE entry_tags (
        entry_id INTEGER NOT NULL REFERENCES entries(id) ON DELETE CASCADE,
        tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
        PRIMARY KEY (entry_id, tag_id)
    );
    CREATE INDEX entry_tags_tag ON entry_tags(tag_id);",
    // Version 3: explicit assignments of activity to a project, and on rules the time from which
    // they apply (null means always) and who made them. Rules of an older file were made by hand
    // or through the command-line program, which did not say who; they count as the user's.
    "CREATE TABLE assignments (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        start_ts INTEGER NOT NULL,
        end_ts INTEGER NOT NULL,
        app TEXT NOT NULL CHECK (length(app) > 0),
        title TEXT CHECK (title IS NULL OR length(title) > 0),
        project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        source TEXT NOT NULL CHECK (length(source) > 0),
        created_ts INTEGER NOT NULL,
        CHECK (end_ts > start_ts)
    );
    CREATE INDEX assignments_project ON assignments(project_id);
    ALTER TABLE rules ADD COLUMN from_ts INTEGER;
    ALTER TABLE rules ADD COLUMN source TEXT NOT NULL DEFAULT 'user' CHECK (length(source) > 0);",
];

/// The time record: one connection to `time.db`, and the journal of its changes in `history.db`
/// in the same folder.
///
/// Open one per thread; several processes may have the file open at once.
pub struct TimeDb {
    pub(crate) conn: Connection,
    pub(crate) journal_path: PathBuf,
    /// Opened by [`TimeDb::journal`].
    pub(crate) journal: OnceCell<Journal>,
    pub(crate) recording: Recording,
}

impl TimeDb {
    /// Open the database at `path`, creating the file, its directory and the schema when missing
    /// and upgrading an older schema in place. Fails with [`Error::Invalid`] when the file was
    /// written by a newer build.
    pub fn open(path: &Path) -> Result<Self> {
        Self::open_with(path, MIGRATIONS)
    }

    /// Open the database at its standard place, [`end_core::paths::time_db_path`].
    pub fn open_default() -> Result<Self> {
        Self::open(&end_core::paths::time_db_path())
    }

    pub(crate) fn open_with(path: &Path, migrations: &[&str]) -> Result<Self> {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(BUSY_TIMEOUT)?;
        // WAL lets the other processes read while one writes. Switching a fresh file to WAL
        // needs an exclusive lock that SQLite does not always wait for, hence the retry.
        retry_busy(|| Ok(conn.pragma_update(None, "journal_mode", "WAL")?))?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        retry_busy(|| upgrade(&conn, migrations))?;
        Ok(Self {
            conn,
            journal_path: path.with_file_name(end_core::paths::HISTORY_DB),
            journal: OnceCell::new(),
            recording: Recording::default(),
        })
    }

    /// Run `f` in a `BEGIN IMMEDIATE` transaction: the write lock is taken before the first
    /// read, so what `f` reads cannot change under it. Committed when `f` succeeds, rolled back
    /// otherwise.
    pub(crate) fn write<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let tx = Transaction::new_unchecked(&self.conn, TransactionBehavior::Immediate)?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }
}

fn user_version(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

fn check_version(found: i64, target: i64) -> Result<()> {
    if found > target {
        return invalid(format!(
            "the time record was written by a newer version of Endroll (format {found}, this \
             version reads up to {target}); update Endroll to open it"
        ));
    }
    if found < 0 {
        return invalid(format!("the time record has an unknown format ({found})"));
    }
    Ok(())
}

/// Bring the schema to the latest version. The version is read again inside the transaction, so
/// two processes that start together do not both apply a step.
fn upgrade(conn: &Connection, migrations: &[&str]) -> Result<()> {
    let target = migrations.len() as i64;
    let found = user_version(conn)?;
    check_version(found, target)?;
    if found == target {
        return Ok(());
    }
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
    let found = user_version(&tx)?;
    check_version(found, target)?;
    for step in &migrations[found as usize..] {
        tx.execute_batch(step)?;
    }
    tx.pragma_update(None, "user_version", target)?;
    tx.commit()?;
    Ok(())
}

fn is_busy(e: &Error) -> bool {
    matches!(
        e,
        Error::Db(rusqlite::Error::SqliteFailure(f, _))
            if matches!(f.code, ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
    )
}

/// Repeat `f` while another connection holds the lock, for as long as the busy timeout.
fn retry_busy<T>(mut f: impl FnMut() -> Result<T>) -> Result<T> {
    let deadline = Instant::now() + BUSY_TIMEOUT;
    loop {
        match f() {
            Err(e) if is_busy(&e) && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            other => return other,
        }
    }
}

#[cfg(test)]
pub(crate) mod testutil {
    use super::*;

    /// 2026-06-15 12:00:00 UTC.
    pub const T0: i64 = 1_781_524_800_000;
    pub const MIN: i64 = 60_000;
    pub const HOUR: i64 = 3_600_000;
    pub const DAY: i64 = 86_400_000;

    pub fn open() -> (tempfile::TempDir, TimeDb) {
        let dir = tempfile::tempdir().unwrap();
        let db = TimeDb::open(&dir.path().join("time.db")).unwrap();
        (dir, db)
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::*;
    use super::*;
    use crate::{NewEntry, NewSpan, USER};

    fn version(db: &TimeDb) -> i64 {
        user_version(&db.conn).unwrap()
    }

    #[test]
    fn open_creates_the_directory_the_schema_and_sets_the_connection_up() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("home").join("time.db");
        let db = TimeDb::open(&path).unwrap();
        assert!(path.is_file());
        assert_eq!(version(&db), SCHEMA_VERSION);
        let mode: String = db
            .conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode.to_lowercase(), "wal");
        let fk: i64 = db
            .conn
            .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
            .unwrap();
        assert_eq!(fk, 1);
        let busy: i64 = db
            .conn
            .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
            .unwrap();
        assert_eq!(busy, 5000);
    }

    #[test]
    fn reopening_keeps_the_data() {
        let (dir, db) = open();
        let path = dir.path().join("time.db");
        let p = db.project_create("Endroll", None, T0).unwrap();
        let e = db
            .entry_add(
                &NewEntry {
                    start_ts: T0,
                    end_ts: Some(T0 + HOUR),
                    project_id: Some(p.id),
                    description: "work".into(),
                    owner: USER.into(),
                    created_by: USER.into(),
                    tags: Vec::new(),
                },
                T0 + HOUR,
            )
            .unwrap();
        let s = db
            .span_open(&NewSpan {
                start_ts: T0,
                app: "code.exe".into(),
                app_name: "Code".into(),
                title: "main.rs".into(),
            })
            .unwrap();
        drop(db);
        let db = TimeDb::open(&path).unwrap();
        assert_eq!(db.projects(true).unwrap(), vec![p]);
        assert_eq!(db.entry(e.id).unwrap(), Some(e));
        assert_eq!(db.spans_between(T0 - 1, T0 + 1).unwrap()[0].id, s);
    }

    #[test]
    fn a_database_newer_than_the_build_is_refused_and_left_alone() {
        let (dir, db) = open();
        let path = dir.path().join("time.db");
        db.conn
            .pragma_update(None, "user_version", SCHEMA_VERSION + 1)
            .unwrap();
        drop(db);
        match TimeDb::open(&path) {
            Err(Error::Invalid(msg)) => assert!(msg.contains("newer version"), "{msg}"),
            other => panic!("expected Invalid, got {:?}", other.map(|_| ())),
        }
        let raw = Connection::open(&path).unwrap();
        assert_eq!(user_version(&raw).unwrap(), SCHEMA_VERSION + 1);
    }

    #[test]
    fn an_older_format_is_upgraded_in_place_and_keeps_its_rows() {
        // The file is at today's version; a build with one more step must apply exactly that
        // step, once, and keep what is there.
        let (dir, db) = open();
        let path = dir.path().join("time.db");
        let p = db.project_create("Endroll", None, T0).unwrap();
        drop(db);

        let mut next: Vec<&str> = MIGRATIONS.to_vec();
        next.push(
            "ALTER TABLE projects ADD COLUMN note TEXT NOT NULL DEFAULT 'none';
             CREATE TABLE extras (id INTEGER PRIMARY KEY);",
        );
        let db = TimeDb::open_with(&path, &next).unwrap();
        assert_eq!(version(&db), SCHEMA_VERSION + 1);
        assert_eq!(db.projects(true).unwrap(), vec![p.clone()]);
        let note: String = db
            .conn
            .query_row("SELECT note FROM projects WHERE id = ?1", [p.id], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(note, "none");
        drop(db);

        // Opening again does not run the step a second time (it would fail: duplicate column).
        let db = TimeDb::open_with(&path, &next).unwrap();
        assert_eq!(version(&db), SCHEMA_VERSION + 1);
        drop(db);

        // And the older build now refuses the upgraded file.
        assert!(matches!(TimeDb::open(&path), Err(Error::Invalid(_))));
    }

    #[test]
    fn a_version_1_file_is_upgraded_and_keeps_its_rows() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("time.db");
        // A file as the previous release left it: only the first step applied.
        let old = TimeDb::open_with(&path, &MIGRATIONS[..1]).unwrap();
        assert_eq!(version(&old), 1);
        let p = old.project_create("Endroll", None, T0).unwrap();
        old.conn
            .execute(
                "INSERT INTO entries (start_ts, end_ts, project_id, description, owner, created_by,
                                      created_ts, updated_ts)
                 VALUES (?1, ?2, ?3, 'old work', 'user', 'user', 0, 0)",
                (T0, T0 + HOUR, p.id),
            )
            .unwrap();
        drop(old);

        let db = TimeDb::open(&path).unwrap();
        assert_eq!(version(&db), SCHEMA_VERSION);
        let all = db
            .entries_between(T0 - 1, T0 + 2 * HOUR, &crate::OwnerFilter::All)
            .unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].description, "old work");
        assert!(all[0].tags.is_empty());
        assert!(db.tags().unwrap().is_empty());
        // The new tables work on the upgraded file.
        let tagged = db
            .entry_update(
                all[0].id,
                &crate::EntryPatch {
                    tags: Some(vec!["deep".into()]),
                    ..Default::default()
                },
                T0,
            )
            .unwrap();
        assert_eq!(tagged.tags, vec!["deep".to_string()]);
    }

    #[test]
    fn a_version_2_file_is_upgraded_to_version_3_and_keeps_its_rules() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("time.db");
        let old = TimeDb::open_with(&path, &MIGRATIONS[..2]).unwrap();
        assert_eq!(version(&old), 2);
        let p = old.project_create("Endroll", None, T0).unwrap();
        old.conn
            .execute(
                "INSERT INTO rules (project_id, field, pattern, priority, enabled)
                 VALUES (?1, 'app', 'code', 4, 1)",
                [p.id],
            )
            .unwrap();
        drop(old);

        let db = TimeDb::open(&path).unwrap();
        assert_eq!(version(&db), 3);
        assert_eq!(db.projects(true).unwrap(), vec![p.clone()]);
        let rules = db.rules().unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!((rules[0].pattern.as_str(), rules[0].priority), ("code", 4));
        assert_eq!(rules[0].from_ts, None);
        assert_eq!(rules[0].source, USER);
        assert!(db.assignments().unwrap().is_empty());
        // The old rule still sorts past activity, and the new table takes rows.
        let sorter = db.sorter().unwrap();
        assert_eq!(
            sorter
                .sort(0, "code.exe", "Code", "x")
                .map(|s| s.project_id),
            Some(p.id)
        );
        db.assignment_create(
            &crate::NewAssignment {
                start_ts: T0,
                end_ts: T0 + HOUR,
                app: "code.exe".into(),
                title: None,
                project_id: p.id,
                source: USER.into(),
            },
            T0,
        )
        .unwrap();
        assert_eq!(db.assignments().unwrap().len(), 1);
    }

    #[test]
    fn a_failed_upgrade_step_changes_nothing() {
        let (dir, db) = open();
        let path = dir.path().join("time.db");
        drop(db);
        let mut broken: Vec<&str> = MIGRATIONS.to_vec();
        broken.push("CREATE TABLE half (id INTEGER PRIMARY KEY); CREATE TABLE spans (x);");
        assert!(matches!(
            TimeDb::open_with(&path, &broken),
            Err(Error::Db(_))
        ));
        let db = TimeDb::open(&path).unwrap();
        assert_eq!(version(&db), SCHEMA_VERSION);
        let half: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name = 'half'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(half, 0);
    }

    #[test]
    fn threads_opening_a_new_file_at_once_all_succeed() {
        for round in 0..5 {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join(format!("time-{round}.db"));
            let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
            let handles: Vec<_> = (0..4)
                .map(|i| {
                    let path = path.clone();
                    let barrier = barrier.clone();
                    std::thread::spawn(move || {
                        barrier.wait();
                        let db = TimeDb::open(&path).unwrap();
                        db.project_create(&format!("project {i}"), None, T0)
                            .unwrap();
                    })
                })
                .collect();
            for h in handles {
                h.join().unwrap();
            }
            let db = TimeDb::open(&path).unwrap();
            assert_eq!(version(&db), SCHEMA_VERSION);
            assert_eq!(db.projects(true).unwrap().len(), 4);
        }
    }

    #[test]
    fn the_schema_itself_forbids_a_second_running_entry_and_a_backwards_entry() {
        let (_d, db) = open();
        let insert =
            "INSERT INTO entries (start_ts, end_ts, owner, created_by, created_ts, updated_ts)
                      VALUES (?1, ?2, 'user', 'user', 0, 0)";
        db.conn.execute(insert, (10, None::<i64>)).unwrap();
        assert!(db.conn.execute(insert, (20, None::<i64>)).is_err());
        assert!(db.conn.execute(insert, (20, Some(19))).is_err());
        db.conn.execute(insert, (20, Some(20))).unwrap();
    }
}
