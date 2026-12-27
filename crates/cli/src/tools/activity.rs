//! What the recorder saw: time per application, window or project, the periods in order, and
//! suggested entries. Everything here passes the redaction of `end-time` with the switches read
//! from the settings at the moment of the call.

use std::collections::BTreeMap;

use end_time::{
    ActivityGroup, EXCLUDED_APP, Exclusions, Span, SuggestOptions, TimeDb, USER, redact,
    redact_suggestions, redact_totals,
};
use serde_json::{Map, Value, json};

use super::{
    Args, Ctx, Projects, Tool, ToolError, ToolResult, agent_prop, fail, int_arg, integer,
    keep_last, limit_arg, limit_prop, owner_arg, put_duration, put_time, range_arg, range_json,
    range_props, schema, str_arg, text,
};
use crate::timefmt::Range;

const TITLES_OFF: &str = "Window titles are not shared with agents, so the time is grouped by application instead of by window. The user can turn that on in Endroll's settings.";
const SITES_OFF: &str = "Websites count as window titles, which are not shared with agents, so the time is grouped by application instead of by website. The user can turn that on in Endroll's settings.";
/// The group of periods that name no website.
const NO_WEBSITE: &str = "(no website)";

pub(super) const ACTIVITY_SUMMARY: Tool = Tool {
    name: "activity_summary",
    description: "Sum up recorded computer activity for a range: how long each application (group_by \"app\", the default), each window (\"window\": application plus title), each website (\"site\": host name; time outside a website is one \"(no website)\" group) or each project the rules assign (\"project\") was in front, longest first. This is what the recorder observed, whether or not time was logged; for logged time use report. Window titles and websites are included only when the user shares window titles with agents; otherwise \"window\" and \"site\" are answered per application, with a note. \"break\" is the part of the total in projects that are breaks, \"passive\" the part of the rest without input (a video, a call). Applications the user excluded appear as one unnamed \"(excluded)\" total. Arguments: range or from/to (default today), group_by, limit. Example: {\"range\": \"yesterday\", \"group_by\": \"project\"}",
    read_only: true,
    schema: || {
        let mut props = range_props();
        props.push((
            "group_by",
            json!({
                "type": "string",
                "enum": ["app", "window", "site", "project"],
                "description": "\"app\" (default), \"window\" (application and window title), \"site\" (website) or \"project\" (as the rules assign).",
            }),
        ));
        props.push(limit_prop("groups (the longest are kept)"));
        schema(props, &[])
    },
    run: activity_summary,
};

/// The periods of a range, each redacted by itself but with titles kept.
///
/// Each period is redacted on its own (merging periods would move the start that assignments and
/// rule start times look at) before it is sorted, so the time of an application that is
/// excluded now counts under no project, like the unnamed periods the recorder writes itself.
/// Titles stay in for the matching whatever the title switch says: the result names only
/// projects, and without the titles the user's own title rules would silently stop counting.
fn own_periods(db: &TimeDb, range: Range, excluded: &Exclusions) -> Result<Vec<Span>, ToolError> {
    Ok(db
        .spans_between(range.from, range.to)?
        .into_iter()
        .flat_map(|s| redact(vec![s], true, excluded))
        .collect())
}

/// Time per project as the sorter decides, longest first.
fn project_totals(
    db: &TimeDb,
    range: Range,
    excluded: &Exclusions,
) -> Result<Vec<(Option<i64>, i64)>, ToolError> {
    let sorter = db.sorter()?;
    let spans = own_periods(db, range, excluded)?;
    let mut sums: BTreeMap<Option<i64>, i64> = BTreeMap::new();
    for s in spans {
        let (start, end) = (s.start_ts.max(range.from), s.end_ts.min(range.to));
        if end > start {
            let project = sorter.project_of(&s);
            *sums.entry(project).or_default() += end - start;
        }
    }
    let mut totals: Vec<(Option<i64>, i64)> = sums.into_iter().collect();
    totals.sort_by_key(|t| std::cmp::Reverse(t.1));
    Ok(totals)
}

/// Time in projects that are breaks, and of the rest the time without input.
fn break_and_passive(
    db: &TimeDb,
    range: Range,
    excluded: &Exclusions,
) -> Result<(i64, i64), ToolError> {
    let sorter = db.sorter()?;
    let breaks: Vec<i64> = db
        .projects(true)?
        .into_iter()
        .filter(|p| p.is_break)
        .map(|p| p.id)
        .collect();
    let (mut in_breaks, mut passive) = (0, 0);
    for s in own_periods(db, range, excluded)? {
        let ms = (s.end_ts.min(range.to) - s.start_ts.max(range.from)).max(0);
        if sorter.project_of(&s).is_some_and(|p| breaks.contains(&p)) {
            in_breaks += ms;
        } else if s.passive {
            passive += ms;
        }
    }
    Ok((in_breaks, passive))
}

fn activity_summary(ctx: &Ctx, args: &Args) -> ToolResult {
    let settings = ctx.settings();
    let range = range_arg(ctx, args)?;
    let limit = limit_arg(args)?;
    let wanted = str_arg(args, "group_by")?
        .unwrap_or("app")
        .trim()
        .to_lowercase();
    let titles = settings.agent_window_titles;
    let excluded = Exclusions::from(&settings);
    let mut note = None;
    let group = match wanted.as_str() {
        "app" => "app",
        "window" if titles => "window",
        "window" => {
            note = Some(TITLES_OFF);
            "app"
        }
        "site" if titles => "site",
        "site" => {
            note = Some(SITES_OFF);
            "app"
        }
        "project" => "project",
        other => {
            return fail(format!(
                "\"group_by\" must be \"app\", \"window\", \"site\" or \"project\", not \"{other}\""
            ));
        }
    };

    let mut items: Vec<Value> = Vec::new();
    let mut total_ms = 0;
    if group == "project" {
        let projects = Projects::load(&ctx.db()?)?;
        for (project_id, ms) in project_totals(&ctx.db()?, range, &excluded)? {
            total_ms += ms;
            let mut item = Map::new();
            item.insert("project".into(), projects.name(project_id));
            item.insert("project_id".into(), json!(project_id));
            put_duration(&mut item, "duration", ms);
            items.push(Value::Object(item));
        }
    } else {
        let by = match group {
            "window" => ActivityGroup::Title,
            "site" => ActivityGroup::Site,
            _ => ActivityGroup::App,
        };
        let totals = ctx
            .db()?
            .activity_summary_excluding(range.from, range.to, by, &excluded)?;
        for t in redact_totals(totals, titles, &excluded) {
            total_ms += t.ms;
            let mut item = Map::new();
            if group == "site" {
                let site = match t.site.as_str() {
                    _ if t.app == EXCLUDED_APP => EXCLUDED_APP,
                    "" => NO_WEBSITE,
                    site => site,
                };
                item.insert("site".into(), json!(site));
            } else {
                item.insert("app".into(), json!(t.app));
                item.insert("app_name".into(), json!(t.app_name));
            }
            if group == "window" {
                // The label of a window total is its title; an unnamed total has none.
                let title = if t.app == EXCLUDED_APP {
                    ""
                } else {
                    t.label.as_str()
                };
                item.insert("title".into(), json!(title));
            }
            put_duration(&mut item, "duration", t.ms);
            items.push(Value::Object(item));
        }
    }
    let count = items.len();
    let truncated = count > limit;
    items.truncate(limit);

    let mut out = range_json(range);
    out.insert("group_by".into(), json!(group));
    put_duration(&mut out, "total", total_ms);
    let (in_breaks, passive) = break_and_passive(&ctx.db()?, range, &excluded)?;
    put_duration(&mut out, "break", in_breaks);
    put_duration(&mut out, "passive", passive);
    out.insert("count".into(), json!(count));
    out.insert("truncated".into(), json!(truncated));
    out.insert("items".into(), json!(items));
    if let Some(note) = note {
        out.insert("note".into(), json!(note));
    }
    Ok(Value::Object(out))
}

// ---------------------------------------------------------------------------------------------

const DEFAULT_MIN_MS: i64 = 60_000;

pub(super) const ACTIVITY_TIMELINE: Tool = Tool {
    name: "activity_timeline",
    description: "List the recorded activity periods of a range in order: which application was in front from when to when. Use it to reconstruct what happened in a stretch of time, for example before proposing entries. Short periods are left out (min_ms, default one minute). Window titles, and the website of browser periods, are included only when the user shares window titles with agents; applications the user excluded appear as unnamed \"(excluded)\" periods. Gaps are time away from the computer. Arguments: range or from/to (default today), min_ms, limit. Example: {\"from\": \"2026-12-10T09:00\", \"to\": \"2026-12-10T12:00\", \"min_ms\": 300000}",
    read_only: true,
    schema: || {
        let mut props = range_props();
        props.push((
            "min_ms",
            integer("Leave out periods shorter than this many milliseconds. Default 60000; 0 keeps all."),
        ));
        props.push(limit_prop("periods (the most recent are kept)"));
        schema(props, &[])
    },
    run: activity_timeline,
};

fn activity_timeline(ctx: &Ctx, args: &Args) -> ToolResult {
    let settings = ctx.settings();
    let range = range_arg(ctx, args)?;
    let limit = limit_arg(args)?;
    let min_ms = int_arg(args, "min_ms")?.unwrap_or(DEFAULT_MIN_MS);
    if min_ms < 0 {
        return fail("\"min_ms\" must not be negative");
    }
    let titles = settings.agent_window_titles;
    let spans = ctx.db()?.spans_between(range.from, range.to)?;
    // Redact first: periods that differ only in their title become one, and count as one
    // against `min_ms`.
    let periods: Vec<Value> = redact(spans, titles, &Exclusions::from(&settings))
        .iter()
        .filter_map(|s| {
            let (start, end) = (s.start_ts.max(range.from), s.end_ts.min(range.to));
            if end <= start || end - start < min_ms {
                return None;
            }
            let mut p = Map::new();
            put_time(&mut p, "start", start);
            put_time(&mut p, "end", end);
            put_duration(&mut p, "duration", end - start);
            p.insert("app".into(), json!(s.app));
            p.insert("app_name".into(), json!(s.app_name));
            if titles {
                p.insert("title".into(), json!(s.title));
                let site = (!s.site.is_empty()).then_some(&s.site);
                p.insert("site".into(), json!(site));
            }
            Some(Value::Object(p))
        })
        .collect();
    let count = periods.len();
    let (periods, truncated) = keep_last(periods, limit);

    let mut out = range_json(range);
    out.insert("titles".into(), json!(titles));
    out.insert("min_ms".into(), json!(min_ms));
    out.insert("count".into(), json!(count));
    out.insert("truncated".into(), json!(truncated));
    out.insert("periods".into(), json!(periods));
    Ok(Value::Object(out))
}

// ---------------------------------------------------------------------------------------------

pub(super) const SUGGEST_ENTRIES: Tool = Tool {
    name: "suggest_entries",
    description: "Suggest time entries from recorded activity: stretches that the rules assign to a project, merged across short gaps, minus time the owner's entries already cover. Nothing is saved: show the suggestions to the user and, for those they accept, call entry_add with owner \"user\" and the suggested start, end and project. Without rules there are no suggestions (see rules_list). Arguments: range or from/to (default today), min_ms (least activity, default five minutes), merge_gap_ms (default five minutes), owner. Example: {\"range\": \"yesterday\"}",
    read_only: true,
    schema: || {
        let mut props = range_props();
        props.push((
            "min_ms",
            integer("Leave out suggestions with less activity than this many milliseconds. Default 300000."),
        ));
        props.push((
            "merge_gap_ms",
            integer("Periods of one project no further apart than this become one suggestion. Default 300000."),
        ));
        props.push((
            "owner",
            text("Whose entries count as already covered: \"user\" (default) or \"self\"."),
        ));
        props.push(limit_prop("suggestions (the most recent are kept)"));
        props.push(agent_prop());
        schema(props, &[])
    },
    run: suggest_entries,
};

fn suggest_entries(ctx: &Ctx, args: &Args) -> ToolResult {
    let settings = ctx.settings();
    let range = range_arg(ctx, args)?;
    let limit = limit_arg(args)?;
    let defaults = SuggestOptions::default();
    let opts = SuggestOptions {
        merge_gap_ms: int_arg(args, "merge_gap_ms")?.unwrap_or(defaults.merge_gap_ms),
        min_ms: int_arg(args, "min_ms")?.unwrap_or(defaults.min_ms),
        owner: owner_arg(ctx, args, Some(USER))?,
    };
    if opts.merge_gap_ms < 0 || opts.min_ms < 0 {
        return fail("\"min_ms\" and \"merge_gap_ms\" must not be negative");
    }
    let db = ctx.db()?;
    let projects = Projects::load(&db)?;
    let excluded = Exclusions::from(&settings);
    let mut suggestions = redact_suggestions(
        db.suggest_excluding(range.from, range.to, ctx.now, &opts, &excluded)?,
        &excluded,
    );
    // `end-time` builds suggestions from the periods as recorded. One that rests only on
    // applications that are excluded now would tell that such an application was in use for a
    // project, so it is dropped; in a mixed one the application stays unnamed.
    suggestions.retain(|s| s.apps.iter().any(|app| app != EXCLUDED_APP));
    let count = suggestions.len();
    let (suggestions, truncated) = keep_last(suggestions, limit);
    let suggestions: Vec<Value> = suggestions
        .iter()
        .map(|s| {
            let mut out = Map::new();
            put_time(&mut out, "start", s.start_ts);
            put_time(&mut out, "end", s.end_ts);
            put_duration(&mut out, "duration", s.end_ts - s.start_ts);
            put_duration(&mut out, "active", s.active_ms);
            out.insert("project".into(), projects.name(Some(s.project_id)));
            out.insert("project_id".into(), json!(s.project_id));
            out.insert("apps".into(), json!(s.apps));
            Value::Object(out)
        })
        .collect();

    let mut out = range_json(range);
    out.insert("owner".into(), json!(opts.owner));
    out.insert("count".into(), json!(count));
    out.insert("truncated".into(), json!(truncated));
    out.insert("suggestions".into(), json!(suggestions));
    Ok(Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::super::testkit::{HOUR, Home, MIN};
    use super::*;
    use end_time::{NewRule, RuleField};

    /// A morning: an hour of code in two windows, half an hour in a password manager, twenty
    /// minutes of browsing, and a few seconds in a file manager.
    fn morning() -> Home {
        let home = Home::new();
        home.span(
            -4 * HOUR,
            -4 * HOUR + 40 * MIN,
            "code.exe",
            "Code",
            "main.rs - endroll",
        );
        home.span(
            -4 * HOUR + 40 * MIN,
            -3 * HOUR,
            "code.exe",
            "Code",
            "Quarterly figures.md",
        );
        home.span(
            -3 * HOUR,
            -3 * HOUR + 30 * MIN,
            "keepass.exe",
            "KeePass",
            "Vault - KeePass",
        );
        home.span(
            -3 * HOUR + 30 * MIN,
            -3 * HOUR + 50 * MIN,
            "firefox.exe",
            "Firefox",
            "News",
        );
        home.span(
            -3 * HOUR + 50 * MIN,
            -3 * HOUR + 50 * MIN + 5000,
            "explorer.exe",
            "Explorer",
            "Downloads",
        );
        home
    }

    fn rule(home: &Home, project: &str, field: RuleField, pattern: &str) {
        let db = home.db();
        let id = match db
            .projects(true)
            .unwrap()
            .into_iter()
            .find(|p| p.name == project)
        {
            Some(p) => p.id,
            None => db.project_create(project, None, home.now).unwrap().id,
        };
        db.rule_create(&NewRule {
            project_id: id,
            field,
            pattern: pattern.into(),
            priority: 0,
            enabled: true,
        })
        .unwrap();
    }

    #[test]
    fn the_summary_adds_up_time_per_application_longest_first() {
        let home = morning();
        let s = home.call("activity_summary", json!({})).unwrap();
        assert_eq!(s["group_by"], "app");
        assert_eq!(s["count"], 4);
        assert_eq!(s["total_ms"], 110 * MIN + 5000);
        assert_eq!(s["items"][0]["app"], "code.exe");
        assert_eq!(s["items"][0]["app_name"], "Code");
        assert_eq!(s["items"][0]["duration_ms"], HOUR);
        assert_eq!(s["items"][0]["duration"], "1 h 00 min");
        assert_eq!(s["items"][1]["app"], "keepass.exe");
        assert!(s["items"][0].get("title").is_none());

        let cut = home
            .call("activity_summary", json!({ "limit": 2 }))
            .unwrap();
        assert_eq!(cut["truncated"], true);
        assert_eq!(cut["items"].as_array().unwrap().len(), 2);
        assert_eq!(cut["total_ms"], 110 * MIN + 5000);

        // Clipped to the asked range.
        let part = home
            .call(
                "activity_summary",
                json!({ "from": home.now - 4 * HOUR, "to": home.now - 4 * HOUR + 10 * MIN }),
            )
            .unwrap();
        assert_eq!(part["total_ms"], 10 * MIN);

        let err = home
            .call("activity_summary", json!({ "group_by": "url" }))
            .unwrap_err();
        assert!(err.0.contains("\"window\""), "{err}");
    }

    #[test]
    fn titles_are_absent_until_the_user_shares_them() {
        let home = morning();
        let by_window = home
            .call("activity_summary", json!({ "group_by": "window" }))
            .unwrap();
        // Answered per application, and it says so.
        assert_eq!(by_window["group_by"], "app");
        assert!(by_window["note"].as_str().unwrap().contains("not shared"));
        assert_eq!(by_window["items"][0]["duration_ms"], HOUR);
        let timeline = home.call("activity_timeline", json!({})).unwrap();
        assert_eq!(timeline["titles"], false);
        // The two code windows are one period now.
        assert_eq!(timeline["periods"][0]["duration_ms"], HOUR);
        for result in [&by_window, &timeline] {
            let text = result.to_string();
            for secret in ["main.rs", "Quarterly", "Vault", "News", "\"title\""] {
                assert!(!text.contains(secret), "{secret} in {text}");
            }
        }

        home.settings(|s| s.agent_window_titles = true);
        let by_window = home
            .call("activity_summary", json!({ "group_by": "window" }))
            .unwrap();
        assert_eq!(by_window["group_by"], "window");
        assert!(by_window.get("note").is_none());
        assert_eq!(by_window["count"], 5);
        assert_eq!(by_window["items"][0]["title"], "main.rs - endroll");
        assert_eq!(by_window["items"][0]["app"], "code.exe");
        let timeline = home.call("activity_timeline", json!({})).unwrap();
        assert_eq!(timeline["titles"], true);
        assert_eq!(timeline["periods"][1]["title"], "Quarterly figures.md");
    }

    #[test]
    fn an_excluded_application_is_never_named() {
        let home = morning();
        home.settings(|s| {
            s.agent_window_titles = true;
            s.excluded_apps = vec!["keepass.exe".into()];
        });
        rule(&home, "Admin", RuleField::App, "keepass");
        rule(&home, "Endroll", RuleField::App, "code.exe");

        let apps = home.call("activity_summary", json!({})).unwrap();
        let windows = home
            .call("activity_summary", json!({ "group_by": "window" }))
            .unwrap();
        let by_project = home
            .call("activity_summary", json!({ "group_by": "project" }))
            .unwrap();
        let timeline = home.call("activity_timeline", json!({})).unwrap();
        let suggestions = home.call("suggest_entries", json!({})).unwrap();
        let rules = home.call("rules_list", json!({})).unwrap();
        let status = home.call("status", json!({})).unwrap();
        for result in [
            &apps,
            &windows,
            &by_project,
            &timeline,
            &suggestions,
            &rules,
            &status,
        ] {
            let text = result.to_string().to_lowercase();
            assert!(
                !text.contains("keepass") && !text.contains("vault"),
                "{text}"
            );
        }
        // The time is still there, unnamed.
        assert_eq!(apps["items"][1]["app"], "(excluded)");
        assert_eq!(apps["items"][1]["app_name"], "Excluded");
        assert_eq!(apps["items"][1]["duration_ms"], 30 * MIN);
        assert_eq!(windows["items"][1]["app"], "(excluded)");
        assert_eq!(windows["items"][1]["title"], "");
        assert_eq!(timeline["periods"][2]["app"], "(excluded)");
        assert_eq!(timeline["periods"][2]["title"], "");
        // Excluded later: its time no longer counts for the project its rule names.
        assert_eq!(by_project["items"][0]["project"], "Endroll");
        assert_eq!(by_project["items"][0]["duration_ms"], HOUR);
        assert_eq!(by_project["items"][1]["project"], Value::Null);
        assert_eq!(by_project["items"][1]["duration_ms"], 50 * MIN + 5000);
        assert_eq!(by_project["count"], 2);
        // And no suggestion rests on it.
        assert_eq!(suggestions["count"], 1);
        assert_eq!(suggestions["suggestions"][0]["project"], "Endroll");
    }

    #[test]
    fn project_grouping_follows_the_rules_also_title_rules_while_titles_are_hidden() {
        let home = morning();
        rule(&home, "Endroll", RuleField::Title, "endroll");
        rule(&home, "Reading", RuleField::App, "firefox");
        let s = home
            .call("activity_summary", json!({ "group_by": "project" }))
            .unwrap();
        assert_eq!(s["group_by"], "project");
        assert_eq!(s["items"][0]["project"], Value::Null);
        assert_eq!(s["items"][0]["duration_ms"], 50 * MIN + 5000);
        assert_eq!(s["items"][1]["project"], "Endroll");
        assert_eq!(s["items"][1]["duration_ms"], 40 * MIN);
        assert_eq!(s["items"][2]["project"], "Reading");
        assert_eq!(s["total_ms"], 110 * MIN + 5000);
        let text = s.to_string();
        assert!(
            !text.contains("main.rs") && !text.contains("code.exe"),
            "{text}"
        );
    }

    #[test]
    fn the_timeline_lists_periods_in_order_without_the_short_ones() {
        let home = morning();
        home.settings(|s| s.agent_window_titles = true);
        let t = home.call("activity_timeline", json!({})).unwrap();
        assert_eq!(t["min_ms"], 60_000);
        assert_eq!(t["count"], 4);
        let first = &t["periods"][0];
        assert_eq!(first["app"], "code.exe");
        assert_eq!(first["start_ts"], home.now - 4 * HOUR);
        assert!(
            first["start"]
                .as_str()
                .unwrap()
                .starts_with("2026-06-17T08:00:00")
        );
        assert_eq!(first["duration"], "40 min");
        assert_eq!(t["periods"][3]["app"], "firefox.exe");

        let all = home
            .call("activity_timeline", json!({ "min_ms": 0 }))
            .unwrap();
        assert_eq!(all["count"], 5);
        let cut = home
            .call("activity_timeline", json!({ "limit": 1 }))
            .unwrap();
        assert_eq!(cut["truncated"], true);
        assert_eq!(cut["periods"][0]["app"], "firefox.exe");

        // Clipped to the range.
        let part = home
            .call(
                "activity_timeline",
                json!({ "from": home.now - 4 * HOUR + 30 * MIN, "to": home.now - 3 * HOUR - 10 * MIN }),
            )
            .unwrap();
        assert_eq!(part["periods"][0]["duration_ms"], 10 * MIN);
        assert_eq!(part["periods"][1]["duration_ms"], 10 * MIN);

        let err = home
            .call("activity_timeline", json!({ "min_ms": -1 }))
            .unwrap_err();
        assert!(err.0.contains("min_ms"), "{err}");
        let err = home
            .call("activity_timeline", json!({ "min_ms": "long" }))
            .unwrap_err();
        assert!(err.0.contains("whole number"), "{err}");
    }

    #[test]
    fn suggestions_come_from_rules_and_skip_covered_time() {
        let home = morning();
        assert_eq!(home.call("suggest_entries", json!({})).unwrap()["count"], 0);
        rule(&home, "Endroll", RuleField::App, "code");
        let s = home.call("suggest_entries", json!({})).unwrap();
        assert_eq!(s["count"], 1);
        assert_eq!(s["owner"], "user");
        let one = &s["suggestions"][0];
        assert_eq!(one["project"], "Endroll");
        assert_eq!(one["start_ts"], home.now - 4 * HOUR);
        assert_eq!(one["end_ts"], home.now - 3 * HOUR);
        assert_eq!(one["active_ms"], HOUR);
        assert_eq!(one["active"], "1 h 00 min");
        assert_eq!(one["apps"], json!(["code.exe"]));

        // Accepted by adding it: then it is covered.
        home.call(
            "entry_add",
            json!({ "owner": "user", "project": "Endroll", "start": one["start_ts"], "end": one["end_ts"] }),
        )
        .unwrap();
        assert_eq!(home.call("suggest_entries", json!({})).unwrap()["count"], 0);
        // An agent's own entries are another matter.
        let own = super::super::call(
            &home.ctx_as("codex"),
            "suggest_entries",
            &json!({ "owner": "self" }),
        )
        .unwrap();
        assert_eq!(own["count"], 1);
        assert_eq!(own["owner"], "codex");

        assert_eq!(
            home.call("suggest_entries", json!({ "min_ms": 2 * HOUR }))
                .unwrap()["count"],
            0
        );
        let err = home
            .call("suggest_entries", json!({ "owner": "self" }))
            .unwrap_err();
        assert!(err.0.contains("--agent"), "{err}");
    }
}
