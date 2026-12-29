import { useEffect, useMemo, useRef, useState } from "react";
import * as Dialog from "@radix-ui/react-dialog";
import { useNavigate } from "react-router-dom";
import { useQueryClient } from "@tanstack/react-query";
import { CheckCircle2, Info, Search, X, XCircle } from "lucide-react";
import { useTranslation } from "react-i18next";
import { api, normalizeError } from "../services/ipc";
import { useCurrentWorkspace, useInvalidateAll } from "../services/hooks";
import { useUiStore } from "../stores/ui";
import { Spinner } from "./ui";

export function TaskBanner() {
  const task = useUiStore((state) => state.task);
  if (!task) return null;
  return (
    <div className="task-banner" role="status" aria-live="polite">
      <Spinner />
      <span>{task}</span>
    </div>
  );
}

export function Toasts() {
  const toasts = useUiStore((state) => state.toasts);
  const dismiss = useUiStore((state) => state.dismissToast);
  const { t } = useTranslation();
  return (
    <div className="toasts" aria-live="polite">
      {toasts.map((toast) => {
        const Icon = toast.kind === "success" ? CheckCircle2 : toast.kind === "error" ? XCircle : Info;
        return (
          <div key={toast.id} className={`toast ${toast.kind}`} role={toast.kind === "error" ? "alert" : "status"}>
            <Icon size={16} style={{ marginTop: 1, flex: "0 0 auto" }} />
            <div className="toast-content">
              <div className="toast-title">{toast.title}</div>
              {toast.message ? <div className="toast-message">{toast.message}</div> : null}
            </div>
            <button type="button" className="icon-button" aria-label={t("common.dismiss")} onClick={() => dismiss(toast.id)}>
              <X />
            </button>
          </div>
        );
      })}
    </div>
  );
}

interface CommandItem {
  id: string;
  group: "navigation" | "actions";
  label: string;
  hint?: string;
  run: () => void | Promise<void>;
}

export function CommandPalette() {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const workspace = useCurrentWorkspace();
  const invalidateAll = useInvalidateAll();
  const open = useUiStore((state) => state.commandOpen);
  const setOpen = useUiStore((state) => state.setCommandOpen);
  const setTask = useUiStore((state) => state.setTask);
  const pushToast = useUiStore((state) => state.pushToast);
  const [query, setQuery] = useState("");
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (open) {
      window.setTimeout(() => inputRef.current?.focus(), 0);
    }
  }, [open]);

  const commands = useMemo<CommandItem[]>(() => {
    const navItems: Array<[string, string]> = [
      ["/", t("nav.overview")],
      ["/agents", t("nav.agents")],
      ["/skills", t("nav.skills")],
      ["/mcp", t("nav.mcp")],
      ["/tasks", t("nav.tasks")],
      ["/manager", t("nav.manager")],
      ["/configurations", t("nav.configurations")],
      ["/discover", t("nav.discoverPage")],
      ["/updates", t("nav.updates")],
      ["/security", t("nav.security")],
      ["/diagnostics", t("nav.diagnostics")],
      ["/backups", t("nav.backups")],
      ["/logs", t("nav.logs")],
      ["/settings", t("nav.settings")],
      ["/about", t("nav.about")],
    ];
    const items: CommandItem[] = navItems.map(([path, label]) => ({
      id: `nav:${path}`,
      group: "navigation",
      label,
      hint: path,
      run: () => {
        navigate(path);
        setOpen(false);
      },
    }));

    const runAction = async (task: string, action: () => Promise<void>, successTitle: string) => {
      setOpen(false);
      setTask(task);
      try {
        await action();
        invalidateAll();
        pushToast({ kind: "success", title: successTitle });
      } catch (error) {
        pushToast({ kind: "error", title: t("errors.actionFailed"), message: normalizeError(error).message });
      } finally {
        setTask(null);
      }
    };

    items.push(
      {
        id: "action:refresh",
        group: "actions",
        label: t("commands.refreshAll"),
        run: () => {
          void queryClient.invalidateQueries();
          setOpen(false);
        },
      },
      {
        id: "action:agents",
        group: "actions",
        label: t("commands.rescanAgents"),
        run: () =>
          runAction(
            t("agents.rescanning"),
            async () => {
              await api.agents.detect(workspace);
            },
            t("commands.rescanAgents"),
          ),
      },
      {
        id: "action:scan",
        group: "actions",
        label: t("commands.scanAllSkills"),
        run: () =>
          runAction(
            t("skills.scanning"),
            async () => {
              const reports = await api.skills.scanAll(workspace);
              const findings = reports.reduce((total, report) => total + report.findings.length, 0);
              pushToast({
                kind: "info",
                title: t("skills.scanDone", { count: reports.length }),
                message: t("security.scanDone", { reports: reports.length, findings }),
              });
            },
            t("commands.scanAllSkills"),
          ),
      },
      {
        id: "action:backup",
        group: "actions",
        label: t("commands.createBackup"),
        run: () =>
          runAction(
            t("dashboard.backupRunning"),
            async () => {
              await api.backups.create(workspace);
            },
            t("dashboard.backupCreated"),
          ),
      },
    );
    return items;
  }, [invalidateAll, navigate, pushToast, queryClient, setOpen, setTask, t, workspace]);

  const normalized = query.trim().toLowerCase();
  const filtered = commands.filter((command) => command.label.toLowerCase().includes(normalized));
  const navFiltered = filtered.filter((command) => command.group === "navigation");
  const actionFiltered = filtered.filter((command) => command.group === "actions");
  const first = [...actionFiltered, ...navFiltered][0];

  return (
    <Dialog.Root
      open={open}
      onOpenChange={(next) => {
        if (!next) {
          setQuery("");
        }
        setOpen(next);
      }}
    >
      <Dialog.Portal>
        <Dialog.Overlay className="modal-overlay" />
        <Dialog.Content
          className="modal-content"
          style={{ top: "18%", transform: "translate(-50%, 0)", width: "min(620px, calc(100vw - 44px))" }}
          aria-describedby={undefined}
        >
          <Dialog.Title className="sr-only">{t("commands.title")}</Dialog.Title>
          <div className="row" style={{ padding: "0 12px 0 4px", borderBottom: "1px solid var(--border)" }}>
            <Search size={16} style={{ color: "var(--muted-2)", marginLeft: 8 }} />
            <input
              ref={inputRef}
              className="command-input"
              style={{ borderBottom: 0 }}
              placeholder={t("commands.placeholder")}
              value={query}
              onChange={(event) => setQuery(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter" && first) {
                  event.preventDefault();
                  void first.run();
                }
              }}
            />
            <kbd className="kbd">Esc</kbd>
          </div>
          <div className="command-list">
            {filtered.length === 0 ? <div className="loading-block">{t("commands.noResults")}</div> : null}
            {actionFiltered.length > 0 ? (
              <>
                <div className="command-group-label">{t("commands.actions")}</div>
                {actionFiltered.map((command) => (
                  <button type="button" className="command-item" key={command.id} onClick={() => void command.run()}>
                    <span>{command.label}</span>
                  </button>
                ))}
              </>
            ) : null}
            {navFiltered.length > 0 ? (
              <>
                <div className="command-group-label">{t("commands.navigation")}</div>
                {navFiltered.map((command) => (
                  <button type="button" className="command-item" key={command.id} onClick={() => void command.run()}>
                    <span>{command.label}</span>
                    <span className="kbd">{command.hint}</span>
                  </button>
                ))}
              </>
            ) : null}
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  );
}
