//! The archive: a SQLite database plus image files in one directory.
//!
//! Consistency rule: a row is inserted only after its image has been written under a temporary
//! name and renamed; deletion removes the row first and the files afterwards. A crash can
//! therefore leave an untracked file, but never an entry without a complete image.

use std::io;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, Local, TimeZone, Timelike};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

pub const DB_FILE: &str = "archive.db";
pub const IMAGE_DIR: &str = "images";
pub const IMAGE_EXT: &str = "webp";

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    Db(rusqlite::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(e) => write!(f, "file error: {e}"),
            Error::Db(e) => write!(f, "database error: {e}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        Error::Db(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// What a picture shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// One or all monitors.
    Monitor,
    /// A window, drawn by itself.
    Window,
    /// A window, cut out of the screen.
    Screen,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Monitor => "monitor",
            Source::Window => "window",
            Source::Screen => "screen",
        }
    }
}

/// A screenshot about to be stored. The image files must already exist.
#[derive(Debug, Clone)]
pub struct NewShot<'a> {
    /// Capture time, milliseconds since the Unix epoch.
    pub ts: i64,
    pub trigger: &'a str,
    /// Executable file name of the foreground window's process, lower case.
    pub app: &'a str,
    /// Display name of the application.
    pub app_name: &'a str,
    pub title: &'a str,
    /// Image path relative to the archive directory, with forward slashes.
    pub path: &'a str,
    pub width: u32,
    pub height: u32,
    /// Size of the image file.
    pub bytes: u64,
    /// Encoded thumbnail, stored in the database so an entry is one file plus one transaction.
    pub thumb: &'a [u8],
    pub source: Source,
    /// Handle of the window shown, 0 for monitors. Windows uses a handle again after a while, so
    /// it tells windows apart only among screenshots taken close together.
    pub window: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Shot {
    pub id: i64,
    pub ts: i64,
    pub trigger: String,
    pub app: String,
    pub app_name: String,
    pub title: String,
    pub path: String,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
    /// See [`Source`].
    pub source: String,
    pub window: i64,
    /// Never removed by the age and size limits.
    pub kept: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DaySummary {
    /// Local calendar day as YYYYMMDD.
    pub day: u32,
    pub count: u64,
    pub first_ts: i64,
    pub last_ts: i64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct Stats {
    pub count: u64,
    pub bytes: u64,
    /// The part of `bytes` in kept screenshots, which the limits do not count.
    pub kept_bytes: u64,
    pub days: u64,
    pub first_ts: Option<i64>,
    pub last_ts: Option<i64>,
    /// Total time recording was active.
    pub recording_ms: i64,
}

fn local(ts: i64) -> DateTime<Local> {
    Local
        .timestamp_millis_opt(ts)
        .earliest()
        .unwrap_or_else(Local::now)
}

/// Local calendar day of a timestamp as YYYYMMDD.
pub fn day_of(ts: i64) -> u32 {
    let d = local(ts);
    d.year() as u32 * 10_000 + d.month() * 100 + d.day()
}

/// Relative image path for a capture time: `images/YYYY/MM/DD/HHMMSS-mmm.webp`.
pub fn image_rel_path(ts: i64) -> String {
    let d = local(ts);
    format!(
        "{IMAGE_DIR}/{:04}/{:02}/{:02}/{:02}{:02}{:02}-{:03}.{IMAGE_EXT}",
        d.year(),
        d.month(),
        d.day(),
        d.hour(),
        d.minute(),
        d.second(),
        d.timestamp_subsec_millis().min(999)
    )
}

/// Variant of an image path for the rare case that the name is taken (clock set back,
/// repeated hour at the end of daylight saving time).
pub fn alt_rel_path(image_rel: &str, n: u32) -> String {
    match image_rel.rsplit_once('.') {
        Some((stem, ext)) => format!("{stem}-{n}.{ext}"),
        None => format!("{image_rel}-{n}"),
    }
}

/// Write a file so that it appears under its final name only when complete.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

pub struct Archive {
    conn: Connection,
    root: PathBuf,
}

impl Archive {
    /// Open the archive in `root`, creating the directory and schema when missing.
    pub fn open(root: &Path) -> Result<Self> {
        std::fs::create_dir_all(root.join(IMAGE_DIR))?;
        let conn = Connection::open(root.join(DB_FILE))?;
        // WAL lets the viewer read while the recorder writes; NORMAL avoids an fsync per insert.
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS screenshots (
                id INTEGER PRIMARY KEY,
                ts INTEGER NOT NULL,
                day INTEGER NOT NULL,
                trigger TEXT NOT NULL,
                app TEXT NOT NULL,
                app_name TEXT NOT NULL,
                title TEXT NOT NULL,
                path TEXT NOT NULL UNIQUE,
                width INTEGER NOT NULL,
                height INTEGER NOT NULL,
                bytes INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS screenshots_day_ts ON screenshots(day, ts);
            CREATE INDEX IF NOT EXISTS screenshots_ts ON screenshots(ts);
            CREATE TABLE IF NOT EXISTS thumbs (
                id INTEGER PRIMARY KEY REFERENCES screenshots(id) ON DELETE CASCADE,
                data BLOB NOT NULL
            );
            CREATE TABLE IF NOT EXISTS sessions (
                id INTEGER PRIMARY KEY,
                start_ts INTEGER NOT NULL,
                end_ts INTEGER NOT NULL
            );",
        )?;
        add_columns(&conn)?;
        Ok(Self {
            conn,
            root: root.to_path_buf(),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn abs(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    /// Insert an entry and its thumbnail in one transaction.
    pub fn insert(&self, s: &NewShot) -> Result<i64> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO screenshots (ts, day, trigger, app, app_name, title, path, width, height, bytes, source, window)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                s.ts,
                day_of(s.ts),
                s.trigger,
                s.app,
                s.app_name,
                s.title,
                s.path,
                s.width,
                s.height,
                s.bytes as i64,
                s.source.as_str(),
                s.window
            ],
        )?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO thumbs (id, data) VALUES (?1, ?2)",
            params![id, s.thumb],
        )?;
        tx.commit()?;
        Ok(id)
    }

    /// Encoded thumbnail of an entry.
    pub fn thumb(&self, id: i64) -> Result<Option<Vec<u8>>> {
        Ok(self
            .conn
            .query_row("SELECT data FROM thumbs WHERE id = ?1", params![id], |r| {
                r.get(0)
            })
            .optional()?)
    }

    /// Remove leftover temporary files of one day directory (after a crash mid-write).
    pub fn sweep_tmp(&self, ts: i64) {
        let rel = image_rel_path(ts);
        let Some(dir) = self.abs(&rel).parent().map(Path::to_path_buf) else {
            return;
        };
        if let Ok(entries) = std::fs::read_dir(dir) {
            for e in entries.flatten() {
                if e.path().extension().is_some_and(|x| x == "tmp") {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
    }

    /// Start a recording session; returns its id.
    pub fn session_start(&self, ts: i64) -> Result<i64> {
        self.conn.execute(
            "INSERT INTO sessions (start_ts, end_ts) VALUES (?1, ?1)",
            params![ts],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Extend a session to `ts`.
    pub fn session_touch(&self, id: i64, ts: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE sessions SET end_ts = MAX(end_ts, ?2) WHERE id = ?1",
            params![id, ts],
        )?;
        Ok(())
    }

    /// Days that have screenshots, newest first.
    pub fn days(&self) -> Result<Vec<DaySummary>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT day, COUNT(*), MIN(ts), MAX(ts), SUM(bytes)
             FROM screenshots GROUP BY day ORDER BY day DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(DaySummary {
                day: r.get(0)?,
                count: r.get::<_, i64>(1)? as u64,
                first_ts: r.get(2)?,
                last_ts: r.get(3)?,
                bytes: r.get::<_, i64>(4)? as u64,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// All screenshots of one local day in time order.
    pub fn shots_for_day(&self, day: u32) -> Result<Vec<Shot>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, ts, trigger, app, app_name, title, path, width, height, bytes, source, window, kept
             FROM screenshots WHERE day = ?1 ORDER BY ts, id",
        )?;
        let rows = stmt.query_map(params![day], row_to_shot)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn get(&self, id: i64) -> Result<Option<Shot>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, ts, trigger, app, app_name, title, path, width, height, bytes, source, window, kept
                 FROM screenshots WHERE id = ?1",
                params![id],
                row_to_shot,
            )
            .optional()?)
    }

    pub fn stats(&self) -> Result<Stats> {
        let mut stats = self.conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(bytes), 0), COUNT(DISTINCT day), MIN(ts), MAX(ts),
                    COALESCE(SUM(bytes) FILTER (WHERE kept <> 0), 0)
             FROM screenshots",
            [],
            |r| {
                Ok(Stats {
                    count: r.get::<_, i64>(0)? as u64,
                    bytes: r.get::<_, i64>(1)? as u64,
                    days: r.get::<_, i64>(2)? as u64,
                    first_ts: r.get(3)?,
                    last_ts: r.get(4)?,
                    kept_bytes: r.get::<_, i64>(5)? as u64,
                    recording_ms: 0,
                })
            },
        )?;
        stats.recording_ms = self.conn.query_row(
            "SELECT COALESCE(SUM(end_ts - start_ts), 0) FROM sessions",
            [],
            |r| r.get(0),
        )?;
        Ok(stats)
    }

    /// Delete one entry: the row, then its files. Returns false when the id is unknown.
    pub fn delete(&self, id: i64) -> Result<bool> {
        let path: Option<String> = self
            .conn
            .query_row(
                "DELETE FROM screenshots WHERE id = ?1 RETURNING path",
                params![id],
                |r| r.get(0),
            )
            .optional()?;
        match path {
            Some(path) => {
                self.remove_files(&path);
                Ok(true)
            }
            None => Ok(false),
        }
    }

    /// Keep these out of the age and size limits, or no longer. Returns how many exist.
    pub fn set_kept(&self, ids: &[i64], kept: bool) -> Result<u64> {
        let tx = self.conn.unchecked_transaction()?;
        let mut n = 0;
        for id in ids {
            n += tx.execute(
                "UPDATE screenshots SET kept = ?2 WHERE id = ?1",
                params![id, kept],
            )? as u64;
        }
        tx.commit()?;
        Ok(n)
    }

    /// Remove the entry when its image file no longer exists. Returns true when removed.
    pub fn remove_if_missing(&self, id: i64) -> Result<bool> {
        match self.get(id)? {
            Some(shot) if !self.abs(&shot.path).is_file() => self.delete(id),
            _ => Ok(false),
        }
    }

    /// Apply the age and size limits, oldest entries first. Kept entries stay and do not count
    /// towards the size. Returns how many were removed.
    pub fn apply_retention(&self, now: i64, retention_days: u32, max_bytes: u64) -> Result<u64> {
        let mut removed = 0u64;
        if retention_days > 0 {
            let cutoff = now - retention_days as i64 * 86_400_000;
            removed += self.delete_where("kept = 0 AND ts < ?1", cutoff, u64::MAX)?;
        }
        if max_bytes > 0 {
            let total: i64 = self.conn.query_row(
                "SELECT COALESCE(SUM(bytes), 0) FROM screenshots WHERE kept = 0",
                [],
                |r| r.get(0),
            )?;
            if total as u64 > max_bytes {
                removed +=
                    self.delete_where("kept = 0 AND ?1 = ?1", 0, total as u64 - max_bytes)?;
            }
        }
        Ok(removed)
    }

    /// Delete oldest-first rows matching `cond` until `need_bytes` have been freed
    /// (`u64::MAX` deletes every match).
    fn delete_where(&self, cond: &str, arg: i64, need_bytes: u64) -> Result<u64> {
        let mut removed = 0u64;
        let mut freed = 0u64;
        loop {
            let batch: Vec<(i64, String, i64)> = {
                let mut stmt = self.conn.prepare(&format!(
                    "SELECT id, path, bytes FROM screenshots WHERE {cond} ORDER BY ts, id LIMIT 200"
                ))?;
                stmt.query_map(params![arg], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                    .collect::<rusqlite::Result<_>>()?
            };
            if batch.is_empty() {
                break;
            }
            let mut chosen = Vec::new();
            let mut planned = freed;
            for row in batch {
                if planned >= need_bytes {
                    break;
                }
                planned = planned.saturating_add(row.2 as u64);
                chosen.push(row);
            }
            if chosen.is_empty() {
                break;
            }
            let tx = self.conn.unchecked_transaction()?;
            // One kept since the selection stays, with its file.
            let mut gone = Vec::with_capacity(chosen.len());
            for (id, path, bytes) in chosen {
                let n = tx.execute(
                    "DELETE FROM screenshots WHERE id = ?1 AND kept = 0",
                    params![id],
                )?;
                if n > 0 {
                    freed = freed.saturating_add(bytes as u64);
                    gone.push(path);
                }
            }
            tx.commit()?;
            for path in &gone {
                self.remove_files(path);
            }
            removed += gone.len() as u64;
            if freed >= need_bytes {
                break;
            }
        }
        Ok(removed)
    }

    /// Remove an image and day directories that became empty.
    fn remove_files(&self, rel: &str) {
        let image = self.abs(rel);
        let _ = std::fs::remove_file(&image);
        // remove_dir only succeeds on empty directories; stop at the image root.
        let stop = self.root.join(IMAGE_DIR);
        let mut dir = image.parent();
        while let Some(d) = dir {
            if d == stop || !d.starts_with(&stop) || std::fs::remove_dir(d).is_err() {
                break;
            }
            dir = d.parent();
        }
    }
}

fn row_to_shot(r: &rusqlite::Row) -> rusqlite::Result<Shot> {
    Ok(Shot {
        id: r.get(0)?,
        ts: r.get(1)?,
        trigger: r.get(2)?,
        app: r.get(3)?,
        app_name: r.get(4)?,
        title: r.get(5)?,
        path: r.get(6)?,
        width: r.get(7)?,
        height: r.get(8)?,
        bytes: r.get::<_, i64>(9)? as u64,
        source: r.get(10)?,
        window: r.get(11)?,
        kept: r.get(12)?,
    })
}

/// Columns added after the first version. Recorder and viewer may both get here first.
fn add_columns(conn: &Connection) -> Result<()> {
    let missing = || -> Result<bool> {
        let n: i64 = conn.query_row(
            "SELECT COUNT(*) FROM pragma_table_info('screenshots') WHERE name = 'kept'",
            [],
            |r| r.get(0),
        )?;
        Ok(n == 0)
    };
    if missing()? {
        conn.execute_batch("BEGIN IMMEDIATE")?;
        let added = missing().and_then(|still| {
            if still {
                conn.execute_batch(
                    "ALTER TABLE screenshots ADD COLUMN source TEXT NOT NULL DEFAULT 'monitor';
                     ALTER TABLE screenshots ADD COLUMN window INTEGER NOT NULL DEFAULT 0;
                     ALTER TABLE screenshots ADD COLUMN kept INTEGER NOT NULL DEFAULT 0;",
                )?;
            }
            Ok(())
        });
        conn.execute_batch(if added.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
        added?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400_000;
    // 2026-06-15 12:00:00 UTC; mid-day keeps the local date stable in any time zone tested.
    const T0: i64 = 1_781_524_800_000;

    fn add(a: &Archive, ts: i64, app: &str, bytes: u64) -> i64 {
        let path = image_rel_path(ts);
        write_atomic(&a.abs(&path), &[1u8; 10]).unwrap();
        a.insert(&NewShot {
            ts,
            trigger: "click",
            app,
            app_name: "App",
            title: "Title",
            path: &path,
            width: 2560,
            height: 1600,
            bytes,
            thumb: &[7, 7, 7],
            source: Source::Window,
            window: 42,
        })
        .unwrap()
    }

    fn open() -> (tempfile::TempDir, Archive) {
        let dir = tempfile::tempdir().unwrap();
        let a = Archive::open(dir.path()).unwrap();
        (dir, a)
    }

    #[test]
    fn paths_follow_the_documented_layout() {
        let p = image_rel_path(T0);
        assert!(p.starts_with("images/2026/06/15/"), "{p}");
        assert!(p.ends_with("-000.webp"), "{p}");
        assert_eq!(alt_rel_path("images/a/b.webp", 2), "images/a/b-2.webp");
        assert_eq!(day_of(T0), 20260615);
    }

    #[test]
    fn insert_then_browse_by_day_in_time_order() {
        let (_d, a) = open();
        add(&a, T0 + 2000, "b.exe", 100);
        add(&a, T0 + 1000, "a.exe", 100);
        add(&a, T0 + DAY, "a.exe", 50);
        let days = a.days().unwrap();
        assert_eq!(days.len(), 2);
        assert_eq!(days[0].day, day_of(T0 + DAY));
        assert_eq!(days[1].count, 2);
        assert_eq!(days[1].bytes, 200);
        let shots = a.shots_for_day(day_of(T0)).unwrap();
        assert_eq!(
            shots.iter().map(|s| s.ts).collect::<Vec<_>>(),
            vec![T0 + 1000, T0 + 2000]
        );
        assert_eq!(shots[0].app, "a.exe");
        assert_eq!(shots[0].width, 2560);
    }

    #[test]
    fn an_interrupted_write_leaves_no_entry() {
        let (_d, a) = open();
        // Simulate a crash after the temporary file was written but before rename and insert.
        let path = image_rel_path(T0);
        let abs = a.abs(&path);
        std::fs::create_dir_all(abs.parent().unwrap()).unwrap();
        std::fs::write(abs.with_extension("webp.tmp"), b"partial").unwrap();
        assert!(a.shots_for_day(day_of(T0)).unwrap().is_empty());
        assert_eq!(a.stats().unwrap().count, 0);
        assert!(!abs.exists());
        a.sweep_tmp(T0);
        assert_eq!(std::fs::read_dir(abs.parent().unwrap()).unwrap().count(), 0);
    }

    #[test]
    fn write_atomic_leaves_only_the_final_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x/y/z.webp");
        write_atomic(&p, b"data").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"data");
        assert_eq!(std::fs::read_dir(p.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn delete_removes_row_files_and_empty_directories() {
        let (_d, a) = open();
        let id = add(&a, T0, "a.exe", 10);
        assert_eq!(a.thumb(id).unwrap(), Some(vec![7, 7, 7]));
        let path = a.get(id).unwrap().unwrap().path;
        assert!(a.delete(id).unwrap());
        assert!(!a.delete(id).unwrap());
        assert!(a.get(id).unwrap().is_none());
        assert!(!a.abs(&path).exists());
        assert_eq!(a.thumb(id).unwrap(), None);
        assert!(!a.abs("images/2026").exists());
        assert!(a.abs("images").exists());
    }

    #[test]
    fn a_missing_image_is_reported_and_its_entry_removed() {
        let (_d, a) = open();
        let kept = add(&a, T0, "a.exe", 10);
        let lost = add(&a, T0 + 1000, "a.exe", 10);
        std::fs::remove_file(a.abs(&a.get(lost).unwrap().unwrap().path)).unwrap();
        assert!(!a.remove_if_missing(kept).unwrap());
        assert!(a.remove_if_missing(lost).unwrap());
        assert_eq!(a.shots_for_day(day_of(T0)).unwrap().len(), 1);
    }

    #[test]
    fn kept_entries_survive_both_limits_and_do_not_count_towards_the_size() {
        let (_dir, a) = open();
        let old = add(&a, T0 - 9 * DAY, "a.exe", 500);
        let big = add(&a, T0 - 2 * DAY, "a.exe", 900);
        let free = add(&a, T0 - DAY, "a.exe", 100);
        assert_eq!(a.set_kept(&[old, big, 999], true).unwrap(), 2);
        assert_eq!(a.apply_retention(T0, 7, 150).unwrap(), 0);
        assert!(a.get(old).unwrap().unwrap().kept);
        assert_eq!(a.apply_retention(T0, 7, 50).unwrap(), 1);
        assert!(a.get(free).unwrap().is_none());
        a.set_kept(&[old], false).unwrap();
        assert_eq!(a.apply_retention(T0, 7, 0).unwrap(), 1);
        assert!(a.get(big).unwrap().is_some());
    }

    #[test]
    fn an_archive_of_the_first_version_gets_the_new_columns() {
        let dir = tempfile::tempdir().unwrap();
        let conn = Connection::open(dir.path().join(DB_FILE)).unwrap();
        conn.execute_batch(
            "CREATE TABLE screenshots (id INTEGER PRIMARY KEY, ts INTEGER NOT NULL,
                day INTEGER NOT NULL, trigger TEXT NOT NULL, app TEXT NOT NULL,
                app_name TEXT NOT NULL, title TEXT NOT NULL, path TEXT NOT NULL UNIQUE,
                width INTEGER NOT NULL, height INTEGER NOT NULL, bytes INTEGER NOT NULL);
             INSERT INTO screenshots VALUES (1, 5, 20260615, 'click', 'a.exe', 'A', 'T', 'p', 1, 1, 1);",
        )
        .unwrap();
        drop(conn);
        // Both programs open it; the second finds the columns there.
        for _ in 0..2 {
            let a = Archive::open(dir.path()).unwrap();
            let shot = a.get(1).unwrap().unwrap();
            assert_eq!(
                (shot.source.as_str(), shot.window, shot.kept),
                ("monitor", 0, false)
            );
        }
    }

    #[test]
    fn retention_by_age_removes_old_entries_only() {
        let (_d, a) = open();
        let old = add(&a, T0 - 10 * DAY, "a.exe", 10);
        let new = add(&a, T0 - DAY, "a.exe", 10);
        assert_eq!(a.apply_retention(T0, 7, 0).unwrap(), 1);
        assert!(a.get(old).unwrap().is_none());
        assert!(a.get(new).unwrap().is_some());
        assert_eq!(a.apply_retention(T0, 0, 0).unwrap(), 0);
    }

    #[test]
    fn retention_by_size_removes_the_oldest_until_under_the_limit() {
        let (_d, a) = open();
        let ids: Vec<i64> = (0..5)
            .map(|i| add(&a, T0 + i * 1000, "a.exe", 100))
            .collect();
        // 500 bytes stored, limit 250: three must go, the two newest stay.
        assert_eq!(a.apply_retention(T0 + DAY, 0, 250).unwrap(), 3);
        assert!(a.get(ids[2]).unwrap().is_none());
        assert!(a.get(ids[3]).unwrap().is_some());
        assert_eq!(a.stats().unwrap().bytes, 200);
        assert_eq!(a.apply_retention(T0 + DAY, 0, 250).unwrap(), 0);
    }

    #[test]
    fn retention_handles_more_rows_than_one_batch() {
        let (_d, a) = open();
        for i in 0..450 {
            add(&a, T0 - 30 * DAY + i, "a.exe", 1);
        }
        assert_eq!(a.apply_retention(T0, 7, 0).unwrap(), 450);
        assert_eq!(a.stats().unwrap().count, 0);
    }

    #[test]
    fn stats_report_counts_bytes_days_and_recording_time() {
        let (_d, a) = open();
        assert_eq!(a.stats().unwrap(), Stats::default());
        add(&a, T0, "a.exe", 100);
        add(&a, T0 + DAY, "b.exe", 300);
        let s1 = a.session_start(T0).unwrap();
        a.session_touch(s1, T0 + 60_000).unwrap();
        a.session_touch(s1, T0 + 30_000).unwrap();
        let s2 = a.session_start(T0 + DAY).unwrap();
        a.session_touch(s2, T0 + DAY + 1000).unwrap();
        let st = a.stats().unwrap();
        assert_eq!((st.count, st.bytes, st.days), (2, 400, 2));
        assert_eq!(st.first_ts, Some(T0));
        assert_eq!(st.last_ts, Some(T0 + DAY));
        assert_eq!(st.recording_ms, 61_000);
        assert_eq!(st.kept_bytes, 0);
        let first = a.shots_for_day(day_of(T0)).unwrap()[0].id;
        a.set_kept(&[first], true).unwrap();
        let st = a.stats().unwrap();
        assert_eq!((st.bytes, st.kept_bytes), (400, 100));
    }

    #[test]
    fn a_second_connection_reads_while_the_first_writes() {
        let (d, a) = open();
        let reader = Archive::open(d.path()).unwrap();
        add(&a, T0, "a.exe", 10);
        assert_eq!(reader.stats().unwrap().count, 1);
    }
}
