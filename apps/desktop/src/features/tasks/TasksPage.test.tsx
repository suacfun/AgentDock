import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { api } from "../../services/ipc";
import { queryKeys } from "../../services/hooks";
import type { TaskRunState, TaskRunSummary } from "../../types/api";
import { TasksPage } from "./TasksPage";

const workspace = "D:\\test workspace";
const now = "2026-12-01T10:00:00Z";
const run: TaskRunState = {
  id: "run1", goal: "检查目录", permissionMode: "readOnly", revision: 1, timeoutSecs: null,
  status: "running", createdAt: now, workspace,
  tasks: [{
    id: "t1", title: "分析", domain: "review", status: "running", agentId: "claude-code",
    agentName: "Claude Code", output: "first result", outputTruncated: false,
  }],
};
const active: TaskRunSummary = {
  id: run.id, goal: run.goal, status: "running", revision: 1, taskCount: 1, finishedCount: 0, createdAt: now,
};
const old: TaskRunSummary = { ...active, id: "old", goal: "已归档", status: "completed", finishedCount: 1 };

function setup(summaries: TaskRunSummary[] = []) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  vi.spyOn(api.settings, "get").mockResolvedValue({
    theme: "dark", language: "zh-CN", workspace, customAgentPaths: {},
    scanOnStartup: true, networkTimeoutSecs: 45, mcpTestTimeoutSecs: 20, confirmBeforeInstall: true,
  });
  vi.spyOn(api.tasks, "agents").mockResolvedValue([
    { agentId: "claude-code", displayName: "Claude Code", available: true },
  ]);
  const start = vi.spyOn(api.tasks, "start").mockResolvedValue(run);
  const runs = vi.spyOn(api.tasks, "runs").mockResolvedValue(summaries);
  const details = vi.spyOn(api.tasks, "run").mockResolvedValue(run);
  const cancel = vi.spyOn(api.tasks, "cancel").mockResolvedValue();
  const clear = vi.spyOn(api.tasks, "clearFinished").mockResolvedValue(1);
  render(<QueryClientProvider client={client}><MemoryRouter><TasksPage /></MemoryRouter></QueryClientProvider>);
  return { client, start, runs, details, cancel, clear, user: userEvent.setup() };
}

async function populate(user: ReturnType<typeof userEvent.setup>) {
  await screen.findByText("Claude Code");
  await user.type(screen.getByLabelText("总目标"), "检查目录");
  await user.click(screen.getByRole("button", { name: "添加任务" }));
  await user.type(screen.getByLabelText("任务标题"), "分析");
  await user.type(screen.getByLabelText("任务提示词"), "查找引用");
}

afterEach(() => { vi.restoreAllMocks(); });

describe("multi-agent task controls", () => {
  it("previews and copies the selected run report as Markdown", async () => {
    const { user } = setup([active]);
    await screen.findByText("first result");
    await user.click(screen.getByText("AgentDock 任务报告"));
    const report = screen.getByLabelText("AgentDock 任务报告") as HTMLTextAreaElement;
    expect(report.value).toContain("检查目录");
    expect(report.value).toContain("## 分析");
    const writeText = vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue(undefined);
    await user.click(screen.getByRole("button", { name: "复制 Markdown" }));
    expect(writeText).toHaveBeenCalledWith(expect.stringContaining("# AgentDock 任务报告"));
    expect(writeText).toHaveBeenCalledWith(expect.stringContaining("检查目录"));
  });

  it("adds preset review and test tasks with one template selection", async () => {
    const { user } = setup();
    await screen.findByText("Claude Code");
    await user.selectOptions(screen.getByLabelText("快速模板"), "reviewTests");
    const titles = screen.getAllByLabelText("任务标题");
    expect(titles).toHaveLength(2);
    expect(titles[0]).toHaveValue("审查当前改动");
    expect(titles[1]).toHaveValue("测试当前改动");
    expect(screen.getAllByLabelText("执行 AI").every((select) => (select as HTMLSelectElement).value === "claude-code")).toBe(true);
  });

  it("defaults to read-only and converts the selected deadline into seconds", async () => {
    const { user, start } = setup();
    await populate(user);
    expect(screen.getByLabelText("执行权限")).toHaveValue("readOnly");
    await user.selectOptions(screen.getByLabelText("单任务时限"), "300");
    await user.click(screen.getByRole("button", { name: "并发执行" }));
    expect(start).toHaveBeenCalledWith(expect.objectContaining({ permissionMode: "readOnly", workspace }), 300, false);
  });

  it("requires explicit workspace write confirmation, including on a second attempt", async () => {
    const { user, start } = setup();
    await populate(user);
    await user.selectOptions(screen.getByLabelText("执行权限"), "workspaceWrite");
    await user.click(screen.getByRole("button", { name: "并发执行" }));
    expect(screen.getByRole("dialog")).toHaveTextContent(workspace);
    await user.keyboard("{Escape}");
    expect(start).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "并发执行" }));
    await user.click(within(screen.getByRole("dialog")).getByRole("button", { name: "允许修改工作区" }));
    expect(start).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({ permissionMode: "workspaceWrite" }), null, true);
  });

  it("fetches changed details only, targets the selected task, and confirms run cancellation", async () => {
    const { user, client, details, cancel, runs } = setup([active]);
    expect(await screen.findByText("first result")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "停止「分析」" }));
    expect(cancel).toHaveBeenCalledWith("run1", "t1");
    expect(details).toHaveBeenCalledTimes(1);
    await user.click(screen.getByRole("button", { name: "停止整组" }));
    const dialog = screen.getByRole("dialog");
    expect(cancel).toHaveBeenCalledTimes(1);
    await user.click(within(dialog).getByRole("button", { name: "停止整组" }));
    expect(cancel).toHaveBeenLastCalledWith("run1", null);
    details.mockResolvedValue({
      ...run, revision: 2, status: "cancelled", tasks: [{ ...run.tasks[0], status: "cancelled", output: "last result" }],
    });
    runs.mockResolvedValue([{ ...active, revision: 2, status: "cancelled", finishedCount: 1 }]);
    await client.invalidateQueries({ queryKey: queryKeys.taskRuns });
    expect(await screen.findByText("last result")).toBeVisible();
    expect(screen.queryByRole("button", { name: "停止整组" })).toBeNull();
    expect(details).toHaveBeenCalledTimes(2);
  });

  it("searches summaries and clears only terminal history after confirmation", async () => {
    const { user, runs, clear } = setup([active, old]);
    await user.type(await screen.findByLabelText("搜索任务目标"), "归档");
    expect(screen.getByText("已归档")).toBeVisible();
    expect(screen.queryByRole("button", { name: /查看「检查目录」/ })).toBeNull();
    await user.selectOptions(screen.getByLabelText("按运行状态筛选"), "running");
    expect(screen.getByText("没有符合条件的记录。")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "清除已结束记录" }));
    expect(clear).not.toHaveBeenCalled();
    runs.mockResolvedValue([active]);
    await user.click(within(screen.getByRole("dialog")).getByRole("button", { name: "清除已结束记录" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "清除已结束记录" })).toBeDisabled());
    expect(clear).toHaveBeenCalledOnce();
    expect(screen.getByText("first result")).toBeVisible();
  });

  it("keeps a rejected stop visible as an error without claiming the CLI stopped", async () => {
    const { user, cancel } = setup([active]);
    cancel.mockRejectedValueOnce(new Error("test stop failure"));
    await user.click(await screen.findByRole("button", { name: "停止「分析」" }));
    expect(await screen.findByText("test stop failure")).toBeVisible();
    expect(screen.getByRole("button", { name: "停止「分析」" })).toBeEnabled();
  });
});
