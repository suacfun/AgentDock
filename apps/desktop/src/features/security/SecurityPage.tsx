import { useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Play, ShieldAlert, ShieldCheck } from "lucide-react";
import { useTranslation } from "react-i18next";
import { api, normalizeError } from "../../services/ipc";
import { queryKeys, useCurrentWorkspace, useInvalidateAll } from "../../services/hooks";
import { useUiStore } from "../../stores/ui";
import type { SecurityFinding, Severity } from "../../types/api";
import {
  Badge,
  Button,
  EmptyState,
  ErrorBox,
  LoadingBlock,
  PageHeader,
  SeverityBadge,
  formatDateTime,
} from "../../components/ui";

const severities: Severity[] = ["critical", "high", "medium", "low", "informational"];

export function SecurityPage() {
  const { t } = useTranslation();
  const workspace = useCurrentWorkspace();
  const invalidateAll = useInvalidateAll();
  const setTask = useUiStore((state) => state.setTask);
  const pushToast = useUiStore((state) => state.pushToast);
  const summary = useQuery({ queryKey: queryKeys.securitySummary, queryFn: api.security.summary });
  const findings = useQuery({ queryKey: queryKeys.securityFindings, queryFn: api.security.findings });
  const [severity, setSeverity] = useState<string>("all");
  const [category, setCategory] = useState<string>("all");
  const [search, setSearch] = useState("");
  const [selected, setSelected] = useState<SecurityFinding | null>(null);
  const [scanning, setScanning] = useState(false);

  const data = useMemo(() => findings.data ?? [], [findings.data]);
  const categories = useMemo(
    () => Array.from(new Set(data.map((finding) => finding.category))).sort(),
    [data],
  );
  const filtered = useMemo(() => {
    const needle = search.trim().toLowerCase();
    return data.filter((finding) => {
      if (severity !== "all" && finding.severity !== severity) return false;
      if (category !== "all" && finding.category !== category) return false;
      if (!needle) return true;
      return (
        finding.ruleId.toLowerCase().includes(needle) ||
        finding.filePath.toLowerCase().includes(needle) ||
        finding.evidence.toLowerCase().includes(needle) ||
        finding.explanation.toLowerCase().includes(needle)
      );
    });
  }, [category, data, search, severity]);

  const scanAll = async () => {
    setScanning(true);
    setTask(t("security.scanning"));
    try {
      const reports = await api.skills.scanAll(workspace);
      const count = reports.reduce((total, report) => total + report.findings.length, 0);
      pushToast({
        kind: "success",
        title: t("security.scanDone", { reports: reports.length, findings: count }),
      });
      await invalidateAll();
    } catch (error) {
      pushToast({ kind: "error", title: t("errors.actionFailed"), message: normalizeError(error).message });
    } finally {
      setScanning(false);
      setTask(null);
    }
  };

  return (
    <div className="page">
      <PageHeader
        title={t("security.title")}
        subtitle={t("security.subtitle")}
        actions={
          <Button variant="primary" onClick={() => void scanAll()} disabled={scanning}>
            <Play /> {t("security.scanAll")}
          </Button>
        }
      />
      {summary.data ? (
        <div className="stat-grid">
          <div className="panel stat-card">
            <div className="stat-label">{t("security.statTotal")}</div>
            <div className="stat-value">{summary.data.totalFindings}</div>
          </div>
          <div className="panel stat-card">
            <div className="stat-label">{t("security.statBlocking")}</div>
            <div className="stat-value" style={{ color: summary.data.blockingFindings > 0 ? "var(--danger)" : undefined }}>
              {summary.data.blockingFindings}
            </div>
          </div>
          <div className="panel stat-card">
            <div className="stat-label">{t("security.statLastScan")}</div>
            <div className="stat-value small" style={{ marginTop: 10 }}>
              {summary.data.lastScanAt ? formatDateTime(summary.data.lastScanAt) : t("security.noLastScan")}
            </div>
          </div>
          <div className="panel stat-card">
            <div className="stat-label">{t("security.tableSeverity")}</div>
            <div className="tag-list" style={{ marginTop: 9 }}>
              {severities.map((level) => (
                <Badge key={level} tone={level === "critical" || level === "high" ? "danger" : level === "medium" ? "warning" : "neutral"}>
                  {t(`security.severity.${level}`)} {summary.data.bySeverity[level] ?? 0}
                </Badge>
              ))}
            </div>
          </div>
        </div>
      ) : null}

      <div className="toolbar">
        <div className="search-input-wrap" style={{ minWidth: 260 }}>
          <span aria-hidden />
          <input
            className="input"
            style={{ paddingLeft: 9 }}
            data-page-search
            placeholder={t("security.filterSearch")}
            value={search}
            onChange={(event) => setSearch(event.target.value)}
          />
        </div>
        <select className="select" value={severity} onChange={(event) => setSeverity(event.target.value)} aria-label={t("security.filterSeverity")}>
          <option value="all">{t("security.filterSeverity")}: {t("security.all")}</option>
          {severities.map((level) => (
            <option key={level} value={level}>{t(`security.severity.${level}`)}</option>
          ))}
        </select>
        <select className="select" value={category} onChange={(event) => setCategory(event.target.value)} aria-label={t("security.filterCategory")}>
          <option value="all">{t("security.filterCategory")}: {t("security.all")}</option>
          {categories.map((item) => (
            <option key={item} value={item}>{item}</option>
          ))}
        </select>
      </div>

      {findings.isLoading ? <LoadingBlock /> : null}
      {findings.isError ? <ErrorBox message={normalizeError(findings.error).message} /> : null}
      {findings.data && data.length === 0 ? (
        <EmptyState icon={summary.data?.lastScanAt ? <ShieldCheck /> : <ShieldAlert />} title={summary.data?.lastScanAt ? t("security.noFindingsTitle") : t("security.emptyTitle")}>
          {summary.data?.lastScanAt ? t("security.noFindings") : t("security.empty")}
        </EmptyState>
      ) : null}

      {data.length > 0 ? (
        <div className="with-detail">
          <div>
            {filtered.length === 0 ? <EmptyState>{t("security.noMatch")}</EmptyState> : null}
            {filtered.length > 0 ? (
              <div className="table-wrap">
                <table className="data-table">
                  <thead>
                    <tr>
                      <th>{t("security.tableSeverity")}</th>
                      <th>{t("security.tableRule")}</th>
                      <th>{t("security.tableCategory")}</th>
                      <th>{t("security.tableFile")}</th>
                      <th>{t("security.tableEvidence")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {filtered.map((finding, index) => (
                      <tr
                        key={`${finding.ruleId}-${finding.filePath}-${finding.lineNumber ?? 0}-${index}`}
                        className={`clickable-row${selected === finding ? " selected" : ""}`}
                        onClick={() => setSelected(finding)}
                      >
                        <td><SeverityBadge severity={finding.severity} /></td>
                        <td className="mono nowrap">{finding.ruleId}</td>
                        <td className="nowrap">{finding.category}</td>
                        <td className="mono break" style={{ maxWidth: 300 }}>{finding.filePath}{finding.lineNumber ? `:${finding.lineNumber}` : ""}</td>
                        <td className="text-xs muted break" style={{ maxWidth: 360 }}>{finding.evidence}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            ) : null}
            <div className="site-footer-note">{t("security.subtitle")}</div>
          </div>
          <aside className="panel detail-panel">
            <div className="detail-header">
              <div>
                <h2 className="detail-title">{selected ? selected.ruleId : t("security.detailTitle")}</h2>
                <div className="detail-subtitle">{selected ? `${selected.category} · ${selected.filePath}${selected.lineNumber ? `:${selected.lineNumber}` : ""}` : t("security.selectHint")}</div>
              </div>
            </div>
            <div className="detail-body">
              {selected ? (
                <>
                  <div className="detail-section">
                    <div className="row wrap">
                      <SeverityBadge severity={selected.severity} />
                      <Badge>{t(`security.kindLabel.${selected.kind}`)}</Badge>
                      {selected.blocking ? <Badge tone="danger">{t("security.blocking")}</Badge> : null}
                    </div>
                  </div>
                  <div className="detail-section">
                    <div className="section-title">{t("security.evidence")}</div>
                    <pre className="code-block">{selected.evidence}</pre>
                  </div>
                  <div className="detail-section">
                    <div className="section-title">{t("security.explanation")}</div>
                    <div className="text-sm break">{selected.explanation}</div>
                  </div>
                  <div className="detail-section">
                    <div className="section-title">{t("security.recommendation")}</div>
                    <div className="warning-box">{selected.recommendation}</div>
                  </div>
                  <dl className="kv">
                    <dt>{t("security.version")}</dt>
                    <dd className="mono">{selected.ruleVersion}</dd>
                    <dt>{t("security.kind")}</dt>
                    <dd>{t(`security.kindLabel.${selected.kind}`)}</dd>
                    <dt>{t("security.line")}</dt>
                    <dd>{selected.lineNumber ?? "—"}</dd>
                  </dl>
                </>
              ) : (
                <div className="info-box">{t("security.selectHint")}</div>
              )}
            </div>
          </aside>
        </div>
      ) : null}
    </div>
  );
}
