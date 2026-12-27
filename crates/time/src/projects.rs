//! Projects.

use end_core::focus::MAX_LINE_CHARS;
use rusqlite::{Connection, OptionalExtension, params};

use crate::changes::{Changes, Kind, next_number};
use crate::db::TimeDb;
use crate::error::{Error, Result, invalid};
use crate::model::{Project, ProjectPatch};

/// Colors given to new projects in turn when none is asked for.
pub const PALETTE: [&str; 10] = [
    "#4f8cff", "#34c38f", "#f1b44c", "#f46a6a", "#a78bfa", "#22b8cf", "#f783ac", "#94d82d",
    "#ff922b", "#868e96",
];

/// Longest project name, in characters.
const MAX_PROJECT_NAME_CHARS: usize = 100;

const COLUMNS: &str = "id, name, color, archived, created_ts, why, is_break";

fn row_to_project(r: &rusqlite::Row) -> rusqlite::Result<Project> {
    Ok(Project {
        id: r.get(0)?,
        name: r.get(1)?,
        color: r.get(2)?,
        archived: r.get(3)?,
        created_ts: r.get(4)?,
        why: r.get(5)?,
        is_break: r.get(6)?,
    })
}

pub(crate) fn clean_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return invalid("a project needs a name");
    }
    if name.chars().count() > MAX_PROJECT_NAME_CHARS {
        return invalid(format!(
            "a project name can have at most {MAX_PROJECT_NAME_CHARS} characters"
        ));
    }
    Ok(name.to_string())
}

fn clean_why(why: &str) -> Result<String> {
    let why = why.trim();
    if why.chars().count() > MAX_LINE_CHARS {
        return invalid(format!(
            "the line on why it matters can have at most {MAX_LINE_CHARS} characters"
        ));
    }
    Ok(why.to_string())
}

fn clean_color(color: &str) -> Result<String> {
    let color = color.trim().to_ascii_lowercase();
    let ok = color.len() == 7
        && color.starts_with('#')
        && color[1..].bytes().all(|b| b.is_ascii_hexdigit());
    if !ok {
        return invalid(format!("'{color}' is not a color; use the form #rrggbb"));
    }
    Ok(color)
}

fn get(conn: &Connection, id: i64) -> Result<Option<Project>> {
    Ok(conn
        .prepare_cached(&format!("SELECT {COLUMNS} FROM projects WHERE id = ?1"))?
        .query_row(params![id], row_to_project)
        .optional()?)
}

/// Fails when another project already has this name, ignoring case.
fn name_must_be_free(conn: &Connection, name: &str, key: &str, except: Option<i64>) -> Result<()> {
    let taken: Option<i64> = conn
        .prepare_cached("SELECT id FROM projects WHERE name_key = ?1")?
        .query_row(params![key], |r| r.get(0))
        .optional()?;
    match taken {
        Some(id) if Some(id) != except => {
            invalid(format!("a project named '{name}' already exists"))
        }
        _ => Ok(()),
    }
}

/// Fails with [`Error::Invalid`] when `id` names no project.
pub(crate) fn must_exist(conn: &Connection, id: Option<i64>) -> Result<()> {
    let Some(id) = id else {
        return Ok(());
    };
    let found: bool = conn
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM projects WHERE id = ?1)")?
        .query_row(params![id], |r| r.get(0))?;
    if !found {
        return invalid(format!("project {id} does not exist"));
    }
    Ok(())
}

/// The project with this (clean) name, ignoring case, created when missing; true when created.
pub(crate) fn find_or_create(conn: &Connection, name: &str, now: i64) -> Result<(i64, bool)> {
    let key = name.to_lowercase();
    let found: Option<i64> = conn
        .prepare_cached("SELECT id FROM projects WHERE name_key = ?1")?
        .query_row(params![key], |r| r.get(0))
        .optional()?;
    if let Some(id) = found {
        return Ok((id, false));
    }
    // Ids are never reused, so the highest id counts every project ever made.
    let made: i64 = conn.query_row("SELECT COALESCE(MAX(id), 0) FROM projects", [], |r| {
        r.get(0)
    })?;
    let color = PALETTE[made.rem_euclid(PALETTE.len() as i64) as usize];
    conn.prepare_cached(
        "INSERT INTO projects (name, name_key, color, archived, created_ts)
         VALUES (?1, ?2, ?3, 0, ?4)",
    )?
    .execute(params![name, key, color, now])?;
    Ok((conn.last_insert_rowid(), true))
}

const GOALS_OF_PROJECT: &str = "time_goals WHERE field = 'project' AND value = CAST(?1 AS TEXT)";

/// Name what deleting a project changes, and then the project.
fn touch_dependants(conn: &Connection, changes: &mut Changes, project: i64) -> Result<()> {
    for (kind, sql) in [
        (Kind::Entry, "entries WHERE project_id = ?1"),
        (Kind::Assignment, "assignments WHERE project_id = ?1"),
        (Kind::Rule, "rules WHERE project_id = ?1"),
        (Kind::Session, "focus_sessions WHERE project_id = ?1"),
        (Kind::Schedule, "focus_schedules WHERE project_id = ?1"),
        (
            Kind::Todo,
            "todos WHERE project_id = ?1 AND deleted_ts IS NULL",
        ),
        (Kind::TimeGoal, GOALS_OF_PROJECT),
    ] {
        let mut stmt = conn.prepare(&format!("SELECT id FROM {sql} ORDER BY id"))?;
        let ids = stmt.query_map(params![project], |r| r.get(0))?;
        for id in ids.collect::<rusqlite::Result<Vec<i64>>>()? {
            changes.touch(conn, kind, id)?;
        }
    }
    changes.touch(conn, Kind::Project, project)
}

/// Every change to a to-do gets a number of its own.
fn forget_in_todos(conn: &Connection, project: i64) -> Result<()> {
    let ids = conn
        .prepare("SELECT id FROM todos WHERE project_id = ?1 ORDER BY id")?
        .query_map(params![project], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<i64>>>()?;
    for id in ids {
        conn.execute(
            "UPDATE todos SET project_id = NULL, change_no = ?2, updated_ts = ?3 WHERE id = ?1",
            params![id, next_number(conn, "change_no")?, end_core::now_ms()],
        )?;
    }
    Ok(())
}

impl TimeDb {
    /// Give the record its project "Break", or mark the one of that name, once in its life: the
    /// recorder calls this at every start, and a user who deletes the project is not given it
    /// again. Not part of the history.
    pub fn seed_break_project(&self, now: i64) -> Result<()> {
        self.write(|c| {
            let seeded: bool = c.query_row(
                "SELECT EXISTS (SELECT 1 FROM counters WHERE name = 'break_project')",
                [],
                |r| r.get(0),
            )?;
            if !seeded {
                next_number(c, "break_project")?;
                c.execute(
                    "INSERT INTO projects (name, name_key, color, created_ts, is_break)
                     VALUES ('Break', 'break', '#8b93a1', ?1, 1)
                     ON CONFLICT (name_key) DO UPDATE SET is_break = 1",
                    params![now],
                )?;
            }
            Ok(())
        })
    }

    /// Projects by name; archived ones only when asked for.
    pub fn projects(&self, include_archived: bool) -> Result<Vec<Project>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM projects WHERE ?1 OR archived = 0 ORDER BY name_key, id"
        ))?;
        let rows = stmt.query_map(params![include_archived], row_to_project)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Create a project. The name must be new, ignoring case; without a color (`#rrggbb`) the
    /// next one of [`PALETTE`] is taken.
    pub fn project_create(&self, name: &str, color: Option<&str>, now: i64) -> Result<Project> {
        let name = clean_name(name)?;
        let key = name.to_lowercase();
        let color = color.map(clean_color).transpose()?;
        self.journaled(|c, changes| {
            name_must_be_free(c, &name, &key, None)?;
            let color = match color {
                Some(color) => color,
                None => {
                    // Ids are never reused, so the highest id counts every project ever made.
                    let made: i64 =
                        c.query_row("SELECT COALESCE(MAX(id), 0) FROM projects", [], |r| {
                            r.get(0)
                        })?;
                    PALETTE[made.rem_euclid(PALETTE.len() as i64) as usize].to_string()
                }
            };
            c.prepare_cached(
                "INSERT INTO projects (name, name_key, color, archived, created_ts)
                 VALUES (?1, ?2, ?3, 0, ?4)",
            )?
            .execute(params![name, key, color, now])?;
            let id = c.last_insert_rowid();
            changes.created(Kind::Project, id);
            get(c, id)?.ok_or(Error::NotFound)
        })
    }

    /// Rename, recolor, archive or restore a project. [`Error::NotFound`] for an unknown id.
    pub fn project_update(&self, id: i64, patch: &ProjectPatch) -> Result<Project> {
        let name = patch.name.as_deref().map(clean_name).transpose()?;
        let color = patch.color.as_deref().map(clean_color).transpose()?;
        self.journaled(|c, changes| {
            let mut p = get(c, id)?.ok_or(Error::NotFound)?;
            changes.touch(c, Kind::Project, id)?;
            if let Some(name) = name {
                name_must_be_free(c, &name, &name.to_lowercase(), Some(id))?;
                p.name = name;
            }
            if let Some(color) = color {
                p.color = color;
            }
            if let Some(archived) = patch.archived {
                p.archived = archived;
            }
            if let Some(why) = &patch.why {
                p.why = clean_why(why)?;
            }
            if let Some(is_break) = patch.is_break {
                p.is_break = is_break;
            }
            c.prepare_cached(
                "UPDATE projects SET name = ?2, name_key = ?3, color = ?4, archived = ?5,
                     why = ?6, is_break = ?7
                 WHERE id = ?1",
            )?
            .execute(params![
                id,
                p.name,
                p.name.to_lowercase(),
                p.color,
                p.archived,
                p.why,
                p.is_break
            ])?;
            Ok(p)
        })
    }

    /// Delete a project. Its entries stay, without a project; its rules, assignments and
    /// time goals go.
    /// Returns false when the id is unknown.
    pub fn project_delete(&self, id: i64) -> Result<bool> {
        self.journaled(|c, changes| {
            // The rows that point at the project are changed here rather than by the foreign
            // keys, so that each is recorded and undo brings it back. They are named before the
            // project.
            touch_dependants(c, changes, id)?;
            for table in ["entries", "focus_sessions", "focus_schedules"] {
                c.execute(
                    &format!("UPDATE {table} SET project_id = NULL WHERE project_id = ?1"),
                    params![id],
                )?;
            }
            forget_in_todos(c, id)?;
            c.execute(&format!("DELETE FROM {GOALS_OF_PROJECT}"), params![id])?;
            c.execute("DELETE FROM rules WHERE project_id = ?1", params![id])?;
            c.execute("DELETE FROM assignments WHERE project_id = ?1", params![id])?;
            let removed = c.execute("DELETE FROM projects WHERE id = ?1", params![id])?;
            Ok(removed > 0)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::testutil::*;
    use crate::{NewEntry, NewRule, RuleField, USER};

    #[test]
    fn projects_are_created_listed_by_name_and_get_palette_colors_in_turn() {
        let (_d, db) = open();
        let b = db.project_create("  beta ", None, T0).unwrap();
        let a = db.project_create("Alpha", Some("#AABBCC"), T0 + 1).unwrap();
        let c = db.project_create("gamma", None, T0 + 2).unwrap();
        assert_eq!(b.name, "beta");
        assert_eq!(b.color, PALETTE[0]);
        assert_eq!(a.color, "#aabbcc");
        assert_eq!(c.color, PALETTE[2]);
        assert!(!b.archived);
        assert_eq!(b.created_ts, T0);
        assert_eq!(db.projects(false).unwrap(), vec![a, b, c]);
    }

    #[test]
    fn project_names_are_unique_ignoring_case() {
        let (_d, db) = open();
        let p = db.project_create("Übung Eins", None, T0).unwrap();
        for dup in ["Übung Eins", "übung eins", "ÜBUNG EINS", "  übung Eins  "] {
            match db.project_create(dup, None, T0) {
                Err(Error::Invalid(msg)) => assert!(msg.contains("already exists"), "{msg}"),
                other => panic!("{dup}: expected Invalid, got {other:?}"),
            }
        }
        let other = db.project_create("Other", None, T0).unwrap();
        let rename = ProjectPatch {
            name: Some("übung eins".into()),
            ..Default::default()
        };
        assert!(matches!(
            db.project_update(other.id, &rename),
            Err(Error::Invalid(_))
        ));
        // A project may change the case of its own name.
        assert_eq!(db.project_update(p.id, &rename).unwrap().name, "übung eins");
        assert_eq!(db.projects(true).unwrap().len(), 2);
    }

    #[test]
    fn names_and_colors_are_checked() {
        let (_d, db) = open();
        assert!(matches!(
            db.project_create("   ", None, T0),
            Err(Error::Invalid(_))
        ));
        assert!(matches!(
            db.project_create(&"x".repeat(101), None, T0),
            Err(Error::Invalid(_))
        ));
        for bad in ["red", "#12345", "#12345g", "1234567", "#1234567"] {
            assert!(
                matches!(
                    db.project_create("P", Some(bad), T0),
                    Err(Error::Invalid(_))
                ),
                "{bad}"
            );
        }
        assert!(db.projects(true).unwrap().is_empty());
    }

    #[test]
    fn a_project_is_renamed_recolored_archived_and_restored() {
        let (_d, db) = open();
        let p = db.project_create("Old", None, T0).unwrap();
        let q = db
            .project_update(
                p.id,
                &ProjectPatch {
                    name: Some("New".into()),
                    color: Some("#010203".into()),
                    archived: Some(true),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(
            q,
            Project {
                id: p.id,
                name: "New".into(),
                color: "#010203".into(),
                archived: true,
                created_ts: T0,
                ..Default::default()
            }
        );
        assert!(db.projects(false).unwrap().is_empty());
        assert_eq!(db.projects(true).unwrap(), vec![q.clone()]);
        let r = db
            .project_update(
                p.id,
                &ProjectPatch {
                    archived: Some(false),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(r.name, "New");
        assert_eq!(db.projects(false).unwrap().len(), 1);
        assert!(matches!(
            db.project_update(p.id + 50, &ProjectPatch::default()),
            Err(Error::NotFound)
        ));
        // The old name is free again.
        db.project_create("old", None, T0).unwrap();
    }

    #[test]
    fn deleting_a_project_keeps_its_entries_and_removes_its_rules() {
        let (_d, db) = open();
        let gone = db.project_create("Gone", None, T0).unwrap();
        let stays = db.project_create("Stays", None, T0).unwrap();
        let entry = |project: i64| {
            db.entry_add(
                &NewEntry {
                    start_ts: T0,
                    end_ts: Some(T0 + HOUR),
                    project_id: Some(project),
                    description: "work".into(),
                    owner: USER.into(),
                    created_by: USER.into(),
                    tags: Vec::new(),
                },
                T0 + HOUR,
            )
            .unwrap()
        };
        let rule = |project: i64| {
            db.rule_create(&NewRule {
                project_id: project,
                field: RuleField::App,
                pattern: "code".into(),
                priority: 0,
                enabled: true,
            })
            .unwrap()
        };
        let (e1, e2) = (entry(gone.id), entry(stays.id));
        let (_r1, r2) = (rule(gone.id), rule(stays.id));

        assert!(db.project_delete(gone.id).unwrap());
        assert!(!db.project_delete(gone.id).unwrap());

        let kept = db.entry(e1.id).unwrap().unwrap();
        assert_eq!(kept.project_id, None);
        assert_eq!(
            (kept.start_ts, kept.end_ts, kept.description.as_str()),
            (T0, Some(T0 + HOUR), "work")
        );
        assert_eq!(db.entry(e2.id).unwrap().unwrap().project_id, Some(stays.id));
        assert_eq!(db.rules().unwrap(), vec![r2]);
        assert_eq!(db.projects(true).unwrap(), vec![stays]);
        // The id of the deleted project is not handed out again.
        assert!(db.project_create("Next", None, T0).unwrap().id > gone.id);
    }

    #[test]
    fn the_break_project_is_given_once_and_marks_one_that_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let db = TimeDb::open(&dir.path().join("time.db")).unwrap();
        db.seed_break_project(5).unwrap();
        let p = db.projects(true).unwrap().remove(0);
        assert_eq!((p.name.as_str(), p.is_break), ("Break", true));
        db.project_delete(p.id).unwrap();
        db.seed_break_project(6).unwrap();
        assert!(db.projects(true).unwrap().is_empty());
    }
}
