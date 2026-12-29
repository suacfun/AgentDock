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
    json_string_map, removal_plan_metadata, require_workspace, skill_location, string_field,
};
use crate::env::{AdapterEnvironment, AdapterOverrides};

pub const AGENT_ID: &str = "opencode";

const SERVER_FIELDS: &[&str] = &[
    "type",
    "command",
    "cwd",
    "environment",
    "disabled",
    "url",
    "headers",
];
const CONFIG_NAMES: [&str; 2] = ["opencode.json", "opencode.jsonc"];

#[derive(Debug, Clone)]
pub struct OpenCodeAdapter {
    env: AdapterEnvironment,
    overrides: AdapterOverrides,
}

impl OpenCodeAdapter {
    pub fn new(env: AdapterEnvironment, overrides: AdapterOverrides) -> Self {
        Self { env, overrides }
    }

    pub fn config_dir(&self) -> PathBuf {
        self.overrides
            .config_path
            .clone()
            .unwrap_or_else(|| self.env.home_dir().join(".config").join("opencode"))
    }

    pub fn skills_root(&self) -> PathBuf {
        self.overrides
            .skills_path
            .clone()
            .unwrap_or_else(|| self.config_dir().join("skills"))
    }

    fn first_config(directory: &Path) -> Option<PathBuf> {
        CONFIG_NAMES
            .iter()
            .map(|name| directory.join(name))
            .find(|path| path.is_file())
    }

    fn global_config_file(&self) -> PathBuf {
        Self::first_config(&self.config_dir()).unwrap_or_else(|| self.config_dir().join(CONFIG_NAMES[0]))
    }

    fn project_config_file(workspace: &Path) -> PathBuf {
        let nested = workspace.join(".opencode");
        if let Some(path) = Self::first_config(&nested) {
            return path;
        }
        if let Some(path) = Self::first_config(workspace) {
            return path;
        }
        nested.join(CONFIG_NAMES[0])
    }

    fn project_skills_root(workspace: &Path) -> PathBuf {
        workspace.join(".opencode").join("skills")
    }

    fn install_root(&self, scope: Scope, workspace: Option<&Path>) -> Result<PathBuf> {
        match scope {
            Scope::Global => Ok(self.skills_root()),
            Scope::Project => Ok(Self::project_skills_root(&require_workspace(workspace)?)),
            Scope::Local => Err(AgentDockError::Unsupported(
                "OpenCode does not have a local skill scope".into(),
            )),
        }
    }

    fn config_file_for_scope(&self, scope: Scope, workspace: Option<&Path>) -> Result<PathBuf> {
        match scope {
            Scope::Global => Ok(self.global_config_file()),
            Scope::Project => Ok(Self::project_config_file(&require_workspace(workspace)?)),
            Scope::Local => Err(AgentDockError::Unsupported(
                "OpenCode MCP configuration has user and project scopes only".into(),
            )),
        }
    }

    fn parse_server(&self, name: &str, value: &Value, config_path: &Path) -> Result<McpServerDefinition> {
        let object = value.as_object().ok_or_else(|| AgentDockError::Parse {
            path: config_path.display().to_string(),
            message: format!("mcp.servers.{name} must be a JSON object"),
        })?;
        let kind = string_field(object, "type").ok_or_else(|| AgentDockError::Parse {
            path: config_path.display().to_string(),
            message: format!("mcp.servers.{name}.type is required (local or remote)"),
        })?;
        let disabled = object.get("disabled").and_then(Value::as_bool);
        let enabled = disabled.map(|disabled| !disabled);
        let mut server = McpServerDefinition {
            name: name.to_string(),
            enabled,
            extra: extra_fields(object, SERVER_FIELDS),
            ..McpServerDefinition::default()
        };
        match kind.as_str() {
            "local" => {
                let parts =
                    object
                        .get("command")
                        .and_then(Value::as_array)
                        .ok_or_else(|| AgentDockError::Parse {
                            path: config_path.display().to_string(),
                            message: format!("mcp.servers.{name}.command must be a string array"),
                        })?;
                if parts.is_empty() || parts.iter().any(|part| part.as_str().is_none()) {
                    return Err(AgentDockError::Parse {
                        path: config_path.display().to_string(),
                        message: format!("mcp.servers.{name}.command must contain a non-empty string array"),
                    });
                }
                let command = parts[0].as_str().unwrap_or_default().trim();
                if command.is_empty() {
                    return Err(AgentDockError::Parse {
                        path: config_path.display().to_string(),
                        message: format!("mcp.servers.{name}.command[0] must not be empty"),
                    });
                }
                server.transport = Some(McpTransport::Stdio);
                server.command = Some(command.to_string());
                server.args = parts[1..]
                    .iter()
                    .filter_map(Value::as_str)
                    .map(ToOwned::to_owned)
                    .collect();
                server.cwd = string_field(object, "cwd");
                server.env = json_string_map(object.get("environment"));
            }
            "remote" => {
                server.transport = Some(McpTransport::Http);
                server.url = string_field(object, "url");
                server.headers = json_string_map(object.get("headers"));
            }
            other => {
                return Err(AgentDockError::Parse {
                    path: config_path.display().to_string(),
                    message: format!("mcp.servers.{name} uses unsupported type '{other}'"),
                });
            }
        }
        Ok(server)
    }

    fn build_entry(&self, server: &McpServerDefinition) -> Result<Map<String, Value>> {
        let transport = server.effective_transport().ok_or_else(|| {
            AgentDockError::InvalidInput(format!(
                "MCP server '{}' needs either a command (local) or a URL (remote)",
                server.name
            ))
        })?;
        if server.timeout_ms.is_some() {
            return Err(AgentDockError::Unsupported(
                "OpenCode MCP timeouts are nested objects and are not mapped from AgentDock's integer timeout field"
                    .into(),
            ));
        }
        let mut object: Map<String, Value> = server.extra.clone().into_iter().collect();
        match transport {
            McpTransport::Stdio => {
                if server.url.as_deref().is_some_and(|url| !url.is_empty()) {
                    return Err(AgentDockError::InvalidInput(
                        "local MCP server must not have a URL".into(),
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
                        AgentDockError::InvalidInput("local MCP server requires command".into())
                    })?;
                let mut parts = vec![Value::String(command.into())];
                parts.extend(server.args.iter().cloned().map(Value::String));
                object.insert("type".into(), Value::String("local".into()));
                object.insert("command".into(), Value::Array(parts));
                if let Some(cwd) = server.cwd.as_deref().map(str::trim).filter(|cwd| !cwd.is_empty()) {
                    object.insert("cwd".into(), Value::String(cwd.into()));
                }
                if !server.env.is_empty() {
                    object.insert("environment".into(), json!(server.env));
                }
            }
            McpTransport::Http => {
                if server.command.is_some()
                    || !server.args.is_empty()
                    || !server.env.is_empty()
                    || server.cwd.is_some()
                {
                    return Err(AgentDockError::InvalidInput(
                        "command, args, env, and cwd are only valid for local MCP servers".into(),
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
                object.insert("type".into(), Value::String("remote".into()));
                object.insert("url".into(), Value::String(url.into()));
                if !server.headers.is_empty() {
                    object.insert("headers".into(), json!(server.headers));
                }
            }
            McpTransport::Sse | McpTransport::Ws => {
                return Err(AgentDockError::Unsupported(
                    "OpenCode V2 MCP servers support local stdio and remote Streamable HTTP only".into(),
                ));
            }
            McpTransport::Unknown => {
                return Err(AgentDockError::Unsupported(
                    "unknown MCP transport cannot be written".into(),
                ));
            }
        }
        if server.enabled == Some(false) {
            object.insert("disabled".into(), Value::Bool(true));
        } else {
            object.remove("disabled");
        }
        Ok(object)
    }
}

impl AgentAdapter for OpenCodeAdapter {
    fn id(&self) -> &str {
        AGENT_ID
    }

    fn display_name(&self) -> &str {
        "OpenCode"
    }

    fn cli_path(&self) -> Option<PathBuf> {
        resolve_executable("opencode", &self.env, self.overrides.cli_path.as_deref())
    }

    fn detect(&self) -> Result<AgentDetection> {
        let cli = self.cli_path();
        let version = cli
            .as_ref()
            .and_then(|path| probe_version(path, &["--version"], &self.env, 4));
        let config_dir = self.config_dir();
        let config_file = self.global_config_file();
        let configured = config_dir.is_dir() || config_file.is_file() || self.skills_root().is_dir();
        let mut evidence = Vec::new();
        if let Some(path) = &cli {
            evidence.push(format!("CLI: {}", path.display()));
        } else {
            evidence.push("CLI 'opencode' was not found on PATH".into());
        }
        if let Some(version) = &version {
            evidence.push(format!("Version: {version}"));
        }
        evidence.push(format!("Config dir: {}", config_dir.display()));
        evidence.push(format!("Config: {}", config_file.display()));
        evidence.push(format!("Skills: {}", self.skills_root().display()));
        evidence.push(
            "Source verified 2026-12-29: opencode.ai/docs/skills + /docs/mcp-servers + /docs/cli".into(),
        );
        let message = if cli.is_none() && configured {
            Some("Only OpenCode configuration was found; the CLI is not on PATH.".into())
        } else if cli.is_none() {
            Some("OpenCode was not detected. Install the CLI or set a custom CLI path.".into())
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
            mcp_sse: false,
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
                Some("OpenCode user skills directory"),
            ),
            skill_location(
                AGENT_ID,
                home.join(".claude").join("skills"),
                Scope::Global,
                true,
                false,
                &["claude-code"],
                Some("OpenCode compatibility directory; AgentDock does not manage this root for OpenCode"),
            ),
            skill_location(
                AGENT_ID,
                home.join(".agents").join("skills"),
                Scope::Global,
                true,
                false,
                &["codex", "cursor", "gemini-cli"],
                Some("OpenCode compatibility directory; AgentDock does not manage this root for OpenCode"),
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
                Some("OpenCode project skills directory"),
            ));
            locations.push(skill_location(
                AGENT_ID,
                workspace.join(".claude").join("skills"),
                Scope::Project,
                true,
                false,
                &["claude-code"],
                Some("OpenCode project compatibility directory; read-only"),
            ));
            locations.push(skill_location(
                AGENT_ID,
                workspace.join(".agents").join("skills"),
                Scope::Project,
                true,
                false,
                &["codex", "cursor", "gemini-cli"],
                Some("OpenCode project compatibility directory; read-only"),
            ));
        }
        Ok(locations)
    }

    fn discover_config_locations(&self, workspace: Option<&Path>) -> Result<Vec<ConfigLocation>> {
        let mut locations = vec![config_location(
            AGENT_ID,
            self.global_config_file(),
            Scope::Global,
            if self.global_config_file().extension().and_then(|ext| ext.to_str()) == Some("jsonc") {
                ConfigFormat::Jsonc
            } else {
                ConfigFormat::Json
            },
            ConfigKind::Mcp,
            Some("OpenCode user config; V2 mcp.servers entries"),
        )];
        if let Some(workspace) = workspace {
            let path = Self::project_config_file(workspace);
            locations.push(config_location(
                AGENT_ID,
                path.clone(),
                Scope::Project,
                if path.extension().and_then(|ext| ext.to_str()) == Some("jsonc") {
                    ConfigFormat::Jsonc
                } else {
                    ConfigFormat::Json
                },
                ConfigKind::Mcp,
                Some("OpenCode project config; V2 mcp.servers entries"),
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
                "Install skill '{}' for OpenCode ({})",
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
            .map_err(|e| AgentDockError::io_path("resolve OpenCode skills root", &root, e))?;
        let directory_canonical = request
            .directory
            .canonicalize()
            .map_err(|e| AgentDockError::io_path("resolve skill directory", &request.directory, e))?;
        if directory_canonical == root_canonical || !directory_canonical.starts_with(&root_canonical) {
            return Err(AgentDockError::Security(format!(
                "refusing to remove a path outside the OpenCode skills root: {}",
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
                "Remove skill '{}' from OpenCode ({})",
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
        let mut sources: Vec<(PathBuf, Scope)> = vec![(self.global_config_file(), Scope::Global)];
        if let Some(workspace) = workspace {
            sources.push((Self::project_config_file(workspace), Scope::Project));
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
            let Some(servers) = value.get("mcp").and_then(|mcp| mcp.get("servers")) else {
                continue;
            };
            let servers = servers.as_object().ok_or_else(|| AgentDockError::Parse {
                path: path.display().to_string(),
                message: "mcp.servers must be a JSON object".into(),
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
                    &["mcp", "servers", &request.server.name],
                    Value::Object(entry),
                )?;
                (
                    updated,
                    format!(
                        "Configure OpenCode MCP server '{}' ({})",
                        request.server.name,
                        request.scope.as_str()
                    ),
                )
            }
            McpConfigAction::Remove => {
                if existing.is_none() {
                    let mut plan = empty_plan(
                        PlanKind::McpChange,
                        format!("Remove OpenCode MCP server '{}'", request.server.name),
                        AGENT_ID,
                    );
                    plan.warnings.push(format!(
                        "{} does not exist; there is nothing to remove",
                        path.display()
                    ));
                    return Ok(plan);
                }
                let updated = jsonc_remove(existing_text, &["mcp", "servers", &request.server.name])?;
                (
                    updated,
                    format!(
                        "Remove OpenCode MCP server '{}' ({})",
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
            let Some(mcp) = value.get("mcp") else {
                continue;
            };
            let Some(servers) = mcp.get("servers") else {
                continue;
            };
            let Some(servers) = servers.as_object() else {
                issues.push(crate::common::issue(
                    &location.path,
                    "mcp.servers must be an object",
                    FindingSeverity::High,
                ));
                continue;
            };
            for (name, server) in servers {
                let Some(object) = server.as_object() else {
                    issues.push(crate::common::issue(
                        &location.path,
                        format!("mcp.servers.{name} must be an object"),
                        FindingSeverity::High,
                    ));
                    continue;
                };
                match string_field(object, "type").as_deref() {
                    Some("local") => {
                        let command = object.get("command").and_then(Value::as_array);
                        if command.is_none_or(|parts| {
                            parts.is_empty()
                                || parts.iter().any(|part| part.as_str().is_none_or(str::is_empty))
                        }) {
                            issues.push(crate::common::issue(
                                &location.path,
                                format!("MCP server '{name}' local command must be a non-empty string array"),
                                FindingSeverity::High,
                            ));
                        }
                    }
                    Some("remote") => {
                        let url = string_field(object, "url").unwrap_or_default();
                        if !url.starts_with("http://") && !url.starts_with("https://") {
                            issues.push(crate::common::issue(
                                &location.path,
                                format!("MCP server '{name}' remote url must start with http:// or https://"),
                                FindingSeverity::High,
                            ));
                        }
                    }
                    Some(other) => issues.push(crate::common::issue(
                        &location.path,
                        format!("MCP server '{name}' uses unsupported type '{other}'"),
                        FindingSeverity::High,
                    )),
                    None => issues.push(crate::common::issue(
                        &location.path,
                        format!("MCP server '{name}' is missing type (local or remote)"),
                        FindingSeverity::High,
                    )),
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

    fn adapter(home: &Path) -> OpenCodeAdapter {
        OpenCodeAdapter::new(AdapterEnvironment::with_home(home), AdapterOverrides::default())
    }

    #[test]
    fn uses_opencode_paths_and_discovers_compatibility_roots() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path();
        std::fs::create_dir_all(home.join(".config").join("opencode")).expect("config dir");
        std::fs::write(
            home.join(".config").join("opencode").join("opencode.json"),
            r#"{"mcp":{"servers":{}}}"#,
        )
        .expect("config");
        let adapter = adapter(home);
        let detection = adapter.detect().expect("detect");
        assert_eq!(detection.status, DetectionStatus::ConfigOnly);
        assert_eq!(
            adapter.skills_root(),
            home.join(".config").join("opencode").join("skills")
        );
        let workspace = tmp.path().join("workspace");
        let locations = adapter
            .discover_skill_locations(Some(&workspace))
            .expect("locations");
        assert!(
            locations
                .iter()
                .any(|location| location.path == workspace.join(".opencode").join("skills"))
        );
        assert!(
            locations.iter().any(
                |location| location.path == workspace.join(".claude").join("skills") && location.read_only
            )
        );
        assert!(
            locations
                .iter()
                .any(|location| location.path == home.join(".agents").join("skills") && location.read_only)
        );
    }

    #[test]
    fn reads_v2_mcp_servers_and_plans_nested_updates() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let home = tmp.path();
        std::fs::create_dir_all(home.join(".config").join("opencode")).expect("config dir");
        std::fs::write(
            home.join(".config").join("opencode").join("opencode.json"),
            r#"{"mcp":{"servers":{"local":{"type":"local","command":["npx","-y","x"],"environment":{"A":"B"}},"remote":{"type":"remote","url":"https://example.test/mcp","disabled":true}}}}"#,
        )
        .expect("config");
        let adapter = adapter(home);
        let servers = adapter.read_mcp_config(None).expect("read");
        assert_eq!(servers.len(), 2);
        let local = servers
            .iter()
            .find(|server| server.server.name == "local")
            .expect("local");
        assert_eq!(local.server.command.as_deref(), Some("npx"));
        assert_eq!(local.server.args, vec!["-y", "x"]);
        assert_eq!(local.server.env.get("A").map(String::as_str), Some("B"));
        let remote = servers
            .iter()
            .find(|server| server.server.name == "remote")
            .expect("remote");
        assert_eq!(remote.server.enabled, Some(false));
        let plan = adapter
            .plan_mcp_config_change(McpConfigChange {
                action: McpConfigAction::Upsert,
                server: McpServerDefinition {
                    name: "new-server".into(),
                    transport: Some(McpTransport::Http),
                    url: Some("https://example.test/new".into()),
                    ..McpServerDefinition::default()
                },
                scope: Scope::Global,
                workspace: None,
            })
            .expect("plan");
        let bytes = plan.changes[0].new_bytes.as_ref().expect("new bytes");
        let value: Value = serde_json::from_slice(bytes).expect("parse");
        assert_eq!(
            value["mcp"]["servers"]["new-server"]["type"],
            Value::String("remote".into())
        );
        assert_eq!(
            value["mcp"]["servers"]["new-server"]["url"],
            Value::String("https://example.test/new".into())
        );
    }
}
