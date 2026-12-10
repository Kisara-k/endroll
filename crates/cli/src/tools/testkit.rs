//! A temporary home for unit tests: its own time record and settings file, a fixed clock, and a
//! pipe name nobody listens on. Nothing here reads `CHRONICLE_HOME` or the real home.

use ch_core::settings::Settings;
use ch_time::{NewEntry, NewSpan, TimeDb};
use serde_json::Value;

use super::{Ctx, ToolResult};
use crate::timefmt;

pub(crate) const MIN: i64 = 60_000;
pub(crate) const HOUR: i64 = 60 * MIN;

pub(crate) struct Home {
    dir: tempfile::TempDir,
    /// Noon of Wednesday 2026-06-17, local time.
    pub now: i64,
}

impl Home {
    pub fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
            now: timefmt::parse_time("2026-06-17T12:00", 0).unwrap(),
        }
    }

    /// A call without an agent name and without an MCP client.
    pub fn ctx(&self) -> Ctx {
        Ctx {
            db_path: self.dir.path().join("time.db"),
            settings_path: self.dir.path().join("settings.json"),
            pipe: r"\\.\pipe\Chronicle.test.cli-nobody-listens".to_string(),
            agent: None,
            client: None,
            now: self.now,
        }
    }

    /// A call by an agent started with `--agent <name>`.
    pub fn ctx_as(&self, agent: &str) -> Ctx {
        Ctx {
            agent: Some(agent.to_string()),
            ..self.ctx()
        }
    }

    pub fn call(&self, tool: &str, args: Value) -> ToolResult {
        super::call(&self.ctx(), tool, &args)
    }

    pub fn db(&self) -> TimeDb {
        TimeDb::open(&self.ctx().db_path).unwrap()
    }

    /// Change the settings file, as the viewer would.
    pub fn settings(&self, change: impl FnOnce(&mut Settings)) {
        let path = self.ctx().settings_path;
        let mut settings = Settings::load_from(&path);
        change(&mut settings);
        settings.save_to(&path).unwrap();
    }

    /// An activity period; times are relative to `now`.
    pub fn span(&self, start: i64, end: i64, app: &str, app_name: &str, title: &str) {
        let db = self.db();
        let id = db
            .span_open(&NewSpan {
                start_ts: self.now + start,
                app: app.into(),
                app_name: app_name.into(),
                title: title.into(),
            })
            .unwrap();
        db.span_touch(id, self.now + end).unwrap();
    }

    /// A finished entry; times are relative to `now`. Returns its id.
    pub fn entry(&self, start: i64, end: i64, owner: &str, project_id: Option<i64>) -> i64 {
        self.db()
            .entry_add(
                &NewEntry {
                    start_ts: self.now + start,
                    end_ts: Some(self.now + end),
                    project_id,
                    description: String::new(),
                    owner: owner.into(),
                    created_by: owner.into(),
                },
                self.now,
            )
            .unwrap()
            .id
    }
}
