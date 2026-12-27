//! To-dos.

use end_core::focus::{NewTodo, Todo, TodoFilter, TodoPatch};
use end_core::now_ms;
use end_time::{Entry, Error, NewTimer, USER};

use super::{Caller, Data, Engine, Result};

/// The running session may have a goal made from a to-do.
const TOUCHED: [Data; 2] = [Data::Todos, Data::Sessions];

impl Engine {
    pub fn todos(&self, filter: &TodoFilter) -> Result<Vec<Todo>> {
        self.time(|db| db.todos(filter))
    }

    /// Also a deleted one.
    pub fn todo(&self, id: i64) -> Result<Option<Todo>> {
        self.time(|db| db.todo(id))
    }

    pub fn todo_add(&self, new: &NewTodo) -> Result<Todo> {
        self.focus_write(&TOUCHED, |db| db.todo_add(new, now_ms()))
    }

    pub fn todo_update(&self, id: i64, patch: &TodoPatch) -> Result<Todo> {
        self.focus_write(&TOUCHED, |db| db.todo_update(id, patch, now_ms()))
    }

    pub fn todo_delete(&self, id: i64) -> Result<bool> {
        self.focus_remove(&TOUCHED, |db| db.todo_delete(id, now_ms()))
    }

    /// The user's timer from a to-do, with its title and project.
    pub fn todo_timer_start(&self, by: Caller, id: i64) -> Result<Entry> {
        let entry = self.time(|db| {
            let todo = db
                .todo(id)?
                .filter(|t| t.deleted_ts.is_none())
                .ok_or(Error::NotFound)?;
            db.timer_start(
                &NewTimer {
                    start_ts: None,
                    project_id: todo.project_id,
                    description: todo.title,
                    owner: USER.to_string(),
                    created_by: by.created_by.to_string(),
                    tags: Vec::new(),
                    todo_id: Some(id),
                },
                now_ms(),
            )
        })?;
        self.data_changed(&[Data::Entries, Data::Todos]);
        Ok(entry)
    }
}
