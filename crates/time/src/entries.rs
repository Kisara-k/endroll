//! Time entries and timers. A timer is an entry without an end.

use rusqlite::{Connection, OptionalExtension, params};

use crate::changes::{Changes, Kind};
use crate::db::TimeDb;
use crate::error::{Error, Result, invalid};
use crate::model::{Entry, EntryFilter, EntryPatch, NewEntry, NewTimer, OwnerFilter};
use crate::{MAX_NAME_CHARS, USER, projects, tags};

const COLUMNS: &str =
    "id, start_ts, end_ts, project_id, description, owner, created_by, created_ts, updated_ts,
     session_id, todo_id";

fn row_to_entry(r: &rusqlite::Row) -> rusqlite::Result<Entry> {
    Ok(Entry {
        id: r.get(0)?,
        start_ts: r.get(1)?,
        end_ts: r.get(2)?,
        project_id: r.get(3)?,
        description: r.get(4)?,
        owner: r.get(5)?,
        created_by: r.get(6)?,
        created_ts: r.get(7)?,
        updated_ts: r.get(8)?,
        session_id: r.get(9)?,
        todo_id: r.get(10)?,
        tags: Vec::new(),
    })
}

/// Load the tags of each entry.
fn fill_tags(conn: &Connection, entries: &mut [Entry]) -> Result<()> {
    for e in entries {
        e.tags = tags::of_entry(conn, e.id)?;
    }
    Ok(())
}

/// An owner or creator name: trimmed, not empty, at most [`MAX_NAME_CHARS`] characters.
pub(crate) fn clean_name(name: &str, what: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return invalid(format!("the {what} of an entry must not be empty"));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return invalid(format!(
            "the {what} of an entry can have at most {MAX_NAME_CHARS} characters"
        ));
    }
    Ok(name.to_string())
}

pub(crate) fn get(conn: &Connection, id: i64) -> Result<Option<Entry>> {
    let entry = conn
        .prepare_cached(&format!("SELECT {COLUMNS} FROM entries WHERE id = ?1"))?
        .query_row(params![id], row_to_entry)
        .optional()?;
    Ok(match entry {
        Some(mut e) => {
            e.tags = tags::of_entry(conn, id)?;
            Some(e)
        }
        None => None,
    })
}

/// Insert an entry with its (clean) tags; also says how many tags were new.
pub(crate) fn insert_counting(
    conn: &Connection,
    changes: &mut Changes,
    e: &Entry,
) -> Result<(Entry, u64)> {
    conn.prepare_cached(
        "INSERT INTO entries
            (start_ts, end_ts, project_id, description, owner, created_by, created_ts, updated_ts,
             session_id, todo_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
    )?
    .execute(params![
        e.start_ts,
        e.end_ts,
        e.project_id,
        e.description,
        e.owner,
        e.created_by,
        e.created_ts,
        e.updated_ts,
        e.session_id,
        e.todo_id
    ])?;
    let id = conn.last_insert_rowid();
    let created = tags::set_for_entry(conn, changes, id, &e.tags)?;
    changes.created(Kind::Entry, id);
    Ok((get(conn, id)?.ok_or(Error::NotFound)?, created))
}

pub(crate) fn insert(conn: &Connection, changes: &mut Changes, e: &Entry) -> Result<Entry> {
    Ok(insert_counting(conn, changes, e)?.0)
}

/// End the owner's running entry at `now`, or at its start when that lies after `now`.
pub(crate) fn stop_running(
    conn: &Connection,
    changes: &mut Changes,
    owner: &str,
    now: i64,
) -> Result<Option<Entry>> {
    let Some(id) = running_id(conn, owner)? else {
        return Ok(None);
    };
    changes.touch(conn, Kind::Entry, id)?;
    conn.prepare_cached(
        "UPDATE entries SET end_ts = MAX(?2, start_ts), updated_ts = ?2 WHERE id = ?1",
    )?
    .execute(params![id, now])?;
    get(conn, id)
}

/// End the running entry of this focus session, if it has one, at `at` (or at its start).
pub(crate) fn stop_of_session(
    conn: &Connection,
    changes: &mut Changes,
    session: i64,
    at: i64,
) -> Result<()> {
    if let Some(id) = running_of_session(conn, session)? {
        changes.touch(conn, Kind::Entry, id)?;
        conn.prepare_cached(
            "UPDATE entries SET end_ts = MAX(?2, start_ts), updated_ts = ?2 WHERE id = ?1",
        )?
        .execute(params![id, at])?;
    }
    Ok(())
}

pub(crate) fn running_of_session(conn: &Connection, session: i64) -> Result<Option<i64>> {
    Ok(conn
        .prepare_cached("SELECT id FROM entries WHERE session_id = ?1 AND end_ts IS NULL")?
        .query_row(params![session], |r| r.get(0))
        .optional()?)
}

pub(crate) fn running_id(conn: &Connection, owner: &str) -> Result<Option<i64>> {
    Ok(conn
        .prepare_cached("SELECT id FROM entries WHERE owner = ?1 AND end_ts IS NULL")?
        .query_row(params![owner], |r| r.get(0))
        .optional()?)
}

impl TimeDb {
    /// Start a timer: a running entry from `t.start_ts` (default `now`). The same owner's
    /// running entry, if any, is stopped first, at `now` or at its own start when that is later.
    pub fn timer_start(&self, t: &NewTimer, now: i64) -> Result<Entry> {
        let owner = clean_name(&t.owner, "owner")?;
        let created_by = clean_name(&t.created_by, "creator")?;
        let tag_names = tags::clean_tags(&t.tags)?;
        self.journaled(|c, changes| {
            projects::must_exist(c, t.project_id)?;
            stop_running(c, changes, &owner, now)?;
            insert(
                c,
                changes,
                &Entry {
                    id: 0,
                    start_ts: t.start_ts.unwrap_or(now),
                    end_ts: None,
                    project_id: t.project_id,
                    description: t.description.trim().to_string(),
                    owner,
                    created_by,
                    created_ts: now,
                    updated_ts: now,
                    todo_id: t.todo_id,
                    tags: tag_names,
                    ..Entry::default()
                },
            )
        })
    }

    /// Start a timer like an earlier entry: the same owner, project, description and tags, from
    /// `now`. The owner's running entry, if any, is stopped first, as [`TimeDb::timer_start`]
    /// does. `created_by` is who asks. [`Error::NotFound`] for an unknown id; a running entry
    /// cannot be continued.
    pub fn entry_continue(&self, id: i64, created_by: &str, now: i64) -> Result<Entry> {
        let created_by = clean_name(created_by, "creator")?;
        self.journaled(|c, changes| {
            let e = get(c, id)?.ok_or(Error::NotFound)?;
            if e.end_ts.is_none() {
                return invalid("that entry is still running; there is nothing to continue");
            }
            stop_running(c, changes, &e.owner, now)?;
            insert(
                c,
                changes,
                &Entry {
                    id: 0,
                    start_ts: now,
                    end_ts: None,
                    created_by,
                    created_ts: now,
                    updated_ts: now,
                    // Today's work is not part of that session.
                    session_id: None,
                    ..e
                },
            )
        })
    }

    /// End the owner's running entry at `from` and start a like one (same project, description
    /// and tags) at `to`: the time between is cut out, for time away. Returns the ended entry and
    /// the new running one. `None`, changing nothing, when the owner has no running entry or it
    /// started at or after `from`. Atomic. `created_by` is who creates the new entry.
    pub fn cut_running(
        &self,
        owner: &str,
        from: i64,
        to: i64,
        created_by: &str,
        now: i64,
    ) -> Result<Option<(Entry, Entry)>> {
        let owner = owner.trim();
        let created_by = clean_name(created_by, "creator")?;
        if to < from {
            return invalid("the time cut out cannot end before it starts");
        }
        self.journaled(|c, changes| {
            let Some(id) = running_id(c, owner)? else {
                return Ok(None);
            };
            let e = get(c, id)?.ok_or(Error::NotFound)?;
            if e.start_ts >= from {
                return Ok(None);
            }
            changes.title("Cut time away from the timer");
            changes.touch(c, Kind::Entry, id)?;
            c.prepare_cached("UPDATE entries SET end_ts = ?2, updated_ts = ?3 WHERE id = ?1")?
                .execute(params![id, from, now])?;
            let ended = get(c, id)?.ok_or(Error::NotFound)?;
            let next = insert(
                c,
                changes,
                &Entry {
                    id: 0,
                    start_ts: to,
                    end_ts: None,
                    created_by,
                    created_ts: now,
                    updated_ts: now,
                    ..e
                },
            )?;
            Ok(Some((ended, next)))
        })
    }

    /// Cut time away, `[from_ts, to_ts)`, out of an entry that has ended meanwhile, as that of a
    /// finished focus session: it ends at `from_ts`, and what it had after `to_ts` stays as an
    /// entry of its own. No timer is started. Returns the trimmed entry; `None`, changing
    /// nothing, when the absence does not begin inside the entry.
    pub fn cut_ended(
        &self,
        entry_id: i64,
        from_ts: i64,
        to_ts: i64,
        now: i64,
    ) -> Result<Option<Entry>> {
        if to_ts < from_ts {
            return invalid("the time cut out cannot end before it starts");
        }
        self.journaled(|c, changes| {
            let e = get(c, entry_id)?.ok_or(Error::NotFound)?;
            let Some(end) = e.end_ts else {
                return invalid("that entry is still running");
            };
            if e.start_ts >= from_ts || end <= from_ts {
                return Ok(None);
            }
            changes.title("Cut time away from the timer");
            changes.touch(c, Kind::Entry, entry_id)?;
            c.prepare_cached("UPDATE entries SET end_ts = ?2, updated_ts = ?3 WHERE id = ?1")?
                .execute(params![entry_id, from_ts, now])?;
            if end > to_ts {
                insert(
                    c,
                    changes,
                    &Entry {
                        id: 0,
                        start_ts: to_ts,
                        created_ts: now,
                        updated_ts: now,
                        ..e
                    },
                )?;
            }
            get(c, entry_id)
        })
    }

    /// The owner's finished entries, newest first (by start), one for each distinct project,
    /// description and set of tags: what the user would want to continue. At most `limit`.
    pub fn recent_distinct(&self, owner: &str, limit: usize) -> Result<Vec<Entry>> {
        let owner = owner.trim();
        let mut out: Vec<Entry> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM entries WHERE owner = ?1 AND end_ts IS NOT NULL
             ORDER BY start_ts DESC, id DESC"
        ))?;
        let mut rows = stmt.query(params![owner])?;
        while out.len() < limit {
            let Some(row) = rows.next()? else { break };
            let mut e = row_to_entry(row)?;
            e.tags = tags::of_entry(&self.conn, e.id)?;
            let key = (
                e.project_id,
                e.description.clone(),
                e.tags.iter().map(|t| tags::key(t)).collect::<Vec<_>>(),
            );
            if seen.insert(key) {
                out.push(e);
            }
        }
        Ok(out)
    }

    /// Stop the owner's running entry at `now`, or at its start when that is later. `None` when
    /// nothing was running.
    pub fn timer_stop(&self, owner: &str, now: i64) -> Result<Option<Entry>> {
        let owner = owner.trim();
        self.journaled(|c, changes| stop_running(c, changes, owner, now))
    }

    /// The running entries: at most one per owner, the user's first, then by owner.
    pub fn running(&self) -> Result<Vec<Entry>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM entries WHERE end_ts IS NULL ORDER BY owner <> ?1, owner"
        ))?;
        let rows = stmt.query_map(params![USER], row_to_entry)?;
        let mut entries: Vec<Entry> = rows.collect::<rusqlite::Result<_>>()?;
        fill_tags(&self.conn, &mut entries)?;
        Ok(entries)
    }

    /// Add a finished entry. It needs an end, not before its start; a running entry is created
    /// only by [`TimeDb::timer_start`].
    pub fn entry_add(&self, e: &NewEntry, now: i64) -> Result<Entry> {
        let owner = clean_name(&e.owner, "owner")?;
        let created_by = clean_name(&e.created_by, "creator")?;
        let Some(end_ts) = e.end_ts else {
            return invalid("an added entry needs an end; start a timer for a running entry");
        };
        if end_ts < e.start_ts {
            return invalid("an entry cannot end before it starts");
        }
        let tag_names = tags::clean_tags(&e.tags)?;
        self.journaled(|c, changes| {
            projects::must_exist(c, e.project_id)?;
            insert(
                c,
                changes,
                &Entry {
                    id: 0,
                    start_ts: e.start_ts,
                    end_ts: Some(end_ts),
                    project_id: e.project_id,
                    description: e.description.trim().to_string(),
                    owner,
                    created_by,
                    created_ts: now,
                    updated_ts: now,
                    tags: tag_names,
                    ..Entry::default()
                },
            )
        })
    }

    /// Change an entry. The end cannot be cleared; setting the end of a running entry stops it.
    /// [`Error::NotFound`] for an unknown id.
    pub fn entry_update(&self, id: i64, patch: &EntryPatch, now: i64) -> Result<Entry> {
        let new_tags = patch.tags.as_deref().map(tags::clean_tags).transpose()?;
        self.journaled(|c, changes| {
            let mut e = get(c, id)?.ok_or(Error::NotFound)?;
            changes.touch(c, Kind::Entry, id)?;
            if let Some(start_ts) = patch.start_ts {
                e.start_ts = start_ts;
            }
            if let Some(end_ts) = patch.end_ts {
                e.end_ts = Some(end_ts);
            }
            if let Some(description) = &patch.description {
                e.description = description.trim().to_string();
            }
            if let Some(project_id) = patch.project_id {
                projects::must_exist(c, project_id)?;
                e.project_id = project_id;
            }
            if e.end_ts.is_some_and(|end| end < e.start_ts) {
                return invalid("an entry cannot end before it starts");
            }
            e.updated_ts = now;
            c.prepare_cached(
                "UPDATE entries
                 SET start_ts = ?2, end_ts = ?3, project_id = ?4, description = ?5, updated_ts = ?6
                 WHERE id = ?1",
            )?
            .execute(params![
                id,
                e.start_ts,
                e.end_ts,
                e.project_id,
                e.description,
                e.updated_ts
            ])?;
            if let Some(names) = &new_tags {
                tags::set_for_entry(c, changes, id, names)?;
                e.tags = tags::of_entry(c, id)?;
            }
            Ok(e)
        })
    }

    /// Delete an entry. Returns false when the id is unknown.
    pub fn entry_delete(&self, id: i64) -> Result<bool> {
        self.journaled(|c, changes| {
            changes.touch(c, Kind::Entry, id)?;
            let removed = c
                .prepare_cached("DELETE FROM entries WHERE id = ?1")?
                .execute(params![id])?;
            Ok(removed > 0)
        })
    }

    /// One entry by id.
    pub fn entry(&self, id: i64) -> Result<Option<Entry>> {
        get(&self.conn, id)
    }

    /// Entries that overlap `[from, to)`, by start; not clipped. A running entry is included
    /// when it started before `to`; an entry without length when it lies inside the range.
    pub fn entries_between(&self, from: i64, to: i64, owner: &OwnerFilter) -> Result<Vec<Entry>> {
        self.entries_filtered(from, to, &EntryFilter::owner(owner.clone()))
    }

    /// [`TimeDb::entries_between`] narrowed by owner and, when given, by tag.
    pub fn entries_filtered(&self, from: i64, to: i64, filter: &EntryFilter) -> Result<Vec<Entry>> {
        if from >= to {
            return Ok(Vec::new());
        }
        let tag_key = filter.tag.as_deref().map(|t| tags::key(t.trim()));
        // ?3 chooses the comparison with ?4: 0 none, 1 equal, 2 different.
        let (mode, name) = match &filter.owner {
            OwnerFilter::All => (0, ""),
            OwnerFilter::User => (1, USER),
            OwnerFilter::Owner(name) => (1, name.trim()),
            OwnerFilter::Agents => (2, USER),
        };
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM entries
             WHERE start_ts < ?2 AND (end_ts IS NULL OR end_ts > ?1 OR start_ts >= ?1)
               AND (?3 = 0 OR (?3 = 1 AND owner = ?4) OR (?3 = 2 AND owner <> ?4))
               AND (?5 IS NULL OR EXISTS (
                    SELECT 1 FROM entry_tags et JOIN tags t ON t.id = et.tag_id
                    WHERE et.entry_id = entries.id AND t.name_key = ?5))
             ORDER BY start_ts, id"
        ))?;
        let rows = stmt.query_map(params![from, to, mode, name, tag_key], row_to_entry)?;
        let mut entries: Vec<Entry> = rows.collect::<rusqlite::Result<_>>()?;
        fill_tags(&self.conn, &mut entries)?;
        Ok(entries)
    }
}

#[cfg(test)]
pub(crate) mod testutil {
    use super::*;

    /// A finished entry `[start, end)`.
    pub fn entry(db: &TimeDb, start: i64, end: i64, owner: &str, project: Option<i64>) -> Entry {
        db.entry_add(
            &NewEntry {
                start_ts: start,
                end_ts: Some(end),
                project_id: project,
                description: String::new(),
                owner: owner.into(),
                created_by: owner.into(),
                tags: Vec::new(),
            },
            end,
        )
        .unwrap()
    }

    pub fn timer(owner: &str) -> NewTimer {
        NewTimer {
            start_ts: None,
            project_id: None,
            description: String::new(),
            owner: owner.into(),
            created_by: owner.into(),
            tags: Vec::new(),
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::{entry, timer};
    use super::*;
    use crate::db::testutil::*;

    fn new_entry(start: i64, end: Option<i64>) -> NewEntry {
        NewEntry {
            start_ts: start,
            end_ts: end,
            project_id: None,
            description: String::new(),
            owner: USER.into(),
            created_by: USER.into(),
            tags: Vec::new(),
        }
    }

    #[test]
    fn starting_a_timer_stops_the_same_owners_running_entry() {
        let (_d, db) = open();
        let p = db.project_create("Endroll", None, T0).unwrap();
        let first = db
            .timer_start(
                &NewTimer {
                    project_id: Some(p.id),
                    description: "  first  ".into(),
                    created_by: "claude".into(),
                    ..timer(USER)
                },
                T0,
            )
            .unwrap();
        assert_eq!(
            first,
            Entry {
                id: first.id,
                start_ts: T0,
                end_ts: None,
                project_id: Some(p.id),
                description: "first".into(),
                owner: USER.into(),
                created_by: "claude".into(),
                created_ts: T0,
                updated_ts: T0,
                tags: Vec::new(),
                ..Default::default()
            }
        );
        let second = db.timer_start(&timer(USER), T0 + HOUR).unwrap();
        assert_eq!(second.start_ts, T0 + HOUR);
        let stopped = db.entry(first.id).unwrap().unwrap();
        assert_eq!(stopped.end_ts, Some(T0 + HOUR));
        assert_eq!(stopped.updated_ts, T0 + HOUR);
        assert_eq!(db.running().unwrap(), vec![second]);
    }

    #[test]
    fn there_is_one_running_entry_per_owner() {
        let (_d, db) = open();
        db.timer_start(&timer("codex"), T0).unwrap();
        db.timer_start(&timer(USER), T0 + 1).unwrap();
        db.timer_start(&timer("claude"), T0 + 2).unwrap();
        // Starting again replaces only that owner's timer; the name is trimmed first.
        let again = db.timer_start(&timer("  codex "), T0 + 3).unwrap();
        assert_eq!(again.owner, "codex");
        let running = db.running().unwrap();
        assert_eq!(
            running.iter().map(|e| e.owner.as_str()).collect::<Vec<_>>(),
            vec![USER, "claude", "codex"]
        );
        assert_eq!(running[2].id, again.id);

        let stopped = db.timer_stop(" claude ", T0 + MIN).unwrap().unwrap();
        assert_eq!(stopped.end_ts, Some(T0 + MIN));
        assert_eq!(db.timer_stop("claude", T0 + MIN).unwrap(), None);
        assert_eq!(db.timer_stop("nobody", T0 + MIN).unwrap(), None);
        assert_eq!(db.running().unwrap().len(), 2);
    }

    #[test]
    fn a_timer_can_start_in_the_past_and_the_previous_one_ends_at_now() {
        let (_d, db) = open();
        let first = db.timer_start(&timer(USER), T0).unwrap();
        // "I started at 9:00", said at 10:00: the old entry still ends now.
        let second = db
            .timer_start(
                &NewTimer {
                    start_ts: Some(T0 + HOUR),
                    ..timer(USER)
                },
                T0 + 2 * HOUR,
            )
            .unwrap();
        assert_eq!(second.start_ts, T0 + HOUR);
        assert_eq!(second.created_ts, T0 + 2 * HOUR);
        assert_eq!(
            db.entry(first.id).unwrap().unwrap().end_ts,
            Some(T0 + 2 * HOUR)
        );
    }

    #[test]
    fn a_stopped_entry_never_ends_before_it_starts() {
        let (_d, db) = open();
        // A timer whose start lies after `now` (clock set back, or a start given ahead).
        let ahead = db
            .timer_start(
                &NewTimer {
                    start_ts: Some(T0 + HOUR),
                    ..timer(USER)
                },
                T0,
            )
            .unwrap();
        db.timer_start(&timer(USER), T0 + MIN).unwrap();
        let stopped = db.entry(ahead.id).unwrap().unwrap();
        assert_eq!(stopped.end_ts, Some(T0 + HOUR));

        let ahead = db
            .timer_start(
                &NewTimer {
                    start_ts: Some(T0 + 3 * HOUR),
                    ..timer("codex")
                },
                T0,
            )
            .unwrap();
        let stopped = db.timer_stop("codex", T0 + MIN).unwrap().unwrap();
        assert_eq!(stopped.id, ahead.id);
        assert_eq!(stopped.end_ts, Some(T0 + 3 * HOUR));
    }

    #[test]
    fn an_added_entry_needs_an_end_that_is_not_before_its_start() {
        let (_d, db) = open();
        match db.entry_add(&new_entry(T0, None), T0) {
            Err(Error::Invalid(msg)) => assert!(msg.contains("needs an end"), "{msg}"),
            other => panic!("expected Invalid, got {other:?}"),
        }
        match db.entry_add(&new_entry(T0, Some(T0 - 1)), T0) {
            Err(Error::Invalid(msg)) => assert!(msg.contains("before it starts"), "{msg}"),
            other => panic!("expected Invalid, got {other:?}"),
        }
        let zero = db.entry_add(&new_entry(T0, Some(T0)), T0 + 5).unwrap();
        assert_eq!((zero.start_ts, zero.end_ts), (T0, Some(T0)));
        assert_eq!((zero.created_ts, zero.updated_ts), (T0 + 5, T0 + 5));
        assert!(db.running().unwrap().is_empty());
    }

    #[test]
    fn owner_creator_and_project_are_checked() {
        let (_d, db) = open();
        let long = "x".repeat(65);
        for (owner, created_by) in [
            ("", USER),
            ("   ", USER),
            (USER, ""),
            (&long, USER),
            (USER, &long),
        ] {
            let e = NewEntry {
                owner: owner.into(),
                created_by: created_by.into(),
                ..new_entry(T0, Some(T0 + 1))
            };
            assert!(matches!(db.entry_add(&e, T0), Err(Error::Invalid(_))));
            let t = NewTimer {
                owner: owner.into(),
                created_by: created_by.into(),
                ..timer(USER)
            };
            assert!(matches!(db.timer_start(&t, T0), Err(Error::Invalid(_))));
        }
        let ok = NewEntry {
            owner: format!(" {} ", "y".repeat(64)),
            ..new_entry(T0, Some(T0 + 1))
        };
        assert_eq!(db.entry_add(&ok, T0).unwrap().owner, "y".repeat(64));

        let no_project = NewEntry {
            project_id: Some(99),
            ..new_entry(T0, Some(T0 + 1))
        };
        match db.entry_add(&no_project, T0) {
            Err(Error::Invalid(msg)) => assert!(msg.contains("does not exist"), "{msg}"),
            other => panic!("expected Invalid, got {other:?}"),
        }
        let t = NewTimer {
            project_id: Some(99),
            ..timer(USER)
        };
        assert!(matches!(db.timer_start(&t, T0), Err(Error::Invalid(_))));
        // A refused timer start leaves the running entry alone.
        let running = db.timer_start(&timer(USER), T0).unwrap();
        assert!(matches!(
            db.timer_start(&t, T0 + MIN),
            Err(Error::Invalid(_))
        ));
        assert_eq!(db.running().unwrap(), vec![running]);
    }

    #[test]
    fn a_patch_changes_times_description_and_project_but_cannot_clear_an_end() {
        let (_d, db) = open();
        let p = db.project_create("Endroll", None, T0).unwrap();
        let e = entry(&db, T0, T0 + HOUR, USER, None);

        let patched = db
            .entry_update(
                e.id,
                &EntryPatch {
                    start_ts: Some(T0 + 10 * MIN),
                    end_ts: Some(T0 + 50 * MIN),
                    description: Some(" review ".into()),
                    project_id: Some(Some(p.id)),
                    tags: None,
                },
                T0 + 2 * HOUR,
            )
            .unwrap();
        assert_eq!(
            patched,
            Entry {
                start_ts: T0 + 10 * MIN,
                end_ts: Some(T0 + 50 * MIN),
                description: "review".into(),
                project_id: Some(p.id),
                updated_ts: T0 + 2 * HOUR,
                ..e.clone()
            }
        );
        assert_eq!(db.entry(e.id).unwrap(), Some(patched.clone()));

        // An empty patch keeps the end: there is no way to say "running again".
        let same = db
            .entry_update(e.id, &EntryPatch::default(), T0 + 3 * HOUR)
            .unwrap();
        assert_eq!(same.end_ts, Some(T0 + 50 * MIN));
        assert_eq!(same.project_id, Some(p.id));

        let cleared = db
            .entry_update(
                e.id,
                &EntryPatch {
                    project_id: Some(None),
                    ..Default::default()
                },
                T0 + 3 * HOUR,
            )
            .unwrap();
        assert_eq!(cleared.project_id, None);
        assert_eq!(cleared.description, "review");

        for bad in [
            EntryPatch {
                end_ts: Some(T0),
                ..Default::default()
            },
            EntryPatch {
                start_ts: Some(T0 + HOUR),
                ..Default::default()
            },
            EntryPatch {
                project_id: Some(Some(99)),
                ..Default::default()
            },
        ] {
            assert!(matches!(
                db.entry_update(e.id, &bad, T0 + 4 * HOUR),
                Err(Error::Invalid(_))
            ));
        }
        assert_eq!(db.entry(e.id).unwrap(), Some(cleared));
        assert!(matches!(
            db.entry_update(e.id + 10, &EntryPatch::default(), T0),
            Err(Error::NotFound)
        ));
    }

    #[test]
    fn setting_the_end_of_a_running_entry_stops_it() {
        let (_d, db) = open();
        let t = db.timer_start(&timer(USER), T0).unwrap();
        // A running entry can be edited and stays running.
        let moved = db
            .entry_update(
                t.id,
                &EntryPatch {
                    start_ts: Some(T0 - HOUR),
                    ..Default::default()
                },
                T0 + MIN,
            )
            .unwrap();
        assert_eq!((moved.start_ts, moved.end_ts), (T0 - HOUR, None));
        assert_eq!(db.running().unwrap().len(), 1);
        assert!(matches!(
            db.entry_update(
                t.id,
                &EntryPatch {
                    end_ts: Some(T0 - 2 * HOUR),
                    ..Default::default()
                },
                T0 + MIN
            ),
            Err(Error::Invalid(_))
        ));
        let stopped = db
            .entry_update(
                t.id,
                &EntryPatch {
                    end_ts: Some(T0 + 30 * MIN),
                    ..Default::default()
                },
                T0 + HOUR,
            )
            .unwrap();
        assert_eq!(stopped.end_ts, Some(T0 + 30 * MIN));
        assert!(db.running().unwrap().is_empty());
        // The owner can start a new timer; nothing is left to stop.
        let next = db.timer_start(&timer(USER), T0 + HOUR).unwrap();
        assert_eq!(db.entry(t.id).unwrap().unwrap().end_ts, Some(T0 + 30 * MIN));
        assert_eq!(db.running().unwrap(), vec![next]);
    }

    #[test]
    fn entries_are_deleted_by_id() {
        let (_d, db) = open();
        let e = entry(&db, T0, T0 + HOUR, USER, None);
        assert!(db.entry_delete(e.id).unwrap());
        assert!(!db.entry_delete(e.id).unwrap());
        assert_eq!(db.entry(e.id).unwrap(), None);
    }

    #[test]
    fn entries_between_returns_overlapping_entries_of_the_asked_owners() {
        let (_d, db) = open();
        let before = entry(&db, T0 - 2 * HOUR, T0 - HOUR, USER, None);
        let ends_at_from = entry(&db, T0 - HOUR, T0, USER, None);
        let across = entry(&db, T0 - 30 * MIN, T0 + 30 * MIN, USER, None);
        let agent = entry(&db, T0 + 10 * MIN, T0 + 20 * MIN, "codex", None);
        let other = entry(&db, T0 + 15 * MIN, T0 + 25 * MIN, "claude", None);
        let instant = entry(&db, T0 + 40 * MIN, T0 + 40 * MIN, USER, None);
        let after = entry(&db, T0 + HOUR, T0 + 2 * HOUR, USER, None);
        let running = db
            .timer_start(
                &NewTimer {
                    start_ts: Some(T0 - 3 * HOUR),
                    ..timer("codex")
                },
                T0,
            )
            .unwrap();
        let ids = |f: &OwnerFilter| -> Vec<i64> {
            db.entries_between(T0, T0 + HOUR, f)
                .unwrap()
                .iter()
                .map(|e| e.id)
                .collect()
        };
        assert_eq!(
            ids(&OwnerFilter::All),
            vec![running.id, across.id, agent.id, other.id, instant.id]
        );
        assert_eq!(ids(&OwnerFilter::User), vec![across.id, instant.id]);
        assert_eq!(
            ids(&OwnerFilter::Agents),
            vec![running.id, agent.id, other.id]
        );
        assert_eq!(
            ids(&OwnerFilter::Owner("codex".into())),
            vec![running.id, agent.id]
        );
        assert_eq!(ids(&OwnerFilter::Owner(" claude ".into())), vec![other.id]);
        assert!(ids(&OwnerFilter::Owner("nobody".into())).is_empty());
        for e in [before, ends_at_from, after] {
            assert!(!ids(&OwnerFilter::All).contains(&e.id));
        }
        // A timer that starts at or after the end of the range is not part of it.
        assert!(
            db.entries_between(T0 - 5 * HOUR, T0 - 3 * HOUR, &OwnerFilter::All)
                .unwrap()
                .is_empty()
        );
        assert!(
            db.entries_between(T0 + HOUR, T0, &OwnerFilter::All)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn two_connections_racing_to_start_a_timer_leave_one_running_entry() {
        let (dir, db) = open();
        let path = dir.path().join("time.db");
        const THREADS: usize = 4;
        const ROUNDS: usize = 25;
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(THREADS));
        let handles: Vec<_> = (0..THREADS)
            .map(|n| {
                let path = path.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    let db = TimeDb::open(&path).unwrap();
                    for i in 0..ROUNDS {
                        // All start together each round. Without this a thread that writes again
                        // at once can keep another waiting past the busy timeout on a slow disk.
                        barrier.wait();
                        db.timer_start(&timer(USER), T0 + (n * ROUNDS + i) as i64)
                            .unwrap();
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        let running = db.running().unwrap();
        assert_eq!(running.len(), 1);
        let all = db
            .entries_between(i64::MIN, i64::MAX, &OwnerFilter::All)
            .unwrap();
        assert_eq!(all.len(), THREADS * ROUNDS);
        assert_eq!(all.iter().filter(|e| e.end_ts.is_none()).count(), 1);
        assert!(
            all.iter()
                .all(|e| e.end_ts.is_none_or(|end| end >= e.start_ts))
        );
    }

    fn tagged_timer(owner: &str, project: Option<i64>, desc: &str, tags: &[&str]) -> NewTimer {
        NewTimer {
            project_id: project,
            description: desc.into(),
            tags: tags.iter().map(|t| t.to_string()).collect(),
            ..timer(owner)
        }
    }

    #[test]
    fn continuing_an_entry_starts_a_like_timer_for_its_owner() {
        let (_d, db) = open();
        let p = db.project_create("Endroll", None, T0).unwrap();
        let old = db
            .timer_start(
                &tagged_timer(USER, Some(p.id), "design", &["Deep", "ui"]),
                T0,
            )
            .unwrap();
        db.timer_stop(USER, T0 + HOUR).unwrap();
        let running = db.timer_start(&timer(USER), T0 + 2 * HOUR).unwrap();
        let agent = db.timer_start(&timer("codex"), T0 + 2 * HOUR).unwrap();

        let next = db.entry_continue(old.id, "claude", T0 + 3 * HOUR).unwrap();
        assert_eq!(
            (
                next.start_ts,
                next.end_ts,
                next.project_id,
                next.owner.as_str()
            ),
            (T0 + 3 * HOUR, None, Some(p.id), USER)
        );
        assert_eq!(next.description, "design");
        assert_eq!(next.tags, vec!["Deep", "ui"]);
        assert_eq!(next.created_by, "claude");
        assert_ne!(next.id, old.id);
        // The user's running entry was stopped, the agent's was not, the old entry is unchanged.
        assert_eq!(
            db.entry(running.id).unwrap().unwrap().end_ts,
            Some(T0 + 3 * HOUR)
        );
        assert_eq!(db.entry(agent.id).unwrap().unwrap().end_ts, None);
        assert_eq!(db.entry(old.id).unwrap().unwrap().end_ts, Some(T0 + HOUR));
        // An agent's entry continues as that agent's.
        let done = entry(&db, T0, T0 + MIN, "codex", None);
        let again = db.entry_continue(done.id, "codex", T0 + 4 * HOUR).unwrap();
        assert_eq!(again.owner, "codex");
        assert_eq!(db.running().unwrap().len(), 2);

        assert!(matches!(
            db.entry_continue(999, "x", T0),
            Err(Error::NotFound)
        ));
        assert!(matches!(
            db.entry_continue(next.id, "x", T0),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(
            db.entry_continue(old.id, " ", T0),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn recent_entries_are_distinct_by_project_description_and_tags_newest_first() {
        let (_d, db) = open();
        let p = db.project_create("Endroll", None, T0).unwrap();
        let add = |start: i64, project: Option<i64>, desc: &str, tags: &[&str], owner: &str| {
            db.timer_start(
                &NewTimer {
                    start_ts: Some(start),
                    ..tagged_timer(owner, project, desc, tags)
                },
                start,
            )
            .unwrap();
            db.timer_stop(owner, start + MIN).unwrap();
        };
        add(T0, Some(p.id), "a", &["x"], USER);
        add(T0 + HOUR, None, "a", &["x"], USER);
        add(T0 + 2 * HOUR, Some(p.id), "a", &["X"], USER); // same as the first, tag case aside
        add(T0 + 3 * HOUR, Some(p.id), "a", &[], USER);
        add(T0 + 4 * HOUR, Some(p.id), "b", &[], "codex");
        let running = db.timer_start(&timer(USER), T0 + 5 * HOUR).unwrap();

        let recent = db.recent_distinct(USER, 10).unwrap();
        let starts: Vec<i64> = recent.iter().map(|e| e.start_ts).collect();
        assert_eq!(starts, vec![T0 + 3 * HOUR, T0 + 2 * HOUR, T0 + HOUR]);
        assert!(recent.iter().all(|e| e.id != running.id && e.owner == USER));
        assert_eq!(db.recent_distinct(USER, 2).unwrap().len(), 2);
        assert!(db.recent_distinct(USER, 0).unwrap().is_empty());
        assert_eq!(db.recent_distinct("codex", 5).unwrap().len(), 1);
        assert!(db.recent_distinct("nobody", 5).unwrap().is_empty());
    }

    #[test]
    fn focus_time_away_is_cut_out_of_an_entry_that_has_ended() {
        let (_d, db) = open();
        let e = entry(&db, T0, T0 + HOUR, USER, None);
        // The absence begins outside the entry: nothing changes.
        for from in [T0, T0 + HOUR] {
            assert_eq!(db.cut_ended(e.id, from, from + MIN, T0).unwrap(), None);
        }
        let cut = db
            .cut_ended(e.id, T0 + 30 * MIN, T0 + 2 * HOUR, T0 + 2 * HOUR)
            .unwrap()
            .unwrap();
        assert_eq!(cut.end_ts, Some(T0 + 30 * MIN));
        assert!(db.running().unwrap().is_empty());
        // What came after the return stays.
        db.cut_ended(e.id, T0 + 10 * MIN, T0 + 20 * MIN, T0)
            .unwrap();
        let all = db
            .entries_between(T0, T0 + HOUR, &OwnerFilter::All)
            .unwrap();
        assert_eq!(
            all.iter()
                .map(|e| (e.start_ts, e.end_ts))
                .collect::<Vec<_>>(),
            vec![
                (T0, Some(T0 + 10 * MIN)),
                (T0 + 20 * MIN, Some(T0 + 30 * MIN))
            ]
        );
    }

    #[test]
    fn cutting_a_running_entry_ends_it_at_the_start_of_the_absence_and_resumes_after() {
        let (_d, db) = open();
        let p = db.project_create("Endroll", None, T0).unwrap();
        let running = db
            .timer_start(&tagged_timer(USER, Some(p.id), "write", &["deep"]), T0)
            .unwrap();
        let (ended, next) = db
            .cut_running(USER, T0 + HOUR, T0 + 2 * HOUR, "recorder", T0 + 2 * HOUR)
            .unwrap()
            .unwrap();
        assert_eq!(ended.id, running.id);
        assert_eq!(ended.end_ts, Some(T0 + HOUR));
        assert_eq!(ended.updated_ts, T0 + 2 * HOUR);
        assert_eq!((next.start_ts, next.end_ts), (T0 + 2 * HOUR, None));
        assert_eq!(
            (
                next.project_id,
                next.description.as_str(),
                next.owner.as_str()
            ),
            (Some(p.id), "write", USER)
        );
        assert_eq!(next.tags, vec!["deep"]);
        assert_eq!(next.created_by, "recorder");
        assert_eq!(db.running().unwrap(), vec![next.clone()]);

        // None: the entry started at or after the start of the absence, nothing runs, or the
        // owner is another one. Nothing changes.
        assert_eq!(
            db.cut_running(USER, T0 + 2 * HOUR, T0 + 3 * HOUR, "r", T0)
                .unwrap(),
            None
        );
        assert_eq!(
            db.cut_running(USER, T0, T0 + 3 * HOUR, "r", T0).unwrap(),
            None
        );
        assert_eq!(
            db.cut_running("codex", T0 + 3 * HOUR, T0 + 4 * HOUR, "r", T0)
                .unwrap(),
            None
        );
        db.timer_stop(USER, T0 + 3 * HOUR).unwrap();
        assert_eq!(
            db.cut_running(USER, T0 + 5 * HOUR, T0 + 6 * HOUR, "r", T0)
                .unwrap(),
            None
        );
        assert!(db.running().unwrap().is_empty());
        assert_eq!(
            db.entries_between(T0 - 1, T0 + 9 * HOUR, &OwnerFilter::All)
                .unwrap()
                .len(),
            2
        );

        db.timer_start(&timer(USER), T0 + 10 * HOUR).unwrap();
        assert!(matches!(
            db.cut_running(USER, T0 + 12 * HOUR, T0 + 11 * HOUR, "r", T0),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(
            db.cut_running(USER, T0 + 11 * HOUR, T0 + 12 * HOUR, "", T0),
            Err(Error::Invalid(_))
        ));
        // A cut with no gap is allowed.
        assert!(
            db.cut_running(USER, T0 + 11 * HOUR, T0 + 11 * HOUR, "r", T0)
                .unwrap()
                .is_some()
        );
    }
}
