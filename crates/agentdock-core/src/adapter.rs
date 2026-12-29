use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::error::{AgentDockError, Result};
use crate::models::{
    AgentCapabilities, AgentDetection, ConfigLocation, InstalledSkill, McpConfigChange, McpServerConfig,
    Scope, SkillLocation, ValidationReport,
};
use crate::plan::{PlannedChange, plan_file_delete, plan_file_write};
use crate::skill::scan_skill_locations;

/// Request for planning a skill install into the adapter's own target root.
#[derive(Debug, Clone)]
pub struct SkillInstallRequest {
    pub skill_name: String,
    pub source_dir: PathBuf,
    pub content_hash: String,
    pub version_label: Option<String>,
    pub scope: Scope,
    pub workspace: Option<PathBuf>,
    pub overwrite: bool,
}

#[derive(Debug, Clone)]
pub struct SkillRemoveRequest {
    pub skill_name: String,
    pub directory: PathBuf,
    pub scope: Scope,
    pub workspace: Option<PathBuf>,
}

/// Contract every AI agent integration implements. Implementations are pure
/// domain code and never depend on Tauri or React.
pub trait AgentAdapter: Send + Sync {
    fn id(&self) -> &str;

    fn display_name(&self) -> &str;

    /// Resolve the configured CLI without launching it or reading agent configuration.
    fn cli_path(&self) -> Option<PathBuf>;

    fn detect(&self) -> Result<AgentDetection>;

    fn capabilities(&self) -> AgentCapabilities;

    fn discover_skill_locations(&self, workspace: Option<&Path>) -> Result<Vec<SkillLocation>>;

    fn discover_config_locations(&self, workspace: Option<&Path>) -> Result<Vec<ConfigLocation>>;

    /// Real skill scan using the shared parser. Adapters can override, but the
    /// default keeps metadata rules identical across agents.
    fn list_skills(&self, workspace: Option<&Path>) -> Result<Vec<InstalledSkill>> {
        let locations = self.discover_skill_locations(workspace)?;
        scan_skill_locations(&locations, workspace)
    }

    fn plan_skill_install(&self, request: SkillInstallRequest) -> Result<crate::plan::OperationPlan>;

    fn plan_skill_remove(&self, request: SkillRemoveRequest) -> Result<crate::plan::OperationPlan>;

    fn read_mcp_config(&self, workspace: Option<&Path>) -> Result<Vec<McpServerConfig>>;

    fn plan_mcp_config_change(&self, request: McpConfigChange) -> Result<crate::plan::OperationPlan>;

    fn validate_config(&self, workspace: Option<&Path>) -> Result<ValidationReport>;
}

/// Build file-level changes for copying a complete skill directory. AgentDock
/// uses copy distribution by default; symlinks in the source are rejected.
pub fn build_skill_copy_changes(
    source_dir: &Path,
    target_dir: &Path,
    overwrite: bool,
) -> Result<Vec<PlannedChange>> {
    if !source_dir.is_dir() {
        return Err(AgentDockError::InvalidInput(format!(
            "skill source is not a directory: {}",
            source_dir.display()
        )));
    }
    if let (Ok(source), Ok(target)) = (source_dir.canonicalize(), target_dir.canonicalize())
        && source == target
    {
        return Err(AgentDockError::Conflict(
            "source and target skill directories are the same".into(),
        ));
    }

    let mut source_files = Vec::new();
    for entry in walkdir::WalkDir::new(source_dir)
        .follow_links(false)
        .max_depth(64)
        .into_iter()
        .filter_entry(|entry| {
            !matches!(
                entry.file_name().to_string_lossy().as_ref(),
                ".git" | "node_modules" | "__pycache__"
            )
        })
    {
        let entry = entry.map_err(|e| AgentDockError::Io {
            context: format!("walk {}", source_dir.display()),
            message: e.to_string(),
        })?;
        if entry.file_type().is_symlink() {
            return Err(AgentDockError::Security(format!(
                "symbolic link inside a skill is not allowed: {}",
                entry.path().display()
            )));
        }
        if entry.file_type().is_file() {
            source_files.push(entry.path().to_path_buf());
        }
    }
    source_files.sort();
    if source_files.len() > crate::skill::MAX_SKILL_FILES {
        return Err(AgentDockError::Security(format!(
            "skill has more than {} files",
            crate::skill::MAX_SKILL_FILES
        )));
    }

    let mut target_relative = BTreeSet::new();
    let mut changes = Vec::new();
    let mut total_bytes = 0u64;

    for source in source_files {
        let relative = source
            .strip_prefix(source_dir)
            .map_err(|error| AgentDockError::InvalidInput(error.to_string()))?;
        let relative_text = relative
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        target_relative.insert(relative_text);
        let target = target_dir.join(relative);
        let source_metadata =
            std::fs::symlink_metadata(&source).map_err(|e| AgentDockError::io_path("inspect", &source, e))?;
        let bytes = std::fs::read(&source).map_err(|e| AgentDockError::io_path("read", &source, e))?;
        total_bytes = total_bytes.saturating_add(bytes.len() as u64);
        if total_bytes > crate::skill::MAX_SKILL_TOTAL_BYTES {
            return Err(AgentDockError::Security(
                "skill exceeds the 200 MiB total size limit".into(),
            ));
        }
        let mut change = plan_file_write(&target, bytes, overwrite)?;
        change.mode = Some(if is_executable(&source_metadata) {
            0o755
        } else {
            0o644
        });
        changes.push(change);
    }

    // On an explicit overwrite, remove files that belong to the old skill copy
    // but no longer exist in the new version. Backups are taken by execute().
    if overwrite && target_dir.is_dir() {
        let mut stale = Vec::new();
        for entry in walkdir::WalkDir::new(target_dir)
            .follow_links(false)
            .max_depth(64)
            .into_iter()
        {
            let entry = entry.map_err(|e| AgentDockError::Io {
                context: format!("walk {}", target_dir.display()),
                message: e.to_string(),
            })?;
            if entry.file_type().is_symlink() {
                return Err(AgentDockError::Security(format!(
                    "refusing to overwrite a skill directory containing a symlink: {}",
                    entry.path().display()
                )));
            }
            if entry.file_type().is_file() {
                let relative = entry
                    .path()
                    .strip_prefix(target_dir)
                    .map_err(|error| AgentDockError::InvalidInput(error.to_string()))?;
                let relative_text = relative
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                if !target_relative.contains(&relative_text) {
                    stale.push(entry.path().to_path_buf());
                }
            }
        }
        stale.sort();
        for path in stale {
            changes.push(plan_file_delete(&path)?);
        }
    }

    Ok(changes)
}

#[cfg(unix)]
fn is_executable(metadata: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    metadata.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_metadata: &std::fs::Metadata) -> bool {
    false
}

/// Build file-level delete changes for a skill directory. The caller is
/// responsible for proving that the directory is a managed installation.
pub fn build_skill_delete_changes(directory: &Path) -> Result<Vec<PlannedChange>> {
    if !directory.is_dir() {
        return Err(AgentDockError::NotFound(format!(
            "skill directory not found: {}",
            directory.display()
        )));
    }
    let mut files = Vec::new();
    for entry in walkdir::WalkDir::new(directory)
        .follow_links(false)
        .max_depth(64)
        .into_iter()
    {
        let entry = entry.map_err(|e| AgentDockError::Io {
            context: format!("walk {}", directory.display()),
            message: e.to_string(),
        })?;
        if entry.file_type().is_symlink() {
            return Err(AgentDockError::Security(format!(
                "refusing to remove a skill directory containing a symlink: {}",
                entry.path().display()
            )));
        }
        if entry.file_type().is_file() {
            files.push(entry.path().to_path_buf());
        }
    }
    files.sort();
    if files.is_empty() {
        return Err(AgentDockError::InvalidInput(format!(
            "{} contains no files",
            directory.display()
        )));
    }
    files.iter().map(|path| plan_file_delete(path)).collect()
}
