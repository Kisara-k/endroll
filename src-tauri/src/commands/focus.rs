//! The focus suite. `src/focus/api.ts` mirrors these.

use end_core::focus::{
    BlockList, BlockListPatch, DayReview, Figures, FocusAction, FocusStatus, GoalChange,
    GoalProgress, NewBlockList, NewSchedule, NewTimeGoal, NewTodo, Schedule, SchedulePatch,
    Session, SessionFilter, SessionPatch, SessionReport, TimeGoal, TimeGoalPatch, Todo, TodoFilter,
    TodoPatch,
};
use tauri::State;

use crate::engine::{
    AppCandidate, BrowserSetup, Caller, Engine, LastSettings, PlannedSession, Result,
};

#[tauri::command]
pub fn focus_action(
    engine: State<Engine>,
    change: FocusAction,
    session: Option<i64>,
) -> Result<FocusStatus> {
    engine.focus_action(change, session)
}

#[tauri::command]
pub fn focus_sessions(engine: State<Engine>, from: i64, to: i64) -> Result<Vec<SessionReport>> {
    engine.focus_sessions(&SessionFilter {
        from: Some(from),
        to: Some(to),
        ..SessionFilter::default()
    })
}

#[tauri::command]
pub fn focus_session_edit(engine: State<Engine>, id: i64, patch: SessionPatch) -> Result<Session> {
    engine.focus_session_edit(id, &patch)
}

#[tauri::command]
pub fn focus_session_goal(engine: State<Engine>, id: i64, change: GoalChange) -> Result<Session> {
    engine.focus_session_goal(id, &change)
}

#[tauri::command]
pub fn focus_session_delete(engine: State<Engine>, id: i64) -> Result<()> {
    engine.focus_session_delete(id).map(drop)
}

#[tauri::command]
pub fn focus_last_settings(engine: State<Engine>) -> Result<Option<LastSettings>> {
    engine.focus_last_settings()
}

#[tauri::command]
pub fn focus_schedules(engine: State<Engine>) -> Result<Vec<PlannedSession>> {
    engine.focus_schedules()
}

#[tauri::command]
pub fn focus_schedule_create(engine: State<Engine>, schedule: NewSchedule) -> Result<Schedule> {
    engine.focus_schedule_create(&schedule)
}

#[tauri::command]
pub fn focus_schedule_update(
    engine: State<Engine>,
    id: i64,
    patch: SchedulePatch,
) -> Result<Schedule> {
    engine.focus_schedule_update(id, &patch)
}

#[tauri::command]
pub fn focus_schedule_delete(engine: State<Engine>, id: i64) -> Result<()> {
    engine.focus_schedule_delete(id).map(drop)
}

#[tauri::command]
pub fn block_lists(engine: State<Engine>) -> Result<Vec<BlockList>> {
    engine.block_lists()
}

#[tauri::command]
pub fn block_list_create(engine: State<Engine>, list: NewBlockList) -> Result<BlockList> {
    engine.block_list_create(&list)
}

#[tauri::command]
pub fn block_list_update(
    engine: State<Engine>,
    id: i64,
    patch: BlockListPatch,
) -> Result<BlockList> {
    engine.block_list_update(id, &patch)
}

#[tauri::command]
pub fn block_list_delete(engine: State<Engine>, id: i64) -> Result<()> {
    engine.block_list_delete(id).map(drop)
}

#[tauri::command]
pub fn block_app_candidates(engine: State<Engine>) -> Result<Vec<AppCandidate>> {
    engine.block_app_candidates()
}

#[tauri::command]
pub fn todos(engine: State<Engine>) -> Result<Vec<Todo>> {
    engine.todos(&TodoFilter::default())
}

#[tauri::command]
pub fn todo_add(engine: State<Engine>, todo: NewTodo) -> Result<Todo> {
    engine.todo_add(&todo)
}

#[tauri::command]
pub fn todo_update(engine: State<Engine>, id: i64, patch: TodoPatch) -> Result<Todo> {
    engine.todo_update(id, &patch)
}

#[tauri::command]
pub fn todo_delete(engine: State<Engine>, id: i64) -> Result<()> {
    engine.todo_delete(id).map(drop)
}

#[tauri::command]
pub fn todo_timer_start(engine: State<Engine>, id: i64) -> Result<()> {
    engine.todo_timer_start(Caller::VIEWER, id).map(drop)
}

#[tauri::command]
pub fn time_goals(engine: State<Engine>) -> Result<Vec<TimeGoal>> {
    engine.time_goals()
}

#[tauri::command]
pub fn time_goal_progress(engine: State<Engine>) -> Result<Vec<GoalProgress>> {
    engine.time_goal_progress()
}

#[tauri::command]
pub fn time_goal_create(engine: State<Engine>, goal: NewTimeGoal) -> Result<TimeGoal> {
    engine.time_goal_create(&goal)
}

#[tauri::command]
pub fn time_goal_update(engine: State<Engine>, id: i64, patch: TimeGoalPatch) -> Result<TimeGoal> {
    engine.time_goal_update(id, &patch)
}

#[tauri::command]
pub fn time_goal_delete(engine: State<Engine>, id: i64) -> Result<()> {
    engine.time_goal_delete(id).map(drop)
}

#[tauri::command]
pub fn day_review(engine: State<Engine>, day: u32) -> Result<DayReview> {
    engine.day_review(day)
}

#[tauri::command]
pub fn day_figures(engine: State<Engine>, from: i64, to: i64) -> Result<Figures> {
    engine.day_figures(from, to)
}

#[tauri::command]
pub fn browser_setup(engine: State<Engine>) -> Vec<BrowserSetup> {
    engine.browser_setup()
}

#[tauri::command]
pub fn browser_register(engine: State<Engine>, exe: String, on: bool) -> Result<Vec<BrowserSetup>> {
    engine.browser_register(&exe, on)
}

#[tauri::command]
pub fn browser_open_folder(engine: State<Engine>) -> Result<()> {
    engine.open_extension_folder()
}
