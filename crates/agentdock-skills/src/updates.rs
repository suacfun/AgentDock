//! Read-only comparison of managed copies, the content-addressed library,
//! and (only when selected) a local candidate. Never follow a stored URL.
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use agentdock_adapters::AgentRegistry;
use agentdock_core::models::{Scope, SkillInstallationView};
use agentdock_core::paths::AppPaths;
use agentdock_core::skill::{
    DirectoryDigest, digest_skill_directory, is_link, parse_skill_dir, validate_skill_name,
};
use agentdock_core::{AgentDockError, Result};
use chrono::{DateTime, Utc};
use serde::Serialize;

const FILE_PREVIEW: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CopyStatus {
    Matches,
    Modified,
    Missing,
    Unreadable,
    Unsafe,
    Unverified,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyReport {
    pub checked_at: DateTime<Utc>,
    pub candidate: Option<Candidate>,
    pub copies: Vec<CopyCheck>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub name: String,
    pub version: Option<String>,
    pub content_hash: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyCheck {
    pub id: String,
    pub name: String,
    pub agent_id: String,
    pub scope: Scope,
    pub target: PathBuf,
    pub version: Option<String>,
    pub installed_at: Option<DateTime<Utc>>,
    pub recorded_hash: Option<String>,
    pub current_hash: Option<String>,
    pub status: CopyStatus,
    pub library_status: CopyStatus,
    /// Verified library -> current installation. Unavailable if the reference
    /// no longer matches the receipt or the current copy cannot be read.
    pub local_changes: Option<FileChanges>,
    /// Current installation -> user-selected folder. A difference says
    /// nothing about upstream ordering, authenticity or safety.
    pub candidate_changes: Option<FileChanges>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileChanges {
    pub added: usize,
    pub changed: usize,
    pub removed: usize,
    pub files: Vec<FileChange>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    pub path: String,
    pub kind: FileChangeKind,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FileChangeKind {
    Added,
    Changed,
    Removed,
}

fn changes(from: &DirectoryDigest, to: &DirectoryDigest) -> FileChanges {
    let mut report = FileChanges::default();
    if from.content_hash == to.content_hash {
        return report;
    }
    let mut files = BTreeMap::new();
    for f in &from.files {
        files.insert(&f.relative_path, (Some(&f.sha256), None));
    }
    for f in &to.files {
        files.entry(&f.relative_path).or_default().1 = Some(&f.sha256);
    }
    for (path, (before, after)) in files {
        let kind = match (before, after) {
            (None, Some(_)) => {
                report.added += 1;
                FileChangeKind::Added
            }
            (Some(_), None) => {
                report.removed += 1;
                FileChangeKind::Removed
            }
            _ if before != after => {
                report.changed += 1;
                FileChangeKind::Changed
            }
            _ => continue,
        };
        if report.files.len() < FILE_PREVIEW {
            report.files.push(FileChange {
                path: path.clone(),
                kind,
            });
        }
    }
    report
}

type Snapshot = std::result::Result<DirectoryDigest, CopyStatus>;

/// Inspect parents first. A junction in the middle of a managed path must
/// not turn a stale receipt into a request to scan an unrelated directory.
fn local_directory(path: &Path) -> std::result::Result<(), CopyStatus> {
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(CopyStatus::Unsafe);
    }
    #[cfg(windows)]
    if !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(
        p.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)))
    {
        return Err(CopyStatus::Unsafe);
    }
    for part in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        match std::fs::symlink_metadata(part) {
            Ok(meta) if is_link(&meta) || !meta.is_dir() => return Err(CopyStatus::Unsafe),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(CopyStatus::Missing),
            Err(_) => return Err(CopyStatus::Unreadable),
        }
    }
    Ok(())
}

fn snapshot(path: &Path) -> Snapshot {
    local_directory(path)?;
    digest_skill_directory(path).map_err(|error| match error {
        AgentDockError::Security(_) => CopyStatus::Unsafe,
        _ => CopyStatus::Unreadable,
    })
}

fn status(snapshot: &Snapshot, hash: &str) -> CopyStatus {
    match snapshot {
        Ok(digest) if digest.content_hash == hash => CopyStatus::Matches,
        Ok(_) => CopyStatus::Modified,
        Err(status) => *status,
    }
}

fn candidate(path: &Path) -> Result<(Candidate, DirectoryDigest)> {
    local_directory(path).map_err(|_| {
        AgentDockError::InvalidInput(
            "select an existing local skill directory without links, junctions or parent references".into(),
        )
    })?;
    // Require a regular SKILL.md before walking a user-selected directory.
    let parsed = parse_skill_dir(path)?;
    if !parsed.valid || validate_skill_name(&parsed.metadata.name).is_err() {
        return Err(AgentDockError::InvalidInput(
            "select a valid skill with a named SKILL.md".into(),
        ));
    }
    let digest = digest_skill_directory(path)?;
    Ok((
        Candidate {
            name: parsed.metadata.name,
            version: parsed.metadata.version,
            content_hash: digest.content_hash.clone(),
        },
        digest,
    ))
}

pub(crate) fn check(
    paths: &AppPaths,
    mut receipts: Vec<SkillInstallationView>,
    registry: &AgentRegistry,
    workspace: Option<&Path>,
    source: Option<&Path>,
) -> Result<CopyReport> {
    let selected = source.map(candidate).transpose()?;
    let mut copies = Vec::new();
    receipts.retain(|receipt| {
        receipt.management_mode == "managed_copy"
            && (receipt.scope == Scope::Global
                || (receipt.scope == Scope::Project
                    && workspace.is_some()
                    && workspace == receipt.workspace.as_deref()))
            && selected
                .as_ref()
                .is_none_or(|(source, _)| source.name == receipt.name)
    });
    // Group by hash to avoid hashing the same library version for each agent.
    // Keep just one reference digest in memory at a time.
    receipts.sort_by(|a, b| a.content_hash.cmp(&b.content_hash));
    let mut last_hash = String::new();
    let mut library = Err(CopyStatus::Unverified);
    for receipt in receipts {
        let hash = receipt.content_hash.as_deref().unwrap_or_default();
        let known = hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
            && validate_skill_name(&receipt.name).is_ok();
        let approved = known
            && registry
                .get(&receipt.agent_id)
                .and_then(|adapter| adapter.discover_skill_locations(workspace))
                .is_ok_and(|roots| {
                    roots.iter().any(|root| {
                        root.install_target
                            && root.scope == receipt.scope
                            && root.path.join(&receipt.name) == receipt.target_path
                    })
                });
        if approved && last_hash != hash {
            library = snapshot(&paths.library_skill_dir(hash));
            last_hash = hash.to_owned();
        }
        let current = if approved {
            snapshot(&receipt.target_path)
        } else {
            Err(CopyStatus::Unverified)
        };
        let library_status = if approved {
            status(&library, hash)
        } else {
            CopyStatus::Unverified
        };
        let local_changes = current.as_ref().ok().and_then(|now| {
            library
                .as_ref()
                .ok()
                .filter(|_| library_status == CopyStatus::Matches)
                .map(|baseline| changes(baseline, now))
        });
        let candidate_changes = current
            .as_ref()
            .ok()
            .and_then(|now| selected.as_ref().map(|(_, digest)| changes(now, digest)));
        copies.push(CopyCheck {
            status: status(&current, hash),
            current_hash: current.ok().map(|d| d.content_hash),
            recorded_hash: receipt.content_hash.filter(|_| known),
            name: receipt.name,
            agent_id: receipt.agent_id,
            id: receipt.id,
            scope: receipt.scope,
            version: receipt.version_label,
            target: receipt.target_path,
            installed_at: receipt.installed_at,
            library_status,
            local_changes,
            candidate_changes,
        });
    }
    copies.sort_by(|a, b| (&a.name, &a.agent_id).cmp(&(&b.name, &b.agent_id)));
    Ok(CopyReport {
        checked_at: Utc::now(),
        candidate: selected.map(|(info, _)| info),
        copies,
    })
}
