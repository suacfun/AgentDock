import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "react-router-dom";
import { Archive, Bot, Plus, RefreshCw, Server, ShieldCheck, Sparkles } from "lucide-react";
import { useTranslation } from "react-i18next";
import { api, normalizeError } from "../../services/ipc";
import { queryKeys, useCurrentWorkspace, useInvalidateAll } from "../../services/hooks";
import { useUiStore } from "../../stores/ui";
import { operationTypeLabel, summaryLabel } from "../../utils/localize";
import {
  Badge,
  Button,
  ErrorBox,
  LoadingBlock,
  PageHeader,
  formatBytes,
  formatDateTime,
} from "../../components/ui";

export function DashboardPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const workspace = useCurrentWorkspace();
  const invalidateAll = useInvalidateAll();
  const setTask = useUiStore((state) => state.setTask);
  const pushToast = useUiStore((state) => state.pushToast);
  const dashboard = useQuery({
    queryKey: queryKeys.dashboard(workspace),
    queryFn: () => api.dashboard(workspace),
  });
  const diagnostics = useQuery({ queryKey: queryKeys.diagnostics, queryFn: api.diagnostics });
  const operations = useQuery({
    queryKey: queryKeys.operations(8),
    queryFn: () => api.operations(8),
  });

  const scanAgents = async () => {
    setTask(t("agents.rescanning"));
    try {
      await api.agents.detect(workspace);
      await invalidateAll();
      pushToast({ kind: "success", title: t("dashboard.quickScanAgents") });
    } catch (error) {
      pushToast({ kind: "error", title: t("errors.actionFailed"), message: normalizeError(error).message });
    } finally {
      setTask(null);
    }
  };

  const createBackup = async () => {
    setTask(t("dashboard.backupRunning"));
    try {
      const record = await api.backups.create(workspace);
      pushToast({
        kind: "success",
        title: t("dashboard.backupCreated"),
        message: `${record.id} · ${record.fileCount} ${t("common.files")} · ${formatBytes(record.totalBytes)}`,
      });
      await invalidateAll();
    } catch (error) {
      pushToast({ kind: "error", title: t("dashboard.backupFailed"), message: normalizeError(error).message });
    } finally {
      setTask(null);
    }
  };

  if (dashboard.isLoading) {
    return (
      <div className="page">
        <PageHeader title={t("dashboard.title")} subtitle={t("dashboard.subtitle")} />
        <LoadingBlock />
      </div>
    );
  }
  if (dashboard.isError) {
    return (
      <div className="page">
        <PageHeader title={t("dashboard.title")} subtitle={t("dashboard.subtitle")} />
        <ErrorBox message={normalizeError(dashboard.error).message} />
      </div>
    );
  }

  const stats = dashboard.data;
  const tools = diagnostics.data ?? [];
  const installedTools = tools.filter((tool) => tool.installed);
  const missingTools = tools.filter((tool) => !tool.installed);
  const recent = operations.data ?? [];

  return (
    <div className="page">
      <PageHeader
        title={t("dashboard.title")}
        subtitle={t("dashboard.subtitle")}
        actions={
          <Button onClick={() => void invalidateAll()}>
            <RefreshCw /> {t("common.refresh")}
          </Button>
        }
      />

      {stats ? (
        <>
          <div className="stat-grid">
            <button type="button" className="panel stat-card clickable" style={{ textAlign: "left" }} onClick={() => navigate("/agents")}>
              <div className="stat-label">{t("dashboard.statAgents")}</div>
              <div className="stat-value">{stats.agentsDetected}</div>
              <div className="stat-meta">{t("agents.title")}</div>
            </button>
            <button type="button" className="panel stat-card clickable" style={{ textAlign: "left" }} onClick={() => navigate("/skills")}>
              <div className="stat-label">{t("dashboard.statSkills")}</div>
              <div className="stat-value">{stats.skillsInstalled}</div>
              <div className="stat-meta">{t("skills.title")}</div>
            </button>
            <button type="button" className="panel stat-card clickable" style={{ textAlign: "left" }} onClick={() => navigate("/mcp")}>
              <div className="stat-label">{t("dashboard.statMcp")}</div>
              <div className="stat-value">{stats.mcpConfigured}</div>
              <div className="stat-meta">{t("mcp.title")}</div>
            </button>
            <button type="button" className="panel stat-card clickable" style={{ textAlign: "left" }} onClick={() => navigate("/security")}>
              <div className="stat-label">{t("dashboard.statSecurity")}</div>
              <div className="stat-value">{stats.securityFindings}</div>
              <div className={`stat-meta ${stats.criticalFindings > 0 ? "danger" : "success"}`}>
                {stats.criticalFindings > 0 ? t("dashboard.critical", { count: stats.criticalFindings }) : t("dashboard.noCritical")}
              </div>
            </button>
          </div>
          <div className="scan-summary" style={{ marginBottom: 14 }}>
            <span>
              <strong>{t("dashboard.statBackups")}:</strong> {stats.backups}
            </span>
            <span>
              <strong>{t("dashboard.statUpdates")}:</strong> {stats.pendingUpdates == null ? t("dashboard.notChecked") : stats.pendingUpdates}
            </span>
            <span>
              <strong>{t("dashboard.statSecurity")}:</strong> {stats.lastScanAt ? formatDateTime(stats.lastScanAt) : t("dashboard.scanNotRun")}
            </span>
          </div>
        </>
      ) : null}

      <div className="section-heading">{t("dashboard.quickTitle")}</div>
      <div className="quick-grid" style={{ marginBottom: 16 }}>
        <button type="button" className="quick-action" onClick={() => navigate("/skills?install=1")}>
          <Plus /> {t("dashboard.quickInstallSkill")}
        </button>
        <button type="button" className="quick-action" onClick={() => navigate("/mcp?import=1")}>
          <Server /> {t("dashboard.quickAddMcp")}
        </button>
        <button type="button" className="quick-action" onClick={() => void scanAgents()}>
          <Bot /> {t("dashboard.quickScanAgents")}
        </button>
        <button type="button" className="quick-action" onClick={() => void createBackup()}>
          <Archive /> {t("dashboard.quickCreateBackup")}
        </button>
      </div>

      <div className="grid-2">
        <section className="panel">
          <div className="panel-header">
            <span className="panel-title">{t("dashboard.recentTitle")}</span>
            <Button size="sm" variant="ghost" onClick={() => navigate("/logs")}>
              {t("dashboard.recentViewAll")}
            </Button>
          </div>
          <div className="panel-body">
            {recent.length === 0 ? (
              <div className="info-box">{t("dashboard.recentEmpty")}</div>
            ) : (
              <div>
                {recent.map((record) => (
                  <div className="list-row" key={record.id}>
                    <div className="grow">
                      <div className="list-row-title break">{summaryLabel(record.summary, t)}</div>
                      <div className="list-row-meta">
                        {formatDateTime(record.startedAt)} · {operationTypeLabel(record.operationType, t)}
                      </div>
                    </div>
                    <Badge tone={record.status === "completed" ? "success" : record.status === "failed" || record.status === "rollback_failed" ? "danger" : record.status === "rolled_back" ? "warning" : "accent"}>
                      {t(`logs.statusLabels.${record.status}`, { defaultValue: record.status })}
                    </Badge>
                  </div>
                ))}
              </div>
            )}
          </div>
        </section>

        <section className="panel">
          <div className="panel-header">
            <span className="panel-title">{t("dashboard.envTitle")}</span>
            <Button size="sm" variant="ghost" onClick={() => navigate("/diagnostics")}>
              {t("dashboard.envOpen")}
            </Button>
          </div>
          <div className="panel-body">
            {diagnostics.isLoading ? <LoadingBlock /> : null}
            {diagnostics.isError ? <ErrorBox message={normalizeError(diagnostics.error).message} /> : null}
            {diagnostics.data ? (
              <>
                <div className="row wrap" style={{ marginBottom: 10 }}>
                  <Badge tone={missingTools.length === 0 ? "success" : "warning"}>
                    <ShieldCheck size={12} /> {t("dashboard.envSummary", { installed: installedTools.length, total: tools.length })}
                  </Badge>
                </div>
                {missingTools.length > 0 ? (
                  <div className="warning-box" style={{ marginBottom: 10 }}>
                    {t("dashboard.envMissing", { tools: missingTools.map((tool) => tool.displayName).join(", ") })}
                  </div>
                ) : (
                  <div className="info-box" style={{ marginBottom: 10 }}>{t("dashboard.envAllOk")}</div>
                )}
                <div className="tag-list">
                  {installedTools.map((tool) => (
                    <Badge key={tool.id} tone="success" title={tool.version ?? undefined}>
                      {tool.displayName}
                    </Badge>
                  ))}
                </div>
              </>
            ) : null}
          </div>
        </section>
      </div>

      <div className="site-footer-note row" style={{ gap: 6 }}>
        <Sparkles size={12} /> {t("app.tagline")}
      </div>
    </div>
  );
}
