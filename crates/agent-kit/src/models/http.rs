//! What OpenRouter and Ollama share. This library runs their tool loop.
use std::time::Duration;

use serde_json::{Value, json};

use super::{Error, Result, Usage, ollama, openrouter};
use crate::{Image, ToolDef, ToolResult};

pub(super) struct TurnRequest<'a> {
    pub model: &'a str,
    pub messages: &'a [Value],
    pub tools: &'a [ToolDef],
    pub reasoning: Option<&'a str>,
    pub schema: Option<&'a Value>,
    pub web_search: bool,
    pub max_output_tokens: Option<u32>,
}

pub(super) struct Call {
    pub id: String,
    pub name: String,
    /// `Err` holds text that was not a JSON object; the model is told instead of running the tool.
    pub args: std::result::Result<Value, String>,
}

#[derive(Default)]
pub(super) struct Turn {
    pub text: String,
    pub calls: Vec<Call>,
    /// The assistant message to send back with the tool results.
    pub assistant: Value,
    pub usage: Usage,
    pub web_queries: Vec<String>,
}

/// What the provider says about a model. `None` means not known.
#[derive(Default)]
pub(super) struct ModelInfo {
    pub reasoning_levels: Option<Vec<String>>,
    pub tools: Option<bool>,
    pub schema: Option<bool>,
}

pub(super) enum Http {
    OpenRouter(openrouter::OpenRouter),
    Ollama(ollama::Ollama),
}

impl Http {
    pub async fn turn(
        &self,
        req: TurnRequest<'_>,
        on_text: &(dyn Fn(&str) + Send + Sync),
    ) -> Result<Turn> {
        match self {
            Http::OpenRouter(p) => p.turn(req, on_text).await,
            Http::Ollama(p) => p.turn(req, on_text).await,
        }
    }

    pub async fn model_info(&self, model: &str) -> ModelInfo {
        match self {
            Http::OpenRouter(p) => p
                .models()
                .await
                .ok()
                .and_then(|all| all.into_iter().find(|(id, _)| id == model))
                .map(|(_, info)| info)
                .unwrap_or_default(),
            Http::Ollama(p) => p.show(model).await.map(|s| s.info).unwrap_or_default(),
        }
    }

    pub fn tool_message(&self, call: &Call, result: &ToolResult) -> Value {
        let content = if result.is_error {
            format!("Error: {}", result.content)
        } else {
            result.content.clone()
        };
        match self {
            Http::OpenRouter(_) => {
                json!({"role": "tool", "tool_call_id": call.id, "content": content})
            }
            Http::Ollama(_) => {
                json!({"role": "tool", "tool_name": call.name, "content": content})
            }
        }
    }
}

impl Http {
    /// Tool messages hold only text with these two, so pictures follow as a message of their own.
    pub fn image_message(&self, images: &[Image]) -> Value {
        let text = "The pictures from the tool results above, in their order.";
        match self {
            Http::OpenRouter(_) => {
                let mut content = vec![json!({"type": "text", "text": text})];
                content.extend(images.iter().map(|i| {
                    let url = format!("data:{};base64,{}", i.mime_type, i.data);
                    json!({"type": "image_url", "image_url": {"url": url}})
                }));
                json!({"role": "user", "content": content})
            }
            Http::Ollama(_) => {
                let data: Vec<&str> = images.iter().map(|i| i.data.as_str()).collect();
                json!({"role": "user", "content": text, "images": data})
            }
        }
    }
}

pub(super) fn client(use_proxy: bool) -> Result<reqwest::Client> {
    let builder = reqwest::Client::builder().connect_timeout(Duration::from_secs(10));
    let builder = if use_proxy {
        builder
    } else {
        builder.no_proxy()
    };
    builder
        .build()
        .map_err(|e| Error::Provider(format!("Could not start the connection: {e}")))
}

pub(super) fn function_tools(tools: &[ToolDef]) -> Vec<Value> {
    tools
        .iter()
        .map(|t| {
            json!({"type": "function", "function": {
                "name": t.name, "description": t.description, "parameters": t.schema}})
        })
        .collect()
}

/// The message of an error body, shortened.
pub(super) fn error_text(body: &str) -> String {
    let parsed: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let text = parsed["error"]["message"]
        .as_str()
        .or_else(|| parsed["error"].as_str())
        .unwrap_or(body);
    text.trim().chars().take(400).collect()
}

/// Calls `line` for each full line of a streamed body.
pub(super) async fn each_line(
    mut response: reqwest::Response,
    mut line: impl FnMut(&str) -> Result<bool>,
) -> Result<()> {
    let mut buffer: Vec<u8> = Vec::new();
    loop {
        let chunk = response
            .chunk()
            .await
            .map_err(|e| Error::Provider(format!("The connection to the model broke: {e}")))?;
        let done = chunk.is_none();
        match chunk {
            Some(bytes) => buffer.extend_from_slice(&bytes),
            None => buffer.push(b'\n'),
        }
        while let Some(end) = buffer.iter().position(|b| *b == b'\n') {
            let bytes: Vec<u8> = buffer.drain(..=end).collect();
            let text = String::from_utf8_lossy(&bytes);
            if !line(text.trim_end())? {
                return Ok(());
            }
        }
        if done {
            return Err(Error::Provider(
                "The model's answer ended before it was complete.".into(),
            ));
        }
    }
}
