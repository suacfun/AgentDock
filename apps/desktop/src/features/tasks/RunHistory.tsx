import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Copy, Download, FileText, ListChecks, RefreshCw, Square, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { api, normalizeError } from "../../services/ipc";
import { queryKeys, useTaskRuns } from "../../services/hooks";
import { useUiStore } from "../../stores/ui";
import type { TaskRunStatus, TaskStatus } from "../../types/api";
import { buildTaskRunMarkdown, taskReportFilename } from "../../utils/taskReport";
import { Badge, Button, ConfirmDialog, ErrorBox, LoadingBlock, formatDateTime, type BadgeTone } from "../../components/ui";

const statuses: TaskRunStatus[] = ["running", "completed", "cancelled", "failed"];

function tone(status: TaskStatus): BadgeTone {
  if (status === "completed") return "success";
  if (status === "failed" || status === "timedOut") return "danger";
  if (status === "cancelling") return "warning";
  return status === "running" ? "accent" : "muted";
}

function duration(ms: number, language: string) {
  const seconds = ms >= 1000;
  return new Intl.NumberFormat(language, {
    style: "unit", unit: seconds ? "second" : "millisecond", maximumFractionDigits: 1,
  }).format(seconds ? ms / 1000 : ms);
}

type Action = { kind: "clear" } | { kind: "stop"; runId: string; taskId: string | null };

export function RunHistory({ runId, onSelect }: { runId: string | null; onSelect: (id: string | null) => void }) {
  const { t, i18n } = useTranslation();
  const runs = useTaskRuns();
  const queryClient = useQueryClient();
  const toast = useUiStore((state) => state.pushToast);
  const [action, setAction] = useState<Action | null>(null);
  const [confirm, setConfirm] = useState<Action | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [search, setSearch] = useState("");
  const [status, setStatus] = useState("");
  const history = runs.data ?? [];
  const selected = history.find((run) => run.id === runId) ?? history[0];
  const details = useQuery({
    queryKey: ["task-run", selected?.id, selected?.revision],
    queryFn: () => api.tasks.run(selected?.id ?? ""),
    enabled: Boolean(selected),
    placeholderData: (previous) => previous?.id === selected?.id ? previous : undefined,
    staleTime: Infinity,
    gcTime: 0,
    retry: false,
  });
  const current = selected ? details.data : undefined;
  const report = current ? buildTaskRunMarkdown(current, t) : "";
  const term = search.trim().toLocaleLowerCase();
  const visible = history.filter((run) =>
    (!status || run.status === status) && run.goal.toLocaleLowerCase().includes(term),
  );

  const copyReport = async () => {
    try {
      await navigator.clipboard.writeText(report);
      toast({ kind: "success", title: t("tasks.reportCopied") });
    } catch (err) {
      toast({ kind: "error", title: t("errors.actionFailed"), message: normalizeError(err).message });
    }
  };

  const downloadReport = () => {
    if (!current) return;
    const url = URL.createObjectURL(new Blob([report], { type: "text/markdown;charset=utf-8" }));
    const link = document.createElement("a");
    link.href = url;
    link.download = taskReportFilename(current);
    document.body.appendChild(link);
    link.click();
    link.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 1_000);
  };

  const execute = async (next: Action) => {
    if (action) return;
    setError(null);
    setAction(next);
    try {
      if (next.kind === "clear") {
        const count = await api.tasks.clearFinished();
        if (selected?.status !== "running") onSelect(null);
        queryClient.removeQueries({ queryKey: ["task-run"], type: "inactive" });
        toast({ kind: "info", title: t("tasks.cleared", { count }) });
      } else {
        await api.tasks.cancel(next.runId, next.taskId);
      }
      await queryClient.invalidateQueries({ queryKey: queryKeys.taskRuns });
    } catch (err) {
      setError(normalizeError(err).message);
    } finally {
      setAction(null);
      setConfirm(null);
    }
  };

  return (
    <div className="stack task-history">
      {error ? <ErrorBox message={error} /> : null}
      {details.isLoading ? <LoadingBlock /> : null}
      {details.isError ? <ErrorBox message={normalizeError(details.error).message} /> : null}
      {selected && current ? (
        <section className="panel">
          <div className="panel-header wrap">
            <div className="row wrap">
              <ListChecks size={15} aria-hidden />
              <span className="panel-title">{t("tasks.runTitle")}</span>
              <Badge tone={tone(current.status)}>{t(`tasks.runStatus.${current.status}`)}</Badge>
              <span className="text-xs muted" role="status">
                {t("tasks.progress", { finished: selected.finishedCount, total: selected.taskCount })}
              </span>
            </div>
            {current.status === "running" && (
              <Button size="sm" variant="danger" disabled={!!action || !current.tasks.some((item) => item.status === "running" || item.status === "pending")}
                onClick={() => setConfirm({ kind: "stop", runId: current.id, taskId: null })}>
                <Square /> {t("tasks.stopAll")}
              </Button>
            )}
          </div>
          <div className="panel-body stack">
            <strong className="break">{current.goal}</strong>
            <div className="scan-summary">
              <span className="mono break">{current.workspace}</span>
              <span>{t(current.permissionMode === "readOnly" ? "tasks.permissionReadOnly" : "tasks.permissionWorkspaceWrite")}</span>
              {current.timeoutSecs ? <span>{t("tasks.timeLimit")} · {duration(current.timeoutSecs * 1000, i18n.language)}</span> : null}
              <span>{t("tasks.created", { date: formatDateTime(current.createdAt) })}</span>
            </div>
            <details className="report-export">
              <summary className="clickable text-xs muted">
                <FileText size={13} aria-hidden /> {t("tasks.reportTitle")}
              </summary>
              <textarea
                className="textarea mono report-text"
                aria-label={t("tasks.reportTitle")}
                readOnly
                rows={10}
                value={report}
              />
              <div className="row wrap">
                <Button size="sm" onClick={() => void copyReport()}>
                  <Copy /> {t("tasks.copyReport")}
                </Button>
                <Button size="sm" variant="ghost" onClick={downloadReport}>
                  <Download /> {t("tasks.downloadReport")}
                </Button>
              </div>
            </details>
            {current.tasks.map((task) => (
              <div className="info-box stack-sm" key={task.id}>
                <div className="row-between wrap">
                  <div className="row wrap">
                    <strong className="break">{task.title}</strong>
                    <Badge tone="accent">{task.agentName}</Badge>
                    <Badge>{t(`tasks.domains.${task.domain}`, { defaultValue: task.domain })}</Badge>
                    <Badge tone={tone(task.status)}>{t(`tasks.taskStatus.${task.status}`)}</Badge>
                    {task.exitCode != null && <span className="text-xs muted">{t("tasks.exitCode")} {task.exitCode}</span>}
                    {task.durationMs != null && <span className="text-xs muted">{duration(task.durationMs, i18n.language)}</span>}
                  </div>
                  {(task.status === "pending" || task.status === "running") && (
                    <Button variant="danger" size="sm" disabled={!!action}
                      aria-label={t("tasks.stopOne", { title: task.title })}
                      onClick={() => void execute({ kind: "stop", runId: current.id, taskId: task.id })}>
                      <Square /> {t("tasks.stopTask")}
                    </Button>
                  )}
                </div>
                {task.status === "timedOut" && <div className="warning-box">{t("tasks.timeoutInfo")}</div>}
                {task.error && <div className="error-box break">{task.error}</div>}
                <details open>
                  <summary className="clickable text-xs muted">{t("tasks.output")}</summary>
                  <pre className="code-block task-output">{task.output || t("tasks.noOutput")}</pre>
                  {task.outputTruncated && <div className="text-xs muted">{t("tasks.outputTruncated")}</div>}
                </details>
              </div>
            ))}
            {current.status === "running" && <div className="field-hint">{t("tasks.stopInfo")}</div>}
          </div>
        </section>
      ) : null}

      <section className="panel">
        <div className="panel-header wrap">
          <span className="panel-title">{t("tasks.historyTitle")}</span>
          <div className="row wrap">
            <Button size="sm" variant="ghost" disabled={!!action || !history.some((run) => run.status !== "running")}
              onClick={() => setConfirm({ kind: "clear" })}>
              <Trash2 /> {t("tasks.clearFinished")}
            </Button>
            <Button size="sm" variant="ghost" onClick={() => { void runs.refetch(); if (selected) void details.refetch(); }}>
              <RefreshCw /> {t("tasks.refreshHistory")}
            </Button>
          </div>
        </div>
        <div className="panel-body stack-sm">
          {runs.isLoading ? <LoadingBlock /> : null}
          {runs.isError ? <ErrorBox message={normalizeError(runs.error).message} /> : null}
          {runs.data && history.length === 0 && <div className="info-box">{t("tasks.historyEmpty")}</div>}
          {history.length > 0 && (
            <div className="field-row">
              <input className="input" type="search" data-page-search aria-label={t("tasks.historySearch")}
                placeholder={t("tasks.historySearch")} value={search} onChange={(event) => setSearch(event.target.value)} />
              <select className="select" aria-label={t("tasks.historyFilter")} value={status} onChange={(event) => setStatus(event.target.value)}>
                <option value="">{t("tasks.allRuns")}</option>
                {statuses.map((s) => <option key={s} value={s}>{t(`tasks.runStatus.${s}`)}</option>)}
              </select>
            </div>
          )}
          {history.length > 0 && !visible.length && <div className="info-box">{t("tasks.noMatches")}</div>}
          {visible.map((run) => (
            <div className="list-row" key={run.id}>
              <div className="grow">
                <div className="list-row-title break">{run.goal}</div>
                <div className="list-row-meta">{formatDateTime(run.createdAt)} · {t("tasks.progress", { finished: run.finishedCount, total: run.taskCount })}</div>
              </div>
              <Badge tone={tone(run.status)}>{t(`tasks.runStatus.${run.status}`)}</Badge>
              <Button size="sm" aria-pressed={run.id === selected?.id} aria-label={t("tasks.chooseRun", { goal: run.goal })}
                variant={run.id === selected?.id ? "primary" : "default"} onClick={() => onSelect(run.id)}>
                {t("tasks.viewRun")}
              </Button>
            </div>
          ))}
        </div>
      </section>
      <ConfirmDialog
        open={confirm !== null}
        danger
        title={t(confirm?.kind === "stop" ? "tasks.cancelRunTitle" : "tasks.clearFinished")}
        description={t(confirm?.kind === "stop" ? "tasks.stopInfo" : "tasks.clearInfo")}
        confirmLabel={t(confirm?.kind === "stop" ? "tasks.stopAll" : "tasks.clearFinished")}
        busy={!!action}
        onClose={() => setConfirm(null)}
        onConfirm={() => { if (confirm) void execute(confirm); }}
      />
    </div>
  );
}
