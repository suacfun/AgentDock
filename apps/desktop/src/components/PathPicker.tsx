import { useState } from "react";
import { FolderOpen } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { PickKind } from "../types/api";
import { api, normalizeError } from "../services/ipc";
import { useUiStore } from "../stores/ui";
import { Button, Spinner } from "./ui";

interface Props {
  kind: PickKind;
  label: string;
  disabled?: boolean;
  onPick: (path: string) => void;
}

export function PathPicker({ kind, label, disabled, onPick }: Props) {
  const { t } = useTranslation();
  const toast = useUiStore((state) => state.pushToast);
  const [busy, setBusy] = useState(false);
  const pick = async () => {
    setBusy(true);
    try {
      const path = await api.pickPath(kind);
      if (path) onPick(path);
    } catch (error) {
      toast({ kind: "error", title: t("errors.actionFailed"), message: normalizeError(error).message });
    } finally {
      setBusy(false);
    }
  };
  const name = t("common.browseFor", { label });
  return (
    <Button disabled={disabled || busy} onClick={() => void pick()} aria-label={name} title={name}>
      {busy ? <Spinner /> : <FolderOpen />} {t("common.browse")}
    </Button>
  );
}
