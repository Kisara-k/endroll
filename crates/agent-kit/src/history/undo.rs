//! Undo, restore and conflict resolution. The journal's lock is taken only around its own reads and
//! writes, never around a call to the `Applier`.
use std::collections::BTreeSet;

use rusqlite::{Connection, OptionalExtension, params};

use super::store::{self, Db, Insert, Lineage, Meta};
use super::{
    Applier, ChangeId, Conflict, Error, Journal, Keep, Merge, Origin, RequestId, Result, Target,
    UndoOutcome, merge,
};

/// Which changes an undo call was asked for.
pub(super) enum Scope<'a> {
    Changes(&'a [ChangeId]),
    Request(RequestId),
}

/// One write through the `Applier`, recorded before it happens.
struct Step<'a> {
    request: i64,
    origin: Origin,
    label: &'a str,
    undoes: Option<i64>,
}

fn current(a: &dyn Applier, target: &Target) -> Result<Option<String>> {
    a.current(target).map_err(Error::Apply)
}

fn changed_again() -> Error {
    Error::Apply("That item changed again in the meantime. Undo it once more.".into())
}

/// Marks a change undone. If it was itself an undo, what it had undone flips back, and so on.
fn flip(conn: &Connection, id: i64, by: i64) -> Result<()> {
    let row = store::get(conn, id)?;
    let value = row.undone_by.is_none().then_some(by);
    conn.execute(
        "UPDATE changes SET undone_by = ?2, pending = NULL WHERE id = ?1",
        params![id, value],
    )
    .db()?;
    match row.undoes {
        Some(earlier) => flip(conn, earlier, by),
        None => Ok(()),
    }
}

fn new_request(conn: &Connection, origin: Origin, text: &str) -> Result<i64> {
    conn.execute(
        &format!(
            "INSERT INTO requests (at, origin, text, state, is_undo) \
             VALUES ({}, ?1, ?2, 'done', 1)",
            store::NOW
        ),
        params![store::origin_name(origin), text],
    )
    .db()?;
    Ok(conn.last_insert_rowid())
}

/// The changes to undo, newest first: those asked for plus everything that depends on them.
fn plan(conn: &Connection, scope: &Scope) -> Result<(Vec<i64>, String)> {
    let mut asked = Vec::new();
    let text = match scope {
        Scope::Changes(ids) => {
            for id in *ids {
                let row = store::get(conn, id.0)?;
                if row.erased {
                    return Err(Error::Erased);
                }
                asked.push(row);
            }
            match asked.as_slice() {
                [one] => format!("Undo: {}", one.label),
                many => format!("Undo {} changes", many.len()),
            }
        }
        Scope::Request(id) => {
            let text: String = conn
                .query_row("SELECT text FROM requests WHERE id = ?1", [id.0], |r| {
                    r.get(0)
                })
                .optional()
                .db()?
                .ok_or(Error::NotFound)?;
            asked = store::select(conn, "request = ?1", [id.0])?;
            format!("Undo: {text}")
        }
    };

    let mut set = BTreeSet::new();
    let mut seen = BTreeSet::new();
    while let Some(row) = asked.pop() {
        if !seen.insert(row.id) {
            continue;
        }
        // Dependants of an already undone change are still looked at: one may have been redone.
        asked.extend(store::select(conn, "depends_on = ?1", [row.id])?);
        if row.undone_by.is_none() && !row.retracted {
            if row.erased {
                return Err(Error::Erased);
            }
            set.insert(row.id);
        }
    }
    Ok((set.into_iter().rev().collect(), text))
}

impl Journal {
    pub(super) fn undo(
        &self,
        scope: Scope,
        origin: Origin,
        a: &dyn Applier,
    ) -> Result<UndoOutcome> {
        let (ids, request) = {
            let conn = self.lock();
            let (ids, text) = plan(&conn, &scope)?;
            (ids, new_request(&conn, origin, &text)?)
        };
        let mut outcome = UndoOutcome {
            request: RequestId(request),
            undone: Vec::new(),
            conflicts: Vec::new(),
        };
        for id in ids {
            match self.undo_one(id, request, origin, a) {
                Ok(None) => outcome.undone.push(ChangeId(id)),
                Ok(Some(conflict)) => {
                    self.lock()
                        .execute(
                            "UPDATE changes SET pending = ?2 WHERE id = ?1",
                            params![id, request],
                        )
                        .db()?;
                    outcome.conflicts.push(conflict);
                }
                Err(e) => {
                    self.lock()
                        .execute(
                            "UPDATE requests SET state = 'stopped', reason = ?2 WHERE id = ?1",
                            params![request, e.to_string()],
                        )
                        .db()?;
                    return Err(e);
                }
            }
        }
        Ok(outcome)
    }

    /// The row and the present name of its target.
    fn locate(&self, id: i64) -> Result<(Meta, Target)> {
        let conn = self.lock();
        let row = store::get(&conn, id)?;
        let name = Lineage::load(&conn, &self.containers)?.current_id(&row);
        let target = Target::new(row.kind.clone(), name);
        Ok((row, target))
    }

    fn undo_one(
        &self,
        id: i64,
        request: i64,
        origin: Origin,
        a: &dyn Applier,
    ) -> Result<Option<Conflict>> {
        let (row, target) = self.locate(id)?;
        let label = format!("Undo: {}", row.label);
        let step = Step {
            request,
            origin,
            label: &label,
            undoes: Some(id),
        };
        let conflict = |target: Target, current: Option<String>, wanted: Option<String>| {
            Some(Conflict {
                change: ChangeId(id),
                target,
                current,
                wanted,
            })
        };

        if let Some(old) = &row.moved_from {
            let old = Target::new(row.kind.clone(), old.clone());
            if old == target {
                self.rename(&step, &target, &old, a)?;
                return Ok(None);
            }
            let Some(moved) = current(a, &target)? else {
                return Ok(conflict(target, None, None));
            };
            if let Some(occupant) = current(a, &old)? {
                // On Windows a change of letter case only finds the item itself under the old name.
                let same_item =
                    old.id.to_lowercase() == target.id.to_lowercase() && occupant == moved;
                if !same_item {
                    return Ok(conflict(old, Some(occupant), Some(moved)));
                }
            }
            self.rename(&step, &target, &old, a)?;
            return Ok(None);
        }

        let (before, after) = store::texts(&self.lock(), id)?;
        let now = current(a, &target)?;
        let wanted = if now == after {
            before
        } else if now == before {
            now.clone()
        } else {
            match (&after, &now, &before) {
                (Some(base), Some(cur), Some(old)) => {
                    let merged = match a.merge(&target) {
                        Merge::Lines => Some(merge::lines(base, cur, old)),
                        Merge::Fields => merge::fields(base, cur, old),
                        Merge::Items => merge::items(base, cur, old),
                    };
                    match merged {
                        Some(m) if !m.conflict => Some(m.text),
                        Some(m) => return Ok(conflict(target, now, Some(m.text))),
                        None => return Ok(conflict(target, now, before)),
                    }
                }
                _ => return Ok(conflict(target, now, before)),
            }
        };
        self.write(&step, &target, now.as_deref(), wanted.as_deref(), a)?;
        Ok(None)
    }

    /// Records and applies a content change, then marks what it undoes.
    fn write(
        &self,
        step: &Step,
        target: &Target,
        before: Option<&str>,
        after: Option<&str>,
        a: &dyn Applier,
    ) -> Result<i64> {
        let id = store::insert(
            &self.lock(),
            Insert {
                request: Some(step.request),
                origin: step.origin,
                kind: &target.kind,
                target: &target.id,
                before,
                after,
                label: step.label,
                moved_from: None,
                undoes: step.undoes,
                depends_on: None,
                continues: true,
            },
        )?;
        if before != after
            && let Err(e) = a.apply(target, after)
        {
            self.retract(ChangeId(id))?;
            return Err(Error::Apply(e));
        }
        if let Some(undone) = step.undoes {
            flip(&self.lock(), undone, id)?;
        }
        Ok(id)
    }

    /// Records and applies a move. `from == to` only marks what it undoes.
    fn rename(&self, step: &Step, from: &Target, to: &Target, a: &dyn Applier) -> Result<()> {
        let id = store::insert(
            &self.lock(),
            Insert {
                request: Some(step.request),
                origin: step.origin,
                kind: &to.kind,
                target: &to.id,
                before: None,
                after: None,
                label: step.label,
                moved_from: Some(&from.id),
                undoes: step.undoes,
                depends_on: None,
                continues: false,
            },
        )?;
        if from != to
            && let Err(e) = a.rename(from, to)
        {
            self.retract(ChangeId(id))?;
            return Err(Error::Apply(e));
        }
        if let Some(undone) = step.undoes {
            flip(&self.lock(), undone, id)?;
        }
        Ok(())
    }

    pub(super) fn restore_to(
        &self,
        target: &Target,
        to: ChangeId,
        origin: Origin,
        a: &dyn Applier,
    ) -> Result<UndoOutcome> {
        let version = self
            .versions(target)?
            .into_iter()
            .find(|v| v.change == to)
            .ok_or(Error::NotFound)?;
        if version.erased {
            return Err(Error::Erased);
        }
        let now = current(a, target)?;
        let label = format!("Restore: {}", version.label);
        let request = new_request(&self.lock(), origin, &label)?;
        if now != version.content {
            let step = Step {
                request,
                origin,
                label: &label,
                undoes: None,
            };
            self.write(&step, target, now.as_deref(), version.content.as_deref(), a)?;
        }
        Ok(UndoOutcome {
            request: RequestId(request),
            undone: Vec::new(),
            conflicts: Vec::new(),
        })
    }

    pub(super) fn settle(
        &self,
        conflict: &Conflict,
        keep: Keep,
        origin: Origin,
        a: &dyn Applier,
    ) -> Result<()> {
        let id = conflict.change.0;
        let (row, target) = self.locate(id)?;
        if row.erased {
            return Err(Error::Erased);
        }
        if row.undone_by.is_some() || row.retracted {
            return Ok(());
        }
        let label = format!("Undo: {}", row.label);
        let request = match row.pending {
            Some(request) => request,
            None => new_request(&self.lock(), origin, &label)?,
        };
        let step = Step {
            request,
            origin,
            label: &label,
            undoes: Some(id),
        };

        if let Some(old) = &row.moved_from {
            // Keeping the current state, or nothing left to move: only mark it.
            if keep == Keep::Current || conflict.wanted.is_none() {
                return self.rename(&step, &target, &target, a);
            }
            let old = Target::new(row.kind.clone(), old.clone());
            let occupant = current(a, &old)?;
            if occupant != conflict.current || current(a, &target)?.is_none() {
                return Err(changed_again());
            }
            if let Some(occupant) = &occupant {
                // Recorded as its own deletion, so undoing this request brings it back.
                let removal = Step {
                    undoes: None,
                    ..step
                };
                self.write(&removal, &old, Some(occupant), None, a)?;
            }
            return self.rename(&step, &target, &old, a);
        }

        let now = current(a, &target)?;
        let wanted = match keep {
            Keep::Current => now.clone(),
            Keep::Wanted if now != conflict.current => return Err(changed_again()),
            Keep::Wanted => conflict.wanted.clone(),
        };
        self.write(&step, &target, now.as_deref(), wanted.as_deref(), a)?;
        Ok(())
    }
}
