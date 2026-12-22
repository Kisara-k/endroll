//! The functions every app offers, as types. Frozen: `docs/INTERFACES.md` section 4.4.
//! Apps serve `app_tools()` unchanged and parse arguments with these types.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::ToolDef;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Waiting,
    Working,
    NeedsAnswer,
    NeedsApproval,
    ReviewReady,
    Done,
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Review {
    /// The user's own words asked to skip the review.
    Skip,
    /// The user's own words asked to check first.
    Ask,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub kind: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// `what` for read, `name` for workflows and actions.
    pub name: String,
    pub description: String,
    /// JSON Schema of its arguments.
    pub args: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingInfo {
    pub key: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    #[serde(default)]
    pub secret: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Describe {
    pub app: String,
    pub version: String,
    pub read: Vec<Entry>,
    pub workflows: Vec<Entry>,
    pub actions: Vec<Entry>,
    pub settings: Vec<SettingInfo>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ReadArgs {
    pub what: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorkflowArgs {
    pub name: String,
    /// Follows the workflow's `args`; also accepts `user_words`, `review`, `preset`, `files`.
    #[serde(default)]
    pub input: Value,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RequestArgs {
    /// The request worded for the application.
    pub text: String,
    /// The user's own words, filled by the caller's program, never by a model.
    pub user_words: String,
    /// With `resume` false: a follow-up to that request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[serde(default)]
    pub resume: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// Absolute paths; copied when the request is accepted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<Review>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Accepted {
    pub request_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnswerArg {
    pub question_id: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProgressArgs {
    pub request_id: String,
    /// Long poll: return early when the state changes. At most 25000.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<AnswerArg>,
    #[serde(default)]
    pub cancel: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionKind {
    Fact,
    Choice,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Question {
    pub id: String,
    pub text: String,
    pub kind: QuestionKind,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub request_id: String,
    pub state: State,
    pub summary: String,
    /// The answer, when the request was a question.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question: Option<Question>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_id: Option<String>,
    /// How many changes the request has made so far.
    pub changes: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorBody>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpenArgs {
    /// `item`, `review`, `setting`, `history` or `request`.
    pub what: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SettingsArgs {
    /// `list`, `get` or `set`.
    pub op: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HistoryArgs {
    /// `list`, `undo_change`, `undo_request` or `undo_some`.
    pub op: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionArgs {
    pub name: String,
    #[serde(default)]
    pub args: Value,
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> ToolDef {
    ToolDef {
        name: name.to_string(),
        description: description.to_string(),
        schema: json!({ "type": "object", "properties": properties, "required": required }),
    }
}

/// The nine tools, in a fixed order. Every app serves exactly these.
pub fn app_tools() -> Vec<ToolDef> {
    let s = || json!({ "type": "string" });
    vec![
        tool(
            "describe",
            "Lists what this application offers: what can be read, its workflows, its actions and its settings.",
            json!({}),
            &[],
        ),
        tool(
            "read",
            "Reads or searches the application's data. `what` is one of the names from describe.",
            json!({ "what": s(), "id": s(), "query": s(), "limit": { "type": "integer" }, "cursor": s() }),
            &["what"],
        ),
        tool(
            "workflow",
            "Starts one of the application's workflows. Returns a request_id to follow with progress.",
            json!({ "name": s(), "input": { "type": "object" } }),
            &["name"],
        ),
        tool(
            "request",
            "Hands a request to the application's own AI, which does the work. With request_id it is a follow-up to that request, or continues it when resume is true.",
            json!({
                "text": s(), "user_words": s(), "request_id": s(), "resume": { "type": "boolean" },
                "background": s(), "files": { "type": "array", "items": s() },
                "review": { "type": "string", "enum": ["skip", "ask"] }, "preset": s()
            }),
            &["text", "user_words"],
        ),
        tool(
            "progress",
            "Returns the state of a request; can wait for a change, answer its question or cancel it.",
            json!({
                "request_id": s(), "wait_ms": { "type": "integer" },
                "answer": { "type": "object", "properties": { "question_id": s(), "text": s() },
                            "required": ["question_id", "text"] },
                "cancel": { "type": "boolean" }
            }),
            &["request_id"],
        ),
        tool(
            "open",
            "Shows something in the application's window and brings it forward.",
            json!({ "what": { "type": "string", "enum": ["item", "review", "setting", "history", "request"] }, "id": s() }),
            &["what"],
        ),
        tool(
            "settings",
            "Lists, reads or changes the application's settings.",
            json!({ "op": { "type": "string", "enum": ["list", "get", "set"] }, "key": s(), "value": {} }),
            &["op"],
        ),
        tool(
            "history",
            "Lists changes made in the application, or undoes one change, some changes or everything a request did.",
            json!({
                "op": { "type": "string", "enum": ["list", "undo_change", "undo_request", "undo_some"] },
                "request_id": s(), "id": s(), "ids": { "type": "array", "items": s() },
                "limit": { "type": "integer" }, "cursor": s()
            }),
            &["op"],
        ),
        tool(
            "action",
            "Does one of the application's direct actions, by name from describe.",
            json!({ "name": s(), "args": { "type": "object" } }),
            &["name"],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nine_tools_in_order() {
        let names: Vec<String> = app_tools().into_iter().map(|t| t.name).collect();
        assert_eq!(
            names,
            [
                "describe", "read", "workflow", "request", "progress", "open", "settings",
                "history", "action"
            ]
        );
    }

    #[test]
    fn states_use_snake_case() {
        assert_eq!(
            serde_json::to_string(&State::ReviewReady).unwrap(),
            "\"review_ready\""
        );
        assert_eq!(serde_json::to_string(&Review::Skip).unwrap(), "\"skip\"");
    }

    #[test]
    fn request_args_need_only_text_and_user_words() {
        let a: RequestArgs =
            serde_json::from_str(r#"{"text":"Add this","user_words":"put it in"}"#).unwrap();
        assert!(!a.resume && a.files.is_empty() && a.review.is_none());
    }
}
