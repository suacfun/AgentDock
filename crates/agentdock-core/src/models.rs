use std::collections::BTreeMap;
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Where a skill or configuration applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Scope {
    Global,
    Project,
    Local,
}

impl Scope {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Global => "global",
            Self::Project => "project",
            Self::Local => "local",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DetectionStatus {
    Installed,
    Configured,
    NotInstalled,
    ConfigOnly,
    PermissionDenied,
    UnsupportedVersion,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AgentCapabilities {
    pub global_skills: bool,
    pub project_skills: bool,
    pub mcp_stdio: bool,
    pub mcp_http: bool,
    pub mcp_sse: bool,
    pub config_edit: bool,
    pub user_config: bool,
    pub project_config: bool,
    pub native_skill_disable: bool,
    pub plugin_skills: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConfigFormat {
    Json,
    Jsonc,
    Toml,
    Yaml,
}

impl ConfigFormat {
    pub fn label(self) -> &'static str {
        match self {
            Self::Json => "JSON",
            Self::Jsonc => "JSONC",
            Self::Toml => "TOML",
            Self::Yaml => "YAML",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConfigKind {
    Mcp,
    Settings,
    ConfigHome,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigLocation {
    pub agent_id: String,
    pub path: PathBuf,
    pub scope: Scope,
    pub format: ConfigFormat,
    pub kind: ConfigKind,
    pub exists: bool,
    pub readable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillLocation {
    pub agent_id: String,
    pub path: PathBuf,
    pub scope: Scope,
    pub exists: bool,
    pub read_only: bool,
    #[serde(default)]
    pub shared_with: Vec<String>,
    /// True when AgentDock should install into this location. Discovery-only
    /// locations (for example Cursor compatibility roots) are false.
    pub install_target: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentDetection {
    pub agent_id: String,
    pub display_name: String,
    pub status: DetectionStatus,
    pub installed: bool,
    pub configured: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_path: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_dir: Option<PathBuf>,
    pub custom_paths: bool,
    pub evidence: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub detected_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentInfo {
    #[serde(flatten)]
    pub detection: AgentDetection,
    pub capabilities: AgentCapabilities,
    pub config_locations: Vec<ConfigLocation>,
    pub skill_locations: Vec<SkillLocation>,
    pub skill_count: usize,
    pub mcp_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigIssue {
    pub severity: FindingSeverity,
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidationReport {
    pub agent_id: String,
    pub checked_at: DateTime<Utc>,
    pub ok: bool,
    pub issues: Vec<ConfigIssue>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum McpTransport {
    Stdio,
    Http,
    Sse,
    Ws,
    Unknown,
}

impl McpTransport {
    pub fn label(self) -> &'static str {
        match self {
            Self::Stdio => "stdio",
            Self::Http => "Streamable HTTP",
            Self::Sse => "SSE (legacy)",
            Self::Ws => "WebSocket",
            Self::Unknown => "Unknown",
        }
    }
}

/// Unified internal MCP server representation. This is never written verbatim
/// as a cross-agent file format; each adapter converts it.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct McpServerDefinition {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub transport: Option<McpTransport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    /// Vendor-specific fields preserved for edits. Values may contain secrets,
    /// so this struct is never sent directly to the frontend.
    #[serde(default)]
    pub extra: BTreeMap<String, Value>,
}

impl McpServerDefinition {
    pub fn effective_transport(&self) -> Option<McpTransport> {
        if let Some(transport) = self.transport {
            return Some(transport);
        }
        if self.command.as_deref().is_some_and(|c| !c.trim().is_empty()) {
            Some(McpTransport::Stdio)
        } else if self.url.as_deref().is_some_and(|u| !u.trim().is_empty()) {
            Some(McpTransport::Http)
        } else {
            None
        }
    }

    pub fn sanitized_args(&self) -> Vec<String> {
        let mut sanitized = Vec::with_capacity(self.args.len());
        let mut redact_next = false;
        for arg in &self.args {
            if redact_next {
                sanitized.push("<redacted>".into());
                redact_next = false;
                continue;
            }
            let lower = arg.to_ascii_lowercase();
            let flag_like = lower.starts_with("--") || lower.starts_with('-');
            if flag_like
                && (lower.contains("token")
                    || lower.contains("api-key")
                    || lower.contains("apikey")
                    || lower.contains("password")
                    || lower.contains("secret")
                    || lower.contains("auth"))
            {
                if arg.contains('=') {
                    let key = arg.split('=').next().unwrap_or(arg);
                    sanitized.push(format!("{key}=<redacted>"));
                } else {
                    sanitized.push(arg.clone());
                    redact_next = true;
                }
                continue;
            }
            if looks_secret_like(arg) {
                sanitized.push("<redacted>".into());
            } else {
                sanitized.push(arg.clone());
            }
        }
        sanitized
    }
}

/// Configuration occurrence of an MCP server. Internal only: `server` may
/// contain raw env/header values.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerConfig {
    pub server: McpServerDefinition,
    pub agent_id: String,
    pub scope: Scope,
    pub config_path: PathBuf,
    pub exists: bool,
    pub readable: bool,
}

/// Safe-to-send MCP view for UI lists. Raw env/header values and suspicious
/// arguments are not included.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerView {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub transport: McpTransport,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    pub args_preview: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub env_keys: Vec<String>,
    pub header_keys: Vec<String>,
    pub enabled: bool,
    pub target_agents: Vec<String>,
    pub bindings: Vec<McpBindingView>,
    pub config_status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_test: Option<McpTestResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpBindingView {
    pub agent_id: String,
    pub scope: Scope,
    pub config_path: PathBuf,
    pub exists: bool,
    pub readable: bool,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum McpConfigAction {
    Upsert,
    Remove,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpConfigChange {
    pub action: McpConfigAction,
    pub server: McpServerDefinition,
    pub scope: Scope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<PathBuf>,
}

/// Result of a read-only MCP connection test.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillInstallPlanTarget {
    pub agent_id: String,
    pub scope: Scope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<PathBuf>,
    pub target_path: PathBuf,
}

/// Typed metadata stored in an install plan and consumed after a successful
/// transaction to write receipts to SQLite.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillInstallPlanMeta {
    pub skill_name: String,
    pub content_hash: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_label: Option<String>,
    pub installs: Vec<SkillInstallPlanTarget>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillRemovalPlanTarget {
    pub agent_id: String,
    pub scope: Scope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<PathBuf>,
    pub target_path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillRemovalPlanMeta {
    pub skill_name: String,
    pub removals: Vec<SkillRemovalPlanTarget>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpTestResult {
    pub server_id: String,
    pub server_name: String,
    pub agent_id: String,
    pub transport: McpTransport,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub protocol_version: Option<String>,
    pub server_name_reported: Option<String>,
    pub server_version: Option<String>,
    pub capabilities: Vec<String>,
    pub tools: Vec<McpToolInfo>,
    pub resources: Vec<McpResourceInfo>,
    pub prompts: Vec<McpPromptInfo>,
    pub init_ms: Option<u64>,
    pub total_ms: u64,
    pub tested_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolInfo {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default)]
    pub input_schema: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpResourceInfo {
    pub uri: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub mime_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpPromptInfo {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FindingSeverity {
    Critical,
    High,
    Medium,
    Low,
    Informational,
}

impl FindingSeverity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Critical => "critical",
            Self::High => "high",
            Self::Medium => "medium",
            Self::Low => "low",
            Self::Informational => "informational",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FindingKind {
    Confirmed,
    Heuristic,
    Unscanned,
    Unsupported,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecurityFinding {
    pub rule_id: String,
    pub severity: FindingSeverity,
    pub kind: FindingKind,
    pub category: String,
    pub file_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_number: Option<u32>,
    pub evidence: String,
    pub explanation: String,
    pub recommendation: String,
    pub rule_version: String,
    pub blocking: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanReport {
    pub target: String,
    pub scanned_at: DateTime<Utc>,
    pub rules_version: String,
    pub findings: Vec<SecurityFinding>,
    pub files_scanned: u64,
    pub bytes_scanned: u64,
    pub skipped_files: u64,
    pub limitations: Vec<String>,
    pub blocked: bool,
}

impl ScanReport {
    pub fn highest_severity(&self) -> Option<FindingSeverity> {
        self.findings.iter().map(|f| f.severity).min_by_key(severity_rank)
    }
}

fn severity_rank(value: &FindingSeverity) -> u8 {
    match value {
        FindingSeverity::Critical => 0,
        FindingSeverity::High => 1,
        FindingSeverity::Medium => 2,
        FindingSeverity::Low => 3,
        FindingSeverity::Informational => 4,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillFileEntry {
    pub relative_path: String,
    pub size: u64,
    pub sha256: String,
    pub executable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledSkill {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    pub directory: PathBuf,
    pub skill_md_path: PathBuf,
    pub agent_id: String,
    pub scope: Scope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<PathBuf>,
    pub shared_with: Vec<String>,
    pub read_only: bool,
    /// True only when an active AgentDock installation receipt matches this
    /// agent + directory. External/manual skills are discovery-only.
    #[serde(default)]
    pub managed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    pub valid: bool,
    pub warnings: Vec<String>,
    pub files_count: usize,
    pub size_bytes: u64,
    pub metadata: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillInstallationView {
    pub id: String,
    pub skill_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub source_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_hash: Option<String>,
    pub agent_id: String,
    pub scope: Scope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<PathBuf>,
    pub target_path: PathBuf,
    pub management_mode: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_at: Option<DateTime<Utc>>,
}

/// Grouped UI representation of one local skill plus installations.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillSummary {
    pub id: String,
    pub name: String,
    pub description: String,
    pub version_label: String,
    pub content_hash: Option<String>,
    pub source: String,
    pub license: Option<String>,
    pub category_tags: Vec<String>,
    pub security_status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security_findings: Option<usize>,
    pub installations: Vec<InstalledSkill>,
    pub managed_installation_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupRecord {
    pub id: String,
    pub transaction_id: Option<String>,
    pub operation_id: Option<String>,
    pub source_agent: Option<String>,
    pub original_path: Option<String>,
    pub trigger: String,
    pub file_count: usize,
    pub total_bytes: u64,
    pub created_at: DateTime<Utc>,
    pub restore_status: String,
    pub manifest_path: PathBuf,
    pub storage_path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupEntry {
    pub original_path: PathBuf,
    pub backup_file: String,
    pub original_hash: Option<String>,
    pub existed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<u32>,
    #[serde(default)]
    pub restore_created_dirs: Vec<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupManifest {
    pub id: String,
    pub transaction_id: Option<String>,
    pub operation_id: Option<String>,
    pub trigger: String,
    pub created_at: DateTime<Utc>,
    pub source_agent: Option<String>,
    pub entries: Vec<BackupEntry>,
    pub total_bytes: u64,
    pub app_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationRecord {
    pub id: String,
    pub operation_type: String,
    pub status: String,
    pub summary: String,
    pub progress_completed: Option<u64>,
    pub progress_total: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transaction_id: Option<String>,
    pub started_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct CustomAgentPaths {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub theme: String,
    pub language: String,
    pub workspace: Option<String>,
    #[serde(default)]
    pub custom_agent_paths: BTreeMap<String, CustomAgentPaths>,
    pub scan_on_startup: bool,
    pub network_timeout_secs: u64,
    pub mcp_test_timeout_secs: u64,
    pub confirm_before_install: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            language: "zh-CN".into(),
            workspace: None,
            custom_agent_paths: BTreeMap::new(),
            scan_on_startup: true,
            network_timeout_secs: 45,
            mcp_test_timeout_secs: 20,
            confirm_before_install: true,
        }
    }
}

impl AppSettings {
    pub fn validate(&self) -> crate::Result<()> {
        if !matches!(self.theme.as_str(), "dark" | "light" | "system") {
            return Err(crate::AgentDockError::InvalidInput(format!(
                "unknown theme '{}'",
                self.theme
            )));
        }
        if !matches!(self.language.as_str(), "zh-CN" | "en") {
            return Err(crate::AgentDockError::InvalidInput(format!(
                "unsupported language '{}'",
                self.language
            )));
        }
        if self.network_timeout_secs == 0 || self.network_timeout_secs > 600 {
            return Err(crate::AgentDockError::InvalidInput(
                "network timeout must be between 1 and 600 seconds".into(),
            ));
        }
        if self.mcp_test_timeout_secs == 0 || self.mcp_test_timeout_secs > 300 {
            return Err(crate::AgentDockError::InvalidInput(
                "MCP test timeout must be between 1 and 300 seconds".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardStats {
    pub agents_detected: usize,
    pub skills_installed: usize,
    pub mcp_configured: usize,
    pub security_findings: usize,
    pub critical_findings: usize,
    pub backups: usize,
    /// `None` means update checks have not been implemented/performed; the UI
    /// must not show a fabricated zero.
    pub pending_updates: Option<usize>,
    pub last_scan_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDiagnostic {
    pub id: String,
    pub display_name: String,
    pub executable: String,
    pub installed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
    pub executable_ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    pub install_url: String,
    pub install_hint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecuritySummary {
    pub total_findings: usize,
    pub blocking_findings: usize,
    pub by_severity: BTreeMap<String, usize>,
    pub last_scan_at: Option<DateTime<Utc>>,
}

/// Returns true when a free-form string looks like a credential that must not
/// be shown in a preview or log.
pub fn looks_secret_like(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.len() < 16 {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("bearer ") || lower.starts_with("basic ") {
        return true;
    }
    if trimmed.starts_with("sk-") || trimmed.starts_with("ghp_") || trimmed.starts_with("github_pat_") {
        return true;
    }
    if trimmed.starts_with("AKIA") || trimmed.starts_with("xoxb-") || trimmed.starts_with("AIza") {
        return true;
    }
    // Long high-entropy-ish hex / base64-ish tokens.
    trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=' | '_' | '-'))
        && trimmed.chars().filter(|c| c.is_ascii_digit()).count() >= 4
        && trimmed.chars().filter(|c| c.is_ascii_alphabetic()).count() >= 12
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_like_values_are_detected() {
        assert!(looks_secret_like("sk-1234567890abcdefABCDEF"));
        assert!(looks_secret_like("Bearer abcdefghijklmnopqrstuvwxyz"));
        assert!(!looks_secret_like("C:/Projects/MyApp"));
        assert!(!looks_secret_like("--verbose"));
    }

    #[test]
    fn mcp_arg_preview_redacts_secret_flags() {
        let server = McpServerDefinition {
            args: vec![
                "-y".into(),
                "server".into(),
                "--api-key".into(),
                "super-secret-value".into(),
                "--token=another-secret".into(),
            ],
            ..Default::default()
        };
        let args = server.sanitized_args();
        assert_eq!(args[2], "--api-key");
        assert_eq!(args[3], "<redacted>");
        assert_eq!(args[4], "--token=<redacted>");
    }

    #[test]
    fn default_settings_validate() {
        AppSettings::default().validate().expect("defaults are valid");
    }
}
