//! Tiny local MCP fixture used by AgentDock's tests.
//!
//! It is deliberately not a general-purpose server. It speaks enough of the
//! legacy stdio framing for the rmcp Auto lifecycle to probe, fall back, and
//! list capabilities. Modes exercise timeout, malformed response, and exit.

use std::io::{self, BufRead, Write};
use std::time::Duration;

use serde_json::{Value, json};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args
        .windows(2)
        .find(|pair| pair[0] == "--mode")
        .map(|pair| pair[1].as_str())
        .unwrap_or("normal");

    if mode == "exit" {
        std::process::exit(3);
    }
    if mode == "timeout" {
        loop {
            std::thread::sleep(Duration::from_secs(3600));
        }
    }

    let stdin = io::stdin();
    let mut stdout = io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else {
            break;
        };
        if line.trim().is_empty() {
            continue;
        }
        if mode == "bad-json" {
            let _ = writeln!(stdout, "{{this-is-not-json");
            let _ = stdout.flush();
            continue;
        }
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let method = message.get("method").and_then(Value::as_str).unwrap_or_default();
        if method.starts_with("notifications/") {
            continue;
        }
        let Some(id) = message.get("id") else {
            continue;
        };
        let response = respond(id, method, &message);
        if let Ok(text) = serde_json::to_string(&response) {
            let _ = writeln!(stdout, "{text}");
            let _ = stdout.flush();
        }
    }
}

fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message }
    })
}

fn respond(id: &Value, method: &str, message: &Value) -> Value {
    match method {
        // The fixture is a legacy server: rejecting discovery with a plain
        // JSON-RPC error causes rmcp Auto to fall back to initialize.
        "server/discover" => error(id, -32601, "Method not found"),
        "initialize" => {
            let protocol = message
                .pointer("/params/protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2025-11-25");
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": protocol,
                    "capabilities": {
                        "tools": {},
                        "resources": {},
                        "prompts": {}
                    },
                    "serverInfo": {
                        "name": "agentdock-mcp-fixture",
                        "version": "0.1.0"
                    },
                    "instructions": "Local deterministic fixture for AgentDock tests."
                }
            })
        }
        "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
        "tools/list" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "tools": [{
                    "name": "echo",
                    "description": "Returns its input; the fixture is only used by tests.",
                    "inputSchema": {
                        "type": "object",
                        "properties": { "text": { "type": "string" } }
                    }
                }]
            }
        }),
        "resources/list" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "resources": [{
                    "uri": "fixture://doc",
                    "name": "Fixture document",
                    "description": "Read-only fixture resource",
                    "mimeType": "text/plain"
                }]
            }
        }),
        "prompts/list" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "prompts": [{
                    "name": "fixture-prompt",
                    "description": "Fixture prompt"
                }]
            }
        }),
        _ => error(id, -32601, "Method not found"),
    }
}
