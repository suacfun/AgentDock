import { useMemo, useRef, useState } from "react";
import { useNavigate } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Play, Plus, Sparkles, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { api, normalizeError } from "../../services/ipc";
import { queryKeys, useCurrentWorkspace } from "../../services/hooks";
import { useUiStore } from "../../stores/ui";
import type { ManagerPlanRequest, ManagerProviderId, TaskPermissionMode } from "../../types/api";
import { TASK_DOMAINS, preferredAgentId, type TaskDomain } from "../../utils/taskDomains";
import { Badge, Button, ConfirmDialog, ErrorBox, LoadingBlock, PageHeader, Spinner } from "../../components/ui";
import { RunHistory } from "../tasks/RunHistory";

interface ManagerDraft {
  key: string;
  title: string;
  domain: TaskDomain;
  agentId: string;
  prompt: string;
}

interface PlannedContext {
  goal: string;
  workspace: string;
  permissionMode: TaskPermissionMode;
}

const PROVIDER_IDS: ManagerProviderId[] = ["openai", "anthropic", "gemini"];

let nextManagerRowId = 0;

function newManagerDraft(agentId: string): ManagerDraft {
  nextManagerRowId += 1;
  return {
    key: `manager-task-${nextManagerRowId}`,
    title: "",
    domain: "coding",
    agentId,
    prompt: "",
  };
}

export function ManagerPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const workspace = useCurrentWorkspace();
  const queryClient = useQueryClient();
  const pushToast = useUiStore((state) => state.pushToast);
  const [providerId, setProviderId] = useState<ManagerProviderId>("openai");
  const [model, setModel] = useState("");
  const [apiKey, setApiKey] = useState("");
  const [baseUrl, setBaseUrl] = useState("");
  const [goal, setGoal] = useState("");
  const [permissionMode, setPermissionMode] = useState<TaskPermissionMode>("readOnly");
  const [timeoutSecs, setTimeoutSecs] = useState<number | null>(null);
  const [summary, setSummary] = useState("");
  const [drafts, setDrafts] = useState<ManagerDraft[]>([]);
  const [plannedContext, setPlannedContext] = useState<PlannedContext | null>(null);
  const [planning, setPlanning] = useState(false);
  const [dispatching, setDispatching] = useState(false);
  const [runId, setRunId] = useState<string | null>(null);
  const [confirmWrite, setConfirmWrite] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const monitor = useRef<HTMLDivElement>(null);

  const providers = useQuery({
    queryKey: ["manager-providers"],
    queryFn: api.manager.providers,
    staleTime: 30_000,
  });
  const agents = useQuery({
    queryKey: ["task-agents"],
    queryFn: api.tasks.agents,
    staleTime: 30_000,
  });
  const availableAgents = useMemo(
    () => (agents.data ?? []).filter((agent) => agent.available),
    [agents.data],
  );
  const providerInfo = providers.data?.find((provider) => provider.id === providerId);
  const contextStale =
    plannedContext !== null &&
    (plannedContext.goal !== goal.trim() ||
      plannedContext.workspace !== workspace ||
      plannedContext.permissionMode !== permissionMode);

  const changeProvider = (id: ManagerProviderId) => {
    setProviderId(id);
    setModel("");
    setBaseUrl("");
    setApiKey("");
  };

  const updateDraft = (key: string, patch: Partial<ManagerDraft>) => {
    setDrafts((current) => current.map((draft) => (draft.key === key ? { ...draft, ...patch } : draft)));
  };

  const addDraft = () => {
    if (drafts.length >= 8) return;
    setDrafts((current) => [...current, newManagerDraft(preferredAgentId("coding", availableAgents))]);
  };

  const removeDraft = (key: string) => {
    setDrafts((current) => current.filter((draft) => draft.key !== key));
  };

  const generate = async () => {
    setError(null);
    if (!goal.trim()) {
      setError(t("manager.goalRequired"));
      return;
    }
    if (!workspace) {
      setError(t("manager.workspaceRequired"));
      return;
    }
    if (!model.trim()) {
      setError(t("manager.modelRequired"));
      return;
    }
    if (availableAgents.length === 0) {
      setError(t("manager.noAgents"));
      return;
    }
    if (planning) return;
    setPlanning(true);
    try {
      const request: ManagerPlanRequest = {
        provider: providerId,
        model: model.trim(),
        apiKey: apiKey.trim() || null,
        baseUrl: baseUrl.trim() || null,
        goal: goal.trim(),
        workspace,
        permissionMode,
      };
      const plan = await api.manager.plan(request);
      setSummary(plan.summary);
      setDrafts(
        plan.tasks.map((task) => ({
          ...newManagerDraft(task.agentId),
          title: task.title,
          domain: TASK_DOMAINS.includes(task.domain as TaskDomain) ? (task.domain as TaskDomain) : "coding",
          agentId: task.agentId,
          prompt: task.prompt,
        })),
      );
      setPlannedContext({ goal: goal.trim(), workspace, permissionMode });
      setConfirmWrite(false);
      setApiKey("");
      pushToast({
        kind: "success",
        title: t("manager.planned"),
        message: t("manager.plannedTasks", { count: plan.tasks.length }),
      });
    } catch (planError) {
      const message = normalizeError(planError).message;
      setError(message);
      pushToast({ kind: "error", title: t("errors.actionFailed"), message });
    } finally {
      setPlanning(false);
    }
  };

  const dispatch = async (confirmed: boolean) => {
    setError(null);
    if (!plannedContext) {
      setError(t("manager.planRequired"));
      return;
    }
    if (contextStale) {
      setError(t("manager.planStale"));
      return;
    }
    if (drafts.length === 0) {
      setError(t("manager.taskInvalid"));
      return;
    }
    if (drafts.some((draft) => !draft.title.trim() || !draft.prompt.trim())) {
      setError(t("manager.taskInvalid"));
      return;
    }
    if (drafts.some((draft) => !availableAgents.some((agent) => agent.agentId === draft.agentId))) {
      setError(t("manager.agentGone"));
      return;
    }
    if (plannedContext.permissionMode === "workspaceWrite" && !confirmed) {
      setConfirmWrite(true);
      return;
    }
    if (dispatching) return;
    setDispatching(true);
    try {
      const run = await api.tasks.start(
        {
          goal: plannedContext.goal,
          workspace: plannedContext.workspace,
          permissionMode: plannedContext.permissionMode,
          tasks: drafts.map((draft) => ({
            title: draft.title.trim(),
            domain: draft.domain,
            agentId: draft.agentId,
            prompt: draft.prompt.trim(),
          })),
        },
        timeoutSecs,
        confirmed,
      );
      setRunId(run.id);
      await queryClient.invalidateQueries({ queryKey: queryKeys.taskRuns });
      pushToast({ kind: "success", title: t("manager.dispatched"), message: t("manager.plannedTasks", { count: run.tasks.length }) });
      window.setTimeout(() => monitor.current?.scrollIntoView?.({ behavior: "smooth", block: "start" }), 100);
    } catch (dispatchError) {
      const message = normalizeError(dispatchError).message;
      setError(message);
      pushToast({ kind: "error", title: t("errors.actionFailed"), message });
    } finally {
      setDispatching(false);
      setConfirmWrite(false);
    }
  };

  return (
    <div className="page">
      <PageHeader title={t("manager.title")} subtitle={t("manager.subtitle")} />

      <section className="panel" style={{ marginBottom: 14 }}>
        <div className="panel-header">
          <span className="panel-title">{t("manager.aiSettings")}</span>
          {providers.data ? (
            <Badge tone={providerInfo?.available ? "success" : "muted"}>
              {providerInfo?.available ? t("manager.envConfigured") : t("manager.envMissing")}
            </Badge>
          ) : null}
        </div>
        <div className="panel-body">
          <div className="field-row-3">
            <div className="field" style={{ marginBottom: 0 }}>
              <label className="label" htmlFor="manager-provider">{t("manager.providerLabel")}</label>
              <select
                id="manager-provider"
                className="select"
                value={providerId}
                onChange={(event) => changeProvider(event.target.value as ManagerProviderId)}
              >
                {PROVIDER_IDS.map((id) => (
                  <option key={id} value={id}>{t(`manager.providers.${id}`)}</option>
                ))}
              </select>
            </div>
            <div className="field" style={{ marginBottom: 0 }}>
              <label className="label" htmlFor="manager-model">{t("manager.modelLabel")}</label>
              <input
                id="manager-model"
                className="input"
                value={model}
                onChange={(event) => setModel(event.target.value)}
                placeholder={t("manager.modelPlaceholder")}
                autoComplete="off"
              />
            </div>
            <div className="field" style={{ marginBottom: 0 }}>
              <label className="label" htmlFor="manager-base-url">{t("manager.baseUrlLabel")}</label>
              <input
                id="manager-base-url"
                className="input"
                value={baseUrl}
                onChange={(event) => setBaseUrl(event.target.value)}
                placeholder={providerInfo?.defaultBaseUrl ?? ""}
                autoComplete="off"
              />
            </div>
          </div>
          <div className="field" style={{ marginTop: 10, marginBottom: 0 }}>
            <label className="label" htmlFor="manager-api-key">{t("manager.apiKeyLabel")}</label>
            <input
              id="manager-api-key"
              className="input"
              type="password"
              value={apiKey}
              onChange={(event) => setApiKey(event.target.value)}
              placeholder={t("manager.apiKeyPlaceholder")}
              autoComplete="new-password"
              spellCheck={false}
            />
            <div className="field-hint">{t("manager.providerHint")}</div>
            {providerInfo ? (
              <div className="field-hint">{t("manager.apiKeyHint", { env: providerInfo.envKeys.join(", ") })}</div>
            ) : null}
          </div>
          {providers.isLoading ? <LoadingBlock /> : null}
          {providers.isError ? <ErrorBox message={normalizeError(providers.error).message} /> : null}
          {agents.isError ? <ErrorBox message={normalizeError(agents.error).message} /> : null}
        </div>
      </section>

      <section className="panel" style={{ marginBottom: 14 }}>
        <div className="panel-header">
          <span className="panel-title">{t("manager.goalLabel")}</span>
          <Button variant="primary" onClick={() => void generate()} disabled={planning || availableAgents.length === 0 || !workspace}>
            {planning ? <Spinner /> : <Sparkles />} {planning ? t("manager.generating") : t("manager.generate")}
          </Button>
        </div>
        <div className="panel-body">
          <div className="field">
            <label className="label" htmlFor="manager-goal">{t("manager.goalLabel")}</label>
            <textarea
              id="manager-goal"
              className="textarea"
              rows={4}
              maxLength={8000}
              value={goal}
              onChange={(event) => setGoal(event.target.value)}
              placeholder={t("manager.goalPlaceholder")}
            />
          </div>
          <div className="field-row-3">
            <div className="field" style={{ marginBottom: 0 }}>
              <span className="label">{t("manager.workspaceLabel")}</span>
              {workspace ? (
                <div className="info-box mono text-xs break">{workspace}</div>
              ) : (
                <div className="warning-box">
                  <div>{t("manager.noWorkspace")}</div>
                  <div style={{ marginTop: 8 }}>
                    <Button size="sm" variant="primary" onClick={() => navigate("/settings")}>{t("manager.openSettings")}</Button>
                  </div>
                </div>
              )}
            </div>
            <div className="field" style={{ marginBottom: 0 }}>
              <label className="label" htmlFor="manager-permission">{t("manager.permissionLabel")}</label>
              <select
                id="manager-permission"
                className="select"
                value={permissionMode}
                onChange={(event) => setPermissionMode(event.target.value as TaskPermissionMode)}
              >
                <option value="readOnly">{t("manager.readOnly")}</option>
                <option value="workspaceWrite">{t("manager.workspaceWrite")}</option>
              </select>
              <div className="field-hint">
                {permissionMode === "readOnly" ? t("manager.readOnlyHint") : t("manager.workspaceWriteHint")}
              </div>
            </div>
            <div className="field" style={{ marginBottom: 0 }}>
              <label className="label" htmlFor="manager-time-limit">{t("manager.timeLimit")}</label>
              <select
                id="manager-time-limit"
                className="select"
                value={timeoutSecs ?? 0}
                onChange={(event) => setTimeoutSecs(Number(event.target.value) || null)}
              >
                <option value={0}>{t("manager.noLimit")}</option>
                {[1, 5, 15, 30, 60, 120].map((minutes) => (
                  <option key={minutes} value={minutes * 60}>{t("manager.minutes", { count: minutes })}</option>
                ))}
              </select>
            </div>
          </div>
          {availableAgents.length === 0 && !agents.isLoading ? <div className="warning-box">{t("manager.noAgents")}</div> : null}
          {error ? <div style={{ marginTop: 10 }}><ErrorBox message={error} /></div> : null}
        </div>
      </section>

      {plannedContext ? (
        <section className="panel" style={{ marginBottom: 14 }}>
          <div className="panel-header">
            <span className="panel-title">{t("manager.planTitle")} · {t("manager.plannedTasks", { count: drafts.length })}</span>
            <Button size="sm" onClick={addDraft} disabled={drafts.length >= 8}>
              <Plus /> {t("manager.addTask")}
            </Button>
          </div>
          <div className="panel-body stack">
            <div className="info-box">
              <div className="row wrap" style={{ marginBottom: 6 }}>
                <strong>{t("manager.summaryLabel")}</strong>
              </div>
              <div className="break">{summary}</div>
            </div>
            <div className="field-hint">{t("manager.planHint")}</div>
            {contextStale ? <div className="warning-box">{t("manager.planStale")}</div> : null}
            {drafts.map((draft, index) => (
              <div className="panel" key={draft.key} style={{ background: "var(--panel-2)" }}>
                <div className="panel-body">
                  <div className="row-between" style={{ marginBottom: 8 }}>
                    <strong>{t("tasks.taskNumber", { number: index + 1 })}</strong>
                    <Button size="sm" variant="ghost" onClick={() => removeDraft(draft.key)}>
                      <Trash2 /> {t("manager.removeTask")}
                    </Button>
                  </div>
                  <div className="field-row-3 task-fields">
                    <div className="field" style={{ marginBottom: 0 }}>
                      <label className="label" htmlFor={draft.key + "-title"}>{t("manager.taskTitle")}</label>
                      <input
                        id={draft.key + "-title"}
                        className="input"
                        maxLength={200}
                        value={draft.title}
                        onChange={(event) => updateDraft(draft.key, { title: event.target.value })}
                      />
                    </div>
                    <div className="field" style={{ marginBottom: 0 }}>
                      <label className="label" htmlFor={draft.key + "-domain"}>{t("manager.taskDomain")}</label>
                      <select
                        id={draft.key + "-domain"}
                        className="select"
                        value={draft.domain}
                        onChange={(event) => updateDraft(draft.key, { domain: event.target.value as TaskDomain })}
                      >
                        {TASK_DOMAINS.map((domain) => (
                          <option key={domain} value={domain}>{t(`tasks.domains.${domain}`)}</option>
                        ))}
                      </select>
                    </div>
                    <div className="field" style={{ marginBottom: 0 }}>
                      <label className="label" htmlFor={draft.key + "-agent"}>{t("manager.taskAgent")}</label>
                      <select
                        id={draft.key + "-agent"}
                        className="select"
                        value={draft.agentId}
                        onChange={(event) => updateDraft(draft.key, { agentId: event.target.value })}
                      >
                        {!availableAgents.some((agent) => agent.agentId === draft.agentId) ? (
                          <option value={draft.agentId}>{draft.agentId}</option>
                        ) : null}
                        {(agents.data ?? []).map((agent) => (
                          <option key={agent.agentId} value={agent.agentId} disabled={!agent.available}>
                            {agent.displayName}{agent.available ? "" : ` · ${t("tasks.unavailable")}`}
                          </option>
                        ))}
                      </select>
                    </div>
                  </div>
                  <div className="field" style={{ marginBottom: 0, marginTop: 10 }}>
                    <label className="label" htmlFor={draft.key + "-prompt"}>{t("manager.taskPrompt")}</label>
                    <textarea
                      id={draft.key + "-prompt"}
                      className="textarea"
                      rows={4}
                      maxLength={20000}
                      value={draft.prompt}
                      onChange={(event) => updateDraft(draft.key, { prompt: event.target.value })}
                    />
                  </div>
                </div>
              </div>
            ))}
            <div className="row" style={{ marginTop: 4 }}>
              <Button
                variant="primary"
                onClick={() => void dispatch(false)}
                disabled={dispatching || drafts.length === 0 || availableAgents.length === 0 || contextStale}
              >
                {dispatching ? <Spinner /> : <Play />} {dispatching ? t("manager.dispatching") : t("manager.dispatch")}
              </Button>
            </div>
          </div>
        </section>
      ) : null}

      <div ref={monitor}>
        <RunHistory runId={runId} onSelect={setRunId} />
      </div>
      <ConfirmDialog
        open={confirmWrite}
        danger
        title={t("tasks.confirmWrite")}
        description={t("tasks.confirmWriteBody", { workspace: plannedContext?.workspace, count: drafts.length })}
        confirmLabel={t("tasks.workspaceWrite")}
        busy={dispatching}
        onClose={() => setConfirmWrite(false)}
        onConfirm={() => void dispatch(true)}
      />
    </div>
  );
}
