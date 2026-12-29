import { useMemo, useRef, useState } from "react";
import { useNavigate } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Bot, Play, Plus, RefreshCw, Sparkles, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { api, normalizeError } from "../../services/ipc";
import { queryKeys, useCurrentWorkspace, useTaskRuns } from "../../services/hooks";
import { useUiStore } from "../../stores/ui";
import type { StartTaskRunRequest, TaskAgentInfo, TaskPermissionMode } from "../../types/api";
import { Badge, Button, ConfirmDialog, ErrorBox, LoadingBlock, PageHeader, Spinner } from "../../components/ui";
import { TASK_DOMAINS, preferredAgentId, type TaskDomain } from "../../utils/taskDomains";
import { RunHistory } from "./RunHistory";

interface TaskDraft {
  key: string;
  title: string;
  domain: TaskDomain;
  agentId: string;
  prompt: string;
}

type TaskTemplateId = "reviewTests" | "reviewDocs" | "testsDocs";

interface TaskTemplateDefinition {
  titleKey: string;
  domain: TaskDomain;
  prompt: string;
}

const DOMAINS = TASK_DOMAINS;

const TASK_TEMPLATES: Record<TaskTemplateId, TaskTemplateDefinition[]> = {
  reviewTests: [
    {
      titleKey: "tasks.templateReview",
      domain: "review",
      prompt:
        "Review the current workspace changes for correctness, security, regressions, and missing tests. Do not modify files. Return prioritized findings with file references.",
    },
    {
      titleKey: "tasks.templateTests",
      domain: "testing",
      prompt:
        "Design and run relevant tests for the current changes. Report commands, results, and failures. Prefer fixing test files only and avoid unrelated production changes.",
    },
  ],
  reviewDocs: [
    {
      titleKey: "tasks.templateReview",
      domain: "review",
      prompt:
        "Review the current workspace changes for correctness, security, regressions, and missing tests. Do not modify files. Return prioritized findings with file references.",
    },
    {
      titleKey: "tasks.templateDocs",
      domain: "docs",
      prompt:
        "Update the relevant README, CHANGELOG, or user documentation to match the current changes. Keep all claims accurate and concise; do not modify code.",
    },
  ],
  testsDocs: [
    {
      titleKey: "tasks.templateTests",
      domain: "testing",
      prompt:
        "Design and run relevant tests for the current changes. Report commands, results, and failures. Prefer fixing test files only and avoid unrelated production changes.",
    },
    {
      titleKey: "tasks.templateDocs",
      domain: "docs",
      prompt:
        "Update the relevant README, CHANGELOG, or user documentation to match the current changes. Keep all claims accurate and concise; do not modify code.",
    },
  ],
};

const TASK_TEMPLATE_IDS: TaskTemplateId[] = ["reviewTests", "reviewDocs", "testsDocs"];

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

export function TasksPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const workspace = useCurrentWorkspace();
  const queryClient = useQueryClient();
  const pushToast = useUiStore((state) => state.pushToast);
  const [goal, setGoal] = useState("");
  const [permissionMode, setPermissionMode] = useState<TaskPermissionMode>("readOnly");
  const [rows, setRows] = useState<TaskDraft[]>([]);
  const [templateId, setTemplateId] = useState("");
  const [runId, setRunId] = useState<string | null>(null);
  const history = useRef<HTMLDivElement>(null);
  const [timeoutSecs, setTimeoutSecs] = useState<number | null>(null);
  const [pendingWrite, setPendingWrite] = useState<StartTaskRunRequest | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const agents = useQuery({
    queryKey: ["task-agents"],
    queryFn: api.tasks.agents,
    staleTime: 30_000,
  });
  const runs = useTaskRuns();
  const active = (runs.data ?? []).reduce((sum, run) => sum + run.taskCount - run.finishedCount, 0);
  const free = Math.max(0, 8 - active);

  const availableAgents = useMemo(
    () => (agents.data ?? []).filter((agent) => agent.available),
    [agents.data],
  );

  const selectRun = (id: string | null) => {
    setRunId(id);
    if (id) history.current?.scrollIntoView?.({ block: "start" });
  };

  const chooseAgent = (domain: TaskDomain): string => preferredAgentId(domain, availableAgents);

  const addTask = (domain: TaskDomain = "coding") => {
    setRows((current) => [...current, newDraft(domain, chooseAgent(domain))]);
    setError(null);
  };

  const addTemplate = (value: string) => {
    setTemplateId("");
    const template = TASK_TEMPLATES[value as TaskTemplateId];
    if (!template) return;
    setError(null);
    setRows((current) => {
      const room = Math.max(0, 8 - current.length);
      if (room === 0) return current;
      const additions = template.slice(0, room).map((definition) => ({
        ...newDraft(definition.domain, chooseAgent(definition.domain)),
        title: t(definition.titleKey),
        prompt: definition.prompt,
      }));
      return [...current, ...additions];
    });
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

  const startRun = () => {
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
    if (rows.some((row) => !availableAgents.some((agent) => agent.agentId === row.agentId))) {
      setError(t("tasks.agentGone"));
      return;
    }
    const request = {
      goal: goal.trim(),
      workspace,
      permissionMode,
      tasks: rows.map((row) => ({
        title: row.title.trim(),
        domain: row.domain,
        agentId: row.agentId,
        prompt: row.prompt.trim(),
      })),
    };
    if (permissionMode === "workspaceWrite") setPendingWrite(request);
    else void submit(request, false);
  };

  const submit = async (request: StartTaskRunRequest, confirmed: boolean) => {
    if (busy) return;
    setBusy(true);
    try {
      const run = await api.tasks.start(request, timeoutSecs, confirmed);
      await queryClient.invalidateQueries({ queryKey: queryKeys.taskRuns });
      selectRun(run.id);
      pushToast({ kind: "info", title: t("tasks.runStarted"), message: t("tasks.taskCount", { count: run.tasks.length }) });
    } catch (startError) {
      const message = normalizeError(startError).message;
      setError(message);
      pushToast({ kind: "error", title: t("errors.actionFailed"), message });
    } finally {
      setBusy(false);
      setPendingWrite(null);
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
              maxLength={2000}
              className="textarea"
              rows={3}
              value={goal}
              onChange={(event) => setGoal(event.target.value)}
              placeholder={t("tasks.goalPlaceholder")}
            />
          </div>
          <div className="field-row-3 task-fields">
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
            <div className="field">
              <label className="label" htmlFor="tasks-time-limit">{t("tasks.timeLimit")}</label>
              <select id="tasks-time-limit" className="select" value={timeoutSecs ?? 0}
                onChange={(event) => setTimeoutSecs(Number(event.target.value) || null)}>
                <option value={0}>{t("tasks.noLimit")}</option>
                {[1, 5, 15, 30, 60, 120].map((minutes) => (
                  <option key={minutes} value={minutes * 60}>{t("tasks.minutes", { count: minutes })}</option>
                ))}
              </select>
            </div>
          </div>
          <div className="field-hint">{t("tasks.safety")}</div>
          {permissionMode === "workspaceWrite" && <div className="warning-box">{t("tasks.concurrencyHint")}</div>}
        </div>
      </section>

      <section className="panel" style={{ marginBottom: 14 }}>
        <div className="panel-header">
          <span className="panel-title">{t("tasks.taskList")} ({rows.length})</span>
          <div className="row wrap">
            <select
              className="select"
              style={{ width: "auto", minWidth: 150 }}
              aria-label={t("tasks.quickTemplates")}
              value={templateId}
              disabled={rows.length >= 8}
              onChange={(event) => addTemplate(event.target.value)}
            >
              <option value="">{t("tasks.chooseTemplate")}</option>
              {TASK_TEMPLATE_IDS.map((id) => (
                <option key={id} value={id}>{t(`tasks.template${id[0].toUpperCase()}${id.slice(1)}`)}</option>
              ))}
            </select>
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
                    <strong>{t("tasks.taskNumber", { number: index + 1 })}</strong>
                    <Button size="sm" variant="ghost" onClick={() => removeRow(row.key)}>
                      <Trash2 /> {t("tasks.removeTask")}
                    </Button>
                  </div>
                  <div className="field-row-3 task-fields">
                    <div className="field" style={{ marginBottom: 0 }}>
                      <label className="label" htmlFor={row.key + "-title"}>{t("tasks.titleLabel")}</label>
                      <input
                        className="input"
                        id={row.key + "-title"} maxLength={200}
                        value={row.title}
                        onChange={(event) => updateRow(row.key, { title: event.target.value })}
                        placeholder={t("tasks.titlePlaceholder")}
                      />
                    </div>
                    <div className="field" style={{ marginBottom: 0 }}>
                      <label className="label" htmlFor={row.key + "-domain"}>{t("tasks.domainLabel")}</label>
                      <select
                        className="select"
                        id={row.key + "-domain"}
                        value={row.domain}
                        onChange={(event) => changeDomain(row, event.target.value as TaskDomain)}
                      >
                        {DOMAINS.map((domain) => (
                          <option key={domain} value={domain}>{t(`tasks.domains.${domain}`)}</option>
                        ))}
                      </select>
                    </div>
                    <div className="field" style={{ marginBottom: 0 }}>
                      <label className="label" htmlFor={row.key + "-agent"}>{t("tasks.agentLabel")}</label>
                      <select
                        className="select"
                        id={row.key + "-agent"}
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
                    <label className="label" htmlFor={row.key + "-prompt"}>{t("tasks.promptLabel")}</label>
                    <textarea
                      className="textarea"
                      rows={3}
                      id={row.key + "-prompt"} maxLength={20000}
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
              disabled={busy || rows.length === 0 || availableAgents.length === 0 || !workspace || rows.length > free}
            >
              {busy ? <Spinner /> : <Play />} {busy ? t("tasks.starting") : t("tasks.run")}
            </Button>
            <span className="text-xs muted">{t("tasks.capacity", { free })}</span>
          </div>
        </div>
      </section>

      <div ref={history}>
        <RunHistory runId={runId} onSelect={selectRun} />
      </div>
      <ConfirmDialog
        open={!!pendingWrite}
        danger
        title={t("tasks.confirmWrite")}
        description={t("tasks.confirmWriteBody", { workspace: pendingWrite?.workspace, count: pendingWrite?.tasks.length })}
        confirmLabel={t("tasks.workspaceWrite")}
        busy={busy}
        onClose={() => setPendingWrite(null)}
        onConfirm={() => { if (pendingWrite) void submit(pendingWrite, true); }}
      />
    </div>
  );
}
