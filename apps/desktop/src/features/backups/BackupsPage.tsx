import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Archive, Plus, RotateCcw, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import { api, normalizeError } from "../../services/ipc";
import { queryKeys, useCurrentWorkspace, useInvalidateAll } from "../../services/hooks";
import { useUiStore } from "../../stores/ui";
import type { OperationPlan } from "../../types/api";
import {
  Badge,
  Button,
  ConfirmDialog,
  EmptyState,
  ErrorBox,
  LoadingBlock,
  PageHeader,
  PlanReviewDialog,
  formatBytes,
  formatDateTime,
} from "../../components/ui";

export function BackupsPage() {
  const { t } = useTranslation();
  const workspace = useCurrentWorkspace();
  const invalidateAll = useInvalidateAll();
  const setTask = useUiStore((state) => state.setTask);
  const pushToast = useUiStore((state) => state.pushToast);
  const backups = useQuery({ queryKey: queryKeys.backups, queryFn: api.backups.list });
  const [plans, setPlans] = useState<OperationPlan[]>([]);
  const [busy, setBusy] = useState(false);
  const [deleteId, setDeleteId] = useState<string | null>(null);
  const [createBusy, setCreateBusy] = useState(false);

  const createBackup = async () => {
    setCreateBusy(true);
    setTask(t("backups.creating"));
    try {
      const record = await api.backups.create(workspace);
      pushToast({
        kind: "success",
        title: t("backups.created"),
        message: `${record.id} · ${t("backups.files")}: ${record.fileCount}`,
      });
      await invalidateAll();
    } catch (error) {
      pushToast({ kind: "error", title: t("dashboard.backupFailed"), message: normalizeError(error).message });
    } finally {
      setCreateBusy(false);
      setTask(null);
    }
  };

  const previewRestore = async (id: string) => {
    setBusy(true);
    try {
      const plan = await api.backups.planRestore(id);
      setPlans([plan]);
    } catch (error) {
      pushToast({ kind: "error", title: t("errors.actionFailed"), message: normalizeError(error).message });
    } finally {
      setBusy(false);
    }
  };

  const applyRestore = async () => {
    if (plans.length === 0) return;
    setBusy(true);
    setTask(t("planReview.applying"));
    try {
      for (const plan of plans) {
        await api.backups.executeRestore(plan.id);
      }
      pushToast({ kind: "success", title: t("planReview.applied") });
      setPlans([]);
      await invalidateAll();
    } catch (error) {
      pushToast({ kind: "error", title: t("errors.actionFailed"), message: normalizeError(error).message });
    } finally {
      setBusy(false);
      setTask(null);
    }
  };

  const discardPlans = async () => {
    const pending = plans;
    setPlans([]);
    await Promise.allSettled(pending.map((plan) => api.plans.discard(plan.id)));
  };

  const deleteBackup = async () => {
    if (!deleteId) return;
    setBusy(true);
    try {
      await api.backups.delete(deleteId);
      pushToast({ kind: "success", title: t("backups.deleted") });
      setDeleteId(null);
      await invalidateAll();
    } catch (error) {
      pushToast({ kind: "error", title: t("errors.actionFailed"), message: normalizeError(error).message });
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="page">
      <PageHeader
        title={t("backups.title")}
        subtitle={t("backups.subtitle")}
        actions={
          <Button variant="primary" onClick={() => void createBackup()} disabled={createBusy}>
            <Plus /> {t("backups.create")}
          </Button>
        }
      />
      {backups.isLoading ? <LoadingBlock /> : null}
      {backups.isError ? <ErrorBox message={normalizeError(backups.error).message} /> : null}
      {backups.data && backups.data.length === 0 ? (
        <EmptyState icon={<Archive />}>{t("backups.empty")}</EmptyState>
      ) : null}
      {backups.data && backups.data.length > 0 ? (
        <div className="table-wrap">
          <table className="data-table">
            <thead>
              <tr>
                <th>{t("backups.createdAt")}</th>
                <th>{t("backups.trigger")}</th>
                <th>{t("backups.files")}</th>
                <th>{t("backups.size")}</th>
                <th>{t("backups.status")}</th>
                <th>{t("backups.actions")}</th>
              </tr>
            </thead>
            <tbody>
              {backups.data.map((backup) => (
                <tr key={backup.id}>
                  <td>
                    <div className="nowrap">{formatDateTime(backup.createdAt)}</div>
                    <div className="mono text-xs muted break">{backup.id}</div>
                  </td>
                  <td>
                    <Badge tone="accent">
                      {t(`backups.triggers.${backup.trigger}`, { defaultValue: backup.trigger })}
                    </Badge>
                    {backup.sourceAgent ? <div className="text-xs muted">{backup.sourceAgent}</div> : null}
                  </td>
                  <td>{backup.fileCount}</td>
                  <td>{formatBytes(backup.totalBytes)}</td>
                  <td>
                    <Badge tone={backup.restoreStatus === "restored" ? "success" : backup.restoreStatus === "rolled_back" ? "warning" : "neutral"}>
                      {backup.restoreStatus === "available"
                        ? t("backups.statusAvailable")
                        : backup.restoreStatus === "restored"
                          ? t("backups.statusRestored")
                          : backup.restoreStatus === "rolled_back"
                            ? t("backups.statusRolledBack")
                            : backup.restoreStatus}
                    </Badge>
                  </td>
                  <td>
                    <div className="row">
                      <Button size="sm" onClick={() => void previewRestore(backup.id)} disabled={busy}>
                        <RotateCcw /> {t("backups.restore")}
                      </Button>
                      <Button size="sm" variant="danger" onClick={() => setDeleteId(backup.id)} disabled={busy}>
                        <Trash2 /> {t("backups.delete")}
                      </Button>
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : null}

      <PlanReviewDialog
        open={plans.length > 0}
        plans={plans}
        busy={busy}
        onCancel={() => void discardPlans()}
        onConfirm={() => void applyRestore()}
      />
      <ConfirmDialog
        open={deleteId !== null}
        title={t("backups.delete")}
        description={t("backups.deleteHint")}
        confirmLabel={t("backups.delete")}
        danger
        busy={busy}
        onConfirm={() => void deleteBackup()}
        onClose={() => setDeleteId(null)}
      />
    </div>
  );
}
