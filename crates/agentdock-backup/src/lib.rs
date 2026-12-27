//! Backup snapshots and the file transaction engine.
//!
//! Every non-empty operation plan is committed with hash re-validation,
//! automatic backup, same-directory temporary files, read-back verification,
//! and rollback on failure. Only files listed in the plan are touched.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use agentdock_core::models::{BackupEntry, BackupManifest, BackupRecord, SkillRemovalPlanMeta};
use agentdock_core::paths::AppPaths;
use agentdock_core::plan::{
    ExecutionResult, FileAction, OperationPlan, PlanKind, PlannedChange, plan_file_delete, plan_file_write,
    read_original, sha256_hex,
};
use agentdock_core::{AgentDockError, Result};
use agentdock_storage::Database;
use chrono::Utc;
use serde_json::json;
use tempfile::Builder;
use uuid::Uuid;
use walkdir::WalkDir;

#[derive(Clone)]
pub struct BackupStore {
    paths: AppPaths,
    db: Database,
}

impl BackupStore {
    pub fn new(paths: AppPaths, db: Database) -> Self {
        Self { paths, db }
    }

    pub fn transaction_engine(&self) -> TransactionEngine {
        TransactionEngine {
            backups: self.clone(),
        }
    }

    pub fn list_backups(&self) -> Result<Vec<BackupRecord>> {
        self.db.list_backups()
    }

    pub fn get_manifest(&self, id: &str) -> Result<BackupManifest> {
        self.db.get_backup_manifest(id)
    }

    pub fn mark_restore_status(&self, id: &str, status: &str) -> Result<()> {
        self.db.set_backup_restore_status(id, status)
    }

    /// Build a restore plan. Restoring goes through the transaction engine, so
    /// the current state is backed up first and every change is reversible.
    pub fn plan_restore(&self, backup_id: &str) -> Result<OperationPlan> {
        let manifest = self.db.get_backup_manifest(backup_id)?;
        let backup_root = self.backup_dir(&manifest.id);
        let mut changes = Vec::new();
        let mut warnings = Vec::new();

        for entry in &manifest.entries {
            if entry.existed {
                if entry.backup_file.trim().is_empty() {
                    return Err(AgentDockError::InvalidInput(format!(
                        "backup entry for {} has existed=true but no backup file",
                        entry.original_path.display()
                    )));
                }
                let relative = agentdock_core::skill::validate_relative_path(&entry.backup_file)?;
                let backup_file = backup_root.join(&relative);
                if !backup_file.starts_with(&backup_root) {
                    return Err(AgentDockError::Security(format!(
                        "backup entry escapes its backup directory: {}",
                        entry.backup_file
                    )));
                }
                let bytes = std::fs::read(&backup_file)
                    .map_err(|e| AgentDockError::io_path("read backup file", &backup_file, e))?;
                if let Some(expected) = &entry.original_hash
                    && &sha256_hex(&bytes) != expected
                {
                    return Err(AgentDockError::Security(format!(
                        "backup file {} does not match its recorded SHA-256",
                        backup_file.display()
                    )));
                }
                let current = read_regular_file(&entry.original_path)?;
                match current {
                    Some(current)
                        if entry.original_hash.as_deref() == Some(sha256_hex(&current).as_str()) =>
                    {
                        continue;
                    }
                    Some(_) => {
                        let mut change = plan_file_write(&entry.original_path, bytes, true)?;
                        change.mode = entry.mode;
                        change.summary = "Restore file from backup".into();
                        changes.push(change);
                    }
                    None => {
                        let mut change = plan_file_write(&entry.original_path, bytes, false)?;
                        change.mode = entry.mode;
                        change.summary = "Recreate file from backup".into();
                        changes.push(change);
                    }
                }
            } else {
                // This file was created by the backed-up transaction. Restoring
                // the old state means removing it if it still exists.
                match std::fs::symlink_metadata(&entry.original_path) {
                    Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
                        warnings.push(format!(
                            "{} is no longer a regular file; the restore plan leaves it untouched",
                            entry.original_path.display()
                        ));
                    }
                    Ok(_) => {
                        let mut change = plan_file_delete(&entry.original_path)?;
                        change.summary = "Remove file created by backed-up transaction".into();
                        changes.push(change);
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => {
                        return Err(AgentDockError::io_path(
                            "inspect restore target",
                            &entry.original_path,
                            error,
                        ));
                    }
                }
            }
        }

        let mut plan = OperationPlan::new(
            PlanKind::BackupRestore,
            format!("Restore backup {} ({} files)", backup_id, manifest.entries.len()),
            Vec::new(),
            changes,
        );
        plan.warnings = warnings;
        plan.metadata = json!({ "backupId": backup_id });
        Ok(plan)
    }

    /// Manual snapshot of existing regular files (for example agent config
    /// files). Missing, directory, and symlink targets are rejected explicitly.
    pub fn create_snapshot_files(&self, files: &[PathBuf], trigger: &str) -> Result<BackupRecord> {
        if files.is_empty() {
            return Err(AgentDockError::InvalidInput(
                "no files were provided for the snapshot".into(),
            ));
        }
        let backup_id = Uuid::new_v4().to_string();
        let backup_dir = self.backup_dir(&backup_id);
        let files_dir = backup_dir.join("files");
        std::fs::create_dir_all(&files_dir)
            .map_err(|e| AgentDockError::io_path("create snapshot directory", &files_dir, e))?;

        let mut entries = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut total_bytes = 0u64;
        for file in files {
            let metadata = std::fs::symlink_metadata(file)
                .map_err(|e| AgentDockError::io_path("inspect snapshot source", file, e))?;
            if metadata.file_type().is_symlink() {
                return Err(AgentDockError::Security(format!(
                    "snapshot refuses symbolic link: {}",
                    file.display()
                )));
            }
            if !metadata.is_file() {
                return Err(AgentDockError::InvalidInput(format!(
                    "snapshot source is not a regular file: {}",
                    file.display()
                )));
            }
            let canonical = file
                .canonicalize()
                .map_err(|e| AgentDockError::io_path("resolve snapshot source", file, e))?;
            if !seen.insert(canonical.clone()) {
                continue;
            }
            let bytes = std::fs::read(&canonical)
                .map_err(|e| AgentDockError::io_path("read snapshot source", &canonical, e))?;
            let relative = format!("files/{:04}.bin", entries.len());
            write_file_synced(&backup_dir.join(&relative), &bytes)?;
            total_bytes = total_bytes.saturating_add(bytes.len() as u64);
            entries.push(BackupEntry {
                original_path: canonical.clone(),
                backup_file: relative,
                original_hash: Some(sha256_hex(&bytes)),
                existed: true,
                mode: unix_mode(&metadata),
                restore_created_dirs: Vec::new(),
            });
        }
        if entries.is_empty() {
            let _ = std::fs::remove_dir_all(&backup_dir);
            return Err(AgentDockError::InvalidInput(
                "no unique regular files were available for the snapshot".into(),
            ));
        }

        let manifest = BackupManifest {
            id: backup_id.clone(),
            transaction_id: None,
            operation_id: None,
            trigger: trigger.to_string(),
            created_at: Utc::now(),
            source_agent: None,
            entries,
            total_bytes,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
        };
        let manifest_path = backup_dir.join("manifest.json");
        let manifest_json = serde_json::to_vec_pretty(&manifest)
            .map_err(|error| AgentDockError::Database(format!("serialize backup manifest: {error}")))?;
        write_file_synced(&manifest_path, &manifest_json)?;
        match self.db.record_backup(&manifest, &backup_dir, &manifest_path) {
            Ok(record) => Ok(record),
            Err(error) => {
                let _ = std::fs::remove_dir_all(&backup_dir);
                Err(error)
            }
        }
    }

    fn backup_dir(&self, id: &str) -> PathBuf {
        self.paths.backups_dir.join(id)
    }

    fn create_plan_backup(
        &self,
        plan: &OperationPlan,
        originals: &HashMap<usize, Vec<u8>>,
        transaction_id: &str,
        operation_id: Option<&str>,
    ) -> Result<(BackupRecord, BackupManifest)> {
        let backup_id = Uuid::new_v4().to_string();
        let backup_dir = self.backup_dir(&backup_id);
        let files_dir = backup_dir.join("files");
        std::fs::create_dir_all(&files_dir)
            .map_err(|e| AgentDockError::io_path("create backup directory", &files_dir, e))?;

        let mut entries = Vec::with_capacity(plan.changes.len());
        let mut total_bytes = 0u64;
        for (index, change) in plan.changes.iter().enumerate() {
            let existed = originals.contains_key(&index) && change.action != FileAction::Create;
            let backup_file = if existed {
                let relative = format!("files/{index:04}.bin");
                let bytes = originals.get(&index).ok_or_else(|| {
                    AgentDockError::InvalidInput(format!("missing preflight bytes for backup entry {index}"))
                })?;
                let destination = backup_dir.join(&relative);
                write_file_synced(&destination, bytes)?;
                total_bytes = total_bytes.saturating_add(bytes.len() as u64);
                relative
            } else {
                String::new()
            };
            entries.push(BackupEntry {
                original_path: change.path.clone(),
                backup_file,
                original_hash: change.original_hash.clone(),
                existed,
                mode: change.mode,
                restore_created_dirs: Vec::new(),
            });
        }

        let manifest = BackupManifest {
            id: backup_id.clone(),
            transaction_id: Some(transaction_id.to_string()),
            operation_id: operation_id.map(str::to_string),
            trigger: plan_kind_label(plan.kind).to_string(),
            created_at: Utc::now(),
            source_agent: plan.agent_ids.first().cloned(),
            entries,
            total_bytes,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
        };
        let manifest_path = backup_dir.join("manifest.json");
        let manifest_json = serde_json::to_vec_pretty(&manifest)
            .map_err(|error| AgentDockError::Database(format!("serialize backup manifest: {error}")))?;
        write_file_synced(&manifest_path, &manifest_json)?;

        let record = match self.db.record_backup(&manifest, &backup_dir, &manifest_path) {
            Ok(record) => record,
            Err(error) => {
                let _ = std::fs::remove_dir_all(&backup_dir);
                return Err(error);
            }
        };
        Ok((record, manifest))
    }
}

#[derive(Clone)]
pub struct TransactionEngine {
    backups: BackupStore,
}

#[derive(Debug)]
enum JournalEntry {
    Created {
        path: PathBuf,
        created_dirs: Vec<PathBuf>,
    },
    Replaced {
        path: PathBuf,
        original_bytes: Vec<u8>,
        mode: Option<u32>,
    },
    Deleted {
        path: PathBuf,
        original_bytes: Vec<u8>,
        mode: Option<u32>,
    },
}

impl TransactionEngine {
    /// Execute a pending plan. Preflight failures (expiry, stale hash, changed
    /// file, duplicate target) happen before any write.
    pub fn execute(&self, plan: &OperationPlan, operation_id: Option<&str>) -> Result<ExecutionResult> {
        plan.ensure_valid()?;
        let originals = preflight(plan)?;
        if plan.changes.is_empty() {
            return Ok(ExecutionResult {
                plan_id: plan.id.clone(),
                status: "completed".into(),
                changed_files: Vec::new(),
                backup_ids: Vec::new(),
                rolled_back: false,
                message: "No file changes were necessary".into(),
            });
        }

        let transaction_id = Uuid::new_v4().to_string();
        let (backup, _manifest) =
            self.backups
                .create_plan_backup(plan, &originals, &transaction_id, operation_id)?;

        let mut journal = Vec::new();
        for (index, change) in plan.changes.iter().enumerate() {
            let result = self.commit_change(change, index, &originals, &mut journal);
            if let Err(error) = result {
                return match rollback(&journal) {
                    Ok(()) => Err(AgentDockError::TransactionRolledBack(error.to_string())),
                    Err(rollback_error) => Err(AgentDockError::RollbackFailed {
                        original: error.to_string(),
                        rollback: rollback_error.to_string(),
                    }),
                };
            }
        }

        if plan.kind == PlanKind::SkillRemove
            && let Ok(meta) = serde_json::from_value::<SkillRemovalPlanMeta>(plan.metadata.clone())
        {
            for target in meta.removals {
                let _ = remove_empty_directory_tree(&target.target_path);
            }
        }
        if plan.kind == PlanKind::BackupRestore {
            for change in &plan.changes {
                if change.action == FileAction::Delete {
                    cleanup_empty_parents(&change.path);
                }
            }
        }

        Ok(ExecutionResult {
            plan_id: plan.id.clone(),
            status: "completed".into(),
            changed_files: plan.changes.iter().map(|change| change.path.clone()).collect(),
            backup_ids: vec![backup.id.clone()],
            rolled_back: false,
            message: format!(
                "Committed {} file changes; backup {} created",
                plan.changes.len(),
                backup.id
            ),
        })
    }

    fn commit_change(
        &self,
        change: &PlannedChange,
        index: usize,
        originals: &HashMap<usize, Vec<u8>>,
        journal: &mut Vec<JournalEntry>,
    ) -> Result<()> {
        match change.action {
            FileAction::Create | FileAction::Modify => {
                let bytes = change.new_bytes.as_deref().ok_or_else(|| {
                    AgentDockError::InvalidInput(format!(
                        "change payload for {} is missing",
                        change.path.display()
                    ))
                })?;
                let parent = change.path.parent().ok_or_else(|| {
                    AgentDockError::InvalidInput(format!("{} has no parent directory", change.path.display()))
                })?;
                let created_dirs = create_missing_dirs(parent)?;
                if let Err(error) = write_atomic(&change.path, bytes, change.mode) {
                    remove_created_dirs(&created_dirs);
                    return Err(error);
                }
                let journal_entry = match change.action {
                    FileAction::Create => JournalEntry::Created {
                        path: change.path.clone(),
                        created_dirs,
                    },
                    FileAction::Modify => JournalEntry::Replaced {
                        path: change.path.clone(),
                        original_bytes: originals.get(&index).cloned().ok_or_else(|| {
                            AgentDockError::InvalidInput(format!(
                                "original bytes missing for {}",
                                change.path.display()
                            ))
                        })?,
                        mode: change.mode,
                    },
                    FileAction::Delete => unreachable!("handled below"),
                };
                journal.push(journal_entry);
                verify_hash(&change.path, change.new_hash.as_deref())?;
                Ok(())
            }
            FileAction::Delete => {
                std::fs::remove_file(&change.path)
                    .map_err(|e| AgentDockError::io_path("delete", &change.path, e))?;
                let original_bytes = originals.get(&index).cloned().ok_or_else(|| {
                    AgentDockError::InvalidInput(format!(
                        "original bytes missing for deletion of {}",
                        change.path.display()
                    ))
                })?;
                journal.push(JournalEntry::Deleted {
                    path: change.path.clone(),
                    original_bytes,
                    mode: change.mode,
                });
                match std::fs::symlink_metadata(&change.path) {
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                    Ok(_) => Err(AgentDockError::Conflict(format!(
                        "{} still exists after deletion",
                        change.path.display()
                    ))),
                    Err(error) => Err(AgentDockError::io_path("verify deletion", &change.path, error)),
                }
            }
        }
    }
}

fn preflight(plan: &OperationPlan) -> Result<HashMap<usize, Vec<u8>>> {
    let mut targets = HashSet::new();
    let mut originals = HashMap::new();
    for (index, change) in plan.changes.iter().enumerate() {
        if !change.path.is_absolute() {
            return Err(AgentDockError::InvalidInput(format!(
                "plan target must be absolute: {}",
                change.path.display()
            )));
        }
        if !targets.insert(change.path.clone()) {
            return Err(AgentDockError::InvalidInput(format!(
                "plan contains duplicate target {}",
                change.path.display()
            )));
        }
        let current = read_regular_file(&change.path)?;
        match change.action {
            FileAction::Create => {
                if current.is_some() {
                    return Err(AgentDockError::Conflict(format!(
                        "target was created after planning: {}",
                        change.path.display()
                    )));
                }
                let bytes = change.new_bytes.as_deref().ok_or_else(|| {
                    AgentDockError::InvalidInput(format!("missing bytes for {}", change.path.display()))
                })?;
                let expected = change.new_hash.as_deref().ok_or_else(|| {
                    AgentDockError::InvalidInput(format!("missing new hash for {}", change.path.display()))
                })?;
                if sha256_hex(bytes) != expected {
                    return Err(AgentDockError::InvalidInput(format!(
                        "planned payload hash mismatch for {}",
                        change.path.display()
                    )));
                }
            }
            FileAction::Modify => {
                let current = current.ok_or_else(|| {
                    AgentDockError::Conflict(format!(
                        "target disappeared after planning: {}",
                        change.path.display()
                    ))
                })?;
                let expected = change.original_hash.as_deref().ok_or_else(|| {
                    AgentDockError::InvalidInput(format!(
                        "missing original hash for {}",
                        change.path.display()
                    ))
                })?;
                if sha256_hex(&current) != expected {
                    return Err(AgentDockError::Conflict(format!(
                        "{} changed after planning; create a new plan",
                        change.path.display()
                    )));
                }
                let bytes = change.new_bytes.as_deref().ok_or_else(|| {
                    AgentDockError::InvalidInput(format!("missing bytes for {}", change.path.display()))
                })?;
                let new_expected = change.new_hash.as_deref().ok_or_else(|| {
                    AgentDockError::InvalidInput(format!("missing new hash for {}", change.path.display()))
                })?;
                if sha256_hex(bytes) != new_expected {
                    return Err(AgentDockError::InvalidInput(format!(
                        "planned payload hash mismatch for {}",
                        change.path.display()
                    )));
                }
                originals.insert(index, current);
            }
            FileAction::Delete => {
                let current = current.ok_or_else(|| {
                    AgentDockError::Conflict(format!(
                        "target disappeared after planning: {}",
                        change.path.display()
                    ))
                })?;
                let expected = change.original_hash.as_deref().ok_or_else(|| {
                    AgentDockError::InvalidInput(format!(
                        "missing original hash for {}",
                        change.path.display()
                    ))
                })?;
                if sha256_hex(&current) != expected {
                    return Err(AgentDockError::Conflict(format!(
                        "{} changed after planning; create a new plan",
                        change.path.display()
                    )));
                }
                originals.insert(index, current);
            }
        }
    }
    Ok(originals)
}

fn read_regular_file(path: &Path) -> Result<Option<Vec<u8>>> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(AgentDockError::Security(format!(
                    "refusing to modify a symbolic link target: {}",
                    path.display()
                )));
            }
            if metadata.is_dir() {
                return Err(AgentDockError::Conflict(format!(
                    "target is a directory, not a file: {}",
                    path.display()
                )));
            }
            read_original(path).map_err(|error| match error {
                AgentDockError::NotFound(_) => {
                    AgentDockError::Conflict(format!("target disappeared while reading: {}", path.display()))
                }
                other => other,
            })
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(AgentDockError::io_path("inspect", path, error)),
    }
}

fn write_atomic(path: &Path, bytes: &[u8], mode: Option<u32>) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| AgentDockError::InvalidInput(format!("{} has no parent directory", path.display())))?;
    std::fs::create_dir_all(parent).map_err(|e| AgentDockError::io_path("create directory", parent, e))?;
    let mut temp = Builder::new()
        .prefix(".agentdock-tmp-")
        .tempfile_in(parent)
        .map_err(|e| AgentDockError::io_path("create temporary file", parent, e))?;
    temp.write_all(bytes)
        .map_err(|e| AgentDockError::io_path("write temporary file", path, e))?;
    temp.as_file_mut()
        .sync_all()
        .map_err(|e| AgentDockError::io_path("flush temporary file", path, e))?;
    // Set permissions on the temp file before the atomic replace, so a chmod
    // failure cannot leave a replaced target without a journal entry.
    set_mode(temp.path(), mode)?;
    temp.persist(path)
        .map_err(|error| AgentDockError::io_path("commit file", path, error.error))?;
    Ok(())
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: Option<u32>) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    if let Some(mode) = mode {
        let mut permissions = std::fs::metadata(path)
            .map_err(|e| AgentDockError::io_path("inspect committed file", path, e))?
            .permissions();
        permissions.set_mode(mode & 0o7777);
        std::fs::set_permissions(path, permissions)
            .map_err(|e| AgentDockError::io_path("set file permissions", path, e))?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: Option<u32>) -> Result<()> {
    Ok(())
}

fn verify_hash(path: &Path, expected: Option<&str>) -> Result<()> {
    if let Some(expected) = expected {
        let bytes = std::fs::read(path).map_err(|e| AgentDockError::io_path("verify", path, e))?;
        if sha256_hex(&bytes) != expected {
            return Err(AgentDockError::Io {
                context: format!("verify {}", path.display()),
                message: "file content does not match the planned SHA-256 after write".into(),
            });
        }
    }
    Ok(())
}

fn create_missing_dirs(parent: &Path) -> Result<Vec<PathBuf>> {
    let mut missing = Vec::new();
    let mut cursor = Some(parent);
    while let Some(dir) = cursor {
        if dir.exists() {
            break;
        }
        missing.push(dir.to_path_buf());
        cursor = dir.parent();
    }
    std::fs::create_dir_all(parent).map_err(|e| AgentDockError::io_path("create directory", parent, e))?;
    Ok(missing)
}

fn remove_created_dirs(dirs: &[PathBuf]) {
    // Deepest-created directory was recorded first.
    for dir in dirs {
        let _ = std::fs::remove_dir(dir);
    }
}

fn rollback(journal: &[JournalEntry]) -> Result<()> {
    for entry in journal.iter().rev() {
        match entry {
            JournalEntry::Created { path, created_dirs } => {
                match std::fs::remove_file(path) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                    Err(error) => {
                        return Err(AgentDockError::io_path(
                            "rollback: remove created file",
                            path,
                            error,
                        ));
                    }
                }
                remove_created_dirs(created_dirs);
            }
            JournalEntry::Replaced {
                path,
                original_bytes,
                mode,
            } => {
                write_atomic(path, original_bytes, *mode)?;
                verify_hash(path, Some(&sha256_hex(original_bytes)))?;
            }
            JournalEntry::Deleted {
                path,
                original_bytes,
                mode,
            } => {
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| AgentDockError::io_path("rollback: recreate directory", parent, e))?;
                }
                write_atomic(path, original_bytes, *mode)?;
                verify_hash(path, Some(&sha256_hex(original_bytes)))?;
            }
        }
    }
    Ok(())
}

#[cfg(unix)]
fn unix_mode(metadata: &std::fs::Metadata) -> Option<u32> {
    use std::os::unix::fs::PermissionsExt;
    Some(metadata.permissions().mode() & 0o7777)
}

#[cfg(not(unix))]
fn unix_mode(_metadata: &std::fs::Metadata) -> Option<u32> {
    None
}

fn write_file_synced(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = File::create(path).map_err(|e| AgentDockError::io_path("create backup file", path, e))?;
    file.write_all(bytes)
        .map_err(|e| AgentDockError::io_path("write backup file", path, e))?;
    file.sync_all()
        .map_err(|e| AgentDockError::io_path("flush backup file", path, e))?;
    Ok(())
}

fn remove_empty_directory_tree(root: &Path) -> Result<()> {
    if !root.is_dir() {
        return Ok(());
    }
    let mut dirs = Vec::new();
    for entry in WalkDir::new(root).follow_links(false).min_depth(1) {
        let entry = entry.map_err(|error| AgentDockError::Io {
            context: format!("walk {}", root.display()),
            message: error.to_string(),
        })?;
        if entry.file_type().is_dir() {
            dirs.push(entry.path().to_path_buf());
        }
    }
    dirs.sort_by_key(|path| std::cmp::Reverse(path.components().count()));
    for dir in dirs {
        let _ = std::fs::remove_dir(dir);
    }
    let _ = std::fs::remove_dir(root);
    Ok(())
}

/// After a restore removes files that a previous transaction created, remove
/// empty skill folders up to a known agent root. Protected directory names are
/// never removed, so restoring a created config file cannot delete `~/.codex`
/// or a shared `skills` root.
fn cleanup_empty_parents(file_path: &Path) {
    const PROTECTED: &[&str] = &[
        "skills", ".claude", ".cursor", ".codex", ".agents", ".config", "library", "backups",
    ];
    let mut current = file_path.parent();
    while let Some(directory) = current {
        let Some(name) = directory.file_name().and_then(|name| name.to_str()) else {
            break;
        };
        if PROTECTED.contains(&name) {
            break;
        }
        if std::fs::remove_dir(directory).is_err() {
            break;
        }
        current = directory.parent();
    }
}

fn plan_kind_label(kind: PlanKind) -> &'static str {
    match kind {
        PlanKind::SkillInstall => "skill_install",
        PlanKind::SkillRemove => "skill_remove",
        PlanKind::McpChange => "mcp_change",
        PlanKind::BackupRestore => "backup_restore",
        PlanKind::Generic => "generic",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use agentdock_core::plan::{OperationPlan, PlanKind, plan_file_write};

    fn setup() -> (tempfile::TempDir, BackupStore, TransactionEngine) {
        let tmp = tempfile::tempdir().expect("tempdir");
        let paths = AppPaths::from_home(tmp.path().join("app-home")).expect("paths");
        paths.ensure().expect("ensure");
        let db = Database::open(&paths.db_path).expect("db");
        let backups = BackupStore::new(paths, db);
        let engine = backups.transaction_engine();
        (tmp, backups, engine)
    }

    #[test]
    fn creates_file_and_restore_removes_it() {
        let (tmp, backups, engine) = setup();
        let target = tmp.path().join("workspace").join("new.txt");
        let change = plan_file_write(&target, b"hello\n".to_vec(), false).expect("plan");
        let plan = OperationPlan::new(
            PlanKind::SkillInstall,
            "create",
            vec!["codex".into()],
            vec![change],
        );
        let result = engine.execute(&plan, None).expect("execute");
        assert!(!result.rolled_back);
        assert!(target.is_file());
        assert_eq!(result.backup_ids.len(), 1);
        let backup_id = result.backup_ids[0].clone();
        let restore = backups.plan_restore(&backup_id).expect("restore plan");
        assert_eq!(restore.changes.len(), 1);
        assert_eq!(restore.changes[0].action, FileAction::Delete);
        engine.execute(&restore, None).expect("restore");
        assert!(!target.exists());
    }

    #[test]
    fn modifies_file_and_restore_recovers_original() {
        let (tmp, backups, engine) = setup();
        let target = tmp.path().join("config.json");
        std::fs::write(&target, b"{\"old\":true}\n").expect("write");
        let change = plan_file_write(&target, b"{\"new\":true}\n".to_vec(), true).expect("plan");
        let plan = OperationPlan::new(PlanKind::McpChange, "modify", vec!["codex".into()], vec![change]);
        let result = engine.execute(&plan, None).expect("execute");
        assert_eq!(std::fs::read(&target).expect("read"), b"{\"new\":true}\n");
        let restore = backups.plan_restore(&result.backup_ids[0]).expect("restore plan");
        engine.execute(&restore, None).expect("restore");
        assert_eq!(std::fs::read(&target).expect("read"), b"{\"old\":true}\n");
    }

    #[test]
    fn concurrent_modification_rejects_execute_before_writing() {
        let (tmp, backups, engine) = setup();
        let target = tmp.path().join("config.txt");
        std::fs::write(&target, b"old").expect("write");
        let change = plan_file_write(&target, b"new".to_vec(), true).expect("plan");
        let plan = OperationPlan::new(PlanKind::McpChange, "modify", vec![], vec![change]);
        std::fs::write(&target, b"someone else wrote this").expect("external write");
        let result = engine.execute(&plan, None);
        assert!(matches!(result, Err(AgentDockError::Conflict(_))));
        assert_eq!(std::fs::read(&target).expect("read"), b"someone else wrote this");
        assert!(backups.list_backups().expect("list").is_empty());
    }

    #[test]
    fn failure_mid_plan_rolls_back_earlier_creates() {
        let (tmp, _backups, engine) = setup();
        let first = tmp.path().join("first.txt");
        let blocker = tmp.path().join("blocker");
        std::fs::create_dir_all(&blocker).expect("blocker directory");
        let second = blocker.join("child.txt");
        let first_change = plan_file_write(&first, b"created".to_vec(), false).expect("plan 1");
        // plan_file_write succeeds because the parent exists and the target does
        // not. Replacing the parent directory with a file after planning makes
        // the second commit fail while the first file has already been created.
        let second_change = plan_file_write(&second, b"child".to_vec(), false).expect("plan 2");
        std::fs::remove_dir(&blocker).expect("remove blocker directory");
        std::fs::write(&blocker, b"i am a file").expect("blocker");
        let plan = OperationPlan::new(
            PlanKind::Generic,
            "partial failure",
            vec![],
            vec![first_change, second_change],
        );
        let result = engine.execute(&plan, None);
        assert!(matches!(result, Err(AgentDockError::TransactionRolledBack(_))));
        assert!(!first.exists(), "earlier created file must be rolled back");
        assert_eq!(std::fs::read(&blocker).expect("read"), b"i am a file");
    }

    #[test]
    fn duplicate_target_is_rejected_before_backup() {
        let (tmp, backups, engine) = setup();
        let target = tmp.path().join("dup.txt");
        let first = plan_file_write(&target, b"one".to_vec(), false).expect("plan 1");
        let second = plan_file_write(&target, b"two".to_vec(), false).expect("plan 2");
        let plan = OperationPlan::new(PlanKind::Generic, "dup", vec![], vec![first, second]);
        let result = engine.execute(&plan, None);
        assert!(matches!(result, Err(AgentDockError::InvalidInput(_))));
        assert!(!target.exists());
        assert!(backups.list_backups().expect("list").is_empty());
    }
}
