//! Reads the Messages API stream (server-sent events) and rebuilds the assistant message.
//!
//! The message is rebuilt block by block as JSON, exactly as the API sent it: thinking blocks
//! keep their signature and every other block type is kept untouched, because the whole message
//! must be sent back unchanged on the next request.

use std::collections::{HashMap, HashSet};

use serde_json::Value;

use super::usage::Usage;

/// Cuts a byte stream into the `data:` payloads of its events.
#[derive(Default)]
pub struct SseDecoder {
    buffer: Vec<u8>,
}

impl SseDecoder {
    /// Adds received bytes; returns the payload of every event that is now complete.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.buffer.extend_from_slice(bytes);
        let mut payloads = Vec::new();
        while let Some((end, gap)) = find_event_end(&self.buffer) {
            let raw: Vec<u8> = self.buffer.drain(..end + gap).collect();
            if let Some(payload) = data_of(&raw[..end]) {
                payloads.push(payload);
            }
        }
        payloads
    }
}

/// Position of the first blank line (the end of an event) and the length of that separator.
fn find_event_end(buffer: &[u8]) -> Option<(usize, usize)> {
    (0..buffer.len()).find_map(|i| {
        if buffer[i..].starts_with(b"\r\n\r\n") {
            Some((i, 4))
        } else if buffer[i..].starts_with(b"\n\n") {
            Some((i, 2))
        } else {
            None
        }
    })
}

fn data_of(event: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(event);
    let lines: Vec<&str> = text
        .lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .map(|rest| rest.strip_prefix(' ').unwrap_or(rest))
        .collect();
    if lines.is_empty() {
        None
    } else {
        Some(lines.join("\n"))
    }
}

/// Something worth showing while the answer is still being written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    /// A tool call starts (its name).
    ToolStart(String),
    /// A piece of the visible answer.
    Text(String),
}

/// One finished answer from the model.
#[derive(Debug, Clone, Default)]
pub struct Turn {
    /// The content blocks, ready to be sent back as the assistant message.
    pub content: Vec<Value>,
    pub stop_reason: Option<String>,
    pub stop_details: Option<Value>,
    pub usage: Usage,
    /// Tool calls whose arguments were not valid JSON: id → the text received.
    pub invalid_inputs: HashMap<String, String>,
}

impl Turn {
    pub fn tool_uses(&self) -> impl Iterator<Item = &Value> {
        self.content.iter().filter(|b| b["type"] == "tool_use")
    }

    pub fn text(&self) -> String {
        self.content
            .iter()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[derive(Default)]
pub struct TurnBuilder {
    turn: Turn,
    partial_inputs: HashMap<usize, String>,
    finished: bool,
    /// Blocks whose arguments are streamed as JSON text.
    streamed_inputs: HashSet<usize>,
}

impl TurnBuilder {
    pub fn is_finished(&self) -> bool {
        self.finished
    }

    pub fn finish(self) -> Turn {
        self.turn
    }

    /// Applies one event payload. `Err` is an error event sent by the API itself.
    pub fn apply(&mut self, payload: &str, mut note: impl FnMut(Note)) -> Result<(), StreamError> {
        let event: Value = serde_json::from_str(payload).map_err(|e| StreamError::Garbled(e.to_string()))?;
        match event["type"].as_str().unwrap_or_default() {
            "message_start" => self.turn.usage.merge(&event["message"]["usage"]),
            "content_block_start" => self.start_block(&event, &mut note),
            "content_block_delta" => self.apply_delta(&event, &mut note),
            "content_block_stop" => self.stop_block(&event),
            "message_delta" => {
                if let Some(reason) = event["delta"]["stop_reason"].as_str() {
                    self.turn.stop_reason = Some(reason.to_string());
                }
                if !event["delta"]["stop_details"].is_null() {
                    self.turn.stop_details = Some(event["delta"]["stop_details"].clone());
                }
                self.turn.usage.merge(&event["usage"]);
            }
            "message_stop" => self.finished = true,
            "error" => return Err(StreamError::Api(event["error"].clone())),
            _ => {}
        }
        Ok(())
    }

    fn index_of(event: &Value) -> usize {
        event["index"].as_u64().unwrap_or(0) as usize
    }

    fn start_block(&mut self, event: &Value, note: &mut impl FnMut(Note)) {
        let index = Self::index_of(event);
        let block = event["content_block"].clone();
        if block["type"] == "tool_use" {
            note(Note::ToolStart(block["name"].as_str().unwrap_or_default().to_string()));
        }
        if matches!(block["type"].as_str(), Some("tool_use" | "server_tool_use")) {
            self.streamed_inputs.insert(index);
        }
        while self.turn.content.len() <= index {
            self.turn.content.push(Value::Null);
        }
        self.turn.content[index] = block;
    }

    fn apply_delta(&mut self, event: &Value, note: &mut impl FnMut(Note)) {
        let index = Self::index_of(event);
        let delta = &event["delta"];
        let Some(block) = self.turn.content.get_mut(index) else { return };
        match delta["type"].as_str().unwrap_or_default() {
            "text_delta" => {
                let piece = delta["text"].as_str().unwrap_or_default();
                append(block, "text", piece);
                note(Note::Text(piece.to_string()));
            }
            "thinking_delta" => append(block, "thinking", delta["thinking"].as_str().unwrap_or_default()),
            "signature_delta" => append(block, "signature", delta["signature"].as_str().unwrap_or_default()),
            "input_json_delta" => self
                .partial_inputs
                .entry(index)
                .or_default()
                .push_str(delta["partial_json"].as_str().unwrap_or_default()),
            _ => {}
        }
    }

    fn stop_block(&mut self, event: &Value) {
        let index = Self::index_of(event);
        if !self.streamed_inputs.contains(&index) {
            return;
        }
        let raw = self.partial_inputs.remove(&index).unwrap_or_default();
        let Some(block) = self.turn.content.get_mut(index) else { return };
        // A tool call without arguments streams no text at all.
        let parsed = if raw.trim().is_empty() { Ok(Value::Object(Default::default())) } else { serde_json::from_str::<Value>(&raw) };
        match parsed {
            Ok(input) if input.is_object() => block["input"] = input,
            _ => {
                block["input"] = Value::Object(Default::default());
                if let Some(id) = block["id"].as_str() {
                    self.turn.invalid_inputs.insert(id.to_string(), raw);
                }
            }
        }
    }
}

fn append(block: &mut Value, field: &str, piece: &str) {
    let current = block[field].as_str().unwrap_or_default().to_string();
    block[field] = Value::String(current + piece);
}

#[derive(Debug)]
pub enum StreamError {
    /// The API reported an error inside the stream.
    Api(Value),
    /// An event that is not JSON.
    Garbled(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(events: &[&str]) -> (Turn, Vec<Note>) {
        let mut builder = TurnBuilder::default();
        let mut notes = Vec::new();
        for event in events {
            builder.apply(event, |n| notes.push(n)).unwrap();
        }
        (builder.finish(), notes)
    }

    #[test]
    fn decoder_returns_events_split_across_chunks() {
        let mut decoder = SseDecoder::default();

        let first = decoder.push(b"event: ping\ndata: {\"type\":\"pi");
        let second = decoder.push(b"ng\"}\n\nevent: x\ndata: {\"a\":1}\n\n");

        assert!(first.is_empty());
        assert_eq!(second, vec![r#"{"type":"ping"}"#, r#"{"a":1}"#]);
    }

    #[test]
    fn decoder_understands_windows_line_endings() {
        let mut decoder = SseDecoder::default();

        let payloads = decoder.push(b"event: a\r\ndata: {\"n\":1}\r\n\r\n");

        assert_eq!(payloads, vec![r#"{"n":1}"#]);
    }

    #[test]
    fn rebuilds_text_and_reads_usage_and_stop_reason() {
        let (turn, notes) = feed(&[
            r#"{"type":"message_start","message":{"usage":{"input_tokens":10,"cache_read_input_tokens":4,"output_tokens":1}}}"#,
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Bon"}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"jour"}}"#,
            r#"{"type":"content_block_stop","index":0}"#,
            r#"{"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":7}}"#,
            r#"{"type":"message_stop"}"#,
        ]);

        assert_eq!(turn.text(), "Bonjour");
        assert_eq!(turn.stop_reason.as_deref(), Some("end_turn"));
        assert_eq!((turn.usage.input, turn.usage.cache_read, turn.usage.output), (10, 4, 7));
        assert_eq!(notes, vec![Note::Text("Bon".into()), Note::Text("jour".into())]);
    }

    #[test]
    fn rebuilds_a_tool_call_from_json_fragments() {
        let (turn, notes) = feed(&[
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t1","name":"write_file","input":{}}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"path\":\"a.svg\","}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"\"content\":\"<svg/>\"}"}}"#,
            r#"{"type":"content_block_stop","index":0}"#,
        ]);

        let call = turn.tool_uses().next().unwrap();
        assert_eq!(call["input"]["path"], "a.svg");
        assert_eq!(call["input"]["content"], "<svg/>");
        assert!(turn.invalid_inputs.is_empty());
        assert_eq!(notes, vec![Note::ToolStart("write_file".into())]);
    }

    #[test]
    fn a_tool_call_without_arguments_gets_an_empty_object() {
        let (turn, _) = feed(&[
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t1","name":"list_dir","input":{}}}"#,
            r#"{"type":"content_block_stop","index":0}"#,
        ]);

        assert_eq!(turn.tool_uses().next().unwrap()["input"], serde_json::json!({}));
        assert!(turn.invalid_inputs.is_empty());
    }

    #[test]
    fn broken_tool_arguments_are_reported_not_guessed() {
        let (turn, _) = feed(&[
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t9","name":"write_file","input":{}}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"path\":\"a.svg\",\"content\":\"<sv"}}"#,
            r#"{"type":"content_block_stop","index":0}"#,
        ]);

        assert_eq!(turn.invalid_inputs.get("t9").map(String::as_str), Some(r#"{"path":"a.svg","content":"<sv"#));
        assert_eq!(turn.tool_uses().next().unwrap()["input"], serde_json::json!({}));
    }

    #[test]
    fn keeps_the_signature_of_a_thinking_block() {
        let (turn, _) = feed(&[
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"EqQB"}}"#,
            r#"{"type":"content_block_stop","index":0}"#,
        ]);

        assert_eq!(turn.content[0], serde_json::json!({"type":"thinking","thinking":"","signature":"EqQB"}));
    }

    #[test]
    fn unknown_block_types_are_kept_as_they_came() {
        let (turn, _) = feed(&[
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"redacted_thinking","data":"abc"}}"#,
            r#"{"type":"content_block_stop","index":0}"#,
        ]);

        assert_eq!(turn.content[0], serde_json::json!({"type":"redacted_thinking","data":"abc"}));
    }

    #[test]
    fn an_error_event_is_returned_as_an_error() {
        let mut builder = TurnBuilder::default();

        let err = builder
            .apply(r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#, |_| {})
            .unwrap_err();

        assert!(matches!(err, StreamError::Api(v) if v["type"] == "overloaded_error"));
    }

    #[test]
    fn ignores_pings_and_unknown_events() {
        let (turn, _) = feed(&[r#"{"type":"ping"}"#, r#"{"type":"something_new"}"#]);

        assert!(turn.content.is_empty());
    }
}
