//! Assignments: activity of one application in a time range, put under a project by hand or by
//! an AI, without a rule that would also sort other days.

use rusqlite::{Connection, OptionalExtension, params};

use crate::EXCLUDED_APP;
use crate::changes::Kind;
use crate::db::TimeDb;
use crate::error::{Error, Result, invalid};
use crate::model::{Assignment, NewAssignment};
use crate::projects;
use crate::rules::{clean_site, clean_source};

/// Longest application name or title text, in characters.
const MAX_TEXT_CHARS: usize = 200;

const COLUMNS: &str = "id, start_ts, end_ts, app, title, project_id, source, created_ts, site";

fn row_to_assignment(r: &rusqlite::Row) -> rusqlite::Result<Assignment> {
    Ok(Assignment {
        id: r.get(0)?,
        start_ts: r.get(1)?,
        end_ts: r.get(2)?,
        app: r.get(3)?,
        title: r.get(4)?,
        project_id: r.get(5)?,
        source: r.get(6)?,
        created_ts: r.get(7)?,
        site: r.get(8)?,
    })
}

fn get(conn: &Connection, id: i64) -> Result<Option<Assignment>> {
    Ok(conn
        .prepare_cached(&format!("SELECT {COLUMNS} FROM assignments WHERE id = ?1"))?
        .query_row(params![id], row_to_assignment)
        .optional()?)
}

fn check_length(text: &str) -> Result<()> {
    if text.chars().count() > MAX_TEXT_CHARS {
        return invalid(format!(
            "an application name or title text can have at most {MAX_TEXT_CHARS} characters"
        ));
    }
    Ok(())
}

impl TimeDb {
    /// All assignments, oldest first.
    pub fn assignments(&self) -> Result<Vec<Assignment>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM assignments ORDER BY created_ts, id"
        ))?;
        let rows = stmt.query_map([], row_to_assignment)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Create an assignment. Its project must exist, its range must not be empty and it must
    /// name an application; unnamed periods are never assigned. Entries and earlier assignments
    /// stay as they are.
    pub fn assignment_create(&self, a: &NewAssignment, now: i64) -> Result<Assignment> {
        let app = a.app.trim();
        if app.is_empty() {
            return invalid("an assignment needs an application");
        }
        if app.eq_ignore_ascii_case(EXCLUDED_APP) {
            return invalid("the time of excluded applications cannot be assigned");
        }
        let title = a.title.as_deref().map(str::trim).filter(|t| !t.is_empty());
        let site = a.site.as_deref().map(str::trim).filter(|t| !t.is_empty());
        let site = site.map(clean_site).transpose()?;
        check_length(app)?;
        check_length(site.as_deref().unwrap_or_default())?;
        check_length(title.unwrap_or_default())?;
        if a.end_ts <= a.start_ts {
            return invalid("an assignment must end after it starts");
        }
        let source = clean_source(&a.source)?;
        self.journaled(|c, changes| {
            projects::must_exist(c, Some(a.project_id))?;
            c.prepare_cached(
                "INSERT INTO assignments
                     (start_ts, end_ts, app, title, project_id, source, created_ts, site)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?
            .execute(params![
                a.start_ts,
                a.end_ts,
                app,
                title,
                a.project_id,
                source,
                now,
                site
            ])?;
            let id = c.last_insert_rowid();
            changes.created(Kind::Assignment, id);
            get(c, id)?.ok_or(Error::NotFound)
        })
    }

    /// Delete an assignment. Returns false when the id is unknown.
    pub fn assignment_delete(&self, id: i64) -> Result<bool> {
        self.journaled(|c, changes| {
            changes.touch(c, Kind::Assignment, id)?;
            let removed = c
                .prepare_cached("DELETE FROM assignments WHERE id = ?1")?
                .execute(params![id])?;
            Ok(removed > 0)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::USER;
    use crate::db::testutil::*;

    fn new(project_id: i64) -> NewAssignment {
        NewAssignment {
            start_ts: T0,
            end_ts: T0 + HOUR,
            app: " blender.exe ".into(),
            title: Some("  ".into()),
            project_id,
            source: USER.into(),
            ..Default::default()
        }
    }

    #[test]
    fn an_assignment_is_stored_trimmed_listed_and_deleted() {
        let (_d, db) = open();
        let p = db.project_create("P", None, T0).unwrap();
        let a = db.assignment_create(&new(p.id), T0 + 1).unwrap();
        assert_eq!(a.app, "blender.exe");
        assert_eq!((a.title.as_deref(), a.created_ts), (None, T0 + 1));
        assert_eq!(db.assignments().unwrap(), vec![a.clone()]);
        assert!(db.assignment_delete(a.id).unwrap());
        assert!(!db.assignment_delete(a.id).unwrap());
    }

    #[test]
    fn site_of_an_assignment_is_stored_as_a_host_name() {
        let (_d, db) = open();
        let p = db.project_create("P", None, T0).unwrap();
        let with = |site: &str| {
            let mut a = new(p.id);
            a.site = Some(site.into());
            db.assignment_create(&a, T0)
        };
        let a = with(" https://WWW.Example.com/docs ").unwrap();
        assert_eq!(a.site.as_deref(), Some("example.com"));
        assert_eq!(with("  ").unwrap().site, None);
        assert!(matches!(with("https://www."), Err(Error::Invalid(_))));
    }

    #[test]
    fn an_assignment_that_could_not_apply_is_refused() {
        let (_d, db) = open();
        let p = db.project_create("P", None, T0).unwrap();
        let bad = |change: fn(&mut NewAssignment)| {
            let mut a = new(p.id);
            change(&mut a);
            assert!(
                matches!(db.assignment_create(&a, T0), Err(Error::Invalid(_))),
                "{a:?}"
            );
        };
        bad(|a| a.app = " ".into());
        bad(|a| a.app = "(Excluded)".into());
        bad(|a| a.end_ts = a.start_ts);
        bad(|a| a.project_id += 1);
        bad(|a| a.source = String::new());
        bad(|a| a.title = Some("x".repeat(201)));
        assert!(db.assignments().unwrap().is_empty());
    }

    #[test]
    fn deleting_a_project_removes_its_assignments() {
        let (_d, db) = open();
        let p = db.project_create("P", None, T0).unwrap();
        db.assignment_create(&new(p.id), T0).unwrap();
        assert!(db.project_delete(p.id).unwrap());
        assert!(db.assignments().unwrap().is_empty());
    }
}
