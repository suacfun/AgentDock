use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agentdock_adapters::AgentRegistry;
use agentdock_backup::BackupStore;
use agentdock_config::{parse_jsonc, parse_toml};
use agentdock_core::models::{
    McpBindingView, McpConfigAction, McpConfigChange, McpServerConfig, McpServerDefinition, McpServerView,
    McpTestResult, McpTransport, Scope, SkillInstallationView,
};
use agentdock_core::plan::{ExecutionResult, OperationPlan, PlanKind, sha256_hex};
use agentdock_core::plan_store::PlanStore;
use agentdock_core::{AgentDockError, Result};
use agentdock_storage::Database;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::test_client::{server_test_id, test_connection};
use crate::types::{
    McpImportPlanRequest, McpImportPreview, McpImportServerPreview, McpRemovePlanRequest, McpTestRequest,
};

#[derive(Clone)]
pub struct McpService {
    db: Database,
    backups: BackupStore,
    plans: PlanStore,
    imports: Arc<Mutex<HashMap<String, Vec<McpServerDefinition>>>>,
    timeout_secs: u64,
}

impl McpService {
    pub fn new(db: Database, backups: BackupStore, plans: PlanStore, timeout_secs: u64) -> Self {
        Self {
            db,
            backups,
            plans,
            imports: Arc::new(Mutex::new(HashMap::new())),
            timeout_secs: timeout_secs.max(1),
        }
    }

    pub fn plans(&self) -> &PlanStore {
        &self.plans
    }

    // ---- reading existing configuration --------------------------------

    pub fn list_servers(
        &self,
        registry: &AgentRegistry,
        workspace: Option<&Path>,
    ) -> Result<Vec<McpServerView>> {
        let mut grouped: BTreeMap<String, McpServerView> = BTreeMap::new();
        let mut seen_targets: HashMap<String, HashSet<String>> = HashMap::new();

        for adapter in registry.adapters() {
            for config in adapter.read_mcp_config(workspace)? {
                if !config.exists || !config.readable {
                    continue;
                }
                let view_piece = server_view_piece(&config)?.ok_or_else(|| {
                    AgentDockError::InvalidInput(format!(
                        "MCP server '{}' in {} has no usable transport",
                        config.server.name,
                        config.config_path.display()
                    ))
                })?;
                let transport = view_piece.transport;
                let endpoint = config
                    .server
                    .command
                    .clone()
                    .or_else(|| config.server.url.clone())
                    .unwrap_or_default();
                let group_key = format!("{}|{}|{}", config.server.name, transport.label(), endpoint);
                let view = grouped.entry(group_key.clone()).or_insert_with(|| McpServerView {
                    id: format!("mcp-{}", &sha256_hex(group_key.as_bytes())[..16]),
                    name: view_piece.name.clone(),
                    description: view_piece.description.clone(),
                    transport,
                    command: view_piece.command.clone(),
                    args_preview: view_piece.args_preview.clone(),
                    cwd: view_piece.cwd.clone(),
                    url: view_piece.url.clone(),
                    env_keys: Vec::new(),
                    header_keys: Vec::new(),
                    enabled: view_piece.enabled,
                    target_agents: Vec::new(),
                    bindings: Vec::new(),
                    config_status: "configured".into(),
                    last_test: None,
                });
                for key in &view_piece.env_keys {
                    if !view.env_keys.contains(key) {
                        view.env_keys.push(key.clone());
                    }
                }
                for key in &view_piece.header_keys {
                    if !view.header_keys.contains(key) {
                        view.header_keys.push(key.clone());
                    }
                }
                view.env_keys.sort();
                view.header_keys.sort();
                let target_set = seen_targets.entry(group_key).or_default();
                if target_set.insert(config.agent_id.clone()) {
                    view.target_agents.push(config.agent_id.clone());
                }
                if !view.bindings.iter().any(|binding| {
                    binding.agent_id == config.agent_id && binding.config_path == config.config_path
                }) {
                    view.bindings.push(McpBindingView {
                        agent_id: config.agent_id.clone(),
                        scope: config.scope,
                        config_path: config.config_path.clone(),
                        exists: config.exists,
                        readable: config.readable,
                        enabled: config.server.enabled.unwrap_or(true),
                    });
                }
            }
        }

        let mut views: Vec<McpServerView> = grouped.into_values().collect();
        for view in &mut views {
            view.target_agents.sort();
            view.bindings.sort_by(|a, b| {
                a.agent_id
                    .cmp(&b.agent_id)
                    .then_with(|| a.config_path.cmp(&b.config_path))
            });
            view.last_test = self.db.latest_mcp_test_for(&view.name)?;
        }
        views.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        Ok(views)
    }

    // ---- import parsing -------------------------------------------------

    pub fn preview_import(&self, raw: &str) -> Result<McpImportPreview> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(AgentDockError::InvalidInput(
                "pasted configuration is empty".into(),
            ));
        }
        let (definitions, warnings) = if trimmed.starts_with('{') {
            parse_json_import(trimmed)?
        } else {
            parse_toml_import(trimmed)?
        };
        if definitions.is_empty() {
            return Err(AgentDockError::InvalidInput(
                "no MCP servers were found (expected an 'mcpServers' JSON object or [mcp_servers.*] TOML tables)".into(),
            ));
        }
        let mut names = HashSet::new();
        for definition in &definitions {
            if !names.insert(definition.name.clone()) {
                return Err(AgentDockError::InvalidInput(format!(
                    "duplicate MCP server name '{}' in the pasted configuration",
                    definition.name
                )));
            }
        }
        let servers = definitions
            .iter()
            .map(preview_from_definition)
            .collect::<Vec<_>>();
        let import_id = Uuid::new_v4().to_string();
        let mut guard = self
            .imports
            .lock()
            .map_err(|_| AgentDockError::Internal("MCP import store lock was poisoned".into()))?;
        guard.insert(import_id.clone(), definitions);
        Ok(McpImportPreview {
            import_id,
            servers,
            warnings,
        })
    }

    fn get_import(&self, import_id: &str) -> Result<Vec<McpServerDefinition>> {
        let guard = self
            .imports
            .lock()
            .map_err(|_| AgentDockError::Internal("MCP import store lock was poisoned".into()))?;
        guard.get(import_id).cloned().ok_or_else(|| {
            AgentDockError::NotFound("pasted MCP configuration was not found; paste it again".into())
        })
    }

    // ---- planning and execution ----------------------------------------

    pub fn plan_import(
        &self,
        registry: &AgentRegistry,
        request: McpImportPlanRequest,
    ) -> Result<Vec<OperationPlan>> {
        let definitions = self.get_import(&request.import_id)?;
        let selected = unique(&request.server_names);
        if selected.is_empty() {
            return Err(AgentDockError::InvalidInput(
                "select at least one MCP server to configure".into(),
            ));
        }
        let agents = unique(&request.agent_ids);
        if agents.is_empty() {
            return Err(AgentDockError::InvalidInput(
                "select at least one target agent".into(),
            ));
        }
        let mut plans = Vec::new();
        for name in selected {
            let definition = definitions
                .iter()
                .find(|definition| definition.name == name)
                .ok_or_else(|| {
                    AgentDockError::NotFound(format!("MCP server '{name}' not found in the import"))
                })?;
            plans.push(self.plan_change(
                registry,
                McpConfigAction::Upsert,
                definition.clone(),
                &agents,
                request.scope,
                request.workspace.as_deref(),
            )?);
        }
        Ok(plans)
    }

    pub fn plan_remove(
        &self,
        registry: &AgentRegistry,
        request: McpRemovePlanRequest,
    ) -> Result<OperationPlan> {
        if request.server_name.trim().is_empty() {
            return Err(AgentDockError::InvalidInput("MCP server name is empty".into()));
        }
        let agents = unique(&request.agent_ids);
        if agents.is_empty() {
            return Err(AgentDockError::InvalidInput(
                "select at least one target agent".into(),
            ));
        }
        let definition = McpServerDefinition {
            name: request.server_name.clone(),
            ..Default::default()
        };
        self.plan_change(
            registry,
            McpConfigAction::Remove,
            definition,
            &agents,
            request.scope,
            request.workspace.as_deref(),
        )
    }

    fn plan_change(
        &self,
        registry: &AgentRegistry,
        action: McpConfigAction,
        server: McpServerDefinition,
        agents: &[String],
        scope: Scope,
        workspace: Option<&Path>,
    ) -> Result<OperationPlan> {
        let mut changes = Vec::new();
        let mut warnings = Vec::new();
        let mut planned_agents = Vec::new();
        for agent_id in agents {
            let adapter = registry.get(agent_id)?;
            let adapter_plan = adapter.plan_mcp_config_change(McpConfigChange {
                action,
                server: server.clone(),
                scope,
                workspace: workspace.map(Path::to_path_buf),
            })?;
            changes.extend(adapter_plan.changes);
            warnings.extend(adapter_plan.warnings);
            if !planned_agents.contains(agent_id) {
                planned_agents.push(agent_id.clone());
            }
        }
        let verb = match action {
            McpConfigAction::Upsert => "Configure",
            McpConfigAction::Remove => "Remove",
        };
        let mut plan = OperationPlan::new(
            PlanKind::McpChange,
            format!(
                "{verb} MCP server '{}' for {} agent{} ({})",
                server.name,
                planned_agents.len(),
                if planned_agents.len() == 1 { "" } else { "s" },
                scope.as_str()
            ),
            planned_agents,
            changes,
        );
        plan.warnings = warnings;
        plan.metadata = json!({
            "serverName": server.name,
            "action": action,
            "scope": scope,
            "workspace": workspace,
        });
        self.plans.insert(plan.clone());
        Ok(plan)
    }

    pub fn execute_plan(&self, plan: OperationPlan) -> Result<ExecutionResult> {
        if plan.kind != PlanKind::McpChange {
            return Err(AgentDockError::InvalidInput(
                "execute_mcp_plan received a non-MCP plan".into(),
            ));
        }
        let operation = self.db.begin_operation("mcp_change", &plan.summary)?;
        let engine = self.backups.transaction_engine();
        match engine.execute(&plan, Some(&operation.id)) {
            Ok(result) => {
                self.db.finish_operation(
                    &operation.id,
                    "completed",
                    None,
                    None,
                    result.backup_ids.first().map(String::as_str),
                    Some(plan.changes.len() as u64),
                    Some(plan.changes.len() as u64),
                )?;
                Ok(result)
            }
            Err(error) => {
                let status = match error {
                    AgentDockError::TransactionRolledBack(_) => "rolled_back",
                    AgentDockError::RollbackFailed { .. } => "rollback_failed",
                    _ => "failed",
                };
                let _ = self.db.finish_operation(
                    &operation.id,
                    status,
                    Some(error.code()),
                    Some(&error.to_string()),
                    None,
                    Some(0),
                    Some(plan.changes.len() as u64),
                );
                Err(error)
            }
        }
    }

    // ---- connection test ------------------------------------------------

    pub async fn test_server(
        &self,
        registry: &AgentRegistry,
        request: McpTestRequest,
    ) -> Result<McpTestResult> {
        let adapter = registry.get(&request.agent_id)?;
        let configs = adapter.read_mcp_config(request.workspace.as_deref())?;
        let config = configs
            .into_iter()
            .find(|config| {
                config.server.name == request.server_name
                    && config.scope == request.scope
                    && (request.workspace.is_some() || config.scope == Scope::Global)
            })
            .ok_or_else(|| {
                AgentDockError::NotFound(format!(
                    "MCP server '{}' was not found in {} configuration ({})",
                    request.server_name,
                    adapter.display_name(),
                    request.scope.as_str()
                ))
            })?;
        let server_id = server_test_id(&request.agent_id, request.scope.as_str(), &request.server_name);
        let result = test_connection(
            &config.server,
            &server_id,
            &request.agent_id,
            registry.environment(),
            request.workspace.as_deref(),
            Duration::from_secs(self.timeout_secs),
        )
        .await;
        self.db.save_mcp_test(&result)?;
        Ok(result)
    }

    pub fn latest_test(&self, server_name: &str) -> Result<Option<McpTestResult>> {
        self.db.latest_mcp_test_for(server_name)
    }
}

fn unique(values: &[String]) -> Vec<String> {
    let mut result = Vec::new();
    for value in values {
        if !result.contains(value) {
            result.push(value.clone());
        }
    }
    result
}

struct ServerViewPiece {
    name: String,
    description: Option<String>,
    transport: McpTransport,
    command: Option<String>,
    args_preview: Vec<String>,
    cwd: Option<String>,
    url: Option<String>,
    env_keys: Vec<String>,
    header_keys: Vec<String>,
    enabled: bool,
}

fn server_view_piece(config: &McpServerConfig) -> Result<Option<ServerViewPiece>> {
    let Some(transport) = config.server.effective_transport() else {
        return Ok(None);
    };
    Ok(Some(ServerViewPiece {
        name: config.server.name.clone(),
        description: config.server.description.clone(),
        transport,
        command: config.server.command.clone(),
        args_preview: config.server.sanitized_args(),
        cwd: config.server.cwd.clone(),
        url: config.server.url.clone(),
        env_keys: config.server.env.keys().cloned().collect(),
        header_keys: config.server.headers.keys().cloned().collect(),
        enabled: config.server.enabled.unwrap_or(true),
    }))
}

fn preview_from_definition(definition: &McpServerDefinition) -> McpImportServerPreview {
    McpImportServerPreview {
        name: definition.name.clone(),
        transport: definition.effective_transport().unwrap_or(McpTransport::Unknown),
        command: definition.command.clone(),
        args_preview: definition.sanitized_args(),
        cwd: definition.cwd.clone(),
        url: definition.url.clone(),
        env_keys: definition.env.keys().cloned().collect(),
        header_keys: definition.headers.keys().cloned().collect(),
        extra_keys: definition.extra.keys().cloned().collect(),
        enabled: definition.enabled.unwrap_or(true),
    }
}

fn parse_json_import(raw: &str) -> Result<(Vec<McpServerDefinition>, Vec<String>)> {
    let path = Path::new("<pasted JSON>");
    let value = parse_jsonc(raw, path)?;
    let servers = value
        .get("mcpServers")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            AgentDockError::InvalidInput("JSON configuration must contain an 'mcpServers' object".into())
        })?;
    let mut definitions = Vec::new();
    let mut warnings = Vec::new();
    for (name, entry) in servers {
        definitions.push(parse_generic_definition(name, entry, "json", &mut warnings)?);
    }
    Ok((definitions, warnings))
}

fn parse_toml_import(raw: &str) -> Result<(Vec<McpServerDefinition>, Vec<String>)> {
    let path = Path::new("<pasted TOML>");
    let value = parse_toml(raw, path)?;
    let servers = value
        .get("mcp_servers")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            AgentDockError::InvalidInput("TOML configuration must contain [mcp_servers.<name>] tables".into())
        })?;
    let mut definitions = Vec::new();
    let mut warnings = Vec::new();
    for (name, entry) in servers {
        definitions.push(parse_generic_definition(name, entry, "toml", &mut warnings)?);
    }
    Ok((definitions, warnings))
}

fn string_map(value: Option<&Value>, field: &str, name: &str) -> Result<BTreeMap<String, String>> {
    let Some(value) = value else {
        return Ok(BTreeMap::new());
    };
    let Some(object) = value.as_object() else {
        return Err(AgentDockError::InvalidInput(format!(
            "MCP server '{name}' field '{field}' must be an object"
        )));
    };
    let mut result = BTreeMap::new();
    for (key, value) in object {
        let string = match value {
            Value::String(value) => value.clone(),
            Value::Number(value) => value.to_string(),
            Value::Bool(value) => value.to_string(),
            _ => {
                return Err(AgentDockError::InvalidInput(format!(
                    "MCP server '{name}' field '{field}.{key}' must be a scalar string value"
                )));
            }
        };
        result.insert(key.clone(), string);
    }
    Ok(result)
}

fn string_array(value: Option<&Value>, field: &str, name: &str) -> Result<Vec<String>> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let Some(items) = value.as_array() else {
        return Err(AgentDockError::InvalidInput(format!(
            "MCP server '{name}' field '{field}' must be an array"
        )));
    };
    let mut result = Vec::new();
    for item in items {
        match item {
            Value::String(value) => result.push(value.clone()),
            Value::Number(value) => result.push(value.to_string()),
            _ => {
                return Err(AgentDockError::InvalidInput(format!(
                    "MCP server '{name}' field '{field}' must contain only strings"
                )));
            }
        }
    }
    Ok(result)
}

fn parse_generic_definition(
    name: &str,
    value: &Value,
    format: &str,
    warnings: &mut Vec<String>,
) -> Result<McpServerDefinition> {
    let object = value.as_object().ok_or_else(|| {
        AgentDockError::InvalidInput(format!("MCP server '{name}' must be an object/table"))
    })?;
    let command = object
        .get("command")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let url = object
        .get("url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let raw_type = object
        .get("type")
        .and_then(Value::as_str)
        .map(|value| value.to_ascii_lowercase());
    let transport = if command.is_some() {
        McpTransport::Stdio
    } else if url.is_some() {
        match raw_type.as_deref() {
            Some("sse") => McpTransport::Sse,
            Some("ws") | Some("websocket") => McpTransport::Ws,
            Some("http") | Some("streamable-http") | Some("streamable_http") | None => McpTransport::Http,
            Some(other) => {
                return Err(AgentDockError::InvalidInput(format!(
                    "MCP server '{name}' uses unsupported type '{other}'"
                )));
            }
        }
    } else {
        return Err(AgentDockError::InvalidInput(format!(
            "MCP server '{name}' needs a command or a url"
        )));
    };

    let args = string_array(object.get("args"), "args", name)?;
    let env = string_map(object.get("env"), "env", name)?;
    let headers_field = if object.contains_key("headers") {
        "headers"
    } else {
        "http_headers"
    };
    let headers = string_map(object.get(headers_field), headers_field, name)?;
    let cwd = object.get("cwd").and_then(Value::as_str).map(str::to_string);
    let enabled = object.get("enabled").and_then(Value::as_bool);
    let timeout_ms = object
        .get("startup_timeout_ms")
        .and_then(Value::as_u64)
        .or_else(|| {
            object
                .get("startup_timeout_sec")
                .and_then(Value::as_f64)
                .filter(|value| *value >= 0.0)
                .map(|value| (value * 1000.0) as u64)
        });
    let description = object
        .get("description")
        .and_then(Value::as_str)
        .map(str::to_string);

    let known: &[&str] = &[
        "type",
        "command",
        "args",
        "env",
        "cwd",
        "url",
        "enabled",
        "startup_timeout_ms",
        "startup_timeout_sec",
        headers_field,
    ];
    let mut extra: BTreeMap<String, Value> = object
        .iter()
        .filter(|(key, _)| !known.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    // Preserve the unused header field if both spellings are present.
    if headers_field == "headers" {
        if let Some(value) = object.get("http_headers") {
            extra.insert("http_headers".into(), value.clone());
            warnings.push(format!(
                "MCP server '{name}' contains both headers and http_headers; http_headers was preserved for review"
            ));
        }
    } else if let Some(value) = object.get("headers") {
        extra.insert("headers".into(), value.clone());
    }
    if format == "toml" && raw_type.is_none() && command.is_some() {
        // This is the normal Codex shape; no warning needed.
    }

    Ok(McpServerDefinition {
        name: name.to_string(),
        description,
        transport: Some(transport),
        command,
        args,
        cwd,
        url,
        env,
        headers,
        enabled,
        timeout_ms,
        extra,
    })
}

/// Used by tests to verify unknown fields are not silently dropped.
pub fn extra_keys(definition: &McpServerDefinition) -> Vec<String> {
    definition.extra.keys().cloned().collect()
}

#[allow(dead_code)]
fn unused_marker(_: Option<SkillInstallationView>, _: Option<Map<String, Value>>) {}
