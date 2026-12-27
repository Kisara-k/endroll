//! Block and allow lists. Application names and websites follow what the agent may read; what it
//! may not read is counted, and kept when the items are replaced.

use end_core::focus::{BlockItem, BlockList, BlockListPatch, ListMode, NewBlockList};
use end_core::settings::Settings;
use end_time::TimeDb;
use serde_json::{Value, json};

use super::focus::{choice, known_keys, reload, shown, who_prop};
use super::{
    Args, Ctx, Tool, ToolError, ToolResult, arg, fail, integer, req_int, req_str, schema, str_arg,
    text,
};

fn list_json(list: &BlockList, settings: &Settings) -> Value {
    let items: Vec<&BlockItem> = list
        .items
        .iter()
        .filter(|i| shown(settings, i.kind, &i.pattern))
        .collect();
    json!({
        "id": list.id,
        "name": list.name,
        "mode": list.mode,
        "hidden": list.items.len() - items.len(),
        "items": items,
        "created_by": list.created_by,
    })
}

fn mode_arg(args: &Args) -> Result<Option<ListMode>, ToolError> {
    Ok(match str_arg(args, "mode")? {
        None => None,
        Some("block") => Some(ListMode::Block),
        Some("allow") => Some(ListMode::Allow),
        Some(_) => return fail("\"mode\" must be block or allow"),
    })
}

fn items_arg(args: &Args) -> Result<Option<Vec<BlockItem>>, ToolError> {
    let Some(value) = arg(args, "items") else {
        return Ok(None);
    };
    let Some(items) = value.as_array() else {
        return fail("\"items\" must be a list");
    };
    items
        .iter()
        .map(|item| {
            known_keys(item, "an item", &["kind", "pattern", "action"])?;
            serde_json::from_value(item.clone()).or_else(|_| {
                fail("an item is {\"kind\": \"app\" or \"site\", \"pattern\": \"...\", \"action\": \"close\" or \"minimize\"}")
            })
        })
        .collect::<Result<_, _>>()
        .map(Some)
}

fn mode_prop() -> (&'static str, Value) {
    (
        "mode",
        choice(
            &["block", "allow"],
            "block: the items are kept away; allow: only the items are allowed. Default block.",
        ),
    )
}

fn items_prop(what: &str) -> (&'static str, Value) {
    (
        "items",
        json!({
            "type": "array",
            "items": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["app", "site"] },
                    "pattern": { "type": "string" },
                    "action": { "type": "string", "enum": ["close", "minimize"] },
                },
                "required": ["kind", "pattern"],
                "additionalProperties": false,
            },
            "description": format!("{what} app: an executable name like steam.exe; site: a host like youtube.com, optionally with the start of a path. action (apps only): close (default) or minimize."),
        }),
    )
}

fn saved(ctx: &Ctx, list: &BlockList) -> ToolResult {
    reload(ctx);
    Ok(json!({ "list": list_json(list, &ctx.settings()) }))
}

fn must_find(db: &TimeDb, id: i64) -> Result<BlockList, ToolError> {
    match db.block_list(id)? {
        Some(l) => Ok(l),
        None => fail(format!("no list with id {id}; block_lists shows them")),
    }
}

pub(super) const BLOCK_LISTS: Tool = Tool {
    name: "block_lists",
    description: "List the block and allow lists a focus session can use, with their applications and websites. Websites are listed only when the user shares window titles with agents, excluded applications never; \"hidden\" counts what is left out. Example: {}",
    read_only: true,
    schema: || schema(vec![], &[]),
    run: block_lists,
};

fn block_lists(ctx: &Ctx, _args: &Args) -> ToolResult {
    let settings = ctx.settings();
    let lists: Vec<Value> = ctx
        .db()?
        .block_lists()?
        .iter()
        .map(|l| list_json(l, &settings))
        .collect();
    Ok(json!({ "count": lists.len(), "lists": lists }))
}

pub(super) const BLOCK_LIST_CREATE: Tool = Tool {
    name: "block_list_create",
    description: "Add a block or allow list of applications and websites for focus sessions. Example: {\"name\": \"Games\", \"items\": [{\"kind\": \"app\", \"pattern\": \"steam.exe\"}]}",
    read_only: false,
    schema: || {
        schema(
            vec![
                ("name", text("Name of the list.")),
                mode_prop(),
                items_prop("What is on the list."),
                who_prop(),
            ],
            &["name"],
        )
    },
    run: block_list_create,
};

fn block_list_create(ctx: &Ctx, args: &Args) -> ToolResult {
    let new = NewBlockList {
        name: req_str(args, "name")?.to_string(),
        mode: mode_arg(args)?.unwrap_or_default(),
        items: items_arg(args)?.unwrap_or_default(),
    };
    let list = ctx.db_for(args)?.block_list_create(&new)?;
    saved(ctx, &list)
}

pub(super) const BLOCK_LIST_UPDATE: Tool = Tool {
    name: "block_list_update",
    description: "Change a list's name, mode or items; items replaces all items (read them with block_lists first; hidden ones stay). A change applies to a running session at once. Example: {\"id\": 1, \"items\": [{\"kind\": \"site\", \"pattern\": \"youtube.com\"}]}",
    read_only: false,
    schema: || {
        schema(
            vec![
                ("id", integer("Id of the list.")),
                ("name", text("New name.")),
                mode_prop(),
                items_prop("All items of the list from now on."),
                who_prop(),
            ],
            &["id"],
        )
    },
    run: block_list_update,
};

fn block_list_update(ctx: &Ctx, args: &Args) -> ToolResult {
    let id = req_int(args, "id")?;
    let db = ctx.db_for(args)?;
    let old = must_find(&db, id)?;
    let settings = ctx.settings();
    let items = items_arg(args)?.map(|mut items| {
        let hidden = old.items.into_iter();
        items.extend(hidden.filter(|i| !shown(&settings, i.kind, &i.pattern)));
        items
    });
    let patch = BlockListPatch {
        name: str_arg(args, "name")?.map(str::to_string),
        mode: mode_arg(args)?,
        items,
    };
    let list = db.block_list_update(id, &patch)?;
    saved(ctx, &list)
}

pub(super) const BLOCK_LIST_DELETE: Tool = Tool {
    name: "block_list_delete",
    description: "Delete a block or allow list; sessions and schedules that used it then use none. The user can undo it in Endroll's history. Delete only when the user asks. Example: {\"id\": 3}",
    read_only: false,
    schema: || {
        schema(
            vec![("id", integer("Id of the list.")), who_prop()],
            &["id"],
        )
    },
    run: block_list_delete,
};

fn block_list_delete(ctx: &Ctx, args: &Args) -> ToolResult {
    let id = req_int(args, "id")?;
    let db = ctx.db_for(args)?;
    let old = must_find(&db, id)?;
    db.block_list_delete(id)?;
    reload(ctx);
    Ok(json!({ "removed": list_json(&old, &ctx.settings()) }))
}
