//! Lists of applications and websites that a session keeps away or allows.

use std::collections::HashSet;

use end_core::block::clean_item;
use end_core::focus::{
    BlockAction, BlockItem, BlockList, BlockListPatch, ItemKind, ListMode, MAX_LINE_CHARS,
    NewBlockList,
};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::changes::{Changes, Kind};
use crate::db::TimeDb;
use crate::error::{Error, Result, invalid};

const COLUMNS: &str = "id, name, mode, created_by, updated_ts";

fn mode_name(mode: ListMode) -> &'static str {
    match mode {
        ListMode::Block => "block",
        ListMode::Allow => "allow",
    }
}

fn row_to_list(r: &Row) -> rusqlite::Result<BlockList> {
    Ok(BlockList {
        id: r.get(0)?,
        name: r.get(1)?,
        mode: match r.get::<_, String>(2)?.as_str() {
            "allow" => ListMode::Allow,
            _ => ListMode::Block,
        },
        items: Vec::new(),
        created_by: r.get(3)?,
        updated_ts: r.get(4)?,
    })
}

fn items_of(conn: &Connection, list: i64) -> Result<Vec<BlockItem>> {
    let mut stmt = conn.prepare_cached(
        "SELECT kind, pattern, action FROM block_items WHERE list_id = ?1 ORDER BY id",
    )?;
    let rows = stmt.query_map(params![list], |r| {
        Ok(BlockItem {
            kind: match r.get::<_, String>(0)?.as_str() {
                "app" => ItemKind::App,
                _ => ItemKind::Site,
            },
            pattern: r.get(1)?,
            action: match r.get::<_, String>(2)?.as_str() {
                "minimize" => BlockAction::Minimize,
                _ => BlockAction::Close,
            },
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn get(conn: &Connection, id: i64) -> Result<Option<BlockList>> {
    let list = conn
        .prepare_cached(&format!("SELECT {COLUMNS} FROM block_lists WHERE id = ?1"))?
        .query_row(params![id], row_to_list)
        .optional()?;
    let Some(mut list) = list else {
        return Ok(None);
    };
    list.items = items_of(conn, id)?;
    Ok(Some(list))
}

/// The trimmed name, when no other list has it, ignoring case.
fn clean_name(conn: &Connection, name: &str, except: Option<i64>) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return invalid("A list needs a name.");
    }
    if name.chars().count() > MAX_LINE_CHARS {
        return invalid(format!(
            "The name of a list can have at most {MAX_LINE_CHARS} characters."
        ));
    }
    let taken: Option<i64> = conn
        .prepare_cached("SELECT id FROM block_lists WHERE name_key = ?1")?
        .query_row(params![name.to_lowercase()], |r| r.get(0))
        .optional()?;
    if taken.is_some_and(|id| Some(id) != except) {
        return invalid(format!("A list named '{name}' already exists."));
    }
    Ok(name.to_string())
}

fn clean_items(items: &[BlockItem]) -> Result<Vec<BlockItem>> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let item = clean_item(item).map_err(Error::Invalid)?;
        if seen.insert((item.kind, item.pattern.clone())) {
            out.push(item);
        }
    }
    Ok(out)
}

fn set_items(conn: &Connection, list: i64, items: &[BlockItem]) -> Result<()> {
    conn.execute("DELETE FROM block_items WHERE list_id = ?1", params![list])?;
    let mut stmt = conn.prepare_cached(
        "INSERT INTO block_items (list_id, kind, pattern, action) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for item in items {
        let kind = match item.kind {
            ItemKind::App => "app",
            ItemKind::Site => "site",
        };
        let action = match item.action {
            BlockAction::Close => "close",
            BlockAction::Minimize => "minimize",
        };
        stmt.execute(params![list, kind, item.pattern, action])?;
    }
    Ok(())
}

/// Take the list out of the current session and of the schedules that name it.
fn forget(conn: &Connection, changes: &mut Changes, list: i64) -> Result<()> {
    let schedules = conn
        .prepare(
            "SELECT id FROM focus_schedules
             WHERE json_extract(session, '$.options.list_id') = ?1 ORDER BY id",
        )?
        .query_map(params![list], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<i64>>>()?;
    let now = end_core::now_ms();
    for id in schedules {
        changes.touch(conn, Kind::Schedule, id)?;
        conn.execute(
            "UPDATE focus_schedules
             SET session = json_set(session, '$.options.list_id', NULL), updated_ts = ?2
             WHERE id = ?1",
            params![id, now],
        )?;
    }
    conn.execute(
        "UPDATE focus_sessions
         SET options = json_set(options, '$.list_id', NULL), updated_ts = ?2
         WHERE status IN ('running', 'paused') AND json_extract(options, '$.list_id') = ?1",
        params![list, now],
    )?;
    Ok(())
}

impl TimeDb {
    /// All by name, with their items.
    pub fn block_lists(&self) -> Result<Vec<BlockList>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM block_lists ORDER BY name_key, id"
        ))?;
        let mut lists = stmt
            .query_map([], row_to_list)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for list in &mut lists {
            list.items = items_of(&self.conn, list.id)?;
        }
        Ok(lists)
    }

    pub fn block_list(&self, id: i64) -> Result<Option<BlockList>> {
        get(&self.conn, id)
    }

    /// Items go through `end_core::block::clean_item`; the same one twice is kept once.
    pub fn block_list_create(&self, new: &NewBlockList) -> Result<BlockList> {
        let items = clean_items(&new.items)?;
        self.journaled(|c, changes| {
            let name = clean_name(c, &new.name, None)?;
            c.execute(
                "INSERT INTO block_lists (name, name_key, mode, created_by, updated_ts)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    name,
                    name.to_lowercase(),
                    mode_name(new.mode),
                    self.source(),
                    end_core::now_ms()
                ],
            )?;
            let id = c.last_insert_rowid();
            changes.created(Kind::BlockList, id);
            set_items(c, id, &items)?;
            get(c, id)?.ok_or(Error::NotFound)
        })
    }

    pub fn block_list_update(&self, id: i64, patch: &BlockListPatch) -> Result<BlockList> {
        let items = patch.items.as_deref().map(clean_items).transpose()?;
        self.journaled(|c, changes| {
            let old = get(c, id)?.ok_or(Error::NotFound)?;
            changes.touch(c, Kind::BlockList, id)?;
            let name = match &patch.name {
                Some(name) => clean_name(c, name, Some(id))?,
                None => old.name,
            };
            c.execute(
                "UPDATE block_lists SET name = ?2, name_key = ?3, mode = ?4, updated_ts = ?5
                 WHERE id = ?1",
                params![
                    id,
                    name,
                    name.to_lowercase(),
                    mode_name(patch.mode.unwrap_or(old.mode)),
                    end_core::now_ms()
                ],
            )?;
            // Unchanged items keep their rows, so that the history sees no change.
            if let Some(items) = items.filter(|items| *items != old.items) {
                set_items(c, id, &items)?;
            }
            get(c, id)?.ok_or(Error::NotFound)
        })
    }

    /// Sessions and schedules that name it have no list from then on.
    pub fn block_list_delete(&self, id: i64) -> Result<bool> {
        self.journaled(|c, changes| {
            if get(c, id)?.is_none() {
                return Ok(false);
            }
            // The schedules are named before the list, so that undo brings the list back first.
            forget(c, changes, id)?;
            changes.touch(c, Kind::BlockList, id)?;
            c.execute("DELETE FROM block_items WHERE list_id = ?1", params![id])?;
            c.execute("DELETE FROM block_lists WHERE id = ?1", params![id])?;
            Ok(true)
        })
    }
}

/// Undo for the tests of the focus suite.
#[cfg(test)]
pub(crate) mod testutil {
    use agent_kit::history::{Filter, Origin, RequestId};

    use crate::changes::TimeApplier;
    use crate::db::TimeDb;

    /// Undo the request of the newest change; returns the request that undid it.
    pub(crate) fn undo_last(db: &TimeDb) -> RequestId {
        let rows = db.journal().unwrap().list(Filter::default()).unwrap();
        redo(db, rows[0].request.unwrap())
    }

    /// Undo a request, which for an undo is doing it again.
    pub(crate) fn redo(db: &TimeDb, request: RequestId) -> RequestId {
        let outcome = db
            .journal()
            .unwrap()
            .undo_request(request, Origin::User, &TimeApplier::new(db))
            .unwrap();
        assert!(outcome.conflicts.is_empty(), "{outcome:?}");
        outcome.request
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::{redo, undo_last};
    use super::*;
    use crate::db::testutil::*;

    fn item(kind: ItemKind, pattern: &str) -> BlockItem {
        BlockItem {
            kind,
            pattern: pattern.into(),
            action: BlockAction::Close,
        }
    }

    fn new(name: &str, items: Vec<BlockItem>) -> NewBlockList {
        NewBlockList {
            name: name.into(),
            mode: ListMode::Block,
            items,
        }
    }

    #[test]
    fn list_distractions_is_there_from_the_start() {
        let (_d, db) = open();
        let lists = db.block_lists().unwrap();
        assert_eq!(lists.len(), 1);
        assert_eq!(lists[0].name, "Distractions");
        assert!(lists[0].items.iter().any(|i| i.pattern == "youtube.com"));
        assert_eq!(
            db.block_list(lists[0].id).unwrap().as_ref(),
            Some(&lists[0])
        );
    }

    #[test]
    fn list_items_are_tidied_kept_once_and_names_are_unique() {
        let (_d, db) = open();
        let list = db
            .block_list_create(&new(
                " Games ",
                vec![
                    item(ItemKind::App, "Discord"),
                    item(ItemKind::App, "discord.exe"),
                    item(ItemKind::Site, "https://www.Twitch.tv/"),
                ],
            ))
            .unwrap();
        assert_eq!(list.name, "Games");
        assert_eq!(list.created_by, "user");
        assert_eq!(
            list.items,
            [
                item(ItemKind::App, "discord.exe"),
                item(ItemKind::Site, "twitch.tv")
            ]
        );
        for bad in [
            new("games", vec![]),
            new("  ", vec![]),
            new("Other", vec![item(ItemKind::App, "explorer.exe")]),
        ] {
            assert!(matches!(db.block_list_create(&bad), Err(Error::Invalid(_))));
        }
        assert_eq!(db.block_lists().unwrap().len(), 2);
        assert!(!db.block_list_delete(list.id + 9).unwrap());
    }

    #[test]
    fn list_changes_are_undone_and_redone() {
        let (_d, db) = open();
        let state = || db.block_lists().unwrap();
        let start = state();
        let list = db
            .block_list_create(&new("Games", vec![item(ItemKind::App, "a.exe")]))
            .unwrap();
        let added = state();
        let back = undo_last(&db);
        assert_eq!(state(), start);
        redo(&db, back);
        assert_eq!(without_times(state()), without_times(added.clone()));

        db.block_list_update(
            list.id,
            &BlockListPatch {
                name: Some("Play".into()),
                mode: Some(ListMode::Allow),
                items: Some(vec![item(ItemKind::Site, "b.example")]),
            },
        )
        .unwrap();
        let changed = state();
        let back = undo_last(&db);
        assert_eq!(without_times(state()), without_times(added));
        redo(&db, back);
        assert_eq!(without_times(state()), without_times(changed.clone()));

        assert!(db.block_list_delete(list.id).unwrap());
        assert_eq!(state(), start);
        let back = undo_last(&db);
        assert_eq!(without_times(state()), without_times(changed));
        redo(&db, back);
        assert_eq!(state(), start);
    }

    fn without_times(mut lists: Vec<BlockList>) -> Vec<BlockList> {
        lists.iter_mut().for_each(|l| l.updated_ts = 0);
        lists
    }

    #[test]
    fn list_delete_clears_it_in_the_current_session_and_schedules() {
        let (_d, db) = open();
        let list = db.block_list_create(&new("Games", vec![])).unwrap();
        let options = format!(r#"{{"list_id":{},"break_ms":5}}"#, list.id);
        for (status, finish) in [("running", "NULL"), ("completed", "1")] {
            db.conn
                .execute(
                    &format!(
                        "INSERT INTO focus_sessions
                         (status, started_ts, finish_no, options, created_by, updated_ts)
                         VALUES ('{status}', 1, {finish}, ?1, 'user', 1)"
                    ),
                    params![options],
                )
                .unwrap();
        }
        db.conn
            .execute(
                "INSERT INTO focus_schedules
                 (weekdays, start_minute, from_day, session, created_by, updated_ts)
                 VALUES (1, 0, 20260101, ?1, 'user', 1)",
                params![format!(r#"{{"options":{options}}}"#)],
            )
            .unwrap();
        let count = || -> (i64, i64) {
            let of = |sql: &str| db.conn.query_row(sql, [], |r| r.get(0)).unwrap();
            (
                of("SELECT COUNT(*) FROM focus_sessions
                    WHERE json_extract(options, '$.list_id') IS NOT NULL"),
                of("SELECT COUNT(*) FROM focus_schedules
                    WHERE json_extract(session, '$.options.list_id') IS NOT NULL"),
            )
        };
        assert!(db.block_list_delete(list.id).unwrap());
        // The finished session keeps what it had.
        assert_eq!(count(), (1, 0));
        undo_last(&db);
        assert_eq!(count(), (1, 1));
    }
}
