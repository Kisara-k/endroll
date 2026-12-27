//! The journal's view of the focus suite's tables: a row and its child rows as one JSON object,
//! read and written by a table description instead of a struct per kind.

use rusqlite::types::{Value as Sql, ValueRef};
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use serde_json::{Map, Value};

use super::{Kind, exists, project_must_be_there};
use crate::error::{Result, invalid};

struct Child {
    /// Key of the array in the JSON object.
    key: &'static str,
    table: &'static str,
    parent: &'static str,
    /// The first one gives the order.
    columns: &'static [&'static str],
}

struct Shape {
    table: &'static str,
    /// Without `id` and without what every write changes (`updated_ts`, `change_no`).
    columns: &'static [&'static str],
    children: &'static [Child],
    /// Rows for which this is false count as absent.
    only: &'static str,
}

fn shape(kind: Kind) -> Option<&'static Shape> {
    Some(match kind {
        // What happens while a session runs is no change; later edits are.
        Kind::Session => &Shape {
            table: "focus_sessions",
            columns: &[
                "status",
                "started_ts",
                "planned_ms",
                "focused_ms",
                "ended_ts",
                "finish_no",
                "intention",
                "project_id",
                "todo_id",
                "continues_id",
                "schedule_id",
                "schedule_day",
                "options",
                "ref_source",
                "ref_id",
                "created_by",
            ],
            children: &[
                Child {
                    key: "goals",
                    table: "focus_goals",
                    parent: "session_id",
                    columns: &["position", "id", "text", "done_ts", "todo_id"],
                },
                Child {
                    key: "events",
                    table: "focus_events",
                    parent: "session_id",
                    columns: &["ts", "id", "kind", "subject", "note", "until_ts"],
                },
            ],
            only: "status IN ('completed', 'ended_early')",
        },
        Kind::Schedule => &Shape {
            table: "focus_schedules",
            columns: &[
                "name",
                "enabled",
                "day",
                "weekdays",
                "start_minute",
                "from_day",
                "session",
                "project_id",
                "created_by",
            ],
            children: &[],
            only: "1",
        },
        Kind::BlockList => &Shape {
            table: "block_lists",
            columns: &["name", "mode", "created_by"],
            children: &[Child {
                key: "items",
                table: "block_items",
                parent: "list_id",
                columns: &["id", "kind", "pattern", "action"],
            }],
            only: "1",
        },
        Kind::Todo => &Shape {
            table: "todos",
            columns: &[
                "title",
                "note",
                "project_id",
                "position",
                "done_ts",
                "created_ts",
                "ref_source",
                "ref_id",
                "created_by",
            ],
            children: &[],
            only: "deleted_ts IS NULL",
        },
        Kind::TimeGoal => &Shape {
            table: "time_goals",
            columns: &[
                "direction",
                "ms",
                "per",
                "field",
                "value",
                "block",
                "enabled",
                "created_by",
            ],
            children: &[],
            only: "1",
        },
        _ => return None,
    })
}

fn to_json(value: ValueRef) -> Value {
    match value {
        ValueRef::Integer(i) => i.into(),
        ValueRef::Real(f) => f.into(),
        ValueRef::Text(t) => String::from_utf8_lossy(t).into_owned().into(),
        ValueRef::Null | ValueRef::Blob(_) => Value::Null,
    }
}

fn to_sql(value: Option<&Value>) -> Sql {
    match value {
        Some(Value::Bool(b)) => Sql::Integer(i64::from(*b)),
        Some(Value::Number(n)) => match n.as_i64() {
            Some(i) => Sql::Integer(i),
            None => Sql::Real(n.as_f64().unwrap_or_default()),
        },
        Some(Value::String(s)) => Sql::Text(s.clone()),
        _ => Sql::Null,
    }
}

fn read_row(row: &rusqlite::Row, columns: &[&str]) -> rusqlite::Result<Map<String, Value>> {
    let mut out = Map::new();
    for (i, column) in columns.iter().enumerate() {
        out.insert((*column).to_string(), to_json(row.get_ref(i)?));
    }
    Ok(out)
}

/// The row as an object; `Ok(None)` when there is none, outer `None` for a kind that is not here.
pub(super) fn snapshot(
    conn: &Connection,
    kind: Kind,
    id: i64,
) -> Option<Result<Option<Map<String, Value>>>> {
    shape(kind).map(|s| read(conn, s, id))
}

fn read(conn: &Connection, s: &Shape, id: i64) -> Result<Option<Map<String, Value>>> {
    let row = conn
        .prepare_cached(&format!(
            "SELECT {} FROM {} WHERE id = ?1 AND {}",
            s.columns.join(", "),
            s.table,
            s.only
        ))?
        .query_row(params![id], |r| read_row(r, s.columns))
        .optional()?;
    let Some(mut row) = row else { return Ok(None) };
    row.insert("id".into(), id.into());
    for child in s.children {
        let rows = conn
            .prepare_cached(&format!(
                "SELECT {} FROM {} WHERE {} = ?1 ORDER BY {}, id",
                child.columns.join(", "),
                child.table,
                child.parent,
                child.columns[0]
            ))?
            .query_map(params![id], |r| {
                read_row(r, child.columns).map(Value::Object)
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        row.insert(child.key.into(), rows.into());
    }
    Ok(Some(row))
}

fn upsert(conn: &Connection, table: &str, fields: &[(&str, Sql)], on_conflict: bool) -> Result<()> {
    let names: Vec<&str> = fields.iter().map(|(n, _)| *n).collect();
    let marks: Vec<String> = (1..=fields.len()).map(|i| format!("?{i}")).collect();
    let mut sql = format!(
        "INSERT INTO {table} ({}) VALUES ({})",
        names.join(", "),
        marks.join(", ")
    );
    if on_conflict {
        let sets: Vec<String> = names
            .iter()
            .map(|n| format!("{n} = excluded.{n}"))
            .collect();
        sql += &format!(" ON CONFLICT (id) DO UPDATE SET {}", sets.join(", "));
    }
    conn.execute(&sql, params_from_iter(fields.iter().map(|(_, v)| v)))?;
    Ok(())
}

/// Write the recorded state back; `false` for a kind that is not here.
pub(super) fn put(conn: &Connection, kind: Kind, id: i64, content: &str) -> Result<bool> {
    let Some(s) = shape(kind) else {
        return Ok(false);
    };
    let mut row: Map<String, Value> = super::row(content)?;
    let there = exists(
        conn,
        // A deleted to-do is still a row, but counts as absent.
        &format!("SELECT 1 FROM {} WHERE id = ?1 AND {}", s.table, s.only),
        params![id],
    )?;
    // As for entries: what was deleted comes back without a project that is gone by now, a
    // change is refused instead.
    if let Some(project) = row.get("project_id").and_then(Value::as_i64)
        && let Err(e) = project_must_be_there(conn, project)
    {
        if there {
            return Err(e);
        }
        row.insert("project_id".into(), Value::Null);
    }
    if kind == Kind::TimeGoal && row.get("field").and_then(Value::as_str) == Some("project") {
        let project = row.get("value").and_then(Value::as_str);
        project_must_be_there(conn, project.and_then(|p| p.parse().ok()).unwrap_or(0))?;
    }
    if kind == Kind::BlockList {
        let name = row.get("name").and_then(Value::as_str).unwrap_or_default();
        let key = name.to_lowercase();
        if exists(
            conn,
            "SELECT 1 FROM block_lists WHERE name_key = ?1 AND id <> ?2",
            params![key, id],
        )? {
            return invalid(format!("Another list is named '{name}' now."));
        }
    }

    let mut fields: Vec<(&str, Sql)> = vec![("id", Sql::Integer(id))];
    fields.extend(s.columns.iter().map(|c| (*c, to_sql(row.get(*c)))));
    fields.push(("updated_ts", Sql::Integer(end_core::now_ms())));
    match kind {
        Kind::Todo => {
            fields.push(("deleted_ts", Sql::Null));
            fields.push(("change_no", Sql::Integer(next_number(conn, "change_no")?)));
        }
        Kind::BlockList => {
            let key = row.get("name").and_then(Value::as_str).unwrap_or_default();
            fields.push(("name_key", Sql::Text(key.to_lowercase())));
        }
        _ => {}
    }
    upsert(conn, s.table, &fields, true)?;
    for child in s.children {
        conn.execute(
            &format!("DELETE FROM {} WHERE {} = ?1", child.table, child.parent),
            params![id],
        )?;
        let rows = row.get(child.key).and_then(Value::as_array);
        for item in rows.into_iter().flatten().filter_map(Value::as_object) {
            let mut fields = vec![(child.parent, Sql::Integer(id))];
            fields.extend(child.columns.iter().map(|c| (*c, to_sql(item.get(*c)))));
            upsert(conn, child.table, &fields, false)?;
        }
    }
    Ok(true)
}

/// Remove the row for an undo; `false` for a kind that is not here.
pub(super) fn remove(conn: &Connection, kind: Kind, id: i64) -> Result<bool> {
    let Some(s) = shape(kind) else {
        return Ok(false);
    };
    if kind == Kind::Todo {
        // Agents see deleted to-dos.
        let number = next_number(conn, "change_no")?;
        conn.execute(
            "UPDATE todos SET deleted_ts = ?2, updated_ts = ?2, change_no = ?3
             WHERE id = ?1 AND deleted_ts IS NULL",
            params![id, end_core::now_ms(), number],
        )?;
        return Ok(true);
    }
    for child in s.children {
        conn.execute(
            &format!("DELETE FROM {} WHERE {} = ?1", child.table, child.parent),
            params![id],
        )?;
    }
    conn.execute(
        &format!("DELETE FROM {} WHERE id = ?1", s.table),
        params![id],
    )?;
    Ok(true)
}

/// The next number of a counter: it only grows, whatever is deleted or undone.
pub(crate) fn next_number(conn: &Connection, name: &str) -> Result<i64> {
    Ok(conn
        .prepare_cached(
            "INSERT INTO counters (name, value) VALUES (?1, 1)
             ON CONFLICT (name) DO UPDATE SET value = value + 1 RETURNING value",
        )?
        .query_row(params![name], |r| r.get(0))?)
}
