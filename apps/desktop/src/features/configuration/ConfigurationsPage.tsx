import { useQuery } from "@tanstack/react-query";
import { Settings2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { api, normalizeError } from "../../services/ipc";
import { queryKeys, useCurrentWorkspace } from "../../services/hooks";
import { Badge, EmptyState, ErrorBox, LoadingBlock, PageHeader } from "../../components/ui";
import { configKindLabel, configNoteLabel, scopeLabel } from "../../utils/localize";

export function ConfigurationsPage() {
  const { t } = useTranslation();
  const workspace = useCurrentWorkspace();
  const locations = useQuery({
    queryKey: queryKeys.configLocations(workspace),
    queryFn: () => api.configLocations(workspace),
  });

  return (
    <div className="page">
      <PageHeader title={t("configurations.title")} subtitle={t("configurations.subtitle")} />
      {locations.isLoading ? <LoadingBlock /> : null}
      {locations.isError ? <ErrorBox message={normalizeError(locations.error).message} /> : null}
      {locations.data && locations.data.length === 0 ? (
        <EmptyState icon={<Settings2 />}>{t("configurations.empty")}</EmptyState>
      ) : null}
      {locations.data && locations.data.length > 0 ? (
        <div className="table-wrap">
          <table className="data-table">
            <thead>
              <tr>
                <th>{t("configurations.agent")}</th>
                <th>{t("configurations.kind")}</th>
                <th>{t("configurations.scope")}</th>
                <th>{t("configurations.format")}</th>
                <th>{t("configurations.path")}</th>
                <th>{t("configurations.status")}</th>
                <th>{t("configurations.note")}</th>
              </tr>
            </thead>
            <tbody>
              {locations.data.map((location, index) => (
                <tr key={`${location.agentId}-${location.path}-${location.kind}-${index}`}>
                  <td className="nowrap">{location.agentId}</td>
                  <td>
                    <Badge tone={location.kind === "mcp" ? "accent" : "neutral"}>{configKindLabel(location.kind, t)}</Badge>
                  </td>
                  <td>{scopeLabel(location.scope, t)}</td>
                  <td className="mono">{location.format.toUpperCase()}</td>
                  <td className="mono break" style={{ minWidth: 260 }}>
                    {location.path}
                  </td>
                  <td>
                    {location.exists && location.readable ? (
                      <Badge tone="success">{t("configurations.readable")}</Badge>
                    ) : location.exists ? (
                      <Badge tone="warning">{t("configurations.unreadable")}</Badge>
                    ) : (
                      <Badge tone="muted">{t("configurations.missing")}</Badge>
                    )}
                  </td>
                  <td className="text-xs muted break" style={{ maxWidth: 320 }}>
                    {location.note ? configNoteLabel(location.note, t) : "—"}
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
