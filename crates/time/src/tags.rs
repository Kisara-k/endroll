//! Tags on entries. A tag is created by use, can be renamed (onto an existing name: merged) and
//! deleted. Names are trimmed, 1 to [`MAX_TAG_CHARS`] characters, contain no comma (the CSV
//! separates tags by comma) and are compared without regard to case.

use rusqlite::{Connection, OptionalExtension, params};

use crate::changes::{Changes, Kind};
use crate::db::TimeDb;
use crate::error::{Error, Result, invalid};
use crate::model::Tag;

/// Longest tag name, in characters.
pub const MAX_TAG_CHARS: usize = 40;

/// A tag name as it is stored.
pub(crate) fn clean_tag(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return invalid("a tag needs a name");
    }
    if name.contains(',') {
        return invalid(format!(
            "the tag \"{name}\" contains a comma; tag names cannot, because tags are separated by commas"
        ));
    }
    if name.chars().count() > MAX_TAG_CHARS {
        return invalid(format!(
            "the tag \"{name}\" is too long; a tag name can have at most {MAX_TAG_CHARS} characters"
        ));
    }
    Ok(name.to_string())
}

pub(crate) fn key(name: &str) -> String {
    name.to_lowercase()
}

/// Clean a list of names: invalid names fail, names that differ only in case count once (the
/// first spelling wins).
pub(crate) fn clean_tags(names: &[String]) -> Result<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for name in names {
        let name = clean_tag(name)?;
        if !out.iter().any(|t| key(t) == key(&name)) {
            out.push(name);
        }
    }
    Ok(out)
}

fn row_to_tag(r: &rusqlite::Row) -> rusqlite::Result<Tag> {
    Ok(Tag {
        id: r.get(0)?,
        name: r.get(1)?,
        entries: r.get::<_, i64>(2)? as u64,
    })
}

const TAG_SELECT: &str = "SELECT t.id, t.name,
        (SELECT COUNT(*) FROM entry_tags et WHERE et.tag_id = t.id)
     FROM tags t";

fn get(conn: &Connection, id: i64) -> Result<Option<Tag>> {
    Ok(conn
        .prepare_cached(&format!("{TAG_SELECT} WHERE t.id = ?1"))?
        .query_row(params![id], row_to_tag)
        .optional()?)
}

/// The id of the tag with this (clean) name, created when missing; true when created.
pub(crate) fn ensure(conn: &Connection, name: &str) -> Result<(i64, bool)> {
    let key = key(name);
    let found: Option<i64> = conn
        .prepare_cached("SELECT id FROM tags WHERE name_key = ?1")?
        .query_row(params![key], |r| r.get(0))
        .optional()?;
    if let Some(id) = found {
        return Ok((id, false));
    }
    conn.prepare_cached("INSERT INTO tags (name, name_key) VALUES (?1, ?2)")?
        .execute(params![name, key])?;
    Ok((conn.last_insert_rowid(), true))
}

/// Make `names` (already clean) the tags of an entry. Returns how many tags were new.
pub(crate) fn set_for_entry(
    conn: &Connection,
    changes: &mut Changes,
    entry_id: i64,
    names: &[String],
) -> Result<u64> {
    conn.prepare_cached("DELETE FROM entry_tags WHERE entry_id = ?1")?
        .execute(params![entry_id])?;
    let mut created = 0;
    for name in names {
        let (tag_id, new) = ensure(conn, name)?;
        if new {
            changes.created(Kind::Tag, tag_id);
            created += 1;
        }
        conn.prepare_cached("INSERT OR IGNORE INTO entry_tags (entry_id, tag_id) VALUES (?1, ?2)")?
            .execute(params![entry_id, tag_id])?;
    }
    Ok(created)
}

/// Name every entry that carries the tag, before its tags change.
fn touch_entries(conn: &Connection, changes: &mut Changes, tag_id: i64) -> Result<()> {
    let mut stmt =
        conn.prepare_cached("SELECT entry_id FROM entry_tags WHERE tag_id = ?1 ORDER BY entry_id")?;
    let ids = stmt.query_map(params![tag_id], |r| r.get(0))?;
    for id in ids.collect::<rusqlite::Result<Vec<i64>>>()? {
        changes.touch(conn, Kind::Entry, id)?;
    }
    Ok(())
}

/// The tag names of an entry, sorted by name without regard to case.
pub(crate) fn of_entry(conn: &Connection, entry_id: i64) -> Result<Vec<String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT t.name FROM entry_tags et JOIN tags t ON t.id = et.tag_id
         WHERE et.entry_id = ?1 ORDER BY t.name_key",
    )?;
    let rows = stmt.query_map(params![entry_id], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

impl TimeDb {
    /// Every tag by name, with the number of entries that carry it.
    pub fn tags(&self) -> Result<Vec<Tag>> {
        let mut stmt = self
            .conn
            .prepare_cached(&format!("{TAG_SELECT} ORDER BY t.name_key"))?;
        let rows = stmt.query_map([], row_to_tag)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Rename a tag. Onto the name of another tag it merges: that tag keeps its spelling and
    /// takes over the entries. [`Error::NotFound`] for an unknown id.
    pub fn tag_rename(&self, id: i64, name: &str) -> Result<Tag> {
        let name = clean_tag(name)?;
        let key = key(&name);
        self.journaled(|c, changes| {
            let tag = get(c, id)?.ok_or(Error::NotFound)?;
            let other: Option<i64> = c
                .prepare_cached("SELECT id FROM tags WHERE name_key = ?1 AND id <> ?2")?
                .query_row(params![key, id], |r| r.get(0))
                .optional()?;
            let kept = match other {
                Some(target) => {
                    let into = get(c, target)?.ok_or(Error::NotFound)?;
                    changes.title(format!("Merged tag {} into {}", tag.name, into.name));
                    touch_entries(c, changes, id)?;
                    changes.touch(c, Kind::Tag, id)?;
                    c.execute(
                        "INSERT OR IGNORE INTO entry_tags (entry_id, tag_id)
                         SELECT entry_id, ?2 FROM entry_tags WHERE tag_id = ?1",
                        params![id, target],
                    )?;
                    c.execute("DELETE FROM entry_tags WHERE tag_id = ?1", params![id])?;
                    c.execute("DELETE FROM tags WHERE id = ?1", params![id])?;
                    target
                }
                None => {
                    changes.touch(c, Kind::Tag, id)?;
                    c.execute(
                        "UPDATE tags SET name = ?2, name_key = ?3 WHERE id = ?1",
                        params![id, name, key],
                    )?;
                    id
                }
            };
            get(c, kept)?.ok_or(Error::NotFound)
        })
    }

    /// Delete a tag; its entries stay, without it. Returns false when the id is unknown.
    pub fn tag_delete(&self, id: i64) -> Result<bool> {
        self.journaled(|c, changes| {
            touch_entries(c, changes, id)?;
            changes.touch(c, Kind::Tag, id)?;
            c.execute("DELETE FROM entry_tags WHERE tag_id = ?1", params![id])?;
            Ok(c.execute("DELETE FROM tags WHERE id = ?1", params![id])? > 0)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::testutil::*;
    use crate::entries::testutil::timer;
    use crate::{EntryFilter, EntryPatch, NewEntry, OwnerFilter, USER};

    fn tagged(db: &TimeDb, start: i64, owner: &str, names: &[&str]) -> crate::Entry {
        db.entry_add(
            &NewEntry {
                start_ts: start,
                end_ts: Some(start + MIN),
                owner: owner.into(),
                created_by: owner.into(),
                tags: names.iter().map(|s| s.to_string()).collect(),
                ..Default::default()
            },
            start,
        )
        .unwrap()
    }

    #[test]
    fn tags_are_created_by_use_sorted_and_compared_without_case() {
        let (_d, db) = open();
        assert!(db.tags().unwrap().is_empty());
        let e = tagged(&db, T0, USER, &["  review ", "Deep", "deep", "alpha"]);
        assert_eq!(e.tags, vec!["alpha", "Deep", "review"]);
        let again = tagged(&db, T0 + HOUR, USER, &["DEEP"]);
        assert_eq!(again.tags, vec!["Deep"]);
        let all = db.tags().unwrap();
        assert_eq!(
            all.iter()
                .map(|t| (t.name.as_str(), t.entries))
                .collect::<Vec<_>>(),
            vec![("alpha", 1), ("Deep", 2), ("review", 1)]
        );
        // A timer takes tags too.
        let t = db
            .timer_start(
                &crate::NewTimer {
                    tags: vec!["focus".into()],
                    ..timer(USER)
                },
                T0 + 2 * HOUR,
            )
            .unwrap();
        assert_eq!(t.tags, vec!["focus"]);
        assert_eq!(db.running().unwrap()[0].tags, vec!["focus"]);
    }

    #[test]
    fn bad_tag_names_are_refused_with_a_sentence() {
        let (_d, db) = open();
        for bad in ["", "   ", "a,b", &"x".repeat(41)] {
            let new = NewEntry {
                start_ts: T0,
                end_ts: Some(T0),
                owner: USER.into(),
                created_by: USER.into(),
                tags: vec!["fine".into(), bad.to_string()],
                ..Default::default()
            };
            match db.entry_add(&new, T0) {
                Err(Error::Invalid(msg)) => assert!(msg.contains("tag"), "{msg}"),
                other => panic!("expected Invalid for {bad:?}, got {other:?}"),
            }
        }
        // Nothing was created by the refused calls.
        assert!(db.tags().unwrap().is_empty());
        assert!(matches!(db.tag_rename(1, "a,b"), Err(Error::Invalid(_))));
        assert_eq!(clean_tag(&"x".repeat(40)).unwrap().len(), 40);
    }

    #[test]
    fn an_update_replaces_the_tags_and_an_empty_list_clears_them() {
        let (_d, db) = open();
        let e = tagged(&db, T0, USER, &["a", "b"]);
        let set = |tags: Option<Vec<&str>>| EntryPatch {
            tags: tags.map(|t| t.into_iter().map(String::from).collect()),
            ..Default::default()
        };
        let changed = db
            .entry_update(e.id, &set(Some(vec!["c", "A"])), T0)
            .unwrap();
        // `a` keeps its first spelling.
        assert_eq!(changed.tags, vec!["a", "c"]);
        let same = db.entry_update(e.id, &set(None), T0).unwrap();
        assert_eq!(same.tags, vec!["a", "c"]);
        let none = db.entry_update(e.id, &set(Some(vec![])), T0).unwrap();
        assert!(none.tags.is_empty());
        assert!(db.entry(e.id).unwrap().unwrap().tags.is_empty());
        // The tags themselves stay until deleted.
        assert_eq!(db.tags().unwrap().len(), 3);
    }

    #[test]
    fn renaming_a_tag_changes_it_and_renaming_onto_another_merges() {
        let (_d, db) = open();
        let one = tagged(&db, T0, USER, &["work", "x"]);
        let two = tagged(&db, T0 + HOUR, USER, &["Job", "x"]);
        let both = tagged(&db, T0 + 2 * HOUR, USER, &["work", "job"]);
        let tags = db.tags().unwrap();
        let work = tags.iter().find(|t| t.name == "work").unwrap().clone();

        let renamed = db.tag_rename(work.id, " Office ").unwrap();
        assert_eq!(
            (renamed.id, renamed.name.as_str(), renamed.entries),
            (work.id, "Office", 2)
        );
        assert_eq!(db.entry(one.id).unwrap().unwrap().tags, vec!["Office", "x"]);
        // A change of case only is a rename, not a merge.
        assert_eq!(db.tag_rename(work.id, "OFFICE").unwrap().id, work.id);

        let job = tags.iter().find(|t| t.name == "Job").unwrap().clone();
        let merged = db.tag_rename(work.id, "job").unwrap();
        assert_eq!(
            (merged.id, merged.name.as_str(), merged.entries),
            (job.id, "Job", 3)
        );
        assert_eq!(db.entry(one.id).unwrap().unwrap().tags, vec!["Job", "x"]);
        assert_eq!(db.entry(two.id).unwrap().unwrap().tags, vec!["Job", "x"]);
        // The entry that had both ends up with one.
        assert_eq!(db.entry(both.id).unwrap().unwrap().tags, vec!["Job"]);
        assert_eq!(db.tags().unwrap().len(), 2);
        assert!(matches!(db.tag_rename(work.id, "z"), Err(Error::NotFound)));
    }

    #[test]
    fn deleting_a_tag_keeps_the_entries_and_deleting_an_entry_drops_its_links() {
        let (_d, db) = open();
        let e = tagged(&db, T0, USER, &["a", "b"]);
        let a = db.tags().unwrap()[0].clone();
        assert!(db.tag_delete(a.id).unwrap());
        assert!(!db.tag_delete(a.id).unwrap());
        assert_eq!(db.entry(e.id).unwrap().unwrap().tags, vec!["b"]);
        assert!(db.entry_delete(e.id).unwrap());
        let left = db.tags().unwrap();
        assert_eq!((left.len(), left[0].entries), (1, 0));
        let links: i64 = db
            .conn
            .query_row("SELECT COUNT(*) FROM entry_tags", [], |r| r.get(0))
            .unwrap();
        assert_eq!(links, 0);
    }

    #[test]
    fn entries_and_reports_can_be_narrowed_to_a_tag() {
        let (_d, db) = open();
        let a = tagged(&db, T0, USER, &["Deep"]);
        tagged(&db, T0 + 10 * MIN, USER, &["other"]);
        let c = tagged(&db, T0 + 20 * MIN, "codex", &["deep", "x"]);
        let filter = |tag: Option<&str>, owner: OwnerFilter| EntryFilter {
            owner,
            tag: tag.map(String::from),
        };
        let ids = |f: &EntryFilter| -> Vec<i64> {
            db.entries_filtered(T0, T0 + HOUR, f)
                .unwrap()
                .iter()
                .map(|e| e.id)
                .collect()
        };
        assert_eq!(
            ids(&filter(Some(" DEEP "), OwnerFilter::All)),
            vec![a.id, c.id]
        );
        assert_eq!(ids(&filter(Some("deep"), OwnerFilter::User)), vec![a.id]);
        assert!(ids(&filter(Some("nothing"), OwnerFilter::All)).is_empty());
        assert_eq!(ids(&filter(None, OwnerFilter::All)).len(), 3);

        let by_owner = db
            .entry_summary_filtered(
                T0,
                T0 + HOUR,
                &filter(Some("deep"), OwnerFilter::All),
                T0 + HOUR,
            )
            .unwrap();
        assert_eq!(by_owner.len(), 2);
        let days = db
            .daily_totals_filtered(T0, T0 + HOUR, T0 + HOUR, Some("deep"))
            .unwrap();
        assert_eq!((days[0].user_ms, days[0].agent_ms), (MIN, MIN));
        let all = db.daily_totals(T0, T0 + HOUR, T0 + HOUR).unwrap();
        assert_eq!(all[0].user_ms, 2 * MIN);
        let per_day = db
            .entry_summary_by_day_filtered(
                T0,
                T0 + HOUR,
                &filter(Some("other"), OwnerFilter::All),
                T0,
            )
            .unwrap();
        assert_eq!(per_day.len(), 1);
    }
}
