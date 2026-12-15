//! A local stand-in for the Anthropic API, so the client and the agent can be tested without
//! internet, a key, or money. It answers with scripted replies and records every request.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[derive(Clone)]
pub struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    /// Never answer; keep the connection open.
    silent: bool,
}

impl Reply {
    /// A streamed answer made of these event payloads.
    pub fn sse(events: Vec<String>) -> Reply {
        let body: String = events
            .iter()
            .map(|payload| {
                let kind = serde_json::from_str::<Value>(payload).map(|v| v["type"].as_str().unwrap_or("x").to_string());
                format!("event: {}\ndata: {payload}\n\n", kind.unwrap_or_default())
            })
            .collect();
        Reply {
            status: 200,
            headers: vec![("content-type".into(), "text/event-stream".into())],
            body: body.into_bytes(),
            silent: false,
        }
    }

    pub fn json(status: u16, body: &str) -> Reply {
        Reply { status, headers: vec![("content-type".into(), "application/json".into())], body: body.as_bytes().to_vec(), silent: false }
    }

    pub fn silent() -> Reply {
        Reply { status: 200, headers: vec![], body: vec![], silent: true }
    }

    pub fn with_header(mut self, name: &str, value: &str) -> Reply {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }
}

#[derive(Debug, Clone)]
pub struct Recorded {
    pub path: String,
    headers: HashMap<String, String>,
    pub body: String,
}

impl Recorded {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(&name.to_lowercase()).map(String::as_str)
    }

    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or(Value::Null)
    }
}

pub struct FakeApi {
    pub base_url: String,
    recorded: Arc<Mutex<Vec<Recorded>>>,
}

impl FakeApi {
    pub async fn start(replies: Vec<Reply>) -> FakeApi {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let base_url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let recorded = Arc::new(Mutex::new(Vec::new()));
        let queue = Arc::new(Mutex::new(replies.into_iter().collect::<std::collections::VecDeque<_>>()));
        let log = recorded.clone();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let (queue, log) = (queue.clone(), log.clone());
                tokio::spawn(async move {
                    let _ = serve(socket, queue, log).await;
                });
            }
        });
        FakeApi { base_url, recorded }
    }

    pub fn requests(&self) -> Vec<Recorded> {
        self.recorded.lock().unwrap().clone()
    }
}

async fn serve(
    mut socket: TcpStream,
    queue: Arc<Mutex<std::collections::VecDeque<Reply>>>,
    log: Arc<Mutex<Vec<Recorded>>>,
) -> std::io::Result<()> {
    let mut data = Vec::new();
    let mut buf = [0u8; 8192];
    let header_end = loop {
        if let Some(pos) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        let n = socket.read(&mut buf).await?;
        if n == 0 {
            return Ok(());
        }
        data.extend_from_slice(&buf[..n]);
    };
    let head = String::from_utf8_lossy(&data[..header_end]).to_string();
    let mut lines = head.lines();
    let path = lines.next().unwrap_or_default().split_whitespace().nth(1).unwrap_or_default().to_string();
    let headers: HashMap<String, String> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string()))
        .collect();
    let length: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    while data.len() < header_end + length {
        let n = socket.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
    }
    let body = String::from_utf8_lossy(&data[header_end..]).to_string();
    log.lock().unwrap().push(Recorded { path, headers, body });

    let reply = queue.lock().unwrap().pop_front();
    let Some(reply) = reply else {
        return socket.write_all(b"HTTP/1.1 500 Internal Server Error\r\nconnection: close\r\ncontent-length: 0\r\n\r\n").await;
    };
    if reply.silent {
        tokio::time::sleep(Duration::from_secs(30)).await;
        return Ok(());
    }
    let mut head = format!("HTTP/1.1 {} X\r\nconnection: close\r\n", reply.status);
    for (name, value) in &reply.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    socket.write_all(head.as_bytes()).await?;
    socket.write_all(&reply.body).await?;
    socket.shutdown().await
}

fn usage_json(input: u64, output: u64) -> Value {
    json!({"input_tokens": input, "output_tokens": output, "cache_creation_input_tokens": 0, "cache_read_input_tokens": 0})
}

/// One block of a scripted answer.
pub enum Block {
    Text(String),
    Thinking(String),
    /// A tool call whose arguments arrive as this exact JSON text (possibly broken).
    Tool { id: String, name: String, raw_json: String },
}

/// Events of an answer made of `blocks`, ending with `stop_reason`.
pub fn turn_events(blocks: &[Block], stop_reason: &str, input: u64, output: u64) -> Vec<String> {
    let mut events = vec![json!({"type": "message_start", "message": {"usage": usage_json(input, 1)}}).to_string()];
    for (index, block) in blocks.iter().enumerate() {
        match block {
            Block::Text(text) => {
                events.push(json!({"type": "content_block_start", "index": index, "content_block": {"type": "text", "text": ""}}).to_string());
                events.push(json!({"type": "content_block_delta", "index": index, "delta": {"type": "text_delta", "text": text}}).to_string());
            }
            Block::Thinking(signature) => {
                events.push(json!({"type": "content_block_start", "index": index, "content_block": {"type": "thinking", "thinking": ""}}).to_string());
                events.push(json!({"type": "content_block_delta", "index": index, "delta": {"type": "signature_delta", "signature": signature}}).to_string());
            }
            Block::Tool { id, name, raw_json } => {
                events.push(
                    json!({"type": "content_block_start", "index": index, "content_block": {"type": "tool_use", "id": id, "name": name, "input": {}}})
                        .to_string(),
                );
                let (first, rest) = raw_json.split_at(raw_json.len() / 2);
                for piece in [first, rest] {
                    events.push(
                        json!({"type": "content_block_delta", "index": index, "delta": {"type": "input_json_delta", "partial_json": piece}})
                            .to_string(),
                    );
                }
            }
        }
        events.push(json!({"type": "content_block_stop", "index": index}).to_string());
    }
    events.push(json!({"type": "message_delta", "delta": {"stop_reason": stop_reason}, "usage": {"output_tokens": output}}).to_string());
    events.push(json!({"type": "message_stop"}).to_string());
    events
}

/// Events of an answer that is only text and ends the turn.
pub fn text_events(text: &str, input: u64, output: u64) -> Vec<String> {
    turn_events(&[Block::Text(text.to_string())], "end_turn", input, output)
}

/// Events of an answer that calls tools: `(id, name, arguments)`.
pub fn tool_events(calls: &[(&str, &str, Value)], input: u64, output: u64) -> Vec<String> {
    let blocks: Vec<Block> = calls
        .iter()
        .map(|(id, name, args)| Block::Tool { id: id.to_string(), name: name.to_string(), raw_json: args.to_string() })
        .collect();
    turn_events(&blocks, "tool_use", input, output)
}
