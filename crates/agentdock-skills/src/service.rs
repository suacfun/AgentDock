use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agentdock_adapters::{AdapterEnvironment, AgentRegistry};
use agentdock_backup::BackupStore;
use agentdock_core::adapter::{SkillInstallRequest, SkillRemoveRequest};
use agentdock_core::models::{
    FindingSeverity, InstalledSkill, ScanReport, Scope, SkillInstallPlanMeta, SkillInstallationView,
    SkillRemovalPlanMeta, SkillRemovalPlanTarget, SkillSummary,
};
use agentdock_core::paths::AppPaths;
use agentdock_core::plan::{ExecutionResult, OperationPlan, PlanKind, sha256_hex};
use agentdock_core::plan_store::PlanStore;
use agentdock_core::skill::{digest_skill_directory, parse_skill_dir, scan_skill_root};
use agentdock_core::{AgentDockError, Result};
use agentdock_security::scan_directory;
use agentdock_storage::Database;
use reqwest::blocking::Client;
use serde_json::Value;
use uuid::Uuid;
use walkdir::WalkDir;

use crate::source::{
    candidate_from_dir, cleanup_old_staging, extract_zip_to_staging, find_skill_directories,
    ignored_dir_name, parse_github_source, prepare_github_source,
};
use crate::types::{
    CandidateRecord, InspectionRecord, SkillDistributionRequest, SkillInstallPlanRequest,
    SkillRemovePlanRequest, SkillScanRequest, SkillSourceInput, SourceInspection,
};

#[derive(Clone)]
pub struct SkillService {
    paths: AppPaths,
    db: Database,
    backups: BackupStore,
    plans: PlanStore,
    inspections: Arc<Mutex<HashMap<String, InspectionRecord>>>,
    network_timeout_secs: u64,
}

impl SkillService {
    pub fn new(
        paths: AppPaths,
        db: Database,
        backups: BackupStore,
        plans: PlanStore,
        network_timeout_secs: u64,
    ) -> Result<Self> {
        paths.ensure()?;
        cleanup_old_staging(&paths.staging_dir);
        Ok(Self {
            paths,
            db,
            backups,
            plans,
            inspections: Arc::new(Mutex::new(HashMap::new())),
            network_timeout_secs: network_timeout_secs.max(1),
        })
    }

    fn http_client(&self) -> Result<Client> {
        Client::builder()
            .timeout(Duration::from_secs(self.network_timeout_secs))
            .connect_timeout(Duration::from_secs(15))
            .user_agent(format!("AgentDock/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|error| AgentDockError::Network(format!("could not initialize HTTP client: {error}")))
    }

    pub fn inspections(&self) -> Arc<Mutex<HashMap<String, InspectionRecord>>> {
        self.inspections.clone()
    }

    pub fn paths(&self) -> &AppPaths {
        &self.paths
    }

    pub fn plans(&self) -> &PlanStore {
        &self.plans
    }

    // ---- source inspection ---------------------------------------------

    pub fn inspect_source(&self, input: SkillSourceInput) -> Result<SourceInspection> {
        let inspection_id = Uuid::new_v4().to_string();
        let staging_dir = self.paths.staging_dir.join(&inspection_id);

        let (source_kind, source_display, source_url, source_path, git_ref, commit_sha, base_dir, staging) =
            match input {
                SkillSourceInput::Local { path } => {
                    if path.trim().is_empty() {
                        return Err(AgentDockError::InvalidInput("local source path is empty".into()));
                    }
                    let canonical = PathBuf::from(path.trim()).canonicalize().map_err(|e| {
                        AgentDockError::io_path("resolve local source", Path::new(path.trim()), e)
                    })?;
                    if !canonical.is_dir() {
                        return Err(AgentDockError::InvalidInput(format!(
                            "local source is not a directory: {}",
                            canonical.display()
                        )));
                    }
                    (
                        "local".to_string(),
                        canonical.display().to_string(),
                        None,
                        Some(canonical.display().to_string()),
                        None,
                        None,
                        canonical,
                        None,
                    )
                }
                SkillSourceInput::Zip { path } => {
                    if path.trim().is_empty() {
                        return Err(AgentDockError::InvalidInput("ZIP source path is empty".into()));
                    }
                    let canonical = PathBuf::from(path.trim())
                        .canonicalize()
                        .map_err(|e| AgentDockError::io_path("resolve ZIP", Path::new(path.trim()), e))?;
                    if !canonical.is_file() {
                        return Err(AgentDockError::InvalidInput(format!(
                            "ZIP source is not a file: {}",
                            canonical.display()
                        )));
                    }
                    let base = match extract_zip_to_staging(&canonical, &staging_dir) {
                        Ok(base) => base,
                        Err(error) => {
                            let _ = std::fs::remove_dir_all(&staging_dir);
                            return Err(error);
                        }
                    };
                    (
                        "zip".to_string(),
                        canonical.display().to_string(),
                        None,
                        Some(canonical.display().to_string()),
                        None,
                        None,
                        base,
                        Some(staging_dir.clone()),
                    )
                }
                SkillSourceInput::GitHub { url, git_ref, subdir } => {
                    let parsed = parse_github_source(&url, git_ref.as_deref(), subdir.as_deref())?;
                    let client = self.http_client()?;
                    let prepared = match prepare_github_source(&client, &parsed, &staging_dir) {
                        Ok(prepared) => prepared,
                        Err(error) => {
                            let _ = std::fs::remove_dir_all(&staging_dir);
                            return Err(error);
                        }
                    };
                    (
                        "github".to_string(),
                        format!("{}/{} @ {}", parsed.owner, parsed.repo, prepared.git_ref),
                        Some(prepared.source_url.clone()),
                        None,
                        Some(prepared.git_ref.clone()),
                        Some(prepared.commit_sha.clone()),
                        prepared.base_dir,
                        Some(staging_dir.clone()),
                    )
                }
            };

        let skill_dirs = match find_skill_directories(&base_dir) {
            Ok(dirs) => dirs,
            Err(error) => {
                if let Some(staging) = &staging {
                    let _ = std::fs::remove_dir_all(staging);
                }
                return Err(error);
            }
        };
        let mut warnings = Vec::new();
        if skill_dirs.is_empty() {
            warnings.push("No SKILL.md was found in the selected source.".into());
        }
        if source_kind == "github"
            && let Some(commit) = &commit_sha
        {
            warnings.push(format!("Repository resolved at commit {commit}"));
        }
        let candidates: Vec<CandidateRecord> = skill_dirs
            .iter()
            .take(200)
            .map(|directory| candidate_from_dir(directory, &base_dir, commit_sha.as_deref()))
            .collect();
        if skill_dirs.len() > candidates.len() {
            warnings.push(format!(
                "{} skill directories were found; only the first {} are shown",
                skill_dirs.len(),
                candidates.len()
            ));
        }
        let public_candidates = candidates
            .iter()
            .map(|candidate| candidate.public.clone())
            .collect();
        let public = SourceInspection {
            inspection_id: inspection_id.clone(),
            source_kind: source_kind.clone(),
            source_display: source_display.clone(),
            source_url: source_url.clone(),
            source_path: source_path.clone(),
            git_ref: git_ref.clone(),
            commit_sha: commit_sha.clone(),
            candidates: public_candidates,
            warnings: warnings.clone(),
        };
        let record = InspectionRecord {
            id: inspection_id,
            source_kind,
            source_display,
            source_url,
            source_path,
            git_ref,
            commit_sha,
            staging_dir: staging,
            candidates,
        };
        let mut guard = self
            .inspections
            .lock()
            .map_err(|_| AgentDockError::Internal("inspection store lock was poisoned".into()))?;
        guard.insert(public.inspection_id.clone(), record);
        Ok(public)
    }

    fn get_inspection(&self, id: &str) -> Result<InspectionRecord> {
        let guard = self
            .inspections
            .lock()
            .map_err(|_| AgentDockError::Internal("inspection store lock was poisoned".into()))?;
        guard.get(id).cloned().ok_or_else(|| {
            AgentDockError::NotFound(format!(
                "skill inspection '{id}' not found; inspect the source again"
            ))
        })
    }

    // ---- library --------------------------------------------------------

    pub fn library_skill_path(&self, content_hash: &str) -> PathBuf {
        self.paths.library_skill_dir(content_hash)
    }

    fn import_to_library(&self, source: &Path, content_hash: &str) -> Result<PathBuf> {
        if content_hash.len() < 16 || !content_hash.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(AgentDockError::InvalidInput("invalid skill content hash".into()));
        }
        let target = self.paths.library_skill_dir(content_hash);
        if target.exists() {
            let digest = digest_skill_directory(&target)?;
            if digest.content_hash != content_hash {
                return Err(AgentDockError::Security(format!(
                    "library copy {} no longer matches its content hash; remove it and re-import",
                    target.display()
                )));
            }
            return Ok(target);
        }
        std::fs::create_dir_all(&self.paths.library_dir)
            .map_err(|e| AgentDockError::io_path("create skill library", &self.paths.library_dir, e))?;
        let temp = self.paths.library_dir.join(format!(".import-{}", Uuid::new_v4()));
        let result = (|| -> Result<()> {
            copy_skill_tree(source, &temp)?;
            let digest = digest_skill_directory(&temp)?;
            if digest.content_hash != content_hash {
                return Err(AgentDockError::Security(
                    "source skill changed while it was being imported into the library".into(),
                ));
            }
            match std::fs::rename(&temp, &target) {
                Ok(()) => Ok(()),
                Err(error) => {
                    if target.is_dir() {
                        let existing = digest_skill_directory(&target)?;
                        if existing.content_hash == content_hash {
                            let _ = std::fs::remove_dir_all(&temp);
                            return Ok(());
                        }
                    }
                    Err(AgentDockError::io_path(
                        "commit skill library copy",
                        &target,
                        error,
                    ))
                }
            }
        })();
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&temp);
        }
        result?;
        Ok(target)
    }

    // ---- install planning ----------------------------------------------

    pub fn plan_install(
        &self,
        registry: &AgentRegistry,
        request: SkillInstallPlanRequest,
    ) -> Result<Vec<OperationPlan>> {
        if request.agent_ids.is_empty() {
            return Err(AgentDockError::InvalidInput(
                "select at least one target agent".into(),
            ));
        }
        if request.candidate_ids.is_empty() {
            return Err(AgentDockError::InvalidInput(
                "select at least one skill candidate".into(),
            ));
        }
        if request.scope == Scope::Project && request.workspace.is_none() {
            return Err(AgentDockError::InvalidInput(
                "project scope requires a workspace directory".into(),
            ));
        }
        let inspection = self.get_inspection(&request.inspection_id)?;

        let mut agent_ids = Vec::new();
        for agent_id in &request.agent_ids {
            if !agent_ids.contains(agent_id) {
                agent_ids.push(agent_id.clone());
            }
        }
        let mut candidate_ids = Vec::new();
        for candidate_id in &request.candidate_ids {
            if !candidate_ids.contains(candidate_id) {
                candidate_ids.push(candidate_id.clone());
            }
        }

        let mut plans = Vec::new();
        for candidate_id in candidate_ids {
            let candidate = inspection
                .candidates
                .iter()
                .find(|candidate| candidate.public.id == candidate_id)
                .ok_or_else(|| {
                    AgentDockError::NotFound(format!("skill candidate '{candidate_id}' not found"))
                })?;
            if !candidate.public.valid {
                return Err(AgentDockError::InvalidInput(format!(
                    "skill '{}' is not valid: {}",
                    candidate.public.name,
                    candidate.public.warnings.join("; ")
                )));
            }
            let parsed = parse_skill_dir(&candidate.directory)?;
            if !parsed.valid {
                return Err(AgentDockError::InvalidInput(format!(
                    "skill '{}' failed metadata validation: {}",
                    candidate.public.name,
                    parsed.warnings.join("; ")
                )));
            }
            let metadata = parsed.metadata;
            agentdock_core::skill::validate_skill_name(&metadata.name)
                .map_err(AgentDockError::InvalidInput)?;
            let digest = digest_skill_directory(&candidate.directory)?;
            let content_hash = digest.content_hash;
            let version_label = candidate.public.version_label.clone().or_else(|| {
                inspection
                    .commit_sha
                    .as_ref()
                    .map(|sha| format!("commit {}", short_sha(sha)))
            });

            let report = scan_directory(&candidate.directory, &metadata.name)?;
            self.db.replace_security_scan(&content_hash, "skill", &report)?;
            if report.blocked {
                return Err(AgentDockError::Security(format!(
                    "installation blocked: '{}' contains a critical path/archive finding; see Security for evidence",
                    metadata.name
                )));
            }

            let library_dir = self.import_to_library(&candidate.directory, &content_hash)?;
            let mut changes = Vec::new();
            let mut warnings = report
                .limitations
                .iter()
                .map(|limitation| format!("Security scan limitation: {limitation}"))
                .collect::<Vec<_>>();
            let mut installs = Vec::new();
            let mut target_agents = Vec::new();

            for agent_id in &agent_ids {
                let adapter = registry.get(agent_id)?;
                let caps = adapter.capabilities();
                let supported = match request.scope {
                    Scope::Global => caps.global_skills,
                    Scope::Project => caps.project_skills,
                    Scope::Local => false,
                };
                if !supported {
                    return Err(AgentDockError::Unsupported(format!(
                        "{} does not support {} skill installation",
                        adapter.display_name(),
                        request.scope.as_str()
                    )));
                }
                let adapter_plan = adapter.plan_skill_install(SkillInstallRequest {
                    skill_name: metadata.name.clone(),
                    source_dir: library_dir.clone(),
                    content_hash: content_hash.clone(),
                    version_label: version_label.clone(),
                    scope: request.scope,
                    workspace: request.workspace.clone(),
                    overwrite: request.overwrite,
                })?;
                let adapter_meta: SkillInstallPlanMeta =
                    serde_json::from_value(adapter_plan.metadata.clone()).map_err(|error| {
                        AgentDockError::Internal(format!(
                            "adapter {} returned invalid install metadata: {error}",
                            agent_id
                        ))
                    })?;
                installs.extend(adapter_meta.installs);
                changes.extend(adapter_plan.changes);
                warnings.extend(adapter_plan.warnings);
                if !target_agents.contains(agent_id) {
                    target_agents.push(agent_id.clone());
                }
            }

            let mut plan = OperationPlan::new(
                PlanKind::SkillInstall,
                format!(
                    "Install '{}' for {} agent{} ({})",
                    metadata.name,
                    target_agents.len(),
                    if target_agents.len() == 1 { "" } else { "s" },
                    request.scope.as_str()
                ),
                target_agents,
                changes,
            );
            plan.warnings = warnings;
            plan.security_report = Some(report);
            let mut meta_value = serde_json::to_value(SkillInstallPlanMeta {
                skill_name: metadata.name.clone(),
                content_hash,
                version_label: version_label.clone(),
                installs,
            })
            .map_err(|error| AgentDockError::Internal(format!("serialize install metadata: {error}")))?;
            if let Value::Object(object) = &mut meta_value {
                object.insert("description".into(), Value::String(metadata.description.clone()));
                object.insert("sourceType".into(), Value::String(inspection.source_kind.clone()));
                object.insert(
                    "sourceUrl".into(),
                    inspection
                        .source_url
                        .clone()
                        .map(Value::String)
                        .unwrap_or(Value::Null),
                );
                object.insert(
                    "sourcePath".into(),
                    inspection
                        .source_path
                        .clone()
                        .map(Value::String)
                        .unwrap_or(Value::Null),
                );
                object.insert(
                    "candidatePath".into(),
                    Value::String(candidate.public.relative_path.clone()),
                );
                object.insert(
                    "sourceDisplay".into(),
                    Value::String(inspection.source_display.clone()),
                );
            }
            plan.metadata = meta_value;
            self.plans.insert(plan.clone());
            plans.push(plan);
        }
        Ok(plans)
    }

    /// Plan distribution of an already-imported library skill to additional
    /// agents without downloading or inspecting a source again.
    pub fn plan_distribute(
        &self,
        registry: &AgentRegistry,
        request: SkillDistributionRequest,
    ) -> Result<OperationPlan> {
        if request.agent_ids.is_empty() {
            return Err(AgentDockError::InvalidInput(
                "select at least one target agent".into(),
            ));
        }
        if request.scope == Scope::Project && request.workspace.is_none() {
            return Err(AgentDockError::InvalidInput(
                "project scope requires a workspace directory".into(),
            ));
        }
        let library_dir = self.paths.library_skill_dir(&request.content_hash);
        if !library_dir.is_dir() {
            return Err(AgentDockError::NotFound(format!(
                "no library copy exists for content hash '{}'; import the skill first",
                request.content_hash
            )));
        }
        let digest = digest_skill_directory(&library_dir)?;
        if digest.content_hash != request.content_hash {
            return Err(AgentDockError::Security(
                "library copy no longer matches its content hash; re-import the skill".into(),
            ));
        }
        let parsed = parse_skill_dir(&library_dir)?;
        if !parsed.valid || parsed.metadata.name != request.skill_name {
            return Err(AgentDockError::InvalidInput(
                "library skill metadata does not match the requested skill".into(),
            ));
        }
        let report = scan_directory(&library_dir, &parsed.metadata.name)?;
        self.db
            .replace_security_scan(&request.content_hash, "skill", &report)?;
        if report.blocked {
            return Err(AgentDockError::Security(format!(
                "distribution blocked: library copy of '{}' has a critical finding",
                request.skill_name
            )));
        }

        let mut changes = Vec::new();
        let mut warnings = report
            .limitations
            .iter()
            .map(|limitation| format!("Security scan limitation: {limitation}"))
            .collect::<Vec<_>>();
        let mut installs = Vec::new();
        let mut target_agents = Vec::new();
        let mut seen_agents = HashSet::new();
        for agent_id in &request.agent_ids {
            if !seen_agents.insert(agent_id.clone()) {
                continue;
            }
            let adapter = registry.get(agent_id)?;
            let caps = adapter.capabilities();
            let supported = match request.scope {
                Scope::Global => caps.global_skills,
                Scope::Project => caps.project_skills,
                Scope::Local => false,
            };
            if !supported {
                return Err(AgentDockError::Unsupported(format!(
                    "{} does not support {} skill installation",
                    adapter.display_name(),
                    request.scope.as_str()
                )));
            }
            let adapter_plan = adapter.plan_skill_install(SkillInstallRequest {
                skill_name: parsed.metadata.name.clone(),
                source_dir: library_dir.clone(),
                content_hash: request.content_hash.clone(),
                version_label: parsed.metadata.version.clone(),
                scope: request.scope,
                workspace: request.workspace.clone(),
                overwrite: request.overwrite,
            })?;
            let adapter_meta: SkillInstallPlanMeta = serde_json::from_value(adapter_plan.metadata.clone())
                .map_err(|error| {
                    AgentDockError::Internal(format!(
                        "adapter {} returned invalid install metadata: {error}",
                        agent_id
                    ))
                })?;
            installs.extend(adapter_meta.installs);
            changes.extend(adapter_plan.changes);
            warnings.extend(adapter_plan.warnings);
            target_agents.push(agent_id.clone());
        }

        let mut plan = OperationPlan::new(
            PlanKind::SkillInstall,
            format!(
                "Distribute '{}' from the library to {} agent{} ({})",
                parsed.metadata.name,
                target_agents.len(),
                if target_agents.len() == 1 { "" } else { "s" },
                request.scope.as_str()
            ),
            target_agents,
            changes,
        );
        plan.warnings = warnings;
        plan.security_report = Some(report);
        let mut meta_value = serde_json::to_value(SkillInstallPlanMeta {
            skill_name: parsed.metadata.name.clone(),
            content_hash: request.content_hash.clone(),
            version_label: parsed.metadata.version.clone(),
            installs,
        })
        .map_err(|error| AgentDockError::Internal(format!("serialize install metadata: {error}")))?;
        if let Value::Object(object) = &mut meta_value {
            object.insert(
                "description".into(),
                Value::String(parsed.metadata.description.clone()),
            );
            object.insert("sourceType".into(), Value::String("library".into()));
            object.insert("sourceUrl".into(), Value::Null);
            object.insert(
                "sourcePath".into(),
                Value::String(library_dir.to_string_lossy().to_string()),
            );
            object.insert(
                "sourceDisplay".into(),
                Value::String("AgentDock skill library".into()),
            );
        }
        plan.metadata = meta_value;
        self.plans.insert(plan.clone());
        Ok(plan)
    }

    // ---- execution ------------------------------------------------------

    pub fn execute_install_plan(&self, plan: OperationPlan) -> Result<ExecutionResult> {
        if plan.kind != PlanKind::SkillInstall {
            return Err(AgentDockError::InvalidInput(
                "execute_install_plan received a non-install plan".into(),
            ));
        }
        let meta: SkillInstallPlanMeta = serde_json::from_value(plan.metadata.clone()).map_err(|error| {
            AgentDockError::InvalidInput(format!("invalid install plan metadata: {error}"))
        })?;
        let description = plan
            .metadata
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let source_type = plan
            .metadata
            .get("sourceType")
            .and_then(Value::as_str)
            .unwrap_or("local")
            .to_string();
        let source_url = plan
            .metadata
            .get("sourceUrl")
            .and_then(Value::as_str)
            .map(str::to_string);
        let source_path = plan
            .metadata
            .get("sourcePath")
            .and_then(Value::as_str)
            .map(str::to_string);

        let operation = self.db.begin_operation("skill_install", &plan.summary)?;
        let engine = self.backups.transaction_engine();
        let result = match engine.execute(&plan, Some(&operation.id)) {
            Ok(result) => result,
            Err(error) => {
                let _ = self.db.finish_operation(
                    &operation.id,
                    operation_status_for_error(&error),
                    Some(error.code()),
                    Some(&error.to_string()),
                    None,
                    Some(0),
                    Some(plan.changes.len() as u64),
                );
                return Err(error);
            }
        };
        if let Err(error) = self.db.record_skill_installs(
            &meta,
            &description,
            &source_type,
            source_url.as_deref(),
            source_path.as_deref(),
        ) {
            // File changes already committed. Compensate by restoring the
            // automatic backup so filesystem and database agree.
            if let Some(backup_id) = result.backup_ids.first()
                && let Ok(restore) = self.backups.plan_restore(backup_id)
            {
                match engine.execute(&restore, None) {
                    Ok(_) => {
                        let _ = self.backups.mark_restore_status(backup_id, "rolled_back");
                        let message = error.to_string();
                        let _ = self.db.finish_operation(
                            &operation.id,
                            "rolled_back",
                            Some("database_error"),
                            Some(&message),
                            None,
                            Some(plan.changes.len() as u64),
                            Some(plan.changes.len() as u64),
                        );
                        return Err(AgentDockError::TransactionRolledBack(message));
                    }
                    Err(rollback_error) => {
                        let _ = self.db.finish_operation(
                            &operation.id,
                            "rollback_failed",
                            Some("rollback_failed"),
                            Some(&rollback_error.to_string()),
                            None,
                            Some(plan.changes.len() as u64),
                            Some(plan.changes.len() as u64),
                        );
                        return Err(AgentDockError::RollbackFailed {
                            original: error.to_string(),
                            rollback: rollback_error.to_string(),
                        });
                    }
                }
            }
            let _ = self.db.finish_operation(
                &operation.id,
                "failed",
                Some(error.code()),
                Some(&error.to_string()),
                result.backup_ids.first().map(String::as_str),
                Some(plan.changes.len() as u64),
                Some(plan.changes.len() as u64),
            );
            return Err(error);
        }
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

    pub fn plan_remove(
        &self,
        registry: &AgentRegistry,
        request: SkillRemovePlanRequest,
    ) -> Result<OperationPlan> {
        let active = self.db.list_skill_installations()?;
        let wanted_agents = request.agent_ids.as_ref().map(|ids| {
            ids.iter()
                .map(|id| id.to_ascii_lowercase())
                .collect::<HashSet<_>>()
        });
        let candidates: Vec<SkillInstallationView> = active
            .into_iter()
            .filter(|installation| installation.name == request.skill_name)
            .filter(|installation| {
                request
                    .content_hash
                    .as_deref()
                    .map(|hash| installation.content_hash.as_deref() == Some(hash))
                    .unwrap_or(true)
            })
            .filter(|installation| {
                wanted_agents
                    .as_ref()
                    .map(|agents| agents.contains(&installation.agent_id.to_ascii_lowercase()))
                    .unwrap_or(true)
            })
            .filter(|installation| installation.management_mode == "managed_copy")
            .collect();
        if candidates.is_empty() {
            return Err(AgentDockError::NotFound(format!(
                "no active AgentDock-managed installation found for '{}'; external/manual skills must be removed manually",
                request.skill_name
            )));
        }

        let mut changes = Vec::new();
        let mut warnings = Vec::new();
        let mut removals = Vec::new();
        let mut agent_ids = Vec::new();

        for installation in candidates {
            let adapter = registry.get(&installation.agent_id)?;
            let directory = installation.target_path.clone();
            if !agent_ids.contains(&installation.agent_id) {
                agent_ids.push(installation.agent_id.clone());
            }
            removals.push(SkillRemovalPlanTarget {
                agent_id: installation.agent_id.clone(),
                scope: installation.scope,
                workspace: installation.workspace.clone(),
                target_path: directory.clone(),
            });
            if !directory.exists() {
                warnings.push(format!(
                    "{} no longer exists; its stale AgentDock receipt will be marked removed",
                    directory.display()
                ));
                continue;
            }
            let digest = digest_skill_directory(&directory)?;
            if installation.content_hash.as_deref() != Some(digest.content_hash.as_str()) {
                return Err(AgentDockError::Conflict(format!(
                    "skill '{}' at {} was modified after installation; AgentDock will not remove it automatically",
                    installation.name,
                    directory.display()
                )));
            }
            let adapter_plan = adapter.plan_skill_remove(SkillRemoveRequest {
                skill_name: installation.name.clone(),
                directory,
                scope: installation.scope,
                workspace: installation.workspace.clone(),
            })?;
            changes.extend(adapter_plan.changes);
            warnings.extend(adapter_plan.warnings);
        }

        let mut plan = OperationPlan::new(
            PlanKind::SkillRemove,
            format!(
                "Remove '{}' from {} managed installation{}",
                request.skill_name,
                removals.len(),
                if removals.len() == 1 { "" } else { "s" }
            ),
            agent_ids,
            changes,
        );
        plan.warnings = warnings;
        plan.metadata = serde_json::to_value(SkillRemovalPlanMeta {
            skill_name: request.skill_name,
            removals,
        })
        .map_err(|error| AgentDockError::Internal(format!("serialize removal metadata: {error}")))?;
        self.plans.insert(plan.clone());
        Ok(plan)
    }

    pub fn execute_remove_plan(&self, plan: OperationPlan) -> Result<ExecutionResult> {
        if plan.kind != PlanKind::SkillRemove {
            return Err(AgentDockError::InvalidInput(
                "execute_remove_plan received a non-removal plan".into(),
            ));
        }
        let meta: SkillRemovalPlanMeta = serde_json::from_value(plan.metadata.clone())
            .map_err(|error| AgentDockError::InvalidInput(format!("invalid removal metadata: {error}")))?;
        let operation = self.db.begin_operation("skill_remove", &plan.summary)?;
        let engine = self.backups.transaction_engine();
        let result = match engine.execute(&plan, Some(&operation.id)) {
            Ok(result) => result,
            Err(error) => {
                let _ = self.db.finish_operation(
                    &operation.id,
                    operation_status_for_error(&error),
                    Some(error.code()),
                    Some(&error.to_string()),
                    None,
                    Some(0),
                    Some(plan.changes.len() as u64),
                );
                return Err(error);
            }
        };
        if let Err(error) = self.db.mark_installations_removed(&meta) {
            if let Some(backup_id) = result.backup_ids.first()
                && let Ok(restore) = self.backups.plan_restore(backup_id)
            {
                match engine.execute(&restore, None) {
                    Ok(_) => {
                        let message = error.to_string();
                        let _ = self.db.finish_operation(
                            &operation.id,
                            "rolled_back",
                            Some("database_error"),
                            Some(&message),
                            Some(backup_id),
                            Some(plan.changes.len() as u64),
                            Some(plan.changes.len() as u64),
                        );
                        return Err(AgentDockError::TransactionRolledBack(message));
                    }
                    Err(rollback_error) => {
                        let _ = self.db.finish_operation(
                            &operation.id,
                            "rollback_failed",
                            Some("rollback_failed"),
                            Some(&rollback_error.to_string()),
                            Some(backup_id),
                            Some(plan.changes.len() as u64),
                            Some(plan.changes.len() as u64),
                        );
                        return Err(AgentDockError::RollbackFailed {
                            original: error.to_string(),
                            rollback: rollback_error.to_string(),
                        });
                    }
                }
            }
            let _ = self.db.finish_operation(
                &operation.id,
                "failed",
                Some(error.code()),
                Some(&error.to_string()),
                result.backup_ids.first().map(String::as_str),
                Some(plan.changes.len() as u64),
                Some(plan.changes.len() as u64),
            );
            return Err(error);
        }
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

    /// Reconcile active receipts with the selected workspace and a verified
    /// local library copy. Optional candidate directories are operator input.
    pub fn check_copies(
        &self,
        registry: &AgentRegistry,
        workspace: Option<&Path>,
        source: Option<&Path>,
    ) -> Result<crate::updates::CopyReport> {
        crate::updates::check(
            &self.paths,
            self.db.list_skill_installations()?,
            registry,
            workspace,
            source,
        )
    }

    // ---- scanning -------------------------------------------------------

    pub fn scan_skill(&self, registry: &AgentRegistry, request: SkillScanRequest) -> Result<ScanReport> {
        let canonical = request
            .directory
            .canonicalize()
            .map_err(|e| AgentDockError::io_path("resolve skill directory", &request.directory, e))?;
        if !canonical.is_dir() || !canonical.join("SKILL.md").is_file() {
            return Err(AgentDockError::InvalidInput(format!(
                "{} is not a skill directory with SKILL.md",
                canonical.display()
            )));
        }
        let mut allowed = false;
        if let Ok(library_root) = self.paths.library_dir.canonicalize()
            && canonical.starts_with(&library_root)
        {
            allowed = true;
        }
        if !allowed {
            for adapter in registry.adapters() {
                for location in adapter.discover_skill_locations(request.workspace.as_deref())? {
                    if let Ok(root) = location.path.canonicalize()
                        && canonical != root
                        && canonical.starts_with(&root)
                    {
                        allowed = true;
                        break;
                    }
                }
                if allowed {
                    break;
                }
            }
        }
        if !allowed {
            return Err(AgentDockError::Security(format!(
                "refusing to scan a directory outside AgentDock skill roots: {}",
                canonical.display()
            )));
        }

        let report = scan_directory(&canonical, &canonical.to_string_lossy())?;
        let resource_id = digest_skill_directory(&canonical)
            .map(|digest| digest.content_hash)
            .unwrap_or_else(|_| format!("path:{}", sha256_hex(canonical.to_string_lossy().as_bytes())));
        self.db.replace_security_scan(&resource_id, "skill", &report)?;
        Ok(report)
    }

    pub fn scan_all_skills(
        &self,
        registry: &AgentRegistry,
        workspace: Option<&Path>,
    ) -> Result<Vec<ScanReport>> {
        let mut seen = HashSet::new();
        let mut reports = Vec::new();
        for adapter in registry.adapters() {
            for skill in adapter.list_skills(workspace)? {
                let key = path_key(&skill.directory);
                if !seen.insert(key) {
                    continue;
                }
                let report = self.scan_skill(
                    registry,
                    SkillScanRequest {
                        directory: skill.directory,
                        workspace: workspace.map(Path::to_path_buf),
                    },
                )?;
                reports.push(report);
            }
        }
        Ok(reports)
    }

    // ---- summaries ------------------------------------------------------

    pub fn list_skill_summaries(
        &self,
        registry: &AgentRegistry,
        workspace: Option<&Path>,
    ) -> Result<Vec<SkillSummary>> {
        let receipts = self.db.list_skill_installations()?;
        let mut receipt_map: HashMap<(String, String), SkillInstallationView> = HashMap::new();
        for receipt in receipts {
            receipt_map.insert(
                (receipt.agent_id.clone(), path_key(&receipt.target_path)),
                receipt,
            );
        }

        struct Group {
            name: String,
            description: String,
            content_hash: Option<String>,
            version_label: Option<String>,
            source: Option<String>,
            license: Option<String>,
            installations: Vec<InstalledSkill>,
            managed_ids: Vec<String>,
        }

        let mut groups: BTreeMap<String, Group> = BTreeMap::new();
        let mut seen_instances: HashSet<(String, String)> = HashSet::new();

        for adapter in registry.adapters() {
            for location in adapter.discover_skill_locations(workspace)? {
                for mut skill in scan_skill_root(&location, workspace)? {
                    let instance_key = (skill.agent_id.clone(), path_key(&skill.directory));
                    if !seen_instances.insert(instance_key.clone()) {
                        continue;
                    }
                    let receipt = receipt_map.get(&instance_key);
                    skill.managed = receipt.is_some();
                    let group_key = match &skill.content_hash {
                        Some(hash) => format!("{}|{}", skill.name, hash),
                        None => format!("{}|path:{}", skill.name, instance_key.1),
                    };
                    let group = groups.entry(group_key).or_insert_with(|| Group {
                        name: skill.name.clone(),
                        description: skill.description.clone(),
                        content_hash: skill.content_hash.clone(),
                        version_label: None,
                        source: None,
                        license: skill.license.clone(),
                        installations: Vec::new(),
                        managed_ids: Vec::new(),
                    });
                    if let Some(receipt) = receipt {
                        if !group.managed_ids.contains(&receipt.id) {
                            group.managed_ids.push(receipt.id.clone());
                        }
                        group.version_label = group
                            .version_label
                            .clone()
                            .or_else(|| receipt.version_label.clone())
                            .or_else(|| skill.version.clone());
                        group.source = group.source.clone().or_else(|| {
                            Some(match &receipt.source_url {
                                Some(url) => format!("{} · {}", receipt.source_type, url),
                                None => receipt.source_type.clone(),
                            })
                        });
                    } else if group.version_label.is_none() {
                        group.version_label = skill.version.clone();
                    }
                    group.installations.push(skill);
                }
            }
        }

        let mut summaries = Vec::new();
        for (group_key, mut group) in groups {
            group.installations.sort_by(|a, b| {
                a.agent_id
                    .cmp(&b.agent_id)
                    .then_with(|| a.directory.cmp(&b.directory))
            });
            let (security_status, security_findings) = match &group.content_hash {
                Some(hash) => match self.db.latest_scan_status(hash)? {
                    Some((true, count)) => ("blocked".to_string(), Some(count)),
                    Some((false, 0)) => ("clean".to_string(), Some(0)),
                    Some((false, count)) => ("findings".to_string(), Some(count)),
                    None => ("unscanned".to_string(), None),
                },
                None => ("unscanned".to_string(), None),
            };
            let id = format!("summary-{}", &sha256_hex(group_key.as_bytes())[..16]);
            summaries.push(SkillSummary {
                id,
                name: group.name.clone(),
                description: group.description.clone(),
                version_label: group.version_label.clone().unwrap_or_else(|| "Unknown".into()),
                content_hash: group.content_hash.clone(),
                source: group.source.clone().unwrap_or_else(|| "discovered".into()),
                license: group.license.clone(),
                category_tags: Vec::new(),
                security_status,
                security_findings,
                installations: group.installations,
                managed_installation_ids: group.managed_ids,
            });
        }
        summaries.sort_by(|a, b| {
            a.name
                .to_ascii_lowercase()
                .cmp(&b.name.to_ascii_lowercase())
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(summaries)
    }
}

fn operation_status_for_error(error: &AgentDockError) -> &'static str {
    match error {
        AgentDockError::TransactionRolledBack(_) => "rolled_back",
        AgentDockError::RollbackFailed { .. } => "rollback_failed",
        AgentDockError::Conflict(_) => "failed",
        AgentDockError::PlanExpired => "cancelled",
        _ => "failed",
    }
}

fn short_sha(sha: &str) -> String {
    sha.chars().take(12).collect()
}

fn path_key(path: &Path) -> String {
    let normalized = path
        .canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .to_string();
    if cfg!(windows) {
        normalized.to_ascii_lowercase()
    } else {
        normalized
    }
}

fn copy_skill_tree(source: &Path, destination: &Path) -> Result<()> {
    std::fs::create_dir_all(destination)
        .map_err(|e| AgentDockError::io_path("create library copy", destination, e))?;
    for entry in WalkDir::new(source)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| !ignored_dir_name(&entry.file_name().to_string_lossy()))
    {
        let entry = entry.map_err(|error| AgentDockError::Io {
            context: format!("walk {}", source.display()),
            message: error.to_string(),
        })?;
        let file_type = entry.file_type();
        if file_type.is_symlink() {
            return Err(AgentDockError::Security(format!(
                "refusing to copy symbolic link from skill source: {}",
                entry.path().display()
            )));
        }
        if !file_type.is_file() {
            continue;
        }
        let relative = entry
            .path()
            .strip_prefix(source)
            .map_err(|error| AgentDockError::InvalidInput(error.to_string()))?;
        let target = destination.join(relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| AgentDockError::io_path("create library directory", parent, e))?;
        }
        let bytes = std::fs::read(entry.path())
            .map_err(|e| AgentDockError::io_path("read skill file", entry.path(), e))?;
        std::fs::write(&target, bytes)
            .map_err(|e| AgentDockError::io_path("write library file", &target, e))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let executable = entry
                .metadata()
                .map(|metadata| walkdir::os::unix::PermissionsExt::mode(&metadata.permissions()) & 0o111 != 0)
                .unwrap_or(false);
            let mode = if executable { 0o755 } else { 0o644 };
            let mut permissions = std::fs::metadata(&target)
                .map_err(|e| AgentDockError::io_path("inspect library file", &target, e))?
                .permissions();
            permissions.set_mode(mode);
            let _ = std::fs::set_permissions(&target, permissions);
        }
    }
    Ok(())
}

/// Used by tests and callers that already hold a registry.
pub fn registry_for_paths(
    paths: &AppPaths,
    custom: &BTreeMap<String, agentdock_core::models::CustomAgentPaths>,
) -> AgentRegistry {
    AgentRegistry::new(AdapterEnvironment::with_home(paths.home.clone()), custom)
}

/// Severity ordering helper for future source bulk scans.
pub fn highest_severity(report: &ScanReport) -> Option<FindingSeverity> {
    report
        .findings
        .iter()
        .map(|finding| finding.severity)
        .min_by_key(|severity| match severity {
            FindingSeverity::Critical => 0,
            FindingSeverity::High => 1,
            FindingSeverity::Medium => 2,
            FindingSeverity::Low => 3,
            FindingSeverity::Informational => 4,
        })
}
