//! Ollama's `/api/chat` (docs.ollama.com, checked 2026-12-22). The context length is not sent.
use serde_json::{Value, json};

use super::http::{self, Call, ModelInfo, Turn, TurnRequest};
use super::{Error, Result};

pub(super) struct Ollama {
    pub client: reqwest::Client,
    pub base: String,
}

pub(super) struct Show {
    pub info: ModelInfo,
    /// `num_ctx` when the model sets one.
    pub context_length: Option<u64>,
}

impl Ollama {
    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base.trim_end_matches('/'))
    }

    async fn send(&self, request: reqwest::RequestBuilder) -> Result<reqwest::Response> {
        let response = request.send().await.map_err(|_| {
            Error::NotConnected(format!("Ollama is not reachable at {}.", self.base))
        })?;
        let status = response.status();
        if status.is_success() {
            return Ok(response);
        }
        let body = response.text().await.unwrap_or_default();
        Err(Error::Provider(format!(
            "Ollama error {}: {}",
            status.as_u16(),
            http::error_text(&body)
        )))
    }

    async fn json(&self, request: reqwest::RequestBuilder) -> Result<Value> {
        self.send(request)
            .await?
            .json()
            .await
            .map_err(|e| Error::Provider(format!("Ollama sent an unreadable reply: {e}")))
    }

    pub async fn names(&self) -> Result<Vec<String>> {
        let body = self.json(self.client.get(self.url("/api/tags"))).await?;
        Ok(body["models"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|m| m["name"].as_str().map(str::to_string))
            .collect())
    }

    pub async fn show(&self, model: &str) -> Result<Show> {
        let request = self
            .client
            .post(self.url("/api/show"))
            .json(&json!({"model": model}));
        let body = self.json(request).await?;
        let tools = body["capabilities"]
            .as_array()
            .map(|c| c.iter().any(|v| v == "tools"));
        // Switches are offered as the levels "on" and "off".
        let reasoning_levels = body["thinking"]["values"].as_array().map(|values| {
            values
                .iter()
                .filter_map(|v| match v {
                    Value::Bool(true) => Some("on".to_string()),
                    Value::Bool(false) => Some("off".to_string()),
                    other => other.as_str().map(str::to_string),
                })
                .collect()
        });
        let context_length = body["parameters"].as_str().and_then(|text| {
            text.lines().find_map(|line| {
                let mut words = line.split_whitespace();
                (words.next() == Some("num_ctx"))
                    .then(|| words.next()?.parse().ok())
                    .flatten()
            })
        });
        Ok(Show {
            info: ModelInfo {
                reasoning_levels,
                tools,
                schema: None,
            },
            context_length,
        })
    }

    pub async fn turn(
        &self,
        req: TurnRequest<'_>,
        on_text: &(dyn Fn(&str) + Send + Sync),
    ) -> Result<Turn> {
        let response = self
            .send(self.client.post(self.url("/api/chat")).json(&body(&req)))
            .await?;
        let mut turn = Turn::default();
        let mut thinking = String::new();
        let mut calls = Vec::new();
        http::each_line(response, |line| {
            if line.is_empty() {
                return Ok(true);
            }
            let chunk: Value = serde_json::from_str(line)
                .map_err(|e| Error::Provider(format!("Ollama sent an unreadable reply: {e}")))?;
            if !chunk["error"].is_null() {
                return Err(Error::Provider(format!(
                    "Ollama error: {}",
                    http::error_text(line)
                )));
            }
            let message = &chunk["message"];
            if let Some(text) = message["content"].as_str().filter(|t| !t.is_empty()) {
                turn.text.push_str(text);
                on_text(text);
            }
            thinking.push_str(message["thinking"].as_str().unwrap_or_default());
            calls.extend(
                message["tool_calls"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .cloned(),
            );
            if chunk["done"] == true {
                turn.usage.input_tokens = chunk["prompt_eval_count"].as_u64().unwrap_or(0);
                turn.usage.output_tokens = chunk["eval_count"].as_u64().unwrap_or(0);
                return Ok(false);
            }
            Ok(true)
        })
        .await?;

        let mut assistant = json!({"role": "assistant", "content": turn.text});
        if !thinking.is_empty() {
            assistant["thinking"] = json!(thinking);
        }
        if !calls.is_empty() {
            assistant["tool_calls"] = json!(calls);
        }
        turn.assistant = assistant;
        turn.calls = calls
            .iter()
            .enumerate()
            .map(|(index, call)| {
                let arguments = &call["function"]["arguments"];
                Call {
                    id: index.to_string(),
                    name: call["function"]["name"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    args: match arguments {
                        Value::Null => Ok(json!({})),
                        Value::Object(_) => Ok(arguments.clone()),
                        other => Err(other.to_string()),
                    },
                }
            })
            .collect();
        Ok(turn)
    }
}

fn body(req: &TurnRequest<'_>) -> Value {
    let mut body = json!({"model": req.model, "messages": req.messages, "stream": true});
    if !req.tools.is_empty() {
        body["tools"] = json!(http::function_tools(req.tools));
    }
    if let Some(level) = req.reasoning {
        body["think"] = match level {
            "on" => json!(true),
            "off" => json!(false),
            other => json!(other),
        };
    }
    if let Some(schema) = req.schema {
        body["format"] = schema.clone();
    }
    if let Some(max) = req.max_output_tokens {
        body["options"] = json!({"num_predict": max});
    }
    body
}
