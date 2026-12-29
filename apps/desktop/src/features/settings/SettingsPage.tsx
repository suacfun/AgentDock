import { useEffect } from "react";
import { PathPicker } from "../../components/PathPicker";
import { useForm } from "react-hook-form";
import { useQueryClient } from "@tanstack/react-query";
import { Save } from "lucide-react";
import { useTranslation } from "react-i18next";
import { z } from "zod";
import { api, normalizeError } from "../../services/ipc";
import { queryKeys, useAppSettings, useInvalidateAll } from "../../services/hooks";
import { useUiStore } from "../../stores/ui";
import type { AppSettings } from "../../types/api";
import {
  Button,
  ErrorBox,
  LoadingBlock,
  PageHeader,
  Spinner,
} from "../../components/ui";

interface PathForm {
  configPath: string;
  skillsPath: string;
  cliPath: string;
}

interface FormValues {
  theme: "dark" | "light" | "system";
  language: "zh-CN" | "en";
  workspace: string;
  networkTimeoutSecs: string;
  mcpTestTimeoutSecs: string;
  paths: Record<string, PathForm>;
}

const settingsSchema = z.object({
  theme: z.enum(["dark", "light", "system"]),
  language: z.enum(["zh-CN", "en"]),
  workspace: z.string(),
  networkTimeoutSecs: z.coerce.number().int().min(1).max(600),
  mcpTestTimeoutSecs: z.coerce.number().int().min(1).max(300),
  paths: z.record(
    z.string(),
    z.object({
      configPath: z.string(),
      skillsPath: z.string(),
      cliPath: z.string(),
    }),
  ),
});

const agents = [
  { id: "codex", label: "OpenAI Codex" },
  { id: "claude-code", label: "Claude Code" },
  { id: "cursor", label: "Cursor" },
  { id: "gemini-cli", label: "Gemini CLI" },
  { id: "opencode", label: "OpenCode" },
] as const;

const emptyPath: PathForm = { configPath: "", skillsPath: "", cliPath: "" };

function emptyAgentPaths(): Record<string, PathForm> {
  return Object.fromEntries(agents.map((agent) => [agent.id, { ...emptyPath }]));
}

function toFormValues(settings: AppSettings): FormValues {
  const paths = emptyAgentPaths();
  for (const agent of agents) {
    const custom = settings.customAgentPaths[agent.id];
    if (custom) {
      paths[agent.id] = {
        configPath: custom.configPath ?? "",
        skillsPath: custom.skillsPath ?? "",
        cliPath: custom.cliPath ?? "",
      };
    }
  }
  return {
    theme: settings.theme,
    language: settings.language,
    workspace: settings.workspace ?? "",
    networkTimeoutSecs: String(settings.networkTimeoutSecs),
    mcpTestTimeoutSecs: String(settings.mcpTestTimeoutSecs),
    paths,
  };
}

export function SettingsPage() {
  const { t } = useTranslation();
  const settings = useAppSettings();
  const queryClient = useQueryClient();
  const invalidateAll = useInvalidateAll();
  const pushToast = useUiStore((state) => state.pushToast);
  const setTask = useUiStore((state) => state.setTask);
  const {
    register,
    setValue,
    handleSubmit,
    reset,
    setError,
    formState: { errors, isSubmitting },
  } = useForm<FormValues>({
    defaultValues: {
      theme: "dark",
      language: "zh-CN",
      workspace: "",
      networkTimeoutSecs: "45",
      mcpTestTimeoutSecs: "20",
      paths: emptyAgentPaths(),
    },
  });

  useEffect(() => {
    if (settings.data) {
      reset(toFormValues(settings.data));
    }
  }, [reset, settings.data]);

  const onSubmit = handleSubmit(async (values) => {
    const parsed = settingsSchema.safeParse(values);
    if (!parsed.success) {
      const issue = parsed.error.issues[0];
      setError("root", { message: `${issue.path.join(".")}: ${issue.message}` });
      pushToast({ kind: "error", title: t("errors.actionFailed"), message: `${issue.path.join(".")}: ${issue.message}` });
      return;
    }
    const payload: AppSettings = {
      theme: parsed.data.theme,
      language: parsed.data.language,
      workspace: parsed.data.workspace.trim() ? parsed.data.workspace.trim() : null,
      scanOnStartup: settings.data?.scanOnStartup ?? true,
      confirmBeforeInstall: settings.data?.confirmBeforeInstall ?? true,
      networkTimeoutSecs: parsed.data.networkTimeoutSecs,
      mcpTestTimeoutSecs: parsed.data.mcpTestTimeoutSecs,
      customAgentPaths: Object.fromEntries(
        Object.entries(parsed.data.paths).map(([id, path]) => [
          id,
          {
            configPath: path.configPath.trim() || null,
            skillsPath: path.skillsPath.trim() || null,
            cliPath: path.cliPath.trim() || null,
          },
        ]),
      ),
    };
    setTask(t("settings.saving"));
    try {
      const updated = await api.settings.update(payload);
      queryClient.setQueryData(queryKeys.settings, updated);
      reset(toFormValues(updated));
      await invalidateAll();
      pushToast({ kind: "success", title: t("settings.saved") });
    } catch (error) {
      const message = normalizeError(error).message;
      setError("root", { message });
      pushToast({ kind: "error", title: t("errors.actionFailed"), message });
    } finally {
      setTask(null);
    }
  });

  if (settings.isLoading) {
    return (
      <div className="page">
        <PageHeader title={t("settings.title")} subtitle={t("settings.subtitle")} />
        <LoadingBlock />
      </div>
    );
  }
  if (settings.isError) {
    return (
      <div className="page">
        <PageHeader title={t("settings.title")} subtitle={t("settings.subtitle")} />
        <ErrorBox message={normalizeError(settings.error).message} />
      </div>
    );
  }

  return (
    <div className="page">
      <PageHeader title={t("settings.title")} subtitle={t("settings.subtitle")} />
      <form onSubmit={(event) => void onSubmit(event)}>
        <section className="panel settings-section">
          <div className="panel-header"><span className="panel-title">{t("settings.appearance")} · {t("settings.language")}</span></div>
          <div className="panel-body">
            <div className="settings-grid">
              <div className="field" style={{ marginBottom: 0 }}>
                <label className="label" htmlFor="settings-theme">{t("settings.theme")}</label>
                <select id="settings-theme" className="select" {...register("theme")}>
                  <option value="dark">{t("settings.themeDark")}</option>
                  <option value="light">{t("settings.themeLight")}</option>
                  <option value="system">{t("settings.themeSystem")}</option>
                </select>
              </div>
              <div className="field" style={{ marginBottom: 0 }}>
                <label className="label" htmlFor="settings-language">{t("settings.languageLabel")}</label>
                <select id="settings-language" className="select" {...register("language")}>
                  <option value="zh-CN">{t("settings.languageZh")}</option>
                  <option value="en">{t("settings.languageEn")}</option>
                </select>
              </div>
            </div>
          </div>
        </section>

        <section className="panel settings-section">
          <div className="panel-header"><span className="panel-title">{t("settings.general")}</span></div>
          <div className="panel-body">
            <div className="field">
              <label className="label" htmlFor="settings-workspace">{t("settings.workspace")}</label>
              <div className="path-field">
                <input id="settings-workspace" className="input mono" placeholder={t("settings.workspacePlaceholder")} {...register("workspace")} />
                <PathPicker kind="folder" label={t("settings.workspace")} disabled={isSubmitting}
                  onPick={(path) => setValue("workspace", path, { shouldDirty: true })} />
              </div>
              <div className="field-hint">{t("settings.workspaceHint")}</div>
            </div>
          </div>
        </section>

        <section className="panel settings-section">
          <div className="panel-header"><span className="panel-title">{t("settings.network")}</span></div>
          <div className="panel-body">
            <div className="settings-grid">
              <div className="field" style={{ marginBottom: 0 }}>
                <label className="label" htmlFor="settings-network-timeout">{t("settings.networkTimeout")}</label>
                <input id="settings-network-timeout" className="input" type="number" min={1} max={600} {...register("networkTimeoutSecs", { valueAsNumber: false })} />
                <div className="field-hint">{t("settings.networkTimeoutHint")}</div>
              </div>
              <div className="field" style={{ marginBottom: 0 }}>
                <label className="label" htmlFor="settings-mcp-timeout">{t("settings.mcpTimeout")}</label>
                <input id="settings-mcp-timeout" className="input" type="number" min={1} max={300} {...register("mcpTestTimeoutSecs", { valueAsNumber: false })} />
                <div className="field-hint">{t("settings.mcpTimeoutHint")}</div>
              </div>
            </div>
          </div>
        </section>

        <section className="panel settings-section">
          <div className="panel-header"><span className="panel-title">{t("settings.agentPaths")}</span></div>
          <div className="panel-body">
            <div className="field-hint" style={{ marginTop: 0, marginBottom: 10 }}>{t("settings.customPathsHint")}</div>
            {agents.map((agent) => (
              <div className="agent-path-block" key={agent.id}>
                <div className="agent-path-block-title">
                  {agent.label}
                  <span className="inline-code">{agent.id}</span>
                </div>
                <div className="field-row-3">
                  <div className="field" style={{ marginBottom: 0 }}>
                    <label className="label" htmlFor={`paths.${agent.id}.configPath`}>{t("settings.configPath")}</label>
                    <div className="path-field">
                      <input id={`paths.${agent.id}.configPath`} className="input mono" {...register(`paths.${agent.id}.configPath`)} placeholder={t("settings.absoluteHint")} />
                      <PathPicker kind="folder" label={agent.label + " · " + t("settings.configPath")} disabled={isSubmitting}
                        onPick={(path) => setValue(`paths.${agent.id}.configPath`, path, { shouldDirty: true })} />
                    </div>
                  </div>
                  <div className="field" style={{ marginBottom: 0 }}>
                    <label className="label" htmlFor={`paths.${agent.id}.skillsPath`}>{t("settings.skillsPath")}</label>
                    <div className="path-field">
                      <input id={`paths.${agent.id}.skillsPath`} className="input mono" {...register(`paths.${agent.id}.skillsPath`)} placeholder={t("settings.absoluteHint")} />
                      <PathPicker kind="folder" label={agent.label + " · " + t("settings.skillsPath")} disabled={isSubmitting}
                        onPick={(path) => setValue(`paths.${agent.id}.skillsPath`, path, { shouldDirty: true })} />
                    </div>
                  </div>
                  <div className="field" style={{ marginBottom: 0 }}>
                    <label className="label" htmlFor={`paths.${agent.id}.cliPath`}>{t("settings.cliPath")}</label>
                    <div className="path-field">
                      <input id={`paths.${agent.id}.cliPath`} className="input mono" {...register(`paths.${agent.id}.cliPath`)} placeholder={t("settings.absoluteHint")} />
                      <PathPicker kind="file" label={agent.label + " · " + t("settings.cliPath")} disabled={isSubmitting}
                        onPick={(path) => setValue(`paths.${agent.id}.cliPath`, path, { shouldDirty: true })} />
                    </div>
                  </div>
                </div>
              </div>
            ))}
          </div>
        </section>

        {errors.root?.message ? <div style={{ marginBottom: 10 }}><ErrorBox message={errors.root.message} /></div> : null}
        <div className="row" style={{ alignItems: "center" }}>
          <Button type="submit" variant="primary" disabled={isSubmitting}>
            {isSubmitting ? <Spinner /> : <Save />}
            {isSubmitting ? t("settings.saving") : t("settings.save")}
          </Button>
          <span className="text-xs muted">{t("settings.nativeNote")}</span>
        </div>
      </form>
    </div>
  );
}
