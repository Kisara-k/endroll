//! To-dos. They are written to the time record; a running recorder is told to read them again.

use end_core::focus::{NewTodo, Todo, TodoFilter, TodoPatch};
use end_time::TimeDb;
use serde_json::{Value, json};

use super::focus::{
    is_none_word, project_change, put_opt_time, reference_arg, reference_schema, reload, who_prop,
};
use super::{
    Args, Ctx, Projects, Tool, ToolError, ToolResult, arg, bool_arg, boolean, fail, int_arg,
    integer, limit_arg, limit_prop, obj, put_duration, put_time, req_int, req_str, schema, str_arg,
    text,
};

pub(super) fn todo_json(t: &Todo, projects: &Projects) -> Value {
    let mut out = obj(json!({
        "id": t.id,
        "title": t.title,
        "note": t.note,
        "project": projects.name(t.project_id),
        "project_id": t.project_id,
        "done": t.done_ts.is_some(),
        "deleted": t.deleted_ts.is_some(),
        "change_no": t.change_no,
        "reference": t.reference,
        "created_by": t.created_by,
    }));
    put_opt_time(&mut out, "done_at", t.done_ts);
    put_opt_time(&mut out, "deleted_at", t.deleted_ts);
    put_time(&mut out, "created", t.created_ts);
    put_time(&mut out, "updated", t.updated_ts);
    put_duration(&mut out, "tracked", t.tracked_ms);
    Value::Object(out)
}

fn project_prop() -> (&'static str, Value) {
    (
        "project",
        json!({ "type": ["string", "integer"], "description": "Project by name or id; \"none\" for no project." }),
    )
}

fn saved(ctx: &Ctx, db: &TimeDb, todo: &Todo) -> ToolResult {
    reload(ctx);
    Ok(json!({ "todo": todo_json(todo, &Projects::load(db)?) }))
}

fn must_find(db: &TimeDb, id: i64) -> Result<(), ToolError> {
    match db.todo(id)? {
        Some(t) if t.deleted_ts.is_none() => Ok(()),
        _ => fail(format!("no to-do with id {id}; todos shows them")),
    }
}

pub(super) const TODOS: Tool = Tool {
    name: "todos",
    description: "List to-dos in their order. To follow changes instead, pass after_no: every to-do changed since that change_no, deleted ones too, lowest first; pass the returned last_no next time (0 reads all). Example: {\"open\": true}",
    read_only: true,
    schema: || {
        schema(
            vec![
                (
                    "after_no",
                    integer("Only to-dos with a change_no above this, deleted ones included."),
                ),
                ("open", boolean("Only those not done. Default false.")),
                limit_prop("to-dos"),
            ],
            &[],
        )
    },
    run: todos,
};

fn todos(ctx: &Ctx, args: &Args) -> ToolResult {
    let limit = limit_arg(args)?;
    let after_no = int_arg(args, "after_no")?;
    let filter = TodoFilter {
        after_no,
        open: bool_arg(args, "open")?.unwrap_or(false),
        limit: Some(limit as u32 + 1),
    };
    let db = ctx.db()?;
    let projects = Projects::load(&db)?;
    let mut list = db.todos(&filter)?;
    let truncated = list.len() > limit;
    list.truncate(limit);
    let last_no = list.iter().map(|t| t.change_no).max().max(after_no);
    let list: Vec<Value> = list.iter().map(|t| todo_json(t, &projects)).collect();
    Ok(json!({
        "count": list.len(),
        "truncated": truncated,
        "last_no": last_no,
        "todos": list,
    }))
}

pub(super) const TODO_CREATE: Tool = Tool {
    name: "todo_create",
    description: "Add a to-do at the end of the user's list. Example: {\"title\": \"Send the invoice\", \"project\": \"Office\"}",
    read_only: false,
    schema: || {
        schema(
            vec![
                ("title", text("One line.")),
                ("note", text("Longer text, optional.")),
                project_prop(),
                ("reference", reference_schema()),
                who_prop(),
            ],
            &["title"],
        )
    },
    run: todo_create,
};

fn todo_create(ctx: &Ctx, args: &Args) -> ToolResult {
    let db = ctx.db_for(args)?;
    let new = NewTodo {
        title: req_str(args, "title")?.to_string(),
        note: str_arg(args, "note")?.unwrap_or_default().to_string(),
        project_id: project_change(&db, args)?.flatten(),
        reference: reference_arg(args)?.flatten(),
    };
    let todo = db.todo_add(&new, ctx.now)?;
    saved(ctx, &db, &todo)
}

pub(super) const TODO_UPDATE: Tool = Tool {
    name: "todo_update",
    description: "Change, tick, reopen or move a to-do; only the given fields change. Example: {\"id\": 7, \"done\": true}",
    read_only: false,
    schema: || {
        schema(
            vec![
                ("id", integer("Id of the to-do.")),
                ("title", text("One line.")),
                ("note", text("Longer text; empty removes it.")),
                project_prop(),
                ("done", boolean("true ticks it, false reopens it.")),
                (
                    "before",
                    json!({ "type": ["integer", "string"], "description": "Put it before the to-do with this id; \"none\" puts it last." }),
                ),
                ("reference", reference_schema()),
                who_prop(),
            ],
            &["id"],
        )
    },
    run: todo_update,
};

fn todo_update(ctx: &Ctx, args: &Args) -> ToolResult {
    let id = req_int(args, "id")?;
    let db = ctx.db_for(args)?;
    must_find(&db, id)?;
    let before = match arg(args, "before") {
        None => None,
        Some(v) if is_none_word(v) => Some(None),
        Some(_) => Some(int_arg(args, "before")?),
    };
    let patch = TodoPatch {
        title: str_arg(args, "title")?.map(str::to_string),
        note: str_arg(args, "note")?.map(str::to_string),
        project_id: project_change(&db, args)?,
        done: bool_arg(args, "done")?,
        before,
        reference: reference_arg(args)?,
    };
    let todo = db.todo_update(id, &patch, ctx.now)?;
    saved(ctx, &db, &todo)
}

pub(super) const TODO_DELETE: Tool = Tool {
    name: "todo_delete",
    description: "Delete a to-do; it stays readable with after_no as deleted, and the user can undo it. Delete only when the user asks. Example: {\"id\": 7}",
    read_only: false,
    schema: || {
        schema(
            vec![("id", integer("Id of the to-do.")), who_prop()],
            &["id"],
        )
    },
    run: todo_delete,
};

fn todo_delete(ctx: &Ctx, args: &Args) -> ToolResult {
    let id = req_int(args, "id")?;
    let db = ctx.db_for(args)?;
    must_find(&db, id)?;
    db.todo_delete(id, ctx.now)?;
    reload(ctx);
    Ok(json!({ "removed": id }))
}

#[cfg(test)]
mod tests {
    use super::super::testkit::Home;
    use super::*;

    #[test]
    fn todo_changes_come_by_number_and_deleted_ones_stay_readable() {
        let home = Home::new();
        let call = |tool: &str, args: Value| {
            home.call(tool, args)
                .unwrap_or_else(|e| panic!("{tool}: {e}"))
        };
        let add = |title: &str| {
            call(
                "todo_create",
                json!({ "title": title, "reference": { "source": "franziska", "id": title } }),
            )["todo"]["id"]
                .as_i64()
                .unwrap()
        };
        let (a, b) = (add("a"), add("b"));
        let seen = call("todos", json!({ "after_no": 0 }));
        assert_eq!(seen["count"], 2);

        call("todo_update", json!({ "id": b, "before": a, "done": true }));
        call("todo_delete", json!({ "id": a }));
        let changed = call("todos", json!({ "after_no": seen["last_no"] }));
        let list = changed["todos"].as_array().unwrap();
        let of = |id: i64| list.iter().find(|t| t["id"] == id).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(of(a)["deleted"], true);
        assert_eq!(of(b)["done"], true);
        assert_eq!(of(b)["reference"]["id"], "b");
        let none = call("todos", json!({ "after_no": changed["last_no"] }));
        assert_eq!(none["count"], 0);
        assert_eq!(call("todos", json!({}))["count"], 1);
        assert_eq!(call("todos", json!({ "open": true }))["count"], 0);
        assert!(home.call("todo_update", json!({ "id": a })).is_err());
    }

    #[test]
    fn todo_time_from_entries_is_shown() {
        let home = Home::new();
        let project = home.db().project_create("Office", None, home.now).unwrap();
        let out = home
            .call(
                "todo_create",
                json!({ "title": "Invoice", "project": "office" }),
            )
            .unwrap();
        assert_eq!(out["todo"]["project_id"], project.id);
        assert_eq!(out["todo"]["tracked_ms"], 0);
        let out = home
            .call(
                "todo_update",
                json!({ "id": out["todo"]["id"], "project": "none" }),
            )
            .unwrap();
        assert_eq!(out["todo"]["project"], Value::Null);
    }
}
