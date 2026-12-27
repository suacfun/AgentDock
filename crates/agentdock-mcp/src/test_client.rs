use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use agentdock_adapters::AdapterEnvironment;
use agentdock_adapters::cli::resolve_executable;
use agentdock_core::models::{
    McpPromptInfo, McpResourceInfo, McpServerDefinition, McpTestResult, McpToolInfo, McpTransport,
};
use agentdock_core::plan::sha256_hex;
use chrono::Utc;
use regex::Regex;
use rmcp::RoleClient;
use rmcp::model::{ClientConfig, ProtocolVersion};
use rmcp::service::{ClientLifecycleMode, ClientServiceExt, RunningService};
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use rmcp::transport::{StreamableHttpClientTransport, TokioChildProcess};
use serde_json::Value;
use tokio::process::Command;

#[derive(Debug)]
struct ResolvedConfig {
    transport: McpTransport,
    command: Option<String>,
    args: Vec<String>,
    cwd: Option<String>,
    url: Option<String>,
    env: BTreeMap<String, String>,
    headers: BTreeMap<String, String>,
    missing: Vec<String>,
}

fn expand_placeholders(
    value: &str,
    env: &AdapterEnvironment,
    workspace: Option<&Path>,
    missing: &mut Vec<String>,
) -> String {
    let mut expanded = value.to_string();

    if let Some(workspace) = workspace {
        expanded = expanded.replace("${workspaceFolder}", &workspace.to_string_lossy());
        expanded = expanded.replace(
            "${workspaceFolderBasename}",
            workspace
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default(),
        );
    }
    expanded = expanded.replace("${userHome}", &env.home_dir().to_string_lossy());
    expanded = expanded.replace("${pathSeparator}", std::path::MAIN_SEPARATOR_STR);
    expanded = expanded.replace("${/}", std::path::MAIN_SEPARATOR_STR);

    let cursor_env = Regex::new(r"\$\{env:([A-Za-z_][A-Za-z0-9_-]*)\}").expect("static regex");
    expanded = cursor_env
        .replace_all(&expanded, |caps: &regex::Captures| {
            let name = &caps[1];
            match env.var_string(name) {
                Some(value) => value,
                None => {
                    if !missing.contains(&name.to_string()) {
                        missing.push(name.to_string());
                    }
                    caps[0].to_string()
                }
            }
        })
        .into_owned();

    let generic_env = Regex::new(r"\$\{([A-Za-z_][A-Za-z0-9_]*)(?::-([^}]*))?\}").expect("static regex");
    generic_env
        .replace_all(&expanded, |caps: &regex::Captures| {
            let name = &caps[1];
            if let Some(default) = caps.get(2) {
                return match env.var_string(name) {
                    Some(value) => value,
                    None => default.as_str().to_string(),
                };
            }
            match env.var_string(name) {
                Some(value) => value,
                None => {
                    if !missing.contains(&name.to_string()) {
                        missing.push(name.to_string());
                    }
                    caps[0].to_string()
                }
            }
        })
        .into_owned()
}

fn resolve_config(
    server: &McpServerDefinition,
    env: &AdapterEnvironment,
    workspace: Option<&Path>,
) -> ResolvedConfig {
    let mut missing = Vec::new();
    let expand = |value: &str, missing: &mut Vec<String>| expand_placeholders(value, env, workspace, missing);
    let transport = server.effective_transport().unwrap_or(McpTransport::Unknown);
    let command = server.command.as_deref().map(|v| expand(v, &mut missing));
    let args = server.args.iter().map(|v| expand(v, &mut missing)).collect();
    let cwd = server.cwd.as_deref().map(|v| expand(v, &mut missing));
    let url = server.url.as_deref().map(|v| expand(v, &mut missing));
    let env_values = server
        .env
        .iter()
        .map(|(k, v)| (k.clone(), expand(v, &mut missing)))
        .collect();
    let header_values = server
        .headers
        .iter()
        .map(|(k, v)| (k.clone(), expand(v, &mut missing)))
        .collect();
    ResolvedConfig {
        transport,
        command,
        args,
        cwd,
        url,
        env: env_values,
        headers: header_values,
        missing,
    }
}

fn failed(
    server: &McpServerDefinition,
    server_id: &str,
    agent_id: &str,
    transport: McpTransport,
    error_kind: &str,
    message: impl Into<String>,
    started: Instant,
) -> McpTestResult {
    McpTestResult {
        server_id: server_id.to_string(),
        server_name: server.name.clone(),
        agent_id: agent_id.to_string(),
        transport,
        ok: false,
        error_kind: Some(error_kind.to_string()),
        message: Some(message.into()),
        protocol_version: None,
        server_name_reported: None,
        server_version: None,
        capabilities: Vec::new(),
        tools: Vec::new(),
        resources: Vec::new(),
        prompts: Vec::new(),
        init_ms: None,
        total_ms: started.elapsed().as_millis() as u64,
        tested_at: Utc::now(),
    }
}

fn lifecycle() -> ClientLifecycleMode {
    ClientLifecycleMode::Auto {
        preferred_versions: vec![ProtocolVersion::V_2026_07_28],
        legacy_version: Some(ProtocolVersion::V_2025_11_25),
    }
}

fn classify_message(message: &str, is_http: bool) -> &'static str {
    let lower = message.to_ascii_lowercase();
    if lower.contains("timed out") || lower.contains("timeout") {
        "initializationTimeout"
    } else if lower.contains("401")
        || lower.contains("403")
        || lower.contains("unauthorized")
        || lower.contains("forbidden")
        || lower.contains("authentication")
    {
        "authenticationFailed"
    } else if lower.contains("connection refused")
        || lower.contains("dns")
        || lower.contains("error sending request")
        || lower.contains("connect error")
        || lower.contains("tls")
        || (is_http && lower.contains("network"))
    {
        "networkError"
    } else if lower.contains("expected")
        || lower.contains("decode")
        || lower.contains("invalid")
        || lower.contains("parse")
        || lower.contains("json")
        || lower.contains("protocol")
    {
        "protocolError"
    } else if lower.contains("closed") || lower.contains("eof") || lower.contains("exited") {
        "serviceProcessExit"
    } else {
        "initializationFailed"
    }
}

struct CapabilitiesData {
    protocol_version: Option<String>,
    server_name: Option<String>,
    server_version: Option<String>,
    capabilities: Vec<String>,
    tools: Vec<McpToolInfo>,
    resources: Vec<McpResourceInfo>,
    prompts: Vec<McpPromptInfo>,
}

async fn collect_capabilities(
    client: &RunningService<RoleClient, ClientConfig>,
    timeout: Duration,
) -> std::result::Result<CapabilitiesData, &'static str> {
    let peer_info = client.peer().peer_info().map(|info| info.as_ref().clone());
    let mut data = CapabilitiesData {
        protocol_version: None,
        server_name: None,
        server_version: None,
        capabilities: Vec::new(),
        tools: Vec::new(),
        resources: Vec::new(),
        prompts: Vec::new(),
    };
    let Some(info) = peer_info else {
        return Err("missingServerInfo");
    };
    data.protocol_version = Some(info.protocol_version.to_string());
    if let Some(server_info) = &info.server_info {
        data.server_name = Some(server_info.name.to_string());
        data.server_version = Some(server_info.version.to_string());
    }
    if info.capabilities.tools.is_some() {
        data.capabilities.push("tools".into());
        let tools = tokio::time::timeout(timeout, client.list_all_tools())
            .await
            .map_err(|_| "timeout")?
            .map_err(|_| "protocol")?;
        data.tools = tools
            .into_iter()
            .map(|tool| McpToolInfo {
                name: tool.name.to_string(),
                description: tool.description.map(|d| d.to_string()),
                input_schema: Value::Object((*tool.input_schema).clone()),
            })
            .collect();
    }
    if info.capabilities.resources.is_some() {
        data.capabilities.push("resources".into());
        let resources = tokio::time::timeout(timeout, client.list_all_resources())
            .await
            .map_err(|_| "timeout")?
            .map_err(|_| "protocol")?;
        data.resources = resources
            .into_iter()
            .map(|resource| McpResourceInfo {
                uri: resource.uri,
                name: resource.name,
                description: resource.description,
                mime_type: resource.mime_type,
            })
            .collect();
    }
    if info.capabilities.prompts.is_some() {
        data.capabilities.push("prompts".into());
        let prompts = tokio::time::timeout(timeout, client.list_all_prompts())
            .await
            .map_err(|_| "timeout")?
            .map_err(|_| "protocol")?;
        data.prompts = prompts
            .into_iter()
            .map(|prompt| McpPromptInfo {
                name: prompt.name,
                description: prompt.description,
            })
            .collect();
    }
    Ok(data)
}

/// Test an MCP server through rmcp without calling any tool. Only capability
/// discovery requests are made.
pub async fn test_connection(
    server: &McpServerDefinition,
    server_id: &str,
    agent_id: &str,
    env: &AdapterEnvironment,
    workspace: Option<&Path>,
    timeout: Duration,
) -> McpTestResult {
    let started = Instant::now();
    let resolved = resolve_config(server, env, workspace);
    let transport = resolved.transport;
    if !resolved.missing.is_empty() {
        return failed(
            server,
            server_id,
            agent_id,
            transport,
            "missingEnvironment",
            format!(
                "unresolved environment reference(s): {}",
                resolved.missing.join(", ")
            ),
            started,
        );
    }

    match transport {
        McpTransport::Stdio => {
            let Some(command_text) = resolved.command.as_deref() else {
                return failed(
                    server,
                    server_id,
                    agent_id,
                    transport,
                    "invalidConfiguration",
                    "stdio server has no command",
                    started,
                );
            };
            let explicit = Path::new(command_text);
            let executable = resolve_executable(command_text, env, Some(explicit));
            let Some(executable) = executable else {
                return failed(
                    server,
                    server_id,
                    agent_id,
                    transport,
                    "commandNotFound",
                    format!("MCP command '{command_text}' was not found on PATH"),
                    started,
                );
            };
            if let Some(cwd) = &resolved.cwd
                && !Path::new(cwd).is_dir()
            {
                return failed(
                    server,
                    server_id,
                    agent_id,
                    transport,
                    "invalidWorkingDirectory",
                    format!("working directory does not exist: {cwd}"),
                    started,
                );
            }
            let mut command = Command::new(&executable);
            command.args(&resolved.args);
            command.envs(&resolved.env);
            if let Some(cwd) = &resolved.cwd {
                command.current_dir(cwd);
            }
            command.kill_on_drop(true);
            let (stdio, _stderr) = match TokioChildProcess::builder(command)
                .process_tree_cleanup(true)
                .spawn()
            {
                Ok(pair) => pair,
                Err(error) => {
                    return failed(
                        server,
                        server_id,
                        agent_id,
                        transport,
                        "spawnFailed",
                        format!("could not spawn MCP server: {error}"),
                        started,
                    );
                }
            };
            let init_started = Instant::now();
            let connect = ClientConfig::default().serve_with_lifecycle(stdio, lifecycle());
            let mut client = match tokio::time::timeout(timeout, connect).await {
                Ok(Ok(client)) => client,
                Ok(Err(error)) => {
                    let message = error.to_string();
                    let kind = classify_message(&message, false);
                    return failed(server, server_id, agent_id, transport, kind, message, started);
                }
                Err(_) => {
                    return failed(
                        server,
                        server_id,
                        agent_id,
                        transport,
                        "initializationTimeout",
                        format!("MCP initialization timed out after {} ms", timeout.as_millis()),
                        started,
                    );
                }
            };
            let init_ms = init_started.elapsed().as_millis() as u64;
            finish_connection(
                &mut client,
                server,
                server_id,
                agent_id,
                transport,
                init_ms,
                started,
                timeout,
            )
            .await
        }
        McpTransport::Http => {
            let Some(url) = resolved.url.as_deref() else {
                return failed(
                    server,
                    server_id,
                    agent_id,
                    transport,
                    "invalidConfiguration",
                    "HTTP MCP server has no URL",
                    started,
                );
            };
            if !url.starts_with("http://") && !url.starts_with("https://") {
                return failed(
                    server,
                    server_id,
                    agent_id,
                    transport,
                    "invalidConfiguration",
                    "MCP URL must start with http:// or https://",
                    started,
                );
            }
            let mut headers: std::collections::HashMap<
                reqwest::header::HeaderName,
                reqwest::header::HeaderValue,
            > = std::collections::HashMap::new();
            for (name, value) in &resolved.headers {
                let header_name = match reqwest::header::HeaderName::from_bytes(name.as_bytes()) {
                    Ok(name) => name,
                    Err(error) => {
                        return failed(
                            server,
                            server_id,
                            agent_id,
                            transport,
                            "invalidConfiguration",
                            format!("invalid HTTP header name '{name}': {error}"),
                            started,
                        );
                    }
                };
                // Prevent header value injection; HeaderValue rejects CR/LF.
                let header_value = match reqwest::header::HeaderValue::from_str(value) {
                    Ok(value) => value,
                    Err(error) => {
                        return failed(
                            server,
                            server_id,
                            agent_id,
                            transport,
                            "invalidConfiguration",
                            format!("invalid value for HTTP header '{name}': {error}"),
                            started,
                        );
                    }
                };
                headers.insert(header_name, header_value);
            }
            let config = StreamableHttpClientTransportConfig::with_uri(url).custom_headers(headers);
            let http_transport = StreamableHttpClientTransport::from_config(config);
            let init_started = Instant::now();
            let connect = ClientConfig::default().serve_with_lifecycle(http_transport, lifecycle());
            let mut client = match tokio::time::timeout(timeout, connect).await {
                Ok(Ok(client)) => client,
                Ok(Err(error)) => {
                    let message = error.to_string();
                    let kind = classify_message(&message, true);
                    return failed(server, server_id, agent_id, transport, kind, message, started);
                }
                Err(_) => {
                    return failed(
                        server,
                        server_id,
                        agent_id,
                        transport,
                        "initializationTimeout",
                        format!("MCP initialization timed out after {} ms", timeout.as_millis()),
                        started,
                    );
                }
            };
            let init_ms = init_started.elapsed().as_millis() as u64;
            finish_connection(
                &mut client,
                server,
                server_id,
                agent_id,
                transport,
                init_ms,
                started,
                timeout,
            )
            .await
        }
        McpTransport::Sse => failed(
            server,
            server_id,
            agent_id,
            transport,
            "unsupportedTransport",
            "standalone legacy HTTP+SSE is not supported by rmcp 3.17; Streamable HTTP is supported",
            started,
        ),
        McpTransport::Ws => failed(
            server,
            server_id,
            agent_id,
            transport,
            "unsupportedTransport",
            "WebSocket MCP transport is not supported in AgentDock 0.1",
            started,
        ),
        McpTransport::Unknown => failed(
            server,
            server_id,
            agent_id,
            transport,
            "invalidConfiguration",
            "MCP server transport could not be determined",
            started,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
async fn finish_connection(
    client: &mut RunningService<RoleClient, ClientConfig>,
    server: &McpServerDefinition,
    server_id: &str,
    agent_id: &str,
    transport: McpTransport,
    init_ms: u64,
    started: Instant,
    timeout: Duration,
) -> McpTestResult {
    let capabilities = match collect_capabilities(client, timeout).await {
        Ok(data) => data,
        Err(code) => {
            let (kind, message) = match code {
                "timeout" => (
                    "capabilityTimeout",
                    format!(
                        "MCP capability discovery timed out after {} ms",
                        timeout.as_millis()
                    ),
                ),
                "protocol" => (
                    "protocolError",
                    "MCP server returned an invalid or rejected capability-list response".into(),
                ),
                other => (
                    "protocolError",
                    format!("MCP capability discovery failed: {other}"),
                ),
            };
            let _ = client.close_with_timeout(Duration::from_secs(2)).await;
            let mut result = failed(server, server_id, agent_id, transport, kind, message, started);
            result.init_ms = Some(init_ms);
            return result;
        }
    };
    let _ = client.close_with_timeout(Duration::from_secs(2)).await;
    McpTestResult {
        server_id: server_id.to_string(),
        server_name: server.name.clone(),
        agent_id: agent_id.to_string(),
        transport,
        ok: true,
        error_kind: None,
        message: None,
        protocol_version: capabilities.protocol_version,
        server_name_reported: capabilities.server_name,
        server_version: capabilities.server_version,
        capabilities: capabilities.capabilities,
        tools: capabilities.tools,
        resources: capabilities.resources,
        prompts: capabilities.prompts,
        init_ms: Some(init_ms),
        total_ms: started.elapsed().as_millis() as u64,
        tested_at: Utc::now(),
    }
}

/// Stable test server identifier used by the UI and SQLite.
pub fn server_test_id(agent_id: &str, scope: &str, server_name: &str) -> String {
    let digest = sha256_hex(format!("{agent_id}|{scope}|{server_name}").as_bytes());
    format!("mcp-{}", &digest[..16])
}
