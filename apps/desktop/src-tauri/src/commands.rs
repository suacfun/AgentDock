use std::path::PathBuf;

use agentdock_app::{
    AgentDock, ManagerPlan, ManagerPlanRequest, ManagerProviderInfo, StartTaskRunRequest, TaskAgentInfo,
    TaskPermissionMode, TaskRunState, TaskRunSummary,
};
use agentdock_core::models::{
    AgentInfo, AppSettings, BackupRecord, ConfigLocation, DashboardStats, McpServerView, McpTestResult,
    OperationRecord, ScanReport, SecurityFinding, SecuritySummary, SkillFileEntry, SkillSummary,
    ToolDiagnostic, ValidationReport,
};
use agentdock_core::plan::{ExecutionResult, OperationPlan};
use agentdock_core::{AgentDockError, Result};
use agentdock_mcp::{McpImportPlanRequest, McpImportPreview, McpRemovePlanRequest, McpTestRequest};
use agentdock_skills::{
    GithubSearchResponse, SkillDistributionRequest, SkillInstallPlanRequest, SkillRemovePlanRequest,
    SkillScanRequest, SkillSourceInput, SourceInspection,
};
use serde::{Deserialize, Serialize};
use tauri::State;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PickKind {
    Folder,
    Zip,
    File,
}

/// A selection returns a path for the form only. Opening the dialog neither
/// executes the file nor imports, saves or grants filesystem access to it.
#[tauri::command]
pub async fn pick_path(window: tauri::WebviewWindow, kind: PickKind) -> ApiResult<Option<PathBuf>> {
    let dialog = rfd::AsyncFileDialog::new().set_parent(&window);
    let selection = match kind {
        PickKind::Folder => dialog.pick_folder().await,
        PickKind::Zip => dialog.add_filter("ZIP", &["zip"]).pick_file().await,
        PickKind::File => dialog.pick_file().await,
    };
    Ok(selection.map(|selected| selected.path().to_path_buf()))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiError {
    pub code: String,
    pub message: String,
}

impl From<AgentDockError> for ApiError {
    fn from(error: AgentDockError) -> Self {
        Self {
            code: error.code().to_string(),
            message: error.to_string(),
        }
    }
}

type ApiResult<T> = std::result::Result<T, ApiError>;

async fn run_blocking<T, F>(work: F) -> ApiResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T> + Send + 'static,
{
    let joined = tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| ApiError {
            code: "task_join_error".into(),
            message: format!("background task failed: {error}"),
        })?;
    joined.map_err(ApiError::from)
}

fn workspace_path(workspace: Option<String>) -> Option<PathBuf> {
    workspace
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub name: &'static str,
    pub version: &'static str,
    pub data_dir: String,
    pub license_note: &'static str,
    pub naming_note: &'static str,
    pub network_policy: &'static str,
}

#[tauri::command]
pub async fn app_info(state: State<'_, AgentDock>) -> ApiResult<AppInfo> {
    let app = state.inner().clone();
    Ok(AppInfo {
        name: "AgentDock",
        version: env!("CARGO_PKG_VERSION"),
        data_dir: app.paths().home.to_string_lossy().to_string(),
        license_note: "License pending owner confirmation; proposed Apache-2.0. No license file is published yet.",
        naming_note: "AgentDock is a working name; public naming conflicts must be resolved before release.",
        network_policy: "Local-first. Network is used only for user-requested GitHub imports and remote MCP tests. No telemetry.",
    })
}

#[tauri::command]
pub async fn settings_get(state: State<'_, AgentDock>) -> ApiResult<AppSettings> {
    let app = state.inner().clone();
    run_blocking(move || app.settings()).await
}

#[tauri::command]
pub async fn settings_update(state: State<'_, AgentDock>, settings: AppSettings) -> ApiResult<AppSettings> {
    let app = state.inner().clone();
    run_blocking(move || app.update_settings(settings)).await
}

#[tauri::command]
pub async fn dashboard_get(
    state: State<'_, AgentDock>,
    workspace: Option<String>,
) -> ApiResult<DashboardStats> {
    let app = state.inner().clone();
    let workspace = workspace_path(workspace);
    run_blocking(move || app.dashboard(workspace.as_deref())).await
}

#[tauri::command]
pub async fn agents_detect(
    state: State<'_, AgentDock>,
    workspace: Option<String>,
) -> ApiResult<Vec<AgentInfo>> {
    let app = state.inner().clone();
    let workspace = workspace_path(workspace);
    run_blocking(move || app.detect_agents(workspace.as_deref())).await
}

#[tauri::command]
pub async fn agents_validate(
    state: State<'_, AgentDock>,
    workspace: Option<String>,
) -> ApiResult<Vec<ValidationReport>> {
    let app = state.inner().clone();
    let workspace = workspace_path(workspace);
    run_blocking(move || app.validate_agent_configs(workspace.as_deref())).await
}

#[tauri::command]
pub async fn config_locations(
    state: State<'_, AgentDock>,
    workspace: Option<String>,
) -> ApiResult<Vec<ConfigLocation>> {
    let app = state.inner().clone();
    let workspace = workspace_path(workspace);
    run_blocking(move || app.config_locations(workspace.as_deref())).await
}

#[tauri::command]
pub async fn skills_list(
    state: State<'_, AgentDock>,
    workspace: Option<String>,
) -> ApiResult<Vec<SkillSummary>> {
    let app = state.inner().clone();
    let workspace = workspace_path(workspace);
    run_blocking(move || app.list_skill_summaries(workspace.as_deref())).await
}

#[tauri::command]
pub async fn skills_check_copies(
    state: State<'_, AgentDock>,
    source: Option<PathBuf>,
) -> ApiResult<agentdock_skills::updates::CopyReport> {
    let app = state.inner().clone();
    // Only the persisted workspace is eligible for project receipts.
    run_blocking(move || app.check_skill_copies(None, source.as_deref())).await
}

#[tauri::command]
pub async fn skills_inspect_source(
    state: State<'_, AgentDock>,
    source: SkillSourceInput,
) -> ApiResult<SourceInspection> {
    let app = state.inner().clone();
    run_blocking(move || app.skills().inspect_source(source)).await
}

#[tauri::command]
pub async fn skills_plan_install(
    state: State<'_, AgentDock>,
    request: SkillInstallPlanRequest,
) -> ApiResult<Vec<OperationPlan>> {
    let app = state.inner().clone();
    run_blocking(move || {
        let registry = app.registry()?;
        app.skills().plan_install(&registry, request)
    })
    .await
}

#[tauri::command]
pub async fn skills_execute_install(
    state: State<'_, AgentDock>,
    plan_id: String,
) -> ApiResult<ExecutionResult> {
    let app = state.inner().clone();
    run_blocking(move || {
        let plan = app.plans().take(&plan_id)?;
        app.skills().execute_install_plan(plan)
    })
    .await
}

#[tauri::command]
pub async fn skills_plan_distribute(
    state: State<'_, AgentDock>,
    request: SkillDistributionRequest,
) -> ApiResult<OperationPlan> {
    let app = state.inner().clone();
    run_blocking(move || {
        let registry = app.registry()?;
        app.skills().plan_distribute(&registry, request)
    })
    .await
}

#[tauri::command]
pub async fn open_external_url(url: String) -> ApiResult<()> {
    let parsed = url::Url::parse(&url).map_err(|error| ApiError {
        code: "invalid_input".into(),
        message: format!("invalid URL: {error}"),
    })?;
    if !matches!(parsed.scheme(), "https" | "http") {
        return Err(ApiError {
            code: "invalid_input".into(),
            message: "only http:// and https:// links can be opened".into(),
        });
    }
    open::that_detached(parsed.as_str()).map_err(|error| ApiError {
        code: "open_url_failed".into(),
        message: format!("could not open the system browser: {error}"),
    })
}

#[tauri::command]
pub async fn skills_plan_remove(
    state: State<'_, AgentDock>,
    request: SkillRemovePlanRequest,
) -> ApiResult<OperationPlan> {
    let app = state.inner().clone();
    run_blocking(move || {
        let registry = app.registry()?;
        app.skills().plan_remove(&registry, request)
    })
    .await
}

#[tauri::command]
pub async fn skills_execute_remove(
    state: State<'_, AgentDock>,
    plan_id: String,
) -> ApiResult<ExecutionResult> {
    let app = state.inner().clone();
    run_blocking(move || {
        let plan = app.plans().take(&plan_id)?;
        app.skills().execute_remove_plan(plan)
    })
    .await
}

#[tauri::command]
pub async fn skills_scan(state: State<'_, AgentDock>, request: SkillScanRequest) -> ApiResult<ScanReport> {
    let app = state.inner().clone();
    run_blocking(move || {
        let registry = app.registry()?;
        app.skills().scan_skill(&registry, request)
    })
    .await
}

#[tauri::command]
pub async fn skills_scan_all(
    state: State<'_, AgentDock>,
    workspace: Option<String>,
) -> ApiResult<Vec<ScanReport>> {
    let app = state.inner().clone();
    let workspace = workspace_path(workspace);
    run_blocking(move || app.scan_all_skills(workspace.as_deref())).await
}

#[tauri::command]
pub async fn skills_files(
    state: State<'_, AgentDock>,
    directory: String,
    workspace: Option<String>,
) -> ApiResult<Vec<SkillFileEntry>> {
    let app = state.inner().clone();
    let workspace = workspace_path(workspace);
    run_blocking(move || app.skill_files(&PathBuf::from(directory), workspace.as_deref())).await
}

#[tauri::command]
pub async fn skills_read_file(
    state: State<'_, AgentDock>,
    directory: String,
    relative_path: String,
    workspace: Option<String>,
) -> ApiResult<String> {
    let app = state.inner().clone();
    let workspace = workspace_path(workspace);
    run_blocking(move || app.read_skill_file(&PathBuf::from(directory), &relative_path, workspace.as_deref()))
        .await
}

#[tauri::command]
pub async fn mcp_list(
    state: State<'_, AgentDock>,
    workspace: Option<String>,
) -> ApiResult<Vec<McpServerView>> {
    let app = state.inner().clone();
    let workspace = workspace_path(workspace);
    run_blocking(move || {
        let registry = app.registry()?;
        app.mcp()?.list_servers(&registry, workspace.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn mcp_preview_import(state: State<'_, AgentDock>, raw: String) -> ApiResult<McpImportPreview> {
    let app = state.inner().clone();
    run_blocking(move || app.mcp()?.preview_import(&raw)).await
}

#[tauri::command]
pub async fn mcp_plan_import(
    state: State<'_, AgentDock>,
    request: McpImportPlanRequest,
) -> ApiResult<Vec<OperationPlan>> {
    let app = state.inner().clone();
    run_blocking(move || {
        let registry = app.registry()?;
        app.mcp()?.plan_import(&registry, request)
    })
    .await
}

#[tauri::command]
pub async fn mcp_plan_remove(
    state: State<'_, AgentDock>,
    request: McpRemovePlanRequest,
) -> ApiResult<OperationPlan> {
    let app = state.inner().clone();
    run_blocking(move || {
        let registry = app.registry()?;
        app.mcp()?.plan_remove(&registry, request)
    })
    .await
}

#[tauri::command]
pub async fn mcp_execute_plan(state: State<'_, AgentDock>, plan_id: String) -> ApiResult<ExecutionResult> {
    let app = state.inner().clone();
    run_blocking(move || {
        let plan = app.plans().take(&plan_id)?;
        app.mcp()?.execute_plan(plan)
    })
    .await
}

#[tauri::command]
pub async fn mcp_test(state: State<'_, AgentDock>, request: McpTestRequest) -> ApiResult<McpTestResult> {
    let app = state.inner().clone();
    let registry = app.registry().map_err(ApiError::from)?;
    let mcp = app.mcp().map_err(ApiError::from)?;
    mcp.test_server(&registry, request).await.map_err(ApiError::from)
}

#[tauri::command]
pub async fn mcp_latest_test(
    state: State<'_, AgentDock>,
    server_name: String,
) -> ApiResult<Option<McpTestResult>> {
    let app = state.inner().clone();
    run_blocking(move || app.mcp()?.latest_test(&server_name)).await
}

#[tauri::command]
pub async fn security_findings(state: State<'_, AgentDock>) -> ApiResult<Vec<SecurityFinding>> {
    let app = state.inner().clone();
    run_blocking(move || app.security_findings()).await
}

#[tauri::command]
pub async fn security_summary(state: State<'_, AgentDock>) -> ApiResult<SecuritySummary> {
    let app = state.inner().clone();
    run_blocking(move || app.security_summary()).await
}

#[tauri::command]
pub async fn operations_list(
    state: State<'_, AgentDock>,
    limit: Option<u32>,
) -> ApiResult<Vec<OperationRecord>> {
    let app = state.inner().clone();
    run_blocking(move || app.operations(limit.unwrap_or(200))).await
}

#[tauri::command]
pub async fn diagnostics_run(state: State<'_, AgentDock>) -> ApiResult<Vec<ToolDiagnostic>> {
    let app = state.inner().clone();
    run_blocking(move || Ok(app.diagnostics())).await
}

#[tauri::command]
pub async fn backups_list(state: State<'_, AgentDock>) -> ApiResult<Vec<BackupRecord>> {
    let app = state.inner().clone();
    run_blocking(move || app.list_backups()).await
}

#[tauri::command]
pub async fn backups_create(
    state: State<'_, AgentDock>,
    workspace: Option<String>,
) -> ApiResult<BackupRecord> {
    let app = state.inner().clone();
    let workspace = workspace_path(workspace);
    run_blocking(move || app.create_config_backup(workspace.as_deref())).await
}

#[tauri::command]
pub async fn backups_plan_restore(
    state: State<'_, AgentDock>,
    backup_id: String,
) -> ApiResult<OperationPlan> {
    let app = state.inner().clone();
    run_blocking(move || app.plan_backup_restore(&backup_id)).await
}

#[tauri::command]
pub async fn backups_execute_restore(
    state: State<'_, AgentDock>,
    plan_id: String,
) -> ApiResult<ExecutionResult> {
    let app = state.inner().clone();
    run_blocking(move || {
        let plan = app.plans().take(&plan_id)?;
        app.execute_backup_restore(plan)
    })
    .await
}

#[tauri::command]
pub async fn backups_delete(state: State<'_, AgentDock>, backup_id: String) -> ApiResult<()> {
    let app = state.inner().clone();
    run_blocking(move || app.delete_backup(&backup_id)).await
}

#[tauri::command]
pub async fn plans_discard(state: State<'_, AgentDock>, plan_id: String) -> ApiResult<()> {
    state.inner().plans().remove(&plan_id);
    Ok(())
}

#[tauri::command]
pub async fn github_search(
    state: State<'_, AgentDock>,
    query: String,
    sort: Option<String>,
    page: Option<u32>,
) -> ApiResult<GithubSearchResponse> {
    let app = state.inner().clone();
    let sort = sort.unwrap_or_else(|| "best".into());
    let page = page.unwrap_or(1);
    run_blocking(move || app.search_github_repositories(&query, &sort, page)).await
}

#[tauri::command]
pub async fn task_agents(state: State<'_, AgentDock>) -> ApiResult<Vec<TaskAgentInfo>> {
    let app = state.inner().clone();
    run_blocking(move || app.task_agents()).await
}

#[tauri::command]
pub async fn task_start(
    state: State<'_, AgentDock>,
    request: StartTaskRunRequest,
    timeout_secs: Option<u64>,
    write_confirmed: Option<bool>,
) -> ApiResult<TaskRunState> {
    let app = state.inner().clone();
    run_blocking(move || {
        if app.settings()?.workspace.as_deref() != Some(request.workspace.as_str()) {
            return Err(AgentDockError::InvalidInput(
                "the selected workspace changed; review your settings and try again".into(),
            ));
        }
        if request.permission_mode == TaskPermissionMode::WorkspaceWrite && write_confirmed != Some(true) {
            return Err(AgentDockError::InvalidInput(
                "confirm workspace write access before running tasks".into(),
            ));
        }
        app.start_task_run_with_timeout(request, timeout_secs)
    })
    .await
}

#[tauri::command]
pub async fn task_run(state: State<'_, AgentDock>, run_id: String) -> ApiResult<TaskRunState> {
    let app = state.inner().clone();
    run_blocking(move || app.task_run(&run_id)).await
}

#[tauri::command]
pub async fn task_runs(state: State<'_, AgentDock>) -> ApiResult<Vec<TaskRunSummary>> {
    Ok(state.task_run_summaries())
}

#[tauri::command]
pub async fn task_cancel(
    state: State<'_, AgentDock>,
    run_id: String,
    task_id: Option<String>,
) -> ApiResult<()> {
    state.cancel_task(&run_id, task_id.as_deref()).map_err(Into::into)
}

#[tauri::command]
pub async fn task_clear_finished(state: State<'_, AgentDock>) -> ApiResult<usize> {
    Ok(state.clear_finished_tasks())
}

#[tauri::command]
pub async fn manager_providers(state: State<'_, AgentDock>) -> ApiResult<Vec<ManagerProviderInfo>> {
    let app = state.inner().clone();
    run_blocking(move || Ok(app.manager_providers())).await
}

#[tauri::command]
pub async fn manager_plan(
    state: State<'_, AgentDock>,
    request: ManagerPlanRequest,
) -> ApiResult<ManagerPlan> {
    let app = state.inner().clone();
    run_blocking(move || app.plan_manager_tasks(request)).await
}
