use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use agentdock_config::{parse_toml, toml_remove_table, toml_upsert_table};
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
    DetectionInput, bool_field, config_location, custom_detection, empty_plan, extra_fields,
    install_plan_metadata, json_string_array, json_string_map, number_field, removal_plan_metadata,
    require_workspace, skill_location, string_field,
};
use crate::env::{AdapterEnvironment, AdapterOverrides};

pub const AGENT_ID: &str = "codex";

#[derive(Debug, Clone)]
pub struct CodexAdapter {
    env: AdapterEnvironment,
    overrides: AdapterOverrides,
}

impl CodexAdapter {
    pub fn new(env: AdapterEnvironment, overrides: AdapterOverrides) -> Self {
        Self { env, overrides }
    }

    pub fn global_config_file(&self) -> PathBuf {
        if let Some(path) = &self.overrides.config_path {
            if path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("toml"))
            {
                return path.clone();
            }
            return path.join("config.toml");
        }
        self.env
            .var_path("CODEX_HOME")
            .unwrap_or_else(|| self.env.home_dir().join(".codex"))
            .join("config.toml")
    }

    pub fn global_skills_root(&self) -> PathBuf {
        self.overrides
            .skills_path
            .clone()
            .unwrap_or_else(|| self.env.home_dir().join(".agents").join("skills"))
    }

    fn project_config_file(&self, workspace: &Path) -> PathBuf {
        workspace.join(".codex").join("config.toml")
    }

    fn project_skills_root(&self, workspace: &Path) -> PathBuf {
        workspace.join(".agents").join("skills")
    }

    fn install_root(&self, scope: Scope, workspace: Option<&Path>) -> Result<PathBuf> {
        match scope {
            Scope::Global => Ok(self.global_skills_root()),
            Scope::Project => Ok(self.project_skills_root(&require_workspace(workspace)?)),
            Scope::Local => Err(AgentDockError::Unsupported(
                "Codex does not have a separate local skill scope".into(),
            )),
        }
    }

    fn config_file_for_scope(&self, scope: Scope, workspace: Option<&Path>) -> Result<PathBuf> {
        match scope {
            Scope::Global => Ok(self.global_config_file()),
            Scope::Project => Ok(self.project_config_file(&require_workspace(workspace)?)),
            Scope::Local => Err(AgentDockError::Unsupported(
                "Codex MCP configuration supports user and project scope; local scope is not available"
                    .into(),
            )),
        }
    }

    fn parse_server(&self, name: &str, value: &Value, config_path: &Path) -> Result<McpServerDefinition> {
        let object = value.as_object().ok_or_else(|| AgentDockError::Parse {
            path: config_path.display().to_string(),
            message: format!("mcp_servers.{name} must be a table"),
        })?;
        let command = string_field(object, "command");
        let url = string_field(object, "url");
        let transport = if command.is_some() {
            Some(McpTransport::Stdio)
        } else if url.is_some() {
            Some(McpTransport::Http)
        } else {
            None
        };
        let args = json_string_array(object.get("args"));
        let env = json_string_map(object.get("env"));
        let headers = json_string_map(object.get("http_headers"));
        let enabled = bool_field(object, "enabled");
        let timeout_ms = number_field(object, "startup_timeout_ms")
            .or_else(|| number_field(object, "startup_timeout_sec").map(|secs| secs.saturating_mul(1000)));

        let mut extra = extra_fields(
            object,
            &[
                "command",
                "args",
                "env",
                "cwd",
                "url",
                "http_headers",
                "enabled",
                "startup_timeout_ms",
                "startup_timeout_sec",
            ],
        );
        if command.is_some() && url.is_some() {
            extra.insert("url".into(), Value::String(url.clone().unwrap_or_default()));
        }
        if command.is_some() && !headers.is_empty() {
            extra.insert("http_headers".into(), json!(headers));
        }

        Ok(McpServerDefinition {
            name: name.to_string(),
            description: None,
            transport,
            command,
            args,
            cwd: string_field(object, "cwd"),
            url: if transport == Some(McpTransport::Http) {
                url
            } else {
                None
            },
            env,
            headers: if transport == Some(McpTransport::Http) {
                headers
            } else {
                BTreeMap::new()
            },
            enabled,
            timeout_ms,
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
        let mut object: Map<String, Value> = server.extra.clone().into_iter().collect();
        object.remove("startup_timeout_ms");
        object.remove("startup_timeout_sec");
        match transport {
            McpTransport::Stdio => {
                if server.url.as_deref().is_some_and(|u| !u.is_empty()) {
                    return Err(AgentDockError::InvalidInput(
                        "stdio MCP server must not have a URL".into(),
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
                object.insert("command".into(), Value::String(command.into()));
                if !server.args.is_empty() {
                    object.insert("args".into(), json!(server.args));
                }
                if !server.env.is_empty() {
                    object.insert("env".into(), json!(server.env));
                }
                if let Some(cwd) = &server.cwd {
                    object.insert("cwd".into(), Value::String(cwd.clone()));
                }
                if !server.headers.is_empty() {
                    return Err(AgentDockError::InvalidInput(
                        "HTTP headers are only valid for HTTP MCP servers".into(),
                    ));
                }
            }
            McpTransport::Http => {
                if server.command.is_some() {
                    return Err(AgentDockError::InvalidInput(
                        "HTTP MCP server must not have a command".into(),
                    ));
                }
                let url = server
                    .url
                    .as_deref()
                    .map(str::trim)
                    .filter(|u| !u.is_empty())
                    .ok_or_else(|| AgentDockError::InvalidInput("HTTP MCP server requires url".into()))?;
                if !url.starts_with("http://") && !url.starts_with("https://") {
                    return Err(AgentDockError::InvalidInput(
                        "MCP server URL must start with http:// or https://".into(),
                    ));
                }
                object.insert("url".into(), Value::String(url.into()));
                if !server.headers.is_empty() {
                    object.insert("http_headers".into(), json!(server.headers));
                }
                if !server.env.is_empty() {
                    return Err(AgentDockError::InvalidInput(
                        "env is only valid for Codex stdio MCP servers; use http_headers for HTTP".into(),
                    ));
                }
            }
            McpTransport::Sse | McpTransport::Ws | McpTransport::Unknown => {
                return Err(AgentDockError::Unsupported(
                    "Codex config supports stdio and Streamable HTTP MCP servers; SSE/WebSocket were not verified".into(),
                ));
            }
        }
        if let Some(enabled) = server.enabled {
            object.insert("enabled".into(), Value::Bool(enabled));
        }
        if let Some(timeout_ms) = server.timeout_ms {
            object.insert("startup_timeout_ms".into(), json!(timeout_ms));
        }
        // `description` is not a documented Codex MCP field; do not invent it.
        Ok(object)
    }
}

impl AgentAdapter for CodexAdapter {
    fn id(&self) -> &str {
        AGENT_ID
    }

    fn display_name(&self) -> &str {
        "OpenAI Codex"
    }

    fn cli_path(&self) -> Option<PathBuf> {
        resolve_executable("codex", &self.env, self.overrides.cli_path.as_deref())
    }

    fn detect(&self) -> Result<AgentDetection> {
        let cli = self.cli_path();
        let version = cli
            .as_ref()
            .and_then(|path| probe_version(path, &["--version"], &self.env, 3));
        let config_file = self.global_config_file();
        let skills_root = self.global_skills_root();
        let configured = config_file.is_file() || skills_root.is_dir();
        let mut evidence = Vec::new();
        if let Some(path) = &cli {
            evidence.push(format!("CLI: {}", path.display()));
        } else {
            evidence.push("CLI 'codex' was not found on PATH".into());
        }
        if let Some(version) = &version {
            evidence.push(format!("Version: {version}"));
        }
        if config_file.is_file() {
            evidence.push(format!("Config: {}", config_file.display()));
        }
        if skills_root.is_dir() {
            evidence.push(format!("Skills: {}", skills_root.display()));
        }
        evidence.push("Source verified 2026-12-27: learn.chatgpt.com/docs/build-skills".into());
        let message = if cli.is_none() && configured {
            Some("Only Codex configuration was found; the CLI is not on PATH.".into())
        } else if cli.is_none() {
            Some("Codex was not detected. Install the CLI or set a custom CLI path.".into())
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
            config_dir: config_file.parent().map(Path::to_path_buf),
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
            mcp_sse: false,
            config_edit: true,
            user_config: true,
            project_config: true,
            native_skill_disable: true,
            plugin_skills: true,
        }
    }

    fn discover_skill_locations(&self, workspace: Option<&Path>) -> Result<Vec<SkillLocation>> {
        let mut locations = vec![skill_location(
            AGENT_ID,
            self.global_skills_root(),
            Scope::Global,
            false,
            true,
            &["cursor"],
            Some("Official user skills root; Cursor also reads this shared directory"),
        )];
        if let Some(workspace) = workspace {
            locations.push(skill_location(
                AGENT_ID,
                self.project_skills_root(workspace),
                Scope::Project,
                false,
                true,
                &["cursor"],
                Some("Repository .agents/skills root"),
            ));
        }
        Ok(locations)
    }

    fn discover_config_locations(&self, workspace: Option<&Path>) -> Result<Vec<ConfigLocation>> {
        let mut locations = vec![config_location(
            AGENT_ID,
            self.global_config_file(),
            Scope::Global,
            ConfigFormat::Toml,
            ConfigKind::Mcp,
            Some("User config; contains [mcp_servers.*] and [[skills.config]]"),
        )];
        if let Some(workspace) = workspace {
            locations.push(config_location(
                AGENT_ID,
                self.project_config_file(workspace),
                Scope::Project,
                ConfigFormat::Toml,
                ConfigKind::Mcp,
                Some("Loaded by Codex only after the project is trusted"),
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
                "Install skill '{}' for Codex ({})",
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
            match request.scope {
                Scope::Project => workspace,
                _ => None,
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
                &format!("resolve Codex {} skills root", request.scope.as_str()),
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
                "refusing to remove a path outside the Codex skills root: {}",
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
                "Remove skill '{}' from Codex ({})",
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
            match request.scope {
                Scope::Project => workspace,
                _ => None,
            },
            &directory_canonical,
        );
        Ok(plan)
    }

    fn read_mcp_config(&self, workspace: Option<&Path>) -> Result<Vec<McpServerConfig>> {
        let mut sources = vec![(self.global_config_file(), Scope::Global)];
        if let Some(workspace) = workspace {
            sources.push((self.project_config_file(workspace), Scope::Project));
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
            let value = parse_toml(&text, &path)?;
            let Some(servers) = value.get("mcp_servers") else {
                continue;
            };
            let servers = servers.as_object().ok_or_else(|| AgentDockError::Parse {
                path: path.display().to_string(),
                message: "mcp_servers must be a TOML table".into(),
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
        let path = self.config_file_for_scope(request.scope, request.workspace.as_deref())?;
        let existing = std::fs::read_to_string(&path).ok();
        let existing_text = existing.as_deref().unwrap_or_default();
        let (new_text, summary) = match request.action {
            McpConfigAction::Upsert => {
                agentdock_core::skill::validate_skill_name(&request.server.name).map_err(|_| {
                    AgentDockError::InvalidInput(
                        "MCP server name must be lowercase letters, digits, and hyphens".into(),
                    )
                })?;
                let entry = self.build_entry(&request.server)?;
                let updated =
                    toml_upsert_table(existing_text, &["mcp_servers", &request.server.name], &entry)?;
                (
                    updated,
                    format!(
                        "Configure Codex MCP server '{}' ({})",
                        request.server.name,
                        request.scope.as_str()
                    ),
                )
            }
            McpConfigAction::Remove => {
                if existing.is_none() {
                    let mut plan = empty_plan(
                        PlanKind::McpChange,
                        format!("Remove Codex MCP server '{}'", request.server.name),
                        AGENT_ID,
                    );
                    plan.warnings.push(format!(
                        "{} does not exist; there is nothing to remove",
                        path.display()
                    ));
                    return Ok(plan);
                }
                let updated = toml_remove_table(existing_text, &["mcp_servers", &request.server.name])?;
                (
                    updated,
                    format!(
                        "Remove Codex MCP server '{}' ({})",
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
                    match parse_toml(&text, &location.path) {
                        Ok(value) => {
                            if let Some(servers) = value.get("mcp_servers") {
                                if let Some(servers) = servers.as_object() {
                                    for (name, server) in servers {
                                        let Some(object) = server.as_object() else {
                                            issues.push(crate::common::issue(
                                                &location.path,
                                                format!("mcp_servers.{name} must be a table"),
                                                FindingSeverity::High,
                                            ));
                                            continue;
                                        };
                                        let has_command = string_field(object, "command").is_some();
                                        let has_url = string_field(object, "url").is_some();
                                        if has_command == has_url {
                                            issues.push(crate::common::issue(
                                                &location.path,
                                                format!(
                                                    "mcp_servers.{name} must define exactly one of command or url"
                                                ),
                                                FindingSeverity::High,
                                            ));
                                        }
                                        if let Some(enabled) = object.get("enabled")
                                            && !enabled.is_boolean()
                                        {
                                            issues.push(crate::common::issue(
                                                &location.path,
                                                format!("mcp_servers.{name}.enabled must be a boolean"),
                                                FindingSeverity::Medium,
                                            ));
                                        }
                                    }
                                } else {
                                    issues.push(crate::common::issue(
                                        &location.path,
                                        "mcp_servers must be a table",
                                        FindingSeverity::High,
                                    ));
                                }
                            }
                        }
                        Err(error) => issues.push(crate::common::issue(
                            &location.path,
                            error.to_string(),
                            FindingSeverity::Critical,
                        )),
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
