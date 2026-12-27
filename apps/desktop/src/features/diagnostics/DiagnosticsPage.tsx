import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ExternalLink, Play } from "lucide-react";
import { useTranslation } from "react-i18next";
import { api, normalizeError } from "../../services/ipc";
import { queryKeys } from "../../services/hooks";
import { useUiStore } from "../../stores/ui";
import { Badge, Button, EmptyState, ErrorBox, LoadingBlock, PageHeader } from "../../components/ui";

export function DiagnosticsPage() {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const setTask = useUiStore((state) => state.setTask);
  const pushToast = useUiStore((state) => state.pushToast);
  const [busy, setBusy] = useState(false);
  const diagnostics = useQuery({ queryKey: queryKeys.diagnostics, queryFn: api.diagnostics });

  const run = async () => {
    setBusy(true);
    setTask(t("diagnostics.running"));
    try {
      const tools = await api.diagnostics();
      queryClient.setQueryData(queryKeys.diagnostics, tools);
      const missing = tools.filter((tool) => !tool.installed).length;
      pushToast({
        kind: missing > 0 ? "info" : "success",
        title: t("diagnostics.run"),
        message: missing > 0 ? t("dashboard.envMissing", { tools: tools.filter((tool) => !tool.installed).map((tool) => tool.displayName).join(", ") }) : t("dashboard.envAllOk"),
      });
    } catch (error) {
      pushToast({ kind: "error", title: t("errors.actionFailed"), message: normalizeError(error).message });
    } finally {
      setBusy(false);
      setTask(null);
    }
  };

  const openUrl = async (url: string) => {
    try {
      await api.openExternalUrl(url);
    } catch (error) {
      pushToast({ kind: "error", title: t("errors.actionFailed"), message: normalizeError(error).message });
    }
  };

  return (
    <div className="page">
      <PageHeader
        title={t("diagnostics.title")}
        subtitle={t("diagnostics.subtitle")}
        actions={
          <Button variant="primary" onClick={() => void run()} disabled={busy}>
            <Play /> {t("diagnostics.run")}
          </Button>
        }
      />
      {diagnostics.isLoading ? <LoadingBlock /> : null}
      {diagnostics.isError ? <ErrorBox message={normalizeError(diagnostics.error).message} /> : null}
      {diagnostics.data && diagnostics.data.length === 0 ? (
        <EmptyState>{t("diagnostics.empty")}</EmptyState>
      ) : null}
      {diagnostics.data && diagnostics.data.length > 0 ? (
        <div className="table-wrap">
          <table className="data-table">
            <thead>
              <tr>
                <th>{t("diagnostics.tool")}</th>
                <th>{t("diagnostics.status")}</th>
                <th>{t("diagnostics.version")}</th>
                <th>{t("diagnostics.path")}</th>
                <th>{t("diagnostics.hint")}</th>
              </tr>
            </thead>
            <tbody>
              {diagnostics.data.map((tool) => {
                const message =
                  tool.message === "Not found on PATH"
                    ? t("diagnostics.messages.notFound")
                    : tool.message?.startsWith("Executable exists")
                      ? t("diagnostics.messages.versionProbe")
                      : tool.message;
                const hint = t(`diagnostics.hints.${tool.id}`, { defaultValue: tool.installHint });
                return (
                <tr key={tool.id}>
                  <td className="nowrap">
                    <strong>{tool.displayName}</strong>
                    <div className="muted-2 text-xs mono">{tool.executable}</div>
                  </td>
                  <td>
                    {tool.installed ? (
                      <Badge tone="success">{t("diagnostics.installed")}</Badge>
                    ) : (
                      <Badge tone="danger">{t("diagnostics.missing")}</Badge>
                    )}
                  </td>
                  <td className="mono break" style={{ maxWidth: 240 }}>
                    {tool.version ?? <span className="muted">{t("diagnostics.noVersion")}</span>}
                  </td>
                  <td className="mono break" style={{ maxWidth: 330, minWidth: 180 }}>
                    {tool.path ?? "—"}
                  </td>
                  <td style={{ maxWidth: 320 }}>
                    <div className="text-xs muted">{message ?? hint}</div>
                    {tool.installed ? null : (
                      <div className="row" style={{ marginTop: 6 }}>
                        <Button size="sm" variant="ghost" onClick={() => void openUrl(tool.installUrl)}>
                          <ExternalLink /> {t("diagnostics.openInstall")}
                        </Button>
                      </div>
                    )}
                  </td>
                </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      ) : null}
    </div>
  );
}
