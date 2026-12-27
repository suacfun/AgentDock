import { useMemo, useState } from "react";
import { useNavigate } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Bot, Play, Plus, RefreshCw, Sparkles, Trash2, Workflow } from "lucide-react";
import { useTranslation } from "react-i18next";
import { api, normalizeError } from "../../services/ipc";
import { useCurrentWorkspace } from "../../services/hooks";
import { useUiStore } from "../../stores/ui";
import type {
  TaskAgentInfo,
  TaskPermissionMode,
  TaskRunState,
  TaskRunStatus,
  TaskStatus,
} from "../../types/api";
import {
  Badge,
  Button,
  ErrorBox,
  LoadingBlock,
  PageHeader,
  Spinner,
  formatDateTime,
  type BadgeTone,
} from "../../components/ui";

type TaskDomain = "coding" | "frontend" | "review" | "testing" | "docs" | "refactor" | "research" | "debug";

interface TaskDraft {
  key: string;
  title: string;
  domain: TaskDomain;
  agentId: string;
  prompt: string;
}

const DOMAINS: TaskDomain[] = ["coding", "frontend", "review", "testing", "docs", "refactor", "research", "debug"];

const DOMAIN_PREFERENCES: Record<TaskDomain, string[]> = {
  coding: ["codex", "cursor", "claude-code"],
  frontend: ["cursor", "claude-code", "codex"],
  review: ["claude-code", "codex", "cursor"],
  testing: ["codex", "claude-code", "cursor"],
  docs: ["claude-code", "codex", "cursor"],
  refactor: ["cursor", "claude-code", "codex"],
  research: ["claude-code", "codex", "cursor"],
  debug: ["codex", "claude-code", "cursor"],
};

let nextRowId = 0;

function newDraft(domain: TaskDomain, agentId: string): TaskDraft {
  nextRowId += 1;
  return {
    key: `task-draft-${nextRowId}`,
    title: "",
    domain,
    agentId,
    prompt: "",
  };
}

function runTone(status: TaskRunStatus): BadgeTone {
  if (status === "completed") return "success";
  if (status === "failed") return "danger";
  return "accent";
}

function taskTone(status: TaskStatus): BadgeTone {
  if (status === "completed") return "success";
  if (status === "failed") return "danger";
  if (status === "running") return "accent";
  return "muted";
}

function formatDuration(milliseconds: number): string {
  if (milliseconds < 1000) return `${milliseconds} ms`;
  return `${(milliseconds / 1000).toFixed(1)} s`;
}

export function TasksPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const workspace = useCurrentWorkspace();
  const queryClient = useQueryClient();
  const pushToast = useUiStore((state) => state.pushToast);
  const [goal, setGoal] = useState("");
  const [permissionMode, setPermissionMode] = useState<TaskPermissionMode>("workspaceWrite");
  const [rows, setRows] = useState<TaskDraft[]>([]);
  const [runId, setRunId] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const agents = useQuery({
    queryKey: ["task-agents"],
    queryFn: api.tasks.agents,
    staleTime: 30_000,
  });
  const runs = useQuery({
    queryKey: ["task-runs"],
    queryFn: api.tasks.runs,
    refetchInterval: 4_000,
  });

  const availableAgents = useMemo(
    () => (agents.data ?? []).filter((agent) => agent.available),
    [agents.data],
  );

  const selectedRunId = runId ?? runs.data?.[0]?.id ?? null;
  const runQuery = useQuery({
    queryKey: ["task-run", selectedRunId],
    queryFn: () => api.tasks.run(selectedRunId ?? ""),
    enabled: Boolean(selectedRunId),
    refetchInterval: (query) => {
      const data = query.state.data;
      return data?.status === "running" ? 1_000 : false;
    },
  });
  const shownRun = runQuery.data ?? runs.data?.find((run) => run.id === selectedRunId) ?? null;

  const chooseAgent = (domain: TaskDomain): string => {
    for (const candidate of DOMAIN_PREFERENCES[domain]) {
      const found = availableAgents.find((agent) => agent.agentId === candidate);
      if (found) return found.agentId;
    }
    return availableAgents[0]?.agentId ?? "";
  };

  const addTask = (domain: TaskDomain = "coding") => {
    setRows((current) => [...current, newDraft(domain, chooseAgent(domain))]);
    setError(null);
  };

  const updateRow = (key: string, patch: Partial<TaskDraft>) => {
    setRows((current) => current.map((row) => (row.key === key ? { ...row, ...patch } : row)));
  };

  const changeDomain = (row: TaskDraft, domain: TaskDomain) => {
    const agentId = chooseAgent(domain);
    updateRow(row.key, { domain, agentId });
  };

  const autoAssign = () => {
    setRows((current) => current.map((row) => ({ ...row, agentId: chooseAgent(row.domain) })));
  };

  const removeRow = (key: string) => {
    setRows((current) => current.filter((row) => row.key !== key));
  };

  const startRun = async () => {
    setError(null);
    if (!goal.trim()) {
      setError(t("tasks.goalRequired"));
      return;
    }
    if (!workspace) {
      setError(t("tasks.workspaceRequired"));
      return;
    }
    if (rows.length === 0) {
      setError(t("tasks.tasksRequired"));
      return;
    }
    if (rows.some((row) => !row.title.trim() || !row.prompt.trim() || !row.agentId)) {
      setError(t("tasks.taskInvalid"));
      return;
    }
    setBusy(true);
    try {
      const run = await api.tasks.start({
        goal: goal.trim(),
        workspace,
        permissionMode,
        tasks: rows.map((row) => ({
          title: row.title.trim(),
          domain: row.domain,
          agentId: row.agentId,
          prompt: row.prompt.trim(),
        })),
      });
      setRunId(run.id);
      queryClient.setQueryData(["task-run", run.id], run);
      await queryClient.invalidateQueries({ queryKey: ["task-runs"] });
      pushToast({ kind: "success", title: t("tasks.runTitle"), message: t("tasks.taskCount", { count: run.tasks.length }) });
    } catch (startError) {
      const message = normalizeError(startError).message;
      setError(message);
      pushToast({ kind: "error", title: t("errors.actionFailed"), message });
    } finally {
      setBusy(false);
    }
  };

  const reasonLabel = (agent: TaskAgentInfo) =>
    agent.reasonCode === "cursorAgentMissing" ? t("tasks.cursorAgentMissing") : t("tasks.cliMissing");

  return (
    <div className="page">
      <PageHeader
        title={t("tasks.title")}
        subtitle={t("tasks.subtitle")}
        actions={
          <Button onClick={() => void agents.refetch()}>
            <RefreshCw /> {t("tasks.refresh")}
          </Button>
        }
      />

      {agents.isLoading ? <LoadingBlock /> : null}
      {agents.isError ? <ErrorBox message={normalizeError(agents.error).message} /> : null}
      {agents.data ? (
        <div className="panel" style={{ marginBottom: 14 }}>
          <div className="panel-body">
            <div className="row wrap" style={{ marginBottom: 8 }}>
              <Badge tone={availableAgents.length > 0 ? "success" : "danger"}>
                <Bot size={12} /> {t("tasks.availableSummary", { available: availableAgents.length, total: agents.data.length })}
              </Badge>
              {agents.data.map((agent) => (
                <Badge key={agent.agentId} tone={agent.available ? "success" : "muted"} title={agent.cliPath ?? undefined}>
                  {agent.displayName}
                  {agent.available ? "" : ` · ${t("tasks.unavailable")}`}
                </Badge>
              ))}
            </div>
            {agents.data.map((agent) =>
              agent.available ? null : (
                <div className="text-xs muted" key={`reason-${agent.agentId}`}>
                  {agent.displayName}: {reasonLabel(agent)}
                </div>
              ),
            )}
            {availableAgents.length === 0 ? <div className="warning-box">{t("tasks.noAgents")}</div> : null}
          </div>
        </div>
      ) : null}

      <section className="panel" style={{ marginBottom: 14 }}>
        <div className="panel-body">
          <div className="field">
            <label className="label" htmlFor="tasks-goal">{t("tasks.goalLabel")}</label>
            <textarea
              id="tasks-goal"
              className="textarea"
              rows={3}
              value={goal}
              onChange={(event) => setGoal(event.target.value)}
              placeholder={t("tasks.goalPlaceholder")}
            />
          </div>
          <div className="field-row">
            <div className="field" style={{ marginBottom: 0 }}>
              <span className="label">{t("tasks.workspaceLabel")}</span>
              {workspace ? (
                <div className="info-box mono text-xs break">{workspace}</div>
              ) : (
                <div className="warning-box">
                  <div>{t("tasks.noWorkspace")}</div>
                  <div style={{ marginTop: 8 }}>
                    <Button size="sm" variant="primary" onClick={() => navigate("/settings")}>
                      {t("tasks.openSettings")}
                    </Button>
                  </div>
                </div>
              )}
            </div>
            <div className="field" style={{ marginBottom: 0 }}>
              <label className="label" htmlFor="tasks-permission">{t("tasks.permissionLabel")}</label>
              <select
                id="tasks-permission"
                className="select"
                value={permissionMode}
                onChange={(event) => setPermissionMode(event.target.value as TaskPermissionMode)}
              >
                <option value="readOnly">{t("tasks.readOnly")}</option>
                <option value="workspaceWrite">{t("tasks.workspaceWrite")}</option>
              </select>
              <div className="field-hint">
                {permissionMode === "readOnly" ? t("tasks.readOnlyHint") : t("tasks.workspaceWriteHint")}
              </div>
            </div>
          </div>
          <div className={permissionMode === "workspaceWrite" ? "warning-box" : "info-box"} style={{ marginTop: 4 }}>
            {t("tasks.concurrencyHint")}
          </div>
        </div>
      </section>

      <section className="panel" style={{ marginBottom: 14 }}>
        <div className="panel-header">
          <span className="panel-title">{t("tasks.taskList")} ({rows.length})</span>
          <div className="row wrap">
            <Button size="sm" onClick={() => addTask()} disabled={rows.length >= 8}>
              <Plus /> {t("tasks.addTask")}
            </Button>
            <Button size="sm" onClick={autoAssign} disabled={rows.length === 0 || availableAgents.length === 0}>
              <Sparkles /> {t("tasks.autoAssign")}
            </Button>
          </div>
        </div>
        <div className="panel-body">
          {rows.length === 0 ? <div className="info-box">{t("tasks.emptyTasks")}</div> : null}
          <div className="stack">
            {rows.map((row, index) => (
              <div className="panel" key={row.key} style={{ background: "var(--panel-2)" }}>
                <div className="panel-body">
                  <div className="row-between" style={{ marginBottom: 8 }}>
                    <strong>#{index + 1}</strong>
                    <Button size="sm" variant="ghost" onClick={() => removeRow(row.key)}>
                      <Trash2 /> {t("tasks.removeTask")}
                    </Button>
                  </div>
                  <div className="field-row-3">
                    <div className="field" style={{ marginBottom: 0 }}>
                      <label className="label">{t("tasks.titleLabel")}</label>
                      <input
                        className="input"
                        value={row.title}
                        onChange={(event) => updateRow(row.key, { title: event.target.value })}
                        placeholder={t("tasks.titlePlaceholder")}
                      />
                    </div>
                    <div className="field" style={{ marginBottom: 0 }}>
                      <label className="label">{t("tasks.domainLabel")}</label>
                      <select
                        className="select"
                        value={row.domain}
                        onChange={(event) => changeDomain(row, event.target.value as TaskDomain)}
                      >
                        {DOMAINS.map((domain) => (
                          <option key={domain} value={domain}>{t(`tasks.domains.${domain}`)}</option>
                        ))}
                      </select>
                    </div>
                    <div className="field" style={{ marginBottom: 0 }}>
                      <label className="label">{t("tasks.agentLabel")}</label>
                      <select
                        className="select"
                        value={row.agentId}
                        onChange={(event) => updateRow(row.key, { agentId: event.target.value })}
                      >
                        <option value="">{t("tasks.selectAgent")}</option>
                        {(agents.data ?? []).map((agent) => (
                          <option key={agent.agentId} value={agent.agentId} disabled={!agent.available}>
                            {agent.displayName}{agent.available ? "" : ` · ${t("tasks.unavailable")}`}
                          </option>
                        ))}
                      </select>
                    </div>
                  </div>
                  <div className="field" style={{ marginBottom: 0, marginTop: 10 }}>
                    <label className="label">{t("tasks.promptLabel")}</label>
                    <textarea
                      className="textarea"
                      rows={3}
                      value={row.prompt}
                      onChange={(event) => updateRow(row.key, { prompt: event.target.value })}
                      placeholder={t("tasks.promptPlaceholder")}
                    />
                  </div>
                </div>
              </div>
            ))}
          </div>
          <div className="field-hint" style={{ marginTop: 10 }}>{t("tasks.assignmentHint")}</div>
          {error ? <div style={{ marginTop: 10 }}><ErrorBox message={error} /></div> : null}
          <div className="row" style={{ marginTop: 12 }}>
            <Button
              variant="primary"
              onClick={() => void startRun()}
              disabled={busy || rows.length === 0 || availableAgents.length === 0 || !workspace}
            >
              {busy ? <Spinner /> : <Play />} {busy ? t("tasks.starting") : t("tasks.run")}
            </Button>
          </div>
        </div>
      </section>

      {runQuery.isError ? <div style={{ marginBottom: 12 }}><ErrorBox message={normalizeError(runQuery.error).message} /></div> : null}

      {shownRun ? (
        <section className="panel" style={{ marginBottom: 14 }}>
          <div className="panel-header">
            <span className="panel-title">
              <Workflow size={14} style={{ verticalAlign: "middle", marginRight: 6 }} />
              {t("tasks.runTitle")}
            </span>
            <Badge tone={runTone(shownRun.status)}>{t(`tasks.runStatus.${shownRun.status}`)}</Badge>
          </div>
          <div className="panel-body">
            <div className="detail-section" style={{ marginTop: 0 }}>
              <div className="section-title">{t("tasks.goalLabel")}</div>
              <p className="text-sm" style={{ marginTop: 0 }}>{shownRun.goal}</p>
              <div className="scan-summary">
                <span><strong>{t("tasks.workspaceLabel")}:</strong> <span className="mono break">{shownRun.workspace}</span></span>
                <span><strong>{t("tasks.permissionLabel")}:</strong> {shownRun.permissionMode === "readOnly" ? t("tasks.permissionReadOnly") : t("tasks.permissionWorkspaceWrite")}</span>
                <span>{t("tasks.created", { date: formatDateTime(shownRun.createdAt) })}</span>
              </div>
            </div>
            <div className="stack">
              {shownRun.tasks.map((task) => (
                <div className="info-box" key={task.id}>
                  <div className="row wrap">
                    <strong>{task.title}</strong>
                    <Badge tone="accent">{task.agentName}</Badge>
                    <Badge>{t(`tasks.domains.${task.domain}`, { defaultValue: task.domain })}</Badge>
                    <Badge tone={taskTone(task.status)}>{t(`tasks.taskStatus.${task.status}`)}</Badge>
                    {task.exitCode != null ? <span className="text-xs muted">{t("tasks.exitCode")}: {task.exitCode}</span> : null}
                    {task.durationMs != null ? <span className="text-xs muted">{t("tasks.duration")}: {formatDuration(task.durationMs)}</span> : null}
                  </div>
                  {task.error ? <div className="error-box" style={{ marginTop: 8 }}>{task.error}</div> : null}
                  <details open={task.status === "running" || task.status === "failed" ? true : undefined} style={{ marginTop: 8 }}>
                    <summary className="clickable text-xs muted">{t("tasks.output")}</summary>
                    <pre className="code-block" style={{ maxHeight: 320, overflow: "auto", whiteSpace: "pre-wrap" }}>
                      {task.output || t("tasks.noOutput")}
                    </pre>
                    {task.outputTruncated ? <div className="text-xs muted">{t("tasks.outputTruncated")}</div> : null}
                  </details>
                </div>
              ))}
            </div>
          </div>
        </section>
      ) : null}

      <section className="panel">
        <div className="panel-header">
          <span className="panel-title">{t("tasks.historyTitle")}</span>
          <Button size="sm" variant="ghost" onClick={() => void runs.refetch()}>
            <RefreshCw /> {t("tasks.refreshHistory")}
          </Button>
        </div>
        <div className="panel-body">
          {runs.isLoading ? <LoadingBlock /> : null}
          {runs.isError ? <ErrorBox message={normalizeError(runs.error).message} /> : null}
          {runs.data && runs.data.length === 0 ? <div className="info-box">{t("tasks.historyEmpty")}</div> : null}
          {(runs.data ?? []).map((run: TaskRunState) => (
            <div className="list-row" key={run.id}>
              <div className="grow">
                <div className="list-row-title break">{run.goal}</div>
                <div className="list-row-meta">{formatDateTime(run.createdAt)} · {t("tasks.taskCount", { count: run.tasks.length })}</div>
              </div>
              <Badge tone={runTone(run.status)}>{t(`tasks.runStatus.${run.status}`)}</Badge>
              <Button size="sm" variant={run.id === selectedRunId ? "primary" : "default"} onClick={() => setRunId(run.id)}>
                {t("tasks.viewRun")}
              </Button>
            </div>
          ))}
        </div>
      </section>
    </div>
  );
}
