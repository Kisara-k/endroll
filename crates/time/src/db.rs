//! Opening the time database: connection settings, the schema and its versioned upgrade.

use std::cell::OnceCell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agent_kit::history::Journal;
use rusqlite::{Connection, Transaction, TransactionBehavior};

use crate::changes::Recording;
use crate::error::{Result, invalid};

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
    // Version 4: focus sessions and schedules. `counters` hold numbers that only grow. `options`
    // and `session` are JSON. `continues_id`, `schedule_id` and the days of a schedule may name
    // rows that are gone.
    "CREATE TABLE counters (name TEXT PRIMARY KEY, value INTEGER NOT NULL);
    CREATE TABLE focus_sessions (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        status TEXT NOT NULL CHECK (status IN ('running', 'paused', 'completed', 'ended_early')),
        started_ts INTEGER NOT NULL,
        planned_ms INTEGER,
        ends_ts INTEGER,
        resumed_ts INTEGER,
        paused_ts INTEGER,
        pause_kind TEXT CHECK (pause_kind IN ('user', 'away', 'break')),
        pause_until INTEGER,
        paused_left_ms INTEGER,
        focused_ms INTEGER NOT NULL DEFAULT 0,
        ended_ts INTEGER,
        finish_no INTEGER UNIQUE,
        intention TEXT NOT NULL DEFAULT '',
        project_id INTEGER REFERENCES projects(id) ON DELETE SET NULL,
        continues_id INTEGER,
        schedule_id INTEGER,
        schedule_day INTEGER,
        last_seen_ts INTEGER,
        options TEXT NOT NULL DEFAULT '{}',
        ref_source TEXT,
        ref_id TEXT,
        created_by TEXT NOT NULL CHECK (length(created_by) > 0),
        updated_ts INTEGER NOT NULL
    );
    CREATE UNIQUE INDEX focus_one_active ON focus_sessions((1))
        WHERE status IN ('running', 'paused');
    CREATE INDEX focus_sessions_start ON focus_sessions(started_ts);
    CREATE INDEX focus_sessions_project ON focus_sessions(project_id);
    CREATE TABLE focus_goals (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        session_id INTEGER NOT NULL REFERENCES focus_sessions(id) ON DELETE CASCADE,
        position INTEGER NOT NULL,
        text TEXT NOT NULL,
        done_ts INTEGER
    );
    CREATE INDEX focus_goals_session ON focus_goals(session_id);
    CREATE TABLE focus_events (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        session_id INTEGER NOT NULL REFERENCES focus_sessions(id) ON DELETE CASCADE,
        ts INTEGER NOT NULL,
        kind TEXT NOT NULL,
        subject TEXT NOT NULL DEFAULT '',
        note TEXT NOT NULL DEFAULT '',
        until_ts INTEGER
    );
    CREATE INDEX focus_events_session ON focus_events(session_id);
    CREATE TABLE focus_schedules (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL DEFAULT '',
        enabled INTEGER NOT NULL DEFAULT 1,
        day INTEGER,
        weekdays INTEGER,
        start_minute INTEGER NOT NULL CHECK (start_minute BETWEEN 0 AND 1439),
        from_day INTEGER NOT NULL,
        session TEXT NOT NULL,
        project_id INTEGER REFERENCES projects(id) ON DELETE SET NULL,
        created_by TEXT NOT NULL CHECK (length(created_by) > 0),
        updated_ts INTEGER NOT NULL,
        CHECK ((day IS NULL) <> (weekdays IS NULL))
    );
    CREATE TABLE focus_schedule_days (
        schedule_id INTEGER NOT NULL,
        day INTEGER NOT NULL,
        state TEXT NOT NULL CHECK (state IN ('started', 'missed', 'skipped')),
        session_id INTEGER,
        PRIMARY KEY (schedule_id, day)
    );
    ALTER TABLE entries ADD COLUMN session_id INTEGER
        REFERENCES focus_sessions(id) ON DELETE SET NULL;
    CREATE INDEX entries_session ON entries(session_id);
    ALTER TABLE projects ADD COLUMN why TEXT NOT NULL DEFAULT '';",
    // Version 5: lists of what a session keeps away or allows, with a first one.
    "CREATE TABLE block_lists (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL,
        name_key TEXT NOT NULL UNIQUE,
        mode TEXT NOT NULL CHECK (mode IN ('block', 'allow')),
        created_by TEXT NOT NULL CHECK (length(created_by) > 0),
        updated_ts INTEGER NOT NULL
    );
    CREATE TABLE block_items (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        list_id INTEGER NOT NULL REFERENCES block_lists(id) ON DELETE CASCADE,
        kind TEXT NOT NULL CHECK (kind IN ('app', 'site')),
        pattern TEXT NOT NULL CHECK (length(pattern) > 0),
        action TEXT NOT NULL DEFAULT 'close' CHECK (action IN ('close', 'minimize'))
    );
    CREATE INDEX block_items_list ON block_items(list_id);
    INSERT INTO block_lists (name, name_key, mode, created_by, updated_ts)
        VALUES ('Distractions', 'distractions', 'block', 'endroll', 0);
    INSERT INTO block_items (list_id, kind, pattern)
        SELECT b.id, 'site', s.column1 FROM block_lists b, (VALUES
            ('youtube.com'), ('netflix.com'), ('twitch.tv'), ('tiktok.com'), ('instagram.com'),
            ('facebook.com'), ('x.com'), ('reddit.com')) s;",
    // Version 6: websites. The table of rules is made again for the wider CHECK; its counter is
    // carried over, so the id of a deleted rule is never given out again.
    "ALTER TABLE spans ADD COLUMN site TEXT NOT NULL DEFAULT '';
    ALTER TABLE assignments ADD COLUMN site TEXT CHECK (site IS NULL OR length(site) > 0);
    CREATE TABLE rules_new (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
        field TEXT NOT NULL CHECK (field IN ('app', 'title', 'site')),
        pattern TEXT NOT NULL CHECK (length(pattern) > 0),
        priority INTEGER NOT NULL DEFAULT 0,
        enabled INTEGER NOT NULL DEFAULT 1,
        from_ts INTEGER,
        source TEXT NOT NULL DEFAULT 'user' CHECK (length(source) > 0)
    );
    INSERT INTO rules_new (id, project_id, field, pattern, priority, enabled, from_ts, source)
        SELECT id, project_id, field, pattern, priority, enabled, from_ts, source FROM rules;
    DELETE FROM sqlite_sequence WHERE name = 'rules_new';
    INSERT INTO sqlite_sequence (name, seq)
        SELECT 'rules_new', seq FROM sqlite_sequence WHERE name = 'rules';
    DROP TABLE rules;
    ALTER TABLE rules_new RENAME TO rules;
    CREATE INDEX rules_project ON rules(project_id);",
    // Version 7: time the user was there without input (a video, a call), and projects whose
    // activity counts as a break.
    "ALTER TABLE spans ADD COLUMN passive INTEGER NOT NULL DEFAULT 0;
    ALTER TABLE projects ADD COLUMN is_break INTEGER NOT NULL DEFAULT 0;",
    // Version 8: to-dos. Deleted ones stay as rows. A goal made from a to-do has no state of its
    // own.
    "CREATE TABLE todos (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        title TEXT NOT NULL CHECK (length(title) > 0),
        note TEXT NOT NULL DEFAULT '',
        project_id INTEGER REFERENCES projects(id) ON DELETE SET NULL,
        position INTEGER NOT NULL,
        done_ts INTEGER,
        deleted_ts INTEGER,
        created_ts INTEGER NOT NULL,
        updated_ts INTEGER NOT NULL,
        change_no INTEGER NOT NULL UNIQUE,
        ref_source TEXT,
        ref_id TEXT,
        created_by TEXT NOT NULL CHECK (length(created_by) > 0)
    );
    ALTER TABLE entries ADD COLUMN todo_id INTEGER REFERENCES todos(id);
    CREATE INDEX entries_todo ON entries(todo_id);
    ALTER TABLE focus_sessions ADD COLUMN todo_id INTEGER REFERENCES todos(id);
    ALTER TABLE focus_goals ADD COLUMN todo_id INTEGER REFERENCES todos(id);",
    // Version 9: time goals and limits.
    "CREATE TABLE time_goals (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        direction TEXT NOT NULL CHECK (direction IN ('at_least', 'at_most')),
        ms INTEGER NOT NULL CHECK (ms > 0),
        per TEXT NOT NULL CHECK (per IN ('day', 'week')),
        field TEXT NOT NULL CHECK (field IN ('project', 'app', 'site')),
        value TEXT NOT NULL CHECK (length(value) > 0),
        block INTEGER NOT NULL DEFAULT 0,
        enabled INTEGER NOT NULL DEFAULT 1,
        created_by TEXT NOT NULL CHECK (length(created_by) > 0),
        updated_ts INTEGER NOT NULL
    );",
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
    /// and upgrading an older schema in place. Fails with [`crate::Error::Invalid`] when the file was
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

    /// Wait at most this long for another program's write. The recorder's focus side answers the
    /// user and must not stand still.
    pub fn set_busy_timeout(&self, timeout: Duration) -> Result<()> {
        Ok(self.conn.busy_timeout(timeout)?)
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

/// Repeat `f` while another connection holds the lock, for as long as the busy timeout.
fn retry_busy<T>(mut f: impl FnMut() -> Result<T>) -> Result<T> {
    let deadline = Instant::now() + BUSY_TIMEOUT;
    loop {
        match f() {
            Err(e) if e.is_busy() && Instant::now() < deadline => {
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
    use crate::{Error, NewEntry, NewSpan, USER};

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
    fn a_write_while_another_connection_writes_fails_as_busy() {
        let (dir, db) = open();
        let other = TimeDb::open(&dir.path().join("time.db")).unwrap();
        other.set_busy_timeout(Duration::from_millis(20)).unwrap();
        db.write(|_| {
            assert!(other.write(|_| Ok(())).unwrap_err().is_busy());
            Ok(())
        })
        .unwrap();
        other.write(|_| Ok(())).unwrap();
        assert!(!Error::NotFound.is_busy());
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
                ..Default::default()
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

    /// A project as an earlier release wrote it.
    fn old_project(old: &TimeDb) -> crate::Project {
        old.conn
            .execute_batch(
                "INSERT INTO projects (id, name, name_key, color, created_ts)
                 VALUES (1, 'Endroll', 'endroll', '#4f8cff', 5);",
            )
            .unwrap();
        crate::Project {
            id: 1,
            name: "Endroll".into(),
            color: "#4f8cff".into(),
            created_ts: 5,
            ..Default::default()
        }
    }

    #[test]
    fn a_version_1_file_is_upgraded_and_keeps_its_rows() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("time.db");
        // A file as the previous release left it: only the first step applied.
        let old = TimeDb::open_with(&path, &MIGRATIONS[..1]).unwrap();
        assert_eq!(version(&old), 1);
        let p = old_project(&old);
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
    fn a_version_2_file_is_upgraded_and_keeps_its_rules_and_their_counter() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("time.db");
        let old = TimeDb::open_with(&path, &MIGRATIONS[..2]).unwrap();
        assert_eq!(version(&old), 2);
        let p = old_project(&old);
        old.conn
            .execute(
                "INSERT INTO rules (project_id, field, pattern, priority, enabled)
                 VALUES (?1, 'app', 'code', 4, 1)",
                [p.id],
            )
            .unwrap();
        old.conn
            .execute_batch(
                "INSERT INTO rules (id, project_id, field, pattern) VALUES (9, 1, 'app', 'gone');
                 DELETE FROM rules WHERE id = 9;",
            )
            .unwrap();
        drop(old);

        let db = TimeDb::open(&path).unwrap();
        assert_eq!(version(&db), SCHEMA_VERSION);
        assert_eq!(db.projects(true).unwrap(), vec![p.clone()]);
        let rules = db.rules().unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!((rules[0].pattern.as_str(), rules[0].priority), ("code", 4));
        assert_eq!(rules[0].from_ts, None);
        assert_eq!(rules[0].source, USER);
        assert!(db.assignments().unwrap().is_empty());
        let next = db
            .rule_create(&crate::NewRule {
                project_id: p.id,
                field: crate::RuleField::Site,
                pattern: "example.com".into(),
                priority: 9,
                enabled: false,
            })
            .unwrap();
        assert_eq!((next.id, next.field), (10, crate::RuleField::Site));
        // The old rule still sorts past activity, and the new table takes rows.
        let sorter = db.sorter().unwrap();
        assert_eq!(
            sorter
                .sort(0, "code.exe", "Code", "x", "")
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
                ..Default::default()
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
