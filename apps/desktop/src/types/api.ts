export type Scope = "global" | "project" | "local";
export type ThemeSetting = "dark" | "light" | "system";
export type LanguageSetting = "zh-CN" | "en";

export interface CustomAgentPaths {
  configPath?: string | null;
  skillsPath?: string | null;
  cliPath?: string | null;
}

export interface AppSettings {
  theme: ThemeSetting;
  language: LanguageSetting;
  workspace?: string | null;
  customAgentPaths: Record<string, CustomAgentPaths>;
  scanOnStartup: boolean;
  networkTimeoutSecs: number;
  mcpTestTimeoutSecs: number;
  confirmBeforeInstall: boolean;
}

export interface AgentCapabilities {
  globalSkills: boolean;
  projectSkills: boolean;
  mcpStdio: boolean;
  mcpHttp: boolean;
  mcpSse: boolean;
  configEdit: boolean;
  userConfig: boolean;
  projectConfig: boolean;
  nativeSkillDisable: boolean;
  pluginSkills: boolean;
}

export type DetectionStatus =
  | "installed"
  | "configured"
  | "notInstalled"
  | "configOnly"
  | "permissionDenied"
  | "unsupportedVersion"
  | "unknown";

export interface ConfigLocation {
  agentId: string;
  path: string;
  scope: Scope;
  format: string;
  kind: string;
  exists: boolean;
  readable: boolean;
  note?: string | null;
}

export interface SkillLocation {
  agentId: string;
  path: string;
  scope: Scope;
  exists: boolean;
  readOnly: boolean;
  sharedWith: string[];
  installTarget: boolean;
  note?: string | null;
}

export interface AgentInfo {
  agentId: string;
  displayName: string;
  status: DetectionStatus;
  installed: boolean;
  configured: boolean;
  cliPath?: string | null;
  cliVersion?: string | null;
  configDir?: string | null;
  customPaths: boolean;
  evidence: string[];
  message?: string | null;
  detectedAt: string;
  capabilities: AgentCapabilities;
  configLocations: ConfigLocation[];
  skillLocations: SkillLocation[];
  skillCount: number;
  mcpCount: number;
}

export interface ConfigIssue {
  severity: Severity;
  path: string;
  message: string;
}

export interface ValidationReport {
  agentId: string;
  checkedAt: string;
  ok: boolean;
  issues: ConfigIssue[];
}

export type Severity = "critical" | "high" | "medium" | "low" | "informational";
export type FindingKind = "confirmed" | "heuristic" | "unscanned" | "unsupported";

export interface SecurityFinding {
  ruleId: string;
  severity: Severity;
  kind: FindingKind;
  category: string;
  filePath: string;
  lineNumber?: number | null;
  evidence: string;
  explanation: string;
  recommendation: string;
  ruleVersion: string;
  blocking: boolean;
}

export interface ScanReport {
  target: string;
  scannedAt: string;
  rulesVersion: string;
  findings: SecurityFinding[];
  filesScanned: number;
  bytesScanned: number;
  skippedFiles: number;
  limitations: string[];
  blocked: boolean;
}

export type PickKind = "file" | "folder" | "zip";
export type CopyStatus = "matches" | "modified" | "missing" | "unreadable" | "unsafe" | "unverified";

export interface FileChanges {
  added: number;
  changed: number;
  removed: number;
  files: { path: string; kind: "added" | "changed" | "removed" }[];
}

export interface CopyCheck {
  id: string;
  name: string;
  agentId: string;
  scope: Scope;
  target: string;
  version: string | null;
  installedAt: string | null;
  recordedHash: string | null;
  currentHash: string | null;
  status: CopyStatus;
  libraryStatus: CopyStatus;
  localChanges: FileChanges | null;
  candidateChanges: FileChanges | null;
}

export interface CopyReport {
  checkedAt: string;
  candidate: { name: string; version: string | null; contentHash: string } | null;
  copies: CopyCheck[];
}

export interface SkillFileEntry {
  relativePath: string;
  size: number;
  sha256: string;
  executable: boolean;
}

export interface InstalledSkill {
  id: string;
  name: string;
  description: string;
  version?: string | null;
  license?: string | null;
  directory: string;
  skillMdPath: string;
  agentId: string;
  scope: Scope;
  workspace?: string | null;
  sharedWith: string[];
  readOnly: boolean;
  managed: boolean;
  contentHash?: string | null;
  valid: boolean;
  warnings: string[];
  filesCount: number;
  sizeBytes: number;
  metadata: Record<string, unknown>;
}

export interface SkillSummary {
  id: string;
  name: string;
  description: string;
  versionLabel: string;
  contentHash?: string | null;
  source: string;
  license?: string | null;
  categoryTags: string[];
  securityStatus: "blocked" | "findings" | "clean" | "unscanned" | string;
  securityFindings?: number | null;
  installations: InstalledSkill[];
  managedInstallationIds: string[];
}

export interface SkillCandidate {
  id: string;
  name: string;
  description: string;
  versionLabel?: string | null;
  relativePath: string;
  contentHash?: string | null;
  fileCount: number;
  sizeBytes: number;
  valid: boolean;
  warnings: string[];
}

export interface SourceInspection {
  inspectionId: string;
  sourceKind: "local" | "zip" | "github" | string;
  sourceDisplay: string;
  sourceUrl?: string | null;
  sourcePath?: string | null;
  gitRef?: string | null;
  commitSha?: string | null;
  candidates: SkillCandidate[];
  warnings: string[];
}

export type SkillSourceInput =
  | { kind: "local"; path: string }
  | { kind: "zip"; path: string }
  | { kind: "github"; url: string; gitRef?: string | null; subdir?: string | null };

export interface SkillInstallPlanRequest {
  inspectionId: string;
  candidateIds: string[];
  agentIds: string[];
  scope: Scope;
  workspace?: string | null;
  overwrite: boolean;
}

export interface SkillDistributionRequest {
  skillName: string;
  contentHash: string;
  agentIds: string[];
  scope: Scope;
  workspace?: string | null;
  overwrite: boolean;
}

export interface SkillRemovePlanRequest {
  skillName: string;
  contentHash?: string | null;
  agentIds?: string[] | null;
}

export interface SkillScanRequest {
  directory: string;
  workspace?: string | null;
}

export type McpTransport = "stdio" | "http" | "sse" | "ws" | "unknown";

export interface McpBindingView {
  agentId: string;
  scope: Scope;
  configPath: string;
  exists: boolean;
  readable: boolean;
  enabled: boolean;
}

export interface McpToolInfo {
  name: string;
  description?: string | null;
  inputSchema: unknown;
}

export interface McpResourceInfo {
  uri: string;
  name: string;
  description?: string | null;
  mimeType?: string | null;
}

export interface McpPromptInfo {
  name: string;
  description?: string | null;
}

export interface McpTestResult {
  serverId: string;
  serverName: string;
  agentId: string;
  transport: McpTransport;
  ok: boolean;
  errorKind?: string | null;
  message?: string | null;
  protocolVersion?: string | null;
  serverNameReported?: string | null;
  serverVersion?: string | null;
  capabilities: string[];
  tools: McpToolInfo[];
  resources: McpResourceInfo[];
  prompts: McpPromptInfo[];
  initMs?: number | null;
  totalMs: number;
  testedAt: string;
}

export interface McpServerView {
  id: string;
  name: string;
  description?: string | null;
  transport: McpTransport;
  command?: string | null;
  argsPreview: string[];
  cwd?: string | null;
  url?: string | null;
  envKeys: string[];
  headerKeys: string[];
  enabled: boolean;
  targetAgents: string[];
  bindings: McpBindingView[];
  configStatus: string;
  lastTest?: McpTestResult | null;
}

export interface McpImportServerPreview {
  name: string;
  transport: McpTransport;
  command?: string | null;
  argsPreview: string[];
  cwd?: string | null;
  url?: string | null;
  envKeys: string[];
  headerKeys: string[];
  extraKeys: string[];
  enabled: boolean;
}

export interface McpImportPreview {
  importId: string;
  servers: McpImportServerPreview[];
  warnings: string[];
}

export interface McpImportPlanRequest {
  importId: string;
  serverNames: string[];
  agentIds: string[];
  scope: Scope;
  workspace?: string | null;
}

export interface McpRemovePlanRequest {
  serverName: string;
  agentIds: string[];
  scope: Scope;
  workspace?: string | null;
}

export interface McpTestRequest {
  serverName: string;
  agentId: string;
  scope: Scope;
  workspace?: string | null;
}

export type PlanAction = "create" | "modify" | "delete";

export interface PlannedChange {
  path: string;
  action: PlanAction;
  summary: string;
  originalHash?: string | null;
  newHash?: string | null;
  diff?: string | null;
  sensitive: boolean;
  size: number;
  mode?: number | null;
}

export interface OperationPlan {
  id: string;
  kind: "skillInstall" | "skillRemove" | "mcpChange" | "backupRestore" | "generic";
  summary: string;
  agentIds: string[];
  createdAt: string;
  expiresAt: string;
  changes: PlannedChange[];
  warnings: string[];
  securityReport?: ScanReport | null;
  metadata: Record<string, unknown>;
}

export interface ExecutionResult {
  planId: string;
  status: string;
  changedFiles: string[];
  backupIds: string[];
  rolledBack: boolean;
  message: string;
}

export interface BackupRecord {
  id: string;
  transactionId?: string | null;
  operationId?: string | null;
  sourceAgent?: string | null;
  originalPath?: string | null;
  trigger: string;
  fileCount: number;
  totalBytes: number;
  createdAt: string;
  restoreStatus: string;
  manifestPath: string;
  storagePath: string;
}

export interface OperationRecord {
  id: string;
  operationType: string;
  status: string;
  summary: string;
  progressCompleted?: number | null;
  progressTotal?: number | null;
  errorCode?: string | null;
  errorMessage?: string | null;
  transactionId?: string | null;
  startedAt: string;
  completedAt?: string | null;
}

export interface DashboardStats {
  agentsDetected: number;
  skillsInstalled: number;
  mcpConfigured: number;
  securityFindings: number;
  criticalFindings: number;
  backups: number;
  pendingUpdates?: number | null;
  lastScanAt?: string | null;
}

export interface SecuritySummary {
  totalFindings: number;
  blockingFindings: number;
  bySeverity: Record<string, number>;
  lastScanAt?: string | null;
}

export interface ToolDiagnostic {
  id: string;
  displayName: string;
  executable: string;
  installed: boolean;
  version?: string | null;
  path?: string | null;
  executableOk: boolean;
  message?: string | null;
  installUrl: string;
  installHint: string;
}

export interface AppInfo {
  name: string;
  version: string;
  dataDir: string;
  licenseNote: string;
  namingNote: string;
  networkPolicy: string;
}

export interface SkillInstallationView {
  id: string;
  skillId: string;
  name: string;
  version?: string | null;
  sourceType: string;
  sourceUrl?: string | null;
  versionLabel?: string | null;
  contentHash?: string | null;
  agentId: string;
  scope: Scope;
  workspace?: string | null;
  targetPath: string;
  managementMode: string;
  status: string;
  installedAt?: string | null;
}

export interface GitHubRepository {
  id: number;
  name: string;
  fullName: string;
  htmlUrl: string;
  description?: string | null;
  stars: number;
  forks: number;
  language?: string | null;
  updatedAt?: string | null;
  defaultBranch?: string | null;
  license?: string | null;
  topics: string[];
  archived: boolean;
}

export interface GitHubSearchResponse {
  query: string;
  page: number;
  perPage: number;
  totalCount: number;
  incompleteResults: boolean;
  items: GitHubRepository[];
}

export type TaskPermissionMode = "readOnly" | "workspaceWrite";

export interface TaskAgentInfo {
  agentId: string;
  displayName: string;
  available: boolean;
  cliPath?: string | null;
  reasonCode?: string | null;
}

export interface TaskDefinitionRequest {
  title: string;
  domain: string;
  agentId: string;
  prompt: string;
}

export interface StartTaskRunRequest {
  goal: string;
  workspace: string;
  permissionMode: TaskPermissionMode;
  tasks: TaskDefinitionRequest[];
}

export type TaskStatus = "pending" | "running" | "cancelling" | "cancelled" | "timedOut" | "completed" | "failed";
export type TaskRunStatus = "running" | "cancelled" | "completed" | "failed";

export interface TaskItemState {
  id: string;
  title: string;
  domain: string;
  agentId: string;
  agentName: string;
  status: TaskStatus;
  output: string;
  outputTruncated: boolean;
  error?: string | null;
  exitCode?: number | null;
  startedAt?: string | null;
  finishedAt?: string | null;
  durationMs?: number | null;
}

export interface TaskRunSummary {
  id: string;
  goal: string;
  status: TaskRunStatus;
  revision: number;
  createdAt: string;
  finishedAt?: string | null;
  taskCount: number;
  finishedCount: number;
}

export interface TaskRunState {
  revision: number;
  timeoutSecs: number | null;
  id: string;
  goal: string;
  workspace: string;
  permissionMode: TaskPermissionMode;
  status: TaskRunStatus;
  createdAt: string;
  finishedAt?: string | null;
  tasks: TaskItemState[];
}

export type ManagerProviderId = "openai" | "anthropic" | "gemini";

export interface ManagerProviderInfo {
  id: ManagerProviderId;
  label: string;
  envKeys: string[];
  defaultBaseUrl: string;
  available: boolean;
}

export interface ManagerPlanRequest {
  provider: ManagerProviderId;
  model: string;
  apiKey?: string | null;
  baseUrl?: string | null;
  goal: string;
  workspace: string;
  permissionMode: TaskPermissionMode;
}

export interface ManagerPlan {
  summary: string;
  provider: ManagerProviderId;
  model: string;
  tasks: TaskDefinitionRequest[];
}
