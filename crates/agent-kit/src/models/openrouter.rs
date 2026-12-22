//! OpenRouter's chat completions API (openrouter.ai/docs, checked 2026-12-22).
use serde_json::{Map, Value, json};

use super::http::{self, Call, ModelInfo, Turn, TurnRequest};
use super::{Error, Result};

pub(super) const URL: &str = "https://openrouter.ai/api/v1";
const EFFORTS: [&str; 7] = ["max", "xhigh", "high", "medium", "low", "minimal", "none"];

pub(super) struct OpenRouter {
    pub client: reqwest::Client,
    pub base: String,
    pub key: String,
}

impl OpenRouter {
    fn unreachable(e: reqwest::Error) -> Error {
        Error::NotConnected(format!("OpenRouter could not be reached: {e}"))
    }

    async fn checked(&self, response: reqwest::Response) -> Result<reqwest::Response> {
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        let body = response.text().await.unwrap_or_default();
        let text = http::error_text(&body).replace(&self.key, "[key]");
        Err(if status.as_u16() == 401 {
            Error::NotConnected("OpenRouter did not accept the key.".into())
        } else {
            Error::Provider(format!("OpenRouter error {}: {text}", status.as_u16()))
        })
    }

    async fn get(&self, path: &str) -> Result<Value> {
        let response = self
            .client
            .get(format!("{}{path}", self.base))
            .bearer_auth(&self.key)
            .send()
            .await
            .map_err(Self::unreachable)?;
        self.checked(response)
            .await?
            .json()
            .await
            .map_err(|e| Error::Provider(format!("OpenRouter sent an unreadable reply: {e}")))
    }

    pub async fn check_key(&self) -> Result<()> {
        self.get("/key").await.map(|_| ())
    }

    pub async fn models(&self) -> Result<Vec<(String, ModelInfo)>> {
        let body = self.get("/models").await?;
        let list = body["data"].as_array().cloned().unwrap_or_default();
        Ok(list.iter().filter_map(model).collect())
    }

    pub async fn turn(
        &self,
        req: TurnRequest<'_>,
        on_text: &(dyn Fn(&str) + Send + Sync),
    ) -> Result<Turn> {
        let response = self
            .client
            .post(format!("{}/chat/completions", self.base))
            .bearer_auth(&self.key)
            .json(&body(&req))
            .send()
            .await
            .map_err(Self::unreachable)?;
        let response = self.checked(response).await?;
        let mut stream = Stream::default();
        http::each_line(response, |line| stream.line(line, on_text)).await?;
        Ok(stream.finish())
    }
}

fn model(entry: &Value) -> Option<(String, ModelInfo)> {
    let id = entry["id"].as_str()?.to_string();
    let supported = entry["supported_parameters"].as_array();
    let has = |name: &str| supported.map(|s| s.iter().any(|p| p == name));
    let reasoning_levels = match entry.get("reasoning") {
        Some(Value::Object(r)) => {
            Some(match r.get("supported_efforts").and_then(Value::as_array) {
                Some(list) => list
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect(),
                // No list means every level is accepted.
                None => EFFORTS.map(str::to_string).to_vec(),
            })
        }
        _ => supported.map(|_| Vec::new()),
    };
    Some((
        id,
        ModelInfo {
            reasoning_levels,
            tools: has("tools"),
            schema: has("structured_outputs"),
        },
    ))
}

/// Strict mode is only accepted for schemas that require every property and allow no other.
fn is_strict(schema: &Value) -> bool {
    match schema {
        Value::Object(map) => {
            if let Some(Value::Object(properties)) = map.get("properties") {
                let required = map.get("required").and_then(Value::as_array);
                let all = properties
                    .keys()
                    .all(|k| required.is_some_and(|r| r.iter().any(|v| v == k.as_str())));
                if !all || map.get("additionalProperties") != Some(&Value::Bool(false)) {
                    return false;
                }
            }
            map.values().all(is_strict)
        }
        Value::Array(list) => list.iter().all(is_strict),
        _ => true,
    }
}

fn body(req: &TurnRequest<'_>) -> Value {
    let mut body = json!({
        "model": req.model,
        "messages": req.messages,
        "stream": true,
        "provider": {"require_parameters": true, "data_collection": "deny"},
    });
    let mut tools = http::function_tools(req.tools);
    if req.web_search {
        tools.push(json!({"type": "openrouter:web_search"}));
    }
    if !tools.is_empty() {
        body["tools"] = Value::Array(tools);
    }
    if let Some(effort) = req.reasoning {
        body["reasoning"] = json!({"effort": effort});
    }
    if let Some(schema) = req.schema {
        body["response_format"] = json!({"type": "json_schema", "json_schema": {
            "name": "answer", "strict": is_strict(schema), "schema": schema}});
    }
    if let Some(max) = req.max_output_tokens {
        body["max_tokens"] = json!(max);
    }
    body
}

#[derive(Default)]
struct Partial {
    id: String,
    name: String,
    arguments: String,
}

#[derive(Default)]
struct Stream {
    turn: Turn,
    calls: Vec<(u64, Partial)>,
    reasoning: Vec<Map<String, Value>>,
}

impl Stream {
    /// One server-sent event line. `false` ends the stream.
    fn line(&mut self, line: &str, on_text: &(dyn Fn(&str) + Send + Sync)) -> Result<bool> {
        let Some(data) = line.strip_prefix("data:").map(str::trim) else {
            return Ok(true);
        };
        if data == "[DONE]" {
            return Ok(false);
        }
        let chunk: Value = serde_json::from_str(data)
            .map_err(|e| Error::Provider(format!("OpenRouter sent an unreadable reply: {e}")))?;
        if !chunk["error"].is_null() {
            return Err(Error::Provider(format!(
                "OpenRouter error: {}",
                http::error_text(data)
            )));
        }
        if let Some(usage) = chunk["usage"].as_object() {
            let count = |k: &str| usage.get(k).and_then(Value::as_u64).unwrap_or(0);
            self.turn.usage.input_tokens = count("prompt_tokens");
            self.turn.usage.output_tokens = count("completion_tokens");
        }
        let delta = &chunk["choices"][0]["delta"];
        if let Some(text) = delta["content"].as_str().filter(|t| !t.is_empty()) {
            self.turn.text.push_str(text);
            on_text(text);
        }
        for part in delta["tool_calls"].as_array().into_iter().flatten() {
            let index = part["index"].as_u64().unwrap_or(0);
            let at = match self.calls.iter().position(|(i, _)| *i == index) {
                Some(at) => at,
                None => {
                    self.calls.push((index, Partial::default()));
                    self.calls.len() - 1
                }
            };
            let call = &mut self.calls[at].1;
            if let Some(id) = part["id"].as_str() {
                call.id = id.to_string();
            }
            if let Some(name) = part["function"]["name"].as_str() {
                call.name.push_str(name);
            }
            if let Some(args) = part["function"]["arguments"].as_str() {
                call.arguments.push_str(args);
            }
        }
        for item in delta["reasoning_details"].as_array().into_iter().flatten() {
            if let Some(item) = item.as_object() {
                merge_reasoning(&mut self.reasoning, item);
            }
        }
        Ok(true)
    }

    fn finish(self) -> Turn {
        let mut turn = self.turn;
        let mut sent = Vec::new();
        for (_, call) in self.calls {
            // A search OpenRouter runs itself is only shown, never executed here.
            if call.name.starts_with("openrouter:") {
                if let Ok(args) = serde_json::from_str::<Value>(&call.arguments)
                    && let Some(query) = args["query"].as_str()
                {
                    turn.web_queries.push(query.to_string());
                }
                continue;
            }
            let args = parse_arguments(&call.arguments);
            let arguments = match &args {
                Ok(_) if !call.arguments.trim().is_empty() => call.arguments.clone(),
                _ => "{}".to_string(),
            };
            sent.push(json!({"id": call.id, "type": "function",
                "function": {"name": call.name, "arguments": arguments}}));
            turn.calls.push(Call {
                id: call.id,
                name: call.name,
                args,
            });
        }
        let mut assistant = json!({"role": "assistant", "content": turn.text});
        if !sent.is_empty() {
            assistant["tool_calls"] = Value::Array(sent);
        }
        if !self.reasoning.is_empty() {
            assistant["reasoning_details"] = json!(self.reasoning);
        }
        turn.assistant = assistant;
        turn
    }
}

fn parse_arguments(text: &str) -> std::result::Result<Value, String> {
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    match serde_json::from_str::<Value>(text) {
        Ok(value) if value.is_object() => Ok(value),
        _ => Err(text.to_string()),
    }
}

/// Streamed pieces of one reasoning block share `type` and `index`; their texts are joined.
fn merge_reasoning(blocks: &mut Vec<Map<String, Value>>, item: &Map<String, Value>) {
    let same = blocks.last_mut().filter(|last| {
        last.get("type") == item.get("type") && last.get("index") == item.get("index")
    });
    let Some(last) = same else {
        blocks.push(item.clone());
        return;
    };
    for (key, value) in item {
        match (key.as_str(), last.get_mut(key), value) {
            ("text" | "summary" | "data", Some(Value::String(old)), Value::String(new)) => {
                old.push_str(new);
            }
            (_, _, Value::Null) => {}
            _ => {
                last.insert(key.clone(), value.clone());
            }
        }
    }
}
