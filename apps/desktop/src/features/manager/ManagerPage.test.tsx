import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { api } from "../../services/ipc";
import type { ManagerPlan, TaskAgentInfo, TaskRunState } from "../../types/api";
import { ManagerPage } from "./ManagerPage";

const workspace = "D:\\test workspace";
const now = "2026-12-29T10:00:00Z";

const agents: TaskAgentInfo[] = [
  { agentId: "claude-code", displayName: "Claude Code", available: true },
  { agentId: "gemini-cli", displayName: "Gemini CLI", available: true },
  { agentId: "opencode", displayName: "OpenCode", available: true },
  { agentId: "codex", displayName: "OpenAI Codex", available: false },
];

const plan: ManagerPlan = {
  summary: "Plan the login implementation",
  provider: "openai",
  model: "test-model",
  tasks: [
    {
      title: "审查登录",
      domain: "review",
      agentId: "claude-code",
      prompt: "检查登录实现",
    },
  ],
};

const run: TaskRunState = {
  id: "run-manager",
  revision: 1,
  timeoutSecs: null,
  goal: "实现登录",
  workspace,
  permissionMode: "readOnly",
  status: "running",
  createdAt: now,
  tasks: [
    {
      id: "t1",
      title: "审查登录",
      domain: "review",
      agentId: "claude-code",
      agentName: "Claude Code",
      status: "running",
      output: "",
      outputTruncated: false,
    },
  ],
};

function setup() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  vi.spyOn(api.settings, "get").mockResolvedValue({
    theme: "dark",
    language: "zh-CN",
    workspace,
    customAgentPaths: {},
    scanOnStartup: true,
    networkTimeoutSecs: 45,
    mcpTestTimeoutSecs: 20,
    confirmBeforeInstall: true,
  });
  vi.spyOn(api.tasks, "agents").mockResolvedValue(agents);
  vi.spyOn(api.manager, "providers").mockResolvedValue([
    {
      id: "openai",
      label: "OpenAI-compatible",
      envKeys: ["OPENAI_API_KEY"],
      defaultBaseUrl: "https://api.openai.com/v1",
      available: true,
    },
  ]);
  const planSpy = vi.spyOn(api.manager, "plan").mockResolvedValue(plan);
  const start = vi.spyOn(api.tasks, "start").mockResolvedValue(run);
  vi.spyOn(api.tasks, "runs").mockResolvedValue([]);
  vi.spyOn(api.tasks, "run").mockResolvedValue(run);
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <ManagerPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return { user: userEvent.setup(), planSpy, start };
}

async function fillGoal(user: ReturnType<typeof userEvent.setup>) {
  await waitFor(() => expect(screen.getByRole("button", { name: "分析并生成计划" })).toBeEnabled(), {
    timeout: 5000,
  });
  await user.type(screen.getByLabelText("用户目标"), "实现登录");
  await user.type(screen.getByLabelText("模型"), "test-model");
}

afterEach(() => {
  vi.restoreAllMocks();
});

describe("AI manager", () => {
  it("generates an editable plan from the selected API provider", async () => {
    const { user, planSpy } = setup();
    await fillGoal(user);
    await user.click(screen.getByRole("button", { name: "分析并生成计划" }));
    await waitFor(() => expect(planSpy).toHaveBeenCalledOnce());
    expect(planSpy).toHaveBeenCalledWith(expect.objectContaining({
      provider: "openai",
      model: "test-model",
      goal: "实现登录",
      workspace,
      permissionMode: "readOnly",
    }));
    expect(await screen.findByText("Plan the login implementation")).toBeVisible();
    expect(screen.getByDisplayValue("审查登录")).toBeVisible();
    expect(screen.getByDisplayValue("检查登录实现")).toBeVisible();
  }, 15_000);

  it("dispatches the reviewed plan through the task runner", async () => {
    const { user, start } = setup();
    await fillGoal(user);
    await user.click(screen.getByRole("button", { name: "分析并生成计划" }));
    await screen.findByDisplayValue("审查登录");
    await user.click(screen.getByRole("button", { name: "分派并开始执行" }));
    await waitFor(() => expect(start).toHaveBeenCalledOnce());
    expect(start).toHaveBeenCalledWith(
      {
        goal: "实现登录",
        workspace,
        permissionMode: "readOnly",
        tasks: [{ title: "审查登录", domain: "review", agentId: "claude-code", prompt: "检查登录实现" }],
      },
      null,
      false,
    );
  }, 15_000);

  it("requires regenerating after the goal changes", async () => {
    const { user, start } = setup();
    await fillGoal(user);
    await user.click(screen.getByRole("button", { name: "分析并生成计划" }));
    await screen.findByDisplayValue("审查登录");
    await user.type(screen.getByLabelText("用户目标"), "（已修改）");
    expect(await screen.findByText("用户目标、工作区或执行权限已改变，请重新生成计划后再分派。")).toBeVisible();
    expect(screen.getByRole("button", { name: "分派并开始执行" })).toBeDisabled();
    expect(start).not.toHaveBeenCalled();
  }, 15_000);
});
