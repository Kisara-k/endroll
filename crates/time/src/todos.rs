//! To-dos. A deleted one stays as a row, so that agents learn of it. Every write gives the to-do
//! the next `change_no`.

use end_core::focus::{NewTodo, Todo, TodoFilter, TodoPatch};

use crate::db::TimeDb;
use crate::error::{Result, invalid};

impl TimeDb {
    pub fn todos(&self, _filter: &TodoFilter) -> Result<Vec<Todo>> {
        Ok(Vec::new())
    }

    /// Also a deleted one.
    pub fn todo(&self, _id: i64) -> Result<Option<Todo>> {
        Ok(None)
    }

    /// Added last.
    pub fn todo_add(&self, _new: &NewTodo, _now: i64) -> Result<Todo> {
        invalid("not available yet")
    }

    pub fn todo_update(&self, _id: i64, _patch: &TodoPatch, _now: i64) -> Result<Todo> {
        invalid("not available yet")
    }

    /// False when unknown or deleted already.
    pub fn todo_delete(&self, _id: i64, _now: i64) -> Result<bool> {
        invalid("not available yet")
    }
}
