import { Suspense, useEffect } from "react";
import { Outlet, NavLink } from "react-router-dom";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Archive,
  Bot,
  Compass,
  Crown,
  FolderOpen,
  Info,
  LayoutDashboard,
  RefreshCw,
  ScrollText,
  Search,
  Server,
  Settings as SettingsIcon,
  Settings2,
  ShieldCheck,
  Sparkles,
  Stethoscope,
  Workflow,
  Wrench,
} from "lucide-react";
import { useTranslation } from "react-i18next";
import { api } from "../services/ipc";
import { queryKeys, useAppSettings, useCurrentWorkspace, useTaskRuns } from "../services/hooks";
import { useUiStore } from "../stores/ui";
import { CommandPalette, TaskBanner, Toasts } from "./Overlays";
import { Badge, IconButton, LoadingBlock } from "./ui";

const workspaceNav = [
  ["/", "nav.overview", LayoutDashboard, true],
  ["/agents", "nav.agents", Bot, false],
  ["/skills", "nav.skills", Sparkles, false],
  ["/mcp", "nav.mcp", Server, false],
  ["/tasks", "nav.tasks", Workflow, false],
  ["/manager", "nav.manager", Crown, false],
  ["/configurations", "nav.configurations", Settings2, false],
] as const;

const discoverNav = [
  ["/discover", "nav.discoverPage", Compass, false],
  ["/updates", "nav.updates", RefreshCw, false],
] as const;

const toolsNav = [
  ["/security", "nav.security", ShieldCheck, false],
  ["/diagnostics", "nav.diagnostics", Stethoscope, false],
  ["/backups", "nav.backups", Archive, false],
  ["/logs", "nav.logs", ScrollText, false],
] as const;

export function AppShell() {
  const { t } = useTranslation();
  const settings = useAppSettings();
  const workspace = useCurrentWorkspace();
  const runs = useTaskRuns(true);
  const activeCount = (runs.data ?? []).reduce((sum, run) => sum + run.taskCount - run.finishedCount, 0);
  const setCommandOpen = useUiStore((state) => state.setCommandOpen);
  const task = useUiStore((state) => state.task);
  const pushToast = useUiStore((state) => state.pushToast);
  const appInfo = useQuery({ queryKey: queryKeys.appInfo, queryFn: api.appInfo, staleTime: 60_000 });
  const queryClient = useQueryClient();

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const modifier = event.ctrlKey || event.metaKey;
      if (modifier && event.key.toLowerCase() === "k") {
        event.preventDefault();
        setCommandOpen(!useUiStore.getState().commandOpen);
        return;
      }
      if (modifier && event.key.toLowerCase() === "f") {
        const target = document.querySelector<HTMLInputElement>("[data-page-search]");
        if (target) {
          event.preventDefault();
          target.focus();
          target.select();
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [setCommandOpen]);

  const refreshAll = () => {
    void queryClient.invalidateQueries();
    pushToast({ kind: "info", title: t("commands.refreshAll") });
  };

  return (
    <div className="app-shell">
      <header className="topbar">
        <div className="topbar-left">
          <div className="brand">
            <span className="brand-mark" aria-hidden>
              <Wrench size={14} />
            </span>
            <span>AgentDock</span>
          </div>
          <div className="workspace-chip" title={workspace ?? t("top.noWorkspace")}>
            <FolderOpen size={13} />
            <span>{workspace ?? t("top.noWorkspace")}</span>
          </div>
        </div>
        <div className="topbar-right">
          <button type="button" className="workspace-chip" onClick={() => setCommandOpen(true)} title={t("top.command")}>
            <Search size={13} />
            <span>{t("top.command")}</span>
            <kbd className="kbd">Ctrl K</kbd>
          </button>
          <IconButton label={t("common.refreshData")} onClick={refreshAll}>
            <RefreshCw />
          </IconButton>
        </div>
      </header>

      <div className="app-body">
        <aside className="sidebar">
          <div className="nav-section-label">{t("nav.workspace")}</div>
          {workspaceNav.map(([to, label, Icon, end]) => (
            <NavLink key={to} to={to} end={end} className={({ isActive }) => `nav-item${isActive ? " active" : ""}`}>
              <Icon />
              <span>{t(label)}</span>
              {(to === "/tasks" || to === "/manager") && activeCount > 0 ? (
                <Badge tone="accent" title={t("tasks.active", { count: activeCount })}>{activeCount}</Badge>
              ) : null}
            </NavLink>
          ))}
          <div className="nav-section-label">{t("nav.discover")}</div>
          {discoverNav.map(([to, label, Icon, end]) => (
            <NavLink key={to} to={to} end={end} className={({ isActive }) => `nav-item${isActive ? " active" : ""}`}>
              <Icon />
              <span>{t(label)}</span>
            </NavLink>
          ))}
          <div className="nav-section-label">{t("nav.tools")}</div>
          {toolsNav.map(([to, label, Icon, end]) => (
            <NavLink key={to} to={to} end={end} className={({ isActive }) => `nav-item${isActive ? " active" : ""}`}>
              <Icon />
              <span>{t(label)}</span>
            </NavLink>
          ))}
          <div className="nav-spacer" />
          <div className="nav-footer">
            <NavLink to="/settings" className={({ isActive }) => `nav-item${isActive ? " active" : ""}`}>
              <SettingsIcon />
              <span>{t("nav.settings")}</span>
            </NavLink>
            <NavLink to="/about" className={({ isActive }) => `nav-item${isActive ? " active" : ""}`}>
              <Info />
              <span>{t("nav.about")}</span>
            </NavLink>
          </div>
        </aside>

        <div className="main-column">
          <TaskBanner />
          <main className="content-scroll">
            <Suspense fallback={<LoadingBlock />}>
              <Outlet />
            </Suspense>
          </main>
        </div>
      </div>

      <footer className="statusbar">
        <div className="statusbar-group">
          <span className="row" style={{ gap: 5 }}>
            <span
              aria-hidden
              style={{
                width: 6,
                height: 6,
                borderRadius: 99,
                background: "var(--success)",
                display: "inline-block",
              }}
            />
            {t("status.local")} · {t("status.noTelemetry")}
          </span>
          {settings.data?.workspace ? (
            <span className="nowrap" style={{ maxWidth: 360, overflow: "hidden", textOverflow: "ellipsis" }}>
              {settings.data.workspace}
            </span>
          ) : null}
        </div>
        <div className="statusbar-group">
          <span>{activeCount > 0 ? t("tasks.active", { count: activeCount }) : t(task ? "status.taskRunning" : "status.ready")}</span>
          <span>{t("status.version", { version: appInfo.data?.version ?? "0.1.0" })}</span>
        </div>
      </footer>

      <CommandPalette />
      <Toasts />
    </div>
  );
}
