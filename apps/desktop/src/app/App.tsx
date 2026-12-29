import { lazy, useEffect } from "react";
import { Navigate, Route, Routes } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { AppShell } from "../components/AppShell";
import { ErrorBox, Button } from "../components/ui";
import { normalizeError } from "../services/ipc";
import { useAppSettings } from "../services/hooks";
import { DashboardPage } from "../features/dashboard/DashboardPage";

const AboutPage = lazy(() => import("../features/dashboard/AboutPage").then((page) => ({ default: page.AboutPage })));
const AgentsPage = lazy(() => import("../features/agents/AgentsPage").then((page) => ({ default: page.AgentsPage })));
const BackupsPage = lazy(() => import("../features/backups/BackupsPage").then((page) => ({ default: page.BackupsPage })));
const ConfigurationsPage = lazy(() => import("../features/configuration/ConfigurationsPage").then((page) => ({ default: page.ConfigurationsPage })));
const DiagnosticsPage = lazy(() => import("../features/diagnostics/DiagnosticsPage").then((page) => ({ default: page.DiagnosticsPage })));
const GitHubDiscoverPage = lazy(() => import("../features/discover/GitHubDiscoverPage").then((page) => ({ default: page.GitHubDiscoverPage })));
const LogsPage = lazy(() => import("../features/logs/LogsPage").then((page) => ({ default: page.LogsPage })));
const ManagerPage = lazy(() => import("../features/manager/ManagerPage").then((page) => ({ default: page.ManagerPage })));
const McpPage = lazy(() => import("../features/mcp/McpPage").then((page) => ({ default: page.McpPage })));
const TasksPage = lazy(() => import("../features/tasks/TasksPage").then((page) => ({ default: page.TasksPage })));
const UpdatesPage = lazy(() => import("../features/updates/UpdatesPage").then((page) => ({ default: page.UpdatesPage })));
const SecurityPage = lazy(() => import("../features/security/SecurityPage").then((page) => ({ default: page.SecurityPage })));
const SettingsPage = lazy(() => import("../features/settings/SettingsPage").then((page) => ({ default: page.SettingsPage })));
const SkillsPage = lazy(() => import("../features/skills/SkillsPage").then((page) => ({ default: page.SkillsPage })));

export default function App() {
  const { t, i18n } = useTranslation();
  const settings = useAppSettings();

  useEffect(() => {
    const theme = settings.data?.theme ?? "dark";
    const media = window.matchMedia("(prefers-color-scheme: dark)");
    const applyTheme = () => {
      const resolved = theme === "system" ? (media.matches ? "dark" : "light") : theme;
      document.documentElement.dataset.theme = resolved;
    };
    applyTheme();
    if (theme === "system") {
      media.addEventListener("change", applyTheme);
      return () => media.removeEventListener("change", applyTheme);
    }
    return undefined;
  }, [settings.data?.theme]);

  useEffect(() => {
    const language = settings.data?.language ?? "zh-CN";
    document.documentElement.lang = language;
    if (i18n.language !== language) {
      void i18n.changeLanguage(language);
    }
  }, [i18n, settings.data?.language]);

  if (settings.isError) {
    return (
      <div className="app-shell">
        <div className="content-scroll">
          <div className="page" style={{ maxWidth: 720, paddingTop: 40 }}>
            <h1 className="page-title">{t("app.loadError")}</h1>
            <p className="page-subtitle">{normalizeError(settings.error).message}</p>
            <div style={{ marginTop: 14 }}>
              <ErrorBox message={normalizeError(settings.error).message} />
            </div>
            <div style={{ marginTop: 14 }}>
              <Button variant="primary" onClick={() => void settings.refetch()}>
                {t("common.retry")}
              </Button>
            </div>
          </div>
        </div>
      </div>
    );
  }

  return (
    <Routes>
      <Route element={<AppShell />}>
        <Route index element={<DashboardPage />} />
        <Route path="agents" element={<AgentsPage />} />
        <Route path="skills" element={<SkillsPage />} />
        <Route path="mcp" element={<McpPage />} />
        <Route path="tasks" element={<TasksPage />} />
        <Route path="manager" element={<ManagerPage />} />
        <Route path="configurations" element={<ConfigurationsPage />} />
        <Route path="discover" element={<GitHubDiscoverPage />} />
        <Route path="updates" element={<UpdatesPage />} />
        <Route path="security" element={<SecurityPage />} />
        <Route path="diagnostics" element={<DiagnosticsPage />} />
        <Route path="backups" element={<BackupsPage />} />
        <Route path="logs" element={<LogsPage />} />
        <Route path="settings" element={<SettingsPage />} />
        <Route path="about" element={<AboutPage />} />
        <Route path="*" element={<Navigate to="/" replace />} />
      </Route>
    </Routes>
  );
}
