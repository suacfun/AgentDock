use std::collections::BTreeMap;

use agentdock_core::models::{
    AgentDetection, ConfigFormat, ConfigIssue, ConfigKind, ConfigLocation, DetectionStatus, FindingSeverity,
    McpTransport, Scope, SkillInstallPlanMeta, SkillInstallPlanTarget, SkillLocation,
};
use agentdock_core::{AgentDockError, Result};
use chrono::Utc;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::env::AdapterOverrides;

pub fn detection_status(installed: bool, configured: bool) -> DetectionStatus {
    match (installed, configured) {
        (true, true) => DetectionStatus::Configured,
        (true, false) => DetectionStatus::Installed,
        (false, true) => DetectionStatus::ConfigOnly,
        (false, false) => DetectionStatus::NotInstalled,
    }
}

pub fn config_location(
    agent_id: &str,
    path: std::path::PathBuf,
    scope: Scope,
    format: ConfigFormat,
    kind: ConfigKind,
    note: Option<&str>,
) -> ConfigLocation {
    let exists = path.exists();
    let readable = std::fs::File::open(&path).is_ok();
    ConfigLocation {
        agent_id: agent_id.into(),
        path,
        scope,
        format,
        kind,
        exists,
        readable,
        note: note.map(str::to_string),
    }
}

pub fn skill_location(
    agent_id: &str,
    path: std::path::PathBuf,
    scope: Scope,
    read_only: bool,
    install_target: bool,
    shared_with: &[&str],
    note: Option<&str>,
) -> SkillLocation {
    SkillLocation {
        agent_id: agent_id.into(),
        exists: path.is_dir(),
        path,
        scope,
        read_only,
        shared_with: shared_with.iter().map(|s| (*s).to_string()).collect(),
        install_target,
        note: note.map(str::to_string),
    }
}

pub fn env_config_dir(
    env: &crate::env::AdapterEnvironment,
    overrides: &AdapterOverrides,
    relative_default: &str,
    env_var: &str,
) -> std::path::PathBuf {
    if let Some(path) = overrides.config_path.as_ref() {
        return path.clone();
    }
    if let Some(path) = env.var_path(env_var) {
        return path;
    }
    env.home_dir().join(relative_default)
}

pub struct DetectionInput {
    pub agent_id: &'static str,
    pub display_name: String,
    pub installed: bool,
    pub configured: bool,
    pub cli_path: Option<std::path::PathBuf>,
    pub cli_version: Option<String>,
    pub config_dir: Option<std::path::PathBuf>,
    pub custom_paths: bool,
    pub evidence: Vec<String>,
    pub message: Option<String>,
}

pub fn custom_detection(input: DetectionInput) -> AgentDetection {
    AgentDetection {
        agent_id: input.agent_id.into(),
        display_name: input.display_name,
        status: detection_status(input.installed, input.configured),
        installed: input.installed,
        configured: input.configured,
        cli_path: input.cli_path,
        cli_version: input.cli_version,
        config_dir: input.config_dir,
        custom_paths: input.custom_paths,
        evidence: input.evidence,
        message: input.message,
        detected_at: Utc::now(),
    }
}

pub fn json_string_map(value: Option<&Value>) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    if let Some(Value::Object(object)) = value {
        for (key, value) in object {
            let string = match value {
                Value::String(value) => value.clone(),
                Value::Number(value) => value.to_string(),
                Value::Bool(value) => value.to_string(),
                _ => continue,
            };
            map.insert(key.clone(), string);
        }
    }
    map
}

pub fn json_string_array(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| match item {
                Value::String(value) => Some(value.clone()),
                Value::Number(value) => Some(value.to_string()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

pub fn object_field<'a>(object: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    object.get(key)
}

pub fn extra_fields(object: &Map<String, Value>, known: &[&str]) -> BTreeMap<String, Value> {
    object
        .iter()
        .filter(|(key, _)| !known.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

pub fn string_field(object: &Map<String, Value>, key: &str) -> Option<String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

pub fn bool_field(object: &Map<String, Value>, key: &str) -> Option<bool> {
    object.get(key).and_then(Value::as_bool)
}

pub fn number_field(object: &Map<String, Value>, key: &str) -> Option<u64> {
    object.get(key).and_then(|value| {
        value
            .as_u64()
            .or_else(|| value.as_f64().filter(|n| *n >= 0.0).map(|n| n as u64))
    })
}

pub fn invalid_configuration(path: &std::path::Path, message: impl Into<String>) -> AgentDockError {
    AgentDockError::Parse {
        path: path.display().to_string(),
        message: message.into(),
    }
}

pub fn issue(path: &std::path::Path, message: impl Into<String>, severity: FindingSeverity) -> ConfigIssue {
    ConfigIssue {
        severity,
        path: path.display().to_string(),
        message: message.into(),
    }
}

pub fn empty_plan(
    kind: agentdock_core::plan::PlanKind,
    summary: impl Into<String>,
    agent_id: &str,
) -> agentdock_core::plan::OperationPlan {
    agentdock_core::plan::OperationPlan::new(kind, summary, vec![agent_id.to_string()], Vec::new())
}

pub fn install_plan_metadata(
    skill_name: &str,
    content_hash: &str,
    version_label: Option<&str>,
    agent_id: &str,
    scope: Scope,
    workspace: Option<&std::path::Path>,
    target_path: &std::path::Path,
) -> Value {
    metadata_value(&SkillInstallPlanMeta {
        skill_name: skill_name.to_string(),
        content_hash: content_hash.to_string(),
        version_label: version_label.map(str::to_string),
        installs: vec![SkillInstallPlanTarget {
            agent_id: agent_id.to_string(),
            scope,
            workspace: workspace.map(std::path::Path::to_path_buf),
            target_path: target_path.to_path_buf(),
        }],
    })
}

pub fn removal_plan_metadata(
    skill_name: &str,
    agent_id: &str,
    scope: Scope,
    workspace: Option<&std::path::Path>,
    target_path: &std::path::Path,
) -> Value {
    metadata_value(&agentdock_core::models::SkillRemovalPlanMeta {
        skill_name: skill_name.to_string(),
        removals: vec![agentdock_core::models::SkillRemovalPlanTarget {
            agent_id: agent_id.to_string(),
            scope,
            workspace: workspace.map(std::path::Path::to_path_buf),
            target_path: target_path.to_path_buf(),
        }],
    })
}

pub fn metadata_value<T: Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

pub fn resolve_scope_workspace(
    scope: Scope,
    workspace: Option<&std::path::Path>,
) -> Result<Option<std::path::PathBuf>> {
    match scope {
        Scope::Global => Ok(None),
        Scope::Project => workspace
            .map(std::path::Path::to_path_buf)
            .map(Some)
            .ok_or_else(|| {
                AgentDockError::InvalidInput("project scope requires a selected workspace".into())
            }),
        Scope::Local => Ok(workspace.map(std::path::Path::to_path_buf)),
    }
}

pub fn require_workspace(workspace: Option<&std::path::Path>) -> Result<std::path::PathBuf> {
    workspace
        .map(std::path::Path::to_path_buf)
        .ok_or_else(|| AgentDockError::InvalidInput("project scope requires a selected workspace".into()))
}

pub fn det_json(status: DetectionStatus, installed: bool, configured: bool) -> Value {
    json!({
        "status": status,
        "installed": installed,
        "configured": configured
    })
}

pub fn transport_label(transport: McpTransport) -> &'static str {
    transport.label()
}
