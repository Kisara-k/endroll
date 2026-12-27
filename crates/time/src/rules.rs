//! Rules: assign activity to a project by application or by text in the window title.

use end_core::block::is_site;
use rusqlite::{Connection, OptionalExtension, params};

#[cfg(test)]
use crate::USER;
use crate::changes::Kind;
use crate::db::TimeDb;
use crate::error::{Error, Result, invalid};
use crate::model::{NewRule, Rule, RuleField, RulePatch};
use crate::projects;
use crate::{EXCLUDED_APP, MAX_NAME_CHARS};

/// Longest rule pattern, in characters.
const MAX_PATTERN_CHARS: usize = 200;

const COLUMNS: &str = "id, project_id, field, pattern, priority, enabled, from_ts, source";

fn field_name(field: RuleField) -> &'static str {
    match field {
        RuleField::App => "app",
        RuleField::Title => "title",
        RuleField::Site => "site",
    }
}

fn row_to_rule(r: &rusqlite::Row) -> rusqlite::Result<Rule> {
    let field: String = r.get(2)?;
    Ok(Rule {
        id: r.get(0)?,
        project_id: r.get(1)?,
        field: match field.as_str() {
            "app" => RuleField::App,
            "title" => RuleField::Title,
            "site" => RuleField::Site,
            other => {
                return Err(rusqlite::Error::FromSqlConversionFailure(
                    2,
                    rusqlite::types::Type::Text,
                    format!("unknown rule field {other}").into(),
                ));
            }
        },
        pattern: r.get(3)?,
        priority: r.get(4)?,
        enabled: r.get(5)?,
        from_ts: r.get(6)?,
        source: r.get(7)?,
    })
}

fn clean_pattern(pattern: &str) -> Result<String> {
    let pattern = pattern.trim();
    if pattern.is_empty() {
        return invalid("a rule needs a text to look for");
    }
    if pattern.chars().count() > MAX_PATTERN_CHARS {
        return invalid(format!(
            "the text of a rule can have at most {MAX_PATTERN_CHARS} characters"
        ));
    }
    Ok(pattern.to_string())
}

/// The host name a rule or assignment by website holds: lower case, without scheme, `www.`, port
/// and path.
pub(crate) fn clean_site(text: &str) -> Result<String> {
    let text = text.trim().to_lowercase();
    let rest = text
        .split_once("://")
        .map_or(text.as_str(), |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit('@').next().unwrap_or_default();
    // An IPv6 address has colons of its own.
    let host = match host.find(']') {
        Some(end) => &host[..=end],
        None => host.split(':').next().unwrap_or_default(),
    };
    let host = host.trim();
    let host = host
        .strip_prefix("www.")
        .unwrap_or(host)
        .trim_end_matches('.');
    if host.is_empty() {
        return invalid("a website needs a host name, like example.com");
    }
    Ok(host.to_string())
}

/// The name of who made a rule or an assignment, trimmed.
pub(crate) fn clean_source(source: &str) -> Result<String> {
    let source = source.trim();
    if source.is_empty() || source.chars().count() > MAX_NAME_CHARS {
        return invalid(format!(
            "a name needs 1 to {MAX_NAME_CHARS} characters, to say who made this"
        ));
    }
    Ok(source.to_string())
}

fn get(conn: &Connection, id: i64) -> Result<Option<Rule>> {
    Ok(conn
        .prepare_cached(&format!("SELECT {COLUMNS} FROM rules WHERE id = ?1"))?
        .query_row(params![id], row_to_rule)
        .optional()?)
}

impl TimeDb {
    /// All rules in the order they are tried: lower priority first, then lower id.
    pub fn rules(&self) -> Result<Vec<Rule>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM rules ORDER BY priority, id"
        ))?;
        let rows = stmt.query_map([], row_to_rule)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Create a rule for all activity, made by the current actor. Its project must exist and its
    /// pattern must not be empty.
    pub fn rule_create(&self, r: &NewRule) -> Result<Rule> {
        self.rule_create_from(r, None, self.source())
    }

    /// [`TimeDb::rule_create`] with a start time (`None` means always) and the name of who
    /// makes the rule.
    pub fn rule_create_from(
        &self,
        r: &NewRule,
        from_ts: Option<i64>,
        source: &str,
    ) -> Result<Rule> {
        let source = clean_source(source)?;
        let mut pattern = clean_pattern(&r.pattern)?;
        if r.field == RuleField::Site {
            pattern = clean_site(&pattern)?;
        }
        self.journaled(|c, changes| {
            projects::must_exist(c, Some(r.project_id))?;
            c.prepare_cached(
                "INSERT INTO rules (project_id, field, pattern, priority, enabled, from_ts, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?
            .execute(params![
                r.project_id,
                field_name(r.field),
                pattern,
                r.priority,
                r.enabled,
                from_ts,
                source
            ])?;
            let id = c.last_insert_rowid();
            changes.created(Kind::Rule, id);
            get(c, id)?.ok_or(Error::NotFound)
        })
    }

    /// Change a rule. [`Error::NotFound`] for an unknown id.
    pub fn rule_update(&self, id: i64, patch: &RulePatch) -> Result<Rule> {
        let pattern = patch.pattern.as_deref().map(clean_pattern).transpose()?;
        self.journaled(|c, changes| {
            let mut r = get(c, id)?.ok_or(Error::NotFound)?;
            changes.touch(c, Kind::Rule, id)?;
            if let Some(project_id) = patch.project_id {
                projects::must_exist(c, Some(project_id))?;
                r.project_id = project_id;
            }
            if let Some(field) = patch.field {
                r.field = field;
            }
            if let Some(pattern) = pattern {
                r.pattern = pattern;
            }
            if r.field == RuleField::Site && (patch.field.is_some() || patch.pattern.is_some()) {
                r.pattern = clean_site(&r.pattern)?;
            }
            if let Some(priority) = patch.priority {
                r.priority = priority;
            }
            if let Some(enabled) = patch.enabled {
                r.enabled = enabled;
            }
            if let Some(from_ts) = patch.from_ts {
                r.from_ts = from_ts;
            }
            c.prepare_cached(
                "UPDATE rules
                 SET project_id = ?2, field = ?3, pattern = ?4, priority = ?5, enabled = ?6,
                     from_ts = ?7
                 WHERE id = ?1",
            )?
            .execute(params![
                id,
                r.project_id,
                field_name(r.field),
                r.pattern,
                r.priority,
                r.enabled,
                r.from_ts
            ])?;
            Ok(r)
        })
    }

    /// Delete a rule. Returns false when the id is unknown.
    pub fn rule_delete(&self, id: i64) -> Result<bool> {
        self.journaled(|c, changes| {
            changes.touch(c, Kind::Rule, id)?;
            let removed = c
                .prepare_cached("DELETE FROM rules WHERE id = ?1")?
                .execute(params![id])?;
            Ok(removed > 0)
        })
    }
}

/// The rule that decides for a period that starts at `start_ts`: the first enabled rule, by
/// priority and then id (whatever the order of the slice), that applies from then or earlier and
/// whose pattern is a substring, ignoring case, of the executable or display name (an `App` rule)
/// or of the title (a `Title` rule), or is the website or a domain above it (a `Site` rule). An unnamed period ([`EXCLUDED_APP`]) matches no rule.
///
/// Callers outside this crate ask the [`crate::Sorter`], which looks at assignments first.
pub(crate) fn match_activity<'a>(
    rules: &'a [Rule],
    start_ts: i64,
    app: &str,
    app_name: &str,
    title: &str,
    site: &str,
) -> Option<&'a Rule> {
    if app == EXCLUDED_APP {
        return None;
    }
    let (app, app_name, title, site) = (
        app.to_lowercase(),
        app_name.to_lowercase(),
        title.to_lowercase(),
        site.to_lowercase(),
    );
    rules
        .iter()
        .filter(|r| r.enabled && !r.pattern.is_empty())
        .filter(|r| r.from_ts.is_none_or(|from| from <= start_ts))
        .filter(|r| {
            let pattern = r.pattern.to_lowercase();
            match r.field {
                RuleField::App => app.contains(&pattern) || app_name.contains(&pattern),
                RuleField::Title => title.contains(&pattern),
                RuleField::Site => !site.is_empty() && is_site(&site, &pattern),
            }
        })
        .min_by_key(|r| (r.priority, r.id))
}

/// [`match_activity`] with one application name, for rules without a start time.
#[cfg(test)]
fn match_rule<'a>(rules: &'a [Rule], app: &str, title: &str) -> Option<&'a Rule> {
    match_activity(rules, 0, app, "", title, "")
}

#[cfg(test)]
pub(crate) mod testutil {
    use super::*;

    pub fn rule(db: &TimeDb, project: i64, field: RuleField, pattern: &str, priority: i64) -> Rule {
        db.rule_create(&NewRule {
            project_id: project,
            field,
            pattern: pattern.into(),
            priority,
            enabled: true,
        })
        .unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::rule;
    use super::*;
    use crate::db::testutil::*;

    fn mem(id: i64, field: RuleField, pattern: &str, priority: i64, enabled: bool) -> Rule {
        Rule {
            id,
            project_id: id * 10,
            field,
            pattern: pattern.into(),
            priority,
            enabled,
            from_ts: None,
            source: USER.into(),
        }
    }

    #[test]
    fn rules_are_listed_in_priority_order_then_by_id() {
        let (_d, db) = open();
        let p = db.project_create("P", None, T0).unwrap();
        let late = rule(&db, p.id, RuleField::App, "code", 5);
        let first = rule(&db, p.id, RuleField::Title, " endroll ", -1);
        let tie_a = rule(&db, p.id, RuleField::App, "a", 2);
        let tie_b = rule(&db, p.id, RuleField::App, "b", 2);
        assert_eq!(first.pattern, "endroll");
        assert_eq!(db.rules().unwrap(), vec![first, tie_a, tie_b, late]);
    }

    #[test]
    fn a_rule_needs_a_project_and_a_pattern() {
        let (_d, db) = open();
        let p = db.project_create("P", None, T0).unwrap();
        let new = |project_id: i64, pattern: &str| NewRule {
            project_id,
            field: RuleField::App,
            pattern: pattern.into(),
            priority: 0,
            enabled: true,
        };
        assert!(matches!(
            db.rule_create(&new(p.id + 1, "code")),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(
            db.rule_create(&new(p.id, "   ")),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(
            db.rule_create(&new(p.id, &"x".repeat(201))),
            Err(Error::Invalid(_))
        ));
        assert!(db.rules().unwrap().is_empty());
    }

    #[test]
    fn a_rule_is_changed_and_deleted() {
        let (_d, db) = open();
        let p = db.project_create("P", None, T0).unwrap();
        let q = db.project_create("Q", None, T0).unwrap();
        let r = rule(&db, p.id, RuleField::App, "code", 0);
        let changed = db
            .rule_update(
                r.id,
                &RulePatch {
                    project_id: Some(q.id),
                    field: Some(RuleField::Title),
                    pattern: Some("Review".into()),
                    priority: Some(3),
                    enabled: Some(false),
                    from_ts: Some(Some(T0)),
                },
            )
            .unwrap();
        assert_eq!(
            changed,
            Rule {
                id: r.id,
                project_id: q.id,
                field: RuleField::Title,
                pattern: "Review".into(),
                priority: 3,
                enabled: false,
                from_ts: Some(T0),
                source: USER.into(),
            }
        );
        assert_eq!(db.rules().unwrap(), vec![changed.clone()]);
        for bad in [
            RulePatch {
                project_id: Some(q.id + 10),
                ..Default::default()
            },
            RulePatch {
                pattern: Some(" ".into()),
                ..Default::default()
            },
        ] {
            assert!(matches!(db.rule_update(r.id, &bad), Err(Error::Invalid(_))));
        }
        assert_eq!(db.rules().unwrap(), vec![changed]);
        assert!(matches!(
            db.rule_update(r.id + 10, &RulePatch::default()),
            Err(Error::NotFound)
        ));
        assert!(db.rule_delete(r.id).unwrap());
        assert!(!db.rule_delete(r.id).unwrap());
    }

    #[test]
    fn a_start_time_and_a_maker_are_kept_and_the_start_time_can_be_cleared() {
        let (_d, db) = open();
        let p = db.project_create("P", None, T0).unwrap();
        let new = NewRule {
            project_id: p.id,
            field: RuleField::App,
            pattern: "blender".into(),
            priority: 0,
            enabled: true,
        };
        let r = db.rule_create_from(&new, Some(T0), " helper ").unwrap();
        assert_eq!((r.from_ts, r.source.as_str()), (Some(T0), "helper"));
        assert!(db.rule_create_from(&new, None, " ").is_err());
        // A patch without the key leaves it; `null` clears it.
        let leave: RulePatch = serde_json::from_str(r#"{"priority":1}"#).unwrap();
        assert_eq!(db.rule_update(r.id, &leave).unwrap().from_ts, Some(T0));
        let clear: RulePatch = serde_json::from_str(r#"{"from_ts":null}"#).unwrap();
        let cleared = db.rule_update(r.id, &clear).unwrap();
        assert_eq!((cleared.from_ts, cleared.source.as_str()), (None, "helper"));
        assert_eq!(db.rules().unwrap(), vec![cleared]);
    }

    #[test]
    fn site_rules_hold_a_host_name_and_match_its_subdomains() {
        let (_d, db) = open();
        let p = db.project_create("P", None, T0).unwrap();
        let r = rule(
            &db,
            p.id,
            RuleField::Site,
            " HTTPS://www.Example.com:8080/a?b ",
            0,
        );
        assert_eq!(r.pattern, "example.com");
        let rules = db.rules().unwrap();
        let by = |site| match_activity(&rules, 0, "firefox.exe", "", "", site).map(|r| r.id);
        assert_eq!(by("example.com"), Some(r.id));
        assert_eq!(by("docs.Example.com"), Some(r.id));
        assert_eq!(by("notexample.com"), None);
        assert_eq!(by(""), None);
        for nothing in ["https://", "www.", "/path"] {
            let new = NewRule {
                project_id: p.id,
                field: RuleField::Site,
                pattern: nothing.into(),
                priority: 0,
                enabled: true,
            };
            assert!(
                matches!(db.rule_create(&new), Err(Error::Invalid(_))),
                "{nothing}"
            );
        }
        // A pattern that becomes a website is cleaned too.
        let title = rule(&db, p.id, RuleField::Title, "http://Other.org/x", 1);
        let patch = RulePatch {
            field: Some(RuleField::Site),
            ..Default::default()
        };
        assert_eq!(
            db.rule_update(title.id, &patch).unwrap().pattern,
            "other.org"
        );
    }

    #[test]
    fn the_first_enabled_rule_in_priority_order_decides() {
        let rules = vec![
            mem(1, RuleField::App, "code", 5, true),
            mem(2, RuleField::Title, "endroll", 1, true),
            mem(3, RuleField::Title, "endroll", 0, false),
            mem(4, RuleField::App, "code", 1, true),
        ];
        // Rules 2 and 4 share the best priority among the enabled matches: the lower id wins.
        assert_eq!(
            match_rule(&rules, "code.exe", "endroll - main.rs").map(|r| r.id),
            Some(2)
        );
        assert_eq!(
            match_rule(&rules, "code.exe", "other").map(|r| r.id),
            Some(4)
        );
        assert_eq!(
            match_rule(&rules, "firefox.exe", "Endroll docs").map(|r| r.id),
            Some(2)
        );
        assert_eq!(match_rule(&rules, "firefox.exe", "news"), None);
        // The order of the slice does not matter.
        let reversed: Vec<Rule> = rules.iter().rev().cloned().collect();
        assert_eq!(
            match_rule(&reversed, "code.exe", "endroll").map(|r| r.id),
            Some(2)
        );
        assert_eq!(match_rule(&[], "code.exe", "endroll"), None);
    }

    #[test]
    fn matching_ignores_case_and_looks_at_the_right_field() {
        let rules = vec![
            mem(1, RuleField::App, "Visual Studio", 0, true),
            mem(2, RuleField::App, "FIREFOX", 0, true),
            mem(3, RuleField::Title, "Ünïcode", 0, true),
            mem(4, RuleField::Title, "code.exe", 9, true),
        ];
        // An application rule sees the executable name and the display name.
        assert_eq!(
            match_activity(&rules, 0, "code.exe", "Visual Studio Code", "x", "").map(|r| r.id),
            Some(1)
        );
        assert_eq!(
            match_activity(&rules, 0, "firefox.exe", "Mozilla", "x", "").map(|r| r.id),
            Some(2)
        );
        // With match_rule there is only the one name.
        assert_eq!(match_rule(&rules, "code.exe", "x"), None);
        assert_eq!(
            match_rule(&rules, "Visual Studio Code", "x").map(|r| r.id),
            Some(1)
        );
        assert_eq!(
            match_rule(&rules, "notepad.exe", "about üNÏCODE text").map(|r| r.id),
            Some(3)
        );
        // An application rule does not look at the title, nor a title rule at the application.
        assert_eq!(match_rule(&rules, "notepad.exe", "firefox tips"), None);
        assert_eq!(match_activity(&rules, 0, "code.exe", "Code", "x", ""), None);
        assert_eq!(
            match_rule(&rules, "notepad.exe", "code.exe crashed").map(|r| r.id),
            Some(4)
        );
    }

    #[test]
    fn disabled_rules_and_unnamed_periods_never_match() {
        let rules = vec![
            mem(1, RuleField::App, "code", 0, false),
            mem(2, RuleField::App, "excluded", 0, true),
        ];
        assert_eq!(match_rule(&rules, "code.exe", ""), None);
        assert_eq!(
            match_activity(&rules, 0, EXCLUDED_APP, crate::EXCLUDED_NAME, "", ""),
            None
        );
        assert_eq!(
            match_rule(&rules, "excluded-things.exe", "").map(|r| r.id),
            Some(2)
        );
    }
}
