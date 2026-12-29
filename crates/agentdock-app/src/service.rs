use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use agentdock_adapters::cli::resolve_executable;
use agentdock_adapters::{AdapterEnvironment, AgentRegistry};
use agentdock_backup::BackupStore;
use agentdock_core::models::{
    AgentDetection, AgentInfo, AppSettings, BackupRecord, ConfigLocation, DashboardStats, DetectionStatus,
    FindingSeverity, OperationRecord, ScanReport, SecurityFinding, SecuritySummary, SkillFileEntry,
    ToolDiagnostic, ValidationReport,
};
use agentdock_core::paths::AppPaths;
use agentdock_core::plan::{ExecutionResult, OperationPlan, PlanKind};
use agentdock_core::plan_store::PlanStore;
use agentdock_core::skill::{digest_skill_directory, read_skill_file as read_validated_skill_file};
use agentdock_core::{AgentDockError, Result};
use agentdock_mcp::McpService;
use agentdock_skills::{GithubSearchResponse, SkillService, search_github_repositories};
use agentdock_storage::Database;
use chrono::Utc;

use crate::diagnostics::run_diagnostics;
use crate::manager::{self, ManagerPlan, ManagerPlanRequest, ManagerProviderInfo};
use crate::tasks::{
    StartTaskRunRequest, TaskAgentInfo, TaskAgentRuntime, TaskRunState, TaskRunSummary, TaskService,
};

fn is_cursor_agent_program(path: &Path) -> bool {
    path.file_stem()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.to_ascii_lowercase().contains("cursor-agent"))
}

fn portable_data_home() -> Result<PathBuf> {
    let executable = std::env::current_exe()
        .map_err(|error| AgentDockError::io("resolve the current executable", error))?;
    let directory = executable
        .parent()
        .ok_or_else(|| AgentDockError::NotFound("the current executable has no parent directory".into()))?;
    Ok(directory.join("app-data").join("agentdock"))
}

#[derive(Clone)]
pub struct AgentDock {
    inner: Arc<Inner>,
}

struct Inner {
    paths: AppPaths,
    env: AdapterEnvironment,
    db: Database,
    backups: BackupStore,
    plans: PlanStore,
    skills: SkillService,
    tasks: TaskService,
    settings: RwLock<AppSettings>,
    registry: RwLock<Arc<AgentRegistry>>,
    mcp: RwLock<McpService>,
}

impl AgentDock {
    pub fn new(paths: AppPaths) -> Result<Self> {
        Self::with_environment(paths, AdapterEnvironment::from_process())
    }

    /// Open the normal application data directory. If creation is denied (for
    /// example in a sandboxed or portable Windows session), fall back to an
    /// app-owned directory next to the executable. An explicit
    /// `AGENTDOCK_HOME` is always respected without fallback.
    pub fn open_default() -> Result<Self> {
        let explicit_home = std::env::var_os("AGENTDOCK_HOME").is_some_and(|value| !value.is_empty());
        match AppPaths::resolve().and_then(Self::new) {
            Ok(app) => Ok(app),
            Err(error)
                if !explicit_home
                    && matches!(&error, AgentDockError::PermissionDenied(_))
                    && error.to_string().contains("create directory") =>
            {
                let original = error.to_string();
                let fallback_home = portable_data_home()?;
                let paths = AppPaths::from_home(fallback_home)?;
                let app = Self::new(paths)?;
                eprintln!(
                    "AgentDock: the default data directory is not writable ({original}); using {}",
                    app.paths().home.display()
                );
                Ok(app)
            }
            Err(error) => Err(error),
        }
    }

    /// Construct with an injectable environment (used by tests and CLI
    /// overrides). All state still lives in the supplied AppPaths.
    pub fn with_environment(paths: AppPaths, env: AdapterEnvironment) -> Result<Self> {
        paths.ensure()?;
        let db = Database::open(&paths.db_path)?;
        let settings = db.get_settings()?;
        let backups = BackupStore::new(paths.clone(), db.clone());
        let plans = PlanStore::new();
        let registry = Arc::new(AgentRegistry::new(env.clone(), &settings.custom_agent_paths));
        let skills = SkillService::new(
            paths.clone(),
            db.clone(),
            backups.clone(),
            plans.clone(),
            settings.network_timeout_secs,
        )?;
        let mcp = McpService::new(
            db.clone(),
            backups.clone(),
            plans.clone(),
            settings.mcp_test_timeout_secs,
        );
        Ok(Self {
            inner: Arc::new(Inner {
                paths,
                env,
                db,
                backups,
                plans,
                skills,
                tasks: TaskService::new(),
                settings: RwLock::new(settings),
                registry: RwLock::new(registry),
                mcp: RwLock::new(mcp),
            }),
        })
    }

    pub fn paths(&self) -> &AppPaths {
        &self.inner.paths
    }

    pub fn db(&self) -> &Database {
        &self.inner.db
    }

    pub fn backups(&self) -> &BackupStore {
        &self.inner.backups
    }

    pub fn plans(&self) -> &PlanStore {
        &self.inner.plans
    }

    pub fn skills(&self) -> &SkillService {
        &self.inner.skills
    }

    /// Search public GitHub repositories by keyword for the Discover page.
    pub fn search_github_repositories(
        &self,
        query: &str,
        sort: &str,
        page: u32,
    ) -> Result<GithubSearchResponse> {
        search_github_repositories(query, sort, page)
    }

    /// Agent adapters with a runnable non-interactive CLI for multi-agent tasks.
    /// The Cursor desktop launcher (`cursor.cmd`) is not treated as the
    /// headless `cursor-agent` CLI.
    pub fn task_agents(&self) -> Result<Vec<TaskAgentInfo>> {
        let registry = self.registry()?;
        let mut agents = Vec::new();
        for adapter in registry.adapters() {
            let detected_cli = adapter.cli_path();
            let (cli_path, reason_code) = if adapter.id() == "cursor" {
                let candidate = detected_cli
                    .as_ref()
                    .filter(|path| is_cursor_agent_program(path))
                    .cloned()
                    .or_else(|| resolve_executable("cursor-agent", &self.inner.env, None));
                if candidate.is_some() {
                    (candidate, None)
                } else {
                    (None, Some("cursorAgentMissing".to_string()))
                }
            } else if detected_cli.is_some() {
                (detected_cli, None)
            } else {
                (None, Some("cliMissing".to_string()))
            };
            agents.push(TaskAgentInfo {
                agent_id: adapter.id().to_string(),
                display_name: adapter.display_name().to_string(),
                available: cli_path.is_some(),
                cli_path: cli_path.map(|path| path.to_string_lossy().to_string()),
                reason_code,
            });
        }
        Ok(agents)
    }

    pub fn start_task_run(&self, request: StartTaskRunRequest) -> Result<TaskRunState> {
        self.start_task_run_with_timeout(request, None)
    }

    pub fn start_task_run_with_timeout(
        &self,
        request: StartTaskRunRequest,
        timeout_secs: Option<u64>,
    ) -> Result<TaskRunState> {
        let agents = self.task_agents()?;
        let mut runtimes = BTreeMap::new();
        for agent in agents {
            if !agent.available {
                continue;
            }
            let Some(cli_path) = agent.cli_path else {
                continue;
            };
            runtimes.insert(
                agent.agent_id.clone(),
                TaskAgentRuntime {
                    agent_id: agent.agent_id,
                    display_name: agent.display_name,
                    program: PathBuf::from(cli_path),
                },
            );
        }
        self.inner.tasks.start_run(request, &runtimes, timeout_secs)
    }

    pub fn task_run(&self, run_id: &str) -> Result<TaskRunState> {
        self.inner.tasks.get_run(run_id)
    }

    pub fn task_runs(&self) -> Vec<TaskRunState> {
        self.inner.tasks.list_runs()
    }

    pub fn task_run_summaries(&self) -> Vec<TaskRunSummary> {
        self.inner.tasks.summaries()
    }

    pub fn cancel_task(&self, run_id: &str, task_id: Option<&str>) -> Result<()> {
        self.inner.tasks.cancel(run_id, task_id)
    }

    pub fn clear_finished_tasks(&self) -> usize {
        self.inner.tasks.clear_finished()
    }

    pub fn shutdown_tasks(&self) {
        self.inner.tasks.shutdown()
    }

    pub fn manager_providers(&self) -> Vec<ManagerProviderInfo> {
        manager::manager_providers(&self.inner.env)
    }

    /// Ask a configured API provider to analyze a goal and propose agent tasks.
    /// The optional API key is used only for this request and is never stored.
    pub fn plan_manager_tasks(&self, request: ManagerPlanRequest) -> Result<ManagerPlan> {
        let agents = self.task_agents()?;
        manager::plan_tasks(request, &agents, &self.inner.env)
    }

    pub fn environment(&self) -> &AdapterEnvironment {
        &self.inner.env
    }

    pub fn registry(&self) -> Result<Arc<AgentRegistry>> {
        self.inner
            .registry
            .read()
            .map(|guard| guard.clone())
            .map_err(|_| AgentDockError::Internal("agent registry lock was poisoned".into()))
    }

    pub fn mcp(&self) -> Result<McpService> {
        self.inner
            .mcp
            .read()
            .map(|guard| guard.clone())
            .map_err(|_| AgentDockError::Internal("MCP service lock was poisoned".into()))
    }

    pub fn settings(&self) -> Result<AppSettings> {
        self.inner
            .settings
            .read()
            .map(|guard| guard.clone())
            .map_err(|_| AgentDockError::Internal("settings lock was poisoned".into()))
    }

    /// Persist settings and rebuild services whose configuration depends on
    /// them. Network-timeout changes for future GitHub skill imports apply on
    /// next process start; MCP test timeout updates immediately.
    pub fn update_settings(&self, mut settings: AppSettings) -> Result<AppSettings> {
        settings.validate()?;
        if let Some(workspace) = settings.workspace.as_deref() {
            let trimmed = workspace.trim();
            if trimmed.is_empty() {
                settings.workspace = None;
            } else {
                let canonical = PathBuf::from(trimmed)
                    .canonicalize()
                    .map_err(|e| AgentDockError::io_path("resolve workspace", Path::new(trimmed), e))?;
                if !canonical.is_dir() {
                    return Err(AgentDockError::InvalidInput(format!(
                        "workspace is not a directory: {}",
                        canonical.display()
                    )));
                }
                settings.workspace = Some(canonical.to_string_lossy().to_string());
            }
        }
        for (agent_id, paths) in &mut settings.custom_agent_paths {
            for (field, value) in [
                ("configPath", paths.config_path.as_mut()),
                ("skillsPath", paths.skills_path.as_mut()),
                ("cliPath", paths.cli_path.as_mut()),
            ] {
                if let Some(text) = value {
                    let trimmed = text.trim();
                    if trimmed.is_empty() {
                        *text = String::new();
                        continue;
                    }
                    let path = PathBuf::from(trimmed);
                    if !path.is_absolute() {
                        return Err(AgentDockError::InvalidInput(format!(
                            "{agent_id}.{field} must be an absolute path"
                        )));
                    }
                    *text = path.to_string_lossy().to_string();
                }
            }
            if paths.config_path.as_deref() == Some("") {
                paths.config_path = None;
            }
            if paths.skills_path.as_deref() == Some("") {
                paths.skills_path = None;
            }
            if paths.cli_path.as_deref() == Some("") {
                paths.cli_path = None;
            }
        }

        let new_registry = Arc::new(AgentRegistry::new(
            self.inner.env.clone(),
            &settings.custom_agent_paths,
        ));
        let new_mcp = McpService::new(
            self.inner.db.clone(),
            self.inner.backups.clone(),
            self.inner.plans.clone(),
            settings.mcp_test_timeout_secs,
        );
        self.inner.db.save_settings(&settings)?;
        *self
            .inner
            .registry
            .write()
            .map_err(|_| AgentDockError::Internal("agent registry lock was poisoned".into()))? = new_registry;
        *self
            .inner
            .mcp
            .write()
            .map_err(|_| AgentDockError::Internal("MCP service lock was poisoned".into()))? = new_mcp;
        *self
            .inner
            .settings
            .write()
            .map_err(|_| AgentDockError::Internal("settings lock was poisoned".into()))? = settings.clone();
        Ok(settings)
    }

    pub fn effective_workspace(&self, workspace: Option<&Path>) -> Option<PathBuf> {
        if let Some(workspace) = workspace {
            return Some(workspace.to_path_buf());
        }
        self.inner
            .settings
            .read()
            .ok()
            .and_then(|settings| settings.workspace.as_ref().map(PathBuf::from))
    }

    fn workspace_for_adapter(&self, workspace: Option<&Path>) -> Option<PathBuf> {
        self.effective_workspace(workspace).filter(|path| path.is_dir())
    }

    // ---- agent detection ------------------------------------------------

    pub fn detect_agents(&self, workspace: Option<&Path>) -> Result<Vec<AgentInfo>> {
        let workspace_buf = self.effective_workspace(workspace);
        let workspace = workspace_buf.as_deref();
        let registry = self.registry()?;
        let mut infos = Vec::new();
        for adapter in registry.adapters() {
            let detection = match adapter.detect() {
                Ok(detection) => detection,
                Err(error) => failed_detection(adapter.id(), adapter.display_name(), &error),
            };
            let config_locations = adapter.discover_config_locations(workspace).unwrap_or_default();
            let skill_locations = adapter.discover_skill_locations(workspace).unwrap_or_default();
            let skills = adapter.list_skills(workspace).unwrap_or_default();
            let mcp_count = adapter
                .read_mcp_config(workspace)
                .map(|configs| configs.len())
                .unwrap_or(0);
            let config_json = serde_json::to_string(&config_locations).unwrap_or_else(|_| "[]".into());
            self.inner.db.record_agent_detection(&detection, &config_json)?;
            infos.push(AgentInfo {
                detection,
                capabilities: adapter.capabilities(),
                config_locations,
                skill_locations,
                skill_count: skills.len(),
                mcp_count,
            });
        }
        Ok(infos)
    }

    pub fn validate_agent_configs(&self, workspace: Option<&Path>) -> Result<Vec<ValidationReport>> {
        let workspace_buf = self.effective_workspace(workspace);
        let workspace = workspace_buf.as_deref();
        let registry = self.registry()?;
        let mut reports = Vec::new();
        for adapter in registry.adapters() {
            let report = match adapter.validate_config(workspace) {
                Ok(report) => report,
                Err(error) => ValidationReport {
                    agent_id: adapter.id().to_string(),
                    checked_at: Utc::now(),
                    ok: false,
                    issues: vec![agentdock_core::models::ConfigIssue {
                        severity: FindingSeverity::Critical,
                        path: adapter.display_name().to_string(),
                        message: error.to_string(),
                    }],
                },
            };
            reports.push(report);
        }
        Ok(reports)
    }

    pub fn config_locations(&self, workspace: Option<&Path>) -> Result<Vec<ConfigLocation>> {
        let workspace_buf = self.effective_workspace(workspace);
        let workspace = workspace_buf.as_deref();
        let registry = self.registry()?;
        let mut seen = std::collections::HashSet::new();
        let mut locations = Vec::new();
        for adapter in registry.adapters() {
            for location in adapter.discover_config_locations(workspace)? {
                let key = (
                    location.agent_id.clone(),
                    location.path.to_string_lossy().to_string(),
                    format!("{:?}", location.kind),
                );
                if seen.insert(key) {
                    locations.push(location);
                }
            }
        }
        locations.sort_by(|a, b| a.agent_id.cmp(&b.agent_id).then_with(|| a.path.cmp(&b.path)));
        Ok(locations)
    }

    // ---- secure skill file access --------------------------------------

    fn ensure_allowed_skill_directory(&self, directory: &Path, workspace: Option<&Path>) -> Result<PathBuf> {
        let canonical = directory
            .canonicalize()
            .map_err(|e| AgentDockError::io_path("resolve skill directory", directory, e))?;
        if !canonical.is_dir() || !canonical.join("SKILL.md").is_file() {
            return Err(AgentDockError::InvalidInput(format!(
                "{} is not a skill directory",
                canonical.display()
            )));
        }
        if let Ok(library) = self.inner.paths.library_dir.canonicalize()
            && canonical.starts_with(&library)
        {
            return Ok(canonical);
        }
        let workspace_buf = self.workspace_for_adapter(workspace);
        let registry = self.registry()?;
        for adapter in registry.adapters() {
            for location in adapter.discover_skill_locations(workspace_buf.as_deref())? {
                if let Ok(root) = location.path.canonicalize()
                    && canonical != root
                    && canonical.starts_with(&root)
                {
                    return Ok(canonical);
                }
            }
        }
        Err(AgentDockError::Security(format!(
            "refusing to read a skill file outside AgentDock skill roots: {}",
            canonical.display()
        )))
    }

    pub fn skill_files(&self, directory: &Path, workspace: Option<&Path>) -> Result<Vec<SkillFileEntry>> {
        let canonical = self.ensure_allowed_skill_directory(directory, workspace)?;
        Ok(digest_skill_directory(&canonical)?.files)
    }

    pub fn read_skill_file(
        &self,
        directory: &Path,
        relative_path: &str,
        workspace: Option<&Path>,
    ) -> Result<String> {
        let canonical = self.ensure_allowed_skill_directory(directory, workspace)?;
        read_validated_skill_file(&canonical, relative_path)
    }

    // ---- dashboard and security ----------------------------------------

    pub fn dashboard(&self, workspace: Option<&Path>) -> Result<DashboardStats> {
        let workspace_buf = self.effective_workspace(workspace);
        let workspace = workspace_buf.as_deref();
        let registry = self.registry()?;
        let summaries = self.inner.skills.list_skill_summaries(&registry, workspace)?;
        let agents = self.detect_agents(workspace)?;
        let agents_detected = agents
            .iter()
            .filter(|agent| {
                matches!(
                    agent.detection.status,
                    DetectionStatus::Installed | DetectionStatus::Configured
                )
            })
            .count();
        let mcp_configured = self.mcp()?.list_servers(&registry, workspace)?.len();
        let (findings, critical) = self.inner.db.count_security_findings()?;
        Ok(DashboardStats {
            agents_detected,
            skills_installed: summaries.len(),
            mcp_configured,
            security_findings: findings,
            critical_findings: critical,
            backups: self.inner.db.count_backups()?,
            pending_updates: None,
            last_scan_at: self.inner.db.latest_scan_time()?,
        })
    }

    pub fn security_findings(&self) -> Result<Vec<SecurityFinding>> {
        self.inner.db.list_security_findings()
    }

    pub fn security_summary(&self) -> Result<SecuritySummary> {
        let findings = self.inner.db.list_security_findings()?;
        let mut by_severity: BTreeMap<String, usize> = BTreeMap::new();
        for finding in &findings {
            *by_severity
                .entry(finding.severity.as_str().to_string())
                .or_default() += 1;
        }
        Ok(SecuritySummary {
            total_findings: findings.len(),
            blocking_findings: findings.iter().filter(|finding| finding.blocking).count(),
            by_severity,
            last_scan_at: self.inner.db.latest_scan_time()?,
        })
    }

    pub fn operations(&self, limit: u32) -> Result<Vec<OperationRecord>> {
        self.inner.db.list_operations(limit)
    }

    pub fn diagnostics(&self) -> Vec<ToolDiagnostic> {
        run_diagnostics(&self.inner.env)
    }

    // ---- backups --------------------------------------------------------

    pub fn list_backups(&self) -> Result<Vec<BackupRecord>> {
        self.inner.backups.list_backups()
    }

    /// Manual snapshot of existing, readable agent configuration files (user
    /// and MCP files, plus project files when a workspace is selected).
    pub fn create_config_backup(&self, workspace: Option<&Path>) -> Result<BackupRecord> {
        let locations = self.config_locations(workspace)?;
        let mut files = Vec::new();
        for location in locations {
            if location.exists && location.readable && location.path.is_file() {
                files.push(location.path);
            }
        }
        if files.is_empty() {
            return Err(AgentDockError::NotFound(
                "no existing agent configuration files were found to back up".into(),
            ));
        }
        self.inner
            .backups
            .create_snapshot_files(&files, "manual_config_snapshot")
    }

    pub fn plan_backup_restore(&self, backup_id: &str) -> Result<OperationPlan> {
        let plan = self.inner.backups.plan_restore(backup_id)?;
        self.inner.plans.insert(plan.clone());
        Ok(plan)
    }

    pub fn execute_backup_restore(&self, plan: OperationPlan) -> Result<ExecutionResult> {
        if plan.kind != PlanKind::BackupRestore {
            return Err(AgentDockError::InvalidInput(
                "execute_backup_restore received a non-restore plan".into(),
            ));
        }
        let backup_id = plan
            .metadata
            .get("backupId")
            .and_then(|value| value.as_str())
            .map(str::to_string);
        let operation = self.inner.db.begin_operation("backup_restore", &plan.summary)?;
        let engine = self.inner.backups.transaction_engine();
        match engine.execute(&plan, Some(&operation.id)) {
            Ok(result) => {
                if let Some(backup_id) = &backup_id {
                    let _ = self.inner.backups.mark_restore_status(backup_id, "restored");
                }
                self.inner.db.finish_operation(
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
                let _ = self.inner.db.finish_operation(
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

    pub fn delete_backup(&self, backup_id: &str) -> Result<()> {
        if backup_id.is_empty() || !backup_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(AgentDockError::InvalidInput("invalid backup identifier".into()));
        }
        let record = self.inner.db.delete_backup_record(backup_id)?;
        if let Some(record) = record {
            let target = self.inner.paths.backups_dir.join(backup_id);
            if target.starts_with(&self.inner.paths.backups_dir) && target.is_dir() {
                std::fs::remove_dir_all(&target)
                    .map_err(|e| AgentDockError::io_path("delete backup directory", &target, e))?;
            }
            if !record.storage_path.as_os_str().is_empty()
                && record.storage_path.starts_with(&self.inner.paths.backups_dir)
            {
                // The directory is the same; nothing else to remove.
            }
        }
        Ok(())
    }

    // ---- aggregate helpers for CLI/UI ----------------------------------

    pub fn scan_all_skills(&self, workspace: Option<&Path>) -> Result<Vec<ScanReport>> {
        let workspace_buf = self.effective_workspace(workspace);
        let registry = self.registry()?;
        self.inner
            .skills
            .scan_all_skills(&registry, workspace_buf.as_deref())
    }

    pub fn check_skill_copies(
        &self,
        workspace: Option<&Path>,
        source: Option<&Path>,
    ) -> Result<agentdock_skills::updates::CopyReport> {
        let workspace = self.effective_workspace(workspace);
        self.inner
            .skills
            .check_copies(self.registry()?.as_ref(), workspace.as_deref(), source)
    }

    pub fn list_skill_summaries(
        &self,
        workspace: Option<&Path>,
    ) -> Result<Vec<agentdock_core::models::SkillSummary>> {
        let workspace_buf = self.effective_workspace(workspace);
        let registry = self.registry()?;
        self.inner
            .skills
            .list_skill_summaries(&registry, workspace_buf.as_deref())
    }
}

fn failed_detection(agent_id: &str, display_name: &str, error: &AgentDockError) -> AgentDetection {
    let status = match error {
        AgentDockError::PermissionDenied(_) => DetectionStatus::PermissionDenied,
        _ => DetectionStatus::Unknown,
    };
    AgentDetection {
        agent_id: agent_id.to_string(),
        display_name: display_name.to_string(),
        status,
        installed: false,
        configured: false,
        cli_path: None,
        cli_version: None,
        config_dir: None,
        custom_paths: false,
        evidence: vec!["Agent detection failed".into()],
        message: Some(error.to_string()),
        detected_at: Utc::now(),
    }
}
