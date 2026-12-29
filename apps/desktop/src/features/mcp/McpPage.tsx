import { useState } from "react";
import { useSearchParams } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { CheckCircle2, Plug, RefreshCw, Server, Trash2, XCircle } from "lucide-react";
import { useTranslation } from "react-i18next";
import { api, normalizeError } from "../../services/ipc";
import { queryKeys, useCurrentWorkspace, useInvalidateAll } from "../../services/hooks";
import { useUiStore } from "../../stores/ui";
import { scopeLabel } from "../../utils/localize";
import type {
  McpImportPreview,
  McpServerView,
  McpTestResult,
  OperationPlan,
  Scope,
} from "../../types/api";
import {
  Badge,
  Button,
  EmptyState,
  ErrorBox,
  LoadingBlock,
  Modal,
  PageHeader,
  PlanReviewDialog,
  Spinner,
  formatDateTime,
} from "../../components/ui";

const agentOptions = [
  { id: "codex", label: "OpenAI Codex" },
  { id: "claude-code", label: "Claude Code" },
  { id: "cursor", label: "Cursor" },
  { id: "gemini-cli", label: "Gemini CLI" },
  { id: "opencode", label: "OpenCode" },
];

function transportTone(transport: string) {
  if (transport === "stdio") return "accent" as const;
  if (transport === "http") return "success" as const;
  if (transport === "sse" || transport === "ws") return "warning" as const;
  return "muted" as const;
}

export function McpPage() {
  const { t } = useTranslation();
  const workspace = useCurrentWorkspace();
  const queryClient = useQueryClient();
  const invalidateAll = useInvalidateAll();
  const setTask = useUiStore((state) => state.setTask);
  const pushToast = useUiStore((state) => state.pushToast);
  const [searchParams] = useSearchParams();
  const servers = useQuery({ queryKey: queryKeys.mcp(workspace), queryFn: () => api.mcp.list(workspace) });
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [importOpen, setImportOpen] = useState(() => searchParams.get("import") === "1");
  const [plans, setPlans] = useState<OperationPlan[]>([]);
  const [busy, setBusy] = useState(false);
  const [testingKey, setTestingKey] = useState<string | null>(null);
  const [testResult, setTestResult] = useState<McpTestResult | null>(null);

  const selected = servers.data?.find((server) => server.id === selectedId) ?? servers.data?.[0] ?? null;
  const shownResult = selected && testResult?.serverName === selected.name ? testResult : selected?.lastTest ?? null;

  const testBinding = async (server: McpServerView, binding: McpServerView["bindings"][number]) => {
    const key = `${server.id}:${binding.agentId}:${binding.scope}`;
    setTestingKey(key);
    setTask(t("mcp.testing"));
    try {
      const bindingWorkspace = binding.scope === "global" ? null : workspace;
      if (binding.scope !== "global" && !bindingWorkspace) {
        throw new Error(t("skills.importDialog.workspaceRequired"));
      }
      const result = await api.mcp.test({
        serverName: server.name,
        agentId: binding.agentId,
        scope: binding.scope,
        workspace: bindingWorkspace,
      });
      setSelectedId(server.id);
      setTestResult(result);
      pushToast({
        kind: result.ok ? "success" : "error",
        title: result.ok ? t("mcp.testOk") : t("mcp.testFailed"),
        message: result.ok
          ? `${result.serverName} · ${result.tools.length} ${t("mcp.tools")}`
          : `${result.errorKind ?? "error"}: ${result.message ?? ""}`,
      });
      await queryClient.invalidateQueries({ queryKey: queryKeys.mcp(workspace) });
    } catch (error) {
      pushToast({ kind: "error", title: t("mcp.testFailed"), message: normalizeError(error).message });
    } finally {
      setTestingKey(null);
      setTask(null);
    }
  };

  const planRemove = async (server: McpServerView, binding: McpServerView["bindings"][number]) => {
    setBusy(true);
    try {
      const billWorkspace = binding.scope === "global" ? null : workspace;
      const plan = await api.mcp.planRemove({
        serverName: server.name,
        agentIds: [binding.agentId],
        scope: binding.scope,
        workspace: billWorkspace,
      });
      setPlans([plan]);
    } catch (error) {
      pushToast({ kind: "error", title: t("errors.actionFailed"), message: normalizeError(error).message });
    } finally {
      setBusy(false);
    }
  };

  const applyPlans = async () => {
    if (plans.length === 0) return;
    setBusy(true);
    setTask(t("planReview.applying"));
    try {
      for (const plan of plans) {
        await api.mcp.executePlan(plan.id);
      }
      pushToast({ kind: "success", title: t("planReview.applied") });
      setPlans([]);
      setTestResult(null);
      await invalidateAll();
    } catch (error) {
      pushToast({ kind: "error", title: t("planReview.failed"), message: normalizeError(error).message });
    } finally {
      setBusy(false);
      setTask(null);
    }
  };

  const discardPlans = async () => {
    if (busy) return;
    const pending = plans;
    setPlans([]);
    await Promise.allSettled(pending.map((plan) => api.plans.discard(plan.id)));
  };

  return (
    <div className="page">
      <PageHeader
        title={t("mcp.title")}
        subtitle={t("mcp.subtitle")}
        actions={
          <>
            <Button onClick={() => void servers.refetch()}>
              <RefreshCw /> {t("mcp.refresh")}
            </Button>
            <Button variant="primary" onClick={() => setImportOpen(true)}>
              <Plug /> {t("mcp.add")}
            </Button>
          </>
        }
      />

      {servers.isLoading ? <LoadingBlock /> : null}
      {servers.isError ? <ErrorBox message={normalizeError(servers.error).message} /> : null}
      {servers.data && servers.data.length === 0 ? (
        <EmptyState icon={<Server />}>{t("mcp.empty")}</EmptyState>
      ) : null}

      {servers.data && servers.data.length > 0 ? (
        <div className="with-detail">
          <div className="table-wrap">
            <table className="data-table">
              <thead>
                <tr>
                  <th>{t("mcp.name")}</th>
                  <th>{t("mcp.transport")}</th>
                  <th>{t("mcp.targets")}</th>
                  <th>{t("mcp.configStatus")}</th>
                  <th>{t("mcp.lastTest")}</th>
                  <th>{t("mcp.actions")}</th>
                </tr>
              </thead>
              <tbody>
                {servers.data.map((server) => {
                  const last = testResult?.serverName === server.name ? testResult : server.lastTest;
                  return (
                    <tr
                      key={server.id}
                      className={`clickable-row${server.id === selected?.id ? " selected" : ""}`}
                      onClick={() => {
                        setSelectedId(server.id);
                        setTestResult(null);
                      }}
                    >
                      <td>
                        <div style={{ fontWeight: 600 }}>{server.name}</div>
                        <div className="text-xs muted mono break" style={{ maxWidth: 250 }}>
                          {server.command ?? server.url ?? "—"}
                        </div>
                      </td>
                      <td><Badge tone={transportTone(server.transport)}>{server.transport}</Badge></td>
                      <td>
                        <div className="tag-list">
                          {server.targetAgents.map((agent) => <Badge key={agent}>{agent}</Badge>)}
                        </div>
                      </td>
                      <td>
                        <Badge tone={server.configStatus === "configured" ? "success" : "warning"}>
                          {server.configStatus === "configured" ? t("mcp.configured") : server.configStatus}
                        </Badge>
                      </td>
                      <td>
                        {last ? (
                          <Badge tone={last.ok ? "success" : "danger"}>
                            {last.ok ? t("mcp.testOk") : t("mcp.testFailed")}
                          </Badge>
                        ) : (
                          <Badge tone="muted">{t("mcp.notTested")}</Badge>
                        )}
                      </td>
                      <td onClick={(event) => event.stopPropagation()}>
                        {server.bindings[0] ? (
                          <Button
                            size="sm"
                            onClick={() => void testBinding(server, server.bindings[0]!)}
                            disabled={testingKey !== null}
                          >
                            {testingKey === `${server.id}:${server.bindings[0].agentId}:${server.bindings[0].scope}` ? <Spinner /> : <Plug />}
                            {t("mcp.test")}
                          </Button>
                        ) : null}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>

          <aside className="panel detail-panel">
            <div className="detail-header">
              <div>
                <h2 className="detail-title">{selected?.name ?? t("mcp.detail")}</h2>
                <div className="detail-subtitle">
                  {selected ? `${selected.transport} · ${selected.targetAgents.join(", ")}` : t("mcp.selectHint")}
                </div>
              </div>
            </div>
            <div className="detail-body">
              {selected ? (
                <>
                  <div className="detail-section">
                    <div className="section-title">{t("mcp.environmentTitle")}</div>
                    <dl className="kv">
                      <dt>{t("mcp.command")}</dt>
                      <dd className="mono">{selected.command ?? "—"}</dd>
                      <dt>{t("mcp.argsPreview")}</dt>
                      <dd className="mono break">{selected.argsPreview.length > 0 ? selected.argsPreview.join(" ") : "—"}</dd>
                      <dt>{t("mcp.cwd")}</dt>
                      <dd className="mono break">{selected.cwd ?? "—"}</dd>
                      <dt>{t("mcp.url")}</dt>
                      <dd className="mono break">{selected.url ?? "—"}</dd>
                      <dt>{t("mcp.envKeys")}</dt>
                      <dd className="mono break">{selected.envKeys.join(", ") || "—"}</dd>
                      <dt>{t("mcp.headerKeys")}</dt>
                      <dd className="mono break">{selected.headerKeys.join(", ") || "—"}</dd>
                      <dt>{t("mcp.enabled")}</dt>
                      <dd>{selected.enabled ? t("mcp.enabledYes") : t("mcp.enabledNo")}</dd>
                    </dl>
                  </div>
                  <div className="detail-section">
                    <div className="section-title">{t("mcp.bindings")}</div>
                    <div className="stack-sm">
                      {selected.bindings.map((binding) => {
                        const key = `${selected.id}:${binding.agentId}:${binding.scope}`;
                        return (
                          <div className="info-box" key={`${binding.agentId}-${binding.scope}-${binding.configPath}`}>
                            <div className="row wrap">
                              <Badge tone="accent">{binding.agentId}</Badge>
                              <Badge>{scopeLabel(binding.scope, t)}</Badge>
                              <Badge tone={binding.enabled ? "success" : "muted"}>{binding.enabled ? t("mcp.enabledLabel") : t("mcp.disabledLabel")}</Badge>
                            </div>
                            <div className="mono text-xs break" style={{ marginTop: 5 }}>{binding.configPath}</div>
                            <div className="row wrap" style={{ marginTop: 8 }}>
                              <Button size="sm" onClick={() => void testBinding(selected, binding)} disabled={testingKey !== null}>
                                {testingKey === key ? <Spinner /> : <Plug />} {t("mcp.test")}
                              </Button>
                              {binding.scope !== "local" ? (
                                <Button size="sm" variant="danger" onClick={() => void planRemove(selected, binding)} disabled={busy}>
                                  <Trash2 /> {t("mcp.removerServer")}
                                </Button>
                              ) : (
                                <span className="text-xs muted">{t("mcp.unsupportedScope")}</span>
                              )}
                            </div>
                          </div>
                        );
                      })}
                    </div>
                    <div className="site-footer-note">{t("mcp.testHint")}</div>
                  </div>
                  {shownResult ? (
                    <div className="detail-section">
                      <div className="section-title">{t("mcp.detailTestResult")}</div>
                      <TestResultCard result={shownResult} />
                    </div>
                  ) : null}
                </>
              ) : (
                <div className="info-box">{t("mcp.selectHint")}</div>
              )}
            </div>
          </aside>
        </div>
      ) : null}

      {importOpen ? (
        <ImportMcpDialog
          workspace={workspace}
          onClose={() => setImportOpen(false)}
          onPlans={(nextPlans) => {
            setImportOpen(false);
            setPlans(nextPlans);
          }}
        />
      ) : null}
      <PlanReviewDialog
        open={plans.length > 0}
        plans={plans}
        busy={busy}
        onCancel={() => void discardPlans()}
        onConfirm={() => void applyPlans()}
      />
    </div>
  );
}

function TestResultCard({ result }: { result: McpTestResult }) {
  const { t } = useTranslation();
  return (
    <div className={`panel test-result-${result.ok ? "ok" : "fail"}`}>
      <div className="panel-body">
        <div className="row wrap" style={{ marginBottom: 8 }}>
          <Badge tone={result.ok ? "success" : "danger"}>
            {result.ok ? <CheckCircle2 size={12} /> : <XCircle size={12} />}
            {result.ok ? t("mcp.testOk") : t("mcp.testFailed")}
          </Badge>
          <Badge>{result.agentId}</Badge>
          <span className="muted text-xs">{t("mcp.totalMs", { ms: result.totalMs })}</span>
          {result.initMs != null ? <span className="muted text-xs">{t("mcp.initMs", { ms: result.initMs })}</span> : null}
        </div>
        {!result.ok ? (
          <div className="error-box" style={{ marginBottom: 8 }}>
            <div className="mono text-xs">{result.errorKind ?? "error"}</div>
            <div className="break">{result.message ?? "—"}</div>
          </div>
        ) : null}
        <dl className="kv">
          <dt>{t("mcp.protocol")}</dt>
          <dd className="mono">{result.protocolVersion ?? "—"}</dd>
          <dt>{t("mcp.serverReported")}</dt>
          <dd className="mono break">{result.serverNameReported ? `${result.serverNameReported} ${result.serverVersion ?? ""}` : "—"}</dd>
          <dt>{t("mcp.capabilities")}</dt>
          <dd>{result.capabilities.length > 0 ? result.capabilities.join(", ") : "—"}</dd>
          <dt>{t("mcp.testResultTime")}</dt>
          <dd>{formatDateTime(result.testedAt)}</dd>
        </dl>
        <div className="detail-section" style={{ marginTop: 10 }}>
          <div className="section-title">{t("mcp.tools")} ({result.tools.length})</div>
          {result.tools.length === 0 ? <div className="text-xs muted">{t("mcp.noTools")}</div> : (
            <div className="stack-sm">
              {result.tools.map((tool) => (
                <details className="info-box tool-schema" key={tool.name}>
                  <summary style={{ cursor: "pointer" }}><strong>{tool.name}</strong></summary>
                  {tool.description ? <div className="text-xs muted" style={{ marginTop: 5 }}>{tool.description}</div> : null}
                  <pre className="code-block" style={{ marginTop: 6 }}>{JSON.stringify(tool.inputSchema, null, 2)}</pre>
                </details>
              ))}
            </div>
          )}
        </div>
        <div className="detail-section">
          <div className="section-title">{t("mcp.resources")} ({result.resources.length})</div>
          {result.resources.length === 0 ? <div className="text-xs muted">{t("mcp.noResources")}</div> : result.resources.map((resource) => (
            <div className="text-xs break" key={resource.uri}>
              <span className="mono">{resource.uri}</span> — {resource.name}
            </div>
          ))}
        </div>
        <div className="detail-section">
          <div className="section-title">{t("mcp.prompts")} ({result.prompts.length})</div>
          {result.prompts.length === 0 ? <div className="text-xs muted">{t("mcp.noPrompts")}</div> : result.prompts.map((prompt) => (
            <div className="text-xs break" key={prompt.name}>
              {prompt.name}{prompt.description ? ` — ${prompt.description}` : ""}
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}

function ImportMcpDialog({
  workspace,
  onClose,
  onPlans,
}: {
  workspace: string | null;
  onClose: () => void;
  onPlans: (plans: OperationPlan[]) => void;
}) {
  const { t } = useTranslation();
  const [raw, setRaw] = useState("");
  const [preview, setPreview] = useState<McpImportPreview | null>(null);
  const [selectedServers, setSelectedServers] = useState<Record<string, boolean>>({});
  const [scope, setScope] = useState<Scope>("global");
  const [agents, setAgents] = useState<Record<string, boolean>>({ codex: true, "claude-code": false, cursor: false });
  const [parseBusy, setParseBusy] = useState(false);
  const [planBusy, setPlanBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const parse = async () => {
    setError(null);
    setPreview(null);
    setParseBusy(true);
    try {
      const result = await api.mcp.previewImport(raw);
      setPreview(result);
      setSelectedServers(Object.fromEntries(result.servers.map((server) => [server.name, true])));
    } catch (parseError) {
      setError(normalizeError(parseError).message);
    } finally {
      setParseBusy(false);
    }
  };

  const plan = async () => {
    if (!preview) return;
    setError(null);
    const serverNames = Object.entries(selectedServers).filter(([, selected]) => selected).map(([name]) => name);
    const agentIds = Object.entries(agents).filter(([, selected]) => selected).map(([id]) => id);
    if (serverNames.length === 0) {
      setError(t("mcp.importDialog.noServers"));
      return;
    }
    if (agentIds.length === 0) {
      setError(t("mcp.importDialog.noAgents"));
      return;
    }
    if (scope === "project" && !workspace) {
      setError(t("mcp.importDialog.workspaceRequired"));
      return;
    }
    setPlanBusy(true);
    try {
      const plans = await api.mcp.planImport({
        importId: preview.importId,
        serverNames,
        agentIds,
        scope,
        workspace: scope === "project" ? workspace : null,
      });
      onPlans(plans);
    } catch (planError) {
      setError(normalizeError(planError).message);
    } finally {
      setPlanBusy(false);
    }
  };

  return (
    <Modal
      open
      wide
      onOpenChange={(value) => {
        if (!value && !planBusy) onClose();
      }}
      title={t("mcp.importDialog.title")}
      description={t("mcp.importDialog.hint")}
      footer={
        <>
          <Button onClick={onClose} disabled={planBusy}>{t("common.cancel")}</Button>
          <Button variant="primary" onClick={() => void plan()} disabled={!preview || planBusy}>
            {planBusy ? <Spinner /> : <Plug />} {planBusy ? t("mcp.importDialog.planning") : t("mcp.importDialog.plan")}
          </Button>
        </>
      }
    >
      <div className="field">
        <label className="label" htmlFor="mcp-raw">JSON / TOML</label>
        <textarea
          id="mcp-raw"
          className="textarea"
          placeholder={t("mcp.importDialog.placeholder")}
          value={raw}
          onChange={(event) => setRaw(event.target.value)}
          spellCheck={false}
        />
      </div>
      <div className="row" style={{ marginBottom: 12 }}>
        <Button onClick={() => void parse()} disabled={parseBusy || !raw.trim()}>
          {parseBusy ? <Spinner /> : <RefreshCw />} {parseBusy ? t("mcp.importDialog.parsing") : t("mcp.importDialog.parse")}
        </Button>
      </div>
      {error ? <div style={{ marginBottom: 10 }}><ErrorBox message={error} /></div> : null}
      {preview ? (
        <>
          <div className="section-heading" style={{ marginTop: 4 }}>{t("mcp.importDialog.preview")}</div>
          {preview.warnings.map((warning) => (
            <div className="warning-box" style={{ marginBottom: 8 }} key={warning}>{warning}</div>
          ))}
          <div className="stack" style={{ marginBottom: 12 }}>
            {preview.servers.map((server) => (
              <div className={`candidate-item${selectedServers[server.name] ? " selected" : ""}`} key={server.name}>
                <input
                  type="checkbox"
                  checked={selectedServers[server.name] ?? false}
                  onChange={(event) => setSelectedServers((current) => ({ ...current, [server.name]: event.target.checked }))}
                />
                <div className="grow">
                  <div className="row wrap">
                    <strong>{server.name}</strong>
                    <Badge tone={transportTone(server.transport)}>{server.transport}</Badge>
                    <Badge tone={server.enabled ? "success" : "muted"}>{server.enabled ? t("mcp.enabledLabel") : t("mcp.disabledLabel")}</Badge>
                  </div>
                  <dl className="kv" style={{ marginTop: 7 }}>
                    {server.command ? (<><dt>{t("mcp.command")}</dt><dd className="mono break">{server.command}</dd></>) : null}
                    {server.argsPreview.length > 0 ? (<><dt>{t("mcp.importDialog.argsPreview")}</dt><dd className="mono break">{server.argsPreview.join(" ")}</dd></>) : null}
                    {server.url ? (<><dt>{t("mcp.url")}</dt><dd className="mono break">{server.url}</dd></>) : null}
                    {server.envKeys.length > 0 ? (<><dt>{t("mcp.envKeys")}</dt><dd className="mono break">{server.envKeys.join(", ")}</dd></>) : null}
                    {server.headerKeys.length > 0 ? (<><dt>{t("mcp.headerKeys")}</dt><dd className="mono break">{server.headerKeys.join(", ")}</dd></>) : null}
                    <dt>{t("mcp.importDialog.extraKeys")}</dt>
                    <dd className="mono break">{server.extraKeys.length > 0 ? server.extraKeys.join(", ") : t("mcp.importDialog.noExtraKeys")}</dd>
                  </dl>
                </div>
              </div>
            ))}
          </div>
          <div className="field-row">
            <div>
              <span className="label">{t("mcp.importDialog.targetAgents")}</span>
              <div className="stack-sm">
                {agentOptions.map((agent) => (
                  <label className="checkbox-row" key={agent.id}>
                    <input
                      type="checkbox"
                      checked={agents[agent.id] ?? false}
                      onChange={(event) => setAgents((current) => ({ ...current, [agent.id]: event.target.checked }))}
                    />
                    <span>{agent.label} <span className="muted text-xs">{agent.id}</span></span>
                  </label>
                ))}
              </div>
            </div>
            <div>
              <label className="label" htmlFor="mcp-scope">{t("mcp.importDialog.scope")}</label>
              <select id="mcp-scope" className="select" value={scope} onChange={(event) => setScope(event.target.value as Scope)}>
                <option value="global">{t("common.global")}</option>
                <option value="project">{t("common.project")}</option>
              </select>
              {scope === "project" && !workspace ? <div className="field-error">{t("mcp.importDialog.workspaceRequired")}</div> : null}
            </div>
          </div>
        </>
      ) : null}
    </Modal>
  );
}
