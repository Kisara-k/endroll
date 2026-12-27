//! To-dos. A deleted one stays as a row, so that agents learn of it. Every write gives the to-do
//! the next `change_no`.

use end_core::focus::{
    MAX_LINE_CHARS, MAX_NOTE_CHARS, NewTodo, Reference, Todo, TodoFilter, TodoPatch,
};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::changes::{Changes, Kind, next_number};
use crate::db::TimeDb;
use crate::error::{Error, Result, invalid};
use crate::projects;

/// Room between neighbours, so that a move mostly changes only the moved one.
const STEP: i64 = 1024;

/// Every column, and the time of the entries, a running one up to `?1`.
const SELECT: &str = "SELECT id, title, note, project_id, position, done_ts, deleted_ts,
        created_ts, updated_ts, change_no, ref_source, ref_id, created_by,
        (SELECT COALESCE(SUM(MAX(COALESCE(e.end_ts, ?1) - e.start_ts, 0)), 0)
           FROM entries e WHERE e.todo_id = todos.id)
    FROM todos";

fn row_to_todo(r: &Row) -> rusqlite::Result<Todo> {
    let source: Option<String> = r.get(10)?;
    let id: Option<String> = r.get(11)?;
    Ok(Todo {
        id: r.get(0)?,
        title: r.get(1)?,
        note: r.get(2)?,
        project_id: r.get(3)?,
        position: r.get(4)?,
        done_ts: r.get(5)?,
        deleted_ts: r.get(6)?,
        created_ts: r.get(7)?,
        updated_ts: r.get(8)?,
        change_no: r.get(9)?,
        reference: source.zip(id).map(|(source, id)| Reference { source, id }),
        created_by: r.get(12)?,
        tracked_ms: r.get(13)?,
    })
}

fn get(conn: &Connection, id: i64, now: i64) -> Result<Option<Todo>> {
    Ok(conn
        .prepare_cached(&format!("{SELECT} WHERE id = ?2"))?
        .query_row(params![now, id], row_to_todo)
        .optional()?)
}

fn clean_title(title: &str) -> Result<String> {
    let title = title.trim();
    if title.is_empty() {
        return invalid("A to-do needs a title.");
    }
    if title.chars().count() > MAX_LINE_CHARS {
        return invalid(format!(
            "The title of a to-do can have at most {MAX_LINE_CHARS} characters."
        ));
    }
    Ok(title.to_string())
}

fn clean_note(note: &str) -> Result<String> {
    let note = note.trim();
    if note.chars().count() > MAX_NOTE_CHARS {
        return invalid(format!(
            "The note of a to-do can have at most {MAX_NOTE_CHARS} characters."
        ));
    }
    Ok(note.to_string())
}

fn clean_reference(reference: &Reference) -> Result<Reference> {
    let part = |text: &str| {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > MAX_LINE_CHARS {
            return invalid(format!(
                "A reference needs a source and an id of 1 to {MAX_LINE_CHARS} characters."
            ));
        }
        Ok(text.to_string())
    };
    Ok(Reference {
        source: part(&reference.source)?,
        id: part(&reference.id)?,
    })
}

/// The position that puts `id` before `before` (`None`: last). Where there is no room left, the
/// others are spread out again, which changes them too.
fn place(
    conn: &Connection,
    changes: &mut Changes,
    id: i64,
    before: Option<i64>,
    now: i64,
) -> Result<i64> {
    let others = conn
        .prepare(
            "SELECT id, position FROM todos WHERE deleted_ts IS NULL AND id <> ?1
             ORDER BY position, id",
        )?
        .query_map(params![id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(i64, i64)>>>()?;
    let at = match before {
        None => others.len(),
        Some(before) => match others.iter().position(|(other, _)| *other == before) {
            Some(at) => at,
            None => return invalid("The to-do to put it before does not exist."),
        },
    };
    let low = at.checked_sub(1).map(|i| others[i].1);
    let high = others.get(at).map(|o| o.1);
    match (low, high) {
        (None, None) => return Ok(STEP),
        (Some(low), None) => return Ok(low + STEP),
        (None, Some(high)) => return Ok(high - STEP),
        (Some(low), Some(high)) if high - low > 1 => return Ok(low + (high - low) / 2),
        _ => {}
    }
    for (i, (other, old)) in others.iter().enumerate() {
        let position = (i + 1 + usize::from(i >= at)) as i64 * STEP;
        if position != *old {
            changes.touch(conn, Kind::Todo, *other)?;
            conn.execute(
                "UPDATE todos SET position = ?2, updated_ts = ?3, change_no = ?4 WHERE id = ?1",
                params![other, position, now, next_number(conn, "change_no")?],
            )?;
        }
    }
    Ok((at + 1) as i64 * STEP)
}

impl TimeDb {
    pub fn todos(&self, filter: &TodoFilter) -> Result<Vec<Todo>> {
        let (which, order) = match filter.after_no {
            Some(_) => ("change_no > ?2", "change_no"),
            None => ("deleted_ts IS NULL AND ?2 IS NULL", "position, id"),
        };
        let mut stmt = self.conn.prepare_cached(&format!(
            "{SELECT} WHERE {which} AND (NOT ?3 OR done_ts IS NULL) ORDER BY {order} LIMIT ?4"
        ))?;
        let limit = filter.limit.map_or(-1, i64::from);
        let rows = stmt.query_map(
            params![end_core::now_ms(), filter.after_no, filter.open, limit],
            row_to_todo,
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Also a deleted one.
    pub fn todo(&self, id: i64) -> Result<Option<Todo>> {
        get(&self.conn, id, end_core::now_ms())
    }

    /// Added last.
    pub fn todo_add(&self, new: &NewTodo, now: i64) -> Result<Todo> {
        let title = clean_title(&new.title)?;
        let note = clean_note(&new.note)?;
        let reference = new.reference.as_ref().map(clean_reference).transpose()?;
        self.journaled(|c, changes| {
            projects::must_exist(c, new.project_id)?;
            let position: i64 = c.query_row(
                "SELECT COALESCE(MAX(position), 0) + ?1 FROM todos",
                params![STEP],
                |r| r.get(0),
            )?;
            c.execute(
                "INSERT INTO todos (title, note, project_id, position, created_ts, updated_ts,
                                    change_no, ref_source, ref_id, created_by)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5, ?6, ?7, ?8, ?9)",
                params![
                    title,
                    note,
                    new.project_id,
                    position,
                    now,
                    next_number(c, "change_no")?,
                    reference.as_ref().map(|r| &r.source),
                    reference.as_ref().map(|r| &r.id),
                    self.source()
                ],
            )?;
            let id = c.last_insert_rowid();
            changes.created(Kind::Todo, id);
            get(c, id, now)?.ok_or(Error::NotFound)
        })
    }

    pub fn todo_update(&self, id: i64, patch: &TodoPatch, now: i64) -> Result<Todo> {
        let title = patch.title.as_deref().map(clean_title).transpose()?;
        let note = patch.note.as_deref().map(clean_note).transpose()?;
        let reference = match &patch.reference {
            Some(reference) => Some(reference.as_ref().map(clean_reference).transpose()?),
            None => None,
        };
        self.journaled(|c, changes| {
            let old = get(c, id, now)?.ok_or(Error::NotFound)?;
            if old.deleted_ts.is_some() {
                return invalid("This to-do has been deleted.");
            }
            let mut t = old.clone();
            changes.touch(c, Kind::Todo, id)?;
            if let Some(title) = title {
                t.title = title;
            }
            if let Some(note) = note {
                t.note = note;
            }
            if let Some(project_id) = patch.project_id {
                projects::must_exist(c, project_id)?;
                t.project_id = project_id;
            }
            if let Some(done) = patch.done {
                t.done_ts = done.then(|| t.done_ts.unwrap_or(now));
            }
            if let Some(reference) = reference {
                t.reference = reference;
            }
            if let Some(before) = patch.before.filter(|before| *before != Some(id)) {
                // Where it is already, it stays.
                let next: Option<i64> = c
                    .query_row(
                        "SELECT id FROM todos WHERE deleted_ts IS NULL
                           AND (position, id) > (?1, ?2) ORDER BY position, id LIMIT 1",
                        params![t.position, id],
                        |r| r.get(0),
                    )
                    .optional()?;
                if before != next {
                    t.position = place(c, changes, id, before, now)?;
                }
            }
            if t == old {
                return Ok(old);
            }
            c.execute(
                "UPDATE todos SET title = ?2, note = ?3, project_id = ?4, position = ?5,
                     done_ts = ?6, ref_source = ?7, ref_id = ?8, updated_ts = ?9, change_no = ?10
                 WHERE id = ?1",
                params![
                    id,
                    t.title,
                    t.note,
                    t.project_id,
                    t.position,
                    t.done_ts,
                    t.reference.as_ref().map(|r| &r.source),
                    t.reference.as_ref().map(|r| &r.id),
                    now,
                    next_number(c, "change_no")?
                ],
            )?;
            get(c, id, now)?.ok_or(Error::NotFound)
        })
    }

    /// False when unknown or deleted already.
    pub fn todo_delete(&self, id: i64, now: i64) -> Result<bool> {
        self.journaled(|c, changes| {
            if get(c, id, now)?.is_none_or(|t| t.deleted_ts.is_some()) {
                return Ok(false);
            }
            changes.touch(c, Kind::Todo, id)?;
            c.execute(
                "UPDATE todos SET deleted_ts = ?2, updated_ts = ?2, change_no = ?3 WHERE id = ?1",
                params![id, now, next_number(c, "change_no")?],
            )?;
            Ok(true)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::testutil::*;
    use crate::lists::testutil::{redo, undo_last};
    use crate::{NewTimer, USER};

    fn add(db: &TimeDb, title: &str) -> Todo {
        let new = NewTodo {
            title: title.into(),
            ..NewTodo::default()
        };
        db.todo_add(&new, T0).unwrap()
    }

    fn all(db: &TimeDb) -> Vec<Todo> {
        db.todos(&TodoFilter::default()).unwrap()
    }

    fn titles(db: &TimeDb) -> Vec<String> {
        all(db).into_iter().map(|t| t.title).collect()
    }

    fn after(db: &TimeDb, no: i64) -> Vec<Todo> {
        let filter = TodoFilter {
            after_no: Some(no),
            ..TodoFilter::default()
        };
        db.todos(&filter).unwrap()
    }

    fn highest(db: &TimeDb) -> i64 {
        after(db, 0).last().map_or(0, |t| t.change_no)
    }

    fn done(done: bool) -> TodoPatch {
        TodoPatch {
            done: Some(done),
            ..TodoPatch::default()
        }
    }

    fn before(id: Option<i64>) -> TodoPatch {
        TodoPatch {
            before: Some(id),
            ..TodoPatch::default()
        }
    }

    #[test]
    fn todo_changes_are_found_by_number_and_deleted_ones_stay_readable() {
        let (_d, db) = open();
        let (a, b) = (add(&db, " a "), add(&db, "b"));
        assert_eq!((a.title.as_str(), a.created_by.as_str()), ("a", "user"));
        let seen = highest(&db);
        assert!(after(&db, seen).is_empty());

        let ticked = db.todo_update(a.id, &done(true), T0 + MIN).unwrap();
        assert_eq!(ticked.done_ts, Some(T0 + MIN));
        assert!(db.todo_delete(b.id, T0 + 2 * MIN).unwrap());
        assert!(!db.todo_delete(b.id, T0 + 2 * MIN).unwrap());
        assert!(db.todo_update(b.id, &done(true), T0).is_err());

        let news = after(&db, seen);
        assert_eq!(news.iter().map(|t| t.id).collect::<Vec<_>>(), [a.id, b.id]);
        assert_eq!(news[1].deleted_ts, Some(T0 + 2 * MIN));
        assert_eq!(db.todo(b.id).unwrap().unwrap().title, "b");
        assert_eq!(titles(&db), ["a"]);
        let open_only = TodoFilter {
            open: true,
            ..TodoFilter::default()
        };
        assert!(db.todos(&open_only).unwrap().is_empty());

        // Nothing new, no number.
        let seen = highest(&db);
        db.todo_update(a.id, &done(true), T0 + HOUR).unwrap();
        assert!(after(&db, seen).is_empty());
    }

    #[test]
    fn todo_text_and_project_are_checked() {
        let (_d, db) = open();
        let new = |title: String, note: String, project_id| NewTodo {
            title,
            note,
            project_id,
            reference: None,
        };
        for bad in [
            new(" ".into(), String::new(), None),
            new("x".repeat(201), String::new(), None),
            new("x".into(), "n".repeat(4001), None),
            new("x".into(), String::new(), Some(7)),
        ] {
            assert!(db.todo_add(&bad, T0).is_err());
        }
        let ok = new("x".repeat(200), "n".repeat(4000), None);
        db.todo_add(&ok, T0).unwrap();
        assert!(matches!(
            db.todo_update(99, &done(true), T0),
            Err(Error::NotFound)
        ));
    }

    #[test]
    fn todo_order_changes_only_the_moved_one_while_there_is_room() {
        let (_d, db) = open();
        let ids: Vec<i64> = ["a", "b", "c"].map(|t| add(&db, t).id).into();
        let seen = highest(&db);
        db.todo_update(ids[2], &before(Some(ids[0])), T0).unwrap();
        assert_eq!(titles(&db), ["c", "a", "b"]);
        assert_eq!(after(&db, seen).len(), 1);
        db.todo_update(ids[2], &before(None), T0).unwrap();
        assert_eq!(titles(&db), ["a", "b", "c"]);
        // Already there.
        let seen = highest(&db);
        db.todo_update(ids[0], &before(Some(ids[1])), T0).unwrap();
        db.todo_update(ids[2], &before(None), T0).unwrap();
        assert!(after(&db, seen).is_empty());
        assert!(db.todo_update(ids[0], &before(Some(99)), T0).is_err());

        // Moving into the same gap until it is used up renumbers, and those get numbers too.
        let mut spread = 0;
        for i in 0..30 {
            let (moved, next) = if i % 2 == 0 { (2, 1) } else { (1, 2) };
            let seen = highest(&db);
            db.todo_update(ids[moved], &before(Some(ids[next])), T0)
                .unwrap();
            let mut want = vec!["a", "b", "c"];
            want.swap(1, 2);
            if i % 2 == 1 {
                want.swap(1, 2);
            }
            assert_eq!(titles(&db), want, "{i}");
            spread += usize::from(after(&db, seen).len() > 1);
        }
        assert!(spread > 0);
    }

    #[test]
    fn todo_time_counts_its_entries_and_the_running_one() {
        let (_d, db) = open();
        let t = add(&db, "a");
        let now = end_core::now_ms();
        let timer = NewTimer {
            todo_id: Some(t.id),
            owner: USER.into(),
            created_by: USER.into(),
            ..NewTimer::default()
        };
        db.timer_start(&timer, now - 2 * HOUR).unwrap();
        db.timer_stop(USER, now - HOUR).unwrap();
        db.timer_start(&timer, now - HOUR).unwrap();
        let tracked = db.todo(t.id).unwrap().unwrap().tracked_ms;
        assert!((2 * HOUR..2 * HOUR + MIN).contains(&tracked), "{tracked}");
    }

    #[test]
    fn todo_changes_are_undone_and_redone_with_new_numbers() {
        let (_d, db) = open();
        // What the history covers of them.
        let state = || -> Vec<(i64, String, i64, Option<i64>)> {
            all(&db)
                .into_iter()
                .map(|t| (t.id, t.title, t.position, t.done_ts))
                .collect()
        };
        let a = add(&db, "a");
        let b = add(&db, "b");
        let steps: [(&str, &dyn Fn()); 4] = [
            ("add", &|| {
                add(&db, "c");
            }),
            ("tick", &|| {
                db.todo_update(a.id, &done(true), T0).unwrap();
            }),
            ("move", &|| {
                db.todo_update(b.id, &before(Some(a.id)), T0).unwrap();
            }),
            ("delete", &|| {
                db.todo_delete(a.id, T0).unwrap();
            }),
        ];
        for (what, step) in steps {
            let was = state();
            step();
            let is = state();
            let seen = highest(&db);
            let back = undo_last(&db);
            assert_eq!(state(), was, "{what}: undone");
            assert_eq!(after(&db, seen).len(), 1, "{what}");
            let seen = highest(&db);
            redo(&db, back);
            assert_eq!(state(), is, "{what}: redone");
            assert_eq!(after(&db, seen).len(), 1, "{what}");
        }
        // An undone add is a deleted row.
        assert_eq!(after(&db, 0).len(), 3);
    }

    #[test]
    fn todo_deleted_one_comes_back_without_a_project_that_is_gone() {
        let (_d, db) = open();
        let project = db.project_create("P", None, T0).unwrap().id;
        let new = NewTodo {
            title: "a".into(),
            project_id: Some(project),
            ..NewTodo::default()
        };
        let id = db.todo_add(&new, T0).unwrap().id;
        db.todo_delete(id, T0).unwrap();
        let rows = db.journal().unwrap().list(Default::default()).unwrap();
        db.project_delete(project).unwrap();
        redo(&db, rows[0].request.unwrap());
        let back = db.todo(id).unwrap().unwrap();
        assert_eq!((back.deleted_ts, back.project_id), (None, None));
    }
}
