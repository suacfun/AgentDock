use std::path::Path;
use std::time::Duration;

use agentdock_adapters::AdapterEnvironment;
use agentdock_core::{AgentDockError, Result};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::tasks::{TaskAgentInfo, TaskDefinitionRequest, TaskPermissionMode};

const DEFAULT_MAX_TASKS: usize = 8;
const REQUEST_TIMEOUT_SECS: u64 = 120;

const DOMAIN_NAMES: [&str; 8] = [
    "coding", "frontend", "review", "testing", "docs", "refactor", "research", "debug",
];

const DOMAIN_PREFERENCES: [(&str, &[&str]); 8] = [
    (
        "coding",
        &["codex", "cursor", "claude-code", "opencode", "gemini-cli"],
    ),
    (
        "frontend",
        &["cursor", "claude-code", "codex", "opencode", "gemini-cli"],
    ),
    (
        "review",
        &["claude-code", "codex", "gemini-cli", "cursor", "opencode"],
    ),
    (
        "testing",
        &["codex", "claude-code", "opencode", "cursor", "gemini-cli"],
    ),
    (
        "docs",
        &["claude-code", "gemini-cli", "codex", "cursor", "opencode"],
    ),
    (
        "refactor",
        &["cursor", "claude-code", "codex", "opencode", "gemini-cli"],
    ),
    (
        "research",
        &["gemini-cli", "claude-code", "codex", "opencode", "cursor"],
    ),
    (
        "debug",
        &["codex", "claude-code", "opencode", "cursor", "gemini-cli"],
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ManagerProvider {
    OpenAi,
    Anthropic,
    Gemini,
}

impl ManagerProvider {
    fn label(self) -> &'static str {
        match self {
            Self::OpenAi => "OpenAI-compatible",
            Self::Anthropic => "Anthropic",
            Self::Gemini => "Gemini",
        }
    }

    fn env_keys(self) -> &'static [&'static str] {
        match self {
            Self::OpenAi => &["OPENAI_API_KEY"],
            Self::Anthropic => &["ANTHROPIC_API_KEY"],
            Self::Gemini => &["GEMINI_API_KEY", "GOOGLE_API_KEY"],
        }
    }

    fn base_env_key(self) -> &'static str {
        match self {
            Self::OpenAi => "OPENAI_BASE_URL",
            Self::Anthropic => "ANTHROPIC_BASE_URL",
            Self::Gemini => "GEMINI_BASE_URL",
        }
    }

    fn default_base_url(self) -> &'static str {
        match self {
            Self::OpenAi => "https://api.openai.com/v1",
            Self::Anthropic => "https://api.anthropic.com",
            Self::Gemini => "https://generativelanguage.googleapis.com",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagerProviderInfo {
    pub id: ManagerProvider,
    pub label: String,
    pub env_keys: Vec<String>,
    pub default_base_url: String,
    pub available: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagerPlanRequest {
    pub provider: ManagerProvider,
    pub model: String,
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub base_url: Option<String>,
    pub goal: String,
    pub workspace: String,
    pub permission_mode: TaskPermissionMode,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagerPlan {
    pub summary: String,
    pub provider: ManagerProvider,
    pub model: String,
    pub tasks: Vec<TaskDefinitionRequest>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlannerOutput {
    #[serde(default)]
    summary: String,
    #[serde(default)]
    tasks: Vec<TaskDefinitionRequest>,
}

fn non_empty_env(env: &AdapterEnvironment, key: &str) -> Option<String> {
    env.var_string(key)
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn base_url(
    provider: ManagerProvider,
    request: &ManagerPlanRequest,
    env: &AdapterEnvironment,
) -> Result<String> {
    let value = request
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| non_empty_env(env, provider.base_env_key()))
        .unwrap_or_else(|| provider.default_base_url().to_string());
    if !value.starts_with("http://") && !value.starts_with("https://") {
        return Err(AgentDockError::InvalidInput(format!(
            "{} base URL must start with http:// or https://",
            provider.label()
        )));
    }
    Ok(value.trim_end_matches('/').to_string())
}

fn api_key(
    provider: ManagerProvider,
    request: &ManagerPlanRequest,
    env: &AdapterEnvironment,
) -> Result<String> {
    request
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| provider.env_keys().iter().find_map(|key| non_empty_env(env, key)))
        .ok_or_else(|| {
            AgentDockError::InvalidInput(format!(
                "{} needs an API key for this request or one of these environment variables: {}",
                provider.label(),
                provider.env_keys().join(", ")
            ))
        })
}

pub fn manager_providers(env: &AdapterEnvironment) -> Vec<ManagerProviderInfo> {
    [
        ManagerProvider::OpenAi,
        ManagerProvider::Anthropic,
        ManagerProvider::Gemini,
    ]
    .into_iter()
    .map(|provider| {
        let env_keys = provider.env_keys().iter().map(|key| (*key).to_string()).collect();
        let default_base_url = non_empty_env(env, provider.base_env_key())
            .unwrap_or_else(|| provider.default_base_url().to_string());
        let available = provider
            .env_keys()
            .iter()
            .any(|key| non_empty_env(env, key).is_some());
        ManagerProviderInfo {
            id: provider,
            label: provider.label().to_string(),
            env_keys,
            default_base_url,
            available,
        }
    })
    .collect()
}

fn gemini_model(model: &str) -> Result<String> {
    let value = model.trim().trim_start_matches("models/");
    if value.is_empty()
        || !value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.'))
    {
        return Err(AgentDockError::InvalidInput(
            "Gemini model must contain only letters, digits, dots, hyphens, and underscores".into(),
        ));
    }
    Ok(value.to_string())
}

fn truncate_message(message: &str) -> String {
    let clean = message.replace(['\r', '\n'], " ");
    let mut characters = clean.chars();
    let shortened: String = characters.by_ref().take(500).collect();
    if characters.next().is_some() {
        format!("{shortened}…")
    } else {
        shortened
    }
}

fn error_from_response(
    provider: ManagerProvider,
    status: reqwest::StatusCode,
    value: &Value,
) -> AgentDockError {
    let message = value
        .pointer("/error/message")
        .and_then(Value::as_str)
        .or_else(|| value.get("message").and_then(Value::as_str))
        .unwrap_or("provider returned an error response");
    AgentDockError::Network(format!(
        "{} request failed (HTTP {}): {}",
        provider.label(),
        status.as_u16(),
        truncate_message(message)
    ))
}

fn response_json(response: reqwest::blocking::Response, provider: ManagerProvider) -> Result<Value> {
    let status = response.status();
    let text = response
        .text()
        .map_err(|error| AgentDockError::Network(format!("read {} response: {error}", provider.label())))?;
    match serde_json::from_str(&text) {
        Ok(value) => {
            if status.is_success() {
                Ok(value)
            } else {
                Err(error_from_response(provider, status, &value))
            }
        }
        Err(error) if status.is_success() => Err(AgentDockError::Network(format!(
            "parse {} response: {error}",
            provider.label()
        ))),
        Err(_) => Err(AgentDockError::Network(format!(
            "{} request failed (HTTP {}): {}",
            provider.label(),
            status.as_u16(),
            truncate_message(&text)
        ))),
    }
}

fn call_openai(
    client: &Client,
    base_url: &str,
    api_key: &str,
    model: &str,
    system: &str,
    user: &str,
) -> Result<String> {
    let response = client
        .post(format!("{base_url}/chat/completions"))
        .bearer_auth(api_key)
        .json(&json!({
            "model": model,
            "messages": [
                {"role": "system", "content": system},
                {"role": "user", "content": user},
            ],
        }))
        .send()
        .map_err(|error| AgentDockError::Network(format!("OpenAI-compatible request failed: {error}")))?;
    let value = response_json(response, ManagerProvider::OpenAi)?;
    value
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .ok_or_else(|| {
            AgentDockError::Network("OpenAI-compatible response did not contain message content".into())
        })
}

fn call_anthropic(
    client: &Client,
    base_url: &str,
    api_key: &str,
    model: &str,
    system: &str,
    user: &str,
) -> Result<String> {
    let response = client
        .post(format!("{base_url}/v1/messages"))
        .header("x-api-key", api_key)
        .header("anthropic-version", "2023-06-01")
        .json(&json!({
            "model": model,
            "max_tokens": 4096,
            "system": system,
            "messages": [{"role": "user", "content": user}],
        }))
        .send()
        .map_err(|error| AgentDockError::Network(format!("Anthropic request failed: {error}")))?;
    let value = response_json(response, ManagerProvider::Anthropic)?;
    let text = value
        .get("content")
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter_map(|part| part.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    if text.trim().is_empty() {
        return Err(AgentDockError::Network(
            "Anthropic response did not contain text content".into(),
        ));
    }
    Ok(text)
}

fn call_gemini(
    client: &Client,
    base_url: &str,
    api_key: &str,
    model: &str,
    system: &str,
    user: &str,
) -> Result<String> {
    let model = gemini_model(model)?;
    let response = client
        .post(format!("{base_url}/v1beta/models/{model}:generateContent"))
        .header("x-goog-api-key", api_key)
        .json(&json!({
            "systemInstruction": {"parts": [{"text": system}]},
            "contents": [{"role": "user", "parts": [{"text": user}]}],
            "generationConfig": {"temperature": 0.2, "responseMimeType": "application/json"},
        }))
        .send()
        .map_err(|error| AgentDockError::Network(format!("Gemini request failed: {error}")))?;
    let value = response_json(response, ManagerProvider::Gemini)?;
    let text = value
        .pointer("/candidates/0/content/parts")
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter(|part| part.get("thought").and_then(Value::as_bool) != Some(true))
                .filter_map(|part| part.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    if text.trim().is_empty() {
        return Err(AgentDockError::Network(
            "Gemini response did not contain text content".into(),
        ));
    }
    Ok(text)
}

fn call_provider(
    client: &Client,
    provider: ManagerProvider,
    base_url: &str,
    api_key: &str,
    model: &str,
    system: &str,
    user: &str,
) -> Result<String> {
    match provider {
        ManagerProvider::OpenAi => call_openai(client, base_url, api_key, model, system, user),
        ManagerProvider::Anthropic => call_anthropic(client, base_url, api_key, model, system, user),
        ManagerProvider::Gemini => call_gemini(client, base_url, api_key, model, system, user),
    }
}

fn extract_json(text: &str) -> Result<Value> {
    let trimmed = text.trim();
    let without_fence = if let Some(rest) = trimmed.strip_prefix("```") {
        let rest = rest.split_once('\n').map(|(_, body)| body).unwrap_or(rest);
        rest.strip_suffix("```").unwrap_or(rest).trim()
    } else {
        trimmed
    };
    if let Ok(value) = serde_json::from_str(without_fence) {
        return Ok(value);
    }
    if let (Some(start), Some(end)) = (without_fence.find('{'), without_fence.rfind('}'))
        && end > start
        && let Ok(value) = serde_json::from_str(&without_fence[start..=end])
    {
        return Ok(value);
    }
    Err(AgentDockError::Parse {
        path: "AI planner response".into(),
        message: "response did not contain a JSON object".into(),
    })
}

fn canonical_domain(value: &str) -> &'static str {
    match value.trim().to_ascii_lowercase().as_str() {
        "coding" | "code" | "implementation" | "implement" => "coding",
        "frontend" | "ui" | "front-end" => "frontend",
        "review" | "code-review" | "code_review" => "review",
        "testing" | "test" | "tests" => "testing",
        "docs" | "doc" | "documentation" => "docs",
        "refactor" | "refactoring" => "refactor",
        "research" | "analysis" | "investigation" => "research",
        "debug" | "debugging" | "fix" => "debug",
        _ => "coding",
    }
}

fn preferred_available(domain: &str, available: &[TaskAgentInfo]) -> Option<String> {
    DOMAIN_PREFERENCES
        .iter()
        .find(|(name, _)| *name == domain)
        .and_then(|(_, preferences)| {
            preferences
                .iter()
                .find(|agent_id| available.iter().any(|agent| agent.agent_id == **agent_id))
                .map(|agent_id| (*agent_id).to_string())
        })
        .or_else(|| available.first().map(|agent| agent.agent_id.clone()))
}

fn normalize_tasks(
    mut tasks: Vec<TaskDefinitionRequest>,
    available: &[TaskAgentInfo],
) -> Result<Vec<TaskDefinitionRequest>> {
    if tasks.is_empty() {
        return Err(AgentDockError::InvalidInput(
            "the AI planner returned no tasks; try a more concrete goal".into(),
        ));
    }
    if tasks.len() > DEFAULT_MAX_TASKS {
        return Err(AgentDockError::InvalidInput(format!(
            "the AI planner returned {} tasks; narrow the goal to at most {DEFAULT_MAX_TASKS}",
            tasks.len()
        )));
    }
    for task in &mut tasks {
        task.title = task.title.trim().to_string();
        task.prompt = task.prompt.trim().to_string();
        if task.title.is_empty() || task.prompt.is_empty() {
            return Err(AgentDockError::InvalidInput(
                "the AI planner returned a task without a title or prompt".into(),
            ));
        }
        let domain = canonical_domain(&task.domain);
        task.domain = domain.to_string();
        let requested = task.agent_id.trim().to_ascii_lowercase();
        task.agent_id = if available.iter().any(|agent| agent.agent_id == requested) {
            requested
        } else {
            preferred_available(domain, available).ok_or_else(|| {
                AgentDockError::InvalidInput("no runnable agent CLI is available for the planned task".into())
            })?
        };
    }
    Ok(tasks)
}

fn system_prompt() -> String {
    format!(
        "You are the task manager for AgentDock, a local multi-agent desktop application. \
         Break the user's goal into a small number of concrete tasks and assign each task to the available agent CLI best suited to its domain. \
         Use only the exact agentId values listed as available. Prefer these domain defaults (fall back to another available agent when needed):\n{}\n\
         Valid domain values are: {}.\n\
         Return ONLY a JSON object, without Markdown fences, in this exact shape:\n\
         {{\"summary\":\"short overall plan summary\",\"tasks\":[{{\"title\":\"task title\",\"domain\":\"coding\",\"agentId\":\"codex\",\"prompt\":\"self-contained instructions, deliverables, constraints, and verification\"}}]}}.\n\
         Do not include secrets in any prompt. Create between 1 and {} tasks. Tasks must be independently executable in the given workspace.",
        DOMAIN_PREFERENCES
            .iter()
            .map(|(domain, preferences)| format!("- {domain}: {}", preferences.join(", ")))
            .collect::<Vec<_>>()
            .join("\n"),
        DOMAIN_NAMES.join(", "),
        DEFAULT_MAX_TASKS
    )
}

fn user_prompt(request: &ManagerPlanRequest, available: &[TaskAgentInfo]) -> String {
    let agent_lines = available
        .iter()
        .map(|agent| format!("- {} — {}", agent.agent_id, agent.display_name))
        .collect::<Vec<_>>()
        .join("\n");
    let available_domains = DOMAIN_PREFERENCES
        .iter()
        .map(|(domain, preferences)| {
            let available_names: Vec<&str> = preferences
                .iter()
                .filter(|agent_id| available.iter().any(|agent| agent.agent_id == **agent_id))
                .copied()
                .collect();
            format!(
                "- {domain}: {}",
                if available_names.is_empty() {
                    "any available agent".to_string()
                } else {
                    available_names.join(", ")
                }
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let mode = match request.permission_mode {
        TaskPermissionMode::ReadOnly => {
            "Read-only analysis: agents must not modify files. Plan analysis, review, research, or read-only testing tasks."
        }
        TaskPermissionMode::WorkspaceWrite => {
            "Workspace write is allowed inside the workspace. Warn tasks to avoid destructive or out-of-workspace operations."
        }
    };
    format!(
        "Available agents (use only these agentId values):\n{agent_lines}\n\n\
         Preferred agent order for each domain among available agents:\n{available_domains}\n\n\
         Workspace: {}\n\
         Permission mode: {mode}\n\n\
         User goal:\n{}\n\n\
         Return the JSON plan now.",
        request.workspace, request.goal
    )
}

pub fn plan_tasks(
    request: ManagerPlanRequest,
    agents: &[TaskAgentInfo],
    env: &AdapterEnvironment,
) -> Result<ManagerPlan> {
    let goal = request.goal.trim();
    if goal.is_empty() {
        return Err(AgentDockError::InvalidInput("the manager goal is empty".into()));
    }
    let model = request.model.trim();
    if model.is_empty() {
        return Err(AgentDockError::InvalidInput("the manager model is empty".into()));
    }
    if model.chars().count() > 200 {
        return Err(AgentDockError::InvalidInput(
            "the manager model name is longer than 200 characters".into(),
        ));
    }
    let workspace = request.workspace.trim();
    if workspace.is_empty() || !Path::new(workspace).is_dir() {
        return Err(AgentDockError::InvalidInput(
            "the manager workspace directory does not exist".into(),
        ));
    }
    let available: Vec<TaskAgentInfo> = agents
        .iter()
        .filter(|agent| agent.available && !agent.agent_id.trim().is_empty())
        .cloned()
        .collect();
    if available.is_empty() {
        return Err(AgentDockError::InvalidInput(
            "no runnable AI CLI is available. Install or configure an agent before asking the manager to plan.".into(),
        ));
    }
    let key = api_key(request.provider, &request, env)?;
    let base = base_url(request.provider, &request, env)?;
    let client = Client::builder()
        .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECS))
        .user_agent("AgentDock/0.1")
        .build()
        .map_err(|error| AgentDockError::Network(format!("create AI manager client: {error}")))?;
    let raw = call_provider(
        &client,
        request.provider,
        &base,
        &key,
        model,
        &system_prompt(),
        &user_prompt(&request, &available),
    )?;
    let value = extract_json(&raw)?;
    let mut output: PlannerOutput = serde_json::from_value(value).map_err(|error| AgentDockError::Parse {
        path: "AI planner response".into(),
        message: format!("planner JSON did not match the task schema: {error}"),
    })?;
    output.tasks = normalize_tasks(output.tasks, &available)?;
    let summary = if output.summary.trim().is_empty() {
        format!("Planned {} task(s) for: {}", output.tasks.len(), goal)
    } else {
        output.summary.trim().to_string()
    };
    Ok(ManagerPlan {
        summary,
        provider: request.provider,
        model: model.to_string(),
        tasks: output.tasks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    fn serve_json_once(body: String) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock server");
        let address = listener.local_addr().expect("mock address");
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept request");
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut received = Vec::new();
            let mut buffer = [0_u8; 8192];
            loop {
                let count = match stream.read(&mut buffer) {
                    Ok(0) | Err(_) => break,
                    Ok(count) => count,
                };
                received.extend_from_slice(&buffer[..count]);
                let Some(header_end) = received.windows(4).position(|window| window == b"\r\n\r\n") else {
                    continue;
                };
                let headers = String::from_utf8_lossy(&received[..header_end]).to_ascii_lowercase();
                let content_length = headers
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length:"))
                    .and_then(|value| value.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                if received.len() >= header_end + 4 + content_length {
                    break;
                }
            }
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream
                .write_all(response.as_bytes())
                .expect("write mock response");
        });
        (format!("http://{address}"), handle)
    }

    fn mock_plan_text() -> String {
        json!({
            "summary": "Mock plan",
            "tasks": [{
                "title": "Review",
                "domain": "review",
                "agentId": "claude-code",
                "prompt": "Review the change"
            }]
        })
        .to_string()
    }

    fn request_for(provider: ManagerProvider, base_url: String, workspace: &Path) -> ManagerPlanRequest {
        ManagerPlanRequest {
            provider,
            model: "test-model".into(),
            api_key: Some("test-key".into()),
            base_url: Some(base_url),
            goal: "Ship the feature".into(),
            workspace: workspace.to_string_lossy().to_string(),
            permission_mode: TaskPermissionMode::ReadOnly,
        }
    }

    fn agents() -> Vec<TaskAgentInfo> {
        ["codex", "claude-code", "cursor", "gemini-cli", "opencode"]
            .into_iter()
            .map(|id| TaskAgentInfo {
                agent_id: id.into(),
                display_name: id.into(),
                available: true,
                cli_path: Some(format!("{id}.exe")),
                reason_code: None,
            })
            .collect()
    }

    #[test]
    fn calls_openai_anthropic_and_gemini_endpoints() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let env = AdapterEnvironment::with_home(tmp.path());
        let available = agents();
        for (provider, body) in [
            (
                ManagerProvider::OpenAi,
                json!({"choices": [{"message": {"content": mock_plan_text()}}]}).to_string(),
            ),
            (
                ManagerProvider::Anthropic,
                json!({"content": [{"type": "text", "text": mock_plan_text()}]}).to_string(),
            ),
            (
                ManagerProvider::Gemini,
                json!({"candidates": [{"content": {"parts": [{"text": mock_plan_text()}]}}]}).to_string(),
            ),
        ] {
            let (base, server) = serve_json_once(body);
            let base = if provider == ManagerProvider::OpenAi {
                format!("{base}/v1")
            } else {
                base
            };
            let plan = plan_tasks(request_for(provider, base, tmp.path()), &available, &env).expect("plan");
            server.join().expect("mock server");
            assert_eq!(plan.summary, "Mock plan");
            assert_eq!(plan.provider, provider);
            assert_eq!(plan.model, "test-model");
            assert_eq!(plan.tasks.len(), 1);
            assert_eq!(plan.tasks[0].agent_id, "claude-code");
        }
    }

    #[test]
    fn extracts_plain_and_fenced_json_plans() {
        let value = extract_json("```json\n{\"summary\":\"ok\",\"tasks\":[]}\n```").expect("fenced json");
        assert_eq!(value["summary"], "ok");
        let value = extract_json("prefix {\"summary\":\"ok\"} suffix").expect("embedded json");
        assert_eq!(value["summary"], "ok");
        assert!(extract_json("no json here").is_err());
    }

    #[test]
    fn normalizes_planner_tasks_and_falls_back_to_known_agents() {
        let available = agents();
        let tasks = normalize_tasks(
            vec![
                TaskDefinitionRequest {
                    title: " Investigate ".into(),
                    domain: "analysis".into(),
                    agent_id: "missing-agent".into(),
                    prompt: " Find the cause ".into(),
                },
                TaskDefinitionRequest {
                    title: "Review".into(),
                    domain: "review".into(),
                    agent_id: "CLAUDE-CODE".into(),
                    prompt: "Review the change".into(),
                },
            ],
            &available,
        )
        .expect("normalize");
        assert_eq!(tasks[0].domain, "research");
        assert_eq!(tasks[0].agent_id, "gemini-cli");
        assert_eq!(tasks[0].title, "Investigate");
        assert_eq!(tasks[1].agent_id, "claude-code");
        assert!(normalize_tasks(Vec::new(), &available).is_err());
    }

    #[test]
    fn reports_provider_availability_from_injected_environment() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let env = AdapterEnvironment::with_home(tmp.path()).with_var("OPENAI_API_KEY", "test-key");
        let providers = manager_providers(&env);
        let openai = providers
            .iter()
            .find(|provider| provider.id == ManagerProvider::OpenAi)
            .expect("openai");
        assert!(openai.available);
        assert!(
            providers
                .iter()
                .filter(|provider| provider.id != ManagerProvider::OpenAi)
                .all(|provider| !provider.available)
        );
        let request = ManagerPlanRequest {
            provider: ManagerProvider::OpenAi,
            model: "test-model".into(),
            api_key: None,
            base_url: None,
            goal: "test".into(),
            workspace: tmp.path().to_string_lossy().to_string(),
            permission_mode: TaskPermissionMode::ReadOnly,
        };
        assert_eq!(
            api_key(ManagerProvider::OpenAi, &request, &env).expect("key"),
            "test-key"
        );
        let mut keyed = request.clone();
        keyed.api_key = Some("request-key".into());
        assert_eq!(
            api_key(ManagerProvider::OpenAi, &keyed, &env).expect("key"),
            "request-key"
        );
        assert!(api_key(ManagerProvider::Gemini, &request, &env).is_err());
    }

    #[test]
    fn builds_bounded_plan_prompts_with_available_agents() {
        let request = ManagerPlanRequest {
            provider: ManagerProvider::OpenAi,
            model: "model".into(),
            api_key: Some("key".into()),
            base_url: None,
            goal: "Add login".into(),
            workspace: "C:\\workspace".into(),
            permission_mode: TaskPermissionMode::ReadOnly,
        };
        let available = agents();
        let prompt = user_prompt(&request, &available);
        assert!(prompt.contains("- codex — codex"));
        assert!(prompt.contains("Read-only analysis"));
        assert!(prompt.contains("coding: codex, cursor, claude-code, opencode, gemini-cli"));
        assert!(!prompt.contains("key"));
        assert!(system_prompt().contains("between 1 and 8 tasks"));
    }
}
