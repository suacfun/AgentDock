use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agentdock_adapters::{AdapterEnvironment, AgentRegistry};
use agentdock_backup::BackupStore;
use agentdock_core::models::{McpServerDefinition, McpTransport, Scope};
use agentdock_core::paths::AppPaths;
use agentdock_core::plan_store::PlanStore;
use agentdock_mcp::test_client::test_connection;
use agentdock_mcp::{McpImportPlanRequest, McpRemovePlanRequest, McpService, McpTestRequest};
use agentdock_storage::Database;
use serde_json::{Value, json};

fn service_fixture() -> (tempfile::TempDir, McpService, AgentRegistry, Database) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths::from_home(tmp.path().join("app-home")).expect("paths");
    paths.ensure().expect("ensure");
    let db = Database::open(&paths.db_path).expect("db");
    let backups = BackupStore::new(paths.clone(), db.clone());
    let plans = PlanStore::new();
    let service = McpService::new(db.clone(), backups, plans, 15);
    let env = AdapterEnvironment::with_home(tmp.path().join("home"));
    let registry = AgentRegistry::new(env, &BTreeMap::new());
    (tmp, service, registry, db)
}

#[tokio::test]
async fn stdio_fixture_configure_test_list_and_remove() {
    let (tmp, service, registry, db) = service_fixture();
    let fixture_bin = env!("CARGO_BIN_EXE_agentdock-mcp-fixture");
    let raw = json!({
        "mcpServers": {
            "fixture": {
                "command": fixture_bin,
                "args": ["--mode", "normal"],
                "env": { "FIXTURE_TOKEN": "super-secret-token-value" },
                "x-vendor-field": { "enabled": true }
            }
        }
    })
    .to_string();

    let preview = service.preview_import(&raw).expect("preview");
    assert_eq!(preview.servers.len(), 1);
    assert_eq!(preview.servers[0].name, "fixture");
    assert_eq!(preview.servers[0].env_keys, vec!["FIXTURE_TOKEN"]);
    assert!(
        preview.servers[0]
            .extra_keys
            .contains(&"x-vendor-field".to_string())
    );
    let serialized = serde_json::to_string(&preview).expect("serialize preview");
    assert!(!serialized.contains("super-secret-token-value"));

    let plans = service
        .plan_import(
            &registry,
            McpImportPlanRequest {
                import_id: preview.import_id.clone(),
                server_names: vec!["fixture".into()],
                agent_ids: vec!["cursor".into()],
                scope: Scope::Global,
                workspace: None,
            },
        )
        .expect("plan import");
    assert_eq!(plans.len(), 1);
    let plan = plans[0].clone();
    assert_eq!(plan.changes.len(), 1);
    service.execute_plan(plan).expect("execute");

    let mcp_path = tmp.path().join("home").join(".cursor").join("mcp.json");
    let written: Value = agentdock_config::parse_jsonc(
        &std::fs::read_to_string(&mcp_path).expect("read mcp json"),
        &mcp_path,
    )
    .expect("parse mcp json");
    assert_eq!(
        written["mcpServers"]["fixture"]["x-vendor-field"]["enabled"],
        true
    );
    assert_eq!(
        written["mcpServers"]["fixture"]["env"]["FIXTURE_TOKEN"],
        "super-secret-token-value"
    );

    let listed = service.list_servers(&registry, None).expect("list");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "fixture");
    assert_eq!(listed[0].target_agents, vec!["cursor"]);

    let result = service
        .test_server(
            &registry,
            McpTestRequest {
                server_name: "fixture".into(),
                agent_id: "cursor".into(),
                scope: Scope::Global,
                workspace: None,
            },
        )
        .await
        .expect("test");
    assert!(result.ok, "{result:?}");
    assert_eq!(result.protocol_version.as_deref(), Some("2025-11-25"));
    assert_eq!(
        result.server_name_reported.as_deref(),
        Some("agentdock-mcp-fixture")
    );
    assert_eq!(result.capabilities, vec!["tools", "resources", "prompts"]);
    assert_eq!(result.tools.len(), 1);
    assert_eq!(result.tools[0].name, "echo");
    assert_eq!(result.resources.len(), 1);
    assert_eq!(result.prompts.len(), 1);
    assert!(db.latest_mcp_test_for("fixture").expect("latest").is_some());

    let remove_plan = service
        .plan_remove(
            &registry,
            McpRemovePlanRequest {
                server_name: "fixture".into(),
                agent_ids: vec!["cursor".into()],
                scope: Scope::Global,
                workspace: None,
            },
        )
        .expect("remove plan");
    assert_eq!(remove_plan.changes.len(), 1);
    service.execute_plan(remove_plan).expect("remove");
    let rewritten = std::fs::read_to_string(&mcp_path).expect("read");
    let parsed = agentdock_config::parse_jsonc(&rewritten, &mcp_path).expect("parse");
    assert!(
        parsed["mcpServers"]
            .as_object()
            .map(|m| m.is_empty())
            .unwrap_or(true)
    );
}

#[tokio::test]
async fn stdio_failure_modes_are_reported() {
    let (_tmp, _service, registry, _db) = service_fixture();
    let fixture_bin = env!("CARGO_BIN_EXE_agentdock-mcp-fixture");
    let cases = [("timeout", 1u64), ("bad-json", 3), ("exit", 3)];
    for (mode, seconds) in cases {
        let server = McpServerDefinition {
            name: "bad-fixture".into(),
            transport: Some(McpTransport::Stdio),
            command: Some(fixture_bin.to_string()),
            args: vec!["--mode".into(), mode.into()],
            ..Default::default()
        };
        let result = test_connection(
            &server,
            "mcp-bad",
            "cursor",
            registry.environment(),
            None,
            Duration::from_secs(seconds),
        )
        .await;
        assert!(!result.ok, "mode {mode} unexpectedly succeeded");
        assert!(result.error_kind.is_some(), "mode {mode} has no error kind");
    }
}

#[tokio::test]
async fn http_streamable_fixture_discovers_tools() {
    let (_tmp, _service, registry, _db) = service_fixture();
    let server = HttpFixture::start();
    let definition = McpServerDefinition {
        name: "http-fixture".into(),
        transport: Some(McpTransport::Http),
        url: Some(format!("http://{}/mcp", server.address)),
        headers: BTreeMap::from([("X-Test".to_string(), "fixture".to_string())]),
        ..Default::default()
    };
    let result = test_connection(
        &definition,
        "mcp-http",
        "cursor",
        registry.environment(),
        None,
        Duration::from_secs(5),
    )
    .await;
    assert!(result.ok, "{result:?}");
    assert_eq!(result.capabilities, vec!["tools", "resources", "prompts"]);
    assert_eq!(result.tools[0].name, "echo");
}

fn rpc_error(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn handle_rpc(body: &str) -> Option<(u16, String)> {
    let message: Value = serde_json::from_str(body).ok()?;
    let method = message.get("method").and_then(Value::as_str).unwrap_or_default();
    let Some(id) = message.get("id") else {
        // notifications/initialized
        return Some((202, String::new()));
    };
    let response = match method {
        "server/discover" => rpc_error(id, -32601, "Method not found"),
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
                    "capabilities": { "tools": {}, "resources": {}, "prompts": {} },
                    "serverInfo": { "name": "agentdock-http-fixture", "version": "0.1.0" }
                }
            })
        }
        "tools/list" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "tools": [{
                "name": "echo",
                "description": "Fixture echo tool",
                "inputSchema": { "type": "object", "properties": {} }
            }] }
        }),
        "resources/list" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "resources": [] }
        }),
        "prompts/list" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "prompts": [] }
        }),
        "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
        _ => rpc_error(id, -32601, "Method not found"),
    };
    Some((200, serde_json::to_string(&response).ok()?))
}

struct HttpFixture {
    address: std::net::SocketAddr,
    stop: Arc<AtomicBool>,
}

impl HttpFixture {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        listener.set_nonblocking(true).expect("nonblocking");
        let address = listener.local_addr().expect("local addr");
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = stop.clone();
        std::thread::spawn(move || {
            while !stop_thread.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = handle_http_connection(stream);
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });
        Self { address, stop }
    }
}

impl Drop for HttpFixture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.address);
    }
}

fn handle_http_connection(mut stream: TcpStream) -> std::io::Result<()> {
    // On Windows accepted sockets inherit the listener's nonblocking mode.
    // The header/body loops below perform blocking reads with a deadline.
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.set_write_timeout(Some(Duration::from_secs(3)))?;
    let mut buffer = Vec::new();
    let header_end;
    loop {
        let mut chunk = [0u8; 4096];
        let read = stream.read(&mut chunk)?;
        if read == 0 {
            return Ok(());
        }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(position) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            header_end = position + 4;
            break;
        }
        if buffer.len() > 1024 * 1024 {
            return Ok(());
        }
    }
    let headers = String::from_utf8_lossy(&buffer[..header_end]).to_string();
    let first_line = headers.lines().next().unwrap_or_default();
    if first_line.starts_with("GET ") {
        let response = "HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        stream.write_all(response.as_bytes())?;
        return Ok(());
    }
    let content_length = headers
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            if name.eq_ignore_ascii_case("content-length") {
                value.trim().parse::<usize>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0);
    while buffer.len() < header_end + content_length {
        let mut chunk = [0u8; 4096];
        let read = stream.read(&mut chunk)?;
        if read == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
    let body = String::from_utf8_lossy(&buffer[header_end..buffer.len().min(header_end + content_length)]);
    let Some((status, payload)) = handle_rpc(&body) else {
        let response = "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        stream.write_all(response.as_bytes())?;
        return Ok(());
    };
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        _ => "Error",
    };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    stream.write_all(response.as_bytes())?;
    Ok(())
}

#[test]
fn fixture_accepts_connection_before_the_client_sends_headers() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (stream, _) = listener.accept().unwrap();
    let server = std::thread::spawn(move || handle_http_connection(stream));
    std::thread::sleep(Duration::from_millis(40));
    let sent = client.write_all(b"GET /mcp HTTP/1.1\r\nHost: localhost\r\n\r\n");
    server.join().unwrap().unwrap();
    sent.unwrap();
    let mut response = String::new();
    client.read_to_string(&mut response).unwrap();
    assert!(response.starts_with("HTTP/1.1 405"));
}
