//! Activity periods, written by the recorder.

use rusqlite::params;

use crate::db::TimeDb;
use crate::error::{Error, Result};
use crate::model::{NewSpan, Span};

fn row_to_span(r: &rusqlite::Row) -> rusqlite::Result<Span> {
    Ok(Span {
        id: r.get(0)?,
        start_ts: r.get(1)?,
        end_ts: r.get(2)?,
        app: r.get(3)?,
        app_name: r.get(4)?,
        title: r.get(5)?,
        site: r.get(6)?,
        passive: r.get(7)?,
    })
}

impl TimeDb {
    /// Open a period that starts and, for now, ends at `start_ts`. Returns its id.
    pub fn span_open(&self, s: &NewSpan) -> Result<i64> {
        self.conn
            .prepare_cached(
                "INSERT INTO spans (start_ts, end_ts, app, app_name, title, site, passive)
                 VALUES (?1, ?1, ?2, ?3, ?4, ?5, ?6)",
            )?
            .execute(params![
                s.start_ts, s.app, s.app_name, s.title, s.site, s.passive
            ])?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Extend a period to `end_ts`. The end only moves forward: an earlier time changes nothing.
    /// [`Error::NotFound`] when the period no longer exists (pruned), so the caller can open a
    /// new one.
    pub fn span_touch(&self, id: i64, end_ts: i64) -> Result<()> {
        let changed = self
            .conn
            .prepare_cached("UPDATE spans SET end_ts = MAX(end_ts, ?2) WHERE id = ?1")?
            .execute(params![id, end_ts])?;
        if changed == 0 {
            return Err(Error::NotFound);
        }
        Ok(())
    }

    /// Periods that overlap `[from, to)`, by start; not clipped. A period that touches the range
    /// only with its end (`end_ts == from`) is not included; a period without length that starts
    /// inside the range is.
    pub fn spans_between(&self, from: i64, to: i64) -> Result<Vec<Span>> {
        if from >= to {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, start_ts, end_ts, app, app_name, title, site, passive FROM spans
             WHERE start_ts < ?2 AND (end_ts > ?1 OR start_ts >= ?1)
             ORDER BY start_ts, id",
        )?;
        let rows = stmt.query_map(params![from, to], row_to_span)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Delete the periods that ended before `before_ts`. Returns how many. Entries, projects and
    /// rules are never touched.
    pub fn prune_spans(&self, before_ts: i64) -> Result<u64> {
        let removed = self
            .conn
            .prepare_cached("DELETE FROM spans WHERE end_ts < ?1")?
            .execute(params![before_ts])?;
        Ok(removed as u64)
    }
}

#[cfg(test)]
pub(crate) mod testutil {
    use super::*;

    /// A closed period `[start, end)` of `app` with a display name derived from it.
    pub fn span(db: &TimeDb, start: i64, end: i64, app: &str, title: &str) -> i64 {
        let name = app.trim_end_matches(".exe");
        let mut name = name.to_string();
        if let Some(first) = name.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        let id = db
            .span_open(&NewSpan {
                start_ts: start,
                app: app.into(),
                app_name: name,
                title: title.into(),
                ..Default::default()
            })
            .unwrap();
        db.span_touch(id, end).unwrap();
        id
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::span;
    use super::*;
    use crate::db::testutil::*;

    #[test]
    fn a_period_opens_without_length_and_its_end_only_moves_forward() {
        let (_d, db) = open();
        let id = db
            .span_open(&NewSpan {
                start_ts: T0,
                app: "code.exe".into(),
                app_name: "Visual Studio Code".into(),
                title: "main.rs".into(),
                ..Default::default()
            })
            .unwrap();
        let get = || db.spans_between(T0, T0 + HOUR).unwrap().remove(0);
        assert_eq!(
            get(),
            Span {
                id,
                start_ts: T0,
                end_ts: T0,
                app: "code.exe".into(),
                app_name: "Visual Studio Code".into(),
                title: "main.rs".into(),
                ..Default::default()
            }
        );
        db.span_touch(id, T0 + 30_000).unwrap();
        assert_eq!(get().end_ts, T0 + 30_000);
        db.span_touch(id, T0 + 10_000).unwrap();
        assert_eq!(get().end_ts, T0 + 30_000);
        db.span_touch(id, T0 + 60_000).unwrap();
        assert_eq!(get().end_ts, T0 + 60_000);
        assert!(matches!(db.span_touch(id + 100, T0), Err(Error::NotFound)));
    }

    #[test]
    fn spans_between_returns_what_overlaps_the_range_in_order_and_unclipped() {
        let (_d, db) = open();
        let before = span(&db, T0 - 20 * MIN, T0 - 10 * MIN, "a.exe", "before");
        let ends_at_from = span(&db, T0 - 10 * MIN, T0, "a.exe", "ends at from");
        let across_from = span(&db, T0 - 5 * MIN, T0 + 5 * MIN, "b.exe", "across from");
        let inside = span(&db, T0 + 10 * MIN, T0 + 20 * MIN, "c.exe", "inside");
        let across_to = span(&db, T0 + 50 * MIN, T0 + 70 * MIN, "d.exe", "across to");
        let starts_at_to = span(&db, T0 + HOUR, T0 + 2 * HOUR, "e.exe", "starts at to");
        let around = span(&db, T0 - HOUR, T0 + 3 * HOUR, "f.exe", "around");
        let fresh = span(&db, T0 + 30 * MIN, T0 + 30 * MIN, "g.exe", "just opened");

        let got = db.spans_between(T0, T0 + HOUR).unwrap();
        assert_eq!(
            got.iter().map(|s| s.id).collect::<Vec<_>>(),
            vec![around, across_from, inside, fresh, across_to]
        );
        for id in [before, ends_at_from, starts_at_to] {
            assert!(got.iter().all(|s| s.id != id));
        }
        // Not clipped: the caller sees the real bounds.
        assert_eq!(got[0].start_ts, T0 - HOUR);
        assert_eq!(got[0].end_ts, T0 + 3 * HOUR);
        assert!(db.spans_between(T0 + HOUR, T0).unwrap().is_empty());
        assert!(db.spans_between(T0, T0).unwrap().is_empty());
    }

    #[test]
    fn prune_removes_periods_that_ended_before_the_time_and_nothing_else() {
        let (_d, db) = open();
        let p = db.project_create("Kept", None, T0).unwrap();
        let old = span(&db, T0 - 3 * DAY, T0 - 3 * DAY + HOUR, "a.exe", "old");
        let across = span(&db, T0 - 2 * DAY - HOUR, T0 - 2 * DAY + HOUR, "a.exe", "x");
        let new = span(&db, T0, T0 + HOUR, "a.exe", "new");
        assert_eq!(db.prune_spans(T0 - 2 * DAY).unwrap(), 1);
        let left: Vec<i64> = db
            .spans_between(T0 - 10 * DAY, T0 + DAY)
            .unwrap()
            .iter()
            .map(|s| s.id)
            .collect();
        assert_eq!(left, vec![across, new]);
        assert!(!left.contains(&old));
        assert_eq!(db.prune_spans(T0 - 2 * DAY).unwrap(), 0);
        assert_eq!(db.projects(true).unwrap(), vec![p]);
    }
}
