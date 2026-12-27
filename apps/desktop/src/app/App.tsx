import { useEffect } from "react";
import { Navigate, Route, Routes } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { AppShell } from "../components/AppShell";
import { ErrorBox, Button } from "../components/ui";
import { normalizeError } from "../services/ipc";
import { useAppSettings } from "../services/hooks";
import { AboutPage } from "../features/dashboard/AboutPage";
import { AgentsPage } from "../features/agents/AgentsPage";
import { BackupsPage } from "../features/backups/BackupsPage";
import { ConfigurationsPage } from "../features/configuration/ConfigurationsPage";
import { DashboardPage } from "../features/dashboard/DashboardPage";
import { DiagnosticsPage } from "../features/diagnostics/DiagnosticsPage";
import { GitHubDiscoverPage } from "../features/discover/GitHubDiscoverPage";
import { LogsPage } from "../features/logs/LogsPage";
import { McpPage } from "../features/mcp/McpPage";
import { TasksPage } from "../features/tasks/TasksPage";
import { PlannedPage } from "../features/planned/PlannedPage";
import { SecurityPage } from "../features/security/SecurityPage";
import { SettingsPage } from "../features/settings/SettingsPage";
import { SkillsPage } from "../features/skills/SkillsPage";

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
        <Route path="configurations" element={<ConfigurationsPage />} />
        <Route path="discover" element={<GitHubDiscoverPage />} />
        <Route path="updates" element={<PlannedPage kind="updates" />} />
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
