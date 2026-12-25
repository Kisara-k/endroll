//! Test doubles: a stand-in HTTP server, keys in memory, and a recording tool host.
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_util::sync::CancellationToken;

use super::{Result, SecretStore};
use crate::{Image, ToolDef, ToolHost, ToolResult};

#[derive(Default)]
pub struct Memory(Mutex<HashMap<String, String>>);

impl SecretStore for Memory {
    fn get(&self, account: &str) -> Result<Option<String>> {
        Ok(self.0.lock().unwrap().get(account).cloned())
    }
    fn set(&self, account: &str, value: &str) -> Result<()> {
        self.0.lock().unwrap().insert(account.into(), value.into());
        Ok(())
    }
    fn delete(&self, account: &str) -> Result<()> {
        self.0.lock().unwrap().remove(account);
        Ok(())
    }
}

#[derive(Clone)]
pub struct Seen {
    pub path: String,
    pub head: String,
    pub body: Value,
}

pub struct Reply {
    status: u16,
    parts: Vec<String>,
    /// Keep the connection open after the parts.
    hang: bool,
}

impl Reply {
    pub fn json(body: Value) -> Self {
        Self::status(200, body)
    }
    pub fn status(status: u16, body: Value) -> Self {
        Reply {
            status,
            parts: vec![body.to_string()],
            hang: false,
        }
    }
    /// OpenRouter's server-sent events.
    pub fn events(chunks: &[Value]) -> Self {
        let mut parts = vec![": OPENROUTER PROCESSING\n\n".to_string()];
        parts.extend(chunks.iter().map(|c| format!("data: {c}\n\n")));
        parts.push("data: [DONE]\n\n".into());
        Reply {
            status: 200,
            parts,
            hang: false,
        }
    }
    /// Ollama's one object per line.
    pub fn lines(chunks: &[Value]) -> Self {
        Reply {
            status: 200,
            parts: chunks.iter().map(|c| format!("{c}\n")).collect(),
            hang: false,
        }
    }
    /// Sends what it has, without the end, and then nothing.
    pub fn stalled(mut self) -> Self {
        if self.parts.last().is_some_and(|p| p.contains("[DONE]")) {
            self.parts.pop();
        }
        self.hang = true;
        self
    }
}

pub struct Server {
    pub url: String,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl Server {
    pub async fn start(handler: impl Fn(&Seen) -> Reply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let seen: Arc<Mutex<Vec<Seen>>> = Arc::default();
        let (record, handler) = (seen.clone(), Arc::new(handler));
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(serve(stream, record.clone(), handler.clone()));
            }
        });
        Self { url, seen }
    }

    pub fn requests(&self, path: &str) -> Vec<Seen> {
        let seen = self.seen.lock().unwrap();
        seen.iter().filter(|s| s.path == path).cloned().collect()
    }
}

async fn serve(
    mut stream: TcpStream,
    record: Arc<Mutex<Vec<Seen>>>,
    handler: Arc<dyn Fn(&Seen) -> Reply + Send + Sync>,
) {
    let mut data = Vec::new();
    let mut chunk = [0u8; 4096];
    let seen = loop {
        let Ok(n @ 1..) = stream.read(&mut chunk).await else {
            return;
        };
        data.extend_from_slice(&chunk[..n]);
        let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&data[..end]).to_lowercase();
        let length: usize = head
            .lines()
            .find_map(|l| l.strip_prefix("content-length:"))
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0);
        if data.len() < end + 4 + length {
            continue;
        }
        let path = head.split_whitespace().nth(1).unwrap_or("").to_string();
        let body = serde_json::from_slice(&data[end + 4..]).unwrap_or(Value::Null);
        break Seen { path, head, body };
    };
    record.lock().unwrap().push(seen.clone());
    let reply = handler(&seen);
    let head = format!(
        "HTTP/1.1 {} X\r\nContent-Type: application/json\r\nConnection: close\r\n\r\n",
        reply.status
    );
    if stream.write_all(head.as_bytes()).await.is_err() {
        return;
    }
    for part in &reply.parts {
        if stream.write_all(part.as_bytes()).await.is_err() {
            return;
        }
        let _ = stream.flush().await;
    }
    if reply.hang {
        tokio::time::sleep(Duration::from_secs(60)).await;
    }
    let _ = stream.shutdown().await;
}

#[derive(Default)]
pub struct Tools {
    pub calls: Mutex<Vec<(String, Value)>>,
    pub finished: Mutex<u32>,
    pub delay: Duration,
    /// Cancelled as soon as a call starts.
    pub cancel_on_call: Option<CancellationToken>,
}

#[async_trait::async_trait]
impl ToolHost for Tools {
    fn tools(&self) -> Vec<ToolDef> {
        vec![ToolDef {
            name: "add".into(),
            description: "Adds two numbers".into(),
            schema: json!({"type": "object", "properties": {"a": {"type": "number"}}}),
        }]
    }

    async fn call(&self, name: &str, args: Value) -> ToolResult {
        self.calls.lock().unwrap().push((name.into(), args));
        if let Some(token) = &self.cancel_on_call {
            token.cancel();
        }
        tokio::time::sleep(self.delay).await;
        *self.finished.lock().unwrap() += 1;
        if name == "add" {
            ToolResult::ok("3")
        } else if name == "look" {
            ToolResult::ok("a photo").with_images(vec![Image {
                mime_type: "image/png".into(),
                data: "AAAA".into(),
            }])
        } else {
            ToolResult::error("no such tool")
        }
    }
}
