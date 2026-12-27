use std::path::{Path, PathBuf};

use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::error::{AgentDockError, Result};
use crate::models::ScanReport;

pub const PLAN_TTL_MINUTES: i64 = 15;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlanKind {
    SkillInstall,
    SkillRemove,
    McpChange,
    BackupRestore,
    Generic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileAction {
    Create,
    Modify,
    Delete,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedChange {
    pub path: PathBuf,
    pub action: FileAction,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<String>,
    pub sensitive: bool,
    pub size: u64,
    /// Unix permission bits to apply when supported. Existing files keep their
    /// mode; skill copies receive 0644/0755 explicitly. Ignored on Windows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<u32>,
    /// Executable payload stays server-side and is omitted from IPC previews.
    #[serde(skip)]
    pub new_bytes: Option<Vec<u8>>,
    /// Optional source path is informational and stays server-side.
    #[serde(skip)]
    pub source_path: Option<PathBuf>,
}

impl PlannedChange {
    pub fn is_text_previewable(&self) -> bool {
        self.diff.is_some()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationPlan {
    pub id: String,
    pub kind: PlanKind,
    pub summary: String,
    pub agent_ids: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    pub changes: Vec<PlannedChange>,
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub security_report: Option<ScanReport>,
    #[serde(default)]
    pub metadata: Value,
}

impl OperationPlan {
    pub fn new(
        kind: PlanKind,
        summary: impl Into<String>,
        agent_ids: Vec<String>,
        changes: Vec<PlannedChange>,
    ) -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4().to_string(),
            kind,
            summary: summary.into(),
            agent_ids,
            created_at: now,
            expires_at: now + Duration::minutes(PLAN_TTL_MINUTES),
            changes,
            warnings: Vec::new(),
            security_report: None,
            metadata: Value::Null,
        }
    }

    pub fn is_expired(&self) -> bool {
        Utc::now() > self.expires_at
    }

    pub fn ensure_valid(&self) -> Result<()> {
        if self.is_expired() {
            return Err(AgentDockError::PlanExpired);
        }
        Ok(())
    }

    pub fn total_new_bytes(&self) -> u64 {
        self.changes.iter().map(|c| c.size).sum()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionResult {
    pub plan_id: String,
    pub status: String,
    pub changed_files: Vec<PathBuf>,
    pub backup_ids: Vec<String>,
    pub rolled_back: bool,
    pub message: String,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    hex::encode(digest)
}

pub fn read_original(path: &Path) -> Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(AgentDockError::io_path("read", path, error)),
    }
}

/// Build a change that creates or replaces a file. `overwrite` must be true for
/// an existing file; the existing bytes are hashed into `original_hash`.
pub fn plan_file_write(path: &Path, new_bytes: Vec<u8>, overwrite: bool) -> Result<PlannedChange> {
    let original = read_original(path)?;
    let action = match &original {
        Some(_) if !overwrite => {
            return Err(AgentDockError::Conflict(format!(
                "{} already exists; enable overwrite to replace it",
                path.display()
            )));
        }
        Some(_) => FileAction::Modify,
        None => FileAction::Create,
    };

    let original_text = original.as_deref().and_then(|b| std::str::from_utf8(b).ok());
    let new_text = std::str::from_utf8(&new_bytes).ok();
    let diff = match (original_text, new_text) {
        (Some(old), Some(new)) => Some(unified_diff(old, new, &path.to_string_lossy())),
        (None, Some(new)) => Some(unified_diff("", new, &path.to_string_lossy())),
        (Some(old), None) => Some(unified_diff(
            old,
            "<binary content changed>",
            &path.to_string_lossy(),
        )),
        (None, None) => None,
    };

    let original_hash = original.as_deref().map(sha256_hex);
    let new_hash = sha256_hex(&new_bytes);
    let size = new_bytes.len() as u64;

    Ok(PlannedChange {
        path: path.to_path_buf(),
        action,
        summary: if action == FileAction::Create {
            "Create file".into()
        } else {
            "Replace file".into()
        },
        original_hash,
        new_hash: Some(new_hash),
        diff,
        sensitive: false,
        size,
        mode: existing_mode(path),
        new_bytes: Some(new_bytes),
        source_path: None,
    })
}

/// Build a delete change. The original bytes are read only for hashing/size;
/// the transaction engine will back them up before deleting.
pub fn plan_file_delete(path: &Path) -> Result<PlannedChange> {
    let original = std::fs::read(path).map_err(|e| AgentDockError::io_path("read", path, e))?;
    let original_hash = sha256_hex(&original);
    let size = original.len() as u64;
    let diff = std::str::from_utf8(&original)
        .ok()
        .map(|text| unified_diff(text, "", &path.to_string_lossy()));
    Ok(PlannedChange {
        path: path.to_path_buf(),
        action: FileAction::Delete,
        summary: "Delete file".into(),
        original_hash: Some(original_hash),
        new_hash: None,
        diff,
        sensitive: false,
        size,
        mode: existing_mode(path),
        new_bytes: None,
        source_path: None,
    })
}

#[cfg(unix)]
fn existing_mode(path: &Path) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::symlink_metadata(path)
        .ok()
        .map(|metadata| metadata.permissions().mode() & 0o7777)
}

#[cfg(not(unix))]
fn existing_mode(_path: &Path) -> Option<u32> {
    None
}

/// Build a concise unified diff. Large diffs are truncated to keep IPC/UI
/// responsive; the full payload is still executed on the server.
pub fn unified_diff(old: &str, new: &str, label: &str) -> String {
    if old == new {
        return "No textual changes".into();
    }
    let diff = similar::TextDiff::from_lines(old, new);
    let rendered = diff
        .unified_diff()
        .context_radius(2)
        .header(&format!("a/{label}"), &format!("b/{label}"))
        .to_string();
    truncate_for_preview(&rendered, 24_000)
}

fn truncate_for_preview(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    format!(
        "{}\n… diff truncated in preview (full change is still planned) …\n",
        &text[..end]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_plan_for_new_file_has_hash_and_diff() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let path = tmp.path().join("new.txt");
        let change = plan_file_write(&path, b"hello\n".to_vec(), false).expect("plan");
        assert_eq!(change.action, FileAction::Create);
        assert!(change.original_hash.is_none());
        assert_eq!(change.new_hash.as_deref(), Some(sha256_hex(b"hello\n").as_str()));
        assert!(change.diff.as_deref().unwrap_or_default().contains("+hello"));
    }

    #[test]
    fn existing_file_requires_overwrite() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let path = tmp.path().join("existing.txt");
        std::fs::write(&path, b"old").expect("write");
        let result = plan_file_write(&path, b"new".to_vec(), false);
        assert!(matches!(result, Err(AgentDockError::Conflict(_))));
        let change = plan_file_write(&path, b"new".to_vec(), true).expect("overwrite plan");
        assert_eq!(change.action, FileAction::Modify);
        assert!(change.original_hash.is_some());
    }

    #[test]
    fn plan_expiry_uses_utc() {
        let plan = OperationPlan::new(PlanKind::Generic, "test", vec![], vec![]);
        assert!(!plan.is_expired());
        plan.ensure_valid().expect("fresh plan is valid");
    }
}
