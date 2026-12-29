import { PathPicker } from "../../components/PathPicker";
import { useMemo, useState } from "react";
import { useNavigate, useSearchParams } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  ArrowUpDown,
  Check,
  Download,
  FileText,
  FolderOpen,
  Globe,
  Package,
  Play,
  Plus,
  Search,
  Sparkles,
  Trash2,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import {
  flexRender,
  getCoreRowModel,
  getSortedRowModel,
  useReactTable,
  type ColumnDef,
  type SortingState,
} from "@tanstack/react-table";
import { api, normalizeError } from "../../services/ipc";
import { queryKeys, useCurrentWorkspace, useInvalidateAll } from "../../services/hooks";
import { useUiStore } from "../../stores/ui";
import { scopeLabel, sourceLabel } from "../../utils/localize";
import type {
  OperationPlan,
  Scope,
  SkillSummary,
  SourceInspection,
} from "../../types/api";
import {
  Badge,
  Button,
  EmptyState,
  ErrorBox,
  FindingList,
  LoadingBlock,
  Modal,
  PageHeader,
  PlanReviewDialog,
  Spinner,
  formatBytes,
  truncateHash,
  type BadgeTone,
} from "../../components/ui";

const agentOptions = [
  { id: "codex", label: "OpenAI Codex" },
  { id: "claude-code", label: "Claude Code" },
  { id: "cursor", label: "Cursor" },
  { id: "gemini-cli", label: "Gemini CLI" },
  { id: "opencode", label: "OpenCode" },
];

const sourceKinds: Array<{ id: "local" | "zip" | "github"; labelKey: string }> = [
  { id: "local", labelKey: "skills.importDialog.local" },
  { id: "zip", labelKey: "skills.importDialog.zip" },
  { id: "github", labelKey: "skills.importDialog.github" },
];

function securityTone(status: string): BadgeTone {
  if (status === "clean") return "success";
  if (status === "blocked") return "danger";
  if (status === "findings") return "warning";
  return "muted";
}

function securityLabelKey(status: string): string {
  if (status === "blocked") return "skills.securityStatus.blocked";
  if (status === "findings") return "skills.securityStatus.findings";
  if (status === "clean") return "skills.securityStatus.clean";
  return "skills.securityStatus.unscanned";
}

type DetailTab = "overview" | "skillMd" | "files" | "installations" | "security";

export function SkillsPage() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const workspace = useCurrentWorkspace();
  const queryClient = useQueryClient();
  const invalidateAll = useInvalidateAll();
  const setTask = useUiStore((state) => state.setTask);
  const pushToast = useUiStore((state) => state.pushToast);
  const [searchParams] = useSearchParams();
  const skills = useQuery({ queryKey: queryKeys.skills(workspace), queryFn: () => api.skills.list(workspace) });
  const [search, setSearch] = useState("");
  const [sorting, setSorting] = useState<SortingState>([]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [detailTab, setDetailTab] = useState<DetailTab>("overview");
  const [importOpen, setImportOpen] = useState(
    () => searchParams.get("install") === "1" || Boolean(searchParams.get("github")),
  );
  const [distributeFor, setDistributeFor] = useState<SkillSummary | null>(null);
  const [plans, setPlans] = useState<OperationPlan[]>([]);
  const [busy, setBusy] = useState(false);
  const [scanningAll, setScanningAll] = useState(false);
  const [scanningLocation, setScanningLocation] = useState<string | null>(null);
  const [report, setReport] = useState<Awaited<ReturnType<typeof api.skills.scan>> | null>(null);
  const [reportSkillId, setReportSkillId] = useState<string | null>(null);

  const filteredSkills = useMemo(() => {
    const needle = search.trim().toLowerCase();
    const list = skills.data ?? [];
    if (!needle) return list;
    return list.filter((skill) => {
      const agents = skill.installations.map((installation) => installation.agentId).join(" ");
      return (
        skill.name.toLowerCase().includes(needle) ||
        skill.description.toLowerCase().includes(needle) ||
        skill.source.toLowerCase().includes(needle) ||
        agents.toLowerCase().includes(needle)
      );
    });
  }, [search, skills.data]);

  const columns = useMemo<ColumnDef<SkillSummary>[]>(
    () => [
      {
        id: "name",
        accessorFn: (row) => row.name,
        header: t("skills.name"),
        cell: ({ row }) => (
          <div style={{ minWidth: 180 }}>
            <div style={{ fontWeight: 600 }}>{row.original.name}</div>
            <div className="text-xs muted break" style={{ marginTop: 2, maxWidth: 380 }}>
              {row.original.description || "—"}
            </div>
          </div>
        ),
      },
      {
        id: "version",
        accessorFn: (row) => row.versionLabel,
        header: t("skills.version"),
        cell: ({ row }) => <span className="mono nowrap">{row.original.versionLabel}</span>,
      },
      {
        id: "source",
        accessorFn: (row) => row.source,
        header: t("skills.source"),
        cell: ({ row }) => <span className="text-xs muted break" style={{ maxWidth: 210 }}>{sourceLabel(row.original.source, t)}</span>,
      },
      {
        id: "agents",
        enableSorting: false,
        header: t("skills.installedAgents"),
        cell: ({ row }) => (
          <div className="tag-list" style={{ maxWidth: 250 }}>
            {agentOptions
              .filter((agent) => row.original.installations.some((installation) => installation.agentId === agent.id))
              .map((agent) => {
                const installation = row.original.installations.find((item) => item.agentId === agent.id);
                const managed = row.original.installations.some((item) => item.agentId === agent.id && item.managed);
                return (
                  <Badge key={agent.id} tone={managed ? "accent" : "neutral"} title={installation?.directory}>
                    {agent.id}{managed ? "" : ` · ${t("skills.detail.readOnly")}`}
                  </Badge>
                );
              })}
          </div>
        ),
      },
      {
        id: "security",
        accessorFn: (row) => row.securityStatus,
        header: t("skills.security"),
        cell: ({ row }) => (
          <Badge tone={securityTone(row.original.securityStatus)}>
            {t(securityLabelKey(row.original.securityStatus))}
            {row.original.securityFindings ? ` · ${row.original.securityFindings}` : ""}
          </Badge>
        ),
      },
      {
        id: "actions",
        enableSorting: false,
        header: t("skills.actions"),
        cell: ({ row }) => (
          <Button
            size="sm"
            variant="ghost"
            onClick={(event) => {
              event.stopPropagation();
              setSelectedId(row.original.id);
              setDetailTab("overview");
              setReport(null);
            }}
          >
            {t("skills.details")}
          </Button>
        ),
      },
    ],
    [t],
  );

  // TanStack Table v8 returns mutable callbacks that React Compiler cannot memoize;
  // this component is intentionally skipped by the compiler instead of risking stale UI.
  // eslint-disable-next-line react-hooks/incompatible-library
  const table = useReactTable({
    data: filteredSkills,
    columns,
    state: { sorting },
    onSortingChange: setSorting,
    getCoreRowModel: getCoreRowModel(),
    getSortedRowModel: getSortedRowModel(),
  });

  const selected = skills.data?.find((skill) => skill.id === selectedId) ?? skills.data?.[0] ?? null;
  const selectedReport = report && reportSkillId === selected?.id ? report : null;
  const primaryInstallation = selected?.installations[0] ?? null;

  const filesQuery = useQuery({
    queryKey: ["skill-files", selected?.id, primaryInstallation?.directory, detailTab],
    queryFn: () => api.skills.files(primaryInstallation?.directory ?? "", workspace),
    enabled: detailTab === "files" && Boolean(primaryInstallation),
  });
  const skillMdQuery = useQuery({
    queryKey: ["skill-md", selected?.id, primaryInstallation?.directory, detailTab],
    queryFn: () => api.skills.readFile(primaryInstallation?.directory ?? "", "SKILL.md", workspace),
    enabled: detailTab === "skillMd" && Boolean(primaryInstallation),
  });

  const scanAll = async () => {
    setScanningAll(true);
    setTask(t("skills.scanning"));
    try {
      const reports = await api.skills.scanAll(workspace);
      const findings = reports.reduce((total, item) => total + item.findings.length, 0);
      pushToast({
        kind: "success",
        title: t("skills.scanDone", { count: reports.length }),
        message: t("security.scanDone", { reports: reports.length, findings }),
      });
      await invalidateAll();
    } catch (error) {
      pushToast({ kind: "error", title: t("errors.actionFailed"), message: normalizeError(error).message });
    } finally {
      setScanningAll(false);
      setTask(null);
    }
  };

  const scanLocation = async (directory: string, skillId: string) => {
    setScanningLocation(directory);
    setTask(t("skills.detail.scanning"));
    try {
      const result = await api.skills.scan({ directory, workspace });
      setReport(result);
      setReportSkillId(skillId);
      pushToast({
        kind: result.blocked ? "error" : "success",
        title: t("skills.detail.scanDone", { count: result.findings.length }),
      });
      await invalidateAll();
    } catch (error) {
      pushToast({ kind: "error", title: t("errors.actionFailed"), message: normalizeError(error).message });
    } finally {
      setScanningLocation(null);
      setTask(null);
    }
  };

  const planRemove = async (skill: SkillSummary, agentIds?: string[]) => {
    setBusy(true);
    try {
      const plan = await api.skills.planRemove({
        skillName: skill.name,
        contentHash: skill.contentHash ?? null,
        agentIds: agentIds ?? null,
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
        if (plan.kind === "skillInstall") {
          await api.skills.executeInstall(plan.id);
        } else if (plan.kind === "skillRemove") {
          await api.skills.executeRemove(plan.id);
        } else {
          throw new Error(`Unsupported plan kind: ${plan.kind}`);
        }
      }
      pushToast({ kind: "success", title: t("planReview.applied") });
      setPlans([]);
      setReport(null);
      setDistributeFor(null);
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
        title={t("skills.title")}
        subtitle={t("skills.subtitle")}
        actions={
          <>
            <Button onClick={() => void scanAll()} disabled={scanningAll}>
              <Play /> {t("skills.scanAll")}
            </Button>
            <Button onClick={() => navigate("/discover")}>
              <Globe /> {t("githubSearch.queryLabel")}
            </Button>
            <Button variant="primary" onClick={() => setImportOpen(true)}>
              <Plus /> {t("skills.import")}
            </Button>
          </>
        }
      />
      <div className="toolbar">
        <div className="search-input-wrap">
          <Search />
          <input
            className="input"
            data-page-search
            placeholder={t("skills.search")}
            value={search}
            onChange={(event) => setSearch(event.target.value)}
          />
        </div>
        <Button variant="ghost" onClick={() => void queryClient.invalidateQueries({ queryKey: queryKeys.skills(workspace) })}>
          {t("common.refresh")}
        </Button>
      </div>

      {skills.isLoading ? <LoadingBlock /> : null}
      {skills.isError ? <ErrorBox message={normalizeError(skills.error).message} /> : null}
      {skills.data && skills.data.length === 0 ? (
        <EmptyState icon={<Sparkles />}>
          {t("skills.empty")}
        </EmptyState>
      ) : null}
      {skills.data && skills.data.length > 0 && filteredSkills.length === 0 ? (
        <EmptyState>{t("commands.noResults")}</EmptyState>
      ) : null}

      {skills.data && skills.data.length > 0 ? (
        <div className="with-detail">
          <div className="table-wrap">
            <table className="data-table">
              <thead>
                {table.getHeaderGroups().map((headerGroup) => (
                  <tr key={headerGroup.id}>
                    {headerGroup.headers.map((header) => (
                      <th key={header.id}>
                        {header.isPlaceholder ? null : header.column.getCanSort() ? (
                          <button type="button" className="sort-button" onClick={header.column.getToggleSortingHandler()}>
                            {flexRender(header.column.columnDef.header, header.getContext())}
                            <ArrowUpDown size={11} />
                            {header.column.getIsSorted() === "asc" ? "↑" : header.column.getIsSorted() === "desc" ? "↓" : ""}
                          </button>
                        ) : (
                          flexRender(header.column.columnDef.header, header.getContext())
                        )}
                      </th>
                    ))}
                  </tr>
                ))}
              </thead>
              <tbody>
                {table.getRowModel().rows.map((row) => (
                  <tr
                    key={row.id}
                    className={`clickable-row${row.original.id === selected?.id ? " selected" : ""}`}
                    onClick={() => {
                      setSelectedId(row.original.id);
                      setDetailTab("overview");
                      setReport(null);
                    }}
                  >
                    {row.getVisibleCells().map((cell) => (
                      <td key={cell.id}>{flexRender(cell.column.columnDef.cell, cell.getContext())}</td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>

          <aside className="panel detail-panel">
            <div className="detail-header">
              <div>
                <h2 className="detail-title">{selected?.name ?? t("skills.detail.title")}</h2>
                <div className="detail-subtitle">
                  {selected
                    ? `${selected.versionLabel} · ${t("skills.distributionCount", { count: selected.installations.length })}`
                    : t("skills.detail.selectHint")}
                </div>
              </div>
              {selected ? (
                <Button
                  size="sm"
                  onClick={() => setDistributeFor(selected)}
                  disabled={!selected.contentHash}
                  title={!selected.contentHash ? t("skills.distributeDialog.noHash") : undefined}
                >
                  <Download /> {t("skills.detail.distribute")}
                </Button>
              ) : null}
            </div>
            {selected ? (
              <div className="tabs" style={{ padding: "0 8px", marginBottom: 0 }}>
                {(["overview", "skillMd", "files", "installations", "security"] as DetailTab[]).map((tab) => (
                  <button
                    type="button"
                    key={tab}
                    className={`tab${detailTab === tab ? " active" : ""}`}
                    onClick={() => setDetailTab(tab)}
                  >
                    {t(`skills.detail.${tab}`)}
                  </button>
                ))}
              </div>
            ) : null}
            <div className="detail-body">
              {!selected ? (
                <div className="info-box">{t("skills.detail.selectHint")}</div>
              ) : detailTab === "overview" ? (
                <>
                  <div className="detail-section">
                    <p className="text-sm" style={{ margin: 0 }}>{selected.description || "—"}</p>
                  </div>
                  <dl className="kv">
                    <dt>{t("skills.detail.hash")}</dt>
                    <dd className="mono break" title={selected.contentHash ?? undefined}>{selected.contentHash ?? "—"}</dd>
                    <dt>{t("skills.detail.license")}</dt>
                    <dd>{selected.license ?? "—"}</dd>
                    <dt>{t("skills.detail.managedCount")}</dt>
                    <dd>{selected.managedInstallationIds.length}</dd>
                    <dt>{t("skills.source")}</dt>
                    <dd className="break">{sourceLabel(selected.source, t)}</dd>
                    <dt>{t("skills.detail.identifier")}</dt>
                    <dd className="mono break">{selected.id}</dd>
                    <dt>{t("skills.detail.fileCount")}</dt>
                    <dd>{primaryInstallation?.filesCount ?? 0}</dd>
                    <dt>{t("skills.detail.totalSize")}</dt>
                    <dd>{formatBytes(primaryInstallation?.sizeBytes ?? 0)}</dd>
                  </dl>
                  {primaryInstallation?.warnings.length ? (
                    <div className="detail-section" style={{ marginTop: 12 }}>
                      <div className="section-title">{t("common.warnings")}</div>
                      <div className="warning-box">
                        <ul style={{ margin: 0, paddingLeft: 18 }}>
                          {primaryInstallation.warnings.map((warning, index) => (
                            <li key={index} className="break">{warning}</li>
                          ))}
                        </ul>
                      </div>
                    </div>
                  ) : null}
                </>
              ) : detailTab === "skillMd" ? (
                skillMdQuery.isLoading ? <LoadingBlock /> : skillMdQuery.isError ? (
                  <ErrorBox message={`${t("skills.detail.fileReadError")}: ${normalizeError(skillMdQuery.error).message}`} />
                ) : (
                  <pre className="code-block">{skillMdQuery.data}</pre>
                )
              ) : detailTab === "files" ? (
                filesQuery.isLoading ? <LoadingBlock /> : filesQuery.isError ? (
                  <ErrorBox message={normalizeError(filesQuery.error).message} />
                ) : filesQuery.data && filesQuery.data.length > 0 ? (
                  <div className="file-list">
                    {filesQuery.data.map((file) => (
                      <div className="file-row" key={file.relativePath}>
                        <code>{file.relativePath}{file.executable ? " *" : ""}</code>
                        <span className="muted-2 text-xs nowrap">{formatBytes(file.size)}</span>
                      </div>
                    ))}
                  </div>
                ) : (
                  <div className="info-box">{t("skills.detail.noFiles")}</div>
                )
              ) : detailTab === "installations" ? (
                <>
                  {selected.installations.map((installation) => (
                    <div className="info-box" key={installation.id} style={{ marginBottom: 8 }}>
                      <div className="row wrap">
                        <Badge tone={installation.managed ? "accent" : "neutral"}>
                          {installation.managed ? t("skills.detail.managed") : installation.readOnly ? t("skills.detail.readOnly") : t("skills.detail.external")}
                        </Badge>
                        <Badge>{installation.agentId}</Badge>
                        <Badge>{scopeLabel(installation.scope, t)}</Badge>
                      </div>
                      <div className="mono text-xs break" style={{ marginTop: 6 }}>{installation.directory}</div>
                      {installation.sharedWith.length > 0 ? (
                        <div className="text-xs muted" style={{ marginTop: 4 }}>
                          {t("agents.sharedWith", { agents: installation.sharedWith.join(", ") })}
                        </div>
                      ) : null}
                      <div className="row wrap" style={{ marginTop: 8 }}>
                        <Button size="sm" onClick={() => void scanLocation(installation.directory, selected.id)} disabled={scanningLocation === installation.directory}>
                          {scanningLocation === installation.directory ? <Spinner /> : <Play />}
                          {scanningLocation === installation.directory ? t("skills.detail.scanning") : t("skills.detail.scanThis")}
                        </Button>
                        {installation.managed && !installation.readOnly ? (
                          <Button
                            size="sm"
                            variant="danger"
                            onClick={() => void planRemove(selected, [installation.agentId])}
                            disabled={busy}
                          >
                            <Trash2 /> {t("skills.detail.remove")}
                          </Button>
                        ) : null}
                      </div>
                    </div>
                  ))}
                  {selected.managedInstallationIds.length === 0 ? <div className="info-box">{t("skills.detail.externalHint")}</div> : null}
                  {selected.managedInstallationIds.length > 0 ? (
                    <div className="stack" style={{ marginTop: 8 }}>
                      <div className="text-xs muted">{t("skills.detail.uninstallHint")}</div>
                      <Button variant="danger" onClick={() => void planRemove(selected)} disabled={busy}>
                        <Trash2 /> {t("skills.detail.removeAll")}
                      </Button>
                    </div>
                  ) : null}
                </>
              ) : (
                <div className="stack">
                  <div className="scan-summary">
                    <span>
                      <strong>{t("skills.detail.securityStatusLabel")}:</strong>{" "}
                      {t(securityLabelKey(selected.securityStatus))}
                    </span>
                    {selected.securityFindings != null ? <span>{t("skills.detail.findingsCount", { count: selected.securityFindings })}</span> : null}
                  </div>
                  <div className="row wrap">
                    {primaryInstallation ? (
                      <Button variant="primary" onClick={() => void scanLocation(primaryInstallation.directory, selected.id)} disabled={scanningLocation === primaryInstallation.directory}>
                        {scanningLocation === primaryInstallation.directory ? <Spinner /> : <Play />}
                        {scanningLocation === primaryInstallation.directory ? t("skills.detail.scanning") : t("skills.detail.scanNow")}
                      </Button>
                    ) : null}
                  </div>
                  {selectedReport ? (
                    <>
                      {selectedReport.blocked ? <div className="error-box">{t("skills.detail.blockedHint")}</div> : null}
                      <div className="scan-summary">
                        <span>{t("common.files")}: {selectedReport.filesScanned}</span>
                        <span>{t("common.size")}: {formatBytes(selectedReport.bytesScanned)}</span>
                        <span>{t("common.warnings")}: {selectedReport.findings.length}</span>
                        <span>{t("common.version")}: {selectedReport.rulesVersion}</span>
                      </div>
                      <FindingList findings={selectedReport.findings} emptyLabel={t("security.noFindings")} />
                      <div className="detail-section">
                        <div className="section-title">{t("skills.detail.limitations")}</div>
                        <ul className="feature-list text-xs">
                          {selectedReport.limitations.map((limitation) => (
                            <li key={limitation} className="break">{limitation}</li>
                          ))}
                        </ul>
                      </div>
                    </>
                  ) : (
                    <div className="info-box">{t("skills.detail.noReport")}</div>
                  )}
                </div>
              )}
            </div>
          </aside>
        </div>
      ) : null}

      {importOpen ? (
        <ImportSkillDialog
          workspace={workspace}
          initialGithubUrl={searchParams.get("github") ?? ""}
          onClose={() => setImportOpen(false)}
          onPlans={(nextPlans) => {
            setImportOpen(false);
            setPlans(nextPlans);
          }}
        />
      ) : null}
      {distributeFor ? (
        <DistributeSkillDialog
          skill={distributeFor}
          workspace={workspace}
          onClose={() => setDistributeFor(null)}
          onPlan={(plan) => {
            setDistributeFor(null);
            setPlans([plan]);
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

function ImportSkillDialog({
  workspace,
  initialGithubUrl,
  onClose,
  onPlans,
}: {
  workspace: string | null;
  initialGithubUrl?: string;
  onClose: () => void;
  onPlans: (plans: OperationPlan[]) => void;
}) {
  const { t } = useTranslation();
  const [sourceKind, setSourceKind] = useState<"local" | "zip" | "github">(
    initialGithubUrl ? "github" : "local",
  );
  const [pathValue, setPathValue] = useState("");
  const [githubValue, setGithubValue] = useState(initialGithubUrl ?? "");
  const [scope, setScope] = useState<Scope>("global");
  const [agents, setAgents] = useState<Record<string, boolean>>({ codex: true, "claude-code": false, cursor: false });
  const [overwrite, setOverwrite] = useState(false);
  const [inspection, setInspection] = useState<SourceInspection | null>(null);
  const [selectedCandidates, setSelectedCandidates] = useState<Record<string, boolean>>({});
  const [inspectBusy, setInspectBusy] = useState(false);
  const [planBusy, setPlanBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const changeSource = (value: string) => {
    setInspection(null);
    setSelectedCandidates({});
    setError(null);
    if (sourceKind === "github") setGithubValue(value);
    else setPathValue(value);
  };

  const inspect = async () => {
    setError(null);
    setInspection(null);
    const source =
      sourceKind === "github"
        ? { kind: "github" as const, url: githubValue.trim() }
        : { kind: sourceKind, path: pathValue.trim() };
    if (sourceKind === "github" ? !source.url : !source.path) {
      setError(t("skills.importDialog.pathRequired"));
      return;
    }
    setInspectBusy(true);
    try {
      const result = await api.skills.inspectSource(source);
      setInspection(result);
      const selected: Record<string, boolean> = {};
      for (const candidate of result.candidates) {
        selected[candidate.id] = candidate.valid;
      }
      setSelectedCandidates(selected);
    } catch (inspectError) {
      setError(normalizeError(inspectError).message);
    } finally {
      setInspectBusy(false);
    }
  };

  const plan = async () => {
    if (!inspection) return;
    setError(null);
    const candidateIds = Object.entries(selectedCandidates).filter(([, selected]) => selected).map(([id]) => id);
    const agentIds = Object.entries(agents).filter(([, selected]) => selected).map(([id]) => id);
    if (candidateIds.length === 0) {
      setError(t("skills.importDialog.noCandidatesSelected"));
      return;
    }
    if (agentIds.length === 0) {
      setError(t("skills.importDialog.noAgents"));
      return;
    }
    if (scope === "project" && !workspace) {
      setError(t("skills.importDialog.workspaceRequired"));
      return;
    }
    setPlanBusy(true);
    try {
      const plans = await api.skills.planInstall({
        inspectionId: inspection.inspectionId,
        candidateIds,
        agentIds,
        scope,
        workspace: scope === "project" ? workspace : null,
        overwrite,
      });
      onPlans(plans);
    } catch (planError) {
      setError(normalizeError(planError).message);
    } finally {
      setPlanBusy(false);
    }
  };

  const validCandidates = inspection?.candidates.filter((candidate) => candidate.valid) ?? [];

  return (
    <Modal
      open
      wide
      onOpenChange={(value) => {
        if (!value && !planBusy) onClose();
      }}
      title={t("skills.importDialog.title")}
      description={t("skills.subtitle")}
      footer={
        <>
          <Button onClick={onClose} disabled={planBusy}>{t("common.cancel")}</Button>
          <Button variant="primary" onClick={() => void plan()} disabled={!inspection || planBusy || validCandidates.length === 0}>
            {planBusy ? <Spinner /> : <Package />} {planBusy ? t("skills.importDialog.planning") : t("skills.importDialog.plan")}
          </Button>
        </>
      }
    >
      <div className="field">
        <span className="label">{t("skills.importDialog.sourceKind")}</span>
        <div className="row wrap">
          {sourceKinds.map((kind) => (
            <Button
              key={kind.id}
              size="sm"
              disabled={inspectBusy || planBusy}
              variant={sourceKind === kind.id ? "primary" : "default"}
              onClick={() => {
                setSourceKind(kind.id);
                setInspection(null);
                setError(null);
              }}
            >
              {kind.id === "local" ? <FolderOpen size={13} /> : kind.id === "zip" ? <FileText size={13} /> : <Globe size={13} />}
              {t(kind.labelKey)}
            </Button>
          ))}
        </div>
      </div>
      {sourceKind === "github" ? (
        <div className="field">
          <label className="label" htmlFor="skill-github">{t("skills.importDialog.github")}</label>
          <input id="skill-github" className="input mono" placeholder={t("skills.importDialog.githubPlaceholder")} value={githubValue} disabled={inspectBusy || planBusy} onChange={(event) => changeSource(event.target.value)} />
          <div className="field-hint">{t("skills.importDialog.githubHint")}</div>
        </div>
      ) : (
        <div className="field">
          <label className="label" htmlFor="skill-path">{sourceKind === "zip" ? t("skills.importDialog.zip") : t("skills.importDialog.local")}</label>
          <div className="path-field">
            <input id="skill-path" className="input mono" placeholder={sourceKind === "zip" ? t("skills.importDialog.zipPlaceholder") : t("skills.importDialog.localPlaceholder")} value={pathValue} disabled={inspectBusy || planBusy} onChange={(event) => changeSource(event.target.value)} />
            <PathPicker kind={sourceKind === "zip" ? "zip" : "folder"} disabled={inspectBusy || planBusy}
              label={t(sourceKind === "zip" ? "skills.importDialog.zip" : "skills.importDialog.local")}
              onPick={changeSource} />
          </div>
          <div className="field-hint">{sourceKind === "zip" ? t("skills.importDialog.zipHint") : t("skills.importDialog.localHint")}</div>
        </div>
      )}
      <div className="row" style={{ marginBottom: 12 }}>
        <Button onClick={() => void inspect()} disabled={inspectBusy}>
          {inspectBusy ? <Spinner /> : <Search />} {inspectBusy ? t("skills.importDialog.inspecting") : t("skills.importDialog.inspect")}
        </Button>
      </div>
      {error ? <div style={{ marginBottom: 10 }}><ErrorBox message={error} /></div> : null}

      {inspection ? (
        <>
          <div className="scan-summary" style={{ marginBottom: 10 }}>
            <span><strong>{sourceLabel(inspection.sourceKind, t)}</strong></span>
            <span className="break">{inspection.sourceDisplay}</span>
            {inspection.commitSha ? <span className="mono">{t("skills.importDialog.commit")} {truncateHash(inspection.commitSha, 12)}</span> : null}
          </div>
          {inspection.warnings.map((warning) => (
            <div className="warning-box" style={{ marginBottom: 8 }} key={warning}>{warning}</div>
          ))}
          <div className="row-between" style={{ marginBottom: 6 }}>
            <div className="section-title" style={{ margin: 0 }}>{t("skills.importDialog.candidates")}</div>
            {validCandidates.length > 1 ? (
              <Button
                size="sm"
                variant="ghost"
                onClick={() => setSelectedCandidates(Object.fromEntries(validCandidates.map((candidate) => [candidate.id, true])))}
              >
                <Check /> {t("skills.importDialog.selectAll")}
              </Button>
            ) : null}
          </div>
          {inspection.candidates.length === 0 ? (
            <div className="info-box">{t("skills.importDialog.noCandidates")}</div>
          ) : (
            <div className="candidate-list" style={{ marginBottom: 12 }}>
              {inspection.candidates.map((candidate) => {
                const selected = selectedCandidates[candidate.id] ?? false;
                return (
                  <label className={`candidate-item${candidate.valid ? "" : " disabled"}${selected ? " selected" : ""}`} key={candidate.id}>
                    <input
                      type="checkbox"
                      checked={selected}
                      disabled={!candidate.valid}
                      onChange={(event) => setSelectedCandidates((current) => ({ ...current, [candidate.id]: event.target.checked }))}
                    />
                    <div className="grow">
                      <div className="row wrap">
                        <strong>{candidate.name}</strong>
                        <Badge tone={candidate.valid ? "success" : "danger"}>
                          {candidate.valid ? t("skills.importDialog.valid") : t("skills.importDialog.invalid")}
                        </Badge>
                        <span className="muted text-xs">{candidate.versionLabel ?? t("common.unknown")}</span>
                      </div>
                      <div className="text-xs muted break" style={{ marginTop: 3 }}>{candidate.description || "—"}</div>
                      <div className="text-xs muted-2 mono break" style={{ marginTop: 3 }}>
                        {candidate.id} · {candidate.fileCount} {t("common.files")} · {formatBytes(candidate.sizeBytes)} · {truncateHash(candidate.contentHash)}
                      </div>
                      {candidate.warnings.length > 0 ? (
                        <div className="text-xs text-warning break" style={{ marginTop: 4 }}>
                          {candidate.warnings.join(" · ")}
                        </div>
                      ) : null}
                    </div>
                  </label>
                );
              })}
            </div>
          )}
          <div className="field-row">
            <div>
              <span className="label">{t("skills.importDialog.targetAgents")}</span>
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
              <label className="label" htmlFor="skill-scope">{t("skills.importDialog.scope")}</label>
              <select id="skill-scope" className="select" value={scope} onChange={(event) => setScope(event.target.value as Scope)}>
                <option value="global">{t("common.global")}</option>
                <option value="project">{t("common.project")}</option>
              </select>
              {scope === "project" && !workspace ? <div className="field-error">{t("skills.importDialog.workspaceRequired")}</div> : null}
              <label className="checkbox-row" style={{ marginTop: 12 }}>
                <input type="checkbox" checked={overwrite} onChange={(event) => setOverwrite(event.target.checked)} />
                <span>
                  {t("skills.importDialog.overwrite")}
                  <div className="field-hint">{t("skills.importDialog.overwriteHint")}</div>
                </span>
              </label>
            </div>
          </div>
        </>
      ) : null}
    </Modal>
  );
}

function DistributeSkillDialog({
  skill,
  workspace,
  onClose,
  onPlan,
}: {
  skill: SkillSummary;
  workspace: string | null;
  onClose: () => void;
  onPlan: (plan: OperationPlan) => void;
}) {
  const { t } = useTranslation();
  const [scope, setScope] = useState<Scope>("global");
  const [agents, setAgents] = useState<Record<string, boolean>>({ codex: false, "claude-code": false, cursor: false });
  const [overwrite, setOverwrite] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const submit = async () => {
    setError(null);
    if (!skill.contentHash) {
      setError(t("skills.distributeDialog.noHash"));
      return;
    }
    const agentIds = Object.entries(agents).filter(([, selected]) => selected).map(([id]) => id);
    if (agentIds.length === 0) {
      setError(t("skills.distributeDialog.noAgents"));
      return;
    }
    if (scope === "project" && !workspace) {
      setError(t("skills.distributeDialog.workspaceRequired"));
      return;
    }
    setBusy(true);
    try {
      const plan = await api.skills.planDistribute({
        skillName: skill.name,
        contentHash: skill.contentHash,
        agentIds,
        scope,
        workspace: scope === "project" ? workspace : null,
        overwrite,
      });
      onPlan(plan);
    } catch (planError) {
      setError(normalizeError(planError).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      open
      onOpenChange={(value) => {
        if (!value && !busy) onClose();
      }}
      title={`${t("skills.distributeDialog.title")} · ${skill.name}`}
      description={t("skills.distributeDialog.hint")}
      footer={
        <>
          <Button onClick={onClose} disabled={busy}>{t("common.cancel")}</Button>
          <Button variant="primary" onClick={() => void submit()} disabled={busy}>
            {busy ? <Spinner /> : <Download />} {busy ? t("skills.distributeDialog.planning") : t("skills.distributeDialog.plan")}
          </Button>
        </>
      }
    >
      {error ? <div style={{ marginBottom: 10 }}><ErrorBox message={error} /></div> : null}
      <div className="field-row">
        <div>
          <span className="label">{t("skills.distributeDialog.targetAgents")}</span>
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
          <label className="label" htmlFor="distribute-scope">{t("skills.distributeDialog.scope")}</label>
          <select id="distribute-scope" className="select" value={scope} onChange={(event) => setScope(event.target.value as Scope)}>
            <option value="global">{t("common.global")}</option>
            <option value="project">{t("common.project")}</option>
          </select>
          {scope === "project" && !workspace ? <div className="field-error">{t("skills.distributeDialog.workspaceRequired")}</div> : null}
          <label className="checkbox-row" style={{ marginTop: 12 }}>
            <input type="checkbox" checked={overwrite} onChange={(event) => setOverwrite(event.target.checked)} />
            <span>{t("skills.distributeDialog.overwrite")}</span>
          </label>
        </div>
      </div>
    </Modal>
  );
}
