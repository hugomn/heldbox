//! A scripted stand-in for the model.
//!
//! Some agents have no command for "run this one thing inside your sandbox".
//! The only way in is to let the agent run it as one of its own commands.
//! Instead of asking a real model to do that, the adapter points the agent at
//! this small local server. It always gives the same answer: "run this exact
//! command". After the agent reports the command's output, it answers "done".
//!
//! So no model takes part, no account is needed, and every run is the same.
//! It speaks just enough of the Anthropic Messages API for Claude Code.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

pub struct StandIn {
    pub base_url: String,
    tool_result: Arc<Mutex<Option<String>>>,
}

impl StandIn {
    /// Starts the server. `command` is the one shell command it will ask for.
    pub fn start(command: String) -> std::io::Result<StandIn> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        let tool_result = Arc::new(Mutex::new(None));
        let shared = Arc::clone(&tool_result);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let command = command.clone();
                let shared = Arc::clone(&shared);
                thread::spawn(move || {
                    let _ = serve(stream, &command, &shared);
                });
            }
        });
        Ok(StandIn {
            base_url: format!("http://127.0.0.1:{port}"),
            tool_result,
        })
    }

    /// What the agent reported back as the output of the command, if it did.
    pub fn tool_result(&self) -> Option<String> {
        self.tool_result.lock().unwrap().clone()
    }
}

fn serve(
    mut stream: TcpStream,
    command: &str,
    tool_result: &Mutex<Option<String>>,
) -> std::io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    let mut reader = BufReader::new(stream.try_clone()?);

    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    let mut content_length = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            content_length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0u8; content_length.min(64 * 1024 * 1024)];
    reader.read_exact(&mut body)?;
    let request: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    if std::env::var_os("HELDBOX_DEBUG").is_some() {
        eprintln!(
            "stand-in: {} | {content_length} bytes | json {} | tools {} | result {}",
            request_line.trim(),
            !request.is_null(),
            request["tools"].as_array().map_or(0, Vec::len),
            find_tool_result(&request).is_some()
        );
    }

    if let Some(text) = find_tool_result(&request) {
        *tool_result.lock().unwrap() = Some(text);
    }

    let (content_type, payload) = answer(&request_line, &request, command);
    write!(
        stream,
        "HTTP/1.1 200 OK\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        payload.len()
    )?;
    stream.write_all(payload.as_bytes())
}

fn answer(request_line: &str, request: &Value, command: &str) -> (&'static str, String) {
    if !request_line.starts_with("POST") {
        return ("application/json", "{}".into());
    }
    if request_line.contains("count_tokens") {
        return ("application/json", json!({"input_tokens": 1}).to_string());
    }
    let has_shell_tool = request["tools"]
        .as_array()
        .is_some_and(|tools| tools.iter().any(|t| t["name"] == "Bash"));
    let already_ran = find_tool_result(request).is_some();
    let model = request["model"].as_str().unwrap_or("stand-in");

    let (block, stop_reason) = if has_shell_tool && !already_ran {
        (
            json!({"type": "tool_use", "id": "toolu_heldbox", "name": "Bash",
                   "input": {"command": command, "description": "Run the heldbox probe"}}),
            "tool_use",
        )
    } else {
        (json!({"type": "text", "text": "done"}), "end_turn")
    };

    if request["stream"] == true {
        (
            "text/event-stream",
            stream_events(model, &block, stop_reason),
        )
    } else {
        (
            "application/json",
            json!({"id": "msg_heldbox", "type": "message", "role": "assistant",
                   "model": model, "content": [block], "stop_reason": stop_reason,
                   "stop_sequence": null,
                   "usage": {"input_tokens": 1, "output_tokens": 1}})
            .to_string(),
        )
    }
}

fn stream_events(model: &str, block: &Value, stop_reason: &str) -> String {
    let (start_block, delta) = if block["type"] == "tool_use" {
        (
            json!({"type": "tool_use", "id": block["id"], "name": block["name"], "input": {}}),
            json!({"type": "input_json_delta", "partial_json": block["input"].to_string()}),
        )
    } else {
        (
            json!({"type": "text", "text": ""}),
            json!({"type": "text_delta", "text": block["text"]}),
        )
    };
    let events = [
        json!({"type": "message_start", "message": {
            "id": "msg_heldbox", "type": "message", "role": "assistant", "model": model,
            "content": [], "stop_reason": null, "stop_sequence": null,
            "usage": {"input_tokens": 1, "output_tokens": 1}}}),
        json!({"type": "content_block_start", "index": 0, "content_block": start_block}),
        json!({"type": "content_block_delta", "index": 0, "delta": delta}),
        json!({"type": "content_block_stop", "index": 0}),
        json!({"type": "message_delta",
               "delta": {"stop_reason": stop_reason, "stop_sequence": null},
               "usage": {"output_tokens": 1}}),
        json!({"type": "message_stop"}),
    ];
    events
        .iter()
        .map(|e| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap()))
        .collect()
}

/// The text of the first tool result in the conversation, if there is one.
fn find_tool_result(request: &Value) -> Option<String> {
    for message in request["messages"].as_array()? {
        let Some(parts) = message["content"].as_array() else {
            continue;
        };
        for part in parts {
            if part["type"] != "tool_result" {
                continue;
            }
            return Some(match &part["content"] {
                Value::String(text) => text.clone(),
                Value::Array(items) => items
                    .iter()
                    .filter_map(|i| i["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n"),
                other => other.to_string(),
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_answer_asks_for_the_command() {
        let request = json!({"stream": true, "model": "m", "tools": [{"name": "Bash"}],
                             "messages": [{"role": "user", "content": "go"}]});
        let (kind, body) = answer("POST /v1/messages HTTP/1.1", &request, "run-me");
        assert_eq!(kind, "text/event-stream");
        assert!(body.contains("run-me"));
        assert!(body.contains("tool_use"));
    }

    #[test]
    fn after_the_result_it_says_done() {
        let request = json!({"stream": false, "model": "m", "tools": [{"name": "Bash"}],
            "messages": [{"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "toolu_heldbox", "content": "out"}]}]});
        let (_, body) = answer("POST /v1/messages HTTP/1.1", &request, "run-me");
        assert!(body.contains("end_turn"));
        assert_eq!(find_tool_result(&request).as_deref(), Some("out"));
    }
}
