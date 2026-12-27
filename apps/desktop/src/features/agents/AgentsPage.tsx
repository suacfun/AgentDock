import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Bot, CheckCircle2, RefreshCw, Settings2, ShieldCheck, XCircle } from "lucide-react";
import { useTranslation } from "react-i18next";
import { api, normalizeError } from "../../services/ipc";
import { queryKeys, useAppSettings, useCurrentWorkspace, useInvalidateAll } from "../../services/hooks";
import { useUiStore } from "../../stores/ui";
import {
  agentEvidenceLabel,
  agentMessageLabel,
  configKindLabel,
  configNoteLabel,
  scopeLabel,
} from "../../utils/localize";
import type { AgentCapabilities, AgentInfo, CustomAgentPaths, ValidationReport } from "../../types/api";
import {
  Badge,
  Button,
  EmptyState,
  ErrorBox,
  LoadingBlock,
  Modal,
  PageHeader,
  SuccessNote,
  type BadgeTone,
} from "../../components/ui";

const capabilityKeys: Array<keyof AgentCapabilities> = [
  "globalSkills",
  "projectSkills",
  "mcpStdio",
  "mcpHttp",
  "mcpSse",
  "configEdit",
  "nativeSkillDisable",
  "pluginSkills",
];

function statusTone(status: string): BadgeTone {
  if (status === "configured" || status === "installed") return "success";
  if (status === "configOnly") return "warning";
  if (status === "permissionDenied" || status === "unsupportedVersion") return "danger";
  return "muted";
}

export function AgentsPage() {
  const { t } = useTranslation();
  const workspace = useCurrentWorkspace();
  const settings = useAppSettings();
  const queryClient = useQueryClient();
  const invalidateAll = useInvalidateAll();
  const setTask = useUiStore((state) => state.setTask);
  const pushToast = useUiStore((state) => state.pushToast);
  const agents = useQuery({ queryKey: queryKeys.agents(workspace), queryFn: () => api.agents.detect(workspace) });
  const [selectedId, setSelectedId] = useState<string>("codex");
  const [reports, setReports] = useState<ValidationReport[] | null>(null);
  const [validating, setValidating] = useState(false);
  const [pathModalOpen, setPathModalOpen] = useState(false);
  const [pathDraft, setPathDraft] = useState<CustomAgentPaths>({});
  const [savingPaths, setSavingPaths] = useState(false);

  const selected = agents.data?.find((agent) => agent.agentId === selectedId) ?? agents.data?.[0] ?? null;

  const rescan = async () => {
    setTask(t("agents.rescanning"));
    try {
      await api.agents.detect(workspace);
      await invalidateAll();
      pushToast({ kind: "success", title: t("agents.rescan") });
    } catch (error) {
      pushToast({ kind: "error", title: t("errors.actionFailed"), message: normalizeError(error).message });
    } finally {
      setTask(null);
    }
  };

  const validate = async () => {
    setValidating(true);
    setTask(t("agents.validating"));
    try {
      const result = await api.agents.validate(workspace);
      setReports(result);
    } catch (error) {
      pushToast({ kind: "error", title: t("errors.actionFailed"), message: normalizeError(error).message });
    } finally {
      setValidating(false);
      setTask(null);
    }
  };

  const openPaths = () => {
    if (!selected) return;
    const current = settings.data?.customAgentPaths[selected.agentId];
    setPathDraft({
      configPath: current?.configPath ?? "",
      skillsPath: current?.skillsPath ?? "",
      cliPath: current?.cliPath ?? "",
    });
    setPathModalOpen(true);
  };

  const savePaths = async () => {
    if (!selected || !settings.data) return;
    setSavingPaths(true);
    try {
      const current = settings.data.customAgentPaths[selected.agentId];
      const cleaned: CustomAgentPaths = {
        configPath: (pathDraft.configPath ?? "").trim() || current?.configPath || null,
        skillsPath: (pathDraft.skillsPath ?? "").trim() || current?.skillsPath || null,
        cliPath: (pathDraft.cliPath ?? "").trim() || current?.cliPath || null,
      };
      if ((pathDraft.configPath ?? "").trim() === "") cleaned.configPath = null;
      if ((pathDraft.skillsPath ?? "").trim() === "") cleaned.skillsPath = null;
      if ((pathDraft.cliPath ?? "").trim() === "") cleaned.cliPath = null;
      const updated = await api.settings.update({
        ...settings.data,
        customAgentPaths: {
          ...settings.data.customAgentPaths,
          [selected.agentId]: cleaned,
        },
      });
      queryClient.setQueryData(queryKeys.settings, updated);
      await invalidateAll();
      setPathModalOpen(false);
      pushToast({ kind: "success", title: t("agents.pathsSaved") });
    } catch (error) {
      pushToast({ kind: "error", title: t("errors.actionFailed"), message: normalizeError(error).message });
    } finally {
      setSavingPaths(false);
    }
  };

  const allValid = reports?.every((report) => report.ok) ?? false;

  return (
    <div className="page">
      <PageHeader
        title={t("agents.title")}
        subtitle={t("agents.subtitle")}
        actions={
          <>
            <Button onClick={() => void rescan()}>
              <RefreshCw /> {t("agents.rescan")}
            </Button>
            <Button onClick={() => void validate()} disabled={validating}>
              <ShieldCheck /> {validating ? t("agents.validating") : t("agents.validate")}
            </Button>
          </>
        }
      />
      {agents.isLoading ? <LoadingBlock /> : null}
      {agents.isError ? <ErrorBox message={normalizeError(agents.error).message} /> : null}
      {agents.data && agents.data.length === 0 ? <EmptyState icon={<Bot />}>{t("agents.empty")}</EmptyState> : null}

      {agents.data && agents.data.length > 0 ? (
        <div className="with-detail">
          <div className="agent-list">
            {agents.data.map((agent) => (
              <AgentCard
                key={agent.agentId}
                agent={agent}
                selected={agent.agentId === selected?.agentId}
                onSelect={() => setSelectedId(agent.agentId)}
              />
            ))}
          </div>

          <aside className="panel detail-panel">
            <div className="detail-header">
              <div>
                <h2 className="detail-title">{selected ? selected.displayName : t("agents.details")}</h2>
                <div className="detail-subtitle">
                  {selected ? `${selected.agentId} · ${selected.cliVersion ?? t("agents.notDetected")}` : t("agents.selectHint")}
                </div>
              </div>
              {selected ? (
                <Button size="sm" onClick={openPaths}>
                  <Settings2 /> {t("agents.customTitle")}
                </Button>
              ) : null}
            </div>
            <div className="detail-body">
              {selected ? (
                <>
                  {agentMessageLabel(selected.message, t) ? (
                    <div className="warning-box" style={{ marginBottom: 10 }}>{agentMessageLabel(selected.message, t)}</div>
                  ) : null}
                  <div className="detail-section">
                    <div className="section-title">{t("agents.capabilities")}</div>
                    <div className="capability-grid">
                      {capabilityKeys.map((key) => (
                        <Badge key={key} tone={selected.capabilities[key] ? "success" : "muted"}>
                          {selected.capabilities[key] ? "✓" : "×"} {t(`agents.capability.${key}`)}
                        </Badge>
                      ))}
                    </div>
                  </div>
                  <div className="detail-section">
                    <div className="section-title">{t("agents.evidence")}</div>
                    <div className="stack-sm">
                      {selected.evidence.map((item, index) => (
                        <div className="text-xs muted break" key={index}>• {agentEvidenceLabel(item, t)}</div>
                      ))}
                    </div>
                  </div>
                  <div className="detail-section">
                    <div className="section-title">{t("agents.cli")}</div>
                    <dl className="kv">
                      <dt>CLI</dt>
                      <dd className="mono">{selected.cliPath ?? t("agents.notDetected")}</dd>
                      <dt>{t("common.version")}</dt>
                      <dd className="mono">{selected.cliVersion ?? "—"}</dd>
                    </dl>
                  </div>
                  <div className="detail-section">
                    <div className="section-title">{t("agents.configLocations")}</div>
                    {selected.configLocations.length === 0 ? (
                      <div className="info-box">{t("agents.noConfigLocations")}</div>
                    ) : (
                      <div className="stack-sm">
                        {selected.configLocations.map((location) => (
                          <div className="info-box" key={`${location.kind}-${location.path}-${location.scope}`}>
                            <div className="row wrap">
                              <Badge tone={location.exists ? (location.readable ? "success" : "warning") : "muted"}>
                                {configKindLabel(location.kind, t)} · {scopeLabel(location.scope, t)}
                              </Badge>
                              <span className="mono text-xs break grow">{location.path}</span>
                            </div>
                            {location.note ? <div className="text-xs muted" style={{ marginTop: 4 }}>{configNoteLabel(location.note, t)}</div> : null}
                          </div>
                        ))}
                      </div>
                    )}
                  </div>
                  <div className="detail-section">
                    <div className="section-title">{t("agents.skillLocations")}</div>
                    {selected.skillLocations.length === 0 ? (
                      <div className="info-box">{t("agents.noSkillLocations")}</div>
                    ) : (
                      <div className="stack-sm">
                        {selected.skillLocations.map((location) => (
                          <div className="info-box" key={`${location.path}-${location.scope}`}>
                            <div className="row wrap">
                              <Badge tone={location.installTarget ? "accent" : "muted"}>
                                {location.installTarget ? t("agents.installTarget") : t("agents.readOnly")}
                              </Badge>
                              <Badge>{scopeLabel(location.scope, t)}</Badge>
                              <span className="mono text-xs break grow">{location.path}</span>
                            </div>
                            {location.sharedWith.length > 0 ? (
                              <div className="text-xs muted" style={{ marginTop: 4 }}>
                                {t("agents.sharedWith", { agents: location.sharedWith.join(", ") })}
                              </div>
                            ) : null}
                          </div>
                        ))}
                      </div>
                    )}
                  </div>
                </>
              ) : (
                <div className="info-box">{t("agents.selectHint")}</div>
              )}
            </div>
          </aside>
        </div>
      ) : null}

      <Modal
        open={reports !== null}
        onOpenChange={(open) => (open ? undefined : setReports(null))}
        title={t("agents.validationTitle")}
        description={t("agents.subtitle")}
        wide
        footer={<Button onClick={() => setReports(null)}>{t("common.close")}</Button>}
      >
        {reports ? (
          allValid ? (
            <SuccessNote>{t("agents.validationOk")}</SuccessNote>
          ) : (
            <div className="stack">
              {reports.map((report) => (
                <div className="info-box" key={report.agentId}>
                  <div className="row wrap">
                    <strong>{report.agentId}</strong>
                    {report.ok ? <Badge tone="success">{t("agents.validationOk")}</Badge> : <Badge tone="danger">{t("agents.validationIssues", { count: report.issues.length })}</Badge>}
                  </div>
                  {report.issues.length > 0 ? (
                    <div className="stack-sm" style={{ marginTop: 8 }}>
                      {report.issues.map((issue, index) => (
                        <div className={issue.severity === "critical" ? "error-box" : "warning-box"} key={index}>
                          <div className="mono text-xs break">{issue.path}</div>
                          <div>{issue.message}</div>
                        </div>
                      ))}
                    </div>
                  ) : null}
                </div>
              ))}
            </div>
          )
        ) : null}
      </Modal>

      <Modal
        open={pathModalOpen}
        onOpenChange={setPathModalOpen}
        title={`${t("agents.customTitle")} · ${selected?.displayName ?? ""}`}
        description={t("agents.customHint")}
        footer={
          <>
            <Button onClick={() => setPathModalOpen(false)} disabled={savingPaths}>{t("common.cancel")}</Button>
            <Button variant="primary" onClick={() => void savePaths()} disabled={savingPaths}>
              {savingPaths ? t("common.saving") : t("agents.savePaths")}
            </Button>
          </>
        }
      >
        <div className="field">
          <label className="label">{t("agents.configPath")}</label>
          <input className="input mono" value={pathDraft.configPath ?? ""} onChange={(event) => setPathDraft((draft) => ({ ...draft, configPath: event.target.value }))} />
        </div>
        <div className="field">
          <label className="label">{t("agents.skillsPath")}</label>
          <input className="input mono" value={pathDraft.skillsPath ?? ""} onChange={(event) => setPathDraft((draft) => ({ ...draft, skillsPath: event.target.value }))} />
        </div>
        <div className="field">
          <label className="label">{t("agents.cliPath")}</label>
          <input className="input mono" value={pathDraft.cliPath ?? ""} onChange={(event) => setPathDraft((draft) => ({ ...draft, cliPath: event.target.value }))} />
        </div>
        <div className="field-hint">{t("settings.absoluteHint")}</div>
      </Modal>
    </div>
  );
}

function AgentCard({ agent, selected, onSelect }: { agent: AgentInfo; selected: boolean; onSelect: () => void }) {
  const { t } = useTranslation();
  return (
    <button type="button" className={`panel agent-card${selected ? " selected" : ""}`} onClick={onSelect}>
      <div className="grow">
        <div className="agent-card-title">
          <Bot size={16} />
          {agent.displayName}
          <Badge tone={statusTone(agent.status)}>{t(`agents.status.${agent.status}`)}</Badge>
        </div>
        <div className="agent-card-meta">
          <span>{agent.cliVersion ?? agent.cliPath ?? t("agents.notDetected")}</span>
          <span>{t("agents.counts", { skills: agent.skillCount, mcp: agent.mcpCount })}</span>
          {agent.configDir ? <span className="mono break">{agent.configDir}</span> : null}
        </div>
        {agentMessageLabel(agent.message, t) ? <div className="text-xs text-warning break" style={{ marginTop: 6 }}>{agentMessageLabel(agent.message, t)}</div> : null}
      </div>
      {agent.status === "configured" || agent.status === "installed" ? (
        <CheckCircle2 size={16} className="text-success" />
      ) : (
        <XCircle size={16} className="muted-2" />
      )}
    </button>
  );
}
