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

pub const AGENT_ID: &str = "claude-code";

#[derive(Debug, Clone)]
pub struct ClaudeAdapter {
    env: AdapterEnvironment,
    overrides: AdapterOverrides,
}

impl ClaudeAdapter {
    pub fn new(env: AdapterEnvironment, overrides: AdapterOverrides) -> Self {
        Self { env, overrides }
    }

    /// `.claude` directory (or custom/CLAUDE_CONFIG_DIR equivalent).
    pub fn config_dir(&self) -> PathBuf {
        if let Some(path) = &self.overrides.config_path {
            return path.clone();
        }
        self.env
            .var_path("CLAUDE_CONFIG_DIR")
            .unwrap_or_else(|| self.env.home_dir().join(".claude"))
    }

    fn uses_custom_config_dir(&self) -> bool {
        self.overrides.config_path.is_some() || self.env.var_path("CLAUDE_CONFIG_DIR").is_some()
    }

    /// Personal MCP file. With a custom config dir this is `<dir>/.claude.json`,
    /// matching the documented `CLAUDE_CONFIG_DIR` behavior; otherwise it is
    /// `~/.claude.json`.
    pub fn user_mcp_file(&self) -> PathBuf {
        if self.uses_custom_config_dir() {
            self.config_dir().join(".claude.json")
        } else {
            self.env.home_dir().join(".claude.json")
        }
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

    fn project_skills_root(workspace: &Path) -> PathBuf {
        workspace.join(".claude").join("skills")
    }

    fn project_mcp_file(workspace: &Path) -> PathBuf {
        workspace.join(".mcp.json")
    }

    fn install_root(&self, scope: Scope, workspace: Option<&Path>) -> Result<PathBuf> {
        match scope {
            Scope::Global => Ok(self.skills_root()),
            Scope::Project => Ok(Self::project_skills_root(&require_workspace(workspace)?)),
            Scope::Local => Err(AgentDockError::Unsupported(
                "Claude Code does not have a local skill scope".into(),
            )),
        }
    }

    fn mcp_file_for_scope(&self, scope: Scope, workspace: Option<&Path>) -> Result<PathBuf> {
        match scope {
            Scope::Global => Ok(self.user_mcp_file()),
            Scope::Project => Ok(Self::project_mcp_file(&require_workspace(workspace)?)),
            Scope::Local => Err(AgentDockError::Unsupported(
                "editing local-scope Claude MCP entries in ~/.claude.json project state is not supported in v0.1".into(),
            )),
        }
    }

    fn parse_server(&self, name: &str, value: &Value, config_path: &Path) -> Result<McpServerDefinition> {
        let object = value.as_object().ok_or_else(|| AgentDockError::Parse {
            path: config_path.display().to_string(),
            message: format!("mcpServers.{name} must be a JSON object"),
        })?;
        let raw_type = string_field(object, "type");
        let command = string_field(object, "command");
        let url = string_field(object, "url");
        let transport = match raw_type.as_deref().map(str::to_ascii_lowercase).as_deref() {
            Some("stdio") | None if command.is_some() => McpTransport::Stdio,
            Some("http") | Some("streamable-http") => McpTransport::Http,
            Some("sse") => McpTransport::Sse,
            Some("ws") => McpTransport::Ws,
            None => {
                if url.is_some() {
                    return Err(AgentDockError::Parse {
                        path: config_path.display().to_string(),
                        message: format!(
                            "MCP server '{name}' has a url but no type; Claude Code requires \"type\": \"http\", \"sse\", or \"ws\""
                        ),
                    });
                }
                return Err(AgentDockError::Parse {
                    path: config_path.display().to_string(),
                    message: format!("MCP server '{name}' has no recognizable type or command"),
                });
            }
            Some(other) => {
                return Err(AgentDockError::Parse {
                    path: config_path.display().to_string(),
                    message: format!("MCP server '{name}' uses unsupported type '{other}'"),
                });
            }
        };

        let extra = extra_fields(
            object,
            &["type", "command", "args", "env", "cwd", "url", "headers"],
        );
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
            timeout_ms: None,
            extra,
        })
    }

    fn build_entry(&self, server: &McpServerDefinition) -> Result<Map<String, Value>> {
        let transport = server.effective_transport().ok_or_else(|| {
            AgentDockError::InvalidInput(format!(
                "MCP server '{}' needs either a command (stdio) or a URL (Streamable HTTP)",
                server.name
            ))
        })?;
        if server.enabled == Some(false) {
            return Err(AgentDockError::Unsupported(
                "Claude Code has no documented per-entry enabled flag; disable the server in Claude Code or remove it".into(),
            ));
        }
        if server.timeout_ms.is_some() {
            return Err(AgentDockError::Unsupported(
                "Claude Code does not document a per-server timeout field in MCP JSON".into(),
            ));
        }
        let mut object: Map<String, Value> = server.extra.clone().into_iter().collect();
        match transport {
            McpTransport::Stdio => {
                if server.url.as_deref().is_some_and(|u| !u.is_empty()) {
                    return Err(AgentDockError::InvalidInput(
                        "stdio MCP server must not have a URL".into(),
                    ));
                }
                if server.cwd.is_some() {
                    return Err(AgentDockError::Unsupported(
                        "Claude Code does not document a cwd field for MCP stdio servers".into(),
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
                    .filter(|c| !c.is_empty())
                    .ok_or_else(|| {
                        AgentDockError::InvalidInput("stdio MCP server requires command".into())
                    })?;
                object.insert("type".into(), Value::String("stdio".into()));
                object.insert("command".into(), Value::String(command.into()));
                if !server.args.is_empty() {
                    object.insert("args".into(), json!(server.args));
                }
                if !server.env.is_empty() {
                    object.insert("env".into(), json!(server.env));
                }
            }
            McpTransport::Http | McpTransport::Sse | McpTransport::Ws => {
                if server.command.is_some() {
                    return Err(AgentDockError::InvalidInput(
                        "remote MCP server must not have a command".into(),
                    ));
                }
                if !server.env.is_empty() {
                    return Err(AgentDockError::InvalidInput(
                        "env is only valid for stdio MCP servers".into(),
                    ));
                }
                if server.cwd.is_some() {
                    return Err(AgentDockError::Unsupported(
                        "Claude Code does not document a cwd field for MCP servers".into(),
                    ));
                }
                let url = server
                    .url
                    .as_deref()
                    .map(str::trim)
                    .filter(|u| !u.is_empty())
                    .ok_or_else(|| AgentDockError::InvalidInput("remote MCP server requires url".into()))?;
                if !url.starts_with("http://") && !url.starts_with("https://") {
                    return Err(AgentDockError::InvalidInput(
                        "MCP server URL must start with http:// or https://".into(),
                    ));
                }
                let type_value = match transport {
                    McpTransport::Http => "http",
                    McpTransport::Sse => "sse",
                    McpTransport::Ws => "ws",
                    McpTransport::Stdio => "stdio",
                    McpTransport::Unknown => {
                        return Err(AgentDockError::Unsupported(
                            "unknown MCP transport cannot be written".into(),
                        ));
                    }
                };
                object.insert("type".into(), Value::String(type_value.into()));
                object.insert("url".into(), Value::String(url.into()));
                if !server.headers.is_empty() {
                    object.insert("headers".into(), json!(server.headers));
                }
            }
            McpTransport::Unknown => {
                return Err(AgentDockError::Unsupported(
                    "unknown MCP transport cannot be written".into(),
                ));
            }
        }
        Ok(object)
    }
}

impl AgentAdapter for ClaudeAdapter {
    fn id(&self) -> &str {
        AGENT_ID
    }

    fn display_name(&self) -> &str {
        "Claude Code"
    }

    fn cli_path(&self) -> Option<PathBuf> {
        resolve_executable("claude", &self.env, self.overrides.cli_path.as_deref())
    }

    fn detect(&self) -> Result<AgentDetection> {
        let cli = self.cli_path();
        let version = cli
            .as_ref()
            .and_then(|path| probe_version(path, &["--version"], &self.env, 4));
        let config_dir = self.config_dir();
        let configured = config_dir.is_dir() || self.user_mcp_file().is_file();
        let mut evidence = Vec::new();
        if let Some(path) = &cli {
            evidence.push(format!("CLI: {}", path.display()));
        } else {
            evidence.push("CLI 'claude' was not found on PATH".into());
        }
        if let Some(version) = &version {
            evidence.push(format!("Version: {version}"));
        }
        evidence.push(format!("Config dir: {}", config_dir.display()));
        if self.user_mcp_file().is_file() {
            evidence.push(format!("User MCP file: {}", self.user_mcp_file().display()));
        }
        evidence.push("Source verified 2026-12-27: code.claude.com/docs/en/skills + /mcp".into());
        let message = if cli.is_none() && configured {
            Some("Only Claude Code configuration was found; the CLI is not on PATH.".into())
        } else if cli.is_none() {
            Some("Claude Code was not detected. Install the CLI or set a custom CLI path.".into())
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
        let mut locations = vec![skill_location(
            AGENT_ID,
            self.skills_root(),
            Scope::Global,
            false,
            true,
            &[],
            Some("Personal skills directory"),
        )];
        if let Some(workspace) = workspace {
            locations.push(skill_location(
                AGENT_ID,
                Self::project_skills_root(workspace),
                Scope::Project,
                false,
                true,
                &[],
                Some("Root project skills directory; nested .claude/skills require a workspace scan"),
            ));
        }
        Ok(locations)
    }

    fn discover_config_locations(&self, workspace: Option<&Path>) -> Result<Vec<ConfigLocation>> {
        let mut locations = vec![
            config_location(
                AGENT_ID,
                self.user_mcp_file(),
                Scope::Global,
                ConfigFormat::Json,
                ConfigKind::Mcp,
                Some("Top-level mcpServers hold user-scoped servers; Claude Code owns this file"),
            ),
            config_location(
                AGENT_ID,
                self.settings_file(),
                Scope::Global,
                ConfigFormat::Json,
                ConfigKind::Settings,
                Some("User settings"),
            ),
        ];
        if let Some(workspace) = workspace {
            locations.push(config_location(
                AGENT_ID,
                Self::project_mcp_file(workspace),
                Scope::Project,
                ConfigFormat::Json,
                ConfigKind::Mcp,
                Some("Project-scoped MCP servers require approval in Claude Code"),
            ));
            locations.push(config_location(
                AGENT_ID,
                workspace.join(".claude").join("settings.json"),
                Scope::Project,
                ConfigFormat::Json,
                ConfigKind::Settings,
                Some("Shared project settings"),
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
                "Install skill '{}' for Claude Code ({})",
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
        let root_canonical = root.canonicalize().map_err(|e| {
            AgentDockError::io_path(
                &format!("resolve Claude Code {} skills root", request.scope.as_str()),
                &root,
                e,
            )
        })?;
        let directory_canonical = request
            .directory
            .canonicalize()
            .map_err(|e| AgentDockError::io_path("resolve skill directory", &request.directory, e))?;
        if directory_canonical == root_canonical || !directory_canonical.starts_with(&root_canonical) {
            return Err(AgentDockError::Security(format!(
                "refusing to remove a path outside the Claude Code skills root: {}",
                request.directory.display()
            )));
        }
        if directory_canonical.file_name().and_then(|n| n.to_str()) != Some(request.skill_name.as_str()) {
            return Err(AgentDockError::InvalidInput(
                "skill directory name does not match the skill name".into(),
            ));
        }
        let changes = build_skill_delete_changes(&directory_canonical)?;
        let mut plan = OperationPlan::new(
            PlanKind::SkillRemove,
            format!(
                "Remove skill '{}' from Claude Code ({})",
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
        let mut sources: Vec<(PathBuf, Scope, &str)> = Vec::new();
        sources.push((self.user_mcp_file(), Scope::Global, "mcpServers"));
        let local_config = self.user_mcp_file();
        if let Some(workspace) = workspace {
            sources.push((Self::project_mcp_file(workspace), Scope::Project, "mcpServers"));
        }

        let mut result = Vec::new();
        for (path, scope, key) in sources {
            if !path.exists() {
                continue;
            }
            let text = agentdock_config::read_config_text(&path)?;
            if text.trim().is_empty() {
                continue;
            }
            let value = parse_jsonc(&text, &path)?;
            if let Some(servers) = value.get(key) {
                let servers = servers.as_object().ok_or_else(|| AgentDockError::Parse {
                    path: path.display().to_string(),
                    message: format!("{key} must be a JSON object"),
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
        }

        // Local scope is stored under projects[<path>].mcpServers. It is read-only
        // in AgentDock 0.1, but must still be visible as configured.
        if let Some(workspace) = workspace
            && local_config.exists()
        {
            let text = agentdock_config::read_config_text(&local_config)?;
            if !text.trim().is_empty() {
                let value = parse_jsonc(&text, &local_config)?;
                let project_keys = [
                    workspace.to_string_lossy().to_string(),
                    workspace
                        .canonicalize()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default(),
                ];
                if let Some(projects) = value.get("projects").and_then(Value::as_object) {
                    for project_key in project_keys {
                        if let Some(servers) = projects
                            .get(&project_key)
                            .and_then(|p| p.get("mcpServers"))
                            .and_then(Value::as_object)
                        {
                            for (name, entry) in servers {
                                let server = self.parse_server(name, entry, &local_config)?;
                                if !result.iter().any(|existing| {
                                    existing.scope == Scope::Local && existing.server.name == server.name
                                }) {
                                    result.push(McpServerConfig {
                                        server,
                                        agent_id: AGENT_ID.into(),
                                        scope: Scope::Local,
                                        config_path: local_config.clone(),
                                        exists: true,
                                        readable: true,
                                    });
                                }
                            }
                        }
                    }
                }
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
                        "Configure Claude Code MCP server '{}' ({})",
                        request.server.name,
                        request.scope.as_str()
                    ),
                )
            }
            McpConfigAction::Remove => {
                if existing.is_none() {
                    let mut plan = empty_plan(
                        PlanKind::McpChange,
                        format!("Remove Claude Code MCP server '{}'", request.server.name),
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
                        "Remove Claude Code MCP server '{}' ({})",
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
            match std::fs::read_to_string(&location.path) {
                Ok(text) => {
                    if text.trim().is_empty() {
                        continue;
                    }
                    if let Err(error) = parse_jsonc(&text, &location.path) {
                        issues.push(crate::common::issue(
                            &location.path,
                            format!("invalid JSON: {error}"),
                            FindingSeverity::Critical,
                        ));
                        continue;
                    }
                    if location.kind == ConfigKind::Mcp
                        && let Ok(value) = parse_jsonc(&text, &location.path)
                        && let Some(servers) = value.get("mcpServers")
                        && let Some(servers) = servers.as_object()
                    {
                        for (name, server) in servers {
                            let Some(object) = server.as_object() else {
                                issues.push(crate::common::issue(
                                    &location.path,
                                    format!("mcpServers.{name} must be an object"),
                                    FindingSeverity::High,
                                ));
                                continue;
                            };
                            if object.get("url").is_some() && string_field(object, "type").is_none() {
                                issues.push(crate::common::issue(
                                    &location.path,
                                    format!("MCP server '{name}' has url but no type; add type http/sse/ws"),
                                    FindingSeverity::Critical,
                                ));
                            }
                            if object.get("command").is_none() && object.get("url").is_none() {
                                issues.push(crate::common::issue(
                                    &location.path,
                                    format!("MCP server '{name}' has neither command nor url"),
                                    FindingSeverity::High,
                                ));
                            }
                        }
                    }
                }
                Err(error) => issues.push(crate::common::issue(
                    &location.path,
                    format!("could not read configuration: {error}"),
                    FindingSeverity::Critical,
                )),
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
