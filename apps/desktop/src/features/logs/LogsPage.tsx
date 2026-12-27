import { useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { RefreshCw, ScrollText } from "lucide-react";
import { useTranslation } from "react-i18next";
import { api, normalizeError } from "../../services/ipc";
import { queryKeys } from "../../services/hooks";
import type { OperationRecord } from "../../types/api";
import {
  Badge,
  Button,
  EmptyState,
  ErrorBox,
  LoadingBlock,
  PageHeader,
  formatDateTime,
} from "../../components/ui";
import type { BadgeTone } from "../../components/ui";
import { operationTypeLabel, summaryLabel } from "../../utils/localize";

function statusTone(status: string): BadgeTone {
  if (status === "completed") return "success";
  if (status === "failed" || status === "rollback_failed") return "danger";
  if (status === "rolled_back") return "warning";
  if (status === "cancelled") return "muted";
  return "accent";
}

function duration(record: OperationRecord): string {
  if (!record.completedAt) return "—";
  const start = new Date(record.startedAt).getTime();
  const end = new Date(record.completedAt).getTime();
  if (!Number.isFinite(start) || !Number.isFinite(end) || end < start) return "—";
  const ms = end - start;
  if (ms < 1000) return `${ms} ms`;
  if (ms < 60_000) return `${(ms / 1000).toFixed(1)} s`;
  return `${(ms / 60_000).toFixed(1)} min`;
}

export function LogsPage() {
  const { t } = useTranslation();
  const [autoRefresh, setAutoRefresh] = useState(false);
  const [statusFilter, setStatusFilter] = useState("all");
  const [typeFilter, setTypeFilter] = useState("all");
  const [search, setSearch] = useState("");
  const operations = useQuery({
    queryKey: queryKeys.operations(300),
    queryFn: () => api.operations(300),
    refetchInterval: autoRefresh ? 4000 : false,
  });

  const records = useMemo(() => operations.data ?? [], [operations.data]);
  const statuses = useMemo(
    () => Array.from(new Set(records.map((record) => record.status))).sort(),
    [records],
  );
  const types = useMemo(
    () => Array.from(new Set(records.map((record) => record.operationType))).sort(),
    [records],
  );
  const filtered = useMemo(() => {
    const needle = search.trim().toLowerCase();
    return records.filter((record) => {
      if (statusFilter !== "all" && record.status !== statusFilter) return false;
      if (typeFilter !== "all" && record.operationType !== typeFilter) return false;
      if (!needle) return true;
      return (
        summaryLabel(record.summary, t).toLowerCase().includes(needle) ||
        (record.errorMessage ?? "").toLowerCase().includes(needle) ||
        operationTypeLabel(record.operationType, t).toLowerCase().includes(needle)
      );
    });
  }, [records, search, statusFilter, t, typeFilter]);

  return (
    <div className="page">
      <PageHeader
        title={t("logs.title")}
        subtitle={t("logs.subtitle")}
        actions={
          <Button onClick={() => void operations.refetch()}>
            <RefreshCw /> {t("logs.refresh")}
          </Button>
        }
      />
      <div className="toolbar">
        <div className="search-input-wrap" style={{ minWidth: 240 }}>
          <span aria-hidden />
          <input
            className="input"
            style={{ paddingLeft: 9 }}
            data-page-search
            placeholder={t("logs.search")}
            value={search}
            onChange={(event) => setSearch(event.target.value)}
          />
        </div>
        <select className="select" value={statusFilter} onChange={(event) => setStatusFilter(event.target.value)} aria-label={t("logs.filterStatus")}>
          <option value="all">{t("logs.filterStatus")}: {t("logs.all")}</option>
          {statuses.map((status) => (
            <option key={status} value={status}>
              {t(`logs.statusLabels.${status}`, { defaultValue: status })}
            </option>
          ))}
        </select>
        <select className="select" value={typeFilter} onChange={(event) => setTypeFilter(event.target.value)} aria-label={t("logs.filterType")}>
          <option value="all">{t("logs.filterType")}: {t("logs.all")}</option>
          {types.map((type) => (
            <option key={type} value={type}>
              {operationTypeLabel(type, t)}
            </option>
          ))}
        </select>
        <label className="checkbox-row text-sm muted" style={{ marginLeft: "auto" }}>
          <input type="checkbox" checked={autoRefresh} onChange={(event) => setAutoRefresh(event.target.checked)} />
          {t("logs.autoRefresh")}
        </label>
      </div>
      {operations.isLoading ? <LoadingBlock /> : null}
      {operations.isError ? <ErrorBox message={normalizeError(operations.error).message} /> : null}
      {operations.data && records.length === 0 ? (
        <EmptyState icon={<ScrollText />}>{t("logs.empty")}</EmptyState>
      ) : null}
      {records.length > 0 && filtered.length === 0 ? <EmptyState>{t("logs.noMatch")}</EmptyState> : null}
      {filtered.length > 0 ? (
        <div className="table-wrap">
          <table className="data-table">
            <thead>
              <tr>
                <th>{t("logs.time")}</th>
                <th>{t("logs.type")}</th>
                <th>{t("logs.status")}</th>
                <th>{t("logs.summary")}</th>
                <th>{t("logs.duration")}</th>
                <th>{t("logs.error")}</th>
              </tr>
            </thead>
            <tbody>
              {filtered.map((record) => (
                <tr key={record.id}>
                  <td className="nowrap">{formatDateTime(record.startedAt)}</td>
                  <td className="nowrap">
                    {operationTypeLabel(record.operationType, t)}
                  </td>
                  <td>
                    <Badge tone={statusTone(record.status)}>
                      {t(`logs.statusLabels.${record.status}`, { defaultValue: record.status })}
                    </Badge>
                  </td>
                  <td className="break" style={{ minWidth: 260 }}>
                    {summaryLabel(record.summary, t)}
                  </td>
                  <td className="nowrap">{duration(record)}</td>
                  <td className="break text-xs text-danger" style={{ maxWidth: 360 }}>
                    {record.errorCode ? <div className="mono">{record.errorCode}</div> : null}
                    {record.errorMessage ?? ""}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : null}
    </div>
  );
}
