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

pub const AGENT_ID: &str = "cursor";

#[derive(Debug, Clone)]
pub struct CursorAdapter {
    env: AdapterEnvironment,
    overrides: AdapterOverrides,
}

impl CursorAdapter {
    pub fn new(env: AdapterEnvironment, overrides: AdapterOverrides) -> Self {
        Self { env, overrides }
    }

    pub fn config_root(&self) -> PathBuf {
        self.overrides
            .config_path
            .clone()
            .unwrap_or_else(|| self.env.home_dir().join(".cursor"))
    }

    pub fn skills_root(&self) -> PathBuf {
        self.overrides
            .skills_path
            .clone()
            .unwrap_or_else(|| self.config_root().join("skills"))
    }

    fn global_mcp_file(&self) -> PathBuf {
        self.config_root().join("mcp.json")
    }

    fn project_mcp_file(workspace: &Path) -> PathBuf {
        workspace.join(".cursor").join("mcp.json")
    }

    fn install_root(&self, scope: Scope, workspace: Option<&Path>) -> Result<PathBuf> {
        match scope {
            Scope::Global => Ok(self.skills_root()),
            Scope::Project => Ok(require_workspace(workspace)?.join(".cursor").join("skills")),
            Scope::Local => Err(AgentDockError::Unsupported(
                "Cursor does not have a local skill scope".into(),
            )),
        }
    }

    fn mcp_file_for_scope(&self, scope: Scope, workspace: Option<&Path>) -> Result<PathBuf> {
        match scope {
            Scope::Global => Ok(self.global_mcp_file()),
            Scope::Project => Ok(Self::project_mcp_file(&require_workspace(workspace)?)),
            Scope::Local => Err(AgentDockError::Unsupported(
                "Cursor MCP configuration supports global and project scope".into(),
            )),
        }
    }

    fn app_evidence(&self) -> Option<PathBuf> {
        if cfg!(target_os = "windows") {
            let mut candidates = Vec::new();
            if let Some(local) = self.env.var_path("LOCALAPPDATA") {
                candidates.push(local.join("Programs").join("cursor").join("Cursor.exe"));
            }
            if let Some(program_files) = self.env.var_path("PROGRAMFILES") {
                candidates.push(program_files.join("Cursor").join("Cursor.exe"));
            }
            candidates.into_iter().find(|path| path.is_file())
        } else if cfg!(target_os = "macos") {
            let mut candidates = vec![PathBuf::from("/Applications/Cursor.app")];
            candidates.push(self.env.home_dir().join("Applications").join("Cursor.app"));
            candidates.into_iter().find(|path| path.exists())
        } else {
            None
        }
    }

    fn read_servers_from_file(
        &self,
        path: &Path,
        scope: Scope,
        result: &mut Vec<McpServerConfig>,
    ) -> Result<()> {
        if !path.exists() {
            return Ok(());
        }
        let text = agentdock_config::read_config_text(path)?;
        if text.trim().is_empty() {
            return Ok(());
        }
        let value = parse_jsonc(&text, path)?;
        let Some(servers) = value.get("mcpServers") else {
            return Ok(());
        };
        let servers = servers.as_object().ok_or_else(|| AgentDockError::Parse {
            path: path.display().to_string(),
            message: "mcpServers must be a JSON object".into(),
        })?;
        for (name, entry) in servers {
            result.push(McpServerConfig {
                server: self.parse_server(name, entry, path)?,
                agent_id: AGENT_ID.into(),
                scope,
                config_path: path.to_path_buf(),
                exists: true,
                readable: true,
            });
        }
        Ok(())
    }

    fn parse_server(&self, name: &str, value: &Value, config_path: &Path) -> Result<McpServerDefinition> {
        let object = value.as_object().ok_or_else(|| AgentDockError::Parse {
            path: config_path.display().to_string(),
            message: format!("mcpServers.{name} must be a JSON object"),
        })?;
        let raw_type = string_field(object, "type").map(|t| t.to_ascii_lowercase());
        let command = string_field(object, "command");
        let url = string_field(object, "url");
        let transport = if command.is_some() {
            McpTransport::Stdio
        } else if url.is_some() {
            match raw_type.as_deref() {
                Some("sse") => McpTransport::Sse,
                Some("ws") => McpTransport::Ws,
                Some("http") | Some("streamable-http") | None => McpTransport::Http,
                Some("stdio") => {
                    return Err(AgentDockError::Parse {
                        path: config_path.display().to_string(),
                        message: format!("mcpServers.{name} has type stdio but no command"),
                    });
                }
                Some(other) => {
                    return Err(AgentDockError::Parse {
                        path: config_path.display().to_string(),
                        message: format!("mcpServers.{name} uses unsupported type '{other}'"),
                    });
                }
            }
        } else {
            return Err(AgentDockError::Parse {
                path: config_path.display().to_string(),
                message: format!("mcpServers.{name} has neither command nor url"),
            });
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
            // Cursor's mcp.json has no documented per-entry enabled flag; if
            // present it stays in `extra` and is preserved untouched.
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
                "Cursor mcp.json has no documented per-entry enabled flag; remove the server or manage it in Cursor".into(),
            ));
        }
        if server.timeout_ms.is_some() {
            return Err(AgentDockError::Unsupported(
                "Cursor mcp.json has no documented per-server timeout field".into(),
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
                        "Cursor mcp.json does not document a cwd field; use a command that sets its own working directory".into(),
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
            McpTransport::Http | McpTransport::Sse => {
                if server.command.is_some() {
                    return Err(AgentDockError::InvalidInput(
                        "remote MCP server must not have a command".into(),
                    ));
                }
                if !server.env.is_empty() {
                    return Err(AgentDockError::InvalidInput(
                        "env is only valid for stdio MCP servers; use headers for remote servers".into(),
                    ));
                }
                if server.cwd.is_some() {
                    return Err(AgentDockError::Unsupported(
                        "Cursor mcp.json does not document a cwd field".into(),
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
                object.insert("url".into(), Value::String(url.into()));
                if !server.headers.is_empty() {
                    object.insert("headers".into(), json!(server.headers));
                }
                // The official Cursor example omits `type` for remote entries.
                // Keep it out for new entries; an old value in `extra` is kept.
            }
            McpTransport::Ws | McpTransport::Unknown => {
                return Err(AgentDockError::Unsupported(
                    "Writing WebSocket/unknown MCP servers to Cursor mcp.json is not verified; only stdio, HTTP and SSE-style URLs are supported".into(),
                ));
            }
        }
        Ok(object)
    }
}

impl AgentAdapter for CursorAdapter {
    fn id(&self) -> &str {
        AGENT_ID
    }

    fn display_name(&self) -> &str {
        "Cursor"
    }

    fn cli_path(&self) -> Option<PathBuf> {
        if let Some(path) = &self.overrides.cli_path {
            resolve_executable(&path.to_string_lossy(), &self.env, Some(path))
        } else {
            resolve_executable("cursor-agent", &self.env, None)
                .or_else(|| resolve_executable("cursor", &self.env, None))
        }
    }

    fn detect(&self) -> Result<AgentDetection> {
        let cli = self.cli_path();
        let version = cli
            .as_ref()
            .and_then(|path| probe_version(path, &["--version"], &self.env, 3));
        let app = self.app_evidence();
        let installed = cli.is_some() || app.is_some();
        let config_root = self.config_root();
        let configured =
            config_root.is_dir() || self.global_mcp_file().exists() || self.skills_root().is_dir();

        let mut evidence = Vec::new();
        if let Some(path) = &cli {
            evidence.push(format!("CLI: {}", path.display()));
        } else {
            evidence.push("No 'cursor-agent' or 'cursor' CLI found on PATH".into());
        }
        if let Some(version) = &version {
            evidence.push(format!("Version: {version}"));
        }
        if let Some(app) = &app {
            evidence.push(format!("Desktop app: {}", app.display()));
        }
        evidence.push(format!("Config root: {}", config_root.display()));
        if self.global_mcp_file().exists() {
            evidence.push(format!("MCP config: {}", self.global_mcp_file().display()));
        }
        evidence.push("Config paths verified 2026-12-27: cursor.com/docs/skills + /mcp (redirects to docs.grok.com build/agents-window)".into());
        let message = if !installed && configured {
            Some("Only Cursor configuration was found; no Cursor app or CLI evidence was detected.".into())
        } else if !installed {
            Some("Cursor was not detected. Install it or set a custom CLI path.".into())
        } else {
            None
        };
        Ok(custom_detection(DetectionInput {
            agent_id: AGENT_ID,
            display_name: self.display_name().to_string(),
            installed,
            configured,
            cli_path: cli,
            cli_version: version,
            config_dir: Some(config_root),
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
        let home = self.env.home_dir();
        let mut locations = vec![
            skill_location(
                AGENT_ID,
                self.skills_root(),
                Scope::Global,
                false,
                true,
                &[],
                Some("Cursor-only user skills target"),
            ),
            skill_location(
                AGENT_ID,
                home.join(".agents").join("skills"),
                Scope::Global,
                true,
                false,
                &["codex"],
                Some(
                    "Shared discovery root also used by Codex; AgentDock does not install Cursor-only skills here",
                ),
            ),
            skill_location(
                AGENT_ID,
                home.join(".codex").join("skills"),
                Scope::Global,
                true,
                false,
                &[],
                Some("Compatibility discovery root documented by Cursor; may not be read by Codex"),
            ),
            skill_location(
                AGENT_ID,
                home.join(".claude").join("skills"),
                Scope::Global,
                true,
                false,
                &["claude-code"],
                Some("Compatibility discovery root; owned by Claude Code"),
            ),
        ];
        if let Some(workspace) = workspace {
            locations.extend([
                skill_location(
                    AGENT_ID,
                    workspace.join(".cursor").join("skills"),
                    Scope::Project,
                    false,
                    true,
                    &[],
                    Some("Cursor-only project skills target"),
                ),
                skill_location(
                    AGENT_ID,
                    workspace.join(".agents").join("skills"),
                    Scope::Project,
                    true,
                    false,
                    &["codex"],
                    Some("Shared project discovery root also used by Codex"),
                ),
                skill_location(
                    AGENT_ID,
                    workspace.join(".codex").join("skills"),
                    Scope::Project,
                    true,
                    false,
                    &[],
                    Some("Compatibility discovery root documented by Cursor"),
                ),
                skill_location(
                    AGENT_ID,
                    workspace.join(".claude").join("skills"),
                    Scope::Project,
                    true,
                    false,
                    &["claude-code"],
                    Some("Compatibility discovery root; owned by Claude Code"),
                ),
            ]);
        }
        Ok(locations)
    }

    fn discover_config_locations(&self, workspace: Option<&Path>) -> Result<Vec<ConfigLocation>> {
        let mut locations = vec![config_location(
            AGENT_ID,
            self.global_mcp_file(),
            Scope::Global,
            ConfigFormat::Jsonc,
            ConfigKind::Mcp,
            Some("Global Cursor mcp.json"),
        )];
        if let Some(workspace) = workspace {
            locations.push(config_location(
                AGENT_ID,
                Self::project_mcp_file(workspace),
                Scope::Project,
                ConfigFormat::Jsonc,
                ConfigKind::Mcp,
                Some("Project Cursor mcp.json"),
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
                "Install skill '{}' for Cursor ({})",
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
                &format!("resolve Cursor {} skills root", request.scope.as_str()),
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
                "refusing to remove a path outside the Cursor skills root: {}",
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
                "Remove skill '{}' from Cursor ({})",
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
        let mut result = Vec::new();
        self.read_servers_from_file(&self.global_mcp_file(), Scope::Global, &mut result)?;
        if let Some(workspace) = workspace {
            self.read_servers_from_file(&Self::project_mcp_file(workspace), Scope::Project, &mut result)?;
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
                        "Configure Cursor MCP server '{}' ({})",
                        request.server.name,
                        request.scope.as_str()
                    ),
                )
            }
            McpConfigAction::Remove => {
                if existing.is_none() {
                    let mut plan = empty_plan(
                        PlanKind::McpChange,
                        format!("Remove Cursor MCP server '{}'", request.server.name),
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
                        "Remove Cursor MCP server '{}' ({})",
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
        let mut paths = vec![self.global_mcp_file()];
        if let Some(workspace) = workspace {
            paths.push(Self::project_mcp_file(workspace));
        }
        for path in paths {
            if !path.exists() {
                continue;
            }
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    if text.trim().is_empty() {
                        continue;
                    }
                    match parse_jsonc(&text, &path) {
                        Ok(value) => {
                            if let Some(servers) = value.get("mcpServers") {
                                if let Some(servers) = servers.as_object() {
                                    for (name, server) in servers {
                                        let Some(object) = server.as_object() else {
                                            issues.push(crate::common::issue(
                                                &path,
                                                format!("mcpServers.{name} must be an object"),
                                                FindingSeverity::High,
                                            ));
                                            continue;
                                        };
                                        if object.get("command").is_none() && object.get("url").is_none() {
                                            issues.push(crate::common::issue(
                                                &path,
                                                format!("MCP server '{name}' has neither command nor url"),
                                                FindingSeverity::High,
                                            ));
                                        }
                                        if object.get("command").is_some()
                                            && object.get("type").and_then(Value::as_str) != Some("stdio")
                                        {
                                            issues.push(crate::common::issue(
                                                &path,
                                                format!("MCP server '{name}' is stdio and should declare type: \"stdio\""),
                                                FindingSeverity::Low,
                                            ));
                                        }
                                    }
                                } else {
                                    issues.push(crate::common::issue(
                                        &path,
                                        "mcpServers must be an object",
                                        FindingSeverity::High,
                                    ));
                                }
                            }
                        }
                        Err(error) => issues.push(crate::common::issue(
                            &path,
                            format!("invalid JSON/JSONC: {error}"),
                            FindingSeverity::Critical,
                        )),
                    }
                }
                Err(error) => issues.push(crate::common::issue(
                    &path,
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
