import { invoke } from "@tauri-apps/api/core";
import type {
  AgentInfo,
  AppInfo,
  AppSettings,
  BackupRecord,
  ConfigLocation,
  CopyReport,
  PickKind,
  DashboardStats,
  ExecutionResult,
  GitHubSearchResponse,
  ManagerPlan,
  ManagerPlanRequest,
  ManagerProviderInfo,
  McpImportPlanRequest,
  McpImportPreview,
  McpRemovePlanRequest,
  McpServerView,
  McpTestRequest,
  McpTestResult,
  OperationPlan,
  OperationRecord,
  ScanReport,
  SecurityFinding,
  SecuritySummary,
  SkillDistributionRequest,
  SkillFileEntry,
  SkillInstallPlanRequest,
  SkillRemovePlanRequest,
  SkillScanRequest,
  SkillSourceInput,
  SkillSummary,
  SourceInspection,
  StartTaskRunRequest,
  TaskAgentInfo,
  TaskRunState,
  TaskRunSummary,
  ToolDiagnostic,
  ValidationReport,
} from "../types/api";

export class ApiCallError extends Error {
  code: string;

  constructor(code: string, message: string) {
    super(message);
    this.name = "ApiCallError";
    this.code = code;
  }
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

export function normalizeError(error: unknown): ApiCallError {
  if (error instanceof ApiCallError) {
    return error;
  }
  if (isRecord(error) && typeof error.message === "string") {
    return new ApiCallError(
      typeof error.code === "string" ? error.code : "unknown_error",
      error.message,
    );
  }
  if (typeof error === "string") {
    return new ApiCallError("unknown_error", error);
  }
  if (error instanceof Error) {
    return new ApiCallError("unknown_error", error.message);
  }
  return new ApiCallError("unknown_error", "Unknown error");
}

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw normalizeError(error);
  }
}

export const api = {
  pickPath: (kind: PickKind) => call<string | null>("pick_path", { kind }),
  appInfo: () => call<AppInfo>("app_info"),

  settings: {
    get: () => call<AppSettings>("settings_get"),
    update: (settings: AppSettings) => call<AppSettings>("settings_update", { settings }),
  },

  dashboard: (workspace?: string | null) =>
    call<DashboardStats>("dashboard_get", { workspace: workspace ?? null }),

  agents: {
    detect: (workspace?: string | null) =>
      call<AgentInfo[]>("agents_detect", { workspace: workspace ?? null }),
    validate: (workspace?: string | null) =>
      call<ValidationReport[]>("agents_validate", { workspace: workspace ?? null }),
  },

  configLocations: (workspace?: string | null) =>
    call<ConfigLocation[]>("config_locations", { workspace: workspace ?? null }),

  skills: {
    checkCopies: (source: string | null) => call<CopyReport>("skills_check_copies", { source }),
    list: (workspace?: string | null) =>
      call<SkillSummary[]>("skills_list", { workspace: workspace ?? null }),
    inspectSource: (source: SkillSourceInput) =>
      call<SourceInspection>("skills_inspect_source", { source }),
    planInstall: (request: SkillInstallPlanRequest) =>
      call<OperationPlan[]>("skills_plan_install", { request }),
    planDistribute: (request: SkillDistributionRequest) =>
      call<OperationPlan>("skills_plan_distribute", { request }),
    executeInstall: (planId: string) =>
      call<ExecutionResult>("skills_execute_install", { planId }),
    planRemove: (request: SkillRemovePlanRequest) =>
      call<OperationPlan>("skills_plan_remove", { request }),
    executeRemove: (planId: string) =>
      call<ExecutionResult>("skills_execute_remove", { planId }),
    scan: (request: SkillScanRequest) => call<ScanReport>("skills_scan", { request }),
    scanAll: (workspace?: string | null) =>
      call<ScanReport[]>("skills_scan_all", { workspace: workspace ?? null }),
    files: (directory: string, workspace?: string | null) =>
      call<SkillFileEntry[]>("skills_files", { directory, workspace: workspace ?? null }),
    readFile: (directory: string, relativePath: string, workspace?: string | null) =>
      call<string>("skills_read_file", { directory, relativePath, workspace: workspace ?? null }),
  },

  mcp: {
    list: (workspace?: string | null) =>
      call<McpServerView[]>("mcp_list", { workspace: workspace ?? null }),
    previewImport: (raw: string) => call<McpImportPreview>("mcp_preview_import", { raw }),
    planImport: (request: McpImportPlanRequest) =>
      call<OperationPlan[]>("mcp_plan_import", { request }),
    planRemove: (request: McpRemovePlanRequest) =>
      call<OperationPlan>("mcp_plan_remove", { request }),
    executePlan: (planId: string) => call<ExecutionResult>("mcp_execute_plan", { planId }),
    test: (request: McpTestRequest) => call<McpTestResult>("mcp_test", { request }),
    latestTest: (serverName: string) =>
      call<McpTestResult | null>("mcp_latest_test", { serverName }),
  },

  security: {
    findings: () => call<SecurityFinding[]>("security_findings"),
    summary: () => call<SecuritySummary>("security_summary"),
  },

  operations: (limit = 200) => call<OperationRecord[]>("operations_list", { limit }),

  diagnostics: () => call<ToolDiagnostic[]>("diagnostics_run"),

  backups: {
    list: () => call<BackupRecord[]>("backups_list"),
    create: (workspace?: string | null) =>
      call<BackupRecord>("backups_create", { workspace: workspace ?? null }),
    planRestore: (backupId: string) =>
      call<OperationPlan>("backups_plan_restore", { backupId }),
    executeRestore: (planId: string) =>
      call<ExecutionResult>("backups_execute_restore", { planId }),
    delete: (backupId: string) => call<void>("backups_delete", { backupId }),
  },

  plans: {
    discard: (planId: string) => call<void>("plans_discard", { planId }),
  },

  github: {
    search: (query: string, sort: string, page: number) =>
      call<GitHubSearchResponse>("github_search", { query, sort, page }),
  },

  tasks: {
    agents: () => call<TaskAgentInfo[]>("task_agents"),
    start: (request: StartTaskRunRequest, timeoutSecs: number | null, writeConfirmed: boolean) =>
      call<TaskRunState>("task_start", { request, timeoutSecs, writeConfirmed }),
    cancel: (runId: string, taskId: string | null) => call<void>("task_cancel", { runId, taskId }),
    clearFinished: () => call<number>("task_clear_finished"),
    run: (runId: string) => call<TaskRunState>("task_run", { runId }),
    runs: () => call<TaskRunSummary[]>("task_runs"),
  },

  manager: {
    providers: () => call<ManagerProviderInfo[]>("manager_providers"),
    plan: (request: ManagerPlanRequest) => call<ManagerPlan>("manager_plan", { request }),
  },

  openExternalUrl: (url: string) => call<void>("open_external_url", { url }),
};
