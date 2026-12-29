use std::path::{Path, PathBuf};

use agentdock_config::{jsonc_remove, jsonc_set, parse_jsonc};
use agentdock_core::adapter::{
    AgentAdapter, SkillInstallRequest, SkillRemoveRequest, build_skill_copy_changes,
    build_skill_delete_changes,
};
use agentdock_core::models::{
    AgentCapabilities, AgentDetection, ConfigFormat, ConfigKind, ConfigLocation, FindingSeverity,
    McpConfigAction, McpConfigChange, McpServerConfig, McpServerDefinition, McpTransport, Scope,
    SkillLocation, ValidationReport,
};
use agentdock_core::plan::{OperationPlan, PlanKind, plan_file_write};
use agentdock_core::{AgentDockError, Result};
use chrono::Utc;
use serde_json::{Map, Value, json};

use crate::cli::{probe_version, resolve_executable};
use crate::common::{
    DetectionInput, config_location, custom_detection, empty_plan, extra_fields, install_plan_metadata,
    json_string_array, json_string_map, removal_plan_metadata, require_workspace, skill_location,
    string_field,
};
use crate::env::{AdapterEnvironment, AdapterOverrides};

pub const AGENT_ID: &str = "gemini-cli";

const SERVER_FIELDS: &[&str] = &[
    "command", "args", "env", "cwd", "httpUrl", "url", "headers", "timeout",
];

#[derive(Debug, Clone)]
pub struct GeminiAdapter {
    env: AdapterEnvironment,
    overrides: AdapterOverrides,
}

impl GeminiAdapter {
    pub fn new(env: AdapterEnvironment, overrides: AdapterOverrides) -> Self {
        Self { env, overrides }
    }

    pub fn config_dir(&self) -> PathBuf {
        self.overrides
            .config_path
            .clone()
            .unwrap_or_else(|| self.env.home_dir().join(".gemini"))
    }

    pub fn skills_root(&self) -> PathBuf {
        self.overrides
            .skills_path
            .clone()
            .unwrap_or_else(|| self.config_dir().join("skills"))
    }

    fn settings_file(&self) -> PathBuf {
        self.config_dir().join("settings.json")
    }

    fn project_settings_file(workspace: &Path) -> PathBuf {
        workspace.join(".gemini").join("settings.json")
    }

    fn project_skills_root(workspace: &Path) -> PathBuf {
        workspace.join(".gemini").join("skills")
    }

    fn shared_skills_root(&self) -> PathBuf {
        self.env.home_dir().join(".agents").join("skills")
    }

    fn install_root(&self, scope: Scope, workspace: Option<&Path>) -> Result<PathBuf> {
        match scope {
            Scope::Global => Ok(self.skills_root()),
            Scope::Project => Ok(Self::project_skills_root(&require_workspace(workspace)?)),
            Scope::Local => Err(AgentDockError::Unsupported(
                "Gemini CLI does not have a local skill scope".into(),
            )),
        }
    }

    fn mcp_file_for_scope(&self, scope: Scope, workspace: Option<&Path>) -> Result<PathBuf> {
        match scope {
            Scope::Global => Ok(self.settings_file()),
            Scope::Project => Ok(Self::project_settings_file(&require_workspace(workspace)?)),
            Scope::Local => Err(AgentDockError::Unsupported(
                "Gemini CLI MCP settings have user and project scopes only".into(),
            )),
        }
    }

    fn parse_server(&self, name: &str, value: &Value, config_path: &Path) -> Result<McpServerDefinition> {
        let object = value.as_object().ok_or_else(|| AgentDockError::Parse {
            path: config_path.display().to_string(),
            message: format!("mcpServers.{name} must be a JSON object"),
        })?;
        let command = string_field(object, "command");
        let http_url = string_field(object, "httpUrl");
        let sse_url = string_field(object, "url");
        let transports =
            usize::from(command.is_some()) + usize::from(http_url.is_some()) + usize::from(sse_url.is_some());
        if transports != 1 {
            return Err(AgentDockError::Parse {
                path: config_path.display().to_string(),
                message: format!(
                    "mcpServers.{name} must define exactly one of command, httpUrl, or url (found {transports})"
                ),
            });
        }
        let (transport, url) = if command.is_some() {
            (McpTransport::Stdio, None)
        } else if let Some(url) = http_url {
            (McpTransport::Http, Some(url))
        } else {
            (McpTransport::Sse, sse_url)
        };
        Ok(McpServerDefinition {
            name: name.to_string(),
            description: None,
            transport: Some(transport),
            command,
            args: json_string_array(object.get("args")),
            cwd: string_field(object, "cwd"),
            url,
            env: json_string_map(object.get("env")),
            headers: json_string_map(object.get("headers")),
            enabled: None,
            timeout_ms: object.get("timeout").and_then(Value::as_u64),
            extra: extra_fields(object, SERVER_FIELDS),
        })
    }

    fn build_entry(&self, server: &McpServerDefinition) -> Result<Map<String, Value>> {
        let transport = server.effective_transport().ok_or_else(|| {
            AgentDockError::InvalidInput(format!(
                "MCP server '{}' needs either a command (stdio) or a URL (HTTP/SSE)",
                server.name
            ))
        })?;
        if server.enabled == Some(false) {
            return Err(AgentDockError::Unsupported(
                "Gemini CLI enablement is stored in a separate mcp-server-enablement.json file; disable the server in Gemini CLI"
                    .into(),
            ));
        }
        let mut object: Map<String, Value> = server.extra.clone().into_iter().collect();
        match transport {
            McpTransport::Stdio => {
                if server.url.as_deref().is_some_and(|url| !url.is_empty()) {
                    return Err(AgentDockError::InvalidInput(
                        "stdio MCP server must not have a URL".into(),
                    ));
                }
                if !server.headers.is_empty() {
                    return Err(AgentDockError::InvalidInput(
                        "HTTP headers are only valid for remote MCP servers".into(),
                    ));
                }
                let command = server
                    .command
                    .as_deref()
                    .map(str::trim)
                    .filter(|command| !command.is_empty())
                    .ok_or_else(|| {
                        AgentDockError::InvalidInput("stdio MCP server requires command".into())
                    })?;
                object.insert("command".into(), Value::String(command.into()));
                if !server.args.is_empty() {
                    object.insert("args".into(), json!(server.args));
                }
                if !server.env.is_empty() {
                    object.insert("env".into(), json!(server.env));
                }
                if let Some(cwd) = server.cwd.as_deref().map(str::trim).filter(|cwd| !cwd.is_empty()) {
                    object.insert("cwd".into(), Value::String(cwd.into()));
                }
            }
            McpTransport::Http | McpTransport::Sse => {
                if server.command.is_some() {
                    return Err(AgentDockError::InvalidInput(
                        "remote MCP server must not have a command".into(),
                    ));
                }
                if !server.args.is_empty() || !server.env.is_empty() || server.cwd.is_some() {
                    return Err(AgentDockError::InvalidInput(
                        "args, env, and cwd are only valid for stdio MCP servers".into(),
                    ));
                }
                let url = server
                    .url
                    .as_deref()
                    .map(str::trim)
                    .filter(|url| !url.is_empty())
                    .ok_or_else(|| AgentDockError::InvalidInput("remote MCP server requires url".into()))?;
                if !url.starts_with("http://") && !url.starts_with("https://") {
                    return Err(AgentDockError::InvalidInput(
                        "MCP server URL must start with http:// or https://".into(),
                    ));
                }
                let field = if transport == McpTransport::Http {
                    "httpUrl"
                } else {
                    "url"
                };
                object.insert(field.into(), Value::String(url.into()));
                if !server.headers.is_empty() {
                    object.insert("headers".into(), json!(server.headers));
                }
            }
            McpTransport::Ws => {
                return Err(AgentDockError::Unsupported(
                    "Gemini CLI supports stdio, SSE, and Streamable HTTP MCP servers; WebSocket is not documented".into(),
                ));
            }
            McpTransport::Unknown => {
                return Err(AgentDockError::Unsupported(
                    "unknown MCP transport cannot be written".into(),
                ));
            }
        }
        if let Some(timeout_ms) = server.timeout_ms {
            object.insert("timeout".into(), json!(timeout_ms));
        }
        Ok(object)
    }
}

impl AgentAdapter for GeminiAdapter {
    fn id(&self) -> &str {
        AGENT_ID
    }

    fn display_name(&self) -> &str {
        "Gemini CLI"
    }

    fn cli_path(&self) -> Option<PathBuf> {
        resolve_executable("gemini", &self.env, self.overrides.cli_path.as_deref())
    }

    fn detect(&self) -> Result<AgentDetection> {
        let cli = self.cli_path();
        let version = cli
            .as_ref()
            .and_then(|path| probe_version(path, &["--version"], &self.env, 4));
        let config_dir = self.config_dir();
        let settings = self.settings_file();
        let configured = config_dir.is_dir() || settings.is_file() || self.skills_root().is_dir();
        let mut evidence = Vec::new();
        if let Some(path) = &cli {
            evidence.push(format!("CLI: {}", path.display()));
        } else {
            evidence.push("CLI 'gemini' was not found on PATH".into());
        }
        if let Some(version) = &version {
            evidence.push(format!("Version: {version}"));
        }
        evidence.push(format!("Config dir: {}", config_dir.display()));
        evidence.push(format!("Config: {}", settings.display()));
        evidence.push(format!("Skills: {}", self.skills_root().display()));
        evidence.push(
            "Source verified 2026-12-29: geminicli.com/docs/cli/using-agent-skills + /docs/tools/mcp-server"
                .into(),
        );
        let message = if cli.is_none() && configured {
            Some("Only Gemini CLI configuration was found; the CLI is not on PATH.".into())
        } else if cli.is_none() {
            Some("Gemini CLI was not detected. Install the CLI or set a custom CLI path.".into())
        } else {
            None
        };
        Ok(custom_detection(DetectionInput {
            agent_id: AGENT_ID,
            display_name: self.display_name().to_string(),
            installed: cli.is_some(),
            configured,
            cli_path: cli,
            cli_version: version,
            config_dir: Some(config_dir),
            custom_paths: self.overrides.is_custom(),
            evidence,
            message,
        }))
    }

    fn capabilities(&self) -> AgentCapabilities {
        AgentCapabilities {
            global_skills: true,
            project_skills: true,
            mcp_stdio: true,
            mcp_http: true,
            mcp_sse: true,
            config_edit: true,
            user_config: true,
            project_config: true,
            native_skill_disable: false,
            plugin_skills: true,
        }
    }

    fn discover_skill_locations(&self, workspace: Option<&Path>) -> Result<Vec<SkillLocation>> {
        let mut locations = vec![
            skill_location(
                AGENT_ID,
                self.skills_root(),
                Scope::Global,
                false,
                true,
                &[],
                Some("Personal skills directory; ~/.agents/skills is also discovered as an alias"),
            ),
            skill_location(
                AGENT_ID,
                self.shared_skills_root(),
                Scope::Global,
                true,
                false,
                &["codex", "cursor", "opencode"],
                Some(
                    "Shared user skills alias read by Gemini CLI; AgentDock does not manage this root for Gemini",
                ),
            ),
        ];
        if let Some(workspace) = workspace {
            locations.push(skill_location(
                AGENT_ID,
                Self::project_skills_root(workspace),
                Scope::Project,
                false,
                true,
                &[],
                Some("Project skills directory; .agents/skills is also discovered as an alias"),
            ));
            locations.push(skill_location(
                AGENT_ID,
                workspace.join(".agents").join("skills"),
                Scope::Project,
                true,
                false,
                &["codex", "cursor", "opencode"],
                Some("Shared project skills alias read by Gemini CLI; AgentDock does not manage this root for Gemini"),
            ));
        }
        Ok(locations)
    }

    fn discover_config_locations(&self, workspace: Option<&Path>) -> Result<Vec<ConfigLocation>> {
        let mut locations = vec![config_location(
            AGENT_ID,
            self.settings_file(),
            Scope::Global,
            ConfigFormat::Json,
            ConfigKind::Mcp,
            Some("Gemini CLI user settings; top-level mcpServers"),
        )];
        if let Some(workspace) = workspace {
            locations.push(config_location(
                AGENT_ID,
                Self::project_settings_file(workspace),
                Scope::Project,
                ConfigFormat::Json,
                ConfigKind::Mcp,
                Some("Gemini CLI project settings; top-level mcpServers"),
            ));
        }
        Ok(locations)
    }

    fn plan_skill_install(&self, request: SkillInstallRequest) -> Result<OperationPlan> {
        agentdock_core::skill::validate_skill_name(&request.skill_name)
            .map_err(AgentDockError::InvalidInput)?;
        let workspace_buf = request.workspace.clone();
        let workspace = workspace_buf.as_deref();
        let root = self.install_root(request.scope, workspace)?;
        let target = root.join(&request.skill_name);
        let changes = build_skill_copy_changes(&request.source_dir, &target, request.overwrite)?;
        let mut plan = OperationPlan::new(
            PlanKind::SkillInstall,
            format!(
                "Install skill '{}' for Gemini CLI ({})",
                request.skill_name,
                request.scope.as_str()
            ),
            vec![AGENT_ID.into()],
            changes,
        );
        plan.metadata = install_plan_metadata(
            &request.skill_name,
            &request.content_hash,
            request.version_label.as_deref(),
            AGENT_ID,
            request.scope,
            if request.scope == Scope::Project {
                workspace
            } else {
                None
            },
            &target,
        );
        Ok(plan)
    }

    fn plan_skill_remove(&self, request: SkillRemoveRequest) -> Result<OperationPlan> {
        let workspace_buf = request.workspace.clone();
        let workspace = workspace_buf.as_deref();
        let root = self.install_root(request.scope, workspace)?;
        let root_canonical = root
            .canonicalize()
            .map_err(|e| AgentDockError::io_path("resolve Gemini CLI skills root", &root, e))?;
        let directory_canonical = request
            .directory
            .canonicalize()
            .map_err(|e| AgentDockError::io_path("resolve skill directory", &request.directory, e))?;
        if directory_canonical == root_canonical || !directory_canonical.starts_with(&root_canonical) {
            return Err(AgentDockError::Security(format!(
                "refusing to remove a path outside the Gemini CLI skills root: {}",
                request.directory.display()
            )));
        }
        if directory_canonical.file_name().and_then(|name| name.to_str()) != Some(request.skill_name.as_str())
        {
            return Err(AgentDockError::InvalidInput(
                "skill directory name does not match the skill name".into(),
            ));
        }
        let changes = build_skill_delete_changes(&directory_canonical)?;
        let mut plan = OperationPlan::new(
            PlanKind::SkillRemove,
            format!(
                "Remove skill '{}' from Gemini CLI ({})",
                request.skill_name,
                request.scope.as_str()
            ),
            vec![AGENT_ID.into()],
            changes,
        );
        plan.metadata = removal_plan_metadata(
            &request.skill_name,
            AGENT_ID,
            request.scope,
            if request.scope == Scope::Project {
                workspace
            } else {
                None
            },
            &directory_canonical,
        );
        Ok(plan)
    }

    fn read_mcp_config(&self, workspace: Option<&Path>) -> Result<Vec<McpServerConfig>> {
        let mut sources: Vec<(PathBuf, Scope)> = vec![(self.settings_file(), Scope::Global)];
        if let Some(workspace) = workspace {
            sources.push((Self::project_settings_file(workspace), Scope::Project));
        }
        let mut result = Vec::new();
        for (path, scope) in sources {
            if !path.exists() {
                continue;
            }
            let text = agentdock_config::read_config_text(&path)?;
            if text.trim().is_empty() {
                continue;
            }
            let value = parse_jsonc(&text, &path)?;
            let Some(servers) = value.get("mcpServers") else {
                continue;
            };
            let servers = servers.as_object().ok_or_else(|| AgentDockError::Parse {
                path: path.display().to_string(),
                message: "mcpServers must be a JSON object".into(),
            })?;
            for (name, entry) in servers {
                let server = self.parse_server(name, entry, &path)?;
                result.push(McpServerConfig {
                    server,
                    agent_id: AGENT_ID.into(),
                    scope,
                    config_path: path.clone(),
                    exists: true,
                    readable: true,
                });
            }
        }
        Ok(result)
    }

    fn plan_mcp_config_change(&self, request: McpConfigChange) -> Result<OperationPlan> {
        let path = self.mcp_file_for_scope(request.scope, request.workspace.as_deref())?;
        let existing = std::fs::read_to_string(&path).ok();
        let existing_text = existing.as_deref().unwrap_or("{}");
        let (new_text, summary) = match request.action {
            McpConfigAction::Upsert => {
                agentdock_core::skill::validate_skill_name(&request.server.name).map_err(|_| {
                    AgentDockError::InvalidInput(
                        "MCP server name must use lowercase letters, digits, and hyphens".into(),
                    )
                })?;
                let entry = self.build_entry(&request.server)?;
                let updated = jsonc_set(
                    existing_text,
                    &["mcpServers", &request.server.name],
                    Value::Object(entry),
                )?;
                (
                    updated,
                    format!(
                        "Configure Gemini CLI MCP server '{}' ({})",
                        request.server.name,
                        request.scope.as_str()
                    ),
                )
            }
            McpConfigAction::Remove => {
                if existing.is_none() {
                    let mut plan = empty_plan(
                        PlanKind::McpChange,
                        format!("Remove Gemini CLI MCP server '{}'", request.server.name),
                        AGENT_ID,
                    );
                    plan.warnings.push(format!(
                        "{} does not exist; there is nothing to remove",
                        path.display()
                    ));
                    return Ok(plan);
                }
                let updated = jsonc_remove(existing_text, &["mcpServers", &request.server.name])?;
                (
                    updated,
                    format!(
                        "Remove Gemini CLI MCP server '{}' ({})",
                        request.server.name,
                        request.scope.as_str()
                    ),
                )
            }
        };
        if existing.as_deref() == Some(new_text.as_str()) {
            let mut plan = empty_plan(PlanKind::McpChange, summary, AGENT_ID);
            plan.warnings
                .push("No configuration changes were necessary".into());
            return Ok(plan);
        }
        let change = plan_file_write(&path, new_text.into_bytes(), existing.is_some())?;
        let mut plan = OperationPlan::new(PlanKind::McpChange, summary, vec![AGENT_ID.into()], vec![change]);
        plan.metadata = json!({
            "serverName": request.server.name,
            "action": request.action,
            "configPath": path,
            "scope": request.scope,
            "workspace": request.workspace,
        });
        Ok(plan)
    }

    fn validate_config(&self, workspace: Option<&Path>) -> Result<ValidationReport> {
        let mut issues = Vec::new();
        for location in self.discover_config_locations(workspace)? {
            if !location.exists {
                continue;
            }
            let text = match std::fs::read_to_string(&location.path) {
                Ok(text) => text,
                Err(error) => {
                    issues.push(crate::common::issue(
                        &location.path,
                        format!("could not read configuration: {error}"),
                        FindingSeverity::Critical,
                    ));
                    continue;
                }
            };
            if text.trim().is_empty() {
                continue;
            }
            let value = match parse_jsonc(&text, &location.path) {
                Ok(value) => value,
                Err(error) => {
                    issues.push(crate::common::issue(
                        &location.path,
                        format!("invalid JSON: {error}"),
                        FindingSeverity::Critical,
                    ));
                    continue;
                }
            };
            let Some(servers) = value.get("mcpServers") else {
                continue;
            };
            let Some(servers) = servers.as_object() else {
                issues.push(crate::common::issue(
                    &location.path,
                    "mcpServers must be an object",
                    FindingSeverity::High,
                ));
                continue;
            };
            for (name, server) in servers {
                let Some(object) = server.as_object() else {
                    issues.push(crate::common::issue(
                        &location.path,
                        format!("mcpServers.{name} must be an object"),
                        FindingSeverity::High,
                    ));
                    continue;
                };
                let transports = ["command", "httpUrl", "url"]
                    .iter()
                    .filter(|key| object.get(**key).is_some())
                    .count();
                if transports != 1 {
                    issues.push(crate::common::issue(
                        &location.path,
                        format!("MCP server '{name}' must define exactly one of command, httpUrl, or url"),
                        FindingSeverity::High,
                    ));
                }
                for key in ["httpUrl", "url"] {
                    if let Some(url) = string_field(object, key)
                        && !url.starts_with("http://")
                        && !url.starts_with("https://")
                    {
                        issues.push(crate::common::issue(
                            &location.path,
                            format!("MCP server '{name}' field '{key}' must start with http:// or https://"),
                            FindingSeverity::High,
                        ));
                    }
                }
            }
        }
        Ok(ValidationReport {
            agent_id: AGENT_ID.into(),
            checked_at: Utc::now(),
            ok: issues.is_empty(),
            issues,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentdock_core::models::DetectionStatus;

    fn adapter(home: &Path) -> GeminiAdapter {
        GeminiAdapter::new(AdapterEnvironment::with_home(home), AdapterOverrides::default())
    }

    #[test]
    fn uses_gemini_paths_and_detects_config_without_cli() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path();
        std::fs::create_dir_all(home.join(".gemini")).expect("config dir");
        std::fs::write(home.join(".gemini").join("settings.json"), r#"{"mcpServers":{}}"#).expect("settings");
        let adapter = adapter(home);
        let detection = adapter.detect().expect("detect");
        assert_eq!(detection.status, DetectionStatus::ConfigOnly);
        assert!(detection.cli_path.is_none());
        assert_eq!(adapter.skills_root(), home.join(".gemini").join("skills"));
        let workspace = tmp.path().join("workspace");
        let locations = adapter
            .discover_skill_locations(Some(&workspace))
            .expect("locations");
        assert!(
            locations
                .iter()
                .any(|location| location.path == workspace.join(".gemini").join("skills"))
        );
        assert!(
            locations.iter().any(
                |location| location.path == workspace.join(".agents").join("skills") && location.read_only
            )
        );
    }

    #[test]
    fn reads_and_plans_gemini_mcp_entries() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path();
        std::fs::create_dir_all(home.join(".gemini")).expect("config dir");
        let path = home.join(".gemini").join("settings.json");
        std::fs::write(
            &path,
            r#"{"mcpServers":{"local":{"command":"npx","args":["-y","x"],"timeout":5000},"http":{"httpUrl":"https://example.test/mcp","headers":{"X-Test":"1"}},"sse":{"url":"https://example.test/sse"}}}"#,
        )
        .expect("settings");
        let adapter = adapter(home);
        let servers = adapter.read_mcp_config(None).expect("read");
        assert_eq!(servers.len(), 3);
        let http = servers
            .iter()
            .find(|server| server.server.name == "http")
            .expect("http");
        assert_eq!(http.server.transport, Some(McpTransport::Http));
        assert_eq!(http.server.headers.get("X-Test").map(String::as_str), Some("1"));
        let (request, action) = (
            McpServerDefinition {
                name: "new-server".into(),
                transport: Some(McpTransport::Http),
                url: Some("https://example.test/new".into()),
                ..McpServerDefinition::default()
            },
            McpConfigAction::Upsert,
        );
        let plan = adapter
            .plan_mcp_config_change(McpConfigChange {
                action,
                server: request,
                scope: Scope::Global,
                workspace: None,
            })
            .expect("plan");
        assert_eq!(plan.agent_ids, vec![AGENT_ID.to_string()]);
        let bytes = plan.changes[0].new_bytes.as_ref().expect("new bytes");
        let value: Value = serde_json::from_slice(bytes).expect("parse");
        assert_eq!(
            value["mcpServers"]["new-server"]["httpUrl"],
            Value::String("https://example.test/new".into())
        );
    }
}
