//! Projects and rules.

use end_core::settings::Settings;
use end_time::{Exclusions, NewRule, Project, ProjectPatch, Rule, RuleField};
use serde_json::{Value, json};

use super::{
    Args, Ctx, Projects, Tool, ToolResult, arg, bool_arg, boolean, fail, int_arg, integer, obj,
    project, put_time, req_int, req_str, schema, str_arg, text,
};
use crate::timefmt;

fn project_json(p: &Project) -> Value {
    let mut out = obj(json!({
        "id": p.id,
        "name": p.name,
        "color": p.color,
        "archived": p.archived,
    }));
    put_time(&mut out, "created", p.created_ts);
    Value::Object(out)
}

pub(super) const TAGS_LIST: Tool = Tool {
    name: "tags_list",
    description: "List the tags that time entries carry, with the number of entries of each. Tags are created by use: give `tags` to timer_start, entry_add or entry_update. Use it to reuse an existing spelling before tagging. Example: {}",
    read_only: true,
    schema: || schema(vec![], &[]),
    run: tags_list,
};

fn tags_list(ctx: &Ctx, _args: &Args) -> ToolResult {
    let tags: Vec<Value> = ctx
        .db()?
        .tags()?
        .iter()
        .map(|t| json!({ "id": t.id, "name": t.name, "entries": t.entries }))
        .collect();
    Ok(json!({ "count": tags.len(), "tags": tags }))
}

pub(super) const PROJECTS_LIST: Tool = Tool {
    name: "projects_list",
    description: "List the projects that time entries and rules refer to, with id, name, color and whether they are archived. Use it to pick the right project name before logging time. Archived projects are left out unless include_archived is true. Example: {}",
    read_only: true,
    schema: || {
        schema(
            vec![(
                "include_archived",
                boolean("Also list archived projects. Default false."),
            )],
            &[],
        )
    },
    run: projects_list,
};

fn projects_list(ctx: &Ctx, args: &Args) -> ToolResult {
    let include_archived = bool_arg(args, "include_archived")?.unwrap_or(false);
    let projects: Vec<Value> = ctx
        .db()?
        .projects(include_archived)?
        .iter()
        .map(project_json)
        .collect();
    Ok(json!({ "count": projects.len(), "projects": projects }))
}

pub(super) const PROJECT_CREATE: Tool = Tool {
    name: "project_create",
    description: "Create a project. Names are unique, ignoring case; creating one that exists is an error, so look at projects_list first. The color is chosen for you unless you give one. Create projects when the user asks for one or agrees to it. Example: {\"name\": \"Website relaunch\"}",
    read_only: false,
    schema: || {
        schema(
            vec![
                ("name", text("Name of the project.")),
                ("color", text("Color as #rrggbb. Optional.")),
            ],
            &["name"],
        )
    },
    run: project_create,
};

fn project_create(ctx: &Ctx, args: &Args) -> ToolResult {
    let name = req_str(args, "name")?;
    let color = str_arg(args, "color")?;
    let p = ctx.db()?.project_create(name, color, ctx.now)?;
    Ok(json!({ "project": project_json(&p) }))
}

pub(super) const PROJECT_UPDATE: Tool = Tool {
    name: "project_update",
    description: "Rename a project, change its color, or archive or restore it. Archiving hides a finished project from pickers and keeps its entries and rules. Only the arguments you give change. Example: {\"project\": \"Website\", \"name\": \"Website relaunch\", \"archived\": false}",
    read_only: false,
    schema: || {
        schema(
            vec![
                ("project", project("The project to change, by name or id.")),
                ("name", text("New name.")),
                ("color", text("New color as #rrggbb.")),
                (
                    "archived",
                    boolean("true archives the project, false restores it."),
                ),
            ],
            &["project"],
        )
    },
    run: project_update,
};

fn project_update(ctx: &Ctx, args: &Args) -> ToolResult {
    let Some(which) = arg(args, "project") else {
        return fail("\"project\" is required");
    };
    let patch = ProjectPatch {
        name: str_arg(args, "name")?.map(str::to_string),
        color: str_arg(args, "color")?.map(str::to_string),
        archived: bool_arg(args, "archived")?,
        ..Default::default()
    };
    if patch == ProjectPatch::default() {
        return fail("nothing to change: give name, color or archived");
    }
    let db = ctx.db()?;
    let id = Projects::load(&db)?.find(which)?.id;
    let p = db.project_update(id, &patch)?;
    Ok(json!({ "project": project_json(&p) }))
}

// ---------------------------------------------------------------------------------------------

const TITLES_OFF: &str = "Rules on window titles are not listed because window titles are not shared with agents. The user can turn that on in Endroll's settings.";

/// Whether an agent may see a rule.
///
/// Title rules hold text from window titles, and website rules count as such: both stay hidden
/// while titles are not shared, and a rule that names an excluded website stays hidden too.
/// Application rules whose text names an application that is excluded now stay hidden too, so
/// the rule list never names an excluded application.
fn visible(rule: &Rule, settings: &Settings) -> bool {
    match rule.field {
        RuleField::Title => settings.agent_window_titles,
        RuleField::Site => {
            settings.agent_window_titles && !Exclusions::from(settings).covers_site(&rule.pattern)
        }
        RuleField::App => {
            let pattern = rule.pattern.trim().to_lowercase();
            !settings
                .excluded_apps
                .iter()
                .any(|app| app.contains(&pattern))
        }
    }
}

fn rule_json(r: &Rule, projects: &Projects) -> Value {
    json!({
        "id": r.id,
        "project": projects.name(Some(r.project_id)),
        "project_id": r.project_id,
        "field": match r.field {
            RuleField::App => "app",
            RuleField::Title => "title",
            RuleField::Site => "site",
        },
        "pattern": r.pattern,
        "priority": r.priority,
        "enabled": r.enabled,
        "from_ts": r.from_ts,
        "from": r.from_ts.map(timefmt::local_rfc3339),
        "source": r.source,
    })
}

pub(super) const RULES_LIST: Tool = Tool {
    name: "rules_list",
    description: "List the rules that assign recorded activity to projects, in the order they are tried. A rule matches when its pattern is part of the application's name (field \"app\") or of the window title (field \"title\"), ignoring case, or when it is the website or a domain above it (field \"site\"); the first enabled match decides. A rule with a \"from\" time applies only to activity from then on, and \"source\" says who made it (user, app_ai or agent). Rules drive activity_summary by project and suggest_entries. Rules on window titles and websites are listed only when the user shares window titles with agents. Example: {}",
    read_only: true,
    schema: || schema(vec![], &[]),
    run: rules_list,
};

fn rules_list(ctx: &Ctx, _args: &Args) -> ToolResult {
    let settings = ctx.settings();
    let db = ctx.db()?;
    let projects = Projects::load(&db)?;
    let rules: Vec<Value> = db
        .rules()?
        .iter()
        .filter(|r| visible(r, &settings))
        .map(|r| rule_json(r, &projects))
        .collect();
    let mut out = obj(json!({ "count": rules.len(), "rules": rules }));
    if !settings.agent_window_titles {
        out.insert("note".into(), json!(TITLES_OFF));
    }
    Ok(Value::Object(out))
}

pub(super) const RULE_CREATE: Tool = Tool {
    name: "rule_create",
    description: "Create a rule that assigns recorded activity to a project: when the pattern is part of the application's name (field \"app\", the default: executable name like code.exe or display name) or of the window title (field \"title\"), ignoring case, or when it is the website of a browser period or a domain above it (field \"site\"). Lower priority numbers are tried first. Title and site rules can be created only when the user shares window titles with agents. Create rules when the user asks for them. Example: {\"project\": \"Endroll\", \"field\": \"app\", \"pattern\": \"code.exe\"}",
    read_only: false,
    schema: || {
        schema(
            vec![
                (
                    "project",
                    project("The project matching activity belongs to, by name or id."),
                ),
                (
                    "field",
                    json!({
                        "type": "string",
                        "enum": ["app", "title", "site"],
                        "description": "What the pattern is compared with: \"app\" (default), \"title\" or \"site\" (a host like youtube.com).",
                    }),
                ),
                ("pattern", text("Text to find, ignoring case. Not empty.")),
                ("priority", integer("Lower is tried first. Default 0.")),
                (
                    "enabled",
                    boolean("Whether the rule takes part in matching. Default true."),
                ),
            ],
            &["project", "pattern"],
        )
    },
    run: rule_create,
};

fn rule_create(ctx: &Ctx, args: &Args) -> ToolResult {
    let settings = ctx.settings();
    let field = match str_arg(args, "field")?
        .map(|f| f.trim().to_lowercase())
        .as_deref()
    {
        None | Some("app") => RuleField::App,
        Some("title") => RuleField::Title,
        Some("site") => RuleField::Site,
        Some(other) => {
            return fail(format!(
                "\"field\" must be \"app\", \"title\" or \"site\", not \"{other}\""
            ));
        }
    };
    if field != RuleField::App && !settings.agent_window_titles {
        return fail(
            "rules on window titles and websites cannot be created because window titles are not shared with agents; the user can turn that on in Endroll's settings, or use field \"app\"",
        );
    }
    let pattern = req_str(args, "pattern")?.to_string();
    let Some(which) = arg(args, "project") else {
        return fail("\"project\" is required");
    };
    let db = ctx.db()?;
    let projects = Projects::load(&db)?;
    let project_id = projects.find(which)?.id;
    let rule = db.rule_create(&NewRule {
        project_id,
        field,
        pattern,
        priority: int_arg(args, "priority")?.unwrap_or(0),
        enabled: bool_arg(args, "enabled")?.unwrap_or(true),
    })?;
    Ok(json!({ "rule": rule_json(&rule, &projects) }))
}

pub(super) const RULE_DELETE: Tool = Tool {
    name: "rule_delete",
    description: "Delete one rule by id. Activity it matched is no longer assigned to its project; entries are not touched. Find the id with rules_list. Example: {\"id\": 3}",
    read_only: false,
    schema: || {
        schema(
            vec![("id", integer("Id of the rule, from rules_list."))],
            &["id"],
        )
    },
    run: rule_delete,
};

fn rule_delete(ctx: &Ctx, args: &Args) -> ToolResult {
    let id = req_int(args, "id")?;
    if ctx.db()?.rule_delete(id)? {
        // Only the id: the rule itself may be one the agent cannot see.
        Ok(json!({ "deleted": true, "id": id }))
    } else {
        fail(format!("no rule with id {id}"))
    }
}

#[cfg(test)]
mod tests {
    use super::super::testkit::Home;
    use super::*;

    #[test]
    fn projects_are_created_listed_renamed_and_archived() {
        let home = Home::new();
        let made = home
            .call("project_create", json!({ "name": "Website" }))
            .unwrap();
        assert_eq!(made["project"]["name"], "Website");
        assert!(made["project"]["color"].as_str().unwrap().starts_with('#'));
        assert_eq!(made["project"]["created_ts"], home.now);
        home.call(
            "project_create",
            json!({ "name": "Endroll", "color": "#112233" }),
        )
        .unwrap();

        let err = home
            .call("project_create", json!({ "name": "website" }))
            .unwrap_err();
        assert!(!err.0.is_empty());
        let err = home.call("project_create", json!({})).unwrap_err();
        assert!(err.0.contains("\"name\" is required"), "{err}");

        let changed = home
            .call(
                "project_update",
                json!({ "project": "website", "name": "Relaunch", "archived": true }),
            )
            .unwrap();
        assert_eq!(changed["project"]["name"], "Relaunch");
        assert_eq!(changed["project"]["archived"], true);

        let open = home.call("projects_list", json!({})).unwrap();
        assert_eq!(open["count"], 1);
        assert_eq!(open["projects"][0]["name"], "Endroll");
        assert_eq!(open["projects"][0]["color"], "#112233");
        let all = home
            .call("projects_list", json!({ "include_archived": true }))
            .unwrap();
        assert_eq!(all["count"], 2);

        let err = home
            .call("project_update", json!({ "project": "Nope", "name": "x" }))
            .unwrap_err();
        assert!(
            err.0.contains("Nope") && err.0.contains("existing projects"),
            "{err}"
        );
        let err = home
            .call("project_update", json!({ "project": "Endroll" }))
            .unwrap_err();
        assert!(err.0.contains("nothing to change"), "{err}");
    }

    #[test]
    fn rules_are_created_listed_in_order_and_deleted() {
        let home = Home::new();
        home.call("project_create", json!({ "name": "Endroll" }))
            .unwrap();
        let late = home
            .call(
                "rule_create",
                json!({ "project": "Endroll", "pattern": "code.exe", "priority": 5 }),
            )
            .unwrap();
        assert_eq!(late["rule"]["field"], "app");
        assert_eq!(late["rule"]["project"], "Endroll");
        assert_eq!(late["rule"]["enabled"], true);
        home.call(
            "rule_create",
            json!({ "project": "Endroll", "field": "app", "pattern": "terminal", "enabled": false }),
        )
        .unwrap();

        let list = home.call("rules_list", json!({})).unwrap();
        assert_eq!(list["count"], 2);
        assert_eq!(list["rules"][0]["pattern"], "terminal");
        assert_eq!(list["rules"][0]["enabled"], false);
        assert_eq!(list["rules"][1]["priority"], 5);

        let id = late["rule"]["id"].as_i64().unwrap();
        assert_eq!(
            home.call("rule_delete", json!({ "id": id })).unwrap(),
            json!({ "deleted": true, "id": id })
        );
        let err = home.call("rule_delete", json!({ "id": id })).unwrap_err();
        assert_eq!(err.0, format!("no rule with id {id}"));

        let err = home
            .call("rule_create", json!({ "project": "Nope", "pattern": "x" }))
            .unwrap_err();
        assert!(err.0.contains("no project named"), "{err}");
        let err = home
            .call(
                "rule_create",
                json!({ "project": "Endroll", "pattern": " " }),
            )
            .unwrap_err();
        assert!(!err.0.is_empty());
        let err = home
            .call(
                "rule_create",
                json!({ "project": "Endroll", "pattern": "x", "field": "url" }),
            )
            .unwrap_err();
        assert!(err.0.contains("\"app\", \"title\" or \"site\""), "{err}");
    }

    #[test]
    fn title_rules_are_hidden_and_not_creatable_while_titles_are_not_shared() {
        let home = Home::new();
        let db = home.db();
        let p = db.project_create("Endroll", None, home.now).unwrap();
        db.rule_create(&NewRule {
            project_id: p.id,
            field: RuleField::Title,
            pattern: "Quarterly figures".into(),
            priority: 0,
            enabled: true,
        })
        .unwrap();
        home.call(
            "rule_create",
            json!({ "project": "Endroll", "pattern": "code" }),
        )
        .unwrap();

        let list = home.call("rules_list", json!({})).unwrap();
        assert_eq!(list["count"], 1);
        assert_eq!(list["rules"][0]["field"], "app");
        assert!(list["note"].as_str().unwrap().contains("not shared"));
        assert!(!list.to_string().contains("Quarterly"), "{list}");

        let err = home
            .call(
                "rule_create",
                json!({ "project": "Endroll", "field": "title", "pattern": "invoice" }),
            )
            .unwrap_err();
        assert!(err.0.contains("not shared with agents"), "{err}");
        assert_eq!(db.rules().unwrap().len(), 2);

        // Turned on: read at the next call, without a restart.
        home.settings(|s| s.agent_window_titles = true);
        let list = home.call("rules_list", json!({})).unwrap();
        assert_eq!(list["count"], 2);
        assert!(list.get("note").is_none());
        assert!(list.to_string().contains("Quarterly figures"));
        let made = home
            .call(
                "rule_create",
                json!({ "project": "Endroll", "field": "title", "pattern": "invoice" }),
            )
            .unwrap();
        assert_eq!(made["rule"]["field"], "title");
    }

    #[test]
    fn a_rule_that_names_an_excluded_application_is_not_listed() {
        let home = Home::new();
        home.call("project_create", json!({ "name": "Private" }))
            .unwrap();
        home.call(
            "rule_create",
            json!({ "project": "Private", "pattern": "KeePass" }),
        )
        .unwrap();
        home.call(
            "rule_create",
            json!({ "project": "Private", "pattern": "code" }),
        )
        .unwrap();
        home.settings(|s| s.excluded_apps = vec!["keepass.exe".into()]);
        let list = home.call("rules_list", json!({})).unwrap();
        assert_eq!(list["count"], 1);
        assert!(
            !list.to_string().to_lowercase().contains("keepass"),
            "{list}"
        );
    }
}
